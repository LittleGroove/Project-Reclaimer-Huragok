//! What the tests share: a server folder in the system's temporary folder, the stand-in server, waiting on a
//! condition (generous: CI runners can be slow), and ending whatever a failed test left running.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use process::{Backend, Birth, ConsoleLog, Launch, Launched, Process, Server};

/// The longest anything here waits for a process to do what it should. Never a fixed sleep: a condition, looked at
/// every 50 ms, up to this.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// The stand-in server (`src/bin/fake_dedicated.rs`).
pub fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fake-dedicated"))
}

/// A backend whose Ctrl+Break helper is the stand-in.
pub fn backend() -> Backend {
    Backend::with_helper(fake())
}

/// A port free on TCP and UDP on 127.0.0.1, in a range of these tests' own (never 49170-49199): a running stand-in
/// holds its server's game port, so each folder's server has a port of its own.
pub fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let start = (std::process::id() % 200) as u16;
    for _ in 0..400 {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) as u16;
        let port = 47400 + (start + step * 7) % 200;
        let tcp = std::net::TcpListener::bind(("127.0.0.1", port)).is_ok();
        let udp = std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok();
        if tcp && udp {
            return port;
        }
    }
    panic!("no free port in 47400-47599");
}

/// A folder of its own for one test, removed when dropped (when nothing holds it any more).
pub struct Folder(PathBuf, u16);

impl Folder {
    pub fn new(test: &str) -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join("huragok-process-tests").join(format!("{test}-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let port = free_port();
        std::fs::write(path.join("dedicated.toml"), format!("[[server]]\nname = \"Alpha\"\nport = {port}\n")).unwrap();
        Folder(path, port)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Server Alpha's port.
    pub fn port(&self) -> u16 {
        self.1
    }

    pub fn console(&self) -> ConsoleLog {
        ConsoleLog::new(self.0.join("logs").join("console-alpha.log"))
    }

    /// A marker file the stand-in looks for (`fake_crash`, `fake_ignore_stop`, ...).
    pub fn mark(&self, name: &str) {
        std::fs::write(self.0.join(name), "").unwrap();
    }

    /// The launch of server Alpha from this folder.
    pub fn launch(&self) -> Launch {
        Launch {
            program: fake(),
            config: "dedicated.toml".into(),
            folder: self.0.clone(),
            server: "Alpha".into(),
            stats_server: None,
            console: self.console(),
        }
    }

    /// The console log's whole text.
    pub fn said(&self) -> String {
        std::fs::read_to_string(self.console().path()).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Waits until `condition` holds, looking every 50 ms, up to [`PATIENCE`]; panics with `what` if it never does.
pub fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !condition() {
        assert!(Instant::now() < deadline, "waited {} s for {what}", PATIENCE.as_secs());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ends a process tree when dropped, so a test that fails leaves nothing running.
pub struct Ends(pub Process);

impl Drop for Ends {
    fn drop(&mut self) {
        process::kill_tree(self.0);
    }
}

/// Launches server Alpha from `folder` and waits until the stand-in has said it's started (its stop handler is in
/// place from then on).
pub fn started(backend: &Backend, folder: &Folder) -> (Server, Ends) {
    let Launched { server, notes } = backend.launch(&folder.launch()).expect("the stand-in starts");
    let ends = Ends(server.process());
    assert!(besides_the_job(notes).is_empty());
    wait_for("the stand-in to say it's started", || folder.said().contains("] started (process"));
    (server, ends)
}

/// A launch's notes, without the one that says Windows kept the servers inside Huragok's job object: what it says
/// where the tests run inside a job that doesn't allow breaking away (some terminals and CI runners do that).
pub fn besides_the_job(notes: Vec<String>) -> Vec<String> {
    notes.into_iter().filter(|note| !note.starts_with("Windows won't start servers outside Huragok's job object")).collect()
}

/// The stand-in's first worker, from what it said.
pub fn worker_pid(folder: &Folder) -> u32 {
    let said = folder.said();
    let line = said.lines().find(|line| line.contains("] started (process")).expect("its start line");
    line.rsplit("worker ").next().and_then(|pid| pid.trim().parse().ok()).expect("its worker's number")
}

/// Whether a process with that number runs now (whatever it is).
pub fn alive(pid: u32) -> bool {
    process::ProcessTable::of(&[pid]).started(pid).is_some()
}

/// Another process's birth with the same number: the one given, one tick (or second) on.
pub fn another_birth(process: Process) -> Process {
    let birth = process.birth.map(|birth| match birth {
        Birth::Linux { boot, ticks } => Birth::Linux { boot, ticks: ticks + 1 },
        Birth::Windows { created } => Birth::Windows { created: created + 1 },
        Birth::MacOs { seconds } => Birth::MacOs { seconds: seconds + 1 },
    });
    Process { birth, ..process }
}
