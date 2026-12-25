//! Findings (D35, P16-P18; `design/findings.md`), through Vergil with its test consoles: what's noticed is kept with
//! the chat around it and said as a line of its kind; a finding about a player's own play acts through the word rule
//! its setting names, on the ladder and the ledger; calls and accusations never act; `!clearfindings` (C7). Behaviour
//! from ONI RCON's spec, `design/oni-rcon/06`.

use serde_json::{Value, json};
use vergil::findings::Type;
use vergil::rules::{Does, Step, WordRule};
use vergil::{Ask, Member, Rank, Settings};

use crate::world::*;

/// The findings kept: (kind, title, the player it's about's ID, by whom, acted, unverified), oldest first.
fn findings(w: &World) -> Vec<(String, String, String, String, Option<String>, bool)> {
    let mut rows = vergil::Book::new(w.db.conn()).findings(100).unwrap();
    rows.reverse();
    rows.into_iter().map(|f| (f.kind, f.title, f.player_id, f.by_name, f.acted, f.unverified.is_some())).collect()
}

fn evidence(w: &World, id: i64) -> Value {
    let row = vergil::Book::new(w.db.conn()).finding(id).unwrap().unwrap();
    serde_json::from_str(row.evidence.as_deref().unwrap_or("null")).unwrap()
}

fn lines_of_kind(w: &World, kind: &str) -> Vec<String> {
    w.lines.iter().filter(|(k, _)| k == kind).map(|(_, t)| t.clone()).collect()
}

fn unseen(w: &World) -> i64 {
    vergil::Book::new(w.db.conn()).findings_unseen().unwrap()
}

fn faculty() -> Member {
    Member { member: "3000".into(), name: "Fran".into(), rank: Rank::Faculty, player: None, server: None }
}

/// Alpha with Alice (a), Bravo (b) and Zed (z) on.
fn alpha() -> World {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 2, "Bravo", &id('b'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    w
}

#[test]
fn a_call_for_staff_in_chat_is_kept_with_the_chat_around_it_and_said_as_a_call() {
    let mut w = alpha();
    w.chat(ALPHA, &id('a'), "gg everyone");
    w.advance(5);
    w.chat(ALPHA, &id('c'), "lol");
    w.advance(5);
    w.chat(ALPHA, &id('b'), "admin pls");
    let kept = findings(&w);
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].0.as_str(), kept[0].1.as_str(), kept[0].3.as_str()), ("call", "Bravo called for staff", "Bravo"));
    assert!(kept[0].4.is_none(), "a call never acts");
    // A line of kind `call`: the window raises its alert for a call for staff. By Bravo's tag, never what was said
    let calls = lines_of_kind(&w, "call");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with("Bravo bbbbbbbb (#2) [Alpha] called for staff (finding 1)"), "{calls:?}");
    assert!(!calls[0].contains("pls"));
    // The chat before it, and the line that made it
    let e = evidence(&w, 1);
    assert_eq!(e["status"], "collecting");
    let at: Vec<(&str, &str)> = e["lines"].as_array().unwrap().iter().map(|l| (l["at"].as_str().unwrap(), l["text"].as_str().unwrap())).collect();
    assert_eq!(at, [("before", "gg everyone"), ("before", "lol"), ("trigger", "admin pls")]);
    assert_eq!(e["partial"], true, "Huragok's console signed in less than 2 minutes before");
    // Five people asking in the same minute are one finding
    w.chat(ALPHA, &id('a'), "mods please");
    w.chat(ALPHA, &id('c'), "is an admin on");
    assert_eq!(findings(&w).len(), 1);
    // The 2 minutes after it pass: the lines after it are put with it
    w.advance(30);
    w.chat(ALPHA, &id('c'), "nvm he left");
    w.advance(100);
    let e = evidence(&w, 1);
    assert_eq!(e["status"], "complete");
    let after: Vec<&str> = e["lines"].as_array().unwrap().iter().filter(|l| l["at"] == "after").map(|l| l["text"].as_str().unwrap()).collect();
    assert_eq!(after, ["mods please", "is an admin on", "nvm he left"]);
    assert!(vergil::Book::new(w.db.conn()).findings_capturing(None).unwrap().is_empty());
    // Two minutes on, a call is a finding again
    w.chat(ALPHA, &id('a'), "admins around?");
    assert_eq!(findings(&w).len(), 2);
}

