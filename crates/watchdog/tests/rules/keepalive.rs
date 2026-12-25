//! The keepalive: status.json and the console both quiet for hang_seconds is hung, judged from each run's own start.
//! From `servers/test_backends.py`, `test_surfaces.py`, `test_huragok.py` and `core/test_settings.py`.

use std::time::Duration;

use superintendent::{Answer, Phase, When};
use watchdog::*;

use crate::harness::*;

const S: fn(u64) -> Duration = Duration::from_secs;

fn look(phase: Phase, quiet: Option<u64>, status_age: Option<u64>) -> Look {
    Look { phase, quiet: quiet.map(S), status_age: status_age.map(S), cadence: None }
}

#[test]
fn the_keepalive_sees_a_hang_before_the_first_status_file() {
    // A new server's first run, frozen before it wrote status.json: with no file, the console going quiet counted for
    // nothing, so it was never found hung. (The Python test's numbers, times three: 180 s is the least a hang can be
    // told apart from 0.10.9's once-a-minute file.)
    let limit = S(180);
    let up_for = S(360);
    assert!(is_hung(Some(S(300)), None, up_for, limit), "its console answered as it came up, then nothing");
    assert!(!is_hung(Some(S(15)), None, up_for, limit), "still answering");
    assert!(!is_hung(None, None, up_for, limit), "its console never answered (unusable): no signal, no restart");
    assert!(!is_hung(Some(S(1500)), None, up_for, limit), "only the run before's console: no signal either");
    assert!(is_hung(Some(S(300)), Some(S(300)), up_for, limit), "with the file, as before");
}

#[test]
fn each_run_is_judged_from_its_own_start() {
    // A file and a console last heard long ago are the run before's: a run up 100 s isn't hung yet; at 181 s it is.
    let limit = S(180);
    assert!(!is_hung(Some(S(3600)), Some(S(3600)), S(100), limit));
    assert!(is_hung(Some(S(3600)), Some(S(3600)), S(181), limit));
    // One that has written and answered this run: its own quiet counts
    assert!(!is_hung(Some(S(170)), Some(S(170)), S(3600), limit));
    assert!(is_hung(Some(S(181)), Some(S(400)), S(3600), limit));
}

#[test]
fn the_keepalive_gives_each_run_its_own_time_and_restarts_a_new_run_that_freezes() {
    // The live server froze for 76 minutes, was restarted, and froze again 2 s into the next start.
    let mut keepalive = Keepalive::new(KeepaliveSettings::default());
    let mut effects = Vec::new();
    // A run seen up an hour ago, answering till five minutes ago
    effects.extend(keepalive.check(&look(Phase::Running, Some(0), Some(30)), &at(NOW - 3600.0)));
    effects.extend(keepalive.check(&look(Phase::Running, Some(300), Some(300)), &now()));
    effects.extend(keepalive.check(&look(Phase::Running, Some(310), Some(310)), &at(NOW + 10.0))); // the same run: asked once
    assert_eq!(restarts(&effects).len(), 1);
    assert_eq!(restarts(&effects)[0].when, When::Now);
    assert_eq!(restarts(&effects)[0].countdown, Some(0));
    assert_eq!(restarts(&effects)[0].reason, "not responding");
    assert!(!restarts(&effects)[0].manual, "an automatic restart");
    assert!(restarts(&effects)[0].not_working, "hung: a broken file stops it rather than leaves it hung (decided 22 December 2026)");
    effects.extend(keepalive.check(&look(Phase::Stopping, Some(320), Some(320)), &at(NOW + 20.0)));
    // The next run is up; its file and console are still the old run's
    effects.extend(keepalive.check(&look(Phase::Running, Some(330), Some(330)), &at(NOW + 30.0)));
    assert!(!keepalive.hung());
    // And it froze as it came up: hung 180 s into the run, minutes after the first restart, not ten
    effects.extend(keepalive.check(&look(Phase::Running, Some(500), Some(500)), &at(NOW + 200.0)));
    effects.extend(keepalive.check(&look(Phase::Running, Some(520), Some(520)), &at(NOW + 220.0)));
    assert_eq!(restarts(&effects).len(), 2);
    let said = logs(&effects);
    assert_eq!(
        said.iter().filter(|l| l.starts_with("not responding: status.json last written")).count(),
        2,
        "{said:?}"
    );
    assert!(said.contains(&"not responding: status.json last written 300 s ago, RCON quiet".to_string()));
    assert!(said.contains(&"responding again".to_string()));
    assert_eq!(
        events(&effects),
        [Event::Hung { status_age: Some(S(300)) }, Event::Recovered, Event::Hung { status_age: Some(S(520)) },]
    );
}

