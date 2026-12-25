//! Text as it may reach the screen. Names, chat, reasons and console lines come from players and servers, and never
//! reach the window with what they could do there (the Python version's
//! `test_control_characters_from_players_and_servers_never_reach_the_terminal`, for a window now):
//!
//! - a control character (C0, DEL, C1) is a `?`, a tab a space;
//! - a bidi control (the embeddings, overrides and isolates, the marks) is a `?`: a name can't turn the rest of its
//!   line around (`Bob\u{202e}nimda` reading as "Bob admin");
//! - an invisible character that hides what a name really is (a zero-width space, a word joiner, a byte-order mark,
//!   the Mongolian vowel separator, the interlinear annotations, the tag characters) is a `?`;
//! - a line or paragraph separator is a space.
//!
//! The zero-width joiner and non-joiner stay: emoji and some scripts need them. Everything the service sends goes
//! through [`cleaned`] as it arrives, so no widget is ever handed text that wasn't.

use std::borrow::Cow;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// What a character becomes on the screen: itself, or what stands in for it.
fn stand_in(c: char) -> Option<char> {
    match c {
        '\t' => Some(' '),
        '\n' => None, // kept, for text that runs over lines; one-line text has it made a space first
        c if c.is_control() => Some('?'),
        // Bidi: LRM, RLM, ALM; the embeddings and overrides; the isolates
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => Some('?'),
        // Invisible: zero-width space, word joiner and the invisible operators, the byte-order mark, the Mongolian
        // vowel separator, the interlinear annotations, the tag characters
        '\u{200b}' | '\u{2060}'..='\u{2064}' | '\u{feff}' | '\u{180e}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}' => {
            Some('?')
        }
        '\u{2028}' | '\u{2029}' => Some(' '),
        _ => None,
    }
}

/// Text as it may reach the screen; newlines kept.
pub fn clean(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| stand_in(c).is_some()) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().map(|c| stand_in(c).unwrap_or(c)).collect())
}

/// Text for one line: [`clean`], with newlines made spaces too.
pub fn one_line(text: &str) -> String {
    clean(&text.replace('\n', " ")).into_owned()
}

/// What an address is shown as while IPs are hidden (P30): blocks, the shape of an address and nothing of it.
pub const MASK: &str = "███.███.███.███";

/// `text` with every IPv4-shaped run (four groups of 1 to 3 digits joined by dots, standing on their own) shown as
/// [`MASK`], while IPs are hidden (P30). IPv6 in free text is left as it is: a whole address field is masked whole
/// where it's shown ([`mask_address`]).
pub fn mask_ips(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        let starts = bytes[i].is_ascii_digit() && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.'));
        if starts && let Some(end) = ipv4_at(bytes, i) {
            out.push_str(&text[last..i]);
            out.push_str(MASK);
            last = end;
            i = end;
            continue;
        }
        i += 1;
    }
    if last == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[last..]);
    Cow::Owned(out)
}

