//! The stats in game: `!stats`, `!season`, `!newseason` and `!endseason` (the Python version's `servers/stats.py`;
//! `tests/discordbot/test_standings.py::test_stats_in_game` and `test_seasons_and_sides.py`'s seasons), over
//! `crates/stats`' queries, with games stored as a server reports them.

use db::rusqlite::Connection;
use serde_json::{Value, json};
use stats::report::{live_id, read_game};

use crate::world::*;

/// One player's part, as a server reports it (the Python tests' `player`).
fn part(id: &str, name: &str, team: i64, place: i64, kills: i64) -> Value {
    json!({"id": id, "name": name, "team": team, "place": place, "score": kills, "kills": kills, "deaths": 1,
           "assists": 0, "betrayals": 0, "suicides": 0, "headshots": 0, "best_streak": kills, "time_played": 600,
           "quit": false})
}

/// A team Slayer game on Guardian, Red beating Blue 50 to 41, as server Alpha reports it.
fn played(conn: &Connection, game_id: &str, players: Vec<Value>, ended: i64) {
    let report = json!({"protocol": 1, "game_id": game_id, "server_name": "Alpha", "map": "guardian", "map_title": "Guardian",
                        "variant": "Team Slayer", "mode": "Slayer", "team_game": true, "ranked": true,
                        "started_at": ended - 600, "ended_at": ended, "team_scores": {"0": 50, "1": 41}, "players": players});
    let game = read_game(&report, &live_id).expect("a game");
    stats::store::store(conn, Some(ALPHA), &game, ended).unwrap().expect("a new game");
}

/// test_standings.py's `games`: Alpha beating Bravo six times; Charlie (who plays as Bannedname) beating Bravo once.
fn games(w: &World, alice: &str, bravo: &str, charlie: &str) {
    let conn = w.db.conn();
    let start = WALL0 - 200_000;
    for number in 0..6 {
        let players = vec![part(alice, "Alpha", 0, 1, 12), part(bravo, "Bravo", 1, 2, 1)];
        played(conn, &format!("g-{number}"), players, start + number * 900);
    }
    played(conn, "g-c", vec![part(charlie, "Bannedname", 0, 1, 40), part(bravo, "Bravo", 1, 2, 1)], start + 99_999);
}

/// Alpha (a player) and Faculty on server Alpha.
fn faculty_and_alpha() -> (World, String, String) {
    let mut w = World::new();
    let (fac, alice) = (id('f'), id('c'));
    w.rank(&fac, "Faculty", "faculty");
    w.server(ALPHA);
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 3, "Alpha", &alice);
    (w, fac, alice)
}

#[test]
fn stats_in_game_are_a_players_record_from_every_game_reported() {
    let mut w = World::new();
    let (alice, bravo, charlie) = (id('c'), id('d'), id('e'));
    games(&w, &alice, &bravo, &charlie);
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.leave(ALPHA, 4); // seen, and gone: still found
    w.join(ALPHA, 3, "Alpha", &alice);
    w.chat(ALPHA, &alice, "!stats");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("Alpha: 6 games, 6 won (100%)"), "{told}");
    w.clear();
    w.chat(ALPHA, &alice, "!stats Bravo");
    assert!(w.told_all(ALPHA, &alice).starts_with("Bravo: 7 games, 0 won (0%)"), "{}", w.told_all(ALPHA, &alice));
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &alice, "!stats brav"); // the start of a name on, as the Python version's `start=True`
    assert!(w.told_all(ALPHA, &alice).starts_with("Bravo: 7 games"), "{}", w.told_all(ALPHA, &alice));
}

#[test]
fn a_player_with_no_game_reported_is_told_when_one_counts() {
    let mut w = World::new();
    let alice = id('c');
    w.server(ALPHA);
    w.join(ALPHA, 3, "Alpha", &alice);
    w.chat(ALPHA, &alice, "!stats");
    assert_eq!(w.told_all(ALPHA, &alice), "No reported games for Alpha yet: a game counts once its server reports it.");
}

#[test]
fn faculty_start_a_season_and_it_runs_until_ended() {
    let (mut w, fac, alice) = faculty_and_alpha();
    w.chat(ALPHA, &alice, "!newseason Winter");
    assert!(w.told_all(ALPHA, &alice).contains("!newseason is for faculty and up."), "{}", w.told_all(ALPHA, &alice));
    w.chat(ALPHA, &fac, "!season");
    assert_eq!(w.told_all(ALPHA, &fac), "No season running: faculty starts one with !newseason. All time: Red 0, Blue 0.");
    assert!(stats::seasons::current(w.db.conn()).unwrap().is_none());
    w.clear();
    w.chat(ALPHA, &fac, "!newseason Winter");
    assert_eq!(w.told_all(ALPHA, &fac), "Season 1 (Winter) has begun: it runs until faculty type !endseason.");
    let season = stats::seasons::current(w.db.conn()).unwrap().expect("a season");
    assert_eq!((season.name.as_str(), season.ends, season.started_by.as_deref()), ("Winter", None, Some("Faculty")), "no end unless one's given");
    assert!(w.has_log("Faculty began Season 1 (Winter), until faculty end it"), "{:?}", w.logs);
    // A game before it began counts toward it not at all; one in it does
    let (bravo, now) = (id('d'), w.now());
    played(w.db.conn(), "before", vec![part(&alice, "Alpha", 1, 1, 9), part(&bravo, "Bravo", 0, 2, 1)], season.started - 60);
    w.advance(30);
    played(w.db.conn(), "in-season", vec![part(&alice, "Alpha", 0, 1, 12), part(&bravo, "Bravo", 1, 2, 1)], now + 20);
    w.clear();
    w.chat(ALPHA, &alice, "!season");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.starts_with("Season 1 (Winter), ") && told.contains(" old, until faculty end it: Red 1, Blue 0."), "{told}");
    w.clear();
    w.chat(ALPHA, &fac, "!endseason");
    assert_eq!(w.told_all(ALPHA, &fac), "Season 1 (Winter) is over.");
    assert!(stats::seasons::current(w.db.conn()).unwrap().is_none());
    assert!(w.has_log("Season 1 (Winter) is over (Faculty): Red 1, Blue 0"), "{:?}", w.logs);
    w.clear();
    w.chat(ALPHA, &fac, "!endseason");
    assert_eq!(w.told_all(ALPHA, &fac), "No season is running.");
}

