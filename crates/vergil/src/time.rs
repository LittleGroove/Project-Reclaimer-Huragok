//! Times as the staff type them ("30m", "7d"), and as Vergil says them ("30 minutes", "7 days"). Stored as seconds.
//!
//! The hard-won rules (`design/inventory/vergil.md` §5):
//! - **A time of 0 is refused.** It lasts no time, and the server may read a mute or a ban of 0 as one with no end:
//!   a moderator's `!kick X 0m` was a ban for good (audit 2026-11, 5.7).
//! - **"never" is never a time.** `!kick Bravo never camp the spawn` is a kick with a reason; it banned for good,
//!   ranks and all (audit 2026-11, 5.6). Only `perm`, `permanent` and `forever` mean for good.

use std::fmt;

pub const SECOND: u64 = 1;
pub const MINUTE: u64 = 60;
pub const HOUR: u64 = 3_600;
pub const DAY: u64 = 86_400;
pub const WEEK: u64 = 604_800;
/// The longest time kept: 100 years. Every end is now plus a time, so one near what an i64 holds overflowed (the audit
/// of 7 December 2026, A13: a debug build's panic, a release build's end in the past); `perm` is for good.
pub const LONGEST: u64 = 100 * 365 * DAY;

/// Words that mean for good, where a time could go. Not "never" (see the module's docs).
pub const FOR_GOOD: [&str; 3] = ["perm", "permanent", "forever"];

/// Why a time can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeError {
    /// Not digits then one of s, m, h, d or w.
    NotATime(String),
    /// A time of 0.
    NoTime(String),
    /// Longer than the database can keep.
    TooLong(String),
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimeError::NotATime(text) => {
                write!(f, "'{text}' isn't a time; use a number and s, m, h, d or w, like 30m or 7d")
            }
            TimeError::NoTime(text) => write!(f, "{text} lasts no time: give a time like 30m, or none."),
            TimeError::TooLong(text) => write!(f, "{text} is longer than anything can be kept (100 years at most): give a shorter time"),
        }
    }
}

impl std::error::Error for TimeError {}

/// The seconds in one of s, m, h, d or w (either case).
fn unit(c: char) -> Option<u64> {
    match c.to_ascii_lowercase() {
        's' => Some(SECOND),
        'm' => Some(MINUTE),
        'h' => Some(HOUR),
        'd' => Some(DAY),
        'w' => Some(WEEK),
        _ => None,
    }
}

/// Whether a word is written as a time (digits then a unit), whatever its number, 0 included.
pub fn is_time(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(last) = chars.next_back() else { return false };
    let digits = chars.as_str();
    unit(last).is_some() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// A time as typed, in seconds: `30m` is 1800. Refuses what isn't a time, a time of 0, and one longer than
/// [`LONGEST`]. (ASCII digits only: Python's `\d` also took other scripts' digits, which nobody types for a time.)
pub fn parse_time(text: &str) -> Result<u64, TimeError> {
    if !is_time(text) {
        return Err(TimeError::NotATime(text.to_owned()));
    }
    let (digits, last) = text.split_at(text.len() - 1);
    let size = last.chars().next().and_then(unit).unwrap_or(SECOND);
    let seconds = digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(size))
        .filter(|&s| s <= LONGEST)
        .ok_or_else(|| TimeError::TooLong(text.to_owned()))?;
    if seconds == 0 {
        return Err(TimeError::NoTime(text.to_owned()));
    }
    Ok(seconds)
}

/// The largest of day, hour, minute and second that a time is a whole number of. Never weeks: "7d" stays 7 days, as
/// the hosts' lists write them (a list's "2w" reads 14 days).
fn largest_unit(seconds: u64) -> (u64, &'static str, char) {
    [(DAY, "day", 'd'), (HOUR, "hour", 'h'), (MINUTE, "minute", 'm')]
        .into_iter()
        .find(|&(size, _, _)| seconds > 0 && seconds.is_multiple_of(size))
        .unwrap_or((SECOND, "second", 's'))
}

/// A time as players read it: "1 hour", "7 days", "90 minutes".
pub fn describe_time(seconds: u64) -> String {
    let (size, word, _) = largest_unit(seconds);
    let count = seconds / size;
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// A time as the ladder's short form writes it: "1h", "7d", "90m".
pub fn short_time(seconds: u64) -> String {
    let (size, _, letter) = largest_unit(seconds);
    format!("{}{letter}", seconds / size)
}

/// What a command's first word after the player gives as a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    /// No time: the word (if any) starts the reason.
    Nothing,
    /// For this many seconds.
    For(u64),
    /// `perm`, `permanent` or `forever`.
    ForGood,
}

/// Whether a time given on its own (a form's Time box) reads as one: digits and a unit (`30m`), or `perm`,
/// `permanent`, `forever`. One word only: "1 hour" doesn't read (the audit of 7 December 2026, A1).
pub fn reads_as_time(text: &str) -> bool {
    let text = text.trim();
    is_time(text) || FOR_GOOD.iter().any(|word| text.eq_ignore_ascii_case(word))
}

/// A command's words after the player (`!mute Bravo 30m spam`): the time they start with, if any, and the words left
/// (the reason). `["never", "camp", "the", "spawn"]` is no time and all four words; `["0m", "spam"]` is refused.
pub fn time_first<'a, 'w>(words: &'a [&'w str]) -> Result<(Given, &'a [&'w str]), TimeError> {
    let Some((first, rest)) = words.split_first() else { return Ok((Given::Nothing, words)) };
    if is_time(first) {
        return Ok((Given::For(parse_time(first)?), rest));
    }
    if FOR_GOOD.iter().any(|word| first.eq_ignore_ascii_case(word)) {
        return Ok((Given::ForGood, rest));
    }
    Ok((Given::Nothing, words))
}
