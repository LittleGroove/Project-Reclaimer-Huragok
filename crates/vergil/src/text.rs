//! Text as Vergil compares it, exactly as the Python version did: `core/text.py`'s `lookalike`, `matcher.py`'s
//! `normalise` and `apart`, and `automod.py`'s `plain_name`. With them, Python's own tests of a character
//! (`isalpha`, `isdigit`, `isspace`…), which Rust's `char` methods don't match: `char::is_alphabetic` takes spacing
//! marks Python doesn't, `char::is_numeric` misses Python's digits, `char::is_whitespace` misses `\x1c`-`\x1f`.
//! The Python tests' strings are the judge (`tests/rules/text.rs`).
//!
//! Unicode versions: the categories come from `unicode-general-category` (Unicode 16.0), NFKD from
//! `unicode-normalization`; Python 3.13 knew 15.1. Only characters new in 16.0 read differently (Python took them
//! out as unassigned).

use unicode_general_category::{GeneralCategory as G, get_general_category};
use unicode_normalization::UnicodeNormalization;

use crate::tables::{CASEFOLD_NOT_LOWER, DIGITS_BEYOND_ND};

/// How much of a line is looked at: a longer one is cut to this many characters first, which keeps every check fast
/// however long a line is (the Python version's `MAX_LENGTH`).
pub const MAX_LENGTH: usize = 600;

/// Python's `str.isalpha()` for one character: the letter categories.
pub fn is_alpha(c: char) -> bool {
    matches!(
        get_general_category(c),
        G::UppercaseLetter | G::LowercaseLetter | G::TitlecaseLetter | G::ModifierLetter | G::OtherLetter
    )
}

/// Python's `str.isdecimal()`, which is also its regular expressions' `\d`: the decimal digits (Nd).
pub fn is_decimal(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && get_general_category(c) == G::DecimalNumber)
}

/// Python's `str.isdigit()`: the decimal digits and the likes of ² and ①.
pub fn is_digit(c: char) -> bool {
    is_decimal(c) || DIGITS_BEYOND_ND.iter().any(|&(first, last)| (first..=last).contains(&c))
}

/// Python's `str.isalnum()`, which with `_` is its regular expressions' `\w`: the letter and number categories
/// (checked against Python for every code point: the same set).
pub fn is_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || (!c.is_ascii()
            && matches!(
                get_general_category(c),
                G::UppercaseLetter
                    | G::LowercaseLetter
                    | G::TitlecaseLetter
                    | G::ModifierLetter
                    | G::OtherLetter
                    | G::DecimalNumber
                    | G::LetterNumber
                    | G::OtherNumber
            ))
}

/// Python's `str.isspace()`, which is also its regular expressions' `\s`: Unicode's white space and the four
/// information separators `\x1c`-`\x1f`.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `str.isupper()` for one character (Unicode's Uppercase, as Rust's).
pub fn is_upper(c: char) -> bool {
    c.is_uppercase()
}

/// Python's `str.islower()` for one character (Unicode's Lowercase, as Rust's).
pub fn is_lower(c: char) -> bool {
    c.is_lowercase()
}

/// Python's `str.strip()`: white space off both ends, as Python reads white space.
pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// What shows as nothing and isn't a format character: the Hangul fillers and the blank Braille pattern.
const FILLERS: [char; 5] = ['\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}', '\u{2800}'];

/// Taken out after NFKD: format characters (zero-width spaces and joiners, direction marks, tag characters), combining
/// and enclosing marks (accents, variation selectors), and unassigned code points.
fn hidden(c: char) -> bool {
    !c.is_ascii() && matches!(get_general_category(c), G::Format | G::NonspacingMark | G::EnclosingMark | G::Unassigned)
}

/// Capitals of other scripts that look like Latin ones, read before lower case: Greek Ν is N (its lower case, ν,
/// looks like v), Η is H (η looks like n).
fn capital_lookalike(c: char) -> Option<char> {
    Some(match c {
        // Greek
        '\u{0391}' => 'a', '\u{0392}' => 'b', '\u{0395}' => 'e', '\u{0396}' => 'z', '\u{0397}' => 'h',
        '\u{0399}' => 'i', '\u{039A}' => 'k', '\u{039C}' => 'm', '\u{039D}' => 'n', '\u{039F}' => 'o',
        '\u{03A1}' => 'p', '\u{03A4}' => 't', '\u{03A5}' => 'y', '\u{03A7}' => 'x', '\u{03F9}' => 'c',
        '\u{037F}' => 'j',
        // Cyrillic
        '\u{0410}' => 'a', '\u{0412}' => 'b', '\u{0415}' => 'e', '\u{0405}' => 's', '\u{0406}' => 'i',
        '\u{0407}' => 'i', '\u{0408}' => 'j', '\u{041A}' => 'k', '\u{041C}' => 'm', '\u{041D}' => 'h',
        '\u{041E}' => 'o', '\u{0420}' => 'p', '\u{0421}' => 'c', '\u{0422}' => 't', '\u{0423}' => 'y',
        '\u{0425}' => 'x', '\u{051A}' => 'q', '\u{051C}' => 'w', '\u{04AE}' => 'y', '\u{04BA}' => 'h',
        '\u{04C0}' => 'l', '\u{0500}' => 'd',
        _ => return None,
    })
}

