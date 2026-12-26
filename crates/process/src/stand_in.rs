//! A stand-in for `project-reclaimer dedicated run`, for the tests of every crate that runs servers, on every system,
//! without the game (the Python version's `tests/testkit/fake_dedicated.py`). Never shipped: it's built only with the
//! `stand-in` feature, which only tests turn on. Each crate whose tests run it has a two-line program of its own that
//! calls [`main`] (`fake-dedicated` here, `huragok-stand-in` in `huragok`): Cargo gives a test the path of its own
//! package's programs only, and the workspace's programs share one target folder, so each has its own name.
//!
//! `fake-dedicated dedicated run --config <file>`, in a server's folder:
//! - prints what it was started with (its arguments, [`crate::ONLY`] and [`crate::STATS_SERVER`], its folder, and
//!   whether Huragok's own environment came with them);
//! - `dedicated check` and `dedicated playlist ...` say nothing and end at once, as the program's do in a moment;
//!   `dedicated check` with `fake_check_fails` in the folder prints what it holds and exits with code 1, as 0.10.12
//!   refuses a file it can't start with; with `fake_check_slow` (its seconds) it takes that long first, as 0.10.12's
//!   reads every mod (24 s here) or fetches a Workshop item, ending early once the file is taken away, and writes
//!   `fake_check_done` as it ends; and as 0.10.15's, it lists what isn't ready on its error output and exits with code
//!   1 (`Not ready:`, then an indented line each): each server of its `--config` file (the one [`crate::ONLY`] names,
//!   when it's set) whose game port (UDP) or console's port (TCP, with an `[rcon]` table) is taken on 127.0.0.1 (`<server>:
//!   UDP <port> is in use`, `<server>: RCON's TCP <port> is in use`), so a check of a running server's folder names its
//!   own ports, as 0.10.15's does; and the lines of `fake_check_not_ready` first, as other items;
//! - exits with code 2 at once if the folder holds `fake_crash_on_start`;
//! - holds its game port (UDP, its `[[server]]` block's `port`) on 127.0.0.1 while it runs, as a server's game does;
//! - starts a game worker (itself, as `worker`), as `dedicated` starts `local-server`, and prints `started (process
//!   <pid>); worker <pid>`; starts a second one once `fake_new_worker` appears, as it starts a new game;
//! - writes what the program writes about itself, as 0.10 does: `data/stats-key.json` once (unless the folder holds
//!   `fake_no_stats_key`), `data/<slug>/rcon-host.key` at every start, and `data/<slug>/status.json` every second
//!   (its `updated`, its process, nobody on);
//! - with `fake_rcon` in the folder (`<port> <password>`), answers RCON on that TCP port: signing in, `players`,
//!   `status` (its `server_phase`, and its own team settings: 0.10.12's defaults, or `fake_teams`' JSON), `say`,
//!   `tell`, `restart`, `quit` (its own clean stop), and what Vergil sends: `ban`, `unban`, `kick`,
//!   `pardon`, `mute`, `unmute`, `bans`, `admin`, `immune`, `cancelvote`, `team` and `shuffle` (in 0.10.12's words),
//!   `vpn`, `vpn <IP>`, `vpnallow` and `vpnrevoke` (as 0.10.12 answers them; the block on with `fake_vpn_block`,
//!   `fail_closed` with `fake_vpn_fail_closed`, its lists `fake_vpn_lists`' JSON, the addresses on one
//!   `fake_vpn_listed`'s lines), `state` (its `restore_state`, off
//!   with `fake_restore_state_off`) and `state save` (announced as `saved`; refused with `fake_save_fails`), announcing
//!   each it carries out as the program does (`ban`, `kick`, `admin_added`…), and server roles as 0.10.12 has them (`role list`, `role add`,
//!   `role remove`, announced as `role_added` and `role_removed`; the standard four and the `[roles.<name>]` blocks of
//!   its `--config` file, read as it starts and at each `reload`; "Unknown command" for `role` and `reload` with
//!   `fake_no_roles` in the folder, as before 0.10.10); every command received is a line of `fake_commands.log`, and each
//!   line a test writes to `fake_events` (`{"event": "join", …}`) is announced (joins and leaves kept in its player
//!   list; a join with `"quiet": true` is only kept, as someone on before a tool signed in, who only `players` tells
//!   of; a `phase` event's `phase`, `map` and `mode` are what `status` says from then on); then prints 0.10's start line (`[server] "<name>" on
//!   port <port>: … (pid <worker>)`), which tells Huragok its console is up;
//! - once `fake_report` appears, posts it as a finished game's report to where it reports (`POST
//!   <RECLAIMER_DEDICATED_STATS_SERVER>/v1/matches?protocol=2`, as a server sends one) and writes the answer's status
//!   line to `fake_report.answer` (`no stats server` without the variable);
//! - stops cleanly on Ctrl+Break (Windows) or SIGINT, printing `Stopping every server... All servers stopped.`, and
//!   ends its workers; with `fake_ignore_stop` in the folder it says so and keeps running;
//! - exits with code 3 as soon as `fake_crash` appears, or once for `fake_crash_once` (which it deletes first);
//! - prints the lines of `fake_print` as they appear (taking the file), as the program's own output, and adds the
//!   lines of `fake_log` to its server.log (`data/<server>/server.log`) the same way, as its game writes them;
//! - says it's [`VERSION`], or the version in `fake_version` (its sign-in, status.json's `health`); answers `health` as
//!   0.10.12 does (idle in an empty lobby, a steady 60 with players on, `fake_health`'s JSON over it);
//! - ends by itself once the process it watches has gone (the one that started it, or the one named in
//!   [`WATCH`], for a test whose service stops and leaves its servers running; known by its birth, as Huragok knows
//!   its servers: [`crate::same_process`]), or after [`LIFETIME`] (or
//!   [`LIFETIME_VAR`]'s seconds), so a failed test leaves nothing running.
//!
//! A worker prints `worker <pid>: interrupted` and ends if a stop signal reaches it (on Linux and macOS it never
//! should: the stop is for `dedicated` alone), and ends when `dedicated` does, unless `fake_orphan_worker` is in the
//! folder: then it's left behind, as a leftover that holds the port.
//!
//! `fake-dedicated _ctrl-break <pid>` is the Ctrl+Break helper, as `huragok _ctrl-break` is.

use std::ffi::OsString;
use std::io::Read;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tungstenite::handshake::server::{Request, Response};
use tungstenite::http::HeaderValue;
use tungstenite::{Message, WebSocket};

