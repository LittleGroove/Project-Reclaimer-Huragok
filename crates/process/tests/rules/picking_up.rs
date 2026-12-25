//! Picking a server back up after Huragok's own restart: by its number and its birth (X3).

use process::{Backend, Exit, Process, ProcessTable, SAME_START, is_running};
use superintendent::jiff::SignedDuration;

use crate::harness::{Folder, PATIENCE, another_birth, backend, fake, started};

#[test]
fn a_record_with_no_birth_is_the_same_process_with_its_start_time_a_second_or_two_out_never_three() {
    // A row from before schema 12, or the Python version's. Linux works a start time out from the boot time, which
    // the clock's corrections move by a second: within 1 s, servers left running weren't picked up again (the Python
    // version's audit 2026-11, 1.9).
    let me = std::process::id();
    let started = ProcessTable::of(&[me]).started(me).expect("this test is in the table");
    for off_by in [0, 1500, -2000, 2900, -2900] {
        let process = Process { pid: me, started: started + SignedDuration::from_millis(off_by), birth: None };
        assert!(is_running(process), "{off_by} ms out");
    }
    for off_by in [3000, -3000, -3_600_000] {
        let process = Process { pid: me, started: started + SignedDuration::from_millis(off_by), birth: None };
        assert!(!is_running(process), "{off_by} ms out is another process with the same number");
    }
    assert_eq!(SAME_START.as_secs(), 3);
}

#[test]
fn a_process_with_a_birth_is_known_by_it_exactly_whatever_its_start_time_says() {
    // A second Huragok whose clock was corrected since the first reads another start time: the birth is the same
    let me = std::process::id();
    let mine = ProcessTable::of(&[me]).process(me).expect("this test is in the table");
    assert!(mine.birth.is_some(), "every system Huragok runs on gives one: {mine:?}");
    for off_by in [0, 4, -4, 3600, -86_400] {
        assert!(is_running(Process { started: mine.started + SignedDuration::from_secs(off_by), ..mine }), "{off_by} s out");
    }
    // Another birth with this number is another process, however close the start times
    assert!(!is_running(another_birth(mine)));
}

#[test]
fn a_running_server_is_picked_up_by_number_and_start_time_and_stopped_cleanly_after_huragoks_restart() {
    let folder = Folder::new("picked-up");
    let process = {
        let (server, ends) = started(&backend(), &folder);
        std::mem::forget(ends); // left running, as Huragok closing leaves it
        server.process()
    };
    let backend = Backend::with_helper(fake()); // Huragok started again
    let mut server = backend.pick_up(process, folder.console(), None).expect("picked up");
    let _ends = crate::harness::Ends(process);
    assert!(!server.is_child() && server.process() == process);
    assert!(process.birth.is_some(), "known by its birth from its start: {process:?}");
    assert!(server.poll().is_none());
    backend.stop(&mut server).expect("the stop is sent to a process it didn't start");
    let exited = server.wait(PATIENCE).expect("it stops");
    assert_eq!(exited.exit, None); // not its child: how it ended can't be known
    assert!(exited.lines.iter().any(|line| line == "Stopping every server... All servers stopped."), "{:?}", exited.lines);
}

#[test]
fn a_row_with_no_birth_is_picked_up_by_its_start_time_once_and_carries_its_birth_from_then_on() {
    // Schema 11's rows, and the Python version's, have no birth: today's comparison this once
    let folder = Folder::new("no-birth");
    let backend = backend();
    let (server, _ends) = started(&backend, &folder);
    let real = server.process();
    let before = Process { birth: None, ..real };
    let picked = Backend::with_helper(fake()).pick_up(before, folder.console(), None).expect("picked up by its start time");
    assert_eq!(picked.process(), real, "its birth filled in, for the row to be written again");
    // A row from before naming a start time a stranger's: not picked up, as before
    let stranger = Process { started: real.started - SignedDuration::from_hours(1), ..before };
    assert!(Backend::with_helper(fake()).pick_up(stranger, folder.console(), None).is_none());
    // A row with another birth: not picked up, however close its start time
    assert!(Backend::with_helper(fake()).pick_up(another_birth(real), folder.console(), None).is_none());
}

