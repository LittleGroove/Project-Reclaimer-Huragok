//! `huragok takeover` (D25): this Huragok takes over from the Python version, with the host's yes; `--check` shows
//! what it would do, changing nothing; `--undo` gives the servers back. The steps are the `takeover` crate's; here is
//! the real world they run in: the Python Huragok's own commands, this Huragok's service over its local connection,
//! its own start by itself, and the system's tools.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use install::Start;
use install::autostart::{Autostart, Os, Runner};
use install::layout::Layout;
use service::ipc::{self, Request};
use service::places::DataFolder;
use service::say::printable;
use takeover::item::{self, Item, Places};
use takeover::python::{Lock, Python};
use takeover::{Plan, Stopped, World};

use crate::{Args, DONE, FAILED, STOP_WAIT, USAGE};

/// The system's tools: the real ones, or (built with the stand-in, for the takeover's harness and the tests of the
/// default data folder's entry) each command written down in a file and answered as done, so no test ever reaches the
/// real systemd or launchd. What isn't a command (the user's Path, Windows' account right) is the real tools' either
/// way: a build with the stand-in keeps the Path in a test's file (`HURAGOK_TEST_USER_PATH`).
pub(crate) enum Tools {
    Real(Os),
    #[cfg_attr(not(feature = "stand-in"), allow(dead_code))]
    Written(PathBuf),
}

impl Runner for Tools {
    fn run(&mut self, call: &install::autostart::Call) -> std::io::Result<install::autostart::Ran> {
        match self {
            Tools::Real(os) => os.run(call),
            Tools::Written(path) => {
                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
                writeln!(file, "{}", call.line())?;
                Ok(install::autostart::Ran { ok: true, said: String::new() })
            }
        }
    }

    fn take_back_batch_logon(&mut self, sid: &str) -> Result<bool, String> {
        Os.take_back_batch_logon(sid)
    }

    fn user_path(&mut self) -> Result<Option<String>, String> {
        Os.user_path()
    }

    fn set_user_path(&mut self, value: &str) -> Result<(), String> {
        Os.set_user_path(value)
    }

    fn terminal(&mut self) -> bool {
        Os.terminal()
    }

    fn set_apps_entry(&mut self, key: &str, entry: &install::autostart::AppsEntry) -> Result<(), String> {
        match self {
            Tools::Real(os) => os.set_apps_entry(key, entry),
            // The stand-in's: a test build's file (HURAGOK_TEST_APPS), never the registry
            Tools::Written(_) => Os.set_apps_entry(key, entry),
        }
    }

    fn remove_apps_entry(&mut self, key: &str) -> Result<bool, String> {
        match self {
            Tools::Real(os) => os.remove_apps_entry(key),
            Tools::Written(_) => Os.remove_apps_entry(key),
        }
    }
}

pub(crate) fn tools() -> Tools {
    #[cfg(feature = "stand-in")]
    if let Some(path) = std::env::var_os("HURAGOK_TEST_SYSTEM_TOOLS") {
        return Tools::Written(PathBuf::from(path));
    }
    Tools::Real(Os)
}

/// The real world.
pub struct Real {
    os: Tools,
    echo: Box<dyn FnMut(&str) + Send>,
    /// The harness's own start by itself (with the tools written down): never the system's.
    written_start: String,
}

impl Real {
    /// Each line said goes to `echo` (the terminal, the window).
    pub fn new(echo: Box<dyn FnMut(&str) + Send>) -> Real {
        Real { os: tools(), echo, written_start: "off".into() }
    }

    /// Lines onto the terminal.
    pub fn terminal() -> Real {
        Real::new(Box::new(|line| println!("{}", printable(line))))
    }
}

/// The Python that runs the Python Huragok's commands, when it isn't the one in its own `engine/.venv`.
fn interpreter() -> Option<PathBuf> {
    std::env::var_os("HURAGOK_PYTHON").filter(|value| !value.is_empty()).map(PathBuf::from)
}

fn with_interpreter(python: &Python) -> Python {
    let mut python = python.clone();
    python.interpreter = interpreter().or(python.interpreter);
    python
}

