//! One incident, one card: the ledger and Vergil's tickets as cards, numbers never used twice, cards edited in place
//! and moved by posting anew, the refusal guard, the outbox's pace.

use discord::fake;
use serde_json::json;

use crate::world::*;

fn moderation_on() -> World {
    World::with(&[("feed.moderation.enabled", "true"), ("feed.vergil.enabled", "true")])
}

fn ask(w: &mut World, verb: &str, player: &str, time: Option<&str>, reason: &str) {
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: verb.into(), player: player.into(), time: time.map(str::to_owned), reason: reason.into(), how: Default::default() }, "Alice");
    w.settle_vergil();
}

#[test]
fn a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ask(&mut w, "kick", &id('b'), Some("1h"), "spam");
    w.advance(3);
    let card = w.last(fake::LOGS);
    let text = fake::Fake::text_of(&card);
    assert!(text.contains("Alice kicked **Bravo** `bbbbbbbb` [Alpha] for 1 hour (spam)"), "{text}");
    assert!(text.contains("Every server · ticket 1 · case 1"), "{text}");
    assert!(text.contains("[>_<] Vergil"), "its part in the author line (D2): {text}");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE state = 'filed' AND kind = 'moderation-kick'"), 1);
    assert!(fake::Fake::buttons_of(&card).contains(&"letback".to_owned()), "its buttons follow how they stand: {:?}", fake::Fake::buttons_of(&card));
    w.nothing_refused();
}

#[test]
fn nothing_of_the_past_is_posted_when_the_bot_starts() {
    let mut w = World::new();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ask(&mut w, "mute", &id('b'), Some("1h"), "before");
    w.advance(3);
    w.set("feed.moderation.enabled", "true");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty(), "the mute was before the feed was on: {:?}", w.posts(fake::LOGS));
}

#[test]
fn vergils_heard_ticket_is_posted_and_more_words_join_the_same_card() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Bravo", clock.wall).unwrap();
    let card = json!({"rule": "slurs", "word": "badword", "evidence": "you badword", "dry_run": false, "player": id('b')}).to_string();
    let first = book.open_ticket("vergil-heard", Some(key), Some(ALPHA), &format!("heard:{}", id('b')), &card, "Bravo: you badword", clock.wall).unwrap();
    w.advance(3);
    let posted = w.card(first);
    assert_eq!(posted.channel, fake::STAFF);
    assert!(fake::Fake::text_of(&posted).contains("a list that only reports"));
    let second = vergil::Book::new(w.db.conn()).open_ticket("vergil-heard", Some(key), Some(ALPHA), &format!("heard:{}", id('b')), &card, "Bravo: badword again", w.now()).unwrap();
    assert_eq!(second, first, "one ticket, one card");
    w.advance(3);
    let edited = w.card(first);
    assert!(fake::Fake::text_of(&edited).contains("badword again"), "the card edited in place: {}", fake::Fake::text_of(&edited));
    assert_eq!(w.fake.in_channel(fake::STAFF).len(), 1, "never a second card");
    w.nothing_refused();
}

#[test]
fn a_ticket_number_is_never_used_twice() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ask(&mut w, "warn", &id('b'), None, "one");
    w.advance(3);
    let first: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.db.conn().execute("DELETE FROM ticket_lines", []).unwrap();
    w.db.conn().execute("DELETE FROM tickets", []).unwrap();
    ask(&mut w, "warn", &id('b'), None, "two");
    w.advance(3);
    assert!(w.count("SELECT MAX(id) FROM tickets") > first, "starting over never gives a number again: an old card's buttons can't reach someone else's ticket");
}

#[test]
fn a_refused_channel_isnt_asked_again_until_discord_says_something_changed() {
    let mut w = moderation_on();
    w.fake.deny_in(fake::LOGS, 1 << 11, false);
    w.dispatch("CHANNEL_UPDATE", w.fake.channel(fake::LOGS));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ask(&mut w, "warn", &id('b'), None, "one");
    w.advance(3);
    let refused = w.fake.refused.len();
    assert!(refused >= 1);
    ask(&mut w, "warn", &id('b'), None, "two");
    w.advance(70);
    assert_eq!(w.fake.refused.len(), refused, "10,000 refusals in 10 minutes bans the address: it waits");
    assert!(w.logs.iter().any(|l| l.contains("nothing more goes there")), "{:?}", w.logs);
    // Discord says the channel changed: worth one more try, and the card that waited goes
    w.fake.refused.clear();
    w.fake.deny_in(fake::LOGS, 1 << 11, true);
    w.dispatch("CHANNEL_UPDATE", w.fake.channel(fake::LOGS));
    w.advance(700);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("two")), "{:?}", w.posts(fake::LOGS));
    w.nothing_refused();
}

