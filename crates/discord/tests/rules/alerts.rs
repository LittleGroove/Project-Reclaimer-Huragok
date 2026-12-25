//! Alerts: a ticket a problem, its repeat window and the grace after a start kept in `cooldowns`, so a restart never
//! posts them again (X6); closed when the server's back, with how long it was down.

use discord::{Bot, Cx, fake};
use serde_json::json;

use crate::world::*;

fn alerts_on() -> World {
    World::with(&[("feed.alerts.enabled", "true"), ("feed.servers.enabled", "true"), ("channels.huragok-logs", "\"4003\"")])
}

#[test]
fn a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart() {
    let mut w = alerts_on();
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", json!({"why": "exited after 5m (exit code 1)"}));
    w.advance(2);
    let alerts = w.posts(fake::ALERTS);
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].contains("The server stopped by itself") && alerts[0].contains("[;_;] Superintendent"), "{alerts:?}");
    // Huragok restarts: a new bot, the same database
    w.bot = Bot::new();
    let clock = w.clock();
    w.bot.boot(&Cx { db: w.db.conn(), clock });
    w.settle();
    w.server(ALPHA, "server.crashed", json!({"why": "again"}));
    w.advance(2);
    assert_eq!(w.posts(fake::ALERTS).len(), 1, "said lately: not again, and no second card");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-crashed'"), 1);
    w.nothing_refused();
}

