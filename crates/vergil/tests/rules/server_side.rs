//! What reaches a server as such: votes cancelled for whoever's votes are away, `!restartserver`, `!respawn`, the
//! voice toggles (B2: the one write into a server's `dedicated.toml`, always put back, through Huragok's restart too),
//! interval messages (C8), notices at the next join, and the local connection's requests.

use serde_json::json;
use vergil::{Ask, Settings};

use crate::world::*;

fn staffed() -> (World, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, admin)
}

#[test]
fn a_player_whose_votes_are_away_has_each_vote_cancelled_until_given_back() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!novote bravo 10m spamming votes");
    assert!(w.said(ALPHA)[0].starts_with("[-_-] OBEY POSTED LIMITS! Admin took Bravo"), "{:?}", w.said(ALPHA));
    w.event(ALPHA, "vote", json!({"state": "called", "caller": "Bravo", "subject": "kick Admin"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 1);
    assert!(w.told_all(ALPHA, &id('b')).contains("Your vote was cancelled: Admin took your votes away for another 10 minutes (spamming votes)."));
    // Someone sharing the name could have called it: never theirs to lose
    w.join(ALPHA, 7, "Bravo", &id('7'));
    w.clear();
    w.event(ALPHA, "vote", json!({"state": "called", "caller": "Bravo", "subject": "endgame"}));
    assert!(w.sent_word(ALPHA, "cancelvote").is_empty());
    // Called under the other's name with the server's suffix: still theirs
    w.event(ALPHA, "vote", json!({"state": "called", "caller": "Bravo (BBB)", "subject": "endgame"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 1);
    w.chat(ALPHA, &admin, &format!("!allowvote {}", id('b')));
    w.clear();
    w.event(ALPHA, "vote", json!({"state": "called", "caller": "Bravo (BBB)", "subject": "endgame"}));
    assert!(w.sent_word(ALPHA, "cancelvote").is_empty(), "given back");
}

#[test]
fn on_a_program_without_the_immune_list_a_vote_to_kick_a_ranked_player_is_cancelled() {
    let mut w = World::new();
    w.consoles.entry(ALPHA).or_default().no_immune = true;
    w.server(ALPHA);
    let member = id('e');
    w.rank(&member, "Member", "member");
    w.join(ALPHA, 2, "Member", &member);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.event(ALPHA, "vote", json!({"state": "called", "caller": "Bravo", "subject": "kick Member"}));
    assert_eq!(w.sent_word(ALPHA, "cancelvote").len(), 1);
    assert!(w.said(ALPHA).iter().any(|l| l.contains("is a member here: no vote can kick them.")));
    // On one with the list, the server refuses it itself (0.9 says why in its log, and the caller is told)
    let mut w = World::new();
    w.server(ALPHA);
    w.rank(&member, "Member", "member");
    w.join(ALPHA, 2, "Member", &member);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.vote_refused(&cx, ALPHA, "Bravo", "Member can't be vote-kicked on this server.");
    w.settle();
    assert!(w.told_all(ALPHA, &id('b')).contains("[^_^] BE A HERO! REPORT VIOLATORS! Member"));
}

#[test]
fn restartserver_asks_the_superintendent_with_its_countdown_or_after_the_game() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!restartserver 7m an update");
    let ask = &w.restarts[0];
    assert_eq!((ask.server, ask.countdown, ask.after_game, ask.reason.as_str(), ask.by.as_str()), (ALPHA, Some(420), false, "an update", "Admin"));
    w.chat(ALPHA, &admin, "!restartserver gameover");
    assert!(w.restarts[1].after_game);
    w.chat(ALPHA, &admin, "!restartserver 2h");
    assert!(w.told_all(ALPHA, &admin).contains("an hour at most"));
}

#[test]
fn respawn_moves_a_player_away_and_back_during_a_round_of_a_team_game() {
    let (mut w, admin) = staffed();
    let bravo = id('b');
    w.event(ALPHA, "phase", json!({"phase": "playing"}));
    w.refresh(ALPHA); // the service's read of who's on: their team comes with them
    w.chat(ALPHA, &bravo, "!respawn");
    let moves: Vec<Vec<String>> = w.sent_word(ALPHA, "team").into_iter().map(|l| l.args).collect();
    assert_eq!(moves, [vec![bravo.clone(), "blue".into()], vec![bravo.clone(), "red".into()]]);
    w.chat(ALPHA, &bravo, "!respawn");
    assert!(w.told_all(ALPHA, &bravo).contains("You can respawn yourself once a minute."));
    w.chat(ALPHA, &admin, "!respawn bravo stuck");
    assert_eq!(w.sent_word(ALPHA, "team").len(), 4, "admins respawn someone else, and wait for nothing");
    w.event(ALPHA, "phase", json!({"phase": "lobby"}));
    w.chat(ALPHA, &admin, "!respawn bravo");
    assert!(w.told_all(ALPHA, &admin).contains("There's no round under way"));
}

#[test]
fn a_voice_toggle_writes_the_servers_block_and_is_put_back_through_huragoks_restart() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!toggleglobal off 10m");
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_global".to_owned())), Some(&false));
    assert!(w.said(ALPHA).contains(&"[-.-] PLEASE REMAIN CALM! Admin turned global voice (V) off for 10 minutes.".to_owned()));
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles WHERE until IS NOT NULL"), 1, "what to put back is kept");
    w.restart(Settings::default());
    w.clear();
    w.advance(601);
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_global".to_owned())), None, "a key only the toggle wrote comes out again: [defaults] applies");
    assert!(w.said(ALPHA).contains(&"[^_^] YOUR TAX DOLLARS AT WORK! Global voice (V) is back on after 10 minutes.".to_owned()));
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles"), 0);
}

#[test]
fn a_timed_toggle_of_a_server_huragok_forgot_is_dropped_and_said_once() {
    // The audit of 7 December 2026, A15: its folder gone, the service forgets the server, and its file can't be found
    // any more: the toggle was tried again every minute for good, a warning each time
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!toggleglobal off 10m");
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles"), 1, "{}", w.told_all(ALPHA, &admin));
    w.vergil.server_gone(ALPHA);
    *w.files.broken.borrow_mut() = true;
    w.logs.clear();
    for _ in 0..30 {
        w.advance(60);
    }
    let said = w.logs.iter().filter(|l| l.contains("global voice (V)")).count();
    assert_eq!(said, 1, "said once: {:?}", w.logs);
    assert!(w.has_log("this server isn't looked after any more, so its toggle is dropped"), "{:?}", w.logs);
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles"), 0, "dropped");
}

#[test]
fn togglevoice_is_ten_minutes_off_and_typed_again_back_on_and_a_setting_changed_since_is_left_alone() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!togglevoice");
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice".to_owned())), Some(&false));
    w.chat(ALPHA, &admin, "!togglevoice");
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice".to_owned())), None, "back on now");
    w.chat(ALPHA, &admin, "!toggleteam off 5m");
    w.files.own.borrow_mut().insert((ALPHA, "voice_team".to_owned()), true); // the host turned it on by hand meanwhile
    w.advance(301);
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_team".to_owned())), Some(&true), "anyone changing it meanwhile wins");
    assert!(w.has_log("was changed since"));
    w.chat(ALPHA, &admin, "!toggleglobal sideways");
    assert!(w.told_all(ALPHA, &admin).contains("Use: !toggleglobal [on | off] [time]"));
    w.chat(ALPHA, &admin, "!togglechat");
    assert!(w.told_all(ALPHA, &admin).contains("Unknown command !togglechat"), "no !togglechat: chat off would hide the command that brings it back");
}

