//! Strikes acting: chat through the matcher and the ladder to the step's action on every server, what the player and
//! the server read (Vergil's lines, word for word), mutes kept through rejoins and restarts, names at join, dry runs,
//! exempt ranks, report-only rules.

use serde_json::json;
use vergil::time::{DAY, HOUR, MINUTE};
use vergil::{Does, Settings, Step, WordRule};

use crate::world::*;

fn slurs() -> WordRule {
    WordRule::new(1, "slurs").with_words(["badword"]).with_steps([
        Step::new(1, Does::Mute(DAY)),
        Step::new(2, Does::Kick(Some(HOUR))),
        Step::new(3, Does::Ban),
    ])
}

fn world() -> (World, String) {
    let mut w = World::new();
    w.rule(slurs());
    w.server(ALPHA);
    w.server(BRAVO);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.clear();
    (w, bravo)
}

#[test]
fn the_ladder_in_a_game_mute_then_kick_then_ban_on_every_server_with_vergils_words() {
    let (mut w, bravo) = world();
    w.chat(ALPHA, &bravo, "you badword");
    assert!(w.muted_on(ALPHA, &bravo));
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args[1], "86400s");
    assert_eq!(
        mute.args[2],
        "[o_O] KEEP IT CLEAN! That isn't allowed here (slurs, strike 1 of 2): muted for 1 day on every server. Next time: \
         kicked for 1 hour. Your ! commands won't work while you're muted."
    );
    assert_eq!(mute.by.as_deref(), Some("Vergil"));
    assert_eq!(w.said(ALPHA), [format!("[^_^] YOUR TAX DOLLARS AT WORK! Vergil caught Bravo {} (#4) [Alpha] (slurs, strike 1 of 2).", &bravo[..8])]);
    assert_eq!(w.ledger(), [("mute".into(), "vergil".into(), "every".into(), false)], "its echo was never a new action");
    // A burst of lines is one strike
    w.chat(ALPHA, &bravo, "badword badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 1);
    // The next strike: a kick that long, the server's timed ban on every server
    w.advance(11);
    w.chat(ALPHA, &bravo, "badword again");
    assert!(w.banned_on(ALPHA, &bravo) && w.banned_on(BRAVO, &bravo), "a timed kick reaches every server");
    let ban = &w.sent_word(BRAVO, "ban")[0];
    assert_eq!(ban.args[1], "3600s");
    assert!(ban.args[2].starts_with("[>_<] CRIME DOESN'T PAY! That isn't allowed here (slurs, strike 2 of 2): kicked for 1 hour on every server."), "{}", ban.args[2]);
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'kick' AND lifted IS NULL"), 1);
    // Back after it, and the ban for good
    w.event(ALPHA, "unban", json!({"target": bravo, "by": "time"}));
    w.consoles.get_mut(&ALPHA).unwrap().bans.clear();
    w.advance(3601);
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "badword");
    let ban = w.sent_word(ALPHA, "ban").last().cloned().unwrap();
    assert_eq!(ban.args.len(), 2, "no time: for good");
    assert!(ban.args[1].contains("banned for good on every server."), "{:?}", ban.args);
    assert!(!ban.args[1].contains("Next time"), "nothing comes after a ban");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'ban' AND lifted IS NULL"), 1);
}

