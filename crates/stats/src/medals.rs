//! Live medals (P25): Halo 3's medals worked out from the console's `kill` events as they come, **as the game awards
//! them** (decided 4 December 2026: every real Halo 3 medal is one). **The record stays the game
//! reports** (`game_medals`, the game's own medals): nothing here is kept but each kill's medals in its kill feed.
//! Behaviour from ONI RCON's spec, `design/oni-rcon/03` ("Medals (inferred from the kill feed)"); the medal names and
//! their rules are the game's: the 0.10.12 program's own medal table (its strings: each medal's key, name and rule,
//! "Kill two opponents within four seconds of one another"…) and what 86 real games' reports gave (the live servers',
//! October and November 2026; `design/health-and-stats.md`; decided 4 December 2026).
//!
//! - **Keyed by player ID** (P25), not by name: two players of one name never share a spree, and a rename keeps it.
//! - Each kill, on arrival: the victim's spree and chain end (whoever caused it). A kill by nobody, a suicide, or a
//!   team kill (killer and victim on one team, when their teams are known) earns nothing: **the game has no betrayal
//!   medal** (none in its table, none in 86 real games' 72 kinds of medal; a betrayal is a stat, `betrayals`), and
//!   its rules count opponents. Otherwise the killer's spree goes up by one, and their chain too when this kill is
//!   within [`CHAIN`] of their last (else it starts again at one).
//! - Earned, in this order: a multi-kill at a chain of 2 to 10 and on (Double Kill … Killionaire), a spree medal at
//!   exactly 5, 10 … 40 (Killing Spree … Invincible at 30, then the game's Unfrigginbelievable at 35 and
//!   Unfrigginbelievable II at 40: Huragok stopped at 30 before), Killjoy when the victim's ended spree was 5 or more,
//!   then the kill's own medal by how it was made ([`BY_KILL`], from its report byte): only those whose rule the real
//!   reports bear out exactly (each weapon's kills and its medal, the same count in 86 games).
//! - **Only what Huragok saw counts**: a new game (`phase` playing after anything but a round of the same game) starts
//!   everyone afresh. **A console signing in** (or Huragok starting) mid-game can't know a spree under way: each player
//!   on then is "spree unknown" until they die or join again ([`Medals::signed_in`]), earning no spree medal, and
//!   their spree's end no Killjoy (decided 22 December 2026; the audit of 7 December's D design question
//!   1: counted from zero, a 7-kill spree earned a second Killing Spree 5 kills later and missed the real Frenzy at
//!   10). Multi-kills, by their 4 s chain, are kept: a chain can't run across the sign-in unseen for long.
//! - **Perfection** isn't inferred from kills (the server's own rule: "Win a Slayer game with at least 15 kills and no
//!   deaths"): it's said when a game's report gives it ([`perfections`]), since 0.10.12 sends no medal event.

use std::collections::{HashMap, HashSet};

use crate::report::Game;
use crate::weapons;

/// The longest gap between two kills of one chain, in seconds (the game's "within four seconds of one another").
pub const CHAIN: f64 = 4.0;
/// A spree this long ended earns its ender Killjoy.
pub const KILLJOY_AT: u32 = 5;
/// The report's key for Perfection.
pub const PERFECTION: &str = "perfection";

/// A medal worked out live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Medal {
    /// A multi-kill: the chain it reached (2: Double Kill … 10 and on: Killionaire).
    Multi(u32),
    /// A spree medal: the spree it reached (5, 10 … 40).
    Spree(u32),
    /// Ended a spree of 5 or more.
    Killjoy,
    /// The kill's own medal by how it was made: its place in [`BY_KILL`].
    Kill(usize),
}

