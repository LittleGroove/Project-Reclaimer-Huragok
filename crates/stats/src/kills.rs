//! Each game's kill feed (the Python version's `stats.py`, its `phase`, `kill`, `_who` and `_keep_kills`): who killed
//! whom, when and with what, from the console's `kill` events, kept with the game once its report comes, for its
//! Carnage Report (decided 3 November 2026: a feed of every kill would be more than Discord lets a channel
//! take; a game's own list, to look at, isn't). Kept 14 days (`game_kills`). **Each kill's live medals go with it**
//! (decided 4 December 2026: medals go in the kill feed, not lines of their own): a row's seventh
//! item, the medals' keys, when it earned any. **And its weapon's tag path** when the console named one (0.10.14 on:
//! the `kill` event's `weapon`, seen on 0.10.15 on 23 December 2026): a row's eighth item, after the medals (none or
//! some), so a mod's weapon the report byte doesn't name is named by its tag.
//!
//! A kill names engine numbers; the console's `players` reply says whose they are. A report can come after the next
//! game has begun, so each report takes its own game's kills by when they were (the Python version's audit 0.6.1, 1.4:
//! it took the next game's first kills and lost its own).

use std::collections::HashMap;

use db::rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::{Map, Value, json};

use crate::report::Game;
use crate::weapons::{How, how};
use crate::{pack, unpack};

/// One game's kills, at most: a 60-minute Huge Battles game had 4,119.
pub const MOST_KILLS: usize = 50_000;
/// Seconds either side of a report's start and end that its kills may fall in.
pub const KILL_SLACK: f64 = 3.0;
/// How long a game's kill feed is kept.
pub const KEPT_SECONDS: i64 = 14 * 86_400;
/// The phases a game is on in: a new `playing` after any of these is a new round, not a new game.
pub const GAME_ON: [&str; 3] = ["playing", "round_over", "between_rounds"];

/// A kill as the console said it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kill {
    /// When it was heard, seconds since 1970.
    pub at: f64,
    /// The killer's engine number ("" for none).
    pub killer: String,
    /// The victim's.
    pub victim: String,
    /// Its report byte.
    pub report: Value,
    /// The medals its killer earned by it, live (`stats::medals`), by their keys (`double_kill`).
    pub medals: Vec<String>,
    /// Its weapon's tag path, when the console said it (0.10.14 on): `objects\weapons\rifle\assault_rifle\assault_rifle`.
    pub weapon: Option<String>,
}

/// One server's kills, between its games.
#[derive(Clone, Debug, Default)]
pub struct KillFeed {
    kills: Vec<Kill>,
    before: Vec<Kill>,
    engines: HashMap<String, (String, String)>,
    /// Each engine number's team, when its game has teams (for live medals: a betrayal earns none).
    teams: HashMap<String, String>,
    was: String,
}

fn engine_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

impl KillFeed {
    /// A new feed.
    pub fn new() -> KillFeed {
        KillFeed::default()
    }

    /// The game's phase: a new game (not a new round of it) puts the kills so far aside, until their report comes.
    /// True when a new game began: who's who is worth reading again.
    pub fn phase(&mut self, phase: &str) -> bool {
        let new = phase == "playing" && !GAME_ON.contains(&self.was.as_str());
        if new {
            self.before = std::mem::take(&mut self.kills);
        }
        self.was = phase.to_string();
        new
    }

    /// A kill, heard at `at`. True when it names an engine number not known yet: who's who is worth reading again.
    pub fn kill(&mut self, at: f64, data: &Map<String, Value>) -> bool {
        self.kill_earning(at, data, Vec::new())
    }

