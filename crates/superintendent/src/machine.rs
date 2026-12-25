//! One server's manager: the state machine. See the crate's documentation for its phases and how it plugs in.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use jiff::Timestamp;

use crate::clock::{Mono, Now};
use crate::config::Config;
use crate::io::{
    Answer, Call, Command, Console, Effect, Event, Game, GamePhase, History, Input, Kept, Level, Mode, Ports, Process,
    Record, Request, RequestId, Restart, Supervision, When,
};
use crate::words::{Exit, callout, format_duration, known_cause, since_start, warning_text};

/// status.json written this recently means the server is there. Project Reclaimer 0.10.9 rewrites it when anything
/// changes and about once a minute otherwise (measured on the beta.2 tests, 25 November 2026), so a server is called
/// quiet only after 150 s of silence from its console and its file both (X1).
pub const FRESH: Duration = Duration::from_secs(150);
/// The daily restart fires only within this long after its time: opened at noon, Huragok doesn't decide it missed
/// 04:00 and restart everything.
pub const DAILY_WINDOW: Duration = Duration::from_secs(1800);
/// A daily restart is skipped for a run younger than this: it was refreshed already (an update, the watchdog, a crash,
/// a person), and a restart now would only take its players off again (decided 2 Nov 2026).
pub const DAILY_FRESH: Duration = Duration::from_secs(6 * 3600);
/// This many restarts in an hour are an alert: something may be restarting it again and again. Its crashes count
/// (started again from here, or its game by the program), and Huragok's own automatic restarts; a person's don't
/// (decided 22 December 2026). The watchdog's restart-loop alert raises it, said once; it keeps trying
/// (F1; until 0.6.0 a budget FAULTED it, taking players off a working server).
pub const MANY_RESTARTS: usize = 6;
/// A job before a start gets this long; then the server starts anyway.
pub const JOB_LIMIT: Duration = Duration::from_secs(1200);
/// After the console's `quit`, how long the process gets to end (it takes under a second) before the usual stop.
pub const QUIT_WAIT: Duration = Duration::from_secs(10);
/// A stop waits at most this long for its last chat line to go through: on a Mac the stop is instant, and the line
/// was lost every time with players on (29 Nov 2026).
pub const ANNOUNCE_WAIT: Duration = Duration::from_secs(3);
/// After ending its process tree, how long before the process is called unstoppable.
pub const KILL_WAIT: Duration = Duration::from_secs(10);
/// A start that never answered gets this long to stop cleanly before it's ended.
pub const FAILED_START_STOP: Duration = Duration::from_secs(5);
/// Crashes in a row (its supervision.json) that make a warning.
pub const CRASH_LOOP: u32 = 3;
/// How long `dedicated check` gets before a restart (P1); one that hasn't answered by then counts as failed, and the
/// running server is left as it is. 0.10.12's took 24 s on a good file here (it reads every mod in its content and
/// game folders) and a moment to refuse a bad one (3 December 2026).
pub const CHECK_WAIT: Duration = Duration::from_secs(120);
/// How long `state save` gets to say the game is on disk before a restart (P2, ONI RCON's value: long enough for a big
/// game). The console client waits this long for its reply.
pub const SAVE_WAIT: Duration = Duration::from_secs(30);
/// A save that failed is tried once more this long after (P2); one that got no reply isn't asked again (it may have
/// run, P4), but its `saved` is listened for this long more. Then the restart goes ahead, its game lost.
pub const SAVE_RETRY: Duration = Duration::from_secs(30);
/// Phases a server reports while a game is under way: a restart after the game isn't due in them (P3, ONI RCON's
/// list, `design/oni-rcon/05`; 0.10.12 says `playing`, the rest are other projects' or games of several rounds).
pub const MID_GAME: [&str; 5] = ["playing", "round_over", "between_rounds", "in_game", "ingame"];

/// A restart now's answer while `dedicated check` runs (P1), to whoever doesn't wait for the check (Discord's
/// `/restart`, an update's restart, the watchdog's): the check answers after it, so the answer says what comes first
/// and what a problem does, never just "restarting now" (the switch's rehearsal, 2026-12-23). A restart asked over the
/// local connection (the command, the window, the console) waits for the check instead and is answered with its
/// outcome ([`Restart::answer_once_checked`], [`CHECK_PASSED`]; decided 24 December 2026).
pub const RESTARTING_ONCE_CHECKED: &str =
    "restarting now, once `dedicated check` finds nothing wrong in its settings (if it does, it's left running and its row says why)";
/// The answer to a restart now that waited for its check ([`Restart::answer_once_checked`]), once the check passed:
/// the restart is under way (its save, its stop, its start). A refusal or a check out of time is answered by what
/// happened instead, as the row and the log say it.
pub const CHECK_PASSED: &str = "`dedicated check` found nothing wrong in its settings: restarting now";

const HOUR: Duration = Duration::from_secs(3600);
const NOTES_KEPT: usize = 200;
const CALLS_KEPT: usize = 64;
pub(crate) const NOT_CONNECTED_SHOWN: Duration = Duration::from_secs(30);

/// Where a server is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Not running (and maybe waiting to start: see [`Manager::waiting`]).
    Idle,
    /// The start has been sent; the process isn't confirmed yet.
    Launch,
    /// Stopped, running the jobs that need it stopped, then it starts.
    Preparing,
    /// Started, waiting for its console to answer.
    Booting,
    /// Up.
    Running,
    /// Warning players before a stop or a restart.
    Countdown,
    /// The stop has begun; waiting for the process to go.
    Stopping,
    /// It died; trying again at a set time.
    Backoff,
    /// Stopped trying for now: one more try after a cool-down, or a person's start.
    Faulted,
    /// Running, but not started from here: watched and moderated, never stopped, started or killed.
    External,
}

impl Phase {
    /// The phase's word, as answers name it: `"it isn't running (idle)"`.
    pub const fn word(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Launch => "launch",
            Phase::Preparing => "preparing",
            Phase::Booting => "booting",
            Phase::Running => "running",
            Phase::Countdown => "countdown",
            Phase::Stopping => "stopping",
            Phase::Backoff => "backoff",
            Phase::Faulted => "faulted",
            Phase::External => "external",
        }
    }

    /// Up: running, counting down, or running and started some other way.
    pub const fn is_up(self) -> bool {
        matches!(self, Phase::Running | Phase::Countdown | Phase::External)
    }

    /// Mid-flight: nothing else is started meanwhile.
    pub const fn is_busy(self) -> bool {
        matches!(self, Phase::Launch | Phase::Preparing | Phase::Booting | Phase::Countdown | Phase::Stopping)
    }

    /// Not running (one in backoff tries again by itself).
    pub const fn is_down(self) -> bool {
        matches!(self, Phase::Idle | Phase::Faulted | Phase::Backoff)
    }

    /// Where `stop everything` is done with a server.
    pub const fn is_settled(self) -> bool {
        matches!(self, Phase::Idle | Phase::Faulted | Phase::External)
    }
}

impl From<Phase> for lore::Phase {
    fn from(phase: Phase) -> lore::Phase {
        match phase {
            Phase::Idle => lore::Phase::Idle,
            Phase::Launch => lore::Phase::Launch,
            Phase::Preparing => lore::Phase::Preparing,
            Phase::Booting => lore::Phase::Booting,
            Phase::Running => lore::Phase::Running,
            Phase::Countdown => lore::Phase::Countdown,
            Phase::Stopping => lore::Phase::Stopping,
            Phase::Backoff => lore::Phase::Backoff,
            Phase::Faulted => lore::Phase::Faulted,
            Phase::External => lore::Phase::External,
        }
    }
}

/// A countdown under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Countdown {
    /// Why (empty: a manual restart or stop).
    pub reason: String,
    /// It ends in a restart, not a stop.
    pub coming_back: bool,
    /// A person asked: not counted among the automatic restarts.
    pub manual: bool,
    /// Who asked.
    pub by: String,
    /// The warnings still to be said, in seconds before it ends, largest first.
    pub pending: Vec<u64>,
    /// When it ends; `None` when it goes at once.
    pub target: Option<Mono>,
    /// It's going now.
    pub go: bool,
    /// Players have been warned (so a cancel is said too).
    pub warned: bool,
    /// Since when nobody has been on.
    pub empty_since: Option<Mono>,
    /// It ends in its own console's `restart now`: a server started some other way.
    pub console: bool,
    /// It ends in its game alone restarting over its console, its process staying ([`crate::Restart::game`]).
    pub game: bool,
    /// It's for a server that isn't working ([`crate::Restart::not_working`]).
    pub not_working: bool,
    /// The automatic restart it counted as it began (`None`: a person's, or a stop's), taken back if it doesn't
    /// happen: that one, never another counted since (a crash's).
    pub counted: Option<Timestamp>,
}

impl Countdown {
    /// What it's for, as said: its reason, or "manual restart" / "manual stop".
    pub fn label(&self) -> String {
        if !self.reason.is_empty() {
            self.reason.clone()
        } else if self.coming_back {
            "manual restart".into()
        } else {
            "manual stop".into()
        }
    }
}

/// A restart waiting for the game to end, or for nobody to be on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// After the game, or when empty.
    pub when: When,
    /// Why.
    pub reason: String,
    /// Who asked.
    pub by: String,
    /// When it was asked for.
    pub requested: Timestamp,
    /// Seconds of notice once it's due; `None`: `after_game_seconds`.
    pub countdown: Option<u64>,
    /// When it was asked for, on the monotonic clock: how long it has waited.
    pub since: Mono,
    /// A person asked.
    pub manual: bool,
    /// Through its own console's `restart now`: a server started some other way.
    pub console: bool,
    /// Its game alone, over its console ([`crate::Restart::game`]).
    pub game: bool,
    /// Its players were told it's coming (so they're told if it's called off).
    pub told: bool,
    /// It's for a server that isn't working ([`crate::Restart::not_working`]).
    pub not_working: bool,
}

/// What a server waits for before it can start: shown as WAITING, never counted as a failed start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitKind {
    /// Its port is taken by something else.
    Port,
    /// It lacks something (its game files).
    Files,
}

/// Why a server waits to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// For what.
    pub kind: WaitKind,
    /// Why, in the host's words.
    pub why: String,
}

/// Work that needs the server stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// One job per key: a newer one replaces it.
    pub key: String,
    /// What the Servers page shows while it runs.
    pub label: String,
}

/// The save before a restart, under way (D41, P2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Save {
    /// The `state save` waiting for its reply (`None` between a failed try and the next).
    call: Option<Call>,
    /// Which try: 1, then 2.
    try_no: u8,
    /// Given up on at this time (no reply, no `saved`).
    until: Mono,
    /// A failed try is followed by the second at this time.
    retry_at: Option<Mono>,
}

/// Where a stop under way is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Before a restart's stop: `dedicated check` on its settings (P1); a failure leaves it running.
    Checking { call: Call, until: Mono },
    /// Before a restart's stop: its game saved (D41).
    Saving(Save),
    /// The start hasn't answered yet: it's stopped once it does.
    AwaitingLaunch,
    /// The last chat line is on its way (3 s at most).
    Announcing { call: Call, until: Mono },
    /// The console's `quit` was sent.
    Quitting { until: Mono },
    /// Asked to stop cleanly.
    Signalled { until: Mono },
    /// Ended by force.
    Killed { until: Mono },
}

/// Why a restart's check didn't let it go ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// `dedicated check` ran and found a problem.
    Found,
    /// It didn't finish within [`CHECK_WAIT`]: said as that, never as a problem in its settings.
    Late,
    /// No check could run: a start it can't make (its config's errors: its program isn't in its folder).
    CantStart,
}

/// A console call waiting for its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Say { text: String, announce: bool },
    RestartGame { id: Option<RequestId>, reason: String, by: String, now: bool },
    Quit,
    Save,
}

type GameKey = (Option<String>, Option<String>);

/// What a countdown is asked to be.
struct Ask {
    reason: String,
    coming_back: bool,
    manual: bool,
    by: String,
    immediate: bool,
    seconds: Option<u64>,
    steps: bool,
    console: bool,
    game: bool,
    not_working: bool,
}

/// One server's manager. Pure: it reads nothing and does nothing itself; [`Manager::step`] takes what happened and
/// returns what to do.
#[derive(Debug)]
pub struct Manager {
    config: Config,
    record: Record,
    restarts: Vec<Timestamp>,
    phase: Phase,
    phase_since: Mono,
    mode: Mode,
    now: Now,
    seq: u64,

    // What it sees.
    process: Option<Process>,
    adopted: bool,
    run_start: Option<Mono>,
    launched_at: Mono,
    exited_seq: u64,
    /// When Huragok's own process for it last ended: a status.json written before then was its own.
    exited_at: Option<Mono>,
    asked_to_look: bool,
    last_exit: Option<Exit>,
    last_lines: Vec<String>,
    console: Console,
    console_heard: Option<Mono>,
    players: Option<u32>,
    game: Option<Game>,
    playing: Option<GameKey>,
    status_at: Option<Mono>,
    status_seq: u64,
    ports: Option<(Ports, u64)>,
    supervision: Option<(Supervision, u64)>,
    lacks: Option<String>,
    crash_loop: Option<u32>,
    /// Its game crashed since a game last started: the new run's first lobby isn't the end of the game a restart
    /// waits for (audit 2026-11, 8.3).
    game_crashed: bool,
    /// Its program has `state save` (0.10.3+), as far as its version says.
    saves: bool,
    /// Its `restore_state`, as its console's `state` said it (`None` until it has): whether its next start carries
    /// on from the game saved before a stop or a restart.
    restores: Option<bool>,

