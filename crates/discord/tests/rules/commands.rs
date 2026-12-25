//! The in-game commands as slash commands: who sees them, their names and which are left out, answers private unless
//! the host says, a refusal always private, one answer a server, a name two players have never guessed, what a long
//! answer or a toggle says, and who a list offers as someone types (only who the command could do anything to, saying
//! how they stand). The Python version's test_slash.py and test_who_and_pings.py.

use discord::fake;
use serde_json::Value;

use crate::world::*;

fn registered(w: &World) -> Vec<Value> {
    w.fake.commands.get(fake::GUILD).cloned().unwrap_or_default()
}

fn names(w: &World) -> Vec<String> {
    registered(w).iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect()
}

fn command(w: &World, name: &str) -> Value {
    registered(w).into_iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no /{name}: {:?}", names(w)))
}

/// A slash command typed, and its answer.
fn typed(w: &mut World, user: &str, name: &str, options: &[(&str, &str)]) -> Value {
    let typed = w.fake.slash(user, name, None, options);
    let typed = w.interact(typed);
    w.fake.answer_to(&typed).unwrap_or_else(|| panic!("/{name} wasn't answered: {:?}", w.fake.requests))
}

fn text(answer: &Value) -> String {
    answer["data"]["content"].as_str().unwrap_or_default().to_owned()
}

fn private(answer: &Value) -> bool {
    answer["data"]["flags"].as_u64().unwrap_or(0) & 64 != 0
}

#[test]
fn staff_commands_show_only_to_members_who_can_manage_messages_and_everyones_to_everyone() {
    let w = World::with(&[("commands.enabled", "true")]);
    assert_eq!(command(&w, "mute")["default_member_permissions"], "8192", "Manage Messages");
    assert!(command(&w, "mods").get("default_member_permissions").is_none_or(Value::is_null), "for everyone");
    assert!(command(&w, "status").get("default_member_permissions").is_none_or(Value::is_null), "for everyone");
}

#[test]
fn a_commands_name_here_and_which_are_left_out_are_the_hosts_settings() {
    let mut w = World::with(&[("commands.enabled", "true"), ("commands.names", "{\"whois\": \"lookup\"}"), ("commands.hidden", "[\"passvote\"]")]);
    let names = names(&w);
    assert!(names.contains(&"lookup".to_owned()) && !names.contains(&"whois".to_owned()), "{names:?}");
    assert!(!names.contains(&"passvote".to_owned()), "hidden: never registered");
    for here in ["requests", "bannedwords", "bannednames", "letback", "clearstrikes"] {
        assert!(names.contains(&here.to_owned()), "where the game's own name would mislead: {here} in {names:?}");
    }
    for game in ["rules", "bannames", "pardon", "pardonplayer", "strikes", "help"] {
        assert!(!names.contains(&game.to_owned()), "{game} in {names:?}");
    }
    // The name here runs the game's command
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let looked = typed(&mut w, fake::MOD, "lookup", &[("player", &id('b'))]);
    assert!(text(&looked).contains("Bravo"), "{}", text(&looked));
    w.nothing_refused();
}

