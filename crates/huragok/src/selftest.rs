//! `huragok selftest` (D19): checks this install end to end on the machine it's on, step by step with times, and
//! writes a report the host can send. Meant for a fresh install of every beta (a Mac, a test PC), never as a
//! migration. It never writes a secret: a server's settings are read for its name, port and `hidden` only.
//!
//! The steps: the program (where it runs from, installed or portable, the system), the data folder (writable), the
//! database (it opens and checks), the servers folder and each server's program, who Huragok runs as (never root),
//! starting by itself (and as whom; on Windows a task at boot an earlier copy made, or the right it gave, said with how
//! to take it off), the local connection (Huragok started if it isn't running, as the window would), on a Mac whether
//! it's kept awake (and its own sleep settings, read only),
//! the firewall, network listening, and a server started and stopped: only one marked `hidden = true` that's stopped,
//! so nothing shows publicly and no game is cut short.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use install::Start;
use install::account::{Granted, RIGHT_SAID};
use install::autostart::{Autostart, Call, Os, Runner};
use install::layout::Layout;
use service::ipc::{self, Action, Request, When};
use service::places::{self, DataFolder};

use crate::Args;

/// Reports kept in the data folder: the newest few (X5).
pub const REPORTS_KEPT: usize = 5;
/// How long a test server has to come up, and to stop.
const SERVER_UP: Duration = Duration::from_secs(180);
const SERVER_DOWN: Duration = Duration::from_secs(90);
/// How long a service just started has to show the caffeinate keeping a Mac awake (it starts it at its first tick).
const AWAKE_WAIT: Duration = Duration::from_secs(5);

/// One step's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// As it should be.
    Ok,
    /// Works, with something to look at.
    Warn,
    /// Doesn't work.
    Fail,
    /// Not tried, and why is said.
    Skip,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Outcome::Ok => "OK",
            Outcome::Warn => "WARN",
            Outcome::Fail => "FAIL",
            Outcome::Skip => "SKIP",
        }
    }
}

/// The report as it's written.
struct Report {
    text: String,
    counts: [usize; 4],
}

impl Report {
    fn step(&mut self, outcome: Outcome, what: &str, detail: &str, took: Duration) {
        let at = jiff::ZonedDateTime::now().strftime("%H:%M:%S%.3f").to_string();
        let line = format!("[{at}] {:<4}  {what}: {} ({} ms)\n", outcome.word(), detail.replace('\n', "; "), took.as_millis());
        println!("{}", service::say::printable(line.trim_end()));
        self.text.push_str(&line);
        self.counts[outcome as usize] += 1;
    }

    fn timed<T>(&mut self, what: &str, work: impl FnOnce() -> (Outcome, String, T)) -> T {
        let started = Instant::now();
        let (outcome, detail, value) = work();
        self.step(outcome, what, &detail, started.elapsed());
        value
    }
}

/// The "an earlier copy's task at boot" step (Windows; decided 24 December 2026, Huragok starts by itself at login only
/// there): a task at boot an earlier copy made (`now`, its name `task`), or the right "Log on as a batch job" an earlier
/// copy recorded giving the account for one, said with how to take it off. `None` when neither is left.
pub fn earlier_boot_task_step(now: Start, task: &str, granted: Option<&Granted>) -> Option<(Outcome, String)> {
    let right = granted.map(|granted| {
        format!(
            "an earlier copy gave your account ({}) \"{RIGHT_SAID}\" for it, which `huragok autostart login` or `off` offers to take back",
            granted.user
        )
    });
    match (now, right) {
        (Start::Boot, right) => {
            let task = install::autostart::earlier_boot_task(task);
            Some((Outcome::Warn, right.map_or(task.clone(), |right| format!("{task}; {right}"))))
        }
        (_, Some(right)) => Some((Outcome::Warn, format!("no task at boot is left, but {right}"))),
        (_, None) => None,
    }
}