#[test]
fn interval_messages_take_turns_wait_for_players_and_go_once_a_minute_at_most() {
    // Timer rules since schema 11 (E9): written as `huragok messages add` writes them
    let mut w = World::new();
    let book = vergil::Book::new(w.db.conn());
    for (server, every, text) in [(None, 60, "Join our Discord"), (None, 60, "Be nice"), (Some(ALPHA), 120, "Alpha only")] {
        book.add_message(server, every, text, "Host", 0).unwrap().unwrap();
    }
    let (rules, _) = book.event_rules().unwrap();
    let listed: Vec<(i64, u32, Option<i64>, Vec<String>)> =
        rules.iter().filter_map(|r| vergil::book::interval_shape(r).map(|(m, s, t)| (r.id, m, s, t.to_vec()))).collect();
    let both = vec!["Join our Discord".to_owned(), "Be nice".to_owned()];
    assert_eq!(listed, [(1, 1, None, both), (2, 2, Some(ALPHA), vec!["Alpha only".to_owned()])], "one rule for each server and interval");
    assert_eq!(rules[1].name, "Interval messages, every 2 minutes, on Alpha");
    assert!(book.add_message(None, 30, "Too often", "Host", 0).unwrap().unwrap_err().contains("once a minute at most"));
    assert!(book.add_message(Some(99), 60, "Nowhere", "Host", 0).unwrap().unwrap_err().contains("there's no server 99"));
    w.boot();
    w.server(ALPHA);
    w.server(BRAVO);
    w.advance(61);
    assert!(w.said(ALPHA).is_empty(), "nobody on: its next time");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    for _ in 0..4 {
        w.advance(61);
    }
    let said = w.said(ALPHA);
    assert!(said.contains(&"Join our Discord".to_owned()) && said.contains(&"Be nice".to_owned()), "{said:?}");
    assert!(said.contains(&"Alpha only".to_owned()));
    assert!(w.said(BRAVO).is_empty(), "nobody on Bravo");
    let turns: Vec<&String> = said.iter().filter(|l| *l != "Alpha only").collect();
    assert!(turns.windows(2).all(|pair| pair[0] != pair[1]), "the same interval's take turns: {said:?}");
}

