//! The stats relay (the Python version's `servers/statsrelay.py`): Huragok stands between each server and the stats
//! service (decided 30 October 2026: it's ours as it leaves the machine). It listens on 127.0.0.1, a port of
//! its own for each server, and the server is pointed at it through `RECLAIMER_DEDICATED_STATS_SERVER` as it starts
//! (B1: nothing is written into the server's files, so nothing needs putting back if Huragok stops).
//!
//! What arrives is passed on to the real service as it was sent: the method, the path and its query string, every
//! header but the connection's own (`Host` becomes the service's), and the body byte for byte (the report is signed
//! with the server's key, so nothing in it may change). The service's answer goes back the same way. Then the
//! exchange is handed to whoever keeps the stats ([`Hand`]), after the server has its answer, so the relay never holds
//! a server up: a service that can't be reached is a 502 to the server (which tries again later), and a hung one is
//! given up on after 30 s.
//!
//! Each request is a task of its own on the runtime: a slow lookup never holds a report up (the Python version needed
//! two thread pools for that, audits 0.6.1 1.5 and 2026-11 8.8). The relay speaks plain HTTP: a service at an
//! `https://` address can't be relayed, and its server reports straight to it.

use std::collections::HashMap;
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

/// The relay's ports: below Windows' temporary ports (49152 on) and clear of the game's own defaults; the Python
/// version's, so a server still running after the switch finds its port here again.
pub const PORTS: RangeInclusive<u16> = 45_600..=45_999;
/// A body, at most.
pub const MAX_BODY: usize = 16 * 1024 * 1024;
/// A request's or an answer's head, at most; a chunked body's trailer too.
pub const MAX_HEAD: usize = 64 * 1024;
/// A chunked body's chunk-size line, at most.
pub const MAX_CHUNK_LINE: usize = 1024;
/// How long a request may take to arrive, and the service to answer.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// The connection's own headers, never passed on.
const HOP: [&str; 11] = [
    "host", "connection", "keep-alive", "transfer-encoding", "content-length", "expect", "proxy-connection",
    "proxy-authorization", "te", "trailer", "upgrade",
];
/// 0.10 moved the project's public stats service to a port of its own, beside 0.9's; a 0.10 server given 0.9's
/// address reports to the new one ("Saved 0.9 addresses follow them"), and so does the relay for it.
pub const MOVED_IN_0_10: [(&str, &str); 1] = [("http://148.251.153.44:8790", "http://148.251.153.44:8792")];

/// One exchange passed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    /// The server it came from (`servers.id`).
    pub server: i64,
    /// The request's method.
    pub method: String,
    /// Its path, query string and all.
    pub path: String,
    /// Its body as sent (a gzipped one undone, to read).
    pub request: Vec<u8>,
    /// The answer's status: 502 when the service couldn't be reached.
    pub status: u16,
    /// The answer's body (a gzipped one undone).
    pub answer: Vec<u8>,
    /// When it came.
    pub at: SystemTime,
}

/// Where a server's requests go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The stats service's address: `None` while it isn't known (a 502).
    pub upstream: Option<String>,
    /// The server's `server.log`, for the program version its run started with (0.9's address of the public service
    /// is 0.10's own for a server running 0.10).
    pub log: Option<PathBuf>,
}

/// Where each exchange goes once its server has its answer.
pub type Hand = Arc<dyn Fn(Exchange) + Send + Sync>;

/// A finished game's report (`POST <service>/v1/matches`), not a lookup (a player's rank, 0.10.9's unlocks).
pub fn is_report(method: &str, path: &str) -> bool {
    method.eq_ignore_ascii_case("POST") && path.split('?').next().unwrap_or("").trim_end_matches('/').ends_with("/matches")
}

/// An address a relay gives a server (`http://127.0.0.1:<one of PORTS>`): never the real service, even one this
/// Huragok has no record of (the Python version's, or a folder copied from another install).
pub fn relayed(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let Some((host, port)) = rest.rsplit_once(':') else { return false };
    host == "127.0.0.1" && port.parse::<u16>().is_ok_and(|port| PORTS.contains(&port))
}

fn version_numbers(version: &str) -> Vec<u64> {
    version.split('.').map_while(|part| part.parse().ok()).collect()
}

