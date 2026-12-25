//! status.json: what a server writes about itself in `data/<server>/status.json`. Read for every server (its age is
//! what the Superintendent's `Input::Status` and the keepalive take), and for a server with no console (no `[rcon]`
//! password) it stands in for the console: [`StatusFeed`]. Ported from the Python version's `servers/statusclient.py`
//! and `read_status` (`servers/logs.py`).
//!
//! **Its cadence, as measured:** Project Reclaimer 0.10.9 rewrites it when anything changes and about once a minute
//! otherwise (the beta.2 tests, 25 November 2026), not every 5 s as the Python version's comments said for months
//! (X9). So nothing is judged on one stale read (X1): a server counts as there while its file is under
//! [`superintendent::FRESH`] (150 s) old, and [`Cadence`] measures each server's own writes for the keepalive's
//! floor (X2).
//!
//! **Guarded (D31):** [`READER`] was verified against 0.10.12's file (2 December 2026: a server of its own on this
//! PC, in its lobby and with a headless player in a game) and 0.10.15's (23 December 2026: the same, and combat bots
//! playing). A field, a state or phase word or a player's field it
//! doesn't know is [`Status::unexpected`]; it still reads the rest, and the service marks what it shows unverified.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value};
use superintendent::jiff::{SignedDuration, Timestamp};
use superintendent::{FRESH, Game, GamePhase};
use surfaces::{Fields, Reader, Unexpected, Version};

/// The status.json reader.
pub static READER: Reader = Reader {
    id: "status.json",
    name: "status.json reader",
    reads: "each server's data/<server>/status.json",
    verified: &[Version::new(0, 10, 9), Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// Its fields, as 0.10.12 and 0.10.15 write them (`next_games` when its game queue has any, as its `RCON.md` says;
/// `memory` once a game has been played, 0.10.12 and 0.10.15, seen 23 December 2026; `bots`, 0.10.15's combat bots).
pub const FIELDS: Fields = Fields {
    place: "status.json",
    known: &[
        "name", "address", "map", "mode", "state", "players", "max_players", "pid", "updated", "reported",
        "combat_bots", "bots", "game", "played", "queue_mode", "next_games", "phase", "phase_since", "health", "memory",
    ],
};
/// A player's.
pub const PLAYER_FIELDS: Fields =
    Fields { place: "a player in status.json", known: &["number", "name", "id", "handle", "address", "admin"] };
/// Its `health`'s (the console's `health` reply, with the same fields: 0.10.13's where the frame's time goes and what
/// the game holds too).
pub const HEALTH_FIELDS: Fields = Fields {
    place: "status.json's health",
    known: &[
        "version", "uptime_seconds", "phase", "players", "max_players", "frame_rate", "frame_ms_p50", "frame_ms_p99",
        "frame_ms_max", "upload_bytes_per_second", "download_bytes_per_second", "memory_mb", "ticks_per_second",
        "game_tick_rate", "frames_played_0_ticks_percent", "frames_played_1_tick_percent",
        "frames_played_2_plus_ticks_percent", "tick_ms_p50", "tick_ms_p99", "tick_ms_max", "frame_area_ms",
        "seconds_behind_last_minute", "falling_behind", "effective", "frame_area_p50_ms", "frame_area_p99_ms",
        "frame_area_share_percent", "frame_part_ms", "game_thread_cpu_percent", "objects", "objects_most",
        "projectiles", "projectiles_most", "ai_actors", "ai_actors_most",
    ],
};
/// Its `state` words (0.10.9 and 0.10.12; `voting` is a playlist server's ballot before each game, seen on 0.10.12 on
/// 3 December 2026).
pub const STATES: [&str; 6] = ["lobby", "voting", "countdown", "loading", "playing", "post-game"];
/// Its `phase` words (the console's `server_phase`).
pub const PHASES: [&str; 6] = ["lobby", "voting", "countdown", "loading", "in_game", "post_game"];
/// Failed reads in a row that say the file can't be read, not caught mid-write: 15 s at the 5 s look.
pub const UNREADABLE_AFTER: u32 = 3;

/// How often status.json is read for a server with a console: its age only.
pub const READ_EVERY: Duration = Duration::from_secs(5);
/// How often it's read for a server with no console, where it stands in for the console: a change is in it at once.
pub const READ_EVERY_WITHOUT_CONSOLE: Duration = Duration::from_secs(2);
/// Why a server is watched through its status.json.
pub const NO_CONSOLE: &str = "it has no console: there's no [rcon] password in its dedicated.toml";

/// One player in status.json.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusPlayer {
    /// Their number on the server.
    pub number: u32,
    /// Their name (empty when not known yet).
    pub name: String,
    /// Their player ID or network key, lower case.
    pub id: String,
    /// One of the server's admins.
    pub admin: bool,
}

/// What a status.json says. Every field is optional: a version that leaves one out, or writes it oddly, still reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// When the server wrote it (its own `updated`, Unix seconds).
    pub updated: Option<Timestamp>,
    /// Where players join.
    pub address: Option<String>,
    /// The process that wrote it.
    pub pid: Option<u32>,
    /// Its `state`, in the console's phase words but for a few (`lobby`, `post-game`): see [`console_phase`].
    pub state: Option<String>,
    /// The server's own `phase` (`lobby`, `vote`, `countdown`, `loading`, `in_game`, `post_game`).
    pub phase: Option<String>,
    /// The map.
    pub map: Option<String>,
    /// The mode.
    pub mode: Option<String>,
    /// Who's on, by number.
    pub players: Vec<StatusPlayer>,
    /// How many it takes.
    pub max_players: Option<u32>,
    /// `health.version`: the program's version.
    pub version: Option<String>,
    /// What it holds that this reader doesn't know (D31): a field, a word, a shape. Read around, never guessed at.
    pub unexpected: Vec<Unexpected>,
}

