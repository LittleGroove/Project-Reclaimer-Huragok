//! One server, wired: its Superintendent (the state machine, `superintendent::Manager`) and everything it plugs into,
//! as the machine's documentation says (`crates/superintendent/src/lib.rs`, "How the other pieces plug in"):
//!
//! - **the process backend** runs `Launch`, `Stop` (off the loop: the Ctrl+Break helper can take seconds) and `Kill`,
//!   and its exits come back as `Exited` with the console's last lines; `server_process` follows each launch and exit;
//! - **the console** (`rcon`): its notices are `Console`, `Players` (read since it connected), `Game`; `Rcon` effects
//!   are sent once, each answered once; `WakeConsole` looks again at once;
//! - **the status reader**: status.json's age is `Status`; for a server with no console its feed stands in;
//! - **the port watch and the supervision reader**: `Ports` every tick (the table read once a second for every
//!   server), `Supervision` every 5 s, both fresh on `Look`;
//! - **the log tailer**: server.log's lines (the lockout to the console client, a server online wakes it, what the
//!   watchdog hears) and the program's console (its game restarted by itself is `GameCrashed`), every line of which
//!   goes into the database too (`output`: zstd chunks, the console log only a spool);
//! - **the database writer**: `Save`, `CountRestart`, `UncountRestart`, `Remember` and `Log`;
//! - **the watchdog** once a minute, **the keepalive** every `check_seconds`, the **restart-loop alert** (F1) every
//!   tick, its last raise kept in `cooldowns` (X6); their restarts go to the machine as automatic restarts;
//! - **the priority keeper** on the whole tree, every 5 s;
//! - **the warnings** (`crates/warnings`), each source synced into the book when it's looked at: its folder (as it's
//!   found and whenever it changes), the stats relay's setting, supervision.json's crash loop (every 5 s), its
//!   version (as its console or status.json says it), a reload's answer, the games it couldn't play (its console and
//!   server.log), the firewall (from the fleet); a start of the program by Huragok ends what lasts until then, and
//!   what has a time lapses at it. Raised and cleared are said in the log and handed to the Discord bot;
//! - **the surface guards** (D31, `crate::guarded`): every reader of its Project Reclaimer surfaces (its console, its
//!   server.log and output, status.json, supervision.json, stats-key.json, dedicated.toml, `dedicated check`'s words)
//!   says what it met that it doesn't know, and its version says which readers it's newer than; its row says which are
//!   unverified, and the warnings say each.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use process::{Backend, ConsoleLog, Launch, Launched, PortWatch, PriorityKeeper, ProcessTable};
use rcon::{Notice, Rcon};
use serde_json::{Value, json};
use serverlog::{ConsoleEvent, CrashKind, LogEvent, LogReader, Tail, Version, parse_console_line, unread_output_line};
use surfaces::{Guard, Reader, Streak, Unexpected};
use superintendent::jiff::Timestamp;
use superintendent::{
    Answer, Command, Config, Console, Effect, Event, Input, Kept, Level, Manager, Now, Phase, Ports, Request, RequestId,
    Supervision,
};
use watchdog::status::{Reading, Seen};
use watchdog::{Cadence, Keepalive, Look, RestartAlert, StatusFeed, Watchdog};

use crate::folders::Found;
use crate::ipc::Row;
use crate::live::{Live, REFRESH};
use crate::outbox::Outbox;
use crate::output::{Output, Resume};
use crate::say::{Line, Out, from};
use crate::settings::{ServerSettings, Settings};
use crate::store::Store;
use warnings::checks;
use warnings::{Change, Finding};

/// How often a server with a console has its status.json read (its age only).
const STATUS_EVERY: Duration = watchdog::status::READ_EVERY;
/// How often a server with no console has it read: it stands in for the console.
const STATUS_EVERY_WITHOUT_CONSOLE: Duration = watchdog::status::READ_EVERY_WITHOUT_CONSOLE;
/// supervision.json is read at most this often (the Python version's `SUPERVISION_LOOK`).
const SUPERVISION_EVERY: Duration = Duration::from_secs(5);
/// The watchdog judges once a minute.
const MINUTE: Duration = Duration::from_secs(60);
/// The first Project Reclaimer whose server.log names each map file its game opens whole (`[maps] <map> opens
/// <path>`, a mod's folder in it), so which mods a server uses is read from the server itself (D48; checked on a
/// hidden 0.10.12 server, 3 December 2026). 0.10.5 named some by their place in the game folder alone.
pub const MAPS_SAID_FROM: Version = Version::new(0, 10, 12);
/// The restart-loop alert's key in `cooldowns`.
fn alert_key(id: i64) -> String {
    format!("restart_alert:{id}")
}

/// What reaches the fleet's loop from elsewhere: the console clients, the stop helper, the local connection.
pub enum Msg {
    /// A console client's notice.
    Rcon {
        /// The server.
        id: i64,
        /// Its unit's generation (a server forgotten and found again is a new unit).
        generation: u64,
        /// What it said.
        notice: Notice,
    },
    /// The answer to a command the machine sent.
    RconDone {
        /// The server.
        id: i64,
        /// Its unit's generation.
        generation: u64,
        /// The machine's call.
        call: superintendent::Call,
        /// What it said, or why it failed.
        result: Result<String, String>,
        /// It was sent and no reply came: it may have run (P4).
        no_reply: bool,
    },
    /// `dedicated check`'s answer, before a restart (D41).
    Checked {
        /// The server.
        id: i64,
        /// Its unit's generation.
        generation: u64,
        /// The machine's call.
        call: superintendent::Call,
        /// What it said, or what it found wrong.
        result: Result<String, String>,
        /// What its reader met in its words that it doesn't know (D31).
        unexpected: Vec<String>,
    },
    /// The console's `status` and `players` replies.
    Refreshed {
        /// The server.
        id: i64,
        /// Its unit's generation.
        generation: u64,
        /// `status`'s data.
        status: Option<Value>,
        /// `players`' data.
        players: Option<Value>,
        /// `state`'s data (`{restore_state, saved}`), asked once a connection.
        state: Option<Value>,
        /// `vpn`'s data (the VPN block, its lists), asked once a connection and every ten minutes (P14).
        vpn: Option<Value>,
        /// `health`'s data (0.10 and later): how it keeps up (P27).
        health: Option<Value>,
        /// How long `status` took to answer.
        latency_ms: f64,
        /// When `status` was asked, before `players`: an event Vergil hears after it is newer than these replies,
        /// which are handed over once the last has answered (the audit of 7 December 2026, D1).
        asked: Instant,
    },
    /// The clean stop couldn't be sent.
    StopNotSent {
        /// The server.
        id: i64,
        /// Its unit's generation.
        generation: u64,
        /// Why.
        why: String,
    },
    /// An exchange the stats relay passed on, for the stats (`relay`).
    Stats(stats::relay::Exchange),
    /// What came of one of the Discord bot's requests, or what its gateway said.
    Discord(discord::Input),
    /// A request over the local connection; its answer goes back on `reply` (never acted on once nobody waits).
    Ask {
        /// The request.
        request: crate::ipc::Request,
        /// Where its answer goes.
        reply: tokio::sync::oneshot::Sender<crate::ipc::Reply>,
    },
    /// The answers to one of Vergil's jobs (from a server's outbox).
    VergilDone {
        /// The job's ticket.
        ticket: u64,
        /// What became of each of its commands.
        answers: Vec<vergil::Answer>,
    },
    /// What the firewall says of a server's program (looked at off the loop).
    Firewall {
        /// The program.
        program: PathBuf,
        /// What the system said.
        firewall: warnings::Firewall,
    },
    /// A window watches (`feed`): its updates go into `queue`, one line each.
    Watch {
        /// The server whose console it wants.
        console: Option<String>,
        /// The last event it has.
        after: Option<i64>,
        /// Where its updates go.
        queue: tokio::sync::mpsc::Sender<String>,
    },
    /// Huragok closes; the servers keep running (A1).
    Close {
        /// Where the answer goes, for `huragok stop`.
        reply: Option<tokio::sync::oneshot::Sender<crate::ipc::Reply>>,
    },
    /// One server's word on an address being checked (P13: `fleet::checking`).
    IpChecked {
        /// The check.
        number: u64,
        /// What it said.
        checked: Box<vergil::vpn::Checked>,
    },
    /// What a server card's Check for updates found (Discord), once GitHub answered.
    UpdatesChecked {
        /// The bot's ask.
        ask: u64,
        /// What the look for Huragok's own new version said.
        reply: Box<crate::ipc::Reply>,
    },
}

/// What a unit needs from the fleet for one step.
pub struct Ctx<'a> {
    /// Now, on both clocks.
    pub now: Now,
    /// The database.
    pub store: &'a mut Store,
    /// The process backend.
    pub backend: &'a Arc<Backend>,
    /// The runtime the console clients run on.
    pub rt: &'a tokio::runtime::Handle,
    /// The fleet's own queue.
    pub tx: &'a Sender<Msg>,
    /// Where lines go.
    pub out: Out,
    /// Huragok's settings.
    pub settings: &'a Settings,
    /// The port watch, shared by every server.
    pub ports: &'a mut PortWatch,
    /// The stats relay.
    pub relay: &'a mut crate::relay::Relaying,
    /// Every server's warnings.
    pub warnings: &'a mut warnings::Book,
}

impl Ctx<'_> {
    fn say(&mut self, target: &str, level: Level, server: (i64, &str), kind: &str, text: &str, data: Option<String>) {
        let line = Line { target, level, server: Some(server), kind, text, data };
        self.out.say(self.store, &self.now, line);
    }
}

/// What a server's log says that Vergil needs: the fleet hands it on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForVergil {
    /// A player proved who they are (0.10): their name is the console's to give now.
    Named,
    /// The server turned down a vote as it was called (0.9).
    VoteRefused {
        /// Who called it.
        caller: String,
        /// Why.
        reason: String,
    },
}

/// What a server's console and machine say that the updates need (`crate::updates`): the fleet hands it on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForUpdates {
    /// Huragok started its program: its own updater looks as it starts.
    Started,
    /// It said its version (its console signing in, or its status.json).
    Version(String),
    /// A new game started on it (its console's `on port …`).
    GameStarted,
    /// It put a Project Reclaimer release in itself (`[update] Project Reclaimer X is in place`).
    Updating(Option<String>),
    /// Its own updater is downloading a release (`[update] downloading Project Reclaimer X`): it stops its game in a
    /// few seconds.
    Downloading(String),
    /// What its own updater said at its start.
    SelfUpdate(String),
    /// Its own update failed.
    UpdateFailed(String),
    /// A `[workshop] <item>:` line.
    Workshop {
        /// The item.
        item: u64,
        /// What it says.
        text: String,
    },
    /// Its game was restarted over its console, for this reason.
    GameRestarted(String),
    /// A restart planned for this reason didn't happen (its console's link dropped, or `dedicated check` refused it,
    /// D41): what planned it plans it again while it's still wanted.
    NotRestarted(String),
    /// A restart planned for this reason was called off by a person (a countdown or a plan after the game): what
    /// planned it leaves it be for now.
    CalledOff(String),
}

/// Who asked a server for something, for its answer.
enum Asker {
    Watchdog,
    Keepalive,
}

/// The machine's settings for a server: Huragok's, its own over them, and what its folder says.
pub fn config_for(found: &Found, own: &ServerSettings, settings: &Settings) -> Config {
    Config {
        autostart: own.autostart,
        daily_restart: own.daily_restart.unwrap_or(settings.daily_restart),
        restarts: settings.restarts.clone(),
        stop_timeout_seconds: settings.stop_timeout,
        game_port: found.game_port,
        rcon_port: found.rcon_port,
        config_file: found.config_file.clone(),
        errors: found.errors.clone(),
        name: settings.name.clone(),
    }
}

