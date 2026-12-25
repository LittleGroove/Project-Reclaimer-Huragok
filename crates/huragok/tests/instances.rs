//! Two portable Huragoks at once, each an instance of its own (decided 2026-12-22: several
//! portable installs, each running its own Huragok, never in each other's way). Each is a portable folder made by `huragok install --portable --folder`, its program copied in, with a
//! stand-in server of its own in its own `huragok-servers`, every place on 127.0.0.1 and in this test's folder (its
//! home given as the environment, the system's tools only written down, the user's Path and Settings › Apps files of its
//! own). Neither sees, adopts, stops, warns about or writes into the other's servers, files, connection or entries, and
//! one pointed at the other's servers refuses, naming the one that has them.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use service::places::DataFolder;

/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(120);

fn huragok_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok"))
}

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199), apart from `service.rs`'s.
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    for offset in 0..300u16 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 46900 + ((std::process::id() % 97) as u16 + offset + step * 7) % 90;
        let tcp = std::net::TcpListener::bind(("127.0.0.1", port)).is_ok();
        let udp = std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok();
        if tcp && udp {
            return port;
        }
    }
    panic!("no free port in 46900-46989");
}

/// This test's world: its home, its portable folders, and every process seen (ended at the end, only those same ones).
struct World {
    root: PathBuf,
    seen: Vec<process::Process>,
}

impl World {
    fn new(test: &str) -> World {
        let root = std::env::temp_dir().join("huragok-instances").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        World { root, seen: Vec::new() }
    }

    fn folder(&self, name: &str) -> PathBuf {
        service::places::plain(&self.root.join(name))
    }

    fn program(&self, name: &str) -> PathBuf {
        install::setup::portable_program(&self.folder(name), install::entry::System::this())
    }

    fn data(&self, name: &str) -> DataFolder {
        DataFolder::new(&self.folder(name).join("huragok-data"))
    }

    fn servers(&self, name: &str) -> PathBuf {
        self.folder(name).join("huragok-servers")
    }

    /// `program` with `args`, in this world's environment.
    fn run(&self, program: &Path, args: &[&str]) -> Output {
        let home = self.root.join("home");
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .env("LOCALAPPDATA", home.join("local"))
            .env("APPDATA", home.join("roaming"))
            .env("USERPROFILE", &home)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("share"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("HURAGOK_TEST_SYSTEM_TOOLS", self.root.join("system-tools.txt"))
            .env("HURAGOK_TEST_USER_PATH", self.root.join("user-path.txt"))
            .env("HURAGOK_TEST_APPS", self.root.join("apps"))
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "600")
            .output()
            .unwrap()
    }

    /// `run`, which must work: what it said.
    fn ok(&self, program: &Path, args: &[&str]) -> String {
        let output = self.run(program, args);
        let text = said(&output);
        assert!(output.status.success(), "{} {args:?}: {text}", program.display());
        text
    }

