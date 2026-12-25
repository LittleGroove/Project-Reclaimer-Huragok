//! What Rust does to the interval messages just before schema 11 folds them into timer rules (`schema_11.sql`; the
//! audit of 7 December 2026, D2). The fold's SQL can't know which characters a rule's message refuses (every control,
//! format, private-use and unassigned one: `vergil::event_rules::words::hidden`), nor split a long message where a
//! word ends, so a message pasted with an invisible mark put its whole group's rule out of force (left out at every
//! load), and one over 240 characters was cut where the 240th fell. Here, in the migration's own transaction:
//!
//! - **every character a rule's message refuses goes**, a line break or other spacing one becoming a space;
//! - **a message longer than [`MESSAGE_MOST`] characters is split where a word ends** into messages of at most that,
//!   kept in their place in turn, so nothing a host wrote is lost (the Python version said a message of any length).
//!
//! The SQL then does what it always did (braces to brackets, the group's rules), on messages a rule takes whole.

use rusqlite::{Connection, params};
use unicode_general_category::{GeneralCategory, get_general_category};

/// The longest message a rule holds: `vergil::event_rules::words::MESSAGE_MOST`, one line of chat.
pub const MESSAGE_MOST: usize = 240;

/// Whether a character can't be in a rule's words: a control, format (invisible), private-use or unassigned one, as
/// `vergil::event_rules::words::hidden` says (a test there holds the two the same).
pub fn hidden(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::PrivateUse | GeneralCategory::Unassigned | GeneralCategory::Surrogate
    ) || matches!(ch, '\u{2028}' | '\u{2029}')
}

/// A message's text as a rule can hold it: what a rule refuses gone (spacing as a space), split where a word ends
/// into parts of at most [`MESSAGE_MOST`] characters. None when nothing's left.
pub fn message(text: &str) -> Vec<String> {
    let cleaned: String = text.chars().filter_map(|ch| if !hidden(ch) { Some(ch) } else if ch.is_whitespace() { Some(' ') } else { None }).collect();
    let mut parts = Vec::new();
    let mut rest = cleaned.trim();
    while let Some((cut, _)) = rest.char_indices().nth(MESSAGE_MOST) {
        // Where a word ends at or before the cut (the cut itself when a space is there), else the cut: never mid-letter
        let at = if rest[cut..].starts_with(char::is_whitespace) { cut } else { rest[..cut].rfind(char::is_whitespace).filter(|at| *at > 0).unwrap_or(cut) };
        parts.push(rest[..at].trim_end().to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest.to_owned());
    }
    parts
}

/// The interval messages made ready for the fold, in their order (position, then id): rewritten only when one
/// changes, each part of a split message in its place.
pub fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    let rows: Vec<(Option<i64>, i64, String)> = conn
        .prepare("SELECT server, every, text FROM interval_messages ORDER BY position, id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let ready: Vec<(Option<i64>, i64, Vec<String>)> = rows.iter().map(|(server, every, text)| (*server, *every, message(text))).collect();
    if rows.iter().zip(&ready).all(|((_, _, text), (_, _, parts))| parts.len() == 1 && parts[0] == *text) {
        return Ok(());
    }
    conn.execute("DELETE FROM interval_messages", [])?;
    let mut position = 0i64;
    for (server, every, parts) in ready {
        for part in parts {
            conn.execute("INSERT INTO interval_messages (server, every, text, position) VALUES (?1, ?2, ?3, ?4)", params![server, every, part, position])?;
            position += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_rule_refuses_goes_and_spacing_becomes_a_space() {
        assert_eq!(message("Join us on Discord\u{200e}"), ["Join us on Discord"], "a left-to-right mark");
        assert_eq!(message("a\u{202e}b\u{2066}c\u{2060}d\u{e000}e\u{7}f"), ["abcdef"], "bidi controls, a word joiner, private use, a bell");
        assert_eq!(message("one\ntwo\tthree\u{85}four\u{2028}five"), ["one two three four five"]);
        assert_eq!(message("flag \u{1f3f4}\u{e0067}\u{e0062}\u{e007f}"), ["flag \u{1f3f4}"], "a flag's tag characters");
        assert_eq!(message(" \u{200b} "), Vec::<String>::new(), "nothing left");
        assert_eq!(message("Plain {player} text"), ["Plain {player} text"], "braces are the SQL's to change");
    }

    #[test]
    fn a_long_message_is_split_where_a_word_ends_never_cut() {
        let long = format!("{} the end.", "Read the house rules in our Discord before you play. ".repeat(6));
        let parts = message(&long);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| p.chars().count() <= MESSAGE_MOST && !p.starts_with(' ') && !p.ends_with(' ')));
        let words = |text: &str| text.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(words(&parts.join(" ")), words(&long), "every word kept, in order");
        assert!(parts[0].ends_with("Read the house rules in our"), "{}", parts[0]);
        // One word longer than a message: cut at the most, by characters
        let word = "é".repeat(MESSAGE_MOST + 10);
        assert_eq!(message(&word).iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [MESSAGE_MOST, 10]);
        assert_eq!(message(&"x".repeat(MESSAGE_MOST)).len(), 1, "240 is still one");
    }
}
