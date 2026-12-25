//! The system's process table: who runs, since when, started by whom. A process is known by its number **and** its
//! start (X3), because a number is reused once its process has gone.
//!
//! **One way to tell a process is the same one** ([`same_process`], through [`ProcessTable::is_running`] and
//! [`is_running`]): by its [`Birth`], what its system recorded as it made it, compared exactly. Never by its start
//! time on the wall clock, except for a record that has no birth (one from before schema 12, or the Python
//! version's), and then within [`SAME_START`]:
//!
//! | System  | Its birth | Read from |
//! |---------|-----------|-----------|
//! | Linux   | the boot's id and the clock ticks from boot to its start | `/proc/sys/kernel/random/boot_id`, `/proc/<pid>/stat`'s 22nd field |
//! | Windows | its creation time, a FILETIME (100 ns since 1601) | `GetProcessTimes` on a handle to it |
//! | macOS   | the start the kernel recorded, whole seconds | `proc_pidinfo`'s `pbi_start_tvsec`, as `sysinfo` reads it |
//!
//! Linux's start time on the wall clock is worked out from the boot time, which every correction of the clock moves
//! (WSL's moved 2 s in half a minute under load, 3 December 2026): a second Huragok, an update or a restart after the
//! first, worked out another and took its own server for one started some other way. The ticks and the boot's id
//! never move. Windows' and macOS's are recorded once by the system, as the process is made.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use superintendent::jiff::Timestamp;
use superintendent::{Birth, Process};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

/// How far apart a record's start time on the wall clock and the system's may be, for a record that has no
/// [`Birth`] to go by (one from before schema 12, or the Python version's lock and servers). The table gives whole
/// seconds, and Linux works a start time out from the boot time, which the clock's corrections move by a second
/// between two Huragoks: within 1 s, servers left running weren't picked up again (the Python version's audit
/// 2026-11, 1.9). A number reused within 3 s of the first process's start would need that process to have ended at
/// once.
pub const SAME_START: Duration = Duration::from_secs(3);

/// Whether `seen`, a process as the system shows it now, is `kept`, a process recorded before (X3): the same number,
/// and the same [`Birth`], exactly, when both have one. A record with no birth (from before schema 12, or the Python
/// version's), or a process whose birth the system wouldn't give, falls back to their start times on the wall
/// clock, within [`SAME_START`]. The one way every part of Huragok tells its process from a stranger with its number.
pub fn same_process(kept: Process, seen: Process) -> bool {
    if kept.pid != seen.pid {
        return false;
    }
    match (kept.birth, seen.birth) {
        (Some(kept), Some(seen)) => kept == seen,
        _ => same_start(seen.started.as_second(), kept.started),
    }
}

/// A process's start time, whole seconds since 1970, steady within one program: for people (and for a record with no
/// birth). Linux works it out from the boot time (`/proc/stat`'s `btime`), which every correction of the clock moves:
/// WSL's moved 2 s in half a minute under load (3 December 2026). The boot time this program first read stands in for
/// each later one, so a process never seems to have started at another time within one program. Another program
/// may still read another time: what tells a process apart is its [`Birth`]. Elsewhere the start time is the
/// system's own.
fn steady(started: u64, boot: u64) -> i64 {
    static FIRST: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if !cfg!(target_os = "linux") || boot == 0 {
        return i64::try_from(started).unwrap_or(i64::MAX);
    }
    against(started, boot, *FIRST.get_or_init(|| boot))
}

/// A start time worked out from the boot time `boot`, as it would be from `first`.
fn against(started: u64, boot: u64, first: u64) -> i64 {
    let started = i64::try_from(started).unwrap_or(i64::MAX);
    started.saturating_sub(i64::try_from(boot).unwrap_or(0)).saturating_add(i64::try_from(first).unwrap_or(0))
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    parent: Option<u32>,
    /// Whole seconds since 1970.
    started: i64,
    /// The start time as the system gave it, before [`steady`]: macOS's is its birth.
    system: u64,
    /// It has ended ([`ended`]): a zombie waiting to be collected, never one another thread of which is still at work.
    gone: bool,
    /// Linux lists each thread beside the processes, with its process as its parent.
    thread: bool,
    /// Windows: the console's own host (`conhost.exe`), which a console program starts and which ends by itself once
    /// nothing is attached to its console: never a server's leftover.
    #[cfg(windows)]
    console_host: bool,
    /// What it uses now, bytes: its resident set (Task Manager's working set on Windows). `None`: the table was read
    /// without it.
    memory: Option<u64>,
}

