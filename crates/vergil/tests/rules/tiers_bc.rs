//! Event rules, tiers B and C (`design/event-rules-next.md`, built on `design/event-rules-research.md` and the host's
//! answers of 29 December 2026), through Vergil with its test console answering as research R4-R14 saw Project
//! Reclaimer 0.10.15 answer: each tier C step's console line and its version guard, the vote gate (a call answered
//! once, let through at once when no rule answers, never waited on), the restart switch for live settings, `load` as
//! `nextmap` then `endgame`, a poll whose answers never run a command, a Discord message for a linked player and none
//! for one who isn't, and each tier B trigger and condition.

use serde_json::json;
use vergil::event_rules::{Condition, EventRule, Names, Step, Trigger, lines};
use vergil::{Book, RuleAnswer, RuleBy, RuleEdit, Settings};

use crate::world::*;

/// A rule kept and switched on (a new rule with a tier C step is made off, to be tried first: safety 3), then read again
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

/// A rule from its lines, as the terminal and Discord write it: WHEN, ONLY IF and THEN (OTHERWISE among them).
fn rule_of(when: &str, only_if: &str, then: &str) -> EventRule {
    let names = Names::default();
    let (steps, otherwise) = lines::then_and_otherwise(then, &names).unwrap();
    let mut rule = EventRule::new("Rule", lines::trigger(when).unwrap(), steps);
    rule.only_if = lines::conditions(only_if, &names).unwrap();
    rule.otherwise = otherwise;
    rule.cooldown = 0;
    rule
}

