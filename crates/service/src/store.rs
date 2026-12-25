//! The database, as the service uses it (05): one thread owns the connection (the fleet's), and every write is a
//! row whole, so a write that failed is made good by the next. A failed write is said once for each kind of write,
//! on the terminal and in the startup log (the database being the thing that failed), never once a second.

use std::collections::HashSet;
use std::path::Path;

use db::Db;
use db::rusqlite::{self, OptionalExtension, params};
use superintendent::jiff::Timestamp;
use superintendent::jiff::civil::Date;
use superintendent::{Birth, Process, Record};

use crate::places::DataFolder;

/// One line of the events table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRow {
    /// When, seconds since 1970.
    pub time: i64,
    /// The part's tag: `HRGK`, `SUPT`, `VRGL`.
    pub part: &'static str,
    /// `debug`, `info`, `warning`, `error`.
    pub level: &'static str,
    /// The server's id, if it's about one.
    pub server: Option<i64>,
    /// What kind of line (`log`, `start`, `crash`, `faulted`, `service.start`…).
    pub kind: String,
    /// The line.
    pub text: String,
    /// More, as JSON.
    pub data: Option<String>,
}

/// The database, for the service.
pub struct Store {
    db: Db,
    data: DataFolder,
    said: HashSet<&'static str>,
    echo: bool,
    /// Events written since the feed last took them (`debug` ones left out), at most `feed::FRESH_EVENTS_MOST`.
    fresh: Vec<crate::feed::EventLine>,
}

fn seconds(at: Timestamp) -> i64 {
    at.as_second()
}

fn timestamp(seconds: i64) -> Option<Timestamp> {
    Timestamp::from_second(seconds).ok()
}

impl Store {
    /// Opens the data folder's database (made if it isn't there, its schema brought up to date). Its close never folds
    /// the write-ahead log in, so it waits on no sync of the disk ([`Db::open_unfolded`]). A migration that raises its
    /// schema keeps a copy of it first, named for this version (`huragok.db.before-<version>`), for a put-back of this
    /// version to bring back (05 rule 9, `updates::hand_over`). The data folder is made only its owner's first
    /// ([`DataFolder::make_private`]: on Linux and macOS 0700 and the database and its log 0600; on Windows an access
    /// list of this user's and SYSTEM's alone, inherited by everything in it); a folder that can't be (another user's)
    /// is said in the startup log, and opened all the same.
    pub fn open(data: &DataFolder, echo: bool) -> Result<Store, db::Error> {
        if let Err(error) = data.make_private() {
            data.note_startup(&format!("HRGK couldn't make the data folder {} only this user's to read ({error})", data.root().display()));
        }
        let db = Db::open_unfolded(&data.database(), crate::fleet::VERSION)?;
        Ok(Store { db, data: data.clone(), said: HashSet::new(), echo, fresh: Vec::new() })
    }

    /// A store on a database already open (for tests).
    pub fn with(db: Db, data: &DataFolder) -> Store {
        Store { db, data: data.clone(), said: HashSet::new(), echo: false, fresh: Vec::new() }
    }

    /// The connection, for identity's reads and writes.
    pub fn conn(&self) -> &rusqlite::Connection {
        self.db.conn()
    }

