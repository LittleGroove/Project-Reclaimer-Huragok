//! `/huragok check` and the setup panels: every switch there is and what it does, Recommended, a channel picked
//! said at once to work or not, and the check's findings, worst first (the Python version's test_discord_features.py,
//! test_first_install.py, test_nothing_gets_out.py, test_window_and_files.py).

use discord::fake;
use discord::panels::{CHANNELS, FEATURES, RECOMMENDED};
use discord::Settings;
use serde_json::{Value, json};

use crate::world::*;

/// Every `enabled` (and `roles.sync`) in the defaults, by its whole key.
fn switches(table: &Value, at: &str, found: &mut Vec<String>) {
    if let Some(map) = table.as_object() {
        for (key, value) in map {
            let path = if at.is_empty() { key.clone() } else { format!("{at}.{key}") };
            if value.is_object() {
                switches(value, &path, found);
            } else if value.is_boolean() && (key == "enabled" || path == "roles.sync") {
                found.push(path);
            }
        }
    }
}

/// A setup panel's page, as the owner presses its button: its embed's text and its buttons' and pickers' ids.
fn page(w: &mut World, id: &str) -> (String, Vec<String>) {
    let pressed = w.fake.press_answer(fake::OWNER, id, &[]);
    let pressed = w.interact(pressed);
    let answer = w.fake.answer_to(&pressed).unwrap_or_else(|| panic!("{id} unanswered"));
    let data = &answer["data"];
    let text = data["embeds"][0]["description"].as_str().unwrap_or("").to_owned();
    let ids = data["components"].as_array().into_iter().flatten().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["custom_id"].as_str().map(str::to_owned)).collect();
    (text, ids)
}

/// `/huragok check`, as the owner asks.
fn check(w: &mut World) -> String {
    let asked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
    let asked = w.interact(asked);
    w.fake.answer_text(&asked)
}

#[test]
fn every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is() {
    let settings = Settings::default();
    let mut found = Vec::new();
    switches(settings.tree(), "", &mut found);
    let listed: Vec<String> = FEATURES.iter().map(|(key, _, _)| (*key).to_owned()).collect();
    let mut a = found.clone();
    let mut b = listed.clone();
    a.sort();
    b.sort();
    assert_eq!(a, b, "every switch in the defaults is a feature, and every feature a real switch");
    for (key, title, what) in FEATURES {
        assert!(!title.is_empty() && what.len() > 10, "{key} says what it does");
        assert_eq!(settings.on(key), key == "personas.enabled", "{key}: off until it's switched on (the parts' names are on)");
    }
    assert_eq!(CHANNELS[0].0, "staff");
    assert_eq!(CHANNELS[1].0, "logs", "what a small Discord needs comes first");

    // Both pages of the panel: every switch a button, and each said with what it does
    let mut w = World::new();
    let (first, first_ids) = page(&mut w, "huragok:s:features");
    let (second, second_ids) = page(&mut w, "huragok:s:features2");
    for (key, title, what) in FEATURES {
        let id = format!("toggle:{key}");
        assert!(first_ids.iter().chain(&second_ids).any(|i| i.ends_with(&id)), "{key} has a switch: {first_ids:?} {second_ids:?}");
        assert!(first.contains(&format!("**{title}**")) && first.contains(what) || second.contains(&format!("**{title}**")) && second.contains(what), "{key} says what it does");
    }
    assert!(first.len() < 4096 && second.len() < 4096);

    // A switch on the second page works there and redraws it
    let pressed = w.fake.press_answer(fake::OWNER, "huragok:s:features2:toggle:stats.enabled", &[]);
    let pressed = w.interact(pressed);
    w.advance(2);
    assert!(w.fake.answer_to(&pressed).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().contains("**Stats** (on)"));
    assert_eq!(w.count("SELECT COUNT(*) FROM settings WHERE scope = 'discord' AND key = 'stats.enabled' AND value = 'true'"), 1);
    w.nothing_refused();
}

#[test]
fn recommended_switches_on_what_staff_need_and_nothing_public() {
    let mut w = World::new();
    let (_, ids) = page(&mut w, "huragok:s:features");
    assert!(ids.iter().any(|i| i == "huragok:s:features:recommended"));
    page(&mut w, "huragok:s:features:recommended");
    w.advance(3);
    let settings = Settings::load(w.db.conn());
    for key in RECOMMENDED {
        assert!(settings.on(key), "{key} on");
    }
    for key in ["status.board.enabled", "status.seeding.enabled", "feed.games.enabled", "contact.enabled", "notify.enabled", "status.presence.enabled"] {
        assert!(!settings.on(key), "{key} posts in public: left off");
    }
    assert!(w.posts(fake::PUBLIC).is_empty(), "{:?}", w.posts(fake::PUBLIC));
    w.nothing_refused();
}

