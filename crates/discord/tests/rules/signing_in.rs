//! Signing in, and what's kept about it: the token and the portal's switches read before a login, logins counted
//! and stopped at the day's allowance, the intents asked for only when the portal allows them, the commands
//! registered once and again only when they change.

use discord::fake;
use discord::Phase;

use crate::world::*;

#[test]
fn signing_in_reads_the_token_and_the_portals_switches_first_and_counts_each_login() {
    let w = World::new();
    assert!(w.online(), "{:?} {:?}", w.bot.phase(), w.logs);
    let first: Vec<&str> = w.fake.requests.iter().take(2).map(|(_, p)| p.as_str()).collect();
    assert_eq!(first, ["users/@me", "applications/@me"], "read before any login");
    assert_eq!(w.fake.identifies, 1);
    let clock = w.clock();
    assert_eq!(w.bot.logins_today(&discord::Cx { db: w.db.conn(), clock }), 1);
    w.nothing_refused();
}

#[test]
fn a_bad_token_never_costs_a_login() {
    let mut w = World::new();
    w.fake.token = "another.token".into();
    w.fake.identifies = 0;
    w.db.conn().execute("UPDATE secrets SET value = ?1 WHERE name = 'discord_token'", [b"Bot wrong.token".to_vec()]).unwrap();
    w.advance(3);
    assert!(matches!(w.bot.phase(), Phase::Waiting(why) if why.contains("refused the token")), "{:?}", w.bot.phase());
    assert_eq!(w.fake.identifies, 0, "the token was read first, over the web API");
    assert!(!w.logs.iter().any(|l| l.contains("wrong.token")), "a token is never said");
}

#[test]
fn logins_stop_at_the_days_allowance() {
    let mut w = World::with(&[("limits.logins_per_day", "3")]);
    for _ in 0..4 {
        w.dispatch("READY", w.fake.ready("ws://fake"));
    }
    assert!(matches!(w.bot.phase(), Phase::Waiting(why) if why.contains("signed in")), "{:?}", w.bot.phase());
    // "It stays off until tomorrow": and the next UTC day it signs in by itself (audit 2026-12-07, C8)
    let connects = w.connects.len();
    w.advance(5);
    assert_eq!(w.connects.len(), connects, "not today");
    w.jump(86_400 + 60);
    w.advance(5);
    assert!(w.connects.len() > connects, "a new day, and the bot never signed in again: {:?}", w.bot.phase());
    assert!(w.online(), "{:?}", w.bot.phase());
}

#[test]
fn role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it() {
    let w = World::with(&[("roles.sync", "true")]);
    assert_eq!(w.connects.last().copied(), Some(3), "guilds and members, with the portal's switch on");
    let mut off = World::new();
    off.fake.flags = 0;
    off.set("roles.sync", "true");
    off.set("guild", "\"1000\"");
    // Signing in again reads the portal first: the switch is off, so it isn't asked for
    off.db.conn().execute("UPDATE secrets SET value = ?1 WHERE name = 'discord_token'", [b"fake.bot.token ".to_vec()]).unwrap();
    off.advance(3);
    assert_eq!(off.connects.last().copied(), Some(1), "{:?}", off.connects);
}

#[test]
fn the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.advance(2);
    let registered = || w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count();
    let once = registered();
    assert_eq!(once, 1);
    assert!(w.fake.commands[fake::GUILD].iter().any(|c| c["name"] == "kick"), "every in-game command as a slash command");
    // Signing in again: read back, the same, so not registered again
    w.dispatch("GUILD_CREATE", w.fake.guild_create());
    w.advance(2);
    assert_eq!(w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count(), 1);
    // The bot removed and invited back: its commands went with it, unsaid
    w.fake.commands.clear();
    w.dispatch("GUILD_CREATE", w.fake.guild_create());
    w.advance(2);
    assert_eq!(w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count(), 2);
    w.set("notes.enabled", "true");
    w.advance(2);
    assert_eq!(w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count(), 3);
    w.nothing_refused();
}

