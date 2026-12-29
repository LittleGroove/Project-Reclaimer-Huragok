//! Event rules carried out (E9 stage 4, `design/rules-engine.md`), through Vergil with its test consoles: a moment or
//! a timer fires a rule, its conditions and limits judged, its steps planned (placeholders filled, whom it reaches fixed)
//! and carried out through Vergil's own ways out, the run recorded. Behaviour from ONI RCON's spec,
//! `design/oni-rcon/07`, with its bugs fixed (P21).

use serde_json::json;
use vergil::event_rules::{Condition, EventRule, Place, Scope, Step, Trigger, Where};
use vergil::{Book, Down, Rank, Settings, VergilMode};

use crate::world::*;

/// A rule kept in the database, then read again by Vergil (as an editor's save does).
fn keep(w: &mut World, rule: EventRule) -> i64 {
    let id = Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.reload(&cx);
    id
}

/// Each run of a rule, oldest first: (how, player, result).
fn runs(w: &World, rule: i64) -> Vec<(String, String, String)> {
    let mut s = w.db.conn().prepare("SELECT how, player, result FROM event_rule_runs WHERE rule = ?1 ORDER BY id").unwrap();
    s.query_map([rule], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

fn pid(n: u32) -> String {
    format!("{n:064x}")
}

fn welcome() -> EventRule {
    let mut rule = EventRule::new(
        "Welcome",
        Trigger::Join,
        vec![Step::TellPlayer { text: "Welcome, {player}! {players} on {server}.".into() }, Step::Say { to: Where::Here, text: "{player} joined.".into(), color: None }],
    );
    rule.zone = Some("UTC".into());
    rule
}

#[test]
fn a_join_fires_its_rules_steps_in_order_with_the_placeholders_filled_and_the_run_recorded() {
    let mut w = World::new();
    w.server(ALPHA);
    let rule = keep(&mut w, welcome());
    w.join(ALPHA, 4, "Bob", &pid(4));
    assert_eq!(w.told(ALPHA, &pid(4)), ["Welcome, Bob! 1 on Alpha."]);
    assert!(w.said(ALPHA).contains(&"Bob joined.".to_owned()));
    assert_eq!(runs(&w, rule), [("ran".into(), pid(4), "tell Bob on Alpha: done; say on Alpha: done".into())]);
    assert!(w.lines.iter().any(|(kind, text)| kind == "rule" && text == "rule Welcome fired on Alpha for Bob: tell Bob on Alpha: done; say on Alpha: done"), "{:?}", w.lines);
    // A 0.10 join names nobody yet: the rule waits for the name, as Vergil records the join then
    w.join_nameless(ALPHA, 5, &pid(5));
    assert!(w.told(ALPHA, &pid(5)).is_empty());
    w.named(ALPHA, 5, "Cy");
    assert_eq!(w.told(ALPHA, &pid(5)), ["Welcome, Cy! 2 on Alpha."]);
    // Those already on as Huragok looks never joined
    w.restart(Settings::default());
    w.refresh(ALPHA);
    assert_eq!(runs(&w, rule).len(), 2);
}

#[test]
fn conditions_come_first_and_hold_a_rule_back_without_spending_its_limits_which_are_per_server_and_player() {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let mut rule = EventRule::new("Members", Trigger::Join, vec![Step::TellPlayer { text: "Hello, member.".into() }]);
    rule.only_if.push(Condition::PlayerRank { rank: Rank::Member, or_above: true });
    rule.cooldown = 600;
    let rule = keep(&mut w, rule);
    w.join(ALPHA, 1, "Pat", &pid(1));
    assert!(runs(&w, rule).is_empty(), "not a member: no run, nothing spent");
    w.rank(&pid(2), "Mem", "member");
    w.join(ALPHA, 2, "Mem", &pid(2));
    assert_eq!(w.told(ALPHA, &pid(2)), ["Hello, member."]);
    w.leave(ALPHA, 2);
    w.advance(30);
    w.join(ALPHA, 2, "Mem", &pid(2));
    assert_eq!(runs(&w, rule).len(), 1, "its cooldown, for that server and player");
    w.join(BRAVO, 2, "Mem", &pid(2));
    assert_eq!(runs(&w, rule).len(), 2, "another server is its own");
    w.rank(&pid(3), "Other", "moderator");
    w.join(ALPHA, 3, "Other", &pid(3));
    assert_eq!(runs(&w, rule).len(), 3, "another player is their own");
    // The most an hour, on each server (P21)
    let mut few = EventRule::new("Few", Trigger::Leave, vec![Step::Say { to: Where::Here, text: "bye {player}".into(), color: None }]);
    few.per_hour = 2;
    let few = keep(&mut w, few);
    for n in 1..=3 {
        w.leave(ALPHA, n);
        w.join(ALPHA, n, &format!("P{n}"), &pid(n));
    }
    w.leave(BRAVO, 2);
    assert_eq!(runs(&w, few).len(), 3, "two on Alpha, then Alpha's hour is full; Bravo's is its own");
}

#[test]
fn a_timer_rule_counts_from_the_server_up_takes_turns_and_waits_for_someone_to_read_it() {
    let mut w = World::new();
    w.server(ALPHA);
    let mut rule = EventRule::new("Turns", Trigger::Every { minutes: 1 }, vec![Step::SayInTurn { to: Where::Here, texts: vec!["One {server}".into(), "Two".into()] }]);
    rule.only_if.push(Condition::Players { server: None, at_least: 1, at_most: 128 });
    let rule = keep(&mut w, rule);
    w.tick(); // its clock starts
    w.advance(60);
    assert!(w.said(ALPHA).is_empty() && runs(&w, rule).is_empty(), "nobody on: it waits for its next time");
    w.join(ALPHA, 1, "Ann", &pid(1));
    w.advance(60);
    w.advance(60);
    w.advance(60);
    assert_eq!(w.said(ALPHA), ["One Alpha", "Two", "One Alpha"]);
    assert_eq!(runs(&w, rule).len(), 3);
}

#[test]
fn an_interval_rules_turns_carry_on_across_a_restart() {
    // Decided 22 December 2026: 10 messages an hour apart and a restart every few hours never reached
    // the later ones, each restart beginning again from the first
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let rule = EventRule::new("Tips", Trigger::Every { minutes: 1 }, vec![Step::SayInTurn { to: Where::Here, texts: vec!["One".into(), "Two".into(), "Three".into()] }]);
    let rule = keep(&mut w, rule);
    w.tick();
    w.advance(60);
    w.advance(60);
    assert_eq!((w.said(ALPHA), w.said(BRAVO)), (vec!["One".to_owned(), "Two".to_owned()], vec!["One".to_owned(), "Two".to_owned()]));
    // An update: Huragok starts again, and each server goes on where it was
    w.restart(Settings::default());
    w.tick();
    w.advance(60);
    w.advance(60);
    assert_eq!(w.said(ALPHA), ["One", "Two", "Three", "One"]);
    assert_eq!(w.said(BRAVO), ["One", "Two", "Three", "One"]);
    // A dry run asked for by hand moves nothing on, kept or not
    w.restart(Settings::default());
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let trial = w.vergil.rule_trial(&cx, rule, ALPHA).unwrap();
    assert!(trial.said[0].ends_with("“Two”"), "{:?}", trial.said);
    w.tick();
    w.advance(60);
    assert_eq!(w.said(ALPHA).last().map(String::as_str), Some("Two"));
}

#[test]
fn past_twenty_lines_a_minute_on_a_server_the_rest_are_dropped_and_said_in_the_run() {
    let mut w = World::new();
    w.server(ALPHA);
    let rule = keep(&mut w, EventRule::new("Loud", Trigger::Join, vec![Step::Say { to: Where::Here, text: "{player} is here".into(), color: None }; 8]));
    for n in 1..=3 {
        w.join(ALPHA, n, &format!("P{n}"), &pid(n));
    }
    assert_eq!(w.said(ALPHA).len(), 20, "20 lines in the minute, of 24");
    let last = runs(&w, rule).pop().unwrap().2;
    assert_eq!(last.matches("skipped: the chat limit (20 lines a minute on Alpha)").count(), 4, "{last}");
    w.advance(61);
    w.join(ALPHA, 4, "P4", &pid(4));
    assert_eq!(w.said(ALPHA).len(), 28, "a minute on, there's room again");
}

#[test]
fn a_dry_run_plans_and_records_never_sends_and_where_vergil_is_off_nothing_runs() {
    let mut w = World::with(Settings { dry_run: true, ..Settings::default() });
    w.server(ALPHA);
    w.consoles.entry(BRAVO).or_default();
    w.vergil.server_added(BRAVO, "Bravo", Some(VergilMode::Off));
    w.connect(BRAVO);
    let rule = keep(&mut w, welcome());
    w.join(ALPHA, 1, "Ann", &pid(1));
    assert!(w.told(ALPHA, &pid(1)).is_empty() && w.said(ALPHA).is_empty());
    assert_eq!(runs(&w, rule), [("dry".into(), pid(1), "tell Ann on Alpha: dry run, not sent; say on Alpha: dry run, not sent".into())]);
    assert!(w.has_log("rule Welcome fired on Alpha for Ann (dry run)"));
    w.join(BRAVO, 2, "Bo", &pid(2));
    assert_eq!(runs(&w, rule).len(), 1, "Vergil off on Bravo: its rules run nothing there");
}

#[test]
fn a_rules_shuffle_and_team_move_go_on_the_ledger_as_vergils_with_source_rule_and_a_vote_can_be_cancelled() {
    let mut w = World::new();
    w.server(ALPHA);
    // A rule that moves a player says who (safety 2): here, anyone without a rank
    let mut sorter = EventRule::new("Sorter", Trigger::Join, vec![Step::MovePlayer { team: "blue".into() }]);
    sorter.only_if.push(Condition::PlayerRank { rank: Rank::Player, or_above: false });
    keep(&mut w, sorter);
    keep(&mut w, EventRule::new("Shuffle", Trigger::GameStart, vec![Step::Shuffle]));
    let mut votes = EventRule::new("No kicks", Trigger::Vote { subject: Some("kick".into()) }, vec![Step::CancelVote, Step::TellPlayer { text: "No kick votes here, {player}: {target} stays.".into() }]);
    votes.cooldown = 0;
    keep(&mut w, votes);
    w.join(ALPHA, 1, "Ann", &pid(1));
    w.join(ALPHA, 2, "Bo", &pid(2));
    assert_eq!(w.sent_word(ALPHA, "team").iter().map(|l| l.args.join(" ")).collect::<Vec<_>>(), [format!("{} blue", pid(1)), format!("{} blue", pid(2))]);
    assert!(w.sent_word(ALPHA, "team").iter().all(|l| l.by.as_deref() == Some("Vergil")));
    w.event(ALPHA, "phase", json!({"phase": "no_game"}));
    w.event(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1);
    let ledger = w.ledger();
    assert_eq!(ledger.iter().filter(|(kind, source, _, dry)| (kind == "team" || kind == "shuffle") && source == "rule" && !dry).count(), 3, "{ledger:?}");
    let reason: String = w.db.conn().query_row("SELECT reason FROM actions WHERE kind = 'team' ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(reason, "to Blue team (rule: Sorter)");
    // A kick vote: the caller is the player (P21), the one voted against is {target}
    w.event(ALPHA, "vote", json!({"caller": "Ann", "state": "called", "subject": "kick Bo"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 1);
    assert_eq!(w.told(ALPHA, &pid(1)), ["No kick votes here, Ann: Bo stays."]);
    // No lobby or round: the shuffle waits for none
    w.status(ALPHA, json!({"phase": "no_game", "server_phase": "loading", "map": "Guardian", "mode": "Slayer"}));
    w.event(ALPHA, "phase", json!({"phase": "finished"}));
    w.event(ALPHA, "phase", json!({"phase": "playing"}));
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1, "skipped: loading");
}

#[test]
fn a_rules_shuffle_skips_a_server_that_deals_or_evens_its_own_teams_and_says_why() {
    // Decided 22 December 2026: a server dealing its teams by skill, or evening them in a round, keeps
    // them; a random shuffle would undo the deal
    let mut w = World::new();
    w.server(ALPHA);
    let rule = keep(&mut w, EventRule::new("Shuffle", Trigger::GameStart, vec![Step::Shuffle, Step::Say { to: Where::Here, text: "Shuffled".into(), color: None }]));
    let teams = |auto: &str, round_balance: bool| json!({"auto": auto, "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": round_balance, "round_votes": [], "skill": "recent"});
    let start = |w: &mut World, own: serde_json::Value| {
        w.status(ALPHA, json!({"phase": "no_game", "server_phase": "lobby", "map": "Guardian", "mode": "Team Slayer", "teams": own}));
        w.event(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
        w.event(ALPHA, "server_phase", json!({"phase": "in_game", "since": 1}));
        w.advance(61);
        w.event(ALPHA, "phase", json!({"phase": "finished"}));
    };
    start(&mut w, teams("balance", false));
    assert!(w.sent_word(ALPHA, "shuffle").is_empty());
    let result = |w: &World| runs(w, rule).last().map(|r| r.2.clone()).unwrap_or_default();
    assert!(result(&w).contains("skipped: Alpha deals its own teams (auto = \"balance\" in its dedicated.toml)"), "{}", result(&w));
    assert_eq!(w.said(ALPHA), ["Shuffled"], "the next step goes on");
    start(&mut w, teams("off", true));
    assert!(w.sent_word(ALPHA, "shuffle").is_empty());
    assert!(result(&w).contains("skipped: Alpha evens its own teams (round_balance in its dedicated.toml)"), "{}", result(&w));
    // Neither: shuffled
    start(&mut w, teams("off", false));
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1);
}

#[test]
fn a_wait_holds_the_next_step_on_vergils_tick_and_a_post_goes_to_the_bot() {
    let mut w = World::new();
    w.server(ALPHA);
    let rule = keep(
        &mut w,
        EventRule::new(
            "Later",
            Trigger::Join,
            vec![
                Step::TellPlayer { text: "first".into() },
                Step::Wait { seconds: 10 },
                Step::TellPlayer { text: "then".into() },
                Step::Post { channel: "123456789012345678".into(), text: "{player} joined {server} @everyone".into() },
            ],
        ),
    );
    w.join(ALPHA, 1, "Ann", &pid(1));
    assert_eq!(w.told(ALPHA, &pid(1)), ["first"]);
    assert_eq!(runs(&w, rule)[0].2, "tell Ann on Alpha: done; wait 10 s; tell Ann on Alpha: under way; post to Discord: under way", "kept as it goes");
    w.advance(5);
    assert_eq!(w.told(ALPHA, &pid(1)), ["first"]);
    w.advance(5);
    assert_eq!(w.told(ALPHA, &pid(1)), ["first", "then"]);
    assert_eq!(w.posts, [("123456789012345678".to_owned(), "Ann joined Alpha @everyone".to_owned())], "the bot's outbox stops the ping");
    assert_eq!(runs(&w, rule)[0].2, "tell Ann on Alpha: done; wait 10 s; tell Ann on Alpha: done; post to Discord: handed to the Discord bot");
    w.post_answer = Err("20 rule posts are waiting already".into());
    w.join(ALPHA, 2, "Bo", &pid(2));
    w.advance(10);
    assert!(runs(&w, rule)[1].2.ends_with("post to Discord: not posted (20 rule posts are waiting already)"), "{:?}", runs(&w, rule));
}

#[test]
fn an_outage_fires_each_down_rule_on_its_own_and_back_after_never_a_stop_on_purpose() {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    w.join(BRAVO, 1, "Ann", &pid(1));
    w.rank(&pid(1), "Ann", "admin");
    let short = keep(&mut w, EventRule::new("Short", Trigger::Down { seconds: 60 }, vec![Step::TellStaff { rank: Rank::Admin, place: Place::Others, text: "{server} down {down}".into() }]));
    let long = keep(&mut w, EventRule::new("Long", Trigger::Down { seconds: 300 }, vec![Step::Say { to: Where::Others, text: "{server} still down".into(), color: None }]));
    let back = keep(&mut w, EventRule::new("Back", Trigger::Back, vec![Step::Say { to: Where::Every, text: "{server} is back".into(), color: None }]));
    w.vergil.server_down(ALPHA, Down::Running);
    w.disconnect(ALPHA);
    w.advance(30);
    w.advance(30);
    assert_eq!(w.told(BRAVO, &pid(1)), ["Alpha down 1 minute"]);
    w.advance(240);
    assert_eq!(w.said(BRAVO), ["Alpha still down"], "each threshold on its own (P21)");
    w.connect(ALPHA);
    w.tick();
    assert!(w.said(ALPHA).contains(&"Alpha is back".to_owned()) && w.said(BRAVO).contains(&"Alpha is back".to_owned()));
    // A stop made on purpose is no outage
    w.vergil.server_down(ALPHA, Down::OnPurpose);
    w.disconnect(ALPHA);
    w.advance(400);
    w.connect(ALPHA);
    w.tick();
    assert_eq!((runs(&w, short).len(), runs(&w, long).len(), runs(&w, back).len()), (1, 1, 1));
    // A crash is, even with its console never seen dropping
    w.vergil.server_down(ALPHA, Down::Crashed);
    w.disconnect(ALPHA);
    w.advance(61);
    assert_eq!(runs(&w, short).len(), 2);
}

#[test]
fn back_follows_only_an_outage_a_down_rule_said_never_one_its_cooldown_held_back() {
    // The templates outage-to-discord (a cooldown of 30 minutes) and back-up: Alpha crashes twice in 20 minutes
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let mut down = EventRule::new("Down", Trigger::Down { seconds: 120 }, vec![Step::Say { to: Where::Others, text: "{server} is down".into(), color: None }]);
    down.cooldown = 1800;
    let down = keep(&mut w, down);
    let back = keep(&mut w, EventRule::new("Back", Trigger::Back, vec![Step::Say { to: Where::Others, text: "{server} is back up".into(), color: None }]));
    w.vergil.server_down(ALPHA, Down::Running);
    w.disconnect(ALPHA);
    w.advance(121);
    w.connect(ALPHA);
    w.tick();
    assert_eq!(w.said(BRAVO), ["Alpha is down", "Alpha is back up"]);
    // Again 20 minutes later: its "down" is held by the cooldown, so nobody hears it's back from an outage never said
    w.advance(1200);
    w.vergil.server_down(ALPHA, Down::Running);
    w.disconnect(ALPHA);
    w.advance(121);
    w.connect(ALPHA);
    w.tick();
    assert_eq!(w.said(BRAVO), ["Alpha is down", "Alpha is back up"]);
    assert_eq!((runs(&w, down).len(), runs(&w, back).len()), (1, 1));
}

#[test]
fn an_at_rule_due_while_huragok_started_again_is_said_late_once_and_never_twice() {
    // WALL0 is 08:00 UTC; the rule says it at 08:01 every day, and last did yesterday
    let mut w = World::new();
    w.server(ALPHA);
    let mut rule = EventRule::new("Daily", Trigger::At { clock: "1 8 * * *".into() }, vec![Step::Say { to: Where::Here, text: "Daily".into(), color: None }]);
    rule.zone = Some("UTC".into());
    let rule = keep(&mut w, rule);
    Book::new(w.db.conn())
        .add_event_rule_run(&vergil::book::RunRow { time: WALL0 - 86400 + 60, rule, name: "Daily".into(), server: Some(ALPHA), player: String::new(), how: vergil::book::RunHow::Ran, result: "said".into() })
        .unwrap();
    w.advance(58);
    // An update stops Huragok at 08:00:58; it's back at 08:01:30
    w.elapsed += std::time::Duration::from_secs(32);
    w.restart(Settings::default());
    w.tick();
    assert_eq!(w.said(ALPHA), ["Daily"], "said late, not lost");
    // Again at 08:01:50, having said it: not twice
    w.elapsed += std::time::Duration::from_secs(20);
    w.restart(Settings::default());
    w.tick();
    w.advance(60);
    assert_eq!(w.said(ALPHA), ["Daily"]);
    assert_eq!(runs(&w, rule).len(), 2, "yesterday's and today's");
}

#[test]
fn a_status_asked_before_a_game_started_but_handed_over_after_never_starts_it_again() {
    // The service's refresh asks status, then players and health, and hands them over once the last has answered: a
    // game that starts between status's answer and then reaches Vergil first
    let mut w = World::new();
    w.server(ALPHA);
    keep(&mut w, EventRule::new("Start", Trigger::GameStart, vec![Step::Say { to: Where::Here, text: "{mode} on {map} is starting".into(), color: None }]));
    keep(&mut w, EventRule::new("End", Trigger::GameEnd, vec![Step::Say { to: Where::Here, text: "Good game".into(), color: None }]));
    let lobby = json!({"phase": "no_game", "server_phase": "lobby", "map": "Guardian", "mode": "Slayer", "max_players": 16});
    let playing = json!({"phase": "playing", "server_phase": "in_game", "map": "Guardian", "mode": "Slayer", "max_players": 16});
    w.status(ALPHA, lobby.clone());
    let asked = w.clock().mono;
    w.elapsed += std::time::Duration::from_secs(1);
    w.event(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.event(ALPHA, "server_phase", json!({"phase": "in_game", "since": 1}));
    w.status_asked(ALPHA, lobby, asked);
    w.advance(30);
    w.status(ALPHA, playing.clone()); // the next refresh
    assert_eq!(w.said(ALPHA), ["Slayer on Guardian is starting"], "one game, one start");
    // Its end the same way: no start after it, no second end
    let asked = w.clock().mono;
    w.elapsed += std::time::Duration::from_secs(1);
    w.event(ALPHA, "phase", json!({"phase": "finished", "map": "Guardian", "mode": "Slayer"}));
    w.status_asked(ALPHA, playing, asked);
    w.advance(30);
    w.status(ALPHA, json!({"phase": "finished", "server_phase": "post_game", "map": "Guardian", "mode": "Slayer", "max_players": 16}));
    assert_eq!(w.said(ALPHA), ["Slayer on Guardian is starting", "Good game"]);
}

#[test]
fn a_players_read_asked_before_a_join_or_a_leave_never_undoes_it() {
    let mut w = World::new();
    w.server(ALPHA);
    keep(&mut w, EventRule::new("Welcome", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}".into() }]));
    let empty = keep(&mut w, EventRule::new("Empty", Trigger::Empty, vec![Step::Say { to: Where::Others, text: "{server} emptied".into(), color: None }]));
    w.server(BRAVO);
    w.refresh(ALPHA);
    // 0.10.12: the join names nobody yet. The refresh's players answered just before it, handed over after
    let asked = w.clock().mono;
    w.elapsed += std::time::Duration::from_secs(1);
    w.join_nameless(ALPHA, 5, &pid(5));
    w.players_asked(ALPHA, &json!({"players": [], "max_players": 16}), asked);
    w.named(ALPHA, 5, "Cy");
    w.advance(30);
    w.refresh(ALPHA);
    assert_eq!(w.told(ALPHA, &pid(5)), ["Hi Cy"], "welcomed once named, as a visit");
    // A leave the same way: the reading that still lists them doesn't bring them back, so the server empties once
    let asked = w.clock().mono;
    let listed = json!({"players": [{"number": 5, "id": pid(5), "name": "Cy", "team": "red"}], "max_players": 16});
    w.elapsed += std::time::Duration::from_secs(1);
    w.leave(ALPHA, 5);
    w.players_asked(ALPHA, &listed, asked);
    w.advance(30);
    w.refresh(ALPHA);
    assert_eq!(runs(&w, empty).len(), 1, "{:?}", w.said(BRAVO));
}

#[test]
fn medals_kills_and_the_frame_rate_fire_their_rules() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join_on(ALPHA, 1, "Ann", &pid(1), "red");
    w.join_on(ALPHA, 2, "Bo", &pid(2), "blue");
    w.join_on(ALPHA, 3, "Cy", &pid(3), "blue");
    w.refresh(ALPHA); // who's who by engine number
    let tell = |text: &str| vec![Step::TellPlayer { text: text.into() }];
    keep(&mut w, EventRule::new("Medal", Trigger::Medal { medals: vec!["Perfection".into()] }, tell("{medal}! Well played, {player}.")));
    keep(&mut w, EventRule::new("First", Trigger::FirstKill, tell("First blood on {victim}")));
    keep(&mut w, EventRule::new("Two", Trigger::KillsReached { kills: 2 }, tell("{kills} kills")));
    keep(&mut w, EventRule::new("Traitor", Trigger::Betrayal, tell("That was {victim}, your teammate")));
    let mut lag = EventRule::new("Lag", Trigger::FrameRateUnder { fps: 30 }, vec![Step::Say { to: Where::Here, text: "{fps} fps on {server}".into(), color: None }]);
    lag.cooldown = 0;
    keep(&mut w, lag);
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.medal(&cx, ALPHA, &pid(1), "Ann", "Double Kill");
    w.vergil.medal(&cx, ALPHA, &pid(1), "Ann", "Perfection");
    w.settle();
    assert_eq!(w.told(ALPHA, &pid(1)), ["Perfection! Well played, Ann."]);
    w.event(ALPHA, "phase", json!({"phase": "no_game"}));
    w.event(ALPHA, "phase", json!({"phase": "playing"}));
    w.event(ALPHA, "kill", json!({"killer": "1", "victim": "2"}));
    w.event(ALPHA, "kill", json!({"killer": "1", "victim": "3"}));
    w.event(ALPHA, "kill", json!({"killer": "2", "victim": "3"}));
    assert_eq!(w.told(ALPHA, &pid(1))[1..], ["First blood on Bo", "2 kills"]);
    assert_eq!(w.told(ALPHA, &pid(2)), ["That was Cy, your teammate"]);
    for fps in [60, 45, 25, 20, 31, 12] {
        let clock = w.clock();
        let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
        w.vergil.frame_rate(&cx, ALPHA, fps);
        w.settle();
    }
    assert_eq!(w.said(ALPHA), ["25 fps on Alpha", "12 fps on Alpha"], "under 30 after a reading at 30 or more");
    // A rule for one server runs only there
    let mut there = EventRule::new("Bravo only", Trigger::Join, tell("hi"));
    there.servers = Scope::Some(vec![BRAVO]);
    keep(&mut w, there);
    w.join(ALPHA, 4, "Dee", &pid(4));
    assert!(w.told(ALPHA, &pid(4)).is_empty());
}

#[test]
fn a_dry_run_asked_for_by_hand_plans_with_whom_it_would_reach_now_and_sends_nothing_until_sent_for_real() {
    // Stage 5 (design/rules-engine.md): a made-up firing on a chosen server, its conditions and limits left aside
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    w.join(BRAVO, 1, "Ann", &pid(1));
    w.rank(&pid(1), "Ann", "moderator");
    let mut rule = EventRule::new(
        "Lag",
        Trigger::FrameRateUnder { fps: 30 },
        vec![
            Step::Say { to: Where::Here, text: "{server} is behind: {fps} fps".into(), color: None },
            Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: "Lag on {server}".into() },
            Step::Wait { seconds: 5 },
            Step::Post { channel: "123456789012345678".into(), text: "{server} lags".into() },
        ],
    );
    rule.only_if.push(Condition::Players { server: None, at_least: 5, at_most: 128 });
    rule.per_hour = 1;
    let rule = keep(&mut w, rule);
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let trial = w.vergil.rule_trial(&cx, rule, ALPHA).unwrap();
    assert_eq!(
        trial.said,
        ["say on Alpha: “Alpha is behind: 29 fps”", "tell Ann on Bravo: “Lag on Alpha”", "wait 5 s", "post in Discord's channel 123456789012345678: “Alpha lags”"],
        "its condition (5 on) and its limits left aside; the staff on now told, wherever they are; a reading just under its 30"
    );
    w.settle();
    assert!(w.said(ALPHA).is_empty() && w.told(BRAVO, &pid(1)).is_empty() && runs(&w, rule).is_empty(), "nothing sent, nothing kept");
    // Sent for real: exactly those steps, a run of its own as a test, which never counts toward the limits
    for _ in 0..2 {
        let clock = w.clock();
        let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
        w.vergil.rule_trial_send(&cx, trial.clone()).unwrap();
        w.settle();
        w.advance(5);
    }
    assert_eq!(w.said(ALPHA), ["Alpha is behind: 29 fps", "Alpha is behind: 29 fps"], "its most an hour (1) never counts a test");
    assert_eq!(w.told(BRAVO, &pid(1)), ["Lag on Alpha", "Lag on Alpha"]);
    assert_eq!(w.posts.len(), 2);
    let kept = runs(&w, rule);
    assert_eq!(kept.iter().map(|(how, _, _)| how.as_str()).collect::<Vec<_>>(), ["test", "test"]);
    assert!(kept[0].2.starts_with("say on Alpha: done; tell Ann on Bravo: done; wait 5 s; post to Discord: handed to the Discord bot"), "{kept:?}");
    // A trigger with a player: a made-up one, whom the server can't tell anything
    let welcome = keep(&mut w, EventRule::new("Hi", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}".into() }]));
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let trial = w.vergil.rule_trial(&cx, welcome, ALPHA).unwrap();
    assert_eq!(trial.said, ["tell Example Player on Alpha: “Hi Example Player”"]);
    // Nobody to tell, and a server whose console isn't connected
    let staff = keep(&mut w, EventRule::new("Admins", Trigger::Full, vec![Step::TellStaff { rank: Rank::Faculty, place: Place::Any, text: "full".into() }]));
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    assert_eq!(w.vergil.rule_trial(&cx, staff, ALPHA).unwrap().said, ["tell the staff: nobody faculty or above is on"]);
    w.disconnect(BRAVO);
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    assert!(w.vergil.rule_trial(&cx, staff, BRAVO).unwrap_err().contains("Bravo's console isn't connected"));
    assert!(w.vergil.rule_trial(&cx, 999, ALPHA).unwrap_err().contains("no event rule 999"));
}
