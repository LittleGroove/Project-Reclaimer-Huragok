//! A fake GitHub for tests (never shipped: the `fake` feature): its releases API and their files, over plain http on
//! this computer, so no test ever asks the real one. Each release's files are served as GitHub serves them, behind a
//! redirect, with their size and SHA-256 listed; a test can make one lie (a wrong checksum, a size it doesn't keep
//! to) or an address answer an error.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// One release, as the fake keeps it.
#[derive(Clone, Debug)]
struct Kept {
    repository: String,
    tag: String,
    prerelease: bool,
    draft: bool,
    published: String,
    assets: Vec<Value>,
}

#[derive(Debug, Default)]
struct State {
    releases: Vec<Kept>,
    files: HashMap<String, Vec<u8>>,
    errors: HashMap<String, u16>,
    asked: Vec<String>,
}

/// The fake GitHub, serving until it's dropped (its thread ends with the test).
#[derive(Clone, Debug)]
pub struct GitHub {
    /// Its address, as the API's base: `http://127.0.0.1:<port>`.
    pub base: String,
    state: Arc<Mutex<State>>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl GitHub {
    /// A fake GitHub on a free port of this computer.
    pub fn start() -> GitHub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the fake GitHub");
        let base = format!("http://{}", listener.local_addr().expect("its address"));
        let state = Arc::new(Mutex::new(State::default()));
        let serving = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = serving.clone();
                std::thread::spawn(move || answer(stream, &state));
            }
        });
        GitHub { base, state }
    }

    /// A release of `repository` tagged `tag` (`v0.8.1`), a pre-release or not, with `files` (name, contents) listed
    /// with their size and SHA-256. The newest added full release is `/releases/latest`.
    pub fn release(&self, repository: &str, tag: &str, prerelease: bool, files: &[(&str, &[u8])]) {
        let mut state = self.state.lock().unwrap();
        let assets = files
            .iter()
            .map(|(name, bytes)| {
                let path = format!("/download/{repository}/{tag}/{name}");
                state.files.insert(path.clone(), bytes.to_vec());
                json!({
                    "name": name,
                    "browser_download_url": format!("{}{path}", self.base),
                    "size": bytes.len(),
                    "digest": format!("sha256:{}", hex(&Sha256::digest(bytes))),
                })
            })
            .collect();
        let day = 1 + state.releases.len() % 27;
        state.releases.push(Kept {
            repository: repository.into(),
            tag: tag.into(),
            prerelease,
            draft: false,
            published: format!("2026-12-{day:02}T12:00:00Z"),
            assets,
        });
    }

    /// A draft of `repository` (never offered).
    pub fn draft(&self, repository: &str, tag: &str) {
        self.release(repository, tag, false, &[]);
        let mut state = self.state.lock().unwrap();
        if let Some(last) = state.releases.last_mut() {
            last.draft = true;
        }
    }

    /// Every release taken away (a pulled one, say).
    pub fn pull(&self, repository: &str, tag: &str) {
        self.state.lock().unwrap().releases.retain(|r| !(r.repository == repository && r.tag == tag));
    }

    /// A file's listed checksum made wrong.
    pub fn wrong_checksum(&self, name: &str) {
        self.change_asset(name, |asset| asset["digest"] = json!(format!("sha256:{}", "0".repeat(64))));
    }

    /// A file's listed size changed (`size`), its contents as they are.
    pub fn listed_size(&self, name: &str, size: u64) {
        self.change_asset(name, |asset| asset["size"] = json!(size));
    }

    fn change_asset(&self, name: &str, change: impl Fn(&mut Value)) {
        let mut state = self.state.lock().unwrap();
        for release in &mut state.releases {
            for asset in &mut release.assets {
                if asset["name"] == name {
                    change(asset);
                }
            }
        }
    }

    /// Every request to a path starting with `prefix` answered `status` with nothing.
    pub fn fail(&self, prefix: &str, status: u16) {
        self.state.lock().unwrap().errors.insert(prefix.to_string(), status);
    }

    /// The paths asked for, in order.
    pub fn asked(&self) -> Vec<String> {
        self.state.lock().unwrap().asked.clone()
    }
}

fn release_json(base: &str, kept: &Kept) -> Value {
    json!({
        "tag_name": kept.tag,
        "html_url": format!("https://github.com/{}/releases/tag/{}", kept.repository, kept.tag),
        "body": format!("## What's new\n- {} is better", kept.tag),
        "prerelease": kept.prerelease,
        "draft": kept.draft,
        "published_at": kept.published,
        "assets": kept.assets,
        "zipball_url": format!("{base}/zipball/{}", kept.tag),
    })
}

