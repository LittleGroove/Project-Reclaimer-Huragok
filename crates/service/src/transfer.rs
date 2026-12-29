//! Export and import (E8; design/05): a direct transfer from one Huragok to another, once, as easily as can be.
//!
//! **Export** (`huragok export`, the window's Huragok page) writes one file: a SQLite database with Huragok's own schema,
//! holding only the parts the host picked, compressed with zstd (`huragok-export-<when>.db.zst`). It says what it is in
//! its own `meta` (`export_format`, the parts, the secrets picked, the install and version it came from), so it needs
//! nothing beside it. Every part is a choice (E8):
//!
//! | part | what goes in |
//! |---|---|
//! | `players` | players and their records: every player, the names they used, their addresses, staff's notes and flags, chat |
//! | `moderation` | the ledger, what's in force (bans, kicks, admins), mutes, strikes, word rules and their steps, banned names and names allowed, votes taken away, probationary requests, notices waiting |
//! | `ranks` | everyone's rank, and who may run each command |
//! | `discord` | Discord's setup (its settings, message kinds, server feeds) and records (tickets and their lines, reports, appeals, links, sides, `/notify`, the posts the bot keeps editing, what's waiting to be tidied) |
//! | `stats` | every game's report, the games worked out from them, medals, weapons, head-to-heads, the official stats, kill feeds, seasons |
//! | `settings` | Huragok's own settings, each server's own, the interval messages, and the pictures and sounds the host loaded for the window (the `art` store, L1) |
//!
//! A part brings the players and servers its rows name, as who they are (a player's ID, name and when seen; a server's
//! stats key, name and folder) and nothing more of theirs. **The secrets are parts of their own** (`token`,
//! `webhooks`, `standin-key`), each with its warning to keep the file private, and **never in unless the host picks
//! each one**: no other secret (a claim code) is ever copied. Never in it either: the events, servers' output, what the
//! servers are doing now (their state, processes, restarts, relays, warnings), echoes, the voice toggles running, link
//! codes, cooldowns, ballots, `servers_folder` (this machine's own place).
//!
//! **Import** (`huragok import <file> [--check]`, the window) is **additive**, as the Python version's 0.7.0 was
//! (`commandline/transfer.py`, `plans/export-import.md`): it merges into what's here and never wipes it.
//! - Numbered rows (cases, tickets, games, strikes, notes…) keep their numbers, as people quote them and Discord's buttons
//!   name them; a row of this Huragok's own on one of those numbers moves up, with everything that names it. A row here
//!   already (the same in its own words: its time, its kind, who) isn't added twice.
//! - Players are put together by their player ID (first seen the earlier, last seen the later, the newer name, visits
//!   added up); servers by their stats key and slug (E1), else their folder; a server not here comes as one whose folder
//!   went, so it's picked up again by its key once its folder is.
//! - A rank held in both keeps the higher; a word rule of the same name stays this Huragok's own; a setting or a secret
//!   this Huragok has stays its own (the export's is said); head-to-heads are added up; the newer official stats win;
//!   the export's Discord posts are the ones kept, so its boards are edited, not posted again.
//! - `--check` does it all and takes it back: what would change, written nowhere.
//! - Refused: the same export twice, a second export's stats from one install (head-to-heads would count twice), an
//!   export from a newer Huragok, a file that isn't one or is damaged. **An import that gives faculty or the host asks
//!   the extra confirm (D24)**, and without it nothing is changed.
//! - **Discord's part comes only into a fresh Huragok** (D26): one with no Discord tickets of its own. Into one that
//!   has them, two bots' tickets and cards would be mixed under one bot, so it's refused, saying why, and nothing is
//!   changed: the rest comes without it (the parts picked at import, `--parts`), or it comes anyway only once the host
//!   has said yes twice ([`Consent::discord_anyway`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use db::Db;
use db::rusqlite::types::Value;
use db::rusqlite::{self, Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use vergil::Rank;

/// The export file's own version: one newer than this is refused.
pub const FORMAT: u32 = 1;
/// The file's ending.
pub const ENDING: &str = ".db.zst";
/// How hard the file is squeezed (zstd's level): small, and quick enough for a database of years.
const LEVEL: i32 = 9;

/// One part of an export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// Players and their records.
    Players,
    /// The ledger, what's in force, mutes, strikes, word rules, banned names.
    Moderation,
    /// Ranks.
    Ranks,
    /// Discord's setup and records.
    Discord,
    /// Stats.
    Stats,
    /// Huragok's settings, each server's own, the interval messages, the window's pictures and sounds.
    Settings,
}

impl Part {
    /// Every part, in the order they're offered.
    pub const ALL: [Part; 6] = [Part::Players, Part::Moderation, Part::Ranks, Part::Discord, Part::Stats, Part::Settings];

    /// As typed (`--parts players,ranks`) and kept.
    pub const fn word(self) -> &'static str {
        match self {
            Part::Players => "players",
            Part::Moderation => "moderation",
            Part::Ranks => "ranks",
            Part::Discord => "discord",
            Part::Stats => "stats",
            Part::Settings => "settings",
        }
    }

    /// What it holds, in a few words.
    pub const fn said(self) -> &'static str {
        match self {
            Part::Players => "players and their records: the names they used, their addresses, staff's notes and flags, chat",
            Part::Moderation => "moderation: the ledger, bans, kicks and admins, mutes, strikes, word rules, banned names, votes taken away, requests",
            Part::Ranks => "ranks: everyone's, and who may run each command",
            Part::Discord => "Discord's setup and records: its settings, channels and message kinds, tickets, reports, appeals, links, sides",
            Part::Stats => "stats: every game and its report, medals, weapons, head-to-heads, the official stats, kill feeds, seasons",
            Part::Settings => "settings: Huragok's own, each server's own, the interval messages, and the pictures and sounds you loaded",
        }
    }

    /// From what's typed.
    pub fn parse(text: &str) -> Option<Part> {
        let text = text.trim().to_lowercase();
        Part::ALL.into_iter().find(|part| part.word() == text)
    }
}

/// A secret that goes in only when the host picks it, each with its warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Secret {
    /// The Discord bot's token (`discord_token`).
    Token,
    /// The Python bot's webhook addresses (`discord_webhook:<where>`).
    Webhooks,
    /// The stand-in key (`standin_key`).
    StandinKey,
}

impl Secret {
    /// Every secret, in the order they're offered.
    pub const ALL: [Secret; 3] = [Secret::Token, Secret::Webhooks, Secret::StandinKey];

    /// As typed (`--secret token`).
    pub const fn word(self) -> &'static str {
        match self {
            Secret::Token => "token",
            Secret::Webhooks => "webhooks",
            Secret::StandinKey => "standin-key",
        }
    }

    /// What it is.
    pub const fn said(self) -> &'static str {
        match self {
            Secret::Token => "the Discord bot's token",
            Secret::Webhooks => "the webhook addresses",
            Secret::StandinKey => "the stand-in key",
        }
    }

    /// Why the file must be kept private once it holds this.
    pub const fn warning(self) -> &'static str {
        match self {
            Secret::Token => "whoever has the bot's token runs your bot: keep the file private (a USB stick or a private message, never a public channel), and delete it once it's imported",
            Secret::Webhooks => "whoever has a webhook's address can post in its channel as your bot: keep the file private, and delete it once it's imported",
            Secret::StandinKey => "the stand-in key turns the stand-ins in kept game reports back into players' IDs: keep the file private, and delete it once it's imported",
        }
    }

    /// From what's typed.
    pub fn parse(text: &str) -> Option<Secret> {
        let text = text.trim().to_lowercase().replace('_', "-");
        Secret::ALL.into_iter().find(|secret| secret.word() == text || (text == "webhook" && *secret == Secret::Webhooks))
    }

    /// The `secrets` rows it is, as SQL.
    const fn rows(self) -> &'static str {
        match self {
            Secret::Token => "name = 'discord_token'",
            Secret::Webhooks => "name LIKE 'discord\\_webhook:%' ESCAPE '\\'",
            Secret::StandinKey => "name = 'standin_key'",
        }
    }

    /// The secret a `secrets` row is, if it's one export knows.
    fn of_row(name: &str) -> Option<Secret> {
        match name {
            "discord_token" => Some(Secret::Token),
            "standin_key" => Some(Secret::StandinKey),
            other if other.starts_with("discord_webhook:") => Some(Secret::Webhooks),
            _ => None,
        }
    }
}

/// How a table's rows come into another Huragok's.
#[derive(Clone, Copy, Debug)]
enum How {
    /// Its own numbers kept; one here already (these columns alike) is that one; this one's own on a number wanted
    /// moves up, with what names it.
    Numbered(&'static [&'static str]),
    /// Its own key: one here already stays as it is.
    Kept,
    /// Its own key, and one here already is put together with it: first seen the earlier, last seen the later.
    Seen,
    /// No key: a row exactly like one here isn't added again.
    Whole,
    /// A word rule's steps: only a rule that came in new brings its steps.
    Steps,
    /// A rank in both keeps the higher.
    Ranks,
    /// A setting this Huragok has stays its own.
    Settings,
    /// Head-to-heads: added up.
    Versus,
    /// The official stats: the newer reading wins.
    Official,
    /// The posts the bot keeps editing: the export's are kept, so its boards are edited, not posted again.
    Posts,
    /// The window's pictures and sounds (the `art` store): a slot this Huragok has filled stays its own; one the store
    /// wouldn't take now (a slot it doesn't know, not what its slot holds, a sound not in WAV) is left out.
    Art,
}