#[test]
fn a_channel_picked_says_at_once_whether_it_works() {
    let mut w = World::new();
    w.fake.channels.push(json!({"id": "4010", "name": "servers", "type": 0, "guild_id": fake::GUILD, "position": 0, "permission_overwrites": [], "parent_id": null}));
    let created = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", created);
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:channels:set:channels.staff", &["4010"]);
    let picked = w.interact(picked);
    let text = w.fake.answer_to(&picked).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    let staff = text.lines().find(|l| l.starts_with("**staff**")).unwrap_or_default().to_owned();
    assert!(staff.contains("#servers") && staff.contains("@everyone can read it"), "{text}");
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:channels:set:channels.staff", &[fake::STAFF]);
    let picked = w.interact(picked);
    let text = w.fake.answer_to(&picked).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    assert!(text.lines().any(|l| l.starts_with("**staff**: #staff") && l.contains("The bot can post there")), "{text}");
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:channels:set:channels.alerts", &["9999"]);
    let picked = w.interact(picked);
    let text = w.fake.answer_to(&picked).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    assert!(text.lines().any(|l| l.starts_with("**alerts**") && l.contains("can't see it")), "{text}");
    // A channel for everyone may be public: nothing wrong with that
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:channels2:set:channels.status", &["4010"]);
    let picked = w.interact(picked);
    let text = w.fake.answer_to(&picked).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    assert!(text.lines().any(|l| l.starts_with("**status**: #servers") && l.contains("The bot can post there")), "{text}");
    w.nothing_refused();
}

#[test]
fn who_gets_told_sets_every_line_of_a_group_at_once() {
    let mut w = World::with(&[("feed.audit.enabled", "true"), ("feed.alerts.enabled", "true")]);
    let (home, _) = page(&mut w, "huragok:s:home");
    assert!(home.contains("⬜ **Who gets told**"), "{home}");
    let (told, ids) = page(&mut w, "huragok:s:told");
    assert!(told.contains("**A server in trouble**: nobody"), "{told}");
    assert!(ids.contains(&"huragok:s:told1".to_owned()), "more groups on the next page: {ids:?}");
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:told:ping:0", &[fake::MOD_ROLE]);
    let picked = w.interact(picked);
    let text = w.fake.answer_to(&picked).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    assert!(text.contains("**A server in trouble**: @SPR-Mod"), "{text}");
    w.advance(3);
    let settings = Settings::load(w.db.conn());
    for kind in ["alerts-crashed", "alerts-faulted", "alerts-hung", "alerts-start-failed"] {
        assert_eq!(settings.kind(kind).ping, [fake::MOD_ROLE], "{kind}");
    }
    assert!(settings.kind("calls-called").ping.is_empty(), "another group's untouched");
    let (home, _) = page(&mut w, "huragok:s:home");
    assert!(home.contains("✅ **Who gets told**"), "{home}");
    assert_eq!(w.posts(fake::LOGS).iter().filter(|p| p.contains("who's told of a server in trouble")).count(), 1, "one change, one line: {:?}", w.posts(fake::LOGS));
    // A server in trouble now pings them
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", json!({"why": "exited after 5m (exit code 1)"}));
    w.advance(3);
    let pinged = w.fake.in_channel(fake::ALERTS).iter().any(|p| p.body["content"].as_str().is_some_and(|c| c.contains(&format!("<@&{}>", fake::MOD_ROLE))));
    assert!(pinged, "{:?}", w.posts(fake::ALERTS));
    w.nothing_refused();
}

