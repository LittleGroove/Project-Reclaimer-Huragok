//! The parts tiers B and C share (`design/event-rules-next.md`, built on `design/event-rules-research.md`, R4-R14):
//! how a vote ends ([`VoteEnd`]), a game as a map and a mode ([`Game`]), and the words each console step takes,
//! checked here as a rule is kept because the server checks little of it itself: a colour `say --color` takes (R7), a
//! poll's answers (R5: an answer never runs a command), the votes `startvote` calls (R9), Forge's switches and their
//! values (R12: the server takes any value), a weight's name and number (R13: the server takes any name), a Forge
//! save's name in the server's own terms with a `rule-` prefix (R14), a ping limit and a team count.

use serde::{Deserialize, Serialize};

use super::words;

/// How a players' vote ended (R4: the `vote` event's states after `called`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoteEnd {
    /// It passed.
    Passed,
    /// It failed (not enough yes, or nobody answered in its 30 s).
    Failed,
    /// It was cancelled (`cancelvote`).
    Cancelled,
}

impl VoteEnd {
    /// Every one, in the order the editors offer them.
    pub const ALL: [VoteEnd; 3] = [VoteEnd::Passed, VoteEnd::Failed, VoteEnd::Cancelled];

    /// As a line and the `vote` event write it.
    pub fn word(self) -> &'static str {
        match self {
            VoteEnd::Passed => "passed",
            VoteEnd::Failed => "failed",
            VoteEnd::Cancelled => "cancelled",
        }
    }

    /// From a line's word (or the event's state).
    pub fn parse(word: &str) -> Option<VoteEnd> {
        match word.trim().to_lowercase().as_str() {
            "passed" | "pass" => Some(VoteEnd::Passed),
            "failed" | "fail" => Some(VoteEnd::Failed),
            "cancelled" | "canceled" | "cancel" => Some(VoteEnd::Cancelled),
            _ => None,
        }
    }

    /// In a read-back: "passes".
    pub fn said(self) -> &'static str {
        match self {
            VoteEnd::Passed => "passes",
            VoteEnd::Failed => "fails",
            VoteEnd::Cancelled => "is cancelled",
        }
    }
}

/// A game: a map and, for most steps, a mode (none: the mode played now, as `nextmap` and `queue add` take it).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Game {
    /// The map, as the server names it (`Guardian`, `workshop:<item>/<map>`).
    pub map: String,
    /// The mode (`Slayer`, `Capture the Flag`); none: the one played now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// What separates a map from a mode on a line when either has a space in it: `Last Resort || Capture the Flag`.
pub const GAME_SEPARATOR: &str = " || ";

impl Game {
    /// Itself checked: each name one line of 1 to [`NAME_MOST`] characters, no `|` (a line's separator). The server
    /// says whether it has them (R11: a map it doesn't have is refused in its own words, said in the run).
    pub fn checked(self) -> Result<Game, String> {
        Ok(Game { map: name_of("a map", &self.map)?, mode: self.mode.map(|m| name_of("a mode", &m)).transpose()? })
    }

    /// As a line writes it: `Guardian Slayer`, `Last Resort || Capture the Flag`, `Guardian`.
    pub fn word(&self) -> String {
        match &self.mode {
            None => self.map.clone(),
            Some(mode) if !self.map.contains(' ') && !mode.contains(' ') => format!("{} {mode}", self.map),
            Some(mode) => format!("{}{GAME_SEPARATOR}{mode}", self.map),
        }
    }

    /// From a line's words: a map and a mode joined by ` || `, or one or two words; `mode` whether a mode must be
    /// given.
    pub fn parse(text: &str, mode: bool) -> Result<Game, String> {
        let text = text.trim();
        let wrong = || {
            format!("a game is a map, then its mode, with || between them when either has a space (Guardian Slayer, Last Resort || Capture the Flag), not `{text}`")
        };
        let game = match text.split_once("||") {
            Some((map, rest)) => Game { map: map.trim().to_owned(), mode: Some(rest.trim().to_owned()) },
            None => {
                let words: Vec<&str> = text.split_whitespace().collect();
                match words.as_slice() {
                    [map] => Game { map: (*map).to_owned(), mode: None },
                    [map, mode] => Game { map: (*map).to_owned(), mode: Some((*mode).to_owned()) },
                    _ => return Err(wrong()),
                }
            }
        };
        if mode && game.mode.is_none() {
            return Err(format!("this step plays a map and a mode: write both (Guardian Slayer), not `{text}`"));
        }
        game.checked()
    }

