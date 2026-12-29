// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's one database (design/05, D13): everything it keeps, in one SQLite file. No loose files.
//!
//! [`Db::open`] opens it (WAL mode, foreign keys checked) and brings its schema up to date. The schema's versions
//! are in [`MIGRATIONS`]; each runs once, in order, inside a transaction, and the version is recorded in `meta`.
//! [`Db::clean_up`] applies every table's retention ([`retention`]).
//!
//! **A version put back reads its database again** (05 rule 9, Python's rule that data an older version can't read
//! waits until the new one has proved itself): before a migration raises the data folder's database, a copy of it as
//! it is is kept ([`Db::open_unfolded`], [`copy_before`]); a Huragok putting a newer version back that finds the schema
//! raised past what it reads sets that database aside and puts the copy back ([`put_back`]).
//!
//! In the service one thread owns the connection; everything else sends it work.

#![warn(missing_docs)]

pub mod fold;
pub mod retention;

use std::path::{Path, PathBuf};

pub use rusqlite;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

/// The schema's versions, in order. Never edit one that has shipped: add the next.
/// Version 1 is the contract with the Python exporter (it writes that one); later ones are Rust's own, and come to an
/// exported database as it's opened.
pub const MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("schema_1.sql")),
    (2, include_str!("schema_2.sql")),
    (3, include_str!("schema_3.sql")),
    (4, include_str!("schema_4.sql")),
    (5, include_str!("schema_5.sql")),
    (6, include_str!("schema_6.sql")),
    (7, include_str!("schema_7.sql")),
    (8, include_str!("schema_8.sql")),
    (9, include_str!("schema_9.sql")),
    (10, include_str!("schema_10.sql")),
    (11, include_str!("schema_11.sql")),
    (12, include_str!("schema_12.sql")),
    (13, include_str!("schema_13.sql")),
    (14, include_str!("schema_14.sql")),
    (15, include_str!("schema_15.sql")),
];

/// The newest schema version this build knows.
pub const SCHEMA_VERSION: u32 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// What went wrong opening or using the database.
#[derive(Debug)]
pub enum Error {
    /// SQLite's own error.
    Sqlite(rusqlite::Error),
    /// The file was made by a newer Huragok: this one won't touch it.
    Newer {
        /// The file's version.
        found: u32,
        /// This build's newest.
        known: u32,
        /// The newest copy kept beside it before a migration that this build reads ([`copy_before`]), to put back.
        copy: Option<PathBuf>,
    },
    /// No copy of the data folder's database could be kept before a migration that would raise its schema
    /// ([`Db::open_unfolded`]), so it wasn't raised: an older version put back would find it unreadable.
    CopyFailed {
        /// Where the copy was to be.
        copy: PathBuf,
        /// Why it couldn't be.
        why: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sqlite(error) => write!(f, "the database: {error}"),
            Error::Newer { found, known, copy } => {
                write!(
                    f,
                    "the database is from a newer Huragok (schema {found}; this one knows up to {known}): nothing was \
                     changed. Install the newer version again"
                )?;
                match copy {
                    Some(copy) => write!(
                        f,
                        ", or put back the copy made before it, {}: with Huragok stopped, move the database and its -wal \
                         and -shm aside, and rename the copy to the database's name",
                        copy.display()
                    ),
                    None => write!(f, "; there's no copy made before it beside the database to put back"),
                }
            }
            Error::CopyFailed { copy, why } => write!(
                f,
                "couldn't keep a copy of the database as {} before bringing its schema up ({why}): nothing was changed",
                copy.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Sqlite(error)
    }
}

/// The open database.
pub struct Db {
    conn: Connection,
}

impl Db {
    /// Opens the file (making it if it isn't there) and brings its schema up to date. Its close folds the write-ahead
    /// log into the file, as the last connection's close does: a file made to be moved or copied as it is (an export
    /// being made, a copy staged) holds everything once it's closed. No copy is kept before a migration here: an export
    /// or a staged copy is never what an older version put back opens.
    pub fn open(path: &Path) -> Result<Db, Error> {
        Db::ready(connect(path)?).map_err(|error| error.naming_a_copy(path))
    }

    /// [`Db::open`] for the data folder's own database (the service's and every command's), whose close never folds the
    /// write-ahead log into the file: the log stays beside it (`huragok.db-wal`) and the next opening reads it, so
    /// nothing is lost (it's as safe there as every commit is with `synchronous=NORMAL`). The fold makes the disk write
    /// everything through twice, and under heavy writing on the computer one such sync was seen to take 57 s (WSL,
    /// 4 December 2026): the service's stop waited on it with the data folder held, past `huragok stop`'s 60 s, and
    /// with only the service's close spared, the next program to close the database (a start by the system that stays
    /// stopped) waited on it instead. SQLite still folds the log in as it grows (every 1,000 pages), and a checkpoint
    /// asked for still folds it (the takeover asks before it moves the file; moving the data folder moves the log too).
    ///
    /// **Before a migration raises its schema** (a database that has one, not a fresh file), a copy of it as it is,
    /// what its log holds included, is kept as [`copy_before`] `huragok` (this program's version), for [`put_back`]
    /// should this version be put back (05 rule 9). It's made by SQLite (`VACUUM INTO` a file of this process's own,
    /// then renamed), never by copying the file, which would miss the log; a copy of that name left from before is
    /// replaced, as it's older than the database it was made from. A copy that can't be made leaves the schema as it
    /// was ([`Error::CopyFailed`]): the version that would raise it doesn't start, and the one before it reads the
    /// database still.
    pub fn open_unfolded(path: &Path, huragok: &str) -> Result<Db, Error> {
        let conn = connect(path)?;
        conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        let found = version(&conn)?;
        if found > 0 && found < SCHEMA_VERSION {
            keep_copy(&conn, &copy_before(path, huragok), found)?;
        }
        Db::ready(conn).map_err(|error| error.naming_a_copy(path))
    }

    /// A database in memory, for tests and checks.
    pub fn open_in_memory() -> Result<Db, Error> {
        Db::ready(Connection::open_in_memory()?)
    }

    fn ready(mut conn: Connection) -> Result<Db, Error> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        migrate(&mut conn)?;
        Ok(Db { conn })
    }

    /// The connection, for the code that owns it.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// The connection, for writes that need a transaction.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// The schema version of the open file.
    pub fn version(&self) -> Result<u32, Error> {
        Ok(version(&self.conn)?)
    }

    /// Applies every table's retention as of `now` (seconds since 1970). Returns how many rows each rule removed.
    pub fn clean_up(&mut self, now: i64) -> Result<Vec<(&'static str, usize)>, Error> {
        retention::clean_up(&mut self.conn, now)
    }
}

fn version(conn: &Connection) -> rusqlite::Result<u32> {
    let has_meta: bool = conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta'", [], |_| Ok(true))
        .optional()?
        .unwrap_or(false);
    if !has_meta {
        return Ok(0);
    }
    let found: Option<String> =
        conn.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0)).optional()?;
    Ok(found.and_then(|text| text.parse().ok()).unwrap_or(0))
}

/// The file opened as every opening has it: WAL mode, `synchronous=NORMAL`.
fn connect(path: &Path) -> Result<Connection, Error> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(conn)
}

/// `<file><ending>` beside the file.
fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    path.with_file_name(name)
}

/// The copy of the database at `path` kept before Huragok `version` raised its schema (05 rule 9):
/// `huragok.db.before-0.8.1` beside it. `version` is the program's own, which its release's tag is exactly
/// (`docs/releasing.md`), so the version putting it back names the same file.
pub fn copy_before(path: &Path, version: &str) -> PathBuf {
    beside(path, &format!(".before-{version}"))
}

/// What a database set aside by [`put_back`] is named: `huragok.db.after-0.8.1` (what 0.8.1 left), or `-2`, `-3`…
/// when that's taken (by it or its log).
fn set_aside_name(path: &Path, version: &str) -> PathBuf {
    let taken = |name: &Path| ["", "-wal", "-shm", "-journal"].iter().any(|ending| beside(name, ending).exists());
    let mut name = beside(path, &format!(".after-{version}"));
    let mut n = 2;
    while taken(&name) {
        name = beside(path, &format!(".after-{version}-{n}"));
        n += 1;
    }
    name
}

