//! `[watchdog]` and `[keepalive]`: what each case does and the numbers it's judged by. The defaults are the Python
//! version's, chosen by replaying the live server's logs through it (`replay_watchdog.py`;
//! Project Reclaimer 0.9.8 to 0.9.18, the exports of 16 and 18 October 2026).
//! The settings piece builds them and hands a server's watchdog and keepalive a new copy whenever any of it changes.

use std::fmt;
use std::time::Duration;

use superintendent::FRESH;

/// What a case does when it comes up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// Log it and show it; restart nothing.
    #[default]
    Watch,
    /// Restart after the game (at once when no game is on, or nobody is playing).
    Act,
    /// Restart now, warning players [`crate::NOW_WARNING`] first when there's anyone to warn.
    ActNow,
}

impl Action {
    /// `"watch"`, `"act"`, `"actnow"`.
    pub const fn word(self) -> &'static str {
        match self {
            Action::Watch => "watch",
            Action::Act => "act",
            Action::ActNow => "actnow",
        }
    }

    /// From its word.
    pub fn from_word(word: &str) -> Option<Action> {
        match word {
            "watch" => Some(Action::Watch),
            "act" => Some(Action::Act),
            "actnow" => Some(Action::ActNow),
            _ => None,
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// `[watchdog] mode`: act on the cases as each one's own setting says, or only watch them all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Each case as its own setting says.
    #[default]
    Act,
    /// Every case only watches: it says what it would have done.
    Watch,
}

impl Mode {
    /// `"act"`, `"watch"`.
    pub const fn word(self) -> &'static str {
        match self {
            Mode::Act => "act",
            Mode::Watch => "watch",
        }
    }

    /// From its word.
    pub fn from_word(word: &str) -> Option<Mode> {
        match word {
            "act" => Some(Mode::Act),
            "watch" => Some(Mode::Watch),
            _ => None,
        }
    }
}

/// `[watchdog]`. Every number is 0 or more; a count or a length of 0 turns its case off.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// `"act"`, or `"watch"` for every case.
    pub mode: Mode,
    /// A health line in the log this often (0: never).
    pub report_minutes: u32,
    /// Every player dropped at once.
    pub dead: Action,
    /// A roster loss counts when at least this many players went…
    pub drop_players: u32,
    /// …and at least this share of those who were on…
    pub drop_share: f64,
    /// …and no more than this many were left.
    pub drop_left: u32,
    /// Players keep trying to get in, and nobody does.
    pub no_joins: Action,
    /// This many different players trying (0: never checked)…
    pub no_joins_connections: u32,
    /// …in this many minutes, and none of them got in.
    pub no_joins_minutes: u32,
    /// On the scoreboard after a game, with players waiting.
    pub stuck: Action,
    /// This long (0: never checked).
    pub stuck_minutes: u32,
    /// Falling behind for a good share of several minutes.
    pub slow: Action,
    /// A minute is slow when this share of it was falling behind…
    pub slow_share: f64,
    /// …and this many of the last `slow_window_minutes` were slow (0: never checked).
    pub slow_minutes: u32,
    /// The minutes `slow_minutes` are counted in.
    pub slow_window_minutes: u32,
    /// Falling behind nearly all the time, minutes on end.
    pub very_slow: Action,
    /// This share of each minute falling behind…
    pub very_slow_share: f64,
    /// …this many minutes in a row (0: never checked).
    pub very_slow_minutes: u32,
    /// The server program using more than `memory_mb`, having grown past it.
    pub memory: Action,
    /// MB of 1,048,576 bytes, its whole process tree, as Task Manager counts it (0: never checked).
    pub memory_mb: u64,
    /// The computer's free memory under this many MB is said, once, until it's back over 1.1 times it (P28;
    /// [`crate::FreeMemory`]); 0: never checked. One for the whole computer, not each server.
    pub min_free_mb: u64,
    /// `[restarts] min_uptime_seconds`: a run settles this long after it starts. Before that its memory and frames
    /// are a fresh server's, loading its maps, and don't count.
    pub min_uptime_seconds: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Act,
            report_minutes: 15,
            dead: Action::ActNow,
            drop_players: 8,
            drop_share: 0.5,
            drop_left: 0,
            no_joins: Action::ActNow,
            no_joins_connections: 3,
            no_joins_minutes: 5,
            stuck: Action::ActNow,
            stuck_minutes: 3,
            // A full server is slow anyway, and a restart doesn't make it faster: replayed against the live server's
            // log (0.9.8 to 0.9.18, October 2026), the frame cases would have restarted it mid-game 372 times
            slow: Action::Watch,
            slow_share: 0.25,
            slow_minutes: 3,
            slow_window_minutes: 5,
            very_slow: Action::Watch,
            very_slow_share: 0.9,
            very_slow_minutes: 3,
            // Decided 2 Nov 2026: memory warns unless it's turned on
            memory: Action::Watch,
            memory_mb: 0,
            // ONI RCON's limit (`design/oni-rcon/06`): about one more server's room
            min_free_mb: 1024,
            min_uptime_seconds: 900,
        }
    }
}

