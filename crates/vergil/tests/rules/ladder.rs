//! The strike ladder, from the Python version's word list lines as the exporter turns them into steps
//! (`test_automod.py`, "The word list"; `test_files_screens.py`; `test_a_working_day.py`).

use vergil::*;

use crate::harness::*;
use crate::legacy;

/// Python's `ladder(rule)` (the described one, `described` in its tests).
fn described(line: &str) -> Vec<String> {
    rule(line).ladder()
}

fn strike_text(line: &str, number: u32) -> String {
    rule(line).strike_text(number)
}

fn step(line: &str, previous: u32) -> Option<Does> {
    rule(line).step_for(previous)
}

#[test]
fn kicks_with_cascading_times_then_a_ban() {
    let r = rule("badword, otherword | | 1h, 1d, 7d | 3 | slurs");
    assert_eq!((r.words.clone(), r.name.as_str()), (vec!["badword".to_owned(), "otherword".to_owned()], "slurs"));
    let steps: Vec<Option<Does>> = (0..6).map(|n| r.step_for(n)).collect();
    let kick = |t| Some(Does::Kick(Some(t)));
    assert_eq!(steps, [kick(HOUR), kick(DAY), kick(7 * DAY), Some(Does::Ban), Some(Does::Ban), Some(Does::Ban)]);
    let said: Vec<String> = steps[..4].iter().map(|s| s.unwrap().describe()).collect();
    assert_eq!(said, ["kicked for 1 hour", "kicked for 1 day", "kicked for 7 days", "banned for good"]);
    assert_eq!((r.strike_text(2), r.strike_text(4)), ("strike 2 of 3".to_owned(), "strike 4".to_owned()));
}

#[test]
fn the_hosts_examples() {
    // Banned the first time.
    assert_eq!(ladder("bad_word | | | 0 | slurs", 3), ["ban", "ban", "ban"]);
    // Muted the first time, for a day, then 3 days, then a week each time after; never kicked, never banned.
    let r = rule("bad_word | 1d, 3d, 7d | | | transphobia");
    assert_eq!(ladder("bad_word | 1d, 3d, 7d | | | transphobia", 6), ["mute 1d", "mute 3d", "mute 7d", "mute 7d", "mute 7d", "mute 7d"]);
    assert_eq!(r.step_for(0).unwrap().describe(), "muted for 1 day");
    assert!(!r.steps.iter().any(|s| s.does == Does::Ban) && r.strike_text(5) == "strike 5");
    // The layout of 27 October, mutes before kicks: muted 4, 5 and 6 days; out 1, 2 and 3 days; then out 3 days
    // and muted for good each time; banned on the 11th.
    assert_eq!(
        described("word | 4d, 5d, 6d, 6 | 3, 1d, 2d, 3d | 10 | hate"),
        [
            "1st: muted for 4 days", "2nd: muted for 5 days", "3rd: muted for 6 days", "4th: kicked for 1 day",
            "5th: kicked for 2 days", "6th: kicked for 3 days", "7th to 10th: kicked for 3 days, then muted for good",
            "11th: banned for good",
        ]
    );
}

#[test]
fn mutes_then_kicks_then_the_ban() {
    assert_eq!(ladder("w | 1d, 7d | 2, 1h | 3 | x", 6), ["mute 1d", "mute 7d", "kick 1h", "ban", "ban", "ban"]);
    assert_eq!(ladder("w | 1d | 2", 4), ["mute 1d", "mute 1d", "kick", "kick"]); // no kick times: the server's kick
    assert_eq!(ladder("w | 1d | 1h", 3), ["mute 1d", "kick 1h", "kick 1h"]); // no number: once every mute time is used
    assert_eq!(ladder("w | 1d, perm", 3), ["mute 1d", "mute perm", "mute perm"]); // never kicked: the last repeats
    assert_eq!(step("w | perm", 0).unwrap().describe(), "muted for good");
    assert_eq!(ladder("w | 1d, perm | | 4", 5), ["mute 1d", "mute perm", "mute perm", "mute perm", "ban"]);
    assert_eq!(ladder("w | 1d, perm | 2, 1h", 4), ["mute 1d", "mute perm", "kick 1h", "kick 1h"]); // muted for good stays
}

