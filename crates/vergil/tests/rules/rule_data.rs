//! Word rules as data: what's refused, a refused rule left out but never the whole list, an edit that brings a
//! problem keeping the rules in force, and the rows as `word_rules` and `word_rule_steps` keep them.

use vergil::*;

use crate::harness::*;

fn acting(id: i64, name: &str, words: &[&str]) -> WordRule {
    WordRule::new(id, name).with_words(words.iter()).with_steps([Step::new(1, Does::Kick(None))])
}

#[test]
fn a_word_of_nothing_is_refused_with_its_codes() {
    // A list pasted from the web with a zero-width space between two commas would catch almost every line.
    for invisible in [0x200B, 0x0301, 0x3164, 0xFE0F, 0xE0020, 0x2800, 0x115F] {
        let word = char::from_u32(invisible).unwrap().to_string();
        let rule = acting(1, "threats", &["badword", &word]);
        assert_eq!(rule.problems(), [Problem::WordOfNothing(word.clone())]);
        let said = rule.problems()[0].to_string();
        assert!(said.contains(&format!("U+{invisible:04X}")) && said.contains("would catch almost every line"), "{said}");
    }
}

#[test]
fn what_else_a_rule_cant_hold() {
    let problems = |rule: WordRule| rule.problems();
    assert_eq!(problems(acting(1, "x", &["**"])), [Problem::OnlyStars("**".into())]);
    assert_eq!(problems(acting(1, "x", &["-onlyallowed"])), [Problem::OnlyExceptions]);
    assert_eq!(problems(acting(1, "two words", &["w"])), [Problem::Name("two words".into())]);
    assert_eq!(problems(acting(1, "Slurs", &["w"])), [Problem::Name("Slurs".into())]); // names are kept lower case
    assert_eq!(problems(acting(1, &"x".repeat(33), &["w"])), [Problem::Name("x".repeat(33))]);
    assert_eq!(problems(acting(1, "", &["w"])), [Problem::Name(String::new())]); // no words and no name: a mistake
    assert_eq!(problems(acting(1, "name", &["w"])), [Problem::CalledName]);
    assert!(Problem::CalledName.to_string().contains("!strike <player> name bans a player's name"));
    // A ladder with no words, for what Vergil can't hear (voice): only !strike climbs it.
    let voice = WordRule::new(1, "voice").with_steps([Step::new(1, Does::Mute(DAY)), Step::new(2, Does::Mute(7 * DAY))]);
    assert_eq!(problems(voice), []);
}

#[test]
fn steps_go_in_order_from_the_first_strike_and_nothing_comes_after_the_ban() {
    let with = |steps: Vec<Step>| WordRule::new(1, "x").with_words(["w"]).with_steps(steps).problems();
    assert_eq!(with(vec![]), [Problem::NoSteps]);
    assert_eq!(with(vec![Step::new(2, Does::Ban)]), [Problem::FirstStep(2)]);
    assert_eq!(with(vec![Step::new(1, Does::Mute(HOUR)), Step::new(1, Does::Ban)]), [Problem::StepOrder(1)]);
    assert_eq!(
        with(vec![Step::new(1, Does::Mute(HOUR)), Step::new(3, Does::Kick(None)), Step::new(2, Does::Ban)]),
        [Problem::StepOrder(2)]
    );
    assert_eq!(with(vec![Step::new(1, Does::Ban), Step::new(2, Does::Kick(None))]), [Problem::AfterBan(2)]);
    // Muted for good, then a mute for a time: the one for good is still on (Python refused "perm, 1d").
    assert_eq!(with(vec![Step::new(1, Does::MuteForGood), Step::new(2, Does::Mute(DAY))]), [Problem::MuteAfterForGood(2)]);
    // Kicks after it are fine: muted for good stays, as "w | 1d, perm | 2, 1h" did.
    assert_eq!(with(vec![Step::new(1, Does::MuteForGood), Step::new(3, Does::Kick(Some(HOUR)))]), []);
    // Only reporting means no steps; acting means some.
    assert_eq!(WordRule::new(1, "x").with_words(["w"]).reporting().problems(), []);
    let mut both = WordRule::new(1, "x").with_words(["w"]).reporting();
    both.steps = vec![Step::new(1, Does::Ban)];
    assert_eq!(both.problems(), [Problem::StepsOnAReport]);
}

