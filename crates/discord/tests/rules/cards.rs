//! Tickets and their cards: the buttons the settings name, touched by an action and never by looking, going stale or
//! staying put, a card that's its own thread, Discuss on a filed card, a kick on someone who's left, a call naming who
//! it's about, a request decided in game, a move lost on the way. The Python version's test_tickets.py and
//! test_cards_do_what_they_say.py.

use discord::fake::{self, Fake};
use serde_json::{Value, json};

use crate::world::*;

/// A word list Vergil strikes on: a mute for a day, then a kick for an hour.
fn a_word_list(w: &mut World) {
    w.db.conn().execute("INSERT INTO word_rules (id, name, words, position) VALUES (1, 'slurs', 'badword', 1)", []).unwrap();
    w.db.conn().execute("INSERT INTO word_rule_steps VALUES (1, 1, 'mute', 86400, NULL), (1, 2, 'kick', 3600, NULL)", []).unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.reload(&cx);
    w.settle_vergil();
}

/// Bravo on Alpha, struck by Vergil for a word he said: the strike's ticket.
fn struck(w: &mut World) -> i64 {
    a_word_list(w);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "you badword");
    w.advance(15);
    let ticket = w.count("SELECT COALESCE(MAX(id), 0) FROM tickets WHERE kind = 'vergil-strike'");
    assert!(ticket > 0, "a strike's card: {:?} {:?}", w.posts(fake::STAFF), w.logs);
    ticket
}

fn press(w: &mut World, ticket: i64, who: &str, action: &str) -> Value {
    let card = w.card(ticket);
    let interaction = w.fake.press(who, &card.id, &format!("huragok:t:{ticket}:{action}"));
    w.interact(interaction)
}

fn send(w: &mut World, ticket: i64, who: &str, action: &str, fields: &[(&str, &str)]) -> Value {
    let card = w.card(ticket);
    let sent = w.fake.submit(who, &format!("huragok:f:{ticket}:{action}"), fields, Some(&card.id));
    w.interact(sent)
}

/// A card's buttons by what they say.
fn labels(posted: &fake::Posted) -> Vec<String> {
    posted.body["components"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|row| row["components"].as_array().cloned().unwrap_or_default())
        .filter_map(|c| c["label"].as_str().map(str::to_owned))
        .collect()
}

fn colour(posted: &fake::Posted) -> u64 {
    posted.body["embeds"][0]["color"].as_u64().unwrap_or(0)
}

fn named(w: &World, name: &str) -> u64 {
    u64::from(discord::Settings::load(w.db.conn()).colour(name))
}

/// The text boxes of a form opened by a press.
fn boxes(w: &World, opened: &Value) -> Vec<Value> {
    let form = w.fake.answer_to(opened).unwrap_or_else(|| panic!("no answer to the press"));
    assert_eq!(form["type"], 9, "a form: {form}");
    form["data"]["components"].as_array().cloned().unwrap_or_default().into_iter().map(|label| label["component"].clone()).collect()
}

#[test]
fn a_strikes_card_has_the_buttons_the_settings_name_then_clear_strikes_discuss_and_acknowledge() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("tickets.buttons", "[\"said\", \"ban\"]")]);
    let ticket = struck(&mut w);
    let card = w.card(ticket);
    assert_eq!(card.channel, fake::STAFF);
    assert_eq!(labels(&card), ["Said", "Ban", "Clear strikes", "Discuss", "Acknowledge"], "a wrong strike can be taken back from its card");
    w.nothing_refused();
}

#[test]
fn acting_on_a_card_touches_it_and_looking_touches_nothing() {
    let mut w = World::with(&[("feed.vergil.enabled", "true")]);
    let ticket = struck(&mut w);
    let before = w.card(ticket).edits;
    let whois = press(&mut w, ticket, fake::MOD, "whois");
    w.advance(3);
    assert!(w.fake.answer_text(&whois).contains("Bravo"), "{}", w.fake.answer_text(&whois));
    assert_eq!(w.ticket(ticket).0, "open", "looking touches nothing");
    assert_eq!(w.card(ticket).edits, before, "and edits nothing");
    press(&mut w, ticket, fake::MOD, "kick");
    send(&mut w, ticket, fake::MOD, "kick", &[("time", "2h"), ("why", "spam")]);
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "active", "an action touches it");
    assert_eq!(colour(&w.card(ticket)), named(&w, "blurple"), "in the active colour");
    w.nothing_refused();
}