#[test]
fn answers_are_private_unless_the_host_makes_a_command_public_and_a_public_one_goes_after_its_minutes() {
    let mut w = World::with(&[("commands.enabled", "true"), ("commands.public", "[\"kick\"]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    for (name, options) in [("whois", vec![("player", id('b'))]), ("players", vec![]), ("mods", vec![])] {
        let options: Vec<(&str, &str)> = options.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let answer = typed(&mut w, fake::MOD, name, &options);
        assert!(private(&answer), "/{name}: {answer}");
    }
    let kicked = w.fake.slash(fake::MOD, "kick", None, &[("player", &id('b')), ("reason", "spam")]);
    let kicked = w.interact(kicked);
    let answer = w.fake.answer_to(&kicked).unwrap();
    assert!(!private(&answer), "public: {answer}");
    assert!(text(&answer).contains("Bravo"), "{}", text(&answer));
    // And it doesn't stay in the channel for ever: answers.public_minutes (10)
    let token = kicked["token"].as_str().unwrap().to_owned();
    let gone = |w: &World| w.fake.requests.iter().any(|(m, p)| m == "DELETE" && p.contains(&token));
    w.jump(9 * 60);
    w.advance(2);
    assert!(!gone(&w));
    w.jump(60);
    w.advance(2);
    assert!(gone(&w), "taken down after 10 minutes");
    w.nothing_refused();
}

#[test]
fn a_refusal_is_private_even_on_a_public_command() {
    let mut w = World::with(&[("commands.enabled", "true"), ("commands.public", "[\"kick\"]")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let answer = typed(&mut w, fake::PLAYER, "kick", &[("player", &id('b'))]);
    assert!(private(&answer), "{answer}");
    assert!(text(&answer).starts_with("/kick is for moderators and up"), "named as typed here: {}", text(&answer));
    assert!(!w.sent.iter().any(|(_, line)| line.starts_with("ban ") || line.starts_with("kick ")), "{:?}", w.sent);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
}

#[test]
fn a_list_is_shown_whole_a_line_each_not_cut_short_as_game_chat_is() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    for number in 1..=14u32 {
        let player = format!("{number:064x}");
        w.join(ALPHA, number, &format!("Player{number}"), &player);
    }
    let answer = typed(&mut w, fake::MOD, "players", &[("server", "Alpha")]);
    let shown = text(&answer);
    assert!(shown.contains("Player14") && shown.contains("Player1"), "{shown}");
    assert!(!shown.contains("more:"), "{shown}");
    assert!(shown.contains('\n'), "{shown}");
}

#[test]
fn a_voice_toggle_from_discord_says_what_it_did() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    let answer = typed(&mut w, fake::ADMIN, "toggleglobal", &[("server", "Alpha"), ("words", "off"), ("time", "10m")]);
    let shown = text(&answer);
    // What Vergil said, never a bare "Done." (this world has no dedicated.toml to write, so Vergil says it couldn't;
    // the toggle's own words are Vergil's tests)
    assert!(!shown.contains("Done.") && shown.contains("Couldn't") && shown.contains("dedicated.toml"), "{shown}");
}

#[test]
fn with_no_server_named_a_look_is_one_answer_a_server_and_a_change_is_never_guessed() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 3, "Alice", &id('a'));
    w.join(BRAVO, 4, "Bravo", &id('b'));
    let shown = text(&typed(&mut w, fake::MOD, "players", &[]));
    assert!(shown.contains("Alpha") && shown.contains("Bravo") && shown.contains("Alice"), "{shown}");
    let shown = text(&typed(&mut w, fake::MOD, "players", &[("server", "Alpha")]));
    assert!(shown.contains("Alice") && !shown.contains("Bravo"), "{shown}");
    let before = w.sent.len();
    let shown = text(&typed(&mut w, fake::ADMIN, "passvote", &[]));
    assert!(shown.starts_with("Which server?") && shown.contains("Alpha, Bravo"), "{shown}");
    let shown = text(&typed(&mut w, fake::ADMIN, "passvote", &[("server", "Nowhere")]));
    assert!(shown.contains("There's no server called Nowhere"), "{shown}");
    assert!(w.sent[before..].iter().all(|(_, line)| !line.contains("vote")), "{:?}", &w.sent[before..]);
    // Discord asks for a server before it sends one of these
    let passvote = command(&w, "passvote");
    assert_eq!(passvote["options"][0]["name"], "server");
    assert_eq!(passvote["options"][0]["required"], true);
}

#[test]
fn a_name_on_two_servers_isnt_guessed_and_one_picked_from_the_list_goes_where_they_are() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 3, "Bob", &id('a'));
    w.join(BRAVO, 4, "Bob", &id('b'));
    let shown = text(&typed(&mut w, fake::MOD, "kick", &[("player", "Bob")]));
    assert!(shown.contains("could be 2 players") && shown.contains("Alpha") && shown.contains("Bravo"), "{shown}");
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0, "nobody kicked");
    // Picked from the list as they type: a stand-in for the one meant
    let offered = w.fake.typing(fake::MOD, "kick", "player", "Bob");
    let offered = w.interact(offered);
    let choices = w.fake.answer_to(&offered).unwrap()["data"]["choices"].as_array().cloned().unwrap_or_default();
    let bravos = choices.iter().find(|c| c["name"].as_str().unwrap_or_default().contains("bbbbbbbb") || c["name"].as_str().unwrap_or_default().contains("Bravo")).unwrap_or_else(|| panic!("{choices:?}"));
    let value = bravos["value"].as_str().unwrap().to_owned();
    assert!(!value.contains(&id('b')), "never a player ID in a choice");
    typed(&mut w, fake::MOD, "kick", &[("player", &value)]);
    let kicked: String = w.db.conn().query_row("SELECT p.player_id FROM actions a JOIN players p ON p.id = a.player WHERE a.kind IN ('kick', 'ban')", [], |r| r.get(0)).unwrap();
    assert_eq!(kicked, id('b'));
}

