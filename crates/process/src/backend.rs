//! Starting, stopping and picking back up one server's process.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use superintendent::jiff::Timestamp;
use superintendent::{Exit, Process};

use crate::console::{ConsoleLog, start_line};
use crate::program::{command_line, maybe_why, program_problems};
use crate::table::{ProcessTable, is_running, kill_tree, same_process};

/// The hidden subcommand that runs the Ctrl+Break helper: `huragok _ctrl-break <pid>` ([`ctrl_break_main`]).
pub const HELPER: &str = "_ctrl-break";
/// How long the Ctrl+Break helper may take before the stop counts as not sent.
pub const HELPER_WAIT: Duration = Duration::from_secs(10);
/// How many of the console's last lines come back with an exit.
pub const EXIT_LINES: usize = 40;
/// How long [`Backend::end`] waits for a process it has killed before it says the process won't end.
pub const KILL_WAIT: Duration = Duration::from_secs(10);
/// How often [`Server::wait`] looks.
const POLL: Duration = Duration::from_millis(50);

/// The variable that picks the one server a `dedicated run` process runs.
pub const ONLY: &str = "RECLAIMER_DEDICATED_ONLY";
/// The variable that sends a server's stats reports to the relay (B1, verified on 0.10.10: it wins over
/// `dedicated.toml`'s `stats_server`, so nothing is written into the host's file).
pub const STATS_SERVER: &str = "RECLAIMER_DEDICATED_STATS_SERVER";

/// Everything needed to start one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The server program's file: `project-reclaimer.exe`, or 0.10's own `project-reclaimer` on Linux and macOS.
    pub program: PathBuf,
    /// Its `dedicated.toml`'s name, in `folder`.
    pub config: String,
    /// The server's folder: the process runs there.
    pub folder: PathBuf,
    /// The server's name in `dedicated.toml`: [`ONLY`].
    pub server: String,
    /// The stats relay's address while the relay is on: [`STATS_SERVER`]. `None` leaves the variable as Huragok's
    /// own environment has it.
    pub stats_server: Option<String>,
    /// Where its output goes.
    pub console: ConsoleLog,
}

impl Launch {
    /// The command it runs ([`command_line`]).
    pub fn command(&self) -> Vec<OsString> {
        command_line(&self.program, &self.config)
    }
}

/// A server started.
#[derive(Debug)]
pub struct Launched {
    /// Its process, from now on.
    pub server: Server,
    /// What to log as warnings: a console log that couldn't be emptied, a job object that wouldn't let it out.
    pub notes: Vec<String>,
}

/// How a server's process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exited {
    /// Its exit code or signal; `None` for a process picked up after Huragok's own restart (not its child).
    pub exit: Option<Exit>,
    /// The console's last lines ([`EXIT_LINES`] at most): this run's.
    pub lines: Vec<String>,
    /// What may be why (a signal in words, macOS's quarantine), and processes of its own left behind and told to
    /// end: lines to log next to the exit.
    pub notes: Vec<String>,
}

/// One server's process, started by this Huragok or picked up after its restart. Dropping it leaves the process
/// running: servers outlive Huragok (A1).
#[derive(Debug)]
pub struct Server {
    process: Process,
    /// Huragok's own child, since this run started it: its exit code is known.
    child: Option<Child>,
    console: ConsoleLog,
    program: Option<PathBuf>,
    since: Instant,
    ended: bool,
}

impl Server {
    /// Its process: number, start time and birth, for `server_process` and for [`superintendent::Input::Launched`].
    pub fn process(&self) -> Process {
        self.process
    }

    /// Its console log.
    pub fn console(&self) -> &ConsoleLog {
        &self.console
    }

    /// Started by this Huragok (not picked up): its exit code will be known.
    pub fn is_child(&self) -> bool {
        self.child.is_some()
    }

