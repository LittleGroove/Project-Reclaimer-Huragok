//! What a listed word catches and what it leaves alone: whole words, stars and exceptions, phrases, doubled letters,
//! numbers, and everyday chat (`test_automod.py` "Matching" and "Numbers, disguises", `test_automod_audit.py` 5.5).

use vergil::*;

use crate::harness::*;

#[test]
fn whole_words_only() {
    for text in ["notbadword", "badwordsmith", "good game", "badwor", ""] {
        assert!(!caught(text, "badword"), "{text:?}");
    }
}

#[test]
fn a_split_word_is_still_the_word() {
    // Splitting a word with a space is a common way around filters, so it's caught, even when the halves are words of
    // their own. List words where that can't happen.
    assert!(caught("bad word", "badword") && caught("ok bad word smith", "badword"));
}

#[test]
fn doubled_letters_stay_doubled() {
    assert!(caught("abbcd", "abbcd") && caught("abbbbbcd", "abbcd") && caught("a b b c d", "abbcd"));
    assert!(!caught("abcd", "abbcd")); // one b: a different word
}

#[test]
fn stars_and_exceptions() {
    assert!(caught("badwordsmith", "badword*") && !caught("notbadword", "badword*"));
    assert!(caught("notbadwordatall", "*badword*"));
    assert!(caught("so bad", "*bad*, -badminton"));
    assert!(!caught("badminton tonight", "*bad*, -badminton"));
}

#[test]
fn phrases() {
    assert!(caught("just kill yourself", "kill yourself"));
    assert!(caught("k i l l y o u r s e l f", "kill yourself") && caught("killyourself", "kill yourself"));
    assert!(!caught("skill yourself up", "kill yourself"));
}

#[test]
fn innocent_chat_is_left_alone() {
    let matcher = chat("badword, abbcd, kickword, kill yourself");
    for line in ["gg", "nice shot", "who's on red?", "bad wording there", "I killed you, sorry", "skill issue", "abcd efg", "b a d", "brb", &"lol ".repeat(50)] {
        assert!(matcher.find(line).is_empty(), "{line:?}");
    }
}

#[test]
fn a_number_is_not_a_word() {
    for text in ["respawn in 45s", "455 kills", "4:55 left", "wait 4 55", "it was 4-5-5", "Team 455", "it costs 45$", "a55"] {
        assert!(!caught(text, "ass"), "{text:?}");
    }
}

#[test]
fn letters_with_stand_ins_still_are() {
    for text in ["a5s", "@$$", "4ss", "a$$", "ASS", "a s s"] {
        assert!(caught(text, "ass"), "{text:?}");
    }
}

#[test]
fn a_listed_number_is_matched_as_written() {
    assert!(caught("1488", "1488") && caught("14 88", "1488") && !caught("21488", "1488"));
    assert!(caught("88", "88") && !caught("880", "88"));
}

/// Audit 2026-11, 5.5: a word's edges counted digits as letters, so badword1, 1badword and kys2 got through. A digit
/// at the edge of a word that's mostly letters is an edge now; digits joined to more letters still make a longer
/// word, and a number is still never a word.
#[test]
fn digits_glued_to_a_word_dont_hide_it() {
    let matcher = chat("badword, kys, ass, 88");
    for (text, expected) in [
        ("badword1", true),
        ("1badword", true),
        ("kys2", true),
        ("b4dw0rd1", true),
        ("badwords1", true),
        ("kys 2", true),
        ("badword_1", true),
        ("4ss4ss1n", false),
        ("x1badword", false),
        ("badword1x", false),
        ("glass", false),
        ("class2", false),
        ("455 kills", false),
        ("a55", false),
        ("respawn in 45s", false),
        ("mike1988", false),
        ("88", true),
        ("sniper88", false),
    ] {
        assert_eq!(!matcher.find(text).is_empty(), expected, "{text:?}");
    }
}

const TYPICAL: &str = "ass, tit, cum, fag, gay, kys, rape, hoe, sex, nazi, retard, spic, cunt, dick, cock, slut, shit, \
                       piss, homo, dyke, twat, boobs, slag, kill yourself";

#[test]
fn a_typical_list_leaves_everyday_chat_alone() {
    let matcher = chat(TYPICAL);
    let lol = "lol ".repeat(30);
    let innocent = [
        "class", "assist", "pass the flag", "Scunthorpe", "classic", "passed", "bass", "grass", "cockpit", "shitake",
        "therapist", "skill issue", "analysis", "document", "cucumber", "homosapien", "Sussex", "titan", "assume",
        "grape", "drape", "scum", "Dickens", "cocktail", "spice", "assassin", "glass cannon", "embarrassed",
        "respawn in 45s", "455 kills", "4:55 left", "Team 455", "80085", "717", "5149", "it costs 45$",
        "his stats are 4 5 5", "at 7:17", "gg wp", "nice shot!", "who's on red?", "ok.", "brb", "is the sniper up?",
        "I was so close", "as soon as", "it's a trap", "what? a sec", "hello, is it me", &lol, "bad wording there",
        "I killed you, sorry", "skill yourself up",
    ];
    let caught: Vec<&str> = innocent.iter().copied().filter(|line| !matcher.find(line).is_empty()).collect();
    assert_eq!(caught, Vec::<&str>::new());
}