/// A mebibyte, the unit `watchdog.memory_mb` counts in (the Python version's `memory_mb` too).
const MB: f64 = 1_048_576.0;

/// Linux: this boot's id, read once (a program never outlives its boot).
#[cfg(target_os = "linux")]
fn boot_id() -> Option<u128> {
    static BOOT: std::sync::OnceLock<Option<u128>> = std::sync::OnceLock::new();
    *BOOT.get_or_init(|| {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().and_then(|text| Birth::boot_id(&text))
    })
}

/// `/proc/<pid>/stat`'s 22nd field: the clock ticks from boot to the process's start. Its 2nd, the program's name in
/// brackets, may hold spaces and brackets of its own, so the fields are counted from the last `)` (the 3rd is the
/// first after it).
#[cfg(any(target_os = "linux", test))]
fn ticks_of(stat: &str) -> Option<u64> {
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(22 - 3)?.parse().ok()
}

/// A `/proc/<pid>/stat` line's state, the field after the program's name in brackets (which may hold spaces and
/// brackets of its own): `R`, `S`, `D`, `Z`, `X`…
#[cfg(any(target_os = "linux", test))]
fn state_of(stat: &str) -> Option<char> {
    stat.rsplit_once(')')?.1.split_whitespace().next()?.chars().next()
}

/// Whether a process whose first thread, `leader` (its number), has ended still runs: another of its threads (`tasks`,
/// each with its state, as `/proc/<pid>/task/` lists them) hasn't ended, its state neither `Z` nor `X`. Linux shows a
/// process whose main thread has ended as a zombie while another thread of it is still at work (stuck in a disk's wait,
/// on a network drive that has gone), and it still holds its files, the data folder's lock among them: it counts as
/// running (the handover's corner case, decided 24 December 2026). A zombie with no thread left at work has ended (a
/// server that exited, waiting to be collected).
#[cfg(any(target_os = "linux", test))]
fn still_at_work(leader: u32, tasks: &[(u32, char)]) -> bool {
    tasks.iter().any(|&(task, state)| task != leader && !matches!(state, 'Z' | 'X' | 'x'))
}

/// Linux: each thread of process `pid` and its state, from `/proc/<pid>/task/<tid>/stat`.
#[cfg(target_os = "linux")]
fn task_states(pid: u32) -> Vec<(u32, char)> {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return Vec::new() };
    tasks
        .flatten()
        .filter_map(|task| {
            let number = task.file_name().to_str()?.parse::<u32>().ok()?;
            let stat = std::fs::read(task.path().join("stat")).ok()?;
            Some((number, state_of(&String::from_utf8_lossy(&stat))?))
        })
        .collect()
}

/// Whether a process the system shows as `status` has ended: a dead one has, and a zombie unless it's a process (not
/// one of Linux's thread entries, `thread`) another thread of which is still at work ([`still_at_work`]: Linux alone
/// shows such a process as a zombie). macOS and Windows show a process whose main thread has ended as running until
/// its last thread has.
fn ended(pid: u32, status: ProcessStatus, thread: bool) -> bool {
    match status {
        ProcessStatus::Dead => true,
        ProcessStatus::Zombie => {
            #[cfg(target_os = "linux")]
            {
                thread || !still_at_work(pid, &task_states(pid))
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (pid, thread);
                true
            }
        }
        _ => false,
    }
}

/// Process `pid`'s birth, read from the system now; `system` is the table's start time for it (macOS's birth).
fn birth_of(pid: u32, system: u64) -> Option<Birth> {
    #[cfg(target_os = "linux")]
    {
        let _ = system;
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        Some(Birth::Linux { boot: boot_id()?, ticks: ticks_of(&String::from_utf8_lossy(&stat))? })
    }
    #[cfg(windows)]
    {
        use crate::windows::{Access, Handle};
        let _ = system;
        let created = Handle::open(pid, Access::Read).and_then(|handle| handle.created()).ok()?;
        Some(Birth::Windows { created })
    }
    #[cfg(target_os = "macos")]
    {
        let _ = pid;
        (system > 0).then_some(Birth::MacOs { seconds: system })
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = (pid, system);
        None
    }
}

