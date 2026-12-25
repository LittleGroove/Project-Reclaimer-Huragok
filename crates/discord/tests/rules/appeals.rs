//! Appeals: what can be appealed, telling them how it went (or saying on the card that they couldn't be), a lift in
//! game deciding the card, the waits after a decision (whoever appealed waits, the player when it came with their
//! code), and a shortening that can't go through lifting nothing. The Python version's test_appeals.py,
//! test_appeals_again.py and test_audit_2026_11.py.

use discord::fake::{self, Fake};
use serde_json::Value;

use crate::world::*;

/// Bravo, banned by an admin from Discord and gone, with these settings over appeals being on.
fn banned(settings: &[(&str, &str)]) -> World {
    let mut all = vec![("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")];
    all.extend_from_slice(settings);
    let mut w = World::with(&all);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ada(&mut w, "ban", &format!("{} cheating", id('b')));
    w.leave(ALPHA, 4);
    w
}

/// Ada Admin runs a command from Discord.
fn ada(w: &mut World, word: &str, rest: &str) {
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, word, rest);
    w.settle_vergil();
}

/// Someone appeals what stands against Bravo, typing `who`: the card's ticket.
fn appeal(w: &mut World, member: &str, who: &str) -> i64 {
    let asked = w.fake.slash(member, "appeal", None, &[("who", who)]);
    let asked = w.interact(asked);
    let form = w.fake.answer_to(&asked).unwrap();
    assert_eq!(form["type"], 9, "the form: {}", w.fake.answer_text(&asked));
    let custom = form["data"]["custom_id"].as_str().unwrap().to_owned();
    let sent = w.fake.submit(member, &custom, &[("q0", "I got carried away"), ("q1", "It won't happen again")], None);
    w.interact(sent);
    w.advance(2);
    w.count("SELECT MAX(id) FROM tickets")
}

fn code(w: &World) -> String {
    let clock = w.clock();
    w.bot.appeal_code(&discord::Cx { db: w.db.conn(), clock }, &id('b')).unwrap()
}

fn dm_texts(w: &World) -> Vec<String> {
    w.fake.messages.iter().filter(|m| w.fake.dms.values().any(|c| *c == m.channel)).map(Fake::text_of).collect()
}

fn lines(w: &World, ticket: i64) -> String {
    let mut s = w.db.conn().prepare("SELECT text FROM ticket_lines WHERE ticket = ?1 ORDER BY rowid").unwrap();
    s.query_map([ticket], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>().join("\n")
}

fn press(w: &mut World, ticket: i64, who: &str, action: &str) -> Value {
    let card = w.card(ticket);
    let pressed = w.fake.press(who, &card.id, &format!("huragok:t:{ticket}:{action}"));
    w.interact(pressed)
}

/// Deny it from its card, with this answer to "can they appeal again?".
fn deny(w: &mut World, ticket: i64, again: &str) {
    press(w, ticket, fake::ADMIN, "deny");
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "not the first time"), ("again", again)], Some(&card.id));
    w.interact(sent);
    w.advance(3);
}

/// Whether this member's `/appeal` for this gets its form.
fn may_appeal(w: &mut World, member: &str, who: &str) -> (bool, String) {
    let asked = w.fake.slash(member, "appeal", None, &[("who", who)]);
    let asked = w.interact(asked);
    (w.fake.answer_to(&asked).unwrap()["type"] == 9, w.fake.answer_text(&asked))
}

#[test]
fn a_lift_in_game_decides_the_appeals_card_and_they_hear() {
    let mut w = banned(&[]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    assert_eq!(w.ticket(ticket).1, fake::STAFF);
    w.join(ALPHA, 5, "Ada", &id('a'));
    w.rank(&id('a'), "Ada", "admin");
    w.chat(ALPHA, &id('a'), &format!("!unban {}", id('b')));
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unban'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1, "decided by the lift in game");
    assert!(dm_texts(&w).iter().any(|t| t.contains("is lifted")), "they hear: {:?}", dm_texts(&w));
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::LOGS.to_owned()), "and the card's finished, out of where cards are worked on");
    w.nothing_refused();
}

#[test]
fn if_they_cant_be_told_the_card_says_so() {
    let mut w = banned(&[]);
    w.fake.dms_closed.insert(fake::PLAYER.to_owned());
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    press(&mut w, ticket, fake::ADMIN, "lift");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1);
    assert!(dm_texts(&w).is_empty());
    assert!(lines(&w, ticket).contains("They couldn't be told"), "{}", lines(&w, ticket));
}