    // What's going on.
    countdown: Option<Countdown>,
    planned: Option<Plan>,
    coming_back: bool,
    stop_label: String,
    stop_by: String,
    stop_manual: bool,
    /// The automatic restart the stop under way's countdown counted ([`Countdown::counted`]).
    stop_counted: Option<Timestamp>,
    /// The restart's countdown warned players (so a restart that doesn't happen is said to them).
    stop_warned: bool,
    /// The stop under way is a restart of a server that isn't working ([`crate::Restart::not_working`]).
    stop_not_working: bool,
    failing: bool,
    stage: Option<Stage>,
    /// Requests waiting for the restart's `dedicated check` to be over ([`Restart::answer_once_checked`]): each is
    /// answered with its outcome, never before, and never left waiting once the check is over.
    check_asked: Vec<RequestId>,
    backoff_until: Mono,
    retry_due: Option<Mono>,
    cause_said: String,
    stop_failed: Option<String>,
    waiting: Option<Waiting>,
    jobs: Vec<Job>,
    preparing: Vec<Job>,
    job_due: Mono,
    calls: BTreeMap<u64, Pending>,
    next_call: u64,
    flags: Vec<(String, String)>,
    notes: HashMap<String, Mono>,
    out: Vec<Effect>,
}

impl Manager {
    /// A manager for one server, booted: what makes a reboot come back by itself. A FAULTED server stays FAULTED,
    /// with its next try and its cool-downs as they were (reset by Huragok's own restart, an autostart server was
    /// tried at once and one that doesn't autostart lost its try: decided 2 Nov 2026). An autostart server is
    /// wanted running; any other is wanted as it is (running if its process was picked up).
    pub fn new(config: Config, kept: Kept, now: &Now) -> (Manager, Vec<Effect>) {
        let Kept { record, restarts, process } = kept;
        let mut manager = Manager {
            config,
            record,
            restarts: restarts.into_iter().filter(|at| now.since(*at) < HOUR).collect(),
            phase: Phase::Idle,
            phase_since: now.mono,
            mode: Mode::Normal,
            now: now.clone(),
            seq: 0,
            process,
            adopted: false,
            run_start: None,
            launched_at: now.mono,
            exited_seq: 0,
            exited_at: None,
            asked_to_look: false,
            last_exit: None,
            last_lines: Vec::new(),
            console: Console::Disconnected,
            console_heard: None,
            players: None,
            game: None,
            playing: None,
            status_at: None,
            status_seq: 0,
            ports: None,
            supervision: None,
            lacks: None,
            crash_loop: None,
            game_crashed: false,
            saves: true,
            restores: None,
            countdown: None,
            planned: None,
            coming_back: false,
            stop_label: String::new(),
            stop_by: String::new(),
            stop_manual: false,
            stop_counted: None,
            stop_warned: false,
            stop_not_working: false,
            failing: false,
            stage: None,
            check_asked: Vec::new(),
            backoff_until: now.mono,
            retry_due: None,
            cause_said: String::new(),
            stop_failed: None,
            waiting: None,
            jobs: Vec::new(),
            preparing: Vec::new(),
            job_due: now.mono,
            calls: BTreeMap::new(),
            next_call: 0,
            flags: Vec::new(),
            notes: HashMap::new(),
            out: Vec::new(),
        };
        manager.boot();
        let effects = std::mem::take(&mut manager.out);
        (manager, effects)
    }

    fn boot(&mut self) {
        let alive = self.alive();
        let record = &mut self.record;
        if record.faulted && record.wanted {
            // FAULTED, and its next try, as they were
        } else if self.config.autostart {
            record.wanted = true;
            record.faulted = false;
            record.fault_reason = None;
            record.fail_count = 0;
            record.retry_at = None;
            record.retries = 0;
        } else {
            record.wanted = alive;
        }
        // The try is kept as a time on the wall clock; from here on it's waited for on the monotonic one.
        self.retry_due = match self.record.retry_at {
            Some(at) if self.record.faulted => Some(self.now.mono + self.now.until(at)),
            _ => None,
        };
        self.save();
    }

    /// One thing happened: what to do about it. Every wait is measured on `now.mono`; `now.wall` and `now.zone` are
    /// for what's stored and times of day.
    pub fn step(&mut self, input: Input, now: &Now) -> Vec<Effect> {
        self.now = now.clone();
        self.seq += 1;
        if self.console == Console::Connected {
            self.console_heard = Some(now.mono);
        }
        self.take(input);
        if self.mode != Mode::Closing {
            // As many looks as it takes to settle at this moment (the Python version ticked three times a cycle)
            for _ in 0..8 {
                let before = self.phase;
                self.advance();
                if self.phase == before {
                    break;
                }
            }
            // A restart's check over without an outcome of its own (its process ended meanwhile): whoever waits for it
            // is told where it stands, never left waiting
            if !self.check_asked.is_empty() && !matches!(self.stage, Some(Stage::Checking { .. })) {
                let said = format!("its restart's `dedicated check` didn't get to finish: it's in its {} phase now", self.phase.word());
                self.answer_check_asked(&Answer::no(said));
            }
        }
        std::mem::take(&mut self.out)
    }

    // ---- what it hears ---------------------------------------------------------------------------------------------

    fn take(&mut self, input: Input) {
        match input {
            Input::Tick => {}
            Input::Config(config) => self.config = config,
            Input::Mode(mode) => self.mode = mode,
            Input::Launched(process) => self.launched(process),
            Input::LaunchFailed(why) => self.launch_failed(why),
            Input::Exited { exit, lines } => {
                self.process = None;
                self.last_exit = exit;
                self.last_lines = since_start(lines);
                // What was seen of its ports and its supervision.json before now may have been its own process
                self.exited_seq = self.seq;
                self.exited_at = Some(self.now.mono);
                self.asked_to_look = false;
            }
            Input::Found(process) => {
                if self.process.is_none() {
                    self.process = Some(process);
                }
            }
            Input::StopNotSent => {
                if matches!(self.stage, Some(Stage::Signalled { .. })) {
                    self.kill();
                }
            }
            Input::Console(console) => {
                let dropped = self.console == Console::Connected && console != Console::Connected;
                if console != self.console {
                    self.players = None; // nothing says who's on until its first `players` reply
                }
                if console == Console::Connected {
                    self.console_heard = Some(self.now.mono);
                }
                self.console = console;
                if dropped {
                    self.link_dropped();
                }
            }
            Input::Status { age } => {
                self.status_at = Some(self.now.mono - age);
                self.status_seq = self.seq;
            }
            Input::Players(count) => {
                self.players = Some(count);
                if count == 0 {
                    self.nobody_on();
                }
            }
            Input::Game(game) => self.on_game(game),
            Input::GameCrashed => {
                // The game being played is over, so the next run's first lobby isn't its end. A restart planned for
                // after the game, and its jobs, wait for the next game's end: the program's own restart ran none of
                // them (audit 2026-11, 8.3).
                self.playing = None;
                self.game_crashed = true;
                if self.phase.is_up() {
                    // The program starts its game again: a restart, for the alert (decided 22 December 2026)
                    self.count_restart("its game crashed; the program started it again".into());
                }
            }
            Input::Ports(ports) => self.ports = Some((ports, self.seq)),
            Input::Supervision(supervision) => {
                self.crash_loops(supervision.crashes_in_row);
                self.supervision = Some((supervision, self.seq));
            }
            Input::Lacks(lacks) => {
                if lacks.is_none() && self.waiting_for(WaitKind::Files) && self.record.fail_count > 0 {
                    // The starts that failed for want of it don't count against it
                    self.record.fail_count = 0;
                    self.save();
                }
                self.lacks = lacks;
            }
            Input::Flag { who, text } => self.set_flag(&who, text),
            Input::RconDone { call, result } => self.rcon_done(call, result),
            Input::RconNoReply { call, why } => {
                if matches!(self.calls.get(&call.0), Some(Pending::Save)) {
                    self.calls.remove(&call.0);
                    self.save_no_reply(call, why);
                } else {
                    self.rcon_done(call, Err(why));
                }
            }
            Input::Saved => self.save_heard(),
            Input::Saves(saves) => self.saves = saves,
            Input::Restores(restores) => self.restores = Some(restores),
            Input::Checked { call, result } => self.checked(call, result),
            Input::JobDone { key, result } => self.job_done(&key, result),
            Input::Request { id, request } => self.request(id, request),
        }
    }

    fn on_game(&mut self, game: Game) {
        let key = (game.map.clone(), game.mode.clone());
        let phase = game.phase.clone();
        self.game = Some(game);
        if phase == GamePhase::Playing {
            self.playing = Some(key);
            self.game_crashed = false;
            return;
        }
        // The server can send `finished` for the next game before it starts (0.9.18), which mustn't count: only the
        // game that was being played ends it. An ODST server (0.9.19) goes from its game straight back to a lobby.
        let ended = (phase == GamePhase::Finished && self.playing.as_ref() == Some(&key))
            || (phase == GamePhase::NoGame && self.playing.is_some());
        if ended {
            self.playing = None;
        }
        if self.planned.as_ref().is_some_and(|p| p.when == When::AfterGame)
            && self.phase == self.plan_phase()
            && self.between_games()
        {
            self.trigger_plan();
        }
    }

    /// The phase rule (P3, ONI RCON's, `design/oni-rcon/05`): a restart after the game is due once the phase it reports
    /// isn't a game under way (`no_game`, `finished`, a lobby, a ballot…). A phase not reported (none yet, or empty,
    /// `unknown`, `none`) isn't due: it waits for the server to empty. Huragok's own two findings stand inside it: a
    /// `finished` for another game than the one being played doesn't end it (0.9.18), and after its game crashed the
    /// new run's first lobby isn't the end it waits for (audit 2026-11, 8.3).
    fn between_games(&self) -> bool {
        let Some(game) = self.game.as_ref() else {
            return false;
        };
        match &game.phase {
            GamePhase::Playing => false,
            GamePhase::Finished => {
                !self.game_crashed && self.playing.as_ref().is_none_or(|key| *key == (game.map.clone(), game.mode.clone()))
            }
            GamePhase::NoGame => !self.game_crashed,
            GamePhase::Other(word) => {
                let word = word.trim().to_lowercase();
                let unreported = word.is_empty() || word == "unknown" || word == "none";
                !unreported && !MID_GAME.contains(&word.as_str()) && !self.game_crashed
            }
        }
    }

    /// Its console's link dropped (it was signed in, and isn't now): a restart waiting for the end of its game is
    /// called off (P3), as restarting it once it's back would drop everyone a second time; a save under way is given
    /// up on.
    fn link_dropped(&mut self) {
        if let Some(plan) = self.planned.take_if(|plan| plan.when == When::AfterGame) {
            let reason = if plan.reason.is_empty() { "no reason given".to_string() } else { plan.reason.clone() };
            self.log(
                Level::Warning,
                format!(
                    "the restart planned after this game ({reason}) is called off: its console's link dropped, and \
                     restarting it once it's back would drop everyone a second time. Ask again if it's still wanted"
                ),
            );
            self.remember(History::Restart, format!("{reason}: called off, its console's link dropped"));
            self.emit(Event::PlanDropped { reason: plan.reason });
        }
        if let Some(Stage::Saving(save)) = self.stage {
            if let Some(call) = save.call {
                self.calls.remove(&call.0);
            }
            self.save_lost("its console's link dropped during the save".into());
        }
    }

    fn nobody_on(&mut self) {
        if self.planned.is_some() && self.phase == self.plan_phase() {
            self.trigger_plan();
        }
    }

    fn crash_loops(&mut self, crashes: u32) {
        if crashes >= CRASH_LOOP {
            if self.crash_loop != Some(crashes) {
                self.crash_loop = Some(crashes);
                self.log(
                    Level::Warning,
                    format!(
                        "its game crashed {crashes} times in a row (its supervision.json); the program keeps starting \
                         it again"
                    ),
                );
                self.emit(Event::CrashLoop { crashes });
            }
        } else if self.crash_loop.take().is_some() {
            self.log(Level::Info, "its game runs again: no more crashes in a row");
            self.emit(Event::CrashLoopOver);
        }
    }

    // ---- the steps -------------------------------------------------------------------------------------------------

    fn advance(&mut self) {
        match self.phase {
            Phase::Idle => self.step_idle(),
            Phase::Launch => {} // the launcher answers
            Phase::Preparing => self.step_preparing(),
            Phase::Booting => self.step_booting(),
            Phase::Running => self.step_running(),
            Phase::Countdown => self.step_countdown(),
            Phase::Stopping => self.step_stopping(),
            Phase::Backoff => self.step_backoff(),
            Phase::Faulted => {
                if self.alive() {
                    self.adopt();
                } else {
                    self.step_faulted();
                }
            }
            Phase::External => self.step_external(),
        }
    }

    fn step_idle(&mut self) {
        if self.alive() {
            self.adopt();
            return;
        }
        if self.record.faulted && self.record.wanted {
            let when = self.retry_text().map(|text| format!(": it tries again {text}")).unwrap_or_default();
            self.log(Level::Info, format!("still FAULTED from before Huragok started{when}"));
            self.set_phase(Phase::Faulted); // its try comes when it was due
            return;
        }
        if self.record.wanted && self.config.errors.is_empty() && self.mode == Mode::Normal {
            self.start_launch();
        } else {
            self.look_before_start(); // not starting, but one started some other way is still noticed
        }
    }