/// Set (to anything) where running as root is expected and isn't the install's fault: a test machine's root shell
/// (WSL's Ubuntu runs the tests as root). Then root is a warning, never a failure.
pub const ALLOW_ROOT: &str = "HURAGOK_SELFTEST_ALLOW_ROOT";

/// The "who it runs as" step: never as root on a real install (a failure), a warning where root is allowed.
pub fn as_whom(me: &str, root: bool, allow_root: bool) -> (Outcome, String) {
    match (root, allow_root) {
        (false, _) => (Outcome::Ok, me.to_string()),
        (true, false) => (Outcome::Fail, format!("{me}: never as root; run it as the user who owns the servers")),
        (true, true) => (Outcome::Warn, format!("{me}: root, allowed here ({ALLOW_ROOT}); never on a real install")),
    }
}

/// The current user, as the report names them: never a secret. In an account's own form (`user@computer`,
/// `DOMAIN\user`), which the report's file hides as every kept line does (`process::private`, decided
/// 24 December 2026); the terminal shows it as it is.
fn who() -> (String, bool) {
    #[cfg(unix)]
    {
        let uid = rustix_uid();
        let identity = process::private::Identity::here();
        let name = identity.user().unwrap_or_default();
        let computer = identity.computer().unwrap_or_else(|| "this computer".into());
        (format!("{name}@{computer} (uid {uid})"), uid == 0)
    }
    #[cfg(not(unix))]
    {
        let name = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
        let sid = process::user_sid().map(|sid| format!(", {sid}")).unwrap_or_default();
        (format!("{name}{sid}"), false)
    }
}

#[cfg(unix)]
fn rustix_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// Whether a folder can be written: a file made and removed.
fn writable(folder: &Path) -> Result<(), String> {
    let probe = folder.join(format!("selftest-probe-{}.tmp", std::process::id()));
    std::fs::write(&probe, b"huragok").map_err(|error| error.to_string())?;
    std::fs::remove_file(&probe).map_err(|error| error.to_string())
}

fn run(runner: &mut Os, program: &str, args: &[&str]) -> Option<String> {
    runner.run(&Call::new(program, args)).ok().filter(|ran| ran.ok).map(|ran| ran.said)
}

/// The firewall, as the system says it: whether it's on, and whether each server's program may take incoming games.
/// `here_only`: the programs whose servers all listen on this computer only, which no player from another computer can
/// reach whatever the firewall says: said, never looked at (as the `firewall-blocked` warning, 24 December 2026).
fn firewall(programs: &[PathBuf], here_only: &[PathBuf]) -> (Outcome, String) {
    let (outcome, mut said) = firewall_of(programs);
    said.extend(here_only.iter().map(|program| format!("{}: listens on this computer only (its bind_address), so no rule is needed", program.display())));
    (outcome, said.join("; "))
}

