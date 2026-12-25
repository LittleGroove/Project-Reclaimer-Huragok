//! Following a file as it grows, one explicit [`Tail::poll`] at a time: through rotation, truncation and absence,
//! never losing, doubling or gluing a line.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The server's log, in its data folder.
pub const SERVER_LOG: &str = "server.log";

/// Where the server moves its log: 0.9 (and 0.10.12's size limit) to `server.log.old` at 20 MB, 0.10 to
/// `server.previous.log` as it starts. 0.10.12's program has both names in it, so both are watched on every version.
/// 0.10.13 on (`[logs] file_mb`, 20 MB by default) keeps the newest full log as `server.log.old` too, and compresses
/// the older ones beside it (`server.log.<date>_<time>.gz`, seen on 0.10.15): they were read whole before they went,
/// so they're never followed.
pub const ROTATED: [&str; 2] = ["server.log.old", "server.previous.log"];

/// The longest piece of a line kept while its end hasn't come: past this, the rest of that line is dropped up to
/// its newline (nothing grows forever, X5).
pub const LONGEST_LINE: usize = 1 << 20;

/// The most read from a file in one poll; the rest comes at the next.
pub const MOST_PER_POLL: u64 = 8 << 20;

/// How many of the bytes before where reading stopped are remembered, to tell the same file from one written over
/// it (a file system without stable file numbers, or a truncation that grew back past that point between polls).
const MARK: u64 = 64;

/// Opens a file to read without getting in the way of the server renaming, replacing or deleting it: on Windows,
/// with every share flag (read, write and delete), so the server's log rotation goes through while it's being read.
/// (Rust's own default has them too; they're set here so that's never left to a default.)
pub fn open_shared(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        const FILE_SHARE_WRITE: u32 = 0x2;
        const FILE_SHARE_DELETE: u32 = 0x4;
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE);
    }
    options.open(path)
}

/// A file's identity, the same however it's renamed: its device and number (Unix), its volume and file index
/// (Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileId {
    device: u64,
    index: u64,
}

#[cfg(unix)]
fn file_id(file: &File) -> io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(FileId { device: meta.dev(), index: meta.ino() })
}

#[cfg(windows)]
fn file_id(file: &File) -> io::Result<FileId> {
    let info = winapi_util::file::information(file)?;
    Ok(FileId { device: info.volume_serial_number(), index: info.file_index() })
}

#[derive(Debug)]
enum State {
    /// Not looked at yet: a file there at the first look is followed from its end (what came before is history).
    First,
    /// Not there at the first look, or asked for from the start: read from its start once it's there.
    FromStart,
    /// This file, read up to `offset`; `mark` is the bytes just before it.
    Following { id: FileId, offset: u64, mark: Vec<u8> },
}

/// Follows a growing text file by polling. Each [`Tail::poll`] gives the whole lines added since the last, decoded
/// as UTF-8 (anything else replaced), without their line ends; blank lines are left out.
///
/// - A file there at the first look is followed from its end; one that isn't there yet is new when it appears, so
///   it's read from its start (a new server's first `[online] taking joins`).
/// - **A line is never glued to another, and a piece of one is never a line of its own:** a line still being
///   written waits for its end; the old file's last line ends where the old file does when it's rotated; a piece
///   waiting when a file is truncated or written over is dropped; and when the first look's end falls inside a line,
///   the rest of that line is dropped too (otherwise the tail of an echoed `say Host roster lost…` would read as
///   the server's own line).
/// - **Rotation loses nothing and doubles nothing:** when the file at the path is a new one, what was added to the
///   one followed after the last look is read first, from wherever it was moved to (`rotated`), found by its
///   identity, then the new file from its start.
/// - Files are opened with [`open_shared`] and closed again within the poll, so the server can always rotate them.
#[derive(Debug)]
pub struct Tail {
    path: PathBuf,
    rotated: Vec<PathBuf>,
    state: State,
    partial: Vec<u8>,
    /// Inside a line come into partway (or one too long to hold): what's left of it, up to its newline, is dropped.
    skipping: bool,
}

impl Tail {
    /// Follows `path` from its end (or from its start, if it isn't there yet). `rotated` are where it may be moved.
    pub fn new(path: impl Into<PathBuf>, rotated: Vec<PathBuf>) -> Tail {
        Tail { path: path.into(), rotated, state: State::First, partial: Vec::new(), skipping: false }
    }

    /// Follows `path` from its start.
    pub fn from_start(path: impl Into<PathBuf>, rotated: Vec<PathBuf>) -> Tail {
        Tail { state: State::FromStart, ..Tail::new(path, rotated) }
    }

    /// A server's `server.log` in its data folder, with the places the server rotates it to.
    pub fn server_log(data_dir: &Path) -> Tail {
        Tail::new(data_dir.join(SERVER_LOG), ROTATED.iter().map(|name| data_dir.join(name)).collect())
    }

