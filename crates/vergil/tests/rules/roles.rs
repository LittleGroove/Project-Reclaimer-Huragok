//! Server roles (D17): Huragok's ranks as Project Reclaimer's roles (0.10.10+) on every server whose program has them:
//! members VIP, probationary moderators `prospect`, moderators Mod, faculty `faculty`, admins the admin list. Huragok's
//! own blocks written once into each server's file; only Huragok's own roles taken off; a role someone gives on a
//! server taken in; every echo matched one for one (X12).

use serde_json::json;

use crate::world::*;

/// A world whose servers' programs have roles (Alpha and Bravo) or don't (Charlie).
fn roles_world() -> World {
    let mut w = World::new();
    for server in [ALPHA, BRAVO] {
        w.consoles.entry(server).or_default().roles = Some(standard_roles());
    }
    w.consoles.entry(CHARLIE).or_default();
    w
}

fn holds(w: &World, server: i64, player: &str) -> Vec<(String, String)> {
    w.consoles[&server].holders.iter().filter(|h| h.0 == player).map(|h| (h.1.clone(), h.2.clone())).collect()
}

fn rank_of(w: &World, player: &str) -> String {
    vergil::Book::new(w.db.conn()).rank_by_id(player).unwrap().word().to_owned()
}

#[test]
fn every_rank_is_put_on_as_a_role_as_a_server_connects_and_huragoks_blocks_are_written_once() {
    // The ranks as the exporter brings them over (the switch from Python), then Huragok starts
    let mut w = World::new();
    w.consoles.entry(ALPHA).or_default().roles = Some(standard_roles());
    let (member, pro, mo, admin, fac) = (id('1'), id('2'), id('3'), id('4'), id('5'));
    for (player, rank) in [(&member, "member"), (&pro, "probationary"), (&mo, "moderator"), (&admin, "admin"), (&fac, "faculty")] {
        w.rank(player, "", rank);
    }
    w.server(ALPHA);
    let sent = w.sent_to(ALPHA);
    let reload = sent.iter().position(|c| c == "reload").expect("the server reloads its file");
    assert!(sent[..reload].contains(&"role list".to_owned()), "asked first: {sent:?}");
    assert!(w.has_log("wrote [roles.faculty] and [roles.prospect] into Alpha/dedicated.toml"), "{:?}", w.logs);
    assert_eq!(*w.files.role_writes.borrow(), 2);
    for (player, role) in [(&member, "vip"), (&pro, "prospect"), (&mo, "mod"), (&fac, "faculty")] {
        let at = sent.iter().position(|c| *c == format!("role add {player} {role}")).unwrap_or_else(|| panic!("{role}: {sent:?}"));
        assert!(at > reload, "given once the server has the role");
        assert_eq!(holds(&w, ALPHA, player), vec![(role.to_owned(), "added by Vergil (RCON)".to_owned())]);
    }
    assert!(holds(&w, ALPHA, &admin).is_empty(), "an admin is on the admin list, which gives Admin");
    assert!(w.consoles[&ALPHA].admins.iter().any(|a| a.0 == admin));
    assert!(w.sent.iter().filter(|(_, l)| l.word == "role" && l.args[0] != "list").all(|(_, l)| l.by.as_deref() == Some("Vergil")), "in Huragok's name, so its own are known");
    assert_eq!(w.vergil.echoes_waiting(), 0, "every echo matched");
    assert_eq!(w.count("SELECT count(*) FROM echoes"), 0);
    assert_eq!(w.ledger().len(), 0, "an echo is no new action");
    for (player, rank) in [(&member, "member"), (&pro, "probationary"), (&mo, "moderator"), (&admin, "admin"), (&fac, "faculty")] {
        assert_eq!(rank_of(&w, player), rank, "no rank changed by its own echo");
    }

    // Huragok starts again: the file has its blocks, the server its roles: nothing to write or send
    w.clear();
    w.restart(vergil::Settings::default());
    assert_eq!(*w.files.role_writes.borrow(), 2, "written once");
    let sent = w.sent_to(ALPHA);
    assert!(!sent.iter().any(|c| c == "reload" || c.starts_with("role add") || c.starts_with("role remove")), "{sent:?}");

    // The ten-minute look finds a role taken off by hand: put back
    w.consoles.get_mut(&ALPHA).unwrap().holders.retain(|h| h.0 != member);
    w.clear();
    w.advance(601);
    assert!(w.sent_to(ALPHA).contains(&format!("role add {member} vip")), "{:?}", w.sent_to(ALPHA));
}