fn firewall_of(programs: &[PathBuf]) -> (Outcome, Vec<String>) {
    let mut os = Os;
    if cfg!(windows) {
        // Counted as the service counts them, the same in every language (netsh's words read as off outside English:
        // audit 2026-12-07, B12)
        let profiles = ["-NoProfile", "-NonInteractive", "-Command", service::firewall::PROFILES];
        let on = run(&mut os, "powershell.exe", &profiles).and_then(|said| service::firewall::windows_profiles_on(&said)).unwrap_or(0);
        let mut said = vec![format!("Windows Firewall on in {on} of 3 profiles")];
        let mut outcome = Outcome::Ok;
        for program in programs {
            let script = service::firewall::RULES;
            let call = Call { env: vec![("HURAGOK_PROGRAM".into(), program.to_string_lossy().into_owned())], ..Call::new("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", script]) };
            let rules: usize = os.run(&call).ok().and_then(|ran| ran.said.trim().parse().ok()).unwrap_or(0);
            if rules == 0 && on > 0 {
                outcome = Outcome::Warn;
                said.push(format!(
                    "{}: no rule lets games in (Windows asks whoever is signed in as it first listens; Allow there, or an inbound rule for it)",
                    program.display()
                ));
            } else {
                said.push(format!("{}: {rules} inbound rule(s) allow it", program.display()));
            }
        }
        (outcome, said)
    } else if cfg!(target_os = "macos") {
        let tool = "/usr/libexec/ApplicationFirewall/socketfilterfw";
        let state = run(&mut os, tool, &["--getglobalstate"]).unwrap_or_else(|| "couldn't ask socketfilterfw".into());
        let mut said = vec![state.trim().to_string()];
        let mut outcome = Outcome::Ok;
        let on = state.to_lowercase().contains("enabled");
        for program in programs {
            let blocked = run(&mut os, tool, &["--getappblocked", &program.to_string_lossy()]).unwrap_or_default();
            if on && !blocked.to_lowercase().contains("permitted") {
                outcome = Outcome::Warn;
                said.push(format!("{}: not allowed (with nobody signed in macOS can't ask: `sudo {tool} --add` and `--unblockapp` it)", program.display()));
            }
        }
        (outcome, said)
    } else {
        match run(&mut os, "ufw", &["status"]) {
            Some(status) => (Outcome::Ok, vec![format!("ufw: {}", status.lines().next().unwrap_or("").trim())]),
            None => (Outcome::Ok, vec!["no ufw here (or it needs root to read): the game ports must be open in whatever firewall this machine has".into()]),
        }
    }
}