#[test]
fn a_name_banned_from_the_list_is_the_players_name_never_their_id() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 3, "Alice", &id('a'));
    let answer = typed(&mut w, fake::ADMIN, "banname", &[("player", &id('a'))]);
    let names: Vec<String> = w.db.conn().prepare("SELECT name FROM banned_names").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(names, ["Alice"], "{}", text(&answer));
}

// ---- who a list offers as someone types ------------------------------------------------------------------------------

/// Alice and Bravo have been here and gone, and Charlie's on.
fn seen() -> World {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 2, "Alice", &id('a'));
    w.join(ALPHA, 3, "Bravo", &id('b'));
    w.leave(ALPHA, 2);
    w.leave(ALPHA, 3);
    w.join(ALPHA, 4, "Charlie", &id('c'));
    w
}

/// What's offered as a member of staff types into a command's player box: each choice's name.
fn offered(w: &mut World, command: &str, typed: &str) -> Vec<String> {
    let asked = w.fake.typing(fake::MOD, command, "player", typed);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    answer["data"]["choices"].as_array().cloned().unwrap_or_default().iter().map(|c| c["name"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The names in what's offered: each choice's tag starts with it.
fn names_offered(w: &mut World, command: &str, typed: &str) -> Vec<String> {
    offered(w, command, typed).iter().map(|c| c.split(' ').next().unwrap_or_default().to_owned()).collect()
}

#[test]
fn a_lift_only_offers_who_it_could_lift_and_says_how_they_stand() {
    let mut w = seen();
    for lift in ["unban", "letback", "unmute"] {
        assert!(names_offered(&mut w, lift, "").is_empty(), "{lift}: nobody to lift yet");
    }
    typed(&mut w, fake::ADMIN, "ban", &[("player", &id('a')), ("reason", "cheating")]);
    typed(&mut w, fake::MOD, "kick", &[("player", &id('b')), ("time", "1h"), ("reason", "spam")]);
    typed(&mut w, fake::MOD, "mute", &[("player", &id('c')), ("time", "1h")]);
    assert_eq!(names_offered(&mut w, "unban", ""), ["Alice"]);
    assert_eq!(names_offered(&mut w, "letback", ""), ["Bravo"], "/pardon's name here: it lets back from a kick (D16)");
    assert_eq!(names_offered(&mut w, "unmute", ""), ["Charlie"]);
    assert!(offered(&mut w, "unban", "")[0].ends_with(" · banned"), "{:?}", offered(&mut w, "unban", ""));
    assert!(offered(&mut w, "letback", "")[0].contains(" · kicked"), "{:?}", offered(&mut w, "letback", ""));
    assert!(offered(&mut w, "unmute", "")[0].contains(" · muted"), "{:?}", offered(&mut w, "unmute", ""));
    assert_eq!(names_offered(&mut w, "unban", "lic"), ["Alice"]);
    assert!(names_offered(&mut w, "unban", "bra").is_empty());
    w.nothing_refused();
}

#[test]
fn acting_on_someone_leaves_out_who_it_already_stands_for_and_says_how_they_stand() {
    let mut w = seen();
    assert_eq!(names_offered(&mut w, "ban", ""), ["Charlie"], "who's on, before anything's typed");
    assert_eq!(names_offered(&mut w, "ban", "li"), ["Charlie", "Alice"], "who's on first, then who's been here");
    typed(&mut w, fake::ADMIN, "ban", &[("player", &id('a')), ("reason", "x")]);
    assert_eq!(names_offered(&mut w, "ban", "li"), ["Charlie"], "banned already");
    typed(&mut w, fake::MOD, "mute", &[("player", &id('c')), ("time", "1h")]);
    // Mutes stack (decided 3 December 2026): a muted player is offered for another, saying they're muted
    assert_eq!(names_offered(&mut w, "mute", "li"), ["Charlie", "Alice"], "Alice is banned: a mute's still there to give");
    assert!(offered(&mut w, "mute", "li")[0].contains("muted"), "{:?}", offered(&mut w, "mute", "li"));
    let kicks = offered(&mut w, "kick", "li");
    assert!(kicks[0].starts_with("Charlie") && kicks[0].contains("muted") && kicks[0].contains("Alpha"), "still offered, and it says so: {kicks:?}");
}

#[test]
fn votes_and_ranks_offer_who_they_could_change_too() {
    let mut w = seen();
    assert!(names_offered(&mut w, "allowvote", "").is_empty());
    typed(&mut w, fake::MOD, "novote", &[("player", &id('b')), ("time", "1h")]);
    assert_eq!(names_offered(&mut w, "allowvote", ""), ["Bravo"]);
    assert!(offered(&mut w, "allowvote", "")[0].contains("no votes"));
    assert!(!names_offered(&mut w, "novote", "bra").contains(&"Bravo".to_owned()));
    assert!(names_offered(&mut w, "demote", "").is_empty());
    let promoted = typed(&mut w, fake::ADMIN, "promote", &[("player", &id('a'))]);
    assert_eq!(names_offered(&mut w, "demote", ""), ["Alice"], "{}", text(&promoted));
    assert!(offered(&mut w, "demote", "")[0].ends_with(" · member"), "{:?}", offered(&mut w, "demote", ""));
}

#[test]
fn a_whole_id_is_always_answered_in_the_list_saying_how_they_stand_and_lifts() {
    let mut w = seen();
    let mine = offered(&mut w, "unban", &id('a'));
    assert!(mine[0].starts_with("Alice") && !mine[0].contains("banned"), "not banned, but who they mean: {mine:?}");
    typed(&mut w, fake::ADMIN, "ban", &[("player", &id('a')), ("reason", "x")]);
    let mine = offered(&mut w, "unban", &id('a'));
    assert!(mine[0].starts_with("Alice") && mine[0].contains("banned"), "{mine:?}");
    typed(&mut w, fake::ADMIN, "unban", &[("player", &id('a'))]);
    assert!(names_offered(&mut w, "unban", "").is_empty(), "lifted");
    assert_eq!(offered(&mut w, "whois", &id('9')), ["That player ID 99999999"]);
    w.nothing_refused();
}

#[test]
fn a_long_answer_is_a_file_with_no_address_in_it() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    for n in 0..20 {
        w.chat(ALPHA, &id('b'), &format!("line {n}: seen from 203.0.113.9:11774 then, and on and on to fill a long answer up {}", "x".repeat(60)));
    }
    let asked = w.fake.slash(fake::MOD, "said", None, &[("player", &id('b')), ("lines", "20")]);
    let asked = w.interact(asked);
    assert_eq!(w.fake.answer_text(&asked), "It's long, so here's a file.");
    let answer = w.fake.answer_to(&asked).unwrap();
    assert!(private(&answer), "as private as the answer would have been");
    assert!(w.fake.uploads.iter().any(|(_, _, name, size)| name == "answer.txt" && *size > 1900), "{:?}", w.fake.uploads);
    w.nothing_refused();
}

#[test]
fn the_staff_commands_come_as_slash_commands_at_the_hosts_ranks() {
    // The rank review (3 December 2026): `!team`, `!shuffle`, `!balance` moderators'; `!team`'s team a pick of the
    // eight; `/balance` (C2, E7) on the one server picked
    let mut w = World::with(&[("commands.enabled", "true")]);
    let names = names(&w);
    for name in ["shuffle", "team", "savegame", "cancelrestart", "sayall", "source", "balance", "vpnallow", "vpnrevoke", "checkip", "clearfindings"] {
        assert!(names.contains(&name.to_owned()), "/{name} in {names:?}");
    }
    assert_eq!(command(&w, "balance")["default_member_permissions"], "8192", "staff's");
    assert_eq!(command(&w, "balance")["options"][0]["name"], "server", "on the one server picked");
    let description = command(&w, "balance")["description"].as_str().unwrap_or("").to_owned();
    assert!(description.contains("(not Reclaimer's own balance by skill)"), "the name clash said within Discord's 100 characters: {description}");
    assert_eq!(command(&w, "clearfindings")["default_member_permissions"], "8192", "staff's (E6, C7)");
    assert_eq!(command(&w, "shuffle")["default_member_permissions"], "8192", "staff's");
    assert!(command(&w, "source").get("default_member_permissions").is_none_or(Value::is_null), "everyone's");
    let team = command(&w, "team");
    let options = team["options"].as_array().unwrap();
    assert_eq!(options.iter().map(|o| o["name"].as_str().unwrap()).collect::<Vec<_>>(), ["player", "team"]);
    assert_eq!(options[1]["choices"].as_array().map(Vec::len), Some(8));
    assert_eq!(command(&w, "shuffle")["options"][0]["name"], "server", "on the one server picked");
    // A player is refused; staff move a player, and it's on the ledger with their Discord ID
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let refused = typed(&mut w, fake::PLAYER, "team", &[("player", &id('b')), ("team", "blue")]);
    assert!(text(&refused).contains("for moderators and up"), "{}", text(&refused));
    let moved = typed(&mut w, fake::OWNER, "team", &[("player", &id('b')), ("team", "blue")]);
    assert!(text(&moved).contains("to Blue team"), "{}", text(&moved));
    assert!(w.sent.iter().any(|(s, l)| *s == ALPHA && *l == format!("team {} blue", id('b'))), "{:?}", w.sent);
    let by: Option<String> = w.db.conn().query_row("SELECT by_member FROM actions WHERE kind = 'team'", [], |r| r.get(0)).unwrap();
    assert_eq!(by.as_deref(), Some(fake::OWNER));
    let shuffled = typed(&mut w, fake::OWNER, "shuffle", &[("server", "Alpha")]);
    assert!(text(&shuffled).contains("Shuffling the teams on Alpha"), "{}", text(&shuffled));
    // Balance once on Alpha: its players haven't been read with their teams, so there's nothing to even yet
    let balanced = typed(&mut w, fake::OWNER, "balance", &[("server", "Alpha")]);
    assert!(text(&balanced).contains("Alpha has no teams to even now"), "{}", text(&balanced));
    let refused = typed(&mut w, fake::PLAYER, "balance", &[("server", "Alpha")]);
    assert!(text(&refused).contains("for moderators and up"), "{}", text(&refused));
    let source = typed(&mut w, fake::PLAYER, "source", &[]);
    assert!(text(&source).contains(&format!("Its source: {} (licence AGPL-3.0-or-later).", lore::credits::SOURCE)), "{}", text(&source));
    // The bot's help and about text (P45, P46): the credits follow, their links whole (E10)
    let said = text(&source);
    for words in [
        "Huragok by the Huragok contributors.",
        "ONI RCON by Arche Labs (viik), https://github.com/viik2k/oni-rcon, including features first built by ibigs, LLC (RifleJock), https://github.com/ibigsnet/oni-rcon.",
        "it contains none of their code.",
        "rcburke92",
        "Halo 3: ODST © Microsoft Corporation.",
        "The rules: https://www.xbox.com/en-US/developers/rules",
    ] {
        assert!(said.contains(words), "{words} in {said}");
    }
    w.nothing_refused();
}

#[test]
fn a_vpn_allowance_from_discord_is_faculty_only_private_and_posted_nowhere() {
    // P12, C5: staff, its own rank (faculty until reviewed); an allowance says a player uses a VPN, an address is private
    let mut w = World::with(&[("commands.enabled", "true"), ("feed.moderation.enabled", "true")]);
    discord::serverfeed::set_feed(w.db.conn(), ALPHA, fake::FEED, &["all"]).unwrap();
    assert_eq!(command(&w, "vpnallow")["default_member_permissions"], "8192", "staff's");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let refused = typed(&mut w, fake::MOD, "vpnallow", &[("player", &id('b'))]);
    assert!(text(&refused).contains("for faculty and up"), "{}", text(&refused));
    let allowed = typed(&mut w, fake::OWNER, "vpnallow", &[("player", "203.0.113.9"), ("reason", "a regular")]);
    assert!(private(&allowed));
    assert_eq!(text(&allowed), "That address may join through a VPN on every server (case 1).");
    assert!(w.sent.iter().any(|(s, l)| *s == ALPHA && l == "vpnallow 203.0.113.9 a regular"), "{:?}", w.sent);
    typed(&mut w, fake::OWNER, "vpnallow", &[("player", &id('b'))]);
    w.advance(8);
    let posted = [fake::FEED, fake::LOGS, fake::STAFF, fake::PUBLIC].iter().flat_map(|c| w.posts(c)).collect::<Vec<_>>().join("\n");
    assert!(!posted.contains("VPN") && !posted.contains("203.0.113.9"), "{posted}");
    w.nothing_refused();
}

#[test]
fn checking_an_address_from_discord_answers_privately_later_and_never_says_the_address() {
    // P13, C6: staff, its own rank (faculty until reviewed); every server asked first, so "thinking…" goes at once
    let mut w = World::with(&[("commands.enabled", "true"), ("commands.public", "[\"checkip\"]")]);
    let options = command(&w, "checkip")["options"].clone();
    assert_eq!(options[0]["name"], "address");
    assert_eq!(options[0]["required"], true);
    let refused = w.fake.slash(fake::MOD, "checkip", None, &[("address", "8.8.8.8")]);
    let refused = w.interact(refused);
    assert_eq!(w.fake.answer_to(&refused).unwrap()["type"], 5, "thinking…");
    w.advance(2);
    assert!(w.fake.original_of(&refused).unwrap()["content"].as_str().unwrap().contains("for faculty and up"));
    let mut listed = vergil::vpn::Checked::read(
        "Alpha",
        &serde_json::json!({"address": "8.8.8.8", "allowed": false, "list": "https://example.org/vpn/ipv4.txt", "listed": true, "local": false, "refused": true}),
        &serde_json::json!({"block_vpn": true, "fail_closed": false, "lists": {"ranges": 3}}),
    );
    listed.server = "Alpha".into();
    w.checked = vec![listed];
    let asked = w.fake.slash(fake::OWNER, "checkip", None, &[("address", "8.8.8.8")]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert!(private(&answer), "private, whatever commands.public says");
    w.advance(2);
    let said = w.fake.original_of(&asked).unwrap()["content"].as_str().unwrap().to_owned();
    assert_eq!(said, "That address is on the VPN list (example.org/vpn/ipv4.txt): refused (on Alpha).");
    w.advance(5);
    let posted = [fake::FEED, fake::LOGS, fake::STAFF, fake::PUBLIC].iter().flat_map(|c| w.posts(c)).collect::<Vec<_>>().join("\n");
    assert!(!posted.contains("8.8.8.8"), "{posted}");
    w.nothing_refused();
}

#[test]
fn the_bots_commands_typed_in_game_have_the_ranks_of_the_hosts_table() {
    // design/commands.md's rank review: the code's defaults are the review's table, row for row (the design notes stay in
    // the local repository: a published tree has none, and passes empty)
    let Ok(table) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/commands.md")) else { return };
    let rows = vergil::command::ranks_in_table(&table, "The Discord bot's commands typed in game (read `command_ranks` too, offered while the bot runs)");
    assert_eq!(rows.len(), discord::bot::BOT_COMMANDS.len(), "{rows:?}");
    for (written, default) in rows {
        let name = written.trim_start_matches('!');
        let command = discord::bot::BOT_COMMANDS.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("the table has {written}, the bot doesn't"));
        assert_eq!(vergil::Rank::parse(&default), Some(command.rank), "{written}");
    }
}

#[test]
fn mute_is_one_plain_command_in_game_and_discords_mute_form_picks_its_kind_and_shadowmute_is_the_one_shadow() {
    // Decided 3 December 2026: `!mute <name> <time> <why>`, and `!shadowmute` its own command; a form's pick of what
    // it silences isn't a typed argument, so `/mute` and `/shadowmute` keep it. A shadow mute is `/shadowmute` alone,
    // as in game: one way per action (decided 4 December 2026, which dropped `/mute`'s shadow pick)
    let mut w = World::with(&[("commands.enabled", "true")]);
    let mute = command(&w, "mute");
    let options: Vec<&str> = mute["options"].as_array().unwrap().iter().map(|o| o["name"].as_str().unwrap()).collect();
    assert_eq!(options, ["player", "silence", "time", "reason"], "no shadow pick");
    let shadowmute = command(&w, "shadowmute");
    let options: Vec<&str> = shadowmute["options"].as_array().unwrap().iter().map(|o| o["name"].as_str().unwrap()).collect();
    assert_eq!(options, ["player", "silence", "time", "reason"]);
    assert_eq!(shadowmute["default_member_permissions"], "8192", "staff's");
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let shadowed = typed(&mut w, fake::MOD, "shadowmute", &[("player", &id('b')), ("silence", "voice"), ("time", "30m")]);
    assert!(text(&shadowed).contains("shadow-muted (voice)"), "{}", text(&shadowed));
    assert!(w.sent.iter().any(|(s, l)| *s == ALPHA && l.starts_with(&format!("mute {} voice 1800s", id('b'))) && l.ends_with("shadow")), "{:?}", w.sent);
    // /mute is a told mute, whatever is picked (stacked on the shadow one, which a told one makes told: as built)
    let muted = typed(&mut w, fake::MOD, "mute", &[("player", &id('b')), ("silence", "voice"), ("time", "30m")]);
    assert!(text(&muted).contains("is voice-muted") && !text(&muted).contains("shadow"), "a told mute: {}", text(&muted));
    let kept: Vec<(String, i64)> = w.db.conn().prepare("SELECT kind, shadow FROM mutes ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
    assert_eq!(kept, [("voice".to_owned(), 1), ("voice".to_owned(), 0)], "a shadow mute from /shadowmute, a told one from /mute");
    // /shadowmute keeps its own rank: given to admins, a moderator's is refused
    vergil::Book::new(w.db.conn()).set_command_rank("shadowmute", Some(vergil::rank::Needs::Rank(vergil::Rank::Admin))).unwrap();
    let refused = typed(&mut w, fake::MOD, "shadowmute", &[("player", &id('b'))]);
    assert!(text(&refused).contains("!shadowmute is for admins and up") || text(&refused).contains("/shadowmute is for admins and up"), "{}", text(&refused));
    // A probationary moderator's text mute is a request that keeps its kind for whoever confirms it
    let asked = typed(&mut w, fake::PROBATION, "mute", &[("player", &id('b')), ("silence", "text"), ("time", "10m")]);
    assert!(text(&asked).contains("(text only)"), "{}", text(&asked));
    let confirmed = typed(&mut w, fake::MOD, "confirm", &[("number", "1")]);
    assert!(text(&confirmed).contains("text-muted"), "{}", text(&confirmed));
    let kinds: Vec<String> = w.db.conn().prepare("SELECT kind FROM mutes ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(kinds, ["voice", "voice", "text"]);
    w.nothing_refused();
}

#[test]
fn a_time_box_is_read_as_a_time_or_refused_never_taken_for_the_reasons_start() {
    // The audit of 7 December 2026, A1: the box was passed as typed, so "2 days" was a "2" that isn't a time, the
    // start of the reason: banned for good. It's read as a ticket card's forms read a time (2d), or refused
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let refused = typed(&mut w, fake::ADMIN, "ban", &[("player", &id('b')), ("time", "a while"), ("reason", "griefing")]);
    assert!(text(&refused).contains("'a while' isn't a time") && text(&refused).contains("Nothing was done"), "{}", text(&refused));
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
    let banned = typed(&mut w, fake::ADMIN, "ban", &[("player", &id('b')), ("time", "2 days"), ("reason", "griefing")]);
    assert!(text(&banned).contains("for 2 days"), "{}", text(&banned));
    let duration: Option<i64> = w.db.conn().query_row("SELECT duration FROM actions WHERE kind = 'ban'", [], |r| r.get(0)).unwrap();
    assert_eq!(duration, Some(2 * 86_400), "two days, not for good");
    // A word the usage offers where the time goes is still taken: /restartserver's gameover
    let restart = typed(&mut w, fake::ADMIN, "restartserver", &[("server", "Alpha"), ("time", "gameover")]);
    assert!(text(&restart).contains("once this game ends"), "{}", text(&restart));
}
