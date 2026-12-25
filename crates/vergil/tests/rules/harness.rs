//! What the tests share: rules from the Python version's word list lines (`legacy`), and short ways to match.

#![allow(dead_code)]

use vergil::*;

use crate::legacy;

/// A rule from one line of the Python version's word list, as the exporter makes it (id 1).
pub fn rule(line: &str) -> WordRule {
    let rule = legacy::parse(line).rule(1);
    assert!(rule.problems().is_empty(), "{line}: {:?}", rule.problems());
    rule
}

/// What each of the first `strikes` strikes does, in the ladder's short form: Python's `str(r.step_for(n))`.
pub fn ladder(line: &str, strikes: u32) -> Vec<String> {
    let rule = rule(line);
    (0..strikes)
        .map(|n| match rule.next(n) {
            Next::Report => "report".to_owned(),
            Next::Strike { does, .. } => does.to_string(),
        })
        .collect()
}

/// A rule set of these lines, ids and places 1, 2, 3… (unnamed lines are `rule<n>`).
pub fn rules(lines: &[&str]) -> RuleSet {
    RuleSet::load(lines.iter().enumerate().map(|(i, line)| legacy::parse(line).rule(i as i64 + 1)))
}

/// One rule whose words are this comma-separated list (`-word` an exception), only reporting.
pub fn words(list: &str) -> WordRule {
    WordRule::new(1, "x").with_words(list.split(',').map(str::trim)).reporting()
}

/// The chat matcher of one rule with these words.
pub fn chat(list: &str) -> Matcher {
    Matcher::chat(&RuleSet::load([words(list)]))
}

/// Whether a line of chat is caught by a rule with these words.
pub fn caught(text: &str, list: &str) -> bool {
    !chat(list).find(text).is_empty()
}

pub const SECOND: u64 = 1;
pub const MINUTE: u64 = 60;
pub const HOUR: u64 = 3_600;
pub const DAY: u64 = 86_400;
