//! Contact the staff, and the other ways people reach them: the thread (the staff's roles brought in, Discuss bringing
//! whoever presses it, closed by whoever opened it or the staff, locked and filed, closed when it's quiet), no button
//! where its card couldn't go, the check on people writing back, the panels that set it and appeals up, `/status` for
//! anyone, and links only staff undo. The Python version's test_contact.py, test_audit_2026_11.py and test_links.py.

use discord::fake::{self, Fake};
use serde_json::Value;

use crate::world::*;

fn contact(settings: &[(&str, &str)]) -> World {
    let mut all = vec![("contact.enabled", "true"), ("contact.channel", "\"4002\""), ("channels.reports", "\"4001\"")];
    all.extend_from_slice(settings);
    let mut w = World::with(&all);
    w.advance(2);
    w
}

/// The kept button, if it's posted.
fn button(w: &World) -> Option<fake::Posted> {
    w.fake.in_channel(fake::PUBLIC).into_iter().find(|p| Fake::buttons_of(p).contains(&"open".to_owned())).cloned()
}

/// Someone presses the button and sends the form: their thread, and its ticket.
fn opened(w: &mut World, user: &str) -> (String, i64) {
    let post = button(w).expect("the button");
    let pressed = w.fake.press(user, &post.id, "huragok:contact:open");
    w.interact(pressed);
    let sent = w.fake.submit(user, "huragok:contact:form", &[("category", "Question"), ("text", "Someone's been cheating")], None);
    w.interact(sent);
    w.advance(2);
    let thread = w.fake.threads.iter().find(|(_, (_, private, members))| *private && members.contains(&user.to_owned())).map(|(k, _)| k.clone()).expect("their thread");
    (thread, w.count("SELECT MAX(id) FROM tickets"))
}

fn in_thread(w: &World, thread: &str) -> Vec<fake::Posted> {
    w.fake.in_channel(thread).into_iter().cloned().collect()
}

#[test]
fn the_role_named_is_brought_into_each_thread() {
    let mut w = contact(&[("contact.thread_role", &format!("\"{}\"", fake::MOD_ROLE))]);
    let (thread, _) = opened(&mut w, fake::PLAYER);
    let first = &in_thread(&w, &thread)[0];
    assert!(Fake::text_of(first).contains(&format!("<@&{}>", fake::MOD_ROLE)) && Fake::text_of(first).contains("cheating"), "{}", Fake::text_of(first));
    assert_eq!(first.body["allowed_mentions"]["roles"], serde_json::json!([fake::MOD_ROLE]), "only the role named is pinged, which brings it in");
    w.nothing_refused();
}

#[test]
fn several_roles_are_all_brought_in() {
    let mut w = contact(&[("contact.thread_role", &format!("[\"{}\", \"{}\"]", fake::MOD_ROLE, fake::ADMIN_ROLE))]);
    let (thread, _) = opened(&mut w, fake::PLAYER);
    let first = &in_thread(&w, &thread)[0];
    let text = Fake::text_of(first);
    assert!(text.contains(&format!("<@&{}>", fake::MOD_ROLE)) && text.contains(&format!("<@&{}>", fake::ADMIN_ROLE)), "{text}");
    let mut roles: Vec<String> = first.body["allowed_mentions"]["roles"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_owned()).collect();
    roles.sort();
    assert_eq!(roles, [fake::ADMIN_ROLE, fake::MOD_ROLE]);
}

#[test]
fn discuss_on_its_card_brings_whoever_presses_it_into_the_private_thread() {
    let mut w = contact(&[]);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    let card = w.card(ticket);
    assert_eq!(card.channel, fake::STAFF, "the staff's card");
    assert!(!w.fake.threads[&thread].2.contains(&fake::MOD.to_owned()), "private: staff aren't in it yet");
    let pressed = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:thread"));
    let pressed = w.interact(pressed);
    w.advance(2);
    assert!(w.fake.threads[&thread].2.contains(&fake::MOD.to_owned()), "brought in");
    assert!(w.fake.answer_text(&pressed).contains(&thread), "{}", w.fake.answer_text(&pressed));
    w.nothing_refused();
}

