//! Project Reclaimer 0.10: server.log's tagged lines, and players who join with no name (their network key as the
//! ID), as a 0.10.0 test server and the probe servers wrote them.

use serverlog::*;

use crate::harness::*;

#[test]
fn a_player_getting_in_on_010() {
    assert_eq!(
        log(&format!("[server] player #1 joined: {} from 203.0.113.9:51234", KEY.to_uppercase())),
        Some(LogEvent::Admitted { number: 1, id: s(KEY), address: s("203.0.113.9:51234") })
    );
    assert_eq!(
        log("[online] connected to 0x0123456789abcdef at 203.0.113.9:51234"),
        Some(LogEvent::MachineConnected { handle: s("0x0123456789abcdef"), address: s("203.0.113.9:51234") })
    );
    assert_eq!(
        log("[looks] 0x0123456789abcdef's player Bravo Two proved their identity"),
        Some(LogEvent::Identified { handle: s("0x0123456789abcdef"), name: s("Bravo Two") })
    );
    assert_eq!(
        log("[server] player #1 (Bravo Two) left: closed by the peer (0)"),
        Some(LogEvent::Left { number: 1, name: s("Bravo Two"), reason: some("closed by the peer (0)"), id: None })
    );
    // A name, not 7
    assert_eq!(
        log("[looks] 0x1's player 007 proved their identity"),
        Some(LogEvent::Identified { handle: s("0x1"), name: s("007") })
    );
    // A visit for mods (or a bot's) is no player getting in: it says which connection was one
    assert_eq!(
        log(&format!("[server] a visit (mods or a bot) from 203.0.113.9:51234: {KEY}")),
        Some(LogEvent::Visit { what: s("mods or a bot"), address: s("203.0.113.9:51234") })
    );
    assert_eq!(
        log("[server] a visit (mods) from [2001:db8::7]:5000"),
        Some(LogEvent::Visit { what: s("mods"), address: s("[2001:db8::7]:5000") })
    );
    assert_eq!(log(&format!("[chat] line Bravo: [server] a visit (mods or a bot) from 203.0.113.9:1: {KEY}")), None);
    // Somebody who left before their name was known
    assert_eq!(
        log("[server] player #4 () left: timed out"),
        Some(LogEvent::Left { number: 4, name: s(""), reason: some("timed out"), id: None })
    );
    assert_eq!(log("[server] player #3 (Bob) left"), Some(LogEvent::Left { number: 3, name: s("Bob"), reason: None, id: None }));
}

#[test]
fn the_010_game_flow() {
    assert_eq!(
        log("[server] playlist lobby voting opened: Race Tests (Race on Road Course, Death Race on Road Course, Race on Grand Prix)"),
        Some(LogEvent::BallotOpened {
            playlist: s("Race Tests"),
            choices: some("Race on Road Course, Death Race on Road Course, Race on Grand Prix"),
            seconds: None
        })
    );
    assert_eq!(
        log("[server] playlist lobby voting opened: Race Tests"),
        Some(LogEvent::BallotOpened { playlist: s("Race Tests"), choices: None, seconds: None })
    );
    assert_eq!(
        log("[server] playlist selected: Race on Road Course"),
        Some(LogEvent::BallotPicked { picked: s("Race on Road Course"), kind: None })
    );
    let countdown = log("[server] 1 player(s) in the lobby: Race on Road Course starts in 3 s").expect("read");
    assert_eq!(countdown, LogEvent::LobbyCountdown { players: 1, game: s("Race on Road Course"), seconds: 3 });
    assert_eq!(countdown.name(), "log.countdown");
    assert_eq!(
        log("[server] every player left: ending the game"),
        Some(LogEvent::EarlyEnd { text: s("every player left: ending the game") })
    );
    assert_eq!(
        log("[server] Network upload over the last 5 minutes: 0.0 MB/s to 1 players (8 KB/s each): the game x"),
        Some(LogEvent::Upload { minutes: 5, rate: 0.0, unit: s("MB"), players: 1 })
    );
    assert!(matches!(
        log("[server] Server falling behind: under 54 frames a second for 41 of the last 60 seconds (48.2 on average, \
             longest frame 212 ms) with 63 players."),
        Some(LogEvent::FallingBehind { .. })
    ));
    assert_eq!(log("[online] taking joins"), Some(LogEvent::Online { address: None }));
    assert_eq!(
        log("[stats] reporting to http://203.0.113.1:45887 as abc="),
        Some(LogEvent::StatsReporting { url: s("http://203.0.113.1:45887"), key: s("abc=") })
    );
    // 0.10.12, a test install's copy of a real server (1 December 2026), its stats off
    assert_eq!(
        log("[host] services: stats http://stats.ibigs.us:8792, friends and parties http://party.ibigs.us:8791 (this build's defaults: stats http://stats.ibigs.us:8792, friends and parties http://party.ibigs.us:8791)"),
        Some(LogEvent::StatsServices { url: s("http://stats.ibigs.us:8792"), default: s("http://stats.ibigs.us:8792") })
    );
    for line in [
        "[server] getting Race on Road Course ready",
        "[server] next game: Race on Road Course",
        "[server] starting Race on Road Course",
        "[server] game 1 begun: Race on Road Course with 1 player(s)",
        "[server] back in the lobby",
        "[engine] game mode 'Race' loaded",
        "[server] RCON on TCP 127.0.0.1:46991",
        "[server] \"LZ Test Server\": 4 game(s), voted on for 20 s, starting with Death Race on Grand Prix",
    ] {
        assert_eq!(log(line), None, "{line}");
    }
}

