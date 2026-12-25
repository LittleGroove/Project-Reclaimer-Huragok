//! How the watchdog acts: only on new cases, as their settings say, never twice, never on a server that isn't running,
//! and a case held while the server was busy looked at again. From `test_watchdog.py` and `test_huragok.py`, some
//! with a real Superintendent's manager.

use superintendent::{Answer, Phase, When};
use watchdog::*;

use crate::harness::*;

fn dead() -> Heard {
    Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }
}

fn three_tried(dog: &mut Watchdog) {
    three_tried_by(dog, NOW);
}

/// Three players tried to get in, each over two minutes before `when`, and nobody did.
fn three_tried_by(dog: &mut Watchdog, when: f64) {
    feed(dog, [(connection(1), t(when - 400.0)), (connection(2), t(when - 300.0)), (connection(3), t(when - 200.0))]);
}

#[test]
fn a_dropped_roster_restarts_it_now_with_no_warning_as_nobody_is_left_to_warn() {
    // test_watchdog.py: from the server's log file to a restart.
    let mut dog = default_dog();
    let server = Server::running(connected(16));
    let heard = dog.hear(dead(), now().mono);
    assert!(heard.contains(&Effect::Judge));
    let effects = dog.judge(&server, &now());
    let asked_for = restarts(&effects);
    assert_eq!(asked_for.len(), 1);
    assert_eq!(asked(&asked_for[0]), (When::Now, Some(0), "the server dropped its players"));
    assert!(!asked_for[0].manual && asked_for[0].by == "Watchdog", "an automatic restart, by the watchdog");
    assert!(asked_for[0].not_working, "nobody can play on it: a broken file stops it rather than leaves it (decided 22 December 2026)");
    assert_eq!(dog.level(), Health::Critical);
    assert_eq!(
        events(&effects),
        [Event::Health {
            level: Health::Critical,
            previous: Health::Healthy,
            reasons: vec!["dropped 28 of 28 players at once".into()]
        }]
    );
    assert!(logs(&effects).contains(&"healthy → critical: dropped 28 of 28 players at once".to_string()));
}

#[test]
fn nobody_can_join_restarts_it_now_after_warning_players_in_the_superintendents_own_words() {
    // test_huragok.py: actnow is the Superintendent's emergency, in its own words.
    let mut dog = default_dog();
    three_tried(&mut dog);
    let effects = dog.minute(&Server::running(connected(16)), &now());
    let asked_for = restarts(&effects);
    assert_eq!(asked_for.iter().map(asked).collect::<Vec<_>>(), [(When::Now, Some(30), "nobody can join")]);
    assert!(asked_for[0].not_working);
    assert!(logs(&effects).contains(&"METROPOLITAN EMERGENCY! Restarting it now: nobody can join".to_string()));
}

#[test]
fn stuck_players_on_the_scoreboard_get_no_countdown() {
    let mut picture =
        Picture { phase: Some(superintendent::GamePhase::Finished), phase_since: Some(ago(240.0)), ..connected(16) };
    on_server(&mut picture, [1, 2]);
    let mut dog = default_dog();
    let effects = dog.minute(&Server::running(picture), &now());
    assert_eq!(restarts(&effects).iter().map(asked).collect::<Vec<_>>(), [(When::Now, Some(0), "the game is stuck")]);
    assert!(restarts(&effects)[0].not_working);
}

#[test]
fn only_a_server_nobody_can_play_on_is_restarted_as_not_working() {
    // Decided 22 December 2026: dead, joinless or stuck, a settings file `dedicated check` refuses stops
    // it; one slow, or growing, is still played on and stays protected from a broken file (P1)
    for case in Case::ALL {
        assert_eq!(case.not_working(), matches!(case, Case::Dead | Case::NoJoins | Case::Stuck), "{case}");
    }
    let settings = Settings { very_slow: Action::ActNow, ..Settings::default() };
    let mut dog = crate::harness::dog(settings);
    for minute in [2.0, 1.0, 0.0] {
        feed(&mut dog, [(Heard::FallingBehind { behind: 60, window: 60, longest_ms: 133, players: 12 }, ago(60.0 * minute))]);
    }
    let effects = dog.minute(&Server::running(connected(16)), &now());
    let asked_for = restarts(&effects);
    assert_eq!(asked_for.len(), 1, "{:?}", logs(&effects));
    assert!(!asked_for[0].not_working, "very slow: still played on");
}

