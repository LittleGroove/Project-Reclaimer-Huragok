//! How a player is written, everywhere Huragok names one (the Python version's `core/tags.py`, decided 21
//! November 2026): `Nate Hill 1a2b3c4d (#4) [HugeGrass]`.
//!
//! - The name they go by: their name on the server they're on, else the last one seen.
//! - The first 8 characters of their player ID: anyone can type it back (`!kick 1a2b3c4d`), on any server, and it
//!   never runs out the way a #number or an @number does. A log line has the whole ID, so one search ties it to the
//!   ban lists and the records.
//! - The handle: the #number or @number that was typed, or the one to type. Left off where nobody types it back.
//! - The server they're on, in brackets, when they're on one: where the player is, never where a command ran.
//!
//! Read it from the right: the server in `[ ]`, the handle in `( )`, then 8 hex digits; what's left is the name, however
//! it's written. Names are free text (brackets, numbers, a `#` in some), so the fixed parts go at the end.

use unicode_general_category::{GeneralCategory as G, get_general_category};

/// Characters of a player ID a tag shows, and the fewest that name a player when typed.
pub const SHORT: usize = 8;
/// Project Reclaimer 0.10 names a player a few seconds after they join.
pub const NO_NAME: &str = "(no name yet)";

/// A whole player ID, as a server sends it or someone types it: 64 hex digits, either case.
pub fn is_player_id(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The start of a player ID as typed: 8 to 63 hex digits.
pub fn is_id_start(text: &str) -> bool {
    (SHORT..64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The start of a player ID, as tags show it: `1a2b3c4d`.
pub fn short_id(player_id: &str) -> String {
    player_id.trim().to_lowercase().chars().take(SHORT).collect()
}

/// A name on one line: line breaks, tabs and other control characters as spaces, white space as one space. They'd
/// break a chat line, a log line or a list's columns.
pub fn shown_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .map(|c| match get_general_category(c) {
            G::Control | G::LineSeparator | G::ParagraphSeparator => ' ',
            _ => c,
        })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A player as Huragok writes one: `Nate 1a2b3c4d (#4) [HugeGrass]`. `handle`: `#4`, `@2`, or empty; `server`: the one
/// they're on, empty for none; `whole`: the whole 64-character ID (a log line). Something that isn't a player (an
/// address, a name banned as text) has no ID to show and is written as it is.
pub fn tag(name: &str, player_id: &str, handle: &str, server: &str, whole: bool) -> String {
    let player_id = player_id.trim().to_lowercase();
    let known = is_player_id(&player_id);
    let shown = shown_name(name);
    let mut parts = vec![if !shown.is_empty() {
        shown
    } else if known {
        NO_NAME.to_owned()
    } else {
        "someone".to_owned()
    }];
    if known {
        parts.push(if whole { player_id } else { short_id(&player_id) });
    }
    if !handle.is_empty() {
        parts.push(format!("({handle})"));
    }
    if !server.is_empty() {
        parts.push(format!("[{server}]"));
    }
    parts.join(" ")
}

/// The name something was done under, when it isn't the name they go by now ("banned as Alpha"); empty when it's the
/// same in any case, or isn't known.
pub fn named_then(then: &str, now: &str) -> String {
    let (then_shown, now_shown) = (shown_name(then), shown_name(now));
    if !then_shown.is_empty() && crate::text::casefold(&then_shown) != crate::text::casefold(&now_shown) {
        then_shown
    } else {
        String::new()
    }
}

/// Text as chat lines of `limit` characters at most (the Python version's `wrap`, 120 a line), split between words; a
/// word longer than that is a line of its own; each line of the text starts a new one; blank lines are left out.
pub fn wrap(text: &str, limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > limit {
                lines.push(std::mem::take(&mut line));
                line = word.to_owned();
            } else if line.is_empty() {
                line = word.to_owned();
            } else {
                line.push(' ');
                line.push_str(word);
            }
        }
        lines.push(line);
    }
    lines.into_iter().filter(|line| !line.trim().is_empty()).collect()
}

/// Characters one chat line gets: a longer reply or line is split, word by word.
pub const CHAT_LINE: usize = 120;
