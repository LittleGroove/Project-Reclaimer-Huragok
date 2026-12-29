// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Vergil, Huragok's moderator. Its first piece is the word matcher, word rules as data, and the strike ladder,
//! ported from the Python version's `players/automod/` (`matcher.py`, `rules.py`, the ladder in `automod.py`) and
//! `core/text.py`, with what it learned (`design/inventory/vergil.md` §5, `design/carry-over.md`). The second,
//! [`engine`], acts on every server: the in-game commands and their ranks, the ledger, what's in force, mutes, strikes,
//! names at join, votes, the voice toggles, findings, team balance and the event rules.
//!
//! ```text
//!   let rules = RuleSet::load(rows);                       // the rules that are fine; each other left out, and why
//!   let rules = rules.edit(new_rows)?;                     // refused if it brings a new problem: the old ones stay
//!   let chat = Matcher::chat(&rules);
//!   chat.find("you b4dw0rd") -> Vec<Hit>                   // one per rule caught: its id, the word, what, where
//!   memory.hear(&chat, now, line, split) -> Option<Heard>  // a word split over lines; memory.held(…) for a burst
//!   choose(&rules, &hits, |rule| live_strikes(&rows, rule, now, forget, dry)) -> Option<Choice>
//!   rule.next(previous) -> Next::Report | Next::Strike { number, does, then }
//!   rule.ladder() -> ["1st: muted for 1 day", "2nd and after: kicked for 1 hour"]
//!   NameCheck::new(&banned, &rules, Some(NameMatch::Anywhere), allowed).judge(name) -> NameVerdict
//!   time_first(&["never", "camp"]) -> (Given::Nothing, ["never", "camp"]);  parse_time("0m") -> Err(NoTime)
//! ```
//!
//! The decisions are pure: no clock but the one passed in, no database (the rows come in as values), no sleeps. The
//! database is at one edge ([`book`]) and the consoles at the other ([`engine`]'s jobs, which the service carries out).
//!
//! - [`text`]: text as Vergil compares it, and Python's own character tests, exactly as the Python version read them.
//! - [`matcher`]: listed words found through disguises, fast however long the line.
//! - [`rules`]: `word_rules` and `word_rule_steps` as values, with what's refused.
//! - [`ladder`]: the next step from the strikes that still count, the heaviest of several, and the ladder in words.
//! - [`chat`]: one player's last lines and timers: split words, and a burst as one strike.
//! - [`names`]: banned names, and names with a listed word in them.
//! - [`time`]: times as typed and as said; 0 refused, "never" a reason.
//! - [`search`]: players found by what's typed: fields (`tag:`, `team:`, `server:`, `id:`) and a typo or two.
//! - [`vpn`]: who may join through a VPN anyway, and why an address can't join, as 0.10.12 says.
//! - [`mute`]: what a mute silences (voice, text or both) and shadow mutes, as Project Reclaimer 0.10.12 takes them.
//! - [`findings`]: what Vergil notices for staff to look at (D35): calls and accusations in chat by their shape, kick
//!   votes, kill bursts and rates, the anti-cheat's reports.
//! - [`balance`]: team balance (D44, P19): a head-count gap of 2 held for a minute, evened one player at a time.
//! - [`event_rules`]: WHEN / ONLY IF / THEN rules (D36): the rule as data, its trigger, conditions and steps, and what's
//!   refused.
//! - [`command`]: the in-game commands, their default ranks and how a line is read as one; [`rank`]: the ranks and who
//!   may do what; [`find`]: whom a command means; [`tag`]: how a player is written.
//! - [`action`]: what the ledger records; [`echo`]: a server's announcements matched one for one to what was sent
//!   (X12); [`who`]: who the server says acted; [`ladder_text`]: a ladder as `!banword` takes it.
//! - [`book`]: Vergil's tables in the one database; [`engine`]: Vergil acting, on every server.

pub mod action;
pub mod balance;
pub mod book;
pub mod chat;
pub mod command;
pub mod echo;
pub mod engine;
pub mod event_rules;
pub mod find;
pub mod findings;
pub mod ladder;
pub mod ladder_text;
pub mod matcher;
pub mod mute;
pub mod names;
pub mod rank;
pub mod rules;
pub mod search;
mod tables;
pub mod tag;
pub mod text;
pub mod time;
pub mod vpn;
pub mod who;

pub use chat::{ChatMemory, Heard};
pub use ladder::{Choice, Forget, Next, StrikeRow, choose, live_strikes, ordinal};
pub use matcher::{Entry, Hit, Matcher, Mode, NameMatch};
pub use mute::{MuteHow, MuteKind};
pub use names::{BannedName, NameCheck, NameVerdict};
pub use rules::{Does, LeftOut, Problem, RuleId, RuleSet, Step, WordRule};
pub use time::{Given, TimeError, describe_time, parse_time, short_time, time_first};
pub use book::Book;
pub use engine::{
    AppealNote, Answer, Ask, BotAsk, BotCommand, Clock, Cx, Down, Effect, Job, Level, Line, LocalReply, Member, Mode as VergilMode, NoFiles, RankChange, RestartAsk, RolesPut, RuleAnswer,
    RuleBy, RuleEdit, RuleShown, RulesView, RunShown, ServerFiles, ServerRoles, ServerShown, Settings, Trial, Tried, Vergil, VoiceFile, confirm_why, gate_note, rules_view,
    rules_view_at, CounterShown, GATE_LINES, MarkShown, STORE_SHOWN,
    server_mode,
};
pub use rank::Rank;

impl Matcher {
    /// The rules' words, as they catch chat.
    pub fn chat(rules: &RuleSet) -> Matcher {
        Matcher::new(Mode::Chat, rules.rules().iter().map(WordRule::entry))
    }

    /// The words of the rules that catch names, as they catch them.
    pub fn names(rules: &RuleSet, how: NameMatch) -> Matcher {
        Matcher::new(Mode::Names(how), rules.rules().iter().filter(|r| r.match_names).map(WordRule::entry))
    }
}
