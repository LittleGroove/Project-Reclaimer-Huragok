//! Team balance (D44, P19) and balance once (C2, `!balance`), through Vergil with its test consoles: off for each
//! server until turned on, a gap of 2 held a minute, dead players first then the newest, never admins, the keep list
//! or a player the bot keeps on their side, nobody moved twice in 5 minutes, nothing in a free-for-all, a rest after
//! each move, the server's own balance and deal left alone, each move on the ledger. Behaviour from ONI RCON's spec,
//! `design/oni-rcon/08`; the console's words as Project Reclaimer 0.10.12 says them (`design/team-balance.md`).

use serde_json::{Value, json};
use vergil::{Ask, BotCommand, Book, Member, Rank, Settings};

use crate::world::*;

/// A player ID from a number.
fn pid(n: u32) -> String {
    format!("{n:064x}")
}

/// 0.10.12's `status` in a round of Team Slayer, with its own team settings as given.
fn status(server_phase: &str, teams: Value) -> Value {
    let phase = if server_phase == "in_game" { "playing" } else { "no_game" };
    json!({"map": "Guardian", "mode": "Team Slayer", "phase": phase, "server_phase": server_phase, "state": server_phase, "teams": teams})
}

/// 0.10.12's team settings as they ship: all off but the shuffle vote during a round.
fn defaults() -> Value {
    json!({"auto": "off", "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": false, "round_votes": ["shuffle"], "skill": "recent"})
}

/// Alpha in a round, `red` players on Red (numbers 1…) and `blue` on Blue after them, read by Vergil.
fn teams(red: u32, blue: u32) -> World {
    let mut w = World::new();
    w.server(ALPHA);
    for n in 1..=red + blue {
        let team = if n <= red { "Red" } else { "Blue" };
        w.join_on(ALPHA, n, &format!("P{n}"), &pid(n), team);
    }
    w.status(ALPHA, status("in_game", defaults()));
    w.refresh(ALPHA);
    w.clear();
    w
}

fn on(w: &mut World) {
    w.vergil.set_team_balance(ALPHA, true);
}

/// The team moves sent to Alpha: (player ID, team).
fn moves(w: &World) -> Vec<(String, String)> {
    w.sent_word(ALPHA, "team").into_iter().map(|l| (l.args[0].clone(), l.args[1].clone())).collect()
}

/// The ledger's team moves: (by, reason, source, dry run).
fn ledger(w: &World) -> Vec<(String, String, String, bool)> {
    let mut statement = w.db.conn().prepare("SELECT by_name, reason, source, dry_run FROM actions WHERE kind = 'team' ORDER BY id").unwrap();
    statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))).unwrap().map(Result::unwrap).collect()
}

fn faculty_member() -> Member {
    Member { member: "3000".into(), name: "Alice".into(), rank: Rank::Faculty, player: None, server: Some(ALPHA) }
}

#[test]
fn off_until_turned_on_then_a_gap_held_a_minute_moves_the_newest_from_the_biggest_team() {
    let mut w = teams(5, 5);
    w.join_on(ALPHA, 11, "P11", &pid(11), "Red");
    w.join_on(ALPHA, 12, "P12", &pid(12), "Blue");
    w.refresh(ALPHA);
    w.advance(120);
    assert!(moves(&w).is_empty(), "off for each server until turned on (P19)");
    on(&mut w);
    w.advance(120);
    assert!(moves(&w).is_empty(), "even (Red 6, Blue 6)");
    // P12 leaves: Red 6, Blue 5 is within the gap; P10 leaves too: Red 6, Blue 4, timed from the next read
    w.leave(ALPHA, 12);
    w.advance(10);
    w.leave(ALPHA, 10);
    w.advance(10);
    assert!(moves(&w).is_empty());
    w.advance(30);
    assert!(moves(&w).is_empty(), "held 30 s: not yet");
    w.advance(20);
    assert!(moves(&w).is_empty(), "held 50 s: not yet");
    w.advance(10);
    assert_eq!(moves(&w), [(pid(11), "blue".to_owned())], "the newest on Red, to Blue");
    assert_eq!(w.sent_word(ALPHA, "team")[0].by.as_deref(), Some("Vergil"), "sent as Vergil's own");
    assert_eq!(ledger(&w), [("Vergil".to_owned(), "to Blue team (team balance: Red 6, Blue 4)".to_owned(), "balance".to_owned(), false)]);
    assert_eq!(w.told_all(ALPHA, &pid(11)), "You're moved to Blue team to even the teams (Red 6, Blue 4).");
    // 5 v 5 now: nothing more, however long
    w.advance(120);
    assert_eq!(moves(&w).len(), 1);
    // Switched off: a new gap stays
    w.vergil.set_team_balance(ALPHA, false);
    w.join_on(ALPHA, 21, "P21", &pid(21), "Red");
    w.join_on(ALPHA, 22, "P22", &pid(22), "Red");
    w.refresh(ALPHA);
    w.advance(120);
    assert_eq!(moves(&w).len(), 1);
}

