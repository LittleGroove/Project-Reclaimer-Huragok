//! Strikes and their cards: a strike from a card (on a list that only reports, on one taken off, one that did nothing,
//! with a moderator's own words), a strike typed in game reaching the report it answers, Clear strikes taking off only
//! the strikes that joined its card, a lift just after someone else's act; the lists offered as a strike's list is
//! typed; the word lists' command hidden or public by either name. The Python version's
//! test_audit_1106_discord.py, test_word_list_reports.py and test_it_says_what_it_did.py.

use discord::fake::{self, Fake};
use vergil::{Book, Does, Step, WordRule};

use crate::world::*;

/// A world whose moderation and reports reach the staff channel, with the commands on.
fn moderating() -> World {
    World::with(&[("feed.moderation.enabled", "true"), ("feed.vergil.enabled", "true"), ("commands.enabled", "true"), ("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("reports.reporter_cooldown_seconds", "0")])
}

/// A word rule written as the GUI writes one, and Vergil reading the rules again.
fn rule(w: &mut World, id: i64, name: &str, words: &[&str], steps: &[(u32, Does)]) {
    let mut rule = WordRule::new(id, name).with_words(words.iter().copied()).with_steps(steps.iter().map(|(from, does)| Step::new(*from, *does)));
    if steps.is_empty() {
        rule = rule.reporting();
    }
    Book::new(w.db.conn()).save_rule(&rule).unwrap();
    reload(w);
}

/// A rule taken off, as the GUI takes one off.
fn take_off(w: &mut World, id: i64) {
    Book::new(w.db.conn()).remove_rule(id, w.now()).unwrap();
    reload(w);
}

fn reload(w: &mut World) {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.reload(&cx);
    w.settle_vergil();
}

/// A strike from long ago, written straight in.
fn old_strike(w: &World, player: &str, name: &str, rule: i64) {
    let key = Book::new(w.db.conn()).player_key(player, name, WALL0).unwrap();
    w.db.conn()
        .execute("INSERT INTO strikes (time, server, player, rule, step, source, evidence, by_name, does, duration) VALUES (?1, ?2, ?3, ?4, 1, 'chat', 'x', 'Vergil', 'mute', 600)", db::rusqlite::params![1000, ALPHA, key, rule])
        .unwrap();
}

/// The strikes standing, by their list's name.
fn standing(w: &World) -> Vec<(String, i64)> {
    w.db.conn()
        .prepare("SELECT r.name, COUNT(*) FROM strikes s JOIN word_rules r ON r.id = s.rule WHERE s.pardoned IS NULL GROUP BY r.name ORDER BY r.name")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn press(w: &mut World, ticket: i64, who: &str, action: &str) -> serde_json::Value {
    let card = w.card(ticket);
    let interaction = w.fake.press(who, &card.id, &format!("huragok:t:{ticket}:{action}"));
    w.interact(interaction)
}

/// A form sent from a card's button.
fn fill(w: &mut World, ticket: i64, who: &str, action: &str, fields: &[(&str, &str)]) -> serde_json::Value {
    let card = w.card(ticket);
    let sent = w.fake.submit(who, &format!("huragok:f:{ticket}:{action}"), fields, Some(&card.id));
    let sent = w.interact(sent);
    w.advance(3);
    sent
}

/// The choices a form's first pick box offers.
fn offered(form: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    for row in form["data"]["components"].as_array().cloned().unwrap_or_default() {
        let inner = if row["component"].is_object() { vec![row["component"].clone()] } else { row["components"].as_array().cloned().unwrap_or_default() };
        for c in inner {
            for o in c["options"].as_array().cloned().unwrap_or_default() {
                found.push(o["value"].as_str().unwrap_or("").to_owned());
            }
        }
    }
    found
}

/// Alice reported by Bravo: the report's card.
fn alice_reported(w: &mut World) -> i64 {
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice slurring in voice");
    w.advance(2);
    w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'")
}

#[test]
fn a_strike_on_a_list_that_only_reports_does_nothing_and_the_strike_button_offers_only_lists_a_strike_does_something_on() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Kick(Some(3600))), (2, Does::Kick(Some(86_400))), (3, Does::Ban)]);
    rule(&mut w, 2, "rude", &["rudeword"], &[]);
    rule(&mut w, 3, "gone", &["oldword"], &[(1, Does::Mute(600))]);
    take_off(&mut w, 3);
    w.join(ALPHA, 2, "Mod", &id('e'));
    w.rank(&id('e'), "Mod", "moderator");
    let ticket = alice_reported(&mut w);
    w.chat(ALPHA, &id('e'), "!strike Alice rude");
    w.advance(2);
    assert!(w.tells_to(&id('e')).contains("only reports"), "{}", w.tells_to(&id('e')));
    assert!(standing(&w).is_empty(), "no strike");
    assert!(!w.sent.iter().any(|(_, line)| ["kick", "ban", "mute"].contains(&line.split(' ').next().unwrap_or(""))), "nothing in game: {:?}", w.sent);
    let form = press(&mut w, ticket, fake::MOD, "strike");
    let form = w.fake.answer_to(&form).unwrap();
    assert_eq!(form["type"], 9, "{form}");
    assert_eq!(offered(&form), vec!["slurs".to_owned()], "a list that only reports, or one taken off, isn't a strike's");
    w.nothing_refused();
}

