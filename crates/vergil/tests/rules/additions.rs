//! The ONI RCON package's moderation additions (E5, `design/moderation-additions.md`): mute kinds and shadow mutes in
//! the one mutes table (P15). Behaviour from ONI RCON's spec, `design/oni-rcon/04` (F1 MUTE); the fake console reads
//! `mute`'s arguments as Project Reclaimer 0.10.12 did on 3 December 2026.

use serde_json::json;
use vergil::{Ask, MuteHow, MuteKind};

use crate::world::*;

/// A moderator and Bravo on Alpha; Charlie on Bravo.
fn staffed() -> (World, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let alice = id('a');
    w.rank(&alice, "Alice", "moderator");
    w.join(ALPHA, 1, "Alice", &alice);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.join(BRAVO, 2, "Charlie", &id('c'));
    w.clear();
    (w, alice)
}

/// Each mute kept: (kind, shadow, lifted).
fn mutes(w: &World) -> Vec<(String, bool, bool)> {
    let mut statement = w.db.conn().prepare("SELECT kind, shadow, lifted IS NOT NULL FROM mutes ORDER BY id").unwrap();
    statement.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_plain_mute_is_sent_and_kept_as_it_always_was() {
    let (mut w, alice) = staffed();
    w.chat(ALPHA, &alice, "!mute bravo 30m spam");
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args[..2], [id('b'), "1800s".to_owned()], "no kind word: 0.10.12 reads it as all");
    assert!(mute.args[2].starts_with("spam"), "{:?}", mute.args);
    assert_eq!(mute.args.len(), 3);
    assert_eq!(mutes(&w), [("all".to_owned(), false, false)]);
    assert!(w.told_all(ALPHA, &alice).contains("is muted on every server for 30 minutes (case 1)."), "{}", w.told_all(ALPHA, &alice));
}

/// A mute from a form (the window, the terminal): what it silences picked, never typed.
fn form_mute(w: &mut World, player: &str, time: Option<&str>, reason: &str, how: MuteHow) -> vergil::LocalReply {
    w.ask(Ask::Act { verb: "mute".into(), player: player.into(), time: time.map(str::to_owned), reason: reason.into(), how })
}

#[test]
fn a_voice_or_text_mute_from_a_form_and_a_shadow_mute_go_to_the_server_as_it_reads_them() {
    let (mut w, alice) = staffed();
    let reply = form_mute(&mut w, "Bravo", Some("30m"), "mic spam", MuteHow { kind: MuteKind::Voice, shadow: false });
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args[..3], [id('b'), "voice".to_owned(), "1800s".to_owned()]);
    assert!(mute.args[3].starts_with("mic spam"), "{:?}", mute.args);
    assert!(reply.message.contains("is voice-muted on every server for 30 minutes (case 1) (they can still type)."), "{}", reply.message);
    // `!shadowmute` in game, its own command: `shadow` last, whatever the reason says
    w.chat(ALPHA, &alice, "!unmute bravo");
    w.clear();
    w.chat(ALPHA, &alice, "!shadowmute bravo spam");
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args.first(), Some(&id('b')));
    assert_eq!(mute.args[1], "all", "the kind right after the player: 0.10.12 reads shadow only with one");
    assert_eq!(mute.args.last().map(String::as_str), Some("shadow"));
    assert!(mute.args[2].starts_with("spam"), "{:?}", mute.args);
    assert!(w.told_all(ALPHA, &alice).contains("is shadow-muted on every server until someone unmutes them"), "{}", w.told_all(ALPHA, &alice));
    assert!(w.told_all(ALPHA, &alice).contains("they aren't told"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(mutes(&w), [("voice".to_owned(), false, true), ("all".to_owned(), true, false)]);
}

#[test]
fn in_game_a_mute_takes_a_player_a_time_and_a_reason_and_nothing_else() {
    // Decided 3 December 2026: arguments on in-game commands confuse staff
    let (mut w, alice) = staffed();
    w.chat(ALPHA, &alice, "!mute bravo 10m voice chat abuse");
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args[1], "600s");
    assert!(mute.args[2].starts_with("voice chat abuse"), "{:?}", mute.args);
    assert_eq!(mutes(&w), [("all".to_owned(), false, false)], "a kind word typed is only the reason's");
    w.chat(ALPHA, &alice, "!unmute bravo");
    w.clear();
    // `shadow` typed is a reason too: never the console's flag (the reason isn't the last word alone)
    w.chat(ALPHA, &alice, "!mute bravo shadow");
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!(mute.args.len(), 2, "{:?}", mute.args);
    assert!(mute.args[1].starts_with("shadow") && mute.args[1] != "shadow", "{:?}", mute.args);
    assert_eq!(mutes(&w).last(), Some(&("all".to_owned(), false, false)), "told: a plain mute");
}

