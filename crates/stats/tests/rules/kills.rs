//! Each game's kill feed (`tests/servers/test_audit_0_6_1_stats.py`, `tests/discordbot/test_seasons_and_sides.py`).

use serde_json::{Map, Value, json};
use stats::kills::{KEPT_SECONDS, KillFeed, MOST_KILLS, feed, keep};

use crate::kit::*;

fn kill(killer: &str, victim: &str, report: i64) -> Map<String, Value> {
    json!({"killer": killer, "victim": victim, "report": report}).as_object().unwrap().clone()
}

#[test]
fn a_report_keeps_its_own_games_kills() {
    // Audit 0.6.1, 1.4: a report that came after the next game began took that game's first kills, and lost its own
    let game = read(&usual("g-k", ENDED));
    let mut feed = KillFeed::new();
    feed.phase("playing");
    feed.kill((ENDED - 300) as f64, &kill("1", "2", 11));
    feed.kill((ENDED - 10) as f64, &kill("2", "1", 20));
    assert!(!feed.phase("postgame") && feed.phase("playing"), "the next game begins");
    feed.kill((ENDED + 40) as f64, &kill("1", "2", 11)); // the next one's, before the report came
    let rows = feed.take(&game, (ENDED + 5) as f64);
    assert_eq!(rows.len(), 2);
    let next = read(&usual("g-next", ENDED + 600));
    assert_eq!(feed.take(&next, (ENDED + 605) as f64).len(), 1, "the next game's stays for its own report");
}

#[test]
fn a_new_round_isnt_a_new_game() {
    let mut feed = KillFeed::new();
    assert!(feed.phase("playing"));
    assert!(!feed.phase("round_over"));
    assert!(!feed.phase("playing"), "the same game's next round");
    assert!(!feed.phase("postgame"));
    assert!(feed.phase("playing"));
}

#[test]
fn a_kill_names_its_players_from_whos_who_and_asks_again_for_one_it_doesnt_know() {
    let mut feed = KillFeed::new();
    feed.phase("playing");
    assert!(feed.kill(ENDED as f64, &kill("1", "2", 75)), "nobody known yet: read who's who");
    feed.players(&json!({"players": [{"engine_id": 1, "id": ALICE.to_uppercase(), "name": "Alpha",
                                       "guest_players": [{"engine_id": "3", "id": CHARLIE, "name": "Alpha (1)"}]},
                                      {"engine_id": "2", "id": BRAVO, "name": "Bravo"}]}));
    assert!(!feed.kill(ENDED as f64 + 1.0, &kill("2", "3", 11)), "everyone known");
    assert!(!feed.kill(ENDED as f64 + 2.0, &json!({"victim": "2", "report": 1}).as_object().unwrap().clone()), "a fall: no killer");
    let rows = feed.take(&read(&usual("g-1", ENDED + 10)), (ENDED + 12) as f64);
    assert_eq!(rows[0], json!([590, ALICE, "Alpha", BRAVO, "Bravo", 75]), "seconds into the game, as the report's start has it");
    assert_eq!(rows[1][4], json!("Alpha (1)"), "a guest");
    assert_eq!(rows[2][1], json!(""), "no killer");
}

#[test]
fn a_kill_feed_is_kept_two_weeks_and_read_back_in_words() {
    let db = database();
    let c = db.conn();
    let id = played(c, &usual("g-feed", ENDED));
    let rows = vec![json!([5, ALICE, "Alpha", BRAVO, "Bravo", 11 + 64])];
    keep(c, id, &rows, ENDED).unwrap();
    let lines = feed(c, id).unwrap().unwrap();
    assert_eq!((lines[0].at, lines[0].killer.as_str(), lines[0].how.words()), (5, "Alpha", "Battle Rifle, headshot".to_string()));
    assert!(stats::boards::game_summary(c, "g-feed", 3).unwrap().unwrap().kill_feed);
    let kept: i64 = c.query_row("SELECT kept_until FROM game_kills", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, ENDED + KEPT_SECONDS);
    assert!(feed(c, 999).unwrap().is_none(), "gone, or never was");
    let mut db = db;
    db.clean_up(ENDED + KEPT_SECONDS + 1).unwrap();
    assert!(feed(db.conn(), id).unwrap().is_none(), "two weeks on: gone (the game stays)");
    assert_eq!(count(db.conn(), "SELECT count(*) FROM games"), 1);
}

