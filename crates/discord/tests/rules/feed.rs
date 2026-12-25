//! The per-server feed channel (D4), the status board, the presence line, tidying, rank roles.

use discord::fake::{self, Fake};
use serde_json::json;

use crate::world::*;

#[test]
fn a_posts_files_go_with_it_and_one_too_big_is_said_in_it_never_failing_the_post() {
    let mut w = World::new();
    let mib = 1024 * 1024;
    let files = vec![discord::File::new("kills.txt", vec![b'k'; 2_000]), discord::File::new("game.film", vec![0u8; 12 * mib])];
    let clock = w.clock();
    w.bot.post_with_files(&discord::Cx { db: w.db.conn(), clock }, "staff", serde_json::json!({"content": "Game over on Alpha"}), files, "a game's report");
    w.settle();
    let uploads: Vec<String> = w.fake.uploads.iter().map(|(_, _, name, _)| name.clone()).collect();
    assert_eq!(uploads, vec!["kills.txt".to_owned()]);
    let text = w.posts(fake::STAFF).last().cloned().unwrap_or_default();
    assert!(text.starts_with("Game over on Alpha") && text.contains("game.film, 12.6 MB, is left out: a post here takes 10 MB"), "{text}");
    assert!(w.fake.refused.is_empty(), "{:?}", w.fake.refused);
    // A Discord boosted to tier 2 takes 50 MB in a post
    w.fake.guild["premium_tier"] = serde_json::json!(2);
    w.fake.upload_limit = 50 * mib;
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    assert_eq!(w.bot.upload_limit(), 50 * mib);
    let clock = w.clock();
    w.bot.post_with_files(&discord::Cx { db: w.db.conn(), clock }, "staff", serde_json::json!({"content": "Another"}), vec![discord::File::new("game.film", vec![0u8; 12 * mib])], "a game's report");
    w.advance(3); // the channel's pace
    assert_eq!(w.fake.uploads.last().map(|(_, _, name, size)| (name.as_str(), *size)), Some(("game.film", 12 * mib)));
}

/// Boosts lapse: Discord says so with GUILD_UPDATE, and what a post may carry follows, so a game's post with a film
/// over the new limit goes without it, the film named as left out, never refused whole (audit 2026-12-07, C6).
#[test]
fn a_discord_that_lost_its_boosts_takes_a_games_post_without_the_film() {
    let mut w = World::new();
    let mib = 1024 * 1024;
    w.fake.guild["premium_tier"] = serde_json::json!(2);
    w.fake.upload_limit = 50 * mib;
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    assert_eq!(w.bot.upload_limit(), 50 * mib);
    w.fake.guild["premium_tier"] = serde_json::json!(0);
    w.fake.upload_limit = 10 * mib;
    let updated = w.fake.guild.clone();
    w.dispatch("GUILD_UPDATE", updated);
    assert_eq!(w.bot.upload_limit(), 10 * mib);
    let clock = w.clock();
    let film = discord::File::new("game.film", vec![0u8; 12 * mib]);
    w.bot.post_with_files(&discord::Cx { db: w.db.conn(), clock }, "staff", serde_json::json!({"content": "Carnage report on Alpha"}), vec![film], "a game's report");
    w.advance(3);
    let posted = w.posts(fake::STAFF).join("\n");
    assert!(posted.contains("Carnage report on Alpha") && posted.contains("game.film, 12.6 MB, is left out"), "{posted}");
    assert!(w.online(), "{:?}", w.bot.phase());
    w.nothing_refused();
}

fn feed_on() -> World {
    let w = World::new();
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    w
}

#[test]
fn a_feed_channel_shows_the_server_as_if_you_were_in_it() {
    let mut w = feed_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "gg **everyone** @here 203.0.113.9");
    w.console(ALPHA, "vote", json!({"state": "called", "caller": "Bravo", "subject": "end the game"}));
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.join(BRAVO, 1, "Elsewhere", &id('e'));
    w.advance(8);
    let posts = w.posts(fake::FEED);
    let all = posts.join("\n");
    assert!(all.contains("→ Bravo"), "{all}");
    assert!(all.contains("gg \\*\\*everyone\\*\\*"), "players can't format: {all}");
    assert!(all.contains("@\u{200b}here") && !all.contains("203.0.113.9"), "nobody pinged, no address: {all}");
    assert!(all.contains("called a vote") && all.contains("Guardian · Slayer started"), "{all}");
    assert!(!all.contains("Elsewhere"), "another server's");
    w.nothing_refused();
}

