//! Every game into the database (the Python version's `stats.store`, `store_official` and its backfill): the raw
//! report kept (`game_reports`, zstd), and the game worked out of it into `games`, `game_players`, `game_medals`,
//! `game_weapons` and `versus`, all of it or none. Each game goes in once, by its own ID: a report sent again after a
//! failure changes nothing. The service's answer gives each player's record (`official`), kept where it's newer.
//!
//! The worked-out tables can always be made again from the reports ([`rebuild`]); games older than the raw reports the
//! Python version kept (30 days) came over as their rows alone, and keep them.

use std::collections::HashMap;

use db::rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::Value;

use crate::report::{Game, MATCHES, count, live_id, month_of, read_game, text};
use crate::standin::StandIns;
use crate::{pack, unpack};

/// The meta key that says which reports the Python exporter brought over: `{"first": id, "last": id, ...}`.
pub const PYTHON_REPORTS: &str = "python_game_reports";

/// What the service's answer gives for each player, as `official`'s columns (`time_played` is `seconds` there).
const OFFICIAL: [&str; 19] = [
    "rank", "grade", "exp", "skill", "highest_skill", "games", "wins", "losses", "ties", "quits", "kills", "deaths",
    "assists", "betrayals", "suicides", "headshots", "best_streak", "time_played", "score",
];

/// Runs `work` all of it or none: a savepoint, so it nests inside a transaction the caller holds.
pub fn atomically<T>(conn: &Connection, work: impl FnOnce() -> Result<T>) -> Result<T> {
    conn.execute_batch("SAVEPOINT stats")?;
    match work() {
        Ok(value) => {
            conn.execute_batch("RELEASE stats")?;
            Ok(value)
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK TO stats; RELEASE stats");
            Err(error)
        }
    }
}

/// A player's number (`players.id`), given them if they've none: someone a report names who never joined while
/// Huragok watched (a game read in from elsewhere) is a player of their own, seen once, with no visits.
pub fn player_key(conn: &Connection, player_id: &str, name: &str, at: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO players (player_id, first_seen, last_seen, name, visits) VALUES (?1, ?2, ?2, ?3, 0)
         ON CONFLICT (player_id) DO NOTHING",
        params![player_id, at, name],
    )?;
    conn.query_row("SELECT id FROM players WHERE player_id = ?1", params![player_id], |row| row.get(0))
}

/// A medal's or a weapon's number (`stat_names.id`), given the first time it's named.
pub fn name_key(conn: &Connection, kind: &str, name: &str) -> Result<i64> {
    conn.execute("INSERT INTO stat_names (kind, name) VALUES (?1, ?2) ON CONFLICT (kind, name) DO NOTHING", params![kind, name])?;
    conn.query_row("SELECT id FROM stat_names WHERE kind = ?1 AND name = ?2", params![kind, name], |row| row.get(0))
}

/// A medal's or a weapon's number, if it has been named.
pub fn name_known(conn: &Connection, kind: &str, name: &str) -> Result<Option<i64>> {
    conn.query_row("SELECT id FROM stat_names WHERE kind = ?1 AND name = ?2", params![kind, name], |row| row.get(0)).optional()
}

/// The game into the tables, all of it or none: its number (`games.id`), or `None` when it's there already (a report
/// sent again after a failure). `received`: when it came, its end when the report doesn't say.
pub fn store(conn: &Connection, server: Option<i64>, game: &Game, received: i64) -> Result<Option<i64>> {
    let there: Option<i64> =
        conn.query_row("SELECT id FROM games WHERE game_id = ?1", params![game.game_id], |row| row.get(0)).optional()?;
    if there.is_some() {
        return Ok(None);
    }
    atomically(conn, || {
        let id = insert_game(conn, server, game, received)?;
        work_out(conn, id, game, ended(game, received), true)?;
        Ok(Some(id))
    })
}

fn ended(game: &Game, received: i64) -> i64 {
    if game.ended != 0 { game.ended } else { received }
}

