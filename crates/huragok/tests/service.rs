//! The whole service, end to end, as a host uses it: through the `huragok` commands, against the stand-in server
//! (`process::stand_in`, here as `huragok-stand-in`, copied into each server folder as the program). Every wait is on a
//! condition, looked at every 100 ms up to a generous limit (CI runners can be slow); never a fixed sleep.
//!
//! The stand-ins watch this test's process (`HURAGOK_STAND_IN_WATCH`, inherited through the service), not the service
//! that starts them: the service stops in the middle of the test and its servers must keep running.

use std::path::{Path, PathBuf};
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use db::Db;
use db::rusqlite::params;
use serde_json::Value;

/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(120);

fn huragok_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok"))
}

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok-stand-in"))
}

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199).
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let start = 46500 + (std::process::id() % 300) as u16;
    for offset in 0..300u16 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 46500 + (start - 46500 + offset + step * 7) % 400;
        let tcp = std::net::TcpListener::bind(("127.0.0.1", port)).is_ok();
        let udp = std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok();
        if tcp && udp {
            return port;
        }
    }
    panic!("no free port in 46500-46899");
}

/// A test's own data folder and servers folder; on drop, Huragok is stopped and everything it ran is ended.
struct Install {
    root: PathBuf,
    /// Every process seen, with its start time: only that same process is ever ended (X3).
    seen: Vec<process::Process>,
}

impl Install {
    fn new(test: &str) -> Install {
        let root = std::env::temp_dir().join("huragok-e2e").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("servers")).unwrap();
        Install { root, seen: Vec::new() }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn servers(&self) -> PathBuf {
        self.root.join("servers")
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.servers().join(name)
    }

    /// A server folder as `dedicated init` makes it, with the stand-in as its program; with a console or without.
    fn add_server(&self, name: &str, console: bool) -> u16 {
        let port = free_port();
        let folder = self.folder(name);
        std::fs::create_dir_all(&folder).unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(fake(), folder.join(program)).unwrap();
        // Halo 3's own files, as a real server's game folder has them (dummies: D22), so the stand-in raises no
        // game-files-missing
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        let mut toml = String::new();
        if console {
            toml.push_str("[rcon]\npassword = \"e2e-password-1\"\naddress = \"127.0.0.1\"\n\n");
            std::fs::write(folder.join("fake_rcon"), format!("{port} e2e-password-1")).unwrap();
        }
        toml.push_str(&format!("[master]\nenabled = false\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"));
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
        port
    }

    /// Settings rows, written before the service starts (it reads them as it starts).
    fn settings(&self, rows: &[(&str, &str)]) {
        let db = Db::open(&self.data().join("huragok.db")).unwrap();
        for (key, value) in rows {
            db.conn()
                .execute("INSERT INTO settings (scope, key, value, changed) VALUES ('', ?1, ?2, 0)", params![key, value])
                .unwrap();
        }
    }

    /// Runs a command and reads its output, as a caller piping it would: the command must end, and nothing it
    /// started (the service, its servers) may hold its output open after it has.
    fn run(&self, args: &[&str]) -> Output {
        self.run_fed(args, None)
    }

