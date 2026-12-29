//! An event rule's kick or mute is logged, and moderation never acts on it (the host, 26 December 2026:
//! "whether moderation itself logs it is fine, its whether moderation took extra action"; `design/event-rules-next.md`,
//! "Logged, but moderation takes no extra action"). A rule's act is one row of the ledger with source `rule`, Huragok's
//! own name and no rank, its reason whole ("removed by rule “…”: …"), and nothing in `strikes`, `standing` or `mutes`.
//! Each reader that decides something from past kicks or mutes leaves it out; each that only shows them says it was a
//! rule's. The rows are written here as the rule steps write them.

use serde_json::json;
use vergil::book::NewAction;
use vergil::echo::EchoKind;
use vergil::{Book, Line, Settings};

use crate::world::*;

/// A rule's act on the ledger, as a rule's step writes it: one server's, by Huragok's own name, with no rank.
fn rule_act(w: &World, server: i64, player: &str, name: &str, kind: &str, duration: Option<i64>, reason: &str) -> i64 {
    let book = Book::new(w.db.conn());
    let key = book.player_key(player, name, w.now()).unwrap();
    book.record(&NewAction {
        time: w.now(),
        kind: kind.to_owned(),
        player: Some(key),
        server: Some(server),
        on_server: Some(server),
        reach: "one",
        by_name: w.vergil.settings().name.clone(),
        source: "rule".to_owned(),
        reason: reason.to_owned(),
        duration,
        ok: true,
        ..NewAction::default()
    })
    .unwrap()
}

/// Two servers, Alice an admin on Alpha with Bravo.
fn admin_world() -> (World, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let alice = id('a');
    w.rank(&alice, "Alice", "admin");
    w.join(ALPHA, 1, "Alice", &alice);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, alice)
}

/// The server says this player is muted (it keeps a mute through a rejoin, 0.10.12's mutes.json).
fn muted_there(w: &mut World, server: i64, player: &str) {
    w.consoles.get_mut(&server).unwrap().players.iter_mut().find(|p| p.1 == player).unwrap().4 = true;
}

#[test]
fn a_rules_kick_and_mute_come_back_as_huragoks_own_echoes_never_as_someone_elses_act() {
    // The rule's lines name their player first, by ID: the `0`, the kind, the time and the reason after it are no
    // target, so each is marked for its player as it's sent (send_marked) and its announcement uses that mark up (X12)
    let (bravo, charlie) = (id('b'), id('c'));
    let kick = Line::new("kick", &[&bravo, "0", "You are not the real John Halo, change your name"], Some("Vergil"));
    let mute = Line::new("mute", &[&charlie, "voice", "10m", "Mind your language"], Some("Vergil"));
    assert_eq!(kick.echo(), Some((EchoKind::Kick, bravo.clone())));
    assert_eq!(mute.echo(), Some((EchoKind::Mute, charlie.clone())));
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    w.join(ALPHA, 4, "John Halo", &bravo);
    w.join(ALPHA, 5, "Charlie", &charlie);
    // Marked as they're sent, kept through a restart of Huragok's (X6)
    for line in [&kick, &mute] {
        let (kind, target) = line.echo().unwrap();
        let (row_kind, row_target) = kind.row(&target);
        Book::new(w.db.conn()).add_echo(ALPHA, row_kind, &row_target, w.now() + 900).unwrap();
    }
    w.restart(Settings::default());
    assert_eq!(w.vergil.echoes_waiting(), 2);
    w.clear();
    let ledger = w.count("SELECT count(*) FROM actions");
    // The console's own announcements, as it words a command that named nobody: the console's, to anyone not waiting
    w.event(ALPHA, "kick", json!({"id": bravo, "name": "John Halo", "by": "RCON", "reason": "You are not the real John Halo, change your name", "seconds": 0}));
    w.event(ALPHA, "mute", json!({"id": charlie, "name": "Charlie", "by": "RCON", "reason": "Mind your language", "kind": "voice", "expires": w.now() + 600}));
    assert_eq!(w.vergil.echoes_waiting(), 0, "each its own mark used up");
    assert_eq!(w.count("SELECT count(*) FROM actions"), ledger, "never on the ledger again");
    assert_eq!(w.count("SELECT count(*) FROM standing"), 0, "nobody kept off every server");
    assert_eq!(w.count("SELECT count(*) FROM mutes"), 0, "no mute of Huragok's to follow them");
    for server in [ALPHA, BRAVO] {
        for word in ["kick", "pardon", "mute"] {
            assert!(w.sent_word(server, word).is_empty(), "{:?}", w.sent_to(server));
        }
    }
    // Without its mark, the same kick is the console's own, taken in for every server: what the echo spares a rule's
    w.event(ALPHA, "kick", json!({"id": bravo, "name": "John Halo", "by": "RCON", "reason": "spam", "seconds": 600}));
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'kick' AND source = 'console'"), 1);
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'kick'"), 1);
}