/// A folder of this command's own for the Python Huragok's output, made new each time in the temporary folder: never a
/// folder that's there already (whoever made it), so never one another account set up with a link in it, only this
/// user's to enter, and removed once read. Before, it was a fixed name in `/tmp` on Linux, taken whoever had made it, and
/// its files were written through whatever was there (the audit of 7 December 2026, H6); and two Huragoks taking over at
/// once would have shared it.
fn scratch(python: &Python) -> PathBuf {
    let base = std::env::temp_dir();
    let key = service::places::fnv(&python.home.display().to_string());
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.subsec_nanos());
    for n in 0..100u32 {
        let folder = base.join(format!("huragok-takeover-{key:016x}-{}-{nanos}-{n}", std::process::id()));
        match private_folder(&folder) {
            Ok(()) => return folder,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return folder, // the command's file can't be made there either: said as it runs
        }
    }
    base.join(format!("huragok-takeover-{key:016x}-{}", std::process::id()))
}

/// Makes `folder`, new (an error if anything is there, a link included), only this user's to enter.
fn private_folder(folder: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(folder)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(folder)?;
        service::places::private_folder(folder)
    }
}

/// Runs a command apart from this one (its own group, no console), output to nothing.
fn spawn_apart(command: &mut std::process::Command) -> std::io::Result<()> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    process::keep_own_handles();
    crate::detached(command).map(|_| ())
}