#[test]
fn a_server_whose_process_has_gone_isnt_picked_up() {
    let folder = Folder::new("gone");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let process = server.process();
    backend.end(&mut server, PATIENCE).unwrap();
    assert!(!is_running(process));
    assert!(backend.pick_up(process, folder.console(), None).is_none());
}

#[cfg(unix)]
#[test]
fn a_zombie_counts_as_dead() {
    // A process that has ended and waits to be collected still has its number and its start time.
    let mut child = std::process::Command::new(fake()).spawn().unwrap(); // prints its usage and exits
    let pid = child.id();
    let table = ProcessTable::of(&[pid]);
    let started = table.started(pid).unwrap_or_else(superintendent::jiff::Timestamp::now);
    let process = Process { pid, started, birth: table.birth(pid) }; // its birth even as a zombie
    crate::harness::wait_for("it to end, uncollected", || !is_running(process));
    if cfg!(target_os = "linux") {
        assert!(ProcessTable::of(&[pid]).birth(pid).is_some_and(|birth| Some(birth) == process.birth), "same birth, still dead");
    }
    assert!(std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| stat.contains(") Z ")));
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

/// Linux: a process whose main thread has ended while another of its threads is still at work (as one stuck in a
/// disk's wait, or on a network drive that has gone) shows as a zombie, yet still holds its files, the data folder's
/// lock among them: it runs until that thread ends too, then it's dead (decided 24 December 2026). The process is
/// `python3` ending its own main thread with `pthread_exit` through `ctypes`, its other thread waiting for a file this
/// test makes; skipped, saying so, where there's no `python3`.
#[cfg(target_os = "linux")]
#[test]
fn a_zombie_whose_other_thread_is_still_at_work_runs_until_that_thread_ends() {
    const SCRIPT: &str = "import ctypes, os, sys, threading, time\n\
        def wait():\n    while not os.path.exists(sys.argv[1]):\n        time.sleep(0.02)\n\
        threading.Thread(target=wait).start()\n\
        ctypes.CDLL(None).pthread_exit(None)\n";
    let folder = Folder::new("zombie-thread");
    let end = folder.path().join("end now");
    std::fs::create_dir_all(folder.path()).unwrap();
    let spawned = std::process::Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(SCRIPT)
        .arg(&end)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let child = match spawned {
        Ok(child) => child,
        Err(error) => {
            eprintln!("skipped: python3 couldn't be run here ({error})");
            return;
        }
    };
    // Ended however this test ends (a failed assertion included): its other thread would wait for the file for ever
    struct Ends(std::process::Child, std::path::PathBuf);
    impl Drop for Ends {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.1, b"");
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut child = Ends(child, end.clone());
    let pid = child.0.id();
    let process = ProcessTable::of(&[pid]).process(pid).expect("it runs");
    // Its main thread ends; the other waits
    let leader = || std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    crate::harness::wait_for("its main thread to end", || leader().contains(") Z "));
    let others = std::fs::read_dir(format!("/proc/{pid}/task")).unwrap().count();
    assert!(others >= 2, "the other thread is still there: {others} tasks");
    assert!(is_running(process), "a zombie with a thread still at work runs: {}", leader());
    assert_eq!(ProcessTable::of(&[pid]).process(pid).and_then(|seen| seen.birth), process.birth, "known by its birth still");
    // That thread ends: the whole process has, waiting to be collected
    std::fs::write(&end, b"").unwrap();
    crate::harness::wait_for("it to end, uncollected", || !is_running(process));
    assert_eq!(child.0.wait().unwrap().code(), Some(0));
}