/// Why a status.json couldn't be read this time. Each is "nothing, try again next time": the server may be writing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Not UTF-8.
    NotText,
    /// Not JSON, or cut short (caught mid-write).
    NotJson(String),
    /// JSON, but not the server's object.
    NotAnObject,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreadable::NotText => f.write_str("it isn't UTF-8 text"),
            Unreadable::NotJson(error) => write!(f, "it isn't JSON, or it was caught mid-write ({error})"),
            Unreadable::NotAnObject => f.write_str("it's JSON, but not the server's object"),
        }
    }
}

fn string(fields: &Map<String, Value>, key: &str) -> Option<String> {
    match fields.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn whole(value: Option<&Value>) -> Option<u32> {
    match value {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64)),
        Some(Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
    .and_then(|n| u32::try_from(n).ok())
}

fn seconds(value: Option<&Value>) -> Option<Timestamp> {
    let Value::Number(n) = value? else { return None };
    let seconds = n.as_f64()?;
    let duration = SignedDuration::try_from_secs_f64(seconds).ok()?;
    Timestamp::from_duration(duration).ok()
}

impl Status {
    /// Reads a status.json's bytes. Missing fields read as `None`; anything that isn't a whole JSON object (half
    /// written, not UTF-8, a list) is [`Unreadable`]: nothing this time.
    pub fn parse(bytes: &[u8]) -> Result<Status, Unreadable> {
        let text = std::str::from_utf8(bytes).map_err(|_| Unreadable::NotText)?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let value: Value = serde_json::from_str(text).map_err(|e| Unreadable::NotJson(e.to_string()))?;
        let Value::Object(fields) = value else { return Err(Unreadable::NotAnObject) };
        let unexpected = guarded(&fields);
        let players = match fields.get("players") {
            Some(Value::Array(entries)) => entries
                .iter()
                .filter_map(|entry| {
                    let Value::Object(player) = entry else { return None };
                    let number = match player.get("number") {
                        None => 0,
                        some => whole(some)?, // one that isn't a number is skipped
                    };
                    Some(StatusPlayer {
                        number,
                        name: string(player, "name").unwrap_or_default(),
                        id: string(player, "id").unwrap_or_default().to_lowercase(),
                        admin: player.get("admin").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let version = match fields.get("health") {
            Some(Value::Object(health)) => string(health, "version"),
            _ => None,
        };
        Ok(Status {
            updated: seconds(fields.get("updated")),
            address: string(&fields, "address"),
            pid: whole(fields.get("pid")).filter(|pid| *pid > 0),
            state: string(&fields, "state"),
            phase: string(&fields, "phase"),
            map: string(&fields, "map"),
            mode: string(&fields, "mode"),
            players,
            max_players: whole(fields.get("max_players")),
            version,
            unexpected,
        })
    }

    /// How old it is at `now`: since the server wrote it (zero for a time ahead of the clock); `None` without an
    /// `updated`.
    pub fn age(&self, now: Timestamp) -> Option<Duration> {
        let updated = self.updated?;
        Some(Duration::try_from(now.duration_since(updated)).unwrap_or(Duration::ZERO))
    }

    /// Written lately enough to say the server is there ([`FRESH`]: 0.10.9 writes it about once a minute).
    pub fn is_fresh(&self, now: Timestamp) -> bool {
        self.age(now).is_some_and(|age| age <= FRESH)
    }

    /// Its phase, as the console's `phase` events name it.
    pub fn console_phase(&self) -> GamePhase {
        console_phase(self.state.as_deref(), self.phase.as_deref())
    }

    /// Its game, as the Superintendent's `Input::Game` takes it.
    pub fn game(&self) -> Game {
        Game { phase: self.console_phase(), map: self.map.clone(), mode: self.mode.clone() }
    }
}

/// What a status.json holds that [`READER`] doesn't know.
fn guarded(fields: &Map<String, Value>) -> Vec<Unexpected> {
    let mut found = FIELDS.check(fields.keys().map(String::as_str));
    for (key, words, what) in [("state", &STATES, "state word in status.json"), ("phase", &PHASES, "phase word in status.json")] {
        if let Some(Value::String(word)) = fields.get(key)
            && !word.is_empty()
            && !words.contains(&word.as_str())
        {
            found.push(Unexpected::kind(what, word));
        }
    }
    match fields.get("players") {
        None | Some(Value::Null) => {}
        Some(Value::Array(players)) => {
            for player in players {
                match player {
                    Value::Object(player) => found.extend(PLAYER_FIELDS.check(player.keys().map(String::as_str))),
                    _ => found.push(Unexpected::shape("a player in status.json isn't a JSON object")),
                }
            }
        }
        Some(_) => found.push(Unexpected::shape("status.json's players isn't a list")),
    }
    match fields.get("health") {
        None | Some(Value::Null) => {}
        Some(Value::Object(health)) => found.extend(HEALTH_FIELDS.check(health.keys().map(String::as_str))),
        Some(_) => found.push(Unexpected::shape("status.json's health isn't a JSON object")),
    }
    found.sort();
    found.dedup();
    found
}

/// status.json's words in the console's (`no_game`, `playing`, `finished`), as 0.10.9 writes them: state `lobby`,
/// `countdown`, `playing`, `post-game`; phase `lobby`, `countdown`, `in_game`, `post_game` (the beta.2 tests). Its
/// `state` comes first; its own `phase` only when there's no state. A word it doesn't know is taken as it is.
/// ("post-game" was once taken as it was, so a game's end was seen only once the lobby came back.)
pub fn console_phase(state: Option<&str>, phase: Option<&str>) -> GamePhase {
    match state.filter(|s| !s.is_empty()) {
        Some("lobby" | "voting" | "countdown" | "loading") => GamePhase::NoGame,
        Some("post-game" | "post_game") => GamePhase::Finished,
        Some(word) => GamePhase::from_word(word),
        None => match phase {
            Some("in_game") => GamePhase::Playing,
            Some("post_game") => GamePhase::Finished,
            _ => GamePhase::NoGame,
        },
    }
}

/// One look at a status.json.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // one reading at a time, handed on at once and never kept in a collection
pub enum Reading {
    /// Not there.
    Missing,
    /// There, but not readable this time (caught mid-write, say): nothing new, try again next time.
    Unreadable(String),
    /// What it says.
    Read(Status),
}

/// The biggest status.json read: anything bigger isn't the server's.
pub const LARGEST: u64 = 4 * 1024 * 1024;

/// Reads `path` once, opened with every share flag ([`serverlog::open_shared`]) so the server can always replace
/// it.
pub fn read(path: &Path) -> Reading {
    let file = match serverlog::open_shared(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Reading::Missing,
        Err(error) => return Reading::Unreadable(error.to_string()),
    };
    let mut bytes = Vec::new();
    if let Err(error) = file.take(LARGEST).read_to_end(&mut bytes) {
        return Reading::Unreadable(error.to_string());
    }
    match Status::parse(&bytes) {
        Ok(status) => Reading::Read(status),
        Err(why) => Reading::Unreadable(why.to_string()),
    }
}

/// What the feed says, as the console would have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Fresh, written by a process that runs: up, as if its console signed in. Whoever is on already is in the
    /// file, not a join. The service logs "watched through its status.json: " and [`NO_CONSOLE`].
    Connected {
        /// `health.version`.
        version: Option<String>,
    },
    /// Its game changed phase (the Superintendent's `Input::Game`).
    Phase(Game),
    /// A player came on.
    Join {
        /// Their number.
        number: u32,
        /// Their player ID or network key.
        id: String,
        /// Their name.
        name: String,
        /// An admin.
        admin: bool,
    },
    /// A player left (or someone else has their number now).
    Leave {
        /// Their number.
        number: u32,
        /// Their player ID or network key.
        id: String,
    },
    /// Stale, gone, or written by a process that has ended: as if its console dropped.
    Disconnected,
}

/// A server with no console, watched through its status.json: what changes in the file becomes the console's own
/// events, so "after this game", "nobody on" and the live picture work as they do with a console.
#[derive(Clone, Debug, Default)]
pub struct StatusFeed {
    last: Option<Status>,
    connected: bool,
    phase: Option<GamePhase>,
    /// Player number -> ID, as last seen.
    ids: BTreeMap<u32, String>,
    version: Option<String>,
}

impl StatusFeed {
    /// A feed that has seen nothing yet.
    pub fn new() -> StatusFeed {
        StatusFeed::default()
    }

    /// Up: its file fresh and its process running.
    pub fn connected(&self) -> bool {
        self.connected
    }

    /// `health.version`, as read when it came up.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// The last good reading.
    pub fn status(&self) -> Option<&Status> {
        self.last.as_ref()
    }

    /// Players on, while up.
    pub fn players(&self) -> Option<u32> {
        self.connected.then(|| u32::try_from(self.ids.len()).unwrap_or(u32::MAX))
    }

    /// One look at the file, at `now` on the wall clock. `alive` says whether a process number runs (a check that
    /// can't tell says yes). A reading caught mid-write changes nothing: the last good one is judged again.
    pub fn read(&mut self, reading: Reading, alive: &dyn Fn(u32) -> bool, now: Timestamp) -> Vec<Seen> {
        match reading {
            Reading::Missing => self.last = None,
            Reading::Unreadable(_) => {}
            Reading::Read(status) => self.last = Some(status),
        }
        let fresh = self.last.as_ref().is_some_and(|s| s.is_fresh(now) && s.pid.is_none_or(alive));
        if !fresh {
            return self.lost();
        }
        let Some(status) = self.last.as_ref() else { return self.lost() };
        let players: BTreeMap<u32, &StatusPlayer> = status.players.iter().map(|p| (p.number, p)).collect();
        if !self.connected {
            // Whoever is on already is read by the live picture's refresh, not joined
            self.connected = true;
            self.phase = Some(status.console_phase());
            self.ids = players.iter().map(|(n, p)| (*n, p.id.clone())).collect();
            self.version = status.version.clone();
            return vec![Seen::Connected { version: self.version.clone() }];
        }
        let mut out = Vec::new();
        let phase = status.console_phase();
        if self.phase.as_ref() != Some(&phase) {
            self.phase = Some(phase);
            out.push(Seen::Phase(status.game()));
        }
        let gone: Vec<u32> = self.ids.keys().filter(|n| !players.contains_key(n)).copied().collect();
        for number in gone {
            if let Some(id) = self.ids.remove(&number) {
                out.push(Seen::Leave { number, id });
            }
        }
        for (number, player) in players {
            if self.ids.get(&number) != Some(&player.id) {
                if let Some(before) = self.ids.insert(number, player.id.clone()) {
                    // someone else has the number now: the one before left
                    out.push(Seen::Leave { number, id: before });
                }
                out.push(Seen::Join { number, id: player.id.clone(), name: player.name.clone(), admin: player.admin });
            }
        }
        out
    }

    /// The feed stops (the server is forgotten, or Huragok closes): a connection it had is gone.
    pub fn stop(&mut self) -> Vec<Seen> {
        self.lost()
    }

    fn lost(&mut self) -> Vec<Seen> {
        if !self.connected {
            return Vec::new();
        }
        self.connected = false;
        self.ids.clear();
        self.phase = None;
        vec![Seen::Disconnected]
    }
}

/// Rewrites remembered for the cadence (X5).
pub const CADENCE_KEPT: usize = 32;
/// Rewrites needed before a measurement counts.
pub const CADENCE_NEEDS: usize = 8;

/// How often a server rewrites its status.json, measured from the `updated` of each read: the gap most of its
/// rewrites come within (nine in ten of the last [`CADENCE_KEPT`]), so a freeze now and then doesn't stretch it. Kept
/// across runs (it's the program's habit); a gap across a new run isn't one.
#[derive(Clone, Debug, Default)]
pub struct Cadence {
    last: Option<Timestamp>,
    gaps: VecDeque<Duration>,
}

impl Cadence {
    /// Nothing measured yet.
    pub fn new() -> Cadence {
        Cadence::default()
    }

    /// A reading's `updated`: a new value is a rewrite.
    pub fn observe(&mut self, updated: Timestamp) {
        if let Some(last) = self.last {
            if updated <= last {
                return; // the same write read again (or an older one): not a rewrite
            }
            if let Ok(gap) = Duration::try_from(updated.duration_since(last)) {
                if self.gaps.len() >= CADENCE_KEPT {
                    self.gaps.pop_front();
                }
                self.gaps.push_back(gap);
            }
        }
        self.last = Some(updated);
    }

    /// A new run of the server: the gap before its first write isn't the program's cadence.
    pub fn new_run(&mut self) {
        self.last = None;
    }

    /// How often it rewrites the file, once [`CADENCE_NEEDS`] rewrites have been seen.
    pub fn every(&self) -> Option<Duration> {
        if self.gaps.len() < CADENCE_NEEDS {
            return None;
        }
        let mut gaps: Vec<Duration> = self.gaps.iter().copied().collect();
        gaps.sort();
        Some(gaps[(gaps.len() - 1) * 9 / 10])
    }
}
