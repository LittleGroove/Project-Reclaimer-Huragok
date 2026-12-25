//! The words: lengths of time, the countdown's lines, exit codes, and what the server program says when it won't
//! start. Players' lines come from the lore ([`lore::callout`]); these say the rest the way the Python version did.

use std::fmt;
use std::time::Duration;

/// A length of time as the host reads it: `"45s"`, `"5m 00s"`, `"1h 0m"`, `"2d 3h"`.
pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 86400 {
        format!("{}d {}h", seconds / 86400, seconds % 86400 / 3600)
    } else if seconds >= 3600 {
        format!("{}h {}m", seconds / 3600, seconds % 3600 / 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

fn plural(count: u64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// A player's line, from the lore: its face and words, then `text`.
pub(crate) fn callout(situation: &str, text: &str) -> String {
    lore::callout(situation, text).expect("a situation the lore names")
}

/// The countdown's line for `seconds` to go: `"[o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: daily
/// restart."`. The reason is said only on a restart more than a minute away; a length of a person's own (90 s) says
/// its seconds too, to the minute from 10 minutes.
pub fn warning_text(seconds: u64, label: &str, coming_back: bool) -> String {
    let mut when = if seconds >= 60 { plural(seconds / 60, "minute") } else { plural(seconds, "second") };
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if seconds >= 60 && rest > 0 && minutes < 10 {
        when = format!("{when} {}", plural(rest, "second"));
    }
    let what = if coming_back { "Server restarting" } else { "Server shutting down" };
    if coming_back && !label.is_empty() && seconds > 60 {
        callout("countdown", &format!("{what} in {when}: {label}."))
    } else {
        callout("countdown", &format!("{what} in {when}."))
    }
}

/// How a server's process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// Its own exit code (Windows' are often large: `0xc0000005`).
    Code(i64),
    /// Ended by a signal (Linux, macOS).
    Signal(i32),
}

/// Signals by the names Linux and macOS share.
const SIGNALS: [(i32, &str); 12] = [
    (1, "SIGHUP"),
    (2, "SIGINT"),
    (3, "SIGQUIT"),
    (4, "SIGILL"),
    (5, "SIGTRAP"),
    (6, "SIGABRT"),
    (8, "SIGFPE"),
    (9, "SIGKILL"),
    (11, "SIGSEGV"),
    (13, "SIGPIPE"),
    (14, "SIGALRM"),
    (15, "SIGTERM"),
];

impl fmt::Display for Exit {
    /// As the host can look it up: `"exit code 1"`, `"exit code 0xc0000005"`, `"ended by signal 9 (SIGKILL)"`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Exit::Code(code) if code > 0xFFFF => write!(f, "exit code {code:#010x}"),
            Exit::Code(code) => write!(f, "exit code {code}"),
            Exit::Signal(number) => match SIGNALS.iter().find(|(n, _)| *n == number) {
                Some((_, name)) => write!(f, "ended by signal {number} ({name})"),
                None => write!(f, "ended by signal {number}"),
            },
        }
    }
}

/// The line Huragok writes into a server's console output at each start: `──── <UTC> · started by the
/// Superintendent · … ────`.
pub fn is_start_line(line: &str) -> bool {
    line.starts_with("────") && line.contains(" started by ")
}

/// A console's lines from the last start on: what an earlier run said isn't this run's problem.
pub fn since_start(lines: Vec<String>) -> Vec<String> {
    match lines.iter().rposition(|line| is_start_line(line)) {
        Some(start) => lines[start + 1..].to_vec(),
        None => lines,
    }
}

const NOT_A_BAN_LIST: &str = " is not a valid ban list: ";

/// Why the program won't start, in the host's words, from its last lines; `None` when nothing is recognised. Without
/// it the host reads only "5 starts in a row failed" (the simulation, 26 October: a ban list with one entry the
/// program couldn't read stopped every server sharing it).
pub fn known_cause(lines: &[String]) -> Option<String> {
    lines.iter().rev().find_map(|line| {
        let line = line.trim();
        let (path, reason) = line.split_once(NOT_A_BAN_LIST)?;
        let path = path.strip_prefix("Error: ").unwrap_or(path).trim();
        let reason = reason.strip_suffix('.').unwrap_or(reason);
        if path.is_empty() || reason.is_empty() {
            return None;
        }
        Some(format!(
            "the server program can't read its ban list ({path}: {reason}). Nothing was changed in it: fix that \
             entry, or move the file aside (the program starts a new, empty one), then start the server again"
        ))
    })
}
