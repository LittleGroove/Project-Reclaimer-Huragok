//! The takeover's steps against a world of their own: a Python Huragok (its folder as 0.7 has it, its lock, its
//! exporter writing the Python exporter's own fixture), this Huragok's service (refusing to start as the real one does,
//! through `service::handover::may_run`), its start by itself, and the system's tools (every command seen, none run).
//! Every step, every kill between two, each finished by a second run and each undone; going back, killed in turn; the
//! refusals that change nothing; and after every case: no server restarted or lost, the Python folder as it was apart
//! from its marker, no secret in anything said, Python's activity log in the history once.
//!
//! The same cases against real Python Huragok processes and real servers are `crates/huragok/tests/from_python.rs`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use db::rusqlite::{Connection, OpenFlags, params};
use install::autostart::{Call, Ran, Runner};
use install::entry::System;
use service::DataFolder;
use service::handover;
use takeover::item::Places;
use takeover::python::{Lock, Python};
use takeover::{Choice, Record, Stopped, World};

const SERVER_PID: u32 = 4242;
const SERVER_STARTED: f64 = 1_799_999_499.75;
const TOKEN: &str = "FAKE-TOKEN-takeover-machine-0123456789";
const PASSWORD: &str = "takeover-rcon-secret-4711";
const NOW: i64 = 1_800_000_000;
/// The lines of the Python Huragok's activity log the history keeps (`python_log`): one more is older than it keeps.
const PYTHON_LINES: i64 = 6;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("db").join("tests").join("fixtures").join("python-export.db")
}

#[derive(Default)]
struct Calls {
    seen: Vec<String>,
}

impl Runner for Calls {
    fn run(&mut self, call: &Call) -> std::io::Result<Ran> {
        self.seen.push(call.line());
        Ok(Ran { ok: true, said: String::new() })
    }
}

/// A world of its own.
struct Fake {
    now: i64,
    said: Vec<String>,
    python: Option<u32>,
    next_pid: u32,
    rust: bool,
    alive: HashSet<u32>,
    autostart: String,
    calls: Calls,
    places: Places,
    die_at: Option<String>,
    exports: usize,
    closes: usize,
    python_starts: usize,
    rust_starts: usize,
    rust_stops: usize,
    /// Each server's process as the service would pick it up (killed or not).
    picked: Vec<(i64, Option<u32>)>,
    export_fails: bool,
    export_sha: Option<String>,
    close_fails: bool,
    rust_fails: bool,
    servers_folder: Option<PathBuf>,
}

impl Fake {
    fn new(root: &Path) -> Fake {
        let env_root = root.to_path_buf();
        let env = move |name: &str| -> Option<String> {
            match name {
                "APPDATA" => Some(env_root.join("roaming").display().to_string()),
                "HOME" => Some(env_root.join("home").display().to_string()),
                _ => None,
            }
        };
        Fake {
            now: NOW,
            said: Vec::new(),
            python: Some(7001),
            next_pid: 7100,
            rust: false,
            alive: [SERVER_PID].into_iter().collect(),
            autostart: "off".into(),
            calls: Calls::default(),
            places: Places::of(System::this(), &env, Some(501)),
            die_at: None,
            exports: 0,
            closes: 0,
            python_starts: 0,
            rust_starts: 0,
            rust_stops: 0,
            picked: Vec::new(),
            export_fails: false,
            export_sha: None,
            close_fails: false,
            rust_fails: false,
            servers_folder: None,
        }
    }
}

impl World for Fake {
    fn now(&self) -> i64 {
        self.now
    }

    fn say(&mut self, line: &str) {
        self.said.push(line.to_string());
    }

    fn export(&mut self, python: &Python, to: &Path) -> Result<(), String> {
        self.exports += 1;
        if self.export_fails {
            return Err("its `export --for-rust` failed (exit code 1): FAILED: a test's exporter bug".into());
        }
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(fixture(), to).unwrap();
        let conn = Connection::open(to).unwrap();
        let sha = self.export_sha.clone().unwrap_or_else(takeover::python::rust_schema_sha256);
        let set = |key: &str, value: &str| {
            conn.execute("UPDATE meta SET value = ?2 WHERE key = ?1", params![key, value]).unwrap();
        };
        set("made", &self.now.to_string());
        set("exported_from", &python.home.display().to_string());
        set("schema_sha256", &sha);
        let servers = self.servers_folder.clone().unwrap_or_else(|| python.servers_folder().unwrap());
        conn.execute("UPDATE settings SET value = ?1 WHERE scope = '' AND key = 'servers_folder'", [serde_json::json!(servers.display().to_string()).to_string()]).unwrap();
        conn.execute("UPDATE server_process SET pid = ?1, create_time = ?2", params![SERVER_PID, SERVER_STARTED]).unwrap();
        // The Python bot's token, as its discord.toml has it (D15: the export carries it)
        conn.execute("UPDATE secrets SET value = ?1 WHERE name = 'discord_token'", [TOKEN.as_bytes()]).unwrap();
        Ok(())
    }

    fn close(&mut self, _python: &Python) -> Result<(), String> {
        self.closes += 1;
        if self.close_fails {
            return Err("its `close` failed (exit code 1): Still running after 30 s.".into());
        }
        self.python = None;
        Ok(())
    }

    fn start_python(&mut self, python: &Python, _items: &[takeover::item::Item]) -> Result<(), String> {
        self.python_starts += 1;
        // The real one: its start loop ends at once while the marker is there (exit 6)
        if handover::marker(&python.home).exists() {
            return Ok(());
        }
        self.next_pid += 1;
        self.python = Some(self.next_pid);
        Ok(())
    }

    fn python_lock(&mut self, _python: &Python) -> Lock {
        match self.python {
            Some(pid) => Lock::Running { pid, version: "0.7.1".into() },
            None => Lock::Free,
        }
    }

    fn alive(&mut self, process: process::Process) -> bool {
        self.alive.contains(&process.pid)
    }

    fn rust_running(&mut self, _data: &DataFolder) -> bool {
        self.rust
    }

    fn start_rust(&mut self, data: &DataFolder) -> Result<(), String> {
        self.rust_starts += 1;
        if self.rust_fails {
            return Err("Huragok couldn't start (exit code: 1)".into());
        }
        // As the real service: its guard first
        let db = db::Db::open(&data.database()).map_err(|error| error.to_string())?;
        handover::may_run(data, db.conn(), "0.8.0-test", self.now)?;
        let rows: Vec<(i64, u32, f64)> = db
            .conn()
            .prepare("SELECT server, pid, create_time FROM server_process")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as u32, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        self.picked = rows.iter().map(|(server, pid, _)| (*server, self.alive.contains(pid).then_some(*pid))).collect();
        self.rust = true;
        Ok(())
    }

    fn stop_rust(&mut self, _data: &DataFolder) -> Result<(), String> {
        self.rust_stops += 1;
        self.rust = false;
        Ok(())
    }

    fn rust_processes(&mut self, _data: &DataFolder) -> Result<Vec<(i64, Option<u32>)>, String> {
        Ok(self.picked.clone())
    }

    fn rust_autostart(&mut self, _data: &DataFolder, set: Option<&str>) -> Result<String, String> {
        if let Some(set) = set {
            self.autostart = set.to_string();
        }
        Ok(self.autostart.clone())
    }

    fn runner(&mut self) -> &mut dyn Runner {
        &mut self.calls
    }

    fn places(&self) -> Places {
        self.places.clone()
    }

    fn point(&mut self, name: &str) -> Result<(), String> {
        if self.die_at.as_deref() == Some(name) {
            self.die_at = None;
            return Err(name.to_string());
        }
        Ok(())
    }

    fn pause(&mut self, _how_long: std::time::Duration) {
        self.now += 1;
    }

    fn zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

/// A time as the Python version's log writes it (this world's zone is UTC).
fn logged(at: i64) -> String {
    jiff::Timestamp::from_second(at).unwrap().strftime("%Y-%m-%d %H:%M:%S,250").to_string()
}

/// The Python Huragok's activity log, as `logsetup.py` writes it and rotates it at 5 MB (CRLF on Windows): one line
/// older than the history keeps, a warning just as old that it keeps, a traceback, the bot's token, a player's address
/// and an RCON password.
fn python_log(python: &Path) {
    let day = 86_400;
    let older = [
        format!("{} INFO    servers.fleet: [Alpha] started (process 4100)", logged(NOW - 40 * day)),
        format!("{} WARNING servers.watchdog: [Alpha] hung for 180 s: restarting it", logged(NOW - 40 * day + 5)),
        format!("{} INFO    players.automod.automod: Bravo struck for slurs", logged(NOW - 2 * day)),
    ];
    let newer = [
        format!("{} INFO    discordbot.bot: signed in with {TOKEN}", logged(NOW - 3600)),
        format!("{} ERROR   servers.server: [Alpha] crashed (exit code 3)\r\nTraceback (most recent call last):\r\n  File \"server.py\", line 9", logged(NOW - 1800)),
        format!("{} WARNING players.relay: [Alpha] console relay: wrong password from 203.0.113.9 (rcon)", logged(NOW - 600)),
        format!("{} INFO    rcon: [Alpha] rcon password: {PASSWORD}", logged(NOW - 300)),
    ];
    std::fs::write(python.join("logs").join("huragok.log.1"), older.join("\r\n") + "\r\n").unwrap();
    std::fs::write(python.join("logs").join("huragok.log"), newer.join("\r\n") + "\r\n").unwrap();
}

/// A test's own Python folder, data folder and servers folder.
struct Setup {
    root: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Setup {
        let root = std::env::temp_dir().join("huragok-takeover-machine").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let python = root.join("python");
        std::fs::create_dir_all(python.join("engine").join("huragok").join("updates")).unwrap();
        std::fs::write(python.join("engine").join("huragok").join("__init__.py"), "__version__ = \"0.7.1\"\n").unwrap();
        std::fs::write(python.join("engine").join("huragok").join("updates").join("rust_schema_1.sql"), db::MIGRATIONS[0].1).unwrap();
        std::fs::write(python.join("start.cmd"), "@echo off\r\n").unwrap();
        std::fs::write(python.join("start.sh"), "#!/bin/sh\n").unwrap();
        let servers = root.join("servers");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        std::fs::write(servers.join("Alpha").join("dedicated.toml"), format!("[rcon]\npassword = \"{PASSWORD}\"\n[[server]]\nname = \"Alpha\"\nport = 46601\n")).unwrap();
        std::fs::write(python.join("settings.toml"), format!("servers_folder = {}\nbackend = \"process\"\n", toml_string(&servers))).unwrap();
        std::fs::write(python.join("discord.toml"), format!("mode = \"on\"\ntoken = \"{TOKEN}\"\n")).unwrap();
        std::fs::create_dir_all(python.join("records")).unwrap();
        std::fs::write(python.join("records").join("running-servers.json"), format!(r#"{{"Alpha": {{"pid": {SERVER_PID}, "create_time": {SERVER_STARTED}, "console": "x"}}}}"#)).unwrap();
        std::fs::create_dir_all(python.join("logs")).unwrap();
        python_log(&python);
        Setup { root }
    }

    fn python(&self) -> PathBuf {
        service::places::plain(&self.root.join("python"))
    }

    fn data(&self) -> DataFolder {
        DataFolder::new(&self.root.join("data"))
    }

    /// The Python version's start-at-login item (W) on this system, as `core/desktop.py` writes it.
    fn add_item(&self, world: &Fake) -> PathBuf {
        let folder = world.places.folders[0].clone();
        std::fs::create_dir_all(&folder).unwrap();
        let home = self.python();
        let (name, text) = match world.places.system {
            System::Windows => {
                let home = home.display().to_string().replace('%', "%%");
                ("Huragok.cmd", format!("@echo off\r\nchcp 65001 >nul\r\nstart \"Huragok\" /D \"{home}\" \"{home}\\start.cmd\"\r\n"))
            }
            System::Linux => (
                "huragok.service",
                format!("[Unit]\nDescription=Huragok\nAfter=network-online.target\n\n[Service]\nWorkingDirectory={}\nExecStart=\"{}/start.sh\" start --no-menu\nKillMode=process\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n", home.display(), home.display()),
            ),
            System::MacOs => (
                "io.github.littlegroove.huragok.plist",
                format!("<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>/bin/sh</string>\n\t\t<string>{}/start.sh</string>\n\t</array>\n</dict>\n</plist>\n", home.display()),
            ),
        };
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        if world.places.system == System::Linux {
            std::fs::create_dir_all(folder.join("default.target.wants")).unwrap();
            std::fs::write(folder.join("default.target.wants").join(name), "").unwrap();
        }
        path
    }

    /// Every file in the Python folder, by its path, with its bytes.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut left = vec![self.python()];
        while let Some(at) = left.pop() {
            for entry in std::fs::read_dir(&at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    left.push(path);
                } else {
                    out.insert(path.strip_prefix(self.python()).unwrap().to_path_buf(), std::fs::read(&path).unwrap());
                }
            }
        }
        out
    }