#[test]
fn a_cards_strike_on_a_list_taken_off_while_its_form_was_open_says_so_names_the_lists_and_shows_no_id() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(86_400))]);
    rule(&mut w, 2, "insults", &["meanword"], &[(1, Does::Mute(600))]);
    let ticket = alice_reported(&mut w);
    press(&mut w, ticket, fake::MOD, "strike");
    take_off(&mut w, 1);
    let sent = fill(&mut w, ticket, fake::MOD, "strike", &[("rule", "slurs"), ("why", "said a bad name in voice")]);
    let said = w.fake.answer_text(&sent);
    assert!(said.contains("slurs") && said.contains("insults"), "says so, and which lists there are: {said}");
    assert!(!said.contains(&id('c')[..20]), "no whole ID: {said}");
    assert!(standing(&w).is_empty(), "no strike");
    w.nothing_refused();
}

#[test]
fn clear_strikes_on_a_card_whose_list_was_taken_off_clears_only_that_list() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(86_400))]);
    rule(&mut w, 2, "insults", &["meanword"], &[(1, Does::Mute(600)), (2, Does::Mute(3600)), (3, Does::Mute(86_400))]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    old_strike(&w, &id('c'), "Alice", 2);
    old_strike(&w, &id('c'), "Alice", 2);
    w.chat(ALPHA, &id('c'), "you badword");
    w.advance(3);
    assert_eq!(standing(&w), vec![("insults".to_owned(), 2), ("slurs".to_owned(), 1)]);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind LIKE 'vergil-%'");
    assert!(Fake::buttons_of(&w.card(ticket)).contains(&"pardonstrike".to_owned()), "{:?}", Fake::buttons_of(&w.card(ticket)));
    take_off(&mut w, 1);
    press(&mut w, ticket, fake::ADMIN, "pardonstrike");
    w.advance(3);
    assert_eq!(standing(&w), vec![("insults".to_owned(), 2)], "only the card's list, never every strike they have");
    w.nothing_refused();
}

#[test]
fn a_card_that_heard_a_word_clears_only_the_strikes_that_joined_it() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(86_400))]);
    rule(&mut w, 2, "insults", &["meanword"], &[(1, Does::Mute(600))]);
    rule(&mut w, 3, "rude", &["rudeword"], &[]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    old_strike(&w, &id('c'), "Alice", 1);
    w.chat(ALPHA, &id('c'), "what a rudeword thing");
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'vergil-heard'");
    assert!(!Fake::buttons_of(&w.card(ticket)).contains(&"pardonstrike".to_owned()), "only heard: nothing of its own to clear");
    w.advance(11);
    w.chat(ALPHA, &id('c'), "meanword");
    w.advance(3);
    assert_eq!(standing(&w), vec![("insults".to_owned(), 1), ("slurs".to_owned(), 1)]);
    let tickets = w.count("SELECT COUNT(*) FROM tickets");
    assert_eq!(tickets, 1, "the strike joins the card");
    assert!(Fake::buttons_of(&w.card(ticket)).contains(&"pardonstrike".to_owned()), "{:?}", Fake::buttons_of(&w.card(ticket)));
    press(&mut w, ticket, fake::ADMIN, "pardonstrike");
    w.advance(3);
    assert_eq!(standing(&w), vec![("slurs".to_owned(), 1)], "yesterday's strike stands");
    w.nothing_refused();
}

