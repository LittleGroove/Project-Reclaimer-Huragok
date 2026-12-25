//! The takeover from the Python Huragok (D25) against **real Python Huragok processes** and real servers (the
//! stand-in, `huragok-stand-in`, as each folder's program): a copy of the Python package in a temporary folder, run
//! by a Python that has its packages, started as a host starts it, looking after its servers; then `huragok takeover`
//! as the host runs it. Every case ends with the same checks: **no server restarted or lost** (each keeps the process
//! the Python Huragok's own record names), **no secret** in anything said or kept (a fake bot token and console
//! password are planted), and **the Python folder as it was** apart from its marker.
//!
//! The cases are ignored in a plain `cargo test` (each starts Python and servers, and takes tens of seconds): run them
//! before each live switch, on Windows and Linux, with `tools/takeover-harness.ps1` or `tools/takeover-harness.sh`,
//! or `cargo test -p huragok --test from_python -- --ignored --test-threads=1`.
//!
//! What it needs (each read from the environment, or found):
//! - `HURAGOK_TAKEOVER_PYTHON`: a Python 3.11+ with Huragok's packages (psutil, websockets, discord.py); found as
//!   `supervisor/.venv` beside this workspace. Without one every case says so and passes, checking nothing.
//! - `HURAGOK_TAKEOVER_SUPERVISOR`: the Python version's folder (`supervisor/`, its `engine/huragok` copied).
//! - `HURAGOK_TAKEOVER_BIN`, `HURAGOK_TAKEOVER_STAND_IN`: the programs, when they're run somewhere else than they were
//!   built (Linux's run in a container).
//!
//! Nothing here reaches anything real: the Python version's start-at-login item is written into a temporary
//! `APPDATA`/`HOME`, every systemctl or launchctl command is only written down (`HURAGOK_TEST_SYSTEM_TOOLS`), and the
//! servers listen on 46500-46899 (never 49170-49199).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use db::rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use takeover::python::Python;

/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(180);
/// A fake Discord bot token, planted in the Python version's discord.toml: never in anything said or kept.
const TOKEN: &str = "FAKE.takeover-harness-token.0123456789abcdef";
/// A fake console password, in every server's dedicated.toml: never in anything said or kept.
const PASSWORD: &str = "takeover-harness-rcon-secret-4711";

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// What the cases need, or why they can't run here.
struct Needs {
    python: PathBuf,
    supervisor: PathBuf,
    huragok: PathBuf,
    stand_in: PathBuf,
}

fn needs() -> Option<Needs> {
    let supervisor = var("HURAGOK_TAKEOVER_SUPERVISOR").unwrap_or_else(|| workspace().join("..").join("supervisor"));
    let venv = supervisor.join(".venv");
    let found = if cfg!(windows) { venv.join("Scripts").join("python.exe") } else { venv.join("bin").join("python") };
    let python = var("HURAGOK_TAKEOVER_PYTHON").unwrap_or(found);
    if !python.is_file() || !supervisor.join("engine").join("huragok").join("__init__.py").is_file() {
        eprintln!("SKIPPED: no Python with Huragok's packages ({}) or no Python version ({}): nothing was checked", python.display(), supervisor.display());
        return None;
    }
    Some(Needs {
        python,
        supervisor,
        huragok: var("HURAGOK_TAKEOVER_BIN").unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_huragok"))),
        stand_in: var("HURAGOK_TAKEOVER_STAND_IN").unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_huragok-stand-in"))),
    })
}

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199).
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let start = 46500 + (std::process::id() % 300) as u16;
    for offset in 0..400u16 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 46500 + (start - 46500 + offset + step * 11) % 400;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 46500-46899");
}

