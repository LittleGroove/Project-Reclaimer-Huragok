//! Staff's tools from Discord, and what counts as done: a lift, a shortening or a press that
//! didn't go through changes nothing and says so; names two players share are never guessed; a server whose console
//! isn't answering isn't trusted; what a case shows; the watch list after a kick; calls for an admin. The Python
//! version's test_audit_findings.py and test_staff_tools.py.

use discord::fake::{self, Fake};
use discord::{OnNow, ServerNow};

use crate::world::*;

fn dm_texts(w: &World) -> Vec<String> {
    w.fake.messages.iter().filter(|m| w.fake.dms.values().any(|c| *c == m.channel)).map(Fake::text_of).collect()
}

fn as_admin(w: &mut World, word: &str, rest: &str) {
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, word, rest);
    w.settle_vergil();
}

/// Bravo, banned by an admin (or kicked, with a time), then their appeal's card.
fn appealed(what: &str) -> (World, i64) {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true"), ("appeals.for", "[\"ban\", \"kick\", \"mute\"]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    as_admin(&mut w, "ban", &format!("{} {what}", id('b')));
    w.leave(ALPHA, 4);
    let code = {
        let clock = w.clock();
        w.bot.appeal_code(&discord::Cx { db: w.db.conn(), clock }, &id('b')).unwrap()
    };
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", &code)]);
    let asked = w.interact(asked);
    let form = w.fake.answer_to(&asked).unwrap();
    let custom = form["data"]["custom_id"].as_str().unwrap_or_else(|| panic!("{form}")).to_owned();
    let sent = w.fake.submit(fake::PLAYER, &custom, &[("q0", "sorry")], None);
    w.interact(sent);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    (w, ticket)
}

#[test]
fn a_lift_that_didnt_go_through_leaves_the_appeal_open_and_tells_them_nothing() {
    let (mut w, ticket) = appealed("cheating");
    w.refuse = vec!["unban".into()];
    let card = w.card(ticket);
    let lift = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:lift"));
    let lift = w.interact(lift);
    w.advance(3);
    let said = w.fake.answer_text(&lift);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE COALESCE(outcome, '') = ''"), 1, "undecided: {said}");
    assert!(dm_texts(&w).iter().all(|t| !t.contains("accepted")), "{:?}", dm_texts(&w));
    assert!(matches!(w.ticket(ticket).0.as_str(), "open" | "active"), "{:?}", w.ticket(ticket));
    assert!(!said.is_empty(), "the presser hears it didn't go");
}

#[test]
fn a_shortening_that_cant_go_on_says_so_before_anything_is_lifted_and_stays_open() {
    let (mut w, ticket) = appealed("2h spam");
    let card = w.card(ticket);
    let form = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:shorten"));
    w.interact(form);
    // Past what a moderator's kick can be
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:shorten"), &[("time", "7d"), ("why", "")], Some(&card.id));
    let sent = w.interact(sent);
    w.advance(3);
    let said = w.fake.answer_text(&sent);
    assert!(said.contains("at most"), "{said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE COALESCE(outcome, '') = ''"), 1, "undecided");
    assert!(dm_texts(&w).iter().all(|t| !t.contains("accepted")), "{:?}", dm_texts(&w));
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind IN ('unban', 'pardon')"), 0, "nothing lifted: it can't be half done");
}

