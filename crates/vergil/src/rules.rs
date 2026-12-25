//! Word rules as data: a row of `word_rules` and its `word_rule_steps` (C3 in `design/02-inventory.md`). Each rule
//! has a stable id, a name, its words, and an explicit list of steps; strikes point at the id, so renaming or
//! reordering rules never orphans them.
//!
//! **Steps.** Each step says what a strike does from strike number `from` on, until the next step's `from`; the last
//! step goes on for good. "mute 10m, mute 1h, kick 1d, ban" is four steps from 1, 2, 3 and 4. Strikes in a row that
//! do the same are one step, so a ban after a thousand kicks is two rows, not a thousand and one:
//! `[(1, kick), (1001, ban)]`. A rule that only reports (`report_only`) has no steps: no strike, nothing in game, a
//! ticket for the staff.
//!
//! **What's refused** ([`Problem`]): a word of only invisible characters (it would catch almost every line), a word
//! of only stars, exceptions with nothing to catch, a name that isn't one short word or is `name`, two rules with one
//! name, steps out of order or not starting at the first strike, a time of 0 (the server may read it as no end), a
//! step after the ban (a ban is for good), a mute for a time after a mute for good (as Python's "perm can only be
//! the last mute"), and steps on a rule that only reports or none on one that doesn't.
//!
//! **A rule that's refused is left out, never the whole list** ([`RuleSet::load`]): the others stay in force, and it
//! keeps its id and place. **An edit that brings a new problem keeps the rules in force** ([`RuleSet::edit`]); one
//! already left out doesn't hold up an edit to the others (the simulation's finding 2, 26 October; audit 2026-11,
//! 5.13).

use std::fmt;

use crate::matcher::Entry;
use crate::text::{is_alnum, lines_of, normalise, strip};
use crate::time::{describe_time, short_time};

/// A rule's id: `word_rules.id`.
pub type RuleId = i64;

/// `!strike <player> name` bans a player's name, so no rule may be called that.
pub const NAME_STRIKE: &str = "name";

/// What one strike does. The ladder climbs mute, shadow mute, kick, ban (decided 3 December 2026: the automatic
/// ladder becomes mute, shadow mute, kick, ban).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    /// Muted for this many seconds: nobody hears their voice or reads their chat, and they stay in the game.
    Mute(u64),
    MuteForGood,
    /// Shadow-muted for this many seconds: muted, but never told (what they say looks sent to them), and nothing
    /// about it said in game.
    ShadowMute(u64),
    ShadowMuteForGood,
    /// Off every server for this long (the server's timed ban underneath: anything timed is a kick), or `None`: the
    /// server's own kick (out 10, 30, 60, then 120 minutes).
    Kick(Option<u64>),
    /// Kicked (`None`: the server's own kick), then muted once they're back for `mute` seconds (`None`: for good).
    KickThenMute { kick: Option<u64>, mute: Option<u64> },
    /// Banned for good: a ban is for good, and nothing comes after it.
    Ban,
}

impl Does {
    /// What players read: "kicked for 1 hour, then muted for good".
    pub fn describe(&self) -> String {
        let muted = |mute: Option<u64>| match mute {
            Some(t) => format!("muted for {}", describe_time(t)),
            None => "muted for good".to_owned(),
        };
        match *self {
            Does::Mute(t) => muted(Some(t)),
            Does::MuteForGood => muted(None),
            Does::ShadowMute(t) => format!("shadow-{}", muted(Some(t))),
            Does::ShadowMuteForGood => format!("shadow-{}", muted(None)),
            Does::Kick(None) => "kicked".to_owned(),
            Does::Kick(Some(t)) => format!("kicked for {}", describe_time(t)),
            Does::KickThenMute { kick: None, mute } => format!("kicked, then {}", muted(mute)),
            Does::KickThenMute { kick: Some(k), mute } => {
                format!("kicked for {}, then {}", describe_time(k), muted(mute))
            }
            Does::Ban => "banned for good".to_owned(),
        }
    }

    /// Whether it takes them off the server: a kick (a mute after it or not) or the ban.
    pub fn removes(&self) -> bool {
        !self.mutes()
    }

    /// Whether it only mutes them (a mute or a shadow mute, for a time or for good): they stay in the game.
    pub fn mutes(&self) -> bool {
        matches!(self, Does::Mute(_) | Does::MuteForGood | Does::ShadowMute(_) | Does::ShadowMuteForGood)
    }