#[test]
fn a_number_last_in_the_mutes_is_the_strikes_before_muted_for_good() {
    // The example in the new order: muted 1 day, 3 days, 7 days; kicked from the 6th; kicked and muted for
    // good from the 9th; never banned.
    let line = "w | 1d, 3d, 7d, 8 | 5 | | mean";
    assert_eq!(
        ladder(line, 10),
        ["mute 1d", "mute 3d", "mute 7d", "mute 7d", "mute 7d", "kick", "kick", "kick", "kick + mute perm", "kick + mute perm"]
    );
    assert_eq!(step(line, 500), Some(Does::KickThenMute { kick: None, mute: None }));
    assert_eq!(step(line, 8).unwrap().describe(), "kicked, then muted for good");
    assert_eq!(
        described(line),
        ["1st: muted for 1 day", "2nd: muted for 3 days", "3rd to 5th: muted for 7 days", "6th to 8th: kicked", "9th and after: kicked, then muted for good"]
    );
    // Counted toward it, as the ban is.
    assert_eq!((strike_text(line, 8), strike_text(line, 9)), ("strike 8 of 8".to_owned(), "strike 9".to_owned()));
    // Never kicked: muted for good is the last step.
    assert_eq!(described("w | 1d, 7d, 5 | | | x"), ["1st: muted for 1 day", "2nd to 5th: muted for 7 days", "6th and after: muted for good"]);
    // Without it the last time repeats, as it always has.
    assert_eq!(ladder("w | 1d, 3d, 7d", 10)[8..], ["mute 7d", "mute 7d"]);
    assert_eq!(strike_text("w | 1d", 1), "strike 1");
    // Kick times, and a ban after it.
    assert_eq!(ladder("w | 1d, 2 | 1, 1h, 1d | 4 | x", 6), ["mute 1d", "kick 1h", "kick 1d + mute perm", "kick 1d + mute perm", "ban", "ban"]);
    assert_eq!(strike_text("w | 1d, 2 | 1, 1h | 4 | x", 4), "strike 4 of 4"); // the ban's count wins
}

/// The examples of 6 November: the kicks' first number is how many strikes come before them, and the ban may
/// come at or before muted for good, which it then beats.
#[test]
fn the_hosts_lines_how_many_strikes_before_the_kicks_and_the_ban_before_muted_for_good() {
    assert_eq!(
        described("theword, otherword | 1d, 3d, 7d, 30d, 180d, 5 | 5, 1d, 3d, 5d | 8 | badwords"),
        [
            "1st: muted for 1 day", "2nd: muted for 3 days", "3rd: muted for 7 days", "4th: muted for 30 days",
            "5th: muted for 180 days", "6th: kicked for 1 day, then muted for good",
            "7th: kicked for 3 days, then muted for good", "8th: kicked for 5 days, then muted for good",
            "9th: banned for good",
        ]
    );
    // Muted twice; the 3rd strike kicks for a day, and once they're back they're muted 7 days; the 6th bans.
    let sooner = "theword, otherword | 1d, 3d, 7d, 30d, 180d, 5 | 2, 1d, 3d, 5d | 5 | badwords";
    assert_eq!(
        described(sooner),
        [
            "1st: muted for 1 day", "2nd: muted for 3 days", "3rd: kicked for 1 day, then muted for 7 days",
            "4th: kicked for 3 days, then muted for 30 days", "5th: kicked for 5 days, then muted for 180 days",
            "6th: banned for good",
        ]
    );
    assert_eq!(strike_text(sooner, 5), "strike 5 of 5");
    assert_eq!(ladder("w | 1d, 3 | | 3", 5), ["mute 1d", "mute 1d", "mute 1d", "ban", "ban"]); // the ban, never for good
    assert_eq!(ladder("w | 1d, 9 | | 3", 4), ["mute 1d", "mute 1d", "mute 1d", "ban"]);
    assert_eq!(strike_text("w | 1d, 3 | | 3", 3), "strike 3 of 3"); // counted toward the ban, which comes first
}