    /// The one way to a start: what's on this PC first (never onto a taken port, never beside its own supervisor),
    /// then what it lacks, then the jobs that need it stopped, then the start itself.
    fn start_launch(&mut self) {
        if !self.still_wanted() {
            return;
        }
        if self.mode != Mode::Normal {
            self.set_phase(Phase::Idle); // everything is being stopped: nothing starts meanwhile
            return;
        }
        if self.alive() {
            self.adopt(); // its process runs already: never a second one
            return;
        }
        if !self.look_before_start() {
            return;
        }
        if let Some(why) = self.lacks.clone() {
            self.wait(WaitKind::Files, why);
            return;
        }
        if self.waiting_for(WaitKind::Files) {
            self.stop_waiting("it has what it needs");
        }
        if !self.jobs.is_empty() {
            // The jobs waiting now run, then it starts whatever they do: a job added while they run (one re-adding
            // itself after failing) waits for the next start instead of keeping it stopped for good.
            self.preparing = std::mem::take(&mut self.jobs);
            self.set_phase(Phase::Preparing);
            self.next_job();
            return;
        }
        self.launch();
    }

    /// Whether the server is free to start, as far as this PC shows; otherwise it's external now, or waiting.
    fn look_before_start(&mut self) -> bool {
        // Only what was seen after its own process last ended counts: before, its own process held the port.
        let ports = self.ports.filter(|(_, seq)| *seq > self.exited_seq).map(|(ports, _)| ports);
        let supervision = self.supervision.filter(|(_, seq)| *seq > self.exited_seq).map(|(s, _)| s);
        let (Some(ports), Some(supervision)) = (ports, supervision) else {
            // Not known yet: with no proof either way it waits, and never starts onto a port that may be taken (X3)
            if !self.asked_to_look {
                self.asked_to_look = true;
                self.out.push(Effect::Look);
            }
            self.set_phase(Phase::Idle);
            return false;
        };
        let ours = self.process.map(|p| p.pid);
        if let Some(pid) = supervision.supervisor.filter(|pid| Some(*pid) != ours) {
            // Its own supervisor runs, started some other way: a second one beside it crash-loops and wipes the
            // server's status.json and log (S4). Watched and moderated instead.
            self.go_external();
            self.log(
                Level::Warning,
                format!(
                    "already running under its own supervisor (process {pid}, from its supervision.json), started \
                     some other way. Watching and moderating it; stop it and start it from here to let the \
                     Superintendent restart it"
                ),
            );
            return false;
        }
        let status_ours = self.status_is_ours();
        let (game_port, rcon_port, file) =
            (self.config.game_port, self.config.rcon_port, self.config.config_file.clone());
        // The game port only for a server meant to start: the live servers' ports are in Windows' temporary range
        // (49152+), which any program borrows for a moment (23 Nov 2026)
        if !ports.rcon && self.record.wanted && ports.game && !status_ours {
            self.wait(
                WaitKind::Port,
                format!(
                    "its game port {game_port} is in use by something else on this PC: stop that, or change port = \
                     {game_port} in its [[server]] block in its {file} (change its port there)"
                ),
            );
            return false;
        }
        if ports.rcon && !status_ours {
            // Something answers on its port, but not a server writing this folder's status.json: another copy of it
            // running from another folder, or another program. Never watched as if it were this one.
            let rcon = if rcon_port != game_port { format!(", or its rcon_port = {rcon_port}") } else { String::new() };
            self.wait(
                WaitKind::Port,
                format!(
                    "its port {rcon_port} is in use by something that isn't this server (the copy it was made from, \
                     running from another folder?): stop that, or change port = {game_port} in its [[server]] block \
                     in its {file} (change its port there){rcon}"
                ),
            );
            return false;
        }
        if ports.rcon {
            self.go_external();
            self.log(
                Level::Warning,
                format!(
                    "already running, started some other way (something answers on RCON port {rcon_port}). Watching \
                     and moderating it; stop it and start it from here to let the Superintendent restart it"
                ),
            );
            return false;
        }
        if self.waiting_for(WaitKind::Port) {
            self.stop_waiting("its port is free");
        }
        true
    }

    fn still_wanted(&mut self) -> bool {
        if !self.record.wanted {
            self.set_phase(Phase::Idle);
            return false;
        }
        if !self.config.errors.is_empty() {
            let errors = self.config.errors.join("; ");
            self.note(format!("not starting: {errors}"), HOUR, Level::Warning);
            self.set_phase(Phase::Idle);
            return false;
        }
        true
    }

    fn launch(&mut self) {
        self.run_ended("is starting again");
        self.record.last_start = Some(self.now.wall);
        self.save();
        self.players = None;
        self.last_exit = None;
        self.last_lines.clear();
        self.adopted = false;
        self.launched_at = self.now.mono;
        self.run_start = Some(self.now.mono);
        self.out.push(Effect::Launch);
        self.set_phase(Phase::Launch);
        let ready = format_duration(secs(self.config.restarts.ready_seconds));
        self.log(Level::Info, format!("starting; allowing {ready} for it to answer"));
    }

    fn launched(&mut self, process: Process) {
        self.process = Some(process);
        match (self.phase, self.stage) {
            (Phase::Launch, _) => {
                self.set_phase(Phase::Booting);
                self.out.push(Effect::WakeConsole);
                self.emit(Event::Starting { pid: process.pid });
            }
            (Phase::Stopping, Some(Stage::AwaitingLaunch)) => self.signal_stop(),
            _ => {} // a late answer: the process is known all the same
        }
    }

    fn launch_failed(&mut self, why: String) {
        match (self.phase, self.stage) {
            (Phase::Launch, _) => self.fail(format!("could not start: {why}"), false, false),
            (Phase::Stopping, Some(Stage::AwaitingLaunch)) => self.complete_stop(false),
            _ => self.log(Level::Warning, format!("a start answered late: it failed ({why})")),
        }
    }

    fn step_preparing(&mut self) {
        if self.now.mono < self.job_due || self.preparing.is_empty() {
            return;
        }
        let job = self.preparing.remove(0);
        self.log(
            Level::Error,
            format!("{} took longer than {}; starting it anyway", job.label, format_duration(JOB_LIMIT)),
        );
        self.out.push(Effect::CancelJob { key: job.key });
        self.next_job();
    }

    fn next_job(&mut self) {
        if let Some(job) = self.preparing.first().cloned() {
            self.log(Level::Info, format!("while it's stopped: {}", job.label));
            self.job_due = self.now.mono + JOB_LIMIT;
            self.out.push(Effect::RunJob { key: job.key });
            return;
        }
        // Always on to the start, never back to the jobs. Still nothing onto a taken port.
        if self.still_wanted() && self.look_before_start() {
            self.launch();
        }
    }

    fn job_done(&mut self, key: &str, result: Result<String, String>) {
        if self.phase != Phase::Preparing || self.preparing.first().is_none_or(|job| job.key != key) {
            return; // given up on, or called off: its answer doesn't count
        }
        let job = self.preparing.remove(0);
        match result {
            Ok(said) if !said.is_empty() => self.log(Level::Info, said),
            Ok(_) => {}
            // A job going wrong must never keep the server down
            Err(error) => self.log(Level::Error, format!("{} went wrong; starting it anyway: {error}", job.label)),
        }
        self.next_job();
    }

    fn step_booting(&mut self) {
        if !self.alive() {
            // Ended at once is how macOS stops a program it won't run (signal 9): the code says
            let how = self.last_exit.map(|exit| format!(" ({exit})")).unwrap_or_default();
            self.fail(format!("the server exited while it was starting{how}"), false, true);
            return;
        }
        if self.console_ready() {
            self.ready();
            return;
        }
        let ready = secs(self.config.restarts.ready_seconds);
        if self.now.mono.since(self.launched_at) > ready {
            self.fail(format!("the server never answered on RCON within {}", format_duration(ready)), true, true);
        }
    }

    /// Up: its console signed in, or refuses Huragok (up all the same), or, with no console, its status.json written
    /// by this run.
    fn console_ready(&self) -> bool {
        match self.console {
            Console::Connected | Console::Refused(_) => true,
            Console::Absent => self.status_at.is_some_and(|at| at >= self.launched_at) && self.status_fresh(),
            Console::Disconnected => false,
        }
    }

    fn ready(&mut self) {
        self.set_phase(Phase::Running);
        self.cause_said.clear(); // it started: a cause seen again is said again
        if self.run_start.is_none() {
            self.run_start = Some(self.now.mono);
        }
        let took = format_duration(self.now.mono.since(self.launched_at));
        match self.console.clone() {
            Console::Refused(why) => self.log(Level::Error, format!("up, but its console can't be used: {why}")),
            _ => self.log(Level::Info, format!("up and answering RCON after {took}")),
        }
        if self.coming_back {
            self.coming_back = false;
            self.emit(Event::Restarted { reason: self.stop_label.clone(), by: self.stop_by.clone() });
        } else {
            self.emit(Event::Ready { pid: self.process.map(|p| p.pid) });
        }
    }

    fn step_running(&mut self) {
        if !self.alive() {
            self.crashed();
            return;
        }
        let uptime = self.uptime().unwrap_or_default();
        let good_run = secs(self.config.restarts.good_run_seconds);
        if (self.record.fail_count > 0 || self.record.retries > 0) && uptime >= good_run {
            if self.record.retries > 0 {
                self.log(Level::Info, format!("back to normal after FAULTED: up {}", format_duration(uptime)));
            }
            self.record.fail_count = 0;
            self.record.retries = 0;
            self.save();
        }
        if self.planned.as_ref().is_some_and(|p| p.when == When::WhenEmpty) && self.empty() {
            self.trigger_plan();
            return;
        }
        if self.daily_due() {
            if self.run_start.is_some() && uptime < DAILY_FRESH {
                let up = format_duration(uptime);
                self.log(Level::Info, format!("daily restart skipped: it was restarted {up} ago"));
                self.remember(History::Restart, format!("daily restart skipped: up {up}, refreshed already"));
            } else if let Some(plan) = self.planned.as_ref().filter(|p| p.when == When::AfterGame) {
                let reason = if plan.reason.is_empty() { "no reason given".to_string() } else { plan.reason.clone() };
                self.log(
                    Level::Info,
                    format!("daily restart: the restart already planned for after this game does it ({reason})"),
                );
                self.remember(History::Restart, "daily restart: done by the restart planned for after this game");
            } else {
                // After the game, like an update's: a game in progress (a Forge session's save) is never cut for it
                // (decided 22 Nov 2026). Nobody on: at once. It takes over a restart planned for when nobody's on.
                let by = self.config.name.clone();
                self.plan(When::AfterGame, "daily restart".into(), by, None, false, None, false, false, false);
            }
        }
    }

    /// Today's slot, and yesterday's: a slot close to midnight (23:45) is still due a little after it. Each fires
    /// once, kept by its own date, and only inside its window. Compared as instants, not clock readings, so a slot in
    /// the hour the clocks skip still comes (X11).
    fn daily_due(&mut self) -> bool {
        let Some(time) = self.config.daily_restart else {
            return false;
        };
        let today = self.now.date();
        for day in [Some(today), today.yesterday().ok()].into_iter().flatten() {
            if self.record.daily_fired == Some(day) {
                continue;
            }
            let Some(at) = time.on(day, &self.now.zone) else {
                continue;
            };
            if at <= self.now.wall && self.now.wall < at + DAILY_WINDOW {
                self.record.daily_fired = Some(day);
                self.save();
                return true;
            }
        }
        false
    }

    fn step_countdown(&mut self) {
        let Some(countdown) = self.countdown.as_ref() else {
            self.set_phase(Phase::Running);
            return;
        };
        if !self.alive() && !countdown.console {
            // (one started some other way isn't ours to watch: its console says)
            self.log(Level::Warning, "the server exited on its own during the countdown");
            let countdown = self.countdown.take().expect("a countdown");
            self.coming_back = countdown.coming_back;
            self.stop_manual = countdown.manual;
            self.stop_counted = countdown.counted;
            self.complete_stop(true);
            return;
        }
        let (now, empty) = (self.now.mono, self.empty());
        let empty_for = secs(self.config.restarts.empty_seconds);
        let (mut line, mut everyone_left) = (None, false);
        let countdown = self.countdown.as_mut().expect("a countdown");
        if !countdown.go
            && let Some(target) = countdown.target
        {
            let remaining = target.as_millis() - now.as_millis();
            let due = countdown.pending.iter().copied().filter(|rung| remaining <= millis(*rung)).min();
            if let Some(fire) = due {
                // Several fall due at once: only the smallest is said
                countdown.pending.retain(|rung| *rung < fire);
                line = Some(warning_text(fire, &countdown.label(), countdown.coming_back));
                countdown.warned = true;
            }
            if remaining <= 0 {
                countdown.go = true;
            } else if empty {
                let since = *countdown.empty_since.get_or_insert(now);
                if now.since(since) >= empty_for {
                    countdown.go = true;
                    everyone_left = true;
                }
            } else {
                countdown.empty_since = None;
            }
        }
        let (go, coming_back) = (countdown.go, countdown.coming_back);
        if let Some(line) = line {
            self.say(line);
        }
        if everyone_left {
            let what = if coming_back { "restarting" } else { "stopping" };
            self.log(Level::Info, format!("everyone left during the countdown; {what} now"));
        }
        if go {
            self.begin_stop();
        }
    }

