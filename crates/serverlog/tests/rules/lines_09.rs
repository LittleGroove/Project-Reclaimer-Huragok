//! 0.9's lines, as v0.9.18-0.9.21 write them (copied from real servers in the Python version's tests).

use serverlog::*;

use crate::harness::*;

#[test]
fn a_falling_behind_line_gives_its_numbers_and_its_clock() {
    let parsed = logged(
        "21:04:10 Server falling behind: under 54 frames a second for 41 of the last 60 seconds (48.2 on average, \
         longest frame 212 ms) with 63 players.",
    );
    assert_eq!(parsed.clock, clock(21, 4, 10));
    assert_eq!(
        parsed.event,
        LogEvent::FallingBehind { fps: 54, behind: 41, window: 60, average: Some(48.2), longest_ms: 212, players: 63 }
    );
    assert_eq!(parsed.event.name(), "log.falling_behind");
}

#[test]
fn a_name_of_digits_stays_a_name() {
    // Not the number 7: votes and joins match it by name
    assert_eq!(log("Community roster: 007 joined the server"), Some(LogEvent::Joined { name: s("007") }));
    assert_eq!(
        log("1337 could not call a vote: 007 can't be vote-kicked on this server."),
        Some(LogEvent::VoteRefused { caller: s("1337"), reason: s("007 can't be vote-kicked on this server.") })
    );
    // Numbers are still numbers
    let Some(LogEvent::FallingBehind { fps, players, .. }) = log(
        "Server falling behind: under 54 frames a second for 41 of the last 60 seconds (48.2 on average, longest \
         frame 212 ms) with 63 players.",
    ) else {
        panic!("not read")
    };
    assert_eq!((fps, players), (54, 63));
    // Names that look like decimals stay as written: a playlist "1.10" isn't 1.1, a player "0.5" isn't a number
    assert_eq!(
        log("Playlist lobby voting opened: 1.10"),
        Some(LogEvent::BallotOpened { playlist: s("1.10"), choices: None, seconds: None })
    );
    assert_eq!(log("Playlist selected: 0"), Some(LogEvent::BallotPicked { picked: s("0"), kind: None }));
    assert_eq!(log("Community roster: 0.5 joined the server"), Some(LogEvent::Joined { name: s("0.5") }));
}

#[test]
fn an_upload_line_gives_its_rate_unit_and_players() {
    assert_eq!(
        log("Network upload over the last 5 minutes: 5.2 MB/s to 64 players (81 KB/s each): x"),
        Some(LogEvent::Upload { minutes: 5, rate: 5.2, unit: s("MB"), players: 64 })
    );
}

#[test]
fn a_roster_loss_keeps_the_engines_own_snapshot() {
    // From the main server, at the end of a game
    let details = r#"{"launch_state":11,"lifecycle":1,"peers":"00000000000000000000000000000001","players":"00000000000000000000000000000000","results":{"finalized":true,"finished":true,"players":37},"session_mode":1,"session_state":6,"start_error":13,"start_status":7}"#;
    assert_eq!(
        log(&format!("04:12:09 Host roster lost 28 of 28 players in one update (0 now present): {details}")),
        Some(LogEvent::RosterLost { lost: 28, of: 28, present: 0, details: some(details) })
    );
    assert_eq!(
        log("04:12:09 Host roster lost 1 of 1 player in one update (0 now present)"),
        Some(LogEvent::RosterLost { lost: 1, of: 1, present: 0, details: None })
    );
}

#[test]
fn console_sign_ins_say_whether_they_took_the_spot_kept_for_the_servers_machine() {
    assert_eq!(
        log("00:33:23 RCON: 127.0.0.1:64289 signed in (WebSocket, from the server's machine)."),
        Some(LogEvent::RconSignin {
            address: s("127.0.0.1:64289"),
            how: s("WebSocket, from the server's machine"),
            host_slot: true
        })
    );
    assert_eq!(
        log("00:33:31 RCON: 127.0.0.1:64292 signed in (WebSocket)."),
        Some(LogEvent::RconSignin { address: s("127.0.0.1:64292"), how: s("WebSocket"), host_slot: false })
    );
    assert_eq!(
        log("23:52:44 RCON: 127.0.0.1:55148 was turned away: 4 tools are connected."),
        Some(LogEvent::RconRefused { address: s("127.0.0.1:55148"), reason: s("4 tools are connected") })
    );
}