#[test]
fn a_warning_to_someone_away_waits_and_is_given_at_their_next_join() {
    let (mut w, admin) = staffed();
    let bravo = id('b');
    w.leave(ALPHA, 4);
    w.chat(ALPHA, &admin, &format!("!warn {bravo} spawn killing"));
    assert_eq!(w.count("SELECT count(*) FROM notices WHERE delivered IS NULL"), 1);
    w.join(BRAVO, 2, "Bravo", &bravo);
    assert!(w.told_all(BRAVO, &bravo).contains("[o_o] OBEY POSTED LIMITS! Warning from Admin: spawn killing"));
    assert_eq!(w.count("SELECT count(*) FROM notices WHERE delivered IS NOT NULL"), 1);
}

#[test]
fn the_local_connection_lists_players_and_bans_kicks_mutes_and_clears_strikes_as_the_host() {
    let (mut w, _) = staffed();
    let bravo = id('b');
    let players = w.ask(Ask::Players { server: None });
    assert!(players.ok);
    assert_eq!(players.listed.len(), 2);
    assert!(players.message.contains(&format!("Bravo {} (#4) [Alpha]  player", &bravo[..8])), "{}", players.message);
    let reply = w.ask(Ask::Act { verb: "mute".into(), player: "Bravo".into(), time: Some("30m".into()), reason: "spam".into(), how: Default::default() });
    assert!(reply.ok && reply.message.contains("is muted on every server for 30 minutes"), "{}", reply.message);
    let by: String = w.db.conn().query_row("SELECT by_name || '/' || source || '/' || by_rank FROM actions", [], |r| r.get(0)).unwrap();
    assert_eq!(by, "Host/huragok/host", "the local connection is the host (D24)");
    let reply = w.ask(Ask::Act { verb: "kick".into(), player: bravo[..8].into(), time: Some("1h".into()), reason: String::new(), how: Default::default() });
    assert!(reply.ok, "{}", reply.message);
    assert!(w.banned_on(BRAVO, &bravo));
    let reply = w.ask(Ask::Act { verb: "ban".into(), player: "Nobody Here".into(), time: None, reason: String::new(), how: Default::default() });
    assert!(!reply.ok && reply.message.contains("Nobody called 'Nobody Here'"), "{}", reply.message);
    let reply = w.ask(Ask::Strikes { player: bravo.clone() });
    assert!(reply.ok && reply.message.contains("no strikes"));
    let reply = w.ask(Ask::Act { verb: "frobnicate".into(), player: bravo.clone(), time: None, reason: String::new(), how: Default::default() });
    assert!(!reply.ok);
}