    fn step_stopping(&mut self) {
        if self.stage == Some(Stage::AwaitingLaunch) {
            return;
        }
        if !self.alive() {
            self.complete_stop(false);
            return;
        }
        let now = self.now.mono;
        match self.stage {
            // A stop asked meanwhile: the check is a restart's, so it isn't waited for; the save is a stop's too
            Some(Stage::Checking { .. }) if !self.coming_back => {
                self.stage = None;
                self.log(Level::Info, "a stop was asked during the check: it isn't waited for, as nothing starts");
                self.answer_check_asked(&Answer::no("not restarted: a stop was asked during its `dedicated check`, so it's stopping instead"));
                self.begin_save();
            }
            Some(Stage::Checking { until, .. }) if now >= until => {
                self.stage = None;
                self.check_failed(too_slow(), Refusal::Late);
            }
            Some(Stage::Checking { .. }) => {}
            Some(Stage::Saving(save)) => self.step_saving(save),
            _ => self.step_signals(now),
        }
    }

    fn step_signals(&mut self, now: Mono) {
        match self.stage {
            Some(Stage::Announcing { until, .. } | Stage::Quitting { until }) if now >= until => self.signal_stop(),
            Some(Stage::Signalled { until }) if now >= until => self.kill(),
            Some(Stage::Killed { until }) if now >= until => {
                let pid = self.process.map(|p| p.pid).unwrap_or_default();
                self.could_not_stop(format!(
                    "couldn't end process {pid}: it's still running after being told to stop and then ended"
                ));
            }
            None => self.signal_stop(),
            _ => {}
        }
    }

    fn step_backoff(&mut self) {
        if self.alive() {
            self.adopt();
            return;
        }
        if !self.record.wanted {
            self.set_phase(Phase::Idle);
            return;
        }
        if self.now.mono >= self.backoff_until && self.mode == Mode::Normal {
            self.start_launch();
        }
    }

    /// FAULTED is a pause: after its cool-down, one more try. A failure brings it straight back here with the next
    /// cool-down; a run that lasts `good_run_seconds` is back to normal.
    fn step_faulted(&mut self) {
        let Some(due) = self.retry_due else {
            return; // it waits for a person
        };
        if self.now.mono < due || !self.record.wanted || !self.config.errors.is_empty() {
            return; // stopped by a person since: it waits, as it is
        }
        if self.mode != Mode::Normal {
            return; // everything is being stopped: its try waits, or it'd be left running
        }
        self.record.retries += 1;
        self.record.retry_at = None;
        self.retry_due = None;
        let reason = self.record.fault_reason.take().unwrap_or_default();
        self.record.faulted = false;
        // One try, not a new ladder: a failure goes straight back to FAULTED (and waits the next cool-down)
        self.record.fail_count = self.config.restarts.max_failures.saturating_sub(1);
        let attempt = self.record.retries;
        self.remember(History::Start, format!("tried again after FAULTED (try {attempt}): {reason}"));
        self.save();
        self.log(Level::Warning, format!("trying again after FAULTED (try {attempt}): {reason}"));
        self.emit(Event::FaultRetry { attempt, reason });
        self.start_launch();
    }

    fn step_external(&mut self) {
        if self.alive() {
            self.adopt(); // its process is Huragok's own after all
            return;
        }
        // Its port still taken (or not known yet), or its own supervisor still running: it runs
        let port = self.ports.is_none_or(|(ports, _)| ports.rcon);
        if port || self.supervisor_elsewhere().is_some() {
            return;
        }
        self.log(Level::Info, "no longer running");
        if self.planned.as_ref().is_some_and(|p| p.console) {
            self.planned = None; // its console's restart: nothing to restart now
        }
        self.run_start = None;
        self.run_ended("stopped");
        self.set_phase(Phase::Idle);
    }

    // ---- helpers for the steps -------------------------------------------------------------------------------------

    fn go_external(&mut self) {
        self.set_phase(Phase::External);
        self.run_start = Some(self.now.mono);
        self.coming_back = false;
        self.failing = false;
        self.adopted = false;
    }

    /// Someone else started it, or Huragok before its own restart: taken on from here. Nothing about it changes.
    fn adopt(&mut self) {
        let Some(process) = self.process else {
            return;
        };
        self.run_start = Some(self.now.mono - self.now.since(process.started));
        self.adopted = true;
        self.record.wanted = true;
        self.record.faulted = false;
        self.record.fault_reason = None;
        self.retry_due = None;
        self.save();
        self.set_phase(Phase::Running);
        let up = format_duration(self.uptime().unwrap_or_default());
        self.log(Level::Info, format!("already running as process {} (up {up}); looking after it now", process.pid));
        self.emit(Event::Adopted { pid: process.pid });
    }

    /// A request can't wait for the next tick: a server up and not seen yet is seen now.
    fn notice(&mut self) {
        if matches!(self.phase, Phase::Idle | Phase::Backoff | Phase::Faulted) && self.alive() {
            self.adopt();
        }
    }

    fn crashed(&mut self) {
        let uptime = self.uptime().unwrap_or_default();
        let up = format_duration(uptime);
        let how = self.last_exit.map(|exit| format!(" ({exit})")).unwrap_or_default();
        let unknown = if self.last_exit.is_none() && self.adopted {
            " (its exit code can't be known: Huragok picked this run up after starting again, so didn't start it)"
        } else {
            ""
        };
        self.log(Level::Error, format!("the server exited on its own after {up}{how}{unknown}"));
        self.remember(History::Crash, format!("exited after {up}{how}"));
        self.emit(Event::Crashed { why: format!("exited after {up}{how}"), uptime, exit: self.last_exit });
        for line in tail(&self.last_lines, 4).to_vec() {
            self.log(Level::Error, format!("  | {line}"));
        }
        self.run_start = None;
        self.players = None;
        self.run_ended("exited");
        if !self.record.wanted {
            self.set_phase(Phase::Idle);
            return;
        }
        if uptime >= secs(self.config.restarts.good_run_seconds) {
            self.record.fail_count = 0;
            self.record.retries = 0;
        }
        self.register_failure();
        if self.phase != Phase::Faulted {
            // Started again from here: a restart, for the alert at MANY_RESTARTS (decided 22 December 2026)
            self.count_restart(format!("it exited on its own after {up}{how}"));
        }
    }

    /// One restart, for the `restarts` table and the restart-loop alert: Huragok's own automatic ones and every crash's
    /// start again (decided 22 December 2026: a server crashing every 15 minutes never alerted).
    fn count_restart(&mut self, why: String) -> Timestamp {
        let now = self.now.clone();
        self.restarts.retain(|at| now.since(*at) < HOUR);
        self.restarts.push(now.wall);
        self.out.push(Effect::CountRestart { at: now.wall, why });
        now.wall
    }

    /// A restart counted that didn't happen after all (a countdown cancelled, a restart its check refused): that one
    /// taken back, never the last counted, which may be a crash's counted during the countdown (the server side's
    /// fixer, December 2026).
    fn uncount_restart(&mut self, at: Option<Timestamp>) {
        let Some(at) = at else { return };
        if let Some(i) = self.restarts.iter().rposition(|counted| *counted == at) {
            self.restarts.remove(i);
        }
        self.out.push(Effect::UncountRestart { at });
    }

    fn fail(&mut self, why: String, kill: bool, show_output: bool) {
        self.log(Level::Error, why.clone());
        let lines = if show_output { self.last_lines.clone() } else { Vec::new() };
        for line in tail(&lines, 6) {
            self.log(Level::Error, format!("  | {line}"));
        }
        self.emit(Event::StartFailed { why, lines });
        self.run_ended("didn't start");
        if kill && self.alive() {
            self.log(Level::Warning, "ending the process: it never finished starting");
            self.failing = true;
            self.coming_back = false;
            self.set_phase(Phase::Stopping);
            self.signal_stop();
            return;
        }
        self.run_start = None;
        self.register_failure();
    }

    /// A run is over (or a new one is starting): what belonged to it goes with it. A restart planned for after its
    /// game has in effect happened (a daily restart, a crash, a stop), so it mustn't restart the next run; nor may that
    /// run's first lobby count as the old game ending. Jobs are kept: they run at the next start, whatever brings it.
    fn run_ended(&mut self, how: &str) {
        self.playing = None;
        self.stop_failed = None;
        self.drop_flag("stop");
        if let Some(plan) = self.planned.take() {
            let reason = if plan.reason.is_empty() { "no reason given".to_string() } else { plan.reason };
            self.log(
                Level::Info,
                format!("the restart planned {} ({reason}) is dropped: the server {how}", plan.when.words()),
            );
        }
    }

    /// Crashes back off, and several in a row mean stop trying rather than thrash all night. A cause the program names
    /// is said once, and is the fault's reason when it comes to that.
    fn register_failure(&mut self) {
        self.record.fail_count += 1;
        self.save();
        let cause = known_cause(&self.last_lines);
        if let Some(cause) = cause.as_ref().filter(|cause| **cause != self.cause_said) {
            self.log(Level::Error, format!("it won't start: {cause}"));
        }
        self.cause_said = cause.clone().unwrap_or_default();
        let (fails, limit) = (self.record.fail_count, self.config.restarts.max_failures);
        if fails >= limit {
            let why = match cause {
                Some(cause) => format!("{fails} starts in a row failed: {cause}."),
                None => format!("{fails} starts in a row failed or died soon after starting."),
            };
            self.enter_faulted(why);
            return;
        }
        let ladder = &self.config.restarts.backoff_seconds;
        let delay = match ladder.len() {
            0 => 5,
            len => ladder[(fails as usize).saturating_sub(1).min(len - 1)],
        };
        if delay > 0 {
            let wait = format_duration(secs(delay));
            self.log(Level::Warning, format!("trying again in {wait} (failure {fails} of {limit})"));
            self.backoff_until = self.now.mono + secs(delay);
            self.set_phase(Phase::Backoff);
        } else {
            self.log(Level::Warning, format!("trying again now (failure {fails} of {limit})"));
            self.start_launch();
        }
    }

    /// The cool-down before the next try after FAULTED (the last repeats); `None`: it waits for a person.
    fn retry_delay(&self, retries: u32) -> Option<Duration> {
        let minutes = &self.config.restarts.faulted_retry_minutes;
        let last = minutes.len().checked_sub(1)?;
        Some(secs(minutes[(retries as usize).min(last)] * 60))
    }

    /// When it tries again, as the log and the Servers page say it: `"at 03:41 (in 29m 00s)"`.
    fn retry_text(&self) -> Option<String> {
        let at = self.record.retry_at?;
        let left = self.retry_due.map_or_else(|| self.now.until(at), |due| due.since(self.now.mono));
        Some(format!("at {} (in {})", self.now.clock_text(at), format_duration(left)))
    }

    fn enter_faulted(&mut self, why: String) {
        let delay = self.retry_delay(self.record.retries);
        self.record.faulted = true;
        self.record.fault_reason = Some(why.clone());
        self.record.retry_at = delay.map(|delay| self.now.wall + delay);
        self.retry_due = delay.map(|delay| self.now.mono + delay);
        self.remember(History::Faulted, why.clone());
        self.save();
        let mut report = vec![format!("Why         {why}")];
        match self.retry_text() {
            Some(next) => {
                let then = self.retry_delay(self.record.retries + 1).unwrap_or_default();
                let good_run = secs(self.config.restarts.good_run_seconds);
                report.push(format!(
                    "Next try    {next}, then every {} until a run lasts {}",
                    format_duration(then),
                    format_duration(good_run)
                ));
                report.push("What to do  fix the cause if its last lines show one; starting it tries at once".into());
                self.log(Level::Error, format!("STOPPED TRYING FOR NOW - it tries once more {next}"));
            }
            None => {
                report.push("What to do  fix the cause, then start it again".into());
                self.log(
                    Level::Error,
                    "STOPPED - THE SERVER WILL NOT COME BACK ON ITS OWN ([restarts] faulted_retry_minutes = [])",
                );
            }
        }
        self.log(Level::Error, why.clone());
        self.log(
            Level::Error,
            "Details and the last lines of its output are in its history. Fix the cause if they show one; starting it \
             tries at once.",
        );
        self.emit(Event::Faulted { reason: why, retry_at: self.record.retry_at, report });
        self.set_phase(Phase::Faulted);
    }

    fn begin_countdown(&mut self, ask: Ask) {
        let mut usual: Vec<u64> = self.config.restarts.warn_seconds.iter().copied().filter(|s| *s > 0).collect();
        usual.sort_unstable_by(|a, b| b.cmp(a));
        usual.dedup();
        let mut rungs: Vec<u64> = match ask.seconds {
            None => usual,
            // A person's own length (!restartserver 7m): at its start, then the usual steps below it
            Some(seconds) if ask.steps => {
                std::iter::once(seconds).chain(usual.into_iter().filter(|s| *s < seconds)).collect()
            }
            // A length a part gives: at its start and 10 s before
            Some(seconds) => [seconds, 10].into_iter().filter(|s| *s > 0 && *s <= seconds).collect(),
        };
        rungs.sort_unstable_by(|a, b| b.cmp(a));
        rungs.dedup();
        let mut countdown = Countdown {
            reason: ask.reason,
            coming_back: ask.coming_back,
            manual: ask.manual,
            by: ask.by,
            pending: rungs.clone(),
            target: None,
            go: false,
            warned: false,
            empty_since: None,
            console: ask.console,
            game: ask.game,
            not_working: ask.not_working,
            counted: None,
        };
        let label = countdown.label();
        self.stop_failed = None; // a new try: a `stop everything` waits for this one
        self.drop_flag("stop");
        let verb = if countdown.coming_back { "restart" } else { "stop" };
        self.log(Level::Info, format!("{verb} requested: {label}"));
        let by = &countdown.by;
        let said = if !by.is_empty() && *by != self.config.name { format!("{label} (by {by})") } else { label.clone() };
        let kind = if countdown.coming_back { History::Restart } else { History::Stop };
        self.remember(kind, said);
        if countdown.coming_back && !countdown.manual {
            countdown.counted = Some(self.count_restart(label.clone()));
        }
        if ask.immediate || rungs.is_empty() {
            countdown.go = true;
        } else if self.empty() {
            // its players read since the console connected: not just not yet known
            self.log(Level::Info, "skipping the countdown: nobody is connected");
            countdown.go = true;
        } else {
            if !self.reachable() {
                self.log(
                    Level::Warning,
                    "the player count is unknown (RCON not connected), so running the full countdown to be safe",
                );
            }
            countdown.target = Some(self.now.mono + secs(rungs[0]));
        }
        let seconds = if countdown.go { 0 } else { rungs[0] };
        let by = countdown.by.clone();
        let event = Event::Countdown { reason: label, coming_back: countdown.coming_back, seconds, by };
        let go = countdown.go;
        self.countdown = Some(countdown);
        self.set_phase(Phase::Countdown);
        self.emit(event);
        if go {
            self.begin_stop(); // right away, not at the next tick
        }
    }

