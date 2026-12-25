//! What goes in ([`Input`]), what comes out ([`Effect`]), and what's kept ([`Record`], [`Kept`]).

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;

use crate::words::Exit;

// ---- what's kept ---------------------------------------------------------------------------------------------------

/// What the Superintendent must remember about a server through its own restart: the database's `server_state` row,
/// field for field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Wanted running (`1`) or stopped (`0`).
    pub wanted: bool,
    /// Stopped trying after starts that kept failing.
    pub faulted: bool,
    /// Why, while faulted.
    pub fault_reason: Option<String>,
    /// While faulted: when it tries once more. `None`: it waits for a person.
    pub retry_at: Option<Timestamp>,
    /// Tries after FAULTED since the last run that lasted: picks the next cool-down.
    pub retries: u32,
    /// Failed starts in a row.
    pub fail_count: u32,
    /// The local date the daily restart last fired (or was skipped, done with for the day).
    pub daily_fired: Option<Date>,
    /// When it was last started from here.
    pub last_start: Option<Timestamp>,
}

/// A server's process, known by its number and its start (X3: a number alone can be reused). Its start is kept two
/// ways: on the wall clock, for people, and as its system recorded it ([`Birth`]), which is what tells it apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    /// Its process number.
    pub pid: u32,
    /// When it started, on the wall clock: for people, and for telling it apart only when there's no `birth` to go
    /// by (then within 3 s).
    pub started: Timestamp,
    /// Its start as its system recorded it, which no correction of the clock moves: compared exactly. `None` when
    /// the system wouldn't say, or for a record from before (the database before schema 12, the Python version's).
    pub birth: Option<Birth>,
}

/// A process's start as its own system recorded it when it made the process: a value no correction of the clock
/// moves, so two Huragoks reading it an update or a restart apart read the same, and it's compared exactly. A start
/// time on the wall clock isn't that on Linux: it's worked out from the boot time, which every correction of the
/// clock moves (WSL's moved 2 s in half a minute under load, 3 December 2026), and a second Huragok working it out
/// again took its own server for one started some other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Birth {
    /// Linux: the boot's own id and the clock ticks from that boot to the process's start.
    Linux {
        /// `/proc/sys/kernel/random/boot_id`: a UUID, new at every boot.
        boot: u128,
        /// `/proc/<pid>/stat`'s 22nd field: clock ticks from the boot to its start.
        ticks: u64,
    },
    /// Windows: its creation time, set once as it's made.
    Windows {
        /// A FILETIME: 100 ns since 1601.
        created: u64,
    },
    /// macOS: the start the kernel recorded as it made it.
    MacOs {
        /// `proc_pidinfo`'s `pbi_start_tvsec`: whole seconds since 1970.
        seconds: u64,
    },
}

impl Birth {
    /// Read back from its text ([`Birth`]'s `Display`: `linux:<boot id>:<ticks>`, `windows:<created>`,
    /// `macos:<seconds>`). `None` for anything else.
    pub fn parse(text: &str) -> Option<Birth> {
        let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse::<u64>().ok()).flatten();
        let (kind, rest) = text.trim().split_once(':')?;
        match kind {
            "linux" => {
                let (boot, ticks) = rest.split_once(':')?;
                Some(Birth::Linux { boot: Birth::boot_id(boot)?, ticks: digits(ticks)? })
            }
            "windows" => Some(Birth::Windows { created: digits(rest)? }),
            "macos" => Some(Birth::MacOs { seconds: digits(rest)? }),
            _ => None,
        }
    }

    /// A boot id as Linux writes it (`/proc/sys/kernel/random/boot_id`: 32 hex digits in groups of 8-4-4-4-12, on a
    /// line of its own).
    pub fn boot_id(text: &str) -> Option<u128> {
        let hex: String = text.trim().chars().filter(|c| *c != '-').collect();
        if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u128::from_str_radix(&hex, 16).ok()
    }
}

/// As the database keeps it (`server_process.birth`): `linux:<boot id>:<ticks>`, `windows:<created>`,
/// `macos:<seconds>`. The system's name is part of it, so one system's never matches another's.
impl std::fmt::Display for Birth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Birth::Linux { boot, ticks } => write!(
                f,
                "linux:{:08x}-{:04x}-{:04x}-{:04x}-{:012x}:{ticks}",
                boot >> 96,
                (boot >> 80) & 0xffff,
                (boot >> 64) & 0xffff,
                (boot >> 48) & 0xffff,
                boot & 0xffff_ffff_ffff
            ),
            Birth::Windows { created } => write!(f, "windows:{created}"),
            Birth::MacOs { seconds } => write!(f, "macos:{seconds}"),
        }
    }
}