#[test]
fn the_010_console_lines_in_its_log() {
    assert_eq!(
        log("[rcon] 127.0.0.1:59748 signed in (WebSocket)"),
        Some(LogEvent::RconSignin { address: s("127.0.0.1:59748"), how: s("WebSocket"), host_slot: false })
    );
    assert_eq!(
        log("[rcon] 127.0.0.1:59795: immune list"),
        Some(LogEvent::RconCommand { address: s("127.0.0.1:59795"), by: None, command: s("immune list") })
    );
    assert_eq!(
        log("[rcon] 127.0.0.1:56824 as Bravo Two: endgame"),
        Some(LogEvent::RconCommand { address: s("127.0.0.1:56824"), by: some("Bravo Two"), command: s("endgame") })
    );
}

#[test]
fn the_ballot_of_0_10_8_names_its_playlist_without_its_games_or_its_seconds() {
    // From 0.10.8 the line ends with how long the vote lasts (a live 0.10.8 and a 0.10.10 log). The Python version
    // missed its tagged shape and took all of it for the playlist's name.
    assert_eq!(
        log_on(
            "0.10.10",
            "[server] playlist lobby voting opened: HugeGrass BR Rotation (BR Fiesta CTF on More Vehicles, Ace Combat on \
             Majestic Alps, BR Fiesta Conquest on Cliffside GroundWar), 25 s"
        ),
        Some(LogEvent::BallotOpened {
            playlist: s("HugeGrass BR Rotation"),
            choices: some("BR Fiesta CTF on More Vehicles, Ace Combat on Majestic Alps, BR Fiesta Conquest on Cliffside GroundWar"),
            seconds: Some(25)
        })
    );
    assert_eq!(
        log("[server] playlist lobby voting opened: Hallucinati X SPR, 20 s"),
        Some(LogEvent::BallotOpened { playlist: s("Hallucinati X SPR"), choices: None, seconds: Some(20) })
    );
}

#[test]
fn on_010_a_wrong_password_line_is_typed_text_never_a_lockout() {
    // 0.10.12's own text for a refused password is "[rcon] <address>: wrong password", the very shape of a command
    // echoed, so it can't be told from someone typing `wrong password`: typed text wins, and it brings no lockout
    // (0.10's log says none; the console client tells a lockout from its own refusal).
    let event = log("[rcon] 127.0.0.1:60200: wrong password").expect("read");
    assert_eq!(event, LogEvent::RconCommand { address: s("127.0.0.1:60200"), by: None, command: s("wrong password") });
    assert_eq!(event.lockout_minutes(), None);
}

