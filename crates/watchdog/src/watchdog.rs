//! The watchdog: a server that answers but is broken, or runs badly. Ported from the Python version's
//! `servers/watchdog.py`; the cases, how each was measured and what it learned are in the crate's documentation.

use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Map, Value};
use serverlog::{ConsoleEvent, LogEvent};
use superintendent::{Answer, GamePhase, Level, Mono, Now, Phase, Restart, When};

use crate::frames::Frames;
use crate::io::{Case, Effect, Event, Health, Picture, Seat, Server, log};
use crate::settings::{Action, Mode, Settings};

/// A connection gets this long to become a join: loading a 2 GB map takes a while.
pub const JOIN_GRACE: Duration = Duration::from_secs(120);
/// The console's join event may come a moment before the log's line for the same connection.
pub const CONNECT_SLACK: Duration = Duration::from_secs(5);
/// 0.10's visit line comes right after the connection it's about.
pub const VISIT_SLACK: Duration = Duration::from_secs(10);
/// A roster loss counts as dead for this long.
pub const DROP_MEMORY: Duration = Duration::from_secs(300);
/// Seconds of warning before an `actnow` restart, when there's anyone to warn.
pub const NOW_WARNING: u64 = 30;
/// Who the restarts it asks for are by.
pub const BY: &str = "Watchdog";
/// Connections, joins and admissions kept for a run, newest last (X5).
pub const KEPT: usize = 500;
/// Minutes of frame readings kept for a run (X5).
pub const SAMPLES_KEPT: usize = 120;
/// A `health` reply stands in for a minute's log line only when no reading came in this long: the console's
/// `health` is read every 30 s, and each covers the minute before it (P27).
pub const STAND_IN_GAP: Duration = Duration::from_secs(55);
/// A `health` reply is the server's frame rate now for this long (the console's read every 30 s).
pub const FRAMES_FRESH: Duration = Duration::from_secs(90);

const HOUR: Duration = Duration::from_secs(3600);
const MINUTE: Duration = Duration::from_secs(60);

/// What the watchdog hears, from server.log ([`Heard::from_log`]) and the console's events
/// ([`Heard::from_console`]), each with the moment it was heard on the monotonic clock.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// A player's machine connecting: 0.9's "Bravo connected from …" (their player ID) or 0.10's "connected to 0x…
    /// at …" (their address, with its port). Not yet a join: it may become one.
    Connected {
        /// Their player ID, lower case (0.9); empty on 0.10.
        id: String,
        /// Their machine's address with its port (0.10); empty on 0.9.
        address: String,
    },
    /// 0.10.9: the connection just made from this address was a look at the server's mods (or a bot's): no try to
    /// get in at all.
    Visit {
        /// The address, with its port.
        address: String,
    },
    /// The server let a player in: the console's join event, or 0.10's "player #N joined" line. It counts as a join
    /// once they've stayed [`JOIN_GRACE`] after connecting.
    Admitted {
        /// Their number.
        number: Option<u32>,
        /// Their player ID or network key, lower case.
        id: String,
    },
    /// A player left: the console's leave event, or 0.10's line.
    Left {
        /// Their number.
        number: Option<u32>,
        /// Their player ID or network key, lower case.
        id: String,
    },
    /// A player got in: 0.9's roster line ("Community roster: Bravo joined the server"), or ODST's own words.
    Joined,
    /// Most or all players dropped at once ("Host roster lost 112 of 112 players in one update (0 now present)").
    RosterLost {
        /// How many went…
        lost: u32,
        /// …of how many.
        of: u32,
        /// How many are still there.
        present: u32,
        /// The engine's snapshot, when given.
        details: Option<String>,
    },
    /// The server's own "under N frames a second" line.
    FallingBehind {
        /// Seconds behind…
        behind: u32,
        /// …of the last this many.
        window: u32,
        /// The longest frame.
        longest_ms: u32,
        /// Players on.
        players: u32,
    },
    /// What it sent over the last minutes.
    Upload {
        /// How much a second…
        rate: f64,
        /// …in these units.
        unit: String,
    },
    /// The console's `health` reply (0.10 and later): the second frame-rate source (P27). A minute behind with no log
    /// line for it counts as the log's line would.
    Frames(Frames),
}

