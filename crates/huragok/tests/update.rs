//! Updates end to end (D25), as a host's portable Huragok has them: the program copied into a folder of its own with
//! its data beside it, a fake GitHub on this computer (`updates::fake`, named in `HURAGOK_TEST_GITHUB`: no test asks
//! the real one), the stand-in as each server's program. Every wait is on a condition, looked at every 100 ms up to a
//! generous limit; never a fixed sleep.
//!
//! - `huragok update` installs a new version that dies at once: it's put back within 2 minutes, the previous version
//!   started again and saying why, and the server kept running throughout. One that had raised the database's schema
//!   past this one's before it died is put back with the copy kept before its migration (05 rule 9).
//! - A Project Reclaimer release restarts a self-updating server (its players told why), and a mod update its map holds
//!   up restarts its game alone, over its console.
//! - A held mod update on a content folder three servers share (D48): the one that played the mod's map besides the
//!   holder stops after its own game, checked and saved first (D41), and is held down; then the holder's game restarts;
//!   once the update is in, the one held down starts again. The one that never played it is never touched.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use db::Db;
use serde_json::Value;
use updates::fake::GitHub;
use updates::unpack::make;
use updates::{System, Target};

const PATIENCE: Duration = Duration::from_secs(150);

fn stand_in() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok-stand-in"))
}

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199); never the same one twice in this
/// process (the tests run side by side, and a port free now may be the other test's server's a moment later).
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let start = 46900 + (std::process::id() % 90) as u16;
    for _ in 0..90u16 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 46900 + (start - 46900 + step * 7) % 90;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 46900-46989");
}

/// A portable Huragok of its own: `prog/huragok(.exe)` with `prog/huragok-data` beside it, and a servers folder.
struct Portable {
    root: PathBuf,
    github: GitHub,
    seen: Vec<process::Process>,
}

