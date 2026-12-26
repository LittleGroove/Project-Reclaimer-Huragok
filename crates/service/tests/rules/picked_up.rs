//! A server Huragok picks up running as it starts: its console read on from where reading stood, and its folder's
//! comings and goings.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use db::rusqlite::{Connection, params};
use service::DataFolder;
use service::fleet::Fleet;
use service::say::Out;
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use service::unit::Msg;

fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("picked-up-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// A process standing in for a server Huragok started before it last stopped: nothing it does matters, only that it
/// runs (picked up by its number and birth).
fn stand_in() -> std::process::Child {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("ping");
        c.args(["-n", "120", "127.0.0.1"]);
        c
    } else {
        let mut c = std::process::Command::new("sleep");
        c.arg("120");
        c
    };
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.spawn().expect("a stand-in process")
}

/// A servers folder with Alpha (a console on 46993, never listened on), and a data folder whose database knows Alpha
/// as server 1, wanted running, not started by Huragok as it starts, its process `child` picked up.
fn alpha_running(root: &Path, child: &std::process::Child, since: i64) -> (PathBuf, PathBuf, DataFolder, Store) {
    let servers = root.join("servers");
    let folder = servers.join("Alpha");
    std::fs::create_dir_all(&folder).unwrap();
    let config = folder.join(service::folders::CONFIG);
    std::fs::write(&config, "[rcon]\npassword = \"a-password\"\n\n[[server]]\nname = \"Alpha\"\nport = 46993\n").unwrap();
    let program = if cfg!(windows) { service::folders::EXECUTABLE } else { service::folders::NATIVE };
    std::fs::write(folder.join(program), b"MZ").unwrap();
    let data = DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let mut store = Store::open(&data, false).unwrap();
    let plain = service::places::plain(&folder);
    store
        .conn()
        .execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', ?1, 'Alpha', 0)", params![plain.to_string_lossy()])
        .unwrap();
    store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:1', 'autostart', 'false', 0)", []).unwrap();
    store.save_state(1, &superintendent::Record { wanted: true, ..superintendent::Record::default() });
    let pid = child.id();
    let process = process::ProcessTable::of(&[pid]).process(pid).expect("the stand-in is in the process table");
    store.set_process(1, Some(process), since);
    (servers, config, data, store)
}

fn fleet_of(data: &DataFolder, servers: PathBuf, store: Store, rt: &tokio::runtime::Runtime) -> (Fleet, Sender<Msg>) {
    let settings = Settings::from_rows(&store.settings(HURAGOK));
    let (tx, rx) = channel();
    let backend = Arc::new(process::Backend::new().unwrap());
    let mut fleet = Fleet::new(data.clone(), servers, settings, store, backend, rt.handle().clone(), (tx.clone(), rx), Out { echo: false });
    fleet.firewall_with(|_| warnings::Firewall::Windows { profiles_on: 3, rules: 0 });
    (fleet, tx)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap()
}