impl Heard {
    /// What a server.log line tells the watchdog, if anything.
    pub fn from_log(event: &LogEvent) -> Option<Heard> {
        Some(match event {
            LogEvent::Connected { id, .. } => Heard::Connected { id: id.to_lowercase(), address: String::new() },
            LogEvent::MachineConnected { address, .. } => {
                Heard::Connected { id: String::new(), address: address.clone() }
            }
            LogEvent::Visit { address, .. } => Heard::Visit { address: address.clone() },
            LogEvent::Admitted { number, id, .. } => Heard::Admitted { number: Some(*number), id: id.to_lowercase() },
            LogEvent::Left { number, id, .. } => {
                Heard::Left { number: Some(*number), id: id.as_deref().unwrap_or("").to_lowercase() }
            }
            LogEvent::Joined { .. } => Heard::Joined,
            LogEvent::RosterLost { lost, of, present, details } => {
                Heard::RosterLost { lost: *lost, of: *of, present: *present, details: details.clone() }
            }
            LogEvent::FallingBehind { behind, window, longest_ms, players, .. } => {
                Heard::FallingBehind { behind: *behind, window: *window, longest_ms: *longest_ms, players: *players }
            }
            LogEvent::Upload { rate, unit, .. } => Heard::Upload { rate: *rate, unit: unit.clone() },
            _ => return None,
        })
    }

    /// What one of the console's events tells the watchdog: `join` (an admission: the one an ODST server is sure to
    /// send, whatever its log says) and `leave`.
    pub fn from_console(name: &str, data: &Map<String, Value>) -> Option<Heard> {
        let number = data.get("number").and_then(number_of);
        let id = match data.get("id") {
            Some(Value::String(id)) => id.to_lowercase(),
            _ => String::new(),
        };
        match name {
            "join" => Some(Heard::Admitted { number, id }),
            "leave" => Some(Heard::Left { number, id }),
            _ => None,
        }
    }
}

fn number_of(value: &Value) -> Option<u32> {
    match value {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f.trunc() as u64))
            .and_then(|n| u32::try_from(n).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// An address without its port: `203.0.113.9:51234` is `203.0.113.9`, `[2001:db8::1]:5000` is `2001:db8::1`. One
/// without a port stays as it is.
pub fn host(address: &str) -> &str {
    if let Some(rest) = address.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("");
    }
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            host
        }
        _ => address,
    }
}

#[derive(Clone, Debug)]
struct Connection {
    at: Mono,
    id: String,
    address: String,
}

impl Connection {
    /// The player trying, whichever connection it is: their ID, else their machine's address without the port
    /// (0.10's game looks at the mods from one port and joins from another).
    fn who(&self) -> &str {
        if self.id.is_empty() { host(&self.address) } else { &self.id }
    }
}

#[derive(Clone, Debug)]
struct Admission {
    at: Mono,
    number: Option<u32>,
    id: String,
    /// When they left: their leave, or being let in again.
    left: Option<Mono>,
}

