//! A server's console log: the file its process writes into (a file, never a pipe: 0.10 never exits while it holds a
//! pipe, and a pipe breaks when Huragok closes).
//!
//! It's a spool, never a record (D13): the service reads each line into the database as it's written (the `console`
//! table, kept 7 days), so each run starts it empty, and the service empties it again once a stopped server's last
//! lines are in. It used to grow for good (X5: 15 MB a day on a busy server), then was rotated with two old copies
//! kept; now the most it holds is one run's output. On Windows every handle Huragok opens on it shares reading,
//! writing **and deleting**, so a reader, or a process of the run before still holding it, never stops a start.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use superintendent::jiff::Timestamp;

/// How much of a file's end is read for its last lines.
const TAIL_BYTES: u64 = 256 * 1024;
/// The copies an earlier build's rotation kept beside the file (`.1`, `.2`): removed with it.
const OLD_COPIES: [&str; 2] = ["1", "2"];

/// One server's console log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLog {
    path: PathBuf,
}

impl ConsoleLog {
    /// The log at `path`.
    pub fn new(path: impl Into<PathBuf>) -> ConsoleLog {
        ConsoleLog { path: path.into() }
    }

    /// The file the server writes into now.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Opens the log for a new run and returns the handle the server's process is given for its output: emptied
    /// first (the run before is in the database), then `start_line` written into it. Its folder is made if need be.
    /// One that can't be emptied (an editor holding it without sharing writing) is added to, and the pair's second
    /// half says so for the host: the start goes on all the same.
    pub fn begin_run(&self, start_line: &str) -> io::Result<(File, Option<String>)> {
        if let Some(folder) = self.path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
            fs::create_dir_all(folder)?;
        }
        let note = self.empty().err().map(|error| {
            let name = self.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            format!("couldn't empty {name} ({error}): this run is added to it")
        });
        self.remove_old_copies();
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        share_everything(&mut options);
        let mut file = options.open(&self.path)?;
        file.write_all(format!("{start_line}\n").as_bytes())?;
        file.flush()?;
        Ok((file, note))
    }

    /// Empties it: what it held is in the database. A process still writing into it (a leftover of the run before)
    /// writes on at its new end. One that isn't there is nothing to do.
    pub fn empty(&self) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true);
        share_everything(&mut options);
        match options.open(&self.path) {
            Ok(file) => file.set_len(0),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Removes it (its server has gone): nothing is kept in files (D13).
    pub fn remove(&self) {
        let _ = fs::remove_file(&self.path);
        self.remove_old_copies();
    }

    /// The copies an earlier build's rotation kept beside it (`.1`, `.2`) are removed: they're in no database.
    pub fn remove_old_copies(&self) {
        for number in OLD_COPIES {
            let mut name = self.path.as_os_str().to_owned();
            name.push(format!(".{number}"));
            let _ = fs::remove_file(PathBuf::from(name));
        }
    }

    /// Its last `count` lines with something on them: this run's. Empty when nothing can be read.
    pub fn last_lines(&self, count: usize) -> Vec<String> {
        let mut lines = last_lines_of(&self.path);
        let skip = lines.len().saturating_sub(count);
        lines.split_off(skip)
    }

    /// Every line with something on it, from its start: what the service reads to pick up where the database left
    /// off. Empty when nothing can be read.
    pub fn lines(&self) -> Vec<String> {
        let Ok(file) = open_shared(&self.path) else { return Vec::new() };
        let mut lines = Vec::new();
        let mut reader = BufReader::new(file);
        let mut bytes = Vec::new();
        while let Ok(read) = reader.read_until(b'\n', &mut bytes) {
            if read == 0 || !bytes.ends_with(b"\n") {
                break; // a line still being written isn't one yet
            }
            let text = String::from_utf8_lossy(&bytes);
            let line = text.trim_end();
            if !line.trim().is_empty() {
                lines.push(line.to_string());
            }
            bytes.clear();
        }
        lines
    }
}

/// The line Huragok writes into a server's console log at each start: `──── 2026-11-30 12:00:00 UTC · started by the
/// Superintendent · <command> ────` (what [`superintendent::is_start_line`] knows). The launch gives `command` with
/// what names this computer and its account hidden (`crate::private`), as everything kept is.
pub fn start_line(at: Timestamp, command: &str) -> String {
    format!("──── {} UTC · started by the Superintendent · {command} ────", at.strftime("%Y-%m-%d %H:%M:%S"))
}

/// Opens a file to read it without getting in the way of the server, or a start, emptying, renaming or deleting it:
/// on Windows with every share flag.
pub fn open_shared(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    share_everything(&mut options);
    options.open(path)
}

#[cfg(windows)]
fn share_everything(options: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE);
}

#[cfg(not(windows))]
fn share_everything(_options: &mut OpenOptions) {}

/// The lines with something on them in a file's last [`TAIL_BYTES`] (none when it can't be read).
fn last_lines_of(path: &Path) -> Vec<String> {
    let Ok(mut file) = open_shared(path) else { return Vec::new() };
    let Ok(end) = file.seek(SeekFrom::End(0)) else { return Vec::new() };
    let from = end.saturating_sub(TAIL_BYTES);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if from > 0 && !lines.is_empty() {
        lines.remove(0); // cut by the tail's start: never a line of its own
    }
    lines.into_iter().filter(|line| !line.trim().is_empty()).map(|line| line.trim_end().to_string()).collect()
}