    /// [`Install::run`], with `input` on its standard input (a token pasted on the next line).
    fn run_fed(&self, args: &[&str], input: Option<&str>) -> Output {
        let mut child = Command::new(huragok_exe())
            .args(args)
            .arg("--data")
            .arg(self.data())
            .arg("--servers")
            .arg(self.servers())
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "900")
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("huragok runs");
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            use std::io::Write;
            stdin.write_all(input.as_bytes()).unwrap();
        }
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
        let deadline = Instant::now() + PATIENCE;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!("huragok {args:?} didn't end within {} s", PATIENCE.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut read = [Vec::new(), Vec::new()];
        for _ in 0..2 {
            let (which, bytes) = rx.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| {
                panic!("huragok {args:?} ended, but something it started holds its output open (Windows' inherited handles)")
            });
            read[which] = bytes;
        }
        let [stdout, stderr] = read;
        Output { status, stdout, stderr }
    }

    /// Runs a command that must succeed; its output.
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
        if let Some(pid) = status.get("pid").and_then(Value::as_u64) {
            self.remember(pid as u32);
        }
        for row in status["rows"].as_array().into_iter().flatten() {
            if let Some(pid) = row.get("pid").and_then(Value::as_u64) {
                self.remember(pid as u32);
            }
        }
        Some(status)
    }

    fn remember(&mut self, pid: u32) {
        if self.seen.iter().any(|known| known.pid == pid) {
            return;
        }
        if let Some(process) = process::ProcessTable::of(&[pid]).process(pid) {
            self.seen.push(process);
        }
    }

    /// A server's row in `status`, once the service answers.
    fn row(&mut self, name: &str) -> Option<Value> {
        let status = self.status()?;
        status["rows"].as_array()?.iter().find(|row| row["name"] == name).cloned()
    }

    /// Waits until `wanted` holds for the server's row; the row it held for.
    fn wait_row(&mut self, name: &str, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + PATIENCE;
        let mut last = None;
        loop {
            if let Some(row) = self.row(name) {
                if wanted(&row) {
                    return row;
                }
                last = Some(row);
            }
            assert!(Instant::now() < deadline, "waited {} s for {name} {what}; last: {last:?}", PATIENCE.as_secs());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn db(&self) -> Db {
        Db::open(&self.data().join("huragok.db")).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.db().conn().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn lock_held(&self) -> bool {
        service::lock::held(&service::DataFolder::new(&self.data()))
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        if self.lock_held() {
            let _ = self.run(&["stop"]);
        }
        for known in self.seen.iter().rev() {
            process::kill_tree(*known); // only if that same process still runs
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn alive(pid: u64) -> bool {
    let pid = pid as u32;
    process::ProcessTable::of(&[pid]).started(pid).is_some()
}

fn running(row: &Value) -> bool {
    row["phase"] == "running" && row["pid"].is_u64()
}

fn pid(row: &Value) -> u64 {
    row["pid"].as_u64().expect("a process")
}

#[test]
fn servers_are_started_crash_and_come_back_restart_outlive_huragok_and_are_picked_up_again() {
    let mut install = Install::new("whole");
    install.add_server("Alpha", true);
    install.add_server("Bravo", false);
    install.settings(&[("restarts.backoff_seconds", "[1]")]);

    // A4: a command starts the service when it isn't running, then asks it
    let said = install.ok(&["server", "start", "Alpha"]);
    assert!(said.contains("Alpha:"), "{said}");
    let alpha = install.wait_row("Alpha", "up, its console signed in and its players read", |row| {
        running(row) && row["console"] == "connected" && row["players"] == 0
    });
    let first = pid(&alpha);
    install.wait_row("Bravo", "up through its status.json", |row| running(row) && row["console"] == "none (status.json)");

    // Known by its stats key once the program has made one (by its folder until then)
    let deadline = Instant::now() + PATIENCE;
    while install.count("SELECT count(*) FROM servers WHERE stats_key LIKE 'stand-in-%'") < 2 {
        assert!(Instant::now() < deadline, "the stats keys were never recorded");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(install.count("SELECT count(*) FROM servers"), 2, "one row each, never a second for a key appearing");

    // A crash: it backs off and comes back as a new process
    std::fs::write(install.folder("Alpha").join("fake_crash_once"), "").unwrap();
    let back = install.wait_row("Alpha", "back after its crash", |row| running(row) && pid(row) != first);
    let second = pid(&back);
    assert!(install.count("SELECT count(*) FROM events WHERE kind = 'crash' AND part = 'SUPT'") >= 1);
    assert!(install.count("SELECT count(*) FROM events WHERE text LIKE 'trying again in 1s%'") >= 1);

    // A restart: stopped cleanly (Ctrl+Break or SIGINT), started again. Answered once its check passed (decided 24
    // December 2026), exit 0
    let said = install.ok(&["server", "restart", "Alpha", "--now", "--reason", "an e2e restart"]);
    assert!(said.contains("Alpha: `dedicated check` found nothing wrong in its settings: restarting now"), "{said}");
    let restarted =
        install.wait_row("Alpha", "back after its restart", |row| running(row) && pid(row) != second && row["console"] == "connected");
    let third = pid(&restarted);
    assert!(install.count("SELECT count(*) FROM events WHERE kind = 'restart' AND text LIKE '%an e2e restart%'") >= 1);
    let bravo = pid(&install.wait_row("Bravo", "up", running));

    // `huragok stop`: Huragok closes, the servers keep running (A1), their processes kept to pick up
    let said = install.ok(&["stop"]);
    assert!(said.contains("2 servers keep running") && said.contains("Huragok has stopped"), "{said}");
    assert!(!install.lock_held());
    assert!(alive(third) && alive(bravo), "the servers outlive Huragok");
    assert_eq!(install.count("SELECT count(*) FROM server_process"), 2);
    assert_eq!(install.count("SELECT count(*) FROM server_process WHERE birth IS NOT NULL"), 2, "each known by its birth");
    let output = install.run(&["status"]);
    assert_eq!(output.status.code(), Some(5), "status says it isn't running");
    assert!(String::from_utf8_lossy(&output.stderr).contains("isn't running"));
    // Bravo's row as schema 11 left it: no birth, its start on the wall clock alone. Not on Linux: there a start time
    // is worked out from the boot time, which WSL's clock corrections move between two programs (6 s in 45 s under
    // load, 4 December 2026), so a row with no birth can miss there, as every row could before schema 12; on Linux the
    // fallback is held within one program (`picking_up::a_row_with_no_birth_is_picked_up_…`)
    let old_row = !cfg!(target_os = "linux");
    let bravo_birth: String = install.db().conn().query_row("SELECT p.birth FROM server_process p JOIN servers s ON s.id = p.server WHERE s.name = 'Bravo'", [], |r| r.get(0)).unwrap();
    if old_row {
        install.db().conn().execute("UPDATE server_process SET birth = NULL WHERE server = (SELECT id FROM servers WHERE name = 'Bravo')", []).unwrap();
    }
    // Alpha's start on the wall clock an hour out, as a clock correction between two Huragoks can leave it on Linux:
    // its birth is what it's known by
    install.db().conn().execute("UPDATE server_process SET create_time = create_time - 3600 WHERE server = (SELECT id FROM servers WHERE name = 'Alpha')", []).unwrap();

    // The next start picks them up by number and birth (X3): the same processes, never second copies; a row from
    // before by its start time, once, and its birth written in
    install.ok(&["server", "start", "Alpha"]);
    let adopted = install.wait_row("Alpha", "picked up", |row| running(row) && row["console"] == "connected");
    assert_eq!(pid(&adopted), third, "the same process, picked up");
    assert_eq!(pid(&install.wait_row("Bravo", "picked up", running)), bravo);
    assert!(install.count("SELECT count(*) FROM events WHERE text LIKE 'already running as process%'") >= 2);
    let written: String = install.db().conn().query_row("SELECT p.birth FROM server_process p JOIN servers s ON s.id = p.server WHERE s.name = 'Bravo'", [], |r| r.get(0)).unwrap();
    assert_eq!(written, bravo_birth, "its birth written in again");

    // Stopping every server ends them; then Huragok
    let said = install.ok(&["server", "stop", "all", "--now"]);
    assert!(said.contains("Alpha:") && said.contains("Bravo:"), "{said}");
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.wait_row("Bravo", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    let deadline = Instant::now() + PATIENCE;
    while alive(third) || alive(bravo) {
        assert!(Instant::now() < deadline, "the servers' processes never ended");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(install.count("SELECT count(*) FROM server_process"), 0);
    install.ok(&["stop"]);
    assert_eq!(install.count("SELECT count(*) FROM server_state WHERE wanted = 1"), 0, "stopped by a person: kept so");
    assert!(install.count("SELECT count(*) FROM events WHERE kind = 'service.start' AND part = 'HRGK'") >= 2);
}

/// The undo's question, answered without asking: the answer on a line of its own, never run into the question (the
/// hands-on takeover test, 24 December 2026: "…and the Python Huragok starts yes (--yes)").
#[test]
fn the_undos_question_answered_without_asking_has_its_answer_on_a_line_of_its_own() {
    let install = Install::new("undo-asked");
    let python = install.root.join("HuragokPython");
    std::fs::create_dir_all(&python).unwrap();
    // A takeover stopped half way (its journal names the Python folder): nobody to answer, so nothing is done
    std::fs::write(install.data().join("takeover.json"), serde_json::json!({"python": python.display().to_string()}).to_string()).unwrap();
    let output = install.run(&["takeover", "--undo"]);
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "{said}{}", String::from_utf8_lossy(&output.stderr));
    let lines: Vec<&str> = said.lines().collect();
    let at = lines.iter().position(|line| line.starts_with("Give the servers back to the Python Huragok in")).expect(&said);
    assert!(lines[at].ends_with("and the Python Huragok starts."), "{said}");
    assert!(lines.get(at + 1).is_some_and(|line| line.starts_with("  Nobody is here to answer, so nothing was changed")), "{said}");
    assert!(install.data().join("takeover.json").exists() && python.is_dir(), "nothing done");
}

/// Waits until `sql` counts at least one row.
fn wait_count(install: &Install, what: &str, sql: &str) {
    let deadline = Instant::now() + PATIENCE;
    while install.count(sql) < 1 {
        assert!(Instant::now() < deadline, "waited {} s for {what}", PATIENCE.as_secs());
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn a_restart_checks_the_servers_file_and_saves_its_game_first_and_a_broken_file_keeps_it_running() {
    // Restart safety (D41): `dedicated check` before a running server is stopped (P1), then `state save` (P2)
    let mut install = Install::new("safety");
    let port = install.add_server("Alpha", true);
    std::fs::write(install.folder("Alpha").join("fake_restore_state_off"), "").unwrap();
    install.ok(&["server", "start", "Alpha"]);
    let first = pid(&install.wait_row("Alpha", "up", |row| running(row) && row["console"] == "connected" && row["players"] == 0));
    // Its restarts lose its game: a warning only, its file never written
    wait_count(&install, "the restore_state warning", "SELECT count(*) FROM warnings WHERE rule = 'restore-state-off'");

    // A file the program can't start with: not stopped, said, warned. The command waits for the check and says so,
    // exit 1 (decided 24 December 2026: whatever runs it learns what happened from its output and its exit code)
    std::fs::write(install.folder("Alpha").join("fake_check_fails"), "dedicated.toml: unknown field `restore_stat`, expected one of `name`").unwrap();
    let output = install.run(&["server", "restart", "Alpha", "--now", "--reason", "an e2e restart"]);
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "refused: {said}{}", String::from_utf8_lossy(&output.stderr));
    // (the stand-in says what it was started with first; 0.10.12 says only what it found)
    let refused = "Alpha: not restarted (an e2e restart): `dedicated check` found a problem in its dedicated.toml or what it names: ";
    let why = "dedicated.toml: unknown field `restore_stat`, expected one of `name`. It was left running as it was";
    assert!(said.contains(refused) && said.trim_end().ends_with(why), "the reason, as the row says it, and that it's left running: {said}");
    wait_count(&install, "the refusal", "SELECT count(*) FROM events WHERE text LIKE 'not restarted (an e2e restart)%unknown field%'");
    wait_count(&install, "its warning", "SELECT count(*) FROM warnings WHERE rule = 'restart-refused'");
    let still = install.wait_row("Alpha", "running as it was", |row| running(row) && row["phase"] == "running");
    assert_eq!(pid(&still), first, "never stopped");

    // Something else not ready beside its own ports (as 0.10.15 lists it: the stand-in names the running server's own
    // ports in use too): refused, said without the ports it holds itself
    std::fs::remove_file(install.folder("Alpha").join("fake_check_fails")).unwrap();
    std::fs::write(install.folder("Alpha").join("fake_check_not_ready"), "Alpha: cannot read playlists/zq.playlist.json: No such file or directory (os error 2)\n").unwrap();
    let output = install.run(&["server", "restart", "Alpha", "--now", "--reason", "an e2e restart"]);
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "refused: {said}{}", String::from_utf8_lossy(&output.stderr));
    let why = "Not ready: Alpha: cannot read playlists/zq.playlist.json: No such file or directory (os error 2). It was left running as it was";
    assert!(said.contains(&format!("{refused}{why}")), "the item that counts, and only it: {said}");
    assert_eq!(pid(&install.wait_row("Alpha", "running as it was", |row| running(row) && row["phase"] == "running")), first, "never stopped");
    std::fs::remove_file(install.folder("Alpha").join("fake_check_not_ready")).unwrap();

    // Put right, its check slow (as 0.10.12's reads every mod): the command waits through it, then says it passed,
    // exit 0; restarted, its game saved first, the warning gone. Its check named its own ports in use, as 0.10.15's
    // does of a running server, and they didn't count (the hands-on takeover test, 24 December 2026: every restart of
    // a running 0.10.15 server was refused so)
    std::fs::write(install.folder("Alpha").join("fake_check_slow"), "5").unwrap();
    let asked = Instant::now();
    let said = install.ok(&["server", "restart", "Alpha", "--now", "--reason", "the second e2e restart"]);
    assert!(asked.elapsed() >= Duration::from_secs(5), "answered after the check, never before ({:?})", asked.elapsed());
    assert!(said.contains("Alpha: `dedicated check` found nothing wrong in its settings: restarting now"), "{said}");
    assert!(install.folder("Alpha").join("fake_check_done").exists(), "its check had finished");
    let own = format!("dedicated check found nothing wrong with its settings; the ports it named in use (UDP {port}, RCON's TCP {port}) are this server's own, held while it runs");
    wait_count(&install, "its own ports left out", &format!("SELECT count(*) FROM events WHERE text = '{}'", own.replace('\'', "''")));
    std::fs::remove_file(install.folder("Alpha").join("fake_check_slow")).unwrap();
    install.wait_row("Alpha", "back after its restart", |row| running(row) && pid(row) != first && row["console"] == "connected");
    // (its `saved` event may come before the reply: either says it's on disk)
    assert!(install.count("SELECT count(*) FROM events WHERE text LIKE 'its game is saved before the restart%'") >= 1);
    // Said as its restore_state is: off here, so never "with restore_state on" (the switch's rehearsal, 2026-12-23)
    assert!(install.count("SELECT count(*) FROM events WHERE text LIKE 'its game is saved before the restart%restore_state is off, so its next start begins afresh'") >= 1);
    assert_eq!(install.count("SELECT count(*) FROM events WHERE text LIKE '%with restore_state on%'"), 0);
    let commands = std::fs::read_to_string(install.folder("Alpha").join("fake_commands.log")).unwrap_or_default();
    assert!(commands.contains("state save"), "{commands}");
    assert_eq!(install.count("SELECT count(*) FROM warnings WHERE rule = 'restart-refused'"), 0);

    // Huragok closing while a restart's check runs: the command is answered, not restarted, exit 1, never left waiting
    let checking = "SELECT count(*) FROM events WHERE text LIKE 'restart: checking its settings first%'";
    let before = install.count(checking);
    std::fs::remove_file(install.folder("Alpha").join("fake_check_done")).unwrap();
    std::fs::write(install.folder("Alpha").join("fake_check_slow"), "60").unwrap();
    let output = std::thread::scope(|scope| {
        let restart = scope.spawn(|| install.run(&["server", "restart", "Alpha", "--now", "--reason", "the third e2e restart"]));
        let deadline = Instant::now() + PATIENCE;
        while install.count(checking) <= before {
            assert!(Instant::now() < deadline, "its check never began");
            std::thread::sleep(Duration::from_millis(100));
        }
        install.ok(&["stop"]);
        restart.join().unwrap()
    });
    let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(said.contains("Alpha: not restarted: Huragok closed before its `dedicated check` finished, so it's left running as it was"), "{said}");
    // The stand-in's check let go of at once, and waited out: nothing of the test left running
    std::fs::remove_file(install.folder("Alpha").join("fake_check_slow")).unwrap();
    let deadline = Instant::now() + PATIENCE;
    while !install.folder("Alpha").join("fake_check_done").exists() {
        assert!(Instant::now() < deadline, "the stand-in's check never ended");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn one_huragok_per_data_folder_and_a_request_names_its_server() {
    let mut install = Install::new("one");
    install.add_server("Solo", true);
    install.settings(&[("restarts.backoff_seconds", "[1]")]);
    let output = install.run(&["server", "start", "Nobody"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("no server called 'Nobody'"));
    install.wait_row("Solo", "up", |row| running(row) && row["console"] == "connected");
    // A second service for the same data folder refuses at once
    let second = install.run(&["service"]);
    assert_eq!(second.status.code(), Some(4), "{}", String::from_utf8_lossy(&second.stderr));
    // By its place in the list, then by its folder's name
    let said = install.ok(&["server", "stop", "#1", "--now"]);
    assert!(said.contains("Solo: stopping now"), "{said}");
    install.wait_row("Solo", "stopped", |row| row["phase"] == "idle");
    let said = install.ok(&["server", "start", "solo"]);
    assert!(said.contains("Solo: starting"), "{said}");
    install.wait_row("Solo", "up again", |row| running(row) && row["console"] == "connected");
    let text = install.ok(&["status"]);
    assert!(text.contains("SUPERINTENDENT") && text.contains("Solo") && text.contains("RUNNING"), "{text}");
    install.ok(&["server", "stop", "Solo", "--now"]);
    install.wait_row("Solo", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.ok(&["stop"]);
}

/// The terminal edits what the window edits (D10), each a request over the local connection to the running service:
/// word rules, banned names, interval messages (as event rules), a rank, notes and flags, Huragok's own settings (in
/// force at once while it runs). Taking something off asks first; with nobody to answer, nothing is done.
#[test]
fn the_commands_edit_what_the_window_edits_through_the_running_service() {
    let install = Install::new("editing");
    install.ok(&["setting", "commands.prefix", "!"]); // the database made before Huragok runs
    {
        let db = install.db();
        db.conn().execute("INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES (1, ?1, 1, 1, 'Bravo', 1)", params!["b".repeat(64)]).unwrap();
        db.conn().execute("INSERT INTO player_names (player, name, folded, first_seen, last_seen) VALUES (1, 'Bravo', 'bravo', 1, 1)", []).unwrap();
    }
    let said = install.ok(&["rules", "add", "threats", "--words", "kys, kill yourself", "--steps", "mute 1d, kick 1h, ban"]);
    assert!(said.contains("The threats rule is saved, with 2 words: 1st: muted for 1 day; 2nd: kicked for 1 hour; 3rd: banned for good."), "{said}");
    let refused = install.run(&["rules", "add", "spam", "--words", "buy now", "--steps", "mute"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("Not saved: in \"mute\": a mute needs a time"), "{refused:?}");
    install.ok(&["rules", "edit", "threats", "--words", "kys", "--names-too", "no"]);
    assert_eq!(install.count("SELECT count(*) FROM word_rules WHERE name = 'threats' AND words = 'kys' AND match_names = 0"), 1);
    let listed = install.ok(&["rules"]);
    assert!(listed.contains("threats (rule 1): mute 1d, kick 1h, ban (1 word)") && !listed.contains("kys"), "the words only when asked: {listed}");
    // Taking off asks: nobody to answer (no terminal), nothing done; --yes does it
    let asked = install.run(&["rules", "retire", "threats"]);
    assert_eq!(asked.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&asked.stdout).contains("Nobody is here to answer, so nothing was done"), "{asked:?}");
    assert_eq!(install.count("SELECT count(*) FROM word_rules"), 1);
    let retired = install.ok(&["rules", "retire", "threats", "--yes"]);
    let lines: Vec<&str> = retired.lines().collect();
    let at = lines.iter().position(|line| line.starts_with("Take the threats rule off?")).expect(&retired);
    assert_eq!(lines.get(at + 1), Some(&"  yes (--yes)"), "the answer on a line of its own: {retired}");
    assert_eq!(install.count("SELECT count(*) FROM word_rules"), 0, "no strikes: gone");
    install.ok(&["names", "ban", "xXSlayerXx", "--note", "impersonating staff"]);
    install.ok(&["names", "lift", "xXSlayerXx", "--yes"]);
    assert_eq!(install.count("SELECT count(*) FROM banned_names"), 0);
    // Interval messages are event rules (decided 4 December 2026): `messages add` writes a timer rule,
    // a second of the same interval joins its turns; everything else is `event-rules`
    let added = install.ok(&["messages", "add", "Join", "our", "Discord", "--every", "45m"]);
    assert!(added.contains("The event rule “Interval messages, every 45 minutes” is made (rule 1), on") && added.contains("huragok event-rules show 1"), "{added}");
    let joined = install.ok(&["messages", "add", "Be", "nice", "--every", "45m"]);
    assert!(joined.contains("“Interval messages, every 45 minutes” is saved."), "{joined}");
    assert_eq!(install.count("SELECT count(*) FROM event_rules WHERE steps LIKE '%Join our Discord%Be nice%'"), 1, "one rule, its turns");
    assert!(install.ok(&["event-rules", "show", "1"]).contains("say the next of 2 in turn on this server: “Join our Discord” / “Be nice”"));
    let quick = install.run(&["messages", "add", "Spam", "--every", "10s"]);
    assert!(String::from_utf8_lossy(&quick.stderr).contains("once a minute at most"), "{quick:?}");
    let nowhere = install.run(&["messages", "add", "Hi", "--every", "1h", "--server", "Zulu"]);
    assert!(String::from_utf8_lossy(&nowhere.stderr).contains("There's no server called 'Zulu'"), "{nowhere:?}");
    let listed = install.run(&["messages"]);
    assert_eq!(listed.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&listed.stderr).contains("Interval messages are event rules: `huragok event-rules` lists them"), "{listed:?}");
    assert_eq!(install.count("SELECT count(*) FROM event_rules"), 1);
    install.ok(&["rank", "Bravo", "member"]);
    assert_eq!(install.count("SELECT count(*) FROM ranks WHERE rank = 'member'"), 1);
    // Giving faculty or the host asks the extra confirm (D24): nobody to answer, nothing done; --yes gives it
    let asked = install.run(&["rank", "Bravo", "faculty"]);
    assert_eq!(asked.status.code(), Some(1));
    let said = String::from_utf8_lossy(&asked.stdout).to_string();
    assert!(said.contains("Make Bravo faculty? Faculty is the most powerful rank anyone but the host can give") && said.contains("Nobody is here to answer, so nothing was done"), "{said}");
    assert_eq!(install.count("SELECT count(*) FROM ranks WHERE rank = 'member'"), 1);
    let made = install.ok(&["rank", "Bravo", "host", "--yes"]);
    assert!(made.contains("Make Bravo the host?") && made.contains("is the host now (was a member)"), "{made}");
    assert_eq!(install.count("SELECT count(*) FROM ranks WHERE rank = 'host'"), 1);
    // Taking a rank down asks first, as the window does
    let asked = install.run(&["rank", "Bravo", "member"]);
    assert_eq!(asked.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&asked.stdout).contains("Take Bravo's rank down from host to member?"), "{asked:?}");
    install.ok(&["rank", "Bravo", "member", "--yes"]);
    assert_eq!(install.count("SELECT count(*) FROM ranks WHERE rank = 'member'"), 1);
    install.ok(&["note", "Bravo", "--text", "plays fair"]);
    install.ok(&["flag", "Bravo", "trusted", "--reason", "years"]);
    let card = install.ok(&["note", "Bravo"]);
    assert!(card.contains("rank member") && card.contains("plays fair") && card.contains("flagged trusted"), "{card}");
    // The event rules' editor (E9 stage 6): from a template, from lines, from a file; read back, off, moved, changed,
    // removed only with a yes (the interval message above is rule 1: the fold made it a timer rule)
    let made = install.ok(&["event-rules", "add", "--template", "welcome"]);
    assert!(made.contains("“A private hello for each player who joins” is made (rule 2), on"), "{made}");
    let needs = install.run(&["event-rules", "add", "--template", "full-to-discord"]);
    assert_eq!(needs.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&needs.stderr).contains("posts to Discord: say where with --channel"), "{needs:?}");
    let lines = install.ok(&["event-rules", "add", "Server", "full", "--when", "full", "--if", "players 2-16", "--then", "say: {server} is full", "--limits", "cooldown 600"]);
    assert!(lines.contains("“Server full” is made (rule 3), on"), "{lines}");
    let refused = install.run(&["event-rules", "add", "Bad", "--when", "full", "--then", "ban: everyone"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("THEN, line 1: `ban` isn't a THEN Huragok has"), "a rule never bans: {refused:?}");
    let listed = install.ok(&["event-rules"]);
    assert!(listed.contains("[on ] Server full (rule 3)") && listed.contains("WHEN the server fills up, on every server"), "{listed}");
    let shown = install.ok(&["event-rules", "show", "Server full"]);
    assert!(shown.contains("--if \"players 2-16\"") && shown.contains("Not again for 10 minutes"), "{shown}");
    let file = install.data().join("rule.json");
    std::fs::write(&file, install.ok(&["event-rules", "show", "Server full", "--json"])).unwrap();
    let copied = install.ok(&["event-rules", "add", "--file", &file.to_string_lossy(), "--name", "Copy", "--off"]);
    assert!(copied.contains("“Copy” is made (rule 4), off"), "{copied}");
    install.ok(&["event-rules", "on", "Copy"]);
    install.ok(&["event-rules", "move", "Copy", "up"]);
    install.ok(&["event-rules", "edit", "Server full", "--if", "none", "--then", "say: Full!"]);
    assert_eq!(install.count("SELECT count(*) FROM event_rules WHERE name = 'Server full' AND conditions = '[]' AND steps LIKE '%Full!%'"), 1);
    let asked = install.run(&["event-rules", "remove", "Copy"]);
    assert_eq!(asked.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&asked.stdout).contains("Remove “Copy”?"), "{asked:?}");
    assert_eq!(install.count("SELECT count(*) FROM event_rules"), 4);
    install.ok(&["event-rules", "remove", "Copy", "--yes"]);
    assert_eq!(install.count("SELECT count(*) FROM event_rules"), 3);
    // A rule reading uneven teams starts off, for the host to set and turn on (decided 4 December 2026)
    let lopsided = install.ok(&["event-rules", "add", "--template", "shuffle-team-games"]);
    assert!(lopsided.contains("“Lopsided teams shuffled as a team game starts” is made (rule ") && lopsided.contains("), off: a rule that reads uneven teams always starts off"), "{lopsided}");
    assert_eq!(install.count("SELECT count(*) FROM event_rules WHERE enabled = 0 AND conditions LIKE '%teams_uneven%'"), 1);
    // Huragok's own settings: through it while it runs, in force at once
    let set = install.ok(&["setting", "stats.relay", "off"]);
    assert!(set.contains("stats.relay is false now (in force as each server next starts)"), "{set}");
    assert!(install.ok(&["settings"]).contains("stats.relay = false"));
    install.ok(&["stop"]);
}

/// A line `event-rules show` printed for `edit`, as the shell hands it back (its quotes taken off).
fn shown_value(quoted: &str) -> String {
    if let Some(inner) = quoted.strip_prefix('"').and_then(|q| q.strip_suffix('"')) {
        return inner.to_owned();
    }
    let inner = quoted.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')).unwrap_or_else(|| panic!("not quoted: {quoted}"));
    if cfg!(windows) { inner.replace("''", "'") } else { inner.replace("'\\''", "'") }
}

/// The editors' audit (stage 9, 29 December 2026), `huragok event-rules`: a rule at its most from its lines (8
/// conditions with an `any_of` and a `not any_of`, 8 steps, 8 OTHERWISE steps, the longest text, a name with spaces,
/// quotes and a `$`), shown as it was saved: its lines given back to `edit` change nothing. A wrong line names its line
/// and why and exits 1, as an unknown server, a rule that isn't there and a mark that isn't do.
#[test]
fn the_event_rules_terminal_takes_a_rule_at_its_most_and_shows_it_as_it_was_saved() {
    let install = Install::new("rules-audit");
    let name = r#"The "biggest" rule: it's $5 & 100% long"#;
    let long = format!("Ünïcödé, {{player}}: {}", "x".repeat(215));
    let mut args: Vec<String> = ["event-rules", "add", name, "--when", "vote kick"].iter().map(|w| (*w).to_owned()).collect();
    let conditions = [
        "any_of",
        "or first_time",
        "or not linked",
        "not any_of",
        "or muted",
        r#"or name_is O"Brien"#,
        r#"name_is John "Halo" O'Brien"#,
        "marked here player+target",
        "counter kills_today player -5--5",
        "visits 1-",
        "target_rank member+",
        "player_rank player+",
    ];
    for line in conditions {
        args.extend(["--if".to_owned(), line.to_owned()]);
    }
    let steps = [
        format!("say_in_turn: {long} || {long}"),
        "say_random: a, b || c: d".to_owned(),
        "tell_player: You can't call a kick vote on {target} yet ({left} left).".to_owned(),
        "next_map Last Resort ||".to_owned(),
        "mark here player+target 1h".to_owned(),
        "count kills_today player -1".to_owned(),
        "wait 300".to_owned(),
        "cancel_vote".to_owned(),
    ];
    for line in steps {
        args.extend(["--then".to_owned(), line]);
    }
    for n in 1..=8 {
        args.extend(["--then".to_owned(), format!("otherwise: say: {n}: {long}")]);
    }
    args.extend(["--limits".to_owned(), "cooldown 0, per_hour none, zone UTC".to_owned()]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let made = install.ok(&args);
    assert!(made.contains("is made (rule 1), off"), "{made}");
    let shown = install.ok(&["event-rules", "show", name]);
    assert!(shown.contains("AND THEN set the next game to Last Resort (in the mode played now)"), "{shown}");
    assert!(shown.contains("the player is anyone, with a rank or without"), "{shown}");
    // Its lines, given back to edit as the shell would hand them on: nothing to change
    let mut again: Vec<String> = vec!["event-rules".into(), "edit".into(), "1".into()];
    for line in shown.lines().skip_while(|l| !l.starts_with("As lines")).skip(1).take_while(|l| l.starts_with("  --")) {
        let (flag, quoted) = line.trim_start().split_once(' ').unwrap();
        again.extend([flag.to_owned(), shown_value(quoted)]);
    }
    assert_eq!(again.iter().filter(|w| *w == "--if").count(), conditions.len(), "{shown}");
    assert_eq!(again.iter().filter(|w| *w == "--then").count(), 16, "{shown}");
    let again: Vec<&str> = again.iter().map(String::as_str).collect();
    let unchanged = install.run(&again);
    assert_eq!(unchanged.status.code(), Some(2), "{}{}", String::from_utf8_lossy(&unchanged.stdout), String::from_utf8_lossy(&unchanged.stderr));
    assert!(String::from_utf8_lossy(&unchanged.stdout).contains("Nothing to change"), "what show printed is what was saved: {unchanged:?}");
    // What's wrong names its line and why, and exits 1
    for (args, said) in [
        (&["event-rules", "add", "Bad", "--when", "join", "--then", "say: fine", "--then", "otherwise: say hi"][..], "Not saved: OTHERWISE, line 2: `say` says something: write it after a colon"),
        (&["event-rules", "add", "Bad", "--when", "join", "--if", "players 2-x", "--then", "balance"][..], "Not saved: ONLY IF, line 1: at most is a whole number, not `x`"),
        (&["event-rules", "add", "Bad", "--when", "every 0", "--then", "balance"][..], "Not saved: --when: minutes goes from 1 to 10080, not 0"),
        (&["event-rules", "edit", "1", "--on-servers", "Zulu"][..], "Not saved: --on-servers: there's no server called `Zulu`"),
        (&["event-rules", "show", "No such rule"][..], "There's no event rule No such rule"),
        (&["event-rules", "unmark", "1"][..], "There's no mark 1"),
        (&["event-rules", "unmark", "0"][..], "There's no mark 0"),
        (&["event-rules", "unmark", "x"][..], "There's no mark x"),
    ] {
        let output = install.run(args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(stderr.contains(said), "{args:?}: {stderr}");
    }
    let nine: Vec<&str> = ["event-rules", "edit", "1"].into_iter().chain((0..9).flat_map(|_| ["--then", "balance"])).collect();
    let refused = install.run(&nine);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("1 to 8 steps"), "{refused:?}");
    assert!(install.ok(&["event-rules", "marks"]).contains("No marks"));
    assert_eq!(install.count("SELECT count(*) FROM event_rules"), 1, "nothing wrong was kept");
    install.ok(&["stop"]);
}

#[test]
fn the_commands_say_what_they_need() {
    let install = Install::new("usage");
    for (args, code) in [(&["server"][..], 2), (&["server", "launch", "x"][..], 2), (&["frobnicate"][..], 2), (&["stop"][..], 5)] {
        assert_eq!(install.run(args).status.code(), Some(code), "{args:?}");
    }
    assert!(!install.lock_held(), "none of these started Huragok");
    assert!(Path::new(&huragok_exe()).exists());
}

#[test]
fn the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line() {
    let install = Install::new("discord");
    let typed = "abc.def.ghi";
    // On the command line it would stay in the shell's history and the process list: refused, never said back
    let output = install.run(&["discord", "token", typed]);
    assert_eq!(output.status.code(), Some(2));
    let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(said.contains("never typed on the command line") && !said.contains(typed), "{said}");
    // Nothing on the next line: nothing kept
    assert_eq!(install.run(&["discord", "token"]).status.code(), Some(2));
    assert!(!install.lock_held(), "refused before Huragok was started");
    let view = install.ok(&["discord"]);
    assert!(view.contains("The bot is off") && view.contains("Token: not set"), "{view}");
    // On with no token: it waits for one, and never reaches Discord
    let on = install.ok(&["discord", "on"]);
    assert!(on.contains("waiting") && on.contains("no token"), "{on}");
    let view: Value = serde_json::from_str(&install.ok(&["discord", "--json"])).unwrap();
    assert_eq!((view["mode"].as_str(), view["has_token"].as_bool(), view["online"].as_bool()), (Some("bot"), Some(false), Some(false)));
    assert_eq!(install.ok(&["discord", "off"]).trim(), "the bot is off");
    assert_eq!(install.run(&["discord", "frobnicate"]).status.code(), Some(2));
    // D27: the invite link as soon as the token is kept, asking for exactly what's on (a made-up token, the bot off:
    // nothing reaches Discord). Its application is the token's first part; nothing else of it is ever said
    let fake = "MTIzNDU2Nzg5MDEyMzQ1Njc4.made-up.not_a_real_token";
    let kept = install.run_fed(&["discord", "token"], Some(&format!("{fake}\n")));
    let said = format!("{}{}", String::from_utf8_lossy(&kept.stdout), String::from_utf8_lossy(&kept.stderr));
    assert!(kept.status.success(), "{said}");
    let invite = "https://discord.com/oauth2/authorize?client_id=123456789012345678&scope=bot+applications.commands&permissions=";
    assert!(said.contains("the bot's token is kept") && said.contains(invite), "{said}");
    assert!(!said.contains("made-up") && !said.contains("not_a_real_token"), "the token is never said back: {said}");
    let view = install.ok(&["discord"]);
    assert!(view.contains("Token: kept") && view.contains(&format!("Invite it (asking for exactly what's on): {invite}")), "{view}");
    let json: Value = serde_json::from_str(&install.ok(&["discord", "--json"])).unwrap();
    assert!(json["invite"].as_str().is_some_and(|link| link.starts_with(invite)), "{json}");
    install.ok(&["discord", "token", "--clear"]);
    assert!(!install.ok(&["discord"]).contains("Invite it"), "no token, no link");
    install.ok(&["stop"]);
}

// ---- Vergil, end to end ----------------------------------------------------------------------------------------------

impl Install {
    /// What a server announces: lines for the stand-in's `fake_events`, sent to every tool signed in to its console.
    /// Put there whole, never written into: the stand-in takes the file by renaming it away and reading it, and lines
    /// written into it as it's taken were read half or lost (a join that never came, or a game's start).
    fn announce(&self, server: &str, events: &[Value]) {
        let folder = self.folder(server);
        let lines: String = events.iter().map(|event| format!("{event}\n")).collect();
        let new = folder.join(format!("fake_events.{}.new", std::process::id()));
        std::fs::write(&new, lines).unwrap();
        // One batch at a time: the one before is taken first (only this test writes them)
        self.wait_for("the stand-in to take the events before", || !folder.join("fake_events").exists());
        std::fs::rename(&new, folder.join("fake_events")).unwrap();
    }

    /// Every command the stand-in's console received: `word arg arg…`.
    fn commands(&self, server: &str) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder(server).join("fake_commands.log")).unwrap_or_default();
        text.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .map(|c| {
                let args: Vec<String> = c["args"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap_or("").to_string()).collect();
                std::iter::once(c["command"].as_str().unwrap_or("").to_string()).chain(args).collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn wait_for(&self, what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done() {
            assert!(Instant::now() < deadline, "waited {} s for {what}; the last lines Huragok said:\n{}", PATIENCE.as_secs(), self.last_lines(40));
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The last lines Huragok said (its events table, oldest first), for a wait that ran out to say what was going on.
    fn last_lines(&self, most: i64) -> String {
        let Ok(db) = Db::open(&self.data().join("huragok.db")) else { return "(its database couldn't be read)".to_owned() };
        let Ok(mut statement) = db.conn().prepare("SELECT time, part, level, kind, text FROM (SELECT * FROM events ORDER BY id DESC LIMIT ?1) ORDER BY id") else {
            return "(its events couldn't be read)".to_owned();
        };
        let lines = statement.query_map([most], |r| Ok(format!("{} {} {} {}: {}", r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)));
        lines.map(|rows| rows.filter_map(Result::ok).collect::<Vec<_>>().join("\n")).unwrap_or_default()
    }

    /// A command that keeps going (`logs --follow`): its lines as they come, until it's dropped (then it's ended).
    fn following(&self, args: &[&str]) -> Following {
        let mut child = Command::new(huragok_exe())
            .args(args)
            .arg("--data")
            .arg(self.data())
            .arg("--servers")
            .arg(self.servers())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("huragok runs");
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (seen, stdout) = (lines.clone(), child.stdout.take().unwrap());
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
                seen.lock().unwrap().push(line);
            }
        });
        Following { child, lines }
    }
}

/// A command still running, and what it has written so far.
struct Following {
    child: std::process::Child,
    lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Following {
    /// Waits for a line holding `text`; that line.
    fn wait_for(&self, text: &str) -> String {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(line) = self.lines.lock().unwrap().iter().find(|line| line.contains(text)) {
                return line.clone();
            }
            assert!(Instant::now() < deadline, "waited {} s for a line with {text}; lines: {:?}", PATIENCE.as_secs(), self.lines.lock().unwrap());
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn vergil_acts_on_every_server_from_the_game_and_from_the_commands() {
    let mut install = Install::new("vergil");
    install.add_server("Alpha", true);
    install.add_server("Bravo", true);
    install.settings(&[("restarts.backoff_seconds", "[1]")]);
    {
        // A word rule, as the exporter writes one: mute a day, then a kick for an hour
        let db = install.db();
        db.conn().execute("INSERT INTO word_rules (id, name, words, position) VALUES (1, 'slurs', 'badword', 1)", []).unwrap();
        db.conn().execute("INSERT INTO word_rule_steps VALUES (1, 1, 'mute', 86400, NULL), (1, 2, 'kick', 3600, NULL)", []).unwrap();
    }
    install.ok(&["server", "start", "all"]);
    for name in ["Alpha", "Bravo"] {
        install.wait_row(name, "up, its console signed in", |row| running(row) && row["console"] == "connected");
    }
    let bravo = "b".repeat(64);
    // Vergil looks at each server's lists as its console connects
    install.wait_for("Alpha's lists looked at", || install.commands("Alpha").iter().any(|c| c == "immune list"));

    // A player joins Alpha and says a listed word: muted, on Vergil's record, their echo matched
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "number": 4, "name": "Bravo Player", "id": bravo, "ip": "203.0.113.4"}),
        serde_json::json!({"event": "chat", "channel": "all", "name": "Bravo Player", "id": bravo, "text": "you badword"}),
    ]);
    install.wait_for("the strike's mute", || install.commands("Alpha").iter().any(|c| c.starts_with(&format!("mute {bravo} 86400s [o_O] KEEP IT CLEAN!"))));
    install.wait_for("its public line", || install.commands("Alpha").iter().any(|c| c.starts_with("say [^_^] YOUR TAX DOLLARS AT WORK! Vergil caught Bravo Player")));
    install.wait_for("its echo matched", || install.count("SELECT count(*) FROM echoes") == 0);
    assert_eq!(install.count("SELECT count(*) FROM actions"), 1, "the echo is no new action");
    assert_eq!(install.count("SELECT count(*) FROM strikes"), 1);
    assert_eq!(install.count("SELECT count(*) FROM events WHERE part = 'VRGL' AND kind = 'strike'"), 1);

    // Moderation without the game
    let said = install.ok(&["players"]);
    assert!(said.contains(&format!("Bravo Player {} (#4) [Alpha]", &bravo[..8])), "{said}");
    let said = install.ok(&["strikes", "bravo player"]);
    assert!(said.contains("slurs: strike 1, next: kicked for 1 hour"), "{said}");
    let said = install.ok(&["ban", "Bravo", "Player", "--reason", "cheating"]);
    assert!(said.contains("is banned from every server for good"), "{said}");
    for name in ["Alpha", "Bravo"] {
        install.wait_for("the ban on every server", || install.commands(name).iter().any(|c| *c == format!("ban {bravo} cheating (every server)")));
    }
    install.wait_for("the ban's echoes matched", || install.count("SELECT count(*) FROM echoes") == 0);
    assert_eq!(install.count("SELECT count(*) FROM actions WHERE kind = 'ban' AND source = 'huragok' AND by_name = 'Host'"), 1);
    assert_eq!(install.count("SELECT count(*) FROM actions"), 2, "one ban on the record, whatever its echoes");
    // A lift asks first (decided 22 December 2026; the audit of 7 December 2026, G3): nobody here to answer,
    // so nothing is lifted and it fails; --yes says yes
    let unasked = install.run(&["unban", &bravo]);
    let why = String::from_utf8_lossy(&unasked.stdout).to_string();
    assert!(!unasked.status.success() && why.contains("The ban is lifted on every server.") && why.contains("Nobody is here to answer"), "{why}");
    assert!(!install.commands("Bravo").iter().any(|c| *c == format!("unban {bravo}")), "nothing lifted before the yes");
    for (args, question) in [(vec!["pardon", "Bravo"], "Pardon Bravo?"), (vec!["unmute", "Bravo"], "Unmute Bravo?"), (vec!["strikes", "Bravo", "--clear"], "Clear Bravo's strikes on every word rule?")] {
        let unasked = install.run(&args);
        let why = String::from_utf8_lossy(&unasked.stdout).to_string();
        assert!(!unasked.status.success() && why.contains(question) && why.contains("Nobody is here to answer"), "{args:?}: {why}");
    }
    let said = install.ok(&["unban", &bravo, "--yes"]);
    assert!(said.contains("is unbanned on every server"), "{said}");
    install.wait_for("the unban on Bravo", || install.commands("Bravo").iter().any(|c| *c == format!("unban {bravo}")));
    let output = install.run(&["kick", "Nobody", "--reason", "x"]);
    assert!(!output.status.success(), "nobody to kick");

    // A [Server] line from the terminal on every server, the live log following it in another terminal (D27)
    let follow = install.following(&["logs", "--follow", "--part", "vrgl"]);
    follow.wait_for("VRGL"); // the latest lines first: it's following
    let said = install.ok(&["say", "all", "Back in five minutes"]);
    assert!(said.contains("Sent to all 2 servers."), "{said}");
    for name in ["Alpha", "Bravo"] {
        install.wait_for("the line on every server", || install.commands(name).iter().any(|c| c == "say Back in five minutes"));
    }
    let line = follow.wait_for("Sent to all 2 servers");
    assert!(line.contains(" VRGL ") && line.contains("Back in five minutes"), "{line}");
    assert!(follow.lines.lock().unwrap().iter().all(|line| line.contains(" VRGL ")), "one part's lines");
    drop(follow);
    let said = install.ok(&["say", "#1", "Alpha alone"]);
    assert!(said.contains("Sent to Alpha."), "{said}");
    let nowhere = install.run(&["say", "Charlie", "hello"]);
    assert!(!nowhere.status.success() && String::from_utf8_lossy(&nowhere.stderr).contains("no server called 'Charlie'"));

    install.ok(&["server", "stop", "all", "--now"]);
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.wait_row("Bravo", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    // Nobody to say it to: said, and it fails
    let stopped = install.run(&["say", "all", "anyone?"]);
    let why = String::from_utf8_lossy(&stopped.stderr).to_string();
    assert!(!stopped.status.success() && why.contains("Not sent: Alpha wasn't said to: its console isn't connected"), "{why}");
    install.ok(&["stop"]);
}

#[test]
fn team_moves_shuffles_and_who_may_use_each_command_from_the_terminal_and_in_game() {
    // D32, D45-D47 (design/commands.md): the terminal is the host's; in game, the commands' own ranks
    let mut install = Install::new("staff");
    install.add_server("Alpha", true);
    install.ok(&["server", "start", "Alpha"]);
    install.wait_row("Alpha", "up, its console signed in", |row| running(row) && row["console"] == "connected");
    install.wait_for("Alpha's lists looked at", || install.commands("Alpha").iter().any(|c| c == "immune list"));
    let (bravo, charlie) = ("b".repeat(64), "c".repeat(64));
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "number": 4, "name": "Bravo Player", "id": bravo, "ip": "203.0.113.4"}),
        serde_json::json!({"event": "join", "number": 5, "name": "Charlie Player", "id": charlie, "ip": "203.0.113.5"}),
    ]);
    install.wait_row("Alpha", "two players on", |row| row["players"] == 2);
    // Moved, wherever they're on; the shuffle on the server named; both on the ledger, the host's
    let said = install.ok(&["team", "Bravo", "Player", "blue"]);
    assert!(said.contains("Moving Bravo Player") && said.contains("to Blue team"), "{said}");
    install.wait_for("the move", || install.commands("Alpha").iter().any(|c| *c == format!("team {bravo} blue")));
    let said = install.ok(&["shuffle", "Alpha"]);
    assert!(said.contains("Shuffling the teams on Alpha."), "{said}");
    install.wait_for("the shuffle", || install.commands("Alpha").iter().any(|c| c == "shuffle"));
    install.wait_for("their answers on the ledger", || {
        install.count("SELECT count(*) FROM actions WHERE kind IN ('team', 'shuffle') AND by_name = 'Host' AND reply IS NOT NULL") == 2
    });
    assert_eq!(install.count("SELECT count(*) FROM actions WHERE kind = 'team' AND reply = 'Moving Bravo Player to Blue team.'"), 1);
    let refused = install.run(&["team", "Bravo", "Player", "teal"]);
    assert!(!refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("'teal' isn't a team"));
    // Who may use each command: the rank review's ranks (3 December 2026), !source everyone's
    let said = install.ok(&["commands"]);
    let line = |name: &str| said.lines().find(|l| l.starts_with(&format!("!{name} "))).unwrap_or_default().to_string();
    assert!(line("shuffle").contains("moderator") && line("source").contains("everyone"), "{said}");
    assert!(line("balance").contains("moderator") && !line("balance").contains("built with"), "built (E7): {said}");
    let said = install.ok(&["commands", "shuffle", "admin"]);
    assert!(said.contains("!shuffle is for admins and up now (was for moderators and up)."), "{said}");
    assert!(install.ok(&["commands"]).lines().any(|l| l.starts_with("!shuffle") && l.contains("admin*")));
    // In game, its rank set is the one that counts: an admin shuffles now; a player reads where the source is
    let admin = "a".repeat(64);
    install.announce("Alpha", &[serde_json::json!({"event": "join", "number": 6, "name": "Admin Player", "id": admin, "ip": "203.0.113.6"})]);
    install.wait_row("Alpha", "the admin on", |row| row["players"] == 3);
    install.ok(&["rank", &admin, "admin"]);
    install.announce("Alpha", &[
        serde_json::json!({"event": "chat", "channel": "all", "name": "Admin Player", "id": admin, "text": "!shuffle"}),
        serde_json::json!({"event": "chat", "channel": "all", "name": "Bravo Player", "id": bravo, "text": "!source"}),
    ]);
    install.wait_for("the admin's shuffle", || install.commands("Alpha").iter().filter(|c| *c == "shuffle").count() == 2);
    install.wait_for("the source told", || install.commands("Alpha").iter().any(|c| c.starts_with(&format!("tell {bravo} Huragok runs these servers. Its source: {}", lore::credits::SOURCE))));
    install.ok(&["stop"]);
}

#[test]
fn team_balance_turned_on_from_the_terminal_evens_a_round_and_stays_out_of_a_server_that_balances_its_own() {
    // E7 (design/team-balance.md): P19 through the service and the stand-in, which answers in 0.10.12's words. Alpha
    // plays a round 3 against 1; Bravo too, with its own round_balance on (its dedicated.toml's [teams])
    let mut install = Install::new("balance");
    install.add_server("Alpha", true);
    install.add_server("Bravo", true);
    let own = r#"{"auto": "off", "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": true, "round_votes": ["shuffle"], "skill": "recent"}"#;
    std::fs::write(install.folder("Bravo").join("fake_teams"), own).unwrap();
    install.ok(&["server", "start", "all"]);
    for name in ["Alpha", "Bravo"] {
        install.wait_row(name, "up, its console signed in", |row| running(row) && row["console"] == "connected");
        install.wait_for("its lists looked at", || install.commands(name).iter().any(|c| c == "immune list"));
    }
    // Off until turned on (P19)
    let row = install.wait_row("Alpha", "read", |row| row["own"].is_object());
    assert_eq!(row["own"]["team_balance"], false, "{row}");
    for name in ["Alpha", "Bravo"] {
        let said = install.ok(&["server", "set", name, "team_balance", "on"]);
        assert!(said.contains("team balance is true now"), "{said}");
    }
    // Four on each, 3 on Red and 1 on Blue, in a round: on before Huragok looks (quiet), so it counts them as it reads them
    let player = |n: u32| format!("{n:064x}");
    for name in ["Alpha", "Bravo"] {
        let mut events: Vec<Value> = (1..=4)
            .map(|n| serde_json::json!({"event": "join", "number": n, "name": format!("P{n}"), "id": player(n), "ip": format!("203.0.113.{n}"), "team": if n == 4 { "Blue" } else { "Red" }, "alive": true, "quiet": true}))
            .collect();
        events.push(serde_json::json!({"event": "phase", "phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
        install.announce(name, &events);
    }
    for name in ["Alpha", "Bravo"] {
        install.wait_row(name, "four players read", |row| row["players"] == 4);
    }
    // Bravo's own settings read from its status: Huragok's balance stays out there, and the row says so
    install.wait_row("Bravo", "its own team settings read", |row| row["own"]["balance_note"].as_str().is_some_and(|n| n.contains("round_balance")));
    // Both balances on for Bravo: a warning beside its others (decided 4 December 2026); Alpha has none
    install.wait_for("Bravo's warning", || install.count("SELECT count(*) FROM warnings WHERE rule = 'balance-twice'") == 1);
    assert_eq!(install.count("SELECT count(*) FROM warnings w JOIN servers s ON s.id = w.server WHERE w.rule = 'balance-twice' AND s.name = 'Bravo'"), 1);
    let checked = install.run(&["check", "Bravo"]);
    let said_by_check = String::from_utf8_lossy(&checked.stdout).to_string();
    assert!(said_by_check.contains("Both team balances are on") && said_by_check.contains("huragok server set Bravo team_balance off"), "{said_by_check}");
    let said = install.run(&["balance", "Bravo"]);
    let why = String::from_utf8_lossy(&said.stderr).to_string() + &String::from_utf8_lossy(&said.stdout);
    assert!(why.contains("Bravo evens its own teams during a round (round_balance in its dedicated.toml), so Huragok's balance stays out"), "{why}");
    // Alpha: once the gap has held a minute, the newest on Red goes to Blue, by Vergil, on the ledger, and is told why
    install.wait_for("Alpha's move", || install.commands("Alpha").iter().any(|c| *c == format!("team {} blue", player(3))));
    install.wait_for("the move on the ledger", || {
        install.count("SELECT count(*) FROM actions WHERE kind = 'team' AND by_name = 'Vergil' AND source = 'balance' AND reason = 'to Blue team (team balance: Red 3, Blue 1)' AND reply = 'Moving P3 to Blue team.'") == 1
    });
    install.wait_for("the player told why", || install.commands("Alpha").iter().any(|c| *c == format!("tell {} You're moved to Blue team to even the teams (Red 3, Blue 1).", player(3))));
    // Even now (the stand-in made the move): balance once has nothing to do
    install.wait_for("2 against 2 read", || {
        let said = install.run(&["balance", "Alpha"]);
        (String::from_utf8_lossy(&said.stderr).to_string() + &String::from_utf8_lossy(&said.stdout)).contains("Alpha's teams are even (Red 2, Blue 2). Nothing to do.")
    });
    assert!(!install.commands("Bravo").iter().any(|c| c.starts_with("team ")), "Bravo's own balance is its own");
    // Huragok's switched off for Bravo: one balance is left, and the warning goes at once
    install.ok(&["server", "set", "Bravo", "team_balance", "off"]);
    assert_eq!(install.count("SELECT count(*) FROM warnings WHERE rule = 'balance-twice'"), 0);
    install.ok(&["stop"]);
}

#[test]
fn the_terminal_mutes_by_kind_lets_through_the_vpn_block_checks_an_address_and_a_server_refusing_everyone_is_warned() {
    // E5 (design/moderation-additions.md): P15, P12, P13, P14, as the stand-in answers in 0.10.12's words
    let mut install = Install::new("additions");
    install.add_server("Alpha", true);
    // Its VPN block on, no list loaded, fail_closed: it refuses everyone; an address on its lists
    for flag in ["fake_vpn_block", "fake_vpn_fail_closed"] {
        std::fs::write(install.folder("Alpha").join(flag), "").unwrap();
    }
    std::fs::write(install.folder("Alpha").join("fake_vpn_listed"), "198.51.100.7\n").unwrap();
    install.ok(&["server", "start", "Alpha"]);
    install.wait_row("Alpha", "up, its console signed in", |row| running(row) && row["console"] == "connected");
    wait_count(&install, "the VPN block's warning", "SELECT count(*) FROM warnings WHERE rule = 'vpn-refusing-everyone'");
    let bravo = "b".repeat(64);
    install.announce("Alpha", &[serde_json::json!({"event": "join", "number": 4, "name": "Bravo Player", "id": bravo, "ip": "203.0.113.4"})]);
    install.wait_row("Alpha", "Bravo on", |row| row["players"] == 1);
    // A voice-only shadow mute
    let said = install.ok(&["mute", "Bravo", "Player", "1h", "--kind", "voice", "--shadow", "--reason", "mic spam"]);
    assert!(said.contains("is shadow-muted (voice) on every server for 1 hour"), "{said}");
    install.wait_for("the mute, kind right after the player and shadow last", || {
        install.commands("Alpha").iter().any(|c| *c == format!("mute {bravo} voice 3600s mic spam (every server) shadow"))
    });
    assert_eq!(install.count("SELECT count(*) FROM mutes WHERE kind = 'voice' AND shadow = 1"), 1);
    // Let through the VPN block, by player ID; an address checked: never named back
    let said = install.ok(&["vpn", "allow", "Bravo", "Player", "--note", "a regular"]);
    assert!(said.contains("may join through a VPN on every server"), "{said}");
    install.wait_for("the allowance", || install.commands("Alpha").iter().any(|c| *c == format!("vpnallow {bravo} a regular")));
    let said = install.ok(&["vpn", "check", "198.51.100.7"]);
    assert!(said.contains("no VPN list is loaded yet, and fail_closed refuses everyone"), "{said}");
    assert!(!said.contains("198.51.100.7"), "{said}");
    install.wait_for("both asked", || install.commands("Alpha").iter().any(|c| c == "vpn 198.51.100.7"));
    // Its lists arrive: the address is on one
    std::fs::write(install.folder("Alpha").join("fake_vpn_lists"), r#"{"ranges": 3, "sources": [{"asns": 0, "fetched_at": 1796309878, "list": "https://example.org/vpn/ipv4.txt", "ranges": 3}]}"#).unwrap();
    let said = install.ok(&["vpn", "check", "198.51.100.7"]);
    assert_eq!(said.trim(), "That address is on the VPN list (example.org/vpn/ipv4.txt): refused (on Alpha).");
    let refused = install.run(&["vpn", "check", "not-an-address"]);
    assert!(!refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("That isn't an address"));
    assert!(!install.run(&["vpn", "revoke", &bravo]).status.success(), "asked first: nobody here to answer");
    let said = install.ok(&["vpn", "revoke", &bravo, "--yes"]);
    assert!(said.contains("meets the VPN block again from their next join"), "{said}");
    assert_eq!(install.count("SELECT count(*) FROM actions WHERE kind IN ('vpnallow', 'vpnrevoke') AND by_name = 'Host'"), 2);
    // Never an address in the log
    assert_eq!(install.count("SELECT count(*) FROM events WHERE text LIKE '%198.51.100.7%'"), 0);
    install.ok(&["stop"]);
}

#[test]
fn vergils_findings_from_chat_and_the_anti_cheat_are_kept_and_said_and_a_cheat_event_with_a_field_it_doesnt_know_is_warned_about() {
    // E6 (design/findings.md, D35): through the stand-in's console, its events carrying their time as 0.10.12's do
    let mut install = Install::new("findings");
    install.add_server("Alpha", true);
    install.ok(&["server", "start", "Alpha"]);
    // Up, signed in and its players read before anything is said (events sent sooner can come before Huragok listens)
    install.wait_row("Alpha", "up, its console signed in and its players read", |row| {
        running(row) && row["console"] == "connected" && row["players"] == 0
    });
    let (bravo, zed) = ("b".repeat(64), "c".repeat(64));
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "number": 4, "name": "Bravo Player", "id": bravo, "ip": "203.0.113.4"}),
        serde_json::json!({"event": "join", "number": 5, "name": "Zed", "id": zed, "ip": "203.0.113.5"}),
    ]);
    // Both on, as Huragok saw them join, before the accusation names one of them
    install.wait_row("Alpha", "Bravo and Zed on", |row| row["players"] == 2);
    install.announce("Alpha", &[serde_json::json!({"event": "chat", "channel": "all", "name": "Bravo Player", "id": bravo, "text": "zed is hacking"})]);
    // An accusation: about Zed, by Bravo, said as a call for staff (the window's alert), the words kept with it alone
    wait_count(&install, "the accusation", "SELECT count(*) FROM findings WHERE kind = 'accusation' AND player = (SELECT id FROM players WHERE player_id = 'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc')");
    install.wait_for("its call line", || install.count("SELECT count(*) FROM events WHERE part = 'VRGL' AND kind = 'call' AND text LIKE '%says Zed%'") == 1);
    assert_eq!(install.count("SELECT count(*) FROM events WHERE text LIKE '%zed is hacking%'"), 0, "what was said stays chat's");
    assert_eq!(install.count("SELECT count(*) FROM strikes"), 0, "an accusation never acts");
    // The anti-cheat's report, as 0.10.12 sends it (not in its RCON.md; seen on a real server): the console reader knows
    // it (no warning), and the finding says what the server said
    let report = serde_json::json!({"event": "cheat", "id": zed, "name": "Zed", "detail": "sent game data that a normal game never sends (R73)", "action": "blocked", "category": "invalid_game_data"});
    install.announce("Alpha", &[report]);
    wait_count(&install, "the anti-cheat's finding", "SELECT count(*) FROM findings WHERE kind = 'anti_cheat' AND unverified IS NULL AND detail LIKE '%(R73); blocked (invalid_game_data)%'");
    // A field it doesn't know, from a newer program: the guard says so (D31), and the finding still comes
    install.announce("Alpha", &[serde_json::json!({"event": "cheat", "id": bravo, "name": "Bravo Player", "detail": "x", "severity": 3})]);
    wait_count(&install, "the console reader's warning", "SELECT count(*) FROM warnings WHERE rule = 'reader-needs-update' AND text LIKE '%severity%'");
    assert_eq!(install.count("SELECT count(*) FROM findings WHERE kind = 'anti_cheat'"), 2);
    // Acting on a type of finding is a setting of Vergil's, a word rule by its number
    let said = install.ok(&["setting", "findings.act.anti_cheat", "7"]);
    assert!(said.contains("findings.act.anti_cheat is 7 now"), "{said}");
    let refused = install.run(&["setting", "findings.act.call", "7"]);
    assert!(!refused.status.success(), "a call for staff never acts: no such setting");
    install.ok(&["stop"]);
}

#[test]
fn the_exported_ranks_become_each_servers_roles_and_huragoks_blocks_are_written_into_its_file() {
    // D17: the ranks as the exporter brings them over; Alpha's program has roles, Bravo's doesn't (before 0.10.10)
    let mut install = Install::new("roles");
    install.add_server("Alpha", true);
    install.add_server("Bravo", true);
    std::fs::write(install.folder("Bravo").join("fake_no_roles"), "").unwrap();
    // Alpha's file as the host wrote it on Windows (CRLF), with a role of their own
    let file = install.folder("Alpha").join("dedicated.toml");
    let hosts = std::fs::read_to_string(&file).unwrap().replace('\n', "\r\n") + "\r\n[roles.dj] # the host's\r\ntitle = \"DJ\"\r\nrank = 12\r\n";
    std::fs::write(&file, &hosts).unwrap();
    install.settings(&[("restarts.backoff_seconds", "[1]")]);
    let (member, pro, mo, fac) = ("1".repeat(64), "2".repeat(64), "3".repeat(64), "5".repeat(64));
    {
        let db = install.db();
        for (id, rank) in [(&member, "member"), (&pro, "probationary"), (&mo, "moderator"), (&fac, "faculty")] {
            db.conn().execute("INSERT INTO players (player_id, first_seen, last_seen, name) VALUES (?1, 0, 0, 'Someone')", params![id]).unwrap();
            db.conn().execute("INSERT INTO ranks (player, rank, by_name, time) SELECT id, ?2, 'Host', 0 FROM players WHERE player_id = ?1", params![id, rank]).unwrap();
        }
    }
    install.ok(&["server", "start", "all"]);
    for name in ["Alpha", "Bravo"] {
        install.wait_row(name, "up, its console signed in", |row| running(row) && row["console"] == "connected");
    }
    for (id, role) in [(&member, "vip"), (&pro, "prospect"), (&mo, "mod"), (&fac, "faculty")] {
        install.wait_for(role, || install.commands("Alpha").iter().any(|c| *c == format!("role add {id} {role}")));
    }
    let alpha = install.commands("Alpha");
    let reload = alpha.iter().position(|c| c == "reload").expect("Alpha reloads its file");
    assert!(alpha.iter().position(|c| *c == format!("role add {fac} faculty")).unwrap() > reload, "{alpha:?}");
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.starts_with(&hosts), "the host's file as it was, Huragok's blocks after it:\n{written}");
    assert!(written.contains("[roles.faculty]\r\ntitle = \"Faculty\"\r\nrank = 35\r\n") && written.contains("[roles.prospect]\r\n"), "{written}");
    assert!(!written.replace("\r\n", "").contains('\n'), "CRLF throughout");
    install.wait_for("every role's echo matched", || install.count("SELECT count(*) FROM echoes") == 0);
    assert_eq!(install.count("SELECT count(*) FROM events WHERE part = 'VRGL' AND text LIKE 'wrote [roles.faculty] and [roles.prospect] into %'"), 1, "the write is said in the log");
    assert_eq!(install.count("SELECT count(*) FROM actions"), 0, "echoes are no actions");
    assert_eq!(install.count("SELECT count(*) FROM ranks"), 4, "no rank changed by its own echo");
    install.wait_for("Bravo's immune list", || install.commands("Bravo").iter().any(|c| *c == format!("immune add {member}")));
    install.wait_for("Bravo's roles asked", || install.commands("Bravo").iter().any(|c| c == "role list"));
    let bravo = install.commands("Bravo");
    assert!(!bravo.iter().any(|c| c.starts_with("role add") || c == "reload"), "no roles there: {bravo:?}");
    assert!(std::fs::read_to_string(install.folder("Bravo").join("dedicated.toml")).unwrap().find("[roles.").is_none(), "Bravo's file untouched");
    // D22: a program without roles needs updating (a warning), and faculty are admins on it through its admin list;
    // where there are roles, they replace the immune list and faculty's own role makes them admins
    let warned = |name: &str| install.count(&format!("SELECT count(*) FROM warnings w JOIN servers s ON s.id = w.server WHERE s.name = '{name}' AND w.rule = 'roles-missing'"));
    install.wait_for("Bravo's warning that it needs updating", || warned("Bravo") == 1);
    assert_eq!(warned("Alpha"), 0);
    assert_eq!(install.count("SELECT count(*) FROM warnings WHERE rule = 'game-files-missing'"), 0, "the stand-ins' folders have Halo 3's files");
    install.wait_for("faculty an admin on Bravo", || install.commands("Bravo").iter().any(|c| *c == format!("admin add {fac}")));
    let alpha = install.commands("Alpha");
    assert!(!alpha.iter().any(|c| c.starts_with("immune add")), "roles replace the immune list on Alpha: {alpha:?}");
    assert!(!alpha.iter().any(|c| *c == format!("admin add {fac}")), "faculty's own role makes them admins on Alpha");

    // An admin's own /role on Alpha: taken in as the matching rank
    let erin = "e".repeat(64);
    install.announce("Alpha", &[serde_json::json!({"event": "role_added", "id": erin, "role": "mod", "by": "Admin"})]);
    install.wait_for("Erin a moderator", || {
        install.count(&format!("SELECT count(*) FROM ranks r JOIN players p ON p.id = r.player WHERE p.player_id = '{erin}' AND r.rank = 'moderator'")) == 1
    });
    install.wait_for("Erin immune on Bravo", || install.commands("Bravo").iter().any(|c| *c == format!("immune add {erin}")));
    // D24: the host, given only here (the terminal, with its confirm), wears Project Reclaimer's own Host where there
    // are roles (no block written for it) and is an admin where there are none
    install.ok(&["rank", &erin, "host", "--yes"]);
    install.wait_for("Erin's Host role on Alpha", || install.commands("Alpha").iter().any(|c| *c == format!("role add {erin} host")));
    install.wait_for("Erin an admin on Bravo", || install.commands("Bravo").iter().any(|c| *c == format!("admin add {erin}")));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("[roles.host]"), "the standard Host needs no block");
    install.wait_for("the Host role's echo matched", || install.count("SELECT count(*) FROM echoes") == 0);
    assert_eq!(install.count(&format!("SELECT count(*) FROM ranks r JOIN players p ON p.id = r.player WHERE p.player_id = '{erin}' AND r.rank = 'host'")), 1, "its own echo changes nothing");
    // A Host given on the server by someone else is never taken in
    let zed = "d".repeat(64);
    install.announce("Alpha", &[serde_json::json!({"event": "role_added", "id": zed, "role": "host", "by": "Someone (RCON)"})]);
    install.wait_for("the refusal said", || install.count("SELECT count(*) FROM events WHERE text LIKE '%the host rank is given only in Huragok on the host''s own machine%'") == 1);
    assert_eq!(install.count(&format!("SELECT count(*) FROM ranks r JOIN players p ON p.id = r.player WHERE p.player_id = '{zed}'")), 0);

    install.ok(&["server", "stop", "all", "--now"]);
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.wait_row("Bravo", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.ok(&["stop"]);
}

// ---- each server's output in the database, and the live feed --------------------------------------------------------

impl Install {
    /// Lines the stand-in prints as its own output.
    fn print(&self, server: &str, lines: &[&str]) {
        let mut text = lines.join("\n");
        text.push('\n');
        process::stand_in::hand(&self.folder(server), "fake_print", text);
        self.wait_for("the stand-in to print", || !self.folder(server).join("fake_print").exists());
    }

    /// Every console line the database holds for the server called `name`, oldest first.
    fn stored_console(&self, name: &str) -> Vec<String> {
        let db = self.db();
        let mut statement = db
            .conn()
            .prepare("SELECT c.bytes FROM console c JOIN servers s ON s.id = c.server WHERE s.name = ?1 ORDER BY c.from_time, c.rowid")
            .unwrap();
        let chunks: Vec<Vec<u8>> = statement.query_map(params![name], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        chunks.iter().flat_map(|bytes| service::output::decompress(bytes)).collect()
    }

    /// The server's console log (the spool).
    fn spool(&self, name: &str) -> String {
        let id: i64 = self.db().conn().query_row("SELECT id FROM servers WHERE name = ?1", params![name], |row| row.get(0)).unwrap();
        std::fs::read_to_string(service::DataFolder::new(&self.data()).console_log(id)).unwrap_or_default()
    }
}

#[test]
fn a_servers_output_is_kept_in_the_database_and_nothing_is_lost_or_doubled_when_huragok_starts_again() {
    let mut install = Install::new("output");
    install.add_server("Alpha", true);
    install.ok(&["server", "start", "Alpha"]);
    let alpha = pid(&install.wait_row("Alpha", "up", |row| running(row) && row["console"] == "connected"));
    install.print("Alpha", &["line one", "[rcon] 127.0.0.1:50000: password hunter2"]);
    install.wait_for("its console to say it", || install.spool("Alpha").contains("line one"));

    // Huragok stops (its servers keep running): what it read goes into the database as it closes
    install.ok(&["stop"]);
    assert!(alive(alpha));
    // A line written while Huragok is away is in the spool alone
    install.print("Alpha", &["line two, while Huragok was away"]);
    install.wait_for("the spool to have it", || install.spool("Alpha").contains("line two"));
    let stored = install.stored_console("Alpha");
    assert!(stored.iter().any(|line| line == "line one"), "{stored:?}");
    assert!(!stored.iter().any(|line| line.contains("line two")));

    // Huragok again: it picks up after what the database has of this run
    install.ok(&["server", "start", "Alpha"]);
    assert_eq!(pid(&install.wait_row("Alpha", "picked up", |row| running(row) && row["console"] == "connected")), alpha);
    install.print("Alpha", &["line three"]);
    install.wait_for("its console to say it", || install.spool("Alpha").contains("line three"));
    install.ok(&["server", "stop", "Alpha", "--now"]);
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.wait_for("the spool emptied once its last lines are in", || install.spool("Alpha").is_empty());
    install.ok(&["stop"]);

    let stored = install.stored_console("Alpha");
    let count = |text: &str| stored.iter().filter(|line| line.as_str() == text).count();
    assert_eq!(count("line one"), 1, "{stored:?}");
    assert_eq!(count("line two, while Huragok was away"), 1, "{stored:?}");
    assert_eq!(count("line three"), 1, "{stored:?}");
    let starts = stored.iter().filter(|line| service::output::tone(line) == service::output::Tone::Start).count();
    assert_eq!(starts, 1, "one run, one start line: {stored:?}");
    assert!(stored.iter().any(|line| line.contains("All servers stopped.")), "its last lines: {stored:?}");
    assert!(!stored.iter().any(|line| line.contains("hunter2")), "X4: a typed password is never kept");
    assert_eq!(count("[rcon] 127.0.0.1:50000: password ********"), 1, "{stored:?}");
    let files: Vec<_> = std::fs::read_dir(install.data().join("consoles")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files.len(), 1, "one spool, emptied, and no copies beside it: {files:?}");
}

#[test]
fn a_window_watches_the_servers_the_events_and_a_servers_console_live() {
    use service::feed::Update;
    let mut install = Install::new("feed");
    install.add_server("Alpha", true);
    install.ok(&["server", "start", "Alpha"]);
    install.wait_row("Alpha", "up", |row| running(row) && row["console"] == "connected");
    let data = service::DataFolder::new(&install.data());
    let (tx, rx) = std::sync::mpsc::channel();
    let watching = std::thread::spawn(move || {
        let request = service::ipc::Request::Watch { console: Some("Alpha".into()), after: None };
        service::ipc::watch(&data, &request, |update| tx.send(update).is_ok())
    });
    let next = |what: &str, wanted: &dyn Fn(&Update) -> bool| -> Update {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(update) if wanted(&update) => return update,
                Ok(_) => {}
                Err(_) => panic!("no {what} within {} s", PATIENCE.as_secs()),
            }
        }
    };
    let Update::Snapshot { snapshot } = next("snapshot", &|u| matches!(u, Update::Snapshot { .. })) else { unreachable!() };
    let row = &snapshot.status.rows[0];
    assert_eq!((row.name.as_str(), row.phase.as_str()), ("Alpha", "running"));
    assert!(row.uptime.is_some() && !row.face.is_empty(), "{row:?}");
    let Update::Events { events } = next("events", &|u| matches!(u, Update::Events { .. })) else { unreachable!() };
    assert!(events.iter().any(|e| e.part == "SUPT" && e.server_name == "Alpha"), "{events:?}");
    let Update::Console { lines, history, .. } = next("its console", &|u| matches!(u, Update::Console { .. })) else { unreachable!() };
    assert!(history && lines.iter().any(|l| l.tone == service::output::Tone::Start), "{lines:?}");

    // Lines as they're read, and events as they're written
    install.print("Alpha", &["a fresh line \u{1b}[2J"]);
    next("the fresh line", &|u| matches!(u, Update::Console { lines, history: false, .. } if lines.iter().any(|l| l.text.starts_with("a fresh line"))));
    install.ok(&["server", "restart", "Alpha", "--now", "--reason", "watched"]);
    next("the restart's event", &|u| matches!(u, Update::Events { events } if events.iter().any(|e| e.text.contains("watched"))));

    // Another window opened: the one watching is asked to come forward
    let reply = service::ipc::ask(&service::DataFolder::new(&install.data()), &service::ipc::Request::Raise, service::ipc::ANSWER_WAIT).unwrap();
    assert!(reply.ok, "{reply:?}");
    next("raise", &|u| matches!(u, Update::Raise));

    // Huragok closing ends the watch
    install.wait_row("Alpha", "back", |row| running(row) && row["console"] == "connected");
    install.ok(&["server", "stop", "Alpha", "--now"]);
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());
    install.ok(&["stop"]);
    drop(rx);
    assert!(watching.join().unwrap().is_ok(), "it ends when the service does");
}

/// Each request the fake stats service received: its first line and its body.
type Received = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

/// The stats service, faked (never the real one): answers each game's report 202 and anything else 404, and keeps
/// each request's first line and body. On a port of its own outside 49170-49199.
struct FakeStats {
    port: u16,
    received: Received,
}

impl FakeStats {
    fn start() -> FakeStats {
        let start = 46900 + (std::process::id() % 90) as u16;
        let listener = (0..90u16)
            .find_map(|offset| std::net::TcpListener::bind(("127.0.0.1", 46900 + (start - 46900 + offset) % 90)).ok())
            .expect("a free port in 46900-46989");
        let port = listener.local_addr().unwrap().port();
        let received: Received = std::sync::Arc::default();
        let kept = std::sync::Arc::clone(&received);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                use std::io::Write;
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    let read = stream.read(&mut chunk).unwrap_or(0);
                    if read == 0 {
                        break None;
                    }
                    bytes.extend_from_slice(&chunk[..read]);
                    if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(at + 4);
                    }
                };
                let Some(head_end) = head_end else { continue };
                let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
                let length: usize = head
                    .lines()
                    .find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|n| n.trim().parse().unwrap_or(0)))
                    .unwrap_or(0);
                while bytes.len() < head_end + length {
                    let read = stream.read(&mut chunk).unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..read]);
                }
                let first = head.lines().next().unwrap_or("").to_string();
                let report = first.starts_with("POST /v1/matches");
                kept.lock().unwrap().push((first, bytes[head_end..].to_vec()));
                let (status, body) = if report { ("202 Accepted", "{\"ok\": true}") } else { ("404 Not Found", "{\"error\": \"not found\"}") };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            }
        });
        FakeStats { port, received }
    }
}