    /// A write's outcome: a failure is said once for each kind of write.
    fn wrote<T>(&mut self, what: &'static str, result: rusqlite::Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                self.said.remove(what);
                Some(value)
            }
            Err(error) => {
                if self.said.insert(what) {
                    let line = crate::scrub::kept(&format!("HRGK couldn't write {what} to the database ({error}); carrying on"), &[]);
                    if self.echo {
                        eprintln!("{line}");
                    }
                    self.data.note_startup(&line);
                }
                None
            }
        }
    }

    /// A scope's settings rows (`key`, JSON `value`).
    pub fn settings(&self, scope: &str) -> Vec<(String, String)> {
        let read = || -> rusqlite::Result<Vec<(String, String)>> {
            let mut statement = self.conn().prepare("SELECT key, value FROM settings WHERE scope = ?1 ORDER BY key")?;
            let rows = statement.query_map(params![scope], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        };
        read().unwrap_or_default()
    }

    /// Sets one setting (for tests and the commands to come).
    pub fn set_setting(&mut self, scope: &str, key: &str, value: &str, now: i64) {
        let result = self.conn().execute(
            "INSERT INTO settings (scope, key, value, changed) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value, changed = excluded.changed",
            params![scope, key, value, now],
        );
        self.wrote("a setting", result);
    }

    /// A server's `server_state` row, if it has one.
    pub fn state(&self, server: i64) -> Option<Record> {
        self.conn()
            .query_row(
                "SELECT wanted, faulted, fault_reason, retry_at, retries, fail_count, daily_fired, last_start
                 FROM server_state WHERE server = ?1",
                params![server],
                |row| {
                    let daily: Option<String> = row.get(6)?;
                    Ok(Record {
                        wanted: row.get::<_, i64>(0)? != 0,
                        faulted: row.get::<_, i64>(1)? != 0,
                        fault_reason: row.get(2)?,
                        retry_at: row.get::<_, Option<i64>>(3)?.and_then(timestamp),
                        retries: u32::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
                        fail_count: u32::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
                        daily_fired: daily.and_then(|text| text.parse::<Date>().ok()),
                        last_start: row.get::<_, Option<i64>>(7)?.and_then(timestamp),
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The `secrets`' values, to take out of what's written ([`crate::scrub::kept`]).
    fn secrets(&self) -> Vec<String> {
        crate::scrub::secrets(self.conn())
    }

    /// Writes a server's `server_state` row, whole (`Effect::Save`): its fault's reason as it may be kept.
    pub fn save_state(&mut self, server: i64, record: &Record) {
        let reason = record.fault_reason.as_deref().map(|reason| crate::scrub::kept(reason, &self.secrets()));
        let result = self.conn().execute(
            "INSERT INTO server_state (server, wanted, faulted, fault_reason, retry_at, retries, fail_count, daily_fired,
                                       last_start)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (server) DO UPDATE SET wanted = excluded.wanted, faulted = excluded.faulted,
                 fault_reason = excluded.fault_reason, retry_at = excluded.retry_at, retries = excluded.retries,
                 fail_count = excluded.fail_count, daily_fired = excluded.daily_fired, last_start = excluded.last_start",
            params![
                server,
                i64::from(record.wanted),
                i64::from(record.faulted),
                reason,
                record.retry_at.map(seconds),
                i64::from(record.retries),
                i64::from(record.fail_count),
                record.daily_fired.map(|date| date.to_string()),
                record.last_start.map(seconds),
            ],
        );
        self.wrote("a server's state", result);
    }

    /// A server's `server_process` row: the process Huragok started for it, to pick back up. Its birth is `None` for
    /// a row from before schema 12 or the Python version's (and for one whose text this build doesn't read).
    pub fn process(&self, server: i64) -> Option<Process> {
        self.conn()
            .query_row("SELECT pid, create_time, birth FROM server_process WHERE server = ?1", params![server], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?, row.get::<_, Option<String>>(2)?))
            })
            .optional()
            .ok()
            .flatten()
            .and_then(|(pid, created, birth)| {
                let started = Timestamp::from_millisecond((created * 1000.0).round() as i64).ok()?;
                Some(Process { pid: u32::try_from(pid).ok()?, started, birth: birth.as_deref().and_then(Birth::parse) })
            })
    }

    /// Writes (a launch) or removes (an exit, or a process gone) a server's `server_process` row.
    pub fn set_process(&mut self, server: i64, process: Option<Process>, now: i64) {
        let result = match process {
            Some(process) => self.conn().execute(
                "INSERT INTO server_process (server, pid, create_time, started, birth) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (server) DO UPDATE SET pid = excluded.pid, create_time = excluded.create_time,
                     started = excluded.started, birth = excluded.birth",
                params![
                    server,
                    i64::from(process.pid),
                    process.started.as_millisecond() as f64 / 1000.0,
                    now,
                    process.birth.map(|birth| birth.to_string())
                ],
            ),
            None => self.conn().execute("DELETE FROM server_process WHERE server = ?1", params![server]),
        };
        self.wrote("a server's process", result);
    }

    /// Writes a server's process's birth into its row, which had none (a row from before schema 12, or the Python
    /// version's, picked up by its start time this once): the rest of the row as it was.
    pub fn set_birth(&mut self, server: i64, birth: Birth) {
        let result = self
            .conn()
            .execute("UPDATE server_process SET birth = ?2 WHERE server = ?1", params![server, birth.to_string()]);
        self.wrote("a server's process", result);
    }

    /// A server's automatic restarts since `since` (the `restarts` table).
    pub fn restarts(&self, server: i64, since: i64) -> Vec<Timestamp> {
        let read = || -> rusqlite::Result<Vec<i64>> {
            let mut statement =
                self.conn().prepare("SELECT time FROM restarts WHERE server = ?1 AND time >= ?2 ORDER BY time")?;
            let rows = statement.query_map(params![server, since], |row| row.get(0))?;
            rows.collect()
        };
        read().unwrap_or_default().into_iter().filter_map(timestamp).collect()
    }

    /// One automatic restart (`Effect::CountRestart`), its why as it may be kept.
    pub fn count_restart(&mut self, server: i64, at: Timestamp, why: &str) {
        let why = crate::scrub::kept(why, &self.secrets());
        let result = self.conn().execute(
            "INSERT INTO restarts (server, time, why) VALUES (?1, ?2, ?3)",
            params![server, seconds(at), why],
        );
        self.wrote("a restart", result);
    }

    /// An automatic restart that didn't happen after all (`Effect::UncountRestart`): one row.
    pub fn uncount_restart(&mut self, server: i64, at: Timestamp) {
        let result = self.conn().execute(
            "DELETE FROM restarts WHERE rowid = (SELECT rowid FROM restarts WHERE server = ?1 AND time = ?2 LIMIT 1)",
            params![server, seconds(at)],
        );
        self.wrote("a restart", result);
    }

    /// One line of the events table, about the server called `server_name` (if any); kept for the feed too. Its text
    /// and data as they may be kept (decided 24 December 2026, [`crate::scrub::kept`]: the secrets and what names
    /// this computer taken out), which is what's returned, for the terminal.
    pub fn event(&mut self, event: &EventRow, server_name: &str) -> String {
        let secrets = self.secrets();
        let text = crate::scrub::kept(&event.text, &secrets);
        let data = event.data.as_deref().map(|data| crate::scrub::kept(data, &secrets));
        let result = self.conn().execute(
            "INSERT INTO events (time, part, level, server, kind, text, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![event.time, event.part, event.level, event.server, event.kind, text, data],
        );
        let id = self.conn().last_insert_rowid();
        if self.wrote("an event", result).is_some()
            && event.level != "debug"
            && self.fresh.len() < crate::feed::FRESH_EVENTS_MOST
        {
            self.fresh.push(crate::feed::EventLine {
                id,
                time: event.time,
                part: event.part.to_string(),
                level: event.level.to_string(),
                server: event.server,
                server_name: server_name.to_string(),
                kind: event.kind.clone(),
                text: text.clone(),
            });
        }
        text
    }

    /// The events written since the feed last took them.
    pub fn take_fresh_events(&mut self) -> Vec<crate::feed::EventLine> {
        std::mem::take(&mut self.fresh)
    }

    /// One chunk of a server's console output (`output`).
    pub fn console_chunk(&mut self, server: i64, chunk: &crate::output::Chunk) {
        let result = self.conn().execute(
            "INSERT INTO console (server, from_time, to_time, bytes) VALUES (?1, ?2, ?3, ?4)",
            params![server, chunk.from, chunk.to, chunk.bytes],
        );
        self.wrote("a server's console output", result);
    }

    /// A cooldown's end, if it has one.
    pub fn cooldown(&self, key: &str) -> Option<i64> {
        self.conn().query_row("SELECT until FROM cooldowns WHERE key = ?1", params![key], |row| row.get(0)).optional().ok().flatten()
    }

    /// Sets (or, with `None`, removes) a cooldown.
    pub fn set_cooldown(&mut self, key: &str, until: Option<i64>) {
        let result = match until {
            Some(until) => self.conn().execute(
                "INSERT INTO cooldowns (key, until) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET until = excluded.until",
                params![key, until],
            ),
            None => self.conn().execute("DELETE FROM cooldowns WHERE key = ?1", params![key]),
        };
        self.wrote("a cooldown", result);
    }

    /// Where reading a server's spool stands: the start line of the run in it, and how many of that run's lines (the
    /// start line among them) are stored (`meta.console_run:<id>`, written with each chunk). Kept apart from the
    /// chunks, which go after 7 days, taking a long run's start line with them (audit 2026-12-07, B3).
    pub fn console_run(&self, server: i64) -> Option<(String, usize)> {
        let value = self
            .conn()
            .query_row("SELECT value FROM meta WHERE key = ?1", params![format!("console_run:{server}")], |row| row.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()?;
        let (count, start) = value.split_once('\t')?;
        Some((start.to_string(), count.parse().ok()?))
    }

    /// Notes where reading a server's spool stands ([`Store::console_run`]).
    pub fn set_console_run(&mut self, server: i64, start: &str, count: usize) {
        let result = self.conn().execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![format!("console_run:{server}"), format!("{count}\t{start}")],
        );
        self.wrote("where a server's console is read to", result);
    }

    /// When the host last stopped Huragok (`meta.stopped_by_host`), if a start since hasn't cleared it.
    pub fn stopped_by_host(&self) -> Option<i64> {
        self.conn()
            .query_row("SELECT value FROM meta WHERE key = 'stopped_by_host'", [], |row| row.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok())
    }

    /// The start of the computer the host stopped Huragok in (`meta.stopped_by_host_boot`: its start time and how long
    /// it had been up, as read at the stop), if it was noted (audit 2026-12-07, B10).
    pub fn stopped_by_host_boot(&self) -> Option<crate::run::Boot> {
        let value: String = self
            .conn()
            .query_row("SELECT value FROM meta WHERE key = 'stopped_by_host_boot'", [], |row| row.get(0))
            .optional()
            .ok()
            .flatten()?;
        let (at, up) = value.split_once(' ')?;
        Some(crate::run::Boot { at: at.parse().ok()?, up: up.parse().ok()? })
    }

    /// Notes that the host stopped Huragok now (`Some`), with the start of the computer it's in, or clears both (`None`).
    pub fn set_stopped_by_host(&mut self, at: Option<i64>) {
        let result = match at {
            Some(at) => {
                let boot = crate::run::this_boot().map(|boot| format!("{} {}", boot.at, boot.up));
                self.conn()
                    .execute(
                        "INSERT INTO meta (key, value) VALUES ('stopped_by_host', ?1)
                         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                        params![at.to_string()],
                    )
                    .and_then(|_| match boot {
                        Some(boot) => self.conn().execute(
                            "INSERT INTO meta (key, value) VALUES ('stopped_by_host_boot', ?1)
                             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                            params![boot],
                        ),
                        None => self.conn().execute("DELETE FROM meta WHERE key = 'stopped_by_host_boot'", []),
                    })
            }
            None => self.conn().execute("DELETE FROM meta WHERE key IN ('stopped_by_host', 'stopped_by_host_boot')", []),
        };
        self.wrote("the host's stop", result);
    }

    /// This version has started (A3: it's unproven until it has run 150 s).
    pub fn started_version(&mut self, version: &str, now: i64) {
        let result = self.conn().execute(
            "INSERT INTO installs (version, installed) VALUES (?1, ?2) ON CONFLICT (version) DO NOTHING",
            params![version, now],
        );
        self.wrote("this version's install", result);
        // This Huragok's own id, which an export says it came from (E8: one export's stats taken in once)
        let result = crate::transfer::install_id(self.conn());
        self.wrote("this Huragok's id", result);
    }

    /// This version has proved itself (A3).
    pub fn proven(&mut self, version: &str, now: i64) {
        let result = self.conn().execute(
            "UPDATE installs SET proven = ?2 WHERE version = ?1 AND proven IS NULL",
            params![version, now],
        );
        self.wrote("this version's install", result);
    }

    /// A version installed again by an update hasn't proven itself yet, whatever an install of it before did: its proof
    /// is taken back, so the version that installs it watches it come up afresh (audit 2026-12-07, F12).
    pub fn unproven(&mut self, version: &str) {
        let result = self.conn().execute("UPDATE installs SET proven = NULL WHERE version = ?1", params![version]);
        self.wrote("this version's install", result);
    }

    /// Whether this version has proven itself (`installs.proven`): until then the previous one is kept (D25).
    pub fn is_proven(&self, version: &str) -> bool {
        self.conn()
            .query_row("SELECT proven IS NOT NULL FROM installs WHERE version = ?1", [version], |row| row.get::<_, bool>(0))
            .unwrap_or(false)
    }

    /// Applies every table's retention (05).
    pub fn clean_up(&mut self, now: i64) {
        let result = self.db.clean_up(now).map_err(|error| match error {
            db::Error::Sqlite(error) => error,
            other => rusqlite::Error::InvalidParameterName(other.to_string()),
        });
        self.wrote("the clean-up", result);
    }

    /// The database's file.
    pub fn path(&self) -> &Path {
        self.db.conn().path().map(Path::new).unwrap_or(Path::new(""))
    }
}

/// The servers' `server_process` rows in the data folder's database, read without changing anything in it (no
/// migration, nothing made, for a command run with Huragok stopped): each server's id, name and the process Huragok
/// started for it. Nothing when there's no database yet. A row from before schema 12 has no birth.
pub fn recorded_processes(data: &DataFolder) -> rusqlite::Result<Vec<(i64, String, Process)>> {
    if !data.database().is_file() {
        return Ok(Vec::new());
    }
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = rusqlite::Connection::open_with_flags(data.database(), flags)?;
    let has = |column: &str| conn.prepare(&format!("SELECT {column} FROM server_process LIMIT 0")).is_ok();
    if !has("pid") {
        return Ok(Vec::new()); // a database with no schema yet
    }
    let birth = if has("birth") { "p.birth" } else { "NULL" };
    let mut statement = conn.prepare(&format!(
        "SELECT p.server, s.name, p.pid, p.create_time, {birth} FROM server_process p JOIN servers s ON s.id = p.server ORDER BY s.name"
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, f64>(3)?, row.get::<_, Option<String>>(4)?))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (server, name, pid, created, birth) = row?;
        let (Ok(pid), Ok(started)) = (u32::try_from(pid), Timestamp::from_millisecond((created * 1000.0).round() as i64)) else { continue };
        found.push((server, name, Process { pid, started, birth: birth.as_deref().and_then(Birth::parse) }));
    }
    Ok(found)
}
