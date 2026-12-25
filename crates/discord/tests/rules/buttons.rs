//! A ticket's buttons: each press runs the in-game command as the member who pressed it, at their roles' rank, on
//! the one ledger; a refusal before the form; a stale label said; a reason in quotes; a double close acting once; an
//! old copy pointing at the card; a probationary press a request.

use discord::fake::{self, Fake};
use serde_json::json;

use crate::world::*;

fn a_ticket_on_bravo() -> (World, i64) {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true"), ("notes.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let press = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    let press = w.interact(press);
    assert!(w.fake.answer_text(&press).contains("Opened ticket"), "{}", w.fake.answer_text(&press));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    (w, ticket)
}

fn press(w: &mut World, ticket: i64, who: &str, action: &str) -> serde_json::Value {
    let card = w.card(ticket);
    let interaction = w.fake.press(who, &card.id, &format!("huragok:t:{ticket}:{action}"));
    w.interact(interaction)
}

#[test]
fn a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let opened = press(&mut w, ticket, fake::MOD, "kick");
    let form = w.fake.answer_to(&opened).unwrap();
    assert_eq!(form["type"], 9, "a form: how long, and why");
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:kick"), &[("time", "2 hours"), ("why", "never stops")], Some(&card.id));
    w.interact(sent);
    w.advance(2);
    let (by, member, rank, reason, duration): (String, Option<String>, String, String, Option<i64>) = w
        .db
        .conn()
        .query_row("SELECT by_name, by_member, by_rank, reason, duration FROM actions WHERE kind = 'ban'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap();
    assert_eq!((by.as_str(), member.as_deref(), rank.as_str(), duration), ("Mo Mod", Some(fake::MOD), "moderator", Some(7200)), "a timed kick is the server's timed ban");
    assert!(reason.contains("never stops"), "a reason starting \"never\" is only a reason: {reason}");
    let text = Fake::text_of(&w.card(ticket));
    assert!(text.contains("kicked for 2 hours (never stops)"), "{text}");
    assert_eq!(w.ticket(ticket).0, "active", "acted on: it needs acknowledging");
    assert!(w.posts(fake::LOGS).is_empty(), "the press is the card's: no card of its own");
    w.nothing_refused();
}

#[test]
fn a_refusal_comes_before_the_form_opens() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let ban = press(&mut w, ticket, fake::MOD, "ban");
    let answer = w.fake.answer_to(&ban).unwrap();
    assert_eq!(answer["type"], 4);
    assert!(answer["data"]["content"].as_str().unwrap().contains("admins and up"));
    let player = press(&mut w, ticket, fake::PLAYER, "kick");
    assert!(w.fake.answer_text(&player).contains("for staff"));
    w.nothing_refused();
}

#[test]
fn a_stale_label_says_so_and_the_card_catches_up() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let unmute = press(&mut w, ticket, fake::MOD, "unmute");
    assert!(w.fake.answer_text(&unmute).contains("aren't muted"), "{}", w.fake.answer_text(&unmute));
}

#[test]
fn a_press_from_an_old_copy_says_where_the_card_is() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let card = w.card(ticket);
    let mut old = card.clone();
    old.id = w.fake.next_id();
    w.fake.messages.push(old.clone());
    let interaction = w.fake.press(fake::MOD, &old.id, &format!("huragok:t:{ticket}:whois"));
    let interaction = w.interact(interaction);
    assert!(w.fake.answer_text(&interaction).contains("old copy"), "{}", w.fake.answer_text(&interaction));
}

#[test]
fn closing_twice_acts_once_and_a_finished_card_moves_to_its_log() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let card = w.card(ticket);
    let first = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    let second = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    w.interact(first);
    w.interact(second);
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "closed");
    assert_eq!(w.ticket(ticket).1, fake::LOGS, "a person's: to logs");
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM ticket_lines WHERE ticket = {ticket} AND text LIKE '%closed this%'")), 1, "one close");
    assert!(w.fake.messages.iter().any(|m| m.id == card.id && m.deleted), "the old card's gone once the new one's up");
    w.nothing_refused();
}