/// One table: its part, how it comes over, and which of its rows go (none: all).
struct Spec {
    name: &'static str,
    part: Part,
    how: How,
    rows: Option<&'static str>,
}

const fn spec(name: &'static str, part: Part, how: How) -> Spec {
    Spec { name, part, how, rows: None }
}

/// Each block's `key` naming a server (an integer) given the number that server has here, at any depth (a condition
/// within `not` and `any_of`). False when one names a server that didn't come.
fn follow_servers(value: &mut serde_json::Value, key: &str, servers: Option<&HashMap<i64, i64>>) -> bool {
    match value {
        serde_json::Value::Array(items) => items.iter_mut().all(|item| follow_servers(item, key, servers)),
        serde_json::Value::Object(fields) => {
            if let Some(id) = fields.get(key).and_then(serde_json::Value::as_i64) {
                match servers.and_then(|m| m.get(&id)) {
                    Some(to) => {
                        fields.insert(key.to_owned(), serde_json::Value::from(*to));
                    }
                    None => return false,
                }
            }
            fields.iter_mut().filter(|(k, _)| k.as_str() != key).all(|(_, v)| follow_servers(v, key, servers))
        }
        _ => true,
    }
}

/// Every table that can be exported, what's named before what names it. `players` and `servers` come first, apart.
const TABLES: &[Spec] = &[
    // Players and their records
    spec("player_names", Part::Players, How::Seen),
    spec("player_ips", Part::Players, How::Seen),
    spec("notes", Part::Players, How::Numbered(&["time", "player", "text"])),
    spec("flags", Part::Players, How::Kept),
    spec("chat", Part::Players, How::Whole),
    // Moderation
    spec("actions", Part::Moderation, How::Numbered(&["time", "kind", "player", "by_name", "server"])),
    spec("standing", Part::Moderation, How::Numbered(&["since", "kind", "player", "ip"])),
    spec("mutes", Part::Moderation, How::Numbered(&["time", "player", "by_name"])),
    spec("vpn_allowed", Part::Moderation, How::Numbered(&["since", "player", "ip"])),
    spec("word_rules", Part::Moderation, How::Numbered(&["name"])),
    spec("word_rule_steps", Part::Moderation, How::Steps),
    spec("strikes", Part::Moderation, How::Numbered(&["time", "player", "rule", "by_name"])),
    spec("banned_names", Part::Moderation, How::Numbered(&["folded"])),
    spec("names_allowed", Part::Moderation, How::Kept),
    spec("no_votes", Part::Moderation, How::Numbered(&["since", "player"])),
    spec("requests", Part::Moderation, How::Numbered(&["time", "by_name", "command", "target"])),
    spec("notices", Part::Moderation, How::Numbered(&["time", "player", "text"])),
    // Ranks
    spec("ranks", Part::Ranks, How::Ranks),
    spec("command_ranks", Part::Ranks, How::Kept),
    // Settings
    Spec { name: "settings", part: Part::Settings, how: How::Settings, rows: Some("(scope = '' AND key != 'servers_folder') OR scope LIKE 'server:%'") },
    // Event rules (E9): one the same in every block here already is that one; the servers their blocks name follow
    // them (`mapped`); what they did (`event_rule_runs`) stays with this Huragok
    spec("event_rules", Part::Settings, How::Numbered(&["name", "trigger", "conditions", "steps"])),
    spec("event_rule_servers", Part::Settings, How::Kept),
    // The rules' marks and counters (schema 14), kept by players' IDs: one here already stays; one made for a server
    // follows it, and is left out without it
    spec("rule_marks", Part::Settings, How::Kept),
    spec("rule_counters", Part::Settings, How::Kept),
    spec("art", Part::Settings, How::Art),
    // Discord
    Spec { name: "settings", part: Part::Discord, how: How::Settings, rows: Some("scope = 'discord'") },
    spec("discord_kinds", Part::Discord, How::Kept),
    spec("server_feeds", Part::Discord, How::Kept),
    spec("tickets", Part::Discord, How::Numbered(&["opened", "kind", "player", "problem"])),
    spec("ticket_lines", Part::Discord, How::Whole),
    spec("reports", Part::Discord, How::Numbered(&["time", "reporter", "player"])),
    spec("appeals", Part::Discord, How::Numbered(&["time", "member", "player"])),
    spec("appeal_codes", Part::Discord, How::Kept),
    spec("links", Part::Discord, How::Kept),
    spec("sides", Part::Discord, How::Kept),
    spec("subscriptions", Part::Discord, How::Numbered(&["member", "kind", "value", "server"])),
    spec("discord_posts", Part::Discord, How::Posts),
    spec("tidy", Part::Discord, How::Kept),
    // Stats
    spec("game_reports", Part::Stats, How::Numbered(&["game_id"])),
    spec("games", Part::Stats, How::Numbered(&["game_id"])),
    spec("stat_names", Part::Stats, How::Numbered(&["kind", "name"])),
    spec("game_players", Part::Stats, How::Numbered(&["game", "player"])),
    spec("game_medals", Part::Stats, How::Kept),
    spec("game_weapons", Part::Stats, How::Kept),
    spec("versus", Part::Stats, How::Versus),
    spec("official", Part::Stats, How::Official),
    spec("game_kills", Part::Stats, How::Kept),
    spec("seasons", Part::Stats, How::Numbered(&["started", "name"])),
    spec("rounds", Part::Stats, How::Numbered(&["server", "started", "map", "mode"])),
];

/// A table as people read it.
fn said_table(table: &str) -> &str {
    match table {
        "players" => "players",
        "servers" => "servers",
        "player_names" => "names players used",
        "player_ips" => "players' addresses",
        "notes" => "staff's notes",
        "flags" => "flags",
        "chat" => "chat lines",
        "actions" => "cases on the ledger",
        "standing" => "bans, kicks and admins (in force or lifted)",
        "mutes" => "mutes",
        "vpn_allowed" => "who may join through a VPN",
        "word_rules" => "word rules",
        "word_rule_steps" => "word rules' steps",
        "strikes" => "strikes",
        "banned_names" => "banned names",
        "names_allowed" => "names allowed",
        "no_votes" => "votes taken away",
        "requests" => "probationary moderators' requests",
        "notices" => "notices waiting for a player",
        "ranks" => "ranks",
        "command_ranks" => "who may run each command",
        "settings" => "settings",
        "event_rules" => "event rules",
        "event_rule_servers" => "event rules' servers",
        "rule_marks" => "the rules' marks",
        "rule_counters" => "the rules' counters",
        "art" => "pictures and sounds",
        "discord_kinds" => "Discord's message kinds",
        "server_feeds" => "server feeds",
        "tickets" => "tickets",
        "ticket_lines" => "tickets' lines",
        "reports" => "reports",
        "appeals" => "appeals",
        "appeal_codes" => "appeal codes",
        "links" => "linked Discord accounts",
        "sides" => "sides",
        "subscriptions" => "/notify subscriptions",
        "discord_posts" => "posts the bot keeps editing",
        "tidy" => "messages waiting to be tidied",
        "game_reports" => "game reports",
        "games" => "games",
        "rounds" => "rounds played",
        "stat_names" => "medal and weapon names",
        "game_players" => "players' games",
        "game_medals" => "medals",
        "game_weapons" => "weapon stats",
        "versus" => "head-to-heads",
        "official" => "official stats",
        "game_kills" => "kill feeds",
        "seasons" => "seasons",
        "secrets" => "secrets",
        other => other,
    }
}

// ---- export ----------------------------------------------------------------------------------------------------------

/// What an export wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    /// The file.
    pub path: String,
    /// Its size, in bytes.
    pub bytes: u64,
    /// The parts in it.
    pub parts: Vec<Part>,
    /// The secrets in it.
    pub secrets: Vec<Secret>,
    /// How many rows of each table, as people read them.
    pub counts: Vec<(String, i64)>,
    /// What to keep in mind: each secret's warning, and anything not there to copy.
    pub warnings: Vec<String>,
}

/// The file's name for an export made at `now` (seconds since 1970), in this computer's own time, as the report's and
/// the self-test's names are (it was UTC, a day or hours off the host's own: the hands-on takeover test, 24 December
/// 2026, found the takeover's archive named by the UTC day).
pub fn file_name(now: i64) -> String {
    let zone = crate::fleet::local_zone();
    let stamp = jiff::Timestamp::from_second(now).map(|t| t.to_zoned_datetime(zone).strftime("%Y-%m-%d-%H%M%S").to_string()).unwrap_or_else(|_| now.to_string());
    format!("huragok-export-{stamp}{ENDING}")
}

/// Where an export goes, as the host named it: a file ending `.db.zst` is that file; anything else is a folder (made if
/// it isn't there), the export's own name in it; nothing named is `default_folder` (the data folder).
pub fn destination(named: &str, default_folder: &Path, now: i64) -> PathBuf {
    let named = named.trim();
    if named.is_empty() {
        return default_folder.join(file_name(now));
    }
    let path = PathBuf::from(named);
    if path.is_file() || named.to_lowercase().ends_with(ENDING) { path } else { path.join(file_name(now)) }
}

/// A short id: who made what, when (never a secret).
fn short_id(seed: &str) -> String {
    let mut hasher = sha1_smol::Sha1::new();
    hasher.update(seed.as_bytes());
    hasher.update(format!("{:?}{}", std::time::Instant::now(), std::process::id()).as_bytes());
    hasher.digest().to_string()[..16].to_owned()
}

