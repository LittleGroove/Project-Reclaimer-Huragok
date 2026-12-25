//! Text from players and servers, as it may be posted: no address ever, and no formatting of their own, so nothing
//! they type can look like the bot's own heading, hide a link behind words, or ping anyone (the Python version's
//! `cards.clean`). A player is written the one way (`vergil::tag`), with the start of their ID in a code box:
//! `Nate `1a2b3c4d` [HugeGrass]`. Something written for Discord already is a [`Shown`], and is never cleaned twice
//! (cleaning twice put a backslash before every `_` in a name: the identity audit of 21 November 2026).

use vergil::tag::{is_player_id, shown_name, short_id};

/// Words made for Discord already: cleaned, with formatting of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown(pub String);

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Shown {
    /// The words.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_ipv4_at(chars: &[char], start: usize) -> Option<usize> {
    // d{1,3}(.d{1,3}){3}(:d+)?, on a word boundary
    if start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '.') {
        return None;
    }
    let mut at = start;
    for group in 0..4 {
        let begin = at;
        while at < chars.len() && chars[at].is_ascii_digit() && at - begin < 3 {
            at += 1;
        }
        if at == begin {
            return None;
        }
        if group < 3 {
            if at < chars.len() && chars[at] == '.' {
                at += 1;
            } else {
                return None;
            }
        }
    }
    if at < chars.len() && chars[at].is_ascii_digit() {
        return None;
    }
    if at + 1 < chars.len() && chars[at] == ':' && chars[at + 1].is_ascii_digit() {
        at += 1;
        while at < chars.len() && chars[at].is_ascii_digit() {
            at += 1;
        }
    }
    Some(at)
}

fn is_ipv6_at(chars: &[char], start: usize) -> Option<usize> {
    // As the Python version's pattern: (h{1,4}:){3,7}h{0,4}, or (h{1,4}:){1,6}:[h:]*, on a word boundary
    if start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        return None;
    }
    let mut at = start;
    let mut groups = 0;
    loop {
        let begin = at;
        while at < chars.len() && chars[at].is_ascii_hexdigit() && at - begin < 4 {
            at += 1;
        }
        if at > begin && at < chars.len() && chars[at] == ':' && groups < 7 {
            at += 1;
            groups += 1;
            if at < chars.len() && chars[at] == ':' && (1..=6).contains(&groups) {
                at += 1;
                while at < chars.len() && (chars[at].is_ascii_hexdigit() || chars[at] == ':') {
                    at += 1;
                }
                return Some(at);
            }
            continue;
        }
        at = begin;
        break;
    }
    if groups < 3 {
        return None;
    }
    let begin = at;
    while at < chars.len() && chars[at].is_ascii_hexdigit() && at - begin < 4 {
        at += 1;
    }
    let ends_word = at == chars.len() || !(chars[at].is_alphanumeric() || chars[at] == '_');
    (ends_word || at > begin).then_some(at)
}

