//! Nothing Huragok keeps or sends names the computer or the account it runs as (decided 24 December 2026), end to end:
//! the service run with the stand-in server in a sandbox whose profile folder, account and computer have made-up,
//! distinctive names (the environment's variables, as `process::private` reads them), then `huragok selftest`,
//! `huragok takeover --check` and `huragok report`; then every file in the data folder, the report and the
//! database's rows of text are searched for those names, and none is found.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use db::Db;

/// The account's made-up name, and its profile folder's last part.
const USER: &str = "Zq-Tester-41";
/// The computer's made-up name (its domain's too, as on a computer in no domain).
const COMPUTER: &str = "ZQ-PC-77";
/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(120);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Sandbox {
        let root = std::env::temp_dir().join("huragok-private-e2e").join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&root);
        let sandbox = Sandbox { root };
        std::fs::create_dir_all(sandbox.data()).unwrap();
        std::fs::create_dir_all(sandbox.servers()).unwrap();
        sandbox
    }

    /// The account's own folder: the data folder is in it.
    fn profile(&self) -> PathBuf {
        self.root.join("Users").join(USER)
    }

    fn data(&self) -> PathBuf {
        self.profile().join("Huragok data")
    }

    /// On "another drive": in a `Users` folder there, named for the account, and in a folder named for the computer.
    fn servers(&self) -> PathBuf {
        self.root.join("Other drive").join("Users").join(USER).join(format!("{COMPUTER} servers"))
    }

    /// A Python Huragok's folder, for `takeover --check` to read: in a folder named for the computer.
    fn python(&self) -> PathBuf {
        self.root.join(COMPUTER).join("python huragok")
    }

    fn add_server(&self, name: &str) {
        let port = free_port();
        let folder = self.servers().join(name);
        std::fs::create_dir_all(folder.join("game").join("halo3").join("maps")).unwrap();
        let program = if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" };
        std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), folder.join(program)).unwrap();
        std::fs::write(folder.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
        std::fs::write(folder.join("game").join("halo3").join("maps").join("shared.map"), b"").unwrap();
        std::fs::write(folder.join("fake_rcon"), format!("{port} e2e-private-pass-1")).unwrap();
        let toml = format!(
            "[rcon]\npassword = \"e2e-private-pass-1\"\naddress = \"127.0.0.1\"\n\n[master]\nenabled = false\n\n[defaults]\nhidden = true\n\n[[server]]\nname = \"{name}\"\nport = {port}\n"
        );
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
    }

    fn add_python(&self) {
        let python = self.python();
        std::fs::create_dir_all(python.join("engine").join("huragok")).unwrap();
        std::fs::create_dir_all(python.join("SERVERS").join("Alpha")).unwrap();
        std::fs::create_dir_all(python.join("records")).unwrap();
        std::fs::write(python.join("engine").join("huragok").join("__init__.py"), "__version__ = \"0.7.0\"\n").unwrap();
        std::fs::write(python.join("settings.toml"), "backend = \"process\"\n").unwrap();
        std::fs::write(python.join("SERVERS").join("Alpha").join("dedicated.toml"), "[[server]]\nname = \"Alpha\"\nport = 46180\n").unwrap();
        std::fs::write(python.join("records").join("running-servers.json"), "{}").unwrap();
    }

    /// `huragok <args> --data … --servers …`, as the made-up account on the made-up computer.
    fn huragok(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_huragok"))
            .args(args)
            .arg("--data")
            .arg(self.data())
            .arg("--servers")
            .arg(self.servers())
            .env("USERPROFILE", self.profile())
            .env("USERNAME", USER)
            .env("USERDOMAIN", COMPUTER)
            .env("COMPUTERNAME", COMPUTER)
            .env("HOME", self.profile())
            .env("USER", USER)
            .env("LOGNAME", USER)
            .env("HOSTNAME", COMPUTER)
            .env(process::stand_in::WATCH, std::process::id().to_string())
            .env(process::stand_in::LIFETIME_VAR, "300")
            // WSL's Ubuntu runs the tests as root: allowed here, never on a real install (selftest's own test)
            .env("HURAGOK_SELFTEST_ALLOW_ROOT", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.huragok(args);
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success(), "huragok {args:?} failed ({}): {said}", output.status);
        said
    }

    fn status(&self) -> String {
        String::from_utf8_lossy(&self.huragok(&["status"]).stdout).into_owned()
    }

    fn wait_for(&self, what: &str, condition: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let status = self.status();
            if condition(&status) {
                return;
            }
            assert!(Instant::now() < deadline, "waited {} s for {what}; last status: {status}", PATIENCE.as_secs());
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn db(&self) -> Db {
        Db::open(&self.data().join("huragok.db")).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.huragok(&["server", "stop", "all", "--now"]);
        let _ = self.huragok(&["stop"]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A port free on TCP and UDP, in a range of this test's own (never 49170-49199).
fn free_port() -> u16 {
    let start = 47100 + (std::process::id() % 100) as u16;
    for offset in 0..200u16 {
        let port = 47100 + (start - 47100 + offset) % 200;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 47100-47299");
}

/// Where each made-up name shows in `bytes`, any case (ASCII): the bytes searched as they are, text or not.
fn found(bytes: &[u8]) -> Vec<&'static str> {
    let lower = bytes.to_ascii_lowercase();
    [USER, COMPUTER]
        .into_iter()
        .filter(|name| {
            let name = name.to_ascii_lowercase().into_bytes();
            lower.windows(name.len()).any(|window| window == name.as_slice())
        })
        .collect()
}

/// Every file under `folder`, its own folders' included.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// Text columns of the database's rows, each as (where, text): the events (their lines and data), the servers'
/// console lines (uncompressed), the warnings, a server's fault and its restarts' reasons.
fn rows_of_text(db: &Db) -> Vec<(String, String)> {
    let conn = db.conn();
    let mut out = Vec::new();
    let mut read = |sql: &str, what: &str| {
        let mut statement = conn.prepare(sql).unwrap();
        let rows = statement.query_map([], |row| row.get::<_, Option<String>>(0)).unwrap();
        out.extend(rows.flatten().flatten().map(|text| (what.to_owned(), text)));
    };
    read("SELECT text FROM events", "an event's line");
    read("SELECT data FROM events", "an event's data");
    read("SELECT text FROM warnings", "a warning");
    read("SELECT fix FROM warnings", "a warning's fix");
    read("SELECT fault_reason FROM server_state", "a server's fault");
    read("SELECT why FROM restarts", "a restart's reason");
    let mut statement = conn.prepare("SELECT bytes FROM console").unwrap();
    let chunks: Vec<Vec<u8>> = statement.query_map([], |row| row.get(0)).unwrap().flatten().collect();
    for chunk in chunks {
        out.extend(service::output::decompress(&chunk).into_iter().map(|line| ("a console line".to_owned(), line)));
    }
    out
}

#[test]
fn nothing_huragok_keeps_or_sends_names_the_computer_or_its_account() {
    // The search first, on what's known to hold the names: a made-up buffer, and the file `takeover --check` reads
    assert_eq!(found(format!("x C:\\Users\\{USER}\\y on zq-pc-77").as_bytes()), [USER, COMPUTER]);
    assert!(found(b"nothing here: %USERPROFILE%, %USERNAME%, %COMPUTERNAME%").is_empty());

    let sandbox = Sandbox::new();
    sandbox.add_server("Alpha");
    sandbox.add_python();
    assert_eq!(found(sandbox.servers().join("Alpha").join("fake_rcon").to_string_lossy().as_bytes()), [USER, COMPUTER]);

    // A Huragok whose data folder has gone claimed the servers folder: taking its claim back is said in the startup
    // log and the events, naming both folders
    let gone = sandbox.profile().join("an older data folder");
    std::fs::write(sandbox.servers().join("huragok-claim.json"), serde_json::json!({ "data": gone.display().to_string() }).to_string()).unwrap();

    // A start (Huragok started with it), a restart and a stop
    sandbox.ok(&["server", "start", "Alpha"]);
    sandbox.wait_for("Alpha up", |status| status.contains("Alpha") && status.contains("RUNNING"));
    let said = sandbox.ok(&["server", "restart", "Alpha", "--now", "--reason", "the private e2e restart"]);
    // A restart now waits for its `dedicated check` and says how it went (decided 24 December 2026)
    assert!(said.contains("Alpha: `dedicated check` found nothing wrong in its settings: restarting now"), "{said}");
    let deadline = Instant::now() + PATIENCE;
    while sandbox.db().conn().query_row("SELECT count(*) FROM events WHERE kind = 'restart'", [], |row| row.get::<_, i64>(0)).unwrap() < 1 {
        assert!(Instant::now() < deadline, "the restart was never said");
        std::thread::sleep(Duration::from_millis(200));
    }
    sandbox.wait_for("Alpha up again", |status| status.contains("Alpha") && status.contains("RUNNING"));
    sandbox.ok(&["server", "stop", "Alpha", "--now"]);
    sandbox.wait_for("Alpha stopped", |status| status.contains("Alpha") && !status.contains("RUNNING"));

    // The check kit's three: the self-test (it starts and stops the hidden server itself), the takeover's look, the
    // report
    let selftest = sandbox.huragok(&["selftest"]);
    let selftest_said = String::from_utf8_lossy(&selftest.stdout).into_owned();
    assert!(selftest_said.contains("  who it runs as: "), "{selftest_said}");
    let check = sandbox.huragok(&["takeover", "--check", &sandbox.python().to_string_lossy()]);
    let check_said = format!("{}{}", String::from_utf8_lossy(&check.stdout), String::from_utf8_lossy(&check.stderr));
    assert!(check_said.contains("0.7.0"), "the takeover's look read the Python Huragok: {check_said}");
    let report = sandbox.root.join("report.txt");
    sandbox.ok(&["report", "-o", &report.to_string_lossy()]);
    sandbox.ok(&["stop"]);

    // What's kept, read whole. The database holds where things are on purpose (its servers' folders, its settings):
    // its rows of text are read below instead
    let mut kept: Vec<(String, Vec<u8>)> = vec![(report.display().to_string(), std::fs::read(&report).unwrap())];
    let database = |path: &Path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("huragok.db"));
    for file in files(&sandbox.data()).into_iter().filter(|file| !database(file)) {
        if let Ok(bytes) = std::fs::read(&file) {
            kept.push((file.display().to_string(), bytes));
        }
    }
    let names: Vec<String> = kept.iter().map(|(name, _)| name.clone()).collect();
    assert!(names.iter().any(|name| name.ends_with("startup.log")), "{names:?}");
    assert!(names.iter().any(|name| name.contains("selftest-")), "{names:?}");
    let db = sandbox.db();
    let rows = rows_of_text(&db);
    // The search finds the names where they're kept on purpose: the servers' folders
    let folders: Vec<String> = db.conn().prepare("SELECT folder FROM servers").unwrap().query_map([], |row| row.get(0)).unwrap().flatten().collect();
    assert!(folders.iter().any(|folder| found(folder.as_bytes()) == [USER, COMPUTER]), "{folders:?}");
    let mut leaks = Vec::new();
    for (name, bytes) in &kept {
        let names = found(bytes);
        if !names.is_empty() {
            let text = String::from_utf8_lossy(bytes);
            let lines: Vec<&str> = text.lines().filter(|line| !found(line.as_bytes()).is_empty()).take(5).collect();
            leaks.push(format!("{name}: {names:?} in {lines:?}"));
        }
    }
    for (what, text) in &rows {
        if !found(text.as_bytes()).is_empty() {
            leaks.push(format!("{what}: {text}"));
        }
    }
    assert!(leaks.is_empty(), "the made-up names were found:\n{}", leaks.join("\n"));

    // Something of each kind was written, saying where it is with the placeholders
    let (profile, user, computer) =
        if cfg!(windows) { ("%USERPROFILE%", "%USERNAME%", "%COMPUTERNAME%") } else { ("$HOME", "$USER", "$HOSTNAME") };
    let servers = format!("Users{}{user}{}{computer} servers", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR);
    let report_text = String::from_utf8_lossy(&kept[0].1).into_owned();
    assert!(report_text.contains(&format!("Data folder: {profile}")), "{report_text}");
    let start_line = |line: &str| line.starts_with("──── ") && line.contains("started by the Superintendent");
    assert!(rows.iter().any(|(what, line)| what == "a console line" && start_line(line) && line.contains(&servers)), "{rows:?}");
    assert!(rows.iter().any(|(what, line)| what == "an event's line" && line.contains(&format!("data folder was {profile}"))), "{rows:?}");
    let startup = kept.iter().find(|(name, _)| name.ends_with("startup.log")).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default();
    assert!(startup.contains(&servers) && startup.contains(&format!("data folder was {profile}")), "{startup}");
}
