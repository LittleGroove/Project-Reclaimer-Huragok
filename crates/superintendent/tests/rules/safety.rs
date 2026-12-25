//! Restart safety (D41; the ONI RCON package's D37 and P1-P3, behaviour from ONI RCON's spec, `design/oni-rcon/05`,
//! "Restart command", "RESTART SERVER: now, or after this game", "Saving the game before a restart"): a running
//! server's settings checked before it's stopped, its game saved, the phase rule for after the game, a plan called off
//! when its console's link drops, and its players told.

use superintendent::*;

use crate::harness::*;

const CANCELLED: &str = "[^_^] The server restart has been cancelled. Keep it clean!";

/// The order things were done in, as one word each: `check`, `save`, `say`, `stop`.
fn order(w: &World) -> Vec<&'static str> {
    w.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Check { .. } => Some("check"),
            Effect::Rcon { command: Command::SaveState { .. }, .. } => Some("save"),
            Effect::Rcon { command: Command::Say(_), .. } => Some("say"),
            Effect::Stop => Some("stop"),
            _ => None,
        })
        .collect()
}

/// Up, with no console: its status.json written by this run stands in.
fn without_a_console(players: u32) -> World {
    let mut w = World::new();
    w.feed(Input::Console(Console::Absent));
    w.pass(2.0);
    w.status(0);
    w.players(players);
    assert_eq!(w.phase(), Phase::Running);
    w
}

fn saves_sent(w: &World) -> usize {
    w.sent().iter().filter(|line| *line == "state save").count()
}

#[test]
fn a_restart_checks_its_settings_then_saves_its_game_then_says_so_and_stops() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Saves);
    assert!(w.restart(automatic("the watchdog")).ok);
    assert_eq!(order(&w), ["check", "save", "stop"], "nobody on: no line, but checked and saved first");
    assert_eq!(w.checked, 1);
    assert_eq!(w.logged("its game is saved before the restart (Saved the server's state in data/s/state.json)"), 1);
    assert_eq!(w.starts.len(), 2, "stopped and started again");
    let mut busy = World::up(2);
    busy.saving = Some(Saving::Saves);
    busy.restart(Restart { countdown: Some(0), ..automatic("the watchdog") });
    assert_eq!(order(&busy), ["check", "save", "say", "stop"], "the last line once it's saved");
}

#[test]
fn a_check_that_fails_leaves_the_server_running_and_says_so() {
    let mut w = World::up(1);
    w.checks = Some(Err("unknown field `restore_stat`, expected one of `name`, `port`, …".into()));
    let at = w.wall();
    assert!(w.restart(automatic("the watchdog")).ok);
    for _ in 0..12 {
        w.pass(1.0);
    }
    assert_eq!(w.phase(), Phase::Running, "never stopped: a broken file doesn't take a working server down");
    assert_eq!(w.stops(), 0);
    assert_eq!(w.starts.len(), 1);
    assert_eq!(saves_sent(&w), 0, "nothing saved for a restart that doesn't happen");
    let why = "unknown field `restore_stat`, expected one of `name`, `port`, …";
    let whole = format!("`dedicated check` found a problem in its dedicated.toml or what it names: {why}");
    let failed = Event::CheckFailed { reason: "the watchdog".into(), why: whole, stopped: false };
    assert!(w.events().contains(&failed), "the Superintendent's alert: {:?}", w.events());
    assert_eq!(w.says().last().unwrap(), CANCELLED, "its players were warned, so they're told it's off");
    assert_eq!(w.count(&Effect::UncountRestart { at }), 1, "an automatic restart that didn't happen isn't counted");
    assert!(w.history().iter().any(|(kind, said)| *kind == History::Restart && said.starts_with("the watchdog: not restarted, dedicated check failed")));
    assert!(w.m.record().wanted);
    assert_eq!(w.logged("not restarted (the watchdog): dedicated check found a problem"), 1);
}

