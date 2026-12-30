//! The version guard of an event rule's tier C steps (`design/event-rules-next.md`, safety 6; D31): each step that
//! changes what a server plays or its live settings, D28's list (lifted for rules only, 26 December 2026), was checked
//! on a test server against a Project Reclaimer version (P8, research R9-R14), and is sent only to a server running that
//! version or an older one. On a newer or unknown version the step is skipped, the run says why, and the log asks for it
//! to be checked again. This is D28's own reason (the surfaces changed under us from 0.9 to 0.10), met.
//!
//! Tier B's bots and panels (`design/event-rules-bots-panels.md`) are behind the same guard ([`TIER_B`]): a trigger is
//! read only from a server on a version it was checked on, a step sent only to one. They change nothing about the game,
//! so they aren't tier C and a rule with one doesn't start off.

use surfaces::Version;

/// What every tier C step was checked on: Project Reclaimer 0.10.15, on a hidden test server, 29 December 2026
/// (`design/event-rules-research.md`).
const R_0_10_15: Version = Version::new(0, 10, 15);

/// Each tier C step's kind, and the newest Project Reclaimer version it was checked on (research, 2026-12-29 on): the
/// vote gate's answers (R10), the console's votes (R9), what plays (R11: `nextmap`, `queue`, `next`, `replay`,
/// `endgame`; `endround` as `RCON.md` 0.10.15 lists it beside `endgame`, its vote checked in R9), Forge's switches
/// (R12), the live settings (R13), the saves (R14), and the restarts, which go through the Superintendent's own
/// (`dedicated check`, then `state save`, both checked on 0.10.15 on 23 December 2026: `design/surface-guards.md`).
pub const CHECKED: &[(&str, Version)] = &[
    ("allow_vote", R_0_10_15),
    ("deny_vote", R_0_10_15),
    ("start_vote", R_0_10_15),
    ("pass_vote", R_0_10_15),
    ("next_map", R_0_10_15),
    ("queue_add", R_0_10_15),
    ("queue_clear", R_0_10_15),
    ("load", R_0_10_15),
    ("next", R_0_10_15),
    ("replay", R_0_10_15),
    ("end_round", R_0_10_15),
    ("end_game", R_0_10_15),
    ("forge", R_0_10_15),
    ("server_name", R_0_10_15),
    ("max_ping", R_0_10_15),
    ("team_count", R_0_10_15),
    ("joins", R_0_10_15),
    ("weight", R_0_10_15),
    ("save_state", R_0_10_15),
    ("save_forge", R_0_10_15),
    ("restart_when_empty", R_0_10_15),
    ("restart_after_game", R_0_10_15),
];

/// How a tier B block's surface is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    /// Seen on a real server: what was sent and what came back.
    Seen,
    /// From Project Reclaimer's docs alone (its `RCON.md` and `help`), not seen: assumed until it is.
    Assumed,
}

/// Each tier B block behind the guard, by its kind (the triggers' and the steps' kinds don't overlap), the newest
/// version it was checked on, and how (`design/event-rules-bots-panels.md`, 29 December 2026, a hidden test server):
///
/// - `bot_join` `{id, name}` and `bot_leave` `{id, name, reason?}`: seen, a real `reclaimer-bot` joining, quitting, going
///   quiet, kicked, banned and losing its role (Q3).
/// - `panel`, `panel_update`, `panel_hide`: the console's `panel show|update|hide`, seen (Q5): their answers, the limits
///   (4 lines, 6 buttons of 24 characters, 4 panels), and no event for any of them.
/// - `panel_press`: **assumed (0.10.15 docs only, 2026-12-29).** `RCON.md` and `help panel` name the event, nothing
///   says its fields, and nothing headless can press a panel (Q6). Its reader takes the shape tolerantly until a
///   session with the host presses one (Q7).
pub const TIER_B: &[(&str, Version, Known)] = &[
    ("bot_join", R_0_10_15, Known::Seen),
    ("bot_leave", R_0_10_15, Known::Seen),
    ("panel", R_0_10_15, Known::Seen),
    ("panel_update", R_0_10_15, Known::Seen),
    ("panel_hide", R_0_10_15, Known::Seen),
    ("panel_press", R_0_10_15, Known::Assumed),
];

/// The newest version a block's kind was checked on (a tier C step's, or a tier B block's behind the guard); none for
/// one the guard doesn't hold.
pub fn checked_on(kind: &str) -> Option<Version> {
    CHECKED.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v).or_else(|| TIER_B.iter().find(|(k, _, _)| *k == kind).map(|(_, v, _)| *v))
}

/// Whether a step's kind is tier C (it starts off as a rule with it is made: safety 3).
pub fn tier_c(kind: &str) -> bool {
    CHECKED.iter().any(|(k, _)| *k == kind)
}

