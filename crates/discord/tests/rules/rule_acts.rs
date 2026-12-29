//! An event rule's kick or mute in Discord (the host, 26 December 2026; `design/event-rules-next.md`, "Logged, but
//! moderation takes no extra action"): shown where moderation is shown (the staff's log, a server's feed channel, a
//! ticket's record, `/case`), said as a rule's and never worded as staff's; and deciding nothing (no report upheld, no
//! appeal decided or opened again, no "back after a kick", no staff press held up). The rows are written as the rule
//! steps write them: source `rule`, Huragok's own name, no rank, the reason whole.

use discord::fake::{self, Fake};
use serde_json::Value;
use vergil::book::NewAction;
use vergil::{Book, Does, Step, WordRule};

use crate::world::*;

const KICKED: &str = "removed by rule “Not the real John Halo”: change your name";
const MUTED: &str = "muted by rule “Language”: mind your words";

/// A rule's row on Alpha, as a rule's step writes it: one server's, by Huragok's own name, with no rank.
fn rule_row(w: &World) -> NewAction {
    NewAction {
        time: w.now(),
        server: Some(ALPHA),
        on_server: Some(ALPHA),
        reach: "one",
        by_name: w.vergil.settings().name.clone(),
        source: "rule".to_owned(),
        ok: true,
        ..NewAction::default()
    }
}

/// A rule's act on a player, on the ledger.
fn rule_act(w: &World, player: &str, name: &str, kind: &str, duration: Option<i64>, reason: &str) -> i64 {
    let book = Book::new(w.db.conn());
    let key = book.player_key(player, name, w.now()).unwrap();
    book.record(&NewAction { kind: kind.to_owned(), player: Some(key), reason: reason.to_owned(), duration, ..rule_row(w) }).unwrap()
}

/// Moderation and reports reaching their channels, the commands on.
fn moderating() -> World {
    World::with(&[
        ("feed.moderation.enabled", "true"),
        ("feed.vergil.enabled", "true"),
        ("commands.enabled", "true"),
        ("reports.enabled", "true"),
        ("channels.reports", "\"4001\""),
        ("reports.reporter_cooldown_seconds", "0"),
    ])
}

