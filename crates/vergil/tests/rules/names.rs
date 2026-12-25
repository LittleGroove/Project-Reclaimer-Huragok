//! Players' names: banned names, names with a listed word in them (anywhere, or as a word of its own), and names
//! with only a reporting rule's word, which the staff are asked about (`test_automod.py`'s name tests).

use vergil::text::apart;
use vergil::*;

use crate::harness::*;

const NAMES: [&str; 12] = [
    "Badword", "DasBadword", "xXbadwordXx", "dasbadword", "BADWORDFAN", "B4dw0rdGuy", "HiBaDwOrD", "Sniper1234",
    "xX1234Xx", "Mike91234", "Okword", "xXOkwordXx",
];

fn caught_names(how: Option<NameMatch>) -> Vec<&'static str> {
    let rules = rules(&["badword | | | | slurs", "ok, -okword | | | | rude", "1234 | | | | numbers"]);
    let matcher = match how {
        Some(how) => Matcher::names(&rules, how),
        None => Matcher::chat(&rules),
    };
    NAMES.into_iter().filter(|name| !matcher.find(name).is_empty()).collect()
}

#[test]
fn how_a_word_catches_a_name() {
    // anywhere: the word anywhere in the name, the rule's exceptions still let theirs through; a number never inside
    // a longer one.
    assert_eq!(
        caught_names(Some(NameMatch::Anywhere)),
        ["Badword", "DasBadword", "xXbadwordXx", "dasbadword", "BADWORDFAN", "B4dw0rdGuy", "HiBaDwOrD", "Sniper1234", "xX1234Xx"]
    );
    // words: the name taken apart where its capitals and digits change, then whole words as in chat.
    assert_eq!(caught_names(Some(NameMatch::Words)), ["Badword", "DasBadword", "B4dw0rdGuy", "HiBaDwOrD", "Sniper1234", "xX1234Xx"]);
    // Chat, as before: whole words.
    assert_eq!(caught_names(None), ["Badword"]);
    assert_eq!(apart("xXHitlerXx"), "x X Hitler Xx");
    assert_eq!(apart("Sniper1234"), "Sniper 1234");
    assert_eq!(apart("HiElleHitler"), "Hi Elle Hitler");
    assert_eq!(apart("ALLCAPS"), "ALLCAPS");
    let hit = &Matcher::names(&rules(&["otherword, badword | | | | slurs"]), NameMatch::Anywhere).find("xXb4dw0rdXx")[0];
    assert_eq!((hit.word.as_str(), hit.found.as_str()), ("badword", "b4dw0rd")); // the listed word, and what it caught
    assert_eq!(NameMatch::parse("everywhere"), None);
    assert_eq!(NameMatch::parse("words"), Some(NameMatch::Words));
}

fn check(banned: &[&str], how: Option<NameMatch>, allowed: &[&str]) -> NameCheck {
    let banned: Vec<BannedName> =
        banned.iter().enumerate().map(|(i, name)| BannedName { id: i as i64 + 1, name: (*name).to_owned() }).collect();
    let rules = rules(&["badword | | 1h, 1d, 7d | 3 | slurs", "rudeword | 1d, 3d | | | rude", "askword | | | | ask"]);
    NameCheck::new(&banned, &rules, how, allowed.iter().map(|name| text::plain_name(name)))
}

#[test]
fn a_name_with_a_listed_word_is_kicked_until_it_changes_with_no_strike() {
    let names = check(&[], Some(NameMatch::Anywhere), &[]);
    // A kick, never a strike: the verdict names the rule's word, and nothing counts on the ladder.
    let NameVerdict::Word(hit) = names.judge("xX BadWord Xx") else { panic!("not kicked") };
    assert_eq!((hit.rule, hit.word.as_str()), (1, "badword"));
    assert!(matches!(names.judge("DasBadword"), NameVerdict::Word(_)));
    assert_eq!(names.judge("Zed"), NameVerdict::Fine);
}

#[test]
fn name_match_words_takes_the_name_apart_first() {
    let names = check(&[], Some(NameMatch::Words), &[]);
    assert_eq!(names.judge("dasbadword"), NameVerdict::Fine); // one word: not "badword" as a word of its own
    assert!(matches!(names.judge("DasBadword"), NameVerdict::Word(_))); // Das Badword
}

#[test]
fn a_banned_name_disguised_or_not_is_kicked_and_stars_lift_its_ends() {
    let names = check(&["Bravo", "xX Edgelord Xx", "*lic*"], None, &[]);
    for (name, id) in [("Bravo", 1), ("BR4VO", 1), ("xX Edgelord Xx", 2), ("Alice", 3)] {
        let NameVerdict::Banned(hit) = names.judge(name) else { panic!("{name} not banned") };
        assert_eq!(hit.rule, id, "{name}");
    }
    assert_eq!(names.judge("Charlie"), NameVerdict::Fine);
    // With the rules' words off for names, a banned name still kicks; a word doesn't.
    assert_eq!(names.judge("badword"), NameVerdict::Fine);
    // A name taken off the banned names but still a rule's word stays caught by the rule.
    assert!(matches!(check(&[], Some(NameMatch::Anywhere), &[]).judge("badword"), NameVerdict::Word(_)));
}

#[test]
fn a_name_with_only_a_reporting_rules_word_is_asked_about_until_the_staff_allow_it() {
    let names = check(&[], Some(NameMatch::Anywhere), &[]);
    let NameVerdict::Ask(hit) = names.judge("xXAskwordXx") else { panic!("not asked") };
    assert_eq!(hit.rule, 3);
    // Allowed by the staff, as names_allowed keeps it (its plain name): fine from then on, disguised or not.
    let allowed = check(&[], Some(NameMatch::Anywhere), &["xX Askword Xx"]);
    assert_eq!(allowed.judge("xXAskwordXx"), NameVerdict::Fine);
    // A kicking word beats a reporting one, and allowing a name never lets a banned one or a kicking word through.
    let both = check(&["xXAskwordXx"], Some(NameMatch::Anywhere), &["xXAskwordXx", "AskwordBadword"]);
    assert!(matches!(both.judge("xXAskwordXx"), NameVerdict::Banned(_)));
    assert!(matches!(both.judge("AskwordBadword"), NameVerdict::Word(_)));
}

#[test]
fn a_rule_that_doesnt_catch_names_leaves_them_alone() {
    let mut rude = legacy_rule("rudeword | 1d, 3d | | | rude", 1);
    rude.match_names = false;
    let rules = RuleSet::load([rude, legacy_rule("badword | 1d | | | slurs", 2)]);
    let names = NameCheck::new(&[], &rules, Some(NameMatch::Anywhere), []);
    assert_eq!(names.judge("Rudeword"), NameVerdict::Fine);
    assert!(matches!(names.judge("Badword"), NameVerdict::Word(_)));
    // In chat it still catches.
    assert_eq!(Matcher::chat(&rules).find("rudeword").len(), 1);
}

fn legacy_rule(line: &str, id: i64) -> WordRule {
    crate::legacy::parse(line).rule(id)
}

#[test]
fn a_plain_name_is_what_matching_reads_without_white_space() {
    assert_eq!(text::plain_name("  xX B4d Word Xx  "), "xxb4dwordxx");
    assert_eq!(text::plain_name("*Bravo*"), "bravo");
    // Greek capital beta and alpha, small capitals r, v and o
    assert_eq!(text::plain_name("\u{392}\u{280}\u{391}\u{1d20}\u{1d0f}"), "bravo");
}
