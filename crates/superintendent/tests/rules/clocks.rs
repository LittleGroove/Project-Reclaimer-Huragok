//! The two clocks (X11) and judging a server by what it actually does (X1).

use std::time::Duration;

use superintendent::*;

use crate::harness::*;

#[test]
fn the_clock_being_set_doesnt_fail_a_start_or_change_a_wait() {
    let mut w = World::new();
    assert_eq!(w.phase(), Phase::Booting);
    w.set_clock(600); // set at boot: ten minutes on
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Booting, "not \"never answered within 30s\"");
    w.connect(1);
    assert_eq!(w.phase(), Phase::Running);
    w.restart(Restart { reason: "testing".into(), ..Restart::default() });
    w.set_clock(3600);
    w.pass(0.0);
    assert!(w.m.countdown().is_some_and(|c| !c.go), "an hour on the wall: the countdown goes on");
    w.cancel();
    w.crash(None);
    assert_eq!(w.phase(), Phase::Backoff);
    w.set_clock(-3600); // an hour back
    w.pass(4.0);
    assert_eq!(w.phase(), Phase::Backoff);
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Booting, "the 5 s backoff took 5 s");
}

#[test]
fn the_clock_being_set_doesnt_move_a_faulted_cool_down() {
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Faulted);
    w.set_clock(3 * 3600);
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Faulted, "its half hour is measured on the monotonic clock");
    assert!(!w.saw("server.fault_retry"));
    w.pass(1800.0);
    assert_eq!(w.times("server.fault_retry"), 1);
}

#[test]
fn a_daily_restart_in_the_hour_the_clocks_skip_still_happens() {
    // London, 29 March 2026: 01:00 GMT is 02:00 BST, so 01:30 is never read off the clock that night. Its instant
    // still comes. (The Python test needed time.tzset, so it never ran on Windows; this runs everywhere.)
    let config = Config { daily_restart: DailyTime::parse("01:30").unwrap(), ..config() };
    let mut w = World::up_at(config, local(d(2026, 3, 28), 0, 50), 0);
    w.pass_until(local(d(2026, 3, 29), 0, 50)); // up a day: not skipped as fresh
    for _ in 0..24 {
        w.pass(300.0);
        if w.m.record().daily_fired.is_some() {
            break;
        }
    }
    assert_eq!(w.m.record().daily_fired, Some(d(2026, 3, 29)));
}

#[test]
fn a_daily_restart_in_the_hour_the_clocks_repeat_fires_once() {
    // London, 25 October 2026: 02:00 BST is 01:00 GMT, so 01:30 comes twice. It fires at the first, once.
    let config = Config { daily_restart: DailyTime::parse("01:30").unwrap(), ..config() };
    let mut w = World::up_at(config, local(d(2026, 10, 24), 0, 0), 0);
    w.pass_until(local(d(2026, 10, 25), 0, 0));
    let mut fired_at = Vec::new();
    for _ in 0..48 {
        w.pass(300.0);
        if w.phase() == Phase::Booting {
            w.connect(0);
        }
        let restarts = w.events().iter().filter(|e| matches!(e, Event::Restarting { reason, .. } if reason == "daily restart")).count();
        if restarts > fired_at.len() {
            fired_at.push(w.wall());
        }
    }
    assert_eq!(fired_at.len(), 1, "{fired_at:?}");
    assert_eq!(fired_at[0].to_string(), "2026-10-25T00:30:00Z", "01:30 BST, the first of the two");
    assert_eq!(w.logged("daily restart skipped"), 0, "not due again at 01:30 GMT: its date is done");
}

#[test]
fn a_dropped_console_and_a_quiet_status_file_are_never_a_crash_while_its_process_runs() {
    // Project Reclaimer 0.10.9 writes status.json about once a minute. Judged from the console and the file, a
    // console dropping for a moment was taken for a crash about half the time, and the server restarted with its
    // players on (docker, command, attach: 30 Nov 2026). Its process is what says it's up; a hang is the keepalive's.
    let mut w = World::up(0);
    w.status(0);
    w.pass(59.0);
    w.feed(Input::Console(Console::Disconnected)); // its console drops; the server plays on
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Running);
    w.status(0); // its next write, a minute after the last
    w.pass(60.0);
    w.feed(Input::Console(Console::Connected)); // the console is back
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Running);
    w.feed(Input::Console(Console::Disconnected));
    w.pass(200.0); // quiet for 200 s
    assert_eq!(w.phase(), Phase::Running);
    assert!(!w.saw("server.crashed"));
    assert_eq!(w.starts.len(), 1);
    assert!(w.status_line().ends_with("(RCON not connected)"), "{}", w.status_line());
    w.crash(Some(Exit::Code(1))); // gone for real
    assert_eq!(w.phase(), Phase::Backoff);
    assert!(w.saw("server.crashed"));
    assert_eq!(w.logged("the server exited on its own after 5m 21s (exit code 1)"), 1);
}

#[test]
fn a_server_is_quiet_only_once_both_its_console_and_status_json_have_been_silent() {
    let mut w = World::new();
    assert_eq!(w.m.quiet_for(&w.now()), None, "nothing heard yet");
    w.connect(0);
    w.status(0);
    w.pass(100.0);
    assert_eq!(w.m.quiet_for(&w.now()), Some(Duration::ZERO), "its console is connected");
    w.feed(Input::Console(Console::Disconnected));
    w.pass(100.0);
    assert_eq!(w.m.quiet_for(&w.now()), Some(Duration::from_secs(100)), "since its console went");
    w.status(0);
    w.pass(100.0);
    assert_eq!(w.m.quiet_for(&w.now()), Some(Duration::from_secs(100)), "since its status.json was written");
    w.pass(50.0);
    assert!(w.m.quiet_for(&w.now()).unwrap() >= FRESH, "both silent for 150 s");
    assert_eq!(w.phase(), Phase::Running, "quiet is the keepalive's to judge, not a crash");
}
