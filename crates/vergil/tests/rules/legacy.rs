//! The Python version's word list line (`words | mutes | kicks | ban | name`, and the 0.2 layout
//! `words | timers | chances | name`), read as `rules.py`'s `parse_line` read it, its ladder as `Rule.step_for` and
//! `Rule.changes` worked it out, and turned into a [`WordRule`]: what the Python exporter does with `automod.txt`
//! (PORTED.md, "For the exporter"). Valid lines only: the exporter leaves out what Python's `parse_lenient` does.
//!
//! The conversion: for each strike where the step may change (`changes()`, counted from 0), the step `step_for` gives;
//! a step equal to the one before is the same run. Each run is one row, from its first strike (counted from 1).

#![allow(dead_code)]

use vergil::{Does, Step, WordRule};

/// A time in a line: `perm` (mutes only), or seconds (0 allowed: every version read it).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Time {
    Perm,
    Seconds(u64),
}

fn time(text: &str) -> Time {
    if text == "perm" {
        return Time::Perm;
    }
    let (digits, unit) = text.split_at(text.len() - 1);
    let size = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        "w" => 604_800,
        _ => panic!("not a time: {text}"),
    };
    Time::Seconds(digits.parse::<u64>().unwrap_or_else(|_| panic!("not a time: {text}")) * size)
}

/// `_timed`: a time of 0 is no time (the server's plain kick, never a ban of 0).
fn timed(time: Option<Time>) -> Option<Time> {
    match time {
        Some(Time::Seconds(0)) | None => None,
        other => other,
    }
}

fn is_count(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn entries(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_lowercase).collect()
}

/// A line as `parse_line` read it.
#[derive(Clone, Debug)]
pub struct Line {
    pub words: Vec<String>,
    mutes: Vec<Time>,
    forever_after: Option<u32>,
    kick_after: Option<u32>,
    kicks: Vec<Time>,
    ban_after: Option<u32>,
    pub name: String,
    pub old_layout: bool,
}

/// What `step_for` gave.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PyStep {
    Report,
    Ban,
    Kick(Option<Time>),
    Mute { duration: Option<Time>, kick: Option<Time>, plain_kick: bool },
}

pub fn parse(text: &str) -> Line {
    let mut fields: Vec<String> = text.trim().split('|').map(|f| f.trim().to_owned()).collect();
    assert!(fields.len() <= 5, "at most 5 parts: {text}");
    let old = fields.len() == 4 && !fields[3].is_empty() && !is_count(&fields[3]);
    if old {
        fields = vec![fields[0].clone(), String::new(), fields[1].clone(), fields[2].clone(), fields[3].clone()];
    }
    fields.resize(5, String::new());
    let words: Vec<String> = fields[0].split(',').map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect();

    let mut mute_entries = entries(&fields[1]);
    let forever_after = match mute_entries.last() {
        Some(last) if is_count(last) => Some(mute_entries.pop().unwrap().parse().unwrap()),
        _ => None,
    };
    let mutes: Vec<Time> = mute_entries.iter().map(|t| time(t)).collect();

    let mut kick_entries = entries(&fields[2]);
    let mut kick_after: Option<u32> = match kick_entries.first() {
        Some(first) if is_count(first) => Some(kick_entries.remove(0).parse().unwrap()),
        _ => None,
    };
    let kicks: Vec<Time> = kick_entries.iter().map(|t| time(t)).collect();
    if mutes.is_empty() {
        // No mutes: every strike kicks; with no kicks or ban either, the line only reports. The 0.2 layout's lines
        // never had that, so one with nothing in its timers and chances still kicks.
        kick_after = if fields[2].is_empty() && fields[3].is_empty() && !old { None } else { Some(0) };
    } else if kick_after.is_none() && !fields[2].is_empty() {
        kick_after = Some(mutes.len() as u32); // once every mute time is used
    }
    let ban_after = (!fields[3].is_empty()).then(|| fields[3].parse().unwrap());
    Line { words, mutes, forever_after, kick_after, kicks, ban_after, name: fields[4].to_lowercase(), old_layout: old }
}

