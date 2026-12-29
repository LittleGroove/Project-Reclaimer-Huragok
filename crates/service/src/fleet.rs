//! The fleet (the Python version's `servers/fleet.py` and `superintendent.py`): one unit per server, ticked together
//! once a second; the servers folder looked at again every 10 s (a folder found while running is taken once its
//! `dedicated.toml` has been left alone for a minute; one whose folder has gone is forgotten once it stops, at once when
//! it isn't running); the requests from the local connection answered; and closing, which leaves every server running
//! (A1).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use process::{Backend, ConsoleLog, PortWatch, ProcessTable};
use superintendent::jiff::Timestamp;
use superintendent::jiff::tz::TimeZone;
use superintendent::{Kept, Level, Mono, Now, Request, Restart};
use vergil::{Book, Clock, Cx, Vergil};

use crate::feed::{self, Update, Watcher, Watchers};
use crate::folders::{self, Found};
use crate::identity::{self, Known};
use crate::ipc::{self, Action, Reply};
use crate::places::{DataFolder, same_place};
use crate::say::{Line, Out, from};
use crate::settings::{HURAGOK, IfEmpty, ServerSettings, Settings, server_scope};
use crate::store::Store;
use crate::unit::{Ctx, ForVergil, Msg, Unit};
use crate::voice::VoiceFiles;

/// The fleet's tick.
pub const TICK: Duration = Duration::from_secs(1);
/// The servers folder is looked at again this often (the Python version's `DISCOVER_SECONDS`).
pub const DISCOVER_EVERY: Duration = Duration::from_secs(10);
/// A folder found while running is taken once its `dedicated.toml` has been left alone this long: one just made
/// with the program's own `dedicated init` has two servers on 49176 and 49177 (where live servers often are) until
/// the host edits it, and was started within seconds (decided 25 November 2026).
pub const NEW_FOLDER_SETTLE: Duration = Duration::from_secs(60);
/// A new version is unproven until it has run this long (A3).
pub const PROVEN_AFTER: Duration = Duration::from_secs(150);
/// Every table's retention is applied this often.
pub const CLEAN_UP_EVERY: Duration = Duration::from_secs(3600);
/// What the Discord bot has waiting goes in at most this long as Huragok closes (the Python version's drain).
pub const DISCORD_DRAIN: Duration = Duration::from_secs(5);
/// This build's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A new folder waiting to be left alone.
#[derive(Debug)]
struct Settling {
    modified: Option<SystemTime>,
    since: Instant,
    changed: bool,
}

/// What [`NewFolders::look`] says of a new server's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Left alone long enough: take it.
    Take,
    /// Not yet; `first` the first time it's seen (said once).
    Wait {
        /// Seen for the first time.
        first: bool,
    },
}

/// New servers' `dedicated.toml`s, each taken once it has been left alone for [`NEW_FOLDER_SETTLE`]: unchanged that
/// long on the monotonic clock since first seen, or first seen already that old on the wall clock and unchanged since.
/// A file the clock says was written in the future (a clock set back) waits on the monotonic clock, never until the
/// wall clock catches up (the Python version compared `time.time()` with its time, `superintendent.py:440-445`).
#[derive(Debug, Default)]
pub struct NewFolders {
    seen: HashMap<PathBuf, Settling>,
}

impl NewFolders {
    /// One look at a new server's file: last written `modified`, at `mono` and `wall`.
    pub fn look(&mut self, path: &std::path::Path, modified: Option<SystemTime>, mono: Instant, wall: SystemTime) -> Settled {
        let first = !self.seen.contains_key(path);
        let entry = self.seen.entry(path.to_path_buf()).or_insert(Settling { modified, since: mono, changed: false });
        if entry.modified != modified {
            entry.modified = modified;
            entry.since = mono;
            entry.changed = true;
        }
        let quiet = mono.duration_since(entry.since) >= NEW_FOLDER_SETTLE;
        let old = modified.and_then(|at| wall.duration_since(at).ok()).is_some_and(|age| age >= NEW_FOLDER_SETTLE);
        if quiet || (old && !entry.changed) {
            self.seen.remove(path);
            return Settled::Take;
        }
        Settled::Wait { first }
    }

    /// Taken some other way (at the start, or a rename): forgotten.
    pub fn forget(&mut self, path: &std::path::Path) {
        self.seen.remove(path);
    }

    /// Files no longer there are forgotten (X5).
    pub fn tidy(&mut self) {
        self.seen.retain(|path, _| path.exists());
    }
}

/// Every server, looked after.
pub struct Fleet {
    data: DataFolder,
    servers_folder: PathBuf,
    settings: Settings,
    store: Store,
    backend: Arc<Backend>,
    rt: tokio::runtime::Handle,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    origin: Instant,
    zone: TimeZone,
    out: Out,
    ports: PortWatch,
    overrides: HashMap<String, String>,
    units: Vec<Unit>,
    /// `huragok say`s under way, each answered once every server has (D27).
    says: Vec<saying::Saying>,
    /// Restarts now asked over the local connection, each answered once every server's `dedicated check` is over.
    restarts: Vec<restarting::Restarting>,
    /// Addresses being checked on every server (P13), each answered once every server has.
    checks: Vec<checking::Checking>,
    /// Checks made, for each one's number.
    checks_made: u64,
    problems: Vec<String>,
    settling: NewFolders,
    generation: u64,
    started: Instant,
    proven: bool,
    scanned: Instant,
    cleaned: Instant,
    /// Vergil: one for every server (moderation is every server's, C2).
    vergil: Vergil,
    /// Each server's dedicated.toml, for the voice toggles alone (B2).
    voice: VoiceFiles,
    /// The stats: each server's relay, its games and their kill feeds (`relay`).
    relay: crate::relay::Relaying,
    /// The windows watching (`feed`).
    watchers: Watchers,
    /// The Discord bot: what it decides, here beside the database (`discord`).
    discord: discord::Bot,
    /// Its web client and gateway, on the runtime: what comes back reaches this loop as [`Msg::Discord`].
    discord_io: discord::runner::Runner,
    /// Every server's warnings (`crates/warnings`), kept in the database.
    warnings: warnings::Book,
    /// Why the warnings kept couldn't be read, said as Huragok starts.
    warnings_unread: Option<String>,
    /// When each server's program was last looked at in the firewall.
    firewalls: crate::firewall::Looks,
    /// How the firewall is asked (a stand-in in tests).
    firewall_probe: crate::firewall::Probe,
    /// The service's keeper of a Mac's wakefulness (`process::awake`, decided 26 December 2026): `None` but for the
    /// service on a Mac, never a test's fleet unless it gives one.
    awake: Option<process::awake::KeepAwake>,
    /// Huragok's own updates, Project Reclaimer's releases and held mod updates (`crate::updates`, `updating`).
    updates: crate::updates::Updates,
    /// The computer's free memory, said once under `watchdog.min_free_mb` and again only once back over 1.1 times it
    /// (P28), looked at once a minute.
    free_memory: watchdog::FreeMemory,
    memory_due: Instant,
    /// Said closing the moment the stop comes, before anything closes: nothing starts afresh during a stop (the keeper,
    /// a panic), and the keeper's wait is woken.
    closing: Option<crate::keeper::Closing>,
    /// The loop's own long work marked under way for the keeper (an import): its silence then isn't a stuck loop.
    busy: Option<crate::keeper::Busy>,
    /// The close, step by step (`closing`): a slow step is said in the startup log as it runs.
    trace: Option<crate::closing::Trace>,
}

/// One server's answer to a start, stop, restart or cancel: its name, its unit (id and generation), and its answer or
/// the number its answer will come with ([`Fleet::server_asks`]).
type ServerAsked = (String, (i64, u64), Result<superintendent::Answer, superintendent::RequestId>);

/// The unit context for one step: built from the fleet's own fields, so the units can be borrowed beside it.
macro_rules! ctx {
    ($fleet:ident, $now:expr) => {
        Ctx {
            now: $now,
            store: &mut $fleet.store,
            backend: &$fleet.backend,
            rt: &$fleet.rt,
            tx: &$fleet.tx,
            out: $fleet.out,
            settings: &$fleet.settings,
            ports: &mut $fleet.ports,
            relay: &mut $fleet.relay,
            warnings: &mut $fleet.warnings,
        }
    };
}

/// The updates' side of the fleet (after `ctx!`, which it uses).
mod checking;
mod restarting;
mod saying;
mod updating;

pub use saying::wait_for as say_wait;

/// The servers a name means, among (name, slug, folder) in the list's order: `all`; else by name (any case), then
/// slug, then its folder's name when that folder holds that server alone, then its place in the list (`#2`, or `2`
/// when no server is called 2). The Python version's `Fleet.find` and `Settings.server`.
pub fn find(servers: &[(&str, &str, &std::path::Path)], name: &str) -> Vec<usize> {
    if means_all(name) {
        return (0..servers.len()).collect();
    }
    let name = name.trim();
    let lower = name.to_lowercase();
    if let Some(index) = servers.iter().position(|(own, _, _)| own.to_lowercase() == lower) {
        return vec![index];
    }
    if let Some(index) = servers.iter().position(|(_, slug, _)| *slug == lower) {
        return vec![index];
    }
    let in_folder: Vec<usize> = (0..servers.len())
        .filter(|&index| servers[index].2.file_name().is_some_and(|folder| folder.to_string_lossy().to_lowercase() == lower))
        .collect();
    if in_folder.len() == 1 {
        return in_folder;
    }
    let number = name.strip_prefix('#').unwrap_or(name);
    if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
        return match number.parse::<usize>() {
            Ok(place) if place >= 1 && place <= servers.len() => vec![place - 1],
            _ => Vec::new(),
        };
    }
    Vec::new()
}

/// This computer's time zone, for times of day (the daily restart, the clock on log lines). One that can't be read
/// is UTC, said on the terminal and in the startup log by the caller ([`zone_problem`]).
pub fn local_zone() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

/// Why this computer's time zone can't be read, if it can't.
pub fn zone_problem() -> Option<String> {
    TimeZone::try_system().err().map(|error| {
        format!("couldn't read this computer's time zone ({error}): times of day, the daily restart's too, are UTC")
    })
}

/// A server with no process of its own that isn't about to have one but by its next try: stopped, FAULTED or someone
/// else's (settled), waiting to try again (backoff), or running the jobs it waits for before a start (preparing). One
/// whose folder has gone is forgotten at once, never said to be running nor started again from a folder that isn't
/// there (the Python version on the first real Mac, 29 November 2026: a folder moved while its server waited to try
/// again, two starts failed with "No such file", and the server was said to be still running).
fn not_running(unit: &Unit) -> bool {
    use superintendent::Phase;
    !unit.alive() && (unit.manager.settled() || matches!(unit.manager.phase(), Phase::Backoff | Phase::Preparing))
}

/// Whether a name names every server (`all`, `*`, or nothing).
pub fn means_all(name: &str) -> bool {
    matches!(name.trim().to_lowercase().as_str(), "" | "all" | "*")
}

/// The Discord bot's web client and gateway, what comes of them handed to the fleet's loop.
fn discord_runner(rt: &tokio::runtime::Handle, tx: &Sender<Msg>, endpoints: discord::runner::Endpoints) -> discord::runner::Runner {
    let back = tx.clone();
    let deliver: discord::runner::Deliver = Arc::new(move |input| {
        let _ = back.send(Msg::Discord(input));
    });
    discord::runner::Runner::new(rt.clone(), deliver, endpoints)
}

impl Fleet {
    /// A fleet for the servers in `servers_folder`, keeping its state in `store`.
    #[allow(clippy::too_many_arguments)] // what it's made of, as the service has them
    pub fn new(
        data: DataFolder,
        servers_folder: PathBuf,
        settings: Settings,
        store: Store,
        backend: Arc<Backend>,
        rt: tokio::runtime::Handle,
        channel: (Sender<Msg>, Receiver<Msg>),
        out: Out,
    ) -> Fleet {
        let (tx, rx) = channel;
        let now = Instant::now();
        let vergil = Vergil::new(vergil::Settings::from_rows(&store.settings(HURAGOK)));
        let relay = crate::relay::Relaying::new(rt.clone(), tx.clone(), data.root());
        let discord_io = discord_runner(&rt, &tx, discord::runner::Endpoints::default());
        let (warnings, warnings_unread) = match warnings::Book::load(store.conn()) {
            Ok(book) => (book, None),
            Err(error) => (warnings::Book::default(), Some(format!("couldn't read the warnings kept ({error}): each is raised afresh"))),
        };
        Fleet {
            data,
            servers_folder,
            settings,
            store,
            backend,
            rt,
            tx,
            rx,
            origin: now,
            zone: local_zone(),
            out,
            ports: PortWatch::new(),
            overrides: folders::overrides(std::env::vars()),
            units: Vec::new(),
            says: Vec::new(),
            restarts: Vec::new(),
            checks: Vec::new(),
            checks_made: 0,
            problems: Vec::new(),
            settling: NewFolders::default(),
            generation: 0,
            started: now,
            proven: false,
            scanned: now,
            cleaned: now,
            vergil,
            voice: VoiceFiles::default(),
            relay,
            watchers: Watchers::default(),
            discord: discord::Bot::new(),
            discord_io,
            warnings,
            warnings_unread,
            firewalls: crate::firewall::Looks::default(),
            firewall_probe: crate::firewall::probe,
            awake: None,
            updates: crate::updates::Updates::new(VERSION),
            free_memory: watchdog::FreeMemory::default(),
            memory_due: Instant::now(),
            closing: None,
            busy: None,
            trace: None,
        }
    }

