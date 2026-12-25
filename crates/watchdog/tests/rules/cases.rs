//! dead, stuck, slow, very_slow and memory: what each is judged on. From `test_watchdog.py` and `test_huragok.py`.

use std::time::Duration;

use superintendent::GamePhase;
use watchdog::*;

use crate::harness::*;

fn roster_lost(lost: u32, of: u32, present: u32) -> Heard {
    Heard::RosterLost { lost, of, present, details: None }
}

fn behind(share_of_60: u32, longest_ms: u32) -> Heard {
    Heard::FallingBehind { behind: share_of_60, window: 60, longest_ms, players: 12 }
}

// ---- dead -----------------------------------------------------------------------------------------------------------

#[test]
fn only_a_drop_of_most_players_that_leaves_nobody_on_is_dead() {
    // test_huragok.py's mass drop: a few players aren't a collapse, and the live server's mid-game drop (most went,
    // three stayed) recovered by itself. What's left of the run is judged for DROP_MEMORY.
    let server = Server::running(connected(128));
    for (lost, of, present, dead, said) in [
        (3, 20, 17, false, vec!["the server dropped 3 of 20 players at once (17 now present)"]),
        (
            70,
            73,
            3,
            false,
            vec![
                "the server dropped 70 of 73 players at once (3 now present)",
                "players are still on, so it's left to recover by itself",
            ],
        ),
        (10, 40, 0, false, vec!["the server dropped 10 of 40 players at once (0 now present)"]), // under half
        (7, 7, 0, false, vec!["the server dropped 7 of 7 players at once (0 now present)"]),     // under 8
        (28, 28, 0, true, vec!["the server dropped 28 of 28 players at once (0 now present)"]),
        (112, 112, 0, true, vec!["the server dropped 112 of 112 players at once (0 now present)"]),
    ] {
        let mut dog = default_dog();
        let effects = dog.hear(roster_lost(lost, of, present), now().mono);
        assert_eq!(logs(&effects), said, "{lost} of {of}, {present} left");
        assert_eq!(effects.contains(&Effect::Judge), dead, "{lost} of {of}, {present} left: judged at once");
        assert_eq!(finds(&dog, &server, &now(), Case::Dead), dead, "{lost} of {of}, {present} left");
        if dead {
            assert_eq!(seen(&dog, &server, &now(), Case::Dead), format!("dropped {lost} of {of} players at once"));
            assert!(finds(&dog, &server, &at(NOW + 300.0), Case::Dead), "still dead five minutes on");
            assert!(!finds(&dog, &server, &at(NOW + 301.0), Case::Dead), "then it's the run's past");
        }
    }
}

#[test]
fn a_roster_loss_says_the_engines_own_snapshot_with_it() {
    let mut dog = default_dog();
    let effects =
        dog.hear(Heard::RosterLost { lost: 28, of: 28, present: 0, details: Some("{\"peers\":0}".into()) }, now().mono);
    assert_eq!(logs(&effects), ["the server dropped 28 of 28 players at once (0 now present): {\"peers\":0}"]);
}

#[test]
fn a_roster_loss_read_from_its_log_line_is_dead() {
    // test_watchdog.py: a roster loss in the log file reaches the watchdog (the line itself is serverlog's).
    let line = "04:12:09 Host roster lost 28 of 28 players in one update (0 now present): {}";
    let parsed = serverlog::parse_log_line(line, None).expect("read");
    let mut dog = default_dog();
    let effects = dog.hear_log(&parsed.event, now().mono);
    assert!(effects.contains(&Effect::Judge));
    assert!(finds(&dog, &Server::running(connected(16)), &now(), Case::Dead));
}

// ---- stuck (H4: judged only on what the console says now) -----------------------------------------------------------