/// What a manager is handed when Huragok starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Its `server_state` row (a new server: the default).
    pub record: Record,
    /// Its automatic restarts (the `restarts` table); only the last hour's count.
    pub restarts: Vec<Timestamp>,
    /// Its process, still running from before Huragok's own restart, picked up by its number and its start.
    pub process: Option<Process>,
}

// ---- what goes in --------------------------------------------------------------------------------------------------

/// The server's console, as the console client sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Console {
    /// Not signed in (yet, or any more).
    #[default]
    Disconnected,
    /// Signed in.
    Connected,
    /// It refuses Huragok (a wrong password, a lockout): the server is up, but its console can't be used.
    Refused(String),
    /// It has none: no `[rcon]` password in its `dedicated.toml`. Its status.json stands in for it.
    Absent,
}

/// Where its game is, as the console says (`no_game`, `playing`, `finished`, …).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GamePhase {
    /// In the lobby: no game.
    NoGame,
    /// A game is being played.
    Playing,
    /// The game has ended: the results.
    Finished,
    /// Anything else (`round_over`, `between_rounds`, `voting`).
    Other(String),
}

impl GamePhase {
    /// From the console's word.
    pub fn from_word(word: &str) -> GamePhase {
        match word {
            "no_game" => GamePhase::NoGame,
            "playing" => GamePhase::Playing,
            "finished" => GamePhase::Finished,
            other => GamePhase::Other(other.to_string()),
        }
    }
}

/// A change in its game: the phase, with the map and the mode it's for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The phase.
    pub phase: GamePhase,
    /// The map, when said.
    pub map: Option<String>,
    /// The mode, when said.
    pub mode: Option<String>,
}

impl Game {
    /// A game in `phase` on `map` with `mode`.
    pub fn new(phase: GamePhase, map: &str, mode: &str) -> Game {
        Game { phase, map: Some(map.to_string()), mode: Some(mode.to_string()) }
    }
}

/// What's listening on this PC, from the system's table of sockets, never a blocking connect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ports {
    /// Something listens on its console's TCP port.
    pub rcon: bool,
    /// Something has bound its game's UDP port.
    pub game: bool,
}

/// What its `supervision.json` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Supervision {
    /// The program's own supervisor for this server: only when it's running, really the program, and had started by
    /// the file's last write (a number reused since doesn't count, even by another server's process). The reader
    /// checks that.
    pub supervisor: Option<u32>,
    /// How many times in a row the program has had to start its game again: 0 unless that supervisor runs (a stopped
    /// server's file keeps its last count).
    pub crashes_in_row: u32,
}

/// What Huragok as a whole is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Looking after its servers.
    #[default]
    Normal,
    /// Stopping every server, then itself: nothing starts meanwhile, or it would wait for good.
    StoppingAll,
    /// Closing, leaving its servers as they are: nothing is acted on any more.
    Closing,
}

/// One server-side call the machine made: its answer comes back with the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Call(pub u64);

/// The caller's number for a request, given back with its answer.
pub type RequestId = u64;

/// When a restart happens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    /// Now, with a countdown when players are on.
    #[default]
    Now,
    /// Once the game being played has ended (or everyone has left), however long it runs.
    AfterGame,
    /// Once nobody is on.
    WhenEmpty,
}

impl When {
    /// `"now"`, `"after game"`, `"when empty"`.
    pub const fn words(self) -> &'static str {
        match self {
            When::Now => "now",
            When::AfterGame => "after game",
            When::WhenEmpty => "when empty",
        }
    }
}

