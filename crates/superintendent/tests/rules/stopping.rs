//! Stopping: the last chat line, the clean stop and the kill, a stop that doesn't stop, `quit`, and stopping
//! everything before Huragok goes.

use superintendent::*;

use crate::harness::*;

#[test]
fn a_stop_waits_for_its_last_chat_line_three_seconds_at_most() {
    // On a Mac the stop is instant, and "shutting down now" was lost every time with players on (29 Nov 2026).
    let mut w = World::up(1);
    w.console_answers = None; // the line is on its way
    w.saving = Some(Saving::Saves); // its game saved first, as every stop's is
    w.stop_now("");
    assert_eq!(w.says().last().unwrap(), "[-.-] PARDON OUR DUST! Server is shutting down now.");
    assert_eq!(w.stops(), 0, "not yet: the line goes first");
    w.pass(2.0);
    assert_eq!(w.stops(), 0);
    w.pass(1.0);
    assert_eq!(w.stops(), 1, "three seconds at most");
    // Its answer, once it comes, stops it at once
    let mut w = World::up(1);
    w.stop_now("");
    assert_eq!(w.stops(), 1);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(w.saw("server.stopped"));
}

#[test]
fn a_clean_stop_that_isnt_obeyed_ends_the_process_after_stop_timeout() {
    let mut w = World::up(0);
    w.stops_end_it = false;
    w.stop_now("");
    assert_eq!((w.stops(), w.phase()), (1, Phase::Stopping));
    w.pass(29.0);
    assert_eq!(w.kills(), 0);
    w.pass(1.0);
    assert_eq!(w.kills(), 1);
    assert_eq!(w.logged("`dedicated` didn't stop cleanly; ending it"), 1);
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.logged("stopped"), 1);
}

#[test]
fn a_stop_signal_that_cant_be_sent_ends_the_process_at_once() {
    let mut w = World::up(0);
    w.stops_end_it = false;
    w.stop_now("");
    w.feed(Input::StopNotSent);
    assert_eq!(w.kills(), 1);
    assert_eq!(w.phase(), Phase::Idle);
}

#[test]
fn a_stop_that_leaves_the_process_running_isnt_called_a_stop() {
    // Before, the manager gave up waiting, called it stopped, and picked it up again as running a tick later: the
    // stop silently undone, `stop everything` told it was done, a restart reported as done.
    let mut w = World::up(0);
    w.stops_end_it = false;
    w.kills_end_it = false;
    w.feed(Input::Mode(Mode::StoppingAll));
    w.stop_now("Huragok is stopping");
    w.pass(30.0);
    w.pass(10.0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(!w.m.record().wanted);
    assert!(w.m.settled(), "`stop everything` is told, not left waiting for ever");
    assert!(w.m.stop_failed().unwrap().starts_with("couldn't end process"));
    assert!(w.detail().starts_with("! couldn't stop it"), "{}", w.detail());
    assert!(!w.saw("server.adopted") && !w.saw("server.stopped"));
    assert!(!w.restart(Restart { immediate: true, ..Restart::default() }).ok, "Huragok is going: nothing restarts");
    w.feed(Input::Mode(Mode::Normal)); // as if it had stayed: what follows is a restart whose stop fails
    assert!(w.restart(Restart { immediate: true, ..Restart::default() }).ok);
    w.pass(30.0);
    w.pass(10.0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(!w.saw("server.restarted"));
    assert_eq!(w.logged("couldn't stop it: couldn't end process"), 2);
    assert_eq!(w.logged("the stop didn't happen"), 1);
    assert_eq!(w.logged("the restart didn't happen"), 1);
}

#[test]
fn a_stop_asked_while_the_start_is_on_its_way_stops_it_once_it_has_started() {
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Holds;
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Launch);
    assert_eq!(w.stop().message, "it was still starting; stopping it");
    assert_eq!((w.phase(), w.stops()), (Phase::Stopping, 0));
    w.feed(Input::Launched(Process { pid: 77, started: w.wall(), birth: None }));
    assert_eq!(w.stops(), 1);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(!w.m.record().wanted);
}

#[test]
fn a_quit_stops_it_over_its_console_and_it_stays_stopped() {
    // `quit`, the program's own clean stop, deletes the Workshop download it held; ending the process leaves a 1 GB
    // `.workshop-*` folder behind (S1b).
    let mut w = World::up(0);
    let quit = Request::Quit { reason: "a new version of HugeGrass is out".into(), by: "Updates".into() };
    assert_eq!(w.ask(quit.clone()), Answer::yes("stopping"));
    assert_eq!(w.sent(), ["quit"]);
    assert_eq!((w.stops(), w.phase()), (0, Phase::Idle));
    assert!(!w.m.record().wanted);
    assert!(w.history().contains(&(History::Stop, "a new version of HugeGrass is out".into())));
    // If the process outlives the quit, the usual stop
    let mut w = World::up(0);
    w.quit_ends_it = false;
    w.ask(quit.clone());
    w.pass(9.0);
    assert_eq!(w.stops(), 0);
    w.pass(1.0);
    assert_eq!(w.stops(), 1);
    assert_eq!(w.phase(), Phase::Idle);
    // Only a running server Huragok started
    assert_eq!(w.ask(quit), Answer::no("it isn't running (idle)"));
}

#[test]
fn restarting_every_server_leaves_the_stopped_ones_alone() {
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Faulted);
    w.launching = Launching::Starts;
    let every = w.restart(Restart { if_running: true, ..Restart::default() });
    assert_eq!(every, Answer::yes("not running, so not restarted"));
    assert_eq!(w.phase(), Phase::Faulted);
    let named = w.restart(Restart::default()); // named: restarting it starts it, as before
    assert!(named.ok);
    assert_eq!(w.phase(), Phase::Booting);
}