#[test]
fn stuck_after_a_game_is_judged_only_on_a_fresh_console_picture() {
    let mut picture = Picture { phase: Some(GamePhase::Finished), phase_since: Some(ago(4.0 * 60.0)), ..connected(16) };
    on_server(&mut picture, 1..=16);
    let dog = default_dog();
    let server = |picture: &Picture| Server::running(picture.clone());
    assert_eq!(seen(&dog, &server(&picture), &now(), Case::Stuck), "stuck after a game for 4 minutes");
    assert!(!finds(&dog, &server(&picture), &at(NOW - 2.0 * 60.0), Case::Stuck), "2 minutes in: under stuck_minutes");
    let mut nobody = picture.clone();
    nobody.players.clear();
    assert!(!finds(&dog, &server(&nobody), &now(), Case::Stuck), "nobody waiting");
    // The console dropped while the scoreboard was up: that's the last thing it saw, not what's on now.
    let away = Picture { connected: false, ..picture.clone() };
    assert!(!finds(&dog, &server(&away), &now(), Case::Stuck));
    // Back, but nothing read since: the old scoreboard and players restarted it at once (audit 2026-11, 8.2).
    let unread = Picture { players_known: false, ..picture.clone() };
    assert!(!finds(&dog, &server(&unread), &now(), Case::Stuck));
    // Read: it is stuck
    assert_eq!(seen(&dog, &server(&picture), &now(), Case::Stuck), "stuck after a game for 4 minutes");
    // Playing, or the lobby, is never stuck
    let playing = Picture { phase: Some(GamePhase::Playing), ..picture.clone() };
    assert!(!finds(&dog, &server(&playing), &now(), Case::Stuck));
}

// ---- the frames and memory of a fresh run (decided 2 Nov 2026) --------------------------------------------

#[test]
fn a_fresh_runs_frames_and_memory_dont_count_till_it_settles() {
    // A fresh server loads its maps: until it has been up min_uptime_seconds, being slow or big isn't a case.
    let settings = Settings { memory_mb: 1000, memory: Action::Act, ..Settings::default() };
    let mut dog = dog(settings);
    for minute in (0..4).rev() {
        feed(&mut dog, [(behind(57, 400), ago(60.0 * f64::from(minute)))]);
    }
    let mut server =
        Server { uptime: Some(Duration::from_secs(60)), memory_mb: Some(500.0), ..Server::running(connected(16)) };
    // up a minute, of the 900 s it takes to settle: nothing measured, nothing judged
    dog.minute(&server, &now());
    assert_eq!(dog.findings(&server, &now()), vec![]);
    server.uptime = Some(Duration::from_secs(901));
    dog.minute(&server, &now()); // settled: 500 MB is what this run uses
    let found = cases(&dog.findings(&server, &now()));
    assert!(found.contains(&Case::VerySlow) && found.contains(&Case::Slow), "{found:?}");
    server.memory_mb = Some(1500.0); // grown past memory_mb from 500 settled
    dog.minute(&server, &at(NOW + 1.0));
    assert_eq!(
        seen(&dog, &server, &at(NOW + 1.0), Case::Memory),
        "using 1500 MB, over 1000 MB (it used 500 MB settled)"
    );
}

#[test]
fn memory_over_the_limit_from_the_start_is_said_not_restarted() {
    // A memory_mb below what a fresh server uses restarted it after every game, till the hourly budget faulted it:
    // memory counts only as growth past the limit from what the run used settled.
    let settings = Settings { memory_mb: 1000, memory: Action::Act, ..Settings::default() };
    let mut dog = dog(settings);
    let server = Server { memory_mb: Some(4096.0), ..Server::running(connected(16)) };
    let mut effects = Vec::new();
    for minute in 0..5 {
        effects.extend(dog.minute(&server, &at(NOW + 60.0 * f64::from(minute))));
    }
    assert!(restarts(&effects).is_empty() && !finds(&dog, &server, &now(), Case::Memory));
    let said = logs(&effects)
        .iter()
        .filter(|l| l.contains("uses 4096 MB once settled, over [watchdog] memory_mb (1000)"))
        .count();
    assert_eq!(said, 1, "said once a run: {:?}", logs(&effects));
    assert!(logs(&effects).iter().any(|l| l.ends_with("Set memory_mb above what a fresh server uses")));
}

