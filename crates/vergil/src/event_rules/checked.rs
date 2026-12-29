//! The version guard of an event rule's tier C steps (`design/event-rules-next.md`, safety 6; D31): each step that
//! changes what a server plays or its live settings, D28's list (lifted for rules only, 26 December 2026), was checked
//! on a test server against a Project Reclaimer version (P8, research R9-R14), and is sent only to a server running that
//! version or an older one. On a newer or unknown version the step is skipped, the run says why, and the log asks for it
//! to be checked again. This is D28's own reason (the surfaces changed under us from 0.9 to 0.10), met.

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

/// The newest version a step kind was checked on; none for a step that isn't tier C.
pub fn checked_on(kind: &str) -> Option<Version> {
    CHECKED.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v)
}

/// Whether a tier C step may go to a server running `version`: yes for a step that isn't tier C; else only on a known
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
        for kind in ["say", "poll", "dm", "kick", "cancel_vote"] {
            assert!(checked_on(kind).is_none(), "{kind} isn't tier C");
        }
    }
}
