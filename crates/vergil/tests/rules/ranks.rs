//! Ranks: one each, a step at a time, the same on every server; admins and the vote-kick immune list kept on every
//! server's own lists; nobody acts on their own rank or above; lifting takes the giver's rank; probationary moderators'
//! requests; who may run what (`command_ranks`).

use serde_json::json;
use vergil::time::DAY;
use vergil::{Does, Step, WordRule};

use crate::world::*;

fn ranked() -> (World, String, String, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let (fac, admin, mo) = (id('f'), id('a'), id('d'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&admin, "Admin", "admin");
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 2, "Admin", &admin);
    w.join(ALPHA, 3, "Mod", &mo);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, fac, admin, mo)
}

fn rank_of(w: &World, player: &str) -> String {
    vergil::Book::new(w.db.conn()).rank_by_id(player).unwrap().word().to_owned()
}

#[test]
fn one_rank_each_moved_a_step_at_a_time_up_to_the_one_below_yours() {
    let (mut w, fac, admin, mo) = ranked();
    let bravo = id('b');
    w.chat(ALPHA, &mo, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "member");
    w.chat(ALPHA, &mo, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "probationary", "moderators make probationary moderators");
    w.chat(ALPHA, &mo, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "probationary", "not a moderator: that's an admin's to make");
    assert!(w.told_all(ALPHA, &mo).contains("You can promote up to a probationary moderator at most"));
    w.chat(ALPHA, &admin, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "moderator");
    w.chat(ALPHA, &fac, "!promote bravo");
    assert_eq!(rank_of(&w, &bravo), "admin", "faculty make admins");
    assert!(w.consoles[&BRAVO].admins.iter().any(|a| a.0 == bravo), "an admin on every server's own list");
    w.chat(ALPHA, &admin, "!demote bravo");
    assert!(w.told_all(ALPHA, &admin).contains("is an admin; you can't demote them"));
    w.chat(ALPHA, &fac, "!demote bravo");
    assert_eq!(rank_of(&w, &bravo), "moderator");
    assert!(!w.consoles[&BRAVO].admins.iter().any(|a| a.0 == bravo), "unmade everywhere");
    w.chat(ALPHA, &fac, "!demote faculty");
    assert!(w.told_all(ALPHA, &fac).contains("Not your own rank"));
    assert!(w.told_all(ALPHA, &bravo).contains("[^_^] WELCOME! ACCESS GRANTED! Faculty made you an admin here."));
}

