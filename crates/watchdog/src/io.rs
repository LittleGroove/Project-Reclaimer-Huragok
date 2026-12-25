//! What the watchdog and the keepalive are shown ([`Server`], [`Picture`]) and what they ask for ([`Effect`]).

use std::fmt;
use std::time::Duration;

use superintendent::{GamePhase, Level, Manager, Mono, Now, Phase, Restart, When};

/// One of the watchdog's cases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Case {
    /// Every player dropped at once.
    Dead,
    /// Different players keep trying to get in and none of them does, while there's room.
    NoJoins,
    /// On the scoreboard after a game with players waiting.
    Stuck,
    /// Falling behind for a good share of several minutes.
    Slow,
    /// Falling behind nearly all the time, minutes on end.
    VerySlow,
    /// Using more memory than set, having grown past it.
    Memory,
}

impl Case {
    /// Every case, in the order the strongest is picked from and the first reason is said.
    pub const ALL: [Case; 6] = [Case::Dead, Case::NoJoins, Case::Stuck, Case::Slow, Case::VerySlow, Case::Memory];

    /// Its setting's name: `"dead"`, `"no_joins"`…
    pub const fn word(self) -> &'static str {
        match self {
            Case::Dead => "dead",
            Case::NoJoins => "no_joins",
            Case::Stuck => "stuck",
            Case::Slow => "slow",
            Case::VerySlow => "very_slow",
            Case::Memory => "memory",
        }
    }

    /// What players read when the server restarts for it.
    pub const fn reason(self) -> &'static str {
        match self {
            Case::Dead => "the server dropped its players",
            Case::NoJoins => "nobody can join",
            Case::Stuck => "the game is stuck",
            Case::Slow | Case::VerySlow => "the server is struggling",
            Case::Memory => "the server is using too much memory",
        }
    }

    /// Shown as critical; the others as degraded.
    pub const fn critical(self) -> bool {
        matches!(self, Case::Dead | Case::NoJoins | Case::Stuck | Case::VerySlow)
    }

    /// Nobody can play on it: it dropped everyone, nobody can join, or it's stuck after a game. A restart for one of
    /// these is for a server that isn't working (`superintendent::Restart::not_working`: should `dedicated check`
    /// refuse its settings, it's stopped rather than left as it is; decided 22 December 2026). A server
    /// very slow is still played on, and stays protected from a broken file (P1).
    pub const fn not_working(self) -> bool {
        matches!(self, Case::Dead | Case::NoJoins | Case::Stuck)
    }
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// How a server is doing, as the watchdog sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Health {
    /// No case applies.
    #[default]
    Healthy,
    /// Only cases that aren't critical.
    Degraded,
    /// Dead, nobody can join, stuck or very slow.
    Critical,
}

impl Health {
    /// `"healthy"`, `"degraded"`, `"critical"`.
    pub const fn word(self) -> &'static str {
        match self {
            Health::Healthy => "healthy",
            Health::Degraded => "degraded",
            Health::Critical => "critical",
        }
    }
}

impl fmt::Display for Health {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// A player on the server, as the console's player list (or status.json) has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    /// Their number on the server.
    pub number: u32,
    /// Their player ID (0.9) or network key (0.10), lower case; empty when not known.
    pub id: String,
}

impl Seat {
    /// Player `number`, known by `id`.
    pub fn new(number: u32, id: &str) -> Seat {
        Seat { number, id: id.to_lowercase() }
    }
}

/// The live picture of a server, as its console (or, with no console, its status.json) last said it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// Its console is signed in (with no console: its status.json is fresh, written by a process that runs).
    pub connected: bool,
    /// Its players have been read since the console connected: before that an empty list says nothing.
    pub players_known: bool,
    /// Who's on.
    pub players: Vec<Seat>,
    /// How many it takes, when said.
    pub max_players: Option<u32>,
    /// Where its game is.
    pub phase: Option<GamePhase>,
    /// Since when, on the monotonic clock.
    pub phase_since: Option<Mono>,
    /// Its map, when said.
    pub map: Option<String>,
    /// How long its console takes to answer.
    pub latency_ms: Option<f64>,
    /// How old its status.json was at the last read.
    pub status_age: Option<Duration>,
}

/// A server as the watchdog judges it: its manager's view, the live picture, and what it uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// Its phase (busy, down, up).
    pub phase: Phase,
    /// The restart planned for it, if any.
    pub planned: Option<When>,
    /// How long this run has been up (`None`: not known, which counts as settled).
    pub uptime: Option<Duration>,
    /// The live picture.
    pub picture: Picture,
    /// Memory its whole process tree uses now, in MB of 1,048,576 bytes (`None`: not measured).
    pub memory_mb: Option<f64>,
}

impl Server {
    /// A server running, settled, with this picture.
    pub fn running(picture: Picture) -> Server {
        Server { phase: Phase::Running, planned: None, uptime: None, picture, memory_mb: None }
    }

    /// From its manager, at `now`.
    pub fn of(manager: &Manager, now: &Now, picture: Picture, memory_mb: Option<f64>) -> Server {
        Server {
            phase: manager.phase(),
            planned: manager.planned().map(|plan| plan.when),
            uptime: manager.uptime_at(now),
            picture,
            memory_mb,
        }
    }
}

/// What the rest of Huragok hears from the watchdog and the keepalive.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The server's health changed (`watchdog.health`).
    Health {
        /// Now.
        level: Health,
        /// Before.
        previous: Health,
        /// What was seen, a line each.
        reasons: Vec<String>,
    },
    /// It stopped responding: its status.json and its console both quiet (`server.hung`).
    Hung {
        /// How old its status.json was, when known.
        status_age: Option<Duration>,
    },
    /// It responds again (`server.recovered`).
    Recovered,
    /// F1: it was restarted again and again (`server.restart_loop`): an alert, in the GUI and on Discord. It keeps
    /// being restarted.
    RestartLoop {
        /// Automatic restarts in the last hour.
        count: usize,
    },
    /// The restarts have calmed down (`server.restart_loop_over`).
    RestartLoopOver {
        /// Automatic restarts in the last hour now.
        count: usize,
    },
}

impl Event {
    /// The name the rest of Huragok knows it by (the Python version's bus names where it had them).
    pub const fn name(&self) -> &'static str {
        match self {
            Event::Health { .. } => "watchdog.health",
            Event::Hung { .. } => "server.hung",
            Event::Recovered => "server.recovered",
            Event::RestartLoop { .. } => "server.restart_loop",
            Event::RestartLoopOver { .. } => "server.restart_loop_over",
        }
    }
}

/// What the caller must do, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Ask the server's manager for this restart (`superintendent::Request::Restart`); hand its answer back
    /// ([`crate::Watchdog::answered`], [`crate::Keepalive::answered`]).
    Restart(Restart),
    /// Something came up: judge the server again now ([`crate::Watchdog::judge`]), not at the next minute.
    Judge,
    /// Tell the rest of Huragok.
    Event(Event),
    /// A log line, the Superintendent's, for this server.
    Log {
        /// How much it matters.
        level: Level,
        /// The line.
        text: String,
    },
}

pub(crate) fn log(level: Level, text: impl Into<String>) -> Effect {
    Effect::Log { level, text: text.into() }
}