#[test]
fn a_rank_change_moves_the_role_on_every_server_and_one_without_roles_keeps_the_immune_list() {
    let mut w = roles_world();
    let (fac, bravo) = (id('f'), id('b'));
    w.rank(&fac, "Faculty", "faculty");
    for server in [ALPHA, BRAVO, CHARLIE] {
        w.server(server);
    }
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 2, "Bravo", &bravo);
    w.clear();
    let steps = [("member", "vip"), ("probationary", "prospect"), ("moderator", "mod")];
    for (rank, role) in steps {
        w.chat(ALPHA, &fac, "!promote bravo");
        assert_eq!(rank_of(&w, &bravo), rank);
        for server in [ALPHA, BRAVO] {
            assert_eq!(holds(&w, server, &bravo), vec![(role.to_owned(), "added by Vergil (RCON)".to_owned())], "{rank} on server {server}");
        }
    }
    assert!(w.consoles[&CHARLIE].immune.iter().any(|e| e.0 == bravo), "a program without roles: the immune list, as before");
    assert!(!w.sent_to(CHARLIE).iter().any(|c| c.starts_with("role")), "never a role where there are none: {:?}", w.sent_to(CHARLIE));
    for server in [ALPHA, BRAVO] {
        assert!(!w.consoles[&server].immune.iter().any(|e| e.0 == bravo), "roles replace the immune list where there are roles (D22)");
    }

    // An admin: the admin list, and Huragok's Mod role comes off
    w.chat(ALPHA, &fac, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "admin");
    for server in [ALPHA, BRAVO] {
        assert!(holds(&w, server, &bravo).is_empty());
        assert!(w.consoles[&server].admins.iter().any(|a| a.0 == bravo));
    }
    w.chat(ALPHA, &fac, "!demote bravo");
    assert_eq!(holds(&w, BRAVO, &bravo), vec![("mod".to_owned(), "added by Vergil (RCON)".to_owned())]);
    assert!(!w.consoles[&BRAVO].admins.iter().any(|a| a.0 == bravo));

    // A ban for good takes the rank, and its role with it
    w.chat(ALPHA, &fac, "!ban bravo cheating");
    assert_eq!(rank_of(&w, &bravo), "player");
    for server in [ALPHA, BRAVO] {
        assert!(holds(&w, server, &bravo).is_empty(), "server {server}");
    }
    assert!(!w.consoles[&CHARLIE].immune.iter().any(|e| e.0 == bravo));
    assert_eq!(w.vergil.echoes_waiting(), 0, "every echo matched");
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'ban'"), 1, "one ban; the roles' echoes are no actions");
}

/// D22: faculty are admins on every server (their own role's `preset:admin` where there are roles, the admin list where
/// there are none, Huragok's own entries only); roles replace the immune list; a program without roles is warned about.
#[test]
fn faculty_are_admins_on_every_server_roles_replace_the_immune_list_and_a_program_without_roles_is_said() {
    let mut w = roles_world();
    let (fac, member, hosts) = (id('f'), id('1'), id('9'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&member, "Member", "member");
    // An admin the host made on Charlie's console, and a stale entry of Huragok's for someone with no rank
    w.consoles.get_mut(&CHARLIE).unwrap().admins.push((hosts.clone(), "Host (RCON)".to_owned(), 0));
    let stale = id('7');
    w.consoles.get_mut(&CHARLIE).unwrap().admins.push((stale.clone(), "Vergil (RCON)".to_owned(), 0));
    for server in [ALPHA, BRAVO, CHARLIE] {
        w.server(server);
    }
    assert_eq!(w.roles_seen, [(ALPHA, true), (BRAVO, true), (CHARLIE, false)], "each server's roles, for its warning");
    assert!(w.has_log("no server roles here"), "{:?}", w.logs);
    // With roles: faculty hold their own role, Admin's powers (preset:admin), and nobody goes on the immune list
    for server in [ALPHA, BRAVO] {
        assert_eq!(holds(&w, server, &fac), vec![("faculty".to_owned(), "added by Vergil (RCON)".to_owned())]);
        assert!(!w.consoles[&server].admins.iter().any(|a| a.0 == fac), "their role makes them admins: not the list");
        assert!(w.consoles[&server].immune.is_empty(), "roles replace the immune list: {:?}", w.consoles[&server].immune);
    }
    let faculty = vergil::rank::ROLE_BLOCKS.iter().find(|b| b.name == "faculty").unwrap();
    assert!(faculty.can.contains(&"preset:admin") && faculty.can.contains(&"ban.temp:10080"), "Admin's powers, Admin's bans");
    // Without: faculty on the admin list, in Huragok's name; everyone ranked on the immune list
    assert!(w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == fac && a.1 == "Vergil (RCON)"), "{:?}", w.consoles[&CHARLIE].admins);
    assert!([&fac, &member].iter().all(|p| w.consoles[&CHARLIE].immune.iter().any(|e| e.0 == **p)));
    assert!(!w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == stale), "Huragok's own entry for someone with no rank came off");
    assert!(w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == hosts), "the host's own entries stay");
    assert_eq!(w.vergil.echoes_waiting(), 0, "every echo matched");
    assert_eq!(rank_of(&w, &fac), "faculty", "no rank changed by its own echo");
    // No longer faculty (the host's change, in Huragok): taken off Charlie's admin list at the next look
    w.rank(&fac, "Faculty", "member");
    w.clear();
    w.advance(601);
    assert!(!w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == fac), "{:?}", w.consoles[&CHARLIE].admins);
    assert!(w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == hosts));
}

