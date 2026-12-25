//! Every board and card as a query (`tests/servers/test_audit_0_6_1_boards.py`, `test_host_calls_boards.py`,
//! `tests/discordbot/test_standings.py`, the queries of `test_seasons_and_sides.py` and `test_audit_0_6_1_show.py`).

use std::collections::{HashMap, HashSet};

use serde_json::json;
use stats::boards::{Board, Period, Reading, board, by_stats_name, card, choices, game_summary, games_of, in_game_line, medal_counts, red_blue};
use stats::seasons;

use crate::kit::*;

const NINES: &str = "9999999999999999999999999999999999999999999999999999999999999999";

fn ids(rows: &[stats::boards::Row]) -> Vec<&str> {
    rows.iter().map(|row| row.player_id.as_str()).collect()
}

/// test_standings.py's `games`: Alpha beating Bravo, again and again; Charlie once.
fn games(c: &db::rusqlite::Connection, count: i64) {
    for number in 0..count {
        played(c, &usual(&format!("g-{number}"), ENDED + number * 900));
    }
    played_by(c, "g-c", vec![player(CHARLIE, "Bannedname", 0, 1, 40), player(BRAVO, "Bravo", 1, 2, 1)], ENDED + 99_999);
}

#[test]
fn a_board_is_a_query_over_whats_reported() {
    let db = database();
    let c = db.conn();
    games(c, 6);
    let now = Reading::at(ENDED + 100_000);
    let kills = board(c, &Board::of("kills", Period::All), &now).unwrap();
    assert_eq!(kills.iter().take(2).map(|r| (r.player_id.as_str(), r.value)).collect::<Vec<_>>(), [(ALICE, 72.0), (CHARLIE, 40.0)]);
    assert_eq!(ids(&board(c, &Board::of("kd", Period::All), &now).unwrap()), [ALICE, BRAVO], "Charlie: one game");
    assert_eq!(board(c, &Board::of("medal:double_kill", Period::All), &now).unwrap()[0].value, 12.0);
    assert_eq!(board(c, &Board::of("weapon:battle_rifle", Period::All), &now).unwrap()[0].shown, "60");
    let mut on = Board::of("kills", Period::All);
    on.map = "Valhalla".into();
    assert!(board(c, &on, &now).unwrap().is_empty());
    on.map = "guardian".into();
    assert!(!board(c, &on, &now).unwrap().is_empty(), "by file name or title, any case");
    on.map = "GUARDIAN".into();
    assert!(!board(c, &on, &now).unwrap().is_empty());
    let record = card(c, ALICE, &HashMap::new(), 3).unwrap().unwrap();
    assert_eq!((record.games, record.wins, record.losses), (6, 6, 0));
    assert_eq!(record.best_multi_kill, Some(("double_kill".into(), 12)));
    assert_eq!(record.best_spree, Some(("killing_spree".into(), 6)));
    assert_eq!(record.weapon, Some(("battle_rifle".into(), 60)));
    assert_eq!(record.victim.as_ref().map(|v| v.0.as_str()), Some(BRAVO));
    assert!(board(c, &Board::of("medal:never_earned", Period::All), &now).unwrap().is_empty());
    assert!(board(c, &Board::of("nothing", Period::All), &now).unwrap().is_empty());
}

#[test]
fn a_board_of_one_server_counts_its_games_alone() {
    let db = database();
    let c = db.conn();
    played(c, &usual("g-1", ENDED));
    let game = read(&report("g-2", true, json!({"0": 1, "1": 2}), vec![player(BRAVO, "Bravo", 0, 1, 30), player(ALICE, "Alpha", 1, 2, 1)], ENDED + 60));
    stats::store::store(c, Some(SPR2), &game, ENDED + 60).unwrap();
    let mut on = Board::of("kills", Period::All);
    on.server = Some(SPR2);
    assert_eq!(ids(&board(c, &on, &Reading::at(ENDED + 100)).unwrap()), [BRAVO, ALICE]);
    assert_eq!(on.title(Some("SPR 2")), "Kills · SPR 2");
}