#[test]
fn the_admin_command_weighs_the_callers_rank_as_promote_does_whoever_the_host_gives_it_to() {
    // The audit of 4 December 2026: with !admin given to admins, an admin removed a fellow admin
    let (mut w, fac, admin, mo) = ranked();
    let erin = id('e');
    w.rank(&erin, "Erin", "admin");
    w.join(ALPHA, 6, "Erin", &erin);
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('admin', 'admin')", []).unwrap();
    w.chat(ALPHA, &admin, "!admin remove erin");
    assert!(w.told_all(ALPHA, &admin).contains("is an admin; you can't remove them."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(rank_of(&w, &erin), "admin");
    w.chat(ALPHA, &admin, "!admin add mod");
    assert!(w.told_all(ALPHA, &admin).contains("You can make up to a moderator at most"), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(rank_of(&w, &mo), "moderator");
    w.chat(ALPHA, &admin, "!admin remove admin");
    assert!(w.told_all(ALPHA, &admin).contains("Not your own rank."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(rank_of(&w, &admin), "admin");
    // Faculty still make and unmake admins
    w.chat(ALPHA, &fac, "!admin add mod");
    assert_eq!(rank_of(&w, &mo), "admin");
    w.chat(ALPHA, &fac, "!admin remove erin");
    assert_eq!(rank_of(&w, &erin), "moderator");
}

#[test]
fn nobody_acts_on_their_own_rank_or_above_named_by_name_number_or_id() {
    let (mut w, _, admin, mo) = ranked();
    w.chat(ALPHA, &mo, "!kick admin");
    assert!(w.told_all(ALPHA, &mo).contains("is an admin; you can't do that to them."));
    w.chat(ALPHA, &admin, &format!("!ban {}", id('f')));
    assert!(w.told_all(ALPHA, &admin).contains("is faculty; you can't do that to them."), "only faculty can ban an admin, nobody faculty");
    w.chat(ALPHA, &admin, "!ban #3");
    assert!(w.banned_on(BRAVO, &mo));
    assert_eq!(rank_of(&w, &mo), "player", "a ban for good takes the rank");
    assert!(w.told_all(ALPHA, &admin).contains("Their moderator rank goes with the ban."));
}

#[test]
fn an_admin_made_on_a_server_some_other_way_is_an_admin_everywhere() {
    let (mut w, _, _, _) = ranked();
    let bravo = id('b');
    w.event(ALPHA, "admin_added", json!({"id": bravo, "by": "Admin"}));
    assert_eq!(rank_of(&w, &bravo), "admin");
    assert!(w.consoles[&BRAVO].admins.iter().any(|a| a.0 == bravo));
    assert!(w.sent_word(ALPHA, "admin").iter().all(|l| l.args.is_empty()), "not sent back to the server that announced it");
    // A server connecting later gets Huragok's admins
    w.server(CHARLIE);
    assert!(w.consoles[&CHARLIE].admins.iter().any(|a| a.0 == bravo));
}

#[test]
fn everyone_ranked_is_vote_kick_immune_and_only_vergils_own_entries_come_off() {
    let mut w = World::new();
    let member = id('e');
    w.rank(&member, "Member", "member");
    w.consoles.entry(ALPHA).or_default().immune.push((id('9'), "Host (RCON)".into()));
    w.consoles.entry(ALPHA).or_default().immune.push((id('8'), "Vergil (RCON)".into()));
    w.server(ALPHA);
    let immune: Vec<String> = w.consoles[&ALPHA].immune.iter().map(|e| e.0.clone()).collect();
    assert!(immune.contains(&member), "{immune:?}");
    assert!(immune.contains(&id('9')), "the host's own stay");
    assert!(!immune.contains(&id('8')), "Vergil's own, for someone without a rank now, comes off");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'immune' AND lifted IS NULL"), 1);
}

#[test]
fn whoever_may_lift_lifts_whoever_gave_it_but_never_their_own() {
    // Decided 2 December 2026 (D26): anyone who may unban lifts any ban, and everything is logged
    let (mut w, _, admin, mo) = ranked();
    w.chat(ALPHA, &admin, "!mute bravo 1h spam");
    w.chat(ALPHA, &mo, "!unmute bravo");
    assert!(w.told_all(ALPHA, &mo).contains("is unmuted on every server"), "{}", w.told_all(ALPHA, &mo));
    w.chat(ALPHA, &admin, "!kick bravo 1h");
    w.chat(ALPHA, &mo, &format!("!pardon {}", id('b')));
    assert!(!w.told_all(ALPHA, &mo).contains("lifting it takes"), "{}", w.told_all(ALPHA, &mo));
    assert_eq!(w.count("SELECT count(*) FROM actions WHERE kind = 'pardon' AND by_name = 'Mod'"), 1, "on the record, by who lifted it");
    // Nobody lifts what's on themselves
    w.chat(ALPHA, &admin, "!mute mod 1h testing");
    w.chat(ALPHA, &mo, "!unmute mod");
    assert!(w.told_all(ALPHA, &mo).contains("you can't lift your own mute."), "{}", w.told_all(ALPHA, &mo));
    // Vergil's own (a strike's) anyone who lifts can lift
    let mut w = World::new();
    w.rule(WordRule::new(1, "rude").with_words(["meanie"]).with_steps([Step::new(1, Does::Mute(DAY))]));
    w.server(ALPHA);
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "meanie");
    w.chat(ALPHA, &mo, "!unmute bravo");
    assert!(w.told_all(ALPHA, &mo).contains("is unmuted on every server"));
}

#[test]
fn clearing_strikes_is_a_lift_and_never_ones_own() {
    // The audit of 4 December 2026: an admin whose strikes muted them cleared their own with !pardonplayer
    let (mut w, fac, admin, _) = ranked();
    w.rule(WordRule::new(1, "rude").with_words(["meanie"]).with_steps([Step::new(1, Does::Mute(DAY))]));
    w.chat(ALPHA, &fac, "!strike admin rude");
    assert!(w.muted_on(ALPHA, &admin), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &admin, "!pardonplayer admin");
    assert!(w.told_all(ALPHA, &admin).contains("Not cleared: you can't lift your own strikes."), "{}", w.told_all(ALPHA, &admin));
    assert!(w.muted_on(ALPHA, &admin), "still muted");
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE pardoned IS NULL"), 1);
    // Anyone else who may clear strikes clears them, whoever gave them (D26)
    w.chat(ALPHA, &fac, "!pardonplayer admin");
    assert_eq!(w.count("SELECT count(*) FROM strikes WHERE pardoned IS NULL"), 0, "{}", w.told_all(ALPHA, &fac));
}

#[test]
fn a_moderators_kick_has_a_limit_never_is_a_reason_and_no_time_is_refused() {
    let (mut w, _, admin, mo) = ranked();
    w.chat(ALPHA, &mo, "!kick bravo 2d");
    assert!(w.told_all(ALPHA, &mo).contains("A moderator's kick lasts 1 day at most: an admin can make it longer."));
    w.chat(ALPHA, &mo, "!kick bravo 0m");
    assert!(w.told_all(ALPHA, &mo).contains("0m lasts no time: give a time like 30m, or none."));
    w.chat(ALPHA, &mo, "!kick bravo never camp the spawn");
    let kick = &w.sent_word(ALPHA, "kick")[0];
    assert_eq!(kick.args[1], "never camp the spawn (every server)", "a kick with a reason, never a ban for good");
    w.chat(ALPHA, &mo, &format!("!kick {} perm", id('b')));
    assert!(w.told_all(ALPHA, &mo).contains("A kick for good is a ban: !ban is for admins and up."));
    w.chat(ALPHA, &admin, &format!("!kick {} 2d", id('b')));
    assert!(w.banned_on(BRAVO, &id('b')), "by their ID, someone who left: a time keeps them off every server");
}

#[test]
fn a_probationary_moderators_request_waits_and_happens_as_the_confirmers() {
    let (mut w, _, admin, mo) = ranked();
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.chat(ALPHA, &pro, "!mute bravo 10m spam");
    assert!(!w.muted_on(ALPHA, &id('b')), "a request, not done");
    assert!(w.told_all(ALPHA, &pro).contains("Request 1: !mute Bravo 10m spam. It waits for a moderator or admin"));
    assert!(w.told_all(ALPHA, &mo).contains("BE A HERO! REPORT VIOLATORS! Pro (probationary moderator) asks: !mute Bravo 10m spam"));
    w.chat(ALPHA, &pro, "!players");
    assert!(w.told_all(ALPHA, &pro).contains("on:"), "the looking commands run as a moderator's");
    w.chat(ALPHA, &mo, "!requests");
    assert!(w.told_all(ALPHA, &mo).contains("1: Pro asked"));
    w.chat(ALPHA, &admin, "!confirm 1");
    assert!(w.muted_on(ALPHA, &id('b')), "done now");
    let by: String = w.db.conn().query_row("SELECT by_name FROM actions WHERE kind = 'mute'", [], |r| r.get(0)).unwrap();
    assert_eq!(by, "Admin", "as the confirmer's");
    assert!(w.told_all(ALPHA, &pro).contains("Admin confirmed your request 1"));
    w.chat(ALPHA, &mo, "!confirm 1");
    assert!(w.told_all(ALPHA, &mo).contains("No request 1 is waiting."), "its number is free again");
}

#[test]
fn a_confirm_whose_console_answers_late_is_decided_and_never_done_twice() {
    // The audit of 7 December 2026, A7: a timeout or a dropped link isn't a refusal; what was confirmed is on
    // Huragok's list already, and the request was left waiting to be confirmed (and done) again
    let (mut w, _, admin, mo) = ranked();
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.chat(ALPHA, &pro, "!mute bravo 1h spam");
    w.consoles.get_mut(&ALPHA).unwrap().frozen = true;
    w.chat(ALPHA, &mo, "!confirm 1");
    w.thaw(ALPHA);
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL"), 1, "the mute is on Huragok's list");
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'confirmed'"), 1, "and the request decided");
    assert!(!w.told_all(ALPHA, &mo).contains("still waiting"), "{}", w.told_all(ALPHA, &mo));
    w.chat(ALPHA, &admin, "!confirm 1");
    assert!(w.told_all(ALPHA, &admin).contains("No request 1 is waiting."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.count("SELECT count(*) FROM mutes"), 1, "one mute for one request");
    // A console that turns it down still leaves it waiting
    w.chat(ALPHA, &pro, "!mute bravo 10m spam");
    w.consoles.get_mut(&ALPHA).unwrap().refuse.push("mute".into());
    w.chat(ALPHA, &mo, "!confirm 1");
    w.consoles.get_mut(&ALPHA).unwrap().refuse.clear();
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 1, "{}", w.told_all(ALPHA, &mo));
}

#[test]
fn a_probationarys_acting_command_is_a_request_whatever_its_row_while_they_may_use_it_at_all() {
    // Decided 22 December 2026 (the audit of 7 December's design question 1, A): their acting stays a
    // request through Huragok (D17), at a row lowered to their own rank or below too, where it used to be done directly
    let (mut w, _, _, mo) = ranked();
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('mute', 'probationary'), ('warn', 'member'), ('say', 'probationary')", []).unwrap();
    w.chat(ALPHA, &pro, "!mute bravo 10m spam");
    assert!(!w.muted_on(ALPHA, &id('b')), "a request, not done");
    assert!(w.told_all(ALPHA, &pro).contains("Request 1: !mute Bravo 10m spam."), "{}", w.told_all(ALPHA, &pro));
    w.chat(ALPHA, &pro, "!warn bravo spam");
    assert!(w.told_all(ALPHA, &pro).contains("Request 2: !warn Bravo spam."), "{}", w.told_all(ALPHA, &pro));
    assert_eq!(w.count("SELECT count(*) FROM actions"), 0);
    // A command that names nobody, lowered to them, is theirs to use
    w.chat(ALPHA, &pro, "!say hello");
    assert_eq!(w.sent_word(ALPHA, "say").len(), 1, "{}", w.told_all(ALPHA, &pro));
    // A moderator may still do it at once
    w.chat(ALPHA, &mo, "!mute bravo 10m spam");
    assert!(w.muted_on(ALPHA, &id('b')));
    // Raised above a moderator's, it's above them: no request
    w.db.conn().execute("UPDATE command_ranks SET rank = 'admin' WHERE command = 'warn'", []).unwrap();
    w.chat(ALPHA, &pro, "!warn bravo again");
    assert!(w.told_all(ALPHA, &pro).contains("!warn is for admins and up."), "{}", w.told_all(ALPHA, &pro));
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 2);
    // From Discord the same
    let member = vergil::Member { member: "3000".into(), name: "Pro".into(), rank: vergil::Rank::Probationary, player: None, server: None };
    let reply = w.discord(&member, "mute", &format!("{} 10m spam", id('b')));
    assert!(reply.ok && reply.message.contains("Request 3"), "{}", reply.message);
}

#[test]
fn what_a_confirm_runs_passes_every_check_it_would_typed_by_the_confirmer() {
    // The audit of 4 December 2026: a confirmer's command instead ran with no rank check, no off, nowhere kept out
    let (mut w, fac, admin, mo) = ranked();
    let (pro, bravo) = (id('c'), id('b'));
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.chat(ALPHA, &pro, "!mute bravo 10m spam");
    // A moderator can't ban by confirming: !ban is an admin's
    w.chat(ALPHA, &mo, "!confirm 1 ban perm x");
    assert!(w.told_all(ALPHA, &mo).contains("!ban is for admins and up. Request 1 is still waiting: nothing was done."), "{}", w.told_all(ALPHA, &mo));
    assert!(!w.banned_on(ALPHA, &bravo) && !w.banned_on(BRAVO, &bravo), "nobody banned");
    assert_eq!(w.count("SELECT count(*) FROM actions"), 0, "nothing on the ledger");
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 1, "the request still waits");
    // Nor run a command switched off, or one never typed in game, faculty included
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('kick', 'off')", []).unwrap();
    w.chat(ALPHA, &fac, "!confirm 1 kick 1h");
    assert!(w.told_all(ALPHA, &fac).contains("!kick is switched off here. Request 1 is still waiting"), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &fac, "!confirm 1 vpnallow");
    assert!(w.told_all(ALPHA, &fac).contains("!vpnallow is for Discord, Huragok's window and its terminal"), "{}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &fac, "!confirm 1 frobnicate");
    assert!(w.told_all(ALPHA, &fac).contains("There's no !frobnicate. Request 1 is still waiting"), "{}", w.told_all(ALPHA, &fac));
    assert_eq!(w.count("SELECT count(*) FROM actions"), 0);
    // The command asked for is checked as it stands now: the host made !mute an admin's since it was asked
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('mute', 'admin')", []).unwrap();
    w.chat(ALPHA, &mo, "!confirm 1");
    assert!(w.told_all(ALPHA, &mo).contains("!mute is for admins and up. Request 1 is still waiting"), "{}", w.told_all(ALPHA, &mo));
    assert!(!w.muted_on(ALPHA, &bravo));
    // Whoever may ban still bans instead, as the confirm's help says
    w.chat(ALPHA, &admin, "!confirm 1 ban perm x");
    assert!(w.banned_on(BRAVO, &bravo), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'confirmed'"), 1);
}

#[test]
fn five_requests_wait_at_most_a_denial_is_told_at_the_next_join_and_a_demotion_drops_them() {
    let (mut w, fac, _, mo) = ranked();
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    for _ in 0..5 {
        w.advance(4);
        w.chat(ALPHA, &pro, "!warn bravo spam");
    }
    w.advance(4);
    w.chat(ALPHA, &pro, "!warn bravo spam");
    assert!(w.told_all(ALPHA, &pro).contains("You have 5 requests waiting already"));
    w.leave(ALPHA, 5);
    w.chat(ALPHA, &mo, "!deny 2 not enough");
    w.clear();
    w.join(ALPHA, 5, "Pro", &pro);
    assert!(w.told_all(ALPHA, &pro).contains("Mod turned down your request 2"), "told as they come back");
    w.chat(ALPHA, &fac, "!demote pro");
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 0, "a demotion drops them");
}

#[test]
fn a_probationarys_requests_go_with_their_rank_however_it_goes() {
    // The audit of 7 December 2026, A8: only !demote and the window dropped them; a ban for good (the rank goes with
    // it) or a role taken off on a server left them for a moderator to confirm, on a banned ex-probationary's word
    let (mut w, _, admin, mo) = ranked();
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.chat(ALPHA, &pro, "!mute bravo 1h spam");
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 1);
    w.chat(ALPHA, &admin, "!ban pro abuse");
    assert_eq!(rank_of(&w, &pro), "player", "the rank went with the ban");
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'dropped'"), 1, "and the request with it");
    w.chat(ALPHA, &mo, "!confirm 1");
    assert!(w.told_all(ALPHA, &mo).contains("No request 1 is waiting."), "{}", w.told_all(ALPHA, &mo));
    assert!(!w.muted_on(ALPHA, &id('b')));
}

#[test]
fn a_moderators_strike_that_would_ban_goes_to_an_admin() {
    let (mut w, _, admin, mo) = ranked();
    w.rule(WordRule::new(1, "threats").with_words(["threatword"]).with_steps([Step::new(1, Does::Ban)]));
    w.chat(ALPHA, &mo, "!strike bravo threats said it in voice");
    assert!(!w.banned_on(ALPHA, &id('b')));
    assert!(w.told_all(ALPHA, &mo).contains("It waits for an admin to confirm it."));
    w.chat(ALPHA, &mo, "!confirm 1");
    assert!(w.told_all(ALPHA, &mo).contains("it's for an admin to confirm"));
    w.chat(ALPHA, &admin, "!confirm 1");
    assert!(w.banned_on(BRAVO, &id('b')));
}

#[test]
fn a_strike_takes_the_rows_the_host_set_for_banname_and_ban() {
    // The audit of 7 December 2026, A4: !strike <player> name banned a name whatever !banname's row said (off
    // included), and a strike that bans needed "an admin", fixed, whatever !ban's row said (D45)
    let (mut w, fac, admin, mo) = ranked();
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('banname', 'off'), ('ban', 'faculty')", []).unwrap();
    w.chat(ALPHA, &mo, "!strike bravo name");
    assert!(w.told_all(ALPHA, &mo).contains("A strike on a name bans it: !banname is switched off here."), "{}", w.told_all(ALPHA, &mo));
    assert_eq!(w.count("SELECT count(*) FROM banned_names"), 0, "nothing banned");
    assert!(w.on(ALPHA, &id('b')));
    // !ban is faculty's: an admin's strike that would ban is refused as !ban is (a request goes to an admin at most)
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Ban)]));
    w.chat(ALPHA, &admin, "!strike bravo slurs");
    assert!(w.told_all(ALPHA, &admin).contains("A strike on slurs now bans for good: !ban is for faculty and up."), "{}", w.told_all(ALPHA, &admin));
    assert!(!w.banned_on(ALPHA, &id('b')) && !w.banned_on(BRAVO, &id('b')));
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0);
    w.chat(ALPHA, &fac, "!strike bravo slurs");
    assert!(w.banned_on(BRAVO, &id('b')), "faculty may: {}", w.told_all(ALPHA, &fac));
    // !ban switched off: nobody bans by strike, faculty included
    w.db.conn().execute("UPDATE command_ranks SET rank = 'off' WHERE command = 'ban'", []).unwrap();
    w.join(ALPHA, 6, "Echo", &id('9'));
    w.chat(ALPHA, &fac, "!strike echo slurs");
    assert!(w.told_all(ALPHA, &fac).contains("!ban is switched off here: nothing was done."), "{}", w.told_all(ALPHA, &fac));
    assert!(!w.banned_on(BRAVO, &id('9')));
    // A row the host lowered: !banname for moderators lets a moderator's strike ban a name
    w.db.conn().execute("UPDATE command_ranks SET rank = 'moderator' WHERE command = 'banname'", []).unwrap();
    w.chat(ALPHA, &mo, "!strike echo name");
    assert_eq!(w.count("SELECT count(*) FROM banned_names WHERE name = 'Echo'"), 1, "{}", w.told_all(ALPHA, &mo));
}

