//! The host rank (D24): above faculty in every comparison, given or taken only over the local connection (the window or
//! the terminal on the host's own machine), never from a game, Discord or any other rank; worn as Project Reclaimer's
//! own Host role; giving faculty or the host asks an extra confirm.

use serde_json::json;
use vergil::{Ask, Rank, WordRule};

use crate::world::*;

fn rank_of(w: &World, player: &str) -> Rank {
    vergil::Book::new(w.db.conn()).rank_by_id(player).unwrap()
}

fn set(rank: &str, player: &str, sure: bool) -> Ask {
    Ask::Rank { player: player.to_owned(), rank: rank.to_owned(), sure }
}

/// The host, faculty and an admin on Alpha, with Bravo a player.
fn hosted() -> (World, String, String, String) {
    let mut w = World::new();
    w.server(ALPHA);
    let (host, fac, admin) = (id('e'), id('f'), id('a'));
    w.rank(&host, "Hostess", "host");
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Hostess", &host);
    w.join(ALPHA, 2, "Faculty", &fac);
    w.join(ALPHA, 3, "Admin", &admin);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, host, fac, admin)
}

#[test]
fn the_host_rank_is_given_and_taken_only_over_the_local_connection_and_asks_first() {
    let (mut w, host, fac, _) = hosted();
    let bravo = id('b');
    // Giving faculty or the host asks for the extra confirm: without it, nothing changes
    let unsure = w.ask(set("faculty", &bravo, false));
    assert!(!unsure.ok && unsure.message.starts_with("Not changed: giving faculty asks for a confirm first"), "{}", unsure.message);
    let unsure = w.ask(set("host", &bravo, false));
    assert!(!unsure.ok && unsure.message.contains("giving host asks for a confirm first"), "{}", unsure.message);
    assert_eq!(rank_of(&w, &bravo), Rank::Player);
    // With it, given; below faculty nothing more is asked
    assert!(w.ask(set("member", &bravo, false)).ok);
    let made = w.ask(set("host", &bravo, true));
    assert!(made.ok && made.message.contains("is the host now (was a member)"), "{}", made.message);
    assert_eq!(rank_of(&w, &bravo), Rank::Host);
    // Taken from the host's own machine as any rank is
    assert!(w.ask(set("faculty", &host, true)).ok);
    assert_eq!(rank_of(&w, &host), Rank::Faculty);
    assert!(w.ask(set("player", &fac, false)).ok, "taking faculty away asks nothing of the service (the window and terminal ask first)");
    assert_eq!(rank_of(&w, &fac), Rank::Player);
}

#[test]
fn no_game_command_gives_or_takes_faculty_or_the_host_and_faculty_cant_act_on_the_host() {
    let (mut w, host, fac, admin) = hosted();
    // Faculty can't touch the host: not kick, not demote
    w.chat(ALPHA, &fac, "!kick hostess");
    assert!(w.told_all(ALPHA, &fac).contains("is the host; you can't do that to them."), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &fac, "!demote hostess");
    assert!(w.told_all(ALPHA, &fac).contains("faculty and the host are given and taken only in Huragok's window or terminal"), "{}", w.told_all(ALPHA, &fac));
    // The host in game can't make faculty or the host, nor unmake faculty
    w.chat(ALPHA, &host, "!promote admin");
    assert!(w.told_all(ALPHA, &host).contains("Admin"), "{}", w.told_all(ALPHA, &host));
    assert_eq!(rank_of(&w, &admin), Rank::Admin, "faculty is never given in a game");
    w.chat(ALPHA, &host, "!promote faculty");
    w.chat(ALPHA, &host, "!demote faculty");
    assert_eq!(rank_of(&w, &fac), Rank::Faculty);
    assert_eq!(rank_of(&w, &host), Rank::Host);
    // The host acts on anyone: faculty included
    w.chat(ALPHA, &host, "!mute faculty 1h testing");
    assert!(w.muted_on(ALPHA, &fac), "{}", w.told_all(ALPHA, &host));
    // ...nobody lifts what's on themselves, and anyone who may lift lifts what the host gave (D26)
    w.chat(ALPHA, &fac, "!unmute faculty");
    assert!(w.muted_on(ALPHA, &fac));
    assert!(w.told_all(ALPHA, &fac).contains("you can't lift your own mute."), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &admin, "!unmute faculty");
    assert!(!w.muted_on(ALPHA, &fac), "{}", w.told_all(ALPHA, &admin));
    // `!admin add` on the host changes nothing; `!roles` lists the hosts first
    w.chat(ALPHA, &fac, "!admin add hostess");
    assert!(w.told_all(ALPHA, &fac).contains("is the host, above an admin."), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &host, "!roles");
    assert!(w.told_all(ALPHA, &host).contains("hosts (1): Hostess"), "{}", w.told_all(ALPHA, &host));
}