/// The Messages page offers every kind of message there is, the last of them too: three picks of 25 left votes-* and
/// watch-* out (audit 2026-12-07, C10). The last one picked opens its page.
#[test]
fn the_messages_page_offers_every_kind_of_message() {
    let mut w = World::new();
    let pressed = w.fake.press_answer(fake::OWNER, "huragok:s:messages", &[]);
    let pressed = w.interact(pressed);
    let answer = w.fake.answer_to(&pressed).expect("answered");
    let rows = answer["data"]["components"].as_array().cloned().unwrap_or_default();
    assert!(rows.len() <= 5, "Discord's five rows: {}", rows.len());
    let offered: Vec<String> = rows
        .iter()
        .flat_map(|row| row["components"].as_array().cloned().unwrap_or_default())
        .flat_map(|c| c["options"].as_array().cloned().unwrap_or_default())
        .filter_map(|o| o["value"].as_str().map(str::to_owned))
        .collect();
    let kinds: Vec<String> = w.bot.settings().kinds().keys().cloned().collect();
    let missing: Vec<&String> = kinds.iter().filter(|k| !offered.contains(k)).collect();
    assert!(missing.is_empty(), "{} kinds, {} offered; these can't be picked: {missing:?}", kinds.len(), offered.len());
    let last = kinds.last().unwrap();
    let pick = rows.iter().flat_map(|row| row["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["custom_id"].as_str().map(str::to_owned)).rfind(|id| id.contains(":pick:")).unwrap();
    let picked = w.fake.press_answer(fake::OWNER, &pick, &[last.as_str()]);
    let picked = w.interact(picked);
    let page = w.fake.answer_to(&picked).unwrap().to_string();
    assert!(page.contains(&format!("huragok:s:kind={last}:post")), "{last}'s own page: {page}");
    w.nothing_refused();
}

/// The fake's Discord as it is now, handed to the bot again (channels and roles changed in it).
fn refresh(w: &mut World) {
    let created = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", created);
}

/// A channel's overwrites, as given.
fn overwrites(w: &mut World, channel: &str, list: Value) {
    for c in &mut w.fake.channels {
        if c["id"] == channel {
            c["permission_overwrites"] = list.clone();
        }
    }
}

/// Let a role view a channel (staff seeing their tickets).
fn let_view(w: &mut World, channel: &str, role: &str) {
    for c in &mut w.fake.channels {
        if c["id"] == channel {
            c["permission_overwrites"].as_array_mut().unwrap().push(json!({"id": role, "type": 0, "allow": (1u64 << 10).to_string(), "deny": "0"}));
        }
    }
}

/// The lines that say something's to fix.
fn to_fix(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with('⏳') || l.starts_with('⚠')).collect()
}

#[test]
fn the_check_on_a_good_setup_finds_nothing_to_fix_and_names_what_it_found() {
    let mut w = World::new();
    for role in [fake::ADMIN_ROLE, fake::MOD_ROLE, fake::PROBATION_ROLE] {
        let_view(&mut w, fake::STAFF, role);
    }
    refresh(&mut w);
    let text = check(&mut w);
    assert!(to_fix(&text).is_empty(), "{text}");
    assert!(text.contains("**Everything checks out**"), "{text}");
    assert!(text.contains("In **Test Discord** as Huragok") && text.contains("@SPR-Admin") && text.contains("✅ staff: #staff"), "{text}");
    assert!(text.lines().last().unwrap_or_default().starts_with("Logins today"), "{text}");
}

#[test]
fn the_check_says_what_to_fix_first() {
    let faculty = format!("[\"@Boss\", \"{}\"]", fake::OWNER);
    let mut w = World::with(&[("ranks.admin", "[\"@Nobody\"]"), ("ranks.faculty", &faculty), ("channels.staff", "\"nowhere\"")]);
    // Public Bot, read as the bot signs in
    w.fake.bot_public = true;
    w.bot = discord::Bot::new();
    let clock = w.clock();
    w.bot.boot(&discord::Cx { db: w.db.conn(), clock });
    w.settle();
    w.advance(2);
    let text = check(&mut w);
    // (an @ said back carries a zero-width space, so it never mentions anyone)
    assert!(text.contains("Public Bot") && text.contains("no role '@\u{200b}Nobody'") && text.contains("no channel 'nowhere'") && text.contains("'@\u{200b}Boss' isn't a Discord user ID"), "{text}");
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with('⏳') || l.starts_with('⚠') || l.starts_with('✅')).collect();
    let good: Vec<bool> = lines.iter().map(|l| l.starts_with('✅')).collect();
    let mut sorted = good.clone();
    sorted.sort();
    assert!(!good[0] && *good.last().unwrap(), "{text}");
    assert_eq!(good, sorted, "what's to fix first, then what's fine: {text}");
    assert!(text.contains(&format!("**{} things to fix**", to_fix(&text).len())), "{text}");
}