    /// What's said closing the moment a stop comes (the keeper's, the panic hook's), and the trace the close's steps
    /// are kept in. Before [`Fleet::run`].
    pub fn closing_with(&mut self, closing: crate::keeper::Closing, trace: crate::closing::Trace) {
        self.closing = Some(closing);
        self.trace = Some(trace);
    }

    /// Where the loop marks its own long work under way for the keeper (decided 22 December 2026).
    /// Before [`Fleet::run`].
    pub fn busy_with(&mut self, busy: crate::keeper::Busy) {
        self.busy = Some(busy);
    }

    /// The close's next step, kept in its trace.
    fn closing_step(&self, what: &str) {
        if let Some(trace) = &self.trace {
            trace.step(what);
        }
    }

    /// Closed: everything but the database let go (each server's watch, Vergil, the bot and its runner, the stats
    /// relays) and the database handed back, to be closed as a step of its own.
    pub fn into_store(self) -> Store {
        self.store
    }

    /// How the firewall is asked about each server's program: a stand-in, for tests. Before [`Fleet::boot`].
    pub fn firewall_with(&mut self, probe: crate::firewall::Probe) {
        self.firewall_probe = probe;
    }

    /// Keeps the Mac awake while this fleet runs (the service on a Mac: `process::awake::KeepAwake::for_this_system`; a
    /// stand-in for tests), from its first tick until it closes.
    pub fn keep_awake_with(&mut self, awake: process::awake::KeepAwake) {
        self.awake = Some(awake);
    }

    /// The Mac kept awake: looked at every tick, started again if it has ended, and what's to say said.
    fn keep_awake(&mut self) {
        let Some(said) = self.awake.as_mut().and_then(|awake| awake.look(Instant::now())) else { return };
        let level = if said.warning { Level::Warning } else { Level::Info };
        self.say(from::SERVICE, level, None, "log", &said.text);
    }

    /// Where the Discord bot finds Discord: a fake one, for tests. Before [`Fleet::boot`].
    pub fn discord_at(&mut self, endpoints: discord::runner::Endpoints) {
        self.discord_io = discord_runner(&self.rt, &self.tx, endpoints);
    }

    fn now(&self) -> Now {
        Now::new(Mono::of(Instant::now(), self.origin), Timestamp::now(), self.zone.clone())
    }

    /// The service's own line (Huragok's).
    fn say(&mut self, target: &str, level: Level, server: Option<(i64, &str)>, kind: &str, text: &str) {
        let now = self.now();
        self.out.say(&mut self.store, &now, Line { target, level, server, kind, text, data: None });
    }

    /// The servers being looked after.
    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    /// Starts: this version recorded (A3), the servers found, each picked up or started as its record says.
    pub fn boot(&mut self) {
        let now = self.now();
        self.store.started_version(VERSION, now.wall.as_second());
        let text = format!(
            "Huragok {VERSION} started (process {}): data folder {}, servers folder {}",
            std::process::id(),
            self.data.root().display(),
            self.servers_folder.display()
        );
        self.say(from::SERVICE, Level::Info, None, "service.start", &text);
        for problem in self.settings.problems.clone().into_iter().chain(zone_problem()).chain(self.warnings_unread.take()) {
            self.say(from::SERVICE, Level::Warning, None, "log", &problem);
        }
        // Vergil's rules, banned names and the echoes still waited for (X12), before any server is heard
        self.vergil_do(|vergil, cx| vergil.boot(cx));
        self.discover(true);
        // The Discord bot: its settings and token read, signing in when it's on; Huragok's start said there
        self.discord_roster();
        self.discord_do(|bot, cx| {
            bot.boot(cx);
            bot.happened(cx, discord::Happened::Started { version: VERSION.into() });
        });
        // What the update before this start left (a version put back, one installed), said; the first looks planned
        self.updates_boot();
        // The stats relays listen again on their ports (a server still running reports there), and the reports kept
        // that aren't in the stats yet are read in
        let logs = self.units.iter().map(|unit| (unit.id, unit.found.data_dir.join("server.log"))).collect();
        let said = self.relay.boot(self.store.conn(), &logs);
        self.say_stats(said);
        if self.units.is_empty() {
            let text = format!(
                "no servers yet: each one is a folder in the servers folder ({}), made with `dedicated init`",
                self.servers_folder.display()
            );
            self.say(from::FLEET, Level::Info, None, "log", &text);
        }
    }