#[test]
fn the_local_connections_time_and_reason_stay_apart_a_time_that_doesnt_read_refused_and_a_reason_only_a_reason() {
    // The audit of 7 December 2026, A1: the window's (and the terminal's) Time and Reason were joined into one line and
    // read again by words: "1 hour" muted for good, a reason starting "7d" made a ban a 7-day kick
    let (mut w, _) = staffed();
    let bravo = id('b');
    let duration = |w: &World, kind: &str| -> Option<Option<i64>> {
        w.db.conn().query_row("SELECT duration FROM actions WHERE kind = ?1", [kind], |r| r.get(0)).ok()
    };
    let reply = w.ask(Ask::Act { verb: "mute".into(), player: bravo.clone(), time: Some("1 hour".into()), reason: "spam".into(), how: Default::default() });
    assert!(!reply.ok && reply.message.contains("'1 hour' isn't a time"), "{}", reply.message);
    assert_eq!(duration(&w, "mute"), None, "nothing done");
    assert!(!w.muted_on(ALPHA, &bravo));
    let reply = w.ask(Ask::Act { verb: "mute".into(), player: bravo.clone(), time: Some(" 1h ".into()), reason: "spam".into(), how: Default::default() });
    assert!(reply.ok && reply.message.contains("for 1 hour"), "{}", reply.message);
    let reason: String = w.db.conn().query_row("SELECT reason FROM actions WHERE kind = 'mute'", [], |r| r.get(0)).unwrap();
    assert_eq!(reason, "spam", "the quotes that keep it a reason aren't kept");
    // A reason that starts with a time, or with perm, is only a reason: a ban with no time is for good
    let reply = w.ask(Ask::Act { verb: "ban".into(), player: bravo.clone(), time: None, reason: "7d of griefing, then ban evasion".into(), how: Default::default() });
    assert!(reply.ok && reply.message.contains("is banned from every server for good"), "{}", reply.message);
    assert_eq!(duration(&w, "ban"), Some(None));
    let reason: String = w.db.conn().query_row("SELECT reason FROM actions WHERE kind = 'ban'", [], |r| r.get(0)).unwrap();
    assert_eq!(reason, "7d of griefing, then ban evasion");
    w.join(ALPHA, 5, "Echo", &id('9'));
    let reply = w.ask(Ask::Act { verb: "kick".into(), player: id('9'), time: None, reason: "perm camping".into(), how: Default::default() });
    assert!(reply.ok && reply.message.contains("is kicked off every server: 10 minutes"), "a plain kick, not a ban: {}", reply.message);
    // perm in the Time box is for good, as typed in game
    let reply = w.ask(Ask::Act { verb: "kick".into(), player: id('9'), time: Some("perm".into()), reason: String::new(), how: Default::default() });
    assert!(reply.ok && reply.message.contains("for good"), "{}", reply.message);
}

#[test]
fn what_only_mattered_for_moments_is_forgotten() {
    let (mut w, admin) = staffed();
    w.rule(vergil::WordRule::new(1, "rude").with_words(["meanie"]).with_steps([vergil::Step::new(1, vergil::Does::Mute(60))]));
    w.chat(ALPHA, &id('b'), "hello");
    w.chat(ALPHA, &admin, "!mute player 10m");
    w.chat(ALPHA, &id('b'), "meanie");
    assert!(w.vergil.kept() > 0);
    w.advance(3601);
    assert_eq!(w.vergil.kept(), 0, "nothing grows forever (X5)");
}

