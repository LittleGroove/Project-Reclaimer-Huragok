//! What a game's report says (the Python version's `servers/stats.py`, `read_game` and `decide`).
//!
//! After each finished game a server sends its report to the stats service: `POST <service>/v1/matches` with
//! `{"report": {...}, "key": ..., "signature": ...}`. The report is the game's own record, by player ID: the map, mode
//! and team scores, and for each player their team, place, score and totals, headshots, best streak, time played,
//! whether they quit, the game's own medals (`"double_kill": 2`), their kills and deaths by weapon, and their kills and
//! deaths against each other player.
//!
//! Who won (decided 3 November 2026): in a team game, the team with the highest score, and a tie when two
//! share it; in free-for-all, first place only. A game with fewer than two sides in it counts for nobody. A player the
//! report doesn't identify is left out, as on the service.
//!
//! Everything here reads a report as the Python version read it: a count that isn't one is 0 (and so is one past what
//! SQLite holds, which once stopped the Python backfill for good), text is cut to its length.

use std::collections::BTreeMap;

use serde_json::{Map, Value};
use surfaces::{Reader, Unexpected, Version};

/// The game report reader (D31): what the stats relay reads of each report as it passes through. Its fields are the
/// ones the Python version read of live servers' reports since 0.10.0, checked against the 0.10.12 program's own
/// report fields (its field names: `game_id`, `map_title`, `team_game`, `ranked`, `started_at`, `ended_at`,
/// `team_scores`, `best_streak`, `time_played`, `medals`, `objectives`, `versus`, `attendance`, `signed_at`). A real
/// 0.10.12 report wasn't seen here: headless players aren't identified players, and a server reports only a game with
/// two or more ("[stats] game not reported: fewer than two identified players", 3 December 2026). So it judges the
/// shapes it reads ([`check`]), never a field it doesn't read.
pub static READER: Reader = Reader {
    id: "game reports",
    name: "game report reader",
    reads: "each game's report as the stats relay passes it on",
    verified: &[Version::new(0, 10, 12)],
};

/// The stats service's path for a finished game's report.
pub const MATCHES: &str = "/v1/matches";
/// The counts each player's part has.
pub const TOTALS: [&str; 8] = ["score", "kills", "deaths", "assists", "betrayals", "suicides", "headshots", "best_streak"];
/// What each weapon's counts are.
pub const BY_WEAPON: [&str; 5] = ["kills", "deaths", "headshots", "betrayals", "suicides"];

/// How a game went for a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Their team had the highest score, or (free-for-all) they came first.
    Win,
    /// They didn't.
    Loss,
    /// Their team shared the highest score.
    Tie,
    /// The game counts for nobody (fewer than two sides), or they had no team in a team game.
    None,
}

impl Outcome {
    /// The word kept for it (`game_players.result`).
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Win => "win",
            Outcome::Loss => "loss",
            Outcome::Tie => "tie",
            Outcome::None => "none",
        }
    }
}

/// A weapon's counts for one player in one game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponCounts {
    /// Kills with it.
    pub kills: i64,
    /// Deaths to it.
    pub deaths: i64,
    /// Headshots with it.
    pub headshots: i64,
    /// Team kills with it.
    pub betrayals: i64,
    /// Suicides with it.
    pub suicides: i64,
}

/// One player's part in a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Their player ID, as Huragok keeps it (64 letters and digits, lower case).
    pub player_id: String,
    /// The name they played under.
    pub name: String,
    /// Their team (team games only).
    pub team: Option<i64>,
    /// Their place.
    pub place: i64,
    /// Score, kills, deaths, assists, betrayals, suicides, headshots, best streak ([`TOTALS`]'s order).
    pub totals: [i64; 8],
    /// Seconds played.
    pub seconds: i64,
    /// Whether they quit.
    pub quit: bool,
    /// How it went for them.
    pub result: Outcome,
    /// Each medal they earned, and how many (only those earned).
    pub medals: Vec<(String, i64)>,
    /// Each weapon they used, with its counts (only those with any).
    pub weapons: Vec<(String, WeaponCounts)>,
    /// Kills on and deaths to each other player (by their player ID).
    pub versus: Vec<(String, i64, i64)>,
}