fn answer(stream: TcpStream, state: &Mutex<State>) {
    let Ok(clone) = stream.try_clone() else { return };
    let mut reader = BufReader::new(clone);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line.trim().is_empty() => break,
            Ok(_) => {}
        }
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let (status, kind, body, location) = respond(&path, state);
    let reason = match status {
        200 => "OK",
        302 => "Found",
        404 => "Not Found",
        _ => "Error",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    if let Some(location) = location {
        head.push_str(&format!("Location: {location}\r\n"));
    }
    head.push_str("\r\n");
    let mut stream = stream;
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = reader.read(&mut [0u8; 16]);
}

fn respond(path: &str, state: &Mutex<State>) -> (u16, &'static str, Vec<u8>, Option<String>) {
    let mut state = state.lock().unwrap();
    state.asked.push(path.to_string());
    if let Some((_, status)) = state.errors.iter().find(|(prefix, _)| path.starts_with(prefix.as_str())) {
        return (*status, "text/plain", b"no".to_vec(), None);
    }
    let not_found = (404, "application/json", br#"{"message":"Not Found"}"#.to_vec(), None);
    if let Some(rest) = path.strip_prefix("/download/") {
        // GitHub's downloads go on elsewhere
        return (302, "text/plain", Vec::new(), Some(format!("/files/{rest}")));
    }
    if let Some(rest) = path.strip_prefix("/files/") {
        return match state.files.get(&format!("/download/{rest}")) {
            Some(bytes) => (200, "application/octet-stream", bytes.clone(), None),
            None => not_found,
        };
    }
    let Some(rest) = path.strip_prefix("/repos/") else { return not_found };
    let (repository, ask) = match rest.split_once("/releases") {
        Some(found) => found,
        None => return not_found,
    };
    let base = String::new();
    let mine: Vec<&Kept> = state.releases.iter().filter(|r| r.repository == repository).collect();
    let json = |value: Value| (200, "application/json", value.to_string().into_bytes(), None);
    if ask == "/latest" {
        return match mine.iter().rev().find(|r| !r.prerelease && !r.draft) {
            Some(kept) => json(release_json(&base, kept)),
            None => not_found,
        };
    }
    if ask.is_empty() || ask.starts_with('?') {
        // Newest first, a page at a time as GitHub pages it (`per_page`, 30 unless asked; `page` from 1)
        let asked = |key: &str| {
            ask.trim_start_matches('?').split('&').find_map(|pair| pair.strip_prefix(key)?.strip_prefix('=')?.parse::<usize>().ok())
        };
        let (per_page, page) = (asked("per_page").unwrap_or(30).max(1), asked("page").unwrap_or(1).max(1));
        let listed: Vec<Value> =
            mine.iter().rev().skip(per_page * (page - 1)).take(per_page).map(|kept| release_json(&base, kept)).collect();
        return json(Value::from(listed));
    }
    not_found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str) -> (u16, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut stream = TcpStream::connect(host).unwrap();
        stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let text = String::from_utf8_lossy(&answer);
        let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
        let body = answer.windows(4).position(|w| w == b"\r\n\r\n").map(|at| answer[at + 4..].to_vec()).unwrap();
        (status, body)
    }

    #[test]
    fn the_fake_serves_releases_and_their_files_behind_a_redirect() {
        let github = GitHub::start();
        assert_eq!(get(&format!("{}/repos/x/y/releases/latest", github.base)).0, 404, "no release yet");
        github.release("x/y", "v0.8.1", false, &[("huragok.exe", b"MZ program")]);
        github.release("x/y", "v0.8.2-beta.1", true, &[]);
        let (status, body) = get(&format!("{}/repos/x/y/releases/latest", github.base));
        let latest: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!((status, latest["tag_name"].as_str()), (200, Some("v0.8.1")), "never a pre-release");
        let listed: Value = serde_json::from_slice(&get(&format!("{}/repos/x/y/releases?per_page=30", github.base)).1).unwrap();
        assert_eq!(listed[0]["tag_name"], "v0.8.2-beta.1", "newest first");
        let url = latest["assets"][0]["browser_download_url"].as_str().unwrap();
        assert_eq!(get(url).0, 302);
        assert!(github.asked().iter().any(|path| path.starts_with("/download/x/y/v0.8.1/")));
    }
}