#[test]
fn a_0_in_the_kicks_alone_is_a_plain_kick_forever() {
    let r = rule("kickword | | 0");
    assert!((0..50).all(|n| r.step_for(n) == Some(Does::Kick(None))));
    assert_eq!(r.step_for(0).unwrap().describe(), "kicked");
    assert_eq!((r.steps.len(), r.report_only), (1, false));
    assert_eq!(ladder("w | | | 2 | x", 3), ["kick", "kick", "ban"]); // kicks up to a ban, as ever
}

/// The design of 2 November: a line with nothing in it has nothing for Vergil to do in game. Each time, a
/// ticket for the staff, who decide: how a word's said matters more than the word.
#[test]
fn a_line_with_nothing_in_it_only_reports() {
    for line in ["theword | | | | badwords", "theword", "theword |", "theword | | |", "| | | | voice"] {
        let r = rule(line);
        assert!(r.report_only && r.steps.is_empty(), "{line}");
        assert!((0..20).all(|n| r.next(n) == Next::Report), "{line}");
    }
    assert_eq!(described("theword | | | | badwords"), ["every time: a ticket for the staff, nothing in game"]);
    assert!(Next::Report.severity() < Does::Mute(10 * MINUTE).severity());
    // The 0.2 layout, as ever: its empty timers and chances kick.
    assert_eq!(ladder("w | | | oldname", 2), ["kick", "kick"]);
}

#[test]
fn the_0_2_layout_reads_as_it_always_did() {
    // words | timers | chances | name: four parts, the last a name.
    let line = legacy::parse("badword | 1h, 1d, 7d | 3 | slurs");
    assert!(line.old_layout && line.name == "slurs");
    assert_eq!(ladder("badword | 1h, 1d, 7d | 3 | slurs", 5), ["kick 1h", "kick 1d", "kick 7d", "ban", "ban"]);
    assert_eq!(ladder("troon | | | transphobia", 3), ["kick", "kick", "kick"]);
    assert_eq!(ladder("worstword | | 0 | threats", 1), ["ban"]);
    assert_eq!(ladder("w | 1h, 1d | 4 | x", 6), ["kick 1h", "kick 1d", "kick 1d", "kick 1d", "ban", "ban"]);
}

#[test]
fn other_shapes() {
    assert_eq!(ladder("w | | 10m, 1h", 3), ["kick 10m", "kick 1h", "kick 1h"]); // the last time repeats
    assert_eq!(ladder("w | 10m, 1h", 3), ["mute 10m", "mute 1h", "mute 1h"]);
    assert_eq!(ladder("w | | | 2", 3), ["kick", "kick", "ban"]);
}