#[test]
fn registration_waits_after_four_in_two_minutes() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    for hidden in ["kick", "ban", "mute", "warn", "whois", "said"] {
        w.set("commands.hidden", &format!("[\"{hidden}\"]"));
    }
    let registered = w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count();
    assert!(registered <= 4, "{registered}");
    w.advance(121);
    let later = w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count();
    assert!(later > registered, "registered once the window allowed");
    w.nothing_refused();
}

#[test]
fn switched_off_it_closes_and_offers_no_commands_in_game() {
    let mut w = World::with(&[("feed.calls.enabled", "true")]);
    assert!(w.bot_commands.contains(&"calladmin".to_owned()));
    w.set("mode", "\"off\"");
    assert_eq!(w.bot.phase(), &Phase::Off);
    assert!(w.bot_commands.is_empty(), "!help never offers what would reach nobody");
}

#[test]
fn huragoks_start_is_said_once_the_bot_is_in_its_discord_and_not_after_a_sign_in_long_after() {
    let mut w = World::with(&[("mode", "\"off\""), ("feed.alerts.enabled", "true")]);
    w.happened(discord::Happened::Started { version: "1.2.3".into() });
    assert!(w.posts(fake::LOGS).is_empty());
    w.set("mode", "\"bot\"");
    w.advance(3);
    assert!(w.online());
    // Each change Discord took is a line of its own, kept in the events table: the proof a host's test leaves
    assert!(w.logs.iter().any(|l| l.starts_with("Discord took") && l.contains(", message ")), "{:?}", w.logs);
    assert!(!w.logs.iter().any(|l| l.contains(fake::TOKEN)));
    let said: Vec<String> = w.posts(fake::LOGS).into_iter().filter(|p| p.contains("1.2.3")).collect();
    assert_eq!(said.len(), 1, "{:?} {:?}", w.fake.messages.iter().map(|m| (m.channel.clone(), fake::Fake::text_of(m))).collect::<Vec<_>>(), w.logs);
    // Huragok started long before the bot could sign in: that start isn't news
    let mut w = World::with(&[("mode", "\"off\""), ("feed.alerts.enabled", "true")]);
    w.happened(discord::Happened::Started { version: "1.2.3".into() });
    w.jump(301);
    w.set("mode", "\"bot\"");
    w.advance(3);
    assert!(w.online());
    assert!(!w.posts(fake::LOGS).iter().any(|p| p.contains("1.2.3")));
}

/// A connection twilight resumes (Discord's Reconnect, a dropped line, a missed heartbeat: a close that isn't fatal,
/// then RESUMED) is the same session: Discord sends no GUILD_CREATE for it, and the bot is online again all the same
/// (audit 2026-12-07, C1).
#[test]
fn a_resumed_connection_is_online_again() {
    let mut w = World::new();
    assert!(w.online());
    let clock = w.clock();
    // What the runner hands on for Discord's Reconnect: twilight closes with 4000 and resumes by itself
    w.bot.input(&discord::Cx { db: w.db.conn(), clock }, discord::Input::Closed { why: "resuming connection".into(), code: Some(4000), fatal: false });
    w.settle();
    assert_eq!(w.bot.phase(), &Phase::SigningIn, "while it's gone");
    w.dispatch("RESUMED", serde_json::json!({}));
    w.advance(10);
    assert_eq!(w.bot.phase(), &Phase::Online, "a resumed session is the same session: online again");
    assert_eq!(w.fake.identifies, 1, "a resume is no login");
}