use crate::{HELPER, ONLY, ProcessTable, STATS_SERVER, ctrl_break_main, is_running};

/// The longest a stand-in runs.
pub const LIFETIME: Duration = Duration::from_secs(180);
/// A process number for the stand-in to watch instead of the one that started it: it ends once that one has gone.
/// Set by a test that stops its service and leaves the servers running (they inherit Huragok's environment).
pub const WATCH: &str = "HURAGOK_STAND_IN_WATCH";
/// Seconds the stand-in runs at most, in place of [`LIFETIME`].
pub const LIFETIME_VAR: &str = "HURAGOK_STAND_IN_LIFETIME";
/// The program version the stand-in says it is, unless its folder's `fake_version` says another.
pub const VERSION: &str = "0.10.10";

/// The version it says: `fake_version`'s, else [`VERSION`].
fn version() -> String {
    std::fs::read_to_string("fake_version").map(|text| text.trim().to_string()).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| VERSION.into())
}
const TICK: Duration = Duration::from_millis(50);
const STATUS_EVERY: Duration = Duration::from_secs(1);

/// The stand-in's whole work: what its program's `main` returns.
pub fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|word| word.to_str()) {
        Some(HELPER) => ExitCode::from(ctrl_break_main(args.get(1).map(OsString::as_os_str))),
        Some("worker") => worker(),
        Some("dedicated") => dedicated(&args[1..]),
        _ => {
            eprintln!("fake-dedicated: dedicated run --config <file> | worker | {HELPER} <pid>");
            ExitCode::from(1)
        }
    }
}

/// The process to outlive no longer than: [`WATCH`]'s, or the one that started this one (`None` if it can't be told).
fn watched() -> Option<crate::Process> {
    let table = ProcessTable::read();
    let named = std::env::var(WATCH).ok().and_then(|pid| pid.trim().parse::<u32>().ok());
    match named {
        Some(pid) => table.process(pid),
        None => table.parent(std::process::id()),
    }
}

fn lifetime() -> Duration {
    std::env::var(LIFETIME_VAR)
        .ok()
        .and_then(|seconds| seconds.trim().parse::<u64>().ok())
        .map_or(LIFETIME, Duration::from_secs)
}

/// A stand-in must not outlive its test.
struct Watch {
    watched: Option<crate::Process>,
    lifetime: Duration,
    since: Instant,
    looked: Instant,
}

impl Watch {
    fn new(watched: Option<crate::Process>) -> Watch {
        Watch { watched, lifetime: lifetime(), since: Instant::now(), looked: Instant::now() }
    }

    fn over(&mut self) -> Option<&'static str> {
        if self.since.elapsed() >= self.lifetime {
            return Some("its time is up");
        }
        if self.looked.elapsed() >= Duration::from_secs(1) {
            self.looked = Instant::now();
            if self.watched.is_some_and(|watched| !is_running(watched)) {
                return Some("the test that started it is gone");
            }
        }
        None
    }
}

fn exists(name: &str) -> bool {
    Path::new(name).exists()
}

fn start_worker() -> Option<Child> {
    let me = std::env::current_exe().ok()?;
    Command::new(me).arg("worker").stdin(Stdio::piped()).spawn().ok()
}

/// A server's name as its files are named: `LZ Test Server` -> `lz-test-server`.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}

/// Writes a file whole: to a copy beside it first, then over it, so a reader never sees half of it.
fn write_whole(path: &Path, text: &str) {
    let mut copy = path.as_os_str().to_owned();
    copy.push(".tmp");
    let copy = PathBuf::from(copy);
    if std::fs::write(&copy, text).is_ok() && std::fs::rename(&copy, path).is_err() {
        let _ = std::fs::remove_file(&copy);
    }
}

