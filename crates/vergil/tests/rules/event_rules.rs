//! Event rules kept in the database (E9, stage 1: `design/rules-engine.md`): saved only once checked and naming
//! servers Huragok has, read back in their order, one that can't be read left out while the others stay, at most 128,
//! moved, turned off and removed, and what each did kept, which is what their limits are read from.

use db::Db;
use vergil::Book;
use vergil::book::{RunHow, RunRow};
use vergil::event_rules::{Condition, EventRule, Scope, Step, Trigger, Where};

fn db_with_servers() -> Db {
    let db = Db::open_in_memory().unwrap();
    db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'Alpha', 0), (2, 'b', 'B', 'Bravo', 0)", []).unwrap();
    db
}

fn reminder(name: &str) -> EventRule {
    let mut rule = EventRule::new(name, Trigger::Every { minutes: 30 }, vec![Step::Say { to: Where::Here, text: "Be kind.".into(), color: None }]);
    rule.only_if.push(Condition::Players { server: None, at_least: 1, at_most: 128 });
    rule
}

#[test]
fn a_rule_is_kept_checked_and_read_back_in_order_with_its_servers() {
    let db = db_with_servers();
    let book = Book::new(db.conn());
    let first = book.save_event_rule(&reminder(" Reminder "), "Host", 100).unwrap().unwrap();
    let mut second = EventRule::new("Welcome", Trigger::Join, vec![Step::TellPlayer { text: "Welcome, {player}!".into() }]);
    second.servers = Scope::Some(vec![2, 1]);
    let second = book.save_event_rule(&second, "Host", 101).unwrap().unwrap();
    let (rules, left) = book.event_rules().unwrap();
    assert!(left.is_empty());
    assert_eq!(rules.iter().map(|r| (r.id, r.name.as_str())).collect::<Vec<_>>(), [(first, "Reminder"), (second, "Welcome")], "tidied, in order");
    assert_eq!(rules[1].servers, Scope::Some(vec![1, 2]));
    assert_eq!(rules[0].servers, Scope::Every);
    assert_eq!((rules[1].cooldown, rules[1].per_hour), (0, 120), "a join is a moment");
    // Changed in place: its id kept, its servers replaced
    let mut changed = rules[1].clone();
    changed.name = "Hello".into();
    changed.servers = Scope::Some(vec![2]);
    assert_eq!(book.save_event_rule(&changed, "Host", 102).unwrap(), Ok(second));
    let (rules, _) = book.event_rules().unwrap();
    assert_eq!((rules[1].name.as_str(), &rules[1].servers), ("Hello", &Scope::Some(vec![2])));
    // A server Huragok doesn't have, a rule that's wrong, one that's gone
    let mut elsewhere = reminder("Elsewhere");
    elsewhere.then.push(Step::Say { to: Where::Server(9), text: "hi".into(), color: None });
    assert_eq!(book.save_event_rule(&elsewhere, "Host", 103).unwrap(), Err("there's no server 9".to_owned()));
    let mut wrong = reminder("Wrong");
    wrong.per_hour = 601;
    assert!(book.save_event_rule(&wrong, "Host", 103).unwrap().is_err());
    let mut gone = reminder("Gone");
    gone.id = 999;
    assert!(book.save_event_rule(&gone, "Host", 103).unwrap().unwrap_err().contains("no rule 999"));
    assert_eq!(book.event_rules().unwrap().0.len(), 2, "nothing half-kept");
}

