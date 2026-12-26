//! Huragok keeping itself well (D19), end to end through the real program: a panic on a thread of its own, or its loop
//! not answering, makes it write down why and start afresh as a new process, which picks the servers up again; a loop
//! of fresh starts stays down and says why. The crash and the deafness are the stand-in's test hooks
//! (`HURAGOK_TEST_PANIC_WHEN`, `HURAGOK_TEST_PANIC_AFTER`, `HURAGOK_TEST_DEAF`, `HURAGOK_TEST_DEAF_WHEN`), built only
//! into the tests' program, as are the hold on a copy's end (`HURAGOK_TEST_END_WHEN`) and a fresh copy's limit
//! (`HURAGOK_TEST_LOCK_WAIT_MS`). Every wait is on a condition, and every crash and deafness comes when the test says
//! or once the copy answers, never by a clock a slow start could outrun (K3, 23 December 2026).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(120);

fn huragok_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok"))
}

struct World {
    root: PathBuf,
    /// The services this test started itself (each ends on its own: waited for as the test ends).
    started: std::cell::RefCell<Vec<std::process::Child>>,
}

impl World {
    fn new(test: &str) -> World {
        let root = std::env::temp_dir().join("huragok-keeper-e2e").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("servers")).unwrap();
        World { root, started: std::cell::RefCell::new(Vec::new()) }
    }

    fn data(&self) -> String {
        self.root.join("data").to_string_lossy().into_owned()
    }

    fn servers(&self) -> String {
        self.root.join("servers").to_string_lossy().into_owned()
    }

    /// A server whose program is the stand-in, kept up by this test's process (not by the service, which ends).
    fn add_server(&self, name: &str) {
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
        let toml = format!("[master]\nenabled = false\n\n[[server]]\nname = \"{name}\"\nport = {port}\n");
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(huragok_exe());
        command
            .args(args)
            .arg("--data")
            .arg(self.data())
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "300")
            .stdin(Stdio::null());
        command
    }

    fn huragok(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// The service, started as `huragok service` with these test hooks: its process number.
    fn start(&self, hooks: &[(&str, &str)]) -> u32 {
        let mut command = self.command(&["service", "--servers", &self.servers()]);
        for (name, value) in hooks {
            command.env(name, value);
        }
        let child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let pid = child.id();
        self.started.borrow_mut().push(child);
        pid
    }

    fn startup_log(&self) -> String {
        std::fs::read_to_string(self.root.join("data").join("startup.log")).unwrap_or_default()
    }

    /// The status as JSON, if Huragok answers.
    fn status(&self) -> Option<serde_json::Value> {
        let output = self.huragok(&["status", "--json"]);
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice::<serde_json::Value>(&output.stdout).ok().map(|reply| reply["status"].clone())
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = self.huragok(&["server", "stop", "all", "--now", "--servers", &self.servers()]);
        let _ = self.huragok(&["stop"]);
        for mut child in self.started.borrow_mut().drain(..) {
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn free_port() -> u16 {
    for port in 46900..47100u16 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 46900-47099");
}

/// Waits for `condition`, at most [`PATIENCE`]; past it, fails with the world's startup log, which says what each copy
/// did (a fresh copy that never answered on GitHub's Windows builder, 26 December 2026, said nothing more).
fn wait_for(world: &World, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !condition() {
        assert!(Instant::now() < deadline, "waited {} s for {what}; the startup log:\n{}", PATIENCE.as_secs(), world.startup_log());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The service's process, and Alpha's while it runs.
fn pids(status: &serde_json::Value) -> (u64, Option<u64>) {
    let alpha = status["rows"].as_array().and_then(|rows| rows.first()).filter(|row| row["phase"] == "running").and_then(|row| row["pid"].as_u64());
    (status["pid"].as_u64().unwrap_or(0), alpha)
}

fn held(data: &Path) -> bool {
    service::lock::held(&service::DataFolder::new(data))
}

#[test]
fn a_panic_starts_huragok_afresh_and_its_servers_are_picked_up_again() {
    let world = World::new("panic");
    world.add_server("Alpha");
    // The panic comes once this test has seen the first copy run Alpha: 6 s after the start, as it was, a cold start on
    // WSL hadn't got there yet, the fresh copy started Alpha, and its number was taken for the first copy's, so the test
    // waited for another (23 December 2026)
    let panic_now = world.root.join("panic now");
    let started = world.start(&[("HURAGOK_TEST_PANIC_WHEN", panic_now.to_string_lossy().as_ref())]);
    wait_for(&world, "Alpha to run", || world.status().is_some_and(|status| pids(&status).1.is_some()));
    let (first, alpha) = pids(&world.status().unwrap());
    assert_eq!(first, u64::from(started), "the copy this test started runs Alpha");
    std::fs::write(&panic_now, b"").unwrap();
    // The panic: written down, a fresh copy started, this one gone
    wait_for(&world, "a fresh copy to answer", || world.status().is_some_and(|status| pids(&status).0 != first && pids(&status).0 != 0));
    let log = world.startup_log();
    assert!(log.contains("HRGK crashed: ") && log.contains("a test's panic"), "{log}");
    assert!(log.contains("a panic: Huragok starts afresh; the servers keep running and are picked up again"), "{log}");
    // Alpha never stopped: the same process, picked up again
    wait_for(&world, "Alpha picked up again", || world.status().is_some_and(|status| pids(&status).1.is_some()));
    assert_eq!(pids(&world.status().unwrap()).1, alpha, "the same server process");
    // Stop means stop: the fresh copy stops for good when asked
    assert!(world.huragok(&["server", "stop", "all", "--now"]).status.success());
    assert!(world.huragok(&["stop"]).status.success());
    assert!(!held(&world.root.join("data")));
}

/// The copy before holds the data folder past the fresh copy's limit, as a thread in a disk's wait (or on a network
/// drive that has gone) keeps a process from ending: the fresh copy waits for it however long, says so, and takes over
/// once it has ended. It gave up at its limit, counted from its own start, and ended quietly; then the copy before
/// ended, and Huragok was down with nothing said (K1, 23 December 2026). The hold is `HURAGOK_TEST_END_WHEN`.
#[test]
fn a_fresh_copy_waits_for_the_one_before_it_to_end_however_long() {
    let world = World::new("handover");
    let (panic_now, end_now) = (world.root.join("panic now"), world.root.join("end now"));
    let first = world.start(&[
        ("HURAGOK_TEST_PANIC_WHEN", panic_now.to_string_lossy().as_ref()),
        ("HURAGOK_TEST_END_WHEN", end_now.to_string_lossy().as_ref()),
        ("HURAGOK_TEST_LOCK_WAIT_MS", "1000"),
    ]);
    let first = u64::from(first);
    wait_for(&world, "the first copy to answer", || world.status().is_some_and(|status| pids(&status).0 == first));
    std::fs::write(&panic_now, b"").unwrap();
    wait_for(&world, "the fresh start", || world.startup_log().contains("a panic: Huragok starts afresh"));
    // Held past the fresh copy's limit, many times over: it waits, and says so once
    wait_for(&world, "the fresh copy to say it waits", || {
        let log = world.startup_log();
        assert!(!log.contains("HRGK not started"), "it gave up while the copy before ran: {log}");
        log.contains(&format!("waiting for process {first}, "))
    });
    std::thread::sleep(Duration::from_secs(4));
    let log = world.startup_log();
    assert!(!log.contains("not started"), "it never gave up while the copy before ran: {log}");
    assert_eq!(log.matches("waiting for process").count(), 1, "said once: {log}");
    assert_eq!(world.status().map(|status| pids(&status).0), Some(first), "the copy before still runs");
    // It ends: the fresh copy takes over
    std::fs::write(&end_now, b"").unwrap();
    wait_for(&world, "the fresh copy to answer", || world.status().is_some_and(|status| pids(&status).0 != first && pids(&status).0 != 0));
    let log = world.startup_log();
    assert!(log.contains(&format!("process {first} has ended, after ")) && log.contains(" s: this copy starts"), "{log}");
}

/// The copy before has gone already and the data folder is still held (another Huragok has it): the fresh copy's limit
/// applies, from its start. It gives up saying why in the startup log, and ends with a failure, never the quiet 0 of a
/// start by the system that finds Huragok running (K1).
#[test]
fn a_fresh_copy_whose_copy_before_has_gone_gives_up_at_its_limit_and_says_why() {
    let world = World::new("gone");
    let running = u64::from(world.start(&[]));
    wait_for(&world, "Huragok to answer", || world.status().is_some_and(|status| pids(&status).0 == running));
    // A process that has ended (kept, so its number isn't given to another meanwhile)
    let mut gone = Command::new(huragok_exe()).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let before = gone.id();
    gone.wait().unwrap();
    let output = world
        .command(&["service", "--servers", &world.servers(), "--autostarted", "--after", &before.to_string()])
        .env("HURAGOK_TEST_LOCK_WAIT_MS", "1000")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "a failed start: {said}");
    let log = world.startup_log();
    assert!(log.contains(&format!("HRGK not started: the data folder is still held 1 s after process {before}, the Huragok this copy was started in place of, ended")), "{log}");
    assert!(said.contains("Huragok couldn't start: the data folder is still held 1 s after process"), "{said}");
    assert_eq!(world.status().map(|status| pids(&status).0), Some(running), "the Huragok running is untouched");
    drop(gone);
}

/// The copy before has ended and its number is another process's by the fresh copy's first look (Windows hands numbers
/// out again soonest; here this very test, running, named with another birth than its own). The fresh copy never waits
/// on that stranger: the data folder still held (by another Huragok), it gives up at its limit and says why. Before, it
/// waited for as long as the stranger ran (decided 24 December 2026). `--after` takes the number and the birth.
#[test]
fn a_fresh_copy_never_waits_on_a_stranger_given_the_copy_befores_number() {
    let world = World::new("stranger");
    let running = u64::from(world.start(&[]));
    wait_for(&world, "Huragok to answer", || world.status().is_some_and(|status| pids(&status).0 == running));
    let me = std::process::id();
    let other = match process::ProcessTable::of(&[me]).birth(me).expect("this test's own birth") {
        process::Birth::Windows { created } => process::Birth::Windows { created: created - 1 },
        process::Birth::Linux { boot, ticks } => process::Birth::Linux { boot, ticks: ticks.saturating_sub(1) },
        process::Birth::MacOs { seconds } => process::Birth::MacOs { seconds: seconds - 1 },
    };
    let after = format!("{me}@{other}");
    let mut child = world
        .command(&["service", "--servers", &world.servers(), "--autostarted", "--after", &after])
        .env("HURAGOK_TEST_LOCK_WAIT_MS", "1000")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It must end by itself: one still waiting on the stranger is ended and said
    let deadline = Instant::now() + PATIENCE;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the fresh copy waited {} s on a stranger with the copy before's number: {}", PATIENCE.as_secs(), world.startup_log());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "a failed start: {said}");
    let log = world.startup_log();
    assert!(log.contains(&format!("HRGK not started: the data folder is still held 1 s after process {me}, the Huragok this copy was started in place of, ended")), "{log}");
    assert!(!log.contains(&format!("waiting for process {me}")), "never waited on it: {log}");
    assert_eq!(world.status().map(|status| pids(&status).0), Some(running), "the Huragok running is untouched");
    // Anything else after --after is refused before anything starts
    let output = world.huragok(&["service", "--servers", &world.servers(), "--after", &format!("{me}@somewhere")]);
    assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--after takes a process number, and its birth after an @"));
}

#[test]
fn a_loop_of_fresh_starts_stays_down_and_says_why() {
    let world = World::new("loop");
    // Each copy panics a second after it first answers (before its keeper was set, a panic ended only its thread)
    world.start(&[("HURAGOK_TEST_PANIC_AFTER", "1"), ("HURAGOK_TEST_PANIC_ALWAYS", "1")]);
    wait_for(&world, "Huragok to give up", || world.startup_log().contains("HURAGOK IS STAYING DOWN"));
    let log = world.startup_log();
    assert_eq!(log.matches("Huragok starts afresh").count(), 2, "two fresh starts, the third not made: {log}");
    assert!(log.contains("it has started afresh 2 times in the last 10 minutes"), "{log}");
    wait_for(&world, "the last copy to end", || !held(&world.root.join("data")));
    assert!(world.status().is_none(), "down, and staying down");
}

#[test]
fn a_loop_that_stops_answering_starts_huragok_afresh() {
    let world = World::new("stuck");
    world.start(&[("HURAGOK_TEST_DEAF", "1"), ("HURAGOK_TEST_STUCK_MS", "1500")]);
    wait_for(&world, "Huragok to start afresh", || world.startup_log().contains("Huragok starts afresh"));
    let log = world.startup_log();
    // However late the look that found it came (a starved machine's), past the limit
    let silent = log.split("its own loop hasn't answered for ").nth(1).and_then(|rest| rest.split(" s (stuck)").next());
    assert!(silent.and_then(|seconds| seconds.parse::<u64>().ok()).is_some_and(|seconds| seconds >= 1), "{log}");
    // Every copy is deaf in this test: the loop guard ends it
    wait_for(&world, "Huragok to give up", || world.startup_log().contains("HURAGOK IS STAYING DOWN"));
    wait_for(&world, "the last copy to end", || !held(&world.root.join("data")));
}

#[test]
fn a_stop_is_never_taken_for_a_stuck_loop() {
    let world = World::new("stop");
    // Its loop answers its keeper until the stop, then never: a starved machine's own asking, with this short limit,
    // could go unanswered before the stop (K3)
    let deaf_now = world.root.join("deaf now");
    world.start(&[("HURAGOK_TEST_STUCK_MS", "1500"), ("HURAGOK_TEST_DEAF_WHEN", deaf_now.to_string_lossy().as_ref())]);
    wait_for(&world, "Huragok to answer", || world.status().is_some());
    assert!(world.huragok(&["stop"]).status.success());
    std::fs::write(&deaf_now, b"").unwrap();
    wait_for(&world, "it to end", || !held(&world.root.join("data")));
    // Well past the stuck limit: nothing came back
    let quiet = Instant::now() + Duration::from_millis(4000);
    while Instant::now() < quiet {
        assert!(world.status().is_none(), "a stop is a stop: {}", world.startup_log());
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(!world.startup_log().contains("starts afresh"), "{}", world.startup_log());
}