    /// A value of the database's meta (never making a database that isn't there).
    fn meta(&self, key: &str) -> Option<String> {
        let path = self.data().database();
        if !path.exists() {
            return None;
        }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).ok()
    }

    fn record(&self) -> Record {
        serde_json::from_str(&self.meta("takeover").expect("meta.takeover")).unwrap()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn toml_string(path: &Path) -> String {
    toml::Value::String(path.display().to_string()).to_string()
}

fn without_marker(mut snapshot: BTreeMap<PathBuf, Vec<u8>>) -> BTreeMap<PathBuf, Vec<u8>> {
    snapshot.remove(&PathBuf::from("records").join("moved.json"));
    snapshot
}

/// Nothing said, kept or written by the takeover holds a secret.
fn no_secret(setup: &Setup, world: &Fake) {
    for line in &world.said {
        assert!(!line.contains(TOKEN) && !line.contains(PASSWORD), "a secret said: {line}");
    }
    for name in [handover::JOURNAL, "startup.log"] {
        let text = std::fs::read_to_string(setup.data().root().join(name)).unwrap_or_default();
        assert!(!text.contains(TOKEN) && !text.contains(PASSWORD), "a secret in {name}");
    }
    if let Some(record) = setup.meta("takeover") {
        assert!(!record.contains(TOKEN) && !record.contains(PASSWORD), "a secret in meta.takeover");
    }
    if setup.data().database().exists() {
        let conn = Connection::open(setup.data().database()).unwrap();
        let texts: Vec<String> = conn.prepare("SELECT text FROM events").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        for text in texts {
            assert!(!text.contains(TOKEN) && !text.contains(PASSWORD), "a secret in an event: {text}");
        }
    }
}

/// Taken over, all of it: the database, the servers, the item, the marker; nothing else in the Python folder changed.
fn taken_over(setup: &Setup, world: &Fake, before: &BTreeMap<PathBuf, Vec<u8>>, item: Option<&Path>) {
    let data = setup.data();
    assert!(!handover::in_progress(&data), "the journal is gone once it's done");
    let record = setup.record();
    assert_eq!((record.state.as_str(), record.phase.as_str()), ("done", "rust"));
    let from: serde_json::Value = serde_json::from_str(&setup.meta("took_over_from").unwrap()).unwrap();
    let folder = from["folder"].as_str().unwrap();
    assert!(service::places::same_place(Path::new(folder), &setup.python()), "Clean up's fact: {from}");
    assert!(from["at"].as_i64().unwrap() >= NOW && from["version"] == "0.7.1");
    assert_eq!(setup.meta("update_held"), None, "the updater is let go");
    assert_eq!(setup.meta("python_tickets_closed").as_deref(), Some("1"), "the Python bot's open ticket came over closed");
    // Servers folder where it is
    let conn = Connection::open(data.database()).unwrap();
    let servers: String = conn.query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |r| r.get(0)).unwrap();
    assert!(servers.contains("servers"), "{servers}");
    // No server restarted or lost: the one running was picked up by its process, the same one
    assert!(world.rust, "the service runs");
    assert!(world.alive.contains(&SERVER_PID), "the server still runs");
    assert!(world.picked.contains(&(1, Some(SERVER_PID))), "picked up by its process: {:?}", world.picked);
    assert!(world.said.iter().any(|line| line.contains(&format!("Picked up Alpha (process {SERVER_PID})"))), "{:#?}", world.said);
    // Python stays stopped, marked; its folder as it was apart from the marker
    assert_eq!(world.python, None, "the Python Huragok stays stopped");
    assert_eq!(handover::marker_data(&setup.python()), Some(Some(data.root().to_path_buf())), "its marker names this data folder");
    assert_eq!(without_marker(setup.snapshot()), without_marker(before.clone()), "the Python folder is as it was, apart from its marker");
    if let Some(item) = item {
        assert!(!item.exists(), "its start-at-login item is off");
        assert_eq!(record.items.len(), 1);
        assert!(takeover::item::unhex(&record.items[0].bytes).unwrap().len() > 10, "its bytes are kept");
    }
    let events: i64 = conn.query_row("SELECT count(*) FROM events WHERE kind = 'takeover'", [], |r| r.get(0)).unwrap();
    assert!(events >= 8, "every step is in the log: {events}");
    // Python's activity log in the history, marked as the Python version's, once (decided 4 December 2026)
    let python: i64 = conn.query_row("SELECT count(*) FROM events WHERE kind = 'python'", [], |r| r.get(0)).unwrap();
    assert_eq!(python, PYTHON_LINES, "Python's history, once");
    assert!(setup.meta("python_history").is_some());
    // The export was brought up to this schema where it was staged: never taken for a database an update raises, which
    // keeps a copy of it first (05 rule 9)
    let copies: Vec<String> = std::fs::read_dir(data.root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with("huragok.db.before-") && !name.starts_with("huragok.db.before-takeover-")).collect();
    assert!(copies.is_empty(), "{copies:?}");
    no_secret(setup, world);
}

/// Given back, all of it: the Python Huragok running again on its servers, nothing of the takeover left.
fn given_back(setup: &Setup, world: &Fake, item: Option<(&Path, &[u8])>) {
    let data = setup.data();
    assert!(!handover::in_progress(&data), "the journal is gone");
    assert!(!world.rust, "this Huragok's service is stopped");
    assert!(world.alive.contains(&SERVER_PID), "the server still runs");
    assert!(world.python.is_some(), "the Python Huragok runs again");
    assert!(!handover::marker(&setup.python()).exists(), "its marker is gone");
    assert_eq!(world.autostart, "off", "this Huragok doesn't start by itself");
    if let Some((path, bytes)) = item {
        assert_eq!(std::fs::read(path).unwrap(), bytes, "its start-at-login item is back, byte for byte");
    }
    if data.database().exists() && setup.meta("takeover").is_some() {
        assert_eq!(setup.meta("took_over_from"), None, "Clean up never offers to archive a Python install in use");
        let db = db::Db::open(&data.database()).unwrap();
        assert!(handover::may_run(&data, db.conn(), "0.8.0", NOW).is_err(), "the service won't start on the handed-back database");
    }
    no_secret(setup, world);
}

#[test]
fn a_takeover_from_a_running_python_goes_step_by_step_and_leaves_its_folder_as_it_was() {
    let setup = Setup::new("whole");
    let mut world = Fake::new(&setup.root);
    let item = setup.add_item(&world);
    let before = setup.snapshot();
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert_eq!(plan.refused, None, "{plan:?}");
    assert_eq!((plan.version.as_str(), plan.running, plan.servers, plan.servers_running), ("0.7.1", Some(7001), 1, 1));
    assert!(plan.found().contains("1 server (1 running), running (process 7001)"), "{}", plan.found());
    assert_eq!(world.exports + world.closes, 0, "looking changes nothing");
    let record = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(record.state, "done");
    assert_eq!((world.exports, world.closes, world.rust_starts), (2, 1, 1), "the check, then the last export once it closed");
    assert!(record.was_running);
    taken_over(&setup, &world, &before, Some(&item));
    if world.places.system == System::Linux {
        assert!(world.calls.seen.iter().any(|c| c == "systemctl --user disable huragok.service"), "{:?}", world.calls.seen);
    }
    // Going back is said, in the window and the log
    assert!(world.said.iter().any(|line| line.contains("huragok takeover --undo")));
    // Twice: nothing to do
    let again = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(again.state, "done");
    assert_eq!((world.exports, world.closes, world.rust_starts), (2, 1, 1), "nothing ran again");
    assert!(world.said.last().unwrap().contains("Already taken over"), "{:?}", world.said.last());
}

#[test]
fn a_python_already_stopped_or_with_a_stale_lock_needs_its_last_export_only() {
    let setup = Setup::new("stopped");
    let mut world = Fake::new(&setup.root);
    world.python = None;
    let before = setup.snapshot();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!((world.exports, world.closes), (1, 0));
    taken_over(&setup, &world, &before, None);
    assert!(world.said.iter().any(|line| line.contains("had no start-at-login item")));

    // A lock left behind by a Huragok that's gone: the real lock's reading (not the fake's)
    let setup = Setup::new("stale");
    std::fs::write(setup.python().join("records").join("huragok.pid"), r#"{"pid": 4000, "create_time": 1.0, "version": "0.7.1"}"#).unwrap();
    let python = Python::open(&setup.python()).unwrap();
    assert_eq!(python.lock(), Lock::Stale { pid: 4000 });
}

#[test]
fn an_exporter_for_another_draft_is_refused_and_nothing_changes() {
    // Its exporter's copy of schema_1.sql isn't this one's
    let setup = Setup::new("draft");
    let mut world = Fake::new(&setup.root);
    std::fs::write(setup.python().join("engine").join("huragok").join("updates").join("rust_schema_1.sql"), "CREATE TABLE older (x INTEGER);\n").unwrap();
    let before = setup.snapshot();
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.refused.as_deref().unwrap().contains("another draft"), "{plan:?}");
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Refused(why)) => assert!(why.contains("update the Python Huragok first") && why.contains("Nothing was changed"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(setup.snapshot(), before, "nothing changed, no marker");
    assert_eq!((world.exports, world.closes, world.python), (0, 0, Some(7001)));
    assert!(!handover::in_progress(&setup.data()) && !setup.data().database().exists());

    // Its exporter matches but its export says another draft: refused at the check, while it still runs
    let setup = Setup::new("draft2");
    let mut world = Fake::new(&setup.root);
    world.export_sha = Some("0".repeat(64));
    let before = setup.snapshot();
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Refused(_))));
    assert_eq!(setup.snapshot(), before);
    assert_eq!((world.exports, world.closes, world.python), (1, 0, Some(7001)), "still running, never closed");
    assert!(!setup.root.join("data").join("takeover").exists(), "the check export is gone (it holds the token)");

    // No exporter at all (older than 0.7.0-beta.8)
    let setup = Setup::new("old");
    let mut world = Fake::new(&setup.root);
    std::fs::remove_file(setup.python().join("engine").join("huragok").join("updates").join("rust_schema_1.sql")).unwrap();
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Refused(why)) => assert!(why.contains("no exporter"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_hourly_copy_under_a_minute_old_stands_in_for_the_check() {
    let setup = Setup::new("hourly");
    let mut world = Fake::new(&setup.root);
    let python = Python::open(&setup.python()).unwrap();
    let hourly = setup.python().join("records").join("for-rust").join("huragok.db");
    world.export(&python, &hourly).unwrap();
    world.exports = 0;
    world.now += 30;
    let before = setup.snapshot();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(world.exports, 1, "only the last export");
    taken_over(&setup, &world, &before, None);

    // Older than a minute: a check export instead
    let setup = Setup::new("hourly-old");
    let mut world = Fake::new(&setup.root);
    let python = Python::open(&setup.python()).unwrap();
    world.export(&python, &setup.python().join("records").join("for-rust").join("huragok.db")).unwrap();
    world.exports = 0;
    world.now += 61;
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(world.exports, 2);
}

#[test]
fn a_step_that_fails_puts_everything_back_and_python_runs_again() {
    // The servers folder the export names isn't there any more (moved)
    let setup = Setup::new("moved");
    let mut world = Fake::new(&setup.root);
    let item = setup.add_item(&world);
    let item_bytes = std::fs::read(&item).unwrap();
    world.servers_folder = Some(setup.root.join("servers-moved-away"));
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Failed(why)) => assert!(why.contains("isn't there") && why.contains("put back"), "{why}"),
        other => panic!("{other:?}"),
    }
    given_back(&setup, &world, Some((&item, &item_bytes)));
    assert_eq!(world.python_starts, 1, "started again: it was running");

    // Its close fails: the marker comes off, and it never stopped
    let setup = Setup::new("close-fails");
    let mut world = Fake::new(&setup.root);
    world.close_fails = true;
    let before = setup.snapshot();
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Failed(_))));
    assert_eq!(setup.snapshot(), before, "as it was, marker gone");
    assert_eq!((world.python, world.python_starts), (Some(7001), 0), "it never stopped, so it isn't started twice");

    // The service doesn't start
    let setup = Setup::new("rust-fails");
    let mut world = Fake::new(&setup.root);
    world.rust_fails = true;
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Failed(_))));
    given_back(&setup, &world, None);

    // The last export fails, with Python stopped before the takeover: it stays stopped
    let setup = Setup::new("export-fails");
    let mut world = Fake::new(&setup.root);
    world.python = None;
    world.export_fails = true;
    let before = setup.snapshot();
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Failed(why)) => assert!(why.contains("last export didn't work"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!((world.python, world.python_starts), (None, 0), "it wasn't running: left stopped");
    assert_eq!(setup.snapshot(), before);
}

/// Every point between two steps a takeover passes.
const POINTS: [&str; 14] = [
    "journal", "checked", "marker", "closed", "exported", "set-aside", "database", "history-brought", "history", "adopting", "adopted", "item-kept",
    "item-off", "done",
];

/// A Rust database there before (this install's own facts in it), so `set-aside` is passed.
fn with_own_database(setup: &Setup) {
    let data = setup.data();
    std::fs::create_dir_all(data.root()).unwrap();
    let db = db::Db::open(&data.database()).unwrap();
    db.conn().execute("INSERT INTO meta (key, value) VALUES ('autostart_chosen', '{\"start\": \"boot\", \"at\": 5}')", []).unwrap();
    db.conn().execute("INSERT INTO meta (key, value) VALUES ('batch_logon_granted', '{\"sid\": \"S-1-5-21-1\", \"user\": \"PC\\\\host\", \"at\": 5}')", []).unwrap();
}

#[test]
fn killed_at_every_point_a_second_run_finishes_it() {
    for point in POINTS {
        let setup = Setup::new(&format!("finish-{point}"));
        let mut world = Fake::new(&setup.root);
        let item = setup.add_item(&world);
        with_own_database(&setup);
        let before = setup.snapshot();
        world.die_at = Some(point.to_string());
        match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
            Err(Stopped::Died(at)) => assert_eq!(at, point),
            other => panic!("{point}: {other:?}"),
        }
        // Meanwhile neither starts on its own: the service only once the servers are its own, Python never once marked
        let phase = handover::read_journal(&setup.data()).unwrap()["phase"].as_str().unwrap().to_string();
        if setup.data().database().exists() {
            let db = db::Db::open(&setup.data().database()).unwrap();
            let may = handover::may_run(&setup.data(), db.conn(), "0.8.0", NOW);
            assert_eq!(may.is_ok(), phase == "rust", "{point}: the service's guard ({may:?})");
            // Held until it's done (at `done` it's let go, only the journal's removal left)
            assert_eq!(updates::notes::held(db.conn()).is_some(), point != "done", "{point}: no update mid-takeover");
        }
        assert!(handover::in_progress(&setup.data()), "{point}: the updater's guard");
        // The second run
        let record = takeover::take_over(&setup.data(), None, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!(record.state, "done", "{point}");
        taken_over(&setup, &world, &before, Some(&item));
        assert!(world.closes <= 1 && world.rust_starts <= 2, "{point}: closes {} starts {}", world.closes, world.rust_starts);
        // What this install knew about itself came over; its own database is kept beside
        assert!(setup.meta("autostart_chosen").is_some() && setup.meta("batch_logon_granted").is_some(), "{point}");
        let aside = setup.record().set_aside.expect("set aside");
        assert!(aside.exists(), "{point}: {}", aside.display());
    }
}

#[test]
fn killed_at_every_point_undo_puts_it_all_back() {
    for point in POINTS {
        let setup = Setup::new(&format!("undo-{point}"));
        let mut world = Fake::new(&setup.root);
        let item = setup.add_item(&world);
        let item_bytes = std::fs::read(&item).unwrap();
        with_own_database(&setup);
        world.die_at = Some(point.to_string());
        assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Died(_))), "{point}");
        let record = takeover::undo(&setup.data(), &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!(record.state, "handed_back", "{point}");
        given_back(&setup, &world, Some((&item, &item_bytes)));
        // Undoing again: nothing to do
        let again = takeover::undo(&setup.data(), &mut world);
        assert!(matches!(&again, Ok(r) if r.state == "handed_back") || matches!(&again, Err(Stopped::Refused(_))), "{point}: {again:?}");
    }
}

