//! Editing through the service (D10): every change the window and the commands make goes over the local connection
//! (here, the fleet's own channel, as the connection hands a request on), is checked as it's read, written once in the
//! database, and answered in plain sentences. Word rules with strikes are retired, never deleted; nothing removes a
//! server's files.

use db::rusqlite::params;
use discord::fake;
use service::ipc::{Reply, Request};
use service::store::Store;

use crate::discord::{Running, running_with};

const BRAVO: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn count(run: &Running, sql: &str) -> i64 {
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn text(run: &Running, sql: &str) -> String {
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn yes(reply: &Reply) {
    assert!(reply.ok, "{}", reply.message);
}

fn no(reply: &Reply, says: &str) {
    assert!(!reply.ok, "{}", reply.message);
    assert!(reply.message.contains(says), "{}", reply.message);
}

/// Bravo seen once, and Alpha a server folder that never starts by itself (it's never meant to run here).
fn prepare(servers: &std::path::Path, store: &Store) {
    store.conn().execute("INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES (1, ?1, 1, 1, 'Bravo Player', 1)", params![BRAVO]).unwrap();
    let folded = vergil::text::plain("Bravo Player");
    store.conn().execute("INSERT INTO player_names (player, name, folded, first_seen, last_seen) VALUES (1, 'Bravo Player', ?1, 1, 1)", params![folded]).unwrap();
    let folder = servers.join("Alpha");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(service::folders::CONFIG), crate::harness::block("Alpha", 46990)).unwrap();
    let program = if cfg!(windows) { service::folders::EXECUTABLE } else { service::folders::NATIVE };
    std::fs::write(folder.join(program), b"MZ").unwrap();
    store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:1', 'autostart', 'false', 0)", []).unwrap();
}

#[test]
fn word_rules_and_names_are_written_once_and_a_rule_with_strikes_is_retired_never_deleted() {
    let run = running_with("editing-lists", prepare);
    let save = |id, name: &str, words: &[&str], steps: &str| Request::RuleSave {
        id,
        name: name.into(),
        words: words.iter().map(|w| w.to_string()).collect(),
        steps: steps.into(),
        match_names: true,
    };
    // Made, its steps as rows; a mistake refused as a sentence, nothing written
    yes(&run.ask(save(None, "Threats", &["kys", "kill yourself"], "mute 1d, kick 1h, ban")));
    assert_eq!(count(&run, "SELECT count(*) FROM word_rules WHERE name = 'threats'"), 1, "kept in lower case, as !banword keeps it");
    assert_eq!(count(&run, "SELECT count(*) FROM word_rule_steps s JOIN word_rules r ON r.id = s.rule WHERE r.name = 'threats'"), 3);
    no(&run.ask(save(None, "spam", &["buy now"], "mute")), "Not saved: in \"mute\": a mute needs a time");
    no(&run.ask(save(None, "threats", &["x"], "ban")), "Not saved:");
    assert_eq!(count(&run, "SELECT count(*) FROM word_rules"), 1);
    yes(&run.ask(save(None, "spam", &["buy now"], "report")));
    // Edited in place: its words and steps
    let threats = count(&run, "SELECT id FROM word_rules WHERE name = 'threats'");
    let edited = run.ask(save(Some(threats), "threats", &["kys"], "mute 1d, ban"));
    yes(&edited);
    assert!(edited.message.contains("The threats rule is saved, with 1 word"), "{}", edited.message);
    assert_eq!(text(&run, "SELECT words FROM word_rules WHERE name = 'threats'"), "kys");
    // Moved: spam above threats
    yes(&run.ask(Request::RuleMove { rule: "spam".into(), up: true }));
    assert_eq!(text(&run, "SELECT name FROM word_rules ORDER BY position, id LIMIT 1"), "spam");
    no(&run.ask(Request::RuleMove { rule: "spam".into(), up: true }), "The spam rule is first already.");
    // A strike on threats: retired, its row and strike kept; spam, with none, goes
    run.ask(Request::Status);
    {
        let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
        db.execute("INSERT INTO strikes (time, player, rule, step, source, by_name) VALUES (1, 1, ?1, 1, 'chat', 'Vergil')", params![threats]).unwrap();
    }
    let retired = run.ask(Request::RuleRetire { rule: "threats".into() });
    yes(&retired);
    assert!(retired.message.starts_with("The threats rule is retired: its 1 strike stays on the record."), "{}", retired.message);
    assert_eq!(count(&run, "SELECT count(*) FROM word_rules WHERE name = 'threats' AND retired IS NOT NULL"), 1);
    assert_eq!(count(&run, "SELECT count(*) FROM strikes"), 1);
    yes(&run.ask(Request::RuleRetire { rule: "spam".into() }));
    assert_eq!(count(&run, "SELECT count(*) FROM word_rules WHERE name = 'spam'"), 0, "no strikes: gone");
    assert!(run.ask(Request::Moderation).moderation.unwrap().rules.is_empty(), "retired rules aren't listed");
    // Banned names: banned with a note, lifted; one never banned is said
    yes(&run.ask(Request::NameBan { name: "xXSlayerXx".into(), note: "impersonating staff".into() }));
    assert_eq!(text(&run, "SELECT note FROM banned_names"), "impersonating staff");
    yes(&run.ask(Request::NameLift { name: "xxslayerxx".into(), id: None }));
    assert_eq!(count(&run, "SELECT count(*) FROM banned_names"), 0);
    no(&run.ask(Request::NameLift { name: "Nobody".into(), id: None }), "No banned name is Nobody");
    // By its id, as the window lifts it: the window shows a right-to-left override as ? and can't send the name back
    // as it's kept (the audit of 7 December 2026, G8: "No banned name is Adm?nimda")
    yes(&run.ask(Request::NameBan { name: "Adm\u{202e}nimda".into(), note: "impersonation".into() }));
    let id = run.ask(Request::Moderation).moderation.unwrap().names[0].id;
    no(&run.ask(Request::NameLift { name: "Adm?nimda".into(), id: None }), "No banned name is Adm?nimda");
    yes(&run.ask(Request::NameLift { name: "Adm?nimda".into(), id: Some(id) }));
    assert_eq!(count(&run, "SELECT count(*) FROM banned_names"), 0);
    no(&run.ask(Request::NameLift { name: "Adm?nimda".into(), id: Some(id) }), "Adm?nimda isn't a banned name any more.");
    // Each written in the log, Vergil's and the request's
    assert!(count(&run, "SELECT count(*) FROM events WHERE part = 'VRGL' AND kind IN ('rule', 'name')") >= 6);
    assert!(count(&run, "SELECT count(*) FROM events WHERE kind = 'request' AND text LIKE 'asked over the local connection: make the word rule%'") >= 1);
}

#[test]
fn a_players_rank_notes_and_flags_and_huragoks_own_settings_are_set_through_the_service() {
    let run = running_with("editing-players", prepare);
    // Rank: the host may give any; refused as a sentence when it isn't one
    let ranked = run.ask(Request::Rank { player: "Bravo Player".into(), rank: "moderator".into(), sure: false });
    yes(&ranked);
    assert!(ranked.message.contains("is a moderator now (had none)"), "{}", ranked.message);
    assert_eq!(text(&run, "SELECT rank FROM ranks WHERE player = 1"), "moderator");
    no(&run.ask(Request::Rank { player: BRAVO.into(), rank: "boss".into(), sure: false }), "'boss' isn't a rank");
    yes(&run.ask(Request::Rank { player: BRAVO.into(), rank: "player".into(), sure: false }));
    assert_eq!(count(&run, "SELECT count(*) FROM ranks"), 0);
    // Notes and flags, read back on their card
    yes(&run.ask(Request::Note { player: "bravo".into(), text: "watch for voice abuse".into() }));
    let card = run.ask(Request::Player { player: BRAVO.into() }).player.unwrap();
    assert_eq!(card.notes.len(), 1);
    assert_eq!((card.notes[0].by.as_str(), card.notes[0].text.as_str()), ("Host", "watch for voice abuse"));
    assert!(card.flag_words.contains(&"watch".to_string()), "{:?}", card.flag_words);
    yes(&run.ask(Request::NoteRemove { id: card.notes[0].id }));
    assert_eq!(count(&run, "SELECT count(*) FROM notes"), 0);
    yes(&run.ask(Request::Flag { player: BRAVO.into(), flag: "watch".into(), why: "smurf".into(), clear: false }));
    assert_eq!(text(&run, "SELECT why FROM flags"), "smurf");
    no(&run.ask(Request::Flag { player: BRAVO.into(), flag: "nonsense".into(), why: String::new(), clear: false }), "There's no flag called nonsense: it's one of");
    yes(&run.ask(Request::Flag { player: BRAVO.into(), flag: "watch".into(), why: String::new(), clear: true }));
    assert_eq!(count(&run, "SELECT count(*) FROM flags"), 0);
    no(&run.ask(Request::Note { player: "Zed".into(), text: "x".into() }), "Nobody Huragok has seen goes by Zed.");
    // Huragok's own settings: each with what it means; checked; in force at once; back to the default
    let settings = run.ask(Request::Settings).settings;
    let relay = settings.iter().find(|s| s.key == "stats.relay").unwrap();
    assert!(relay.meaning.contains("stats service") && relay.value == "true" && !relay.set, "{relay:?}");
    let set = run.ask(Request::Setting { key: "stats.relay".into(), value: Some("off".into()) });
    yes(&set);
    assert!(set.message.contains("in force as each server next starts"), "{}", set.message);
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = '' AND key = 'stats.relay'"), "false");
    no(&run.ask(Request::Setting { key: "process.priority".into(), value: Some("sideways".into()) }), "is one of off, idle");
    no(&run.ask(Request::Setting { key: "restarts.daily_restart".into(), value: Some("25:00".into()) }), "Daily restart:");
    yes(&run.ask(Request::Setting { key: "name".into(), value: Some("The Monitor".into()) }));
    yes(&run.ask(Request::Setting { key: "stats.relay".into(), value: None }));
    // A key nothing reads is refused, the close one named; one the window doesn't list but the code reads is taken
    no(&run.ask(Request::Setting { key: "stats.realy".into(), value: Some("false".into()) }), "did you mean stats.relay?");
    assert_eq!(count(&run, "SELECT count(*) FROM settings WHERE scope = '' AND key = 'stats.realy'"), 0, "stored silently before");
    let dead = run.ask(Request::Setting { key: "watchdog.dead".into(), value: Some("act".into()) });
    yes(&dead);
    assert!(dead.message.contains("in force at once"), "{}", dead.message);
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = '' AND key = 'watchdog.dead'"), "\"act\"");
    no(&run.ask(Request::Setting { key: "watchdog.drop_share".into(), value: Some("2".into()) }), "a share from 0 to 1");
    no(&run.ask(Request::Setting { key: "servers_folder".into(), value: Some("D:/Elsewhere".into()) }), "huragok move-servers");
    assert_eq!(count(&run, "SELECT count(*) FROM settings WHERE scope = '' AND key = 'stats.relay'"), 0);
}

