//! `huragok selftest` end to end (D19): every step written with its time, a hidden stopped server started and
//! stopped, never a server that isn't hidden, and never a secret in the report.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const SECRET: &str = "e2e-secret-password-77";

struct World {
    root: PathBuf,
}

impl World {
    fn new(test: &str) -> World {
        let root = std::env::temp_dir().join("huragok-selftest-e2e").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("servers")).unwrap();
        World { root }
    }

    fn add_server(&self, name: &str, hidden: bool) {
        let port = free_port();
        let folder = self.root.join("servers").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), folder.join(program)).unwrap();
        // Halo 3's own files, as a real server's game folder has them (dummies: D22), so the stand-in raises no
        // game-files-missing
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        std::fs::write(folder.join("fake_rcon"), format!("{port} {SECRET}")).unwrap();
        let toml = format!(
            "[rcon]\npassword = \"{SECRET}\"\naddress = \"127.0.0.1\"\n\n[master]\nenabled = false\n\n[defaults]\nhidden = {hidden}\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"
        );
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    fn huragok(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_huragok"))
            .args(args)
            .arg("--data")
            .arg(self.root.join("data"))
            .arg("--servers")
            .arg(self.root.join("servers"))
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "300")
            // WSL's Ubuntu runs the tests as root: allowed here, never on a real install (selftest's own test)
            .env("HURAGOK_SELFTEST_ALLOW_ROOT", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = self.huragok(&["server", "stop", "all", "--now"]);
        let _ = self.huragok(&["stop"]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A port free on TCP and UDP, never one handed out before in this run (a server's isn't held until it starts).
fn free_port() -> u16 {
    static GIVEN: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    let mut given = GIVEN.lock().unwrap();
    let start = 46900 + (std::process::id() % 100) as u16;
    for offset in 0..200u16 {
        let port = 46900 + (start - 46900 + offset) % 200;
        if !given.contains(&port) && std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            given.push(port);
            return port;
        }
    }
    panic!("no free port in 46900-47099");
}

fn said(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !condition() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_self_test_checks_the_install_step_by_step_and_writes_a_report_with_no_secret() {
    let world = World::new("report");
    world.add_server("Alpha", true);
    world.add_server("Public", false);
    // Huragok up, both servers up, then stopped by hand (each stays stopped)
    let _ = world.huragok(&["server", "start", "all"]); // starts Huragok, which starts them itself
    wait_for("both up", || String::from_utf8_lossy(&world.huragok(&["status"]).stdout).matches("RUNNING").count() >= 2);
    assert!(world.huragok(&["server", "stop", "all", "--now"]).status.success());
    wait_for("both stopped", || {
        let status = String::from_utf8_lossy(&world.huragok(&["status"]).stdout).into_owned();
        status.matches("stopped").count() >= 2
    });
    let output = world.huragok(&["selftest"]);
    let text = said(&output);
    assert!(output.status.success(), "{text}");
    for step in [
        "the program",
        "the data folder",
        "the database",
        "the servers folder",
        "the game programs",
        "who it runs as",
        "starting by itself",
        "the local connection",
        "the firewall",
        "network listening",
        "a server started and stopped",
    ] {
        assert!(text.contains(&format!("  {step}: ")), "{step}: {text}");
    }
    // On a Mac the service keeps it awake while it runs (decided 26 December 2026): its caffeinate found by the self-test.
    // Only GitHub's Mac runs this half; elsewhere there's no such step
    if cfg!(target_os = "macos") {
        assert!(text.contains("OK    keeping the Mac awake: kept awake by caffeinate (process"), "the service keeps the Mac awake: {text}");
        assert!(text.contains("; its own settings: "), "{text}");
    } else {
        assert!(!text.contains("keeping the Mac awake"), "{text}");
    }
    assert!(text.contains("a server started and stopped: Alpha: up in"), "only the hidden one: {text}");
    assert!(text.contains("Alpha (port") && text.contains(", hidden)"), "{text}");
    assert!(text.contains("the database: ") && text.contains("check ok"), "{text}");
    let file = text.lines().find_map(|line| line.strip_prefix("The report: ")).expect("the report's place");
    let report = std::fs::read_to_string(file.trim()).unwrap();
    assert!(report.starts_with("Huragok ") && report.contains("] OK    the database: "), "{report}");
    assert!(!report.contains(SECRET) && !text.contains(SECRET), "never a secret");
    // The public one was never started
    let status = String::from_utf8_lossy(&world.huragok(&["status"]).stdout).into_owned();
    assert!(status.lines().any(|line| line.contains("Public") && line.contains("stopped")), "{status}");
}

#[test]
fn the_self_test_starts_no_server_that_isnt_hidden() {
    let world = World::new("public");
    world.add_server("Public", false);
    let _ = world.huragok(&["server", "start", "all"]); // starts Huragok, which starts them itself
    wait_for("it up", || String::from_utf8_lossy(&world.huragok(&["status"]).stdout).contains("RUNNING"));
    assert!(world.huragok(&["server", "stop", "all", "--now"]).status.success());
    let text = said(&world.huragok(&["selftest"]));
    assert!(text.contains("SKIP  a server started and stopped: no server marked `hidden = true` is stopped"), "{text}");
}

#[test]
fn the_self_test_names_the_default_entry_when_the_data_was_moved_and_named_by_where_it_went() {
    // The audit of 7 December 2026, G12: the window runs `huragok selftest --data <the folder it resolved>`; after
    // `huragok move-data` that's the moved-to folder, and the self-test looked for an entry named after it (hashed),
    // found none and said "off", though the default data folder's entry is the one that starts this Huragok
    let world = World::new("moved");
    let home = world.root.join("home");
    let local = home.join("local");
    let base = if cfg!(windows) { local.clone() } else if cfg!(target_os = "macos") { home.join("Library").join("Application Support") } else { home.join("share") };
    let default = base.join(if cfg!(any(windows, target_os = "macos")) { "Huragok" } else { "huragok" });
    let moved = world.root.join("moved data");
    std::fs::create_dir_all(&default).unwrap();
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::write(default.join(service::places::POINTER), format!("{}\n", moved.display())).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_huragok"))
            .args(args)
            .arg("--data")
            .arg(&moved)
            .arg("--servers")
            .arg(world.root.join("servers"))
            .env("LOCALAPPDATA", &local)
            .env("USERPROFILE", &home)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("share"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env("HURAGOK_SELFTEST_ALLOW_ROOT", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let text = said(&run(&["selftest"]));
    let _ = run(&["stop"]);
    let line = text.lines().find(|line| line.contains("  starting by itself: ")).unwrap_or_else(|| panic!("{text}"));
    let names = install::entry::names(&default.to_string_lossy(), true);
    let name = if cfg!(windows) { names.task } else if cfg!(target_os = "macos") { names.label } else { names.unit.trim_end_matches(".service").to_string() };
    let hashed = install::entry::names(&moved.to_string_lossy(), false);
    assert!(line.contains(&format!("({name})")), "the default data folder's entry: {line}");
    assert!(!line.contains(&hashed.task) && !line.contains(hashed.unit.trim_end_matches(".service")), "never one named after the moved-to folder: {line}");
}