/// This Huragok's own id (`meta.install_id`), made the first time it's asked for.
pub fn install_id(conn: &Connection) -> rusqlite::Result<String> {
    if let Some(id) = conn.query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get::<_, String>(0)).optional()? {
        return Ok(id);
    }
    let id = short_id("install");
    conn.execute("INSERT INTO meta (key, value) VALUES ('install_id', ?1) ON CONFLICT (key) DO NOTHING", params![id])?;
    conn.query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get(0))
}

fn columns(conn: &Connection, schema: &str, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(&format!("PRAGMA {schema}.table_info(\"{table}\")"))?;
    statement.query_map([], |r| r.get::<_, String>(1))?.collect()
}

/// The columns both have, quoted for SQL.
fn shared(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let theirs: HashSet<String> = columns(conn, "src", table)?.into_iter().collect();
    Ok(columns(conn, "main", table)?.into_iter().filter(|c| theirs.contains(c)).collect())
}

fn quoted(columns: &[String]) -> String {
    columns.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ")
}

/// Which columns of each table name which table: (column, the table it names), from the schema itself.
fn references(conn: &Connection, schema: &str) -> rusqlite::Result<HashMap<String, Vec<(String, String)>>> {
    let tables: Vec<String> = conn
        .prepare(&format!("SELECT name FROM {schema}.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = HashMap::new();
    for table in tables {
        let mut statement = conn.prepare(&format!("PRAGMA {schema}.foreign_key_list(\"{table}\")"))?;
        let refs: Vec<(String, String)> = statement.query_map([], |r| Ok((r.get::<_, String>(3)?, r.get::<_, String>(2)?)))?.collect::<rusqlite::Result<_>>()?;
        out.insert(table, refs);
    }
    Ok(out)
}

fn schema_version(conn: &Connection, schema: &str) -> u32 {
    conn.query_row(&format!("SELECT value FROM {schema}.meta WHERE key = 'schema_version'"), [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// Writes an export of `database` (this Huragok's, which may be in use: it's only read) to `to`: only the `parts` and
/// `secrets` picked. Never over a file that's there.
pub fn export(database: &Path, parts: &[Part], secrets: &[Secret], to: &Path, now: i64) -> Result<Exported, String> {
    if parts.is_empty() && secrets.is_empty() {
        return Err("nothing was picked: name a part at least (players, moderation, ranks, discord, stats, settings)".into());
    }
    if !database.is_file() {
        return Err(format!("there's no database at {} to export", database.display()));
    }
    if to.exists() {
        return Err(format!("{} is there already: give another name", to.display()));
    }
    let folder = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(|e| format!("couldn't make {} ({e})", folder.display()))?;
    let making = folder.join(format!(".{}.making", to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let _ = std::fs::remove_file(&making);
    // Only the host's to read from the first byte (Linux and macOS), as the squeezed file is: it may hold secrets (its
    // journal takes its mode)
    let made = crate::places::create_private(&making).map(drop).map_err(|e| format!("couldn't make the export ({e})"));
    let result = made.and_then(|()| build(database, parts, secrets, &making, now)).and_then(|(counts, warnings)| {
        squeeze(&making, to)?;
        Ok((counts, warnings))
    });
    let _ = std::fs::remove_file(&making);
    for ending in ["-wal", "-shm", "-journal"] {
        let _ = std::fs::remove_file(format!("{}{ending}", making.display()));
    }
    let (counts, warnings) = result?;
    let mut parts = parts.to_vec();
    parts.sort();
    parts.dedup();
    let mut secrets = secrets.to_vec();
    secrets.sort();
    secrets.dedup();
    let bytes = std::fs::metadata(to).map(|m| m.len()).unwrap_or(0);
    Ok(Exported { path: to.display().to_string(), bytes, parts, secrets, counts, warnings })
}

type Built = (Vec<(String, i64)>, Vec<String>);

/// The export's database, made at `making`.
fn build(database: &Path, parts: &[Part], secrets: &[Secret], making: &Path, now: i64) -> Result<Built, String> {
    let db = Db::open(making).map_err(|e| format!("couldn't make the export ({e})"))?;
    let conn = db.conn();
    let failed = |e: rusqlite::Error| format!("couldn't copy it ({e})");
    conn.pragma_update(None, "journal_mode", "DELETE").map_err(failed)?;
    let uri = format!("file:{}?mode=ro", uri_path(database));
    conn.execute("ATTACH DATABASE ?1 AS src", params![uri]).map_err(|e| format!("couldn't read {} ({e})", database.display()))?;
    let theirs = schema_version(conn, "src");
    if theirs > db::SCHEMA_VERSION {
        return Err(format!("the database is from a newer Huragok (schema {theirs}; this one knows up to {}): export with that one", db::SCHEMA_VERSION));
    }
    let from = conn.query_row("SELECT value FROM src.meta WHERE key = 'install_id'", [], |r| r.get::<_, String>(0)).optional().map_err(failed)?.unwrap_or_default();
    let tx = conn.unchecked_transaction().map_err(failed)?;
    let chosen: Vec<&Spec> = TABLES.iter().filter(|s| parts.contains(&s.part)).collect();
    let refs = references(conn, "main").map_err(failed)?;
    // The players and servers the parts name, as who they are; every player and all of theirs with `players`
    let mut player_ids: Vec<String> = Vec::new();
    let mut server_ids: Vec<String> = Vec::new();
    for spec in &chosen {
        let filter = spec.rows.map(|r| format!(" WHERE {r}")).unwrap_or_default();
        for (column, parent) in refs.get(spec.name).into_iter().flatten() {
            let pick = format!("SELECT \"{column}\" FROM src.\"{}\"{filter}", spec.name);
            match parent.as_str() {
                "players" => player_ids.push(pick),
                "servers" => server_ids.push(pick),
                _ => {}
            }
        }
        if spec.name == "event_rules" {
            // The servers a rule's blocks name, beside those of its scope
            server_ids.push("SELECT j.value FROM src.event_rules r, json_tree(r.conditions) j WHERE j.key = 'server' AND j.type = 'integer'".to_owned());
            server_ids.push("SELECT j.value FROM src.event_rules r, json_tree(r.steps) j WHERE j.key = 'to' AND j.type = 'integer'".to_owned());
            server_ids.push("SELECT j.value FROM src.event_rules r, json_tree(r.otherwise) j WHERE j.key = 'to' AND j.type = 'integer'".to_owned());
        }
        if matches!(spec.name, "rule_marks" | "rule_counters") {
            server_ids.push(format!("SELECT server FROM src.{} WHERE server != 0", spec.name));
        }
        if spec.name == "settings" {
            server_ids.push(format!("SELECT CAST(substr(scope, 8) AS INTEGER) FROM src.settings WHERE scope LIKE 'server:%'{}", spec.rows.map(|r| format!(" AND ({r})")).unwrap_or_default()));
        }
    }
    if parts.contains(&Part::Players) {
        let cols = quoted(&shared(conn, "players").map_err(failed)?);
        conn.execute(&format!("INSERT INTO main.players ({cols}) SELECT {cols} FROM src.players"), []).map_err(failed)?;
    }
    if !player_ids.is_empty() {
        conn.execute(
            &format!(
                "INSERT OR IGNORE INTO main.players (id, player_id, first_seen, last_seen, name)
                 SELECT id, player_id, first_seen, last_seen, name FROM src.players WHERE id IN ({})",
                player_ids.join(" UNION ")
            ),
            [],
        )
        .map_err(failed)?;
    }
    if !server_ids.is_empty() {
        let cols = quoted(&shared(conn, "servers").map_err(failed)?);
        conn.execute(&format!("INSERT INTO main.servers ({cols}) SELECT {cols} FROM src.servers WHERE id IN ({})", server_ids.join(" UNION ")), []).map_err(failed)?;
    }
    for spec in &chosen {
        let cols = quoted(&shared(conn, spec.name).map_err(failed)?);
        let filter = spec.rows.map(|r| format!(" WHERE {r}")).unwrap_or_default();
        conn.execute(&format!("INSERT INTO main.\"{0}\" ({cols}) SELECT {cols} FROM src.\"{0}\"{filter}", spec.name), []).map_err(failed)?;
    }
    let mut warnings = Vec::new();
    for secret in secrets {
        let copied = conn.execute(&format!("INSERT INTO main.secrets (name, value, set_at) SELECT name, value, set_at FROM src.secrets WHERE {}", secret.rows()), []).map_err(failed)?;
        if copied == 0 {
            warnings.push(format!("{} wasn't copied: this Huragok has none", secret.said()));
        } else {
            warnings.push(format!("It holds {}: {}.", secret.said(), secret.warning()));
        }
    }
    let words = |list: Vec<&str>| serde_json::to_string(&list).unwrap_or_default();
    let mut parts_kept: Vec<Part> = parts.to_vec();
    parts_kept.sort();
    parts_kept.dedup();
    let mut secrets_kept: Vec<Secret> = secrets.to_vec();
    secrets_kept.sort();
    secrets_kept.dedup();
    let meta = [
        ("export_format", FORMAT.to_string()),
        ("export_id", short_id(&format!("{from}{now}"))),
        ("export_from", from),
        ("export_version", env!("CARGO_PKG_VERSION").to_owned()),
        ("export_made", now.to_string()),
        ("export_parts", words(parts_kept.iter().map(|p| p.word()).collect())),
        ("export_secrets", words(secrets_kept.iter().map(|s| s.word()).collect())),
    ];
    for (key, value) in meta {
        conn.execute("INSERT INTO main.meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", params![key, value]).map_err(failed)?;
    }
    tx.commit().map_err(failed)?;
    conn.execute("DETACH DATABASE src", []).map_err(failed)?;
    let mut counts = Vec::new();
    let mut listed: Vec<&str> = vec!["players", "servers"];
    listed.extend(chosen.iter().map(|s| s.name));
    listed.dedup();
    for table in listed {
        let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM main.\"{table}\""), [], |r| r.get(0)).map_err(failed)?;
        if count > 0 && !counts.iter().any(|(name, _)| name == said_table(table)) {
            counts.push((said_table(table).to_owned(), count));
        }
    }
    conn.execute_batch("VACUUM").map_err(failed)?;
    Ok((counts, warnings))
}

/// A path as an SQLite URI's (forward slashes, a drive's letter after one, `?` and `#` and `%` escaped).
fn uri_path(path: &Path) -> String {
    let plain = crate::places::plain(path).to_string_lossy().replace('\\', "/");
    let escaped = plain.replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    if escaped.starts_with('/') { escaped } else { format!("/{escaped}") }
}

/// `from` squeezed into `to` (written beside it first, then renamed, so a half-written file is never taken for one).
fn squeeze(from: &Path, to: &Path) -> Result<(), String> {
    let part = PathBuf::from(format!("{}.part", to.display()));
    let written = (|| -> std::io::Result<()> {
        let mut input = std::fs::File::open(from)?;
        let output = crate::places::create_private(&part)?;
        let mut encoder = zstd::Encoder::new(output, LEVEL)?;
        std::io::copy(&mut input, &mut encoder)?;
        encoder.finish()?.sync_all()
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(&part);
        return Err(format!("couldn't write {} ({error})", to.display()));
    }
    std::fs::rename(&part, to).map_err(|e| format!("couldn't write {} ({e})", to.display()))
}

// ---- reading one ---------------------------------------------------------------------------------------------------

/// What an export says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    /// Its id.
    pub id: String,
    /// The install it came from (empty: one that never said).
    pub from: String,
    /// The Huragok version that made it.
    pub version: String,
    /// When, seconds since 1970.
    pub made: i64,
    /// The parts in it.
    pub parts: Vec<Part>,
    /// The secrets in it.
    pub secrets: Vec<Secret>,
}

/// An export unpacked into `work` (a database file of Huragok's own schema, brought up to this version's): what it is.
pub fn unpack(file: &Path, work: &Path) -> Result<About, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(file).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| format!("couldn't read {} ({e})", file.display()))?;
    if !bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Err(format!("{} isn't a Huragok export (one is a .db.zst file `huragok export` wrote)", file.display()));
    }
    let unpacked = (|| -> std::io::Result<()> {
        let mut decoder = zstd::Decoder::new(bytes.as_slice())?;
        let mut out = std::fs::File::create(work)?;
        std::io::copy(&mut decoder, &mut out)?;
        out.flush()
    })();
    if let Err(error) = unpacked {
        return Err(format!("{} is damaged: it doesn't unpack ({error})", file.display()));
    }
    let db = match Db::open(work) {
        Ok(db) => db,
        Err(db::Error::Newer { found, known, .. }) => {
            return Err(format!("{} is from a newer Huragok than this one (schema {found}; this one knows up to {known}): update this one first", file.display()));
        }
        Err(error) => return Err(format!("{} is damaged: {error}", file.display())),
    };
    let conn = db.conn();
    let _ = conn.pragma_update(None, "journal_mode", "DELETE");
    let meta = |key: &str| conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get::<_, String>(0)).optional().ok().flatten();
    let Some(format) = meta("export_format") else {
        return Err(format!("{} isn't a Huragok export: it doesn't say it is one", file.display()));
    };
    if format.parse::<u32>().map_or(true, |f| f > FORMAT) {
        return Err(format!("{} is from a newer Huragok than this one (its format is {format}; this one reads {FORMAT}): update this one first", file.display()));
    }
    let list = |key: &str| -> Vec<String> { meta(key).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default() };
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap_or_default();
    if check != "ok" {
        return Err(format!("{} is damaged: {check}", file.display()));
    }
    Ok(About {
        id: meta("export_id").unwrap_or_default(),
        from: meta("export_from").unwrap_or_default(),
        version: meta("export_version").unwrap_or_default(),
        made: meta("export_made").and_then(|m| m.parse().ok()).unwrap_or(0),
        parts: list("export_parts").iter().filter_map(|p| Part::parse(p)).collect(),
        secrets: list("export_secrets").iter().filter_map(|s| Secret::parse(s)).collect(),
    })
}

// ---- import ----------------------------------------------------------------------------------------------------------

/// What one table's rows did (or would do).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    /// The table, as people read it.
    pub table: String,
    /// Added.
    pub added: u64,
    /// Here already (the same), so not added again.
    pub here: u64,
    /// In both, put together (a player's visits, a head-to-head's kills, a rank raised…).
    pub combined: u64,
    /// This Huragok's own moved up a number, for the export's to keep theirs.
    pub moved: u64,
    /// This Huragok's own kept over the export's (a setting, a word rule of the same name…).
    pub kept: u64,
    /// Left out: what it named isn't in the export.
    pub left_out: u64,
}

