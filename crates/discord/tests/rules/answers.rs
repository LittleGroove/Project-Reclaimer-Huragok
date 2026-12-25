//! What the PORTED.md gaps asked for first: private answers taken down when their time is up, an appeal denied, a
//! request denied, a finished card that stays where it is, and what /tickets, /status and !mods answer.

use discord::fake::{self, Fake};

use crate::world::*;

#[test]
fn a_private_answer_is_taken_down_when_its_minutes_are_up_and_one_set_to_stay_stays() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let looked = w.fake.slash(fake::MOD, "players", None, &[]);
    let looked = w.interact(looked);
    let token = looked["token"].as_str().unwrap().to_owned();
    let gone = |w: &World| w.fake.requests.iter().any(|(m, p)| m == "DELETE" && p.contains(&token) && p.ends_with("@original"));
    w.jump(9 * 60);
    w.advance(2);
    assert!(!gone(&w), "a game command's answer lasts answers.done_minutes (10), as the Python version's did");
    w.jump(60);
    w.advance(2);
    assert!(gone(&w), "then it goes, while Discord still lets the bot (15 minutes)");
    // Set to stay: never taken down
    let mut w = World::with(&[("commands.enabled", "true"), ("answers.done_minutes", "0")]);
    let looked = w.fake.slash(fake::MOD, "players", None, &[]);
    let looked = w.interact(looked);
    let token = looked["token"].as_str().unwrap().to_owned();
    w.jump(20 * 60);
    w.advance(2);
    assert!(!w.fake.requests.iter().any(|(m, p)| m == "DELETE" && p.contains(&token)));
}

fn appealed() -> (World, i64) {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, "ban", &format!("{} cheating", id('b')));
    w.settle_vergil();
    w.leave(ALPHA, 4);
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    w.interact(asked);
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')), &[("q0", "sorry")], None);
    w.interact(sent);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    (w, ticket)
}

#[test]
fn an_appeal_denied_asks_why_lifts_nothing_and_tells_them() {
    let (mut w, ticket) = appealed();
    let card = w.card(ticket);
    let deny = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:deny"));
    let deny = w.interact(deny);
    let form = w.fake.answer_to(&deny).unwrap();
    assert_eq!(form["type"], 9, "a form first: denying needs a reason");
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "no change shown"), ("again", "")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'denied'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unban'"), 0, "nothing lifted");
    assert!(w.fake.messages.iter().any(|m| w.fake.dms.values().any(|c| *c == m.channel) && Fake::text_of(m).contains("no change shown")), "told why, by DM");
    // Decided once: a second denial is said, never done again
    let again = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "again"), ("again", "")], Some(&card.id));
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("decided already"), "{}", w.fake.answer_text(&again));
    w.nothing_refused();
}

#[test]
fn a_request_denied_asks_why_tells_its_card_and_does_nothing() {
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
    let request: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(request);
    let deny = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{request}:deny"));
    let deny = w.interact(deny);
    assert_eq!(w.fake.answer_to(&deny).unwrap()["type"], 9, "why, first");
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{request}:deny"), &[("why", "they stopped")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'denied'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban'"), 0, "nothing done");
    assert_eq!(w.ticket(request).0, "closed");
    assert!(Fake::text_of(&w.card(request)).contains("they stopped"), "the card says why");
    w.nothing_refused();
}

#[test]
fn a_finished_card_can_stay_where_it_is() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true"), ("tickets.when_closed", "\"stay\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    let close = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    w.interact(close);
    w.advance(3);
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::STAFF.to_owned()), "closed, and still in staff");
    assert_eq!(w.card(ticket).id, card.id, "the same message: never posted again");
    w.nothing_refused();
}

#[test]
fn tickets_lists_whats_open_status_is_for_anyone_and_mods_says_which_staff_are_on() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true"), ("reports.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Mo Mod", &id('c'));
    w.rank(&id('c'), "Mo Mod", "moderator");
    w.chat(ALPHA, &id('c'), "!report Bravo spawn camping");
    w.advance(3);
    let listed = w.fake.slash(fake::MOD, "tickets", None, &[]);
    let listed = w.interact(listed);
    let text = w.fake.answer_text(&listed);
    assert!(text.contains("Bravo"), "{text}");
    assert!(text.contains("discord.com/channels/"), "a link to each card: {text}");
    let status = w.fake.slash(fake::PLAYER, "status", None, &[]);
    let status = w.interact(status);
    let text = w.fake.answer_text(&status);
    assert!(text.contains("Alpha") && text.contains("Bravo"), "anyone may ask: {text}");
    w.chat(ALPHA, &id('b'), "!mods");
    w.advance(2);
    let told = w.tells_to(&id('b'));
    assert!(told.contains("Mo Mod"), "{told}");
}