impl Admission {
    fn same(&self, number: Option<u32>, id: &str) -> bool {
        (self.number.is_some() && self.number == number) || (!self.id.is_empty() && self.id == id)
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    at: Mono,
    /// Of the minute spent falling behind.
    share: f64,
    longest_ms: u32,
    /// From the server's log line (else from its `health` reply, standing in for one).
    from_log: bool,
}

#[derive(Clone, Copy, Debug)]
struct Drop {
    at: Mono,
    lost: u32,
    of: u32,
    present: u32,
}

/// One server's watchdog. Pure: it's told what was heard and when, shown the server, and says what to do.
///
/// ```text
///   let mut dog = Watchdog::new(settings, &now);
///   dog.hear(heard, at)            -> Vec<Effect>   // every log line and console event it takes
///   dog.minute(&server, &now)      -> Vec<Effect>   // once a minute: memory, the cases, the health line
///   dog.judge(&server, &now)       -> Vec<Effect>   // at once, when an effect says Judge
///   dog.fresh_run()                                  // a new run of the server: the old one's says nothing of it
/// ```
#[derive(Clone, Debug)]
pub struct Watchdog {
    settings: Settings,
    samples: VecDeque<Sample>,
    upload: Option<(f64, String)>,
    frames: Option<(Mono, Frames)>,
    drop: Option<Drop>,
    connects: VecDeque<Connection>,
    joins: VecDeque<Mono>,
    admitted: VecDeque<Admission>,
    memory: Option<f64>,
    /// What this run used once settled: the memory case is growth past `memory_mb` from there, never a limit below
    /// what a fresh server uses (that restarted it after every game: decided 2 Nov 2026).
    memory_base: Option<f64>,
    /// When its program last started a new game (its console's `Started`): a run is settled only once that game has
    /// been up `min_uptime_seconds` too, as the run's own uptime doesn't start again with it.
    game_from: Option<Mono>,
    found: Vec<(Case, String)>,
    /// Cases that came up while the server was busy: looked at again each minute while they last.
    held: Vec<Case>,
    level: Health,
    last_report: Mono,
}

fn push<T>(queue: &mut VecDeque<T>, item: T, cap: usize) {
    if queue.len() >= cap {
        queue.pop_front();
    }
    queue.push_back(item);
}

fn minutes(count: u32) -> Duration {
    MINUTE * count
}

impl Watchdog {
    /// A watchdog for one server, from `now`.
    pub fn new(settings: Settings, now: &Now) -> Watchdog {
        Watchdog {
            settings,
            samples: VecDeque::new(),
            upload: None,
            frames: None,
            drop: None,
            connects: VecDeque::new(),
            joins: VecDeque::new(),
            admitted: VecDeque::new(),
            memory: None,
            memory_base: None,
            game_from: None,
            found: Vec::new(),
            held: Vec::new(),
            level: Health::Healthy,
            last_report: now.mono,
        }
    }

    /// Its settings changed.
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    /// Its settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// How the server is doing, as last judged.
    pub fn level(&self) -> Health {
        self.level
    }

    /// The cases that applied when it was last judged, with what was seen.
    pub fn found(&self) -> &[(Case, String)] {
        &self.found
    }

    /// What was seen, a line each, as last judged.
    pub fn reasons(&self) -> Vec<String> {
        self.found.iter().map(|(_, seen)| seen.clone()).collect()
    }

    // ---- what it hears ---------------------------------------------------------------------------------------------

    /// A server.log line, heard at `at`.
    pub fn hear_log(&mut self, event: &LogEvent, at: Mono) -> Vec<Effect> {
        match Heard::from_log(event) {
            Some(heard) => self.hear(heard, at),
            None => Vec::new(),
        }
    }

    /// A line of the program's console, heard at `at`: its server (re)starting is a fresh run, settled only once it
    /// has been up `min_uptime_seconds` from then (a new game after a crash leaves the run's own uptime as it was:
    /// audit 2026-12-07, E3).
    pub fn hear_console(&mut self, event: &ConsoleEvent, at: Mono) {
        if matches!(event, ConsoleEvent::Started { .. }) {
            self.fresh_run();
            self.game_from = Some(at);
        }
    }

    /// One of the Superintendent's events: back up after a restart is a fresh run.
    pub fn hear_superintendent(&mut self, event: &superintendent::Event) {
        if matches!(event, superintendent::Event::Restarted { .. }) {
            self.fresh_run();
        }
    }

