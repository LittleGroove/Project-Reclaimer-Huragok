//! The bot's rows (05's Discord tables), read and written: tickets and their lines, the keyed posts it keeps
//! (`discord_posts`), the repeat windows and cooldowns that outlive a restart (`cooldowns`, X6), and the messages to
//! delete later (`tidy`). Every function takes the connection: the service's one writer owns it (05).

use db::rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::{Value, json};

/// A ticket's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nobody has touched it: where it opened, in its own colour.
    Open,
    /// Someone acted on it, and nobody has said that's enough: where it opened, in the `active` colour.
    Active,
    /// Vergil's or the Superintendent's, untouched too long: in its log, in the `stale` colour.
    Stale,
    /// Someone acknowledged it (or its problem is over): in its log, in the `closed` colour.
    Closed,
    /// A person's own action, decided already: in `logs` from the start, in its own colour.
    Filed,
}

impl State {
    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Active => "active",
            State::Stale => "stale",
            State::Closed => "closed",
            State::Filed => "filed",
        }
    }

    /// From its word.
    pub fn parse(word: &str) -> State {
        match word {
            "active" => State::Active,
            "stale" => State::Stale,
            "closed" => State::Closed,
            "filed" => State::Filed,
            _ => State::Open,
        }
    }

    /// Open or active: someone may still need to act on it.
    pub const fn live(self) -> bool {
        matches!(self, State::Open | State::Active)
    }
}

/// Where a ticket is (`tickets.places`, as the exporter writes it from the Python version's columns).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// Where it opened (a `[channels]` name, or a channel).
    pub open_in: String,
    /// Its log channel (`logs` or `huragok-logs`).
    pub log_in: String,
    /// Where it is meant to be now (a `[channels]` name, or a channel).
    pub place: String,
    /// The channel it's posted in.
    pub channel: String,
    /// Its message there ("" while it's on its way).
    pub message: String,
    /// Its thread, if it has one.
    pub thread: String,
    /// The old card a move hasn't taken down yet: `channel:message`.
    pub replacing: String,
}

impl Places {
    fn read(text: Option<String>) -> Places {
        let value: Value = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let field = |key: &str| value.get(key).map(crate::model::id_of).unwrap_or_default();
        Places {
            open_in: field("open_in"),
            log_in: field("log_in"),
            place: field("place"),
            channel: field("channel"),
            message: field("message"),
            thread: field("thread"),
            replacing: field("replacing"),
        }
    }

    fn json(&self) -> String {
        json!({
            "open_in": self.open_in, "log_in": self.log_in, "place": self.place, "channel": self.channel,
            "message": self.message, "thread": self.thread, "replacing": self.replacing,
        })
        .to_string()
    }
}

/// One ticket.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    /// Its number: never used twice.
    pub id: i64,
    /// When it opened.
    pub opened: i64,
    /// When someone last touched it.
    pub touched: i64,
    /// Its kind (`vergil-strike`).
    pub kind: String,
    /// Where it stands.
    pub state: State,
    /// Whose doing (`huragok`, `people`).
    pub owner: String,
    /// The player it's about: their player ID ("" for none).
    pub player: String,
    /// Their `players.id`.
    pub player_key: Option<i64>,
    /// Their name, as it was.
    pub player_name: String,
    /// The server it's about.
    pub server: Option<i64>,
    /// The one incident it is.
    pub problem: String,
    /// What it says, as kept (the card's JSON; `Null` once it's gone, 90 days after it closed).
    pub card: Value,
    /// Which part speaks for it.
    pub part: Option<String>,
    /// Where it is; `None`: never placed (Vergil opened it, and the bot hasn't posted it).
    pub places: Option<Places>,
}

const COLUMNS: &str = "t.id, t.opened, t.touched, t.kind, t.state, COALESCE(t.owner, ''), COALESCE(p.player_id, ''), t.player, \
                       COALESCE(t.player_name, ''), t.server, COALESCE(t.problem, ''), t.card, t.part, t.places";

fn ticket_of(r: &db::rusqlite::Row<'_>) -> Result<Ticket> {
    let card: Option<String> = r.get(11)?;
    let places: Option<String> = r.get(13)?;
    Ok(Ticket {
        id: r.get(0)?,
        opened: r.get(1)?,
        touched: r.get(2)?,
        kind: r.get(3)?,
        state: State::parse(&r.get::<_, String>(4)?),
        owner: r.get(5)?,
        player: r.get(6)?,
        player_key: r.get(7)?,
        player_name: r.get(8)?,
        server: r.get(9)?,
        problem: r.get(10)?,
        card: card.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or(Value::Null),
        part: r.get(12)?,
        places: places.is_some().then(|| Places::read(places)),
    })
}