#[test]
fn a_reload_result_is_read_and_noise_is_not() {
    assert_eq!(
        log("23:53:53 Reload result: Configuration reloaded. Now: max_players 16 → 12."),
        Some(LogEvent::Reload { text: s("Configuration reloaded. Now: max_players 16 → 12.") })
    );
    assert_eq!(log("23:51:38 Public admission rejected: aborted by peer: the application …"), None);
    assert_eq!(log("23:52:15 Forge library unavailable: the engine refused it (error 6)."), None);
}

#[test]
fn wrong_passwords_and_a_lockout_in_the_log() {
    let parsed = logged("10:00:01 RCON: 127.0.0.1:60200 gave a wrong password.");
    assert_eq!(parsed.clock, clock(10, 0, 1));
    assert_eq!(parsed.event, LogEvent::RconWrongPassword { address: s("127.0.0.1:60200"), lockout: None });
    assert_eq!(parsed.event.lockout_minutes(), None);
    let locked = log("10:00:05 RCON: 127.0.0.1:60204 gave a wrong password 5 times; refusing 127.0.0.1 for 10 minutes.")
        .expect("read");
    assert_eq!(
        locked,
        LogEvent::RconWrongPassword {
            address: s("127.0.0.1:60204"),
            lockout: Some(Lockout { times: 5, refused: s("127.0.0.1"), minutes: 10 })
        }
    );
    // What the console client's lockout_line takes
    assert_eq!(locked.lockout_minutes(), Some(10));
}

#[test]
fn a_playlists_ballot_becomes_events() {
    // As 0.9.21 writes them on the live server: the ballot opening (the playlist's name, as its lobby shows it), the
    // game picked, and how many of that game's own rules and options were applied.
    assert_eq!(
        logged("04:18:57 Playlist lobby voting opened: HugeGrass BR Fiesta Rotation"),
        Parsed {
            clock: clock(4, 18, 57),
            event: LogEvent::BallotOpened { playlist: s("HugeGrass BR Fiesta Rotation"), choices: None, seconds: None }
        }
    );
    assert_eq!(
        log("04:19:22 Playlist selected: BR Fiesta CTF on HugeGrass Rebalance Midtown · Custom"),
        Some(LogEvent::BallotPicked { picked: s("BR Fiesta CTF on HugeGrass Rebalance Midtown"), kind: some("Custom") })
    );
    assert_eq!(
        log("Playlist selected: Slayer on Guardian"),
        Some(LogEvent::BallotPicked { picked: s("Slayer on Guardian"), kind: None })
    );
    assert_eq!(
        log("04:19:23 Applied 9 native game option overrides for CaptureTheFlag"),
        Some(LogEvent::GameOverrides { count: 9, mode: s("CaptureTheFlag") })
    );
    // 0.9's ballot line is the playlist's name, all of it
    assert_eq!(
        log("Playlist lobby voting opened: BTB (Big Team)"),
        Some(LogEvent::BallotOpened { playlist: s("BTB (Big Team)"), choices: None, seconds: None })
    );
}

