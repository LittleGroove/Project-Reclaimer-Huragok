//! The restarts updates plan (D25): a Project Reclaimer release (a stop and start, so the program installs it as it
//! starts) and a held mod update (its game alone over its console, its process staying, so the downloaded update goes
//! in before the new game opens the map, S1b), each after the game or when empty, its players told the real reason.

use superintendent::*;

use crate::harness::*;

const RELEASE: &str = "a Project Reclaimer update came out";
const MOD: &str = "a mod is updating";

fn mod_update(when: When) -> Restart {
    Restart { when, game: true, ..automatic(MOD) }
}

#[test]
fn a_held_mod_update_between_games_says_why_then_restarts_its_game_alone_over_its_console() {
    let mut w = World::up(2);
    w.game(GamePhase::Finished, "Valhalla", "Slayer"); // the server says it's held between games
    assert_eq!(w.restart(mod_update(When::AfterGame)).message, "restart planned after game");
    assert_eq!(w.phase(), Phase::Countdown);
    assert_eq!(w.says()[0], "[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts before the next game: a mod is updating.");
    for _ in 0..10 {
        w.pass(2.0);
    }
    assert_eq!(w.phase(), Phase::Running, "its process stays");
    assert_eq!(w.stops(), 0);
    assert_eq!(w.starts.len(), 1, "never started again");
    assert!(w.sent().contains(&"restart now".to_string()), "{:?}", w.sent());
    assert!(w.says().iter().any(|line| line.ends_with("Server is restarting its game now: join again in a minute.")));
    assert!(w.saw("server.restarting") && w.saw("server.worker_restarted"));
    assert!(w.history().iter().any(|(_, said)| said == "a mod is updating (its game only, over the console)"));
}

#[test]
fn a_held_mod_update_on_an_empty_server_restarts_its_game_at_once_with_a_plain_restart() {
    let mut w = World::up(0);
    w.restart(mod_update(When::AfterGame));
    assert_eq!(w.sent(), ["restart"], "nobody on: `restart`, never `restart now`");
    assert_eq!(w.phase(), Phase::Running);
    assert_eq!(w.stops(), 0);
}

#[test]
fn when_empty_waits_for_nobody_to_be_on_however_many_games_go_by() {
    let mut w = World::up(3);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    assert!(w.restart(mod_update(When::WhenEmpty)).ok);
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    w.game(GamePhase::Playing, "Guardian", "Slayer");
    w.pass(60.0);
    assert!(w.sent().iter().all(|line| !line.starts_with("restart")), "players on: it waits");
    w.players(0);
    w.pass(1.0);
    assert_eq!(w.sent().iter().filter(|line| line.starts_with("restart")).count(), 1);
    assert_eq!(w.stops(), 0);
}

#[test]
fn a_release_restart_after_the_game_tells_players_why_and_stops_and_starts_the_server() {
    let mut w = World::up(2);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    assert!(w.restart(Restart { when: When::AfterGame, ..automatic(RELEASE) }).ok);
    assert_eq!(w.says(), ["[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after this game: a Project Reclaimer update came out."]);
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    for _ in 0..10 {
        w.pass(2.0);
    }
    assert_eq!(w.stops(), 1, "the program installs the release as it starts");
    assert_eq!(w.starts.len(), 2);
    assert!(w.sent().iter().all(|line| !line.starts_with("restart")));
}

#[test]
fn a_release_out_between_games_says_why_before_its_short_notice() {
    let mut w = World::up(1);
    w.game(GamePhase::Finished, "Valhalla", "Slayer");
    w.restart(Restart { when: When::AfterGame, ..automatic(RELEASE) });
    assert_eq!(w.says()[0], "[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts before the next game: a Project Reclaimer update came out.");
    assert_eq!(w.phase(), Phase::Countdown);
}

#[test]
fn a_release_restart_no_longer_needed_is_called_off_and_another_stays() {
    let mut w = World::up(2);
    w.game(GamePhase::Playing, "Valhalla", "Slayer");
    w.restart(Restart { when: When::AfterGame, ..automatic(RELEASE) });
    assert!(!w.ask(Request::CallOff { reason: MOD.into() }).ok, "another's reason calls nothing off");
    assert!(w.m.planned().is_some());
    assert!(w.ask(Request::CallOff { reason: RELEASE.into() }).ok);
    assert!(w.m.planned().is_none());
}

#[test]
fn a_parts_line_is_said_to_players_on_and_never_to_an_empty_server() {
    // test_program_handsoff.py::test_players_are_told_the_moment_the_server_says_it_is_downloading_a_release
    let line = "[-.-] PARDON OUR DUST! This server is updating to Project Reclaimer 0.10.13 and restarts in a few seconds.";
    let mut w = World::up(2);
    assert_eq!(w.ask(Request::Say { text: line.into() }).message, "said");
    assert_eq!(w.says(), [line]);
    let mut empty = World::up(0);
    assert_eq!(empty.ask(Request::Say { text: line.into() }).message, "nobody is on to tell");
    assert!(empty.says().is_empty());
}
