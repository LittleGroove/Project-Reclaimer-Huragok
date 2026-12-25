//! no_joins: different players keep trying to get in and none of them does, while there's room. From
//! `test_watchdog.py`, `test_r010_logs.py` and `games/test_odst.py`.

use serverlog::{Version, parse_log_line};
use watchdog::*;

use crate::harness::*;

fn running(picture: Picture) -> Server {
    Server::running(picture)
}

// ---- 0.9: the console's join event (H1) ----------------------------------------------------------------------------

#[test]
fn a_dead_server_lets_players_in_and_drops_them_so_nobody_joins() {
    // As on the live log's dead stretches: "X connected from …", the console's join, "X left the server." ~18 s later.
    let server = running(connected(16));
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0), (4, 250.0)] {
        feed(&mut dog, [(connection(n), ago(before)), (admitted(n), ago(before)), (left(n), ago(before - 18.0))]);
    }
    assert!(finds(&dog, &server, &now(), Case::NoJoins));
}

#[test]
fn players_the_console_let_in_who_stay_have_joined() {
    let mut picture = connected(16);
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(connection(n), ago(before)), (admitted(n), ago(before))]);
    }
    on_server(&mut picture, [1, 2, 3]);
    assert!(!finds(&dog, &running(picture), &now(), Case::NoJoins));
    // One who left after more than the grace still got in.
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(connection(n), ago(before)), (admitted(n), ago(before))]);
    }
    feed(&mut dog, [(left(1), ago(400.0 - 120.0 - 30.0)), (left(2), ago(340.0)), (left(3), ago(290.0))]);
    assert!(!finds(&dog, &running(connected(16)), &now(), Case::NoJoins));
}

#[test]
fn a_late_join_counts_from_the_players_own_connection() {
    // If the console's join came only once the map had loaded, a player let in 60 s after connecting who is still on
    // has joined, though their join is younger than the grace.
    let mut picture = connected(16);
    let mut dog = default_dog();
    for (n, before) in [(1, 170.0), (2, 160.0), (3, 150.0)] {
        feed(&mut dog, [(connection(n), ago(before)), (admitted(n), ago(before - 60.0))]);
    }
    on_server(&mut picture, [1, 2, 3]);
    assert!(!finds(&dog, &running(picture), &now(), Case::NoJoins));
}

#[test]
fn a_leave_the_console_missed_or_a_second_admission_ends_the_first() {
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(connection(n), ago(before)), (admitted(n), ago(before))]);
    }
    // The refresh's player list: none of them is on, though no leave came
    assert!(finds(&dog, &running(connected(16)), &now(), Case::NoJoins));
    // The same player let in again (reconnecting to a dead server) with no leave between: the first stay ended then,
    // even with the console gone since (a player not seen leaving counts as on while it's away).
    let mut dog = default_dog();
    feed(
        &mut dog,
        [
            (connection(1), ago(400.0)),
            (admitted(1), ago(400.0)),
            (connection(1), ago(390.0)),
            (admitted(1), ago(390.0)),
            (left(1), ago(372.0)),
            (connection(2), ago(350.0)),
            (admitted(2), ago(350.0)),
            (left(2), ago(332.0)),
            (connection(3), ago(300.0)),
        ],
    );
    let away = Picture { connected: false, ..connected(16) };
    assert!(finds(&dog, &running(away), &now(), Case::NoJoins));
}

#[test]
fn the_logs_roster_line_is_a_join_at_once() {
    let server = running(connected(16));
    let mut dog = default_dog();
    feed(&mut dog, [(connection(1), ago(400.0)), (connection(2), ago(350.0)), (connection(3), ago(300.0))]);
    assert!(finds(&dog, &server, &now(), Case::NoJoins));
    feed(&mut dog, [(Heard::Joined, ago(5.0))]);
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
}

