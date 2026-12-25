//! Players: who joins, under what name, from where; the one way a player is written; finding the player a command
//! means (names with spaces, same names, lookalikes, numbers, IDs, @numbers).

use serde_json::json;
use vergil::find::{Candidate, Found, NoneSeen, OnServer, Roster, Scope, Split, find, split};
use vergil::tag::{shown_name, tag};

use crate::world::*;

#[test]
fn a_join_records_the_player_each_name_and_address_with_when() {
    let mut w = World::new();
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.leave(ALPHA, 4);
    w.advance(60);
    w.join(ALPHA, 2, "Bravo Two", &bravo);
    assert_eq!(w.count("SELECT visits FROM players"), 2);
    assert_eq!(w.count("SELECT count(*) FROM player_names"), 2, "each name kept");
    assert_eq!(w.count("SELECT count(*) FROM player_ips"), 2, "each address kept");
    let name: String = w.db.conn().query_row("SELECT name FROM players", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "Bravo Two", "the name they go by now");
    let folded: String = w.db.conn().query_row("SELECT folded FROM player_names WHERE name = 'Bravo Two'", [], |r| r.get(0)).unwrap();
    assert_eq!(folded, "bravo two", "names compared as Python's casefold");
}

#[test]
fn a_join_with_no_name_010_is_recorded_once_its_name_comes() {
    let mut w = World::new();
    w.server(ALPHA);
    let bravo = id('b');
    w.join_nameless(ALPHA, 3, &bravo);
    assert_eq!(w.count("SELECT count(*) FROM player_names"), 0, "a blank name is no name to keep");
    w.named(ALPHA, 3, "Bravo");
    assert_eq!(w.count("SELECT count(*) FROM player_names WHERE name = 'Bravo'"), 1);
    assert_eq!(w.count("SELECT visits FROM players"), 1, "one visit: the join, recorded with its name");
    assert!(w.sent_word(ALPHA, "players").len() >= 2, "asked again while their name was missing");
}

#[test]
fn a_player_is_written_one_way_everywhere() {
    let player = id('1');
    assert_eq!(tag("Nate Hill", &player, "#4", "HugeGrass", false), "Nate Hill 11111111 (#4) [HugeGrass]");
    assert_eq!(tag("", &player, "", "", false), "(no name yet) 11111111");
    assert_eq!(tag("Bravo", &player, "", "", true), format!("Bravo {player}"), "a log line has the whole ID");
    assert_eq!(tag("Spam Bot", "203.0.113.9", "", "", false), "Spam Bot", "no ID: written as it is");
    assert_eq!(shown_name("Bad\nName\t two"), "Bad Name two", "one line, whatever a name holds");
}

fn on(server: i64, number: u32, name: &str, player: char) -> OnServer {
    OnServer { server, server_name: name_of(server), number, id: id(player), name: name.to_owned() }
}

fn tag_of(c: &Candidate) -> String {
    tag(&c.name, &c.id, "", "", false)
}

#[test]
fn a_name_with_spaces_needs_no_quotes_and_its_longest_match_wins() {
    let players = [on(ALPHA, 1, "Nate", 'a'), on(ALPHA, 2, "Nate Hill", 'b')];
    let roster = Roster { here: Some(ALPHA), on: &players, seen: &NoneSeen, picks: &[], prefix: "!" };
    let none = |_: &str| false;
    assert_eq!(split("Nate Hill spam", &roster, &none), Split::Named("Nate Hill".into(), vec!["spam".into()]));
    assert_eq!(split("\"Nate\" spam", &roster, &none), Split::Named("Nate".into(), vec!["spam".into()]), "quotes as the console takes them");
    // The start of a longer name, with words after it: the caller is asked (a typo mustn't kick Nate)
    assert!(matches!(split("nate higgins spam", &roster, &none), Split::Ask { .. }));
    // Unless the next word is one the command expects there
    let times = |w: &str| vergil::time::is_time(w);
    assert_eq!(split("nate 10m", &roster, &times), Split::Named("Nate".into(), vec!["10m".into()]));
}