/// A restart, as asked. The default is a person's restart now, like the window's R.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    /// Now, after the game, or when empty.
    pub when: When,
    /// No countdown.
    pub immediate: bool,
    /// Why, as players and the history read it.
    pub reason: String,
    /// A person asked: not counted among the automatic restarts.
    pub manual: bool,
    /// Who asked (empty: the Superintendent).
    pub by: String,
    /// A countdown of this many seconds, in place of the usual one (0: none).
    pub countdown: Option<u64>,
    /// What players read while it waits for the game to end, in place of the usual line.
    pub tell: Option<String>,
    /// A server started some other way may be restarted too, through its own console's `restart now`: its game
    /// restarts, its process stays. Ignored for a server Huragok started.
    pub console: bool,
    /// Only its game restarts, over its own console (`restart now`; `restart` with nobody on), its process staying,
    /// for a server Huragok started too: a downloaded Workshop update its map held up goes in as the new game starts
    /// (S1b). A stop and start wouldn't do: a cold start opens the map before the update goes in.
    pub game: bool,
    /// Only if it's running: restarting every server leaves the stopped ones alone.
    pub if_running: bool,
    /// The server isn't working (hung, or nobody can play on it: the keepalive's restarts and the watchdog's for a
    /// dead, joinless or stuck server). Should `dedicated check` refuse its settings, it's stopped and left stopped
    /// until they're put right, never left as it is: P1 protects a working server from a broken file, and this one has
    /// nothing to protect (decided 22 December 2026).
    pub not_working: bool,
    /// A restart now that goes to `dedicated check` at once (nobody on, or no countdown) is answered once the check
    /// is over, with its outcome: passed and under way, refused, or out of time (decided 24 December 2026: the
    /// command's, so whatever runs it learns from its output and its exit code what happened). One with a countdown
    /// or after the game is answered at once, its words saying the check comes then.
    pub answer_once_checked: bool,
}

impl Default for Restart {
    fn default() -> Restart {
        Restart {
            when: When::Now,
            immediate: false,
            reason: String::new(),
            manual: true,
            by: String::new(),
            countdown: None,
            tell: None,
            console: false,
            game: false,
            if_running: false,
            not_working: false,
            answer_once_checked: false,
        }
    }
}

/// What a person or a part asks of a server. Each gets one [`Effect::Answer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Start it (S): also what tries a FAULTED one again at once.
    Start,
    /// Stop it, with a countdown when players are on.
    Stop {
        /// No countdown.
        immediate: bool,
        /// Why (empty: "manual stop").
        reason: String,
        /// A person asked.
        manual: bool,
        /// Who asked (empty: the Superintendent).
        by: String,
    },
    /// Restart it.
    Restart(Restart),
    /// Call off the countdown, or the restart planned.
    Cancel,
    /// Call off the restart planned for `reason`, as what it was for is done another way. One planned since for
    /// anything else stays, and a countdown already under way runs on: its players have been warned.
    CallOff {
        /// The reason it was planned with.
        reason: String,
    },
    /// Stop it with its console's `quit`, the program's own clean stop (it deletes the Workshop download it held).
    Quit {
        /// Why.
        reason: String,
        /// Who asked.
        by: String,
    },
    /// Restart its game over the console (`restart`, or `restart now`): the process stays. Answered once the
    /// console replies.
    RestartGame {
        /// `restart now` drops whoever is on; `restart` waits until nobody is.
        now: bool,
        /// Why.
        reason: String,
        /// Who asked.
        by: String,
    },
    /// Work that needs the server stopped, run before its next start (a newer one with the same key replaces it).
    AddJob {
        /// One job per key.
        key: String,
        /// What it is, as the Servers page shows it while it runs.
        label: String,
    },
    /// Take a job back before it runs.
    DropJob {
        /// Its key.
        key: String,
    },
    /// A line its players read now, from a part (a server about to update itself, say): said only with players on.
    Say {
        /// The line.
        text: String,
    },
}

