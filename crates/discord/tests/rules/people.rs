//! People asking staff for something: calls, reports, appeals, Contact staff; and linking a player to their account.

use discord::fake::{self, Fake};
use serde_json::json;

use crate::world::*;

#[test]
fn calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart() {
    let mut w = World::with(&[("feed.calls.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Mod", &id('d'));
    w.rank(&id('d'), "Mod", "moderator");
    w.chat(ALPHA, &id('b'), "someone is cheating");
    w.chat(ALPHA, &id('b'), "!calladmin there's a cheater");
    w.advance(2);
    let staff = w.posts(fake::STAFF);
    assert_eq!(staff.len(), 1, "{staff:?}");
    assert!(staff[0].contains("calling for an admin: there's a cheater") && staff[0].contains("someone is cheating"), "{}", staff[0]);
    assert!(w.tells_to(&id('b')).contains("The staff have been told"), "{}", w.tells_to(&id('b')));
    assert!(w.tells_to(&id('d')).contains("called for an admin"), "moderators on a server are told: they can hear it");
    // Huragok restarts: the cooldown is kept
    w.bot = discord::Bot::new();
    let clock = w.clock();
    w.bot.boot(&discord::Cx { db: w.db.conn(), clock });
    w.settle();
    w.chat(ALPHA, &id('b'), "!calladmin again");
    assert!(w.tells_to(&id('b')).contains("called a moment ago"), "{}", w.tells_to(&id('b')));
    assert_eq!(w.posts(fake::STAFF).len(), 1);
}

#[test]
fn a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports() {
    let mut w = World::with(&[("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.join(ALPHA, 6, "Delta", &id('e'));
    w.chat(ALPHA, &id('c'), "!report Bravo spamming");
    w.advance(2);
    assert!(w.tells_to(&id('c')).contains("Thanks: the staff have your report"), "{}", w.tells_to(&id('c')));
    w.chat(ALPHA, &id('e'), "!report Bravo still spamming");
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'reports-made'"), 1, "one ticket a player");
    assert_eq!(w.count("SELECT COUNT(*) FROM reports"), 2);
    w.chat(ALPHA, &id('c'), "!report Delta also bad");
    assert!(w.tells_to(&id('c')).contains("a moment ago"), "{}", w.tells_to(&id('c')));
    // From Discord: the reporter's record shows
    let typed = w.fake.slash(fake::PLAYER, "report", None, &[("player", &id('b')), ("why", "rude in voice")]);
    let typed = w.interact(typed);
    assert!(w.fake.answer_text(&typed).contains("Thanks"), "{}", w.fake.answer_text(&typed));
    w.nothing_refused();
}

#[test]
fn acting_on_a_report_upholds_it_and_tells_the_reporter() {
    let mut w = World::with(&[("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let typed = w.fake.slash(fake::PLAYER, "report", None, &[("player", &id('b')), ("why", "rude")]);
    w.interact(typed);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    assert!(Fake::buttons_of(&card).contains(&"dismiss".to_owned()));
    let mute = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(mute);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "1h"), ("why", "rude")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports WHERE upheld = 1"), 1);
    assert!(w.fake.messages.iter().any(|m| Fake::text_of(m).contains("The staff acted on your report")), "told by DM");
    assert!(!Fake::buttons_of(&w.card(ticket)).contains(&"dismiss".to_owned()), "acted on: a Close now");
    w.nothing_refused();
}

#[test]
fn enough_different_reporters_ping_staff_once() {
    let mut w = World::with(&[("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("reports.threshold", "2"), ("reports.reporter_cooldown_seconds", "0")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.join(ALPHA, 6, "Delta", &id('e'));
    w.chat(ALPHA, &id('c'), "!report Bravo a");
    w.chat(ALPHA, &id('e'), "!report Bravo b");
    w.advance(2);
    let pings = w.fake.in_channel(fake::STAFF).iter().filter(|m| m.body["content"].as_str().is_some_and(|c| c.contains("different people have reported"))).count();
    assert_eq!(pings, 1);
}

fn banned_bravo(settings: &[(&str, &str)]) -> World {
    let mut all = vec![("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")];
    all.extend_from_slice(settings);
    let mut w = World::with(&all);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    // An admin's ban, from Discord (anyone who may unban lifts it, D26)
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, "ban", &format!("{} cheating", id('b')));
    w.settle_vergil();
    w.leave(ALPHA, 4);
    w
}

#[test]
fn an_appeal_with_only_a_name_cant_lock_the_player_out() {
    let mut w = banned_bravo(&[("appeals.cooldown_days", "7")]);
    let stranger = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let stranger = w.interact(stranger);
    assert_eq!(w.fake.answer_to(&stranger).unwrap()["type"], 9, "the form");
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')), &[("q0", "not me"), ("q1", "please")], None);
    w.interact(sent);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    let deny = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:deny"));
    w.interact(deny);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:appealdeny"), &[("why", "no"), ("again", "never")], Some(&card.id));
    w.interact(sent);
    w.advance(2);
    // The real player, with their code: a name alone counted against nobody else
    let code = {
        let clock = w.clock();
        w.bot.appeal_code(&discord::Cx { db: w.db.conn(), clock }, &id('b')).unwrap()
    };
    let owner = w.fake.slash(fake::OWNER, "appeal", None, &[("who", &code)]);
    let owner = w.interact(owner);
    assert_eq!(w.fake.answer_to(&owner).unwrap()["type"], 9, "{}", w.fake.answer_text(&owner));
    // The stranger themselves is held to it
    let again = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("aren't taking any more"), "{}", w.fake.answer_text(&again));
    w.nothing_refused();
}

#[test]
fn an_appeal_lifted_from_its_card_lifts_the_ban_and_tells_them_by_dm() {
    let mut w = banned_bravo(&[]);
    let code = {
        let clock = w.clock();
        w.bot.appeal_code(&discord::Cx { db: w.db.conn(), clock }, &id('b')).unwrap()
    };
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", &code)]);
    w.interact(asked);
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:ban:1", id('b')), &[("q0", "sorry")], None);
    w.interact(sent);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    assert!(Fake::buttons_of(&card).contains(&"lift".to_owned()), "{:?}", Fake::buttons_of(&card));
    let lift = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:lift"));
    let lift = w.interact(lift);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'unban' AND by_member = '3002'"), 1, "{}", w.fake.answer_text(&lift));
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1);
    assert!(w.fake.messages.iter().any(|m| Fake::text_of(m).contains("was accepted")), "told by DM");
    w.nothing_refused();
}

#[test]
fn an_appeal_with_nothing_to_appeal_or_one_waiting_is_said_plainly() {
    let mut w = banned_bravo(&[]);
    let nothing = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Nobody")]);
    let nothing = w.interact(nothing);
    assert!(w.fake.answer_text(&nothing).contains("Nothing that can be appealed"));
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    w.interact(asked);
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:ban:0", id('b')), &[("q0", "x")], None);
    w.interact(sent);
    w.advance(2);
    let again = w.fake.slash(fake::OWNER, "appeal", None, &[("who", "Bravo")]);
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("already an appeal"), "{}", w.fake.answer_text(&again));
}

#[test]
fn contact_opens_a_private_thread_and_a_card_one_at_a_time() {
    let mut w = World::with(&[("contact.enabled", "true"), ("contact.channel", "\"4002\""), ("channels.reports", "\"4001\"")]);
    w.advance(2);
    let button = w.last(fake::PUBLIC);
    assert!(Fake::buttons_of(&button).contains(&"open".to_owned()), "the button is kept posted");
    let pressed = w.fake.press(fake::PLAYER, &button.id, "huragok:contact:open");
    let pressed = w.interact(pressed);
    assert_eq!(w.fake.answer_to(&pressed).unwrap()["type"], 9);
    let sent = w.fake.submit(fake::PLAYER, "huragok:contact:form", &[("category", "Question"), ("text", "how do I join?")], None);
    w.interact(sent);
    w.advance(2);
    let (thread, (_, private, members)) = w.fake.threads.iter().next().map(|(k, v)| (k.clone(), v.clone())).expect("a thread");
    assert!(private && members.contains(&fake::PLAYER.to_owned()), "a private thread they're brought into");
    assert!(w.posts(fake::STAFF).iter().any(|p| p.contains("needs the staff")), "{:?}", w.posts(fake::STAFF));
    let again = w.fake.press(fake::PLAYER, &button.id, "huragok:contact:open");
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains(&thread), "one at a time: {}", w.fake.answer_text(&again));
    w.nothing_refused();
}

#[test]
fn link_codes_go_from_the_game_to_discord_three_an_hour_one_player_one_member() {
    let mut w = World::with(&[("link.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    for _ in 0..4 {
        w.chat(ALPHA, &id('b'), "!link");
    }
    let told = w.tells_to(&id('b'));
    assert_eq!(told.matches("Your link code is").count(), 3, "{told}");
    assert!(told.contains("three codes in an hour"));
    let code = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().to_owned();
    let wrong = w.fake.slash(fake::PLAYER, "link", None, &[("code", "AAA-AAA")]);
    let wrong = w.interact(wrong);
    assert!(w.fake.answer_text(&wrong).contains("isn't one"));
    let linked = w.fake.slash(fake::PLAYER, "link", None, &[("code", &code)]);
    let linked = w.interact(linked);
    assert!(w.fake.answer_text(&linked).contains("Linked"), "{}", w.fake.answer_text(&linked));
    assert_eq!(w.count("SELECT COUNT(*) FROM links WHERE member = '3003'"), 1);
    w.chat(ALPHA, &id('b'), "!link");
    assert!(w.tells_to(&id('b')).contains("linked on Discord already"));
}

#[test]
fn faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank() {
    let mut w = World::with(&[("link.enabled", "true")]);
    w.rank(&id('f'), "Fran", "moderator");
    w.join(ALPHA, 4, "Fran", &id('f'));
    w.chat(ALPHA, &id('f'), "!link");
    let told = w.tells_to(&id('f'));
    let code = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().to_owned();
    let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
    let asked = w.interact(asked);
    assert!(w.fake.answer_text(&asked).contains("Is **Fran** you?"), "{}", w.fake.answer_text(&asked));
    // D26: the host's words, faculty being the most powerful rank anyone else can give
    assert!(w.fake.answer_text(&asked).contains("faculty in game too: the most powerful rank anyone else can give"), "{}", w.fake.answer_text(&asked));
    let tidy: String = code.chars().filter(char::is_ascii_alphanumeric).collect();
    let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{tidy}"), &[]);
    w.interact(yes);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('f')).unwrap(), vergil::Rank::Faculty);
    let unlink = w.fake.slash(fake::OWNER, "unlink", None, &[]);
    w.interact(unlink);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('f')).unwrap(), vergil::Rank::Moderator, "the rank the claim took, back");
    let _ = json!({});
}

/// "Yes, that's me" grants faculty in game only to whoever is the bot's faculty as they press it, with faculty still
/// faculty in game: a press made up by hand, someone taken off ranks.faculty while the question was open, or
/// faculty_in_game lowered meanwhile ties the link alone (audit 2026-12-07, C3).
#[test]
fn faculty_linkings_yes_grants_faculty_only_to_faculty_as_they_press() {
    let code_of = |w: &mut World, player: &str, name: &str| -> String {
        w.join(ALPHA, 4, name, player);
        w.chat(ALPHA, player, "!link");
        let told = w.tells_to(player);
        told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().chars().filter(char::is_ascii_alphanumeric).collect()
    };
    // A member with no rank presses Yes with their own player's code, never having been asked
    let mut w = World::with(&[("link.enabled", "true")]);
    let code = code_of(&mut w, &id('p'), "Pat");
    let yes = w.fake.press_answer(fake::PLAYER, &format!("huragok:link:yes:{code}"), &[]);
    w.interact(yes);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('p')).unwrap(), vergil::Rank::Player, "never faculty");
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM links WHERE member = '{}'", fake::PLAYER)), 1, "the code was theirs: linked");
    // Faculty asked, then taken off ranks.faculty before pressing Yes
    let mut w = World::with(&[("link.enabled", "true")]);
    w.rank(&id('f'), "Fran", "moderator");
    let code = code_of(&mut w, &id('f'), "Fran");
    let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
    let asked = w.interact(asked);
    assert!(w.fake.answer_text(&asked).contains("Is **Fran** you?"), "{}", w.fake.answer_text(&asked));
    w.set("ranks.faculty", "[]");
    let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
    w.interact(yes);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('f')).unwrap(), vergil::Rank::Moderator, "the rank they had");
    // Faculty asked, then faculty in game lowered to admin before pressing Yes
    let mut w = World::with(&[("link.enabled", "true")]);
    let code = code_of(&mut w, &id('f'), "Fran");
    let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
    w.interact(asked);
    w.set("ranks.faculty_in_game", "\"admin\"");
    let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
    w.interact(yes);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('f')).unwrap(), vergil::Rank::Player, "never faculty in game");
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM links WHERE member = '{}'", fake::OWNER)), 1, "linked");
    // Faculty asked about two players, Yes on the second first: the first's Yes links nothing, so it makes nobody
    // faculty (the link refused, "taken", as the member's linked already)
    let mut w = World::with(&[("link.enabled", "true")]);
    let first = code_of(&mut w, &id('p'), "Pat");
    let second = code_of(&mut w, &id('q'), "Quinn");
    for code in [&first, &second] {
        let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", code)]);
        w.interact(asked);
    }
    for code in [&second, &first] {
        let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
        w.interact(yes);
    }
    let book = vergil::Book::new(w.db.conn());
    assert_eq!(book.rank_by_id(&id('q')).unwrap(), vergil::Rank::Faculty, "the one linked");
    assert_eq!(book.rank_by_id(&id('p')).unwrap(), vergil::Rank::Player, "linked to nobody, so never faculty");
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM links WHERE member = '{}'", fake::OWNER)), 1, "one link");
}