/// One server, wired.
pub struct Unit {
    /// Its id.
    pub id: i64,
    /// Its generation: a server forgotten and found again is a new unit, and old answers aren't its.
    pub generation: u64,
    /// What its folder says.
    pub found: Found,
    /// Its own settings.
    pub own: ServerSettings,
    /// Its Superintendent.
    pub manager: Manager,
    /// Forgotten once it stops: its folder has gone.
    pub forget_when_stopped: bool,
    server: Option<process::Server>,
    console: ConsoleLog,
    console_tail: Tail,
    /// Lines of the console log already in the database, left out as it's read again from its start.
    console_skip: usize,
    /// The run its console log holds, as read: its start line and how many of its lines are read (the start line
    /// among them), noted with each chunk written ([`Store::console_run`]).
    console_run: Option<(String, usize)>,
    /// The Python Huragok's console file for it, read in place of its own spool while the process Python started
    /// before the takeover runs (D49; audit 2026-12-07, B4).
    python_console: Option<PathBuf>,
    /// Its output on its way into the database.
    output: Output,
    /// Once its spool has been read at the start, it's emptied if no process of its own writes into it.
    empty_spool: bool,
    log: LogReader,
    rcon: Option<Rcon>,
    /// Why its console can't be reached, by kind, as its client last said (P6); `None` while connected.
    offline: Option<rcon::Why>,
    feed: StatusFeed,
    cadence: Cadence,
    live: Live,
    watchdog: Watchdog,
    keepalive: Keepalive,
    alert: RestartAlert,
    priority: PriorityKeeper,
    restarts: Vec<Timestamp>,
    status_due: Instant,
    supervision_due: Instant,
    minute_due: Instant,
    keepalive_due: Instant,
    refresh_due: Option<Instant>,
    /// Until then its ports are read afresh, never from the shared table: that may have been read before its process
    /// exited, and a reading from before its exit is never trusted (X3).
    fresh_ports_until: Option<Instant>,
    next_request: RequestId,
    /// Its machine's answers nobody has taken yet: one given after the step that took its request (a restart now
    /// waiting for its check) waits here for the fleet ([`Unit::take_answers`]).
    answers: Vec<(RequestId, Answer)>,
    said: HashSet<String>,
    /// Vergil's jobs for its console, one at a time (its own task: a frozen server holds up only itself).
    outbox: Option<Arc<Outbox>>,
    /// What its log said that Vergil needs, until the fleet takes it.
    for_vergil: Vec<ForVergil>,
    /// It crashed, failed to start or was given up on, and isn't up again yet: an outage, for the event rules (E9).
    crashed: bool,
    /// The ports its process holds while it runs: its folder's as it was started, or found running (D41: its restart's
    /// `dedicated check` names them in use, and they don't count). `None` while it isn't running.
    held: Option<process::Held>,
    /// Its news for the Discord bot (its bus name and data), until the fleet takes it.
    for_discord: Vec<(&'static str, Value)>,
    /// What the updates need to hear, until the fleet takes it.
    for_updates: Vec<ForUpdates>,
    /// Its starts (false) and restarts on purpose (true) since the event rules were last told (`server_started`,
    /// `server_restarted`).
    for_rules: Vec<bool>,
    /// The version it runs, as its console or status.json last said it.
    pub version: Option<String>,
    /// Where its films go, when it records them, as last read from its dedicated.toml (read again each minute).
    films: std::cell::RefCell<Option<(Instant, Option<String>)>>,
    /// The games it couldn't play, for naming one its supervisor gives by number.
    skips: warnings::Skips,
    /// Its readers of Project Reclaimer: its version, and what each met that it doesn't know (D31).
    guard: Guard,
    /// Its console's `state` (restore_state) was asked on this connection.
    state_asked: bool,
    /// When its VPN block is next looked at (P14): `None` as its console signs in.
    vpn_due: Option<Instant>,
    /// The maps its game has played since it last started (lower case): a Workshop mod's map stays open in its game
    /// from the first time it's played (S1, D48). `None` when that start wasn't seen (a run picked up).
    played: Option<std::collections::BTreeSet<String>>,
    /// The Workshop items whose files its game opened since it last started, as its own server.log says (`[maps] <map>
    /// opens <path>`: D48 from the server itself, decided 2026-12-03).
    opened: std::collections::BTreeSet<u64>,
    /// Its drain job (`updates::workshop::DRAIN_JOB`) is running: it's held down until a mod update on its content
    /// folder is in.
    draining: bool,
    /// status.json's failed reads in a row: one is a file caught mid-write.
    status_failures: Streak,
    /// supervision.json's.
    supervision_failures: Streak,
    /// What it plays, its rounds, the players a crash dropped (E8: `crate::playing`).
    playing: crate::playing::Playing,
    /// Its own `round_balance` (0.10.12's `[teams]`), as its `status` last said it; `None` before one is read, or from
    /// a program without team settings.
    round_balance: Option<bool>,
    /// What its whole process tree used at the minute's last look, MB (`None`: not running, or not measured): the
    /// watchdog's memory case (decided 4 December 2026).
    memory_mb: Option<f64>,
    /// Its rounds record of the last days in a line, for its row (decided 4 December 2026): read again each minute and as
    /// a round is kept.
    rounds_line: String,
    /// Its game crashed and hasn't started again yet: Discord's alert for it closes as it does (decided 4 December 2026).
    game_down: bool,
    /// Which of its crash lines are one crash said again (audit 2026-12-07, E5).
    crash_lines: CrashLines,
}

impl Unit {
    /// A unit for server `id`, booted: its machine made with what was kept (its row, its last hour's restarts, its
    /// process if it was picked up), and its console client started.
    #[allow(clippy::too_many_arguments)] // a server's own parts, as found
    pub fn new(
        id: i64,
        generation: u64,
        found: Found,
        own: ServerSettings,
        kept: Kept,
        server: Option<process::Server>,
        console: ConsoleLog,
        ctx: &mut Ctx<'_>,
    ) -> Unit {
        let config = config_for(&found, &own, ctx.settings);
        let restarts = kept.restarts.clone();
        let raised = ctx.store.cooldown(&alert_key(id)).and_then(|until| {
            Timestamp::from_second(until).ok().map(|until| until - watchdog::REPEAT)
        });
        let (manager, effects) = Manager::new(config, kept, &ctx.now);
        let now = Instant::now();
        // Its console log holds one run: picked up after the lines of it the database has already. Where reading stood
        // is noted with each chunk, out of the console's 7 days' reach; a run from before that is counted from its
        // start line in the chunks, and read from its end when that has gone (audit 2026-12-07, B3)
        let spool = console.lines();
        let noted = ctx.store.console_run(id).filter(|(start, _)| spool.iter().any(|line| line == start));
        let stored = noted.or_else(|| crate::output::since_last_start(ctx.store.conn(), id).ok().flatten());
        let newest = crate::output::newest_stored(ctx.store.conn(), id).ok().flatten();
        let (console_tail, console_skip, console_run) = match crate::output::resume(&spool, stored.as_ref(), newest) {
            Resume::After(skip) => {
                let run = stored.filter(|(start, _)| skip > 0 && spool.iter().any(|line| line == start));
                (Tail::from_start(console.path(), Vec::new()), skip, run)
            }
            Resume::End => (Tail::new(console.path(), Vec::new()), 0, None),
        };
        drop(spool);
        // A process the Python Huragok started before the takeover writes Python's console file, not this spool: that
        // file is followed from its end until the process ends, then its own spool from its next start (D49). Nobody
        // read it before, so a game crash, a held mod update and its own self-update went unseen until it restarted
        let python_console = server
            .as_ref()
            .and_then(|server| crate::handover::python_console(ctx.store.conn(), &found.name, server.process()))
            .filter(|path| !crate::places::same_place(path, console.path())); // a record a handing back wrote: its own
        let (console_tail, console_skip, console_run) = match &python_console {
            Some(path) => (Tail::new(path, Vec::new()), 0, None),
            None => (console_tail, console_skip, console_run),
        };
        let empty_spool = server.is_none();
        let log = LogReader::server_log(&found.data_dir);
        let mut unit = Unit {
            id,
            generation,
            own,
            manager,
            forget_when_stopped: false,
            server,
            console,
            console_tail,
            console_skip,
            console_run,
            python_console,
            output: Output::default(),
            empty_spool,
            log,
            rcon: None,
            offline: None,
            feed: StatusFeed::new(),
            cadence: Cadence::new(),
            live: Live::default(),
            watchdog: Watchdog::new(ctx.settings.watchdog.clone(), &ctx.now),
            keepalive: Keepalive::new(ctx.settings.keepalive.clone()),
            alert: RestartAlert::new(raised),
            priority: PriorityKeeper::default(),
            restarts,
            status_due: now,
            supervision_due: now,
            minute_due: now + MINUTE,
            memory_mb: None,
            rounds_line: String::new(),
            game_down: false,
            crash_lines: CrashLines::default(),
            keepalive_due: now,
            refresh_due: None,
            fresh_ports_until: None,
            next_request: 0,
            answers: Vec::new(),
            said: HashSet::new(),
            outbox: None,
            for_vergil: Vec::new(),
            crashed: false,
            held: None,
            for_discord: Vec::new(),
            for_updates: Vec::new(),
            for_rules: Vec::new(),
            version: None,
            films: std::cell::RefCell::new(None),
            skips: warnings::Skips::default(),
            guard: Guard::new(&crate::guarded::READERS),
            state_asked: false,
            vpn_due: None,
            played: None,
            opened: std::collections::BTreeSet::new(),
            draining: false,
            status_failures: Streak::new(watchdog::status::UNREADABLE_AFTER),
            supervision_failures: Streak::new(watchdog::status::UNREADABLE_AFTER),
            playing: crate::playing::Playing::default(),
            round_balance: None,
            found,
        };
        // Its warnings: those kept from before are shown already; these are looked at afresh (nothing raised again)
        unit.look_at_folder(ctx);
        unit.forget_outdated_readers(ctx, None);
        unit.config_read(ctx);
        if let Some(path) = unit.python_console.clone() {
            let text = format!("its console output is read from the Python Huragok's file ({}) until it next starts", path.display());
            unit.note(ctx, Level::Info, &text);
        }
        unit.warn(ctx, "settings", checks::stats_relay(ctx.settings.stats_relay).into_iter().collect());
        for problem in unit.own.problems.clone() {
            unit.note(ctx, Level::Warning, &problem);
        }
        let mut queue = VecDeque::new();
        for effect in effects {
            unit.perform(effect, ctx, &mut queue);
        }
        unit.drain(queue, ctx);
        if unit.found.has_console {
            unit.start_console(ctx);
        } else {
            unit.step(Input::Console(Console::Absent), ctx);
        }
        unit
    }

    fn name(&self) -> String {
        self.found.name.clone()
    }

    /// A line of its own, the Superintendent's.
    fn log(&self, ctx: &mut Ctx<'_>, target: &str, level: Level, text: &str) {
        ctx.say(target, level, (self.id, &self.found.name), "log", text, None);
    }

    /// Said once for each run of Huragok (a warning about its folder, say).
    fn note(&mut self, ctx: &mut Ctx<'_>, level: Level, text: &str) {
        if self.said.insert(text.to_string()) {
            self.log(ctx, from::FLEET, level, text);
        }
    }

    // ---- its warnings ----------------------------------------------------------------------------------------------

    /// Everything one source finds on it now, synced into the book: what's new raised, what's gone cleared.
    pub(crate) fn warn(&mut self, ctx: &mut Ctx<'_>, source: &str, found: Vec<Finding>) {
        let changes = ctx.warnings.sync(ctx.store.conn(), self.id, source, found, ctx.now.wall.as_second());
        self.changed(ctx, changes);
    }

    /// One finding of a source that sets them one at a time.
    pub(crate) fn warn_one(&mut self, ctx: &mut Ctx<'_>, source: &str, finding: Finding) {
        let changes: Vec<Change> = ctx.warnings.set(ctx.store.conn(), self.id, source, finding, ctx.now.wall.as_second()).into_iter().collect();
        self.changed(ctx, changes);
    }

    /// Its own round balance and Huragok's team balance both on (decided 4 December 2026): a warning,
    /// looked at as its status is read and as its `team_balance` setting changes.
    pub(crate) fn balances_looked_at(&mut self, ctx: &mut Ctx<'_>) {
        let found = checks::balance_twice(self.round_balance == Some(true), self.own.team_balance, &self.found.name, &self.found.config_file);
        self.warn(ctx, "balance", found.into_iter().collect());
    }

    /// Its warnings of these rules (all of them, or one key's), cleared.
    pub(crate) fn unwarn(&mut self, ctx: &mut Ctx<'_>, rules: &[&str], key: Option<&str>) {
        let which = |w: &warnings::Warning| {
            rules.contains(&w.rule.id) && key.is_none_or(|key| w.id.strip_prefix(w.rule.id).and_then(|rest| rest.strip_prefix(':')) == Some(key))
        };
        let changes = ctx.warnings.clear_where(ctx.store.conn(), self.id, which);
        self.changed(ctx, changes);
    }

    /// Raised and cleared, said: a line in the log, and the Discord bot told (it alerts the staff for a rule that
    /// says so). Kept up to date is said nowhere.
    fn changed(&mut self, ctx: &mut Ctx<'_>, changes: Vec<Change>) {
        for change in changes {
            let (name, warning, level, text) = match &change {
                Change::Raised(w) => {
                    let level = if w.kind() == warnings::Kind::Info { Level::Info } else { Level::Warning };
                    ("warning.raised", w, level, w.line())
                }
                Change::Cleared(w) => ("warning.cleared", w, Level::Info, format!("no longer: {}", w.text)),
            };
            let data = json!({
                "id": warning.id, "rule": warning.rule.id, "kind": warning.kind().key(), "text": warning.text,
                "fix": warning.fix, "discord": warning.rule.shows.discord,
            });
            ctx.say(from::WARNINGS, level, (self.id, &self.found.name), name, &text, Some(data.to_string()));
            self.for_discord.push((name, data));
        }
        if let Some(error) = ctx.warnings.take_error() {
            self.note(ctx, Level::Warning, &error);
        }
    }

    /// Its folder's warnings, from what its folder shows now.
    fn look_at_folder(&mut self, ctx: &mut Ctx<'_>) {
        let found = checks::folder(&self.found.look);
        self.warn(ctx, "folder", found);
        self.look_at_plays(ctx);
    }

    /// What it plays from, read and never changed (D30, P29): its playlist and the character mods it names. A key its
    /// reader doesn't know is the program's refusal on a version the reader covers, else the reader's to learn (D31).
    fn look_at_plays(&mut self, ctx: &mut Ctx<'_>) {
        let reader = &warnings::playlists::READER;
        let covered = self.guard.version().is_none_or(|version| reader.covers(version));
        let (found, unexpected) = warnings::playlists::check(&self.found.plays, covered);
        self.warn(ctx, "plays", found);
        if unexpected.is_empty() {
            if !self.guard.unexpected(reader.id).is_empty() {
                self.guard.forget(reader.id);
                self.unwarn(ctx, &[warnings::READER_NEEDS_UPDATE], Some(reader.id));
            }
        } else {
            self.met(ctx, reader, unexpected);
        }
    }

    /// Its films, as Discord's films reader reads them (D21; audit 2026-12-07, C14): what that reader doesn't know in
    /// the films folder's newest `.hash.json` and `.facts.json`, met as a file read whole; nothing (or no films
    /// recorded), its warning gone.
    fn look_at_films(&mut self, ctx: &mut Ctx<'_>) {
        let found = self.films_folder().map(|folder| discord::films::unexpected(Path::new(&folder))).unwrap_or_default();
        self.file_read(ctx, &discord::films::READER, found);
    }

