//! Every finished game into the database, from its report (`tests/servers/test_stats.py`,
//! `test_audit_0_6_1_stats.py`).

use serde_json::{Value, json};
use stats::report::{Outcome, live_id, read_game};
use stats::standin::{StandIns, stand_in};
use stats::store::{Exchanged, catch_up, is_matches, rebuild, store, store_official, take};

use crate::kit::*;

#[test]
fn a_team_game_is_won_by_the_highest_score() {
    let game = read(&usual("g-1", ENDED));
    assert_eq!(game.winner, "0");
    assert_eq!(game.scores.get(&0), Some(&50));
    assert_eq!(game.players.iter().map(|p| p.result).collect::<Vec<_>>(), [Outcome::Win, Outcome::Loss]);
    assert_eq!(game.players[0].medals, [("double_kill".to_string(), 2), ("killing_spree".to_string(), 1)]);
    let rifle = game.players[0].weapons.iter().find(|(w, _)| w == "battle_rifle").unwrap();
    assert_eq!(rifle.1.headshots, 7);
    assert_eq!(game.players[0].versus, [(BRAVO.to_string(), 12, 1)]);
}

#[test]
fn a_shared_top_score_is_a_tie_and_one_side_alone_counts_for_nobody() {
    let tied = read(&report("g-1", true, json!({"0": 3, "1": 3}), alpha_beats_bravo(), ENDED));
    assert_eq!(tied.winner, "tie");
    assert!(tied.players.iter().all(|p| p.result == Outcome::Tie));
    let alone = read(&report("g-2", true, json!({"1": 5}), vec![player(ALICE, "Alpha", 1, 1, 0), player(BRAVO, "Bravo", 1, 2, 0)], ENDED));
    assert_eq!(alone.winner, "");
    assert!(alone.players.iter().all(|p| p.result == Outcome::None));
}

#[test]
fn free_for_all_is_first_place_only() {
    // Decided 3 November 2026: not Halo 3's "top half"
    let three = vec![player(ALICE, "Alpha", 0, 1, 0), player(BRAVO, "Bravo", 0, 2, 0), player(CHARLIE, "Charlie", 0, 3, 0)];
    let game = read(&report("g-1", false, json!({}), three, ENDED));
    assert_eq!(game.players.iter().map(|p| p.result).collect::<Vec<_>>(), [Outcome::Win, Outcome::Loss, Outcome::Loss]);
    assert!(game.players.iter().all(|p| p.team.is_none()));
    let alone = read(&report("g-2", false, json!({}), vec![player(ALICE, "Alpha", 0, 1, 0)], ENDED));
    assert_eq!(alone.players[0].result, Outcome::None);
}

#[test]
fn what_isnt_a_report_is_left_out() {
    assert!(read_game(&Value::Null, &live_id).is_none());
    assert!(read_game(&json!({"players": []}), &live_id).is_none());
    assert!(read_game(&json!({"game_id": "x"}), &live_id).is_none());
    let odd = report(
        "g-1",
        true,
        json!({"0": 1}),
        vec![json!({"id": ALICE, "name": "Alpha", "team": 0, "place": "first", "kills": "many", "medals": {"double_kill": -1},
                    "weapons": {"sword": "lots"}, "versus": []}), json!("not a player")],
        ENDED,
    );
    let odd = read(&odd);
    assert_eq!(odd.players.len(), 1);
    assert_eq!(odd.players[0].total("kills"), 0);
    assert!(odd.players[0].medals.is_empty() && odd.players[0].weapons.is_empty() && odd.players[0].versus.is_empty());
}

