//! The fake Discord over this machine's network: its web API (plain HTTP, as twilight speaks to a "proxy") and its
//! gateway (a WebSocket, plain JSON), so the real twilight client and gateway can be run against it. Both on
//! 127.0.0.1, on ports of their own, never 49170-49199 (the live servers'). The fake's clock is the wall clock here.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::Fake;

/// The fake, shared by its server and the test.
pub type Shared = Arc<Mutex<Fake>>;

/// Where the fake listens.
#[derive(Clone, Debug)]
pub struct Served {
    /// The web API's `host:port`.
    pub api: String,
    /// The gateway's `ws://host:port`.
    pub gateway: String,
    /// Requests that named no API version (Discord would answer them in milliseconds).
    pub unversioned: Arc<Mutex<u32>>,
    /// What the fake saw over the wire, each with its time since it was served: each request to the web API, each
    /// connection to the gateway with its hello, sign-in and close. A test waits on the bot reaching it (its TLS is
    /// made first, from this computer's certificates), and one that waits in vain says it.
    pub seen: Seen,
}

/// What a fake saw over the wire, in order.
#[derive(Clone, Debug)]
pub struct Seen {
    since: std::time::Instant,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Seen {
    fn new() -> Seen {
        Seen { since: std::time::Instant::now(), lines: Arc::new(Mutex::new(Vec::new())) }
    }

    /// One thing seen, with its time.
    fn saw(&self, what: impl std::fmt::Display) {
        let line = format!("{:.2} s {what}", self.since.elapsed().as_secs_f64());
        self.lines.lock().expect("what was seen").push(line);
    }

    /// Everything seen so far.
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().expect("what was seen").clone()
    }
}

/// A listener on a free port that isn't one of the live servers' (49170-49199).
pub async fn listener() -> TcpListener {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port on this machine");
        let port = listener.local_addr().expect("its address").port();
        if !(49170..=49199).contains(&port) {
            return listener;
        }
    }
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The fake, served: its web API and its gateway, until the runtime ends.
pub async fn serve(fake: Shared) -> Served {
    let api = listener().await;
    let gateway = listener().await;
    let api_address = api.local_addr().expect("its address");
    let gateway_address = gateway.local_addr().expect("its address");
    let unversioned = Arc::new(Mutex::new(0));
    let seen = Seen::new();
    let served = Served { api: api_address.to_string(), gateway: format!("ws://{gateway_address}"), unversioned: unversioned.clone(), seen: seen.clone() };
    let (web, asked) = (fake.clone(), seen.clone());
    tokio::spawn(async move {
        while let Ok((stream, _)) = api.accept().await {
            let fake = web.clone();
            let (unversioned, asked) = (unversioned.clone(), asked.clone());
            tokio::spawn(async move { http(stream, fake, unversioned, asked).await });
        }
    });
    let ws = fake.clone();
    let url = served.gateway.clone();
    tokio::spawn(async move {
        loop {
            let (stream, from) = match gateway.accept().await {
                Ok(taken) => taken,
                Err(error) => {
                    seen.saw(format_args!("the gateway's listener failed: {error}"));
                    return;
                }
            };
            seen.saw(format_args!("a connection from {from}"));
            let (fake, url, seen) = (ws.clone(), url.clone(), seen.clone());
            tokio::spawn(async move { gateway_session(stream, fake, url, seen).await });
        }
    });
    served
}

/// One connection's requests, kept alive.
async fn http(mut stream: TcpStream, fake: Shared, unversioned: Arc<Mutex<u32>>, seen: Seen) {
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        // A whole request: its head, then its body
        let (head_len, method, path, auth, length, kind) = loop {
            let mut headers = [httparse::EMPTY_HEADER; 64];
            let mut request = httparse::Request::new(&mut headers);
            if let Ok(httparse::Status::Complete(head)) = request.parse(&buffer) {
                let method = request.method.unwrap_or("").to_owned();
                let path = request.path.unwrap_or("").to_owned();
                let auth = request.headers.iter().find(|h| h.name.eq_ignore_ascii_case("authorization")).map(|h| String::from_utf8_lossy(h.value).into_owned());
                let length = request
                    .headers
                    .iter()
                    .find(|h| h.name.eq_ignore_ascii_case("content-length"))
                    .and_then(|h| std::str::from_utf8(h.value).ok()?.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                let kind = request.headers.iter().find(|h| h.name.eq_ignore_ascii_case("content-type")).map(|h| String::from_utf8_lossy(h.value).into_owned()).unwrap_or_default();
                break (head, method, path, auth, length, kind);
            }
            let mut chunk = [0u8; 8192];
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            }
        };
        while buffer.len() < head_len + length {
            let mut chunk = [0u8; 8192];
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            }
        }
        seen.saw(format_args!("a request: {method} {path}"));
        let raw = &buffer[head_len..head_len + length];
        let (body, files): (Option<Value>, Vec<(String, Vec<u8>)>) = match kind.split_once("boundary=") {
            Some((_, boundary)) if kind.starts_with("multipart/form-data") => form(raw, boundary.trim_matches('"')),
            _ if length > 0 => (serde_json::from_slice(raw).ok(), Vec::new()),
            _ => (None, Vec::new()),
        };
        buffer.drain(..head_len + length);
        let Some(api_path) = path.strip_prefix("/api/v10/") else {
            *unversioned.lock().expect("the count") += 1;
            let answer = json!({"message": "You are being rate limited.", "retry_after": 1648, "global": false});
            let _ = write(&mut stream, 429, &answer, &[]).await;
            continue;
        };
        let (status, answer, headers) = {
            let mut fake = fake.lock().expect("the fake");
            fake.now = now();
            fake.handle_with_files(&method, api_path, body.as_ref(), auth.as_deref(), files)
        };
        if status == 0 {
            return; // can't be reached: the connection just ends
        }
        if write(&mut stream, status, &answer, &headers).await.is_err() {
            return;
        }
    }
}