/// Where a report goes: 0.9's address of the public service is 0.10's own for a server running 0.10.
pub fn service_for(upstream: &str, version: Option<&str>) -> String {
    let trimmed = upstream.trim_end_matches('/');
    if version.is_some_and(|version| version_numbers(version) >= vec![0, 10]) {
        for (old, new) in MOVED_IN_0_10 {
            if trimmed == old {
                return new.to_string();
            }
        }
    }
    upstream.to_string()
}

/// Whether two addresses are one service (0.9's public address and 0.10's are).
pub fn same_service(a: &str, b: &str) -> bool {
    let plain = |url: &str| {
        let trimmed = url.trim().trim_end_matches('/');
        MOVED_IN_0_10.iter().find(|(old, _)| *old == trimmed).map_or(trimmed.to_string(), |(_, new)| new.to_string())
    };
    plain(a) == plain(b)
}

/// The program version the server's current run started with, from its `server.log`'s first lines (0.10's first:
/// `[host] Project Reclaimer 0.10.0 (rcl-engine)`).
pub fn program_in_log(log: &Path) -> Option<String> {
    let mut head = vec![0u8; 4096];
    let read = std::fs::File::open(log).and_then(|mut file| file.read(&mut head)).ok()?;
    let text = String::from_utf8_lossy(&head[..read]);
    let at = text.find("Project Reclaimer ")? + "Project Reclaimer ".len();
    let rest = text[at..].trim_start_matches('v');
    let version: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let version = version.trim_end_matches('.');
    version.contains('.').then(|| version.to_string())
}

/// Where this Huragok starts looking for ports, from its data folder: two on one machine don't reach for the same.
pub fn first_port(seed: &str) -> u16 {
    let hash = seed.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let span = u64::from(PORTS.end() - PORTS.start()) + 1;
    PORTS.start() + (hash % span) as u16
}

struct Listening {
    port: u16,
    target: Arc<RwLock<Target>>,
    task: JoinHandle<()>,
}

/// Every server's listener.
pub struct Relay {
    rt: Handle,
    hand: Hand,
    first: u16,
    listening: Mutex<HashMap<i64, Listening>>,
}

impl Relay {
    /// A relay on `rt`, looking for ports from `first` ([`first_port`]), handing each exchange to `hand`.
    pub fn new(rt: Handle, first: u16, hand: Hand) -> Relay {
        Relay { rt, hand, first, listening: Mutex::new(HashMap::new()) }
    }