#[test]
fn only_huragoks_own_roles_come_off_and_the_hosts_stay() {
    let mut w = roles_world();
    let (in_file, given_by_host, ours_gone, member) = (id('1'), id('2'), id('3'), id('4'));
    w.rank(&member, "Member", "member");
    let console = w.consoles.get_mut(&ALPHA).unwrap();
    console.holders.push((in_file.clone(), "vip".into(), "dedicated.toml".into()));
    console.holders.push((given_by_host.clone(), "mod".into(), "added by Host (RCON)".into()));
    console.holders.push((ours_gone.clone(), "vip".into(), "added by Vergil (RCON)".into()));
    console.holders.push((member.clone(), "vip".into(), "dedicated.toml".into()));
    w.server(ALPHA);
    let sent = w.sent_to(ALPHA);
    assert!(sent.contains(&format!("role remove {ours_gone}")), "Huragok's own, for someone without a rank now: {sent:?}");
    for player in [&in_file, &given_by_host, &member] {
        assert!(!sent.iter().any(|c| c.starts_with("role") && c.contains(player.as_str())), "the host's own stay: {sent:?}");
    }
    assert_eq!(holds(&w, ALPHA, &given_by_host), vec![("mod".to_owned(), "added by Host (RCON)".to_owned())]);
    assert_eq!(rank_of(&w, &given_by_host), "player", "a role the list shows is never taken in: only one announced is");
}

#[test]
fn a_role_given_on_a_server_is_the_matching_rank_on_every_server() {
    let mut w = roles_world();
    let (fac, bravo) = (id('f'), id('b'));
    w.rank(&fac, "Faculty", "faculty");
    for server in [ALPHA, BRAVO, CHARLIE] {
        w.server(server);
    }
    w.clear();
    // An admin's own /role in the game
    w.consoles.get_mut(&ALPHA).unwrap().holders.push((bravo.clone(), "mod".into(), "added by Admin".into()));
    w.event(ALPHA, "role_added", json!({"id": bravo, "role": "mod", "by": "Admin", "by_id": id('a')}));
    assert_eq!(rank_of(&w, &bravo), "moderator");
    assert_eq!(holds(&w, BRAVO, &bravo), vec![("mod".to_owned(), "added by Vergil (RCON)".to_owned())], "every server");
    assert!(w.consoles[&CHARLIE].immune.iter().any(|e| e.0 == bravo), "a program without roles: immune");
    assert!(!w.sent_to(ALPHA).iter().any(|c| c.starts_with("role")), "not sent back to the server that announced it");
    assert!(w.has_log("is a moderator now (was a player), by Admin"), "{:?}", w.logs);
    // VIP given: a member (a step down is the server's call too)
    w.event(ALPHA, "role_added", json!({"id": bravo, "role": "vip", "by": "Admin"}));
    assert_eq!(rank_of(&w, &bravo), "member");
    assert_eq!(holds(&w, BRAVO, &bravo), vec![("vip".to_owned(), "added by Vergil (RCON)".to_owned())]);
    // Taken off by hand: no rank left (D16, as an admin unmade by hand)
    w.event(ALPHA, "role_removed", json!({"id": bravo, "role": "vip", "by": "Host (RCON)"}));
    assert_eq!(rank_of(&w, &bravo), "player");
    assert!(holds(&w, BRAVO, &bravo).is_empty());
    // A role taken that isn't the one their rank gives: nothing
    w.rank(&bravo, "Bravo", "moderator");
    w.event(ALPHA, "role_removed", json!({"id": bravo, "role": "vip", "by": "Admin"}));
    assert_eq!(rank_of(&w, &bravo), "moderator");
    // The host's own roles and Host itself aren't Huragok's ranks
    w.event(ALPHA, "role_added", json!({"id": id('c'), "role": "dj", "by": "Admin"}));
    w.event(ALPHA, "role_added", json!({"id": id('d'), "role": "host", "by": "RCON"}));
    assert_eq!((rank_of(&w, &id('c')), rank_of(&w, &id('d'))), ("player".to_owned(), "player".to_owned()));
    assert!(w.has_log("not one of Huragok's ranks"));
    // Faculty are the host's to change, in Huragok
    w.event(ALPHA, "role_removed", json!({"id": fac, "role": "faculty", "by": "Someone (RCON)"}));
    w.event(ALPHA, "role_added", json!({"id": fac, "role": "vip", "by": "Someone (RCON)"}));
    assert_eq!(rank_of(&w, &fac), "faculty");
    assert!(w.has_log("faculty and the host are changed only by the host"));
    // A vote or the server itself is nobody
    w.event(ALPHA, "role_added", json!({"id": id('e'), "role": "vip", "by": "Server"}));
    assert_eq!(rank_of(&w, &id('e')), "player");
}