#[test]
fn mutes_last_through_a_rejoin_and_a_restart_of_the_server() {
    let (mut w, bravo) = world();
    w.chat(ALPHA, &bravo, "badword");
    w.leave(ALPHA, 4);
    w.advance(60);
    w.clear();
    w.join(BRAVO, 2, "Bravo", &bravo);
    let mute = &w.sent_word(BRAVO, "mute")[0];
    assert!(mute.args[2].starts_with("[-_-] KEEP IT CLEAN! You're still muted (slurs, strike 1 of 2): 23 hours 59 minutes left."), "{:?}", mute.args);
    assert_eq!(mute.args[1], format!("{}s", DAY - 60), "for the time it has left");
    assert_eq!(w.count("SELECT count(*) FROM actions"), 1, "a mute put back isn't on the ledger (C4)");
    // The server restarted while Huragok's console was away: its mutes are gone, and Vergil puts this one back
    w.consoles.get_mut(&BRAVO).unwrap().players.iter_mut().for_each(|p| p.4 = false);
    w.disconnect(BRAVO);
    w.advance(10);
    w.clear();
    w.connect(BRAVO);
    assert!(w.muted_on(BRAVO, &bravo), "the mute the server lost comes back");
}

#[test]
fn a_strike_while_away_mutes_them_when_they_join_and_its_time_starts_then() {
    let (mut w, bravo) = world();
    w.leave(ALPHA, 4);
    let alice = id('a');
    w.rank(&alice, "Alice", "moderator");
    w.join(ALPHA, 1, "Alice", &alice);
    w.chat(ALPHA, &alice, &format!("!strike {} slurs voice", &bravo[..8]));
    assert!(w.told_all(ALPHA, &alice).contains("they're not on: muted as they next join"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE starts IS NULL"), 1, "waiting for them");
    // Someone else joining starts nothing
    w.join(ALPHA, 6, "Charlie", &id('c'));
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE starts IS NULL"), 1);
    w.advance(3 * HOUR);
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert_eq!(w.sent_word(ALPHA, "mute")[0].args[1], "86400s", "the whole day, from now they're back");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE starts IS NOT NULL"), 1);
}

#[test]
fn a_mute_the_server_lost_while_huragok_was_off_comes_back() {
    let (mut w, bravo) = world();
    w.chat(ALPHA, &bravo, "badword");
    w.restart(Settings::default());
    // Huragok was off; the server restarted meanwhile: Bravo is on, and not muted
    w.consoles.get_mut(&ALPHA).unwrap().players.iter_mut().for_each(|p| p.4 = false);
    w.clear();
    w.disconnect(ALPHA);
    w.connect(ALPHA);
    assert!(w.muted_on(ALPHA, &bravo));
    assert!(w.sent_word(ALPHA, "mute")[0].args[2].contains("You're still muted"));
}

#[test]
fn a_shorter_mute_from_the_server_running_out_brings_vergils_longer_one_back() {
    let (mut w, bravo) = world();
    w.chat(ALPHA, &bravo, "badword");
    w.clear();
    w.event(ALPHA, "unmute", json!({"id": bravo, "by": "time"}));
    assert!(w.muted_on(ALPHA, &bravo) || !w.sent_word(ALPHA, "mute").is_empty(), "put back");
    w.clear();
    w.event(ALPHA, "unmute", json!({"id": bravo, "by": "time"}));
    assert!(w.sent_word(ALPHA, "mute").is_empty(), "not twice within 5 s");
    // Someone's unmute ends Vergil's too: it isn't put back
    w.advance(6);
    w.event(ALPHA, "unmute", json!({"id": bravo, "by": "Admin"}));
    w.clear();
    w.leave(ALPHA, 4);
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert!(w.sent_word(ALPHA, "mute").is_empty());
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NOT NULL"), 1);
}

#[test]
fn a_mute_with_under_a_minute_left_isnt_put_back_when_the_servers_runs_out() {
    let mut w = World::new();
    w.rule(WordRule::new(1, "rude").with_words(["meanie"]).with_steps([Step::new(1, Does::Mute(2 * MINUTE))]));
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "meanie");
    w.advance(90);
    w.clear();
    w.event(ALPHA, "unmute", json!({"id": bravo, "by": "time"}));
    assert!(w.sent_word(ALPHA, "mute").is_empty(), "Vergil's own mute, ending as the server's did");
}

#[test]
fn dry_run_counts_its_strikes_apart_without_acting() {
    let mut w = World::new();
    w.rule(slurs());
    w.server(ALPHA);
    w.setting("server:1", "automod", "\"dry_run\"");
    w.vergil.server_added(ALPHA, "Alpha", Some(vergil::VergilMode::DryRun));
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.clear();
    w.chat(ALPHA, &bravo, "badword");
    assert!(w.sent.is_empty(), "nothing sent: {:?}", w.sent);
    assert_eq!(w.ledger(), [("mute".into(), "vergil".into(), "every".into(), true)]);
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE dry_run = 1"), 1);
    assert_eq!(w.count("SELECT count(*) FROM mutes"), 0);
    // Real strikes don't count the dry run's: on, the first real strike is the first
    w.vergil.server_added(ALPHA, "Alpha", Some(vergil::VergilMode::On));
    w.advance(11);
    w.chat(ALPHA, &bravo, "badword");
    assert!(w.sent_word(ALPHA, "mute")[0].args[2].contains("strike 1 of 2"));
}

#[test]
fn exempt_ranks_are_never_caught_and_staff_quoting_a_word_in_a_command_arent_struck() {
    let (mut w, bravo) = world();
    let alice = id('a');
    w.rank(&alice, "Alice", "admin");
    w.join(ALPHA, 1, "Alice", &alice);
    w.chat(ALPHA, &alice, "badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "admins and faculty: exempt");
    let mo = id('d');
    w.rank(&mo, "Mo", "moderator");
    w.join(ALPHA, 2, "Mo", &mo);
    w.chat(ALPHA, &mo, "!mute bravo 10m for saying badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "a moderator quoting the word in a command they may use isn't struck");
    w.advance(11);
    w.chat(ALPHA, &mo, "!banword badword slurs");
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE rule = 1"), 1, "one they may not use (admins') is chat");
    w.chat(ALPHA, &bravo, "!help badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 2, "a player's !help <word> is still chat");
}

#[test]
fn a_rule_that_only_reports_opens_a_ticket_and_does_nothing_in_game() {
    let mut w = World::new();
    w.rule(WordRule::new(2, "trashtalk").with_words(["noob"]).reporting());
    w.rule(slurs());
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.clear();
    w.chat(ALPHA, &bravo, "noob");
    assert!(w.sent.is_empty());
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0);
    assert_eq!(w.count("SELECT count(*) FROM tickets WHERE kind = 'vergil-heard' AND state = 'open'"), 1);
    // A report doesn't hold up a strike (audit 2026-11, 5.4)
    w.chat(ALPHA, &bravo, "badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 1);
    // A burst of reports is one ticket's lines, never a new ticket each
    w.advance(11);
    w.chat(ALPHA, &bravo, "noob noob");
    assert_eq!(w.count("SELECT count(*) FROM tickets"), 1);
}

#[test]
fn a_kick_with_a_mute_removes_them_then_mutes_them_once_back() {
    let mut w = World::new();
    w.rule(WordRule::new(1, "hate").with_words(["hateword"]).with_steps([Step::new(1, Does::KickThenMute { kick: None, mute: Some(DAY) })]));
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "hateword");
    assert!(!w.on(ALPHA, &bravo), "the server's own kick");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE starts IS NULL AND duration = 86400"), 1, "the mute waits");
    w.advance(10 * MINUTE);
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert_eq!(w.sent_word(ALPHA, "mute")[0].args[1], "86400s", "a whole day from their return (audit 2026-11, 5.10)");
}

#[test]
fn a_timed_kick_then_mute_starts_the_mute_as_the_kick_ends() {
    let mut w = World::new();
    w.rule(WordRule::new(1, "hate").with_words(["hateword"]).with_steps([Step::new(1, Does::KickThenMute { kick: Some(HOUR), mute: None })]));
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "hateword");
    assert!(w.banned_on(ALPHA, &bravo));
    let starts: i64 = w.db.conn().query_row("SELECT starts FROM mutes", [], |r| r.get(0)).unwrap();
    assert_eq!(starts, w.now() + HOUR as i64);
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE ends IS NULL"), 1, "then muted for good");
}

#[test]
fn a_bad_name_is_kicked_every_join_until_it_changes_with_no_strike_and_let_straight_back() {
    let mut w = World::new();
    w.rule(slurs());
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "xXbadwordXx", &bravo);
    assert_eq!(w.sent_to(ALPHA).iter().filter(|l| l.starts_with("kick ") || l.starts_with("pardon ")).count(), 2, "{:?}", w.sent_to(ALPHA));
    let kick = &w.sent_word(ALPHA, "kick")[0];
    assert_eq!(kick.args[1], "[o_O] KEEP IT CLEAN! Change your name, it isn't allowed here (banned name). Join again with another one.");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "names are never struck");
    w.advance(61);
    w.clear();
    w.join(ALPHA, 4, "xXbadwordXx", &bravo);
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 1, "again, with the same name");
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert!(w.sent_word(ALPHA, "kick").is_empty(), "a new name: fine");
}