#[test]
fn a_full_roster_frozen_with_the_console_away_doesnt_explain_no_joins() {
    let mut picture = Picture { phase: Some(superintendent::GamePhase::Playing), ..connected(16) };
    on_server(&mut picture, 1..=16);
    let mut dog = default_dog();
    feed(&mut dog, [(connection(20), ago(400.0)), (connection(21), ago(350.0)), (connection(22), ago(300.0))]);
    assert!(!finds(&dog, &running(picture.clone()), &now(), Case::NoJoins), "full: turning players away is right");
    picture.connected = false;
    assert!(finds(&dog, &running(picture), &now(), Case::NoJoins));
}

#[test]
fn the_console_join_event_is_a_join_even_where_odsts_log_says_nothing() {
    // games/test_odst.py: an ODST server sends the console's join whatever its log says. Connections that name
    // nobody each count by themselves.
    let server = running(Picture { max_players: Some(16), ..Picture::default() });
    let mut dog = default_dog();
    for n in 0..3 {
        let anonymous = Heard::Connected { id: String::new(), address: String::new() };
        feed(&mut dog, [(anonymous, ago(120.0 + 60.0 - f64::from(n)))]);
    }
    assert!(finds(&dog, &server, &now(), Case::NoJoins));
    feed(&mut dog, [(Heard::Admitted { number: Some(1), id: String::new() }, ago(120.0 + 30.0))]);
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
}

#[test]
fn the_consoles_join_and_leave_events_are_read_as_admissions_and_leaves() {
    let event = |raw: &str| -> serde_json::Map<String, serde_json::Value> { serde_json::from_str(raw).expect("JSON") };
    let key = "A".repeat(64);
    assert_eq!(
        Heard::from_console(
            "join",
            &event(&format!(r#"{{"number": 3, "name": "", "id": "{key}", "ip": "203.0.113.9"}}"#))
        ),
        Some(Heard::Admitted { number: Some(3), id: key.to_lowercase() })
    );
    assert_eq!(
        Heard::from_console("leave", &event(r#"{"number": "4", "name": "Bravo"}"#)),
        Some(Heard::Left { number: Some(4), id: String::new() })
    );
    assert_eq!(Heard::from_console("chat", &event(r#"{"number": 3}"#)), None);
}

// ---- 0.10 -----------------------------------------------------------------------------------------------------------

fn machine(n: u32) -> Heard {
    Heard::Connected { id: String::new(), address: format!("203.0.113.{n}:5000") }
}

fn let_in(n: u32) -> Heard {
    Heard::Admitted { number: Some(n), id: pid(n) }
}

fn log_left(n: u32) -> Heard {
    Heard::Left { number: Some(n), id: pid(n) }
}

#[test]
fn a_dead_010_server_lets_players_in_and_drops_them() {
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0), (4, 250.0)] {
        feed(
            &mut dog,
            [
                (machine(n), ago(before)),
                (let_in(n), ago(before)),
                (admitted(n), ago(before - 1.0)),
                (log_left(n), ago(before - 18.0)),
            ],
        );
    }
    assert!(finds(&dog, &running(connected(16)), &now(), Case::NoJoins));
    // The console away, and only the log to go by: the same.
    let away = Picture { connected: false, ..connected(16) };
    assert!(finds(&dog, &running(away), &now(), Case::NoJoins));
}

#[test]
fn players_who_connect_and_are_never_let_in_are_failed_joins() {
    let mut dog = default_dog();
    feed(&mut dog, [(machine(1), ago(400.0)), (machine(2), ago(350.0)), (machine(3), ago(300.0))]);
    assert!(finds(&dog, &running(connected(16)), &now(), Case::NoJoins));
}

#[test]
fn players_let_in_who_stay_have_joined_with_the_console_there_or_not() {
    let mut picture = connected(16);
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(machine(n), ago(before)), (let_in(n), ago(before)), (admitted(n), ago(before - 1.0))]);
    }
    // On, and maybe with no name yet
    on_server(&mut picture, [1, 2, 3]);
    assert!(!finds(&dog, &running(picture), &now(), Case::NoJoins));
    // With the console away from the start, the log alone: a player not seen leaving is on.
    let away = Picture { connected: false, ..connected(16) };
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(machine(n), ago(before)), (let_in(n), ago(before))]);
    }
    assert!(!finds(&dog, &running(away.clone()), &now(), Case::NoJoins));
    // One who stayed past the grace and left still got in.
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, [(machine(n), ago(before)), (let_in(n), ago(before))]);
    }
    feed(&mut dog, [(log_left(1), ago(400.0 - 120.0 - 30.0)), (log_left(2), ago(340.0)), (log_left(3), ago(290.0))]);
    assert!(!finds(&dog, &running(away), &now(), Case::NoJoins));
}

