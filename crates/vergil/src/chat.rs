//! What Vergil keeps about one player's chat for moments (the Python version's `AutoMod.chat`): their last few lines,
//! so a word split over lines sent close together is still caught, and when they were last struck or reported, so a
//! burst of lines is one strike.
//!
//! ```text
//!   let heard = memory.hear(&matcher, now, text, split)?;     // the line, or the lines before it and it, caught
//!   if memory.held(now, only_reports, cooldown) { return }    // a burst: one strike (or one report) for it
//!   …act…;  memory.struck(now)  or  memory.reported(now)
//! ```
//!
//! The rules it keeps:
//! - **A word split over lines** sent within `split` of each other is caught (`test_split_lines_and_exemptions`). Up
//!   to three lines are kept, and only lines that caught nothing; a catch clears them.
//! - **Lines within `cooldown` of a strike are one strike** (`test_lines_close_together_are_one_strike_by_default`).
//! - **A report doesn't hold up a strike**: reports have their own timer, or a word that only reports would buy
//!   `cooldown` of free slurs (audit 2026-11, 5.4).
//! - **The new line is always looked at.** The Python version cut the earlier lines and the new one, joined, to 600
//!   characters, so after a long line the new one was never reached (`automod.py:201`, `matcher.py:64`). Here only the
//!   earlier lines' last 600 characters go before it.
//!
//! Times are the monotonic clock's (X11): nothing here is stored.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::matcher::{Hit, Matcher};
use crate::text::{MAX_LENGTH, collapse_runs};

/// Lines kept for a word split over them.
const KEPT_LINES: usize = 3;
/// What's kept about a player only matters for moments: after this long with nothing new, the caller may drop it
/// (X5; the Python version's `forget_the_past`).
pub const FORGET_AFTER: Duration = Duration::from_secs(3600);
/// A player's report or call quoting a listed word goes unstruck at most once this often: a line starting `!report`
/// is still chat everyone reads, so it mustn't be a way round the word list, line after line.
pub const QUOTED_EVERY: Duration = Duration::from_secs(60);

struct Said {
    at: Instant,
    raw: String,
    normal: String,
}

/// A line (or lines) that caught something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    /// One hit per rule caught, in the rules' order.
    pub hits: Vec<Hit>,
    /// What was said: the line, or for a split word the lines, joined by " / ".
    pub evidence: String,
}

/// One player's chat, as Vergil keeps it for moments.
#[derive(Default)]
pub struct ChatMemory {
    lines: VecDeque<Said>,
    last_strike: Option<Instant>,
    last_report: Option<Instant>,
    last_quoted: Option<Instant>,
}

impl ChatMemory {
    pub fn new() -> ChatMemory {
        ChatMemory::default()
    }

    /// A line of chat at `now`: what it caught, alone or as the end of the lines before it sent within `split`.
    pub fn hear(&mut self, matcher: &Matcher, now: Instant, text: &str, split: Duration) -> Option<Heard> {
        let normal = matcher.normal(text);
        let mut hits = matcher.find_normal(&normal, 0);
        let mut evidence = text.to_owned();
        if hits.is_empty() {
            let earlier: Vec<&Said> =
                self.lines.iter().filter(|said| now.saturating_duration_since(said.at) <= split).collect();
            if !earlier.is_empty() {
                let prefix: Vec<char> =
                    earlier.iter().map(|said| said.normal.as_str()).collect::<Vec<_>>().join(" ").chars().collect();
                let prefix: String = prefix[prefix.len().saturating_sub(MAX_LENGTH)..].iter().collect();
                let (joined, from) = joined(&prefix, &normal);
                hits = matcher.find_normal(&joined, from);
                evidence = earlier.iter().map(|said| said.raw.as_str()).chain([text]).collect::<Vec<_>>().join(" / ");
            }
        }
        if self.lines.len() == KEPT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(Said { at: now, raw: text.to_owned(), normal });
        if hits.is_empty() {
            return None;
        }
        self.lines.clear();
        Some(Heard { hits, evidence })
    }

    /// Whether a catch at `now` is part of a burst already acted on: within `cooldown` of the last strike, or for a
    /// catch whose every rule only reports, of the last report.
    pub fn held(&self, now: Instant, only_reports: bool, cooldown: Duration) -> bool {
        let last = if only_reports { self.last_report } else { self.last_strike };
        last.is_some_and(|last| now.saturating_duration_since(last) < cooldown)
    }

    /// A strike was given at `now`.
    pub fn struck(&mut self, now: Instant) {
        self.last_strike = Some(now);
    }

    /// A report was made at `now`.
    pub fn reported(&mut self, now: Instant) {
        self.last_report = Some(now);
    }

    /// A report or a call for an admin quoting a listed word at `now`: whoever's telling the staff isn't struck for
    /// what they're reporting, once [`QUOTED_EVERY`] at most (true when this one goes unstruck).
    pub fn quoting(&mut self, now: Instant) -> bool {
        if self.last_quoted.is_some_and(|last| now.saturating_duration_since(last) < QUOTED_EVERY) {
            return false;
        }
        self.last_quoted = Some(now);
        true
    }

    /// The last thing kept, if anything: once it's [`FORGET_AFTER`] old, nothing kept matters any more.
    pub fn last_seen(&self) -> Option<Instant> {
        [self.lines.back().map(|said| said.at), self.last_strike, self.last_report, self.last_quoted].into_iter().flatten().max()
    }
}

/// The earlier lines, a space, then this one, as the matcher reads them (runs cut to two across the join too), and
/// the character where this one starts.
fn joined(prefix: &str, line: &str) -> (String, usize) {
    let head = format!("{prefix} ");
    let all = collapse_runs(&format!("{head}{line}"));
    // A run across the join may have taken this line's first characters: it starts where the head's characters end.
    let from = collapse_runs(&head).chars().count().min(all.chars().count());
    (all, from)
}