/// Appeals taken (bans and mutes) into the staff channel, the commands on.
fn appealing() -> World {
    World::with(&[("appeals.enabled", "true"), ("appeals.for", "[\"ban\", \"mute\"]"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")])
}

/// Ada Admin runs a command from Discord.
fn ada(w: &mut World, word: &str, rest: &str) {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, word, rest);
    w.settle_vergil();
}

/// Bravo's appeal sent by the player, about `about`: its ticket.
fn appeal(w: &mut World, about: &str) -> i64 {
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    w.interact(asked);
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:{about}:0", id('b')), &[("q0", "I got carried away")], None);
    w.interact(sent);
    w.advance(2);
    w.count("SELECT MAX(id) FROM tickets WHERE kind = 'appeals-made'")
}

/// Whether the player's `/appeal` for Bravo gets its form.
fn may_appeal(w: &mut World) -> (bool, String) {
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let asked = w.interact(asked);
    (w.fake.answer_to(&asked).unwrap()["type"] == 9, w.fake.answer_text(&asked))
}

fn press(w: &mut World, ticket: i64, who: &str, action: &str) -> Value {
    let card = w.card(ticket);
    let pressed = w.fake.press(who, &card.id, &format!("huragok:t:{ticket}:{action}"));
    w.interact(pressed)
}

#[test]
fn a_rules_kick_and_mute_are_in_the_staffs_log_and_the_servers_feed_said_as_a_rules() {
    let mut w = World::with(&[("feed.moderation.enabled", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    w.join(ALPHA, 4, "John Halo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    rule_act(&w, &id('b'), "John Halo", "kick", None, KICKED);
    rule_act(&w, &id('c'), "Charlie", "mute", Some(600), MUTED);
    // A rule's move and shuffle, as `rule_ledger` writes them already
    rule_act(&w, &id('c'), "Charlie", "team", None, "to blue team (rule: Even teams)");
    let shuffle = NewAction { player: None, kind: "shuffle".to_owned(), reason: "rule: Even teams".to_owned(), ..rule_row(&w) };
    Book::new(w.db.conn()).record(&shuffle).unwrap();
    w.advance(8);
    let feed = w.posts(fake::FEED).join("\n");
    assert!(feed.contains(&format!("John Halo {KICKED}")), "{feed}");
    assert!(feed.contains(&format!("Charlie {MUTED} (for 10 minutes)")), "{feed}");
    assert!(feed.contains("A rule moved Charlie to blue team (rule: Even teams)") && feed.contains("A rule shuffled the teams (rule: Even teams)"), "{feed}");
    let logs = w.posts(fake::LOGS).join("\n");
    assert!(logs.contains(KICKED) && logs.contains(MUTED), "on the staff's record: {logs}");
    assert!(logs.contains("Kick by a rule") && logs.contains("Mute by a rule"), "{logs}");
    for text in [&feed, &logs] {
        assert!(!text.contains("Vergil kicked") && !text.contains("Vergil muted"), "never worded as if someone acted: {text}");
    }
    // Filed as Huragok's own: no incident a member of staff's act joins, nothing to close
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind LIKE 'moderation-%' AND owner = 'people'"), 0);
    w.nothing_refused();
}

#[test]
fn a_rules_kick_never_upholds_a_report_and_is_never_taken_for_staffs_act_on_it() {
    let mut w = moderating();
    w.join(ALPHA, 2, "Mod", &id('e'));
    w.rank(&id('e'), "Mod", "moderator");
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice");
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    rule_act(&w, &id('c'), "Alice", "kick", None, KICKED);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports WHERE upheld = 1"), 0, "a rule's kick is no staff dealing with them");
    assert!(!Fake::text_of(&w.card(ticket)).contains("kicked them"), "{}", Fake::text_of(&w.card(ticket)));
    // A moderator's mute is, though a rule's kick comes right after it, before the bot looks
    w.chat(ALPHA, &id('e'), "!mute Alice 10m spam");
    rule_act(&w, &id('c'), "Alice", "kick", None, KICKED);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports WHERE upheld = 1"), 1);
    let card = Fake::text_of(&w.card(ticket));
    assert!(card.contains("Mod muted them") && !card.contains("kicked them"), "{card}");
    w.nothing_refused();
}

#[test]
fn a_lift_in_game_decides_an_appeal_though_a_rule_acts_on_them_right_after() {
    let mut w = appealing();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ada(&mut w, "ban", &format!("{} cheating", id('b')));
    w.leave(ALPHA, 4);
    let ticket = appeal(&mut w, "ban");
    w.join(ALPHA, 5, "Ada", &id('a'));
    w.rank(&id('a'), "Ada", "admin");
    w.chat(ALPHA, &id('a'), &format!("!unban {}", id('b')));
    // Back at once, and a rule kicks them, before the bot looks
    rule_act(&w, &id('b'), "Bravo", "kick", None, KICKED);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1, "decided by the lift, never hidden by the rule's kick after it");
    assert_eq!(w.ticket(ticket).0, "closed");
    w.nothing_refused();
}

#[test]
fn a_rules_act_is_nothing_new_against_them_to_appeal_again() {
    let mut w = appealing();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ada(&mut w, "ban", &format!("{} cheating", id('b')));
    w.leave(ALPHA, 4);
    let ticket = appeal(&mut w, "ban");
    press(&mut w, ticket, fake::ADMIN, "deny");
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "no"), ("again", "never")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert!(!may_appeal(&mut w).0, "no more on this");
    w.jump(60);
    rule_act(&w, &id('b'), "Bravo", "mute", Some(600), MUTED);
    w.advance(2);
    let (form, said) = may_appeal(&mut w);
    assert!(!form, "a rule's mute is nothing new against them (nothing of it is in force): {said}");
    // A moderator's mute is
    ada(&mut w, "mute", &format!("{} 1d spam", id('b')));
    w.advance(2);
    let (form, said) = may_appeal(&mut w);
    assert!(form, "{said}");
}

#[test]
fn an_appeal_is_never_about_a_rules_mute_and_lifting_vergils_still_takes_its_strike_off() {
    let mut w = appealing();
    let rule = WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Mute(3600))]);
    Book::new(w.db.conn()).save_rule(&rule).unwrap();
    let clock = w.clock();
    w.vergil.reload(&vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles });
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "you badword");
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes WHERE pardoned IS NULL"), 1, "Vergil's strike, and its mute");
    // A rule's mute on the ledger after it, however it came about
    w.jump(60);
    rule_act(&w, &id('b'), "Bravo", "mute", Some(600), MUTED);
    w.advance(2);
    let ticket = appeal(&mut w, "mute");
    let card = Fake::text_of(&w.card(ticket));
    assert!(!card.contains("muted by rule"), "the case appealed is Vergil's mute, never the rule's: {card}");
    press(&mut w, ticket, fake::ADMIN, "lift");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1);
    let by: Option<String> = w.db.conn().query_row("SELECT pardoned_by FROM strikes", [], |r| r.get(0)).unwrap();
    assert!(by.is_some_and(|b| b.contains("Ada")), "the strike's off: what was appealed was Vergil's");
    w.nothing_refused();
}