#[test]
fn a_rule_keeps_its_card_for_clear_strikes_whatever_its_name_is_written_with() {
    let mut w = moderating();
    rule(&mut w, 7, "hate_speech", &["badword"], &[(1, Does::Mute(3600))]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.chat(ALPHA, &id('c'), "badword");
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind LIKE 'vergil-%'");
    // The card holds the rule by its id, which no markdown or rename can change
    let kept: String = w.db.conn().query_row("SELECT json_extract(card, '$.rule') FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert_eq!(kept, "7");
    assert!(Fake::text_of(&w.card(ticket)).contains("hate"), "{}", Fake::text_of(&w.card(ticket)));
    press(&mut w, ticket, fake::ADMIN, "pardonstrike");
    w.advance(3);
    assert!(standing(&w).is_empty(), "cleared, that rule and no other");
}

#[test]
fn a_strike_that_did_nothing_says_so_and_changes_nothing_on_the_card() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(3600)), (2, Does::Ban)]);
    let ticket = alice_reported(&mut w);
    // An earlier strike, so the next is the ban for good, which only admins give
    let key = Book::new(w.db.conn()).player_key(&id('c'), "Alice", WALL0).unwrap();
    w.db.conn().execute("INSERT INTO strikes (time, server, player, rule, step, source, evidence, by_name, does, duration) VALUES (?1, ?2, ?3, 1, 1, 'chat', 'x', 'Vergil', 'mute', 3600)", db::rusqlite::params![w.now(), ALPHA, key]).unwrap();
    press(&mut w, ticket, fake::MOD, "strike");
    let sent = fill(&mut w, ticket, fake::MOD, "strike", &[("rule", "slurs"), ("why", "voice")]);
    let said = w.fake.answer_text(&sent);
    assert!(said.contains("admin"), "goes to the admins: {said}");
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes"), 1, "no strike given");
    assert!(!w.sent.iter().any(|(_, line)| line.starts_with("ban ")), "{:?}", w.sent);
    assert_eq!(w.count("SELECT upheld FROM reports"), 0, "the report isn't acted on");
    assert_eq!(w.ticket(ticket).0, "open");
    w.nothing_refused();
}

#[test]
fn a_strike_typed_in_game_reaches_the_report_it_answers() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(3600))]);
    let ticket = alice_reported(&mut w);
    w.join(ALPHA, 2, "Mod", &id('e'));
    w.rank(&id('e'), "Mod", "moderator");
    w.chat(ALPHA, &id('e'), "!strike Alice slurs slurring in voice");
    w.advance(3);
    let lines: String = w.db.conn().query_row("SELECT group_concat(text, '|') FROM ticket_lines WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(lines.contains("strike") && lines.contains("slurring in voice"), "{lines}");
    assert_eq!(w.count("SELECT upheld FROM reports"), 1);
    assert_eq!(w.ticket(ticket).0, "active");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind LIKE 'vergil-%'"), 0, "no second card for the one incident");
    w.nothing_refused();
}

#[test]
fn what_a_moderator_writes_on_a_strike_is_on_the_card_in_what_they_read_and_the_record_is_the_members() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(3600)), (2, Does::Kick(Some(3600)))]);
    let ticket = alice_reported(&mut w);
    press(&mut w, ticket, fake::ADMIN, "strike");
    fill(&mut w, ticket, fake::ADMIN, "strike", &[("rule", "slurs"), ("why", "slurring in voice")]);
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes"), 1);
    let lines: String = w.db.conn().query_row("SELECT group_concat(text, '|') FROM ticket_lines WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(lines.contains("slurring in voice"), "on the card: {lines}");
    assert!(w.told.iter().any(|(_, p, t)| *p == id('c') && t.contains("slurring in voice")) || w.sent.iter().any(|(_, l)| l.contains("slurring in voice")), "what they read: {:?} {:?}", w.told, w.sent);
    let member: Option<String> = w.db.conn().query_row("SELECT by_member FROM actions WHERE kind = 'mute'", [], |r| r.get(0)).unwrap();
    assert_eq!(member.as_deref(), Some(fake::ADMIN), "the member's, never Vergil's own");
    w.nothing_refused();
}