/// Every address taken out: `(hidden)` in its place.
pub fn no_addresses(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        if chars[at].is_ascii_digit()
            && let Some(end) = is_ipv4_at(&chars, at)
        {
            out.push_str("(hidden)");
            at = end;
            continue;
        }
        if (chars[at].is_ascii_hexdigit() || chars[at] == ':')
            && let Some(end) = is_ipv6_at(&chars, at)
        {
            out.push_str("(hidden)");
            at = end;
            continue;
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

/// Text from a player or a server as it may be posted in a channel: no addresses, its formatting escaped, its line
/// starts unable to make a heading or a list, and an `@` that can't ping.
pub fn clean(text: &str) -> String {
    clean_for(text, true)
}

/// The characters that turn the direction of what follows them (embeddings, overrides, isolates): one in a name or a
/// chat line would show the rest of a card's line backwards (audit 2026-12-07, C15). Taken out of everything cleaned.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// The text without [`turns_text`]'s characters.
fn not_turned(text: &str) -> String {
    text.chars().filter(|c| !turns_text(*c)).collect()
}

/// As [`clean`]; `for_a_channel` false for an answer only one person reads, where `@1` has to stay copyable.
pub fn clean_for(text: &str, for_a_channel: bool) -> String {
    // Before anything is looked for: one between an address's digits or before a heading's # hides neither
    let plain = no_addresses(&not_turned(text));
    let mut out = String::with_capacity(plain.len() + 8);
    for (index, line) in plain.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        let lead = &line[..line.len() - trimmed.len()];
        out.push_str(lead);
        let starts = ["### ", "## ", "# ", "-# ", "- "];
        let numbered = trimmed.find(". ").is_some_and(|dot| dot > 0 && trimmed[..dot].bytes().all(|b| b.is_ascii_digit()));
        if starts.iter().any(|s| trimmed.starts_with(s)) || numbered {
            out.push('\\');
        }
        for c in trimmed.chars() {
            if matches!(c, '*' | '_' | '~' | '`' | '|' | '>' | '\\' | '[' | ']') {
                out.push('\\');
            }
            out.push(c);
            if c == '@' && for_a_channel {
                out.push('\u{200b}');
            }
        }
    }
    out
}

/// A player as Discord shows one: their name cleaned, the start of their ID in a code box, the handle (`#4`) where
/// whoever reads it can type it, the server they're on in brackets. `bold`: the name in bold, as a card's line has
/// whoever it's about.
pub fn tagged(name: &str, player_id: &str, server: &str, handle: &str, bold: bool) -> Shown {
    let player_id = player_id.trim().to_lowercase();
    let known = is_player_id(&player_id);
    let shown = clean(&shown_name(name));
    let mut parts = Vec::new();
    if !shown.is_empty() {
        parts.push(if bold { format!("**{shown}**") } else { shown });
    } else if known {
        parts.push(vergil::tag::NO_NAME.to_owned());
    } else {
        parts.push("someone".to_owned());
    }
    if known {
        parts.push(format!("`{}`", short_id(&player_id)));
    }
    if !handle.is_empty() {
        parts.push(format!("({})", clean(handle)));
    }
    let server = shown_name(server);
    if !server.is_empty() {
        parts.push(format!("[{}]", clean(&server)));
    }
    Shown(parts.join(" "))
}

/// The same in plain words, for what Discord shows without formatting: a choice, a menu's line, a form's title, a
/// thread's name.
pub fn label(name: &str, player_id: &str, server: &str, handle: &str) -> String {
    vergil::tag::tag(&not_turned(name), player_id, handle, &shown_name(&not_turned(server)), false)
}

/// A whole player ID cut to its start for whoever may not see one: below admin, and in every public answer (the
/// Python version's `ranks.as_they_may_see`).
pub fn cut_ids(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let boundary = at == 0 || !chars[at - 1].is_ascii_alphanumeric();
        if boundary && at + 64 <= chars.len() && chars[at..at + 64].iter().all(char::is_ascii_hexdigit) && (at + 64 == chars.len() || !chars[at + 64].is_ascii_alphanumeric()) {
            out.extend(chars[at..at + 8].iter());
            at += 64;
            continue;
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

/// A Discord name like a part's ("vergil", "clyde") shown as "vergil (Discord)", so nobody passes for the bot.
pub fn member_name(name: &str) -> String {
    let plain = shown_name(name);
    let lower = plain.to_lowercase();
    if ["vergil", "superintendent", "huragok", "clyde", "discord"].iter().any(|n| lower == *n) { format!("{plain} (Discord)") } else { plain }
}

/// Cut to `most` characters, ending with `…` when it was longer.
pub fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(most.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_address_is_ever_posted() {
        assert_eq!(no_addresses("joined from 203.0.113.7:49176 today"), "joined from (hidden) today");
        assert_eq!(no_addresses("v6 2001:db8::1 here"), "v6 (hidden) here");
        assert_eq!(no_addresses("version 0.10.12 and 1.2.3"), "version 0.10.12 and 1.2.3", "a version isn't an address");
    }

    #[test]
    fn what_players_type_cant_format_ping_or_head_a_card() {
        assert_eq!(clean("**bold** _it_ `code`"), "\\*\\*bold\\*\\* \\_it\\_ \\`code\\`");
        assert_eq!(clean("# Heading"), "\\# Heading");
        assert_eq!(clean("1. listed"), "\\1. listed");
        assert_eq!(clean("@everyone"), "@\u{200b}everyone");
        assert_eq!(clean_for("@1", false), "@1", "an answer only they read keeps @numbers copyable");
        assert_eq!(clean("[link](https://x)"), "\\[link\\](https://x)");
    }

    #[test]
    fn nothing_cleaned_can_turn_the_rest_of_a_line_backwards() {
        // Audit 2026-12-07, C15: a name with U+202E (right-to-left override) showed a card's line after it reversed
        let id = "1a2b3c4d".repeat(8);
        assert_eq!(tagged("\u{202E}nimdA", &id, "Alpha", "", false).0, "nimdA `1a2b3c4d` [Alpha]");
        assert_eq!(label("\u{2067}Nate\u{2069}", &id, "\u{202B}Alpha", ""), "Nate 1a2b3c4d [Alpha]");
        assert_eq!(clean("gg \u{202A}\u{202D}ez\u{202C} \u{2066}x\u{2068}"), "gg ez x");
        // Never hiding a heading or an address behind one
        assert_eq!(clean("\u{202E}# Heading"), "\\# Heading");
        assert_eq!(clean("at 203.0.\u{202E}113.7 now"), "at (hidden) now");
        // Marks that only hint at a direction, and the letters of right-to-left scripts, stay
        assert_eq!(clean("\u{200F}שלום"), "\u{200F}שלום");
    }

    #[test]
    fn a_player_is_written_the_one_way_with_their_id_in_a_code_box() {
        let id = "1a2b3c4d".repeat(8);
        assert_eq!(tagged("Nate_X", &id, "HugeGrass", "", true).0, "**Nate\\_X** `1a2b3c4d` [HugeGrass]");
        assert_eq!(tagged("", &id, "", "#4", false).0, "(no name yet) `1a2b3c4d` (#4)");
        assert_eq!(label("Nate", &id, "HugeGrass", "#4"), "Nate 1a2b3c4d (#4) [HugeGrass]");
    }

    #[test]
    fn whole_ids_are_cut_below_admin_and_a_bots_name_isnt_passed_for() {
        let id = "ab".repeat(32);
        assert_eq!(cut_ids(&format!("banned {id}.")), "banned abababab.");
        assert_eq!(member_name("Vergil"), "Vergil (Discord)");
        assert_eq!(member_name("Alice"), "Alice");
    }
}