#[test]
fn a_game_goes_in_once_and_versus_is_summed_by_month() {
    let db = database();
    let c = db.conn();
    assert!(store(c, Some(SPR1), &read(&usual("g-1", ENDED)), ENDED).unwrap().is_some());
    assert!(store(c, Some(SPR1), &read(&usual("g-1", ENDED)), ENDED + 5).unwrap().is_none(), "the server sent it again after a failure");
    assert!(store(c, Some(SPR1), &read(&usual("g-2", ENDED + 900)), ENDED + 900).unwrap().is_some());
    assert_eq!(count(c, "SELECT count(*) FROM games"), 2);
    let (winner, red): (String, i64) = c.query_row("SELECT winner, red FROM games WHERE game_id = 'g-1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((winner.as_str(), red), ("0", 50));
    let mut statement = c
        .prepare("SELECT pl.player_id, p.result, p.kills FROM game_players p JOIN players pl ON pl.id = p.player JOIN games g ON g.id = p.game WHERE g.game_id = 'g-1' ORDER BY p.place")
        .unwrap();
    let rows: Vec<(String, String, i64)> = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
    assert_eq!(rows, [(ALICE.into(), "win".into(), 12), (BRAVO.into(), "loss".into(), 1)]);
    assert_eq!(count(c, "SELECT SUM(m.count) FROM game_medals m JOIN stat_names n ON n.id = m.medal WHERE n.name = 'double_kill'"), 4);
    assert_eq!(count(c, "SELECT SUM(w.headshots) FROM game_weapons w JOIN stat_names n ON n.id = w.weapon WHERE n.name = 'battle_rifle'"), 14);
    assert_eq!(versus_of(c, ALICE), [(BRAVO.to_string(), 202_611, 24, 2)]);
    assert_eq!(count(c, "SELECT count(*) FROM stat_names"), 4, "each name once: two medals, two weapons");
}

#[test]
fn the_services_record_is_kept_when_its_newer() {
    let db = database();
    let c = db.conn();
    let answer = json!({"players": [{"id": ALICE, "name": "Alpha", "rank": 8, "title": "Sergeant", "grade": 2, "exp": 37,
                                     "skill": 21, "games": 40, "wins": 22, "time_played": 36000}]});
    assert_eq!(store_official(c, &answer, 100, &live_id).unwrap(), 1);
    let older = json!({"players": [{"id": ALICE, "name": "Alpha", "title": "Recruit"}]});
    assert_eq!(store_official(c, &older, 50, &live_id).unwrap(), 0);
    let kept: (String, i64, i64, i64) =
        c.query_row("SELECT title, exp, seconds, as_of FROM official", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
    assert_eq!(kept, ("Sergeant".into(), 37, 36000, 100));
    assert_eq!(store_official(c, &json!("not an answer"), 200, &live_id).unwrap(), 0);
}

#[test]
fn a_report_without_an_end_or_an_id() {
    // Audit 0.6.1, 1.10: a report without ended_at fell out of every season and Red against Blue. 1.11: a player with no
    // ID was kept, as someone called ""
    let db = database();
    let c = db.conn();
    let mut odd = usual("g-noend", ENDED);
    odd.as_object_mut().unwrap().remove("ended_at");
    let now = ENDED + 50;
    store(c, Some(SPR1), &read(&odd), now).unwrap();
    assert_eq!(count(c, "SELECT ended FROM games"), now);
    assert_eq!(stats::boards::red_blue(c, Some(now - 86_400), None).unwrap().games, 1);
    let mut no_id = usual("g-noid", ENDED);
    no_id["players"][1].as_object_mut().unwrap().remove("id");
    store(c, Some(SPR1), &read(&no_id), now).unwrap();
    assert_eq!(count(c, "SELECT count(*) FROM players WHERE player_id = ''"), 0);
    assert_eq!(count(c, "SELECT players FROM games WHERE game_id = 'g-noid'"), 1);
}

#[test]
fn a_count_past_what_a_number_holds_is_read_as_nothing_and_never_stops_the_rest() {
    // Audit 0.6.1, 1.3: a count past 64 bits (one gone round from 0) stopped the backfill at the same line at every
    // start, and every game after it never came in
    let db = database();
    let c = db.conn();
    let mut bad = usual("g-bad", ENDED);
    bad["players"][0]["time_played"] = json!(18_446_744_073_709_551_611u64);
    store(c, Some(SPR1), &read(&bad), ENDED).unwrap();
    store(c, Some(SPR1), &read(&usual("g-good", ENDED + 1)), ENDED + 1).unwrap();
    assert_eq!(count(c, "SELECT count(*) FROM games"), 2);
    assert_eq!(count(c, "SELECT MAX(seconds) FROM game_players"), 600, "the odd count read as 0");
}

fn exchange<'a>(path: &'a str, body: &'a [u8], status: u16, answer: &'a [u8], received: i64) -> Exchanged<'a> {
    Exchanged { server: Some(SPR1), method: "POST", path, request: body, status, answer, received }
}