    /// In a read-back and a run: "Slayer on Guardian", "Guardian (in the mode played now)".
    pub fn said(&self) -> String {
        match &self.mode {
            Some(mode) => format!("{mode} on {}", self.map),
            None => format!("{} (in the mode played now)", self.map),
        }
    }
}

/// The longest map, mode or weight name.
pub const NAME_MOST: usize = 64;

/// A map's or a mode's name, checked: one line, 1 to [`NAME_MOST`] characters, no `|`.
pub fn name_of(what: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MOST || name.chars().any(words::hidden) || name.contains('|') {
        return Err(format!("{what}'s name is one line of 1 to {NAME_MOST} characters with no | in it, not `{name}`"));
    }
    Ok(name.to_owned())
}

/// The votes `startvote` calls (R9).
pub const START_VOTES: [&str; 6] = ["endround", "endgame", "shuffle", "balance", "kick", "playlist"];

/// What a `start_vote` calls, in a read-back.
pub fn vote_said(vote: &str) -> &'static str {
    match vote {
        "endround" => "a vote to end the round",
        "endgame" => "a vote to end the game",
        "shuffle" => "a vote to shuffle the teams",
        "balance" => "a vote to balance the teams (the server takes one only between rounds)",
        "kick" => "a vote to kick the player (never staff)",
        _ => "the playlist's ballot",
    }
}

/// Forge's switches `mapswitch` takes (R12, with `freezeai` from the in-game help).
pub const FORGE_SWITCHES: [&str; 9] = ["gravity", "noclip", "walls", "guardians", "respawn", "pause", "sky", "atmosphere", "freezeai"];
/// Gravity's range, in percent (PROPOSED: the server takes any; 50 and 500 were seen taken, R12).
pub const GRAVITY: (u32, u32) = (10, 500);

/// A Forge switch's value, checked by Huragok (the server checks nothing, R12): on or off for the switches that are
/// one or the other; gravity a percentage or off; a sky's name or off; the atmosphere as `<key>=<value>` words or off.
pub fn forge_value(switch: &str, value: &str) -> Result<String, String> {
    let value = value.trim().to_lowercase();
    let word = |v: &str| !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    match switch {
        "noclip" | "walls" | "guardians" | "respawn" | "pause" | "freezeai" => {
            if value == "on" || value == "off" {
                Ok(value)
            } else {
                Err(format!("forge {switch} is on or off, not `{value}`"))
            }
        }
        "gravity" => {
            if value == "off" {
                return Ok(value);
            }
            let percent: u32 = value.trim_end_matches('%').parse().map_err(|_| format!("forge gravity is a percentage ({}-{}) or off, not `{value}`", GRAVITY.0, GRAVITY.1))?;
            if percent < GRAVITY.0 || percent > GRAVITY.1 {
                return Err(format!("forge gravity goes from {} to {} percent (or off), not {percent}", GRAVITY.0, GRAVITY.1));
            }
            Ok(percent.to_string())
        }
        "sky" => {
            if word(&value) {
                Ok(value)
            } else {
                Err(format!("forge sky is a sky's name (letters, digits, _ or -) or off, not `{value}`"))
            }
        }
        "atmosphere" => {
            if value == "off" {
                return Ok(value);
            }
            let pairs: Vec<&str> = value.split_whitespace().collect();
            let fine = !pairs.is_empty() && pairs.len() <= 8 && pairs.iter().all(|p| p.split_once('=').is_some_and(|(k, v)| word(k) && word(v)));
            if fine { Ok(pairs.join(" ")) } else { Err(format!("forge atmosphere is off or <key>=<value> words (fog=off), not `{value}`")) }
        }
        other => Err(format!("`{other}` isn't a Forge switch: {}", FORGE_SWITCHES.join(", "))),
    }
}

/// What a weight is on: a map, a game type, or a map in a mode (`weight map|gametype|game`).
pub const WEIGHT_OF: [&str; 3] = ["map", "gametype", "game"];
/// The most a weight is (R13: 0 through 10).
pub const WEIGHT_MOST: u32 = 10;