#[test]
fn a_rule_that_cant_be_read_is_left_out_and_the_others_stay() {
    let db = db_with_servers();
    let book = Book::new(db.conn());
    let good = book.save_event_rule(&reminder("Good"), "Host", 1).unwrap().unwrap();
    let bad = book.save_event_rule(&reminder("Bad"), "Host", 1).unwrap().unwrap();
    let odd = book.save_event_rule(&reminder("Odd"), "Host", 1).unwrap().unwrap();
    // Written by hand (or by a newer Huragok): a kind this one doesn't know, a message out of bounds
    db.conn().execute("UPDATE event_rules SET trigger = '{\"kind\":\"weapon_kill\"}' WHERE id = ?1", [bad]).unwrap();
    db.conn().execute("UPDATE event_rules SET steps = '[{\"kind\":\"say\",\"text\":\"{nope}\"}]' WHERE id = ?1", [odd]).unwrap();
    let (rules, left) = book.event_rules().unwrap();
    assert_eq!(rules.iter().map(|r| r.id).collect::<Vec<_>>(), [good]);
    assert_eq!(left.iter().map(|l| (l.id, l.name.as_str())).collect::<Vec<_>>(), [(bad, "Bad"), (odd, "Odd")]);
    assert!(left[0].why.contains("its trigger can't be read"), "{}", left[0].why);
    assert!(left[1].why.contains("{nope} isn't a placeholder"), "{}", left[1].why);
}

#[test]
fn at_most_128_rules_and_a_list_its_servers_left_empty_is_nowhere() {
    let db = db_with_servers();
    let book = Book::new(db.conn());
    for n in 0..128 {
        book.save_event_rule(&reminder(&format!("R{n}")), "Host", 1).unwrap().unwrap();
    }
    assert!(book.save_event_rule(&reminder("One more"), "Host", 1).unwrap().unwrap_err().contains("128 rules already"));
    let (rules, _) = book.event_rules().unwrap();
    let mut edited = rules[0].clone();
    edited.servers = Scope::Some(vec![1]);
    assert!(book.save_event_rule(&edited, "Host", 2).unwrap().is_ok(), "an edit isn't a new one");
    db.conn().execute("DELETE FROM servers WHERE id = 1", []).unwrap();
    let (rules, _) = book.event_rules().unwrap();
    assert_eq!(rules[0].servers, Scope::Some(Vec::new()), "nowhere, never every server");
    assert!(!rules[0].servers.takes(2));
}

#[test]
fn rules_move_turn_off_and_go_and_what_they_did_stays() {
    let db = db_with_servers();
    let book = Book::new(db.conn());
    let ids: Vec<i64> = ["A", "B", "C"].iter().map(|n| book.save_event_rule(&reminder(n), "Host", 1).unwrap().unwrap()).collect();
    let order = || book.event_rules().unwrap().0.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    assert!(book.move_event_rule(ids[2], true).unwrap());
    assert_eq!(order(), ["A", "C", "B"]);
    assert!(!book.move_event_rule(ids[0], true).unwrap(), "the first goes no higher");
    assert!(book.move_event_rule(ids[0], false).unwrap());
    assert_eq!(order(), ["C", "A", "B"]);
    assert!(book.set_event_rule_on(ids[1], false, "Host", 5).unwrap());
    assert!(!book.event_rules().unwrap().0.iter().find(|r| r.id == ids[1]).unwrap().on);
    let mut edited = book.event_rules().unwrap().0.into_iter().find(|r| r.id == ids[1]).unwrap();
    edited.on = true;
    book.save_event_rule(&edited, "Host", 6).unwrap().unwrap();
    assert!(!book.event_rules().unwrap().0.iter().find(|r| r.id == ids[1]).unwrap().on, "an edit keeps it off: on and off is its own switch");
    let run = |time, how| RunRow { time, rule: ids[0], name: "A".into(), server: Some(1), player: "p1".into(), how, result: "said".into() };
    book.add_event_rule_run(&run(1000, RunHow::Ran)).unwrap();
    book.add_event_rule_run(&run(2000, RunHow::Dry)).unwrap();
    book.add_event_rule_run(&run(3000, RunHow::Test)).unwrap();
    book.add_event_rule_run(&RunRow { server: Some(2), ..run(2500, RunHow::Ran) }).unwrap();
    assert_eq!(book.event_rule_last_fired(ids[0], 1, "p1", 3500).unwrap(), Some(2000), "a test never counts");
    assert_eq!(book.event_rule_last_fired(ids[0], 1, "p2", 3500).unwrap(), None);
    assert_eq!(book.event_rule_fired_since(ids[0], 1, 999, 3500).unwrap(), 2, "each server its own hour (P21)");
    assert_eq!(book.event_rule_fired_since(ids[0], 2, 999, 3500).unwrap(), 1);
    assert!(book.remove_event_rule(ids[0]).unwrap());
    assert!(!book.remove_event_rule(ids[0]).unwrap());
    let runs = book.event_rule_runs(None, 10).unwrap();
    assert_eq!(runs.len(), 4, "what it did stays");
    assert_eq!((runs[0].time, runs[0].how), (3000, RunHow::Test), "newest first");
    let long = RunRow { result: "x".repeat(700), ..run(4000, RunHow::Ran) };
    book.add_event_rule_run(&long).unwrap();
    assert_eq!(book.event_rule_runs(Some(ids[0]), 1).unwrap()[0].result.len(), 600);
}