    /// Runs until Huragok closes.
    pub fn run(&mut self) {
        let mut next = Instant::now();
        loop {
            let wake = self.discord.due(Instant::now()).map_or(next, |due| due.min(next));
            match self.rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(msg) => {
                    if !self.handle(msg) {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            // The Discord bot's outbox: a request whose wait is over goes now, not at the next tick
            if self.discord.due(now).is_some_and(|due| due <= now) {
                self.discord_do(|bot, cx| bot.poll(cx.clock.mono));
            }
            if now >= next {
                self.tick();
                next += TICK;
                if next <= now {
                    next = now + TICK; // a slow tick isn't made up for with a burst of them
                }
            }
        }
    }

    /// One tick: every server, then discovery, proving this version and the clean-up when they're due.
    pub fn tick(&mut self) {
        let table = self.units.iter().any(Unit::priority_due).then(ProcessTable::read);
        for index in 0..self.units.len() {
            let now = self.now();
            let unit = &mut self.units[index];
            let due = unit.priority_due();
            let mut ctx = ctx!(self, now);
            unit.tick(&mut ctx, if due { table.as_ref() } else { None });
        }
        self.hand_on_logs();
        self.restarts_answered();
        // How each server that isn't up came to be so: a stop made on purpose is never an outage (E9)
        for index in 0..self.units.len() {
            let (id, down) = (self.units[index].id, self.units[index].down());
            self.vergil.server_down(id, down);
            // The version it runs, for the event rules' tier C steps (D31)
            self.vergil.server_version(id, self.units[index].version.as_deref());
        }
        // Each start and restart on purpose, for the event rules' `server_started` and `server_restarted`
        let news: Vec<(i64, bool)> = self.units.iter_mut().flat_map(|unit| unit.take_for_rules().into_iter().map(|restarted| (unit.id, restarted)).collect::<Vec<_>>()).collect();
        for (id, restarted) in news {
            self.vergil_do(|vergil, cx| vergil.rules_server_news(cx, id, restarted));
        }
        self.vergil_do(|vergil, cx| vergil.tick(cx));
        self.hand_on_news();
        self.discord_roster();
        self.discord_do(|bot, cx| bot.tick(cx));
        let said = self.relay.tick(self.store.conn(), self.now().wall.as_second());
        self.say_stats(said);
        self.look_at_memory();
        self.keep_awake();
        self.updates_tick();
        self.says_tick();
        self.checks_tick();
        self.look_at_firewalls();
        self.forget_stopped();
        self.feed();
        if self.scanned.elapsed() >= DISCOVER_EVERY {
            self.scanned = Instant::now();
            self.discover(false);
        }
        if !self.proven && self.started.elapsed() >= PROVEN_AFTER {
            self.proven = true;
            let now = self.now().wall.as_second();
            self.store.proven(VERSION, now);
        }
        if self.cleaned.elapsed() >= CLEAN_UP_EVERY {
            self.cleaned = Instant::now();
            let now = self.now().wall.as_second();
            self.store.clean_up(now);
        }
    }

    /// The computer's free memory, once a minute (P28): under `watchdog.min_free_mb`, said once; back over 1.1 times it,
    /// said once. Machine-wide, never a server's.
    fn look_at_memory(&mut self) {
        let now = Instant::now();
        if now < self.memory_due {
            return;
        }
        self.memory_due = now + Duration::from_secs(60);
        let limit = self.settings.watchdog.min_free_mb;
        if limit == 0 && !self.free_memory.low() {
            return;
        }
        let Ok(mut system) = sysinfo::System::new() else { return };
        system.refresh_memory();
        let available = system.available_memory() / (1024 * 1024);
        if available == 0 {
            return; // not measured here: nothing is said on a reading of nothing
        }
        match self.free_memory.look(available, limit) {
            Some(said @ watchdog::Memory::Low { .. }) => self.say(from::WATCHDOG, Level::Warning, None, "memory.low", &said.words()),
            Some(said @ watchdog::Memory::Back { .. }) => self.say(from::WATCHDOG, Level::Info, None, "memory.ok", &said.words()),
            None => {}
        }
    }

    /// The stats relay's news for the rules and the guards: live medals (P25) as moments for the event rules (each
    /// kill's are kept in its kill feed: no lines of their own since 4 December 2026); what the
    /// game report reader met (D31), on its server's guard.
    fn hand_on_stats(&mut self) {
        for earned in self.relay.take_earned() {
            if !self.units.iter().any(|unit| unit.id == earned.server) {
                continue;
            }
            // Each medal its own moment for the event rules (E9)
            for medal in &earned.medals {
                self.vergil_do(|vergil, cx| vergil.medal(cx, earned.server, &earned.id, &earned.name, medal));
            }
        }
        for (server, found) in self.relay.take_met() {
            if let Some(index) = self.units.iter().position(|unit| unit.id == server) {
                let now = self.now();
                let mut ctx = ctx!(self, now);
                self.units[index].reader_met(&mut ctx, &stats::report::READER, found);
            }
        }
    }

    fn unit(&mut self, id: i64, generation: u64) -> Option<usize> {
        self.units.iter().position(|unit| unit.id == id && unit.generation == generation)
    }

    /// One message. False once Huragok closes.
    pub fn handle(&mut self, msg: Msg) -> bool {
        let now = self.now();
        match msg {
            Msg::Rcon { id, generation, notice } => {
                if let Some(index) = self.unit(id, generation) {
                    let mut ctx = ctx!(self, now);
                    self.units[index].heard(notice.clone(), &mut ctx);
                    // Vergil hears what the console says too: joins, leaves, chat, and what the server announces
                    match notice {
                        rcon::Notice::Connected { .. } => {
                            self.relay.connection(id); // live medals start afresh (P25)
                            self.vergil_do(|vergil, cx| vergil.connected(cx, id))
                        }
                        rcon::Notice::Disconnected => {
                            self.relay.connection(id);
                            let down = self.units[index].down();
                            self.vergil.server_down(id, down);
                            self.vergil.disconnected(id)
                        }
                        // Events dropped: Vergil's findings count again from here (D35)
                        rcon::Notice::Lagged { .. } => self.vergil_do(|vergil, cx| vergil.lagged(cx, id)),
                        rcon::Notice::Event { name, data, time } => {
                            // Each game's kills, for its kill feed: who's who read again for one it doesn't know
                            let wall = self.now().wall.as_millisecond() as f64 / 1000.0;
                            if self.relay.console_event(id, &name, &data, wall) {
                                self.units[index].refresh_soon();
                            }
                            self.hand_on_stats();
                            // The bot hears it first (a join's name, a vote), as the Python version's bus had it
                            let heard = discord::Happened::Console { server: id, name: name.clone(), data: serde_json::Value::Object(data.clone()) };
                            self.discord_do(|bot, cx| bot.happened(cx, heard));
                            // With the server's own time: the findings lane counts by it (D35)
                            self.vergil_do(|vergil, cx| vergil.event_at(cx, id, &name, &data, time))
                        }
                        _ => {}
                    }
                    self.hand_on_logs();
                }
            }
            Msg::VergilDone { ticket, answers } => self.vergil_do(|vergil, cx| vergil.answered(cx, ticket, answers)),
            Msg::RconDone { id, generation, call, result, no_reply } => {
                if let Some(index) = self.unit(id, generation) {
                    let mut ctx = ctx!(self, now);
                    self.units[index].rcon_done(call, result, no_reply, &mut ctx);
                }
            }
            Msg::Checked { id, generation, call, result, unexpected } => {
                if let Some(index) = self.unit(id, generation) {
                    let mut ctx = ctx!(self, now);
                    self.units[index].checked(call, result, unexpected, &mut ctx);
                }
            }
            Msg::Refreshed { id, generation, status, players, state, vpn, health, latency_ms, asked } => {
                if let Some(index) = self.unit(id, generation) {
                    // What it plays, for Vergil's findings (kills go quiet in Infection- and SWAT-style modes, P17), where its
                    // game is and its own team settings, for team balance (P19: it stays out of the server's own), and its
                    // slots and its game's phase for the event rules (E9); what an event since it was asked says stays
                    if let Some(status) = status.as_ref() {
                        self.vergil_do(|vergil, cx| vergil.status_read(cx, id, status, asked));
                    }
                    // A game's frames a second, for the event rules (an empty lobby's 0 is no reading)
                    let fps = health.as_ref().and_then(watchdog::Frames::read).filter(|f| !f.idle()).and_then(|f| f.frame_rate).map(|rate| rate.round().clamp(0.0, 1000.0) as u32);
                    let mut ctx = ctx!(self, now);
                    self.units[index].refreshed(status, players.clone(), state, vpn, health, latency_ms, &mut ctx);
                    // Who's on, every 30 s: names 0.10 gives late, and a mute the server lost put back
                    if let Some(players) = players {
                        self.relay.players(id, &players);
                        self.vergil_do(|vergil, cx| vergil.players_reply(cx, id, &players, asked));
                    }
                    if let Some(fps) = fps {
                        self.vergil_do(|vergil, cx| vergil.frame_rate(cx, id, fps));
                    }
                }
            }
            Msg::StopNotSent { id, generation, why } => {
                if let Some(index) = self.unit(id, generation) {
                    let mut ctx = ctx!(self, now);
                    self.units[index].stop_not_sent(&why, &mut ctx);
                }
            }
            Msg::Ask { request, reply } => {
                if reply.is_closed() {
                    // Whoever asked has gone (given up, or killed): never acted on late, by surprise
                    let text = format!("a request nobody waits for any more is dropped: {}", request.words());
                    self.say(from::SERVICE, Level::Info, None, "log", &text);
                    return true;
                }
                if request == ipc::Request::Stop {
                    self.close(Some(reply));
                    return false;
                }
                if let ipc::Request::Update { install } = request {
                    self.updates_ask(install, reply, "over the local connection"); // answered once GitHub has
                    return true;
                }
                if let ipc::Request::Say { server, text, by } = request {
                    self.say_begin(&server, &text, &by, reply); // answered once every server has
                    return true;
                }
                if let ipc::Request::CheckIp { ip, by } = request {
                    self.check_begin(&ip, &by, checking::Asker::Local(reply)); // answered once every server has
                    return true;
                }
                if request == ipc::Request::Clearance {
                    self.clearance_begin(reply); // answered once the database's quick check is done
                    return true;
                }
                if request.waits_for_check() {
                    self.restart_begin(request, reply); // answered once each server's `dedicated check` is over
                } else {
                    let answer = self.answer(request);
                    let _ = reply.send(answer);
                }
            }
            Msg::Watch { console, after, queue } => self.watch(console, after, queue),
            Msg::Stats(exchange) => {
                let said = self.relay.exchanged(self.store.conn(), exchange);
                self.say_stats(said);
                self.hand_on_stats();
            }
            Msg::Discord(input) => self.discord_do(|bot, cx| bot.input(cx, input)),
            Msg::Firewall { program, firewall } => {
                for index in 0..self.units.len() {
                    if self.units[index].found.program.as_deref() == Some(program.as_path()) {
                        let mut ctx = ctx!(self, now.clone());
                        self.units[index].firewall(&firewall, &mut ctx);
                    }
                }
            }
            Msg::Close { reply } => {
                if let Some(closing) = &self.closing {
                    closing.now();
                }
                if let Some(trace) = &self.trace {
                    trace.begin();
                }
                self.close(reply);
                return false;
            }
            Msg::IpChecked { number, checked } => self.ip_checked(number, *checked),
            Msg::UpdatesChecked { ask, reply } => {
                let text = self.updates_checked_text(&reply);
                let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
                self.discord.updates_checked(&discord::Cx { db: self.store.conn(), clock }, ask, reply.ok, &text);
            }
        }
        self.restarts_answered();
        self.hand_on_news();
        true
    }

    // ---- the feed --------------------------------------------------------------------------------------------------

    /// What the windows watching are sent now: the snapshot, who's on and what's in force.
    fn snapshot(&mut self) -> feed::Snapshot {
        let status = self.status();
        let players = self.vergil_do(|vergil, cx| vergil.request(cx, vergil::Ask::Players { server: None }, "")).listed;
        let players = players
            .into_iter()
            .map(|l| ipc::PlayerRow { server: l.server, number: l.number, id: l.id, name: l.name, tag: l.tag, rank: l.rank, muted: l.muted, team: l.team, service_tag: l.service_tag })
            .collect();
        let in_force = feed::in_force(self.store.conn(), self.now().wall.as_second()).unwrap_or_default();
        let art = crate::art::list(self.store.conn()).unwrap_or_default();
        feed::Snapshot { status, players, in_force, art }
    }

    /// A window starts watching: the snapshot, the events it missed and its console's recent lines first.
    fn watch(&mut self, console: Option<String>, after: Option<i64>, queue: tokio::sync::mpsc::Sender<String>) {
        let console = console.and_then(|name| {
            let by_id = name.trim().parse::<i64>().ok().and_then(|id| self.units.iter().position(|unit| unit.id == id));
            by_id.or_else(|| self.targets(&name).into_iter().next().filter(|_| !means_all(&name)))
        });
        let mut first = vec![Update::Snapshot { snapshot: Box::new(self.snapshot()) }];
        // What it missed, oldest first, in updates of feed::BACKLOG each (one, empty, when it missed nothing)
        let events = feed::events_after(self.store.conn(), after).unwrap_or_default();
        if events.len() <= feed::BACKLOG {
            first.push(Update::Events { events });
        } else {
            first.extend(events.chunks(feed::BACKLOG).map(|part| Update::Events { events: part.to_vec() }));
        }
        let console = console.map(|index| {
            // Its console read up to now, and what the others watching it haven't had yet sent to them first: the
            // new window's recent lines are then all there is, and nobody is sent a line twice
            let now = self.now();
            let mut ctx = ctx!(self, now);
            self.units[index].read_console(&mut ctx);
            let id = self.units[index].id;
            let (lines, dropped) = self.units[index].take_console();
            if !lines.is_empty() || dropped > 0 {
                let update = Update::Console { server: id, lines, history: false, dropped };
                self.watchers.send(&update, |watcher| watcher.console == Some(id));
            }
            let lines = self.units[index].console_history(&self.store, feed::CONSOLE_BACKLOG);
            first.push(Update::Console { server: id, lines, history: true, dropped: 0 });
            id
        });
        self.watchers.add(Watcher { console, queue }, &first);
    }

    /// Once a tick: the events written, each watched console's new lines, and the snapshot when it changed.
    fn feed(&mut self) {
        let events = self.store.take_fresh_events();
        let watched = self.watchers.consoles();
        let consoles: Vec<(i64, Vec<crate::output::ConsoleLine>, usize)> =
            self.units.iter_mut().map(|unit| (unit.id, unit.take_console())).map(|(id, (lines, dropped))| (id, lines, dropped)).collect();
        if !self.watchers.any() {
            return;
        }
        if !events.is_empty() {
            self.watchers.send(&Update::Events { events }, |_| true);
        }
        for (server, lines, dropped) in consoles {
            if watched.contains(&server) && (!lines.is_empty() || dropped > 0) {
                let update = Update::Console { server, lines, history: false, dropped };
                self.watchers.send(&update, |watcher| watcher.console == Some(server));
            }
        }
        let snapshot = self.snapshot();
        self.watchers.snapshot(snapshot);
    }

    // ---- finding the servers ---------------------------------------------------------------------------------------

    /// Looks at the servers folder: new servers taken (at once at the start, else once their file has been left
    /// alone), changes followed, servers whose folder has gone forgotten once they stop.
    pub fn discover(&mut self, first: bool) {
        let known: HashMap<String, PathBuf> =
            self.units.iter().map(|unit| (unit.found.name.to_lowercase(), unit.found.folder.clone())).collect();
        let scan = folders::scan(&self.servers_folder, &self.overrides, &known);
        let mut texts: Vec<String> = scan.problems.iter().map(|problem| problem.text.clone()).collect();
        let mut seen: HashSet<i64> = HashSet::new();
        let now_seconds = self.now().wall.as_second();
        for found in &scan.servers {
            let same = self.units.iter().position(|unit| {
                same_place(&unit.found.folder, &found.folder)
                    && unit.found.slug == found.slug
                    && unit.found.name == found.name
                    && unit.found.stats_key == found.stats_key
            });
            if let Some(index) = same {
                seen.insert(self.units[index].id);
                if self.units[index].found != *found {
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    self.units[index].reconfigure(found.clone(), &mut ctx);
                }
                continue;
            }
            match identity::identify(self.store.conn(), found, &scan.servers, now_seconds) {
                Ok(Known::Server(id)) => {
                    seen.insert(id);
                    if let Some(index) = self.units.iter().position(|unit| unit.id == id) {
                        self.refound(index, found.clone());
                    } else if first || self.left_alone(found) {
                        self.settling.forget(&found.config_path());
                        if !first {
                            let text = format!("new server folder: {}", found.folder.display());
                            self.say(from::FLEET, Level::Info, Some((id, &found.name)), "log", &text);
                        }
                        self.add(id, found.clone());
                    }
                }
                Ok(Known::Held(why)) => texts.push(format!("{}: {why}", found.name)),
                Err(error) => texts.push(format!("{}: couldn't look it up in the database ({error})", found.name)),
            }
        }
        for text in &texts {
            if !self.problems.contains(text) {
                self.say(from::FLEET, Level::Error, None, "log", &format!("Server folders: {text}"));
            }
        }
        self.problems = texts;
        // Gone: a folder that can't be read for now isn't gone; its servers are kept as they were, and so are all of them
        // while the servers folder itself isn't there. One seen again is no longer to be forgotten (audit 2026-12-07,
        // B7: it was forgotten at its next stop, its folder there)
        let unreadable = &scan.unreadable;
        let all_unreadable = unreadable.iter().any(|folder| same_place(folder, &self.servers_folder));
        for index in 0..self.units.len() {
            let unit = &self.units[index];
            if seen.contains(&unit.id) {
                if unit.forget_when_stopped {
                    let (id, name, folder) = (unit.id, unit.found.name.clone(), unit.found.folder.clone());
                    self.units[index].forget_when_stopped = false;
                    let text = format!("its server folder is back ({}): it's no longer to be forgotten", folder.display());
                    self.say(from::FLEET, Level::Info, Some((id, &name)), "log", &text);
                }
                continue;
            }
            if all_unreadable || unreadable.iter().any(|folder| same_place(folder, &unit.found.folder)) {
                continue;
            }
            if !unit.forget_when_stopped && !not_running(unit) {
                let (id, name, folder) = (unit.id, unit.found.name.clone(), unit.found.folder.clone());
                self.units[index].forget_when_stopped = true;
                let text = format!(
                    "its server folder is gone ({}), but it's still running; it's forgotten once it stops",
                    folder.display()
                );
                self.say(from::FLEET, Level::Warning, Some((id, &name)), "log", &text);
            } else {
                self.units[index].forget_when_stopped = true;
            }
        }
        self.forget_stopped();
        self.settling.tidy();
    }

    /// A new server's `dedicated.toml` has been left alone for [`NEW_FOLDER_SETTLE`] ([`NewFolders`]); said once
    /// while it waits.
    fn left_alone(&mut self, found: &Found) -> bool {
        let path = found.config_path();
        let modified = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
        match self.settling.look(&path, modified, Instant::now(), SystemTime::now()) {
            Settled::Take => true,
            Settled::Wait { first } => {
                if first {
                    let text = format!(
                        "new server folder: {}; picked up once its {} has been left alone for a minute",
                        found.folder.display(),
                        found.config_file
                    );
                    self.say(from::FLEET, Level::Info, None, "log", &text);
                }
                false
            }
        }
    }

    /// A known server found again under a new name, slug, folder or key.
    fn refound(&mut self, index: usize, found: Found) {
        let unit = &self.units[index];
        let (id, old) = (unit.id, unit.found.clone());
        if old.name != found.name || !same_place(&old.folder, &found.folder) || old.has_console != found.has_console {
            // Its files are elsewhere now: its readers and its console client start afresh with them. A process of
            // its own keeps running and is picked up again (by its number and start time, X3)
            let text = if old.name != found.name {
                format!("renamed from {} in its {}: it's still the same server (its stats key)", old.name, found.config_file)
            } else {
                format!("its folder is now {}", found.folder.display())
            };
            self.say(from::FLEET, Level::Info, Some((id, &found.name)), "log", &text);
            let now = self.now();
            let mut ctx = ctx!(self, now);
            let mut unit = self.units.remove(index);
            unit.close(&mut ctx);
            self.add_at(index, id, found);
            return;
        }
        let now = self.now();
        let mut ctx = ctx!(self, now);
        self.units[index].reconfigure(found, &mut ctx);
    }

    fn add(&mut self, id: i64, found: Found) {
        let at = self.units.len();
        self.add_at(at, id, found);
    }

    /// A unit for server `id`: its record, its last hour's restarts, and its process from before, if that same
    /// process still runs (X3: by its number and its birth). A row with no birth (from before schema 12, or the
    /// Python version's, a takeover's) is picked up by its start time this once, and its birth written in.
    fn add_at(&mut self, at: usize, id: i64, found: Found) {
        let now = self.now();
        let own = ServerSettings::from_rows(&self.store.settings(&server_scope(id)));
        let record = self.store.state(id).unwrap_or_default();
        let restarts = self.store.restarts(id, now.wall.as_second() - 3600);
        let console = ConsoleLog::new(self.data.console_log(id));
        let mut process = None;
        let mut server = None;
        if let Some(row) = self.store.process(id) {
            match self.backend.pick_up(row, console.clone(), found.program.clone()) {
                Some(picked) => {
                    if let (None, Some(birth)) = (row.birth, picked.process().birth) {
                        self.store.set_birth(id, birth);
                        let text = format!("picked up process {} by its start time (a record from before): known by its birth from now on ({birth})", row.pid);
                        self.say(from::SUPERINTENDENT, Level::Debug, Some((id, &found.name)), "log", &text);
                    }
                    process = Some(picked.process());
                    server = Some(picked);
                }
                None => {
                    self.store.set_process(id, None, now.wall.as_second());
                    let text = format!("its process from before (process {}) isn't running any more", row.pid);
                    self.say(from::SUPERINTENDENT, Level::Info, Some((id, &found.name)), "log", &text);
                }
            }
        }
        self.generation += 1;
        let kept = Kept { record, restarts, process };
        let generation = self.generation;
        // Vergil looks after it too: its own mode (on, dry run, off), its file for the voice toggles
        let mode = vergil::server_mode(&self.store.settings(&server_scope(id)));
        self.vergil.server_added(id, &found.name, mode);
        self.vergil.set_team_balance(id, own.team_balance);
        self.voice.set(id, found.config_path(), &found.name);
        let mut ctx = ctx!(self, now);
        let unit = Unit::new(id, generation, found, own, kept, server, console, &mut ctx);
        self.units.insert(at.min(self.units.len()), unit);
    }

    /// Servers whose folder has gone, forgotten once they've stopped ([`not_running`]).
    fn forget_stopped(&mut self) {
        let mut index = 0;
        while index < self.units.len() {
            let unit = &self.units[index];
            if unit.forget_when_stopped && not_running(unit) {
                let (id, name, folder) = (unit.id, unit.found.name.clone(), unit.found.folder.clone());
                let now = self.now();
                let seconds = now.wall.as_second();
                let mut ctx = ctx!(self, now);
                let mut unit = self.units.remove(index);
                unit.close(&mut ctx);
                unit.remove_console();
                self.vergil.server_gone(id);
                self.voice.forget(id);
                self.relay.forget(id);
                self.warnings.forget(self.store.conn(), id);
                let _ = identity::gone(self.store.conn(), id, seconds);
                let text = format!("its server folder is gone ({}); forgetting it", folder.display());
                self.say(from::FLEET, Level::Info, Some((id, &name)), "log", &text);
                continue;
            }
            index += 1;
        }
    }

    // ---- Vergil ----------------------------------------------------------------------------------------------------

    /// One of Vergil's inputs, with the database, both clocks and the servers' files, then its effects carried out.
    fn vergil_do<T>(&mut self, f: impl FnOnce(&mut Vergil, &Cx<'_>) -> T) -> T {
        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
        let result = {
            let cx = Cx { book: Book::new(self.store.conn()), clock, files: &self.voice };
            f(&mut self.vergil, &cx)
        };
        self.vergil_effects();
        result
    }

    /// The stats' lines (the Superintendent's), each with its server's name.
    fn say_stats(&mut self, said: Vec<crate::relay::Said>) {
        for (level, server, kind, text) in said {
            let name = server.and_then(|id| self.units.iter().find(|unit| unit.id == id)).map(|unit| unit.found.name.clone());
            let server = server.zip(name);
            self.say(crate::relay::FROM, level, server.as_ref().map(|(id, name)| (*id, name.as_str())), kind, &text);
        }
    }

    /// What each server's log said that Vergil needs, handed on.
    fn hand_on_logs(&mut self) {
        let heard: Vec<(i64, ForVergil)> =
            self.units.iter_mut().flat_map(|unit| unit.take_for_vergil().into_iter().map(|f| (unit.id, f)).collect::<Vec<_>>()).collect();
        for (id, said) in heard {
            match said {
                ForVergil::Named => self.vergil_do(|vergil, _| vergil.named_soon(id)),
                ForVergil::VoteRefused { caller, reason } => self.vergil_do(|vergil, cx| vergil.vote_refused(cx, id, &caller, &reason)),
            }
        }
    }

    /// Vergil's effects: its jobs into each server's outbox, its restarts asked of the Superintendent, its lines said
    /// (part VRGL).
    fn vergil_effects(&mut self) {
        for _ in 0..16 {
            let effects = self.vergil.take_effects();
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                match effect {
                    vergil::Effect::Send(job) => match self.units.iter_mut().find(|unit| unit.id == job.server) {
                        Some(unit) => unit.vergil_send(job, &self.tx),
                        None => {
                            let answers = job.lines.iter().map(|_| vergil::Answer::NotSent("no such server".into())).collect();
                            let _ = self.tx.send(Msg::VergilDone { ticket: job.ticket, answers });
                        }
                    },
                    vergil::Effect::Restart(ask) => self.vergil_restart(ask),
                    vergil::Effect::CallOffRestart { server, by, caller } => self.vergil_call_off(server, &by, caller),
                    vergil::Effect::KeepTeam { player, keep, by, caller } => self.vergil_keep_team(&player, keep, &by, caller),
                    // The bot's own commands typed in game (`!calladmin`, `!report`…), offered once the bot runs. A
                    // call for staff is also a line of its own kind, `call`, which the window raises an alert for
                    vergil::Effect::Bot(ask) => {
                        if ask.word == "calladmin" {
                            let name = self.units.iter().find(|u| u.id == ask.server).map(|u| u.found.name.clone()).unwrap_or_default();
                            let why = if ask.rest.trim().is_empty() { String::new() } else { format!(": {}", ask.rest.trim()) };
                            let text = format!("{} called for staff{why}", vergil::tag::tag(&ask.name, &ask.id, &format!("#{}", ask.number), &name, false));
                            self.say(from::VERGIL, Level::Warning, Some((ask.server, name.as_str())), "call", &text);
                        }
                        self.discord_do(|bot, cx| bot.in_game(cx, ask));
                    }
                    // A program without server roles needs updating (D22): its warning raised, or cleared
                    vergil::Effect::Roles { server, has } => {
                        if let Some(index) = self.units.iter().position(|unit| unit.id == server) {
                            let now = self.now();
                            let mut ctx = ctx!(self, now);
                            self.units[index].roles(has, &mut ctx);
                        }
                    }
                    vergil::Effect::Said { ticket, ok, why } => self.said_on(ticket, ok, &why),
                    // An event rule's post (E9): into the bot's outbox, never a webhook; how that went goes back to its run
                    vergil::Effect::Post { run, step, channel, template, values, .. } => {
                        let result = self.discord_do(|bot, cx| bot.rule_post(cx, &channel, &template, &values));
                        self.vergil_do(|vergil, cx| vergil.rule_posted(cx, run, step, result));
                    }
                    // An event rule's direct message to a linked player (E9's tier B): the bot's own, as a post is
                    vergil::Effect::Dm { run, step, member, template, values, .. } => {
                        let result = self.discord_do(|bot, cx| bot.rule_dm(cx, &member, &template, &values));
                        self.vergil_do(|vergil, cx| vergil.rule_posted(cx, run, step, result));
                    }
                    vergil::Effect::Log { level, server, kind, text } => {
                        let level = match level {
                            vergil::Level::Debug => Level::Debug,
                            vergil::Level::Info => Level::Info,
                            vergil::Level::Warning => Level::Warning,
                            vergil::Level::Error => Level::Error,
                        };
                        let name = server.and_then(|id| self.units.iter().find(|u| u.id == id)).map(|u| u.found.name.clone());
                        let server = server.zip(name);
                        self.say(from::VERGIL, level, server.as_ref().map(|(id, name)| (*id, name.as_str())), kind, &text);
                    }
                }
            }
        }
    }

    // ---- the Discord bot ---------------------------------------------------------------------------------------------

    /// One of the bot's inputs, with the database and both clocks, then its effects carried out.
    fn discord_do<T>(&mut self, f: impl FnOnce(&mut discord::Bot, &discord::Cx<'_>) -> T) -> T {
        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
        let result = f(&mut self.discord, &discord::Cx { db: self.store.conn(), clock });
        self.discord_effects();
        result
    }

    /// The bot's effects: Discord's to the runner, a command run as a member through Vergil (the ledger sees it), a
    /// line told in game, its lines said (part HRGK).
    fn discord_effects(&mut self) {
        for _ in 0..16 {
            let effects = self.discord.take_effects();
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                if self.discord_io.carry_out(&effect, self.discord.token()) {
                    continue;
                }
                match effect {
                    discord::Effect::Vergil { ask, member, word, rest, .. } if word == "checkip" => {
                        // An address checked (P13, C6): Vergil's rank check, then every server asked; answered later
                        match self.vergil_do(|vergil, cx| vergil.may_use(cx, &member, &word)) {
                            Ok(()) => self.check_begin(&rest, &member.name, checking::Asker::Discord(ask)),
                            Err(why) => {
                                let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
                                let reply = vergil::LocalReply { ok: false, message: why, listed: Vec::new() };
                                self.discord.answered(&discord::Cx { db: self.store.conn(), clock }, ask, reply);
                            }
                        }
                    }
                    discord::Effect::Vergil { ask, member, word, rest, kind } => {
                        let reply = self.vergil_do(|vergil, cx| vergil.discord_mute(cx, &member, &word, &rest, kind));
                        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
                        self.discord.answered(&discord::Cx { db: self.store.conn(), clock }, ask, reply);
                    }
                    discord::Effect::Tell { server, player, text } => {
                        self.vergil.tell_player(server, &player, &text);
                        self.vergil_effects();
                    }
                    discord::Effect::BotCommands(commands) => self.vergil.set_bot_commands(commands),
                    discord::Effect::AppealNote(note) => self.vergil.set_appeal_note(note),
                    discord::Effect::Team { server, player, team } => {
                        self.vergil.move_to_team(server, &player, &team);
                        self.vergil_effects();
                    }
                    discord::Effect::Power { ask, server, action, by, reason } => {
                        let (ok, message) = self.power(server, &action, &by, &reason);
                        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
                        self.discord.power_answered(&discord::Cx { db: self.store.conn(), clock }, ask, ok, &message);
                    }
                    discord::Effect::CheckUpdates { ask } => self.check_updates_for_discord(ask),
                    discord::Effect::ReloadVergil => self.vergil_do(|vergil, cx| vergil.reload(cx)),
                    // An event rules editor in Discord (P20): Vergil checks the rank again and carries it out
                    discord::Effect::Rules { ask, by, edit } => {
                        let channels = self.discord.postable_channels();
                        let answer = self.vergil_do(|vergil, cx| vergil.rule_edit(cx, edit, &by, &channels));
                        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
                        self.discord.rules_answered(&discord::Cx { db: self.store.conn(), clock }, ask, answer);
                    }
                    discord::Effect::Log { level, text } => {
                        let level = match level {
                            discord::Level::Debug => Level::Debug,
                            discord::Level::Info => Level::Info,
                            discord::Level::Warning => Level::Warning,
                            discord::Level::Error => Level::Error,
                        };
                        self.say(from::DISCORD, level, None, "log", &text);
                    }
                    // The runner's own (above)
                    discord::Effect::Http { .. } | discord::Effect::Connect { .. } | discord::Effect::Disconnect | discord::Effect::Presence(_) => {}
                }
            }
        }
    }

    /// A server started, stopped, restarted or its countdown called off, as a member asked from Discord: the
    /// Superintendent's own request, as a person's, with its countdown for the players.
    fn power(&mut self, server: i64, action: &str, by: &str, reason: &str) -> (bool, String) {
        let Some(index) = self.units.iter().position(|unit| unit.id == server) else { return (false, "that server isn't here any more".into()) };
        let request = match action {
            "start" => Request::Start,
            "stop" => Request::Stop { immediate: false, reason: reason.to_string(), manual: true, by: by.to_string() },
            "restart" => Request::Restart(Restart { reason: reason.to_string(), manual: true, by: by.to_string(), ..Restart::default() }),
            "cancel" => Request::Cancel,
            _ => return (false, format!("{action} isn't something a server does")),
        };
        let now = self.now();
        let mut ctx = ctx!(self, now);
        let answer = self.units[index].ask(request, &mut ctx);
        let text = format!("{action} {} asked from Discord by {by}: {}", self.units[index].found.name, answer.message);
        let name = self.units[index].found.name.clone();
        self.say(from::DISCORD, Level::Info, Some((server, name.as_str())), "request", &text);
        (answer.ok, answer.message)
    }

    /// Each server's news (its Superintendent's, its watchdog's), handed to the bot.
    fn hand_on_news(&mut self) {
        let news: Vec<(i64, &'static str, serde_json::Value)> =
            self.units.iter_mut().flat_map(|unit| unit.take_for_discord().into_iter().map(|(name, data)| (unit.id, name, data)).collect::<Vec<_>>()).collect();
        for (server, name, data) in news {
            self.discord_do(|bot, cx| bot.happened(cx, discord::Happened::Server { server, name: name.to_owned(), data }));
        }
    }

    /// Every server as the bot shows it: how it stands, and who's on as Vergil knows them (with their names).
    fn discord_roster(&mut self) {
        let now = self.now();
        let servers = self.vergil.servers();
        let roster = self
            .units
            .iter()
            .map(|unit| {
                let seen = servers.get(&unit.id);
                let on = seen
                    .map(|s| s.players.values().map(|p| discord::OnNow { number: p.number, id: p.id.clone(), name: p.name.clone(), muted: p.muted, team: p.team.clone().unwrap_or_default().to_lowercase() }).collect())
                    .unwrap_or_default();
                // Whether its file has the vote gate on, as Vergil last read it (the rules editor says when it hasn't)
                discord::ServerNow { gate: self.vergil.vote_gate(unit.id), ..unit.for_the_board(&now, on, seen.is_some_and(|s| s.connected)) }
            })
            .collect();
        self.discord.roster(roster);
    }

    /// `!restartserver`: the Superintendent's restart, as a person's (never one of the automatic ones).
    fn vergil_restart(&mut self, ask: vergil::RestartAsk) {
        let Some(index) = self.units.iter().position(|unit| unit.id == ask.server) else { return };
        let when = if ask.when_empty {
            superintendent::When::WhenEmpty
        } else if ask.after_game {
            superintendent::When::AfterGame
        } else {
            superintendent::When::Now
        };
        let request = Request::Restart(Restart {
            when,
            reason: ask.reason.clone(),
            manual: true,
            by: ask.by.clone(),
            countdown: ask.countdown,
            ..Restart::default()
        });
        let now = self.now();
        let mut ctx = ctx!(self, now);
        let answer = self.units[index].ask(request, &mut ctx);
        if answer.ok {
            return;
        }
        match ask.caller {
            Some((server, player)) => {
                let text = format!("Couldn't restart: {}", answer.message);
                self.vergil.tell_player(server, &player, &text);
                self.vergil_effects();
            }
            // An event rule's restart (E9's tier C): said in the log
            None => {
                let name = self.units[index].found.name.clone();
                let text = format!("{} asked to restart it, and couldn't: {}", ask.by, answer.message);
                self.say(from::VERGIL, Level::Warning, Some((ask.server, name.as_str())), "rule", &text);
            }
        }
    }

    /// `!cancelrestart` (C4): the server's countdown or its restart planned after the game called off, as the window's
    /// Cancel does; how it went told to whoever typed it.
    fn vergil_call_off(&mut self, server: i64, by: &str, caller: Option<(i64, String)>) {
        let Some(index) = self.units.iter().position(|unit| unit.id == server) else { return };
        let now = self.now();
        let mut ctx = ctx!(self, now);
        let answer = self.units[index].ask(Request::Cancel, &mut ctx);
        let name = self.units[index].found.name.clone();
        let text = format!("{by} asked to call off its restart: {}", answer.message);
        self.say(from::VERGIL, Level::Info, Some((server, name.as_str())), "request", &text);
        if let Some((at, player)) = caller {
            let told = if answer.ok { format!("{name}'s restart is called off.") } else { format!("Nothing called off on {name}: {}.", answer.message) };
            self.vergil.tell_player(at, &player, &told);
            self.vergil_effects();
        }
    }

    /// `!keepteam` (in game, or Discord's `/keepteam`): the player put on team balance's keep list or taken off it, the
    /// same list and the same write as a player card's switch ([`Fleet::balance_keep`]); said in the log, and told to
    /// whoever typed it in game if it couldn't be written (decided 22 December 2026).
    fn vergil_keep_team(&mut self, player: &str, keep: bool, by: &str, caller: Option<(i64, String)>) {
        match self.balance_keep(player, keep) {
            Ok(said) => self.say(from::VERGIL, Level::Info, None, "request", &format!("{by}'s !keepteam: {said}")),
            Err(why) => {
                self.say(from::VERGIL, Level::Warning, None, "request", &format!("{by}'s !keepteam couldn't change the keep list: {why}"));
                if let Some((at, id)) = caller {
                    self.vergil.tell_player(at, &id, &format!("Couldn't change the keep list: {why}"));
                    self.vergil_effects();
                }
            }
        }
    }

    /// One request of Vergil's from outside a game (`what`: the request in plain words, for the log).
    fn vergil_ask(&mut self, ask: vergil::Ask, by: &str, what: &str) -> Reply {
        let reply = self.vergil_do(|vergil, cx| vergil.request(cx, ask, by));
        let text = format!("asked over the local connection: {what}: {}", reply.message.lines().next().unwrap_or(""));
        self.say(from::SERVICE, Level::Info, None, "request", &text);
        let players = reply
            .listed
            .into_iter()
            .map(|l| ipc::PlayerRow { server: l.server, number: l.number, id: l.id, name: l.name, tag: l.tag, rank: l.rank, muted: l.muted, team: l.team, service_tag: l.service_tag })
            .collect();
        Reply { ok: reply.ok, message: reply.message, players, ..Reply::default() }
    }

    // ---- requests --------------------------------------------------------------------------------------------------

    /// The servers a name means ([`find`]).
    pub fn targets(&self, name: &str) -> Vec<usize> {
        let entries: Vec<(&str, &str, &std::path::Path)> = self
            .units
            .iter()
            .map(|unit| (unit.found.name.as_str(), unit.found.slug.as_str(), unit.found.folder.as_path()))
            .collect();
        find(&entries, name)
    }

    /// The start-up check's facts (L2, P41), answered once the database's quick check is done: on a thread of its own
    /// with a connection of its own, so the loop never waits on it.
    fn clearance_begin(&mut self, reply: tokio::sync::oneshot::Sender<Reply>) {
        let view = self.discord_do(|bot, cx| bot.view(cx));
        let bot = crate::clearance::Bot {
            on: view.mode == "bot",
            phase: view.phase,
            online: view.online,
            guild: view.guild,
            token: view.has_token,
            refused: view.blocked.len(),
            problems: view.problems.len(),
        };
        let schema: String = self.store.conn().query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0)).unwrap_or_default();
        let facts = crate::clearance::Facts { version: VERSION.into(), up: self.started.elapsed().as_secs(), schema, database: String::new(), checked_ms: 0, bot };
        let database = self.data.database();
        let check = move || {
            let began = Instant::now();
            let found = crate::clearance::quick_check(&database);
            let facts = crate::clearance::Facts { database: found, checked_ms: began.elapsed().as_millis() as u64, ..facts };
            let message = format!("the database's quick check: {} ({} ms)", facts.database, facts.checked_ms);
            let _ = reply.send(Reply { ok: true, message, clearance: Some(facts), ..Reply::default() });
        };
        if let Err(error) = std::thread::Builder::new().name("huragok-clearance".into()).spawn(check) {
            self.say(from::SERVICE, Level::Warning, None, "log", &format!("the start-up check couldn't be answered ({error})"));
        }
    }

    /// The answer to one request.
    pub fn answer(&mut self, request: ipc::Request) -> Reply {
        let words = request.words();
        match request {
            ipc::Request::Status => {
                let status = self.status();
                Reply { ok: true, message: status.mood.clone(), status: Some(status), ..Reply::default() }
            }
            ipc::Request::Stop => Reply::no("closing is done by the service itself"),
            ipc::Request::Watch { .. } => Reply::no("watching needs a connection of its own"),
            ipc::Request::Find { text } => {
                let on_now = self.snapshot().players;
                match feed::find(self.store.conn(), &text, &on_now) {
                    Ok(seen) => Reply { ok: true, message: format!("{} found", seen.len()), seen, ..Reply::default() },
                    Err(error) => Reply::no(format!("couldn't read the players ({error})")),
                }
            }
            ipc::Request::Moderation => match feed::moderation(self.store.conn(), self.now().wall.as_second()) {
                Ok(moderation) => Reply { ok: true, moderation: Some(moderation), ..Reply::default() },
                Err(error) => Reply::no(format!("couldn't read the moderation lists ({error})")),
            },
            ipc::Request::Discord => {
                let view = self.discord_do(|bot, cx| bot.view(cx));
                Reply { ok: true, message: view.phase.clone(), discord: Some(view), ..Reply::default() }
            }
            ipc::Request::DiscordClaim => {
                // The code goes back to whoever asked, and nowhere else (never a log line)
                let code = self.discord_do(|bot, cx| bot.new_claim_code(cx));
                self.say(from::SERVICE, Level::Info, None, "request", "a claim code for the Discord bot was made over the local connection (good for 15 minutes)");
                let minutes = discord::interactions::CLAIM_SECONDS / 60;
                Reply::yes(format!("In your Discord, type: /huragok claim code:{code}\nIt works once, for {minutes} minutes; whoever types it becomes the bot's faculty."))
            }
            ipc::Request::DiscordToken { token } => {
                // Kept as the secret and read again at once; never said back, never in a line
                let answer = self.discord_do(|bot, cx| bot.set_token(cx, &token.0));
                let (ok, message) = match answer {
                    Ok(message) => (true, message),
                    Err(message) => (false, message),
                };
                self.say(from::SERVICE, if ok { Level::Info } else { Level::Warning }, None, "request", &format!("{words} over the local connection: {message}"));
                Reply { ok, message, ..Reply::default() }
            }
            ipc::Request::DiscordSwitch { on } => {
                let message = self.discord_do(|bot, cx| bot.switch(cx, on));
                self.say(from::SERVICE, Level::Info, None, "request", &format!("{words} over the local connection: {message}"));
                Reply::yes(message)
            }
            ipc::Request::Dismiss { server, warning } => {
                let Some(index) = self.only_one(&server) else { return Reply::no(format!("no one server called '{server}'")) };
                let (id, name) = (self.units[index].id, self.units[index].found.name.clone());
                let now = self.now().wall.as_second();
                if !self.warnings.dismiss(self.store.conn(), id, warning.trim(), now) {
                    return Reply::no(format!("{name} has no warning {} now (`huragok check {name}` lists them)", warning.trim()));
                }
                let text = format!("{words} over the local connection: hidden until what it's about changes, or it clears");
                self.say(from::WARNINGS, Level::Info, Some((id, &name)), "request", &text);
                Reply::yes(format!("{name}: {} dismissed", warning.trim()))
            }
            ipc::Request::Undismiss { server } => {
                let Some(index) = self.only_one(&server) else { return Reply::no(format!("no one server called '{server}'")) };
                let (id, name) = (self.units[index].id, self.units[index].found.name.clone());
                let shown = self.warnings.undismiss(self.store.conn(), id);
                self.say(from::WARNINGS, Level::Info, Some((id, &name)), "request", &format!("{words} over the local connection: {shown}"));
                Reply::yes(format!("{name}: {shown} warning(s) shown again"))
            }
            ipc::Request::Raise => {
                let watching = self.watchers.len();
                self.watchers.send(&Update::Raise, |_| true);
                if watching > 0 { Reply::yes("the window already open comes forward") } else { Reply::no("no window is open") }
            }
            ipc::Request::Players { server } => {
                let server = (!means_all(&server)).then_some(server);
                self.vergil_ask(vergil::Ask::Players { server }, "", &words)
            }
            ipc::Request::Moderate { what, player, time, reason, by, kind, shadow } => {
                let kind = if kind.trim().is_empty() {
                    vergil::MuteKind::All
                } else {
                    match vergil::MuteKind::parse(&kind) {
                        Some(kind) => kind,
                        None => return Reply::no(format!("'{}' isn't what a mute silences: voice, text or all.", kind.trim())),
                    }
                };
                let how = vergil::MuteHow { kind, shadow };
                self.vergil_ask(vergil::Ask::Act { verb: what, player, time, reason, how }, &by, &words)
            }
            ipc::Request::Strikes { player, clear: false, .. } => self.vergil_ask(vergil::Ask::Strikes { player }, "", &words),
            ipc::Request::Strikes { player, clear: true, rule, reason } => {
                self.vergil_ask(vergil::Ask::ClearStrikes { player, rule, reason }, "", &words)
            }
            ipc::Request::RuleSave { id, name, words: list, steps, match_names } => {
                self.vergil_ask(vergil::Ask::RuleSave { id, name, words: list, steps, match_names }, "", &words)
            }
            ipc::Request::RuleRetire { rule } => self.vergil_ask(vergil::Ask::RuleRetire { rule }, "", &words),
            ipc::Request::RuleMove { rule, up } => self.vergil_ask(vergil::Ask::RuleMove { rule, up }, "", &words),
            ipc::Request::NameBan { name, note } => self.vergil_ask(vergil::Ask::NameBan { name, note }, "", &words),
            ipc::Request::NameLift { name, id } => self.vergil_ask(vergil::Ask::NameLift { name, id }, "", &words),
            ipc::Request::EventRule { edit } => {
                // The host's (D24): every request, no rank asked; the channels the bot can post in name its posts
                let changes = edit.changes();
                let channels = self.discord.postable_channels();
                let answer = self.vergil_do(|vergil, cx| vergil.rule_edit(cx, edit, &vergil::RuleBy::host(), &channels));
                if changes {
                    let text = format!("asked over the local connection: {words}: {}", answer.message);
                    self.say(from::SERVICE, Level::Info, None, "request", &text);
                }
                Reply { ok: answer.ok, message: answer.message.clone(), event_rules: Some(answer), ..Reply::default() }
            }
            ipc::Request::Team { player, team, by } => self.vergil_ask(vergil::Ask::Team { player, team }, &by, &words),
            ipc::Request::Shuffle { server, by } => match self.only_one(&server) {
                Some(index) => {
                    let server = self.units[index].id;
                    self.vergil_ask(vergil::Ask::Shuffle { server }, &by, &words)
                }
                None => Reply::no(format!("There's no one server called '{}'.", server.trim())),
            },
            ipc::Request::Balance { server, by } => match self.only_one(&server) {
                Some(index) => {
                    let server = self.units[index].id;
                    self.vergil_ask(vergil::Ask::Balance { server }, &by, &words)
                }
                None => Reply::no(format!("There's no one server called '{}'.", server.trim())),
            },
            ipc::Request::Commands => {
                let rows = self.vergil_do(|vergil, cx| vergil.command_table(cx));
                let commands = rows
                    .into_iter()
                    .map(|row| ipc::CommandRow {
                        name: row.name,
                        usage: row.usage,
                        help: row.help,
                        default: vergil::rank::Needs::Rank(row.default).word().to_owned(),
                        rank: row.needs.word().to_owned(),
                        changed: row.changed,
                        later: row.later,
                        bot: row.bot,
                    })
                    .collect();
                Reply { ok: true, commands, ..Reply::default() }
            }
            ipc::Request::CommandRank { command, rank } => self.vergil_ask(vergil::Ask::CommandRank { command, rank }, "", &words),
            ipc::Request::Rank { player, rank, sure } => self.vergil_ask(vergil::Ask::Rank { player, rank, sure }, "", &words),
            ipc::Request::Player { player } => {
                let now = self.now().wall.as_second();
                let player = match self.one_player(&player) {
                    Ok(id) => id,
                    Err(why) => return Reply::no(why),
                };
                match feed::player_card(self.store.conn(), &player, now) {
                    Ok(Some(mut card)) => {
                        card.flag_words = self.discord_do(|bot, _| bot.flag_words());
                        Reply { ok: true, player: Some(card), ..Reply::default() }
                    }
                    Ok(None) => Reply::no("Huragok has never seen that player."),
                    Err(error) => Reply::no(format!("Couldn't read the player ({error}).")),
                }
            }
            ipc::Request::Note { player, text } => {
                let result = self.one_player(&player).and_then(|id| self.discord_do(|bot, cx| bot.host_note(cx, &id, &text)));
                self.edited(&words, result)
            }
            ipc::Request::NoteRemove { id } => {
                let result = self.discord_do(|bot, cx| bot.host_unnote(cx, id));
                self.edited(&words, result)
            }
            ipc::Request::Flag { player, flag, why, clear } => {
                let result = self.one_player(&player).and_then(|id| {
                    self.discord_do(|bot, cx| if clear { bot.host_unflag(cx, &id, &flag) } else { bot.host_flag(cx, &id, &flag, &why) })
                });
                self.edited(&words, result)
            }
            ipc::Request::Settings => {
                let settings = feed::setting_rows(&self.store.settings(HURAGOK));
                Reply { ok: true, settings, ..Reply::default() }
            }
            ipc::Request::Setting { key, value } => {
                let result = self.set_setting(&key, value.as_deref());
                self.edited(&words, result)
            }
            ipc::Request::BalanceKeep { player, keep } => {
                let result = self.one_player(&player).and_then(|id| self.balance_keep(&id, keep));
                self.edited(&words, result)
            }
            ipc::Request::Boot { played } => {
                let conn = self.store.conn();
                if played {
                    // The first time is kept: a skipped first boot still counts (01 §1)
                    let now = self.now().wall.as_second().to_string();
                    let _ = conn.execute("INSERT INTO meta (key, value) VALUES ('boot_played', ?1) ON CONFLICT (key) DO NOTHING", [now]);
                }
                let played: Option<i64> = conn
                    .query_row("SELECT value FROM meta WHERE key = 'boot_played'", [], |row| row.get::<_, String>(0))
                    .ok()
                    .and_then(|value| value.parse().ok());
                let view = crate::clearance::BootView { mode: self.settings.window_boot.word().into(), played };
                Reply { ok: true, message: format!("the window's boot: {}", view.plays().word()), boot: Some(view), ..Reply::default() }
            }
            ipc::Request::Clearance => Reply::no("The start-up check is asked over the local connection."),
            ipc::Request::Art => match crate::art::list(self.store.conn()) {
                Ok(art) => Reply { ok: true, message: format!("{} kept", art.len()), art, ..Reply::default() },
                Err(error) => Reply::no(format!("couldn't read the art kept ({error})")),
            },
            ipc::Request::ArtGet { slot } => match crate::art::get(self.store.conn(), &slot) {
                Ok(Some(file)) => Reply { ok: true, art_file: Some(file), ..Reply::default() },
                Ok(None) => Reply::no(format!("Nothing is kept in {}: Huragok's own is used.", slot.trim())),
                Err(error) => Reply::no(format!("couldn't read it ({error})")),
            },
            ipc::Request::ArtLoad { slot, file } => {
                let now = self.now().wall.as_second();
                let result = crate::art::load(self.store.conn(), &slot, std::path::Path::new(file.trim()), now)
                    .map(|row| format!("{} ({} KB) is kept in {}, in place of Huragok's own.", row.name, (row.size + 1023) / 1024, row.slot));
                self.edited(&words, result)
            }
            ipc::Request::ArtRemove { slot } => {
                let result = match crate::art::remove(self.store.conn(), &slot) {
                    Ok(true) => Ok(format!("{} is Huragok's own again.", slot.trim())),
                    Ok(false) => Err(format!("Nothing was kept in {}: it's Huragok's own already.", slot.trim())),
                    Err(error) => Err(format!("couldn't take it off ({error})")),
                };
                self.edited(&words, result)
            }
            ipc::Request::ServerSetting { server, key, value } => {
                let result = self.set_server_setting(&server, &key, value.as_deref());
                self.edited(&words, result)
            }
            ipc::Request::DiscordFeed { server, channel } => {
                let result = match self.only_one(&server) {
                    Some(index) => {
                        let (id, name) = (self.units[index].id, self.units[index].found.name.clone());
                        self.discord_do(|bot, cx| bot.host_feed(cx, id, &name, &channel))
                    }
                    None => Err(format!("There's no one server called '{}'.", server.trim())),
                };
                self.edited(&words, result)
            }
            ipc::Request::DiscordChannel { key, channel } => {
                let result = self.discord_do(|bot, cx| bot.host_channel(cx, &key, &channel));
                self.edited(&words, result)
            }
            ipc::Request::DiscordKind { kind, channel } => {
                let result = self.discord_do(|bot, cx| bot.host_kind_channel(cx, &kind, &channel));
                self.edited(&words, result)
            }
            ipc::Request::Export { parts, secrets, to } => self.export(&parts, &secrets, &to, &words),
            ipc::Request::Import { file, check, sure, parts, discord_anyway } => {
                let mut consent = crate::transfer::Consent { sure, discord_anyway, parts: Vec::new() };
                for word in &parts {
                    match crate::transfer::Part::parse(word) {
                        Some(part) => consent.parts.push(part),
                        None => return Reply::no(format!("'{word}' isn't a part: {}.", crate::transfer::Part::ALL.map(crate::transfer::Part::word).join(", "))),
                    }
                }
                self.import(&file, check, &consent, &words)
            }
            ipc::Request::Cleanup { remove, sure } => self.cleanup(&remove, sure, &words),
            // Answered once GitHub has (`updating`); one that reaches here was asked some other way
            ipc::Request::Update { .. } => Reply::no("Ask for updates over the local connection (`huragok update`)."),
            // Answered once every server has (`saying`)
            ipc::Request::Say { .. } => Reply::no("Say it over the local connection (`huragok say`)."),
            ipc::Request::CheckIp { .. } => Reply::no("Check it over the local connection (`huragok vpn check`)."),
            ipc::Request::Vpn { allow, target, note, by } => self.vergil_ask(vergil::Ask::Vpn { allow, target, note }, &by, &words),
            ipc::Request::ClearFindings { what, by } => self.vergil_ask(vergil::Ask::ClearFindings { what }, &by, &words),
            ipc::Request::Server { action, server, when, immediate, reason } => {
                let Some(asked) = self.server_asks(action, &server, when, immediate, &reason, false) else {
                    return Reply::no(format!("no server called '{server}'"));
                };
                let answers = asked
                    .into_iter()
                    .map(|(name, _, answer)| {
                        let answer = answer.unwrap_or_else(|_| superintendent::Answer::yes("under way"));
                        ipc::Answer { server: name, ok: answer.ok, message: answer.message }
                    })
                    .collect();
                self.server_reply(action, &server, answers, false)
            }
        }
    }

    /// A start, stop, restart or cancel asked over the local connection, of each server it names, in the list's
    /// order: each server's name, its unit (id and generation) and its answer; `None` when it names none. With `wait`, a
    /// restart now going to its `dedicated check` is answered once that's over (decided 24 December 2026): its place
    /// holds the number its answer will come with on that unit (`restarting`).
    fn server_asks(
        &mut self,
        action: Action,
        server: &str,
        when: ipc::When,
        immediate: bool,
        reason: &str,
        wait: bool,
    ) -> Option<Vec<ServerAsked>> {
        let targets = self.targets(server);
        if targets.is_empty() {
            return None;
        }
        let all = means_all(server);
        let mut answers = Vec::new();
        for index in targets {
            let request = match action {
                Action::Start => Request::Start,
                Action::Stop => Request::Stop { immediate, reason: reason.to_owned(), manual: true, by: String::new() },
                Action::Restart => Request::Restart(Restart {
                    when: match when {
                        ipc::When::Now => superintendent::When::Now,
                        ipc::When::AfterGame => superintendent::When::AfterGame,
                        ipc::When::WhenEmpty => superintendent::When::WhenEmpty,
                    },
                    immediate,
                    reason: reason.to_owned(),
                    manual: true,
                    // Restarting every server restarts the ones that are up; naming a stopped one starts it
                    if_running: all,
                    answer_once_checked: wait,
                    ..Restart::default()
                }),
                Action::Cancel => Request::Cancel,
            };
            let now = self.now();
            let mut ctx = ctx!(self, now);
            let unit = &mut self.units[index];
            let answer = unit.ask_or_wait(request, &mut ctx);
            answers.push((unit.found.name.clone(), (unit.id, unit.generation), answer));
        }
        Some(answers)
    }

    /// The reply to a start, stop, restart or cancel, once each server has answered: said in the log as asked and
    /// answered (a restart now's, with its check's outcome).
    fn server_reply(&mut self, action: Action, server: &str, answers: Vec<ipc::Answer>, waited: bool) -> Reply {
        let ok = answers.iter().all(|answer| answer.ok);
        let message = answers.iter().map(|a| format!("{}: {}", a.server, a.message)).collect::<Vec<_>>().join("; ");
        let text = format!("{} {} asked over the local connection: {message}", action.word(), server.trim());
        self.say(from::SERVICE, Level::Info, None, "request", &text);
        Reply { ok, message, answers, waited, ..Reply::default() }
    }

    /// A server's own settings as the Servers page edits them, with Huragok's beside them.
    fn own_of(&self, id: i64, own: &ServerSettings) -> ipc::Own {
        let daily = |time: Option<superintendent::DailyTime>| time.map(|t| t.to_string()).unwrap_or_default();
        let priority = |level: Option<process::Priority>| level.map_or("off", |l| l.word()).to_string();
        ipc::Own {
            autostart: own.autostart,
            daily_restart: own.daily_restart.map(|t| t.map_or_else(|| "none".to_string(), |t| t.to_string())).unwrap_or_default(),
            priority: own.priority.map(priority).unwrap_or_default(),
            huragok_daily_restart: daily(self.settings.daily_restart),
            huragok_priority: priority(self.settings.priority),
            reclaimer_update: own.reclaimer_update.map(|w| crate::settings::when_word(w).to_string()).unwrap_or_default(),
            mod_update: own.mod_update.map(|w| crate::settings::when_word(w).to_string()).unwrap_or_default(),
            huragok_reclaimer_update: crate::settings::when_word(self.settings.reclaimer_update).into(),
            huragok_mod_update: crate::settings::when_word(self.settings.mod_update).into(),
            team_balance: own.team_balance,
            balance_note: self.vergil.balance_note(id),
        }
    }

    /// The one player a name, a player ID or its start means, among those seen: their whole ID; or why not, as a
    /// sentence (nobody, or several, each named, so the host gives more of it).
    fn one_player(&mut self, text: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Name the player: a name, a player ID or its first 8 characters.".into());
        }
        let on_now = self.snapshot().players;
        let all = feed::find(self.store.conn(), text, &on_now).map_err(|error| format!("Couldn't read the players ({error})."))?;
        // A name a typo away is only ever offered, never taken for the one meant (P11)
        let (found, near): (Vec<feed::Seen>, Vec<feed::Seen>) = all.into_iter().partition(|s| !s.near);
        let exact: Vec<&feed::Seen> = found.iter().filter(|s| s.player_id.eq_ignore_ascii_case(text) || s.name.eq_ignore_ascii_case(text)).collect();
        match (exact.as_slice(), found.as_slice()) {
            ([one], _) => Ok(one.player_id.clone()),
            ([], [one]) => Ok(one.player_id.clone()),
            (_, []) if !near.is_empty() => {
                let named: Vec<String> = near.iter().take(6).map(|s| format!("{} {}", s.name, s.player_id.get(..8).unwrap_or(&s.player_id))).collect();
                Err(format!("Nobody Huragok has seen goes by {text}. Did you mean {}? Give their name as it is, or their ID.", named.join(", ")))
            }
            (_, []) => Err(format!("Nobody Huragok has seen goes by {text}.")),
            (_, many) => {
                let named: Vec<String> = many.iter().take(6).map(|s| format!("{} {}", s.name, s.player_id.get(..8).unwrap_or(&s.player_id))).collect();
                Err(format!("{} players match {text}: {}. Give more of their name or their ID.", many.len(), named.join(", ")))
            }
        }
    }