#[test]
fn a_season_given_a_length_ends_by_itself_at_its_time() {
    let (mut w, fac, _) = faculty_and_alpha();
    w.chat(ALPHA, &fac, "!newseason Spring 30d");
    assert_eq!(w.told_all(ALPHA, &fac), "Season 1 (Spring) has begun, for 30 days.");
    let season = stats::seasons::current(w.db.conn()).unwrap().expect("a season");
    assert_eq!(season.ends.map(|ends| ends - season.started), Some(30 * 86_400));
    w.clear();
    w.chat(ALPHA, &fac, "!season");
    assert!(w.told_all(ALPHA, &fac).contains(", ends in 29 days 23 hours: Red 0, Blue 0."), "{}", w.told_all(ALPHA, &fac));
    // Its end is the service's look once a minute (`stats::seasons::end_if_due`, tested in `crates/stats`)
    let ended = stats::seasons::end_if_due(w.db.conn(), season.ends.unwrap()).unwrap().expect("ended");
    assert_eq!(ended.ended_by.as_deref(), Some(stats::seasons::TIME_RAN_OUT));
}

#[test]
fn a_new_season_ends_the_one_running_and_its_length_is_said_as_typed() {
    let (mut w, fac, _) = faculty_and_alpha();
    w.chat(ALPHA, &fac, "!newseason");
    assert_eq!(w.told_all(ALPHA, &fac), "Season 1 has begun: it runs until faculty type !endseason.", "named once (5.10)");
    w.clear();
    w.chat(ALPHA, &fac, "!newseason The Long Cold Winter Of Our Discontent Is Here At Last 2w");
    assert_eq!(
        w.told_all(ALPHA, &fac),
        "Season 1 is over. Season 2 (The Long Cold Winter Of Our Discontent I) has begun, for 2 weeks.",
        "a name of 40 characters at most"
    );
    assert!(w.has_log("Season 1 is over (Faculty): Red 0, Blue 0"), "{:?}", w.logs);
    w.clear();
    w.chat(ALPHA, &fac, "!newseason 7d");
    assert_eq!(w.told_all(ALPHA, &fac), "Season 2 is over. Season 3 has begun, for 7 days.");
}

#[test]
fn a_season_of_no_time_is_refused_and_none_begins() {
    let (mut w, fac, _) = faculty_and_alpha();
    w.chat(ALPHA, &fac, "!newseason Winter 0d");
    assert_eq!(w.told_all(ALPHA, &fac), "0d lasts no time: give a time like 30m, or none.");
    w.clear();
    w.chat(ALPHA, &fac, "!newseason Winter 99999999999999w");
    assert!(w.told_all(ALPHA, &fac).contains("longer than anything can be kept"), "{}", w.told_all(ALPHA, &fac));
    assert!(stats::seasons::current(w.db.conn()).unwrap().is_none());
}

#[test]
fn a_past_season_by_its_number_and_between_seasons_the_one_just_ended_says_its_over() {
    let (mut w, fac, alice) = faculty_and_alpha();
    w.chat(ALPHA, &fac, "!newseason Winter");
    w.advance(3 * 86_400);
    w.chat(ALPHA, &fac, "!endseason");
    w.advance(86_400);
    w.clear();
    w.chat(ALPHA, &alice, "!season");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.starts_with("Season 1 (Winter), over after 3 days") && told.ends_with(": Red 0, Blue 0."), "{told}");
    w.chat(ALPHA, &fac, "!newseason Spring");
    w.clear();
    w.chat(ALPHA, &alice, "!season #1");
    assert!(w.told_all(ALPHA, &alice).starts_with("Season 1 (Winter), over after 3 days"), "{}", w.told_all(ALPHA, &alice));
    w.clear();
    w.chat(ALPHA, &alice, "!season 9");
    assert_eq!(w.told_all(ALPHA, &alice), "There's no season 9: !season alone says the one running.");
    w.clear();
    w.chat(ALPHA, &alice, "!season 1234567");
    assert_eq!(w.told_all(ALPHA, &alice), "There's no season 1234567: !season alone says the one running.", "7.7");
}

#[test]
fn the_seasons_are_one_for_every_server() {
    let (mut w, fac, _) = faculty_and_alpha();
    let bravo = id('d');
    w.server(BRAVO);
    w.join(BRAVO, 2, "Bravo", &bravo);
    w.chat(ALPHA, &fac, "!newseason Winter");
    w.chat(BRAVO, &bravo, "!season");
    assert!(w.told_all(BRAVO, &bravo).starts_with("Season 1 (Winter), "), "{}", w.told_all(BRAVO, &bravo));
}