#[test]
fn an_accusation_names_the_accused_on_that_server_and_never_acts_on_them_or_the_accuser() {
    let rule = WordRule::new(9, "cheating").with_steps([Step::new(1, Does::Ban)]);
    let mut settings = Settings::default();
    for kind in Type::ALL.iter().filter(|t| t.may_act()) {
        settings.act.push((*kind, 9));
    }
    let mut w = World::with(settings);
    w.rule(rule);
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.chat(ALPHA, &id('a'), "zed is hacking");
    w.chat(ALPHA, &id('a'), "nice mod pack"); // nothing
    w.advance(200);
    w.chat(ALPHA, &id('a'), "admin, ban Zed please");
    let kept = findings(&w);
    assert_eq!(kept.len(), 2);
    assert_eq!((kept[0].0.as_str(), kept[0].1.as_str(), kept[0].2.as_str()), ("accusation", "Alice says Zed is cheating", id('c').as_str()));
    assert_eq!(kept[1].1, "Alice asked staff to ban Zed");
    assert!(kept.iter().all(|k| k.4.is_none()));
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "an accusation never acts on the accused");
    assert!(w.sent_word(ALPHA, "ban").is_empty() && w.sent_word(ALPHA, "mute").is_empty());
    // Said as a call, both named by their tags
    assert!(lines_of_kind(&w, "call")[0].starts_with("Alice aaaaaaaa (#1) [Alpha] says Zed cccccccc (#3) [Alpha] is cheating"), "{:?}", w.lines);
    // Someone not on, or a name nobody has: the words as said, no player
    w.advance(200);
    w.chat(ALPHA, &id('a'), "kick Ghost Rider for spawn camping");
    assert_eq!(findings(&w)[2].1, "Alice asked staff to kick ghost rider");
    assert_eq!(findings(&w)[2].2, "");
}

#[test]
fn a_callers_repeated_kick_votes_act_through_the_rule_its_setting_names_and_never_on_the_one_voted_against() {
    let rule = WordRule::new(9, "votespam").with_steps([Step::new(1, Does::Mute(600)), Step::new(2, Does::Kick(Some(3600)))]);
    let mut w = World::with(Settings { act: vec![(Type::KickVotes, 9)], ..Settings::default() });
    w.rule(rule);
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    for at in [0.0, 60.0, 120.0] {
        w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "called", "subject": "kick Zed"}), WALL0 as f64 + at);
    }
    let kept = findings(&w);
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].0.as_str(), kept[0].1.as_str(), kept[0].2.as_str()), ("kick_votes", "Repeated kick votes against Zed", id('c').as_str()));
    assert_eq!(kept[0].4.as_deref(), Some("Alice got strike 1 on votespam: muted for 10 minutes"));
    // On the ladder and the ledger, as Vergil's own strike: Alice muted, Zed untouched
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE rule = 9 AND source = 'finding'"), 1);
    assert_eq!(w.sent_word(ALPHA, "mute").len(), 1);
    assert_eq!(w.sent_word(ALPHA, "mute")[0].args[0], id('a'));
    assert!(w.ledger().iter().any(|(kind, source, _, dry)| kind == "mute" && source == "vergil" && !dry));
    assert!(lines_of_kind(&w, "finding")[0].contains("acted on: Alice got strike 1 on votespam"), "{:?}", w.lines);
    // The votes a server called itself, a vote's end and other votes are no kick votes
    w.event_at(ALPHA, "vote", json!({"caller": "the server", "state": "called", "subject": "kick Zed"}), WALL0 as f64 + 130.0);
    w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "cancelled", "subject": "kick Zed"}), WALL0 as f64 + 131.0);
    w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "called", "subject": "end the round"}), WALL0 as f64 + 132.0);
    assert_eq!(findings(&w).len(), 1);
}

