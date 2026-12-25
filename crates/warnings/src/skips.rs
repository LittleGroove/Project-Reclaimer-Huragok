//! Games the server couldn't play (0.10.6 and later), as its console and its server.log say them (the Python
//! version's `PlaysWatch._on_skip` and `filehealth._skip_finding`): each a "seen" warning keyed by its game, said once
//! however many of its lines say it.
//!
//! - A game skipped for a while lasts that while and five minutes more; one skipped from now on, no game playable or
//!   a game passed over lasts until the program itself starts again (Huragok starting it: its supervisor keeps its
//!   skips through its game's own restarts, the beta.2 tests); a retry, a failed load or a console game that failed
//!   lasts 30 minutes.
//! - A game skipped (or found unplayable) ends its retries and failed loads; its skip's end ends everything about it.
//! - 0.10.9's supervisor gives a playlist's game by its number ("its game 1"): it's named by the game's own line about
//!   its failed load just before, else "game 1 of its playlist", never "1" alone.

use serverlog::{GameSkip, SkipKind};

use crate::checks::Finding;

/// A retry, a failed load or a console game that failed: said this long.
pub const PASSING: i64 = 30 * 60;
/// A skip for a while is said this much longer than the while.
pub const SKIP_GRACE: i64 = 5 * 60;
/// A failed load named by the game's own line is taken for the supervisor's "game <n>" this long after.
pub const NAMED_WITHIN: i64 = 120;

/// Every rule a game skip raises.
pub const RULES: [&str; 7] = [
    "plays-game-skipped",
    "plays-game-unplayable",
    "plays-nothing-playable",
    "plays-game-passed-over",
    "plays-game-retried",
    "plays-game-load-failed",
    "plays-console-game-failed",
];

/// What the program itself starting again ends (Huragok starting it, never its game's own restart): every skip,
/// which it keeps in memory, and a refused reload, since it reads its files afresh.
pub const ENDED_BY_A_START: [&str; 8] = [
    "plays-game-skipped",
    "plays-game-unplayable",
    "plays-nothing-playable",
    "plays-game-passed-over",
    "plays-game-retried",
    "plays-game-load-failed",
    "plays-console-game-failed",
    "plays-reload-refused",
];

/// What a skip does to the warnings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A warning, raised or kept up to date.
    Set(Finding),
    /// These rules' warnings about this game (its key), cleared.
    Clear {
        /// The rules.
        rules: Vec<&'static str>,
        /// The game's key.
        key: String,
    },
}

/// One server's skips: only what's needed to name a game its supervisor gives by number.
#[derive(Clone, Debug, Default)]
pub struct Skips {
    failed: Option<(String, i64)>,
}

/// `30 minutes` -> 1800; `None` for what this can't read (the Python version's `skip_seconds`).
pub fn skip_seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let number: f64 = digits.parse().ok()?;
    let unit = text[digits.len()..].trim_start().to_lowercase();
    let scale = if unit.starts_with('h') {
        3600.0
    } else if unit.starts_with('m') {
        60.0
    } else if unit.starts_with('s') {
        1.0
    } else {
        return None;
    };
    Some((number * scale) as i64)
}

fn rule_of(what: SkipKind) -> Option<&'static str> {
    Some(match what {
        SkipKind::Skipped => "plays-game-skipped",
        SkipKind::Unplayable => "plays-game-unplayable",
        SkipKind::Retry => "plays-game-retried",
        SkipKind::LoadFailed => "plays-game-load-failed",
        SkipKind::NonePlayable => "plays-nothing-playable",
        SkipKind::Outside => "plays-console-game-failed",
        SkipKind::NoResults => "plays-game-passed-over",
        SkipKind::SkipEnded => return None,
    })
}

/// A game's key: its name, any case.
pub fn key_of(game: &str) -> String {
    game.trim().to_lowercase()
}

impl Skips {
    /// One line about a game it couldn't play, heard `at` (seconds since 1970; `clock` is that time of day as said).
    pub fn heard(&mut self, skip: &GameSkip, at: i64, clock: &str) -> Vec<Act> {
        let mut game = skip.game.trim().to_string();
        if game.is_empty() {
            return Vec::new();
        }
        if game.chars().all(|c| c.is_ascii_digit()) {
            game = match &self.failed {
                Some((named, when)) if at - when <= NAMED_WITHIN => named.clone(),
                _ => format!("game {game} of its playlist"),
            };
        }
        let key = key_of(&game);
        let Some(rule) = rule_of(skip.what) else {
            // Its skip ran out: it's drawn again, and nothing about it stands
            return vec![Act::Clear { rules: RULES.to_vec(), key }];
        };
        if skip.what == SkipKind::LoadFailed && !skip.game.trim().chars().all(|c| c.is_ascii_digit()) {
            self.failed = Some((game.clone(), at));
        }
        let until = match skip.what {
            SkipKind::Skipped => skip.skip.as_deref().and_then(skip_seconds).map(|seconds| at + seconds + SKIP_GRACE),
            SkipKind::Retry | SkipKind::LoadFailed | SkipKind::Outside => Some(at + PASSING),
            _ => None,
        };
        let finding = Finding::new(rule)
            .key(if skip.what == SkipKind::NonePlayable { String::new() } else { key.clone() })
            .field("game", game)
            .field("reason", skip.reason.clone().filter(|r| !r.trim().is_empty()).unwrap_or_else(|| "no reason given".into()))
            .field("at", clock)
            .field("times", skip.times.map_or_else(|| "?".to_string(), |times| times.to_string()))
            .field("skip", skip.skip.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "a while".into()))
            .until(until);
        let mut acts = Vec::new();
        if matches!(skip.what, SkipKind::Skipped | SkipKind::Unplayable) {
            // Its retries and failed loads are over: it's skipped now
            acts.push(Act::Clear { rules: vec!["plays-game-retried", "plays-game-load-failed"], key });
        }
        acts.push(Act::Set(finding));
        acts
    }
}
