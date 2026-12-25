//! Feeds and message kinds: a feed switched off posts nothing, its servers and sources narrow it, a failed action
//! says so, what Vergil only would have done is for its own feed, a feed's style, the colours, and the settings that
//! say which servers and texts (the Python version's test_feeds.py, test_discord_config.py, test_settings_checked.py).

use discord::fake::{self, Fake};
use discord::Settings;
use serde_json::json;

use crate::world::*;

/// Staff act through Huragok's own window (the source `window`), as the GUI asks Vergil.
fn ask(w: &mut World, verb: &str, player: &str, time: Option<&str>, reason: &str) {
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: verb.into(), player: player.into(), time: time.map(str::to_owned), reason: reason.into(), how: Default::default() }, "Alice");
    w.settle_vergil();
}

fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn a_feed_switched_off_posts_nothing_and_its_servers_and_sources_narrow_it() {
    // Off: nothing, whatever happens
    let mut w = World::new();
    w.join(ALPHA, 4, "Charlie", &id('c'));
    ask(&mut w, "kick", &id('c'), Some("1h"), "spam");
    ask(&mut w, "warn", &id('c'), None, "language");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty() && w.posts(fake::STAFF).is_empty(), "{:?}", w.fake.requests);

    // Another server's: a warning given on Alpha isn't Bravo's feed's (a kick reaches every server, so every feed has it)
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.moderation.servers", "[\"Bravo\"]")]);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    ask(&mut w, "warn", &id('c'), None, "language");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty(), "{:?}", w.posts(fake::LOGS));
    ask(&mut w, "kick", &id('c'), Some("1h"), "spam");
    w.advance(3);
    assert_eq!(w.posts(fake::LOGS).len(), 1, "every server's, so Bravo's too (C2): {:?}", w.posts(fake::LOGS));

    // One server written as text is that server, never part of another's name
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.moderation.servers", "\"Alph\"")]);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    ask(&mut w, "warn", &id('c'), None, "language");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty(), "\"Alph\" isn't Alpha: {:?}", w.posts(fake::LOGS));
    w.set("feed.moderation.servers", "\"Alpha\"");
    ask(&mut w, "warn", &id('c'), None, "language");
    w.advance(3);
    assert_eq!(w.posts(fake::LOGS).len(), 1, "{:?}", w.posts(fake::LOGS));

    // Sources: only what was typed in game (`!`), not what was done from Huragok's window
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.moderation.sources", "[\"!\"]")]);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    w.join(ALPHA, 5, "Mod", &id('d'));
    w.rank(&id('d'), "Mod", "moderator");
    ask(&mut w, "warn", &id('c'), None, "language");
    w.advance(3);
    assert!(w.posts(fake::LOGS).is_empty(), "the window's isn't wanted: {:?}", w.posts(fake::LOGS));
    w.chat(ALPHA, &id('d'), "!warn Charlie language");
    w.advance(3);
    let posts = w.posts(fake::LOGS);
    assert_eq!(posts.len(), 1, "typed in game: {posts:?}");
    assert!(posts[0].contains("**Charlie**"), "{posts:?}");
    w.nothing_refused();
}

#[test]
fn a_failed_action_says_so_on_its_card() {
    let mut w = World::with(&[("feed.moderation.enabled", "true")]);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    ask(&mut w, "kick", &id('c'), Some("1h"), "spam");
    // The console said no before the bot read the ledger
    w.db.conn().execute("UPDATE actions SET ok = 0, reply = 'no such player' WHERE kind = 'ban'", []).unwrap();
    w.advance(3);
    let text = Fake::text_of(&w.last(fake::LOGS));
    assert!(text.contains("Didn't work: Alice kicked **Charlie** `cccccccc`") && text.contains("(spam) (no such player)"), "{text}");
    w.nothing_refused();
}