#[test]
fn medals_are_no_lines_of_the_feed_channels_and_their_retired_switch_is_said_and_ignored() {
    // Decided 4 December 2026: medals go in the kill feed, by the kill that earned them (its Carnage
    // Report's file), not as their own lines here. The service sends none; a host's saved `server_feeds.medals`
    // breaks nothing, and says why it does nothing
    let mut w = World::with(&[("server_feeds.medals", "false"), ("server_feeds.chat", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    w.advance(2);
    let view = w.bot.view(&discord::Cx { db: w.db.conn(), clock: w.clock() });
    let problems = view.problems.join("\n");
    assert!(problems.contains("server_feeds.medals is ignored: medals go in each game's kill feed now"), "{problems}");
    assert_eq!(problems.lines().count(), 1, "only that: {problems}");
    // What the service hands over of a kill is the kill feed's; an old `stats.medal` (from before) posts nothing
    w.happened(discord::Happened::Server { server: ALPHA, name: "stats.medal".into(), data: json!({"id": id('a'), "name": "Alpha", "medals": ["Double Kill"]}) });
    w.chat(ALPHA, &id('a'), "gg");
    w.advance(8);
    let all = w.posts(fake::FEED).join("\n");
    assert!(all.contains("gg") && !all.contains("Double Kill"), "{all}");
    w.nothing_refused();
}

#[test]
fn a_feed_channel_says_once_that_typing_there_does_nothing() {
    let mut w = feed_on();
    w.advance(3);
    w.advance(3);
    let notices: Vec<&fake::Posted> = w.fake.in_channel(fake::FEED).into_iter().filter(|p| Fake::text_of(p).contains("anything typed here does nothing")).collect();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].pinned, "pinned, not said to each line typed");
    w.dispatch("MESSAGE_CREATE", json!({"id": "1", "channel_id": fake::FEED, "author": {"id": fake::PLAYER}, "content": "kick bravo"}));
    w.advance(3);
    assert_eq!(w.fake.in_channel(fake::FEED).len(), 1, "a line typed there is never answered");
}

/// A connection resumed (Discord's Reconnect, a dropped line) never stops the feed channels: the bot is online again
/// on RESUMED, with no GUILD_CREATE (audit 2026-12-07, C1).
#[test]
fn a_feed_channel_keeps_posting_after_a_resumed_connection() {
    let mut w = feed_on();
    w.advance(3);
    let clock = w.clock();
    w.bot.input(&discord::Cx { db: w.db.conn(), clock }, discord::Input::Closed { why: "resuming connection".into(), code: Some(4000), fatal: false });
    w.settle();
    w.dispatch("RESUMED", json!({}));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "hello there");
    w.advance(30);
    let all = w.posts(fake::FEED).join("\n");
    assert!(all.contains("hello there"), "{all}");
}

#[test]
fn a_busy_server_never_floods_its_feed_channel() {
    let mut w = feed_on();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    for n in 0..300 {
        w.console(ALPHA, "chat", json!({"channel": "all", "name": "Bravo", "id": id('b'), "text": format!("line {n}")}));
    }
    w.advance(60);
    let posts = w.posts(fake::FEED);
    assert!(posts.len() < 25, "lines go together: {}", posts.len());
    assert!(posts.join("\n").contains("line 299"));
    w.nothing_refused();
}