#[test]
fn mute_times_past_the_start_of_the_kicks_kick_then_mute() {
    // Muted 1 day, 2 days… 15 days; from the 6th strike out a day first; kicked alone from the 16th; banned on the 21st.
    let times: Vec<String> = (1..16).map(|n| format!("{n}d")).collect();
    let line = format!("w | {} | 5, 1d | 20 | r", times.join(", "));
    let r = rule(&line);
    let steps: Vec<Does> = (0..22).map(|n| r.step_for(n).unwrap()).collect();
    assert_eq!(steps[4], Does::Mute(5 * DAY));
    assert_eq!(steps[5], Does::KickThenMute { kick: Some(DAY), mute: Some(6 * DAY) });
    assert_eq!(steps[14], Does::KickThenMute { kick: Some(DAY), mute: Some(15 * DAY) });
    assert!(steps[15] == Does::Kick(Some(DAY)) && steps[19] == Does::Kick(Some(DAY)));
    assert!(steps[20] == Does::Ban && steps[21] == Does::Ban);
    assert_eq!((steps[5].describe(), steps[5].to_string()), ("kicked for 1 day, then muted for 6 days".to_owned(), "kick 1d + mute 6d".to_owned()));
    let said = r.ladder();
    assert_eq!(said[4..6], ["5th: muted for 5 days", "6th: kicked for 1 day, then muted for 6 days"]);
    assert_eq!(said[said.len() - 2..], ["16th to 20th: kicked for 1 day", "21st: banned for good"]);
    // The last mute time repeats up to the kicks, never with them.
    assert_eq!(ladder("w | 1d | 2, 1h", 4), ["mute 1d", "mute 1d", "kick 1h", "kick 1h"]);
    assert_eq!(ladder("w | 1d, 3d | 1, 1h", 3), ["mute 1d", "kick 1h + mute 3d", "kick 1h"]);
    assert_eq!(ladder("w | 1d, perm | 0, 1h", 3), ["kick 1h + mute 1d", "kick 1h + mute perm", "kick 1h"]);
    assert_eq!(step("w | perm | 0, 1h", 0).unwrap().describe(), "kicked for 1 hour, then muted for good");
    // With the server's plain kick: kicked, the mute kept for when they're back.
    let plain = step("w | 1d, 3d | 1", 1).unwrap();
    assert_eq!(plain, Does::KickThenMute { kick: None, mute: Some(3 * DAY) });
    assert!(plain.removes() && !Does::Mute(3 * DAY).removes());
    assert_eq!((plain.to_string(), plain.describe()), ("kick + mute 3d".to_owned(), "kicked, then muted for 3 days".to_owned()));
}

#[test]
fn no_limit_on_the_counts() {
    let r = rule("w | 1d | 100 | 1000 | x");
    assert_eq!(r.strike_text(500), "strike 500 of 1000");
    assert_eq!((r.step_for(99), r.step_for(999), r.step_for(1000)), (Some(Does::Mute(DAY)), Some(Does::Kick(None)), Some(Does::Ban)));
    assert_eq!(r.ladder(), ["1st to 100th: muted for 1 day", "101st to 1000th: kicked", "1001st: banned for good"]);
    // Worked out, not counted: a ban after a billion kicks is two steps.
    let far = rule("w | | | 1000000000");
    assert_eq!(far.steps.len(), 2);
    assert_eq!(far.ladder().last().unwrap(), "1000000001st: banned for good");
}

#[test]
fn the_heavier_step_sorts_later() {
    // A mute, then a kick (a mute after it or not), then the ban: of two rules a line trips, the heavier step.
    let order = [
        Does::Mute(HOUR),
        Does::Mute(7 * DAY),
        Does::MuteForGood,
        Does::Kick(None),
        Does::KickThenMute { kick: None, mute: Some(DAY) },
        Does::Kick(Some(HOUR)),
        Does::KickThenMute { kick: Some(HOUR), mute: Some(HOUR) },
        Does::KickThenMute { kick: Some(HOUR), mute: Some(7 * DAY) },
        Does::Kick(Some(7 * DAY)),
        Does::Ban,
    ];
    let mut sorted = order;
    sorted.reverse();
    sorted.sort_by_key(Does::severity);
    assert_eq!(sorted, order);
}

/// 0m was always read as a time, so a list with one still loads (and the exporter brings it over), but nothing is
/// ever sent for it: a kick of 0m is the server's plain kick, a mute of 0m kicks (as the line does without mutes).
#[test]
fn a_time_of_0m_becomes_the_servers_plain_kick_never_a_time_of_0() {
    let r = rule("rude | 0m, 1h | 2, 0m");
    assert_eq!(r.step_for(0), Some(Does::Kick(None))); // never "mute … 0m"
    assert_eq!(r.step_for(1), Some(Does::Mute(HOUR)));
    assert_eq!(r.step_for(2), Some(Does::Kick(None))); // never "ban … 0m"
    assert!(r.problems().is_empty());
}