#[test]
fn closing_it_says_so_in_the_thread_locks_it_and_files_the_card_once_however_often_its_pressed() {
    let mut w = contact(&[]);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    let card = w.card(ticket);
    let first = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    let second = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    w.interact(first);
    w.interact(second);
    w.advance(3);
    assert!(w.fake.locked.contains(&thread), "the thread's locked");
    let said: Vec<String> = in_thread(&w, &thread).iter().map(Fake::text_of).collect();
    assert!(said[0].contains("cheating"), "what they said stays: {said:?}");
    assert_eq!(said.iter().filter(|t| t.contains("closed this")).count(), 1, "said once in the thread: {said:?}");
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::LOGS.to_owned()), "the card's filed");
    w.nothing_refused();
}

#[test]
fn whoever_opened_it_can_close_it_and_nobody_else_who_isnt_staff() {
    let mut w = contact(&[]);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    let first = in_thread(&w, &thread)[0].clone();
    assert!(Fake::buttons_of(&first).contains(&ticket.to_string()), "a Close in the thread: {:?}", Fake::buttons_of(&first));
    let close = format!("huragok:contact:close:{ticket}");
    w.fake.members.insert("3009".into(), ("Stranger".into(), Vec::new()));
    let stranger = w.fake.press("3009", &first.id, &close);
    let stranger = w.interact(stranger);
    assert!(w.fake.answer_text(&stranger).contains("whoever opened"), "{}", w.fake.answer_text(&stranger));
    assert!(!w.fake.locked.contains(&thread));
    let theirs = w.fake.press(fake::PLAYER, &first.id, &close);
    w.interact(theirs);
    w.advance(3);
    assert!(w.fake.locked.contains(&thread), "closed by whoever opened it");
    assert_eq!(w.ticket(ticket).0, "closed");
    let again = w.fake.press(fake::PLAYER, &first.id, &close);
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("closed already"), "{}", w.fake.answer_text(&again));
    w.nothing_refused();
}

#[test]
fn a_thread_with_nothing_said_closes_after_a_while() {
    let mut w = contact(&[("contact.close_after_days", "1")]);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    w.jump(3600);
    w.advance(2);
    assert!(!w.fake.locked.contains(&thread), "it hasn't been a day");
    // They write in it before the day is out: a day and a half on, the card is untouched, but the thread isn't quiet
    w.jump(19 * 3600);
    let said = w.fake.next_id();
    w.fake.messages.push(fake::Posted { id: said, channel: thread.clone(), author: fake::PLAYER.into(), body: serde_json::json!({"content": ""}), edits: 0, at: w.fake.now, deleted: false, pinned: false });
    w.jump(16 * 3600);
    w.advance(2);
    assert!(!w.fake.locked.contains(&thread), "something was said 16 hours ago");
    assert!(w.fake.requests.iter().any(|(m, p)| m == "GET" && p.ends_with(&format!("channels/{thread}"))), "the thread was read to see");
    w.jump(2 * 86_400);
    w.advance(2);
    assert!(w.fake.locked.contains(&thread), "quiet for a day: closed");
    assert_eq!(w.ticket(ticket).0, "closed");
    assert!(in_thread(&w, &thread).iter().any(|p| Fake::text_of(p).contains("Nobody's said anything for 1 days")), "and said why in it");
    // (Time jumps here, so a private answer's tidying comes late: only what this is about is looked at)
    assert!(!w.fake.refused.iter().any(|r| r.contains(&thread)), "{:?}", w.fake.refused);
}

/// The Discord fixer's N4 (December 2026): a Contact thread deleted by hand closes its ticket as the bot sees it go,
/// as the sweep's read of a deleted one (a 404) does. Left open, it told its member "You have one open already" with
/// a link to the deleted thread, and kept them from opening another for up to 7 days.
#[test]
fn a_contact_thread_deleted_by_hand_closes_its_ticket_so_another_can_be_opened() {
    let mut w = contact(&[("contact.cooldown_minutes", "0")]);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    let post = button(&w).unwrap();
    let pressed = w.fake.press(fake::PLAYER, &post.id, "huragok:contact:open");
    let pressed = w.interact(pressed);
    assert!(w.fake.answer_text(&pressed).contains("You have one open already"), "{}", w.fake.answer_text(&pressed));
    // Someone deletes the thread, and the bot sees it go
    w.fake.threads.remove(&thread);
    w.dispatch("THREAD_DELETE", serde_json::json!({"id": thread, "guild_id": fake::GUILD, "parent_id": "4002", "type": 12}));
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "closed", "closed as its thread went");
    assert!(ticket_lines(&w, ticket).iter().any(|line| line.contains("Huragok, as its thread was deleted, closed this.")), "{:?}", ticket_lines(&w, ticket));
    assert!(w.fake.refused.is_empty(), "nothing asked of the deleted thread: {:?}", w.fake.refused);
    // They can open another at once
    let again = w.fake.press(fake::PLAYER, &post.id, "huragok:contact:open");
    let again = w.interact(again);
    assert_eq!(w.fake.answer_to(&again).unwrap()["type"], 9, "the form, not \"already\": {}", w.fake.answer_text(&again));
}