#[test]
fn a_players_card_puts_them_on_the_keep_list_the_huragok_page_types_into_and_takes_them_off() {
    // Decided 4 December 2026: "Never moved by team balance" on a player's card, the same balance.keep
    let run = running_with("editing-keep", prepare);
    let other = "c".repeat(64);
    yes(&run.ask(Request::Setting { key: "balance.keep".into(), value: Some(other.clone()) }));
    assert!(!run.ask(Request::Player { player: BRAVO.into() }).player.unwrap().balance_kept);
    let kept = run.ask(Request::BalanceKeep { player: "Bravo Player".into(), keep: true });
    yes(&kept);
    assert_eq!(kept.message, "Bravo Player is never moved by team balance now (the keep list).");
    let stored = text(&run, "SELECT value FROM settings WHERE scope = '' AND key = 'balance.keep'");
    assert_eq!(stored, format!("\"{other} {BRAVO}\""), "the list as typed, theirs added the way the page writes it");
    assert!(run.ask(Request::Player { player: BRAVO.into() }).player.unwrap().balance_kept, "their card says so");
    let page = run.ask(Request::Settings).settings;
    assert!(page.iter().any(|s| s.key == "balance.keep" && s.value.contains(BRAVO)), "the Huragok page's list has them");
    let again = run.ask(Request::BalanceKeep { player: BRAVO.into(), keep: true });
    assert!(again.ok && again.message.contains("is on the keep list already"), "{}", again.message);
    // Taken off: the rest of the list stays
    yes(&run.ask(Request::BalanceKeep { player: BRAVO.into(), keep: false }));
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = '' AND key = 'balance.keep'"), format!("\"{other}\""));
    assert!(!run.ask(Request::Player { player: BRAVO.into() }).player.unwrap().balance_kept);
    let not = run.ask(Request::BalanceKeep { player: BRAVO.into(), keep: false });
    assert!(not.ok && not.message == "Bravo Player isn't on the keep list.", "{}", not.message);
    no(&run.ask(Request::BalanceKeep { player: "Zed".into(), keep: true }), "Nobody Huragok has seen goes by Zed.");
    // A list typed wrong on the page (a name, not an ID) is said, never written over
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    db.execute("UPDATE settings SET value = '\"Bravo\"' WHERE scope = '' AND key = 'balance.keep'", []).unwrap();
    drop(db);
    no(&run.ask(Request::BalanceKeep { player: BRAVO.into(), keep: true }), "balance.keep");
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = '' AND key = 'balance.keep'"), "\"Bravo\"");
}