impl Part {
    /// One of their totals by name ([`TOTALS`]).
    pub fn total(&self, name: &str) -> i64 {
        TOTALS.iter().position(|key| *key == name).map_or(0, |at| self.totals[at])
    }
}

/// A game, as its report has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The game's own ID.
    pub game_id: String,
    /// The map's file name.
    pub map: String,
    /// The map's title.
    pub map_title: String,
    /// The game variant.
    pub variant: String,
    /// The mode.
    pub mode: String,
    /// A team game.
    pub team_game: bool,
    /// Ranked.
    pub ranked: bool,
    /// When it started (0: not said).
    pub started: i64,
    /// When it ended (0: not said).
    pub ended: i64,
    /// Each team's score.
    pub scores: BTreeMap<i64, i64>,
    /// A team's number, `tie`, or `""` (free-for-all, or nobody).
    pub winner: String,
    /// Everyone the report identifies.
    pub players: Vec<Part>,
}

/// The largest whole number SQLite keeps: a count past it (one gone round from 0) is read as 0.
const LARGEST: i64 = i64::MAX;

/// A count as the report gives it: anything else is 0, and so is one no count could be (the Python version's `_int`).
pub fn count(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                // Python's bounds are -LARGEST..=LARGEST: i64::MIN is one past them
                if whole >= -LARGEST { whole } else { 0 }
            } else if number.as_u64().is_some() {
                0 // past i64: a count gone round
            } else {
                let float = number.as_f64().unwrap_or(0.0);
                // Strictly inside ±2^63: every float there is a whole number Python's int() keeps
                if float.is_finite() && float > -9_223_372_036_854_775_808.0 && float < 9_223_372_036_854_775_808.0 {
                    float.trunc() as i64
                } else {
                    0
                }
            }
        }
        _ => 0,
    }
}

/// Text as the report gives it, cut to `longest` characters: a number is its text, anything else nothing (the Python
/// version's `_text`).
pub fn text(value: Option<&Value>, longest: usize) -> String {
    let whole = match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => return String::new(),
    };
    whole.chars().take(longest).collect()
}

/// A player ID as a report going by gives it: a whole one (64 letters and digits, any case), else nobody.
pub fn live_id(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    (lower.len() == 64 && lower.bytes().all(|b| b.is_ascii_hexdigit())).then_some(lower)
}

/// What Python's `str(value or "")` makes of an ID: text as it is, a number as its text, anything empty or false "".
fn id_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) if number.as_f64() != Some(0.0) => number.to_string(),
        Some(Value::Bool(true)) => "True".into(),
        _ => String::new(),
    }
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// What a report's request body (`{"report": {...}, "key", "signature"}`) holds in a shape the reader doesn't read:
/// a report that isn't an object or names no game, players that aren't a list of objects, team scores, medals,
/// weapons or head-to-heads that aren't what [`read_game`] reads. Read around, never guessed at (D31).
pub fn check(body: &Value) -> Vec<Unexpected> {
    let place = "a game report";
    let Some(report) = body.get("report") else {
        return vec![Unexpected::shape(format!("{place}'s request has no report"))];
    };
    let Value::Object(report) = report else { return vec![Unexpected::shape(format!("{place} isn't a JSON object"))] };
    let mut found = Vec::new();
    if text(report.get("game_id"), 120).is_empty() {
        found.push(Unexpected::shape(format!("{place} names no game_id")));
    }
    if report.get("team_scores").is_some_and(|v| !v.is_object() && !v.is_null()) {
        found.push(Unexpected::shape(format!("{place}'s team_scores isn't a JSON object")));
    }
    match report.get("players") {
        Some(Value::Array(players)) => {
            for player in players {
                let Value::Object(player) = player else {
                    found.push(Unexpected::shape(format!("a player in {place} isn't a JSON object")));
                    continue;
                };
                for key in ["medals", "weapons", "versus"] {
                    match player.get(key) {
                        None | Some(Value::Null) => {}
                        Some(Value::Object(inner)) if key == "medals" || inner.values().all(Value::is_object) => {}
                        Some(_) => found.push(Unexpected::shape(format!("a player's {key} in {place} isn't what it reads"))),
                    }
                }
            }
        }
        _ => found.push(Unexpected::shape(format!("{place}'s players isn't a list"))),
    }
    found.sort();
    found.dedup();
    found
}

