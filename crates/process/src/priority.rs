//! How much of the processor each server gets: the priority its processes run at.
//!
//! The game runs a few processes deep (`dedicated run`, the `dedicated run` it starts, `local-server`, and
//! `probe-engine-worker`, the game itself), and the program starts new ones as it goes. Windows doesn't hand a
//! priority above normal on to the processes a process starts, so setting the first one isn't enough: the keeper sets
//! every process in the server's tree, and looks again every [`PriorityKeeper::LOOK_EVERY`] for new ones.
//!
//! On Linux and macOS these are nice values; above normal needs root, or on Linux CAP_SYS_NICE (Docker:
//! `--cap-add SYS_NICE`). Linux keeps a nice value for each thread, not each process (`setpriority` on a process's
//! number moves only its first thread), so there every thread of every process is set: the game's threads, started
//! before the first look, would otherwise stay at normal. Windows only gives Realtime to a program started as administrator, and silently gives High
//! otherwise: what each process got is read back, and said.

use std::io;
use std::time::{Duration, Instant};

use superintendent::Level;

use crate::table::ProcessTable;

const NEEDS_ROOT: &str = "above normal needs root or CAP_SYS_NICE (in Docker, --cap-add SYS_NICE)";
const NEEDS_ROOT_MAC: &str = "above normal needs root on macOS";

/// A priority, lowest first. A server that isn't to be touched has none (`Option<Priority>`: the setting `off`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// Only when nothing else wants the processor.
    Idle,
    /// Behind everything at normal.
    BelowNormal,
    /// As programs start.
    Normal,
    /// Ahead of normal.
    AboveNormal,
    /// Ahead of everything that runs at normal: browsers, Steam, updates, Huragok. The default on Windows.
    High,
    /// Ahead of Windows' own work too (disk, network, input). Needs administrator, or root.
    Realtime,
}

impl Priority {
    /// Unless the host says otherwise: high on Windows; normal on Linux and macOS, where above normal needs root (or
    /// on Linux CAP_SYS_NICE) and Huragok runs as the user (D18), so high was refused at every server's start (decided
    /// 22 December 2026; audit 2026-12-07, I6).
    pub const DEFAULT: Priority = if cfg!(windows) { Priority::High } else { Priority::Normal };
    /// Every level, highest first, as the settings list them.
    pub const ALL: [Priority; 6] = [
        Priority::Realtime,
        Priority::High,
        Priority::AboveNormal,
        Priority::Normal,
        Priority::BelowNormal,
        Priority::Idle,
    ];

    /// The settings' word for it: `"high"`, `"below_normal"`.
    pub const fn word(self) -> &'static str {
        match self {
            Priority::Idle => "idle",
            Priority::BelowNormal => "below_normal",
            Priority::Normal => "normal",
            Priority::AboveNormal => "above_normal",
            Priority::High => "high",
            Priority::Realtime => "realtime",
        }
    }

    /// From the settings' word (`"off"` is no priority at all, and isn't one of these).
    pub fn from_word(word: &str) -> Option<Priority> {
        Priority::ALL.into_iter().find(|level| level.word() == word)
    }

    /// As the host reads it: `"High"`, `"Below normal"`.
    pub const fn label(self) -> &'static str {
        match self {
            Priority::Idle => "Idle",
            Priority::BelowNormal => "Below normal",
            Priority::Normal => "Normal",
            Priority::AboveNormal => "Above normal",
            Priority::High => "High",
            Priority::Realtime => "Realtime",
        }
    }

    /// Its nice value on Linux and macOS.
    pub const fn nice(self) -> i32 {
        match self {
            Priority::Idle => 19,
            Priority::BelowNormal => 5,
            Priority::Normal => 0,
            Priority::AboveNormal => -5,
            Priority::High => -10,
            Priority::Realtime => -20,
        }
    }

    /// The level a nice value runs at: the nearest at or below it (nice 3 is below normal, never normal).
    pub fn of_nice(nice: i32) -> Priority {
        Priority::ALL.into_iter().find(|level| nice <= level.nice()).unwrap_or(Priority::Idle)
    }

    /// Why this Huragok can't give a server that level, for `check` and the settings page (`None` when it can).
    pub fn unavailable(self) -> Option<String> {
        if cfg!(windows) {
            #[cfg(windows)]
            if self == Priority::Realtime && !crate::windows::is_elevated() {
                return Some(
                    "Huragok isn't running as administrator, so Windows gives the servers High instead (start it \
                     as administrator for Realtime)"
                        .into(),
                );
            }
            return None;
        }
        #[cfg(unix)]
        if self > Priority::Normal && !crate::unix::is_root() && !crate::unix::has_sys_nice() {
            return Some(format!("{}, which Huragok doesn't have here, so the servers stay at normal", needs_root()));
        }
        None
    }

    #[cfg(windows)]
    const fn class(self) -> u32 {
        use windows_sys::Win32::System::Threading as t;
        match self {
            Priority::Idle => t::IDLE_PRIORITY_CLASS,
            Priority::BelowNormal => t::BELOW_NORMAL_PRIORITY_CLASS,
            Priority::Normal => t::NORMAL_PRIORITY_CLASS,
            Priority::AboveNormal => t::ABOVE_NORMAL_PRIORITY_CLASS,
            Priority::High => t::HIGH_PRIORITY_CLASS,
            Priority::Realtime => t::REALTIME_PRIORITY_CLASS,
        }
    }

    #[cfg(windows)]
    fn of_class(class: u32) -> Priority {
        Priority::ALL.into_iter().find(|level| level.class() == class).unwrap_or(Priority::Normal)
    }
}