#[test]
fn a_probationarys_strike_that_would_ban_is_one_request_for_an_admin() {
    // The audit of 7 December 2026, A9: it was "a moderator or admin"'s; a moderator's confirm made a second request,
    // for an admin, and left the first waiting: both confirmed, two strikes and two bans for one asked
    let (mut w, _, admin, mo) = ranked();
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Ban)]));
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    w.chat(ALPHA, &pro, "!strike bravo slurs");
    assert!(w.told_all(ALPHA, &pro).contains("Request 1: !strike Bravo slurs. It waits for an admin to confirm it."), "{}", w.told_all(ALPHA, &pro));
    w.chat(ALPHA, &mo, "!confirm 1");
    assert!(w.told_all(ALPHA, &mo).contains("Request 1 would ban: it's for an admin to confirm."), "{}", w.told_all(ALPHA, &mo));
    assert_eq!(w.count("SELECT count(*) FROM requests"), 1, "no second request");
    w.chat(ALPHA, &admin, "!confirm 1");
    assert!(w.banned_on(BRAVO, &id('b')));
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 1);
    assert_eq!(w.count("SELECT count(*) FROM requests WHERE status = 'waiting'"), 0);
    // A strike that wouldn't ban is still any moderator's
    w.rule(WordRule::new(2, "spam").with_words(["spamword"]).with_steps([Step::new(1, Does::Mute(DAY))]));
    w.join(ALPHA, 6, "Echo", &id('9'));
    w.chat(ALPHA, &pro, "!strike echo spam");
    assert!(w.told_all(ALPHA, &pro).contains("It waits for a moderator or admin to confirm it."), "{}", w.told_all(ALPHA, &pro));
}

