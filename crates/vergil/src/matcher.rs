//! Finding listed words in chat and in names, however they're disguised (the Python version's `matcher.py`).
//!
//! List each word once: these are caught too.
//!
//! ```text
//!   capitals and accents        BADWORD, bädwörd
//!   digits and symbols          b4dw0rd, b@dword, b@dw()rd
//!   spacing and punctuation     b a d w o r d, b.a.d.w.o.r.d, b?a!d|w+o%r&d: up to four of anything that isn't
//!                               a letter or digit between two letters
//!   repeated letters            baaaadwoooord
//!   lookalike letters           Greek, Cyrillic and Armenian ones, small capitals (ɴᴀᴍᴇ), fullwidth, styled,
//!                               circled and boxed letters (text.rs, lookalike)
//!   invisible characters        zero-width spaces, tag characters, variation selectors
//!   plurals (whole words)       badwords, badwordz
//! ```
//!
//! Doubled letters must stay doubled: a word listed with "gg" needs at least two g's, so a different word that only
//! has one isn't caught. A listed word only matches whole words (and their plurals) unless it has a `*`: `word*` also
//! matches the start of longer words, `*word*` anywhere. Digits glued to it don't make it a longer word (badword1,
//! 1badword, kys2), unless more letters follow them. A rule's `-word` entries are never caught.
//!
//! A number is never taken for a word: with "ass" listed, "455 kills", "4:55 left" and "respawn in 45s" aren't caught.
//! A match of a listed word that has more letters than digits needs at least as many letters as digits (so "a55"
//! isn't caught either; "a5s" and "@$$" are). A listed word that is all digits, like a hate number, is matched as
//! written, and never inside a longer number.
//!
//! Players' names are written run together, so the words catch names one of two ways ([`NameMatch`]): `Anywhere`, as
//! if listed `*word*` (a short word catches more than meant, ass in Assassin, unless its rule lists `-assassin`), or
//! `Words`, the name taken apart where its capitals and digits change first ([`crate::text::apart`]), then whole words
//! as in chat. Either way a listed number is never caught inside a longer one: 88 isn't in 1988.
//!
//! # How it's matched, and why it stays fast
//!
//! The Python version built one backtracking regular expression per rule, with lookbehind and lookahead at each
//! word's edges. Rust's `regex` has neither, and runs in linear time. So here:
//!
//! - **Each word's body** (its letters, the separators between them, a plural) is a `regex` pattern. The separators
//!   leave out the stand-ins of the two letters either side, so a pattern reads only one way (`matcher.py:92`).
//! - **The end of a word** ("no letter next, nor digits and then a letter") becomes a little more pattern after the
//!   body, matched but not taken: a test of what follows that has only one way to match, so it never changes which of
//!   the body's readings wins.
//! - **The start of a word** ("no letter before it, nor a letter and one or two digits") is a test of what came
//!   before, done by hand. One unanchored search finds the next place any word's body could start; there, the words
//!   whose start test passes are tried, anchored, in the rule's order, as one alternation. The first that matches is
//!   the one Python's alternation would have taken: the same leftmost-first order.
//! - **Text is cut** to 600 characters and runs of one character to two first ([`crate::text::normalise`]).
//! - **No Unicode classes.** Python's `\w` (thousands of ranges, four times between each two letters) would make
//!   huge automata, so each line is read through a small alphabet first: Python's white space becomes a space, and a
//!   letter or digit of another script that no listed word has becomes `W` (or `D` for a digit). Capital Latin letters
//!   never survive case folding, so those two can't be mistaken for anything typed.

use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};

use crate::rules::RuleId;
use crate::text::{apart, is_alnum, is_alpha, is_decimal, is_digit, is_space, normalise, strip};

