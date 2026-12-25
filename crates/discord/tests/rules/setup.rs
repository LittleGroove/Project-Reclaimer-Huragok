//! Claiming the bot, the setup panels (D3: kept, editing the rows the GUI edits), `/huragok check` and `test`,
//! `/case`, the choices offered as someone types.

use discord::fake::{self, Fake};
use discord::Cx;
use serde_json::Value;

use crate::world::*;

#[test]
fn claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person() {
    let mut w = World::with(&[("ranks.faculty", "[]"), ("guild", "\"\"")]);
    let code = {
        let clock = w.clock();
        w.bot.new_claim_code(&Cx { db: w.db.conn(), clock })
    };
    for _ in 0..5 {
        let wrong = w.fake.slash(fake::PLAYER, "huragok", Some("claim"), &[("code", "AAAA-AAAA")]);
        w.interact(wrong);
    }
    let theirs_ran_out = w.fake.slash(fake::PLAYER, "huragok", Some("claim"), &[("code", &code)]);
    let theirs_ran_out = w.interact(theirs_ran_out);
    assert!(w.fake.answer_text(&theirs_ran_out).contains("too many wrong codes"), "counted before comparing: guessing runs out");
    let claimed = w.fake.slash(fake::OWNER, "huragok", Some("claim"), &[("code", &code.to_lowercase())]);
    let claimed = w.interact(claimed);
    assert!(w.fake.answer_text(&claimed).contains("Claimed"), "{}", w.fake.answer_text(&claimed));
    w.advance(3);
    assert_eq!(w.bot.settings().list("ranks.faculty"), vec![fake::OWNER.to_owned()]);
    assert_eq!(w.bot.settings().guild(), fake::GUILD);
    let again = w.fake.slash(fake::OWNER, "huragok", Some("claim"), &[("code", &code)]);
    let again = w.interact(again);
    assert!(w.fake.answer_text(&again).contains("no claim code waiting"), "it works once");
    assert!(!w.logs.iter().any(|l| l.contains(&code)), "a code is never said");
}

#[test]
fn until_a_discord_is_picked_the_commands_are_wherever_the_bot_is_and_once_one_is_they_leave_the_rest() {
    let mut w = World::with(&[("ranks.faculty", "[]"), ("guild", "\"\"")]);
    w.advance(2);
    assert!(!w.online(), "no Discord picked yet");
    let there = |w: &World| w.fake.commands.get(fake::GUILD).is_some_and(|c| c.iter().any(|c| c["name"] == "huragok"));
    assert!(there(&w), "/huragok claim is there to type, in the Discord it's in");
    // It was registered in another Discord once (the bot was in two)
    discord::store::set_post(w.db.conn(), "commands:9999", None, Some("digest"), 0).unwrap();
    let code = {
        let clock = w.clock();
        w.bot.new_claim_code(&Cx { db: w.db.conn(), clock })
    };
    let claimed = w.fake.slash(fake::OWNER, "huragok", Some("claim"), &[("code", &code)]);
    w.interact(claimed);
    w.advance(5);
    assert!(w.online());
    assert!(there(&w));
    let taken_out = w.fake.requests.iter().any(|(method, path)| method == "PUT" && path == &format!("applications/{}/guilds/9999/commands", fake::APPLICATION));
    assert!(taken_out, "the bot moved on: it leaves none behind");
    assert!(discord::store::post(w.db.conn(), "commands:9999").unwrap().is_none());
}