    /// Something heard at `at`. A roster loss that counts says [`Effect::Judge`]: judge the server now.
    pub fn hear(&mut self, heard: Heard, at: Mono) -> Vec<Effect> {
        match heard {
            Heard::Connected { id, address } => push(&mut self.connects, Connection { at, id, address }, KEPT),
            Heard::Visit { address } => {
                if address.is_empty() {
                    return Vec::new();
                }
                let same =
                    self.connects.iter().rposition(|c| c.address == address && distance(c.at, at) <= VISIT_SLACK);
                if let Some(index) = same {
                    self.connects.remove(index);
                }
            }
            Heard::Admitted { number, id } => self.admitted(number, id, at),
            Heard::Left { number, id } => {
                if let Some(admission) =
                    self.admitted.iter_mut().rev().find(|a| a.left.is_none() && a.same(number, &id))
                {
                    admission.left = Some(at);
                }
            }
            Heard::Joined => push(&mut self.joins, at, KEPT),
            Heard::RosterLost { lost, of, present, details } => {
                return self.roster_lost(lost, of, present, details, at);
            }
            Heard::FallingBehind { behind, window, longest_ms, .. } => {
                let share = f64::from(behind) / f64::from(window.max(1));
                // The log is the first source: a `health` reply that stood in for this minute gives way to it
                if self.samples.back().is_some_and(|last| !last.from_log && at.since(last.at) < STAND_IN_GAP) {
                    self.samples.pop_back();
                }
                push(&mut self.samples, Sample { at, share, longest_ms, from_log: true }, SAMPLES_KEPT);
            }
            Heard::Upload { rate, unit } => self.upload = Some((rate, unit)),
            Heard::Frames(frames) => {
                // The second source (P27): a minute behind that no log line has said, as the log's line would say it
                if let Some(share) = frames.share_behind().filter(|share| *share > 0.0)
                    && self.samples.back().is_none_or(|last| at.since(last.at) >= STAND_IN_GAP)
                {
                    let longest_ms = frames.longest_ms.map_or(0, |ms| ms.min(f64::from(u32::MAX)) as u32);
                    push(&mut self.samples, Sample { at, share, longest_ms, from_log: false }, SAMPLES_KEPT);
                }
                self.frames = Some((at, frames));
            }
        }
        Vec::new()
    }

    /// A player got in, or the server let one in: that one counts once they've stayed.
    fn admitted(&mut self, number: Option<u32>, id: String, at: Mono) {
        for earlier in self.admitted.iter_mut() {
            if earlier.left.is_none() && earlier.same(number, &id) {
                if distance(at, earlier.at) <= CONNECT_SLACK && earlier.number == number && earlier.id == id {
                    return; // the same admission: the console's join event and 0.10's log line both say it
                }
                earlier.left = Some(at); // let in again: whatever they were on before has ended
            }
        }
        push(&mut self.admitted, Admission { at, number, id, left: None }, KEPT);
    }

    fn roster_lost(&mut self, lost: u32, of: u32, present: u32, details: Option<String>, at: Mono) -> Vec<Effect> {
        let details = details.filter(|d| !d.is_empty()).map(|d| format!(": {d}")).unwrap_or_default();
        let mut out = vec![log(
            Level::Warning,
            format!("the server dropped {lost} of {of} players at once ({present} now present){details}"),
        )];
        if lost < self.settings.drop_players || f64::from(lost) < f64::from(of) * self.settings.drop_share {
            return out;
        }
        if present > self.settings.drop_left {
            out.push(log(Level::Info, "players are still on, so it's left to recover by itself"));
            return out;
        }
        self.drop = Some(Drop { at, lost, of, present });
        out.push(Effect::Judge);
        out
    }

    /// A new run of the server: what the old one did says nothing about it. (Its health stays until it's judged
    /// again, which then says it changed.)
    pub fn fresh_run(&mut self) {
        self.drop = None;
        self.samples.clear();
        self.connects.clear();
        self.joins.clear();
        self.admitted.clear();
        self.memory = None;
        self.memory_base = None;
        self.frames = None;
        self.found.clear();
        self.held.clear();
    }