    fn listening(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Listening>> {
        self.listening.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Listens for server `server`: on `wished` (its port from before, which a server still running reports to) when
    /// it's free, else the next free one of [`PORTS`]. Its port, or why there's none.
    pub fn listen(&self, server: i64, wished: Option<u16>, target: Target) -> Result<u16, String> {
        let mut listening = self.listening();
        if let Some(open) = listening.get(&server) {
            *open.target.write().unwrap_or_else(|p| p.into_inner()) = target;
            return Ok(open.port);
        }
        let taken: Vec<u16> = listening.values().map(|open| open.port).collect();
        let span = PORTS.end() - PORTS.start() + 1;
        let ring = (0..span).map(|step| PORTS.start() + (self.first - PORTS.start() + step) % span);
        let candidates: Vec<u16> = wished.into_iter().chain(ring.filter(|port| Some(*port) != wished && !taken.contains(port))).collect();
        let mut last = String::from("no port to try");
        for port in candidates {
            let bound = std::net::TcpListener::bind(("127.0.0.1", port)).and_then(|listener| {
                listener.set_nonblocking(true)?;
                let _inside = self.rt.enter();
                tokio::net::TcpListener::from_std(listener)
            });
            match bound {
                Ok(listener) => {
                    let target = Arc::new(RwLock::new(target));
                    let task = self.rt.spawn(accept(listener, server, Arc::clone(&target), Arc::clone(&self.hand)));
                    listening.insert(server, Listening { port, target, task });
                    return Ok(port);
                }
                Err(error) => last = format!("port {port}: {error}"),
            }
        }
        Err(format!("no free port to listen on ({last})"))
    }

    /// Where a server's requests go from now.
    pub fn set_target(&self, server: i64, target: Target) {
        if let Some(open) = self.listening().get(&server) {
            *open.target.write().unwrap_or_else(|p| p.into_inner()) = target;
        }
    }

    /// The port a server's relay listens on.
    pub fn port(&self, server: i64) -> Option<u16> {
        self.listening().get(&server).map(|open| open.port)
    }

    /// Stops listening for a server.
    pub fn stop(&self, server: i64) {
        if let Some(open) = self.listening().remove(&server) {
            open.task.abort();
        }
    }

    /// Stops listening for every server.
    pub fn close(&self) {
        for (_, open) in self.listening().drain() {
            open.task.abort();
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.close();
    }
}

async fn accept(listener: tokio::net::TcpListener, server: i64, target: Arc<RwLock<Target>>, hand: Hand) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let (target, hand) = (Arc::clone(&target), Arc::clone(&hand));
                tokio::spawn(async move { serve(stream, server, target, hand).await });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// A request or an answer as it came: its first line's parts, its headers, its body.
#[derive(Clone, Debug, Default)]
struct Message {
    first: [String; 3],
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Message {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(own, _)| own.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The body to read: a gzipped one undone (16 MB at most).
    fn readable(&self) -> Vec<u8> {
        if self.header("content-encoding").is_some_and(|value| value.to_lowercase().contains("gzip")) {
            let mut out = Vec::new();
            let mut decoder = flate2::read::GzDecoder::new(self.body.as_slice()).take(MAX_BODY as u64);
            if decoder.read_to_end(&mut out).is_ok() {
                return out;
            }
        }
        self.body.clone()
    }
}

fn bad(text: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, text.into())
}

/// One line, up to its `\n`, added to `into`, never past `most` bytes in all: a line never grows without end, read
/// as it comes (audit 2026-12-07, H1: a chunk-size line or a trailer line had no bound at all). How many bytes it read.
async fn read_line_into<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, into: &mut Vec<u8>, most: usize) -> std::io::Result<usize> {
    let room = most.saturating_sub(into.len()) as u64 + 1;
    let read = (&mut *reader).take(room).read_until(b'\n', into).await?;
    if into.len() > most {
        return Err(bad("a line too long"));
    }
    Ok(read)
}

/// `size` bytes more of a body, read as they arrive (never allocated before they come), refused past [`MAX_BODY`].
async fn read_more<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, body: &mut Vec<u8>, size: usize) -> std::io::Result<()> {
    let Some(total) = body.len().checked_add(size).filter(|total| *total <= MAX_BODY) else {
        return Err(bad("a body too big"));
    };
    (&mut *reader).take(size as u64).read_to_end(body).await?;
    if body.len() != total {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the connection closed before its body ended"));
    }
    Ok(())
}

/// A head: lines up to the empty one, each kept whole.
async fn read_head<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    loop {
        let before = head.len();
        let read = read_line_into(reader, &mut head, MAX_HEAD)
            .await
            .map_err(|error| if error.kind() == std::io::ErrorKind::InvalidData { bad("a head too long") } else { error })?;
        if read == 0 {
            return Err(bad("the connection closed before its head ended"));
        }
        let line = &head[before..];
        if line == b"\r\n" || line == b"\n" {
            return Ok(head);
        }
    }
}

fn headers_of(parsed: &[httparse::Header<'_>]) -> Vec<(String, String)> {
    parsed.iter().map(|h| (h.name.to_string(), h.value.iter().map(|b| char::from(*b)).collect())).collect()
}

/// A body: chunked, or by its length, or (an answer with neither) up to the end.
async fn read_body<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, message: &Message, to_end: bool) -> std::io::Result<Vec<u8>> {
    if message.header("transfer-encoding").is_some_and(|value| value.to_lowercase().contains("chunked")) {
        // Each size checked before it's added (a size near 2^64 overflowed the sum: a panic, and Huragok started
        // afresh; audit 2026-12-07, H1), each line and the trailer bounded, each chunk read as it arrives
        let mut body = Vec::new();
        loop {
            let mut line = Vec::new();
            read_line_into(reader, &mut line, MAX_CHUNK_LINE).await?;
            let text = String::from_utf8_lossy(&line);
            let size = usize::from_str_radix(text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| bad("a chunk's size"))?;
            if size == 0 {
                // The trailer, up to its empty line
                let mut trailer = Vec::new();
                loop {
                    let before = trailer.len();
                    if read_line_into(reader, &mut trailer, MAX_HEAD).await? == 0 || matches!(&trailer[before..], b"\r\n" | b"\n") {
                        return Ok(body);
                    }
                }
            }
            read_more(reader, &mut body, size).await?;
            let mut end = Vec::new();
            read_line_into(reader, &mut end, MAX_CHUNK_LINE).await?;
        }
    }
    if let Some(length) = message.header("content-length") {
        let length: usize = length.trim().parse().map_err(|_| bad("a Content-Length that isn't a number"))?;
        let mut body = Vec::new();
        read_more(reader, &mut body, length).await?;
        return Ok(body);
    }
    if !to_end {
        return Ok(Vec::new());
    }
    let mut body = Vec::new();
    reader.take(MAX_BODY as u64 + 1).read_to_end(&mut body).await?;
    if body.len() > MAX_BODY {
        return Err(bad("a body too big"));
    }
    Ok(body)
}