#[test]
fn a_new_game_after_a_crash_settles_from_its_own_start_never_the_runs() {
    // The program starts a new game worker after its game crashed; the run's uptime goes on. The fresh worker's first
    // minute (still loading) was taken as the run's settled use, and the same settled use restarted it once back
    // (audit 2026-12-07, E3): the "limit below what a server uses restarted it after every game" the rule prevents.
    let settings = Settings { memory_mb: 1500, memory: Action::Act, ..Settings::default() };
    let mut dog = dog(settings);
    let mut server = Server {
        uptime: Some(Duration::from_secs(3 * 3600)), // up three hours: settled long ago
        memory_mb: Some(2000.0),                     // what this server uses settled: over the limit
        ..Server::running(connected(16))
    };
    let mut effects = dog.minute(&server, &at(NOW));
    assert!(logs(&effects).iter().any(|l| l.contains("uses 2000 MB once settled")), "{:?}", logs(&effects));
    // Its game crashes: the program starts a new game worker (`[server] "Alpha" on port …: … (pid …)`)
    let started = serverlog::ConsoleEvent::Started {
        server: "Alpha".into(),
        pid: 4242,
        address: None,
        port: Some(49300),
        game: Some("Slayer on Guardian".into()),
    };
    dog.hear_console(&started, t(NOW + 240.0));
    server.memory_mb = Some(600.0); // the next minute: the new worker still loading its map
    effects.extend(dog.minute(&server, &at(NOW + 300.0)));
    server.memory_mb = Some(2000.0); // as before the crash, from then on
    for minute in 6..=20 {
        effects.extend(dog.minute(&server, &at(NOW + 60.0 * f64::from(minute))));
    }
    assert!(restarts(&effects).is_empty(), "{:?}", logs(&effects));
    assert!(!finds(&dog, &server, &at(NOW + 1200.0), Case::Memory));
    // Settled 15 minutes after the new game's start, on what it uses then: over the limit, said again for this run
    let said = logs(&effects).iter().filter(|l| l.contains("uses 2000 MB once settled")).count();
    assert_eq!(said, 2, "{:?}", logs(&effects));
}

#[test]
fn memory_measured_each_minute_restarts_it_after_the_game_once_it_has_grown() {
    // test_watchdog.py's minute timer: turned on (memory = "act"), growth past memory_mb from what the settled run
    // used restarts it after the game.
    let settings = Settings { memory_mb: 1000, memory: Action::Act, ..Settings::default() };
    let mut dog = dog(settings);
    let mut effects = Vec::new();
    for (minute, memory) in [800.0, 900.0, 4096.0].into_iter().enumerate() {
        let server = Server { memory_mb: Some(memory), ..Server::running(connected(16)) };
        effects.extend(dog.minute(&server, &at(NOW + 60.0 * minute as f64)));
    }
    assert_eq!(dog.level(), Health::Degraded);
    let asked_for = restarts(&effects);
    assert_eq!(asked_for.len(), 1);
    assert_eq!(asked(&asked_for[0]), (superintendent::When::AfterGame, None, "the server is using too much memory"));
    assert!(!asked_for[0].manual && asked_for[0].by == "Watchdog");
}

#[test]
fn memory_only_warns_unless_turned_on() {
    let settings = Settings::default();
    assert_eq!((settings.memory, settings.memory_mb), (Action::Watch, 0));
}

#[test]
fn slow_and_very_slow_count_the_minutes_falling_behind() {
    // (shares of each minute, oldest first, the last one now) -> the frame cases
    let table: [(&[u32], &[Case]); 6] = [
        (&[57, 57, 57], &[Case::VerySlow, Case::Slow]), // 95% three minutes running
        (&[57, 57], &[]),                               // only two minutes
        (&[57, 20, 57, 57], &[Case::Slow]),             // a break in the run: slow, not very slow
        (&[15, 15, 15, 15], &[Case::Slow]),             // a quarter of each minute
        (&[14, 14, 14, 14], &[]),                       // just under a quarter
        (&[15, 0, 0, 15, 15], &[Case::Slow]),           // three of the last five
    ];
    for (shares, expected) in table {
        let mut dog = default_dog();
        let count = shares.len();
        for (i, share) in shares.iter().enumerate() {
            feed(&mut dog, [(behind(*share, 200), ago(60.0 * (count - 1 - i) as f64))]);
        }
        let found = cases(&dog.findings(&Server::running(connected(16)), &now()));
        let frames: Vec<Case> = found.into_iter().filter(|c| matches!(c, Case::Slow | Case::VerySlow)).collect();
        assert_eq!(frames, expected, "{shares:?}");
    }
    let mut dog = default_dog();
    for minute in [2.0, 1.0, 0.0] {
        feed(&mut dog, [(behind(57, 200 + minute as u32), ago(60.0 * minute))]);
    }
    let server = Server::running(connected(16));
    assert_eq!(seen(&dog, &server, &now(), Case::VerySlow), "falling behind for 3 minutes running");
    assert_eq!(seen(&dog, &server, &now(), Case::Slow), "slow in 3 of the last 5 minutes (longest frame 202 ms)");
    // Minutes long past aren't a run any more
    assert!(!finds(&dog, &server, &at(NOW + 121.0), Case::VerySlow));
    assert!(!finds(&dog, &server, &at(NOW + 6.0 * 60.0), Case::Slow));
}