#[test]
fn the_board_is_edited_in_place_and_posted_again_if_deleted() {
    let mut w = World::with(&[("status.board.enabled", "true"), ("status.board.channel", "\"4002\"")]);
    w.advance(2);
    let cards = w.fake.in_channel(fake::PUBLIC).len();
    assert_eq!(cards, 2, "a card a server");
    let first = w.fake.in_channel(fake::PUBLIC)[0].clone();
    assert!(Fake::text_of(&first).contains("Guardian"));
    assert!(first.body["components"].to_string().contains("projectreclaimer.dev/join?server=203.0.113.4:11774"), "a Join button");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(121);
    assert_eq!(w.fake.in_channel(fake::PUBLIC).len(), 2, "edited in place");
    assert!(w.fake.messages.iter().any(|m| m.id == first.id && m.edits >= 1));
    w.fake.messages.iter_mut().for_each(|m| m.deleted = true);
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(121);
    w.jump(3601);
    w.advance(121);
    assert_eq!(w.fake.in_channel(fake::PUBLIC).len(), 2, "posted again: {:?}", w.fake.refused);
}

#[test]
fn the_presence_line_takes_turns_and_skips_a_line_with_nothing_to_say() {
    let mut w = World::with(&[("status.presence.enabled", "true"), ("status.presence.lines", "[\"{players_total} on {servers_up} servers\", \"{nothing}\", \"{map} on {server}\"]")]);
    w.advance(1);
    w.advance(121);
    let names: Vec<String> = w.fake.presences.iter().map(|p| p["activities"][0]["name"].as_str().unwrap_or("").to_owned()).collect();
    assert_eq!(names, ["0 on 2 servers", "Guardian on Alpha"], "{names:?}");
    assert_eq!(w.fake.presences[0]["status"], "online");
}

#[test]
fn tidying_deletes_in_bulk_what_is_young_enough_and_one_by_one_the_rest() {
    let mut w = World::new();
    for _ in 0..3 {
        let id = w.fake.next_id();
        w.fake.messages.push(fake::Posted { id: id.clone(), channel: fake::STAFF.into(), author: fake::BOT.into(), body: json!({"content": "x"}), edits: 0, at: w.fake.now, deleted: false, pinned: false });
        discord::store::tidy_later(w.db.conn(), fake::STAFF, &id, WALL0, "a test").unwrap();
    }
    w.jump(61);
    assert!(w.fake.in_channel(fake::STAFF).is_empty());
    assert!(w.fake.requests.iter().any(|(_, p)| p.ends_with("bulk-delete")));
    assert_eq!(w.count("SELECT COUNT(*) FROM tidy"), 0);
    w.nothing_refused();
}

#[test]
fn rank_roles_follow_huragoks_ranks_and_a_role_given_by_hand_is_taken_off() {
    let mut w = World::with(&[("roles.sync", "true"), ("link.enabled", "true")]);
    w.rank(&id('d'), "Mo", "moderator");
    let key = vergil::Book::new(w.db.conn()).player_key(&id('d'), "Mo", WALL0).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, ?2, 0)", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    w.jump(15 * 60 + 1);
    w.advance(8);
    assert!(w.fake.role_changes.contains(&("PUT".to_owned(), fake::PLAYER.to_owned(), fake::MOD_ROLE.to_owned())), "{:?} {:?} {:?}", w.fake.role_changes, w.fake.requests.iter().filter(|(_, p)| p.contains("members")).collect::<Vec<_>>(), (w.bot.waiting(w.clock().mono), w.bot.due(w.clock().mono).map(|d| d.duration_since(w.clock().mono))));
    assert!(w.fake.role_changes.contains(&("DELETE".to_owned(), fake::MOD.to_owned(), fake::MOD_ROLE.to_owned())), "not linked, not a moderator to Huragok: taken off");
    w.nothing_refused();
}