const MULTI: [(&str, &str); 9] = [
    ("double_kill", "Double Kill"),
    ("triple_kill", "Triple Kill"),
    ("overkill", "Overkill"),
    ("killtacular", "Killtacular"),
    ("killtrocity", "Killtrocity"),
    ("killimanjaro", "Killimanjaro"),
    ("killtastrophe", "Killtastrophe"),
    ("killpocalypse", "Killpocalypse"),
    ("killionaire", "Killionaire"),
];
/// The game's spree medals (its table: "Kill five opponents in a row without dying" … "Kill 40 …"; 35 and 40 were
/// each earned twice in the 86 real games).
const SPREES: [(u32, &str, &str); 8] = [
    (5, "killing_spree", "Killing Spree"),
    (10, "killing_frenzy", "Killing Frenzy"),
    (15, "running_riot", "Running Riot"),
    (20, "rampage", "Rampage"),
    (25, "untouchable", "Untouchable"),
    (30, "invincible", "Invincible"),
    (35, "kills_in_a_row_35", "Unfrigginbelievable"),
    (40, "kills_in_a_row_40", "Unfrigginbelievable II"),
];

/// How a kill was made, for its own medal: the report byte's weapon kinds (`weapons::NAMES`), and whether it's a
/// headshot (`None`: either).
#[derive(Clone, Copy, Debug)]
pub struct ByKill {
    /// Its key, as the game's report names it.
    pub key: &'static str,
    /// Its name, as the game shows it.
    pub name: &'static str,
    /// The weapon kinds that earn it (none: any).
    pub kinds: &'static [u8],
    /// A headshot or not (`None`: either).
    pub headshot: Option<bool>,
}

/// The game's kill medals by how a kill was made, each a rule 86 real games' reports bear out exactly (each medal's
/// count the same as its weapon's kills: Laser Kill 809, Sword Kill 374, Hammer Kill 348, Rocket Kill 1647, Brute
/// Shot Kill 305, Fuel Rod Kill 529, Sentinel Beam Kill 193; Incineration 69, the Flamethrower's 31 and the Firebomb
/// Grenade's 38; Sniper Kill 965, the sniper weapons' headshots; Headshot 4438, every other headshot of 5403). The rest
/// of the game's medals aren't worked out here: their rules need what a kill event doesn't say (an assist, health, a
/// vehicle, a flag, the hill), or the reports don't bear a rule out (Beat Down, Assassin, Splatter, grenades, Kill):
/// the game's own report says them.
pub const BY_KILL: [ByKill; 10] = [
    ByKill { key: "sniper_kill", name: "Sniper Kill", kinds: &[14, 15], headshot: Some(true) },
    ByKill { key: "headshot", name: "Headshot", kinds: &[], headshot: Some(true) },
    ByKill { key: "laser_kill", name: "Laser Kill", kinds: &[21], headshot: None },
    ByKill { key: "sword_kill", name: "Sword Kill", kinds: &[25], headshot: None },
    ByKill { key: "hammer_kill", name: "Hammer Kill", kinds: &[26], headshot: None },
    ByKill { key: "rocket_kill", name: "Rocket Kill", kinds: &[20], headshot: None },
    ByKill { key: "brute_shot_kill", name: "Brute Shot Kill", kinds: &[22], headshot: None },
    ByKill { key: "fuel_rod_cannon_kill", name: "Fuel Rod Kill", kinds: &[18], headshot: None },
    ByKill { key: "sentinel_beam_kill", name: "Sentinel Beam Kill", kinds: &[24], headshot: None },
    ByKill { key: "incineration", name: "Incineration", kinds: &[23, 30], headshot: None },
];

/// The kill's own medals by its report byte: a sniper weapon's headshot is a Sniper Kill, any other a Headshot (never
/// both), and the weapon's own (a rocket's headshot is a Headshot and a Rocket Kill, as the reports count them).
fn by_kill(report: u8) -> Vec<Medal> {
    let (kind, headshot) = (report & 63, report & 192 == 64);
    let mut earned = Vec::new();
    for (place, medal) in BY_KILL.iter().enumerate() {
        let made = medal.kinds.is_empty() || medal.kinds.contains(&kind);
        let shot = medal.headshot.is_none_or(|wanted| wanted == headshot);
        if made && shot && !(medal.key == "headshot" && earned.contains(&Medal::Kill(0))) {
            earned.push(Medal::Kill(place));
        }
    }
    earned
}