#[test]
fn with_nowhere_for_its_card_to_go_it_opens_no_thread() {
    let mut w = contact(&[("channels.reports", "\"\""), ("channels.staff", "\"\"")]);
    w.advance(5);
    assert!(button(&w).is_none(), "no button that opens a thread nobody hears of");
    // A button left from before does nothing either
    let sent = w.fake.submit(fake::PLAYER, "huragok:contact:form", &[("category", "Question"), ("text", "hello?")], None);
    let sent = w.interact(sent);
    w.advance(2);
    assert!(w.fake.answer_text(&sent).contains("couldn't be opened"), "{}", w.fake.answer_text(&sent));
    assert!(w.fake.threads.is_empty());
}

#[test]
fn the_check_says_when_people_cant_write_back() {
    let mut w = contact(&[]);
    let check = |w: &mut World| {
        let checked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
        let checked = w.interact(checked);
        w.fake.answer_text(&checked)
    };
    let mut channel = w.fake.channel(fake::PUBLIC);
    channel["permission_overwrites"] = serde_json::json!([{"id": fake::GUILD, "type": 0, "allow": "0", "deny": (1u64 << 38).to_string()}]);
    w.dispatch("CHANNEL_UPDATE", channel.clone());
    let text = check(&mut w);
    assert!(text.contains("can't write back") && text.contains("Send Messages in Threads"), "{text}");
    channel["permission_overwrites"] = serde_json::json!([{"id": fake::GUILD, "type": 0, "allow": ((1u64 << 38) | (1 << 10)).to_string(), "deny": "0"}]);
    w.dispatch("CHANNEL_UPDATE", channel);
    let text = check(&mut w);
    assert!(!text.contains("write back"), "{text}");
}

#[test]
fn status_is_for_anyone_and_can_name_a_server() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    let asked = w.fake.slash(fake::PLAYER, "status", None, &[("server", "alpha")]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert_eq!(answer["data"]["flags"], 64, "theirs alone");
    let text = w.fake.answer_text(&asked);
    assert!(text.contains("Alpha") && !text.contains("Bravo"), "{text}");
    let none = w.fake.slash(fake::PLAYER, "status", None, &[("server", "nothing like it")]);
    let none = w.interact(none);
    assert!(w.fake.answer_text(&none).contains("no server called"), "{}", w.fake.answer_text(&none));
    let registered = w.fake.commands.values().flatten().find(|c| c["name"] == "status").cloned().unwrap();
    assert_eq!(registered["options"][0]["name"], "server", "{registered}");
}

fn panel(w: &mut World, id: &str, values: &[&str]) -> Value {
    let pressed = w.fake.press_answer(fake::OWNER, id, values);
    let pressed = w.interact(pressed);
    w.fake.answer_to(&pressed).unwrap()
}

fn description(answer: &Value) -> String {
    answer["data"]["embeds"][0]["description"].as_str().unwrap_or("").to_owned()
}

fn setting(w: &World, key: &str) -> Value {
    let value: String = w.db.conn().query_row("SELECT value FROM settings WHERE scope = 'discord' AND key = ?1", [key], |r| r.get(0)).unwrap();
    serde_json::from_str(&value).unwrap()
}