#[test]
fn the_ladder_says_strikes_that_do_the_same_as_one() {
    let r = rule("badword, -badwordy | 1d, 7d | 2, 1h | 3 | slurs");
    assert_eq!(r.ladder(), ["1st: muted for 1 day", "2nd: muted for 7 days", "3rd: kicked for 1 hour", "4th: banned for good"]);
    assert_eq!(described("w | 1d, 3d"), ["1st: muted for 1 day", "2nd and after: muted for 3 days"]);
    assert_eq!(described("w | | 0"), ["every time: kicked"]);
    assert_eq!(described("w"), ["every time: a ticket for the staff, nothing in game"]);
    assert_eq!(described("w | 1d | 2 | 9"), ["1st and 2nd: muted for 1 day", "3rd to 9th: kicked", "10th: banned for good"]);
    // Two rows in a row that do the same read as one.
    let doubled = WordRule::new(1, "x")
        .with_words(["w"])
        .with_steps([Step::new(1, Does::Mute(DAY)), Step::new(3, Does::Mute(DAY)), Step::new(5, Does::Ban)]);
    assert_eq!(doubled.ladder(), ["1st to 4th: muted for 1 day", "5th: banned for good"]);
    assert_eq!([ordinal(1), ordinal(2), ordinal(3), ordinal(11), ordinal(12), ordinal(13), ordinal(21), ordinal(112)], ["1st", "2nd", "3rd", "11th", "12th", "13th", "21st", "112th"]);
}

#[test]
fn a_ladder_with_no_words_for_voice() {
    let r = rule("| 1d, 7d | 2, 1h | 3 | voice");
    assert!(r.name == "voice" && r.words.is_empty() && r.problems().is_empty());
}

/// Each line's steps, as the exporter makes them, give the strike Python's own `step_for` gave, for every strike.
#[test]
fn converting_a_line_keeps_every_strikes_step() {
    let times: Vec<String> = (1..16).map(|n| format!("{n}d")).collect();
    let long = format!("w | {} | 5, 1d | 20 | r", times.join(", "));
    for line in [
        "badword, otherword | | 1h, 1d, 7d | 3 | slurs", "bad_word | | | 0 | slurs", "bad_word | 1d, 3d, 7d | | | x",
        "word | 4d, 5d, 6d, 6 | 3, 1d, 2d, 3d | 10 | hate", "w | 1d, 7d | 2, 1h | 3 | x", "w | 1d | 2", "w | 1d | 1h",
        "w | 1d, perm", "w | perm", "w | 1d, perm | | 4", "w | 1d, perm | 2, 1h", "w | 1d, 3d, 7d, 8 | 5 | | mean",
        "w | 1d, 7d, 5 | | | x", "w | 1d, 2 | 1, 1h, 1d | 4 | x", "w | 1d, 3 | | 3", "w | 1d, 9 | | 3", "kickword | | 0",
        "w | | | 2 | x", "theword", "| | | | voice", "badword | 1h, 1d, 7d | 3 | slurs", "troon | | | transphobia",
        "worstword | | 0 | threats", "w | 1h, 1d | 4 | x", "w | | 10m, 1h", "w | 10m, 1h", "w | 1d | 2, 1h",
        "w | 1d, 3d | 1, 1h", "w | 1d, perm | 0, 1h", "w | perm | 0, 1h", "w | 1d, 3d | 1", "w | 1d | 100 | 1000 | x",
        "rude | 0m, 1h | 2, 0m", "theword, otherword | 1d, 3d, 7d, 30d, 180d, 5 | 2, 1d, 3d, 5d | 5 | badwords", &long,
    ] {
        let parsed = legacy::parse(line);
        let converted = parsed.rule(1);
        let ours: Vec<Option<Does>> = (0..1100).map(|n| converted.step_for(n)).collect();
        assert_eq!(ours, legacy::python_steps(&parsed, 1100), "{line}");
    }
}