/// Everything a manager hears. [`crate::Manager::step`] takes one at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// Time has passed (the fleet's tick, every second).
    Tick,
    /// Its settings changed.
    Config(crate::Config),
    /// Huragok is stopping everything, or closing.
    Mode(Mode),

    /// The process backend started it.
    Launched(Process),
    /// The process backend couldn't start it.
    LaunchFailed(String),
    /// Its process ended. `exit` is `None` when it can't be known (a process picked up, not Huragok's child);
    /// `lines` are its console's last lines (40 at most).
    Exited {
        /// How it ended.
        exit: Option<Exit>,
        /// Its last lines.
        lines: Vec<String>,
    },
    /// Its process, started by Huragok before its own restart, found running (by pid and start time).
    Found(Process),
    /// The clean stop couldn't be sent at all: it's ended at once.
    StopNotSent,

    /// Its console, as the console client sees it.
    Console(Console),
    /// Its status.json was read: written `age` ago. (0.10.9 writes it about once a minute.)
    Status {
        /// How old it was when read.
        age: Duration,
    },
    /// How many players are on, as read since the console connected.
    Players(u32),
    /// Its game changed phase.
    Game(Game),
    /// The program restarted its game by itself after a crash: the game being played is over.
    GameCrashed,
    /// What's listening on its ports.
    Ports(Ports),
    /// What its supervision.json says.
    Supervision(Supervision),
    /// What it lacks before it can start (its game files, say), or `None` once it has it all.
    Lacks(Option<String>),
    /// A short note on its line on the Servers page, from a part (`None` takes it away). One starting with `!`
    /// comes first.
    Flag {
        /// Who set it.
        who: String,
        /// The note.
        text: Option<String>,
    },

    /// The console's answer to a [`Command`]: what it said, or why it failed (refused, or never sent).
    RconDone {
        /// The call.
        call: Call,
        /// What it said, or the error.
        result: Result<String, String>,
    },
    /// A [`Command`] was sent and no reply came (in time, or before the link dropped): it may have run, and it's
    /// never sent again (P4). Taken as a failure, except by the save before a restart, which then listens for the
    /// server to say it saved ([`Input::Saved`]).
    RconNoReply {
        /// The call.
        call: Call,
        /// Why, in words.
        why: String,
    },
    /// The server said it saved its game (its `saved` event, kind `state`), whoever asked.
    Saved,
    /// Whether its program has `state save` (Project Reclaimer 0.10.3 and later; unknown counts as yes). Without it a
    /// restart isn't preceded by a save.
    Saves(bool),
    /// Its `restore_state`, as its console's `state` says it: whether its next start carries on from the game saved
    /// before a stop or a restart (only said in the log; Huragok never writes it, D41).
    Restores(bool),
    /// `dedicated check`'s answer to [`Effect::Check`]: passed, or what it found wrong (or why it couldn't run).
    Checked {
        /// The call.
        call: Call,
        /// Passed, with anything its reader left out to say (the server's own ports, which 0.10.15's check names in use
        /// while it runs), or the problems.
        result: Result<String, String>,
    },
    /// A job finished: what it did (for the log), or what went wrong.
    JobDone {
        /// Its key.
        key: String,
        /// What it said, or the error.
        result: Result<String, String>,
    },

    /// A person or a part asks.
    Request {
        /// Given back with the answer.
        id: RequestId,
        /// What's asked.
        request: Request,
    },
}

// ---- what comes out ------------------------------------------------------------------------------------------------

/// A command for the server's console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// `say`: a line every player reads.
    Say(String),
    /// `restart` or `restart now`: its game restarts, its process stays.
    RestartGame {
        /// `restart now`.
        now: bool,
        /// Who it's for.
        by: String,
    },
    /// `quit`: the program's own clean stop.
    Quit {
        /// Who it's for.
        by: String,
    },
    /// `state save`: the game in progress written to disk, answered once it's there (Project Reclaimer 0.10.3+), so a
    /// server with `restore_state` on carries on from it after a restart (D41).
    SaveState {
        /// Who it's for.
        by: String,
    },
}

impl Command {
    /// The line as it's typed.
    pub fn line(&self) -> String {
        match self {
            Command::Say(text) => format!("say {text}"),
            Command::RestartGame { now: true, .. } => "restart now".into(),
            Command::RestartGame { now: false, .. } => "restart".into(),
            Command::Quit { .. } => "quit".into(),
            Command::SaveState { .. } => "state save".into(),
        }
    }
}

/// How much a log line matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Detail.
    Debug,
    /// What happened.
    Info,
    /// Something to look at.
    Warning,
    /// Something went wrong.
    Error,
}

/// What a server's history says happened (the events table's `kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// Started.
    Start,
    /// Restarted, or a restart skipped.
    Restart,
    /// Stopped, or couldn't be.
    Stop,
    /// Crashed.
    Crash,
    /// Stopped trying.
    Faulted,
}

impl History {
    /// The word stored.
    pub const fn word(self) -> &'static str {
        match self {
            History::Start => "start",
            History::Restart => "restart",
            History::Stop => "stop",
            History::Crash => "crash",
            History::Faulted => "faulted",
        }
    }
}