    /// Whether it has ended: `Some` exactly once, the first time it's seen to have ended; `None` while it runs and
    /// after that. Call it every tick.
    pub fn poll(&mut self) -> Option<Exited> {
        if self.ended {
            return None;
        }
        let exit = match &mut self.child {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Some(exit_of(status)),
                Ok(None) => return None,
                Err(_) if is_running(self.process) => return None,
                Err(_) => None,
            },
            None if is_running(self.process) => return None,
            None => None,
        };
        self.ended = true;
        let uptime = match self.child {
            Some(_) => self.since.elapsed(),
            None => Timestamp::now().duration_since(self.process.started).unsigned_abs(),
        };
        let mut notes = maybe_why(exit, uptime, self.program.as_deref());
        notes.extend(end_leftovers(self.process, self.child.is_some()));
        Some(Exited { exit, lines: self.console.last_lines(EXIT_LINES), notes })
    }

    /// Waits up to `timeout` for it to end ([`Server::poll`] until it says so). For tests and for stopping
    /// everything; the service polls instead.
    pub fn wait(&mut self, timeout: Duration) -> Option<Exited> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(exited) = self.poll() {
                return Some(exited);
            }
            if self.ended || Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(POLL);
        }
    }

    fn still_running(&mut self) -> bool {
        if self.ended {
            return false;
        }
        match &mut self.child {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => is_running(self.process),
        }
    }
}

fn exit_of(status: ExitStatus) -> Exit {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return Exit::Signal(signal);
        }
    }
    match status.code() {
        // Windows' codes are unsigned (0xc0000005), and Rust hands them over as i32.
        Some(code) if cfg!(windows) => Exit::Code(i64::from(code.cast_unsigned())),
        Some(code) => Exit::Code(i64::from(code)),
        None => Exit::Code(-1),
    }
}

/// Anything `dedicated` started that still runs once it has ended (a game worker it didn't stop) is told to end, so
/// nothing keeps its port. Linux and macOS: its process group, its own, numbered as it was; said only for Huragok's own
/// child, which it has collected: one picked up stays in its group as a zombie until the system collects it, so the
/// signal reaching the group proves nothing there. Windows, which has no such group: every process it started, and
/// theirs, known by their parent's number and their start ([`crate::table::end_leftovers_of`]; decided
/// 22 December 2026: on Windows nothing ended them, and the next start waited on the port until the host did).
fn end_leftovers(process: Process, collected: bool) -> Option<String> {
    let pid = process.pid;
    #[cfg(unix)]
    if crate::unix::end_group(pid).is_ok() && collected {
        return Some(format!("a process of its own outlived `dedicated` (process group {pid}): told to end"));
    }
    #[cfg(windows)]
    match crate::table::end_leftovers_of(process) {
        0 => {}
        1 => return Some(format!("a process of its own outlived `dedicated` (process {pid}): ended")),
        ended => return Some(format!("{ended} processes of its own outlived `dedicated` (process {pid}): ended")),
    }
    let _ = (pid, collected);
    None // none left: the usual case
}

/// Runs servers' processes. One for the whole service.
#[derive(Debug)]
pub struct Backend {
    /// The Ctrl+Break helper: a program that takes [`HELPER`] and a process number.
    helper: OsString,
    /// Windows: servers start outside Huragok's job object until Windows refuses that once.
    #[cfg(windows)]
    breakaway: AtomicBool,
}

impl Backend {
    /// A backend whose Ctrl+Break helper is this very program (`huragok _ctrl-break <pid>`).
    pub fn new() -> io::Result<Backend> {
        Ok(Backend::with_helper(std::env::current_exe()?))
    }

    /// A backend whose Ctrl+Break helper is `program` (it must answer [`HELPER`] as `huragok` does: the tests'
    /// stand-in server does).
    pub fn with_helper(program: impl Into<OsString>) -> Backend {
        Backend {
            helper: program.into(),
            #[cfg(windows)]
            breakaway: AtomicBool::new(true),
        }
    }