/// Lower case letters that look like Latin ones, read after it.
fn letter_lookalike(c: char) -> Option<&'static str> {
    Some(match c {
        // Cyrillic
        '\u{0430}' => "a", '\u{0432}' => "b", '\u{0435}' => "e", '\u{0451}' => "e", '\u{043A}' => "k",
        '\u{043C}' => "m", '\u{043D}' => "h", '\u{043E}' => "o", '\u{0440}' => "p", '\u{0441}' => "c",
        '\u{0442}' => "t", '\u{0443}' => "y", '\u{0445}' => "x", '\u{0456}' => "i", '\u{0457}' => "i",
        '\u{0458}' => "j", '\u{0455}' => "s", '\u{0501}' => "d", '\u{051B}' => "q", '\u{051D}' => "w",
        '\u{04BB}' => "h", '\u{04CF}' => "l", '\u{04AF}' => "y",
        // Greek
        '\u{03B1}' => "a", '\u{03B2}' => "b", '\u{03B3}' => "y", '\u{03B5}' => "e", '\u{03B7}' => "n",
        '\u{03B9}' => "i", '\u{03BA}' => "k", '\u{03BC}' => "u", '\u{03BD}' => "v", '\u{03BF}' => "o",
        '\u{03C1}' => "p", '\u{03C4}' => "t", '\u{03C5}' => "u", '\u{03C7}' => "x", '\u{03C9}' => "w",
        '\u{03F2}' => "c", '\u{03F3}' => "j",
        // Armenian
        '\u{0578}' => "n", '\u{0585}' => "o", '\u{057D}' => "u", '\u{0570}' => "h",
        // small capitals, as "fancy text" makers write them: ɴᴀᴍᴇ
        '\u{1D00}' => "a", '\u{0299}' => "b", '\u{1D04}' => "c", '\u{1D05}' => "d", '\u{1D07}' => "e",
        '\u{A730}' => "f", '\u{0262}' => "g", '\u{029C}' => "h", '\u{026A}' => "i", '\u{1D0A}' => "j",
        '\u{1D0B}' => "k", '\u{029F}' => "l", '\u{1D0D}' => "m", '\u{0274}' => "n", '\u{1D0F}' => "o",
        '\u{1D18}' => "p", '\u{A7AF}' => "q", '\u{0280}' => "r", '\u{A731}' => "s", '\u{1D1B}' => "t",
        '\u{1D1C}' => "u", '\u{1D20}' => "v", '\u{1D21}' => "w", '\u{028F}' => "y", '\u{1D22}' => "z",
        // Latin letters of other shapes
        '\u{0261}' => "g", '\u{0251}' => "a", '\u{0269}' => "i", '\u{028B}' => "v", '\u{0131}' => "i",
        '\u{0142}' => "l", '\u{00F8}' => "o", '\u{0111}' => "d", '\u{0127}' => "h", '\u{0167}' => "t",
        '\u{00DF}' => "ss", '\u{00E6}' => "ae", '\u{0153}' => "oe",
        // letters in boxes that NFKD leaves: 🅐 (negative circled), 🅰 (negative squared), 🇦 (regional indicators)
        '\u{1F150}'..='\u{1F169}' | '\u{1F170}'..='\u{1F189}' | '\u{1F1E6}'..='\u{1F1FF}' => {
            let first = match c {
                '\u{1F150}'..='\u{1F169}' => 0x1F150,
                '\u{1F170}'..='\u{1F189}' => 0x1F170,
                _ => 0x1F1E6,
            };
            let n = (c as u32 - first) as usize;
            &"abcdefghijklmnopqrstuvwxyz"[n..=n]
        }
        _ => return None,
    })
}

/// Python's `str.casefold()`: how `player_names.folded` keeps a name, and how names are compared for finding a player.
pub fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        casefold_into(c, &mut out);
    }
    out
}