    // ---- export, import, clean up (E8, X8) ----------------------------------------------------------------------------

    /// An export of this Huragok, as the window asks for one: read from the database as it is (05: the one writer is
    /// this thread; a second connection only reads). Never a secret's value in a line, only which were picked.
    fn export(&mut self, parts: &[String], secrets: &[String], to: &str, words: &str) -> Reply {
        let mut picked = Vec::new();
        for word in parts {
            match crate::transfer::Part::parse(word) {
                Some(part) => picked.push(part),
                None => return Reply::no(format!("'{word}' isn't a part of an export.")),
            }
        }
        let mut chosen = Vec::new();
        for word in secrets {
            match crate::transfer::Secret::parse(word) {
                Some(secret) => chosen.push(secret),
                None => return Reply::no(format!("'{word}' isn't a secret an export can hold.")),
            }
        }
        let now = self.now().wall.as_second();
        let path = crate::transfer::destination(to, self.data.root(), now);
        match crate::transfer::export(&self.data.database(), &picked, &chosen, &path, now) {
            Ok(exported) => {
                let text = format!("{words} over the local connection: written to {} ({} bytes)", exported.path, exported.bytes);
                self.say(from::SERVICE, Level::Info, None, "export", &text);
                let mut lines = vec![format!("Exported to {} ({}).", exported.path, crate::cleanup::shown_size(exported.bytes))];
                lines.extend(exported.warnings.iter().cloned());
                Reply { ok: true, message: lines.join("\n"), exported: Some(exported), ..Reply::default() }
            }
            Err(why) => {
                self.say(from::SERVICE, Level::Warning, None, "export", &format!("{words} over the local connection: {why}"));
                Reply::no(why)
            }
        }
    }

