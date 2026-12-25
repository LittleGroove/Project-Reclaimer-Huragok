// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The switch from the Python Huragok (D25): the Rust Huragok's first start finds a Python Huragok and, with the
//! host's yes, **takes over** from it. Step by step, each said, kept in a journal and undoable:
//!
//! 1. **The check**: the Python Huragok's exporter must write this Rust's own schema (`meta.schema_sha256`, 09's rule),
//!    proven by an export while it runs (or its hourly copy, under a minute old). If not, nothing changes and the host
//!    is told to update the Python Huragok first.
//! 2. **Its marker** (`records/moved.json`, `export --final`'s): from here no Python Huragok starts in that folder (its
//!    start loop, its start at login or a double click all end at once), so nothing restarts it behind this one.
//! 3. **Its stop**: its own `close`, which leaves every server running, then its lock let go.
//! 4. **One last export**, made now that it's stopped (nothing it records is lost in between), checked again.
//! 5. **The database**: the export becomes this Huragok's (its migrations run as it opens). A database this Huragok had
//!    with data of its own (players, servers, settings, tickets) is the host's choice (D49): **merged** (Python's export
//!    merged into it the way an import is, additively, a copy of it as it was kept beside it first and the export kept
//!    too) or **set aside** (renamed beside it, never deleted, and Python's export becomes the database). Never without
//!    the host's answer ([`Choice`]); one with none of its own is set aside. The servers folder is where the export
//!    says Python's is.
//! 6. **Python's history** ([`history`]): its activity log (`logs/huragok.log` and the files it rotated it into) comes
//!    into this Huragok's history, marked as the Python version's, as far back as the history keeps lines, secrets and
//!    players' addresses taken out; its raw event log (`[eventlog]`), on or off, is said and stays where it is. Its
//!    files are only read. Written with `meta.python_history` in one transaction, so a run again adds nothing twice.
//! 7. **The servers picked up**: this Huragok's service starts and takes each running server over by its process
//!    number and start time (X3); each is checked.
//! 8. **Python's start at login off** (`item`): exactly its item, its bytes kept for going back.
//! 9. **Taken over in place, its files archived** ([`in_place`]: decided 2026-12-22: a Huragok install taken
//!    over, the Python files archived to be deleted by hand later): when this Huragok is a portable install made
//!    in the Python Huragok's own folder, everything of the Python version in it moves into `python-archive-<date>` in
//!    that folder, for the host to delete by hand: all but its servers folder (the servers run on where they are) and
//!    this Huragok's own files. The last step, journaled, so nothing before it reads a file that has moved; undoing moves
//!    it all back first. Nothing is ever deleted.
//! 10. **Done**: `meta.took_over_from` (Clean up offers to archive the Python folder a week on, never deletes it; not
//!     for one taken over in place, archived already) and `meta.takeover` keep what was done. The Python folder is left
//!     as it was, apart from its marker (or, in place, its archive).
//!
//! Killed half way (the program, the computer), a second run finishes it, or `huragok takeover --undo` undoes it: the
//! journal (`service::handover::JOURNAL`) says how far it got, each step is safe to run again, and until it's finished
//! or undone neither Huragok starts on its own. A step that fails puts everything back by itself.
//!
//! **Going back** (`undo`): this Huragok's service stopped (the servers keep running) and its own start by itself off
//! (on Linux and macOS it shares the Python item's name), Python's item put back as it was, the marker removed, and
//! the Python Huragok started; this database says it handed the servers back, so the service stays stopped until a
//! takeover runs again. By hand it's the same: stop this Huragok and turn its start by itself off, delete the marker,
//! start the Python Huragok.
//!
//! Everything that touches the world goes through [`World`]: the tests run every step, and every kill between two,
//! against a Python Huragok, a service and a system of their own.

#![warn(missing_docs)]

pub mod history;
pub mod item;
pub mod python;
mod steps;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use service::DataFolder;

pub use steps::{going_back, in_place, look, take_over, take_over_answered, take_over_with, undo};

/// What becomes of a Rust database made before the takeover, with data of its own (D49): the host's choice, asked in
/// the terminal and the window, never made without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The Python Huragok's export merged into it, as an import is (additive), a copy of it as it was kept first.
    Merge,
    /// It's set aside (renamed beside it, never deleted), and the export becomes the database.
    SetAside,
}