/// The database as it is at schema `found`, what its log holds included, kept at `copy` by SQLite: `VACUUM INTO` a file
/// of this opening's own beside it (this process's number and a count, so two programs, or two threads of one, opening
/// it at once never write one file), then renamed to `copy`,
/// so a copy under that name is always whole. A copy left there before is replaced: it's older than the database. One
/// that came out at another schema (another program raised it meanwhile, and kept its own copy first) is thrown away,
/// never put over that program's.
fn keep_copy(conn: &Connection, copy: &Path, found: u32) -> Result<(), Error> {
    let name = copy.file_name().unwrap_or_default().to_string_lossy();
    static OPENINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let opening = OPENINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let making = copy.with_file_name(format!(".{name}.{}-{opening}.making", std::process::id()));
    let _ = std::fs::remove_file(&making); // this process's own, left by a run before with its number: VACUUM INTO writes only a new file
    let made = conn.execute("VACUUM INTO ?1", [making.to_string_lossy()]).map_err(|error| error.to_string()).and_then(|_| {
        match schema_of(&making) {
            Ok(schema) if schema == found => std::fs::rename(&making, copy).map_err(|error| error.to_string()),
            Ok(_) => std::fs::remove_file(&making).map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        }
    });
    made.map_err(|why| {
        let _ = std::fs::remove_file(&making);
        Error::CopyFailed { copy: copy.to_path_buf(), why }
    })
}

/// The schema version of the database at `path`, read without changing anything in it (0: none recorded).
pub fn schema_of(path: &Path) -> Result<u32, Error> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    Ok(version(&conn)?)
}

/// Whether this build opens the database at `path` (none there opens as a fresh one): read without changing anything.
/// One a newer Huragok raised is refused as opening it would be ([`Error::Newer`], the copy to put back named), so a
/// caller can stop before it changes anything else (`huragok install` of an older build, before its program goes in).
pub fn readable(path: &Path) -> Result<(), Error> {
    if !path.exists() {
        return Ok(());
    }
    match schema_of(path)? {
        found if found > SCHEMA_VERSION => Err(Error::Newer { found, known: SCHEMA_VERSION, copy: None }.naming_a_copy(path)),
        _ => Ok(()),
    }
}

/// Whether a file beside the database is a copy kept before a migration (not the takeover's, nor a log or a file being
/// made).
fn is_copy_before(database: &str, file: &str) -> bool {
    file.starts_with(&format!("{database}.before-"))
        && !file.starts_with(&format!("{database}.before-takeover-"))
        && !["-wal", "-shm", "-journal", ".making"].iter().any(|ending| file.ends_with(ending))
}

/// The newest copy kept before a migration beside the database at `path` that this build reads, if there is one.
fn copy_to_put_back(path: &Path) -> Option<PathBuf> {
    let database = path.file_name()?.to_str()?;
    let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let file = entry.file_name();
        if !file.to_str().is_some_and(|file| is_copy_before(database, file)) {
            continue;
        }
        let copy = entry.path();
        let Ok(made) = entry.metadata().and_then(|meta| meta.modified()) else { continue };
        if matches!(schema_of(&copy), Ok(1..=SCHEMA_VERSION)) && newest.as_ref().is_none_or(|(at, _)| made > *at) {
            newest = Some((made, copy));
        }
    }
    newest.map(|(_, copy)| copy)
}

impl Error {
    /// A [`Error::Newer`] naming the copy beside `path` that this build could put back, if there is one.
    fn naming_a_copy(self, path: &Path) -> Error {
        match self {
            Error::Newer { found, known, copy: None } => Error::Newer { found, known, copy: copy_to_put_back(path) },
            other => other,
        }
    }
}

/// What [`put_back`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PutBack {
    /// This build reads the database: nothing was touched.
    Readable,
    /// The database was newer than this build reads: it was set aside as `aside` (with its `-wal` and `-shm`, renamed,
    /// never deleted: what the newer version wrote is there), and `copy` put in its place.
    Restored {
        /// The schema the newer version had brought it to.
        found: u32,
        /// The copy put back (renamed into the database's place: it isn't beside it any more).
        copy: PathBuf,
        /// Where the newer version's database is now.
        aside: PathBuf,
    },
    /// The database is newer than this build reads, and no copy this build reads was there to put back: nothing was
    /// touched.
    Left {
        /// The schema the newer version had brought it to.
        found: u32,
        /// Why the copy couldn't be put back.
        why: String,
    },
}

/// For a Huragok putting `version` back after it didn't prove itself (D25), with nothing holding the database: when
/// `version` raised the schema of the database at `path` past what this build reads, the database is set aside, its
/// `-wal` and `-shm` with it, as `huragok.db.after-<version>` (renamed, never deleted), and the copy kept before
/// that migration ([`copy_before`] `version`) is put in its place, so this build opens it as it was before `version`
/// started. What `version` wrote while it was tried stays in the one set aside. A database this build reads, or one
/// with no copy to put back, is left as it is. An error says why the renames couldn't be done; what was moved is put
/// back first.
pub fn put_back(path: &Path, version: &str) -> Result<PutBack, String> {
    put_back_knowing(path, version, SCHEMA_VERSION)
}

/// [`put_back`] for a build that knows schemas up to `known` (tests stand in for an older one).
fn put_back_knowing(path: &Path, version: &str, known: u32) -> Result<PutBack, String> {
    if !path.exists() {
        return Ok(PutBack::Readable);
    }
    let found = schema_of(path).map_err(|error| format!("couldn't read its schema ({error})"))?;
    if found <= known {
        return Ok(PutBack::Readable);
    }
    let copy = copy_before(path, version);
    if !copy.is_file() {
        return Ok(PutBack::Left { found, why: format!("there's no copy made before {version} ({}) to put back", copy.display()) });
    }
    match schema_of(&copy) {
        Ok(schema) if (1..=known).contains(&schema) => {}
        Ok(schema) => return Ok(PutBack::Left { found, why: format!("the copy made before {version} ({}) is at schema {schema}, which isn't one this version reads", copy.display()) }),
        Err(error) => return Ok(PutBack::Left { found, why: format!("the copy made before {version} ({}) doesn't open ({error})", copy.display()) }),
    }
    let aside = set_aside_name(path, version);
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let undo = |moved: &[(PathBuf, PathBuf)]| {
        for (from, to) in moved.iter().rev() {
            let _ = std::fs::rename(to, from);
        }
    };
    for ending in ["", "-wal", "-shm", "-journal"] {
        let (from, to) = (beside(path, ending), beside(&aside, ending));
        if !from.exists() {
            continue;
        }
        if let Err(error) = std::fs::rename(&from, &to) {
            undo(&moved);
            return Err(format!("couldn't set {} aside ({error}); nothing was changed", from.display()));
        }
        moved.push((from, to));
    }
    if let Err(error) = std::fs::rename(&copy, path) {
        undo(&moved);
        return Err(format!("couldn't put {} in its place ({error}); nothing was changed", copy.display()));
    }
    Ok(PutBack::Restored { found, copy, aside })
}