/// Every point going back passes.
const UNDO_POINTS: [&str; 7] = ["undo-journal", "undo-stopped", "undo-autostart", "undo-item", "undo-database", "undo-records", "undo-marker"];

#[test]
fn going_back_killed_at_every_point_is_finished_by_a_second_run() {
    for point in UNDO_POINTS.iter().chain(["undo-started"].iter()) {
        let setup = Setup::new(&format!("back-{point}"));
        let mut world = Fake::new(&setup.root);
        let item = setup.add_item(&world);
        let item_bytes = std::fs::read(&item).unwrap();
        takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
        world.autostart = "boot".into(); // set up after the takeover
        world.die_at = Some(point.to_string());
        assert!(matches!(takeover::undo(&setup.data(), &mut world), Err(Stopped::Died(_))), "{point}");
        // Meanwhile: never both
        if setup.data().database().exists() {
            let db = db::Db::open(&setup.data().database()).unwrap();
            let rust_may = handover::may_run(&setup.data(), db.conn(), "0.8.0", NOW).is_ok();
            let python_may = !handover::marker(&setup.python()).exists();
            assert!(!(rust_may && python_may) || world.rust, "{point}: both could start");
        }
        // A takeover now is refused: the undo is finished first
        assert!(matches!(takeover::take_over(&setup.data(), None, &mut world), Err(Stopped::Refused(_))), "{point}");
        let record = takeover::undo(&setup.data(), &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!(record.state, "handed_back");
        assert_eq!(record.rust_start_was.as_deref(), Some("boot"), "{point}: kept to put back");
        given_back(&setup, &world, Some((&item, &item_bytes)));
    }
}

#[test]
fn take_over_undo_then_take_over_again() {
    let setup = Setup::new("again");
    let mut world = Fake::new(&setup.root);
    let item = setup.add_item(&world);
    let item_bytes = std::fs::read(&item).unwrap();
    let before = setup.snapshot();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    world.autostart = "boot".into();
    takeover::undo(&setup.data(), &mut world).unwrap();
    given_back(&setup, &world, Some((&item, &item_bytes)));
    assert_eq!(setup.snapshot(), before, "the Python folder exactly as it was");
    // Python ran meanwhile: the second takeover takes its records as they are now
    world.now += 3600;
    let record = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(record.state, "done");
    taken_over(&setup, &world, &before, Some(&item));
    assert_eq!(world.autostart, "boot", "this Huragok starts by itself again, as before going back");
    let aside = record.set_aside.expect("the handed-back database set aside");
    assert!(aside.exists());
    assert!(world.said.iter().any(|line| line.contains("starts by itself at boot again")));
}

#[test]
fn going_back_a_server_this_huragok_started_becomes_the_python_huragoks_own() {
    let setup = Setup::new("handed");
    let mut world = Fake::new(&setup.root);
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    // This Huragok restarted Alpha while it ran: a process the Python Huragok never started, the old one gone
    world.alive.remove(&SERVER_PID);
    world.alive.insert(5555);
    let conn = Connection::open(setup.data().database()).unwrap();
    conn.execute("UPDATE server_process SET pid = 5555, create_time = 1800000100.5 WHERE server = 1", []).unwrap();
    drop(conn);
    takeover::undo(&setup.data(), &mut world).unwrap();
    let record: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(setup.python().join("records").join("running-servers.json")).unwrap()).unwrap();
    assert_eq!(record["Alpha"]["pid"], 5555, "{record}");
    assert_eq!(record["Alpha"]["create_time"], 1_800_000_100.5);
    let console = record["Alpha"]["console"].as_str().unwrap();
    assert!(console.ends_with("server-1.log") && console.contains("consoles"), "the console file it still writes: {console}");
    assert!(world.said.iter().any(|line| line.contains("go back to the Python Huragok as its own: Alpha (process 5555)")), "{:#?}", world.said);
    // One the Python Huragok has already, the same process: left as it is
    let setup = Setup::new("handed-same");
    let mut world = Fake::new(&setup.root);
    let before = std::fs::read(setup.python().join("records").join("running-servers.json")).unwrap();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert_eq!(std::fs::read(setup.python().join("records").join("running-servers.json")).unwrap(), before);
}

