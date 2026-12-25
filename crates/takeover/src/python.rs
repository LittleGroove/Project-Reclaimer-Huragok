//! A Python Huragok's folder (0.7: `start.cmd`, `start.sh`, `engine/`, `settings.toml`, `records/`, `logs/`), as the
//! takeover reads it. Nothing here writes into it: the one file the takeover writes there is the marker
//! (`records/moved.json`, `service::handover`). Its own commands (`export --for-rust`, `close`, `start`) are run the way
//! its start scripts run them: its `engine/.venv`'s Python with `-m huragok`, from its folder.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The Python Huragok's lock, `records/huragok.pid`, as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lock {
    /// No lock: it isn't running.
    Free,
    /// It runs: the process holding its folder (its start loop, while Huragok itself starts again).
    Running {
        /// The process.
        pid: u32,
        /// The version that wrote the lock.
        version: String,
    },
    /// A lock left by a Huragok that's gone (that process isn't running any more, or its number is another's now).
    Stale {
        /// The process it names.
        pid: u32,
    },
}

impl Lock {
    /// The process running, if it runs.
    pub fn running(&self) -> Option<u32> {
        match self {
            Lock::Running { pid, .. } => Some(*pid),
            _ => None,
        }
    }
}

/// A server the Python Huragok started, as `records/running-servers.json` keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Started {
    /// Its name.
    pub name: String,
    /// Its process.
    pub pid: u32,
    /// The process's start time, seconds since 1970 (psutil's).
    pub create_time: f64,
    /// That process, the same one, still runs.
    pub alive: bool,
}

/// What an export for Rust says about itself (its `meta`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    /// When it was made, seconds since 1970.
    pub made: i64,
    /// The SHA-256 of the `schema_1.sql` it was written from.
    pub sha: String,
    /// The folder it was exported from.
    pub from: String,
    /// The version that made it.
    pub by: String,
}

/// The SHA-256 (hex) of a schema's text as the exporter hashes its copy: line endings as `\n` (Python reads its copy
/// of `schema_1.sql` with universal newlines, so a checkout with `\r\n` on either side still matches).
pub fn schema_sha256(text: &str) -> String {
    let plain = text.replace("\r\n", "\n");
    let digest = Sha256::digest(plain.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// This Rust Huragok's own `schema_1.sql`'s SHA-256: an export is taken over only when its `meta.schema_sha256` is
/// this (09's rule: schema 1 stays a draft until the first Rust release).
pub fn rust_schema_sha256() -> String {
    schema_sha256(db::MIGRATIONS[0].1)
}

/// Reads an export's facts (read only: the file is never changed here).
pub fn copy_facts(path: &Path) -> Result<Copy, String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|error| format!("{} can't be opened: {error}", path.display()))?;
    let meta = |key: &str| -> Option<String> {
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).optional().ok().flatten()
    };
    let version = meta("schema_version").unwrap_or_default();
    if version != "1" {
        return Err(format!("{} isn't an export for Rust (its schema version is {version:?}, not 1)", path.display()));
    }
    Ok(Copy {
        made: meta("made").and_then(|made| made.parse().ok()).unwrap_or(0),
        sha: meta("schema_sha256").unwrap_or_default(),
        from: meta("exported_from").unwrap_or_default(),
        by: meta("made_by").unwrap_or_default(),
    })
}

/// The Python Huragok's raw event log as it stands ([`Python::event_log`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventLog {
    /// Where its files are.
    pub folder: PathBuf,
    /// `[eventlog] enabled` in its settings.toml.
    pub on: bool,
    /// Its files, one a day.
    pub files: usize,
    /// Their size, in bytes.
    pub bytes: u64,
    /// Its first day (`YYYY-MM-DD`), when it has a file.
    pub first: Option<String>,
    /// Its last day.
    pub last: Option<String>,
}

/// A Python Huragok's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Python {
    /// The folder (plain: absolute, as every command names it).
    pub home: PathBuf,
    /// The Python that runs its commands, over its own `engine/.venv` (tests, and a host whose venv is elsewhere).
    pub interpreter: Option<PathBuf>,
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

