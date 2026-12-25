//! The strike ladder: which step a player's next strike on a rule takes, from the strikes of theirs that still count
//! (the Python version's `Rule.step_for`, `ladder`, `strike_text`, `Step.severity` and `AutoMod._punish`).

use crate::matcher::Hit;
use crate::rules::{Does, RuleId, RuleSet, WordRule};
use crate::time::DAY;

/// A strike as the ladder counts it: a row of `strikes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrikeRow {
    pub rule: RuleId,
    /// When, in seconds since 1970.
    pub time: i64,
    /// Given while Vergil (or Huragok) was in dry run: those count apart, never toward real steps.
    pub dry_run: bool,
    /// Pardoned (`!pardonplayer`): it no longer counts.
    pub pardoned: bool,
}

/// How long a strike counts ([automod] `forget_after_days`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forget {
    Never,
    After { seconds: u64 },
}

impl Forget {
    /// 0 days is never.
    pub fn after_days(days: u32) -> Forget {
        if days == 0 { Forget::Never } else { Forget::After { seconds: u64::from(days) * DAY } }
    }
}

/// The strikes on `rule` that still count at `now`: not pardoned, not forgotten (one exactly `forget` old still
/// counts), and of the same kind (`dry_run`'s apart from real ones).
pub fn live_strikes(strikes: &[StrikeRow], rule: RuleId, now: i64, forget: Forget, dry_run: bool) -> u32 {
    let since = match forget {
        Forget::Never => i64::MIN,
        Forget::After { seconds } => now.saturating_sub(i64::try_from(seconds).unwrap_or(i64::MAX)),
    };
    let live = strikes.iter().filter(|s| s.rule == rule && !s.pardoned && s.dry_run == dry_run && s.time >= since);
    u32::try_from(live.count()).unwrap_or(u32::MAX)
}

/// What a player's next strike on a rule does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// A rule that only reports: no strike, nothing in game, a ticket for the staff.
    Report,
    /// Their strike `number` on the rule (counted from 1) does `does`; the one after it would do `then` (none after
    /// a ban: nothing comes after it).
    Strike { number: u32, does: Does, then: Option<Does> },
}

impl Next {
    /// Heavier sorts later: a report (nothing done), then [`Does::severity`].
    pub fn severity(&self) -> (u8, u64, u64) {
        match self {
            Next::Report => (0, 0, 0),
            Next::Strike { does, .. } => does.severity(),
        }
    }

    /// What players read: "a ticket for the staff, nothing in game", "muted for 1 day".
    pub fn describe(&self) -> String {
        match self {
            Next::Report => "a ticket for the staff, nothing in game".to_owned(),
            Next::Strike { does, .. } => does.describe(),
        }
    }
}

/// 1st, 2nd, 3rd, 4th… 11th, 12th, 13th, 21st.
pub fn ordinal(number: u32) -> String {
    let suffix = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{suffix}")
}

impl WordRule {
    /// What a strike does when `previous` strikes on this rule still count; `None` for a rule that only reports (or
    /// has no steps).
    pub fn step_for(&self, previous: u32) -> Option<Does> {
        let number = previous.saturating_add(1);
        let reached = self.steps.partition_point(|step| step.from <= number);
        if self.report_only || reached == 0 { None } else { Some(self.steps[reached - 1].does) }
    }

    /// The next strike, when `previous` strikes on this rule still count.
    pub fn next(&self, previous: u32) -> Next {
        match self.step_for(previous) {
            None => Next::Report,
            Some(does) => {
                let number = previous.saturating_add(1);
                let then = if does == Does::Ban { None } else { self.step_for(number) };
                Next::Strike { number, does, then }
            }
        }
    }

    /// The strikes counted toward the ban (those before it), or with no ban toward muted for good (those before every
    /// step from there on is for good); 0 for neither.
    fn counted_toward(&self) -> u32 {
        if let Some(ban) = self.steps.iter().find(|s| s.does == Does::Ban) {
            return ban.from - 1;
        }
        let mut first_for_good = None;
        for step in self.steps.iter().rev() {
            if !step.does.for_good() {
                break;
            }
            first_for_good = Some(step.from);
        }
        first_for_good.map_or(0, |from| from - 1)
    }

    /// "strike 2 of 3": toward the ban, or toward muted for good on a rule that never bans; "strike 4" past it.
    pub fn strike_text(&self, number: u32) -> String {
        let of = self.counted_toward();
        if of > 0 && number <= of { format!("strike {number} of {of}") } else { format!("strike {number}") }
    }

    /// What each strike does, in order, strikes in a row that do the same as one:
    /// `["1st: muted for 1 day", "2nd to 9th: muted for 7 days", "10th and after: kicked for 1 day"]`.
    pub fn ladder(&self) -> Vec<String> {
        if self.report_only || self.steps.is_empty() {
            return vec![format!("every time: {}", Next::Report.describe())];
        }
        let mut runs: Vec<(u32, Does)> = Vec::new();
        for step in &self.steps {
            if runs.last().is_none_or(|&(_, does)| does != step.does) {
                runs.push((step.from, step.does));
            }
        }
        let mut out = Vec::new();
        for (i, &(first, does)) in runs.iter().enumerate() {
            let line = match runs.get(i + 1).map(|&(next, _)| next - first) {
                None if does == Does::Ban => format!("{}: {}", ordinal(first), does.describe()),
                None if first == 1 => format!("every time: {}", does.describe()),
                None => format!("{} and after: {}", ordinal(first), does.describe()),
                Some(1) => format!("{}: {}", ordinal(first), does.describe()),
                Some(length) => format!(
                    "{}{}{}: {}",
                    ordinal(first),
                    if length == 2 { " and " } else { " to " },
                    ordinal(first + length - 1),
                    does.describe()
                ),
            };
            out.push(line);
        }
        out
    }
}

/// Of the rules a line caught, the one to act on: the one whose next step is heaviest (the first of those, on a tie).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Which of the hits.
    pub hit: usize,
    pub rule: RuleId,
    pub next: Next,
}

/// One strike for a line that caught several rules: the rule whose next step is the heaviest, given how many strikes
/// still count on each (`previous`). A report only if every rule it caught only reports.
pub fn choose(rules: &RuleSet, hits: &[Hit], previous: impl Fn(RuleId) -> u32) -> Option<Choice> {
    let mut best: Option<Choice> = None;
    for (i, hit) in hits.iter().enumerate() {
        let Some(rule) = rules.get(hit.rule) else { continue };
        let next = rule.next(previous(rule.id));
        if best.as_ref().is_none_or(|b| next.severity() > b.next.severity()) {
            best = Some(Choice { hit: i, rule: rule.id, next });
        }
    }
    best
}