#[test]
fn a_ban_leaves_the_hosts_rank_and_the_ladder_never_catches_the_host() {
    let (mut w, host, _, _) = hosted();
    w.rule(WordRule::new(1, "rude").with_words(["meanie"]).with_steps([vergil::Step::new(1, vergil::Does::Mute(vergil::time::DAY))]));
    w.chat(ALPHA, &host, "meanie");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "exempt: above faculty, who are");
    // Exempt wherever faculty are, even when the host's settings name faculty alone
    let parsed = vergil::Settings::from_rows(&[("automod.exempt_roles".into(), r#"["faculty"]"#.into())]);
    assert!(parsed.exempt.contains(&Rank::Host), "{:?}", parsed.exempt);
    // A ban for good from the host's own machine leaves the rank, said
    let banned = w.ask(Ask::Act { verb: "ban".into(), player: host.clone(), time: None, reason: "testing".into(), how: Default::default() });
    assert!(banned.ok, "{}", banned.message);
    assert_eq!(rank_of(&w, &host), Rank::Host);
    assert!(w.has_log("(host) was banned; their rank stays"), "{:?}", w.logs);
}

#[test]
fn the_host_wears_project_reclaimers_own_host_role_and_a_host_or_faculty_role_given_on_a_server_is_never_taken_in() {
    let mut w = World::new();
    w.consoles.entry(ALPHA).or_default().roles = Some(standard_roles());
    w.consoles.entry(CHARLIE).or_default(); // no roles: an admin there
    w.server(ALPHA);
    w.server(CHARLIE);
    let (host, bravo, charlie) = (id('e'), id('b'), id('c'));
    w.ask(Ask::Rank { player: host.clone(), rank: "member".into(), sure: false });
    w.join(ALPHA, 1, "Hostess", &host);
    w.clear();
    let made = w.ask(Ask::Rank { player: host.clone(), rank: "host".into(), sure: true });
    assert!(made.ok, "{}", made.message);
    let sent = w.sent_to(ALPHA);
    assert!(sent.contains(&format!("role add {host} host")), "the standard Host: {sent:?}");
    assert!(!sent.contains(&"reload".to_owned()) && *w.files.role_writes.borrow() == 0, "no block written for Host: {sent:?}");
    assert!(w.sent_to(CHARLIE).contains(&format!("admin add {host}")), "an admin where there are no roles: {:?}", w.sent_to(CHARLIE));
    assert_eq!(w.vergil.echoes_waiting(), 0, "its echo matched");
    assert_eq!(rank_of(&w, &host), Rank::Host, "no rank changed by its own echo");
    // Taken off on the server by someone else: the rank stays, and the next look puts it back
    w.consoles.get_mut(&ALPHA).unwrap().holders.retain(|h| h.0 != host);
    w.event(ALPHA, "role_removed", json!({"id": host, "role": "host", "by": "Someone (RCON)"}));
    assert_eq!(rank_of(&w, &host), Rank::Host);
    assert!(w.has_log("is the host: the server's host role taken by Someone"), "{:?}", w.logs);
    // A Host or faculty role given on a server: never taken in (D24), the server's own
    w.event(ALPHA, "role_added", json!({"id": bravo, "role": "host", "by": "Hostess"}));
    w.event(ALPHA, "role_added", json!({"id": charlie, "role": "faculty", "by": "Someone (RCON)"}));
    assert_eq!((rank_of(&w, &bravo), rank_of(&w, &charlie)), (Rank::Player, Rank::Player));
    assert!(w.has_log("the host rank is given only in Huragok on the host's own machine"), "{:?}", w.logs);
    assert!(w.has_log("faculty are given only in Huragok's window or terminal, with a confirm"), "{:?}", w.logs);
    assert_eq!(w.ledger().len(), 0);
    w.clear();
    w.advance(601);
    assert!(w.sent_to(ALPHA).contains(&format!("role add {host} host")), "put back at the ten-minute look: {:?}", w.sent_to(ALPHA));
    // Taken back over the local connection: the role comes off with it
    w.clear();
    assert!(w.ask(Ask::Rank { player: host.clone(), rank: "admin".into(), sure: false }).ok);
    assert!(w.sent_to(ALPHA).contains(&format!("role remove {host}")), "{:?}", w.sent_to(ALPHA));
}
