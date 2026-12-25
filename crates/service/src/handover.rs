//! Who looks after the servers while the Rust Huragok takes over from the Python version (D25), as the service, the
//! updater and Clean up read it. The takeover itself is `crates/takeover`; these are the facts it leaves behind:
//!
//! - **`takeover.json`** in the data folder ([`JOURNAL`]): a takeover, or its undo, under way, step by step, so a
//!   second run finishes or undoes it after a crash. While it says the servers are still the Python Huragok's
//!   (`"phase": "python"`), the service doesn't start: it would pick up servers Python may be looking after.
//! - **`meta.takeover`**: how the last takeover ended: `done`, or `handed_back` once `huragok takeover --undo` gave the
//!   servers back to Python. Handed back, the service doesn't start until a takeover runs again.
//! - **`meta.took_over_from`**: the Python folder and when (`{"folder", "at"}`), which Clean up offers to archive a
//!   week on (`cleanup::TookOver`).
//! - **The Python folder's `records/moved.json`** ([`MARKER`]), Python's own marker (`export --final`'s): Python
//!   won't start while it's there. The takeover's names this data folder (`"rust": {"data"}`).
//!
//! [`may_run`] is the service's guard, as it starts: never two Huragoks on the same servers. [`in_progress`] is the
//! updater's: no update in the middle of a takeover or its undo.

use std::path::{Path, PathBuf};

use db::rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use crate::places::{DataFolder, same_place};

/// The takeover's journal in the data folder, while one (or its undo) is under way.
pub const JOURNAL: &str = "takeover.json";
/// The Python Huragok's marker, in its `records/` folder: while it's there, Python doesn't start (exit code 6).
pub const MARKER: &str = "moved.json";
/// `meta.takeover`: the last takeover, as it ended.
pub const META_TAKEOVER: &str = "takeover";
/// `meta.took_over_from`: the Python folder taken over, and when.
pub const META_TOOK_OVER_FROM: &str = "took_over_from";
/// `meta.takeover`'s `state` once the servers were given back to Python.
pub const HANDED_BACK: &str = "handed_back";

/// The journal's file.
pub fn journal(data: &DataFolder) -> PathBuf {
    data.root().join(JOURNAL)
}

/// A takeover from the Python Huragok, or its undo, is under way (or was stopped half way and waits for a second
/// run): the updater's guard, so Huragok never updates in the middle of one.
pub fn in_progress(data: &DataFolder) -> bool {
    journal(data).exists()
}

