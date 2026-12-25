//! The guard over the server.log and output readers (D31, `design/surface-guards.md`): a line of a kind they read,
//! in words they don't know, is passed over and said, never guessed at; every line 0.10.12 and 0.10.15 wrote is known.

use std::path::Path;

use serverlog::*;

use crate::harness::*;

fn golden_0_10_12() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/reclaimer-0.10.12.log");
    std::fs::read_to_string(path).expect("the golden log")
}

#[test]
fn every_line_0_10_12_wrote_is_one_it_knows_or_one_it_never_reads() {
    let version = Version::parse("0.10.12");
    let mut read = 0;
    for line in golden_0_10_12().lines() {
        match parse_log_line(line, version) {
            Some(_) => read += 1,
            None => assert_eq!(unread_log_line(line), None, "{line}"),
        }
    }
    assert!(read >= 40, "its joins, leaves, visits, sign-ins and commands read ({read})");
    let mut reader = LogReader::server_log(Path::new("nowhere"));
    reader.set_version(version);
    for line in golden_0_10_12().lines() {
        reader.read(line);
    }
    assert_eq!(reader.take_unexpected(), vec![]);
}

fn golden(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    std::fs::read_to_string(path).expect("a golden log")
}

#[test]
fn every_line_0_10_15_wrote_is_one_it_knows_or_one_it_never_reads() {
    // 23 December 2026: a hidden 0.10.15 server of its own (Linux, 127.0.0.1 only), every kind of line its server.log
    // wrote through a headless player's join, the console's commands, a kick, a ban refused, combat bots and a
    // five-game ballot, each shape once (the names, IDs, keys, addresses and paths made up; no line of this computer's
    // hardware)
    let version = Version::parse("0.10.15");
    let text = golden("reclaimer-0.10.15.log");
    let mut read = Vec::new();
    for line in text.lines() {
        match parse_log_line(line, version) {
            Some(parsed) => read.push(parsed.event),
            None => assert_eq!(unread_log_line(line), None, "{line}"),
        }
    }
    assert!(read.len() >= 30, "its joins, leaves, refusals, sign-ins, commands and ballots read ({})", read.len());
    let mut reader = LogReader::server_log(Path::new("nowhere"));
    reader.set_version(version);
    for line in text.lines() {
        reader.read(line);
    }
    assert_eq!(reader.take_unexpected(), vec![]);
    // A leave says what the player was doing as they went (0.10.13 on): the reason is still the kick's
    let left = log_on("0.10.15", "[server] player #1 (Nate Hill) left: kicked: night kick; was on foot");
    assert!(matches!(&left, Some(LogEvent::Left { number: 1, name, .. }) if name == "Nate Hill"), "{left:?}");
}

#[test]
fn the_consoles_own_lines_of_0_10_15_are_known() {
    // The same server's output (`dedicated run`), as the 0.10.12 one's: each server's own lines after its name
    let text = golden("reclaimer-0.10.15-console.log");
    let mut started = 0;
    for line in text.lines() {
        match console(line) {
            Some(ConsoleEvent::Started { .. }) => started += 1,
            Some(_) => {}
            None => assert_eq!(unread_output_line(line), None, "{line}"),
        }
    }
    assert_eq!(started, 2, "both runs' start lines read");
    assert!(console("[server] every server is stopped").is_some());
}

#[test]
fn every_line_of_0_10_12s_crash_report_is_one_it_knows_or_one_it_never_reads() {
    // Decided 4 December 2026: the [runtime] block 0.10.12 wrote as its game crashed (provoked on a test
    // server of its own: a thread started at an unmapped address), as it was written
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/reclaimer-0.10.12-crash.log");
    let block = std::fs::read_to_string(path).expect("the crash's golden log");
    let mut faults = Vec::new();
    for line in block.lines() {
        match parse_log_line(line, Version::parse("0.10.12")) {
            Some(Parsed { event: LogEvent::Fault(fault), .. }) => faults.push(fault),
            Some(other) => panic!("{line}: {other:?}"),
            None => assert_eq!(unread_log_line(line), None, "{line}"),
        }
    }
    assert_eq!(
        faults,
        [Fault::Exception { code: "0xc0000005".into(), at: "0x10".into(), info: vec!["0x8".into(), "0x10".into()], again: false }, Fault::OutsideGameCode]
    );
}