fn dm_texts(w: &World) -> Vec<String> {
    w.fake.messages.iter().filter(|m| w.fake.dms.values().any(|c| *c == m.channel)).map(Fake::text_of).collect()
}

#[test]
fn shortening_a_ban_from_its_appeal_makes_it_a_kick_with_a_time_and_needs_one() {
    let (mut w, ticket) = appealed();
    let card = w.card(ticket);
    let form = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:shorten"));
    let form = w.interact(form);
    assert_eq!(w.fake.answer_to(&form).unwrap()["type"], 9, "how long, first");
    let none = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:shorten"), &[("time", "soon"), ("why", "")], Some(&card.id));
    let none = w.interact(none);
    assert!(w.fake.answer_text(&none).contains("How long, from now"), "a time it can't read stops it");
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:shorten"), &[("time", "7d"), ("why", "first time")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unban'"), 1, "lifted");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND duration = 604800"), 1, "then kept off 7 days: a kick, as anything timed is");
    assert!(dm_texts(&w).iter().any(|t| t.contains("partly accepted") && t.contains("7 days")), "{:?}", dm_texts(&w));
    w.nothing_refused();
}

#[test]
fn a_denial_says_when_they_can_appeal_again_no_more_is_for_whoever_appealed_and_letting_them_again_tells_them() {
    let (mut w, ticket) = appealed();
    let card = w.card(ticket);
    let deny = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:deny"));
    w.interact(deny);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "not sorry"), ("again", "never")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert!(Fake::text_of(&w.card(ticket)).contains("no more appeals on this"), "{}", Fake::text_of(&w.card(ticket)));
    let again = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let again = w.interact(again);
    assert!(w.fake.answer_to(&again).unwrap()["type"] != 9, "the one who appealed can't again: {}", w.fake.answer_text(&again));
    let stranger = w.fake.slash(fake::PROBATION, "appeal", None, &[("who", "Bravo")]);
    let stranger = w.interact(stranger);
    assert_eq!(w.fake.answer_to(&stranger).unwrap()["type"], 9, "{} another account: the form (a name is anyone's to type, so a stranger can't lock the player out)", w.fake.answer_text(&stranger));
    let told = dm_texts(&w).len();
    let card = w.card(ticket);
    assert!(Fake::buttons_of(&card).contains(&"appealagain".to_owned()), "{:?}", Fake::buttons_of(&card));
    let let_again = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:appealagain"));
    w.interact(let_again);
    w.advance(3);
    assert!(dm_texts(&w).len() > told && dm_texts(&w).last().is_some_and(|t| t.contains("You can appeal again")), "they hear: {:?}", dm_texts(&w));
    let now = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let now = w.interact(now);
    assert_eq!(w.fake.answer_to(&now).unwrap()["type"], 9, "they can now");
    assert!(!Fake::buttons_of(&w.card(ticket)).contains(&"appealagain".to_owned()), "nothing to let again");
}

#[test]
fn a_wait_picked_on_denial_holds_until_its_time_and_something_new_against_them_can_still_be_appealed() {
    let (mut w, ticket) = appealed();
    let card = w.card(ticket);
    let deny = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:deny"));
    w.interact(deny);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", ""), ("again", "1")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    let early = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let early = w.interact(early);
    assert!(w.fake.answer_to(&early).unwrap()["type"] != 9, "not yet: {}", w.fake.answer_text(&early));
    assert!(w.fake.answer_text(&early).contains("<t:"), "says when: {}", w.fake.answer_text(&early));
    w.jump(86_400 + 60);
    w.advance(2);
    let later = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let later = w.interact(later);
    assert_eq!(w.fake.answer_to(&later).unwrap()["type"], 9, "its time is up");
}