#[test]
fn the_bots_nickname_bio_channel_names_topics_and_voice_status_say_how_the_servers_are_only_when_it_changes() {
    let mut w = World::with(&[
        ("status.nickname.enabled", "true"),
        ("status.bio.enabled", "true"),
        ("status.channel_names.enabled", "true"),
        ("status.channel_names.channels", "{\"4005\": \"{players_total}-on-{servers_up}-up\"}"),
        ("status.topics.enabled", "true"),
        ("status.topics.channels", "{\"4005\": {\"server\": \"Alpha\", \"template\": \"{server} plays {map}\"}}"),
        ("status.voice_status.enabled", "true"),
        ("status.voice_status.channels", "{\"4002\": \"{players_total} playing\"}"),
    ]);

    w.advance(2);
    assert_eq!(w.fake.profile.get("nick").map(String::as_str), Some("Huragok · 0 on"));
    assert!(w.fake.profile.get("bio").is_some_and(|b| b.starts_with("2 servers up · 0 playing")), "{:?}", w.fake.profile);
    let feed = w.fake.channel(fake::FEED);
    assert_eq!((feed["name"].as_str(), feed["topic"].as_str()), (Some("0-on-2-up"), Some("Alpha plays Guardian")), "one change for both: they share 2 in 10 minutes");
    assert_eq!(w.fake.voice.get(fake::PUBLIC).map(String::as_str), Some("0 playing"));
    let renames = |w: &World| w.fake.requests.iter().filter(|(m, p)| m == "PATCH" && p == &format!("channels/{}", fake::FEED)).count();
    let profiles = |w: &World| w.fake.requests.iter().filter(|(m, p)| m == "PATCH" && p.ends_with("members/@me")).count();
    assert_eq!((renames(&w), profiles(&w)), (1, 2));
    // Nothing changed: nothing sent, however often it looks
    w.jump(30 * 60);
    w.advance(2);
    assert_eq!((renames(&w), profiles(&w)), (1, 2));
    // Someone on: each says so at its next look
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.jump(30 * 60);
    w.advance(2);
    assert_eq!(w.fake.profile.get("nick").map(String::as_str), Some("Huragok · 1 on"));
    assert_eq!(w.fake.channel(fake::FEED)["name"].as_str(), Some("1-on-2-up"));
    assert_eq!(w.fake.voice.get(fake::PUBLIC).map(String::as_str), Some("1 playing"));
    assert_eq!(renames(&w), 2);
    w.nothing_refused();
}