#[test]
fn the_contact_panel_says_where_the_button_is_switches_it_and_links_to_it() {
    let mut w = contact(&[("contact.enabled", "false"), ("contact.channel", "\"\"")]);
    let page = panel(&mut w, "huragok:s:contact", &[]);
    assert!(description(&page).contains("nowhere yet"), "{}", description(&page));
    panel(&mut w, "huragok:s:contact:set:contact.channel", &[fake::PUBLIC]);
    let page = panel(&mut w, "huragok:s:contact:toggle:contact.enabled", &[]);
    assert_eq!(setting(&w, "contact.enabled"), Value::Bool(true));
    let labels: Vec<String> = page["data"]["components"].as_array().unwrap().iter().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["label"].as_str().map(str::to_owned)).collect();
    assert!(labels.iter().any(|l| l.ends_with(": on")), "{labels:?}");
    w.advance(3);
    let posted = button(&w).expect("the button, now it's on");
    let page = panel(&mut w, "huragok:s:contact", &[]);
    assert!(description(&page).contains(&format!("https://discord.com/channels/{}/{}/{}", fake::GUILD, fake::PUBLIC, posted.id)), "{}", description(&page));
    w.nothing_refused();
}

/// The button deleted by hand is put back, once an hour at most: it's read back that often (no word of a deletion
/// comes without the messages intent), and Discord's "not there" posts it again; while it's there, nothing changes
/// (audit 2026-12-07, C11).
#[test]
fn a_deleted_button_is_put_back_within_the_hour() {
    let mut w = contact(&[]);
    let first = button(&w).expect("the button is posted");
    // An hour on, it's read back, still there: the same one kept
    w.jump(3_700);
    w.advance(5);
    assert!(w.fake.requests.iter().any(|(m, p)| m == "GET" && p.ends_with(&format!("messages/{}", first.id))), "read back");
    assert_eq!(button(&w).map(|p| p.id), Some(first.id.clone()), "still the one posted");
    w.nothing_refused();
    // Someone deletes it by hand: within the next hour it's back
    for m in &mut w.fake.messages {
        if m.id == first.id {
            m.deleted = true;
        }
    }
    w.jump(3_700);
    w.advance(5);
    let again = button(&w).expect("put back");
    assert_ne!(again.id, first.id, "a new one");
    assert_eq!(w.fake.refused.len(), 1, "the read of the deleted one (404): {:?}", w.fake.refused);
    w.fake.refused.clear();
    let page = panel(&mut w, "huragok:s:contact", &[]);
    assert!(description(&page).contains(&again.id), "the panel links to the new one: {}", description(&page));
}

#[test]
fn the_appeals_panel_picks_several_at_once_and_its_questions_are_one_to_a_line() {
    let mut w = World::new();
    let page = panel(&mut w, "huragok:s:appeals", &[]);
    let menu = page["data"]["components"][0]["components"][0].clone();
    assert_eq!(menu["max_values"], 3, "{menu}");
    panel(&mut w, "huragok:s:appeals:set:appeals.for", &["ban", "mute"]);
    assert_eq!(setting(&w, "appeals.for"), serde_json::json!(["ban", "mute"]));
    let form = panel(&mut w, "huragok:s:appeals:lines:appeals.questions", &[]);
    assert_eq!(form["type"], 9, "a form");
    assert!(form.to_string().contains("What happened?"), "the questions there now: {form}");
    let sent = w.fake.submit(fake::OWNER, "huragok:s:appeals:lines:appeals.questions", &[("value", "What happened?\n\n  Was it fair?  \n")], None);
    w.interact(sent);
    assert_eq!(setting(&w, "appeals.questions"), serde_json::json!(["What happened?", "Was it fair?"]));
    let stranger = w.fake.press_answer(fake::ADMIN, "huragok:s:appeals:set:appeals.for", &["kick"]);
    let stranger = w.interact(stranger);
    assert!(w.fake.answer_text(&stranger).contains("for faculty"));
    assert_eq!(setting(&w, "appeals.for"), serde_json::json!(["ban", "mute"]));
}