#[test]
fn a_server_that_isnt_working_whose_check_fails_is_stopped_said_loudly_and_left_stopped() {
    // A hung server whose dedicated.toml was broken since it started stayed hung: "not restarted" every 10 minutes,
    // as P1 left it running, though it had nothing to protect (decided 22 December 2026)
    let why = "unknown field `restore_stat`, expected one of `name`, `port`, …";
    let mut w = World::up(0);
    w.checks = Some(Err(why.into()));
    w.saving = Some(Saving::Saves);
    w.feed(Input::Console(Console::Disconnected)); // hung: its console has gone quiet
    let at = w.wall();
    let hung = Restart { countdown: Some(0), not_working: true, ..automatic("not responding") };
    assert!(w.restart(hung).ok);
    w.pass(1.0);
    assert_eq!(w.checked, 1);
    assert_eq!(w.stops(), 1, "stopped, not left hung");
    w.pass(60.0);
    assert_eq!(w.phase(), Phase::Idle, "and left stopped");
    assert_eq!(w.starts.len(), 1, "never started again with its broken file");
    assert!(!w.m.record().wanted, "until it's started again, by a person, once the file is put right");
    assert_eq!(saves_sent(&w), 0, "nothing to save on a server that isn't working");
    // Loudly: the log, a "stopped trying" line of its history (the window's alert), and the event Discord alerts on
    assert_eq!(w.logged("NOT WORKING, AND IT CAN'T BE RESTARTED (not responding): dedicated check found a problem"), 1);
    assert!(w.history().iter().any(|(kind, said)| *kind == History::Faulted && said.starts_with("not responding: stopped, as it wasn't working and dedicated check refused its")), "{:?}", w.history());
    let whole = format!("`dedicated check` found a problem in its dedicated.toml or what it names: {why}");
    let failed = Event::CheckFailed { reason: "not responding".into(), why: whole, stopped: true };
    assert!(w.events().contains(&failed), "{:?}", w.events());
    assert_eq!(w.count(&Effect::UncountRestart { at }), 1, "an automatic restart that didn't happen isn't counted");
    assert!(!w.saw("server.faulted"), "it isn't FAULTED: no tries every half hour with a file that can't start");

    // A working server with the same file is left running, as P1 says
    let mut working = World::up(0);
    working.checks = Some(Err(why.into()));
    assert!(working.restart(Restart { countdown: Some(0), ..automatic("the daily restart") }).ok);
    working.pass(60.0);
    assert_eq!((working.phase(), working.stops()), (Phase::Running, 0));
}

/// A server whose program isn't in its folder (picked up running, as a takeover's servers are) can't be started again.
/// A person's restart is refused at once, in those words, nothing stopped and nobody warned; any other is refused where
/// its check would run (it can't without the program), said as what's wrong and answered so, never blamed on its
/// settings (the switch's rehearsal, 2026-12-23: "restarting now", exit 0, then a refusal naming its dedicated.toml).
#[test]
fn a_restart_of_a_server_that_cant_start_again_is_refused_in_the_words_of_whats_wrong() {
    let missing = "the server program (project-reclaimer.exe) isn't in its folder: download it";
    let refused = format!("not restarted: {missing}; it's left running as it is");
    let broken = |players: u32| {
        let mut w = World::up(players);
        w.feed(Input::Config(Config { errors: vec![missing.into()], ..config() }));
        w
    };
    // A person's, players on: refused before any countdown, nothing said to them; after the game the same
    let mut w = broken(2);
    let answer = w.restart(Restart::default());
    assert_eq!((answer.ok, answer.message.as_str()), (false, refused.as_str()));
    assert!(!w.restart(Restart { when: When::AfterGame, ..Restart::default() }).ok);
    assert_eq!((w.phase(), w.stops(), w.checked), (Phase::Running, 0, 0));
    assert!(w.says().is_empty() && !w.history().iter().any(|(kind, _)| *kind == History::Restart), "nobody told of a restart that can't happen");
    // An automatic one: refused where its check would run, and answered from that, never "restarting now"
    let mut auto = broken(0);
    let answer = auto.restart(automatic("the daily restart"));
    assert_eq!((answer.ok, answer.message.as_str()), (false, refused.as_str()));
    assert_eq!((auto.phase(), auto.stops(), auto.checked), (Phase::Running, 0, 0), "no check run, nothing stopped");
    let failed = Event::CheckFailed { reason: "the daily restart".into(), why: missing.into(), stopped: false };
    assert!(auto.events().contains(&failed), "the alert says what's wrong: {:?}", auto.events());
    assert_eq!(auto.logged(&format!("not restarted (the daily restart): {missing}, so the running server is left as it is")), 1);
    assert_eq!(auto.logged("dedicated check"), 0, "never blamed on dedicated check: {}", auto.log());
    assert!(auto.history().iter().any(|(kind, said)| *kind == History::Restart && *said == format!("the daily restart: not restarted: {missing}")));
    // One that isn't working is stopped as ever (call 15), said the same way
    let mut hung = broken(0);
    hung.feed(Input::Console(Console::Disconnected));
    assert!(hung.restart(Restart { countdown: Some(0), not_working: true, ..automatic("not responding") }).ok);
    hung.pass(60.0);
    assert_eq!((hung.phase(), hung.checked), (Phase::Idle, 0));
    assert_eq!(hung.logged(&format!("NOT WORKING, AND IT CAN'T BE RESTARTED (not responding): {missing}, so it's stopped")), 1);
    assert!(hung.history().iter().any(|(kind, said)| *kind == History::Faulted && said.contains("as it wasn't working and can't be started again")));
    assert!(hung.events().contains(&Event::CheckFailed { reason: "not responding".into(), why: missing.into(), stopped: true }));
}

