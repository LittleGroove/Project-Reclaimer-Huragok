//! The live picture of one server (the Python version's `servers/state.py`, its part the Superintendent needs): who's
//! on, its game's phase and since when, from its console's events and its `status` and `players` replies, or, for a
//! server with no console, from its status.json ([`watchdog::StatusFeed`]). What the watchdog judges, and what tells
//! the machine "nobody on" and "the game ended".

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value};
use superintendent::{Game, GamePhase, Mono};
use watchdog::{Picture, Seat};

/// How often a connected console's state is read again (the Python version's `refresh_seconds`).
pub const REFRESH: Duration = Duration::from_secs(30);

/// One server's live picture.
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// Its console is signed in (with no console: its status.json is fresh, written by a process that runs).
    pub connected: bool,
    /// Its players have been read since the console connected: before that, an empty list says nothing.
    pub players_known: bool,
    /// Who's on, by number.
    pub players: BTreeMap<u32, Seat>,
    /// How many it takes.
    pub max_players: Option<u32>,
    /// Its game's phase.
    pub phase: Option<GamePhase>,
    /// Since when, on the monotonic clock.
    pub phase_since: Option<Mono>,
    /// Its map.
    pub map: Option<String>,
    /// Its mode.
    pub mode: Option<String>,
    /// How long its console took to answer the last refresh.
    pub latency_ms: Option<f64>,
    /// How old its status.json was at the last read.
    pub status_age: Option<Duration>,
    /// The program's version, as it said.
    pub version: Option<String>,
}

fn number(value: Option<&Value>) -> Option<u32> {
    match value? {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

impl Live {
    /// What the watchdog is shown.
    pub fn picture(&self) -> Picture {
        Picture {
            connected: self.connected,
            players_known: self.players_known,
            players: self.players.values().cloned().collect(),
            max_players: self.max_players,
            phase: self.phase.clone(),
            phase_since: self.phase_since,
            map: self.map.clone(),
            latency_ms: self.latency_ms,
            status_age: self.status_age,
        }
    }

    /// Players on, once read since the console connected.
    pub fn count(&self) -> Option<u32> {
        self.players_known.then(|| u32::try_from(self.players.len()).unwrap_or(u32::MAX))
    }

    /// Its console signed in: nothing it said before counts.
    pub fn connected(&mut self, version: Option<String>) {
        self.connected = true;
        self.players_known = false;
        self.players.clear();
        self.version = version;
    }

    /// Its console dropped.
    pub fn disconnected(&mut self) {
        self.connected = false;
        self.players_known = false;
        self.players.clear();
    }

    /// A phase as said (an event, a `status` reply, status.json), at `at`: the game it's for, when it changed.
    pub fn phase_said(&mut self, phase: GamePhase, map: Option<String>, mode: Option<String>, at: Mono) -> Option<Game> {
        let changed = self.phase.as_ref() != Some(&phase) || (map.is_some() && map != self.map);
        if self.phase.as_ref() != Some(&phase) {
            self.phase_since = Some(at);
        }
        self.phase = Some(phase.clone());
        if map.is_some() {
            self.map = map;
        }
        if mode.is_some() {
            self.mode = mode;
        }
        changed.then(|| Game { phase, map: self.map.clone(), mode: self.mode.clone() })
    }

    /// The console's `phase` event.
    pub fn phase_event(&mut self, data: &Map<String, Value>, at: Mono) -> Option<Game> {
        let phase = GamePhase::from_word(data.get("phase").and_then(Value::as_str)?);
        self.phase_said(phase, text(data.get("map")), text(data.get("mode")), at)
    }

    /// A player came on (the console's `join`, or status.json's).
    pub fn join(&mut self, number: u32, id: &str) {
        self.players.insert(number, Seat::new(number, id));
    }

    /// A player left.
    pub fn leave(&mut self, number: u32) {
        self.players.remove(&number);
    }

    /// The console's `join` or `leave` event: whether it was one.
    pub fn player_event(&mut self, name: &str, data: &Map<String, Value>) -> bool {
        let Some(number) = number(data.get("number")) else { return false };
        match name {
            "join" => self.join(number, data.get("id").and_then(Value::as_str).unwrap_or("")),
            "leave" => self.leave(number),
            _ => return false,
        }
        true
    }

    /// The `status` reply's data: the game's phase, map and mode, and how many it takes.
    pub fn status_reply(&mut self, data: &Value, at: Mono) -> Option<Game> {
        if let Some(max) = number(data.get("max_players")) {
            self.max_players = Some(max);
        }
        let phase = GamePhase::from_word(data.get("phase").and_then(Value::as_str)?);
        self.phase_said(phase, text(data.get("map")), text(data.get("mode")), at)
    }

    /// The `players` reply's data: who's on now, and from now on its players are known.
    pub fn players_reply(&mut self, data: &Value) {
        let Some(entries) = data.get("players").and_then(Value::as_array) else { return };
        self.players = entries
            .iter()
            .filter_map(|entry| {
                let number = number(entry.get("number"))?;
                Some((number, Seat::new(number, entry.get("id").and_then(Value::as_str).unwrap_or(""))))
            })
            .collect();
        if let Some(max) = number(data.get("max_players")) {
            self.max_players = Some(max);
        }
        self.players_known = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn players_are_known_only_once_read_since_the_console_connected() {
        let mut live = Live::default();
        live.connected(Some("0.10.10".into()));
        assert_eq!(live.count(), None, "an empty list says nothing yet");
        live.players_reply(&json!({"players": [{"number": 1, "id": "AB"}], "max_players": 16}));
        assert_eq!(live.count(), Some(1));
        live.player_event("leave", json!({"number": 1}).as_object().unwrap());
        assert_eq!(live.count(), Some(0));
        live.disconnected();
        assert_eq!(live.count(), None);
    }

    #[test]
    fn a_phase_is_a_new_game_only_when_it_changes() {
        let mut live = Live::default();
        let at = Mono::from_secs(5);
        let game = live.status_reply(&json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}), at).unwrap();
        assert_eq!(game.phase, GamePhase::Playing);
        assert_eq!(live.phase_since, Some(at));
        assert!(live.status_reply(&json!({"phase": "playing"}), Mono::from_secs(9)).is_none());
        assert_eq!(live.phase_since, Some(at), "since it began, not since it was read again");
        let ended = live.phase_event(json!({"phase": "finished"}).as_object().unwrap(), Mono::from_secs(30)).unwrap();
        assert_eq!((ended.map.as_deref(), ended.mode.as_deref()), (Some("Guardian"), Some("Slayer")));
    }
}