/// A `health` reply as 0.10.12 gives one: `behind` seconds of the last minute under the pace.
fn health(behind: u32, longest_ms: f64) -> Heard {
    let data = serde_json::json!({"frame_rate": 40.0, "frame_ms_p99": 30.0, "frame_ms_max": longest_ms,
                                  "seconds_behind_last_minute": behind, "falling_behind": behind > 0, "players": 12});
    Heard::Frames(Frames::read(&data).expect("a frame rate"))
}

#[test]
fn the_consoles_health_stands_in_for_a_minute_no_log_line_said() {
    // P27: the log stays the first source; `health` (read every 30 s, each about the minute before it) counts a
    // minute behind only when no reading came in for 55 s, so the same minute is never counted twice
    let server = Server::running(connected(16));
    let mut dog = default_dog();
    for minute in [2.0, 1.0, 0.0] {
        feed(&mut dog, [(health(57, 120.0), ago(60.0 * minute + 30.0)), (health(57, 120.0), ago(60.0 * minute))]);
    }
    assert_eq!(seen(&dog, &server, &now(), Case::VerySlow), "falling behind for 3 minutes running");
    assert_eq!(seen(&dog, &server, &now(), Case::Slow), "slow in 3 of the last 5 minutes (longest frame 120 ms)");
    // A log line for a minute `health` stood in for takes its place: the log's numbers, one sample
    let mut dog = default_dog();
    feed(&mut dog, [(health(20, 90.0), ago(130.0)), (behind(20, 300), ago(120.0))]);
    feed(&mut dog, [(health(20, 90.0), ago(70.0)), (behind(20, 300), ago(60.0)), (health(20, 90.0), ago(40.0))]);
    feed(&mut dog, [(behind(20, 300), now().mono), (health(20, 90.0), now().mono)]);
    assert_eq!(seen(&dog, &server, &now(), Case::Slow), "slow in 3 of the last 5 minutes (longest frame 300 ms)");
    // Keeping up says nothing; nor does an empty lobby
    let mut dog = default_dog();
    feed(&mut dog, [(health(0, 18.0), ago(120.0)), (health(0, 18.0), ago(60.0)), (health(0, 18.0), now().mono)]);
    assert!(cases(&dog.findings(&server, &now())).is_empty());
    let idle = Frames::read(&serde_json::json!({"frame_rate": 0.0, "seconds_behind_last_minute": 0})).unwrap();
    feed(&mut dog, [(Heard::Frames(idle), now().mono)]);
    assert!(dog.frames(now().mono).is_some_and(Frames::idle));
    assert!(dog.frames(at(NOW + 91.0).mono).is_none(), "90 s fresh");
}

#[test]
fn the_health_line_says_the_frame_rate_the_console_gave() {
    let mut dog = default_dog();
    feed(&mut dog, [(health(0, 21.0), now().mono)]);
    let line = dog.summary(&Server::running(connected(16)), &now());
    assert!(line.contains("40 fps · p99 30.0 ms · longest 21.0 ms"), "{line}");
}

#[test]
fn a_fresh_run_forgets_what_the_old_one_did() {
    let mut dog = default_dog();
    feed(&mut dog, [(Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }, now().mono)]);
    feed(&mut dog, [(connection(1), ago(400.0)), (connection(2), ago(350.0)), (connection(3), ago(300.0))]);
    let server = Server::running(connected(16));
    assert_eq!(cases(&dog.findings(&server, &now())), [Case::Dead, Case::NoJoins]);
    dog.hear_console(
        &serverlog::ConsoleEvent::Started { server: "Alpha".into(), pid: 4312, address: None, port: Some(49176), game: None },
        now().mono,
    );
    assert_eq!(dog.findings(&server, &now()), vec![]);
    feed(&mut dog, [(Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }, now().mono)]);
    dog.hear_superintendent(&superintendent::Event::Restarted { reason: "x".into(), by: "y".into() });
    assert_eq!(dog.findings(&server, &now()), vec![]);
}