#[test]
fn a_rules_kick_is_never_back_after_a_kick() {
    let mut w = World::with(&[("feed.watch.enabled", "true"), ("feed.watch.merge_seconds", "0")]);
    w.join(ALPHA, 4, "John Halo", &id('b'));
    rule_act(&w, &id('b'), "John Halo", "kick", None, KICKED);
    w.leave(ALPHA, 4);
    w.join(ALPHA, 6, "Delta", &id('d'));
    rule_act(&w, &id('d'), "Delta", "kick", Some(60), "removed by rule “Calm down”: take a minute");
    w.leave(ALPHA, 6);
    w.join(ALPHA, 5, "Charlie", &id('c'));
    ada(&mut w, "kick", &format!("{} 1m spam", id('c')));
    w.leave(ALPHA, 5);
    w.jump(2 * 60);
    w.join(ALPHA, 4, "John Halo", &id('b'));
    w.join(ALPHA, 6, "Delta", &id('d'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(2);
    let back: Vec<String> = w
        .db
        .conn()
        .prepare("SELECT p.player_id FROM tickets t JOIN players p ON p.id = t.player WHERE t.kind = 'watch-back-after-kick'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(back, [id('c')], "a moderator's kick is watched for; a rule's is never \"kicked lately\"");
    w.nothing_refused();
}

#[test]
fn a_rules_act_a_moment_ago_never_holds_up_a_staff_press() {
    let mut w = moderating();
    w.join(ALPHA, 3, "Alice", &id('c'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('c'))]);
    w.interact(opened);
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets");
    rule_act(&w, &id('c'), "Alice", "mute", Some(600), MUTED);
    w.advance(1);
    let pressed = press(&mut w, ticket, fake::ADMIN, "mute");
    assert_eq!(w.fake.answer_to(&pressed).unwrap()["type"], 9, "the mute's form at once: {}", w.fake.answer_text(&pressed));
    w.nothing_refused();
}

#[test]
fn a_tickets_record_and_case_say_a_rules_acts_are_a_rules() {
    let mut w = moderating();
    w.join(ALPHA, 3, "Alice", &id('c'));
    let case = rule_act(&w, &id('c'), "Alice", "kick", None, KICKED);
    w.advance(60);
    rule_act(&w, &id('c'), "Alice", "mute", Some(600), MUTED);
    w.advance(2);
    let asked = w.fake.slash(fake::MOD, "case", None, &[("number", &case.to_string())]);
    let asked = w.interact(asked);
    let said = w.fake.answer_text(&asked);
    assert!(said.contains("By a rule") && said.contains(KICKED), "{said}");
    assert!(!said.contains("Vergil"), "never Huragok's own name, as if a person acted: {said}");
    w.jump(60);
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('c'))]);
    w.interact(opened);
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'tickets-opened'");
    let card = Fake::text_of(&w.card(ticket));
    assert!(card.contains("1 rule kick") && card.contains("1 rule mute"), "counted apart, as a rule's: {card}");
    assert!(!card.contains("1 kick") && !card.contains("1 mute"), "never as staff's: {card}");
    w.nothing_refused();
}