/// Brings the schema up to date, one migration at a time, each in its own transaction. Each is run only after its
/// write lock is taken (`BEGIN IMMEDIATE`) and the version read again under it: two programs first opening an older
/// database at once (just after an update, the new service and a command or the window) never both run the same one.
/// The second waits for the first's (up to the busy timeout), then finds it done. Read outside a lock instead, both read
/// the old version and the second's `ALTER TABLE` failed ("duplicate column"), so it refused to open. A database
/// already current takes no write lock.
fn migrate(conn: &mut Connection) -> Result<(), Error> {
    loop {
        let found = version(conn)?;
        if found > SCHEMA_VERSION {
            return Err(Error::Newer { found, known: SCHEMA_VERSION, copy: None });
        }
        if found == SCHEMA_VERSION {
            return Ok(());
        }
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let found = version(&tx)?;
        if found > SCHEMA_VERSION {
            return Err(Error::Newer { found, known: SCHEMA_VERSION, copy: None });
        }
        let Some(&(number, sql)) = MIGRATIONS.iter().find(|(number, _)| *number > found) else {
            return Ok(()); // another program brought it up to date meanwhile
        };
        if number == 11 {
            fold::prepare(&tx)?; // what the fold's SQL can't do: the messages made ones a rule holds whole
        }
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![number.to_string()],
        )?;
        tx.commit()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_database_gets_the_whole_schema() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.version().unwrap(), SCHEMA_VERSION);
        let tables: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(tables >= 45, "{tables} tables");
    }

    #[test]
    fn opening_again_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("huragok-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huragok.db");
        {
            let db = Db::open(&path).unwrap();
            db.conn().execute("INSERT INTO meta (key, value) VALUES ('install_id', 'abc')", []).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.version().unwrap(), SCHEMA_VERSION);
        let kept: String = db.conn().query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "abc");
        let mode: String = db.conn().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        drop(db);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_data_folders_close_leaves_the_log_unfolded_and_the_next_opening_reads_it() {
        let dir = std::env::temp_dir().join(format!("huragok-db-unfolded-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huragok.db");
        let log_size = || std::fs::metadata(dir.join("huragok.db-wal")).map_or(0, |m| m.len());
        let file_size = || std::fs::metadata(&path).map_or(0, |m| m.len());
        let db = Db::open_unfolded(&path, "0.8.0").unwrap();
        db.conn().execute("INSERT INTO meta (key, value) VALUES ('install_id', 'kept')", []).unwrap();
        let before = file_size();
        drop(db);
        assert!(log_size() > 0, "the log left as it was, never folded (synced) at the close");
        assert_eq!(file_size(), before, "nothing folded into the file");
        // The next opening reads it, and closes it unfolded too: a program closing it later never syncs either
        let db = Db::open_unfolded(&path, "0.8.0").unwrap();
        let kept: String = db.conn().query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "kept", "read from the log");
        drop(db);
        assert!(log_size() > 0, "still unfolded");
        // A checkpoint asked for folds it, as the takeover asks before it moves the file
        let db = Db::open_unfolded(&path, "0.8.0").unwrap();
        db.conn().query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        assert_eq!(log_size(), 0, "folded when asked");
        drop(db);
        let db = Db::open_unfolded(&path, "0.8.0").unwrap();
        let kept: String = db.conn().query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "kept", "in the file now");
        db.conn().execute("UPDATE meta SET value = 'later' WHERE key = 'install_id'", []).unwrap();
        drop(db);
        assert!(log_size() > 0, "left unfolded again");
        // A plain opening's close folds it all in: a file to be moved or copied alone holds everything
        drop(Db::open(&path).unwrap());
        assert!(!dir.join("huragok.db-wal").exists(), "folded in by a plain close");
        let alone = dir.join("copy.db");
        std::fs::copy(&path, &alone).unwrap();
        let db = Db::open(&alone).unwrap();
        let kept: String = db.conn().query_row("SELECT value FROM meta WHERE key = 'install_id'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "later", "the file alone holds it");
        drop(db);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_database_from_a_newer_huragok_is_left_alone() {
        let db = Db::open_in_memory().unwrap();
        db.conn().execute("UPDATE meta SET value = '999' WHERE key = 'schema_version'", []).unwrap();
        let mut conn = db.conn;
        match migrate(&mut conn) {
            Err(Error::Newer { found: 999, known, copy: None }) => assert_eq!(known, SCHEMA_VERSION),
            other => panic!("expected Newer, got {other:?}"),
        }
    }

    #[test]
    fn version_4_takes_the_host_rank_and_keeps_every_rank_written_before() {
        // A database at version 3 with ranks in it (the exporter's, say), then brought up to date
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= 3) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'aa', 0, 0), (2, 'bb', 0, 0)", []).unwrap();
        conn.execute("INSERT INTO ranks (player, rank, by_name, time, note) VALUES (1, 'faculty', 'Host', 5, 'Alice: the owner')", []).unwrap();
        conn.execute("INSERT INTO command_ranks (command, rank) VALUES ('ban', 'moderator')", []).unwrap();
        assert!(conn.execute("INSERT INTO ranks (player, rank, time) VALUES (2, 'host', 1)", []).is_err(), "version 3 doesn't know it");
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION, "brought up to date, through 4");
        let kept: (String, String, i64, String) = conn.query_row("SELECT rank, by_name, time, note FROM ranks WHERE player = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(kept, ("faculty".into(), "Host".into(), 5, "Alice: the owner".into()));
        conn.execute("INSERT INTO ranks (player, rank, time) VALUES (2, 'host', 1)", []).unwrap();
        conn.execute("INSERT INTO command_ranks (command, rank) VALUES ('admin', 'host')", []).unwrap();
        assert!(conn.execute("INSERT INTO command_ranks (command, rank) VALUES ('kick', 'boss')", []).is_err(), "still checked");
        assert_eq!(conn.query_row("SELECT rank FROM command_ranks WHERE command = 'ban'", [], |r| r.get::<_, String>(0)).unwrap(), "moderator");
        // Still pointing at the players: a rank for nobody is refused
        assert!(conn.execute("INSERT INTO ranks (player, rank, time) VALUES (99, 'member', 1)", []).is_err());
    }

    #[test]
    fn version_6_keeps_every_mute_as_one_of_both_and_told() {
        // A database at version 5 with a mute in it, then brought up to date (P15: mute kinds, shadow mutes)
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= 5) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'aa', 0, 0)", []).unwrap();
        conn.execute("INSERT INTO mutes (player, time, by_name, reason, duration, starts, ends) VALUES (1, 5, 'Mod', 'spam', 60, 5, 65)", []).unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let kept: (String, i64, String, i64) = conn.query_row("SELECT kind, shadow, reason, ends FROM mutes", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(kept, ("all".into(), 0, "spam".into(), 65));
        conn.execute("INSERT INTO mutes (player, time, by_name, kind, shadow) VALUES (1, 6, 'Mod', 'voice', 1)", []).unwrap();
        assert!(conn.execute("INSERT INTO mutes (player, time, by_name, kind) VALUES (1, 7, 'Mod', 'chat')", []).is_err(), "kinds are checked");
    }

    #[test]
    fn version_7_keeps_findings_of_six_kinds_each_with_its_evidence_and_who_saw_it() {
        // A database at version 6, then brought up to date (D35: findings)
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= 6) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'aa', 0, 0)", []).unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let add = |kind: &str, review: i64| conn.execute("INSERT INTO findings (time, kind, review, player, title) VALUES (5, ?1, ?2, 1, 'x')", params![kind, review]);
        for kind in ["call", "accusation", "kick_votes", "kill_burst", "kill_rate", "anti_cheat"] {
            add(kind, 1).unwrap();
        }
        assert!(add("perfection", 0).is_err(), "kinds are checked");
        assert!(add("call", 2).is_err());
        assert!(conn.execute("INSERT INTO findings (time, kind, review, player, title) VALUES (5, 'call', 1, 99, 'x')", []).is_err(), "whom it's about is a player");
        conn.execute("UPDATE findings SET seen = 6, seen_by = 'Host' WHERE id = 1", []).unwrap();
    }

    #[test]
    fn version_9_keeps_rounds_of_counts_alone_whether_from_7_or_from_the_answers_rounds_8() {
        // P26 (E8): an install at 7 goes 7 -> 8 -> 9, one at 8 (the moderation answers round) 8 -> 9
        for from in [7, 8] {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= from) {
                conn.execute_batch(sql).unwrap();
                conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
            }
            assert!(conn.execute("INSERT INTO rounds (map, mode, started, ended, seconds, players_peak) VALUES ('a', 'b', 0, 1, 1, 0)", []).is_err(), "{from} has none");
            conn.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'A', 0)", []).unwrap();
            migrate(&mut conn).unwrap();
            assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION, "from {from}");
            conn.execute(
                "INSERT INTO rounds (server, map, mode, started, ended, seconds, players_peak, players_end) VALUES (1, 'Guardian', 'Slayer', 10, 610, 600, 12, NULL)",
                [],
            )
            .unwrap();
            assert!(conn.execute("INSERT INTO rounds (server, map, mode, started, ended, seconds, players_peak) VALUES (99, 'x', 'y', 0, 1, 1, 0)", []).is_err(), "its server is a server");
        }
    }

    #[test]
    fn a_name_is_never_a_key_and_a_rename_touches_one_row() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute(
            "INSERT INTO servers (id, stats_key, slug, folder, name, added) VALUES (1, 'KEY', 'alpha', 'A', 'Alpha', 0)",
            [],
        )
        .unwrap();
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'abcdef0123456789', 0, 0)", [])
            .unwrap();
        c.execute(
            "INSERT INTO actions (time, kind, player, server, by_name, source) VALUES (1, 'ban', 1, 1, 'Mod', 'command')",
            [],
        )
        .unwrap();
        c.execute("UPDATE servers SET name = 'Alpha Prime' WHERE id = 1", []).unwrap();
        let (name, kind): (String, String) = c
            .query_row("SELECT s.name, a.kind FROM actions a JOIN servers s ON s.id = a.server", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), kind.as_str()), ("Alpha Prime", "ban"));
    }

    #[test]
    fn one_folder_key_names_one_server_per_slug() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        let add = |slug: &str, key: Option<&str>| {
            c.execute(
                "INSERT INTO servers (stats_key, slug, folder, name, added) VALUES (?1, ?2, 'F', ?2, 0)",
                params![key, slug],
            )
        };
        add("a", Some("K")).unwrap();
        add("b", Some("K")).unwrap(); // a second server in the same folder
        assert!(add("a", Some("K")).is_err(), "the same key and slug twice");
        add("new", None).unwrap(); // no key yet: matched by folder until one appears
        add("new2", None).unwrap();
    }

    #[test]
    fn the_schema_checks_what_it_can() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        assert!(c.execute("INSERT INTO events (time, part, level, kind, text) VALUES (0, 'NOPE', 'info', 'x', 'y')", []).is_err());
        assert!(c.execute("INSERT INTO event_rules (name, trigger, steps, cooldown, per_hour, position, made, made_by) VALUES ('x', '{}', '[]', 0, 601, 1, 0, 'x')", []).is_err(), "600 an hour at most (0: none, schema 14)");
        assert!(c.execute("INSERT INTO standing (kind, since) VALUES ('ban', 0)", []).is_err(), "a ban needs a player or an IP");
        assert!(c.execute("INSERT INTO actions (time, kind, player, by_name, source) VALUES (0, 'ban', 42, 'x', 'y')", []).is_err(),
            "foreign keys are checked");
        assert!(c.execute("INSERT INTO players (player_id, first_seen, last_seen) VALUES ('id', 'yesterday', 0)", []).is_err(),
            "STRICT tables check types");
        // Art and sounds (schema 5): an image or a sound, the host's own or a pack's
        let art = "INSERT INTO art (slot, kind, name, media, bytes, sha256, source, added) VALUES (?1, ?2, 'x', 'image/png', x'89', '00', ?3, 0)";
        c.execute(art, ["mark", "image", "own"]).unwrap();
        c.execute(art, ["face.happy", "image", "pack:halo@1.0.0"]).unwrap();
        assert!(c.execute(art, ["sound.alert", "music", "own"]).is_err());
        assert!(c.execute(art, ["sound.alert", "sound", "downloaded"]).is_err(), "own, or a pack's");
        assert!(c.execute(art, ["mark", "image", "own"]).is_err(), "one entry a slot");
    }

    #[test]
    fn ticket_numbers_are_never_used_twice() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        let open = || {
            c.execute("INSERT INTO tickets (opened, touched, kind, state) VALUES (0, 0, 'report', 'open')", []).unwrap();
            c.last_insert_rowid()
        };
        let first = open();
        c.execute("DELETE FROM tickets", []).unwrap(); // starting over
        assert!(open() > first);
    }
}

