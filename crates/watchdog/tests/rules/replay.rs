//! A live server's log, replayed through the watchdog on the log's own clock, as the Python version's
//! `replay_watchdog.py` did to choose the defaults. The log (`tests/replays/`) is 71 minutes of
//! a busy 0.9 server in October 2026, anonymised: a drop mid-game that left players on and recovered by itself, 280
//! connections and 243 joins, and then the post-game death (100 of 100 dropped, nobody let back in) that someone
//! restarted by hand five minutes later.
//!
//! As the Python tool did, only the log is fed: no console picture (`connected: false`). A restart asked puts the
//! server mid-flight until its next "Online" line, which is a fresh run.

use superintendent::{Phase, Restart, When};
use watchdog::*;

use crate::harness::*;

const LOG: &str = include_str!("../replays/live-0.9-october-2026.log");

struct Replay {
    /// (the log's clock, the restart asked)
    restarts: Vec<(String, Restart)>,
    /// (the log's clock, the line)
    logs: Vec<(String, String)>,
}

fn clock_of(seconds: u32) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60)
}

fn replay(settings: Settings) -> Replay {
    let version = serverlog::Version::parse("0.9.20");
    let mut dog: Option<Watchdog> = None;
    let mut server = Server::running(Picture::default());
    let mut next_look = 0u32;
    let mut out = Replay { restarts: Vec::new(), logs: Vec::new() };
    let take = |effects: Vec<Effect>, dog: &mut Watchdog, server: &mut Server, seconds: u32, out: &mut Replay| {
        let mut queue = effects;
        while !queue.is_empty() {
            let mut more = Vec::new();
            for effect in queue {
                match effect {
                    Effect::Restart(restart) => {
                        if restart.when == When::Now {
                            server.phase = Phase::Stopping; // mid-flight until it's back
                            server.planned = None;
                        } else {
                            server.planned = Some(restart.when); // the game being played goes on
                        }
                        out.restarts.push((clock_of(seconds), restart));
                    }
                    Effect::Judge => more.extend(dog.judge(server, &at(f64::from(seconds)))),
                    Effect::Log { text, .. } => out.logs.push((clock_of(seconds), text)),
                    Effect::Event(_) => {}
                }
            }
            queue = more;
        }
    };
    for line in LOG.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let clock: Vec<u32> = line[..8].split(':').map(|n| n.parse().expect("a clock")).collect();
        let seconds = clock[0] * 3600 + clock[1] * 60 + clock[2];
        let dog = dog.get_or_insert_with(|| {
            next_look = seconds + 60;
            Watchdog::new(settings.clone(), &at(f64::from(seconds)))
        });
        while next_look <= seconds {
            // the watchdog's once-a-minute look, in log time
            let effects = dog.minute(&server, &at(f64::from(next_look)));
            take(effects, dog, &mut server, next_look, &mut out);
            next_look += 60;
        }
        let parsed = serverlog::parse_log_line(line, version).unwrap_or_else(|| panic!("not read: {line}"));
        if matches!(parsed.event, serverlog::LogEvent::Online { .. }) {
            dog.fresh_run(); // a new run of the server
            server.phase = Phase::Running;
            server.planned = None;
            continue;
        }
        let effects = dog.hear_log(&parsed.event, t(f64::from(seconds)));
        take(effects, dog, &mut server, seconds, &mut out);
    }
    out
}

fn said(replay: &Replay, words: &str) -> Vec<String> {
    replay.logs.iter().filter(|(_, line)| line.contains(words)).map(|(clock, _)| clock.clone()).collect()
}

#[test]
fn the_live_logs_post_game_death_is_restarted_at_once_and_nothing_else_is() {
    let replay = replay(Settings::default());
    let asked: Vec<(&str, When, Option<u64>, &str)> =
        replay.restarts.iter().map(|(clock, r)| (clock.as_str(), r.when, r.countdown, r.reason.as_str())).collect();
    assert_eq!(asked, [("17:29:42", When::Now, Some(0), "the server dropped its players")]);
    assert!(replay.restarts.iter().all(|(_, r)| !r.manual && r.by == "Watchdog"));
    // The drop mid-game that left three players on recovered by itself, as it did on the live server
    assert_eq!(said(&replay, "players are still on, so it's left to recover by itself"), ["16:32:55"]);
    assert_eq!(
        said(&replay, "METROPOLITAN EMERGENCY! Restarting it now: the server dropped its players"),
        ["17:29:42"]
    );
    // 280 connections and 243 joins in a busy hour: nobody was ever kept out
    assert!(said(&replay, "tried to join").is_empty(), "{:?}", replay.logs);
}

#[test]
fn the_live_logs_busy_hour_raises_no_false_no_joins_even_with_dead_only_watched() {
    let replay = replay(Settings { dead: Action::Watch, ..Settings::default() });
    assert!(replay.restarts.is_empty(), "{:?}", replay.restarts);
    assert_eq!(said(&replay, "not restarted, as [watchdog] dead = \"watch\""), ["17:29:42"]);
    assert!(said(&replay, "tried to join").is_empty());
}

#[test]
fn the_frame_cases_set_to_act_would_have_restarted_a_full_server_mid_game() {
    // Why slow and very_slow only watch by default: replayed over the live server's whole export, they'd have
    // restarted it mid-game 372 times. Here, in one busy hour:
    let acting = replay(Settings { slow: Action::Act, very_slow: Action::ActNow, ..Settings::default() });
    let asked: Vec<(&str, When, &str)> =
        acting.restarts.iter().map(|(clock, r)| (clock.as_str(), r.when, r.reason.as_str())).collect();
    assert_eq!(
        asked,
        [
            ("17:08:17", When::AfterGame, "the server is struggling"), // slow, with 100 players on
            ("17:26:17", When::Now, "the server is struggling"),       // very slow: a restart now replaces it
        ],
        "and the death after them is held: the server is already restarting"
    );
    let watching = replay(Settings::default());
    assert!(watching.restarts.iter().all(|(_, r)| r.reason != "the server is struggling"));
    assert_eq!(said(&watching, "not restarted, as [watchdog] slow = \"watch\""), ["17:08:17"], "seen, and only said");
    assert_eq!(said(&watching, "not restarted, as [watchdog] very_slow = \"watch\""), ["17:26:17"]);
    assert_eq!(said(&watching, "degraded → critical: falling behind for 3 minutes running"), ["17:26:17"]);
}