#[test]
fn the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may() {
    let mut w = World::new();
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    let opened = w.interact(opened);
    let home = w.fake.answer_to(&opened).unwrap();
    assert!(home["data"]["embeds"][0]["title"].as_str().unwrap().contains("Huragok"));
    let refused = w.fake.slash(fake::ADMIN, "huragok", Some("setup"), &[]);
    let refused = w.interact(refused);
    assert!(w.fake.answer_text(&refused).contains("for faculty"));
    // A switch, pressed on the panel
    let switched = w.fake.press_answer(fake::OWNER, "huragok:s:features:toggle:feed.alerts.enabled", &[]);
    let switched = w.interact(switched);
    assert_eq!(w.fake.answer_to(&switched).unwrap()["type"], 7, "the panel redrawn in place");
    let stored: String = w.db.conn().query_row("SELECT value FROM settings WHERE scope = 'discord' AND key = 'feed.alerts.enabled'", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, "true");
    assert!(w.bot.settings().feed_on("alerts"), "in force at once");
    // A channel picked with Discord's own picker
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:channels:set:channels.alerts", &[fake::STAFF]);
    w.interact(picked);
    assert_eq!(w.bot.settings().text("channels.alerts"), fake::STAFF);
    // A server's feed channel
    let feed = w.fake.press_answer(fake::OWNER, &format!("huragok:s:feeds:feed:{ALPHA}"), &[fake::FEED]);
    w.interact(feed);
    assert_eq!(w.count("SELECT COUNT(*) FROM server_feeds WHERE server = 1 AND channel = '4005'"), 1);
    // A message kind's ping
    let ping = w.fake.press_answer(fake::OWNER, "huragok:s:kind=alerts-crashed:ping", &[fake::ADMIN_ROLE]);
    w.interact(ping);
    assert_eq!(w.bot.settings().kind("alerts-crashed").ping, vec![fake::ADMIN_ROLE.to_owned()]);
    let not_faculty = w.fake.press_answer(fake::ADMIN, "huragok:s:features:toggle:feed.alerts.enabled", &[]);
    let not_faculty = w.interact(not_faculty);
    assert!(w.fake.answer_text(&not_faculty).contains("for faculty"));
    assert!(w.bot.settings().feed_on("alerts"), "unchanged");
    w.nothing_refused();
}

#[test]
fn making_someone_faculty_on_the_panel_asks_an_extra_confirm_and_only_a_yes_gives_it() {
    // D24: faculty, the most powerful rank anyone but the host can give, asks first, saying why
    let mut w = World::new();
    let faculty = |w: &World| w.bot.settings().list("ranks.faculty");
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:faculty:set:ranks.faculty", &[fake::OWNER, fake::ADMIN]);
    let picked = w.interact(picked);
    let asked = w.fake.answer_to(&picked).unwrap();
    let text = asked["data"]["embeds"][0]["description"].as_str().unwrap_or("").to_owned();
    assert!(text.contains("Make <@3002> faculty?") && text.contains("the most powerful rank anyone but the host can give"), "{asked}");
    assert!(!text.contains("  "), "no run of spaces from a broken line continuation: {text}");
    assert_eq!(asked["data"]["components"][0]["components"][0]["custom_id"], "huragok:s:faculty:sure");
    assert_eq!(faculty(&w), [fake::OWNER], "nothing changes until the yes");
    // No: nothing given, and a yes pressed after it finds nothing waiting
    let no = w.fake.press_answer(fake::OWNER, "huragok:s:faculty", &[]);
    w.interact(no);
    let late = w.fake.press_answer(fake::OWNER, "huragok:s:faculty:sure", &[]);
    let late = w.interact(late);
    assert!(w.fake.answer_text(&late).contains("pick them again"), "{}", w.fake.answer_text(&late));
    assert_eq!(faculty(&w), [fake::OWNER]);
    // Not faculty: refused at the yes too
    let picked = w.fake.press_answer(fake::OWNER, "huragok:s:faculty:set:ranks.faculty", &[fake::OWNER, fake::ADMIN]);
    w.interact(picked);
    let theirs = w.fake.press_answer(fake::ADMIN, "huragok:s:faculty:sure", &[]);
    let theirs = w.interact(theirs);
    assert!(w.fake.answer_text(&theirs).contains("for faculty"));
    assert_eq!(faculty(&w), [fake::OWNER]);
    // Yes: given, said in the audit feed as every change is
    let yes = w.fake.press_answer(fake::OWNER, "huragok:s:faculty:sure", &[]);
    let yes = w.interact(yes);
    assert_eq!(w.fake.answer_to(&yes).unwrap()["type"], 7, "the panel drawn again in place");
    assert_eq!(faculty(&w), [fake::OWNER, fake::ADMIN]);
    // Taking someone off faculty asks nothing more
    let fewer = w.fake.press_answer(fake::OWNER, "huragok:s:faculty:set:ranks.faculty", &[fake::OWNER]);
    w.interact(fewer);
    assert_eq!(faculty(&w), [fake::OWNER]);
    w.nothing_refused();
}