/// The ping limit's range, in milliseconds (PROPOSED: the server's own range isn't documented).
pub const PING: (u32, u32) = (20, 1000);
/// `teamcount`'s range (R13: "Usage: teamcount [2-64]").
pub const TEAM_COUNT: (u32, u32) = (2, 64);

/// A poll's answers, the fewest and the most (R5).
pub const POLL_ANSWERS: (usize, usize) = (2, 6);
/// How long a poll stays open, seconds (R5).
pub const POLL_SECONDS: (u32, u32) = (10, 300);

/// A poll's answer, checked: a message (placeholders and all), never with a `|` in it: the server reads
/// `"Label | command"` as an answer that runs the command if it wins, as the console (R5).
pub fn poll_answer(text: &str) -> Result<String, String> {
    if text.contains('|') {
        return Err(format!("a poll's answer has no | in it: the server would run what follows it as a command if it won, not `{}`", text.trim()));
    }
    let text = words::message(text)?;
    if text.chars().count() > 80 {
        return Err("a poll's answer is 80 characters at most".to_owned());
    }
    Ok(text)
}

/// The prefix of every Forge map a rule saves (R14's PROPOSED, taken): a rule never writes over the host's own maps.
pub const SAVE_PREFIX: &str = "rule-";
/// The longest Forge save name the server takes (R14: 1 to 48 characters).
pub const SAVE_MOST: usize = 48;

/// A Forge save's name as the server writes it, `rule-` and all: `rule-<name>`, or with no name the date and time
/// (`rule-2026-12-29 20.05`). Checked in the server's own terms (R14): letters, digits, spaces and `- _ ( ) . ' ! ,`,
/// not starting or ending with a space or a dot, 48 characters at most.
pub fn save_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let whole = if name.to_lowercase().starts_with(SAVE_PREFIX) { name.to_owned() } else { format!("{SAVE_PREFIX}{name}") };
    let allowed = |c: char| c.is_alphanumeric() || " -_().'!,".contains(c);
    if name.is_empty() || !whole.chars().all(allowed) || whole.ends_with(' ') || whole.ends_with('.') || whole.chars().count() > SAVE_MOST {
        return Err(format!(
            "a Forge save's name is letters, digits, spaces and - _ ( ) . ' ! , not ending in a space or a dot, {} characters at most with Huragok's `{SAVE_PREFIX}` before it, not `{name}`",
            SAVE_MOST
        ));
    }
    Ok(whole)
}

/// The colours `say --color` refused when the research tried them (R7, 0.10.15): too dark to read, or a red, an
/// orange or a gold that passes for the game's own warnings. Refused as a rule is kept (the research's PROPOSED); a
/// colour the server still refuses at firing is said in the run, never tried again in another.
pub const COLOURS_REFUSED: [(&str, &str); 17] = [
    ("#000000", "too dark to read in chat"),
    ("#202020", "too dark to read in chat"),
    ("#404040", "too dark to read in chat"),
    ("#606060", "too dark to read in chat"),
    ("#cc3333", "too dark to read in chat"),
    ("#8b0000", "too dark to read in chat"),
    ("#a52a2a", "too dark to read in chat"),
    ("#0000ff", "too dark to read in chat"),
    ("#000080", "too dark to read in chat"),
    ("#4169e1", "too dark to read in chat"),
    ("#008000", "too dark to read in chat"),
    ("#800080", "too dark to read in chat"),
    ("#ff0000", "a red, which passes for the game's own warnings"),
    ("#ff8800", "an orange, which passes for the game's own warnings"),
    ("#ffa500", "an orange, which passes for the game's own warnings"),
    ("#ffd700", "a gold, which passes for the game's own warnings"),
    ("#daa520", "a gold, which passes for the game's own warnings"),
];

/// A `say`'s colour, checked: `#RRGGBB` (kept in lower case), and none the server was seen to refuse (R7).
pub fn colour(text: &str) -> Result<String, String> {
    let colour = text.trim().to_lowercase();
    let hex = colour.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("a colour is #RRGGBB, as #33aaff, not `{}`", text.trim()));
    }
    if let Some((_, why)) = COLOURS_REFUSED.iter().find(|(c, _)| *c == colour) {
        return Err(format!("the server refuses {colour}: {why} (try one such as #33aaff, #00ffff or #ff69b4)"));
    }
    Ok(colour)
}