#[test]
fn a_run_still_hung_is_asked_again_after_ten_minutes() {
    let mut keepalive = Keepalive::new(KeepaliveSettings::default());
    keepalive.check(&look(Phase::Running, Some(0), Some(0)), &now());
    let mut asked = 0;
    for seconds in (200..=1400).step_by(10) {
        let quiet = Some(seconds);
        asked += restarts(&keepalive.check(&look(Phase::Running, quiet, quiet), &at(NOW + seconds as f64))).len();
    }
    assert_eq!(asked, 3, "at 200 s, then 800 s and 1400 s: once each RETRY");
}

#[test]
fn the_keepalive_notices_a_server_answering_again() {
    let mut keepalive = Keepalive::new(KeepaliveSettings { act: false, ..KeepaliveSettings::default() });
    keepalive.check(&look(Phase::Running, Some(0), Some(0)), &now());
    let hung = keepalive.check(&look(Phase::Running, Some(200), Some(200)), &at(NOW + 200.0));
    assert!(keepalive.hung() && restarts(&hung).is_empty(), "act = false: only said");
    let effects = keepalive.check(&look(Phase::Running, Some(0), Some(5)), &at(NOW + 210.0));
    assert_eq!(logs(&effects), ["responding again"]);
    assert!(!keepalive.hung());
}

#[test]
fn the_keepalive_says_when_it_cant_restart_a_server() {
    let mut keepalive = Keepalive::new(KeepaliveSettings::default());
    keepalive.check(&look(Phase::External, Some(0), Some(0)), &now());
    let effects = keepalive.check(&look(Phase::External, Some(200), Some(200)), &at(NOW + 200.0));
    assert_eq!(restarts(&effects).len(), 1, "it asks; the Superintendent decides");
    let refused =
        keepalive.answered(&Answer::no("it wasn't started from here, so the Superintendent can't restart it"));
    assert_eq!(
        logs(&refused),
        ["can't restart it: it wasn't started from here, so the Superintendent can't restart it"]
    );
    assert!(keepalive.answered(&Answer::yes("restarting now")).is_empty());
}

#[test]
fn a_hung_server_with_no_status_json_says_so_rather_than_a_time() {
    let mut keepalive = Keepalive::new(KeepaliveSettings::default());
    keepalive.check(&look(Phase::Running, Some(0), None), &now());
    // Its console answered as it came up, then nothing
    let effects = keepalive.check(&look(Phase::Running, Some(190), None), &at(NOW + 200.0));
    assert_eq!(logs(&effects), ["not responding: no status.json read, RCON quiet"]);
}

#[test]
fn a_server_mid_flight_or_down_is_never_judged_and_its_next_run_starts_afresh() {
    for phase in
        [Phase::Idle, Phase::Launch, Phase::Booting, Phase::Countdown, Phase::Stopping, Phase::Backoff, Phase::Faulted]
    {
        let mut keepalive = Keepalive::new(KeepaliveSettings::default());
        keepalive.check(&look(phase, Some(0), Some(0)), &at(NOW - 3600.0));
        assert!(keepalive.check(&look(phase, Some(3600), Some(3600)), &now()).is_empty(), "{phase:?}");
        // Up now: its time starts now
        assert!(keepalive.check(&look(Phase::Running, Some(3600), Some(3600)), &at(NOW + 1.0)).is_empty(), "{phase:?}");
    }
}