/// Waits for a server's phase to become one of `wanted`, asking the service.
fn wait_phase(data: &DataFolder, name: &str, wanted: &[&str], limit: Duration) -> Option<String> {
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(reply) = ipc::ask(data, &Request::Status, Duration::from_secs(10))
            && let Some(row) = reply.status.and_then(|status| status.rows.into_iter().find(|row| row.name == name))
            && wanted.contains(&row.phase.as_str())
        {
            return Some(row.phase);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// `huragok selftest`.
pub(crate) fn selftest_command(args: &Args, start: &Path, data: &DataFolder) -> u8 {
    let mut report = Report { text: String::new(), counts: [0; 4] };
    let began = jiff::ZonedDateTime::now();
    let _ = writeln!(report.text, "Huragok {} self-test, {}", env!("CARGO_PKG_VERSION"), began.strftime("%Y-%m-%d %H:%M:%S %Z"));
    let _ = writeln!(report.text, "No secret is ever written here: servers are named by their name, port and `hidden` only.\n");
    let layout = Layout::here();
    let this = std::env::current_exe().unwrap_or_default();

    // The program
    report.timed("the program", || {
        let installed = std::fs::canonicalize(&this).ok() == std::fs::canonicalize(layout.program()).ok();
        let portable = install::setup::is_portable(&this);
        let how = if installed {
            "installed".to_string()
        } else if portable {
            "portable (its data in its folder)".to_string()
        } else {
            format!("neither installed nor portable (the installed place is {})", layout.program().display())
        };
        let build = install::autostart::windows_build().map(|build| format!(", build {build}")).unwrap_or_default();
        let mut detail = format!("{} ({how}); {} {}{build}", this.display(), std::env::consts::OS, std::env::consts::ARCH);
        // A Mac's app: run from macOS's read-only copy or not, quarantined or not, its seal holding or not (the Mac
        // audit of 26 December 2026: what only a Mac can show, for its host's report)
        for note in install::program::app_notes(&this, layout.system, &mut Os) {
            detail.push_str(&format!("; {note}"));
        }
        (if installed || portable { Outcome::Ok } else { Outcome::Warn }, detail, ())
    });
    // The data folder
    let data_ok = report.timed("the data folder", || {
        let moved = places::moved_to(start).map(|to| format!(" (moved to {} : {} points there)", to.display(), start.display())).unwrap_or_default();
        let made = std::fs::create_dir_all(data.root()).map_err(|error| error.to_string()).and_then(|()| writable(data.root()));
        match made {
            Ok(()) => (Outcome::Ok, format!("{}{moved}: writable", data.root().display()), true),
            Err(why) => (Outcome::Fail, format!("{}{moved}: can't be written ({why})", data.root().display()), false),
        }
    });
    // The database
    report.timed("the database", || {
        if !data_ok {
            return (Outcome::Skip, "the data folder can't be written".into(), ());
        }
        match service::store::Store::open(data, false) {
            Ok(store) => {
                // The window's boot runs the same check (`service::clearance`, L2)
                let check = service::clearance::quick_check(&data.database());
                let version: String =
                    store.conn().query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0)).unwrap_or_default();
                let count = |table: &str| -> i64 { store.conn().query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap_or(-1) };
                let detail = format!(
                    "{}: schema {version}, check {check}; {} servers known, {} players seen",
                    data.database().display(),
                    count("servers"),
                    count("players")
                );
                (if check == "ok" { Outcome::Ok } else { Outcome::Fail }, detail, ())
            }
            Err(error) => (Outcome::Fail, format!("{} won't open: {error}", data.database().display()), ()),
        }
    });
    // The servers folder and its servers
    let folder = args.servers.clone().unwrap_or_else(|| install::setup::servers_folder(data, &layout));
    let found = report.timed("the servers folder", || {
        let scan = service::folders::scan(&folder, &service::folders::overrides(std::env::vars()), &Default::default());
        let state = if !folder.is_dir() {
            (Outcome::Fail, format!("{} isn't there", folder.display()))
        } else if let Err(why) = writable(&folder) {
            (Outcome::Warn, format!("{} can't be written ({why})", folder.display()))
        } else {
            let names: Vec<String> = scan
                .servers
                .iter()
                .map(|server| format!("{} (port {}{})", server.name, server.game_port, if server.hidden { ", hidden" } else { "" }))
                .collect();
            let listed = if names.is_empty() { "no servers yet".to_string() } else { names.join(", ") };
            (Outcome::Ok, format!("{}: {listed}", folder.display()))
        };
        (state.0, state.1, scan.servers)
    });
    report.timed("the game programs", || {
        if found.is_empty() {
            return (Outcome::Skip, "no servers".into(), ());
        }
        let mut outcome = Outcome::Ok;
        let mut said = Vec::new();
        for server in &found {
            match &server.program {
                None => {
                    outcome = Outcome::Fail;
                    said.push(format!("{}: no program in its folder", server.name));
                }
                Some(program) => {
                    let problems = process::program_problems(program);
                    let notes = process::program_notes(program);
                    if !problems.is_empty() {
                        outcome = Outcome::Fail;
                    } else if !notes.is_empty() && outcome == Outcome::Ok {
                        outcome = Outcome::Warn;
                    }
                    let mut line = format!("{}: {}", server.name, program.display());
                    for problem in problems.iter().chain(notes.iter()) {
                        line.push_str(&format!(" ({problem})"));
                    }
                    said.push(line);
                }
            }
        }
        (outcome, said.join("; "), ())
    });
    // Who it runs as
    let (me, root) = who();
    let allow_root = std::env::var_os(ALLOW_ROOT).is_some();
    report.timed("who it runs as", || {
        let (outcome, detail) = as_whom(&me, root, allow_root);
        (outcome, detail, ())
    });
    // Starting by itself: the entry as `ensure_running` names it, the default one when the data folder is where the
    // default's pointer leads (the window passes the folder it resolved as --data: after `huragok move-data` the
    // self-test looked for an entry named after the moved-to folder, found none and said off; the audit of 7 December
    // 2026, G12)
    // Another data folder's: named after the folder named, as `huragok autostart --data` names its entry
    let (entry_start, default) = crate::entry_start(data, start);
    let program = if layout.program().is_file() && default { layout.program() } else { this.clone() };
    let entry = Autostart::new(&layout, &program, &entry_start, default, &|name| std::env::var(name).ok());
    let now = report.timed("starting by itself", || {
        let mut os = Os;
        let now = entry.state(&mut os);
        let portable = install::setup::is_portable(&this);
        let waits = entry.waits_for_lingering();
        let detail = match now {
            Start::Off if portable => format!(
                "off, as a portable copy is ({}); `huragok autostart {}` if it's wanted",
                entry.entry.name,
                Start::recommended(layout.system).word()
            ),
            Start::Off => format!("off ({}); recommended: `huragok autostart {}`", entry.entry.name, Start::recommended(layout.system).word()),
            // Linux, at boot set up where lingering couldn't be turned on (or was turned off since): at login, said
            other if waits.is_some() => format!("{} ({}), running as {}: {}", other.said(), entry.entry.name, entry.entry.user, waits.as_deref().unwrap_or_default()),
            other => format!("{} ({}), running as {}", other.said(), entry.entry.name, entry.entry.user),
        };
        // macOS: what launchd has of the entry's job (the Mac audit of 26 December 2026)
        let detail = match entry.launchd(&mut os) {
            Some(launchd) => format!("{detail}; {launchd}"),
            None => detail,
        };
        (if (now == Start::Off && !portable) || waits.is_some() { Outcome::Warn } else { Outcome::Ok }, detail, now)
    });
    // A task at boot an earlier copy made (Windows starts Huragok at login only since 24 December 2026), or the right it
    // gave the account: said with how to take it off, and written as an event so a remote report shows it
    if layout.system == install::entry::System::Windows
        && let Some((outcome, detail)) = earlier_boot_task_step(now, &entry.names.task, entry.granted().as_ref())
    {
        report.timed("an earlier copy's task at boot", || (outcome, detail.clone(), ()));
        install::account::event(start, "selftest.boot_task", "warning", &format!("The self-test: an earlier copy's task at boot: {detail}"));
    }
    // The local connection
    let service = report.timed("the local connection", || {
        let started = Instant::now();
        let was = ipc::ask(data, &Request::Status, Duration::from_secs(10)).is_ok();
        if !was && let Err(why) = crate::ensure_running(data, start, args.servers.as_deref()) {
            return (Outcome::Fail, format!("Huragok isn't running and couldn't be started: {why}"), None);
        }
        match ipc::ask(data, &Request::Status, Duration::from_secs(10)) {
            Ok(reply) => {
                let status = reply.status.unwrap_or_default();
                let started_note = if was { String::new() } else { format!(" (it wasn't running: started it, as the window would, in {} ms)", started.elapsed().as_millis()) };
                let owner = service_owner(status.pid);
                let detail = format!("{} answers: process {}{owner}{started_note}", data.connection(), status.pid);
                (if owner.contains("root") && !allow_root { Outcome::Fail } else { Outcome::Ok }, detail, Some(status.pid))
            }
            Err(why) => (Outcome::Fail, format!("no answer: {why}"), None),
        }
    });
    let up = service.is_some();
    // A Mac kept awake while Huragok runs (decided 26 December 2026): the service's caffeinate, looked for a few seconds
    // (a service just started keeps it awake from its first tick), and the Mac's own sleep settings, read only
    if cfg!(target_os = "macos") {
        report.timed("keeping the Mac awake", || {
            let Some(pid) = service else { return (Outcome::Skip, "Huragok isn't answering".into(), ()) };
            let deadline = Instant::now() + AWAKE_WAIT;
            let kept = loop {
                let kept = process::awake::keeping(pid);
                if kept.is_some() || Instant::now() >= deadline {
                    break kept;
                }
                std::thread::sleep(Duration::from_millis(250));
            };
            let settings = process::awake::pmset().map_or_else(|| "pmset -g didn't say".into(), |pmset| pmset.sleep_said());
            let outcome = if kept.is_some() { Outcome::Ok } else { Outcome::Warn };
            (outcome, format!("{}; its own settings: {settings}", process::awake::kept_said(Some(pid), kept)), ())
        });
    }
    // The firewall and listening: a server listening on this computer only can't be reached from another whatever the
    // firewall says, so its program is said, never looked at
    let (mut programs, mut here_only): (Vec<PathBuf>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    for server in &found {
        let Some(program) = server.program.clone() else { continue };
        let list = if warnings::checks::listens_here_only(&server.look.bind_address) { &mut here_only } else { &mut programs };
        if !list.contains(&program) {
            list.push(program);
        }
    }
    here_only.retain(|program| !programs.contains(program));
    report.timed("the firewall", || {
        let (outcome, detail) = firewall(&programs, &here_only);
        (outcome, detail, ())
    });
    report.timed("network listening", || {
        let any = std::net::UdpSocket::bind(("127.0.0.1", 0)).map(|socket| socket.local_addr().map(|a| a.port()).unwrap_or(0));
        let mut said = vec![match &any {
            Ok(port) => format!("this machine lets a program listen (UDP {port} for a moment)"),
            Err(error) => format!("can't listen on UDP at all: {error}"),
        }];
        // The system's own table: a bind beside a server bound to one address would succeed on Windows
        let table = process::SocketTable::read().ok();
        for server in &found {
            let taken = match &table {
                Some(table) => table.binds(server.game_port),
                None => process::udp_taken(server.game_port),
            };
            said.push(format!("{} UDP {}: {}", server.name, server.game_port, if taken { "in use (the server, if it's up)" } else { "free" }));
        }
        (if any.is_ok() { Outcome::Ok } else { Outcome::Fail }, said.join("; "), ())
    });
    // A server started and stopped: hidden and stopped only
    report.timed("a server started and stopped", || {
        if !up {
            return (Outcome::Skip, "Huragok isn't answering".into(), ());
        }
        let rows = ipc::ask(data, &Request::Status, Duration::from_secs(10)).ok().and_then(|reply| reply.status).map(|status| status.rows).unwrap_or_default();
        // `hidden` as the guarded dedicated.toml reader reads it (D31; the audit of 7 December 2026, G17)
        let candidate = found.iter().find(|server| server.hidden && rows.iter().any(|row| row.name == server.name && matches!(row.phase.as_str(), "idle" | "faulted")));
        let Some(server) = candidate else {
            return (Outcome::Skip, "no server marked `hidden = true` is stopped: none started, so nothing shows publicly and no game is cut short".into(), ());
        };
        // Named as the service is told: a server called All by its place, never every server (G9)
        let named = if service::fleet::means_all(&server.name) || service::fleet::means_all(&server.slug) {
            rows.iter().position(|row| row.name == server.name).map_or_else(|| "#0".to_string(), |at| format!("#{}", at + 1))
        } else {
            server.name.clone()
        };
        let ask = |action| Request::Server { action, server: named.clone(), when: When::Now, immediate: true, reason: "Huragok's self-test".into() };
        let first = Instant::now();
        if ipc::ask(data, &ask(Action::Start), ipc::ANSWER_WAIT).is_err() {
            return (Outcome::Fail, format!("{}: the start wasn't answered", server.name), ());
        }
        let Some(_) = wait_phase(data, &server.name, &["running"], SERVER_UP) else {
            let _ = ipc::ask(data, &ask(Action::Stop), ipc::ANSWER_WAIT);
            return (Outcome::Fail, format!("{}: not up within {} s", server.name, SERVER_UP.as_secs()), ());
        };
        let up_in = first.elapsed();
        let _ = ipc::ask(data, &ask(Action::Stop), ipc::ANSWER_WAIT);
        match wait_phase(data, &server.name, &["idle"], SERVER_DOWN) {
            Some(_) => (Outcome::Ok, format!("{}: up in {} s, then stopped cleanly", server.name, up_in.as_secs()), ()),
            None => (Outcome::Fail, format!("{}: up in {} s, but not stopped within {} s", server.name, up_in.as_secs(), SERVER_DOWN.as_secs()), ()),
        }
    });

    let [ok, warn, fail, skip] = report.counts;
    let summary = format!("\n{ok} OK, {warn} to look at, {fail} failed, {skip} skipped.\n");
    print!("{summary}");
    report.text.push_str(&summary);
    let file = data.root().join(format!("selftest-{}.txt", began.strftime("%Y%m%d-%H%M%S")));
    // Kept, and sent back from the check kit: never naming this computer or its account (decided 24 December 2026)
    match std::fs::write(&file, service::scrub::kept(&report.text, &[])) {
        Ok(()) => {
            prune(data.root());
            println!("The report: {}", file.display());
        }
        Err(error) => eprintln!("couldn't write the report {}: {error}", file.display()),
    }
    if fail > 0 { crate::FAILED } else { crate::DONE }
}

/// Who runs the service's process, from the system's table: `, run by <user id>` (root named as such).
fn service_owner(pid: u32) -> String {
    let Ok(mut system) = sysinfo::System::new() else { return String::new() };
    let pids = [sysinfo::Pid::from_u32(pid)];
    system.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&pids), true, sysinfo::ProcessRefreshKind::nothing().with_user(sysinfo::UpdateKind::Always));
    match system.process(sysinfo::Pid::from_u32(pid)).and_then(|process| process.user_id()) {
        Some(user) => {
            let user = user.to_string();
            if user == "0" { ", run by root".into() } else { format!(", run by user {user}") }
        }
        None => String::new(),
    }
}