#[test]
fn the_cases_are_said_in_order_and_some_are_critical() {
    let found = |cases: &[Case]| -> Vec<(Case, String)> { cases.iter().map(|c| (*c, String::new())).collect() };
    assert_eq!(level_of(&found(&[])), Health::Healthy);
    assert_eq!(level_of(&found(&[Case::Slow, Case::Memory])), Health::Degraded);
    for critical in [Case::Dead, Case::NoJoins, Case::Stuck, Case::VerySlow] {
        assert_eq!(level_of(&found(&[Case::Slow, critical])), Health::Critical, "{critical}");
    }
    let reasons: Vec<(&str, &str)> = Case::ALL.iter().map(|c| (c.word(), c.reason())).collect();
    assert_eq!(
        reasons,
        [
            ("dead", "the server dropped its players"),
            ("no_joins", "nobody can join"),
            ("stuck", "the game is stuck"),
            ("slow", "the server is struggling"),
            ("very_slow", "the server is struggling"),
            ("memory", "the server is using too much memory"),
        ]
    );
}

#[test]
fn shares_are_shares_and_the_defaults_are_the_python_versions() {
    let settings = Settings::default();
    assert_eq!(
        (settings.mode, settings.report_minutes, settings.dead, settings.no_joins, settings.stuck),
        (Mode::Act, 15, Action::ActNow, Action::ActNow, Action::ActNow)
    );
    assert_eq!((settings.drop_players, settings.drop_share, settings.drop_left), (8, 0.5, 0));
    assert_eq!((settings.no_joins_connections, settings.no_joins_minutes, settings.stuck_minutes), (3, 5, 3));
    assert_eq!(
        (settings.slow, settings.slow_share, settings.slow_minutes, settings.slow_window_minutes),
        (Action::Watch, 0.25, 3, 5)
    );
    assert_eq!((settings.very_slow, settings.very_slow_share, settings.very_slow_minutes), (Action::Watch, 0.9, 3));
    assert_eq!(settings.min_uptime_seconds, 900);
    assert!(settings.problems().is_empty());
    let wrong = Settings { drop_share: 1.5, slow_share: -0.1, very_slow_share: f64::NAN, ..Settings::default() };
    assert_eq!(
        wrong.problems(),
        [
            "drop_share is a share of a minute or of the players: 0 to 1",
            "slow_share is a share of a minute or of the players: 0 to 1",
            "very_slow_share is a share of a minute or of the players: 0 to 1",
        ]
    );
    for action in [Action::Watch, Action::Act, Action::ActNow] {
        assert_eq!(Action::from_word(action.word()), Some(action));
    }
    assert_eq!(
        (Mode::from_word("watch"), Mode::from_word("act"), Mode::from_word("off")),
        (Some(Mode::Watch), Some(Mode::Act), None)
    );
    assert_eq!(Action::from_word("restart"), None);
}

#[test]
fn the_clock_being_set_changes_no_case() {
    // X11: every wait is on the monotonic clock. The Python version judged every case on time.time()
    // (watchdog.py:326-368, and a run's settling at :322): set back an hour, a death stayed fresh an hour longer and a
    // scoreboard was never stuck; set forward, a death and every try to get in were forgotten at once.
    let mut dog = default_dog();
    feed(&mut dog, [(Heard::RosterLost { lost: 28, of: 28, present: 0, details: None }, ago(10.0))]);
    feed(&mut dog, [(connection(1), ago(400.0)), (connection(2), ago(350.0)), (connection(3), ago(300.0))]);
    let mut picture = Picture { phase: Some(GamePhase::Finished), phase_since: Some(ago(240.0)), ..connected(16) };
    on_server(&mut picture, [1]);
    let server = Server { uptime: Some(Duration::from_secs(1000)), ..Server::running(picture) };
    let found = dog.findings(&server, &now());
    assert_eq!(cases(&found), [Case::Dead, Case::NoJoins, Case::Stuck]);
    for hours in [-1, 1, 24] {
        let set = superintendent::Now::new(
            now().mono,
            now().wall + superintendent::jiff::SignedDuration::from_hours(hours),
            superintendent::jiff::tz::TimeZone::UTC,
        );
        assert_eq!(dog.findings(&server, &set), found, "the clock set {hours} h");
    }
}