    /// Whether it's a shadow mute: they aren't told, and nothing is said in game.
    pub fn shadow(&self) -> bool {
        matches!(self, Does::ShadowMute(_) | Does::ShadowMuteForGood)
    }

    /// Whether it's for good: the ban, or a mute for good (shadow or not, after a kick or not).
    pub fn for_good(&self) -> bool {
        matches!(self, Does::Ban | Does::MuteForGood | Does::ShadowMuteForGood | Does::KickThenMute { mute: None, .. })
    }

    /// Heavier steps sort later, as the ladder climbs: a mute, a shadow mute, a kick (a mute after it or not), then the
    /// ban, each longer beating shorter. A rule that only reports is lighter than any (0, 0, 0).
    pub fn severity(&self) -> (u8, u64, u64) {
        match *self {
            Does::Mute(t) => (1, t, 0),
            Does::MuteForGood => (1, u64::MAX, 0),
            Does::ShadowMute(t) => (2, t, 0),
            Does::ShadowMuteForGood => (2, u64::MAX, 0),
            Does::Kick(kick) => (3, kick.unwrap_or(0), 0),
            Does::KickThenMute { kick, mute } => (3, kick.unwrap_or(0), mute.unwrap_or(u64::MAX)),
            Does::Ban => (4, 0, 0),
        }
    }

    /// As `word_rule_steps` keeps it: `does`, `duration`, and the kick's own time for a `kick_then_mute` (`kick`).
    /// That last is a column `schema_1.sql` doesn't have yet: see PORTED.md.
    pub fn row(&self) -> (&'static str, Option<i64>, Option<i64>) {
        let stored = |t: u64| i64::try_from(t).unwrap_or(i64::MAX);
        match *self {
            Does::Mute(t) => ("mute", Some(stored(t)), None),
            Does::MuteForGood => ("mute_for_good", None, None),
            Does::ShadowMute(t) => ("shadow_mute", Some(stored(t)), None),
            Does::ShadowMuteForGood => ("shadow_mute_for_good", None, None),
            Does::Kick(kick) => ("kick", kick.map(stored), None),
            Does::KickThenMute { kick, mute } => ("kick_then_mute", mute.map(stored), kick.map(stored)),
            Does::Ban => ("ban", None, None),
        }
    }

    /// From a `word_rule_steps` row (see [`Does::row`]).
    pub fn from_row(does: &str, duration: Option<i64>, kick: Option<i64>) -> Result<Does, String> {
        let time = |t: Option<i64>, what: &str| -> Result<Option<u64>, String> {
            t.map(|t| u64::try_from(t).map_err(|_| format!("{what} of {t} seconds"))).transpose()
        };
        let duration = time(duration, "a time")?;
        let kick = time(kick, "a kick")?;
        match (does, duration, kick) {
            ("mute", Some(t), None) => Ok(Does::Mute(t)),
            ("mute_for_good", None, None) => Ok(Does::MuteForGood),
            ("shadow_mute", Some(t), None) => Ok(Does::ShadowMute(t)),
            ("shadow_mute_for_good", None, None) => Ok(Does::ShadowMuteForGood),
            ("kick", t, None) => Ok(Does::Kick(t)),
            ("kick_then_mute", mute, kick) => Ok(Does::KickThenMute { kick, mute }),
            ("ban", None, None) => Ok(Does::Ban),
            ("mute" | "shadow_mute", None, _) => Err(format!("a {does} needs a time ({does}_for_good is for good)")),
            ("mute" | "mute_for_good" | "shadow_mute" | "shadow_mute_for_good" | "kick" | "ban", _, Some(_)) => Err(format!("a {does} has no kick before it")),
            ("mute_for_good" | "shadow_mute_for_good" | "ban", Some(_), _) => Err(format!("{does} is for good: it has no time")),
            _ => Err(format!("'{does}' isn't a step: mute, mute_for_good, shadow_mute, shadow_mute_for_good, kick, kick_then_mute or ban")),
        }
    }

    /// The times in it.
    fn times(&self) -> impl Iterator<Item = u64> {
        let (a, b) = match *self {
            Does::Mute(t) | Does::ShadowMute(t) => (Some(t), None),
            Does::Kick(t) => (t, None),
            Does::KickThenMute { kick, mute } => (kick, mute),
            Does::MuteForGood | Does::ShadowMuteForGood | Does::Ban => (None, None),
        };
        a.into_iter().chain(b)
    }
}