/// One look at the system's processes.
#[derive(Debug, Default)]
pub struct ProcessTable {
    entries: HashMap<u32, Entry>,
}

impl ProcessTable {
    /// Every process on this machine: about a millisecond for each hundred.
    pub fn read() -> ProcessTable {
        ProcessTable::load(ProcessesToUpdate::All, false)
    }

    /// Every process on this machine with the memory each uses now, for [`ProcessTable::tree_memory_mb`]: what the
    /// watchdog's memory case reads once a minute (E8's PROPOSED 1, decided 4 December 2026).
    pub fn with_memory() -> ProcessTable {
        ProcessTable::load(ProcessesToUpdate::All, true)
    }

    /// Only these processes (for one server's liveness: cheaper than the whole table).
    pub fn of(pids: &[u32]) -> ProcessTable {
        let pids: Vec<Pid> = pids.iter().map(|&pid| Pid::from_u32(pid)).collect();
        ProcessTable::load(ProcessesToUpdate::Some(&pids), false)
    }

    fn load(which: ProcessesToUpdate<'_>, memory: bool) -> ProcessTable {
        let Ok(mut system) = System::new() else { return ProcessTable::default() };
        let boot = System::boot_time().unwrap_or(0);
        let kind = if memory { ProcessRefreshKind::nothing().with_memory() } else { ProcessRefreshKind::nothing() };
        system.refresh_processes_specifics(which, true, kind);
        let entries = system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let entry = Entry {
                    parent: process.parent().map(Pid::as_u32),
                    started: steady(process.start_time(), boot),
                    system: process.start_time(),
                    gone: ended(pid.as_u32(), process.status(), process.thread_kind().is_some()),
                    thread: process.thread_kind().is_some(),
                    #[cfg(windows)]
                    console_host: process.name().eq_ignore_ascii_case("conhost.exe"),
                    memory: memory.then(|| process.memory()),
                };
                (pid.as_u32(), entry)
            })
            .collect();
        ProcessTable { entries }
    }

    /// What process `pid` and every process it started use now ([`ProcessTable::tree`]), in MB of 1,048,576 bytes:
    /// each one's resident set, as Task Manager's Memory column adds a server's processes up (the Python version's
    /// `memory_mb`, its whole tree's RSS). `None` when `pid` isn't running, or the table was read without memory
    /// ([`ProcessTable::with_memory`] reads it).
    pub fn tree_memory_mb(&self, pid: u32) -> Option<f64> {
        let tree = self.tree(pid);
        if tree.is_empty() {
            return None;
        }
        let mut bytes = 0u64;
        for member in tree {
            bytes = bytes.saturating_add(self.entries.get(&member)?.memory?);
        }
        Some(bytes as f64 / MB)
    }

    /// When process `pid` started, if it's in the table and hasn't ended ([`ended`]).
    pub fn started(&self, pid: u32) -> Option<Timestamp> {
        self.entries.get(&pid).filter(|entry| !entry.gone).and_then(|entry| Timestamp::from_second(entry.started).ok())
    }

    /// Process `pid` as it's known from now on, if it's in the table and hasn't ended ([`ended`]): its number, its start time on
    /// the wall clock and its [`Birth`] (read from the system now; `None` when it wouldn't say).
    pub fn process(&self, pid: u32) -> Option<Process> {
        let entry = self.entries.get(&pid).filter(|entry| !entry.gone)?;
        let started = Timestamp::from_second(entry.started).ok()?;
        Some(Process { pid, started, birth: birth_of(pid, entry.system) })
    }

    /// Process `pid`'s [`Birth`], read from the system now, if it's in the table and the system says.
    pub fn birth(&self, pid: u32) -> Option<Birth> {
        self.entries.get(&pid).and_then(|entry| birth_of(pid, entry.system))
    }

    /// The process that started process `pid`, while it still runs (Windows keeps a parent's number after it has
    /// gone, and the number may since be another process's: one that started later isn't its parent).
    pub fn parent(&self, pid: u32) -> Option<Process> {
        let entry = self.entries.get(&pid)?;
        let parent = entry.parent.filter(|&parent| parent != pid)?;
        self.entries.get(&parent).filter(|up| up.started <= entry.started)?;
        self.process(parent)
    }

    /// That process, the same one, still runs: its number is in the table, it hasn't ended (a zombie that waits to be
    /// collected is dead; on Linux one another thread of which is still at work runs, [`still_at_work`]), and it's the
    /// one recorded ([`same_process`]: its birth, exactly).
    pub fn is_running(&self, process: Process) -> bool {
        self.process(process.pid).is_some_and(|seen| same_process(process, seen))
    }

    /// Process `pid` and every process it started, down every level: `pid` first, then each process before the ones
    /// it started. Processes only, never their threads (Linux lists those too). A process counts as another's child
    /// only if it started no earlier, since Windows keeps a parent's number after the parent has gone, and the number
    /// may since belong to another process. Empty when `pid` isn't running.
    pub fn tree(&self, pid: u32) -> Vec<u32> {
        if self.entries.get(&pid).is_none_or(|entry| entry.thread) {
            return Vec::new();
        }
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&child, entry) in &self.entries {
            if entry.thread {
                continue;
            }
            let Some(parent) = entry.parent.filter(|&parent| parent != child) else { continue };
            if self.entries.get(&parent).is_some_and(|up| entry.started >= up.started) {
                children.entry(parent).or_default().push(child);
            }
        }
        let mut tree = vec![pid];
        let mut seen = HashSet::from([pid]);
        let mut at = 0;
        while let Some(&parent) = tree.get(at) {
            let mut below = children.remove(&parent).unwrap_or_default();
            below.sort_unstable();
            for child in below {
                if seen.insert(child) {
                    tree.push(child);
                }
            }
            at += 1;
        }
        tree
    }

    /// Process `pid`'s threads besides its first (which has its number), in order. Only Linux lists them, and only
    /// Linux needs them: there a nice value belongs to each thread, so a priority is set on every one. Empty
    /// elsewhere.
    pub fn threads(&self, pid: u32) -> Vec<u32> {
        let mut threads: Vec<u32> = self
            .entries
            .iter()
            .filter(|&(&task, entry)| entry.thread && task != pid && entry.parent == Some(pid))
            .map(|(&task, _)| task)
            .collect();
        threads.sort_unstable();
        threads
    }

    /// Start time in whole seconds since 1970, for the checks made just before acting on a number.
    pub(crate) fn started_seconds(&self, pid: u32) -> Option<i64> {
        self.entries.get(&pid).map(|entry| entry.started)
    }

    /// What `gone`, a process that has ended, left running of its own: every process it started that still runs, and
    /// every one those started, the ones they started first (the order they're ended in). A child is one whose
    /// parent is its number and that started no earlier than it, as Windows keeps a parent's number after it has gone;
    /// and if that number is another process's now, one that started before that one (whose children are its own).
    /// Its console's host isn't one: it ends by itself once nothing is attached.
    #[cfg(windows)]
    pub(crate) fn leftovers(&self, gone: Process) -> Vec<u32> {
        let now_its = self.process(gone.pid).filter(|now| !same_process(gone, *now));
        let mut children: Vec<u32> = self
            .entries
            .iter()
            .filter(|&(&pid, entry)| {
                !entry.thread && !entry.console_host && pid != gone.pid && entry.parent == Some(gone.pid)
            })
            .filter_map(|(&pid, _)| self.process(pid))
            .filter(|child| not_before(*child, gone) && now_its.is_none_or(|now| before(*child, now)))
            .map(|child| child.pid)
            .collect();
        children.sort_unstable();
        let mut left = Vec::new();
        for child in children {
            for pid in self.tree(child) {
                if !left.contains(&pid) {
                    left.push(pid);
                }
            }
        }
        left.reverse();
        left
    }
}