/// Keeps the newest [`REPORTS_KEPT`] reports.
fn prune(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut reports: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("selftest-") && name.to_string_lossy().ends_with(".txt")))
        .collect();
    reports.sort();
    let extra = reports.len().saturating_sub(REPORTS_KEPT);
    for old in &reports[..extra] {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_as_root_on_a_real_install_and_only_a_warning_where_its_allowed() {
        assert_eq!(as_whom("host (uid 501)", false, false), (Outcome::Ok, "host (uid 501)".into()));
        let (outcome, said) = as_whom("root (uid 0)", true, false);
        assert_eq!(outcome, Outcome::Fail);
        assert!(said.contains("never as root"), "{said}");
        assert_eq!(as_whom("root (uid 0)", true, true).0, Outcome::Warn);
    }

    /// Decided 24 December 2026: on Windows Huragok starts by itself at login only. A task at boot an earlier copy made,
    /// or the right it gave the account, is said with how to take it off; nothing is said where neither is left, and
    /// nothing ever recommends at boot or giving the right.
    #[test]
    fn an_earlier_copys_task_at_boot_or_the_right_it_gave_is_said_with_how_to_take_it_off() {
        assert_eq!(earlier_boot_task_step(Start::Login, "Huragok", None), None, "nothing left: nothing to say");
        assert_eq!(earlier_boot_task_step(Start::Off, "Huragok", None), None);
        let (outcome, said) = earlier_boot_task_step(Start::Boot, "Huragok", None).unwrap();
        assert_eq!(outcome, Outcome::Warn);
        assert!(said.starts_with("Huragok is a task at boot an earlier copy of Huragok made") && said.contains("`huragok autostart login` takes it off"), "{said}");
        let given = Granted { sid: "S-1-5-21-1-2-3-1001".into(), user: "SPEECH-PC\\host".into(), at: 1 };
        let (_, said) = earlier_boot_task_step(Start::Boot, "Huragok", Some(&given)).unwrap();
        assert!(said.contains("an earlier copy gave your account (SPEECH-PC\\host) \"Log on as a batch job\""), "{said}");
        let (outcome, said) = earlier_boot_task_step(Start::Login, "Huragok", Some(&given)).unwrap();
        assert_eq!(outcome, Outcome::Warn);
        assert!(said.starts_with("no task at boot is left, but an earlier copy gave") && said.contains("offers to take back"), "{said}");
        for said in [said, earlier_boot_task_step(Start::Boot, "Huragok", Some(&given)).unwrap().1] {
            assert!(!said.contains("autostart boot") && !said.contains("secpol"), "never recommends at boot or giving the right: {said}");
        }
    }
}