#[test]
fn huragoks_own_role_is_never_taken_in_even_late_or_after_a_restart() {
    let mut w = roles_world();
    let (fac, bravo) = (id('f'), id('b'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&bravo, "Bravo", "member");
    w.rank(&id('9'), "Another", "probationary");
    w.server(ALPHA);
    w.server(BRAVO);
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 2, "Bravo", &bravo);
    // Bravo freezes: the role it's sent is held, its echo waited for, through Huragok's restart (X6, X12)
    w.consoles.get_mut(&BRAVO).unwrap().frozen = true;
    w.chat(ALPHA, &fac, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "probationary");
    let kept: Vec<(String, String)> =
        w.db.conn().prepare("SELECT kind, target FROM echoes").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
    assert!(kept.contains(&("admin".to_owned(), format!("role:{bravo}"))), "kept as schema 1 allows: {kept:?}");
    w.restart(vergil::Settings::default());
    w.chat(ALPHA, &fac, "!demote bravo");
    assert_eq!(rank_of(&w, &bravo), "member");
    w.thaw(BRAVO);
    assert_eq!(rank_of(&w, &bravo), "member", "the late echo of the prospect role is no new rank");
    // A role announced in Huragok's name with no mark left (past its window) is Huragok's own all the same
    w.event(BRAVO, "role_added", json!({"id": bravo, "role": "mod", "by": "Vergil (RCON)"}));
    assert_eq!(rank_of(&w, &bravo), "member");
    assert_eq!(w.ledger().len(), 0);
}