/// What the rest of Huragok hears (the Discord bot, the watchdog, the GUI). The log line for it, if any, is a
/// separate [`Effect::Log`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Its process started.
    Starting {
        /// Its number.
        pid: u32,
    },
    /// Up and answering, after a start.
    Ready {
        /// Its process.
        pid: Option<u32>,
    },
    /// Up and answering, after a restart.
    Restarted {
        /// Why it was restarted.
        reason: String,
        /// Who restarted it.
        by: String,
    },
    /// Found running and picked up.
    Adopted {
        /// Its process.
        pid: u32,
    },
    /// Stopped, as asked (a crash is [`Event::Crashed`]).
    Stopped {
        /// Who stopped it.
        by: String,
        /// A person asked.
        manual: bool,
    },
    /// It exited on its own.
    Crashed {
        /// `"exited after 5m 00s (exit code 1)"`.
        why: String,
        /// How long it ran.
        uptime: Duration,
        /// How it ended, when known.
        exit: Option<Exit>,
    },
    /// A start failed.
    StartFailed {
        /// Why.
        why: String,
        /// Its console from that start on.
        lines: Vec<String>,
    },
    /// It stopped trying (it was `logs/faulted-<server>.txt`). The service adds the console's last lines.
    Faulted {
        /// Why.
        reason: String,
        /// Its next try.
        retry_at: Option<Timestamp>,
        /// Why, the next try and what to do, a line each.
        report: Vec<String>,
    },
    /// One more try after FAULTED.
    FaultRetry {
        /// Which try this is.
        attempt: u32,
        /// Why it was FAULTED.
        reason: String,
    },
    /// A countdown began.
    Countdown {
        /// Why.
        reason: String,
        /// A restart (not a stop).
        coming_back: bool,
        /// Its first warning (0: none, it goes now).
        seconds: u64,
        /// Who asked.
        by: String,
    },
    /// The restart's stop begins now.
    Restarting {
        /// Why.
        reason: String,
        /// Who asked.
        by: String,
    },
    /// A countdown was called off.
    CountdownCancelled {
        /// What it was for.
        reason: String,
    },
    /// A planned restart was called off.
    PlanCancelled {
        /// What it was for.
        reason: String,
    },
    /// A restart was planned.
    RestartPlanned {
        /// When.
        when: When,
        /// Why.
        reason: String,
        /// Who asked.
        by: String,
    },
    /// Its game was restarted over the console; the process stayed.
    GameRestarted {
        /// Why.
        reason: String,
        /// Who asked.
        by: String,
        /// `restart now`.
        now: bool,
    },
    /// Its game keeps crashing: the program's own supervisor has started it again this many times in a row.
    CrashLoop {
        /// How many.
        crashes: u32,
    },
    /// Its game runs again.
    CrashLoopOver,
    /// A restart didn't happen: `dedicated check` found its settings broken, or it can't be started again (its program
    /// isn't in its folder), so the running server was left as it is (P1: a broken file never takes a working server
    /// down). The Superintendent's alert.
    CheckFailed {
        /// What the restart was for.
        reason: String,
        /// Why, whole: "`dedicated check` found a problem in its dedicated.toml or what it names: …" with what the check
        /// said, or what's wrong when no check could run (a missing program, in `no_program`'s words).
        why: String,
        /// The server wasn't working, so it's stopped instead, and stays stopped until its settings are put right
        /// ([`crate::Restart::not_working`]); otherwise it's left running as it was.
        stopped: bool,
    },
    /// A restart or a stop went ahead without its game saved (D41: tried twice): the game in progress is lost.
    SaveLost {
        /// What the restart or the stop was for.
        reason: String,
        /// Why it couldn't be saved.
        why: String,
    },
    /// A restart planned after the game was called off because its console's link dropped (P3): restarting it once
    /// it's back would drop everyone a second time.
    PlanDropped {
        /// What it was for.
        reason: String,
    },
}

impl Event {
    /// The name the rest of Huragok knows it by (the Python version's bus names).
    pub const fn name(&self) -> &'static str {
        match self {
            Event::Starting { .. } => "server.starting",
            Event::Ready { .. } => "server.ready",
            Event::Restarted { .. } => "server.restarted",
            Event::Adopted { .. } => "server.adopted",
            Event::Stopped { .. } => "server.stopped",
            Event::Crashed { .. } => "server.crashed",
            Event::StartFailed { .. } => "server.start_failed",
            Event::Faulted { .. } => "server.faulted",
            Event::FaultRetry { .. } => "server.fault_retry",
            Event::Countdown { .. } => "server.countdown",
            Event::Restarting { .. } => "server.restarting",
            Event::CountdownCancelled { .. } => "server.countdown_cancelled",
            Event::PlanCancelled { .. } => "server.plan_cancelled",
            Event::RestartPlanned { .. } => "server.restart_planned",
            Event::GameRestarted { .. } => "server.worker_restarted",
            Event::CrashLoop { .. } => "server.crash_loop",
            Event::CrashLoopOver => "server.crash_loop_over",
            Event::CheckFailed { .. } => "server.check_failed",
            Event::SaveLost { .. } => "server.save_lost",
            Event::PlanDropped { .. } => "server.plan_dropped",
        }
    }
}