#[test]
fn a_servers_game_reports_go_through_the_relay_to_its_service_and_each_game_is_kept_with_its_kill_feed() {
    let mut install = Install::new("stats");
    let service = FakeStats::start();
    install.add_server("Alpha", true);
    // Its own stats_server names the service: Huragok stands between them through its environment (B1), and the
    // file is never written
    let config = install.folder("Alpha").join("dedicated.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("stats_server = \"http://127.0.0.1:{}\"\n{text}", service.port)).unwrap();
    let written = std::fs::read(&config).unwrap();
    install.ok(&["server", "start", "Alpha"]);
    install.wait_row("Alpha", "up, its console signed in", |row| running(row) && row["console"] == "connected");
    install.wait_for("its relay", || install.count("SELECT count(*) FROM stats_relay WHERE port BETWEEN 45600 AND 45999") == 1);

    // A game: who's on (each with their engine number: on already, so only `players` tells of them), a kill, then its
    // report
    let (alice, bob) = ("c".repeat(64), "d".repeat(64));
    install.wait_row("Alpha", "nobody on yet, as its console read it", |row| row["players"] == 0);
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "quiet": true, "number": 1, "name": "Alpha", "id": alice, "engine_id": "1"}),
        serde_json::json!({"event": "join", "quiet": true, "number": 2, "name": "Bravo", "id": bob, "engine_id": "2"}),
        serde_json::json!({"event": "phase", "phase": "playing"}),
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 75}),
    ]);
    // A new game, and a kill naming engine numbers not known yet: who's who is read again (and the kill is in, the
    // console's events arriving in order). Waited for its answer, not its asking: the row counts the two only once
    // Huragok has read `players`, and the kill feed takes the same answer as it does, so the report can't come first
    install.wait_row("Alpha", "who's who read for the game", |row| row["players"] == 2);
    // Two Spartan Laser kills by Alpha within four seconds, everyone known: their medals go in the kill feed, by the
    // kill that earned them (decided 4 December 2026)
    install.announce("Alpha", &[
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 21}),
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 21}),
        serde_json::json!({"event": "join", "number": 3, "name": "Charlie", "id": "e".repeat(64), "engine_id": "3"}),
    ]);
    // The console's events arrive in order: once the join after them is heard, the kills are in its feed
    install.wait_row("Alpha", "the kills heard", |row| row["players"] == 3);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let player = |id: &str, name: &str, team: i64, place: i64, kills: i64| {
        serde_json::json!({"id": id, "name": name, "team": team, "place": place, "score": kills, "kills": kills, "deaths": 1,
                           "assists": 0, "betrayals": 0, "suicides": 0, "headshots": 0, "best_streak": kills, "time_played": 600,
                           "quit": false, "medals": {"double_kill": 1}})
    };
    let report = serde_json::json!({"report": {"protocol": 1, "game_id": "e2e-game-1", "map": "guardian", "map_title": "Guardian",
        "variant": "Team Slayer", "mode": "Slayer", "team_game": true, "ranked": true, "started_at": now - 600, "ended_at": now + 20,
        "team_scores": {"0": 50, "1": 41}, "players": [player(&alice, "Alpha", 0, 1, 12), player(&bob, "Bravo", 1, 2, 1)]},
        "key": "stand-in-key=", "signature": "signed="});
    let body = report.to_string();
    process::stand_in::hand(&install.folder("Alpha"), "fake_report", &body);
    let answer = install.folder("Alpha").join("fake_report.answer");
    install.wait_for("the service's answer, back through the relay", || std::fs::read_to_string(&answer).is_ok_and(|a| a.contains("202")));
    let received = service.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1, "only the report: nothing else reached the service");
    assert_eq!(received[0].0, "POST /v1/matches?protocol=2 HTTP/1.1", "its path and query string as sent");
    assert_eq!(received[0].1, body.as_bytes(), "byte for byte: it's signed");
    install.wait_for("the game kept", || install.count("SELECT count(*) FROM games WHERE game_id = 'e2e-game-1'") == 1);
    assert_eq!(install.count("SELECT count(*) FROM game_reports WHERE status = 202"), 1);
    assert_eq!(install.count("SELECT count(*) FROM game_players"), 2);
    assert_eq!(install.count("SELECT count(*) FROM game_medals"), 2);
    assert_eq!(install.count("SELECT count(*) FROM game_kills"), 1, "its kill feed");
    let game = install.count("SELECT id FROM games WHERE game_id = 'e2e-game-1'");
    let kills = stats::kills::feed(install.db().conn(), game).unwrap().expect("its kill feed");
    let medals: Vec<Vec<String>> = kills.iter().map(|kill| kill.medals.clone()).collect();
    assert_eq!(medals, [vec![], vec!["Laser Kill".to_owned()], vec!["Double Kill".to_owned(), "Laser Kill".to_owned()]], "each kill's medals beside it");
    assert_eq!(install.count("SELECT count(*) FROM events WHERE kind = 'stats.medal'"), 0, "no lines of their own");
    assert_eq!(install.count("SELECT count(*) FROM events WHERE kind = 'stats.game' AND part = 'SUPT'"), 1);
    assert_eq!(std::fs::read(&config).unwrap(), written, "nothing written into the server's file");

    // Huragok stops and starts again: the relay listens on the same port, so a server still running reaches the
    // service at once
    let port = install.count("SELECT port FROM stats_relay");
    install.ok(&["stop"]);
    assert!(!install.lock_held());
    assert!(std::net::TcpStream::connect(("127.0.0.1", port as u16)).is_err(), "nothing listens while Huragok is away");
    install.ok(&["server", "start", "Alpha"]); // starts Huragok, which picks the server up
    install.wait_row("Alpha", "picked up", |row| running(row) && row["console"] == "connected");
    install.wait_for("the relay again", || std::net::TcpStream::connect(("127.0.0.1", port as u16)).is_ok());
    process::stand_in::hand(&install.folder("Alpha"), "fake_report", report.to_string().replace("e2e-game-1", "e2e-game-2"));
    std::fs::remove_file(&answer).ok();
    install.wait_for("the second game kept", || install.count("SELECT count(*) FROM games") == 2);
}