#[test]
fn a_mute_kind_is_kept_through_a_rejoin_and_the_server_forgetting_it() {
    let (mut w, _) = staffed();
    form_mute(&mut w, "Bravo", Some("1h"), "", MuteHow { kind: MuteKind::Voice, shadow: true });
    w.leave(ALPHA, 4);
    w.advance(60);
    w.clear();
    w.join(BRAVO, 3, "Bravo", &id('b'));
    let mute = &w.sent_word(BRAVO, "mute")[0];
    assert_eq!(mute.args[..3], [id('b'), "voice".to_owned(), "3540s".to_owned()], "{:?}", mute.args);
    assert_eq!(mute.args.last().map(String::as_str), Some("shadow"), "still a shadow mute: never told by being put back");
}

/// The seconds the server's mute was sent for, the last time one was.
fn sent_for(w: &World, server: i64) -> i64 {
    let mute = w.sent_word(server, "mute").last().cloned().expect("a mute sent");
    mute.args.iter().find_map(|a| a.strip_suffix('s').and_then(|n| n.parse().ok())).expect("a time")
}

/// When the last of the mutes not lifted ends.
fn last_end(w: &World) -> i64 {
    w.db.conn().query_row("SELECT max(ends) FROM mutes WHERE lifted IS NULL", [], |r| r.get(0)).unwrap()
}

#[test]
fn mutes_stack_each_new_one_adding_its_time_and_none_refused_for_being_weaker() {
    // Decided 3 December 2026: mutes add up, a new one adding its time to one already active, and a weaker one is
    // never refused, which would take away the staff's discretion
    let (mut w, alice) = staffed();
    w.chat(ALPHA, &alice, "!mute bravo 1d spam");
    let day = last_end(&w);
    w.advance(600);
    w.clear();
    // A voice mute of an hour on top: its hour added to what's left; the server's mute of both (a lighter kind never
    // loosens a wider one) until the last ends
    let reply = form_mute(&mut w, "Bravo", Some("1h"), "", MuteHow { kind: MuteKind::Voice, shadow: false });
    assert!(reply.ok && reply.message.contains("added to the mute already on:") && reply.message.contains("left in all"), "{}", reply.message);
    assert_eq!(last_end(&w), day + 3_600);
    assert_eq!(sent_for(&w, ALPHA), last_end(&w) - w.now());
    assert_eq!(w.sent_word(ALPHA, "mute")[0].args.len(), 3, "of both: no kind word");
    // A minute more: never refused for being shorter
    w.clear();
    w.chat(ALPHA, &alice, "!mute bravo 1m");
    assert!(w.told_all(ALPHA, &alice).contains("added to the mute already on"), "{}", w.told_all(ALPHA, &alice));
    assert_eq!(last_end(&w), day + 3_600 + 60);
    assert_eq!(sent_for(&w, ALPHA), last_end(&w) - w.now());
    // A shadow mute on top: its time added, and told, as they know they're muted already
    w.clear();
    w.chat(ALPHA, &alice, "!shadowmute bravo 1h");
    assert_eq!(last_end(&w), day + 3_600 + 60 + 3_600);
    assert!(!w.sent_word(ALPHA, "mute")[0].args.contains(&"shadow".to_owned()));
    // Put back after a rejoin: everything that's left, in all
    w.leave(ALPHA, 4);
    w.advance(60);
    w.clear();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    assert_eq!(sent_for(&w, ALPHA), last_end(&w) - w.now());
    // One unmute lifts them all
    w.chat(ALPHA, &alice, "!unmute bravo");
    assert!(mutes(&w).iter().all(|(_, _, lifted)| *lifted));
}

