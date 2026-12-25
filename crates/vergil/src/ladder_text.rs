//! A ladder as `!banword` and `!changebanword` take it: `mutes | shadow mutes | kicks | ban` (the order decided 3
//! December 2026: the automatic ladder becomes mute, shadow mute, kick, ban), or the Python version's three parts
//! `mutes | kicks | ban` (the layout of 27 October 2026), read as before with no shadow mutes. Read as the
//! Python version's `parse_line` read a line, turned into a rule's steps as the exporter turns one
//! (`tests/rules/legacy.rs` is that same conversion, for `automod.txt`):
//!
//! - **mutes:** times from the first strike (`1d, 7d`), the last repeating; a count last is the strikes before muted
//!   for good (`1d, 3d, 7d, 8`); `perm` last is for good.
//! - **shadow mutes:** a count first is the strikes before the shadow mutes (left out: once every mute time is used;
//!   never fewer), then each one's time, the last repeating until the kicks; `perm` last is for good. A shadow mute
//!   isn't told to them.
//! - **kicks:** a count first is the strikes before the kicks (left out: once every mute and shadow mute time is used;
//!   none of either: 0), then each kick's time, the last repeating; none is the server's own kick. A mute time past the
//!   kicks' start is a kick, then that mute; a shadow mute time past it is left out (the kick comes first).
//! - **ban:** the strikes before the ban.
//!
//! All empty: the rule only reports. Times may be written with spaces or commas between them, as typed in game.