#[test]
fn a_map_file_its_game_opens_names_its_mod_by_the_folder_it_is_in() {
    // 0.10.12's own lines (3 December 2026, a hidden server of the ops round's and a test install's 0.10.12 probes)
    let cases = [
        (r"[maps] construct opens D:\SteamLibrary\steamapps\workshop\content\976730\2898955198\maps\foundation.map", "construct", Some(2898955198)),
        (r"[maps] shared opens D:/Servers/content\Mods\2933266434\halo3\maps\shared.map", "shared", Some(2933266434)),
        (r"[maps] foundation opens C:\Servers\content\Mods/Workshop\2898955198\maps\foundation.map", "foundation", Some(2898955198)),
        ("[maps] hugegrass_spr opens /srv/reclaimer/content/Mods/Workshop/1111111111/maps/hugegrass_spr.map", "hugegrass_spr", Some(1111111111)),
        // The game's own files, and 0.10.5's place in the game folder alone: no mod named
        (r"[maps] reclaimer_sources opens D:\Projects\game\halo3\maps\reclaimer_sources.map", "reclaimer_sources", None),
        (r"[maps] hugegrass_spr_test opens halo3\maps\hugegrass_spr_test.map", "hugegrass_spr_test", None),
    ];
    for (line, map, item) in cases {
        let event = log_on("0.10.12", line).unwrap_or_else(|| panic!("read: {line}"));
        let LogEvent::MapOpened { map: said, .. } = &event else { panic!("{line}: {event:?}") };
        assert_eq!(said, map, "{line}");
        assert_eq!(event.mod_item(), item, "{line}");
        assert_eq!(event.name(), "log.map_opened");
    }
    // When it opens is said too, and isn't a file opened
    assert_eq!(log_on("0.10.12", "[maps] reclaimer_sources: opens once the engine's own shared files are open"), None);
    assert_eq!(log_on("0.10.12", r"[maps] custom map 847986916 listed: halo3\maps\halo2_foundation, from its virtual file"), None);
}

#[test]
fn a_game_that_crashes_says_its_fault_in_its_runtime_lines() {
    // Decided 4 December 2026, from real crashes: 0.10.8's (a live server, 21 November
    // 2026), a fault in the game's own translated code; 0.10.12's (provoked on a test server), a thread of the
    // program's own
    assert_eq!(
        log("[runtime] exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)"),
        Some(LogEvent::Fault(Fault::Exception { code: s("0xc0000005"), at: s("0x2d7dbbecfff"), info: vec![s("0x0"), s("0x10")], again: false }))
    );
    assert_eq!(
        log("[runtime] the fault at 0x2d7dbbecfff is in translated code: +0xafcfff in the translation of image 0x180000000 placed at 0x2d7db0f0000"),
        Some(LogEvent::Fault(Fault::InGameCode { offset: s("+0xafcfff"), image: s("0x180000000") }))
    );
    assert_eq!(log("[runtime] guest registers: none, this thread never ran guest code"), Some(LogEvent::Fault(Fault::OutsideGameCode)));
    // A fault while the system looked for the last one's handler (0.10.12's strings): the same, marked
    assert_eq!(
        log("[runtime] exception 0xc0000005 at 0x7ff6 while the system looked for the last one's handler (2 in a row)"),
        Some(LogEvent::Fault(Fault::Exception { code: s("0xc0000005"), at: s("0x7ff6"), info: vec![], again: true }))
    );
    // The rest of the block is the program's own report, for a bug report: not read
    for line in [
        "[runtime] host stack value 0x2d7db122d09 is in translated code: +0x32d09 in the translation of image 0x180000000 placed at 0x2d7db0f0000",
        "[runtime] fault code 0xc0000005, flags 0x0, 2 parameters",
        "[runtime] fault at 0x10: +0x10 (UNLOADED); nothing is mapped there",
        "[runtime] guest files confined: 2 write roots, 10 read roots, 2 read-only, 2 hidden",
    ] {
        assert_eq!(log(line), None, "{line}");
    }
    // Someone's words are never the server's own
    assert_eq!(log("[chat] line Bravo: [runtime] exception 0xc0000005 at 0x10 (info 0x8 0x10)"), None);
    assert_eq!(LogEvent::Fault(Fault::OutsideGameCode).name(), "log.fault");
}