#[test]
fn the_check_says_when_anyone_can_type_in_a_channel_for_reading() {
    let public = format!("\"{}\"", fake::PUBLIC);
    let mut w = World::with(&[("channels.status", &public)]);
    let text = check(&mut w);
    assert!(text.contains("⚠ status: anyone can type in #general"), "{text}");
    // Nobody can, and that means the bot too
    overwrites(&mut w, fake::PUBLIC, json!([{"id": fake::GUILD, "type": 0, "allow": "0", "deny": (1u64 << 11).to_string()}]));
    refresh(&mut w);
    let text = check(&mut w);
    assert!(text.contains("⏳ status: the bot can't post in #general"), "{text}");
    // Read only, the bot keeping its own
    overwrites(&mut w, fake::PUBLIC, json!([{"id": fake::GUILD, "type": 0, "allow": "0", "deny": (1u64 << 11).to_string()}, {"id": fake::BOT_ROLE, "type": 0, "allow": (1u64 << 11).to_string(), "deny": "0"}]));
    refresh(&mut w);
    let text = check(&mut w);
    assert!(text.contains("✅ status: #general") && !text.contains("⚠ status") && !text.contains("⏳ status"), "{text}");
}

#[test]
fn a_feed_that_is_on_needs_somewhere_it_may_post_and_a_message_that_posts() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("channels.logs", "\"\"")]);
    let text = check(&mut w);
    assert!(text.contains("The moderation feed needs a channel: pick logs"), "{text}");
    w.set("channels.logs", "\"nowhere\"");
    assert!(check(&mut w).contains("logs: there's no channel 'nowhere'"));
    w.set("channels.logs", &format!("\"{}\"", fake::PUBLIC));
    let text = check(&mut w);
    assert!(text.contains("logs: #general can be read by everyone (@everyone") && text.contains("allow it"), "{text}");
    w.set("feed.moderation.public", "true");
    let text = check(&mut w);
    assert!(!to_fix(&text).iter().any(|l| l.contains("logs")), "the moderation feed's public by choice: {text}");
    w.set("channels.logs", &format!("\"{}\"", fake::LOGS));
    assert!(!to_fix(&check(&mut w)).iter().any(|l| l.contains("logs") || l.contains("moderation")));

    // Every message of a feed switched off: said, rather than naming no channel
    let games = format!("\"{}\"", fake::PUBLIC);
    let mut w = World::with(&[("feed.games.enabled", "true"), ("channels.games", &games)]);
    assert!(!check(&mut w).contains("games feed"));
    let kinds: Vec<String> = Settings::default().kinds().keys().filter(|k| k.starts_with("games-")).cloned().collect();
    for kind in &kinds {
        w.db.conn().execute("INSERT INTO discord_kinds (kind, post) VALUES (?1, 0)", [kind]).unwrap();
    }
    w.advance(3);
    let text = check(&mut w);
    assert!(text.contains("The games feed is on, but its messages are switched off") && text.contains("Messages"), "{text}");
}

#[test]
fn a_rank_that_cant_see_its_tickets_is_named_and_a_member_never_is() {
    let mut w = World::new();
    let text = check(&mut w);
    assert!(text.contains("⏳ Rank moderator: @SPR-Mod can't see #staff, so they won't see /mute's"), "{text}");
    assert!(!to_fix(&text).iter().any(|l| l.contains("Rank member")), "members aren't told to see staff's channel: {text}");
    assert!(text.contains("✅ Rank member: @SPR-Member"), "{text}");
}

#[test]
fn contact_needs_somewhere_to_tell_staff() {
    let button = format!("\"{}\"", fake::PUBLIC);
    let mut w = World::with(&[("contact.enabled", "true"), ("contact.channel", &button), ("channels.staff", "\"\"")]);
    let text = check(&mut w);
    assert!(text.contains("Contact staff: there's nowhere to tell staff"), "{text}");
    w.set("channels.reports", &format!("\"{}\"", fake::PUBLIC));
    let text = check(&mut w);
    assert!(text.contains("Contact staff: #general can be read by @everyone"), "{text}");
    w.set("channels.reports", &format!("\"{}\"", fake::STAFF));
    // Where the button is, people may write back in their threads (else that's a finding of its own)
    let mut channel = w.fake.channel(fake::PUBLIC);
    channel["permission_overwrites"] = serde_json::json!([{"id": fake::GUILD, "type": 0, "allow": ((1u64 << 38) | (1 << 10)).to_string(), "deny": "0"}]);
    w.dispatch("CHANNEL_UPDATE", channel);
    let text = check(&mut w);
    assert!(!to_fix(&text).iter().any(|l| l.contains("Contact staff")), "{text}");
}

