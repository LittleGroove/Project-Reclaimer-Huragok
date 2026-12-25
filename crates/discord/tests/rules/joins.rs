//! The joins feed and the watch list: someone's first join, a regular back after a long time, a new name, someone
//! turned away; and what staff keep an eye out for as someone joins: back soon after a kick, new on a quiet server, a
//! flag on the watch list, a name like staff's, the anti-cheat acting. The Python version's test_feeds.py (joins) and
//! test_staff_tools.py and test_notes_and_flags.py (watch).

use discord::fake;
use serde_json::json;

use crate::world::*;

fn joins_world() -> World {
    World::with(&[("feed.joins.enabled", "true"), ("feed.watch.enabled", "true"), ("notes.enabled", "true"), ("feed.joins.merge_seconds", "0"), ("feed.watch.merge_seconds", "0")])
}

#[test]
fn a_first_join_a_new_name_a_regular_back_and_someone_turned_away_are_the_joins_feeds_and_an_ordinary_join_isnt() {
    let mut w = joins_world();
    w.db.conn().execute("INSERT INTO discord_kinds (kind, post) VALUES ('joins-back', 1)", []).unwrap();
    w.set("feed.joins.returning_days", "30");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    let logs = w.posts(fake::LOGS).join("\n");
    assert!(logs.contains("joined for the first time"), "{logs}");
    w.leave(ALPHA, 4);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    assert_eq!(w.posts(fake::LOGS).iter().filter(|p| p.contains("Bravo") && p.contains("joined")).count(), 1, "an ordinary join isn't news unless asked: {:?}", w.posts(fake::LOGS));
    w.leave(ALPHA, 4);
    w.join(ALPHA, 4, "Bravissimo", &id('b'));
    w.advance(2);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("is back under a new name (last seen as Bravo)")), "{:?}", w.posts(fake::LOGS));
    w.leave(ALPHA, 4);
    w.db.conn().execute("UPDATE players SET last_seen = ?1 WHERE player_id = ?2", db::rusqlite::params![w.now() - 40 * 86_400, id('b')]).unwrap();
    w.join(ALPHA, 4, "Bravissimo", &id('b'));
    w.advance(2);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("is back after a long time away")), "{:?}", w.posts(fake::LOGS));
    w.console(ALPHA, "refused", json!({"id": id('c'), "name": "Charlie", "reason": "banned"}));
    w.advance(2);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("Charlie") && p.contains("was turned away: banned")), "{:?}", w.posts(fake::LOGS));
    w.nothing_refused();
}

#[test]
fn staff_are_told_of_someone_back_soon_after_a_kick_new_on_a_quiet_server_flagged_like_staff_or_caught_by_the_anti_cheat() {
    let mut w = joins_world();
    // New on a quiet server
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("is new here, with only 1 on")), "{:?}", w.posts(fake::LOGS));
    // Back soon after a kick
    w.chat(ALPHA, &id('b'), "hello");
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    let ada = vergil::Member { member: fake::ADMIN.into(), name: "Ada Admin".into(), rank: vergil::Rank::Admin, player: None, server: None };
    w.vergil.discord(&cx, &ada, "kick", &format!("{} 5m spam", id('b')));
    w.settle_vergil();
    w.leave(ALPHA, 4);
    w.jump(6 * 60);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(2);
    let staff = w.posts(fake::STAFF).join("\n");
    assert!(staff.contains("is back,") && staff.contains("after being kicked (Ada Admin"), "{staff}");
    // A flag on the watch list
    let key: i64 = w.db.conn().query_row("SELECT id FROM players WHERE player_id = ?1", [id('c')], |r| r.get(0)).unwrap_or_else(|_| vergil::Book::new(w.db.conn()).player_key(&id('c'), "Charlie", WALL0).unwrap());
    w.db.conn().execute("INSERT INTO flags (player, flag, why, by_name, time) VALUES (?1, 'watch', 'smurf', 'Host', 0)", [key]).unwrap();
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(2);
    assert!(w.posts(fake::STAFF).iter().any(|p| p.contains("flagged **watch**: smurf")), "{:?}", w.posts(fake::STAFF));
    // A name like staff's
    w.rank(&id('d'), "Mo Mod", "moderator");
    w.join(ALPHA, 6, "M0 Mod", &id('e'));
    w.advance(2);
    assert!(w.posts(fake::STAFF).iter().any(|p| p.contains("a name like a member of staff's")), "{:?}", w.posts(fake::STAFF));
    // The anti-cheat acting
    w.console(ALPHA, "kick", json!({"id": id('e'), "name": "M0 Mod", "by": "anti-cheat", "reason": "speed"}));
    w.advance(2);
    assert!(w.posts(fake::STAFF).iter().any(|p| p.contains("The anti-cheat acted on") && p.contains("speed")), "{:?}", w.posts(fake::STAFF));
    w.nothing_refused();
}