    /// Starts one server: `dedicated run` with [`ONLY`] (and [`STATS_SERVER`] when given) over Huragok's own
    /// environment, in the server's folder, its output written into its console log after the start line (the log
    /// emptied first: the run before is in the database), detached so it outlives Huragok: its own process group, no
    /// window, nothing to read from, and on Windows outside Huragok's job object when Windows allows it. The `Err` is
    /// what to answer [`superintendent::Input::LaunchFailed`] with.
    pub fn launch(&self, launch: &Launch) -> Result<Launched, String> {
        let command = launch.command();
        let mut notes = Vec::new();
        let words: Vec<String> = command.iter().map(|word| word.to_string_lossy().into_owned()).collect();
        // Its paths as they may be kept: never naming this computer or its account (`private`, decided 24 December 2026)
        let (output, note) = launch
            .console
            .begin_run(&start_line(Timestamp::now(), &crate::private::hide(&words.join(" "))))
            .map_err(|error| format!("couldn't open its console log {}: {error}", launch.console.path().display()))?;
        notes.extend(note);
        let errors = output
            .try_clone()
            .map_err(|error| format!("couldn't open its console log {}: {error}", launch.console.path().display()))?;
        let mut builder = Command::new(&command[0]);
        builder
            .args(&command[1..])
            .current_dir(&launch.folder)
            .env(ONLY, &launch.server)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(errors);
        if let Some(address) = &launch.stats_server {
            builder.env(STATS_SERVER, address);
        }
        let child = self.spawn(&mut builder, &mut notes).map_err(|error| {
            let why = program_problems(&launch.program).join("; ");
            let program = command[0].to_string_lossy();
            if why.is_empty() { format!("couldn't run {program}: {error}") } else { format!("couldn't run {program}: {error} ({why})") }
        })?;
        let pid = child.id();
        // Its birth from the start: what every later Huragok knows it by (an instant exit leaves the time and no birth)
        let process = ProcessTable::of(&[pid]).process(pid).unwrap_or(Process { pid, started: Timestamp::now(), birth: None });
        let server = Server {
            process,
            child: Some(child),
            console: launch.console.clone(),
            program: Some(launch.program.clone()),
            since: Instant::now(),
            ended: false,
        };
        Ok(Launched { server, notes })
    }

    #[cfg(windows)]
    fn spawn(&self, builder: &mut Command, notes: &mut Vec<String>) -> io::Result<Child> {
        use std::os::windows::process::CommandExt;
        keep_own_handles();
        spawn_detached(&self.breakaway, notes, |flags| builder.creation_flags(flags).spawn())
    }

    #[cfg(unix)]
    fn spawn(&self, builder: &mut Command, _notes: &mut Vec<String>) -> io::Result<Child> {
        use std::os::unix::process::CommandExt;
        // Its own process group: a terminal's Ctrl+C and hang-up reach the group in front, never this one, and
        // whatever it leaves behind can be ended as a group (end_leftovers).
        builder.process_group(0).spawn()
    }

    #[cfg(not(any(windows, unix)))]
    fn spawn(&self, builder: &mut Command, _notes: &mut Vec<String>) -> io::Result<Child> {
        builder.spawn()
    }

    /// Picks up a server this Huragok started before its own restart, from its `server_process` row: only if that
    /// process, the same one (its number **and** its birth, X3: [`crate::same_process`]), still runs. A row with no
    /// birth (from before schema 12, or the Python version's) is known by its start time this once, and the process
    /// it picks up carries its birth from now on ([`Server::process`]: the caller writes it into the row).
    pub fn pick_up(&self, process: Process, console: ConsoleLog, program: Option<PathBuf>) -> Option<Server> {
        let seen = ProcessTable::of(&[process.pid]).process(process.pid).filter(|seen| same_process(process, *seen))?;
        let process = Process { birth: process.birth.or(seen.birth), ..process };
        Some(Server { process, child: None, console, program, since: Instant::now(), ended: false })
    }

