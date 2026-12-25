//! Reports: who can be reported and by whom, what goes on the report's card, moderators in game told, a reported
//! player dealt with in game, names typed in full or in part, a message reported, a report acted on finishing itself;
//! appeals brought back or lifted against Vergil; a server faulted after its crash. The Python version's
//! test_reports.py, test_a_working_day.py and the appeals of test_it_says_what_it_did.py.

use discord::fake::{self, Fake};
use serde_json::json;

use crate::world::*;

/// A world taking reports (into the staff channel), with no wait between a reporter's reports.
fn reporting(settings: &[(&str, &str)]) -> World {
    let mut all = vec![("reports.enabled", "true"), ("channels.reports", "\"4001\""), ("commands.enabled", "true"), ("reports.reporter_cooldown_seconds", "0")];
    all.extend_from_slice(settings);
    World::with(&all)
}

/// The report cards, oldest first.
fn report_cards(w: &World) -> Vec<String> {
    let numbers: Vec<i64> = w.db.conn().prepare("SELECT id FROM tickets WHERE kind LIKE 'reports-%' ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    numbers.into_iter().map(|n| Fake::text_of(&w.card(n))).collect()
}

#[test]
fn staff_can_be_reported_never_yourself_and_someone_who_just_left_still_can() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 1, "Faculty", &id('a'));
    w.rank(&id('a'), "Faculty", "faculty");
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    // Staff too: nobody's above being reported
    w.chat(ALPHA, &id('c'), "!report Faculty abusing their powers");
    w.advance(2);
    let cards = report_cards(&w);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(cards[0].contains("reported **Faculty** `aaaaaaaa`"), "{}", cards[0]);
    // Never yourself
    w.chat(ALPHA, &id('c'), "!report Alice");
    w.advance(2);
    assert!(w.told.last().is_some_and(|(_, p, t)| *p == id('c') && t.contains("yourself")), "{:?}", w.told.last());
    assert_eq!(report_cards(&w).len(), 1, "no card for that");
    // Someone who's just left: by their name, as they were seen
    w.leave(ALPHA, 3);
    w.advance(1);
    w.chat(ALPHA, &id('d'), "!report Alice was cheating");
    w.advance(2);
    let cards = report_cards(&w);
    assert_eq!(cards.len(), 2, "{cards:?}");
    assert!(cards[1].contains("reported **Alice** `cccccccc`") && cards[1].contains("was cheating"), "{}", cards[1]);
    w.nothing_refused();
}

#[test]
fn reports_from_only_discord_leaves_report_out_of_the_game() {
    let mut w = reporting(&[("reports.from", "[\"discord\"]")]);
    assert!(!w.bot_commands.contains(&"report".to_owned()), "not offered in game: {:?}", w.bot_commands);
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice");
    w.advance(2);
    assert!(w.tells_to(&id('d')).contains("Unknown command"), "{}", w.tells_to(&id('d')));
    assert!(report_cards(&w).is_empty());
    // From Discord it still is
    let typed = w.fake.slash(fake::PLAYER, "report", None, &[("player", &id('c'))]);
    let typed = w.interact(typed);
    assert!(w.fake.answer_text(&typed).starts_with("Thanks"), "{}", w.fake.answer_text(&typed));
    assert_eq!(report_cards(&w).len(), 1);
}

#[test]
fn a_reporters_record_shows_on_their_next_report() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 1, "Faculty", &id('a'));
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice");
    w.advance(2);
    assert!(report_cards(&w)[0].contains("**Bravo** `dddddddd` [Alpha] (their first report) reported **Alice** `cccccccc`"), "{}", report_cards(&w)[0]);
    w.chat(ALPHA, &id('d'), "!report Faculty");
    w.advance(2);
    let cards = report_cards(&w);
    assert_eq!(cards.len(), 2);
    assert!(cards[1].contains("**Bravo** `dddddddd` [Alpha] (1 report, 0 acted on) reported **Faculty** `aaaaaaaa`"), "{}", cards[1]);
}