#[test]
fn mutes_given_while_theyre_away_stack_as_they_join() {
    let (mut w, alice) = staffed();
    w.leave(ALPHA, 4);
    w.chat(ALPHA, &alice, "!mute bravo 10m spam");
    w.chat(ALPHA, &alice, "!shadowmute bravo 20m");
    assert!(w.told_all(ALPHA, &alice).contains("added to any mute of theirs still on"), "{}", w.told_all(ALPHA, &alice));
    w.advance(5);
    w.clear();
    w.join(BRAVO, 3, "Bravo", &id('b'));
    assert_eq!(sent_for(&w, BRAVO), 1_800, "ten minutes and twenty, in all");
    assert!(!w.sent_word(BRAVO, "mute")[0].args.contains(&"shadow".to_owned()), "a told one among them: told");
}

#[test]
fn a_mute_for_good_holds_and_a_timed_one_on_top_changes_nothing_of_it() {
    let (mut w, alice) = staffed();
    w.chat(ALPHA, &alice, "!mute bravo spam");
    w.clear();
    w.chat(ALPHA, &alice, "!mute bravo 1h");
    assert!(w.told_all(ALPHA, &alice).contains("they stay muted until someone unmutes them"), "{}", w.told_all(ALPHA, &alice));
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert!(!mute.args.iter().any(|a| a.ends_with('s') && a[..a.len() - 1].parse::<i64>().is_ok()), "for good: no time sent: {:?}", mute.args);
}

#[test]
fn a_mute_given_on_the_server_keeps_its_kind_and_shadow() {
    let (mut w, _) = staffed();
    w.event(ALPHA, "mute", json!({"id": id('b'), "name": "Bravo", "by": "Admin", "kind": "text", "shadow": true, "expires": 0, "reason": "spam"}));
    assert_eq!(mutes(&w), [("text".to_owned(), true, false)]);
    // Without them (a server before 0.10): both, told
    w.event(ALPHA, "mute", json!({"id": id('c'), "name": "Charlie", "by": "Admin", "expires": 0}));
    assert_eq!(mutes(&w)[1], ("all".to_owned(), false, false));
}

#[test]
fn the_lists_say_what_a_mute_silences() {
    let (mut w, alice) = staffed();
    form_mute(&mut w, "Bravo", Some("1h"), "", MuteHow { kind: MuteKind::Voice, shadow: false });
    w.chat(ALPHA, &alice, "!shadowmute charlie");
    w.clear();
    w.chat(ALPHA, &alice, "!mutes");
    let said = w.told_all(ALPHA, &alice);
    assert!(said.contains("voice-muted by Host"), "{said}");
    assert!(said.contains("shadow-muted by Alice"), "{said}");
    w.chat(ALPHA, &alice, "!whois bravo");
    assert!(w.told_all(ALPHA, &alice).contains("Now: voice-muted by Host"), "{}", w.told_all(ALPHA, &alice));
}

#[test]
fn the_window_and_the_terminal_give_a_kind_and_shadow_too() {
    let (mut w, _) = staffed();
    let how = MuteHow { kind: MuteKind::Text, shadow: true };
    let reply = w.ask(Ask::Act { verb: "mute".into(), player: "Bravo".into(), time: Some("30m".into()), reason: "spam".into(), how });
    assert!(reply.ok && reply.message.contains("is shadow-muted (text) on every server for 30 minutes"), "{}", reply.message);
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert_eq!((mute.args[1].as_str(), mute.args.last().map(String::as_str)), ("text", Some("shadow")));
    // Only a mute has a kind: a kick given one is a plain kick
    let reply = w.ask(Ask::Act { verb: "warn".into(), player: "Charlie".into(), time: None, reason: "shadow".into(), how });
    assert!(reply.ok, "{}", reply.message);
}

// ---- the search (P11) ----------------------------------------------------------------------------------------------