    /// Asks it to stop cleanly: Ctrl+Break on Windows, through the helper attached to its console (which works after
    /// Huragok's own restart too); SIGINT to `dedicated` alone on Linux and macOS (sent to the whole group, 0.10.11
    /// took each server's death for a crash and started it again). Its exit comes later, from [`Server::poll`]. The
    /// `Err` (it isn't running, the helper failed or took too long) means it wasn't asked:
    /// [`superintendent::Input::StopNotSent`].
    pub fn stop(&self, server: &mut Server) -> Result<(), String> {
        if !server.still_running() {
            return Err(format!("process {} isn't running", server.process.pid));
        }
        self.send_stop(server.process.pid)
    }

    /// [`Backend::stop`] for a process known by its number and start time, for a caller that sends the stop off its
    /// own loop (the Ctrl+Break helper can take [`HELPER_WAIT`]): only if that process, the same one, still runs (X3).
    pub fn stop_process(&self, process: Process) -> Result<(), String> {
        if !is_running(process) {
            return Err(format!("process {} isn't running", process.pid));
        }
        self.send_stop(process.pid)
    }

    #[cfg(windows)]
    fn send_stop(&self, pid: u32) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::DETACHED_PROCESS;
        let mut helper = Command::new(&self.helper)
            .arg(HELPER)
            .arg(pid.to_string())
            .creation_flags(DETACHED_PROCESS) // no console of its own, so it can attach to the server's
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("couldn't send Ctrl+Break to process {pid} ({error})"))?;
        let deadline = Instant::now() + HELPER_WAIT;
        loop {
            match helper.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    let why = match status.code() {
                        Some(2) => "its console couldn't be attached to".to_string(),
                        Some(3) => "the event couldn't be sent".to_string(),
                        _ => format!("the helper ended with {status}"),
                    };
                    return Err(format!("couldn't send Ctrl+Break to process {pid} ({why})"));
                }
                Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
                Ok(None) => {
                    let _ = helper.kill();
                    let _ = helper.wait();
                    return Err(format!(
                        "couldn't send Ctrl+Break to process {pid} (the helper took longer than {} s)",
                        HELPER_WAIT.as_secs()
                    ));
                }
                Err(error) => return Err(format!("couldn't send Ctrl+Break to process {pid} ({error})")),
            }
        }
    }

    #[cfg(unix)]
    fn send_stop(&self, pid: u32) -> Result<(), String> {
        let _ = &self.helper;
        crate::unix::interrupt(pid).map_err(|error| format!("couldn't send SIGINT to process {pid} ({error})"))
    }

    #[cfg(not(any(windows, unix)))]
    fn send_stop(&self, pid: u32) -> Result<(), String> {
        Err(format!("this system can't ask process {pid} to stop"))
    }

    /// Ends its whole process tree at once ([`superintendent::Effect::Kill`]). Its exit comes from
    /// [`Server::poll`]. Nothing is done to a number another process has now.
    pub fn kill(&self, server: &mut Server) {
        if server.ended {
            return;
        }
        kill_tree(server.process);
        if let Some(child) = &mut server.child {
            let _ = child.kill(); // by its handle: it can only be this process
        }
    }

    /// Stops it cleanly, or ends it: asks ([`Backend::stop`]), waits up to `stop_timeout`, then kills it and waits up
    /// to [`KILL_WAIT`]. For stopping everything with nothing else timing it; the state machine times its own stops.
    /// The `Err` means it still runs after all that: it stays this server's process, never forgotten.
    pub fn end(&self, server: &mut Server, stop_timeout: Duration) -> Result<Exited, String> {
        if self.stop(server).is_ok()
            && let Some(exited) = server.wait(stop_timeout)
        {
            return Ok(exited);
        }
        self.kill(server);
        server.wait(KILL_WAIT).ok_or_else(|| {
            format!(
                "couldn't end process {}: it's still running after being told to stop and then ended",
                server.process.pid
            )
        })
    }
}

