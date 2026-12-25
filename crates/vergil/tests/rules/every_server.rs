//! Every server, one truth (C1, C2): Huragok's list of what's in force, put on every server's own list; bans a server's
//! own admin gives taken in; echoes matched one for one and never taken for a new action (X12), through Huragok's
//! restart too (X6); the ledger recording every action as it's decided.

use serde_json::json;
use vergil::{Answer, Settings};

use crate::world::*;

fn admin_world() -> (World, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let alice = id('a');
    w.rank(&alice, "Alice", "admin");
    w.join(ALPHA, 1, "Alice", &alice);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, alice)
}

#[test]
fn a_ban_reaches_every_server_and_one_that_connects_later_or_lost_its_list_gets_it() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.chat(ALPHA, &alice, "!ban bravo cheating");
    assert!(w.banned_on(ALPHA, &bravo) && w.banned_on(BRAVO, &bravo));
    let ban = &w.sent_word(BRAVO, "ban")[0];
    assert_eq!((ban.args[1].as_str(), ban.by.as_deref()), ("cheating (every server)", Some("Alice")));
    assert!(w.told_all(ALPHA, &alice).contains(&format!("Bravo {} (#4) [Alpha] is banned from every server for good", &bravo[..8])));
    assert_eq!(w.ledger(), [("ban".into(), "command".into(), "every".into(), false)], "one row: its echoes are no new actions");
    // A server added since, or one whose list was reset: put on as its console connects
    w.server(CHARLIE);
    assert!(w.banned_on(CHARLIE, &bravo));
    w.consoles.get_mut(&BRAVO).unwrap().bans.clear();
    w.disconnect(BRAVO);
    w.connect(BRAVO);
    assert!(w.banned_on(BRAVO, &bravo));
    assert_eq!(w.count("SELECT count(*) FROM actions"), 1, "putting it back is no new action either");
}

#[test]
fn an_unban_lifts_it_everywhere_and_a_server_away_meanwhile_takes_it_off_as_it_connects() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.chat(ALPHA, &alice, "!ban bravo cheating");
    w.disconnect(BRAVO);
    w.advance(10);
    w.chat(ALPHA, &alice, &format!("!unban {bravo}"));
    assert!(!w.banned_on(ALPHA, &bravo));
    assert!(w.banned_on(BRAVO, &bravo), "away: it still has it");
    w.connect(BRAVO);
    assert!(!w.banned_on(BRAVO, &bravo), "lifted while it was away: taken off now");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'ban' AND lifted IS NULL"), 0);
}

#[test]
fn a_frozen_servers_late_echo_neither_bans_again_nor_undoes_an_unban() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.consoles.get_mut(&BRAVO).unwrap().frozen = true;
    w.chat(ALPHA, &alice, "!ban bravo 2h echo test");
    assert!(w.banned_on(ALPHA, &bravo));
    w.chat(ALPHA, &alice, &format!("!unban {bravo}"));
    assert!(!w.banned_on(ALPHA, &bravo));
    // A minute later Bravo thaws: the ban it held, then the unban, carried out and announced late
    w.advance(60);
    w.thaw(BRAVO);
    assert!(!w.banned_on(BRAVO, &bravo), "the unban held after it still lifts it");
    assert!(!w.banned_on(ALPHA, &bravo), "the late echo isn't a new ban: not put on every server again");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE lifted IS NULL"), 1, "only the immune entry of Alice's rank; no ban in force");
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'ban'"), 1, "their record: the one ban");
    assert_eq!(w.vergil.echoes_waiting(), 0, "each echo used its mark up");
}

#[test]
fn the_echo_tracker_outlives_huragoks_restart() {
    let (mut w, alice) = admin_world();
    w.consoles.get_mut(&BRAVO).unwrap().frozen = true;
    w.chat(ALPHA, &alice, "!ban bravo spam");
    assert_eq!(w.count("SELECT count(*) FROM echoes WHERE server = 2 AND kind = 'ban'"), 1, "kept in the database");
    // Huragok restarts while Bravo is frozen; then Bravo thaws and announces the ban
    let held = std::mem::take(&mut w.consoles.get_mut(&BRAVO).unwrap().held);
    w.restart(Settings::default());
    w.consoles.get_mut(&BRAVO).unwrap().held = held;
    w.consoles.get_mut(&BRAVO).unwrap().frozen = true;
    w.thaw(BRAVO);
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'ban'"), 1, "still matched, never a new action");
    assert_eq!(w.count("SELECT count(*) FROM echoes WHERE server = 2 AND kind = 'ban'"), 0);
}