#[test]
fn stale_switched_off_never_files_a_card() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("tickets.stale_after_days", "0")]);
    let ticket = struck(&mut w);
    w.jump(800 * 86_400);
    w.advance(61);
    assert_eq!(w.ticket(ticket), ("open".to_owned(), fake::STAFF.to_owned()), "never means never");
}

#[test]
fn going_stale_stays_put_when_finished_cards_stay() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("tickets.when_closed", "\"stay\""), ("channels.huragok-logs", "\"4003\"")]);
    let ticket = struck(&mut w);
    let card = w.card(ticket);
    w.jump(8 * 86_400);
    w.advance(61);
    assert_eq!(w.ticket(ticket), ("stale".to_owned(), fake::STAFF.to_owned()));
    assert_eq!(w.card(ticket).id, card.id, "the same message, where it was");
    assert!(w.posts(fake::LOGS).is_empty(), "nothing in huragok-logs: {:?}", w.posts(fake::LOGS));
    assert_eq!(colour(&w.card(ticket)), named(&w, "slate"), "in the stale colour");
}

#[test]
fn a_problem_thats_over_stays_put_when_finished_cards_stay() {
    let mut w = World::with(&[("feed.alerts.enabled", "true"), ("tickets.when_closed", "\"stay\""), ("channels.huragok-logs", "\"4003\"")]);
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", json!({"why": "exit code 3"}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.up = vec![(ALPHA, true), (BRAVO, true)];
    w.server(ALPHA, "server.recovered", json!({}));
    w.advance(3);
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::ALERTS.to_owned()));
    assert_eq!(w.posts(fake::ALERTS).len(), 1, "one card, where it was");
    assert!(w.posts(fake::LOGS).is_empty(), "{:?}", w.posts(fake::LOGS));
}

#[test]
fn a_card_can_be_its_own_thread_locked_when_its_done_and_opened_again_when_its_acted_on() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("tickets.when_closed", "\"thread\""), ("channels.huragok-logs", "\"4003\"")]);
    let ticket = struck(&mut w);
    let card = w.card(ticket);
    assert!(w.fake.threads.contains_key(&card.id), "a thread under the card as it's posted");
    assert!(Fake::text_of(&card).contains(&format!("<#{}>", card.id)), "the card says where it is: {}", Fake::text_of(&card));
    press(&mut w, ticket, fake::MOD, "acknowledge");
    w.advance(3);
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::STAFF.to_owned()), "where it was");
    assert_eq!(w.fake.thread_edits.last(), Some(&(card.id.clone(), json!({"archived": true, "locked": true}))), "its thread archived and locked");
    assert!(w.posts(fake::LOGS).is_empty());
    press(&mut w, ticket, fake::MOD, "kick");
    send(&mut w, ticket, fake::MOD, "kick", &[("time", "2h"), ("why", "spam")]);
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "active");
    assert_eq!(w.fake.thread_edits.last(), Some(&(card.id.clone(), json!({"archived": false, "locked": false}))), "acting on it brings the thread back");
    w.nothing_refused();
}

#[test]
fn a_thread_it_cant_make_doesnt_stop_the_card() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("tickets.when_closed", "\"thread\"")]);
    w.fake.deny_in(fake::STAFF, 1 << 35, false);
    w.dispatch("CHANNEL_UPDATE", w.fake.channel(fake::STAFF));
    let ticket = struck(&mut w);
    let card = w.card(ticket);
    assert!(!w.fake.threads.contains_key(&card.id));
    // Refused a thread isn't refused the channel: the next card goes
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.chat(ALPHA, &id('c'), "badword");
    w.advance(15);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'vergil-strike'"), 2);
    let second = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'vergil-strike'");
    assert_eq!(w.card(second).channel, fake::STAFF);
}