fn insert_game(conn: &Connection, server: Option<i64>, game: &Game, received: i64) -> Result<i64> {
    let (red, blue) = if game.team_game { (game.scores.get(&0).copied(), game.scores.get(&1).copied()) } else { (None, None) };
    conn.execute(
        "INSERT INTO games (game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, red, blue,
         winner, players, received) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            game.game_id,
            server,
            game.map,
            game.map_title,
            game.variant,
            game.mode,
            i64::from(game.team_game),
            i64::from(game.ranked),
            game.started,
            ended(game, received),
            red,
            blue,
            game.winner,
            game.players.len() as i64,
            received
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// A game's players, medals, weapons and (`versus`: once, as the game first goes in) kills between players.
fn work_out(conn: &Connection, id: i64, game: &Game, ended: i64, versus: bool) -> Result<()> {
    let month = month_of(ended);
    let mut keys: HashMap<&str, i64> = HashMap::new();
    for part in &game.players {
        let key = player_key(conn, &part.player_id, &part.name, ended)?;
        keys.entry(part.player_id.as_str()).or_insert(key);
    }
    let mut names: HashMap<(&str, &str), i64> = HashMap::new();
    for part in &game.players {
        let t = &part.totals;
        let added = conn.execute(
            "INSERT OR IGNORE INTO game_players (game, player, name, team, place, score, kills, deaths, assists, betrayals,
             suicides, headshots, best_streak, seconds, quit, result, ended)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                id,
                keys[part.player_id.as_str()],
                part.name,
                part.team,
                part.place,
                t[0],
                t[1],
                t[2],
                t[3],
                t[4],
                t[5],
                t[6],
                t[7],
                part.seconds,
                i64::from(part.quit),
                part.result.word(),
                ended
            ],
        )?;
        if added == 0 {
            continue; // the same player twice in one report: the first stands
        }
        let row = conn.last_insert_rowid();
        for (medal, earned) in &part.medals {
            let medal_key = match names.get(&("medal", medal.as_str())) {
                Some(key) => *key,
                None => {
                    let key = name_key(conn, "medal", medal)?;
                    names.insert(("medal", medal.as_str()), key);
                    key
                }
            };
            conn.execute("INSERT OR IGNORE INTO game_medals (part, medal, count) VALUES (?1, ?2, ?3)", params![row, medal_key, earned])?;
        }
        for (weapon, counts) in &part.weapons {
            let weapon_key = match names.get(&("weapon", weapon.as_str())) {
                Some(key) => *key,
                None => {
                    let key = name_key(conn, "weapon", weapon)?;
                    names.insert(("weapon", weapon.as_str()), key);
                    key
                }
            };
            conn.execute(
                "INSERT OR IGNORE INTO game_weapons (part, weapon, kills, deaths, headshots, betrayals, suicides)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![row, weapon_key, counts.kills, counts.deaths, counts.headshots, counts.betrayals, counts.suicides],
            )?;
        }
        if versus {
            for (other, kills, deaths) in &part.versus {
                let other_key = match keys.get(other.as_str()) {
                    Some(key) => *key,
                    None => player_key(conn, other, "", ended)?,
                };
                add_versus(conn, keys[part.player_id.as_str()], other_key, month, *kills, *deaths)?;
            }
        }
    }
    Ok(())
}

fn add_versus(conn: &Connection, player: i64, other: i64, month: i64, kills: i64, deaths: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO versus (player, other, month, kills, deaths) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (player, other, month) DO UPDATE SET kills = kills + excluded.kills, deaths = deaths + excluded.deaths",
        params![player, other, month, kills, deaths],
    )?;
    Ok(())
}