/// `a` started no earlier than `b`: exactly by their births when both have one of a kind, else by whole seconds.
#[cfg(windows)]
fn not_before(a: Process, b: Process) -> bool {
    match (a.birth, b.birth) {
        (Some(Birth::Windows { created: a }), Some(Birth::Windows { created: b })) => a >= b,
        _ => a.started.as_second() >= b.started.as_second(),
    }
}

/// `a` started before `b`: exactly by their births when both have one of a kind, else a whole second before.
#[cfg(windows)]
fn before(a: Process, b: Process) -> bool {
    match (a.birth, b.birth) {
        (Some(Birth::Windows { created: a }), Some(Birth::Windows { created: b })) => a < b,
        _ => a.started.as_second() < b.started.as_second(),
    }
}

/// Whole seconds from the table against a recorded start time (which may have a fraction: the Python version's
/// records do).
pub(crate) fn same_start(seconds: i64, recorded: Timestamp) -> bool {
    let apart = (i128::from(seconds) * 1000 - i128::from(recorded.as_millisecond())).unsigned_abs();
    apart < SAME_START.as_millis()
}

/// Whether process `pid` runs Project Reclaimer's own program (`project-reclaimer.exe`,
/// `project-reclaimer-dedicated-v0.10.9.exe`, 0.10's `project-reclaimer`), by its file's name, never by a folder it
/// was run from; under wine the process is wine's, and the program's file is the first word of its command line.
/// What the program's own `supervision.json` names counts only when it is (a number reused by another program
/// doesn't). False when it isn't running or can't be told.
pub fn runs_the_program(pid: u32) -> bool {
    let Ok(mut system) = System::new() else { return false };
    let which = [Pid::from_u32(pid)];
    let refresh = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&which), true, refresh);
    let Some(process) = system.process(Pid::from_u32(pid)) else { return false };
    if ended(pid, process.status(), process.thread_kind().is_some()) {
        return false;
    }
    let mut names = vec![process.name().to_string_lossy().into_owned()];
    names.extend(process.exe().map(|exe| exe.to_string_lossy().into_owned()));
    names.extend(process.cmd().first().map(|first| first.to_string_lossy().into_owned()));
    names.iter().any(|name| is_the_programs_file(name))
}