#[test]
fn a_servers_rounds_live_medals_crashes_and_playlist_are_followed_as_0_10_12_says_them() {
    // E8 (design/health-and-stats.md): a playlist of two games with Flood in it, on a server whose game folder has Halo 3
    // but not the Flood map
    let mut install = Install::new("health");
    install.add_server("Alpha", true);
    let folder = install.folder("Alpha");
    std::fs::create_dir_all(folder.join("playlists")).unwrap();
    std::fs::write(folder.join("playlists").join("two.json"), r#"{ "version": 2, "name": "Two", "games": [
        {"map": "Guardian", "game": "Slayer"}, {"map": "Narrows", "game": "Flood Infection"} ] }"#).unwrap();
    let config = folder.join("dedicated.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}playlist = \"playlists/two.json\"\n")).unwrap();
    install.ok(&["server", "start", "Alpha"]);
    install.wait_row("Alpha", "up, its console signed in and its players read", |row| {
        running(row) && row["console"] == "connected" && row["players"] == 0
    });
    // What it plays, read and never changed (D30, P29): two games (no vote), and Flood without its map
    install.wait_for("the playlist's warnings", || {
        install.count("SELECT count(*) FROM warnings WHERE rule IN ('playlist-few-games', 'flood-map-missing')") == 2
    });
    // Two players on (each with their engine number), then a game: seen from its start
    let (alice, bob) = ("c".repeat(64), "d".repeat(64));
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "quiet": true, "number": 1, "name": "Alice", "id": alice, "engine_id": "1"}),
        serde_json::json!({"event": "join", "quiet": true, "number": 2, "name": "Bob", "id": bob, "engine_id": "2"}),
        serde_json::json!({"event": "phase", "phase": "no_game", "map": "Guardian", "mode": "Slayer"}),
    ]);
    install.wait_row("Alpha", "who's who read", |row| row["players"] == 2);
    install.announce("Alpha", &[serde_json::json!({"event": "phase", "phase": "playing", "map": "Guardian", "mode": "Slayer"})]);
    install.wait_row("Alpha", "its game on", |row| row["game"].as_str().is_some_and(|game| game.contains("playing")));
    // How it keeps up, from its console's health (P27), on its row
    std::fs::write(folder.join("fake_health"), r#"{"frame_rate": 41.2, "frame_ms_p99": 40.0, "frame_ms_max": 120.0, "seconds_behind_last_minute": 30}"#).unwrap();
    install.wait_row("Alpha", "its frame rate on its row", |row| {
        row["detail"].as_str().is_some_and(|detail| detail.contains("41 fps · p99 40.0 ms · longest 120.0 ms · behind 30 s of the last minute"))
    });
    // Two kills by Alice within four seconds: a Double Kill, kept with its kill in the game's kill feed (its report's
    // test reads it back), never a line of its own (decided 4 December 2026): checked once the round is kept
    install.announce("Alpha", &[
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 11}),
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 11}),
    ]);
    // The game ends: its round is kept with counts only (P26)
    install.announce("Alpha", &[serde_json::json!({"event": "phase", "phase": "finished", "map": "Guardian", "mode": "Slayer"})]);
    wait_count(&install, "the round", "SELECT count(*) FROM rounds WHERE map = 'Guardian' AND mode = 'Slayer' AND players_peak = 2 AND players_end = 2");
    // Shown on its row (decided 4 December 2026): the window's server, opened, and `huragok status --json`
    install.wait_row("Alpha", "its rounds on its row", |row| {
        row["rounds"].as_str() == Some("Rounds, last 7 days: 1 · Slayer on Guardian 1 (2 on at most, 1 min)")
    });
    assert_eq!(install.count("SELECT count(*) FROM events WHERE kind = 'stats.medal'"), 0, "medals are no lines of their own");
    // Its game crashes: said with its class and the players it dropped, as a crash the window raises its banner for (P28)
    process::stand_in::hand(&folder, "fake_print", "[server] \"Alpha\": the engine ended; starting it again with the next game\n");
    install.wait_for("the crash", || {
        install.count("SELECT count(*) FROM events WHERE kind = 'crash' AND text LIKE 'its game crashed (the engine ended)%2 players dropped'") == 1
    });
    // A crash with an exception, as 0.10.12 says one (provoked on a test server, decided 4 December 2026): its game writes
    // the fault in its server.log as it ends, then the supervisor's line quotes it in brackets of its own (read as
    // nothing before): said with the fault, as its log said it
    process::stand_in::hand(&folder, "fake_log", "[runtime] exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)\n[runtime] the fault at 0x2d7dbbecfff is in translated code: +0xafcfff in the translation of image 0x180000000 placed at 0x2d7db0f0000\n");
    install.wait_for("the stand-in to write its fault", || !folder.join("fake_log").exists() && !folder.join("fake_log.taking").exists());
    process::stand_in::hand(&folder, "fake_print", "[server] \"Alpha\" stopped after 757 s (it crashed (exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)); if this keeps happening, send its log with a bug report): starting again in 1 s. See server.log.\n");
    install.wait_for("the crash with its fault", || {
        install.count("SELECT count(*) FROM events WHERE kind = 'crash' AND text LIKE 'its game crashed (an exception)%players dropped. Its log: an access violation reading 0x10 (exception 0xc0000005 at 0x2d7dbbecfff), in the game''s code at +0xafcfff of image 0x180000000'") == 1
    });
    install.ok(&["stop"]);
}