#[test]
fn a_busy_channel_keeps_discords_pace_and_nothing_is_refused() {
    let mut w = World::with(&[("feed.votes.enabled", "true"), ("feed.votes.merge_seconds", "0")]);
    for n in 0..12 {
        w.console(ALPHA, "vote", json!({"state": "called", "caller": format!("P{n}"), "subject": "end the game"}));
    }
    w.advance(20);
    assert_eq!(w.posts(fake::LOGS).len(), 12);
    w.nothing_refused();
}

#[test]
fn a_burst_of_one_kind_is_one_post_when_its_window_is_over() {
    let mut w = World::with(&[("feed.joins.enabled", "true")]);
    for (n, c) in ['1', '2', '3', '4', '5'].into_iter().enumerate() {
        w.join(ALPHA, n as u32 + 1, &format!("P{n}"), &id(c));
    }
    w.advance(35);
    let posts = w.posts(fake::LOGS);
    assert_eq!(posts.len(), 2, "the first at once, the rest as one: {posts:?}");
    assert!(posts[1].contains("P4") && posts[1].contains("P1"), "{posts:?}");
}

#[test]
fn stopping_says_what_was_waiting_in_a_burst() {
    let mut w = World::with(&[("feed.joins.enabled", "true")]);
    w.join(ALPHA, 1, "P0", &id('1'));
    w.join(ALPHA, 2, "P1", &id('2'));
    w.advance(2);
    assert_eq!(w.posts(fake::LOGS).len(), 1, "the first at once, the second waiting for its window");
    // Huragok closes before the window's over: what's waiting is said, never lost
    let clock = w.clock();
    w.bot.stopping(&discord::Cx { db: w.db.conn(), clock });
    w.settle();
    let posts = w.posts(fake::LOGS);
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert!(posts[1].contains("P1"), "{posts:?}");
    assert!(!w.bot.draining(w.clock().mono, w.clock().mono + std::time::Duration::from_secs(5)), "nothing left to wait for");
    w.nothing_refused();
}

fn heard(w: &mut World, line: &str) -> i64 {
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Bravo", clock.wall).unwrap();
    let card = json!({"rule": "slurs", "word": "x", "evidence": line, "dry_run": false, "player": id('b')}).to_string();
    let ticket = book.open_ticket("vergil-heard", Some(key), Some(ALPHA), &format!("heard:{}", id('b')), &card, line, clock.wall).unwrap();
    w.advance(3);
    ticket
}

#[test]
fn an_edit_refused_as_one_too_many_leaves_the_card_to_catch_up_never_a_second_card() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let ticket = heard(&mut w, "first");
    let card = w.card(ticket);
    w.fake.too_many_edits.insert(card.id.clone());
    heard(&mut w, "second");
    assert_eq!(w.card(ticket).edits, card.edits, "refused: only behind");
    assert!(!fake::Fake::text_of(&w.card(ticket)).contains("second"));
    w.advance(61);
    assert!(w.card(ticket).edits > card.edits, "it caught up at the next sweep");
    assert!(fake::Fake::text_of(&w.card(ticket)).contains("second"));
    assert_eq!(w.fake.in_channel(fake::STAFF).len(), 1, "never a second card");
}

#[test]
fn a_card_someone_deleted_is_posted_again_and_its_ticket_goes_on() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let ticket = heard(&mut w, "first");
    let old = w.card(ticket).id;
    w.fake.messages.iter_mut().for_each(|m| {
        if m.id == old {
            m.deleted = true;
        }
    });
    heard(&mut w, "second");
    assert_ne!(w.card(ticket).id, old);
    assert!(fake::Fake::text_of(&w.card(ticket)).contains("second"));
}

#[test]
fn a_private_feed_never_posts_where_everyone_can_read() {
    let mut w = moderation_on();
    w.fake.make_public(fake::LOGS);
    w.dispatch("GUILD_CREATE", w.fake.guild_create());
    w.join(ALPHA, 4, "Bravo", &id('b'));
    ask(&mut w, "warn", &id('b'), None, "x");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty());
    assert!(w.logs.iter().any(|l| l.contains("can be read by everyone")), "{:?}", w.logs);
    w.set("feeds.public", "true");
    ask(&mut w, "warn", &id('b'), None, "y");
    w.advance(3);
    assert_eq!(w.posts(fake::LOGS).len(), 1, "said it's meant");
}

