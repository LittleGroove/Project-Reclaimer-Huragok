//! The Python exporter's database, opened with this crate (design/05, "The Python exporter (E7)"): the live install's
//! records come over through it, so what it writes must be what the Rust code reads.
//!
//! `fixtures/python-export.db` is the export of a made-up install (fake players, a fake bot token, fake stats keys:
//! supervisor/engine/tests/testkit/forrust.py), written by the exporter itself (supervisor/engine/huragok/updates/
//! rustdb.py) with `python tools/rust_fixture.py` in supervisor/engine. Write it again after changing the exporter or
//! `schema_1.sql`: [`the_fixture_is_this_schema`] fails until it is.

use std::path::PathBuf;

use db::rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use db::{Db, SCHEMA_VERSION};

const NOW: i64 = 1_800_000_000; // the made-up install's "now": every time in it counts back from this
const DAY: i64 = 86_400;
const ALICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BOB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CAROL: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const FRANK: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

fn source() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join("python-export.db")
}

/// The fixture as the Python exporter left it, read only: nothing here may change it.
fn as_exported() -> Connection {
    Connection::open_with_flags(source(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

/// A copy of the fixture opened as the service opens its database (WAL, foreign keys, migrations).
fn opened(name: &str) -> (PathBuf, Db) {
    let dir = std::env::temp_dir().join(format!("huragok-python-export-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huragok.db");
    std::fs::copy(source(), &path).unwrap();
    let db = Db::open(&path).unwrap();
    (dir, db)
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn text(db: &Connection, sql: &str) -> Option<String> {
    db.query_row(sql, [], |r| r.get(0)).optional().unwrap().flatten()
}

#[test]
fn it_opens_as_schema_version_1_checks_out_and_every_link_holds() {
    let raw = as_exported();
    assert_eq!(text(&raw, "SELECT value FROM meta WHERE key = 'schema_version'").as_deref(), Some("1"));
    let (dir, db) = opened("open");
    let c = db.conn();
    assert_eq!(db.version().unwrap(), SCHEMA_VERSION);
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(integrity, "ok");
    let broken: Vec<(String, i64, String)> = c
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(broken.is_empty(), "rows naming what isn't there: {broken:?}");
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

/// The exporter writes against `schema_1.sql`, through its own copy of it: the same tables, columns and indexes as a
/// database made with schema 1 alone (the later versions are Rust's own), or the fixture (and the exporter) are behind
/// the schema.
#[test]
fn the_fixture_is_this_schema() {
    let fresh = Connection::open_in_memory().unwrap();
    fresh.execute_batch(db::MIGRATIONS[0].1).unwrap();
    let shape = "SELECT type, name, COALESCE(sql, '') FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name";
    let read = |c: &Connection| -> Vec<(String, String, String)> {
        c.prepare(shape).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(
        read(&as_exported()),
        read(&fresh),
        "the fixture isn't schema_1.sql as it is now: copy schema_1.sql to supervisor/engine/huragok/updates/\
         rust_schema_1.sql, bring the exporter up to it, and run supervisor/engine/tools/rust_fixture.py"
    );
}

/// Rust's own tables come to an exported database as it's opened (schema 2: the warnings raised), the exporter left as
/// it is.
#[test]
fn rusts_own_tables_come_to_it_as_its_opened() {
    let raw = as_exported();
    assert_eq!(count(&raw, "SELECT COUNT(*) FROM sqlite_master WHERE name = 'warnings'"), 0, "schema 1 alone");
    let (dir, db) = opened("schema-2");
    assert_eq!(count(db.conn(), "SELECT COUNT(*) FROM warnings"), 0);
    assert_eq!(text(db.conn(), "SELECT value FROM meta WHERE key = 'schema_version'").as_deref(), Some(SCHEMA_VERSION.to_string().as_str()));
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

/// D22: the Python bot's tickets come over closed as Rust first opens the database, nothing posted (schema 3), and
/// only those: a database Rust made keeps its open tickets through the same migration.
#[test]
fn the_python_bots_tickets_come_over_closed_and_a_database_rust_made_keeps_its_own_open() {
    let raw = as_exported();
    assert_eq!(text(&raw, "SELECT state FROM tickets WHERE id = 7").as_deref(), Some("open"), "as the exporter wrote it");
    let (dir, db) = opened("tickets-closed");
    let c = db.conn();
    assert_eq!(count(c, "SELECT COUNT(*) FROM tickets WHERE state <> 'closed' AND state <> 'filed'"), 0);
    assert_eq!(text(c, "SELECT state FROM tickets WHERE id = 7").as_deref(), Some("closed"));
    assert_eq!(count(c, "SELECT touched FROM tickets WHERE id = 7"), NOW, "closed as of the export: its card goes 90 days after");
    assert!(text(c, "SELECT card FROM tickets WHERE id = 7").is_some(), "its card kept as it was");
    let line = text(c, "SELECT text FROM ticket_lines WHERE ticket = 7 ORDER BY time DESC, rowid DESC LIMIT 1").unwrap();
    assert!(line.contains("come over closed") && line.contains("nothing was posted"), "{line}");
    assert_eq!(text(c, "SELECT value FROM meta WHERE key = 'python_tickets_closed'").as_deref(), Some("1"));
    drop(db);
    // Opened again: once only
    let again = Db::open(&dir.join("huragok.db")).unwrap();
    assert_eq!(count(again.conn(), "SELECT COUNT(*) FROM ticket_lines WHERE ticket = 7 AND text LIKE '%come over closed%'"), 1);
    drop(again);
    std::fs::remove_dir_all(&dir).ok();
    // A database Rust made (schema 2, no python_* rows) with a ticket of its own open: left open by schema 3
    let dir = std::env::temp_dir().join(format!("huragok-rust-made-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huragok.db");
    let _ = std::fs::remove_file(&path);
    {
        let made = Connection::open(&path).unwrap();
        made.execute_batch(db::MIGRATIONS[0].1).unwrap();
        made.execute_batch(db::MIGRATIONS[1].1).unwrap();
        made.execute("INSERT INTO meta (key, value) VALUES ('schema_version', '2'), ('made', ?1)", params![NOW.to_string()]).unwrap();
        made.execute("INSERT INTO tickets (opened, touched, kind, state) VALUES (?1, ?1, 'report', 'open')", params![NOW - DAY]).unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(db.version().unwrap(), SCHEMA_VERSION);
    assert_eq!(text(db.conn(), "SELECT state FROM tickets").as_deref(), Some("open"));
    assert_eq!(count(db.conn(), "SELECT COUNT(*) FROM ticket_lines"), 0);
    assert_eq!(text(db.conn(), "SELECT value FROM meta WHERE key = 'python_tickets_closed'"), None);
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn servers_are_known_by_their_stats_key_and_a_name_only_in_the_records_is_a_server_that_went() {
    let c = as_exported();
    let alpha: (Option<String>, String, Option<i64>) = c
        .query_row("SELECT stats_key, slug, gone FROM servers WHERE name = 'Alpha'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    assert_eq!(alpha.0.as_deref(), Some("ALPHAalphaALPHAalphaALPHAalphaALPHAalpha0="));
    assert_eq!((alpha.1.as_str(), alpha.2), ("alpha", None));
    // No key yet, and a folder copied by hand (Alpha's key): both known by their folder for now
    assert_eq!(count(&c, "SELECT COUNT(*) FROM servers WHERE stats_key IS NULL AND gone IS NULL"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM servers WHERE name = 'Old Server' AND gone IS NOT NULL AND folder = ''"), 1);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM servers WHERE stats_key = 'never-copied-seed'"), 0);
}

#[test]
fn players_the_ledger_and_the_word_rules_come_over_by_id() {
    let c = as_exported();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM players"), 6);
    let frank: i64 = c.query_row("SELECT visits FROM players WHERE player_id = ?1", params![FRANK], |r| r.get(0)).unwrap();
    assert_eq!(frank, 0, "named only in commands.toml: never seen joining");
    // The ledger keeps the case numbers people quote, a player by id, a duration in seconds
    let case: (String, i64, i64, String) = c
        .query_row(
            "SELECT a.kind, a.duration, a.expires, p.player_id FROM actions a JOIN players p ON p.id = a.player WHERE a.id = 2",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(case, ("ban".into(), 3600, NOW - 4 * DAY + 3600, BOB.into()));
    assert_eq!(text(&c, "SELECT target_ip FROM actions WHERE id = 5").as_deref(), Some("198.51.100.7"));
    // The word list's lines as rules, in file order, their ladders as steps; strikes point at a rule's id
    let rules: Vec<String> =
        c.prepare("SELECT name FROM word_rules ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(rules, ["slurs", "rude", "ask", "rule4", "rule5", "oldlist"]);
    let steps: Vec<(i64, String, Option<i64>, Option<i64>)> = c
        .prepare("SELECT step, does, duration, kick FROM word_rule_steps WHERE rule = 1 ORDER BY step")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        steps,
        [
            (1, "mute".into(), Some(DAY), None),
            (2, "mute".into(), Some(7 * DAY), None),
            (3, "kick".into(), Some(3600), None),
            (4, "kick".into(), Some(DAY), None),
            (5, "ban".into(), None, None)
        ]
    );
    assert_eq!(count(&c, "SELECT COUNT(*) FROM word_rules WHERE retired IS NOT NULL"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM strikes s JOIN word_rules r ON r.id = s.rule WHERE r.name = 'slurs'"), 2);
    assert_eq!(count(&c, "SELECT action FROM strikes WHERE id = 1"), 4, "a strike's own ledger row");
}

#[test]
fn mutes_bans_and_ranks_are_one_list_each() {
    let c = as_exported();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM mutes"), 4, "a moderator's mute Vergil kept, and three strikes' mutes");
    assert_eq!(count(&c, "SELECT COUNT(*) FROM mutes WHERE starts IS NULL AND ends IS NULL AND duration = 604800"), 1,
        "a mute waiting for them to be back");
    let kinds: Vec<String> =
        c.prepare("SELECT kind FROM standing ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(kinds, ["kick", "ban", "admin", "kick"]);
    for (player, rank) in [(ALICE, "faculty"), (BOB, "moderator"), (CAROL, "probationary"), (FRANK, "member")] {
        let found: String = c
            .query_row("SELECT r.rank FROM ranks r JOIN players p ON p.id = r.player WHERE p.player_id = ?1", params![player], |r| r.get(0))
            .unwrap();
        assert_eq!(found, rank);
    }
    assert_eq!(text(&c, "SELECT rank FROM command_ranks WHERE command = 'kick'").as_deref(), Some("off"));
}

#[test]
fn settings_are_table_dot_key_json_and_secrets_are_kept_apart() {
    let c = as_exported();
    let setting = |scope: &str, key: &str| -> Option<String> {
        c.query_row("SELECT value FROM settings WHERE scope = ?1 AND key = ?2", params![scope, key], |r| r.get(0)).optional().unwrap()
    };
    assert_eq!(setting("", "restarts.daily_restart").as_deref(), Some("\"04:00\""));
    assert_eq!(setting("", "restarts.backoff_seconds").as_deref(), Some("[5, 10, 30]"));
    assert_eq!(setting("", "process.priority").as_deref(), Some("\"above_normal\""));
    assert_eq!(setting("", "restarts.max_failures"), None, "a default is never stored");
    let bravo: i64 = c.query_row("SELECT id FROM servers WHERE name = 'Bravo'", [], |r| r.get(0)).unwrap();
    assert_eq!(setting(&format!("server:{bravo}"), "autostart").as_deref(), Some("false"));
    assert_eq!(setting("discord", "mode").as_deref(), Some("\"bot\""));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM settings WHERE key LIKE '%token%'"), 0, "the token is a secret");
    let names: Vec<String> =
        c.prepare("SELECT name FROM secrets ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    // Every webhook address the Python bot had is a secret too, by where discord.toml had it: never a setting
    assert_eq!(names, ["discord_token", "discord_webhook:feed.moderation.webhook", "discord_webhook:feeds.also.1", "standin_key"]);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM settings WHERE value LIKE '%discord.com/api/webhooks%' OR key LIKE '%webhook%'"), 0);
    let key: Vec<u8> = c.query_row("SELECT value FROM secrets WHERE name = 'standin_key'", [], |r| r.get(0)).unwrap();
    assert_eq!(key.len(), 32, "the stand-in key as its bytes");
}

/// A zstd frame of raw blocks (what the exporter writes when its Python has no zstd module), read back.
fn raw_frame(blob: &[u8]) -> Option<Vec<u8>> {
    if blob.get(..6)? != [0x28, 0xB5, 0x2F, 0xFD, 0xC0, 0x38] {
        return None;
    }
    let size = u64::from_le_bytes(blob[6..14].try_into().ok()?) as usize;
    let (mut at, mut out) = (14, Vec::with_capacity(size));
    loop {
        let header = u32::from(blob[at]) | u32::from(blob[at + 1]) << 8 | u32::from(blob[at + 2]) << 16;
        assert_eq!((header >> 1) & 3, 0, "a raw block");
        let length = (header >> 3) as usize;
        out.extend_from_slice(&blob[at + 3..at + 3 + length]);
        at += 3 + length;
        if header & 1 == 1 {
            break;
        }
    }
    assert_eq!((at, out.len()), (blob.len(), size));
    Some(out)
}

#[test]
fn game_reports_are_zstd_and_the_rest_of_the_record_holds() {
    let c = as_exported();
    let (game, report): (String, Vec<u8>) =
        c.query_row("SELECT game_id, report FROM game_reports", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(game, "game-1");
    assert_eq!(report[..4], [0x28, 0xB5, 0x2F, 0xFD], "a zstd frame");
    if let Some(body) = raw_frame(&report) {
        assert!(String::from_utf8(body).unwrap().contains("\"game_id\":\"game-1\""));
    }
    assert_eq!(count(&c, "SELECT COUNT(*) FROM game_kills k JOIN games g ON g.id = k.game"), 2, "game-2's feed, with no raw report");
    assert_eq!(count(&c, "SELECT seq FROM sqlite_sequence WHERE name = 'tickets'"), 12, "ticket numbers never used twice");
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ticket_lines"), 1);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM interval_messages WHERE every >= 60"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM server_state"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM server_process"), 1);
}

#[test]
fn its_interval_messages_arrive_as_timer_rules() {
    // E9's fold (schema 11): the Python exporter writes schema 1's interval_messages; opened, each is a timer rule's
    let (dir, db) = opened("fold");
    let c = db.conn();
    assert_eq!(count(c, "SELECT COUNT(*) FROM sqlite_master WHERE name = 'interval_messages'"), 0);
    assert_eq!(text(c, "SELECT group_concat(name, ' | ') FROM (SELECT name FROM event_rules ORDER BY position)").unwrap(), "Interval messages, every 60 minutes, on Alpha | Interval messages, every 30 minutes");
    assert_eq!(text(c, "SELECT steps FROM event_rules WHERE every_server = 1").unwrap(), r#"[{"kind":"say_in_turn","to":"here","texts":["Hello from Mombasa"]}]"#);
    assert_eq!(count(c, "SELECT server FROM event_rule_servers"), 1);
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_clean_up_runs_on_it_and_keeps_the_record() {
    let (dir, mut db) = opened("clean");
    let before = count(db.conn(), "SELECT COUNT(*) FROM actions");
    db.clean_up(NOW).unwrap();
    assert_eq!(count(db.conn(), "SELECT COUNT(*) FROM actions"), before, "the ledger is kept for good");
    assert_eq!(count(db.conn(), "SELECT COUNT(*) FROM chat"), 1, "chat from the last 30 days");
    assert_eq!(count(db.conn(), "SELECT COUNT(*) FROM link_codes"), 1, "a code still good");
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

// The gaps the first export found (1 December 2026), each with its place in schema_1.sql now ---------------------------

#[test]
fn the_worked_out_stats_come_over_older_games_too_by_small_numbers() {
    let c = as_exported();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM games"), 3, "older than the raw reports' 30 days too");
    assert_eq!(count(&c, "SELECT COUNT(*) FROM games g WHERE NOT EXISTS (SELECT 1 FROM game_reports r WHERE r.game_id = g.game_id)"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM game_players"), 6);
    let alice: (String, i64) = c
        .query_row(
            "SELECT p.result, SUM(p.kills) FROM game_players p JOIN players pl ON pl.id = p.player WHERE pl.player_id = ?1",
            params![ALICE],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(alice, ("win".into(), 36));
    assert_eq!(text(&c, "SELECT name FROM stat_names WHERE kind = 'medal'").as_deref(), Some("double_kill"));
    assert_eq!(count(&c, "SELECT SUM(kills) FROM versus"), 38);
    assert_eq!(text(&c, "SELECT title FROM official").as_deref(), Some("Sergeant"));
    // Which raw reports are Python's: their IDs are stand-ins, read back with secrets.standin_key
    let which = text(&c, "SELECT value FROM meta WHERE key = 'python_game_reports'").unwrap();
    assert!(which.contains("\"first\": 1") && which.contains("\"last\": 1"), "{which}");
    assert_eq!(count(&c, "SELECT status FROM game_reports"), 202);
    let (status, answer): (Option<i64>, Option<Vec<u8>>) = c.query_row("SELECT status, answer FROM game_reports", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(status.is_some() && answer.is_some_and(|blob| blob[..4] == [0x28, 0xB5, 0x2F, 0xFD]), "the service's answer, zstd");
}

#[test]
fn moderation_keeps_who_acted_from_discord_what_a_strike_did_and_who_may_confirm_a_request() {
    let c = as_exported();
    assert_eq!(text(&c, "SELECT by_member FROM actions WHERE id = 3").as_deref(), Some("555"));
    let did: (String, i64, i64) = c.query_row("SELECT does, duration, ok FROM strikes WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(did, ("mute".into(), DAY, 1));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM strikes WHERE does IS NULL"), 0);
    assert_eq!(text(&c, "SELECT needs FROM requests WHERE status = 'waiting'").as_deref(), Some("admin"));
    assert_eq!(text(&c, "SELECT ran FROM requests WHERE status = 'confirmed'").as_deref(), Some("!kick Dave 2h spam"));
    let note: Option<String> = c
        .query_row("SELECT r.note FROM ranks r JOIN players p ON p.id = r.player WHERE p.player_id = ?1", params![ALICE], |r| r.get(0))
        .unwrap();
    assert_eq!(note.as_deref(), Some("Alice: the host"));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM voice_toggled WHERE key = 'voice_global' AND had_own = 0"), 1);
}

#[test]
fn discords_records_keep_the_names_of_the_moment_and_each_servers_notify() {
    let c = as_exported();
    assert_eq!(text(&c, "SELECT player_name FROM tickets").as_deref(), Some("Dave"));
    assert_eq!(text(&c, "SELECT reporter_name FROM reports").as_deref(), Some("alice"));
    assert_eq!(text(&c, "SELECT member_name FROM appeals").as_deref(), Some("bob#1"));
    assert_eq!(count(&c, "SELECT COUNT(DISTINCT server) FROM subscriptions WHERE member = '555'"), 2, "one a server");
}

#[test]
fn each_servers_relay_comes_over_with_its_port() {
    let c = as_exported();
    let alpha: (String, i64) = c
        .query_row("SELECT r.upstream, r.port FROM stats_relay r JOIN servers s ON s.id = r.server WHERE s.name = 'Alpha'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(alpha, ("http://148.251.153.44:8792".into(), 45_777));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM stats_relay WHERE gave_up IS NOT NULL"), 1, "a give-up on a game's report; none on a lookup's 404");
}