#[test]
fn seeding_asks_people_to_fill_a_server_with_a_few_on_once_a_cooldown_kept_through_a_restart() {
    let mut w = World::with(&[("status.seeding.enabled", "true"), ("feed.seeding.enabled", "true"), ("channels.info", "\"4002\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(40);
    let asked: Vec<String> = w.posts(fake::PUBLIC).into_iter().filter(|p| p.contains("come and fill it")).collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("Alpha has 1 on"));
    assert_eq!(w.count("SELECT COUNT(*) FROM cooldowns WHERE key = 'seeding:1'"), 1, "kept in cooldowns (X6)");
    w.jump(30 * 60);
    w.advance(40);
    let ever = w.fake.messages.iter().filter(|m| Fake::text_of(m).contains("come and fill it")).count();
    assert_eq!(ever, 1, "not again within cooldown_minutes (the one there taken down after its remove_after_minutes)");
}

#[test]
fn a_seeding_ping_goes_when_its_server_does() {
    let mut w = World::with(&[("status.seeding.enabled", "true"), ("feed.seeding.enabled", "true"), ("channels.info", "\"4002\"")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(40);
    let ping = w.fake.messages.iter().find(|m| Fake::text_of(m).contains("come and fill it")).cloned().expect("a seeding ping");
    assert_eq!(w.count("SELECT COUNT(*) FROM discord_posts WHERE key = 'news:seeding-wanted:1'"), 1, "kept by its server");
    w.server(ALPHA, "server.crashed", serde_json::json!({"why": "x"}));
    w.advance(65); // taken down at the next tidy (once a minute)
    assert!(w.fake.messages.iter().any(|m| m.id == ping.id && m.deleted), "\"come and fill it\" about a server that's crashed is taken down");
    assert_eq!(w.count("SELECT COUNT(*) FROM discord_posts WHERE key = 'news:seeding-wanted:1'"), 0, "and forgotten");
    w.nothing_refused();
}

#[test]
fn notify_pings_a_member_once_when_a_server_reaches_their_count_or_their_game_starts() {
    let mut w = World::with(&[("notify.enabled", "true"), ("channels.info", "\"4002\"")]);
    let asked = w.fake.slash(fake::PLAYER, "notify", Some("players"), &[("count", "2"), ("server", "Alpha")]);
    let asked = w.interact(asked);
    assert!(w.fake.answer_text(&asked).contains("You'll be pinged when Alpha reaches 2 players"));
    let game = w.fake.slash(fake::PLAYER, "notify", Some("game"), &[("mode", "slayer")]);
    w.interact(game);
    let listed = w.fake.slash(fake::PLAYER, "notify", Some("list"), &[]);
    let listed = w.interact(listed);
    assert!(w.fake.answer_text(&listed).contains("Alpha reaching 2 players") && w.fake.answer_text(&listed).contains("slayer starting on any server"));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    assert!(w.posts(fake::PUBLIC).is_empty(), "1 isn't 2");
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(2);
    let pings = w.fake.in_channel(fake::PUBLIC);
    assert_eq!(pings.len(), 1);
    assert!(Fake::text_of(pings[0]).starts_with(&format!("<@{}> Alpha has 2 players on now", fake::PLAYER)));
    assert_eq!(pings[0].body["allowed_mentions"]["users"][0], fake::PLAYER, "only them pinged");
    w.leave(ALPHA, 5);
    w.join(ALPHA, 6, "Delta", &id('d'));
    w.advance(2);
    assert_eq!(w.fake.in_channel(fake::PUBLIC).len(), 1, "once a cooldown");
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
    w.advance(2);
    assert!(w.fake.in_channel(fake::PUBLIC).iter().any(|p| Fake::text_of(p).contains("Team Slayer started on Alpha")));
    let stop = w.fake.slash(fake::PLAYER, "notify", Some("stop"), &[]);
    let stop = w.interact(stop);
    assert!(w.fake.answer_text(&stop).contains("Stopped 2 alerts"));
    w.nothing_refused();
}

#[test]
fn a_feed_channel_marks_the_game_where_the_window_does_when_its_console_reader_is_unverified() {
    // D31, approved 2 December 2026: its game's lines marked as the window marks its game
    let mut w = feed_on();
    w.unverified.push((ALPHA, "unverified: console".into(), true));
    w.advance(1);
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.advance(8);
    w.console(ALPHA, "phase", json!({"phase": "finished", "map": "Guardian", "mode": "Slayer"}));
    w.advance(8);
    let all = w.posts(fake::FEED).join("\n");
    assert!(all.contains("Guardian · Slayer started (unverified)"), "{all}");
    assert!(all.contains("Guardian · Slayer ended after") && all.lines().any(|l| l.contains("ended after") && l.ends_with("(unverified)")), "{all}");
    // Verified again (a newer Huragok, the server back on a version it knows): unmarked
    w.unverified.clear();
    w.advance(1);
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.advance(8);
    let last = w.posts(fake::FEED).last().cloned().unwrap_or_default();
    assert!(last.contains("Guardian · Slayer started") && !last.contains("(unverified)"), "{last}");
    w.nothing_refused();
}

#[test]
fn a_shadow_mute_is_never_in_a_server_feed_channel_and_the_staffs_card_says_it() {
    // P15: a shadow-muted player isn't told, and a feed channel's readers may be anyone, them too
    let mut w = World::with(&[("feed.moderation.enabled", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let shadow = vergil::MuteHow { kind: vergil::MuteKind::Voice, shadow: true };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "mute".into(), player: id('b'), time: Some("1h".into()), reason: "mic spam".into(), how: shadow }, "Alice");
    let text = vergil::MuteHow { kind: vergil::MuteKind::Text, shadow: false };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "mute".into(), player: id('c'), time: Some("1h".into()), reason: "spam".into(), how: text }, "Alice");
    w.settle_vergil();
    w.advance(8);
    let feed = w.posts(fake::FEED).join("\n");
    assert!(!feed.contains("muted Bravo"), "the shadow mute isn't in the feed: {feed}");
    assert!(feed.contains("muted Charlie"), "a mute they're told of is: {feed}");
    let logs = w.posts(fake::LOGS).join("\n");
    assert!(logs.contains("voice only, shadow: they aren't told"), "{logs}");
    assert!(logs.contains("text only"), "{logs}");
    // Nor is its lifting, which would tell them of it (decided 22 December 2026): an unmute of someone
    // whose last mute was a shadow one stays out of the feed; a told one's is in it
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    for player in [id('b'), id('c')] {
        let lifted = w.vergil.request(&cx, vergil::Ask::Act { verb: "unmute".into(), player, time: None, reason: String::new(), how: Default::default() }, "Alice");
        assert!(lifted.ok, "{}", lifted.message);
    }
    w.settle_vergil();
    w.advance(8);
    let feed = w.posts(fake::FEED).join("\n");
    assert!(feed.contains("unmuted Charlie"), "a told mute's lifting is in the feed: {feed}");
    assert!(!feed.contains("unmuted Bravo"), "a shadow mute's lifting isn't: {feed}");
    w.nothing_refused();
}

/// A strike's own acts stay off a server's feed channel, its card says them; a "kick, then mute" step's mute too. It is
/// a case of its own beside the kick's (audit 2026-12-07, A2), so the feed took it for a mute nobody's strike gave and
/// posted "Vergil muted Bravo" (Vergil's fixer, December 2026). A moderator's own mute is in the feed as before.
#[test]
fn a_kick_then_mute_strikes_mute_stays_off_the_feed_as_every_strikes_act_does() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.vergil.enabled", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    let rule = vergil::WordRule::new(1, "slurs")
        .with_words(["badword"])
        .with_steps([vergil::Step::new(1, vergil::Does::KickThenMute { kick: None, mute: Some(3600) })]);
    vergil::Book::new(w.db.conn()).save_rule(&rule).unwrap();
    let clock = w.clock();
    w.vergil.reload(&vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles });
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.chat(ALPHA, &id('b'), "you badword");
    w.settle_vergil();
    w.advance(8);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'mute'"), 1, "the strike's mute, a case of its own");
    assert_eq!(w.count("SELECT COUNT(*) FROM strikes"), 1);
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "mute".into(), player: id('c'), time: Some("1h".into()), reason: "spam".into(), how: Default::default() }, "Alice");
    w.settle_vergil();
    w.advance(8);
    let feed = w.posts(fake::FEED).join("\n");
    assert!(!feed.contains("muted Bravo") && !feed.contains("kicked Bravo"), "the strike's acts: {feed}");
    assert!(feed.contains("muted Charlie"), "a moderator's mute is in it: {feed}");
}