#[test]
fn a_check_that_never_answers_is_a_failure_and_a_stop_asked_meanwhile_goes_at_once() {
    let mut w = World::up(0);
    w.checks = None; // it hangs
    w.restart(automatic("the daily restart"));
    assert_eq!(w.phase(), Phase::Stopping);
    assert!(w.status_line().contains("checking its settings"), "{}", w.status_line());
    w.pass(CHECK_WAIT.as_secs_f64() - 1.0);
    assert_eq!(w.phase(), Phase::Stopping);
    w.pass(2.0);
    assert_eq!(w.phase(), Phase::Running, "given up on: left running");
    assert!(w.saw("server.check_failed"));

    let mut stop = World::up(0);
    stop.checks = None;
    stop.saving = Some(Saving::Saves);
    stop.restart(automatic("the daily restart"));
    assert!(stop.stop_now("going down for the night").ok);
    stop.pass(1.0);
    assert_eq!(stop.phase(), Phase::Idle, "the check is a restart's: a stop doesn't wait for it");
    assert_eq!(order(&stop), ["check", "save", "stop"], "but its game is saved first");
    assert_eq!(stop.stops(), 1);
}

/// A restart now as the local connection asks it: answered once its check is over.
fn waiting(reason: &str) -> Restart {
    Restart { reason: reason.into(), answer_once_checked: true, ..Restart::default() }
}

/// The world up with nobody on, its check left running, and a restart now that waits for it asked: the request's
/// number and the check's call.
fn checking(reason: &str) -> (World, u64, Call) {
    let mut w = World::up(0);
    w.checks = None;
    w.saving = Some(Saving::Saves);
    let (id, now) = w.ask_later(Request::Restart(waiting(reason)));
    assert_eq!(now, None, "not answered while its check runs");
    assert_eq!(w.phase(), Phase::Stopping);
    let call = w.check_call();
    (w, id, call)
}

#[test]
fn a_restart_that_waits_for_its_check_is_answered_with_its_outcome_never_before() {
    // Decided 24 December 2026 ("it'll matter in logs to see what actually happens"): the command's answer is the
    // check's outcome, so its output and exit code say what happened. Passed: the restart under way
    let (mut w, id, call) = checking("an e2e restart");
    w.feed(Input::Checked { call, result: Ok("Everything is ready.".into()) });
    assert_eq!(w.answers_to(id), [Answer::yes(CHECK_PASSED)]);
    assert_eq!(w.starts.len(), 2, "and it went ahead: saved, stopped, started again");

    // Refused: why, on one line, as its row says it, and that it was left running
    let (mut refused, id, call) = checking("an e2e restart");
    refused.feed(Input::Checked { call, result: Err("dedicated.toml: unknown field `restore_stat`,\n  expected one of `name`".into()) });
    let said = "not restarted (an e2e restart): `dedicated check` found a problem in its dedicated.toml or what it names: \
                dedicated.toml: unknown field `restore_stat`, expected one of `name`. It was left running as it was";
    assert_eq!(refused.answers_to(id), [Answer::no(said)]);
    assert_eq!((refused.phase(), refused.stops(), refused.starts.len()), (Phase::Running, 0, 1));

    // Out of time: waited for through the check's whole limit, then said as that, never as a problem in its settings
    let (mut slow, id, _) = checking("an e2e restart");
    slow.pass(CHECK_WAIT.as_secs_f64() - 1.0);
    assert!(slow.answers_to(id).is_empty(), "still waiting a second before the limit");
    slow.pass(2.0);
    let said = "not restarted (an e2e restart): `dedicated check` didn't finish within 2m 00s. It was left running as it was";
    assert_eq!(slow.answers_to(id), [Answer::no(said)]);
    assert_eq!((slow.phase(), slow.stops()), (Phase::Running, 0));
    let logged = "not restarted (an e2e restart): `dedicated check` didn't finish within 2m 00s, so the running server is left as it is; its next restart checks again";
    assert_eq!(slow.logged(logged), 1, "{}", slow.log());
    assert_eq!(slow.logged("found a problem"), 0, "a check out of time is never said as a problem found: {}", slow.log());
    let failed = Event::CheckFailed { reason: "an e2e restart".into(), why: "`dedicated check` didn't finish within 2m 00s".into(), stopped: false };
    assert!(slow.events().contains(&failed), "{:?}", slow.events());
    // Its program's own end at its limit, a moment past this one and before the tick that would see it: the same
    let (mut ended, id, call) = checking("an e2e restart");
    ended.advance(CHECK_WAIT.as_secs_f64() + 5.0);
    ended.feed(Input::Checked { call, result: Err("`dedicated check` didn't finish within 125 s".into()) });
    assert_eq!(ended.answers_to(id), [Answer::no(said)]);
}

