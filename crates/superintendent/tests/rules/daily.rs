//! The daily restart: once a day at a local time, after the game in progress, never for a server just refreshed.

use superintendent::*;

use crate::harness::*;

fn daily(at: &str) -> Config {
    Config { daily_restart: DailyTime::parse(at).unwrap(), ..config() }
}

fn daily_restarts(w: &World) -> usize {
    w.events().iter().filter(|event| matches!(event, Event::Restarting { reason, .. } if reason == "daily restart")).count()
}

#[test]
fn a_daily_restart_is_skipped_for_a_server_restarted_lately() {
    // Restarted at 02:05 for an update, it's fresh at 04:05: the daily restart would only take its players off again
    // (decided 2 Nov 2026). A run older than DAILY_FRESH still gets it.
    let day = d(2027, 1, 15);
    let mut w = World::up_at(daily("04:00"), local(day, 2, 5), 0);
    w.pass_until(local(day, 4, 5));
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.stops(), 0);
    assert_eq!(w.m.record().daily_fired, Some(day), "done with for the day: not later");
    assert_eq!(w.logged("daily restart skipped: it was restarted 2h 0m ago"), 1);
    assert_eq!(w.history().last().unwrap().1, "daily restart skipped: up 2h 0m, refreshed already");
    w.pass_until(local(day, 4, 20));
    assert_eq!(w.logged("daily restart skipped"), 1, "once");

    let mut w = World::up_at(daily("04:00"), local(d(2027, 1, 14), 21, 5), 0);
    w.pass_until(local(day, 4, 5)); // up 7 hours
    assert_eq!(daily_restarts(&w), 1);
    assert_eq!(w.stops(), 1, "nobody on: no countdown");
}

#[test]
fn the_daily_restart_fires_once_in_its_window() {
    let day = d(2027, 1, 15);
    let mut w = World::up_at(daily("04:00"), local(d(2027, 1, 14), 3, 0), 0);
    w.pass_until(local(day, 3, 0)); // up a day: not fresh
    assert_eq!(w.phase(), Phase::Running, "before its time");
    w.pass_until(local(day, 4, 10));
    assert_eq!(w.m.record().daily_fired, Some(day));
    assert_eq!((daily_restarts(&w), w.stops()), (1, 1));
    w.connect(0); // back up, later the same day: not again
    w.pass_until(local(day, 4, 20));
    assert_eq!((daily_restarts(&w), w.stops()), (1, 1));
    assert_eq!(w.logged("daily restart skipped"), 0, "not due at all, not skipped");

    // Opened at noon: the slot is missed, not fired.
    let mut w = World::up_at(daily("04:00"), local(d(2027, 1, 14), 12, 0), 0);
    w.pass_until(local(day, 12, 0));
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(daily_restarts(&w), 0);
    assert_eq!(w.m.next_daily_text(&w.now()), "daily restart 04:00 (in 16h 0m)");
}

#[test]
fn a_daily_restart_close_to_midnight_is_still_due_just_after_it() {
    // 23:45, and the server was busy (or not up long enough) until 00:05: yesterday's slot is still inside its window,
    // so it fires, once, kept by its own date.
    let evening = d(2027, 1, 14);
    let mut w = World::up_at(daily("23:45"), local(d(2027, 1, 13), 23, 40), 0);
    w.pass_until(local(evening, 23, 40)); // up a day
    assert_eq!(w.phase(), Phase::Running, "before its time");
    w.pass_until(local(d(2027, 1, 15), 0, 5));
    assert_eq!(w.m.record().daily_fired, Some(evening), "the slot's own date");
    assert_eq!(daily_restarts(&w), 1);
}

#[test]
fn the_daily_restart_joins_a_restart_already_planned_for_after_the_game() {
    // A Workshop update planned for after the game at 03:50; at 04:00 the daily restart is due. It doesn't cut the
    // game (decided 22 Nov 2026) and doesn't plan a second restart: the one planned does both, when the game ends,
    // and runs the update's job. No time limit: still waiting at 06:00.
    let day = d(2027, 1, 15);
    let mut w = World::up_at(daily("04:00"), local(d(2027, 1, 14), 3, 50), 1);
    w.pass_until(local(day, 3, 50));
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.add_job("workshop", "installing new Workshop versions", JobRuns::Says("swapped".into()));
    w.restart(after_game("installing new Workshop versions"));
    assert_eq!(w.m.planned().unwrap().requested, w.wall(), "stamped from the clock it was handed");
    w.pass_until(local(day, 4, 0) + std::time::Duration::from_secs(5));
    assert_eq!(w.phase(), Phase::Running, "the game goes on");
    assert!(w.m.countdown().is_none());
    assert_eq!(w.m.planned().unwrap().reason, "installing new Workshop versions");
    assert_eq!(w.history().last().unwrap().1, "daily restart: done by the restart planned for after this game");
    w.pass_until(local(day, 6, 0)); // two hours on: no limit, it still waits
    assert!(w.phase() == Phase::Running && w.m.planned().is_some());
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    assert_eq!(w.phase(), Phase::Countdown);
    assert!(w.m.planned().is_none());
    for _ in 0..12 {
        w.pass(1.0);
    }
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.starts.len(), 2);
    assert_eq!(w.ran, [("workshop".to_string(), false)], "its job ran, with the server stopped");
}

#[test]
fn the_daily_restart_waits_for_the_game_to_end() {
    // Due at 04:00 with a game on: players are told it restarts after this game, and it does, however long the game
    // runs (decided 22 Nov 2026: a Forge session's save is never cut for it).
    let day = d(2027, 1, 15);
    let mut w = World::up_at(daily("04:00"), local(d(2027, 1, 14), 3, 59), 1);
    w.pass_until(local(day, 3, 59));
    w.game(GamePhase::Playing, "Sandbox", "Forge");
    w.pass_until(local(day, 4, 0) + std::time::Duration::from_secs(30));
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.m.countdown().is_none());
    assert_eq!(w.m.planned().map(|p| p.when), Some(When::AfterGame));
    assert!(w.says().last().unwrap().ends_with("This server restarts after this game: daily restart."));
    w.pass_until(local(day, 7, 0)); // a three-hour Forge session
    assert_eq!((w.phase(), w.stops()), (Phase::Running, 0));
    w.game(GamePhase::Finished, "Sandbox", "Forge");
    assert_eq!(w.phase(), Phase::Countdown);
    assert_eq!(w.m.countdown().unwrap().label(), "daily restart");
}
