//! What's on this PC besides it: a server started some other way (watched, never stopped), a copy of it holding its
//! port, its own supervisor, the game port, and a game that keeps crashing.

use superintendent::*;

use crate::harness::*;

const REASON: &str = "Project Reclaimer 0.10.9 is out; it updates as it starts";

/// The world's server, found running on its port and writing its own folder's status.json: not Huragok's.
fn started_elsewhere() -> World {
    let mut w = World::booted(Config { autostart: false, ..config() }, Kept::default());
    w.ports = Ports { rcon: true, game: true };
    w.status(0);
    assert_eq!(w.phase(), Phase::External);
    assert!(!w.m.record().wanted);
    w
}

fn update(when: When, tell: Option<&str>) -> Restart {
    Restart { when, tell: tell.map(str::to_string), console: true, ..automatic(REASON) }
}

#[test]
fn a_server_running_elsewhere_is_external() {
    let mut w = World::booted(config(), Kept::default());
    w.ports = Ports { rcon: true, game: true };
    w.status(0); // started by hand from its own folder: it writes that folder's status.json
    assert_eq!(w.phase(), Phase::External);
    assert!(w.starts.is_empty());
    assert!(w.start().message.contains("started some other way"));
    assert!(w.restart(Restart::default()).message.contains("wasn't started from here"));
    assert!(w.status_line().contains("not started from here"));
    assert!(!w.m.can().stop);
    w.set_ports(Ports::default());
    assert_eq!(w.phase(), Phase::Booting, "wanted: started once the port is free");
    assert_eq!(w.starts.len(), 1);
}

#[test]
fn a_copy_whose_original_holds_its_port_waits_and_is_never_taken_for_it() {
    // A server folder copied from another, whose original still runs on the same port: what answers on the port
    // writes no status.json here, so it isn't this server. It waits, says why, and starts once the port is free;
    // nothing is counted as a failed start.
    let mut w = World::booted(config(), Kept::default());
    w.ports = Ports { rcon: true, game: false };
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.m.waiting().map(|w| w.kind), Some(WaitKind::Port));
    assert!(w.starts.is_empty());
    assert_eq!(w.status_line(), "WAITING");
    assert!(w.detail().contains("in use by something that isn't this server"), "{}", w.detail());
    assert_eq!(w.m.record().fail_count, 0);
    w.set_ports(Ports::default());
    assert!(w.m.waiting().is_none());
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 1);
    assert_eq!(w.logged("no longer waiting: its port is free"), 1);
}

#[test]
fn a_game_port_taken_on_this_pc_keeps_it_waiting() {
    let mut w = World::booted(config(), Kept::default());
    w.ports = Ports { rcon: false, game: true };
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(w.starts.is_empty());
    let waiting = w.m.waiting().unwrap();
    assert!(waiting.kind == WaitKind::Port && waiting.why.contains("game port 49300"), "{waiting:?}");
    w.ports = Ports::default();
    w.set_ports(Ports::default());
    w.pass(2.0);
    assert_eq!(w.starts.len(), 1);
}

#[test]
fn a_stopped_server_never_waits_on_its_game_port() {
    // Stopped by the host: it isn't going to start, so a program borrowing its port for a moment (Windows' temporary
    // ports start at 49152, where the live servers' are) is nothing to say (the live servers, 23 November 2026).
    let mut w = World::booted(Config { autostart: false, ..config() }, Kept::default());
    w.set_supervision(Supervision::default());
    w.set_ports(Ports { rcon: false, game: true });
    w.pass(0.0);
    w.pass(30.0);
    assert!(w.m.waiting().is_none());
    assert!(w.starts.is_empty());
}

#[test]
fn a_server_whose_own_supervisor_runs_is_watched_not_started_again() {
    // A second process started beside the program's own supervisor crash-loops and wipes its status.json and log (S4).
    let mut w = World::booted(config(), Kept::default());
    w.supervision = Supervision { supervisor: Some(4242), crashes_in_row: 0 };
    w.pass(0.0);
    assert_eq!(w.phase(), Phase::External);
    assert!(w.starts.is_empty());
    assert_eq!(w.logged("already running under its own supervisor (process 4242, from its supervision.json)"), 1);
    w.pass(30.0);
    assert_eq!(w.phase(), Phase::External, "its port is free (no console), it still runs");
    w.set_supervision(Supervision::default());
    assert_ne!(w.phase(), Phase::External, "gone: looked after from here again");
    assert_eq!(w.starts.len(), 1);
}

