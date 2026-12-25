//! status.json: read (whole, or nothing this time), its age, and, for a server with no console, standing in for the
//! console. From `servers/test_statusclient.py` and `servers/test_logs.py`.

use std::time::Duration;

use superintendent::jiff::{SignedDuration, Timestamp};
use superintendent::{Game, GamePhase};
use watchdog::status::{self, console_phase};
use surfaces::Unexpected;
use watchdog::*;

use crate::harness::*;

const MY_PID: u32 = 4242;

fn wall() -> Timestamp {
    now().wall
}

/// status.json as 0.10.9 writes it: `players` as (number, name, letter of their key).
fn written(state: &str, players: &[(u32, &str, char)], updated: Timestamp, pid: u32) -> String {
    let players: Vec<String> = players
        .iter()
        .map(|(n, name, letter)| {
            format!(r#"{{"number": {n}, "name": "{name}", "id": "{}", "admin": false}}"#, letter.to_string().repeat(64))
        })
        .collect();
    format!(
        r#"{{"name": "Quiet", "map": "Guardian", "mode": "Slayer", "state": "{state}", "players": [{}], "max_players": 16, "pid": {pid}, "updated": {}, "phase": "lobby", "health": {{"version": "0.10.9"}}}}"#,
        players.join(", "),
        updated.as_second()
    )
}

fn reading(state: &str, players: &[(u32, &str, char)]) -> Reading {
    reading_at(state, players, wall(), MY_PID)
}

fn reading_at(state: &str, players: &[(u32, &str, char)], updated: Timestamp, pid: u32) -> Reading {
    Reading::Read(Status::parse(written(state, players, updated, pid).as_bytes()).expect("a status.json"))
}

fn alive(pid: u32) -> bool {
    pid == MY_PID
}

fn named(seen: &[Seen]) -> Vec<(String, Option<u32>)> {
    seen.iter()
        .map(|s| match s {
            Seen::Connected { .. } => ("connected".into(), None),
            Seen::Phase(game) => (format!("phase {}", phase_word(&game.phase)), None),
            Seen::Join { number, .. } => ("join".into(), Some(*number)),
            Seen::Leave { number, .. } => ("leave".into(), Some(*number)),
            Seen::Disconnected => ("disconnected".into(), None),
        })
        .collect()
}

fn pair(what: &str, number: Option<u32>) -> (String, Option<u32>) {
    (what.to_string(), number)
}

#[test]
fn the_phase_reads_as_the_console_names_it() {
    for (state, phase, console) in [
        (Some("lobby"), Some("lobby"), GamePhase::NoGame),
        (Some("playing"), Some("in_game"), GamePhase::Playing),
        (Some("finished"), None, GamePhase::Finished),
        (None, Some("in_game"), GamePhase::Playing),
        (None, Some("post_game"), GamePhase::Finished),
        (None, Some("vote"), GamePhase::NoGame),
        (None, None, GamePhase::NoGame),
        // 0.10.9's own words (the beta.2 tests, 25 November 2026): its "post-game" is the console's finished
        (Some("countdown"), Some("countdown"), GamePhase::NoGame),
        (Some("loading"), None, GamePhase::NoGame),
        (Some("post-game"), Some("post_game"), GamePhase::Finished),
        // 0.10.12 on a playlist server (E8, 3 December 2026): the ballot before each game is "voting", a lobby
        (Some("voting"), Some("voting"), GamePhase::NoGame),
        (Some("intermission"), None, GamePhase::Other("intermission".into())), // one it doesn't know: as it is
        (Some(""), Some("in_game"), GamePhase::Playing),           // an empty state is none
    ] {
        assert_eq!(console_phase(state, phase), console, "{state:?} {phase:?}");
    }
}

#[test]
fn status_json_caught_mid_write_or_odd_is_nothing_this_time() {
    // test_logs.py: missing, half written, not UTF-8 or not the server's object reads as nothing, tried again next time.
    assert!(matches!(Status::parse(br#"{"updated": 17906"#), Err(status::Unreadable::NotJson(_))));
    assert_eq!(Status::parse(b"\xff\xfe not json"), Err(status::Unreadable::NotText));
    assert_eq!(Status::parse(b"[1, 2]"), Err(status::Unreadable::NotAnObject));
    assert!(Status::parse(b"").is_err());
    let read = Status::parse(br#"{"updated": 1790600227, "players": []}"#).expect("read");
    assert_eq!(read.updated, Some(Timestamp::from_second(1_790_600_227).expect("a time")));
    assert_eq!(read.players, vec![]);
    // A byte-order mark is no reason to skip it
    assert!(Status::parse("\u{feff}{\"updated\": 1}".as_bytes()).is_ok());
}

#[test]
fn a_status_file_is_read_from_disk_whole_or_not_at_all() {
    let folder = std::env::temp_dir().join(format!("huragok-watchdog-status-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("status.json");
    let _ = std::fs::remove_file(&path);
    assert_eq!(status::read(&path), Reading::Missing);
    std::fs::write(&path, r#"{"updated": 17906"#).expect("written");
    assert!(matches!(status::read(&path), Reading::Unreadable(_)));
    std::fs::write(&path, written("lobby", &[(1, "Alice", 'a')], wall(), 77)).expect("written");
    let Reading::Read(status) = status::read(&path) else { panic!("not read") };
    assert_eq!((status.pid, status.max_players, status.map.as_deref()), (Some(77), Some(16), Some("Guardian")));
    // Opened with every share flag: the server can replace it while it's open for reading
    let open = serverlog::open_shared(&path).expect("open");
    std::fs::write(folder.join("status.json.tmp"), "{}").expect("written");
    std::fs::rename(folder.join("status.json.tmp"), &path).expect("the server's replace isn't stopped");
    drop(open);
    std::fs::remove_dir_all(&folder).expect("cleaned up");
}

#[test]
fn what_a_status_json_says_is_read_field_by_field_and_odd_fields_are_left_out() {
    let raw = r#"{"updated": 1800000000.5, "address": "203.0.113.7:49176", "pid": 4312, "state": "playing",
        "phase": "in_game", "map": "Guardian", "mode": "Slayer", "max_players": 16, "health": {"version": "0.10.9"},
        "players": [{"number": 2, "name": "Bravo", "id": "BBBB", "admin": true}, {"name": "no number"},
                    {"number": "x"}, 7, {"number": 3, "id": null}]}"#;
    let status = Status::parse(raw.as_bytes()).expect("read");
    assert_eq!(status.updated, Some(Timestamp::from_millisecond(1_800_000_000_500).expect("a time")));
    assert_eq!(status.address.as_deref(), Some("203.0.113.7:49176"));
    assert_eq!((status.pid, status.version.as_deref()), (Some(4312), Some("0.10.9")));
    assert_eq!(
        status.players,
        vec![
            StatusPlayer { number: 2, name: "Bravo".into(), id: "bbbb".into(), admin: true },
            StatusPlayer { number: 0, name: "no number".into(), id: String::new(), admin: false },
            StatusPlayer { number: 3, name: String::new(), id: String::new(), admin: false },
        ]
    );
    assert_eq!(status.game(), Game::new(GamePhase::Playing, "Guardian", "Slayer"));
    let odd = Status::parse(br#"{"updated": "soon", "pid": -1, "players": "none", "health": "ok"}"#).expect("read");
    assert_eq!((odd.updated, odd.pid, odd.version, odd.players.len()), (None, None, None, 0));
}

#[test]
fn its_age_is_from_the_servers_own_time_and_fresh_is_150_seconds() {
    let status = |seconds_ago: i64| Status {
        updated: Some(wall() - SignedDuration::from_secs(seconds_ago)),
        ..Status::default()
    };
    assert_eq!(status(60).age(wall()), Some(Duration::from_secs(60)));
    assert!(status(60).is_fresh(wall()), "0.10.9 rewrites it about once a minute: still up");
    assert!(status(150).is_fresh(wall()) && !status(151).is_fresh(wall()));
    assert_eq!(status(-30).age(wall()), Some(Duration::ZERO), "a server clock ahead of ours");
    assert_eq!(Status::default().age(wall()), None);
}

#[test]
fn a_fresh_status_file_is_a_connection_and_its_changes_are_the_consoles_events() {
    let mut feed = StatusFeed::new();
    assert!(feed.read(Reading::Missing, &alive, wall()).is_empty(), "no status.json yet: not up");
    assert!(!feed.connected());
    let seen = feed.read(reading("lobby", &[(1, "Alice", 'a')]), &alive, wall());
    assert_eq!(
        seen,
        [Seen::Connected { version: Some("0.10.9".into()) }],
        "whoever was on already is read, not joined"
    );
    assert!(feed.connected() && feed.version() == Some("0.10.9") && feed.players() == Some(1));
    let seen = feed.read(reading("playing", &[(1, "Alice", 'a'), (2, "Bravo", 'b')]), &alive, wall());
    assert_eq!(named(&seen), [pair("phase playing", None), pair("join", Some(2))]);
    assert_eq!(seen[1], Seen::Join { number: 2, id: "b".repeat(64), name: "Bravo".into(), admin: false });
    let seen = feed.read(reading("finished", &[(2, "Bravo", 'b'), (3, "Charlie", 'c')]), &alive, wall());
    assert_eq!(named(&seen), [pair("phase finished", None), pair("leave", Some(1)), pair("join", Some(3))]);
    // Someone else has number 2 now
    let seen = feed.read(reading("lobby", &[(2, "Delta", 'd')]), &alive, wall());
    assert_eq!(
        named(&seen),
        [pair("phase no_game", None), pair("leave", Some(3)), pair("leave", Some(2)), pair("join", Some(2))]
    );
    assert_eq!(seen[2], Seen::Leave { number: 2, id: "b".repeat(64) });
}

#[test]
fn a_stale_file_or_a_dead_process_is_a_lost_connection() {
    let mut feed = StatusFeed::new();
    feed.read(reading("lobby", &[]), &alive, wall());
    assert!(feed.connected());
    let a_minute_old = reading_at("lobby", &[], wall() - SignedDuration::from_secs(60), MY_PID);
    assert!(feed.read(a_minute_old, &alive, wall()).is_empty(), "0.10.9 rewrites it about once a minute: still up");
    let five_minutes_old = reading_at("lobby", &[], wall() - SignedDuration::from_secs(300), MY_PID);
    assert_eq!(feed.read(five_minutes_old, &alive, wall()), [Seen::Disconnected], "stopped, or frozen");
    feed.read(reading("lobby", &[]), &alive, wall());
    assert!(feed.connected());
    // Fresh, but its process is gone (what a killed server leaves behind)
    assert_eq!(feed.read(reading_at("lobby", &[], wall(), 1 << 30), &alive, wall()), [Seen::Disconnected]);
    assert!(feed.players().is_none());
}

#[test]
fn a_file_caught_mid_write_changes_nothing_and_the_last_good_one_is_judged_again() {
    // In Python, a half-written read was taken for a lost console, and the next read for a new connection: a no-console
    // server flapped between disconnected and connected.
    let mut feed = StatusFeed::new();
    feed.read(reading("playing", &[(1, "Alice", 'a')]), &alive, wall());
    assert!(feed.read(Reading::Unreadable("caught mid-write".into()), &alive, wall()).is_empty());
    assert!(feed.connected());
    // The last good one ages like any other: no new write for 151 s is a lost connection all the same
    let later = wall() + SignedDuration::from_secs(151);
    assert_eq!(feed.read(Reading::Unreadable("still odd".into()), &alive, later), [Seen::Disconnected]);
    // Gone altogether is gone
    let mut feed = StatusFeed::new();
    feed.read(reading("playing", &[]), &alive, wall());
    assert_eq!(feed.read(Reading::Missing, &alive, wall()), [Seen::Disconnected]);
}

#[test]
fn its_feed_stops_and_says_the_connection_is_gone() {
    let mut feed = StatusFeed::new();
    feed.read(reading("lobby", &[]), &alive, wall());
    assert_eq!(feed.stop(), [Seen::Disconnected]);
    assert!(!feed.connected());
    assert!(feed.stop().is_empty(), "said once");
}

#[test]
fn a_server_with_no_console_is_watched_through_its_status_json_and_read_more_often() {
    assert_eq!(status::NO_CONSOLE, "it has no console: there's no [rcon] password in its dedicated.toml");
    assert_eq!(status::READ_EVERY, Duration::from_secs(5));
    assert_eq!(status::READ_EVERY_WITHOUT_CONSOLE, Duration::from_secs(2));
}

// ---- the cadence, for the keepalive's floor (X2) --------------------------------------------------------------------

#[test]
fn the_cadence_is_measured_from_the_servers_own_rewrites() {
    let mut cadence = Cadence::new();
    let mut at = wall();
    for _ in 0..7 {
        cadence.observe(at);
        cadence.observe(at); // read again before the next write: not a rewrite
        at += SignedDuration::from_secs(60);
    }
    assert_eq!(cadence.every(), None, "six rewrites: not enough to say");
    for _ in 0..30 {
        cadence.observe(at);
        at += SignedDuration::from_secs(60);
    }
    assert_eq!(cadence.every(), Some(Duration::from_secs(60)));
    // A freeze now and then doesn't stretch it
    cadence.observe(at + SignedDuration::from_secs(600));
    assert_eq!(cadence.every(), Some(Duration::from_secs(60)));
    // The gap across a new run isn't the program's
    let mut cadence = Cadence::new();
    let mut at = wall();
    for run in 0..10 {
        cadence.new_run();
        for _ in 0..2 {
            cadence.observe(at);
            at += SignedDuration::from_secs(20);
        }
        at += SignedDuration::from_secs(900 + run);
    }
    assert_eq!(cadence.every(), Some(Duration::from_secs(20)));
}

/// status.json as Project Reclaimer 0.10.12 wrote it with a player in a game (2 December 2026, the E1 check).
const STATUS_0_10_12: &str = r#"{
  "name": "E1 Verify", "address": "[::]:46188", "map": "Guardian", "mode": "Slayer", "state": "playing",
  "players": [{"number": 1, "name": "Recomp", "id": "aa7a36462dbac4afcb00ff0ab7575fb9a39886d9fda951902e994aeefe2f9d09",
               "handle": "f7883a5e30185a54", "address": "127.0.0.1:44330", "admin": false}],
  "max_players": 16, "pid": 67028, "updated": 1796277561, "reported": 0, "combat_bots": 0, "game": 0, "played": 1,
  "queue_mode": "play", "phase": "in_game", "phase_since": 1796277561,
  "health": {"version": "0.10.12", "uptime_seconds": 186, "phase": "in_game", "players": 1, "max_players": 16,
    "frame_rate": 0.0, "frame_ms_p50": 0.0, "frame_ms_p99": 0.0, "frame_ms_max": 0.0, "upload_bytes_per_second": 207.8,
    "download_bytes_per_second": 148.0, "memory_mb": 696, "ticks_per_second": 0.0, "game_tick_rate": 0,
    "frames_played_0_ticks_percent": 0.0, "frames_played_1_tick_percent": 0.0, "frames_played_2_plus_ticks_percent": 0.0,
    "tick_ms_p50": 0.0, "tick_ms_p99": 0.0, "tick_ms_max": 0.0, "frame_area_ms": {}, "seconds_behind_last_minute": 0,
    "falling_behind": false, "effective": {"channel_threads": "off", "network_model": "enhanced"}}
}"#;

#[test]
fn status_json_as_0_10_12_writes_it_is_all_known_and_its_game_is_read() {
    let status = Status::parse(STATUS_0_10_12.as_bytes()).expect("read");
    assert_eq!(status.unexpected, vec![], "every field, word and player's field is one it was verified with");
    assert_eq!(status.version.as_deref(), Some("0.10.12"));
    assert_eq!(status.game(), Game::new(GamePhase::Playing, "Guardian", "Slayer"));
    assert_eq!(status.players[0].id, "aa7a36462dbac4afcb00ff0ab7575fb9a39886d9fda951902e994aeefe2f9d09");
    for (state, phase) in [("lobby", "lobby"), ("countdown", "countdown"), ("loading", "loading"), ("post-game", "post_game")] {
        let text = STATUS_0_10_12.replace(r#""state": "playing""#, &format!(r#""state": "{state}""#)).replace(r#""phase": "in_game", "phase_since""#, &format!(r#""phase": "{phase}", "phase_since""#));
        assert_eq!(Status::parse(text.as_bytes()).expect("read").unexpected, vec![], "{state}/{phase}");
    }
    assert_eq!(watchdog::status::READER.newest().to_string(), "0.10.15");
}

/// status.json as Project Reclaimer 0.10.15 wrote it during a playlist's ballot, a player and twelve combat bots on, a
/// few games played (23 December 2026, a hidden test server; the names made up): `memory` once a game has been
/// played (0.10.12 writes it too), `bots`, and `health`'s 0.10.13 fields.
const STATUS_0_10_15: &str = r#"{
  "name": "LZ Night Test", "address": "127.0.0.1:46188", "map": "The Pit", "mode": "Slayer", "state": "voting",
  "players": [{"number": 1, "name": "Nate Hill", "id": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
               "handle": "bd1f3276db3c44c3", "address": "127.0.0.1:46189", "admin": false}],
  "max_players": 16, "pid": 92604, "updated": 1798031570, "reported": 0, "combat_bots": 12, "game": 3, "played": 6,
  "queue_mode": "play", "phase": "voting", "phase_since": 1798031568,
  "health": {"version": "0.10.15", "uptime_seconds": 1528, "phase": "voting", "players": 13, "max_players": 16,
    "frame_rate": 59.9, "frame_ms_p50": 16.66, "frame_ms_p99": 16.98, "frame_ms_max": 117.11, "upload_bytes_per_second": 21837.2,
    "download_bytes_per_second": 4207.1, "memory_mb": 1875, "ticks_per_second": 48.4, "game_tick_rate": 60,
    "frames_played_0_ticks_percent": 19.2, "frames_played_1_tick_percent": 80.8, "frames_played_2_plus_ticks_percent": 0.0,
    "tick_ms_p50": 1.53, "tick_ms_p99": 3.5, "tick_ms_max": 6.68, "frame_area_ms": {"send": 0.21, "ticks": 1.33},
    "frame_part_ms": {"objects": 0.61, "ticks": 1.33}, "frame_area_p50_ms": {"objects": 0.67}, "frame_area_p99_ms": {"objects": 1.56},
    "frame_area_share_percent": {"objects": 30.4, "ticks": 66.7}, "game_thread_cpu_percent": 12.9, "objects": 410,
    "objects_most": 410, "projectiles": 0, "projectiles_most": 0, "ai_actors": 0, "ai_actors_most": 0,
    "seconds_behind_last_minute": 9, "falling_behind": false,
    "effective": {"channel_threads": "off", "draw_frames": "off", "network_model": "enhanced", "tick_rate": "game's own (60 a second)"}},
  "memory": {"resident_mib": 1998, "this_game_mib": 92, "since_start_mib": 1120, "engine_heap_mib": 1295, "games": 6},
  "bots": 12
}"#;

#[test]
fn status_json_as_0_10_15_writes_it_is_all_known_and_its_game_is_read() {
    let status = Status::parse(STATUS_0_10_15.as_bytes()).expect("read");
    assert_eq!(status.unexpected, vec![], "every field, word and player's field is one it was verified with");
    assert_eq!(status.version.as_deref(), Some("0.10.15"));
    assert_eq!((status.map.as_deref(), status.players.len()), (Some("The Pit"), 1));
    assert!(watchdog::status::READER.covers(surfaces::Version::new(0, 10, 13)));
}

#[test]
fn what_status_json_holds_that_its_reader_doesnt_know_is_named_and_the_rest_still_read() {
    let newer = STATUS_0_10_12
        .replace(r#""reported": 0,"#, r#""reported": 0, "season": 4,"#)
        .replace(r#""state": "playing""#, r#""state": "overtime""#)
        .replace(r#""admin": false}"#, r#""admin": false, "region": "eu"}"#)
        .replace(r#""memory_mb": 696,"#, r#""memory_mb": 696, "gpu_ms": 1.0,"#);
    let status = Status::parse(newer.as_bytes()).expect("still read");
    assert_eq!(
        status.unexpected,
        vec![
            Unexpected::field("a player in status.json", "region"),
            Unexpected::field("status.json", "season"),
            Unexpected::field("status.json's health", "gpu_ms"),
            Unexpected::kind("state word in status.json", "overtime"),
        ]
    );
    assert_eq!((status.map.as_deref(), status.players.len(), status.version.as_deref()), (Some("Guardian"), 1, Some("0.10.12")));
    let odd = Status::parse(br#"{"updated": 1, "players": "none", "health": "ok"}"#).expect("read");
    assert_eq!(
        odd.unexpected,
        vec![Unexpected::shape("status.json's health isn't a JSON object"), Unexpected::shape("status.json's players isn't a list")]
    );
}