    fn begin_stop(&mut self) {
        let countdown = self.countdown.take();
        if let Some(countdown) = countdown.as_ref().filter(|c| c.console) {
            let countdown = countdown.clone();
            self.restart_by_console(countdown);
            return;
        }
        if let Some(countdown) = countdown.as_ref().filter(|c| c.game && c.coming_back) {
            let countdown = countdown.clone();
            self.restart_game_only(countdown);
            return;
        }
        let (coming_back, label, by, manual, warned, not_working, counted) = match countdown {
            Some(c) => (c.coming_back, c.label(), c.by, c.manual, c.warned, c.not_working, c.counted),
            None => (self.coming_back, self.stop_label.clone(), self.config.name.clone(), false, false, false, None),
        };
        self.coming_back = coming_back;
        self.stop_label = label;
        self.stop_by = by;
        self.stop_manual = manual;
        self.stop_counted = counted;
        self.stop_warned = warned;
        self.stop_not_working = not_working;
        self.stop_failed = None;
        self.drop_flag("stop");
        self.set_phase(Phase::Stopping);
        if self.alive() && !self.failing {
            if coming_back {
                // Restart safety (D41): its settings checked before a working server is stopped (P1), then its game
                // saved
                self.begin_check();
            } else {
                // A stop saves its game too (decided 2026-12-03), so with restore_state on its next start carries on
                // from the latest game. Nothing starts, so there's nothing to check
                self.begin_save();
            }
            return;
        }
        self.announce_then_signal();
    }

    /// `dedicated check` before a running server is stopped for a restart (P1): a file it can't start with leaves it
    /// running.
    fn begin_check(&mut self) {
        // A start it can't make (its program isn't in its folder, a port another server has): `dedicated check` can't run
        // without its program, and the start after the stop would be refused. Refused now, in the words of what's wrong:
        // a missing program was said as a broken dedicated.toml (the switch's rehearsal, 2026-12-23)
        if !self.config.errors.is_empty() {
            let why = self.config.errors.join("; ");
            self.check_failed(why, Refusal::CantStart);
            return;
        }
        let call = self.next_call();
        self.log(Level::Info, "restart: checking its settings first (dedicated check)");
        self.out.push(Effect::Check { call });
        self.stage = Some(Stage::Checking { call, until: self.now.mono + CHECK_WAIT });
    }

    fn checked(&mut self, call: Call, result: Result<String, String>) {
        let Some(Stage::Checking { call: waiting, until }) = self.stage else { return };
        if waiting != call {
            return; // a stop asked meanwhile went ahead, or it's gone: its answer doesn't count
        }
        self.stage = None;
        match result {
            // What the reader left out, if anything: the server's own ports, which 0.10.15's check names in use while it
            // runs (the hands-on takeover test, 24 December 2026)
            Ok(note) => {
                let note = note.trim();
                let said = if note.is_empty() { String::new() } else { format!("; {note}") };
                self.log(Level::Info, format!("dedicated check found nothing wrong with its settings{said}"));
                self.answer_check_asked(&Answer::yes(CHECK_PASSED));
                self.begin_save();
            }
            // Ended at its program's own limit, which is past this one: said as what it is, never as a problem found
            Err(_) if self.now.mono >= until => self.check_failed(too_slow(), Refusal::Late),
            Err(why) => self.check_failed(why, Refusal::Found),
        }
    }

    /// Each request waiting for the restart's check ([`Restart::answer_once_checked`]) answered with its outcome.
    fn answer_check_asked(&mut self, answer: &Answer) {
        for id in std::mem::take(&mut self.check_asked) {
            self.out.push(Effect::Answer { id, answer: answer.clone() });
        }
    }

    /// A person's restart refused before anything is done, as the start after it couldn't be made: what's wrong.
    fn cant_start_again(&self) -> String {
        format!("not restarted: {}; it's left running as it is", self.config.errors.join("; "))
    }

    /// The restart can't go ahead, nothing stopped (P1): `dedicated check` found a problem (`checked`), didn't finish in
    /// time, or a start it can't make, said by what's wrong (its program isn't in its folder: no check can run). It runs
    /// on as it was, the host is warned and the staff alerted, and players who were warned of the restart are told it's
    /// off. A server that isn't working has nothing for P1 to protect: it's stopped instead, said loudly, and left
    /// stopped until that's put right ([`Manager::not_working_and_refused`]). The event's `why` says it whole, the check
    /// named when it ran, so whatever shows it never blames `dedicated check` for a missing program, nor its settings
    /// for a check that ran out of time. Whoever waits for the check's outcome is answered in the same words as the row.
    fn check_failed(&mut self, why: String, refusal: Refusal) {
        let label = self.stop_label.clone();
        let file = self.config.config_file.clone();
        let first = why.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("it found problems").to_string();
        self.coming_back = false;
        let whole = match refusal {
            Refusal::Found => format!("`dedicated check` found a problem in its {file} or what it names: {why}"),
            Refusal::Late | Refusal::CantStart => why.clone(),
        };
        // On one line, as the row's warning has it: a terminal or a log shows it as it reads
        let flat = whole.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
        if self.stop_not_working {
            let said = format!("not restarted ({label}): {flat}. It wasn't working, so it was stopped, and it stays stopped until it's started");
            self.answer_check_asked(&Answer::no(said));
            self.not_working_and_refused(label, file, first, why, whole, refusal);
            return;
        }
        match refusal {
            Refusal::Found => {
                self.log(
                    Level::Error,
                    format!(
                        "not restarted ({label}): dedicated check found a problem with its {file} or what it names, so the \
                         running server is left as it is. Fix it, then restart it: {why}"
                    ),
                );
                self.remember(History::Restart, format!("{label}: not restarted, dedicated check failed: {first}"));
            }
            Refusal::Late => {
                let said = format!("not restarted ({label}): {why}, so the running server is left as it is; its next restart checks again");
                self.log(Level::Error, said);
                self.remember(History::Restart, format!("{label}: not restarted: {first}"));
            }
            Refusal::CantStart => {
                self.log(
                    Level::Error,
                    format!("not restarted ({label}): {why}, so the running server is left as it is. Put that right, then restart it"),
                );
                self.remember(History::Restart, format!("{label}: not restarted: {first}"));
            }
        }
        self.answer_check_asked(&Answer::no(format!("not restarted ({label}): {flat}. It was left running as it was")));
        let counted = self.stop_counted.take();
        self.uncount_restart(counted); // counted as its countdown began: it didn't happen
        if self.stop_warned && self.console == Console::Connected && self.players != Some(0) {
            let line = format!("The server restart has been cancelled. {}", lore::SIGN_OFF);
            self.say(callout("cancelled", &line));
        }
        self.emit(Event::CheckFailed { reason: label, why: whole, stopped: false });
        self.stop_warned = false;
        self.set_phase(Phase::Running);
    }

    /// A server that isn't working (hung, or nobody can play on it), whose restart `dedicated check` refused: left as it
    /// was, it stayed hung for as long as it took someone to notice (the keepalive trying again every 10 minutes). It's
    /// stopped, with no save (nothing is played on it), said in the log, as an alert in the window (a "stopped trying"
    /// line of its history) and on Discord, and left stopped, not wanted, until its settings are put right and it's
    /// started (decided 22 December 2026). The same for a start it can't make (its program missing), and for a check
    /// that ran out of time (call 15: any failed check of a server that isn't working stops it).
    fn not_working_and_refused(&mut self, label: String, file: String, first: String, why: String, whole: String, refusal: Refusal) {
        match refusal {
            Refusal::Found => {
                self.log(
                    Level::Error,
                    format!(
                        "NOT WORKING, AND IT CAN'T BE RESTARTED ({label}): dedicated check found a problem with its {file} \
                         or what it names, so it's stopped and stays stopped until that's put right. Fix it, then start it: {why}"
                    ),
                );
                self.remember(
                    History::Faulted,
                    format!("{label}: stopped, as it wasn't working and dedicated check refused its {file}: {first}. Fix it, then start it"),
                );
            }
            Refusal::Late => {
                self.log(
                    Level::Error,
                    format!("NOT WORKING, AND IT CAN'T BE RESTARTED ({label}): {why}, so it's stopped and stays stopped until it's started"),
                );
                self.remember(History::Faulted, format!("{label}: stopped, as it wasn't working and {first}. Start it again"));
            }
            Refusal::CantStart => {
                self.log(
                    Level::Error,
                    format!(
                        "NOT WORKING, AND IT CAN'T BE RESTARTED ({label}): {why}, so it's stopped and stays stopped until \
                         that's put right. Then start it"
                    ),
                );
                self.remember(
                    History::Faulted,
                    format!("{label}: stopped, as it wasn't working and can't be started again: {first}. Put that right, then start it"),
                );
            }
        }
        let counted = self.stop_counted.take();
        self.uncount_restart(counted); // counted as its countdown began: it didn't happen
        self.record.wanted = false;
        self.save();
        self.emit(Event::CheckFailed { reason: label, why: whole, stopped: true });
        self.announce_then_signal();
    }

    /// Its game saved before the restart (D41) or the stop (decided 2026-12-03): `state save`, answered once it's on
    /// disk. Without a console, with its console down (the keepalive's restart of a hung server: no save can be sent,
    /// so none is tried and nothing is waited for; decided 2026-12-03), or a program from before 0.10.3, there's
    /// nothing to save it with.
    fn begin_save(&mut self) {
        let down = match &self.console {
            Console::Connected => None,
            Console::Absent => {
                self.log(Level::Info, "its game isn't saved first: it has no console ([rcon] password) to ask it with");
                self.announce_then_signal();
                return;
            }
            Console::Refused(why) => Some(format!("its console refuses Huragok ({why})")),
            Console::Disconnected => Some("its console isn't connected".to_string()),
        };
        if let Some(down) = down {
            self.log(
                Level::Warning,
                format!("its game isn't saved first: {down}, and no save can be sent without it, so none is tried"),
            );
            self.announce_then_signal();
            return;
        }
        if !self.saves {
            self.log(Level::Info, "its game isn't saved first: its program has no `state save` (Project Reclaimer 0.10.3 brought it)");
            self.announce_then_signal();
            return;
        }
        self.send_save(1);
    }

    fn send_save(&mut self, try_no: u8) {
        let by = self.stop_by.clone();
        let call = self.call(Command::SaveState { by }, Pending::Save);
        // The console client waits SAVE_WAIT for the reply; a moment more here for its answer to arrive
        let until = self.now.mono + SAVE_WAIT + secs(5);
        self.stage = Some(Stage::Saving(Save { call: Some(call), try_no, until, retry_at: None }));
    }

    fn step_saving(&mut self, save: Save) {
        let now = self.now.mono;
        if let Some(at) = save.retry_at {
            if now >= at {
                self.log(Level::Info, "saving its game: the second try");
                self.send_save(2);
            }
            return;
        }
        if now >= save.until {
            if let Some(call) = save.call {
                self.calls.remove(&call.0);
            }
            let waited = format_duration(SAVE_WAIT);
            self.save_lost(format!("it didn't say its game was on disk within {waited}"));
        }
    }

    /// The save's reply: on disk, or refused (or never sent).
    fn save_answered(&mut self, call: Call, result: Result<String, String>) {
        let Some(Stage::Saving(save)) = self.stage.filter(|_| self.phase == Phase::Stopping) else { return };
        if save.call != Some(call) {
            return; // an earlier try's late answer
        }
        match result {
            Ok(text) => self.saved_now(text),
            Err(why) if save.try_no < 2 => {
                let wait = format_duration(SAVE_RETRY);
                let what = self.stop_word();
                self.log(Level::Warning, format!("couldn't save its game before the {what} ({why}): trying once more in {wait}"));
                let retry_at = self.now.mono + SAVE_RETRY;
                self.stage = Some(Stage::Saving(Save { call: None, retry_at: Some(retry_at), until: retry_at + SAVE_WAIT, ..save }));
            }
            Err(why) => self.save_lost(why),
        }
    }