#[test]
fn someone_elses_act_a_moment_ago_stops_a_lift_once_and_pressed_again_its_meant() {
    let mut w = moderating();
    w.join(ALPHA, 3, "Alice", &id('c'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('c'))]);
    w.interact(opened);
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets");
    // Another moderator mutes her in game, a moment ago
    w.join(ALPHA, 2, "First Mod", &id('e'));
    w.rank(&id('e'), "First Mod", "moderator");
    w.chat(ALPHA, &id('e'), "!mute Alice 7d spam");
    w.advance(1);
    let before = w.sent.iter().filter(|(_, l)| l.starts_with("unmute")).count();
    let first = press(&mut w, ticket, fake::ADMIN, "unmute");
    let told = w.fake.answer_text(&first);
    assert!(told.contains("First Mod") && told.contains("Alice `cccccccc`") && told.contains("a moment ago") && told.contains("Nothing was done"), "{told}");
    assert_eq!(w.sent.iter().filter(|(_, l)| l.starts_with("unmute")).count(), before);
    press(&mut w, ticket, fake::ADMIN, "unmute");
    w.advance(2);
    assert!(w.sent.iter().filter(|(_, l)| l.starts_with("unmute")).count() > before, "pressed again, it's meant: {:?}", w.sent);
    w.nothing_refused();
}

#[test]
fn a_name_vergil_asks_about_banned_another_way_closes_its_card() {
    let mut w = moderating();
    rule(&mut w, 1, "rude", &["rudeword"], &[]);
    w.join(ALPHA, 4, "Rudeword", &id('b'));
    w.advance(3);
    let asked = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'vergil-name-asked'");
    assert!(Fake::buttons_of(&w.card(asked)).contains(&"banthename".to_owned()));
    w.join(ALPHA, 1, "Faculty", &id('a'));
    w.rank(&id('a'), "Faculty", "faculty");
    w.chat(ALPHA, &id('a'), "!banname Rudeword");
    w.advance(3);
    assert_eq!(w.ticket(asked).0, "closed", "decided in game: its card is done");
    w.nothing_refused();
}

/// The commands registered in the fake's Discord, by name.
fn registered(w: &World) -> Vec<String> {
    w.fake.commands.values().flatten().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect()
}

#[test]
fn the_word_lists_command_is_hidden_or_public_by_either_of_its_names() {
    let w = World::with(&[("commands.enabled", "true")]);
    assert!(registered(&w).contains(&"bannedwords".to_owned()), "{:?}", registered(&w));
    for hidden in ["bannedwords", "rules"] {
        let w = World::with(&[("commands.enabled", "true"), ("commands.hidden", &format!("[\"{hidden}\"]"))]);
        assert!(!registered(&w).contains(&"bannedwords".to_owned()), "hidden as {hidden}");
        assert!(registered(&w).contains(&"kick".to_owned()), "and only it");
    }
    let mut w = World::with(&[("commands.enabled", "true"), ("commands.public", "[\"bannedwords\"]")]);
    let asked = w.fake.slash(fake::MOD, "bannedwords", None, &[]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert_eq!(answer["data"]["flags"].as_u64().unwrap_or(0) & 64, 0, "public by its name here: {answer}");
}

/// What a command's list box offers as staff type into it: (value, what it says), with a player picked or not.
fn lists_offered(w: &mut World, user: &str, command: &str, typed: &str, player: Option<&str>) -> Vec<(String, String)> {
    let mut asked = w.fake.typing(user, command, "rule", typed);
    if let Some(player) = player {
        asked["data"]["options"] = serde_json::json!([{"name": "player", "type": 3, "value": player}, {"name": "rule", "type": 3, "value": typed, "focused": true}]);
    }
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap_or_else(|| panic!("{command} answered nothing"));
    assert_eq!(answer["type"], 8, "{answer}");
    answer["data"]["choices"].as_array().cloned().unwrap_or_default().iter().map(|c| (c["value"].as_str().unwrap_or("").to_owned(), c["name"].as_str().unwrap_or("").to_owned())).collect()
}

fn values(offered: &[(String, String)]) -> Vec<&str> {
    offered.iter().map(|(v, _)| v.as_str()).collect()
}

#[test]
fn strike_and_clearstrikes_offer_the_lists_there_are_with_what_a_strike_would_do() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(86_400)), (2, Does::Mute(3 * 86_400)), (3, Does::Kick(Some(3600))), (5, Does::Ban)]);
    rule(&mut w, 2, "rude", &["rudeword"], &[]);
    rule(&mut w, 3, "insults", &["meanword"], &[(1, Does::Mute(600))]);
    reload(&mut w);
    w.advance(3);
    let registered: Vec<serde_json::Value> = w.fake.commands.values().flatten().cloned().collect();
    for name in ["strike", "clearstrikes"] {
        let command = registered.iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("{name} registered"));
        let rule = command["options"].as_array().unwrap().iter().find(|o| o["name"] == "rule").unwrap_or_else(|| panic!("{name}: {command}"));
        assert_eq!(rule["autocomplete"], true, "{name}");
    }
    // Nobody picked: each list a strike does something on, with its first steps, then name (rude only reports)
    let offered = lists_offered(&mut w, fake::MOD, "strike", "", None);
    assert_eq!(values(&offered), ["slurs", "insults", "name"]);
    assert!(offered[0].1.starts_with("slurs · 1st: muted for 1 day; 2nd: muted for 3 days; 3rd and 4th: kicked for 1 hour"), "{}", offered[0].1);
    assert_eq!(values(&lists_offered(&mut w, fake::MOD, "strike", "sl", None)), ["slurs"], "as it's typed");
    // Someone picked: what a strike would do to them now
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.chat(ALPHA, &id('c'), "badword");
    w.advance(3);
    let alice = id('c');
    let offered = lists_offered(&mut w, fake::MOD, "strike", "", Some(&alice));
    assert_eq!(offered[0].1, "slurs · Strike 2: muted for 3 days");
    assert_eq!(offered[1].1, "insults · Strike 1: muted for 10 minutes");
    // Clearing: the lists they have strikes on, then all; every list before anyone's picked
    let offered = lists_offered(&mut w, fake::ADMIN, "clearstrikes", "", Some(&alice));
    assert_eq!(offered.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["slurs · 1 strike", "all · every strike they have (1)"]);
    assert_eq!(values(&lists_offered(&mut w, fake::ADMIN, "clearstrikes", "", None)), ["slurs", "rude", "insults", "all"]);
    // Not staff: nothing
    assert!(lists_offered(&mut w, fake::PLAYER, "strike", "", None).is_empty());
    assert!(lists_offered(&mut w, fake::PLAYER, "clearstrikes", "", None).is_empty());
    w.nothing_refused();
}

