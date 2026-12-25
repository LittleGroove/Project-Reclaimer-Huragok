//! The words, the settings' checks, and the small helpers, as tables.

use superintendent::jiff::Timestamp;
use superintendent::jiff::tz::TimeZone;
use superintendent::*;

use crate::harness::*;

#[test]
fn known_cause_reads_the_programs_own_line() {
    let lines = |lines: &[&str]| lines.iter().map(|line| line.to_string()).collect::<Vec<_>>();
    let cause = known_cause(&lines(&["Starting…", "Error: D:\\x\\bans.json is not a valid ban list: expected value at line 1."]));
    assert_eq!(
        cause.as_deref(),
        Some(
            "the server program can't read its ban list (D:\\x\\bans.json: expected value at line 1). Nothing was \
             changed in it: fix that entry, or move the file aside (the program starts a new, empty one), then start \
             the server again"
        )
    );
    assert_eq!(known_cause(&lines(&["Error: Dedicated supervisor stopped (exit code: 1)"])), None);
    let marker = "──── 2026-10-26 12:00:00 UTC · started by the Superintendent · x ────";
    assert_eq!(since_start(lines(&["old", marker, "new"])), ["new"]);
    assert_eq!(since_start(lines(&["no marker"])), ["no marker"]);
}

#[test]
fn a_countdown_says_its_length_and_its_reason_the_way_players_read_it() {
    let cases: [(u64, &str, bool, &str); 8] = [
        (90, "lag", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 1 minute 30 seconds: lag."),
        (300, "lag", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: lag."),
        (61, "", false, "[o_O] PLEASE REMAIN CALM! Server shutting down in 1 minute 1 second."),
        (605, "lag", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 10 minutes: lag."), // a long one, to the minute
        (300, "daily restart", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: daily restart."),
        (30, "daily restart", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 30 seconds."),
        (60, "", false, "[o_O] PLEASE REMAIN CALM! Server shutting down in 1 minute."),
        (60, "lag", true, "[o_O] PLEASE REMAIN CALM! Server restarting in 1 minute."), // the reason only beyond a minute
    ];
    for (seconds, label, coming_back, said) in cases {
        assert_eq!(warning_text(seconds, label, coming_back), said);
    }
}

#[test]
fn lengths_of_time_are_said_the_way_the_host_reads_them() {
    let cases = [(0, "0s"), (45, "45s"), (60, "1m 00s"), (300, "5m 00s"), (3600, "1h 0m"), (7380, "2h 3m"), (90000, "1d 1h")];
    for (seconds, said) in cases {
        assert_eq!(format_duration(std::time::Duration::from_secs(seconds)), said);
    }
}

#[test]
fn exit_codes_and_signals_are_said_in_words() {
    let cases = [
        (Exit::Code(1), "exit code 1"),
        (Exit::Code(0xC000_0005), "exit code 0xc0000005"),
        (Exit::Signal(9), "ended by signal 9 (SIGKILL)"),
        (Exit::Signal(11), "ended by signal 11 (SIGSEGV)"),
        (Exit::Signal(31), "ended by signal 31"),
    ];
    for (exit, said) in cases {
        assert_eq!(exit.to_string(), said);
    }
}

#[test]
fn daily_times_are_read_on_the_24_hour_clock() {
    assert_eq!(DailyTime::parse(""), Ok(None));
    assert_eq!(DailyTime::parse(" 4:00 ").unwrap().unwrap().to_string(), "04:00");
    assert_eq!(DailyTime::parse("23:59").unwrap(), Some(DailyTime { hour: 23, minute: 59 }));
    for bad in ["24:00", "12:60", "4", "4:0", "04:00:00", "noon", "-1:00", "+4:00"] {
        let error = DailyTime::parse(bad).unwrap_err();
        assert!(error.ends_with("isn't a time of day; use the 24-hour clock, like \"04:00\""), "{bad}: {error}");
    }
}

#[test]
fn the_next_daily_restart_is_today_until_its_time_then_tomorrow() {
    let utc = |text: &str| -> Timestamp { text.parse().unwrap() };
    let at = |wall: &str| Now::new(Mono::default(), utc(wall), TimeZone::UTC);
    let four = DailyTime::parse("04:00").unwrap().unwrap();
    let half_eleven = DailyTime::parse("23:30").unwrap().unwrap();
    assert_eq!(four.next(&at("2026-10-16T12:00:00Z")), Some(utc("2026-10-17T04:00:00Z")));
    assert_eq!(half_eleven.next(&at("2026-10-16T12:00:00Z")), Some(utc("2026-10-16T23:30:00Z")));
    assert_eq!(four.next(&at("2026-10-16T04:00:00Z")), Some(utc("2026-10-17T04:00:00Z")), "at its time: the next");
}

#[test]
fn cool_downs_are_whole_minutes() {
    assert_eq!(Restarts::default().faulted_retry_minutes, [30, 60]);
    assert!(Config::default().problems().is_empty());
    for bad in [vec![0], vec![5, 0]] {
        let config = Config { restarts: Restarts { faulted_retry_minutes: bad, ..Restarts::default() }, ..Config::default() };
        let problems = config.problems();
        assert!(problems.iter().any(|p| p.contains("faulted_retry_minutes must be a list of minutes")), "{problems:?}");
    }
    let off = Config { restarts: Restarts { faulted_retry_minutes: vec![], ..Restarts::default() }, ..Config::default() };
    assert!(off.problems().is_empty(), "[] waits for a person");
}

#[test]
fn the_record_starts_empty_and_the_defaults_are_the_python_versions() {
    assert_eq!(Record::default(), Record {
        wanted: false,
        faulted: false,
        fault_reason: None,
        retry_at: None,
        retries: 0,
        fail_count: 0,
        daily_fired: None,
        last_start: None,
    });
    let restarts = Restarts::default();
    assert_eq!(restarts.warn_seconds, [300, 180, 60, 30]);
    assert_eq!(restarts.backoff_seconds, [5, 10, 30, 60, 300]);
    assert_eq!(
        (restarts.after_game_seconds, restarts.good_run_seconds, restarts.max_failures, restarts.ready_seconds, restarts.empty_seconds),
        (15, 600, 5, 300, 10)
    );
    let config = Config::default();
    assert!(config.autostart && config.stop_timeout_seconds == 30 && config.name == "Superintendent");
}

#[test]
fn every_phase_has_a_face_in_the_lore() {
    let phases = [
        Phase::Idle,
        Phase::Launch,
        Phase::Preparing,
        Phase::Booting,
        Phase::Running,
        Phase::Countdown,
        Phase::Stopping,
        Phase::Backoff,
        Phase::Faulted,
        Phase::External,
    ];
    for phase in phases {
        let lore: lore::Phase = phase.into();
        assert_eq!(format!("{lore:?}").to_lowercase(), phase.word(), "{phase:?}");
    }
    let w = World::up(3);
    let row = lore::ServerRow {
        name: "LZ Test Server".into(),
        phase: w.phase().into(),
        status: w.status_line(),
        players: 3,
        config_error: false,
    };
    assert_eq!(lore::mood(&[row], true).line(), "[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 1 of 1 server up, 3 players on");
}