/// What an import did, or with `--check` would do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    /// The export.
    pub about: About,
    /// Done (`false`: only looked at, or refused).
    pub applied: bool,
    /// Each table's.
    pub counts: Vec<Count>,
    /// The faculty and the host it gives (D24: the extra confirm asked for them), one line each.
    pub gives: Vec<String>,
    /// What to know: settings and secrets kept as this Huragok's own, posts taken over.
    pub notes: Vec<String>,
    /// Why Discord's part is refused here (D26: only into a fresh Huragok), when it is: nothing is imported unless
    /// it's left out, or the host says yes twice.
    #[serde(default)]
    pub discord_refused: Option<String>,
}

impl Imported {
    /// The whole of it, as lines: what came (or would), and what to know.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for count in &self.counts {
            let mut said = Vec::new();
            if count.added > 0 {
                said.push(format!("{} added", count.added));
            }
            if count.combined > 0 {
                said.push(format!("{} put together with this Huragok's", count.combined));
            }
            if count.here > 0 {
                said.push(format!("{} here already", count.here));
            }
            if count.kept > 0 {
                said.push(format!("{} kept as this Huragok's own", count.kept));
            }
            if count.moved > 0 {
                said.push(format!("{} of this Huragok's own moved up a number", count.moved));
            }
            if count.left_out > 0 {
                said.push(format!("{} left out (what they named isn't in it)", count.left_out));
            }
            if !said.is_empty() {
                lines.push(format!("{}: {}", count.table, said.join(", ")));
            }
        }
        if lines.is_empty() {
            lines.push("Nothing new: everything in it is here already.".into());
        }
        for give in &self.gives {
            lines.push(format!("Gives {give}"));
        }
        lines.extend(self.notes.iter().cloned());
        lines
    }
}

/// What the host said to an import beyond looking: the extra confirms, and the parts to take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Consent {
    /// Yes to the extra confirm an import that gives faculty or the host asks (D24).
    pub sure: bool,
    /// Yes, twice, to Discord's part coming into a Huragok that has Discord tickets of its own (D26).
    pub discord_anyway: bool,
    /// Only these of the export's parts (none: every one in it).
    pub parts: Vec<Part>,
}

/// Imports the export at `file` into `conn` (the service's own connection: the one writer), unpacking it in `work`
/// (a folder of the data folder's). With `check`, only says what would change. Giving faculty or the host takes `sure`
/// (D24): without it, what it would give is said and nothing is changed.
pub fn import(conn: &Connection, file: &Path, work: &Path, check: bool, sure: bool, now: i64) -> Result<Imported, String> {
    import_with(conn, file, work, check, &Consent { sure, ..Consent::default() }, now)
}

/// [`import`], with everything the host said ([`Consent`]): Discord's part into a Huragok that has tickets of its own
/// only with `discord_anyway` (D26), and only the parts named when some are.
pub fn import_with(conn: &Connection, file: &Path, work: &Path, check: bool, consent: &Consent, now: i64) -> Result<Imported, String> {
    std::fs::create_dir_all(work).map_err(|e| format!("couldn't make {} ({e})", work.display()))?;
    let unpacked = work.join(format!("import-{}-{}.db", std::process::id(), short_id("import")));
    let result = (|| {
        let mut about = unpack(file, &unpacked)?;
        if !consent.parts.is_empty() {
            let missing: Vec<&str> = consent.parts.iter().filter(|p| !about.parts.contains(p)).map(|p| p.word()).collect();
            if !missing.is_empty() {
                let has: Vec<&str> = about.parts.iter().map(|p| p.word()).collect();
                return Err(format!("That export doesn't hold {}: it has {}.", missing.join(", "), has.join(", ")));
            }
            about.parts.retain(|part| consent.parts.contains(part));
        }
        let earlier = imports(conn);
        if !about.id.is_empty() && earlier.iter().any(|e| e.get("id").and_then(serde_json::Value::as_str) == Some(about.id.as_str())) {
            return Err("That export was imported here already: importing it again would count it twice.".to_owned());
        }
        if about.parts.contains(&Part::Stats)
            && !about.from.is_empty()
            && earlier.iter().any(|e| {
                e.get("from").and_then(serde_json::Value::as_str) == Some(about.from.as_str())
                    && e.get("parts").and_then(serde_json::Value::as_array).is_some_and(|p| p.iter().any(|p| p == "stats"))
            })
        {
            return Err("This Huragok has that install's stats already, from an earlier export: importing them again would count their head-to-heads twice. Export it again without stats.".to_owned());
        }
        conn.execute("ATTACH DATABASE ?1 AS src", params![unpacked.display().to_string()]).map_err(|e| format!("couldn't read the export ({e})"))?;
        let merged = merge(conn, &about, check, consent, now).map(|(imported, _)| imported);
        let _ = conn.execute("DETACH DATABASE src", []);
        merged
    })();
    let _ = std::fs::remove_file(&unpacked);
    for ending in ["-wal", "-shm", "-journal"] {
        let _ = std::fs::remove_file(format!("{}{ending}", unpacked.display()));
    }
    result
}