    /// Its rounds record of the last days, read again for its row (decided 4 December 2026).
    fn read_rounds(&mut self, ctx: &mut Ctx<'_>) {
        let since = ctx.now.wall.as_second() - stats::rounds::SHOWN_DAYS * 86_400;
        if let Ok(played) = stats::rounds::played(ctx.store.conn(), Some(self.id), Some(since)) {
            self.rounds_line = stats::rounds::line(&played);
        }
    }

    /// What one of its readers met, from a reader the fleet runs (a game's report, D31).
    pub(crate) fn reader_met(&mut self, ctx: &mut Ctx<'_>, reader: &'static Reader, found: Vec<Unexpected>) {
        self.met(ctx, reader, found);
    }

    /// What the firewall says of its program (never a warning for a server that listens on this computer only).
    pub fn firewall(&mut self, firewall: &warnings::Firewall, ctx: &mut Ctx<'_>) {
        let found = self.found.program.as_deref().and_then(|program| checks::firewall(firewall, program, &self.found.look.bind_address));
        self.warn(ctx, "firewall", found.into_iter().collect());
    }

    /// What Vergil found of its roles (D22): a program without them is warned about, as it needs updating; one with
    /// them clears that.
    pub fn roles(&mut self, has: bool, ctx: &mut Ctx<'_>) {
        self.warn(ctx, "roles", checks::roles(has).into_iter().collect());
    }

    /// The version it runs, as its console or status.json says it: the readers it's newer than get one line, the
    /// warning checks among them (a server newer than every rule was checked on).
    fn version_seen(&mut self, ctx: &mut Ctx<'_>, version: Option<&str>) {
        if let Some(said) = version.map(str::trim).filter(|said| !said.is_empty())
            && self.version.as_deref() != Some(said)
        {
            self.version = Some(said.to_string());
            self.for_updates.push(ForUpdates::Version(said.to_string()));
        }
        if let Some(version) = version.and_then(Version::parse) {
            // `state save` came in 0.10.3: before it a restart isn't preceded by a save (D41)
            self.step(Input::Saves(version >= Version::new(0, 10, 3)), ctx);
            // The guard (D31): a new program's readers start afresh; the readers it's newer than, one line
            self.guard.set_version(Some(version));
            self.forget_outdated_readers(ctx, Some(&version.to_string()));
            // What was met before the version was said is about this version now: its words kept up to date, quietly
            for reader in self.guard.readers().collect::<Vec<_>>() {
                if let Some(finding) = checks::reader_unexpected(&self.guard, reader, crate::guarded::HURAGOK) {
                    self.warn_one(ctx, "guard", finding);
                }
            }
            self.warn(ctx, "readers", checks::readers_behind(&self.guard).into_iter().collect());
        }
    }

    // ---- the surface guards (D31) -----------------------------------------------------------------------------------

    /// What one of its readers met that it doesn't know: kept by the guard, each said once in the log, and the
    /// reader's warning raised (or brought up to date) naming what.
    fn met(&mut self, ctx: &mut Ctx<'_>, reader: &'static Reader, found: Vec<Unexpected>) {
        let new: Vec<Unexpected> = found.into_iter().filter(|what| self.guard.saw(reader.id, what.clone())).collect();
        if new.is_empty() {
            return;
        }
        for what in &new {
            self.note(ctx, Level::Warning, &format!("Huragok's {} met {what}: it reads around it and guesses nothing", reader.name));
        }
        if let Some(finding) = checks::reader_unexpected(&self.guard, reader, crate::guarded::HURAGOK) {
            self.warn_one(ctx, "guard", finding);
        }
    }

    /// Its kept `reader-needs-update` warnings about another Huragok, or another program than `version`, cleared: a
    /// newer Huragok, or a new program, reads afresh.
    fn forget_outdated_readers(&mut self, ctx: &mut Ctx<'_>, version: Option<&str>) {
        let changes = ctx.warnings.clear_where(ctx.store.conn(), self.id, |w| {
            w.rule.id == warnings::READER_NEEDS_UPDATE && checks::reader_warning_outdated(&w.about, crate::guarded::HURAGOK, version)
        });
        self.changed(ctx, changes);
    }

    /// Its dedicated.toml as just read: the keys its reader doesn't know now (the file is read whole each time, so a
    /// key taken out is no longer met); its folder's stats-key.json the same (audit 2026-12-07, B13).
    fn config_read(&mut self, ctx: &mut Ctx<'_>) {
        let config = self.found.unexpected.clone();
        self.file_read(ctx, &crate::folders::CONFIG_READER, config);
        let key = self.found.key_unexpected.clone();
        self.file_read(ctx, &crate::guarded::STATS_KEY_READER, key);
    }

    /// A file read whole as its folder is looked at: what its reader doesn't know now, met; nothing, its warning gone.
    fn file_read(&mut self, ctx: &mut Ctx<'_>, reader: &'static Reader, found: Vec<Unexpected>) {
        if found.is_empty() {
            self.guard.forget(reader.id);
            self.unwarn(ctx, &[warnings::READER_NEEDS_UPDATE], Some(reader.id)); // put right while Huragok was away too
            return;
        }
        if self.guard.unexpected(reader.id) == found.as_slice() {
            return;
        }
        self.guard.forget(reader.id);
        self.met(ctx, reader, found);
    }

    /// Which of its readers are unverified, for its row (`""` with none).
    pub fn unverified(&self) -> String {
        crate::guarded::shown(&self.guard)
    }

    /// Whether the reader that tells its game (its console, or status.json without one) is unverified: its game is
    /// marked so, on its row and on Discord.
    fn game_unverified(&self) -> bool {
        let game_from = if self.found.has_console { rcon::READER.id } else { watchdog::status::READER.id };
        !self.guard.verdict(game_from).is_verified()
    }

    /// A game it couldn't play, from its console or its server.log.
    fn game_skipped(&mut self, ctx: &mut Ctx<'_>, skip: &serverlog::GameSkip) {
        let at = ctx.now.wall;
        let clock = ctx.now.zone.to_datetime(at).strftime("%H:%M").to_string();
        for act in self.skips.heard(skip, at.as_second(), &clock) {
            match act {
                warnings::skips::Act::Set(finding) => self.warn_one(ctx, "skips", finding),
                warnings::skips::Act::Clear { rules, key } => self.unwarn(ctx, &rules, Some(&key)),
            }
        }
    }

    /// Its console's answer to a reload (`control`, with `action` `reload` or `reload_applied`).
    fn reload_answered(&mut self, ctx: &mut Ctx<'_>, data: &serde_json::Map<String, Value>) {
        if !matches!(data.get("action").and_then(Value::as_str), Some("reload" | "reload_applied")) {
            return;
        }
        let ok = data.get("ok").and_then(Value::as_bool).unwrap_or(true);
        let text = data.get("text").and_then(Value::as_str).unwrap_or("");
        match checks::reload(ok, text, &self.found.config_path()) {
            checks::Reload::Refused(finding) => self.warn_one(ctx, "reload", finding),
            checks::Reload::Applied => self.unwarn(ctx, &["plays-reload-refused"], None),
            checks::Reload::Nothing => {
                let said = "its reload was refused because its [[server]] block has another name in its dedicated.toml \
                            now: nothing to put right; Huragok follows a rename at its next start";
                self.log(ctx, from::WARNINGS, Level::Info, said);
            }
        }
    }