#[test]
fn a_season_board_with_no_season_running_has_nobody() {
    // Audit 0.6.1, 2.2: it showed all time, titled "this season", and the top roles went to the all-time leaders
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![player(ALICE, "Alpha", 0, 1, 12), player(BRAVO, "Bravo", 1, 2, 3)], ENDED);
    let now = Reading::at(ENDED + 60);
    assert!(seasons::current(c).unwrap().is_none());
    assert!(board(c, &Board::of("kills", Period::Season), &now).unwrap().is_empty());
    c.execute("INSERT INTO seasons (name, started, started_by) VALUES ('Winter', ?1, 'Faculty')", [ENDED - 3600]).unwrap();
    assert_eq!(ids(&board(c, &Board::of("kills", Period::Season), &now).unwrap()), [ALICE, BRAVO]);
    assert_eq!(Board::of("kills", Period::Day).title(None), "Kills · last 24 hours", "2.7: the last 24 hours");
}

#[test]
fn ties_and_rates() {
    // 2.8: ties went by whatever order SQLite read them, and on a rate to fewer games. 2.9: win rate's minimum counted
    // games nobody won
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![player(ALICE, "Alpha", 0, 1, 10), player(BRAVO, "Bravo", 1, 2, 10)], ENDED);
    assert_eq!(ids(&board(c, &Board::of("kills", Period::All), &Reading::at(ENDED)).unwrap()), [ALICE, BRAVO], "Alpha's in the stats first");
    let deathless = |p: serde_json::Value| with(p, json!({"deaths": 0}));
    for number in 0..4 {
        played_by(c, &format!("g-c{number}"), vec![deathless(player(CHARLIE, "Charlie", 0, 1, 2)), player(BRAVO, "Bravo", 1, 2, 1)], ENDED + number + 1);
    }
    played_by(c, "g-c4", vec![deathless(player(CHARLIE, "Charlie", 0, 1, 2)), deathless(player(ALICE, "Alpha", 1, 2, 2))], ENDED + 10);
    for number in 0..4 {
        played_by(c, &format!("g-a{number}"), vec![deathless(player(ALICE, "Alpha", 0, 1, 2)), player(BRAVO, "Bravo", 1, 2, 1)], ENDED + 20 + number);
    }
    let kd = board(c, &Board::of("kd", Period::All), &Reading::at(ENDED + 100)).unwrap();
    assert_eq!(ids(&kd)[..2], [ALICE, CHARLIE], "12 kills (K/D 12) beat 10, by more games");
    assert_eq!(kd[0].games, 6);
    // One team: nobody wins, and a game nobody won isn't one win rate counts
    played(c, &report("g-t", true, json!({"0": 0, "1": 0}), vec![player(BRAVO, "Bravo", 0, 1, 1)], ENDED + 40));
    let rates = board(c, &Board::of("win_rate", Period::All), &Reading::at(ENDED + 100)).unwrap();
    assert!(rates.iter().all(|row| row.player_id != BRAVO || row.games >= 5));
}

#[test]
fn medal_choices_and_a_board_over_a_period() {
    // 2.4: the suggestions read every medal row
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![with(player(ALICE, "Alpha", 0, 1, 12), json!({"medals": {"overkill": 1, "double_kill": 2}})), player(BRAVO, "Bravo", 1, 2, 3)], ENDED);
    assert_eq!(choices(c, "medal", "", 50).unwrap(), ["double_kill", "overkill"]);
    assert_eq!(choices(c, "medal", "Double K", 50).unwrap(), ["double_kill"], "a typed space is the name's underscore");
    assert_eq!(choices(c, "map", "guard", 5).unwrap(), ["Guardian"]);
    assert_eq!(choices(c, "server", "", 5).unwrap(), ["SPR 1"]);
    assert_eq!(ids(&board(c, &Board::of("medal:overkill", Period::Day), &Reading::at(ENDED + 60)).unwrap()), [ALICE]);
    assert!(board(c, &Board::of("medal:overkill", Period::Day), &Reading::at(ENDED + 90_000)).unwrap().is_empty(), "a day later");
}