/// A ticket by its number.
pub fn ticket(conn: &Connection, id: i64) -> Result<Option<Ticket>> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM tickets t LEFT JOIN players p ON p.id = t.player WHERE t.id = ?1"), [id], ticket_of)
        .optional()
}

/// Tickets matching a condition on `t` (the rest of a WHERE), in number order.
pub fn tickets_where(conn: &Connection, condition: &str, values: &[&dyn db::rusqlite::ToSql]) -> Result<Vec<Ticket>> {
    let mut statement = conn.prepare(&format!("SELECT {COLUMNS} FROM tickets t LEFT JOIN players p ON p.id = t.player WHERE {condition} ORDER BY t.id"))?;
    statement.query_map(values, ticket_of)?.collect()
}

/// A player's `players.id` by their player ID, made if they've never been seen (Vergil's own `player_key`).
pub fn player_key(conn: &Connection, id: &str, name: &str, now: i64) -> Option<i64> {
    if id.is_empty() {
        return None;
    }
    vergil::Book::new(conn).player_key(id, name, now).ok().filter(|k| *k != 0)
}

/// A new ticket: its number (never used twice: AUTOINCREMENT).
#[allow(clippy::too_many_arguments)] // a ticket's parts
pub fn open_ticket(conn: &Connection, now: i64, kind: &str, owner: &str, state: State, player: Option<i64>, player_name: &str, server: Option<i64>, problem: &str, card: &Value, part: &str, places: &Places) -> Result<i64> {
    conn.execute(
        "INSERT INTO tickets (opened, touched, kind, state, owner, player, player_name, server, problem, card, part, places)
         VALUES (?1, ?1, ?2, ?3, ?4, ?5, NULLIF(?6, ''), ?7, NULLIF(?8, ''), ?9, ?10, ?11)",
        params![now, kind, state.word(), owner, player, player_name, server, problem, card.to_string(), part, places.json()],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Where a ticket is, written.
pub fn set_places(conn: &Connection, id: i64, places: &Places) -> Result<()> {
    conn.execute("UPDATE tickets SET places = ?2 WHERE id = ?1", params![id, places.json()])?;
    Ok(())
}

/// A ticket's state, written.
pub fn set_state(conn: &Connection, id: i64, state: State) -> Result<()> {
    conn.execute("UPDATE tickets SET state = ?2 WHERE id = ?1", params![id, state.word()])?;
    Ok(())
}

/// Touched now.
pub fn touch(conn: &Connection, id: i64, now: i64) -> Result<()> {
    conn.execute("UPDATE tickets SET touched = ?2 WHERE id = ?1", params![id, now])?;
    Ok(())
}

/// What it says, written.
pub fn set_card(conn: &Connection, id: i64, card: &Value) -> Result<()> {
    conn.execute("UPDATE tickets SET card = ?2 WHERE id = ?1", params![id, card.to_string()])?;
    Ok(())
}

/// Its incident over: whatever comes next is a new one.
pub fn set_problem(conn: &Connection, id: i64, problem: &str) -> Result<()> {
    conn.execute("UPDATE tickets SET problem = NULLIF(?2, '') WHERE id = ?1", params![id, problem])?;
    Ok(())
}

/// Who it's about, set (Who's this about?).
pub fn set_player(conn: &Connection, id: i64, player: Option<i64>, name: &str) -> Result<()> {
    conn.execute("UPDATE tickets SET player = ?2, player_name = NULLIF(?3, '') WHERE id = ?1", params![id, player, name])?;
    Ok(())
}

/// One line of what's happened (300 characters at most).
pub fn add_line(conn: &Connection, id: i64, now: i64, text: &str) -> Result<()> {
    let text: String = text.chars().take(300).collect();
    conn.execute("INSERT INTO ticket_lines (ticket, time, text) VALUES (?1, ?2, ?3)", params![id, now, text])?;
    Ok(())
}

/// A ticket's lines, oldest first.
pub fn lines_of(conn: &Connection, id: i64) -> Result<Vec<(i64, String)>> {
    let mut statement = conn.prepare("SELECT time, text FROM ticket_lines WHERE ticket = ?1 ORDER BY time, rowid")?;
    statement.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// The live ticket for one incident.
pub fn ongoing(conn: &Connection, problem: &str) -> Result<Option<i64>> {
    if problem.is_empty() {
        return Ok(None);
    }
    conn.query_row(
        "SELECT id FROM tickets WHERE problem = ?1 AND state IN ('open', 'active') ORDER BY id DESC LIMIT 1",
        [problem],
        |r| r.get(0),
    )
    .optional()
}

// ---- discord_posts: what the bot keeps by key -----------------------------------------------------------------------

/// A kept post: its message, its value, when.
pub type Kept = (Option<String>, Option<String>, i64);

/// A kept value.
pub fn post(conn: &Connection, key: &str) -> Result<Option<Kept>> {
    conn.query_row("SELECT message, value, time FROM discord_posts WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()
}

/// A kept value, written.
pub fn set_post(conn: &Connection, key: &str, message: Option<&str>, value: Option<&str>, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO discord_posts (key, message, value, time) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (key) DO UPDATE SET message = excluded.message, value = excluded.value, time = excluded.time",
        params![key, message, value, now],
    )?;
    Ok(())
}

/// A kept value, gone.
pub fn forget_post(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM discord_posts WHERE key = ?1", [key])?;
    Ok(())
}

/// Kept values whose key starts so.
pub fn posts_like(conn: &Connection, start: &str) -> Result<Vec<(String, Kept)>> {
    let mut statement = conn.prepare("SELECT key, message, value, time FROM discord_posts WHERE substr(key, 1, length(?1)) = ?1")?;
    statement.query_map([start], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?.collect()
}

// ---- cooldowns: what must outlive a restart (X6) ------------------------------------------------------------------

/// Until when a cooldown runs, if it does.
pub fn cooldown(conn: &Connection, key: &str, now: i64) -> Result<Option<i64>> {
    conn.query_row("SELECT until FROM cooldowns WHERE key = ?1 AND until > ?2", params![key, now], |r| r.get(0)).optional()
}

/// A cooldown set (or cleared, with `None`).
pub fn set_cooldown(conn: &Connection, key: &str, until: Option<i64>) -> Result<()> {
    match until {
        Some(until) => conn.execute(
            "INSERT INTO cooldowns (key, until) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET until = excluded.until",
            params![key, until],
        )?,
        None => conn.execute("DELETE FROM cooldowns WHERE key = ?1", [key])?,
    };
    Ok(())
}

/// Cooldowns whose key starts so: (key, until).
pub fn cooldowns_like(conn: &Connection, start: &str, now: i64) -> Result<Vec<(String, i64)>> {
    let mut statement = conn.prepare("SELECT key, until FROM cooldowns WHERE substr(key, 1, length(?1)) = ?1 AND until > ?2")?;
    statement.query_map(params![start, now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

// ---- tidy: messages to delete later -------------------------------------------------------------------------------

/// A message to delete at `due`.
pub fn tidy_later(conn: &Connection, channel: &str, message: &str, due: i64, why: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO tidy (channel, message, due, why) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (channel, message) DO UPDATE SET due = MIN(due, excluded.due)",
        params![channel, message, due, why],
    )?;
    Ok(())
}

/// What's due, oldest first.
pub fn tidy_due(conn: &Connection, now: i64, most: usize) -> Result<Vec<(String, String, i64)>> {
    let mut statement = conn.prepare("SELECT channel, message, due FROM tidy WHERE due <= ?1 ORDER BY due LIMIT ?2")?;
    statement.query_map(params![now, most as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

/// Done (or gone already).
pub fn tidied(conn: &Connection, channel: &str, message: &str) -> Result<()> {
    conn.execute("DELETE FROM tidy WHERE channel = ?1 AND message = ?2", params![channel, message])?;
    Ok(())
}

/// The secret by its name ("" when there's none): read only to sign in, never said.
pub fn secret(conn: &Connection, name: &str) -> Option<String> {
    conn.query_row("SELECT value FROM secrets WHERE name = ?1", [name], |r| r.get::<_, Vec<u8>>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// A secret written.
pub fn set_secret(conn: &Connection, name: &str, value: &str, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO secrets (name, value, set_at) VALUES (?1, ?2, ?3) ON CONFLICT (name) DO UPDATE SET value = excluded.value, set_at = excluded.set_at",
        params![name, value.as_bytes(), now],
    )?;
    Ok(())
}

/// A secret gone.
pub fn forget_secret(conn: &Connection, name: &str) -> Result<()> {
    conn.execute("DELETE FROM secrets WHERE name = ?1", [name])?;
    Ok(())
}

/// A setting of the `discord` scope written (the setup panels and the claim edit what the GUI edits).
pub fn set_setting(conn: &Connection, key: &str, value: &Value, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, ?3)
         ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value, changed = excluded.changed",
        params![key, value.to_string(), now],
    )?;
    Ok(())
}

/// A setting of the `discord` scope back to its default.
pub fn unset_setting(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM settings WHERE scope = 'discord' AND key = ?1", [key])?;
    Ok(())
}

/// The biggest id of a table (0 for none): where following it starts.
pub fn top_id(conn: &Connection, table: &str, column: &str) -> i64 {
    conn.query_row(&format!("SELECT COALESCE(MAX({column}), 0) FROM {table}"), [], |r| r.get(0)).unwrap_or(0)
}