    fn start_console(&mut self, ctx: &mut Ctx<'_>) {
        let files = Arc::new(crate::console::Files {
            name: self.found.name.clone(),
            folder: self.found.folder.clone(),
            data_dir: self.found.data_dir.clone(),
        });
        let (notices, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let rcon = Rcon::new(files, notices, rcon::Options::default());
        let runner = rcon.clone();
        ctx.rt.spawn(async move { runner.run().await });
        let outbox = Outbox::new(ctx.tx.clone());
        ctx.rt.spawn(Arc::clone(&outbox).run(rcon.clone()));
        self.outbox = Some(outbox);
        let (tx, id, generation) = (ctx.tx.clone(), self.id, self.generation);
        ctx.rt.spawn(async move {
            while let Some(notice) = heard.recv().await {
                if tx.send(Msg::Rcon { id, generation, notice }).is_err() {
                    break;
                }
            }
        });
        self.rcon = Some(rcon);
    }

    /// Its console client stops (Huragok closes, or the server is forgotten).
    pub fn stop_console(&mut self) {
        if let Some(rcon) = self.rcon.take() {
            rcon.stop();
        }
        if let Some(outbox) = self.outbox.take() {
            outbox.stop();
        }
    }

    /// Whether its process is one of Huragok's own, alive as far as the backend knows.
    pub fn alive(&self) -> bool {
        self.server.is_some()
    }

    /// One input, and every input its effects bring, in order. The answers to requests are kept for whoever asked
    /// ([`Unit::ask_or_wait`], [`Unit::take_answers`]).
    pub fn step(&mut self, input: Input, ctx: &mut Ctx<'_>) {
        if let Input::Game(superintendent::Game { phase: superintendent::GamePhase::Playing, map: Some(map), .. }) = &input
            && let Some(played) = self.played.as_mut()
        {
            played.insert(map.trim().to_lowercase());
        }
        self.drain(VecDeque::from([input]), ctx)
    }

    /// Whether its game may have a Workshop item's map open, so it uses the mod (D48). From the server itself where it
    /// can be believed ([`MAPS_SAID_FROM`] on, its server.log reader verified for its version, D31): its log names
    /// every map file its game opens, whole, so it uses the mod when its game opened a file of the mod's folder since
    /// it last started (decided 2026-12-03). Otherwise (an older or unknown version, a newer one, or a line the
    /// reader doesn't know) today's rule: it played one of these maps since its game last started (lower case titles
    /// and stems; a Workshop item's `workshop:<item>/` too). A start not seen counts as using it either way.
    pub fn may_have_open(&self, maps: &[String], item: u64) -> bool {
        let Some(played) = self.played.as_ref() else { return true };
        if self.says_its_maps() {
            return self.opened.contains(&item);
        }
        let prefix = format!("workshop:{item}/");
        played.iter().any(|map| map.starts_with(&prefix) || maps.contains(map))
    }

    /// Its server.log can be believed to name every mod map its game opens: its version is [`MAPS_SAID_FROM`] or later
    /// and its log reader is verified for it (D31). Else [`Unit::may_have_open`] falls back to the maps it played.
    pub fn says_its_maps(&self) -> bool {
        let version = self.version.as_deref().and_then(Version::parse);
        version.is_some_and(|version| version >= MAPS_SAID_FROM) && self.guard.verdict(serverlog::LOG_READER.id).is_verified()
    }

    /// Its game started afresh (its program started, or a new game worker): no map is open in it yet.
    fn game_started_afresh(&mut self) {
        self.played = Some(std::collections::BTreeSet::new());
        self.opened.clear();
        self.playing.game_started();
    }

    /// Whether it's held down by its drain job now.
    pub fn draining(&self) -> bool {
        self.draining
    }

    /// The mod update it was stopped for is in (or won't go in, D48): its drain job is done and it starts; one that
    /// hasn't stopped yet has its stop called off. Whether it was held down.
    pub fn release(&mut self, ctx: &mut Ctx<'_>) -> bool {
        let key = updates::workshop::DRAIN_JOB.to_string();
        if self.draining {
            self.draining = false;
            self.step(Input::JobDone { key, result: Ok("the mod update it was stopped for is in: starting".into()) }, ctx);
            true
        } else {
            self.ask(Request::DropJob { key }, ctx);
            self.ask(Request::CallOff { reason: updates::workshop::REASON.into() }, ctx);
            false
        }
    }

    fn drain(&mut self, mut queue: VecDeque<Input>, ctx: &mut Ctx<'_>) {
        let mut steps = 0;
        while let Some(input) = queue.pop_front() {
            steps += 1;
            if steps > 64 {
                // Never in practice: each input settles in a step or two. A loop here mustn't hold every server up
                self.log(ctx, from::SUPERINTENDENT, Level::Error, "too many steps at once; the rest wait for the next tick");
                break;
            }
            let effects = self.manager.step(input, &ctx.now);
            for effect in effects {
                self.perform(effect, ctx, &mut queue);
            }
        }
    }

    /// Asks it for something: its answer (every request is answered in the step that takes it; one answered later,
    /// once its console replies, says it's under way).
    pub fn ask(&mut self, request: Request, ctx: &mut Ctx<'_>) -> Answer {
        self.ask_or_wait(request, ctx).unwrap_or_else(|_| Answer::yes("under way"))
    }

    /// [`Unit::ask`], for a request its machine may answer later (a restart now waiting for its `dedicated check`,
    /// [`superintendent::Restart::answer_once_checked`]): its answer, or the number its answer will come with
    /// ([`Unit::take_answers`]).
    pub fn ask_or_wait(&mut self, request: Request, ctx: &mut Ctx<'_>) -> Result<Answer, RequestId> {
        self.next_request += 1;
        let id = self.next_request;
        self.step(Input::Request { id, request }, ctx);
        match self.answers.iter().position(|(answered, _)| *answered == id) {
            Some(at) => Ok(self.answers.remove(at).1),
            None => Err(id),
        }
    }

    /// The answers its machine gave after the step that took their request, taken: the fleet hands on those it waits
    /// for and lets the rest go (an answer [`Unit::ask`] already called under way).
    pub fn take_answers(&mut self) -> Vec<(RequestId, Answer)> {
        std::mem::take(&mut self.answers)
    }

    // ---- what the machine says to do -------------------------------------------------------------------------------

    fn perform(&mut self, effect: Effect, ctx: &mut Ctx<'_>, queue: &mut VecDeque<Input>) {
        match effect {
            Effect::Launch => queue.push_back(self.launch(ctx)),
            Effect::Stop => match self.server.as_ref().map(process::Server::process) {
                Some(process) => {
                    let (backend, tx, id, generation) = (Arc::clone(ctx.backend), ctx.tx.clone(), self.id, self.generation);
                    std::thread::spawn(move || {
                        if let Err(why) = backend.stop_process(process) {
                            let _ = tx.send(Msg::StopNotSent { id, generation, why });
                        }
                    });
                }
                None => queue.push_back(Input::StopNotSent),
            },
            Effect::Kill => {
                if let Some(server) = self.server.as_mut() {
                    ctx.backend.kill(server);
                }
            }
            Effect::WakeConsole => {
                if let Some(rcon) = &self.rcon {
                    rcon.wake();
                }
            }
            Effect::Look => {
                queue.push_back(Input::Ports(self.ports_now()));
                queue.push_back(Input::Supervision(self.supervision(ctx)));
                self.supervision_due = Instant::now() + SUPERVISION_EVERY;
            }
            Effect::Rcon { call, command } => self.send(call, command, ctx, queue),
            // `dedicated check` on its own file, in its own folder, off the loop (D41, P1)
            Effect::Check { call } => {
                let Some(program) = self.found.program.clone() else {
                    queue.push_back(Input::Checked { call, result: Err(crate::folders::no_program()) });
                    return;
                };
                let (folder, config) = (self.found.folder.clone(), self.found.config_file.clone());
                // Checked alone, as its start runs it, its own ports (in use while it runs) not counted
                let of = process::CheckOf { server: self.found.name.clone(), holds: self.held };
                let (tx, id, generation) = (ctx.tx.clone(), self.id, self.generation);
                // The machine gives up at CHECK_WAIT and says so (out of time, never a problem found); the program is
                // ended a moment after, its late answer ignored
                let limit = superintendent::CHECK_WAIT + Duration::from_secs(5);
                std::thread::spawn(move || {
                    let process::Checked { result, unexpected } = process::check(&program, &folder, &config, &of, limit);
                    let _ = tx.send(Msg::Checked { id, generation, call, result, unexpected });
                });
            }
            // The one job there is: the program file a self-update left, removed while the server is stopped. Any other
            // is answered, never keeping the server down
            Effect::RunJob { key } => {
                if key == updates::workshop::DRAIN_JOB {
                    // Held down until the update on its content folder is in: answered by `release` (D48)
                    self.draining = true;
                    return;
                }
                let result = if key == updates::reclaimer::OLD_FILE_JOB { Ok(self.remove_old_program()) } else { Ok(String::new()) };
                queue.push_back(Input::JobDone { key, result });
            }
            Effect::CancelJob { key } if key == updates::workshop::DRAIN_JOB => self.draining = false,
            Effect::CancelJob { .. } => {}
            Effect::Save(record) => ctx.store.save_state(self.id, &record),
            Effect::CountRestart { at, why } => {
                ctx.store.count_restart(self.id, at, &why);
                self.restarts.push(at);
            }
            Effect::UncountRestart { at } => {
                ctx.store.uncount_restart(self.id, at);
                if let Some(index) = self.restarts.iter().rposition(|counted| *counted == at) {
                    self.restarts.remove(index);
                }
            }
            Effect::Event(event) => self.on_event(event, ctx),
            Effect::Remember { kind, text } => {
                ctx.say(from::SUPERINTENDENT, Level::Info, (self.id, &self.found.name), kind.word(), &text, None);
            }
            Effect::Log { level, text } => self.log(ctx, from::SUPERINTENDENT, level, &text),
            Effect::Answer { id, answer } => self.answers.push((id, answer)),
        }
    }

    fn launch(&mut self, ctx: &mut Ctx<'_>) -> Input {
        let Some(program) = self.found.program.clone() else {
            return Input::LaunchFailed(crate::folders::no_program());
        };
        // The run before, to its last line, into the database: the launch empties the console log
        self.read_console(ctx);
        self.flush_output(ctx);
        let launch = Launch {
            program,
            config: self.found.config_file.clone(),
            folder: self.found.folder.clone(),
            server: self.found.name.clone(),
            stats_server: self.relay_address(ctx),
            console: self.console.clone(),
        };
        match ctx.backend.launch(&launch) {
            Ok(Launched { server, notes }) => {
                for note in notes {
                    self.log(ctx, from::PROCESS, Level::Warning, &note);
                }
                let process = server.process();
                ctx.store.set_process(self.id, Some(process), ctx.now.wall.as_second());
                self.server = Some(server);
                Input::Launched(process)
            }
            Err(why) => Input::LaunchFailed(why),
        }
    }

    /// Where its stats go this run: the relay's address (B1: in its environment, nothing written into its files), or
    /// `None` for its own `stats_server`, with why said once.
    fn relay_address(&mut self, ctx: &mut Ctx<'_>) -> Option<String> {
        let log = self.found.data_dir.join("server.log");
        let (address, said) = ctx.relay.address_for(ctx.store.conn(), ctx.settings.stats_relay, self.id, &self.found.config_path(), &log);
        for (level, _, kind, text) in said {
            ctx.say(crate::relay::FROM, level, (self.id, &self.found.name), kind, &text, None);
        }
        address
    }

    /// Who's on, read again at the next tick (the kill feed met an engine number it doesn't know).
    pub fn refresh_soon(&mut self) {
        if self.live.connected {
            self.refresh_due = Some(Instant::now());
        }
    }

    fn send(&mut self, call: superintendent::Call, command: Command, ctx: &mut Ctx<'_>, queue: &mut VecDeque<Input>) {
        let Some(rcon) = self.rcon.clone().filter(Rcon::connected) else {
            queue.push_back(Input::RconDone { call, result: Err("its console isn't connected".into()) });
            return;
        };
        let (word, args, by) = match &command {
            Command::Say(text) => ("say".to_string(), vec![text.clone()], None),
            Command::RestartGame { by, .. } | Command::Quit { by } | Command::SaveState { by } => {
                (command.line(), Vec::new(), Some(by.clone()))
            }
        };
        // `state save` answers once the game is on disk: it gets its own wait (D41, P2)
        let wait = matches!(command, Command::SaveState { .. }).then_some(superintendent::SAVE_WAIT);
        let (tx, id, generation) = (ctx.tx.clone(), self.id, self.generation);
        ctx.rt.spawn(async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let answered = match wait {
                Some(wait) => rcon.command_within(&word, &args, by.as_deref(), wait).await,
                None => rcon.command(&word, &args, by.as_deref()).await,
            };
            let no_reply = answered.as_ref().is_err_and(rcon::Error::may_have_run);
            let result = match answered {
                Ok(reply) if reply.ok => Ok(reply.text),
                Ok(reply) => Err(if reply.text.is_empty() { "refused".to_string() } else { reply.text }),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(Msg::RconDone { id, generation, call, result, no_reply });
        });
    }

    /// How it came to be not up, for the event rules (E9): a crash (or a start that failed, or given up on) is an
    /// outage; stopped, starting or restarting on purpose isn't; up as far as the Superintendent knows, a console that
    /// drops is.
    pub fn down(&self) -> vergil::Down {
        let phase = self.manager.phase();
        if self.crashed || matches!(phase, Phase::Backoff | Phase::Faulted) {
            vergil::Down::Crashed
        } else if phase.is_up() {
            vergil::Down::Running
        } else {
            vergil::Down::OnPurpose
        }
    }

    fn on_event(&mut self, event: Event, ctx: &mut Ctx<'_>) {
        self.watchdog.hear_superintendent(&event);
        match &event {
            Event::Crashed { .. } | Event::StartFailed { .. } | Event::Faulted { .. } => self.crashed = true,
            Event::Ready { .. } | Event::Restarted { .. } | Event::Adopted { .. } | Event::Stopped { .. } => self.crashed = false,
            _ => {}
        }
        match &event {
            // Started with its folder's ports as they are now, or found running with them
            Event::Starting { .. } | Event::Adopted { .. } => {
                self.held = Some(process::Held { game: self.found.game_port, rcon: self.found.rcon_port });
            }
            Event::Stopped { .. } | Event::Crashed { .. } | Event::StartFailed { .. } => self.held = None,
            _ => {}
        }
        self.for_discord.push((event.name(), superintendent_news(&event)));
        match &event {
            Event::Ready { .. } => self.for_rules.push(false),
            Event::Restarted { .. } => self.for_rules.push(true),
            _ => {}
        }
        match &event {
            Event::GameRestarted { reason, .. } => self.for_updates.push(ForUpdates::GameRestarted(reason.clone())),
            Event::Starting { .. } => self.for_updates.push(ForUpdates::Started),
            Event::CheckFailed { reason, .. } | Event::PlanDropped { reason } => {
                self.for_updates.push(ForUpdates::NotRestarted(reason.clone()));
            }
            Event::CountdownCancelled { reason } | Event::PlanCancelled { reason } => {
                self.for_updates.push(ForUpdates::CalledOff(reason.clone()));
            }
            _ => {}
        }
        match &event {
            // A restart `dedicated check` refused (D41): on its row until a restart or a start goes ahead
            // Stopped instead, as it wasn't working (decided 22 December 2026): its history line, the log and Discord say so,
            // and it isn't left running for this warning to be about
            Event::CheckFailed { stopped: true, .. } => self.unwarn(ctx, &["restart-refused"], None),
            Event::CheckFailed { reason, why, .. } => {
                let file = self.found.config_file.clone();
                // 0.10.12 names every key it takes after one it doesn't: the start of it says what's wrong
                let why: String = why.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
                let why = match why.char_indices().nth(400) {
                    Some((at, _)) => format!("{}…", &why[..at]),
                    None => why,
                };
                let finding = Finding::new("restart-refused").field("reason", reason.clone()).field("why", why).field("file", file);
                self.warn_one(ctx, "restart", finding);
            }
            Event::Restarting { .. } | Event::Starting { .. } => self.unwarn(ctx, &["restart-refused"], None),
            _ => {}
        }
        match &event {
            Event::Starting { .. } => {
                self.game_started_afresh();
                self.cadence.new_run();
                self.priority.forget();
                // The program itself starts again: it reads its files afresh and keeps no skips from before
                self.unwarn(ctx, &warnings::skips::ENDED_BY_A_START, None);
            }
            Event::Stopped { .. } | Event::Crashed { .. } | Event::StartFailed { .. } => self.priority.forget(),
            Event::Faulted { reason, report, .. } => {
                let lines = self.output.recent();
                let data = json!({"report": report, "lines": lines}).to_string();
                let id = (self.id, self.found.name.as_str());
                ctx.say(from::SUPERINTENDENT, Level::Error, id, "faulted.report", reason, Some(data));
            }
            _ => {}
        }
    }

    // ---- what it hears ---------------------------------------------------------------------------------------------

    fn ports_now(&self) -> Ports {
        // A fresh look, never the table read before its exit (X3: readings from before it are never trusted)
        let (rcon, game) = (self.found.rcon_port, self.found.game_port);
        PortWatch::new().ports((rcon != 0).then_some(rcon), (game != 0).then_some(game), Instant::now())
    }

    /// supervision.json: the program's own supervisor for this server, only when it runs, is really the program, had
    /// started by the file's last write, and isn't the process Huragok runs for it; and its crashes in a row, only
    /// while that supervisor runs. Its reader's guard is told what it met, and a file it couldn't read again and again
    /// (D31).
    fn supervision(&mut self, ctx: &mut Ctx<'_>) -> Supervision {
        let Ok((text, written)) = read_with_its_time(&self.found.data_dir.join("supervision.json")) else {
            self.supervision_failures.read(); // not there: no failure
            return Supervision::default();
        };
        let Ok(value) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
            if self.supervision_failures.failed() {
                let what = Unexpected::unreadable("supervision.json", "not JSON, again and again");
                self.met(ctx, &crate::guarded::SUPERVISION_READER, vec![what]);
            }
            return Supervision::default();
        };
        self.supervision_failures.read();
        self.met(ctx, &crate::guarded::SUPERVISION_READER, crate::guarded::supervision_unexpected(&value));
        let ours = self.manager.process().map(|process| process.pid);
        // A stopped server's file still names its supervisor, and that number may be any process's since, another
        // server's game or `dedicated check` among them: only a process that had started by the file's last write is
        // it (audit 2026-12-07, E1)
        let running = value
            .get("supervisor")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| *pid > 0)
            .and_then(|pid| process::still_its_supervisor(pid, written?));
        let supervisor = running.map(|process| process.pid).filter(|pid| Some(*pid) != ours);
        // Its count is its supervisor's: a stopped server's file keeps the last one
        let crashes = match running {
            Some(_) => value.get("crashes_in_row").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
            None => 0,
        };
        Supervision { supervisor, crashes_in_row: crashes }
    }