/// A game looking at the server's mods: its connection, then 0.10's visit line for it.
fn visit(n: u32, before: f64, port: u32) -> [(Heard, superintendent::Mono); 2] {
    let address = format!("203.0.113.{n}:{port}");
    [
        (Heard::Connected { id: String::new(), address: address.clone() }, ago(before)),
        (Heard::Visit { address }, ago(before)),
    ]
}

#[test]
fn a_look_at_the_servers_mods_is_no_try_to_get_in() {
    // 7 Nov 2026, 22:53 on a test server: six players mid-game, and three looks at the server (two of them one
    // player's) restarted it, as "3 players connected in 5 minutes and none got in".
    let mut picture = connected(16);
    on_server(&mut picture, 10..16);
    let server = running(picture);
    let mut dog = default_dog();
    feed(&mut dog, visit(1, 330.0, 6000).into_iter().chain(visit(2, 186.0, 6000)).chain(visit(2, 180.0, 6001)));
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
    // A visit takes away its own connection only: the player's own one after it still tries to get in.
    let mut dog = default_dog();
    for (n, before) in [(1, 400.0), (2, 350.0), (3, 300.0)] {
        feed(&mut dog, visit(n, before, 6000));
        feed(&mut dog, [(machine(n), ago(before - 1.0))]);
    }
    assert_eq!(seen(&dog, &server, &now(), Case::NoJoins), "3 players tried to join in 5 minutes and none got in");
    // A visit line with no connection of its own just before (another address, or too long ago) takes none.
    let mut dog = default_dog();
    feed(&mut dog, [(machine(1), ago(400.0)), (machine(2), ago(350.0)), (machine(3), ago(300.0))]);
    feed(
        &mut dog,
        [
            (Heard::Visit { address: "203.0.113.1:5000".into() }, ago(200.0)),
            (Heard::Visit { address: "198.51.100.1:5000".into() }, ago(300.0)),
        ],
    );
    assert!(finds(&dog, &server, &now(), Case::NoJoins));
}

#[test]
fn a_player_trying_again_and_again_is_one_player() {
    let server = running(connected(16));
    let mut dog = default_dog();
    for n in 0..5u32 {
        let address = format!("203.0.113.1:{}", 5000 + n);
        feed(&mut dog, [(Heard::Connected { id: String::new(), address }, ago(400.0 - f64::from(n) * 30.0))]);
    }
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
    feed(&mut dog, [(machine(2), ago(300.0)), (machine(3), ago(250.0))]);
    assert_eq!(seen(&dog, &server, &now(), Case::NoJoins), "3 players tried to join in 5 minutes and none got in");
    // 0.9's line names the player: the same ID is the same player, from any address.
    let mut dog = default_dog();
    let key = "0a1b2c3d".to_string() + &"0".repeat(52) + "9e8f";
    for before in [400.0, 300.0, 200.0] {
        feed(&mut dog, [(Heard::Connected { id: key.clone(), address: String::new() }, ago(before))]);
    }
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
}

/// server.log's lines as the watchdog gets them, each this many seconds before NOW.
fn from_log(lines: &[(f64, &str)]) -> Vec<(Heard, superintendent::Mono)> {
    let version = Version::parse("0.10.9");
    lines
        .iter()
        .map(|(before, line)| {
            let parsed = parse_log_line(line, version).unwrap_or_else(|| panic!("not read: {line}"));
            let heard = Heard::from_log(&parsed.event).unwrap_or_else(|| panic!("not the watchdog's: {line}"));
            (heard, ago(*before))
        })
        .collect()
}