/// Hands a stand-in a file it takes as soon as it's there (`fake_print`, `fake_log`, `fake_report`, `fake_events`, in
/// its server's `folder`), for the tests: written beside it first and renamed into place, so it's never taken
/// half-written. Written in place, one was taken between being made and being written, and its line was lost: a drain
/// test's server never printed its held update (GitHub's Windows builder, 26 December 2026). One handed before and
/// not taken yet is waited for (a minute at most), never written over.
pub fn hand(folder: &Path, name: &str, text: impl AsRef<[u8]>) {
    let path = folder.join(name);
    let new = folder.join(format!("{name}.{}.new", std::process::id()));
    std::fs::write(&new, text).expect("a file for the stand-in");
    let deadline = Instant::now() + Duration::from_secs(60);
    while path.exists() {
        assert!(Instant::now() < deadline, "the stand-in never took the {name} handed to it before");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::rename(&new, &path).expect("handed to the stand-in");
}

/// What the program writes once, and at every start: its stats key (made once, as the program makes it at its first
/// start) and the key for the console's spot kept for its own machine.
fn write_keys(data: &Path, own: &Path, folder: &str) {
    let _ = std::fs::create_dir_all(own);
    let key = data.join("stats-key.json");
    if !key.exists() && !exists("fake_no_stats_key") {
        let public = format!("stand-in-{:016x}", fnv(&format!("{folder}{}", unix_now())));
        write_whole(&key, &json!({"version": 1, "seed": "stand-in-seed", "public_key": public}).to_string());
    }
    let host = format!("{:016x}", fnv(&format!("{folder}{}{}", unix_now(), std::process::id())));
    write_whole(&own.join("rcon-host.key"), &host);
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

fn write_status(own: &Path) {
    let status = json!({
        "updated": unix_now(),
        "pid": std::process::id(),
        "state": "lobby", // 0.10.12's word (it once said no_game, which no real server writes)
        "phase": "lobby",
        "map": "Guardian",
        "mode": "Slayer",
        "players": [],
        "max_players": 16,
        "health": {"version": version()},
    });
    write_whole(&own.join("status.json"), &status.to_string());
}

/// `dedicated check` taking the seconds `fake_check_slow` holds, as a real one reading every mod does; over early once the
/// file is taken away (a test that's done with it), and `fake_check_done` written as it ends, so a test knows it has.
fn slow_check() {
    let seconds = std::fs::read_to_string("fake_check_slow").ok().and_then(|text| text.trim().parse::<u64>().ok()).unwrap_or(0);
    let until = std::time::Instant::now() + Duration::from_secs(seconds);
    while std::time::Instant::now() < until && exists("fake_check_slow") {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::write("fake_check_done", "");
}

fn dedicated(args: &[OsString]) -> ExitCode {
    let name = std::env::var(ONLY).unwrap_or_else(|_| "?".into());
    let stats = std::env::var(STATS_SERVER).unwrap_or_else(|_| "-".into());
    let folder = std::env::current_dir().map(|folder| folder.display().to_string()).unwrap_or_default();
    let words: Vec<String> = args.iter().map(|word| word.to_string_lossy().into_owned()).collect();
    println!("[{name}] dedicated {}", words.join(" "));
    println!("[{name}] env {ONLY}={name} {STATS_SERVER}={stats}");
    println!("[{name}] folder {folder}");
    println!("[{name}] PATH kept: {}", if std::env::var_os("PATH").is_some() { "yes" } else { "no" });
    // `dedicated check` and `dedicated playlist ...` (the Python version runs them to see what a server plays) end in
    // a moment, as the program's do; taken for a server's run, one held up the Python Huragok's close for minutes
    // (`dedicated --config <file> playlist list`: the first word that isn't an option or its value)
    let mut plain = words.iter().map(String::as_str);
    let command = loop {
        match plain.next() {
            Some(option) if option.starts_with("--") => {
                plain.next();
            }
            other => break other,
        }
    };
    if command == Some("check") && exists("fake_check_slow") {
        slow_check();
    }
    if command == Some("check")
        && let Ok(problems) = std::fs::read_to_string("fake_check_fails")
    {
        // The program's own refusal, as 0.10.12's: what it found, and exit 1
        println!("{}", problems.trim());
        return ExitCode::from(1);
    }
    let config = words.iter().position(|w| w == "--config").and_then(|at| words.get(at + 1)).map(PathBuf::from);
    if command == Some("check") {
        // What isn't ready, as 0.10.15 lists it: the folder's server running holds its own ports
        let mut items: Vec<String> = std::fs::read_to_string("fake_check_not_ready")
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        let only = std::env::var(ONLY).ok();
        let file = file_servers(config.as_deref());
        for block in file.servers.iter().filter(|block| only.as_deref().is_none_or(|only| block.name.eq_ignore_ascii_case(only))) {
            if block.port != 0 && crate::udp_taken_on(Ipv4Addr::LOCALHOST, block.port) {
                items.push(format!("{}: UDP {} is in use", block.name, block.port));
            }
            if file.rcon && block.rcon != 0 && crate::tcp_taken_on(Ipv4Addr::LOCALHOST, block.rcon) {
                items.push(format!("{}: RCON's TCP {} is in use", block.name, block.rcon));
            }
        }
        if !items.is_empty() {
            eprintln!("Not ready:");
            for item in items {
                eprintln!("  {item}");
            }
            return ExitCode::from(1);
        }
    }
    if matches!(command, Some("check" | "playlist")) {
        println!("[{name}] dedicated {}: nothing to say (a stand-in)", words.join(" "));
        return ExitCode::SUCCESS;
    }
    if exists("fake_crash_on_start") {
        println!("[{name}] stopped: its game met an error it could not recover from");
        return ExitCode::from(2);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    if let Err(error) = ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst)) {
        println!("[{name}] couldn't catch the stop: {error}");
    }
    let data = PathBuf::from("data");
    let own = data.join(slug(&name));
    write_keys(&data, &own, &folder);
    // Its game port, held while it runs as a server's game holds it (on 127.0.0.1: nothing a test runs listens on every
    // address); taken already (a second copy), it runs on without it
    let game = file_servers(config.as_deref()).servers.into_iter().find(|block| block.name.eq_ignore_ascii_case(&name)).map(|block| block.port);
    let _game = game.filter(|port| *port != 0).and_then(|port| match UdpSocket::bind((Ipv4Addr::LOCALHOST, port)) {
        Ok(socket) => Some(socket),
        Err(error) => {
            println!("[{name}] UDP {port} couldn't be held: {error}");
            None
        }
    });
    let rcon = std::fs::read_to_string("fake_rcon").unwrap_or_default();
    let shared: Shared = Arc::default();
    {
        let mut console = lock(&shared);
        console.config = config.clone();
        console.custom_roles = file_roles(console.config.as_deref());
    }
    if !rcon.is_empty() {
        serve_rcon(&name, &rcon, Arc::clone(&stop), Arc::clone(&shared));
    }
    let mut workers: Vec<Child> = start_worker().into_iter().collect();
    let first = workers.first().map_or(0, Child::id);
    println!("[{name}] started (process {}); worker {first}", std::process::id());
    // 0.10's own start line, which the log reader takes for the server starting (its console is up: look now)
    let port = rcon.split_whitespace().next().unwrap_or("0");
    println!("[server] \"{name}\" on port {port}: Slayer on Guardian (pid {first})");
    let mut watch = Watch::new(watched());
    let mut ignored = false;
    let mut written: Option<Instant> = None;
    loop {
        if let Some(why) = watch.over() {
            println!("[{name}] ending: {why}");
            break;
        }
        if exists("fake_crash") {
            println!("[{name}] panic");
            std::process::exit(3);
        }
        if exists("fake_crash_once") && std::fs::remove_file("fake_crash_once").is_ok() {
            println!("[{name}] panic (once)");
            std::process::exit(3);
        }
        if exists("fake_new_worker")
            && workers.len() == 1
            && let Some(worker) = start_worker()
        {
            println!("[{name}] new game: worker {}", worker.id());
            workers.push(worker);
        }
        take_events(&shared);
        if std::fs::rename("fake_report", "fake_report.taking").is_ok() {
            let body = std::fs::read("fake_report.taking").unwrap_or_default();
            let _ = std::fs::remove_file("fake_report.taking");
            let answer = post_report(&stats, &body);
            println!("[{name}] stats report: {answer}");
            write_whole(Path::new("fake_report.answer"), &answer);
        }
        if std::fs::rename("fake_print", "fake_print.taking").is_ok() {
            print!("{}", std::fs::read_to_string("fake_print.taking").unwrap_or_default());
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let _ = std::fs::remove_file("fake_print.taking");
        }
        if std::fs::rename("fake_log", "fake_log.taking").is_ok() {
            let lines = std::fs::read_to_string("fake_log.taking").unwrap_or_default();
            if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(own.join("server.log")) {
                let _ = std::io::Write::write_all(&mut log, lines.as_bytes());
            }
            let _ = std::fs::remove_file("fake_log.taking");
        }
        if written.is_none_or(|at| at.elapsed() >= STATUS_EVERY) {
            written = Some(Instant::now());
            write_status(&own);
        }
        if stop.load(Ordering::SeqCst) {
            if !exists("fake_ignore_stop") {
                break;
            }
            if !ignored {
                println!("[{name}] ignoring the stop");
                ignored = true;
            }
            stop.store(false, Ordering::SeqCst);
        }
        std::thread::sleep(TICK);
    }
    println!("Stopping every server... All servers stopped.");
    for mut worker in workers {
        drop(worker.stdin.take()); // its end of the pipe: it ends
        let _ = worker.wait();
    }
    ExitCode::SUCCESS
}

/// A finished game's report posted as a server posts it (ureq: HTTP/1.1, its length given): the answer's status line.
fn post_report(stats: &str, body: &[u8]) -> String {
    use std::io::Write;
    let Some(rest) = stats.strip_prefix("http://") else { return "no stats server".into() };
    let authority = rest.split('/').next().unwrap_or(rest);
    let Ok(mut stream) = TcpStream::connect(authority) else { return format!("couldn't reach {stats}") };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(40)));
    let head = format!(
        "POST /v1/matches?protocol=2 HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: ureq/2.12.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    if stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body)).is_err() {
        return format!("couldn't send to {stats}");
    }
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    String::from_utf8_lossy(&answer).lines().next().unwrap_or("no answer").to_string()
}