    /// Sent, and no reply: it may have run (P4), so it isn't sent again; the server saying it saved is listened for a
    /// while more.
    fn save_no_reply(&mut self, call: Call, why: String) {
        let Some(Stage::Saving(save)) = self.stage.filter(|_| self.phase == Phase::Stopping) else { return };
        if save.call != Some(call) {
            return;
        }
        if save.try_no >= 2 {
            self.save_lost(why);
            return;
        }
        let wait = format_duration(SAVE_RETRY);
        self.log(
            Level::Warning,
            format!(
                "no reply to its save yet ({why}): it isn't asked twice, as it may be saving; listening {wait} more for it \
                 to say it saved"
            ),
        );
        self.stage = Some(Stage::Saving(Save { call: None, try_no: 2, until: self.now.mono + SAVE_RETRY, retry_at: None }));
    }

    /// The server said it saved its game (its `saved` event): the save under way, if one is, is done.
    fn save_heard(&mut self) {
        if let Some(Stage::Saving(save)) = self.stage.filter(|_| self.phase == Phase::Stopping) {
            if let Some(call) = save.call {
                self.calls.remove(&call.0); // its reply, should it come, isn't waited for
            }
            self.saved_now("the server said it saved its game".into());
        }
    }

    fn saved_now(&mut self, said: String) {
        self.stage = None;
        let said = said.trim().trim_end_matches('.');
        let what = self.stop_word();
        // As its restore_state is: "with restore_state on it carries on" was said with it off (the switch's rehearsal,
        // 2026-12-23), and nothing at all while it isn't known
        let then = match self.restores {
            Some(true) => ": with restore_state on, its next start carries on from there",
            Some(false) => ": restore_state is off, so its next start begins afresh",
            None => "",
        };
        self.log(Level::Info, format!("its game is saved before the {what} ({said}){then}"));
        self.announce_then_signal();
    }

    /// The restart or the stop goes ahead without its game saved (D41: tried, then tried again): said as a warning.
    fn save_lost(&mut self, why: String) {
        self.stage = None;
        let label = self.stop_label.clone();
        let (going, kind) = if self.coming_back { ("restarting", History::Restart) } else { ("stopping", History::Stop) };
        self.log(
            Level::Warning,
            format!("{going} anyway: its game couldn't be saved first ({why}), so the game in progress is lost"),
        );
        self.remember(kind, format!("{label}: its game couldn't be saved, so the game in progress was lost"));
        self.emit(Event::SaveLost { reason: label, why });
        self.announce_then_signal();
    }