/// Every medal Huragok says live, as the game shows it: the multi-kills in order, the spree medals in order, Killjoy,
/// the kill medals by how a kill was made, and Perfection (from a game's report). What an event rule's medal trigger
/// may name (E9).
pub fn names() -> Vec<&'static str> {
    MULTI
        .iter()
        .map(|(_, name)| *name)
        .chain(SPREES.iter().map(|(_, _, name)| *name))
        .chain(["Killjoy"])
        .chain(BY_KILL.iter().map(|medal| medal.name))
        .chain(["Perfection"])
        .collect()
}

/// A medal's name as the game shows it, from its key as the reports and the kill feeds keep it (`double_kill`:
/// `Double Kill`); a key this list doesn't know is said in words (`hill_offense`: `Hill offense`).
pub fn name_of(key: &str) -> String {
    let known = MULTI
        .iter()
        .map(|(k, name)| (*k, *name))
        .chain(SPREES.iter().map(|(_, k, name)| (*k, *name)))
        .chain([("killjoy", "Killjoy"), (PERFECTION, "Perfection")])
        .chain(BY_KILL.iter().map(|medal| (medal.key, medal.name)))
        .find(|(k, _)| *k == key);
    known.map_or_else(|| crate::boards::words_of(key), |(_, name)| name.to_owned())
}

impl Medal {
    /// Its key, as the game's report names it (`double_kill`).
    pub fn key(self) -> &'static str {
        match self {
            Medal::Multi(chain) => MULTI[(chain.clamp(2, 10) - 2) as usize].0,
            Medal::Spree(spree) => SPREES.iter().find(|(at, _, _)| *at == spree).map_or("", |(_, key, _)| key),
            Medal::Killjoy => "killjoy",
            Medal::Kill(place) => BY_KILL.get(place).map_or("", |medal| medal.key),
        }
    }

    /// Its name, as the game shows it (`Double Kill`).
    pub fn name(self) -> &'static str {
        match self {
            Medal::Multi(chain) => MULTI[(chain.clamp(2, 10) - 2) as usize].1,
            Medal::Spree(spree) => SPREES.iter().find(|(at, _, _)| *at == spree).map_or("", |(_, _, name)| name),
            Medal::Killjoy => "Killjoy",
            Medal::Kill(place) => BY_KILL.get(place).map_or("", |medal| medal.name),
        }
    }
}

/// One player's run since they last died (or since Huragok began watching).
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    spree: u32,
    chain: u32,
    last: f64,
}

/// One kill, as the kill feed resolved it: who, by player ID, and their teams when known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KillSeen<'a> {
    /// When it came, seconds (Huragok's clock: the arrival, as ONI RCON's spec has it).
    pub at: f64,
    /// The killer's player ID (`None`: nobody, or not known).
    pub killer: Option<&'a str>,
    /// The victim's.
    pub victim: Option<&'a str>,
    /// The killer's team, when the game has teams and it's known.
    pub killer_team: Option<&'a str>,
    /// The victim's.
    pub victim_team: Option<&'a str>,
    /// Its report byte: how it was made (`weapons::how`), when it said.
    pub report: Option<u8>,
}

impl KillSeen<'_> {
    /// The report byte of a `kill` event's `report`, when it's one.
    pub fn report_of(report: &serde_json::Value) -> Option<u8> {
        weapons::byte(report)
    }
}

/// One server's live medals.
#[derive(Clone, Debug, Default)]
pub struct Medals {
    runs: HashMap<String, Run>,
    /// Signed in since the game began: a spree under way then is unknown, for all but [`Medals::known`].
    unknown: bool,
    /// Since then, those whose spree is known: they died, or joined.
    known: HashSet<String>,
}

impl Medals {
    /// None yet.
    pub fn new() -> Medals {
        Medals::default()
    }

    /// Everyone starts afresh: a new game.
    pub fn reset(&mut self) {
        *self = Medals::new();
    }

    /// A console signed in (or Huragok started) with a game maybe under way: nobody's spree is known until they die
    /// or join.
    pub fn signed_in() -> Medals {
        Medals { unknown: true, ..Medals::new() }
    }