impl Portable {
    fn new(test: &str) -> Portable {
        let root = std::env::temp_dir().join("huragok-e2e-update").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("prog").join("huragok-data")).unwrap();
        std::fs::create_dir_all(root.join("servers")).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_huragok"), root.join("prog").join(program_name())).unwrap();
        Portable { root, github: GitHub::start(), seen: Vec::new() }
    }

    fn program(&self) -> PathBuf {
        self.root.join("prog").join(program_name())
    }

    fn data(&self) -> PathBuf {
        self.root.join("prog").join("huragok-data")
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.root.join("servers").join(name)
    }

    /// A server folder with the stand-in as its program and a console; `top` goes at the top of its file.
    fn add_server(&self, name: &str, top: &str) {
        let port = free_port();
        let folder = self.folder(name);
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(stand_in(), folder.join(program)).unwrap();
        std::fs::write(folder.join("fake_rcon"), format!("{port} e2e-password-2")).unwrap();
        let toml = format!(
            "{top}[rcon]\npassword = \"e2e-password-2\"\naddress = \"127.0.0.1\"\n\n[master]\nenabled = false\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"
        );
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    /// A command of the portable program's, as a host types it.
    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(self.program());
        command
            .args(args)
            .arg("--servers")
            .arg(self.root.join("servers"))
            .env("HURAGOK_TEST_GITHUB", &self.github.base)
            .env("HURAGOK_TEST_LOOK_SECONDS", "1")
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "900")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.spawn().expect("huragok runs").wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success(), "huragok {args:?} failed ({}): {said}", output.status);
        said
    }

    fn status(&mut self) -> Option<Value> {
        let output = self.run(&["status", "--json"]);
        if !output.status.success() {
            return None;
        }
        let reply: Value = serde_json::from_slice(&output.stdout).ok()?;
        let status = reply.get("status")?.clone();
        let pids = std::iter::once(status.get("pid").and_then(Value::as_u64)).chain(status["rows"].as_array().into_iter().flatten().map(|row| row.get("pid").and_then(Value::as_u64)));
        for pid in pids.flatten() {
            let pid = pid as u32;
            if !self.seen.iter().any(|known| known.pid == pid)
                && let Some(process) = process::ProcessTable::of(&[pid]).process(pid)
            {
                self.seen.push(process);
            }
        }
        Some(status)
    }

    /// Waits for `done`, at most [`PATIENCE`]; past it, fails with the last of what Huragok said (a drain test on GitHub's
    /// Windows builder, 26 December 2026, waited out its time with nothing to go on).
    fn wait(&mut self, what: &str, done: impl Fn(&mut Portable) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            if Instant::now() >= deadline {
                let said = self.events_by_server();
                let last = said[said.len().saturating_sub(40)..].join("\n");
                panic!("waited {} s for {what}; the last of what Huragok said:\n{last}", PATIENCE.as_secs());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn row(&mut self, name: &str) -> Option<Value> {
        self.status()?["rows"].as_array()?.iter().find(|row| row["name"] == name).cloned()
    }

    fn events(&self, like: &str) -> Vec<String> {
        let Ok(db) = Db::open(&self.data().join("huragok.db")) else { return Vec::new() };
        let Ok(mut statement) = db.conn().prepare("SELECT kind || ': ' || text FROM events WHERE text LIKE ?1 ORDER BY id") else { return Vec::new() };
        statement.query_map([format!("%{like}%")], |row| row.get::<_, String>(0)).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    /// Everything Huragok said, each line with the server it was about (a drain test on GitHub's Linux, 26 December 2026,
    /// failed with its last lines and no names: which server's restart they were wasn't said).
    fn events_by_server(&self) -> Vec<String> {
        let Ok(db) = Db::open(&self.data().join("huragok.db")) else { return Vec::new() };
        let query = "SELECT coalesce('[' || s.name || '] ', '') || e.kind || ': ' || e.text FROM events e LEFT JOIN servers s ON s.id = e.server ORDER BY e.id";
        let Ok(mut statement) = db.conn().prepare(query) else { return Vec::new() };
        statement.query_map([], |row| row.get::<_, String>(0)).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }
}

impl Drop for Portable {
    fn drop(&mut self) {
        if service::lock::held(&service::DataFolder::new(&self.data())) {
            let _ = self.run(&["stop"]);
        }
        for known in self.seen.iter().rev() {
            process::kill_tree(*known);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn program_name() -> &'static str {
    if cfg!(windows) { "huragok.exe" } else { "huragok" }
}

/// This computer's file in a release of a "new version" whose program is `program`'s bytes.
fn release_file(version: &str, program: &Path) -> (String, Vec<u8>) {
    let bytes = std::fs::read(program).unwrap();
    match Target::this().unwrap().system {
        System::Windows => ("huragok.exe".into(), bytes),
        System::Linux => (format!("huragok-{version}-linux-x64.tar.gz"), make::tar_gz(&[("huragok", &bytes)])),
        System::MacOs => (format!("Huragok-{version}-macos-arm64.zip"), make::zip(&[("Huragok.app/Contents/MacOS/huragok", &bytes)])),
    }
}

fn running(row: &Value) -> bool {
    row["phase"] == "running" && row["pid"].is_u64() && row["console"] == "connected"
}

#[test]
fn an_update_that_dies_at_once_is_put_back_and_the_servers_keep_running() {
    let mut huragok = Portable::new("dies");
    huragok.add_server("Alpha", "");
    let original = std::fs::read(huragok.program()).unwrap();
    // The "new version" is the stand-in: started as `huragok service …` it says what it takes and ends at once
    let (name, bytes) = release_file("99.0.0", &stand_in());
    huragok.github.release(updates::github::HURAGOK, "rust-v99.0.0", false, &[(&name, &bytes)]);
    huragok.ok(&["server", "start", "Alpha"]);
    huragok.wait("Alpha up", |h| h.row("Alpha").is_some_and(|row| running(&row)));
    let alpha = huragok.row("Alpha").unwrap()["pid"].as_u64().unwrap();
    let said = huragok.ok(&["update", "--check"]);
    assert!(said.contains("Update available: Huragok 99.0.0"), "{said}");
    let began = Instant::now();
    let said = huragok.ok(&["update"]);
    assert!(said.contains("Installed Huragok 99.0.0"), "{said}");
    // Put back within the limit: the previous version in place and answering again, saying why
    huragok.wait("the previous version back and answering", |h| {
        std::fs::read(h.program()).ok().as_ref() == Some(&original)
            && h.status().is_some_and(|s| s["version"] == env!("CARGO_PKG_VERSION") && s["update"]["failed"].as_str().is_some_and(|f| f.starts_with("99.0.0")))
    });
    assert!(began.elapsed() < updates::watch::UP_WITHIN + Duration::from_secs(30), "put back within the limit: {:?}", began.elapsed());
    let put_back = huragok.events("didn't come up");
    assert!(put_back.iter().any(|line| line.starts_with("update.put_back: Huragok 99.0.0 didn't come up (it ended at once")), "{put_back:?}");
    assert!(!updates::swap::old(&huragok.program()).exists(), "nothing left beside it");
    // The server kept running throughout, and was picked up again
    huragok.wait("Alpha picked up again", |h| h.row("Alpha").is_some_and(|row| running(&row)));
    let now = huragok.row("Alpha").unwrap()["pid"].as_u64();
    assert_eq!(now, Some(alpha), "the same process: never restarted; what was said: {:#?}", huragok.events(""));
    let startup = std::fs::read_to_string(huragok.data().join("startup.log")).unwrap_or_default();
    assert!(startup.contains("starting Huragok 99.0.0"), "{startup}");
}

#[test]
fn an_update_that_raised_the_databases_schema_and_died_is_put_back_with_the_copy_kept_before_it() {
    // 05 rule 9 (Python's rule 5) end to end. The new version raises the schema past this one's as it opens the
    // database, keeping its copy first (`db::Db::open_unfolded`), then doesn't come up. The stand-in can't do that, so
    // both are done here while this Huragok runs, as it would find them. Before the fix, this Huragok, started again,
    // refused its database for good ("from a newer Huragok"), and Huragok stayed down
    let mut huragok = Portable::new("schema");
    huragok.add_server("Alpha", "");
    let original = std::fs::read(huragok.program()).unwrap();
    let (name, bytes) = release_file("99.0.0", &stand_in());
    huragok.github.release(updates::github::HURAGOK, "rust-v99.0.0", false, &[(&name, &bytes)]);
    huragok.ok(&["server", "start", "Alpha"]);
    huragok.wait("Alpha up", |h| h.row("Alpha").is_some_and(|row| running(&row)));
    let alpha = huragok.row("Alpha").unwrap()["pid"].as_u64().unwrap();
    let database = huragok.data().join("huragok.db");
    let future = db::SCHEMA_VERSION + 1;
    {
        let conn = db::rusqlite::Connection::open(&database).unwrap();
        conn.busy_timeout(Duration::from_secs(30)).unwrap();
        conn.set_db_config(db::rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
        conn.execute("VACUUM INTO ?1", [db::copy_before(&database, "99.0.0").to_string_lossy()]).unwrap();
        conn.execute("UPDATE meta SET value = ?1 WHERE key = 'schema_version'", [future.to_string()]).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('tried', 'written by 99.0.0 while it was tried')", []).unwrap();
    }
    let said = huragok.ok(&["update"]);
    assert!(said.contains("Installed Huragok 99.0.0"), "{said}");
    // Put back, on its database as it was before 99.0.0, answering and saying why (or what its startup log says)
    let deadline = Instant::now() + PATIENCE;
    while !(std::fs::read(huragok.program()).ok().as_ref() == Some(&original)
        && huragok.status().is_some_and(|s| s["version"] == env!("CARGO_PKG_VERSION") && s["update"]["failed"].as_str().is_some_and(|f| f.starts_with("99.0.0"))))
    {
        if Instant::now() >= deadline {
            let startup = std::fs::read_to_string(huragok.data().join("startup.log")).unwrap_or_default();
            panic!("waited {} s for the previous version back and answering; its startup log:\n{startup}", PATIENCE.as_secs());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let tried = |path: &Path| {
        let conn = db::rusqlite::Connection::open_with_flags(path, db::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        conn.query_row("SELECT count(*) FROM meta WHERE key = 'tried'", [], |r| r.get::<_, i64>(0)).unwrap()
    };
    assert_eq!((db::schema_of(&database).unwrap(), tried(&database)), (db::SCHEMA_VERSION, 0));
    let aside = huragok.data().join("huragok.db.after-99.0.0");
    assert_eq!((db::schema_of(&aside).unwrap(), tried(&aside)), (future, 1), "what 99.0.0 wrote is kept, set aside");
    let startup = std::fs::read_to_string(huragok.data().join("startup.log")).unwrap_or_default();
    assert!(startup.contains("is the database again, as it was before 99.0.0 started"), "{startup}");
    // The server kept running throughout, and was picked up again
    huragok.wait("Alpha picked up again", |h| h.row("Alpha").is_some_and(|row| running(&row)));
    assert_eq!(huragok.row("Alpha").unwrap()["pid"].as_u64(), Some(alpha), "the same process: never restarted; what was said: {:#?}", huragok.events(""));
}

#[test]
fn a_project_reclaimer_release_restarts_a_self_updating_server_and_a_held_mod_update_its_game() {
    let mut huragok = Portable::new("restarts");
    huragok.add_server("Alpha", "auto_update = true\n\n");
    huragok.github.release(updates::github::RECLAIMER, "v0.10.13", false, &[("project-reclaimer-dedicated-v0.10.13.exe", b"MZ")]);
    huragok.ok(&["server", "start", "Alpha"]);
    huragok.wait("Alpha up", |h| h.row("Alpha").is_some_and(|row| running(&row)));
    // Behind 0.10.13 (the stand-in is 0.10.10) with nobody on: restarted at once, so it installs it as it starts. Known
    // by its second start (by a new process number it was missed when the restart came before the first was read)
    huragok.wait("Alpha restarted for the release", |h| {
        h.events("booting -> running").len() >= 2 && h.row("Alpha").is_some_and(|row| running(&row) && row["phase"] == "running")
    });
    let said = huragok.events("a Project Reclaimer update came out");
    assert!(!said.is_empty(), "the restart's reason, as its history and players have it");
    let restarts = huragok.events("Project Reclaimer 0.10.13 is out:");
    assert!(restarts.iter().any(|line| line.starts_with("release.restart:")), "{restarts:?}");
    let second = huragok.row("Alpha").unwrap()["pid"].as_u64().unwrap();
    // Its mod update held by the map in use: its game alone restarts, over its console, its process staying
    let held = "[workshop] 1111111111: installing the update failed (cannot move content/Mods/Workshop/1111111111 aside: Access is denied. (os error 5)); trying again\n";
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", held);
    huragok.wait("its game restarted over its console", |h| {
        let log = std::fs::read_to_string(h.folder("Alpha").join("fake_commands.log")).unwrap_or_default();
        log.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).any(|sent| sent["command"] == "restart")
    });
    assert!(!huragok.events("a mod is updating").is_empty());
    assert_eq!(huragok.row("Alpha").unwrap()["pid"].as_u64(), Some(second), "the game, not the process");
    let waiting = huragok.row("Alpha").unwrap()["raised"].as_array().cloned().unwrap_or_default();
    assert!(waiting.iter().any(|w| w["id"].as_str().is_some_and(|id| id.starts_with("mod-update-waiting"))), "{waiting:?}");
    // Its own updater downloading a release (it stops the game in a few seconds): the players on are told now
    let player = "b".repeat(64);
    let join = serde_json::json!({"event": "join", "number": 4, "name": "Bravo Player", "id": player, "ip": "203.0.113.4"});
    announce(&huragok, "Alpha", &[join]);
    huragok.wait("Bravo on", |h| h.row("Alpha").is_some_and(|row| row["players"] == 1));
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", "[update] downloading Project Reclaimer 0.10.13\n");
    huragok.wait("its players told", |h| {
        let log = std::fs::read_to_string(h.folder("Alpha").join("fake_commands.log")).unwrap_or_default();
        log.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).any(|sent| sent["command"] == "say" && sent["args"].to_string().contains("updating to Project Reclaimer 0.10.13"))
    });
}

/// The commands a server's stand-in received, each as `{"command", "args", "by"}`.
fn sent(huragok: &Portable, name: &str) -> Vec<Value> {
    let log = std::fs::read_to_string(huragok.folder(name).join("fake_commands.log")).unwrap_or_default();
    log.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).collect()
}

/// `state save`, as Huragok sends it (the whole command in one word) or with its argument.
fn is_save(command: &Value) -> bool {
    command["command"] == "state save" || command["command"] == "state" && command["args"][0] == "save"
}

/// Lines for the stand-in's `fake_events`, put there whole once the batch before is taken (it takes the file by
/// renaming it away: lines written into it as it's taken were read half or lost).
fn announce(huragok: &Portable, name: &str, events: &[Value]) {
    let folder = huragok.folder(name);
    let lines: String = events.iter().map(|event| format!("{event}\n")).collect();
    let new = folder.join(format!("fake_events.{}.new", std::process::id()));
    std::fs::write(&new, lines).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while folder.join("fake_events").exists() {
        assert!(std::time::Instant::now() < deadline, "the stand-in never took the events before");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::fs::rename(&new, folder.join("fake_events")).unwrap();
}

/// A game worker starting a new game, then `events` from that game at once: its program's start line (`[server]
/// "<name>" on port <port>: <game> (pid <worker>)`), which the program writes before that worker can say anything,
/// printed first; then the events, which reach Huragok over the console within a moment, before its next look at
/// the console log (once a second). Huragok must take the start in first, so it forgets what the game before had open,
/// never what this one has just played (a drain test on GitHub's Linux, 26 December 2026: Bravo's start line, read
/// after its game on the mod's map, made it forget the map, and the holder's game restarted without stopping Bravo).
fn new_game(huragok: &mut Portable, name: &str, events: &[Value]) {
    let port = huragok.row(name).unwrap()["port"].as_u64().unwrap();
    let folder = huragok.folder(name);
    process::stand_in::hand(&folder, "fake_print", format!("[server] \"{name}\" on port {port}: Slayer on Drain Test Map (pid 2)\n"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while folder.join("fake_print").exists() || folder.join("fake_print.taking").exists() {
        assert!(Instant::now() < deadline, "the stand-in never printed {name}'s start line");
        std::thread::sleep(Duration::from_millis(5));
    }
    announce(huragok, name, events);
}

#[test]
fn a_held_mod_update_on_a_shared_content_folder_stops_only_the_servers_using_it_one_by_one_and_brings_them_back() {
    // D48 end to end: three servers on one content folder, two of them played the mod's map, one never did
    let mut huragok = Portable::new("drain");
    let item = 1111111111u64;
    let content = huragok.root.join("content");
    let workshop = content.join("Mods").join("Workshop").join(item.to_string());
    std::fs::create_dir_all(workshop.join("multiplayer")).unwrap();
    std::fs::write(workshop.join("ModInfo.json"), r#"{"Title": "Drain Test Mod"}"#).unwrap();
    std::fs::write(workshop.join("multiplayer").join("drain_map.json"), r#"{"Title": "Drain Test Map"}"#).unwrap();
    let top = format!("content = '{}'\n\n", content.display());
    for name in ["Alpha", "Bravo", "Charlie"] {
        huragok.add_server(name, &top);
    }
    huragok.ok(&["server", "start", "all"]);
    let mut first = std::collections::HashMap::new();
    for name in ["Alpha", "Bravo", "Charlie"] {
        huragok.wait(&format!("{name} up"), |h| h.row(name).is_some_and(|row| running(&row)));
        first.insert(name, huragok.row(name).unwrap()["pid"].as_u64().unwrap());
    }
    // Alpha (which will hold the download) and Bravo play the mod's map, each in a game a new game worker has just
    // started; Bravo has a player on; Charlie plays Guardian
    let playing = |map: &str| serde_json::json!({"event": "phase", "phase": "playing", "map": map, "mode": "Slayer"});
    let player = serde_json::json!({"event": "join", "number": 1, "name": "Bravo Player", "id": "b".repeat(64), "ip": "203.0.113.4"});
    new_game(&mut huragok, "Alpha", &[playing("Drain Test Map")]);
    new_game(&mut huragok, "Bravo", &[player, playing("Drain Test Map")]);
    announce(&huragok, "Charlie", &[playing("Guardian")]);
    for (name, map) in [("Alpha", "Drain Test Map"), ("Bravo", "Drain Test Map"), ("Charlie", "Guardian")] {
        huragok.wait(&format!("{name} playing {map}"), |h| h.row(name).is_some_and(|row| row["game"].as_str().is_some_and(|g| g.contains(map))));
    }
    huragok.wait("Bravo's player on", |h| h.row("Bravo").is_some_and(|row| row["players"] == 1));

    // Alpha's update is held up by the map in use: Bravo is told it stops after its game; nobody stops yet
    let held = format!("[workshop] {item}: installing the update failed (cannot move content/Mods/Workshop/{item} aside: Access is denied. (os error 5)); trying again\n");
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", &held);
    huragok.wait("Bravo told it stops after its game", |h| {
        sent(h, "Bravo").iter().any(|c| c["command"] == "say" && c["args"].to_string().contains("stops after this game while Drain Test Mod updates"))
    });
    // Bravo says the same of its own copy: the drain under way covers it
    process::stand_in::hand(&huragok.folder("Bravo"), "fake_print", &held);
    assert_eq!(huragok.row("Bravo").unwrap()["pid"].as_u64(), Some(first["Bravo"]), "mid-game: not stopped");
    assert!(!sent(&huragok, "Alpha").iter().any(|c| c["command"] == "restart"), "the holder waits for the others to be down");
    assert!(!sent(&huragok, "Bravo").iter().any(is_save), "no save before its game ends");

    // Bravo's game ends: checked and saved (D41), stopped, held down by its job
    announce(&huragok, "Bravo", &[serde_json::json!({"event": "phase", "phase": "finished", "map": "Drain Test Map", "mode": "Slayer"})]);
    huragok.wait("Bravo held down", |h| h.row("Bravo").is_some_and(|row| row["phase"] == "preparing" && row["pid"].is_null()));
    let bravo = sent(&huragok, "Bravo");
    assert!(bravo.iter().any(is_save), "its game saved before the stop: {bravo:?}");
    let last = bravo.iter().rev().find(|c| c["command"] == "say").map(|c| c["args"][0].to_string()).unwrap_or_default();
    assert!(last.contains("join again in a few minutes"), "held down for minutes, as its players were told: {last}");
    assert!(!huragok.events("dedicated check found nothing wrong").is_empty(), "its file checked before the stop");
    // Then (and only then) the holder's game restarts over its console, its process staying
    huragok.wait("Alpha's game restarted", |h| sent(h, "Alpha").iter().any(|c| c["command"] == "restart"));
    assert_eq!(huragok.row("Alpha").unwrap()["pid"].as_u64(), Some(first["Alpha"]), "its game, not its process");
    assert_eq!(huragok.row("Bravo").unwrap()["phase"], "preparing", "held down until the update is in");

    // It goes in as Alpha's new game starts: Bravo starts again, already up to date
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", format!("[workshop] {item}: updated to the version of 25 Nov 2026 between games\n"));
    huragok.wait("Bravo back", |h| h.row("Bravo").is_some_and(|row| running(&row) && row["pid"].as_u64() != Some(first["Bravo"])));
    assert!(!huragok.events("the mod update it stopped for is in").is_empty(), "{:#?}", huragok.events(""));
    huragok.wait("the waiting warning gone", |h| {
        h.row("Alpha").is_some_and(|row| !row["raised"].as_array().into_iter().flatten().any(|w| w["id"].as_str().is_some_and(|id| id.starts_with("mod-update"))))
    });

    // Charlie never played it: never told, saved, stopped or restarted
    let charlie = sent(&huragok, "Charlie");
    assert!(
        !charlie.iter().any(|c| c["command"] == "restart" || c["command"] == "quit" || is_save(c) || c["command"] == "say"),
        "{charlie:?}"
    );
    assert_eq!(huragok.row("Charlie").unwrap()["pid"].as_u64(), Some(first["Charlie"]), "never stopped");
    assert_eq!(huragok.row("Alpha").unwrap()["pid"].as_u64(), Some(first["Alpha"]), "the holder kept its process (and its download)");
    assert!(!sent(&huragok, "Bravo").iter().any(|c| c["command"] == "restart"), "Bravo's own held line was the drain's: no game restart of its own");
}

#[test]
fn a_drains_restart_called_off_by_a_person_lets_the_others_back_up_and_isnt_planned_again_that_game() {
    // A person calls off the restart a drain asked of a server (the window's Cancel, Discord's Call off): the drain
    // can't finish, so it ends (the holder's game isn't restarted), and the update waits for the holder's next game
    let mut huragok = Portable::new("calloff");
    let item = 1111111111u64;
    let content = huragok.root.join("content");
    let workshop = content.join("Mods").join("Workshop").join(item.to_string());
    std::fs::create_dir_all(workshop.join("multiplayer")).unwrap();
    std::fs::write(workshop.join("multiplayer").join("drain_map.json"), r#"{"Title": "Drain Test Map"}"#).unwrap();
    let top = format!("content = '{}'\n\n", content.display());
    for name in ["Alpha", "Bravo"] {
        huragok.add_server(name, &top);
    }
    huragok.ok(&["server", "start", "all"]);
    for name in ["Alpha", "Bravo"] {
        huragok.wait(&format!("{name} up"), |h| h.row(name).is_some_and(|row| running(&row)));
    }
    let playing = serde_json::json!({"event": "phase", "phase": "playing", "map": "Drain Test Map", "mode": "Slayer"});
    let player = serde_json::json!({"event": "join", "number": 1, "name": "Bravo Player", "id": "b".repeat(64), "ip": "203.0.113.4"});
    // Each in a game a new game worker has just started (GitHub, 26 December 2026: this test failed on Linux and
    // Windows alike as the held update test had, its start lines read after the games they began)
    new_game(&mut huragok, "Alpha", std::slice::from_ref(&playing));
    new_game(&mut huragok, "Bravo", &[player, playing]);
    for name in ["Alpha", "Bravo"] {
        huragok.wait(&format!("{name} playing the mod's map"), |h| h.row(name).is_some_and(|row| row["game"].as_str().is_some_and(|g| g.contains("Drain Test Map"))));
    }
    huragok.wait("Bravo's player on", |h| h.row("Bravo").is_some_and(|row| row["players"] == 1));
    let held = format!("[workshop] {item}: installing the update failed (cannot move content/Mods/Workshop/{item} aside: Access is denied. (os error 5)); trying again\n");
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", &held);
    let told = |h: &Portable| sent(h, "Bravo").iter().filter(|c| c["command"] == "say" && c["args"].to_string().contains("stops after this game")).count();
    // Waited for once said, then held to once: told twice, it says so with what Bravo was sent (the first CI run on
    // GitHub, 25 December 2026, waited out its 150 s on `== 1` and showed nothing)
    huragok.wait("Bravo told it stops after its game", |h| told(h) >= 1);
    assert_eq!(told(&huragok), 1, "Bravo told more than once: {:?}", sent(&huragok, "Bravo"));
    let said = huragok.ok(&["server", "cancel", "Bravo"]);
    assert!(said.contains("Bravo:"), "{said}");
    huragok.wait("its players told it's off", |h| sent(h, "Bravo").iter().any(|c| c["command"] == "say" && c["args"].to_string().contains("called off")));
    // The drain ends: it would otherwise wait on Bravo for good, Alpha's held line the drain's to cover
    huragok.wait("the drain ended", |h| !h.events("it doesn't stop for the mod update after all").is_empty());
    // Alpha's next game: tried afresh (its held line every 5 s; not before its next game, the unit tests say)
    let port = huragok.row("Alpha").unwrap()["port"].as_u64().unwrap();
    let next_game = format!("[server] \"Alpha\" on port {port}: Slayer on Drain Test Map (pid 1)\n");
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", format!("{next_game}{held}"));
    huragok.wait("Bravo told again once Alpha's next game has started", |h| told(h) == 2);
    assert!(!sent(&huragok, "Alpha").iter().any(|c| c["command"] == "restart"), "the first drain ended: the holder's game wasn't restarted for it");
    assert!(huragok.row("Bravo").is_some_and(|row| running(&row)), "never stopped");
}

#[test]
fn which_servers_use_a_mod_is_read_from_their_own_logs_on_0_10_12() {
    // D48 from the server itself (decided 2026-12-03): on 0.10.12 each server's server.log names every map file its
    // game opens, whole (`[maps] <map> opens <path>`, checked on a hidden 0.10.12 server). Bravo's game holds the mod's
    // map open under another name (a Forge variant on it): the maps played would miss it, its log doesn't. Charlie
    // played a map of the same title as the mod's, from another game's files: its log says it never opened the mod's
    let mut huragok = Portable::new("drain-said");
    let item = 1111111111u64;
    let content = huragok.root.join("content");
    let workshop = content.join("Mods").join("Workshop").join(item.to_string());
    std::fs::create_dir_all(workshop.join("multiplayer")).unwrap();
    std::fs::write(workshop.join("ModInfo.json"), r#"{"Title": "Drain Test Mod"}"#).unwrap();
    std::fs::write(workshop.join("multiplayer").join("drain_map.json"), r#"{"Title": "Drain Test Map"}"#).unwrap();
    let top = format!("content = '{}'\n\n", content.display());
    for name in ["Alpha", "Bravo", "Charlie"] {
        huragok.add_server(name, &top);
        std::fs::write(huragok.folder(name).join("fake_version"), "0.10.12").unwrap();
    }
    huragok.ok(&["server", "start", "all"]);
    let mut first = std::collections::HashMap::new();
    for name in ["Alpha", "Bravo", "Charlie"] {
        huragok.wait(&format!("{name} up"), |h| h.row(name).is_some_and(|row| running(&row) && row["players"] == 0));
        first.insert(name, huragok.row(name).unwrap()["pid"].as_u64().unwrap());
    }
    let mod_map = workshop.join("maps").join("drain_map.map").display().to_string();
    let opens = |map: &str, path: &str| format!("[maps] {map} opens {path}\n");
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_log", opens("drain_map", &mod_map));
    process::stand_in::hand(&huragok.folder("Bravo"), "fake_log", opens("construct", &mod_map));
    process::stand_in::hand(&huragok.folder("Charlie"), "fake_log", opens("drain_map", r"D:\Game\halo2\maps\drain_map.map"));
    let said = format!("opened a map of Workshop item {item}");
    huragok.wait("Alpha's and Bravo's logs read", |h| h.events(&said).len() >= 2);
    let playing = |map: &str| serde_json::json!({"event": "phase", "phase": "playing", "map": map, "mode": "Slayer"});
    let player = serde_json::json!({"event": "join", "number": 1, "name": "Bravo Player", "id": "b".repeat(64), "ip": "203.0.113.4"});
    announce(&huragok, "Alpha", &[playing("Drain Test Map")]);
    announce(&huragok, "Bravo", &[player, playing("Drain Forge Variant")]);
    announce(&huragok, "Charlie", &[playing("Drain Test Map")]);
    for (name, map) in [("Alpha", "Drain Test Map"), ("Bravo", "Drain Forge Variant"), ("Charlie", "Drain Test Map")] {
        huragok.wait(&format!("{name} playing {map}"), |h| h.row(name).is_some_and(|row| row["game"].as_str().is_some_and(|g| g.contains(map))));
    }
    huragok.wait("Bravo's player on", |h| h.row("Bravo").is_some_and(|row| row["players"] == 1));
    let detail = huragok.row("Charlie").unwrap()["detail"].as_str().unwrap_or("").to_string();
    assert!(!detail.contains("unverified"), "0.10.12: every reader verified: {detail}");

    // Alpha's update is held up: Bravo, whose log says it opened the mod's map, is told it stops after its game
    let held = format!("[workshop] {item}: installing the update failed (cannot move content/Mods/Workshop/{item} aside: Access is denied. (os error 5)); trying again\n");
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", &held);
    huragok.wait("Bravo told it stops after its game", |h| {
        sent(h, "Bravo").iter().any(|c| c["command"] == "say" && c["args"].to_string().contains("stops after this game while Drain Test Mod updates"))
    });
    announce(&huragok, "Bravo", &[serde_json::json!({"event": "phase", "phase": "finished", "map": "Drain Forge Variant", "mode": "Slayer"})]);
    huragok.wait("Bravo held down", |h| h.row("Bravo").is_some_and(|row| row["phase"] == "preparing" && row["pid"].is_null()));
    huragok.wait("Alpha's game restarted", |h| sent(h, "Alpha").iter().any(|c| c["command"] == "restart"));
    process::stand_in::hand(&huragok.folder("Alpha"), "fake_print", format!("[workshop] {item}: updated to the version of 3 Dec 2026 between games\n"));
    huragok.wait("Bravo back", |h| h.row("Bravo").is_some_and(|row| running(&row) && row["pid"].as_u64() != Some(first["Bravo"])));

    // Charlie's map shared the mod's title, but its log never named the mod's file: never told, saved or stopped
    let charlie = sent(&huragok, "Charlie");
    assert!(!charlie.iter().any(|c| c["command"] == "restart" || c["command"] == "quit" || is_save(c) || c["command"] == "say"), "{charlie:?}");
    assert_eq!(huragok.row("Charlie").unwrap()["pid"].as_u64(), Some(first["Charlie"]), "never stopped");
}
