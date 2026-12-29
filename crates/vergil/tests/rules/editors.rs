//! The event rules' editors (E9 stage 6, `design/rules-engine.md`): one set of requests every editor sends (the
//! window and `huragok event-rules` as the host, Discord's setup as faculty), each answered with the rules as they are
//! now; the templates, each one saved, checked and tried on a server; the dry run and its "send it once".

use serde_json::json;
use vergil::event_rules::templates::TEMPLATES;
use vergil::event_rules::{Condition, EventRule, RULES_MOST, Scope, Step, Trigger, Where};
use vergil::{Book, Rank, RuleAnswer, RuleBy, RuleEdit};

use crate::world::*;

const STAFF: &str = "123456789012345678";

fn channels() -> Vec<(String, String)> {
    vec![(STAFF.to_owned(), "staff".to_owned())]
}

/// One request, as the host.
fn edit(w: &mut World, edit: RuleEdit) -> RuleAnswer {
    edit_as(w, edit, &RuleBy::host())
}

fn edit_as(w: &mut World, edit: RuleEdit, by: &RuleBy) -> RuleAnswer {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let answer = w.vergil.rule_edit(&cx, edit, by, &channels());
    w.settle();
    answer
}

fn pid(n: u32) -> String {
    format!("{n:064x}")
}

fn names(answer: &RuleAnswer) -> Vec<String> {
    answer.view.as_ref().map(|v| v.rules.iter().map(|r| r.rule.name.clone()).collect()).unwrap_or_default()
}

#[test]
fn every_template_is_saved_checked_read_back_and_tried_on_a_server() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 1, "Ann", &pid(1));
    w.rank(&pid(1), "Ann", "moderator");
    for template in &TEMPLATES {
        let rule = template.rule(template.posts().then_some(STAFF));
        let saved = edit(&mut w, RuleEdit::Save { rule });
        assert!(saved.ok, "{}: {}", template.key, saved.message);
        let id = saved.saved.unwrap();
        let view = saved.view.unwrap();
        let shown = view.rules.iter().find(|r| r.rule.id == id).unwrap();
        assert!(shown.read[0].starts_with("WHEN ") && shown.read.iter().any(|l| l.starts_with("THEN ")), "{}: {:?}", template.key, shown.read);
        let tried = edit(&mut w, RuleEdit::Try { rule: id, server: ALPHA });
        assert!(tried.ok, "{}: {}", template.key, tried.message);
        let said = tried.tried.unwrap().said;
        assert!(!said.is_empty(), "{}", template.key);
        if template.posts() {
            assert!(said.iter().any(|l| l.starts_with("post in #staff: “")), "{}: {said:?}", template.key);
        }
    }
    assert_eq!(edit(&mut w, RuleEdit::List).view.unwrap().rules.len(), TEMPLATES.len());
    assert!(w.said(ALPHA).is_empty() && w.posts.is_empty(), "a dry run sends nothing");
}

#[test]
fn a_rule_reading_uneven_teams_starts_off_and_once_turned_on_the_shuffle_template_shuffles_only_lopsided_teams() {
    // Decided 4 December 2026: added, but never run by itself until it's turned on, once a host has
    // set it right
    let mut w = World::new();
    w.server(ALPHA);
    for n in 1..=6 {
        w.join_on(ALPHA, n, &format!("P{n}"), &pid(n), if n <= 4 { "Red" } else { "Blue" });
    }
    w.refresh(ALPHA);
    let template = vergil::event_rules::templates::find("shuffle-team-games").unwrap();
    // Asked for on (a window's box, a file saying so): made off whatever asked
    let mut rule = template.rule(None);
    rule.on = true;
    let made = edit(&mut w, RuleEdit::Save { rule });
    let id = made.saved.unwrap();
    assert_eq!(
        made.message,
        format!("The event rule “Lopsided teams shuffled as a team game starts” is made (rule {id}), off: a rule that reads uneven teams always starts off, so check its gap, then turn it on.")
    );
    let shown = made.view.unwrap().rules[0].clone();
    assert!(!shown.rule.on);
    assert_eq!(shown.read[3], "AND this server's teams are uneven: the biggest has 2 players or more than the smallest with anyone on");
    let start = |w: &mut World| {
        w.event(ALPHA, "phase", json!({"phase": "no_game"}));
        w.event(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
    };
    start(&mut w);
    assert!(w.sent_word(ALPHA, "shuffle").is_empty(), "off: never by itself");
    // Turned on by the host: Red 4, Blue 2 is 2 apart
    assert!(edit(&mut w, RuleEdit::Switch { rule: id, on: true }).ok);
    start(&mut w);
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1, "lopsided: shuffled");
    // Red 4, Blue 3: within its gap of 2
    w.join_on(ALPHA, 7, "P7", &pid(7), "Blue");
    w.refresh(ALPHA);
    w.advance(61);
    start(&mut w);
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1, "4 against 3 isn't 2 apart");
    // The host sets its gap to 1: a rule changed keeps its on or off
    let mut changed = edit(&mut w, RuleEdit::List).view.unwrap().rules[0].rule.clone();
    for condition in &mut changed.only_if {
        if let Condition::TeamsUneven { gap } = condition {
            *gap = 1;
        }
    }
    let saved = edit(&mut w, RuleEdit::Save { rule: changed });
    assert!(saved.ok && saved.view.unwrap().rules[0].rule.on, "changed, it stays on");
    w.advance(61);
    start(&mut w);
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 2, "4 against 3 is 1 apart");
    // A player the server gives no team (as in a free-for-all): nothing is known to be uneven
    w.join_on(ALPHA, 8, "P8", &pid(8), "");
    w.refresh(ALPHA);
    w.advance(61);
    start(&mut w);
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 2, "someone's team not known: never uneven");
}