#[test]
fn dead_players_go_first_and_a_rest_follows_each_move() {
    let mut w = teams(7, 3);
    w.consoles.get_mut(&ALPHA).unwrap().down = vec![pid(2)];
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(2), "blue".to_owned())], "P2 is down: moved though older than P7");
    // Red 6, Blue 4 still: the next after the 15 s rest, the newest alive
    w.advance(10);
    assert_eq!(moves(&w).len(), 1, "resting");
    w.advance(10);
    assert_eq!(moves(&w), [(pid(2), "blue".to_owned()), (pid(7), "blue".to_owned())]);
    w.advance(120);
    assert_eq!(moves(&w).len(), 2, "5 v 5");
}

#[test]
fn never_admins_the_keep_list_or_a_player_the_bot_keeps_on_their_side() {
    let mut w = teams(6, 4);
    // P6 the server's own admin, P5 Huragok's admin, P4 on the keep list, P3 kept on Red by the bot's Sides
    w.consoles.get_mut(&ALPHA).unwrap().admin_flag = vec![pid(6)];
    w.rank(&pid(5), "P5", "admin");
    let keep = format!(r#"["{}"]"#, pid(4));
    w.setting("", "balance.keep", &keep);
    w.restart(Settings::from_rows(&[("balance.keep".into(), keep)]));
    w.status(ALPHA, status("in_game", defaults()));
    w.vergil.set_bot_commands(vec![BotCommand { name: "side", usage: "", help: "", rank: Rank::Member }]);
    let book = Book::new(w.db.conn());
    let key = book.player_key(&pid(3), "P3", w.now()).unwrap();
    w.db.conn().execute("INSERT INTO sides (player, side, forced, time) VALUES (?1, 'red', 1, 0)", [key]).unwrap();
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(2), "blue".to_owned())], "the newest who may be moved");
    // With P2 and P1 kept too, nobody on Red can be: nothing is sent, and !balance says why
    w.rank(&pid(2), "P2", "faculty");
    w.rank(&pid(1), "P1", "admin");
    w.consoles.get_mut(&ALPHA).unwrap().players.iter_mut().for_each(|p| {
        if p.1 == pid(2) {
            p.3 = "Red".into(); // they went back by themselves
        }
    });
    w.advance(120);
    assert_eq!(moves(&w).len(), 1);
    let reply = w.ask(Ask::Balance { server: ALPHA });
    assert!(!reply.ok && reply.message.contains("nobody on Red can be moved"), "{}", reply.message);
}

#[test]
fn the_rank_team_balance_never_moves_is_balance_keep_rank_and_up_and_a_servers_own_admins_stay_kept() {
    // Decided 22 December 2026: a setting, admin by default (as the fixed rule was)
    let mut w = teams(6, 4);
    // P6 the server's own admin, P5 a moderator, P4 a member
    w.consoles.get_mut(&ALPHA).unwrap().admin_flag = vec![pid(6)];
    w.rank(&pid(5), "P5", "moderator");
    w.rank(&pid(4), "P4", "member");
    w.restart(Settings::from_rows(&[("balance.keep_rank".into(), r#""moderator""#.into())]));
    w.status(ALPHA, status("in_game", defaults()));
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(4), "blue".to_owned())], "a moderator kept, the server's admin kept, a member moved");
    // Admin, the default: a moderator may be moved
    let mut w = teams(6, 4);
    w.consoles.get_mut(&ALPHA).unwrap().admin_flag = vec![pid(6)];
    w.rank(&pid(5), "P5", "moderator");
    w.restart(Settings::default());
    w.status(ALPHA, status("in_game", defaults()));
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(5), "blue".to_owned())]);
}

