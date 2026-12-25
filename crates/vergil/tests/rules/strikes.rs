//! Which strikes still count (forgotten, pardoned, dry run apart), what the next one does and says, and which rule a
//! line that caught several is struck on.

use vergil::*;

use crate::harness::*;

const NOW: i64 = 1_800_000_000;

fn strike(rule: RuleId, ago: i64) -> StrikeRow {
    StrikeRow { rule, time: NOW - ago, dry_run: false, pardoned: false }
}

/// Python's `test_forget_after_days_starts_the_ladder_again`: with forget_after_days = 1, a strike two days ago is
/// forgotten (the first step again), one an hour ago still counts (the second).
#[test]
fn forget_after_days_starts_the_ladder_again() {
    let slurs = rule("badword | | 1h, 1d, 7d | 3 | slurs");
    let forget = Forget::after_days(1);
    let bravo = [strike(1, 2 * DAY as i64)];
    let alice = [strike(1, HOUR as i64)];
    assert_eq!(slurs.step_for(live_strikes(&bravo, 1, NOW, forget, false)), Some(Does::Kick(Some(HOUR))));
    assert_eq!(slurs.step_for(live_strikes(&alice, 1, NOW, forget, false)), Some(Does::Kick(Some(DAY))));
    // Exactly a day old still counts; 0 days is never.
    assert_eq!(live_strikes(&[strike(1, DAY as i64)], 1, NOW, forget, false), 1);
    assert_eq!(Forget::after_days(0), Forget::Never);
    assert_eq!(live_strikes(&bravo, 1, NOW, Forget::Never, false), 1);
}

#[test]
fn only_live_strikes_on_the_rule_count_and_a_dry_runs_count_apart() {
    let rows = [
        strike(1, 10),
        strike(1, 20),
        StrikeRow { pardoned: true, ..strike(1, 30) },
        StrikeRow { dry_run: true, ..strike(1, 40) },
        strike(2, 50),
    ];
    assert_eq!(live_strikes(&rows, 1, NOW, Forget::Never, false), 2);
    assert_eq!(live_strikes(&rows, 1, NOW, Forget::Never, true), 1); // a dry run's strikes, counted apart
    assert_eq!(live_strikes(&rows, 2, NOW, Forget::Never, false), 1);
    assert_eq!(live_strikes(&rows, 3, NOW, Forget::Never, false), 0);
}

/// What a strike tells the player (the Python version's strike message): which strike of how many, what's done, and
/// what the next would do, nothing after a ban.
#[test]
fn the_next_strike_says_its_number_what_it_does_and_what_comes_after() {
    let slurs = rule("badword | | 1h, 1d, 7d | 3 | slurs");
    assert_eq!(slurs.next(0), Next::Strike { number: 1, does: Does::Kick(Some(HOUR)), then: Some(Does::Kick(Some(DAY))) });
    assert_eq!(slurs.strike_text(1), "strike 1 of 3");
    assert_eq!(slurs.next(3), Next::Strike { number: 4, does: Does::Ban, then: None });
    let rude = rule("rudeword | 1d, 3d | | | rude");
    let Next::Strike { does, then, .. } = rude.next(0) else { panic!() };
    assert_eq!((does.describe(), then.unwrap().describe()), ("muted for 1 day".to_owned(), "muted for 3 days".to_owned()));
    // !strikes: "rude: strike 3, next: muted for 3 days"
    assert_eq!((rude.strike_text(3), rude.next(3).describe()), ("strike 3".to_owned(), "muted for 3 days".to_owned()));
    assert_eq!(rule("askword | | | | ask").next(7), Next::Report);
}

#[test]
fn a_line_that_caught_several_rules_is_struck_on_the_heaviest_next_step() {
    let set = rules(&["badword | | 1h, 1d, 7d | 3 | slurs", "rudeword | 1d, 3d | | | rude", "askword | | | | ask"]);
    let hits = Matcher::chat(&set).find("askword rudeword badword");
    assert_eq!(hits.iter().map(|h| h.rule).collect::<Vec<_>>(), [1, 2, 3]);
    // A kick beats a mute, whatever the counts.
    let choice = choose(&set, &hits, |_| 0).unwrap();
    assert_eq!((choice.rule, choice.hit), (1, 0));
    // With slurs' strikes forgotten and rude's piled up, still slurs: a kick for an hour beats a mute for 3 days.
    assert_eq!(choose(&set, &hits, |rule| if rule == 2 { 9 } else { 0 }).unwrap().rule, 1);
    // A report only if every rule caught only reports (a report-only word never shields a strike).
    let ask = Matcher::chat(&set).find("askword");
    assert_eq!(choose(&set, &ask, |_| 0).unwrap().next, Next::Report);
    assert_eq!(choose(&set, &hits[1..], |_| 0).unwrap().rule, 2);
    // On a tie, the first rule caught.
    let twins = rules(&["badword | 1d | | | slurs", "badword | 1d | | | again"]);
    let both = Matcher::chat(&twins).find("badword");
    assert_eq!(choose(&twins, &both, |_| 0).unwrap().rule, 1);
    assert_eq!(choose(&twins, &[], |_| 0), None);
}