#[test]
fn a_name_banned_by_the_staff_is_kicked_and_a_name_with_a_reporting_word_is_asked_about_hourly() {
    let mut w = World::new();
    w.rule(WordRule::new(2, "trashtalk").with_words(["noob"]).reporting());
    w.server(ALPHA);
    let alice = id('a');
    w.rank(&alice, "Alice", "moderator");
    w.join(ALPHA, 1, "Alice", &alice);
    w.join(ALPHA, 4, "NoobSlayer", &id('b'));
    assert!(w.sent_word(ALPHA, "kick").is_empty(), "nothing done to them");
    assert!(w.told_all(ALPHA, &alice).contains("joined with a name that has a word of the trashtalk list in it"));
    assert_eq!(w.count("SELECT count(*) FROM tickets WHERE kind = 'vergil-name-asked'"), 1);
    w.leave(ALPHA, 4);
    w.clear();
    w.join(ALPHA, 4, "NoobSlayer", &id('b'));
    assert!(w.told(ALPHA, &alice).is_empty(), "once an hour at most");
}

#[test]
fn a_rule_that_doesnt_catch_names_leaves_them_alone_and_names_can_be_checked_off() {
    let mut w = World::new();
    let mut rule = slurs();
    rule.match_names = false;
    w.rule(rule);
    w.server(ALPHA);
    w.join(ALPHA, 4, "badwordfan", &id('b'));
    assert!(w.sent_word(ALPHA, "kick").is_empty());
}