    /// A server folder as `dedicated init` makes it, the stand-in its program, in `name`'s servers folder.
    fn add_server(&self, name: &str, server: &str) {
        let folder = self.servers(name).join(server);
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), folder.join(program)).unwrap();
        let port = free_port();
        // A stats service of its own (never reached: no game is played), so Huragok's stats relay stands between them
        let toml = format!("stats_server = \"http://127.0.0.1:9\"\n\n[master]\nenabled = false\n\n[[server]]\nname = \"{server}\"\nport = {port}\n");
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    /// `name`'s Huragok's status, once it answers; every process in it kept to end at the end.
    fn status(&mut self, name: &str) -> Option<Value> {
        let output = self.run(&self.program(name), &["status", "--json"]);
        if !output.status.success() {
            return None;
        }
        let reply: Value = serde_json::from_slice(&output.stdout).ok()?;
        let status = reply.get("status")?.clone();
        let pids: Vec<u32> = std::iter::once(status["pid"].as_u64())
            .chain(status["rows"].as_array().into_iter().flatten().map(|row| row["pid"].as_u64()))
            .flatten()
            .map(|pid| pid as u32)
            .collect();
        for pid in pids {
            if let Some(started) = process::ProcessTable::of(&[pid]).process(pid)
                && !self.seen.contains(&started)
            {
                self.seen.push(started);
            }
        }
        Some(status)
    }

    /// Waits for `name`'s server `server` to run: its row.
    fn running(&mut self, name: &str, server: &str) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(row) = self.status(name).and_then(|status| status["rows"].as_array()?.iter().find(|row| row["name"] == server).cloned())
                && row["phase"] == "running"
                && row["pid"].is_u64()
            {
                return row;
            }
            assert!(Instant::now() < deadline, "waited {} s for {name}'s {server} to run", PATIENCE.as_secs());
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        for name in ["One", "Two"] {
            let program = self.program(name);
            if program.is_file() {
                let _ = self.run(&program, &["stop"]);
            }
        }
        for known in self.seen.iter().rev() {
            process::kill_tree(*known); // only if that same process still runs
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn said(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn names(status: &Value) -> Vec<String> {
    status["rows"].as_array().into_iter().flatten().filter_map(|row| row["name"].as_str().map(str::to_string)).collect()
}

fn alive(pid: u64) -> bool {
    let pid = pid as u32;
    process::ProcessTable::of(&[pid]).started(pid).is_some()
}

#[test]
fn two_portable_huragoks_run_side_by_side_and_neither_touches_the_others_servers() {
    let mut world = World::new("side-by-side");
    // Two portable folders, each with a server of its own
    for (name, server) in [("One", "Alpha"), ("Two", "Bravo")] {
        let folder = world.folder(name);
        world.ok(&huragok_exe(), &["install", "--portable", "--folder", &folder.to_string_lossy(), "--yes"]);
        assert!(world.program(name).is_file() && world.data(name).database().is_file(), "{name}");
        world.add_server(name, server);
    }
    // Both started, each from its own folder's program, at once
    let (one, two) = (world.program("One"), world.program("Two"));
    world.ok(&one, &["server", "start", "all"]);
    world.ok(&two, &["server", "start", "all"]);
    let alpha = world.running("One", "Alpha");
    let bravo = world.running("Two", "Bravo");
    let (status_one, status_two) = (world.status("One").unwrap(), world.status("Two").unwrap());
    // Each sees only its own servers, in its own folders, through its own connection
    assert_eq!(names(&status_one), ["Alpha"], "{status_one}");
    assert_eq!(names(&status_two), ["Bravo"], "{status_two}");
    assert_eq!(status_one["data"].as_str().map(PathBuf::from), Some(world.data("One").root().to_path_buf()));
    assert_eq!(status_two["servers_folder"].as_str().map(PathBuf::from), Some(service::places::plain(&world.servers("Two"))));
    assert_ne!(status_one["pid"], status_two["pid"], "two services");
    assert_ne!(world.data("One").connection(), world.data("Two").connection(), "two local connections");
    let (names_one, names_two) = (
        install::entry::names(&world.data("One").root().to_string_lossy(), false),
        install::entry::names(&world.data("Two").root().to_string_lossy(), false),
    );
    assert!(names_one.task != names_two.task && names_one.unit != names_two.unit && names_one.label != names_two.label, "two entries for starting by itself");
    // Each servers folder claimed by its own Huragok
    for name in ["One", "Two"] {
        let claimant = service::claim::claimant(&world.servers(name)).map(|data| service::places::plain(&data));
        assert_eq!(claimant.as_deref(), Some(world.data(name).root()), "{name}");
    }
    // Two stopped: One and its server go on, Two's server keeps running (stop means stop, the servers keep running)
    world.ok(&two, &["stop"]);
    assert!(alive(alpha["pid"].as_u64().unwrap()) && alive(bravo["pid"].as_u64().unwrap()));
    assert_eq!(world.running("One", "Alpha")["pid"], alpha["pid"], "One's server untouched");
    // Two pointed at One's servers: refused, naming One, and nothing of One's touched
    let output = world.run(&two, &["move-servers", &world.servers("One").to_string_lossy(), "--as-is"]);
    let text = said(&output);
    assert!(!output.status.success() && text.contains("another Huragok's") && text.contains(&world.data("One").root().display().to_string()), "{text}");
    let output = world.run(&two, &["service", "--servers", &world.servers("One").to_string_lossy()]);
    let text = said(&output);
    assert!(!output.status.success() && text.contains("another Huragok's") && text.contains("it's running now"), "{text}");
    let after = world.running("One", "Alpha");
    assert_eq!(after["pid"], alpha["pid"], "One's server never stopped, restarted or picked up by Two");
    assert_eq!(names(&world.status("One").unwrap()), ["Alpha"]);
    // Nothing of either in the other's data folder: each database knows its own server alone, each spool is its own
    for (name, server, other) in [("One", "Alpha", "Bravo"), ("Two", "Bravo", "Alpha")] {
        let db = db::Db::open(&world.data(name).database()).unwrap();
        let known: Vec<String> = db.conn().prepare("SELECT name FROM servers").unwrap().query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(known, [server], "{name} knows {other} not at all");
    }
    // Their stats relays on ports of their own (each Huragok starts looking from its own data folder)
    let relay = |name: &str| -> Option<i64> {
        let db = db::Db::open(&world.data(name).database()).unwrap();
        db.conn().query_row("SELECT port FROM stats_relay", [], |row| row.get::<_, Option<i64>>(0)).ok().flatten()
    };
    let deadline = Instant::now() + PATIENCE;
    while relay("One").is_none() || relay("Two").is_none() {
        assert!(Instant::now() < deadline, "the stats relays never listened");
        std::thread::sleep(Duration::from_millis(200));
    }
    let (port_one, port_two) = (relay("One"), relay("Two"));
    assert!(port_one.is_some() && port_two.is_some() && port_one != port_two, "{port_one:?} {port_two:?}");
    // Two started again: its own server picked up where it runs, One's left alone
    world.ok(&two, &["server", "start", "all"]);
    assert_eq!(world.running("Two", "Bravo")["pid"], bravo["pid"], "Two's own server, the same process");
    assert_eq!(world.running("One", "Alpha")["pid"], alpha["pid"]);
}