async fn write(stream: &mut TcpStream, status: u16, answer: &Value, headers: &[(String, String)]) -> std::io::Result<()> {
    let body = match answer {
        Value::Null => Vec::new(),
        Value::String(page) if page.starts_with('<') => page.clone().into_bytes(),
        other => serde_json::to_vec(other).unwrap_or_default(),
    };
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        _ => "Status",
    };
    let kind = if body.first() == Some(&b'<') { "text/html" } else { "application/json" };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\ncontent-length: {}\r\n", body.len());
    if !body.is_empty() {
        head.push_str(&format!("content-type: {kind}\r\n"));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await
}

/// What a test puts in the fake's `outgoing` for Discord's Reconnect (op 7), not a dispatch: the network server sends
/// it as Discord would.
pub const RECONNECT: &str = "op 7 Reconnect";

/// One gateway connection: hello, identify (the token and the intents checked), ready, the Discord, then heartbeats
/// answered and dispatches sent as the fake has them.
async fn gateway_session(stream: TcpStream, fake: Shared, url: String, seen: Seen) {
    let mut socket = match tokio_tungstenite::accept_async(stream).await {
        Ok(socket) => socket,
        Err(error) => {
            seen.saw(format_args!("its WebSocket handshake failed: {error}"));
            return;
        }
    };
    let hello = json!({"op": 10, "d": {"heartbeat_interval": 41250}, "s": null, "t": null});
    if let Err(error) = socket.send(Ws::text(hello.to_string())).await {
        seen.saw(format_args!("its hello couldn't be sent: {error}"));
        return;
    }
    seen.saw("hello sent");
    let mut sequence = 0u64;
    let mut ready = false;
    loop {
        let waiting: Vec<(String, Value)> = if ready { fake.lock().expect("the fake").outgoing.drain(..).collect() } else { Vec::new() };
        for (event, data) in waiting {
            if event == RECONNECT {
                // Discord's Reconnect: the client closes, connects again and resumes
                seen.saw("a Reconnect sent");
                if socket.send(Ws::text(json!({"op": 7, "d": null, "s": null, "t": null}).to_string())).await.is_err() {
                    return;
                }
                continue;
            }
            sequence += 1;
            let dispatch = json!({"op": 0, "s": sequence, "t": event, "d": data});
            if socket.send(Ws::text(dispatch.to_string())).await.is_err() {
                return;
            }
        }
        let next = tokio::time::timeout(Duration::from_millis(50), socket.next()).await;
        let Ok(message) = next else { continue };
        let message = match message {
            Some(Ok(message)) => message,
            Some(Err(error)) => {
                seen.saw(format_args!("the connection failed: {error}"));
                return;
            }
            None => {
                seen.saw("the connection ended");
                return;
            }
        };
        let Ok(text) = message.to_text() else { continue };
        let Ok(value) = serde_json::from_str::<Value>(text) else { continue };
        match value["op"].as_u64() {
            Some(1) => {
                let _ = socket.send(Ws::text(json!({"op": 11, "d": null, "s": null, "t": null}).to_string())).await;
            }
            Some(2) => {
                let (token, flags, close, joined) = {
                    let mut fake = fake.lock().expect("the fake");
                    fake.identifies += 1;
                    (fake.token.clone(), fake.flags, fake.close_with, fake.joined)
                };
                let intents = value["d"]["intents"].as_u64().unwrap_or(0);
                let code = if value["d"]["token"].as_str().map(|t| t.trim_start_matches("Bot ")) != Some(token.as_str()) {
                    Some(4004)
                } else if intents & (1 << 1) != 0 && flags & ((1 << 14) | (1 << 15)) == 0 {
                    Some(4014)
                } else {
                    close
                };
                if let Some(code) = code {
                    seen.saw(format_args!("a sign-in refused with {code}"));
                    let frame = CloseFrame { code: CloseCode::from(code), reason: "refused".into() };
                    let _ = socket.send(Ws::Close(Some(frame))).await;
                    return;
                }
                seen.saw("a sign-in: READY sent");
                let (ready_data, guild) = {
                    let fake = fake.lock().expect("the fake");
                    (fake.ready(&url), fake.guild_create())
                };
                sequence += 1;
                let _ = socket.send(Ws::text(json!({"op": 0, "s": sequence, "t": "READY", "d": ready_data}).to_string())).await;
                if joined {
                    sequence += 1;
                    let _ = socket.send(Ws::text(json!({"op": 0, "s": sequence, "t": "GUILD_CREATE", "d": guild}).to_string())).await;
                }
                ready = true;
            }
            Some(3) => fake.lock().expect("the fake").presences.push(value["d"].clone()),
            Some(6) => {
                seen.saw("a resume: RESUMED sent");
                sequence += 1;
                let _ = socket.send(Ws::text(json!({"op": 0, "s": sequence, "t": "RESUMED", "d": {}}).to_string())).await;
                ready = true;
            }
            _ => {}
        }
    }
}