fn worker() -> ExitCode {
    let me = std::process::id();
    if let Err(error) = ctrlc::set_handler(move || {
        println!("worker {me}: interrupted");
        std::process::exit(130);
    }) {
        println!("worker {me}: couldn't catch a stop: {error}");
    }
    let mut buffer = [0u8; 64];
    let mut stdin = std::io::stdin();
    while matches!(stdin.read(&mut buffer), Ok(read) if read > 0) {}
    if exists("fake_orphan_worker") {
        println!("worker {me}: left behind");
        let mut watch = Watch { watched: None, lifetime: lifetime(), since: Instant::now(), looked: Instant::now() };
        while watch.over().is_none() {
            std::thread::sleep(TICK);
        }
    }
    ExitCode::SUCCESS
}

// ---- RCON ----------------------------------------------------------------------------------------------------------

/// What every tool signed in to the stand-in's console shares: who's on, its ban, admin and vote-kick immune lists,
/// and each session's announcements waiting to go out.
#[derive(Default)]
pub struct Console {
    players: Vec<Value>,
    bans: Vec<Value>,
    admins: Vec<Value>,
    immune: Vec<Value>,
    /// Roles the console gave: `{"id", "role", "added_by", "added_at"}`, as `bans.json` keeps them.
    roles: Vec<Value>,
    /// The `[roles.<name>]` blocks in force: (name, title, rank), read from `config` as it starts and at each reload.
    custom_roles: Vec<(String, String, i64)>,
    config: Option<PathBuf>,
    /// The game as the last `phase` event a test announced left it (`phase`, `map`, `mode`): what `status` says.
    game: Option<Value>,
    /// Who may join through a VPN anyway, as 0.10.12's `vpn` lists them (`target`, `note`, `allowed_by`,
    /// `allowed_at`).
    vpn_allowed: Vec<Value>,
    sessions: Vec<Arc<std::sync::Mutex<std::collections::VecDeque<String>>>>,
}

/// The console the stand-in keeps.
pub type Shared = Arc<std::sync::Mutex<Console>>;

/// The teams `team` takes, as 0.10.12's `help team` lists them.
const TEAMS: [&str; 8] = ["red", "blue", "green", "orange", "purple", "gold", "brown", "pink"];

/// The standard roles, as Project Reclaimer 0.10.12's `role list` ranks them: (name, title, rank).
const STANDARD_ROLES: [(&str, &str, i64); 4] = [("host", "HOST", 40), ("admin", "ADMIN", 30), ("mod", "MOD", 20), ("vip", "VIP", 10)];

/// One `[[server]]` block of a `--config` file, as the stand-in reads it.
struct Block {
    name: String,
    /// Its game port (UDP); 0 when it has none.
    port: u16,
    /// Its console's port (TCP): its `rcon_port`, else its game port's number.
    rcon: u16,
}

/// A `--config` file's servers, and whether it has an `[rcon]` table (its servers then have a console).
#[derive(Default)]
struct FileServers {
    rcon: bool,
    servers: Vec<Block>,
}

/// The `[[server]]` blocks of a `--config` file (their `name`, `port` and `rcon_port`), read line by line as the
/// tests write them.
fn file_servers(config: Option<&Path>) -> FileServers {
    let text = config.and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    let mut file = FileServers::default();
    let mut inside = false;
    let mut rcon_ports: Vec<Option<u16>> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            inside = line == "[[server]]";
            if inside {
                file.servers.push(Block { name: String::new(), port: 0, rcon: 0 });
                rcon_ports.push(None);
            }
            file.rcon |= line == "[rcon]";
            continue;
        }
        let (Some(block), Some((key, value))) = (file.servers.last_mut().filter(|_| inside), line.split_once('=')) else { continue };
        let value = value.trim().trim_matches('"');
        match key.trim() {
            "name" => block.name = value.trim().to_string(),
            "port" => block.port = value.parse().unwrap_or(0),
            "rcon_port" => *rcon_ports.last_mut().unwrap_or(&mut None) = value.parse().ok(),
            "rcon_password" => file.rcon = true,
            _ => {}
        }
    }
    for (block, rcon) in file.servers.iter_mut().zip(rcon_ports) {
        block.rcon = rcon.unwrap_or(block.port);
    }
    file
}

/// The `[roles.<name>]` blocks of a `dedicated.toml`, read line by line (the stand-in has no TOML reader): each
/// header, and its `title` and `rank` (15 when left out, as the program has it).
fn file_roles(config: Option<&Path>) -> Vec<(String, String, i64)> {
    let text = config.and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    let mut roles: Vec<(String, String, i64)> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']').trim();
            inside = match header.strip_prefix("roles.") {
                Some(name) if !line.starts_with("[[") => {
                    roles.push((name.trim().to_lowercase(), name.trim().to_string(), 15));
                    true
                }
                _ => false,
            };
            continue;
        }
        let (Some(role), Some((key, value))) = (roles.last_mut().filter(|_| inside), line.split_once('=')) else { continue };
        match key.trim() {
            "title" => role.1 = value.trim().trim_matches('"').to_string(),
            "rank" => role.2 = value.trim().parse().unwrap_or(15),
            _ => {}
        }
    }
    roles.retain(|role| !STANDARD_ROLES.iter().any(|(name, _, _)| *name == role.0));
    roles
}