#[test]
fn the_host_is_known_by_their_link_above_faculty_and_nothing_in_discord_gives_it() {
    let mut w = World::with(&[("commands.enabled", "true"), ("ranks.scoped", r#"[{"role": "5001", "rank": "host"}]"#)]);
    w.join(ALPHA, 4, "Hostess", &id('e'));
    w.rank(&id('e'), "Hostess", "host");
    // Faculty of the bot can't act on the host (D24: the host sits above faculty in every comparison)
    let kicked = w.fake.slash(fake::OWNER, "kick", None, &[("player", &id('e')), ("reason", "testing")]);
    let kicked = w.interact(kicked);
    assert!(w.fake.answer_text(&kicked).contains("is the host; you can't do that to them."), "{}", w.fake.answer_text(&kicked));
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0);
    // A role scoped as "host" gives nothing: the admin role's holder is no more than an admin
    let setup = w.fake.slash(fake::ADMIN, "huragok", Some("setup"), &[]);
    let setup = w.interact(setup);
    assert!(w.fake.answer_text(&setup).contains("for faculty"), "{}", w.fake.answer_text(&setup));
    // The member linked to the host's player is the host here too: above faculty
    let key = discord::store::player_key(w.db.conn(), &id('e'), "Hostess", 0).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, ?2, 0)", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    let setup = w.fake.slash(fake::PLAYER, "huragok", Some("setup"), &[]);
    let setup = w.interact(setup);
    assert!(w.fake.answer_to(&setup).unwrap()["data"]["embeds"][0]["title"].as_str().unwrap_or("").contains("Huragok"), "the panels are theirs");
    assert_eq!(vergil::Book::new(w.db.conn()).rank_by_id(&id('e')).unwrap(), vergil::Rank::Host, "nothing changed in Huragok");
    w.nothing_refused();
}

#[test]
fn a_panel_from_before_a_restart_still_works() {
    let mut w = World::new();
    w.bot = discord::Bot::new();
    let clock = w.clock();
    w.bot.boot(&Cx { db: w.db.conn(), clock });
    w.settle();
    let pressed = w.fake.press_answer(fake::OWNER, "huragok:s:ranks", &[]);
    let pressed = w.interact(pressed);
    assert_eq!(w.fake.answer_to(&pressed).unwrap()["type"], 7, "stateless: drawn from what's stored");
}

#[test]
fn check_says_what_each_thing_still_needs() {
    let mut w = World::new();
    w.fake.make_public(fake::LOGS);
    w.fake.take_permission(1 << 36);
    w.dispatch("GUILD_CREATE", w.fake.guild_create());
    w.set("contact.enabled", "true");
    let checked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
    let checked = w.interact(checked);
    let text = w.fake.answer_text(&checked);
    assert!(text.contains("logs") && text.contains("can be read by everyone"), "{text}");
    assert!(text.contains("Create Private Threads"), "{text}");
    assert!(text.contains("Logins today"), "{text}");
}

#[test]
fn test_posts_one_from_each_part_and_takes_them_down() {
    let mut w = World::new();
    let tested = w.fake.slash(fake::OWNER, "huragok", Some("test"), &[]);
    w.interact(tested);
    w.advance(3);
    let authors: Vec<String> = w.fake.in_channel(fake::STAFF).iter().map(|p| p.body["embeds"][0]["author"]["name"].as_str().unwrap_or("").to_owned()).collect();
    assert_eq!(authors, ["[^_^] Superintendent", "[o_o] Vergil", "[-_-] Huragok"]);
    w.jump(11 * 60);
    w.advance(61);
    assert!(w.fake.in_channel(fake::STAFF).is_empty(), "taken down after answers.tests_minutes");
    w.nothing_refused();
}

#[test]
fn case_shows_one_case_and_choices_carry_stand_ins_never_player_ids() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.request(&cx, vergil::Ask::Act { verb: "mute".into(), player: id('b'), time: Some("1h".into()), reason: "spam".into(), how: Default::default() }, "Alice");
    w.settle_vergil();
    let case = w.fake.slash(fake::MOD, "case", None, &[("number", "1")]);
    let case = w.interact(case);
    let text = w.fake.answer_text(&case);
    assert!(text.contains("Case 1") && text.contains("mute") && text.contains("spam"), "{text}");
    let typed = w.fake.typing(fake::MOD, "kick", "player", "Bra");
    let typed = w.interact(typed);
    let answer = w.fake.answer_to(&typed).unwrap();
    let choices = answer["data"]["choices"].as_array().cloned().unwrap_or_default();
    assert!(!choices.is_empty());
    for choice in &choices {
        assert!(!choice["value"].as_str().unwrap().contains(&id('b')), "never a player ID: {choice}");
    }
    // The stand-in picked means them
    let value = choices[0]["value"].as_str().unwrap().to_owned();
    let kicked = w.fake.slash(fake::MOD, "kick", None, &[("player", &value), ("reason", "2h is not a time here")]);
    let kicked = w.interact(kicked);
    let _ = Fake::text_of;
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'kick' AND by_member = '3001'"), 1, "{}", w.fake.answer_text(&kicked));
    let reason: String = w.db.conn().query_row("SELECT reason FROM actions WHERE kind = 'kick'", [], |r| r.get(0)).unwrap();
    assert!(reason.contains("2h is not a time here"), "{reason}");
    let _: Option<Value> = None;
    w.nothing_refused();
}