impl Choice {
    /// As kept in the journal and typed (`--merge`, `--set-aside`).
    pub const fn word(self) -> &'static str {
        match self {
            Choice::Merge => "merge",
            Choice::SetAside => "set-aside",
        }
    }

    /// From its word.
    pub fn parse(word: &str) -> Option<Choice> {
        [Choice::Merge, Choice::SetAside].into_iter().find(|choice| choice.word() == word.trim())
    }
}

/// The host's answers before a takeover: [`Choice`] for a database of its own (D49), and, merging, whether the Python
/// bot's Discord records come too ([`Plan::discord_asks`], said yes to twice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    /// Merge or set aside; `None` where nothing was asked.
    pub choice: Option<Choice>,
    /// Merging, the Python bot's Discord records come too.
    pub discord_anyway: bool,
}

/// How long the Python Huragok has to close.
pub const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(150);
/// How long an export may take (the live install's whole record of games).
pub const EXPORT_WAIT: std::time::Duration = std::time::Duration::from_secs(1200);
/// How long the service has to pick the running servers up.
pub const ADOPT_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
/// The hourly copy stands in for the check export when it's younger than this (D25: "newer than a minute").
pub const FRESH_SECONDS: i64 = 60;
/// The folder in the data folder the export is written into before it becomes the database.
pub const STAGING: &str = "takeover";

/// A server the export says Python started, and how its pick-up went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Proc {
    /// Its id in the database.
    pub server: i64,
    /// Its name.
    pub name: String,
    /// Its process.
    pub pid: u32,
    /// The process's start time (psutil's seconds).
    pub create_time: f64,
}

/// A line said, with when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// When, seconds since 1970.
    pub at: i64,
    /// What.
    pub text: String,
}

/// A takeover, as its journal and then `meta.takeover` keep it: where it got to, and what it did (so it can be
/// finished or undone).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The Python Huragok's folder.
    pub python: PathBuf,
    /// Its version.
    pub python_version: String,
    /// The Rust Huragok's version that took over.
    pub rust_version: String,
    /// The Rust Huragok's data folder.
    pub data: PathBuf,
    /// `taking`, `done`, `undoing`, `handed_back`.
    pub state: String,
    /// Who looks after the servers now: `python` or `rust` (the service starts only for `rust`).
    pub phase: String,
    /// When it began.
    pub started: i64,
    /// The Python Huragok was running when it began (a failed takeover starts it again; one stopped stays stopped).
    pub was_running: bool,
    /// The export that proved the exporter while Python ran (or its hourly copy).
    pub checked: Option<python::Copy>,
    /// The marker was written.
    pub marker: bool,
    /// The Python Huragok has stopped.
    pub closed: bool,
    /// The last export, made once it stopped.
    pub exported: Option<python::Copy>,
    /// Where this Huragok's database before the takeover was set aside (or, merging, a copy of it as it was kept).
    pub set_aside: Option<PathBuf>,
    /// The host's choice for a database of its own: `merge` or `set-aside` ([`Choice`]); `None` when there was none.
    #[serde(default)]
    pub choice: Option<String>,
    /// Python's export was merged into this Huragok's database.
    #[serde(default)]
    pub merged: bool,
    /// Merging, the Python bot's Discord records come too: the host's second yes (D26's pattern; decided
    /// 2026-12-03), only asked when this Huragok has Discord tickets of its own. Without it they stay out.
    #[serde(default)]
    pub discord_anyway: bool,
    /// The export is this Huragok's database now.
    pub database: bool,
    /// The Python Huragok's activity log was brought into the history (or it kept none): `meta.python_history` says
    /// how much. Until then the takeover's own lines wait to be written into the history, so they come after it.
    #[serde(default)]
    pub history: bool,
    /// The servers folder, where the Python Huragok's is.
    pub servers_folder: Option<PathBuf>,
    /// The servers the export says Python started.
    pub processes: Vec<Proc>,
    /// The service started and the servers were looked for.
    pub adopted: bool,
    /// Python's start-at-login items turned off, their bytes kept.
    pub items: Vec<item::Item>,
    /// The items step is done.
    pub items_done: bool,
    /// Taken over in place (decided 2026-12-22: a portable install made in the Python Huragok's own folder): where its
    /// files are archived in that folder (`python-archive-<date>`), named before anything moves.
    #[serde(default)]
    pub archive: Option<PathBuf>,
    /// The archive step is done.
    #[serde(default)]
    pub archived: bool,
    /// What the archive left in place for now: the folders the servers the Python Huragok started still write their
    /// console into (and its record of them), which this Huragok reads until each next starts (D49). Clean up offers
    /// them for the archive once none of those servers runs.
    #[serde(default)]
    pub archive_left: Vec<String>,
    /// The Rust Huragok's own start by itself before going back turned it off (`boot`, `login`), to put back on the
    /// next takeover.
    pub rust_start_was: Option<String>,
    /// When it was finished.
    pub finished: Option<i64>,
    /// When it was undone.
    pub undone: Option<i64>,
    /// The servers went back to Python by undoing: start it (always for `--undo`; for a failure only if it ran).
    #[serde(default)]
    pub start_python: bool,
    /// What was said, in order.
    pub lines: Vec<Line>,
    /// How many of `lines` are in the database's events already.
    #[serde(default)]
    pub logged: usize,
}