// ---- event rules (E9) ---------------------------------------------------------------------------------------------------

#[test]
fn event_rules_fire_through_the_service_on_joins_medals_the_frame_rate_and_a_game_and_each_run_is_kept() {
    // E9 stage 4 (design/rules-engine.md): rules kept before Huragok starts (their editors are stage 6), fired by what
    // the stand-in's console says and what the service works out (a live medal, the frame rate from `health`)
    use vergil::event_rules::{EventRule, Step, Trigger, Where};
    let mut install = Install::new("rules");
    install.add_server("Alpha", true);
    let folder = install.folder("Alpha");
    {
        let db = install.db();
        let book = vergil::Book::new(db.conn());
        let welcome = EventRule::new(
            "Welcome",
            Trigger::Join,
            vec![Step::TellPlayer { text: "Welcome to {server}, {player}: {players} on now.".into() }, Step::Post { channel: "123456789012345678".into(), text: "{player} joined".into() }],
        );
        let medal = EventRule::new("Doubles", Trigger::Medal { medals: vec!["Double Kill".into()] }, vec![Step::Say { to: Where::Here, text: "{medal} for {player}!".into(), color: None }]);
        let lag = EventRule::new("Lag", Trigger::FrameRateUnder { fps: 50 }, vec![Step::Say { to: Where::Every, text: "{server} is behind: {fps} fps".into(), color: None }]);
        let shuffle = EventRule::new("Shuffle", Trigger::GameStart, vec![Step::Shuffle]);
        for rule in [welcome, medal, lag, shuffle] {
            book.save_event_rule(&rule, "Host", 0).unwrap().unwrap();
        }
    }
    // A game's frame rate under 50 from its first reading with players on
    std::fs::write(folder.join("fake_health"), r#"{"frame_rate": 31.4}"#).unwrap();
    install.ok(&["server", "start", "Alpha"]);
    // Up, signed in and its players read before anything is said (events sent sooner can come before Huragok listens)
    install.wait_row("Alpha", "up, its console signed in and its players read", |row| running(row) && row["console"] == "connected" && row["players"] == 0);
    let (alice, bob) = ("c".repeat(64), "d".repeat(64));
    install.announce("Alpha", &[
        serde_json::json!({"event": "join", "number": 1, "name": "Alice", "id": alice, "ip": "203.0.113.1", "engine_id": "1"}),
        serde_json::json!({"event": "join", "number": 2, "name": "Bob", "id": bob, "ip": "203.0.113.2", "engine_id": "2"}),
    ]);
    install.wait_for("Bob welcomed", || install.commands("Alpha").iter().any(|c| *c == format!("tell {bob} Welcome to Alpha, Bob: 2 on now.")));
    install.wait_for("the welcomes' runs", || install.count("SELECT count(*) FROM event_rule_runs WHERE name = 'Welcome' AND how = 'ran'") == 2);
    let result: String = install.db().conn().query_row("SELECT result FROM event_rule_runs WHERE name = 'Welcome' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(result, "tell Bob on Alpha: done; post to Discord: not posted (the Discord bot isn't on)");
    // The frame rate, read from its console's health with players on
    install.wait_for("the lag said", || install.commands("Alpha").iter().any(|c| c == "say Alpha is behind: 31 fps"));
    // A game seen from its start (who's who read first by the service's own look, for the kills: a refresh after the
    // welcomes): its teams shuffled, on the ledger as Vergil's with source rule
    let welcomed = install.commands("Alpha").iter().rposition(|c| c.starts_with(&format!("tell {bob} Welcome"))).unwrap();
    install.wait_for("who's who read", || install.commands("Alpha").iter().skip(welcomed).any(|c| c == "health"));
    install.announce("Alpha", &[
        serde_json::json!({"event": "phase", "phase": "no_game", "map": "Guardian", "mode": "Slayer"}),
        serde_json::json!({"event": "phase", "phase": "playing", "map": "Guardian", "mode": "Slayer"}),
    ]);
    install.wait_for("the shuffle", || install.commands("Alpha").iter().any(|c| c == "shuffle"));
    wait_count(&install, "the shuffle on the ledger", "SELECT count(*) FROM actions WHERE kind = 'shuffle' AND source = 'rule' AND by_name = 'Vergil' AND reason = 'rule: Shuffle'");
    // Two kills by Alice within four seconds: the service's live medal, a moment for the rules
    install.announce("Alpha", &[
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 11}),
        serde_json::json!({"event": "kill", "killer": "1", "victim": "2", "report": 11}),
    ]);
    install.wait_for("the medal said", || install.commands("Alpha").iter().any(|c| c == "say Double Kill for Alice!"));
    // Its dry run from the terminal (E9 stage 6): what it would say, nothing sent; then sent once, as a test run
    let tried = install.ok(&["event-rules", "try", "Doubles", "Alpha"]);
    assert!(tried.contains("A dry run of “Doubles” on Alpha: nothing was sent.") && tried.contains("say on Alpha: “Double Kill for Example Player!”"), "{tried}");
    assert!(!install.commands("Alpha").iter().any(|c| c == "say Double Kill for Example Player!"));
    let sent = install.ok(&["event-rules", "try", "Doubles", "--send", "--yes"]);
    assert!(sent.contains("“Doubles” was sent once on Alpha, as a test run"), "{sent}");
    install.wait_for("the test run said", || install.commands("Alpha").iter().any(|c| c == "say Double Kill for Example Player!"));
    wait_count(&install, "the test run kept", "SELECT count(*) FROM event_rule_runs WHERE name = 'Doubles' AND how = 'test'");
    install.ok(&["stop"]);
}

// ---- export, import, report, clean up (E8, X8) ------------------------------------------------------------------------

#[test]
fn export_import_report_and_clean_up_through_the_commands() {
    // The old Huragok, never started here: its database as Huragok left it, a (fake) token and an address in a line
    let old = Install::new("moving-old");
    let (alice, bravo) = ("a".repeat(64), "b".repeat(64));
    {
        let db = old.db();
        db.conn()
            .execute_batch(&format!(
                "INSERT INTO players (id, player_id, first_seen, last_seen, name) VALUES (1, '{alice}', 1, 1, 'Alice'), (2, '{bravo}', 1, 1, 'Bravo');
                 INSERT INTO ranks (player, rank, by_name, time) VALUES (1, 'faculty', 'Host', 1), (2, 'member', 'Host', 1);
                 INSERT INTO actions (id, time, kind, player, by_name, source) VALUES (1, 5, 'ban', 2, 'Alice', 'command');
                 INSERT INTO secrets (name, value, set_at) VALUES ('discord_token', CAST('fake.token.value' AS BLOB), 1);
                 INSERT INTO events (time, part, level, kind, text) VALUES (CAST(strftime('%s', 'now') AS INTEGER), 'VRGL', 'warning', 'log', 'Bravo joined from 203.0.113.7 saying fake.token.value');"
            ))
            .unwrap();
    }
    // Export works alone (A4): Huragok isn't running there, and isn't started
    let file = old.root.join("moving.db.zst");
    let file_text = file.display().to_string();
    assert_eq!(old.run(&["export", "--parts", "everything"]).status.code(), Some(2), "not a part");
    let said = old.ok(&["export", "--parts", "ranks,moderation", "--secret", "token", "-o", &file_text]);
    assert!(said.contains("Exported: ") && said.contains("whoever has the bot's token runs your bot: keep the file private"), "{said}");
    assert!(file.is_file());
    assert!(!old.lock_held(), "export never starts Huragok");
    // A report on it: written with nothing running; never a secret, never a player's address
    let report = old.root.join("report.txt");
    let said = old.ok(&["report", "-o", &report.display().to_string()]);
    assert!(said.contains("No secret is in it, nor any player's address"), "{said}");
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("Huragok isn't running") && text.contains("== Events") && text.contains(&format!("schema {}", db::SCHEMA_VERSION)), "{text}");
    assert!(text.contains("Bravo joined from (an address) saying (a secret, taken out)"), "{text}");
    assert!(!text.contains("fake.token.value") && !text.contains("203.0.113.7"), "{text}");
    assert!(!old.lock_held(), "report never starts Huragok either");

    // The new Huragok: a look first (through the service, started for it), changing nothing
    let new = Install::new("moving-new");
    let looked = new.ok(&["import", &file_text, "--check"]);
    assert!(looked.contains("cases on the ledger: 1 added") && looked.contains(&format!("Gives Alice {} faculty (was no rank)", &alice[..8])), "{looked}");
    assert_eq!(new.count("SELECT COUNT(*) FROM ranks"), 0, "a look changes nothing");
    // It gives faculty: the extra confirm (D24); nobody to answer, nothing done; --yes imports it
    let asked = new.run(&["import", &file_text]);
    assert_eq!(asked.status.code(), Some(1));
    let out = String::from_utf8_lossy(&asked.stdout).to_string();
    assert!(out.contains("This import gives Alice") && out.contains("Nobody is here to answer, so nothing was done"), "{out}");
    assert_eq!(new.count("SELECT COUNT(*) FROM ranks"), 0);
    let done = new.ok(&["import", &file_text, "--yes"]);
    assert!(done.contains("cases on the ledger: 1 added") && done.contains("comes in"), "{done}");
    assert_eq!(new.count("SELECT COUNT(*) FROM ranks"), 2);
    assert_eq!(new.count("SELECT COUNT(*) FROM actions WHERE id = 1 AND kind = 'ban'"), 1);
    assert_eq!(new.count("SELECT COUNT(*) FROM secrets WHERE name = 'discord_token'"), 1, "the token, picked, came in");
    assert!(!done.contains("fake.token.value"), "a secret's value is never said");
    let again = new.run(&["import", &file_text, "--yes"]);
    assert!(String::from_utf8_lossy(&again.stderr).contains("imported here already"), "{again:?}");
    assert_eq!(new.count("SELECT COUNT(*) FROM events WHERE kind = 'import'"), 5, "each look and import said in the log");

    // Clean up: an export and a self-test's report left in the data folder, each with its size; only what's picked goes
    std::fs::write(new.data().join("huragok-export-2026-01-01-000000.db.zst"), vec![0u8; 5000]).unwrap();
    std::fs::write(new.data().join("selftest-20260101-000000.txt"), "OK").unwrap();
    let listed = new.ok(&["cleanup"]);
    assert!(listed.contains("1. an export left here (it may hold secrets) · 5.0 KB") && listed.contains("2. a self-test's report · 2 bytes"), "{listed}");
    assert!(!listed.contains("huragok.db ·") && !listed.contains("huragok.lock"), "{listed}");
    let asked = new.run(&["cleanup", "remove", "2"]);
    assert_eq!(asked.status.code(), Some(1), "asked first: nobody to answer");
    assert!(new.data().join("selftest-20260101-000000.txt").exists());
    let removed = new.ok(&["cleanup", "remove", "2", "--yes"]);
    assert!(removed.contains("Removed ") && !new.data().join("selftest-20260101-000000.txt").exists(), "{removed}");
    assert!(new.data().join("huragok-export-2026-01-01-000000.db.zst").exists(), "not picked: kept");
    assert_eq!(new.run(&["cleanup", "remove", "9"]).status.code(), Some(2), "not a number it listed");
    // The report while it runs: the running service's status
    let report = new.root.join("report.txt");
    new.ok(&["report", "-o", &report.display().to_string()]);
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(!text.contains("Huragok isn't running") && text.contains("· process "), "{text}");
    new.ok(&["stop"]);
}

