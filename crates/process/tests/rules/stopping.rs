//! Stopping a server: the clean stop, the kill after it, and never touching another process.

use std::time::Duration;

use process::{Backend, Exit, Process, is_running, kill_tree};
use superintendent::jiff::{SignedDuration, Timestamp};

use crate::harness::{Folder, PATIENCE, alive, another_birth, backend, started, wait_for, worker_pid};

#[test]
fn a_clean_stop_is_ctrl_break_on_windows_and_sigint_on_posix_and_the_server_stops_itself() {
    let folder = Folder::new("clean");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let worker = worker_pid(&folder);
    backend.stop(&mut server).expect("the stop is sent");
    let exited = server.wait(PATIENCE).expect("it stops");
    assert_eq!(exited.exit, Some(Exit::Code(0)), "{:?}", exited.lines);
    // On Windows Ctrl+Break reaches its whole group, so its worker may say something after this.
    assert!(exited.lines.iter().any(|line| line == "Stopping every server... All servers stopped."), "{:?}", exited.lines);
    wait_for("its worker to end with it", || !alive(worker));
}

#[cfg(unix)]
#[test]
fn sigint_goes_to_dedicated_alone_never_its_whole_group() {
    // Sent to the whole group, each server died of the signal first and 0.10.11 started it again.
    let folder = Folder::new("alone");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    backend.stop(&mut server).unwrap();
    let exited = server.wait(PATIENCE).expect("it stops");
    assert_eq!(exited.exit, Some(Exit::Code(0)));
    assert!(!folder.said().contains(": interrupted"), "{}", folder.said());
}

#[test]
fn a_server_that_ignores_its_stop_is_ended_after_the_timeout() {
    let folder = Folder::new("ignores");
    folder.mark("fake_ignore_stop");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let worker = worker_pid(&folder);
    backend.stop(&mut server).expect("the stop is sent");
    wait_for("the stand-in to ignore it", || folder.said().contains("[Alpha] ignoring the stop"));
    assert!(server.poll().is_none());
    let exited = backend.end(&mut server, Duration::from_secs(1)).expect("it's ended");
    assert_ne!(exited.exit, Some(Exit::Code(0)));
    assert!(!is_running(server.process()));
    wait_for("its worker to be ended too", || !alive(worker));
}

#[test]
fn a_kill_ends_the_whole_process_tree() {
    let folder = Folder::new("tree");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let worker = worker_pid(&folder);
    assert!(alive(worker));
    backend.kill(&mut server);
    let exited = server.wait(PATIENCE).expect("it's ended");
    assert_ne!(exited.exit, Some(Exit::Code(0)));
    wait_for("its worker to be ended", || !alive(worker));
}

#[test]
fn a_stop_that_cant_be_sent_is_said_and_the_kill_still_ends_the_server() {
    let folder = Folder::new("unsent");
    let (mut server, _ends) = started(&backend(), &folder);
    // Windows: a helper that can't run. Elsewhere SIGINT can always be sent to a running process, so only the
    // second half (a stop for a process that has ended) applies.
    if cfg!(windows) {
        let broken = Backend::with_helper(folder.path().join("no-such-helper.exe"));
        let why = broken.stop(&mut server).unwrap_err();
        assert!(why.starts_with(&format!("couldn't send Ctrl+Break to process {}", server.process().pid)), "{why}");
        assert!(is_running(server.process()));
        broken.kill(&mut server);
    } else {
        backend().kill(&mut server);
    }
    assert!(server.wait(PATIENCE).is_some());
    assert!(backend().stop(&mut server).unwrap_err().ends_with("isn't running"));
}

#[test]
fn a_number_another_process_has_now_is_never_stopped_or_killed() {
    let folder = Folder::new("reused");
    let backend = backend();
    let (server, _ends) = started(&backend, &folder);
    let real = server.process();
    // Another birth with its number (its start time the same)
    let other = another_birth(real);
    assert!(backend.pick_up(other, folder.console(), None).is_none());
    assert_eq!(kill_tree(other), 0);
    assert!(is_running(real));
    // A record with no birth whose start time is another's
    let earlier = Process { pid: real.pid, started: real.started - SignedDuration::from_hours(1), birth: None };
    assert!(backend.pick_up(earlier, folder.console(), None).is_none());
    assert_eq!(kill_tree(earlier), 0);
    let later = Process { pid: real.pid, started: Timestamp::now() + SignedDuration::from_hours(1), birth: None };
    assert_eq!(kill_tree(later), 0);
    assert!(is_running(real));
}

#[test]
fn what_a_dedicated_that_ended_left_behind_is_told_to_end() {
    // A game worker outlives a `dedicated` that crashed, and keeps its port: Linux and macOS end its process group;
    // Windows, which has none, ended nothing until a decision of 22 December 2026 (0.10.9's worker was seen to
    // outlive its supervisor there, 22 November 2026): every process it started, and theirs
    let folder = Folder::new("leftovers");
    folder.mark("fake_orphan_worker");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let worker = worker_pid(&folder);
    folder.mark("fake_crash");
    let exited = server.wait(PATIENCE).expect("it crashes");
    assert_eq!(exited.exit, Some(Exit::Code(3)));
    let pid = server.process().pid;
    let said = if cfg!(windows) {
        format!("a process of its own outlived `dedicated` (process {pid}): ended")
    } else {
        format!("a process of its own outlived `dedicated` (process group {pid}): told to end")
    };
    assert!(exited.notes.contains(&said), "{:?}", exited.notes);
    wait_for("the leftover to end", || !alive(worker));
}

#[test]
fn a_dedicated_that_stopped_cleanly_leaves_nothing_to_end() {
    let folder = Folder::new("nothing-left");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let worker = worker_pid(&folder);
    backend.stop(&mut server).expect("the stop is sent");
    let exited = server.wait(PATIENCE).expect("it stops");
    assert!(!exited.notes.iter().any(|note| note.contains("outlived")), "{:?}", exited.notes);
    wait_for("its worker to end with it", || !alive(worker));
}