#[test]
fn a_time_of_0_is_refused_the_server_may_read_it_as_no_end() {
    let with = |does: Does| WordRule::new(1, "x").with_words(["w"]).with_steps([Step::new(1, does)]).problems();
    for does in [
        Does::Mute(0),
        Does::Kick(Some(0)),
        Does::KickThenMute { kick: Some(0), mute: Some(HOUR) },
        Does::KickThenMute { kick: Some(HOUR), mute: Some(0) },
    ] {
        assert_eq!(with(does), [Problem::NoTime(1)], "{does:?}");
    }
    assert!(Problem::NoTime(3).to_string().contains("no time at all"));
    // The server's own kick, and a mute for good after it, have no time at all and are fine.
    assert_eq!(with(Does::KickThenMute { kick: None, mute: None }), []);
    assert_eq!(with(Does::Mute(u64::MAX)), [Problem::TooLong(1)]);
}

/// The simulation's finding 2 (26 October): one mistake used to stop the whole word list, and all of Vergil with it.
/// The rules that are fine stay in force; a rule left out keeps its id and place; of two rules named alike, the first
/// (by place) keeps the name.
#[test]
fn a_rule_that_doesnt_read_is_left_out_not_the_whole_list() {
    let mut late = acting(4, "slurs", &["b"]);
    late.position = 4;
    let set = RuleSet::load([
        acting(1, "slurs", &["a"]),
        acting(2, "foo", &["\u{200b}"]),
        acting(3, "rule3", &["unnamed"]),
        late,
        acting(5, "rule5", &["c"]),
    ]);
    assert_eq!(set.rules().iter().map(|r| r.id).collect::<Vec<_>>(), [1, 3, 5]);
    let left: Vec<(i64, i64)> = set.left_out().iter().map(|l| (l.rule.id, l.rule.position)).collect();
    assert_eq!(left, [(2, 2), (4, 4)]);
    assert!(matches!(set.left_out()[0].problems[..], [Problem::WordOfNothing(_)]));
    assert_eq!(set.left_out()[1].problems, [Problem::NameTaken { name: "slurs".into(), by: 1 }]);
    assert!(set.left_out()[1].to_string().contains("rule 1 is named slurs already"));
    // Two rows with one id: the second is left out.
    let twice = RuleSet::load([acting(1, "a", &["a"]), acting(1, "b", &["b"])]);
    assert_eq!(twice.left_out()[0].problems, [Problem::IdTaken(1)]);
}

/// Python's `test_vergil_starts_with_the_lines_that_read_and_keeps_watching`, `test_edits_apply_while_running` and
/// audit 2026-11, 5.13: an edit to the other rules applies while one is still left out; an edit that brings a new
/// problem is refused, naming it, and what was in force stays; putting the left-out one right brings it in.
#[test]
fn an_edit_that_brings_a_problem_keeps_the_rules_in_force() {
    let start = vec![acting(1, "slurs", &["badword"]), acting(2, "slurs", &["rudeword"]), acting(3, "rule3", &["kickword"])];
    let set = RuleSet::load(start.clone());
    assert_eq!(set.rules().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["slurs", "rule3"]);

    // Rule 2 still out: an edit to rule 3 applies.
    let mut edited = start.clone();
    edited[2] = acting(3, "rule3", &["kickword", "newword"]);
    let set = set.edit(edited.clone()).expect("an edit to the others applies");
    assert!(set.get(3).unwrap().words.contains(&"newword".to_owned()));
    assert_eq!(set.left_out().len(), 1);

    // A new problem: refused, named, and the rules stay.
    let mut broken = edited.clone();
    broken[2] = WordRule::new(3, "rule3").with_words(["kickword", "newword"]); // no steps
    let refused = set.edit(broken).expect_err("a new problem is refused");
    assert_eq!((refused.len(), refused[0].rule.id), (1, 3));
    assert_eq!(refused[0].problems, [Problem::NoSteps]);
    assert!(Matcher::chat(&set).find("newword").len() == 1); // what was in force still is

    // A rule renamed onto another's name is a new problem too.
    let mut clash = edited.clone();
    clash.push(acting(4, "rule3", &["dupe"]));
    assert!(set.edit(clash).is_err());

    // Put right: it comes in.
    let mut fixed = edited;
    fixed[1] = acting(2, "rude", &["rudeword"]);
    let set = set.edit(fixed).unwrap();
    assert_eq!(set.rules().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["slurs", "rude", "rule3"]);
    assert!(set.left_out().is_empty());
}