/// What a takeover would do, looked at without changing anything (`huragok takeover --check`, the first start's offer).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The Python Huragok's folder.
    pub python: PathBuf,
    /// Its version.
    pub version: String,
    /// It runs: its process.
    pub running: Option<u32>,
    /// Server folders in its servers folder.
    pub servers: usize,
    /// Servers it started that still run.
    pub servers_running: usize,
    /// Its servers folder.
    pub servers_folder: Option<PathBuf>,
    /// Why it can't be taken over now (nothing would change): `None` when it can.
    pub refused: Option<String>,
    /// Already taken over (when).
    pub done: Option<i64>,
    /// A takeover stopped half way: a run finishes it.
    pub resume: bool,
    /// What would happen, in order.
    pub steps: Vec<String>,
    /// This Huragok has a database with data of its own: the question the host answers before it goes ahead (D49),
    /// merge or set aside ([`Choice`]). `None`: nothing to ask.
    pub asks: Option<String>,
    /// Merging, and this Huragok has Discord tickets of its own: the Python bot's Discord records stay out unless the
    /// host says yes twice to this (D26's pattern; decided 2026-12-03). `None`: nothing to ask (they come with a
    /// merge, or there's no merge to ask about).
    pub discord_asks: Option<String>,
    /// Worth knowing.
    pub notes: Vec<String>,
}

impl Plan {
    /// What was found, in one line: "Python Huragok 0.7.1 in X: 3 servers (2 running), running (process 1234)".
    pub fn found(&self) -> String {
        let servers = match (self.servers, self.servers_running) {
            (1, running) => format!("1 server ({running} running)"),
            (count, running) => format!("{count} servers ({running} running)"),
        };
        let state = match self.running {
            Some(pid) => format!("running (process {pid})"),
            None => "not running".into(),
        };
        format!("Python Huragok {} in {}: {servers}, {state}", self.version, self.python.display())
    }
}

/// How a takeover or its undo ended without finishing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// It couldn't go ahead: nothing was changed. Why, in the host's words.
    Refused(String),
    /// A step failed: what was done was put back (said), and why.
    Failed(String),
    /// It was cut short (a test's kill): the journal says how far it got, for a second run.
    Died(String),
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stopped::Refused(why) | Stopped::Failed(why) => f.write_str(why),
            Stopped::Died(at) => write!(f, "stopped at {at}"),
        }
    }
}