/// Where an IPv4-shaped run starting at `i` ends, if one does.
fn ipv4_at(bytes: &[u8], mut i: usize) -> Option<usize> {
    for group in 0..4 {
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() && i - start < 4 {
            i += 1;
        }
        let digits = i - start;
        if digits == 0 || digits > 3 {
            return None;
        }
        if group < 3 {
            if bytes.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    // Standing on its own: not followed by more of a word or another group
    match bytes.get(i) {
        Some(b) if b.is_ascii_alphanumeric() => None,
        Some(b'.') if bytes.get(i + 1).is_some_and(u8::is_ascii_digit) => None,
        _ => Some(i),
    }
}

/// An address field as shown: whole, or [`MASK`] while IPs are hidden; `—` for none.
pub fn mask_address(address: &str, shown: bool) -> String {
    match (address.trim().is_empty(), shown) {
        (true, _) => "—".into(),
        (false, true) => address.to_string(),
        (false, false) => MASK.into(),
    }
}

fn clean_value(value: &mut Value, key: &str) {
    match value {
        Value::String(text) => {
            // A reply's message runs over lines; everything else is one line
            *text = if key == "message" { clean(text).into_owned() } else { one_line(text) };
        }
        Value::Array(items) => items.iter_mut().for_each(|item| clean_value(item, key)),
        Value::Object(map) => map.iter_mut().for_each(|(key, item)| clean_value(item, key)),
        _ => {}
    }
}

/// Every piece of text inside `value` made fit for the screen ([`clean`]; one line each, but a reply's `message`).
/// What it can't take apart comes back as it was.
pub fn cleaned<T: Serialize + DeserializeOwned>(value: T) -> T {
    let Ok(mut tree) = serde_json::to_value(&value) else { return value };
    clean_value(&mut tree, "");
    serde_json::from_value(tree).unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_masked_while_hidden_and_nothing_else_is() {
        assert_eq!(mask_ips("Bravo connected from 203.0.113.47 (ping 40 ms)"), format!("Bravo connected from {MASK} (ping 40 ms)"));
        assert_eq!(mask_ips("1.2.3.4:2302 and 198.51.100.1."), format!("{MASK}:2302 and {MASK}."));
        assert_eq!(mask_ips("version 0.10.12 on port 46500"), "version 0.10.12 on port 46500", "three groups isn't an address");
        assert_eq!(mask_ips("v1.2.3.4.5 a1.2.3.4 1234.1.1.1"), "v1.2.3.4.5 a1.2.3.4 1234.1.1.1", "not standing on its own");
        assert!(matches!(mask_ips("nothing here"), Cow::Borrowed(_)));
        assert_eq!(mask_address("2001:db8::1", false), MASK);
        assert_eq!(mask_address("2001:db8::1", true), "2001:db8::1");
        assert_eq!(mask_address(" ", false), "—");
    }

    #[test]
    fn control_characters_and_bidi_tricks_never_reach_the_screen() {
        assert_eq!(clean("Bob\u{1b}]0;owned\u{7}: hi\u{1b}[31m"), "Bob?]0;owned?: hi?[31m");
        assert_eq!(clean("Bob\u{1b}[2J\u{9b}31m\r\u{0}Cy"), "Bob?[2J?31m??Cy");
        assert_eq!(clean("playing\tSlayer"), "playing Slayer", "a tab is a space");
        assert_eq!(clean("Bob\u{202e}nimda"), "Bob?nimda", "an override can't turn the line around");
        assert_eq!(clean("\u{2067}Bob\u{2069}"), "?Bob?");
        assert_eq!(clean("Ali\u{200b}ce\u{feff}"), "Ali?ce?", "hidden characters show");
        assert_eq!(clean("👨\u{200d}👩\u{200d}👧 サーバー東京"), "👨\u{200d}👩\u{200d}👧 サーバー東京", "emoji and CJK stay");
        assert_eq!(clean("two\nlines"), "two\nlines");
        assert_eq!(one_line("two\nlines\u{2028}three"), "two lines three");
        assert!(matches!(clean("plain"), Cow::Borrowed(_)));
    }

    #[test]
    fn everything_the_service_sends_is_cleaned_as_it_arrives() {
        #[derive(Serialize, serde::Deserialize, Debug, PartialEq)]
        struct Row {
            name: String,
            names: Vec<String>,
            message: String,
            count: u32,
        }
        let row = Row { name: "Evil\u{1b}]52;c;x\u{7}\nServer".into(), names: vec!["\u{202e}x".into()], message: "a\nb\u{0}".into(), count: 3 };
        let row = cleaned(row);
        assert_eq!(row.name, "Evil?]52;c;x? Server");
        assert_eq!(row.names, ["?x"]);
        assert_eq!(row.message, "a\nb?", "a reply's message keeps its lines");
        assert_eq!(row.count, 3);
    }
}
