//! Event rules, the next round (`design/event-rules-next.md`, built from 29 December 2026), through Vergil with its
//! test consoles: a rule's kick (logged, never moderation acting on it), the safeties, marks and OTHERWISE (the rules
//! make the limits: the kick-vote wars rule), chat, counters, and what a join is to Huragok.

use serde_json::json;
use vergil::event_rules::{Change, Condition, Counter, CounterOf, EventRule, Reset, Someone, Step, Trigger, Where, Whom, lines};
use vergil::{Book, Rank, RuleAnswer, RuleBy, RuleEdit};

use crate::world::*;

/// A rule kept and switched on (a rule that kicks or mutes is made off, to be tried first: safety 3), then read again
/// by Vergil.
fn keep_on(w: &mut World, rule: EventRule) -> i64 {
    let book = Book::new(w.db.conn());
    let id = book.save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    book.set_event_rule_on(id, true, "Host", w.now()).unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.reload(&cx);
    id
}

/// An editor's request, as the host.
fn edit(w: &mut World, edit: RuleEdit) -> RuleAnswer {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let answer = w.vergil.rule_edit(&cx, edit, &RuleBy::host(), &[]);
    w.settle();
    answer
}

/// Each run of a rule's result, oldest first.
fn results(w: &World, rule: i64) -> Vec<String> {
    let mut s = w.db.conn().prepare("SELECT result FROM event_rule_runs WHERE rule = ?1 ORDER BY id").unwrap();
    s.query_map([rule], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// The John Halo rule, as the plan writes it: the real one is `id('b')`.
fn john_halo() -> EventRule {
    let mut rule = EventRule::new("Not the real John Halo", Trigger::Join, vec![Step::Kick { reason: "You are not the real John Halo, change your name".into() }]);
    rule.only_if = vec![Condition::NameIs { name: "John Halo".into() }, Condition::Not { condition: Box::new(Condition::PlayerId { ids: vec![id('b')] }) }];
    rule.cooldown = 0;
    rule
}

#[test]
fn the_john_halo_rule_kicks_the_wrong_one_keeps_nobody_out_and_moderation_never_acts_on_it() {
    let mut w = World::new();
    w.server(ALPHA);
    // Made from its lines, as the terminal and Discord write it
    let names = vergil::event_rules::Names::default();
    let only_if = lines::conditions(&format!("name_is John Halo\nnot player_id {}", id('b')), &names).unwrap();
    assert_eq!(only_if, john_halo().only_if);
    // A new rule that kicks starts off (safety 3)
    let book = Book::new(w.db.conn());
    let off = book.save_event_rule(&john_halo(), "Host", w.now()).unwrap().unwrap();
    let (rules, _) = book.event_rules().unwrap();
    assert!(!rules.iter().find(|r| r.id == off).unwrap().on, "made off, to be tried first");
    book.remove_event_rule(off).unwrap();
    let rule = keep_on(&mut w, john_halo());

    // The wrong John Halo: kicked with `0` (nobody kept out), by Huragok, the reason as written
    w.join(ALPHA, 1, "john halo", &id('a'));
    let kicks = w.sent_word(ALPHA, "kick");
    assert_eq!(kicks.len(), 1);
    assert_eq!(kicks[0].args, [id('a'), "0".to_owned(), "You are not the real John Halo, change your name".to_owned()]);
    assert_eq!(kicks[0].by.as_deref(), Some("Vergil"));
    // Logged as a rule's, once (the server's own kick event that came back is Huragok's echo), and nothing else
    let rows: Vec<(String, String, String, Option<i64>)> = {
        let mut s = w.db.conn().prepare("SELECT kind, source, reason, duration FROM actions ORDER BY id").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(rows, [("kick".to_owned(), "rule".to_owned(), "removed by rule “Not the real John Halo”: You are not the real John Halo, change your name".to_owned(), None)]);
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "no strike");
    assert_eq!(w.count("SELECT count(*) FROM standing"), 0, "nothing in force, nothing kept off");
    assert!(results(&w, rule)[0].starts_with("kick john halo on Alpha: done"), "{:?}", results(&w, rule));

    // The server counts even a kick that keeps nobody out on its own kick timer (R1): a pardon sets it back, as they had
    // no other kick there (the host: "pardon when clean")
    assert_eq!(w.sent_word(ALPHA, "pardon").len(), 1);
    // They can come straight back, and are kicked again until the name changes
    w.join(ALPHA, 1, "John Halo", &id('a'));
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 2, "kicked again: nothing kept them out, nothing held the rule back");
    w.join(ALPHA, 1, "Not John", &id('a'));
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 2, "a new name: stays");

    // The real one, and someone whose name only holds the words
    w.join(ALPHA, 2, "John Halo", &id('b'));
    w.join(ALPHA, 3, "John Halo Jr", &id('c'));
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 2);

    // Someone a moderator kicked an hour ago: the rule's kick counts on the timer, never wiping the moderator's
    w.join(ALPHA, 5, "Eve", &id('e'));
    w.event(ALPHA, "kick", json!({"id": id('e'), "name": "Eve", "by": "Mod (RCON)", "reason": "spam", "seconds": 600}));
    w.advance(3600);
    let pardons = w.sent_word(ALPHA, "pardon").len();
    w.join(ALPHA, 5, "John Halo", &id('e'));
    let rule_kicks = |w: &World, who: char| w.sent_word(ALPHA, "kick").iter().filter(|l| l.args[0] == id(who) && l.args.get(1).map(String::as_str) == Some("0")).count();
    assert_eq!(rule_kicks(&w, 'e'), 1, "kicked by the rule");
    assert_eq!(w.sent_word(ALPHA, "pardon").len(), pardons, "not clean: no pardon");
    assert!(w.has_log("counts on Alpha's own kick timer"));
    // Staff named so: never kicked by a rule (safety 1), and the run says why
    w.rank(&id('d'), "John Halo", "moderator");
    w.join(ALPHA, 4, "John Halo", &id('d'));
    assert_eq!(rule_kicks(&w, 'd'), 0);
    assert!(results(&w, rule).last().unwrap().contains("is staff, and a rule never acts on staff"), "{:?}", results(&w, rule));
}