/// Alice (a moderator) and Bravo on Alpha, Bravo red with tag LZ; Charlie blue on Bravo.
fn searching() -> (World, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let alice = id('a');
    w.rank(&alice, "Alice", "moderator");
    w.join_on(ALPHA, 1, "Alice", &alice, "Blue");
    w.join_on(ALPHA, 4, "Bravo", &id('b'), "Red");
    w.join_on(BRAVO, 2, "Charlie", &id('c'), "Blue");
    // Teams come with `players`, as the service reads it every 30 s
    w.refresh(ALPHA);
    w.refresh(BRAVO);
    w.clear();
    (w, alice)
}

#[test]
fn players_takes_fields_and_finds_a_name_a_typo_away() {
    let (mut w, alice) = searching();
    w.chat(ALPHA, &alice, "!players team:red");
    let said = w.told_all(ALPHA, &alice);
    assert!(said.contains("Bravo") && !said.contains("Alice"), "{said}");
    w.chat(ALPHA, &alice, "!players brovo");
    assert!(w.told_all(ALPHA, &alice).contains("(near the name)"), "{}", w.told_all(ALPHA, &alice));
    // server: looks on every server
    w.chat(ALPHA, &alice, "!players server:bravo team:blue");
    let said = w.told_all(ALPHA, &alice);
    assert!(said.contains("Charlie") && said.contains("@1"), "{said}");
    w.chat(ALPHA, &alice, "!players team:green");
    assert!(w.told_all(ALPHA, &alice).contains("Nobody on matches that."));
    // Vergil's own syntax as before: a server's name, all
    w.chat(ALPHA, &alice, "!players bravo");
    assert!(w.told_all(ALPHA, &alice).contains("Charlie"), "Bravo the server: {}", w.told_all(ALPHA, &alice));
}

#[test]
fn a_name_a_typo_away_is_offered_never_acted_on() {
    let (mut w, alice) = searching();
    w.chat(ALPHA, &alice, "!kick brovo spam");
    let said = w.told_all(ALPHA, &alice);
    assert!(said.contains("Nobody here is called 'brovo'. Did you mean this? Use #4"), "{said}");
    assert!(w.sent_word(ALPHA, "kick").is_empty(), "never a guess acted on");
    // As typed, as always
    w.chat(ALPHA, &alice, "!kick bravo spam");
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 1);
}

// ---- VPN allow and revoke (P12, C5) -------------------------------------------------------------------------------

fn faculty_member() -> vergil::Member {
    vergil::Member { member: "3000".into(), name: "Alice".into(), rank: vergil::Rank::Faculty, player: None, server: None }
}