/// `role list`'s reply, as 0.10.12 gives it: every role, highest first, with its holders (`"<id> (<where from>)"`).
fn role_list(console: &Console) -> (bool, String, Value) {
    let mut every: Vec<(String, String, i64)> = STANDARD_ROLES.iter().map(|(n, t, r)| ((*n).to_string(), (*t).to_string(), *r)).collect();
    every.extend(console.custom_roles.iter().cloned());
    every.sort_by_key(|role| std::cmp::Reverse(role.2));
    let mut text = Vec::new();
    let mut roles = Vec::new();
    for (name, title, rank) in every {
        let mut holders: Vec<String> = Vec::new();
        if name == "admin" {
            holders.extend(console.admins.iter().filter_map(|a| a.get("id").and_then(Value::as_str)).map(|id| format!("{id} (admins)")));
        }
        for entry in console.roles.iter().filter(|e| e.get("role").and_then(Value::as_str) == Some(name.as_str())) {
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("");
            holders.push(format!("{id} (added by {})", entry.get("added_by").and_then(Value::as_str).unwrap_or("RCON")));
        }
        text.push(format!("{name} \"{title}\" rank {rank}"));
        text.extend(holders.iter().map(|h| format!("  {h}")));
        roles.push(json!({"name": name, "title": title, "rank": rank, "can": [], "ban_minutes": 60, "holders": holders}));
    }
    (true, text.join("\n"), json!({"roles": roles, "groups": {"members": [], "everyone": []}, "devs_as_vip": false}))
}

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Console> {
    shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// An announcement for every tool signed in: `{"type": "event", "event": name, "time": …, …data}`.
fn announce(console: &mut Console, name: &str, data: Value) {
    let mut message = json!({"type": "event", "event": name, "time": unix_now() as i64});
    if let (Some(message), Some(data)) = (message.as_object_mut(), data.as_object()) {
        message.extend(data.clone());
    }
    let text = message.to_string();
    for session in &console.sessions {
        session.lock().unwrap_or_else(|p| p.into_inner()).push_back(text.clone());
    }
}

/// Events a test drops in the server's folder (`fake_events`, one JSON object a line: `{"event": "join", …}`): who
/// joins and leaves is kept in the player list, and each goes to every tool signed in. A join with `"quiet": true` is
/// kept and announced to nobody: someone on already, whom only `players` tells of (a test that waits for Huragok to
/// have read `players`, rather than for it to have asked).
fn take_events(shared: &Shared) {
    let Ok(()) = std::fs::rename("fake_events", "fake_events.taking") else { return };
    let text = std::fs::read_to_string("fake_events.taking").unwrap_or_default();
    let _ = std::fs::remove_file("fake_events.taking");
    let mut console = lock(shared);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(Value::Object(mut data)) = serde_json::from_str::<Value>(line) else { continue };
        let name = data.remove("event").and_then(|e| e.as_str().map(str::to_owned)).unwrap_or_default();
        match name.as_str() {
            "join" => {
                let quiet = data.remove("quiet").and_then(|q| q.as_bool()).unwrap_or(false);
                let number = data.get("number").cloned().unwrap_or(Value::Null);
                console.players.retain(|p| p.get("number") != Some(&number));
                let mut player = Value::Object(data.clone());
                player["muted"] = json!(false);
                console.players.push(player);
                if quiet {
                    continue;
                }
            }
            "leave" => {
                let number = data.get("number").cloned().unwrap_or(Value::Null);
                console.players.retain(|p| p.get("number") != Some(&number));
            }
            "phase" => console.game = Some(Value::Object(data.clone())),
            _ => {}
        }
        announce(&mut console, &name, Value::Object(data));
    }
}

/// Every command a tool sent, as a line of `fake_commands.log`: `{"command": …, "args": […], "by": …}`.
fn record(command: &Value) {
    use std::io::Write;
    let line = json!({
        "command": command.get("command").cloned().unwrap_or(Value::Null),
        "args": command.get("args").cloned().unwrap_or(json!([])),
        "by": command.get("by").cloned().unwrap_or(Value::Null),
    });
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open("fake_commands.log") {
        let _ = writeln!(file, "{line}");
    }
}

/// Listens for RCON on `127.0.0.1:<port>` (from `fake_rcon`: `<port> <password>`), a thread per tool.
fn serve_rcon(name: &str, spec: &str, stop: Arc<AtomicBool>, shared: Shared) {
    let mut words = spec.split_whitespace();
    let (Some(port), Some(password)) = (words.next().and_then(|port| port.parse::<u16>().ok()), words.next()) else {
        println!("[{name}] fake_rcon should say `<port> <password>`");
        return;
    };
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(error) => {
            println!("[{name}] RCON couldn't listen on {port}: {error}");
            return;
        }
    };
    println!("[{name}] RCON on 127.0.0.1:{port}");
    let password = password.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (password, stop, shared) = (password.clone(), Arc::clone(&stop), Arc::clone(&shared));
            std::thread::spawn(move || {
                let _ = console(stream, &password, &stop, &shared);
            });
        }
    });
}

fn send(ws: &mut WebSocket<TcpStream>, value: &Value) -> tungstenite::Result<()> {
    ws.send(Message::text(value.to_string()))
}