#[test]
fn a_rules_act_never_marks_a_request_done_and_is_nobodys_decision_to_lift() {
    let w = World::new();
    let book = Book::new(w.db.conn());
    let bravo = id('b');
    let key = book.player_key(&bravo, "Bravo", w.now()).unwrap();
    // A request confirmed counts as done once its command left its mark; a rule acting on them meanwhile is no mark
    let marks = book.marks().unwrap();
    rule_act(&w, ALPHA, &bravo, "Bravo", "kick", None, "removed by rule “Not the real John Halo”: change your name");
    rule_act(&w, ALPHA, &bravo, "Bravo", "mute", Some(600), "muted by rule “Language”: mind your words");
    assert_eq!(book.marked_since(key, marks).unwrap(), (Vec::new(), 0));
    // Lifting takes the rank of whoever gave it: a rule gave nothing in force, so it's nobody's
    assert_eq!(book.latest_giver(key, "kick").unwrap(), None);
    assert_eq!(book.latest_giver(key, "mute").unwrap(), None);
    // A moderator's kick is both, and stays the latest decision with a rule's kick after it
    let staff = book
        .record(&NewAction {
            time: w.now(),
            kind: "kick".to_owned(),
            player: Some(key),
            by_name: "Mod".to_owned(),
            by_rank: Some("moderator".to_owned()),
            source: "command".to_owned(),
            ok: true,
            ..NewAction::default()
        })
        .unwrap();
    rule_act(&w, ALPHA, &bravo, "Bravo", "kick", None, "removed by rule “Not the real John Halo”: change your name");
    assert_eq!(book.marked_since(key, marks).unwrap(), (vec![staff], 0));
    assert_eq!(book.latest_giver(key, "kick").unwrap(), Some(("Mod".to_owned(), Some("moderator".to_owned()))));
}

#[test]
fn a_rules_mute_the_server_holds_is_never_lifted_for_an_older_mute_of_huragoks() {
    // The audit of 7 December 2026 (A6) takes a server's copy of a mute lifted while they were away off at their
    // return. The server keeps one mute a player: a rule's given since took that one's place, and runs out by itself
    let (mut w, alice) = admin_world();
    let (bravo, charlie) = (id('b'), id('c'));
    w.join(ALPHA, 5, "Charlie", &charlie);
    w.chat(ALPHA, &alice, "!mute bravo 1d spam");
    w.chat(ALPHA, &alice, "!mute charlie 1d spam");
    w.leave(ALPHA, 4);
    w.leave(ALPHA, 5);
    w.chat(ALPHA, &alice, "!unmute bravo");
    w.chat(ALPHA, &alice, "!unmute charlie");
    w.advance(60);
    w.join(ALPHA, 7, "Bravo", &bravo);
    w.join(ALPHA, 8, "Charlie", &charlie);
    // A rule mutes Bravo now he's back; Charlie's server kept the lifted mute
    w.advance(5);
    rule_act(&w, ALPHA, &bravo, "Bravo", "mute", Some(600), "muted by rule “Language”: mind your words");
    muted_there(&mut w, ALPHA, &bravo);
    muted_there(&mut w, ALPHA, &charlie);
    w.clear();
    w.refresh(ALPHA);
    let unmuted: Vec<String> = w.sent_word(ALPHA, "unmute").into_iter().map(|l| l.args[0].clone()).collect();
    assert_eq!(unmuted, std::slice::from_ref(&charlie), "the lifted one's copy taken off; the rule's left to run out");
    assert!(w.muted_on(ALPHA, &bravo));
    // Through a rejoin too: the server kept the rule's mute, and Huragok neither lifts it nor puts it back
    w.leave(ALPHA, 7);
    w.advance(10);
    w.join(ALPHA, 9, "Bravo", &bravo);
    muted_there(&mut w, ALPHA, &bravo);
    w.clear();
    w.refresh(ALPHA);
    assert!(w.sent_word(ALPHA, "unmute").is_empty() && w.sent_word(ALPHA, "mute").is_empty(), "{:?}", w.sent_to(ALPHA));
}

#[test]
fn a_rules_mute_is_never_put_back() {
    // Huragok puts its own mutes back where a server lost one (a restart, a rejoin); a rule's is only on the ledger
    let (mut w, alice) = admin_world();
    let (bravo, charlie) = (id('b'), id('c'));
    w.join(ALPHA, 5, "Charlie", &charlie);
    rule_act(&w, ALPHA, &bravo, "Bravo", "mute", Some(3600), "muted by rule “Language”: mind your words");
    w.chat(ALPHA, &alice, "!mute charlie 1h spam");
    w.leave(ALPHA, 4);
    w.leave(ALPHA, 5);
    w.advance(10);
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.join(ALPHA, 5, "Charlie", &charlie);
    w.advance(10);
    w.refresh(ALPHA);
    let muted: Vec<String> = w.sent_word(ALPHA, "mute").into_iter().map(|l| l.args[0].clone()).collect();
    assert_eq!(muted, [charlie], "a moderator's put back; the rule's never");
    assert!(!w.muted_on(ALPHA, &bravo));
    assert_eq!(w.count(&format!("SELECT count(*) FROM mutes m JOIN players p ON p.id = m.player WHERE p.player_id = '{bravo}'")), 0);
}

#[test]
fn whois_shows_a_rules_kick_and_mute_as_a_rules_never_as_staffs() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    rule_act(&w, ALPHA, &bravo, "Bravo", "kick", None, "removed by rule “Not the real John Halo”: change your name");
    w.advance(60);
    rule_act(&w, ALPHA, &bravo, "Bravo", "mute", Some(600), "muted by rule “Language”: mind your words");
    w.advance(60);
    w.chat(ALPHA, &alice, "!kick bravo 1h spam");
    w.clear();
    w.chat(ALPHA, &alice, "!whois bravo");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("kick by a rule: removed by rule “Not the real John Halo”: change your name"), "{told}");
    assert!(told.contains("mute by a rule: muted by rule “Language”: mind your words"), "{told}");
    assert!(told.contains("kick by Alice: spam"), "staff's as staff's: {told}");
    assert!(told.contains("1 kick, 1 rule kick, 1 rule mute"), "counted apart: {told}");
    assert!(!told.contains("by Vergil"), "never Huragok's own name, as if a person acted: {told}");
    assert!(!told.contains("Now: kicked by a rule") && !told.contains("muted by a rule ("), "nothing of a rule's is in force: {told}");
}