    /// Once a second: its process, its ports, its files and its console's lines, then the machine's tick, then the
    /// watchers that are due. `table` is the process table when the priority keepers are due.
    pub fn tick(&mut self, ctx: &mut Ctx<'_>, table: Option<&ProcessTable>) {
        let now = Instant::now();
        // What it wrote first: lines from before its exit are read before the exit is acted on
        self.read_console(ctx);
        self.read_log(ctx);
        // Its process
        if let Some(exited) = self.server.as_mut().and_then(process::Server::poll) {
            for note in &exited.notes {
                self.log(ctx, from::PROCESS, Level::Warning, note);
            }
            self.server = None;
            ctx.store.set_process(self.id, None, ctx.now.wall.as_second());
            self.fresh_ports_until = Some(now + PortWatch::LOOK_EVERY);
            self.step(Input::Exited { exit: exited.exit, lines: exited.lines }, ctx);
            self.empty_spool = true;
        }
        if self.empty_spool && self.server.is_none() {
            // Its last lines are read: into the database, and the spool emptied (nothing kept in files, D13)
            self.read_console(ctx);
            self.flush_output(ctx);
            if self.python_console.take().is_some() {
                // The process Python started has ended: its own spool from its next start (Python's file left as it is)
                self.console_tail = Tail::from_start(self.console.path(), Vec::new());
            }
            if let Err(error) = self.console.empty() {
                self.note(ctx, Level::Warning, &format!("couldn't empty its console log ({error})"));
            }
        }
        self.empty_spool = false;
        if self.output.due(now) {
            self.flush_output(ctx);
        }
        // Its ports, from the table read at most once a second for every server; read afresh just after its exit
        let (rcon, game) = (self.found.rcon_port, self.found.game_port);
        let ports = if self.fresh_ports_until.is_some_and(|until| now <= until) {
            self.ports_now()
        } else {
            self.fresh_ports_until = None;
            ctx.ports.ports((rcon != 0).then_some(rcon), (game != 0).then_some(game), now)
        };
        self.step(Input::Ports(ports), ctx);
        if now >= self.supervision_due {
            self.supervision_due = now + SUPERVISION_EVERY;
            let supervision = self.supervision(ctx);
            let found = checks::crash_loop(supervision.crashes_in_row, superintendent::CRASH_LOOP);
            self.warn(ctx, "supervision", found.into_iter().collect());
            self.step(Input::Supervision(supervision), ctx);
        }
        let lapsed = ctx.warnings.lapse(ctx.store.conn(), self.id, ctx.now.wall.as_second());
        if !lapsed.is_empty() {
            self.changed(ctx, lapsed);
        }
        if now >= self.status_due {
            self.status_due =
                now + if self.found.has_console { STATUS_EVERY } else { STATUS_EVERY_WITHOUT_CONSOLE };
            self.read_status(ctx);
        }
        self.step(Input::Tick, ctx);
        if let (Some(table), Some(process)) = (table, self.server.as_ref().map(process::Server::process)) {
            let level = self.own.priority.unwrap_or(ctx.settings.priority);
            if let Some(said) = self.priority.keep(table, process.pid, level, now) {
                self.log(ctx, from::PROCESS, said.level, &said.text);
            }
        }
        if self.refresh_due.is_some_and(|due| now >= due) {
            self.refresh(ctx);
        }
        if now >= self.keepalive_due {
            self.keepalive_due = now + Duration::from_secs(ctx.settings.keepalive.check_seconds.max(1));
            let look = Look::of(&self.manager, &ctx.now, self.live.status_age, self.cadence.every());
            let effects = self.keepalive.check(&look, &ctx.now);
            self.watched(effects, Asker::Keepalive, ctx);
        }
        if now >= self.minute_due {
            self.minute_due = now + MINUTE;
            self.look_at_plays(ctx);
            self.look_at_films(ctx);
            self.read_rounds(ctx);
            // Its whole process tree's memory, measured each minute for the memory case (E8's PROPOSED 1)
            self.memory_mb = self.manager.process().and_then(|process| tree_memory(&ProcessTable::with_memory(), process));
            let server = watchdog::Server::of(&self.manager, &ctx.now, self.live.picture(), self.memory_mb);
            let effects = self.watchdog.minute(&server, &ctx.now);
            self.watched(effects, Asker::Watchdog, ctx);
        }
        let before = self.alert.raised_at();
        let effects = self.alert.look(&self.restarts, &ctx.now);
        self.restarts.retain(|at| ctx.now.since(*at) < Duration::from_secs(3600));
        if self.alert.raised_at() != before {
            let until = self.alert.raised_at().map(|at| (at + watchdog::REPEAT).as_second());
            ctx.store.set_cooldown(&alert_key(self.id), until);
        }
        // The alert's own line is kinded as its event (the window raises an alert for a loop by that kind)
        let (lines, effects) = alert_lines(effects);
        for (level, kind, text, data) in lines {
            ctx.say(from::WATCHDOG, level, (self.id, &self.found.name), kind, &text, Some(data));
        }
        self.watched(effects, Asker::Watchdog, ctx);
    }

    /// Whether it should be told the process table this tick (its priority keeper is due).
    pub fn priority_due(&self) -> bool {
        self.server.is_some() && self.priority.due(Instant::now())
    }

    fn read_status(&mut self, ctx: &mut Ctx<'_>) {
        let reading = watchdog::status::read(&self.found.data_dir.join("status.json"));
        // Its reader's guard (D31): what it met, and a file it couldn't read again and again
        match &reading {
            Reading::Read(status) => {
                self.status_failures.read();
                self.met(ctx, &watchdog::status::READER, status.unexpected.clone());
            }
            Reading::Unreadable(why) => {
                if self.status_failures.failed() {
                    let what = Unexpected::unreadable("status.json", why);
                    self.met(ctx, &watchdog::status::READER, vec![what]);
                }
            }
            Reading::Missing => self.status_failures.read(),
        }
        if let Reading::Read(status) = &reading {
            if let Some(updated) = status.updated {
                self.cadence.observe(updated);
            }
            if let Some(age) = status.age(ctx.now.wall) {
                self.live.status_age = Some(age);
                self.step(Input::Status { age }, ctx);
            }
        }
        if self.found.has_console {
            return;
        }
        let alive = |pid: u32| ProcessTable::of(&[pid]).started(pid).is_some();
        let seen = self.feed.read(reading, &alive, ctx.now.wall);
        for seen in seen {
            match seen {
                Seen::Connected { version } => {
                    let text = format!("watched through its status.json: {}", watchdog::status::NO_CONSOLE);
                    self.log(ctx, from::SUPERINTENDENT, Level::Info, &text);
                    self.version_seen(ctx, version.as_deref());
                    self.live.connected(version);
                    if let Some(status) = self.feed.status() {
                        for player in &status.players {
                            self.live.join(player.number, &player.id);
                        }
                        let game = status.game();
                        self.live.phase_said(game.phase.clone(), game.map.clone(), game.mode.clone(), ctx.now.mono);
                        self.step(Input::Game(game), ctx);
                    }
                    self.live.players_known = true;
                }
                Seen::Phase(game) => {
                    self.live.phase_said(game.phase.clone(), game.map.clone(), game.mode.clone(), ctx.now.mono);
                    self.step(Input::Game(game), ctx);
                }
                Seen::Join { number, id, .. } => {
                    self.live.join(number, &id);
                    let effects = self.watchdog.hear(watchdog::Heard::Admitted { number: Some(number), id }, ctx.now.mono);
                    self.watched(effects, Asker::Watchdog, ctx);
                }
                Seen::Leave { number, id } => {
                    self.live.leave(number);
                    let effects = self.watchdog.hear(watchdog::Heard::Left { number: Some(number), id }, ctx.now.mono);
                    self.watched(effects, Asker::Watchdog, ctx);
                }
                Seen::Disconnected => self.live.disconnected(),
            }
        }
        if let Some(count) = self.feed.players() {
            self.step(Input::Players(count), ctx);
        }
    }

    /// Its output read so far, written into the database as one chunk.
    pub fn flush_output(&mut self, ctx: &mut Ctx<'_>) {
        if let Some(chunk) = self.output.take_chunk() {
            ctx.store.console_chunk(self.id, &chunk);
            // Every line read is stored now: where reading stands, noted for the next start (audit 2026-12-07, B3)
            if let Some((start, count)) = &self.console_run {
                ctx.store.set_console_run(self.id, start, *count);
            }
        }
    }

    /// Its console lines read since the feed last took them, and how many were too many to carry.
    pub fn take_console(&mut self) -> (Vec<crate::output::ConsoleLine>, usize) {
        self.output.take_fresh()
    }

    /// Its last `count` console lines, from the database and what's waiting to go in.
    pub fn console_history(&self, store: &Store, count: usize) -> Vec<crate::output::ConsoleLine> {
        crate::output::recent_lines(store.conn(), self.id, count, self.output.pending())
            .unwrap_or_default()
            .into_iter()
            .map(|text| crate::output::ConsoleLine { tone: crate::output::tone(&text), text })
            .collect()
    }

    /// Its console log's new lines: into its output (the database, the feed) and heard.
    pub(crate) fn read_console(&mut self, ctx: &mut Ctx<'_>) {
        let mut unread = Vec::new();
        let lines = self.console_tail.poll();
        let said_again = self.crash_lines.said_again(&lines, Instant::now());
        for (line, said_again) in lines.into_iter().zip(said_again) {
            if line.trim().is_empty() {
                continue;
            }
            if self.console_skip > 0 {
                self.console_skip -= 1; // in the database already
                continue;
            }
            let tone = crate::output::tone(&line);
            if tone == crate::output::Tone::Start {
                self.console_run = Some((line.clone(), 1));
            } else if let Some((_, count)) = &mut self.console_run {
                *count += 1;
            }
            self.output.push(&line, tone, ctx.now.wall.as_second(), Instant::now());
            let Some(parsed) = parse_console_line(&line) else {
                unread.extend(unread_output_line(&line)); // a kind it reads, in words it doesn't know (D31)
                continue;
            };
            self.watchdog.hear_console(&parsed.event, ctx.now.mono);
            match &parsed.event {
                ConsoleEvent::Started { .. } => {
                    self.game_started_afresh(); // a new game worker: what the last had open is closed
                    self.for_updates.push(ForUpdates::GameStarted);
                    if std::mem::take(&mut self.game_down) {
                        self.for_discord.push(("server.game_back", json!({}))); // its crash's alert is over
                    }
                }
                ConsoleEvent::Updating { version } => self.for_updates.push(ForUpdates::Updating(version.clone())),
                ConsoleEvent::UpdateDownloading { version } => self.for_updates.push(ForUpdates::Downloading(version.clone())),
                ConsoleEvent::SelfUpdate { text } => self.for_updates.push(ForUpdates::SelfUpdate(text.clone())),
                ConsoleEvent::UpdateFailed { reason, .. } => self.for_updates.push(ForUpdates::UpdateFailed(reason.clone())),
                ConsoleEvent::Workshop { item, text } => self.for_updates.push(ForUpdates::Workshop { item: *item, text: text.clone() }),
                _ => {}
            }
            match parsed.event {
                ConsoleEvent::Started { .. } => {
                    if let Some(rcon) = &self.rcon {
                        rcon.wake();
                    }
                }
                ConsoleEvent::GameSkip(skip) => self.game_skipped(ctx, &skip),
                ConsoleEvent::Reloaded => self.unwarn(ctx, &["plays-reload-refused"], None),
                ConsoleEvent::Crashed { reason, kind, .. } => {
                    // Windows' Ctrl+Break reaches its game worker too, which can end before the program has heard
                    // the stop (0.10.12 on a test install, 1 December 2026): during a stop that's the stop, not a crash
                    let stopping = self.manager.phase() == Phase::Stopping;
                    if stopping {
                        let text = format!("its game ended as it was being stopped: {reason}");
                        self.log(ctx, from::SUPERINTENDENT, Level::Debug, &text);
                    } else if said_again {
                        // One crash, said once: the window's crash line, Discord's and the machine's are the line's
                        // that says it last, in the supervisor's own words when they're read together
                        let text = format!("its game's crash, said again: {reason}");
                        self.log(ctx, from::SUPERINTENDENT, Level::Debug, &text);
                        continue;
                    } else {
                        // What its game wrote of the fault, as it ended, is in its server.log already: read up to now
                        // (decided 4 December 2026)
                        self.read_log(ctx);
                        let fault = self.playing.take_fault(Instant::now());
                        // Its class, the players it dropped (P28) and the fault, as a crash the window raises its
                        // banner for
                        let dropped = self.playing.dropped(Instant::now());
                        let text = crate::playing::crash_words(kind, &reason, dropped, fault.as_ref());
                        ctx.say(from::SUPERINTENDENT, Level::Warning, (self.id, &self.found.name), "crash", &text, None);
                        // On Discord too, with the players it dropped (decided 4 December 2026): the alerts feed's
                        let news = crate::playing::game_crash_news(kind, &reason, dropped, fault.as_ref());
                        self.for_discord.push(("server.game_crashed", news));
                        self.game_down = true;
                    }
                    self.step(Input::GameCrashed, ctx);
                }
                _ => {}
            }
        }
        self.met(ctx, &serverlog::OUTPUT_READER, unread);
    }

    fn read_log(&mut self, ctx: &mut Ctx<'_>) {
        for parsed in self.log.poll() {
            if let (Some(minutes), Some(rcon)) = (parsed.event.lockout_minutes(), &self.rcon) {
                rcon.lockout_line(minutes);
            }
            let config = self.found.config_path();
            for (level, _, kind, text) in ctx.relay.log_said(ctx.store.conn(), self.id, &parsed.event, &config) {
                ctx.say(crate::relay::FROM, level, (self.id, &self.found.name), kind, &text, None);
            }
            if let Some(item) = parsed.event.mod_item()
                && self.opened.insert(item)
            {
                // Its game holds the mod's map open from here (D48): said once a run, from the server's own word
                let said = format!("its game opened a map of Workshop item {item}: it uses that mod until its game starts again");
                self.log(ctx, from::UPDATES, Level::Info, &said);
            }
            match &parsed.event {
                LogEvent::Fault(fault) => self.playing.fault_line(fault, Instant::now()),
                LogEvent::Identified { .. } => self.for_vergil.push(ForVergil::Named),
                LogEvent::VoteRefused { caller, reason } => {
                    self.for_vergil.push(ForVergil::VoteRefused { caller: caller.clone(), reason: reason.clone() });
                }
                LogEvent::GameSkip(skip) => self.game_skipped(ctx, skip),
                _ => {}
            }
            if matches!(parsed.event, LogEvent::Online { .. })
                && let Some(rcon) = &self.rcon
            {
                rcon.wake();
            }
            let effects = self.watchdog.hear_log(&parsed.event, ctx.now.mono);
            self.watched(effects, Asker::Watchdog, ctx);
        }
        let unread = self.log.take_unexpected();
        self.met(ctx, &serverlog::LOG_READER, unread);
    }