#[test]
fn the_words_column_splits_at_line_ends_only() {
    // U+2028 (pasted from the web) is a line end to Python's splitlines() but not to an editor: a word holding one stays
    // one word, and nothing after it becomes a word of its own.
    assert_eq!(WordRule::words_from("rude\r\nslurs\rbad\u{2028}word\u{85}x\n\n  spaced  \n"), ["rude", "slurs", "bad\u{2028}word\u{85}x", "spaced"]);
    let rule = acting(1, "x", &["badword", "*bad*", "-badminton", "-", "-\u{200b}"]);
    assert_eq!(rule.catches(), ["badword", "*bad*"]);
    assert_eq!(rule.exceptions(), ["badminton"]);
    assert_eq!(WordRule::words_from(&rule.words_text()), rule.words);
}

#[test]
fn steps_read_and_write_as_word_rule_steps_rows() {
    for does in [
        Does::Mute(DAY),
        Does::MuteForGood,
        Does::Kick(None),
        Does::Kick(Some(HOUR)),
        Does::KickThenMute { kick: None, mute: Some(3 * DAY) },
        Does::KickThenMute { kick: Some(HOUR), mute: None },
        Does::Ban,
    ] {
        let (name, duration, kick) = does.row();
        assert_eq!(Does::from_row(name, duration, kick), Ok(does));
    }
    assert_eq!(Does::Mute(DAY).row(), ("mute", Some(86_400), None));
    assert_eq!(Does::KickThenMute { kick: Some(HOUR), mute: None }.row(), ("kick_then_mute", None, Some(3_600)));
    assert!(Does::from_row("mute", None, None).is_err()); // for good is mute_for_good
    assert!(Does::from_row("ban", Some(60), None).is_err()); // a ban is for good: anything timed is a kick
    assert!(Does::from_row("warn", None, None).is_err());
    let steps = WordRule::steps_from_rows([(1, "mute".to_owned(), Some(600), None), (3, "ban".to_owned(), None, None)]);
    assert_eq!(steps, Ok(vec![Step::new(1, Does::Mute(600)), Step::new(3, Does::Ban)]));
    let bad = WordRule::steps_from_rows([(0x1_0000_0000, "ban".to_owned(), None, None)]);
    assert!(matches!(bad, Err(Problem::StepRow { .. })));
}

#[test]
fn a_typed_rule_name_finds_its_rule_with_an_s_more_or_less() {
    let set = rules(&["badword | 1d | | | slurs", "rudeword | 1d | | | rude"]);
    assert_eq!(set.called("SLURS").map(|r| r.id), Some(1));
    assert_eq!(set.called("slur").map(|r| r.id), Some(1));
    assert_eq!(set.called("rudes").map(|r| r.id), Some(2));
    assert_eq!(set.called("spam"), None);
}