impl World for Real {
    fn now(&self) -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
    }

    fn say(&mut self, line: &str) {
        (self.echo)(line);
    }

    fn export(&mut self, python: &Python, to: &Path) -> Result<(), String> {
        let python = with_interpreter(python);
        let to_text = to.display().to_string();
        python.run(&["export", "--for-rust", "-o", &to_text], &scratch(&python), takeover::EXPORT_WAIT).map(|_| ())
    }

    fn close(&mut self, python: &Python) -> Result<(), String> {
        let python = with_interpreter(python);
        let wait = takeover::CLOSE_WAIT.as_secs().to_string();
        python.run(&["close", "--wait", &wait], &scratch(&python), takeover::CLOSE_WAIT + Duration::from_secs(30)).map(|_| ())
    }

    fn start_python(&mut self, python: &Python, items: &[Item]) -> Result<(), String> {
        let python = with_interpreter(python);
        let headless = std::env::var_os("HURAGOK_PYTHON_HEADLESS").is_some() || python.interpreter.is_some();
        // Through its start-at-login item when it has one back: the system starts it as it would at a sign-in
        if !headless {
            let places = Places::here();
            for kept in items.iter().filter(|kept| kept.path.exists()) {
                match kept.kind {
                    Some(item::Kind::SystemdUnit) => {
                        let unit = kept.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        let ran = self.os.run(&install::autostart::Call::new("systemctl", &["--user", "start", &unit]));
                        if matches!(ran, Ok(ref ran) if ran.ok) {
                            return Ok(());
                        }
                    }
                    Some(item::Kind::LaunchAgent) => {
                        if let Some(uid) = places.uid {
                            let path = kept.path.display().to_string();
                            let ran = self.os.run(&install::autostart::Call::new("launchctl", &["bootstrap", &format!("gui/{uid}"), &path]));
                            if matches!(ran, Ok(ref ran) if ran.ok) {
                                return Ok(());
                            }
                        }
                    }
                    _ => {}
                }
            }
            #[cfg(windows)]
            {
                // As its Startup item does: its window, start.cmd in its folder (start's title must come quoted)
                use std::os::windows::process::CommandExt;
                let home = python.home.display().to_string();
                let line = format!("/d /c start \"Huragok\" /D \"{home}\" \"{}\"", python.home.join("start.cmd").display());
                let mut command = std::process::Command::new("cmd.exe");
                command.raw_arg(line).current_dir(&python.home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                return command.spawn().map(|_| ()).map_err(|error| format!("couldn't run start.cmd: {error}"));
            }
        }
        let mut command = python.command(&["start", "--no-menu"]);
        spawn_apart(&mut command).map_err(|error| format!("couldn't start it: {error}"))
    }

    fn python_lock(&mut self, python: &Python) -> Lock {
        python.lock()
    }

    fn start_rust(&mut self, data: &DataFolder) -> Result<(), String> {
        // Named after the folder the takeover writes into, as `rust_autostart` names its entry
        crate::ensure_running(data, data.root(), None)
    }

    fn stop_rust(&mut self, data: &DataFolder) -> Result<(), String> {
        match ipc::ask(data, &Request::Stop, ipc::ANSWER_WAIT) {
            Ok(_) => {}
            Err(ipc::Unanswered::NotRunning) if !service::lock::held(data) => return Ok(()),
            Err(why) => return Err(why.to_string()),
        }
        let deadline = Instant::now() + STOP_WAIT;
        while service::lock::held(data) {
            if Instant::now() >= deadline {
                return Err(format!("it still holds its data folder {} s after it was asked to stop", STOP_WAIT.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn rust_processes(&mut self, data: &DataFolder) -> Result<Vec<(i64, Option<u32>)>, String> {
        let reply = ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT).map_err(|why| why.to_string())?;
        let status = reply.status.ok_or_else(|| printable(&reply.message))?;
        Ok(status.rows.iter().map(|row| (row.id, row.pid)).collect())
    }

    fn rust_autostart(&mut self, data: &DataFolder, set: Option<&str>) -> Result<String, String> {
        if matches!(self.os, Tools::Written(_)) {
            if let Some(word) = set {
                self.written_start = word.to_string();
            }
            return Ok(self.written_start.clone());
        }
        let layout = Layout::here();
        let (start, default) = crate::entry_start(data, data.root());
        // A portable copy's entry runs its own program
        let program = install::setup::program_for(&layout, data.root());
        let mut entry = Autostart::new(&layout, &program, &start, default, &|name| std::env::var(name).ok());
        if let Some(word) = set {
            let wanted = Start::parse(word).ok_or_else(|| format!("{word} isn't off, login or boot"))?;
            // Put back as it was, going back and taking over again: a task at boot an earlier copy made on Windows,
            // where Huragok starts by itself at login only now (decided 24 December 2026), comes back as at login
            let wanted = if wanted.offered(layout.system) { wanted } else { Start::Login };
            // Never a change to the account here: one it needs is asked by `huragok autostart` itself
            entry.set(wanted, &mut self.os, &mut |_| false)?;
        }
        Ok(entry.state(&mut self.os).word().to_string())
    }

    fn runner(&mut self) -> &mut dyn Runner {
        &mut self.os
    }

    fn places(&self) -> Places {
        Places::here()
    }

    fn point(&mut self, name: &str) -> Result<(), String> {
        test_kill(name);
        Ok(())
    }
}

/// Built with the stand-in only (never shipped): `HURAGOK_TEST_TAKEOVER_DIE_AT=<point>` ends this process there, as a
/// kill would, for the takeover's harness.
#[cfg(feature = "stand-in")]
fn test_kill(name: &str) {
    if std::env::var("HURAGOK_TEST_TAKEOVER_DIE_AT").is_ok_and(|at| at == name) {
        eprintln!("(test) killed at {name}");
        std::process::exit(137);
    }
}

#[cfg(not(feature = "stand-in"))]
fn test_kill(_name: &str) {}

/// The plan, as the terminal shows it.
pub fn plan_lines(plan: &Plan) -> Vec<String> {
    let mut out = vec![plan.found()];
    if let Some(folder) = &plan.servers_folder {
        out.push(format!("  its servers folder: {}", folder.display()));
    }
    if let Some(at) = plan.done {
        // In this computer's own time with its zone, as the report says every time (the switch's rehearsal, 2026-12-23)
        out.push(format!("  taken over already ({})", jiff::Timestamp::from_second(at).map(crate::report::local).unwrap_or_default()));
        return out;
    }
    if plan.resume {
        out.push("  a takeover from it stopped half way: running it again finishes it".into());
    }
    out.push("Taking over would:".into());
    for (number, step) in plan.steps.iter().enumerate() {
        out.push(format!("  {}. {step}", number + 1));
    }
    for note in &plan.notes {
        out.push(format!("  ({note})"));
    }
    if let Some(why) = &plan.refused {
        out.push(format!("It can't be taken over now: {why}"));
    }
    if let Some(question) = &plan.asks {
        out.push(format!("You'd be asked: {question}"));
    }
    if let Some(question) = &plan.discord_asks {
        out.push(format!("Merging, you'd be asked too (with --yes, then yes typed when asked): {question}"));
    }
    out
}

/// Merging into a database with Discord tickets of its own, the Python bot's Discord records come too only after two
/// yeses: `--yes`, then `yes` typed at the terminal, which `--yes` never answers (D26's pattern, as `huragok import`
/// asks it; decided 2026-12-03). Without them they stay out, said, and the takeover goes on.
pub(crate) fn discord_too(args: &Args, question: &str) -> bool {
    if !args.yes {
        println!(
            "The Python bot's Discord records stay out of the merge: this Huragok has Discord tickets of its own. To bring \
             them in too: add --yes, then type yes when asked"
        );
        return false;
    }
    if crate::keep::confirmed_twice(&format!("{question}.")) {
        return true;
    }
    println!("The Python bot's Discord records stay out of the merge.");
    false
}

/// The host's answer for a database this Huragok has of its own (D49): `--merge` or `--set-aside`, or asked in a
/// terminal; nobody to ask, or no clear answer, is no takeover.
pub(crate) fn chosen(args: &Args, question: &str) -> Option<takeover::Choice> {
    if let Some(choice) = args.choice {
        let answer = if choice == takeover::Choice::Merge { "merge (--merge)" } else { "set aside (--set-aside)" };
        println!("{}", crate::edit::answered(question, answer));
        return Some(choice);
    }
    if !std::io::stdin().is_terminal() {
        println!("{}", crate::edit::answered(question, "Nobody is here to answer, so nothing was changed: run it in a terminal, or add --merge or --set-aside"));
        return None;
    }
    print!("{}\nMerge or set aside? [merge/set-aside/N]: ", printable(question));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        println!();
        return None;
    }
    match line.trim().to_lowercase().as_str() {
        "merge" | "m" => Some(takeover::Choice::Merge),
        "set-aside" | "set aside" | "aside" | "s" => Some(takeover::Choice::SetAside),
        _ => {
            println!("Nothing was changed.");
            None
        }
    }
}

fn yes_or_no(question: &str) -> bool {
    print!("{} [y/N]: ", printable(question));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        println!();
        return false;
    }
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

/// The host's yes: `--yes`, or asked in a terminal; nobody to ask is a no, said. Answered without asking, the answer is
/// on a line of its own ([`crate::edit::answered`]).
pub(crate) fn agreed(args: &Args, question: &str) -> bool {
    if args.yes {
        println!("{}", crate::edit::answered(question, "yes (--yes)"));
        return true;
    }
    if !std::io::stdin().is_terminal() {
        println!("{}", crate::edit::answered(question, "Nobody is here to answer, so nothing was changed: run it in a terminal, or add --yes"));
        return false;
    }
    yes_or_no(question)
}

/// The Python folder named, or the one this machine shows (running, or named by its start-at-login item).
fn folder_of(args: &Args) -> Result<PathBuf, String> {
    if let Some(folder) = args.words.get(1) {
        return Ok(PathBuf::from(folder));
    }
    let found = takeover::found(&Places::here());
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err("no Python Huragok found running or starting at login here: name its folder, `huragok takeover <folder>`".into()),
        many => Err(format!(
            "more than one Python Huragok here ({}): name the one to take over, `huragok takeover <folder>`",
            many.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")
        )),
    }
}

pub(crate) fn ended(result: Result<takeover::Record, Stopped>) -> u8 {
    match result {
        Ok(_) => DONE,
        Err(Stopped::Refused(why)) => {
            eprintln!("Not taken over: {}", printable(&why));
            FAILED
        }
        Err(Stopped::Failed(why)) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
        Err(Stopped::Died(at)) => {
            eprintln!("stopped at {at}");
            FAILED
        }
    }
}

/// `huragok takeover [<folder>] [--check] [--undo] [--yes]`.
pub(crate) fn takeover_command(args: &Args, data: &DataFolder) -> u8 {
    if args.words.len() > 2 {
        eprintln!("huragok takeover [<the Python Huragok's folder>] [--check | --undo] [--yes]");
        return USAGE;
    }
    let mut world = Real::terminal();
    if args.undo {
        let Some(python) = undo_target(data) else {
            eprintln!("There's no takeover from the Python Huragok to undo here (data folder {})", data.root().display());
            return FAILED;
        };
        if args.check {
            println!("Going back would stop this Huragok (the servers keep running), turn its start by itself off, put the Python Huragok's start at login back as it was, remove the marker in {}, and start the Python Huragok", python.display());
            return DONE;
        }
        let question = format!("Give the servers back to the Python Huragok in {}? This Huragok stops (the servers keep running) and the Python Huragok starts.", python.display());
        // Declined (or nobody to answer): nothing done, which a script must tell from done (the audit of 7 December
        // 2026, G15: it exited 0), as every other question (`edit::sure`) answered no exits 1
        if !agreed(args, &question) {
            return FAILED;
        }
        return ended(takeover::undo(data, &mut world));
    }
    // A takeover stopped half way: finished (its folder is the journal's)
    if service::handover::in_progress(data) && args.words.get(1).is_none() {
        if args.check {
            println!("A takeover stopped half way: `huragok takeover` finishes it, `huragok takeover --undo` undoes it");
            return DONE;
        }
        // Its choice for a database of its own, if it wasn't made before it stopped
        let mut answers = takeover::Answers { choice: args.choice, discord_anyway: false };
        let plan = service::handover::read_journal(data)
            .and_then(|journal| journal.get("python").and_then(|p| p.as_str()).map(PathBuf::from))
            .and_then(|folder| takeover::look(data, &folder, &mut world).ok());
        if let Some(plan) = plan.filter(|plan| plan.asks.is_some()) {
            match chosen(args, plan.asks.as_deref().unwrap_or_default()) {
                Some(answer) => answers.choice = Some(answer),
                None => return FAILED,
            }
            if answers.choice == Some(takeover::Choice::Merge)
                && let Some(question) = &plan.discord_asks
            {
                answers.discord_anyway = discord_too(args, question);
            }
        } else if !agreed(args, "A takeover from the Python Huragok stopped half way. Finish it?") {
            return FAILED;
        }
        let code = ended(takeover::take_over_answered(data, None, &mut world, answers));
        return said_if_nothing_starts_it(data, &mut world, code);
    }
    let folder = match folder_of(args) {
        Ok(folder) => folder,
        Err(why) => {
            eprintln!("{why}");
            return FAILED;
        }
    };
    let plan = match takeover::look(data, &folder, &mut world) {
        Ok(plan) => plan,
        Err(why) => {
            eprintln!("{}", printable(&why));
            return FAILED;
        }
    };
    for line in plan_lines(&plan) {
        println!("{}", printable(&line));
    }
    if args.check || plan.done.is_some() {
        return if plan.refused.is_some() { FAILED } else { DONE };
    }
    if plan.refused.is_some() {
        return FAILED;
    }
    let choice = match &plan.asks {
        // Its own database: merged or set aside, never without the host's answer (D49)
        Some(question) => match chosen(args, question) {
            Some(choice) => Some(choice),
            None => return FAILED,
        },
        None if !agreed(args, "Take over from it now?") => return FAILED,
        None => None,
    };
    // Merging into one with Discord tickets of its own: the Python bot's records only after two yeses (D26's pattern)
    let discord_anyway = match &plan.discord_asks {
        Some(question) if choice == Some(takeover::Choice::Merge) => discord_too(args, question),
        _ => false,
    };
    let code = ended(takeover::take_over_answered(data, Some(&folder), &mut world, takeover::Answers { choice, discord_anyway }));
    said_if_nothing_starts_it(data, &mut world, code)
}

/// After a takeover from a terminal that went through: the Python Huragok's start at login was turned off as part of
/// it, and nothing turned this one's on, so after the next restart nothing looked after the servers, and nothing said
/// so (the Mac rehearsal's finding, 26 December 2026). Said, with what sets it, when it starts by itself `off`.
fn said_if_nothing_starts_it(data: &DataFolder, world: &mut Real, code: u8) -> u8 {
    if code == DONE && world.rust_autostart(data, None).is_ok_and(|now| now == Start::Off.word()) {
        println!("{}", nothing_starts_it(install::entry::System::this()));
    }
    code
}

/// What's said when nothing starts this Huragok by itself after a takeover: the command for each start `system` offers,
/// the recommended first.
pub(crate) fn nothing_starts_it(system: install::entry::System) -> String {
    let ways: Vec<String> = Start::choices(system)
        .iter()
        .filter(|start| **start != Start::Off)
        .map(|start| format!("`huragok autostart {}` {}", start.word(), start.means(system)))
        .collect();
    format!(
        "Nothing starts Huragok by itself now: the Python Huragok's start at login was turned off as it was taken over, so \
         after a restart nothing looks after the servers until Huragok is started. {}",
        ways.join("; or ")
    )
}

/// What `huragok takeover --check` says on this computer, for the report (`huragok report`): every Python Huragok found
/// running or starting at login here, looked at as the check looks, reading only ([`takeover::look`]); or that
/// there's none.
pub fn look_said(data: &DataFolder) -> String {
    look_said_at(data, &takeover::found(&Places::here()), &mut Real::new(Box::new(|_| {})))
}

/// The same for the Python Huragoks in `found`, through `world`.
pub fn look_said_at(data: &DataFolder, found: &[PathBuf], world: &mut dyn World) -> String {
    let mut lines = Vec::new();
    if service::handover::in_progress(data) {
        lines.push("A takeover stopped half way: `huragok takeover` finishes it, `huragok takeover --undo` undoes it".to_string());
    }
    if found.is_empty() {
        lines.push("No Python Huragok found running or starting at login here".to_string());
    }
    for folder in found {
        match takeover::look(data, folder, world) {
            Ok(plan) => lines.extend(plan_lines(&plan)),
            Err(why) => lines.push(format!("{}: {why}", folder.display())),
        }
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The Python folder a `--undo` would give the servers back to.
fn undo_target(data: &DataFolder) -> Option<PathBuf> {
    if let Some(journal) = service::handover::read_journal(data) {
        return journal.get("python").and_then(|p| p.as_str()).map(PathBuf::from);
    }
    if !data.database().exists() {
        return None;
    }
    let store = service::store::Store::open(data, false).ok()?;
    let text: String = store.conn().query_row("SELECT value FROM meta WHERE key = 'takeover'", [], |row| row.get(0)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json.get("python").and_then(|p| p.as_str()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use install::entry::System;

    /// The Mac rehearsal's finding of 26 December 2026: after a takeover from a terminal nothing started Huragok by
    /// itself, and nothing said so. What's said names each start the system offers, the recommended first.
    #[test]
    fn after_a_takeover_with_nothing_to_start_it_the_commands_that_do_are_said() {
        for system in [System::MacOs, System::Linux] {
            let said = nothing_starts_it(system);
            assert!(said.starts_with("Nothing starts Huragok by itself now: the Python Huragok's start at login was turned off"), "{said}");
            let (boot, login) = (said.find("`huragok autostart boot`").unwrap(), said.find("`huragok autostart login`").unwrap());
            assert!(boot < login, "at boot first, as recommended: {said}");
        }
        let windows = nothing_starts_it(System::Windows);
        assert!(windows.contains("`huragok autostart login` when you sign in (recommended)") && !windows.contains("autostart boot"), "{windows}");
    }
}