#[cfg(test)]
mod vergils_tables {
    use super::*;

    #[test]
    fn a_mute_keeps_when_it_was_given_and_waits_for_its_start() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'p1', 0, 0)", []).unwrap();
        assert!(
            c.execute("INSERT INTO mutes (player, by_name, duration) VALUES (1, 'Mod', 600)", []).is_err(),
            "a mute says when it was given"
        );
        c.execute("INSERT INTO mutes (player, time, by_name, duration) VALUES (1, 100, 'Mod', 600)", []).unwrap();
        let (starts, ends): (Option<i64>, Option<i64>) =
            c.query_row("SELECT starts, ends FROM mutes", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((starts, ends), (None, None), "waiting for them to be back");
    }

    #[test]
    fn an_echo_names_what_was_sent_and_goes_once_its_window_is_up() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'Alpha', 0)", []).unwrap();
        c.execute("INSERT INTO echoes (server, kind, target, until) VALUES (1, 'ban', 'abc', 100)", []).unwrap();
        c.execute("INSERT INTO echoes (server, kind, target, until) VALUES (1, 'admin', 'abc', 2000)", []).unwrap();
        assert!(c.execute("INSERT INTO echoes (server, kind, target, until) VALUES (1, 'say', 'x', 1)", []).is_err());
        db.clean_up(1000).unwrap();
        let left: i64 = db.conn().query_row("SELECT count(*) FROM echoes", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }
}

#[cfg(test)]
mod gaps_the_exporter_found {
    use super::*;

    fn with_a_player_and_a_server(db: &Db) {
        let c = db.conn();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'Alpha', 0)", []).unwrap();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (2, 'b', 'B', 'Bravo', 0)", []).unwrap();
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'p1', 0, 0)", []).unwrap();
        c.execute("INSERT INTO word_rules (id, name, words, position) VALUES (1, 'slurs', 'x', 0)", []).unwrap();
    }

    #[test]
    fn a_notify_is_one_a_member_thing_and_server_and_every_server_is_one_too() {
        let db = Db::open_in_memory().unwrap();
        with_a_player_and_a_server(&db);
        let c = db.conn();
        let add = |server: Option<i64>| {
            c.execute("INSERT INTO subscriptions (member, kind, value, server) VALUES ('555', 'players', '8', ?1)", params![server])
        };
        add(Some(1)).unwrap();
        add(Some(2)).unwrap(); // the same thing on another server: kept apart (Python's key had the server in it)
        add(None).unwrap();
        assert!(add(Some(1)).is_err(), "the same server twice");
        assert!(add(None).is_err(), "every server twice");
    }

    #[test]
    fn a_strike_says_what_it_did_and_only_a_kick_then_mute_has_a_kick() {
        let db = Db::open_in_memory().unwrap();
        with_a_player_and_a_server(&db);
        let c = db.conn();
        let strike = |does: &str, duration: Option<i64>, kick: Option<i64>| {
            c.execute(
                "INSERT INTO strikes (time, player, rule, step, source, by_name, does, duration, kick) VALUES (0, 1, 1, 1, 'chat', 'Vergil', ?1, ?2, ?3)",
                params![does, duration, kick],
            )
        };
        strike("kick_then_mute", Some(86_400), Some(3_600)).unwrap();
        strike("mute", Some(600), None).unwrap();
        assert!(strike("mute", Some(600), Some(60)).is_err(), "a mute has no kick before it");
        assert!(strike("warn", None, None).is_err(), "a step's own words");
        let ok: i64 = c.query_row("SELECT ok FROM strikes WHERE does = 'mute'", [], |r| r.get(0)).unwrap();
        assert_eq!(ok, 1, "taken unless the server said otherwise");
    }

    #[test]
    fn a_request_says_who_may_confirm_it_and_what_ran() {
        let db = Db::open_in_memory().unwrap();
        with_a_player_and_a_server(&db);
        let c = db.conn();
        let add = |needs: Option<&str>| {
            c.execute(
                "INSERT INTO requests (time, by_name, command, status, needs, ran) VALUES (0, 'Carol', 'strike', 'confirmed', ?1, '!strike Dave slurs')",
                params![needs],
            )
        };
        add(Some("admin")).unwrap();
        add(None).unwrap();
        assert!(add(Some("faculty")).is_err(), "admin, or a moderator or admin");
    }

    #[test]
    fn a_games_rows_go_with_it_and_its_kill_feed_hangs_off_the_game_not_its_report() {
        let db = Db::open_in_memory().unwrap();
        with_a_player_and_a_server(&db);
        let c = db.conn();
        c.execute(
            "INSERT INTO games (id, game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, winner,
             players, received) VALUES (1, 'g-1', 1, 'guardian', 'Guardian', 'Slayer', 'Slayer', 0, 0, 0, 100, '', 1, 100)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO game_players (id, game, player, name, place, score, kills, deaths, assists, betrayals, suicides,
             headshots, best_streak, seconds, quit, result, ended) VALUES (1, 1, 1, 'Alice', 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 'none', 100)",
            [],
        )
        .unwrap();
        c.execute("INSERT INTO stat_names (id, kind, name) VALUES (1, 'medal', 'double_kill')", []).unwrap();
        c.execute("INSERT INTO game_medals VALUES (1, 1, 2)", []).unwrap();
        c.execute("INSERT INTO game_kills (game, kills, kept_until) VALUES (1, x'00', 200)", []).unwrap(); // no raw report: a game older than 30 days
        assert!(c.execute("INSERT INTO stat_names (kind, name) VALUES ('medal', 'double_kill')", []).is_err(), "each name once");
        assert!(
            c.execute("UPDATE game_players SET result = 'won' WHERE id = 1", []).is_err(),
            "win, loss, tie or none"
        );
        c.execute("DELETE FROM games WHERE id = 1", []).unwrap();
        let left: i64 = c
            .query_row("SELECT (SELECT count(*) FROM game_players) + (SELECT count(*) FROM game_medals) + (SELECT count(*) FROM game_kills)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_key_the_toggles_wrote_is_remembered_apart_from_a_timer() {
        let db = Db::open_in_memory().unwrap();
        with_a_player_and_a_server(&db);
        let c = db.conn();
        c.execute("INSERT INTO voice_toggled (server, key, had_own, time) VALUES (1, 'voice_global', 0, 5)", []).unwrap();
        assert!(
            c.execute("INSERT INTO voice_toggles (server, key, value, had_own, time) VALUES (1, 'voice_global', 'false', 0, 5)", []).is_err(),
            "a timer says when it's up"
        );
    }
}