#[test]
fn stale_tickets_are_filed_after_their_time_and_peoples_wait() {
    let mut w = World::with(&[("feed.vergil.enabled", "true"), ("channels.huragok-logs", "\"4003\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Bravo", clock.wall).unwrap();
    let heard = book.open_ticket("vergil-heard", Some(key), Some(ALPHA), "heard:x", "{}", "Bravo: x", clock.wall).unwrap();
    w.advance(3);
    w.jump(2 * 86_400 + 61);
    assert_eq!(w.ticket(heard).0, "stale");
    assert_eq!(w.ticket(heard).1, fake::LOGS, "to its log");
}

#[test]
fn a_card_discord_took_but_whose_answer_was_lost_is_one_card_its_nonce_the_same_on_every_try() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.fake.lose_answers = 1;
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(30);
    let cards: Vec<&fake::Posted> = w.fake.in_channel(fake::STAFF);
    assert_eq!(cards.len(), 1, "taken once, its answer lost, tried again: still one card");
    assert!(cards[0].body["nonce"].as_str().is_some_and(|n| !n.is_empty() && n.len() <= 25) && cards[0].body["enforce_nonce"] == true);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    assert_eq!(w.card(ticket).id, cards[0].id, "the ticket's card is that one message");
    let posts = w.fake.requests.iter().filter(|(m, p)| m == "POST" && p == &format!("channels/{}/messages", fake::STAFF)).count();
    assert!(posts >= 2, "it was tried again: {posts}");
    w.nothing_refused();
}

/// With !banname given to moderators, a probationary moderator's Ban the name becomes a request (through Vergil), and
/// their Allow name, done by the bot itself, is refused rather than done at once (audit 2026-12-07, C17).
#[test]
fn allow_name_from_a_probationary_moderator_is_refused_once_banname_is_for_moderators() {
    let mut w = moderation_on();
    vergil::Book::new(w.db.conn()).set_command_rank("banname", Some(vergil::rank::Needs::Rank(vergil::Rank::Moderator))).unwrap();
    w.join(ALPHA, 4, "Badwordo", &id('b'));
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Badwordo", clock.wall).unwrap();
    let card = json!({"rule": "slurs", "name": "Badwordo", "player": id('b')}).to_string();
    let asked = book.open_ticket("vergil-name-asked", Some(key), Some(ALPHA), &format!("name:{}", id('b')), &card, "Badwordo", clock.wall).unwrap();
    w.advance(3);
    let posted = w.card(asked);
    let by_probation = w.fake.press(fake::PROBATION, &posted.id, &format!("huragok:t:{asked}:allowname"));
    let by_probation = w.interact(by_probation);
    assert!(w.fake.answer_text(&by_probation).contains("moderators and up"), "{}", w.fake.answer_text(&by_probation));
    assert!(vergil::Book::new(w.db.conn()).allowed_names().unwrap().is_empty(), "nothing allowed");
    assert_ne!(w.ticket(asked).0, "closed", "still to decide");
    // A moderator may
    let by_mod = w.fake.press(fake::MOD, &w.card(asked).id, &format!("huragok:t:{asked}:allowname"));
    w.interact(by_mod);
    w.advance(3);
    assert!(vergil::Book::new(w.db.conn()).allowed_names().unwrap().contains(&vergil::text::plain_name("Badwordo")));
    w.nothing_refused();
}

#[test]
fn a_name_vergil_asks_about_is_one_card_that_staff_allow_or_ban_and_allowed_isnt_asked_again() {
    let mut w = moderation_on();
    w.join(ALPHA, 4, "Badwordo", &id('b'));
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Badwordo", clock.wall).unwrap();
    let card = json!({"rule": "slurs", "name": "Badwordo", "player": id('b')}).to_string();
    let asked = book.open_ticket("vergil-name-asked", Some(key), Some(ALPHA), &format!("name:{}", id('b')), &card, "Badwordo", clock.wall).unwrap();
    w.advance(3);
    let posted = w.card(asked);
    assert_eq!(posted.channel, fake::STAFF);
    assert_eq!(fake::Fake::buttons_of(&posted), ["banthename", "allowname"]);
    let refused = w.fake.press(fake::PLAYER, &posted.id, &format!("huragok:t:{asked}:allowname"));
    let refused = w.interact(refused);
    assert!(!w.fake.answer_text(&refused).is_empty(), "someone without a rank can't decide");
    let by_mod = w.fake.press(fake::MOD, &posted.id, &format!("huragok:t:{asked}:allowname"));
    let by_mod = w.interact(by_mod);
    assert!(w.fake.answer_text(&by_mod).contains("admin"), "deciding a name takes what !banname takes: {}", w.fake.answer_text(&by_mod));
    let allowed = w.fake.press(fake::ADMIN, &posted.id, &format!("huragok:t:{asked}:allowname"));
    w.interact(allowed);
    w.advance(3);
    assert_eq!(w.ticket(asked).0, "closed");
    assert!(vergil::Book::new(w.db.conn()).allowed_names().unwrap().contains(&vergil::text::plain_name("Badwordo")), "allowed: never asked about again (an empty name was allowed before)");
    let again = w.fake.press(fake::ADMIN, &w.card(asked).id, &format!("huragok:t:{asked}:banthename"));
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("decided already") || w.fake.answer_text(&again).contains("from an old copy") || !w.fake.answer_text(&again).is_empty());
    w.nothing_refused();
}
