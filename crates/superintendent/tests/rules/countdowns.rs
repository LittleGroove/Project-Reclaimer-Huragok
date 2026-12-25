//! Countdowns, restarts now, after the game and when empty, and what counts as an automatic restart.

use superintendent::*;

use crate::harness::*;

const NOW_RESTARTING: &str = "[-.-] PARDON OUR DUST! Server is restarting now: join again in a minute or two.";

fn up_with(kept: Kept, players: u32) -> World {
    let mut w = World::booted(config(), kept);
    w.pass(0.0);
    w.connect(players);
    assert_eq!(w.phase(), Phase::Running);
    w
}

#[test]
fn the_countdown_ladder_warns_then_restarts() {
    let mut w = World::up(1);
    let answer = w.restart(Restart { reason: "testing".into(), ..Restart::default() });
    assert!(answer.ok && answer.message.contains("warning players"), "{answer:?}");
    assert_eq!(w.phase(), Phase::Countdown);
    assert_eq!(w.says(), ["[o_O] PLEASE REMAIN CALM! Server restarting in 10 seconds."]);
    w.pass(5.0);
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 5 seconds.");
    w.pass(3.5); // several rungs fall due at once: only the smallest is said
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 2 seconds.");
    assert_eq!(w.says().len(), 3);
    assert!(w.status_line().starts_with("RESTART IN"), "{}", w.status_line());
    w.pass(2.0);
    assert_eq!(w.says().last().unwrap(), NOW_RESTARTING);
    assert_eq!(w.stops(), 1);
    assert!(w.saw("server.restarting"));
    assert_eq!(w.phase(), Phase::Booting, "stopped, gone, started again");
    assert_eq!(w.starts.len(), 2);
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    let restarted = Event::Restarted { reason: "testing".into(), by: "Superintendent".into() };
    assert!(w.events().contains(&restarted));
}

#[test]
fn a_cancelled_shutdown_tells_players_and_keeps_it_running() {
    let mut w = World::up(1);
    w.stop();
    assert_eq!(w.says(), ["[o_O] PLEASE REMAIN CALM! Server shutting down in 10 seconds."]);
    assert!(w.status_line().starts_with("STOP IN"));
    assert!(w.cancel().ok);
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.says().last().unwrap(), "[^_^] The server shutdown has been cancelled. Keep it clean!");
    assert!(w.m.record().wanted);
    assert!(w.saw("server.countdown_cancelled"));
}

#[test]
fn everyone_leaving_during_a_countdown_ends_it_after_empty_seconds() {
    let mut w = World::up(1);
    w.restart(Restart::default());
    w.players(0);
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Countdown);
    w.pass(4.0);
    assert_eq!(w.stops(), 1);
    assert_eq!(w.logged("everyone left during the countdown; restarting now"), 1);
}

#[test]
fn nobody_on_means_no_countdown() {
    let mut w = World::up(0);
    // Its settings are checked first, and the check answers after this does: said so (the switch's rehearsal, 2026-12-23)
    assert_eq!(w.restart(Restart::default()).message, RESTARTING_ONCE_CHECKED);
    assert_eq!(w.stops(), 1);
    assert_eq!(w.starts.len(), 2);
    assert!(w.says().is_empty());
    assert_eq!(w.logged("skipping the countdown: nobody is connected"), 1);
}

#[test]
fn a_server_whose_players_arent_read_yet_isnt_taken_for_empty() {
    // The console sends no list of players as it connects: until the first `players` reply, an empty list isn't an
    // empty server, and a restart then skipped the players' countdown on a full one (audit 2026-11, 1.8).
    let mut w = World::up(0);
    assert!(w.m.empty_at(&w.now()));
    w.feed(Input::Console(Console::Disconnected));
    assert!(!w.m.empty_at(&w.now()));
    w.feed(Input::Console(Console::Connected)); // Huragok has just connected again to a server full of players
    assert_eq!(w.m.players(), None);
    assert!(!w.m.empty_at(&w.now()));
    assert!(w.restart(automatic("the daily restart")).ok);
    assert!(w.m.countdown().is_some_and(|c| !c.go), "a countdown, to be safe");
    assert!(w.cancel().ok);
    w.players(0); // read, and nobody's on
    assert!(w.m.empty_at(&w.now()));
    assert!(w.restart(automatic("the daily restart")).ok);
    assert!(w.m.countdown().is_none_or(|c| c.go));
    assert_eq!(w.stops(), 1);
}