#[test]
fn the_check_says_who_else_reads_what_staff_read_and_more_than_the_bot_needs() {
    let mut w = World::new();
    let_view(&mut w, fake::STAFF, fake::MEMBER_ROLE);
    refresh(&mut w);
    let text = check(&mut w);
    assert!(text.contains("⚠ staff: #staff is for staff, and @SPR-Member can read it too"), "{text}");
    for r in &mut w.fake.roles {
        if r["id"] == fake::BOT_ROLE {
            r["permissions"] = json!((fake::BOT_PERMISSIONS | (1 << 3)).to_string());
        }
    }
    refresh(&mut w);
    assert!(check(&mut w).contains("**Administrator**"));
}

#[test]
fn a_ping_for_a_role_thats_gone_is_a_finding() {
    let mut w = World::new();
    // One gone among several (the moderators' role is there)
    w.db.conn().execute("INSERT INTO discord_kinds (kind, ping) VALUES ('alerts-crashed', '[\"5002\", \"999999\"]')", []).unwrap();
    w.advance(3);
    let text = check(&mut w);
    assert!(to_fix(&text).iter().any(|l| l.contains("Message alerts-crashed") && l.contains("999999")), "{text}");
}

/// `@everyone` or `@here` as a message's ping is never pinged (the bot pings roles alone), and that's said: in
/// `/huragok check`, and on the setup panel's pages where pings are set (decided 22 December 2026). The
/// @everyone role picked by its ID likewise, never put in a post.
#[test]
fn a_ping_for_everyone_pings_nobody_and_says_so() {
    let mut w = World::with(&[("feed.alerts.enabled", "true")]);
    w.db.conn().execute("INSERT INTO discord_kinds (kind, ping) VALUES ('alerts-crashed', '[\"@everyone\"]')", []).unwrap();
    w.db.conn().execute("INSERT INTO discord_kinds (kind, ping) VALUES ('alerts-hung', ?1)", [format!("[\"{}\", \"{}\"]", fake::GUILD, fake::MOD_ROLE)]).unwrap();
    w.advance(3);
    let text = check(&mut w);
    let fix = to_fix(&text);
    for kind in ["alerts-crashed", "alerts-hung"] {
        assert!(fix.iter().any(|l| l.contains(&format!("Message {kind}: it pings everyone")) && l.contains("never pinged")), "{kind}: {text}");
        assert!(!fix.iter().any(|l| l.contains(&format!("Message {kind}: it pings a role that isn't there"))), "{kind}: not a missing role: {text}");
    }
    // The message's own page, and who gets told
    let (own, _) = page(&mut w, "huragok:s:kind=alerts-crashed");
    assert!(own.contains("@everyone and @here are never pinged"), "{own}");
    let (told, _) = page(&mut w, "huragok:s:told");
    assert!(told.contains("@everyone and @here are never pinged"), "{told}");
    // A crash posts, pinging the moderators' role alone: never everyone
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(BRAVO, "server.hung", json!({"why": "no answer"}));
    w.server(ALPHA, "server.crashed", json!({"why": "exited after 5m (exit code 1)"}));
    w.advance(3);
    for p in w.fake.in_channel(fake::ALERTS) {
        let roles: Vec<String> = p.body["allowed_mentions"]["roles"].as_array().cloned().unwrap_or_default().iter().filter_map(|r| r.as_str().map(str::to_owned)).collect();
        assert!(!roles.contains(&fake::GUILD.to_owned()) && !fake::Fake::text_of(p).contains(&format!("<@&{}>", fake::GUILD)), "never everyone: {:?}", p.body);
    }
    let pinged = w.fake.in_channel(fake::ALERTS).iter().any(|p| p.body["content"].as_str().is_some_and(|c| c.contains(&format!("<@&{}>", fake::MOD_ROLE))));
    assert!(pinged, "the role beside it is pinged: {:?}", w.posts(fake::ALERTS));
    w.nothing_refused();
}

#[test]
fn the_check_fits_one_message_and_counts_what_doesnt() {
    let mut many: Vec<(String, String)> = (0..100).map(|n| (format!("nothing.like_{n}"), "1".to_owned())).collect();
    many.push(("feed.alerts.enabled".to_owned(), "true".to_owned()));
    let settings: Vec<(&str, &str)> = many.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut w = World::with(&settings);
    let text = check(&mut w);
    assert!(text.chars().count() <= 1900, "{}", text.chars().count());
    assert!(text.contains("things to fix**") && text.contains("more: fix these, then check again"), "{text}");
    assert!(text.lines().last().unwrap_or_default().starts_with("Logins today"), "the end kept: {text}");
}