    /// The file followed.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The whole lines added since the last poll.
    pub fn poll(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut file = match open_shared(&self.path) {
            Ok(file) => file,
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound && matches!(self.state, State::First) {
                    self.state = State::FromStart; // not there at the first look: all of it is new once it appears
                }
                return lines; // missing, or caught mid-rename: looked at again next time
            }
        };
        let (Ok(id), Ok(size)) = (file_id(&file), file.metadata().map(|meta| meta.len())) else {
            return lines;
        };
        // (Every way out below sets the state again.)
        let (offset, mark) = match std::mem::replace(&mut self.state, State::FromStart) {
            State::First => {
                let mark = read_at(&mut file, size.saturating_sub(MARK), size).unwrap_or_default();
                self.skipping = mark.last().is_some_and(|byte| *byte != b'\n');
                self.state = State::Following { id, offset: size, mark };
                return lines;
            }
            State::FromStart => {
                self.restart();
                (0, Vec::new())
            }
            State::Following { id: old, offset, mark } => {
                if old != id {
                    // Rotated: finish the old file (its last line ends there, newline or not), then the new one.
                    if let Some(rest) = self.rest_of_rotated(old, offset) {
                        self.finish(&rest, &mut lines);
                    }
                    self.restart();
                    (0, Vec::new())
                } else if size < offset || !same_mark(&mut file, offset, &mark) {
                    // Truncated or written over: a piece of a line waiting is dropped, never glued to the next.
                    self.restart();
                    (0, Vec::new())
                } else {
                    (offset, mark)
                }
            }
        };
        let mut chunk = Vec::new();
        let read = file.seek(SeekFrom::Start(offset)).and_then(|_| (&mut file).take(MOST_PER_POLL).read_to_end(&mut chunk));
        if read.is_err() {
            chunk.clear(); // read again from the same place next time
        }
        let mark = next_mark(mark, &chunk);
        self.state = State::Following { id, offset: offset + chunk.len() as u64, mark };
        self.take(&chunk, &mut lines);
        lines
    }

    /// A new file, from its start: nothing of the old one carries over.
    fn restart(&mut self) {
        self.partial.clear();
        self.skipping = false;
    }

    /// What was added to the file followed after the last look, now that it's been moved.
    fn rest_of_rotated(&self, old: FileId, offset: u64) -> Option<Vec<u8>> {
        self.rotated.iter().find_map(|path| {
            let mut file = open_shared(path).ok()?;
            if file_id(&file).ok()? != old {
                return None;
            }
            let mut rest = Vec::new();
            file.seek(SeekFrom::Start(offset)).ok()?;
            file.read_to_end(&mut rest).ok()?;
            Some(rest)
        })
    }

    /// The rest of a rotated file: every piece is a whole line, the last one too.
    fn finish(&mut self, rest: &[u8], lines: &mut Vec<String>) {
        let mut rest = rest;
        if self.skipping {
            match rest.iter().position(|byte| *byte == b'\n') {
                Some(end) => rest = &rest[end + 1..],
                None => return,
            }
        }
        let mut whole = std::mem::take(&mut self.partial);
        whole.extend_from_slice(rest);
        lines.extend(whole.split(|byte| *byte == b'\n').filter_map(decode));
    }

    /// New bytes: the whole lines in them, and the piece after the last newline kept for next time.
    fn take(&mut self, chunk: &[u8], lines: &mut Vec<String>) {
        let mut rest = chunk;
        if self.skipping {
            match rest.iter().position(|byte| *byte == b'\n') {
                Some(end) => {
                    rest = &rest[end + 1..];
                    self.skipping = false;
                }
                None => return,
            }
        }
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            self.partial.extend_from_slice(&rest[..end]);
            lines.extend(decode(&std::mem::take(&mut self.partial)));
            rest = &rest[end + 1..];
        }
        self.partial.extend_from_slice(rest);
        if self.partial.len() > LONGEST_LINE {
            self.partial.clear();
            self.skipping = true;
        }
    }
}

/// A line's bytes as text, without its `\r`; `None` for a blank one.
fn decode(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches('\r');
    (!text.is_empty()).then(|| text.to_string())
}

/// The bytes from `start` to `end`.
fn read_at(file: &mut File, start: u64, end: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(start))?;
    file.take(end.saturating_sub(start)).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether the bytes before `offset` are still the ones read there. One that can't be read is taken as the same.
fn same_mark(file: &mut File, offset: u64, mark: &[u8]) -> bool {
    if mark.is_empty() {
        return true;
    }
    match read_at(file, offset.saturating_sub(mark.len() as u64), offset) {
        Ok(bytes) => bytes == mark,
        Err(_) => true,
    }
}

/// The last bytes read, once `chunk` follows `mark`.
fn next_mark(mut mark: Vec<u8>, chunk: &[u8]) -> Vec<u8> {
    let keep = MARK as usize;
    if chunk.len() >= keep {
        return chunk[chunk.len() - keep..].to_vec();
    }
    mark.extend_from_slice(chunk);
    if mark.len() > keep {
        mark.drain(..mark.len() - keep);
    }
    mark
}