    /// A player joined: their spree starts from nothing, known.
    pub fn joined(&mut self, player: &str) {
        if self.unknown {
            self.known.insert(player.to_owned());
        }
    }

    /// Whether a player's spree is known: the game seen from its start, or they died or joined since the sign-in.
    pub fn known(&self, player: &str) -> bool {
        !self.unknown || self.known.contains(player)
    }

    /// A kill: the medals its killer earned by it, in the order they're said.
    pub fn kill(&mut self, kill: KillSeen<'_>) -> Vec<Medal> {
        let ended = match kill.victim {
            // A spree begun before the sign-in ends unknown: no Killjoy for it; their next is known
            Some(victim) => {
                let spree = self.runs.remove(victim).map_or(0, |run| run.spree);
                let known = self.known(victim);
                if self.unknown {
                    self.known.insert(victim.to_owned());
                }
                if known { spree } else { 0 }
            }
            None => 0,
        };
        let Some(killer) = kill.killer.filter(|killer| !killer.is_empty()) else { return Vec::new() };
        if kill.victim == Some(killer) {
            return Vec::new(); // a suicide: the spree ended above, nobody earns anything
        }
        if let (Some(a), Some(b)) = (kill.killer_team, kill.victim_team)
            && !a.is_empty()
            && a.eq_ignore_ascii_case(b)
        {
            return Vec::new(); // a betrayal earns no medal
        }
        let spree_known = self.known(killer);
        let run = self.runs.entry(killer.to_string()).or_default();
        run.chain = if run.spree > 0 && kill.at - run.last <= CHAIN { run.chain + 1 } else { 1 };
        run.spree += 1;
        run.last = kill.at;
        let mut earned = Vec::new();
        if run.chain >= 2 {
            earned.push(Medal::Multi(run.chain.min(10)));
        }
        if spree_known && SPREES.iter().any(|(at, _, _)| *at == run.spree) {
            earned.push(Medal::Spree(run.spree));
        }
        if ended >= KILLJOY_AT {
            earned.push(Medal::Killjoy);
        }
        earned.extend(kill.report.map(by_kill).unwrap_or_default());
        earned
    }

    /// A player's spree now (0 when none).
    pub fn spree(&self, player: &str) -> u32 {
        self.runs.get(player).map_or(0, |run| run.spree)
    }
}