#[test]
fn slash_ticket_gives_a_players_buttons_and_is_for_staff() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true"), ("notes.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    let opened = w.interact(opened);
    assert!(w.fake.answer_text(&opened).contains("Opened ticket"), "{}", w.fake.answer_text(&opened));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    assert_eq!(card.channel, fake::STAFF);
    assert_eq!(labels(&card), ["Mute", "Kick", "Ban", "Whois", "Add note", "Discuss", "Close"]);
    let player = w.fake.slash(fake::PLAYER, "ticket", None, &[("player", &id('b'))]);
    let player = w.interact(player);
    assert!(w.fake.answer_text(&player).contains("for staff"), "{}", w.fake.answer_text(&player));
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets"), 1);
    w.nothing_refused();
}

#[test]
fn a_kick_on_someone_whos_left_asks_for_a_time_up_front_and_without_one_needs_them_on() {
    let mut w = World::with(&[("feed.vergil.enabled", "true")]);
    let ticket = struck(&mut w);
    let on = press(&mut w, ticket, fake::MOD, "kick");
    let time = boxes(&w, &on)[0].clone();
    assert_eq!(time["custom_id"], "time");
    assert_eq!(time["required"], false, "while they're on, a plain kick will do");
    assert!(time["placeholder"].as_str().unwrap().contains("10m"), "{time}");
    w.leave(ALPHA, 4);
    w.advance(2);
    let gone = press(&mut w, ticket, fake::MOD, "kick");
    let time = boxes(&w, &gone)[0].clone();
    assert_eq!(time["required"], true, "they've left: a kick needs a time");
    assert!(time["placeholder"].as_str().unwrap().contains("left"), "{time}");
    let sent = send(&mut w, ticket, fake::MOD, "kick", &[("time", ""), ("why", "go")]);
    w.advance(2);
    assert!(w.fake.answer_text(&sent).contains("isn't on a server"), "{}", w.fake.answer_text(&sent));
    assert!(!w.sent.iter().any(|(_, line)| line.starts_with("kick ")), "nothing sent: {:?}", w.sent);
}

#[test]
fn every_forms_hint_fits_on_its_line() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("notes.enabled", "true"), ("tickets.buttons", "[\"mute\", \"kick\", \"ban\", \"warn\", \"strike\", \"note\"]")]);
    let ticket = struck(&mut w);
    let mut seen = 0;
    for (action, who) in [("kick", fake::MOD), ("ban", fake::ADMIN), ("warn", fake::MOD), ("strike", fake::MOD), ("note", fake::MOD), ("unmute", fake::MOD)] {
        let opened = press(&mut w, ticket, who, action);
        let Some(answer) = w.fake.answer_to(&opened) else { continue };
        if answer["type"] != 9 {
            continue;
        }
        for input in boxes(&w, &opened) {
            if let Some(hint) = input["placeholder"].as_str() {
                seen += 1;
                assert!(hint.chars().count() <= 36, "Discord cuts a hint at about 40 characters on a small window: {action}'s {hint:?}");
            }
        }
    }
    w.leave(ALPHA, 4);
    w.advance(2);
    let opened = press(&mut w, ticket, fake::MOD, "kick");
    for input in boxes(&w, &opened) {
        if let Some(hint) = input["placeholder"].as_str() {
            seen += 1;
            assert!(hint.chars().count() <= 36, "the kick's hint once they've left: {hint:?}");
        }
    }
    assert!(seen >= 5, "{seen}");
}