#[test]
fn a_press_on_a_report_that_didnt_go_through_isnt_acting_on_it() {
    let mut w = World::with(&[("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.chat(ALPHA, &id('c'), "!report Bravo camping");
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.refuse = vec!["kick".into(), "ban".into()];
    let card = w.card(ticket);
    let form = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:kick"));
    w.interact(form);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:kick"), &[("time", ""), ("why", "camping")], Some(&card.id));
    let sent = w.interact(sent);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports WHERE upheld = 1"), 0, "nothing was done: {}", w.fake.answer_text(&sent));
    assert_eq!(w.ticket(ticket).0, "open", "still Dismiss");
    assert!(Fake::buttons_of(&w.card(ticket)).contains(&"dismiss".to_owned()));
    assert!(!w.fake.messages.iter().any(|m| Fake::text_of(m).contains("acted on your report")), "the reporter isn't told");
}

#[test]
fn after_a_press_the_next_thing_they_do_to_that_player_is_a_card_of_its_own() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    let form = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(form);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "10m"), ("why", "first")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert!(Fake::text_of(&w.card(ticket)).contains("first"), "{}", Fake::text_of(&w.card(ticket)));
    let kicked = w.fake.slash(fake::MOD, "kick", None, &[("player", &id('b')), ("reason", "second")]);
    w.interact(kicked);
    w.advance(3);
    assert!(!Fake::text_of(&w.card(ticket)).contains("second"), "not joined to the card pressed: {}", Fake::text_of(&w.card(ticket)));
    assert!(w.fake.messages.iter().any(|m| !m.deleted && Fake::text_of(m).contains("second")), "a card of its own: {:?}", w.posts(fake::LOGS));
    w.nothing_refused();
}

#[test]
fn a_report_of_a_name_two_players_share_isnt_guessed() {
    let mut w = World::with(&[("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("commands.enabled", "true")]);
    w.join(ALPHA, 3, "Bob", &id('a'));
    w.join(BRAVO, 3, "Bob", &id('b'));
    let typed = w.fake.slash(fake::PLAYER, "report", None, &[("player", "Bob"), ("why", "rude")]);
    let typed = w.interact(typed);
    assert!(w.fake.answer_text(&typed).contains("More than one player goes by Bob"), "{}", w.fake.answer_text(&typed));
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports"), 0);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets"), 0);
}

#[test]
fn a_server_whose_console_isnt_answering_isnt_trusted_for_whos_on() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 5, "Mo Mod", &id('c'));
    w.rank(&id('c'), "Mo Mod", "moderator");
    let asked = w.fake.slash(fake::PLAYER, "mods", None, &[]);
    let asked = w.interact(asked);
    assert!(w.fake.answer_text(&asked).contains("Mo Mod"), "{}", w.fake.answer_text(&asked));
    // Alpha's console stops answering: what it last said isn't who's on now
    let hung = [(ALPHA, "Alpha", false), (BRAVO, "Bravo", true)]
        .iter()
        .map(|(server, name, connected)| ServerNow {
            id: *server,
            name: (*name).to_owned(),
            connected: *connected,
            up: true,
            state: "running".into(),
            players: if *server == ALPHA { vec![OnNow { number: 5, id: id('c'), name: "Mo Mod".into(), muted: false, team: String::new() }] } else { Vec::new() },
            max: 16,
            ..ServerNow::default()
        })
        .collect();
    w.bot.roster(hung);
    let asked = w.fake.slash(fake::PLAYER, "mods", None, &[]);
    let asked = w.interact(asked);
    assert!(!w.fake.answer_text(&asked).contains("Mo Mod"), "{}", w.fake.answer_text(&asked));
}

#[test]
fn an_appeal_with_no_questions_left_still_opens_its_form() {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true"), ("appeals.questions", "[]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    as_admin(&mut w, "ban", &format!("{} cheating", id('b')));
    w.leave(ALPHA, 4);
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    let asked = w.interact(asked);
    assert_eq!(w.fake.answer_to(&asked).unwrap()["type"], 9, "a form: {}", w.fake.answer_text(&asked));
    w.nothing_refused();
}

#[test]
fn contact_categories_named_twice_blank_or_too_long_still_make_a_form_discord_takes() {
    let long = format!("[\"Question\", \"Question\", \"  \", \"{}\", \"{}\"]", "x".repeat(150), "x".repeat(160));
    let mut w = World::with(&[("contact.enabled", "true"), ("contact.channel", "\"4002\""), ("channels.reports", "\"4001\""), ("contact.categories", &long)]);
    w.advance(2);
    let button = w.last(fake::PUBLIC);
    let pressed = w.fake.press(fake::PLAYER, &button.id, "huragok:contact:open");
    let pressed = w.interact(pressed);
    assert_eq!(w.fake.answer_to(&pressed).unwrap()["type"], 9);
    w.nothing_refused();
}

