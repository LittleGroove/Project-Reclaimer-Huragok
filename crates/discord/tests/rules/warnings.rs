//! Notes and flags as staff read them: listed, a note that runs out, taken away by its number, two of a name picked
//! between and never guessed, a flag the host doesn't watch for staying quiet. The Python version's
//! test_notes_and_flags.py and test_answers_go.py.

use discord::fake;

use crate::world::*;

fn notes_on() -> World {
    World::with(&[("notes.enabled", "true"), ("commands.enabled", "true"), ("feed.audit.enabled", "true")])
}

fn slash(w: &mut World, who: &str, name: &str, sub: &str, options: &[(&str, &str)]) -> String {
    let typed = w.fake.slash(who, name, Some(sub), options);
    let typed = w.interact(typed);
    w.fake.answer_text(&typed)
}

#[test]
fn flags_can_be_listed_with_why() {
    let mut w = notes_on();
    w.join(ALPHA, 3, "Alice", &id('a'));
    let who = id('a');
    assert!(slash(&mut w, fake::MOD, "flag", "list", &[("player", &who)]).contains("no flags"));
    slash(&mut w, fake::MOD, "flag", "set", &[("player", &who), ("flag", "watch"), ("why", "spawn killing")]);
    let shown = slash(&mut w, fake::PROBATION, "flag", "list", &[("player", &who)]);
    assert!(shown.contains("**watch**: spawn killing"), "any staff may look: {shown}");
    let refused = slash(&mut w, fake::PROBATION, "flag", "clear", &[("player", &who), ("flag", "watch")]);
    assert!(refused.contains("takes a moderator"), "{refused}");
    assert_eq!(w.count("SELECT COUNT(*) FROM flags"), 1);
    w.nothing_refused();
}

#[test]
fn notes_last_until_their_time_newest_first_and_go_with_their_number() {
    let mut w = notes_on();
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let alice = id('a');
    let first = slash(&mut w, fake::MOD, "note", "add", &[("player", &alice), ("text", "seen spawn killing")]);
    assert!(first.starts_with("Noted on") && first.contains("note 1."), "kept for good unless it says: {first}");
    w.advance(2);
    let lasting = slash(&mut w, fake::MOD, "note", "add", &[("player", &alice), ("text", "for now"), ("days", "7")]);
    assert!(lasting.contains("for 7 days"), "{lasting}");
    let expires: i64 = w.db.conn().query_row("SELECT expires FROM notes WHERE text = 'for now'", [], |r| r.get(0)).unwrap();
    assert!((expires - w.now() - 7 * 86_400).abs() <= 5, "a week from now");
    w.advance(2);
    slash(&mut w, fake::ADMIN, "note", "add", &[("player", &alice.to_uppercase()), ("text", "said sorry")]);
    slash(&mut w, fake::MOD, "note", "add", &[("player", &id('b')), ("text", "someone else's")]);
    let listed = slash(&mut w, fake::MOD, "note", "list", &[("player", &alice)]);
    let order: Vec<usize> = ["said sorry", "for now", "seen spawn killing"].iter().map(|t| listed.find(t).unwrap_or_else(|| panic!("{t}: {listed}"))).collect();
    assert!(order.windows(2).all(|p| p[0] < p[1]), "newest first: {listed}");
    assert!(!listed.contains("someone else's"), "{listed}");
    // A week on, the note with a time has run out: off their list and off their cards (the answers from before it
    // are left as they are: Discord takes nothing done to one after its 15 minutes)
    w.jump(8 * 86_400);
    let listed = slash(&mut w, fake::MOD, "note", "list", &[("player", &alice)]);
    assert!(!listed.contains("for now") && listed.contains("said sorry"), "{listed}");
    // Taken away by its number, once
    let gone = slash(&mut w, fake::MOD, "note", "remove", &[("number", "1")]);
    assert!(gone.starts_with("Note 1 is gone, from") && gone.contains("Alice"), "{gone}");
    assert!(slash(&mut w, fake::MOD, "note", "remove", &[("number", "1")]).contains("There's no note 1"));
    let listed = slash(&mut w, fake::MOD, "note", "list", &[("player", &alice)]);
    assert!(!listed.contains("seen spawn killing") && listed.contains("said sorry"), "{listed}");
    assert!(slash(&mut w, fake::PROBATION, "note", "remove", &[("number", "3")]).contains("takes a moderator"));
    w.advance(3);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("took a note off")), "on the audit feed: {:?}", w.posts(fake::LOGS));
    w.nothing_refused();
}

#[test]
fn two_players_with_one_name_have_to_be_picked_between() {
    let mut w = notes_on();
    w.join(ALPHA, 3, "Sam", &id('a'));
    w.join(BRAVO, 4, "Sam", &id('b'));
    let which = slash(&mut w, fake::MOD, "note", "add", &[("player", "Sam"), ("text", "which one")]);
    assert!(which.contains("2 players have gone by Sam") && which.contains("aaaaaaaa") && which.contains("bbbbbbbb"), "each by their tag: {which}");
    let nobody = slash(&mut w, fake::MOD, "note", "add", &[("player", "Nobody"), ("text", "who")]);
    assert!(nobody.contains("Nobody here has gone by Nobody"), "{nobody}");
    assert_eq!(w.count("SELECT COUNT(*) FROM notes"), 0, "never a guess");
    w.nothing_refused();
}

#[test]
fn a_flag_the_host_doesnt_watch_for_stays_quiet() {
    let mut w = World::with(&[("feed.watch.enabled", "true"), ("notes.enabled", "true"), ("feed.watch.merge_seconds", "0")]);
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(2);
    w.leave(ALPHA, 3);
    let key: i64 = w.db.conn().query_row("SELECT id FROM players WHERE player_id = ?1", [id('a')], |r| r.get(0)).unwrap();
    w.db.conn().execute("INSERT INTO flags (player, flag, why, by_name, time) VALUES (?1, 'regular', NULL, 'Mod', 0)", [key]).unwrap();
    let before = w.posts(fake::STAFF).len();
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.advance(3);
    let new: Vec<String> = w.posts(fake::STAFF).into_iter().skip(before).collect();
    assert!(!new.iter().any(|p| p.contains("flagged")), "regular isn't in watch_flags: {new:?}");
    w.leave(ALPHA, 3);
    w.db.conn().execute("INSERT INTO flags (player, flag, why, by_name, time) VALUES (?1, 'watch', NULL, 'Mod', 0)", [key]).unwrap();
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.advance(3);
    assert!(w.posts(fake::STAFF).iter().any(|p| p.contains("flagged **watch**")), "a watched one does: {:?}", w.posts(fake::STAFF));
}