    /// An export taken in on this thread (the one writer), then everything it touches read again: Vergil's ranks,
    /// rules and lists (and each server's roles put in step), Huragok's settings and each server's own, the bot's.
    fn import(&mut self, file: &str, check: bool, consent: &crate::transfer::Consent, words: &str) -> Reply {
        let now = self.now().wall.as_second();
        // Under way for the keeper: years of stats take a while, and the loop answers nobody meanwhile (decided 22 December 2026)
        let mark = self.busy.as_ref().map(|busy| busy.begin("an import"));
        let result = crate::transfer::import_with(self.store.conn(), std::path::Path::new(file.trim()), self.data.root(), check, consent, now);
        drop(mark);
        match result {
            Ok(imported) => {
                let summary = imported.lines().join("; ");
                let level = if imported.applied || check { Level::Info } else { Level::Warning };
                self.say(from::SERVICE, level, None, "import", &format!("{words} over the local connection: {summary}"));
                if imported.applied {
                    self.imported_now();
                }
                let ok = imported.applied || check;
                Reply { ok, message: imported.lines().join("\n"), imported: Some(imported), ..Reply::default() }
            }
            Err(why) => {
                self.say(from::SERVICE, Level::Warning, None, "import", &format!("{words} over the local connection: {why}"));
                Reply::no(why)
            }
        }
    }