/// Each player's record as the service's answer gives it, where it's newer than what's kept: how many.
pub fn store_official(conn: &Connection, answer: &Value, as_of: i64, ids: &dyn Fn(&str) -> Option<String>) -> Result<usize> {
    let Some(players) = answer.get("players").and_then(Value::as_array) else { return Ok(0) };
    atomically(conn, || {
        let mut kept = 0;
        for given in players {
            let Some(given) = given.as_object() else { continue };
            let id = match given.get("id") {
                Some(Value::String(id)) => id.clone(),
                Some(Value::Number(number)) => number.to_string(),
                _ => continue,
            };
            let Some(player_id) = ids(&id) else { continue };
            let name = text(given.get("name"), 64);
            let key = player_key(conn, &player_id, &name, as_of)?;
            let values = OFFICIAL.map(|field| count(given.get(field)));
            let seen = |field: &str| Some(count(given.get(field))).filter(|n| *n != 0);
            kept += conn.execute(
                "INSERT INTO official (player, name, rank, title, grade, exp, skill, highest_skill, games, wins, losses, ties,
                 quits, kills, deaths, assists, betrayals, suicides, headshots, best_streak, seconds, score, first_seen,
                 last_seen, as_of) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 ?19, ?20, ?21, ?22, ?23, ?24, ?25)
                 ON CONFLICT (player) DO UPDATE SET name = excluded.name, rank = excluded.rank, title = excluded.title,
                 grade = excluded.grade, exp = excluded.exp, skill = excluded.skill, highest_skill = excluded.highest_skill,
                 games = excluded.games, wins = excluded.wins, losses = excluded.losses, ties = excluded.ties,
                 quits = excluded.quits, kills = excluded.kills, deaths = excluded.deaths, assists = excluded.assists,
                 betrayals = excluded.betrayals, suicides = excluded.suicides, headshots = excluded.headshots,
                 best_streak = excluded.best_streak, seconds = excluded.seconds, score = excluded.score,
                 first_seen = excluded.first_seen, last_seen = excluded.last_seen, as_of = excluded.as_of
                 WHERE excluded.as_of > official.as_of",
                params![
                    key,
                    name,
                    values[0],
                    text(given.get("title"), 64),
                    values[1],
                    values[2],
                    values[3],
                    values[4],
                    values[5],
                    values[6],
                    values[7],
                    values[8],
                    values[9],
                    values[10],
                    values[11],
                    values[12],
                    values[13],
                    values[14],
                    values[15],
                    values[16],
                    values[17],
                    values[18],
                    seen("first_seen"),
                    seen("last_seen"),
                    as_of
                ],
            )?;
        }
        Ok(kept)
    })
}

/// A path as the stats service's for a game's report: `/v1/matches`, whatever query string comes after it (0.10.9's
/// lookups carry `?protocol=4`, and the Python version's backfill missed any report posted with one,
/// `servers/stats.py:319`).
pub fn is_matches(path: &str) -> bool {
    path.split('?').next().unwrap_or("").trim_end_matches('/') == MATCHES
}

/// One exchange the relay passed on: what the server sent, and what the service answered.
#[derive(Clone, Debug)]
pub struct Exchanged<'a> {
    /// The server (`servers.id`).
    pub server: Option<i64>,
    /// The request's method.
    pub method: &'a str,
    /// Its path, query string and all.
    pub path: &'a str,
    /// Its body, as the server sent it (a gzipped one undone).
    pub request: &'a [u8],
    /// The answer's status (502: the service couldn't be reached).
    pub status: u16,
    /// The answer's body (a gzipped one undone).
    pub answer: &'a [u8],
    /// When, seconds since 1970.
    pub received: i64,
}

/// A game taken in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewGame {
    /// Its number (`games.id`).
    pub id: i64,
    /// Its own ID.
    pub game_id: String,
    /// The map's title (its file name when it has none).
    pub map: String,
    /// The mode.
    pub mode: String,
    /// How many players it counted.
    pub players: usize,
    /// A team's number, `tie`, or `""`.
    pub winner: String,
}

/// What one exchange gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The raw report's row (`game_reports.id`), when it was one and new.
    pub report: Option<i64>,
    /// The game, when it went into the stats now (with its parsed form, for its kill feed).
    pub game: Option<NewGame>,
    /// The game's own form, when it was one.
    pub read: Option<Game>,
    /// Players whose record the answer updated.
    pub official: usize,
}