#[test]
fn a_refused_command_unmarks_its_echo_and_one_with_no_answer_keeps_it() {
    let (mut w, alice) = admin_world();
    w.consoles.get_mut(&BRAVO).unwrap().refuse.push("ban".into());
    w.chat(ALPHA, &alice, "!ban bravo spam");
    assert_eq!(w.count("SELECT count(*) FROM echoes WHERE server = 2"), 0, "refused: nothing will be announced");
    let ok: i64 = w.db.conn().query_row("SELECT ok FROM actions", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, 1, "the first server (where they were) took it");
    w.consoles.get_mut(&BRAVO).unwrap().refuse.clear();
    w.consoles.get_mut(&BRAVO).unwrap().frozen = true;
    w.chat(ALPHA, &alice, "!ban bravo spam again");
    assert!(w.count("SELECT count(*) FROM echoes WHERE server = 2") >= 1, "timed out: it may still run, so it's still waited for");
}

#[test]
fn an_action_is_on_the_ledger_before_any_server_answers() {
    let (mut w, _) = admin_world();
    // The answers never come (the job given up, Huragok closing): the ban is recorded all the same
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
    let reply = w.vergil.request(&cx, vergil::Ask::Act { verb: "ban".into(), player: id('b'), time: None, reason: "spam".into(), how: Default::default() }, "");
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'ban'"), 1, "recorded as it's decided, before any answer");
    let sends: Vec<vergil::Job> = w.vergil.take_effects().into_iter().filter_map(|e| if let vergil::Effect::Send(job) = e { Some(job) } else { None }).collect();
    assert!(sends.iter().any(|j| j.lines.iter().any(|l| l.word == "ban")));
    // The answers come: refused everywhere. The ledger says so
    for job in sends {
        let answers = job.lines.iter().map(|_| Answer::Reply { ok: false, text: "Could not save the ban".into(), data: json!(null) }).collect();
        let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
        w.vergil.answered(&cx, job.ticket, answers);
    }
    let (ok, reply): (i64, String) = w.db.conn().query_row("SELECT ok, reply FROM actions WHERE kind = 'ban'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((ok, reply.as_str()), (0, "Could not save the ban"));
}

#[test]
fn a_ban_a_servers_own_admin_gives_is_taken_in_and_reaches_every_server() {
    let (mut w, _) = admin_world();
    let grok = id('7');
    w.event(ALPHA, "ban", json!({"id": grok, "name": "Grok", "by": "LilGremlin", "reason": "spam bot", "expires": 0}));
    assert!(w.banned_on(BRAVO, &grok), "the game's own /ban is every server's (21 November 2026)");
    let ban = &w.sent_word(BRAVO, "ban")[0];
    assert_eq!((ban.args[1].as_str(), ban.by.as_deref()), ("spam bot", Some("LilGremlin")));
    assert!(w.sent_word(ALPHA, "ban").is_empty(), "never back onto the server it was given on");
    assert_eq!(w.ledger(), [("ban".into(), "game".into(), "every".into(), false)]);
    // An unban there, by someone, lifts it everywhere
    w.event(ALPHA, "unban", json!({"target": grok, "by": "LilGremlin"}));
    assert!(!w.banned_on(BRAVO, &grok));
}

#[test]
fn an_admins_ban_of_a_fellow_admin_stays_on_its_server_and_a_name_ending_rcon_isnt_the_console() {
    let (mut w, alice) = admin_world();
    let mallory = id('9');
    w.join(ALPHA, 9, "Mallory (RCON)", &mallory);
    w.clear();
    w.event(ALPHA, "ban", json!({"id": alice, "name": "Alice", "by": "Mallory (RCON)", "reason": "", "expires": 0}));
    assert!(w.sent_word(BRAVO, "ban").is_empty(), "the game lets only its admins ban: an admin's ban of an admin stays put");
    assert_eq!(w.ledger(), [("ban".into(), "game".into(), "one".into(), false)]);
    assert_eq!(w.count("SELECT count(*) FROM ranks WHERE rank = 'admin'"), 1, "and takes no rank");
    // Of a moderator, it's every server's
    let mo = id('d');
    w.rank(&mo, "Mo", "moderator");
    w.event(ALPHA, "ban", json!({"id": mo, "name": "Mo", "by": "Mallory (RCON)", "reason": "", "expires": 0}));
    assert!(w.banned_on(BRAVO, &mo));
    let sql = format!("SELECT count(*) FROM ranks WHERE player = (SELECT id FROM players WHERE player_id = '{mo}')");
    assert_eq!(w.count(&sql), 0, "a ban for good takes the rank");
}

#[test]
fn a_ban_on_a_servers_own_list_from_while_huragok_was_down_is_taken_in_at_its_look() {
    let mut w = World::new();
    let grok = id('7');
    w.consoles.entry(ALPHA).or_default().bans.push(json!({"id": grok, "name": "Grok", "reason": "spam", "banned_by": "LilGremlin", "banned_at": WALL0 - 100}));
    w.consoles.entry(ALPHA).or_default().bans.push(json!({"id": id('6'), "name": "Voted", "reason": "", "banned_by": "vote", "banned_at": WALL0 - 100}));
    w.server(BRAVO);
    w.server(ALPHA);
    assert!(w.banned_on(BRAVO, &grok), "taken in, so every server's");
    assert!(!w.banned_on(BRAVO, &id('6')), "a vote's stays its server's");
    assert_eq!(w.ledger(), [("ban".into(), "list".into(), "every".into(), false)]);
}

#[test]
fn a_ban_whose_giver_isnt_known_is_put_on_every_server_saying_no_empty_by() {
    // One on Huragok's list with no action behind it (an address the Python version brought): seen in the switch's
    // rehearsal, 2026-12-23, as "(by ) put on this server's list"
    let mut w = World::new();
    w.db.conn().execute("INSERT INTO standing (kind, ip, since) VALUES ('ban', '203.0.113.9', ?1)", [WALL0 - 100]).unwrap();
    w.server(ALPHA);
    assert!(w.sent_word(ALPHA, "ban").iter().any(|line| line.args.first().map(String::as_str) == Some("203.0.113.9")), "put on as it connects");
    assert!(w.has_log("put on this server's list"));
    assert!(!w.has_log("(by )"), "no empty giver said");
}

#[test]
fn a_timed_kick_is_the_servers_timed_ban_on_every_server_and_letting_back_never_lifts_a_ban() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.chat(ALPHA, &alice, "!kick bravo 7d cheating");
    let ban = &w.sent_word(BRAVO, "ban")[0];
    assert_eq!(ban.args[1], "604800s");
    assert_eq!(ban.args[2], "Kicked off every server for 7 days: cheating", "the reason says it's a kick, and how far");
    assert!(w.told_all(ALPHA, &alice).contains("is kicked off every server for 7 days: the server tells them how long is left"));
    assert_eq!(w.ledger(), [("ban".into(), "command".into(), "every".into(), false)], "a ban with a time underneath");
    // A ban for good on top: letting them back from the kick lifts nothing
    w.chat(ALPHA, &alice, &format!("!ban {bravo} for good this time"));
    w.clear();
    w.chat(ALPHA, &alice, &format!("!pardon {bravo}"));
    assert!(w.sent_word(ALPHA, "unban").is_empty() && w.sent_word(BRAVO, "unban").is_empty(), "the server's unban would lift the ban too");
    assert!(w.banned_on(ALPHA, &bravo));
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'ban' AND lifted IS NULL"), 1);
}

