//! The stats the Python exporter brings over (`crates/db/tests/fixtures/python-export.db`, written by
//! `supervisor/engine/huragok/updates/rustdb.py` from a made-up install), read with this crate's own code: the
//! worked-out rows of games older than the raw reports, the raw reports with their stand-ins turned back into IDs with
//! `secrets.standin_key`, and a kill feed whose report has gone.

use std::collections::HashMap;
use std::path::PathBuf;

use db::Db;
use stats::boards::{Board, Period, Reading, board, card};
use stats::kills::feed;
use stats::store::{catch_up, python_reports, rebuild};

const ALICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NOW: i64 = 1_800_000_000; // the made-up install's "now"

fn opened(name: &str) -> (PathBuf, Db) {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../db/tests/fixtures/python-export.db");
    let dir = std::env::temp_dir().join(format!("huragok-stats-export-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huragok.db");
    std::fs::copy(source, &path).unwrap();
    (dir, Db::open(&path).unwrap())
}

#[test]
fn the_exporters_stats_read_with_the_stats_code() {
    let (dir, db) = opened("read");
    let c = db.conn();
    assert_eq!(python_reports(c).unwrap(), Some((1, 1)), "the exporter's raw report is its first and last");
    assert_eq!(catch_up(c).unwrap(), 0, "every report it brought is in the stats already");
    let alice = card(c, ALICE, &HashMap::new(), 3).unwrap().expect("Alice's games came over");
    assert_eq!((alice.games, alice.wins, alice.kills), (3, 3, 36));
    assert_eq!(alice.official.as_ref().map(|o| o.title.as_str()), Some("Sergeant"));
    let kills = board(c, &Board::of("kills", Period::All), &Reading::at(NOW)).unwrap();
    assert_eq!(kills[0].player_id, ALICE);
    let game_2: i64 = c.query_row("SELECT id FROM games WHERE game_id = 'game-2'", [], |r| r.get(0)).unwrap();
    assert_eq!(feed(c, game_2).unwrap().unwrap()[0].killer, "Alice", "a feed whose raw report has gone");
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_rebuild_reads_the_exporters_reports_through_their_stand_ins() {
    let (dir, db) = opened("rebuild");
    let c = db.conn();
    let players_before: i64 = c.query_row("SELECT count(*) FROM players", [], |r| r.get(0)).unwrap();
    let done = rebuild(c).unwrap();
    assert_eq!((done.reports, done.games), (1, 1));
    let who: String = c
        .query_row(
            "SELECT pl.player_id FROM game_players p JOIN players pl ON pl.id = p.player JOIN games g ON g.id = p.game WHERE g.game_id = 'game-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(who, ALICE, "the stand-in turned back into Alice's ID");
    let after: i64 = c.query_row("SELECT count(*) FROM players", [], |r| r.get(0)).unwrap();
    assert_eq!(after, players_before, "nobody new: no stand-in taken for a player");
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}