#[test]
fn a_line_of_a_kind_it_reads_in_words_it_doesnt_know_is_said_never_guessed_at() {
    let changed = [
        (format!("[server] player #4 arrived: {KEY} from 192.0.2.7:50000"), "a [server] line starting \"player #\" in words it doesn't know"),
        ("[server] playlist lobby voting opened for 20 s".to_string(), "a [server] line starting \"playlist lobby voting opened\" in words it doesn't know"),
        ("[online] connected to 0x1234abcd5678ef90 via 192.0.2.7:50000 (relay)".to_string(), "a [online] line starting \"connected to \" in words it doesn't know"),
        ("[stats] reporting to nowhere".to_string(), "a [stats] line starting \"reporting to \" in words it doesn't know"),
        ("[rcon] 192.0.2.7:50000 logged in with a key".to_string(), "a [rcon] line of a kind it reads, in words it doesn't know"),
        ("[looks] 0x1234abcd5678ef90 player 0 proved their identity as Bravo".to_string(), "a [looks] line of a kind it reads, in words it doesn't know"),
        (r"[maps] the map construct opens from D:\x\construct.map".to_string(), "a [maps] line of a kind it reads, in words it doesn't know"),
        ("[runtime] exception 0xc0000005 (an access violation) at 0x10".to_string(), "a [runtime] line starting \"exception \" in words it doesn't know"),
        ("[runtime] the fault at 0x10 is in the engine's own code".to_string(), "a [runtime] line starting \"the fault at \" in words it doesn't know"),
    ];
    for (line, said) in &changed {
        assert_eq!(log_on("0.10.12", line), None, "passed over: {line}");
        assert_eq!(unread_log_line(line), Some(Unexpected::shape(*said)), "{line}");
    }
    // Lines of kinds it never reads, new or old, are no news
    for line in [
        "[c27] a fix of the next release",
        "[capture] frame 1 at 60 fps",
        "[looks] 0x12 player 0: unproven",
        r"[maps] custom map 847986916 listed: halo3\maps\halo2_foundation, from its virtual file",
        "[maps] reclaimer_sources: opens once the engine's own shared files are open",
        "no tag at all",
        "[x",
        "",
    ] {
        assert_eq!(unread_log_line(line), None, "{line}");
    }
    // The reader keeps each once, a few at most, until taken
    let mut reader = LogReader::server_log(Path::new("nowhere"));
    for _ in 0..3 {
        for (line, _) in &changed {
            assert_eq!(reader.read(line), None);
        }
    }
    let taken = reader.take_unexpected();
    assert_eq!(taken.len(), changed.len());
    assert!(reader.take_unexpected().is_empty());
}

#[test]
fn the_consoles_own_lines_of_0_10_12_are_known_and_a_changed_one_is_said() {
    for line in [
        "[server] \"Verify\" on port 46188: Slayer on Guardian (pid 67028)",
        "[reload] Configuration reloaded: nothing changed.",
    ] {
        assert!(console(line).is_some(), "{line}");
    }
    for line in ["[server] \"Verify\": UDP 46188, 1 game(s), up to 16 players", "[reload] checking the configuration (asked by Probe)", "[odst] Halo 3: ODST installed"] {
        assert_eq!(console(line), None);
        assert_eq!(unread_output_line(line), None, "never read: no news ({line})");
    }
    let changed = "[server] \"Verify\" on port 46188 plays Slayer on Guardian as process 67028";
    assert_eq!(console(changed), None);
    assert_eq!(
        unread_output_line(changed),
        Some(Unexpected::shape("a console line starting \"[server] \"…\" on port\" in words it doesn't know"))
    );
    // A crash's line in other words is said too (it was passed over without a word until 4 December 2026)
    let crashed = "[server] \"Verify\" stopped after 757 s, it crashed: starting again in 1 s";
    assert_eq!(console(crashed), None);
    assert_eq!(
        unread_output_line(crashed),
        Some(Unexpected::shape("a console line starting \"[server] \"…\" stopped after\" in words it doesn't know"))
    );
}

#[test]
fn each_reader_says_the_versions_it_was_verified_against() {
    for reader in [&LOG_READER, &OUTPUT_READER] {
        assert_eq!(reader.newest(), Version::new(0, 10, 15), "{}", reader.id);
        assert!(reader.covers(Version::new(0, 10, 13)) && !reader.covers(Version::new(0, 10, 16)));
    }
    assert_eq!((LOG_READER.id, OUTPUT_READER.id), ("server.log", "output"));
}