#[test]
fn ticket_buttons_named_twice_are_one_button() {
    let mut w = World::with(&[("commands.enabled", "true"), ("tickets.buttons", "[\"whois\", \"whois\", \"note\"]"), ("notes.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let buttons = Fake::buttons_of(&w.card(ticket));
    assert_eq!(buttons.iter().filter(|b| *b == "whois").count(), 1, "{buttons:?}");
    w.nothing_refused();
}

#[test]
fn what_a_case_shows_can_be_turned_down() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("tickets.evidence_lines", "0"), ("tickets.record", "false"), ("tickets.case_numbers", "false")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "something rude");
    as_admin(&mut w, "kick", &format!("{} spam", id('b')));
    w.advance(3);
    let posted = w.last(fake::LOGS);
    let embed = &posted.body["embeds"][0];
    assert!(embed.get("fields").is_none_or(|f| f.as_array().is_none_or(Vec::is_empty)), "no chat and no record: {embed}");
    assert!(!embed["footer"]["text"].as_str().unwrap_or("").to_lowercase().contains("case"), "no case number: {embed}");
    assert!(!Fake::text_of(&posted).contains("something rude"), "{}", Fake::text_of(&posted));
    w.nothing_refused();
}

fn watch_world() -> World {
    World::with(&[("feed.watch.enabled", "true"), ("feed.watch.merge_seconds", "0")])
}

fn backs(w: &World) -> usize {
    w.posts(fake::STAFF).iter().filter(|p| p.contains("after being kicked")).count()
}

/// Bravo kicked by an admin on Alpha (the kick is every server's), then gone.
fn kick_and_leave(w: &mut World) {
    w.join(ALPHA, 4, "Bravo", &id('b'));
    as_admin(w, "kick", &format!("{} spam", id('b')));
    w.leave(ALPHA, 4);
}

#[test]
fn back_after_a_kick_counts_from_when_its_block_ends_and_a_second_kick_in_a_day_blocks_longer() {
    // The first kick of a day keeps them off 10 minutes: back within 15 minutes of that is news
    let mut w = watch_world();
    kick_and_leave(&mut w);
    w.jump(24 * 60);
    w.join(BRAVO, 4, "Bravo", &id('b'));
    w.advance(2);
    assert_eq!(backs(&w), 1, "14 minutes after the 10, on another server: {:?}", w.posts(fake::STAFF));
    let mut w = watch_world();
    kick_and_leave(&mut w);
    w.jump(26 * 60);
    w.join(BRAVO, 4, "Bravo", &id('b'));
    w.advance(2);
    assert_eq!(backs(&w), 0, "{:?}", w.posts(fake::STAFF));
    // The second in a day: 30 minutes
    let mut w = watch_world();
    kick_and_leave(&mut w);
    w.jump(60 * 60);
    kick_and_leave(&mut w);
    w.jump(44 * 60);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    let after_44 = backs(&w);
    let mut w = watch_world();
    kick_and_leave(&mut w);
    w.jump(60 * 60);
    kick_and_leave(&mut w);
    w.jump(46 * 60);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    let after_46 = backs(&w);
    // One kick on every server counts once, wherever they come back
    assert_eq!((after_44, after_46), (1, 0), "{:?}", w.posts(fake::STAFF));
}

#[test]
fn a_pardon_means_theyre_welcome_back() {
    let mut w = watch_world();
    kick_and_leave(&mut w);
    w.jump(60);
    as_admin(&mut w, "pardon", &id('b'));
    w.jump(60);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    assert_eq!(backs(&w), 0, "{:?}", w.posts(fake::STAFF));
}

#[test]
fn a_call_to_a_channel_discord_refused_tells_them_it_reached_nobody() {
    let mut w = World::with(&[("feed.calls.enabled", "true"), ("feed.calls.cooldown_seconds", "1")]);
    w.fake.deny_in(fake::STAFF, 1 << 11, false);
    w.dispatch("CHANNEL_UPDATE", w.fake.channel(fake::STAFF));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "!calladmin help");
    w.advance(3);
    assert!(!w.fake.refused.is_empty(), "Discord refused the first");
    w.told.clear();
    w.jump(2);
    w.chat(ALPHA, &id('b'), "!calladmin help again");
    w.advance(3);
    assert!(w.tells_to(&id('b')).contains("can't reach anyone"), "{}", w.tells_to(&id('b')));
    assert!(w.posts(fake::STAFF).is_empty());
}