#[test]
fn a_report_through_the_relay_is_kept_raw_and_counted() {
    let db = database();
    let c = db.conn();
    let body = json!({"report": usual("g-live", ENDED), "key": "k=", "signature": "s="}).to_string();
    let answer = json!({"players": [{"id": ALICE, "name": "Alpha", "title": "Sergeant", "rank": 8}]}).to_string();
    let taken = take(c, &exchange("/v1/matches", body.as_bytes(), 202, answer.as_bytes(), ENDED + 2)).unwrap();
    let game = taken.game.expect("a new game");
    assert_eq!((game.game_id.as_str(), game.players, game.winner.as_str(), game.map.as_str()), ("g-live", 2, "0", "Guardian"));
    assert_eq!(taken.official, 1);
    let (blob, status): (Vec<u8>, i64) = c.query_row("SELECT report, status FROM game_reports", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(stats::unpack(&blob).unwrap(), body.as_bytes(), "exactly as the server sent it");
    assert_eq!(status, 202);
    let again = take(c, &exchange("/v1/matches", body.as_bytes(), 202, answer.as_bytes(), ENDED + 9)).unwrap();
    assert!(again.report.is_none() && again.game.is_none(), "sent again: in once");
    let lookup = take(c, &exchange("/v1/unlocks/lookup?protocol=4", b"{\"ids\": []}", 200, b"{}", ENDED)).unwrap();
    assert_eq!(lookup, stats::store::Taken::default(), "a lookup is passed by");
}

#[test]
fn a_match_posted_with_a_query_string_is_still_a_game() {
    // The Python version's stats.py:319: the backfill compared the path with /v1/matches exactly, so a report posted
    // with a query string (as the unlocks are: ?protocol=4) was stored live but never read back
    assert!(is_matches("/v1/matches?protocol=2") && is_matches("/v1/matches/") && !is_matches("/v1/matches/extra"));
    let db = database();
    let c = db.conn();
    let body = json!({"report": usual("g-q", ENDED)}).to_string();
    assert!(take(c, &exchange("/v1/matches?protocol=2", body.as_bytes(), 202, b"", ENDED)).unwrap().game.is_some());
    c.execute("DELETE FROM games", []).unwrap(); // as if only the raw report had come over
    assert_eq!(catch_up(c).unwrap(), 1, "read back from the raw report");
}

#[test]
fn a_report_turned_down_then_taken_keeps_the_answer_that_counted() {
    let db = database();
    let c = db.conn();
    let body = json!({"report": usual("g-1", ENDED)}).to_string();
    take(c, &exchange("/v1/matches", body.as_bytes(), 502, b"couldn't reach it", ENDED)).unwrap();
    take(c, &exchange("/v1/matches", body.as_bytes(), 202, b"{\"ok\": true}", ENDED + 60)).unwrap();
    assert_eq!(count(c, "SELECT status FROM game_reports"), 202);
    assert_eq!(count(c, "SELECT count(*) FROM game_reports"), 1);
}

/// A report the service turned down (its key or signature isn't the server's: anything on this machine can reach the
/// relay's port) is never a game, nor kept raw for a catch-up to take in later; "busy" and "couldn't reach it" are kept
/// as before (audit 2026-12-07, H2).
#[test]
fn a_report_the_service_turned_down_is_never_taken_as_a_game() {
    let db = database();
    let c = db.conn();
    for (at, status) in [400_u16, 401, 403, 404, 422].into_iter().enumerate() {
        let body = json!({"report": usual(&format!("forged-{at}"), ENDED), "key": "not-the-servers", "signature": "made-up"}).to_string();
        let taken = take(c, &exchange("/v1/matches", body.as_bytes(), status, b"{\"error\": \"bad signature\"}", ENDED)).unwrap();
        assert!(taken.game.is_none() && taken.report.is_none(), "{status}: {taken:?}");
    }
    assert_eq!(count(c, "SELECT count(*) FROM games") + count(c, "SELECT count(*) FROM game_reports"), 0);
    assert_eq!(stats::store::catch_up(c).unwrap(), 0, "nothing left for a catch-up");
    for (at, status) in [202_u16, 408, 429, 502, 503].into_iter().enumerate() {
        let body = json!({"report": usual(&format!("kept-{at}"), ENDED + at as i64), "key": "k=", "signature": "s="}).to_string();
        let taken = take(c, &exchange("/v1/matches", body.as_bytes(), status, b"", ENDED + 60)).unwrap();
        assert!(taken.game.is_some(), "{status}: taken or couldn't be asked about, a game as before");
    }
}

/// The Python version's copies, as the exporter brings them over: the request body with stand-ins for IDs, and the
/// service's answer keyed by them.
fn python_copy(c: &db::rusqlite::Connection, key: &[u8], game_id: &str, ended: i64) {
    let mut body = json!({"report": usual(game_id, ended), "key": "k=", "signature": "s="});
    for part in body["report"]["players"].as_array_mut().unwrap() {
        let id = part["id"].as_str().unwrap().to_string();
        part["id"] = json!(stand_in(key, &id));
        let versus = part["versus"].as_object().unwrap().clone();
        part["versus"] = Value::Object(versus.into_iter().map(|(other, v)| (stand_in(key, &other), v)).collect());
    }
    let answer = json!({"players": [{"id": stand_in(key, ALICE), "name": "Alpha", "title": "Sergeant", "rank": 8}]});
    c.execute(
        "INSERT INTO game_reports (server, game_id, received, report, status, answer) VALUES (1, ?1, ?2, ?3, 202, ?4)",
        db::rusqlite::params![game_id, ended + 2, stats::pack(body.to_string().as_bytes()), stats::pack(answer.to_string().as_bytes())],
    )
    .unwrap();
}

#[test]
fn the_backfill_turns_stand_ins_back_into_the_players_ids() {
    let key = [b'k'; 32];
    let ids = StandIns::new(&key, [ALICE, BRAVO]);
    assert_eq!(ids.real(&stand_in(&key, ALICE)).as_deref(), Some(ALICE));
    assert_eq!(ids.real(&stand_in(&key, CHARLIE)), None, "never seen joining: nobody");
    assert_eq!(ids.real(BRAVO).as_deref(), Some(BRAVO), "a whole ID, as copies before 0.6.0 kept them");
    assert_eq!(ids.real("someone"), None);
}

#[test]
fn the_reports_the_exporter_brought_are_read_in_once_with_their_stand_ins_turned_back() {
    let db = database();
    let c = db.conn();
    let key = [b'k'; 32];
    c.execute("INSERT INTO secrets (name, value, set_at) VALUES ('standin_key', ?1, 0)", [key.to_vec()]).unwrap();
    for (id, name) in [(ALICE, "Alpha"), (BRAVO, "Bravo")] {
        c.execute("INSERT INTO players (player_id, first_seen, last_seen, name) VALUES (?1, 0, 0, ?2)", [id, name]).unwrap();
    }
    python_copy(c, &key, "g-1", ENDED);
    python_copy(c, &key, "g-2", ENDED + 86_400);
    c.execute("INSERT INTO meta (key, value) VALUES ('python_game_reports', '{\"first\": 1, \"last\": 2}')", []).unwrap();
    assert_eq!(catch_up(c).unwrap(), 2);
    assert_eq!(count(c, "SELECT count(*) FROM players"), 2, "nobody new: the stand-ins are Alice and Bravo");
    assert_eq!(versus_of(c, ALICE).iter().map(|v| (v.0.clone(), v.2)).collect::<Vec<_>>(), [(BRAVO.to_string(), 24)], "both in November");
    let title: String = c.query_row("SELECT o.title FROM official o JOIN players p ON p.id = o.player WHERE p.player_id = ?1", [ALICE], |r| r.get(0)).unwrap();
    assert_eq!(title, "Sergeant");
    assert_eq!(catch_up(c).unwrap(), 0, "read once");
    // A report of Rust's own is never read as stand-ins
    let body = json!({"report": usual("g-3", ENDED + 90_000)}).to_string();
    take(c, &Exchanged { server: Some(SPR2), method: "POST", path: "/v1/matches", request: body.as_bytes(), status: 202, answer: b"", received: ENDED + 90_001 }).unwrap();
    assert_eq!(count(c, "SELECT count(*) FROM games"), 3);
}

#[test]
fn a_rebuild_works_every_report_out_again_and_keeps_what_came_over_as_rows_alone() {
    let db = database();
    let c = db.conn();
    let body = |game_id: &str, ended: i64| json!({"report": usual(game_id, ended)}).to_string();
    for (game_id, ended) in [("g-1", ENDED), ("g-2", ENDED + 900)] {
        let text = body(game_id, ended);
        take(c, &Exchanged { server: Some(SPR1), method: "POST", path: "/v1/matches", request: text.as_bytes(), status: 202, answer: b"", received: ended }).unwrap();
    }
    // October: a game the Python version kept only as rows (its report was past its 30 days), with its versus summed
    played(c, &usual("g-old", ENDED - 10 * 86_400));
    let kept_id: i64 = c.query_row("SELECT id FROM games WHERE game_id = 'g-1'", [], |r| r.get(0)).unwrap();
    c.execute("INSERT INTO game_kills (game, kills, kept_until) VALUES (?1, x'00', ?2)", [kept_id, ENDED + 86_400]).unwrap();
    // Something changed in the worked-out rows since (a schema change, a fix): the rebuild puts it right
    c.execute("UPDATE game_players SET kills = 0", []).unwrap();
    c.execute("UPDATE versus SET kills = 99", []).unwrap();
    let done = rebuild(c).unwrap();
    assert_eq!((done.reports, done.games, done.months), (2, 2, 1));
    assert_eq!(count(c, "SELECT count(*) FROM games"), 3, "the game with no report keeps its rows");
    assert_eq!(count(c, "SELECT SUM(kills) FROM game_players p JOIN games g ON g.id = p.game WHERE g.game_id != 'g-old'"), 26);
    assert_eq!(count(c, "SELECT id FROM games WHERE game_id = 'g-1'"), kept_id, "the same number: its kill feed hangs off it");
    assert_eq!(count(c, "SELECT count(*) FROM game_kills"), 1);
    let versus = versus_of(c, ALICE);
    assert_eq!(versus, [(BRAVO.to_string(), 202_610, 99, 1), (BRAVO.to_string(), 202_611, 24, 2)], "October's sums kept; November's summed again");
    assert_eq!(rebuild(c).unwrap().games, 2, "again: the same");
    assert_eq!(versus_of(c, ALICE), versus);
}