#[test]
fn a_reported_player_dealt_with_in_game_is_on_the_reports_card_and_counts_as_acted_on() {
    let mut w = reporting(&[("feed.moderation.enabled", "true")]);
    w.join(ALPHA, 2, "Mod", &id('e'));
    w.rank(&id('e'), "Mod", "moderator");
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice");
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let logs_before = w.posts(fake::LOGS).len();
    w.chat(ALPHA, &id('e'), "!mute Alice 10m spam");
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM reports WHERE upheld = 1"), 1, "Bravo's report counts as acted on");
    let card = Fake::text_of(&w.card(ticket));
    assert!(card.contains("Mod") && card.contains("muted them"), "{card}");
    assert_eq!(w.posts(fake::LOGS).len(), logs_before, "one incident, one card: {:?}", w.posts(fake::LOGS));
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets"), 1, "{:?}", w.posts(fake::STAFF));
    w.nothing_refused();
}

#[test]
fn moderators_in_game_hear_of_a_report_unless_the_setting_says_not_to() {
    for tell in [true, false] {
        let mut w = reporting(&[("reports.tell_in_game", if tell { "true" } else { "false" })]);
        w.join(ALPHA, 2, "Mod", &id('e'));
        w.rank(&id('e'), "Mod", "moderator");
        w.join(BRAVO, 3, "Alice", &id('c'));
        w.join(BRAVO, 4, "Bravo", &id('d'));
        w.chat(BRAVO, &id('d'), "!report Alice shouting in voice");
        w.advance(2);
        let told = w.tells_to(&id('e'));
        assert_eq!(told.contains("reported Alice") && told.contains("shouting"), tell, "tell_in_game {tell}: {told}");
        assert!(!w.tells_to(&id('c')).contains("reported Alice"), "never the reported player");
    }
}

#[test]
fn from_discord_a_name_in_full_finds_someone_whos_left_and_part_of_one_searches_only_whos_on() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.leave(ALPHA, 3);
    w.advance(1);
    let part = w.fake.slash(fake::PLAYER, "report", None, &[("player", "ali")]);
    let part = w.interact(part);
    assert!(w.fake.answer_text(&part).contains("has been seen here"), "{}", w.fake.answer_text(&part));
    assert!(report_cards(&w).is_empty());
    let whole = w.fake.slash(fake::PLAYER, "report", None, &[("player", "alice")]);
    let whole = w.interact(whole);
    assert!(w.fake.answer_text(&whole).starts_with("Thanks"), "{}", w.fake.answer_text(&whole));
    w.advance(2);
    let cards = report_cards(&w);
    assert_eq!(cards.len(), 1);
    assert!(cards[0].contains("reported **Alice** `cccccccc`"), "{}", cards[0]);
    w.nothing_refused();
}

#[test]
fn a_right_click_reports_a_message_with_what_it_said_and_only_discuss_and_dismiss() {
    let mut w = reporting(&[]);
    // Someone's message in the staff channel, as Discord resolves it for a right-click (its words come with it,
    // Message Content or not)
    let message = w.fake.next_id();
    let mut clicked = w.fake.slash(fake::PLAYER, "Report message", None, &[]);
    clicked["data"] = json!({
        "id": "9", "name": "Report message", "type": 3, "target_id": message,
        "resolved": {"messages": {message.clone(): {"id": message, "channel_id": fake::STAFF, "content": "come and fight me", "author": {"id": "3999", "username": "loudmouth"}}}},
    });
    let clicked = w.interact(clicked);
    let form = w.fake.answer_to(&clicked).unwrap();
    assert_eq!(form["type"], 9, "a form: why");
    let custom = form["data"]["custom_id"].as_str().unwrap().to_owned();
    let sent = w.fake.submit(fake::PLAYER, &custom, &[("why", "threats")], None);
    let sent = w.interact(sent);
    assert!(w.fake.answer_text(&sent).contains("the staff have your report."), "{}", w.fake.answer_text(&sent));
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-message'");
    let card = w.card(ticket);
    let text = Fake::text_of(&card);
    assert!(text.contains("reported a message by") && text.contains("threats"), "{text}");
    assert!(text.contains("loudmouth") && text.contains("come and fight me"), "who wrote it and what it said: {text}");
    assert_eq!(Fake::buttons_of(&card), vec!["thread".to_owned(), "dismiss".to_owned()], "no player here to act on");
    w.nothing_refused();
}