#[test]
fn a_rule_is_made_changed_turned_off_moved_and_removed_each_said_and_read_back() {
    let mut w = World::new();
    w.server(ALPHA);
    let made = edit(&mut w, RuleEdit::Save { rule: EventRule::new("Hello", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}".into() }]) });
    assert!(made.ok);
    let hello = made.saved.unwrap();
    assert_eq!(made.message, format!("The event rule “Hello” is made (rule {hello}), on: it fires from now on."));
    assert_eq!(made.view.as_ref().unwrap().rules[0].read[0], "WHEN a player joins, on every server");
    assert_eq!(made.view.as_ref().unwrap().most, RULES_MOST);
    // It fires at once: the editor's save reloads Vergil's rules
    w.join(ALPHA, 2, "Bo", &pid(2));
    assert_eq!(w.told(ALPHA, &pid(2)), ["Hi Bo"]);
    // Refused whole, with why, as a sentence
    let mut bad = EventRule::new("Bad", Trigger::Every { minutes: 5 }, vec![Step::TellPlayer { text: "x".into() }]);
    let refused = edit(&mut w, RuleEdit::Save { rule: bad.clone() });
    assert!(!refused.ok && refused.message == "Not saved: THEN: tell_player needs a player, and a every trigger has none.", "{}", refused.message);
    bad.then = vec![Step::Say { to: Where::Server(99), text: "x".into(), color: None }];
    assert_eq!(edit(&mut w, RuleEdit::Save { rule: bad }).message, "Not saved: there's no server 99.");
    // A second, changed in place keeping its id
    let other = edit(&mut w, RuleEdit::Save { rule: EventRule::new("Second", Trigger::GameEnd, vec![Step::Say { to: Where::Here, text: "gg".into(), color: None }]) }).saved.unwrap();
    let mut changed = edit(&mut w, RuleEdit::List).view.unwrap().rules[1].rule.clone();
    changed.name = "Good game".into();
    changed.only_if.push(Condition::Players { server: None, at_least: 2, at_most: 16 });
    let saved = edit(&mut w, RuleEdit::Save { rule: changed });
    assert_eq!((saved.saved, saved.message.as_str()), (Some(other), "The event rule “Good game” is saved."));
    assert_eq!(saved.view.unwrap().rules[1].read[1], "ONLY IF 2 to 16 players are on this server");
    // Moved, off, removed
    assert_eq!(edit(&mut w, RuleEdit::Move { rule: other, up: true }).message, "“Good game” is now above “Hello”.");
    assert_eq!(edit(&mut w, RuleEdit::Move { rule: other, up: true }).message, "“Good game” is first already.");
    assert_eq!(names(&edit(&mut w, RuleEdit::List)), ["Good game", "Hello"]);
    assert_eq!(edit(&mut w, RuleEdit::Switch { rule: hello, on: false }).message, "“Hello” is off: it's kept, and fires no more until it's on again.");
    w.join(ALPHA, 3, "Cy", &pid(3));
    assert!(w.told(ALPHA, &pid(3)).is_empty(), "off: never fires");
    let removed = edit(&mut w, RuleEdit::Remove { rule: hello });
    assert_eq!(removed.message, "“Hello” is removed. What it did stays in its runs, for 30 days.");
    assert_eq!(names(&removed), ["Good game"]);
    assert_eq!(removed.view.unwrap().runs.iter().filter(|r| r.rule == hello).count(), 1, "its run stays");
    assert!(!edit(&mut w, RuleEdit::Remove { rule: hello }).ok);
    assert!(w.lines.iter().any(|(kind, text)| kind == "rule" && text == &format!("Host made the event rule Hello (rule {hello})")), "{:?}", w.lines);
}

#[test]
fn only_faculty_and_the_host_edit_and_the_most_rules_is_kept() {
    let mut w = World::new();
    w.server(ALPHA);
    let admin = RuleBy { name: "Alice".into(), rank: Rank::Admin, member: Some("1".into()) };
    let refused = edit_as(&mut w, RuleEdit::List, &admin);
    assert!(!refused.ok && refused.message == "Editing event rules is for faculty." && refused.view.is_none());
    let faculty = RuleBy { name: "Fay".into(), rank: Rank::Faculty, member: Some("2".into()) };
    let made = edit_as(&mut w, RuleEdit::Save { rule: EventRule::new("By faculty", Trigger::Full, vec![Step::Shuffle]) }, &faculty);
    assert!(made.ok, "{}", made.message);
    assert!(w.lines.iter().any(|(_, text)| text.starts_with("Fay (from Discord) made the event rule By faculty")), "{:?}", w.lines);
    for n in 1..RULES_MOST {
        let rule = EventRule::new(&format!("Rule {n}"), Trigger::Full, vec![Step::Shuffle]);
        assert!(Book::new(w.db.conn()).save_event_rule(&rule, "Host", 0).unwrap().is_ok());
    }
    let one_more = edit(&mut w, RuleEdit::Save { rule: EventRule::new("One more", Trigger::Full, vec![Step::Shuffle]) });
    assert_eq!(one_more.message, "Not saved: there are 128 rules already, the most there can be: remove one first.");
}

#[test]
fn a_dry_run_is_sent_once_as_a_test_run_and_is_gone_after() {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let mut rule = EventRule::new("Full", Trigger::Full, vec![Step::Say { to: Where::Every, text: "{server} is full".into(), color: None }, Step::Post { channel: STAFF.into(), text: "{server} full".into() }]);
    rule.servers = Scope::Some(vec![ALPHA]);
    rule.per_hour = 1;
    let id = edit(&mut w, RuleEdit::Save { rule }).saved.unwrap();
    let tried = edit(&mut w, RuleEdit::Try { rule: id, server: ALPHA });
    let tried = tried.tried.unwrap();
    assert_eq!(tried.said, ["say on Alpha: “Alpha is full”", "say on Bravo: “Alpha is full”", "post in #staff: “Alpha full”"]);
    assert_eq!(tried.server_name, "Alpha");
    assert!(w.said(ALPHA).is_empty());
    let sent = edit(&mut w, RuleEdit::Send { trial: tried.trial });
    assert_eq!(sent.message, "“Full” was sent once on Alpha, as a test run: it never counts toward its limits.");
    assert_eq!(w.said(ALPHA), ["Alpha is full"]);
    assert_eq!(w.said(BRAVO), ["Alpha is full"]);
    assert_eq!(w.posts.len(), 1);
    assert_eq!(sent.view.unwrap().runs[0].how, "test");
    let again = edit(&mut w, RuleEdit::Send { trial: tried.trial });
    assert!(!again.ok && again.message.starts_with("That dry run has gone"), "once at most");
    // Kept 15 minutes
    let later = edit(&mut w, RuleEdit::Try { rule: id, server: ALPHA }).tried.unwrap();
    w.advance(16 * 60);
    assert!(edit(&mut w, RuleEdit::Send { trial: later.trial }).message.starts_with("That dry run has gone"));
    // A server whose console isn't up can't be tried
    w.disconnect(BRAVO);
    assert_eq!(edit(&mut w, RuleEdit::Try { rule: id, server: BRAVO }).message, "Not tried: Bravo's console isn't connected: a dry run needs who's on and what it plays.");
}