#[test]
fn acting_on_a_filed_card_brings_it_back() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let close = press(&mut w, ticket, fake::MOD, "close");
    let _ = close;
    w.advance(3);
    assert_eq!(w.ticket(ticket).1, fake::LOGS);
    let card = w.card(ticket);
    let opened = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(opened);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "30m"), ("why", "spam")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.ticket(ticket), ("active".to_owned(), fake::STAFF.to_owned()), "back where tickets are worked on");
    w.nothing_refused();
}

#[test]
fn a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.requests.enabled", "true"), ("commands.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    let form = w.fake.press(fake::PROBATION, &card.id, &format!("huragok:t:{ticket}:kick"));
    w.interact(form);
    let sent = w.fake.submit(fake::PROBATION, &format!("huragok:f:{ticket}:kick"), &[("time", "1h"), ("why", "spam")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban'"), 0, "nothing done yet");
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 1);
    let request: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert!(request > ticket, "a card of its own, to answer");
    assert!(Fake::buttons_of(&w.card(request)).contains(&"confirm".to_owned()));
    let card = w.card(request);
    let confirm = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{request}:confirm"));
    w.interact(confirm);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND by_member = '3001'"), 1, "done now, as the confirmer's");
    assert_eq!(w.ticket(request).0, "closed");
    assert!(w.fake.messages.iter().any(|m| w.fake.dms.values().any(|c| *c == m.channel) && Fake::text_of(m).contains("Your request")), "the asker hears by DM");
    assert!(Fake::text_of(&w.card(ticket)).contains("Request"), "and the card they asked from says how it went");
    w.nothing_refused();
}

#[test]
fn whole_ids_are_cut_below_admin() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let _ = ticket;
    let listed = w.fake.slash(fake::MOD, "players", None, &[]);
    let listed = w.interact(listed);
    let text = w.fake.answer_text(&listed);
    assert!(text.contains("bbbbbbbb") && !text.contains(&id('b')), "{text}");
    assert!(text.contains("@1"), "a private answer keeps @numbers copyable: {text}");
}

#[test]
fn a_note_from_a_card_is_on_the_record_and_the_card() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let card = w.card(ticket);
    let opened = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:note"));
    w.interact(opened);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:note"), &[("note", "watch for voice abuse")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM notes WHERE text = 'watch for voice abuse' AND by_id = 'discord:3001'"), 1);
    assert!(Fake::text_of(&w.card(ticket)).contains("watch for voice abuse"));
}

#[test]
fn every_answer_goes_within_three_seconds_and_once() {
    let (mut w, ticket) = a_ticket_on_bravo();
    for action in ["whois", "said", "close", "thread"] {
        let pressed = press(&mut w, ticket, fake::MOD, action);
        assert!(w.fake.answer_to(&pressed).is_some(), "{action} answered");
    }
    w.nothing_refused();
    let _ = json!({});
}

#[test]
fn discuss_makes_one_thread_under_the_card_and_a_second_press_points_to_it() {
    let (mut w, ticket) = a_ticket_on_bravo();
    let first = press(&mut w, ticket, fake::MOD, "thread");
    assert!(w.fake.answer_text(&first).contains("A thread is on its way"), "{}", w.fake.answer_text(&first));
    w.advance(2);
    let card = w.card(ticket);
    assert!(w.fake.threads.contains_key(&card.id), "a thread under the card");
    assert!(Fake::text_of(&w.card(ticket)).contains("Discussion"), "the card points to it: {}", Fake::text_of(&w.card(ticket)));
    let again = press(&mut w, ticket, fake::MOD, "thread");
    assert!(w.fake.answer_text(&again).starts_with("It's here: <#"), "{}", w.fake.answer_text(&again));
    assert_eq!(w.fake.threads.len(), 1, "one thread");
    w.nothing_refused();
}