#[test]
fn an_unmute_reaches_a_player_who_left_and_ends_a_mute_waiting_for_them() {
    let (mut w, bravo) = world();
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    w.leave(ALPHA, 4);
    w.chat(ALPHA, &admin, &format!("!mute {} 1h spam", &bravo[..8]));
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE starts IS NULL"), 1, "waiting for them");
    w.chat(ALPHA, &admin, &format!("!unmute {}", &bravo[..8]));
    assert!(w.told_all(ALPHA, &admin).contains("is unmuted on every server"));
    w.clear();
    w.join(ALPHA, 4, "Bravo", &bravo);
    assert!(w.sent_word(ALPHA, "mute").is_empty(), "nothing waits for them now");
}

#[test]
fn a_hosts_own_line_with_a_stray_brace_is_found_and_the_default_kept() {
    let rows = vec![("automod.messages".to_owned(), r#"{"chat": "{notice} Oops {detail", "public": "{notice} {by} caught {tag}: {nothere}"}"#.to_owned())];
    let settings = Settings::from_rows(&rows);
    assert_eq!(settings.problems.len(), 1, "{:?}", settings.problems);
    assert!(settings.problems[0].contains("automod.messages.chat"));
    assert_eq!(settings.messages["chat"], vergil::engine::MESSAGES[0].1, "the default kept");
    // A placeholder it doesn't fill reads as nothing: it never fails at run time
    assert_eq!(settings.message("public", &[("notice", "N"), ("by", "Vergil"), ("tag", "Bravo")]), "N Vergil caught Bravo: ");
}

#[test]
fn a_staff_strike_is_never_a_servers_vergil_setting() {
    let mut w = World::new();
    w.rule(slurs());
    w.server(ALPHA);
    w.vergil.server_added(ALPHA, "Alpha", Some(vergil::VergilMode::Off));
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "badword");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "Vergil is off on Alpha: its chat isn't watched");
    w.chat(ALPHA, &mo, "!strike bravo slurs");
    assert!(w.muted_on(ALPHA, &bravo), "a moderator's strike acts whatever Vergil is on that server (21 November 2026)");
}