fn alive(pid: u32, created: f64) -> bool {
    takeover::python::alive(pid, created)
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name == "__pycache__" || name == ".venv" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(&name));
        } else {
            std::fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

/// Every file in a folder, by its path within, with its bytes' digest; `leave` says what's left out.
fn files(root: &Path, leave: &dyn Fn(&Path) -> bool) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut left = vec![root.to_path_buf()];
    while let Some(at) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let within = path.strip_prefix(root).unwrap().to_path_buf();
            if leave(&within) {
                continue;
            }
            if path.is_dir() {
                left.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                use sha2::Digest;
                let digest = sha2::Sha256::digest(&bytes);
                out.insert(within, digest.iter().map(|b| format!("{b:02x}")).collect());
            }
        }
    }
    out
}

/// One case: a Python Huragok with its servers, and a Rust data folder, in a folder of their own.
struct Case {
    needs: Needs,
    root: PathBuf,
    python_home: PathBuf,
    servers: PathBuf,
    names: Vec<String>,
    /// The Python start loops this case started (each is waited for, and ended if it's still there at the end).
    loops: Vec<Child>,
    /// Every server process seen, to end at the end (only that same process: X3).
    seen: Vec<process::Process>,
}

impl Case {
    fn new(name: &str, servers: &[&str]) -> Option<Case> {
        let needs = needs()?;
        let root = std::env::temp_dir().join("huragok-takeover-e2e").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let python_home = root.join("python");
        std::fs::create_dir_all(python_home.join("engine")).unwrap();
        copy_tree(&needs.supervisor.join("engine").join("huragok"), &python_home.join("engine").join("huragok"));
        for file in ["start.cmd", "start.sh", "README.md", "LICENSE"] {
            let _ = std::fs::copy(needs.supervisor.join(file), python_home.join(file));
        }
        std::fs::copy(needs.supervisor.join("engine").join("requirements.txt"), python_home.join("engine").join("requirements.txt")).unwrap();
        let servers_folder = root.join("servers");
        let settings = format!(
            "servers_folder = {}\nbackend = \"process\"\n\n[updates]\ncheck = false\n\n[server_updates]\ncheck = false\n",
            toml::Value::String(servers_folder.display().to_string())
        );
        std::fs::write(python_home.join("settings.toml"), settings).unwrap();
        std::fs::write(python_home.join("discord.toml"), format!("mode = \"off\"\ntoken = \"{TOKEN}\"\n")).unwrap();
        let mut case = Case {
            needs,
            root: root.clone(),
            python_home: service::places::plain(&python_home),
            servers: servers_folder,
            names: Vec::new(),
            loops: Vec::new(),
            seen: Vec::new(),
        };
        for name in servers {
            case.add_server(name);
        }
        Some(case)
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    /// A server folder as `dedicated init` makes it (Halo 3's two files, the content folders, a ban list), with the
    /// stand-in as its program and a console with a password.
    fn add_server(&mut self, name: &str) {
        let port = free_port();
        let folder = self.servers.join(name);
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        std::fs::create_dir_all(folder.join("content").join("Maps")).unwrap();
        std::fs::create_dir_all(folder.join("content").join("Mods")).unwrap();
        std::fs::write(folder.join("bans.json"), "{\"players\": [], \"ips\": []}\n").unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(&self.needs.stand_in, folder.join(program)).unwrap();
        std::fs::write(folder.join("fake_rcon"), format!("{port} {PASSWORD}")).unwrap();
        std::fs::write(
            folder.join("dedicated.toml"),
            format!("data = \"data\"\n\n[rcon]\npassword = \"{PASSWORD}\"\naddress = \"127.0.0.1\"\n\n[master]\nenabled = false\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"),
        )
        .unwrap();
        self.names.push(name.to_string());
    }

    /// The Python version's start-at-login item (W), in this case's own APPDATA or HOME, as `core/desktop.py` writes it.
    fn add_python_item(&self) -> PathBuf {
        let home = self.python_home.display().to_string();
        let (path, text) = if cfg!(windows) {
            let folder = self.root.join("roaming").join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("Startup");
            let batch = home.replace('%', "%%");
            (folder.join("Huragok.cmd"), format!("@echo off\r\nchcp 65001 >nul\r\nstart \"Huragok\" /D \"{batch}\" \"{batch}\\start.cmd\"\r\n"))
        } else if cfg!(target_os = "macos") {
            let folder = self.root.join("home").join("Library").join("LaunchAgents");
            (folder.join("io.github.littlegroove.huragok.plist"), format!("<plist version=\"1.0\"><dict>\n\t\t<string>/bin/sh</string>\n\t\t<string>{home}/start.sh</string>\n</dict></plist>\n"))
        } else {
            let folder = self.root.join("home").join(".config").join("systemd").join("user");
            (
                folder.join("huragok.service"),
                format!("[Unit]\nDescription=Huragok\n\n[Service]\nWorkingDirectory={home}\nExecStart=\"{home}/start.sh\" start --no-menu\nKillMode=process\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n"),
            )
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The environment every program here runs with: the stand-ins outlive whoever started them (until this test
    /// ends), the Python version's items in this case's own folders, the system's tools written down, never run.
    fn environment(&self, command: &mut Command) {
        command
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "900")
            .env("HURAGOK_PYTHON", &self.needs.python)
            .env("HURAGOK_PYTHON_HEADLESS", "1")
            .env("HURAGOK_TEST_SYSTEM_TOOLS", self.root.join("system-tools.txt"))
            .env("PYTHONDONTWRITEBYTECODE", "1");
        if cfg!(windows) {
            command.env("APPDATA", self.root.join("roaming"));
        } else {
            command.env("HOME", self.root.join("home")).env_remove("XDG_CONFIG_HOME");
        }
    }

    fn python(&self) -> Python {
        let mut python = Python::open(&self.python_home).unwrap();
        python.interpreter = Some(self.needs.python.clone());
        python
    }

    /// The Python Huragok started as a host's start item starts it (`start --no-menu`), its output in a file.
    fn start_python(&mut self) {
        let out = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("python-out.txt")).unwrap();
        let mut command = self.python().command(&["start", "--no-menu"]);
        self.environment(&mut command);
        command.stdin(Stdio::null()).stdout(out.try_clone().unwrap()).stderr(out);
        let child = command.spawn().expect("the Python Huragok starts");
        self.loops.push(child);
    }

    /// Waits until the Python Huragok runs and every server it looks after runs from its own record.
    fn wait_python_servers(&mut self) -> BTreeMap<String, (u32, f64)> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let running = self.python().lock().running().is_some();
            let servers = self.python_servers();
            if running && self.names.iter().all(|name| servers.get(name).is_some_and(|(pid, created)| alive(*pid, *created))) {
                for (pid, created) in servers.values() {
                    self.remember(*pid, *created);
                }
                return servers;
            }
            assert!(Instant::now() < deadline, "the Python Huragok didn't start its servers in {} s: {servers:?}\n{}", PATIENCE.as_secs(), self.python_out());
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn python_out(&self) -> String {
        std::fs::read_to_string(self.root.join("python-out.txt")).unwrap_or_default()
    }

    /// The Python Huragok's own record of the servers it started: name -> (process, start time).
    fn python_servers(&self) -> BTreeMap<String, (u32, f64)> {
        self.python().started().into_iter().map(|s| (s.name, (s.pid, s.create_time))).collect()
    }

    fn remember(&mut self, pid: u32, _created: f64) {
        if self.seen.iter().any(|known| known.pid == pid) {
            return;
        }
        if let Some(process) = process::ProcessTable::of(&[pid]).process(pid) {
            self.seen.push(process);
        }
    }

    /// `huragok <args> --data <this case's>`, its output.
    fn huragok(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut command = Command::new(&self.needs.huragok);
        command.args(args).arg("--data").arg(self.data());
        self.environment(&mut command);
        for (key, value) in extra {
            command.env(key, value);
        }
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().expect("huragok runs");
        let (tx, rx) = std::sync::mpsc::channel();
        let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
        for (which, mut pipe) in pipes.into_iter().enumerate() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                let _ = tx.send((which, bytes));
            });
        }
        let deadline = Instant::now() + PATIENCE * 2;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!("huragok {args:?} didn't end within {} s", (PATIENCE * 2).as_secs());
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut read = [Vec::new(), Vec::new()];
        for _ in 0..2 {
            let (which, bytes) = rx.recv_timeout(Duration::from_secs(30)).expect("huragok's output closes as it ends");
            read[which] = bytes;
        }
        let [stdout, stderr] = read;
        Output { status, stdout, stderr }
    }

    fn said(output: &Output) -> String {
        format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
    }

    /// `huragok takeover` with `args`, which must work: what it said.
    fn take_over(&self, args: &[&str]) -> String {
        let mut all = vec!["takeover"];
        all.extend_from_slice(args);
        all.push("--yes");
        let output = self.huragok(&all, &[]);
        let said = Case::said(&output);
        assert!(output.status.success(), "huragok {all:?} failed ({}):\n{said}\n--- python:\n{}", output.status, self.python_out());
        assert!(!said.contains(TOKEN) && !said.contains(PASSWORD), "a secret said:\n{said}");
        said
    }

    /// The service's status rows: name -> process.
    fn rust_servers(&mut self) -> Option<BTreeMap<String, Option<u32>>> {
        let output = self.huragok(&["status", "--json"], &[]);
        if !output.status.success() {
            return None;
        }
        let reply: Value = serde_json::from_slice(&output.stdout).ok()?;
        let rows = reply.get("status")?.get("rows")?.as_array()?.clone();
        let out: BTreeMap<String, Option<u32>> =
            rows.iter().map(|row| (row["name"].as_str().unwrap_or("").to_string(), row["pid"].as_u64().map(|p| p as u32))).collect();
        for pid in out.values().flatten() {
            self.remember(*pid, 0.0);
        }
        Some(out)
    }

    /// Waits until the service looks after every server, each running.
    fn wait_rust_servers(&mut self) -> BTreeMap<String, u32> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(rows) = self.rust_servers()
                && self.names.iter().all(|name| rows.get(name).copied().flatten().is_some())
            {
                return rows.into_iter().filter_map(|(name, pid)| Some((name, pid?))).collect();
            }
            assert!(Instant::now() < deadline, "the service didn't have every server running in {} s", PATIENCE.as_secs());
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// The Python folder, every file, left out: its marker, and what the servers themselves write into it (none
    /// here: the servers folder is beside it).
    fn python_files(&self) -> BTreeMap<PathBuf, String> {
        files(&self.python_home, &|within| within == Path::new("records").join("moved.json"))
    }

    /// The host's own files in the Python folder: what Python itself never writes while it runs.
    fn host_files(&self) -> BTreeMap<PathBuf, String> {
        files(&self.python_home, &|within| {
            let first = within.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            first == "records" || first == "logs" || within.extension().is_some_and(|e| e == "pyc")
        })
    }

    fn meta(&self, key: &str) -> Option<String> {
        let path = self.data().join("huragok.db");
        if !path.exists() {
            return None;
        }
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).ok()
    }

    /// No secret in anything kept: the Rust data folder's startup log and journal, the database's events and its
    /// takeover record, the Python folder's logs.
    fn no_secret_kept(&self) {
        let mut texts: Vec<(String, String)> = Vec::new();
        for name in ["startup.log", "takeover.json"] {
            texts.push((name.into(), std::fs::read_to_string(self.data().join(name)).unwrap_or_default()));
        }
        let db = self.data().join("huragok.db");
        if db.exists() {
            let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let events: Vec<String> = conn.prepare("SELECT text || ' ' || COALESCE(data, '') FROM events").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            texts.push(("events".into(), events.join("\n")));
            texts.push(("meta.takeover".into(), self.meta("takeover").unwrap_or_default()));
        }
        for (name, text) in files(&self.python_home.join("logs"), &|_| false).keys().map(|p| {
            (p.display().to_string(), std::fs::read_to_string(self.python_home.join("logs").join(p)).unwrap_or_default())
        }) {
            texts.push((name, text));
        }
        for (name, text) in texts {
            assert!(!text.contains(TOKEN) && !text.contains(PASSWORD), "a secret in {name}");
        }
    }

    /// The Python start loops this case started have ended (closed, not killed).
    fn python_ended(&mut self) {
        let deadline = Instant::now() + PATIENCE;
        for child in &mut self.loops {
            loop {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                assert!(Instant::now() < deadline, "a Python start loop is still running");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    /// Taken over: the service runs every server from the process the Python Huragok's record names (none
    /// restarted), the Python Huragok stopped and marked, its item off, nothing secret kept.
    fn taken_over(&mut self, record: &BTreeMap<String, (u32, f64)>, item: Option<&Path>) {
        let rust = self.wait_rust_servers();
        for (name, (pid, created)) in record {
            assert!(alive(*pid, *created), "{name}'s process {pid} still runs");
            assert_eq!(rust.get(name), Some(pid), "{name} was picked up, the same process (not restarted)");
        }
        assert!(self.python().lock().running().is_none(), "the Python Huragok is stopped");
        self.python_ended();
        let marker: Value = serde_json::from_str(&std::fs::read_to_string(self.python_home.join("records").join("moved.json")).unwrap()).unwrap();
        assert_eq!(marker["by"], "rust");
        let from: Value = serde_json::from_str(&self.meta("took_over_from").expect("meta.took_over_from")).unwrap();
        assert!(service::places::same_place(Path::new(from["folder"].as_str().unwrap()), &self.python_home), "{from}");
        assert!(!self.data().join("takeover.json").exists(), "the journal is gone");
        if let Some(item) = item {
            assert!(!item.exists(), "the Python version's start at login is off");
        }
        self.no_secret_kept();
    }

    /// Given back: the Python Huragok runs and has every server, the same processes; the service stopped and won't
    /// start; the marker gone and the item back.
    fn given_back(&mut self, record: &BTreeMap<String, (u32, f64)>, item: Option<(&Path, &[u8])>) {
        let deadline = Instant::now() + PATIENCE;
        while self.python().lock().running().is_none() {
            assert!(Instant::now() < deadline, "the Python Huragok didn't start again");
            std::thread::sleep(Duration::from_millis(250));
        }
        for (name, (pid, created)) in record {
            assert!(alive(*pid, *created), "{name}'s process {pid} still runs");
        }
        let now = self.python_servers();
        for (name, (pid, _)) in record {
            assert_eq!(now.get(name).map(|(p, _)| p), Some(pid), "{name} is the Python Huragok's again, the same process");
        }
        assert!(!service::lock::held(&service::DataFolder::new(&self.data())), "this Huragok's service is stopped");
        assert!(!self.python_home.join("records").join("moved.json").exists(), "the marker is gone");
        if let Some((path, bytes)) = item {
            assert_eq!(std::fs::read(path).unwrap(), bytes, "the item is back, byte for byte");
        }
        if self.meta("takeover").is_some() {
            let output = self.huragok(&["check"], &[]);
            let said = Case::said(&output);
            assert!(!output.status.success() && said.contains("given back"), "the service won't start on servers given back:\n{said}");
            assert_eq!(self.meta("took_over_from"), None, "Clean up never offers to archive it");
        }
        self.no_secret_kept();
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        if service::lock::held(&service::DataFolder::new(&self.data())) {
            let _ = self.huragok(&["stop"], &[]);
        }
        // The Python Huragok, if it still runs: its own close, then its start loops ended
        if self.python().lock().running().is_some() {
            let mut command = self.python().command(&["close", "--wait", "60"]);
            self.environment(&mut command);
            let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        for child in &mut self.loops {
            let _ = child.kill();
            let _ = child.wait();
        }
        for (pid, created) in self.python_servers().values() {
            self.remember(*pid, *created);
        }
        for known in self.seen.iter().rev() {
            process::kill_tree(*known);
        }
        if std::env::var_os("HURAGOK_TAKEOVER_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

/// Ends one process alone (never what it started): a Python Huragok killed, its servers left running.
fn kill_alone(pid: u32) {
    let Ok(mut system) = sysinfo::System::new() else { return };
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    if let Some(found) = system.process(pid) {
        found.kill();
    }
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn a_running_python_huragok_is_taken_over_with_its_servers_left_running() {
    let Some(mut case) = Case::new("running", &["Alpha", "Bravo"]) else { return };
    let item = case.add_python_item();
    case.start_python();
    case.wait_python_servers();
    let host = case.host_files();
    // Started on the same servers beside it, this Huragok refuses: never two on one servers folder
    let beside = case.huragok(&["check", "--servers", case.servers.to_str().unwrap()], &[]);
    let said = Case::said(&beside);
    assert!(!beside.status.success() && said.contains("runs these servers"), "{said}");
    assert!(!service::lock::held(&service::DataFolder::new(&case.data())));
    let _ = std::fs::remove_dir_all(case.data()); // as if it had never started
    let plan = Case::said(&case.huragok(&["takeover", case.python_home.to_str().unwrap(), "--check"], &[]));
    assert!(plan.contains("2 servers (2 running), running (process") && plan.contains("Taking over would"), "{plan}");
    assert!(!case.data().join("takeover.json").exists() && !case.python_home.join("records").join("moved.json").exists(), "--check changes nothing");
    let said = case.take_over(&[case.python_home.to_str().unwrap()]);
    assert!(said.contains("Picked up Alpha") && said.contains("Picked up Bravo"), "{said}");
    assert!(said.contains("huragok takeover --undo"), "going back is said:\n{said}");
    let record = case.python_servers(); // as the Python Huragok left it as it closed
    case.taken_over(&record, Some(&item));
    assert_eq!(case.host_files(), host, "the host's files in the Python folder are as they were");
    let tools = std::fs::read_to_string(case.root.join("system-tools.txt")).unwrap_or_default();
    if cfg!(target_os = "linux") {
        assert!(tools.contains("systemctl --user disable huragok.service"), "{tools}");
    }
    // Twice: nothing to do, nothing restarted
    let again = case.take_over(&[case.python_home.to_str().unwrap()]);
    assert!(again.contains("taken over already"), "{again}");
    case.taken_over(&record, Some(&item));
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn a_busy_python_mid_export_with_a_server_starting_and_one_crashed() {
    let Some(mut case) = Case::new("busy", &["Alpha", "Bravo", "Charlie"]) else { return };
    case.start_python();
    let first = case.wait_python_servers();
    // Charlie crashes (its process killed), so the Python Huragok is waiting to start it again, or starting it, as the
    // takeover begins
    let (charlie, _) = first["Charlie"];
    kill_alone(charlie);
    // The Python Huragok's own export running beside the takeover's (its hourly copy, written as a host's would be)
    let mut export = case.python().command(&["export", "--for-rust"]);
    case.environment(&mut export);
    let mut export = export.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let said = case.take_over(&[case.python_home.to_str().unwrap()]);
    let _ = export.wait();
    println!("{said}");
    let record = case.python_servers();
    // Every server Python's final record names was picked up as it was; every server runs in the end (Charlie
    // started again by one or the other, never twice)
    let rust = case.wait_rust_servers();
    for (name, (pid, created)) in &record {
        if alive(*pid, *created) {
            assert_eq!(rust.get(name), Some(pid), "{name}: the same process");
        }
    }
    assert_eq!(rust.len(), 3, "{rust:?}");
    for name in ["Alpha", "Bravo"] {
        assert_eq!(rust[name], first[name].0, "{name} never restarted");
    }
    case.no_secret_kept();
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn a_python_already_stopped_or_killed_with_its_lock_left_behind() {
    // Closed by the host before the takeover
    let Some(mut case) = Case::new("stopped", &["Alpha"]) else { return };
    case.start_python();
    case.wait_python_servers();
    let mut close = case.python().command(&["close"]);
    case.environment(&mut close);
    assert!(close.stdin(Stdio::null()).stdout(Stdio::null()).status().unwrap().success());
    case.python_ended();
    let record = case.python_servers();
    let said = case.take_over(&[case.python_home.to_str().unwrap()]);
    assert!(said.contains("isn't running"), "{said}");
    case.taken_over(&record, None);
    drop(case);

    // Killed: its lock left naming a process that's gone, its servers running on
    let Some(mut case) = Case::new("stale", &["Alpha"]) else { return };
    case.start_python();
    case.wait_python_servers();
    // Its start loop first (or it would start Huragok again), then Huragok itself, never its servers
    let lock: Value = serde_json::from_str(&std::fs::read_to_string(case.python_home.join("records").join("huragok.pid")).unwrap()).unwrap();
    for child in &case.loops {
        kill_alone(child.id());
    }
    if let Some(start_loop) = lock["launched_by"]["pid"].as_u64() {
        kill_alone(start_loop as u32);
    }
    kill_alone(lock["pid"].as_u64().unwrap() as u32);
    let deadline = Instant::now() + PATIENCE;
    while case.python().lock().running().is_some() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(case.python_home.join("records").join("huragok.pid").exists(), "its lock is left behind");
    let record = case.python_servers();
    let said = case.take_over(&[case.python_home.to_str().unwrap()]);
    assert!(said.contains("which has gone") || said.contains("isn't running"), "{said}");
    case.taken_over(&record, None);
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn another_schema_draft_or_a_missing_servers_folder_is_refused_and_nothing_changes() {
    let Some(mut case) = Case::new("draft", &["Alpha"]) else { return };
    std::fs::write(case.python_home.join("engine").join("huragok").join("updates").join("rust_schema_1.sql"), "CREATE TABLE draft (x INTEGER);\n").unwrap();
    case.start_python();
    let record = case.wait_python_servers();
    let lock = case.python().lock();
    let before = case.host_files();
    let output = case.huragok(&["takeover", case.python_home.to_str().unwrap(), "--yes"], &[]);
    let said = Case::said(&output);
    assert!(!output.status.success() && said.contains("another draft") && said.contains("update the Python Huragok first"), "{said}");
    assert_eq!(case.python().lock(), lock, "the Python Huragok still runs, the same process");
    assert_eq!(case.python_servers(), record, "its servers as they were");
    assert!(!case.python_home.join("records").join("moved.json").exists(), "no marker");
    assert_eq!(case.host_files(), before);
    assert!(!case.data().join("huragok.db").exists() && !case.data().join("takeover.json").exists(), "nothing made");
    drop(case);

    // Its servers folder isn't where its settings say (moved by hand while it was stopped): refused as it's looked at
    let Some(case) = Case::new("moved", &["Alpha"]) else { return };
    let settings = case.python_home.join("settings.toml");
    let was = toml::Value::String(case.servers.display().to_string()).to_string();
    let now = toml::Value::String(case.root.join("servers-moved-away").display().to_string()).to_string();
    let text = std::fs::read_to_string(&settings).unwrap();
    assert!(text.contains(&was), "{text}");
    std::fs::write(&settings, text.replace(&was, &now)).unwrap();
    let output = case.huragok(&["takeover", case.python_home.to_str().unwrap(), "--yes"], &[]);
    let said = Case::said(&output);
    assert!(!output.status.success() && said.contains("isn't there"), "{said}");
    assert!(!case.python_home.join("records").join("moved.json").exists());
}

/// The points a kill can come between two steps of a takeover.
const POINTS: [&str; 10] = ["journal", "checked", "marker", "closed", "exported", "database", "adopting", "adopted", "item-off", "done"];

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn killed_at_each_step_a_second_run_finishes_it_and_rust_wrote_nothing_but_the_marker() {
    for point in POINTS {
        let Some(mut case) = Case::new(&format!("finish-{point}"), &["Alpha"]) else { return };
        let item = case.add_python_item();
        case.start_python();
        case.wait_python_servers();
        let output = case.huragok(&["takeover", case.python_home.to_str().unwrap(), "--yes"], &[("HURAGOK_TEST_TAKEOVER_DIE_AT", point)]);
        assert_eq!(output.status.code(), Some(137), "{point}: killed there\n{}", Case::said(&output));
        // From the moment the Python Huragok has stopped, the Rust Huragok writes nothing into its folder but the marker
        let stopped = case.python().lock().running().is_none();
        if stopped {
            case.python_ended();
        }
        let at_kill = stopped.then(|| case.python_files());
        let said = case.take_over(&[]);
        assert!(said.contains("stopped half way") || said.contains("Finishing"), "{point}: {said}");
        let record = case.python_servers();
        case.taken_over(&record, Some(&item));
        if let Some(at_kill) = at_kill {
            assert_eq!(case.python_files(), at_kill, "{point}: the Python folder as Python left it, apart from its marker");
        }
    }
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn killed_at_each_step_undo_gives_the_servers_back() {
    for point in POINTS {
        let Some(mut case) = Case::new(&format!("undo-{point}"), &["Alpha"]) else { return };
        let item = case.add_python_item();
        let bytes = std::fs::read(&item).unwrap();
        case.start_python();
        let record = case.wait_python_servers();
        let output = case.huragok(&["takeover", case.python_home.to_str().unwrap(), "--yes"], &[("HURAGOK_TEST_TAKEOVER_DIE_AT", point)]);
        assert_eq!(output.status.code(), Some(137), "{point}");
        let output = case.huragok(&["takeover", "--undo", "--yes"], &[]);
        let said = Case::said(&output);
        assert!(output.status.success(), "{point}: undo failed:\n{said}\n{}", case.python_out());
        let python_record = case.python_servers();
        for (name, (pid, _)) in &record {
            assert_eq!(python_record.get(name).map(|(p, _)| p), Some(pid), "{point}: {name} kept its process");
        }
        case.given_back(&record, Some((&item, &bytes)));
    }
}

#[test]
#[ignore = "real Python Huragok processes: tools/takeover-harness"]
fn take_over_undo_and_take_over_again_with_a_server_the_rust_huragok_started() {
    let Some(mut case) = Case::new("again", &["Alpha", "Bravo"]) else { return };
    let item = case.add_python_item();
    let bytes = std::fs::read(&item).unwrap();
    case.start_python();
    case.wait_python_servers();
    case.take_over(&[case.python_home.to_str().unwrap()]);
    let record = case.python_servers();
    case.taken_over(&record, Some(&item));
    // The Rust Huragok restarts Bravo: a process the Python Huragok never started
    let output = case.huragok(&["server", "restart", "Bravo", "--now"], &[]);
    assert!(output.status.success(), "{}", Case::said(&output));
    let old_bravo = record["Bravo"].0;
    let deadline = Instant::now() + PATIENCE;
    let new_bravo = loop {
        if let Some(rows) = case.rust_servers()
            && let Some(Some(pid)) = rows.get("Bravo")
            && *pid != old_bravo
        {
            break *pid;
        }
        assert!(Instant::now() < deadline, "Bravo didn't come back");
        std::thread::sleep(Duration::from_millis(250));
    };
    // Going back: the Python Huragok has Alpha as it left it and Bravo as the Rust Huragok started it
    let output = case.huragok(&["takeover", "--undo", "--yes"], &[]);
    let said = Case::said(&output);
    assert!(output.status.success() && said.contains("go back to the Python Huragok as its own"), "{said}\n{}", case.python_out());
    let mut back = record.clone();
    let created = case.python_servers()["Bravo"].1;
    back.insert("Bravo".into(), (new_bravo, created));
    case.given_back(&back, Some((&item, &bytes)));
    // And over again: the Rust Huragok takes Python's records as they are now
    let said = case.take_over(&[case.python_home.to_str().unwrap()]);
    assert!(said.contains("set aside"), "the database from the first takeover is kept aside:\n{said}");
    let record = case.python_servers();
    case.taken_over(&record, Some(&item));
    assert_eq!(case.wait_rust_servers()["Bravo"], new_bravo, "Bravo was never restarted going back and forth");
}
