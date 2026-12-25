//! The checkers' decisions, each from what's looked at.

use std::path::{Path, PathBuf};

use warnings::checks::{self, Releases};
use warnings::{About, Firewall, Look, Reload, VpnBlock, VpnList};

use crate::whole;

fn look() -> Look {
    Look {
        config: PathBuf::from("/servers/alpha/dedicated.toml"),
        has_console: true,
        game: "game".into(),
        content: "content".into(),
        bans: "bans.json".into(),
        ..Look::default()
    }
}

#[test]
fn a_folder_with_all_it_needs_finds_nothing() {
    assert!(checks::folder(&look()).is_empty());
}

#[test]
fn no_console_is_a_warning_about_its_file_and_variables_over_the_file_are_said_with_their_values() {
    // The Python version's test_no_console_is_a_warning_and_the_server_still_starts and
    // test_a_variable_wins_over_the_file_and_is_said_on_the_server
    let quiet = Look { has_console: false, overrides: vec!["RECLAIMER_DEDICATED_CONTENT = content2".into()], ..look() };
    let found = checks::folder(&quiet);
    assert_eq!(found.iter().map(|f| f.rule).collect::<Vec<_>>(), ["no-console", "environment"]);
    assert_eq!(found[0].about, About::File(quiet.config.clone()), "dismissed until its file changes");
    let environment = &found[1];
    assert!(environment.fields.iter().any(|(k, v)| *k == "overrides" && v == "RECLAIMER_DEDICATED_CONTENT = content2"));
    assert_eq!(environment.about, About::Fact("RECLAIMER_DEDICATED_CONTENT = content2".into()), "dismissed until the variables change");
    found.iter().for_each(whole);
}

#[test]
fn a_folder_copied_in_says_each_thing_it_lacks_and_how_to_put_it_right_by_hand() {
    // The Python version's test_a_server_copied_in_is_warned_about_and_its_folder_left_as_it_is
    let copied = Look {
        program_missing: Some(("project-reclaimer.exe".into(), "Download the dedicated server release.".into())),
        game_lacks_halo3: true,
        content: "../../../../elsewhere/content".into(),
        content_missing: true,
        bans: "../../bans.json".into(),
        bans_missing: true,
        steamcmd_missing: Some("C:\\steamcmd\\steamcmd.exe".into()),
        reach_without_variants: true,
        ..look()
    };
    let found = checks::folder(&copied);
    let rules: Vec<&str> = found.iter().map(|f| f.rule).collect();
    assert_eq!(
        rules,
        ["program-missing", "game-files-missing", "content-folder-missing", "ban-list-missing", "steamcmd-missing", "reach-variants-missing"]
    );
    found.iter().for_each(whole);
    let words = |rule: &str| {
        let finding = found.iter().find(|f| f.rule == rule).unwrap();
        warnings::catalogue::fill(warnings::rule_of(rule).unwrap().text, &finding.fields)
    };
    assert!(words("game-files-missing").contains("lacks Halo 3's files"));
    assert!(words("ban-list-missing").contains("../../bans.json"));
    assert!(words("content-folder-missing").contains("../../../../elsewhere/content"));
    assert!(found.iter().filter(|f| !matches!(f.rule, "program-missing")).all(|f| f.about == About::File(copied.config.clone())));
}

#[test]
fn the_crash_loop_starts_at_the_superintendents_count() {
    // The Python version's test_a_game_that_keeps_crashing_is_warned_about
    assert!(checks::crash_loop(2, 3).is_none());
    let finding = checks::crash_loop(4, 3).unwrap();
    assert_eq!(finding.rule, "crash-loop");
    assert!(warnings::catalogue::fill(warnings::rule_of("crash-loop").unwrap().text, &finding.fields).contains("crashed 4 times in a row"));
    assert_eq!(finding.about, About::Nothing, "dismissed until it's over");
}

#[test]
fn the_stats_relay_off_is_said_for_each_server() {
    // The Python version's test_with_the_relay_off_a_server_is_never_pointed_at_it (its warning)
    assert!(checks::stats_relay(true).is_none());
    assert_eq!(checks::stats_relay(false).unwrap().rule, "stats-relay-off");
}