#[test]
fn a_crash_started_again_counts_as_a_restart_and_so_does_a_game_the_program_starts_again() {
    // "Restarted again and again" counted only Huragok's own automatic restarts: a server crashing every 15 minutes
    // never alerted (decided 22 December 2026; audit 2026-12-07, I7)
    let mut w = World::up(0);
    w.advance(900.0);
    w.crash(Some(Exit::Code(3))); // up 15 minutes, then it exits on its own: started again from here
    assert_eq!(w.m.restarts_lately(&w.now()), 1);
    let counted: Vec<&String> = w.effects.iter().filter_map(|e| match e { Effect::CountRestart { why, .. } => Some(why), _ => None }).collect();
    assert_eq!(counted.len(), 1);
    assert!(counted[0].starts_with("it exited on its own after 15m"), "{counted:?}");
    w.pass(6.0);
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    // 0.10's program starts its crashed game again by itself: one more
    w.feed(Input::GameCrashed);
    assert_eq!(w.m.restarts_lately(&w.now()), 2);
    // A person's restart isn't counted
    assert!(w.restart(Restart { countdown: Some(0), ..Restart::default() }).ok);
    w.connect(0);
    assert_eq!(w.m.restarts_lately(&w.now()), 2);
}

#[test]
fn many_automatic_restarts_are_counted_and_said_but_never_stopped() {
    // Until 0.6.0 more than restarts_per_hour automatic restarts FAULTED the server, after taking its players off:
    // restarts doing their job (an update, the watchdog) were stopped. Now they're a count, and an alert (F1).
    let kept = Kept { restarts: restarts_ago(&[100, 200, 300, 400, 500, 600]), ..Kept::default() };
    let mut w = up_with(kept, 0);
    let watchdog = Restart { countdown: Some(0), by: "Watchdog".into(), ..automatic("the server is struggling") };
    assert!(w.restart(watchdog).ok);
    assert_eq!(w.m.restarts_lately(&w.now()), MANY_RESTARTS + 1);
    // Said once, by the watchdog's restart-loop alert at 6: the Superintendent's own line at the 7th, and its event
    // that nothing read, are gone (decided 22 December 2026)
    assert_eq!(w.logged("automatic restarts in the last hour"), 0);
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.m.record().fault_reason, None);
    assert_eq!(w.starts.len(), 2, "the first start and the restart");
}

#[test]
fn a_cancelled_restart_isnt_counted_among_the_automatic_ones() {
    // Counted as its countdown began, a restart cancelled stayed in the count (audit 2026-11).
    let mut w = World::up(1);
    assert!(w.restart(automatic("the watchdog")).ok);
    assert_eq!(w.phase(), Phase::Countdown);
    assert_eq!(w.m.restarts_lately(&w.now()), 1);
    let at = w.wall();
    assert_eq!(w.count(&Effect::CountRestart { at, why: "the watchdog".into() }), 1);
    assert!(w.cancel().ok);
    assert_eq!(w.m.restarts_lately(&w.now()), 0);
    assert_eq!(w.count(&Effect::UncountRestart { at }), 1);
}

#[test]
fn a_cancelled_restart_takes_back_its_own_count_never_a_crash_counted_during_it() {
    // The server side's fixer (December 2026): a cancel took back the last restart counted, which, once a crash's start
    // again counts too (decided 22 December 2026), could be a crash's counted during the countdown: the crash went from the
    // count, and the countdown's restart that didn't happen stayed. A stop's countdown turned into a person's restart
    // counted nothing, so it takes nothing back
    let mut w = World::up(1);
    assert!(w.restart(automatic("the watchdog")).ok);
    let began = w.wall();
    w.pass(3.0); // of its 10 s
    assert_eq!(w.phase(), Phase::Countdown);
    w.feed(Input::GameCrashed); // 0.10's program starts its crashed game again, during the countdown
    let crashed = w.wall();
    assert_ne!(began, crashed);
    assert_eq!(w.m.restarts_lately(&w.now()), 2);
    assert!(w.cancel().ok);
    assert_eq!(w.m.restarts_lately(&w.now()), 1, "the crash's stays");
    assert_eq!(w.count(&Effect::UncountRestart { at: began }), 1, "the countdown's own taken back");
    assert_eq!(w.count(&Effect::UncountRestart { at: crashed }), 0, "never the crash's");
    // The same when its check refuses the restart
    w.checks = Some(Err("unknown field `restore_stat`".into()));
    assert!(w.restart(automatic("the daily restart")).ok);
    let began = w.wall();
    w.pass(3.0);
    assert_eq!(w.phase(), Phase::Countdown);
    w.feed(Input::GameCrashed);
    let crashed = w.wall();
    for _ in 0..30 {
        w.pass(1.0);
    }
    assert_eq!(w.phase(), Phase::Running, "not restarted: its check failed");
    assert_eq!(w.count(&Effect::UncountRestart { at: began }), 1);
    assert_eq!(w.count(&Effect::UncountRestart { at: crashed }), 0);
    assert_eq!(w.m.restarts_lately(&w.now()), 2, "both crashes stay");
}

