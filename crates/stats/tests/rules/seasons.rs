//! Seasons (`tests/servers/test_audit_0_6_1_stats.py`, `tests/discordbot/test_seasons_and_sides.py`,
//! `test_audit_0_6_1_show.py`).

use stats::boards::{Board, Period, Reading, board};
use stats::seasons::{self, TIME_RAN_OUT, named};

use crate::kit::*;

#[test]
fn faculty_start_a_season_and_it_runs_until_ended() {
    let db = database();
    let c = db.conn();
    assert!(seasons::current(c).unwrap().is_none());
    played(c, &usual("before", ENDED - 600)); // before it began
    let started = seasons::start(c, "Winter", None, "Faculty", ENDED - 10).unwrap();
    assert!(started.ended.is_none());
    assert_eq!((started.season.id, started.season.name.as_str(), started.season.ends), (1, "Winter", None), "no end unless one's given");
    played(c, &usual("in-season", ENDED));
    let kills = board(c, &Board::of("kills", Period::Season), &Reading::at(ENDED + 60)).unwrap();
    assert_eq!(kills[0].value, 12.0, "only what's in the season");
    let next = seasons::start(c, "", Some(30 * 86_400), "Faculty", ENDED + 100).unwrap();
    assert_eq!(next.ended.as_ref().map(|s| (s.id, s.ended, s.ended_by.as_deref())), Some((1, Some(ENDED + 100), Some("Faculty"))), "starting one ends the one running");
    assert_eq!(next.season.name, "Season 2");
    assert_eq!(next.season.ends, Some(ENDED + 100 + 30 * 86_400));
    let ended = seasons::end(c, "Faculty", ENDED + 200).unwrap().unwrap();
    assert_eq!(ended.id, 2);
    assert!(seasons::current(c).unwrap().is_none());
    assert!(seasons::end(c, "Faculty", ENDED + 300).unwrap().is_none(), "no season is running");
    assert_eq!(seasons::shown(c).unwrap().unwrap().id, 2, "between seasons, the one just ended");
}

#[test]
fn a_timed_season_ends_at_its_time() {
    // Audit 0.6.1, 1.12: a season with a length ended at the next minute's look, and the games in that minute counted
    // toward it. test_seasons_and_sides.py::test_a_season_given_a_length_ends_by_itself
    let db = database();
    let c = db.conn();
    let ends = ENDED - 30;
    c.execute("INSERT INTO seasons (name, started, ends, started_by) VALUES ('Short', ?1, ?2, 'Faculty')", [ends - 3600, ends]).unwrap();
    assert!(seasons::end_if_due(c, ends - 1).unwrap().is_none(), "not yet");
    let ended = seasons::end_if_due(c, ENDED).unwrap().unwrap();
    assert_eq!((ended.ended, ended.ended_by.as_deref()), (Some(ends), Some(TIME_RAN_OUT)));
    let kept: i64 = c.query_row("SELECT ended FROM seasons", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, ends, "at its time, not this look's");
}

#[test]
fn a_seasons_name_is_said_once() {
    // Audit 0.6.1, 5.10: "Season 1 (Season 1) has begun"
    assert_eq!(named(1, "Season 1"), "Season 1");
    assert_eq!(named(1, "season 1"), "Season 1");
    assert_eq!(named(2, "Winter"), "Season 2 (Winter)");
    assert_eq!(named(3, "  "), "Season 3");
    let db = database();
    let long = "x".repeat(60);
    assert_eq!(seasons::start(db.conn(), &long, None, "Faculty", ENDED).unwrap().season.name.len(), 40, "40 characters at most");
}