#[test]
fn nobody_is_moved_twice_in_five_minutes() {
    let mut w = teams(6, 4);
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(6), "blue".to_owned())]);
    // P6 switches back by themselves: the gap is back, and held a minute it moves the next newest, not P6
    for p in &mut w.consoles.get_mut(&ALPHA).unwrap().players {
        if p.1 == pid(6) {
            p.3 = "Red".into();
        }
    }
    w.advance(10);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(6), "blue".to_owned()), (pid(5), "blue".to_owned())]);
}

#[test]
fn nothing_in_a_free_for_all_or_with_one_team() {
    let mut w = World::new();
    w.server(ALPHA);
    for n in 1..=6 {
        w.join_on(ALPHA, n, &format!("P{n}"), &pid(n), ""); // 0.10.12: no team in a free-for-all
    }
    w.status(ALPHA, json!({"map": "Guardian", "mode": "Slayer", "phase": "playing", "server_phase": "in_game", "teams": defaults()}));
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(180);
    assert!(moves(&w).is_empty());
    let reply = w.ask(Ask::Balance { server: ALPHA });
    assert!(!reply.ok && reply.message.contains("no teams to even now"), "{}", reply.message);
    // Everyone on Red, Blue empty: an empty team is never filled
    let mut w = teams(6, 0);
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(180);
    assert!(moves(&w).is_empty());
}

#[test]
fn the_servers_own_balance_keeps_huragoks_out_and_its_deal_keeps_it_out_of_the_lobby() {
    // round_balance on: the server evens its own teams during a round; Huragok's stays out, and says so once
    let mut w = teams(6, 4);
    on(&mut w);
    let mut own = defaults();
    own["round_balance"] = json!(true);
    w.status(ALPHA, status("in_game", own));
    assert!(w.has_log("Alpha evens its own teams during a round (round_balance in its dedicated.toml): Huragok's team balance stays out there"), "{:?}", w.logs);
    assert!(w.vergil.balance_note(ALPHA).contains("round_balance"));
    w.refresh(ALPHA);
    w.advance(180);
    assert!(moves(&w).is_empty());
    let reply = w.ask(Ask::Balance { server: ALPHA });
    assert!(!reply.ok && reply.message.contains("Alpha evens its own teams during a round (round_balance in its dedicated.toml), so Huragok's balance stays out (Red 6, Blue 4). Nothing to do."), "{}", reply.message);
    // auto = "balance": the server deals before each game, so the lobby is left to it; a round is Huragok's
    let mut w = teams(6, 4);
    on(&mut w);
    let mut own = defaults();
    own["auto"] = json!("balance");
    w.consoles.get_mut(&ALPHA).unwrap().lobby = true;
    w.status(ALPHA, status("lobby", own.clone()));
    assert!(w.vergil.balance_note(ALPHA).contains("auto = \"balance\""));
    w.refresh(ALPHA);
    w.advance(120);
    assert!(moves(&w).is_empty(), "the lobby is the server's to deal");
    w.consoles.get_mut(&ALPHA).unwrap().lobby = false;
    w.status(ALPHA, status("in_game", own));
    w.advance(10);
    assert_eq!(moves(&w), [(pid(6), "blue".to_owned())], "in the round, the gap held since the lobby");
}

#[test]
fn moves_wait_while_the_game_starts_and_a_server_phase_event_says_where_it_is() {
    let mut w = teams(6, 4);
    on(&mut w);
    w.event(ALPHA, "server_phase", json!({"phase": "countdown", "since": 1}));
    w.refresh(ALPHA);
    w.advance(120);
    assert!(moves(&w).is_empty(), "0.10.12 refuses team moves while a game starts");
    w.event(ALPHA, "server_phase", json!({"phase": "in_game", "since": 2}));
    w.advance(10);
    assert_eq!(moves(&w).len(), 1);
}