#[test]
fn a_rule_that_kicks_or_mutes_needs_a_condition_about_the_player_and_its_trigger_carries_whom_it_reads() {
    let bare = EventRule::new("Empty the server", Trigger::Join, vec![Step::Kick { reason: "bye".into() }]);
    assert!(bare.clone().checked().unwrap_err().contains("needs a condition about the player"), "WHEN join THEN kick alone");
    let mut chance = bare.clone();
    chance.only_if.push(Condition::Chance { percent: 50 });
    assert!(chance.checked().is_err(), "a chance isn't about the player");
    let mut named = bare;
    named.only_if.push(Condition::Not { condition: Box::new(Condition::NameHas { words: "guest".into() }) });
    assert!(named.checked().is_ok(), "a `not` about the player is about the player");
    let mut target = EventRule::new("t", Trigger::Join, vec![Step::Say { to: Where::Here, text: "x".into(), color: None }]);
    target.only_if.push(Condition::TargetRank { rank: Rank::Member, or_above: true });
    assert!(target.checked().unwrap_err().contains("a join trigger has no target"));
    let mut nested = EventRule::new("n", Trigger::Join, vec![Step::Say { to: Where::Here, text: "x".into(), color: None }]);
    nested.only_if.push(Condition::AnyOf { conditions: vec![Condition::FirstTime, Condition::AnyOf { conditions: vec![Condition::Linked, Condition::Alive] }] });
    assert!(nested.checked().unwrap_err().contains("one level"));
    let mut twice = EventRule::new("n", Trigger::Join, vec![Step::Say { to: Where::Here, text: "x".into(), color: None }]);
    twice.only_if.push(Condition::Not { condition: Box::new(Condition::Not { condition: Box::new(Condition::Linked) }) });
    assert!(twice.checked().unwrap_err().contains("not not"));
}

/// The host's two limits as one rule (the plan's worked example): no revenge kick votes, no second kick vote on the
/// same player for a while.
fn kick_vote_wars() -> EventRule {
    let names = vergil::event_rules::Names::default();
    let mut rule = EventRule::new("Kick vote wars", lines::trigger("vote kick").unwrap(), Vec::new());
    rule.only_if = lines::conditions("any_of\nor marked kick_voted_by player+target\nor marked kick_voted player+target", &names).unwrap();
    let (then, otherwise) = lines::then_and_otherwise(
        "cancel_vote\ntell_player: You can't call a kick vote on {target} yet ({left} left).\notherwise: mark kick_voted player+target 1h\notherwise: mark kick_voted_by target+player 30m",
        &names,
    )
    .unwrap();
    rule.then = then;
    rule.otherwise = otherwise;
    rule
}

