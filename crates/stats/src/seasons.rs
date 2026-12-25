//! Seasons (decided 3 November 2026; the Python version's `stats.py` and `leaderboards.py`): only faculty
//! start or end one. One with no length runs until faculty end it, and that's how one starts unless a length is given;
//! one with a length ends by itself, at its own time (not the next look's: the games in that minute don't count toward
//! it, the Python version's audit 0.6.1, 1.12). Starting a season ends the one running. Between seasons, a season
//! board shows the one just ended.

use db::rusqlite::{Connection, OptionalExtension, Result, Row, params};

/// Who ended a season whose time ran out.
pub const TIME_RAN_OUT: &str = "its time ran out";
/// A season's name, at most.
pub const LONGEST_NAME: usize = 40;

/// A season.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Season {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// When it began.
    pub started: i64,
    /// When it ends by itself, if it was given a length.
    pub ends: Option<i64>,
    /// When it ended.
    pub ended: Option<i64>,
    /// Who began it.
    pub started_by: Option<String>,
    /// Who ended it (or [`TIME_RAN_OUT`]).
    pub ended_by: Option<String>,
}

const COLUMNS: &str = "SELECT id, name, started, ends, ended, started_by, ended_by FROM seasons";

fn season(row: &Row<'_>) -> Result<Season> {
    Ok(Season {
        id: row.get(0)?,
        name: row.get(1)?,
        started: row.get(2)?,
        ends: row.get(3)?,
        ended: row.get(4)?,
        started_by: row.get(5)?,
        ended_by: row.get(6)?,
    })
}

/// The season running now.
pub fn current(conn: &Connection) -> Result<Option<Season>> {
    conn.query_row(&format!("{COLUMNS} WHERE ended IS NULL ORDER BY id DESC LIMIT 1"), [], season).optional()
}

/// The season that ended last: what a season board shows between seasons.
pub fn last(conn: &Connection) -> Result<Option<Season>> {
    conn.query_row(&format!("{COLUMNS} WHERE ended IS NOT NULL ORDER BY id DESC LIMIT 1"), [], season).optional()
}

/// A season by its number.
pub fn numbered(conn: &Connection, id: i64) -> Result<Option<Season>> {
    conn.query_row(&format!("{COLUMNS} WHERE id = ?1"), params![id], season).optional()
}

/// The season a season board is of: the one running, else the one just ended; `None` before the first.
pub fn shown(conn: &Connection) -> Result<Option<Season>> {
    match current(conn)? {
        Some(season) => Ok(Some(season)),
        None => last(conn),
    }
}

/// "Season 3", or "Season 3 (Winter)" when it has a name of its own: "Season 1 (Season 1)" said it twice (the Python
/// version's audit 0.6.1, 5.10).
pub fn named(id: i64, name: &str) -> String {
    let own = name.trim();
    if own.is_empty() || own.to_lowercase() == format!("season {id}") { format!("Season {id}") } else { format!("Season {id} ({own})") }
}

/// What starting a season did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// The season that was running, ended.
    pub ended: Option<Season>,
    /// The new one.
    pub season: Season,
}

/// The season running ended (`by` whom, at `now`): what it was, or `None` if none was.
pub fn end(conn: &Connection, by: &str, now: i64) -> Result<Option<Season>> {
    let Some(mut season) = current(conn)? else { return Ok(None) };
    conn.execute("UPDATE seasons SET ended = ?2, ended_by = ?3 WHERE id = ?1", params![season.id, now, by])?;
    season.ended = Some(now);
    season.ended_by = Some(by.to_string());
    Ok(Some(season))
}

/// The season running ended and the next begun: for good, or for `length` seconds. Its name is the one given (40
/// characters at most), else "Season <n>".
pub fn start(conn: &Connection, name: &str, length: Option<i64>, by: &str, now: i64) -> Result<Started> {
    let ended = end(conn, by, now)?;
    let id: i64 = conn.query_row("SELECT coalesce(MAX(id), 0) + 1 FROM seasons", [], |row| row.get(0))?;
    let given: String = name.trim().chars().take(LONGEST_NAME).collect();
    let name = if given.is_empty() { format!("Season {id}") } else { given };
    let ends = length.map(|seconds| now + seconds);
    conn.execute(
        "INSERT INTO seasons (id, name, started, ends, started_by) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, name, now, ends, by],
    )?;
    Ok(Started { ended, season: Season { id, name, started: now, ends, ended: None, started_by: Some(by.into()), ended_by: None } })
}

/// A season given a length, ended once it's up: at its own time, not this look's. The season, if one ended.
pub fn end_if_due(conn: &Connection, now: i64) -> Result<Option<Season>> {
    match current(conn)? {
        Some(season) if season.ends.is_some_and(|ends| ends <= now) => end(conn, TIME_RAN_OUT, season.ends.unwrap_or(now)),
        _ => Ok(None),
    }
}