/// Whether Python's `str(key).isdecimal()` holds for a team's number (ASCII digits: what servers send).
fn decimal(key: &str) -> Option<i64> {
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_digit())).then(|| key.parse().unwrap_or(0))
}

/// What a report says of its game, or `None` if it isn't one. `ids` turns the report's player IDs into Huragok's
/// ([`live_id`] for a report going by; the Python version's copies need their stand-ins turned back): a player it
/// gives `None` for is left out.
pub fn read_game(report: &Value, ids: &dyn Fn(&str) -> Option<String>) -> Option<Game> {
    let report = report.as_object()?;
    if text(report.get("game_id"), 120).is_empty() {
        return None;
    }
    let given = report.get("players")?.as_array()?;
    let team_game = truthy(report.get("team_game"));
    let mut scores = BTreeMap::new();
    if let Some(teams) = object(report.get("team_scores")) {
        for (team, score) in teams {
            if let Some(team) = decimal(team) {
                scores.insert(team, count(Some(score)));
            }
        }
    }
    let mut players = Vec::new();
    for one in given {
        let Some(one) = one.as_object() else { continue };
        let Some(player_id) = ids(&id_text(one.get("id"))) else { continue };
        let team = match one.get("team") {
            Some(number @ Value::Number(_)) if team_game => Some(count(Some(number))),
            Some(Value::Bool(_)) if team_game => Some(0), // Python's bool is an int: True and False both read 0
            _ => None,
        };
        let mut part = Part {
            name: text(one.get("name"), 64),
            team,
            place: count(one.get("place")),
            totals: TOTALS.map(|key| count(one.get(key))),
            seconds: count(one.get("time_played")),
            quit: truthy(one.get("quit")),
            result: Outcome::None,
            medals: Vec::new(),
            weapons: Vec::new(),
            versus: Vec::new(),
            player_id,
        };
        if let Some(medals) = object(one.get("medals")) {
            for (medal, earned) in medals {
                let earned = count(Some(earned));
                if earned > 0 {
                    put(&mut part.medals, cut(medal, 64), earned);
                }
            }
        }
        if let Some(weapons) = object(one.get("weapons")) {
            for (weapon, counts) in weapons {
                let Some(counts) = counts.as_object() else { continue };
                let [kills, deaths, headshots, betrayals, suicides] = BY_WEAPON.map(|key| count(counts.get(key)));
                if [kills, deaths, headshots, betrayals, suicides].iter().any(|n| *n != 0) {
                    put(&mut part.weapons, cut(weapon, 64), WeaponCounts { kills, deaths, headshots, betrayals, suicides });
                }
            }
        }
        if let Some(versus) = object(one.get("versus")) {
            for (other, counts) in versus {
                let Some(other_id) = ids(other) else { continue };
                let Some(counts) = counts.as_object() else { continue };
                if other_id != part.player_id {
                    let entry = (count(counts.get("kills")), count(counts.get("deaths")));
                    match part.versus.iter_mut().find(|(id, _, _)| *id == other_id) {
                        Some(found) => (found.1, found.2) = entry,
                        None => part.versus.push((other_id, entry.0, entry.1)),
                    }
                }
            }
        }
        players.push(part);
    }
    let mut game = Game {
        game_id: text(report.get("game_id"), 64),
        map: text(report.get("map"), 64),
        map_title: text(report.get("map_title"), 120),
        variant: text(report.get("variant"), 120),
        mode: text(report.get("mode"), 64),
        team_game,
        ranked: truthy(report.get("ranked")),
        started: count(report.get("started_at")),
        ended: count(report.get("ended_at")),
        scores,
        winner: String::new(),
        players,
    };
    decide(&mut game);
    Some(game)
}

/// Python's truth of a JSON value.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn cut(text: &str, longest: usize) -> String {
    text.chars().take(longest).collect()
}

/// A key's value, the later one winning where two keys were cut to the same text (as a Python dict keeps it).
fn put<T>(list: &mut Vec<(String, T)>, key: String, value: T) {
    match list.iter_mut().find(|(kept, _)| *kept == key) {
        Some(found) => found.1 = value,
        None => list.push((key, value)),
    }
}

