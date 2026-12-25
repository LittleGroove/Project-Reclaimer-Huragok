//! What the tests share: short ways to read a line, and a folder of their own that's gone when they end.

#![allow(dead_code)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serverlog::*;

/// A network key: 0.10's player ID (made up).
pub const KEY: &str = "0a1b2c3d00000000000000000000000000000000000000000000000000009e8f";
/// Another.
pub const OTHER: &str = "5d4c3b2a11111111111111111111111111111111111111111111111111117a6b";

/// What a server.log line says, its version unknown.
pub fn log(line: &str) -> Option<LogEvent> {
    parse_log_line(line, None).map(|parsed| parsed.event)
}

/// What a server.log line says on a server running `version`.
pub fn log_on(version: &str, line: &str) -> Option<LogEvent> {
    parse_log_line(line, Version::parse(version)).map(|parsed| parsed.event)
}

/// A server.log line that must be read, with its clock.
pub fn logged(line: &str) -> Parsed<LogEvent> {
    parse_log_line(line, None).unwrap_or_else(|| panic!("not read: {line}"))
}

/// What a console line says.
pub fn console(line: &str) -> Option<ConsoleEvent> {
    parse_console_line(line).map(|parsed| parsed.event)
}

/// `HH:MM:SS`.
pub fn clock(hour: u8, minute: u8, second: u8) -> Option<Clock> {
    Some(Clock { hour, minute, second })
}

/// Owned text, briefly.
pub fn s(text: &str) -> String {
    text.to_string()
}

pub fn some(text: &str) -> Option<String> {
    Some(text.to_string())
}

/// A player's 64-character ID made of one character.
pub fn id_of(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

/// A folder for one test, under the system's temporary folder, removed when the test ends.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join("huragok-serverlog-tests").join(format!("{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a temporary folder");
        Folder(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Replaces a file's contents.
pub fn write(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).expect("written");
}

/// Adds to a file, as the server does.
pub fn append(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new().create(true).append(true).open(path).expect("opened to append");
    file.write_all(bytes).expect("appended");
}

/// Moves a file, as the server's rotation does.
pub fn rename(from: &Path, to: &Path) {
    fs::rename(from, to).expect("renamed");
}

/// The lines of a poll, as `&str`s for comparing.
pub fn lines(polled: &[String]) -> Vec<&str> {
    polled.iter().map(String::as_str).collect()
}