async fn read_request(stream: &mut TcpStream) -> std::io::Result<Message> {
    let (read, mut write) = stream.split();
    let mut reader = BufReader::new(read);
    let head = read_head(&mut reader).await?;
    let mut parsed = [httparse::EMPTY_HEADER; 96];
    let mut request = httparse::Request::new(&mut parsed);
    request.parse(&head).map_err(|error| bad(format!("a request that isn't HTTP ({error})")))?;
    let mut message = Message {
        first: [request.method.unwrap_or("").to_string(), request.path.unwrap_or("").to_string(), String::new()],
        headers: headers_of(request.headers),
        body: Vec::new(),
    };
    if message.header("expect").is_some_and(|value| value.eq_ignore_ascii_case("100-continue")) {
        write.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
    }
    message.body = read_body(&mut reader, &message, false).await?;
    Ok(message)
}

/// The service's address, split: (`host:port` to connect to, the `Host` header, the path it starts with).
fn split_upstream(upstream: &str) -> Result<(String, String, String), String> {
    let trimmed = upstream.trim();
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return Err(if trimmed.starts_with("https://") {
            "the relay speaks plain http, and the service is https".into()
        } else {
            format!("'{trimmed}' isn't an http:// address")
        });
    };
    let (authority, base) = match rest.find('/') {
        Some(at) => (&rest[..at], rest[at..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(format!("'{trimmed}' names no host"));
    }
    let connect = if authority.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok()) && !authority.ends_with(']') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    Ok((connect, authority.to_string(), base.to_string()))
}