#[test]
fn it_doesnt_restart_twice_and_only_actnow_replaces_a_plan() {
    let mut dog = default_dog();
    let mut server = Server::running(connected(16));
    // already stopping or restarting: held
    server.phase = Phase::Stopping;
    feed(&mut dog, [(dead(), now().mono)]);
    assert!(restarts(&dog.judge(&server, &now())).is_empty());
    // after the game is already planned: memory (act) changes nothing
    server.phase = Phase::Running;
    server.planned = Some(When::AfterGame);
    let settings = Settings { memory_mb: 1000, memory: Action::Act, ..Settings::default() };
    let mut dog = crate::harness::dog(settings);
    server.memory_mb = Some(800.0);
    dog.minute(&server, &now());
    server.memory_mb = Some(4096.0);
    assert!(restarts(&dog.minute(&server, &at(NOW + 60.0))).is_empty(), "after the game is already planned");
    // nobody can join is actnow: it replaces the plan
    three_tried_by(&mut dog, NOW + 120.0);
    let effects = dog.minute(&server, &at(NOW + 120.0));
    assert_eq!(restarts(&effects).iter().map(asked).collect::<Vec<_>>(), [(When::Now, Some(30), "nobody can join")]);
    // now is already under way (its countdown): dead, new, is held, never a second restart
    server.planned = None;
    server.phase = Phase::Countdown;
    feed(&mut dog, [(dead(), at(NOW + 130.0).mono)]);
    assert!(restarts(&dog.judge(&server, &at(NOW + 130.0))).is_empty());
}

#[test]
fn a_case_already_acted_on_isnt_acted_on_again_each_minute() {
    let mut dog = default_dog();
    let server = Server::running(connected(16));
    three_tried(&mut dog);
    assert_eq!(restarts(&dog.minute(&server, &now())).len(), 1);
    for minute in 1..4 {
        assert!(restarts(&dog.minute(&server, &at(NOW + 60.0 * f64::from(minute)))).is_empty(), "minute {minute}");
    }
}

#[test]
fn a_death_seen_during_a_countdown_that_was_called_off_still_restarts_it() {
    let mut dog = default_dog();
    let mut server = Server::running(connected(16));
    server.phase = Phase::Countdown; // a daily-restart countdown under way
    let heard = dog.hear(dead(), now().mono);
    assert!(heard.contains(&Effect::Judge));
    assert!(restarts(&dog.judge(&server, &now())).is_empty());
    assert!(dog.found().iter().any(|(c, _)| *c == Case::Dead));
    assert!(restarts(&dog.minute(&server, &at(NOW + 60.0))).is_empty(), "still counting down: still nothing");
    server.phase = Phase::Running; // the countdown is called off, and the server is still dead
    let effects = dog.minute(&server, &at(NOW + 120.0));
    assert_eq!(restarts(&effects).iter().map(|r| r.when).collect::<Vec<_>>(), [When::Now]);
    assert!(restarts(&dog.minute(&server, &at(NOW + 180.0))).is_empty(), "acted on once, not every minute");
}

#[test]
fn a_death_seen_during_a_countdown_that_ended_in_a_stop_doesnt_start_it_again() {
    // A person stopped it with a countdown, and it dropped everyone first: once the stop is done the case has gone
    // with the run it was about. A restart then would start it again, and hold up a Huragok closing or updating.
    let mut dog = default_dog();
    let mut server = Server::running(connected(16));
    server.phase = Phase::Countdown; // the stop's countdown
    dog.hear(dead(), now().mono);
    assert!(restarts(&dog.judge(&server, &now())).is_empty());
    server.phase = Phase::Idle; // the countdown ended in the stop
    let mut effects = dog.minute(&server, &at(NOW + 60.0));
    effects.extend(dog.minute(&server, &at(NOW + 120.0)));
    assert!(restarts(&effects).is_empty());
    assert!(logs(&effects).contains(&"not restarted: it isn't running any more".to_string()));
}

#[test]
fn the_cases_follow_their_own_settings() {
    // test_huragok.py: dead = "watch" restarts nothing (shown as critical, logged); memory = "act" restarts after
    // the game.
    let settings = Settings { dead: Action::Watch, memory: Action::Act, memory_mb: 1000, ..Settings::default() };
    let mut dog = crate::harness::dog(settings);
    let mut server = Server { memory_mb: Some(800.0), ..Server::running(connected(16)) };
    dog.hear(dead(), now().mono);
    let effects = dog.minute(&server, &now());
    assert_eq!(dog.level(), Health::Critical);
    assert!(restarts(&effects).is_empty());
    assert!(logs(&effects).contains(&"not restarted, as [watchdog] dead = \"watch\"".to_string()));
    server.memory_mb = Some(4096.0); // it used 800 settled, and grew past memory_mb
    let effects = dog.minute(&server, &at(NOW + 60.0));
    let asked_for = restarts(&effects);
    assert_eq!(
        asked_for.iter().map(asked).collect::<Vec<_>>(),
        [(When::AfterGame, None, "the server is using too much memory")]
    );
}

#[test]
fn a_full_server_slow_all_game_restarts_nothing_by_default() {
    // test_huragok.py: a full server is slow all game; by default that's critical, and only logged.
    let mut dog = default_dog();
    for minute in [2.0, 1.0, 0.0] {
        feed(
            &mut dog,
            [(Heard::FallingBehind { behind: 60, window: 60, longest_ms: 133, players: 127 }, ago(60.0 * minute))],
        );
    }
    let effects = dog.minute(&Server::running(connected(128)), &now());
    assert_eq!(dog.level(), Health::Critical);
    assert!(restarts(&effects).is_empty());
    assert!(
        logs(&effects).contains(&"not restarted, as [watchdog] very_slow = \"watch\", slow = \"watch\"".to_string())
    );
}