#[test]
fn a_server_back_closes_its_alert_with_how_long_it_was_down() {
    let mut w = alerts_on();
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", json!({"why": "x"}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.jump(300);
    w.up = vec![(ALPHA, true), (BRAVO, true)];
    w.server(ALPHA, "server.ready", json!({}));
    w.advance(2);
    assert_eq!(w.ticket(ticket).0, "closed");
    let lines: String = w.db.conn().query_row("SELECT group_concat(text, '|') FROM ticket_lines WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(lines.contains("back after 5 minutes"), "{lines}");
    assert_eq!(w.ticket(ticket).1, fake::LOGS, "the Superintendent's: to huragok-logs");
    // A new crash is a new incident
    w.server(ALPHA, "server.crashed", json!({"why": "y"}));
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-crashed'"), 2);
}

#[test]
fn a_game_crash_is_an_alert_with_the_players_it_dropped_once_a_window_and_over_when_its_game_is_back() {
    // Decided 4 December 2026: a 0.10 game crash (the program starting its game again by itself) on
    // Discord too, not only in the window, with the players it dropped and what its log said
    let mut w = alerts_on();
    let crash = json!({
        "class": "an exception", "kind": "exception",
        "why": "it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10)); if this keeps happening, send its log with a bug report",
        "dropped": 7,
        "fault": "an access violation executing 0x10 (exception 0xc0000005 at 0x10), in a thread of the program's own, not the game's code",
    });
    w.server(ALPHA, "server.game_crashed", crash.clone());
    w.advance(2);
    let alerts = w.posts(fake::ALERTS);
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert!(alerts[0].contains("Its game crashed (an exception): it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10))"), "{alerts:?}");
    assert!(alerts[0].contains("; 7 players dropped. Project Reclaimer is starting it again."), "{alerts:?}");
    assert!(alerts[0].contains("Its log: an access violation executing 0x10"), "{alerts:?}");
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-crashed' AND problem = 'server:1'"), 1, "the crash alert's own card, Alpha's problem");
    // Its game is back (a new game worker): the alert is over
    w.server(ALPHA, "server.game_back", json!({}));
    w.advance(2);
    assert_eq!(w.ticket(ticket).0, "closed");
    let lines: String = w.db.conn().query_row("SELECT group_concat(text, '|') FROM ticket_lines WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(lines.contains("Its game is back"), "{lines}");
    // Crashing again and again within the repeat window: said once, through Huragok's own restart too (X6)
    for _ in 0..3 {
        w.server(ALPHA, "server.game_crashed", crash.clone());
        w.advance(2);
        w.server(ALPHA, "server.game_back", json!({}));
        w.advance(2);
    }
    w.bot = Bot::new();
    let clock = w.clock();
    w.bot.boot(&Cx { db: w.db.conn(), clock });
    w.settle();
    w.server(ALPHA, "server.game_crashed", crash.clone());
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-crashed'"), 1, "once a window");
    // ...and never holds back a crash of the server itself, nor is held back by one
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", json!({"why": "exited after 5m (exit code 1)"}));
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-crashed'"), 2, "the server's own crash: its own card");
    // A window on: said again, with nobody on and no log to quote
    w.jump(31 * 60);
    w.server(BRAVO, "server.game_crashed", json!({"class": "the engine ended", "kind": "engine_exit", "why": "the engine ended", "dropped": 0, "fault": null}));
    w.advance(2);
    let alerts = w.posts(fake::ALERTS);
    let bravo = alerts.iter().find(|a| a.contains("Its game crashed (the engine ended)")).expect("Bravo's");
    assert!(bravo.contains("the engine ended; nobody was on. Project Reclaimer is starting it again.") && !bravo.contains("Its log"), "{bravo}");
    w.nothing_refused();
}

#[test]
fn performance_alerts_wait_the_grace_after_a_start() {
    let mut w = alerts_on();
    w.server(ALPHA, "server.starting", json!({}));
    w.server(ALPHA, "watchdog.health", json!({"level": "slow", "previous": "healthy", "reasons": ["ticks are slow"]}));
    w.advance(2);
    assert!(w.posts(fake::ALERTS).is_empty());
    w.jump(130);
    w.server(ALPHA, "watchdog.health", json!({"level": "slow", "previous": "healthy", "reasons": ["ticks are slow"]}));
    w.advance(2);
    assert_eq!(w.posts(fake::ALERTS).len(), 1);
    w.server(ALPHA, "watchdog.health", json!({"level": "healthy", "previous": "slow", "reasons": []}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert_eq!(w.ticket(ticket).0, "closed", "healthy again: it's over");
}

#[test]
fn a_server_stopped_by_someone_ends_what_was_wrong_with_it() {
    let mut w = alerts_on();
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.faulted", json!({"reason": "it keeps crashing", "retry_at": WALL0 + 600}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert!(w.posts(fake::ALERTS)[0].contains("It tries again <t:"), "{:?}", w.posts(fake::ALERTS));
    w.server(ALPHA, "server.stopped", json!({"by": "Host", "manual": true}));
    w.advance(2);
    assert_eq!(w.ticket(ticket).0, "closed");
}

#[test]
fn the_restart_loop_is_an_alert_on_discord_until_it_calms() {
    let mut w = alerts_on();
    w.server(ALPHA, "server.restart_loop", json!({"count": 7}));
    w.advance(2);
    assert!(w.posts(fake::ALERTS).iter().any(|p| p.contains("restarted 7 times")), "F1: {:?}", w.posts(fake::ALERTS));
    // A crash's start again counts too (decided 22 December 2026), so it says so, never only "something may be restarting
    // it" (the server side's fixer, December 2026)
    assert!(w.posts(fake::ALERTS).iter().any(|p| p.contains("by Huragok or after a crash") && !p.contains("something may be restarting")), "{:?}", w.posts(fake::ALERTS));
    w.server(ALPHA, "server.restart_loop_over", json!({"count": 2}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert_eq!(w.ticket(ticket).0, "closed");
}

#[test]
fn a_restart_dedicated_check_refused_says_whether_the_server_was_left_running_or_stopped() {
    // P1 leaves a working server running; one that wasn't working is stopped instead, and stays stopped until its
    // settings are fixed (decided 22 December 2026)
    let mut w = alerts_on();
    w.server(ALPHA, "server.check_failed", json!({"reason": "the daily restart", "why": "unknown field `restore_stat`", "stopped": false}));
    w.advance(2);
    let posted = w.posts(fake::ALERTS);
    assert!(posted.iter().any(|p| p.contains("so it's left running as it was")), "{posted:?}");
    w.server(BRAVO, "server.check_failed", json!({"reason": "not responding", "why": "unknown field `restore_stat`", "stopped": true}));
    w.advance(2);
    let posted = w.posts(fake::ALERTS);
    let stopped = posted.iter().find(|p| p.contains("It wasn't working (not responding)")).unwrap_or_else(|| panic!("{posted:?}"));
    assert!(stopped.contains("so it's stopped, and stays stopped until that's put right") && stopped.contains("unknown field"), "{stopped}");
    // No check could run (its program isn't in its folder): the alert never blames its settings (the switch's rehearsal,
    // 2026-12-23), as `why` says it whole
    let missing = "the server program (project-reclaimer.exe) isn't in its folder: download it";
    let mut w = alerts_on();
    w.server(ALPHA, "server.check_failed", json!({"reason": "manual restart", "why": missing, "stopped": false}));
    w.advance(2);
    let posted = w.posts(fake::ALERTS);
    let refused = posted.iter().find(|p| p.contains("It wasn't restarted (manual restart)")).unwrap_or_else(|| panic!("{posted:?}"));
    assert!(refused.contains(missing) && !refused.contains("dedicated check") && !refused.contains("settings are broken"), "{refused}");
}

fn raised(kind: &str, discord: bool) -> serde_json::Value {
    json!({"id": "plays-refused:big", "rule": "plays-refused", "kind": kind,
        "text": "The server refuses playlists\\big.playlist.json: game 4 names More Vehicles, which isn't installed.",
        "fix": "Fix the playlist; it keeps playing the old one meanwhile.", "discord": discord})
}

#[test]
fn a_warning_for_the_staff_is_an_alert_with_what_to_do_and_one_only_for_the_window_says_nothing() {
    let mut w = alerts_on();
    w.server(ALPHA, "warning.raised", raised("check", false));
    w.advance(2);
    assert!(w.posts(fake::ALERTS).is_empty(), "one only for the window says nothing in Discord");
    w.server(ALPHA, "warning.raised", raised("refused", true));
    w.advance(2);
    let alerts = w.posts(fake::ALERTS);
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert!(alerts[0].contains("game 4 names More Vehicles") && alerts[0].contains("Fix the playlist") && alerts[0].contains("Alpha"), "{}", alerts[0]);
    assert!(alerts[0].contains("Refused"), "its heading says what kind: {}", alerts[0]);
    let kind: String = w.db.conn().query_row("SELECT kind FROM tickets ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(kind, "alerts-warning-refused", "an alert, by its kind");
    w.nothing_refused();
}

/// Decided 4 December 2026: both team balances on is said on Discord too, the first warning of the
/// catalogue's for information only to go there: its own heading and kind.
#[test]
fn a_warning_for_information_is_an_alert_of_its_own_kind() {
    let mut w = alerts_on();
    let both = json!({"id": "balance-twice", "rule": "balance-twice", "kind": "info",
        "text": "Both team balances are on: its own round balance (round_balance under [teams] in its dedicated.toml) evens its teams during a round.",
        "fix": "One of them is enough.", "discord": true});
    w.server(ALPHA, "warning.raised", both);
    w.advance(2);
    let alerts = w.posts(fake::ALERTS);
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert!(alerts[0].contains("Both team balances are on") && alerts[0].contains("One of them is enough") && alerts[0].contains("Alpha"), "{}", alerts[0]);
    assert!(alerts[0].contains("For your information"), "its heading says what kind: {}", alerts[0]);
    let kind: String = w.db.conn().query_row("SELECT kind FROM tickets ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(kind, "alerts-warning-info", "an alert of its own kind: its channel, colour and ping set apart");
    w.nothing_refused();
}
