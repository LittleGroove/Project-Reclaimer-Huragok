//! The catalogue as data: every rule whole, checked on a version, and shown where it should be.

use std::collections::HashSet;

use warnings::catalogue::{newest_checked, version_key};
use warnings::{Kind, READERS_BEHIND, RULES, rule_of};

#[test]
fn every_rule_is_whole_named_once_and_was_checked_on_a_version() {
    let mut seen = HashSet::new();
    for rule in RULES {
        assert!(seen.insert(rule.id), "two rules are called {}", rule.id);
        assert!(!rule.id.is_empty() && rule.id.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{}", rule.id);
        assert!(!rule.text.trim().is_empty(), "{} has no words", rule.id);
        assert!(!version_key(rule.checked).is_empty(), "{} wasn't checked on a version", rule.id);
        for words in [rule.text, rule.fix] {
            assert!(!words.contains("  "), "{}: a doubled space from a line break: {words}", rule.id);
            assert!(!words.contains("this PC"), "{}: Huragok runs on macOS and Linux too: {words}", rule.id);
        }
    }
    assert!(rule_of(READERS_BEHIND).is_some() && rule_of("no-console").is_some());
    assert!(rule_of("checked-up-to").is_none(), "folded into the readers' one line: a kept one is let go of as Huragok starts");
    assert_eq!(newest_checked(), "0.10.15", "the newest any rule was checked on");
}

#[test]
fn every_rule_shows_in_the_window_check_shows_the_setup_and_discord_only_what_the_host_must_act_on() {
    for rule in RULES {
        assert!(rule.shows.window, "{}: every warning is on the Servers page", rule.id);
        assert_eq!(rule.shows.check, rule.kind != Kind::Seen, "{}: `check` is about a server's setup, never what it said while it played", rule.id);
    }
    let on_discord: HashSet<&str> = RULES.iter().filter(|rule| rule.shows.discord).map(|rule| rule.id).collect();
    let expected: HashSet<&str> = [
        // The Python version's (`discord = true`), as far as Rust raises them
        "crash-loop",
        "game-files-missing",
        "plays-reload-refused",
        "plays-game-skipped",
        "plays-game-unplayable",
        "plays-nothing-playable",
        "plays-game-passed-over",
        "release-overdue",
        "mod-update-stuck",
        // New: a server that can't start, or that players from other computers may not reach
        "program-missing",
        "firewall-blocked",
        // New (P14): nobody but admins and allowed players can join
        "vpn-refusing-everyone",
        // Decided 4 December 2026: both team balances on, on Discord too
        "balance-twice",
    ]
    .into();
    assert_eq!(on_discord, expected);
}

#[test]
fn the_python_versions_words_are_kept_where_they_read_well() {
    let words = |id: &str| rule_of(id).unwrap().text;
    assert!(words("no-console").starts_with("No console: there's no [rcon] password in its dedicated.toml."));
    assert!(words("crash-loop").starts_with("Its game crashed {crashes} times in a row (its supervision.json)"));
    assert!(words("plays-game-skipped").starts_with("{game} was skipped at {at}: its map failed to load {times} times in a row"));
    assert!(words("release-pinned").starts_with("Pinned to Project Reclaimer {version} by its own file (auto_update = false)"));
    // A fix that named the Python window's keys or a command Rust doesn't have says what to do instead
    for rule in RULES {
        for gone in ["G →", "D →", "I →", "U →", "{launcher}", "repair", "logs/console-"] {
            assert!(!rule.fix.contains(gone) && !rule.text.contains(gone), "{} names {gone}", rule.id);
        }
    }
}