// `stop everything`: Huragok waits for every server to stop, then goes. Nothing may start, restart or keep running
// meanwhile, or it would wait for good, or leave a server running once it's gone (audit 2026-11, 1.1 and 1.2).

/// The fleet's part: every server told, then stopped unless it's settled already.
fn stop_everything(servers: &mut [&mut World]) {
    for w in servers.iter_mut() {
        w.feed(Input::Mode(Mode::StoppingAll));
        if !w.m.settled() {
            let request = Request::Stop { immediate: false, reason: "Huragok is stopping".into(), manual: false, by: String::new() };
            assert!(w.ask(request).ok);
        }
    }
}

#[test]
fn nothing_starts_again_while_everything_is_stopping() {
    let (mut a, mut b) = (World::up(1), World::up(0)); // A warns its players first: a countdown
    stop_everything(&mut [&mut a, &mut b]);
    a.pass(1.0);
    b.pass(1.0);
    assert_eq!(a.phase(), Phase::Countdown);
    let restart = Restart { reason: "!restartserver".into(), by: "Alice".into(), ..Restart::default() };
    for asked in [a.restart(restart), a.start(), a.cancel(), b.start()] {
        assert!(!asked.ok && asked.message.contains("every server is being stopped"), "{asked:?}");
    }
    for _ in 0..60 {
        a.pass(1.0);
        b.pass(1.0);
        if a.m.settled() && b.m.settled() {
            break;
        }
    }
    assert!(a.m.settled() && b.m.settled());
    assert_eq!((a.phase(), b.phase()), (Phase::Idle, Phase::Idle));
    assert!(a.m.process().is_none() && b.m.process().is_none());
    assert_eq!((a.starts.len(), b.starts.len()), (1, 1));
}

#[test]
fn a_faulted_servers_try_waits_and_nothing_starts_in_huragoks_last_moments() {
    // A counts down for two minutes; B is FAULTED, and its one-minute cool-down ends meanwhile.
    let mut a = World::booted(Config { restarts: Restarts { warn_seconds: vec![120, 60], ..config().restarts }, ..config() }, Kept::default());
    a.pass(0.0);
    a.connect(1);
    let mut b = World::booted(Config { restarts: Restarts { faulted_retry_minutes: vec![1], ..config().restarts }, ..config() }, Kept::default());
    b.launching = Launching::Fails("the program is missing".into());
    b.pass(0.0);
    b.pass(5.0);
    assert_eq!(b.phase(), Phase::Faulted);
    b.launching = Launching::Starts;
    stop_everything(&mut [&mut a, &mut b]);
    for _ in 0..200 {
        a.pass(1.0);
        b.pass(1.0);
        if a.m.settled() && b.m.settled() {
            break;
        }
    }
    assert_eq!(a.phase(), Phase::Idle);
    for _ in 0..10 {
        // Huragok is going: the ticks it still makes start nothing
        a.pass(1.0);
        b.pass(1.0);
    }
    assert!(a.m.process().is_none() && b.m.process().is_none());
    assert_eq!(b.phase(), Phase::Faulted);
    assert!(b.starts.is_empty() && !b.saw("server.fault_retry"));
}