#[test]
fn the_keyword_calls_are_retired_said_once_and_a_word_in_chat_calls_nobody() {
    // Decided 3 December 2026: Vergil's findings read calls for staff from chat by a sentence's shape, so the bot's
    // own word list would post the same call twice. Schema 8 took the setting away and noted how many words it had
    let mut w = World::with(&[("feed.calls.enabled", "true"), ("feed.calls.words", "[\"admin pls\"]")]);
    let check = w.bot.view(&discord::Cx { db: w.db.conn(), clock: w.clock() }).problems.join("\n");
    assert!(check.contains("feed.calls.words is ignored: the bot's keyword calls are retired"), "a row brought back some other way is only said: {check}");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "ADMIN PLS he is hacking");
    w.advance(2);
    let staff = w.posts(fake::STAFF).join("\n");
    assert!(!staff.contains("is calling for an admin"), "{staff}");
    // An install the update took words from: said once, as the bot starts, then never again
    w.db.conn().execute("INSERT INTO meta (key, value) VALUES ('calls_words_retired', '2')", []).unwrap();
    for _ in 0..2 {
        let clock = w.clock();
        w.bot.boot(&discord::Cx { db: w.db.conn(), clock });
        w.settle();
    }
    let said: Vec<&String> = w.logs.iter().filter(|l| l.starts_with("The bot's keyword calls are retired")).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("feed.calls.words had 2 words") && said[0].contains("findings"), "why, said: {}", said[0]);
    w.nothing_refused();
}

#[test]
fn a_whole_name_is_found_however_many_have_it_in_theirs() {
    let mut w = World::with(&[("commands.enabled", "true"), ("reports.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 2, "Bob", &id('a'));
    w.leave(ALPHA, 2);
    w.jump(3600);
    for n in 0..30u32 {
        let player = format!("{n:064x}");
        w.join(BRAVO, 3, &format!("Bobby{n}"), &player);
        w.leave(BRAVO, 3);
    }
    let asked = w.fake.typing(fake::MOD, "kick", "player", "Bob");
    let asked = w.interact(asked);
    let choices = w.fake.answer_to(&asked).unwrap()["data"]["choices"].as_array().cloned().unwrap_or_default();
    assert!(choices[0]["name"].as_str().unwrap_or_default().starts_with("Bob aaaaaaaa"), "{choices:?}");
    let reported = w.fake.slash(fake::PLAYER, "report", None, &[("player", "Bob"), ("why", "rude")]);
    let reported = w.interact(reported);
    assert!(w.fake.answer_text(&reported).contains("Thanks"), "{}", w.fake.answer_text(&reported));
    let whom: String = w.db.conn().query_row("SELECT p.player_id FROM reports r JOIN players p ON p.id = r.player", [], |r| r.get(0)).unwrap();
    assert_eq!(whom, id('a'));
}

#[test]
fn a_forms_title_fits_and_keeps_the_start_of_their_id() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Nate The Very Long Name Indeed Of All Of Them", &id('e'));
    let mut titles = Vec::new();
    for player in [id('b'), id('e')] {
        let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &player)]);
        w.interact(opened);
        w.advance(2);
        let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
        let card = w.card(ticket);
        let form = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
        let form = w.interact(form);
        titles.push(w.fake.answer_text(&form));
    }
    assert_eq!(titles[0], "Mute: Bravo bbbbbbbb");
    assert!(titles[1].chars().count() <= 45 && titles[1].starts_with("Mute: Nate") && titles[1].ends_with(" eeeeeeee"), "the name is cut short, never the ID: {}", titles[1]);
    w.nothing_refused();
}