#[test]
fn the_keepalive_reads_the_superintendents_quiet_and_restarts_a_hung_server() {
    // test_huragok.py: a running server whose console and status.json go quiet is restarted.
    let mut fleet = Fleet::up(Settings::default());
    let now = fleet.now();
    fleet.feed(superintendent::Input::Status { age: S(0) });
    let first = Look::of(&fleet.m, &now, Some(S(0)), None);
    assert_eq!(first.quiet, Some(S(0)), "its console is connected");
    fleet.keepalive.check(&first, &now);
    fleet.feed(superintendent::Input::Console(superintendent::Console::Disconnected));
    fleet.pass(200);
    let now = fleet.now();
    let later = Look::of(&fleet.m, &now, Some(S(200)), None);
    assert_eq!(later.quiet, Some(S(200)));
    let effects = fleet.keepalive.check(&later, &now);
    let asked_for = restarts(&effects);
    assert_eq!(asked_for.len(), 1);
    fleet.feed(superintendent::Input::Request {
        id: 77,
        request: superintendent::Request::Restart(asked_for[0].clone()),
    });
    fleet.pass(5);
    assert_eq!(fleet.starts, 2, "restarted");
    assert_eq!(fleet.m.phase(), Phase::Running);
}

// ---- X2: the limit's floor ------------------------------------------------------------------------------------------

#[test]
fn a_hang_limit_under_what_the_server_can_be_judged_by_is_raised_and_check_warns() {
    // hang_seconds could be 30, under 0.10.9's once-a-minute file: a quiet minute would have restarted servers.
    let settings = KeepaliveSettings { hang_seconds: 30, ..KeepaliveSettings::default() };
    assert_eq!(hang_floor(None), S(150), "two and a half of 0.10.9's minutes, as FRESH");
    assert_eq!(settings.hang(None), S(150));
    assert_eq!(
        settings.warnings(None),
        [
            "keepalive.hang_seconds = 30 is under what a server can be judged by: it writes status.json about every 60 s \
          (Project Reclaimer 0.10.9, measured 25 November 2026), so a quiet spell would look like a hang. 150 s is used \
          instead"
        ]
    );
    assert!(settings.problems().is_empty(), "a warning, never a refusal to start");
    // A server measured writing every 90 s gets more room; the default is above it otherwise
    assert_eq!(hang_floor(Some(S(90))), S(225));
    assert_eq!(KeepaliveSettings::default().hang(Some(S(90))), S(225));
    assert!(KeepaliveSettings::default().warnings(Some(S(90)))[0].contains("every 90 s (as measured on this server)"));
    assert!(KeepaliveSettings::default().warnings(None).is_empty());
    // One measured writing every few seconds never brings the floor under the wait everything else uses (X1)
    assert_eq!(hang_floor(Some(S(5))), S(150));
}

#[test]
fn the_floor_holds_in_the_keepalives_own_judging() {
    let mut keepalive = Keepalive::new(KeepaliveSettings { hang_seconds: 30, ..KeepaliveSettings::default() });
    keepalive.check(&look(Phase::Running, Some(0), Some(0)), &now());
    assert!(
        keepalive.check(&look(Phase::Running, Some(100), Some(100)), &at(NOW + 100.0)).is_empty(),
        "a quiet minute and more"
    );
    assert_eq!(restarts(&keepalive.check(&look(Phase::Running, Some(151), Some(151)), &at(NOW + 151.0))).len(), 1);
}

#[test]
fn check_seconds_must_be_at_least_one() {
    for (check, problem) in [(0, Some("keepalive.check_seconds must be at least 1, not 0")), (1, None), (10, None)] {
        let settings = KeepaliveSettings { check_seconds: check, ..KeepaliveSettings::default() };
        assert_eq!(settings.problems().first().map(String::as_str), problem);
    }
    let defaults = KeepaliveSettings::default();
    assert_eq!((defaults.hang_seconds, defaults.check_seconds, defaults.act), (180, 10, true));
}