#[test]
fn a_strike_keeps_what_it_did_and_whether_the_server_took_it() {
    // The exporter found Rust's strikes said neither (1 December 2026): the step's row is kept on the strike, whatever
    // the rule says now, and whether its server took it
    let (mut w, bravo) = world();
    w.consoles.get_mut(&ALPHA).unwrap().refuse.push("mute".into());
    w.chat(ALPHA, &bravo, "you badword");
    let row: (String, Option<i64>, Option<i64>, i64) =
        w.db.conn().query_row("SELECT does, duration, kick, ok FROM strikes", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
    assert_eq!(row, ("mute".into(), Some(DAY as i64), None, 0), "a mute for a day, which the server refused");
    // The rule changes: the strike still says what it did then
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Kick(None)), Step::new(2, Does::Ban)]));
    w.chat(ALPHA, &id('a'), &format!("!strikes {bravo}"));
    let said = w.ask(vergil::Ask::Strikes { player: bravo.clone() }).message;
    assert!(said.contains("slurs: strike 1 of 1 (the last muted for 1 day, before the rule changed)"), "{said}");
}

#[test]
fn the_ladder_climbs_mute_then_shadow_mute_then_kick_then_ban_and_a_shadow_mute_is_said_nowhere() {
    // Decided 3 December 2026: the automatic ladder becomes mute, shadow mute, kick, ban
    let mut w = World::new();
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([
        Step::new(1, Does::Mute(MINUTE)),
        Step::new(2, Does::ShadowMute(HOUR)),
        Step::new(3, Does::Kick(Some(HOUR))),
        Step::new(4, Does::Ban),
    ]));
    w.server(ALPHA);
    let bravo = id('b');
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &bravo, "you badword");
    w.advance(120);
    w.clear();
    // The second strike: a shadow mute, the console's shadow flag last, nothing said in game
    w.chat(ALPHA, &bravo, "badword again");
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!((mute.args[1].as_str(), mute.args[2].as_str()), ("all", "3600s"), "{:?}", mute.args);
    assert_eq!(mute.args.last().map(String::as_str), Some("shadow"));
    assert!(w.said(ALPHA).is_empty(), "never said in the server's chat: {:?}", w.said(ALPHA));
    let (kind, shadow): (String, i64) = w.db.conn().query_row("SELECT kind, shadow FROM mutes ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((kind.as_str(), shadow), ("all", 1));
    let does: String = w.db.conn().query_row("SELECT does FROM strikes ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(does, "shadow_mute");
    // Its steps as the window writes them, and in words
    let rule = vergil::Book::new(w.db.conn()).rules().unwrap().0.remove(0);
    assert_eq!(vergil::rules::steps_text(&rule.steps), "mute 1m, shadowmute 1h, kick 1h, ban");
    assert_eq!(rule.ladder()[1], "2nd: shadow-muted for 1 hour");
    assert_eq!(vergil::rules::steps_from_text("mute 1m, shadow mute 1h, kick 1h, ban").unwrap().unwrap(), rule.steps);
}
