//! What an update leaves in the database's `meta` for the version after it (05: no loose files), and the takeover's
//! guard.
//!
//! | key | written by | read by |
//! |---|---|---|
//! | `update_installed` | the version that put a new one in, as it hands over | the new one as it starts: "updated from X" |
//! | `update_put_back` | the version that put itself back, as it starts itself again | it, as it starts: said in the log, the window and Discord, then taken away |
//! | `update_failed` | a failed install, a put-back | the updater: that version isn't tried again by itself (a newer one, or asking, still is) |
//! | `update_held` | the takeover from Python, while it runs (`hold`, `unhold`) | the updater: nothing is installed while it's there, and why is said |

use db::rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// The takeover from the Python version, or anything else that mustn't be cut short by a new version starting.
pub const HELD: &str = "update_held";
/// A version put in, waiting to say so as it starts.
pub const INSTALLED: &str = "update_installed";
/// A version put back, waiting to say why.
pub const PUT_BACK: &str = "update_put_back";
/// A version not tried again by itself.
pub const FAILED: &str = "update_failed";

fn get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, String>(0)).optional().ok().flatten()
}

fn set(conn: &Connection, key: &str, value: Option<&str>) -> Result<(), String> {
    let done = match value {
        Some(value) => conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        ),
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [key]),
    };
    done.map(|_| ()).map_err(|error| format!("couldn't write {key} in the database: {error}"))
}

/// Holds every install back, saying `why` ("the takeover from the Python version is running"), until [`unhold`].
pub fn hold(conn: &Connection, why: &str) -> Result<(), String> {
    set(conn, HELD, Some(why))
}

/// Lets installs go ahead again.
pub fn unhold(conn: &Connection) -> Result<(), String> {
    set(conn, HELD, None)
}

/// Why installs are held back now, if they are.
pub fn held(conn: &Connection) -> Option<String> {
    get(conn, HELD).filter(|why| !why.trim().is_empty())
}

/// A note an update left: a version, the one before it, why, when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// The version it's about.
    pub version: String,
    /// The version before (installed: the one it replaced; put back: the one back now).
    pub other: String,
    /// Why (put back, failed).
    pub why: String,
    /// When (seconds since 1970).
    pub at: i64,
}

/// Writes a note under `key`.
pub fn write(conn: &Connection, key: &str, note: &Note) -> Result<(), String> {
    let value = json!({"version": note.version, "other": note.other, "why": note.why, "at": note.at});
    set(conn, key, Some(&value.to_string()))
}

/// The note under `key`, if one reads.
pub fn read(conn: &Connection, key: &str) -> Option<Note> {
    let value: Value = serde_json::from_str(&get(conn, key)?).ok()?;
    let text = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or("").to_string();
    let version = text("version");
    (!version.is_empty()).then(|| Note { version, other: text("other"), why: text("why"), at: value.get("at").and_then(Value::as_i64).unwrap_or(0) })
}

/// The note under `key`, taken away as it's read.
pub fn take(conn: &Connection, key: &str) -> Option<Note> {
    let note = read(conn, key);
    let _ = set(conn, key, None);
    note
}

/// Takes the note under `key` away.
pub fn clear(conn: &Connection, key: &str) -> Result<(), String> {
    set(conn, key, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_takeovers_guard_holds_every_install_until_its_let_go() {
        let db = db::Db::open_in_memory().unwrap();
        assert_eq!(held(db.conn()), None);
        hold(db.conn(), "the takeover from the Python version is running").unwrap();
        assert_eq!(held(db.conn()).as_deref(), Some("the takeover from the Python version is running"));
        unhold(db.conn()).unwrap();
        assert_eq!(held(db.conn()), None);
    }

    #[test]
    fn a_note_is_kept_for_the_next_version_and_taken_as_its_read() {
        let db = db::Db::open_in_memory().unwrap();
        let note = Note { version: "0.8.1".into(), other: "0.8.0".into(), why: "it ended at once".into(), at: 1_800_000_000 };
        write(db.conn(), PUT_BACK, &note).unwrap();
        assert_eq!(read(db.conn(), PUT_BACK), Some(note.clone()));
        assert_eq!(take(db.conn(), PUT_BACK), Some(note));
        assert_eq!(read(db.conn(), PUT_BACK), None, "said once");
        assert_eq!(take(db.conn(), FAILED), None);
    }
}