#[test]
fn acting_follows_vergils_mode_and_never_strikes_an_exempt_rank_and_a_rule_gone_only_reports() {
    let rule = WordRule::new(9, "votespam").with_steps([Step::new(1, Does::Mute(600))]);
    let votes = |w: &mut World, start: f64| {
        for at in [0.0, 1.0, 2.0] {
            w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "called", "subject": "kick Zed"}), start + at);
        }
    };
    // Dry run: recorded as what it would do, nothing sent
    let mut w = World::with(Settings { act: vec![(Type::KickVotes, 9)], dry_run: true, ..Settings::default() });
    w.rule(rule.clone());
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    votes(&mut w, WALL0 as f64);
    assert!(findings(&w)[0].4.as_deref().is_some_and(|a| a.ends_with("(dry run: would have)")));
    assert!(w.sent_word(ALPHA, "mute").is_empty());
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE dry_run = 1"), 1);
    // An admin is never caught
    let mut w = World::with(Settings { act: vec![(Type::KickVotes, 9)], ..Settings::default() });
    w.rule(rule);
    w.rank(&id('a'), "Alice", "admin");
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    votes(&mut w, WALL0 as f64);
    assert_eq!(findings(&w)[0].4.as_deref(), Some("Alice: their rank is never caught"));
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0);
    // A setting naming a rule that isn't in force: said once, the finding only reports
    let mut w = World::with(Settings { act: vec![(Type::KickVotes, 77)], ..Settings::default() });
    w.server(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    votes(&mut w, WALL0 as f64);
    votes(&mut w, WALL0 as f64 + 200.0);
    assert!(findings(&w).iter().all(|f| f.4.is_none()));
    assert_eq!(w.logs.iter().filter(|l| l.contains("findings.act.kick_votes names word rule 77, which isn't in force")).count(), 1);
}

/// Alpha with Killer (#1, red) and six on blue (#2-#7), each by their engine number (the players reply's).
fn arena(settings: Settings) -> World {
    let mut w = World::with(settings);
    w.server(ALPHA);
    w.join_on(ALPHA, 1, "Killer", &id('1'), "red");
    for n in 2..=7u32 {
        w.join_on(ALPHA, n, &format!("Blue{n}"), &id(char::from_digit(n, 10).unwrap()), "blue");
    }
    w.refresh(ALPHA);
    w
}

fn kills(w: &mut World, count: u32, per_second: u32, start: f64) {
    for i in 0..count {
        let victim = 2 + i % 6;
        w.event_at(ALPHA, "kill", json!({"killer": "1", "victim": victim.to_string(), "report": 11}), start + f64::from(i / per_second));
    }
}

#[test]
fn a_kill_rate_past_anyone_is_for_review_unverified_and_acts_on_the_killer_through_its_rule() {
    let rule = WordRule::new(9, "cheating").with_steps([Step::new(1, Does::Kick(Some(3600))), Step::new(2, Does::Ban)]);
    let mut w = arena(Settings { act: vec![(Type::KillRate, 9)], ..Settings::default() });
    w.rule(rule);
    kills(&mut w, 12, 4, WALL0 as f64 + 10.0);
    let kept = findings(&w);
    let kinds: Vec<&str> = kept.iter().map(|k| k.0.as_str()).collect();
    assert_eq!(kinds, ["kill_burst", "kill_rate"], "the burst on the fifth kill, a highlight; the rate on the twelfth");
    let rate = &kept[1];
    assert_eq!((rate.1.as_str(), rate.2.as_str(), rate.5), ("Unusual kill rate: Killer", id('1').as_str(), true));
    assert_eq!(rate.4.as_deref(), Some("Killer got strike 1 of 1 on cheating: kicked for 1 hour"));
    assert!(kept[0].4.is_none(), "the burst's own setting is off");
    // A timed kick is the server's timed ban underneath, on every server
    assert_eq!(w.sent_word(ALPHA, "ban").len(), 1);
    assert_eq!(w.sent_word(ALPHA, "ban")[0].args[0], id('1'));
    // A highlight is a line of its own kind and raises nothing; the rate is a finding to review
    assert_eq!(lines_of_kind(&w, "highlight").len(), 1);
    assert!(lines_of_kind(&w, "finding")[0].contains("Unusual kill rate: Killer (unverified)"), "{:?}", w.lines);
    // No evidence on a highlight; the rate keeps the chat around it
    let rows = vergil::Book::new(w.db.conn()).findings(10).unwrap();
    assert!(rows.iter().find(|f| f.kind == "kill_burst").unwrap().evidence.is_none());
    assert!(rows.iter().find(|f| f.kind == "kill_rate").unwrap().evidence.is_some());
}