/// A name as names are compared when finding a player (the Python version's `targets.plain`): any case, white space
/// as one space.
pub fn plain(name: &str) -> String {
    casefold(&words(name).join(" "))
}

/// A text's words, split at white space as Python's `str.split()` reads it.
pub fn words(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|word| !word.is_empty()).collect()
}

/// A name as it looks (`targets.looks`): `ΒRAVO`, `ʙʀᴀᴠᴏ` and `Bravo` all look like "bravo". Never enough to act on:
/// names that only look alike are offered to pick from.
pub fn looks(name: &str) -> String {
    words(&lookalike(name)).join(" ")
}

/// Python's `str.casefold()` of one character, written onto `out`.
fn casefold_into(c: char, out: &mut String) {
    match CASEFOLD_NOT_LOWER.binary_search_by_key(&c, |&(from, _)| from) {
        Ok(found) => out.push_str(CASEFOLD_NOT_LOWER[found].1),
        Err(_) => out.extend(c.to_lowercase()),
    }
}

/// Text as it looks, for comparing: lower case, no accents or invisible characters, and letters of other scripts and
/// styles (Greek, Cyrillic, small capitals, fullwidth, styled, circled) as the Latin letters they look like:
/// "ΒΑΝΗΑΜΜΕR", "ʙᴀɴʜᴀᴍᴍᴇʀ" and "ｂａｎｈａｍｍｅｒ" are all "banhammer". Spaces and everything else stay as they are.
///
/// In order, as `core/text.py`: the fillers out, NFKD (fullwidth, styled, circled, squared, superscript and subscript
/// letters become plain ones), the hidden categories out, other scripts' capitals, case folding, then the lower case
/// lookalikes.
pub fn lookalike(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut folded = String::new();
    for c in text.chars().filter(|c| !FILLERS.contains(c)).nfkd() {
        if hidden(c) {
            continue;
        }
        let c = capital_lookalike(c).unwrap_or(c);
        folded.clear();
        casefold_into(c, &mut folded);
        for f in folded.chars() {
            match letter_lookalike(f) {
                Some(latin) => out.push_str(latin),
                None => out.push(f),
            }
        }
    }
    out
}

/// A run of three or more of one character cut to two ("baaaaaad" → "baad"), as `re.sub(r"(.)\1{2,}", r"\1\1")`
/// does: every character but a line break. Doubled letters stay doubled.
pub fn collapse_runs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = None;
    let mut run = 0;
    for c in text.chars() {
        if Some(c) == last {
            run += 1;
        } else {
            last = Some(c);
            run = 1;
        }
        if run <= 2 || c == '\n' {
            out.push(c);
        }
    }
    out
}

/// A line as the word list reads it: its first [`MAX_LENGTH`] characters, as they look ([`lookalike`]), with long
/// runs cut to two ([`collapse_runs`]).
pub fn normalise(text: &str) -> String {
    let head = match text.char_indices().nth(MAX_LENGTH) {
        Some((cut, _)) => &text[..cut],
        None => text,
    };
    collapse_runs(&lookalike(head))
}

/// A name's run-together words taken apart where its capitals and digits change: "DasHitler" → "Das Hitler",
/// "xXHitlerXx" → "x X Hitler Xx", "Sniper1488" → "Sniper 1488". A listed word still matches across the spaces this
/// puts in (they're separators, like any other), so "HiTlEr" is still caught.
pub fn apart(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 {
            let before = chars[i - 1];
            let after = chars.get(i + 1).copied();
            if (is_lower(before) && is_upper(c))
                || (is_upper(before) && is_upper(c) && after.is_some_and(is_lower))
                || (is_alpha(before) && is_digit(c))
                || (is_digit(before) && is_alpha(c))
            {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

/// A name as names are compared ("same name"), and as `banned_names.folded` and `names_allowed.folded` hold it: what's
/// left once matching has taken out what it ignores, white space too. "xX BadWord Xx" and "xxbadwordxx" are one name.
pub fn plain_name(text: &str) -> String {
    normalise(strip(text).trim_matches('*')).chars().filter(|&c| !is_space(c)).collect()
}

/// Lines of stored text (a rule's words, one per line), split at line ends only: `\n`, `\r\n` and `\r`. Not at U+2028,
/// U+0085 or a form feed, which a pasted word or note can hold, and which Python's `splitlines()` took for line ends
/// (`rules.py:493`). A last empty line isn't one.
pub fn lines_of(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&text[start..i]);
                start = i + 1;
            }
            b'\r' => {
                lines.push(&text[start..i]);
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}