    /// A kill, heard at `at`, with the medals its killer earned by it (their keys), kept beside it.
    pub fn kill_earning(&mut self, at: f64, data: &Map<String, Value>, medals: Vec<String>) -> bool {
        if self.kills.len() >= MOST_KILLS {
            return false;
        }
        let kill = Kill {
            at,
            killer: engine_text(data.get("killer")),
            victim: engine_text(data.get("victim")),
            report: data.get("report").cloned().unwrap_or(Value::Null),
            medals,
            weapon: data.get("weapon").and_then(Value::as_str).map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_string),
        };
        let unknown = [&kill.killer, &kill.victim].iter().any(|engine| !engine.is_empty() && !self.engines.contains_key(*engine));
        self.kills.push(kill);
        unknown
    }

    /// The console's `players` reply: each engine number's player and name (players, their guests, and the guests
    /// listed apart).
    pub fn players(&mut self, data: &Value) {
        let mut rows: Vec<&Map<String, Value>> = Vec::new();
        for list in ["players", "guest_players"] {
            rows.extend(data.get(list).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object));
        }
        let guests: Vec<&Map<String, Value>> = rows
            .iter()
            .flat_map(|row| row.get("guest_players").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object))
            .collect();
        rows.extend(guests);
        for row in rows {
            let Some(engine) = row.get("engine_id").filter(|e| !e.is_null()) else { continue };
            let id = engine_text(row.get("id")).to_lowercase();
            let name = engine_text(row.get("name"));
            let engine = engine_text(Some(engine));
            match row.get("team").and_then(Value::as_str).filter(|team| !team.is_empty()) {
                Some(team) => self.teams.insert(engine.clone(), team.to_string()),
                None => self.teams.remove(&engine),
            };
            self.engines.insert(engine, (id, name));
        }
    }

    /// Who an engine number is, as the `players` reply last said: their player ID, name and team (when the game has
    /// teams). `None` for nobody, or one not known yet.
    pub fn who(&self, engine: &str) -> Option<(&str, &str, Option<&str>)> {
        let (id, name) = self.engines.get(engine).filter(|(id, _)| !id.is_empty())?;
        Some((id.as_str(), name.as_str(), self.teams.get(engine).map(String::as_str)))
    }

    /// The kills a game's report is about, taken for its feed, each `[seconds into the game, killer ID, killer's name,
    /// victim ID, victim's name, report byte]`, then the medals it earned (their keys) when it earned any, and its
    /// weapon's tag path when the console named one (after the medals, none or some); the next game's stay for its own
    /// report. `now`: when its report came
    /// (the game's end when it doesn't say).
    pub fn take(&mut self, game: &Game, now: f64) -> Vec<Value> {
        let end = if game.ended != 0 { game.ended as f64 } else { now } + KILL_SLACK;
        let started = game.started as f64;
        let mut pool = std::mem::take(&mut self.before);
        pool.extend(self.kills.iter().cloned());
        let kills: Vec<Kill> =
            pool.into_iter().filter(|kill| kill.at <= end && (game.started == 0 || kill.at >= started - KILL_SLACK)).collect();
        self.kills.retain(|kill| kill.at > end);
        let Some(first) = kills.first() else { return Vec::new() };
        let start = if game.started != 0 { started } else { first.at };
        let nobody = (String::new(), String::new());
        kills
            .iter()
            .filter(|kill| !kill.killer.is_empty() || !kill.victim.is_empty())
            .map(|kill| {
                let (killer_id, killer) = self.engines.get(&kill.killer).unwrap_or(&nobody);
                let (victim_id, victim) = self.engines.get(&kill.victim).unwrap_or(&nobody);
                let at = (kill.at - start).max(0.0).round_ties_even() as i64;
                let mut row = json!([at, killer_id, killer, victim_id, victim, kill.report]);
                if let Some(row) = row.as_array_mut() {
                    if !kill.medals.is_empty() || kill.weapon.is_some() {
                        row.push(json!(kill.medals));
                    }
                    if let Some(weapon) = &kill.weapon {
                        row.push(json!(weapon));
                    }
                }
                row
            })
            .collect()
    }
}

/// A game's kill feed kept, for [`KEPT_SECONDS`] from `now`.
pub fn keep(conn: &Connection, game: i64, rows: &[Value], now: i64) -> Result<()> {
    let text = Value::Array(rows.to_vec()).to_string();
    conn.execute(
        "INSERT OR REPLACE INTO game_kills (game, kills, kept_until) VALUES (?1, ?2, ?3)",
        params![game, pack(text.as_bytes()), now + KEPT_SECONDS],
    )?;
    Ok(())
}

/// The games feed's post carrying this game's kill feed as a file went up at `now`: Discord holds it from then, and
/// the database keeps its own copy 2 days more (D22; `db::retention`). The first post is the one that counts.
pub fn posted(conn: &Connection, game: i64, now: i64) -> Result<()> {
    conn.execute("UPDATE game_kills SET posted = ?2 WHERE game = ?1 AND posted IS NULL", params![game, now])?;
    Ok(())
}

/// One line of a kill feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedLine {
    /// Seconds into the game.
    pub at: i64,
    /// The killer's player ID ("" when nobody knew).
    pub killer_id: String,
    /// The killer's name.
    pub killer: String,
    /// The victim's player ID.
    pub victim_id: String,
    /// The victim's name.
    pub victim: String,
    /// How.
    pub how: How,
    /// The medals its killer earned by it, as the game names them (`Double Kill`): none for a kill feed kept before
    /// 4 December 2026, or one by the Python version.
    pub medals: Vec<String>,
    /// Its weapon's tag path, when the console named one (0.10.14 on).
    pub weapon: Option<String>,
}

impl FeedLine {
    /// What it was made with, as the feed says it: the report byte's words ("Battle Rifle, headshot"), or, for a
    /// weapon the byte doesn't name (a mod's own), its tag's ("Prowler Gun", from `…\prowler_gun`).
    pub fn made_with(&self) -> String {
        match self.weapon.as_deref().map(crate::weapons::name_of_tag).filter(|name| !name.is_empty()) {
            Some(name) if self.how.weapon == "something" => self.how.words_as(&name),
            _ => self.how.words(),
        }
    }
}

/// A game's kill feed (`games.id`), while it's kept: `None` when it's gone or never was.
pub fn feed(conn: &Connection, game: i64) -> Result<Option<Vec<FeedLine>>> {
    let blob: Option<Vec<u8>> = conn.query_row("SELECT kills FROM game_kills WHERE game = ?1", params![game], |row| row.get(0)).optional()?;
    let Some(rows) = blob.and_then(|blob| unpack(&blob)).and_then(|bytes| serde_json::from_slice::<Vec<Value>>(&bytes).ok()) else {
        return Ok(None);
    };
    let text = |row: &Value, at: usize| row.get(at).and_then(Value::as_str).unwrap_or("").to_string();
    Ok(Some(
        rows.iter()
            .map(|row| FeedLine {
                at: row.get(0).and_then(Value::as_i64).unwrap_or(0),
                killer_id: text(row, 1),
                killer: text(row, 2),
                victim_id: text(row, 3),
                victim: text(row, 4),
                how: how(row.get(5).unwrap_or(&Value::Null)),
                medals: row
                    .get(6)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(crate::medals::name_of)
                    .collect(),
                weapon: row.get(7).and_then(Value::as_str).map(str::to_string),
            })
            .collect(),
    ))
}