    /// What its console client said.
    pub fn heard(&mut self, notice: Notice, ctx: &mut Ctx<'_>) {
        match notice {
            Notice::Connected { version, protocol, .. } => {
                if protocol.is_some_and(|protocol| protocol != rcon::PROTOCOL) {
                    let said = format!(
                        "RCON protocol {} (this Huragok knows {}); some messages may be misread",
                        protocol.unwrap_or_default(),
                        rcon::PROTOCOL
                    );
                    self.log(ctx, from::RCON, Level::Warning, &said);
                }
                let server = version.clone().unwrap_or_else(|| "of an unknown version".into());
                self.log(ctx, from::RCON, Level::Info, &format!("RCON connected (server {server})"));
                self.offline = None;
                self.version_seen(ctx, version.as_deref());
                self.log.set_version(version.as_deref().and_then(Version::parse));
                self.live.connected(version);
                self.for_discord.push(("rcon.connected", json!({}))); // a refused sign-in's card is over
                self.step(Input::Console(Console::Connected), ctx);
                self.refresh(ctx);
            }
            Notice::Disconnected => {
                if self.live.connected {
                    self.log(ctx, from::RCON, Level::Info, "RCON disconnected");
                }
                self.live.disconnected();
                self.playing.lost();
                self.refresh_due = None;
                self.state_asked = false;
                self.vpn_due = None;
                self.step(Input::Console(Console::Disconnected), ctx);
            }
            Notice::AuthFailed { error, .. } => {
                let why = self.rcon.as_ref().and_then(Rcon::stopped_reason).unwrap_or(error);
                self.log(ctx, from::RCON, Level::Error, &format!("RCON {why}"));
                self.for_discord.push(("rcon.auth_failed", json!({"why": why}))); // one card on Discord until it signs in
                self.step(Input::Console(Console::Refused(why)), ctx);
            }
            Notice::Full { error } => self.log(ctx, from::RCON, Level::Warning, &format!("RCON console is full: {error}")),
            Notice::Event { name, data, .. } => {
                if name == "control" {
                    self.reload_answered(ctx, &data);
                }
                // Its game on disk (`state save`'s announcement): a restart waiting for it goes ahead (D41)
                if name == "saved" && data.get("kind").and_then(Value::as_str) == Some("state") {
                    self.step(Input::Saved, ctx);
                }
                if self.live.player_event(&name, &data) {
                    if let Some(heard) = watchdog::Heard::from_console(&name, &data) {
                        let effects = self.watchdog.hear(heard, ctx.now.mono);
                        self.watched(effects, Asker::Watchdog, ctx);
                    }
                    if let Some(count) = self.live.count() {
                        self.playing.players(count, Instant::now());
                        self.step(Input::Players(count), ctx);
                    }
                } else if name == "phase" {
                    // Its console log read up to now first: the program writes a new game worker's start line before
                    // that worker can say anything, so the start is taken in before the game it started, never after.
                    // Left to the next tick (once a second), a start read after its game's first phase forgot the map
                    // that game had open, and a held mod update restarted the holder's game without stopping this
                    // server first (D48; a drain test on GitHub's Linux, 26 December 2026)
                    self.read_console(ctx);
                    // Its rounds record (P26): a round seen from its start to its end, kept with counts only
                    let mono = ctx.now.mono.as_millis() as f64 / 1000.0;
                    if let Some(round) = self.playing.phase(&data, ctx.now.wall.as_second(), mono) {
                        match stats::rounds::keep(ctx.store.conn(), self.id, &round) {
                            Ok(_) => self.read_rounds(ctx),
                            Err(error) => self.note(ctx, Level::Warning, &format!("couldn't keep a round it played: {error}")),
                        }
                    }
                    if let Some(game) = self.live.phase_event(&data, ctx.now.mono) {
                        self.step(Input::Game(game), ctx);
                    }
                }
            }
            Notice::Lagged { missed } => {
                self.log(ctx, from::RCON, Level::Warning, &format!("RCON: fell behind and missed {missed} events"));
                self.playing.lost(); // a round whose events were missed wasn't seen whole (P26)
                self.refresh(ctx);
            }
            Notice::ServerError { text } => self.log(ctx, from::RCON, Level::Warning, &format!("RCON error: {text}")),
            Notice::Unknown { .. } | Notice::Unreadable { .. } => {}
            Notice::Unexpected(what) => self.met(ctx, &rcon::READER, vec![what]),
            Notice::LateReply { command, ok, text, after } => {
                // It reached the server after all (P4): said, never acted on again
                let answered = if ok { "it worked" } else { "refused" };
                let words: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
                let said = format!("RCON: a late reply to '{command}', {:.1} s after it was sent: {answered}: {words}", after.as_secs_f64());
                self.log(ctx, from::RCON, Level::Info, &said);
            }
            Notice::Offline { why, detail, retry_in } => {
                // Why its console can't be reached, by kind (P6): said once each time the reason changes
                if self.offline != Some(why) {
                    let level = if why.routine() { Level::Info } else { Level::Warning };
                    let said = format!("RCON can't connect: {why} ({detail}). {} Trying again in {} s.", why.advice(), retry_in.as_secs());
                    self.log(ctx, from::RCON, level, &said);
                }
                self.offline = Some(why);
            }
        }
    }

    /// Reads its console's state again (`status`, then `players`), off the loop.
    fn refresh(&mut self, ctx: &mut Ctx<'_>) {
        self.refresh_due = Some(Instant::now() + REFRESH);
        let Some(rcon) = self.rcon.clone().filter(Rcon::connected) else { return };
        let (tx, id, generation) = (ctx.tx.clone(), self.id, self.generation);
        // Whether its restarts carry its game on (`restore_state`), once a connection: a warning when they don't (D41)
        let ask_state = !std::mem::replace(&mut self.state_asked, true);
        // Its VPN block (P14): once a connection, then every ten minutes (its lists change hourly at most)
        let ask_vpn = self.vpn_due.is_none_or(|due| Instant::now() >= due);
        // How it keeps up (P27): only of a program that has `health` (0.10 on), or one that hasn't said its version
        let ask_health = self
            .live
            .version
            .as_deref()
            .and_then(Version::parse)
            .is_none_or(|version| version >= crate::playing::HEALTH_FROM);
        if ask_vpn {
            self.vpn_due = Some(Instant::now() + VPN_EVERY);
        }
        ctx.rt.spawn(async move {
            let asked = Instant::now();
            let status = rcon.command("status", &[], None).await.ok().filter(|reply| reply.ok).map(|reply| reply.data);
            let latency_ms = asked.elapsed().as_secs_f64() * 1000.0;
            let players = rcon.command("players", &[], None).await.ok().filter(|reply| reply.ok).map(|reply| reply.data);
            let state = match ask_state {
                true => rcon.command("state", &[], None).await.ok().filter(|reply| reply.ok).map(|reply| reply.data),
                false => None,
            };
            let vpn = match ask_vpn {
                true => rcon.command("vpn", &[], None).await.ok().filter(|reply| reply.ok).map(|reply| reply.data),
                false => None,
            };
            let health = match ask_health {
                true => rcon.command("health", &[], None).await.ok().filter(|reply| reply.ok).map(|reply| reply.data),
                false => None,
            };
            let _ = tx.send(Msg::Refreshed { id, generation, status, players, state, vpn, health, latency_ms, asked });
        });
    }

    /// Its console's `status` and `players` replies.
    #[allow(clippy::too_many_arguments)] // each reply read, the latency and the context
    pub fn refreshed(&mut self, status: Option<Value>, players: Option<Value>, state: Option<Value>, vpn: Option<Value>, health: Option<Value>, latency_ms: f64, ctx: &mut Ctx<'_>) {
        if !self.live.connected {
            return; // dropped since it asked: what it read is of a connection that's gone
        }
        if let Some(restore) = state.as_ref().and_then(|state| state.get("restore_state")).and_then(Value::as_bool) {
            // `restore_state` off is a warning only (D41, D29): Huragok never writes it
            let found = (!restore).then(|| Finding::new("restore-state-off").field("file", self.found.config_file.clone()));
            self.warn(ctx, "state", found.into_iter().collect());
            // What a save before a stop or a restart is said to bring follows it
            self.step(Input::Restores(restore), ctx);
        }
        if let Some(round) = status.as_ref().and_then(|s| s.get("teams")).and_then(|teams| teams.get("round_balance")).and_then(Value::as_bool) {
            self.round_balance = Some(round);
            self.balances_looked_at(ctx);
        }
        if let Some(vpn) = vpn.as_ref().filter(|vpn| vpn.is_object()) {
            // Its VPN block refusing everyone, blocking nobody, a list failing or stale: warnings only (P14, D25)
            let found = warnings::checks::vpn(&vpn_block(vpn), ctx.now.wall.as_second(), &self.found.config_file);
            self.warn(ctx, "vpn", found);
        }
        self.live.latency_ms = Some(latency_ms);
        if let Some(frames) = health.as_ref().and_then(watchdog::Frames::read) {
            // Its second frame-rate source, and what its row shows (P27)
            let effects = self.watchdog.hear(watchdog::Heard::Frames(frames), ctx.now.mono);
            self.watched(effects, Asker::Watchdog, ctx);
        }
        if let Some(status) = status.as_ref() {
            self.playing.play = crate::playing::Play::read(status, &self.playing.play); // read only (D30)
        }
        if status.is_some() {
            self.read_console(ctx); // a new game worker's start line before the game it says, as for a `phase` event
        }
        if let Some(game) = status.as_ref().and_then(|status| self.live.status_reply(status, ctx.now.mono)) {
            self.step(Input::Game(game), ctx);
        }
        if let Some(players) = &players {
            self.live.players_reply(players);
        }
        if let Some(count) = self.live.count() {
            self.playing.players(count, Instant::now());
            self.step(Input::Players(count), ctx);
        }
    }

    /// Its console, while it's signed in: for a question asked of every server at once (an address checked, P13).
    pub fn console(&self) -> Option<Rcon> {
        self.rcon.clone().filter(Rcon::connected)
    }

    /// The machine's answer to a command it sent.
    pub fn rcon_done(&mut self, call: superintendent::Call, result: Result<String, String>, no_reply: bool, ctx: &mut Ctx<'_>) {
        let input = match result {
            Err(why) if no_reply => Input::RconNoReply { call, why },
            result => Input::RconDone { call, result },
        };
        self.step(input, ctx);
    }

    /// `dedicated check`'s answer, before a restart (D41), and what its reader met in its words that it doesn't know
    /// (D31).
    pub fn checked(&mut self, call: superintendent::Call, result: Result<String, String>, unexpected: Vec<String>, ctx: &mut Ctx<'_>) {
        let met: Vec<Unexpected> = unexpected.into_iter().map(Unexpected::shape).collect();
        if !met.is_empty() {
            self.met(ctx, &crate::guarded::CHECK_READER, met);
        }
        self.step(Input::Checked { call, result }, ctx);
    }

    /// The watchdog's, the keepalive's and the alert's effects.
    fn watched(&mut self, effects: Vec<watchdog::Effect>, asker: Asker, ctx: &mut Ctx<'_>) {
        let mut effects = VecDeque::from(effects);
        let mut judged = 0;
        while let Some(effect) = effects.pop_front() {
            match effect {
                watchdog::Effect::Restart(restart) => {
                    let answer = self.ask(Request::Restart(restart), ctx);
                    effects.extend(match asker {
                        Asker::Watchdog => self.watchdog.answered(&answer),
                        Asker::Keepalive => self.keepalive.answered(&answer),
                    });
                }
                watchdog::Effect::Judge if judged < 4 => {
                    judged += 1;
                    let server = watchdog::Server::of(&self.manager, &ctx.now, self.live.picture(), self.memory_mb);
                    effects.extend(self.watchdog.judge(&server, &ctx.now));
                }
                watchdog::Effect::Judge => {}
                watchdog::Effect::Event(event) => {
                    self.for_discord.push((event.name(), watchdog_news(&event)));
                    if let watchdog::Event::Health { level, reasons, .. } = &event {
                        let data = json!({"level": level.word(), "reasons": reasons}).to_string();
                        let id = (self.id, self.found.name.as_str());
                        ctx.say(from::WATCHDOG, Level::Debug, id, event.name(), level.word(), Some(data));
                    }
                }
                watchdog::Effect::Log { level, text } => self.log(ctx, from::WATCHDOG, level, &text),
            }
        }
    }

    /// The clean stop couldn't be sent.
    pub fn stop_not_sent(&mut self, why: &str, ctx: &mut Ctx<'_>) {
        self.log(ctx, from::PROCESS, Level::Warning, why);
        self.step(Input::StopNotSent, ctx);
    }

    /// Its settings changed (Huragok's, its own, or its folder's).
    pub fn reconfigure(&mut self, found: Found, ctx: &mut Ctx<'_>) {
        retune(&mut self.watchdog, &mut self.keepalive, ctx.settings);
        let config = config_for(&found, &self.own, ctx.settings);
        let looked = found.look != self.found.look;
        let plays = found.plays != self.found.plays;
        self.found = found;
        if looked {
            self.look_at_folder(ctx);
        } else if plays {
            self.look_at_plays(ctx);
        }
        self.config_read(ctx);
        if config != *self.manager.config() {
            self.step(Input::Config(config), ctx);
        }
    }

    /// Huragok closes: nothing is acted on any more, and its process is left running (A1). Its `server_process` row
    /// stays, so the next Huragok picks it up. A process that ended since the last tick is let go of as a tick would:
    /// its last lines read into the database and its spool emptied (nothing kept in files, D13), never left holding
    /// that run until the server's next start (found by the first CI run on GitHub, 25 December 2026: a server stopped
    /// moments before Huragok was left its whole run in `consoles/`, the computer's names with it).
    pub fn close(&mut self, ctx: &mut Ctx<'_>) {
        self.read_console(ctx);
        let ended = self.server.as_mut().and_then(process::Server::poll).is_some();
        if ended {
            // Its last lines, written just before it ended
            self.read_console(ctx);
        }
        self.flush_output(ctx);
        self.step(Input::Mode(superintendent::Mode::Closing), ctx);
        self.stop_console();
        if ended {
            ctx.store.set_process(self.id, None, ctx.now.wall.as_second());
            if let Err(error) = self.console.empty() {
                self.note(ctx, Level::Warning, &format!("couldn't empty its console log ({error})"));
            }
        }
        self.server = None; // dropping it leaves the process running
    }