/// Whether `process` had started by `at`, when a file naming it was last written. A program names itself only in a
/// file it writes once it runs, and a process given its number after it ended started after that write: a stopped
/// server's `supervision.json` still names its supervisor, and Windows hands the number to the next process at once,
/// another server's game or `dedicated check` among them (audit 2026-12-07, E1). Windows compares its exact creation
/// time with the write; Linux and macOS hand a number out again only after every other one, and compare whole seconds
/// within [`SAME_START`] (Linux works a start time out from a boot time the clock's corrections move).
pub fn started_by(process: Process, at: Timestamp) -> bool {
    match process.birth {
        Some(Birth::Windows { created }) => i128::from(created) <= filetime(at),
        _ => {
            let (started, at) = (i128::from(process.started.as_millisecond()), i128::from(at.as_millisecond()));
            started <= at + i128::from(SAME_START.as_secs()) * 1000
        }
    }
}

/// `at` as Windows' FILETIME: 100 ns since 1601.
fn filetime(at: Timestamp) -> i128 {
    const UNIX_EPOCH: i128 = 116_444_736_000_000_000;
    at.as_nanosecond() / 100 + UNIX_EPOCH
}

/// Whether process `pid`, named as a server's supervisor in a file last written at `written` (its
/// `supervision.json`), is still that supervisor: it runs, it's the program ([`runs_the_program`]) and it had started
/// by then ([`started_by`]): that process. `None` for a number given to another process since, whatever it runs.
pub fn still_its_supervisor(pid: u32, written: Timestamp) -> Option<Process> {
    if !runs_the_program(pid) {
        return None;
    }
    ProcessTable::of(&[pid]).process(pid).filter(|process| started_by(*process, written))
}

/// A path whose last part is the program's file: it has `reclaimer` in it.
pub(crate) fn is_the_programs_file(path: &str) -> bool {
    let path = path.replace('\\', "/");
    path.rsplit('/').next().is_some_and(|file| file.to_lowercase().contains("reclaimer"))
}

/// That process, the same one, still runs (its number **and** its birth: [`ProcessTable::is_running`]).
pub fn is_running(process: Process) -> bool {
    ProcessTable::of(&[process.pid]).is_running(process)
}