/// Each run of a rule's result, oldest first.
fn results(w: &World, rule: i64) -> Vec<String> {
    let mut s = w.db.conn().prepare("SELECT result FROM event_rule_runs WHERE rule = ?1 ORDER BY id").unwrap();
    s.query_map([rule], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// An editor's request, as the host.
fn edit(w: &mut World, edit: RuleEdit) -> RuleAnswer {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let answer = w.vergil.rule_edit(&cx, edit, &RuleBy::host(), &[]);
    w.settle();
    answer
}

/// A world with Alpha up on 0.10.15, the version every tier C step was checked on.
fn checked_world() -> World {
    let mut w = World::new();
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.15"));
    w
}

/// The commands sent to Alpha whose word is one of these, as `word arg…`.
fn sent(w: &World, words: &[&str]) -> Vec<String> {
    w.sent.iter().filter(|(s, l)| *s == ALPHA && words.contains(&l.word.as_str())).map(|(_, l)| std::iter::once(l.word.clone()).chain(l.args.iter().cloned()).collect::<Vec<_>>().join(" ")).collect()
}

#[test]
fn each_tier_c_step_sends_its_console_line_and_a_new_rule_with_one_starts_off() {
    let cases: [(&str, &[&str]); 19] = [
        ("start_vote endround", &["startvote endround"]),
        ("pass_vote", &["passvote"]),
        ("next_map Guardian Slayer", &["nextmap Guardian Slayer"]),
        ("next_map clear", &["nextmap clear"]),
        ("queue_add Last Resort || Capture the Flag", &["queue add Last Resort Capture the Flag"]),
        ("queue_clear", &["queue clear"]),
        ("load Narrows Oddball", &["nextmap Narrows Oddball", "endgame"]),
        ("next", &["next"]),
        ("replay", &["replay"]),
        ("end_round", &["endround"]),
        ("end_game", &["endgame"]),
        ("forge gravity 50", &["mapswitch gravity 50"]),
        ("server_name: Alpha tonight", &["servername", "servername Alpha tonight"]),
        ("max_ping 150", &["maxping", "maxping 150"]),
        ("team_count 4", &["teamcount", "teamcount 4"]),
        ("joins closed", &["joins", "joins closed"]),
        ("weight map Guardian 10", &["weight map Guardian 10"]),
        ("save_state", &["state save"]),
        ("save_forge Night Build", &["forge save rule-Night Build"]),
    ];
    let words = ["startvote", "passvote", "nextmap", "queue", "endgame", "next", "replay", "endround", "mapswitch", "servername", "maxping", "teamcount", "joins", "weight", "state", "forge"];
    for (line, want) in cases {
        let mut w = checked_world();
        w.consoles.get_mut(&ALPHA).unwrap().forge = true;
        let rule = rule_of("join", "", line);
        // Made off whatever asked (safety 3), as one that kicks is
        let off = Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
        assert!(!Book::new(w.db.conn()).event_rules().unwrap().0.iter().find(|r| r.id == off).unwrap().on, "{line}: made off, to be tried first");
        Book::new(w.db.conn()).remove_event_rule(off).unwrap();
        let rule_id = keep_on(&mut w, rule);
        w.clear();
        w.join(ALPHA, 1, "Ann", &id('a'));
        assert_eq!(sent(&w, &words), want, "{line}");
        assert!(results(&w, rule_id)[0].contains(": done"), "{line}: {:?}", results(&w, rule_id));
        assert!(w.sent.iter().filter(|(_, l)| words.contains(&l.word.as_str())).all(|(_, l)| l.by.as_deref() == Some("Vergil")), "{line}: sent as Vergil");
    }
}

#[test]
fn a_tier_c_step_on_a_version_it_wasnt_checked_on_is_skipped_and_said() {
    let steps = [
        ("start_vote endround", "start_vote"),
        ("pass_vote", "pass_vote"),
        ("next_map Guardian Slayer", "next_map"),
        ("next_map clear", "next_map"),
        ("queue_add Foundry", "queue_add"),
        ("queue_clear", "queue_clear"),
        ("load Narrows Oddball", "load"),
        ("next", "next"),
        ("replay", "replay"),
        ("end_round", "end_round"),
        ("end_game", "end_game"),
        ("forge gravity 50", "forge"),
        ("server_name: Alpha tonight", "server_name"),
        ("max_ping 150", "max_ping"),
        ("team_count 4", "team_count"),
        ("joins closed", "joins"),
        ("weight map Guardian 10", "weight"),
        ("save_state", "save_state"),
        ("save_forge Night", "save_forge"),
        ("restart_when_empty", "restart_when_empty"),
        ("restart_after_game", "restart_after_game"),
    ];
    let words = ["startvote", "passvote", "nextmap", "queue", "endgame", "next", "replay", "endround", "mapswitch", "servername", "maxping", "teamcount", "joins", "weight", "state", "forge"];
    for (line, kind) in steps {
        for version in [Some("0.10.16"), None] {
            let mut w = World::new();
            w.server(ALPHA);
            w.version(ALPHA, version);
            let rule_id = keep_on(&mut w, rule_of("join", "", &format!("{line}\nsay: hello")));
            w.join(ALPHA, 1, "Ann", &id('a'));
            assert!(sent(&w, &words).is_empty() && w.restarts.is_empty(), "{line} on {version:?}: never sent blind: {:?}", sent(&w, &words));
            assert_eq!(w.said(ALPHA), ["hello"], "{line}: the rule's other steps go on");
            let why = match version {
                Some(v) => format!("skipped: {kind} was checked on Project Reclaimer 0.10.15, and Alpha runs {v}"),
                None => format!("skipped: Alpha's Project Reclaimer version isn't known yet, and {kind} is sent only to a version it was checked on"),
            };
            assert!(results(&w, rule_id)[0].contains(&why), "{line} on {version:?}: {:?}", results(&w, rule_id));
        }
    }
    // The vote gate's answers too, and Huragok's own allow: the server's own default decides
    let mut w = World::new();
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.16"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    let rule_id = keep_on(&mut w, rule_of("vote_gate", "", "deny_vote: no"));
    w.gate(ALPHA, 1, &id('a'), "kick", &id('a'));
    assert!(w.sent_word(ALPHA, "votegate").is_empty());
    assert!(results(&w, rule_id)[0].contains("skipped: deny_vote was checked on Project Reclaimer 0.10.15, and Alpha runs 0.10.16"), "{:?}", results(&w, rule_id));
}

#[test]
fn load_is_nextmap_then_endgame_and_a_map_the_server_refuses_is_said_in_its_words() {
    let mut w = checked_world();
    let rule_id = keep_on(&mut w, rule_of("join", "", "load Nowhere Slayer"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(sent(&w, &["nextmap", "endgame"]), ["nextmap Nowhere Slayer"], "the game isn't ended for a map that isn't there");
    let result = &results(&w, rule_id)[0];
    assert!(result.contains("refused (no multiplayer map \"Nowhere\" is installed"), "{result}");
}

#[test]
fn the_vote_gate_is_answered_once_silently_or_let_through_at_once_when_no_rule_answers() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    // A deny on the gate: the call never opens, and its caller reads the reason (with the target named by ID, R10)
    let deny = keep_on(&mut w, rule_of("vote_gate kick", "name_is Ann", "deny_vote: Not you, {player}: leave {target} alone"));
    w.gate(ALPHA, 1, &id('a'), "kick", &id('b'));
    let answers = &w.consoles[&ALPHA].gate_answers;
    assert_eq!(answers, &[(1, "deny".to_owned(), "Not you, Ann: leave Bo alone".to_owned())]);
    assert!(results(&w, deny)[0].contains("deny call 1 on Alpha: done (Call 1 denied.)"), "{:?}", results(&w, deny));
    // Bo's call: the rule's condition doesn't hold and it has no OTHERWISE, so Huragok lets it through at once
    w.gate(ALPHA, 2, &id('b'), "kick", &id('a'));
    assert_eq!(w.consoles[&ALPHA].gate_answers[1], (2, "allow".to_owned(), String::new()));
    // A second rule answering a call the first answered: skipped and said
    let second = keep_on(&mut w, rule_of("vote_gate", "", "allow_vote"));
    w.gate(ALPHA, 3, &id('a'), "kick", &id('b'));
    assert_eq!(w.consoles[&ALPHA].gate_answers[2].1, "deny", "the first in the list answers");
    assert_eq!(w.consoles[&ALPHA].gate_answers.len(), 3, "one answer a call");
    assert!(results(&w, second).last().unwrap().contains("skipped: call 3 was answered already, by the rule “Rule”"), "{:?}", results(&w, second));
    // A vote of another kind: only the rule on any kind answers
    w.gate(ALPHA, 4, &id('a'), "endgame", &id('b'));
    assert_eq!(w.consoles[&ALPHA].gate_answers[3], (4, "allow".to_owned(), String::new()));
}

#[test]
fn a_rule_on_the_gate_cant_wait_before_its_answer_and_only_a_gate_rule_answers_a_call() {
    let waits = rule_of("vote_gate kick", "", "say: a call\nwait 3\ndeny_vote: no");
    assert!(waits.checked().unwrap_err().contains("waits 5 s at most for an answer, so a rule on it can't wait before its deny_vote"));
    let after = rule_of("vote_gate kick", "", "deny_vote: no\nwait 3\nsay: denied");
    assert!(after.checked().is_ok(), "a wait after the answer is fine");
    let mut elsewhere = EventRule::new("x", Trigger::Join, vec![Step::AllowVote]);
    elsewhere.cooldown = 0;
    assert!(elsewhere.checked().unwrap_err().contains("its trigger is vote_gate"));
}

#[test]
fn where_vergil_only_records_or_the_version_isnt_known_nothing_answers_the_gate() {
    let mut w = World::with(Settings { dry_run: true, ..Settings::default() });
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.15"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    let rule_id = keep_on(&mut w, rule_of("vote_gate", "", "deny_vote: no"));
    w.gate(ALPHA, 1, &id('a'), "kick", &id('a'));
    assert!(w.sent_word(ALPHA, "votegate").is_empty(), "a dry run sends nothing: the server's own default decides");
    assert!(results(&w, rule_id)[0].contains("dry run, not sent"), "{:?}", results(&w, rule_id));
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.gate(ALPHA, 1, &id('a'), "kick", &id('a'));
    assert!(w.sent_word(ALPHA, "votegate").is_empty(), "never sent blind, not even Huragok's own allow");
}

#[test]
fn the_editors_say_which_servers_lack_the_vote_gate_which_is_only_ever_read() {
    let mut w = checked_world();
    let gate = rule_of("vote_gate kick", "", "deny_vote: no");
    keep_on(&mut w, gate.clone());
    let view = edit(&mut w, RuleEdit::List).view.unwrap();
    assert_eq!(view.servers.iter().find(|s| s.id == ALPHA).unwrap().gate, Some(false));
    let note = vergil::gate_note(&gate, &view.servers).unwrap();
    assert!(note.contains("isn't on in the dedicated.toml of Alpha,") && note.contains("[defaults.votes.gate] with enabled = true, timeout_ms = 5000 and default_allow = true") && note.contains("Huragok never writes it"), "{note}");
    assert!(vergil::gate_note(&rule_of("join", "", "say: hi"), &view.servers).is_none(), "said only for a rule on the gate");
    // The host adds it by hand: read again within a minute
    w.files.gates.borrow_mut().insert(ALPHA, true);
    w.advance(61);
    let view = edit(&mut w, RuleEdit::List).view.unwrap();
    assert_eq!(vergil::gate_note(&gate, &view.servers), None);
}

#[test]
fn a_live_setting_goes_back_after_a_restart_with_its_switch_on_and_stays_with_it_off() {
    let mut w = checked_world();
    let reset = keep_on(&mut w, rule_of("join", "name_is Ann", "server_name: Ann's night"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(w.consoles[&ALPHA].live_name.as_deref(), Some("Ann's night"));
    assert!(results(&w, reset)[0].contains("done (Ann's night)"), "{:?}", results(&w, reset));
    // A start or restart on purpose: what it was before goes back, before the server's own rules fire
    w.started(ALPHA, true);
    assert_eq!(sent(&w, &["servername"]).last().unwrap(), "servername Alpha's own name");
    assert_eq!(w.consoles[&ALPHA].live_name.as_deref(), Some("Alpha's own name"));
    assert!(w.has_log("its name put back as it was before a rule changed it"));
    let before = sent(&w, &["servername"]).len();
    w.started(ALPHA, true);
    assert_eq!(sent(&w, &["servername"]).len(), before, "once: nothing more to put back");

    // Off: the change is kept through restarts
    let mut w = checked_world();
    let mut keep = rule_of("join", "name_is Ann", "max_ping 150");
    lines::limits("restart keep", &mut keep).unwrap();
    keep_on(&mut w, keep);
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(sent(&w, &["maxping"]), ["maxping 150"], "nothing asked: nothing to put back");
    // Set again after each start or restart, whether or not the server's saved state carried it (the host: "off for
    // keeping it through restarts")
    w.started(ALPHA, true);
    assert_eq!(sent(&w, &["maxping"]), ["maxping 150", "maxping 150"]);
    assert_eq!(w.consoles[&ALPHA].max_ping, 150);
    assert!(w.has_log("its max_ping set again as a rule kept it"));
    w.started(ALPHA, false);
    assert_eq!(sent(&w, &["maxping"]).len(), 3, "every restart, not once");
}

#[test]
fn a_weight_goes_back_to_what_status_said_and_a_start_while_the_console_was_down_waits_for_it() {
    let mut w = checked_world();
    w.status(ALPHA, json!({"weights": {"maps": {"Guardian": 3.0}, "game_types": {}, "games": []}}));
    keep_on(&mut w, rule_of("join", "name_is Ann", "weight map Guardian 10\nweight gametype Oddball 0"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.disconnect(ALPHA);
    w.started(ALPHA, false);
    assert_eq!(sent(&w, &["weight"]), ["weight map Guardian 10", "weight gametype Oddball 0"], "held while the console is down");
    w.connect(ALPHA);
    w.tick();
    assert_eq!(sent(&w, &["weight"])[2..], ["weight gametype Oddball reset", "weight map Guardian 3"], "Guardian's 3, Oddball the file's");
}

#[test]
fn a_poll_never_lets_an_answer_run_a_command() {
    let mut w = checked_world();
    keep_on(&mut w, rule_of("join", "", "poll 30: Kick? || {player} || Nobody"));
    w.join(ALPHA, 1, "Pipe|say hi", &id('a'));
    let polls = w.sent_word(ALPHA, "poll");
    assert_eq!(polls[0].args, ["Kick?", "Pipe/say hi", "Nobody", "30"], "a | a placeholder filled in is made a /");
    let typed = Step::Poll { seconds: 30, question: "Next?".into(), answers: vec!["Slayer".into(), "Oddball | say R5".into()] };
    assert!(typed.checked().unwrap_err().contains("would run what follows it as a command"));
}

#[test]
fn a_discord_message_reaches_a_linked_player_and_the_run_says_so_for_one_who_isnt() {
    let mut w = checked_world();
    let key = Book::new(w.db.conn()).player_key(&id('a'), "Ann", w.now()).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, '123456789012345678', 0)", [key]).unwrap();
    let id_rule = keep_on(&mut w, rule_of("join", "", "dm: Welcome back to {server}, {player}"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert_eq!(w.dms, [("123456789012345678".to_owned(), "Welcome back to Alpha, Ann".to_owned())]);
    assert!(results(&w, id_rule)[0].contains("message Ann on Discord: handed to the Discord bot"), "{:?}", results(&w, id_rule));
    w.join(ALPHA, 2, "Bo", &id('b'));
    assert_eq!(w.dms.len(), 1);
    assert!(results(&w, id_rule)[1].contains("not sent: Bo hasn't linked their Discord"), "{:?}", results(&w, id_rule));
}

#[test]
fn a_votes_end_a_refusal_a_teams_score_and_a_polls_answer_each_fire_their_rules() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    keep_on(&mut w, rule_of("vote_ended passed kick", "", "say: The vote on {target} passed ({player} called it)."));
    keep_on(&mut w, rule_of("refused", "", "say: {player} was turned away: {reason}"));
    keep_on(&mut w, rule_of("team_score 50", "", "say: {team} reached 50."));
    keep_on(&mut w, rule_of("poll_answered Slayer", "", "next_map Guardian Slayer\nsay: {answer} won."));
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "failed", "subject": "kick Bo"}));
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "passed", "subject": "kick Bo"}));
    w.event(ALPHA, "refused", json!({"id": id('a'), "ip": "203.0.113.1", "reason": "You were kicked from this server. You can rejoin in 30 minutes."}));
    // The first scores read only knows them; a score crossing 50 fires once
    for (red, blue) in [(10, 5), (49, 20), (51, 20), (60, 20)] {
        w.status(ALPHA, json!({"team_scores": {"Red": red, "Blue": blue}}));
    }
    // As 0.10.15 sends them (checked 29 December 2026 with real picks): `winner` is the winning answer's 0-based place
    // in `answers`, null when nobody picked. Nobody, then Oddball, then Slayer: only Slayer's fires the rule
    let answers = |slayer: u32, oddball: u32| json!([{"answer": "Slayer", "picks": slayer}, {"answer": "Oddball", "picks": oddball}]);
    w.event(ALPHA, "poll", json!({"id": 2, "question": "Next?", "state": "decided", "winner": null, "answers": answers(0, 0), "command": null}));
    w.event(ALPHA, "poll", json!({"id": 3, "question": "Next?", "state": "decided", "winner": 1, "answers": answers(0, 2), "command": null}));
    w.event(ALPHA, "poll", json!({"id": 4, "question": "Next?", "state": "decided", "winner": 0, "answers": answers(2, 1), "command": null}));
    assert_eq!(w.said(ALPHA), [
        "The vote on Bo passed (Ann called it).",
        "Ann was turned away: You were kicked from this server. You can rejoin in 30 minutes.",
        "Red reached 50.",
        "Slayer won.",
    ]);
    assert_eq!(sent(&w, &["nextmap"]), ["nextmap Guardian Slayer"]);
    // A vote the console called has no player: "the server"
    w.event(ALPHA, "vote", json!({"caller": "the server", "state": "passed", "subject": "kick Bo"}));
    assert_eq!(w.said(ALPHA).last().unwrap(), "The vote on Bo passed (the server called it).");
}

#[test]
fn the_players_tag_and_device_the_teams_scores_and_whats_next_are_conditions() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    w.consoles.get_mut(&ALPHA).unwrap().tags.insert(id('a'), ("ABC".into(), Some("fp-1".into())));
    w.refresh(ALPHA);
    w.status(ALPHA, json!({"team_scores": {"Red": 45, "Blue": 30}, "next": {"base_map": "Guardian", "game": "Slayer", "map": "Guardian", "mode": "Slayer"}, "next_games": []}));
    let say = |text: &str| format!("say: {text}");
    keep_on(&mut w, rule_of("chat tag", "tag abc", &say("{player} wears ABC")));
    keep_on(&mut w, rule_of("chat device", "device FP-1", &say("{player}'s device")));
    keep_on(&mut w, rule_of("chat nodevice", "device none", &say("{player} has none")));
    keep_on(&mut w, rule_of("chat score", "score red 40-\nscore_gap 10-", &say("Red is well ahead")));
    keep_on(&mut w, rule_of("chat gap", "score_gap 20-", &say("a rout")));
    keep_on(&mut w, rule_of("chat next", "next_is guardian", &say("Next: {next}")));
    for player in [id('a'), id('b')] {
        for word in ["tag", "device", "nodevice"] {
            w.chat(ALPHA, &player, word);
        }
    }
    w.chat(ALPHA, &id('a'), "score");
    w.chat(ALPHA, &id('a'), "gap");
    w.chat(ALPHA, &id('a'), "next");
    assert_eq!(w.said(ALPHA), ["Ann wears ABC", "Ann's device", "Bo has none", "Red is well ahead", "Next: Slayer on Guardian"]);
}