/// One tool's session: signing in, then each command answered, and what the server announces sent as it happens.
fn console(stream: TcpStream, password: &str, stop: &AtomicBool, shared: &Shared) -> tungstenite::Result<()> {
    #[allow(clippy::result_large_err)] // the handshake callback's own error type
    fn echo(_: &Request, mut response: Response) -> Result<Response, tungstenite::handshake::server::ErrorResponse> {
        response.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static("reclaimer-rcon"));
        Ok(response)
    }
    let probe = stream.try_clone().ok();
    let mut ws = tungstenite::accept_hdr(stream, echo).map_err(|_| tungstenite::Error::ConnectionClosed)?;
    let auth = loop {
        match ws.read()? {
            Message::Text(text) => break serde_json::from_str::<Value>(text.as_str()).unwrap_or(Value::Null),
            Message::Close(_) => return Ok(()),
            _ => {}
        }
    };
    if auth.get("password").and_then(Value::as_str) != Some(password) {
        send(&mut ws, &json!({"ok": false, "error": "wrong password"}))?;
        return Ok(());
    }
    send(&mut ws, &json!({"ok": true, "version": version(), "protocol": 1}))?;
    let outgoing = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    lock(shared).sessions.push(Arc::clone(&outgoing));
    // A short read timeout, so announcements go out while the tool sends nothing
    if let Some(probe) = probe {
        let _ = probe.set_read_timeout(Some(Duration::from_millis(50)));
    }
    let result = (|| -> tungstenite::Result<()> {
        loop {
            let waiting: Vec<String> = outgoing.lock().unwrap_or_else(|p| p.into_inner()).drain(..).collect();
            for text in waiting {
                ws.send(Message::text(text))?;
            }
            let text = match ws.read() {
                Ok(Message::Text(text)) => text.as_str().to_string(),
                Ok(Message::Close(_)) => return Ok(()),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(error))
                    if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            let command: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            record(&command);
            let id = command.get("id").cloned().unwrap_or(Value::Null);
            let (ok, said, data) = answer(shared, &command);
            send(&mut ws, &json!({"type": "reply", "id": id, "ok": ok, "text": said, "data": data}))?;
            if command.get("command").and_then(Value::as_str) == Some("quit") {
                stop.store(true, Ordering::SeqCst);
            }
        }
    })();
    lock(shared).sessions.retain(|session| !Arc::ptr_eq(session, &outgoing));
    result
}