/// Every export imported here, oldest first (`meta.imports`: their id, the install they came from, their parts, when).
pub fn imports(conn: &Connection) -> Vec<serde_json::Value> {
    conn.query_row("SELECT value FROM meta WHERE key = 'imports'", [], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// Why Discord's part doesn't come into this Huragok (D26: only into a fresh one), or `None` when it may.
/// This Huragok's own Discord tickets: any, and Discord's part of an export or a merge needs a second yes (D26).
fn own_tickets(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM main.tickets", [], |r| r.get(0))
}

fn discord_refused(conn: &Connection, about: &About) -> rusqlite::Result<Option<String>> {
    if !about.parts.contains(&Part::Discord) {
        return Ok(None);
    }
    let tickets = own_tickets(conn)?;
    if tickets == 0 {
        return Ok(None);
    }
    let some = if tickets == 1 { "a Discord ticket".to_owned() } else { format!("{tickets} Discord tickets") };
    Ok(Some(format!(
        "Discord's part (its setup and records) comes only into a fresh Huragok, and this one has {some} of its own: two \
         bots' tickets and cards would be mixed under one bot. Import the rest without it, or bring it in anyway only if \
         you're sure"
    )))
}

/// What a whole database merged into this one did (the takeover's merge, D49): the import's counts and notes, and
/// which of this Huragok's servers each of the database's is now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// What came, as an import says it.
    pub imported: Imported,
    /// The database's server ids -> this Huragok's.
    pub servers: HashMap<i64, i64>,
    /// It was merged here before (a takeover run again after a kill): nothing new came this time.
    pub before: bool,
}

/// Merges a whole Huragok database of this schema (the takeover's last export from the Python version, D49) into this
/// one, the way an import does: additive, every part and every secret by the import's rules (this Huragok's own
/// settings and secrets stay its own; numbered rows keep their numbers; players and servers put together). Discord's
/// part comes into a Huragok with Discord tickets of its own only with `discord_anyway` (the host's second yes, D26's
/// pattern; decided 2026-12-03): otherwise it's left out, said in a note. Known by `id` in `meta.imports`, so a
/// second run after a kill brings nothing twice (it reads the server map again).
pub fn merge_whole(conn: &Connection, database: &Path, id: &str, from: &str, made: i64, now: i64, discord_anyway: bool) -> Result<Merged, String> {
    conn.execute("ATTACH DATABASE ?1 AS src", params![database.display().to_string()]).map_err(|e| format!("couldn't read the export ({e})"))?;
    let result = (|| {
        let mut about = About { id: id.to_owned(), from: from.to_owned(), version: String::new(), made, parts: Part::ALL.to_vec(), secrets: Secret::ALL.to_vec() };
        let mut notes = Vec::new();
        let tickets = own_tickets(conn).map_err(|e| format!("couldn't read this Huragok's tickets ({e})"))?;
        if tickets > 0 {
            let some = if tickets == 1 { "a Discord ticket".to_owned() } else { format!("{tickets} Discord tickets") };
            if discord_anyway {
                notes.push(format!(
                    "Brought in after a second yes: the Python bot's Discord records, beside this Huragok's own ({some}) under \
                     one bot. The export's tickets keep their numbers, so this Huragok's own on those numbers moved up."
                ));
            } else {
                about.parts.retain(|part| *part != Part::Discord);
                notes.push(format!(
                    "Left out of the merge: the Python bot's Discord records (its tickets, reports, appeals, links and setup), as \
                     this Huragok has {some} of its own and two bots' tickets would be mixed under one bot. They're in the \
                     Python Huragok's export, kept beside the database."
                ));
            }
        }
        let before = imports(conn).iter().any(|e| e.get("id").and_then(serde_json::Value::as_str) == Some(id));
        let consent = Consent { sure: true, discord_anyway, parts: Vec::new() };
        let (mut imported, servers) = merge(conn, &about, before, &consent, now)?;
        imported.notes.extend(notes);
        Ok(Merged { imported, servers, before })
    })();
    let _ = conn.execute("DETACH DATABASE src", []);
    result
}

fn merge(conn: &Connection, about: &About, check: bool, consent: &Consent, now: i64) -> Result<(Imported, HashMap<i64, i64>), String> {
    let failed = |e: rusqlite::Error| format!("couldn't import it ({e}): nothing was changed");
    let sure = consent.sure;
    let refused = if consent.discord_anyway { None } else { discord_refused(conn, about).map_err(failed)? };
    let tx = conn.unchecked_transaction().map_err(failed)?;
    conn.execute("PRAGMA defer_foreign_keys = ON", []).map_err(failed)?;
    let mut merger = Merger {
        conn,
        now,
        maps: HashMap::new(),
        counts: BTreeMap::new(),
        order: Vec::new(),
        gives: Vec::new(),
        notes: Vec::new(),
        new_rules: HashSet::new(),
        referrers: HashMap::new(),
        references: references(conn, "main").map_err(failed)?,
    };
    merger.referrers = referrers(conn).map_err(failed)?;
    merger.players().map_err(failed)?;
    merger.servers().map_err(failed)?;
    let mut done: HashSet<(&str, Option<&str>)> = HashSet::new();
    for spec in TABLES {
        if !about.parts.contains(&spec.part) || !done.insert((spec.name, spec.rows)) {
            continue;
        }
        merger.table(spec).map_err(failed)?;
    }
    merger.secrets().map_err(failed)?;
    // AUTOINCREMENT's counter past every ticket number now in use
    conn.execute("UPDATE sqlite_sequence SET seq = (SELECT COALESCE(MAX(id), 0) FROM tickets) WHERE name = 'tickets'", []).map_err(failed)?;
    let mut imported = Imported {
        about: about.clone(),
        applied: false,
        counts: Vec::new(),
        gives: merger.gives.clone(),
        notes: merger.notes.clone(),
        discord_refused: refused.clone(),
    };
    imported.counts = merger.order.iter().filter_map(|t| merger.counts.get(t)).cloned().collect();
    let servers = merger.maps.get("servers").cloned().unwrap_or_default();
    if check || refused.is_some() || (!imported.gives.is_empty() && !sure) {
        drop(tx); // taken back: written nowhere
        if let Some(why) = &refused {
            let what = if check { "It would be refused" } else { "Nothing was imported" };
            imported.notes.insert(0, format!("{what}: {why}."));
        } else if !check {
            imported.notes.insert(0, "Nothing was imported: it gives faculty or the host, and that asks for a confirm first (say yes in the window, or add --yes).".into());
        }
        return Ok((imported, servers));
    }
    let mut list = imports(conn);
    list.push(serde_json::json!({"id": about.id, "from": about.from, "version": about.version, "made": about.made, "parts": about.parts.iter().map(|p| p.word()).collect::<Vec<_>>(), "imported": now}));
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('imports', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![serde_json::Value::Array(list).to_string()],
    )
    .map_err(failed)?;
    let broken: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).map_err(failed)?;
    if broken > 0 {
        return Err(format!("couldn't import it: {broken} rows would name something that isn't there. Nothing was changed"));
    }
    tx.commit().map_err(failed)?;
    imported.applied = true;
    Ok((imported, servers))
}

/// For each table, who names its rows: (table, column).
fn referrers(conn: &Connection) -> rusqlite::Result<HashMap<String, Vec<(String, String)>>> {
    let mut out: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (child, refs) in references(conn, "main")? {
        for (column, parent) in refs {
            out.entry(parent).or_default().push((child.clone(), column));
        }
    }
    Ok(out)
}

/// A value as a key's part.
fn key_part(value: &Value) -> String {
    match value {
        Value::Null => "\u{0}null".into(),
        Value::Integer(n) => format!("i{n}"),
        Value::Real(f) => format!("r{f}"),
        Value::Text(t) => format!("t{t}"),
        Value::Blob(b) => format!("b{}", b.len()),
    }
}

struct Merger<'c> {
    conn: &'c Connection,
    now: i64,
    /// For each table with ids, the export's id -> this Huragok's.
    maps: HashMap<String, HashMap<i64, i64>>,
    counts: BTreeMap<String, Count>,
    order: Vec<String>,
    gives: Vec<String>,
    notes: Vec<String>,
    /// Word rules that came in new (their steps come with them).
    new_rules: HashSet<i64>,
    referrers: HashMap<String, Vec<(String, String)>>,
    /// Each table's references (column, the table it names), read once from the schema, not per row (decided
    /// 22 December 2026: an import runs on the fleet's own thread, so it's made quicker).
    references: HashMap<String, Vec<(String, String)>>,
}

