//! The live feed (04, D10): the GUI (and later the terminal) watches the service over the local connection. It
//! sends one request line, `{"verb":"watch","console":"Alpha","after":120}`, and gets one JSON line per [`Update`]
//! for as long as it stays connected: a [`Snapshot`] of the servers, who's on and what's in force whenever that
//! changes, the events as they're written (`events` rows: part, level, server, text), and the chosen server's
//! console lines as they're read, its recent ones first. It replaces the Python version's `records/live.json` and
//! the second window's tailing of `huragok.log`.
//!
//! **Supervision never waits on a window** (the Python version's `test_a_paused_console_never_holds_up_the_loop`):
//! each watcher has a queue of [`QUEUE`] updates, and one that falls that far behind is let go, never waited for.
//! It connects again with `after` set to the last event it has, and nothing it missed is lost: the events are in the
//! database (every one after `after`, oldest first, [`MISSED_MOST`] at most), the snapshot is sent whole, and the
//! console's recent lines come again.
//!
//! The rest of what the GUI shows is read on request, from the database: players seen ([`find`]) and the moderation
//! lists ([`moderation`]).

use std::collections::HashMap;

use db::rusqlite::{self, Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use vergil::Book;

use crate::ipc::{PlayerRow, Status};
use crate::output::ConsoleLine;

/// Updates waiting for one watcher: past this it's let go (it connects again).
pub const QUEUE: usize = 256;
/// Events sent when a watcher connects, and in each update of what one connecting again missed.
pub const BACKLOG: usize = 300;
/// Events a watcher connecting again (`after` given) is sent at most, the newest, in updates of [`BACKLOG`]: far more
/// than it can miss in the seconds before it connects again, and few enough updates to fit its queue.
pub const MISSED_MOST: usize = 30 * BACKLOG;
/// A server's recent console lines sent when it's chosen.
pub const CONSOLE_BACKLOG: usize = 500;
/// The ledger's newest rows shown.
pub const LEDGER: usize = 300;
/// Players seen, at most, in one answer.
pub const SEEN_MOST: usize = 200;
/// Events kept for the feed between two looks (X5).
pub const FRESH_EVENTS_MOST: usize = 2000;
/// The longest update line read: a snapshot of many servers and players is far under it.
pub const LONGEST_UPDATE: u64 = 16 * 1024 * 1024;
/// The feed's shape, said in every snapshot's status (`Status::protocol`). Raised whenever a change to the feed or the
/// snapshot would leave a window or console built before it reading it wrong: one that reads a higher number, or can't
/// read a snapshot at all, says it's older than Huragok and to open it again, never showing empty pages as if
/// nothing were there (decided 22 December 2026; the audit of 7 December 2026's design question 2, G).
pub const PROTOCOL: u32 = 1;

/// One line of the feed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "update", rename_all = "snake_case")]
pub enum Update {
    /// The servers, who's on and what's in force: sent when a watcher connects and whenever it changes.
    Snapshot {
        /// It all.
        snapshot: Box<Snapshot>,
    },
    /// Events, as they're written (oldest first; `debug` lines left out).
    Events {
        /// The events.
        events: Vec<EventLine>,
    },
    /// The chosen server's console.
    Console {
        /// The server's id.
        server: i64,
        /// Its lines, oldest first.
        lines: Vec<ConsoleLine>,
        /// Its recent lines, read back when it was chosen (the window starts its panel again with these).
        #[serde(default)]
        history: bool,
        /// Lines it read faster than the feed could carry, left out.
        #[serde(default)]
        dropped: usize,
    },
    /// Another `huragok gui` was opened for this data folder: the window already open comes forward.
    Raise,
}

impl Update {
    /// As the line the connection carries.
    pub fn line(&self) -> String {
        let mut line = serde_json::to_string(self).unwrap_or_default();
        line.push('\n');
        line
    }
}

/// The servers, who's on now, and what's in force.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// What `status` says: the service, the mood, every server's row.
    pub status: Status,
    /// Who's on, every server.
    pub players: Vec<PlayerRow>,
    /// Bans, timed kicks and mutes in force (or waiting for someone to be back).
    pub in_force: Vec<InForce>,
    /// The window's art and sounds kept in place of Huragok's own (their bytes apart: the window asks for a slot's
    /// as it needs it).
    #[serde(default)]
    pub art: Vec<crate::art::ArtRow>,
}

/// One line of the events table, for the feed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLine {
    /// Its id: a watcher connecting again asks for those after the last it has.
    pub id: i64,
    /// When, seconds since 1970.
    pub time: i64,
    /// `HRGK`, `SUPT`, `VRGL`.
    pub part: String,
    /// `info`, `warning`, `error`.
    pub level: String,
    /// The server it's about.
    pub server: Option<i64>,
    /// That server's name.
    #[serde(default)]
    pub server_name: String,
    /// What kind of line (`log`, `start`, `crash`, `moderation`…).
    pub kind: String,
    /// The line.
    pub text: String,
}

/// Something in force on every server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InForce {
    /// `ban`, `kick` (a kick with a time: kept off until then) or `mute`.
    pub kind: String,
    /// Its row's number (in `standing`, or `mutes`).
    pub id: i64,
    /// The player's ID (empty for an address).
    pub player_id: String,
    /// Their name now.
    pub name: String,
    /// An address banned.
    pub ip: String,
    /// Who gave it.
    pub by: String,
    /// Why.
    pub reason: String,
    /// Since when (a mute: when it was given).
    pub since: i64,
    /// Until when; `None` for good.
    pub until: Option<i64>,
    /// A mute waiting for them to be back.
    pub waiting: bool,
    /// What lifts it: `unban`, `pardon`, `unmute`.
    pub lift: String,
    /// Who the lift names: the player ID, else the address.
    pub target: String,
}