#[test]
fn a_season_over_has_its_own_window() {
    // 2.10: the season card read its own query, and showed "(name hidden)" where the next player should be
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![player(ALICE, "Alpha", 0, 1, 12), player(BRAVO, "Bravo", 1, 2, 3)], ENDED);
    played_by(c, "g-2", vec![player(BRAVO, "Bravo", 0, 1, 30), player(ALICE, "Alpha", 1, 2, 1)], ENDED + 7200);
    let bravo: i64 = c.query_row("SELECT id FROM players WHERE player_id = ?1", [BRAVO], |r| r.get(0)).unwrap();
    let mut reading = Reading::at(ENDED + 9000);
    reading.between = Some((ENDED - 1, ENDED + 3600));
    reading.skip = HashSet::from([bravo]);
    let mut one = Board::of("kills", Period::All);
    one.rows = 1;
    let within = board(c, &one, &reading).unwrap();
    assert_eq!(ids(&within), [ALICE]);
    assert_eq!(within[0].value, 12.0);
}

#[test]
fn a_tie_shares_its_place() {
    // Decided 3 November 2026: two first, then third; and everyone tied at the cutoff, for a top role
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![player(ALICE, "Alpha", 0, 1, 10), player(BRAVO, "Bravo", 1, 2, 10), player(CHARLIE, "Charlie", 1, 3, 4)], ENDED);
    let places: Vec<usize> = board(c, &Board::of("kills", Period::All), &Reading::at(ENDED)).unwrap().iter().map(|r| r.place).collect();
    assert_eq!(places, [1, 1, 3]);
    let mut one = Board::of("kills", Period::All);
    one.rows = 1;
    assert_eq!(board(c, &one, &Reading::at(ENDED)).unwrap().len(), 1);
    let ties = Reading { ties: true, ..Reading::at(ENDED) };
    assert_eq!(board(c, &one, &ties).unwrap().len(), 2);
}

#[test]
fn a_cards_medals_are_the_rarest_first() {
    // Decided 3 November 2026: an Extermination over a thousand rocket kills
    let db = database();
    let c = db.conn();
    played_by(
        c,
        "g-1",
        vec![
            with(player(ALICE, "Alpha", 0, 1, 10), json!({"medals": {"rocket_kill": 50, "extermination": 1}})),
            with(player(BRAVO, "Bravo", 1, 2, 3), json!({"medals": {"rocket_kill": 40}})),
        ],
        ENDED,
    );
    let rarity = medal_counts(c).unwrap(); // as the hourly count leaves it
    assert_eq!(rarity.get("rocket_kill"), Some(&90));
    let found = card(c, ALICE, &rarity, 3).unwrap().unwrap();
    assert_eq!(found.medals[0].0, "extermination");
}

#[test]
fn red_against_blue_is_only_red_against_blue() {
    // Decided 3 November 2026: a third team, or Infection or Juggernaut (where a team is what you are), isn't counted
    let db = database();
    let c = db.conn();
    played(c, &usual("g-1", ENDED));
    let mut infection = usual("g-2", ENDED + 10);
    infection["mode"] = json!("Infection");
    played(c, &infection);
    let three = vec![player(ALICE, "Alpha", 0, 1, 10), player(BRAVO, "Bravo", 1, 2, 3), player(CHARLIE, "Charlie", 2, 3, 1)];
    played(c, &report("g-3", true, json!({"0": 50, "1": 41, "2": 3}), three, ENDED + 20));
    assert_eq!(red_blue(c, None, None).unwrap().games, 1);
}

#[test]
fn red_against_blue_over_a_season_and_a_period() {
    // test_seasons_and_sides.py (the season's own score) and test_audit_0_6_1_show.py's red against blue over a period
    let db = database();
    let c = db.conn();
    played(c, &usual("g-old", ENDED - 30 * 86_400));
    let started = seasons::start(c, "Winter", None, "Faculty", ENDED - 10).unwrap().season;
    played(c, &usual("in-season", ENDED));
    let season = red_blue(c, Some(started.started), None).unwrap();
    assert_eq!((season.red, season.blue, season.ties, season.games), (1, 0, 0, 1));
    let week = red_blue(c, Some(ENDED + 60 - 7 * 86_400), None).unwrap();
    assert_eq!(week.games, 1);
    assert_eq!(red_blue(c, None, None).unwrap().games, 2, "all time");
}