/// The journal, read (`None`: there's none, or it can't be read).
pub fn read_journal(data: &DataFolder) -> Option<Value> {
    let text = std::fs::read_to_string(journal(data)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The Python folder's marker file.
pub fn marker(python: &Path) -> PathBuf {
    python.join("records").join(MARKER)
}

/// Whether a Python Huragok runs from `python` now: its lock (`records/huragok.pid`) names a process that's still
/// running, the same one (its start time within [`process::SAME_START`]), as the Python version itself checks it.
/// The process's number when it does.
pub fn python_running(python: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(python.join("records").join("huragok.pid")).ok()?;
    let lock: Value = serde_json::from_str(&text).ok()?;
    let pid = u32::try_from(lock.get("pid")?.as_u64()?).ok()?;
    let created = lock.get("create_time")?.as_f64()?;
    let started = superintendent::jiff::Timestamp::from_second(created.floor() as i64).ok()?;
    let table = process::ProcessTable::of(&[pid]);
    table.is_running(process::Process { pid, started, birth: None }).then_some(pid) // psutil's time alone
}

/// The servers folder a Python Huragok's settings.toml names (`servers_folder`, `SERVERS` beside it unless set), or
/// `None` when it can't be read or names none.
pub fn python_servers_folder(python: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(python.join("settings.toml")).ok()?;
    let table: toml::Table = text.parse().ok()?;
    let name = table.get("servers_folder").and_then(toml::Value::as_str).unwrap_or("SERVERS");
    if name.trim().is_empty() {
        return None;
    }
    let path = Path::new(name);
    Some(crate::places::plain(&if path.is_absolute() { path.to_path_buf() } else { python.join(path) }))
}

/// A Python Huragok running now on the servers in `servers` (its processes, `python -m huragok start`, run from its
/// folder; its lock held by a live process): its folder and process. Never two Huragoks on the same servers: the
/// service doesn't start beside it.
pub fn python_on(servers: &Path) -> Option<(PathBuf, u32)> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else { return None };
    let what = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let servers = crate::places::plain(servers);
    let mut looked: Vec<PathBuf> = Vec::new();
    for process in system.processes().values() {
        let words: Vec<String> = process.cmd().iter().map(|word| word.to_string_lossy().to_lowercase()).collect();
        if !words.windows(2).any(|pair| pair[0] == "-m" && pair[1] == "huragok") || !words.iter().any(|w| w == "start" || w == "run") {
            continue;
        }
        let Some(folder) = process.cwd().map(crate::places::plain) else { continue };
        if looked.iter().any(|known| same_place(known, &folder)) {
            continue;
        }
        looked.push(folder.clone());
        if let Some(pid) = python_running(&folder)
            && python_servers_folder(&folder).is_some_and(|theirs| same_place(&theirs, &servers))
        {
            return Some((folder, pid));
        }
    }
    None
}

/// The console file the Python Huragok gave server `name`'s process, when that process is still the one Python
/// started before the takeover (D49: its output is read from Python's file until its next start, audit 2026-12-07,
/// B4). Python's own record of the servers it started (`records/running-servers.json` in the folder taken over,
/// `meta.took_over_from`) names it, by the process's number and start time; read only, never changed.
pub fn python_console(conn: &Connection, name: &str, running: process::Process) -> Option<PathBuf> {
    let took = crate::cleanup::TookOver::read(&meta(conn, META_TOOK_OVER_FROM)?)?;
    let text = std::fs::read_to_string(took.folder.join("records").join("running-servers.json")).ok()?;
    let record: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let entry = record.get(name)?;
    let pid = u32::try_from(entry.get("pid")?.as_u64()?).ok()?;
    let millis = (entry.get("create_time")?.as_f64()? * 1000.0).round();
    let started = jiff::Timestamp::from_millisecond(millis as i64).ok()?;
    if !process::same_process(process::Process { pid, started, birth: None }, running) {
        return None; // a process started since, by this Huragok or another way: its own console
    }
    let console = PathBuf::from(entry.get("console")?.as_str()?.trim());
    let console = if console.is_relative() { took.folder.join(console) } else { console };
    console.is_file().then_some(console)
}

fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).optional().ok().flatten()
}

fn text<'a>(json: &'a Value, key: &str) -> &'a str {
    json.get(key).and_then(Value::as_str).unwrap_or("")
}

/// What the marker says once the Rust Huragok at `data` has taken `python` over (the keys the Python version's
/// `export --final` writes, so every Python version since 0.7.0 reads it and stays stopped, and the takeover's own).
pub fn marker_text(python_version: &str, rust_version: &str, data: &DataFolder, at: i64) -> String {
    let record = serde_json::json!({
        "exported": at,
        "zip": "the Rust Huragok took this folder's servers over",
        "discord_mode": Value::Null,
        // Never true: Python's `export --undo-final` would make its start-at-login item again, where the Rust
        // Huragok's own may be now (on Linux and macOS they share a name). `huragok takeover --undo` puts it back.
        "startup": false,
        "by": "rust",
        "took_over": at,
        "python": python_version,
        "rust": { "version": rust_version, "data": data.root().display().to_string() },
        "undo": "huragok takeover --undo",
    });
    serde_json::to_string_pretty(&record).unwrap_or_default() + "\n"
}

/// The marker's own words, when it's the takeover's: the Rust data folder it names.
pub fn marker_data(python: &Path) -> Option<Option<PathBuf>> {
    let raw = std::fs::read_to_string(marker(python)).ok()?;
    let json: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    if text_of(&json, "by") != "rust" {
        return Some(None);
    }
    let data = json.get("rust").map(|rust| text(rust, "data")).unwrap_or("");
    Some(Some(PathBuf::from(data)))
}

fn text_of(json: &Value, key: &str) -> String {
    text(json, key).to_string()
}

/// Writes a file whole: a temporary file beside it, renamed into place.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// The journal's part of [`may_run`], which needs no database: looked at before the database is opened, so a service
/// refused in the middle of a takeover never makes an empty database where the export is about to go.
pub fn journal_allows(data: &DataFolder) -> Result<(), String> {
    if let Some(journal) = read_journal(data) {
        let python = text(&journal, "python");
        if text(&journal, "phase") != "rust" {
            let undoing = text(&journal, "state") == "undoing";
            return Err(format!(
                "{} the Python Huragok in {python} didn't finish, and the servers are still the Python Huragok's: \
                 `huragok takeover` finishes it, `huragok takeover --undo` gives them back to the Python Huragok. \
                 Huragok doesn't start until then",
                if undoing { "Giving the servers back to" } else { "Taking over from" }
            ));
        }
    } else if journal(data).exists() {
        return Err(format!(
            "{} can't be read, so it isn't known who looks after the servers: `huragok takeover --undo` gives them back \
             to the Python Huragok, or remove the file to let this Huragok run",
            journal(data).display()
        ));
    }
    Ok(())
}