#[test]
fn its_own_supervisor_counts_only_when_it_isnt_the_process_huragok_runs() {
    let mut config = config();
    config.restarts.max_failures = 5;
    let mut w = World::up_at(config, World::new().wall(), 0);
    let ours = w.m.process().unwrap().pid;
    w.set_supervision(Supervision { supervisor: Some(ours), crashes_in_row: 0 });
    assert_eq!(w.phase(), Phase::Running, "the one Huragok runs for it");
    // It crashes. supervision.json still names it until it's read again: that reading is from before the exit, so it
    // doesn't count, and the next one (nothing running) lets it start.
    w.crash(None);
    w.supervision = Supervision::default();
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 2);
    // Another one, running and really the program, is another copy: watched, never started beside.
    w.crash(None);
    assert_eq!(w.phase(), Phase::Backoff);
    w.supervision = Supervision { supervisor: Some(9999), crashes_in_row: 0 };
    w.pass(60.0);
    assert_eq!(w.phase(), Phase::External);
    assert_eq!(w.starts.len(), 2);
}

#[test]
fn readings_from_before_its_own_exit_are_never_trusted() {
    // While its own process ran, the port watch saw its port taken and its status.json was fresh. After its stop,
    // those readings would make it "started some other way": only what's seen after the exit counts.
    let mut w = World::up(0);
    w.status(0);
    w.set_ports(Ports { rcon: true, game: true }); // its own process, listening
    let looks = w.count(&Effect::Look);
    w.ports = Ports::default(); // what a look sees once it has gone
    assert!(w.restart(Restart::default()).ok);
    assert_eq!(w.count(&Effect::Look), looks + 1, "asked to look again");
    assert_eq!(w.phase(), Phase::Booting, "not taken for one started some other way");
    assert_eq!(w.starts.len(), 2);
}

#[test]
fn a_status_json_its_own_process_wrote_before_it_died_never_vouches_for_a_stranger_on_its_port() {
    // status.json is read every 5 s, so one read just after a crash finds the dead process's own file, still fresh: it
    // counts as written by whatever answers on its port only if it was written after the exit (audit 2026-12-07, E2)
    for read_again in [false, true] {
        let mut w = World::up(0);
        w.status(0); // its own process writes it
        w.advance(20.0);
        w.crash(None);
        w.ports = Ports { rcon: true, game: false }; // something else listens on its console's port now
        if read_again {
            w.status(22); // written 22 s ago: before the exit, by the process that has died
        }
        w.pass(5.0); // the back-off over: the look before the start
        assert_eq!(w.phase(), Phase::Idle, "read again after the exit: {read_again}");
        assert_eq!(w.m.waiting().map(|waiting| waiting.kind), Some(WaitKind::Port), "it waits for its port");
        assert_eq!(w.starts.len(), 1, "never started again onto it");
        // Written after the exit, by what runs there now: this server, started some other way
        w.status(0);
        w.pass(1.0);
        assert_eq!(w.phase(), Phase::External, "read again after the exit: {read_again}");
    }
}

#[test]
fn a_faulted_servers_try_never_starts_a_second_copy_onto_its_port() {
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Faulted);
    // During its cool-down someone starts it by hand, from this folder: it writes its status.json about once a minute
    w.set_ports(Ports { rcon: true, game: true });
    w.launching = Launching::Starts;
    w.pass(1790.0);
    w.status(0);
    w.pass(10.0);
    assert_eq!(w.phase(), Phase::External);
    assert!(w.starts.is_empty());
    // From another folder (no status.json here), it waits instead: still never a second copy
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    w.pass(5.0);
    w.set_ports(Ports { rcon: true, game: true });
    w.launching = Launching::Starts;
    w.pass(1800.0);
    assert_eq!(w.m.waiting().map(|w| w.kind), Some(WaitKind::Port));
    assert!(w.starts.is_empty());
}

#[test]
fn an_external_server_whose_console_drops_is_still_watched_while_its_port_is_held() {
    // backend = attach called the same drop "no longer running", and dropped what was planned for it (X1).
    let mut w = started_elsewhere();
    w.connect(0);
    w.pass(60.0);
    w.feed(Input::Console(Console::Disconnected));
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::External);
    w.pass(90.0); // quiet for 151 s: its port says it runs
    assert_eq!(w.phase(), Phase::External);
    w.set_ports(Ports::default());
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.logged("no longer running"), 1);
}

