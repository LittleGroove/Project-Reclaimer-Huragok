//! An event rule's own words: its name and its messages, and the placeholders a message may name (Huragok's own:
//! `{player}`, `{server}`…). Filling them in comes with the steps (stage 4); what's here is what's refused.

use unicode_general_category::{GeneralCategory, get_general_category};

/// The longest message: one line of chat, after filling in too.
pub const MESSAGE_MOST: usize = 240;
/// The longest name.
pub const NAME_MOST: usize = 80;

/// Every placeholder a message may name. Always filled: `server`, `players`, `slots`, `map`, `mode`, `staff`,
/// `time`, `fps`, `date`; by trigger: `player`, `target`, `victim`, `killer`, `medal`, `kills`, `down`, `reason`,
/// `words`, `answer` (the answer that won a poll), `bot` and `bot_id` (a bot that came or went), `panel` and `button` (a
/// panel's button pressed); the player's: `player_id`, `team` (a `team_score`'s team when there's no player), `rank`,
/// `deaths`, `kd`, `visits`, `first_seen`; `next` (the next game, once `status` has said it); `left` (how long the mark
/// that matched has left); and `rule`, the rule's name. Besides these, `{count:<name>}` is a counter's value
/// ([`COUNT_PREFIX`]).
pub const PLACEHOLDERS: [&str; 33] = [
    "server", "players", "slots", "map", "mode", "staff", "time", "fps", "player", "target", "victim", "medal", "kills", "down", "rule", "date", "killer",
    "reason", "words", "player_id", "team", "rank", "deaths", "kd", "visits", "first_seen", "next", "left", "answer", "bot", "bot_id", "panel", "button",
];

/// What starts a counter's placeholder: `{count:kills_today}`.
pub const COUNT_PREFIX: &str = "count:";

/// Whether a character can't be in a rule's words: a control, format (invisible), private-use or unassigned one.
pub fn hidden(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::PrivateUse | GeneralCategory::Unassigned | GeneralCategory::Surrogate
    ) || matches!(ch, '\u{2028}' | '\u{2029}')
}

/// A name, trimmed, or why it can't be one.
pub fn name(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a rule needs a name".to_owned());
    }
    if text.chars().count() > NAME_MOST {
        return Err(format!("a name is {NAME_MOST} characters at most"));
    }
    if text.chars().any(hidden) {
        return Err("a name is one line, with no control or invisible characters".to_owned());
    }
    Ok(text.to_owned())
}

/// A message, trimmed, or why it can't be one: one line of at most [`MESSAGE_MOST`] characters, not blank, every
/// `{placeholder}` one Huragok knows.
pub fn message(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a message can't be empty".to_owned());
    }
    if text.chars().count() > MESSAGE_MOST {
        return Err(format!("a message is {MESSAGE_MOST} characters at most"));
    }
    if text.chars().any(hidden) {
        return Err("a message is one line, with no control or invisible characters".to_owned());
    }
    for name in placeholders(text)? {
        if let Some(counter) = name.strip_prefix(COUNT_PREFIX) {
            super::parts::tidy_name("counter", counter).map_err(|why| format!("{{{name}}}: {why}"))?;
            continue;
        }
        if !PLACEHOLDERS.contains(&name) {
            return Err(format!(
                "{{{name}}} isn't a placeholder Huragok knows (it knows {}, and {{count:<a counter's name>}})",
                PLACEHOLDERS.map(|p| format!("{{{p}}}")).join(", ")
            ));
        }
    }
    Ok(text.to_owned())
}

/// The placeholders a message names, in order, or why its braces don't close.
pub fn placeholders(text: &str) -> Result<Vec<&str>, String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err("a `{` that isn't closed: a placeholder is a name in braces, like {player}".to_owned());
        };
        found.push(&after[..close]);
        rest = &after[close + 1..];
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_one_line_with_known_placeholders() {
        assert_eq!(message("  Welcome, {player}! {players}/{slots} on {server}.  ").unwrap(), "Welcome, {player}! {players}/{slots} on {server}.");
        assert!(message("   ").unwrap_err().contains("empty"));
        assert!(message(&"x".repeat(241)).unwrap_err().contains("240"));
        assert!(message(&"é".repeat(240)).is_ok(), "characters, not bytes");
        assert!(message("two\nlines").unwrap_err().contains("one line"));
        assert!(message("zero\u{200b}width").unwrap_err().contains("invisible"));
        assert!(message("hi {plyer}").unwrap_err().contains("{plyer} isn't a placeholder"));
        assert!(message("hi {}").unwrap_err().contains("{} isn't a placeholder"));
        assert!(message("hi {player").unwrap_err().contains("isn't closed"));
        assert!(message("a } alone is fine").is_ok());
        assert!(message("{count:kills_today} kills today, {left} left, {player_id}").is_ok());
        assert!(message("{count:Kills Today}").unwrap_err().contains("letters, digits or _"));
        assert_eq!(placeholders("{fps} and {fps} {time}").unwrap(), ["fps", "fps", "time"]);
    }

    #[test]
    fn the_folds_cleaning_refuses_what_a_message_refuses() {
        // Schema 11's fold makes the old interval messages ones a rule holds (db::fold): the same characters, the same
        // length
        assert_eq!(db::fold::MESSAGE_MOST, MESSAGE_MOST);
        let differ: Vec<u32> = (0..=0x10ffffu32).filter_map(char::from_u32).filter(|ch| hidden(*ch) != db::fold::hidden(*ch)).map(u32::from).take(5).collect();
        assert!(differ.is_empty(), "{differ:x?}");
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(name("  Welcome  ").unwrap(), "Welcome");
        assert!(name("").is_err() && name(&"n".repeat(81)).is_err() && name("a\tb").is_err());
        assert!(name(&"n".repeat(80)).is_ok());
    }
}