#[test]
fn a_refused_reload_is_a_warning_until_one_goes_through_and_one_refused_for_a_rename_is_nothing() {
    // The Python version's test_a_retry_passes_and_a_refused_reload_lasts_until_one_goes_through and
    // test_a_reload_refused_for_a_rename_is_no_warning_and_a_start_ends_one (the start: the service's, in skips.rs)
    let config = Path::new("/servers/alpha/dedicated.toml");
    match checks::reload(false, "playlists/x.playlist.json: game 2: …", config) {
        Reload::Refused(finding) => {
            whole(&finding);
            assert_eq!(finding.about, About::File(config.to_path_buf()));
            assert!(finding.fields.iter().any(|(k, v)| *k == "why" && v == "playlists/x.playlist.json: game 2: …"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(checks::reload(true, "applied", config), Reload::Applied);
    let renamed = "Configuration not reloaded; the servers keep their settings. | RECLAIMER_DEDICATED_ONLY: \"Alpha\" names no [[server]]";
    assert_eq!(checks::reload(false, renamed, config), Reload::Nothing);
    match checks::reload(false, "  ", config) {
        Reload::Refused(finding) => assert!(finding.fields.iter().any(|(k, v)| *k == "why" && v == "no details")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_firewall_is_a_warning_only_when_its_on_and_nothing_lets_the_program_in() {
    let program = Path::new("C:\\servers\\alpha\\project-reclaimer.exe");
    let every = ""; // no bind_address: the program's own, `::`, every address
    assert!(checks::firewall(&Firewall::Windows { profiles_on: 0, rules: 0 }, program, every).is_none(), "off");
    assert!(checks::firewall(&Firewall::Windows { profiles_on: 3, rules: 1 }, program, every).is_none(), "a rule lets it in");
    assert!(checks::firewall(&Firewall::Mac { on: true, permitted: true }, program, every).is_none());
    assert!(checks::firewall(&Firewall::Unknown, program, every).is_none(), "can't tell: nothing said");
    let windows = checks::firewall(&Firewall::Windows { profiles_on: 2, rules: 0 }, program, every).unwrap();
    whole(&windows);
    let fix = warnings::catalogue::fill(warnings::rule_of("firewall-blocked").unwrap().fix, &windows.fields);
    assert!(fix.contains("New-NetFirewallRule") && fix.contains(&program.display().to_string()), "{fix}");
    let mac = checks::firewall(&Firewall::Mac { on: true, permitted: false }, Path::new("/srv/alpha/project-reclaimer"), "::").unwrap();
    whole(&mac);
    let fix = warnings::catalogue::fill(warnings::rule_of("firewall-blocked").unwrap().fix, &mac.fields);
    assert!(fix.contains("socketfilterfw --add \"/srv/alpha/project-reclaimer\""), "{fix}");
    assert_eq!(mac.about, About::Fact("/srv/alpha/project-reclaimer".into()), "dismissed while it's the same program");
}

/// Found 24 December 2026: two test servers listening on 127.0.0.1 only were warned about (and a Discord alert opened
/// for each). No player from another computer can join a server that listens on this computer only, whatever the
/// firewall says: never a warning. Any other address can be reached from outside, and is.
#[test]
fn a_server_listening_on_this_computer_only_is_never_warned_about_the_firewall() {
    let program = Path::new("C:\\servers\\alpha\\project-reclaimer.exe");
    let shut = Firewall::Windows { profiles_on: 3, rules: 0 };
    for here in ["127.0.0.1", " 127.0.0.1 ", "127.1.2.3", "::1", "[::1]", "::ffff:127.0.0.1", "localhost", "LocalHost"] {
        assert!(checks::listens_here_only(here), "{here}");
        assert!(checks::firewall(&shut, program, here).is_none(), "{here}");
        assert!(checks::firewall(&Firewall::Mac { on: true, permitted: false }, program, here).is_none(), "{here}");
    }
    for outside in ["", "::", "[::]", "0.0.0.0", "192.168.1.20", "fe80::1", "128.0.0.1", "example.com", "not an address"] {
        assert!(!checks::listens_here_only(outside), "{outside}");
        assert!(checks::firewall(&shut, program, outside).is_some(), "{outside}");
    }
}

/// Decided 24 December 2026: on Windows Huragok starts by itself at login, so someone is signed in, and Windows asks
/// them the first time a new program listens. The words say that, and what Huragok really knows (no rule allows the
/// program); never that nobody is signed in.
#[test]
fn the_firewall_warning_says_what_windows_does_at_login_and_what_huragok_knows() {
    let program = Path::new("C:\\servers\\alpha\\project-reclaimer.exe");
    let windows = checks::firewall(&Firewall::Windows { profiles_on: 3, rules: 0 }, program, "").unwrap();
    let text = said(&windows);
    assert!(text.starts_with("Windows Firewall is on and no rule lets players in to its program (C:\\servers\\alpha\\project-reclaimer.exe)."), "{text}");
    assert!(text.contains("Windows asks whoever is signed in the first time a new program listens") && text.contains("Allow"), "{text}");
    assert!(text.contains("may not be able to join") && text.contains("After a Cancel"), "{text}");
    assert!(!text.contains("nobody signed in") && !text.contains("at boot"), "{text}");
    let mac = said(&checks::firewall(&Firewall::Mac { on: true, permitted: false }, Path::new("/srv/alpha/project-reclaimer"), "").unwrap());
    assert!(mac.starts_with("The macOS firewall is on") && mac.contains("started at boot with nobody signed in, nobody is asked"), "{mac}");
}

fn releases<'a>(config: &'a Path) -> Releases<'a> {
    Releases {
        version: "0.9.23",
        newest: Some(("0.10.9", 1_000_000, "14:05", "https://example.invalid/releases/0.10.9")),
        auto_update: true,
        up: true,
        behind_since: 1_000_000,
        failed: None,
        old_file: None,
        config,
        now: 1_000_000,
    }
}

#[test]
fn a_server_pinned_by_its_own_file_is_said_calmly() {
    // The Python version's test_a_server_pinned_by_its_own_file_is_said_once_calmly (its words and kind; once: the book's)
    let config = Path::new("/servers/beta/dedicated.toml");
    let found = checks::releases(&Releases { auto_update: false, ..releases(config) });
    assert_eq!(found.iter().map(|f| f.rule).collect::<Vec<_>>(), ["release-pinned"]);
    whole(&found[0]);
    let text = warnings::catalogue::fill(warnings::rule_of("release-pinned").unwrap().text, &found[0].fields);
    assert!(text.starts_with("Pinned to Project Reclaimer 0.9.23 by its own file (auto_update = false)"));
    assert!(checks::releases(&Releases { auto_update: false, version: "0.10.9", ..releases(config) }).is_empty(), "up to date");
}

#[test]
fn a_self_update_that_didnt_arrive_is_overdue_after_70_minutes_and_at_once_when_it_said_it_failed() {
    // The Python version's test_a_self_update_that_didnt_arrive_is_warned_about_after_70_minutes and
    // test_a_failed_self_update_is_warned_about_at_once
    let config = Path::new("/servers/alpha/dedicated.toml");
    let soon = releases(config);
    assert!(checks::releases(&soon).is_empty());
    assert!(checks::releases(&Releases { now: soon.now + checks::OVERDUE - 1, ..soon.clone() }).is_empty());
    let late = checks::releases(&Releases { now: soon.now + checks::OVERDUE, ..soon.clone() });
    assert_eq!(late.iter().map(|f| f.rule).collect::<Vec<_>>(), ["release-overdue"]);
    whole(&late[0]);
    let failed = checks::releases(&Releases { failed: Some("the download failed"), ..soon.clone() });
    let text = warnings::catalogue::fill(warnings::rule_of("release-overdue").unwrap().text, &failed[0].fields);
    assert!(text.ends_with("its own update didn't happen (it said: the download failed)."), "{text}");
    assert!(checks::releases(&Releases { up: false, now: soon.now + 3 * checks::OVERDUE, ..soon }).is_empty(), "a server that's down isn't overdue");
}

#[test]
fn a_busy_server_still_on_its_old_program_file_an_hour_after_updating_itself_is_warned_about() {
    // The Python version's test_a_busy_server_that_never_empties_for_its_new_program_file_is_warned_about (its warning)
    let config = Path::new("/servers/alpha/dedicated.toml");
    let updated = Releases { version: "0.10.9", old_file: Some(("0.10.8", 1_000_000, "13:00", "project-reclaimer.exe.old")), ..releases(config) };
    assert!(checks::releases(&updated).is_empty(), "not yet: it may empty any minute");
    let busy = checks::releases(&Releases { now: 1_000_000 + checks::OLD_FILE_WARN, ..updated.clone() });
    assert_eq!(busy.iter().map(|f| f.rule).collect::<Vec<_>>(), ["release-old-file"]);
    let text = warnings::catalogue::fill(warnings::rule_of("release-old-file").unwrap().text, &busy[0].fields);
    assert!(text.starts_with("It updated itself to Project Reclaimer 0.10.8 at 13:00"));
    assert!(text.contains("still runs from the old file (project-reclaimer.exe.old)"));
    assert!(checks::releases(&Releases { up: false, now: 1_000_000 + 2 * checks::OLD_FILE_WARN, ..updated }).is_empty());
}

/// D22: a program without server roles (before 0.10.10) needs updating; one with them is fine.
#[test]
fn a_program_without_roles_needs_updating() {
    let found = checks::roles(false).expect("a warning");
    assert_eq!(found.rule, "roles-missing");
    let rule = warnings::catalogue::rule_of("roles-missing").unwrap();
    assert!(rule.text.contains("Unknown command") && rule.fix.starts_with("Update it"), "{}", rule.text);
    assert!(rule.shows.window && rule.shows.check && !rule.shows.discord);
    assert!(checks::roles(true).is_none());
}

/// Decided 4 December 2026: both team balances on is worth knowing, said where the server's other
/// warnings are, and on Discord's staff alerts too (decided the same day); either alone is nothing.
#[test]
fn both_team_balances_on_is_said_with_how_to_keep_one() {
    assert!(checks::balance_twice(true, false, "Alpha", "dedicated.toml").is_none(), "the server's own alone");
    assert!(checks::balance_twice(false, true, "Alpha", "dedicated.toml").is_none(), "Huragok's alone");
    let found = checks::balance_twice(true, true, "Big Team", "dedicated.toml").expect("a warning");
    assert_eq!(found.rule, "balance-twice");
    let rule = warnings::rule_of("balance-twice").unwrap();
    assert_eq!(rule.kind, warnings::Kind::Info, "nothing wrong: one of them does nothing");
    assert!(rule.shows.window && rule.shows.check && rule.shows.discord, "the window, check and Discord's staff alerts");
    let words = said(&found);
    assert!(words.starts_with("Both team balances are on: its own round balance (round_balance under [teams] in its dedicated.toml)"), "{words}");
    assert!(words.contains("huragok server set \"Big Team\" team_balance off") && words.contains("set round_balance = false"), "{words}");
}

// ---- the surface guards (D31) ---------------------------------------------------------------------------------------

static LOG: surfaces::Reader =
    surfaces::Reader { id: "server.log", name: "server.log reader", reads: "", verified: &[surfaces::Version::new(0, 10, 12)] };
static STATUS: surfaces::Reader = surfaces::Reader {
    id: "status.json",
    name: "status.json reader",
    reads: "",
    verified: &[surfaces::Version::new(0, 10, 9), surfaces::Version::new(0, 10, 12)],
};
static OLD: surfaces::Reader =
    surfaces::Reader { id: "old", name: "old reader", reads: "", verified: &[surfaces::Version::new(0, 10, 9)] };

fn said(finding: &warnings::Finding) -> String {
    let rule = warnings::rule_of(finding.rule).unwrap();
    format!("{} {}", warnings::catalogue::fill(rule.text, &finding.fields), warnings::catalogue::fill(rule.fix, &finding.fields))
}

#[test]
fn readers_behind_the_servers_version_are_one_line_for_them_all_about_that_version() {
    let mut guard = surfaces::Guard::new(&[&LOG, &STATUS, &OLD]);
    assert!(checks::readers_behind(&guard).is_none(), "no version said yet: nothing");
    guard.set_version(surfaces::Version::parse("0.10.12"));
    let one = checks::readers_behind(&guard).unwrap();
    whole(&one);
    assert_eq!(
        said(&one),
        "Huragok's old reader needs an update for Project Reclaimer 0.10.12: it was verified up to 0.10.9, so what it \
         shows is marked unverified until then. Nothing to change on the server: a newer Huragok reads it. Until then \
         Huragok reads what it can and guesses nothing."
    );
    guard.set_version(surfaces::Version::parse("0.10.13"));
    let all = checks::readers_behind(&guard).unwrap();
    assert_eq!(all.about, About::Fact("0.10.13".into()), "dismissed until its next version");
    assert!(said(&all).starts_with(
        "Huragok's server.log, status.json and old readers need an update for Project Reclaimer 0.10.13: they were \
         verified up to 0.10.9 to 0.10.12, so what they show is marked unverified until then."
    ));
    let mut fine = surfaces::Guard::new(&[&LOG]);
    fine.set_version(surfaces::Version::parse("0.10.12"));
    assert!(checks::readers_behind(&fine).is_none(), "every reader covers it");
}

#[test]
fn a_server_newer_than_every_rule_has_the_warning_checks_in_the_readers_one_line() {
    // The Python version's test_a_server_newer_than_every_rule_gets_one_line, folded into the readers' line (decided
    // 2 December 2026): on a Reclaimer release day a server gets one line, not two
    let newest = warnings::catalogue::newest_checked();
    assert_eq!(warnings::READER.newest().to_string(), newest, "the warning checks are verified up to the newest rule");
    for rule in warnings::RULES {
        let checked = surfaces::Version::parse(rule.checked).unwrap();
        assert!(warnings::READER.verified.contains(&checked), "{} was checked on {checked}: the reader says so", rule.id);
    }
    let mut checks_alone = surfaces::Guard::new(&[&warnings::READER]);
    checks_alone.set_version(surfaces::Version::parse(newest));
    assert!(checks::readers_behind(&checks_alone).is_none(), "the newest version every rule was checked on: nothing");
    let mut guard = surfaces::Guard::new(&[&LOG, &warnings::READER]);
    guard.set_version(surfaces::Version::parse("0.10.12"));
    assert!(checks::readers_behind(&guard).is_none(), "a version both cover: nothing");
    guard.set_version(surfaces::Version::parse("0.9.23"));
    assert!(checks::readers_behind(&guard).is_none(), "an older one: nothing");
    guard.set_version(surfaces::Version::parse("0.10.16"));
    let line = checks::readers_behind(&guard).unwrap();
    whole(&line);
    assert_eq!(line.about, About::Fact("0.10.16".into()), "dismissed until its next version");
    assert!(said(&line).starts_with(&format!(
        "Huragok's server.log reader and warning checks need an update for Project Reclaimer 0.10.16: they were \
         verified up to 0.10.12 to {newest}, so what they show is marked unverified until then."
    )), "{}", said(&line));
    // The warning checks alone are "they" too
    let mut alone = surfaces::Guard::new(&[&warnings::READER]);
    alone.set_version(surfaces::Version::parse("0.10.16"));
    assert!(said(&checks::readers_behind(&alone).unwrap()).starts_with(&format!(
        "Huragok's warning checks need an update for Project Reclaimer 0.10.16: they were verified up to {newest}, so \
         what they show is marked unverified until then."
    )));
    // A version the checks cover, past a reader's: that reader alone
    alone.set_version(surfaces::Version::parse("0.10.13"));
    assert!(checks::readers_behind(&alone).is_none(), "the warning checks were checked on 0.10.15");
    // Several readers and the checks: the readers named together, the checks after them
    let mut all = surfaces::Guard::new(&[&LOG, &STATUS, &warnings::READER]);
    all.set_version(surfaces::Version::parse("0.10.16"));
    assert!(said(&checks::readers_behind(&all).unwrap()).starts_with("Huragok's server.log and status.json readers and warning checks need an update"));
}

#[test]
fn a_reader_that_met_what_it_doesnt_know_has_its_own_warning_naming_it() {
    let mut guard = surfaces::Guard::new(&[&LOG, &STATUS]);
    guard.set_version(surfaces::Version::parse("0.10.12"));
    assert!(checks::reader_unexpected(&guard, &STATUS, "0.8.0").is_none(), "it met nothing");
    guard.saw("status.json", surfaces::Unexpected::field("status.json", "season"));
    guard.saw("status.json", surfaces::Unexpected::kind("state word in status.json", "overtime"));
    let found = checks::reader_unexpected(&guard, &STATUS, "0.8.0").unwrap();
    whole(&found);
    assert_eq!((found.rule, found.key.as_str(), found.id()), ("reader-needs-update", "status.json", "reader-needs-update:status.json".to_string()));
    assert_eq!(found.about, About::Fact("0.8.0 0.10.12".into()));
    assert_eq!(
        said(&found),
        "Huragok's status.json reader needs an update for Project Reclaimer 0.10.12: it met a field it doesn't know \
         (season in status.json); a state word in status.json it doesn't know (overtime). What it shows is marked \
         unverified until then; it reads what it can and guesses nothing. Nothing to change on the server: a newer \
         Huragok reads it."
    );
    assert!(checks::reader_unexpected(&guard, &LOG, "0.8.0").is_none(), "only the reader that met it");
    // dedicated.toml's says a misspelt key shows here too
    static CONFIG: surfaces::Reader =
        surfaces::Reader { id: "dedicated.toml", name: "dedicated.toml reader", reads: "", verified: &[surfaces::Version::new(0, 10, 12)] };
    let mut guard = surfaces::Guard::new(&[&CONFIG]);
    guard.saw("dedicated.toml", surfaces::Unexpected::field("dedicated.toml [defaults]", "voice_quality2"));
    let found = checks::reader_unexpected(&guard, &CONFIG, "0.8.0").unwrap();
    assert!(said(&found).contains("for Project Reclaimer (its version not said yet)"));
    assert!(said(&found).ends_with("A key misspelt in its dedicated.toml shows here too, and Project Reclaimer refuses such a file as it next reads it."));
}

#[test]
fn a_kept_reader_warning_is_outdated_by_another_huragok_or_another_program() {
    let about = About::Fact("0.8.0 0.10.12".into());
    assert!(!checks::reader_warning_outdated(&about, "0.8.0", Some("0.10.12")));
    assert!(!checks::reader_warning_outdated(&about, "0.8.0", None), "its version not said yet: kept");
    assert!(checks::reader_warning_outdated(&about, "0.8.1", Some("0.10.12")), "a newer Huragok reads it again");
    assert!(checks::reader_warning_outdated(&about, "0.8.0", Some("0.10.13")), "a new program");
    assert!(checks::reader_warning_outdated(&About::Nothing, "0.8.0", None));
    let early = About::Fact("0.8.0 (its version not said yet)".into());
    assert!(!checks::reader_warning_outdated(&early, "0.8.0", Some("0.10.12")), "raised before the version was said: kept");
    assert!(checks::reader_warning_outdated(&early, "0.8.1", Some("0.10.12")));
}

#[test]
fn the_vpn_block_refusing_everyone_blocking_nobody_or_a_list_failing_or_stale_is_said() {
    // P14, from what 0.10.12's `vpn` said on 3 December 2026
    let now = 1_796_400_000;
    let off = VpnBlock { on: false, fail_closed: true, ..VpnBlock::default() };
    assert!(checks::vpn(&off, now, "dedicated.toml").is_empty(), "the block off: nothing to say");
    let refusing = VpnBlock { on: true, fail_closed: true, loaded: false, ..VpnBlock::default() };
    let found = checks::vpn(&refusing, now, "dedicated.toml");
    assert_eq!(found.iter().map(|f| f.id()).collect::<Vec<_>>(), ["vpn-refusing-everyone"]);
    whole(&found[0]);
    let open = VpnBlock { on: true, fail_closed: false, loaded: false, ..VpnBlock::default() };
    assert_eq!(checks::vpn(&open, now, "dedicated.toml")[0].rule, "vpn-not-blocking");
    let good = VpnList { name: "raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt".into(), ranges: 7072, asns: 0, fetched_at: Some(now - 3600), problem: None };
    let failing = VpnList { name: "no-such-list.txt".into(), problem: Some("The system cannot find the file specified. (os error 2)".into()), ..VpnList::default() };
    let stale = VpnList { name: "iptoasn.com/data/ip2asn-combined.tsv.gz".into(), ranges: 0, asns: 971, fetched_at: Some(now - 9 * 86_400), problem: None };
    let lists = VpnBlock { on: true, fail_closed: true, loaded: true, ranges: 7072, lists: vec![good.clone(), failing, stale] };
    let found = checks::vpn(&lists, now, "dedicated.toml");
    assert_eq!(
        found.iter().map(|f| f.id()).collect::<Vec<_>>(),
        ["vpn-list-problem:no-such-list.txt", "vpn-list-stale:iptoasn.com/data/ip2asn-combined.tsv.gz"]
    );
    for finding in &found {
        whole(finding);
    }
    assert!(found[1].fields.contains(&("age", "9 days".to_owned())) && found[1].fields.contains(&("size", "971 networks".to_owned())));
    // Lists loaded that name nothing
    let empty = VpnBlock { on: true, loaded: true, ranges: 0, lists: vec![VpnList { name: "empty.txt".into(), fetched_at: Some(now), ..VpnList::default() }], ..VpnBlock::default() };
    assert_eq!(checks::vpn(&empty, now, "dedicated.toml")[0].rule, "vpn-not-blocking");
    let fine = VpnBlock { on: true, loaded: true, ranges: 7072, lists: vec![good], ..VpnBlock::default() };
    assert!(checks::vpn(&fine, now, "dedicated.toml").is_empty());
}

// ---- What it plays, read and never changed (D30, P29) --------------------------------------------------------------

/// A server folder of its own: a game folder with Halo 3 (and the Flood map or not), a content folder, a playlist.
fn plays_folder(test: &str, flood_map: bool, playlist: &str) -> (PathBuf, warnings::playlists::Plays) {
    let dir = std::env::temp_dir().join(format!("huragok-plays-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let maps = dir.join("game").join("halo3").join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    std::fs::write(dir.join("game").join("halo3").join("halo3.dll"), b"").unwrap();
    if flood_map {
        std::fs::write(maps.join("050_floodvoi.map"), b"").unwrap();
    }
    std::fs::create_dir_all(dir.join("playlists")).unwrap();
    std::fs::create_dir_all(dir.join("content").join("Mods")).unwrap();
    std::fs::write(dir.join("playlists").join("p.json"), playlist).unwrap();
    let plays = warnings::playlists::Plays {
        config: dir.join("dedicated.toml"),
        playlist: Some("playlists/p.json".into()),
        folder: dir.clone(),
        game: dir.join("game"),
        content: dir.join("content"),
        characters: Vec::new(),
        vote_choices: None,
    };
    (dir, plays)
}

fn whole_said(finding: &warnings::Finding) -> String {
    whole(finding);
    said(finding)
}

fn rules(found: &[warnings::Finding]) -> Vec<&str> {
    found.iter().map(|f| f.rule).collect()
}

#[test]
fn a_playlist_with_flood_and_no_flood_map_or_too_few_games_is_said_and_a_good_one_says_nothing() {
    let four = r#"{ "version": 2, "name": "Four", "games": [ {"map": "Guardian", "game": "Team Slayer"},
        {"map": "Valhalla", "game": "Slayer"}, {"map": "The Pit", "game": "Team Slayer"}, {"map": "Narrows", "game": "Flood Infection"} ] }"#;
    let (dir, plays) = plays_folder("good", true, four);
    assert_eq!(warnings::playlists::check(&plays, true), (vec![], vec![]));
    std::fs::remove_dir_all(&dir).ok();
    let (dir, plays) = plays_folder("flood", false, four);
    let (found, _) = warnings::playlists::check(&plays, true);
    assert_eq!(rules(&found), ["flood-map-missing"]);
    let text = whole_said(&found[0]);
    assert!(text.contains("Flood Infection on Narrows") && text.contains("050_floodvoi.map isn't in"), "{text}");
    std::fs::remove_dir_all(&dir).ok();
    // A game folder without Halo 3 there (another machine's, or Docker's) is judged nothing
    let (dir, mut plays) = plays_folder("elsewhere", false, four);
    plays.game = dir.join("not-here");
    assert!(warnings::playlists::check(&plays, true).0.is_empty());
    std::fs::remove_dir_all(&dir).ok();
    let two = r#"{ "version": 2, "name": "Two", "games": [ {"map": "Guardian", "game": "Slayer"}, {"map": "Valhalla", "game": "Slayer"} ] }"#;
    let (dir, plays) = plays_folder("two", true, two);
    let (found, _) = warnings::playlists::check(&plays, true);
    assert_eq!(rules(&found), ["playlist-few-games"]);
    assert!(whole_said(&found[0]).contains("has 2 game(s): players vote on three"), "{}", whole_said(&found[0]));
    // 0.10.13 on: a ballot of two, the server's own or the playlist's, votes on two games; none asked for says nothing
    let mut two_ballot = plays.clone();
    two_ballot.vote_choices = Some(2);
    assert_eq!(warnings::playlists::check(&two_ballot, true), (vec![], vec![]));
    two_ballot.vote_choices = Some(0);
    assert_eq!(warnings::playlists::check(&two_ballot, true), (vec![], vec![]));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_playlist_that_wont_load_says_why_and_a_newer_program_has_its_reader_learn_instead() {
    let (dir, plays) = plays_folder("unknown", true, r#"{ "version": 2, "name": "x", "zzz": 1, "games": [ {"map": "Guardian", "game": "Slayer"} ] }"#);
    let (found, met) = warnings::playlists::check(&plays, true);
    assert_eq!(rules(&found), ["playlist-wont-load"]);
    assert!(whole_said(&found[0]).contains("won't load: a field it doesn't know (zzz in a playlist), which the program refuses"), "{}", whole_said(&found[0]));
    assert!(met.is_empty());
    // On a version the reader wasn't checked on, a key it doesn't know is the reader's to learn (D31), not a refusal
    let (found, met) = warnings::playlists::check(&plays, false);
    assert_eq!(rules(&found), ["playlist-few-games"]);
    assert_eq!(met, vec![surfaces::Unexpected::field("a playlist", "zzz")]);
    let mut gone = plays.clone();
    gone.playlist = Some("playlists/none.json".into());
    let (found, _) = warnings::playlists::check(&gone, true);
    assert!(whole_said(&found[0]).contains("won't load: the file isn't there"), "{}", whole_said(&found[0]));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_character_mod_named_is_there_by_its_folder_its_own_name_or_a_downloaded_pack() {
    let (dir, mut plays) = plays_folder("characters", true, r#"{ "games": [ {"map": "a", "game": "b"}, {"map": "c", "game": "d"}, {"map": "e", "game": "f"} ] }"#);
    let mods = dir.join("content").join("Mods");
    std::fs::create_dir_all(mods.join("Elites Plus")).unwrap();
    std::fs::write(mods.join("Elites Plus").join("customization.json"), "{}").unwrap();
    std::fs::create_dir_all(mods.join("brutes-folder")).unwrap();
    std::fs::write(mods.join("brutes-folder").join("customization.json"), r#"{"name": "Brute Pack"}"#).unwrap();
    std::fs::create_dir_all(mods.join("Downloaded").join("packs").join("characters").join("Grunts")).unwrap();
    std::fs::create_dir_all(mods.join("Empty Folder")).unwrap();
    plays.characters = vec!["elites plus".into(), "Brute Pack".into(), "Grunts".into(), "Empty Folder".into(), "Nowhere".into()];
    let (found, _) = warnings::playlists::check(&plays, true);
    let named: Vec<String> = found.iter().map(|f| f.fields.iter().find(|(k, _)| *k == "name").unwrap().1.clone()).collect();
    assert_eq!(named, ["Empty Folder", "Nowhere"], "a folder without customization.json isn't a character mod");
    assert!(whole_said(&found[1]).contains("names the character mod \"Nowhere\""), "{}", whole_said(&found[1]));
    std::fs::remove_dir_all(&dir).ok();
}