use crate::rules::{Does, Step};
use crate::time::{TimeError, parse_time};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Time {
    Perm,
    Seconds(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PyStep {
    Ban,
    Kick(Option<u64>),
    Mute { duration: Option<u64>, kick: Option<u64>, plain_kick: bool },
    Shadow(Option<u64>),
}

fn is_count(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn entries(text: &str) -> Vec<String> {
    text.split([',', ' ']).map(str::trim).filter(|t| !t.is_empty()).map(str::to_lowercase).collect()
}

fn time(text: &str, perm: bool) -> Result<Time, String> {
    if perm && text == "perm" {
        return Ok(Time::Perm);
    }
    parse_time(text).map(Time::Seconds).map_err(|error| match error {
        TimeError::NoTime(_) => format!("{text} lasts no time: write how long (10m, 1h, 7d)"),
        other => other.to_string(),
    })
}

fn count(text: &str, what: &str) -> Result<u32, String> {
    text.parse().map_err(|_| format!("'{text}' isn't a number of strikes {what}"))
}

/// The steps of a ladder written `mutes`, `shadows` (shadow mutes: empty in the three parts' layout), `kicks`, `ban`;
/// `None` for one that only reports.
pub fn steps_of(mutes: &str, shadows: &str, kicks: &str, ban: &str) -> Result<Option<Vec<Step>>, String> {
    let mut mute_entries = entries(mutes);
    let forever_after = match mute_entries.last() {
        Some(last) if is_count(last) => Some(count(&mute_entries.pop().unwrap_or_default(), "before muted for good")?),
        _ => None,
    };
    let mute_times: Vec<Time> = mute_entries.iter().map(|t| time(t, true)).collect::<Result<_, _>>()?;
    if mute_times.iter().rev().skip(1).any(|t| *t == Time::Perm) {
        return Err("perm can only be the last mute".to_owned());
    }
    if forever_after.is_some() && mute_times.contains(&Time::Perm) {
        return Err("a count of strikes before muted for good, or perm: not both".to_owned());
    }
    let mut shadow_entries = entries(shadows);
    let shadow_count: Option<u32> = match shadow_entries.first() {
        Some(first) if is_count(first) => Some(count(&shadow_entries.remove(0), "before the shadow mutes")?),
        _ => None,
    };
    let shadow_times: Vec<Time> = shadow_entries.iter().map(|t| time(t, true)).collect::<Result<_, _>>()?;
    if shadow_times.iter().rev().skip(1).any(|t| *t == Time::Perm) {
        return Err("perm can only be the last shadow mute".to_owned());
    }
    if shadow_count.is_some() && shadow_times.is_empty() {
        return Err("a count of strikes before the shadow mutes needs their times after it (1d), or perm".to_owned());
    }
    if shadow_count.is_some_and(|n| (n as usize) < mute_times.len()) {
        return Err(format!("the shadow mutes come after the mutes: {} strikes before them at least", mute_times.len()));
    }
    if forever_after.is_some() && !shadow_times.is_empty() {
        return Err("a count of strikes before muted for good, or shadow mutes after the mutes: not both".to_owned());
    }
    let shadow_after: Option<u32> = (!shadow_times.is_empty()).then(|| shadow_count.unwrap_or(mute_times.len() as u32));
    // Counts go up to what a u32 holds: added to, they saturate (the audit of 7 December 2026, A13)
    let shadow_end: Option<u32> = shadow_after.map(|after| after.saturating_add(shadow_times.len() as u32));
    let mut kick_entries = entries(kicks);
    let mut kick_after: Option<u32> = match kick_entries.first() {
        Some(first) if is_count(first) => Some(count(&kick_entries.remove(0), "before the kicks")?),
        _ => None,
    };
    let kick_times: Vec<u64> = kick_entries.iter().map(|t| match time(t, false) {
        Ok(Time::Seconds(s)) => Ok(s),
        Ok(Time::Perm) => Err("a kick for good is a ban: write the strikes before the ban".to_owned()),
        Err(e) => Err(e),
    }).collect::<Result<_, _>>()?;
    let ban_after = match ban.trim() {
        "" => None,
        text => Some(count(text, "before the ban")?),
    };
    if mute_times.is_empty() && shadow_times.is_empty() {
        kick_after = if kicks.trim().is_empty() && ban.trim().is_empty() && forever_after.is_none() { None } else { Some(0) };
    } else if kick_after.is_none() && !kicks.trim().is_empty() {
        kick_after = Some(shadow_end.unwrap_or(mute_times.len() as u32));
    }
    let reports = mute_times.is_empty()
        && shadow_times.is_empty()
        && forever_after.is_none()
        && kick_after.is_none()
        && kick_times.is_empty()
        && ban_after.is_none();
    if reports {
        return Ok(None);
    }
    let step_for = |previous: u32| -> PyStep {
        if ban_after.is_some_and(|b| previous >= b) {
            return PyStep::Ban;
        }
        let kicking = kick_after.is_some_and(|after| previous >= after);
        let kick = if kicking && !kick_times.is_empty() {
            let at = ((previous - kick_after.unwrap_or(0)) as usize).min(kick_times.len() - 1);
            Some(kick_times[at])
        } else {
            None
        };
        // The shadow mutes, once the mutes are used and until the kicks: each its time, the last repeating
        if let Some(after) = shadow_after.filter(|after| previous >= *after && !kicking) {
            let at = ((previous - after) as usize).min(shadow_times.len() - 1);
            return PyStep::Shadow(match shadow_times[at] {
                Time::Perm => None,
                Time::Seconds(s) => Some(s),
            });
        }
        let mute = if forever_after.is_some_and(|after| previous >= after) {
            Some(Time::Perm)
        } else if (previous as usize) < mute_times.len() {
            Some(mute_times[previous as usize])
        } else if !mute_times.is_empty() && !kicking {
            mute_times.last().copied()
        } else {
            None
        };
        if let Some(mute) = mute {
            let duration = match mute {
                Time::Perm => None,
                Time::Seconds(s) => Some(s),
            };
            return if kicking {
                PyStep::Mute { duration, kick, plain_kick: kick.is_none() }
            } else {
                PyStep::Mute { duration, kick: None, plain_kick: false }
            };
        }
        PyStep::Kick(kick)
    };
    let mut points: Vec<u32> = (0..=mute_times.len() as u32).collect();
    if let (Some(after), Some(end)) = (shadow_after, shadow_end) {
        points.extend(after..=end);
    }
    if let Some(after) = kick_after {
        points.extend(after..=after.saturating_add(kick_times.len() as u32));
    }
    points.extend(forever_after);
    points.extend(ban_after);
    points.sort_unstable();
    points.dedup();
    let mut steps: Vec<Step> = Vec::new();
    for point in points {
        let does = match step_for(point) {
            PyStep::Ban => Does::Ban,
            PyStep::Kick(kick) => Does::Kick(kick),
            PyStep::Shadow(Some(t)) => Does::ShadowMute(t),
            PyStep::Shadow(None) => Does::ShadowMuteForGood,
            PyStep::Mute { duration: Some(t), kick: None, plain_kick: false } => Does::Mute(t),
            PyStep::Mute { duration: None, kick: None, plain_kick: false } => Does::MuteForGood,
            PyStep::Mute { duration, kick, .. } => Does::KickThenMute { kick, mute: duration },
        };
        if steps.last().is_none_or(|last| last.does != does) {
            steps.push(Step::new(point.saturating_add(1), does));
        }
        if does == Does::Ban {
            break;
        }
    }
    Ok(Some(steps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{DAY, HOUR};

    #[test]
    fn the_three_parts_read_as_the_python_version_read_them() {
        let steps_of = |mutes: &str, kicks: &str, ban: &str| steps_of(mutes, "", kicks, ban);
        assert_eq!(steps_of("", "", ""), Ok(None), "all three empty only reports");
        assert_eq!(
            steps_of("1d 7d", "2, 1h 1d", "5"),
            Ok(Some(vec![
                Step::new(1, Does::Mute(DAY)),
                Step::new(2, Does::Mute(7 * DAY)),
                Step::new(3, Does::Kick(Some(HOUR))),
                Step::new(4, Does::Kick(Some(DAY))),
                Step::new(6, Does::Ban),
            ]))
        );
        assert_eq!(steps_of("", "", "0"), Ok(Some(vec![Step::new(1, Does::Ban)])), "banned at once");
        assert_eq!(steps_of("", "0", ""), Ok(Some(vec![Step::new(1, Does::Kick(None))])), "the server's own kick, every time");
        assert!(steps_of("0m", "", "").is_err(), "a time of 0 is refused");
        assert!(steps_of("perm, 1d", "", "").is_err(), "perm only last");
        assert!(steps_of("1d", "soon", "").is_err());
    }

    #[test]
    fn shadow_mutes_come_between_the_mutes_and_the_kicks() {
        // Decided 3 December 2026: the automatic ladder becomes mute, shadow mute, kick, ban
        assert_eq!(
            steps_of("1d 7d", "1d", "1h 1d", "5"),
            Ok(Some(vec![
                Step::new(1, Does::Mute(DAY)),
                Step::new(2, Does::Mute(7 * DAY)),
                Step::new(3, Does::ShadowMute(DAY)),
                Step::new(4, Does::Kick(Some(HOUR))),
                Step::new(5, Does::Kick(Some(DAY))),
                Step::new(6, Does::Ban),
            ]))
        );
        // Shadow mutes alone, the last repeating; perm last is for good
        assert_eq!(steps_of("", "1h 1d", "", ""), Ok(Some(vec![Step::new(1, Does::ShadowMute(HOUR)), Step::new(2, Does::ShadowMute(DAY))])));
        assert_eq!(steps_of("1d", "7d perm", "", ""), Ok(Some(vec![Step::new(1, Does::Mute(DAY)), Step::new(2, Does::ShadowMute(7 * DAY)), Step::new(3, Does::ShadowMuteForGood)])));
        // A count first: later than the mutes, the last mute repeating until then
        assert_eq!(
            steps_of("1d", "3, 7d", "", ""),
            Ok(Some(vec![Step::new(1, Does::Mute(DAY)), Step::new(4, Does::ShadowMute(7 * DAY))]))
        );
        assert!(steps_of("1d 2d", "1, 7d", "", "").is_err(), "never before the mutes are used");
        assert!(steps_of("1d", "perm 1d", "", "").is_err(), "perm only last");
        assert!(steps_of("1d", "2", "", "").is_err(), "a count needs times after it");
        assert!(steps_of("1d, 3", "7d", "", "").is_err(), "muted for good, then shadow mutes: not both");
    }
}