#[test]
fn only_staff_undo_links_when_the_setting_says_so() {
    let mut w = World::with(&[("link.enabled", "true"), ("link.unlink", "\"staff\"")]);
    let link = |w: &mut World, member: &str, player: char, name: &str| {
        w.join(ALPHA, 4, name, &id(player));
        w.chat(ALPHA, &id(player), "!link");
        let told = w.tells_to(&id(player));
        let code = told.rsplit("Your link code is ").next().unwrap().split(':').next().unwrap().to_owned();
        let linked = w.fake.slash(member, "link", None, &[("code", &code)]);
        let linked = w.interact(linked);
        assert!(w.fake.answer_text(&linked).contains("Linked"), "{}", w.fake.answer_text(&linked));
        w.leave(ALPHA, 4);
    };
    link(&mut w, fake::PLAYER, 'b', "Bravo");
    let refused = w.fake.slash(fake::PLAYER, "unlink", None, &[]);
    let refused = w.interact(refused);
    assert!(w.fake.answer_text(&refused).contains("Only the staff undo links"), "{}", w.fake.answer_text(&refused));
    assert_eq!(w.count("SELECT COUNT(*) FROM links WHERE member = '3003'"), 1, "still linked");
    link(&mut w, fake::ADMIN, 'c', "Charlie");
    let theirs = w.fake.slash(fake::ADMIN, "unlink", None, &[]);
    let theirs = w.interact(theirs);
    assert!(w.fake.answer_text(&theirs).contains("Unlinked from **Charlie"), "staff may: {}", w.fake.answer_text(&theirs));
    assert_eq!(w.count("SELECT COUNT(*) FROM links WHERE member = '3002'"), 0);
}

/// The portal's switches read again: the bot signs in afresh (a new token, as the host would paste one).
fn signed_in_again(w: &mut World) {
    w.fake.token = "another.fake.token".into();
    w.db.conn().execute("UPDATE secrets SET value = ?1 WHERE name = 'discord_token'", [b"another.fake.token".to_vec()]).unwrap();
    w.advance(3);
}