/// Who won, and how it went for each player (decided 3 November 2026): a team game's highest score wins,
/// and two sharing it tie; in free-for-all only first place wins. Fewer than two sides in it: nobody.
pub fn decide(game: &mut Game) {
    if game.team_game {
        let mut sides: Vec<i64> = game.players.iter().filter_map(|part| part.team).collect();
        sides.sort_unstable();
        sides.dedup();
        if sides.len() < 2 {
            return;
        }
        let playing: Vec<(i64, i64)> = sides.iter().map(|team| (*team, game.scores.get(team).copied().unwrap_or(0))).collect();
        let best = playing.iter().map(|(_, score)| *score).max().unwrap_or(0);
        let top: Vec<i64> = playing.iter().filter(|(_, score)| *score == best).map(|(team, _)| *team).collect();
        game.winner = if top.len() == 1 { top[0].to_string() } else { "tie".into() };
        for part in &mut game.players {
            part.result = match part.team {
                None => Outcome::None,
                Some(team) if game.winner == team.to_string() => Outcome::Win,
                Some(team) if top.contains(&team) => Outcome::Tie,
                Some(_) => Outcome::Loss,
            };
        }
        return;
    }
    if game.players.len() < 2 {
        return;
    }
    for part in &mut game.players {
        part.result = if part.place == 1 { Outcome::Win } else { Outcome::Loss };
    }
}

/// The month a time falls in, UTC, as `yyyymm`: what `versus` is summed by.
pub fn month_of(seconds: i64) -> i64 {
    let (year, month, _) = civil(seconds);
    year * 100 + month
}

/// A time's date, UTC: (year, month, day). Howard Hinnant's `civil_from_days`.
pub fn civil(seconds: i64) -> (i64, i64, i64) {
    let days = seconds.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_count_is_read_as_python_read_it() {
        let read = |v: Value| count(Some(&v));
        assert_eq!(read(json!(12)), 12);
        assert_eq!(read(json!(12.9)), 12);
        assert_eq!(read(json!(-3.7)), -3);
        assert_eq!(read(json!("many")), 0);
        assert_eq!(read(json!(true)), 0);
        assert_eq!(read(json!(18_446_744_073_709_551_611u64)), 0, "2^64 - 5: a count gone round");
        assert_eq!(read(json!(i64::MIN)), 0, "one past Python's bounds");
        assert_eq!(read(json!(9.3e18)), 0);
        assert_eq!(count(None), 0);
    }

    #[test]
    fn a_report_in_the_shapes_it_reads_is_quiet_and_another_shape_is_named() {
        let fine = json!({"report": {"game_id": "g-1", "team_scores": {"0": 50}, "players": [
            {"id": "a", "medals": {"double_kill": 2}, "weapons": {"br": {"kills": 3}}, "versus": {"b": {"kills": 1}},
             "objectives": {"flag_captures": 1}, "attendance": {"signed_at": 5}}]}, "key": "k", "signature": "s"});
        assert_eq!(check(&fine), vec![], "fields it doesn't read are never judged");
        assert_eq!(check(&json!({"key": "k"})), vec![Unexpected::shape("a game report's request has no report")]);
        let odd = json!({"report": {"team_scores": [1], "players": [{"medals": [1], "weapons": {"br": 3}}, 7]}});
        assert_eq!(
            check(&odd),
            vec![
                Unexpected::shape("a game report names no game_id"),
                Unexpected::shape("a game report's team_scores isn't a JSON object"),
                Unexpected::shape("a player in a game report isn't a JSON object"),
                Unexpected::shape("a player's medals in a game report isn't what it reads"),
                Unexpected::shape("a player's weapons in a game report isn't what it reads"),
            ]
        );
        assert_eq!(check(&json!({"report": {"game_id": "g", "players": {}}})), vec![Unexpected::shape("a game report's players isn't a list")]);
    }

    #[test]
    fn the_month_is_the_utc_one() {
        assert_eq!(month_of(1_793_500_000), 202_611, "2026-11-01");
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(951_782_400), (2000, 2, 29));
        assert_eq!(month_of(1_798_761_599), 202_612, "the last second of 2026");
        assert_eq!(month_of(1_798_761_600), 202_701);
    }
}