#[test]
fn a_new_rule_never_takes_a_removed_rules_number_and_its_runs_with_it() {
    let db = db_with_servers();
    let book = Book::new(db.conn());
    let first = book.save_event_rule(&reminder("First"), "Host", 1).unwrap().unwrap();
    let mut greet = EventRule::new("Members back", Trigger::Join, vec![Step::TellPlayer { text: "Welcome back".into() }]);
    greet.cooldown = 600;
    let greet = book.save_event_rule(&greet, "Host", 1).unwrap().unwrap();
    book.add_event_rule_run(&RunRow { time: 1000, rule: greet, name: "Members back".into(), server: Some(1), player: "p1".into(), how: RunHow::Ran, result: "said".into() }).unwrap();
    assert!(book.remove_event_rule(greet).unwrap());
    // The last rule removed: the next one made isn't given its number, so it reads none of its runs
    let mut welcome = EventRule::new("Welcome", Trigger::Join, vec![Step::TellPlayer { text: "Hi".into() }]);
    welcome.cooldown = 600;
    let welcome = book.save_event_rule(&welcome, "Host", 2).unwrap().unwrap();
    assert!(welcome > greet && first < greet, "{first} {greet} {welcome}");
    assert_eq!(book.event_rule_last_fired(welcome, 1, "p1", 1100).unwrap(), None, "no cooldown from another rule");
    assert!(book.event_rule_runs(Some(welcome), 5).unwrap().is_empty());
    assert_eq!(book.event_rule_runs(Some(greet), 5).unwrap().len(), 1, "what the removed one did stays");
}

#[test]
fn a_run_stamped_later_than_now_is_no_cooldown_and_isnt_counted_in_the_hour() {
    // Fired while the clock ran an hour fast; then the clock was put right (a dual-booted or badly synced machine)
    let db = db_with_servers();
    let book = Book::new(db.conn());
    let mut rule = EventRule::new("Members", Trigger::Join, vec![Step::TellPlayer { text: "hi".into() }]);
    rule.cooldown = 600;
    rule.per_hour = 1;
    let id = book.save_event_rule(&rule, "Host", 0).unwrap().unwrap();
    let rule = EventRule { id, ..rule };
    let now = 1_800_000_000;
    let run = RunRow { time: now + 3600, rule: id, name: "Members".into(), server: Some(1), player: "p1".into(), how: RunHow::Ran, result: String::new() };
    book.add_event_rule_run(&run).unwrap();
    let last = book.event_rule_last_fired(id, 1, "p1", now).unwrap();
    let in_hour = book.event_rule_fired_since(id, 1, now - 3600, now).unwrap();
    assert_eq!((last, in_hour), (None, 0));
    assert_eq!(vergil::event_rules::timers::held(&rule, last, in_hour, now), None, "not held back for the hour the clock ran ahead");
    // Once the clock reaches the run, it counts as any other
    let later = now + 3600 + 60;
    let last = book.event_rule_last_fired(id, 1, "p1", later).unwrap();
    let in_hour = book.event_rule_fired_since(id, 1, later - 3600, later).unwrap();
    assert!(vergil::event_rules::timers::held(&rule, last, in_hour, later).unwrap().contains("cooldown of 600 s"));
}