#[test]
fn only_this_folders_item_is_turned_off_and_a_retired_or_taken_folder_is_refused() {
    // This system's places, and the Mac's on every system: there Python's item has one name, so another folder's item
    // and this folder's can't both be there (GitHub's macOS builder, 26 December 2026: the test took a second name)
    let systems = if System::this() == System::MacOs { vec![System::MacOs] } else { vec![System::this(), System::MacOs] };
    for system in systems {
        let setup = Setup::new(&format!("others-{}", system.name()));
        let mut world = Fake::new(&setup.root);
        let env_root = setup.root.clone();
        let env = move |name: &str| -> Option<String> {
            match name {
                "APPDATA" => Some(env_root.join("roaming").display().to_string()),
                "HOME" => Some(env_root.join("home").display().to_string()),
                _ => None,
            }
        };
        world.places = Places::of(system, &env, Some(501));
        // Another folder's item, at Python's oldest name (the Mac's only one)
        let folder = world.places.folders[0].clone();
        std::fs::create_dir_all(&folder).unwrap();
        let other = folder.join(world.places.names.last().unwrap());
        let script = if system == System::Windows { "start.cmd" } else { "start.sh" };
        std::fs::write(&other, format!("WorkingDirectory={}\n\"{}/{script}\"\n", setup.root.join("elsewhere").display(), setup.root.join("elsewhere").display())).unwrap();
        let before_other = std::fs::read(&other).unwrap();
        // This folder's, at the newest name, where that's another
        let item = (world.places.names.len() > 1).then(|| setup.add_item(&world));
        takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
        if let Some(item) = &item {
            assert!(!item.exists(), "{system:?}");
        }
        assert_eq!(std::fs::read(&other).unwrap(), before_other, "another folder's item is left as it is ({system:?})");
        assert!(world.said.iter().any(|line| line.contains("another folder's Python Huragok")), "{system:?}: {:#?}", world.said);
    }

    // Retired with export --final: refused, nothing changed
    let setup = Setup::new("final");
    let mut world = Fake::new(&setup.root);
    std::fs::write(handover::marker(&setup.python()), r#"{"exported": 1700000000, "zip": "huragok-export.zip", "startup": false}"#).unwrap();
    let before = setup.snapshot();
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Refused(why)) => assert!(why.contains("export --final"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(setup.snapshot(), before);

    // Taken over by another Rust install
    let setup = Setup::new("theirs");
    let mut world = Fake::new(&setup.root);
    let other = DataFolder::new(&setup.root.join("other-data"));
    std::fs::write(handover::marker(&setup.python()), handover::marker_text("0.7.1", "0.8.0", &other, 5)).unwrap();
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Refused(why)) if why.contains("another Rust Huragok")));

    // A folder that isn't a Python Huragok's
    let setup = Setup::new("not");
    let mut world = Fake::new(&setup.root);
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.root.join("servers")), &mut world), Err(Stopped::Refused(why)) if why.contains("isn't a Python Huragok's folder")));
    // A takeover under way from another folder
    let setup = Setup::new("busy");
    let mut world = Fake::new(&setup.root);
    world.die_at = Some("closed".into());
    let _ = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world);
    let elsewhere = setup.root.join("python2");
    std::fs::create_dir_all(elsewhere.join("engine").join("huragok")).unwrap();
    std::fs::write(elsewhere.join("engine").join("huragok").join("__init__.py"), "__version__ = \"0.7.1\"\n").unwrap();
    assert!(matches!(takeover::take_over(&setup.data(), Some(&elsewhere), &mut world), Err(Stopped::Refused(why)) if why.contains("another Python Huragok")));
}

#[test]
fn a_server_that_crashed_before_the_takeover_is_started_as_its_record_says_and_said() {
    let setup = Setup::new("crashed");
    let mut world = Fake::new(&setup.root);
    world.alive.clear(); // its process has gone
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert!(world.said.iter().any(|line| line.contains("wasn't running any more")), "{:#?}", world.said);
}

#[test]
fn the_python_version_s_start_item_goes_and_comes_back_on_each_system() {
    for system in [System::Windows, System::MacOs, System::Linux] {
        let root = std::env::temp_dir().join("huragok-takeover-machine").join(format!("items-{}-{}", system.name(), std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let env_root = root.clone();
        let env = move |name: &str| -> Option<String> {
            match name {
                "APPDATA" => Some(env_root.join("roaming").display().to_string()),
                "HOME" => Some(env_root.join("home").display().to_string()),
                _ => None,
            }
        };
        let places = Places::of(system, &env, Some(501));
        let home = if system == System::Windows { PathBuf::from(r"C:\Huragok") } else { PathBuf::from("/opt/huragok") };
        let folder = places.folders[0].clone();
        std::fs::create_dir_all(&folder).unwrap();
        let (name, text) = match system {
            System::Windows => ("Huragok.cmd", "start \"Huragok\" /D \"C:\\Huragok\" \"C:\\Huragok\\start.cmd\"\r\n".to_string()),
            System::MacOs => ("io.github.littlegroove.huragok.plist", "\t\t<string>/opt/huragok/start.sh</string>\n".to_string()),
            System::Linux => ("huragok.service", "WorkingDirectory=/opt/huragok\nExecStart=\"/opt/huragok/start.sh\" start --no-menu\n".to_string()),
        };
        std::fs::write(folder.join(name), &text).unwrap();
        if system == System::Linux {
            std::fs::create_dir_all(folder.join("default.target.wants")).unwrap();
            std::fs::write(folder.join("default.target.wants").join(name), "").unwrap();
        }
        let (found, _) = takeover::item::find(&places, &home);
        assert_eq!(found.len(), 1, "{system:?}");
        let mut calls = Calls::default();
        takeover::item::turn_off(&found[0], &places, &mut calls).unwrap();
        assert!(!folder.join(name).exists(), "{system:?}");
        match system {
            System::Windows => assert!(calls.seen.is_empty(), "nothing to run: {:?}", calls.seen),
            System::MacOs => assert_eq!(calls.seen, vec!["launchctl bootout gui/501/io.github.littlegroove.huragok"]),
            System::Linux => {
                assert_eq!(calls.seen, vec!["systemctl --user disable huragok.service", "systemctl --user daemon-reload"]);
            }
        }
        let mut calls = Calls::default();
        takeover::item::turn_on(&found[0], &places, &mut calls).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), text, "{system:?}: byte for byte");
        match system {
            System::Windows => assert!(calls.seen.is_empty()),
            System::MacOs => assert_eq!(calls.seen, vec!["launchctl enable gui/501/io.github.littlegroove.huragok"], "allowed again, never loaded now"),
            System::Linux => assert_eq!(calls.seen, vec!["systemctl --user daemon-reload", "systemctl --user enable huragok.service"]),
        }
        // Something else at its place now (the Rust Huragok's own item): left as it is
        std::fs::write(folder.join(name), "the Rust Huragok's own").unwrap();
        assert!(takeover::item::turn_on(&found[0], &places, &mut Calls::default()).unwrap_err().contains("something else"));
        assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), "the Rust Huragok's own");
        let _ = std::fs::remove_dir_all(&root);
    }
}

// ---- a database of its own: merged or set aside, the host's choice (D49) ----------------------------------------------

/// A Rust database there before, with data of its own: a player and a setting this Huragok had.
fn with_data_of_its_own(setup: &Setup) {
    with_own_database(setup);
    let db = db::Db::open(&setup.data().database()).unwrap();
    db.conn()
        .execute("INSERT INTO players (player_id, name, first_seen, last_seen, visits) VALUES ('1111111111111111111111111111111111111111111111111111111111111111', 'Zed', 5, 6, 1)", [])
        .unwrap();
    db.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('', 'watchdog.memory_mb', '9999', 5)", []).unwrap();
}

fn players(setup: &Setup) -> Vec<String> {
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    conn.prepare("SELECT name FROM players ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_database_of_its_own_is_never_merged_or_set_aside_without_the_hosts_answer() {
    let setup = Setup::new("asks");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    let question = plan.asks.clone().expect("it asks");
    assert!(question.contains("1 player") && question.contains("--merge") && question.contains("--set-aside"), "{question}");
    assert!(plan.steps.iter().any(|step| step.contains("as you choose")), "{:?}", plan.steps);
    let before = setup.snapshot();
    match takeover::take_over(&setup.data(), Some(&setup.python()), &mut world) {
        Err(Stopped::Refused(why)) => assert!(why.contains("merge the Python Huragok's export into it") && why.ends_with("Nothing was changed"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!((world.exports, world.closes), (0, 0), "nothing ran");
    assert_eq!(setup.snapshot(), before);
    assert_eq!(players(&setup), ["Zed"], "its own database as it was");
    // One with nothing of its own isn't asked about: it's set aside, as it always was
    let empty = Setup::new("asks-not");
    with_own_database(&empty);
    assert_eq!(takeover::look(&empty.data(), &empty.python(), &mut Fake::new(&empty.root)).unwrap().asks, None);
}

#[test]
fn merged_both_are_kept_with_a_copy_of_it_as_it_was_and_the_export_beside_it() {
    let setup = Setup::new("merge");
    let mut world = Fake::new(&setup.root);
    let item = setup.add_item(&world);
    with_data_of_its_own(&setup);
    let before = setup.snapshot();
    let record = takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)).unwrap();
    assert_eq!((record.state.as_str(), record.choice.as_deref(), record.merged), ("done", Some("merge"), true));
    taken_over(&setup, &world, &before, Some(&item));
    let names = players(&setup);
    assert!(names.contains(&"Zed".to_string()) && names.contains(&"Alice".to_string()), "both kept: {names:?}");
    // This Huragok's own setting stays its own (the import's rule); its servers folder is Python's
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let memory: String = conn.query_row("SELECT value FROM settings WHERE scope = '' AND key = 'watchdog.memory_mb'", [], |r| r.get(0)).unwrap();
    assert_eq!(memory, "9999");
    assert!(setup.meta("autostart_chosen").is_some(), "this install's own facts are still here");
    let copy = record.set_aside.expect("a copy as it was");
    assert!(copy.exists(), "{}", copy.display());
    let kept: Vec<String> = std::fs::read_dir(setup.data().root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(kept.iter().any(|name| name.contains(".python-export-")), "the export kept beside it: {kept:?}");
    assert!(world.said.iter().any(|line| line.starts_with("Merged: ")), "{:#?}", world.said);
}

#[test]
fn set_aside_when_the_host_says_so() {
    let setup = Setup::new("aside");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    let record = takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::SetAside)).unwrap();
    assert_eq!((record.choice.as_deref(), record.merged), (Some("set-aside"), false));
    assert!(!players(&setup).contains(&"Zed".to_string()), "Python's export is the database");
    let aside = record.set_aside.expect("set aside");
    let conn = Connection::open_with_flags(&aside, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let erin: i64 = conn.query_row("SELECT count(*) FROM players WHERE name = 'Zed'", [], |r| r.get(0)).unwrap();
    assert_eq!(erin, 1, "kept, never deleted");
}

#[test]
fn a_merge_killed_at_every_point_is_finished_by_a_second_run_or_undone() {
    for point in POINTS {
        let setup = Setup::new(&format!("merge-finish-{point}"));
        let mut world = Fake::new(&setup.root);
        let item = setup.add_item(&world);
        with_data_of_its_own(&setup);
        let before = setup.snapshot();
        world.die_at = Some(point.to_string());
        assert!(matches!(takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)), Err(Stopped::Died(_))), "{point}");
        // The second run remembers the choice
        let record = takeover::take_over(&setup.data(), None, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!((record.state.as_str(), record.merged), ("done", true), "{point}");
        taken_over(&setup, &world, &before, Some(&item));
        let names = players(&setup);
        assert_eq!(names.iter().filter(|n| *n == "Alice").count(), 1, "{point}: nothing merged twice: {names:?}");
        assert!(names.contains(&"Zed".to_string()), "{point}");

        let setup = Setup::new(&format!("merge-undo-{point}"));
        let mut world = Fake::new(&setup.root);
        let item = setup.add_item(&world);
        let item_bytes = std::fs::read(&item).unwrap();
        with_data_of_its_own(&setup);
        world.die_at = Some(point.to_string());
        assert!(matches!(takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)), Err(Stopped::Died(_))), "{point}");
        let record = takeover::undo(&setup.data(), &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!(record.state, "handed_back", "{point}");
        given_back(&setup, &world, Some((&item, &item_bytes)));
        if !record.database {
            assert!(players(&setup).contains(&"Zed".to_string()), "{point}: its own database back as it was");
        }
    }
}

// ---- the Python bot's Discord records in a merge: after a second yes (decided 2026-12-03; D26's pattern) ----------

/// A database of its own with a Discord ticket of its own, beside its player and setting.
fn with_a_ticket_of_its_own(setup: &Setup) {
    with_data_of_its_own(setup);
    let db = db::Db::open(&setup.data().database()).unwrap();
    db.conn().execute("INSERT INTO tickets (opened, touched, kind, state, problem) VALUES (5, 5, 'appeal', 'open', 'ours')", []).unwrap();
}

