//! Times as typed and as said: a time of 0 refused, "never" a reason and never a time
//! (`test_kicks_with_a_time.py::test_a_kick_whose_reason_starts_with_never_is_a_kick_and_no_time_is_refused`).

use vergil::time::*;

#[test]
fn a_time_is_digits_and_a_unit() {
    assert_eq!(parse_time("30m"), Ok(1_800));
    assert_eq!(parse_time("7D"), Ok(7 * DAY));
    assert_eq!(parse_time("2w"), Ok(2 * WEEK));
    assert_eq!(parse_time("45s"), Ok(45));
    for text in ["1 hour", "soon", "m", "30", "-5m", "\u{b2}m", "1.5h", ""] {
        assert_eq!(parse_time(text), Err(TimeError::NotATime(text.to_owned())), "{text:?}");
    }
    assert!(matches!(parse_time("99999999999999999999w"), Err(TimeError::TooLong(_))));
    // The audit of 7 December 2026, A13: every end is now plus a time, so a time near what an i64 holds overflowed it.
    // 100 years at most
    assert_eq!(parse_time("36500d"), Ok(LONGEST));
    for text in ["36501d", "9223372036854775000s"] {
        assert_eq!(parse_time(text), Err(TimeError::TooLong(text.to_owned())), "{text}");
    }
    assert!(TimeError::TooLong("36501d".into()).to_string().contains("100 years at most"));
    assert!(TimeError::NotATime("1x".into()).to_string().contains("'1x' isn't a time"));
}

/// Audit 2026-11, 5.7: `!kick Bravo 0m` was sent as `ban <id> 0m`, which the server may read as no end.
#[test]
fn a_time_of_0_is_refused() {
    for text in ["0m", "0s", "00h"] {
        assert_eq!(parse_time(text), Err(TimeError::NoTime(text.to_owned())));
    }
    assert_eq!(TimeError::NoTime("0m".into()).to_string(), "0m lasts no time: give a time like 30m, or none.");
    let words = ["0m", "spam"];
    assert_eq!(time_first(&words), Err(TimeError::NoTime("0m".into())));
}

/// Audit 2026-11, 5.6: `!kick Bravo never camp the spawn` banned for good, ranks and all. "never" starts the reason.
#[test]
fn never_in_a_reason_isnt_a_time() {
    let words = ["never", "camp", "the", "spawn"];
    assert_eq!(time_first(&words), Ok((Given::Nothing, &words[..])));
    let words = ["30m", "being", "rude"];
    assert_eq!(time_first(&words), Ok((Given::For(1_800), &words[1..])));
    for word in ["perm", "Permanent", "FOREVER"] {
        let words = [word, "cheating"];
        assert_eq!(time_first(&words), Ok((Given::ForGood, &words[1..])), "{word}");
    }
    let none: [&str; 0] = [];
    assert_eq!(time_first(&none), Ok((Given::Nothing, &none[..])));
}

#[test]
fn a_time_is_said_in_its_largest_whole_unit_never_weeks() {
    assert_eq!(describe_time(HOUR), "1 hour");
    assert_eq!(describe_time(7 * DAY), "7 days"); // as the hosts' lists write it, never "1 week"
    assert_eq!(describe_time(90 * MINUTE), "90 minutes");
    assert_eq!(describe_time(36 * HOUR), "36 hours");
    assert_eq!(describe_time(45), "45 seconds");
    assert_eq!(describe_time(1), "1 second");
    assert_eq!((short_time(DAY), short_time(90 * MINUTE), short_time(2 * WEEK)), ("1d".to_owned(), "90m".to_owned(), "14d".to_owned()));
}