/// Keeps this process's own input, output and error from the processes it starts from now on (Windows hands a child
/// every inheritable handle, whatever its own input and output are): a server, or a background Huragok started by a
/// command whose output is a pipe, never holds that pipe open. Nothing to do elsewhere: a child's 0, 1 and 2 are the
/// ones it's given, and Rust opens everything else close-on-exec.
pub fn keep_own_handles() {
    #[cfg(windows)]
    crate::windows::keep_std_handles();
}

/// Windows: start it with no window, in a process group of its own (which Ctrl+Break is sent to), and outside the
/// job object Huragok runs in, if any. Run from Task Scheduler, Huragok is in the task's job, and ending the job (its
/// time limit is three days by default) would end every server too. A job that doesn't allow it refuses with "access
/// denied": the server is then started inside it, once said, and the next ones don't ask again.
#[cfg(windows)]
pub(crate) fn spawn_detached<T>(
    breakaway: &AtomicBool,
    notes: &mut Vec<String>,
    mut spawn: impl FnMut(u32) -> io::Result<T>,
) -> io::Result<T> {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    let flags = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    if breakaway.load(Ordering::Relaxed) {
        match spawn(flags | CREATE_BREAKAWAY_FROM_JOB) {
            Err(error) if error.raw_os_error() == i32::try_from(ERROR_ACCESS_DENIED).ok() => {
                breakaway.store(false, Ordering::Relaxed);
                notes.push(
                    "Windows won't start servers outside Huragok's job object (the job doesn't allow it), so they're \
                     started inside it: if whatever started Huragok ends its job (a Task Scheduler task's time limit), \
                     the servers end with it"
                        .into(),
                );
            }
            other => return other,
        }
    }
    spawn(flags)
}

/// The `huragok _ctrl-break <pid>` helper's whole work, run in a process of its own: attach to the server's console
/// and send Ctrl+Break there. Its exit code: 0 sent; 1 no process number given, or not Windows; 2 its console couldn't
/// be attached to; 3 the event couldn't be sent.
pub fn ctrl_break_main(pid: Option<&OsStr>) -> u8 {
    let Some(pid) = pid.and_then(OsStr::to_str).and_then(|text| text.parse::<u32>().ok()) else { return 1 };
    #[cfg(windows)]
    {
        crate::windows::send_ctrl_break(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        1
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};

    #[test]
    fn servers_start_outside_huragoks_job_object_when_windows_allows() {
        let breakaway = AtomicBool::new(true);
        let mut notes = Vec::new();
        let mut asked = Vec::new();
        let mut no_breakaway = |flags: u32| {
            asked.push(flags);
            if flags & CREATE_BREAKAWAY_FROM_JOB != 0 { Err(io::Error::from_raw_os_error(5)) } else { Ok(flags) }
        };
        for _ in 0..2 {
            spawn_detached(&breakaway, &mut notes, &mut no_breakaway).unwrap();
        }
        let plain = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
        assert_eq!(asked, [plain | CREATE_BREAKAWAY_FROM_JOB, plain, plain]); // refused once: the next don't ask again
        assert_eq!(notes.len(), 1);
        assert!(notes[0].starts_with("Windows won't start servers outside Huragok's job object"));

        // Allowed: outside the job, and nothing said. Another error is the start's own.
        let breakaway = AtomicBool::new(true);
        let mut notes = Vec::new();
        assert_eq!(spawn_detached(&breakaway, &mut notes, Ok).unwrap(), plain | CREATE_BREAKAWAY_FROM_JOB);
        let missing = spawn_detached(&breakaway, &mut notes, |_| Err::<u32, _>(io::Error::from_raw_os_error(2)));
        assert_eq!(missing.unwrap_err().raw_os_error(), Some(2));
        assert!(notes.is_empty() && breakaway.load(Ordering::Relaxed));
    }

    #[test]
    fn the_helper_needs_a_process_number() {
        assert_eq!(ctrl_break_main(None), 1);
        assert_eq!(ctrl_break_main(Some(OsStr::new("twelve"))), 1);
    }
}