/// A ban appealed: the player banned by an admin from Discord, then their appeal.
fn appealed(w: &mut World) -> i64 {
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, "ban", &format!("{} cheating", id('b')));
    w.settle_vergil();
    w.leave(ALPHA, 4);
    appeal(w, "ban", "one");
    w.count("SELECT MAX(id) FROM tickets WHERE kind = 'appeals-made'")
}

/// Bravo's appeal sent, with what they wrote.
fn appeal(w: &mut World, about: &str, wrote: &str) {
    let asked = w.fake.slash(fake::PLAYER, "appeal", None, &[("who", "Bravo")]);
    w.interact(asked);
    let sent = w.fake.submit(fake::PLAYER, &format!("huragok:appeal:{}:{about}:0", id('b')), &[("q0", wrote)], None);
    w.interact(sent);
    w.advance(2);
}

#[test]
fn a_new_appeal_on_a_decided_card_brought_back_is_a_new_card_with_its_own_words() {
    let mut w = World::with(&[("appeals.enabled", "true"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true"), ("notes.enabled", "true"), ("appeals.cooldown_days", "0")]);
    let first = appealed(&mut w);
    let card = w.card(first);
    let deny = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{first}:deny"));
    w.interact(deny);
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{first}:appealdeny"), &[("why", "no"), ("again", "usual")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    // Someone acts on the card: it's back
    let card = w.card(first);
    let note = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{first}:note"));
    w.interact(note);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{first}:note"), &[("note", "said sorry in game")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    appeal(&mut w, "ban", "two");
    let second = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'appeals-made'");
    assert_ne!(second, first, "a card of its own");
    assert!(Fake::text_of(&w.card(second)).contains("two"), "with what they wrote: {}", Fake::text_of(&w.card(second)));
    w.nothing_refused();
}

#[test]
fn an_appeal_lifted_against_vergils_mute_takes_its_strike_off() {
    // Mutes appealable (appeals.for is bans alone by default): the form is checked again as it's sent (C16)
    let mut w = World::with(&[("appeals.enabled", "true"), ("appeals.for", "[\"ban\", \"mute\"]"), ("channels.appeals", "\"4001\""), ("commands.enabled", "true")]);
    let rule = vergil::WordRule::new(1, "slurs").with_words(["badword"]).with_steps([vergil::Step::new(1, vergil::Does::Mute(3600))]);
    vergil::Book::new(w.db.conn()).save_rule(&rule).unwrap();
    let clock = w.clock();
    w.vergil.reload(&vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles });
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "you badword");
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes WHERE pardoned IS NULL"), 1, "Vergil's strike, and its mute");
    appeal(&mut w, "mute", "it was a joke between mates");
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'appeals-made'");
    let card = w.card(ticket);
    let lift = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:lift"));
    w.interact(lift);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM appeals WHERE outcome = 'lifted'"), 1);
    let by: Option<String> = w.db.conn().query_row("SELECT pardoned_by FROM strikes", [], |r| r.get(0)).unwrap();
    assert!(by.is_some_and(|b| b.contains("Ada")), "the strike's off, by whoever lifted it");
    w.nothing_refused();
}

#[test]
fn a_report_acted_on_files_itself_after_acted_after_hours() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    w.join(ALPHA, 4, "Bravo", &id('d'));
    w.chat(ALPHA, &id('d'), "!report Alice spamming");
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let card = w.card(ticket);
    let mute = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:mute"));
    w.interact(mute);
    let sent = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:mute"), &[("time", "1h"), ("why", "spam")], Some(&card.id));
    w.interact(sent);
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "active", "acted on");
    w.jump(23 * 3600);
    w.advance(5);
    assert_eq!(w.ticket(ticket).0, "active", "not before its hours");
    w.jump(2 * 3600);
    w.advance(65);
    assert_eq!(w.ticket(ticket).0, "stale", "acted on and left: it finishes itself after reports.acted_after_hours");
    w.nothing_refused();
}