#[test]
fn say_passvote_and_cancelvote_go_to_the_console_as_whoever_typed_them_and_its_answer_comes_back() {
    // Decided 1 December 2026: kept, in regular use
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!passvote");
    w.chat(ALPHA, &admin, "!cancelvote");
    w.chat(ALPHA, &admin, "!say Back in five minutes");
    for word in ["passvote", "cancelvote", "say"] {
        let sent = w.sent_word(ALPHA, word);
        assert_eq!(sent.len(), 1, "{word}");
        assert_eq!(sent[0].by.as_deref(), Some("Admin"), "{word}: sent as whoever typed it");
    }
    assert_eq!(w.sent_word(ALPHA, "say")[0].args, ["Back in five minutes"]);
    assert!(w.sent_word(BRAVO, "passvote").is_empty(), "only the server it's typed on");
    assert!(w.told_all(ALPHA, &admin).contains("sent"), "the console's answer, told back");
    // What the console refuses is said, and a player isn't an admin
    w.consoles.entry(ALPHA).or_default().refuse.push("passvote".to_owned());
    w.chat(ALPHA, &admin, "!passvote");
    assert!(w.told_all(ALPHA, &admin).contains("Couldn't: passvote refused"));
    w.chat(ALPHA, &id('b'), "!passvote");
    assert!(w.told_all(ALPHA, &id('b')).contains("!passvote is for admins and up."));
    w.chat(ALPHA, &admin, "!say");
    assert!(w.told_all(ALPHA, &admin).contains("Use: !say <text>"));
}

#[test]
fn a_server_line_from_the_terminal_goes_as_say_for_the_host_and_how_it_went_comes_back_by_its_ticket() {
    // huragok say (D27): the console's own say, as !say sends it, for whoever the terminal names (the host by default)
    let (mut w, _) = staffed();
    let ticket = w.vergil.say_as(ALPHA, "Restarting at 4\u{7}: back soon", "").unwrap();
    w.settle();
    let sent = w.sent_word(ALPHA, "say");
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].args.as_slice(), sent[0].by.as_deref()), (&["Restarting at 4: back soon".to_owned()][..], Some("Host")), "control characters out");
    assert_eq!(w.said, [(ticket, true, String::new())]);
    // A long line is wrapped as chat lines, one job
    let long = "word ".repeat(80);
    let second = w.vergil.say_as(BRAVO, &long, "Alice").unwrap();
    w.settle();
    assert!(w.sent_word(BRAVO, "say").len() > 1 && w.sent_word(BRAVO, "say").iter().all(|l| l.by.as_deref() == Some("Alice")));
    assert_eq!(w.said.last().map(|s| (s.0, s.1)), Some((second, true)));
    // Refused by the server: said why; not connected or nothing to say: refused before anything goes
    w.consoles.entry(ALPHA).or_default().refuse.push("say".to_owned());
    let refused = w.vergil.say_as(ALPHA, "hello", "").unwrap();
    w.settle();
    assert_eq!(w.said.last().map(|s| (s.0, s.1)), Some((refused, false)));
    assert!(w.said.last().is_some_and(|s| s.2.contains("refused")), "{:?}", w.said);
    w.disconnect(BRAVO);
    assert_eq!(w.vergil.say_as(BRAVO, "hello", ""), Err("its console isn't connected".to_owned()));
    assert_eq!(w.vergil.say_as(ALPHA, " \u{1b} ", ""), Err("there's nothing to say".to_owned()));
}

#[test]
fn a_key_the_toggles_wrote_for_good_is_remembered_and_comes_out_when_switched_back() {
    // Python's commands_toggled, kept apart from a timer running (voice_toggled): whether the block set the key itself
    // before the toggles first touched it
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!toggleglobal off");
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_global".to_owned())), Some(&false));
    assert_eq!(w.count("SELECT count(*) FROM voice_toggled WHERE had_own = 0"), 1, "the block didn't have it: the toggles wrote it");
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles"), 0, "no timer: it stays");
    w.restart(Settings::default());
    w.chat(ALPHA, &admin, "!toggleglobal on");
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_global".to_owned())), None, "back to what [defaults] gives: the key comes out");
    assert_eq!(w.count("SELECT count(*) FROM voice_toggled"), 0);
}

#[test]
fn a_toggle_given_no_time_while_a_timer_runs_stays_for_good() {
    // As the Python version (toggles.py: no time drops the timer): before voice_toggled the timer was left running,
    // and put the setting back when it was up
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!toggleglobal off 10m");
    w.chat(ALPHA, &admin, "!toggleglobal off");
    assert_eq!(w.count("SELECT count(*) FROM voice_toggles"), 0, "no timer: it stays");
    w.advance(601);
    assert_eq!(w.files.own.borrow().get(&(ALPHA, "voice_global".to_owned())), Some(&false), "still off");
}
