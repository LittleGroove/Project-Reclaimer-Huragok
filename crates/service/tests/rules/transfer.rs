//! Export and import (E8): every part a choice, a secret only when picked, one file that says what it is; import
//! additive, as the Python version's 0.7.0 was (`engine/tests/commandline/test_transfer.py`, its tests ported here
//! where they still apply: PORTED.md).

use std::path::{Path, PathBuf};

use db::Db;
use db::rusqlite::Connection;
use service::transfer::{self, Part, Secret};

const ALICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BOB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CAROL: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const DAVE: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const NOW: i64 = 1_796_000_000;

#[cfg(unix)]
#[test]
fn on_unix_an_export_is_only_its_owners_to_read_wherever_it_is_written() {
    // It may hold the bot's token: written to /tmp or a shared disk, no other user reads it (the audit of 4 December
    // 2026: it was 0644)
    use std::os::unix::fs::PermissionsExt;
    let root = folder("private");
    let source = old(&root);
    let to = root.join("huragok-export.db.zst");
    transfer::export(&source, &[Part::Settings], &[Secret::Token], &to, NOW).unwrap();
    assert_eq!(std::fs::metadata(&to).unwrap().permissions().mode() & 0o777, 0o600);
    let _ = std::fs::remove_dir_all(&root);
}
/// A fake token: never a real one.
const TOKEN: &str = "the-old-fake-token.part.three";

fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("huragok-transfer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn rows(conn: &Connection, sql: &str) -> Vec<String> {
    let mut statement = conn.prepare(sql).unwrap();
    statement.query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

/// The old Huragok: players, the ledger, ranks, word rules and strikes, Discord's setup and records, stats, settings,
/// and things that never go (events, servers' state, secrets unless picked, a claim code).
fn old(root: &Path) -> PathBuf {
    let path = root.join("old").join("huragok.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = Db::open(&path).unwrap();
    let c = db.conn();
    c.execute_batch(&format!(
        "INSERT INTO meta (key, value) VALUES ('install_id', 'old-install');
         INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'KEY-ALPHA', 'alpha', 'C:/old/Alpha', 'Alpha', 1);
         INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES
           (1, '{ALICE}', 100, 900, 'Alice', 10), (2, '{BOB}', 200, 800, 'Bob', 4), (3, '{CAROL}', 300, 700, 'Carol', 2);
         INSERT INTO player_names (player, name, folded, first_seen, last_seen) VALUES (1, 'Alice', 'alice', 100, 900);
         INSERT INTO player_ips (player, ip, first_seen, last_seen) VALUES (2, '203.0.113.9', 200, 800);
         INSERT INTO notes (id, player, text, by_name, time) VALUES (1, 2, 'watch his voice', 'Alice', 500);
         INSERT INTO chat (time, server, player, name, channel, text) VALUES (600, 1, 2, 'Bob', 'all', 'hello');
         INSERT INTO ranks (player, rank, by_name, time, note) VALUES (1, 'faculty', 'Host', 1, 'Alice: the host'), (2, 'moderator', 'Alice', 2, NULL), (3, 'member', 'Alice', 3, NULL);
         INSERT INTO command_ranks (command, rank) VALUES ('kick', 'admin');
         INSERT INTO actions (id, time, kind, player, server, by_name, source) VALUES
           (1, 610, 'mute', 2, 1, 'Alice', 'command'), (2, 620, 'kick', 2, 1, 'Alice', 'command'), (3, 630, 'ban', 2, 1, 'Alice', 'command');
         INSERT INTO standing (id, kind, player, action, since) VALUES (1, 'ban', 2, 3, 630);
         INSERT INTO word_rules (id, name, words, position) VALUES (1, 'threats', 'kys', 1);
         INSERT INTO word_rule_steps (rule, step, does, duration) VALUES (1, 1, 'mute', 86400), (1, 2, 'ban', NULL);
         INSERT INTO strikes (id, time, server, player, rule, step, source, by_name, action) VALUES (1, 610, 1, 2, 1, 1, 'chat', 'Vergil', 1);
         INSERT INTO banned_names (id, name, folded, by_name, time) VALUES (1, 'BadName', 'badname', 'Alice', 400);
         INSERT INTO settings (scope, key, value, changed) VALUES
           ('', 'commands.prefix', '\"?\"', 1), ('', 'servers_folder', '\"C:/old/servers\"', 1),
           ('server:1', 'priority', '\"high\"', 1), ('discord', 'mode', '\"bot\"', 1), ('discord', 'channels.staff', '\"4001\"', 1);
         INSERT INTO tickets (id, opened, touched, kind, state, player, server, problem) VALUES (7, 640, 650, 'appeal', 'open', 2, 1, 'ban');
         INSERT INTO ticket_lines (ticket, time, text) VALUES (7, 641, 'Opened');
         INSERT INTO appeals (id, time, member, player, ticket) VALUES (1, 640, '3003', 2, 7);
         INSERT INTO links (player, member, time) VALUES (1, '3000', 1);
         INSERT INTO discord_posts (key, message, time) VALUES ('board', '999', 1);
         INSERT INTO games (id, game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, winner, players, received)
           VALUES (1, 'game-old-1', 1, 'guardian', 'Guardian', 'Slayer', 'slayer', 0, 0, 700, 760, 'Alice', 2, 761);
         INSERT INTO game_players (id, game, player, name, place, score, kills, deaths, assists, betrayals, suicides, headshots, best_streak, seconds, quit, result, ended)
           VALUES (1, 1, 1, 'Alice', 1, 25, 25, 3, 0, 0, 0, 5, 7, 600, 0, 'win', 760), (2, 1, 2, 'Bob', 2, 10, 10, 25, 0, 0, 0, 1, 2, 600, 0, 'loss', 760);
         INSERT INTO stat_names (id, kind, name) VALUES (1, 'medal', 'killtacular');
         INSERT INTO game_medals (part, medal, count) VALUES (1, 1, 1);
         INSERT INTO versus (player, other, month, kills, deaths) VALUES (1, 2, 202611, 5, 2);
         INSERT INTO game_kills (game, kills, kept_until) VALUES (1, x'00', 9999999999);
         INSERT INTO seasons (id, name, started) VALUES (1, 'Winter', 500);
         INSERT INTO secrets (name, value, set_at) VALUES ('discord_token', CAST('{TOKEN}' AS BLOB), 1), ('discord_webhook:alerts', CAST('https://example.invalid/api/webhooks/1/x' AS BLOB), 1),
           ('standin_key', CAST('fake-standin-key' AS BLOB), 1), ('discord_claim', CAST('fake-claim' AS BLOB), 1);
         INSERT INTO events (time, part, level, kind, text) VALUES (1, 'HRGK', 'info', 'log', 'something happened');
         INSERT INTO server_state (server, wanted) VALUES (1, 1);
         INSERT INTO voice_toggles (server, key, value, had_own, until, time) VALUES (1, 'voice', 'false', 0, 9999999999, 1);"
    ))
    .unwrap();
    vergil::Book::new(c).add_message(None, 3600, "Join our Discord", "Host", 1).unwrap().unwrap();
    path
}

/// A fresh Huragok's database.
fn fresh(root: &Path, name: &str) -> Db {
    let path = root.join(name).join("huragok.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    Db::open(&path).unwrap()
}

fn export(root: &Path, source: &Path, parts: &[Part], secrets: &[Secret], name: &str) -> PathBuf {
    let to = root.join(name);
    transfer::export(source, parts, secrets, &to, NOW).unwrap();
    to
}

/// The export's own database, unpacked for a look inside.
fn inside(file: &Path, root: &Path) -> Db {
    let work = root.join(format!("inside-{}.db", file.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_file(&work);
    transfer::unpack(file, &work).unwrap();
    Db::open(&work).unwrap()
}

#[test]
fn everything_comes_over_into_a_fresh_install_numbers_and_all() {
    let root = folder("fresh");
    let source = old(&root);
    let file = export(&root, &source, &Part::ALL, &[], "all.db.zst");
    let file_name = file.file_name().unwrap().to_string_lossy().into_owned();
    assert!(file_name.ends_with(transfer::ENDING));
    // What's in it: the parts, never a secret unpicked, never what the servers are doing now
    {
        let inside = inside(&file, &root);
        let c = inside.conn();
        assert_eq!(count(c, "SELECT COUNT(*) FROM secrets"), 0, "no secret unless picked");
        for table in ["events", "server_state", "voice_toggles"] {
            assert_eq!(count(c, &format!("SELECT COUNT(*) FROM {table}")), 0, "{table} never goes");
        }
        assert_eq!(count(c, "SELECT COUNT(*) FROM settings WHERE key = 'servers_folder'"), 0, "this machine's own place stays");
        assert_eq!(rows(c, "SELECT value FROM meta WHERE key = 'export_parts'"), [r#"["players","moderation","ranks","discord","stats","settings"]"#]);
        assert_eq!(rows(c, "SELECT value FROM meta WHERE key = 'export_from'"), ["old-install"]);
    }
    let new = fresh(&root, "new");
    let c = new.conn();
    let work = root.join("new");
    // It gives faculty: without the extra confirm (D24), nothing is changed
    let refused = transfer::import(c, &file, &work, false, false, NOW).unwrap();
    assert!(!refused.applied);
    assert_eq!(refused.gives, [format!("Alice {} faculty (was no rank)", &ALICE[..8])]);
    assert_eq!(count(c, "SELECT COUNT(*) FROM players"), 0, "nothing changed");
    let imported = transfer::import(c, &file, &work, false, true, NOW).unwrap();
    assert!(imported.applied, "{:?}", imported.lines());
    // Numbers as they were: cases, tickets and what names them; the counter past them
    assert_eq!(rows(c, "SELECT id || ' ' || kind FROM actions ORDER BY id"), ["1 mute", "2 kick", "3 ban"]);
    assert_eq!(rows(c, "SELECT CAST(action AS TEXT) FROM standing"), ["3"]);
    assert_eq!(rows(c, "SELECT CAST(id AS TEXT) FROM tickets"), ["7"]);
    assert_eq!(rows(c, "SELECT CAST(ticket AS TEXT) FROM appeals"), ["7"]);
    assert_eq!(rows(c, "SELECT CAST(seq AS TEXT) FROM sqlite_sequence WHERE name = 'tickets'"), ["7"]);
    assert_eq!(rows(c, "SELECT message FROM discord_posts"), ["999"], "the old board is edited, not posted again");
    // Ranks, word rules and their steps, strikes on them, settings (a server's own following it)
    assert_eq!(rows(c, "SELECT p.name || ' ' || r.rank FROM ranks r JOIN players p ON p.id = r.player ORDER BY p.name"), ["Alice faculty", "Bob moderator", "Carol member"]);
    assert_eq!(count(c, "SELECT COUNT(*) FROM word_rule_steps WHERE rule = 1"), 2);
    assert_eq!(count(c, "SELECT COUNT(*) FROM strikes WHERE rule = 1 AND action = 1"), 1);
    assert_eq!(rows(c, "SELECT value FROM settings WHERE scope = '' AND key = 'commands.prefix'"), ["\"?\""]);
    let server: i64 = c.query_row("SELECT id FROM servers WHERE stats_key = 'KEY-ALPHA'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows(c, &format!("SELECT value FROM settings WHERE scope = 'server:{server}'")), ["\"high\""]);
    assert_eq!(count(c, "SELECT COUNT(*) FROM servers WHERE gone IS NOT NULL"), 1, "not here yet: picked up by its key once its folder is");
    // Stats whole, and the rest
    assert_eq!(count(c, "SELECT SUM(kills) FROM game_players"), 35);
    assert_eq!(count(c, "SELECT COUNT(*) FROM game_medals"), 1);
    assert_eq!(count(c, "SELECT COUNT(*) FROM game_kills"), 1);
    assert_eq!(rows(c, "SELECT name FROM seasons"), ["Winter"]);
    assert_eq!(count(c, "SELECT COUNT(*) FROM links"), 1);
    assert_eq!(count(c, "SELECT COUNT(*) FROM secrets"), 0);
    assert_eq!(count(c, "SELECT COUNT(*) FROM events"), 0);
    // Recorded, so it's never taken twice
    assert_eq!(transfer::imports(c).len(), 1);
    assert!(imported.lines().iter().any(|l| l == "cases on the ledger: 3 added"), "{:?}", imported.lines());
    assert!(std::fs::read_dir(&work).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("import-")), "its unpacked copy is gone");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_install_with_its_own_players_keeps_them_and_gains_the_old_ones() {
    let root = folder("own");
    let source = old(&root);
    let file = export(&root, &source, &[Part::Players, Part::Moderation, Part::Stats], &[], "some.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    // This Huragok's own: Alice played here too, Dave only here; two cases, a strike naming the second
    c.execute_batch(&format!(
        "INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'KEY-MAC', 'mac', '/srv/Mac', 'Mac', 1);
         INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES (1, '{DAVE}', 950, 990, 'Dave', 1), (2, '{ALICE}', 50, 1000, 'Alice (Mac)', 3);
         INSERT INTO actions (id, time, kind, player, server, by_name, source) VALUES (1, 960, 'warn', 1, 1, 'Vergil', 'vergil'), (2, 970, 'warn', 1, 1, 'Vergil', 'vergil');
         INSERT INTO word_rules (id, name, words, position) VALUES (1, 'spam', 'buy now', 1);
         INSERT INTO strikes (id, time, server, player, rule, step, source, by_name, action) VALUES (1, 970, 1, 1, 1, 1, 'chat', 'Vergil', 2);
         INSERT INTO games (id, game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, winner, players, received)
           VALUES (1, 'game-mac-1', 1, 'pit', 'The Pit', 'Slayer', 'slayer', 0, 0, 980, 990, 'Dave', 2, 991);
         INSERT INTO game_players (id, game, player, name, place, score, kills, deaths, assists, betrayals, suicides, headshots, best_streak, seconds, quit, result, ended)
           VALUES (1, 1, 1, 'Dave', 1, 4, 4, 1, 0, 0, 0, 0, 0, 600, 0, 'win', 990), (2, 1, 2, 'Alice', 2, 6, 6, 1, 0, 0, 0, 0, 0, 600, 0, 'loss', 990);
         INSERT INTO versus (player, other, month, kills, deaths) VALUES (2, 1, 202611, 2, 1);"
    ))
    .unwrap();
    let imported = transfer::import(c, &file, &root.join("new"), false, false, NOW).unwrap();
    assert!(imported.applied, "no faculty given without the ranks part: {:?}", imported.lines());
    // Players: in both, put together (earliest first, latest last, visits added); Dave stays
    assert_eq!(rows(c, &format!("SELECT first_seen || ' ' || last_seen || ' ' || name || ' ' || visits FROM players WHERE player_id = '{ALICE}'")), ["50 1000 Alice (Mac) 13"]);
    assert_eq!(count(c, &format!("SELECT COUNT(*) FROM players WHERE player_id = '{DAVE}'")), 1);
    // Cases: the old ones keep their numbers; this Huragok's two move up, and the strike naming one follows it
    assert_eq!(
        rows(c, "SELECT a.id || ' ' || a.kind || ' ' || p.name FROM actions a JOIN players p ON p.id = a.player ORDER BY a.id"),
        ["1 mute Bob", "2 kick Bob", "3 ban Bob", "4 warn Dave", "5 warn Dave"]
    );
    assert_eq!(rows(c, "SELECT a.kind || ' ' || a.time FROM strikes s JOIN actions a ON a.id = s.action JOIN word_rules w ON w.id = s.rule WHERE w.name = 'spam'"), ["warn 970"]);
    assert_eq!(rows(c, "SELECT a.kind FROM strikes s JOIN actions a ON a.id = s.action JOIN word_rules w ON w.id = s.rule WHERE w.name = 'threats'"), ["mute"]);
    assert!(imported.lines().iter().any(|l| l.contains("2 of this Huragok's own moved up a number")), "{:?}", imported.lines());
    // Stats: every player's kills from both, each game whole; head-to-heads: Alice v Bob from the old, Alice v Dave here
    let totals = rows(c, "SELECT p.name || ' ' || SUM(g.kills) FROM game_players g JOIN players p ON p.id = g.player GROUP BY p.player_id ORDER BY p.name");
    assert_eq!(totals, ["Alice (Mac) 31", "Bob 10", "Dave 4"]);
    assert_eq!(rows(c, "SELECT game_id FROM games ORDER BY game_id"), ["game-mac-1", "game-old-1"]);
    assert_eq!(rows(c, "SELECT g.game_id FROM game_kills k JOIN games g ON g.id = k.game"), ["game-old-1"]);
    let versus = rows(c, "SELECT a.name || ' v ' || b.name || ' ' || v.kills || '-' || v.deaths FROM versus v JOIN players a ON a.id = v.player JOIN players b ON b.id = v.other ORDER BY 1");
    assert_eq!(versus, ["Alice (Mac) v Bob 5-2", "Alice (Mac) v Dave 2-1"]);
    let broken = count(c, "SELECT COUNT(*) FROM pragma_foreign_key_check");
    assert_eq!(broken, 0, "everything names something that's there");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_look_writes_nothing() {
    let root = folder("look");
    let source = old(&root);
    let file = export(&root, &source, &Part::ALL, &[], "all.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    let looked = transfer::import(c, &file, &root.join("new"), true, false, NOW).unwrap();
    assert!(!looked.applied);
    assert!(looked.lines().iter().any(|l| l == "cases on the ledger: 3 added"), "{:?}", looked.lines());
    assert_eq!(looked.gives.len(), 1, "what it would give is said");
    for table in ["players", "actions", "ranks", "tickets", "settings", "games"] {
        assert_eq!(count(c, &format!("SELECT COUNT(*) FROM {table}")), 0, "{table}: taken back");
    }
    assert!(transfer::imports(c).is_empty(), "not even recorded");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_same_export_or_a_second_ones_stats_from_one_install_are_refused() {
    let root = folder("twice");
    let source = old(&root);
    let first = export(&root, &source, &[Part::Players, Part::Stats], &[], "first.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    let work = root.join("new");
    assert!(transfer::import(c, &first, &work, false, false, NOW).unwrap().applied);
    let again = transfer::import(c, &first, &work, false, false, NOW).unwrap_err();
    assert!(again.contains("imported here already"), "{again}");
    let later = export(&root, &source, &[Part::Stats], &[], "later.db.zst");
    let twice = transfer::import(c, &later, &work, false, false, NOW).unwrap_err();
    assert!(twice.contains("head-to-heads twice"), "{twice}");
    assert_eq!(count(c, "SELECT SUM(kills) FROM versus"), 5, "counted once");
    let settings_only = export(&root, &source, &[Part::Settings, Part::Discord], &[], "settings.db.zst");
    assert!(transfer::import(c, &settings_only, &work, false, false, NOW).unwrap().applied, "without the stats: fine again");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_newer_export_a_damaged_one_and_a_file_that_isnt_one_are_refused() {
    let root = folder("refused");
    let source = old(&root);
    let file = export(&root, &source, &[Part::Ranks], &[], "ranks.db.zst");
    let new = fresh(&root, "new");
    let work = root.join("new");
    // Newer: its format above this one's
    let unpacked = root.join("unpacked.db");
    transfer::unpack(&file, &unpacked).unwrap();
    Connection::open(&unpacked).unwrap().execute("UPDATE meta SET value = '99' WHERE key = 'export_format'", []).unwrap();
    let newer = root.join("newer.db.zst");
    std::fs::write(&newer, zstd::encode_all(std::fs::read(&unpacked).unwrap().as_slice(), 3).unwrap()).unwrap();
    let why = transfer::import(new.conn(), &newer, &work, true, false, NOW).unwrap_err();
    assert!(why.contains("from a newer Huragok than this one"), "{why}");
    // A newer schema too
    Connection::open(&unpacked).unwrap().execute("UPDATE meta SET value = '999' WHERE key = 'schema_version'", []).unwrap();
    std::fs::write(&newer, zstd::encode_all(std::fs::read(&unpacked).unwrap().as_slice(), 3).unwrap()).unwrap();
    let why = transfer::import(new.conn(), &newer, &work, true, false, NOW).unwrap_err();
    assert!(why.contains("from a newer Huragok than this one (schema 999"), "{why}");
    // Damaged: cut short
    let bytes = std::fs::read(&file).unwrap();
    let damaged = root.join("damaged.db.zst");
    std::fs::write(&damaged, &bytes[..bytes.len() / 2]).unwrap();
    let why = transfer::import(new.conn(), &damaged, &work, true, false, NOW).unwrap_err();
    assert!(why.contains("damaged"), "{why}");
    // Not one at all
    let notes = root.join("notes.txt");
    std::fs::write(&notes, "hello").unwrap();
    let why = transfer::import(new.conn(), &notes, &work, true, false, NOW).unwrap_err();
    assert!(why.contains("isn't a Huragok export"), "{why}");
    assert_eq!(count(new.conn(), "SELECT COUNT(*) FROM ranks"), 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_secret_goes_only_when_picked_each_with_its_warning_and_this_installs_own_is_kept() {
    let root = folder("secrets");
    let source = old(&root);
    let file = export(&root, &source, &[Part::Discord], &[], "discord.db.zst");
    assert_eq!(count(inside(&file, &root).conn(), "SELECT COUNT(*) FROM secrets"), 0);
    let to = root.join("with-token.db.zst");
    let exported = transfer::export(&source, &[Part::Discord], &[Secret::Token], &to, NOW).unwrap();
    assert_eq!(exported.warnings.len(), 1);
    assert!(exported.warnings[0].contains("whoever has the bot's token runs your bot: keep the file private"), "{:?}", exported.warnings);
    {
        let inside = inside(&to, &root);
        assert_eq!(rows(inside.conn(), "SELECT name FROM secrets"), ["discord_token"], "the token alone: not the webhooks, the stand-in key or the claim code");
    }
    let all = root.join("every-secret.db.zst");
    let exported = transfer::export(&source, &[], &Secret::ALL, &all, NOW).unwrap();
    assert_eq!(exported.warnings.len(), 3);
    assert_eq!(rows(inside(&all, &root).conn(), "SELECT name FROM secrets ORDER BY name"), ["discord_token", "discord_webhook:alerts", "standin_key"], "never the claim code");
    // Into a Huragok with a token of its own: its own stays, and that's said
    let new = fresh(&root, "new");
    let c = new.conn();
    c.execute("INSERT INTO secrets (name, value, set_at) VALUES ('discord_token', CAST('the-new-fake-token' AS BLOB), 1)", []).unwrap();
    let imported = transfer::import(c, &to, &root.join("new"), false, false, NOW).unwrap();
    assert!(imported.applied);
    assert_eq!(rows(c, "SELECT CAST(value AS TEXT) FROM secrets WHERE name = 'discord_token'"), ["the-new-fake-token"]);
    assert!(imported.notes.iter().any(|n| n.contains("This Huragok's own Discord bot's token stays")), "{:?}", imported.notes);
    assert!(!imported.lines().join("\n").contains("fake-token"), "a secret's value is never said");
    // Discord's setup: a setting this Huragok has stays its own, the rest come
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn discords_part_comes_only_into_a_fresh_huragok_unless_the_host_says_yes_twice_and_the_rest_comes_without_it() {
    // D26: into a Huragok with Discord tickets of its own, two bots' tickets and cards would be mixed
    let root = folder("discord-fresh");
    let source = old(&root);
    let file = export(&root, &source, &[Part::Players, Part::Discord], &[], "discord.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    c.execute_batch("INSERT INTO tickets (id, opened, touched, kind, state, problem) VALUES (3, 10, 10, 'report', 'open', 'spam');").unwrap();
    let work = root.join("new");
    // Looked at: it would be refused, and why is said
    let looked = transfer::import(c, &file, &work, true, false, NOW).unwrap();
    assert!(looked.discord_refused.as_deref().is_some_and(|why| why.contains("comes only into a fresh Huragok, and this one has a Discord ticket of its own")), "{:?}", looked.discord_refused);
    assert!(looked.lines().iter().any(|l| l.starts_with("It would be refused: Discord's part")), "{:?}", looked.lines());
    // Imported as it is: refused, nothing changed, even with the extra confirm for ranks
    let refused = transfer::import(c, &file, &work, false, true, NOW).unwrap();
    assert!(!refused.applied && refused.notes[0].starts_with("Nothing was imported: Discord's part"), "{:?}", refused.notes);
    assert_eq!(count(c, "SELECT COUNT(*) FROM players"), 0, "nothing changed");
    assert!(transfer::imports(c).is_empty());
    // The rest without it: the players come, no ticket does
    let consent = transfer::Consent { parts: vec![Part::Players], ..transfer::Consent::default() };
    let rest = transfer::import_with(c, &file, &work, false, &consent, NOW).unwrap();
    assert!(rest.applied && rest.discord_refused.is_none(), "{:?}", rest.lines());
    assert_eq!(count(c, "SELECT COUNT(*) FROM players"), 3);
    assert_eq!(rows(c, "SELECT CAST(id AS TEXT) FROM tickets"), ["3"], "its own ticket alone");
    assert_eq!(rows(c, "SELECT value FROM meta WHERE key = 'imports'").len(), 1);
    assert!(transfer::imports(c)[0]["parts"] == serde_json::json!(["players"]), "what came is recorded: {:?}", transfer::imports(c));
    // A part the export doesn't hold is said
    let missing = transfer::Consent { parts: vec![Part::Stats], ..transfer::Consent::default() };
    let why = transfer::import_with(c, &file, &work, true, &missing, NOW).unwrap_err();
    assert!(why.contains("doesn't hold stats: it has players, discord"), "{why}");
    // Into another Huragok with tickets, said yes to twice: it comes
    let other = fresh(&root, "other");
    let o = other.conn();
    o.execute_batch("INSERT INTO tickets (id, opened, touched, kind, state, problem) VALUES (3, 10, 10, 'report', 'open', 'spam');").unwrap();
    let anyway = transfer::Consent { discord_anyway: true, ..transfer::Consent::default() };
    let brought = transfer::import_with(o, &file, &root.join("other"), false, &anyway, NOW).unwrap();
    assert!(brought.applied, "{:?}", brought.lines());
    assert_eq!(rows(o, "SELECT CAST(id AS TEXT) FROM tickets ORDER BY id"), ["3", "7"], "side by side, each with its own number");
    // And into a fresh one it simply comes
    let clean = fresh(&root, "clean");
    assert!(transfer::import(clean.conn(), &file, &root.join("clean"), false, false, NOW).unwrap().applied);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_rank_held_in_both_keeps_the_higher_and_a_setting_or_word_rule_of_its_own_stays() {
    let root = folder("both");
    let source = old(&root);
    let file = export(&root, &source, &[Part::Ranks, Part::Moderation, Part::Settings], &[], "some.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    c.execute_batch(&format!(
        "INSERT INTO players (id, player_id, first_seen, last_seen, name) VALUES (1, '{BOB}', 1, 1, 'Bob'), (2, '{CAROL}', 1, 1, 'Carol');
         INSERT INTO ranks (player, rank, by_name, time, note) VALUES (1, 'member', 'Host', 1, 'Bob: faculty, {claimed} (was member)'), (2, 'admin', 'Host', 1, 'Carol: an old regular');
         INSERT INTO word_rules (id, name, words, position) VALUES (1, 'threats', 'kill yourself', 1);
         INSERT INTO word_rule_steps (rule, step, does, duration) VALUES (1, 1, 'mute', 3600);
         INSERT INTO settings (scope, key, value, changed) VALUES ('', 'commands.prefix', '\"!\"', 1);",
        claimed = vergil::rank::CLAIMED.replace('\'', "''")
    ))
    .unwrap();
    let imported = transfer::import(c, &file, &root.join("new"), false, true, NOW).unwrap();
    assert!(imported.applied);
    assert_eq!(rows(c, "SELECT p.name || ' ' || r.rank FROM ranks r JOIN players p ON p.id = r.player ORDER BY p.name"), ["Alice faculty", "Bob moderator", "Carol admin"]);
    // A rank raised by the merge is a change: a Discord claim's note on it ends, so an unlink gives back nothing it
    // noted (decided 4 December 2026); a note of who they are stays
    assert_eq!(count(c, "SELECT COUNT(*) FROM ranks WHERE player = 1 AND note IS NOT NULL"), 0, "Bob's claim note ended with the raise");
    assert_eq!(rows(c, "SELECT note FROM ranks WHERE player = 2"), ["Carol: an old regular"]);
    assert_eq!(rows(c, "SELECT words FROM word_rules WHERE name = 'threats'"), ["kill yourself"], "this Huragok's own rule stays");
    assert_eq!(count(c, "SELECT COUNT(*) FROM word_rule_steps"), 1, "with its own steps");
    assert_eq!(rows(c, "SELECT w.name FROM strikes s JOIN word_rules w ON w.id = s.rule"), ["threats"], "the export's strike counts on it");
    assert_eq!(rows(c, "SELECT value FROM settings WHERE key = 'commands.prefix'"), ["\"!\""]);
    assert!(imported.notes.iter().any(|n| n.contains("commands.prefix")), "{:?}", imported.notes);
    assert_eq!(count(c, "SELECT COUNT(*) FROM settings WHERE key = 'servers_folder'"), 0, "the old machine's place never comes");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_export_needs_a_part_and_never_writes_over_a_file() {
    let root = folder("export");
    let source = old(&root);
    let to = root.join("x.db.zst");
    assert!(transfer::export(&source, &[], &[], &to, NOW).unwrap_err().contains("nothing was picked"));
    std::fs::write(&to, "mine").unwrap();
    assert!(transfer::export(&source, &[Part::Ranks], &[], &to, NOW).unwrap_err().contains("is there already"));
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine");
    // Where it goes: a .db.zst is that file; anything else a folder (made), the export's own name in it
    let named = transfer::file_name(NOW);
    assert_eq!(transfer::destination("", &root, NOW), root.join(&named));
    assert_eq!(transfer::destination("D:/moving.db.zst", &root, NOW), PathBuf::from("D:/moving.db.zst"));
    let backups = root.join("backups");
    assert_eq!(transfer::destination(&backups.display().to_string(), &root, NOW), backups.join(&named));
    transfer::export(&source, &[Part::Ranks], &[], &backups.join(&named), NOW).unwrap();
    assert!(backups.join(&named).is_file(), "its folder made");
    let missing = transfer::export(&root.join("nowhere.db"), &[Part::Ranks], &[], &root.join("y.db.zst"), NOW).unwrap_err();
    assert!(missing.contains("there's no database"), "{missing}");
    // Only the parts picked, and the players and servers they name as who they are
    let ranks = export(&root, &source, &[Part::Ranks], &[], "ranks.db.zst");
    let inside = inside(&ranks, &root);
    let c = inside.conn();
    assert_eq!(count(c, "SELECT COUNT(*) FROM ranks"), 3);
    assert_eq!(count(c, "SELECT COUNT(*) FROM players WHERE visits = 0"), 3, "who they are, nothing more of theirs");
    for table in ["actions", "player_ips", "player_names", "chat", "games", "tickets", "settings", "servers"] {
        assert_eq!(count(c, &format!("SELECT COUNT(*) FROM {table}")), 0, "{table}: not picked");
    }
    let names: Vec<String> = Part::ALL.iter().map(|p| p.word().to_owned()).collect();
    assert_eq!(names, ["players", "moderation", "ranks", "discord", "stats", "settings"]);
    let _ = std::fs::remove_dir_all(&root);
}

/// A slot's file as kept: its name and bytes.
fn art_of(conn: &Connection, slot: &str) -> (String, Vec<u8>) {
    conn.query_row("SELECT name, bytes FROM art WHERE slot = ?1", [slot], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

#[test]
fn the_pictures_and_sounds_the_host_loaded_go_with_the_settings_and_come_back() {
    // Decided 2026-12-03: the art store (L1) in the settings part
    let root = folder("art");
    let source = old(&root);
    let png = [&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], b"the host's own face"].concat();
    let other = [&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], b"another face"].concat();
    let wav = [b"RIFF".as_slice(), &[0x24, 0, 0, 0], b"WAVEfmt the host's own alert"].concat();
    {
        let db = Db::open(&source).unwrap();
        service::art::put(db.conn(), "face.happy", "happy.png", &png, "own", NOW).unwrap();
        service::art::put(db.conn(), "sound.alert", "alert.wav", &wav, "own", NOW).unwrap();
        service::art::put(db.conn(), "mark", "mark.png", &other, "pack:halo@1.0", NOW).unwrap();
    }
    // Not in an export without the settings part
    let without = export(&root, &source, &[Part::Ranks], &[], "ranks.db.zst");
    assert_eq!(count(inside(&without, &root).conn(), "SELECT COUNT(*) FROM art"), 0);
    let file = export(&root, &source, &[Part::Settings], &[], "settings.db.zst");
    assert_eq!(count(inside(&file, &root).conn(), "SELECT COUNT(*) FROM art"), 3, "every slot filled, a pack's too");
    assert!(Part::Settings.said().contains("pictures and sounds"), "{}", Part::Settings.said());

    // Into a fresh Huragok: each comes back, byte for byte
    let new = fresh(&root, "new");
    let work = root.join("new");
    let imported = transfer::import(new.conn(), &file, &work, false, false, NOW).unwrap();
    assert!(imported.applied);
    assert!(imported.counts.iter().any(|c| c.table == "pictures and sounds" && c.added == 3), "{:?}", imported.counts);
    assert_eq!(art_of(new.conn(), "face.happy"), ("happy.png".to_string(), png.clone()));
    assert_eq!(art_of(new.conn(), "sound.alert").1, wav);

    // Into one with art of its own: its own stays, said; the same file is here already; an unknown slot is left out
    let mine = fresh(&root, "mine");
    service::art::put(mine.conn(), "face.happy", "mine.png", &other, "own", NOW).unwrap();
    service::art::put(mine.conn(), "sound.alert", "alert.wav", &wav, "own", NOW).unwrap();
    let unpacked = root.join("odd.db");
    transfer::unpack(&file, &unpacked).unwrap();
    Connection::open(&unpacked)
        .unwrap()
        .execute("INSERT INTO art (slot, kind, name, media, bytes, sha256, source, added) VALUES ('no.such.slot', 'image', 'x.png', 'image/png', x'00', 'ab', 'own', 1)", [])
        .unwrap();
    let mp3 = [b"ID3".as_slice(), b"an older Huragok's own alert"].concat();
    Connection::open(&unpacked).unwrap().execute("UPDATE art SET bytes = ?1, media = 'audio/mpeg' WHERE slot = 'sound.alert'", [&mp3]).unwrap();
    let odd = root.join("odd.db.zst");
    std::fs::write(&odd, zstd::encode_all(std::fs::read(&unpacked).unwrap().as_slice(), 3).unwrap()).unwrap();
    let imported = transfer::import(mine.conn(), &odd, &root.join("mine"), false, false, NOW).unwrap();
    let art = imported.counts.iter().find(|c| c.table == "pictures and sounds").expect("counted");
    assert_eq!((art.added, art.here, art.kept, art.left_out), (1, 0, 1, 2), "{art:?}");
    assert!(imported.notes.iter().any(|n| n.contains("Pictures and sounds this Huragok has loaded stay its own") && n.contains("face.happy")), "{:?}", imported.notes);
    assert_eq!(art_of(mine.conn(), "face.happy").0, "mine.png", "its own kept");
    assert_eq!(art_of(mine.conn(), "mark").0, "mark.png", "a slot it hadn't filled comes");
    assert_eq!(count(mine.conn(), "SELECT COUNT(*) FROM art WHERE slot = 'no.such.slot'"), 0, "a slot it doesn't know stays out");
    assert_eq!(art_of(mine.conn(), "sound.alert").1, wav, "an MP3 the store wouldn't take now stays out (the window plays WAV)");
    assert!(service::art::takes("sound.alert", &wav) && !service::art::takes("sound.alert", &mp3) && !service::art::takes("mark", &wav));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn event_rules_go_with_the_settings_and_the_servers_they_name_follow_them() {
    let root = folder("event-rules");
    let source = old(&root);
    {
        let db = Db::open(&source).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (2, 'KEY-BRAVO', 'bravo', 'C:/old/Bravo', 'Bravo', 1);
                 INSERT INTO event_rules (id, name, every_server, trigger, conditions, steps, cooldown, per_hour, position, made, made_by) VALUES
                   (4, 'Busy on Bravo', 0, '{\"kind\":\"players_up_to\",\"players\":8}', '[{\"kind\":\"players\",\"server\":2,\"at_least\":0,\"at_most\":128}]',
                    '[{\"kind\":\"say\",\"to\":2,\"text\":\"Busy!\"},{\"kind\":\"say\",\"to\":\"every\",\"text\":\"Come over\"}]', 30, 60, 1, 1, 'Host');
                 INSERT INTO event_rule_servers (rule, server) VALUES (4, 1);
                 INSERT INTO event_rule_runs (time, rule, name, server, how, result) VALUES (5, 4, 'Busy on Bravo', 1, 'ran', 'said');",
            )
            .unwrap();
    }
    let file = export(&root, &source, &[Part::Settings], &[], "settings.db.zst");
    {
        let inside = inside(&file, &root);
        let c = inside.conn();
        assert_eq!(rows(c, "SELECT name FROM servers ORDER BY id"), ["Alpha", "Bravo"], "the server its scope names and the one its blocks name");
        assert_eq!(count(c, "SELECT COUNT(*) FROM event_rule_runs"), 0, "what it did stays here");
    }
    // A Huragok with servers of its own: Bravo is its first
    let new = fresh(&root, "new");
    let c = new.conn();
    c.execute_batch("INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'KEY-BRAVO', 'bravo', 'D:/new/Bravo', 'Bravo', 1);").unwrap();
    let imported = transfer::import(c, &file, &root.join("new"), false, true, NOW).unwrap();
    assert!(imported.applied, "{:?}", imported.lines());
    let alpha: i64 = c.query_row("SELECT id FROM servers WHERE stats_key = 'KEY-ALPHA'", [], |r| r.get(0)).unwrap();
    assert_ne!(alpha, 1);
    assert_eq!(rows(c, "SELECT CAST(server AS TEXT) FROM event_rule_servers"), [alpha.to_string()], "its scope follows Alpha");
    let (conditions, steps): (String, String) = c.query_row("SELECT conditions, steps FROM event_rules WHERE name = 'Busy on Bravo'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(conditions.contains("\"server\":1"), "Bravo is 1 here: {conditions}");
    assert!(steps.contains("\"to\":1") && steps.contains("\"to\":\"every\""), "{steps}");
    let (rules, left) = vergil::Book::new(c).event_rules().unwrap();
    assert!(left.is_empty() && rules.len() == 2, "this one and the old Huragok's interval message (a timer rule): {left:?}");
    // The same export again: the rule is here already
    let again = export(&root, &source, &[Part::Settings], &[], "again.db.zst");
    let _ = transfer::import(c, &again, &root.join("new"), false, true, NOW + 10);
    assert_eq!(count(c, "SELECT COUNT(*) FROM event_rules"), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_import_moves_this_huragoks_own_event_rules_with_their_runs_and_keeps_to_128() {
    // The takeover's merge (D49): the export's rules are 1 and 2, this Huragok made its own 1 (with runs) and removed
    // its own 2 (whose runs are kept 30 days)
    let root = folder("event-rule-runs");
    let source = old(&root);
    {
        let db = Db::open(&source).unwrap();
        let welcome = vergil::event_rules::EventRule::new("Welcome", vergil::event_rules::Trigger::Join, vec![vergil::event_rules::Step::TellPlayer { text: "Hi".into() }]);
        vergil::Book::new(db.conn()).save_event_rule(&welcome, "Host", 1).unwrap().unwrap();
    }
    let file = export(&root, &source, &[Part::Settings], &[], "rules.db.zst");
    let new = fresh(&root, "new");
    let c = new.conn();
    c.execute_batch("INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'KEY-ALPHA', 'alpha', 'D:/new/Alpha', 'Alpha', 1);").unwrap();
    let book = vergil::Book::new(c);
    let mut back = vergil::event_rules::EventRule::new("Members back", vergil::event_rules::Trigger::Join, vec![vergil::event_rules::Step::TellPlayer { text: "Welcome back".into() }]);
    back.cooldown = 600;
    let ours = book.save_event_rule(&back, "Host", 1).unwrap().unwrap();
    let gone = book.save_event_rule(&vergil::event_rules::EventRule::new("Gone", vergil::event_rules::Trigger::Leave, vec![vergil::event_rules::Step::Say { to: vergil::event_rules::Where::Here, text: "Bye".into(), color: None }]), "Host", 1).unwrap().unwrap();
    assert_eq!((ours, gone), (1, 2));
    let run = |rule, name: &str| vergil::book::RunRow { time: NOW - 60, rule, name: name.into(), server: Some(1), player: ALICE.into(), how: vergil::book::RunHow::Ran, result: "said".into() };
    book.add_event_rule_run(&run(ours, "Members back")).unwrap();
    book.add_event_rule_run(&run(gone, "Gone")).unwrap();
    book.remove_event_rule(gone).unwrap();
    let imported = transfer::import(c, &file, &root.join("new"), false, true, NOW).unwrap();
    assert!(imported.applied, "{:?}", imported.lines());
    let id_of = |name: &str| -> i64 { c.query_row("SELECT id FROM event_rules WHERE name = ?1", [name], |r| r.get(0)).unwrap() };
    let moved = id_of("Members back");
    assert!(moved > 2, "moved up for the export's 1: {moved}");
    // Its runs went with it: its cooldown holds, and it lists its own last runs
    assert_eq!(book.event_rule_last_fired(moved, 1, ALICE, NOW).unwrap(), Some(NOW - 60));
    assert_eq!(book.event_rule_runs(Some(moved), 5).unwrap().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Members back"]);
    // The export's rules on 1 and 2 read nobody else's runs, the removed rule's either
    for name in ["Interval messages, every 60 minutes", "Welcome"] {
        assert!(book.event_rule_runs(Some(id_of(name)), 5).unwrap().is_empty(), "{name}");
    }
    assert_eq!(count(c, "SELECT COUNT(*) FROM event_rule_runs WHERE name = 'Gone' AND rule NOT IN (SELECT id FROM event_rules)"), 1, "kept, on a number of its own");
    // A Huragok with 127 rules has room for one of the two
    let full = fresh(&root, "full");
    let c = full.conn();
    let book = vergil::Book::new(c);
    for n in 0..127 {
        let rule = vergil::event_rules::EventRule::new(&format!("R{n}"), vergil::event_rules::Trigger::Join, vec![vergil::event_rules::Step::TellPlayer { text: "x".into() }]);
        book.save_event_rule(&rule, "Host", 1).unwrap().unwrap();
    }
    let imported = transfer::import(c, &file, &root.join("full"), false, true, NOW).unwrap();
    assert!(imported.applied);
    assert_eq!(count(c, "SELECT COUNT(*) FROM event_rules"), 128, "never past the most");
    assert!(imported.lines().join("\n").contains("1 event rule(s) were left out: a Huragok keeps 128 at most, and this one has 127"), "{:?}", imported.lines());
    let (_, left) = book.event_rules().unwrap();
    assert!(left.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// A stats export of `games` games of 10 players, with their medals and weapons, from another Huragok.
fn stats_export(root: &Path, games: i64) -> (PathBuf, i64) {
    use db::rusqlite::params;
    let source = root.join("old").join("huragok.db");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    let db = Db::open(&source).unwrap();
    let c = db.conn();
    c.execute_batch("BEGIN; INSERT INTO meta (key, value) VALUES ('install_id', 'old'); INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'K', 'alpha', 'C:/old/Alpha', 'Alpha', 1);").unwrap();
    for p in 1..=2_000_i64 {
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES (?1, printf('%064x', ?1), 1, 2, 'P', 1)", params![p]).unwrap();
    }
    for n in 1..=30_i64 {
        c.execute("INSERT INTO stat_names (id, kind, name) VALUES (?1, ?2, ?3)", params![n, if n <= 20 { "medal" } else { "weapon" }, format!("name {n}")]).unwrap();
    }
    let mut part = 0_i64;
    for g in 1..=games {
        c.execute(
            "INSERT INTO games (id, game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, winner, players, received) VALUES (?1, printf('game-%d', ?1), 1, 'm', 'M', 'v', 'slayer', 1, 0, ?1, ?1, '0', 10, ?1)",
            params![g],
        )
        .unwrap();
        for seat in 0..10_i64 {
            part += 1;
            c.execute(
                "INSERT INTO game_players (id, game, player, name, team, place, score, kills, deaths, assists, betrayals, suicides, headshots, best_streak, seconds, quit, result, ended) VALUES (?1, ?2, ?3, 'P', 0, 1, 1, 1, 1, 0, 0, 0, 0, 1, 600, 0, 'win', ?2)",
                params![part, g, (g * 10 + seat) % 2_000 + 1],
            )
            .unwrap();
            for medal in 1..=3_i64 {
                c.execute("INSERT INTO game_medals (part, medal, count) VALUES (?1, ?2, 1)", params![part, medal]).unwrap();
            }
            for weapon in 21..=24_i64 {
                c.execute("INSERT INTO game_weapons (part, weapon, kills, deaths, headshots, betrayals, suicides) VALUES (?1, ?2, 1, 1, 0, 0, 0)", params![part, weapon]).unwrap();
            }
        }
    }
    c.execute_batch("COMMIT").unwrap();
    drop(db);
    let file = root.join("huragok-export.db.zst");
    transfer::export(&source, &[Part::Players, Part::Stats], &[], &file, 1).unwrap();
    (file, 2_000 + games + part * 8)
}

/// An import runs on the fleet's own thread, which answers nobody meanwhile: it's marked under way for the keeper,
/// whose stuck check holds off while it runs (for so long at most), and the mark goes when it's done (decided
/// 22 December 2026).
#[test]
fn an_import_is_marked_under_way_for_the_keeper_while_it_runs() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use service::unit::Msg;
    let root = folder("import-busy");
    let (file, _) = stats_export(&root, 300);
    let data = service::DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    std::fs::create_dir_all(root.join("servers")).unwrap();
    let store = service::store::Store::open(&data, false).unwrap();
    let settings = service::settings::Settings::from_rows(&store.settings(service::settings::HURAGOK));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let backend = Arc::new(process::Backend::new().unwrap());
    let mut fleet = service::fleet::Fleet::new(data, root.join("servers"), settings, store, backend, rt.handle().clone(), (tx.clone(), rx), service::say::Out { echo: false });
    let busy = service::keeper::Busy::default();
    fleet.busy_with(busy.clone());
    fleet.boot();
    // The keeper's side: what it sees while the import runs
    let (seen, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let watcher = {
        let (busy, seen, done) = (busy.clone(), Arc::clone(&seen), Arc::clone(&done));
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                if busy.under_way().is_some_and(|(what, _)| what == "an import") {
                    seen.store(true, Ordering::SeqCst);
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    let request = service::ipc::Request::Import { file: file.to_string_lossy().into_owned(), check: false, sure: true, parts: Vec::new(), discord_anyway: false };
    let (reply, answer) = tokio::sync::oneshot::channel();
    tx.send(Msg::Ask { request, reply }).unwrap();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    let said = answer.blocking_recv().unwrap();
    done.store(true, Ordering::SeqCst);
    watcher.join().unwrap();
    drop(fleet);
    drop(rt);
    let _ = std::fs::remove_dir_all(&root);
    assert!(said.ok, "{}", said.message);
    assert!(seen.load(Ordering::SeqCst), "marked under way while it ran");
    assert!(busy.under_way().is_none(), "and the mark gone once it was done");
}

/// How long an import of a year's stats takes (measured, not asserted): it runs on the fleet's own thread, so no server
/// is looked after meanwhile (the audit of 7 December 2026, B's design question 1; decided 22 December
/// 2026: make it quicker). `cargo test -p service --test rules -- --ignored --nocapture import_time`; `HURAGOK_GAMES`
/// sets how many games (2,000 by default: 164,000 rows).
#[test]
#[ignore]
fn import_time() {
    let games: i64 = std::env::var("HURAGOK_GAMES").ok().and_then(|g| g.parse().ok()).unwrap_or(2_000);
    let root = folder("import-time");
    let began = std::time::Instant::now();
    let (file, rows) = stats_export(&root, games);
    let made = began.elapsed();
    let here = Db::open(&root.join("new.db")).unwrap();
    let began = std::time::Instant::now();
    let consent = transfer::Consent { sure: true, ..transfer::Consent::default() };
    let imported = transfer::import_with(here.conn(), &file, &root.join("work"), false, &consent, 2).unwrap();
    let took = began.elapsed();
    eprintln!(
        "{games} games, {rows} rows: made and exported in {:.1} s, imported in {:.1} s ({:.1} µs a row); applied {}",
        made.as_secs_f64(),
        took.as_secs_f64(),
        took.as_secs_f64() * 1e6 / rows as f64,
        imported.applied
    );
    assert!(imported.applied);
    drop(here);
    let _ = std::fs::remove_dir_all(&root);
}