/// A resumed connection while the bot waits on the host (no Discord picked yet) still says what to do: a resume brings
/// no READY or GUILD_CREATE to say it again, so "signing in" stayed for good, hiding `/huragok claim`.
#[test]
fn a_resumed_connection_still_says_what_the_host_has_to_do() {
    let mut w = World::with(&[("ranks.faculty", "[]"), ("guild", "\"\"")]);
    let waiting = w.bot.phase().clone();
    assert!(matches!(&waiting, Phase::Waiting(why) if why.contains("no Discord picked yet")), "{waiting:?}");
    let clock = w.clock();
    w.bot.input(&discord::Cx { db: w.db.conn(), clock }, discord::Input::Closed { why: "resuming connection".into(), code: Some(4000), fatal: false });
    w.settle();
    w.dispatch("RESUMED", serde_json::json!({}));
    w.advance(10);
    assert_eq!(w.bot.phase(), &waiting, "still what the host has to do");
}

/// Once Discord refuses the token (reset on the portal), nothing more is sent with it: what waits, and what comes
/// after, is kept, said once, and goes when the host puts the new token in (audit 2026-12-07, C7).
#[test]
fn a_refused_token_stops_what_would_carry_it_until_a_new_one_is_put_in() {
    let mut w = World::with(&[("feed.alerts.enabled", "true")]);
    w.up = vec![(ALPHA, false), (BRAVO, false)];
    // The host resets the token on the portal: Huragok's is refused from now on
    w.fake.token = "a.reset.token".into();
    let before = w.fake.requests.len();
    for (server, name) in [(ALPHA, "server.crashed"), (BRAVO, "server.crashed"), (ALPHA, "server.hung"), (BRAVO, "server.hung")] {
        w.server(server, name, serde_json::json!({"why": "x"}));
    }
    w.advance(30);
    let sent = w.fake.requests.len() - before;
    assert!(matches!(w.bot.phase(), Phase::Waiting(why) if why.contains("refused the token")), "{:?}", w.bot.phase());
    assert_eq!(sent, 1, "after the first 401, nothing more is sent with a refused token: {:?}", &w.fake.requests[before..]);
    assert_eq!(w.logs.iter().filter(|l| l.contains("refused the token")).count(), 1, "said once: {:?}", w.logs);
    // What's held isn't due: the service's loop sleeps until something else wakes it, never spinning on a "now" that
    // sends nothing, and closing Huragok doesn't wait for it
    let now = w.clock().mono;
    assert!(!w.bot.waiting(now).0.is_empty(), "kept");
    assert_eq!(w.bot.due(now), None, "nothing is due while it's held");
    assert!(!w.bot.draining(now, now + std::time::Duration::from_secs(5)), "nothing to wait for while closing");
    // The host puts the new one in: it signs in, and what waited goes
    w.db.conn().execute("UPDATE secrets SET value = ?1 WHERE name = 'discord_token'", [b"a.reset.token".to_vec()]).unwrap();
    w.advance(30);
    assert!(w.online(), "{:?}", w.bot.phase());
    let alerts = w.posts(fake::ALERTS).join("\n");
    assert!(alerts.contains("Bravo"), "what waited went: {alerts}");
}

/// A token pasted with a character of more than one byte among its first four (a no-break space after "Bot", from a
/// web page) is never a panic: it's refused as not a bot token, the rest of it never said (audit 2026-12-07, C13).
#[test]
fn a_pasted_token_with_a_wide_character_is_refused_never_a_panic() {
    let mut w = World::new();
    let pasted = "Bot\u{a0}MTIz.abc.def";
    assert_eq!(discord::Token::new(pasted).expose(), pasted, "kept as typed");
    assert_eq!(discord::Token::new("Bot MTIz.abc.def").expose(), "MTIz.abc.def", "a plain space still taken off");
    let clock = w.clock();
    let said = w.bot.set_token(&discord::Cx { db: w.db.conn(), clock }, pasted);
    assert!(matches!(&said, Err(why) if why.contains("isn't a bot token") && !why.contains("MTIz")), "{said:?}");
    w.advance(2);
    assert!(w.online(), "the token kept is untouched: {:?}", w.bot.phase());
}