#[test]
fn the_three_restarts_of_7_november_were_players_getting_in() {
    // A test server, 7 Nov 2026, from its server.log and Huragok's record of the events (times kept, addresses,
    // handles and keys made up): each of these restarted it as "nobody can join".
    let key = "0a1b2c3d".to_string() + &"0".repeat(52) + "9e8f";
    let other = "f".repeat(64);
    let (a, b, c, d, e, f, g) = (
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64),
        "d".repeat(64),
        "e".repeat(64),
        "f".repeat(64),
        "1".repeat(64),
    );
    // 22:57: a fresh run. Four looks at the mods, then the host joined and was on, 99 s before the check.
    let mut picture = connected(16);
    picture.players = vec![Seat::new(1, &key)];
    let server = running(picture);
    let mut dog = default_dog();
    feed(
        &mut dog,
        from_log(&[
            (171.0, "[online] connected to 0x00000000000000a1 at 198.51.100.20:50329"),
            (171.0, &format!("[server] a visit (mods or a bot) from 198.51.100.20:50329: {a}")),
            (161.0, "[online] connected to 0x00000000000000a2 at 198.51.100.21:61769"),
            (161.0, &format!("[server] a visit (mods or a bot) from 198.51.100.21:61769: {b}")),
            (153.0, "[online] connected to 0x00000000000000a3 at 198.51.100.20:50248"),
            (153.0, &format!("[server] a visit (mods or a bot) from 198.51.100.20:50248: {c}")),
            (138.0, "[online] connected to 0x00000000000000a4 at 198.51.100.20:50430"),
            (138.0, &format!("[server] a visit (mods or a bot) from 198.51.100.20:50430: {d}")),
            (99.0, "[online] connected to 0x00000000000000a5 at 198.51.100.21:44330"),
            (99.0, &format!("[server] player #1 joined: {key} from 198.51.100.21:44330")),
        ]),
    );
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
    // 23:09: four players in a race. One player looked at the mods three times, joined, and timed out 47 s later.
    let mut dog = default_dog();
    feed(
        &mut dog,
        from_log(&[
            (408.0, "[online] connected to 0x00000000000000a6 at 198.51.100.30:51812"),
            (408.0, &format!("[server] a visit (mods or a bot) from 198.51.100.30:51812: {e}")),
            (400.0, "[online] connected to 0x00000000000000a7 at 198.51.100.30:51818"),
            (400.0, &format!("[server] a visit (mods or a bot) from 198.51.100.30:51818: {f}")),
            (336.0, "[online] connected to 0x00000000000000a8 at 198.51.100.30:65072"),
            (336.0, &format!("[server] a visit (mods or a bot) from 198.51.100.30:65072: {g}")),
            (327.0, "[online] connected to 0x00000000000000a9 at 198.51.100.30:44330"),
            (327.0, &format!("[server] player #7 joined: {other} from 198.51.100.30:44330")),
            (280.0, "[server] player #7 (Luigi) left: timed out"),
        ]),
    );
    assert!(!finds(&dog, &server, &now(), Case::NoJoins));
}

#[test]
fn an_address_without_its_port() {
    for (address, without) in [
        ("203.0.113.9:51234", "203.0.113.9"),
        ("[2001:db8::1]:5000", "2001:db8::1"),
        ("2001:db8::1", "2001:db8::1"), // no port to take off
        ("203.0.113.9", "203.0.113.9"),
        ("203.0.113.9:", "203.0.113.9:"),
        ("", ""),
    ] {
        assert_eq!(host(address), without, "{address}");
    }
}

#[test]
fn what_it_keeps_of_a_run_is_capped_and_the_oldest_go_first() {
    // X5: a busy run's connections, joins and admissions never grow without end: past KEPT the oldest go.
    let server = running(connected(16));
    let mut dog = default_dog();
    feed(&mut dog, [(connection(1), ago(400.0)), (connection(2), ago(399.0)), (connection(3), ago(398.0))]);
    assert!(finds(&dog, &server, &now(), Case::NoJoins));
    for n in 0..KEPT {
        feed(&mut dog, [(connection(9), ago(300.0 - n as f64 / 10.0))]);
    }
    assert!(!finds(&dog, &server, &now(), Case::NoJoins), "the three went first: one player tries now");
}