/// A service tag, checked: 1 to 4 letters or digits, as the game gives them (kept as written; matched in any case).
pub fn tag(text: &str) -> Result<String, String> {
    let tag = text.trim();
    if tag.is_empty() || tag.chars().count() > 4 || !tag.chars().all(|c| c.is_alphanumeric()) {
        return Err(format!("a service tag is 1 to 4 letters or digits, not `{tag}`"));
    }
    Ok(tag.to_owned())
}

/// The word `device` takes for a player the server has no device fingerprint for.
pub const NO_DEVICE: &str = "none";

/// A device fingerprint as `players`' `device` gives it, checked: one word of 1 to 128 characters with no comma, or
/// [`NO_DEVICE`]. What a fingerprint looks like wasn't seen (the research's players had none, R6's transcripts), so only
/// its shape is checked.
pub fn device(text: &str) -> Result<String, String> {
    let device = text.trim();
    if device.eq_ignore_ascii_case(NO_DEVICE) {
        return Ok(NO_DEVICE.to_owned());
    }
    if device.is_empty() || device.chars().count() > 128 || device.chars().any(|c| c.is_whitespace() || c == ',' || words::hidden(c)) {
        return Err(format!("a device is its fingerprint as players shows it (one word), or none, not `{device}`"));
    }
    Ok(device.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_a_map_and_a_mode_with_a_separator_when_either_has_a_space() {
        let read = |text: &str| Game::parse(text, false).unwrap();
        assert_eq!(read("Guardian Slayer"), Game { map: "Guardian".into(), mode: Some("Slayer".into()) });
        assert_eq!(read("Last Resort || Capture the Flag"), Game { map: "Last Resort".into(), mode: Some("Capture the Flag".into()) });
        assert_eq!(read("workshop:3850363520/Test Island || Slayer").map, "workshop:3850363520/Test Island");
        assert_eq!(read("Guardian").mode, None);
        for game in [read("Guardian Slayer"), read("Last Resort || Capture the Flag"), read("Guardian")] {
            assert_eq!(Game::parse(&game.word(), false).unwrap(), game, "{}", game.word());
        }
        assert!(Game::parse("Last Resort Capture the Flag", false).unwrap_err().contains("||"));
        assert!(Game::parse("Guardian", true).unwrap_err().contains("write both"));
        assert_eq!(read("Guardian Slayer").said(), "Slayer on Guardian");
    }

    #[test]
    fn the_values_the_server_takes_blind_are_checked_here() {
        assert_eq!(forge_value("gravity", "50%").unwrap(), "50");
        assert!(forge_value("gravity", "5000").unwrap_err().contains("10 to 500"));
        assert_eq!(forge_value("noclip", "ON").unwrap(), "on");
        assert!(forge_value("walls", "maybe").is_err());
        assert_eq!(forge_value("atmosphere", "fog=off").unwrap(), "fog=off");
        assert!(forge_value("atmosphere", "fog").is_err());
        assert!(forge_value("teleport", "on").unwrap_err().contains("isn't a Forge switch"));
        assert!(poll_answer("Oddball | say hi").unwrap_err().contains("run what follows it as a command"));
        assert_eq!(poll_answer(" Slayer ").unwrap(), "Slayer");
        assert_eq!(save_name("My Map").unwrap(), "rule-My Map");
        assert_eq!(save_name("rule-Night").unwrap(), "rule-Night", "never twice");
        assert!(save_name("bad/name").is_err() && save_name("ends.").is_err() && save_name(&"x".repeat(44)).is_err());
        assert_eq!(colour("#33AAFF").unwrap(), "#33aaff");
        assert!(colour("33aaff").unwrap_err().contains("#RRGGBB"));
        assert!(colour("#ff0000").unwrap_err().contains("game's own warnings"));
        assert!(colour("#404040").unwrap_err().contains("too dark"));
        assert!(tag("ABCDE").is_err() && tag("AB1").is_ok());
        assert_eq!(device("None").unwrap(), "none");
        assert!(device("two words").is_err());
        assert_eq!(VoteEnd::parse("canceled"), Some(VoteEnd::Cancelled), "either spelling");
    }
}