#[test]
fn discuss_on_a_filed_card_brings_it_back_and_starts_there() {
    let mut w = World::with(&[("feed.moderation.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "kick".into(), player: id('b'), time: None, reason: "spam".into(), how: Default::default() }, "Alice");
    w.settle_vergil();
    w.advance(3);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert_eq!(w.ticket(ticket), ("filed".to_owned(), fake::LOGS.to_owned()));
    let filed = w.card(ticket);
    let discuss = press(&mut w, ticket, fake::MOD, "thread");
    assert!(!w.fake.answer_text(&discuss).is_empty(), "answered");
    w.advance(3);
    let back = w.card(ticket);
    assert_eq!(back.channel, fake::STAFF, "back where tickets are worked on");
    assert_eq!(w.ticket(ticket).0, "active");
    assert!(w.fake.threads.contains_key(&back.id), "the thread starts there");
    assert!(!w.fake.threads.contains_key(&filed.id), "not on the copy in logs");
    assert!(w.fake.messages.iter().any(|m| m.id == filed.id && m.deleted), "and that copy's gone");
    w.nothing_refused();
}

#[test]
fn discuss_says_what_the_bot_is_missing() {
    let mut w = World::with(&[("feed.vergil.enabled", "true")]);
    let ticket = struck(&mut w);
    w.fake.deny_in(fake::STAFF, 1 << 35, false);
    w.dispatch("CHANNEL_UPDATE", w.fake.channel(fake::STAFF));
    let discuss = press(&mut w, ticket, fake::MOD, "thread");
    assert!(w.fake.answer_text(&discuss).contains("Create Public Threads"), "{}", w.fake.answer_text(&discuss));
    w.advance(3);
    assert!(w.fake.threads.is_empty());
    w.nothing_refused();
}

#[test]
fn a_lost_move_leaves_no_copy_behind() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("channels.huragok-logs", "\"4003\"")]);
    let ticket = struck(&mut w);
    let old = w.card(ticket).id;
    // A move whose new post never arrived: the old card still known about, as `replacing`
    let places = json!({"open_in": "staff", "log_in": "huragok-logs", "place": "huragok-logs", "channel": fake::LOGS, "message": "", "replacing": format!("{}:{old}", fake::STAFF), "thread": ""});
    w.db.conn().execute("UPDATE tickets SET places = ?2, touched = touched - 601 WHERE id = ?1", db::rusqlite::params![ticket, places.to_string()]).unwrap();
    w.jump(601);
    w.advance(61);
    assert!(w.fake.messages.iter().any(|m| m.id == old && m.deleted), "the old one's gone, however it was deleted");
    let (message, replacing): (String, String) = w
        .db
        .conn()
        .query_row("SELECT json_extract(places, '$.message'), json_extract(places, '$.replacing') FROM tickets WHERE id = ?1", [ticket], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert!(!message.is_empty() && replacing.is_empty(), "{message:?} {replacing:?}");
    assert_eq!(w.fake.in_channel(fake::LOGS).len(), 1, "one card, in its new place");
    assert!(w.fake.in_channel(fake::STAFF).is_empty());
}


#[test]
fn the_invite_asks_for_manage_threads_only_when_cards_are_threads() {
    fn asked(w: &mut World) -> u64 {
        let checked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
        let checked = w.interact(checked);
        let text = w.fake.answer_text(&checked);
        let at = text.find("permissions=").unwrap_or_else(|| panic!("an invite: {text}"));
        text[at + 12..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap()
    }
    const MANAGE_THREADS: u64 = 1 << 34;
    let mut w = World::new();
    assert_eq!(asked(&mut w) & MANAGE_THREADS, 0, "cards move: no thread of their own to lock");
    w.set("tickets.when_closed", "\"thread\"");
    assert_ne!(asked(&mut w) & MANAGE_THREADS, 0, "every card a thread, locked when it's done");
    w.set("tickets.when_closed", "\"move\"");
    assert_eq!(asked(&mut w) & MANAGE_THREADS, 0);
    w.db.conn().execute("INSERT INTO discord_kinds (kind, closes_to) VALUES ('vergil-strike', 'thread')", []).unwrap();
    w.advance(3);
    assert_ne!(asked(&mut w) & MANAGE_THREADS, 0, "one kind's cards are threads");
}

#[test]
fn a_moderators_own_strike_is_on_the_record_in_logs() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("feed.moderation.enabled", "true")]);
    a_word_list(&mut w);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Mo Mod", &id('d'));
    w.rank(&id('d'), "Mo Mod", "moderator");
    w.chat(ALPHA, &id('d'), "!strike Bravo slurs said it in voice");
    w.advance(15);
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes WHERE source != 'chat'"), 1, "{:?}", w.tells_to(&id('d')));
    assert!(w.posts(fake::STAFF).is_empty(), "a person's own doing, decided already: {:?}", w.posts(fake::STAFF));
    let logs = w.posts(fake::LOGS).join("\n");
    assert!(logs.contains("Bravo") && logs.contains("slurs"), "on the record: {logs}");
    assert!(logs.contains("said it in voice"), "what they wrote with it: {logs}");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE owner = 'people' AND player IS NOT NULL"), 1);
    w.nothing_refused();
}