/// What may stand in for each letter.
const STAND_INS: [(char, &str); 10] = [
    ('a', "a4@"),
    ('b', "b8"),
    ('e', "e3€"),
    ('g', "g96"),
    ('i', "i1!|"),
    ('l', "l1|"),
    ('o', "o0"),
    ('s', "s5$"),
    ('t', "t7+"),
    ('z', "z2"),
];
/// The stand-ins that aren't letters or digits, and the `(` `)` that together stand in for an o.
const SYMBOLS: [char; 8] = ['@', '€', '!', '|', '$', '+', '(', ')'];
/// Characters at most between two letters.
const SEPARATOR_LENGTH: u32 = 4;
/// What may come between a word and its plural's s, as Python's `[\s.,\-_*'"`~^:;/\\#=()\[\]{}<>]` (its white space
/// is a space by then).
const PLURAL_SEPARATORS: &str = " .,-_*'\"`~^:;/\\#=()[]{}<>";
/// What a letter or digit of another script that no listed word has reads as (see the module's docs).
const OTHER_LETTER: char = 'W';
const OTHER_DIGIT: char = 'D';
/// What a letter of a script written without spaces between words reads as, when no listed word has it: it never
/// ends a word (see [`unspaced`]).
const OTHER_UNSPACED: char = 'U';

/// A letter of a script written without spaces between its words (Chinese, Japanese, Thai, Lao, Khmer, Myanmar):
/// there a word is found inside the sentence, so these letters never end one. Every other script's letters do (D16).
fn unspaced(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF        // Thai, Lao
        | 0x1000..=0x109F      // Myanmar
        | 0x1780..=0x17FF      // Khmer
        | 0x3040..=0x30FF      // Hiragana, Katakana
        | 0x31F0..=0x31FF      // Katakana phonetic extensions
        | 0x3400..=0x4DBF      // CJK extension A
        | 0x4E00..=0x9FFF      // CJK unified ideographs
        | 0xF900..=0xFAFF      // CJK compatibility ideographs
        | 0xFF66..=0xFF9F      // half-width Katakana
        | 0x20000..=0x323AF)   // CJK extensions B to H
}

fn stand_ins(letter: char) -> Option<&'static str> {
    STAND_INS.iter().find(|(l, _)| *l == letter).map(|(_, s)| *s)
}

/// How the words catch players' names ([automod] `name_match`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameMatch {
    /// The word anywhere in the name, as if listed `*word*`: hitler catches Hitler, DasHitler, xXhitlerXx.
    Anywhere,
    /// The name taken apart where its capitals and digits change, then whole words as in chat: DasHitler is
    /// "Das Hitler" and caught, dashitler isn't.
    Words,
}

impl NameMatch {
    /// The setting's words: `anywhere` or `words`.
    pub fn parse(text: &str) -> Option<NameMatch> {
        match text {
            "anywhere" => Some(NameMatch::Anywhere),
            "words" => Some(NameMatch::Words),
            _ => None,
        }
    }
}

/// What a matcher reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Chat: whole words, unless a word has a `*`.
    Chat,
    /// Players' names.
    Names(NameMatch),
}

/// One rule's words, as the matcher takes them: its id, the words that catch (as listed: `word`, `word*`,
/// `*word*`), and its exceptions (without their `-`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: RuleId,
    pub words: Vec<String>,
    pub exceptions: Vec<String>,
}

/// A listed word found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The rule that caught it (for the banned names, the banned name's id).
    pub rule: RuleId,
    /// The listed word that caught it, as the rule lists it.
    pub word: String,
    /// What it caught, as matched: lower case, disguises undone.
    pub found: String,
    /// Where, in characters of the text as matched (normalised).
    pub start: usize,
    pub end: usize,
}

/// The test of what comes before a word, done by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// No test: `*word`, `*word*`, or a name matched anywhere.
    Open,
    /// A word with more letters than digits: no letter before it, nor a letter and one or two digits (so 1badword is
    /// caught, x1badword isn't). Python's `(?<![a-z])(?<![a-z]\d)(?<![a-z]\d\d)`, with a letter of any script.
    Word,
    /// A number, or more digits than letters: no letter or digit of any script before it. Python's `(?<![a-z0-9])`.
    Number,
    /// All digits, in a name matched anywhere: no digit before it. `(?<!\d)`.
    Digits,
}