/// Feed lines and log lines show no previews of the links in them (SUPPRESS_EMBEDS beside the silent flag): a link a
/// player types in game chat is never a picture under the bot's name in a channel that may be public. A card's embed
/// is the bot's own and keeps showing (decided 22 December 2026, the audit of 7 December's design question).
#[test]
fn feed_lines_and_log_lines_show_no_previews_and_cards_still_show() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.audit.enabled", "true"), ("notes.enabled", "true"), ("commands.enabled", "true"), ("server_feeds.chat", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "look https://example.com/picture.png");
    // A log line (the audit feed's, as a note is written) and a card (a kick's ticket)
    let noted = w.fake.slash(fake::MOD, "note", Some("add"), &[("player", &id('b')), ("text", "posts https://example.com/x")]);
    w.interact(noted);
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "kick".into(), player: id('b'), time: None, reason: "spam".into(), how: Default::default() }, "Alice");
    w.settle_vergil();
    w.advance(8);
    let flags = |p: &fake::Posted| p.body["flags"].as_u64().unwrap_or(0);
    let chat = w.fake.in_channel(fake::FEED).into_iter().find(|p| Fake::text_of(p).contains("example.com/picture.png")).cloned().expect("the chat line");
    assert_eq!(flags(&chat), 4096 | 4, "silent, no previews");
    let lines: Vec<fake::Posted> = w.fake.in_channel(fake::LOGS).into_iter().filter(|p| p.body["embeds"].as_array().is_none_or(Vec::is_empty)).cloned().collect();
    assert!(lines.iter().any(|p| Fake::text_of(p).contains("wrote a note on Bravo")), "the audit feed's line: {:?}", w.posts(fake::LOGS));
    assert!(lines.iter().all(|p| flags(p) & 4 != 0), "no previews in a log's lines: {:?}", lines.iter().map(|p| &p.body).collect::<Vec<_>>());
    let cards: Vec<&fake::Posted> = w.fake.messages.iter().filter(|p| p.body["embeds"].as_array().is_some_and(|e| !e.is_empty())).collect();
    assert!(!cards.is_empty(), "a card");
    assert!(cards.iter().all(|p| flags(p) & 4 == 0), "a card's embed shows");
    w.nothing_refused();
}