    /// What its console's last `health` reply said, while it's fresh ([`FRAMES_FRESH`]).
    pub fn frames(&self, now: Mono) -> Option<&Frames> {
        self.frames.as_ref().filter(|(at, _)| now.since(*at) <= FRAMES_FRESH).map(|(_, frames)| frames)
    }

    // ---- deciding --------------------------------------------------------------------------------------------------

    /// Up `min_uptime_seconds`: the run, and the game its program last started in it.
    fn settled(&self, server: &Server, now: Mono) -> bool {
        let settle = Duration::from_secs(self.settings.min_uptime_seconds);
        server.uptime.is_none_or(|up| up >= settle) && self.game_from.is_none_or(|from| now.since(from) >= settle)
    }

    /// The minute's look: what its process tree uses (when `memory_mb` is set), the cases, and the health line every
    /// `report_minutes`.
    pub fn minute(&mut self, server: &Server, now: &Now) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.settings.memory_mb > 0
            && let Some(memory) = server.memory_mb.filter(|m| *m > 0.0)
        {
            self.memory = Some(memory);
            if self.memory_base.is_none() && self.settled(server, now.mono) {
                self.memory_base = Some(memory);
                let limit = self.settings.memory_mb;
                if memory > limit as f64 {
                    out.push(log(
                        Level::Warning,
                        format!(
                            "uses {memory:.0} MB once settled, over [watchdog] memory_mb ({limit}): the memory case \
                             doesn't count for this run. Set memory_mb above what a fresh server uses"
                        ),
                    ));
                }
            }
        }
        out.extend(self.judge(server, now));
        let every = minutes(self.settings.report_minutes);
        if self.settings.report_minutes > 0 && now.mono.since(self.last_report) >= every {
            self.last_report = now.mono;
            out.push(log(Level::Info, self.summary(server, now)));
        }
        out
    }

    /// The cases that apply to the server now, with what was seen, in the order they're said.
    pub fn findings(&self, server: &Server, now: &Now) -> Vec<(Case, String)> {
        let s = &self.settings;
        let picture = &server.picture;
        let now = now.mono;
        let mut found = Vec::new();
        if let Some(drop) = self.drop
            && now.since(drop.at) <= DROP_MEMORY
        {
            found.push((Case::Dead, format!("dropped {} of {} players at once", drop.lost, drop.of)));
        }
        if s.no_joins_connections > 0 {
            let start = now - JOIN_GRACE - minutes(s.no_joins_minutes);
            let until = now - JOIN_GRACE;
            // Each player once, however often they tried; a connection that names nobody counts by itself.
            let mut players: Vec<String> = Vec::new();
            for (n, c) in self.connects.iter().filter(|c| start <= c.at && c.at <= until).enumerate() {
                let who = if c.who().is_empty() { format!("#{n}") } else { c.who().to_string() };
                if !players.contains(&who) {
                    players.push(who);
                }
            }
            let got_in = self.joins.iter().any(|t| *t >= start) || self.stayed(picture, start, now);
            // A full server turns players away, so a full roster explains it; one frozen with the console away doesn't
            let room = !picture.connected
                || !picture.players_known
                || picture.max_players.is_none_or(|max| (picture.players.len() as u64) < u64::from(max));
            if players.len() >= s.no_joins_connections as usize && !got_in && room {
                found.push((
                    Case::NoJoins,
                    format!(
                        "{} players tried to join in {} minutes and none got in",
                        players.len(),
                        s.no_joins_minutes
                    ),
                ));
            }
        }
        // Judged on a picture read since the console connected: back after it dropped, its old "finished" and old
        // players restarted a server at once, with no warning (audit 2026-11, 8.2). Its players are read after its
        // status, in the same refresh, so known players mean a fresh phase too.
        if s.stuck_minutes > 0
            && picture.connected
            && picture.players_known
            && picture.phase == Some(GamePhase::Finished)
            && !picture.players.is_empty()
            && let Some(since) = picture.phase_since
            && now.since(since) > minutes(s.stuck_minutes)
        {
            let waited = now.since(since).as_secs_f64() / 60.0;
            found.push((Case::Stuck, format!("stuck after a game for {waited:.0} minutes")));
        }
        let settled = self.settled(server, now);
        // A fresh run's frames don't count
        let samples: Vec<&Sample> = if settled { self.samples.iter().collect() } else { Vec::new() };
        let run = s.very_slow_minutes as usize;
        if run > 0 && samples.len() >= run {
            let last = &samples[samples.len() - run..];
            if last.iter().all(|x| x.share >= s.very_slow_share)
                && now.since(last[0].at) <= minutes(s.very_slow_minutes) + MINUTE
            {
                found.push((Case::VerySlow, format!("falling behind for {} minutes running", s.very_slow_minutes)));
            }
        }
        let window = minutes(s.slow_window_minutes) + Duration::from_secs(30);
        let slow: Vec<&&Sample> =
            samples.iter().filter(|x| now.since(x.at) <= window && x.share >= s.slow_share).collect();
        if s.slow_minutes > 0 && slow.len() >= s.slow_minutes as usize {
            let longest = slow.iter().map(|x| x.longest_ms).max().unwrap_or(0);
            found.push((
                Case::Slow,
                format!(
                    "slow in {} of the last {} minutes (longest frame {longest} ms)",
                    slow.len(),
                    s.slow_window_minutes
                ),
            ));
        }
        if s.memory_mb > 0
            && settled
            && let (Some(memory), Some(base)) = (self.memory, self.memory_base)
            && base <= s.memory_mb as f64
            && (s.memory_mb as f64) < memory
        {
            found.push((
                Case::Memory,
                format!("using {memory:.0} MB, over {} MB (it used {base:.0} MB settled)", s.memory_mb),
            ));
        }
        found
    }

