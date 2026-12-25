//! How a server is known (05, E1, X10): by its folder's stats key (`data/stats-key.json`'s public half), plus its slug
//! when one folder holds several servers. Never by its name: a rename changes `servers.name` alone.
//!
//! - A server with a key is the row with that key and slug. In a folder of one server, the one row with that key is
//!   it, renamed.
//! - A brand-new server has no key until the program makes one: it's matched by its folder and slug until then, and
//!   its key is recorded as soon as it appears.
//! - Two folders with the same key (a folder copied by hand) are flagged: the later one is held, and is never taken
//!   for the first. A row whose folder has gone was moved: it follows the key to the new folder.

use std::path::{Path, PathBuf};

use db::rusqlite::{self, Connection, OptionalExtension, params};

use crate::folders::Found;
use crate::places::same_place;

/// One `servers` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its id: what every other table points at.
    pub id: i64,
    /// Its stats key, once known.
    pub stats_key: Option<String>,
    /// Its slug.
    pub slug: String,
    /// Its folder.
    pub folder: PathBuf,
    /// Its name now.
    pub name: String,
    /// When its folder went.
    pub gone: Option<i64>,
}

/// What a server found in a folder is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// This row: known already, or added now.
    Server(i64),
    /// A copy of another server's folder: held, never taken for it (said why).
    Held(String),
}

fn rows(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<Row>> {
    let mut statement = conn.prepare(sql)?;
    let found = statement.query_map(args, |row| {
        Ok(Row {
            id: row.get(0)?,
            stats_key: row.get(1)?,
            slug: row.get(2)?,
            folder: PathBuf::from(row.get::<_, String>(3)?),
            name: row.get(4)?,
            gone: row.get(5)?,
        })
    })?;
    found.collect()
}

const COLUMNS: &str = "SELECT id, stats_key, slug, folder, name, gone FROM servers";

/// Every row.
pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    rows(conn, &format!("{COLUMNS} ORDER BY id"), [])
}

/// One row by id.
pub fn row(conn: &Connection, id: i64) -> rusqlite::Result<Option<Row>> {
    Ok(rows(conn, &format!("{COLUMNS} WHERE id = ?1"), params![id])?.into_iter().next())
}

fn folder_text(folder: &Path) -> String {
    folder.to_string_lossy().into_owned()
}

/// Whether a server folder is still there as one: the folder holds a `dedicated.toml`.
fn still_there(folder: &Path) -> bool {
    folder.join(crate::folders::CONFIG).is_file()
}

/// Brings the row up to date with what was found: its name, slug, folder and key, and not gone.
fn update(conn: &Connection, id: i64, found: &Found) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE servers SET name = ?2, slug = ?3, folder = ?4, stats_key = COALESCE(?5, stats_key), gone = NULL
         WHERE id = ?1",
        params![id, found.name, found.slug, folder_text(&found.folder), found.stats_key],
    )?;
    Ok(())
}

/// What `found` is, against the `servers` table and the rest of this look (`scan`): its row (made now if it's new),
/// or held as a copy. `now` is seconds since 1970.
pub fn identify(conn: &Connection, found: &Found, scan: &[Found], now: i64) -> rusqlite::Result<Known> {
    if let Some(key) = &found.stats_key {
        let same = rows(conn, &format!("{COLUMNS} WHERE stats_key = ?1 AND slug = ?2"), params![key, found.slug])?;
        if let Some(row) = same.into_iter().next() {
            if same_place(&row.folder, &found.folder) {
                update(conn, row.id, found)?;
                return Ok(Known::Server(row.id));
            }
            // The same key and slug in another folder: a copy while the first is still there, else moved
            let first_here = scan.iter().any(|other| {
                same_place(&other.folder, &row.folder) && other.stats_key.as_deref() == Some(key) && other.slug == row.slug
            });
            if first_here || still_there(&row.folder) {
                return Ok(Known::Held(copied(found, &row.folder)));
            }
            update(conn, row.id, found)?;
            return Ok(Known::Server(row.id));
        }
        if found.in_folder == 1 {
            // One server in its folder: the one row with its key is it, renamed (or renamed and moved)
            let keyed = rows(conn, &format!("{COLUMNS} WHERE stats_key = ?1"), params![key])?;
            if let [row] = keyed.as_slice() {
                let others_here = scan.iter().any(|other| {
                    !same_place(&other.folder, &found.folder) && same_place(&other.folder, &row.folder)
                        && other.stats_key.as_deref() == Some(key)
                });
                if same_place(&row.folder, &found.folder) {
                    update(conn, row.id, found)?;
                    return Ok(Known::Server(row.id));
                }
                if others_here || still_there(&row.folder) {
                    return Ok(Known::Held(copied(found, &row.folder)));
                }
                update(conn, row.id, found)?;
                return Ok(Known::Server(row.id));
            }
        }
    }
    // By folder and slug: a server whose key hasn't appeared yet, or has just appeared (it's recorded now)
    let by_folder = rows(conn, &format!("{COLUMNS} WHERE slug = ?1"), params![found.slug])?
        .into_iter()
        .find(|row| {
            // Its key not recorded yet, the same, or replaced in place (the program made a new one there, and no
            // folder in this look has the old one)
            same_place(&row.folder, &found.folder)
                && (row.stats_key.is_none()
                    || row.stats_key == found.stats_key
                    || !scan.iter().any(|other| other.stats_key.is_some() && other.stats_key == row.stats_key))
        });
    if let Some(row) = by_folder {
        update(conn, row.id, found)?;
        return Ok(Known::Server(row.id));
    }
    if found.in_folder == 1 {
        // One server in its folder, renamed before the program made its key: the one row of that folder without a
        // key yet is it (05: by folder until the key appears; the table keeps no place in the file)
        let here: Vec<Row> = rows(conn, &format!("{COLUMNS} WHERE stats_key IS NULL AND gone IS NULL"), [])?
            .into_iter()
            .filter(|row| same_place(&row.folder, &found.folder))
            .collect();
        if let [row] = here.as_slice() {
            update(conn, row.id, found)?;
            return Ok(Known::Server(row.id));
        }
    }
    conn.execute(
        "INSERT INTO servers (stats_key, slug, folder, name, added) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![found.stats_key, found.slug, folder_text(&found.folder), found.name, now],
    )?;
    Ok(Known::Server(conn.last_insert_rowid()))
}

fn copied(found: &Found, first: &Path) -> String {
    format!(
        "its data/stats-key.json is {}'s too (a copy of that folder?): it's left out, never taken for that server. \
         Give the copy its own key: delete its data/stats-key.json and the program makes a new one at its next start",
        first.display()
    )
    .replacen("its data", &format!("{}'s data", found.folder.display()), 1)
}

/// A server's folder has gone: its row is kept (its history points at it), marked gone.
pub fn gone(conn: &Connection, id: i64, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE servers SET gone = ?2 WHERE id = ?1 AND gone IS NULL", params![id, now])?;
    Ok(())
}

/// A server's id by its key and slug (for tests and the exporter's checks).
pub fn by_key(conn: &Connection, key: &str, slug: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT id FROM servers WHERE stats_key = ?1 AND slug = ?2", params![key, slug], |row| row.get(0))
        .optional()
}