impl Python {
    /// The Python Huragok in `folder`: `Err` with why it isn't one.
    pub fn open(folder: &Path) -> Result<Python, String> {
        let home = service::places::plain(folder);
        if !home.is_dir() {
            return Err(format!("{} isn't there", home.display()));
        }
        let python = Python { home, interpreter: None };
        if python.version().is_none() {
            return Err(format!(
                "{} isn't a Python Huragok's folder (it has no engine/huragok/__init__.py saying its version)",
                python.home.display()
            ));
        }
        Ok(python)
    }

    /// Its `records/` folder.
    pub fn records(&self) -> PathBuf {
        self.home.join("records")
    }

    /// Its version (`engine/huragok/__init__.py`'s `__version__`).
    pub fn version(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.home.join("engine").join("huragok").join("__init__.py")).ok()?;
        text.lines().find_map(|line| {
            let rest = line.trim().strip_prefix("__version__")?.trim_start().strip_prefix('=')?.trim();
            let quoted = rest.trim_matches(|c| c == '"' || c == '\'');
            (!quoted.is_empty() && quoted.len() < rest.len()).then(|| quoted.to_string())
        })
    }

    /// Its lock as it stands: running (the same process, by its number and start time, X3), left behind, or none.
    pub fn lock(&self) -> Lock {
        let Some(lock) = read_json(&self.records().join("huragok.pid")) else { return Lock::Free };
        let Some(pid) = lock.get("pid").and_then(Value::as_u64).and_then(|pid| u32::try_from(pid).ok()) else { return Lock::Free };
        match service::handover::python_running(&self.home) {
            Some(running) => Lock::Running { pid: running, version: lock.get("version").and_then(Value::as_str).unwrap_or("").to_string() },
            None => Lock::Stale { pid },
        }
    }

    /// The servers it started that it would pick up again (`records/running-servers.json`), each with whether that
    /// same process still runs.
    pub fn started(&self) -> Vec<Started> {
        let Some(Value::Object(entries)) = read_json(&self.records().join("running-servers.json")) else { return Vec::new() };
        let mut out = Vec::new();
        for (name, entry) in entries {
            let (Some(pid), Some(create_time)) = (entry.get("pid").and_then(Value::as_u64), entry.get("create_time").and_then(Value::as_f64)) else {
                continue;
            };
            let Ok(pid) = u32::try_from(pid) else { continue };
            out.push(Started { name, pid, create_time, alive: alive(pid, create_time) });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn settings(&self) -> Result<toml::Table, String> {
        let path = self.home.join("settings.toml");
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{} can't be read: {error}", path.display()))?;
        text.parse::<toml::Table>().map_err(|error| format!("{} has a mistake: {}", path.display(), error.message()))
    }

    /// Where its servers are: `servers_folder` in its settings.toml (`SERVERS` beside it unless set). `Err` when it
    /// looks after one server folder elsewhere (`server_folder`, the 0.1 layout), which Rust doesn't do (it finds
    /// servers in one servers folder), or the file can't be read.
    pub fn servers_folder(&self) -> Result<PathBuf, String> {
        let settings = self.settings()?;
        if let Some(single) = settings.get("server_folder").and_then(toml::Value::as_str).filter(|s| !s.trim().is_empty()) {
            return Err(format!(
                "it looks after one server folder elsewhere ({single}, `server_folder` in its settings.toml): the Rust \
                 Huragok finds servers in a servers folder. Move that server into one (and set `servers_folder`) first"
            ));
        }
        let name = settings.get("servers_folder").and_then(toml::Value::as_str).unwrap_or("SERVERS");
        if name.trim().is_empty() {
            return Err("its settings.toml sets no servers folder (`servers_folder = \"\"`)".into());
        }
        let path = Path::new(name);
        Ok(service::places::plain(&if path.is_absolute() { path.to_path_buf() } else { self.home.join(path) }))
    }

    /// A path setting of its settings.toml, as it reads one: beside settings.toml unless absolute; `None` when it's set
    /// empty. Its default when the file has none, or can't be read (as Python would stop, the takeover only looks).
    fn path_setting(&self, table: Option<&str>, key: &str, default: &str) -> Option<PathBuf> {
        let settings = self.settings().unwrap_or_default();
        let place = match table {
            Some(table) => settings.get(table).and_then(toml::Value::as_table),
            None => Some(&settings),
        };
        let value = place.and_then(|place| place.get(key)).and_then(toml::Value::as_str).unwrap_or(default).trim().to_string();
        if value.is_empty() {
            return None;
        }
        let path = Path::new(&value);
        Some(service::places::plain(&if path.is_absolute() { path.to_path_buf() } else { self.home.join(path) }))
    }

    /// Its activity log (`log_file` in settings.toml, `logs/huragok.log` unless set; none when set empty) and the files
    /// it rotated it into (`huragok.log.1` to `.5`, at 5 MB each: the oldest has the highest number), oldest first, as
    /// they are on disk.
    pub fn log_files(&self) -> Vec<PathBuf> {
        let Some(log) = self.path_setting(None, "log_file", "logs/huragok.log") else { return Vec::new() };
        let (Some(folder), Some(name)) = (log.parent(), log.file_name().map(|name| name.to_string_lossy().into_owned())) else { return Vec::new() };
        let mut rotated: Vec<(u32, PathBuf)> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let other = entry.file_name().to_string_lossy().into_owned();
                let number = other.strip_prefix(&format!("{name}."))?.parse::<u32>().ok()?;
                entry.path().is_file().then(|| (number, entry.path()))
            })
            .collect();
        rotated.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
        let mut out: Vec<PathBuf> = rotated.into_iter().map(|(_, path)| path).collect();
        if log.is_file() {
            out.push(log);
        }
        out
    }

    /// Its raw event log (`[eventlog]` in settings.toml: off unless `enabled`, its files in `folder`, `logs/events`
    /// unless set), as it stands: one file a day, `events-<YYYY-MM-DD>.jsonl`, each line an event its servers sent
    /// (players' IPs among them). `None` with no folder setting.
    pub fn event_log(&self) -> Option<EventLog> {
        let folder = self.path_setting(Some("eventlog"), "folder", "logs/events")?;
        let on = self.settings().ok().and_then(|settings| settings.get("eventlog")?.get("enabled")?.as_bool()).unwrap_or(false);
        let mut days: Vec<(String, u64)> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let day = name.strip_prefix("events-")?.strip_suffix(".jsonl")?.to_string();
                let size = entry.metadata().ok().filter(std::fs::Metadata::is_file)?.len();
                Some((day, size))
            })
            .collect();
        days.sort();
        Some(EventLog {
            folder,
            on,
            files: days.len(),
            bytes: days.iter().map(|(_, size)| size).sum(),
            first: days.first().map(|(day, _)| day.clone()),
            last: days.last().map(|(day, _)| day.clone()),
        })
    }

    /// How it runs its servers when that isn't each folder's own program, in its words: `[process] command` set, a
    /// backend other than `process`, or (none of those) the one copy of the program in its own folder that it falls
    /// back on for a server folder without one. `None`: each server's own program, as this Huragok runs them.
    pub fn runs_servers_with(&self) -> Option<String> {
        let settings = self.settings().ok()?;
        let backend = settings.get("backend").and_then(toml::Value::as_str).unwrap_or("process").trim().to_string();
        if !backend.is_empty() && backend != "process" {
            return Some(format!("its backend = \"{backend}\" in settings.toml"));
        }
        let process = settings.get("process").and_then(toml::Value::as_table);
        if let Some(command) = process.and_then(|process| process.get("command")).and_then(toml::Value::as_array).filter(|words| !words.is_empty()) {
            let first = command.first().and_then(toml::Value::as_str).unwrap_or("");
            return Some(format!("its [process] command in settings.toml (starting with {first})"));
        }
        let name = process.and_then(|process| process.get("executable")).and_then(toml::Value::as_str).unwrap_or(service::folders::program_name());
        self.home.join(name).is_file().then(|| format!("the copy of the program in its own folder ({})", self.home.join(name).display()))
    }

    /// Its own updates, as its settings.toml's `[updates]` sets them: `beta` (its pre-releases too) and `auto_update` (a
    /// new version installed by itself). `None` for one the file doesn't set (or a file that can't be read).
    pub fn updates(&self) -> (Option<bool>, Option<bool>) {
        let settings = self.settings().unwrap_or_default();
        let updates = settings.get("updates").and_then(toml::Value::as_table);
        let flag = |key: &str| updates.and_then(|updates| updates.get(key)).and_then(toml::Value::as_bool);
        (flag("beta"), flag("auto_update"))
    }

    /// The server folders in its servers folder (each with its dedicated.toml).
    pub fn server_folders(&self) -> Vec<PathBuf> {
        let Ok(folder) = self.servers_folder() else { return Vec::new() };
        let Ok(entries) = std::fs::read_dir(&folder) else { return Vec::new() };
        let mut out: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.join("dedicated.toml").is_file()).collect();
        out.sort();
        out
    }

    /// The SHA-256 of its exporter's copy of `schema_1.sql` (`engine/huragok/updates/rust_schema_1.sql`): `None`
    /// when it has no exporter (older than 0.7.0-beta.8).
    pub fn exporter_sha256(&self) -> Option<String> {
        let path = self.home.join("engine").join("huragok").join("updates").join("rust_schema_1.sql");
        std::fs::read_to_string(path).ok().map(|text| schema_sha256(&text))
    }

    /// The copy `[updates] prepare_for_rust` keeps fresh (`records/for-rust/huragok.db`), if there is one.
    pub fn hourly(&self) -> Option<(PathBuf, Copy)> {
        let path = self.records().join("for-rust").join("huragok.db");
        if !path.is_file() {
            return None;
        }
        copy_facts(&path).ok().map(|copy| (path, copy))
    }

    /// Its marker (`records/moved.json`), read: `None` when there's none.
    pub fn marker(&self) -> Option<Value> {
        let path = service::handover::marker(&self.home);
        path.exists().then(|| read_json(&path).unwrap_or(Value::Null))
    }

    /// The Python its own commands run with: the one given, else its `engine/.venv`'s (what start.cmd and start.sh
    /// run once set up), if that's there.
    pub fn python(&self) -> Option<PathBuf> {
        if let Some(given) = &self.interpreter {
            return Some(given.clone());
        }
        let venv = self.home.join("engine").join(".venv");
        let path = if cfg!(windows) { venv.join("Scripts").join("python.exe") } else { venv.join("bin").join("python") };
        path.is_file().then_some(path)
    }

    /// One of its own commands (`export --for-rust -o <file>`, `close`, `start --no-menu`), run as its start scripts run
    /// them: its Python with `-m huragok` from its folder (or the script itself when its venv isn't set up yet).
    pub fn command(&self, words: &[&str]) -> Command {
        let launcher = if cfg!(windows) { "start.cmd" } else { "./start.sh" };
        let mut command = match self.python() {
            Some(python) => {
                let mut command = Command::new(python);
                command.arg("-m").arg("huragok").args(words);
                command.env("PYTHONPATH", self.home.join("engine"));
                command
            }
            None if cfg!(windows) => {
                let mut command = Command::new("cmd.exe");
                command.arg("/d").arg("/c").arg(self.home.join("start.cmd")).args(words);
                command
            }
            None => {
                let mut command = Command::new("/bin/sh");
                command.arg(self.home.join("start.sh")).args(words);
                command
            }
        };
        command.current_dir(&self.home).env("HURAGOK_LAUNCHER", launcher).env_remove("HURAGOK_CONFIG");
        command.env("PYTHONIOENCODING", "utf-8");
        command
    }

    /// Runs one of its commands and waits up to `wait` for it: its last lines (its output goes to a file beside
    /// `scratch`, never a pipe Python could fill), or why it didn't work.
    pub fn run(&self, words: &[&str], scratch: &Path, wait: Duration) -> Result<Vec<String>, String> {
        let _ = std::fs::create_dir_all(scratch);
        let out = scratch.join(format!("python-{}.txt", words.first().unwrap_or(&"run")));
        // A file of its own, new: never one that's there, never through a link (H6)
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|error| format!("couldn't write {}: {error}", out.display()))?;
        let errors = file.try_clone().map_err(|error| error.to_string())?;
        let mut command = self.command(words);
        command.stdin(Stdio::null()).stdout(file).stderr(errors);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Windows' CREATE_NO_WINDOW (winbase.h): its command opens no console of its own
            command.creation_flags(0x0800_0000);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = std::fs::remove_file(&out);
                let _ = std::fs::remove_dir(scratch);
                return Err(format!("couldn't run the Python Huragok's `{}`: {error}", words.join(" ")));
            }
        };
        let deadline = Instant::now() + wait;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&out);
                    let _ = std::fs::remove_dir(scratch); // only when nothing else is in it
                    return Err(format!("its `{}` didn't finish within {} s", words.join(" "), wait.as_secs()));
                }
                Err(error) => return Err(error.to_string()),
            }
        };
        let text = String::from_utf8_lossy(&std::fs::read(&out).unwrap_or_default()).into_owned();
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_dir(scratch); // only when nothing else is in it (X5: nothing left behind)
        let lines: Vec<String> = text.lines().map(str::trim_end).filter(|line| !line.trim().is_empty()).map(str::to_string).collect();
        let tail = lines[lines.len().saturating_sub(6)..].to_vec();
        if status.success() {
            Ok(tail)
        } else {
            let code = status.code().map_or_else(|| status.to_string(), |code| format!("exit code {code}"));
            Err(format!("its `{}` failed ({code}){}", words.join(" "), if tail.is_empty() { String::new() } else { format!(": {}", tail.join(" / ")) }))
        }
    }
}

