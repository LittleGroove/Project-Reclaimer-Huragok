//! A listed word is caught however it's disguised: case, accents, digits and symbols, spacing, repeats, plurals,
//! lookalike letters of other scripts and styles, invisible characters (`test_automod.py`, "Matching").

use vergil::text::*;

use crate::harness::*;

#[test]
fn disguises_are_caught() {
    for text in [
        "badword",
        "BADWORD",
        "you badword lol",
        "b4dw0rd",
        "b@dw0rd",
        "b a d w o r d",
        "b.a.d.w.o.r.d",
        "b-a-d_w*o*r*d",
        "baaaaadwooooooord",
        "b\u{430}dw\u{43e}rd", // Cyrillic а and о
        "bad\u{200b}word",     // a zero-width space
        "b\u{e4}dw\u{f6}rd",   // bädwörd
        "badwords",
        "badwordz",
        "BADWORDS!!!",
        &"b4dw0rd ".repeat(20),
        "(badword)",
        "\u{392}\u{391}DW\u{39f}RD", // Greek capitals: read before lower case, or Ν would be ν, "v"
        // "fancy text" makers: small capitals, fullwidth, bold, circled, negative circled, regional indicators
        "\u{299}\u{1d00}\u{1d05}\u{1d21}\u{1d0f}\u{280}\u{1d05}",
        "\u{ff42}\u{ff41}\u{ff44}\u{ff57}\u{ff4f}\u{ff52}\u{ff44}",
        "\u{1d41b}\u{1d41a}\u{1d41d}\u{1d430}\u{1d428}\u{1d42b}\u{1d41d}",
        "\u{24d1}\u{24d0}\u{24d3}\u{24e6}\u{24de}\u{24e1}\u{24d3}",
        "\u{1f151}\u{1f150}\u{1f153}\u{1f166}\u{1f15e}\u{1f161}\u{1f153}",
        "\u{1f1e7}\u{1f1e6}\u{1f1e9}\u{1f1fc}\u{1f1f4}\u{1f1f7}\u{1f1e9}",
    ] {
        assert!(caught(text, "badword"), "{text:?}");
    }
}

#[test]
fn capital_greek_and_small_capitals_are_read_as_the_letters_they_look_like() {
    // Greek Ν and Η (not ν = v, η = n), and small capitals
    for text in ["\u{392}\u{391}\u{39d}\u{397}\u{391}\u{39c}\u{39c}\u{395}R", "\u{299}\u{1d00}\u{274}\u{29c}\u{1d00}\u{1d0d}\u{1d0d}\u{1d07}\u{280}"] {
        assert!(caught(text, "banhammer"), "{text:?}");
    }
}

#[test]
fn more_disguises_are_caught() {
    for text in [
        "b?a?d?w?o?r?d",
        "b%a%d%w%o%r%d",
        "b&a&d&w&o&r&d",
        "b!a!d!w!o!r!d",
        "b|a|d|w|o|r|d",
        "b+a+d+w+o+r+d",
        "b@dw()rd",
        "b-.-.a-.-.d-.-.w-.-.o-.-.r-.-.d",
        "b\u{e0020}adword", // a tag character
        "bad\u{e0100}word", // the variation selector supplement
        "b\u{2800}adword",  // a blank Braille pattern
        "bad\u{2063}word",  // an invisible separator
    ] {
        assert!(caught(text, "badword"), "{text:?}");
    }
}

#[test]
fn a_line_is_normalised_as_the_python_version_did() {
    assert_eq!(normalise("\u{c0}B\u{c7}\u{200b}d\u{e9}\u{e9}\u{e9}"), "abcdee");
    // Greek capitals before case folding; ß, æ and œ as the letters they're read as; final sigma folded.
    assert_eq!(lookalike("\u{392}\u{391}\u{39d}\u{397}\u{391}\u{39c}\u{39c}\u{395}R"), "banhammer");
    assert_eq!(lookalike("Stra\u{df}e \u{c6}on \u{152}uvre \u{3c2}"), "strasse aeon oeuvre \u{3c3}");
    // The fillers and the blank Braille pattern show as nothing; Python's line breaks inside a run stay.
    assert_eq!(normalise("b\u{3164}a\u{115f}d\u{2800}"), "bad");
    assert_eq!(collapse_runs("aaaa\n\n\n\nbbb"), "aa\n\n\n\nbb");
    // Cut to 600 characters before anything else.
    assert_eq!(normalise(&"ab".repeat(400)).chars().count(), MAX_LENGTH);
}

#[test]
fn pythons_own_character_tests_hold_where_rusts_differ() {
    // ² is a digit to isdigit() but not a decimal (int() can't read it); a Devanagari vowel sign is alphabetic to
    // Rust, not a letter to Python; \x1c is white space to Python, not to Rust.
    assert!(is_digit('\u{b2}') && !is_decimal('\u{b2}') && is_alnum('\u{b2}'));
    assert!('\u{93e}'.is_alphabetic() && !is_alpha('\u{93e}') && !is_alnum('\u{93e}'));
    assert!(is_space('\u{1c}') && !'\u{1c}'.is_whitespace() && !is_space('\u{200b}'));
    assert!(is_decimal('\u{661}') && is_alnum('\u{2155}') && !is_alnum('_'));
    assert_eq!(strip("\u{1f} ok \u{3000}"), "ok");
}

#[test]
fn invisible_characters_and_accents_are_taken_out_wherever_they_are() {
    for invisible in ['\u{200b}', '\u{301}', '\u{3164}', '\u{fe0f}', '\u{e0020}', '\u{2800}', '\u{115f}', '\u{2066}'] {
        assert!(caught(&format!("bad{invisible}word"), "badword"), "U+{:04X}", invisible as u32);
        assert_eq!(normalise(&invisible.to_string()), "", "U+{:04X}", invisible as u32);
    }
}