#[test]
fn a_restart_that_waits_is_answered_at_once_when_its_check_comes_later_and_never_left_waiting() {
    // A countdown first: its check runs when that ends, so it's answered now, saying so
    let mut busy = World::up(2);
    busy.checks = None;
    let (_, now) = busy.ask_later(Request::Restart(waiting("")));
    let then = "; `dedicated check` runs once the countdown ends, and a problem it finds leaves it running (its row says why)";
    assert_eq!(now, Some(Answer::yes(format!("restarting (warning players first){then}"))));
    let mut later = World::up(2);
    let (_, now) = later.ask_later(Request::Restart(Restart { when: When::AfterGame, ..waiting("") }));
    assert!(now.as_ref().is_some_and(|answer| answer.ok && answer.message.contains("`dedicated check` runs then")), "{now:?}");

    // A second restart asked during the check: the same outcome answers it
    let (mut w, first, call) = checking("");
    let (second, now) = w.ask_later(Request::Restart(waiting("")));
    assert_eq!(now, None);
    w.feed(Input::Checked { call, result: Ok(String::new()) });
    assert_eq!((w.answers_to(first), w.answers_to(second)), (vec![Answer::yes(CHECK_PASSED)], vec![Answer::yes(CHECK_PASSED)]));

    // A stop asked during it: not restarted, and why
    let (mut stop, id, _) = checking("");
    assert!(stop.stop_now("for the night").ok);
    stop.pass(1.0);
    assert_eq!(stop.answers_to(id), [Answer::no("not restarted: a stop was asked during its `dedicated check`, so it's stopping instead")]);

    // Its process ending during it: told where it stands, never left waiting
    let (mut died, id, _) = checking("");
    died.crash(Some(Exit::Code(1)));
    let answers = died.answers_to(id);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(!answers[0].ok && answers[0].message.starts_with("its restart's `dedicated check` didn't get to finish"), "{answers:?}");

    // Joining the check of a restart for a server that isn't working: stopped as call 15 says, and said so
    let mut hung = World::up(0);
    hung.checks = None;
    hung.feed(Input::Console(Console::Disconnected));
    assert!(hung.restart(Restart { countdown: Some(0), not_working: true, ..automatic("not responding") }).ok);
    let (id, now) = hung.ask_later(Request::Restart(waiting("")));
    assert_eq!(now, None);
    let call = hung.check_call();
    hung.feed(Input::Checked { call, result: Err("bad key".into()) });
    let said = "not restarted (not responding): `dedicated check` found a problem in its dedicated.toml or what it names: bad key. \
                It wasn't working, so it was stopped, and it stays stopped until it's started";
    assert_eq!(hung.answers_to(id), [Answer::no(said)]);

    // Not asked to wait (Discord's, an update's): answered at once, as before
    let mut at_once = World::up(0);
    at_once.checks = None;
    assert_eq!(at_once.restart(Restart::default()).message, RESTARTING_ONCE_CHECKED);
}