/// A process as the Python version records it (its lock, `running-servers.json`, its export's `server_process`): its
/// number and psutil's start time, and no birth, so it's known by its start time within [`process::SAME_START`]
/// ([`process::same_process`]). A time that isn't one (not a number, out of range) matches no process.
pub fn recorded(pid: u32, create_time: f64) -> process::Process {
    let millis = (create_time * 1000.0).round();
    let started = if millis.is_finite() { jiff::Timestamp::from_millisecond(millis as i64).ok() } else { None };
    process::Process { pid, started: started.unwrap_or(jiff::Timestamp::UNIX_EPOCH), birth: None }
}

/// That process, the same one, runs ([`process::is_running`], the one way: a Python record has no birth, so by its
/// start time within 3 s).
pub fn alive(pid: u32, create_time: f64) -> bool {
    process::is_running(recorded(pid, create_time))
}

/// The Python Huragoks running on this machine now: the folders their processes run from (`python -m huragok start`,
/// started from their folder by start.cmd or start.sh), each holding its lock.
pub fn running_folders() -> Vec<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else { return Vec::new() };
    let what = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_cwd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let mut found: Vec<PathBuf> = Vec::new();
    for process in system.processes().values() {
        let words: Vec<String> = process.cmd().iter().map(|word| word.to_string_lossy().to_lowercase()).collect();
        let huragok = words.windows(2).any(|pair| pair[0] == "-m" && pair[1] == "huragok");
        if !huragok || !words.iter().any(|word| word == "start" || word == "run") {
            continue;
        }
        let Some(folder) = process.cwd() else { continue };
        let folder = service::places::plain(folder);
        if found.iter().any(|known| service::places::same_place(known, &folder)) {
            continue;
        }
        if let Ok(python) = Python::open(&folder)
            && python.lock().running().is_some()
        {
            found.push(python.home);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schemas_hash_is_the_exporters_whatever_the_line_endings() {
        let ours = rust_schema_sha256();
        assert_eq!(ours.len(), 64);
        assert_eq!(schema_sha256(&db::MIGRATIONS[0].1.replace('\n', "\r\n")), ours, "a \\r\\n checkout hashes the same");
        assert_ne!(schema_sha256("CREATE TABLE x (a INTEGER);"), ours);
    }

    #[test]
    fn the_fixture_written_by_the_python_exporter_carries_this_schemas_hash() {
        // crates/db/tests/fixtures/python-export.db, written by supervisor's exporter itself (tools/rust_fixture.py)
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("db").join("tests").join("fixtures").join("python-export.db");
        let copy = copy_facts(&fixture).unwrap();
        assert_eq!(copy.sha, rust_schema_sha256(), "the exporter's copy of schema_1.sql is this one's (write the fixture again)");
        assert!(copy.made > 0 && !copy.from.is_empty(), "{copy:?}");
    }

    #[test]
    fn a_python_folder_is_known_by_its_version_and_its_servers_folder_by_its_settings() {
        let root = std::env::temp_dir().join(format!("huragok-takeover-python-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("engine").join("huragok")).unwrap();
        assert!(Python::open(&root).unwrap_err().contains("isn't a Python Huragok's folder"));
        std::fs::write(root.join("engine").join("huragok").join("__init__.py"), "\"\"\"Huragok.\"\"\"\n\n__version__ = \"0.7.1\"\n").unwrap();
        let python = Python::open(&root).unwrap();
        assert_eq!(python.version().as_deref(), Some("0.7.1"));
        std::fs::write(root.join("settings.toml"), "backend = \"process\"\n").unwrap();
        assert!(python.servers_folder().unwrap().ends_with("SERVERS"), "SERVERS beside it by default");
        std::fs::write(root.join("settings.toml"), "servers_folder = \"D:/Games/servers\"\n").unwrap();
        assert!(python.servers_folder().unwrap().ends_with("servers"));
        std::fs::write(root.join("settings.toml"), "server_folder = \"C:/one\"\n").unwrap();
        assert!(python.servers_folder().unwrap_err().contains("one server folder elsewhere"));
        std::fs::write(root.join("settings.toml"), "servers_folder = \n").unwrap();
        assert!(python.servers_folder().unwrap_err().contains("mistake"));
        assert_eq!(python.lock(), Lock::Free);
        std::fs::create_dir_all(root.join("records")).unwrap();
        std::fs::write(root.join("records").join("huragok.pid"), r#"{"pid": 4000000000, "create_time": 1.0}"#).unwrap();
        assert!(matches!(python.lock(), Lock::Free | Lock::Stale { .. }), "a process that isn't there");
        std::fs::write(root.join("records").join("huragok.pid"), r#"{"pid": 4000, "create_time": 1.0}"#).unwrap();
        assert_eq!(python.lock(), Lock::Stale { pid: 4000 }, "left by a Huragok that's gone");
        std::fs::write(root.join("records").join("running-servers.json"), r#"{"Alpha": {"pid": 4001, "create_time": 1.5, "console": "x"}, "bad": {}}"#).unwrap();
        let started = python.started();
        assert_eq!(started.len(), 1);
        assert_eq!((started[0].name.as_str(), started[0].pid, started[0].alive), ("Alpha", 4001, false));
        assert_eq!(python.exporter_sha256(), None, "no exporter: too old");
        // A command run leaves nothing behind in its scratch folder, not even the folder
        let scratch = root.join("scratch");
        let mut python = python;
        python.interpreter = Some(PathBuf::from("a-python-that-isnt-there"));
        assert!(python.run(&["close"], &scratch, Duration::from_secs(5)).is_err());
        assert!(!scratch.exists(), "the scratch folder is gone");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_python_record_has_no_birth_so_its_process_is_known_by_its_start_time_within_3_s() {
        // psutil's seconds with their fraction, as the lock and running-servers.json keep them (this test stands in)
        let me = std::process::id();
        let started = process::ProcessTable::of(&[me]).started(me).unwrap().as_second() as f64;
        let record = recorded(me, started + 0.4);
        assert_eq!(record.birth, None);
        assert!(alive(me, started + 0.4) && alive(me, started - 2.5));
        assert!(!alive(me, started + 3.5) && !alive(me, started - 3600.0), "another process with its number");
        assert!(!alive(me, f64::NAN) && !alive(me, 1e300), "not a time: nothing");
    }
}