#[test]
fn kills_are_quiet_in_infection_and_a_team_kill_or_suicide_never_counts() {
    let mut w = arena(Settings::default());
    w.event(ALPHA, "phase", json!({"phase": "playing", "map": "guardian", "mode": "Infection"}));
    kills(&mut w, 20, 10, WALL0 as f64);
    assert!(findings(&w).is_empty(), "Infection: quiet (P17)");
    // The status the service reads says so too, before any phase event
    let mut w = arena(Settings::default());
    w.vergil.playing(ALPHA, "guardian", "SWAT");
    kills(&mut w, 20, 10, WALL0 as f64);
    assert!(findings(&w).is_empty(), "SWAT: quiet");
    // Slayer: team kills and suicides left out
    let mut w = arena(Settings::default());
    w.event(ALPHA, "phase", json!({"phase": "playing", "map": "guardian", "mode": "Slayer"}));
    for i in 0..12u32 {
        let victim = if i % 2 == 0 { "1" } else { "0" }; // themselves, or nobody
        w.event_at(ALPHA, "kill", json!({"killer": "1", "victim": victim}), WALL0 as f64);
    }
    for i in 0..12u32 {
        w.event_at(ALPHA, "kill", json!({"killer": (2 + i % 2).to_string(), "victim": (4 + i % 3).to_string()}), WALL0 as f64); // blue on blue
    }
    assert!(findings(&w).is_empty());
}

#[test]
fn the_anti_cheats_report_is_read_as_0_10_12_sends_it_and_acts_through_its_rule() {
    // 0.10.12's `cheat` event (seen on a real server, 3 December 2026): `id`, `name`, `detail`, `action`, `category`
    let rule = WordRule::new(9, "cheating").with_steps([Step::new(1, Does::Ban)]);
    let mut w = World::with(Settings { act: vec![(Type::AntiCheat, 9)], ..Settings::default() });
    w.rule(rule);
    w.server(ALPHA);
    w.join(ALPHA, 3, "Zed", &id('c'));
    let report = json!({"id": id('c'), "name": "Zed", "detail": "sent game data that a normal game never sends (R73)", "action": "blocked", "category": "invalid_game_data"});
    w.event_at(ALPHA, "cheat", report, WALL0 as f64);
    let kept = findings(&w);
    assert_eq!((kept[0].0.as_str(), kept[0].1.as_str(), kept[0].2.as_str(), kept[0].5), ("anti_cheat", "The server's anti-cheat reported Zed", id('c').as_str(), false));
    assert_eq!(kept[0].4.as_deref(), Some("Zed got strike 1 on cheating: banned for good"));
    let row = vergil::Book::new(w.db.conn()).finding(1).unwrap().unwrap();
    assert_eq!(row.detail, "The server said: sent game data that a normal game never sends (R73); blocked (invalid_game_data). Look into it before acting.");
    // By name alone, and once a minute a player (no acting here: Yan stays on to be named)
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.join(ALPHA, 4, "Yan", &id('d'));
    w.event_at(ALPHA, "cheat", json!({"id": id('c'), "name": "Zed"}), WALL0 as f64);
    w.event_at(ALPHA, "cheat", json!({"name": "yan", "detail": "x"}), WALL0 as f64 + 1.0);
    w.event_at(ALPHA, "cheat", json!({"id": id('d'), "name": "Yan", "detail": "x"}), WALL0 as f64 + 2.0);
    let kept = findings(&w);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[1].2, id('d'));
    assert_eq!(vergil::Book::new(w.db.conn()).finding(1).unwrap().unwrap().detail, "The server said nothing more. Look into it before acting.");
}