impl Start {
    /// Its bit in a position's start mask; `Open` always passes.
    fn bit(self) -> u8 {
        match self {
            Start::Open => 0,
            Start::Word => 1,
            Start::Number => 2,
            Start::Digits => 4,
        }
    }
}

/// One listed word, ready to compile.
struct Plan {
    /// Its place in the entry's list.
    index: usize,
    start: Start,
    /// Has more letters than digits: a match that is more digits than letters isn't it (a number).
    wordy: bool,
    /// The letters and the separators between them, then its plural (both part of the match).
    body: String,
    /// The test of what follows: matched, but not part of the match.
    ahead: String,
}

/// The characters that listed words have and a line keeps as they are (see the module's docs): letters and digits
/// of other scripts. Everything else of that kind reads as `W` or `D`.
#[derive(Default)]
struct Listed {
    word_chars: Vec<char>,
    digits: Vec<char>,
}

impl Listed {
    fn add(&mut self, c: char) {
        if !c.is_ascii() && is_alnum(c) && !self.word_chars.contains(&c) {
            self.word_chars.push(c);
            if is_decimal(c) {
                self.digits.push(c);
            }
        }
    }

    /// A character of a line as the patterns read it.
    fn read(&self, c: char) -> char {
        if is_space(c) {
            ' '
        } else if !c.is_ascii() && is_alnum(c) && !self.word_chars.contains(&c) {
            if is_decimal(c) {
                OTHER_DIGIT
            } else if unspaced(c) {
                OTHER_UNSPACED
            } else {
                OTHER_LETTER
            }
        } else {
            c
        }
    }

    /// Python's `\d`, as a class's insides: ASCII digits, `D`, and the listed digits of other scripts.
    fn digit_class(&self) -> String {
        let mut class = format!("0-9{OTHER_DIGIT}");
        for &c in &self.digits {
            class.push_str(&lit(c));
        }
        class
    }

    /// What ends a word as a letter, as a class's insides: a Latin letter, `W`, and the listed letters of other
    /// scripts. Every script's letters end a word (decided 1 December 2026, D16): the Python version's edges
    /// were Latin only, so a word of another script was caught inside a longer word of that script.
    fn letter_class(&self) -> String {
        let mut class = format!("a-z{OTHER_LETTER}");
        for &c in self.word_chars.iter().filter(|&&c| !is_decimal(c) && !unspaced(c)) {
            class.push_str(&lit(c));
        }
        class
    }

    /// Python's `\w` minus `_`, as a class's insides.
    fn word_class(&self) -> String {
        let mut class = format!("a-z0-9{OTHER_LETTER}{OTHER_DIGIT}{OTHER_UNSPACED}");
        for &c in &self.word_chars {
            class.push_str(&lit(c));
        }
        class
    }
}

/// A letter as a word's edge reads it, in any script: what [`Listed::letter_class`] holds once a line is read (a
/// Latin letter, or another script's letter or digit that isn't a decimal digit).
fn edge_letter(c: char) -> bool {
    c.is_ascii_lowercase() || (!c.is_ascii() && is_alnum(c) && !is_decimal(c) && !unspaced(c))
}

/// One character as a pattern's literal (inside a class or not): ASCII letters and digits as they are, everything
/// else by its code, so nothing typed can mean anything to the pattern.
fn lit(c: char) -> String {
    if c.is_ascii_alphanumeric() { c.to_string() } else { format!("\\x{{{:X}}}", c as u32) }
}

/// What a listed word is made of once matching has taken out what it ignores: its characters, as matched, without
/// white space. Empty when it has no letter or digit left (a word of nothing, which would catch every line).
fn letters_of(word: &str) -> Vec<char> {
    let letters: Vec<char> = strip(&normalise(word.trim_matches('*'))).chars().filter(|&c| !is_space(c)).collect();
    if letters.iter().any(|&c| is_alnum(c)) { letters } else { Vec::new() }
}

/// Whether a listed word has more letters than digits: its matches need letters too, so a number isn't it.
fn wordy(word: &str) -> bool {
    let normal = normalise(word.trim_matches('*'));
    normal.chars().filter(|&c| is_alpha(c)).count() > normal.chars().filter(|&c| is_digit(c)).count()
}

