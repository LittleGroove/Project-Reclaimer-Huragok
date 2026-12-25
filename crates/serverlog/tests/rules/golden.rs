//! Real lines, per Project Reclaimer version: from the Python version's tests (copied from real servers), a live
//! server's logs and the probe servers. Addresses, player IDs, keys, names and paths are made up; the words are the
//! program's.

use std::path::Path;

use serverlog::*;

use crate::harness::*;

#[test]
fn golden_server_log_lines_of_each_version() {
    let stats_key = "c3RhdHMta2V5LW1hZGUtdXAtZm9yLXRoZS10ZXN0cw==";
    let cases: Vec<(&str, String, Option<LogEvent>)> = vec![
        // 0.9.18: console commands echoed with no `by`; the lockout said in the log
        (
            "0.9.18",
            s("00:33:23 RCON: 127.0.0.1:64289 signed in (WebSocket, from the server's machine)."),
            Some(LogEvent::RconSignin {
                address: s("127.0.0.1:64289"),
                how: s("WebSocket, from the server's machine"),
                host_slot: true,
            }),
        ),
        (
            "0.9.18",
            s("20:01:58 RCON 127.0.0.1:60106: say hi"),
            Some(LogEvent::RconCommand { address: s("127.0.0.1:60106"), by: None, command: s("say hi") }),
        ),
        (
            "0.9.18",
            s("10:00:05 RCON: 127.0.0.1:60204 gave a wrong password 5 times; refusing 127.0.0.1 for 10 minutes."),
            Some(LogEvent::RconWrongPassword {
                address: s("127.0.0.1:60204"),
                lockout: Some(Lockout { times: 5, refused: s("127.0.0.1"), minutes: 10 }),
            }),
        ),
        // 0.9.19, ODST
        (
            "0.9.19",
            s("12:00:01 ODST: player Bravo joined the game in progress and spawns now."),
            Some(LogEvent::Joined { name: s("Bravo") }),
        ),
        // 0.9.21, a live server's log of 20 October 2026
        (
            "0.9.21",
            s("23:10:51 Server falling behind: under 54 frames a second for 40 of the last 59 seconds (48 on average, longest \
               frame 79 ms) with 108 players. Each player gets one update a frame, so they see lag: give this server more \
               processor time or fewer players."),
            Some(LogEvent::FallingBehind { fps: 54, behind: 40, window: 59, average: Some(48.0), longest_ms: 79, players: 108 }),
        ),
        (
            "0.9.21",
            s("23:00:50 Network upload over the last 5 minutes: 1.3 MB/s to 26 players (50 KB/s each): the game 1.0 MB/s, \
               scoreboard 93 KB/s, voice 63 KB/s, votes, modes and Forge 86 KB/s, appearances 14 KB/s, other messages 16 \
               KB/s; 1.3 MB/s on the wire."),
            Some(LogEvent::Upload { minutes: 5, rate: 1.3, unit: s("MB"), players: 26 }),
        ),
        (
            "0.9.21",
            s("23:29:39 Stats reporting skipped: Map stem must be lowercase letters, digits, _ or -"),
            Some(LogEvent::StatsProblem { text: s("Stats reporting skipped: Map stem must be lowercase letters, digits, _ or -") }),
        ),
        (
            "0.9.21",
            s("23:02:59 RCON 127.0.0.1:58770 as Alice: passvote"),
            Some(LogEvent::RconCommand { address: s("127.0.0.1:58770"), by: some("Alice"), command: s("passvote") }),
        ),
        (
            "0.9.21",
            format!("23:03:14 Refused Delta from 203.0.113.41 (player ID {}): You were kicked from this server. You can rejoin in 10 minutes.", id_of('2')),
            None,
        ),
        ("0.9.21", s("23:02:48 Charlie called a vote to kick Delta."), None),
        ("0.9.21", s("23:00:46 Community roster: Delta left the server"), None),
        // 0.10.0: tagged lines, nameless joins
        ("0.10.0", s("[online] taking joins"), Some(LogEvent::Online { address: None })),
        (
            "0.10.0",
            format!("[server] player #1 joined: {KEY} from 203.0.113.9:51234"),
            Some(LogEvent::Admitted { number: 1, id: s(KEY), address: s("203.0.113.9:51234") }),
        ),
        (
            "0.10.0",
            s("[rcon] 127.0.0.1:59795: immune list"),
            Some(LogEvent::RconCommand { address: s("127.0.0.1:59795"), by: None, command: s("immune list") }),
        ),
        ("0.10.0", s("[host] Project Reclaimer 0.10.0 (rcl-engine)"), None),
        // 0.10.8, a live server's log of 21 November 2026
        (
            "0.10.8",
            s("[server] playlist lobby voting opened: Hallucinati X SPR (Slayer on BloodWorks, Slayer on Districterminal, Slayer on Sandtrap), 20 s"),
            Some(LogEvent::BallotOpened {
                playlist: s("Hallucinati X SPR"),
                choices: some("Slayer on BloodWorks, Slayer on Districterminal, Slayer on Sandtrap"),
                seconds: Some(20),
            }),
        ),
        (
            "0.10.8",
            s("[rcon] 127.0.0.1:56824 as Bravo: endgame"),
            Some(LogEvent::RconCommand { address: s("127.0.0.1:56824"), by: some("Bravo"), command: s("endgame") }),
        ),
        ("0.10.8", format!("[cmd] Bravo ({KEY}): /endgame"), None),
        ("0.10.8", s("[stats] game not reported: fewer than two identified players"), None),
        ("0.10.8", s("[server] vote 1 to end the game: passed"), None),
        // 0.10.9: visits, and a game change that failed
        (
            "0.10.9",
            format!("[server] a visit (mods or a bot) from 198.51.100.20:50329: {}", id_of('a')),
            Some(LogEvent::Visit { what: s("mods or a bot"), address: s("198.51.100.20:50329") }),
        ),
        (
            "0.10.9",
            s("[server] a game change failed: Slayer on Sandtrap could not be loaded (Halo 3's error 11: TheFailBoat): the server starts again"),
            Some(LogEvent::GameSkip(GameSkip {
                what: SkipKind::LoadFailed,
                game: s("Slayer on Sandtrap"),
                server: None,
                reason: some("Halo 3's error 11: TheFailBoat"),
                times: None,
                of: None,
                wait: None,
                skip: None,
            })),
        ),
        // 0.10.10, the engine-freeze report of 26 November 2026
        (
            "0.10.10",
            format!("[stats] reporting to http://127.0.0.1:45736 as {stats_key}"),
            Some(LogEvent::StatsReporting { url: s("http://127.0.0.1:45736"), key: s(stats_key) }),
        ),
        (
            "0.10.10",
            s("[server] player #11 () left: closed by the peer (0)"),
            Some(LogEvent::Left { number: 11, name: s(""), reason: some("closed by the peer (0)"), id: None }),
        ),
        ("0.10.10", s("[online] 0x00000000000000a1 disconnected: closed by the peer (0)"), None),
        ("0.10.10", s("[engine] HUD notice: Bravo joined the server"), None),
    ];
    for (version, line, expected) in cases {
        assert_eq!(log_on(version, &line), expected, "{version}: {line}");
        // Read the same with the version unknown, apart from the lines a known 0.10 narrows away (none here)
        assert_eq!(log(&line), log_on(version, &line), "{version}: {line}");
    }
}