/// The steps as the window and `huragok rules` write them: each strike's in turn, read back as written, and a mistake
/// said as a sentence.
#[test]
fn steps_are_written_and_read_back_as_the_window_and_the_commands_write_them() {
    use vergil::rules::{steps_from_text, steps_text};
    use vergil::time::{DAY, HOUR};
    let steps = vec![
        Step::new(1, Does::Mute(DAY)),
        Step::new(2, Does::Mute(7 * DAY)),
        Step::new(3, Does::KickThenMute { kick: Some(HOUR), mute: None }),
        Step::new(5, Does::Kick(None)),
        Step::new(6, Does::Ban),
    ];
    let text = steps_text(&steps);
    assert_eq!(text, "mute 1d, mute 7d, kick 1h + mute perm, 5: kick, ban");
    assert_eq!(steps_from_text(&text), Ok(Some(steps)));
    assert_eq!(steps_from_text("report"), Ok(None));
    assert_eq!(steps_from_text(""), Ok(None));
    assert_eq!(steps_text(&[]), "report");
    assert_eq!(steps_from_text("mute for good; kick then mute 1d"), Ok(Some(vec![Step::new(1, Does::MuteForGood), Step::new(2, Does::KickThenMute { kick: None, mute: Some(DAY) })])));
    assert_eq!(steps_from_text("mute").unwrap_err(), "in \"mute\": a mute needs a time (mute 1d), or for good (mute perm)");
    assert_eq!(steps_from_text("kick perm").unwrap_err(), "in \"kick perm\": a kick for good is a ban: write ban");
    assert_eq!(steps_from_text("2: ban, 1: mute 1d").unwrap_err(), "\"1: mute 1d\" is from strike 1, which isn't after the step before it (strike 2)");
    assert!(steps_from_text("hug").unwrap_err().starts_with("\"hug\" isn't a step"));
    assert!(steps_from_text("mute 0m").unwrap_err().contains("lasts no time"));
}

#[test]
fn a_rule_and_a_rank_are_written_whole_or_not_at_all() {
    // The audit of 7 December 2026, A17: each statement was its own, so a kill between them (here a step refused as a
    // kill would stop it) left the rule with no steps, out of force, or a rank without its admin row
    let db = db::Db::open_in_memory().unwrap();
    let book = Book::new(db.conn());
    let rule = WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Mute(60)), Step::new(2, Does::Ban)]);
    book.save_rule(&rule).unwrap();
    db.conn().execute_batch("CREATE TEMP TRIGGER cut BEFORE INSERT ON word_rule_steps WHEN NEW.step = 2 BEGIN SELECT RAISE(ABORT, 'cut off'); END;").unwrap();
    let changed = WordRule::new(1, "slurs2").with_words(["badword"]).with_steps([Step::new(1, Does::Kick(None)), Step::new(2, Does::Ban)]);
    assert!(book.save_rule(&changed).is_err());
    let count = |sql: &str| -> i64 { db.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM word_rule_steps WHERE rule = 1"), 2, "the steps it had");
    assert_eq!(count("SELECT count(*) FROM word_rules WHERE name = 'slurs'"), 1, "its row as it was");
    let (live, _) = book.rules().unwrap();
    assert_eq!(live[0].steps, rule.steps);
    // A rank and its admin row, the same
    let key = book.player_key(&"a".repeat(64), "Alice", 0).unwrap();
    db.conn().execute_batch("CREATE TEMP TRIGGER no_admin BEFORE INSERT ON standing WHEN NEW.kind = 'admin' BEGIN SELECT RAISE(ABORT, 'cut off'); END;").unwrap();
    assert!(book.set_rank(key, Rank::Admin, "Host", 0).is_err());
    assert_eq!(book.rank_of(key).unwrap(), Rank::Player, "no admin without their admin row");
    // And nothing is left open: the next write is kept
    db.conn().execute_batch("DROP TRIGGER no_admin").unwrap();
    book.set_rank(key, Rank::Admin, "Host", 0).unwrap();
    assert_eq!(book.rank_of(key).unwrap(), Rank::Admin);
    assert!(db.conn().is_autocommit(), "no savepoint left open");
}
