//! Starting a server, picking one up, and what keeps one from starting.

use lore::Colour;
use superintendent::jiff::Timestamp;
use superintendent::*;

use crate::harness::*;

#[test]
fn a_wanted_server_is_started_and_is_up_once_its_console_signs_in() {
    let mut w = World::booted(config(), Kept::default());
    assert!(w.m.record().wanted, "autostart: wanted running from the boot");
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 1);
    assert_eq!(w.count(&Effect::WakeConsole), 1, "the console looks for it at once");
    w.pass(10.0);
    assert_eq!(w.phase(), Phase::Booting, "running, but its console hasn't signed in");
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.m.uptime_at(&w.now()).is_some());
    assert_eq!(w.names(), ["server.starting", "server.ready"], "ready once, nothing else");
    assert!(w.status_line().starts_with("RUNNING"));
    assert_eq!(w.m.colour(&w.now()), Colour::Green);
    assert!(w.m.can().restart);
}

#[test]
fn a_running_server_is_adopted_not_restarted() {
    let started = Timestamp::from_second(START - 3600).unwrap();
    let kept = Kept { process: Some(Process { pid: 4242, started, birth: None }), ..Kept::default() };
    let mut w = World::booted(Config { autostart: false, ..config() }, kept);
    assert!(w.m.record().wanted, "running already: looked after, not stopped");
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.starts.is_empty());
    assert!(w.saw("server.adopted"));
    assert!(w.status_line().starts_with("RUNNING  up 1h 0m"), "{}", w.status_line());
    assert_eq!(w.logged("already running as process 4242 (up 1h 0m); looking after it now"), 1);
}

/// The Python version's find on the first real Mac (29 November 2026): a server picked up after Huragok started again
/// isn't its child, and its end said nothing of how it ended. Its exit code can't be known, and it says so plainly;
/// one Huragok started says its own.
#[test]
fn a_picked_up_server_that_ends_says_its_exit_code_cant_be_known() {
    let started = Timestamp::from_second(START - 600).unwrap();
    let kept = Kept { process: Some(Process { pid: 4242, started, birth: None }), ..Kept::default() };
    let mut w = World::booted(config(), kept);
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Running);
    w.pass(60.0);
    w.crash(None);
    assert_eq!(w.logged("the server exited on its own after 11m 00s (its exit code can't be known: Huragok picked this run up after starting again, so didn't start it)"), 1, "{}", w.log());
    // One it started: its own code, and nothing about not knowing it
    let mut own = World::up(0);
    own.pass(60.0);
    own.crash(Some(Exit::Code(1)));
    assert!(own.log().contains("the server exited on its own after 1m 00s (exit code 1)"), "{}", own.log());
    assert!(!own.log().contains("can't be known"));
}

#[test]
fn a_server_found_while_huragok_runs_is_booted_like_the_rest() {
    // Each manager boots as it's made, so a server added later starts like one there from the beginning.
    for _ in 0..2 {
        let w = World::new();
        assert!(w.m.record().wanted);
        assert_eq!(w.starts.len(), 1);
    }
}

#[test]
fn a_server_waits_for_what_it_lacks_and_starts_once_it_has_it() {
    // A crash first, so a failure is counted when the wait begins.
    let mut w = World::up(0);
    w.crash(None);
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    w.feed(Input::Lacks(Some("getting Halo 3's files: copying them from MCC".into())));
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.starts.len(), 1, "it waits: no start");
    assert_eq!(w.status_line(), "WAITING");
    assert_eq!(w.m.colour(&w.now()), Colour::Cyan, "being got: cyan");
    assert!(w.detail().contains("copying them from MCC"));
    w.feed(Input::Lacks(Some("needs Halo 3's files: MCC isn't on this PC; press I".into())));
    assert_eq!(w.m.colour(&w.now()), Colour::Yellow, "needs a person: yellow");
    assert_eq!(w.m.record().fail_count, 1, "waiting is never a failed start");
    w.feed(Input::Lacks(None)); // it arrived
    assert_eq!(w.m.record().fail_count, 0, "the failures for want of it don't count against it");
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 2);
    assert!(w.m.waiting().is_none());
}

#[test]
fn a_wanted_server_whose_ports_arent_known_yet_is_never_started() {
    let mut w = World::booted(config(), Kept::default());
    w.answer_looks = false;
    w.pass(0.0);
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(w.starts.is_empty(), "with no proof either way it waits");
    assert_eq!(w.count(&Effect::Look), 1, "asked to look once, not at every tick");
    // The look finds something on its port that writes no status.json here: never started over it, and never taken
    // for this server either.
    w.set_supervision(Supervision::default());
    w.set_ports(Ports { rcon: true, game: false });
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.m.waiting().map(|w| w.kind), Some(WaitKind::Port));
    assert!(w.starts.is_empty());
}

#[test]
fn a_start_never_goes_onto_a_port_that_is_taken() {
    // The Python version's S on a WAITING server went straight to the start, onto the taken port (server.py:1349).
    let mut w = World::booted(config(), Kept::default());
    w.ports = Ports { rcon: true, game: false };
    w.pass(0.0);
    assert_eq!(w.status_line(), "WAITING");
    let answer = w.start();
    assert!(answer.ok && answer.message.starts_with("waiting to start: its port 49300 is in use"), "{answer:?}");
    assert!(w.starts.is_empty());
}

#[test]
fn a_server_with_no_console_is_up_once_its_status_json_is_written_by_this_run() {
    let mut w = World::booted(config(), Kept::default());
    w.feed(Input::Console(Console::Absent));
    w.status(30); // left from before
    assert_eq!(w.phase(), Phase::Booting);
    w.pass(10.0);
    assert_eq!(w.phase(), Phase::Booting, "a status.json from before this start proves nothing");
    w.status(0);
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.logged("up and answering RCON after 10s"), 1);
    // Nothing can be said to its players: a countdown goes by its status.json's players, and says nothing.
    w.players(2);
    w.restart(Restart::default());
    assert!(w.says().is_empty());
}

#[test]
fn a_refused_console_is_up_all_the_same_and_says_why() {
    let mut w = World::new();
    w.feed(Input::Console(Console::Refused("wrong password".into())));
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.logged("up, but its console can't be used: wrong password"), 1);
    assert_eq!(w.m.record().last_start, Some(w.wall()));
}