/// The ledger's rows of a kind: (target IP, reason, ok, reply).
fn vpn_rows(w: &World, kind: &str) -> Vec<(Option<String>, String, bool, Option<String>)> {
    let mut statement = w.db.conn().prepare("SELECT target_ip, reason, ok, reply FROM actions WHERE kind = ?1 ORDER BY id").unwrap();
    statement.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_vpn_allowance_reaches_every_server_by_player_id_and_is_on_the_ledger() {
    let (mut w, _) = staffed();
    let reply = w.discord(&faculty_member(), "vpnallow", "Bravo \"a regular on a VPN\"");
    assert!(reply.ok, "{}", reply.message);
    assert!(reply.message.contains("may join through a VPN on every server (case 1)."), "{}", reply.message);
    for server in [ALPHA, BRAVO] {
        let sent = w.sent_word(server, "vpnallow");
        assert_eq!(sent[0].args, [id('b'), "a regular on a VPN".to_owned()], "by player ID, never a name");
        assert_eq!(w.consoles[&server].vpn_allowed.len(), 1);
    }
    assert_eq!(vpn_rows(&w, "vpnallow"), [(None, "a regular on a VPN".to_owned(), true, Some(format!("{} may join through a VPN on every server sharing the ban list.", id('b'))))]);
    assert_eq!(w.count("SELECT count(*) FROM vpn_allowed WHERE lifted IS NULL"), 1);
    // Revoked: off every server, the list kept as history
    let reply = w.discord(&faculty_member(), "vpnrevoke", &id('b')[..8]);
    assert!(reply.ok && reply.message.contains("meets the VPN block again from their next join, on every server (case 2)."), "{}", reply.message);
    assert!(w.consoles[&ALPHA].vpn_allowed.is_empty() && w.consoles[&BRAVO].vpn_allowed.is_empty());
    assert_eq!(w.count("SELECT count(*) FROM vpn_allowed WHERE lifted IS NOT NULL"), 1);
    // !whois says each as what it was, never as a warning
    let whois = w.discord(&faculty_member(), "whois", "Bravo");
    assert!(whois.message.contains("let through the VPN block by Alice (from Discord): a regular on a VPN"), "{}", whois.message);
    assert!(whois.message.contains("VPN allowance taken back by Alice"), "{}", whois.message);
    assert!(!whois.message.contains("warn by"), "{}", whois.message);
}

#[test]
fn an_address_or_range_is_allowed_as_typed_and_never_said_back() {
    let (mut w, _) = staffed();
    let reply = w.ask(Ask::Vpn { allow: true, target: "198.51.100.0/24".into(), note: "the office".into() });
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(reply.message, "That range may join through a VPN on every server (case 1).");
    assert_eq!(w.sent_word(ALPHA, "vpnallow")[0].args, ["198.51.100.0/24", "the office"]);
    assert_eq!(vpn_rows(&w, "vpnallow")[0].0.as_deref(), Some("198.51.100.0/24"));
    let reply = w.ask(Ask::Vpn { allow: false, target: "203.0.113.9".into(), note: String::new() });
    assert!(reply.message.contains("That address wasn't allowed through the VPN block on Huragok's list"), "{}", reply.message);
    assert!(!reply.message.contains("203.0.113.9"));
}

#[test]
fn vpn_commands_are_never_typed_in_game_and_faculty_only_until_reviewed() {
    let (mut w, alice) = staffed();
    w.rank(&alice, "Alice", "faculty");
    w.chat(ALPHA, &alice, "!vpnallow 203.0.113.9");
    assert!(w.told_all(ALPHA, &alice).contains("!vpnallow is for Discord, Huragok's window and its terminal"), "{}", w.told_all(ALPHA, &alice));
    assert!(w.sent_word(ALPHA, "vpnallow").is_empty());
    w.chat(ALPHA, &alice, "!help");
    assert!(!w.told_all(ALPHA, &alice).contains("!checkip"), "not offered in game");
    // From Discord, below faculty: refused
    let admin = vergil::Member { rank: vergil::Rank::Admin, ..faculty_member() };
    let reply = w.discord(&admin, "vpnallow", "Bravo");
    assert!(!reply.ok && reply.message.contains("is for faculty and up"), "{}", reply.message);
}

#[test]
fn a_server_connecting_gets_huragoks_allowances_and_its_own_are_taken_in() {
    let (mut w, _) = staffed();
    w.disconnect(BRAVO);
    w.discord(&faculty_member(), "vpnallow", "Bravo");
    assert!(w.consoles[&BRAVO].vpn_allowed.is_empty(), "its console was down");
    // Bravo's own list has one Huragok's doesn't (another tool's)
    let now = w.now();
    w.consoles.get_mut(&BRAVO).unwrap().vpn_allowed.push(serde_json::json!({"target": "203.0.113.7", "allowed_by": "Mod (RCON)", "allowed_at": now}));
    w.connect(BRAVO);
    let targets: Vec<String> = w.consoles[&BRAVO].vpn_allowed.iter().map(|a| a["target"].as_str().unwrap().to_owned()).collect();
    assert!(targets.contains(&id('b')), "Huragok's put on: {targets:?}");
    assert_eq!(w.count("SELECT count(*) FROM vpn_allowed WHERE ip = '203.0.113.7'"), 1, "its own taken in");
    assert!(w.consoles[&ALPHA].vpn_allowed.iter().any(|a| a["target"] == "203.0.113.7"), "and so on every server");
    // One revoked on every server while a server was away comes off it
    w.disconnect(BRAVO);
    w.discord(&faculty_member(), "vpnrevoke", "203.0.113.7");
    w.advance(5);
    w.connect(BRAVO);
    assert!(!w.consoles[&BRAVO].vpn_allowed.iter().any(|a| a["target"] == "203.0.113.7"), "{:?}", w.consoles[&BRAVO].vpn_allowed);
}