#[test]
fn golden_console_lines_of_each_version() {
    let cases = [
        // 0.9.21, a live server's console log of 20 October 2026
        (
            "00:56:16 [99 BigMaps CTF Midtown More Vehicles] started (process 134420); players join at 203.0.113.7:50208.",
            Some(ConsoleEvent::Started {
                server: s("99 BigMaps CTF Midtown More Vehicles"),
                pid: 134420,
                address: some("203.0.113.7:50208"),
                port: None,
                game: None,
            }),
        ),
        ("00:58:22 Configuration reloaded.", Some(ConsoleEvent::Reloaded)),
        (
            "Automatic updates enabled: checking now and hourly; updates restart all servers.",
            Some(ConsoleEvent::SelfUpdate { text: s("Automatic updates enabled: checking now and hourly; updates restart all servers") }),
        ),
        // 0.10.8, a live server's console log of 21 November 2026
        (
            r#"[server] "LZ Night Test" on port 49180: Slayer on Valhalla (pid 15276)"#,
            Some(ConsoleEvent::Started {
                server: s("LZ Night Test"),
                pid: 15276,
                address: None,
                port: Some(49180),
                game: some("Slayer on Valhalla"),
            }),
        ),
        ("[workshop] 2222222222: installed", Some(ConsoleEvent::Workshop { item: 2222222222, text: s("installed") })),
        ("[reload] Configuration reloaded.", Some(ConsoleEvent::Reloaded)),
        (r#"[server] "LZ Night Test": UDP 49180, 5 game(s), up to 16 players"#, None),
        ("[LZ Night Test] [server] playlist selected: Slayer on BloodWorks", None),
        ("──── 2026-11-22 00:13:35 UTC · started by the Superintendent · C:/x/project-reclaimer.exe dedicated run ────", None),
    ];
    for (line, expected) in cases {
        assert_eq!(console(line), expected, "{line}");
    }
}

fn names_in(path: &Path, version: &str) -> Vec<&'static str> {
    let mut reader = LogReader::new(Tail::from_start(path, vec![]));
    reader.set_version(Version::parse(version));
    reader.poll().iter().map(|parsed| parsed.event.name()).collect()
}