/// A request's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Done, or under way.
    pub ok: bool,
    /// What happened, in the host's words.
    pub message: String,
}

impl Answer {
    /// Done, or under way.
    pub fn yes(message: impl Into<String>) -> Answer {
        Answer { ok: true, message: message.into() }
    }

    /// Refused, or failed.
    pub fn no(message: impl Into<String>) -> Answer {
        Answer { ok: false, message: message.into() }
    }
}

/// What the caller must do, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start the server: one `dedicated run` process. Answer [`Input::Launched`] or [`Input::LaunchFailed`].
    Launch,
    /// Ask it to stop cleanly (Ctrl+Break on Windows, SIGINT to `dedicated` alone elsewhere). Its exit comes back as
    /// [`Input::Exited`]; [`Input::StopNotSent`] if it couldn't be asked. The machine times the rest.
    Stop,
    /// End its whole process tree.
    Kill,
    /// It has just started: the console client should look for it now, not at its next try.
    WakeConsole,
    /// Look at its ports and its supervision.json now: something is waiting on them.
    Look,
    /// Run `dedicated check` on its settings, as the program would read them to start: in its own folder, with its own
    /// `--config` file (never `--server <file>`, which runs that file as a real server), for this server alone. Answer
    /// [`Input::Checked`]. Asked before a running server is stopped for a restart (P1).
    Check {
        /// Its number.
        call: Call,
    },
    /// Send a command to its console. Answer [`Input::RconDone`] with the same call; a command is never sent
    /// twice.
    Rcon {
        /// Its number.
        call: Call,
        /// The command.
        command: Command,
    },
    /// Run this job now (the server is stopped). Answer [`Input::JobDone`].
    RunJob {
        /// Its key.
        key: String,
    },
    /// Give up on a job that's running: its answer no longer counts.
    CancelJob {
        /// Its key.
        key: String,
    },
    /// Write its `server_state` row: always the whole record, so a write that failed is made good by the next.
    Save(Record),
    /// A restart, for the `restarts` table: an automatic one, or a crash's start again ([`crate::MANY_RESTARTS`]).
    CountRestart {
        /// When.
        at: Timestamp,
        /// Why.
        why: String,
    },
    /// The automatic restart counted at `at` didn't happen (its countdown was cancelled).
    UncountRestart {
        /// When it was counted.
        at: Timestamp,
    },
    /// Tell the rest of Huragok.
    Event(Event),
    /// A line of its history (the events table, with its kind).
    Remember {
        /// What happened.
        kind: History,
        /// In words.
        text: String,
    },
    /// A log line, the Superintendent's, for this server.
    Log {
        /// How much it matters.
        level: Level,
        /// The line.
        text: String,
    },
    /// The answer to a request.
    Answer {
        /// The request's number.
        id: RequestId,
        /// The answer.
        answer: Answer,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_birth_reads_back_as_it_was_written_and_nothing_else_reads_as_one() {
        let boot = Birth::boot_id("3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71\n").expect("Linux's own line");
        let births = [Birth::Linux { boot, ticks: 4_215_377 }, Birth::Windows { created: 134_092_412_345_678_901 }, Birth::MacOs { seconds: 1_796_362_145 }];
        assert_eq!(births[0].to_string(), "linux:3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71:4215377");
        for birth in births {
            assert_eq!(Birth::parse(&birth.to_string()), Some(birth), "{birth}");
        }
        assert_eq!(Birth::boot_id("00000000-0000-0000-0000-000000000001"), Some(1));
        let small = Birth::Linux { boot: 1, ticks: 0 };
        assert_eq!(Birth::parse(&small.to_string()), Some(small), "leading zeros kept");
        for bad in ["", "linux", "linux:3f2c9a1e:5", "linux:3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71:", "windows:-5", "windows:+5", "macos:1.5", "bsd:5", "5"] {
            assert_eq!(Birth::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Birth::boot_id("3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d7g"), None, "not hex");
    }
}