#[test]
fn what_vergil_only_would_have_done_is_for_its_own_feed_alone() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("feed.vergil.enabled", "true")]);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    let player = vergil::Book::new(w.db.conn()).player_key(&id('c'), "Charlie", w.now()).unwrap();
    let conn = w.db.conn();
    conn.execute("INSERT INTO word_rules (id, name, words, position) VALUES (90, 'slurs', 'badword', 90)", []).unwrap();
    // What Vergil would have done while it's only watching: a ledger row of its own, and the strike
    conn.execute(
        "INSERT INTO actions (time, kind, player, server, on_server, by_name, source, reason, duration, dry_run) VALUES (?1, 'mute', ?2, 1, 1, 'Vergil', 'chat', 'slurs', 3600, 1)",
        db::rusqlite::params![WALL0, player],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO strikes (time, server, player, rule, step, source, evidence, by_name, dry_run, does, duration) VALUES (?1, 1, ?2, 90, 2, 'chat', 'a bad word', 'Vergil', 1, 'mute', 3600)",
        db::rusqlite::params![WALL0, player],
    )
    .unwrap();
    w.advance(40);
    let all: Vec<String> = [fake::LOGS, fake::STAFF, fake::ALERTS].iter().flat_map(|c| w.posts(c)).collect();
    assert_eq!(all.len(), 1, "the moderation feed has nothing of it; Vergil's has its line: {all:?}");
    assert!(all[0].contains("Vergil's only watching: **Charlie** `cccccccc` would get strike 2 for slurs: muted for 1 hour on every server"), "the words of every text are there, never its key: {all:?}");
    assert!(!all[0].contains("vergil."), "{all:?}");
    assert_eq!(w.count("SELECT COUNT(*) FROM tickets"), 0, "nothing to act on, so no ticket");

    // Its line switched off: nothing at all
    let mut w = World::with(&[("feed.vergil.enabled", "true")]);
    w.db.conn().execute("INSERT INTO discord_kinds (kind, post) VALUES ('vergil-would', 0)", []).unwrap();
    w.advance(3);
    let player = vergil::Book::new(w.db.conn()).player_key(&id('c'), "Charlie", w.now()).unwrap();
    w.db.conn().execute("INSERT INTO word_rules (id, name, words, position) VALUES (90, 'slurs', 'badword', 90)", []).unwrap();
    w.db.conn()
        .execute(
            "INSERT INTO strikes (time, server, player, rule, step, source, by_name, dry_run, does, duration) VALUES (?1, 1, ?2, 90, 1, 'chat', 'Vergil', 1, 'mute', 600)",
            db::rusqlite::params![WALL0, player],
        )
        .unwrap();
    w.advance(40);
    assert!(w.fake.messages.is_empty(), "{:?}", w.posts(fake::LOGS));
}

#[test]
fn a_feeds_own_compact_style_makes_its_post_one_line() {
    let mut w = World::with(&[("feed.games.enabled", "true"), ("feed.games.min_players", "0"), ("feed.games.style", "\"compact\""), ("channels.games", "\"4002\"")]);
    w.db.conn().execute("INSERT INTO discord_kinds (kind, post) VALUES ('games-started', 1)", []).unwrap();
    w.advance(3);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.advance(3);
    let posted = w.last(fake::PUBLIC);
    let content = posted.body["content"].as_str().unwrap_or("").to_owned();
    assert!(content.starts_with("Alpha · ") && content.contains("Guardian"), "{content}");
    assert!(posted.body.get("embeds").is_none(), "one line, no card: {}", posted.body);
    w.nothing_refused();
}

#[test]
fn every_default_colour_is_on_the_wheel_and_there_are_plenty() {
    let settings = Settings::default();
    assert!(settings.problems.is_empty(), "{:?}", settings.problems);
    let wheel = settings.table("colours");
    assert!(wheel.len() >= 30, "{}", wheel.len());
    let used: std::collections::BTreeSet<String> = settings.kinds().values().filter_map(|k| k.colour.clone()).collect();
    assert!(used.len() >= 25, "{used:?}");
    let off: Vec<&String> = used.iter().filter(|c| !wheel.contains_key(c.as_str())).collect();
    assert!(off.is_empty(), "every kind's colour is a name on the wheel: {off:?}");
}

#[test]
fn a_feeds_servers_are_every_server_or_a_list_and_anything_else_is_said() {
    let s = Settings::read(
        &rows(&[
            ("feeds.servers", "[\"A\"]"),
            ("feed.alerts.servers", "[\"B\", \"C\"]"),
            ("feed.votes.servers", "\"*\""),
            ("status.board.servers", "[\"D\"]"),
            ("feed.games.servers", "3"),
        ]),
        &[],
    );
    assert_eq!(s.feed("alerts").get("servers"), Some(&json!(["B", "C"])));
    assert_eq!(s.feed("votes").get("servers"), Some(&json!("*")));
    assert_eq!(s.feed("audit").get("servers"), Some(&json!(["A"])), "[feeds] under each feed");
    assert_eq!(s.get("status.board.servers"), &json!(["D"]));
    assert_eq!(s.feed("games").get("servers"), Some(&json!(["A"])), "a number isn't a server: [feeds]' is used");
    assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
    assert!(s.problems[0].contains("feed.games.servers") && s.problems[0].contains("its default is used"), "{:?}", s.problems);

    // One server written as text, as "*" is: that server, as a list (the board crashed on it in the Python version)
    let s = Settings::read(&rows(&[("status.board.servers", "\"Server 1\""), ("feeds.servers", "\"Server 1\""), ("feed.alerts.servers", "\"Ser\"")]), &[]);
    assert_eq!(s.get("status.board.servers"), &json!(["Server 1"]));
    assert_eq!(s.feed("votes").get("servers"), Some(&json!(["Server 1"])));
    assert_eq!(s.feed("alerts").get("servers"), Some(&json!(["Ser"])));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
}