fn needs_root() -> &'static str {
    if cfg!(target_os = "macos") { NEEDS_ROOT_MAC } else { NEEDS_ROOT }
}

/// The level process `pid` runs at now. `started` (whole seconds) is checked against the process first where the
/// system allows it (Windows), so a number reused since the table was read is never touched.
pub fn priority_of(pid: u32, started: Option<i64>) -> io::Result<Priority> {
    #[cfg(windows)]
    {
        use crate::windows::{Access, Handle};
        let handle = Handle::open(pid, Access::Read)?;
        check_same(&handle, started)?;
        Ok(Priority::of_class(handle.priority_class()?))
    }
    #[cfg(unix)]
    {
        let _ = started;
        Ok(Priority::of_nice(crate::unix::nice(pid)?))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (pid, started);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Sets process `pid` to `level` (checked as [`priority_of`] is).
pub fn set_priority(pid: u32, started: Option<i64>, level: Priority) -> io::Result<()> {
    #[cfg(windows)]
    {
        use crate::windows::{Access, Handle};
        let handle = Handle::open(pid, Access::SetPriority)?;
        check_same(&handle, started)?;
        handle.set_priority_class(level.class())
    }
    #[cfg(unix)]
    {
        let _ = started;
        crate::unix::set_nice(pid, level.nice())
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (pid, started, level);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
fn check_same(handle: &crate::windows::Handle, started: Option<i64>) -> io::Result<()> {
    match (started, handle.started()) {
        (Some(expected), Ok(actual)) if (expected - actual).unsigned_abs() >= crate::table::SAME_START.as_secs() => {
            Err(io::ErrorKind::NotFound.into()) // another process has its number now
        }
        _ => Ok(()),
    }
}

/// One look at a server's processes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// How many there are.
    pub processes: usize,
    /// How many were set (on Linux: had at least one thread set).
    pub changed: usize,
    /// The lowest level any of them runs at now (`None` when none could be read).
    pub got: Option<Priority>,
    /// Why one couldn't be set, when the system refused.
    pub denied: Option<String>,
}

/// What setting one process (or one of its threads) came to.
enum Set {
    /// Gone meanwhile.
    Gone,
    /// The system refused.
    Denied,
    /// It runs at `now`; `changed` when it was set.
    Runs { now: Priority, changed: bool },
}

fn set_one(pid: u32, started: Option<i64>, level: Priority) -> Set {
    let denied = |error: &io::Error| error.kind() == io::ErrorKind::PermissionDenied;
    let before = match priority_of(pid, started) {
        Ok(before) => before,
        Err(error) if denied(&error) => return Set::Denied,
        Err(_) => return Set::Gone,
    };
    if before == level {
        return Set::Runs { now: before, changed: false };
    }
    match set_priority(pid, started, level) {
        // Windows gives High to a Realtime it won't allow, and says nothing: what it got is read back.
        Ok(()) => {
            let now = priority_of(pid, started).unwrap_or(level);
            Set::Runs { now, changed: now != before }
        }
        Err(error) if denied(&error) => Set::Denied,
        Err(_) => Set::Gone,
    }
}

/// Sets `pid` and every process under it (on Linux every thread of each) to `level`, where it isn't already, and
/// reads back what each runs at. One the system refuses is counted, but not read as what it got: the host is told it
/// was refused.
pub fn apply(table: &ProcessTable, pid: u32, level: Priority) -> Outcome {
    let mut outcome = Outcome::default();
    for each in table.tree(pid) {
        let started = table.started_seconds(each);
        let mut changed = false;
        for (index, task) in std::iter::once(each).chain(table.threads(each)).enumerate() {
            let first = index == 0;
            match set_one(task, if first { started } else { None }, level) {
                Set::Gone if first => break, // the process itself has gone: not counted
                Set::Gone => {}              // a thread that ended meanwhile
                Set::Denied => {
                    outcome.denied.get_or_insert_with(|| "access denied".into());
                }
                Set::Runs { now, changed: set } => {
                    changed |= set;
                    outcome.got = Some(outcome.got.map_or(now, |got| got.min(now)));
                }
            }
            if first {
                outcome.processes += 1;
            }
        }
        outcome.changed += usize::from(changed);
    }
    outcome
}

/// The processes run below the level asked for (Windows gives High to Realtime without administrator).
pub fn short_of(level: Priority, outcome: &Outcome) -> bool {
    outcome.got.is_some_and(|got| got < level)
}

fn why_short(level: Priority, got: Priority) -> String {
    if cfg!(windows) && level == Priority::Realtime {
        return "Windows only gives Realtime to a program started as administrator".into();
    }
    if !cfg!(windows) && level > Priority::Normal {
        return needs_root().into();
    }
    format!("the system kept it at {}", got.label())
}

/// A line for Huragok's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// How much it matters.
    pub level: Level,
    /// The line, for this server.
    pub text: String,
}

/// Keeps one server's processes at its priority. [`PriorityKeeper::keep`] is called every tick and looks at most
/// every [`PriorityKeeper::LOOK_EVERY`]; what it says is said once for each run of the server. Walking a process tree takes Windows
/// about 10 ms: call it off the event loop.
#[derive(Clone, Debug, Default)]
pub struct PriorityKeeper {
    due: Option<Instant>,
    told: Option<(u32, Priority, String)>,
    now: Option<(Priority, Option<Priority>)>,
}

impl PriorityKeeper {
    /// How often a server's processes are looked at: a new game worker runs at normal until then.
    pub const LOOK_EVERY: Duration = Duration::from_secs(5);

    /// A look is due at `now` (so the caller reads the process table only then).
    pub fn due(&self, now: Instant) -> bool {
        self.due.is_none_or(|due| now >= due)
    }

    /// Keeps `pid`'s whole tree at `level` (`None`, the setting `off`: left as it starts, and not shown), if a look
    /// is due. What's to be said comes back.
    pub fn keep(&mut self, table: &ProcessTable, pid: u32, level: Option<Priority>, now: Instant) -> Option<Said> {
        let Some(level) = level else {
            self.now = None;
            return None;
        };
        if !self.due(now) {
            return None;
        }
        self.due = Some(now + PriorityKeeper::LOOK_EVERY);
        let outcome = apply(table, pid, level);
        self.report(pid, level, &outcome)
    }

    /// The server stopped: its next run is looked at as soon as it starts, and said again.
    pub fn forget(&mut self) {
        *self = PriorityKeeper::default();
    }

    /// For the Servers page: `"High priority"`, or what it runs at when that's less than asked (`""` when it isn't
    /// kept).
    pub fn text(&self) -> String {
        match self.now {
            None => String::new(),
            Some((level, None)) => format!("priority not set ({} asked)", level.label()),
            Some((level, Some(got))) if got == level => format!("{} priority", level.label()),
            Some((level, Some(got))) => format!("{} priority ({} asked)", got.label(), level.label()),
        }
    }

    /// What one look found, in words, said once for each run (`pid`) and level.
    pub fn report(&mut self, pid: u32, level: Priority, outcome: &Outcome) -> Option<Said> {
        if outcome.processes == 0 {
            return None;
        }
        self.now = Some((level, outcome.got));
        let said = match (&outcome.denied, outcome.got) {
            (Some(denied), None) => {
                let mut said = format!("couldn't set its priority to {}: {denied}", level.label());
                if !cfg!(windows) && level > Priority::Normal {
                    said.push_str(&format!("; {}", needs_root()));
                }
                said
            }
            (_, Some(got)) if short_of(level, outcome) => {
                format!("runs at {} priority, not {}: {}", got.label(), level.label(), why_short(level, got))
            }
            _ if outcome.changed > 0 => format!("its processes run at {} priority", level.label()),
            _ => return None, // as asked already (picked up after Huragok's own restart): nothing to say
        };
        let key = (pid, level, said.clone());
        if self.told.as_ref() == Some(&key) {
            return (outcome.changed > 0).then(|| Said {
                level: Level::Debug,
                text: format!("{} new process(es) set to {} priority", outcome.changed, level.label()),
            });
        }
        let level = if said.starts_with("its processes") { Level::Info } else { Level::Warning };
        self.told = Some(key);
        Some(Said { level, text: said })
    }
}