#[test]
fn the_windows_boot_is_full_until_it_has_played_once_and_the_start_up_check_reads_the_database_and_the_bot() {
    let run = running_with("editing-boot", prepare);
    // Never played: the full boot, whatever window.boot says
    let view = run.ask(Request::Boot { played: false }).boot.unwrap();
    assert_eq!((view.mode.as_str(), view.played, view.plays()), ("full", None, service::clearance::Mode::Full));
    yes(&run.ask(Request::Setting { key: "window.boot".into(), value: Some("quick".into()) }));
    no(&run.ask(Request::Setting { key: "window.boot".into(), value: Some("sometimes".into()) }), "one of full, quick, off");
    assert_eq!(run.ask(Request::Boot { played: false }).boot.unwrap().plays(), service::clearance::Mode::Full, "the first start plays it all");
    // The full boot plays: kept as played (the first time only), and the setting holds from then on
    let first = run.ask(Request::Boot { played: true }).boot.unwrap();
    assert!(first.played.is_some());
    assert_eq!(first.plays(), service::clearance::Mode::Quick);
    let again = run.ask(Request::Boot { played: true }).boot.unwrap();
    assert_eq!(again.played, first.played, "the first time is kept");
    assert_eq!(text(&run, "SELECT value FROM meta WHERE key = 'boot_played'"), first.played.unwrap().to_string());
    let shown = run.ask(Request::Settings).settings;
    let boot = shown.iter().find(|s| s.key == "window.boot").unwrap();
    assert_eq!((boot.value.as_str(), boot.choices.clone()), ("quick", vec!["full".to_string(), "quick".into(), "off".into()]));
    // The start-up check's facts: the version, the database's quick check, the bot (the fake Discord's)
    let reply = run.ask(Request::Clearance);
    yes(&reply);
    let facts = reply.clearance.unwrap();
    assert_eq!((facts.version.as_str(), facts.database.as_str()), (env!("CARGO_PKG_VERSION"), "ok"));
    assert_eq!(facts.schema, db::SCHEMA_VERSION.to_string());
    assert!(facts.bot.on && facts.bot.token && (!facts.bot.online || facts.bot.guild == "Test Discord"), "{:?}", facts.bot);
}