#[test]
fn balance_once_runs_the_rules_until_the_teams_are_even_without_turning_it_on() {
    let mut w = teams(7, 2);
    let (fac, admin) = (id('f'), id('a'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&admin, "Admin", "admin");
    w.join_on(ALPHA, 20, "Faculty", &fac, "Blue");
    w.join_on(ALPHA, 21, "Admin", &admin, "Blue");
    w.refresh(ALPHA);
    w.clear();
    // Moderators and up: the host's rank for it (the rank review, 3 December 2026)
    w.chat(ALPHA, &pid(1), "!balance");
    assert!(w.told_all(ALPHA, &pid(1)).contains("!balance is for moderators and up."), "{}", w.told_all(ALPHA, &pid(1)));
    w.chat(ALPHA, &fac, "!balance");
    let told = w.told_all(ALPHA, &fac);
    assert!(
        told.contains("Balancing Alpha's teams once (Red 7, Blue 4): one player at a time from the biggest team to the smallest, dead players first, then the newest.") && !told.contains("minute"),
        "{told}"
    );
    // At once on a gap of 2, without the minute's hold (decided 4 December 2026)
    assert_eq!(moves(&w), [(pid(7), "blue".to_owned())]);
    assert_eq!(ledger(&w), [("Faculty".to_owned(), "to Blue team (balance once: Red 7, Blue 4)".to_owned(), "command".to_owned(), false)], "on the ledger as theirs");
    assert_eq!(w.sent_word(ALPHA, "team")[0].by.as_deref(), Some("Faculty"));
    // Red 6, Blue 5: even, so it's over, and whoever asked is told
    w.advance(10);
    assert!(w.told_all(ALPHA, &fac).contains("Balance once: Alpha's teams are even (Red 6, Blue 5). P7 was moved."), "{}", w.told_all(ALPHA, &fac));
    // It wasn't turned on: a new gap stays
    w.join_on(ALPHA, 30, "P30", &pid(30), "Red");
    w.join_on(ALPHA, 31, "P31", &pid(31), "Red");
    w.refresh(ALPHA);
    w.advance(180);
    assert_eq!(moves(&w).len(), 1);
    assert!(!w.vergil.team_balance(ALPHA));
}

#[test]
fn balance_once_from_discord_and_the_window_and_when_it_finds_nothing_to_do() {
    let mut w = teams(6, 4);
    let reply = w.discord(&faculty_member(), "balance", "");
    assert!(reply.ok && reply.message.contains("Balancing Alpha's teams once (Red 6, Blue 4)"), "{}", reply.message);
    assert_eq!(moves(&w), [(pid(6), "blue".to_owned())], "at once: no minute's hold");
    let (by, _, source, _) = ledger(&w).remove(0);
    assert_eq!((by.as_str(), source.as_str()), ("Alice", "discord"));
    w.advance(10);
    // Even now: the window's (the host's) finds nothing to do
    let reply = w.ask(Ask::Balance { server: ALPHA });
    assert!(!reply.ok && reply.message == "Alpha's teams are even (Red 5, Blue 5). Nothing to do.", "{}", reply.message);
    // A rank below moderator from Discord is refused
    let member = Member { rank: Rank::Member, ..faculty_member() };
    let reply = w.discord(&member, "balance", "");
    assert!(!reply.ok && reply.message.contains("for moderators and up"), "{}", reply.message);
}

#[test]
fn a_second_balance_once_while_one_is_under_way_is_told_so_and_the_first_asker_hears_how_it_went() {
    let mut w = teams(8, 2);
    let fac = id('f');
    w.rank(&fac, "Faculty", "faculty");
    w.join_on(ALPHA, 20, "Faculty", &fac, "Blue");
    w.refresh(ALPHA);
    w.clear();
    w.chat(ALPHA, &fac, "!balance");
    assert_eq!(moves(&w).len(), 1, "Red 8, Blue 3: the first move at once");
    // A second, from Discord, a few seconds later: the first stays theirs
    w.advance(5);
    let reply = w.discord(&faculty_member(), "balance", "");
    assert_eq!(reply.message, "Balance once is under way on Alpha already, asked for by Faculty, who's told how it goes.");
    let reply = w.ask(Ask::Balance { server: ALPHA });
    assert!(!reply.ok && reply.message.starts_with("Balance once is under way on Alpha already"), "the window's too: {}", reply.message);
    for _ in 0..6 {
        w.advance(20);
    }
    let told = w.told_all(ALPHA, &fac);
    assert!(told.contains("Balance once: Alpha's teams are even") && told.contains("P8, P7 were moved."), "the first asker hears every move: {told}");
    let (by, _, source, _) = ledger(&w).pop().unwrap();
    assert_eq!((by.as_str(), source.as_str()), ("Faculty", "command"), "every move is the first asker's");
}

#[test]
fn balance_once_stops_after_two_minutes_and_says_why() {
    let mut w = teams(6, 4);
    let fac = id('f');
    w.rank(&fac, "Faculty", "faculty");
    w.join_on(ALPHA, 20, "Faculty", &fac, "Blue");
    w.join_on(ALPHA, 21, "P21", &pid(21), "Red");
    w.event(ALPHA, "server_phase", json!({"phase": "countdown", "since": 1}));
    w.refresh(ALPHA);
    w.chat(ALPHA, &fac, "!balance");
    w.advance(60);
    w.advance(60);
    assert!(moves(&w).is_empty());
    assert!(
        w.told_all(ALPHA, &fac).contains("Balance once: it stopped after 2 minutes. Alpha's game is starting or between rounds: team moves wait for the lobby or the round (Red 7, Blue 5). Nobody was moved."),
        "{}",
        w.told_all(ALPHA, &fac)
    );
}

#[test]
fn all_of_huragok_holding_back_only_records_a_move() {
    let mut w = teams(6, 4);
    w.restart(Settings { all_dry: true, ..Settings::default() });
    w.status(ALPHA, status("in_game", defaults()));
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert!(moves(&w).is_empty());
    assert_eq!(ledger(&w), [("Vergil".to_owned(), "to Blue team (team balance: Red 6, Blue 4)".to_owned(), "balance".to_owned(), true)]);
    assert!(w.has_log("would move P6 (the newest on Red) to Blue team on Alpha: Red 6, Blue 4 (dry run)"), "{:?}", w.logs);
}

#[test]
fn a_dropped_console_times_the_gap_again() {
    let mut w = teams(6, 4);
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(50);
    w.disconnect(ALPHA);
    w.connect(ALPHA);
    w.advance(20);
    assert!(moves(&w).is_empty(), "who's on is read afresh: the minute starts again");
    w.advance(50);
    assert_eq!(moves(&w).len(), 1);
}

#[test]
fn keepteam_puts_a_player_on_the_keep_list_or_takes_them_off_and_says_which() {
    // Decided 22 December 2026: in game and on Discord, its own rank (faculty until
    // the host lowers it, D45), the same list a player's card switches (the service writes it: Fleet::balance_keep)
    let mut w = teams(8, 4);
    let (fac, mo) = (id('f'), id('d'));
    w.rank(&fac, "Fran", "faculty");
    w.rank(&mo, "Mod", "moderator");
    w.join_on(ALPHA, 20, "Fran", &fac, "Blue");
    w.join_on(ALPHA, 21, "Mod", &mo, "Blue");
    w.clear();
    w.chat(ALPHA, &mo, "!keepteam P8");
    assert!(w.told_all(ALPHA, &mo).contains("!keepteam is for faculty and up."), "{}", w.told_all(ALPHA, &mo));
    assert!(w.kept.is_empty());
    w.chat(ALPHA, &fac, "!keepteam P8");
    assert!(w.told_all(ALPHA, &fac).contains("is never moved by team balance now (the keep list)"), "{}", w.told_all(ALPHA, &fac));
    assert_eq!(w.kept, [(pid(8), true)]);
    assert_eq!(w.vergil.settings().balance_keep, [pid(8)]);
    // Kept: the balance moves the next newest (Red 8, Blue 6)
    on(&mut w);
    w.refresh(ALPHA);
    w.advance(60);
    assert_eq!(moves(&w), [(pid(7), "blue".to_owned())], "P8 is kept");
    // Typed again: off it
    w.chat(ALPHA, &fac, "!keepteam P8");
    assert!(w.told_all(ALPHA, &fac).contains("may be moved by team balance again"), "{}", w.told_all(ALPHA, &fac));
    assert_eq!(w.kept.last(), Some(&(pid(8), false)));
    assert!(w.vergil.settings().balance_keep.is_empty());
    // From Discord, as faculty; !help lists it for faculty, never for a moderator
    let reply = w.discord(&faculty_member(), "keepteam", &pid(7));
    assert!(reply.ok && reply.message.contains("is never moved by team balance now"), "{}", reply.message);
    w.clear();
    w.chat(ALPHA, &fac, "!help");
    assert!(w.told_all(ALPHA, &fac).contains("!keepteam"));
    w.chat(ALPHA, &mo, "!help");
    assert!(!w.told_all(ALPHA, &mo).contains("!keepteam"));
}