    /// What an import brought, put in force: Vergil's, Huragok's own settings, each server's own, the bot's (its
    /// settings and its token).
    fn imported_now(&mut self) {
        self.vergil_do(|vergil, cx| vergil.reload(cx));
        self.settings_changed();
        for index in 0..self.units.len() {
            let scope = server_scope(self.units[index].id);
            self.units[index].own = ServerSettings::from_rows(&self.store.settings(&scope));
            let found = self.units[index].found.clone();
            let now = self.now();
            let mut ctx = ctx!(self, now);
            self.units[index].reconfigure(found, &mut ctx);
        }
        self.discord_do(|bot, cx| bot.reload(cx, false));
    }

    /// Clean up (X8): what there is, or what the host picked removed. A running server's spool is never offered; the
    /// webhook addresses before the takeover is proven only with `sure` (D16).
    fn cleanup(&mut self, remove: &[String], sure: bool, words: &str) -> Reply {
        let status = self.status();
        let running: std::collections::HashSet<i64> = status.rows.iter().filter(|row| row.pid.is_some()).map(|row| row.id).collect();
        let servers: Vec<(i64, String)> = identity::all(self.store.conn()).unwrap_or_default().into_iter().map(|row| (row.id, row.name)).collect();
        let program = std::env::current_exe().ok();
        let took: Option<String> = self.store.conn().query_row("SELECT value FROM meta WHERE key = 'took_over_from'", [], |r| r.get(0)).ok();
        let took_over = took.as_deref().and_then(crate::cleanup::TookOver::read);
        let now = self.now().wall.as_second();
        let unproven = !self.store.is_proven(VERSION);
        let webhooks: (i64, i64) = self
            .store
            .conn()
            .query_row(crate::cleanup::WEBHOOK_SECRETS, [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or((0, 0));
        let webhooks = (u64::try_from(webhooks.0).unwrap_or(0), u64::try_from(webhooks.1).unwrap_or(0));
        let looking = crate::cleanup::Looking { data: &self.data, program: program.as_deref(), servers: &servers, running: &running, took_over, now, unproven, webhooks, zone: self.zone.clone() };
        if remove.is_empty() {
            let items = crate::cleanup::look(&looking);
            let held = crate::cleanup::held(&looking);
            let total: u64 = items.iter().map(|item| item.bytes).sum();
            // Never a bare "nothing" while something is held for later (the switch's rehearsal, 2026-12-23)
            let message = match (items.is_empty(), held.is_empty()) {
                (true, true) => "Nothing to clean up.".to_owned(),
                (true, false) => "Nothing to clean up yet.".to_owned(),
                _ => format!("{} to clean up ({}).", items.len(), crate::cleanup::shown_size(total)),
            };
            return Reply { ok: true, message, cleanup: items, held, ..Reply::default() };
        }
        let mut removed = crate::cleanup::remove(&looking, remove);
        // The webhook addresses are the database's (D16): taken out of its secrets here, asked first when they ask
        if let Some(done) = removed.iter_mut().find(|r| r.item.key == crate::cleanup::WEBHOOKS && !r.item.path.is_empty()) {
            if !done.item.confirm.is_empty() && !sure {
                done.why = format!("it asks first: {}", done.item.confirm);
            } else {
                match self.store.conn().execute("DELETE FROM secrets WHERE name LIKE 'discord\\_webhook:%' ESCAPE '\\'", []) {
                    Ok(_) => {
                        done.ok = true;
                        done.why.clear();
                    }
                    Err(error) => done.why = format!("couldn't remove them ({error})"),
                }
            }
        }
        let freed: u64 = removed.iter().filter(|r| r.ok && !r.item.archived).map(|r| r.item.bytes).sum();
        let gone = removed.iter().filter(|r| r.ok && !r.item.archived).count();
        let archived: Vec<&crate::cleanup::Removed> = removed.iter().filter(|r| r.ok && r.item.archived).collect();
        // An archive alone isn't "Removed 0 (0 bytes)": what moved where says it
        let mut lines = if gone > 0 || archived.is_empty() { vec![format!("Removed {gone} ({}).", crate::cleanup::shown_size(freed))] } else { Vec::new() };
        for archived in archived {
            lines.push(format!("{}.", crate::cleanup::archived_said(archived)));
        }
        for left in removed.iter().filter(|r| !r.ok) {
            lines.push(format!("Not removed: {} ({})", if left.item.path.is_empty() { &left.item.key } else { &left.item.path }, left.why));
        }
        let ok = removed.iter().all(|r| r.ok);
        let items = crate::cleanup::look(&looking);
        let held = crate::cleanup::held(&looking);
        let text = format!("{words} over the local connection: {}", lines.join(" "));
        self.say(from::SERVICE, Level::Info, None, "cleanup", &text);
        Reply { ok, message: lines.join("\n"), cleanup: items, held, removed, ..Reply::default() }
    }

    /// An edit's answer, written in the log as every request is: `words`, then what came of it.
    fn edited(&mut self, words: &str, result: Result<String, String>) -> Reply {
        let (ok, message) = match result {
            Ok(message) => (true, message),
            Err(message) => (false, message),
        };
        let level = if ok { Level::Info } else { Level::Warning };
        self.say(from::SERVICE, level, None, "request", &format!("{words} over the local connection: {}", message.lines().next().unwrap_or("")));
        Reply { ok, message, ..Reply::default() }
    }

    /// Huragok's own settings read again and put in force: the Superintendent's (each server's config), Vergil's.
    fn settings_changed(&mut self) {
        self.settings = Settings::from_rows(&self.store.settings(HURAGOK));
        let vergil_settings = vergil::Settings::from_rows(&self.store.settings(HURAGOK));
        self.vergil_do(|vergil, cx| vergil.set_settings(vergil_settings, cx));
        for index in 0..self.units.len() {
            let found = self.units[index].found.clone();
            let now = self.now();
            let mut ctx = ctx!(self, now);
            self.units[index].reconfigure(found, &mut ctx);
        }
    }

    /// One of Huragok's own settings, checked as the service reads it, kept and put in force at once.
    fn set_setting(&mut self, key: &str, value: Option<&str>) -> Result<String, String> {
        let key = key.trim();
        let shown = crate::settings::shown(key, false);
        let now = self.now().wall.as_second();
        let Some(text) = value.map(str::trim).filter(|text| !text.is_empty() || shown.is_some_and(|s| s.kind != crate::settings::Kind::Time)) else {
            self.store.conn().execute("DELETE FROM settings WHERE scope = ?1 AND key = ?2", [HURAGOK, key]).map_err(|e| format!("Couldn't change it ({e})."))?;
            self.settings_changed();
            let default = shown.map(|s| if s.default.is_empty() { "none".to_string() } else { s.default.to_string() }).unwrap_or_else(|| "its default".into());
            return Ok(format!("{key} is back to its default ({default})."));
        };
        // A key nothing reads is refused, the close ones named (clearing one is always taken: it tidies a leftover)
        if let Some(why) = crate::settings::unknown(key) {
            return Err(format!("{why}."));
        }
        if key == "servers_folder" {
            // Set here it would change nothing until a restart, with the servers left where they are
            return Err("The servers folder is moved with `huragok move-servers <folder>` (Huragok and every server stopped), or pointed at servers already there with --as-is.".into());
        }
        let json = match shown {
            Some(shown) => crate::settings::value_of(shown, text)?,
            // A key the window doesn't list (`huragok setting`): JSON, or a word taken as text
            None => serde_json::from_str::<serde_json::Value>(text).unwrap_or_else(|_| serde_json::Value::String(text.to_string())),
        };
        let row = [(key.to_string(), json.to_string())];
        let problems: Vec<String> = Settings::from_rows(&row).problems.into_iter().chain(vergil::Settings::from_rows(&row).problems).collect();
        if let Some(problem) = problems.first() {
            return Err(format!("{}.", problem.replace("; its default is used", "").trim_end_matches('.')));
        }
        self.store.set_setting(HURAGOK, key, &json.to_string(), now);
        self.settings_changed();
        let when = shown.map_or("at once", |s| s.when);
        Ok(format!("{key} is {} now (in force {when}).", crate::settings::typed(&json.to_string()).if_empty("none")))
    }

    /// A player on the keep list team balance never moves, or taken off it (decided 4 December 2026): the
    /// same `balance.keep` the Huragok page types into, written as it does (the IDs separated by spaces), checked and put
    /// in force at once by [`Fleet::set_setting`].
    fn balance_keep(&mut self, id: &str, keep: bool) -> Result<String, String> {
        let now = self.now().wall.as_second();
        let name = feed::player_card(self.store.conn(), id, now).ok().flatten().map_or_else(|| id.to_owned(), |card| card.name);
        let kept = self.store.settings(HURAGOK).into_iter().find(|(key, _)| key == "balance.keep").map(|(_, value)| value);
        let mut ids = feed::keep_words(kept.as_deref());
        if ids.iter().any(|word| word.eq_ignore_ascii_case(id)) == keep {
            return Ok(if keep { format!("{name} is on the keep list already: team balance never moves them.") } else { format!("{name} isn't on the keep list.") });
        }
        if keep {
            ids.push(id.to_lowercase());
        } else {
            ids.retain(|word| !word.eq_ignore_ascii_case(id));
        }
        let text = ids.join(" ");
        self.set_setting("balance.keep", (!text.is_empty()).then_some(text.as_str()))?;
        Ok(if keep { format!("{name} is never moved by team balance now (the keep list).") } else { format!("{name} may be moved by team balance again.") })
    }

    /// One of a server's own settings, kept and put in force at once; empty is Huragok's.
    fn set_server_setting(&mut self, server: &str, key: &str, value: Option<&str>) -> Result<String, String> {
        let Some(index) = self.only_one(server) else { return Err(format!("There's no one server called '{server}'.")) };
        let Some(shown) = crate::settings::shown(key.trim(), true) else {
            let keys: Vec<&str> = crate::settings::SERVER_SHOWN.iter().map(|s| s.key).collect();
            return Err(format!("'{}' isn't one of a server's own settings: {}.", key.trim(), keys.join(", ")));
        };
        let (id, name) = (self.units[index].id, self.units[index].found.name.clone());
        let scope = server_scope(id);
        let now = self.now().wall.as_second();
        let said = match value.map(str::trim).filter(|text| !text.is_empty()) {
            None => {
                self.store.conn().execute("DELETE FROM settings WHERE scope = ?1 AND key = ?2", [scope.as_str(), shown.key]).map_err(|e| format!("Couldn't change it ({e})."))?;
                format!("{name}: {} is Huragok's now", shown.title.to_lowercase())
            }
            Some(text) => {
                let json = crate::settings::value_of(shown, text)?;
                self.store.set_setting(&scope, shown.key, &json.to_string(), now);
                format!("{name}: {} is {} now", shown.title.to_lowercase(), crate::settings::typed(&json.to_string()).if_empty("none"))
            }
        };
        let own = ServerSettings::from_rows(&self.store.settings(&scope));
        self.vergil.set_team_balance(id, own.team_balance);
        self.vergil_effects();
        let found = self.units[index].found.clone();
        self.units[index].own = own;
        let now = self.now();
        let mut ctx = ctx!(self, now);
        self.units[index].reconfigure(found, &mut ctx);
        self.units[index].balances_looked_at(&mut ctx);
        Ok(format!("{said} (in force {}).", shown.when))
    }

    /// The one server a name means (never `all`).
    fn only_one(&self, name: &str) -> Option<usize> {
        let found = self.targets(name);
        (found.len() == 1 && !means_all(name)).then(|| found[0])
    }

    /// Each server's program looked at in the firewall when it's due (found, or an hour since), off the loop: what
    /// the system says comes back as [`Msg::Firewall`].
    fn look_at_firewalls(&mut self) {
        let programs: Vec<PathBuf> = self.units.iter().filter_map(|unit| unit.found.program.clone()).collect();
        self.firewalls.keep(&programs);
        let now = Instant::now();
        for program in programs {
            if !self.firewalls.due(&program, now) {
                continue;
            }
            let (tx, probe) = (self.tx.clone(), self.firewall_probe);
            let spawned = std::thread::Builder::new().name("firewall".into()).spawn(move || {
                let firewall = probe(&program);
                let _ = tx.send(Msg::Firewall { program, firewall });
            });
            if let Err(error) = spawned {
                self.say(from::WARNINGS, Level::Debug, None, "log", &format!("couldn't look at the firewall ({error})"));
            }
        }
    }

    /// The catalogue's warnings on a server, as a row shows them.
    fn raised(&self, id: i64) -> Vec<ipc::Warned> {
        self.warnings
            .of(id)
            .into_iter()
            .map(|shown| ipc::Warned {
                id: shown.warning.id.clone(),
                kind: shown.warning.kind().key().into(),
                text: shown.warning.text.clone(),
                fix: shown.warning.fix.clone(),
                since: shown.warning.since,
                dismissed: shown.dismissed,
                check: shown.warning.rule.shows.check,
            })
            .collect()
    }

    /// What `status` shows.
    pub fn status(&self) -> ipc::Status {
        let now = self.now();
        let rows: Vec<ipc::Row> =
            self.units.iter().map(|unit| ipc::Row { raised: self.raised(unit.id), own: self.own_of(unit.id, &unit.own), ..unit.row(&now) }).collect();
        let moods: Vec<lore::ServerRow> = self.units.iter().map(|unit| unit.mood_row(&now)).collect();
        ipc::Status {
            version: VERSION.into(),
            pid: std::process::id(),
            data: self.data.root().display().to_string(),
            servers_folder: self.servers_folder.display().to_string(),
            mood: lore::mood(&moods, true).line(),
            rows,
            // A priority this computer won't give the servers, for `check` and the Servers page (decided 22 December 2026)
            problems: self
                .problems
                .iter()
                .cloned()
                .chain(crate::settings::priority_unavailable(self.settings.priority).map(|why| format!("process.priority {why}")))
                .collect(),
            update: self.update_view(),
            protocol: feed::PROTOCOL,
        }
    }

    /// Closing: the bot's answers taken and what's free sent, until nothing's left that could go by `within`.
    /// Nothing else is acted on meanwhile, but for the echo marks of console commands never sent
    /// ([`Fleet::closing_answered`]).
    fn drain_discord(&mut self, within: Duration) {
        let deadline = Instant::now() + within;
        loop {
            let now = Instant::now();
            if now >= deadline || !self.discord.draining(now, deadline) {
                return;
            }
            let wake = self.discord.due(now).map_or(deadline, |due| due.min(deadline));
            match self.rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(Msg::Discord(input)) => self.discord_do(|bot, cx| bot.input(cx, input)),
                Ok(Msg::VergilDone { ticket, answers }) => self.closing_answered(ticket, &answers),
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            if self.discord.due(now).is_some_and(|due| due <= now) {
                self.discord_do(|bot, cx| bot.poll(cx.clock.mono));
            }
        }
    }

    /// Closing: a console job's answers, given back as its server's outbox stopped (what still waited, never sent).
    /// Vergil takes back their echo marks and nothing else (X12, the audit of 4 December 2026: they were read and
    /// dropped here, and a ban's mark outlived the restart).
    fn closing_answered(&mut self, ticket: u64, answers: &[vergil::Answer]) {
        let clock = Clock { mono: Instant::now(), wall: Timestamp::now().as_second() };
        let cx = Cx { book: Book::new(self.store.conn()), clock, files: &self.voice };
        self.vergil.closing_answered(&cx, ticket, answers);
    }

    /// Closing, last: every console job's answer still in the channel ([`Fleet::closing_answered`]); the rest of what
    /// waits there is dropped, as the close acts on nothing else.
    fn closing_leftovers(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            if let Msg::VergilDone { ticket, answers } = msg {
                self.closing_answered(ticket, &answers);
            }
        }
    }

    /// Huragok closes: nothing is acted on any more, every console client stops, and every server is left running
    /// (A1), its `server_process` row kept for the next Huragok to pick it up.
    pub fn close(&mut self, reply: Option<tokio::sync::oneshot::Sender<Reply>>) {
        let running = self.units.iter().filter(|unit| unit.alive() || unit.manager.phase().is_up()).count();
        self.closing_step("closing each server's console");
        for index in 0..self.units.len() {
            let now = self.now();
            let mut ctx = ctx!(self, now);
            self.units[index].close(&mut ctx);
        }
        self.closing_step("closing the stats relays");
        self.relay.close();
        if self.awake.is_some() {
            self.closing_step("ending caffeinate (the Mac may sleep again once Huragok has closed)");
            if let Some(awake) = self.awake.as_mut() {
                awake.end();
            }
        }
        // What waits for Discord goes in the time it has: a burst still waiting said, whatever's free sent; a channel
        // that isn't free in time isn't pushed through
        self.closing_step("sending Discord what it can (5 s at most)");
        self.discord_do(|bot, cx| bot.stopping(cx));
        self.drain_discord(DISCORD_DRAIN);
        self.closing_step("closing Discord's connection");
        self.discord_io.disconnect();
        // The console commands each stopped outbox answered as never sent: their echo marks taken back (X12)
        self.closing_step("taking back the echo marks of console commands never sent");
        self.closing_leftovers();
        // A restart now still waiting for its check: answered with what closing leaves it, never left hanging
        self.restarts_closing();
        self.closing_step("saying it's closing");
        let servers = if running == 1 { "1 server keeps".to_string() } else { format!("{running} servers keep") };
        let text = format!("Huragok is closing; {servers} running");
        self.say(from::SERVICE, Level::Info, None, "service.stop", &text);
        if let Some(reply) = reply {
            // The host's own stop: nothing brings Huragok back behind their back (`run::stopped_by_host`)
            let now = self.now().wall.as_second();
            self.store.set_stopped_by_host(Some(now));
            let _ = reply.send(Reply::yes(text));
        }
    }
}