#[test]
fn only_the_last_hours_automatic_restarts_are_kept() {
    let kept = Kept { restarts: restarts_ago(&[7200, 100, 200]), ..Kept::default() };
    let mut w = World::booted(config(), kept);
    assert_eq!(w.m.restarts_lately(&w.now()), 2);
    w.pass(3600.0);
    assert_eq!(w.m.restarts_lately(&w.now()), 0);
}

#[test]
fn an_admins_restart_warns_everyone_and_isnt_counted_as_automatic() {
    // !restartserver: the countdown the window's R gives, the reason in it, the admin in the history.
    let mut w = up_with(Kept { restarts: restarts_ago(&[100, 200, 300]), ..Kept::default() }, 1);
    let admin = Restart { reason: "lag (requested by Admin)".into(), by: "Admin".into(), ..Restart::default() };
    assert!(w.restart(admin).ok);
    assert_eq!(w.phase(), Phase::Countdown);
    assert_eq!(w.m.restarts_lately(&w.now()), 3);
    assert_eq!(w.history().last().unwrap(), &(History::Restart, "lag (requested by Admin) (by Admin)".to_string()));
    assert_eq!(w.says(), ["[o_O] PLEASE REMAIN CALM! Server restarting in 10 seconds."]);
    for _ in 0..4 {
        w.pass(3.0);
    }
    assert_eq!(w.says().last().unwrap(), NOW_RESTARTING);
    assert_eq!(w.stops(), 1);
    assert_eq!(w.phase(), Phase::Booting, "not faulted");
    assert_eq!(w.starts.len(), 2);
}

#[test]
fn an_admins_own_countdown_warns_at_the_usual_steps_below_it() {
    // !restartserver 7m: a countdown of that length, then the usual warn_seconds (here 10, 5, 2) below it; a length
    // a part gives warns only at its start.
    let mut w = World::up(1);
    let admin = Restart {
        reason: "lag (requested by Admin)".into(),
        by: "Admin".into(),
        countdown: Some(7),
        ..Restart::default()
    };
    w.restart(admin);
    assert_eq!(w.says(), ["[o_O] PLEASE REMAIN CALM! Server restarting in 7 seconds."]);
    assert_eq!(w.m.countdown().unwrap().pending, [5, 2]);
    w.pass(2.5);
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 5 seconds.");
    assert!(w.cancel().ok);
    w.restart(Restart { countdown: Some(7), ..automatic("not responding") }); // not a person's: no steps
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 7 seconds.");
    assert!(w.m.countdown().unwrap().pending.is_empty());
}

#[test]
fn a_planned_restart_waits_for_the_game_then_gives_short_notice() {
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    // Its check runs when it's due, so the answer says it comes then (decided 24 December 2026)
    let then = "; `dedicated check` runs then, and a problem it finds leaves it running (its row says why)";
    assert_eq!(w.restart(after_game("performance")).message, format!("restart planned after game{then}"));
    assert_eq!(w.m.planned().map(|p| p.when), Some(When::AfterGame));
    assert_eq!(w.says(), ["[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after this game: performance."]);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Countdown);
    assert!(w.m.planned().is_none());
    assert_eq!(w.says().last().unwrap(), "[o_O] PLEASE REMAIN CALM! Server restarting in 3 seconds.");
    assert!(w.cancel().ok);
    assert_eq!(w.phase(), Phase::Running);
}

#[test]
fn a_restart_after_the_game_tells_players_its_own_words_and_an_empty_server_restarts_now() {
    let tell = lore::callout("mod update", "A new version of HugeGrass is out: this server restarts after this game to put it in.")
        .unwrap();
    let update = || Restart { tell: Some(tell.clone()), ..after_game("installing a new version of HugeGrass") };
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(update());
    assert_eq!(
        w.says(),
        ["[^_^] YOUR TAX DOLLARS AT WORK! A new version of HugeGrass is out: this server restarts after this game to put it in."]
    );
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.cancel().ok);
    w.players(0); // nobody on: at once, and the log says why
    w.restart(update());
    assert_eq!(w.logged("nobody is on, so it restarts now: installing a new version of HugeGrass"), 1);
    assert_eq!(w.stops(), 1);
}