#[test]
fn changing_the_voice_leaves_the_cards_already_up_where_they_are() {
    let mut w = World::with(&[("commands.enabled", "true"), ("notes.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let before = w.card(ticket);
    // Every post is the bot's own (D1, D2: a part is the embed's author line), so a card made in one voice is edited in another
    w.set("personas.enabled", "false");
    let form = w.fake.press(fake::MOD, &before.id, &format!("huragok:t:{ticket}:note"));
    w.interact(form);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:note"), &[("note", "watch his voice")], Some(&before.id));
    w.interact(sent);
    w.advance(3);
    let after = w.card(ticket);
    assert_eq!(after.id, before.id, "the same card");
    assert!(after.edits > before.edits && Fake::text_of(&after).contains("watch his voice"), "{}", Fake::text_of(&after));
    assert_eq!(w.fake.in_channel(fake::STAFF).len(), 1);
    w.nothing_refused();
}

#[test]
fn a_confirmed_request_that_failed_isnt_marked_confirmed_and_one_that_went_through_is() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.requests.enabled", "true"), ("commands.enabled", "true"), ("channels.reports", "\"4001\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let asked = w.fake.slash(fake::PROBATION, "kick", None, &[("player", &id('b')), ("reason", "spam")]);
    w.interact(asked);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 1, "a request");
    let request: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.refuse = vec!["ban".to_owned(), "kick".to_owned()];
    let card = w.card(request);
    let confirm = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{request}:confirm"));
    w.interact(confirm);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'confirmed'"), 0, "the console turned it down: not confirmed");
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 1, "still waiting");
    assert_ne!(w.ticket(request).0, "closed", "its card stays open");
    w.refuse.clear();
    let card = w.card(request);
    let confirm = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{request}:confirm"));
    w.interact(confirm);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'confirmed'"), 1, "confirmed once it went through");
    assert_eq!(w.ticket(request).0, "closed");
    w.nothing_refused();
}

#[test]
fn the_pick_list_offers_a_name_a_typo_away_last_marked_and_reads_the_searchs_fields() {
    // Decided 3 December 2026: near names in Discord's pick list, so one search behaves the same everywhere
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 2, "Sentinel", &id('a'));
    w.join(ALPHA, 3, "Sentinal Two", &id('b'));
    w.join(BRAVO, 4, "Brovo", &id('c'));
    w.join(BRAVO, 5, "Charlie", &id('d'));
    let names = |w: &mut World, command: &str, typed: &str| -> Vec<String> {
        let asked = w.fake.typing(fake::MOD, command, "player", typed);
        let asked = w.interact(asked);
        w.fake.answer_to(&asked).unwrap()["data"]["choices"].as_array().cloned().unwrap_or_default().iter().map(|c| c["name"].as_str().unwrap_or_default().to_owned()).collect()
    };
    // As typed first, the near one after it and marked
    let found = names(&mut w, "kick", "sentinal");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("Sentinal Two") && !found[0].contains("near"), "{found:?}");
    assert!(found[1].starts_with("Sentinel") && found[1].ends_with("near the name typed"), "{found:?}");
    // Someone who's left, by a name a typo away
    w.leave(BRAVO, 4);
    let found = names(&mut w, "ban", "bravo");
    assert!(found.iter().any(|n| n.starts_with("Brovo") && n.ends_with("near the name typed")), "{found:?}");
    // Under 4 letters, as typed only
    let found = names(&mut w, "kick", "brv");
    assert!(found.is_empty(), "{found:?}");
    // The search's fields: who's on Bravo now
    let found = names(&mut w, "kick", "server:bravo");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("Charlie"), "{found:?}");
    // A near name picked is that player; one only typed is offered, never acted on
    let typed = w.fake.slash(fake::MOD, "warn", None, &[("player", "charlei"), ("reason", "test")]);
    let typed = w.interact(typed);
    let said = w.fake.answer_text(&typed);
    assert!(!said.contains("is warned") && said.contains("Charlie"), "{said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
    w.nothing_refused();
}