#[test]
fn who_may_confirm_a_request_is_its_own_column_and_what_ran_is_kept() {
    // The Python version kept both (commands_requests.needs and done); the exporter found Rust's requests had no column
    // for either (1 December 2026)
    let (mut w, _, admin, mo) = ranked();
    w.rule(WordRule::new(1, "threats").with_words(["threatword"]).with_steps([Step::new(1, Does::Ban)]));
    w.chat(ALPHA, &mo, "!strike bravo threats said it in voice");
    let (needs, words): (Option<String>, String) =
        w.db.conn().query_row("SELECT needs, words FROM requests", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(needs.as_deref(), Some("admin"));
    assert!(!words.contains("for an admin"), "never a word of the command: {words}");
    w.chat(ALPHA, &mo, "!requests");
    assert!(w.told_all(ALPHA, &mo).contains("(for an admin: it bans them for good)"));
    w.chat(ALPHA, &admin, "!confirm 1");
    let ran: Option<String> = w.db.conn().query_row("SELECT ran FROM requests", [], |r| r.get(0)).unwrap();
    assert_eq!(ran.as_deref(), Some("!strike Bravo threats said it in voice"));
    let id: i64 = w.db.conn().query_row("SELECT id FROM requests", [], |r| r.get(0)).unwrap();
    assert_eq!(vergil::Book::new(w.db.conn()).request_ran(id).unwrap(), ran);
}

#[test]
fn someone_ranked_who_never_joined_is_known_by_the_name_their_note_gives_them() {
    // commands.toml's note beside an ID ("Erin: promoted by Alice on 2026-10-18"), which the exporter brings over
    let (mut w, fac, _, _) = ranked();
    let erin = id('e');
    w.rank(&erin, "", "admin");
    w.db.conn().execute("UPDATE ranks SET note = 'Erin: promoted by Alice on 2026-10-18' WHERE player = (SELECT id FROM players WHERE player_id = ?1)", [&erin]).unwrap();
    w.chat(ALPHA, &fac, "!admin list");
    assert!(w.told_all(ALPHA, &fac).contains("Erin"), "{}", w.told_all(ALPHA, &fac));
    let book = vergil::Book::new(w.db.conn());
    let key = book.player(&erin).unwrap().unwrap().key;
    book.set_rank(key, vergil::Rank::Moderator, "Faculty", w.now()).unwrap();
    assert_eq!(book.rank_notes().unwrap().get(&key).map(String::as_str), Some("Erin: promoted by Alice on 2026-10-18"), "a new rank keeps who they are");
}

#[test]
fn a_discord_claims_note_ends_with_any_change_to_the_rank_and_never_comes_back() {
    // Decided 4 December 2026: the rank a claim noted ("(was admin)") comes back at an unlink only while the claim's
    // own grant still stands; any later change to the rank, from anywhere, ends it. Who they are, noted otherwise, stays
    let (w, _, _, _) = ranked();
    let book = vergil::Book::new(w.db.conn());
    let note = |book: &vergil::Book<'_>, key: i64| book.rank_notes().unwrap().get(&key).cloned();
    let fran = book.player_key(&id('e'), "Fran", w.now()).unwrap();
    book.set_rank(fran, vergil::Rank::Admin, "Host", w.now()).unwrap();
    book.set_rank(fran, vergil::Rank::Faculty, "Discord", w.now()).unwrap();
    let claimed = format!("Fran: faculty, {} (was admin)", vergil::rank::CLAIMED);
    book.set_rank_note(fran, Some(&claimed)).unwrap();
    // The same rank given again changes nothing: the claim's grant stands
    book.set_rank(fran, vergil::Rank::Faculty, "Host", w.now()).unwrap();
    assert_eq!(note(&book, fran).as_deref(), Some(claimed.as_str()));
    // Demoted, then faculty again: the claim's note is gone, and faculty again doesn't bring it back
    book.set_rank(fran, vergil::Rank::Moderator, "Host", w.now()).unwrap();
    assert_eq!(note(&book, fran), None, "a change ends the claim's note");
    book.set_rank(fran, vergil::Rank::Faculty, "Host", w.now()).unwrap();
    assert_eq!(note(&book, fran), None);
    // A note saying who they are isn't a claim's: it stays through changes
    book.set_rank_note(fran, Some("Fran: made faculty by the host")).unwrap();
    book.set_rank(fran, vergil::Rank::Admin, "Host", w.now()).unwrap();
    assert_eq!(note(&book, fran).as_deref(), Some("Fran: made faculty by the host"));
}

#[test]
fn who_may_run_what_is_the_hosts_and_off_is_off_for_faculty_too() {
    let (mut w, fac, _, mo) = ranked();
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('kick', 'admin'), ('warn', 'off')", []).unwrap();
    w.chat(ALPHA, &mo, "!kick bravo");
    assert!(w.told_all(ALPHA, &mo).contains("!kick is for admins and up."));
    w.chat(ALPHA, &fac, "!warn bravo");
    assert!(w.told_all(ALPHA, &fac).contains("!warn is switched off here."));
    w.chat(ALPHA, &id('b'), "!frobnicate");
    assert!(w.told_all(ALPHA, &id('b')).contains("Unknown command !frobnicate. Type !help for commands."));
    w.chat(ALPHA, &id('b'), "!help");
    let help = w.told_all(ALPHA, &id('b'));
    assert!(help.contains("!strikes") && !help.contains("!ban "), "a player's own commands: {help}");
}

#[test]
fn a_command_used_again_too_soon_is_dropped_but_admins_wait_for_nothing() {
    let (mut w, _, admin, mo) = ranked();
    let line = |who: &str| json!({"channel": "all", "id": who, "name": "", "text": "!players"});
    w.event(ALPHA, "chat", line(&mo));
    w.event(ALPHA, "chat", line(&mo));
    assert_eq!(w.told(ALPHA, &mo).iter().filter(|l| l.contains("on:")).count(), 1);
    w.event(ALPHA, "chat", line(&admin));
    w.event(ALPHA, "chat", line(&admin));
    assert_eq!(w.told(ALPHA, &admin).iter().filter(|l| l.contains("on:")).count(), 2);
}

#[test]
fn an_admin_unmade_on_a_servers_own_list_keeps_no_rank_never_a_moderator_by_surprise() {
    let (mut w, _, admin, _) = ranked();
    w.event(ALPHA, "admin_removed", json!({"id": admin, "by": "Host"}));
    assert_eq!(rank_of(&w, &admin), "player");
    assert!(!w.consoles[&BRAVO].admins.iter().any(|a| a.0 == admin));
}

#[test]
fn every_command_has_one_name_and_novote_is_anyones_who_may_use_it() {
    let mut names: Vec<&str> = vergil::command::COMMANDS.iter().map(|s| s.name).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(names.len(), before, "one name each");
    assert!(!names.contains(&"yes") && !names.contains(&"no"), "the server's own votes");
    let (mut w, _, admin, mo) = ranked();
    w.chat(ALPHA, &admin, "!novote bravo 1h spam");
    w.chat(ALPHA, &mo, "!novote bravo 5m");
    assert!(!w.told_all(ALPHA, &mo).contains("changing that takes"), "whoever took them (D26): {}", w.told_all(ALPHA, &mo));
    w.chat(ALPHA, &mo, "!allowvote bravo");
    assert!(w.told_all(ALPHA, &mo).contains("can call votes again"), "{}", w.told_all(ALPHA, &mo));
    w.chat(ALPHA, &admin, "!novote bravo 1h spam");
    w.chat(ALPHA, &mo, "!novote admin");
    assert!(w.told_all(ALPHA, &mo).contains("is an admin; you can't do that to them."), "nobody takes the votes of their own rank or above");
    w.chat(ALPHA, &admin, "!novote bravo 0m");
    assert!(w.told_all(ALPHA, &admin).contains("0m lasts no time"));
    let pro = id('c');
    w.rank(&pro, "Pro", "probationary");
    w.chat(ALPHA, &mo, "!confirm three");
    assert!(w.told_all(ALPHA, &mo).contains("'three' isn't a request's number"), "told, not a crash");
}
