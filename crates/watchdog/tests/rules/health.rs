//! The health line and `!health`: how a server is running now, never what was last seen of one that isn't. From
//! `discordbot/test_a_real_fleet.py` and `servers/test_backends.py`.

use std::time::Duration;

use superintendent::{GamePhase, Phase};
use watchdog::*;

use crate::harness::*;

fn up() -> Picture {
    let mut picture = Picture {
        phase: Some(GamePhase::Playing),
        map: Some("Guardian".into()),
        latency_ms: Some(1.2),
        status_age: Some(Duration::from_secs(41)),
        ..connected(16)
    };
    on_server(&mut picture, [1, 2, 3]);
    picture
}

#[test]
fn a_stopped_server_isnt_called_healthy() {
    // A stopped server read "healthy · RCON 1 ms" for eight hours: what the watchdog last saw, said as if it were now.
    // /health reads the same words.
    let dog = default_dog();
    let server = Server::running(up());
    assert_eq!(
        dog.summary(&server, &now()),
        "healthy · 3 players · playing Guardian · RCON 1 ms · status 41 s old · slow minutes in the last hour: 0"
    );
    for (phase, words) in [
        (Phase::Idle, "stopped"),
        (Phase::Faulted, "faulted: it won't start again by itself"),
        (Phase::Backoff, "waiting to try starting again"),
    ] {
        let stopped = Server { phase, ..Server::running(up()) };
        assert_eq!(dog.summary(&stopped, &now()), words);
    }
}

#[test]
fn a_server_whose_console_went_away_isnt_called_healthy_either() {
    // Its console going away, as when it stops: no players, no RCON time, no "healthy".
    let mut dog = default_dog();
    let away = Picture { connected: false, latency_ms: None, ..up() };
    assert_eq!(dog.summary(&Server::running(away.clone()), &now()), "not answering · RCON not connected");
    feed(&mut dog, [(Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }, now().mono)]);
    dog.judge(&Server::running(away.clone()), &now());
    assert_eq!(
        dog.summary(&Server::running(away), &now()),
        "critical · RCON not connected · dropped 28 of 28 players at once"
    );
}

#[test]
fn the_health_line_says_what_it_measures_and_what_it_found() {
    let mut dog = default_dog();
    feed(&mut dog, [(Heard::Upload { rate: 1.5, unit: "MB".into() }, now().mono)]);
    for minute in [2.0, 1.0, 0.0] {
        feed(
            &mut dog,
            [(Heard::FallingBehind { behind: 30, window: 60, longest_ms: 140, players: 3 }, ago(60.0 * minute))],
        );
    }
    feed(&mut dog, [(Heard::FallingBehind { behind: 30, window: 60, longest_ms: 140, players: 3 }, ago(7200.0))]);
    let server = Server { memory_mb: Some(2047.6), ..Server::running(up()) };
    dog.judge(&server, &now());
    assert_eq!(
        dog.summary(&server, &now()),
        "degraded · 3 players · playing Guardian · RCON 1 ms · status 41 s old · slow minutes in the last hour: 3 · \
         memory 2048 MB · upload 1.5 MB/s · slow in 3 of the last 5 minutes (longest frame 140 ms)"
    );
    let unknown = Picture { phase: None, map: None, latency_ms: None, status_age: None, ..up() };
    assert!(dog.summary(&Server::running(unknown), &now()).starts_with("degraded · 3 players · phase unknown · slow"));
}

#[test]
fn the_health_line_is_logged_every_report_minutes() {
    let mut dog = Watchdog::new(Settings::default(), &now());
    let server = Server::running(up());
    let mut lines = Vec::new();
    for minute in 1..=45 {
        lines.extend(logs(&dog.minute(&server, &at(NOW + 60.0 * f64::from(minute)))));
    }
    assert_eq!(lines.len(), 3, "at 15, 30 and 45 minutes: {lines:?}");
    assert!(lines.iter().all(|l| l.starts_with("healthy · 3 players")));
    let mut quiet = Watchdog::new(Settings { report_minutes: 0, ..Settings::default() }, &now());
    for minute in 1..=45 {
        assert!(logs(&quiet.minute(&server, &at(NOW + 60.0 * f64::from(minute)))).is_empty(), "0: never");
    }
}

#[test]
fn a_change_of_health_is_said_once_with_what_was_seen() {
    let mut dog = default_dog();
    let server = Server::running(connected(16));
    feed(&mut dog, [(Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }, now().mono)]);
    let effects = dog.minute(&server, &now());
    assert_eq!(events(&effects).len(), 1);
    assert!(events(&dog.minute(&server, &at(NOW + 60.0))).is_empty(), "still critical: not said again");
    // Five minutes on, the drop is the run's past: healthy again, said once
    let effects = dog.minute(&server, &at(NOW + 360.0));
    assert_eq!(
        events(&effects),
        [Event::Health { level: Health::Healthy, previous: Health::Critical, reasons: vec![] }]
    );
    assert!(logs(&effects).contains(&"critical → healthy".to_string()));
    assert_eq!(
        Event::Health { level: Health::Healthy, previous: Health::Healthy, reasons: vec![] }.name(),
        "watchdog.health"
    );
}