    /// Whether a player the server let in since `start` was still on [`JOIN_GRACE`] after they connected.
    ///
    /// Measured from their own "connected from" line (the same player ID, after their last admission) when the log
    /// has one, else from the admission itself. Still on: no leave by then, and, with the console connected, still in
    /// its player list (a leave can be missed). With the console away, a player not seen leaving counts.
    fn stayed(&self, picture: &Picture, start: Mono, now: Mono) -> bool {
        let mut last: Vec<(&str, Mono)> = Vec::new(); // player ID -> their previous admission
        for admission in &self.admitted {
            let before = last.iter().find(|(id, _)| *id == admission.id).map(|(_, at)| *at);
            if !admission.id.is_empty() {
                match last.iter_mut().find(|(id, _)| *id == admission.id) {
                    Some(entry) => entry.1 = admission.at,
                    None => last.push((&admission.id, admission.at)),
                }
            }
            if admission.at < start {
                continue;
            }
            let mut base = admission.at;
            if !admission.id.is_empty() {
                let linked = self
                    .connects
                    .iter()
                    .filter(|c| {
                        c.id == admission.id
                            && before.is_none_or(|b| c.at > b + CONNECT_SLACK)
                            && c.at <= admission.at + CONNECT_SLACK
                    })
                    .map(|c| c.at)
                    .next_back();
                if let Some(connected) = linked {
                    base = base.min(connected).max(admission.at - JOIN_GRACE);
                }
            }
            let until = base + JOIN_GRACE;
            if now < until {
                continue; // too soon to say
            }
            match admission.left {
                Some(left) => {
                    if left >= until {
                        return true;
                    }
                }
                None => {
                    if !picture.connected || on(picture, admission) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Judge the server now: its health, said when it changes, and a restart for the cases that came up since the
    /// last look, as their settings say. Only new cases act: a full server is very slow all game, and dying then
    /// must still count. A case that came up while the server was busy (a countdown, a start) gets another look each
    /// time while it lasts: the countdown may be called off, and the server is still dead.
    pub fn judge(&mut self, server: &Server, now: &Now) -> Vec<Effect> {
        let found = self.findings(server, now);
        let level = level_of(&found);
        let previous = self.level;
        let is_new = |case: &Case| !self.found.iter().any(|(c, _)| c == case);
        let new: Vec<(Case, String)> = found.iter().filter(|(c, _)| is_new(c)).cloned().collect();
        let again: Vec<(Case, String)> =
            found.iter().filter(|(c, _)| self.held.contains(c) && !is_new(c)).cloned().collect();
        self.held.clear();
        let mut out = Vec::new();
        let reasons: Vec<String> = found.iter().map(|(_, seen)| seen.clone()).collect();
        if level != previous {
            let said = if reasons.is_empty() { String::new() } else { format!(": {}", reasons.join("; ")) };
            out.push(log(Level::Warning, format!("{previous} → {level}{said}")));
            out.push(Effect::Event(Event::Health { level, previous, reasons }));
        } else if !new.is_empty() {
            let also: Vec<&str> = new.iter().map(|(_, seen)| seen.as_str()).collect();
            out.push(log(Level::Warning, format!("still {level}, and now also: {}", also.join("; "))));
        }
        self.found = found;
        self.level = level;
        if !new.is_empty() || !again.is_empty() {
            let cases: Vec<Case> = again.iter().chain(new.iter()).map(|(c, _)| *c).collect();
            if !self.decide(server, &cases, &mut out) {
                self.held = cases;
            }
        }
        out
    }

    /// Restart for these cases, as their settings say. False: the server was busy (a countdown, a stop or a start
    /// under way), so nothing was decided and they're looked at again.
    fn decide(&self, server: &Server, cases: &[Case], out: &mut Vec<Effect>) -> bool {
        let s = &self.settings;
        let strongest = cases.iter().map(|c| s.action(*c)).max().unwrap_or(Action::Watch);
        let now = strongest == Action::ActNow;
        if strongest == Action::Watch {
            let settings: Vec<String> = cases.iter().map(|c| format!("{c} = \"watch\"")).collect();
            out.push(log(Level::Info, format!("not restarted, as [watchdog] {}", settings.join(", "))));
            return true;
        }
        if s.mode != Mode::Act {
            let when = if now { "now" } else { "after game" };
            out.push(log(Level::Info, format!("would restart ({when}) — [watchdog] mode = \"watch\"")));
            return true;
        }
        if server.phase.is_busy() {
            return false; // mid-flight (a countdown, a stop, a start): looked at again
        }
        if server.phase.is_down() {
            // Stopped by a person or with everything else, waiting out a failed start, or faulted: a restart now would
            // start it again, undo that stop and hold a shutdown up. The case goes with the run it was about.
            out.push(log(Level::Info, "not restarted: it isn't running any more"));
            return true;
        }
        if let Some(planned) = server.planned
            && (!now || planned == When::Now)
        {
            return true; // already planned; only actnow is worth changing a plan for
        }
        let acting: Vec<Case> =
            Case::ALL.into_iter().filter(|c| cases.contains(c) && s.action(*c) != Action::Watch).collect();
        let Some(first) = acting.first() else { return true };
        // Nobody to warn when the server dropped everyone, or when they're stuck on the scoreboard.
        let nobody = (acting.contains(&Case::Dead) && self.drop.is_some_and(|d| d.present == 0))
            || acting.contains(&Case::Stuck);
        if now {
            let emergency = lore::notice_text("emergency").unwrap_or("METROPOLITAN EMERGENCY!");
            out.push(log(Level::Warning, format!("{emergency} Restarting it now: {}", first.reason())));
        }
        out.push(Effect::Restart(Restart {
            when: if now { When::Now } else { When::AfterGame },
            countdown: now.then_some(if nobody { 0 } else { NOW_WARNING }),
            reason: first.reason().to_string(),
            manual: false,
            by: BY.to_string(),
            not_working: acting.iter().any(|case| case.not_working()),
            ..Restart::default()
        }));
        true
    }

    /// The manager's answer to a restart this watchdog asked for: one it couldn't do is said.
    pub fn answered(&mut self, answer: &Answer) -> Vec<Effect> {
        if answer.ok { Vec::new() } else { vec![log(Level::Warning, format!("can't restart: {}", answer.message))] }
    }

    // ---- saying how it is ------------------------------------------------------------------------------------------

    /// How the server is running, in a line: the health line every `report_minutes` (the Python version's `!health`
    /// answered with it; no command asks for it in 0.8.0).
    pub fn summary(&self, server: &Server, now: &Now) -> String {
        let picture = &server.picture;
        if server.phase.is_down() {
            // What it last saw is no use: it isn't running
            return stopped_words(server.phase).to_string();
        }
        let level = self.level;
        let found = self.found.iter().map(|(_, seen)| seen.clone());
        if !picture.connected {
            // Its last players and game are out of date, and "healthy" isn't known
            let first = if level == Health::Healthy { "not answering".to_string() } else { level.to_string() };
            let parts: Vec<String> = [first, "RCON not connected".to_string()].into_iter().chain(found).collect();
            return parts.join(" · ");
        }
        let phase = picture.phase.as_ref().map_or("phase unknown", phase_word);
        let mut parts = vec![
            level.to_string(),
            format!("{} players", picture.players.len()),
            format!("{phase} {}", picture.map.as_deref().unwrap_or("")).trim().to_string(),
        ];
        if let Some(ms) = picture.latency_ms {
            parts.push(format!("RCON {ms:.0} ms"));
        }
        if let Some(age) = picture.status_age {
            parts.push(format!("status {:.0} s old", age.as_secs_f64()));
        }
        let slow = self.samples.iter().filter(|x| now.mono.since(x.at) <= HOUR).count();
        parts.push(format!("slow minutes in the last hour: {slow}"));
        if let Some(frames) = self.frames(now.mono).filter(|frames| !frames.idle()) {
            parts.push(frames.words());
        }
        if let Some(memory) = server.memory_mb.filter(|m| *m > 0.0) {
            parts.push(format!("memory {memory:.0} MB"));
        }
        if let Some((rate, unit)) = &self.upload {
            parts.push(format!("upload {rate} {unit}/s"));
        }
        if !self.found.is_empty() {
            parts.push(self.reasons().join("; "));
        }
        parts.join(" · ")
    }
}

fn distance(a: Mono, b: Mono) -> Duration {
    if a >= b { a.since(b) } else { b.since(a) }
}

/// Whether the player an admission let in is in the console's player list now.
fn on(picture: &Picture, admission: &Admission) -> bool {
    if let Some(number) = admission.number
        && let Some(player) = picture.players.iter().find(|p| p.number == number)
        && (admission.id.is_empty() || player.id == admission.id)
    {
        return true;
    }
    !admission.id.is_empty() && picture.players.iter().any(|p: &Seat| p.id == admission.id)
}

/// The health these cases make: critical if any of them is, degraded if there are any.
pub fn level_of(found: &[(Case, String)]) -> Health {
    if found.iter().any(|(c, _)| c.critical()) {
        Health::Critical
    } else if found.is_empty() {
        Health::Healthy
    } else {
        Health::Degraded
    }
}

/// What the health line says of a server that isn't running.
pub fn stopped_words(phase: Phase) -> &'static str {
    match phase {
        Phase::Faulted => "faulted: it won't start again by itself",
        Phase::Backoff => "waiting to try starting again",
        _ => "stopped",
    }
}

/// The console's word for a game's phase.
pub fn phase_word(phase: &GamePhase) -> &str {
    match phase {
        GamePhase::NoGame => "no_game",
        GamePhase::Playing => "playing",
        GamePhase::Finished => "finished",
        GamePhase::Other(word) => word,
    }
}