/// A database at schema 10 (an older Rust one, or the Python exporter's after its own migrations) holding these
/// interval messages, opened as Huragok opens one: the rules it reads, and those left out.
fn folded(name: &str, messages: &[(Option<i64>, i64, &str)]) -> (Vec<EventRule>, Vec<vergil::event_rules::LeftOut>) {
    let dir = std::env::temp_dir().join(format!("huragok-vergil-fold-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huragok.db");
    {
        let conn = db::rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for &(number, sql) in db::MIGRATIONS.iter().filter(|(n, _)| *n <= 10) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
        }
        conn.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0)", []).unwrap();
        for (position, (server, every, text)) in messages.iter().enumerate() {
            conn.execute("INSERT INTO interval_messages (server, every, text, position) VALUES (?1, ?2, ?3, ?4)", db::rusqlite::params![server, every, text, position as i64]).unwrap();
        }
    }
    let read = Book::new(Db::open(&path).unwrap().conn()).event_rules().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    read
}

#[test]
fn an_old_message_with_an_invisible_mark_or_too_long_is_folded_into_a_rule_in_force_never_cut() {
    // A left-to-right mark (U+200E), as text pasted from a web page carries, and a bidi control: the Python version
    // said them as they were, and the fold's rule was refused at every load, the group's other messages with it
    let (rules, left) = folded("marks", &[(None, 1800, "Join us on Discord\u{200e}"), (None, 1800, "Be nice\u{202e}"), (None, 1800, "No cheating")]);
    assert!(left.is_empty(), "{left:?}");
    let [Step::SayInTurn { texts, .. }] = rules[0].then.as_slice() else { panic!("{:?}", rules[0].then) };
    assert_eq!(texts, &["Join us on Discord", "Be nice", "No cheating"]);
    // A message over 240 characters (the Python version said any length): split where a word ends, in its place,
    // never cut mid-sentence
    let long = format!("{} the end.", "Read the house rules in our Discord before you play. ".repeat(6));
    let (rules, left) = folded("long", &[(None, 3600, "First"), (None, 3600, long.as_str()), (None, 3600, "Last")]);
    assert!(left.is_empty(), "{left:?}");
    let [Step::SayInTurn { texts, .. }] = rules[0].then.as_slice() else { panic!("{:?}", rules[0].then) };
    assert_eq!(texts.len(), 4, "{texts:?}");
    assert_eq!((texts[0].as_str(), texts[3].as_str()), ("First", "Last"));
    assert_eq!(format!("{} {}", texts[1], texts[2]), long.trim_end(), "every word kept, in order");
}

#[test]
fn a_python_exports_interval_messages_arrive_as_timer_rules_vergil_keeps_in_force() {
    // E9's fold (schema 11): the Python exporter writes schema 1's interval_messages; opened, each is a message of a
    // timer rule that's read back whole, which the event rules' editors list (their own list is retired: decided
    // 4 December 2026)
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../db/tests/fixtures/python-export.db");
    let dir = std::env::temp_dir().join(format!("huragok-vergil-fold-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huragok.db");
    std::fs::copy(&fixture, &path).unwrap();
    let db = Db::open(&path).unwrap();
    let book = Book::new(db.conn());
    let (rules, left) = book.event_rules().unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(rules.iter().map(|r| (r.name.as_str(), r.when.clone(), r.servers.clone())).collect::<Vec<_>>(), [
        ("Interval messages, every 60 minutes, on Alpha", Trigger::Every { minutes: 60 }, Scope::Some(vec![1])),
        ("Interval messages, every 30 minutes", Trigger::Every { minutes: 30 }, Scope::Every),
    ]);
    let listed: Vec<(u32, Option<i64>, Vec<String>)> =
        rules.iter().filter_map(vergil::book::interval_shape).map(|(minutes, server, texts)| (minutes, server, texts.to_vec())).collect();
    assert_eq!(listed, [(60, Some(1), vec!["Alpha only".to_owned()]), (30, None, vec!["Hello from Mombasa".to_owned()])]);
    drop(db);
    std::fs::remove_dir_all(&dir).ok();
}