#[test]
fn in_watch_mode_it_only_says_what_it_would_have_done() {
    let mut dog = crate::harness::dog(Settings::watching());
    three_tried(&mut dog);
    let effects = dog.minute(&Server::running(connected(16)), &now());
    assert!(restarts(&effects).is_empty());
    assert!(logs(&effects).contains(&"would restart (now) — [watchdog] mode = \"watch\"".to_string()));
    let mut dog = crate::harness::dog(Settings { stuck: Action::Act, ..Settings::watching() });
    let mut picture =
        Picture { phase: Some(superintendent::GamePhase::Finished), phase_since: Some(ago(240.0)), ..connected(16) };
    on_server(&mut picture, [1]);
    let effects = dog.minute(&Server::running(picture), &now());
    assert!(logs(&effects).contains(&"would restart (after game) — [watchdog] mode = \"watch\"".to_string()));
}

#[test]
fn a_restart_the_superintendent_refuses_is_said() {
    let mut dog = default_dog();
    assert!(dog.answered(&Answer::yes("restarting now")).is_empty());
    let refused = dog.answered(&Answer::no("it wasn't started from here, so the Superintendent can't restart it"));
    assert_eq!(logs(&refused), ["can't restart: it wasn't started from here, so the Superintendent can't restart it"]);
}

#[test]
fn a_new_case_on_a_degraded_server_is_said_as_also() {
    let settings = Settings { memory_mb: 1000, ..Settings::default() };
    let mut dog = crate::harness::dog(settings);
    let mut server = Server { memory_mb: Some(800.0), ..Server::running(connected(16)) };
    dog.minute(&server, &now());
    server.memory_mb = Some(4096.0);
    let effects = dog.minute(&server, &at(NOW + 60.0));
    assert_eq!(dog.level(), Health::Degraded);
    assert_eq!(events(&effects).len(), 1, "the change is said once");
    for minute in [2.0, 1.0, 0.0] {
        feed(
            &mut dog,
            [(
                Heard::FallingBehind { behind: 20, window: 60, longest_ms: 90, players: 12 },
                at(NOW + 120.0 - 60.0 * minute).mono,
            )],
        );
    }
    let effects = dog.minute(&server, &at(NOW + 120.0));
    assert!(events(&effects).is_empty(), "still degraded");
    assert!(
        logs(&effects).contains(
            &"still degraded, and now also: slow in 3 of the last 5 minutes (longest frame 90 ms)".to_string()
        ),
        "{:?}",
        logs(&effects)
    );
}

// ---- with a real Superintendent -------------------------------------------------------------------------------------

#[test]
fn four_dead_servers_in_an_hour_are_four_restarts() {
    // Until 0.6.0 the fourth went over restarts_per_hour and FAULTED the server instead: a dead server left dead. Each
    // one is restarted now (decided 2 Nov 2026).
    let mut fleet = Fleet::up(Settings::default());
    for _ in 0..4 {
        fleet.pass(60);
        fleet.hear(dead());
        fleet.pass(5);
        assert_eq!(fleet.m.phase(), Phase::Running);
    }
    assert_eq!(fleet.starts, 5, "the first start and four restarts");
    assert!(!fleet.m.record().faulted && fleet.m.record().fault_reason.is_none());
    let restarted = fleet.supt_events.iter().filter(|e| matches!(e, superintendent::Event::Restarted { .. })).count();
    assert_eq!(restarted, 4);
    assert!(fleet.dog.found().is_empty(), "each new run is judged afresh");
}

#[test]
fn a_death_during_a_real_countdown_that_is_called_off_restarts_it_once() {
    let mut fleet = Fleet::up(Settings::default());
    fleet.players = 5;
    fleet.feed(superintendent::Input::Players(5));
    // A person's restart with a countdown: the server is busy
    fleet.feed(superintendent::Input::Request {
        id: 900,
        request: superintendent::Request::Restart(superintendent::Restart {
            countdown: Some(120),
            ..Default::default()
        }),
    });
    assert_eq!(fleet.m.phase(), Phase::Countdown);
    fleet.hear(dead());
    assert_eq!(fleet.starts, 1, "held while the countdown runs");
    fleet.feed(superintendent::Input::Request { id: 901, request: superintendent::Request::Cancel });
    assert_eq!(fleet.m.phase(), Phase::Running);
    fleet.pass(60);
    fleet.minute(connected(16));
    // With nobody left to warn, at once
    fleet.pass(5);
    assert_eq!(fleet.starts, 2);
    fleet.pass(60);
    fleet.minute(connected(16));
    assert_eq!(fleet.starts, 2, "once");
}