#[test]
fn logs_follow_prints_each_line_once_however_it_joins() {
    // A line written between the service's feed ticks comes in a new watch's first batch (read from the database) and
    // again in the next tick's: printed once (the audit of 7 December 2026, G4; before, 4 rounds of 5 printed it twice)
    let install = Install::new("follow-once");
    install.ok(&["names", "ban", "Lineonce0"]); // starts Huragok
    let mut doubled = Vec::new();
    for round in 1..=5 {
        let name = format!("Lineonce{round}");
        install.ok(&["names", "ban", &name]);
        let follow = install.following(&["logs", "--follow"]);
        follow.wait_for(&format!("banned the name {name}"));
        // A tick or two for the feed to send what was written since its last
        std::thread::sleep(Duration::from_secs(3));
        let lines = follow.lines.lock().unwrap().clone();
        let times = lines.iter().filter(|line| line.contains(&format!("banned the name {name}"))).count();
        if times > 1 {
            doubled.push(format!("round {round}: printed {times} times: {lines:?}"));
        }
    }
    install.ok(&["stop"]);
    assert!(doubled.is_empty(), "lines printed twice by logs --follow:\n{}", doubled.join("\n"));
}

#[test]
fn check_json_and_a_declined_takeover_exit_1_so_a_script_can_tell() {
    // The guide's exit codes (the audit of 7 December 2026, G15): `check --json` exited 0 whatever was wrong, and a
    // takeover nobody could answer said "nothing was changed" and exited 0
    let install = Install::new("exit-codes");
    install.add_server("Alpha", false); // no console: a warning check counts as wrong
    install.ok(&["server", "start", "Alpha"]);
    install.wait_for("its no-console warning", || install.count("SELECT count(*) FROM warnings WHERE rule = 'no-console'") == 1);
    let text = install.run(&["check"]);
    assert_eq!(text.status.code(), Some(1), "{}", String::from_utf8_lossy(&text.stdout));
    let json = install.run(&["check", "--json"]);
    assert_eq!(json.status.code(), Some(1), "{}", String::from_utf8_lossy(&json.stdout));
    let listed: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert!(listed[0]["warnings"].as_array().is_some_and(|w| !w.is_empty()), "{listed}");
    install.ok(&["server", "stop", "Alpha", "--now"]);
    install.ok(&["stop"]);
    // A takeover stopped half way, nobody here to answer whether to finish it: nothing done, and it says so with 1
    std::fs::write(install.data().join(service::handover::JOURNAL), "{}").unwrap();
    let declined = install.run(&["takeover"]);
    let said = String::from_utf8_lossy(&declined.stdout).to_string();
    assert!(said.contains("Nobody is here to answer"), "{said}");
    assert_eq!(declined.status.code(), Some(1), "{said}");
    assert_eq!(install.run(&["takeover", "--check"]).status.code(), Some(0), "a look changes nothing and fails nothing");
}
