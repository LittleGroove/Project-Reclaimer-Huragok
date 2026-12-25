//! Cases run through the Python version itself (`tests/golden/`, each file says which): random rules and lines through
//! its matcher, normalise, apart and plain_name, and random word list lines through its parse_line, step_for, ladder
//! and strike_text. The Rust gives the same, case for case. (While porting, 33,000 more such cases agreed, and every
//! code point normalised as Python does but the characters new in Unicode 16.0: text.rs.)

use serde_json::Value;
use vergil::text::{apart, normalise, plain_name};
use vergil::*;

use crate::legacy;

fn golden(name: &str) -> Value {
    let path = format!("{}/tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_matcher_finds_what_the_python_version_found() {
    let file = golden("matcher.json");
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() >= 500);
    let mut changed = 0;
    for (n, case) in cases.iter().enumerate() {
        let text = case["text"].as_str().unwrap();
        let mode = match case["mode"].as_str() {
            None => Mode::Chat,
            Some("anywhere") => Mode::Names(NameMatch::Anywhere),
            Some("words") => Mode::Names(NameMatch::Words),
            Some(other) => panic!("{other}"),
        };
        let entries = case["rules"].as_array().unwrap().iter().enumerate().map(|(i, rule)| Entry {
            id: i as i64,
            words: strings(&rule["words"]),
            exceptions: strings(&rule["allow"]),
        });
        let found: Vec<Value> = Matcher::new(mode, entries)
            .find(text)
            .into_iter()
            .map(|hit| serde_json::json!([hit.rule, hit.word, hit.found, hit.start, hit.end]))
            .collect();
        let theirs = case["hits"].as_array().unwrap();
        if &found != theirs {
            // Whole words in every script that spaces its words (decided 1 December 2026, D16): the Python
            // version's edges were Latin only. The one difference allowed is a hit of Python's that a letter or digit
            // of another script now holds back, at its start or its end; nothing is found that Python didn't find.
            let normal: Vec<char> = case["normal"].as_str().unwrap().chars().collect();
            let other = |i: Option<usize>| i.and_then(|i| normal.get(i)).is_some_and(|&c| !c.is_ascii() && vergil::text::is_alnum(c));
            for hit in &found {
                assert!(theirs.contains(hit), "case {n}: {hit} wasn't Python's: {case}");
            }
            for hit in theirs.iter().filter(|hit| !found.contains(hit)) {
                let (start, end) = (hit[3].as_u64().unwrap() as usize, hit[4].as_u64().unwrap() as usize);
                assert!(other(start.checked_sub(1)) || other(Some(end)), "case {n}: {hit} lost with no other script at its edge: {case}");
            }
            changed += 1;
        }
        assert_eq!(normalise(text), case["normal"].as_str().unwrap(), "case {n}");
        assert_eq!(apart(text), case["apart"].as_str().unwrap(), "case {n}");
        assert_eq!(plain_name(text), case["plain"].as_str().unwrap(), "case {n}");
    }
    assert_eq!(changed, 3, "the cases D16 changes (an Arabic-Indic digit, an Ethiopic numeral either side)");
}

#[test]
fn every_word_list_line_climbs_the_ladder_the_python_version_climbed() {
    let file = golden("ladders.json");
    let lines = file["lines"].as_array().unwrap();
    assert!(lines.len() >= 300);
    for case in lines {
        let line = case["line"].as_str().unwrap();
        let rule = legacy::parse(line).rule(1);
        assert_eq!(rule.problems(), [], "{line}");
        let steps: Vec<String> = (0..strings(&case["steps"]).len() as u32)
            .map(|n| match rule.next(n) {
                Next::Report => "report".to_owned(),
                Next::Strike { does, .. } => does.to_string(),
            })
            .collect();
        assert_eq!(steps, strings(&case["steps"]), "{line}");
        assert_eq!(rule.ladder(), strings(&case["ladder"]), "{line}");
        if let Some(texts) = case["strike_texts"].as_array() {
            let ours: Vec<String> = (1..=texts.len() as u32).map(|n| rule.strike_text(n)).collect();
            assert_eq!(ours, strings(&case["strike_texts"]), "{line}");
        }
    }
}