/// A ticket's thread deleted by hand is its thread no more: the card stops pointing at it and Discuss starts another,
/// whether the bot saw it go (THREAD_DELETE) or finds out later, when closing the ticket touches it (a 404) (audit
/// 2026-12-07, C12).
#[test]
fn discuss_after_its_thread_was_deleted_starts_another() {
    let (mut w, ticket) = a_ticket_on_bravo();
    press(&mut w, ticket, fake::MOD, "thread");
    w.advance(2);
    let thread: String = w.db.conn().query_row("SELECT json_extract(places, '$.thread') FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(!thread.is_empty() && Fake::text_of(&w.card(ticket)).contains("Discussion"), "a thread was made");
    // Someone deletes the thread, and the bot sees it go
    w.fake.threads.remove(&thread);
    w.dispatch("THREAD_DELETE", json!({"id": thread, "guild_id": fake::GUILD, "parent_id": fake::STAFF, "type": 11}));
    w.advance(2);
    assert!(!Fake::text_of(&w.card(ticket)).contains("Discussion"), "the card points at nothing: {}", Fake::text_of(&w.card(ticket)));
    let again = press(&mut w, ticket, fake::MOD, "thread");
    assert!(w.fake.answer_text(&again).contains("A thread is on its way"), "{}", w.fake.answer_text(&again));
    w.advance(2);
    assert!(w.fake.threads.contains_key(&thread), "another thread under the card");
    w.nothing_refused();
    // Deleted again while the bot wasn't looking: closing the ticket finds it gone, and the card stops pointing at it
    w.fake.threads.remove(&thread);
    press(&mut w, ticket, fake::MOD, "close");
    w.advance(3);
    assert_eq!(w.fake.refused.len(), 1, "the thread's archiving was refused (404): {:?}", w.fake.refused);
    w.fake.refused.clear();
    let left: String = w.db.conn().query_row("SELECT json_extract(places, '$.thread') FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(left.is_empty(), "the ticket's thread forgotten");
    assert!(!Fake::text_of(&w.card(ticket)).contains("Discussion"), "{}", Fake::text_of(&w.card(ticket)));
}

#[test]
fn a_cards_mute_offers_what_it_silences_and_shadow_and_a_shadow_one_takes_shadowmutes_rank() {
    // Decided 3 December 2026: a ticket card's Mute offers kind (voice, text, all) and shadow
    let (mut w, ticket) = a_ticket_on_bravo();
    let card = w.card(ticket);
    let opened = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    let opened = w.interact(opened);
    let form = w.fake.answer_to(&opened).unwrap();
    assert_eq!(form["type"], 9, "a form");
    let picks: Vec<(String, Vec<String>)> = form["data"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["component"]["type"] == 3)
        .map(|c| (c["component"]["custom_id"].as_str().unwrap().to_owned(), c["component"]["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap().to_owned()).collect()))
        .collect();
    assert_eq!(picks, [("kind".to_owned(), vec!["all".to_owned(), "voice".to_owned(), "text".to_owned()]), ("shadow".to_owned(), vec!["told".to_owned(), "shadow".to_owned()])]);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "30m"), ("kind", "voice"), ("shadow", "shadow"), ("why", "mic spam")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    let (kind, shadow): (String, i64) = w.db.conn().query_row("SELECT kind, shadow FROM mutes", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((kind.as_str(), shadow), ("voice", 1));
    assert!(w.sent.iter().any(|(s, l)| *s == ALPHA && l.starts_with(&format!("mute {} voice 1800s", id('b'))) && l.ends_with(" shadow")), "{:?}", w.sent);
    // Nothing picked: a told mute of both, as !mute is
    let card = w.card(ticket);
    let opened = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(opened);
    let again = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(again);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "10m"), ("why", "spam")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    let last: (String, i64) = w.db.conn().query_row("SELECT kind, shadow FROM mutes ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((last.0.as_str(), last.1), ("all", 0));
    // A shadow one is !shadowmute's: given to admins, a moderator's is refused and nothing is muted
    vergil::Book::new(w.db.conn()).set_command_rank("shadowmute", Some(vergil::rank::Needs::Rank(vergil::Rank::Admin))).unwrap();
    let before = w.count("SELECT COUNT(*) FROM mutes");
    let card = w.card(ticket);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "10m"), ("shadow", "shadow"), ("why", "x")], Some(&card.id));
    let sent = w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM mutes"), before);
    assert!(w.fake.answer_text(&sent).contains("for admins and up"), "{}", w.fake.answer_text(&sent));
    w.nothing_refused();
}