/// More digits than letters: "455", "4:55", "45s" are numbers, not a disguised word.
fn number_like(found: &[char]) -> bool {
    found.iter().filter(|&&c| is_digit(c)).count() > found.iter().filter(|&&c| is_alpha(c)).count()
}

fn letter(c: char) -> String {
    let choices: String = stand_ins(c).map_or_else(|| lit(c), |s| s.chars().map(lit).collect());
    if c == 'o' { format!("(?:[{choices}]|\\x28\\x29)+") } else { format!("[{choices}]+") }
}

/// What may come between two letters: up to four of anything that isn't a letter or digit, but not the stand-ins of
/// these two letters (those are the letters), so the pattern never has two readings.
fn separator(before: char, after: char, listed: &Listed) -> String {
    let mut own: Vec<char> = SYMBOLS
        .iter()
        .copied()
        .filter(|s| {
            stand_ins(before).is_some_and(|i| i.contains(*s))
                || stand_ins(after).is_some_and(|i| i.contains(*s))
                || ((before == 'o' || after == 'o') && (*s == '(' || *s == ')'))
        })
        .collect();
    own.sort_unstable();
    let own: String = own.into_iter().map(lit).collect();
    format!("[^{}{own}]{{0,{SEPARATOR_LENGTH}}}", listed.word_class())
}

fn plural() -> String {
    let separators: String = PLURAL_SEPARATORS.chars().map(lit).collect();
    let separator = format!("[{separators}]{{0,3}}");
    format!("(?:{separator}(?:[e3]{separator})?[s5\\x24z]+)?")
}

/// One listed word's plan, or `None` for a word of nothing (never matched).
fn plan(index: usize, word: &str, mode: Mode, listed: &Listed) -> Option<Plan> {
    let anywhere = mode == Mode::Names(NameMatch::Anywhere);
    let open_start = word.starts_with('*') || anywhere;
    let open_end = word.ends_with('*') || anywhere;
    let letters = letters_of(word);
    if letters.is_empty() {
        return None;
    }
    let mut body = letter(letters[0]);
    for pair in letters.windows(2) {
        body.push_str(&separator(pair[0], pair[1], listed));
        body.push_str(&letter(pair[1]));
    }
    let digits = listed.digit_class();
    let letter_class = listed.letter_class();
    let wordy = wordy(word);
    let (start, ahead) = if anywhere && letters.iter().all(|&c| is_digit(c)) {
        // 88 is in Sniper88 and xX88Xx, not in 1988.
        (Start::Digits, format!("(?:\\z|[^{digits}])"))
    } else if open_end {
        // Open at the end: no plural, and anything may follow.
        (if open_start { Start::Open } else if wordy { Start::Word } else { Start::Number }, String::new())
    } else if wordy {
        // A digit glued to a word that's mostly letters doesn't make it a longer word: badword1, 1badword and kys2
        // are caught (audit 2026-11, 5.5). Digits joined to more letters still do (4ss4ss1n isn't ass).
        body.push_str(&plural());
        let ahead = format!("(?:\\z|[^{letter_class}{digits}]|[{digits}]+(?:\\z|[^{letter_class}{digits}]))");
        (if open_start { Start::Open } else { Start::Word }, ahead)
    } else {
        body.push_str(&plural());
        (if open_start { Start::Open } else { Start::Number }, format!("(?:\\z|[^{letter_class}{digits}])"))
    };
    Some(Plan { index, start, wordy, body, ahead })
}

fn build(pattern: &str) -> Option<Regex> {
    // A word hundreds of characters long still compiles; one that somehow doesn't is left out, never a panic.
    RegexBuilder::new(pattern).size_limit(64 << 20).build().ok()
}

/// The anchored alternation for one start mask (one group per word, in order), and which word each group is.
type Anchored = Option<(Regex, Vec<usize>)>;