    /// What the stop under way is, in a word: "restart" or "stop".
    fn stop_word(&self) -> &'static str {
        if self.coming_back { "restart" } else { "stop" }
    }

    /// The last line to its players, then the stop itself.
    fn announce_then_signal(&mut self) {
        self.stage = None;
        let (coming_back, label, by) = (self.coming_back, self.stop_label.clone(), self.stop_by.clone());
        let mut said = None;
        if self.console == Console::Connected && self.players != Some(0) {
            let line = if coming_back && !self.jobs.is_empty() {
                // Work waits for it stopped (a mod update on its content folder, D48, holds it for minutes): not "a
                // minute or two" after its players were told "a few minutes"
                callout("now", "Server is restarting now: join again in a few minutes.")
            } else if coming_back {
                callout("now", "Server is restarting now: join again in a minute or two.")
            } else {
                callout("now", "Server is shutting down now.")
            };
            said = Some(self.call(Command::Say(line.clone()), Pending::Say { text: line, announce: true }));
        }
        if coming_back {
            self.emit(Event::Restarting { reason: label, by });
        }
        let verb = if coming_back { "restart" } else { "stop" };
        self.log(Level::Info, format!("{verb}: stopping the server"));
        self.set_phase(Phase::Stopping);
        match said {
            Some(call) => self.stage = Some(Stage::Announcing { call, until: self.now.mono + ANNOUNCE_WAIT }),
            None => self.signal_stop(),
        }
    }

    /// A server started some other way, restarted through its own console's `restart now`: only its game restarts,
    /// its process (the program's own supervisor) stays, so nothing here stops, starts or kills it (decided for 0.7.0).
    fn restart_by_console(&mut self, countdown: Countdown) {
        self.set_phase(Phase::External);
        if self.mode != Mode::Normal {
            self.log(
                Level::Info,
                "its restart is called off: Huragok is stopping (it wasn't started from here, so it's left running)",
            );
            return;
        }
        if self.console == Console::Connected && self.players != Some(0) {
            self.say(callout("now", "Server is restarting now: join again in a minute or two."));
        }
        let label = countdown.label();
        self.emit(Event::Restarting { reason: label.clone(), by: countdown.by.clone() });
        self.log(
            Level::Info,
            "restart: through its own console (`restart now`), as it wasn't started from here: its game restarts, its \
             process stays",
        );
        if let Some(answer) = self.restart_game(true, label, countdown.by, None) {
            self.log(Level::Warning, format!("couldn't restart it through its console: {}", answer.message));
        }
    }

    /// A server Huragok started, its game alone restarted over its own console ([`crate::Restart::game`]): `restart
    /// now` with players on (they were warned), `restart` with nobody on. Its process stays, so the phase is
    /// `Running` again at once.
    fn restart_game_only(&mut self, countdown: Countdown) {
        self.set_phase(Phase::Running);
        if self.mode != Mode::Normal {
            self.log(Level::Info, "its game's restart is called off: Huragok is stopping");
            return;
        }
        let players_on = self.console == Console::Connected && self.players != Some(0);
        if players_on {
            self.say(callout("now", "Server is restarting its game now: join again in a minute."));
        }
        let label = countdown.label();
        self.emit(Event::Restarting { reason: label.clone(), by: countdown.by.clone() });
        self.log(
            Level::Info,
            "restart: its game only, over its console, its process staying, so what waits for a new game goes in first",
        );
        if let Some(answer) = self.restart_game(players_on, label, countdown.by, None) {
            self.log(Level::Warning, format!("couldn't restart its game through its console: {}", answer.message));
        }
    }

    /// Ask it to stop cleanly; the machine times the rest (a kill after `stop_timeout`, unstoppable 10 s later).
    fn signal_stop(&mut self) {
        if self.process.is_none() {
            self.stage = None; // nothing to stop: done at the next look
            return;
        }
        let grace = if self.failing { FAILED_START_STOP } else { secs(self.config.stop_timeout_seconds) };
        self.out.push(Effect::Stop);
        self.stage = Some(Stage::Signalled { until: self.now.mono + grace });
    }

    fn kill(&mut self) {
        self.log(Level::Warning, "`dedicated` didn't stop cleanly; ending it");
        self.out.push(Effect::Kill);
        self.stage = Some(Stage::Killed { until: self.now.mono + KILL_WAIT });
    }

    /// The stop didn't end the process: it's still up and still ours, so it's running, and nothing pretends
    /// otherwise (a `stop everything` is told, and a restart reports nothing restarted).
    fn could_not_stop(&mut self, why: String) {
        let what = if self.coming_back { "restart" } else { "stop" };
        let pid = self.process.map_or_else(|| "its process".to_string(), |p| format!("process {}", p.pid));
        self.stop_failed = Some(why.clone());
        self.coming_back = false;
        self.failing = false;
        self.countdown = None;
        self.stage = None;
        self.log(
            Level::Error,
            format!(
                "couldn't stop it: {why}. It's still running, so the {what} didn't happen. End {pid} by hand (Task \
                 Manager, or kill), then start it here"
            ),
        );
        let flag: String = format!("! couldn't stop it: {why}").chars().take(120).collect();
        self.set_flag("stop", Some(flag));
        self.remember(History::Stop, format!("couldn't stop it: {why}"));
        if self.run_start.is_none() {
            self.run_start = Some(self.now.mono);
        }
        self.set_phase(Phase::Running);
    }

    fn complete_stop(&mut self, died: bool) {
        self.run_start = None;
        self.players = None;
        self.stage = None;
        self.run_ended("stopped");
        if self.failing {
            self.failing = false;
            self.coming_back = false;
            if self.record.wanted {
                // An S or R pressed during this clean-up is a start, which the failure's backoff makes anyway: kept,
                // it called the next first start a restart, with an old reason
                self.stop_manual = false;
                self.stop_counted = None;
                self.register_failure();
                return;
            }
            // A stop asked during the clean-up ends it as that stop, never as a failure: at the last one allowed that
            // was FAULTED and its alert, for a server a person had just stopped (audit 2026-12-07, E4)
        }
        if self.coming_back && self.record.wanted {
            self.start_launch();
            return;
        }
        self.coming_back = false;
        if self.record.wanted {
            self.record.wanted = false;
            self.save();
        }
        let how = if died { " (it exited on its own before it could be stopped cleanly)" } else { "" };
        self.log(Level::Info, format!("stopped{how}"));
        self.emit(Event::Stopped { by: self.stop_by.clone(), manual: self.stop_manual });
        self.set_phase(Phase::Idle);
    }

    // ---- planned restarts ------------------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)] // a restart's own parts, as asked
    fn plan(
        &mut self,
        when: When,
        reason: String,
        by: String,
        countdown: Option<u64>,
        manual: bool,
        tell: Option<String>,
        console: bool,
        game: bool,
        not_working: bool,
    ) {
        self.planned = Some(Plan {
            when,
            reason: reason.clone(),
            by: by.clone(),
            requested: self.now.wall,
            countdown,
            since: self.now.mono,
            manual,
            console,
            game,
            told: false,
            not_working,
        });
        if !console {
            // one started some other way is never started from here: whether it's wanted isn't ours
            self.record.wanted = true;
            self.save();
        }
        if self.playing.is_none()
            && let Some(game) = self.game.as_ref().filter(|g| g.phase == GamePhase::Playing)
        {
            self.playing = Some((game.map.clone(), game.mode.clone()));
        }
        let why = if reason.is_empty() { "no reason given".to_string() } else { reason.clone() };
        self.log(Level::Info, format!("restart planned ({}): {why}", when.words()));
        self.emit(Event::RestartPlanned { when, reason: reason.clone(), by });
        if self.empty() {
            let why = if reason.is_empty() { String::new() } else { format!(": {reason}") };
            self.log(Level::Info, format!("nobody is on, so it restarts now{why}"));
            self.trigger_plan();
        } else if when == When::AfterGame && self.between_games() {
            // The phase says no game is under way (P3): its short notice now
            if !manual && !reason.is_empty() {
                // Between games: the short notice follows at once, so its players hear why first
                let because = reason.trim_end_matches('.');
                self.say(callout("after game", &format!("This server restarts before the next game: {because}.")));
            }
            self.trigger_plan();
        } else if when == When::AfterGame {
            let line = tell.unwrap_or_else(|| {
                let because = reason.trim_end_matches('.');
                let because = if because.is_empty() { ".".to_string() } else { format!(": {because}.") };
                callout("after game", &format!("This server restarts after this game{because}"))
            });
            let told = self.console == Console::Connected;
            self.say(line);
            if let Some(plan) = self.planned.as_mut() {
                plan.told = told;
            }
        }
    }

    /// The phase a planned restart goes ahead from: `External` for one through its own console.
    fn plan_phase(&self) -> Phase {
        if self.planned.as_ref().is_some_and(|p| p.console) { Phase::External } else { Phase::Running }
    }

    fn trigger_plan(&mut self) {
        let phase = self.plan_phase();
        let Some(plan) = self.planned.take() else {
            return;
        };
        if self.phase != phase {
            return;
        }
        let seconds = plan.countdown.unwrap_or(self.config.restarts.after_game_seconds);
        self.begin_countdown(Ask {
            reason: plan.reason,
            coming_back: true,
            manual: plan.manual,
            by: plan.by,
            immediate: seconds == 0,
            seconds: Some(seconds),
            steps: false,
            console: plan.console,
            game: plan.game,
            not_working: plan.not_working,
        });
    }

    // ---- what a person asks for ------------------------------------------------------------------------------------

    fn request(&mut self, id: RequestId, request: Request) {
        let answer = match request {
            Request::Start => Some(self.start()),
            Request::Stop { immediate, reason, manual, by } => Some(self.stop(immediate, reason, manual, by)),
            Request::Restart(restart) => self.restart(restart, id),
            Request::Cancel => Some(self.cancel()),
            Request::CallOff { reason } => Some(self.call_off(&reason)),
            Request::Quit { reason, by } => Some(self.quit(reason, by)),
            Request::RestartGame { now, reason, by } => self.restart_game(now, reason, by, Some(id)),
            Request::AddJob { key, label } => {
                self.jobs.retain(|job| job.key != key);
                self.jobs.push(Job { key, label });
                Some(Answer::yes("it runs before its next start"))
            }
            Request::Say { text } => Some(self.say_for(text)),
            Request::DropJob { key } => {
                let before = self.jobs.len();
                self.jobs.retain(|job| job.key != key);
                Some(if self.jobs.len() != before { Answer::yes("taken back") } else { Answer::no("no such job") })
            }
        };
        if let Some(answer) = answer {
            self.out.push(Effect::Answer { id, answer });
        }
    }

    /// While every server is being stopped (and Huragok after them), none is started, restarted or kept running:
    /// Huragok waits for each to stop before it goes, so one brought back would keep it waiting for good.
    fn refused(&self) -> Option<Answer> {
        match self.mode {
            Mode::Normal => None,
            Mode::Closing => Some(Answer::no("Huragok is closing; start it again once Huragok is back")),
            Mode::StoppingAll => {
                Some(Answer::no("every server is being stopped, Huragok too; start it again once Huragok is back"))
            }
        }
    }

    /// Started some other way: never stopped, started or killed from here. Its own console's `restart` is the one
    /// way it's restarted (a countdown to one counts too).
    fn started_elsewhere(&self) -> bool {
        self.phase == Phase::External
            || (self.phase == Phase::Countdown && self.countdown.as_ref().is_some_and(|c| c.console))
    }

    fn start(&mut self) -> Answer {
        self.notice();
        if let Some(refused) = self.refused() {
            return refused;
        }
        if !self.config.errors.is_empty() {
            return Answer::no(format!("not starting: {}", self.config.errors.join("; ")));
        }
        if self.phase == Phase::External {
            return Answer::no("it's already running, started some other way");
        }
        let record = &mut self.record;
        record.wanted = true;
        record.faulted = false;
        record.fault_reason = None;
        record.fail_count = 0;
        record.retry_at = None;
        record.retries = 0;
        self.retry_due = None;
        self.save();
        match self.phase {
            Phase::Idle | Phase::Faulted | Phase::Backoff => {
                self.log(Level::Info, "start requested");
                self.remember(History::Start, "started from here");
                self.start_launch();
                match (self.phase, &self.waiting) {
                    (Phase::External, _) => Answer::no("it's already running, started some other way"),
                    (Phase::Idle, Some(waiting)) => Answer::yes(format!("waiting to start: {}", waiting.why)),
                    _ => Answer::yes("starting"),
                }
            }
            Phase::Countdown if self.countdown.as_ref().is_some_and(|c| !c.coming_back) => self.cancel(),
            Phase::Stopping => {
                self.coming_back = true;
                self.stop_manual = true; // asked for: not an automatic restart
                Answer::yes("it will start again once it has stopped")
            }
            phase => Answer::yes(if phase.is_up() { "already running" } else { "already starting" }),
        }
    }

    fn stop(&mut self, immediate: bool, reason: String, manual: bool, by: String) -> Answer {
        self.notice();
        if self.started_elsewhere() {
            return Answer::no(
                "it wasn't started from here, so the Superintendent can't stop it; stop it the way it was started",
            );
        }
        self.planned = None;
        self.record.wanted = false;
        self.save();
        let reason = if reason.is_empty() { "manual stop".to_string() } else { reason };
        match self.phase {
            Phase::Running | Phase::External => {
                let by = if by.is_empty() { self.config.name.clone() } else { by };
                self.begin_countdown(Ask {
                    reason,
                    coming_back: false,
                    manual,
                    by,
                    immediate,
                    seconds: None,
                    steps: false,
                    console: false,
                    game: false,
                    not_working: false,
                });
                Answer::yes(match &self.countdown {
                    Some(countdown) if !immediate && !countdown.go => "stopping (warning players first)",
                    _ => "stopping now",
                })
            }
            Phase::Countdown => {
                if let Some(countdown) = self.countdown.as_mut() {
                    countdown.coming_back = false;
                    countdown.go |= immediate;
                }
                self.log(Level::Info, "the countdown now ends in a stop");
                Answer::yes("the countdown now ends in a stop")
            }
            Phase::Booting | Phase::Launch => {
                self.coming_back = false;
                self.stop_label = reason;
                self.log(Level::Info, "stop requested while starting");
                let awaiting = self.phase == Phase::Launch && self.process.is_none();
                self.set_phase(Phase::Stopping);
                if awaiting {
                    self.stage = Some(Stage::AwaitingLaunch);
                } else {
                    self.signal_stop();
                }
                Answer::yes("it was still starting; stopping it")
            }
            Phase::Preparing => {
                // Stopped already, running the jobs before its start: those are called off (what they hadn't
                // finished runs at its next start, unless a newer one replaced it) and it stays stopped
                let label = self.preparing.first().map_or("the jobs before its start".to_string(), |j| j.label.clone());
                if let Some(job) = self.preparing.first() {
                    self.out.push(Effect::CancelJob { key: job.key.clone() });
                }
                let left = std::mem::take(&mut self.preparing);
                let newer: Vec<String> = self.jobs.iter().map(|job| job.key.clone()).collect();
                let mut jobs: Vec<Job> = left.into_iter().filter(|job| !newer.contains(&job.key)).collect();
                jobs.append(&mut self.jobs);
                self.jobs = jobs;
                let said = format!("stop requested while it was stopped for {label}: called off; it stays stopped");
                self.log(Level::Info, said);
                self.set_phase(Phase::Idle);
                Answer::yes(format!("it was stopped for {label}; that's called off and it stays stopped"))
            }
            Phase::Stopping => {
                self.coming_back = false;
                if self.failing {
                    // A failed start's clean-up, which nobody asked for: from now on it's this stop
                    self.stop_label = reason;
                    self.stop_by = if by.is_empty() { self.config.name.clone() } else { by };
                    self.stop_manual = manual;
                    self.stop_counted = None;
                }
                Answer::yes("already stopping; it will stay stopped")
            }
            Phase::Backoff | Phase::Faulted => {
                self.set_phase(Phase::Idle);
                Answer::yes("it will stay stopped")
            }
            Phase::Idle => Answer::yes("it is not running"),
        }
    }

    /// A restart asked. `None`: answered once its `dedicated check` is over ([`Restart::answer_once_checked`]).
    fn restart(&mut self, restart: Restart, id: RequestId) -> Option<Answer> {
        self.notice();
        if restart.if_running && self.phase.is_down() {
            // Restarting every server restarts the ones that are up: a stopped or faulted one stays as it is
            return Some(Answer::yes("not running, so not restarted"));
        }
        if let Some(refused) = self.refused() {
            return Some(refused);
        }
        let elsewhere = self.started_elsewhere();
        let console = restart.console && elsewhere;
        if elsewhere && !console {
            return Some(Answer::no(
                "it wasn't started from here, so the Superintendent can't restart it; stop it the way it was started, \
                 then start it from here",
            ));
        }
        if console && self.console == Console::Absent {
            return Some(Answer::no("it wasn't started from here and has no console, so it can't be restarted from here"));
        }
        let game = restart.game && !console;
        // A start it can't make (its program isn't in its folder, a port another server has): a person's restart that
        // would stop it is refused before anything is done, in the words of what's wrong, never "restarting now" and a
        // refusal a moment later (the switch's rehearsal, 2026-12-23). One for a server that isn't working goes on, and
        // it's stopped as it can't come back (the host's call 15)
        if restart.manual && !console && !game && !restart.not_working && self.phase == Phase::Running && !self.config.errors.is_empty() {
            return Some(Answer::no(self.cant_start_again()));
        }
        let by = if restart.by.is_empty() { self.config.name.clone() } else { restart.by };
        if restart.when != When::Now {
            if !matches!(self.phase, Phase::Running | Phase::External) {
                return Some(Answer::no(format!("it isn't running ({})", self.phase.word())));
            }
            let when = restart.when;
            let not_working = restart.not_working;
            self.plan(when, restart.reason, by, restart.countdown, restart.manual, restart.tell, console, game, not_working);
            // Its check runs when it's due, so it can't be waited for: the answer says it comes then
            let then = check_comes("then", console || game, not_working);
            return Some(Answer::yes(format!("restart planned {}{then}", when.words())));
        }
        if matches!(self.phase, Phase::Running | Phase::External | Phase::Countdown)
            && let Some(plan) = self.planned.take()
        {
            // one restart now, not another after the next game
            self.log(Level::Info, format!("the restart planned {} is now a restart now", plan.when.words()));
        }
        if !console {
            self.record.wanted = true;
            self.save();
        }
        match self.phase {
            Phase::Running | Phase::External => {
                let reason =
                    if restart.reason.is_empty() && restart.manual { "manual restart".into() } else { restart.reason };
                self.begin_countdown(Ask {
                    reason,
                    coming_back: true,
                    manual: restart.manual,
                    by,
                    immediate: restart.immediate || restart.countdown == Some(0),
                    seconds: restart.countdown.filter(|s| *s > 0),
                    steps: restart.manual,
                    console,
                    game,
                    not_working: restart.not_working,
                });
                // Said as it is: refused at once (a start it can't make: nothing stopped), its countdown first (its check
                // runs when that ends), or its settings checked first (`dedicated check`, off the loop): answered once
                // that's over when it's waited for, else saying a problem leaves it running
                match &self.countdown {
                    Some(countdown) if !countdown.go => {
                        let then = check_comes("once the countdown ends", console || game, restart.not_working);
                        Some(Answer::yes(format!("restarting (warning players first){then}")))
                    }
                    _ if self.phase == Phase::Running && !console && !game && !self.config.errors.is_empty() => {
                        Some(Answer::no(self.cant_start_again()))
                    }
                    _ if matches!(self.stage, Some(Stage::Checking { .. })) && restart.answer_once_checked => {
                        self.check_asked.push(id);
                        None
                    }
                    _ if matches!(self.stage, Some(Stage::Checking { .. })) => Some(Answer::yes(RESTARTING_ONCE_CHECKED)),
                    _ => Some(Answer::yes("restarting now")),
                }
            }
            Phase::Countdown => {
                let (mut unchecked, mut not_working) = (false, restart.not_working);
                if let Some(countdown) = self.countdown.as_mut() {
                    countdown.coming_back = true;
                    countdown.manual |= restart.manual;
                    countdown.go |= restart.immediate;
                    countdown.not_working |= restart.not_working;
                    (unchecked, not_working) = (countdown.console || countdown.game, countdown.not_working);
                }
                let then = check_comes("once it ends", unchecked, not_working);
                Some(Answer::yes(format!("the countdown now ends in a restart{then}")))
            }
            Phase::Stopping => {
                self.coming_back = true;
                self.stop_manual |= restart.manual;
                self.stop_not_working |= restart.not_working;
                if restart.answer_once_checked && matches!(self.stage, Some(Stage::Checking { .. })) {
                    // A restart's check under way: its outcome is this one's answer too
                    self.check_asked.push(id);
                    return None;
                }
                Some(Answer::yes("it will start again once it has stopped"))
            }
            Phase::Booting | Phase::Launch | Phase::Preparing => Some(Answer::no("it is still starting")),
            Phase::Idle | Phase::Backoff | Phase::Faulted => Some(self.start()),
        }
    }

    fn cancel(&mut self) -> Answer {
        if let Some(refused) = self.refused() {
            return refused;
        }
        if self.phase == Phase::Countdown && self.countdown.as_ref().is_some_and(|c| !c.go) {
            let countdown = self.countdown.take().expect("a countdown");
            if countdown.warned {
                let what = if countdown.coming_back { "restart" } else { "shutdown" };
                let line = format!("The server {what} has been cancelled. {}", lore::SIGN_OFF);
                self.say(callout("cancelled", &line));
            }
            // counted as it began: a restart that didn't happen isn't one
            self.uncount_restart(countdown.counted);
            if !countdown.console {
                self.record.wanted = true;
            }
            self.save();
            let label = countdown.label();
            self.log(Level::Info, format!("countdown cancelled ({label})"));
            self.emit(Event::CountdownCancelled { reason: label });
            self.set_phase(if countdown.console { Phase::External } else { Phase::Running });
            return Answer::yes("cancelled");
        }
        if let Some(plan) = self.planned.take() {
            if plan.told && self.console == Console::Connected && self.players != Some(0) {
                // Its players heard it was coming (P3: told when it's set, called off and happening)
                let line = format!("The restart planned after this game has been called off. {}", lore::SIGN_OFF);
                self.say(callout("cancelled", &line));
            }
            self.log(Level::Info, format!("planned restart cancelled ({})", plan.reason));
            self.emit(Event::PlanCancelled { reason: plan.reason });
            return Answer::yes("the planned restart is cancelled");
        }
        Answer::no("there is no countdown to cancel")
    }

    fn call_off(&mut self, reason: &str) -> Answer {
        if self.phase != Phase::Running || self.planned.as_ref().is_none_or(|plan| plan.reason != reason) {
            return Answer::no("no restart is planned for that");
        }
        self.cancel()
    }

    /// Stopped with the console's `quit`, the program's own clean stop: it ends in under a second and deletes the
    /// Workshop download it held, where ending the process leaves a 1 GB `.workshop-*` folder behind (S1b). It stays
    /// stopped until it's started again. Without a console, or if the process outlives the quit, the usual stop.
    fn quit(&mut self, reason: String, by: String) -> Answer {
        if self.phase == Phase::External {
            return Answer::no("it wasn't started from here, so the Superintendent doesn't stop it");
        }
        if self.phase != Phase::Running {
            return Answer::no(format!("it isn't running ({})", self.phase.word()));
        }
        self.planned = None;
        self.record.wanted = false;
        self.coming_back = false;
        self.stop_manual = false;
        self.stop_counted = None;
        self.stop_label = if reason.is_empty() { "stop".into() } else { reason };
        self.stop_by = if by.is_empty() { self.config.name.clone() } else { by };
        self.stop_failed = None;
        self.drop_flag("stop");
        self.log(Level::Info, format!("stop requested: {} (over its console: quit)", self.stop_label));
        self.remember(History::Stop, self.stop_label.clone());
        self.save();
        self.set_phase(Phase::Stopping);
        if self.console == Console::Connected {
            let by = self.stop_by.clone();
            self.call(Command::Quit { by }, Pending::Quit);
            self.stage = Some(Stage::Quitting { until: self.now.mono + QUIT_WAIT });
        } else {
            self.signal_stop();
        }
        Answer::yes("stopping")
    }

    /// The console's `restart` (`restart now` with `now`): the program restarts its game and keeps its own
    /// supervisor, so a downloaded Workshop update goes in before the new game opens the map (S1b). `restart` alone
    /// waits until nobody is on; `now` drops whoever is. The process stays up, so the phase doesn't change. The one
    /// restart a server Huragok didn't start gets. `None`: answered once the console replies.
    fn restart_game(&mut self, now: bool, reason: String, by: String, id: Option<RequestId>) -> Option<Answer> {
        if !matches!(self.phase, Phase::Running | Phase::External) {
            return Some(Answer::no(format!("it isn't running ({})", self.phase.word())));
        }
        if self.console != Console::Connected {
            return Some(Answer::no("its console isn't connected"));
        }
        let by = if by.is_empty() { self.config.name.clone() } else { by };
        self.call(Command::RestartGame { now, by: by.clone() }, Pending::RestartGame { id, reason, by, now });
        None
    }

    fn rcon_done(&mut self, call: Call, result: Result<String, String>) {
        let Some(pending) = self.calls.remove(&call.0) else {
            return;
        };
        match pending {
            Pending::Say { text, announce } => {
                if let Err(error) = &result {
                    self.log(Level::Warning, format!("could not announce ({error}): {text}"));
                }
                if announce && matches!(self.stage, Some(Stage::Announcing { call: waiting, .. }) if waiting == call) {
                    self.signal_stop(); // the last line is through: now the stop
                }
            }
            Pending::RestartGame { id, reason, by, now } => {
                let line = Command::RestartGame { now, by: by.clone() }.line();
                let answer = match result {
                    Ok(_) => {
                        let why = if reason.is_empty() { "a restart of its game".to_string() } else { reason };
                        self.log(Level::Info, format!("its game restarted over the console ({line}): {why}"));
                        self.remember(History::Restart, format!("{why} (its game only, over the console)"));
                        self.emit(Event::GameRestarted { reason: why, by, now });
                        Answer::yes("restarting its game")
                    }
                    Err(error) => Answer::no(if error.is_empty() { "refused".to_string() } else { error }),
                };
                match id {
                    Some(id) => self.out.push(Effect::Answer { id, answer }),
                    None if !answer.ok => {
                        let said = format!("couldn't restart it through its console: {}", answer.message);
                        self.log(Level::Warning, said);
                    }
                    None => {}
                }
            }
            Pending::Quit => {} // its console closes as the program goes: no answer is expected
            Pending::Save => self.save_answered(call, result),
        }
    }

    // ---- small things ----------------------------------------------------------------------------------------------

    fn alive(&self) -> bool {
        self.process.is_some()
    }

    fn uptime(&self) -> Option<Duration> {
        self.run_start.map(|start| self.now.mono.since(start))
    }

    fn status_fresh(&self) -> bool {
        self.status_at.is_some_and(|at| self.now.mono.since(at) <= FRESH)
    }

    /// This folder's server writes its status.json: written lately, and after Huragok's own process for it last
    /// ended, so a server that answers on its port is this one. When it was written, never when it was read: read
    /// again after the exit, the file its own process wrote before it died is still fresh (audit 2026-12-07, E2).
    fn status_is_ours(&self) -> bool {
        self.status_fresh()
            && self.status_seq > self.exited_seq
            && self.exited_at.is_none_or(|exited| self.status_at.is_some_and(|written| written > exited))
    }

    /// Its console signed in, or (with none) its status.json fresh: what it says can be believed now.
    fn reachable(&self) -> bool {
        match self.console {
            Console::Connected => true,
            Console::Absent => self.status_fresh(),
            _ => false,
        }
    }

    /// Known to have nobody on: reachable, its players read since the console connected, and none.
    fn empty(&self) -> bool {
        self.reachable() && self.players == Some(0)
    }

    fn supervisor_elsewhere(&self) -> Option<u32> {
        let ours = self.process.map(|p| p.pid);
        self.supervision.and_then(|(s, _)| s.supervisor).filter(|pid| Some(*pid) != ours)
    }

    fn waiting_for(&self, kind: WaitKind) -> bool {
        self.waiting.as_ref().is_some_and(|w| w.kind == kind)
    }

    /// It can't start yet: shown as WAITING with why, and looked at again; never counted as a failed start.
    fn wait(&mut self, kind: WaitKind, why: String) {
        if self.waiting.as_ref().is_none_or(|w| w.why != why) {
            self.log(Level::Warning, format!("waiting to start: {why}"));
        }
        self.waiting = Some(Waiting { kind, why });
        self.set_phase(Phase::Idle);
    }

    fn stop_waiting(&mut self, why: &str) {
        if self.waiting.take().is_some() {
            self.log(Level::Info, format!("no longer waiting: {why}"));
        }
    }

    fn set_phase(&mut self, phase: Phase) {
        if phase != self.phase {
            self.log(Level::Debug, format!("{} -> {}", self.phase.word(), phase.word()));
            self.phase = phase;
            self.phase_since = self.now.mono;
        }
    }

    fn next_call(&mut self) -> Call {
        self.next_call += 1;
        Call(self.next_call)
    }

    fn call(&mut self, command: Command, pending: Pending) -> Call {
        let call = self.next_call();
        self.calls.insert(call.0, pending);
        while self.calls.len() > CALLS_KEPT {
            self.calls.pop_first(); // an answer that never came isn't waited for for ever (X5)
        }
        self.out.push(Effect::Rcon { call, command });
        call
    }

    /// A chat line whose answer only matters if it went wrong.
    /// A part's line for its players: said only to players on, over a console that's up.
    fn say_for(&mut self, text: String) -> Answer {
        if self.console != Console::Connected {
            return Answer::no("its console isn't connected");
        }
        if self.players == Some(0) {
            return Answer::yes("nobody is on to tell");
        }
        self.say(text);
        Answer::yes("said")
    }

    fn say(&mut self, text: String) {
        match self.console {
            Console::Connected => {
                self.call(Command::Say(text.clone()), Pending::Say { text, announce: false });
            }
            // nothing can be said on a server without a console
            Console::Absent => self.log(Level::Debug, format!("not announced (no console): {text}")),
            _ => {
                let said = format!("could not announce (RCON not connected): {text}");
                self.note(said, Duration::from_secs(60), Level::Warning);
            }
        }
    }

    /// A warning that won't repeat itself into uselessness.
    fn note(&mut self, message: String, every: Duration, level: Level) {
        let now = self.now.mono;
        if self.notes.get(&message).is_some_and(|said| now.since(*said) < every) {
            return;
        }
        if self.notes.len() > NOTES_KEPT {
            self.notes.clear(); // X5: nothing grows for ever
        }
        self.notes.insert(message.clone(), now);
        self.log(level, message);
    }

    /// A note on its line, by who set it (a new one in its place); `None` takes it away.
    fn set_flag(&mut self, who: &str, text: Option<String>) {
        let at = self.flags.iter().position(|(w, _)| w == who);
        match (at, text) {
            (Some(at), Some(text)) => self.flags[at].1 = text,
            (None, Some(text)) => self.flags.push((who.to_string(), text)),
            (Some(at), None) => {
                self.flags.remove(at);
            }
            (None, None) => {}
        }
    }

    fn drop_flag(&mut self, who: &str) {
        self.set_flag(who, None);
    }

    fn save(&mut self) {
        self.out.push(Effect::Save(self.record.clone()));
    }

    fn remember(&mut self, kind: History, text: impl Into<String>) {
        self.out.push(Effect::Remember { kind, text: text.into() });
    }

    fn log(&mut self, level: Level, text: impl Into<String>) {
        self.out.push(Effect::Log { level, text: text.into() });
    }

    fn emit(&mut self, event: Event) {
        self.out.push(Effect::Event(event));
    }
}