#[test]
fn the_hosts_own_block_stays_and_a_file_that_cant_be_written_or_a_refused_reload_is_said() {
    // The host's own [roles.faculty]: left alone, Huragok's prospect written
    let mut w = roles_world();
    let (fac, pro, mo) = (id('f'), id('2'), id('3'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&pro, "Pro", "probationary");
    w.rank(&mo, "Mod", "moderator");
    w.files.roles.borrow_mut().insert(ALPHA, vec![("faculty".to_owned(), false, 33)]);
    w.server(ALPHA);
    assert!(w.has_log("wrote [roles.prospect] into Alpha/dedicated.toml"), "{:?}", w.logs);
    assert!(w.has_log("[roles.faculty] in Alpha/dedicated.toml is the host's own"), "{:?}", w.logs);
    assert_eq!(w.files.roles.borrow()[&ALPHA][0], ("faculty".to_owned(), false, 33), "not touched");
    assert_eq!(holds(&w, ALPHA, &fac), vec![("faculty".to_owned(), "added by Vergil (RCON)".to_owned())], "the host's block, once applied, is given");
    assert_eq!(holds(&w, ALPHA, &pro), vec![("prospect".to_owned(), "added by Vergil (RCON)".to_owned())]);

    // A file that can't be written: said, and the standard roles still given
    let mut w = roles_world();
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&mo, "Mod", "moderator");
    *w.files.broken.borrow_mut() = true;
    w.server(ALPHA);
    assert!(w.has_log("couldn't put [roles.faculty] into this server's dedicated.toml"), "{:?}", w.logs);
    assert_eq!(holds(&w, ALPHA, &mo), vec![("mod".to_owned(), "added by Vergil (RCON)".to_owned())]);
    assert!(holds(&w, ALPHA, &fac).is_empty(), "no faculty role to give");
    assert!(!w.sent_to(ALPHA).iter().any(|c| c.starts_with("role add") && c.contains("faculty")), "never a role it doesn't have");
    assert!(!w.consoles[&ALPHA].immune.iter().any(|e| e.0 == fac), "roles replace the immune list here (D22): what's missing is said above");

    // A reload refused: said; written once a connection, not again and again
    let mut w = roles_world();
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&mo, "Mod", "moderator");
    w.consoles.get_mut(&ALPHA).unwrap().reload_refused = true;
    w.server(ALPHA);
    assert!(w.has_log("the server's reload for Huragok's roles didn't go through"), "{:?}", w.logs);
    assert_eq!(holds(&w, ALPHA, &mo), vec![("mod".to_owned(), "added by Vergil (RCON)".to_owned())]);
    w.clear();
    w.advance(601);
    assert!(!w.sent_to(ALPHA).contains(&"reload".to_owned()), "once a connection: {:?}", w.sent_to(ALPHA));
    w.disconnect(ALPHA);
    w.consoles.get_mut(&ALPHA).unwrap().reload_refused = false;
    w.connect(ALPHA);
    assert!(w.sent_to(ALPHA).contains(&"reload".to_owned()), "Huragok's blocks in the file but not in force: the server reloads");
    assert!(w.has_log("Huragok's roles are in Alpha/dedicated.toml but not in force here"), "{:?}", w.logs);
    assert_eq!(*w.files.role_writes.borrow(), 1, "never written twice (only faculty's: nobody's a probationary moderator)");
}

#[test]
fn a_program_without_roles_is_asked_once_a_connection_and_a_rank_the_bot_changed_is_put_on() {
    let mut w = roles_world();
    w.server(CHARLIE);
    w.server(ALPHA);
    assert_eq!(w.sent_to(CHARLIE).iter().filter(|c| *c == "role list").count(), 1);
    w.clear();
    w.advance(601);
    assert!(!w.sent_to(CHARLIE).contains(&"role list".to_owned()), "no roles: not asked again until it connects again");
    assert!(w.sent_to(ALPHA).contains(&"role list".to_owned()), "a server with roles: every ten minutes");
    // The Discord bot made someone faculty straight in the database, then had Vergil read again
    let fac = id('f');
    w.rank(&fac, "Faculty", "faculty");
    w.clear();
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.reload(&cx);
    w.settle();
    assert_eq!(holds(&w, ALPHA, &fac), vec![("faculty".to_owned(), "added by Vergil (RCON)".to_owned())]);
}

#[test]
fn a_servers_file_is_written_only_once_someone_holds_a_rank_its_block_is_for() {
    let mut w = World::new();
    w.consoles.entry(ALPHA).or_default().roles = Some(standard_roles());
    let (member, mo, fac) = (id('1'), id('3'), id('f'));
    w.rank(&member, "Member", "member");
    w.rank(&mo, "Mod", "moderator");
    w.server(ALPHA);
    assert_eq!(*w.files.role_writes.borrow(), 0, "VIP and Mod are standard: nothing to write");
    assert!(!w.sent_to(ALPHA).contains(&"reload".to_owned()));
    assert_eq!(holds(&w, ALPHA, &mo), vec![("mod".to_owned(), "added by Vergil (RCON)".to_owned())]);
    // Someone made faculty (the Discord bot's claim, then Vergil reads again): faculty's block alone, then the role
    w.rank(&fac, "Faculty", "faculty");
    w.clear();
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.reload(&cx);
    w.settle();
    assert_eq!(w.files.roles.borrow()[&ALPHA].iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["faculty"], "prospect's isn't needed");
    assert!(w.has_log("wrote [roles.faculty] into Alpha/dedicated.toml"), "{:?}", w.logs);
    assert_eq!(holds(&w, ALPHA, &fac), vec![("faculty".to_owned(), "added by Vergil (RCON)".to_owned())]);
    // A moderator made probationary in game: prospect's block, then their role
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &fac, "!demote mod");
    assert_eq!(rank_of(&w, &mo), "probationary");
    assert_eq!(*w.files.role_writes.borrow(), 2);
    assert_eq!(holds(&w, ALPHA, &mo), vec![("prospect".to_owned(), "added by Vergil (RCON)".to_owned())]);
    assert_eq!(w.vergil.echoes_waiting(), 0);
}
