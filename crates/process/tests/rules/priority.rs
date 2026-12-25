//! Process priority, kept on a server's whole process tree.

use std::time::{Duration, Instant};

use process::{Outcome, Priority, PriorityKeeper, ProcessTable, apply, priority_of};
use superintendent::Level;

use crate::harness::{Folder, PATIENCE, alive, backend, started, wait_for, worker_pid};

/// Windows doesn't hand above normal on to a process's own processes (only idle and below normal), so a new one
/// shows that the keeper looks again. Linux and macOS hand every nice value on, and only root may raise one.
const LEVEL: Priority = if cfg!(windows) { Priority::AboveNormal } else { Priority::BelowNormal };

/// The level each process in `pid`'s tree runs at, and on Linux each of their threads (a nice value is a thread's
/// there), read one by one; one that has gone meanwhile is left out.
fn levels(pid: u32) -> Vec<Priority> {
    let table = ProcessTable::read();
    let tasks = table.tree(pid).into_iter().flat_map(|each| std::iter::once(each).chain(table.threads(each)));
    tasks.filter_map(|task| priority_of(task, None).ok()).collect()
}

/// Whether this test may raise a priority: administrator on Windows (always allowed there below Realtime); root
/// (or CAP_SYS_NICE) elsewhere.
fn may_raise() -> bool {
    cfg!(windows) || Priority::AboveNormal.unavailable().is_none()
}

/// There are `count` processes in `pid`'s tree, and every one of them (on Linux every thread of each) runs at `level`.
fn all_at(pid: u32, level: Priority, count: usize) -> bool {
    ProcessTable::read().tree(pid).len() == count && levels(pid).iter().all(|each| *each == level)
}

#[test]
fn every_process_in_a_servers_tree_is_set_and_new_ones_are_found() {
    let folder = Folder::new("priority-tree");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let pid = server.process().pid;
    // `dedicated`, its worker, and on Windows the console host of its hidden console, as the real server has.
    let count = ProcessTable::read().tree(pid).len();
    assert!(count >= 2, "{count}");
    if cfg!(target_os = "linux") {
        // Its threads (the stop handler's, at least) are its own, never processes of its tree.
        assert!(!ProcessTable::read().threads(pid).is_empty());
    }
    let start = Instant::now();
    let mut keeper = PriorityKeeper::default();
    let said = keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start);
    wait_for("every process at the level", || all_at(pid, LEVEL, count));
    // Said, unless they ran at it already (a runner that runs everything at it).
    let info = process::Said { level: Level::Info, text: format!("its processes run at {} priority", LEVEL.label()) };
    assert!(said.is_none_or(|said| said == info));
    assert_eq!(keeper.text(), format!("{} priority", LEVEL.label()));
    assert_eq!(apply(&ProcessTable::read(), pid, LEVEL).changed, 0); // as asked already: nothing set

    folder.mark("fake_new_worker"); // a new game: a new worker, at normal on Windows until the next look
    wait_for("its second worker", || ProcessTable::read().tree(pid).len() == count + 1);
    assert!(keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start + Duration::from_secs(1)).is_none()); // not due
    keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start + PriorityKeeper::LOOK_EVERY);
    wait_for("every process at the level, the new one too", || all_at(pid, LEVEL, count + 1));

    let back = apply(&ProcessTable::read(), pid, Priority::Normal);
    if may_raise() {
        assert_eq!(back.changed, count + 1);
        assert!(all_at(pid, Priority::Normal, count + 1));
    } else {
        // Only root raises a nice value on Linux and macOS: refused, and said.
        assert_eq!((back.changed, back.denied.as_deref(), back.got), (0, Some("access denied"), None));
        assert!(all_at(pid, LEVEL, count + 1));
    }
    backend.end(&mut server, PATIENCE).unwrap();
    assert_eq!(apply(&ProcessTable::read(), pid, LEVEL), Outcome::default()); // gone: nothing to look at
}

#[test]
fn the_keeper_looks_at_most_every_five_seconds() {
    let folder = Folder::new("priority-often");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let pid = server.process().pid;
    let start = Instant::now();
    let mut keeper = PriorityKeeper::default();
    assert!(keeper.due(start));
    keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start);
    wait_for("it at the level", || priority_of(pid, None).ok() == Some(LEVEL));
    // Moved off it by hand: further down (Linux and macOS let anyone lower a priority, never raise one).
    process::set_priority(pid, None, Priority::Idle).unwrap();
    assert!(!keeper.due(start + Duration::from_millis(4900)));
    keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start + Duration::from_millis(4900));
    assert_eq!(priority_of(pid, None).unwrap(), Priority::Idle); // not looked at again yet
    if may_raise() {
        keeper.keep(&ProcessTable::read(), pid, Some(LEVEL), start + PriorityKeeper::LOOK_EVERY);
        wait_for("it back at the level", || priority_of(pid, None).ok() == Some(LEVEL));
    }
    backend.end(&mut server, PATIENCE).unwrap();
}