#[test]
fn the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may() {
    let mut w = World::with(&[("commands.enabled", "true"), ("feed.audit.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let seen = w.fake.slash(fake::MOD, "server", None, &[("server", "Alpha")]);
    let seen = w.interact(seen);
    let seen = w.fake.answer_to(&seen).unwrap();
    let labels: Vec<String> = seen["data"]["components"][0]["components"].as_array().unwrap().iter().map(|b| b["label"].as_str().unwrap().to_owned()).collect();
    assert_eq!(labels, ["Check for updates", "Refresh"], "a moderator sees how it is (to tell players, or who to wake), with no power buttons");
    let card = w.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    let card = w.interact(card);
    let answer = w.fake.answer_to(&card).unwrap();
    assert_eq!(answer["data"]["flags"], 64, "private");
    let labels: Vec<String> = answer["data"]["components"][0]["components"].as_array().unwrap().iter().map(|b| b["label"].as_str().unwrap().to_owned()).collect();
    assert_eq!(labels, ["Stop", "Restart", "Check for updates", "Refresh"], "what can be done now: it's up");
    let pressed = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart"), &[]);
    let pressed = w.interact(pressed);
    let asked = w.fake.answer_to(&pressed).unwrap();
    assert!(asked["data"]["embeds"][0]["description"].as_str().unwrap().contains("Restart Alpha? The 1 on are warned with a countdown first."), "{asked}");
    assert!(w.powered.is_empty(), "nothing done before yes");
    let no = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:no"), &[]);
    w.interact(no);
    assert!(w.powered.is_empty());
    let yes = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    w.interact(yes);
    w.advance(2);
    assert_eq!(w.powered, vec![(ALPHA, "restart".to_owned(), "Ada Admin".to_owned())], "as the member's");
    assert!(w.fake.requests.iter().any(|(m, p)| m == "PATCH" && p.ends_with("@original")), "the card says how it went");
    let mod_yes = w.fake.press_answer(fake::MOD, &format!("huragok:power:{ALPHA}:stop:yes"), &[]);
    w.interact(mod_yes);
    assert_eq!(w.powered.len(), 1, "a press from below the rank does nothing");
}

#[test]
fn the_server_cards_check_for_updates_only_looks_so_any_staff_member_may_and_the_card_says_what_came_back() {
    // The Python version's test_checking_for_updates_doesnt_ask_first and
    // test_asking_about_updates_gets_its_answer_however_long_that_takes: built over the updater
    let mut w = World::with(&[("commands.enabled", "true"), ("feed.audit.enabled", "true")]);
    let card = w.fake.slash(fake::MOD, "server", None, &[("server", "Alpha")]);
    w.interact(card);
    let pressed = w.fake.press_answer(fake::MOD, &format!("huragok:power:{ALPHA}:updates"), &[]);
    let pressed = w.interact(pressed);
    let looking = w.fake.answer_to(&pressed).unwrap();
    assert!(looking["data"]["embeds"][0]["description"].as_str().unwrap().contains("Looking for updates…"), "said at once: {looking}");
    assert_eq!(w.update_checks.len(), 1, "a moderator may: it only looks, and nothing is asked first");
    w.advance(2);
    let said = w.fake.requests.iter().filter(|(m, p)| m == "PATCH" && p.ends_with("@original")).count();
    assert_eq!(said, 1, "the card says what came back, however long GitHub took");
    assert!(w.powered.is_empty(), "nothing done to the server");
    // Off when the host takes it out of the card's buttons
    let mut off = World::with(&[("commands.enabled", "true"), ("commands.power_buttons", r#"["start", "stop", "restart", "cancel"]"#)]);
    let card = off.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    let card = off.interact(card);
    let labels: Vec<String> = off.fake.answer_to(&card).unwrap()["data"]["components"][0]["components"].as_array().unwrap().iter().map(|b| b["label"].as_str().unwrap().to_owned()).collect();
    assert!(!labels.contains(&"Check for updates".to_owned()), "{labels:?}");
    let pressed = off.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:updates"), &[]);
    off.interact(pressed);
    assert!(off.update_checks.is_empty());
}

#[test]
fn check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on() {
    let mut w = World::with(&[("ranks.faculty", "[]"), ("ranks.admin", "[]"), ("ranks.moderator", "[]"), ("ranks.probationary_moderator", "[]"), ("ranks.member", "[]"), ("status.channel_names.enabled", "true")]);
    let checked = w.fake.slash(fake::OWNER, "huragok", Some("check"), &[]);
    let checked = w.interact(checked);
    let text = w.fake.answer_text(&checked);
    assert!(text.contains("No faculty yet") && text.contains("/huragok claim"), "{text}");
    assert!(text.contains("No ranks"), "{text}");
    let invite = text.lines().find(|l| l.starts_with("Invite")).unwrap_or_default().to_owned();
    let bits: u64 = invite.split("permissions=").nth(1).and_then(|b| b.trim_end_matches('>').parse().ok()).unwrap_or(0);
    assert!(bits & (1 << 4) != 0, "Manage Channels, for the renames that are on: {invite}");
    assert!(bits & (1 << 15) != 0, "Attach Files, for a game's files: {invite}");
    assert!(invite.contains(&format!("client_id={}", fake::APPLICATION)) && invite.contains("applications.commands"));
}

/// The values a page's picks offer, and the custom ids of its picks.
fn picks(answer: &Value) -> (Vec<String>, Vec<String>) {
    let rows = answer["data"]["components"].as_array().cloned().unwrap_or_default();
    let items: Vec<Value> = rows.iter().flat_map(|row| row["components"].as_array().cloned().unwrap_or_default()).collect();
    let ids = items.iter().filter(|c| c["type"] == 3).filter_map(|c| c["custom_id"].as_str().map(str::to_owned)).collect();
    let values = items.iter().flat_map(|c| c["options"].as_array().cloned().unwrap_or_default()).filter_map(|o| o["value"].as_str().map(str::to_owned)).collect();
    (ids, values)
}

fn described(answer: &Value) -> String {
    answer["data"]["embeds"][0]["description"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn faculty_change_who_may_use_a_command_from_setup_under_d47_and_only_the_host_switches_one_off() {
    // Decided 3 December 2026: a page in /huragok setup, not a /commandrank command
    let mut w = World::with(&[("commands.enabled", "true"), ("feed.audit.enabled", "true")]);
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    let opened = w.interact(opened);
    let home = w.fake.answer_to(&opened).unwrap();
    assert!(home.to_string().contains("huragok:s:commands"), "a Commands button: {home}");
    let page = w.fake.press_answer(fake::OWNER, "huragok:s:commands", &[]);
    let page = w.interact(page);
    let page = w.fake.answer_to(&page).unwrap();
    let (ids, values) = picks(&page);
    assert!(ids.len() >= 3 && ids.len() <= 4, "{ids:?}");
    for key in ["kick", "shuffle", "mods", "/note", "/server-stop", "/ticket-close"] {
        assert!(values.iter().any(|v| v == key), "{key} in {values:?}");
    }
    // One command's page: faculty may set it to anything up to faculty, never host, never off
    let kick = w.fake.press_answer(fake::OWNER, "huragok:s:commands:pick:0", &["kick"]);
    let kick = w.interact(kick);
    let kick = w.fake.answer_to(&kick).unwrap();
    assert!(described(&kick).contains("**Who may use it now**: moderators and up"), "{}", described(&kick));
    let (_, offered) = picks(&kick);
    assert_eq!(offered, ["everyone", "member", "probationary", "admin", "faculty"], "D47: none above their own, never off");
    let set = w.fake.press_answer(fake::OWNER, "huragok:s:cmd=kick:rank", &["admin"]);
    let set = w.interact(set);
    let set = w.fake.answer_to(&set).unwrap();
    assert!(described(&set).starts_with("!kick is for admins and up now (was for moderators and up)."), "{}", described(&set));
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = 'kick' AND rank = 'admin'"), 1);
    // In game, it counts at once: a moderator is refused
    let refused = w.fake.slash(fake::MOD, "kick", None, &[("player", &id('b'))]);
    let refused = w.interact(refused);
    assert!(w.fake.answer_text(&refused).contains("for admins and up"), "{}", w.fake.answer_text(&refused));
    // Back to its own: no row
    let back = w.fake.press_answer(fake::OWNER, "huragok:s:cmd=kick:rank", &["default"]);
    w.interact(back);
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = 'kick'"), 0);
    // Discord's own, the same way
    let stop = w.fake.press_answer(fake::OWNER, "huragok:s:cmd=/server-stop:rank", &["moderator"]);
    w.interact(stop);
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = '/server-stop' AND rank = 'moderator'"), 1);
    // A command set above faculty (the host's) or off: only the host changes it, and faculty are offered nothing
    vergil::Book::new(w.db.conn()).set_command_rank("ban", Some(vergil::rank::Needs::Off)).unwrap();
    let ban = w.fake.press_answer(fake::OWNER, "huragok:s:commands:pick:0", &["ban"]);
    let ban = w.interact(ban);
    let ban = w.fake.answer_to(&ban).unwrap();
    assert!(picks(&ban).1.is_empty() && described(&ban).contains("!ban is switched off: only the host changes it."), "{}", described(&ban));
    let forced = w.fake.press_answer(fake::OWNER, "huragok:s:cmd=ban:rank", &["admin"]);
    let forced = w.interact(forced);
    assert!(described(&w.fake.answer_to(&forced).unwrap()).starts_with("Not changed: !ban is switched off: only the host changes it."));
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = 'ban' AND rank = 'off'"), 1, "a press made up by hand changes nothing either");
    // Below faculty: the panels aren't theirs
    let by_admin = w.fake.press_answer(fake::ADMIN, "huragok:s:cmd=/server-stop:rank", &["everyone"]);
    let by_admin = w.interact(by_admin);
    assert!(w.fake.answer_text(&by_admin).contains("for faculty"), "{}", w.fake.answer_text(&by_admin));
    // The host (their link): may switch one on or off
    w.join(ALPHA, 4, "Hostess", &id('e'));
    w.rank(&id('e'), "Hostess", "host");
    let key = discord::store::player_key(w.db.conn(), &id('e'), "Hostess", 0).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, ?2, 0)", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    let hosts = w.fake.press_answer(fake::PLAYER, "huragok:s:commands:pick:0", &["ban"]);
    let hosts = w.interact(hosts);
    let (_, offered) = picks(&w.fake.answer_to(&hosts).unwrap());
    assert!(offered.contains(&"default".to_owned()) && offered.contains(&"host".to_owned()), "{offered:?}");
    let on = w.fake.press_answer(fake::PLAYER, "huragok:s:cmd=ban:rank", &["default"]);
    w.interact(on);
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = 'ban'"), 0, "on again, at its own");
    // Each change on the audit feed
    w.advance(3);
    let audit = w.posts(fake::LOGS).join("\n");
    assert!(audit.contains("who may use !kick") && audit.contains("who may use /server-stop"), "{audit}");
    w.nothing_refused();
}