/// The players a game's report gives Perfection, by name (their player ID, the name they played under).
pub fn perfections(game: &Game) -> Vec<(String, String)> {
    game.players
        .iter()
        .filter(|part| part.medals.iter().any(|(medal, earned)| medal == PERFECTION && *earned > 0))
        .map(|part| (part.player_id.clone(), part.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kill<'a>(at: f64, killer: &'a str, victim: &'a str) -> KillSeen<'a> {
        KillSeen { at, killer: Some(killer), victim: Some(victim), ..KillSeen::default() }
    }

    fn names(medals: &[Medal]) -> Vec<&'static str> {
        medals.iter().map(|m| m.name()).collect()
    }

    #[test]
    fn a_chain_within_four_seconds_of_each_kill_climbs_the_multi_kills() {
        let mut medals = Medals::new();
        let said: Vec<Vec<&str>> = [0.0, 3.0, 7.0, 11.5, 12.0]
            .iter()
            .enumerate()
            .map(|(n, at)| names(&medals.kill(kill(*at, "a", &format!("v{n}")))))
            .collect();
        assert_eq!(said[0], Vec::<&str>::new());
        assert_eq!(said[1], ["Double Kill"]);
        assert_eq!(said[2], ["Triple Kill"], "4.0 s from the last: still the chain");
        assert_eq!(said[3], Vec::<&str>::new(), "4.5 s: a new chain");
        assert_eq!(said[4], ["Double Kill", "Killing Spree"], "the fifth kill without dying");
        let mut medals = Medals::new();
        let last: Vec<Medal> = (0..12).flat_map(|n| medals.kill(kill(f64::from(n), "a", &format!("v{n}")))).collect();
        assert_eq!(last.iter().filter(|m| m.key() == "killionaire").count(), 3, "10 and every chained kill after");
        assert!(names(&last).contains(&"Killing Frenzy"));
    }

    #[test]
    fn a_death_ends_the_spree_and_its_ender_earns_killjoy_but_a_suicide_or_betrayal_earns_nothing() {
        let mut medals = Medals::new();
        for n in 0..5 {
            medals.kill(kill(f64::from(n) * 10.0, "a", &format!("v{n}")));
        }
        assert_eq!(medals.spree("a"), 5);
        assert_eq!(names(&medals.kill(kill(100.0, "b", "a"))), ["Killjoy"]);
        assert_eq!(medals.spree("a"), 0);
        for n in 0..5 {
            medals.kill(kill(200.0 + f64::from(n) * 10.0, "c", &format!("w{n}")));
        }
        let suicide = KillSeen { at: 300.0, killer: Some("c"), victim: Some("c"), ..KillSeen::default() };
        assert!(medals.kill(suicide).is_empty());
        assert_eq!(medals.spree("c"), 0, "a suicide ends the spree, and nobody's Killjoy");
        let betrayal = KillSeen { at: 310.0, killer: Some("d"), victim: Some("e"), killer_team: Some("Red"), victim_team: Some("red"), report: Some(21) };
        assert!(medals.kill(betrayal).is_empty());
        assert_eq!(medals.spree("d"), 0, "a betrayal counts toward nothing");
        let nobody = KillSeen { at: 320.0, killer: None, victim: Some("d"), ..KillSeen::default() };
        assert!(medals.kill(nobody).is_empty());
    }

    #[test]
    fn players_are_kept_apart_by_id_and_a_new_game_starts_everyone_afresh() {
        let mut medals = Medals::new();
        medals.kill(kill(0.0, "id-1", "x"));
        assert_eq!(names(&medals.kill(kill(1.0, "id-1", "y"))), ["Double Kill"]);
        assert!(medals.kill(kill(2.0, "id-2", "z")).is_empty(), "another player's chain is their own");
        medals.reset();
        assert!(medals.kill(kill(3.0, "id-1", "w")).is_empty(), "the chain began before the new game");
        assert_eq!(Medal::Spree(30).key(), "invincible");
        assert_eq!(Medal::Multi(14).name(), "Killionaire");
    }

    #[test]
    fn after_a_sign_in_a_spree_under_way_earns_no_spree_medal_nor_its_end_a_killjoy_until_its_player_dies_or_joins() {
        // The console signed in mid-game: "a" was on a 7-kill spree Huragok never saw
        let mut medals = Medals::signed_in();
        let said: Vec<Medal> = (0..5).flat_map(|n| medals.kill(kill(f64::from(n) * 10.0, "a", &format!("v{n}")))).collect();
        assert!(said.is_empty(), "no second Killing Spree at what was really 12: {said:?}");
        assert!(!medals.known("a") && medals.spree("a") == 5);
        // A chain is kept: its 4 s can't hide across the sign-in for long
        assert_eq!(names(&medals.kill(kill(41.0, "a", "w"))), ["Double Kill"]);
        // Ending an unknown spree earns no Killjoy (it may have been anything); the one who died is known from now
        assert!(medals.kill(kill(60.0, "b", "a")).is_empty());
        assert!(medals.known("a"));
        let said: Vec<&str> = (0..5).flat_map(|n| names(&medals.kill(kill(100.0 + f64::from(n) * 10.0, "a", &format!("x{n}"))))).collect();
        assert_eq!(said, ["Killing Spree"], "counted from their death");
        // Someone who joined since is known from the start
        medals.joined("c");
        let said: Vec<&str> = (0..5).flat_map(|n| names(&medals.kill(kill(200.0 + f64::from(n) * 10.0, "c", &format!("y{n}"))))).collect();
        assert_eq!(said, ["Killing Spree"]);
        assert_eq!(names(&medals.kill(kill(300.0, "a", "c"))), ["Killjoy"], "a known spree's end");
        // A new game: everyone known
        medals.reset();
        assert!(medals.known("z"));
    }

    #[test]
    fn the_games_own_spree_medals_go_on_past_invincible_to_40() {
        // Decided 4 December 2026: the game's table has Unfrigginbelievable at 35 and II at 40, and real
        // reports gave each twice; Huragok's live count stopped at 30
        let mut medals = Medals::new();
        let said: Vec<Medal> = (0..41).flat_map(|n| medals.kill(kill(f64::from(n) * 10.0, "a", &format!("v{n}")))).collect();
        let sprees: Vec<&str> = said.iter().filter(|m| matches!(m, Medal::Spree(_))).map(|m| m.name()).collect();
        assert_eq!(sprees, ["Killing Spree", "Killing Frenzy", "Running Riot", "Rampage", "Untouchable", "Invincible", "Unfrigginbelievable", "Unfrigginbelievable II"]);
        assert_eq!(Medal::Spree(40).key(), "kills_in_a_row_40");
        assert_eq!(name_of("kills_in_a_row_35"), "Unfrigginbelievable");
    }

    #[test]
    fn a_kill_earns_the_games_own_medal_for_how_it_was_made_as_its_reports_count_them() {
        let made = |report: u8| {
            let mut medals = Medals::new();
            let kill = KillSeen { report: Some(report), ..kill(0.0, "a", "b") };
            names(&medals.kill(kill))
        };
        assert_eq!(made(14 + 64), ["Sniper Kill"], "a Sniper Rifle's headshot: a Sniper Kill, never a Headshot too");
        assert_eq!(made(15 + 64), ["Sniper Kill"], "the Beam Rifle's");
        assert!(made(14).is_empty(), "a sniper's body shot: nothing");
        assert_eq!(made(11 + 64), ["Headshot"], "a Battle Rifle's headshot");
        assert_eq!(made(20 + 64), ["Headshot", "Rocket Kill"], "both, as the reports count them");
        assert_eq!(made(21), ["Laser Kill"]);
        assert_eq!(made(25 + 128), ["Sword Kill"], "from behind too");
        assert_eq!(made(26), ["Hammer Kill"]);
        assert_eq!(made(20), ["Rocket Kill"]);
        assert_eq!(made(22), ["Brute Shot Kill"]);
        assert_eq!(made(18), ["Fuel Rod Kill"]);
        assert_eq!(made(24), ["Sentinel Beam Kill"]);
        assert_eq!((made(23), made(30)), (vec!["Incineration"], vec!["Incineration"]), "the Flamethrower's and the Firebomb's");
        for nothing in [11, 3, 3 + 128, 27, 28 + 128, 40 + 192, 47 + 192] {
            assert!(made(nothing).is_empty(), "{nothing}: no medal this list works out");
        }
        // After the chain and spree medals; and never for a betrayal or a suicide
        let mut medals = Medals::new();
        medals.kill(KillSeen { report: Some(21), ..kill(0.0, "a", "b") });
        assert_eq!(names(&medals.kill(KillSeen { report: Some(21), ..kill(1.0, "a", "c") })), ["Double Kill", "Laser Kill"]);
        let suicide = KillSeen { at: 5.0, killer: Some("a"), victim: Some("a"), report: Some(21), ..KillSeen::default() };
        assert!(medals.kill(suicide).is_empty());
        assert_eq!(KillSeen::report_of(&serde_json::json!(75)), Some(75));
        assert_eq!(KillSeen::report_of(&serde_json::json!(300)), None);
    }

    #[test]
    fn every_medal_said_live_is_named_as_the_game_names_it_and_none_is_a_betrayal() {
        let all = super::names();
        assert_eq!(all.len(), 9 + 8 + 1 + 10 + 1);
        assert!(all.iter().all(|name| !name.to_lowercase().contains("betray")));
        assert_eq!(name_of("fuel_rod_cannon_kill"), "Fuel Rod Kill");
        assert_eq!(name_of("hill_offense"), "Hill offense", "a key it doesn't know, in words");
        assert_eq!(name_of("perfection"), "Perfection");
    }
}
