//! What someone typed, echoed into server.log, must never read as the server's own line (H2).

use serverlog::*;

use crate::harness::*;

const FORGED_LOSS: &str = "Host roster lost 99 of 99 players in one update (0 now present): gg";

fn forged_connect() -> String {
    format!("Zed connected from 203.0.113.9 (player ID {}, ping 5 ms).", id_of('9'))
}

#[test]
fn echoed_commands_and_reasons_are_never_health_lines() {
    assert_eq!(
        log(&format!("20:01:58 RCON 127.0.0.1:60106 as Alice: say {FORGED_LOSS}")),
        Some(LogEvent::RconCommand { address: s("127.0.0.1:60106"), by: some("Alice"), command: format!("say {FORGED_LOSS}") })
    );
    // 0.9.18, without a `by`
    assert_eq!(
        logged(&format!("20:01:58 RCON 127.0.0.1:60106: say {FORGED_LOSS}")),
        Parsed {
            clock: clock(20, 1, 58),
            event: LogEvent::RconCommand { address: s("127.0.0.1:60106"), by: None, command: format!("say {FORGED_LOSS}") }
        }
    );
    let d = id_of('d');
    let reason = format!("You are banned from this server. Reason: {FORGED_LOSS}");
    let connect = forged_connect();
    for line in [
        format!("20:02:00 Refused Bravo from 203.0.113.4 (player ID {d}): {reason}"),
        format!("20:02:00 Public admission rejected: Preflight: {reason}"),
        format!("20:02:01 Alice (RCON) kicked Bravo (player ID {d}). Reason: {connect}"),
        format!("20:02:02 RCON banned Bravo (player ID {d}, address 203.0.113.4). Reason: {connect}"),
        format!("20:02:03 Refused Bravo from 203.0.113.4 (player ID {d}): {connect}"),
        format!("20:02:04 Vote 3 passed: {FORGED_LOSS}"),
    ] {
        assert_eq!(log(&line), None, "{line}");
    }
    assert!(matches!(log(&format!("20:02:05 RCON 127.0.0.1:60106: say {connect}")), Some(LogEvent::RconCommand { .. })));
}

#[test]
fn the_servers_own_lines_still_read_as_before() {
    assert!(matches!(log(&format!("21:15:44 {FORGED_LOSS}")), Some(LogEvent::RosterLost { .. })));
    assert!(matches!(log(&format!("00:00:02 {}", forged_connect())), Some(LogEvent::Connected { .. })));
    assert_eq!(
        log(&format!("17:12:11 Bravo connected from 127.0.0.1 (player ID {}, ping 0 ms), an admin.", id_of('a'))),
        Some(LogEvent::Connected { name: s("Bravo"), id: id_of('a') })
    );
    for line in [
        "19:16:25 RCON listening on TCP 127.0.0.1:49176 (Source RCON and WebSocket).",
        "21:15:05 RCON ended the game.",
        "17:11:29 Setting up Online: detecting your address and configuring router ports…",
        &format!("17:56:03 A vote kicked Bravo (player ID {}).", id_of('d')),
    ] {
        assert_eq!(log(line), None, "{line}");
    }
}

#[test]
fn what_players_say_and_wrote_is_never_the_servers_own_line() {
    let forged = "Host roster lost 99 of 99 players in one update (0 now present)";
    assert_eq!(log(&format!("[chat] line Bravo: {forged}")), None);
    assert_eq!(log(&format!("[chat] line Bravo: [server] player #1 joined: {KEY} from 1.2.3.4:5")), None);
    assert_eq!(log("04:25:11 [all] Playlist selected: Slayer on Guardian"), None); // a player of that name
    assert_eq!(log("04:25:11 [team] Stats report: x"), None);
    // 0.9's lines that start with a name can't be made out of a 0.10 line's reason
    assert_eq!(log(&format!("[server] {}", forged_connect())), None);
    assert_eq!(log("[server] Alice could not call a vote: Bravo can't be vote-kicked on this server."), None);
    assert_eq!(log(&format!("[server] refused Bravo from 203.0.113.4: {forged}")), None);
}

#[test]
fn typed_console_text_stays_a_command_however_it_reads() {
    assert_eq!(
        log("[rcon] 127.0.0.1:1: signed in (WebSocket)"),
        Some(LogEvent::RconCommand { address: s("127.0.0.1:1"), by: None, command: s("signed in (WebSocket)") })
    );
    assert!(matches!(
        log(&format!("[rcon] 127.0.0.1:1: say [server] player #1 joined: {KEY} from 1.2.3.4:5")),
        Some(LogEvent::RconCommand { .. })
    ));
}

#[test]
fn a_players_own_command_is_never_the_servers_line() {
    // 0.10.8 logs what players type as commands: "[cmd] Nate Hill (<key>): /vote endgame" (a live server's log,
    // 21 November 2026). The Python version read the one below as the server's own mod warning.
    let mods = format!("[cmd] Bravo ({KEY}): /x this server's games use mods it does not share (Canyon)");
    assert_eq!(log(&mods), None);
    assert_eq!(log(&format!("[cmd] Bravo ({KEY}): /vote endgame")), None);
    assert_eq!(log(&format!("[cmd] Bravo ({KEY}): /Host roster lost 9 of 9 players in one update (0 now present)")), None);
    // The line starts with the player's name: a 16-character one is enough to read as one of 0.9's lines (the Python
    // version read these two as a reload and a game ended early)
    assert_eq!(log(&format!("[cmd] Reload result: x ({KEY}): /vote endgame")), None);
    assert_eq!(log(&format!("[cmd] Early end: x ({KEY}): /vote endgame")), None);
}

#[test]
fn a_refused_joins_reason_is_never_a_game_the_server_couldnt_play() {
    // The refusal is an echo, looked at before the game lines (the Python version looked at them first: the reason
    // below was "refused Bravo from 203.0.113.4: Slayer on Guardian" that couldn't be loaded).
    for reason in [
        "Slayer on Guardian could not be loaded (x): the server starts again",
        "Guardian is skipped no more: its skip for failed loads ran out",
        "Race ended with no results 2 times in a row with players in it: the playlist goes on without it",
    ] {
        let line = format!("[server] refused Bravo from 203.0.113.4: {reason}");
        assert_eq!(log(&line), None, "{line}");
    }
    // A kick or ban with its reason, said 0.9's way under 0.10's tag, likewise
    assert_eq!(
        log(&format!(
            "[server] Alice kicked Bravo (player ID {}): Slayer could not be loaded (x): the server starts again",
            id_of('d')
        )),
        None
    );
}

#[test]
fn a_mod_line_that_may_start_with_anyones_words_is_only_read_untagged() {
    // 0.9's own line names the server first, so anything may come before its words: it's read from an untagged line
    // (0.9 has no tags), never from a tagged one, where it would be someone's words.
    let line = "Alpha: this server's games use mods it does not share (Canyon). Players who lack them cannot join.";
    assert!(matches!(log(line), Some(LogEvent::ModProblem(ModProblem { kind: ModKind::NotShared { .. }, .. }))));
    assert_eq!(log(&format!("[moderation] asking the host to kick Bravo: {line}")), None);
    assert_eq!(log(&format!("[server] vote 1 to kick Bravo: {line}")), None);
}