#[cfg(test)]
mod word_rule_steps {
    use super::*;

    #[test]
    fn a_kick_then_mute_step_keeps_both_times_and_only_it_has_a_kick() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO word_rules (id, name, words, position) VALUES (1, 'slurs', 'x', 0)", []).unwrap();
        c.execute("INSERT INTO word_rule_steps VALUES (1, 1, 'kick_then_mute', 86400, 3600)", []).unwrap();
        let (mute, kick): (i64, i64) =
            c.query_row("SELECT duration, kick FROM word_rule_steps WHERE rule = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((mute, kick), (86400, 3600));
        assert!(c.execute("INSERT INTO word_rule_steps VALUES (1, 2, 'mute', 600, 60)", []).is_err(), "a mute has no kick");
    }
}

#[cfg(test)]
mod version_8 {
    use super::*;

    #[test]
    fn version_11_folds_the_interval_messages_into_timer_rules_one_for_each_server_and_interval() {
        // E9's fold (design/rules-engine.md): every interval message becomes part of a timer rule, its text and timing
        // kept, and the old table goes
        let mut conn = at_version(10);
        conn.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0)", []).unwrap();
        conn.execute(
            "INSERT INTO event_rules (id, name, trigger, steps, cooldown, per_hour, position, made, made_by) VALUES (7, 'Before', '{}', '[]', 0, 1, 3, 0, 'Host')",
            [],
        )
        .unwrap();
        let add = |server: Option<i64>, every: i64, text: &str, position: i64| {
            conn.execute("INSERT INTO interval_messages (server, every, text, position) VALUES (?1, ?2, ?3, ?4)", params![server, every, text, position]).unwrap();
        };
        add(None, 1800, "Join our {discord}", 1);
        add(Some(1), 1800, "Alpha one", 2);
        add(None, 1800, "Be\u{200b} nice\t", 3);
        add(None, 90, "Ninety", 4);
        for n in 0..25 {
            add(None, 3600, &format!("Tip {n}"), 5 + n);
        }
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let gone: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'interval_messages'", [], |r| r.get(0)).unwrap();
        assert_eq!(gone, 0);
        let mut statement = conn.prepare("SELECT id, name, every_server, trigger, conditions, coalesce(json_extract(steps, '$[0].texts'), ''), position FROM event_rules ORDER BY position").unwrap();
        type Folded = (i64, String, bool, String, String, String, i64);
        let rules: Vec<Folded> = statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let players = r#"[{"kind":"players","server":null,"at_least":1,"at_most":128}]"#;
        assert_eq!(rules.len(), 6);
        assert_eq!(rules[1], (8, "Interval messages, every 30 minutes".into(), true, r#"{"kind":"every","minutes":30}"#.into(), players.into(), r#"["Join our (discord)","Be nice"]"#.into(), 4));
        assert_eq!((rules[2].1.as_str(), rules[2].2, rules[2].5.as_str()), ("Interval messages, every 30 minutes, on Alpha", false, r#"["Alpha one"]"#));
        assert_eq!((rules[3].1.as_str(), rules[3].3.as_str()), ("Interval messages, every 2 minutes", r#"{"kind":"every","minutes":2}"#), "rounded up, and its own turn");
        assert_eq!((rules[4].1.as_str(), rules[4].5.matches("Tip").count()), ("Interval messages, every 60 minutes", 20));
        assert_eq!((rules[5].1.as_str(), rules[5].5.as_str()), ("Interval messages, every 60 minutes (2)", r#"["Tip 20","Tip 21","Tip 22","Tip 23","Tip 24"]"#));
        let scoped: (i64, i64) = conn.query_row("SELECT rule, server FROM event_rule_servers", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(scoped, (9, 1));
        let steps: String = conn.query_row("SELECT steps FROM event_rules WHERE id = 10", [], |r| r.get(0)).unwrap();
        assert_eq!(steps, r#"[{"kind":"say_in_turn","to":"here","texts":["Ninety"]}]"#);
    }

    #[test]
    fn version_12_keeps_every_process_row_and_gives_it_no_birth_so_it_is_picked_up_by_its_start_time_once() {
        // A row from schema 11 (or the Python exporter's) has the start on the wall clock alone
        let mut conn = at_version(11);
        conn.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0)", []).unwrap();
        conn.execute("INSERT INTO server_process (server, pid, create_time, started) VALUES (1, 4242, 1796362745.25, 1796362746)", []).unwrap();
        assert!(conn.execute("UPDATE server_process SET birth = 'windows:5'", []).is_err(), "11 has no birth");
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let kept: (i64, f64, i64, Option<String>) =
            conn.query_row("SELECT pid, create_time, started, birth FROM server_process WHERE server = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(kept, (4242, 1796362745.25, 1796362746, None));
        // Written in once it's picked up; still the server's
        conn.execute("UPDATE server_process SET birth = 'linux:3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71:4215377' WHERE server = 1", []).unwrap();
        assert!(conn.execute("UPDATE server_process SET birth = X'00' WHERE server = 1", []).is_err(), "a STRICT table: text");
        conn.execute("DELETE FROM servers WHERE id = 1", []).unwrap();
        let rows: i64 = conn.query_row("SELECT count(*) FROM server_process", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0, "goes with its server");
    }

    /// A database brought to `version` (the exporter's, or an older Rust's), for a later migration's test.
    fn at_version(version: u32) -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= version) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn
    }

    #[test]
    fn version_14_makes_the_rules_table_again_keeping_its_servers_and_turns_and_adds_marks_and_counters() {
        let mut conn = at_version(13);
        conn.execute_batch(
            "INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0), (2, 'bravo', 'B', 'Bravo', 0);
             INSERT INTO event_rules (id, name, enabled, every_server, trigger, steps, cooldown, per_hour, zone, position, made, made_by)
               VALUES (7, 'Tips', 0, 0, '{\"kind\":\"every\",\"minutes\":60}', '[]', 30, 120, 'UTC', 3, 5, 'Host');
             INSERT INTO event_rule_servers (rule, server) VALUES (7, 1), (7, 2);
             INSERT INTO event_rule_turns (rule, step, server, next) VALUES (7, 0, 2, 4);",
        )
        .unwrap();
        assert!(conn.execute("UPDATE event_rules SET per_hour = 0", []).is_err(), "13: 1 to 600");
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let row: (String, bool, bool, i64, i64, String, i64, String) = conn
            .query_row("SELECT name, enabled, every_server, cooldown, per_hour, zone, position, otherwise FROM event_rules WHERE id = 7", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
            })
            .unwrap();
        assert_eq!(row, ("Tips".into(), false, false, 30, 120, "UTC".into(), 3, "[]".into()));
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT count(*) FROM event_rule_servers WHERE rule = 7"), 2, "its servers kept");
        assert_eq!(count("SELECT next FROM event_rule_turns WHERE rule = 7 AND server = 2"), 4, "its turns kept");
        conn.execute("UPDATE event_rules SET per_hour = 0", []).unwrap();
        // Its children still go with it, and with their server
        conn.execute("DELETE FROM servers WHERE id = 2", []).unwrap();
        assert_eq!(count("SELECT count(*) FROM event_rule_turns"), 0);
        conn.execute("DELETE FROM event_rules WHERE id = 7", []).unwrap();
        assert_eq!(count("SELECT count(*) FROM event_rule_servers"), 0);
        // Marks and counters, one of each by name and whom
        conn.execute("INSERT INTO rule_marks (name, player, about, server, until, made, rule) VALUES ('kick_voted', 'a', 'b', 0, 100, 1, 7)", []).unwrap();
        assert!(conn.execute("INSERT INTO rule_marks (name, player, about, server, until, made) VALUES ('kick_voted', 'a', 'b', 0, NULL, 2)", []).is_err());
        conn.execute("INSERT INTO rule_counters (name, player, server, value, period, changed) VALUES ('kills', 'a', 0, 3, 'day:2026-12-29', 1)", []).unwrap();
        assert!(conn.execute("INSERT INTO rule_counters (name, player, server, value, changed) VALUES ('kills', 'a', 0, 4, 1)", []).is_err());
        assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    }

    #[test]
    fn version_13_keeps_each_say_in_turns_place_by_rule_step_and_server_and_they_go_with_their_rule_or_server() {
        let mut conn = at_version(12);
        conn.execute_batch(
            "INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0), (2, 'bravo', 'B', 'Bravo', 0);
             INSERT INTO event_rules (id, name, trigger, steps, cooldown, per_hour, position, made, made_by)
               VALUES (1, 'Tips', '{\"kind\":\"every\",\"minutes\":60}', '[]', 0, 120, 1, 0, 'Host');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        conn.execute_batch("INSERT INTO event_rule_turns (rule, step, server, next) VALUES (1, 0, 1, 3), (1, 0, 2, 1);").unwrap();
        assert!(conn.execute("INSERT INTO event_rule_turns (rule, step, server, next) VALUES (1, 0, 1, 4)", []).is_err(), "one place each");
        assert!(conn.execute("INSERT INTO event_rule_turns (rule, step, server, next) VALUES (9, 0, 1, 0)", []).is_err(), "a rule there is");
        conn.execute("DELETE FROM servers WHERE id = 2", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM event_rule_turns", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "a server's go with it");
        conn.execute("DELETE FROM event_rules WHERE id = 1", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM event_rule_turns", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "a rule's with it");
    }

    #[test]
    fn version_8_retires_the_bots_keyword_calls_and_notes_how_many_words_there_were() {
        let mut conn = at_version(7);
        let setting = |conn: &Connection, key: &str, value: &str| {
            conn.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0)", [key, value]).unwrap();
        };
        setting(&conn, "feed.calls.words", r#"["admin pls", "help", " "]"#);
        setting(&conn, "feed.calls", r#"{"cooldown_seconds": 60, "words": "mods"}"#);
        setting(&conn, "feed.calls.enabled", "true");
        migrate(&mut conn).unwrap();
        let note: String = conn.query_row("SELECT value FROM meta WHERE key = 'calls_words_retired'", [], |r| r.get(0)).unwrap();
        assert_eq!(note, "3", "two words in the key's row (a blank one isn't a word), one in the table's");
        let left: Vec<(String, String)> = conn
            .prepare("SELECT key, value FROM settings WHERE scope = 'discord' ORDER BY key")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(left, [("feed.calls".to_owned(), r#"{"cooldown_seconds":60}"#.to_owned()), ("feed.calls.enabled".to_owned(), "true".to_owned())], "the words go, the rest stays");
        // An install that never set any: nothing to say
        let mut conn = at_version(7);
        setting(&conn, "feed.calls.words", "[]");
        migrate(&mut conn).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM meta WHERE key = 'calls_words_retired'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(conn.query_row("SELECT count(*) FROM settings WHERE key = 'feed.calls.words'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn version_8_carries_the_two_rank_settings_into_the_commands_ranks_changing_nothing_for_anyone() {
        let mut conn = at_version(7);
        let setting = |conn: &Connection, key: &str, value: &str| {
            conn.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0)", [key, value]).unwrap();
        };
        setting(&conn, "commands.power_rank", r#""faculty""#);
        setting(&conn, "tickets.close_rank", r#""moderator""#);
        setting(&conn, "commands.enabled", "true");
        conn.execute("INSERT INTO command_ranks (command, rank) VALUES ('kick', 'admin')", []).unwrap();
        migrate(&mut conn).unwrap();
        let ranks: Vec<(String, String)> = conn
            .prepare("SELECT command, rank FROM command_ranks ORDER BY command")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let row = |c: &str, r: &str| (c.to_owned(), r.to_owned());
        assert_eq!(
            ranks,
            [row("/server-calloff", "faculty"), row("/server-restart", "faculty"), row("/server-start", "faculty"), row("/server-stop", "faculty"), row("kick", "admin")],
            "faculty's buttons stay faculty's; a close rank that was the default needs no row"
        );
        let left: Vec<String> = conn.prepare("SELECT key FROM settings WHERE scope = 'discord'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(left, ["commands.enabled"]);
        // A whole table's row, and a word the bot never took as a rank (read as the default, so no row)
        let mut conn = at_version(7);
        setting(&conn, "tickets", r#"{"close_rank": "admin", "when_closed": "stay"}"#);
        setting(&conn, "commands.power_rank", r#""Faculty""#);
        migrate(&mut conn).unwrap();
        let ranks: Vec<(String, String)> = conn.prepare("SELECT command, rank FROM command_ranks").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(ranks, [row("/ticket-close", "admin")]);
        let tickets: String = conn.query_row("SELECT value FROM settings WHERE key = 'tickets'", [], |r| r.get(0)).unwrap();
        assert_eq!(tickets, r#"{"when_closed":"stay"}"#);
    }

    #[test]
    fn version_8_lets_a_step_and_a_strike_shadow_mute_and_keeps_every_row_as_it_was() {
        let mut conn = at_version(7);
        conn.execute_batch(
            "INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'aa', 0, 0);
             INSERT INTO word_rules (id, name, words, position) VALUES (1, 'slurs', 'x', 0);
             INSERT INTO word_rule_steps VALUES (1, 1, 'mute', 86400, NULL), (1, 2, 'kick_then_mute', 600, 3600), (1, 3, 'ban', NULL, NULL);
             INSERT INTO strikes (id, time, player, rule, step, source, by_name, does, duration) VALUES (7, 5, 1, 1, 1, 'chat', 'Vergil', 'mute', 86400);",
        )
        .unwrap();
        assert!(conn.execute("INSERT INTO word_rule_steps VALUES (1, 4, 'shadow_mute', 60, NULL)", []).is_err(), "version 7 doesn't know it");
        migrate(&mut conn).unwrap();
        let steps: Vec<(i64, String, Option<i64>, Option<i64>)> = conn
            .prepare("SELECT step, does, duration, kick FROM word_rule_steps ORDER BY step")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(steps, [(1, "mute".into(), Some(86400), None), (2, "kick_then_mute".into(), Some(600), Some(3600)), (3, "ban".into(), None, None)]);
        let strike: (i64, String, Option<i64>) = conn.query_row("SELECT id, does, duration FROM strikes", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(strike, (7, "mute".into(), Some(86400)));
        conn.execute("INSERT INTO word_rule_steps VALUES (1, 4, 'shadow_mute', 60, NULL), (1, 5, 'shadow_mute_for_good', NULL, NULL)", []).unwrap();
        conn.execute("INSERT INTO strikes (time, player, rule, step, source, by_name, does, duration) VALUES (6, 1, 1, 4, 'chat', 'Vergil', 'shadow_mute', 60)", []).unwrap();
        assert!(conn.execute("INSERT INTO word_rule_steps VALUES (1, 6, 'shadow_mute', 60, 30)", []).is_err(), "only a kick_then_mute has a kick");
        let index: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = 'strikes_by_player'", [], |r| r.get(0)).unwrap();
        assert_eq!(index, 1);
        assert!(conn.execute("INSERT INTO strikes (time, player, rule, step, source, by_name) VALUES (6, 9, 1, 4, 'chat', 'Vergil')", []).is_err(), "its references still checked");
    }
}

#[cfg(test)]
mod version_10 {
    use super::*;

    #[test]
    fn an_event_rules_servers_go_with_it_and_with_the_server_and_its_runs_stay() {
        let db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'Alpha', 0), (2, 'b', 'B', 'Bravo', 0)", []).unwrap();
        let rule = "INSERT INTO event_rules (id, name, every_server, trigger, steps, cooldown, per_hour, position, made, made_by)
                    VALUES (?1, 'r', 0, '{\"kind\":\"join\"}', '[]', ?2, ?3, 0, 0, 'host')";
        c.execute(rule, params![1, 0, 120]).unwrap();
        assert!(c.execute(rule, params![2, 86_401, 120]).is_err(), "a cooldown of a day at most");
        assert!(c.execute(rule, params![3, 0, 601]).is_err(), "600 an hour at most (0: none, schema 14)");
        c.execute("INSERT INTO event_rule_servers (rule, server) VALUES (1, 1), (1, 2)", []).unwrap();
        c.execute("INSERT INTO event_rule_runs (time, rule, name, server, how, result) VALUES (5, 1, 'r', 1, 'ran', 'said')", []).unwrap();
        assert!(c.execute("INSERT INTO event_rule_runs (time, rule, name, how, result) VALUES (5, 1, 'r', 'maybe', '')", []).is_err());
        c.execute("DELETE FROM servers WHERE id = 2", []).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM event_rule_servers", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "gone with its server");
        c.execute("DELETE FROM servers WHERE id = 1", []).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM event_rule_servers", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(c.query_row("SELECT server IS NULL FROM event_rule_runs", [], |r| r.get::<_, bool>(0)).unwrap(), "a run stays, its server forgotten");
        c.execute("DELETE FROM event_rules WHERE id = 1", []).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM event_rule_runs", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "what a rule did stays after it");
    }
}

#[cfg(test)]
mod a_version_put_back_reads_its_database {
    //! 05 rule 9, Python's rule 5 (carry-over.md: data an older version can't read waits until the new one has proved
    //! itself): the copy kept before a migration, and the put-back that brings it back.
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("huragok-db-put-back-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The data folder's database at schema `version`, as an older Huragok left it: its last write (`meta.install_id`
    /// = `last`) in its write-ahead log alone, never folded into the file.
    fn left_at(path: &Path, version: u32, last: &str) {
        let conn = connect(path).unwrap();
        conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in MIGRATIONS.iter().filter(|(n, _)| *n <= version) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('install_id', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [last]).unwrap();
    }

    /// One `meta` value, read without changing the file.
    fn meta(path: &Path, key: &str) -> Option<String> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().unwrap()
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn before_a_migration_raises_it_the_data_folders_database_is_copied_once_with_what_its_log_held() {
        let dir = folder("once");
        let path = dir.join("huragok.db");
        left_at(&path, SCHEMA_VERSION - 1, "in the log");
        assert!(std::fs::metadata(beside(&path, "-wal")).unwrap().len() > 0, "the last write is the log's alone");
        let db = Db::open_unfolded(&path, "0.8.1").unwrap();
        assert_eq!(db.version().unwrap(), SCHEMA_VERSION);
        let copy = copy_before(&path, "0.8.1");
        assert_eq!(copy, dir.join("huragok.db.before-0.8.1"));
        assert_eq!(schema_of(&copy).unwrap(), SCHEMA_VERSION - 1, "as it was before the migration");
        assert_eq!(meta(&copy, "install_id").as_deref(), Some("in the log"), "what the log held is in it (never a copy of the file alone)");
        assert_eq!(files(&dir), ["huragok.db", "huragok.db-shm", "huragok.db-wal", "huragok.db.before-0.8.1"], "a file whole by itself; nothing left being made");
        db.conn().execute("UPDATE meta SET value = 'since' WHERE key = 'install_id'", []).unwrap();
        drop(db);
        // Once: opened again it's current, and the copy is as it was
        drop(Db::open_unfolded(&path, "0.8.1").unwrap());
        drop(Db::open_unfolded(&path, "0.8.2").unwrap());
        assert_eq!((schema_of(&copy).unwrap(), meta(&copy, "install_id")), (SCHEMA_VERSION - 1, Some("in the log".into())));
        assert!(!copy_before(&path, "0.8.2").exists(), "nothing to keep for a database already current");
        // A fresh database has nothing to keep
        let fresh = dir.join("fresh.db");
        drop(Db::open_unfolded(&fresh, "0.8.1").unwrap());
        assert!(!copy_before(&fresh, "0.8.1").exists());
        // Nor a file opened with Db::open: an export being made or migrated, a takeover's staged export
        let export = dir.join("export.db");
        left_at(&export, SCHEMA_VERSION - 1, "x");
        drop(Db::open(&export).unwrap());
        assert_eq!(schema_of(&export).unwrap(), SCHEMA_VERSION);
        assert!(!files(&dir).iter().any(|name| name.starts_with("export.db.before-") || name.ends_with(".making")), "{:?}", files(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_of_that_name_left_from_an_earlier_try_is_replaced_by_one_of_the_database_as_it_is_now() {
        // An earlier try of the same version made its copy, then didn't keep its migration (killed before its
        // commit): the database has had writes since, and the copy put back must hold them
        let dir = folder("again");
        let path = dir.join("huragok.db");
        left_at(&path, SCHEMA_VERSION - 1, "now");
        let copy = copy_before(&path, "0.8.1");
        std::fs::write(&copy, b"an earlier copy").unwrap();
        drop(Db::open_unfolded(&path, "0.8.1").unwrap());
        assert_eq!(meta(&copy, "install_id").as_deref(), Some("now"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_that_came_out_at_a_schema_another_program_raised_meanwhile_never_replaces_that_programs_copy() {
        // Two programs of the new version opening it at once (the service and a command): the second read the old
        // schema, then the first kept its copy and raised it, so the second's copy comes out at the new schema
        let dir = folder("meanwhile");
        let path = dir.join("huragok.db");
        left_at(&path, SCHEMA_VERSION - 1, "before");
        drop(Db::open_unfolded(&path, "0.8.1").unwrap());
        let copy = copy_before(&path, "0.8.1");
        let second = connect(&path).unwrap();
        keep_copy(&second, &copy, SCHEMA_VERSION - 1).unwrap();
        drop(second);
        assert_eq!((schema_of(&copy).unwrap(), meta(&copy, "install_id")), (SCHEMA_VERSION - 1, Some("before".into())), "the first's stands");
        assert!(!files(&dir).iter().any(|name| name.ends_with(".making")), "{:?}", files(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_programs_first_opening_an_older_database_at_once_migrate_it_once_and_both_open() {
        // Just after an update the new service and a command (or the window) open the database together. Both read the
        // old version; the second then ran the same migration and failed ("duplicate column"), refusing to open (the
        // audit of 4 December 2026). A third connection holds the write lock here until both have read it
        let dir = folder("race");
        let path = dir.join("huragok.db");
        left_at(&path, SCHEMA_VERSION - 1, "before");
        let holder = connect(&path).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        let opening: Vec<_> = (0..2)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || Db::open_unfolded(&path, "0.8.1").and_then(|db| db.version()).map_err(|error| error.to_string()))
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        holder.execute_batch("COMMIT").unwrap();
        for opened in opening {
            assert_eq!(opened.join().unwrap(), Ok(SCHEMA_VERSION), "each opens, the migration run once");
        }
        drop(holder);
        // The copy kept before it is the database as it was (the copy guard, whichever program made it)
        let copy = copy_before(&path, "0.8.1");
        assert_eq!((schema_of(&copy).unwrap(), meta(&copy, "install_id")), (SCHEMA_VERSION - 1, Some("before".into())));
        assert_eq!(meta(&path, "schema_version"), Some(SCHEMA_VERSION.to_string()));
        assert!(!files(&dir).iter().any(|name| name.ends_with(".making")), "{:?}", files(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_that_cant_be_made_leaves_the_schema_as_it_was() {
        // Its place taken by a folder: SQLite can't write it, so the version that would raise the schema doesn't
        // start, and the one before it still reads the database
        let dir = folder("cant");
        let path = dir.join("huragok.db");
        left_at(&path, SCHEMA_VERSION - 1, "kept");
        std::fs::create_dir_all(copy_before(&path, "0.8.1").join("in the way")).unwrap();
        let error = Db::open_unfolded(&path, "0.8.1").err().expect("refused");
        assert!(matches!(&error, Error::CopyFailed { copy, .. } if *copy == copy_before(&path, "0.8.1")), "{error}");
        assert!(error.to_string().starts_with("couldn't keep a copy of the database as ") && error.to_string().ends_with("nothing was changed"), "{error}");
        assert_eq!(schema_of(&path).unwrap(), SCHEMA_VERSION - 1);
        assert_eq!(meta(&path, "install_id").as_deref(), Some("kept"));
        assert!(!files(&dir).iter().any(|name| name.ends_with(".making")), "{:?}", files(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_put_back_finds_the_schema_raised_sets_that_database_aside_and_puts_the_copy_back() {
        // The whole of it, with this build standing in for both: "A" knows schemas up to SCHEMA_VERSION - 1, "0.8.1"
        // raises it to SCHEMA_VERSION as it opens, writes, then is put back
        let dir = folder("restored");
        let path = dir.join("huragok.db");
        let older = SCHEMA_VERSION - 1;
        left_at(&path, older, "A's last");
        let db = Db::open_unfolded(&path, "0.8.1").unwrap();
        db.conn().execute("INSERT INTO meta (key, value) VALUES ('tried', 'written by 0.8.1 while it was tried')", []).unwrap();
        drop(db);
        assert!(beside(&path, "-wal").exists(), "0.8.1's writes in its log, as it left them");
        let done = put_back_knowing(&path, "0.8.1", older).unwrap();
        let aside = dir.join("huragok.db.after-0.8.1");
        assert_eq!(done, PutBack::Restored { found: SCHEMA_VERSION, copy: copy_before(&path, "0.8.1"), aside: aside.clone() });
        // The copy is the database again: A reads it as it left it
        assert_eq!(schema_of(&path).unwrap(), older);
        assert_eq!(meta(&path, "install_id").as_deref(), Some("A's last"));
        assert_eq!(meta(&path, "tried"), None);
        // What 0.8.1 wrote is in the one set aside, its log moved with it, never deleted
        assert_eq!(files(&dir), ["huragok.db", "huragok.db.after-0.8.1", "huragok.db.after-0.8.1-shm", "huragok.db.after-0.8.1-wal"]);
        assert_eq!((schema_of(&aside).unwrap(), meta(&aside, "tried")), (SCHEMA_VERSION, Some("written by 0.8.1 while it was tried".into())));
        // Put back again later (0.8.1 tried once more): a name of its own, never over the first
        let db = Db::open_unfolded(&path, "0.8.1").unwrap();
        drop(db);
        match put_back_knowing(&path, "0.8.1", older).unwrap() {
            PutBack::Restored { aside, .. } => assert_eq!(aside, dir.join("huragok.db.after-0.8.1-2")),
            other => panic!("{other:?}"),
        }
        assert_eq!(meta(&dir.join("huragok.db.after-0.8.1"), "tried").as_deref(), Some("written by 0.8.1 while it was tried"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_put_back_that_finds_a_schema_it_reads_touches_nothing() {
        // The new version died before its migration was kept (or had none to make): its copy, if it made one, stays
        // for Clean up, and the database is left as it is
        let dir = folder("readable");
        let path = dir.join("huragok.db");
        drop(Db::open_unfolded(&path, "0.8.0").unwrap());
        std::fs::write(copy_before(&path, "0.8.1"), b"made, then its migration never came").unwrap();
        let before = (files(&dir), std::fs::read(&path).unwrap(), std::fs::read(beside(&path, "-wal")).unwrap());
        assert_eq!(put_back(&path, "0.8.1").unwrap(), PutBack::Readable);
        assert_eq!((files(&dir), std::fs::read(&path).unwrap(), std::fs::read(beside(&path, "-wal")).unwrap()), before);
        assert_eq!(put_back(&dir.join("none.db"), "0.8.1").unwrap(), PutBack::Readable, "no database: nothing to do");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_newer_database_with_no_copy_this_version_reads_is_left_as_it_is_and_the_refusal_names_one_that_is() {
        let dir = folder("left");
        let path = dir.join("huragok.db");
        drop(Db::open_unfolded(&path, "0.8.0").unwrap());
        // A schema from the future, left in the log as a newer Huragok leaves it
        let future = SCHEMA_VERSION + 1;
        let newer = Connection::open(&path).unwrap();
        newer.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
        newer.execute("UPDATE meta SET value = ?1 WHERE key = 'schema_version'", [future.to_string()]).unwrap();
        let copy = copy_before(&path, "0.9.0");
        let at_the_future = dir.join("future.db");
        newer.execute("VACUUM INTO ?1", [at_the_future.to_string_lossy()]).unwrap();
        drop(newer);
        let before = files(&dir);
        match put_back(&path, "0.9.0").unwrap() {
            PutBack::Left { found, why } => assert!(found == future && why.starts_with("there's no copy made before 0.9.0"), "{why}"),
            other => panic!("{other:?}"),
        }
        // One there that's no better (a newer schema still) isn't put back either
        std::fs::rename(&at_the_future, &copy).unwrap();
        match put_back(&path, "0.9.0").unwrap() {
            PutBack::Left { why, .. } => assert!(why.contains(&format!("is at schema {future}, which isn't one this version reads")), "{why}"),
            other => panic!("{other:?}"),
        }
        std::fs::rename(&copy, &at_the_future).unwrap();
        assert_eq!(files(&dir), before, "nothing touched");
        // The refusal says there's none to put back, then names the newest this build reads (never a takeover's)
        let refused = Db::open_unfolded(&path, "0.8.0").err().unwrap();
        assert!(matches!(refused, Error::Newer { copy: None, .. }), "{refused:?}");
        assert!(refused.to_string().ends_with("there's no copy made before it beside the database to put back"), "{refused}");
        let readable = |name: &str| {
            let at = dir.join(name);
            drop(Db::open(&at).unwrap());
            Connection::open(&at).unwrap().execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE").unwrap();
            at
        };
        let older = readable("huragok.db.before-0.8.5");
        std::thread::sleep(std::time::Duration::from_millis(50));
        let newest = readable("huragok.db.before-0.9.0");
        std::thread::sleep(std::time::Duration::from_millis(50));
        readable("huragok.db.before-takeover-2026-12-04-120000");
        let refused = Db::open(&path).err().unwrap();
        assert!(matches!(&refused, Error::Newer { copy: Some(copy), .. } if *copy == newest), "{refused:?}");
        assert!(refused.to_string().contains(&format!("or put back the copy made before it, {}:", newest.display())), "{refused}");
        assert!(older.exists());
        // Asked whether it's readable (an install, before it changes anything): the same refusal, the file untouched
        let schema = schema_of(&path).unwrap(); // a reader leaves SQLite's -wal and -shm beside a WAL database, as any does
        let before = (files(&dir), schema);
        assert!(matches!(crate::readable(&path), Err(Error::Newer { copy: Some(copy), .. }) if copy == newest));
        assert_eq!((files(&dir), schema_of(&path).unwrap()), before, "nothing touched");
        assert!(crate::readable(&newest).is_ok() && crate::readable(&dir.join("not there.db")).is_ok(), "one it reads, and none at all, are fine");
        std::fs::remove_dir_all(&dir).ok();
    }
}