/// The tickets in the database now, by problem (the fixture's one Python ticket is `report:dave`).
fn tickets(setup: &Setup) -> Vec<String> {
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    conn.prepare("SELECT COALESCE(problem, '') FROM tickets ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn merging_into_a_huragok_with_tickets_of_its_own_leaves_the_python_bots_discord_records_out_unless_said_yes_to() {
    let setup = Setup::new("discord-out");
    let mut world = Fake::new(&setup.root);
    with_a_ticket_of_its_own(&setup);
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    let question = plan.discord_asks.clone().expect("the second question");
    assert!(question.contains("a Discord ticket of its own") && question.contains("Bring them in too?"), "{question}");
    // Without the second yes, as before: left out, said
    let record = takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)).unwrap();
    assert_eq!((record.merged, record.discord_anyway), (true, false));
    assert_eq!(tickets(&setup), ["ours"], "only this Huragok's own");
    assert!(world.said.iter().any(|line| line.contains("Left out of the merge: the Python bot's Discord records")), "{:#?}", world.said);
    assert!(players(&setup).contains(&"Alice".to_string()), "the rest merged");

    // With it: they come, beside this Huragok's own
    let setup = Setup::new("discord-in");
    let mut world = Fake::new(&setup.root);
    with_a_ticket_of_its_own(&setup);
    let answers = takeover::Answers { choice: Some(Choice::Merge), discord_anyway: true };
    let record = takeover::take_over_answered(&setup.data(), Some(&setup.python()), &mut world, answers).unwrap();
    assert_eq!((record.merged, record.discord_anyway), (true, true));
    let mut both = tickets(&setup);
    both.sort();
    assert_eq!(both, ["ours", "report:dave"], "both bots' tickets");
    assert!(world.said.iter().any(|line| line.contains("Brought in after a second yes")), "{:#?}", world.said);
}

#[test]
fn the_second_yes_means_nothing_without_a_merge_or_tickets_of_its_own() {
    // Set aside: Python's export is the database, its Discord records in it as ever
    let setup = Setup::new("discord-aside");
    let mut world = Fake::new(&setup.root);
    with_a_ticket_of_its_own(&setup);
    let answers = takeover::Answers { choice: Some(Choice::SetAside), discord_anyway: true };
    let record = takeover::take_over_answered(&setup.data(), Some(&setup.python()), &mut world, answers).unwrap();
    assert!(!record.discord_anyway);
    assert_eq!(tickets(&setup), ["report:dave"]);
    // No tickets of its own: nothing to ask, and a merge brings them, as it always did
    let setup = Setup::new("discord-none");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    assert_eq!(takeover::look(&setup.data(), &setup.python(), &mut world).unwrap().discord_asks, None);
    let record = takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)).unwrap();
    assert!(!record.discord_anyway);
    assert_eq!(tickets(&setup), ["report:dave"]);
}

#[test]
fn a_merge_killed_before_it_ran_keeps_the_second_yes() {
    for point in ["journal", "exported"] {
        let setup = Setup::new(&format!("discord-kept-{point}"));
        let mut world = Fake::new(&setup.root);
        with_a_ticket_of_its_own(&setup);
        world.die_at = Some(point.to_string());
        let answers = takeover::Answers { choice: Some(Choice::Merge), discord_anyway: true };
        assert!(matches!(takeover::take_over_answered(&setup.data(), Some(&setup.python()), &mut world, answers), Err(Stopped::Died(_))), "{point}");
        // The second run remembers both answers (its journal)
        let record = takeover::take_over(&setup.data(), None, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!((record.merged, record.discord_anyway), (true, true), "{point}");
        let mut both = tickets(&setup);
        both.sort();
        assert_eq!(both, ["ours", "report:dave"], "{point}");
    }
}

// ---- Python's history: its activity log brought, its raw event log said (decided 4 December 2026) ------

/// Python's lines in the history: (level, part, server name, text), in order.
fn python_lines(setup: &Setup) -> Vec<(String, String, String, String)> {
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    conn.prepare("SELECT e.level, e.part, COALESCE(s.name, ''), e.text FROM events e LEFT JOIN servers s ON s.id = e.server WHERE e.kind = 'python' ORDER BY e.id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn pythons_activity_log_comes_into_the_history_marked_as_its_own_as_far_back_as_the_history_keeps() {
    let setup = Setup::new("history");
    let mut world = Fake::new(&setup.root);
    let before = setup.snapshot();
    // --check says it, changing nothing
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.steps.iter().any(|step| step.contains("bring its activity log") && step.contains("huragok.log") && step.contains("the older file")), "{:#?}", plan.steps);
    assert!(plan.notes.iter().any(|note| note.contains("no raw event log") && note.contains("[eventlog] is off")), "{:#?}", plan.notes);
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    taken_over(&setup, &world, &before, None);
    let lines = python_lines(&setup);
    let shown: Vec<(&str, &str, &str)> = lines.iter().map(|(level, part, server, _)| (level.as_str(), part.as_str(), server.as_str())).collect();
    assert_eq!(
        shown,
        [("warning", "SUPT", "Alpha"), ("info", "VRGL", ""), ("info", "HRGK", ""), ("error", "SUPT", "Alpha"), ("warning", "VRGL", "Alpha"), ("info", "SUPT", "Alpha")],
        "oldest first, each its part's, a server's its own; the 40-day-old everyday line left out"
    );
    assert_eq!(lines[0].3, "servers.watchdog: [Alpha] hung for 180 s: restarting it", "the module, then what it said");
    assert!(lines[2].3.contains("signed in with (a secret, taken out)"), "the bot's token taken out: {}", lines[2].3);
    assert!(lines[3].3.contains("crashed (exit code 3)\nTraceback (most recent call last):\n  File \"server.py\", line 9"), "its traceback with it: {}", lines[3].3);
    assert!(lines[4].3.contains("wrong password from (an address)"), "a player's address taken out: {}", lines[4].3);
    assert!(lines[5].3.contains("rcon password = (a secret, taken out)"), "{}", lines[5].3);
    // Its times are the log's, in this computer's zone (UTC here)
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let times: Vec<i64> = conn.prepare("SELECT time FROM events WHERE kind = 'python' ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(times, [NOW - 40 * 86_400 + 5, NOW - 2 * 86_400, NOW - 3600, NOW - 1800, NOW - 600, NOW - 300]);
    // The takeover's own lines come after Python's (the window lists the newest)
    let (last_python, first_takeover): (i64, i64) = conn
        .query_row("SELECT (SELECT max(id) FROM events WHERE kind = 'python'), (SELECT min(id) FROM events WHERE kind = 'takeover')", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert!(first_takeover > last_python, "{last_python} {first_takeover}");
    let brought: serde_json::Value = serde_json::from_str(&setup.meta("python_history").unwrap()).unwrap();
    assert_eq!((brought["lines"].as_i64(), brought["older"].as_i64()), (Some(PYTHON_LINES), Some(1)), "{brought}");
    assert_eq!(brought["files"], serde_json::json!(["huragok.log.1", "huragok.log"]));
    assert!(world.said.iter().any(|line| line.contains("Brought the Python Huragok's activity log") && line.contains("6 lines") && line.contains("1 older than the history keeps")), "{:#?}", world.said);
    // What retention does next keeps them (they're within it)
    let mut db = db::Db::open(&setup.data().database()).unwrap();
    db.clean_up(NOW).unwrap();
    drop(db);
    assert_eq!(python_lines(&setup).len() as i64, PYTHON_LINES);
}

#[test]
fn with_no_activity_log_or_one_set_elsewhere_the_takeover_says_so_and_goes_on() {
    // No log at all (its settings.toml sets none)
    let setup = Setup::new("history-none");
    let mut world = Fake::new(&setup.root);
    let settings = std::fs::read_to_string(setup.python().join("settings.toml")).unwrap();
    std::fs::write(setup.python().join("settings.toml"), format!("log_file = \"\"\n{settings}")).unwrap();
    assert!(takeover::look(&setup.data(), &setup.python(), &mut world).unwrap().steps.iter().any(|step| step.contains("kept no activity log")));
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert!(python_lines(&setup).is_empty());
    assert!(world.said.iter().any(|line| line.contains("kept no activity log to bring")), "{:#?}", world.said);
    // Its log_file set elsewhere: that file and its rotations
    let setup = Setup::new("history-elsewhere");
    let mut world = Fake::new(&setup.root);
    let elsewhere = setup.root.join("python-logs");
    std::fs::create_dir_all(&elsewhere).unwrap();
    for name in ["huragok.log", "huragok.log.1"] {
        std::fs::rename(setup.python().join("logs").join(name), elsewhere.join(name.replace("huragok", "hk"))).unwrap();
    }
    let settings = std::fs::read_to_string(setup.python().join("settings.toml")).unwrap();
    std::fs::write(setup.python().join("settings.toml"), format!("log_file = {}\n{settings}", toml_string(&elsewhere.join("hk.log")))).unwrap();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(python_lines(&setup).len() as i64, PYTHON_LINES);
}

#[test]
fn the_raw_event_log_is_said_on_or_off_and_left_where_it_is() {
    // On, with files: said, with how much and that it holds players' addresses, and never brought or changed
    let setup = Setup::new("eventlog-on");
    let mut world = Fake::new(&setup.root);
    let events = setup.python().join("logs").join("events");
    std::fs::create_dir_all(&events).unwrap();
    for day in ["2027-01-13", "2027-01-14"] {
        std::fs::write(events.join(format!("events-{day}.jsonl")), "{\"time\": 1.0, \"server\": \"Alpha\", \"event\": \"rcon.join\", \"ip\": \"203.0.113.9\"}\n").unwrap();
    }
    let settings = std::fs::read_to_string(setup.python().join("settings.toml")).unwrap();
    std::fs::write(setup.python().join("settings.toml"), format!("{settings}\n[eventlog]\nenabled = true\n")).unwrap();
    let before = setup.snapshot();
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    let note = plan.notes.iter().find(|note| note.contains("raw event log")).expect("said in --check");
    assert!(note.contains("[eventlog] on") && note.contains("2 files, 2027-01-13 to 2027-01-14") && note.contains("isn't brought"), "{note}");
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    taken_over(&setup, &world, &before, None);
    assert!(world.said.iter().any(|line| line.contains("Its raw event log ([eventlog] on)") && line.contains("archived with it")), "{:#?}", world.said);
    let conn = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let joins: i64 = conn.query_row("SELECT count(*) FROM events WHERE text LIKE '%rcon.join%' OR text LIKE '%203.0.113.9%'", [], |r| r.get(0)).unwrap();
    assert_eq!(joins, 0, "nothing of it in the history");
    // On, and empty
    let setup = Setup::new("eventlog-empty");
    let mut world = Fake::new(&setup.root);
    let settings = std::fs::read_to_string(setup.python().join("settings.toml")).unwrap();
    std::fs::write(setup.python().join("settings.toml"), format!("{settings}\n[eventlog]\nenabled = true\n")).unwrap();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert!(world.said.iter().any(|line| line.contains("is on ([eventlog]) but holds nothing")), "{:#?}", world.said);
}

#[test]
fn going_back_leaves_pythons_files_as_they_were_and_taking_over_again_brings_its_history_once() {
    let setup = Setup::new("history-again");
    let mut world = Fake::new(&setup.root);
    let before = setup.snapshot();
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert_eq!(setup.snapshot(), before, "its log only read");
    // The Python Huragok ran on and wrote more; the second takeover's database is a new export, its history brought once
    std::fs::write(
        setup.python().join("logs").join("huragok.log"),
        format!("{}{} INFO    servers.fleet: [Alpha] picked up again\r\n", std::fs::read_to_string(setup.python().join("logs").join("huragok.log")).unwrap(), logged(NOW + 60)),
    )
    .unwrap();
    world.now += 3600;
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!(python_lines(&setup).len() as i64, PYTHON_LINES + 1);
}

// ---- found by the audit of 7 December 2026, part F ------------------------------------------------------------------

/// F3: a takeover that fails before its database step (Python's close failing, say), or one killed there and undone,
/// left `meta.update_held` on this Huragok's own database for good: `keep()` writes only once `record.database` is set,
/// and `halted`'s Fail path never let go (only its Refuse path did), so no update ever installed.
#[test]
fn a_takeover_failed_or_undone_before_its_database_step_lets_the_updater_go() {
    let setup = Setup::new("held-fail");
    let mut world = Fake::new(&setup.root);
    with_own_database(&setup);
    world.close_fails = true;
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Failed(_))));
    assert!(!handover::in_progress(&setup.data()), "the journal is gone: nothing is under way");
    assert_eq!(setup.meta("update_held"), None, "failed and put back: the updater is let go");

    let setup = Setup::new("held-undo");
    let mut world = Fake::new(&setup.root);
    with_own_database(&setup);
    world.die_at = Some("closed".into());
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Died(_))));
    assert!(setup.meta("update_held").is_some(), "held while it's under way");
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert!(!handover::in_progress(&setup.data()));
    assert_eq!(setup.meta("update_held"), None, "undone: the updater is let go");
}