/// How a tier B block's surface is known; none for one that isn't tier B.
pub fn known(kind: &str) -> Option<Known> {
    TIER_B.iter().find(|(k, _, _)| *k == kind).map(|(_, _, how)| *how)
}

/// Whether a step may go to a server running `version`: yes for a step the guard doesn't hold; else only on a known
/// version no newer than it was checked on. Why not, in words, if not.
pub fn guard(kind: &str, version: Option<Version>, server: &str) -> Result<(), String> {
    let Some(checked) = checked_on(kind) else { return Ok(()) };
    match version {
        Some(version) if version <= checked => Ok(()),
        Some(version) => Err(format!(
            "skipped: {kind} was checked on Project Reclaimer {checked}, and {server} runs {version}: it's sent again once it's checked on {version}"
        )),
        None => Err(format!("skipped: {server}'s Project Reclaimer version isn't known yet, and {kind} is sent only to a version it was checked on")),
    }
}

/// Whether a trigger's event is read from a server running `version`, as [`guard`] says it for a step: yes for one the
/// guard doesn't hold; else only on a known version no newer than it was checked on. Why not, in words, if not.
pub fn heard(kind: &str, version: Option<Version>, server: &str) -> Result<(), String> {
    let Some(checked) = checked_on(kind) else { return Ok(()) };
    match version {
        Some(version) if version <= checked => Ok(()),
        Some(version) => Err(format!(
            "{kind} isn't read on {server}: it was checked on Project Reclaimer {checked}, and {server} runs {version}; its rules fire there again once it's checked on {version}"
        )),
        None => Err(format!("{kind} isn't read on {server} yet: its Project Reclaimer version isn't known, and {kind} is read only on a version it was checked on")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_that_isnt_tier_c_always_goes() {
        assert!(guard("say", None, "Alpha").is_ok());
        assert!(checked_on("say").is_none());
    }

    #[test]
    fn a_tier_c_step_goes_only_to_a_version_it_was_checked_on() {
        let v = |text: &str| Version::parse(text);
        assert!(guard("next_map", v("0.10.15"), "Alpha").is_ok());
        assert!(guard("next_map", v("0.10.12"), "Alpha").is_ok(), "older: the same surface");
        let newer = guard("next_map", v("0.10.16"), "Alpha").unwrap_err();
        assert!(newer.contains("next_map was checked on Project Reclaimer 0.10.15, and Alpha runs 0.10.16"), "{newer}");
        assert!(guard("weight", None, "Alpha").unwrap_err().contains("version isn't known yet"));
        // Every tier C step the rules have is on the list, and nothing else is
        let tier_c = ["allow_vote", "deny_vote", "start_vote", "pass_vote", "next_map", "queue_add", "queue_clear", "load", "next", "replay", "end_round", "end_game", "forge",
            "server_name", "max_ping", "team_count", "joins", "weight", "save_state", "save_forge", "restart_when_empty", "restart_after_game"];
        assert_eq!(CHECKED.iter().map(|(k, _)| *k).collect::<Vec<_>>(), tier_c);
        for kind in ["say", "poll", "dm", "kick", "cancel_vote", "panel", "panel_hide", "bot_join"] {
            assert!(!super::tier_c(kind), "{kind} isn't tier C");
        }
        for kind in ["say", "poll", "dm", "kick", "cancel_vote"] {
            assert!(checked_on(kind).is_none(), "{kind} isn't behind the guard");
        }
    }

    #[test]
    fn bots_and_panels_are_behind_the_guard_and_panel_press_is_known_as_assumed() {
        let v = |text: &str| Version::parse(text);
        for kind in ["bot_join", "bot_leave", "panel", "panel_update", "panel_hide", "panel_press"] {
            assert_eq!(checked_on(kind), v("0.10.15"), "{kind}");
            assert!(guard(kind, v("0.10.15"), "Alpha").is_ok() && heard(kind, v("0.10.15"), "Alpha").is_ok(), "{kind}");
            assert!(guard(kind, v("0.10.16"), "Alpha").is_err() && heard(kind, None, "Alpha").is_err(), "{kind}");
        }
        assert_eq!(known("panel_press"), Some(Known::Assumed), "its fields aren't documented: assumed until the host's session");
        assert_eq!(known("bot_leave"), Some(Known::Seen));
        assert_eq!(known("say"), None);
        let newer = heard("bot_join", v("0.10.16"), "Alpha").unwrap_err();
        assert_eq!(newer, "bot_join isn't read on Alpha: it was checked on Project Reclaimer 0.10.15, and Alpha runs 0.10.16; its rules fire there again once it's checked on 0.10.16");
        assert!(heard("join", None, "Alpha").is_ok(), "a trigger the guard doesn't hold is always read");
    }
}