#[test]
fn telling_them_how_it_went_can_be_off() {
    let mut w = banned(&[("appeals.tell_outcome", "\"no\"")]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    press(&mut w, ticket, fake::ADMIN, "lift");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1);
    assert_eq!(w.ticket(ticket).0, "closed");
    assert!(dm_texts(&w).is_empty(), "nobody's told: {:?}", dm_texts(&w));
    assert!(!w.fake.requests.iter().any(|(_, path)| path.contains("users/@me/channels")), "no DM channel even asked for");
}

#[test]
fn only_what_the_setting_says_can_be_appealed() {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ada(&mut w, "mute", &format!("{} 1d spam", id('b')));
    let (form, said) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(!form && said.contains("can't be appealed"), "a mute, and only bans are appealed by default: {said}");
    w.set("appeals.for", "[\"ban\", \"mute\"]");
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    let text = Fake::text_of(&w.card(ticket));
    assert!(text.contains("appeals the mute on **Bravo**"), "{text}");
    press(&mut w, ticket, fake::ADMIN, "lift");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unmute'"), 1, "lifting a mute is an unmute");
    assert!(w.sent.iter().any(|(_, line)| line.starts_with("unmute")), "{:?}", w.sent);
}

#[test]
fn with_the_code_its_the_player_who_waits() {
    let mut w = banned(&[]);
    let code = code(&w);
    let ticket = appeal(&mut w, fake::PLAYER, &code);
    deny(&mut w, ticket, "never");
    let (form, said) = may_appeal(&mut w, fake::PROBATION, &code);
    assert!(!form && said.contains("aren't taking any more"), "another account with the code is the player: {said}");
    let (form, said) = may_appeal(&mut w, fake::PROBATION, "Bravo");
    assert!(!form, "only the player has the code: what came with it is theirs, whoever asks: {said}");
}

#[test]
fn everyone_on_a_card_waits_as_their_own() {
    let mut w = banned(&[]);
    let ticket = appeal(&mut w, fake::PROBATION, "Bravo");
    let code = code(&w);
    let joined = appeal(&mut w, fake::PLAYER, &code);
    assert_eq!(joined, ticket, "the one with the code joins the card with only a name");
    deny(&mut w, ticket, "30");
    for member in [fake::PROBATION, fake::PLAYER, fake::MOD] {
        let (form, said) = may_appeal(&mut w, member, "Bravo");
        assert!(!form && said.contains("<t:"), "{member} waits: it came with the code, so it's the player's: {said}");
    }
    w.jump(31 * 86_400);
    let (form, _) = may_appeal(&mut w, fake::PROBATION, "Bravo");
    assert!(form, "until its time");
}