fn stored_lines(conn: &Connection, server: i64) -> Vec<String> {
    let mut statement = conn.prepare("SELECT bytes FROM console WHERE server = ?1 ORDER BY from_time, rowid").unwrap();
    let chunks: Vec<Vec<u8>> = statement.query_map(params![server], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    chunks.iter().flat_map(|bytes| service::output::decompress(bytes)).collect()
}

fn said(conn: &Connection) -> Vec<(String, String)> {
    conn.prepare("SELECT kind, text FROM events WHERE kind IN ('crash', 'release.downloading') ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

const START: &str = "──── 2026-11-29 04:00:00 UTC · started by the Superintendent · rules ────";

/// The run's spool, as its program wrote it over 8 days, with `more` after it.
fn spool(data: &DataFolder, more: &[&str]) -> Vec<String> {
    let mut lines: Vec<String> = [
        START,
        "[server] \"Alpha\" on port 46993: Slayer on Guardian (pid 4242)",
        "[server] \"Alpha\" stopped answering",
        "[update] downloading Project Reclaimer v0.10.13",
        "[chat] a line from yesterday",
    ]
    .iter()
    .map(|l| l.to_string())
    .collect();
    lines.extend(more.iter().map(|l| l.to_string()));
    let path = data.console_log(1);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    lines
}

/// What the database held of it: its first day's chunk (the start line in it) and yesterday's; the hourly clean-up
/// then takes the first, 8 days old.
fn stored_then_aged(store: &mut Store, lines: &[String], now: i64) {
    let chunk = |store: &mut Store, from: i64, part: &[String]| {
        store
            .conn()
            .execute("INSERT INTO console (server, from_time, to_time, bytes) VALUES (1, ?1, ?1, ?2)", params![from, service::output::compress(part).unwrap()])
            .unwrap();
    };
    chunk(store, now - 8 * 86_400, &lines[..4]);
    chunk(store, now - 86_400, &lines[4..5]);
    store.clean_up(now);
    assert_eq!(stored_lines(store.conn(), 1), ["[chat] a line from yesterday"], "the 7 days' retention took the start line's chunk");
}

/// Huragok starts again: Alpha picked up, a few ticks, then it closes. What the database holds after.
fn start_again(data: &DataFolder, servers: PathBuf, store: Store, mut child: std::process::Child) -> Connection {
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(data, servers, store, &rt);
    fleet.boot();
    assert!(fleet.units().first().is_some_and(service::unit::Unit::alive), "Alpha's process picked up");
    for _ in 0..3 {
        fleet.tick();
    }
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    let _ = child.kill();
    let _ = child.wait();
    drop(rt);
    Connection::open(data.database()).unwrap()
}

/// A server up longer than the console's 7 days, Huragok started again from a version that didn't note where reading
/// stood: the run's start line has gone from the database with its chunk, so the whole spool was read again from its
/// start, as new: its old crash said again (a crash banner, a Discord alert), its old self-update's "restarting in a
/// few seconds" acted on again, every line stored twice. Its later chunks are newer than its start: read from its end
/// (audit 2026-12-07, B3).
#[test]
fn a_run_whose_start_line_aged_out_of_the_database_is_not_read_again_from_its_start() {
    let root = root("replay");
    let child = stand_in();
    let now = jiff::Timestamp::now().as_second();
    let (servers, _config, data, mut store) = alpha_running(&root, &child, now - 8 * 86_400);
    let lines = spool(&data, &[]);
    stored_then_aged(&mut store, &lines, now);
    let db = start_again(&data, servers, store, child);
    let (said, stored) = (said(&db), stored_lines(&db, 1));
    drop(db);
    let _ = std::fs::remove_dir_all(&root);
    assert!(said.is_empty(), "an 8-day-old crash and update said again as new: {said:?}");
    assert_eq!(stored.iter().filter(|l| l.contains("a line from yesterday")).count(), 1, "stored once, never twice: {stored:?}");
}

/// Where reading stood is noted with each chunk, apart from the chunks, so a run whose start line aged out is read on
/// from exactly there: a line written while Huragok was away is read (once), nothing before it again; and
/// where it stands now is noted for the next start (audit 2026-12-07, B3).
#[test]
fn where_reading_stood_is_kept_beyond_the_consoles_seven_days() {
    let root = root("noted");
    let child = stand_in();
    let now = jiff::Timestamp::now().as_second();
    let (servers, _config, data, mut store) = alpha_running(&root, &child, now - 8 * 86_400);
    let today = "[chat] a line written while Huragok was away";
    let lines = spool(&data, &[today]);
    stored_then_aged(&mut store, &lines, now);
    store.set_console_run(1, START, 5); // the start line and its next four: stored by the last Huragok
    let db = start_again(&data, servers, store, child);
    let (said, stored) = (said(&db), stored_lines(&db, 1));
    let noted = db.query_row("SELECT value FROM meta WHERE key = 'console_run:1'", [], |r| r.get::<_, String>(0));
    drop(db);
    let _ = std::fs::remove_dir_all(&root);
    assert!(said.is_empty(), "an 8-day-old crash and update said again as new: {said:?}");
    assert_eq!(stored, ["[chat] a line from yesterday", today], "only the line written since, once");
    assert_eq!(noted.unwrap(), format!("6\t{START}"), "where reading stands now");
}

/// A server whose folder went for one look (its dedicated.toml away for a moment: an editor's save) and came back was
/// still marked to be forgotten, so it was forgotten (its spool deleted, its warnings and its relay dropped, its row
/// marked gone) the next time it stopped, though its folder is there (audit 2026-12-07, B7).
#[test]
fn a_server_whose_folder_came_back_is_no_longer_to_be_forgotten() {
    let root = root("forget");
    let mut child = stand_in();
    let now = jiff::Timestamp::now().as_second();
    let (servers, config, data, store) = alpha_running(&root, &child, now - 60);
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(&data, servers.clone(), store, &rt);
    fleet.boot();
    fleet.tick();
    let away = config.with_extension("toml.saving");
    std::fs::rename(&config, &away).unwrap();
    fleet.discover(false);
    let marked = fleet.units().first().map(|unit| unit.forget_when_stopped);
    std::fs::rename(&away, &config).unwrap();
    fleet.discover(false);
    let still = fleet.units().first().map(|unit| unit.forget_when_stopped);
    // The whole servers folder away for one look (a drive that dropped): nothing is gone, so nothing is marked
    let moved = root.join("servers-away");
    std::fs::rename(&servers, &moved).unwrap();
    fleet.discover(false);
    let folder_away = (fleet.units().len(), fleet.units().first().map(|unit| unit.forget_when_stopped));
    std::fs::rename(&moved, &servers).unwrap();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    let _ = child.kill();
    let _ = child.wait();
    drop(rt);
    let back: Vec<String> = Connection::open(data.database())
        .unwrap()
        .prepare("SELECT text FROM events WHERE text LIKE '%server folder is back%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(marked, Some(true), "gone for a look: marked (the precondition)");
    assert_eq!(still, Some(false), "its folder back: no longer to be forgotten");
    assert_eq!(back.len(), 1, "said once: {back:?}");
    assert_eq!(folder_away, (1, Some(false)), "the servers folder away for a look: kept, never marked");
}

/// The Python version's find on the first real Mac (29 November 2026): a folder moved while its server waited to try
/// again was said to be "still running", and the server was started again from the folder that wasn't there ("No such
/// file", twice). A server with no process whose folder has gone, waiting to try again, is forgotten at once.
#[test]
fn a_server_whose_folder_goes_while_it_waits_to_try_again_is_forgotten_at_once() {
    let root = root("gone-waiting");
    let servers = root.join("servers");
    let folder = servers.join("Alpha");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(service::folders::CONFIG), "[rcon]\npassword = \"a-password\"\n\n[[server]]\nname = \"Alpha\"\nport = 46994\n").unwrap();
    // A program that can't be run (two bytes, not marked as a program): each start fails at once
    std::fs::write(folder.join(service::folders::program_name()), b"MZ").unwrap();
    let data = DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let store = Store::open(&data, false).unwrap();
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(&data, servers, store, &rt);
    fleet.boot();
    let mut ticks = 0;
    while fleet_phase(&fleet) != Some(superintendent::Phase::Backoff) && ticks < 50 {
        fleet.tick();
        ticks += 1;
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let before = fleet_phase(&fleet);
    std::fs::remove_dir_all(&folder).unwrap();
    fleet.discover(false);
    let left = fleet.units().len();
    for _ in 0..3 {
        fleet.tick();
    }
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    drop(rt);
    let conn = Connection::open(data.database()).unwrap();
    let texts: Vec<String> = conn.prepare("SELECT text FROM events ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    drop(conn);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(before, Some(superintendent::Phase::Backoff), "its start failed, and it waits to try again (the precondition): {texts:#?}");
    assert_eq!(left, 0, "forgotten at once: {texts:#?}");
    assert!(texts.iter().any(|text| text.starts_with("its server folder is gone (") && text.ends_with("); forgetting it")), "{texts:#?}");
    assert!(!texts.iter().any(|text| text.contains("but it's still running")), "never said to be running: {texts:#?}");
}

/// A stand-in `caffeinate`: what it was asked, and whether it runs.
#[derive(Clone, Default)]
struct Caffeinate {
    seen: Arc<std::sync::Mutex<Vec<String>>>,
    up: Arc<std::sync::atomic::AtomicBool>,
}

impl process::awake::Caffeinate for Caffeinate {
    fn start(&mut self, pid: u32) -> std::io::Result<u32> {
        self.seen.lock().unwrap().push(format!("start {pid}"));
        self.up.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(7001)
    }
    fn running(&mut self) -> bool {
        self.up.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn end(&mut self) {
        self.seen.lock().unwrap().push("end".into());
        self.up.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The service on a Mac keeps it awake while it runs (decided 26 December 2026): from its first tick, said once, and
/// ended as it closes. A fleet given no keeper (every other test's, and Windows' and Linux's service) starts none.
#[test]
fn a_fleet_with_a_keeper_keeps_the_mac_awake_from_its_first_tick_until_it_closes() {
    let root = root("awake");
    let servers = root.join("servers");
    std::fs::create_dir_all(&servers).unwrap();
    let data = DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let store = Store::open(&data, false).unwrap();
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(&data, servers, store, &rt);
    let caffeinate = Caffeinate::default();
    fleet.keep_awake_with(process::awake::KeepAwake::new(Box::new(caffeinate.clone()), 4242));
    fleet.boot();
    for _ in 0..3 {
        fleet.tick();
    }
    let while_running = caffeinate.seen.lock().unwrap().clone();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    drop(rt);
    let conn = Connection::open(data.database()).unwrap();
    let texts: Vec<String> = conn.prepare("SELECT text FROM events ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    drop(conn);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(while_running, ["start 4242"], "started once, for the service's own process, and left running");
    assert_eq!(caffeinate.seen.lock().unwrap().clone(), ["start 4242", "end"], "ended as it closed");
    let said: Vec<&String> = texts.iter().filter(|text| text.contains("keeping this Mac awake")).collect();
    assert_eq!(said.len(), 1, "{texts:#?}");
    assert!(said[0].starts_with("keeping this Mac awake while Huragok runs (caffeinate, process 7001)"), "{said:?}");
}

fn fleet_phase(fleet: &Fleet) -> Option<superintendent::Phase> {
    fleet.units().first().map(|unit| unit.manager.phase())
}

/// A server the Python Huragok started before the takeover writes Python's console file, not its own spool: nobody
/// read it, so a game crash, a held mod update and its own self-update went unseen until it next restarted. It's read
/// from Python's file (D49), from its end: what's new is acted on, nothing from before again (audit 2026-12-07, B4).
#[test]
fn a_server_the_python_huragok_started_has_its_console_read_from_pythons_file() {
    let root = root("python-console");
    let mut child = stand_in();
    let now = jiff::Timestamp::now().as_second();
    let (servers, _config, data, store) = alpha_running(&root, &child, now - 3_600);
    // The Python folder taken over: its record of the servers it started, and Alpha's console file
    let python = root.join("python");
    std::fs::create_dir_all(python.join("records")).unwrap();
    std::fs::create_dir_all(python.join("logs")).unwrap();
    let console = python.join("logs").join("console-alpha.log");
    std::fs::write(&console, "[chat] a line from before the takeover\n[server] \"Alpha\" stopped answering\n").unwrap();
    let pid = child.id();
    let started = process::ProcessTable::of(&[pid]).process(pid).unwrap().started;
    let record = serde_json::json!({"Alpha": {"pid": pid, "create_time": started.as_millisecond() as f64 / 1000.0, "console": console.to_string_lossy()}});
    std::fs::write(python.join("records").join("running-servers.json"), record.to_string()).unwrap();
    let took = serde_json::json!({"folder": python.to_string_lossy(), "at": now - 60});
    store.conn().execute("INSERT INTO meta (key, value) VALUES ('took_over_from', ?1)", params![took.to_string()]).unwrap();
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(&data, servers, store, &rt);
    fleet.boot();
    fleet.tick();
    let mut file = std::fs::OpenOptions::new().append(true).open(&console).unwrap();
    std::io::Write::write_all(&mut file, b"[chat] a line written since\n[server] \"Alpha\" stopped answering\n").unwrap();
    drop(file);
    for _ in 0..3 {
        fleet.tick();
    }
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    let _ = child.kill();
    let _ = child.wait();
    drop(rt);
    let db = Connection::open(data.database()).unwrap();
    let (said, stored) = (said(&db), stored_lines(&db, 1));
    let reading: i64 = db.query_row("SELECT count(*) FROM events WHERE text LIKE '%read from the Python Huragok''s file%'", [], |r| r.get(0)).unwrap();
    drop(db);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(stored, ["[chat] a line written since", "[server] \"Alpha\" stopped answering"], "what's new, from Python's file");
    assert_eq!(said.iter().filter(|(kind, _)| kind == "crash").count(), 1, "the new crash said, the old one never: {said:?}");
    assert_eq!(reading, 1, "said once where its output is read from");
}

/// Going back to Python writes the servers Rust started into Python's record with Rust's own spool as their console:
/// taken over again with that process still running, that record is never taken for Python's file (B4's follow-up).
#[test]
fn a_python_record_naming_its_own_spool_is_never_taken_for_pythons_file() {
    let root = root("python-console-own");
    let mut child = stand_in();
    let now = jiff::Timestamp::now().as_second();
    let (servers, _config, data, store) = alpha_running(&root, &child, now - 3_600);
    let python = root.join("python");
    std::fs::create_dir_all(python.join("records")).unwrap();
    let own = data.console_log(1);
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, "").unwrap();
    let pid = child.id();
    let started = process::ProcessTable::of(&[pid]).process(pid).unwrap().started;
    let record = serde_json::json!({"Alpha": {"pid": pid, "create_time": started.as_millisecond() as f64 / 1000.0, "console": own.to_string_lossy()}});
    std::fs::write(python.join("records").join("running-servers.json"), record.to_string()).unwrap();
    let took = serde_json::json!({"folder": python.to_string_lossy(), "at": now - 60});
    store.conn().execute("INSERT INTO meta (key, value) VALUES ('took_over_from', ?1)", params![took.to_string()]).unwrap();
    let rt = runtime();
    let (mut fleet, tx) = fleet_of(&data, servers, store, &rt);
    fleet.boot();
    fleet.tick();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    let _ = child.kill();
    let _ = child.wait();
    drop(rt);
    let db = Connection::open(data.database()).unwrap();
    let reading: i64 = db.query_row("SELECT count(*) FROM events WHERE text LIKE '%read from the Python Huragok''s file%'", [], |r| r.get(0)).unwrap();
    drop(db);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(reading, 0, "its own spool, read as its own");
}