#[test]
fn a_servers_own_settings_and_where_the_bot_posts_are_set_through_the_service() {
    let run = running_with("editing-servers-discord", prepare);
    run.wait("Alpha known", |r| r.ask(Request::Status).status.is_some_and(|s| s.rows.iter().any(|row| row.name == "Alpha")));
    // A server's own settings: kept in its scope, shown on its row, never in its files
    let config = std::fs::read_to_string(run.root.join("servers").join("Alpha").join(service::folders::CONFIG)).unwrap();
    let set = |key: &str, value: Option<&str>| Request::ServerSetting { server: "Alpha".into(), key: key.into(), value: value.map(str::to_string) };
    yes(&run.ask(set("daily_restart", Some("05:30"))));
    yes(&run.ask(set("priority", Some("normal"))));
    no(&run.ask(set("priority", Some("ludicrous"))), "Its priority is one of off, idle");
    no(&run.ask(set("password", Some("x"))), "'password' isn't one of a server's own settings: autostart, daily_restart, priority, reclaimer_update, mod_update, team_balance.");
    no(&run.ask(Request::ServerSetting { server: "Zulu".into(), key: "priority".into(), value: None }), "There's no one server called 'Zulu'.");
    let row = run.ask(Request::Status).status.unwrap().rows.into_iter().find(|r| r.name == "Alpha").unwrap();
    assert_eq!((row.own.daily_restart.as_str(), row.own.priority.as_str(), row.own.autostart), ("05:30", "normal", false));
    // Team balance (E7, P19): off until turned on, on its row once it is
    assert!(!row.own.team_balance);
    let on = run.ask(set("team_balance", Some("on")));
    yes(&on);
    assert!(on.message.contains("Alpha: team balance is true now (in force at once)."), "{}", on.message);
    let row = run.ask(Request::Status).status.unwrap().rows.into_iter().find(|r| r.name == "Alpha").unwrap();
    assert!(row.own.team_balance);
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = 'server:1' AND key = 'team_balance'"), "true");
    yes(&run.ask(set("daily_restart", None)));
    let row = run.ask(Request::Status).status.unwrap().rows.into_iter().find(|r| r.name == "Alpha").unwrap();
    assert_eq!(row.own.daily_restart, "", "Huragok's again");
    assert_eq!(std::fs::read_to_string(run.root.join("servers").join("Alpha").join(service::folders::CONFIG)).unwrap(), config, "its file untouched");
    // Where the bot posts: its Discord's channels to pick from, each server's feed (none until picked), each kind
    run.wait("the bot online", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    let view = run.ask(Request::Discord).discord.unwrap();
    assert!(view.feeds_by_id.is_empty(), "no feed by default (D22)");
    assert!(view.choices.iter().any(|(id, _)| id == fake::FEED), "{:?}", view.choices);
    assert!(view.kinds.iter().any(|(kind, _)| kind == "alerts-crashed"));
    yes(&run.ask(Request::DiscordFeed { server: "Alpha".into(), channel: fake::FEED.into() }));
    assert_eq!(text(&run, "SELECT channel FROM server_feeds WHERE server = 1"), fake::FEED);
    assert_eq!(run.ask(Request::Discord).discord.unwrap().feeds_by_id, [(1, fake::FEED.to_string(), run.ask(Request::Discord).discord.unwrap().feeds_by_id[0].2.clone())]);
    no(&run.ask(Request::DiscordFeed { server: "Alpha".into(), channel: "#no-such-channel".into() }), "There's no channel #no-such-channel in the bot's Discord");
    yes(&run.ask(Request::DiscordFeed { server: "Alpha".into(), channel: String::new() }));
    assert_eq!(count(&run, "SELECT count(*) FROM server_feeds"), 0);
    yes(&run.ask(Request::DiscordChannel { key: "info".into(), channel: fake::PUBLIC.into() }));
    assert_eq!(text(&run, "SELECT value FROM settings WHERE scope = 'discord' AND key = 'channels.info'"), format!("\"{}\"", fake::PUBLIC));
    no(&run.ask(Request::DiscordChannel { key: "lobby".into(), channel: fake::PUBLIC.into() }), "'lobby' isn't one of the bot's channels");
    yes(&run.ask(Request::DiscordKind { kind: "alerts-crashed".into(), channel: "staff".into() }));
    assert_eq!(text(&run, "SELECT channel FROM discord_kinds WHERE kind = 'alerts-crashed'"), "staff");
    no(&run.ask(Request::DiscordKind { kind: "nope".into(), channel: "staff".into() }), "'nope' isn't a kind of message the bot posts.");
    let view = run.ask(Request::Discord).discord.unwrap();
    assert!(view.kinds.iter().any(|(kind, channel)| kind == "alerts-crashed" && channel == "staff"));
}

#[test]
fn the_python_bots_webhook_addresses_go_only_when_picked_and_before_the_takeover_is_proven_only_when_sure() {
    // D16: they came over as secrets so going back to the Python Huragok keeps working
    let run = running_with("editing-webhooks", |servers, store| {
        prepare(servers, store);
        let took = serde_json::json!({"folder": servers.join("HuragokPython").display().to_string(), "at": jiff::Timestamp::now().as_second() - 3600});
        store.conn().execute("INSERT INTO meta (key, value) VALUES ('took_over_from', ?1)", params![took.to_string()]).unwrap();
        store
            .conn()
            .execute_batch(
                "INSERT INTO secrets (name, value, set_at) VALUES ('discord_webhook:alerts', CAST('https://example.invalid/api/webhooks/1/x' AS BLOB), 1),
                   ('discord_webhook:feeds.also.1', CAST('https://example.invalid/api/webhooks/2/y' AS BLOB), 1);",
            )
            .unwrap();
    });
    let looked = run.ask(Request::Cleanup { remove: Vec::new(), sure: false });
    yes(&looked);
    let item = looked.cleanup.iter().find(|item| item.key == service::cleanup::WEBHOOKS).expect("offered");
    assert!(item.what.contains("(2 addresses)") && item.confirm.contains("isn't a week old yet"), "{item:?}");
    // Picked without the yes it asks for: kept, and why is said
    let kept = run.ask(Request::Cleanup { remove: vec![service::cleanup::WEBHOOKS.into()], sure: false });
    assert!(!kept.ok && kept.message.contains("it asks first"), "{}", kept.message);
    assert_eq!(count(&run, "SELECT count(*) FROM secrets WHERE name LIKE 'discord_webhook:%'"), 2);
    // Said yes: gone, and nothing else of the secrets
    yes(&run.ask(Request::Cleanup { remove: vec![service::cleanup::WEBHOOKS.into()], sure: true }));
    assert_eq!(count(&run, "SELECT count(*) FROM secrets WHERE name LIKE 'discord_webhook:%'"), 0);
    assert_eq!(count(&run, "SELECT count(*) FROM secrets WHERE name = 'discord_token'"), 1, "the bot's token stays");
    assert!(run.ask(Request::Cleanup { remove: Vec::new(), sure: false }).cleanup.iter().all(|item| item.key != service::cleanup::WEBHOOKS), "not offered again");
}
