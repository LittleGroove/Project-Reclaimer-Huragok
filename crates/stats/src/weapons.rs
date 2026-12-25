//! What a kill was made with, from the console's `kill` event: its `report` byte (the Python version's
//! `servers/weapons.py`).
//!
//! Worked out from the live servers' copies, 3 November 2026: matched against the game reports' kills by weapon in 75
//! games, the byte is Halo 3's damage reporting type, the same list as the reports' weapon names. Its low six bits are
//! the weapon; +64 is a headshot; +128 on a grenade is a stick, on a melee from behind (an assassination); +192 on a
//! vehicle is a splatter, and on anything else isn't named (it's on the Warthog's and the Wraith's guns too, the Python
//! version's audit 0.6.1, 1.9). 43, 53 and 61 aren't known yet.

use serde_json::Value;

/// Each known kind, by its low six bits.
pub const NAMES: &[(u8, &str)] = &[
    (0, "the Guardians"), (1, "a fall"), (2, "a collision"), (3, "melee"), (4, "an explosion"), (5, "Magnum"),
    (6, "Plasma Pistol"), (7, "Needler"), (8, "Mauler"), (9, "SMG"), (10, "Plasma Rifle"), (11, "Battle Rifle"),
    (12, "Carbine"), (13, "Shotgun"), (14, "Sniper Rifle"), (15, "Beam Rifle"), (16, "Assault Rifle"), (17, "Spiker"),
    (18, "Fuel Rod Gun"), (19, "Missile Pod"), (20, "Rocket Launcher"), (21, "Spartan Laser"), (22, "Brute Shot"),
    (23, "Flamethrower"), (24, "Sentinel Beam"), (25, "Energy Sword"), (26, "Gravity Hammer"), (27, "Frag Grenade"),
    (28, "Plasma Grenade"), (29, "Spike Grenade"), (30, "Firebomb Grenade"), (31, "the flag"), (35, "Machine Gun Turret"),
    (36, "Plasma Cannon"), (39, "Banshee"), (40, "Ghost"), (41, "Mongoose"), (44, "Spectre"), (45, "Spectre gun"),
    (46, "Warthog"), (47, "Warthog gun"), (48, "Gauss gun"), (49, "Wraith"), (50, "Wraith gun"), (51, "Scorpion"),
    (57, "Sentinel"), (58, "a teleporter"), (60, "Elephant turret"),
];
const GRENADES: [u8; 3] = [27, 28, 29];
const MELEE: [u8; 3] = [3, 25, 26];
const VEHICLES: [u8; 7] = [39, 40, 41, 44, 46, 49, 51];

/// How a kill was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct How {
    /// "Battle Rifle", or "something" for a kind nobody's named (a mod's own).
    pub weapon: &'static str,
    /// A headshot.
    pub headshot: bool,
    /// A grenade stuck.
    pub stuck: bool,
    /// A melee from behind.
    pub from_behind: bool,
    /// A vehicle's splatter.
    pub splatter: bool,
}

impl How {
    /// As the kill feed says it: "Battle Rifle, headshot".
    pub fn words(&self) -> String {
        self.words_as(self.weapon)
    }

    /// The same, the weapon named otherwise (by its tag, for one the byte doesn't name).
    pub fn words_as(&self, weapon: &str) -> String {
        let extra = if self.headshot {
            "headshot"
        } else if self.stuck {
            "stuck"
        } else if self.from_behind {
            "from behind"
        } else if self.splatter {
            "splatter"
        } else {
            ""
        };
        if extra.is_empty() { weapon.to_string() } else { format!("{weapon}, {extra}") }
    }
}

/// A weapon's name from its tag path, as the console's `kill` event gives it (0.10.14 on): its last part, its words
/// capitalised (`objects\weapons\rifle\assault_rifle\assault_rifle` is "Assault Rifle"); "" for none.
pub fn name_of_tag(tag: &str) -> String {
    let last = tag.trim().rsplit(['\\', '/']).next().unwrap_or("");
    let words: Vec<String> = last
        .split(['_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect();
    words.join(" ")
}

fn name_of(kind: u8) -> &'static str {
    NAMES.iter().find(|(k, _)| *k == kind).map_or("something", |(_, name)| name)
}

/// The report byte, when the kill's `report` is one.
pub fn byte(report: &Value) -> Option<u8> {
    report.as_u64().filter(|v| *v < 256).map(|v| v as u8)
}

/// What the byte says. Anything that isn't a byte is "something".
pub fn how(report: &Value) -> How {
    let plain = How { weapon: "something", headshot: false, stuck: false, from_behind: false, splatter: false };
    let Some(value) = byte(report) else { return plain };
    let (kind, flags) = (value & 63, value & 192);
    let weapon = name_of(kind);
    match flags {
        192 => How { weapon, splatter: VEHICLES.contains(&kind), ..plain },
        64 => How { weapon, headshot: true, ..plain },
        128 => How { weapon, stuck: GRENADES.contains(&kind), from_behind: MELEE.contains(&kind), ..plain },
        _ => How { weapon, ..plain },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_report_byte_says_the_weapon() {
        // test_seasons_and_sides.py::test_the_report_byte_says_the_weapon
        assert_eq!(how(&json!(11)).words(), "Battle Rifle");
        assert_eq!(how(&json!(75)).words(), "Battle Rifle, headshot");
        assert_eq!(how(&json!(156)).words(), "Plasma Grenade, stuck");
        assert_eq!(how(&json!(131)).words(), "melee, from behind");
        assert_eq!(how(&json!(232)).words(), "Ghost, splatter");
        assert_eq!(how(&json!(61)).words(), "something");
        assert_eq!(how(&Value::Null).words(), "something");
        assert_eq!(how(&json!(true)).words(), "something", "a bool isn't a byte");
    }

    #[test]
    fn a_tag_path_names_its_weapon() {
        // As 0.10.15's kill event gave it (23 December 2026)
        assert_eq!(name_of_tag("objects\\weapons\\rifle\\assault_rifle\\assault_rifle"), "Assault Rifle");
        assert_eq!(name_of_tag("objects/vehicles/prowler/weapon/prowler_gun"), "Prowler Gun");
        assert_eq!(name_of_tag(""), "");
        let how = how(&json!(61 + 64));
        assert_eq!((how.words(), how.words_as("Prowler Gun")), ("something, headshot".to_string(), "Prowler Gun, headshot".to_string()));
    }

    #[test]
    fn the_kill_bytes_named() {
        // test_audit_0_6_1_stats.py::test_the_kill_bytes_named (1.9)
        assert_eq!(how(&json!(47 + 192)).words(), "Warthog gun");
        assert_eq!(how(&json!(40 + 192)).words(), "Ghost, splatter");
        let named: Vec<&str> = [1, 5, 7, 23, 30, 48].iter().map(|kind| how(&json!(kind)).weapon).collect();
        assert_eq!(named, ["a fall", "Magnum", "Needler", "Flamethrower", "Firebomb Grenade", "Gauss gun"]);
    }
}
