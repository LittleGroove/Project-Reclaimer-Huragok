//! One player's chat kept for moments: a word split over lines, a burst as one strike, a report that never holds up
//! a strike (`test_split_lines_and_exemptions`, `test_lines_close_together_are_one_strike_by_default`, audit 5.4).

use std::time::{Duration, Instant};

use vergil::*;

use crate::harness::*;

const SPLIT: Duration = Duration::from_secs(10);
const COOLDOWN: Duration = Duration::from_secs(10);

fn matcher() -> (RuleSet, Matcher) {
    let set = rules(&["badword | | 1h, 1d, 7d | 3 | slurs", "askword | | | | ask", "kickword | | 0"]);
    let matcher = Matcher::chat(&set);
    (set, matcher)
}

fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn a_word_split_over_lines_sent_close_together_is_caught() {
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    assert_eq!(memory.hear(&matcher, start, "you are a bad", SPLIT), None);
    let heard = memory.hear(&matcher, at(start, 2), "word", SPLIT).expect("split word caught");
    assert_eq!(heard.evidence, "you are a bad / word");
    assert_eq!((heard.hits[0].rule, heard.hits[0].word.as_str()), (1, "badword"));
    // The catch clears what was kept: "word" again doesn't catch with the old line.
    assert_eq!(memory.hear(&matcher, at(start, 3), "word", SPLIT), None);
}

#[test]
fn lines_further_apart_than_split_seconds_arent_joined() {
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    memory.hear(&matcher, start, "a bad", SPLIT);
    assert_eq!(memory.hear(&matcher, at(start, 11), "word", SPLIT), None);
    // Exactly split_seconds apart still counts.
    let mut memory = ChatMemory::new();
    memory.hear(&matcher, start, "a bad", SPLIT);
    assert!(memory.hear(&matcher, at(start, 10), "word", SPLIT).is_some());
}

#[test]
fn lines_that_dont_finish_a_word_catch_nothing() {
    // A near miss, then more lines that don't finish the word: nothing, however they join.
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    memory.hear(&matcher, start, "bad", SPLIT);
    assert_eq!(memory.hear(&matcher, at(start, 1), "wordy fun", SPLIT), None);
    assert_eq!(memory.hear(&matcher, at(start, 2), "gg", SPLIT), None);
}

/// The Python version cut the earlier lines and the new one, joined, to 600 characters: after a long line the new
/// one was never looked at, so a long line first let a split word through (`automod.py:201`, `matcher.py:64`).
#[test]
fn a_long_line_before_a_split_word_doesnt_hide_it() {
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    memory.hear(&matcher, start, &"spam ".repeat(150), SPLIT);
    memory.hear(&matcher, at(start, 1), "you are a bad", SPLIT);
    assert!(memory.hear(&matcher, at(start, 2), "word", SPLIT).is_some());
}

#[test]
fn only_the_last_three_lines_are_kept() {
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    for (n, line) in ["b", "a", "d", "w", "o", "r"].iter().enumerate() {
        assert_eq!(memory.hear(&matcher, at(start, n as u64), line, SPLIT), None, "{line}");
    }
    // "badword" over seven lines: only "w o r" are kept before "d", so it isn't caught.
    assert_eq!(memory.hear(&matcher, at(start, 6), "d", SPLIT), None);
}

#[test]
fn lines_close_together_are_one_strike() {
    let (set, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    let heard = memory.hear(&matcher, start, "badword", SPLIT).unwrap();
    let only_reports = heard.hits.iter().all(|hit| set.get(hit.rule).unwrap().report_only);
    assert!(!memory.held(start, only_reports, COOLDOWN));
    memory.struck(start);
    assert!(memory.hear(&matcher, at(start, 1), "BADWORD!!", SPLIT).is_some());
    assert!(memory.held(at(start, 1), false, COOLDOWN)); // the same burst: no second strike
    assert!(memory.held(at(start, 9), false, COOLDOWN));
    assert!(!memory.held(at(start, 10), false, COOLDOWN));
}

/// Audit 2026-11, 5.4: a word that only reports set the strike's cooldown, so the slurs after it in those 10 s were
/// nothing at all. Reports have their timer, strikes theirs.
#[test]
fn a_word_that_only_reports_doesnt_hold_up_a_strike() {
    let (set, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    let heard = memory.hear(&matcher, start, "askword", SPLIT).unwrap();
    let only_reports = heard.hits.iter().all(|hit| set.get(hit.rule).unwrap().report_only);
    assert!(only_reports && !memory.held(start, true, COOLDOWN));
    memory.reported(start);
    assert!(memory.held(at(start, 1), true, COOLDOWN)); // a burst of reports is one
    assert!(!memory.held(at(start, 2), false, COOLDOWN)); // a strike isn't held up
}

#[test]
fn what_is_kept_says_when_it_was_last_touched() {
    let (_, matcher) = matcher();
    let start = Instant::now();
    let mut memory = ChatMemory::new();
    assert_eq!(memory.last_seen(), None);
    memory.hear(&matcher, start, "hello", SPLIT);
    memory.struck(at(start, 5));
    assert_eq!(memory.last_seen(), Some(at(start, 5)));
    assert_eq!(chat::FORGET_AFTER, Duration::from_secs(3600));
}