/// What the stand-in answers a command, and what it announces for one it carries out, as Project Reclaimer does
/// (each with `by`: "Alice (RCON)" for a command sent for Alice, "RCON" for one sent for nobody).
fn answer(shared: &Shared, command: &Value) -> (bool, String, Value) {
    let word = command.get("command").and_then(Value::as_str).unwrap_or("");
    let args: Vec<String> = command
        .get("args")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect())
        .unwrap_or_default();
    let by = command.get("by").and_then(Value::as_str).map_or_else(|| "RCON".to_string(), |by| format!("{by} (RCON)"));
    let now = unix_now() as i64;
    let mut console = lock(shared);
    let target = args.first().map(|a| a.to_lowercase()).unwrap_or_default();
    let player = console
        .players
        .iter()
        .find(|p| p.get("id").and_then(Value::as_str) == Some(target.as_str()) || format!("#{}", p.get("number").unwrap_or(&Value::Null)) == target)
        .cloned();
    let seconds = |word: &str| -> Option<i64> {
        let (digits, unit) = word.split_at(word.len().checked_sub(1)?);
        let size = match unit {
            "s" => 1,
            "m" => 60,
            "h" => 3600,
            "d" => 86400,
            "w" => 604_800,
            _ => return None,
        };
        digits.parse::<i64>().ok().map(|n| n * size)
    };
    let field = |p: &Option<Value>, key: &str| p.as_ref().and_then(|p| p.get(key)).cloned().unwrap_or(Value::Null);
    match word {
        "players" => {
            let players = console.players.clone();
            (true, format!("{} players", players.len()), json!({"players": players, "max_players": 16}))
        }
        "status" => {
            let mut status = json!({"phase": "no_game", "map": "Guardian", "mode": "Slayer", "max_players": 16});
            for key in ["phase", "map", "mode"] {
                if let Some(said) = console.game.as_ref().and_then(|game| game.get(key)) {
                    status[key] = said.clone();
                }
            }
            // As 0.10.12 gives them (3 December 2026): where the game is, and the server's own team settings (its
            // defaults, or `fake_teams`' JSON)
            status["server_phase"] = json!(if status["phase"] == "playing" { "in_game" } else { "lobby" });
            let teams = std::fs::read_to_string("fake_teams").ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
            status["teams"] = teams.unwrap_or_else(|| {
                json!({"auto": "off", "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": false, "round_votes": ["shuffle"], "skill": "recent"})
            });
            (true, "lobby".to_string(), status)
        }
        // How it keeps up, as 0.10.12 answers it (E8, 3 December 2026): 0 frames a second in an empty lobby, else
        // `fake_health`'s JSON over a game's steady 60
        "health" => {
            let mut health = json!({"version": version(), "phase": "lobby", "players": console.players.len(), "max_players": 16,
                "frame_rate": 0.0, "frame_ms_p50": 0.0, "frame_ms_p99": 0.0, "frame_ms_max": 0.0, "seconds_behind_last_minute": 0,
                "falling_behind": false, "upload_bytes_per_second": 0.0, "download_bytes_per_second": 0.0, "memory_mb": 1579});
            if !console.players.is_empty() {
                for (key, value) in [("frame_rate", json!(60.0)), ("frame_ms_p50", json!(16.6)), ("frame_ms_p99", json!(17.2)), ("frame_ms_max", json!(21.0))] {
                    health[key] = value;
                }
            }
            if let Some(Value::Object(over)) = std::fs::read_to_string("fake_health").ok().and_then(|text| serde_json::from_str(&text).ok()) {
                for (key, value) in over {
                    health[key] = value;
                }
            }
            (true, "keeping up".to_string(), health)
        }
        "say" | "tell" | "cancelvote" => (true, "sent".to_string(), Value::Null),
        // As 0.10.12 answers them (3 December 2026): `team` names the move (the game makes it, or refuses it, after),
        // `shuffle` wants teams and two players
        "team" if args.len() < 2 || !TEAMS.contains(&args[1].to_lowercase().as_str()) => {
            (false, format!("Usage: team <player> <{}>", TEAMS.join("|")), Value::Null)
        }
        "team" => match player.as_ref() {
            Some(found) => {
                let team = args[1].to_lowercase();
                let title: String = team.chars().take(1).flat_map(char::to_uppercase).chain(team.chars().skip(1)).collect();
                let name = found.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                if let Some(p) = console.players.iter_mut().find(|p| p.get("id") == found.get("id")) {
                    p["team"] = json!(title.clone());
                }
                (true, format!("Moving {name} to {title} team."), Value::Null)
            }
            None => (false, format!("No player is named '{}'; players lists them.", args[0]), Value::Null),
        },
        "shuffle" if console.players.len() < 2 => (false, "To shuffle the teams, the game needs teams and at least two players.".to_string(), Value::Null),
        // A round's shuffle as 0.10.12 answers it (E7, 3 December 2026): queued, then its deal confirmed
        "shuffle" => {
            announce(&mut console, "control", json!({"action": "teams", "ok": true, "text": "Teams shuffled and balanced; host and clients confirmed"}));
            (true, "Team shuffle queued.".to_string(), Value::Null)
        }
        "restart" | "restart now" => (true, "restarting the game".to_string(), Value::Null),
        "quit" => (true, "stopping".to_string(), Value::Null),
        // Its game written to disk, as 0.10.12 answers it (once on disk, then `saved`); refused with `fake_save_fails`
        "state save" | "state" if word == "state save" || args.first().is_some_and(|a| a == "save") => {
            if exists("fake_save_fails") {
                (false, "Couldn't save the server's state: the disk is full (a stand-in)".to_string(), Value::Null)
            } else {
                let result = "Saved the server's state in data/stand-in/state.json.".to_string();
                announce(&mut console, "saved", json!({"by": by, "kind": "state", "result": result}));
                (true, result, Value::Null)
            }
        }
        "state" => (true, "state".to_string(), json!({"restore_state": !exists("fake_restore_state_off"), "saved": null})),
        // The VPN block as 0.10.12 answers (3 December 2026): on with `fake_vpn_block`, refusing everyone while no list
        // is loaded with `fake_vpn_fail_closed`; its lists are `fake_vpn_lists` (their JSON), none without; the
        // addresses on a list are `fake_vpn_listed`'s lines
        "vpn" if args.is_empty() => {
            let lists = std::fs::read_to_string("fake_vpn_lists").ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
            let ranges = lists.get("ranges").cloned().unwrap_or(Value::Null);
            let data = json!({"allowed": console.vpn_allowed.clone(), "block_vpn": exists("fake_vpn_block"), "fail_closed": exists("fake_vpn_fail_closed"), "lists": lists, "ranges": ranges});
            (true, "VPN block".to_string(), data)
        }
        "vpn" => {
            let address = args[0].trim().to_lowercase();
            let listed = std::fs::read_to_string("fake_vpn_listed").unwrap_or_default().lines().any(|line| line.trim() == address);
            let allowed = console.vpn_allowed.iter().any(|a| a.get("target").and_then(Value::as_str) == Some(address.as_str()));
            let local = address.starts_with("127.") || address == "::1";
            let block = exists("fake_vpn_block");
            let list = if listed { json!("https://example.org/vpn/ipv4.txt") } else { Value::Null };
            let data = json!({"address": address, "allowed": allowed, "list": list, "listed": listed, "local": local, "refused": block && listed && !allowed && !local});
            (true, format!("{address} checked"), data)
        }
        "vpnallow" if args.is_empty() => (false, "Usage: vpnallow <player | player ID | IP | range> [note]".to_string(), Value::Null),
        "vpnallow" => {
            let looks = target.len() == 64 || target.contains('.') || target.contains(':');
            let id = if player.is_some() { field(&player, "id").as_str().unwrap_or("").to_string() } else { target.clone() };
            if player.is_none() && !looks {
                return (false, format!("No player is named '{}'; players lists them.", args[0]), Value::Null);
            }
            console.vpn_allowed.retain(|a| a.get("target").and_then(Value::as_str) != Some(id.as_str()));
            let mut entry = json!({"target": id, "allowed_by": by, "allowed_at": now});
            if let Some(note) = args.get(1) {
                entry["note"] = json!(note);
            }
            console.vpn_allowed.push(entry);
            (true, format!("{id} may join through a VPN on every server sharing the ban list."), Value::Null)
        }
        "vpnrevoke" if args.is_empty() => (false, "Usage: vpnrevoke <player ID | IP | range>".to_string(), Value::Null),
        "vpnrevoke" => {
            let had = console.vpn_allowed.len();
            console.vpn_allowed.retain(|a| a.get("target").and_then(Value::as_str) != Some(target.as_str()));
            if console.vpn_allowed.len() == had {
                (false, "No VPN allowance matches that player ID or address exactly.".to_string(), Value::Null)
            } else {
                (true, format!("Revoked: {target} meets the VPN block again from the next time they join."), Value::Null)
            }
        }
        "bans" => (true, "bans".to_string(), json!({"players": console.bans.clone(), "ips": [], "devices": []})),
        "admin" if args.is_empty() => (true, "admins".to_string(), json!({"configured": [], "added": console.admins.clone()})),
        "admin" if args.len() == 2 => {
            let id = args[1].to_lowercase();
            let had = console.admins.iter().any(|a| a.get("id").and_then(Value::as_str) == Some(id.as_str()));
            if args[0] == "add" && !had {
                console.admins.push(json!({"id": id, "added_by": by, "added_at": now}));
                announce(&mut console, "admin_added", json!({"id": id, "by": by}));
            } else if args[0] == "remove" && had {
                console.admins.retain(|a| a.get("id").and_then(Value::as_str) != Some(id.as_str()));
                announce(&mut console, "admin_removed", json!({"id": id, "by": by}));
            }
            (true, format!("admin {} {id}", args[0]), Value::Null)
        }
        "immune" if args.first().is_none_or(|a| a == "list") => {
            (true, "immune".to_string(), json!({"configured": [], "added": console.immune.clone()}))
        }
        "immune" if args.len() == 2 => {
            let id = args[1].to_lowercase();
            console.immune.retain(|e| e.get("id").and_then(Value::as_str) != Some(id.as_str()));
            if args[0] == "add" {
                console.immune.push(json!({"id": id, "added_by": by, "added_at": now}));
            }
            (true, format!("immune {} {id}", args[0]), Value::Null)
        }
        "ban" if !args.is_empty() => {
            let timed = args.get(1).and_then(|w| seconds(w));
            let reason = args.get(if timed.is_some() { 2 } else { 1 }).cloned().unwrap_or_default();
            let mut entry = json!({"id": target, "name": field(&player, "name"), "reason": reason, "banned_by": by, "banned_at": now});
            if let Some(t) = timed {
                entry["expires"] = json!(now + t);
            }
            console.bans.retain(|e| e.get("id").and_then(Value::as_str) != Some(target.as_str()));
            console.bans.push(entry);
            announce(&mut console, "ban", json!({"id": target, "name": field(&player, "name"), "by": by, "reason": reason, "expires": timed.map_or(0, |t| now + t)}));
            if player.is_some() {
                console.players.retain(|p| p.get("id").and_then(Value::as_str) != Some(target.as_str()));
                announce(&mut console, "leave", json!({"number": field(&player, "number"), "id": target, "name": field(&player, "name")}));
            }
            (true, format!("banned {target}"), Value::Null)
        }
        "unban" if !args.is_empty() => {
            let had = console.bans.len();
            console.bans.retain(|e| e.get("id").and_then(Value::as_str) != Some(target.as_str()));
            if console.bans.len() == had {
                return (false, format!("{target} isn't banned"), Value::Null);
            }
            announce(&mut console, "unban", json!({"target": target, "by": by}));
            (true, format!("unbanned {target}"), Value::Null)
        }
        "kick" if player.is_some() => {
            console.players.retain(|p| p.get("id").and_then(Value::as_str) != Some(target.as_str()));
            let reason = args.get(1).cloned().unwrap_or_default();
            announce(&mut console, "kick", json!({"id": target, "name": field(&player, "name"), "by": by, "reason": reason, "seconds": 600}));
            announce(&mut console, "leave", json!({"number": field(&player, "number"), "id": target, "name": field(&player, "name")}));
            (true, format!("kicked {target}"), Value::Null)
        }
        "kick" => (false, "nobody on is that".to_string(), Value::Null),
        "pardon" if !args.is_empty() => {
            // as 0.10.12 announces it: the target as given, and the player's name (no `id`)
            announce(&mut console, "pardon", json!({"target": target, "name": field(&player, "name"), "by": by}));
            (true, format!("pardoned {target}"), Value::Null)
        }
        "mute" | "unmute" if player.is_some() => {
            let muted = word == "mute";
            if let Some(p) = console.players.iter_mut().find(|p| p.get("id").and_then(Value::as_str) == Some(target.as_str())) {
                p["muted"] = json!(muted);
            }
            let mut data = json!({"id": target, "name": field(&player, "name"), "by": by});
            if muted {
                // As 0.10.12 reads it (3 December 2026): a kind right after the player, then a time; `shadow` last
                let kind = args.get(1).map(String::as_str).filter(|k| matches!(*k, "voice" | "text" | "all"));
                let time_at = if kind.is_some() { 2 } else { 1 };
                data["expires"] = json!(args.get(time_at).and_then(|w| seconds(w)).map_or(0, |t| now + t));
                data["kind"] = json!(kind.unwrap_or("all"));
                data["shadow"] = json!(args.len() > 1 && args.last().map(String::as_str) == Some("shadow"));
            }
            announce(&mut console, word, data);
            (true, format!("{word}d {target}"), Value::Null)
        }
        "mute" | "unmute" => (false, "only players who are on can be muted".to_string(), Value::Null),
        "role" | "moderator" | "reload" if exists("fake_no_roles") => (false, format!("Unknown command '{word}'. Type help for the commands."), Value::Null),
        "role" if args.first().is_none_or(|a| a == "list") => role_list(&console),
        "role" if args.len() == 3 && args[0] == "add" => {
            let (id, role) = (args[1].to_lowercase(), args[2].to_lowercase());
            let names: Vec<String> = STANDARD_ROLES.iter().map(|r| r.0.to_string()).chain(console.custom_roles.iter().map(|r| r.0.clone())).collect();
            if !names.contains(&role) {
                return (false, format!("No role is named '{role}': {}.", names.join(", ")), Value::Null);
            }
            console.roles.retain(|e| e.get("id").and_then(Value::as_str) != Some(id.as_str()));
            console.roles.push(json!({"id": id, "role": role, "added_by": by, "added_at": now}));
            announce(&mut console, "role_added", json!({"id": id, "role": role, "by": by}));
            (true, format!("{id} holds {} on every server sharing the ban list now.", role.to_uppercase()), Value::Null)
        }
        "role" if args.len() == 2 && args[0] == "remove" => {
            let id = args[1].to_lowercase();
            let Some(at) = console.roles.iter().position(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())) else {
                return (false, format!("The console gave {id} no role; role lists who it did."), Value::Null);
            };
            let entry = console.roles.remove(at);
            let role = entry.get("role").cloned().unwrap_or(Value::Null);
            announce(&mut console, "role_removed", json!({"id": id, "role": role, "by": by}));
            (true, format!("{id} no longer holds {} on any server sharing the ban list.", role.as_str().unwrap_or("")), Value::Null)
        }
        "reload" => {
            console.custom_roles = file_roles(console.config.as_deref());
            announce(&mut console, "control", json!({"action": "reload", "ok": true, "text": "Applied now: roles."}));
            (true, "Applied now: roles.".to_string(), Value::Null)
        }
        other => (false, format!("unknown command: {other}"), Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_files_are_named_as_the_program_names_them() {
        assert_eq!(slug("LZ Test Server"), "lz-test-server");
        assert_eq!(slug("  Alpha!! "), "alpha");
    }

    #[test]
    fn its_roles_are_the_standard_four_and_its_files_own_highest_first_as_0_10_12_lists_them() {
        let path = std::env::temp_dir().join(format!("stand-in-roles-{}.toml", std::process::id()));
        let text = "admins = [\"aa\"]\r\n\r\n[roles.DJ] # the host's\r\ntitle = \"DJ\"\r\nrank = 12\r\n\r\n# Kept by Huragok\r\n[roles.faculty]\r\ntitle = \"Faculty\"\r\nrank = 35\r\ncan = [\"preset:admin\"]\r\n\r\n[roles.vip]\r\nrank = 9\r\n\r\n[[server]]\r\nname = \"Alpha\"\r\nrank = 99\r\n";
        std::fs::write(&path, text).unwrap();
        let custom = file_roles(Some(&path));
        assert_eq!(custom, vec![("dj".to_string(), "DJ".to_string(), 12), ("faculty".to_string(), "Faculty".to_string(), 35)], "a standard role's own block is never a role of its own");
        let mut console = Console { custom_roles: custom, ..Console::default() };
        console.roles.push(json!({"id": "bb", "role": "faculty", "added_by": "Vergil (RCON)", "added_at": 0}));
        console.admins.push(json!({"id": "aa", "added_by": "Host (RCON)", "added_at": 0}));
        let (ok, text, data) = role_list(&console);
        assert!(ok && text.starts_with("host \"HOST\" rank 40\nfaculty \"Faculty\" rank 35\n  bb (added by Vergil (RCON))\nadmin"), "{text}");
        let names: Vec<&str> = data["roles"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["host", "faculty", "admin", "mod", "dj", "vip"]);
        assert_eq!(data["roles"][2]["holders"], json!(["aa (admins)"]));
        let _ = std::fs::remove_file(&path);
    }
}