#[test]
fn leaving_the_form_as_it_comes_is_the_usual_wait() {
    let mut w = banned(&[]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    let opened = press(&mut w, ticket, fake::ADMIN, "deny");
    let form = w.fake.answer_to(&opened).unwrap();
    let menu = form["data"]["components"].as_array().unwrap().iter().find(|b| b["component"]["custom_id"] == "again").map(|b| b["component"].clone()).unwrap();
    let options = menu["options"].as_array().unwrap();
    let usual: Vec<&Value> = options.iter().filter(|o| o["default"] == true).collect();
    assert!(usual.len() == 1 && usual[0]["label"].as_str().unwrap().contains("the usual 7 days"), "{menu}");
    let values: Vec<&str> = options.iter().map(|o| o["value"].as_str().unwrap()).collect();
    assert!(values.contains(&"30") && values.contains(&"never") && !values.contains(&"7"), "the usual isn't there twice: {values:?}");
    // Sent as it came: the usual wait
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "no"), ("again", "usual")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    let again: Option<i64> = w.db.conn().query_row("SELECT again FROM appeals WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap();
    assert_eq!(again, None, "the usual wait is no wait of its own");
    let (form, said) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(!form && said.contains("<t:"), "{said}");
    let (form, said) = may_appeal(&mut w, fake::PROBATION, "Bravo");
    assert!(form, "only a name, under the usual wait: a stranger's appeal doesn't lock them out: {said}");
    w.jump(7 * 86_400 + 60);
    let (form, _) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(form, "seven days on");
}

#[test]
fn something_new_against_them_can_still_be_appealed() {
    let mut w = banned(&[("appeals.for", "[\"ban\", \"mute\"]")]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    deny(&mut w, ticket, "never");
    let (form, _) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(!form, "no more on this");
    w.jump(60);
    ada(&mut w, "mute", &format!("{} 1d spam", id('b')));
    w.advance(2);
    let (form, said) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(form, "something new against them: {said}");
}

#[test]
fn deciding_an_appeal_either_way_takes_the_rank_its_lift_does() {
    // The audit of 4 December 2026: Deny and "Let them appeal again" took only staff, so a probationary moderator could
    // deny a ban's appeal for good, which Lift and Shorten (the unban's rank, admin) never let them near
    let mut w = banned(&[]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    for below in [fake::PROBATION, fake::MOD] {
        let pressed = press(&mut w, ticket, below, "deny");
        assert!(w.fake.answer_text(&pressed).contains("That's for admins and up."), "{}", w.fake.answer_text(&pressed));
        // The form sent by hand all the same
        let card = w.card(ticket);
        let sent = w.fake.submit(below, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "no"), ("again", "never")], Some(&card.id));
        let sent = w.interact(sent);
        assert!(w.fake.answer_text(&sent).contains("That's for admins and up."), "{}", w.fake.answer_text(&sent));
    }
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome IS NOT NULL AND outcome != ''"), 0, "still undecided");
    deny(&mut w, ticket, "never");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'denied'"), 1, "an admin denies it");
    for below in [fake::PROBATION, fake::MOD] {
        let pressed = press(&mut w, ticket, below, "appealagain");
        assert!(w.fake.answer_text(&pressed).contains("That's for admins and up."), "{}", w.fake.answer_text(&pressed));
    }
    w.advance(3);
    let (form, _) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(!form, "still no more appeals on this");
    press(&mut w, ticket, fake::ADMIN, "appealagain");
    w.advance(3);
    let (form, said) = may_appeal(&mut w, fake::PLAYER, "Bravo");
    assert!(form, "an admin lets them again: {said}");
    w.nothing_refused();
}

/// A role that's an admin's (or a moderator's) on Alpha alone, and Sam, who has it.
fn scoped(rank: &str) -> Vec<(&'static str, String)> {
    vec![("ranks.scoped", format!("[{{\"role\": \"5201\", \"rank\": \"{rank}\", \"servers\": [\"Alpha\"]}}]"))]
}

fn sam(w: &mut World) {
    w.fake.members.insert("3555".into(), ("Sam Scoped".into(), vec!["5201".into()]));
}

#[test]
fn shortening_by_someone_admin_through_a_role_for_one_server_lifts_what_a_faculty_gave() {
    // Decided 2 December 2026 (D26): whoever may lift lifts, whoever gave it (it was the giver's rank)
    let roles = scoped("admin");
    let mut settings: Vec<(&str, &str)> = vec![("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true"), ("appeals.for", "[\"ban\", \"kick\"]")];
    settings.extend(roles.iter().map(|(k, v)| (*k, v.as_str())));
    let mut w = World::with(&settings);
    sam(&mut w);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 1, "Fran", &id('f'));
    w.rank(&id('f'), "Fran", "faculty");
    w.chat(ALPHA, &id('f'), "!kick Bravo 3d spawn killing");
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND duration = 259200"), 1, "a kick with a time");
    w.leave(ALPHA, 4);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    let opened = press(&mut w, ticket, "3555", "shorten");
    let card = w.card(ticket);
    let said = if w.fake.answer_to(&opened).unwrap()["type"] == 9 {
        let sent = w.fake.submit("3555", &format!("huragok:f:{ticket}:shorten"), &[("time", "12h"), ("why", "")], Some(&card.id));
        let sent = w.interact(sent);
        w.advance(3);
        w.fake.answer_text(&sent)
    } else {
        w.fake.answer_text(&opened)
    };
    assert!(!said.contains("lifting it takes"), "not refused for who gave it: {said}");
    assert!(w.count("SELECT COUNT(*) FROM actions WHERE kind IN ('unban', 'pardon') AND ok = 1") >= 1, "lifted: {said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND duration = 43200"), 1, "and the shorter kick given: {said}");
}

#[test]
fn a_moderator_through_a_role_for_one_server_confirms_a_kick_off_every_server_from_its_card() {
    let roles = scoped("moderator");
    let mut settings: Vec<(&str, &str)> = vec![("commands.enabled", "true"), ("feed.requests.enabled", "true"), ("channels.reports", "\"4001\"")];
    settings.extend(roles.iter().map(|(k, v)| (*k, v.as_str())));
    let mut w = World::with(&settings);
    sam(&mut w);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let value = id('b');
    let asked = w.fake.slash(fake::PROBATION, "kick", None, &[("player", &value), ("time", "1h"), ("reason", "spam")]);
    let asked = w.interact(asked);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 1, "a request: {}", w.fake.answer_text(&asked));
    let request: i64 = w.count("SELECT MAX(id) FROM tickets");
    let confirm = press(&mut w, request, "3555", "confirm");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND duration = 3600 AND by_member = '3555'"), 1, "a rank on one server is a rank on all of them (C2): {}", w.fake.answer_text(&confirm));
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 0);
}