impl Merger<'_> {
    fn count(&mut self, table: &str) -> &mut Count {
        let said = said_table(table);
        if !self.counts.contains_key(said) {
            self.order.push(said.to_owned());
            self.counts.insert(said.to_owned(), Count { table: said.to_owned(), ..Count::default() });
        }
        // Looked up by its name, nothing made for each row (decided 22 December 2026: an import is made quicker)
        self.counts.get_mut(said).expect("a count is made above when there was none")
    }

    /// A row's references put right for here: `None` when one names something that isn't in the export.
    fn mapped(&self, table: &str, columns: &[String], mut row: Vec<Value>) -> Option<Vec<Value>> {
        for (column, parent) in self.references.get(table).map(Vec::as_slice).unwrap_or_default() {
            let Some(at) = columns.iter().position(|c| c == column) else { continue };
            if let Value::Integer(n) = row[at] {
                let to = self.maps.get(parent).and_then(|m| m.get(&n))?;
                row[at] = Value::Integer(*to);
            }
        }
        // A server's own settings follow it
        if table == "settings"
            && let Some(at) = columns.iter().position(|c| c == "scope")
            && let Value::Text(scope) = &row[at]
            && let Some(id) = scope.strip_prefix("server:").and_then(|n| n.parse::<i64>().ok())
        {
            let to = self.maps.get("servers").and_then(|m| m.get(&id))?;
            row[at] = Value::Text(format!("server:{to}"));
        }
        // The servers an event rule's blocks name follow it: a condition's `server` (within `not` and `any_of` too), a
        // step's `to` that names one (OTHERWISE's too)
        if table == "event_rules" {
            let servers = self.maps.get("servers");
            for (column, key) in [("conditions", "server"), ("steps", "to"), ("otherwise", "to")] {
                let Some(at) = columns.iter().position(|c| c == column) else { continue };
                let Value::Text(text) = &row[at] else { continue };
                let Ok(mut blocks) = serde_json::from_str::<serde_json::Value>(text) else { continue };
                if !follow_servers(&mut blocks, key, servers) {
                    return None;
                }
                row[at] = Value::Text(blocks.to_string());
            }
        }
        // A mark or a counter made for one server follows it (0: every server, or none); the rule that made a mark too
        if matches!(table, "rule_marks" | "rule_counters") {
            if let Some(at) = columns.iter().position(|c| c == "server")
                && let Value::Integer(id) = row[at]
                && id != 0
            {
                row[at] = Value::Integer(*self.maps.get("servers").and_then(|m| m.get(&id))?);
            }
            if let Some(at) = columns.iter().position(|c| c == "rule")
                && let Value::Integer(id) = row[at]
            {
                row[at] = self.maps.get("event_rules").and_then(|m| m.get(&id)).map_or(Value::Null, |to| Value::Integer(*to));
            }
        }
        Some(row)
    }

    fn rows(&self, table: &str, columns: &[String], filter: Option<&str>) -> rusqlite::Result<Vec<Vec<Value>>> {
        let filter = filter.map(|f| format!(" WHERE {f}")).unwrap_or_default();
        let mut statement = self.conn.prepare(&format!("SELECT {} FROM src.\"{table}\"{filter}", quoted(columns)))?;
        let width = columns.len();
        statement.query_map([], |r| (0..width).map(|i| r.get::<_, Value>(i)).collect::<rusqlite::Result<Vec<Value>>>())?.collect()
    }

    fn insert(&self, table: &str, columns: &[String], row: &[Value], or: &str) -> rusqlite::Result<usize> {
        let marks = (1..=columns.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let sql = format!("INSERT {or} INTO main.\"{table}\" ({}) VALUES ({marks})", quoted(columns));
        self.conn.prepare_cached(&sql)?.execute(params_from_iter(row.iter()))
    }

    /// Players, put together by their player ID.
    fn players(&mut self) -> rusqlite::Result<()> {
        let columns = shared(self.conn, "players")?;
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(id_at), Some(pid_at)) = (at("id"), at("player_id")) else { return Ok(()) };
        let mut map = HashMap::new();
        for row in self.rows("players", &columns, None)? {
            let Value::Integer(theirs) = row[id_at] else { continue };
            let Value::Text(player_id) = &row[pid_at] else { continue };
            let player_id = player_id.to_lowercase();
            let get = |name: &str| at(name).map(|i| row[i].clone()).unwrap_or(Value::Null);
            let int = |v: Value| if let Value::Integer(n) = v { n } else { 0 };
            let here: Option<(i64, i64, i64, String, i64)> = self
                .conn
                .prepare_cached("SELECT id, first_seen, last_seen, name, visits FROM main.players WHERE player_id = ?1")?
                .query_row(params![player_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
                .optional()?;
            match here {
                Some((ours, first, last, name, visits)) => {
                    let (their_first, their_last) = (int(get("first_seen")), int(get("last_seen")));
                    let newer = their_last > last;
                    let their_name = if let Value::Text(n) = get("name") { n } else { String::new() };
                    let name = if newer && !their_name.is_empty() { their_name } else { name };
                    self.conn.prepare_cached("UPDATE main.players SET first_seen = ?2, last_seen = ?3, name = ?4, visits = ?5 WHERE id = ?1")?.execute(
                        params![ours, first.min(their_first), last.max(their_last), name, visits + int(get("visits"))],
                    )?;
                    map.insert(theirs, ours);
                    self.count("players").combined += 1;
                }
                None => {
                    let cols: Vec<String> = columns.iter().filter(|c| *c != "id").cloned().collect();
                    let values: Vec<Value> = columns.iter().zip(&row).filter(|(c, _)| *c != "id").map(|(c, v)| if c == "player_id" { Value::Text(player_id.clone()) } else { v.clone() }).collect();
                    self.insert("players", &cols, &values, "")?;
                    map.insert(theirs, self.conn.last_insert_rowid());
                    self.count("players").added += 1;
                }
            }
        }
        self.maps.insert("players".into(), map);
        Ok(())
    }

    /// Servers, by their stats key and slug (E1), else their folder and slug; one not here comes as gone.
    fn servers(&mut self) -> rusqlite::Result<()> {
        let columns = shared(self.conn, "servers")?;
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(id_at), Some(key_at), Some(slug_at), Some(folder_at)) = (at("id"), at("stats_key"), at("slug"), at("folder")) else { return Ok(()) };
        let mut map = HashMap::new();
        for row in self.rows("servers", &columns, None)? {
            let Value::Integer(theirs) = row[id_at] else { continue };
            let text = |v: &Value| if let Value::Text(t) = v { Some(t.clone()) } else { None };
            let (key, slug, folder) = (text(&row[key_at]), text(&row[slug_at]).unwrap_or_default(), text(&row[folder_at]).unwrap_or_default());
            let by_key: Option<i64> = match &key {
                Some(key) => self.conn.query_row("SELECT id FROM main.servers WHERE stats_key = ?1 AND slug = ?2", params![key, slug], |r| r.get(0)).optional()?,
                None => None,
            };
            let found = match by_key {
                Some(id) => Some(id),
                None => {
                    let mut statement = self.conn.prepare("SELECT id, folder, stats_key FROM main.servers WHERE slug = ?1")?;
                    let rows: Vec<(i64, String, Option<String>)> = statement.query_map(params![slug], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
                    rows.into_iter()
                        .find(|(_, here, here_key)| crate::places::same_place(Path::new(here), Path::new(&folder)) && (here_key.is_none() || key.is_none() || *here_key == key))
                        .map(|(id, _, _)| id)
                }
            };
            match found {
                Some(ours) => {
                    map.insert(theirs, ours);
                    self.count("servers").here += 1;
                }
                None => {
                    let cols: Vec<String> = columns.iter().filter(|c| *c != "id").cloned().collect();
                    let now = self.now;
                    let values: Vec<Value> = columns
                        .iter()
                        .zip(&row)
                        .filter(|(c, _)| *c != "id")
                        .map(|(c, v)| if c == "gone" && *v == Value::Null { Value::Integer(now) } else { v.clone() })
                        .collect();
                    self.insert("servers", &cols, &values, "")?;
                    map.insert(theirs, self.conn.last_insert_rowid());
                    self.count("servers").added += 1;
                }
            }
        }
        self.maps.insert("servers".into(), map);
        Ok(())
    }

    fn table(&mut self, spec: &Spec) -> rusqlite::Result<()> {
        let columns = shared(self.conn, spec.name)?;
        if columns.is_empty() {
            return Ok(());
        }
        match spec.how {
            How::Numbered(key) => self.numbered(spec, &columns, key),
            How::Kept => self.kept(spec, &columns),
            How::Seen => self.seen(spec, &columns),
            How::Whole => self.whole(spec, &columns),
            How::Steps => self.steps(spec, &columns),
            How::Ranks => self.ranks(&columns),
            How::Settings => self.settings(spec, &columns),
            How::Versus => self.versus(&columns),
            How::Official => self.official(&columns),
            How::Posts => self.posts(&columns),
            How::Art => self.art(spec, &columns),
        }
    }

    /// The window's pictures and sounds (L1): a slot this Huragok has filled stays its own (said), the same file is
    /// here already, and one the store wouldn't take now (`art::takes`: a slot it doesn't know, of another kind, a
    /// sound not in WAV) is left out.
    fn art(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(slot_at), Some(bytes_at), Some(sha_at)) = (at("slot"), at("bytes"), at("sha256")) else { return Ok(()) };
        let mut kept = Vec::new();
        for row in self.rows(spec.name, columns, spec.rows)? {
            let (Value::Text(slot), Value::Blob(bytes)) = (&row[slot_at], &row[bytes_at]) else {
                self.count(spec.name).left_out += 1;
                continue;
            };
            if !crate::art::takes(slot, bytes) {
                self.count(spec.name).left_out += 1;
                continue;
            }
            let ours: Option<String> = self.conn.query_row("SELECT sha256 FROM main.art WHERE slot = ?1", [slot], |r| r.get(0)).optional()?;
            match ours {
                None => {
                    self.insert(spec.name, columns, &row, "")?;
                    self.count(spec.name).added += 1;
                }
                Some(ours) if Value::Text(ours.clone()) == row[sha_at] => self.count(spec.name).here += 1,
                Some(_) => {
                    kept.push(slot.clone());
                    self.count(spec.name).kept += 1;
                }
            }
        }
        if !kept.is_empty() {
            self.notes.push(format!("Pictures and sounds this Huragok has loaded stay its own (the export's differ): {}.", kept.join(", ")));
        }
        Ok(())
    }

    /// Numbered rows: theirs keep their numbers; one here already is that one; this Huragok's own on a number wanted
    /// moves up, with everything that names it.
    fn numbered(&mut self, spec: &Spec, columns: &[String], key: &[&str]) -> rusqlite::Result<()> {
        let table = spec.name;
        let Some(id_at) = columns.iter().position(|c| c == "id") else { return Ok(()) };
        let key_at: Vec<usize> = key.iter().filter_map(|k| columns.iter().position(|c| c == k)).collect();
        let key_of = |row: &[Value]| key_at.iter().map(|i| key_part(&row[*i])).collect::<Vec<_>>().join("\u{1}");
        // This Huragok's own, by what they are
        let mut here: HashMap<String, i64> = HashMap::new();
        {
            let mut statement = self.conn.prepare(&format!("SELECT id, {} FROM main.\"{table}\"", quoted(&key.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>())))?;
            let width = key.len();
            let rows = statement.query_map([], |r| {
                let id: i64 = r.get(0)?;
                let parts: Vec<Value> = (1..=width).map(|i| r.get::<_, Value>(i)).collect::<rusqlite::Result<_>>()?;
                Ok((id, parts.iter().map(key_part).collect::<Vec<_>>().join("\u{1}")))
            })?;
            for row in rows {
                let (id, k) = row?;
                here.entry(k).or_insert(id);
            }
        }
        let mut map: HashMap<i64, i64> = HashMap::new();
        let mut coming: Vec<Vec<Value>> = Vec::new();
        for row in self.rows(table, columns, spec.rows)? {
            let Value::Integer(theirs) = row[id_at] else { continue };
            let Some(row) = self.mapped(table, columns, row) else {
                self.count(table).left_out += 1;
                continue;
            };
            match here.get(&key_of(&row)) {
                Some(ours) => {
                    map.insert(theirs, *ours);
                    self.count(table).here += 1;
                }
                None => coming.push(row),
            }
        }
        // At most RULES_MOST event rules: those past it, in the export's order, are left out and said (the writer's
        // limit, which nothing on the way in counted: the audit of 7 December 2026, D10)
        if table == "event_rules" {
            let here: i64 = self.conn.query_row("SELECT count(*) FROM main.event_rules", [], |r| r.get(0))?;
            let room = (vergil::event_rules::RULES_MOST as i64 - here).max(0) as usize;
            if coming.len() > room {
                let over = coming.len() - room;
                coming.truncate(room);
                self.count(table).left_out += over as u64;
                self.notes.push(format!(
                    "{over} event rule(s) were left out: a Huragok keeps {} at most, and this one has {here} (remove some and import again to bring them).",
                    vergil::event_rules::RULES_MOST
                ));
            }
        }
        // This Huragok's own on a number wanted moves up, and what names it with it
        let wanted: HashSet<i64> = coming.iter().filter_map(|r| if let Value::Integer(n) = r[id_at] { Some(n) } else { None }).collect();
        let taken: HashSet<i64> = self.conn.prepare(&format!("SELECT id FROM main.\"{table}\""))?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        // An event rule's runs name it with no reference (they outlive it, 30 days): they're moved with it, and the
        // numbers they name are never given to another rule, here or coming
        let runs: HashSet<i64> = match table {
            "event_rules" => self.conn.prepare("SELECT DISTINCT rule FROM main.event_rule_runs")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
            _ => HashSet::new(),
        };
        let mut clash: Vec<i64> = wanted.intersection(&taken).copied().collect();
        clash.sort_unstable();
        // A rule removed here whose runs are still kept, on a number the export's rule takes: its runs go to a number of
        // their own, so the export's rule doesn't read them as its cooldown and its last runs
        let mut removed: Vec<i64> = wanted.intersection(&runs).filter(|n| !taken.contains(n)).copied().collect();
        removed.sort_unstable();
        if !clash.is_empty() || !removed.is_empty() {
            let mut top = taken.iter().chain(wanted.iter()).chain(runs.iter()).copied().max().unwrap_or(0);
            let named_by = self.referrers.get(table).cloned().unwrap_or_default();
            for number in clash {
                top += 1;
                self.conn.execute(&format!("UPDATE main.\"{table}\" SET id = ?1 WHERE id = ?2"), params![top, number])?;
                for (child, column) in &named_by {
                    self.conn.execute(&format!("UPDATE main.\"{child}\" SET \"{column}\" = ?1 WHERE \"{column}\" = ?2"), params![top, number])?;
                }
                if table == "event_rules" {
                    self.conn.execute("UPDATE main.event_rule_runs SET rule = ?1 WHERE rule = ?2", params![top, number])?;
                }
                for ours in map.values_mut().filter(|ours| **ours == number) {
                    *ours = top;
                }
                self.count(table).moved += 1;
            }
            for number in removed {
                top += 1;
                self.conn.execute("UPDATE main.event_rule_runs SET rule = ?1 WHERE rule = ?2", params![top, number])?;
            }
        }
        for row in coming {
            let Value::Integer(theirs) = row[id_at] else { continue };
            self.insert(table, columns, &row, "")?;
            map.insert(theirs, theirs);
            if table == "word_rules" {
                self.new_rules.insert(theirs);
            }
            self.count(table).added += 1;
        }
        if table == "word_rules" {
            let kept = self.count(table).here;
            if kept > 0 {
                self.notes.push(format!("{kept} word rule(s) of the same name stay this Huragok's own, with their own words and steps; the export's strikes on them count there."));
            }
        }
        self.maps.insert(table.to_owned(), map);
        Ok(())
    }

    /// Their own key: one here already stays as it is.
    fn kept(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        for row in self.rows(spec.name, columns, spec.rows)? {
            let Some(row) = self.mapped(spec.name, columns, row) else {
                self.count(spec.name).left_out += 1;
                continue;
            };
            if self.insert(spec.name, columns, &row, "OR IGNORE")? > 0 {
                self.count(spec.name).added += 1;
            } else {
                self.count(spec.name).here += 1;
            }
        }
        Ok(())
    }

    /// Their own key, put together with one here: first seen the earlier, last seen the later.
    fn seen(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        let key = if spec.name == "player_names" { "name" } else { "ip" };
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(player_at), Some(key_at), Some(first_at), Some(last_at)) = (at("player"), at(key), at("first_seen"), at("last_seen")) else { return Ok(()) };
        for row in self.rows(spec.name, columns, spec.rows)? {
            let Some(row) = self.mapped(spec.name, columns, row) else {
                self.count(spec.name).left_out += 1;
                continue;
            };
            if self.insert(spec.name, columns, &row, "OR IGNORE")? > 0 {
                self.count(spec.name).added += 1;
            } else {
                self.conn
                    .prepare_cached(&format!(
                        "UPDATE main.\"{}\" SET first_seen = MIN(first_seen, ?3), last_seen = MAX(last_seen, ?4) WHERE player = ?1 AND \"{key}\" = ?2",
                        spec.name
                    ))?
                    .execute(params_from_iter([&row[player_at], &row[key_at], &row[first_at], &row[last_at]]))?;
                self.count(spec.name).combined += 1;
            }
        }
        Ok(())
    }

    /// No key: a row exactly like one here isn't added again.
    fn whole(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        let mut here: HashSet<String> = HashSet::new();
        {
            let mut statement = self.conn.prepare(&format!("SELECT {} FROM main.\"{}\"", quoted(columns), spec.name))?;
            let width = columns.len();
            let rows = statement.query_map([], |r| (0..width).map(|i| r.get::<_, Value>(i)).collect::<rusqlite::Result<Vec<Value>>>())?;
            for row in rows {
                here.insert(row?.iter().map(key_part).collect::<Vec<_>>().join("\u{1}"));
            }
        }
        for row in self.rows(spec.name, columns, spec.rows)? {
            let Some(row) = self.mapped(spec.name, columns, row) else {
                self.count(spec.name).left_out += 1;
                continue;
            };
            if here.insert(row.iter().map(key_part).collect::<Vec<_>>().join("\u{1}")) {
                self.insert(spec.name, columns, &row, "")?;
                self.count(spec.name).added += 1;
            } else {
                self.count(spec.name).here += 1;
            }
        }
        Ok(())
    }

    /// A word rule's steps come only with a rule that came in new: one of the same name keeps its own.
    fn steps(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        let Some(rule_at) = columns.iter().position(|c| c == "rule") else { return Ok(()) };
        for row in self.rows(spec.name, columns, spec.rows)? {
            let Some(row) = self.mapped(spec.name, columns, row) else {
                self.count(spec.name).left_out += 1;
                continue;
            };
            let Value::Integer(rule) = row[rule_at] else { continue };
            if !self.new_rules.contains(&rule) {
                self.count(spec.name).kept += 1;
                continue;
            }
            self.insert(spec.name, columns, &row, "OR IGNORE")?;
            self.count(spec.name).added += 1;
        }
        Ok(())
    }

    /// A rank held in both keeps the higher. An admin is kept on `standing` too, as Vergil keeps one, so every
    /// server's admin list has them. Faculty and the host given are said (D24: the extra confirm).
    fn ranks(&mut self, columns: &[String]) -> rusqlite::Result<()> {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(player_at), Some(rank_at)) = (at("player"), at("rank")) else { return Ok(()) };
        for row in self.rows("ranks", columns, None)? {
            let Some(row) = self.mapped("ranks", columns, row) else {
                self.count("ranks").left_out += 1;
                continue;
            };
            let (Value::Integer(player), Value::Text(word)) = (&row[player_at], &row[rank_at]) else { continue };
            let Some(theirs) = Rank::parse(word) else { continue };
            let ours: Option<String> = self.conn.query_row("SELECT rank FROM main.ranks WHERE player = ?1", params![player], |r| r.get(0)).optional()?;
            let ours = ours.as_deref().and_then(Rank::parse);
            match ours {
                Some(ours) if ours >= theirs => {
                    self.count("ranks").here += 1;
                    continue;
                }
                Some(_) => {
                    // The rank, who gave it and when; this Huragok's note on them stays, but for a Discord claim's: the
                    // rank changed, so an unlink gives back nothing it noted (as `Book::set_rank` does; decided 4
                    // December 2026)
                    let changed: Vec<usize> = (0..columns.len()).filter(|i| columns[*i] != "player" && columns[*i] != "note").collect();
                    let set = changed.iter().enumerate().map(|(n, i)| format!("\"{}\" = ?{}", columns[*i], n + 1)).collect::<Vec<_>>().join(", ");
                    let mut values: Vec<&Value> = changed.iter().map(|i| &row[*i]).collect();
                    values.push(&row[player_at]);
                    self.conn.execute(&format!("UPDATE main.ranks SET {set} WHERE player = ?{}", values.len()), params_from_iter(values))?;
                    self.conn.execute("UPDATE main.ranks SET note = NULL WHERE player = ?1 AND instr(note, ?2) > 0", params![player, vergil::rank::CLAIMED])?;
                    self.count("ranks").combined += 1;
                }
                None => {
                    self.insert("ranks", columns, &row, "")?;
                    self.count("ranks").added += 1;
                }
            }
            if theirs == Rank::Admin {
                let listed: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM main.standing WHERE kind = 'admin' AND player = ?1 AND lifted IS NULL)", params![player], |r| r.get(0))?;
                if !listed {
                    self.conn.execute("INSERT INTO main.standing (kind, player, since) VALUES ('admin', ?1, ?2)", params![player, self.now])?;
                }
            }
            if theirs.asks_first() {
                let (id, name): (String, String) = self.conn.query_row("SELECT player_id, name FROM main.players WHERE id = ?1", params![player], |r| Ok((r.get(0)?, r.get(1)?)))?;
                let shown = if name.is_empty() { id.get(..8).unwrap_or(&id).to_owned() } else { format!("{name} {}", id.get(..8).unwrap_or(&id)) };
                self.gives.push(format!("{shown} {} (was {})", theirs.word(), ours.map_or("no rank", Rank::word)));
            }
        }
        Ok(())
    }

    /// A setting this Huragok has stays its own; the export's is said where it differs.
    fn settings(&mut self, spec: &Spec, columns: &[String]) -> rusqlite::Result<()> {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(scope_at), Some(key_at), Some(value_at)) = (at("scope"), at("key"), at("value")) else { return Ok(()) };
        let mut kept = Vec::new();
        for row in self.rows("settings", columns, spec.rows)? {
            let Some(row) = self.mapped("settings", columns, row) else {
                self.count("settings").left_out += 1;
                continue;
            };
            let ours: Option<String> = self
                .conn
                .query_row("SELECT value FROM main.settings WHERE scope = ?1 AND key = ?2", params_from_iter([&row[scope_at], &row[key_at]]), |r| r.get(0))
                .optional()?;
            match ours {
                None => {
                    self.insert("settings", columns, &row, "")?;
                    self.count("settings").added += 1;
                }
                Some(ours) if Value::Text(ours.clone()) == row[value_at] => self.count("settings").here += 1,
                Some(_) => {
                    if let Value::Text(key) = &row[key_at] {
                        kept.push(key.clone());
                    }
                    self.count("settings").kept += 1;
                }
            }
        }
        if !kept.is_empty() {
            let shown: Vec<&str> = kept.iter().take(8).map(String::as_str).collect();
            let more = if kept.len() > shown.len() { format!(" and {} more", kept.len() - shown.len()) } else { String::new() };
            self.notes.push(format!("Settings this Huragok has set stay its own (the export's differ): {}{more}.", shown.join(", ")));
        }
        Ok(())
    }

    /// Head-to-heads: each Huragok counted its own games, so both counts are the player's.
    fn versus(&mut self, columns: &[String]) -> rusqlite::Result<()> {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(p), Some(o), Some(m), Some(k), Some(d)) = (at("player"), at("other"), at("month"), at("kills"), at("deaths")) else { return Ok(()) };
        for row in self.rows("versus", columns, None)? {
            let Some(row) = self.mapped("versus", columns, row) else {
                self.count("versus").left_out += 1;
                continue;
            };
            let changed = self
                .conn
                .prepare_cached("UPDATE main.versus SET kills = kills + ?4, deaths = deaths + ?5 WHERE player = ?1 AND other = ?2 AND month = ?3")?
                .execute(params_from_iter([&row[p], &row[o], &row[m], &row[k], &row[d]]))?;
            if changed > 0 {
                self.count("versus").combined += 1;
            } else {
                self.insert("versus", columns, &row, "")?;
                self.count("versus").added += 1;
            }
        }
        Ok(())
    }

    /// The stats service's own numbers for a player: the newer reading wins.
    fn official(&mut self, columns: &[String]) -> rusqlite::Result<()> {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let (Some(player_at), Some(as_of_at)) = (at("player"), at("as_of")) else { return Ok(()) };
        for row in self.rows("official", columns, None)? {
            let Some(row) = self.mapped("official", columns, row) else {
                self.count("official").left_out += 1;
                continue;
            };
            let ours: Option<i64> =
                self.conn.prepare_cached("SELECT as_of FROM main.official WHERE player = ?1")?.query_row(params_from_iter([&row[player_at]]), |r| r.get(0)).optional()?;
            let theirs = if let Value::Integer(n) = row[as_of_at] { n } else { 0 };
            match ours {
                None => {
                    self.insert("official", columns, &row, "")?;
                    self.count("official").added += 1;
                }
                Some(ours) if theirs > ours => {
                    self.insert("official", columns, &row, "OR REPLACE")?;
                    self.count("official").combined += 1;
                }
                Some(_) => self.count("official").here += 1,
            }
        }
        Ok(())
    }

    /// The export's posts are kept: its boards and cards are edited where they are, not posted again.
    fn posts(&mut self, columns: &[String]) -> rusqlite::Result<()> {
        let mut replaced = 0;
        for row in self.rows("discord_posts", columns, None)? {
            let key_at = columns.iter().position(|c| c == "key").unwrap_or(0);
            let here: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM main.discord_posts WHERE key = ?1)", params_from_iter([&row[key_at]]), |r| r.get(0))?;
            self.insert("discord_posts", columns, &row, "OR REPLACE")?;
            if here {
                replaced += 1;
                self.count("discord_posts").combined += 1;
            } else {
                self.count("discord_posts").added += 1;
            }
        }
        if replaced > 0 {
            self.notes.push(format!("{replaced} of the bot's posts are the export's now: its boards and cards are edited where they are, and this Huragok's own of those are left in Discord, no longer edited."));
        }
        Ok(())
    }

    /// The secrets picked: one this Huragok has stays its own.
    fn secrets(&mut self) -> rusqlite::Result<()> {
        let rows: Vec<(String, Value, i64)> =
            self.conn.prepare("SELECT name, value, set_at FROM src.secrets")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        for (name, value, set_at) in rows {
            let Some(secret) = Secret::of_row(&name) else { continue };
            let ours: Option<Value> = self.conn.query_row("SELECT value FROM main.secrets WHERE name = ?1", params![name], |r| r.get(0)).optional()?;
            match ours {
                None => {
                    self.conn.execute("INSERT INTO main.secrets (name, value, set_at) VALUES (?1, ?2, ?3)", params![name, value, set_at])?;
                    self.count("secrets").added += 1;
                    self.notes.push(format!("{} comes in (it was picked for the export).", capital(secret.said())));
                }
                Some(ours) if ours == value => self.count("secrets").here += 1,
                Some(_) => {
                    self.count("secrets").kept += 1;
                    self.notes.push(format!("This Huragok's own {} stays: the export's isn't the same, and isn't used.", secret.said().trim_start_matches("the ")));
                }
            }
        }
        Ok(())
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}