#[test]
fn an_admins_restart_after_the_game_isnt_counted_as_automatic() {
    // !restartserver gameover: planned for the game's end, and once due a person's restart, like the window's R.
    let mut w = up_with(Kept { restarts: restarts_ago(&[100, 200, 300]), ..Kept::default() }, 1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    let admin = Restart { by: "Admin".into(), manual: true, ..after_game("broken map (requested by Admin)") };
    assert!(w.restart(admin).ok);
    assert!(w.m.planned().unwrap().manual);
    assert_eq!(
        w.says(),
        ["[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after this game: broken map (requested by Admin)."]
    );
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    assert!(w.m.countdown().unwrap().manual);
    assert_eq!(w.m.restarts_lately(&w.now()), 3);
    for _ in 0..3 {
        w.pass(2.0);
    }
    assert_eq!(w.stops(), 1);
    assert_eq!(w.starts.len(), 2, "not faulted");
}

#[test]
fn a_restart_now_replaces_one_planned_after_the_game() {
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("the server is struggling"));
    assert!(w.m.planned().is_some());
    w.restart(Restart { countdown: Some(30), ..automatic("nobody can join") });
    assert_eq!(w.phase(), Phase::Countdown);
    assert!(w.m.planned().is_none(), "not again after the next game");
    assert_eq!(w.logged("the restart planned after game is now a restart now"), 1);
}

#[test]
fn a_restart_after_the_game_has_no_time_limit() {
    // It used to give up after 30 minutes and restart with the usual countdown, cutting the game. Now it waits for
    // the game to end however long it runs; everyone leaving still sets it off at once.
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a mod update"));
    for _ in 0..4 {
        w.pass(3600.0);
    }
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.m.countdown().is_none() && w.m.planned().is_some());
    w.players(0);
    assert!(w.m.planned().is_none());
    assert_eq!(w.stops(), 1, "nobody on: no countdown");
}

#[test]
fn a_finished_for_another_game_doesnt_end_the_one_being_played() {
    // 0.9.18 sends `finished` for the next game before it starts: only the game that was playing counts.
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a Workshop update"));
    w.game(GamePhase::Finished, "Guardian", "Slayer");
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.m.planned().is_some());
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Countdown);
}

#[test]
fn after_a_crash_the_new_runs_first_lobby_isnt_the_planned_games_end() {
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("updating to 0.9.21"));
    w.crash(None); // mid-game
    assert_eq!(w.phase(), Phase::Backoff);
    assert!(w.m.planned().is_none());
    // Its console went with it, first: the link dropped, so the plan is called off (P3)
    assert_eq!(w.logged("the restart planned after this game (updating to 0.9.21) is called off: its console's link dropped"), 1);
    w.pass(6.0);
    w.connect(1);
    assert_eq!(w.phase(), Phase::Running);
    w.game(GamePhase::NoGame, "Guardian", "Slayer");
    assert_eq!(w.phase(), Phase::Running, "not restarted again on coming back");
    assert!(w.m.countdown().is_none());
}

#[test]
fn a_crash_the_program_restarts_by_itself_doesnt_end_the_planned_game() {
    // The program restarting its game after a crash isn't an exit Huragok sees: the plan stayed with the crashed game,
    // and the new game's first lobby counted as its end, restarting it as players came back (audit 2026-11, 8.3).
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a Workshop update"));
    w.feed(Input::GameCrashed);
    w.game(GamePhase::NoGame, "Guardian", "Slayer");
    assert!(w.m.countdown().is_none() && w.m.planned().is_some(), "still planned, not fired now");
    w.game(GamePhase::Playing, "Guardian", "Slayer");
    w.game(GamePhase::Finished, "Guardian", "Slayer");
    assert!(w.m.planned().is_none());
    assert_eq!(w.phase(), Phase::Countdown, "after that game");
}

#[test]
fn a_restart_of_its_game_over_the_console_is_answered_once_the_console_replies() {
    let mut w = World::up(0);
    let ask = |reason: &str| Request::RestartGame { now: false, reason: reason.into(), by: "Updates".into() };
    let answer = w.ask(ask("a Workshop update"));
    assert_eq!(answer, Answer::yes("restarting its game"));
    assert_eq!(w.sent(), ["restart"]);
    assert!(w.saw("server.worker_restarted"));
    assert!(w.history().contains(&(History::Restart, "a Workshop update (its game only, over the console)".into())));
    assert_eq!(w.phase(), Phase::Running, "the process stays");
    w.console_answers = Some(Err("players are on".into()));
    assert_eq!(w.ask(ask("again")), Answer::no("players are on"));
    w.feed(Input::Console(Console::Disconnected));
    assert_eq!(w.ask(ask("again")), Answer::no("its console isn't connected"));
    w.stop_now("");
    assert_eq!(w.ask(ask("again")), Answer::no("it isn't running (idle)"));
}

#[test]
fn call_off_cancels_only_the_restart_planned_for_that_reason() {
    let mut w = World::up(1);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(after_game("a Workshop update"));
    assert!(!w.ask(Request::CallOff { reason: "something else".into() }).ok);
    assert!(w.m.planned().is_some());
    assert!(w.ask(Request::CallOff { reason: "a Workshop update".into() }).ok);
    assert!(w.m.planned().is_none());
    assert!(w.saw("server.plan_cancelled"));
}
