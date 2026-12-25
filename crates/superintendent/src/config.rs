//! What a manager is set up with: Huragok's own settings for the server (`[restarts]`, autostart, the daily restart)
//! and the few facts from its `dedicated.toml` the machine says to the host (its ports, the file's name, mistakes
//! that keep it from starting). The settings piece builds it and sends a new one whenever any of it changes.

use crate::clock::DailyTime;

/// `[restarts]`: warnings, crashes, FAULTED. The defaults are the Python version's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restarts {
    /// The countdown's warnings, in seconds before it happens.
    pub warn_seconds: Vec<u64>,
    /// The notice once a game has ended, for a restart "after this game".
    pub after_game_seconds: u64,
    /// The wait after each failed start in a row; the last repeats. Empty means `[5]`.
    pub backoff_seconds: Vec<u64>,
    /// A run this long clears the failures before it; dying sooner counts as a failed start.
    pub good_run_seconds: u64,
    /// Failed starts in a row before FAULTED.
    pub max_failures: u32,
    /// FAULTED is a pause: one more try after each of these many minutes in turn (the last repeats). Empty: it waits
    /// for a person.
    pub faulted_retry_minutes: Vec<u64>,
    /// A started server's console must answer within this.
    pub ready_seconds: u64,
    /// A countdown ends once nobody has been on for this long.
    pub empty_seconds: u64,
}

impl Default for Restarts {
    fn default() -> Restarts {
        Restarts {
            warn_seconds: vec![300, 180, 60, 30],
            after_game_seconds: 15,
            backoff_seconds: vec![5, 10, 30, 60, 300],
            good_run_seconds: 600,
            max_failures: 5,
            faulted_retry_minutes: vec![30, 60],
            ready_seconds: 300,
            empty_seconds: 10,
        }
    }
}

/// Everything one manager is set up with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Started when Huragok starts, and kept up.
    pub autostart: bool,
    /// A restart every day at this local time, after the game in progress.
    pub daily_restart: Option<DailyTime>,
    /// `[restarts]`.
    pub restarts: Restarts,
    /// `[process] stop_timeout`: how long a clean stop gets before the process is ended.
    pub stop_timeout_seconds: u64,
    /// Its game port (UDP), from its `dedicated.toml`.
    pub game_port: u16,
    /// Its console's port (TCP); the same as the game port unless set apart.
    pub rcon_port: u16,
    /// The name of the file its `[[server]]` block is in, for what the host is told to change.
    pub config_file: String,
    /// Mistakes in its settings it can't start with.
    pub errors: Vec<String>,
    /// Who the Superintendent is to players and in the history (`name` in Huragok's settings).
    pub name: String,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            autostart: true,
            daily_restart: None,
            restarts: Restarts::default(),
            stop_timeout_seconds: 30,
            game_port: 0,
            rcon_port: 0,
            config_file: "dedicated.toml".into(),
            errors: Vec::new(),
            name: "Superintendent".into(),
        }
    }
}

impl Config {
    /// What's wrong with these settings, in the host's words (empty when nothing is). The settings piece refuses a
    /// value with a problem.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.restarts.faulted_retry_minutes.contains(&0) {
            // A retry every few seconds is the very thrashing FAULTED stops.
            problems.push(
                "restarts.faulted_retry_minutes must be a list of minutes, each 1 or more, like [30, 60] (the last \
                 repeats; [] waits for a person)"
                    .to_string(),
            );
        }
        problems
    }
}