/// A player Huragok has seen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// Their player ID.
    pub player_id: String,
    /// Their name now.
    pub name: String,
    /// Other names they've gone by, the latest first.
    pub names: Vec<String>,
    /// First seen, seconds since 1970.
    pub first_seen: i64,
    /// Last seen.
    pub last_seen: i64,
    /// How many times they've come on.
    pub visits: i64,
    /// Their rank (`player` for none).
    pub rank: String,
    /// Written the one way, while they're on: `Name 1a2b3c4d (#4) [Server]`; empty when they aren't.
    pub on: String,
    /// Found by a near name (a typo or two), not as typed (P11).
    #[serde(default)]
    pub near: bool,
}

/// One row of the ledger. A ban with a time is a kick that long, and is called one (a standing rule).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerRow {
    /// Its number.
    pub id: i64,
    /// When.
    pub time: i64,
    /// `warn`, `mute`, `kick`, `ban`, `unban`…
    pub kind: String,
    /// The player's ID (empty for an address).
    pub player_id: String,
    /// Their name now, or the address.
    pub name: String,
    /// The server it ran on (empty: every server, or none).
    pub server: String,
    /// Who did it: "a rule" for an event rule's act.
    pub by: String,
    /// Why.
    pub reason: String,
    /// For how long, seconds.
    pub duration: Option<i64>,
    /// It worked.
    pub ok: bool,
    /// Only recorded (a dry run).
    pub dry_run: bool,
}

/// A word rule, as the Moderation page lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRow {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its words, one per line.
    pub words: Vec<String>,
    /// What each strike does, in words.
    pub steps: Vec<String>,
    /// A ticket only, no strike.
    pub report_only: bool,
    /// Player names are checked against it too.
    pub match_names: bool,
    /// Its steps as they're edited: `mute 1d, shadowmute 1d, kick 1h, ban`, or `report` (`vergil::rules::steps_text`).
    #[serde(default)]
    pub steps_text: String,
    /// The strikes that point at it (taken off, it's retired, never deleted, while there are any).
    #[serde(default)]
    pub strikes: i64,
}

/// A banned name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameRow {
    /// Its id.
    pub id: i64,
    /// The name as written.
    pub name: String,
    /// Who banned it.
    pub by: String,
    /// A note.
    pub note: String,
}

/// A note staff wrote on a player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    /// Its number.
    pub id: i64,
    /// What it says.
    pub text: String,
    /// Who wrote it.
    pub by: String,
    /// When.
    pub time: i64,
    /// When it runs out (none: kept).
    pub expires: Option<i64>,
}

/// A flag on a player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagRow {
    /// The flag.
    pub flag: String,
    /// Why.
    pub why: String,
    /// Who set it.
    pub by: String,
    /// When.
    pub time: i64,
}

/// What's kept on a player beyond their record, for the Players page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerCard {
    /// Their player ID.
    pub player_id: String,
    /// Their name now.
    pub name: String,
    /// Their rank's word (`player` for none).
    pub rank: String,
    /// Who gave it, and when (none for no rank).
    pub rank_by: String,
    /// When.
    pub rank_time: i64,
    /// Staff's notes, the newest first (those run out left out).
    pub notes: Vec<NoteRow>,
    /// Their flags.
    pub flags: Vec<FlagRow>,
    /// The flags that may be set.
    pub flag_words: Vec<String>,
    /// Their address last seen, if one is kept (the window shows it only while players' IPs are shown, P30).
    #[serde(default)]
    pub ip: String,
    /// On the keep list team balance never moves (`balance.keep`): the card's "Never moved by team balance".
    #[serde(default)]
    pub balance_kept: bool,
}

/// The keep list's words as kept (`balance.keep`: a list, or one text of IDs separated by spaces or commas), in their
/// order; nothing when it's unset or not a list.
pub fn keep_words(value: Option<&str>) -> Vec<String> {
    let words: Vec<String> = match value.and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) {
        Some(serde_json::Value::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
        Some(serde_json::Value::String(text)) => text.split(|c: char| c == ',' || c.is_whitespace()).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    words.into_iter().map(|word| word.trim().to_owned()).filter(|word| !word.is_empty()).collect()
}

/// One of Huragok's own settings, as the Huragok page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingRow {
    /// Its key.
    pub key: String,
    /// A few words.
    pub title: String,
    /// What it means, in plain words.
    pub meaning: String,
    /// What it takes: `flag`, `text`, `time`, `choice`, `list`, `number`.
    pub kind: String,
    /// The words a choice takes.
    pub choices: Vec<String>,
    /// Its value now, as typed.
    pub value: String,
    /// Its default, as typed.
    pub default: String,
    /// Set (not its default).
    pub set: bool,
    /// When a change is in force.
    pub when: String,
}

/// Huragok's own settings the host sees ([`crate::settings::SHOWN`]), from its rows.
pub fn setting_rows(rows: &[(String, String)]) -> Vec<SettingRow> {
    crate::settings::SHOWN
        .iter()
        .map(|shown| {
            let stored = rows.iter().find(|(key, _)| key == shown.key).map(|(_, value)| crate::settings::typed(value));
            let choices = match shown.kind {
                crate::settings::Kind::Choice(words) => words.iter().map(|w| (*w).to_string()).collect(),
                _ => Vec::new(),
            };
            let set = stored.is_some();
            let value = stored.unwrap_or_else(|| shown.default.to_string());
            // A priority this computer won't give is said where it's set (decided 22 December 2026)
            let unavailable = (shown.key == "process.priority")
                .then(|| crate::settings::priority_unavailable(process::Priority::from_word(&value)))
                .flatten();
            let meaning = match unavailable {
                Some(why) => format!("{} Now {why}.", shown.meaning),
                None => shown.meaning.into(),
            };
            SettingRow {
                key: shown.key.into(),
                title: shown.title.into(),
                meaning,
                kind: shown.kind.word().into(),
                choices,
                set,
                value,
                default: shown.default.into(),
                when: shown.when.into(),
            }
        })
        .collect()
}