#[test]
fn between_seasons_a_season_board_is_the_season_just_ended() {
    // Decided 3 November 2026
    let db = database();
    let c = db.conn();
    played_by(c, "g-1", vec![player(ALICE, "Alpha", 0, 1, 10), player(BRAVO, "Bravo", 1, 2, 3)], ENDED);
    c.execute("INSERT INTO seasons (name, started, ended, started_by) VALUES ('Winter', ?1, ?2, 'Faculty')", [ENDED - 3600, ENDED + 3600]).unwrap();
    played_by(c, "g-2", vec![player(BRAVO, "Bravo", 0, 1, 30), player(ALICE, "Alpha", 1, 2, 1)], ENDED + 7200); // after it
    assert_eq!(ids(&board(c, &Board::of("kills", Period::Season), &Reading::at(ENDED + 8000)).unwrap()), [ALICE, BRAVO]);
    assert_eq!(seasons::numbered(c, 1).unwrap().unwrap().name, "Winter");
    assert_eq!(seasons::last(c).unwrap().unwrap().id, 1);
}

#[test]
fn everyone_tied_at_the_top_and_a_tie_as_players_see_it() {
    // The second audit, 7.5: past 25 tied, the rest missed the top role. And a tie is what's shown: K/D 2.004 and 1.996
    // both read 2.00, and share first
    let db = database();
    let c = db.conn();
    let tied: Vec<serde_json::Value> = (0..40).map(|n| player(&format!("{n:02}{}", "f".repeat(62)), &format!("P{n}"), n % 2, 1, 1)).collect();
    played_by(c, "g-1", tied, ENDED);
    let mut one = Board::of("kills", Period::All);
    one.rows = 1;
    assert_eq!(board(c, &one, &Reading { ties: true, ..Reading::at(ENDED) }).unwrap().len(), 40);
    let db2 = database();
    let c2 = db2.conn();
    played_by(c2, "g-2", vec![with(player(ALICE, "Alpha", 0, 1, 501), json!({"deaths": 250})), with(player(BRAVO, "Bravo", 1, 2, 499), json!({"deaths": 250}))], ENDED);
    let reading = Reading { min_games: 1, ..Reading::at(ENDED) };
    let places: Vec<usize> = board(c2, &Board::of("kd", Period::All), &reading).unwrap().iter().map(|r| r.place).collect();
    assert_eq!(places, [1, 1]);
}

#[test]
fn a_games_summary_has_its_best_and_every_medal() {
    // test_seasons_and_sides.py::test_a_game_gets_its_carnage_report_and_its_rare_medals (the numbers it posts)
    let db = database();
    let c = db.conn();
    played(c, &usual("g-1", ENDED));
    let summary = game_summary(c, "g-1", 3).unwrap().unwrap();
    assert_eq!((summary.map.as_str(), summary.players, summary.winner.as_str(), summary.red, summary.blue), ("Guardian", 2, "0", Some(50), Some(41)));
    assert_eq!(summary.top[0].player_id, ALICE);
    assert_eq!(summary.best_streak.as_ref().map(|p| p.best_streak), Some(12));
    assert_eq!(summary.medals.len(), 2);
    assert!(!summary.kill_feed);
    assert!(game_summary(c, "nope", 3).unwrap().is_none());
}

#[test]
fn stats_in_game_and_finding_a_player_by_the_name_they_played_under() {
    // test_standings.py::test_stats_in_game (the line it says), and /stats finding someone Huragok never saw join
    let db = database();
    let c = db.conn();
    games(c, 6);
    let line = in_game_line(&card(c, ALICE, &HashMap::new(), 3).unwrap().unwrap());
    assert_eq!(line, "Alpha: 6 games, 6 won (100%), K/D 12.00, best streak 12, most kills with the battle rifle.");
    stats::store::store_official(c, &json!({"players": [{"id": ALICE, "name": "Alpha", "title": "Sergeant"}]}), ENDED, &stats::report::live_id).unwrap();
    assert!(in_game_line(&card(c, ALICE, &HashMap::new(), 3).unwrap().unwrap()).ends_with(". Rank: Sergeant."));
    assert_eq!(by_stats_name(c, "bannedNAME").unwrap(), Some((CHARLIE.to_string(), "Bannedname".to_string())));
    assert_eq!(games_of(c, BRAVO).unwrap(), 7);
    assert!(card(c, NINES, &HashMap::new(), 3).unwrap().is_none(), "no game in the stats");
}