/// The ladder's short form, as events and logs carry it: "mute 1d", "shadowmute 1d", "kick 1h + mute perm", "kick",
/// "ban".
impl fmt::Display for Does {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mute = |m: Option<u64>| m.map_or_else(|| "perm".to_owned(), short_time);
        match *self {
            Does::Mute(t) => write!(f, "mute {}", short_time(t)),
            Does::MuteForGood => write!(f, "mute perm"),
            Does::ShadowMute(t) => write!(f, "shadowmute {}", short_time(t)),
            Does::ShadowMuteForGood => write!(f, "shadowmute perm"),
            Does::Kick(None) => write!(f, "kick"),
            Does::Kick(Some(t)) => write!(f, "kick {}", short_time(t)),
            Does::KickThenMute { kick: None, mute: m } => write!(f, "kick + mute {}", mute(m)),
            Does::KickThenMute { kick: Some(k), mute: m } => write!(f, "kick {} + mute {}", short_time(k), mute(m)),
            Does::Ban => write!(f, "ban"),
        }
    }
}

/// From strike number `from` on (counted from 1), until the next step's `from`, a strike does this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    pub from: u32,
    pub does: Does,
}

impl Step {
    pub fn new(from: u32, does: Does) -> Step {
        Step { from, does }
    }
}

/// Why a rule can't be in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Its name isn't one short word: letters, digits, `-` or `_`, at most 32, lower case.
    Name(String),
    /// It's called `name`.
    CalledName,
    /// Another rule (in force, earlier) has its name.
    NameTaken { name: String, by: RuleId },
    /// Another rule has its id.
    IdTaken(RuleId),
    /// A word that is only stars (or nothing).
    OnlyStars(String),
    /// A word with no letter or digit once invisible characters and accents are taken out: it would catch almost
    /// every line.
    WordOfNothing(String),
    /// Exceptions (`-word`) and no word to catch.
    OnlyExceptions,
    /// Steps on a rule that only reports.
    StepsOnAReport,
    /// No steps on a rule that acts.
    NoSteps,
    /// Its first step isn't for the first strike.
    FirstStep(u32),
    /// A step that isn't after the one before it.
    StepOrder(u32),
    /// A time of 0, in the step from this strike.
    NoTime(u32),
    /// A time too long to store, in the step from this strike.
    TooLong(u32),
    /// A step after the ban.
    AfterBan(u32),
    /// A mute for a time after a mute for good (which is still on).
    MuteAfterForGood(u32),
    /// A step row that doesn't read.
    StepRow { from: i64, why: String },
}

fn codes(word: &str) -> String {
    word.chars().take(6).map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Name(name) => write!(f, "the name '{name}' should be one short word: letters, digits, - or _"),
            Problem::CalledName => {
                write!(f, "a rule can't be called '{NAME_STRIKE}': !strike <player> {NAME_STRIKE} bans a player's name")
            }
            Problem::NameTaken { name, by } => {
                write!(f, "rule {by} is named {name} already (one name a rule: give this one another)")
            }
            Problem::IdTaken(id) => write!(f, "another rule has the id {id}"),
            Problem::OnlyStars(word) => write!(f, "'{word}' has no word between its stars"),
            Problem::WordOfNothing(word) => write!(
                f,
                "'{word}' ({}) has no letters or digits once invisible characters and accents are taken out, so it \
                 would catch almost every line; delete it",
                codes(word)
            ),
            Problem::OnlyExceptions => write!(f, "it has exceptions (-word) but no words to catch"),
            Problem::StepsOnAReport => {
                write!(f, "it only reports (a ticket for the staff), so it has no steps: take them off, or let it act")
            }
            Problem::NoSteps => write!(f, "it has no steps: give it one at least, or let it only report"),
            Problem::FirstStep(from) => {
                write!(f, "its first step is from strike {from}: the first strike needs a step too")
            }
            Problem::StepOrder(from) => write!(f, "the step from strike {from} isn't after the one before it"),
            Problem::NoTime(from) => write!(
                f,
                "the step from strike {from} has a time of 0, no time at all: write how long (10m, 1h, 7d), or for good"
            ),
            Problem::TooLong(from) => write!(f, "the step from strike {from} has a time too long to keep"),
            Problem::AfterBan(from) => {
                write!(f, "the step from strike {from} comes after the ban, which is for good: nothing comes after it")
            }
            Problem::MuteAfterForGood(from) => write!(
                f,
                "the step from strike {from} mutes for a time after a mute for good, which is still on: mute for good \
                 again, or kick"
            ),
            Problem::StepRow { from, why } => write!(f, "the step from strike {from} doesn't read: {why}"),
        }
    }
}