#[test]
fn unlinking_never_undoes_a_rank_the_host_set_since_the_claim() {
    // The audit of 4 December 2026: /unlink put the rank noted at the claim ("(was admin)") back over whatever the
    // host had set since, the host rank too (D24: given and taken only on the host's own machine)
    for since in [vergil::Rank::Member, vergil::Rank::Host] {
        let mut w = World::with(&[("link.enabled", "true")]);
        w.rank(&id('f'), "Fran", "admin");
        w.join(ALPHA, 4, "Fran", &id('f'));
        w.chat(ALPHA, &id('f'), "!link");
        let told = w.tells_to(&id('f'));
        let code: String = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().chars().filter(char::is_ascii_alphanumeric).collect();
        let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
        w.interact(asked);
        let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
        w.interact(yes);
        let book = vergil::Book::new(w.db.conn());
        assert_eq!(book.rank_by_id(&id('f')).unwrap(), vergil::Rank::Faculty, "the claim's faculty");
        // The host sets their rank in the window
        let key = book.player(&id('f')).unwrap().unwrap().key;
        book.set_rank(key, since, "Host", w.now()).unwrap();
        let unlink = w.fake.slash(fake::OWNER, "unlink", None, &[]);
        w.interact(unlink);
        let book = vergil::Book::new(w.db.conn());
        assert_eq!(book.rank_by_id(&id('f')).unwrap(), since, "the host's {} stays, never the admin noted at the claim", since.word());
        assert!(book.rank_notes().unwrap().get(&key).is_none_or(|note| !note.contains("claimed")), "the claim's note goes with its link");
        assert_eq!(w.count("SELECT COUNT(*) FROM links"), 0, "unlinked all the same");
    }
}