#[test]
fn a_stop_saves_its_game_first_but_isnt_checked() {
    // Decided 2026-12-03: with restore_state on, a server stopped and started days later carries on from the latest
    // game, not the last restart's. Nothing starts, so nothing is checked
    let mut w = World::up(0);
    w.saving = Some(Saving::Saves);
    w.stop_now("for the night");
    assert_eq!(w.checked, 0);
    assert_eq!(order(&w), ["save", "stop"]);
    assert_eq!(w.logged("its game is saved before the stop (Saved the server's state in data/s/state.json)"), 1);
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.starts.len(), 1, "stays stopped");

    // With players on: its countdown, its save, its last line, then the stop
    let mut busy = World::up(2);
    busy.saving = Some(Saving::Saves);
    assert!(busy.stop().ok);
    busy.pass(301.0);
    let order = order(&busy);
    assert_eq!(order[order.len() - 3..], ["save", "say", "stop"], "{order:?}");
    assert_eq!(busy.says().last().unwrap(), "[-.-] PARDON OUR DUST! Server is shutting down now.");
}

/// What the save is said to bring follows the server's own `restore_state`, as its console's `state` says it: a stop's
/// line said "with restore_state on it carries on from there" with it off (the switch's rehearsal, 2026-12-23), and
/// says nothing of it while it isn't known.
#[test]
fn the_saves_line_follows_its_restore_state() {
    let saved = |restores: Option<bool>| {
        let mut w = World::up(0);
        w.saving = Some(Saving::Saves);
        if let Some(restores) = restores {
            w.feed(Input::Restores(restores));
        }
        w.stop_now("for the night");
        w.log().lines().find(|line| line.starts_with("its game is saved before the stop")).map(str::to_string).expect("said")
    };
    let line = "its game is saved before the stop (Saved the server's state in data/s/state.json)";
    assert_eq!(saved(Some(false)), format!("{line}: restore_state is off, so its next start begins afresh"));
    assert_eq!(saved(Some(true)), format!("{line}: with restore_state on, its next start carries on from there"));
    assert_eq!(saved(None), line, "not known: nothing said of it");
}

#[test]
fn a_stops_save_refused_is_tried_once_more_then_it_stops_anyway_with_its_game_lost() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Refuses("Couldn't write data/s/state.json: the disk is full".into()));
    w.stop_now("for the night");
    assert_eq!((saves_sent(&w), w.stops()), (1, 0));
    assert_eq!(w.logged("couldn't save its game before the stop"), 1);
    w.pass(SAVE_RETRY.as_secs_f64());
    assert_eq!((saves_sent(&w), w.stops()), (2, 1), "once more, then stopped");
    assert_eq!(w.logged("stopping anyway: its game couldn't be saved first"), 1);
    let lost = Event::SaveLost { reason: "for the night".into(), why: "Couldn't write data/s/state.json: the disk is full".into() };
    assert!(w.events().contains(&lost));
    assert!(w.history().contains(&(History::Stop, "for the night: its game couldn't be saved, so the game in progress was lost".into())));
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.starts.len(), 1);
}

#[test]
fn a_stops_save_is_skipped_without_a_console_or_with_it_down() {
    let mut deaf = without_a_console(0);
    deaf.stop_now("");
    assert_eq!((saves_sent(&deaf), deaf.stops()), (0, 1));
    assert_eq!(deaf.logged("it has no console"), 1);

    let mut down = World::up(0);
    down.feed(Input::Console(Console::Disconnected));
    down.stop_now("");
    assert_eq!((saves_sent(&down), down.stops()), (0, 1), "nothing to send it with: no 30 s");
    assert_eq!(down.logged("its game isn't saved first: its console isn't connected"), 1);
    assert!(!down.saw("server.save_lost"));
}

#[test]
fn a_stop_while_it_starts_isnt_saved() {
    // No game is up yet: nothing to save, and nothing to ask
    let mut w = World::new();
    assert_eq!(w.phase(), Phase::Booting);
    w.stop_now("");
    assert_eq!(saves_sent(&w), 0);
    assert_eq!(w.phase(), Phase::Idle);
}

#[test]
fn a_stop_asked_during_a_restarts_save_waits_for_it() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Holds);
    w.restart(automatic("the watchdog"));
    assert_eq!(saves_sent(&w), 1);
    w.stop_now("going down for the night");
    w.pass(1.0);
    assert_eq!(w.stops(), 0, "the save is a stop's too: it carries on");
    assert_eq!(saves_sent(&w), 1, "not sent twice");
    w.feed(Input::Saved);
    assert_eq!(w.stops(), 1);
    assert_eq!(w.phase(), Phase::Idle, "stopped, not restarted");
    assert_eq!(w.logged("its game is saved before the stop"), 1);
}