#[test]
fn one_games_kills_are_capped_and_a_kill_with_nobody_in_it_isnt_kept() {
    let mut feed = KillFeed::new();
    feed.phase("playing");
    feed.players(&json!({"players": [{"engine_id": "1", "id": ALICE, "name": "Alpha"}, {"engine_id": "2", "id": BRAVO, "name": "Bravo"}]}));
    feed.kill(ENDED as f64, &kill("", "", 0));
    for n in 0..MOST_KILLS + 10 {
        feed.kill(ENDED as f64 + n as f64 / 1000.0, &kill("1", "2", 11));
    }
    let rows = feed.take(&read(&report("g-1", true, json!({}), vec![], ENDED + 100)), (ENDED + 100) as f64);
    assert_eq!(rows.len(), MOST_KILLS - 1, "50,000 at most, the one with nobody in it left out");
}

#[test]
fn each_kills_medals_are_kept_beside_it_and_read_back_as_the_game_names_them() {
    // Decided 4 December 2026: medals go in the kill feed, by the kill that earned them
    let mut kills = KillFeed::new();
    kills.phase("playing");
    kills.players(&json!({"players": [{"engine_id": "1", "id": ALICE, "name": "Alpha"}, {"engine_id": "2", "id": BRAVO, "name": "Bravo"}]}));
    kills.kill_earning(ENDED as f64 - 20.0, &kill("1", "2", 21), vec!["laser_kill".into()]);
    kills.kill_earning(ENDED as f64 - 18.0, &kill("1", "2", 21), vec!["double_kill".into(), "laser_kill".into()]);
    kills.kill(ENDED as f64 - 5.0, &kill("2", "1", 11));
    let rows = kills.take(&read(&usual("g-m", ENDED)), ENDED as f64);
    assert_eq!(rows[1], json!([582, ALICE, "Alpha", BRAVO, "Bravo", 21, ["double_kill", "laser_kill"]]), "its keys, after its byte");
    assert_eq!(rows[2].as_array().map(Vec::len), Some(6), "a kill that earned nothing is as it was");
    let db = database();
    let c = db.conn();
    let id = played(c, &usual("g-m", ENDED));
    keep(c, id, &rows, ENDED).unwrap();
    let lines = feed(c, id).unwrap().unwrap();
    assert_eq!(lines[1].medals, ["Double Kill", "Laser Kill"]);
    assert!(lines[2].medals.is_empty());
    // A kill feed kept before (the Python version's, or this one's before 4 December 2026) reads as it did
    let old = played(c, &usual("g-old", ENDED));
    keep(c, old, &[json!([5, ALICE, "Alpha", BRAVO, "Bravo", 11])], ENDED).unwrap();
    assert!(feed(c, old).unwrap().unwrap()[0].medals.is_empty());
}

#[test]
fn a_kills_weapon_is_kept_beside_it_and_names_one_the_byte_doesnt() {
    // 0.10.14 on, seen on 0.10.15 (23 December 2026): the kill event names the weapon by its tag path, when known
    let mut kills = KillFeed::new();
    kills.phase("playing");
    kills.players(&json!({"players": [{"engine_id": "1", "id": ALICE, "name": "Alpha"}, {"engine_id": "2", "id": BRAVO, "name": "Bravo"}]}));
    let with = |report: i64, weapon: &str| {
        json!({"killer": "1", "victim": "2", "report": report, "weapon": weapon}).as_object().unwrap().clone()
    };
    kills.kill(ENDED as f64 - 30.0, &with(16, "objects\\weapons\\rifle\\assault_rifle\\assault_rifle"));
    kills.kill_earning(ENDED as f64 - 20.0, &with(61, "objects\\vehicles\\prowler\\weapon\\prowler_gun"), vec!["double_kill".into()]);
    kills.kill(ENDED as f64 - 10.0, &kill("2", "1", 1));
    let rows = kills.take(&read(&usual("g-w", ENDED)), ENDED as f64);
    assert_eq!(rows[0], json!([570, ALICE, "Alpha", BRAVO, "Bravo", 16, [], "objects\\weapons\\rifle\\assault_rifle\\assault_rifle"]));
    assert_eq!(rows[1][6], json!(["double_kill"]));
    assert_eq!(rows[2].as_array().map(Vec::len), Some(6), "a fall names no weapon: as it was");
    let db = database();
    let c = db.conn();
    let id = played(c, &usual("g-w", ENDED));
    keep(c, id, &rows, ENDED).unwrap();
    let lines = feed(c, id).unwrap().unwrap();
    assert_eq!(lines[0].made_with(), "Assault Rifle", "a byte it names keeps its name");
    assert_eq!((lines[1].made_with(), lines[1].medals.clone()), ("Prowler Gun".to_string(), vec!["Double Kill".to_string()]));
    assert_eq!((lines[2].made_with(), lines[2].weapon.clone()), ("a fall".to_string(), None));
}