/// One exchange the relay passed on, taken in: a game's report kept raw and worked out, the service's answer's records
/// kept. Anything else (a lookup, the unlocks, `/health`) is passed by, and so is a report the service turned down
/// ([`crate::plan::turned_down`]: a 4xx, not "busy"): the relay's port is open to any program on this machine, and a
/// report the service refused as not the server's was kept as a game all the same, its made-up players, kills and
/// medals in the stats, the boards, Discord's game posts and the rules (audit 2026-12-07, H2). One the service took,
/// or couldn't be asked about (a 502, no answer), is kept as before.
pub fn take(conn: &Connection, x: &Exchanged<'_>) -> Result<Taken> {
    let mut taken = Taken::default();
    if !x.method.eq_ignore_ascii_case("POST") || !is_matches(x.path) || crate::plan::turned_down(x.status) {
        return Ok(taken);
    }
    let Ok(body) = serde_json::from_slice::<Value>(x.request) else { return Ok(taken) };
    let Some(report) = body.get("report") else { return Ok(taken) };
    let game_id = text(report.get("game_id"), 64);
    if game_id.is_empty() {
        return Ok(taken);
    }
    let answered = (200..300).contains(&x.status);
    let answer = (!x.answer.is_empty()).then(|| pack(x.answer));
    atomically(conn, || {
        let added = conn.execute(
            "INSERT INTO game_reports (server, game_id, received, report, status, answer) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (game_id) DO NOTHING",
            params![x.server, game_id, x.received, pack(x.request), x.status, answer],
        )?;
        if added == 1 {
            taken.report = Some(conn.last_insert_rowid());
        } else if answered {
            // Sent again after a failure, and taken this time: the answer that counts is this one
            conn.execute(
                "UPDATE game_reports SET status = ?2, answer = ?3 WHERE game_id = ?1 AND (status IS NULL OR status NOT BETWEEN 200 AND 299)",
                params![game_id, x.status, answer],
            )?;
        }
        if let Some(game) = read_game(report, &live_id) {
            if let Some(id) = store(conn, x.server, &game, x.received)? {
                let map = if game.map_title.is_empty() { game.map.clone() } else { game.map_title.clone() };
                taken.game = Some(NewGame {
                    id,
                    game_id: game.game_id.clone(),
                    map,
                    mode: game.mode.clone(),
                    players: game.players.len(),
                    winner: game.winner.clone(),
                });
            }
            taken.read = Some(game);
        }
        if answered && let Ok(answer) = serde_json::from_slice::<Value>(x.answer) {
            taken.official = store_official(conn, &answer, x.received, &live_id)?;
        }
        Ok(taken)
    })
}

/// The ids of the reports the Python exporter brought over (their player IDs are stand-ins): `meta`'s
/// [`PYTHON_REPORTS`], `{"first": id, "last": id}`.
pub fn python_reports(conn: &Connection) -> Result<Option<(i64, i64)>> {
    let said: Option<String> =
        conn.query_row("SELECT value FROM meta WHERE key = ?1", params![PYTHON_REPORTS], |row| row.get(0)).optional()?;
    let Some(value) = said.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else { return Ok(None) };
    Ok(value.get("first").and_then(Value::as_i64).zip(value.get("last").and_then(Value::as_i64)))
}

/// A raw report kept, as it was read in: its game, with its IDs turned into Huragok's.
struct Kept {
    server: Option<i64>,
    received: i64,
    game: Option<Game>,
    status: Option<i64>,
    answer: Option<Value>,
    python: bool,
}

/// A `game_reports` row as read: (id, server, received, report, status, answer).
type KeptRow = (i64, Option<i64>, i64, Vec<u8>, Option<i64>, Option<Vec<u8>>);

fn kept(conn: &Connection, filter: &str, python: Option<(i64, i64)>, standins: &StandIns) -> Result<Vec<Kept>> {
    let mut statement = conn.prepare(&format!(
        "SELECT r.id, r.server, r.received, r.report, r.status, r.answer FROM game_reports r {filter} ORDER BY r.id"
    ))?;
    let rows: Vec<KeptRow> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)))?
        .collect::<Result<_>>()?;
    Ok(rows
        .into_iter()
        .map(|(id, server, received, report, status, answer)| {
            let python = python.is_some_and(|(first, last)| (first..=last).contains(&id));
            let real = |found: &str| if python { standins.real(found) } else { live_id(found) };
            let body = unpack(&report).and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            let game = body.as_ref().and_then(|body| body.get("report")).and_then(|report| read_game(report, &real));
            let answer = answer.and_then(|blob| unpack(&blob)).and_then(|bytes| serde_json::from_slice(&bytes).ok());
            Kept { server, received, game, status, answer, python }
        })
        .collect())
}

fn official_of(conn: &Connection, one: &Kept, standins: &StandIns) -> Result<usize> {
    let answered = one.status.is_some_and(|status| (200..300).contains(&status));
    match (&one.answer, answered) {
        (Some(answer), true) => {
            let real = |found: &str| if one.python { standins.real(found) } else { live_id(found) };
            store_official(conn, answer, one.received, &real)
        }
        _ => Ok(0),
    }
}

/// The reports kept that aren't in the stats yet, worked out: the Python exporter's (stand-ins turned back with
/// `secrets.standin_key`, as the Python version's backfill did), or any a failure left behind. How many games came in.
pub fn catch_up(conn: &Connection) -> Result<usize> {
    let python = python_reports(conn)?;
    let standins = StandIns::of(conn)?;
    let missing = kept(conn, "WHERE NOT EXISTS (SELECT 1 FROM games g WHERE g.game_id = r.game_id)", python, &standins)?;
    let mut added = 0;
    for one in &missing {
        if let Some(game) = &one.game
            && store(conn, one.server, game, one.received)?.is_some()
        {
            added += 1;
        }
        official_of(conn, one, &standins)?;
    }
    Ok(added)
}