impl Settings {
    /// Every case `mode = "watch"` leaves as it is, but only watching.
    pub fn watching() -> Settings {
        Settings { mode: Mode::Watch, ..Settings::default() }
    }

    /// What each case does, as set.
    pub fn action(&self, case: crate::Case) -> Action {
        use crate::Case;
        match case {
            Case::Dead => self.dead,
            Case::NoJoins => self.no_joins,
            Case::Stuck => self.stuck,
            Case::Slow => self.slow,
            Case::VerySlow => self.very_slow,
            Case::Memory => self.memory,
        }
    }

    /// What's wrong with these settings, in the host's words (empty when nothing is). The settings piece refuses a
    /// value with a problem.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (key, share) in [
            ("drop_share", self.drop_share),
            ("slow_share", self.slow_share),
            ("very_slow_share", self.very_slow_share),
        ] {
            if !(0.0..=1.0).contains(&share) {
                problems.push(format!("{key} is a share of a minute or of the players: 0 to 1"));
            }
        }
        problems
    }
}

/// `[keepalive]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeepaliveSettings {
    /// status.json and the console both quiet this long: hung. Never below what the server can be judged by
    /// ([`hang_floor`]): a lower setting is raised to it, and `check` says so.
    pub hang_seconds: u64,
    /// How often it looks.
    pub check_seconds: u64,
    /// Restart a hung server (false: only say so).
    pub act: bool,
}

impl Default for KeepaliveSettings {
    fn default() -> KeepaliveSettings {
        KeepaliveSettings { hang_seconds: 180, check_seconds: 10, act: true }
    }
}

/// Project Reclaimer 0.10.9 rewrites status.json when anything changes and about once a minute otherwise (measured
/// on the beta.2 tests, 25 November 2026). Until a server's own writes have been measured, this is its cadence.
pub const KNOWN_CADENCE: Duration = Duration::from_secs(60);

/// The shortest hang that can be told apart from a quiet spell, for a server that writes status.json every `cadence`
/// (as measured: [`crate::Cadence::every`]; `None` before it's known): two and a half of its writes, and never under
/// [`FRESH`] (150 s, the same wait that tells everything else a server is gone: X1). With 0.10.9's minute that's 150 s.
pub fn hang_floor(cadence: Option<Duration>) -> Duration {
    let cadence = cadence.unwrap_or(KNOWN_CADENCE);
    FRESH.max(cadence.saturating_mul(5) / 2)
}

impl KeepaliveSettings {
    /// The hang it judges by: `hang_seconds`, raised to [`hang_floor`] if it's under it (X2: a limit the host can
    /// set can't go below what the program can meet).
    pub fn hang(&self, cadence: Option<Duration>) -> Duration {
        Duration::from_secs(self.hang_seconds).max(hang_floor(cadence))
    }

    /// What's wrong with these settings, in the host's words. The settings piece refuses a value with a problem.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.check_seconds < 1 {
            problems.push(format!("keepalive.check_seconds must be at least 1, not {}", self.check_seconds));
        }
        problems
    }

    /// What `check` warns about, and Huragok starts all the same (X2): a `hang_seconds` under what the server can be
    /// judged by, said with the number used instead.
    pub fn warnings(&self, cadence: Option<Duration>) -> Vec<String> {
        let floor = hang_floor(cadence);
        if Duration::from_secs(self.hang_seconds) >= floor {
            return Vec::new();
        }
        let every = cadence.unwrap_or(KNOWN_CADENCE).as_secs();
        let measured = if cadence.is_some() {
            "as measured on this server"
        } else {
            "Project Reclaimer 0.10.9, measured 25 November 2026"
        };
        vec![format!(
            "keepalive.hang_seconds = {} is under what a server can be judged by: it writes status.json about every \
             {every} s ({measured}), so a quiet spell would look like a hang. {} s is used instead",
            self.hang_seconds,
            floor.as_secs()
        )]
    }
}