#[test]
fn a_line_in_a_colour_goes_with_say_color_and_one_the_server_refuses_is_said() {
    let mut w = checked_world();
    let id_rule = keep_on(&mut w, rule_of("join", "", "say #33aaff: Welcome, {player}\nsay #ff4400: alarm"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    let says = w.sent_word(ALPHA, "say");
    assert_eq!(says[0].args, ["--color", "#33aaff", "Welcome, Ann"]);
    assert!(results(&w, id_rule)[0].contains("say on Alpha in #ff4400: refused (Reds, oranges and golds look like the game's own warnings"), "{:?}", results(&w, id_rule));
}

#[test]
fn a_kick_vote_a_rule_calls_names_the_player_by_number_never_staff_and_needs_a_condition_about_them() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    let bare = rule_of("chat votekick", "", "start_vote kick");
    assert!(Book::new(w.db.conn()).save_event_rule(&bare, "Host", w.now()).unwrap().unwrap_err().contains("calls a kick vote on a player needs a condition about the player"));
    let id_rule = keep_on(&mut w, rule_of("chat votekick", "not player_rank member+", "start_vote kick"));
    w.chat(ALPHA, &id('b'), "votekick");
    assert_eq!(sent(&w, &["startvote"]), ["startvote kick #2"]);
    w.rank(&id('a'), "Ann", "moderator");
    keep_on(&mut w, rule_of("chat votekick2", "name_is Ann", "start_vote kick"));
    w.chat(ALPHA, &id('a'), "votekick2");
    assert_eq!(sent(&w, &["startvote"]).len(), 1, "never on staff");
    let _ = id_rule;
}

#[test]
fn a_rules_restart_is_the_superintendents_on_purpose_and_never_on_a_start() {
    let mut w = checked_world();
    keep_on(&mut w, rule_of("join", "name_is Ann", "restart_when_empty"));
    keep_on(&mut w, rule_of("join", "name_is Bo", "restart_after_game"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    assert_eq!(w.restarts.len(), 2);
    assert!(w.restarts[0].when_empty && !w.restarts[0].after_game && w.restarts[0].by == "rule Rule");
    assert!(w.restarts[1].after_game && !w.restarts[1].when_empty);
    let looping = rule_of("server_restarted", "", "restart_after_game");
    assert!(looping.checked().unwrap_err().contains("would restart the server each time it starts"));
}

#[test]
fn a_rule_with_a_live_setting_reads_back_its_restart_switch_and_its_lines_carry_it() {
    let names = Names::default();
    let mut rule = rule_of("every 1", "", "server_name: {server} ({players}/{slots} on)");
    let words = vergil::event_rules::read::read_back(&rule, &names);
    assert!(words.last().unwrap().starts_with("At the server's next start or restart"), "{words:?}");
    assert_eq!(lines::limits_line(&rule), "cooldown 0, per_hour 120, zone local, restart reset");
    rule.reset_at_restart = false;
    let json = serde_json::to_value(&rule).unwrap();
    assert_eq!(json["reset_at_restart"], false);
    assert_eq!(serde_json::from_value::<EventRule>(json).unwrap(), rule, "kept in its JSON too (show --json, add --file)");
    let mut w = checked_world();
    let rule_id = keep_on(&mut w, rule.clone());
    let kept = Book::new(w.db.conn()).event_rules().unwrap().0.into_iter().find(|r| r.id == rule_id).unwrap();
    assert!(!kept.reset_at_restart, "kept in the database (schema 15)");
    assert!(kept.only_if.iter().all(|c| !matches!(c, Condition::Players { .. })));
}

#[test]
fn try_it_says_each_tier_c_step_in_full_nothing_sent_and_a_gate_rule_has_no_call_to_answer() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    let plays = keep_on(&mut w, rule_of("join", "", "load Guardian Slayer\nweight map Guardian 10\nsay #33aaff: Night on {server}"));
    let gate = keep_on(&mut w, rule_of("vote_gate kick", "", "deny_vote: Not tonight"));
    w.clear();
    let tried = edit(&mut w, RuleEdit::Try { rule: plays, server: ALPHA }).tried.unwrap();
    assert_eq!(tried.said, [
        "play Slayer on Guardian now on Alpha (the console's nextmap Guardian Slayer, then endgame)",
        "weigh Guardian 10 on Alpha (the console's weight map Guardian 10; put back at its next restart)",
        "say on Alpha in #33aaff: “Night on Alpha”",
    ]);
    assert!(w.sent.is_empty(), "nothing sent: {:?}", w.sent_to(ALPHA));
    let tried = edit(&mut w, RuleEdit::Try { rule: gate, server: ALPHA }).tried.unwrap();
    assert_eq!(tried.said, ["deny_vote: no call waits at the vote gate (a dry run makes one up)"]);
}