#[test]
fn players_with_one_name_are_told_apart_and_picked_by_number() {
    let players = [on(ALPHA, 1, "Player", 'a'), on(ALPHA, 2, "Player", 'b'), on(BRAVO, 5, "Player", 'c')];
    let roster = Roster { here: Some(ALPHA), on: &players, seen: &NoneSeen, picks: &[], prefix: "!" };
    match find("player", &roster, Scope::Any, false, &tag_of) {
        Found::Ask { found, alike: false, .. } => assert_eq!(found.len(), 2, "someone on has it: the one elsewhere isn't offered"),
        other => panic!("{other:?}"),
    }
    match find("#2", &roster, Scope::Here, false, &tag_of) {
        Found::One(c, picked) => assert_eq!((c.id, picked.as_str()), (id('b'), "#2")),
        other => panic!("{other:?}"),
    }
    // Their ID, or its first 8 characters, names one
    assert!(matches!(find(&id('c')[..8], &roster, Scope::Any, false, &tag_of), Found::One(c, _) if c.id == id('c')));
}

#[test]
fn a_name_that_only_looks_like_it_is_asked_about_never_acted_on() {
    let players = [on(ALPHA, 1, "Bravo", 'a'), on(ALPHA, 2, "ΒRAVO", 'b')]; // a Greek Β
    let roster = Roster { here: Some(ALPHA), on: &players, seen: &NoneSeen, picks: &[], prefix: "!" };
    assert!(matches!(find("Bravo", &roster, Scope::Here, false, &tag_of), Found::Ask { alike: false, .. }));
    let alone = [on(ALPHA, 2, "ΒRAVO", 'b')];
    let roster = Roster { here: Some(ALPHA), on: &alone, seen: &NoneSeen, picks: &[], prefix: "!" };
    assert!(matches!(find("bravo", &roster, Scope::Here, false, &tag_of), Found::Ask { alike: true, .. }), "never acted on, even alone");
}

#[test]
fn a_bare_number_that_is_also_a_name_is_asked_about() {
    let players = [on(ALPHA, 4, "Alpha", 'a'), on(ALPHA, 7, "4", 'b')];
    let roster = Roster { here: Some(ALPHA), on: &players, seen: &NoneSeen, picks: &[], prefix: "!" };
    assert!(matches!(find("4", &roster, Scope::Here, false, &tag_of), Found::Ask { .. }), "a troll's name, to have the wrong player hit");
    assert!(matches!(find("#4", &roster, Scope::Here, false, &tag_of), Found::One(c, _) if c.id == id('a')), "#4 is #4");
}

#[test]
fn a_name_start_never_lands_on_someone_else_but_lifting_takes_one() {
    let players = [on(ALPHA, 1, "Bravissimo", 'a')];
    let roster = Roster { here: Some(ALPHA), on: &players, seen: &NoneSeen, picks: &[], prefix: "!" };
    assert!(matches!(find("brav", &roster, Scope::Here, false, &tag_of), Found::Nobody(why) if why.contains("Did you mean")));
    assert!(matches!(find("brav", &roster, Scope::Here, true, &tag_of), Found::One(..)), "a command that only lifts");
}

#[test]
fn someone_who_left_is_found_by_any_name_and_id_start_and_reached_as_far_as_the_command_goes() {
    let mut w = World::new();
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo Two", &bravo);
    w.leave(ALPHA, 4);
    let book = vergil::Book::new(w.db.conn());
    let roster = Roster { here: Some(ALPHA), on: &[], seen: &book, picks: &[], prefix: "!" };
    assert!(matches!(split("bravo two 30m spam", &roster, &|_| false), Split::Named(n, _) if n == "Bravo Two"), "a seen name of two words, as they wrote it");
    assert!(matches!(find("BRAVO TWO", &roster, Scope::Seen, false, &tag_of), Found::One(c, _) if c.id == bravo), "any case");
    assert!(matches!(find(&bravo[..10], &roster, Scope::Seen, false, &tag_of), Found::One(c, _) if c.id == bravo));
    // A name alone doesn't reach someone who's left for a command of this server's players (another may have it now)
    assert!(matches!(find("bravo two", &roster, Scope::Here, false, &tag_of), Found::Nobody(why) if why.contains("isn't on this server")));
}

#[test]
fn at_numbers_stick_to_whoever_they_were_given_to_ten_minutes() {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let (alice, x, y) = (id('a'), id('1'), id('2'));
    w.rank(&alice, "Alice", "admin");
    w.join(ALPHA, 1, "Alice", &alice);
    w.join(BRAVO, 1, "Player", &x);
    w.join(BRAVO, 2, "Player", &y);
    w.chat(ALPHA, &alice, "!mute player 10m");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("could be 2 players. Use the @number:"), "{told}");
    let second = if told.contains(&format!("Player {} (@2) [Bravo]", &x[..8])) { x.clone() } else { y.clone() };
    let first = if second == x { y.clone() } else { x.clone() };
    assert!(told.contains(&format!("Player {} (@1) [Bravo]", &first[..8])), "{told}");
    w.clear();
    w.chat(ALPHA, &alice, "!mute @2 10m spam");
    assert!(w.muted_on(BRAVO, &second), "@2 is who it was: muted where they are");
    assert!(!w.muted_on(BRAVO, &first));
    // Listed again, they keep their numbers
    w.clear();
    w.chat(ALPHA, &alice, "!mute player 10m");
    assert!(w.told_all(ALPHA, &alice).contains(&format!("Player {} (@2) [Bravo]", &second[..8])));
    w.advance(601);
    w.clear();
    w.chat(ALPHA, &alice, "!unmute @2");
    assert!(w.told_all(ALPHA, &alice).contains("You have no @2"), "ten minutes on, they've run out");
}