/// F4: the merge's copy of this Huragok's database was made by `VACUUM INTO` straight at its name, kept in the journal
/// first: a kill or a full disk part way left a partial file there (an interrupted `VACUUM INTO` leaves its file at 0
/// bytes, checked with Python's sqlite3 on 7 December 2026), and going back renamed the real database aside and put
/// that file in its place. The partial file is stood in for by cutting the finished copy short (a kill inside `VACUUM
/// INTO` can't be timed from a test): a third of it, and nothing at all.
#[test]
fn a_merge_copy_cut_short_is_never_put_back_over_the_database() {
    let mut wrong = Vec::new();
    for keep in [3, 0] {
        let setup = Setup::new(&format!("partial-copy-{keep}"));
        let mut world = Fake::new(&setup.root);
        with_data_of_its_own(&setup);
        world.die_at = Some("set-aside".into());
        assert!(matches!(takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)), Err(Stopped::Died(_))));
        let journal = handover::read_journal(&setup.data()).unwrap();
        let copy = PathBuf::from(journal["set_aside"].as_str().unwrap());
        let whole = std::fs::read(&copy).unwrap();
        let left: Vec<String> = std::fs::read_dir(setup.data().root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!left.iter().any(|name| name.ends_with(".making")), "made whole, then named: {left:?}");
        let cut = whole.len().checked_div(keep).unwrap_or(0);
        std::fs::write(&copy, &whole[..cut]).unwrap();
        takeover::undo(&setup.data(), &mut world).unwrap();
        let readable = Connection::open_with_flags(setup.data().database(), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|conn| conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)));
        match readable.as_deref() {
            Ok("ok") if players(&setup) == ["Zed"] => {}
            Ok("ok") => wrong.push(format!("copy cut to {cut} bytes: the database put back opens empty (its own is in a merge-undone file)")),
            other => wrong.push(format!("copy cut to {cut} bytes: the database put back doesn't open: {other:?}")),
        }
        assert!(world.said.iter().any(|line| line.starts_with("Couldn't put back the copy of this Huragok's database kept before the merge")), "said: {:#?}", world.said);
        assert!(copy.exists(), "the copy is left where it is, never deleted");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// F7: killed after the export was renamed into the database's place but before the journal said so (between that
/// rename and `record.database = true`: `Store::open`, the whole export's integrity check, the meta writes), then
/// undone: the set-aside database went back only into an empty place, so this Huragok's own stayed aside and Python's
/// export stayed in its place, unmarked. Stood in for by killing at `set-aside` and doing the rename the step does next.
#[test]
fn undone_after_the_export_was_put_in_place_this_huragoks_own_database_comes_back() {
    let setup = Setup::new("export-in-place");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    world.die_at = Some("set-aside".into());
    assert!(matches!(takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::SetAside)), Err(Stopped::Died(_))));
    let staged = setup.data().root().join(takeover::STAGING).join("huragok.db");
    drop(db::Db::open(&staged).unwrap());
    std::fs::rename(&staged, setup.data().database()).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert_eq!(players(&setup), ["Zed"], "this Huragok's own database is back in place");
    let kept: Vec<String> = std::fs::read_dir(setup.data().root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(kept.iter().any(|name| name.starts_with("huragok.db.python-export-")), "the export is kept beside it, never deleted: {kept:?}");
    assert!(world.said.iter().any(|line| line.starts_with("The Python Huragok's export, put in this Huragok's database's place, is kept as")), "{:#?}", world.said);

    // With no database of its own before: none again, as before the takeover. Left in place, unmarked, the export was
    // taken for data of this Huragok's own by the next takeover, which asked to merge it (its visits counted twice)
    let setup = Setup::new("export-in-place-fresh");
    let mut world = Fake::new(&setup.root);
    world.die_at = Some("exported".into());
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Died(_))));
    let staged = setup.data().root().join(takeover::STAGING).join("huragok.db");
    drop(db::Db::open(&staged).unwrap());
    std::fs::rename(&staged, setup.data().database()).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert!(!setup.data().database().exists(), "no database, as before the takeover");
    let kept: Vec<String> = std::fs::read_dir(setup.data().root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(kept.iter().any(|name| name.starts_with("huragok.db.python-export-")), "the export is kept beside it, never deleted: {kept:?}");
    world.now += 3600;
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert_eq!(plan.asks, None, "nothing of its own to ask about: {:#?}", plan.notes);
}

/// F6 (decided 2026-12-22): a merged takeover, undone, then taken over again: the database handed back
/// holds this Huragok's own data merged with Python's, yet any handed-back database was taken for "an earlier export"
/// and set aside without asking, this Huragok's ranks, settings and Discord setup dropping out of the running database
/// unsaid. Asked, as D49 says; one a set-aside takeover handed back is still set aside without asking.
#[test]
fn a_merged_takeover_undone_then_taken_over_again_asks_again() {
    let setup = Setup::new("merge-again");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::Merge)).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    assert!(players(&setup).contains(&"Zed".to_string()), "this Huragok's own player is in the database handed back");
    world.now += 3600;
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.asks.as_deref().is_some_and(|asks| asks.contains("--merge") && asks.contains("--set-aside")), "asked (D49): {:#?}", plan);
    // A set-aside takeover's, handed back, is the earlier export it was: set aside without asking
    let setup = Setup::new("set-aside-again");
    let mut world = Fake::new(&setup.root);
    with_data_of_its_own(&setup);
    takeover::take_over_with(&setup.data(), Some(&setup.python()), &mut world, Some(Choice::SetAside)).unwrap();
    takeover::undo(&setup.data(), &mut world).unwrap();
    world.now += 3600;
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert_eq!(plan.asks, None, "{:#?}", plan.notes);
}

/// Decided 2026-12-22 on the audit of 7 December 2026's call 20: faculty from the Python Huragok come in
/// with no second question (an import asks one, D24; the takeover is the host's own doing), but the look (`--check`,
/// the window's offer) names them first, from its hourly copy when it has one, and the takeover again from its export.
#[test]
fn the_faculty_coming_in_are_named_before_and_as_the_takeover_runs() {
    let setup = Setup::new("faculty");
    let mut world = Fake::new(&setup.root);
    let python = Python::open(&setup.python()).unwrap();
    // No hourly copy: said that they're named as the export is made
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.notes.iter().any(|note| note.contains("no second question") && note.ends_with("they're named as its export is made")), "{:#?}", plan.notes);
    // Its hourly copy (the fixture: Alice is faculty): named
    world.export(&python, &setup.python().join("records").join("for-rust").join("huragok.db")).unwrap();
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.notes.iter().any(|note| note.contains("no second question") && note.contains("Alice aaaaaaaa (faculty)")), "{:#?}", plan.notes);
    assert!(!plan.notes.iter().any(|note| note.contains("Bob") || note.contains("Erin")), "only faculty and the host: {:#?}", plan.notes);
    // The takeover names them again from its own export, and gives them
    takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert!(world.said.iter().any(|line| line.starts_with("Faculty and the host come in") && line.ends_with("Alice aaaaaaaa (faculty)")), "{:#?}", world.said);
}

/// F1: the first start's takeover (`huragok/src/setup.rs` `first_launch`) looks at the offer before `setup::install`
/// runs, so it asks nothing and the host's answer is a plain "Take over"; `install` then always writes the servers
/// folder into the new database, and the takeover found "a database of its own (1 setting)" and refused without the
/// merge-or-set-aside answer it never asked for. The terminal's way (install, then `huragok takeover`) was asked about
/// that one setting too.
#[test]
fn the_first_starts_takeover_goes_ahead_after_install_wrote_its_servers_folder() {
    let setup = Setup::new("first-start");
    let mut world = Fake::new(&setup.root);
    // What the window looked at as it offered: nothing to ask
    let offered = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert_eq!(offered.asks, None);
    // What `setup::install` then writes, as the first start runs it before the takeover
    std::fs::create_dir_all(setup.data().root()).unwrap();
    let mut store = service::store::Store::open(&setup.data(), false).unwrap();
    install::setup::set_servers_setting(&mut store, &setup.root.join("servers"));
    drop(store);
    assert_eq!(takeover::look(&setup.data(), &setup.python(), &mut world).unwrap().asks, None, "its servers folder alone is nothing of its own");
    // The host's answer to that offer: Take over
    match takeover::take_over_answered(&setup.data(), Some(&setup.python()), &mut world, takeover::Answers::default()) {
        Ok(record) => assert_eq!(record.state, "done"),
        Err(why) => panic!("the first start's takeover is refused: {why}"),
    }
    // A setting of its own besides it is still asked about (D49)
    let other = Setup::new("first-start-and-a-setting");
    let mut world = Fake::new(&other.root);
    std::fs::create_dir_all(other.data().root()).unwrap();
    let mut store = service::store::Store::open(&other.data(), false).unwrap();
    install::setup::set_servers_setting(&mut store, &other.root.join("servers"));
    store.set_setting("", "watchdog.memory_mb", "9999", 5);
    drop(store);
    let question = takeover::look(&other.data(), &other.python(), &mut world).unwrap().asks.expect("asked");
    assert!(question.contains("(1 setting)"), "{question}");
}

/// F8 (Linux and macOS): the export Python writes for the takeover (the bot's token and the stand-in key in it, D15)
/// goes into `<data>/takeover/`, but a data folder the takeover made was made by the journal's write with the umask's
/// mode (0755), and nothing made it the host's alone until the database step opened the database: the export, and
/// Python's `.partial` while it's written, were readable by other accounts meanwhile, for good if killed there.
#[cfg(unix)]
#[test]
fn the_takeovers_export_lands_in_a_data_folder_only_this_user_reads() {
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new("private");
    let mut world = Fake::new(&setup.root);
    world.die_at = Some("exported".into());
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Died(_))));
    let mode = std::fs::metadata(setup.data().root()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700, "the data folder holding the export with the bot's token is {mode:o}");
}