#[test]
fn the_kick_vote_wars_rule_makes_the_limits_with_marks_and_otherwise() {
    let mut w = World::new();
    w.server(ALPHA);
    let rule = kick_vote_wars().checked().unwrap();
    assert_eq!(rule.otherwise, [
        Step::Mark { mark: "kick_voted".into(), whom: Whom::pair(Someone::Player, Someone::Target), seconds: Some(3600), here: false },
        Step::Mark { mark: "kick_voted_by".into(), whom: Whom::pair(Someone::Target, Someone::Player), seconds: Some(1800), here: false },
    ]);
    let id_rule = keep_on(&mut w, rule);
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    w.join(ALPHA, 3, "Cy", &id('c'));
    // Ann's first kick vote on Bo: nothing held it back, so OTHERWISE records it
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo"}));
    assert!(w.sent_word(ALPHA, "cancelvote").is_empty());
    assert_eq!(w.count("SELECT count(*) FROM rule_marks"), 2, "both marks, on every server");
    assert!(results(&w, id_rule)[0].starts_with("OTHERWISE: mark kick_voted on aaaaaaaa about bbbbbbbb for 1h: marked"), "{:?}", results(&w, id_rule));
    // Ann again on Bo: cancelled, and told how long is left
    w.advance(60);
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 1);
    assert_eq!(w.told(ALPHA, &id('a')), ["You can't call a kick vote on Bo yet (59 minutes left)."]);
    // Bo's revenge on Ann: cancelled too (the second mark)
    w.event(ALPHA, "vote", json!({"caller": "Bo", "state": "called", "subject": "kick Ann"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 2);
    // Cy on Bo: Cy has no mark, so it stands, and is recorded
    w.event(ALPHA, "vote", json!({"caller": "Cy", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 2);
    // The editors see each mark, whom it's on and about, and how long it has left; one is lifted by hand
    let view = edit(&mut w, RuleEdit::List).view.unwrap();
    assert_eq!(view.marks_kept, 4);
    let shown: Vec<(String, String, String, Option<i64>)> = view.marks.iter().map(|m| (m.mark.clone(), m.player_name.clone(), m.about_name.clone(), m.left)).collect();
    assert!(shown.contains(&("kick_voted".into(), "Ann".into(), "Bo".into(), Some(3540))), "{shown:?}");
    assert!(shown.contains(&("kick_voted".into(), "Cy".into(), "Bo".into(), Some(3600))), "{shown:?}");
    let lifted = edit(&mut w, RuleEdit::Unmark { mark: "kick_voted".into(), player: id('c'), about: id('b'), server: 0 });
    assert!(lifted.ok, "{}", lifted.message);
    assert_eq!(lifted.view.unwrap().marks_kept, 3);
    assert!(!edit(&mut w, RuleEdit::Unmark { mark: "kick_voted".into(), player: id('c'), about: id('b'), server: 0 }).ok, "gone already");
    w.event(ALPHA, "vote", json!({"caller": "Cy", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 2, "lifted: Cy may vote again");
    // Half an hour on, Bo may vote on Ann; an hour on, Ann may vote on Bo again
    w.advance(30 * 60);
    w.event(ALPHA, "vote", json!({"caller": "Bo", "state": "called", "subject": "kick Ann"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 2, "the revenge mark ran out");
    w.advance(30 * 60);
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 2, "the hour's up");
}

#[test]
fn a_vote_against_a_name_two_players_share_marks_nobody_and_says_why() {
    let mut w = World::new();
    w.server(ALPHA);
    let id_rule = keep_on(&mut w, kick_vote_wars());
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    w.join(ALPHA, 3, "Bo", &id('c'));
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.count("SELECT count(*) FROM rule_marks"), 0);
    assert!(results(&w, id_rule)[0].contains("isn't one player Huragok can name here"), "{:?}", results(&w, id_rule));
}

#[test]
fn a_votes_tag_tells_two_players_of_one_name_apart_by_their_engine_number() {
    // 0.10.15 names a vote's target "<name> (<tag>)", the tag the first hex digits of their engine_id (R15)
    let mut w = World::new();
    w.server(ALPHA);
    let id_rule = keep_on(&mut w, kick_vote_wars());
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2673, "Bo", &id('b')); // engine 2673 = 0xa71
    w.join(ALPHA, 4015, "Bo", &id('c')); // engine 4015 = 0xfaf
    w.refresh(ALPHA);
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo (A71)"}));
    let about: String = w.db.conn().query_row("SELECT about FROM rule_marks WHERE name = 'kick_voted'", [], |r| r.get(0)).unwrap();
    assert_eq!(about, id('b'), "the Bo tagged A71: {:?}", results(&w, id_rule));
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo (A71)"}));
    assert!(w.told(ALPHA, &id('a'))[0].starts_with("You can't call a kick vote on Bo yet"), "{{target}} without the tag: {:?}", w.told(ALPHA, &id('a')));
}

#[test]
fn a_chat_trigger_catches_whole_words_however_disguised_and_never_strikes() {
    let mut w = World::new();
    w.server(ALPHA);
    let rule = EventRule::new("GG", Trigger::Chat { words: vec!["gg".into(), "good game".into()], channel: None }, vec![Step::Say { to: Where::Here, text: "{words} {player}!".into(), color: None }]);
    let id_rule = keep_on(&mut w, rule);
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.chat(ALPHA, &id('a'), "G G everyone");
    w.chat(ALPHA, &id('a'), "eggs for breakfast");
    w.chat(ALPHA, &id('a'), "!help");
    assert_eq!(w.said(ALPHA), ["gg Ann!"], "a word is caught whole, a command isn't chat");
    assert_eq!(results(&w, id_rule).len(), 1);
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0);
}

#[test]
fn a_counter_counts_per_player_its_value_is_a_placeholder_and_reaching_a_number_fires_a_rule() {
    let mut w = World::new();
    w.server(ALPHA);
    let visits = Counter { name: "joins_here".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Never };
    let counting = EventRule::new(
        "Count joins",
        Trigger::Join,
        vec![Step::Count { counter: visits.clone(), change: Change::By(1) }, Step::TellPlayer { text: "Join number {count:joins_here}.".into() }],
    );
    keep_on(&mut w, counting);
    let mut third = EventRule::new("Third time", Trigger::Counter { counter: visits.clone(), value: 3 }, vec![Step::Say { to: Where::Here, text: "{player}'s third time here!".into(), color: None }]);
    third.cooldown = 0;
    keep_on(&mut w, third);
    // Another rule naming it another way can't be kept
    let mut other = EventRule::new("Other", Trigger::Join, vec![Step::Count { counter: Counter { reset: Reset::Daily, ..visits.clone() }, change: Change::By(1) }]);
    other.cooldown = 0;
    let refused = Book::new(w.db.conn()).save_event_rule(&other, "Host", w.now()).unwrap().unwrap_err();
    assert!(refused.contains("a counter is counted one way in every rule"), "{refused}");
    for _ in 0..3 {
        w.join(ALPHA, 1, "Ann", &id('a'));
        w.leave(ALPHA, 1);
    }
    w.join(ALPHA, 2, "Bo", &id('b'));
    assert_eq!(w.told(ALPHA, &id('a')), ["Join number 1.", "Join number 2.", "Join number 3."], "the told value is the one just counted");
    assert_eq!(w.said(ALPHA), ["Ann's third time here!"]);
    assert_eq!(w.told(ALPHA, &id('b')), ["Join number 1."], "each player their own");
    let (value, period): (i64, String) = w.db.conn().query_row("SELECT value, period FROM rule_counters WHERE player = ?1", [id('a')], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((value, period.as_str()), (3, ""));
}

#[test]
fn a_first_visit_a_return_after_days_and_a_new_name_each_fire_their_rules() {
    let mut w = World::new();
    w.server(ALPHA);
    let say = |text: &str| vec![Step::Say { to: Where::Here, text: text.into(), color: None }];
    keep_on(&mut w, EventRule::new("First", Trigger::FirstJoin, say("First time, {player}!")));
    keep_on(&mut w, EventRule::new("Back", Trigger::BackAfter { days: 2 }, say("Back after a while, {player}.")));
    keep_on(&mut w, EventRule::new("New name", Trigger::NewName, say("New name: {player}.")));
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(w.said(ALPHA), ["First time, Ann!"]);
    w.leave(ALPHA, 1);
    w.advance(86_400);
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(w.said(ALPHA).len(), 1, "a day away, the same name: nothing");
    w.leave(ALPHA, 1);
    w.advance(3 * 86_400);
    w.join(ALPHA, 1, "Annie", &id('a'));
    assert_eq!(w.said(ALPHA)[1..], ["Back after a while, Annie.", "New name: Annie."]);
}

#[test]
fn a_mute_by_rule_never_shortens_one_and_never_touches_staff() {
    let mut w = World::new();
    w.server(ALPHA);
    let mut rule = EventRule::new("Hush", Trigger::Chat { words: vec!["spam".into()], channel: None }, vec![Step::Mute { silence: vergil::event_rules::Silence::Text, seconds: Some(600), reason: "Hush, {player}".into() }]);
    rule.only_if.push(Condition::PlayerRank { rank: Rank::Player, or_above: false });
    rule.cooldown = 0;
    let id_rule = keep_on(&mut w, rule);
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.chat(ALPHA, &id('a'), "spam");
    let mutes = w.sent_word(ALPHA, "mute");
    assert_eq!(mutes.len(), 1);
    assert_eq!(mutes[0].args, [id('a'), "text".to_owned(), "10m".to_owned(), "Hush, Ann".to_owned()]);
    assert!(w.muted_on(ALPHA, &id('a')));
    w.chat(ALPHA, &id('a'), "spam");
    assert_eq!(w.sent_word(ALPHA, "mute").len(), 1);
    assert!(results(&w, id_rule)[1].contains("muted already"), "{:?}", results(&w, id_rule));
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'mute' AND source = 'rule'"), 1);
}