    /// Its line in `status`.
    pub fn row(&self, now: &Now) -> Row {
        let mut detail = self.manager.detail(now);
        let priority = self.priority.text();
        if self.manager.phase().is_up() && !priority.is_empty() {
            detail = if detail.is_empty() { priority } else { format!("{detail}  |  {priority}") };
        }
        // What its readers of Project Reclaimer show unverified (D31): said on its row, and its game marked when the
        // reader that tells it is one of them
        let unverified = self.unverified();
        if !unverified.is_empty() {
            detail = if detail.is_empty() { unverified } else { format!("{detail}  |  {unverified}") };
        }
        let mut game = self.manager.game().map(game_text).unwrap_or_default();
        if !game.is_empty() && self.game_unverified() {
            game.push_str(" (unverified)");
        }
        // How it keeps up, by its console's health (P27), and what plays, read only (D30)
        if self.manager.phase().is_up() && self.live.connected {
            let frames = self.watchdog.frames(now.mono).map(watchdog::Frames::words).unwrap_or_default();
            for said in [frames, self.playing.play.line()] {
                if !said.is_empty() {
                    detail = if detail.is_empty() { said } else { format!("{detail}  |  {said}") };
                }
            }
        }
        Row {
            own: crate::ipc::Own::default(),
            id: self.id,
            name: self.name(),
            slug: self.found.slug.clone(),
            folder: self.found.folder.display().to_string(),
            port: self.found.game_port,
            phase: self.manager.phase().word().to_string(),
            status: self.manager.status(now),
            detail,
            players: if self.manager.phase().is_up() { self.live.count() } else { None },
            pid: self.manager.process().map(|process| process.pid),
            console: match self.manager.console() {
                Console::Connected => "connected".into(),
                Console::Disconnected => match self.offline {
                    Some(why) => format!("not connected: {why}"),
                    None => "not connected".into(),
                },
                Console::Refused(_) => "refused".into(),
                Console::Absent => "none (status.json)".into(),
            },
            health: self.watchdog.level().word().into(),
            config_error: !self.manager.config().errors.is_empty(),
            uptime: if self.manager.phase().is_up() { self.manager.uptime_at(now).map(|up| up.as_secs()) } else { None },
            warnings: self.warnings(),
            raised: Vec::new(), // the book's, filled by the fleet
            face: lore::mood(&[self.mood_row(now)], true).face.glyph().to_string(),
            game,
            max_players: self.found.max_players,
            can_cancel: self.manager.countdown().is_some() || self.manager.planned().is_some(),
            rounds: self.rounds_line.clone(),
        }
    }

    /// What else to look at on it (beside the catalogue's warnings): its own settings' problems, its own priority when
    /// this computer won't give it, its settings' mistakes (a missing program aside: the catalogue's `program-missing`
    /// says it), and what the watchdog found while it isn't healthy.
    fn warnings(&self) -> Vec<String> {
        let mut warnings: Vec<String> = self.own.problems.clone();
        // Its own priority, when this computer won't give it (decided 22 December 2026)
        warnings.extend(crate::settings::priority_unavailable(self.own.priority.flatten()).map(|why| format!("Its own priority {why}")));
        let no_program = crate::folders::no_program();
        warnings.extend(self.manager.config().errors.iter().filter(|error| **error != no_program).cloned());
        warnings.extend(self.watchdog.reasons());
        warnings
    }

    /// Its line for the Superintendent's mood.
    pub fn mood_row(&self, now: &Now) -> lore::ServerRow {
        let phase = self.manager.phase();
        let restarting = phase == Phase::Stopping && self.manager.status(now).starts_with("RESTARTING");
        lore::ServerRow {
            name: self.name(),
            phase: if restarting { lore::Phase::Restarting } else { phase.into() },
            status: self.manager.status(now),
            players: self.live.count().unwrap_or(0),
            config_error: !self.manager.config().errors.is_empty(),
        }
    }

    /// One of Vergil's jobs for its console, in its outbox; with no console, answered at once as never sent.
    pub fn vergil_send(&mut self, job: vergil::Job, tx: &Sender<Msg>) {
        match &self.outbox {
            Some(outbox) => outbox.push(job),
            None => {
                let answers = job.lines.iter().map(|_| vergil::Answer::NotSent("it has no console".into())).collect();
                let _ = tx.send(Msg::VergilDone { ticket: job.ticket, answers });
            }
        }
    }

    /// What its log said that Vergil needs, since the fleet last took it.
    pub fn take_for_vergil(&mut self) -> Vec<ForVergil> {
        std::mem::take(&mut self.for_vergil)
    }

    /// Its news for the Discord bot, since the fleet last took it.
    pub fn take_for_discord(&mut self) -> Vec<(&'static str, Value)> {
        std::mem::take(&mut self.for_discord)
    }

    /// What the updates need to hear, taken.
    pub fn take_for_updates(&mut self) -> Vec<ForUpdates> {
        std::mem::take(&mut self.for_updates)
    }

    /// Its starts and restarts since the event rules were last told: true for a restart on purpose.
    pub fn take_for_rules(&mut self) -> Vec<bool> {
        std::mem::take(&mut self.for_rules)
    }

    /// The program file a self-update left beside its program (`project-reclaimer.exe.old`), removed now it's stopped
    /// (the program's own supervisor ran from it until then): what was done, for the log.
    fn remove_old_program(&self) -> String {
        let Some(program) = &self.found.program else { return String::new() };
        let mut old = program.as_os_str().to_os_string();
        old.push(".old");
        let old = std::path::PathBuf::from(old);
        if !old.exists() {
            return String::new();
        }
        match std::fs::remove_file(&old) {
            Ok(()) => format!("removed {} (the program from before its update)", old.display()),
            Err(error) => format!("couldn't remove {} ({error}): it's tried again at its next stop", old.display()),
        }
    }

    /// Where its films go, when it records them: its dedicated.toml read at most once a minute.
    fn films_folder(&self) -> Option<String> {
        let mut kept = self.films.borrow_mut();
        if let Some((at, folder)) = kept.as_ref()
            && at.elapsed() < Duration::from_secs(60)
        {
            return folder.clone();
        }
        let folder = discord::films::folder_of(&self.found.folder, &self.found.name).map(|p| p.display().to_string());
        *kept = Some((Instant::now(), folder.clone()));
        folder
    }

    /// The Discord bot's view of it: how it stands, who's on (`on`: Vergil's picture, with names), its game.
    pub fn for_the_board(&self, now: &Now, on: Vec<discord::OnNow>, connected: bool) -> discord::ServerNow {
        let phase = self.manager.phase();
        let state = match phase {
            Phase::Idle => "stopped",
            Phase::Launch | Phase::Preparing | Phase::Booting => "starting",
            Phase::Running | Phase::External => "running",
            Phase::Countdown => "running, restart coming",
            Phase::Stopping if self.manager.status(now).starts_with("RESTARTING") => "restarting",
            Phase::Stopping => "stopping",
            Phase::Backoff => "restarting after a crash",
            Phase::Faulted => "faulted",
        };
        let game = self.manager.game();
        let map = self.live.map.clone().or_else(|| game.and_then(|g| g.map.clone())).unwrap_or_default();
        let mode = self.live.mode.clone().or_else(|| game.and_then(|g| g.mode.clone())).unwrap_or_default();
        let uptime = if phase.is_up() { self.manager.uptime_at(now).map(superintendent::format_duration) } else { None };
        discord::ServerNow {
            id: self.id,
            name: self.name(),
            connected: connected && phase.is_up(),
            up: phase.is_up(),
            state: state.to_owned(),
            stopped_on_purpose: phase == Phase::Idle,
            players: if phase.is_up() { on } else { Vec::new() },
            max: self.live.max_players.unwrap_or(0),
            map,
            mode,
            uptime: uptime.unwrap_or_default(),
            // What plays next and its playlist, read only (D30)
            next: if phase.is_up() && connected { self.playing.play.next.clone() } else { String::new() },
            playlist: self.playing.play.playlist.clone(),
            // The game's team scores (decided 4 December 2026): only while its console says them
            scores: if phase.is_up() && connected { self.playing.play.scores.clone() } else { String::new() },
            films: self.films_folder(),
            // What its readers show unverified (D31), in the window's words
            unverified: self.unverified(),
            game_unverified: self.game_unverified(),
            ..discord::ServerNow::default()
        }
    }

    /// Its console log's path.
    pub fn console_path(&self) -> PathBuf {
        self.console.path().to_path_buf()
    }

    /// Its console log is removed: its server has gone (its output stays in the database for its 7 days).
    pub fn remove_console(&self) {
        self.console.remove();
    }
}

/// How long after a crash line another of the same kind, with no start between, is the same crash said again.
const SAID_AGAIN: Duration = Duration::from_secs(10);

/// Which of a server's console lines are one crash said again (audit 2026-12-07, E5). 0.10 says one game that stopped
/// answering in three lines: "stopped answering: starting it again" twice, then its supervisor's "stopped after 58397 s
/// (its game stopped answering (no live status for 90 s)): starting again in 1 s" (two live servers' consoles,
/// November 2026). Read as three crashes, the window had three crash lines, Discord kept the first (the shortest
/// words) and the machine heard three.
#[derive(Debug, Default)]
struct CrashLines {
    /// The last crash line's kind, and when it was read.
    last: Option<(CrashKind, Instant)>,
}

impl CrashLines {
    /// For one read's lines, read at `now`: whether each is a crash said again, not one of its own. One a later line
    /// of the same read says again (the same kind, no start between) gives way to it, so the supervisor's own words,
    /// which come last, are the ones said; one of the kind last read, within [`SAID_AGAIN`] and with no start since,
    /// is that crash.
    fn said_again(&mut self, lines: &[String], now: Instant) -> Vec<bool> {
        let events: Vec<Option<ConsoleEvent>> = lines.iter().map(|line| parse_console_line(line).map(|parsed| parsed.event)).collect();
        let mut again = vec![false; lines.len()];
        let mut later = None;
        for (index, event) in events.iter().enumerate().rev() {
            match event {
                Some(ConsoleEvent::Crashed { kind, .. }) => {
                    again[index] = later == Some(*kind);
                    later = Some(*kind);
                }
                Some(ConsoleEvent::Started { .. }) => later = None,
                _ => {}
            }
        }
        for (index, event) in events.iter().enumerate() {
            match event {
                Some(ConsoleEvent::Crashed { .. }) if again[index] => {} // the later line speaks for it
                Some(ConsoleEvent::Crashed { kind, .. }) => {
                    let recent = |(said, at): (CrashKind, Instant)| said == *kind && now.duration_since(at) <= SAID_AGAIN;
                    again[index] = self.last.is_some_and(recent);
                    self.last = Some((*kind, now));
                }
                Some(ConsoleEvent::Started { .. }) => self.last = None,
                _ => {}
            }
        }
        again
    }
}

/// A file's text and when it was last written (`None` when the system wouldn't say), both from one opening of it: the
/// time is taken first, so text written since makes it older, never newer.
fn read_with_its_time(path: &std::path::Path) -> std::io::Result<(String, Option<Timestamp>)> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let written = file.metadata()?.modified().ok().and_then(|at| Timestamp::try_from(at).ok());
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok((text, written))
}

/// What `process`'s whole tree uses now, MB, from a table read with memory: `None` when that process (its number and
/// its birth, X3) isn't running any more, so a number another program has taken is never measured.
fn tree_memory(table: &ProcessTable, process: superintendent::Process) -> Option<f64> {
    table.is_running(process).then(|| table.tree_memory_mb(process.pid)).flatten()
}

/// A game as the Servers page says it: `playing Slayer on Guardian`.
/// A Superintendent's event as the Discord bot reads it (the Python version's bus data).
fn superintendent_news(event: &Event) -> Value {
    match event {
        Event::Crashed { why, .. } => json!({"why": why}),
        Event::StartFailed { why, .. } => json!({"why": why}),
        Event::Faulted { reason, retry_at, .. } => json!({"reason": reason, "retry_at": retry_at.map(|at| at.as_second())}),
        Event::Stopped { by, manual } => json!({"by": by, "manual": manual}),
        Event::Restarted { reason, by } => json!({"reason": reason, "by": by}),
        Event::Countdown { reason, seconds, by, .. } => json!({"reason": reason, "seconds": seconds, "by": by}),
        Event::RestartPlanned { when, reason, by } => json!({"when": when.words(), "reason": reason, "by": by}),
        Event::CountdownCancelled { reason } | Event::PlanCancelled { reason } => json!({"reason": reason}),
        Event::CheckFailed { reason, why, stopped } => json!({"reason": reason, "why": why, "stopped": stopped}),
        Event::SaveLost { reason, why } => json!({"reason": reason, "why": why}),
        Event::PlanDropped { reason } => json!({"reason": reason}),
        _ => json!({}),
    }
}