fn golden(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(name)
}

#[test]
fn a_0_10_10_servers_log_says_only_what_it_should() {
    // A stretch of the engine-freeze report's log: a start, a look at the mods, a player getting in, a game, chat and
    // a command that read like the server's own lines, and the player leaving.
    let path = golden("reclaimer-0.10.10.log");
    assert_eq!(
        names_in(&path, "0.10.10"),
        [
            "log.mod_problem",
            "log.stats_reporting",
            "log.online",
            "log.rcon_signin",
            "log.connected",
            "log.visit",
            "log.connected",
            "log.admitted",
            "log.ballot_opened",
            "log.identified",
            "log.ballot_picked",
            "log.countdown",
            "log.rcon_command",
            "log.upload",
            "log.left",
            "log.early_end",
        ]
    );
    let mut reader = LogReader::new(Tail::from_start(&path, vec![]));
    let left = reader.poll().into_iter().find(|parsed| matches!(parsed.event, LogEvent::Left { .. })).expect("a leave");
    assert_eq!(left.event, LogEvent::Left { number: 1, name: s("Bravo"), reason: some("closed by the peer (0)"), id: some(KEY) });
}

#[test]
fn a_0_9_21_servers_log_says_only_what_it_should() {
    // A stretch of a live server's 0.9.21 log: refused connections, a player getting in, warnings typed by an admin,
    // a vote, a kick's refusal, the server falling behind, team changes and the end of a game.
    assert_eq!(
        names_in(&golden("reclaimer-0.9.21.log"), "0.9.21"),
        [
            "log.upload",
            "log.connected",
            "log.joined",
            "log.rcon_command",
            "log.rcon_command",
            "log.falling_behind",
            "log.team_change",
            "log.team_change",
            "log.match_report",
            "log.stats_problem",
            "log.mod_problem",
        ]
    );
}

#[test]
fn the_probe_servers_whole_log_says_only_what_it_should() {
    // A 0.10.0 probe server's whole log, on a computer that keeps one: HURAGOK_PROBE_LOG names it, or the workspace's
    // private/probe-log.txt does (local, never published), from the workspace; elsewhere there's nothing to read
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let named = std::env::var_os("HURAGOK_PROBE_LOG").map(std::path::PathBuf::from).or_else(|| {
        let said = std::fs::read_to_string(workspace.join("private").join("probe-log.txt")).ok()?;
        Some(workspace.join(said.trim()))
    });
    let Some(path) = named.filter(|path| path.exists()) else { return };
    let names = names_in(&path, "0.10.0");
    // log.map_opened: the server opening a map's file ("[maps] reach_shared opens <path>"), read for which mods a
    // server uses (D48); here the game's own shared and campaign maps
    let expected = ["log.mod_problem", "log.rcon_signin", "log.online", "log.map_opened"];
    assert!(names.iter().all(|name| expected.contains(name)), "{names:?}");
    assert!(names.contains(&"log.online"));
}