/// Windows: ends what `gone`, a server's `dedicated` that has ended, left running of its own
/// ([`ProcessTable::leftovers`]): a game worker outlives a `dedicated` that crashed or was ended alone there, and
/// keeps its port (0.10.9: "stopping only the supervisor leaves the worker running, and answering RCON", played
/// 22 November 2026). Linux and macOS end its process group instead. How many were told to end.
#[cfg(windows)]
pub(crate) fn end_leftovers_of(gone: Process) -> usize {
    let table = ProcessTable::read();
    table.leftovers(gone).into_iter().filter(|&pid| end_one(pid, table.started_seconds(pid))).count()
}

/// Ends a process and everything it started, the ones it started first (a server's game workers, then `dedicated`).
/// Nothing is done when `process` isn't running any more, or its number is another process's now. Returns how many
/// processes were told to end.
pub fn kill_tree(process: Process) -> usize {
    let table = ProcessTable::read();
    if !table.is_running(process) {
        return 0;
    }
    let tree = table.tree(process.pid);
    tree.iter().rev().filter(|&&pid| end_one(pid, table.started_seconds(pid))).count()
}

/// Ends one process at once, if it's still the one the table saw (its start time is checked on the handle first, on
/// Windows; elsewhere the look was just taken).
pub(crate) fn end_one(pid: u32, started: Option<i64>) -> bool {
    #[cfg(windows)]
    {
        use crate::windows::{Access, Handle};
        let Ok(handle) = Handle::open(pid, Access::Terminate) else { return false };
        if let (Some(expected), Ok(actual)) = (started, handle.started())
            && (expected - actual).unsigned_abs() >= SAME_START.as_secs()
        {
            return false;
        }
        handle.terminate().is_ok()
    }
    #[cfg(unix)]
    {
        let _ = started;
        crate::unix::kill(pid).is_ok()
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (pid, started);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superintendent::jiff::SignedDuration;

    #[test]
    fn a_start_time_stays_put_when_the_clocks_correction_moves_the_boot_time() {
        // Linux's start time is the boot time plus the ticks since: the clock moved 4 s, the process didn't
        let first = 1_796_362_145;
        let before = against(first + 600, first, first);
        let after = against(first + 4 + 600, first + 4, first);
        assert_eq!(before, after);
        assert!(same_start(after, Timestamp::from_second(first as i64 + 600).unwrap()));
        assert!(!same_start(first as i64 + 604, Timestamp::from_second(first as i64 + 600).unwrap()), "what the stand-in saw before");
        // Whatever this program read first, its own start keeps one time from one look to the next
        let me = std::process::id();
        let (a, b) = (ProcessTable::of(&[me]).started(me), ProcessTable::of(&[me]).started(me));
        assert!(a.is_some() && a == b);
    }

    #[test]
    fn a_second_huragok_reading_a_moved_boot_time_still_knows_its_process_by_its_birth() {
        // What E3's update test met on WSL: the Huragok put back after a failed update worked the start time out from
        // a boot time a clock correction had moved, past the 3 s allowed. Its birth is the boot's id and the ticks
        // since, which the correction doesn't touch.
        let boot = Birth::boot_id("3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71").unwrap();
        let at = Timestamp::from_second(1_796_362_745).unwrap();
        let kept = Process { pid: 4242, started: at, birth: Some(Birth::Linux { boot, ticks: 60_000 }) };
        for moved in [0, 4, -4, 3600] {
            let seen = Process { started: at + SignedDuration::from_secs(moved), ..kept };
            assert!(same_process(kept, seen), "the boot time moved {moved} s");
        }
        // Another process with its number: another start since boot, or another boot, however close the clocks
        let later = Process { birth: Some(Birth::Linux { boot, ticks: 60_001 }), ..kept };
        let rebooted = Process { birth: Some(Birth::Linux { boot: boot + 1, ticks: 60_000 }), ..kept };
        let windows = Process { birth: Some(Birth::Windows { created: 60_000 }), ..kept };
        for other in [later, rebooted, windows] {
            assert!(!same_process(kept, other), "{other:?}");
        }
        assert!(!same_process(kept, Process { pid: 4243, ..kept }), "another number");
        // A record from before schema 12 (or the Python version's) has no birth: its start time within 3 s, as before
        let before = Process { birth: None, ..kept };
        assert!(same_process(before, Process { started: at + SignedDuration::from_millis(2900), ..kept }));
        assert!(!same_process(before, Process { started: at + SignedDuration::from_secs(4), ..kept }), "what it took for a stranger");
        // And so does a process whose birth the system wouldn't give
        assert!(same_process(kept, Process { birth: None, started: at + SignedDuration::from_secs(2), ..kept }));
        assert!(!same_process(kept, Process { birth: None, started: at + SignedDuration::from_secs(5), ..kept }));
    }

    #[test]
    fn linuxs_ticks_are_the_22nd_field_counted_from_the_programs_name() {
        let plain = "1234 (dedicated) S 1 1234 1234 0 -1 4194560 2047 0 0 0 12 3 0 0 20 0 9 0 4215377 123456789 2048 18446744073709551615";
        assert_eq!(ticks_of(plain), Some(4_215_377));
        let odd = "77 (a (b) c) d) R 1 77 77 0 -1 4194560 0 0 0 0 0 0 0 0 20 0 1 0 99 1 1 1";
        assert_eq!(ticks_of(odd), Some(99), "a name with spaces and brackets of its own");
        assert_eq!(ticks_of("1234 (short) S 1 2 3"), None);
        assert_eq!(ticks_of(""), None);
    }

    #[test]
    fn this_programs_own_birth_is_read_and_the_same_from_one_look_to_the_next() {
        let me = std::process::id();
        let first = ProcessTable::of(&[me]).process(me).expect("this test is in the table");
        let again = ProcessTable::of(&[me]).process(me).unwrap();
        if cfg!(any(target_os = "linux", windows, target_os = "macos")) {
            assert!(first.birth.is_some(), "{first:?}");
        }
        assert_eq!(first.birth, again.birth);
        assert!(ProcessTable::of(&[me]).is_running(Process { started: first.started + SignedDuration::from_hours(1), ..first }), "by its birth, whatever its time");
        if let Some(birth) = first.birth {
            assert_eq!(Birth::parse(&birth.to_string()), Some(birth));
        }
    }

    /// Linux shows a process whose main thread has ended as a zombie while another thread of it is still at work (in a
    /// disk's wait, on a network drive that has gone), and it still holds its files: it runs. Once no thread of it is
    /// at work it has ended, as a server that exited and waits to be collected (decided 24 December 2026).
    #[test]
    fn a_zombie_runs_while_another_thread_of_it_is_still_at_work() {
        // As /proc/<pid>/task/<tid>/stat says them, read on WSL with a main thread ended by pthread_exit
        let leader = "341302 (python3) Z 341301 341301 341301 34821 341301 4227084 1091 0 0 0 0 0 0 0 20 0 2 0 6566054 0 0";
        let other = "341304 (python3) S 341301 341301 341301 34821 341301 4194368 4 0 0 0 0 0 0 0 20 0 2 0 6566056 91017216";
        assert_eq!(state_of(leader), Some('Z'));
        assert_eq!(state_of(other), Some('S'));
        assert_eq!(state_of("77 (a (b) c) d) D 1 77"), Some('D'), "a name with spaces and brackets of its own");
        assert_eq!(state_of("77 (short)"), None);
        assert!(still_at_work(341302, &[(341302, 'Z'), (341304, 'S')]), "another thread asleep: it runs");
        assert!(still_at_work(341302, &[(341302, 'Z'), (341304, 'D')]), "another thread in a disk's wait: it runs");
        assert!(!still_at_work(341302, &[(341302, 'Z')]), "the leader alone: ended");
        assert!(!still_at_work(341302, &[(341302, 'Z'), (341304, 'Z'), (341305, 'X')]), "every other thread ending too: ended");
        assert!(!still_at_work(341302, &[]), "nothing listed (collected meanwhile): ended");
    }

    #[test]
    fn the_program_is_known_by_its_files_name_never_its_folders() {
        assert!(is_the_programs_file(r"C:\Servers\Alpha\project-reclaimer.exe"));
        assert!(is_the_programs_file("/srv/alpha/project-reclaimer"));
        assert!(is_the_programs_file("project-reclaimer-dedicated-v0.10.9.exe"));
        assert!(!is_the_programs_file(r"C:\reclaimer\notepad.exe"), "a folder with the word in it doesn't count");
        assert!(!is_the_programs_file("/usr/bin/wine"));
        assert!(!runs_the_program(std::process::id()), "this test isn't the program");
    }
}