impl Line {
    fn reports(&self) -> bool {
        self.mutes.is_empty()
            && self.forever_after.is_none()
            && self.kick_after.is_none()
            && self.kicks.is_empty()
            && self.ban_after.is_none()
    }

    fn step_for(&self, previous: u32) -> PyStep {
        if self.reports() {
            return PyStep::Report;
        }
        if self.ban_after.is_some_and(|ban| previous >= ban) {
            return PyStep::Ban;
        }
        let kicking = self.kick_after.is_some_and(|after| previous >= after);
        let mut kick = None;
        if kicking && !self.kicks.is_empty() {
            let at = ((previous - self.kick_after.unwrap_or(0)) as usize).min(self.kicks.len() - 1);
            kick = timed(Some(self.kicks[at]));
        }
        let mute = if self.forever_after.is_some_and(|after| previous >= after) {
            Some(Time::Perm)
        } else if (previous as usize) < self.mutes.len() {
            Some(self.mutes[previous as usize])
        } else if !self.mutes.is_empty() && !kicking {
            self.mutes.last().copied()
        } else {
            None
        };
        if mute.is_some() && timed(mute).is_some() {
            let duration = if mute == Some(Time::Perm) { None } else { mute };
            return if kicking {
                PyStep::Mute { duration, kick, plain_kick: kick.is_none() }
            } else {
                PyStep::Mute { duration, kick: None, plain_kick: false }
            };
        }
        if kicking {
            return PyStep::Kick(kick);
        }
        // A mute of 0m mutes nobody: that strike kicks, as the line does without mutes.
        PyStep::Kick(if self.kicks.is_empty() {
            None
        } else {
            timed(Some(self.kicks[(previous as usize).min(self.kicks.len() - 1)]))
        })
    }

    fn changes(&self) -> Vec<u32> {
        let mut points: Vec<u32> = (0..=self.mutes.len() as u32).collect();
        if let Some(after) = self.kick_after {
            points.extend(after..=after + self.kicks.len() as u32);
        }
        points.extend(self.forever_after);
        points.extend(self.ban_after);
        points.sort_unstable();
        points.dedup();
        points
    }

    /// The line as a rule, with this id (and that place). An unnamed line is called `rule<id>`, as its strikes'
    /// `rule<n>` key would be.
    pub fn rule(&self, id: i64) -> WordRule {
        let name = if self.name.is_empty() { format!("rule{id}") } else { self.name.clone() };
        let rule = WordRule::new(id, &name).with_words(self.words.iter());
        if self.reports() {
            return rule.reporting();
        }
        let mut steps: Vec<Step> = Vec::new();
        for point in self.changes() {
            let does = does(self.step_for(point));
            if steps.last().is_none_or(|last| last.does != does) {
                steps.push(Step::new(point + 1, does));
            }
        }
        rule.with_steps(steps)
    }
}

fn seconds(time: Option<Time>) -> Option<u64> {
    match time {
        Some(Time::Seconds(s)) => Some(s),
        _ => None,
    }
}

/// A Python step as rule data: `does`, and its times in seconds (a mute's `None` is for good, a kick's the server's
/// own).
fn does(step: PyStep) -> Does {
    match step {
        PyStep::Report => unreachable!("a line that only reports has no steps"),
        PyStep::Ban => Does::Ban,
        PyStep::Kick(kick) => Does::Kick(seconds(kick)),
        PyStep::Mute { duration, kick: None, plain_kick: false } => match seconds(duration) {
            Some(t) => Does::Mute(t),
            None => Does::MuteForGood,
        },
        PyStep::Mute { duration, kick, .. } => Does::KickThenMute { kick: seconds(kick), mute: seconds(duration) },
    }
}

/// Python's own step for each of the first strikes, as rule data: to check the conversion keeps every one.
pub fn python_steps(line: &Line, strikes: u32) -> Vec<Option<Does>> {
    (0..strikes)
        .map(|n| match line.step_for(n) {
            PyStep::Report => None,
            step => Some(does(step)),
        })
        .collect()
}