/// H3 (Windows): the same data folder, its access list this user's and SYSTEM's alone, nothing inherited from the folder
/// it's in (a drive's root lets every account in), before Python writes the export into it.
#[cfg(windows)]
#[test]
fn on_windows_the_takeovers_export_lands_in_a_data_folder_only_this_user_reads() {
    let setup = Setup::new("private-acl");
    let mut world = Fake::new(&setup.root);
    world.die_at = Some("exported".into());
    assert!(matches!(takeover::take_over(&setup.data(), Some(&setup.python()), &mut world), Err(Stopped::Died(_))));
    let said = String::from_utf8_lossy(&std::process::Command::new("icacls").arg(setup.data().root()).output().unwrap().stdout).into_owned();
    assert!(!said.contains("(I)") && said.contains("NT AUTHORITY\\SYSTEM:(OI)(CI)(F)"), "{said}");
}

// ---- Taken over in place (decided 2026-12-22) ------------------------------------------------------------------------
//
/// A server folder without its own program (the Python Huragok running it with its `[process] command`, or its one copy
/// at its top) is said before the takeover: picked up while it runs, it can't be started again until the program is
/// there (the switch's rehearsal, 2026-12-23: the refusal came only as a restart was asked for).
#[test]
fn servers_without_their_own_program_are_said_before_the_takeover() {
    let setup = Setup::new("no-program");
    let data = setup.data();
    let mut world = Fake::new(&setup.root);
    let program = service::folders::program_name();
    let note = |world: &mut Fake| {
        let plan = takeover::look(&data, &setup.python(), world).unwrap();
        plan.notes.iter().find(|note| note.contains("no server program")).cloned()
    };
    let said = note(&mut world).expect("said");
    assert!(said.starts_with("1 of its 1 servers has no server program in its own folder (Alpha)") && said.ends_with(&format!("until {program} is there")), "{said}");
    assert!(!said.contains("runs them with"), "the Python Huragok's own way, when it has one, only: {said}");
    // Its own way named: its [process] command, or the one copy at its top
    let settings = setup.python().join("settings.toml");
    let mut text = std::fs::read_to_string(&settings).unwrap();
    text.push_str("[process]\ncommand = [\"D:/PR/project-reclaimer-dedicated-v0.10.12.exe\", \"dedicated\", \"run\", \"--config\", \"{config}\"]\n");
    std::fs::write(&settings, &text).unwrap();
    assert!(note(&mut world).unwrap().contains("(the Python Huragok runs them with its [process] command in settings.toml (starting with D:/PR/"));
    std::fs::write(&settings, text.split("[process]").next().unwrap()).unwrap();
    std::fs::write(setup.python().join(program), b"the program").unwrap();
    assert!(note(&mut world).unwrap().contains("with the copy of the program in its own folder ("));
    // With its own program in its folder: nothing to say
    std::fs::write(setup.root.join("servers").join("Alpha").join(program), b"the program").unwrap();
    assert_eq!(note(&mut world), None);
}

/// The look says how the Python Huragok runs its servers and how it updates itself, read only, with a plain warning
/// when its betas are on: its settings come over as they are, so `beta` left on came over as `updates.beta` on (the
/// switch's rehearsal, 2026-12-23).
#[test]
fn the_look_says_how_it_runs_its_servers_and_its_own_updates_warning_of_betas_left_on() {
    let setup = Setup::new("updates-said");
    let data = setup.data();
    let mut world = Fake::new(&setup.root);
    let settings = setup.python().join("settings.toml");
    let notes = |world: &mut Fake| takeover::look(&data, &setup.python(), world).unwrap().notes;
    let before = std::fs::read_to_string(&settings).unwrap();
    let said = notes(&mut world);
    assert!(said.iter().any(|note| note == "it runs each server with the program in that server's own folder, as this Huragok does"), "{said:#?}");
    assert!(said.iter().any(|note| note == "its own updates, in its settings.toml's [updates]: beta not set, auto_update not set"), "{said:#?}");
    // Betas on: said plainly, with what to do before the switch
    std::fs::write(&settings, format!("{before}\n[updates]\ncheck = false\nauto_update = false\nbeta = true\n")).unwrap();
    let said = notes(&mut world);
    let updates = said.iter().find(|note| note.starts_with("its own updates")).unwrap();
    assert_eq!(updates, "its own updates, in its settings.toml's [updates]: beta on, auto_update off. Turn beta off before the switch, or the Rust Huragok takes its betas too");
    std::fs::write(&settings, format!("{before}\n[process]\ncommand = [\"D:/PR/project-reclaimer-dedicated-v0.10.12.exe\"]\n[updates]\nauto_update = true\nbeta = false\n")).unwrap();
    let said = notes(&mut world);
    assert!(said.iter().any(|note| note == "its own updates, in its settings.toml's [updates]: beta off, auto_update on"), "{said:#?}");
    assert!(said.iter().any(|note| note.starts_with("it runs its servers with its [process] command in settings.toml (starting with D:/PR/")), "{said:#?}");
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), format!("{before}\n[process]\ncommand = [\"D:/PR/project-reclaimer-dedicated-v0.10.12.exe\"]\n[updates]\nauto_update = true\nbeta = false\n"), "only read");
}

/// `huragok install --portable --folder <the Python folder>` makes a database seconds before its takeover: holding
/// nothing but the servers folder it wrote, it's replaced quietly, never set aside as if it held data, with 0-byte
/// `-shm` and `-wal` beside it (the switch's rehearsal, 2026-12-23). One with anything more in it is set aside as ever.
#[test]
fn a_database_just_made_by_the_install_is_replaced_quietly_and_one_with_anything_in_it_set_aside() {
    let made = |setup: &Setup| {
        let data = setup.data();
        std::fs::create_dir_all(data.root()).unwrap();
        let mut store = service::store::Store::open(&data, false).unwrap();
        store.set_setting("", "servers_folder", &serde_json::json!(setup.root.join("servers").display().to_string()).to_string(), 1);
    };
    let files = |setup: &Setup| -> Vec<String> {
        std::fs::read_dir(setup.data().root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    };
    let setup = Setup::new("just-made");
    let mut world = Fake::new(&setup.root);
    made(&setup);
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.asks.is_none() && !plan.notes.iter().any(|note| note.contains("set aside")), "nothing to ask or say: {:#?}", plan.notes);
    let record = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    assert_eq!((record.state.as_str(), record.set_aside.as_ref()), ("done", None));
    assert!(setup.meta("exported_from").is_some(), "the export is the database");
    let left = files(&setup);
    assert!(!left.iter().any(|name| name.starts_with("huragok.db.before-takeover-")), "nothing set aside, no -shm or -wal of it: {left:?}");
    assert!(!world.said.iter().any(|line| line.contains("set aside")), "{:#?}", world.said);

    // Anything more in it (a line of its history): set aside as ever, said, never deleted
    let setup = Setup::new("just-made-used");
    let mut world = Fake::new(&setup.root);
    made(&setup);
    let db = db::Db::open(&setup.data().database()).unwrap();
    db.conn().execute("INSERT INTO events (time, part, level, kind, text) VALUES (5, 'HRGK', 'info', 'service.start', 'Huragok started')", []).unwrap();
    drop(db);
    let plan = takeover::look(&setup.data(), &setup.python(), &mut world).unwrap();
    assert!(plan.notes.iter().any(|note| note.contains("is set aside beside it as it is, never deleted")), "{:#?}", plan.notes);
    let record = takeover::take_over(&setup.data(), Some(&setup.python()), &mut world).unwrap();
    let aside = record.set_aside.expect("set aside");
    assert!(aside.exists(), "{}", aside.display());
    assert!(world.said.iter().any(|line| line.starts_with("This Huragok's own database is set aside as")), "{:#?}", world.said);
}

// The install pointed at an old Huragok folder builds a portable install there by itself and takes over from it, the
// Python files archived to be deleted by hand later: a portable Rust Huragok made
// in the Python Huragok's own folder, its servers in the folder's own SERVERS (the live installs' layout), the Python
// files archived in the folder as the takeover's last step, and going back moving them all back.