#[test]
fn an_exception_of_nothing_is_dropped_and_a_word_of_nothing_never_matches() {
    assert_eq!(words("badword, -\u{200b}").exceptions(), Vec::<String>::new());
    // If one got past the rules (the matcher takes words as given): it catches nothing, never everything.
    let matcher = Matcher::new(
        Mode::Chat,
        [Entry { id: 1, words: vec!["\u{200b}".into(), "*\u{301}*".into(), "**".into()], exceptions: vec![] }],
    );
    for line in ["nice shot!", "ok.", "gg ", "who's on red?", ""] {
        assert!(matcher.find(line).is_empty(), "{line:?}");
    }
}

#[test]
fn a_hit_says_which_rule_which_word_what_it_caught_and_where() {
    let rules = rules(&["otherword, badword | | 0 | | slurs", "rudeword | 1d | | | rude", "nothere | 1d"]);
    let hits = Matcher::chat(&rules).find("you B4DW0RDS and a RUDEWORD");
    assert_eq!(
        hits,
        vec![
            Hit { rule: 1, word: "badword".into(), found: "b4dw0rds".into(), start: 4, end: 12 },
            Hit { rule: 2, word: "rudeword".into(), found: "rudeword".into(), start: 19, end: 27 },
        ]
    );
}

#[test]
fn the_first_listed_word_wins_where_two_could_start() {
    // Both start at the same letter: the one listed first is the one that caught it (leftmost-first, as Python's
    // alternation), and where its own start test fails the next word that may start there is tried.
    let first = Matcher::new(Mode::Chat, [Entry { id: 1, words: vec!["bad*".into(), "badword".into()], exceptions: vec![] }]);
    assert_eq!(first.find("badwords")[0].word, "bad*");
    let other = Matcher::new(Mode::Chat, [Entry { id: 1, words: vec!["badword".into(), "bad*".into()], exceptions: vec![] }]);
    assert_eq!((other.find("badwords")[0].word.as_str(), other.find("badwords")[0].found.as_str()), ("badword", "badwords"));
    // x1badword: badword's start test fails after a letter and a digit; *bad*, listed after it, needs none.
    let open = Matcher::new(Mode::Chat, [Entry { id: 1, words: vec!["badword".into(), "*bad*".into()], exceptions: vec![] }]);
    assert_eq!(open.find("x1badword")[0].word, "*bad*");
}

#[test]
fn a_word_left_out_as_a_number_or_an_exception_uses_up_its_text() {
    // As Python's finditer, the search goes on from the end of a match that's left out: "a55" isn't ass, and its
    // letters aren't looked at again.
    assert!(chat("ass").find("a55 kills").is_empty());
    // An exception covers only what it matches: the bad in "badminton" is excused, the next one isn't.
    let hits = chat("*bad*, -badminton").find("badminton is bad");
    assert_eq!((hits[0].start, hits[0].end), (13, 16));
}

#[test]
fn whole_words_in_every_script_that_spaces_its_words() {
    // Decided 1 December 2026 (D16): whole words only, in every alphabet. The Python version's edges were
    // Latin only (`[a-z]`, `[a-z0-9]`), so a word of another script was caught inside a longer word of that script.
    // A listed word may be written in any script, and its letters stay themselves.
    assert!(caught("x \u{436}\u{436}\u{436} x", "\u{436}\u{436}"));
    assert_eq!(chat("\u{436}").find("\u{436}\u{436}")[0].found, "\u{436}\u{436}", "a doubled letter is still the word");
    assert!(chat("\u{436}").find("\u{434}\u{436}").is_empty(), "Cyrillic: not inside a longer word");
    assert!(chat("\u{3b4}\u{3b9}").find("\u{3b1}\u{3b4}\u{3b9}\u{3ba}\u{3bf}").is_empty(), "Greek likewise");
    assert!(!chat("\u{436}").find("\u{436}!").is_empty(), "a word of its own, punctuation after");
    assert!(chat("badword").find("badword\u{436}").is_empty(), "a letter of any script ends a Latin word too");
    assert!(chat("88").find("\u{661}88").is_empty(), "another script's digit makes a listed number longer");
    // Scripts written without spaces between words are still read inside the sentence: there a word stands among
    // others with nothing between them
    assert!(caught("\u{65e5}\u{672c}", "\u{65e5}\u{672c}"));
    assert!(caught("\u{79c1}\u{306f}\u{65e5}\u{672c}\u{4eba}\u{3067}\u{3059}", "\u{65e5}\u{672c}"));
    assert!(caught("\u{e04}\u{e33}\u{e2b}\u{e22}\u{e32}\u{e1a}\u{e04}\u{e32}\u{e22}", "\u{e2b}\u{e22}\u{e32}\u{e1a}"), "Thai likewise");
}

#[test]
fn a_matcher_and_its_rules_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Matcher>();
    shared::<RuleSet>();
    shared::<NameCheck>();
}