/// Everything a takeover does to the world: the Python Huragok's own commands, this Huragok's service, its start by
/// itself and the system's tools. The real one runs them (`huragok`'s); the tests' run a world of their own.
pub trait World {
    /// Now, seconds since 1970.
    fn now(&self) -> i64;
    /// A line for whoever is watching (the terminal, the window).
    fn say(&mut self, line: &str);
    /// The Python Huragok's `export --for-rust -o <to>`.
    fn export(&mut self, python: &python::Python, to: &Path) -> Result<(), String>;
    /// The Python Huragok's `close` (the servers keep running); returns once it has closed, or why not.
    fn close(&mut self, python: &python::Python) -> Result<(), String>;
    /// Starts the Python Huragok, as the host would (its window on Windows; its LaunchAgent or unit when it has one,
    /// `items` naming it).
    fn start_python(&mut self, python: &python::Python, items: &[item::Item]) -> Result<(), String>;
    /// Its lock as it stands.
    fn python_lock(&mut self, python: &python::Python) -> python::Lock {
        python.lock()
    }
    /// Whether a process, the same one, runs ([`process::is_running`]: by its birth when the record has one, by its
    /// start time within 3 s when it doesn't, as the Python version's never do).
    fn alive(&mut self, process: process::Process) -> bool {
        process::is_running(process)
    }
    /// This Huragok's service runs for `data`.
    fn rust_running(&mut self, data: &DataFolder) -> bool {
        service::lock::held(data)
    }
    /// Starts this Huragok's service (as the window does), once it answers.
    fn start_rust(&mut self, data: &DataFolder) -> Result<(), String>;
    /// Stops it (the servers keep running), once it has let go of its data folder.
    fn stop_rust(&mut self, data: &DataFolder) -> Result<(), String>;
    /// Each server's process as the service has it now: (server id, process).
    fn rust_processes(&mut self, data: &DataFolder) -> Result<Vec<(i64, Option<u32>)>, String>;
    /// This Huragok's own start by itself: what it is now (`boot`, `login`, `off`), set first when `set` says.
    fn rust_autostart(&mut self, data: &DataFolder, set: Option<&str>) -> Result<String, String>;
    /// The system's tools (systemctl, launchctl).
    fn runner(&mut self) -> &mut dyn install::autostart::Runner;
    /// Where the Python version's start-at-login items are.
    fn places(&self) -> item::Places;
    /// A point between two steps (`marker`, `closed`, ...): a test's kill comes here. `Err` stops the run as a kill
    /// would, leaving everything as it is.
    fn point(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
    /// Waits a moment (the tests' worlds don't).
    fn pause(&mut self, how_long: std::time::Duration) {
        std::thread::sleep(how_long);
    }
    /// The time zone the Python Huragok wrote its activity log's times in: this computer's own (Python's `logging`
    /// writes local time).
    fn zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC)
    }
}

/// The Python Huragoks this machine shows: the ones running, and the ones whose start-at-login item is there (each
/// folder once). The first start offers to take over the first.
pub fn found(places: &item::Places) -> Vec<PathBuf> {
    let mut found = python::running_folders();
    for folder in &places.folders {
        for name in &places.names {
            let Ok(text) = std::fs::read_to_string(folder.join(name)) else { continue };
            for candidate in item_folders(&text) {
                if let Ok(python) = python::Python::open(&candidate)
                    && !found.iter().any(|known| service::places::same_place(known, &python.home))
                {
                    found.push(python.home);
                }
            }
        }
    }
    found
}

/// The folders an item's text names as where it runs (WorkingDirectory, /D "...", the folder of its start script).
fn item_folders(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("WorkingDirectory=") {
            out.push(PathBuf::from(rest.trim_matches('"').replace("%%", "%")));
        }
        if let Some(at) = line.find("/D \"") {
            let rest = &line[at + 4..];
            if let Some(end) = rest.find('"') {
                out.push(PathBuf::from(rest[..end].replace("%%", "%")));
            }
        }
        if let Some(inner) = line.strip_prefix("<string>").and_then(|rest| rest.strip_suffix("</string>"))
            && let Some(folder) = inner.strip_suffix("/start.sh")
        {
            out.push(PathBuf::from(folder.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&quot;", "\"")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_items_text_names_the_folder_it_starts_in() {
        let windows = "@echo off\r\nchcp 65001 >nul\r\nstart \"Huragok\" /D \"D:\\Servers\\100%% Huragok\" \"D:\\Servers\\100%% Huragok\\start.cmd\"\r\n";
        assert_eq!(item_folders(windows), vec![PathBuf::from(r"D:\Servers\100% Huragok")]);
        let unit = "[Service]\nWorkingDirectory=/home/u/huragok\nExecStart=\"/home/u/huragok/start.sh\" start --no-menu\n";
        assert_eq!(item_folders(unit), vec![PathBuf::from("/home/u/huragok")]);
        let plist = "\t\t<string>/bin/sh</string>\n\t\t<string>/Users/mac/R&amp;D/start.sh</string>\n";
        assert_eq!(item_folders(plist), vec![PathBuf::from("/Users/mac/R&D")]);
    }

    #[test]
    fn what_was_found_is_said_in_one_line() {
        let plan = Plan { python: PathBuf::from("C:/Huragok"), version: "0.7.1".into(), running: Some(42), servers: 3, servers_running: 2, ..Plan::default() };
        assert_eq!(plan.found(), "Python Huragok 0.7.1 in C:/Huragok: 3 servers (2 running), running (process 42)");
    }
}