#[test]
fn a_game_that_keeps_crashing_is_warned_about() {
    // The program's supervisor starts a crashed game again by itself and counts it (crashes_in_row): from three in a
    // row Huragok says so, and stops once the game runs again.
    let mut w = World::up(0);
    w.set_supervision(Supervision { supervisor: None, crashes_in_row: 2 });
    assert!(!w.saw("server.crash_loop"));
    w.set_supervision(Supervision { supervisor: None, crashes_in_row: 4 });
    assert!(w.events().contains(&Event::CrashLoop { crashes: 4 }));
    assert_eq!(w.logged("its game crashed 4 times in a row (its supervision.json); the program keeps starting it again"), 1);
    w.set_supervision(Supervision { supervisor: None, crashes_in_row: 4 });
    assert_eq!(w.times("server.crash_loop"), 1, "said once");
    w.set_supervision(Supervision::default());
    assert!(w.saw("server.crash_loop_over"));
}

// A server Huragok didn't start gets an update's restart only through its own console's `restart`, which restarts its
// game and leaves its process alone (S1b). It's never stopped, started or killed from here (decided for 0.7.0).

#[test]
fn an_update_restarts_a_server_started_elsewhere_through_its_console_after_its_game() {
    let mut w = started_elsewhere();
    w.connect(1);
    w.feed(Input::Game(Game { phase: GamePhase::Playing, map: None, mode: None }));
    // A person's restart or stop is still refused.
    assert!(w.restart(Restart::default()).message.contains("wasn't started from here"));
    assert!(w.stop().message.contains("wasn't started from here"));
    assert!(w.restart(update(When::AfterGame, Some("the players' line"))).ok);
    assert!(w.m.planned().unwrap().console);
    assert_eq!(w.says(), ["the players' line"]);
    w.pass(60.0);
    assert_eq!(w.phase(), Phase::External, "it waits for its game to end, however long");
    assert!(w.stop().message.contains("wasn't started from here"));
    w.feed(Input::Game(Game { phase: GamePhase::Finished, map: None, mode: None })); // the usual countdown
    assert_eq!(w.phase(), Phase::Countdown);
    assert!(w.stop().message.contains("wasn't started from here"), "still never stopped");
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 3 seconds.");
    w.pass(3.0);
    assert_eq!(w.says().last().unwrap(), "[-.-] PARDON OUR DUST! Server is restarting now: join again in a minute or two.");
    assert!(w.sent().contains(&"restart now".to_string()) && w.saw("server.restarting"));
    assert_eq!(w.phase(), Phase::External);
    assert_eq!((w.stops(), w.kills(), w.starts.len()), (0, 0, 0));
    assert!(!w.m.record().wanted, "never Huragok's to start, should it go away");
    w.pass(30.0);
    assert_eq!(w.phase(), Phase::External);
    assert!(w.starts.is_empty());
}

#[test]
fn nobody_on_it_restarts_through_its_console_at_once_without_a_word() {
    let mut w = started_elsewhere();
    w.connect(0); // its players read: nobody
    w.restart(update(When::AfterGame, Some("unsaid")));
    assert_eq!(w.sent(), ["restart now"]);
    assert!(w.says().is_empty());
    assert_eq!(w.phase(), Phase::External);
    assert_eq!((w.stops(), w.starts.len()), (0, 0));
}

#[test]
fn a_console_restart_is_called_off_when_huragok_stops_and_never_without_a_console() {
    let mut w = started_elsewhere();
    w.connect(1);
    assert!(w.restart(update(When::Now, None)).ok);
    assert_eq!(w.phase(), Phase::Countdown);
    assert!(w.cancel().ok);
    assert_eq!(w.phase(), Phase::External, "cancelled: back to watching it");
    assert!(w.restart(update(When::Now, None)).ok);
    w.feed(Input::Mode(Mode::StoppingAll)); // Huragok stops: it's left running, its restart called off
    w.pass(30.0);
    assert!(!w.sent().contains(&"restart now".to_string()));
    assert_eq!(w.phase(), Phase::External);
    assert_eq!((w.stops(), w.starts.len()), (0, 0));
    assert_eq!(w.logged("its restart is called off: Huragok is stopping"), 1);
    w.feed(Input::Mode(Mode::Normal));
    w.feed(Input::Console(Console::Absent)); // no [rcon] password: nothing can restart it from here
    let answer = w.restart(update(When::AfterGame, None));
    assert!(!answer.ok && answer.message.contains("has no console"), "{answer:?}");
}

#[test]
fn a_server_huragok_started_restarts_as_ever_whatever_console_says() {
    let mut w = World::up(0);
    w.restart(update(When::AfterGame, None));
    assert_eq!(w.stops(), 1, "stopped and started");
    assert!(!w.sent().contains(&"restart now".to_string()));
    assert_eq!(w.starts.len(), 2);
}