#[test]
fn a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.chat(ALPHA, &alice, "!kick bravo camping");
    assert!(!w.on(ALPHA, &bravo));
    w.clear();
    w.join(BRAVO, 3, "Bravo", &bravo);
    let lines = w.sent_to(BRAVO);
    assert!(lines.iter().any(|l| l.starts_with(&format!("kick {bravo} Kicked off every server by Alice (on Alpha): camping"))), "{lines:?}");
    assert!(lines.iter().any(|l| *l == format!("pardon {bravo}")), "let straight back: the server's own count isn't run up");
    // !pardon on any server lets them back on every one
    w.chat(ALPHA, &alice, &format!("!pardon {bravo}"));
    w.clear();
    w.join(BRAVO, 3, "Bravo", &bravo);
    assert!(w.sent_word(BRAVO, "kick").is_empty());
}

/// Vergil's fixer (December 2026): a let-back goes to every server, and 0.10.12 refuses a pardon on a server that
/// didn't kick them. The first server's answer alone was the case's: kicked on Bravo and let back from Alpha, the
/// moderator was told "Couldn't let back Bravo on Alpha" and the case failed, though Bravo let them back. Now it went
/// through where any server let them back, and the case says where; refused everywhere, it's said once.
#[test]
fn a_let_back_goes_through_where_any_server_lets_them_back_and_says_where() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.leave(ALPHA, 4);
    w.join(BRAVO, 4, "Bravo", &bravo);
    w.chat(ALPHA, &alice, "!kick bravo camping");
    assert!(!w.on(BRAVO, &bravo), "kicked on Bravo");
    w.consoles.get_mut(&ALPHA).unwrap().refuse.push("pardon".into()); // as 0.10.12: they weren't kicked there
    w.clear();
    w.chat(ALPHA, &alice, &format!("!pardon {bravo}"));
    assert_eq!(w.sent_word(BRAVO, "pardon").len(), 1);
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("is let back on every server") && !told.contains("Couldn't"), "{told}");
    let (ok, reply): (i64, String) = w.db.conn().query_row("SELECT ok, reply FROM actions WHERE kind = 'pardon'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(ok, 1, "{reply}");
    assert_eq!(reply, "let back on Bravo; not on Alpha: pardon refused", "where it went through, and where not");
    // Refused on every server: the case failed, said once
    w.join(BRAVO, 4, "Bravo", &bravo);
    w.chat(ALPHA, &alice, "!kick bravo camping again");
    w.consoles.get_mut(&BRAVO).unwrap().refuse.push("pardon".into());
    w.clear();
    w.chat(ALPHA, &alice, &format!("!pardon {bravo}"));
    let told = w.told_all(ALPHA, &alice);
    assert_eq!(told.matches("Couldn't").count(), 1, "{told}");
    assert!(told.contains("Couldn't let back Bravo on any server: Alpha: pardon refused | Bravo: pardon refused"), "{told}");
    let ok: i64 = w.db.conn().query_row("SELECT ok FROM actions WHERE kind = 'pardon' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, 0);
}

#[test]
fn a_kick_a_servers_admin_gives_reaches_every_server_and_a_votes_stays() {
    let (mut w, _) = admin_world();
    let bravo = id('b');
    w.join(BRAVO, 2, "Bravo", &bravo);
    w.clear();
    w.event(ALPHA, "kick", json!({"id": bravo, "name": "Bravo", "by": "vote", "reason": "", "seconds": 600}));
    assert!(w.sent_word(BRAVO, "kick").is_empty(), "a vote is players saying: leave this server");
    w.event(ALPHA, "kick", json!({"id": bravo, "name": "Bravo", "by": "LilGremlin", "reason": "rude", "seconds": 600}));
    assert!(!w.sent_word(BRAVO, "kick").is_empty(), "an admin's own kick is every server's");
    assert_eq!(w.ledger(), [("kick".into(), "vote".into(), "one".into(), false), ("kick".into(), "game".into(), "every".into(), false)]);
}

#[test]
fn a_mute_given_on_the_server_is_kept_and_an_unmute_anywhere_ends_it() {
    let (mut w, _) = admin_world();
    let bravo = id('b');
    w.event(ALPHA, "mute", json!({"id": bravo, "name": "Bravo", "by": "LilGremlin", "reason": "spam", "expires": 600}));
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE ends IS NOT NULL"), 1, "kept, for its time");
    w.leave(ALPHA, 4);
    w.clear();
    w.join(BRAVO, 4, "Bravo", &bravo);
    assert!(w.muted_on(BRAVO, &bravo), "it follows them to every server");
    w.event(BRAVO, "unmute", json!({"id": bravo, "by": "LilGremlin"}));
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL"), 0);
}

#[test]
fn a_servers_own_lighter_mute_over_huragoks_has_the_stacked_mute_sent_there_at_once() {
    // Decided 22 December 2026 (the audit of 7 December's design question 6, A): 0.10.12 holds one mute a
    // player, so an admin's own /mute Bravo voice 5m over a day's mute of both let them type for 5 minutes
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.chat(ALPHA, &alice, "!mute bravo 1d spam");
    w.clear();
    w.event(ALPHA, "mute", json!({"id": bravo, "name": "Bravo", "by": "LilGremlin", "reason": "mic", "kind": "voice", "expires": w.now() + 300}));
    let sent = w.sent_word(ALPHA, "mute");
    assert_eq!(sent.len(), 1, "sent there at once: {:?}", w.sent_to(ALPHA));
    let seconds: i64 = sent[0].args[1].trim_end_matches('s').parse().unwrap();
    assert_eq!(sent[0].args[0], bravo, "of both: a plain mute, no kind");
    assert!(seconds > 86_400, "the day and the 5 minutes stacked: {:?}", sent[0].args);
    assert_eq!(w.vergil.echoes_waiting(), 0, "its echo matched");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL"), 2, "both kept");
    // With no mute of Huragok's beside it, the server's own is left as it is
    w.join(ALPHA, 6, "Echo", &id('9'));
    w.clear();
    w.event(ALPHA, "mute", json!({"id": id('9'), "name": "Echo", "by": "LilGremlin", "reason": "mic", "kind": "voice", "expires": w.now() + 300}));
    assert!(w.sent_word(ALPHA, "mute").is_empty(), "{:?}", w.sent_to(ALPHA));
}

#[test]
fn a_mute_lifted_while_away_is_lifted_on_every_server_and_on_one_that_kept_it_at_their_return() {
    // The audit of 7 December 2026, A6: an unmute went only where they were, and 0.10.12 keeps a mute through a rejoin,
    // so the server that muted them still did when they came back, though !mutes said nobody was
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    let muted_there = |w: &mut World, server: i64| {
        w.consoles.get_mut(&server).unwrap().players.iter_mut().find(|p| p.1 == id('b')).unwrap().4 = true;
    };
    w.chat(ALPHA, &alice, "!mute bravo 1d spam");
    assert!(w.muted_on(ALPHA, &bravo));
    w.leave(ALPHA, 4);
    w.clear();
    w.chat(ALPHA, &alice, "!unmute bravo");
    assert!(w.told_all(ALPHA, &alice).contains("unmuted on every server"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!((w.sent_word(ALPHA, "unmute").len(), w.sent_word(BRAVO, "unmute").len()), (1, 1), "every server, though they're on none");
    // Back on Alpha, which kept its copy and says so: taken off there too
    w.clear();
    w.join(ALPHA, 7, "Bravo", &bravo);
    muted_there(&mut w, ALPHA);
    w.refresh(ALPHA);
    assert_eq!(w.sent_word(ALPHA, "unmute").len(), 1, "{:?}", w.sent_to(ALPHA));
    assert!(!w.muted_on(ALPHA, &bravo));
    assert_eq!(w.vergil.echoes_waiting(), 0, "its echo matched");
    // A mute given since they joined (an admin's own, taken in) is never undone by a look
    w.event(ALPHA, "mute", json!({"id": bravo, "name": "Bravo", "by": "LilGremlin", "reason": "spam", "expires": 0}));
    muted_there(&mut w, ALPHA);
    w.clear();
    w.advance(60);
    w.refresh(ALPHA);
    assert!(w.sent_word(ALPHA, "unmute").is_empty(), "{:?}", w.sent_to(ALPHA));
    // An admin's own unmute on one server goes to every other one too
    w.event(ALPHA, "unmute", json!({"id": bravo, "by": "LilGremlin"}));
    assert_eq!(w.sent_word(BRAVO, "unmute").len(), 1, "{:?}", w.sent_to(BRAVO));
}

#[test]
fn every_server_is_looked_at_again_every_ten_minutes() {
    let (mut w, alice) = admin_world();
    w.chat(ALPHA, &alice, "!ban bravo spam");
    w.consoles.get_mut(&BRAVO).unwrap().bans.clear();
    w.clear();
    w.advance(601);
    assert!(w.banned_on(BRAVO, &id('b')));
}

#[test]
fn a_reason_that_reads_as_a_time_gets_a_full_stop() {
    let (mut w, alice) = admin_world();
    w.chat(ALPHA, &alice, "!ban bravo \"30 minutes\"");
    assert_eq!(w.sent_word(ALPHA, "ban")[0].args[1], "30 minutes (every server)");
    assert_eq!(vergil::action::sent_reason("30 minutes"), "30 minutes.", "alone it would be how long: a ban for good would end in 30 minutes");
    assert_eq!(vergil::action::sent_reason("7d"), "7d.");
    assert_eq!(vergil::action::sent_reason("cheating"), "cheating");
}

#[test]
fn a_ban_list_as_0_10_12_gives_it_with_no_times_or_groups_is_still_read_right() {
    let grok = id('7');
    let mut w = World::new();
    {
        let alpha = w.consoles.entry(ALPHA).or_default();
        alpha.bare_list = true;
        alpha.bans.push(json!({"id": grok, "name": "Grok", "reason": "spam", "banned_by": "LilGremlin", "expires": null}));
        alpha.ips.push(json!({"ip": "198.51.100.9", "name": "Grok", "reason": "spam", "banned_by": "LilGremlin", "expires": null}));
    }
    w.server(ALPHA);
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'ban' AND lifted IS NULL"), 1, "the address banned with Grok goes with Grok's ban");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE ip IS NOT NULL"), 0);

    // A ban lifted on every server while one was away is known again by its giver and reason, and taken off there
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.consoles.get_mut(&BRAVO).unwrap().bare_list = true;
    w.chat(ALPHA, &alice, "!ban bravo cheating");
    w.disconnect(BRAVO);
    w.chat(ALPHA, &alice, &format!("!unban {bravo}"));
    w.connect(BRAVO);
    assert!(!w.banned_on(BRAVO, &bravo), "taken off as it connects");
    // Someone else's ban of them there, given since, is never undone
    w.consoles.get_mut(&BRAVO).unwrap().bans.push(json!({"id": bravo, "name": "Bravo", "reason": "mine", "banned_by": "LilGremlin", "expires": null}));
    w.disconnect(BRAVO);
    w.connect(BRAVO);
    assert!(w.banned_on(BRAVO, &bravo), "another's ban stands");
}

#[test]
fn on_0_10_12_a_ban_lifted_with_no_reason_never_undoes_a_later_ban_by_the_same_giver() {
    // Decided 22 December 2026 (the audit of 7 December's design question 4, A): with no time in the list,
    // a lifted ban is known by its giver and a reason containing its own; an empty one is in every reason, so a newer ban
    // by the same admin on a server of another install was undone at its next look
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    w.consoles.get_mut(&BRAVO).unwrap().bare_list = true;
    w.chat(ALPHA, &alice, "!ban bravo");
    w.chat(ALPHA, &alice, &format!("!unban {bravo}"));
    // Alice's own later ban of them on a server Huragok shares no ban list with, there as its look comes
    w.disconnect(BRAVO);
    w.consoles.get_mut(&BRAVO).unwrap().bans.push(json!({"id": bravo, "name": "Bravo", "reason": "griefing", "banned_by": "Alice", "expires": null}));
    w.clear();
    w.connect(BRAVO);
    assert!(w.sent_word(BRAVO, "unban").is_empty(), "{:?}", w.sent_to(BRAVO));
    assert!(w.banned_on(BRAVO, &bravo), "the later ban stands");
}

#[test]
fn bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart() {
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    let member = id('e');
    w.rank(&member, "Member", "member");
    w.join(ALPHA, 6, "Member", &member);
    w.chat(ALPHA, &alice, "!kick member 1h");
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&member).unwrap(), vergil::Rank::Member, "a kick with a time leaves their rank");
    w.chat(ALPHA, &alice, "!ban bravo cheating");
    w.restart(vergil::Settings::default());
    w.join(ALPHA, 1, "Alice", &alice);
    w.chat(ALPHA, &alice, "!bans");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("by Alice (for good): cheating") && told.contains("kicked"), "{told}");
    w.clear();
    w.chat(ALPHA, &alice, "!kicks");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("Member") && told.contains("(59m left)"), "the kicks list outlasts a restart: {told}");
    let number: String = told[told.find("Member").unwrap()..].split("(@").nth(1).unwrap().chars().take_while(char::is_ascii_digit).collect();
    w.clear();
    w.chat(ALPHA, &alice, &format!("!pardon @{number}"));
    assert!(w.told_all(ALPHA, &alice).contains("is let back on every server"), "{}", w.told_all(ALPHA, &alice));
    assert!(!w.banned_on(BRAVO, &member));
    w.advance(3601);
    w.chat(ALPHA, &alice, &format!("!pardon {bravo}"));
    assert!(w.told_all(ALPHA, &alice).contains("isn't kept off by a kick now"), "a ban isn't a kick to let back from");
}