/// A rule's steps as the window and `huragok rules` write them: each strike's step in turn, the last holding for
/// every strike after it (`mute 1d, shadowmute 1d, kick 1h, ban`: the ladder's order, mute, shadow mute, kick, ban), as
/// [`Does`] shows itself; a step may say the strike it starts from (`1: mute 1d, 5: ban`); `report` (or nothing) for a
/// rule that only reports.
pub fn steps_text(steps: &[Step]) -> String {
    if steps.is_empty() {
        return "report".to_owned();
    }
    let mut next = 1;
    let mut parts = Vec::new();
    for step in steps {
        parts.push(if step.from == next { step.does.to_string() } else { format!("{}: {}", step.from, step.does) });
        next = step.from + 1;
    }
    parts.join(", ")
}

/// [`steps_text`] read back: `None` for a rule that only reports; why not, as a sentence.
pub fn steps_from_text(text: &str) -> Result<Option<Vec<Step>>, String> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("report") || text.eq_ignore_ascii_case("report only") {
        return Ok(None);
    }
    let time = |word: &str, step: &str| -> Result<Option<u64>, String> {
        match word {
            "perm" | "permanent" | "forever" => Ok(None),
            _ => crate::time::parse_time(word).map(Some).map_err(|error| format!("in \"{step}\": {error}")),
        }
    };
    let mut steps: Vec<Step> = Vec::new();
    for part in text.split([',', ';', '\n']).map(str::trim).filter(|part| !part.is_empty()) {
        let (from, does_text) = match part.split_once(':') {
            Some((number, rest)) => {
                let from: u32 = number.trim().parse().map_err(|_| format!("\"{}\" isn't a strike's number (in \"{part}\")", number.trim()))?;
                (from, rest.trim())
            }
            None => (steps.last().map_or(1, |step| step.from + 1), part),
        };
        let lower = does_text.to_lowercase().replace(" then ", " + ").replace(" for good", " perm").replace("shadow mute", "shadowmute").replace("shadow-mute", "shadowmute");
        let halves: Vec<Vec<&str>> = lower.split('+').map(|half| half.split_whitespace().collect()).collect();
        let does = match halves.as_slice() {
            [one] => match one.as_slice() {
                ["ban"] => Does::Ban,
                ["kick"] => Does::Kick(None),
                ["kick", t] => match time(t, part)? {
                    Some(t) => Does::Kick(Some(t)),
                    None => return Err(format!("in \"{part}\": a kick for good is a ban: write ban")),
                },
                ["mute", t] => match time(t, part)? {
                    Some(t) => Does::Mute(t),
                    None => Does::MuteForGood,
                },
                ["shadowmute", t] => match time(t, part)? {
                    Some(t) => Does::ShadowMute(t),
                    None => Does::ShadowMuteForGood,
                },
                ["mute"] => return Err(format!("in \"{part}\": a mute needs a time (mute 1d), or for good (mute perm)")),
                ["shadowmute"] => return Err(format!("in \"{part}\": a shadow mute needs a time (shadowmute 1d), or for good (shadowmute perm)")),
                _ => return Err(format!("\"{part}\" isn't a step: mute 1d, mute perm, shadowmute 1d, kick, kick 1h, kick 1h + mute 1d or ban")),
            },
            [kick, mute] => {
                let kick = match kick.as_slice() {
                    ["kick"] => None,
                    ["kick", t] => match time(t, part)? {
                        Some(t) => Some(t),
                        None => return Err(format!("in \"{part}\": a kick for good is a ban: write ban")),
                    },
                    _ => return Err(format!("in \"{part}\": a kick comes before the +, then the mute after it")),
                };
                let mute = match mute.as_slice() {
                    ["mute", t] => time(t, part)?,
                    _ => return Err(format!("in \"{part}\": after the + comes the mute (mute 1d, or mute perm)")),
                };
                Does::KickThenMute { kick, mute }
            }
            _ => return Err(format!("\"{part}\" isn't a step: mute 1d, mute perm, shadowmute 1d, kick, kick 1h, kick 1h + mute 1d or ban")),
        };
        if let Some(last) = steps.last()
            && from <= last.from
        {
            return Err(format!("\"{part}\" is from strike {from}, which isn't after the step before it (strike {})", last.from));
        }
        steps.push(Step::new(from, does));
    }
    Ok(Some(steps))
}

