//! What the Discord bot asks of Vergil: any in-game command as the member who pressed or typed it, at the rank their
//! roles give them, on the one ledger with their Discord ID beside their name; and the bot's own commands players type
//! in game (`!calladmin`, `!report`, `!link`…), recognised here and handed on.

use vergil::{BotCommand, Member, Rank};

use crate::world::*;

fn member(rank: Rank) -> Member {
    Member { member: "3000".into(), name: "Alice".into(), rank, player: None, server: None }
}

#[test]
fn a_command_from_discord_is_the_members_with_their_id_in_the_ledger() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    let reply = w.discord(&member(Rank::Moderator), "mute", &format!("{} 30m spam", id('b')));
    assert!(reply.ok, "{}", reply.message);
    let (by, by_member, source, rank): (String, Option<String>, String, String) = w
        .db
        .conn()
        .query_row("SELECT by_name, by_member, source, by_rank FROM actions WHERE kind = 'mute'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    assert_eq!((by.as_str(), by_member.as_deref(), source.as_str(), rank.as_str()), ("Alice", Some("3000"), "discord", "moderator"));
    assert!(w.sent_to(ALPHA).iter().any(|l| l.starts_with("mute")), "the same mute as in game, on the server they're on");
}

#[test]
fn a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let reply = w.discord(&member(Rank::Moderator), "ban", &id('b'));
    assert!(!reply.ok);
    assert!(reply.message.contains("for admins and up"), "{}", reply.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
    let reply = w.discord(&member(Rank::Member), "whois", "bravo");
    assert!(!reply.ok && reply.message.contains("for moderators"), "{}", reply.message);
}

#[test]
fn nobody_acts_from_discord_on_their_own_rank_or_above() {
    let mut w = World::new();
    w.server(ALPHA);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 2, "Admin", &admin);
    let reply = w.discord(&member(Rank::Admin), "kick", "admin");
    assert!(!reply.ok, "{}", reply.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
}

#[test]
fn a_probationary_members_act_from_discord_is_a_request_a_moderator_confirms() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let reply = w.discord(&member(Rank::Probationary), "kick", "bravo 1h spamming");
    assert!(reply.ok, "a request was made: {}", reply.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0, "nothing done yet");
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting' AND by_name = 'Alice'"), 1);
    let looked = w.discord(&member(Rank::Probationary), "whois", "bravo");
    assert!(looked.ok, "the looking commands run as a moderator's: {}", looked.message);
    // A moderator confirms it from Discord: done now, as theirs
    let slot: i64 = w.db.conn().query_row("SELECT slot FROM requests", [], |r| r.get(0)).unwrap();
    let mo = Member { member: "3001".into(), name: "Mo".into(), rank: Rank::Moderator, player: None, server: None };
    let confirmed = w.discord(&mo, "confirm", &slot.to_string());
    assert!(confirmed.message.contains("Bravo"), "{}", confirmed.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban' AND by_member = '3001'"), 1, "a timed kick is the server's timed ban");
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'confirmed'"), 1);
}