#[test]
fn a_chat_line_is_kept_with_who_and_where() {
    let mut w = World::new();
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "hello there");
    w.event(ALPHA, "chat", json!({"channel": "server", "id": "", "text": "a server line"}));
    assert_eq!(w.count("SELECT count(*) FROM chat"), 1, "the server's own lines aren't a player's chat");
    assert_eq!(w.count("SELECT count(*) FROM chat WHERE player IS NOT NULL AND server = 1"), 1);
}

#[test]
fn a_long_reply_goes_out_as_chat_lines_split_between_words() {
    let text = format!("{} {}", "word ".repeat(30).trim(), "x".repeat(130));
    let lines = vergil::tag::wrap(&text, vergil::tag::CHAT_LINE);
    assert!(lines.iter().all(|l| l.chars().count() <= 120 || !l.contains(' ')), "{lines:?}");
    assert_eq!(lines.last().unwrap().len(), 130, "a word longer than a line is a line of its own");
    assert_eq!(vergil::tag::wrap("one\n\ntwo", 120), ["one", "two"]);
}

#[test]
fn said_shows_what_a_player_typed_even_after_they_left() {
    let mut w = World::new();
    w.server(ALPHA);
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "first line");
    w.chat(ALPHA, &bravo, "second line");
    w.leave(ALPHA, 4);
    w.chat(ALPHA, &mo, "!said bravo 5");
    let told = w.told_all(ALPHA, &mo);
    assert!(told.contains("first line") && told.contains("second line") && told.contains("on Alpha"), "{told}");
}

#[test]
fn whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are() {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    let bravo = id('b');
    w.join(BRAVO, 4, "Bravo", &bravo);
    w.chat(ALPHA, &admin, "!respawn bravo");
    assert!(w.told_all(ALPHA, &admin).contains("is on Bravo, not this server."), "someone on another server is said to be there");
    w.chat(ALPHA, &admin, "!mute bravo 1h spam");
    assert_eq!(w.db.conn().query_row("SELECT picked_as FROM actions", [], |r| r.get::<_, Option<String>>(0)).unwrap(), None, "named by name: nothing typed");
    w.chat(ALPHA, &admin, &format!("!kick {} 1d rude", &bravo[..8]));
    w.event(BRAVO, "ban", json!({"id": bravo, "name": "Bravo", "by": "LilGremlin", "reason": "spam", "expires": 0}));
    w.chat(ALPHA, &admin, &format!("!whois {}", &bravo[..8]));
    let told = w.told_all(ALPHA, &admin);
    assert!(told.contains("Now: banned by LilGremlin (for good): spam"), "{told}");
    assert!(told.contains("kicked by Admin"), "{told}");
    assert!(told.contains("1 ban") && told.contains("1 kick") && told.contains("1 mute"), "a kick with a time is called a kick: {told}");
    w.leave(BRAVO, 4);
    w.chat(ALPHA, &admin, "!respawn bravo");
    assert!(w.told_all(ALPHA, &admin).contains("isn't on this server now"), "a command of this server's own players says where they aren't");
}

#[test]
fn whois_says_which_actions_a_member_gave_from_discord() {
    // actions.by_member: the Discord member who acted (the Python version's by_id "discord:<id>", brought over by the
    // exporter); the name stays the one they had then
    let mut w = World::new();
    w.server(ALPHA);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.db.conn()
        .execute(
            "INSERT INTO actions (time, kind, player, by_name, by_member, source, reason) VALUES (?1, 'warn', (SELECT id FROM players WHERE player_id = ?2), 'Alice', '555', 'discord', 'be nice')",
            db::rusqlite::params![w.now() - 60, bravo],
        )
        .unwrap();
    w.chat(ALPHA, &admin, "!whois bravo");
    assert!(w.told_all(ALPHA, &admin).contains("warn by Alice (from Discord): be nice"), "{}", w.told_all(ALPHA, &admin));
}