/// What's kept on the player with this whole ID, at `now`; `None` for one never seen.
pub fn player_card(conn: &Connection, player: &str, now: i64) -> rusqlite::Result<Option<PlayerCard>> {
    let Some(row) = Book::new(conn).player(player)? else { return Ok(None) };
    let key = row.key;
    let rank = Book::new(conn).rank_of(key)?;
    let (rank_by, rank_time): (String, i64) = conn
        .query_row("SELECT coalesce(by_name, ''), time FROM ranks WHERE player = ?1", params![key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or_default();
    let mut statement = conn.prepare(
        "SELECT id, text, by_name, time, expires FROM notes WHERE player = ?1 AND (expires IS NULL OR expires > ?2) ORDER BY time DESC, id DESC",
    )?;
    let notes = statement
        .query_map(params![key, now], |r| Ok(NoteRow { id: r.get(0)?, text: r.get(1)?, by: r.get(2)?, time: r.get(3)?, expires: r.get(4)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut statement = conn.prepare("SELECT flag, coalesce(why, ''), by_name, time FROM flags WHERE player = ?1 ORDER BY time, flag")?;
    let flags = statement
        .query_map(params![key], |r| Ok(FlagRow { flag: r.get(0)?, why: r.get(1)?, by: r.get(2)?, time: r.get(3)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let name: String = conn.query_row("SELECT name FROM players WHERE id = ?1", params![key], |r| r.get(0))?;
    let ip = Book::new(conn).last_ip(key)?.unwrap_or_default();
    let keep: Option<String> = conn.query_row("SELECT value FROM settings WHERE scope = '' AND key = 'balance.keep'", [], |r| r.get(0)).optional()?;
    let balance_kept = keep_words(keep.as_deref()).iter().any(|id| id.eq_ignore_ascii_case(player));
    Ok(Some(PlayerCard { player_id: player.to_string(), name, rank: rank.word().into(), rank_by, rank_time, notes, flags, flag_words: Vec::new(), ip, balance_kept }))
}

/// A line of chat around a finding, as its evidence keeps it (P18).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceLine {
    /// When.
    pub time: i64,
    /// `before`, `trigger` (the line that made it) or `after`.
    pub at: String,
    /// Who said it.
    pub name: String,
    /// Where (`all`, `team`).
    pub channel: String,
    /// What.
    pub text: String,
}

/// A finding (D35): what Vergil noticed for staff to look at, with the chat around it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingLine {
    /// Its number (`!clearfindings <number>`).
    pub id: i64,
    /// When.
    pub time: i64,
    /// The server's name.
    pub server: String,
    /// Its type: `call`, `accusation`, `kick_votes`, `kill_burst`, `kill_rate`, `anti_cheat`.
    pub kind: String,
    /// For staff to look at (else a highlight).
    pub review: bool,
    /// Whom it's about: their player ID (empty when unknown) and name.
    pub player_id: String,
    /// See `player_id`.
    pub name: String,
    /// Who brought it.
    pub by: String,
    /// In a few words.
    pub title: String,
    /// What's behind it.
    pub detail: String,
    /// Why it's unverified, when it is (empty: as the server's version says it).
    pub unverified: String,
    /// The chat around it, in order.
    pub evidence: Vec<EvidenceLine>,
    /// How the chat around it stands: `collecting`, `complete`, `limited`, `interrupted` (empty: none kept).
    pub capture: String,
    /// What's missing from it, in words ("Huragok's console had signed in less than 2 minutes before").
    pub gaps: Vec<String>,
    /// What acting on it did (empty: nothing).
    pub acted: String,
    /// Posted on Discord, as this ticket.
    pub ticket: Option<i64>,
    /// When it was marked seen, and by whom (`None`: not yet).
    pub seen: Option<i64>,
    /// See `seen`.
    pub seen_by: String,
}

impl FindingLine {
    /// A kept finding, as the window shows it.
    pub fn from_row(row: vergil::book::FindingRow) -> FindingLine {
        let evidence: serde_json::Value = row.evidence.as_deref().and_then(|e| serde_json::from_str(e).ok()).unwrap_or(serde_json::Value::Null);
        let word = |line: &serde_json::Value, key: &str| line.get(key).and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
        let lines = evidence.get("lines").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
        let capture = word(&evidence, "status");
        let flag = |key: &str| evidence.get(key).and_then(serde_json::Value::as_bool).unwrap_or(false);
        let mut gaps = Vec::new();
        if flag("partial") {
            gaps.push("Huragok's console had signed in less than 2 minutes before: earlier chat is missing".to_owned());
        }
        if flag("busy") {
            gaps.push("busy chat: more than 20 lines came before it, only the last 20 are kept".to_owned());
        }
        match capture.as_str() {
            "limited" => gaps.push("20 lines came after it before its 2 minutes were up: the rest isn't kept".to_owned()),
            "interrupted" => gaps.push("Huragok's link to the server dropped meanwhile: some chat may be missing".to_owned()),
            _ => {}
        }
        FindingLine {
            id: row.id,
            time: row.time,
            server: row.server_name,
            kind: row.kind,
            review: row.review,
            player_id: row.player_id,
            name: row.name,
            by: row.by_name,
            title: row.title,
            detail: row.detail,
            unverified: row.unverified.unwrap_or_default(),
            evidence: lines
                .iter()
                .map(|line| EvidenceLine {
                    time: line.get("time").and_then(serde_json::Value::as_i64).unwrap_or(0),
                    at: word(line, "at"),
                    name: word(line, "name"),
                    channel: word(line, "channel"),
                    text: word(line, "text"),
                })
                .collect(),
            capture,
            gaps,
            acted: row.acted.unwrap_or_default(),
            ticket: row.ticket,
            seen: row.seen,
            seen_by: row.seen_by.unwrap_or_default(),
        }
    }
}

/// A type of finding that may act (D35, P16), and the word rule it acts through.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActRow {
    /// The type: `kick_votes`, `kill_burst`, `kill_rate`, `anti_cheat`.
    pub kind: String,
    /// As staff read it ("an unusual kill rate").
    pub said: String,
    /// Its setting (`findings.act.kill_rate`).
    pub key: String,
    /// The word rule's id it climbs; `None`: it only reports (the default).
    pub rule: Option<i64>,
}

/// What the Moderation page lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moderation {
    /// The ledger, the newest first ([`LEDGER`] rows).
    pub ledger: Vec<LedgerRow>,
    /// What's in force.
    pub in_force: Vec<InForce>,
    /// The word rules (live ones; retired rules keep their strikes but aren't listed).
    pub rules: Vec<RuleRow>,
    /// The banned names.
    pub names: Vec<NameRow>,
    /// The latest findings, newest first (D35).
    #[serde(default)]
    pub findings: Vec<FindingLine>,
    /// Each type of finding that may act, and the rule it acts through (each off by default).
    #[serde(default)]
    pub acts: Vec<ActRow>,
}

/// The events after `after` (the last [`BACKLOG`] when `None`; every one it missed, [`MISSED_MOST`] at most, the
/// newest, when given), oldest first, `debug` lines left out. A watcher connecting again was sent only the newest
/// [`BACKLOG`] after its last one, so what it missed beyond that was a silent gap in its log (audit 2026-12-07, B8).
pub fn events_after(conn: &Connection, after: Option<i64>) -> rusqlite::Result<Vec<EventLine>> {
    let most = if after.is_some() { MISSED_MOST } else { BACKLOG };
    let mut statement = conn.prepare(
        "SELECT e.id, e.time, e.part, e.level, e.server, coalesce(s.name, ''), e.kind, e.text
         FROM events e LEFT JOIN servers s ON s.id = e.server
         WHERE e.level != 'debug' AND e.id > ?1 ORDER BY e.id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![after.unwrap_or(0), most as i64], |row| {
        Ok(EventLine {
            id: row.get(0)?,
            time: row.get(1)?,
            part: row.get(2)?,
            level: row.get(3)?,
            server: row.get(4)?,
            server_name: row.get(5)?,
            kind: row.get(6)?,
            text: row.get(7)?,
        })
    })?;
    let mut events = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    events.reverse();
    Ok(events)
}

/// A player's ID and name by their key.
fn who(book: &Book<'_>, key: i64) -> (String, String) {
    match book.player_at(key) {
        Ok(Some(player)) => (player.id, player.name),
        _ => (String::new(), String::new()),
    }
}

/// What's in force at `now`: bans, timed kicks (a server's own short kick isn't listed: it lifts itself), mutes in
/// force or waiting for someone to be back.
pub fn in_force(conn: &Connection, now: i64) -> rusqlite::Result<Vec<InForce>> {
    let book = Book::new(conn);
    let mut out = Vec::new();
    for (kind, lift) in [("ban", "unban"), ("kick", "pardon")] {
        for row in book.standing(kind, now)? {
            if row.plain_kick {
                continue;
            }
            out.push(InForce {
                kind: kind.into(),
                id: row.id,
                player_id: row.player_id.clone().unwrap_or_default(),
                name: row.name.clone(),
                ip: row.ip.clone().unwrap_or_default(),
                by: row.by_name.clone(),
                reason: row.reason.clone(),
                since: row.since,
                until: row.expires,
                waiting: false,
                lift: lift.into(),
                target: row.target(),
            });
        }
    }
    for mute in book.mutes(now)? {
        let (player_id, name) = who(&book, mute.player);
        out.push(InForce {
            kind: "mute".into(),
            id: mute.id,
            target: player_id.clone(),
            player_id,
            name,
            ip: String::new(),
            by: mute.by_name.clone(),
            reason: mute.reason.clone(),
            since: mute.time,
            until: mute.ends,
            waiting: mute.waiting(),
            lift: "unmute".into(),
        });
    }
    // Who may join through a VPN anyway (P12): its address hidden in the window as a ban's is (P30)
    for row in book.vpn_allowed()? {
        out.push(InForce {
            kind: "vpn".into(),
            id: row.id,
            target: row.target(),
            player_id: row.player_id.clone().unwrap_or_default(),
            name: row.name.clone(),
            ip: row.ip.clone().unwrap_or_default(),
            by: book.action_by(row.action).unwrap_or_default(),
            reason: row.note.clone(),
            since: row.since,
            until: None,
            waiting: false,
            lift: "vpnrevoke".into(),
        });
    }
    Ok(out)
}

/// Players seen whose name (now or before), player ID (or its start) matches `text`; or, with `#n` (`#n Server`),
/// whoever is #n on a server now (`on_now`). Empty `text`: the latest seen. The latest seen first, [`SEEN_MOST`] at
/// most. `on_now` gives each one's tag while they're on.
///
/// The search (P11, `vergil::search`): every term must match the same player; `tag:`, `team:` and `server:` match
/// someone on now; a name a typo or two away matches too, after those found as typed (each marked `near`).
pub fn find(conn: &Connection, text: &str, on_now: &[PlayerRow]) -> rusqlite::Result<Vec<Seen>> {
    let text = text.trim();
    let tags: HashMap<String, &PlayerRow> = on_now.iter().map(|p| (p.id.to_lowercase(), p)).collect();
    if let Some(rest) = text.strip_prefix('#') {
        let (number, server) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let server = server.trim().to_lowercase();
        let Ok(number) = number.parse::<u32>() else { return Ok(Vec::new()) };
        let keys: Vec<String> = on_now
            .iter()
            .filter(|p| p.number == number && (server.is_empty() || p.server.to_lowercase() == server))
            .map(|p| p.id.to_lowercase())
            .collect();
        let mut seen = Vec::new();
        for id in &keys {
            seen.extend(seen_rows(conn, "lower(p.player_id) = ?1", params![id], &tags)?);
        }
        for player in on_now.iter().filter(|p| keys.contains(&p.id.to_lowercase())) {
            if !seen.iter().any(|s: &Seen| s.player_id.eq_ignore_ascii_case(&player.id)) {
                seen.insert(0, unrecorded(player));
            }
        }
        return Ok(seen);
    }
    if text.is_empty() {
        let mut seen = seen_rows(conn, "1 ORDER BY p.last_seen DESC, p.id DESC LIMIT ?1", params![SEEN_MOST as i64], &tags)?;
        // Someone on now that the records don't have yet (their join not written): listed all the same
        for player in on_now {
            if !seen.iter().any(|s| s.player_id.eq_ignore_ascii_case(&player.id)) {
                seen.insert(0, unrecorded(player));
            }
        }
        return Ok(seen);
    }
    let terms = vergil::search::terms(text);
    // Who's on now, by every field
    let mut scored: Vec<(usize, Seen)> = Vec::new();
    let mut on_scores: HashMap<String, usize> = HashMap::new();
    for player in on_now {
        let searched = vergil::search::Searched {
            name: &player.name,
            names: &[],
            tag: &player.service_tag,
            team: &player.team,
            server: &player.server,
            id: &player.id,
        };
        if let Some(score) = vergil::search::score(&terms, &searched) {
            on_scores.insert(player.id.to_lowercase(), score);
        }
    }
    // Who's been seen: by the names they've gone by and their ID. A term only someone on can match (their tag, team,
    // server) leaves only those on, with the names they had before counted too
    let on_only = terms.iter().any(|t| matches!(t.field, Some(vergil::search::Field::Tag | vergil::search::Field::Team | vergil::search::Field::Server)));
    let mut keys: Vec<i64> = Vec::new();
    if on_only {
        for id in on_scores.keys() {
            if let Some(key) = conn.query_row("SELECT id FROM players WHERE lower(player_id) = ?1", [id], |r| r.get(0)).optional()? {
                keys.push(key);
            }
        }
    } else {
        keys = vergil::Book::new(conn).search_keys(&terms, SEEN_MOST)?;
    }
    for key in keys {
        for mut seen in seen_rows(conn, "p.id = ?1", params![key], &tags)? {
            let on = tags.get(&seen.player_id.to_lowercase());
            let searched = vergil::search::Searched {
                name: &seen.name,
                names: &seen.names,
                tag: on.map_or("", |p| p.service_tag.as_str()),
                team: on.map_or("", |p| p.team.as_str()),
                server: on.map_or("", |p| p.server.as_str()),
                id: &seen.player_id,
            };
            let score = vergil::search::score(&terms, &searched).or_else(|| on_scores.get(&seen.player_id.to_lowercase()).copied());
            if let Some(score) = score {
                seen.near = score > 0;
                scored.push((score, seen));
            }
        }
    }
    // Someone on now that the records don't have yet: listed all the same
    for player in on_now {
        if let Some(score) = on_scores.get(&player.id.to_lowercase())
            && !scored.iter().any(|(_, s)| s.player_id.eq_ignore_ascii_case(&player.id))
        {
            let mut seen = unrecorded(player);
            seen.near = *score > 0;
            scored.push((*score, seen));
        }
    }
    // As typed first, then the nearest; the latest seen first within each
    scored.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.last_seen.cmp(&x.last_seen)));
    Ok(scored.into_iter().map(|(_, seen)| seen).take(SEEN_MOST).collect())
}

/// Someone on now whose join isn't written yet.
fn unrecorded(player: &PlayerRow) -> Seen {
    Seen { player_id: player.id.clone(), name: player.name.clone(), rank: player.rank.clone(), on: player.tag.clone(), ..Seen::default() }
}

/// The players a `WHERE` (on `players p`) finds, as [`Seen`]: their other names, their rank, their tag while on.
fn seen_rows(conn: &Connection, filter: &str, args: impl rusqlite::Params, tags: &HashMap<String, &PlayerRow>) -> rusqlite::Result<Vec<Seen>> {
    let mut statement = conn.prepare(&format!(
        "SELECT p.id, p.player_id, p.name, p.first_seen, p.last_seen, p.visits, coalesce(r.rank, 'player')
         FROM players p LEFT JOIN ranks r ON r.player = p.id WHERE {filter}"
    ))?;
    let rows: Vec<(i64, String, String, i64, i64, i64, String)> = statement
        .query_map(args, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut names = conn.prepare("SELECT name FROM player_names WHERE player = ?1 ORDER BY last_seen DESC LIMIT 6")?;
    let mut seen = Vec::new();
    for (key, player_id, name, first_seen, last_seen, visits, rank) in rows {
        let others: Vec<String> = names
            .query_map(params![key], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
            .filter(|other| *other != name)
            .collect();
        let on = tags.get(&player_id.to_lowercase()).map(|p| p.tag.clone()).unwrap_or_default();
        seen.push(Seen { player_id, name, names: others, first_seen, last_seen, visits, rank, on, near: false });
    }
    Ok(seen)
}

/// What the Moderation page lists, at `now`.
pub fn moderation(conn: &Connection, now: i64) -> rusqlite::Result<Moderation> {
    let book = Book::new(conn);
    let mut statement = conn.prepare(
        "SELECT a.id, a.time, CASE WHEN a.kind = 'ban' AND a.duration IS NOT NULL THEN 'kick' ELSE a.kind END,
                coalesce(p.player_id, ''), coalesce(nullif(p.name, ''), a.target_ip, ''),
                coalesce(s.name, ''), a.by_name, a.reason, a.duration, a.ok, a.dry_run, a.source
         FROM actions a LEFT JOIN players p ON p.id = a.player LEFT JOIN servers s ON s.id = a.server
         ORDER BY a.time DESC, a.id DESC LIMIT ?1",
    )?;
    let ledger = statement
        .query_map(params![LEDGER as i64], |row| {
            Ok(LedgerRow {
                id: row.get(0)?,
                time: row.get(1)?,
                kind: row.get(2)?,
                player_id: row.get(3)?,
                name: row.get(4)?,
                server: row.get(5)?,
                // An event rule's act is said as a rule's ("by a rule"; its reason names the rule), never Huragok's name
                by: vergil::action::shown_by(&row.get::<_, String>(11)?, &row.get::<_, String>(6)?),
                reason: row.get(7)?,
                duration: row.get(8)?,
                ok: row.get::<_, i64>(9)? != 0,
                dry_run: row.get::<_, i64>(10)? != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let (live, _retired) = book.rules()?;
    let rules = live
        .iter()
        .map(|rule| RuleRow {
            id: rule.id,
            name: rule.name.clone(),
            words: rule.words_text().lines().map(str::to_string).collect(),
            steps: rule.steps.iter().map(|step| format!("strike {}: {}", step.from, step.does.describe())).collect(),
            report_only: rule.report_only,
            match_names: rule.match_names,
            steps_text: if rule.report_only { "report".into() } else { vergil::rules::steps_text(&rule.steps) },
            strikes: book.strikes_on_rule(rule.id).unwrap_or(0),
        })
        .collect();
    let names = book
        .banned_names()?
        .into_iter()
        .map(|(id, name, by, note): (i64, String, Option<String>, Option<String>)| NameRow {
            id,
            name,
            by: by.unwrap_or_default(),
            note: note.unwrap_or_default(),
        })
        .collect();
    let findings = book.findings(vergil::engine::FINDINGS_LISTED)?.into_iter().map(FindingLine::from_row).collect();
    let rows: Vec<(String, String)> = conn
        .prepare("SELECT key, value FROM settings WHERE scope = ?1 AND key LIKE 'findings.act.%'")?
        .query_map(params![crate::settings::HURAGOK], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let set = vergil::Settings::from_rows(&rows);
    let acts = vergil::findings::Type::ALL
        .iter()
        .filter_map(|kind| {
            Some(ActRow { kind: kind.word().to_owned(), said: kind.said().to_owned(), key: kind.setting()?, rule: set.acts_through(*kind) })
        })
        .collect();
    Ok(Moderation { ledger, in_force: in_force(conn, now)?, rules, names, findings, acts })
}

/// One watcher: its queue, and what it watches.
#[derive(Debug)]
pub struct Watcher {
    /// The chosen server's id, for its console.
    pub console: Option<i64>,
    /// Where its updates go, each one line.
    pub queue: tokio::sync::mpsc::Sender<String>,
}

/// Everyone watching.
#[derive(Debug, Default)]
pub struct Watchers {
    watchers: Vec<Watcher>,
    last_snapshot: String,
}

impl Watchers {
    /// Whether anyone watches.
    pub fn any(&self) -> bool {
        !self.watchers.is_empty()
    }

    /// The servers whose console someone watches.
    pub fn consoles(&self) -> Vec<i64> {
        self.watchers.iter().filter_map(|w| w.console).collect()
    }

    /// A new watcher, sent `first` (its snapshot, the events it missed, its console's recent lines). One whose queue
    /// can't take them isn't kept.
    pub fn add(&mut self, watcher: Watcher, first: &[Update]) {
        if first.iter().all(|update| watcher.queue.try_send(update.line()).is_ok()) {
            self.watchers.push(watcher);
        }
    }

    /// One update to every watcher `to` picks; one whose queue is full (it's fallen [`QUEUE`] behind) or gone is let
    /// go, never waited for.
    pub fn send(&mut self, update: &Update, to: impl Fn(&Watcher) -> bool) {
        let mut line = None;
        self.watchers.retain(|watcher| {
            if !to(watcher) {
                return !watcher.queue.is_closed();
            }
            let line = line.get_or_insert_with(|| update.line());
            watcher.queue.try_send(line.clone()).is_ok()
        });
    }

    /// The snapshot, to everyone, if it changed since the last one sent.
    pub fn snapshot(&mut self, snapshot: Snapshot) {
        let update = Update::Snapshot { snapshot: Box::new(snapshot) };
        let line = update.line();
        if line == self.last_snapshot {
            self.watchers.retain(|watcher| !watcher.queue.is_closed());
            return;
        }
        self.last_snapshot = line;
        self.send(&update, |_| true);
    }

    /// The snapshot sent last (a new watcher's first).
    pub fn forget_snapshot(&mut self) {
        self.last_snapshot.clear();
    }

    /// How many watch.
    pub fn len(&self) -> usize {
        self.watchers.len()
    }

    /// Nobody watches.
    pub fn is_empty(&self) -> bool {
        self.watchers.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_one_json_line_each() {
        let update = Update::Events {
            events: vec![EventLine { id: 3, part: "SUPT".into(), text: "two\nlines".into(), ..EventLine::default() }],
        };
        let line = update.line();
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        assert_eq!(serde_json::from_str::<Update>(line.trim()).unwrap(), update);
        assert_eq!(serde_json::from_str::<Update>(r#"{"update":"raise"}"#).unwrap(), Update::Raise);
        let snapshot = Update::Snapshot { snapshot: Box::default() };
        assert_eq!(serde_json::from_str::<Update>(snapshot.line().trim()).unwrap(), snapshot);
    }

    #[test]
    fn a_watcher_that_falls_behind_is_let_go_never_waited_for() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(QUEUE);
        let (slow, _kept) = tokio::sync::mpsc::channel(2);
        let mut watchers = Watchers::default();
        watchers.add(Watcher { console: None, queue: tx }, &[Update::Raise]);
        watchers.add(Watcher { console: Some(4), queue: slow }, &[]);
        assert_eq!(watchers.len(), 2);
        let started = std::time::Instant::now();
        for _ in 0..3 {
            watchers.send(&Update::Raise, |_| true);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(watchers.len(), 1, "the one that couldn't take a third is let go");
        assert_eq!(watchers.consoles(), Vec::<i64>::new());
        let mut got = 0;
        while rx.try_recv().is_ok() {
            got += 1;
        }
        assert_eq!(got, 4);
        drop(rx);
        watchers.send(&Update::Raise, |_| true);
        assert!(watchers.is_empty(), "one whose window closed goes too");
    }

    /// A database with Alpha, three players seen (Delta went by another name once), a ban, a timed kick, a mute
    /// waiting for its player, a word rule and a banned name.
    fn records() -> db::Db {
        let db = db::Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute_batch(
            "INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'f', 'Alpha', 0);
             INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES
                 (1, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 10, 100, 'Alice', 3),
                 (2, 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', 10, 300, 'Bravo', 1),
                 (3, 'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd', 10, 200, 'Delta', 2);
             INSERT INTO player_names (player, name, folded, first_seen, last_seen) VALUES
                 (3, 'Delta', 'delta', 150, 200), (3, 'Old Name', 'old name', 10, 140);
             INSERT INTO ranks (player, rank, time) VALUES (1, 'moderator', 0);
             INSERT INTO actions (id, time, kind, player, server, by_name, source, reason, duration) VALUES
                 (1, 50, 'ban', 2, 1, 'Host', 'huragok', 'cheating', NULL),
                 (2, 60, 'ban', 3, 1, 'Mod', 'command', 'spawn killing', 604800),
                 (3, 70, 'mute', 1, NULL, 'Vergil', 'automod', 'rude', 3600);
             INSERT INTO actions (id, time, kind, target_ip, by_name, source) VALUES (4, 80, 'ban', '203.0.113.9', 'Host', 'huragok');
             INSERT INTO standing (kind, player, action, since, expires) VALUES ('ban', 2, 1, 50, NULL), ('kick', 3, 2, 60, 9000000000);
             INSERT INTO standing (kind, ip, action, since) VALUES ('ban', '203.0.113.9', 4, 80);
             INSERT INTO standing (kind, player, since, expires, lifted, lifted_by) VALUES ('ban', 1, 1, NULL, 5, 'Host');
             INSERT INTO mutes (player, action, time, by_name, reason, duration) VALUES (1, 3, 70, 'Vergil', 'rude', 3600);
             INSERT INTO word_rules (id, name, words, position) VALUES (1, 'rude', 'idiot' || char(10) || 'moron*', 1);
             INSERT INTO word_rule_steps VALUES (1, 1, 'mute', 3600, NULL), (1, 2, 'ban', NULL, NULL);
             INSERT INTO banned_names (name, folded, by_name, time, note) VALUES ('xXSlayerXx', 'xxslayerxx', 'Host', 1, 'a troll');",
        )
        .unwrap();
        db
    }

    #[test]
    fn players_are_found_by_name_id_or_number_and_the_latest_seen_come_first() {
        let db = records();
        let on = vec![PlayerRow {
            server: "Alpha".into(),
            number: 4,
            id: "d".repeat(64),
            name: "Delta".into(),
            tag: "Delta dddddddd (#4) [Alpha]".into(),
            rank: "player".into(),
            muted: false,
            team: "Red".into(),
            service_tag: "LZ".into(),
        }];
        let names = |found: Vec<Seen>| found.into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(find(db.conn(), "", &on).unwrap()), ["Bravo", "Delta", "Alice"], "the latest seen first");
        assert_eq!(names(find(db.conn(), "old na", &on).unwrap()), ["Delta"], "a name they went by before");
        assert_eq!(names(find(db.conn(), "aaaaaaaa", &on).unwrap()), ["Alice"], "a player ID's start");
        assert!(find(db.conn(), "aaaa", &on).unwrap().is_empty(), "too short to be an ID's start");
        assert_eq!(names(find(db.conn(), "aaaaa", &on).unwrap()), ["Alice"]);
        assert_eq!(names(find(db.conn(), "#4", &on).unwrap()), ["Delta"], "#n is whoever is on as that now");
        assert_eq!(names(find(db.conn(), "#4 alpha", &on).unwrap()), ["Delta"]);
        assert!(find(db.conn(), "#4 Bravo", &on).unwrap().is_empty());
        assert!(find(db.conn(), "#9", &on).unwrap().is_empty());
        assert!(find(db.conn(), "100%_", &on).unwrap().is_empty(), "LIKE's own characters are only letters");
        let delta = find(db.conn(), "delta", &on).unwrap().remove(0);
        assert_eq!((delta.on.as_str(), delta.names.as_slice(), delta.visits), ("Delta dddddddd (#4) [Alpha]", &["Old Name".to_string()][..], 2));
        let alice = find(db.conn(), "alice", &on).unwrap().remove(0);
        assert_eq!((alice.rank.as_str(), alice.on.as_str()), ("moderator", ""));
        // P11: fields, and a name a typo away (after those found as typed, marked near)
        assert_eq!(names(find(db.conn(), "team:red", &on).unwrap()), ["Delta"]);
        assert_eq!(names(find(db.conn(), "tag:lz server:alpha", &on).unwrap()), ["Delta"]);
        assert!(find(db.conn(), "alice team:red", &on).unwrap().is_empty(), "every term the same player");
        assert_eq!(names(find(db.conn(), "id:aaaa", &on).unwrap()), ["Alice"], "id: is its start, any length");
        let near = find(db.conn(), "alcie", &on).unwrap();
        assert_eq!(names(near.clone()), ["Alice"], "two neighbours swapped");
        assert!(near[0].near);
        assert!(!find(db.conn(), "alice", &on).unwrap()[0].near);
        assert_eq!(names(find(db.conn(), "old nmae", &on).unwrap()), ["Delta"], "a name they went by, a typo away");
    }

    #[test]
    fn whats_in_force_and_the_moderation_lists_are_read_for_the_window() {
        let db = records();
        let now = 1000;
        let shown = moderation(db.conn(), now).unwrap();
        let in_force: Vec<(&str, &str, &str, &str)> =
            shown.in_force.iter().map(|f| (f.kind.as_str(), f.name.as_str(), f.lift.as_str(), f.target.as_str())).collect();
        let (b, d, a) = ("b".repeat(64), "d".repeat(64), "a".repeat(64));
        assert_eq!(
            in_force,
            [
                ("ban", "Bravo", "unban", b.as_str()),
                ("ban", "", "unban", "203.0.113.9"),
                ("kick", "Delta", "pardon", d.as_str()),
                ("mute", "Alice", "unmute", a.as_str()),
            ],
            "the lifted ban isn't in force"
        );
        assert!(shown.in_force[3].waiting, "a mute waiting for them to be back");
        assert_eq!(shown.in_force[0].reason, "cheating");
        assert_eq!(shown.ledger.iter().map(|r| r.id).collect::<Vec<_>>(), [4, 3, 2, 1], "the newest first");
        assert_eq!(shown.ledger[2].kind, "kick", "a ban with a time is a kick that long (a standing rule)");
        assert_eq!((shown.ledger[0].name.as_str(), shown.ledger[1].server.as_str(), shown.ledger[3].server.as_str()), ("203.0.113.9", "", "Alpha"));
        assert_eq!(shown.rules[0].words, ["idiot", "moron*"]);
        assert_eq!(shown.rules[0].steps.len(), 2);
        assert_eq!((shown.names[0].name.as_str(), shown.names[0].note.as_str()), ("xXSlayerXx", "a troll"));
        assert_eq!(in_force_of(&db, now), shown.in_force);
        // P12: who may join through a VPN anyway, each revoked from here (an address hidden in the window as a ban's is)
        vergil::Book::new(db.conn()).allow_vpn(None, Some("198.51.100.0/24"), "the office", Some(4), now).unwrap();
        let vpn = in_force_of(&db, now).pop().unwrap();
        assert_eq!((vpn.kind.as_str(), vpn.ip.as_str(), vpn.lift.as_str(), vpn.target.as_str()), ("vpn", "198.51.100.0/24", "vpnrevoke", "198.51.100.0/24"));
        assert_eq!((vpn.by.as_str(), vpn.reason.as_str(), vpn.until), ("Host", "the office", None));
    }

    fn in_force_of(db: &db::Db, now: i64) -> Vec<InForce> {
        in_force(db.conn(), now).unwrap()
    }

    #[test]
    fn an_event_rules_act_on_the_ledger_is_said_as_a_rules_and_nothing_of_it_is_in_force() {
        // As a rule's step writes it (design/event-rules-next.md): source rule, Huragok's own name, its reason whole
        let db = records();
        db.conn()
            .execute(
                "INSERT INTO actions (id, time, kind, player, server, reach, by_name, source, reason) VALUES (5, 90, 'kick', 2, 1, 'one', 'Vergil', 'rule', ?1)",
                ["removed by rule “Not the real John Halo”: change your name"],
            )
            .unwrap();
        let shown = moderation(db.conn(), 1000).unwrap();
        let row = &shown.ledger[0];
        assert_eq!(
            (row.id, row.kind.as_str(), row.by.as_str(), row.reason.as_str()),
            (5, "kick", "a rule", "removed by rule “Not the real John Halo”: change your name"),
            "by a rule, never Huragok's own name as if a person acted"
        );
        assert_eq!(shown.ledger[1].by, "Host", "staff's as the ledger has them");
        assert_eq!(shown.in_force, in_force_of(&records(), 1000), "nothing of a rule's is in force");
    }

    #[test]
    fn the_events_after_the_last_one_a_window_has_come_and_debug_lines_never_do() {
        let db = records();
        for (id, level) in [(1, "info"), (2, "debug"), (3, "warning")] {
            db.conn()
                .execute(
                    "INSERT INTO events (id, time, part, level, server, kind, text) VALUES (?1, 0, 'SUPT', ?2, 1, 'log', 't')",
                    params![id, level],
                )
                .unwrap();
        }
        let ids = |after| events_after(db.conn(), after).unwrap().into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(None), [1, 3]);
        assert_eq!(ids(Some(1)), [3]);
        assert_eq!(events_after(db.conn(), None).unwrap()[0].server_name, "Alpha");
    }

    /// A watcher connecting again with its last event gets every one after it, oldest first, not only the newest
    /// [`BACKLOG`]; past [`MISSED_MOST`], the newest that many (audit 2026-12-07, B8).
    #[test]
    fn a_watcher_connecting_again_gets_every_event_after_its_last_one() {
        let db = records();
        let total = MISSED_MOST as i64 + 500;
        db.conn().execute_batch("BEGIN").unwrap();
        for id in 1..=total {
            db.conn().execute("INSERT INTO events (id, time, part, level, kind, text) VALUES (?1, ?1, 'SUPT', 'info', 'log', 't')", params![id]).unwrap();
        }
        db.conn().execute_batch("COMMIT").unwrap();
        let ids = |after| events_after(db.conn(), after).unwrap().into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(Some(total - 400)), ((total - 399)..=total).collect::<Vec<_>>(), "the 400 it missed, the first first");
        assert_eq!(ids(None), ((total - BACKLOG as i64 + 1)..=total).collect::<Vec<_>>(), "a first look: the newest");
        let far = ids(Some(0));
        assert_eq!((far.len(), far.first().copied(), far.last().copied()), (MISSED_MOST, Some(501), Some(total)), "the newest {MISSED_MOST}");
    }

    #[test]
    fn a_snapshot_goes_out_only_when_it_changed() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(QUEUE);
        let mut watchers = Watchers::default();
        watchers.add(Watcher { console: None, queue: tx }, &[]);
        watchers.snapshot(Snapshot::default());
        watchers.snapshot(Snapshot::default());
        let changed = Snapshot { players: vec![PlayerRow { name: "Bravo".into(), ..PlayerRow::default() }], ..Snapshot::default() };
        watchers.snapshot(changed);
        let mut got = 0;
        while rx.try_recv().is_ok() {
            got += 1;
        }
        assert_eq!(got, 2);
    }
}