/// One rule's words (or its exceptions) compiled: the search for the next place any of them could start, and, for
/// each set of start tests a place can pass, the anchored alternation of the words that may start there (compiled
/// the first time a place needs it: most lines need one or two of the eight).
struct Alternation {
    words: Vec<Plan>,
    /// Bits of the start tests these words have.
    present: u8,
    find: Option<Regex>,
    anchored: [OnceLock<Anchored>; 8],
}

/// A match: where (in characters), which word (its place in the entry's list), and where to look on from (a byte of
/// the line as read).
struct Found {
    start: usize,
    end: usize,
    word: usize,
    resume: usize,
}

impl Alternation {
    fn new(words: &[String], mode: Mode, listed: &Listed) -> Alternation {
        let words: Vec<Plan> = words.iter().enumerate().filter_map(|(i, w)| plan(i, w, mode, listed)).collect();
        let present = words.iter().fold(0, |bits, w| bits | w.start.bit());
        let find = if words.is_empty() {
            None
        } else {
            let alternatives: Vec<String> = words.iter().map(|w| format!("(?:{}{})", w.body, w.ahead)).collect();
            build(&alternatives.join("|"))
        };
        Alternation { words, present, find, anchored: Default::default() }
    }

    /// The words that may start where these start tests pass (`mask`, of the tests these words have), as one anchored
    /// alternation in their order.
    fn anchored(&self, mask: u8) -> Option<&(Regex, Vec<usize>)> {
        self.anchored[usize::from(mask & 7)]
            .get_or_init(|| {
                let chosen: Vec<&Plan> =
                    self.words.iter().filter(|w| w.start == Start::Open || w.start.bit() & mask != 0).collect();
                if chosen.is_empty() {
                    return None;
                }
                let alternatives: Vec<String> = chosen.iter().map(|w| format!("({}){}", w.body, w.ahead)).collect();
                build(&format!("^(?:{})", alternatives.join("|")))
                    .map(|regex| (regex, chosen.iter().map(|w| w.index).collect()))
            })
            .as_ref()
    }

    fn is_wordy(&self, index: usize) -> bool {
        self.words.iter().any(|w| w.index == index && w.wordy)
    }