#[test]
fn saying_who_a_call_is_about_gives_it_their_buttons() {
    let mut w = World::with(&[("feed.calls.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('a'), "!calladmin team killing");
    w.advance(3);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'calls-called'");
    let card = w.card(ticket);
    let menu = card.body["components"][0]["components"][0].clone();
    assert_eq!(menu["type"], 3, "who it's about, to pick: {}", card.body);
    let options: Vec<String> = menu["options"].as_array().unwrap().iter().map(|o| o["label"].as_str().unwrap().to_owned()).collect();
    assert_eq!(options, ["Alice aaaaaaaa (#3) [Alpha]", "Bravo bbbbbbbb (#4) [Alpha]"], "each by their tag, with their #number there");
    let picked = w.fake.pick(fake::MOD, &card.id, &format!("huragok:t:{ticket}:about"), &[&id('b')]);
    w.interact(picked);
    w.advance(3);
    let card = w.card(ticket);
    assert!(Fake::buttons_of(&card).contains(&"mute".to_owned()), "{:?}", Fake::buttons_of(&card));
    assert!(Fake::text_of(&card).contains("says this is about **Bravo** `bbbbbbbb`"), "who was picked, not a bare name: {}", Fake::text_of(&card));
    assert_eq!(w.db.conn().query_row("SELECT p.player_id FROM tickets t JOIN players p ON p.id = t.player WHERE t.id = ?1", [ticket], |r| r.get::<_, String>(0)).unwrap(), id('b'));
    w.nothing_refused();
}

#[test]
fn a_request_decided_in_game_closes_its_card_too() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.requests.enabled", "true"), ("commands.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    press(&mut w, ticket, fake::PROBATION, "kick");
    send(&mut w, ticket, fake::PROBATION, "kick", &[("time", "1h"), ("why", "spam")]);
    w.advance(3);
    let request: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert!(request > ticket && w.ticket(request).0 == "open", "the request's own card");
    w.join(ALPHA, 5, "Mo Mod", &id('d'));
    w.rank(&id('d'), "Mo Mod", "moderator");
    w.chat(ALPHA, &id('d'), "!deny 1 no");
    w.advance(3);
    assert_eq!(w.ticket(request), ("closed".to_owned(), fake::LOGS.to_owned()), "decided in game: its card's finished too");
    let text = Fake::text_of(&w.card(request));
    assert!(text.contains("Mo Mod") && text.contains("denied it: no"), "{text}");
    assert!(!Fake::buttons_of(&w.card(request)).contains(&"confirm".to_owned()), "nothing left to decide");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban'"), 0);
    w.nothing_refused();
}

#[test]
fn one_person_rejoining_after_a_kick_is_one_card() {
    let mut w = World::with(&[("feed.watch.enabled", "true"), ("feed.watch.merge_seconds", "0")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, "kick", &format!("{} 1m spam", id('b')));
    w.settle_vergil();
    w.leave(ALPHA, 4);
    w.jump(2 * 60);
    for _ in 0..3 {
        w.join(ALPHA, 4, "Bravo", &id('b'));
        w.advance(2);
        w.leave(ALPHA, 4);
        w.advance(2);
    }
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'watch-back-after-kick'"), 1, "{:?}", w.posts(fake::STAFF));
    let ticket = w.count("SELECT id FROM tickets WHERE kind = 'watch-back-after-kick'");
    assert!(w.count(&format!("SELECT COUNT(*) FROM ticket_lines WHERE ticket = {ticket}")) >= 2, "each rejoin a line on the one card");
    assert_eq!(w.fake.in_channel(fake::STAFF).len(), 1);
    w.nothing_refused();
}

#[test]
fn the_tickets_panel_has_all_of_it() {
    let mut w = World::new();
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    let page = w.fake.press_answer(fake::OWNER, "huragok:s:tickets", &[]);
    let page = w.interact(page);
    let panel = w.fake.answer_to(&page).unwrap();
    assert_eq!(panel["data"]["embeds"][0]["title"], "Tickets");
    let ids: Vec<String> = panel["data"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row["components"].as_array().cloned().unwrap_or_default())
        .filter_map(|c| c["custom_id"].as_str().map(str::to_owned))
        .collect();
    for wanted in ["huragok:s:tickets:set:tickets.when_closed", "huragok:s:tickets:toggle:tickets.threads", "huragok:s:tickets:ask:tickets.stale_after_days"] {
        assert!(ids.iter().any(|id| id == wanted), "{wanted}: {ids:?}");
    }
    // Who closes one is /ticket-close's row of the commands' ranks now (decided 3 December 2026), said here
    assert!(!ids.iter().any(|id| id.contains("close_rank")), "{ids:?}");
    let said = panel["data"]["embeds"][0]["description"].as_str().unwrap_or_default();
    assert!(said.contains("**Who can close one**: moderators and up (`/ticket-close` on the Commands page)"), "{said}");
    let when = w.fake.press_answer(fake::OWNER, "huragok:s:tickets:set:tickets.when_closed", &["thread"]);
    w.interact(when);
    assert_eq!(w.bot.settings().text("tickets.when_closed"), "thread");
    let ask = w.fake.press_answer(fake::OWNER, "huragok:s:tickets:ask:tickets.stale_after_days", &[]);
    let ask = w.interact(ask);
    assert_eq!(w.fake.answer_to(&ask).unwrap()["type"], 9, "how many days, asked");
    let sent = w.fake.submit(fake::OWNER, "huragok:s:tickets:answer:tickets.stale_after_days", &[("value", "14")], None);
    w.interact(sent);
    assert_eq!(w.bot.settings().number("tickets.stale_after_days"), 14.0);
    let stored: String = w.db.conn().query_row("SELECT value FROM settings WHERE scope = 'discord' AND key = 'tickets.stale_after_days'", [], |r| r.get(0)).unwrap();
    assert_eq!(stored.parse::<f64>().unwrap(), 14.0, "the row the GUI reads");
    w.nothing_refused();
}

#[test]
fn sign_in_failures_are_one_card_that_closes_itself() {
    let mut w = World::with(&[("feed.alerts.enabled", "true"), ("channels.huragok-logs", "\"4003\"")]);
    for _ in 0..3 {
        w.server(ALPHA, "rcon.auth_failed", json!({"why": "password refused: wrong password"}));
        w.advance(2);
    }
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-rcon-sign-in'"), 1, "one card, not one a refusal");
    let ticket = w.count("SELECT id FROM tickets WHERE kind = 'alerts-rcon-sign-in'");
    let problem: String = w.db.conn().query_row("SELECT problem FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert_eq!(problem, format!("rcon:{ALPHA}"));
    let alerts = w.posts(fake::ALERTS);
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].contains("can't sign in to this server's console: password refused"), "{alerts:?}");
    w.server(ALPHA, "rcon.connected", json!({}));
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "closed", "signed in: it's over");
    // Refused again later is a new incident
    w.server(ALPHA, "rcon.auth_failed", json!({"why": "wrong password"}));
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'alerts-rcon-sign-in'"), 2);
    w.nothing_refused();
}