// ---- what can be read off a manager ---------------------------------------------------------------------------------

impl Manager {
    /// Its phase.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Its settings.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// What's kept about it (as last saved).
    pub fn record(&self) -> &Record {
        &self.record
    }

    /// Huragok as a whole: normal, stopping everything, or closing.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The countdown under way.
    pub fn countdown(&self) -> Option<&Countdown> {
        self.countdown.as_ref()
    }

    /// The restart planned.
    pub fn planned(&self) -> Option<&Plan> {
        self.planned.as_ref()
    }

    /// Why it waits to start, while it does.
    pub fn waiting(&self) -> Option<&Waiting> {
        self.waiting.as_ref()
    }

    /// Why its last stop left its process running; `None` when it didn't.
    pub fn stop_failed(&self) -> Option<&str> {
        self.stop_failed.as_deref()
    }

    /// The jobs waiting for its next start.
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    /// The job running now, while it's preparing.
    pub fn job_running(&self) -> Option<&Job> {
        self.preparing.first().filter(|_| self.phase == Phase::Preparing)
    }

    /// Its process, while it runs.
    pub fn process(&self) -> Option<Process> {
        self.process
    }

    /// Its console, as last seen.
    pub fn console(&self) -> &Console {
        &self.console
    }

    /// Players on, as read since the console connected (`None`: not read yet).
    pub fn players(&self) -> Option<u32> {
        self.players
    }

    /// Its game, as last said.
    pub fn game(&self) -> Option<&Game> {
        self.game.as_ref()
    }

    /// A game is being played on it (not its lobby, a ballot or the results).
    pub fn in_game(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.phase == GamePhase::Playing)
    }

    /// Where `stop everything` is done with it: settled, or its stop left the process running.
    pub fn settled(&self) -> bool {
        self.phase.is_settled() || self.stop_failed.is_some()
    }

    /// How long this run has been up.
    pub fn uptime_at(&self, now: &Now) -> Option<Duration> {
        self.run_start.map(|start| now.mono.since(start))
    }

    /// How long until it tries again: in backoff, or FAULTED with a try to come.
    pub fn retry_in(&self, now: &Now) -> Option<Duration> {
        match self.phase {
            Phase::Backoff => Some(self.backoff_until.since(now.mono)),
            Phase::Faulted if self.record.wanted => self.retry_due.map(|due| due.since(now.mono)),
            _ => None,
        }
    }

    /// Known to have nobody on, as of `now`.
    pub fn empty_at(&self, now: &Now) -> bool {
        self.players == Some(0)
            && match self.console {
                Console::Connected => true,
                Console::Absent => self.status_at.is_some_and(|at| now.mono.since(at) <= FRESH),
                _ => false,
            }
    }

    /// Automatic restarts in the last hour: a count, shown and alerted on, that holds nothing up.
    pub fn restarts_lately(&self, now: &Now) -> usize {
        self.restarts.iter().filter(|at| now.since(**at) < HOUR).count()
    }

    /// How long both its console and its status.json have been silent; `None` before either was ever heard. A
    /// connected console counts as heard. The keepalive judges a hang on this, never on the file alone (X1).
    pub fn quiet_for(&self, now: &Now) -> Option<Duration> {
        let console = if self.console == Console::Connected { Some(now.mono) } else { self.console_heard };
        let last = match (console, self.status_at) {
            (Some(a), Some(b)) => a.max(b),
            (one, other) => one.or(other)?,
        };
        Some(now.mono.since(last))
    }

    /// The next daily restart, while one is set.
    pub fn next_daily(&self, now: &Now) -> Option<Timestamp> {
        self.config.daily_restart?.next(now)
    }

    /// `"daily restart 04:00 (in 3h 12m)"`, or `""`.
    pub fn next_daily_text(&self, now: &Now) -> String {
        match (self.config.daily_restart, self.next_daily(now)) {
            (Some(time), Some(at)) => format!("daily restart {time} (in {})", format_duration(now.until(at))),
            _ => String::new(),
        }
    }

    /// The notes parts have put on its line, in the order set.
    pub fn flags(&self) -> impl Iterator<Item = &str> {
        self.flags.iter().map(|(_, text)| text.as_str())
    }

    pub(crate) fn phase_since(&self) -> Mono {
        self.phase_since
    }

    pub(crate) fn launched_at(&self) -> Mono {
        self.launched_at
    }

    pub(crate) fn coming_back(&self) -> bool {
        self.coming_back
    }

    /// Where a restart is before its stop: checking its settings, or saving its game.
    pub(crate) fn restart_step(&self) -> Option<&'static str> {
        match self.stage {
            Some(Stage::Checking { .. }) => Some("checking its settings"),
            Some(Stage::Saving(_)) => Some("saving its game"),
            _ => None,
        }
    }

    pub(crate) fn retry_due(&self) -> Option<Mono> {
        self.retry_due
    }

    pub(crate) fn reachable_at(&self, now: &Now) -> bool {
        match self.console {
            Console::Connected => true,
            Console::Absent => self.status_at.is_some_and(|at| now.mono.since(at) <= FRESH),
            _ => false,
        }
    }

    pub(crate) fn status_age(&self, now: &Now) -> Option<Duration> {
        self.status_at.map(|at| now.mono.since(at))
    }
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Why a restart's check that ran out of time didn't let it go ahead: said as that, never as a problem in its settings
/// (a big Workshop item its settings name may still be downloading inside it).
fn too_slow() -> String {
    format!("`dedicated check` didn't finish within {}", format_duration(CHECK_WAIT))
}

/// What an answer given before a restart's check adds (a countdown first, or after the game): when `dedicated check`
/// runs and what a problem it finds does, so the answer never reads as the restart done (decided 24 December 2026).
/// Nothing for a restart that isn't checked (its game alone, or through its own console).
fn check_comes(when: &str, unchecked: bool, not_working: bool) -> String {
    match (unchecked, not_working) {
        (true, _) => String::new(),
        (false, false) => format!("; `dedicated check` runs {when}, and a problem it finds leaves it running (its row says why)"),
        (false, true) => format!("; `dedicated check` runs {when}, and a problem it finds stops it"),
    }
}

fn millis(seconds: u64) -> i64 {
    i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX)
}

fn tail(lines: &[String], count: usize) -> &[String] {
    &lines[lines.len().saturating_sub(count)..]
}