#[test]
fn a_confirm_from_discord_runs_nothing_the_confirmers_rank_cant() {
    // The audit of 4 December 2026: /confirm's words box is free text, and what it named ran unchecked
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let asked = w.discord(&member(Rank::Probationary), "mute", "bravo 10m spam");
    assert!(asked.ok, "{}", asked.message);
    let mo = Member { member: "3001".into(), name: "Mo".into(), rank: Rank::Moderator, player: None, server: None };
    let refused = w.discord(&mo, "confirm", "1 ban perm x");
    assert!(refused.message.contains("!ban is for admins and up. Request 1 is still waiting"), "{}", refused.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0, "nobody banned");
    // Switched off is off for faculty confirming too
    let fac = Member { member: "3002".into(), name: "Fac".into(), rank: Rank::Faculty, player: None, server: None };
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('ban', 'off')", []).unwrap();
    let off = w.discord(&fac, "confirm", "1 ban perm x");
    assert!(off.message.contains("!ban is switched off here."), "{}", off.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM requests WHERE status = 'waiting'"), 1);
}

#[test]
fn from_discord_your_own_is_the_player_your_account_is_linked_to() {
    // The audit of 4 December 2026: from Discord the caller has no player ID, so a member linked to a muted player
    // lifted their own mute on every server, and gave their own votes back and their own rank
    let mut w = World::new();
    w.server(ALPHA);
    let (admin, mo) = (id('a'), id('d'));
    w.rank(&admin, "Admin", "admin");
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 2, "Admin", &admin);
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &admin, "!mute mod 7d spam");
    w.chat(ALPHA, &admin, "!novote mod 1h");
    let me = Member { member: "3005".into(), name: "Mod".into(), rank: Rank::Moderator, player: Some(mo.clone()), server: None };
    let unmute = w.discord(&me, "unmute", &mo);
    assert!(!unmute.ok && unmute.message.contains("you can't lift your own mute."), "{}", unmute.message);
    assert!(w.muted_on(ALPHA, &mo), "still muted");
    let votes = w.discord(&me, "allowvote", &mo);
    assert!(votes.message.contains("you can't give your own votes back"), "{}", votes.message);
    // Their roles may make them more in Discord than their player is: still not their own rank
    let above = Member { rank: Rank::Admin, ..me.clone() };
    let demoted = w.discord(&above, "demote", &mo);
    assert!(demoted.message.contains("Not your own rank."), "{}", demoted.message);
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&mo).unwrap(), Rank::Moderator);
    // The same lift by a member linked to nobody, or someone else, goes
    let other = Member { member: "3006".into(), name: "Other".into(), rank: Rank::Moderator, player: None, server: None };
    let lifted = w.discord(&other, "unmute", &mo);
    assert!(lifted.ok, "{}", lifted.message);
    // And what's theirs to do to themselves in game is theirs from Discord too: a team move
    let moved = w.discord(&me, "team", &format!("{mo} blue"));
    assert!(!moved.message.contains("you can't do that to them"), "{}", moved.message);
    assert!(w.sent_word(ALPHA, "team").iter().any(|l| l.args.first() == Some(&mo)), "{}", moved.message);
}

#[test]
fn a_command_that_needs_a_server_runs_on_the_one_given() {
    let mut w = World::new();
    w.server(ALPHA);
    let mut admin = member(Rank::Admin);
    let reply = w.discord(&admin, "say", "hello");
    assert!(reply.message.contains("for someone in a game"), "{}", reply.message);
    admin.server = Some(ALPHA);
    w.discord(&admin, "say", "hello");
    assert!(w.sent_to(ALPHA).iter().any(|l| l.starts_with("say hello")), "{:?}", w.sent_to(ALPHA));
}

#[test]
fn the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "!calladmin someone is cheating");
    assert!(w.bot.is_empty());
    assert!(w.told_all(ALPHA, &id('b')).contains("Unknown command"), "no bot, no such command");
    w.clear();
    w.chat(ALPHA, &id('b'), "!help");
    assert!(!w.told_all(ALPHA, &id('b')).contains("!calladmin"));
    w.vergil.set_bot_commands(vec![
        BotCommand { name: "calladmin", usage: "[why]", help: "Call the staff on Discord", rank: Rank::Player },
        BotCommand { name: "reports", usage: "", help: "What's open for staff", rank: Rank::Moderator },
    ]);
    w.clear();
    w.chat(ALPHA, &id('b'), "!calladmin someone is cheating");
    assert_eq!(w.bot.len(), 1);
    let ask = &w.bot[0];
    assert_eq!((ask.server, ask.id.as_str(), ask.name.as_str(), ask.number, ask.word.as_str(), ask.rest.as_str()), (ALPHA, id('b').as_str(), "Bravo", 4, "calladmin", "someone is cheating"));
    w.chat(ALPHA, &id('b'), "!reports");
    assert_eq!(w.bot.len(), 1, "a player can't see the staff's");
    assert!(w.told_all(ALPHA, &id('b')).contains("for moderators and up"));
    w.clear();
    w.chat(ALPHA, &id('b'), "!help");
    let help = w.told_all(ALPHA, &id('b'));
    assert!(help.contains("!calladmin") && !help.contains("!reports"), "{help}");
    w.chat(ALPHA, &id('b'), "!help calladmin");
    assert!(w.told_all(ALPHA, &id('b')).contains("Call the staff on Discord"));
}

#[test]
fn a_sides_move_is_the_consoles_team_and_never_goes_alongside_a_respawn() {
    let mut w = World::new();
    w.server(ALPHA);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    assert!(w.vergil.move_to_team(ALPHA, &id('b'), "blue"));
    w.settle();
    assert!(w.sent_to(ALPHA).iter().any(|l| l == &format!("team {} blue", id('b'))), "{:?}", w.sent_to(ALPHA));
    assert!(!w.vergil.move_to_team(99, &id('b'), "blue"), "no such server: nothing sent");
}