/// A Python folder holding its own servers (`SERVERS`, as the live installs have them) and a portable Rust Huragok made
/// in it (its program and its data folder, `huragok-data`).
fn in_place(name: &str) -> (Setup, DataFolder) {
    let setup = Setup::new(name);
    let python = setup.python();
    std::fs::create_dir_all(python.join("SERVERS").join("Alpha")).unwrap();
    std::fs::write(python.join("SERVERS").join("Alpha").join("dedicated.toml"), "[[server]]\nname = \"Alpha\"\nport = 46601\n").unwrap();
    std::fs::write(python.join("settings.toml"), "backend = \"process\"\n").unwrap();
    std::fs::write(python.join(install::layout::program_name(System::this())), b"the Rust Huragok").unwrap();
    // Python's record of the server it started, its console in its logs folder, as 0.7 writes it
    std::fs::write(
        python.join("records").join("running-servers.json"),
        format!(r#"{{"Alpha": {{"pid": {SERVER_PID}, "create_time": {SERVER_STARTED}, "console": "logs/console-alpha.log"}}}}"#),
    )
    .unwrap();
    std::fs::write(python.join("logs").join("console-alpha.log"), "Alpha's console\n").unwrap();
    let data = DataFolder::new(&python.join("huragok-data"));
    (setup, data)
}

/// The Python Huragok's own files in its folder, by path, with their bytes: never this Huragok's (its program, its
/// data folder), the archive, or the marker.
fn python_files(setup: &Setup) -> BTreeMap<PathBuf, Vec<u8>> {
    let program = install::layout::program_name(System::this());
    without_marker(setup.snapshot())
        .into_iter()
        .filter(|(path, _)| {
            let first = path.components().next().map(|part| part.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            first != "huragok-data" && first != program && !first.starts_with("python-archive-")
        })
        .collect()
}

/// The archive's name for this world's day.
fn archive_of(setup: &Setup) -> PathBuf {
    setup.python().join(format!("python-archive-{}", jiff::Timestamp::from_second(NOW).unwrap().strftime("%Y-%m-%d")))
}

/// Taken over in place: the Python files in the archive, only the servers, this Huragok's own files and `kept` (the
/// folders the servers Python started still write their console into, and its record of them) left beside it.
fn archived_in_place(setup: &Setup, data: &DataFolder, before: &BTreeMap<PathBuf, Vec<u8>>, kept: &[&str]) {
    let archive = archive_of(setup);
    let program = install::layout::program_name(System::this());
    let mut left: Vec<String> = std::fs::read_dir(setup.python()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    let mut wanted = vec!["SERVERS".to_string(), "huragok-data".to_string(), program.to_string(), archive.file_name().unwrap().to_string_lossy().into_owned()];
    wanted.extend(kept.iter().map(|name| name.to_string()));
    wanted.sort();
    assert_eq!(left, wanted, "only the servers, this Huragok's own files and what the servers still write into stay");
    for (path, bytes) in before {
        if path.starts_with("SERVERS") || kept.iter().any(|name| path.starts_with(name)) {
            if !path.starts_with("records") {
                assert_eq!(&std::fs::read(setup.python().join(path)).unwrap(), bytes, "where it was: {}", path.display());
            }
        } else {
            assert_eq!(&std::fs::read(archive.join(path)).unwrap(), bytes, "moved whole, nothing deleted: {}", path.display());
        }
    }
    let note = std::fs::read_to_string(archive.join("ARCHIVED-BY-HURAGOK.txt")).unwrap();
    assert!(note.contains("Delete this folder by hand") && note.contains("huragok takeover --undo"), "{note}");
    let conn = Connection::open_with_flags(data.database(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let from: String = conn.query_row("SELECT value FROM meta WHERE key = 'took_over_from'", [], |r| r.get(0)).unwrap();
    assert!(from.contains("\"in_place\":true"), "Clean up has nothing left to archive but what's left for now: {from}");
    let from: serde_json::Value = serde_json::from_str(&from).unwrap();
    let mut said_left: Vec<String> = from["left"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_string()).collect();
    said_left.sort();
    let mut kept_sorted: Vec<String> = kept.iter().map(|name| name.to_string()).collect();
    kept_sorted.sort();
    assert_eq!(said_left, kept_sorted, "Clean up's list of what's left for now");
    assert_eq!(from["archive"].as_str().map(PathBuf::from), Some(archive.clone()));
    let record: Record = serde_json::from_str(&conn.query_row::<String, _, _>("SELECT value FROM meta WHERE key = 'takeover'", [], |r| r.get(0)).unwrap()).unwrap();
    assert_eq!((record.state.as_str(), record.archived, record.archive.as_deref()), ("done", true, Some(archive.as_path())));
    let servers: String = conn.query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |r| r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<String>(&servers).unwrap(), "SERVERS", "its servers folder used where it is, named inside the portable folder");
}

#[test]
fn taken_over_in_its_own_folder_the_python_files_are_archived_there_and_going_back_moves_them_back() {
    let (setup, data) = in_place("in-place");
    let mut world = Fake::new(&setup.root);
    let item = setup.add_item(&world);
    let item_bytes = std::fs::read(&item).unwrap();
    let before = python_files(&setup);
    // --check says it, and changes nothing
    let plan = takeover::look(&data, &setup.python(), &mut world).unwrap();
    assert_eq!(plan.refused, None, "{plan:?}");
    assert!(plan.steps.iter().any(|step| step.contains("archive the Python files in it") && step.contains("python-archive-")), "{:#?}", plan.steps);
    assert_eq!(python_files(&setup), before);
    let record = takeover::take_over(&data, Some(&setup.python()), &mut world).unwrap();
    assert_eq!(record.state, "done");
    // Alpha, which the Python Huragok started, still writes its console into its logs, which this Huragok reads until
    // it next starts: logs and Python's record of it stay in place for now, said
    archived_in_place(&setup, &data, &before, &["records", "logs"]);
    assert!(world.said.iter().any(|line| line.starts_with("Archived the Python Huragok's files in")), "{:#?}", world.said);
    assert!(world.said.iter().any(|line| line.starts_with("Left in place for now: records, logs")), "{:#?}", world.said);
    assert!(world.rust && world.alive.contains(&SERVER_PID), "the servers picked up, running where they are");
    // Looked at again: taken over already, in place
    let again = takeover::look(&data, &setup.python(), &mut world).unwrap();
    assert!(again.done.is_some() && again.steps[0].contains("in its own folder"), "{again:?}");
    // Going back: every file moved back where it was, byte for byte, and the Python Huragok runs again
    let record = takeover::undo(&data, &mut world).unwrap();
    assert_eq!(record.state, "handed_back");
    assert_eq!(python_files(&setup), before, "the Python Huragok is whole again");
    assert!(!archive_of(&setup).exists(), "the archive is gone once empty");
    assert!(world.said.iter().any(|line| line.starts_with("This Huragok's own files stay in") && line.contains("huragok uninstall")), "said what stays: {:#?}", world.said);
    assert!(world.python.is_some() && !handover::marker(&setup.python()).exists());
    assert_eq!(std::fs::read(&item).unwrap(), item_bytes, "its start-at-login item back");
    no_secret(&setup, &world);
}

#[test]
fn taken_over_in_place_and_killed_at_every_point_a_second_run_finishes_it_and_undo_puts_it_all_back() {
    // (No database of its own here: nothing to set aside)
    for point in POINTS.iter().copied().filter(|point| *point != "set-aside").chain(["archive-moved", "archived"]) {
        for undo in [false, true] {
            let (setup, data) = in_place(&format!("in-place-{point}-{undo}"));
            let mut world = Fake::new(&setup.root);
            setup.add_item(&world);
            let before = python_files(&setup);
            world.die_at = Some(point.to_string());
            match takeover::take_over(&data, Some(&setup.python()), &mut world) {
                Err(Stopped::Died(at)) => assert_eq!(at, point),
                other => panic!("{point}: {other:?}"),
            }
            if undo {
                let record = takeover::undo(&data, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
                assert_eq!(record.state, "handed_back", "{point}");
                assert_eq!(python_files(&setup), before, "{point}: the Python Huragok is whole again");
                assert!(!archive_of(&setup).exists(), "{point}");
                assert!(world.python.is_some(), "{point}: it runs again");
            } else {
                let record = takeover::take_over(&data, None, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
                assert_eq!(record.state, "done", "{point}");
                archived_in_place(&setup, &data, &before, &["records", "logs"]);
            }
        }
    }
}

/// With no server the Python Huragok started still running, everything of the Python version is archived.
#[test]
fn taken_over_in_place_with_none_of_its_servers_running_everything_is_archived() {
    let (setup, data) = in_place("in-place-none-running");
    let mut world = Fake::new(&setup.root);
    world.alive.remove(&SERVER_PID);
    let before = python_files(&setup);
    takeover::take_over(&data, Some(&setup.python()), &mut world).unwrap();
    archived_in_place(&setup, &data, &before, &[]);
    assert!(!world.said.iter().any(|line| line.starts_with("Left in place for now")), "{:#?}", world.said);
}

/// What the servers use in the Python folder (the Python version's own layout: its game files beside SERVERS, a ban
/// list shared at its top with the program's lock) stays where it is, said, and going back finds it there. The switch's
/// rehearsal (2026-12-23) archived the shared `bans.json` from under a running server, which wrote a new one holding none
/// of its bans, and going back then stopped on it; on Linux and macOS `game` would have gone too.
#[test]
fn taken_over_in_place_what_its_servers_use_there_stays_where_it_is_and_going_back_finds_it() {
    let (setup, data) = in_place("in-place-used");
    let python = setup.python();
    std::fs::write(
        python.join("SERVERS").join("Alpha").join("dedicated.toml"),
        "game = \"../../game\"\nbans = \"../../bans.json\"\n[[server]]\nname = \"Alpha\"\nport = 46601\n",
    )
    .unwrap();
    std::fs::create_dir_all(python.join("game").join("halo3")).unwrap();
    std::fs::write(python.join("game").join("halo3").join("halo3.dll"), b"the game").unwrap();
    std::fs::write(python.join("bans.json"), b"{\"players\": [\"one\"]}").unwrap();
    std::fs::write(python.join("bans.json.lock"), b"").unwrap();
    let mut world = Fake::new(&setup.root);
    let before = python_files(&setup);
    let plan = takeover::look(&data, &python, &mut world).unwrap();
    assert!(plan.steps.iter().any(|step| step.contains("what its servers use there (bans.json, bans.json.lock, game)")), "{:#?}", plan.steps);
    takeover::take_over(&data, Some(&python), &mut world).unwrap();
    let archive = archive_of(&setup);
    for name in ["game", "bans.json", "bans.json.lock"] {
        assert!(python.join(name).exists() && !archive.join(name).exists(), "{name} stays where the server finds it");
    }
    assert!(archive.join("settings.toml").is_file() && archive.join("engine").is_dir(), "the rest is archived");
    assert!(world.said.iter().any(|line| line == "Left where they are, as its servers use them: bans.json, bans.json.lock, game"), "{:#?}", world.said);
    let note = std::fs::read_to_string(archive.join("ARCHIVED-BY-HURAGOK.txt")).unwrap();
    assert!(note.contains("What the servers use there (bans.json, bans.json.lock, game) stayed with them"), "{note}");
    // The server writes its ban list meanwhile, as a running one does: going back finds it there, as it left it
    std::fs::write(python.join("bans.json"), b"{\"players\": [\"one\", \"two\"]}").unwrap();
    let record = takeover::undo(&data, &mut world).unwrap();
    assert_eq!(record.state, "handed_back");
    let mut wanted = before;
    wanted.insert(PathBuf::from("bans.json"), b"{\"players\": [\"one\", \"two\"]}".to_vec());
    assert_eq!(python_files(&setup), wanted, "the Python Huragok is whole again, its ban list as its server left it");
    assert!(!archive.exists());
}

/// A takeover in place makes a portable Huragok of the Python Huragok's folder, its servers the folder's own `SERVERS`:
/// carried to another drive or computer (the folder moved, nothing left where it was), it finds its servers where they
/// came with it, as the guide says a portable folder does. The servers folder was named by its whole path, the old
/// place (found 24 December 2026, after the hands-on takeover test).
#[test]
fn taken_over_in_place_the_folder_carried_elsewhere_finds_its_servers_there() {
    let (setup, data) = in_place("in-place-carried");
    let mut world = Fake::new(&setup.root);
    takeover::take_over(&data, Some(&setup.python()), &mut world).unwrap();
    assert_eq!(
        install::setup::servers_setting_as_it_is(&data).unwrap().map(|folder| service::places::plain(&folder)),
        Some(setup.python().join("SERVERS")),
        "where it was taken over"
    );
    drop(world);
    // Carried: the whole folder elsewhere, nothing left where it was
    let carried = setup.root.join("carried").join("Huragok here now");
    std::fs::create_dir_all(carried.parent().unwrap()).unwrap();
    std::fs::rename(setup.python(), &carried).unwrap();
    let data = DataFolder::new(&carried.join("huragok-data"));
    let found = install::setup::servers_setting_as_it_is(&data).unwrap().expect("a servers folder named");
    assert_eq!(service::places::plain(&found), service::places::plain(&carried.join("SERVERS")), "its servers where they came with it");
    assert!(found.join("Alpha").join("dedicated.toml").is_file());
    // As the service reads it at its start
    let store = service::store::Store::open(&data, false).unwrap();
    let settings = service::settings::Settings::from_rows(&store.settings(service::settings::HURAGOK));
    let setting = settings.servers_folder.expect("named");
    assert_eq!(service::places::servers_of(data.root(), &setting), service::places::plain(&carried.join("SERVERS")));
    drop(store);
    // The takeover's own record still names the Python folder where it was (as built: a question for the host): going
    // back from here is refused, and nothing changes, the Python files still in the archive that came with the folder
    let archive = carried.join(archive_of(&setup).file_name().unwrap());
    let in_archive = std::fs::read_dir(&archive).unwrap().count();
    let mut world = Fake::new(&setup.root);
    match takeover::undo(&data, &mut world) {
        Err(Stopped::Refused(why)) => assert!(why.contains("the Python Huragok can't be given the servers back"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(&archive).unwrap().count(), in_archive, "the archive as it was");
    assert!(!setup.python().exists(), "nothing made where it was");
}

/// Going back from a takeover in place, killed at every point: a second run finishes it, the files all back.
#[test]
fn going_back_from_in_place_killed_at_every_point_is_finished_by_a_second_run() {
    for point in UNDO_POINTS.iter().copied().chain(["unarchived", "undo-started"]) {
        let (setup, data) = in_place(&format!("in-place-back-{point}"));
        let mut world = Fake::new(&setup.root);
        let before = python_files(&setup);
        takeover::take_over(&data, Some(&setup.python()), &mut world).unwrap();
        world.die_at = Some(point.to_string());
        assert!(matches!(takeover::undo(&data, &mut world), Err(Stopped::Died(_))), "{point}");
        let record = takeover::undo(&data, &mut world).unwrap_or_else(|why| panic!("{point}: {why}"));
        assert_eq!(record.state, "handed_back", "{point}");
        assert_eq!(python_files(&setup), before, "{point}: the Python Huragok is whole again");
        assert!(!archive_of(&setup).exists(), "{point}");
    }
}
