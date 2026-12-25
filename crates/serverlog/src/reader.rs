//! One server's server.log, followed and read: the tail, the parser, and what one line tells about a later one.

use std::collections::VecDeque;
use std::path::Path;

use surfaces::Unexpected;

use crate::event::{LogEvent, Parsed};
use crate::guard::unread_log_line;
use crate::parse::parse_log_line;
use crate::tail::Tail;
use surfaces::Version;

/// The most player numbers whose network key is kept, waiting for their leave line (nothing grows forever, X5). A
/// player whose leave was never written (a crash) is forgotten oldest first. 0.9.21 has had 127 players on at once.
pub const KEYS_KEPT: usize = 512;
/// The most lines in words it doesn't know kept until taken ([`LogReader::take_unexpected`]).
pub const UNEXPECTED_KEPT: usize = 16;

/// Turns one server's server.log into events: [`Tail`] for the lines, [`parse_log_line`] for each, and what a line
/// says about a later one. 0.10 names a player who leaves by number and name only: their network key, from the line
/// that let them in, is added to [`LogEvent::Left`].
#[derive(Debug)]
pub struct LogReader {
    tail: Tail,
    version: Option<Version>,
    keys: VecDeque<(u32, String)>,
    unexpected: Vec<Unexpected>,
}

impl LogReader {
    /// Reads what `tail` follows.
    pub fn new(tail: Tail) -> LogReader {
        LogReader { tail, version: None, keys: VecDeque::new(), unexpected: Vec::new() }
    }

    /// Reads the `server.log` in a server's data folder, rotation and all ([`Tail::server_log`]).
    pub fn server_log(data_dir: &Path) -> LogReader {
        LogReader::new(Tail::server_log(data_dir))
    }

    /// The server's Project Reclaimer, once known (its console says it as it connects): see [`parse_log_line`].
    pub fn set_version(&mut self, version: Option<Version>) {
        self.version = version;
    }

    /// The version lines are read for.
    pub fn version(&self) -> Option<Version> {
        self.version
    }

    /// What the lines added since the last poll say, in order.
    pub fn poll(&mut self) -> Vec<Parsed<LogEvent>> {
        self.tail.poll().iter().filter_map(|line| self.read(line)).collect()
    }

    /// What one line says, with what earlier lines told (the poll's own step, for lines from elsewhere).
    pub fn read(&mut self, line: &str) -> Option<Parsed<LogEvent>> {
        let Some(mut parsed) = parse_log_line(line, self.version) else {
            // One of the kinds it reads, in words it doesn't know: passed over, and said (D31)
            if let Some(what) = unread_log_line(line)
                && self.unexpected.len() < UNEXPECTED_KEPT
                && !self.unexpected.contains(&what)
            {
                self.unexpected.push(what);
            }
            return None;
        };
        match &mut parsed.event {
            LogEvent::Admitted { number, id, .. } => {
                self.keys.retain(|(kept, _)| kept != number);
                self.keys.push_back((*number, id.clone()));
                if self.keys.len() > KEYS_KEPT {
                    self.keys.pop_front();
                }
            }
            LogEvent::Left { number, id, .. } => {
                if let Some(at) = self.keys.iter().position(|(kept, _)| kept == number) {
                    *id = self.keys.remove(at).map(|(_, key)| key);
                }
            }
            _ => {}
        }
        Some(parsed)
    }

    /// The lines of kinds it reads that it couldn't read since last taken, each kind once (the guard's, D31).
    pub fn take_unexpected(&mut self) -> Vec<Unexpected> {
        std::mem::take(&mut self.unexpected)
    }

    /// How many players' keys are kept, waiting for their leave.
    pub fn keys_kept(&self) -> usize {
        self.keys.len()
    }
}