#[test]
fn faulted_after_a_crash_changes_the_top_of_its_card_and_pings() {
    let mut w = World::with(&[("feed.alerts.enabled", "true"), ("channels.huragok-logs", "\"4003\"")]);
    w.db.conn().execute("INSERT INTO discord_kinds (kind, ping) VALUES ('alerts-faulted', ?1)", [format!("[\"{}\"]", fake::ADMIN_ROLE)]).unwrap();
    w.advance(3);
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", serde_json::json!({"why": "exit code 3"}));
    w.advance(2);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind LIKE 'alerts-%'");
    let retry = w.now() + 600;
    w.server(ALPHA, "server.faulted", serde_json::json!({"reason": "5 starts in a row failed", "retry_at": retry}));
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind LIKE 'alerts-%'"), 1, "the one incident");
    let kind: String = w.db.conn().query_row("SELECT kind FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert_eq!(kind, "alerts-faulted");
    let line: String = w.db.conn().query_row("SELECT json_extract(card, '$.line') FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
    assert!(line.contains("keeps failing") && line.contains(&format!("<t:{retry}:R>")), "{line}");
    assert!(Fake::text_of(&w.card(ticket)).contains("keeps failing"), "the card's top: {}", Fake::text_of(&w.card(ticket)));
    let ping = format!("<@&{}>", fake::ADMIN_ROLE);
    assert!(w.fake.messages.iter().any(|m| m.body["content"].as_str().is_some_and(|c| c.contains(&ping))), "pinged");
    w.nothing_refused();
}

/// A report's lines, as its card keeps them.
fn lines_of(w: &World, ticket: i64) -> String {
    w.db.conn().query_row("SELECT COALESCE(group_concat(text, '\n'), '') FROM ticket_lines WHERE ticket = ?1", [ticket], |r| r.get(0)).unwrap()
}

#[test]
fn a_clip_with_a_report_is_kept_where_its_card_will_end_up_and_linked() {
    let mut w = reporting(&[("channels.logs", &format!("\"{}\"", fake::LOGS))]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    let sent = w.fake.slash_with_file(fake::PLAYER, "report", &[("player", &id('c')), ("why", "screaming")], ("proof", "clip.mp4", "video/mp4", b"the clip itself"));
    let sent = w.interact(sent);
    assert!(w.fake.answer_text(&sent).contains("the staff have your report"), "{}", w.fake.answer_text(&sent));
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let kept: Vec<_> = w.fake.messages.iter().filter(|m| w.fake.uploads.iter().any(|(_, message, _, _)| *message == m.id)).cloned().collect();
    assert_eq!(kept.len(), 1, "the clip posted once: {:?}", w.fake.uploads);
    assert_eq!(kept[0].channel, fake::LOGS, "where the card will end up, so it isn't left behind when the card goes");
    let lines = lines_of(&w, ticket);
    assert!(lines.contains(&format!("[clip.mp4](https://discord.com/channels/{}/{}/{})", fake::GUILD, fake::LOGS, kept[0].id)), "{lines}");
    assert!(Fake::text_of(&w.card(ticket)).contains("clip.mp4"), "on the card");
    w.nothing_refused();
}

#[test]
fn a_file_thats_not_a_picture_or_a_clip_is_only_pointed_at_never_read_or_posted() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    let sent = w.fake.slash_with_file(fake::PLAYER, "report", &[("player", &id('c'))], ("proof", "installer.exe", "application/octet-stream", b"not a clip"));
    w.interact(sent);
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let lines = lines_of(&w, ticket);
    assert!(lines.contains("installer.exe") && lines.contains("https://cdn.discordapp.com/"), "pointed at, while Discord keeps it: {lines}");
    assert!(w.fake.uploads.is_empty(), "never posted under the bot's name: anyone can run /report");
    assert!(!w.fake.requests.iter().any(|(_, path)| path.contains("installer.exe")), "never even read");
    w.nothing_refused();
}

#[test]
fn a_clip_sent_second_is_added_to_the_report_and_kept() {
    let mut w = reporting(&[]);
    w.join(ALPHA, 3, "Alice", &id('c'));
    let first = w.fake.slash(fake::PLAYER, "report", None, &[("player", &id('c')), ("why", "voice abuse")]);
    w.interact(first);
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let second = w.fake.slash_with_file(fake::PLAYER, "report", &[("player", &id('c'))], ("proof", "clip.mp4", "video/mp4", b"the clip"));
    let second = w.interact(second);
    assert!(w.fake.answer_text(&second).contains("Added"), "{}", w.fake.answer_text(&second));
    w.advance(3);
    assert!(lines_of(&w, ticket).contains("[clip.mp4]("), "the only evidence of a voice there can be: {}", lines_of(&w, ticket));
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets WHERE kind = 'reports-made'"), 1, "the same report");
    let third = w.fake.slash(fake::PLAYER, "report", None, &[("player", &id('c')), ("why", "doing it to the new kid too")]);
    let third = w.interact(third);
    assert!(w.fake.answer_text(&third).contains("Added"));
    w.advance(2);
    assert!(lines_of(&w, ticket).contains("the new kid"));
    w.nothing_refused();
}

#[test]
fn a_clip_that_cant_be_posted_keeps_its_link() {
    let mut w = reporting(&[]);
    w.fake.upload_limit = 4; // a small Discord: it refuses the post, whatever the bot thought it took
    w.join(ALPHA, 3, "Alice", &id('c'));
    let sent = w.fake.slash_with_file(fake::PLAYER, "report", &[("player", &id('c'))], ("proof", "clip.mp4", "video/mp4", b"the clip itself"));
    w.interact(sent);
    w.advance(3);
    let ticket = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'reports-made'");
    let lines = lines_of(&w, ticket);
    assert!(lines.contains("clip.mp4") && lines.contains("https://cdn.discordapp.com/"), "pointed at, while Discord keeps it: {lines}");
    assert!(w.fake.uploads.is_empty(), "nothing kept");
    assert_eq!(w.fake.refused.len(), 1, "Discord refused the post: {:?}", w.fake.refused);
    w.fake.refused.clear();
}

/// `/report` is anyone's: its list of players as someone types says nothing of how they stand (a shadow mute is the
/// one a player isn't told of), while staff's lists still do (audit 2026-12-07, C2).
#[test]
fn reports_list_of_players_never_says_how_a_player_stands_below_staff() {
    let mut w = reporting(&[("reports.from", "[\"game\", \"discord\"]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let shadowed = w.fake.slash(fake::MOD, "shadowmute", None, &[("player", &id('b')), ("time", "1h")]);
    w.interact(shadowed);
    w.advance(2);
    assert_eq!(w.count("SELECT COUNT(*) FROM mutes WHERE shadow = 1"), 1, "shadow-muted");
    let offered = |w: &mut World, user: &str, command: &str| -> Vec<String> {
        let typing = w.fake.typing(user, command, "player", "Bra");
        let typing = w.interact(typing);
        let answer = w.fake.answer_to(&typing).expect("answered");
        answer["data"]["choices"].as_array().cloned().unwrap_or_default().iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect()
    };
    // A plain member (Bravo himself, say, on Discord) starts a report and types the name
    let theirs = offered(&mut w, fake::PLAYER, "report");
    assert!(!theirs.is_empty(), "Bravo is offered");
    assert!(theirs.iter().all(|label| label.starts_with("Bravo") && !label.contains(" · ")), "only the tag: {theirs:?}");
    // Staff still read how he stands
    let staffs = offered(&mut w, fake::MOD, "report");
    assert!(staffs.iter().any(|label| label.contains("muted")), "{staffs:?}");
    w.nothing_refused();
}