/// The request passed on to the service, and its answer: (status, reason, headers, body).
async fn forward(upstream: &str, request: &Message) -> Result<Message, String> {
    let (connect, host, base) = split_upstream(upstream)?;
    let mut stream = TcpStream::connect(&connect).await.map_err(|error| format!("couldn't reach {upstream}: {error}"))?;
    let (method, path) = (&request.first[0], &request.first[1]);
    let mut head = format!("{method} {base}{path} HTTP/1.1\r\nHost: {host}\r\n");
    for (name, value) in &request.headers {
        if !HOP.contains(&name.to_lowercase().as_str()) {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if !request.body.is_empty() || !matches!(method.to_uppercase().as_str(), "GET" | "HEAD") {
        head.push_str(&format!("Content-Length: {}\r\n", request.body.len()));
    }
    head.push_str("Connection: close\r\n\r\n");
    let bytes: Vec<u8> = head.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
    stream.write_all(&bytes).await.map_err(|error| format!("couldn't send to {upstream}: {error}"))?;
    stream.write_all(&request.body).await.map_err(|error| format!("couldn't send to {upstream}: {error}"))?;
    stream.flush().await.map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    loop {
        let head = read_head(&mut reader).await.map_err(|error| format!("{upstream} answered badly: {error}"))?;
        let mut parsed = [httparse::EMPTY_HEADER; 96];
        let mut response = httparse::Response::new(&mut parsed);
        response.parse(&head).map_err(|error| format!("{upstream} answered badly: {error}"))?;
        let code = response.code.unwrap_or(502);
        let mut answer = Message {
            first: [String::new(), code.to_string(), response.reason.unwrap_or("").to_string()],
            headers: headers_of(response.headers),
            body: Vec::new(),
        };
        if (100..200).contains(&code) {
            continue; // 100 Continue and the like: the answer is next
        }
        let none = method.eq_ignore_ascii_case("HEAD") || code == 204 || code == 304;
        if !none {
            answer.body = read_body(&mut reader, &answer, true).await.map_err(|error| format!("{upstream} answered badly: {error}"))?;
        }
        return Ok(answer);
    }
}

fn status_of(answer: &Message) -> u16 {
    answer.first[1].parse().unwrap_or(502)
}

fn failed(why: &str) -> Message {
    Message {
        first: [String::new(), "502".into(), "Bad Gateway".into()],
        headers: vec![("Content-Type".into(), "text/plain; charset=utf-8".into())],
        body: why.as_bytes().to_vec(),
    }
}

async fn serve(mut stream: TcpStream, server: i64, target: Arc<RwLock<Target>>, hand: Hand) {
    let at = SystemTime::now();
    let request = match tokio::time::timeout(TIMEOUT, read_request(&mut stream)).await {
        Ok(Ok(request)) => request,
        _ => return, // one that never came whole: the server tries again
    };
    let target = target.read().unwrap_or_else(|p| p.into_inner()).clone();
    let answer = match &target.upstream {
        None => failed("Huragok doesn't know where this server's stats service is yet"),
        Some(upstream) => {
            let version = target.log.as_deref().and_then(program_in_log);
            let upstream = service_for(upstream, version.as_deref());
            match tokio::time::timeout(TIMEOUT, forward(&upstream, &request)).await {
                Ok(Ok(answer)) => answer,
                Ok(Err(why)) => failed(&why),
                Err(_) => failed(&format!("{upstream} didn't answer in {} s", TIMEOUT.as_secs())),
            }
        }
    };
    let status = status_of(&answer);
    let mut head = format!("HTTP/1.1 {status} {}\r\n", answer.first[2]);
    for (name, value) in &answer.headers {
        if !HOP.contains(&name.to_lowercase().as_str()) {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", answer.body.len()));
    let bytes: Vec<u8> = head.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
    // The answer back first; the exchange is handed on whether or not the server was still there to take it (the
    // report reached the service either way)
    let _ = tokio::time::timeout(TIMEOUT, async {
        stream.write_all(&bytes).await?;
        stream.write_all(&answer.body).await?;
        stream.shutdown().await
    })
    .await;
    hand(Exchange {
        server,
        method: request.first[0].clone(),
        path: request.first[1].clone(),
        request: request.readable(),
        status,
        answer: answer.readable(),
        at,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunked() -> Message {
        Message { headers: vec![("Transfer-Encoding".into(), "chunked".into())], ..Message::default() }
    }

    async fn body_of(message: &Message, bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        read_body(&mut BufReader::new(bytes), message, true).await
    }

    /// A chunk size near 2^64 after a first chunk overflowed the body's size (a panic in a debug build; in release it
    /// wrapped, and the slice after it panicked), from anything on this machine or the stats service's plain-http
    /// answer: every panic started Huragok afresh, the third in 10 minutes kept it down. Refused now, as is a line
    /// with no end or a trailer that never ends, and a body is read as it arrives (audit 2026-12-07, H1).
    #[tokio::test]
    async fn a_chunked_body_is_bounded_whatever_its_sizes_and_lines_say() {
        let read = body_of(&chunked(), b"1\r\nA\r\nffffffffffffffff\r\nA\r\n").await;
        assert!(read.is_err_and(|error| error.to_string().contains("too big")));
        assert!(body_of(&chunked(), b"ffffffffffffffff\r\nA\r\n").await.is_err());
        assert!(body_of(&chunked(), b"1000001\r\n").await.is_err_and(|error| error.to_string().contains("too big")), "past 16 MB");
        let long_line = [b"1".repeat(MAX_CHUNK_LINE + 10), b"\r\n".to_vec()].concat();
        assert!(body_of(&chunked(), &long_line).await.is_err_and(|error| error.to_string().contains("too long")));
        let trailer = [b"1\r\nA\r\n0\r\nX-Trailer: ".to_vec(), b"y".repeat(MAX_HEAD + 10), b"\r\n\r\n".to_vec()].concat();
        assert!(body_of(&chunked(), &trailer).await.is_err_and(|error| error.to_string().contains("too long")));
        assert_eq!(body_of(&chunked(), b"1\r\nA\r\n2;ext=1\r\nBC\r\n0\r\nX-Trailer: y\r\n\r\n").await.unwrap(), b"ABC", "a good one whole");
        // A length the body never reaches: refused when it ends, never allocated first
        let length = Message { headers: vec![("Content-Length".into(), MAX_BODY.to_string())], ..Message::default() };
        assert!(body_of(&length, b"a few bytes").await.is_err());
        let too_big = Message { headers: vec![("Content-Length".into(), (MAX_BODY + 1).to_string())], ..Message::default() };
        assert!(body_of(&too_big, b"").await.is_err_and(|error| error.to_string().contains("too big")));
        let five = Message { headers: vec![("Content-Length".into(), "5".into())], ..Message::default() };
        assert_eq!(body_of(&five, b"hello and more").await.unwrap(), b"hello");
        // A head's line with no end is refused at the bound, never read whole first
        let head = [b"POST /v1/matches HTTP/1.1\r\nX-Long: ".to_vec(), b"z".repeat(MAX_HEAD * 4)].concat();
        assert!(read_head(&mut BufReader::new(head.as_slice())).await.is_err_and(|error| error.to_string().contains("too long")));
    }

    #[test]
    fn a_report_is_a_post_to_matches_and_a_lookup_never_is() {
        assert!(is_report("POST", "/v1/matches"));
        assert!(is_report("post", "/v1/matches?protocol=4"));
        assert!(is_report("POST", "/v1/matches/"));
        assert!(!is_report("GET", "/v1/unlocks/revision"));
        assert!(!is_report("POST", "/v1/unlocks/lookup?protocol=4"));
        assert!(!is_report("GET", "/v1/matches"));
    }

    #[test]
    fn a_relays_address_is_never_taken_for_the_service() {
        assert!(relayed("http://127.0.0.1:45999") && relayed("http://127.0.0.1:45600/"));
        assert!(!relayed("http://127.0.0.1:47392") && !relayed("http://203.0.113.1:45700") && !relayed("https://127.0.0.1:45700"));
    }

    #[test]
    fn a_010_servers_reports_go_to_010s_stats_service() {
        // test_r010_integration.py::test_a_010_servers_reports_go_to_010s_stats_service
        assert_eq!(service_for("http://148.251.153.44:8790", Some("0.10.0")), "http://148.251.153.44:8792");
        assert_eq!(service_for("http://148.251.153.44:8790/", Some("0.10.12")), "http://148.251.153.44:8792");
        assert_eq!(service_for("http://148.251.153.44:8790", Some("0.9.23")), "http://148.251.153.44:8790");
        assert_eq!(service_for("http://stats.example:8790", Some("0.10.0")), "http://stats.example:8790");
        assert_eq!(service_for("http://148.251.153.44:8790", None), "http://148.251.153.44:8790");
        assert!(same_service("http://148.251.153.44:8790", "http://148.251.153.44:8792/"));
        assert!(!same_service("http://148.251.153.44:8792", "http://stats.ibigs.us:8792"));
    }

    #[test]
    fn the_program_version_is_read_from_the_logs_first_lines() {
        let dir = std::env::temp_dir().join(format!("huragok-stats-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("server.log");
        std::fs::write(&log, "[host] Project Reclaimer 0.10.12 (rcl-engine)\n[stats] reporting to x as k\n").unwrap();
        assert_eq!(program_in_log(&log).as_deref(), Some("0.10.12"));
        std::fs::write(&log, "12:00:00 Project Reclaimer v0.9.23 dedicated server\n").unwrap();
        assert_eq!(program_in_log(&log).as_deref(), Some("0.9.23"));
        assert_eq!(program_in_log(&dir.join("none.log")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_huragoks_reach_for_different_ports() {
        // test_tempdiscord.py::test_two_huragoks_reach_for_different_ports
        let (a, b) = (first_port("C:/Users/a/Huragok"), first_port("C:/Users/b/Huragok"));
        assert!(PORTS.contains(&a) && PORTS.contains(&b));
        assert_ne!(a, b);
        assert_eq!(a, first_port("c:/users/a/huragok"), "the same folder, any case");
    }

    #[test]
    fn an_address_is_split_into_where_to_connect_and_what_to_call_it() {
        assert_eq!(split_upstream("http://stats.ibigs.us:8792").unwrap(), ("stats.ibigs.us:8792".into(), "stats.ibigs.us:8792".into(), String::new()));
        assert_eq!(split_upstream("http://stats.example/base/").unwrap(), ("stats.example:80".into(), "stats.example".into(), "/base".into()));
        assert!(split_upstream("https://stats.example").unwrap_err().contains("plain http"));
    }
}