    /// The next match starting at or after byte `at` of the line as read, as Python's `finditer` finds them.
    fn next(&self, line: &Line, mut at: usize) -> Option<Found> {
        let find = self.find.as_ref()?;
        while at <= line.read.len() {
            let candidate = find.find_at(&line.read, at)?;
            let byte = candidate.start();
            let start = line.char_at(byte);
            let mask = line.start_mask(start) & self.present;
            if let Some((regex, which)) = self.anchored(mask)
                && let Some(captures) = regex.captures(&line.read[byte..])
                && let Some((group, matched)) =
                    which.iter().enumerate().find_map(|(g, _)| captures.get(g + 1).map(|m| (g, m)))
            {
                // A body is never empty, so this goes on past where it started.
                let end_byte = byte + matched.end();
                return Some(Found { start, end: line.char_at(end_byte), word: which[group], resume: end_byte });
            }
            // Nothing may start here after all: on from the next character.
            at = byte + line.read[byte..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    /// Every match, as `finditer` gives them (each search going on from the last match's end).
    fn spans(&self, line: &Line) -> Vec<(usize, usize)> {
        let mut spans = Vec::new();
        let mut at = 0;
        while let Some(found) = self.next(line, at) {
            spans.push((found.start, found.end));
            at = found.resume;
        }
        spans
    }
}

/// A line ready to match: its characters as normalised, and as the patterns read them (one for one).
struct Line {
    chars: Vec<char>,
    read: String,
    /// The byte where each character of `read` starts, and its length at the end.
    offsets: Vec<usize>,
}

impl Line {
    fn new(normal: &str, listed: &Listed) -> Line {
        let chars: Vec<char> = normal.chars().collect();
        let mut read = String::with_capacity(normal.len());
        let mut offsets = Vec::with_capacity(chars.len() + 1);
        for &c in &chars {
            offsets.push(read.len());
            read.push(listed.read(c));
        }
        offsets.push(read.len());
        Line { chars, read, offsets }
    }

    fn char_at(&self, byte: usize) -> usize {
        self.offsets.partition_point(|&b| b < byte)
    }

    /// Which start tests pass at character `i` (bits of [`Start::bit`]).
    fn start_mask(&self, i: usize) -> u8 {
        let before = |k: usize| if i >= k { Some(self.chars[i - k]) } else { None };
        let letter = |c: Option<char>| c.is_some_and(edge_letter);
        let digit = |c: Option<char>| c.is_some_and(is_decimal);
        let mut mask = 0;
        let (one, two, three) = (before(1), before(2), before(3));
        if !(letter(one) || (digit(one) && letter(two)) || (digit(one) && digit(two) && letter(three))) {
            mask |= Start::Word.bit();
        }
        if !one.is_some_and(|c| edge_letter(c) || is_decimal(c)) {
            mask |= Start::Number.bit();
        }
        if !digit(one) {
            mask |= Start::Digits.bit();
        }
        mask
    }
}

struct Compiled {
    id: RuleId,
    words: Vec<String>,
    catches: Alternation,
    exceptions: Option<Alternation>,
}

/// The words of a list of rules, compiled to find them in chat or in names.
pub struct Matcher {
    mode: Mode,
    listed: Listed,
    entries: Vec<Compiled>,
}

impl Matcher {
    /// A matcher of these entries, in this order (the order hits come back in).
    pub fn new(mode: Mode, entries: impl IntoIterator<Item = Entry>) -> Matcher {
        let entries: Vec<Entry> = entries.into_iter().collect();
        let mut listed = Listed::default();
        for entry in &entries {
            for word in entry.words.iter().chain(&entry.exceptions) {
                letters_of(word).into_iter().for_each(|c| listed.add(c));
            }
        }
        let entries = entries
            .into_iter()
            .map(|entry| Compiled {
                id: entry.id,
                catches: Alternation::new(&entry.words, mode, &listed),
                exceptions: (!entry.exceptions.is_empty()).then(|| Alternation::new(&entry.exceptions, mode, &listed)),
                words: entry.words,
            })
            .collect();
        Matcher { mode, listed, entries }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// A line or a name as this matcher reads it: normalised, and for names matched as words, taken apart first.
    pub fn normal(&self, text: &str) -> String {
        match self.mode {
            Mode::Names(NameMatch::Words) => normalise(&apart(text)),
            _ => normalise(text),
        }
    }

    /// Each rule that a line (or a name) catches, once, in the rules' order, with what caught it and where.
    pub fn find(&self, text: &str) -> Vec<Hit> {
        self.find_normal(&self.normal(text), 0)
    }

    /// [`Matcher::find`] on text that is normalised already, leaving out matches that end at or before character
    /// `from`: what a word split over lines needs (the earlier lines, then this one, matched from where it starts).
    pub fn find_normal(&self, normal: &str, from: usize) -> Vec<Hit> {
        let line = Line::new(normal, &self.listed);
        let mut hits = Vec::new();
        for entry in &self.entries {
            // The exceptions' matches, found the first time a match needs them.
            let mut allowed: Option<Vec<(usize, usize)>> = None;
            let mut at = 0;
            while let Some(found) = entry.catches.next(&line, at) {
                // A match that's left out still uses up its text, as Python's finditer goes on from its end.
                at = found.resume;
                if found.end <= from {
                    continue;
                }
                if entry.catches.is_wordy(found.word) && number_like(&line.chars[found.start..found.end]) {
                    continue;
                }
                let spans = || entry.exceptions.as_ref().map(|e| e.spans(&line)).unwrap_or_default();
                if allowed.get_or_insert_with(spans).iter().any(|&(start, end)| start <= found.start && found.end <= end) {
                    continue;
                }
                hits.push(Hit {
                    rule: entry.id,
                    word: entry.words[found.word].clone(),
                    found: line.chars[found.start..found.end].iter().collect(),
                    start: found.start,
                    end: found.end,
                });
                break;
            }
        }
        hits
    }
}