#[test]
fn stats_and_game_lines_become_events() {
    assert_eq!(
        logged("02:21:53 Stats recorded: Nate Hill is Gunnery Sergeant grade 1 (51 EXP, skill 22)"),
        Parsed {
            clock: clock(2, 21, 53),
            event: LogEvent::StatsRecorded {
                name: s("Nate Hill"),
                rank: s("Gunnery Sergeant"),
                grade: 1,
                exp: 51,
                skill: 22
            }
        }
    );
    assert_eq!(
        log("17:11:29 Stats reporting to http://203.0.113.1:8790; server key abc= (whitelist this public key on the service)"),
        Some(LogEvent::StatsReporting { url: s("http://203.0.113.1:8790"), key: s("abc=") })
    );
    assert_eq!(
        log("Stats report: 96 players on Hugegrass · Custom (BR) to http://x"),
        Some(LogEvent::StatsReport { text: s("96 players on Hugegrass · Custom (BR) to http://x") })
    );
    for problem in [
        "Stats report skipped: fewer than two identified players.",
        "Stats reporting skipped: Map stem must be lowercase letters, digits, _ or -",
        "Stats report abandoned after repeated failures.",
        "Stats service refused the report (401)",
    ] {
        assert!(matches!(log(problem), Some(LogEvent::StatsProblem { .. })), "{problem}");
    }
    assert_eq!(
        log("Game countdown started: 3 seconds (Playlist)"),
        Some(LogEvent::Countdown { step: CountdownStep::Started, seconds: Some(3), kind: some("Playlist") })
    );
    assert_eq!(
        log("Game countdown finished"),
        Some(LogEvent::Countdown { step: CountdownStep::Finished, seconds: None, kind: None })
    );
    assert_eq!(log("Early end: ended the game in round 1."), Some(LogEvent::EarlyEnd { text: s("ended the game in round 1") }));
    assert_eq!(
        log("Team change made: You'll join Blue team when you next respawn."),
        Some(LogEvent::TeamChange { text: s("You'll join Blue team when you next respawn.") })
    );
    assert_eq!(
        log("Host shell received a native match report; player data discarded."),
        Some(LogEvent::MatchReport { text: s("; player data discarded") })
    );
    assert_eq!(
        log("Shell player-time notification: slot=2, seconds=0.016666668"),
        Some(LogEvent::PlayerTime { slot: 2, seconds: 0.016666668 })
    );
}

#[test]
fn a_refused_vote_names_its_caller_and_why() {
    assert_eq!(
        logged("03:07:07 Delta could not call a vote: Charlie can't be vote-kicked on this server."),
        Parsed {
            clock: clock(3, 7, 7),
            event: LogEvent::VoteRefused { caller: s("Delta"), reason: s("Charlie can't be vote-kicked on this server.") }
        }
    );
}

#[test]
fn an_odst_servers_own_words_for_a_join_are_a_join() {
    assert_eq!(
        logged("12:00:01 ODST: player Bravo joined the game in progress and spawns now."),
        Parsed { clock: clock(12, 0, 1), event: LogEvent::Joined { name: s("Bravo") } }
    );
    assert_eq!(log("Community roster: Bravo joined the server"), Some(LogEvent::Joined { name: s("Bravo") }));
}

#[test]
fn the_09_lines_read_as_before() {
    assert_eq!(
        logged(&format!("00:00:02 Bravo connected from 203.0.113.4 (player ID {}, ping 31 ms).", id_of('D'))),
        Parsed { clock: clock(0, 0, 2), event: LogEvent::Connected { name: s("Bravo"), id: id_of('d') } }
    );
    assert_eq!(
        log("04:19:22 Playlist selected: BR Fiesta CTF on HugeGrass · Custom"),
        Some(LogEvent::BallotPicked { picked: s("BR Fiesta CTF on HugeGrass"), kind: some("Custom") })
    );
    assert_eq!(
        logged("20:01:59 RCON 127.0.0.1:60106 as Alice: say hi"),
        Parsed {
            clock: clock(20, 1, 59),
            event: LogEvent::RconCommand { address: s("127.0.0.1:60106"), by: some("Alice"), command: s("say hi") }
        }
    );
    assert_eq!(
        log("00:00:01 Online: players join at 203.0.113.7:49176."),
        Some(LogEvent::Online { address: some("203.0.113.7:49176") })
    );
    assert!(matches!(log("04:12:09 Host roster lost 28 of 28 players in one update (0 now present)"), Some(LogEvent::RosterLost { .. })));
    // A refused join's reason carries someone's words: nothing
    assert_eq!(
        log(&format!(
            "20:02:00 Refused Bravo from 203.0.113.4 (player ID {}): Zed connected from 203.0.113.9 (player ID {}, ping 5 ms).",
            id_of('d'),
            id_of('9')
        )),
        None
    );
}