#[test]
fn an_exit_is_said_with_this_runs_lines_alone() {
    // The run before is in the database: an exit's lines are this run's, from its start line on.
    let folder = Folder::new("exit-lines");
    let console = folder.console();
    std::fs::create_dir_all(console.path().parent().unwrap()).unwrap();
    std::fs::write(console.path(), (0..100).map(|n| format!("old {n}\n")).collect::<String>()).unwrap();
    folder.mark("fake_crash_on_start");
    let mut server = backend().launch(&folder.launch()).unwrap().server;
    let exited = server.wait(PATIENCE).expect("it exits");
    assert_eq!(exited.exit, Some(Exit::Code(2)));
    assert!(superintendent::is_start_line(&exited.lines[0]), "{:?}", exited.lines);
    assert!(!exited.lines.iter().any(|line| line.starts_with("old ")), "{:?}", exited.lines);
    assert_eq!(exited.lines.last().unwrap(), "[Alpha] stopped: its game met an error it could not recover from");
    assert_eq!(superintendent::since_start(exited.lines.clone()), exited.lines[1..], "what the machine keeps: all of it");
}

#[test]
fn a_supervisor_its_file_names_is_it_only_if_it_had_started_by_the_files_last_write() {
    // A stopped server's supervision.json still names its supervisor, and Windows hands that number to the next
    // process at once: another server's game, or `dedicated check`, which run the program too (audit 2026-12-07, E1).
    // The stand-in as the program's file, a process of it running (a worker, waiting on what it reads)
    let folder = Folder::new("named");
    let program = folder.path().join(if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" });
    std::fs::copy(fake(), &program).unwrap();
    // Started as soon as it's written: on Linux a child another test's thread forked meanwhile can hold the copy busy
    // for a moment ("Text file busy", a WSL full run, 2026-12-23)
    let mut running = process::spawn_when_free(
        std::process::Command::new(&program)
            .arg("worker")
            .current_dir(folder.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null()),
    )
    .unwrap();
    let pid = running.id();
    // Under load the table read just after the start can miss it (a WSL full run, 2026-12-23): waited for
    let mut seen = None;
    crate::harness::wait_for("the worker in the process table", || {
        seen = ProcessTable::of(&[pid]).process(pid);
        seen.is_some()
    });
    let _ends = crate::harness::Ends(seen.expect("it runs"));
    crate::harness::wait_for("the worker to run the program", || process::runs_the_program(pid));
    // A file written after it started names it; one written before it started (its number another's then) doesn't
    let now = superintendent::jiff::Timestamp::now();
    assert_eq!(process::still_its_supervisor(pid, now).map(|p| p.pid), Some(pid));
    for before in [SignedDuration::from_hours(1), SignedDuration::from_secs(10)] {
        assert_eq!(process::still_its_supervisor(pid, now - before), None, "written {before:?} before it started");
    }
    // A process that isn't the program never is, whenever the file was written
    let me = std::process::id();
    assert_eq!(process::still_its_supervisor(me, now), None);
    drop(running.stdin.take());
    let _ = running.wait();
}

#[test]
fn started_by_is_exact_on_windows_and_within_same_start_elsewhere() {
    use process::{Birth, started_by};
    use superintendent::jiff::Timestamp;
    let at = Timestamp::from_second(1_796_090_800).unwrap();
    // Windows: its creation time, 100 ns since 1601, against the write's
    let filetime = |at: Timestamp| u64::try_from(at.as_nanosecond() / 100 + 116_444_736_000_000_000).unwrap();
    let windows = |created: u64| Process { pid: 6700, started: at, birth: Some(Birth::Windows { created }) };
    assert!(started_by(windows(filetime(at)), at));
    assert!(started_by(windows(filetime(at) - 1), at));
    assert!(!started_by(windows(filetime(at) + 1), at), "a number taken 100 ns after the write is another process's");
    // Elsewhere: whole seconds within 3 s (a number comes round again only after every other one)
    let linux = |started: Timestamp| Process { pid: 6700, started, birth: None };
    assert!(started_by(linux(at - SignedDuration::from_hours(5)), at));
    assert!(started_by(linux(at + SignedDuration::from_millis(2900)), at), "a clock's correction");
    assert!(!started_by(linux(at + SignedDuration::from_secs(4)), at));
}