#[test]
fn a_mute_shortened_is_a_mute_with_a_time() {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true"), ("appeals.for", "[\"mute\"]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ada(&mut w, "mute", &format!("{} 30d spam", id('b')));
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    press(&mut w, ticket, fake::ADMIN, "shorten");
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:shorten"), &[("time", "1h"), ("why", "")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unmute'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'mute' AND duration = 3600"), 1, "muted an hour from now");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind IN ('ban', 'kick')"), 0, "never kicked for it");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'shortened'"), 1);
}

#[test]
fn a_setting_puts_the_code_in_the_bans_message_and_the_record_keeps_the_reason_alone() {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("appeals.in_reason", "\"Appeal: /appeal {code}\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let ban = |w: &mut World, rest: &str| {
        let clock = w.clock();
        let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
        let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
        w.vergil.discord(&cx, &ada, "ban", rest);
        w.settle_vergil();
    };
    ban(&mut w, &format!("{} cheating", id('b')));
    let code: String = w.db.conn().query_row("SELECT code FROM appeal_codes", [], |r| r.get(0)).unwrap();
    let sent = w.sent.iter().rev().find(|(_, line)| line.starts_with("ban ")).map(|(_, l)| l.clone()).unwrap();
    assert!(sent.contains(&format!("Appeal: /appeal {code}")) && sent.contains("cheating"), "{sent}");
    let reason: String = w.db.conn().query_row("SELECT reason FROM actions WHERE kind = 'ban'", [], |r| r.get(0)).unwrap();
    assert!(!reason.contains("Appeal"), "staff's record has the reason alone: {reason}");
    // The code is the one /appeal takes as proof it's them
    let appealed = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", &code)]);
    let appealed = w.interact(appealed);
    assert_eq!(w.fake.answer_to(&appealed).unwrap()["type"], 9, "its form opens: {}", w.fake.answer_text(&appealed));
    // A timed kick isn't appealed here (appeals.for is bans alone): nothing added
    w.join(ALPHA, 5, "Charlie", &id('c'));
    ban(&mut w, &format!("{} 2h spam", id('c')));
    let sent = w.sent.iter().rev().find(|(_, line)| line.starts_with("ban ")).map(|(_, l)| l.clone()).unwrap();
    assert!(sent.contains("cccccccc") && !sent.contains("Appeal"), "{sent}");
    // With appeals off, nothing either
    w.set("appeals.enabled", "false");
    w.join(ALPHA, 6, "Delta", &id('d'));
    ban(&mut w, &format!("{} cheating", id('d')));
    let sent = w.sent.iter().rev().find(|(_, line)| line.starts_with("ban ")).map(|(_, l)| l.clone()).unwrap();
    assert!(sent.contains("dddddddd") && !sent.contains("Appeal"), "{sent}");
}

/// An appeal's form is checked again as it's sent: "with the code" counts only when that member gave /appeal the
/// code, what's appealed is what stands now, and appeals switched off, code-only appeals, a "no more" and nothing left
/// to appeal hold for a form made up by hand as for /appeal (audit 2026-12-07, C16).
#[test]
fn an_appeals_form_is_checked_again_as_its_sent() {
    let sent = |w: &mut World, member: &str, custom: &str| -> String {
        let sent = w.fake.submit(member, custom, &[("q0", "let me back")], None);
        let sent = w.interact(sent);
        w.advance(2);
        w.fake.answer_text(&sent)
    };
    let forged = format!("huragok:appeal:{}:ban:1", id('b'));
    // Code-only appeals: a form saying "with the code" that nobody gave the code for is refused
    let mut w = banned(&[("appeals.code_only", "true")]);
    let said = sent(&mut w, fake::PLAYER, &forged);
    assert!(said.contains("needs the code"), "{said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals"), 0);
    // Given the code through /appeal, the same form goes, proved
    let code = code(&w);
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", &code)]);
    w.interact(asked);
    sent(&mut w, fake::PLAYER, &forged);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE proved = 1"), 1);
    // A "no more" holds whoever it holds, whatever a form says
    let mut w = banned(&[]);
    let ticket = appeal(&mut w, fake::PLAYER, "Bravo");
    deny(&mut w, ticket, "never");
    let said = sent(&mut w, fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')));
    assert!(said.contains("aren't taking any more"), "{said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals"), 1, "nothing more");
    // Nothing stands against them: nothing to appeal, whatever the form names
    let mut w = banned(&[]);
    ada(&mut w, "unban", &id('b'));
    let said = sent(&mut w, fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')));
    assert!(said.contains("Nothing that can be appealed"), "{said}");
    // Appeals switched off while it was written
    let mut w = banned(&[]);
    w.set("appeals.enabled", "false");
    let said = sent(&mut w, fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')));
    assert!(said.contains("aren't switched on"), "{said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals"), 0);
}