#[test]
fn an_addresss_ban_is_lifted_by_its_number_from_bans_and_a_number_naming_nobody_lifts_nothing() {
    // The audit of 7 December 2026, A5: !bans numbered an address's ban for !unban, but the pick carried an empty
    // player ID: the ban stayed, `unban ""` went to every server, a player with no ID was made, and it said "unbanned"
    let (mut w, alice) = admin_world();
    let ip = "198.51.100.7";
    w.event(ALPHA, "ban", json!({"ip": ip, "by": "Alice", "reason": "ban evasion", "expires": 0}));
    let in_force = |w: &World| w.count("SELECT count(*) FROM standing WHERE kind = 'ban' AND ip = '198.51.100.7' AND lifted IS NULL");
    assert_eq!(in_force(&w), 1);
    assert!(w.banned_on(BRAVO, ip), "on every server's list");
    let number = |told: &str| -> String { told.split("(@").nth(1).unwrap_or_default().chars().take_while(char::is_ascii_digit).collect() };
    w.chat(ALPHA, &alice, "!bans");
    let at = number(&w.told_all(ALPHA, &alice));
    assert!(!at.is_empty(), "{}", w.told_all(ALPHA, &alice));
    w.clear();
    w.chat(ALPHA, &alice, &format!("!unban @{at}"));
    assert!(w.told_all(ALPHA, &alice).contains("is unbanned on every server (case"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(in_force(&w), 0, "lifted on Huragok's list");
    assert!(!w.banned_on(BRAVO, ip), "and on the server's");
    assert!(w.sent_word(BRAVO, "unban").iter().all(|l| l.args[0] == ip), "{:?}", w.sent_word(BRAVO, "unban"));
    assert_eq!(w.count("SELECT count(*) FROM players WHERE player_id = ''"), 0, "no player with no ID");
    // A banned name's @number names nobody to unban: nothing done, nothing recorded
    w.chat(ALPHA, &alice, "!banname Zed");
    w.clear();
    w.chat(ALPHA, &alice, "!bannames");
    let at = number(&w.told_all(ALPHA, &alice));
    let cases = w.count("SELECT count(*) FROM actions");
    w.chat(ALPHA, &alice, &format!("!unban @{at}"));
    assert!(w.told_all(ALPHA, &alice).contains(&format!("@{at} names no player to unban.")), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(w.count("SELECT count(*) FROM actions"), cases);
    assert_eq!(w.count("SELECT count(*) FROM players WHERE player_id = ''"), 0);
}

#[test]
fn in_game_an_address_is_never_said_and_is_lifted_by_its_number_only() {
    // Decided 22 December 2026 (the audit of 7 December's design question 3, A): game chat is read by
    // everyone on; full addresses only in the window and on Discord's staff side
    let (mut w, alice) = admin_world();
    let ip = "198.51.100.7";
    w.event(ALPHA, "ban", json!({"ip": ip, "by": "Alice", "reason": "ban evasion", "expires": 0}));
    w.chat(ALPHA, &alice, "!bans");
    let told = w.told_all(ALPHA, &alice);
    assert!(told.contains("an address (@1): banned") && !told.contains(ip), "{told}");
    w.clear();
    w.chat(ALPHA, &alice, "!bans 198.51");
    assert!(w.told_all(ALPHA, &alice).contains("Nobody is banned."), "never found by what's typed: {}", w.told_all(ALPHA, &alice));
    w.chat(ALPHA, &alice, &format!("!unban {ip}"));
    assert!(w.told_all(ALPHA, &alice).contains("In game an address is lifted by its @number"), "{}", w.told_all(ALPHA, &alice));
    assert!(w.sent_word(BRAVO, "unban").is_empty(), "nothing done");
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'unban'"), 0);
    // On Discord's staff side and in the window, the address is said, and typed
    let staff = vergil::Member { member: "3000".into(), name: "Alice".into(), rank: vergil::Rank::Admin, player: None, server: None };
    let listed = w.discord(&staff, "bans", "");
    assert!(listed.message.contains(&format!("{ip} (@")), "{}", listed.message);
    let lifted = w.ask(vergil::Ask::Act { verb: "unban".into(), player: ip.into(), time: None, reason: String::new(), how: Default::default() });
    assert!(lifted.ok && lifted.message.contains("that address is unbanned on every server"), "{}", lifted.message);
}

#[test]
fn an_address_unbanned_from_the_terminal_with_a_reason_is_the_address() {
    // `huragok unban 198.51.100.7 --reason x`: the reason comes after the address in the words Vergil reads, and the
    // address was read only when it was the whole line, so it was looked up as a player's name (decided 22
    // December 2026; part A's N2)
    let (mut w, _alice) = admin_world();
    let ip = "198.51.100.7";
    w.event(ALPHA, "ban", json!({"ip": ip, "by": "Alice", "reason": "ban evasion", "expires": 0}));
    let lifted = w.ask(vergil::Ask::Act { verb: "unban".into(), player: ip.into(), time: None, reason: "appeal accepted".into(), how: Default::default() });
    assert!(lifted.ok && lifted.message.contains("that address is unbanned on every server"), "{}", lifted.message);
    assert!(!w.sent_word(BRAVO, "unban").is_empty(), "sent to every server");
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'unban'"), 1);
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'unban' AND reason = 'appeal accepted'"), 1, "its reason kept with it");
}

#[test]
fn a_reason_given_for_a_lift_is_kept_with_it_on_the_ledger() {
    // `huragok unban X --reason y`, and the window's and the console's card Reason with Unban, Unmute or Pardon: the
    // lift was written with an empty reason, so the reason typed for it never reached the ledger, as a mute's or a
    // ban's does (the window's fixer's N2, 23 December 2026)
    let (mut w, alice) = admin_world();
    let bravo = id('b');
    let act = |verb: &str, time: Option<&str>, reason: &str| vergil::Ask::Act {
        verb: verb.into(),
        player: bravo.clone(),
        time: time.map(str::to_owned),
        reason: reason.into(),
        how: Default::default(),
    };
    let reason_of = |w: &World, kind: &str| -> String {
        w.db.conn().query_row("SELECT reason FROM actions WHERE kind = ?1 ORDER BY id DESC LIMIT 1", [kind], |r| r.get(0)).unwrap()
    };
    assert!(w.ask(act("mute", Some("1h"), "spam")).ok);
    let lifted = w.ask(act("unmute", None, "said sorry"));
    assert!(lifted.ok && lifted.message.contains("is unmuted on every server"), "{}", lifted.message);
    assert_eq!(reason_of(&w, "unmute"), "said sorry");
    assert!(w.ask(act("kick", Some("1h"), "camping")).ok);
    let lifted = w.ask(act("pardon", None, "time served"));
    assert!(lifted.ok && lifted.message.contains("is let back on every server"), "{}", lifted.message);
    assert_eq!(reason_of(&w, "pardon"), "time served");
    assert!(w.ask(act("ban", None, "cheating")).ok);
    let lifted = w.ask(act("unban", None, "appeal accepted"));
    assert!(lifted.ok && lifted.message.contains("is unbanned on every server"), "{}", lifted.message);
    assert_eq!(reason_of(&w, "unban"), "appeal accepted");
    // A lift with no reason has none, as before
    assert!(w.ask(act("mute", Some("1h"), "spam")).ok);
    assert!(w.ask(act("unmute", None, "")).ok);
    assert_eq!(reason_of(&w, "unmute"), "");
    // Typed in game, the words after the player are the reason, as a mute's are
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert!(w.ask(act("mute", Some("1h"), "spam")).ok);
    w.clear();
    w.chat(ALPHA, &alice, "!unmute Bravo he apologized");
    assert!(w.told_all(ALPHA, &alice).contains("is unmuted on every server"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(reason_of(&w, "unmute"), "he apologized");
}
