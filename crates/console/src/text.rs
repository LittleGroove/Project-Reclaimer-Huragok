//! Text as it may reach the terminal. Names, chat, reasons and console lines come from players and servers: in a
//! terminal an escape character in a name could move the cursor, change the title or the colours, or worse, so nothing
//! from them is drawn as it came (the Python version's
//! `test_control_characters_from_players_and_servers_never_reach_the_terminal`, the window's `clean` as well):
//!
//! - a control character (C0, DEL, C1) is a `?`, a tab and a newline a space;
//! - a bidi control (the embeddings, overrides and isolates, the marks) is a `?`: a name can't turn the rest of its
//!   line around (`Bob\u{202e}nimda` reading as "Bob admin");
//! - an invisible character that hides what a name really is (a zero-width space, a word joiner, a byte-order mark,
//!   the Mongolian vowel separator, the interlinear annotations, the tag characters) is a `?`;
//! - a line or paragraph separator is a space.
//!
//! The console keeps what the service sent as it was and cleans it only as it's drawn ([`shown`]), so what it sends
//! back (a banned name to lift, a player's ID) is the service's own text, never the cleaned one (the window's G8).

use std::borrow::Cow;

/// What a character becomes on the screen: itself (`None`), or what stands in for it.
fn stand_in(c: char) -> Option<char> {
    match c {
        '\t' | '\n' | '\u{2028}' | '\u{2029}' => Some(' '),
        c if c.is_control() => Some('?'),
        // Bidi: LRM, RLM, ALM; the embeddings and overrides; the isolates
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => Some('?'),
        // Invisible: zero-width space, word joiner and the invisible operators, the byte-order mark, the Mongolian
        // vowel separator, the interlinear annotations, the tag characters
        '\u{200b}' | '\u{2060}'..='\u{2064}' | '\u{feff}' | '\u{180e}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}' => {
            Some('?')
        }
        _ => None,
    }
}

/// Text for one line of the terminal: nothing in it can act on the terminal or hide what it is.
pub fn clean(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| stand_in(c).is_some()) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().map(|c| stand_in(c).unwrap_or(c)).collect())
}

/// Text that runs over lines (a reply's message): each line [`clean`].
pub fn lines(text: &str) -> Vec<String> {
    text.lines().map(|line| clean(line).into_owned()).collect()
}

/// What an address is shown as while IPs are hidden (P30): blocks, the shape of an address and nothing of it.
pub const MASK: &str = "███.███.███.███";

/// `text` with every IPv4-shaped run (four groups of 1 to 3 digits joined by dots, standing on their own) shown as
/// [`MASK`], while IPs are hidden (P30). An address field is masked whole where it's shown ([`address`]).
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

/// Text from a player or a server as drawn: [`clean`], and its addresses masked unless IPs are shown.
pub fn shown(text: &str, ips: bool) -> String {
    let line = clean(text);
    if ips { line.into_owned() } else { mask_ips(&line).into_owned() }
}

/// An address field as shown: whole, or [`MASK`] while IPs are hidden; `-` for none.
pub fn address(address: &str, ips: bool) -> String {
    match (address.trim().is_empty(), ips) {
        (true, _) => "-".into(),
        (false, true) => clean(address).into_owned(),
        (false, false) => MASK.into(),
    }
}

/// How long, in a few words: `3d 4h`, `1h 2m`, `45s`.
pub fn span(seconds: u64) -> String {
    let (d, h, m, s) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// `1 player`, `3 players`.
pub fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// The check's words for the console: the clearance model says "the window" where it opens; here it's the console
/// that opens and keeps trying.
pub fn for_console(text: &str) -> String {
    text.replace("window", "console").replace("Window", "Console")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_bidi_tricks_never_reach_the_terminal() {
        assert_eq!(clean("Bob\u{1b}]0;owned\u{7}: hi\u{1b}[31m"), "Bob?]0;owned?: hi?[31m");
        assert_eq!(clean("Bob\u{1b}[2J\u{9b}31m\r\u{0}Cy"), "Bob?[2J?31m??Cy");
        assert_eq!(clean("two\nlines\ttab\u{2028}"), "two lines tab ", "one line each");
        assert_eq!(clean("Bob\u{202e}nimda"), "Bob?nimda", "an override can't turn the line around");
        assert_eq!(clean("Ali\u{200b}ce\u{feff}"), "Ali?ce?", "hidden characters show");
        assert_eq!(clean("👨\u{200d}👩\u{200d}👧 サーバー東京"), "👨\u{200d}👩\u{200d}👧 サーバー東京", "emoji and CJK stay");
        assert!(matches!(clean("plain"), Cow::Borrowed(_)));
        assert_eq!(lines("a\nb\u{1b}"), ["a", "b?"]);
    }

    #[test]
    fn addresses_are_masked_while_hidden_and_nothing_else_is() {
        assert_eq!(shown("Bravo from 203.0.113.47 (ping 40 ms)", false), format!("Bravo from {MASK} (ping 40 ms)"));
        assert_eq!(shown("Bravo from 203.0.113.47", true), "Bravo from 203.0.113.47");
        assert_eq!(mask_ips("version 0.10.12 on port 46500"), "version 0.10.12 on port 46500", "three groups isn't an address");
        assert_eq!(mask_ips("v1.2.3.4.5 a1.2.3.4 1234.1.1.1"), "v1.2.3.4.5 a1.2.3.4 1234.1.1.1", "not standing on its own");
        assert_eq!(address("2001:db8::1", false), MASK);
        assert_eq!(address("2001:db8::1", true), "2001:db8::1");
        assert_eq!(address(" ", false), "-");
    }

    #[test]
    fn the_checks_words_say_the_console() {
        assert_eq!(
            for_console("The service isn't answering. The window opens anyway and keeps trying; the Huragok page says why."),
            "The service isn't answering. The console opens anyway and keeps trying; the Huragok page says why."
        );
        assert_eq!(span(3 * 86400 + 3600), "3d 1h");
        assert_eq!(span(59), "59s");
        assert_eq!(many(1, "server", "servers"), "1 server");
    }
}