#[test]
fn a_text_that_rewords_nothing_is_said_and_one_that_does_is_used() {
    let s = Settings::read(&rows(&[("text", "{\"no.such\": \"x\", \"moderation.case\": \"Incident\"}")]), &[]);
    assert!(s.problems.iter().any(|p| p.contains("text: no.such isn't a text of this version")), "{:?}", s.problems);
    assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
    assert_eq!(discord::texts::say(&s, "moderation.case", &[]), "Incident");
}

#[test]
fn seeding_numbers_written_wrong_cant_take_the_bot_down() {
    for wrong in ["[\"1\", \"3\"]", "[5, 1]", "[\"lots\"]", "[2]", "[-1, 3]", "[1.5, 3]"] {
        let s = Settings::read(&rows(&[("status.seeding.seed_at", wrong)]), &[]);
        assert_eq!(s.get("status.seeding.seed_at"), &json!([1, 3]), "{wrong}: the usual is used");
        assert!(s.problems.iter().any(|p| p.contains("seed_at") && p.contains("lowest first")), "{wrong}: {:?}", s.problems);
    }
    let s = Settings::read(&rows(&[("status.seeding.seed_at", "[2, 2]")]), &[]);
    assert_eq!(s.get("status.seeding.seed_at"), &json!([2, 2]));
    assert!(s.problems.is_empty(), "{:?}", s.problems);
}

/// D22: no server has a feed channel until the host picks one, and nothing the exporter brought over points a post at
/// the Python version's console channel: its `[channels]` name, its channel, or a server's own console channel.
#[test]
fn nothing_goes_to_the_python_versions_console_and_no_server_has_a_feed_until_one_is_picked() {
    let alpha_console = "\"#alpha-feed\"";
    let mut w = World::with(&[
        ("feed.moderation.enabled", "true"),
        ("channels.console", &format!("\"{}\"", fake::FEED)),
        ("console.channels", &format!("{{\"Alpha\": {alpha_console}}}")),
        ("status.board.channel", "\"console\""),
    ]);
    w.db.conn()
        .execute("INSERT INTO discord_kinds (kind, channel, post) VALUES ('moderation-kick', 'console', 1), ('moderation-warn', '#Alpha-Feed', 1), ('moderation-mute', ?1, 1)", [fake::FEED])
        .unwrap();
    w.advance(3);
    assert!(discord::serverfeed::feeds(w.db.conn()).is_empty(), "no server's feed until the host picks its channel");
    w.join(ALPHA, 4, "Charlie", &id('c'));
    ask(&mut w, "warn", &id('c'), None, "language");
    ask(&mut w, "kick", &id('c'), Some("1h"), "spam");
    ask(&mut w, "mute", &id('c'), Some("1h"), "spam");
    w.advance(3);
    assert!(w.posts(fake::FEED).is_empty(), "nothing in the old console channel: {:?}", w.posts(fake::FEED));
    let logs = w.posts(fake::LOGS).join("\n");
    assert!(logs.contains("Charlie"), "each went to its own default channel instead: {logs}");
    // Said, so the host knows why
    let settings = Settings::load(w.db.conn());
    for kind in ["moderation-kick", "moderation-warn", "moderation-mute"] {
        assert_eq!(settings.kind(kind).channel, "logs", "{kind}");
        assert!(settings.problems.iter().any(|p| p.starts_with(&format!("message {kind}: its channel was the Python version's console"))), "{:?}", settings.problems);
    }
    assert!(settings.problems.iter().any(|p| p.starts_with("the Discord setting status.board.channel named the Python version's console")), "{:?}", settings.problems);
    assert_ne!(settings.text("status.board.channel"), "console");
    w.nothing_refused();
}