#[test]
fn a_refused_save_is_tried_once_more_30_s_later_then_it_restarts_anyway_with_its_game_lost() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Refuses("Couldn't write data/s/state.json: the disk is full".into()));
    w.restart(automatic("the watchdog"));
    assert_eq!(saves_sent(&w), 1);
    assert!(w.status_line().contains("saving its game"), "{}", w.status_line());
    w.pass(SAVE_RETRY.as_secs_f64() - 1.0);
    assert_eq!(saves_sent(&w), 1, "not before 30 s");
    w.pass(1.0);
    assert_eq!(saves_sent(&w), 2, "once more");
    assert_eq!(w.stops(), 1, "then the restart goes ahead");
    let lost = Event::SaveLost { reason: "the watchdog".into(), why: "Couldn't write data/s/state.json: the disk is full".into() };
    assert!(w.events().contains(&lost));
    assert_eq!(w.logged("restarting anyway: its game couldn't be saved first"), 1);
    assert_eq!(w.starts.len(), 2);
}

#[test]
fn a_save_with_no_reply_is_never_sent_again_and_its_saved_event_lets_the_restart_go() {
    let mut w = World::up(0);
    w.saving = Some(Saving::SilentThenSaved);
    w.restart(automatic("the watchdog"));
    assert_eq!(saves_sent(&w), 1);
    assert_eq!(w.stops(), 1, "the server said it saved: on with the restart");
    assert!(!w.saw("server.save_lost"));

    let mut silent = World::up(0);
    silent.saving = Some(Saving::NoReply);
    silent.restart(automatic("the watchdog"));
    silent.pass(SAVE_RETRY.as_secs_f64() - 1.0);
    assert_eq!(silent.stops(), 0, "listening for its `saved` a while more");
    silent.pass(2.0);
    assert_eq!(saves_sent(&silent), 1, "it may have run: never sent twice (P4)");
    assert_eq!(silent.stops(), 1);
    assert!(silent.saw("server.save_lost"));
}

#[test]
fn a_save_left_unanswered_is_given_up_on() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Holds);
    w.restart(automatic("the watchdog"));
    w.pass(SAVE_WAIT.as_secs_f64() + 6.0);
    assert_eq!(w.stops(), 1);
    assert_eq!(saves_sent(&w), 1);
    assert!(w.saw("server.save_lost"));
}

#[test]
fn a_server_that_cant_save_restarts_without_asking() {
    let mut old = World::up(0);
    old.feed(Input::Saves(false)); // a program from before 0.10.3
    old.restart(automatic("the watchdog"));
    assert_eq!(saves_sent(&old), 0);
    assert_eq!(old.stops(), 1);
    assert_eq!(old.logged("its program has no `state save`"), 1);
    assert_eq!(old.checked, 1, "still checked");

    let mut deaf = without_a_console(0);
    assert_eq!(deaf.phase(), Phase::Running);
    deaf.restart(automatic("the watchdog"));
    assert_eq!(saves_sent(&deaf), 0);
    assert_eq!(deaf.logged("it has no console"), 1);
    assert_eq!(deaf.stops(), 1);
}

#[test]
fn a_crash_during_the_save_starts_it_again_at_once() {
    let mut w = World::up(0);
    w.saving = Some(Saving::Holds);
    w.restart(automatic("the watchdog"));
    w.crash(Some(Exit::Code(3)));
    w.pass(1.0);
    assert_eq!(w.starts.len(), 2, "it was coming back anyway");
}

#[test]
fn a_restart_of_its_game_alone_or_through_its_console_is_neither_checked_nor_saved() {
    // The process stays: nothing reads its file again, and its supervisor keeps what a save would bring back
    let mut w = World::up(0);
    w.restart(Restart { when: When::AfterGame, game: true, ..automatic("a mod is updating") });
    assert_eq!(w.sent(), ["restart"]);
    assert_eq!(w.checked, 0);
}

// ---- the phase rule (P3) -------------------------------------------------------------------------------------------