/// A rule's name: `[a-z0-9][a-z0-9_-]{0,31}`.
fn good_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Whether a listed word has a letter or digit left once matching has taken out what it ignores.
fn has_text(word: &str) -> bool {
    normalise(word.trim_matches('*')).chars().any(is_alnum)
}

/// A rule: a row of `word_rules` with its steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordRule {
    pub id: RuleId,
    /// What players read, and what moderators type in `!strike`.
    pub name: String,
    /// As stored, one per line: `word`, `word*`, `*word*`, and `-word` for an exception. A rule with no words is a
    /// ladder only `!strike` climbs (for what Vergil can't hear, like voice).
    pub words: Vec<String>,
    /// No strike, nothing in game: a ticket for the staff, who decide (how a word is said can matter more).
    pub report_only: bool,
    /// Whether its words also catch players' names.
    pub match_names: bool,
    /// Its place in the list.
    pub position: i64,
    pub steps: Vec<Step>,
}

impl WordRule {
    /// A rule with no words and no steps yet, catching names too, at the place of its id.
    pub fn new(id: RuleId, name: &str) -> WordRule {
        WordRule {
            id,
            name: name.to_owned(),
            words: Vec::new(),
            report_only: false,
            match_names: true,
            position: id,
            steps: Vec::new(),
        }
    }

    pub fn with_words<S: AsRef<str>>(mut self, words: impl IntoIterator<Item = S>) -> WordRule {
        self.words = words.into_iter().map(|w| w.as_ref().to_owned()).collect();
        self
    }

    pub fn with_steps(mut self, steps: impl IntoIterator<Item = Step>) -> WordRule {
        self.steps = steps.into_iter().collect();
        self
    }

    /// Only reports: no steps.
    pub fn reporting(mut self) -> WordRule {
        self.report_only = true;
        self.steps.clear();
        self
    }

    /// The words column (`word_rules.words`): one per line, split at line ends only ([`lines_of`]), each trimmed, blank
    /// lines left out.
    pub fn words_from(text: &str) -> Vec<String> {
        lines_of(text).into_iter().map(strip).filter(|w| !w.is_empty()).map(str::to_owned).collect()
    }

    /// The words as the column keeps them.
    pub fn words_text(&self) -> String {
        self.words.join("\n")
    }

    /// The words that catch: every one but the exceptions, trimmed.
    pub fn catches(&self) -> Vec<String> {
        self.words
            .iter()
            .map(|w| strip(w))
            .filter(|w| !w.is_empty() && !w.starts_with('-'))
            .map(str::to_owned)
            .collect()
    }

    /// The exceptions, without their `-`. One of nothing is dropped (it would excuse nothing).
    pub fn exceptions(&self) -> Vec<String> {
        self.words
            .iter()
            .filter_map(|w| strip(w).strip_prefix('-'))
            .filter(|w| has_text(w))
            .map(|w| strip(w).to_owned())
            .collect()
    }

    /// Its words as the matcher takes them.
    pub fn entry(&self) -> Entry {
        Entry { id: self.id, words: self.catches(), exceptions: self.exceptions() }
    }