#[test]
fn unlinking_after_a_demotion_and_faculty_again_gives_back_nothing_the_claim_noted() {
    // Decided 4 December 2026: the claim's rank comes back only while the claim's own grant still stands. Claimed
    // (an admin before), demoted in the window, then made faculty again there: the faculty is the host's now, and the
    // unlink leaves it, never the admin noted at the claim
    let mut w = World::with(&[("link.enabled", "true")]);
    w.rank(&id('f'), "Fran", "admin");
    w.join(ALPHA, 4, "Fran", &id('f'));
    w.chat(ALPHA, &id('f'), "!link");
    let told = w.tells_to(&id('f'));
    let code: String = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().chars().filter(char::is_ascii_alphanumeric).collect();
    let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
    w.interact(asked);
    let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
    w.interact(yes);
    let book = vergil::Book::new(w.db.conn());
    let key = book.player(&id('f')).unwrap().unwrap().key;
    assert_eq!(book.rank_of(key).unwrap(), vergil::Rank::Faculty, "the claim's faculty");
    assert!(book.rank_notes().unwrap().get(&key).is_some_and(|note| note.contains("(was admin)")), "the claim notes the rank it took");
    // The host demotes them in the window, then makes them faculty again
    book.set_rank(key, vergil::Rank::Moderator, "Host", w.now()).unwrap();
    book.set_rank(key, vergil::Rank::Faculty, "Host", w.now()).unwrap();
    let unlink = w.fake.slash(fake::OWNER, "unlink", None, &[]);
    w.interact(unlink);
    let book = vergil::Book::new(w.db.conn());
    assert_eq!(book.rank_of(key).unwrap(), vergil::Rank::Faculty, "the host's faculty stays; the admin noted at the claim never comes back");
    assert_eq!(w.count("SELECT COUNT(*) FROM links"), 0, "unlinked all the same");
    // Unchanged since the claim, the unlink still gives the old rank back (the claim's grant stood)
    let mut w = World::with(&[("link.enabled", "true")]);
    w.rank(&id('f'), "Fran", "admin");
    w.join(ALPHA, 4, "Fran", &id('f'));
    w.chat(ALPHA, &id('f'), "!link");
    let told = w.tells_to(&id('f'));
    let code: String = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().chars().filter(char::is_ascii_alphanumeric).collect();
    let asked = w.fake.slash(fake::OWNER, "link", None, &[("code", &code)]);
    w.interact(asked);
    let yes = w.fake.press_answer(fake::OWNER, &format!("huragok:link:yes:{code}"), &[]);
    w.interact(yes);
    let unlink = w.fake.slash(fake::OWNER, "unlink", None, &[]);
    w.interact(unlink);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('f')).unwrap(), vergil::Rank::Admin, "the rank the claim took, back");
}
