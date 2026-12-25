//! `huragok console` end to end (L3): the console's own connection (`console::link::ServiceLink`) onto a real service
//! for a test's data folder, with the stand-in server (`process::stand_in`, as `huragok-stand-in`) on 127.0.0.1, the
//! console drawn into ratatui's `TestBackend` and driven by its keys. It sees the server and starts it. Every wait is
//! on a condition, looked at every 100 ms up to a generous limit; never a fixed sleep.
//!
//! The service is started by a command, as the host's terminal would; the stand-in watches this test's process
//! (`HURAGOK_STAND_IN_WATCH`), and on drop Huragok is stopped and everything it ran is ended.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use console::Console;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(120);

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199), apart from the other end-to-end
/// files' ranges.
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    for offset in 0..200u16 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 47200 + ((std::process::id() % 200) as u16 + offset + step * 7) % 200;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 47200-47399");
}

/// A test's own data and servers folders; on drop, Huragok is stopped and everything it ran is ended.
struct Install {
    root: PathBuf,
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

    /// A server folder as `dedicated init` makes it, the stand-in its program, its console on 127.0.0.1.
    fn add_server(&self, name: &str) {
        let port = free_port();
        let folder = self.root.join("servers").join(name);
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), folder.join(program)).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        std::fs::write(folder.join("fake_rcon"), format!("{port} e2e-password-1")).unwrap();
        let toml = format!(
            "[rcon]\npassword = \"e2e-password-1\"\naddress = \"127.0.0.1\"\n\n[master]\nenabled = false\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"
        );
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    /// Runs a command to its end; whether it succeeded, and what it said.
    fn run(&self, args: &[&str]) -> (bool, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_huragok"))
            .args(args)
            .arg("--data")
            .arg(self.data())
            .arg("--servers")
            .arg(self.root.join("servers"))
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "900")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("huragok runs");
        let (tx, rx) = std::sync::mpsc::channel();
        let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
        for mut pipe in pipes {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                let _ = tx.send(bytes);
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
        let mut said = String::new();
        for _ in 0..2 {
            let bytes = rx.recv_timeout(Duration::from_secs(20)).expect("its output closes once it ends");
            said.push_str(&String::from_utf8_lossy(&bytes));
        }
        (status.success(), said)
    }

    fn ok(&self, args: &[&str]) -> String {
        let (ok, said) = self.run(args);
        assert!(ok, "huragok {args:?} failed: {said}");
        said
    }

    /// A server's row in `status`, once the service answers; its processes remembered, to end them.
    fn row(&mut self, name: &str) -> Option<Value> {
        let (ok, said) = self.run(&["status", "--json"]);
        if !ok {
            return None;
        }
        let reply: Value = serde_json::from_str(said.trim()).ok()?;
        let status = reply.get("status")?.clone();
        let pids = status.get("pid").and_then(Value::as_u64).into_iter().chain(status["rows"].as_array().into_iter().flatten().filter_map(|row| row.get("pid").and_then(Value::as_u64)));
        for pid in pids {
            let pid = pid as u32;
            if !self.seen.iter().any(|known| known.pid == pid)
                && let Some(process) = process::ProcessTable::of(&[pid]).process(pid)
            {
                self.seen.push(process);
            }
        }
        status["rows"].as_array()?.iter().find(|row| row["name"] == name).cloned()
    }

    fn wait_row(&mut self, name: &str, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(row) = self.row(name)
                && wanted(&row)
            {
                return row;
            }
            assert!(Instant::now() < deadline, "waited {} s for {name} {what}", PATIENCE.as_secs());
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        if service::lock::held(&service::DataFolder::new(&self.data())) {
            let _ = self.run(&["stop"]);
        }
        for known in self.seen.iter().rev() {
            process::kill_tree(*known); // only if that same process still runs
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn running(row: &Value) -> bool {
    row["phase"] == "running" && row["pid"].is_u64()
}

/// The console as it draws now, a line each row.
fn screen(console: &mut Console, terminal: &mut Terminal<TestBackend>, started: Instant) -> String {
    let now = started.elapsed().as_secs_f64();
    console.pump(now);
    terminal.draw(|frame| console.draw(frame, now)).unwrap();
    let buffer = terminal.backend().buffer();
    let area = buffer.area;
    (0..area.height).map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Draws the console until `wanted` holds for its screen; the screen it held for.
fn wait_screen(console: &mut Console, terminal: &mut Terminal<TestBackend>, started: Instant, what: &str, wanted: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let shown = screen(console, terminal, started);
        if wanted(&shown) {
            return shown;
        }
        assert!(Instant::now() < deadline, "the console never showed {what} in {} seconds:\n{shown}", PATIENCE.as_secs());
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_console_sees_a_server_and_starts_it() {
    let mut install = Install::new("console");
    install.add_server("Alpha");
    // Alpha starts with Huragok by default: set not to, and stopped, so the console is what starts it
    install.ok(&["server", "set", "Alpha", "autostart", "false"]);
    install.wait_row("Alpha", "up as Huragok started", running);
    install.ok(&["server", "stop", "Alpha", "--now"]);
    install.wait_row("Alpha", "stopped", |row| row["phase"] == "idle" && row["pid"].is_null());

    // The console onto this data folder's own service (nothing to start: it runs)
    let starter: console::link::Starter = Arc::new(|| Err("the test starts Huragok itself".into()));
    let link = console::link::ServiceLink::new(service::DataFolder::new(&install.data()), starter);
    let mut console = Console::new(Box::new(link), "<data folder>");
    console.set_auto_start(false);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    let started = Instant::now();
    let shown = wait_screen(&mut console, &mut terminal, started, "Alpha, stopped", |s| s.contains("[1] Alpha") && s.contains("stopped"));
    assert!(shown.contains("SUPERINTENDENT"), "the mood line, as the service says it:\n{shown}");

    // Picked and started with its key
    console.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), started.elapsed().as_secs_f64());
    console.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE), started.elapsed().as_secs_f64());
    wait_screen(&mut console, &mut terminal, started, "the start's answer", |s| s.contains("Alpha: "));
    install.wait_row("Alpha", "started from the console", running);
    let shown = wait_screen(&mut console, &mut terminal, started, "Alpha running", |s| s.contains("RUNNING"));
    assert!(shown.contains("[1] Alpha"), "{shown}");
    drop(console);
}