#[test]
fn off_leaves_a_server_as_it_starts_and_shows_nothing() {
    let folder = Folder::new("priority-off");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let pid = server.process().pid;
    let worker = worker_pid(&folder);
    assert!(alive(worker));
    let before = levels(pid);
    let mut keeper = PriorityKeeper::default();
    assert!(keeper.keep(&ProcessTable::read(), pid, None, Instant::now()).is_none());
    assert_eq!(levels(pid), before);
    assert_eq!(keeper.text(), "");
    backend.end(&mut server, PATIENCE).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_gives_high_to_a_realtime_it_wont_allow_and_says_why() {
    if Priority::Realtime.unavailable().is_none() {
        return; // run as administrator: Windows allows it
    }
    let folder = Folder::new("priority-realtime");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let pid = server.process().pid;
    use process::short_of;
    let outcome = apply(&ProcessTable::read(), pid, Priority::Realtime);
    assert_eq!((outcome.got, outcome.denied.as_deref()), (Some(Priority::High), None));
    assert!(short_of(Priority::Realtime, &outcome));
    assert!(Priority::Realtime.unavailable().unwrap().contains("administrator"));
    assert_eq!(Priority::High.unavailable(), None);
    let said = PriorityKeeper::default().report(pid, Priority::Realtime, &outcome).unwrap();
    assert_eq!(said.level, Level::Warning);
    assert_eq!(said.text, "runs at High priority, not Realtime: Windows only gives Realtime to a program started as administrator");
    backend.end(&mut server, PATIENCE).unwrap();
}

#[test]
fn the_keeper_says_each_outcome_once_a_run() {
    let outcome = |processes, changed, got, denied: Option<&str>| Outcome {
        processes,
        changed,
        got,
        denied: denied.map(str::to_string),
    };
    let high = Some(Priority::High);
    let mut keeper = PriorityKeeper::default();
    let first = keeper.report(100, Priority::High, &outcome(4, 4, high, None)).unwrap();
    assert_eq!((first.level, first.text.as_str()), (Level::Info, "its processes run at High priority"));
    let quiet = keeper.report(100, Priority::High, &outcome(5, 1, high, None)).unwrap(); // a new game worker
    assert_eq!((quiet.level, quiet.text.as_str()), (Level::Debug, "1 new process(es) set to High priority"));
    assert_eq!(keeper.report(100, Priority::High, &outcome(4, 0, high, None)), None);
    assert_eq!(keeper.text(), "High priority");

    keeper.forget();
    assert_eq!(keeper.report(200, Priority::High, &outcome(4, 0, high, None)), None); // picked up as it was
    assert_eq!(keeper.text(), "High priority");

    let mut beta = PriorityKeeper::default();
    let refused = outcome(1, 0, None, Some("access denied"));
    let said = beta.report(300, Priority::High, &refused).unwrap();
    let suffix = if cfg!(windows) {
        ""
    } else if cfg!(target_os = "macos") {
        "; above normal needs root on macOS"
    } else {
        "; above normal needs root or CAP_SYS_NICE (in Docker, --cap-add SYS_NICE)"
    };
    assert_eq!((said.level, said.text), (Level::Warning, format!("couldn't set its priority to High: access denied{suffix}")));
    assert_eq!(beta.report(300, Priority::High, &refused), None); // once
    assert_eq!(beta.text(), "priority not set (High asked)");

    let mut gamma = PriorityKeeper::default();
    let said = gamma.report(400, Priority::Realtime, &outcome(4, 4, high, None)).unwrap();
    assert!(said.text.starts_with("runs at High priority, not Realtime: "), "{}", said.text);
    assert_eq!(gamma.text(), "High priority (Realtime asked)");
    assert!(gamma.keep(&ProcessTable::default(), 400, None, Instant::now()).is_none()); // off: left alone, not shown
    assert_eq!(gamma.text(), "");
    assert_eq!(gamma.report(400, Priority::High, &Outcome::default()), None); // nothing found: nothing to say
}

#[test]
fn high_is_the_default_on_windows_normal_elsewhere_and_each_level_has_its_word_and_its_label() {
    // Above normal needs root on Linux and macOS, which Huragok never is (D18): decided 22 December 2026
    assert_eq!(Priority::DEFAULT, if cfg!(windows) { Priority::High } else { Priority::Normal });
    assert_eq!(Priority::DEFAULT.unavailable(), None, "the default is always given");
    let words: Vec<&str> = Priority::ALL.iter().map(|level| level.word()).collect();
    assert_eq!(words, ["realtime", "high", "above_normal", "normal", "below_normal", "idle"]);
    for level in Priority::ALL {
        assert_eq!(Priority::from_word(level.word()), Some(level));
    }
    assert_eq!(Priority::from_word("off"), None); // no priority at all: Option<Priority>
    assert_eq!(Priority::from_word("turbo"), None);
    assert_eq!(Priority::BelowNormal.label(), "Below normal");
    assert!(Priority::Idle < Priority::Normal && Priority::High < Priority::Realtime);
}

#[test]
fn a_nice_value_reads_as_the_nearest_level_at_or_below_it() {
    // Read robustly: a level is never reported higher than the process really runs at.
    let read: Vec<(i32, Priority)> = [-20, -15, -10, -6, -5, -1, 0, 3, 5, 6, 19].map(|nice| (nice, Priority::of_nice(nice))).into();
    use Priority::*;
    assert_eq!(
        read,
        [
            (-20, Realtime),
            (-15, High),
            (-10, High),
            (-6, AboveNormal),
            (-5, AboveNormal),
            (-1, Normal),
            (0, Normal),
            (3, BelowNormal),
            (5, BelowNormal),
            (6, Idle),
            (19, Idle)
        ]
    );
    for level in Priority::ALL {
        assert_eq!(Priority::of_nice(level.nice()), level);
    }
}