fn ticket_lines(w: &World, ticket: i64) -> Vec<String> {
    let mut statement = w.db.conn().prepare("SELECT text FROM ticket_lines WHERE ticket = ?1 ORDER BY time, rowid").unwrap();
    statement.query_map([ticket], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

/// D22: Contact keeps transcripts. With Message Content Intent granted, closing a thread reads back what was said and
/// posts it as a file where the card ends up (its link on the ticket), once however often Close is pressed; the
/// Python version's test_closing_it_locks_the_thread_keeps_a_transcript_and_files_the_card and
/// test_close_pressed_twice_on_a_contact_thread_keeps_one_transcript.
#[test]
fn closing_it_keeps_a_transcript_where_its_card_ends_up_once_however_often_its_pressed() {
    let mut w = contact(&[]);
    w.fake.flags |= discord::facts::MESSAGE_CONTENT;
    signed_in_again(&mut w);
    assert!(w.connects.last().is_some_and(|intents| intents & (1 << 15) != 0), "Message Content asked for: {:?}", w.connects);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    // They and the staff talk in it; Discord's own notice of someone added isn't anyone saying anything
    for (author, kind, body) in [
        (fake::PLAYER, 0, serde_json::json!({"content": "It was on Guardian", "attachments": [{"url": "https://cdn.discordapp.com/attachments/1/2/clip.mp4"}]})),
        (fake::BOT, 7, serde_json::json!({"content": ""})),
        (fake::MOD, 19, serde_json::json!({"content": "Thanks, looking now"})),
    ] {
        let id = w.fake.next_id();
        let mut body = body;
        body["type"] = serde_json::json!(kind);
        w.fake.messages.push(fake::Posted { id, channel: thread.clone(), author: author.into(), body, edits: 0, at: w.fake.now, deleted: false, pinned: false });
    }
    let card = w.card(ticket);
    let first = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    let second = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    w.interact(first);
    w.interact(second);
    w.advance(5);
    assert!(w.fake.locked.contains(&thread));
    assert_eq!(w.ticket(ticket), ("closed".to_owned(), fake::LOGS.to_owned()), "the card's filed");
    let kept: Vec<&(String, String, String, usize)> = w.fake.uploads.iter().filter(|(_, _, name, _)| *name == format!("ticket-{ticket}.txt")).collect();
    assert_eq!(kept.len(), 1, "one transcript: {:?}", w.fake.uploads);
    assert_eq!(kept[0].0, fake::LOGS, "where the card ends up");
    let post = w.fake.messages.iter().find(|m| m.id == kept[0].1).unwrap();
    assert!(Fake::text_of(post).contains(&format!("What was said in ticket {ticket}")), "{}", Fake::text_of(post));
    let link = format!("[Transcript](https://discord.com/channels/{}/{}/{})", fake::GUILD, fake::LOGS, kept[0].1);
    assert!(ticket_lines(&w, ticket).contains(&link), "{:?}", ticket_lines(&w, ticket));
    assert!(w.fake.requests.iter().any(|(m, p)| m == "GET" && p.starts_with(&format!("channels/{thread}/messages?limit=100"))));
    w.nothing_refused();
}

/// D22: while Discord hasn't granted Message Content Intent, the ticket says there's no transcript, and `/huragok
/// check`, the window's Discord page and a warning in the log say why (the Python version's
/// test_without_message_content_it_says_theres_no_transcript and test_the_intent_is_asked_for_only_if_a_transcript_is_wanted).
#[test]
fn without_message_content_there_is_no_transcript_and_it_is_said_everywhere() {
    let mut w = contact(&[]);
    assert_eq!(w.fake.flags & discord::facts::MESSAGE_CONTENT, 0, "the fake's portal: Server Members only");
    assert!(w.connects.last().is_some_and(|intents| intents & (1 << 15) == 0), "never asked while the portal says no: {:?}", w.connects);
    let (thread, ticket) = opened(&mut w, fake::PLAYER);
    let card = w.card(ticket);
    let close = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:close"));
    w.interact(close);
    w.advance(5);
    assert!(w.fake.locked.contains(&thread), "closing goes on");
    assert!(ticket_lines(&w, ticket).iter().any(|l| l == "No transcript: the bot needs Message Content Intent to read one back"), "{:?}", ticket_lines(&w, ticket));
    assert!(w.fake.uploads.is_empty() && !w.fake.requests.iter().any(|(m, p)| m == "GET" && p.contains("/messages")), "nothing read back as empty");
    // Said: the check, the window's page, the log
    let checked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
    let checked = w.interact(checked);
    let text = w.fake.answer_text(&checked);
    assert!(text.contains("Contact's transcripts need **Message Content Intent**"), "{text}");
    let view = w.bot.view(&discord::Cx { db: w.db.conn(), clock: w.clock() });
    assert!(view.problems.iter().any(|p| p.starts_with("Contact's transcripts need Message Content Intent")), "{:?}", view.problems);
    assert!(w.logs.iter().any(|l| l.contains("Contact's transcripts need Message Content Intent")), "{:?}", w.logs);
    // Transcripts switched off: nothing needed, nothing said
    w.set("contact.transcript", "false");
    w.advance(3);
    let view = w.bot.view(&discord::Cx { db: w.db.conn(), clock: w.clock() });
    assert!(!view.problems.iter().any(|p| p.contains("Message Content")), "{:?}", view.problems);
}

/// The Python version's test_a_transcript_is_what_people_said: people's words and files, oldest first, by their names;
/// Discord's own notices left out; what's in an embed counts (the opening message says what they asked there).
#[test]
fn a_transcript_is_what_people_said() {
    let said = discord::people::transcript(&[
        serde_json::json!({"id": "1000000000000000000", "type": 1, "author": {"username": "huragok", "global_name": "Huragok"}, "content": ""}),
        serde_json::json!({"id": "1000000000000000001", "type": 0, "author": {"username": "alice", "global_name": "Alice"}, "content": "hello", "attachments": [{"url": "https://cdn/clip.mp4"}]}),
        serde_json::json!({"id": "1000000000000000002", "type": 19, "author": {"username": "mod"}, "member": {"nick": "Mod"}, "content": "hi there"}),
        serde_json::json!({"id": "1000000000000000003", "type": 0, "author": {"username": "huragok"}, "content": "", "embeds": [{"title": "Question", "description": "Someone's been cheating"}]}),
    ]);
    assert_eq!(said.matches('\n').count(), 3, "{said}");
    assert!(said.contains("] Alice: hello https://cdn/clip.mp4\n") && said.contains("] Mod: hi there\n"), "{said}");
    assert!(said.contains("] huragok: Question: Someone's been cheating\n"), "{said}");
    assert!(!said.contains("Huragok:"), "Discord's own notice isn't in it: {said}");
    assert!(said.starts_with("[2022-07-"), "each line's time, from its ID (UTC): {said}");
}