    /// What keeps it out of force, if anything (on its own: [`RuleSet`] adds clashes with the others).
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        if !good_name(&self.name) {
            problems.push(Problem::Name(self.name.clone()));
        } else if self.name == NAME_STRIKE {
            problems.push(Problem::CalledName);
        }
        let catches = self.catches();
        let has_exceptions = self.words.iter().any(|w| strip(w).starts_with('-'));
        if catches.is_empty() && has_exceptions {
            problems.push(Problem::OnlyExceptions);
        }
        for word in &catches {
            if strip(word.trim_matches('*')).is_empty() {
                problems.push(Problem::OnlyStars(word.clone()));
            } else if !has_text(word) {
                // A zero-width space or a lone accent pasted from the web: matched as nothing, it would catch almost
                // every line of chat.
                problems.push(Problem::WordOfNothing(word.clone()));
            }
        }
        if self.report_only {
            if !self.steps.is_empty() {
                problems.push(Problem::StepsOnAReport);
            }
            return problems;
        }
        let Some(first) = self.steps.first() else {
            problems.push(Problem::NoSteps);
            return problems;
        };
        if first.from != 1 {
            problems.push(Problem::FirstStep(first.from));
        }
        let mut before: Option<&Step> = None;
        let mut muted_for_good = false;
        for step in &self.steps {
            if let Some(before) = before {
                if before.does == Does::Ban {
                    problems.push(Problem::AfterBan(step.from));
                } else if step.from <= before.from {
                    problems.push(Problem::StepOrder(step.from));
                }
            }
            // As Python's "perm can only be the last mute": nothing mutes for a time once a mute is for good (a shadow
            // mute is a mute)
            let timed_mute = matches!(step.does, Does::Mute(_) | Does::ShadowMute(_) | Does::KickThenMute { mute: Some(_), .. });
            if muted_for_good && timed_mute {
                problems.push(Problem::MuteAfterForGood(step.from));
            }
            muted_for_good |= matches!(step.does, Does::MuteForGood | Does::ShadowMuteForGood | Does::KickThenMute { mute: None, .. });
            if step.does.times().any(|t| t == 0) {
                problems.push(Problem::NoTime(step.from));
            }
            if step.does.times().any(|t| i64::try_from(t).is_err()) {
                problems.push(Problem::TooLong(step.from));
            }
            before = Some(step);
        }
        problems
    }

    /// Its steps from `word_rule_steps` rows (`step`, `does`, `duration`, `kick`), in the order given. A row that
    /// doesn't read is a problem of the rule's.
    pub fn steps_from_rows(
        rows: impl IntoIterator<Item = (i64, String, Option<i64>, Option<i64>)>,
    ) -> Result<Vec<Step>, Problem> {
        rows.into_iter()
            .map(|(from, does, duration, kick)| {
                let not_a_number = || Problem::StepRow { from, why: "not a strike's number".to_owned() };
                let number = u32::try_from(from).map_err(|_| not_a_number())?;
                Does::from_row(&does, duration, kick)
                    .map(|does| Step::new(number, does))
                    .map_err(|why| Problem::StepRow { from, why })
            })
            .collect()
    }
}

/// A rule left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub rule: WordRule,
    pub problems: Vec<Problem>,
}

impl fmt::Display for LeftOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why: Vec<String> = self.problems.iter().map(Problem::to_string).collect();
        write!(f, "rule {} ({}): {}", self.rule.id, self.rule.name, why.join("; "))
    }
}

/// The rules in force, in their order, and those left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleSet {
    rules: Vec<WordRule>,
    left_out: Vec<LeftOut>,
}

impl RuleSet {
    /// The rules that are fine, in order of place (then id), and each one that isn't, left out with why. Of two with
    /// one name or one id, the first keeps it.
    pub fn load(rules: impl IntoIterator<Item = WordRule>) -> RuleSet {
        let mut all: Vec<WordRule> = rules.into_iter().collect();
        all.sort_by_key(|rule| (rule.position, rule.id));
        let mut set = RuleSet::default();
        for rule in all {
            let mut problems = rule.problems();
            if set.rules.iter().chain(set.left_out.iter().map(|l| &l.rule)).any(|r| r.id == rule.id) {
                problems.push(Problem::IdTaken(rule.id));
            }
            if let Some(other) = set.rules.iter().find(|r| r.name == rule.name) {
                problems.push(Problem::NameTaken { name: rule.name.clone(), by: other.id });
            }
            if problems.is_empty() {
                set.rules.push(rule);
            } else {
                set.left_out.push(LeftOut { rule, problems });
            }
        }
        set
    }

    /// The rules as edited, unless the edit leaves out a rule this set doesn't already leave out just as it is: then
    /// what's new is refused, and these rules stay in force. A rule already left out doesn't hold up an edit to the
    /// others.
    pub fn edit(&self, rules: impl IntoIterator<Item = WordRule>) -> Result<RuleSet, Vec<LeftOut>> {
        let edited = RuleSet::load(rules);
        let brought: Vec<LeftOut> = edited
            .left_out
            .iter()
            .filter(|new| !self.left_out.iter().any(|old| old.rule == new.rule))
            .cloned()
            .collect();
        if brought.is_empty() { Ok(edited) } else { Err(brought) }
    }

    /// The rules in force, in order.
    pub fn rules(&self) -> &[WordRule] {
        &self.rules
    }

    pub fn left_out(&self) -> &[LeftOut] {
        &self.left_out
    }

    pub fn get(&self, id: RuleId) -> Option<&WordRule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// The rule a typed name means: its name in any case, or that name with an s more or less (slur is slurs).
    pub fn called(&self, text: &str) -> Option<&WordRule> {
        let name = strip(text).to_lowercase();
        let named = |n: &str| self.rules.iter().find(|r| r.name == n);
        named(&name)
            .or_else(|| named(&format!("{name}s")))
            .or_else(|| name.strip_suffix('s').and_then(named))
    }
}