/// What a rebuild did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rebuilt {
    /// Raw reports read.
    pub reports: usize,
    /// Games worked out again.
    pub games: usize,
    /// Months whose `versus` was summed again: every game that month has its report.
    pub months: usize,
}

/// The worked-out tables made again from the raw reports (after a change to how a report is read, say). Each game with
/// a report is worked out again in place, keeping its number (its kill feed hangs off it); a game with no report (one
/// the Python version kept only as rows) keeps its rows. `versus` is summed by month, so a month is summed again only
/// where every game in it has its report; a month with games known only as rows keeps its sums, plus any game that
/// wasn't in the stats until now.
pub fn rebuild(conn: &Connection) -> Result<Rebuilt> {
    let python = python_reports(conn)?;
    let standins = StandIns::of(conn)?;
    let all = kept(conn, "", python, &standins)?;
    let mut done = Rebuilt { reports: all.len(), ..Rebuilt::default() };
    atomically(conn, || {
        for one in &all {
            let Some(game) = &one.game else { continue };
            let there: Option<i64> =
                conn.query_row("SELECT id FROM games WHERE game_id = ?1", params![game.game_id], |row| row.get(0)).optional()?;
            match there {
                Some(id) => {
                    conn.execute("DELETE FROM game_players WHERE game = ?1", params![id])?;
                    let (red, blue) =
                        if game.team_game { (game.scores.get(&0).copied(), game.scores.get(&1).copied()) } else { (None, None) };
                    conn.execute(
                        "UPDATE games SET server = coalesce(?2, server), map = ?3, map_title = ?4, variant = ?5, mode = ?6,
                         team_game = ?7, ranked = ?8, started = ?9, ended = ?10, red = ?11, blue = ?12, winner = ?13,
                         players = ?14 WHERE id = ?1",
                        params![
                            id,
                            one.server,
                            game.map,
                            game.map_title,
                            game.variant,
                            game.mode,
                            i64::from(game.team_game),
                            i64::from(game.ranked),
                            game.started,
                            ended(game, one.received),
                            red,
                            blue,
                            game.winner,
                            game.players.len() as i64
                        ],
                    )?;
                    work_out(conn, id, game, ended(game, one.received), false)?;
                }
                None => {
                    let id = insert_game(conn, one.server, game, one.received)?;
                    work_out(conn, id, game, ended(game, one.received), true)?;
                }
            }
            done.games += 1;
            official_of(conn, one, &standins)?;
        }
        // The months every game of which has its report: summed again from the reports alone
        let mut statement = conn.prepare(
            "SELECT m FROM (SELECT CAST(strftime('%Y%m', g.ended, 'unixepoch') AS INTEGER) AS m,
                    EXISTS (SELECT 1 FROM game_reports r WHERE r.game_id = g.game_id) AS has FROM games g)
             GROUP BY m HAVING min(has) = 1 ORDER BY m",
        )?;
        let months: Vec<i64> = statement.query_map([], |row| row.get(0))?.collect::<Result<_>>()?;
        for month in &months {
            conn.execute("DELETE FROM versus WHERE month = ?1", params![month])?;
        }
        for one in &all {
            let Some(game) = &one.game else { continue };
            let month = month_of(ended(game, one.received));
            if !months.contains(&month) {
                continue;
            }
            let mut keys: HashMap<&str, i64> = HashMap::new();
            for part in &game.players {
                let key = player_key(conn, &part.player_id, &part.name, ended(game, one.received))?;
                keys.entry(part.player_id.as_str()).or_insert(key);
            }
            let mut seen = std::collections::HashSet::new();
            for part in &game.players {
                if !seen.insert(part.player_id.as_str()) {
                    continue; // the same player twice in one report: the first stands
                }
                for (other, kills, deaths) in &part.versus {
                    let other_key = match keys.get(other.as_str()) {
                        Some(key) => *key,
                        None => player_key(conn, other, "", ended(game, one.received))?,
                    };
                    add_versus(conn, keys[part.player_id.as_str()], other_key, month, *kills, *deaths)?;
                }
            }
        }
        done.months = months.len();
        Ok(())
    })?;
    Ok(done)
}
