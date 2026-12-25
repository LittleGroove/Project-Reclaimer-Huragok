//! The server's version: read the way it's said, and what it changes about reading its lines (only ever less).

use serverlog::*;

use crate::harness::*;

#[test]
fn a_version_is_read_the_way_servers_and_releases_say_it() {
    assert_eq!(Version::parse("0.10.9"), Some(Version::new(0, 10, 9)));
    assert_eq!(Version::parse("v0.9.21"), Some(Version::new(0, 9, 21)));
    assert_eq!(Version::parse(" 0.10.0-beta.1 "), Some(Version::new(0, 10, 0)));
    assert_eq!(Version::parse("0.10.12+build.7"), Some(Version::new(0, 10, 12)));
    assert_eq!(Version::parse("0.9"), Some(Version::new(0, 9, 0)));
    for odd in ["", "0", "x.y.z", "0.10.9.1", "0..1", "1.-2.3"] {
        assert_eq!(Version::parse(odd), None, "{odd}");
    }
    assert!(Version::new(0, 9, 23) < Version::new(0, 10, 0) && Version::new(0, 10, 0) < Version::new(0, 10, 10));
    assert!(!Version::new(0, 9, 23).tags_its_lines() && Version::new(0, 10, 0).tags_its_lines());
    assert_eq!(Version::new(0, 10, 9).to_string(), "0.10.9");
}

#[test]
fn a_server_known_to_run_010_never_reads_09s_name_first_lines() {
    // 0.10 says joins, connects and votes its own way (0.10.12's program has none of 0.9's words for them): one
    // there, tagged or not, is someone's words.
    let connect = format!("Zed connected from 203.0.113.9 (player ID {}, ping 5 ms).", id_of('9'));
    let joined = "Community roster: Zed joined the server";
    let vote = "Alice could not call a vote: Bravo can't be vote-kicked on this server.";
    let mods = "Alpha: this server's games use mods it does not share (Canyon).";
    for line in [connect.as_str(), joined, vote, mods] {
        assert_eq!(log_on("0.10.0", line), None, "{line}");
        assert!(log_on("0.9.21", line).is_some(), "{line}");
    }
    // Its own lines, and 0.9's words it still writes, are read as ever
    assert!(matches!(log_on("0.10.9", "[online] taking joins"), Some(LogEvent::Online { .. })));
    assert!(matches!(log_on("0.10.9", "[server] playlist selected: Race on Road Course"), Some(LogEvent::BallotPicked { .. })));
    assert!(matches!(
        log_on("0.10.10", r"Skipped content file C:\x\a.bin: Expected an MCC BLF variant file"),
        Some(LogEvent::ModProblem(_))
    ));
}

#[test]
fn an_unknown_version_reads_everything_the_python_version_read() {
    let connect = format!("Zed connected from 203.0.113.9 (player ID {}, ping 5 ms).", id_of('9'));
    assert!(matches!(log(&connect), Some(LogEvent::Connected { .. })));
    assert!(matches!(log("[online] taking joins"), Some(LogEvent::Online { .. })));
    // And a 0.9 server's tagged line still reads as 0.10's: 0.9 writes none, but a server that updated itself to 0.10
    // says its first lines before its console tells the new version
    assert!(matches!(log_on("0.9.23", "[online] taking joins"), Some(LogEvent::Online { .. })));
    assert!(matches!(log_on("0.9.23", "[stats] reporting to http://127.0.0.1:45736 as abc="), Some(LogEvent::StatsReporting { .. })));
}