#[test]
fn name_and_all_are_offered_however_many_lists_there_are() {
    let mut w = moderating();
    for n in 0..30 {
        rule(&mut w, n + 1, &format!("list{n:02}"), &[&format!("word{n}")], &[(1, Does::Kick(Some(86_400)))]);
    }
    w.advance(3);
    let strike = lists_offered(&mut w, fake::MOD, "strike", "", None);
    let clear = lists_offered(&mut w, fake::ADMIN, "clearstrikes", "", None);
    assert_eq!((strike.len(), clear.len()), (25, 25), "Discord's most");
    assert_eq!((strike[24].0.as_str(), clear[24].0.as_str()), ("name", "all"), "never cut off the end");
    assert_eq!(values(&lists_offered(&mut w, fake::MOD, "strike", "list29", None)), ["list29"]);
}

#[test]
fn a_word_list_comes_whole_and_private_over_as_many_messages_as_it_takes() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    let many: Vec<String> = (0..400).map(|n| format!("longwordnumber{n:04}")).collect();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Kick(Some(3600)))]);
    rule(&mut w, 2, "many", &many.iter().map(String::as_str).collect::<Vec<_>>(), &[(1, Does::Mute(86_400))]);
    let asked = w.fake.slash(fake::MOD, "bannedwords", None, &[("words", "many")]);
    let asked = w.interact(asked);
    w.advance(10);
    let token = asked["token"].as_str().unwrap().to_owned();
    let first = w.fake.answer_to(&asked).unwrap();
    let mut sent = vec![first["data"].clone()];
    sent.extend(w.fake.followups.iter().filter(|(t, _)| *t == token).map(|(_, body)| body.clone()));
    assert!(sent.len() > 3, "over several messages: {}", sent.len());
    assert!(sent.iter().all(|one| one["content"].as_str().unwrap_or("").chars().count() <= 2000 && one["flags"].as_u64().unwrap_or(0) & 64 != 0), "each private, each a message Discord takes");
    assert!(sent.iter().all(|one| one.get("attachments").is_none()), "never a file");
    let text: String = sent.iter().map(|one| one["content"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("muted for 1 day"), "{}", &text[..200.min(text.len())]);
    for word in &many {
        assert!(text.contains(word.as_str()), "{word} missing from {} pages, {} chars, ending {:?}", sent.len(), text.len(), &text[text.len() - 120..]);
    }
    // Anything else long is cut as before: only the lists come whole
    w.nothing_refused();
}

