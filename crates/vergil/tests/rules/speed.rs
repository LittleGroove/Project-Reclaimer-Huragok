//! Long lines stay fast (`test_long_lines_stay_fast`), and so do lines made to be slow: the time a line takes has a
//! bound however it's written, because a line is cut to 600 characters and runs to two, and `regex` runs in linear
//! time. The bounds are the Python test's half second, on an unoptimised build.

use std::time::{Duration, Instant};

use vergil::*;

use crate::harness::*;

const BOUND: Duration = Duration::from_millis(500);

fn timed(matcher: &Matcher, line: &str) -> Duration {
    let started = Instant::now();
    matcher.find(line);
    started.elapsed()
}

#[test]
fn long_lines_stay_fast() {
    let matcher = chat("*badword*, *abbcd*");
    let line = format!("{}{}{}", "b".repeat(5000), "a".repeat(5000), " .".repeat(2000));
    assert!(timed(&matcher, &line) < BOUND);
}

#[test]
fn lines_made_to_be_slow_stay_fast() {
    let typical = "ass, tit, cum, fag, gay, kys, rape, hoe, sex, nazi, retard, spic, cunt, dick, cock, slut, shit, \
                   piss, homo, dyke, twat, boobs, slag, kill yourself, il, li, lil, 88, 1488, *bad*, badword*, -badminton";
    let chat = chat(typical);
    let names = Matcher::names(&RuleSet::load([words(typical)]), NameMatch::Words);
    let lines = [
        "xass".repeat(300),                 // a start that fails at every turn
        "as".repeat(400),                   // a word that almost starts everywhere
        "a s ".repeat(300),
        ".-.-".repeat(300),                 // separators and nothing else
        "1|!|".repeat(300),                 // stand-ins of i and l, every way to read them
        "a1".repeat(400),                   // letters and digits glued
        "k i l l y o u r s e l".repeat(60), // a phrase that never finishes
        "\u{436}1".repeat(400),             // letters and digits of other scripts
        "\u{200b}a".repeat(600),            // invisible characters between every letter
        "4$".repeat(400),
        "badminton ".repeat(80),            // an exception's matches, found again and again
    ];
    for line in &lines {
        assert!(timed(&chat, line) < BOUND, "chat: {:?}…", line.chars().take(12).collect::<String>());
        assert!(timed(&names, line) < BOUND, "names: {:?}…", line.chars().take(12).collect::<String>());
    }
    let camel: String = "AbCd".repeat(300);
    assert!(timed(&names, &camel) < BOUND);
}

#[test]
fn a_long_list_compiles_quickly_and_a_long_word_still_compiles() {
    let list: Vec<String> = (0..300).map(|n| format!("word{n}x")).collect();
    let started = Instant::now();
    let matcher = chat(&list.join(", "));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(matcher.find("you word299x").len(), 1);
    // A word hundreds of letters long compiles, and catches itself.
    let long = "ab".repeat(150);
    assert_eq!(chat(&long).find(&format!("x {long} x")).len(), 1);
}