/// A line of the restart-loop alert's: its level, its kind, the line, and its data (JSON).
type AlertLine = (Level, &'static str, String, String);

/// The restart-loop alert's effects (`RestartAlert::look`): its line, said once with its event's kind
/// (`server.restart_loop` as a loop is raised, `server.restart_loop_over` as it calms) and the count as data, so the
/// window raises its alert from the kind, never the words; and the effects left for the watchdog's handling.
fn alert_lines(effects: Vec<watchdog::Effect>) -> (Vec<AlertLine>, Vec<watchdog::Effect>) {
    let Some(event) = effects.iter().find_map(|effect| match effect {
        watchdog::Effect::Event(event) => Some(event.clone()),
        _ => None,
    }) else {
        return (Vec::new(), effects);
    };
    let data = watchdog_news(&event).to_string();
    let (mut lines, mut rest) = (Vec::new(), Vec::new());
    for effect in effects {
        match effect {
            watchdog::Effect::Log { level, text } => lines.push((level, event.name(), text, data.clone())),
            other => rest.push(other),
        }
    }
    (lines, rest)
}

/// A watchdog's event as the Discord bot reads it.
fn watchdog_news(event: &watchdog::Event) -> Value {
    match event {
        watchdog::Event::Health { level, previous, reasons } => json!({"level": level.word(), "previous": previous.word(), "reasons": reasons}),
        watchdog::Event::RestartLoop { count } | watchdog::Event::RestartLoopOver { count } => json!({"count": count}),
        _ => json!({}),
    }
}

fn game_text(game: &superintendent::Game) -> String {
    let phase = match &game.phase {
        superintendent::GamePhase::NoGame => "in the lobby".to_string(),
        superintendent::GamePhase::Playing => "playing".to_string(),
        superintendent::GamePhase::Finished => "finished".to_string(),
        superintendent::GamePhase::Other(word) => word.replace('_', " "),
    };
    let what = match (&game.mode, &game.map) {
        (Some(mode), Some(map)) => format!("{mode} on {map}"),
        (Some(one), None) | (None, Some(one)) => one.clone(),
        (None, None) => return phase,
    };
    // In the lobby, the game named is the one coming
    if game.phase == superintendent::GamePhase::NoGame { format!("{phase}: {what} next") } else { format!("{phase} {what}") }
}

/// The watchdog's and the keepalive's settings handed a new copy when Huragok's changed (a `huragok setting` or the
/// window's, in force at once): whether either changed. What they've seen of the run stays.
fn retune(watchdog: &mut Watchdog, keepalive: &mut Keepalive, settings: &Settings) -> bool {
    let mut changed = false;
    if *watchdog.settings() != settings.watchdog {
        watchdog.set_settings(settings.watchdog.clone());
        changed = true;
    }
    if *keepalive.settings() != settings.keepalive {
        keepalive.set_settings(settings.keepalive.clone());
        changed = true;
    }
    changed
}

/// How often a server's VPN block is looked at (P14).
pub const VPN_EVERY: Duration = Duration::from_secs(600);

/// A server's VPN block from its `vpn` reply's data, as 0.10.12 gives it (`rcon::known::VPN` guards its shape): its
/// lists named as replies name them (a web address without its scheme, a file by its name alone), then the ASN table.
pub fn vpn_block(data: &Value) -> warnings::VpnBlock {
    let number = |value: Option<&Value>| value.and_then(Value::as_u64).unwrap_or(0);
    let lists = data.get("lists").filter(|l| l.is_object());
    let list = |entry: &Value, key: &str| warnings::VpnList {
        name: vergil::vpn::list_name(entry.get(key).and_then(Value::as_str)),
        ranges: number(entry.get("ranges")),
        asns: number(entry.get("asns")),
        fetched_at: entry.get("fetched_at").and_then(Value::as_i64),
        // Said without any web address's user, password or query: a fetch error names the address it asked, whole
        // (the audit of 7 December 2026, H8), and this goes into a warning, its stored fact and the report
        problem: entry.get("problem").and_then(Value::as_str).filter(|p| !p.trim().is_empty()).map(vergil::vpn::without_secrets),
    };
    let mut found: Vec<warnings::VpnList> = lists
        .and_then(|l| l.get("sources"))
        .and_then(Value::as_array)
        .map(|sources| sources.iter().map(|s| list(s, "list")).collect())
        .unwrap_or_default();
    if let Some(table) = lists.and_then(|l| l.get("table")).filter(|t| t.is_object()) {
        let mut table_list = list(table, "table");
        table_list.name = format!("the ASN table ({})", table_list.name);
        table_list.ranges = 0; // its rows aren't ranges blocked
        found.push(table_list);
    }
    warnings::VpnBlock {
        on: data.get("block_vpn").and_then(Value::as_bool).unwrap_or(false),
        fail_closed: data.get("fail_closed").and_then(Value::as_bool).unwrap_or(false),
        loaded: lists.is_some(),
        ranges: number(lists.and_then(|l| l.get("ranges")).or_else(|| data.get("ranges"))),
        lists: found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superintendent::{Game, GamePhase};

    #[test]
    fn a_refused_restart_tells_discord_whether_the_server_was_stopped() {
        // Decided 22 December 2026: one that wasn't working is stopped instead, and Discord's alert says so
        for stopped in [false, true] {
            let news = superintendent_news(&Event::CheckFailed { reason: "not responding".into(), why: "bad key".into(), stopped });
            assert_eq!(news, json!({"reason": "not responding", "why": "bad key", "stopped": stopped}));
        }
    }

    #[test]
    fn one_game_that_stops_answering_is_one_crash_in_the_supervisors_own_words() {
        // A live server's console (November 2026): one hang, three crash lines (audit 2026-12-07, E5)
        let hang = [
            r#"[server] "LZ Test Server" stopped answering: starting it again"#,
            r#"[server] "LZ Test Server" stopped answering: starting it again"#,
            r#"[server] "LZ Test Server" stopped after 58397 s (its game stopped answering (no live status for 90 s)): starting again in 1 s. See data\lz-test-server\server.log."#,
        ]
        .map(String::from);
        let started = r#"[server] "LZ Test Server" on port 46181: Slayer on Guardian (pid 4242)"#.to_string();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        // Read together: the supervisor's line, last, is the one said
        let mut crashes = CrashLines::default();
        assert_eq!(crashes.said_again(&hang, at(0)), [true, true, false]);
        // Read apart: the first said, the rest its crash said again
        let mut crashes = CrashLines::default();
        assert_eq!(crashes.said_again(&hang[..1], at(0)), [false]);
        assert_eq!(crashes.said_again(&hang[1..], at(1)), [true, true]);
        // Its game started again: the next hang is a crash of its own, and so is one long after with no start said
        assert_eq!(crashes.said_again(&[started.clone(), hang[0].clone()], at(60)), [false, false]);
        assert_eq!(crashes.said_again(&hang[..1], at(120)), [false]);
        // Two kinds are two crashes, however close: the engine ending, then an exception
        let engine = r#"[server] "Alpha": the engine ended; starting it again with the next game"#.to_string();
        let exception = r#"[server] "Alpha" stopped after 757 s (it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10)); if this keeps happening, send its log with a bug report): starting again in 1 s. See server.log."#.to_string();
        let mut crashes = CrashLines::default();
        assert_eq!(crashes.said_again(&[engine, exception, started], at(0)), [false, false, false]);
    }

    #[test]
    fn a_change_to_the_watchdogs_or_the_keepalives_settings_reaches_a_running_server_at_once() {
        // They were only read as a server's unit was made: `watchdog.mode`, shown as "in force at once", wasn't
        let now = superintendent::Now::new(superintendent::Mono::default(), Timestamp::UNIX_EPOCH, superintendent::jiff::tz::TimeZone::UTC);
        let mut settings = Settings::default();
        let mut watchdog = Watchdog::new(settings.watchdog.clone(), &now);
        let mut keepalive = Keepalive::new(settings.keepalive.clone());
        assert!(!retune(&mut watchdog, &mut keepalive, &settings), "nothing changed: nothing handed on");
        settings = Settings::from_rows(&[
            ("watchdog.mode".into(), r#""watch""#.into()),
            ("watchdog.dead".into(), r#""act""#.into()),
            ("keepalive.act".into(), "false".into()),
        ]);
        assert!(retune(&mut watchdog, &mut keepalive, &settings));
        assert_eq!((watchdog.settings().mode, watchdog.settings().dead), (watchdog::Mode::Watch, watchdog::Action::Act));
        assert!(!keepalive.settings().act);
    }

    #[test]
    fn a_restart_loops_line_is_kinded_as_its_event_so_the_window_raises_an_alert_for_it() {
        let at = |second: i64| Timestamp::from_second(second).unwrap();
        let now = |second: i64| superintendent::Now::new(superintendent::Mono::default(), at(second), superintendent::jiff::tz::TimeZone::UTC);
        let restarts: Vec<Timestamp> = (0..watchdog::ALERT_AT as i64).map(|i| at(1_800_000_000 - 60 * i)).collect();
        let mut alert = RestartAlert::new(None);
        let (lines, rest) = alert_lines(alert.look(&restarts, &now(1_800_000_000)));
        assert_eq!(lines.len(), 1, "one line, not a log line and a second for the window");
        let (level, kind, text, data) = &lines[0];
        assert_eq!((*level, *kind), (Level::Warning, "server.restart_loop"));
        assert!(text.starts_with(&format!("restarted {} times in the last hour", watchdog::ALERT_AT)), "{text}");
        assert_eq!(data, &json!({"count": watchdog::ALERT_AT}).to_string());
        assert!(matches!(rest.as_slice(), [watchdog::Effect::Event(watchdog::Event::RestartLoop { .. })]), "the event still goes to Discord");
        // Calmed down: its line kinded as such
        let (lines, _) = alert_lines(alert.look(&restarts[..1], &now(1_800_000_060)));
        assert_eq!(lines.iter().map(|l| l.1).collect::<Vec<_>>(), ["server.restart_loop_over"]);
        // Effects with no event of the alert's pass as they were
        let (lines, rest) = alert_lines(vec![watchdog::Effect::Judge]);
        assert!(lines.is_empty() && rest == [watchdog::Effect::Judge]);
    }

    #[test]
    fn a_servers_vpn_block_is_read_as_0_10_12_gives_it() {
        // P14: `vpn`'s data on 3 December 2026, a file list failing beside a web list, then no list at all
        let data = serde_json::json!({"allowed": [], "block_vpn": true, "fail_closed": true, "ranges": 1, "lists": {
            "memory": 140, "ranges": 1, "refreshed_at": 1796309878,
            "sources": [
                {"asns": 0, "fetched_at": 1796309878, "list": "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt", "ranges": 1},
                {"asns": 0, "list": "C:\\Users\\Host\\scratch\\no-such-list.txt", "problem": "The system cannot find the file specified. (os error 2)", "ranges": 0}
            ],
            "table": {"announced": 808, "asns": 971, "blocks": 107038, "fetched_at": 1796309783, "rows": 719149, "table": "https://iptoasn.com/data/ip2asn-combined.tsv.gz"}}});
        let block = vpn_block(&data);
        assert!(block.on && block.fail_closed && block.loaded);
        assert_eq!(block.ranges, 1);
        let names: Vec<&str> = block.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt", "no-such-list.txt", "the ASN table (iptoasn.com/data/ip2asn-combined.tsv.gz)"], "never a path on the host's machine");
        assert_eq!(block.lists[1].fetched_at, None);
        assert!(block.lists[1].problem.as_deref().is_some_and(|p| p.starts_with("The system cannot find")));
        assert_eq!((block.lists[2].asns, block.lists[2].ranges), (971, 0));
        let none = vpn_block(&serde_json::json!({"allowed": [], "block_vpn": true, "fail_closed": true, "lists": null, "ranges": null}));
        assert!(none.on && !none.loaded && none.lists.is_empty());
        // A paid list fetched with a key in its address: neither its name nor what went wrong carries the user, the
        // password or the query (the audit of 7 December 2026, A16 and H8)
        let paid = "https://alice:hunter2@lists.example.net/vpn.txt?token=s3cr3t";
        let data = serde_json::json!({"block_vpn": true, "lists": {"ranges": 0, "sources": [
            {"asns": 0, "list": paid, "problem": format!("error sending request for url ({paid})"), "ranges": 0}
        ]}});
        let block = vpn_block(&data);
        assert_eq!(block.lists[0].name, "lists.example.net/vpn.txt");
        assert_eq!(block.lists[0].problem.as_deref(), Some("error sending request for url (https://lists.example.net/vpn.txt)"));
    }

    #[test]
    fn a_servers_game_is_said_as_the_servers_page_shows_it() {
        assert_eq!(game_text(&Game::new(GamePhase::Playing, "Guardian", "Slayer")), "playing Slayer on Guardian");
        assert_eq!(game_text(&Game::new(GamePhase::NoGame, "Guardian", "Slayer")), "in the lobby: Slayer on Guardian next");
        let lobby = Game { phase: GamePhase::NoGame, map: None, mode: None };
        assert_eq!(game_text(&lobby), "in the lobby");
        let voting = Game { phase: GamePhase::Other("between_rounds".into()), map: Some("Valhalla".into()), mode: None };
        assert_eq!(game_text(&voting), "between rounds Valhalla");
    }

    #[test]
    fn the_memory_case_is_given_the_whole_trees_memory_of_the_process_it_knows_and_never_a_strangers() {
        // Decided 4 December 2026: `watchdog.memory_mb` did nothing, as nothing was measured. This test's
        // own process stands in for a server's: measured from a table read with memory, never from one without
        let me = std::process::id();
        let process = ProcessTable::of(&[me]).process(me).expect("this test is in the table");
        let memory = tree_memory(&ProcessTable::with_memory(), process).expect("measured");
        assert!(memory > 1.0, "{memory} MB");
        assert_eq!(tree_memory(&ProcessTable::read(), process), None, "a table read without memory says nothing");
        // A number another process has taken since (another birth) is a stranger's: never measured for this server
        let stranger = superintendent::Process { birth: process.birth.map(|_| superintendent::Birth::Windows { created: 1 }), ..process };
        if stranger.birth.is_some() {
            assert_eq!(tree_memory(&ProcessTable::with_memory(), stranger), None);
        }
    }
}