/// The service's guard as it starts (D25): whether it may look after the servers. `Err` with why not, in the host's
/// words; `Ok(Some(line))` when it may, with something it did to keep it so (the Python folder's marker written again).
///
/// - A takeover stopped half way while the servers were still Python's: not until it's finished or undone.
/// - Handed back to Python (`huragok takeover --undo`): not until a takeover runs again.
/// - The Python Huragok taken over runs again from its folder (someone started it by hand): never both at once.
/// - The Python folder's marker gone (deleted by hand, Python not running): written again, so Python doesn't start
///   beside this one.
pub fn may_run(data: &DataFolder, conn: &Connection, rust_version: &str, now: i64) -> Result<Option<String>, String> {
    journal_allows(data)?;
    let last: Value = meta(conn, META_TAKEOVER).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
    if text(&last, "state") == HANDED_BACK {
        let python = text(&last, "python");
        return Err(format!(
            "the servers were given back to the Python Huragok in {python} (`huragok takeover --undo`), so this Huragok \
             doesn't look after them: `huragok takeover \"{python}\"` takes them over again"
        ));
    }
    let Some(from) = meta(conn, META_TOOK_OVER_FROM).and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
        return Ok(None);
    };
    let python = PathBuf::from(text(&from, "folder"));
    if python.as_os_str().is_empty() || !python.join("records").is_dir() {
        return Ok(None); // archived by Clean up, or gone: no Python runs from there
    }
    if let Some(pid) = python_running(&python) {
        return Err(format!(
            "the Python Huragok taken over runs again from {} (process {pid}): the two must never look after the same \
             servers. Close it (its window's Q, or `start.cmd close`) to let this one run, or give the servers back to \
             it for good with `huragok takeover --undo`",
            python.display()
        ));
    }
    match marker_data(&python) {
        Some(Some(theirs)) if theirs.as_os_str().is_empty() || same_place(&crate::places::plain(&theirs), data.root()) => Ok(None),
        Some(Some(theirs)) => Err(format!(
            "the Python Huragok in {} was taken over by another Rust Huragok (its data folder {}): this one doesn't \
             look after the same servers",
            python.display(),
            theirs.display()
        )),
        Some(None) => Ok(None), // its own `export --final`: it doesn't start either way
        None => {
            let version = text(&from, "version");
            match write_whole(&marker(&python), marker_text(version, rust_version, data, now).as_bytes()) {
                Ok(()) => Ok(Some(format!(
                    "the Python folder's {MARKER} was gone ({}): written again, so the Python Huragok doesn't start beside \
                     this one. To go back to it: `huragok takeover --undo`",
                    python.display()
                ))),
                Err(error) => Ok(Some(format!(
                    "the Python folder's {MARKER} is gone ({}) and couldn't be written again ({error}): the Python Huragok \
                     could start beside this one",
                    python.display()
                ))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("huragok-handover-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn db(data: &DataFolder) -> db::Db {
        std::fs::create_dir_all(data.root()).unwrap();
        db::Db::open(&data.database()).unwrap()
    }

    fn set(conn: &Connection, key: &str, value: &str) {
        conn.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [key, value]).unwrap();
    }

    #[test]
    fn a_takeover_stopped_while_the_servers_were_pythons_holds_the_service_and_the_updater() {
        let root = folder("journal");
        let data = DataFolder::new(&root.join("data"));
        let db = db(&data);
        assert!(!in_progress(&data));
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None), "no takeover: runs");
        write_whole(&journal(&data), br#"{"python": "C:/Huragok", "phase": "python", "state": "taking"}"#).unwrap();
        assert!(in_progress(&data), "the updater waits");
        let why = may_run(&data, db.conn(), "0.8.0", 0).unwrap_err();
        assert!(why.contains("C:/Huragok") && why.contains("huragok takeover --undo"), "{why}");
        write_whole(&journal(&data), br#"{"python": "C:/Huragok", "phase": "rust", "state": "taking"}"#).unwrap();
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None), "the takeover started it to pick the servers up");
        std::fs::write(journal(&data), b"{ half").unwrap();
        assert!(may_run(&data, db.conn(), "0.8.0", 0).is_err(), "unreadable: who looks after them isn't known");
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_python_huragoks_servers_folder_is_read_as_it_reads_it() {
        let root = folder("settings");
        assert_eq!(python_servers_folder(&root), None, "no settings.toml");
        std::fs::write(root.join("settings.toml"), "backend = \"process\"
").unwrap();
        assert_eq!(python_servers_folder(&root), Some(crate::places::plain(&root.join("SERVERS"))));
        std::fs::write(root.join("settings.toml"), "servers_folder = \"games\"
").unwrap();
        assert_eq!(python_servers_folder(&root), Some(crate::places::plain(&root.join("games"))));
        std::fs::write(root.join("settings.toml"), "servers_folder = \"\"
").unwrap();
        assert_eq!(python_servers_folder(&root), None);
        // Nothing runs a Python Huragok from this test's folders
        assert_eq!(python_on(&root.join("games")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handed_back_the_service_stays_stopped_until_a_takeover_runs_again() {
        let root = folder("back");
        let data = DataFolder::new(&root.join("data"));
        let db = db(&data);
        set(db.conn(), META_TAKEOVER, r#"{"state": "handed_back", "python": "/home/u/huragok"}"#);
        let why = may_run(&data, db.conn(), "0.8.0", 0).unwrap_err();
        assert!(why.contains("given back") && why.contains("/home/u/huragok"), "{why}");
        set(db.conn(), META_TAKEOVER, r#"{"state": "done", "python": "/home/u/huragok"}"#);
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None));
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_python_folders_marker_gone_is_written_again_and_python_running_holds_the_service() {
        let root = folder("marker");
        let data = DataFolder::new(&root.join("data"));
        let python = root.join("python");
        std::fs::create_dir_all(python.join("records")).unwrap();
        let db = db(&data);
        let from = serde_json::json!({"folder": python.display().to_string(), "at": 1_800_000_000, "version": "0.7.1"});
        set(db.conn(), META_TOOK_OVER_FROM, &from.to_string());
        // Deleted by hand, Python not running: written again, naming this data folder
        let said = may_run(&data, db.conn(), "0.8.0", 1_800_000_100).unwrap().expect("said");
        assert!(said.contains("written again"), "{said}");
        assert_eq!(marker_data(&python), Some(Some(data.root().to_path_buf())));
        let written: Value = serde_json::from_str(&std::fs::read_to_string(marker(&python)).unwrap()).unwrap();
        assert_eq!(written["startup"], Value::Bool(false), "Python's --undo-final never makes its start item again");
        assert_eq!(written["exported"], 1_800_000_100, "Python 0.7's moved_text reads it");
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None), "there now: nothing to say");
        // Another Rust install's marker
        let other = DataFolder::new(&root.join("other"));
        write_whole(&marker(&python), marker_text("0.7.1", "0.8.0", &other, 5).as_bytes()).unwrap();
        assert!(may_run(&data, db.conn(), "0.8.0", 0).unwrap_err().contains("another Rust Huragok"));
        // Python's own export --final: it doesn't start either way
        std::fs::write(marker(&python), br#"{"exported": 5, "zip": "x.zip", "startup": false}"#).unwrap();
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None));
        // Python running again from its folder (this test's own process stands in for it)
        let me = std::process::id();
        let started = process::ProcessTable::of(&[me]).started(me).unwrap().as_second();
        std::fs::write(python.join("records").join("huragok.pid"), format!(r#"{{"pid": {me}, "create_time": {started}.4, "version": "0.7.1"}}"#)).unwrap();
        assert_eq!(python_running(&python), Some(me));
        let why = may_run(&data, db.conn(), "0.8.0", 0).unwrap_err();
        assert!(why.contains("runs again") && why.contains(&me.to_string()), "{why}");
        // A lock left by a Huragok that's gone (the same number, another start time) doesn't count
        std::fs::write(python.join("records").join("huragok.pid"), format!(r#"{{"pid": {me}, "create_time": {}.0}}"#, started - 1000)).unwrap();
        assert_eq!(python_running(&python), None);
        // Archived by Clean up: nothing runs from there
        std::fs::remove_dir_all(&python).unwrap();
        assert_eq!(may_run(&data, db.conn(), "0.8.0", 0), Ok(None));
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }
}