#[test]
fn clearfindings_marks_findings_seen_from_discord_and_the_window_and_is_never_typed_in_game() {
    let mut w = alpha();
    w.chat(ALPHA, &id('b'), "admin pls");
    w.advance(200);
    w.chat(ALPHA, &id('a'), "zed is hacking");
    w.advance(200);
    w.chat(ALPHA, &id('b'), "help pls");
    assert_eq!(unseen(&w), 3);
    // In game: refused, as E4 placed it (what it names would be read by everyone)
    w.rank(&id('a'), "Alice", "faculty");
    w.chat(ALPHA, &id('a'), "!clearfindings all");
    assert!(w.told_all(ALPHA, &id('a')).contains("is for Discord"), "{}", w.told_all(ALPHA, &id('a')));
    // From Discord, by number
    let reply = w.discord(&faculty(), "clearfindings", "1");
    assert!(reply.ok && reply.message.starts_with("Cleared 1 finding"), "{}", reply.message);
    assert_eq!(vergil::Book::new(w.db.conn()).finding(1).unwrap().unwrap().seen_by.as_deref(), Some("Fran"));
    // By player: what they're about or brought
    let reply = w.discord(&faculty(), "clearfindings", "Zed");
    assert!(reply.message.starts_with("Cleared 1 finding"), "{}", reply.message);
    // Below faculty (until the host reviews it, D45): refused
    let moderator = Member { rank: Rank::Moderator, ..faculty() };
    assert!(!w.discord(&moderator, "clearfindings", "all").ok);
    // The window: all at once
    let reply = w.ask(Ask::ClearFindings { what: "all".into() });
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(unseen(&w), 0);
    let reply = w.ask(Ask::ClearFindings { what: "all".into() });
    assert!(!reply.ok && reply.message.starts_with("Nothing to clear"));
    assert!(w.has_log("Host cleared 1 finding (every finding)"), "{:?}", w.logs);
}

#[test]
fn a_link_that_drops_starts_the_counting_again_and_marks_the_chat_after_interrupted() {
    let mut w = alpha();
    w.chat(ALPHA, &id('b'), "admin pls");
    w.advance(10);
    w.disconnect(ALPHA);
    w.advance(5);
    w.connect(ALPHA);
    w.advance(120);
    assert_eq!(evidence(&w, 1)["status"], "interrupted");
    // Two kick votes, the link drops, a third: not three in a row as far as the lane knows
    for at in [0.0, 1.0] {
        w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "called", "subject": "kick Zed"}), WALL0 as f64 + 200.0 + at);
    }
    w.disconnect(ALPHA);
    w.connect(ALPHA);
    w.join(ALPHA, 1, "Alice", &id('a'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.event_at(ALPHA, "vote", json!({"caller": "Alice", "state": "called", "subject": "kick Zed"}), WALL0 as f64 + 203.0);
    assert!(findings(&w).iter().all(|f| f.0 != "kick_votes"));
}

#[test]
fn a_deleted_rules_id_is_never_given_again_so_an_act_setting_naming_it_only_reports() {
    // The audit of 7 December 2026, A12: a rule taken off with no strikes is deleted, and the next made took max(id) +
    // 1, its id: findings.act.anti_cheat then acted, unsaid, through an unrelated list
    let mut w = World::with(Settings { act: vec![(Type::AntiCheat, 2)], ..Settings::default() });
    w.server(ALPHA);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.chat(ALPHA, &admin, "!banword aaa | 1h | | | | first");
    w.chat(ALPHA, &admin, "!banword cheatword | | | | 0 | cheating");
    assert_eq!(w.count("SELECT id FROM word_rules WHERE name = 'cheating'"), 2, "the act setting's rule");
    w.chat(ALPHA, &admin, "!unbanword | cheating");
    assert_eq!(w.count("SELECT count(*) FROM word_rules WHERE name = 'cheating'"), 0, "deleted: no strikes");
    w.chat(ALPHA, &admin, "!banword bbb | 1h | | | | chatter");
    assert_eq!(w.count("SELECT id FROM word_rules WHERE name = 'chatter'"), 3, "a new id");
    // Through Huragok's restart too: the window's new rule takes the next one
    w.restart(Settings { act: vec![(Type::AntiCheat, 2)], ..Settings::default() });
    let made = w.ask(Ask::RuleSave { id: None, name: "more".into(), words: vec!["ccc".into()], steps: "report".into(), match_names: true });
    assert!(made.ok, "{}", made.message);
    assert_eq!(w.count("SELECT id FROM word_rules WHERE name = 'more'"), 4);
    w.clear();
    w.event_at(ALPHA, "cheat", json!({"id": id('c'), "name": "Zed", "detail": "x", "action": "blocked"}), WALL0 as f64);
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "no rule acts for the anti-cheat now");
    assert!(!w.muted_on(ALPHA, &id('c')));
}