#[test]
fn after_the_game_in_its_lobby_with_players_on_is_due_now() {
    let mut w = World::up(2);
    w.game(GamePhase::NoGame, "Guardian", "Slayer");
    w.restart(after_game("a Project Reclaimer update came out"));
    assert_eq!(w.phase(), Phase::Countdown, "no game under way: its short notice now");
    assert!(w.says()[0].contains("This server restarts before the next game"), "{:?}", w.says());
}

#[test]
fn a_phase_not_reported_waits_for_the_server_to_empty() {
    let mut w = World::up(2);
    w.restart(after_game("the daily restart"));
    assert!(w.m.planned().is_some());
    w.pass(600.0);
    assert_eq!(w.phase(), Phase::Running, "no phase said: no telling when its game ends");
    w.game(GamePhase::Other("unknown".into()), "Guardian", "Slayer");
    assert_eq!(w.phase(), Phase::Running, "`unknown` isn't a phase reported");
    w.players(0);
    w.pass(1.0);
    assert_eq!(w.stops(), 1, "empty: now");
}

#[test]
fn a_round_of_a_game_under_way_isnt_its_end_but_any_other_phase_is() {
    let mut w = World::up(2);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("the daily restart"));
    w.game(GamePhase::Other("round_over".into()), "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Running);
    w.game(GamePhase::Other("between_rounds".into()), "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Running);
    w.game(GamePhase::Other("postgame".into()), "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Countdown);
}

// ---- the link, and what players are told ---------------------------------------------------------------------------

#[test]
fn a_plan_after_the_game_is_called_off_when_its_consoles_link_drops() {
    let mut w = World::up(2);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a Project Reclaimer update came out"));
    w.feed(Input::Console(Console::Disconnected));
    assert!(w.m.planned().is_none());
    assert!(w.events().contains(&Event::PlanDropped { reason: "a Project Reclaimer update came out".into() }));
    assert_eq!(w.logged("restarting it once it's back would drop everyone a second time"), 1);
    w.connect(2);
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    w.pass(5.0);
    assert_eq!(w.stops(), 0, "not restarted once it's back");
}

#[test]
fn a_plan_for_when_its_empty_outlives_a_dropped_link() {
    let mut w = World::up(2);
    w.restart(Restart { when: When::WhenEmpty, ..automatic("a mod is updating") });
    w.feed(Input::Console(Console::Disconnected));
    assert!(w.m.planned().is_some(), "nobody is dropped by a restart when nobody's on");
    let mut absent = without_a_console(1);
    absent.restart(after_game("the daily restart"));
    absent.feed(Input::Console(Console::Absent));
    assert!(absent.m.planned().is_some(), "no console: no link to drop");
}

#[test]
fn players_told_of_a_plan_are_told_when_its_called_off() {
    let mut w = World::up(2);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a Project Reclaimer update came out"));
    assert!(w.ask(Request::CallOff { reason: "a Project Reclaimer update came out".into() }).ok);
    assert_eq!(
        w.says(),
        [
            "[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after this game: a Project Reclaimer update came out.",
            "[^_^] The restart planned after this game has been called off. Keep it clean!",
        ]
    );
}

#[test]
fn a_hung_servers_restart_skips_its_save_and_says_why() {
    // The keepalive's restart: its console has gone quiet, so no save can be sent; none is tried and nothing is
    // waited for (decided 2026-12-03)
    let mut w = World::up(0);
    w.feed(Input::Console(Console::Disconnected));
    w.saving = Some(Saving::Refuses("its console isn't connected".into())); // as the service would answer
    w.restart(Restart { countdown: Some(0), ..automatic("not responding") });
    assert_eq!(saves_sent(&w), 0, "never sent");
    assert_eq!(w.stops(), 1, "no 30 s");
    assert_eq!(w.checked, 1, "still checked");
    assert_eq!(
        w.logged("its game isn't saved first: its console isn't connected, and no save can be sent without it"),
        1
    );
    assert!(!w.saw("server.save_lost"), "nothing was tried, so nothing failed");
    assert_eq!(w.starts.len(), 2);

    // One that refuses Huragok (a wrong password, a lockout) likewise
    let mut refused = World::up(0);
    refused.feed(Input::Console(Console::Refused("wrong password".into())));
    refused.restart(Restart { countdown: Some(0), ..automatic("not responding") });
    assert_eq!(saves_sent(&refused), 0);
    assert_eq!(refused.stops(), 1);
    assert_eq!(refused.logged("its game isn't saved first: its console refuses Huragok (wrong password)"), 1);
}