/// Where a test's in-process bot sends its requests (with its token, as the real client would): the fake, judged as
/// the real client's answers are.
pub fn answer(fake: &mut Fake, call: &crate::rest::Call, token: Option<&str>) -> crate::rest::Outcome {
    if call.fetch {
        // A file Discord keeps: from its own addresses alone, as the runner fetches one
        return match fake.files.get(&call.path) {
            Some(bytes) if crate::rest::is_discords_file(&call.path) => crate::rest::Outcome::Fetched(bytes.clone()),
            _ => crate::rest::Outcome::Refused { status: 404, code: 0, text: "Discord didn't give the file (404)".to_owned() },
        };
    }
    let auth = if call.auth { token.map(|t| format!("Bot {t}")) } else { None };
    let files = call.files.iter().map(|f| (f.name.clone(), f.bytes.to_vec())).collect();
    let (status, body, headers) = fake.handle_with_files(call.method.word(), &call.path, call.body.as_ref(), auth.as_deref(), files);
    if fake.lose_answers > 0 && status != 0 {
        fake.lose_answers -= 1;
        return crate::rest::Outcome::Unreachable("Discord didn't answer in time".to_owned()); // taken, all the same
    }
    if status == 0 {
        return crate::rest::Outcome::Unreachable("couldn't reach Discord".to_owned());
    }
    let bytes = match &body {
        Value::Null => Vec::new(),
        Value::String(page) => page.clone().into_bytes(),
        other => serde_json::to_vec(other).unwrap_or_default(),
    };
    crate::rest::judge(status, &bytes, call.auth, &|name| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()))
}

/// A multipart form, as Discord reads one: `payload_json` is the body, each `files[n]` a file (its name, its bytes).
fn form(raw: &[u8], boundary: &str) -> (Option<Value>, Vec<(String, Vec<u8>)>) {
    let marker = format!("--{boundary}");
    let mut body = None;
    let mut files = Vec::new();
    let mut at = 0;
    let find = |from: usize, what: &[u8]| raw[from..].windows(what.len()).position(|w| w == what).map(|p| p + from);
    while let Some(start) = find(at, marker.as_bytes()) {
        let part = start + marker.len();
        if raw[part..].starts_with(b"--") {
            break;
        }
        let Some(head_end) = find(part, b"\r\n\r\n") else { break };
        let Some(next) = find(head_end + 4, format!("\r\n{marker}").as_bytes()) else { break };
        // Only the part's Content-Disposition line names it (its Content-Type line follows)
        let head = String::from_utf8_lossy(&raw[part..head_end])
            .lines()
            .find(|line| line.trim_start().to_lowercase().starts_with("content-disposition"))
            .unwrap_or("")
            .to_owned();
        let content = raw[head_end + 4..next].to_vec();
        let value_of = |name: &str| head.split(';').find_map(|piece| piece.trim().strip_prefix(&format!("{name}=")).map(|v| v.trim_matches('"').to_owned()));
        match value_of("name").as_deref() {
            Some("payload_json") => body = serde_json::from_slice(&content).ok(),
            Some(name) if name.starts_with("files[") => files.push((value_of("filename").unwrap_or_default(), content)),
            _ => {}
        }
        at = next + 2;
    }
    (body, files)
}

/// For a test that wants to know where it's listening.
pub fn address(served: &Served) -> SocketAddr {
    served.api.parse().expect("an address")
}