#[test]
fn someone_quoting_a_word_in_a_report_isnt_struck_once_a_minute_and_with_no_discord_its_chat() {
    let mut w = moderating();
    rule(&mut w, 1, "slurs", &["badword"], &[(1, Does::Mute(3600))]);
    assert!(w.bot_commands.contains(&"report".to_owned()), "the bot takes !report: {:?}", w.bot_commands);
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "!report Alice she keeps calling me a badword");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports"), 1, "the report's made");
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes"), 0, "whoever's telling the staff isn't struck for what they're reporting");
    w.chat(ALPHA, &id('b'), "!report Alice badword badword");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes"), 1, "once a minute at most: line after line, it's a way round the list");
    // With no Discord to tell, it's chat with a ! on it
    w.set("reports.enabled", "false");
    assert!(!w.bot_commands.contains(&"report".to_owned()));
    w.jump(3600);
    w.chat(ALPHA, &id('a'), "!report Bravo badword");
    w.advance(3);
    let alice = format!("SELECT COUNT(*) FROM strikes WHERE player = (SELECT id FROM players WHERE player_id = '{}')", id('a'));
    assert_eq!(w.count(&alice), 1, "with no Discord, a report line is chat");
}

/// An answer and its follow-ups, as one text.
fn whole_answer(w: &World, asked: &serde_json::Value) -> (usize, String) {
    let token = asked["token"].as_str().unwrap().to_owned();
    let first = w.fake.answer_to(asked).unwrap();
    let mut sent = vec![first["data"].clone()];
    sent.extend(w.fake.followups.iter().filter(|(t, _)| *t == token).map(|(_, body)| body.clone()));
    assert!(sent.iter().all(|one| one["content"].as_str().unwrap_or("").chars().count() <= 2000 && one["flags"].as_u64().unwrap_or(0) & 64 != 0), "each private, each a message Discord takes");
    (sent.len(), sent.iter().map(|one| one["content"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>().join("\n"))
}

#[test]
fn every_list_and_every_banned_name_come_whole_from_discord_and_in_game_only_in_short() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    let many: Vec<String> = (0..400).map(|n| format!("longwordnumber{n:04}")).collect();
    rule(&mut w, 1, "slurs", &["badword", "rudeword", "-rudewordfan"], &[(1, Does::Kick(Some(3600))), (2, Does::Ban)]);
    rule(&mut w, 2, "many", &many.iter().map(String::as_str).collect::<Vec<_>>(), &[(1, Does::Mute(86_400))]);
    rule(&mut w, 3, "watch", &["sus"], &[]);
    {
        let book = Book::new(w.db.conn());
        for n in 0..300 {
            let name = format!("Banned Name {n:03}");
            book.ban_name(&name, &vergil::text::plain_name(&name), "Host", "", WALL0).unwrap();
        }
    }
    reload(&mut w);
    let asked = w.fake.slash(fake::MOD, "bannedwords", None, &[]);
    let asked = w.interact(asked);
    w.advance(20);
    let (pages, text) = whole_answer(&w, &asked);
    assert!(pages > 3, "over several messages: {pages}");
    assert!(many.iter().all(|word| text.contains(word.as_str())), "every word of every list, with no list named");
    assert!(text.contains("badword, rudeword, -rudewordfan") && text.contains("Only reports") && text.contains("kicked as they join"), "{}", &text[..300.min(text.len())]);
    let asked = w.fake.slash(fake::MOD, "bannednames", None, &[]);
    let asked = w.interact(asked);
    w.advance(20);
    let (_, text) = whole_answer(&w, &asked);
    assert!((0..300).all(|n| text.contains(&format!("Banned Name {n:03}"))), "every name");
    assert!(text.contains("300 banned names") && text.contains("unbanname @number"), "{}", &text[..200.min(text.len())]);
    // In game, chat holds only so much: each list in short, the latest names
    w.join(ALPHA, 2, "Mod", &id('e'));
    w.rank(&id('e'), "Mod", "moderator");
    w.chat(ALPHA, &id('e'), "!rules");
    w.chat(ALPHA, &id('e'), "!bannames");
    w.advance(3);
    let told = w.tells_to(&id('e'));
    assert!(told.contains("many (400 words)") && !told.contains("longwordnumber0001") && !told.contains("Banned Name 000"), "{}", &told[..400.min(told.len())]);
    w.nothing_refused();
}
