//! B13: the program's own lines about a game it couldn't play (0.10.6-0.10.9), from its console and its server.log.
//! The shapes are the program's own text: the 0.10.8 and 0.10.9 files read as bytes on 22 November 2026, the same in
//! both; the 0.10.9 lines at the end are what a server said in the beta.2 tests (25 November 2026).

use serverlog::*;

use crate::harness::*;

fn skip(what: SkipKind, game: &str) -> GameSkip {
    GameSkip { what, game: s(game), server: None, reason: None, times: None, of: None, wait: None, skip: None }
}

#[test]
fn the_supervisors_lines_about_a_game_it_couldnt_play() {
    let cases = [
        (
            r#"[server] "LZ Races": the map of its game Grand Prix on Daybreak failed to load (its cache is damaged (tag 4)), 1 of 3 times in a row: starting it again in 5 s. See C:\SERVERS\LZ Races\data\lz-races\server.log."#,
            GameSkip {
                server: some("LZ Races"),
                reason: some("its cache is damaged (tag 4)"),
                times: Some(1),
                of: Some(3),
                wait: Some(5),
                ..skip(SkipKind::Retry, "Grand Prix on Daybreak")
            },
        ),
        (
            r#"[server] "LZ Races": the map of its game Grand Prix on Daybreak failed to load 3 times in a row (its cache is damaged): starting the next game; it is skipped for 30 minutes. See C:\x\server.log."#,
            GameSkip {
                server: some("LZ Races"),
                reason: some("its cache is damaged"),
                times: Some(3),
                skip: some("30 minutes"),
                ..skip(SkipKind::Skipped, "Grand Prix on Daybreak")
            },
        ),
        (
            r#"[server] "LZ Forge": its game Forge on HugeGrass SPR cannot be played (its content needs 900 MB more than the engine has): starting the next game; it is skipped from now on. See x.log."#,
            GameSkip {
                server: some("LZ Forge"),
                reason: some("its content needs 900 MB more than the engine has"),
                ..skip(SkipKind::Unplayable, "Forge on HugeGrass SPR")
            },
        ),
        (
            r#"[server] "LZ Races": no game of its playlist can be played (the last: Death Race on Endurance): stopped. See x."#,
            GameSkip { server: some("LZ Races"), ..skip(SkipKind::NonePlayable, "Death Race on Endurance") },
        ),
        (
            r#"[server] "LZ Races": a game that is not in the playlist, Slayer on Nowhere, could not be played (no such map): no game is skipped for it; starting the playlist's next game. See x."#,
            GameSkip { server: some("LZ Races"), reason: some("no such map"), ..skip(SkipKind::Outside, "Slayer on Nowhere") },
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(console(line), Some(ConsoleEvent::GameSkip(expected.clone())), "{line}");
        // The same lines, should one reach its server.log under its [server] tag, are read there too
        assert_eq!(log(line), Some(LogEvent::GameSkip(expected)), "{line}");
    }
}

#[test]
fn the_games_own_lines_in_its_log() {
    let cases = [
        ("[server] Grand Prix on Daybreak is skipped no more: its skip for failed loads ran out", skip(SkipKind::SkipEnded, "Grand Prix on Daybreak")),
        (
            "[server] Slayer on Guardian could not be loaded (the map's tags are damaged): the server starts again",
            GameSkip { reason: some("the map's tags are damaged"), ..skip(SkipKind::LoadFailed, "Slayer on Guardian") },
        ),
        (
            "[server] Race on Road Course ended with no results 2 times in a row with players in it: the playlist goes on without it",
            GameSkip { times: Some(2), ..skip(SkipKind::NoResults, "Race on Road Course") },
        ),
    ];
    for (line, expected) in cases {
        let event = log(line).expect(line);
        assert_eq!(event.name(), "log.game_skip");
        assert_eq!(event, LogEvent::GameSkip(expected), "{line}");
    }
}

#[test]
fn other_lines_are_never_a_game_skipped() {
    // A crash line, a player leaving, a line someone typed
    assert!(matches!(
        console(r#"[server] "LZ Races": the engine ended; starting it again with the next game"#),
        Some(ConsoleEvent::Crashed { .. })
    ));
    assert!(matches!(log("[server] player #3 (Bob) left"), Some(LogEvent::Left { .. })));
    assert_eq!(log("[chat] Bob: Slayer on Guardian is skipped no more: its skip for failed loads ran out"), None);
}

#[test]
fn the_lines_0_10_9_wrote_as_a_map_failed_to_load_three_times() {
    // The game's own line names the game after words that aren't its name; the supervisor's names it by its number
    // in the playlist ("its game 1"), and starts the game again between the tries.
    assert_eq!(
        log("[server] a game change failed: Slayer on Albatross Battle Sandtrap could not be loaded (Halo 3's error 11: \
             TheFailBoat): the server starts again"),
        Some(LogEvent::GameSkip(GameSkip {
            reason: some("Halo 3's error 11: TheFailBoat"),
            ..skip(SkipKind::LoadFailed, "Slayer on Albatross Battle Sandtrap")
        }))
    );
    let retry = parse_console_line(
        r#"11:34:06 [server] "Alpha": the map of its game 1 failed to load (a map's load failed, so its game ended), 1 of 3 times in a row: starting it again in 1 s. See C:\x\server.log."#,
    )
    .expect("read");
    assert_eq!(retry.clock, clock(11, 34, 6));
    assert_eq!(
        retry.event,
        ConsoleEvent::GameSkip(GameSkip {
            server: some("Alpha"),
            reason: some("a map's load failed, so its game ended"),
            times: Some(1),
            of: Some(3),
            wait: Some(1),
            ..skip(SkipKind::Retry, "1") // a number as the line gives it, kept as text
        })
    );
    assert!(matches!(
        console(r#"11:34:07 [server] "Alpha" on port 46940: Slayer on Albatross Battle Sandtrap (pid 42)"#),
        Some(ConsoleEvent::Started { pid: 42, port: Some(46940), .. })
    ));
    assert_eq!(
        console(r#"11:39:48 [server] "Alpha": the map of its game 1 failed to load 3 times in a row (a map's load failed, so its game ended): starting the next game; it is skipped for 30 minutes. See C:\x\server.log."#),
        Some(ConsoleEvent::GameSkip(GameSkip {
            server: some("Alpha"),
            reason: some("a map's load failed, so its game ended"),
            times: Some(3),
            skip: some("30 minutes"),
            ..skip(SkipKind::Skipped, "1")
        }))
    );
    assert_eq!(SkipKind::NonePlayable.word(), "none_playable");
}
