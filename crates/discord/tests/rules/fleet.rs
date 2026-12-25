//! The bot running with the fleet: the commands there only when wanted, signing in again when a switch needs it,
//! servers stopped, role sync's pace, Sides' swaps. The Python version's test_bot_running.py, test_a_real_fleet.py,
//! test_standings.py and the audits' rows on links and sides.

use discord::fake;

use crate::world::*;

fn registered(w: &World) -> Vec<String> {
    w.fake.commands.get(fake::GUILD).map(|c| c.iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

#[test]
fn stats_and_leaderboard_are_only_there_while_the_stats_are_on() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.advance(3);
    let names = registered(&w);
    assert!(!names.is_empty() && !names.iter().any(|n| n == "stats" || n == "leaderboard"), "{names:?}");
    w.set("stats.enabled", "true");
    w.advance(130);
    let names = registered(&w);
    assert!(names.iter().any(|n| n == "stats") && names.iter().any(|n| n == "leaderboard"), "{names:?}");
    w.nothing_refused();
}

#[test]
fn a_switch_that_needs_a_new_sign_in_gets_its_answer_first() {
    let mut w = World::new();
    w.advance(3);
    let connects = w.connects.len();
    let before = w.fake.requests.len();
    let switched = w.fake.press_answer(fake::OWNER, "huragok:s:features:toggle:roles.sync", &[]);
    let switched = w.interact(switched);
    let answer = w.fake.answer_to(&switched).unwrap_or_else(|| panic!("unanswered: {:?}", w.fake.refused));
    assert_eq!(answer["type"], 7, "the panel redrawn");
    assert!(answer.to_string().contains("Rank roles: on"), "{answer}");
    w.advance(5);
    let requests: Vec<&(String, String)> = w.fake.requests[before..].iter().collect();
    let answered = requests.iter().position(|(_, p)| p.starts_with("interactions/")).unwrap();
    let signing_in = requests.iter().position(|(_, p)| p == "users/@me").unwrap_or_else(|| panic!("signed in again: {requests:?}"));
    assert!(answered < signing_in, "the answer first: {requests:?}");
    assert_eq!(w.connects.len(), connects + 1, "signed in again, once");
    assert_eq!(w.connects.last().copied(), Some(3), "with the members' list now");
    assert!(w.online());
    w.nothing_refused();
}

#[test]
fn quick_switches_that_need_a_sign_in_are_one_sign_in() {
    let mut w = World::new();
    w.advance(3);
    let connects = w.connects.len();
    for _ in 0..3 {
        let switched = w.fake.press_answer(fake::OWNER, "huragok:s:features:toggle:roles.sync", &[]);
        w.interact(switched);
    }
    w.advance(5);
    assert_eq!(w.connects.len(), connects + 1, "one sign-in: {:?}", w.connects);
    assert_eq!(w.connects.last().copied(), Some(3));
    // On and off again before it signs in: nothing to sign in for
    let connects = w.connects.len();
    for _ in 0..2 {
        let switched = w.fake.press_answer(fake::OWNER, "huragok:s:features:toggle:roles.sync", &[]);
        w.interact(switched);
    }
    w.advance(5);
    assert_eq!(w.connects.len(), connects, "{:?}", w.connects);
    assert!(w.online());
    w.nothing_refused();
}

/// Servers stopped: Vergil hears their consoles go, and the fleet hands the bot them down.
fn stopped(w: &mut World, servers: &[i64]) {
    for server in servers {
        w.vergil.disconnected(*server);
    }
    w.up = vec![(ALPHA, !servers.contains(&ALPHA)), (BRAVO, !servers.contains(&BRAVO))];
    let roster: Vec<discord::ServerNow> = [(ALPHA, "Alpha"), (BRAVO, "Bravo")]
        .iter()
        .map(|(id, name)| discord::ServerNow { id: *id, name: (*name).to_owned(), connected: !servers.contains(id), up: !servers.contains(id), state: if servers.contains(id) { "stopped".into() } else { "running".into() }, max: 16, ..discord::ServerNow::default() })
        .collect();
    w.bot.roster(roster);
}

#[test]
fn looking_someone_up_doesnt_care_whats_stopped_and_with_nothing_up_acting_says_so() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.leave(ALPHA, 4);
    stopped(&mut w, &[ALPHA, BRAVO]);
    let player = id('b');
    let looked = w.fake.slash(fake::ADMIN, "whois", None, &[("player", &player)]);
    let looked = w.interact(looked);
    let text = w.fake.answer_text(&looked);
    assert!(text.contains("Bravo"), "a lookup reads the record, whatever's up: {text}");
    let kicked = w.fake.slash(fake::ADMIN, "kick", None, &[("player", &player), ("why", "testing")]);
    let kicked = w.interact(kicked);
    let text = w.fake.answer_text(&kicked);
    assert!(text.contains("isn't on any server now") && text.contains("a time keeps them off every server"), "with nothing up it says so, and what would do: {text}");
    w.nothing_refused();
}

#[test]
fn a_cards_button_when_the_server_on_the_card_has_stopped_runs_where_one_is_up() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::ADMIN, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    w.leave(ALPHA, 4);
    stopped(&mut w, &[ALPHA]);
    let card = w.card(ticket);
    let pressed = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{ticket}:ban"));
    let pressed = w.interact(pressed);
    assert_eq!(w.fake.answer_to(&pressed).unwrap()["type"], 9, "the form, as ever");
    let sent = w.fake.submit(fake::ADMIN, &format!("huragok:f:{ticket}:ban"), &[("why", "testing")], Some(&card.id));
    w.interact(sent);
    assert_eq!(w.count("SELECT COUNT(*) FROM actions WHERE kind = 'ban'"), 1);
    assert!(w.sent.iter().any(|(server, line)| *server == BRAVO && line.starts_with("ban")), "on the server that's up: {:?}", w.sent);
    w.nothing_refused();
}

#[test]
fn a_long_wait_is_on_the_discord_page_until_it_is_over() {
    let mut w = World::with(&[("feed.alerts.enabled", "true")]);
    w.advance(2);
    w.fake.slow_once.push(("/messages".to_owned(), 600.0, false));
    w.server(ALPHA, "server.crashed", serde_json::json!({"why": "exit code 3"}));
    w.advance(2);
    let clock = w.clock();
    let slow = w.bot.view(&discord::Cx { db: w.db.conn(), clock }).slow;
    assert!(slow.as_deref().is_some_and(|s| s.contains("wait 10 minutes")), "{slow:?}");
    w.jump(590);
    let clock = w.clock();
    assert!(w.bot.view(&discord::Cx { db: w.db.conn(), clock }).slow.is_some(), "until it's over");
    w.advance(15);
    let clock = w.clock();
    assert_eq!(w.bot.view(&discord::Cx { db: w.db.conn(), clock }).slow, None);
    assert_eq!(w.posts(fake::ALERTS).len(), 1, "and the post went, once the wait was over");
    w.nothing_refused();
}

fn view(w: &World) -> discord::View {
    let clock = w.clock();
    w.bot.view(&discord::Cx { db: w.db.conn(), clock })
}

fn registrations(w: &World) -> usize {
    w.fake.requests.iter().filter(|(m, p)| m == "PUT" && p.ends_with("/commands")).count()
}

#[test]
fn invited_without_the_commands_scope_it_says_so_and_tries_again() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.advance(3);
    // Invited again, without applications.commands: Discord deleted its commands and won't take them back
    w.fake.no_commands_scope = true;
    w.fake.commands.clear();
    w.set("commands.hidden", "[\"novotes\"]");
    w.advance(3);
    let problems = view(&w).problems;
    assert!(problems.iter().any(|p| p.contains("applications.commands")), "said on the Discord page: {problems:?}");
    assert!(w.logs.iter().any(|l| l.contains("applications.commands")), "{:?}", w.logs);
    assert!(w.online(), "everything else carries on");
    let tried = w.fake.requests.len();
    w.advance(60);
    assert!(!w.fake.requests[tried..].iter().any(|(_, p)| p.contains("/commands")), "not asked again at once: {:?}", &w.fake.requests[tried..]);
    // Invited properly: Discord tells nobody, so it's found as it tries again
    w.fake.no_commands_scope = false;
    w.advance(300);
    assert!(w.fake.commands.get(fake::GUILD).is_some_and(|c| !c.is_empty()), "registered");
    assert!(view(&w).problems.is_empty(), "{:?}", view(&w).problems);
    assert!(w.online());
}

#[test]
fn if_discord_wont_say_whats_there_it_goes_by_what_it_sent() {
    let mut w = World::with(&[("commands.enabled", "true")]);
    w.advance(3);
    let sent = registrations(&w);
    assert!(sent >= 1);
    w.fake.commands_reads_fail = 20;
    // Anything that has it look again: a setting that changes nothing it registers
    w.set("answers.done_minutes", "3");
    w.advance(120);
    assert!(w.fake.requests.iter().any(|(m, p)| m == "GET" && p.ends_with("/commands")), "it asked");
    assert_eq!(registrations(&w), sent, "not registered again on a read that failed");
    assert!(w.online());
    assert!(w.fake.commands.get(fake::GUILD).is_some_and(|c| !c.is_empty()));
}

// ---- Sides ---------------------------------------------------------------------------------------------------------

fn round_on(w: &mut World, players: &[(char, &str)]) {
    for (n, (c, team)) in players.iter().enumerate() {
        w.join(ALPHA, n as u32 + 1, &format!("P{c}"), &id(*c));
        w.teams.push((id(*c), (*team).to_owned()));
    }
}

fn playing(w: &mut World) {
    w.console(ALPHA, "phase", serde_json::json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
}

#[test]
fn a_swap_stops_when_its_first_half_doesnt_happen() {
    let mut w = World::with(&[("sides.enabled", "true"), ("commands.enabled", "true")]);
    round_on(&mut w, &[('a', "red"), ('b', "blue"), ('d', "red")]);
    for (c, side) in [('a', "blue"), ('b', "red")] {
        w.rank(&id(c), &format!("P{c}"), "member");
        w.chat(ALPHA, &id(c), &format!("!side {side}"));
    }
    w.refuse_moves = true; // Pa's move doesn't happen (they left a moment ago, say)
    playing(&mut w);
    w.advance(40);
    assert!(w.moved.iter().all(|(_, p, _)| *p == id('a')), "the swap's second half would leave Blue empty: never sent while the first hasn't shown: {:?}", w.moved);
    assert!(!w.moved.is_empty(), "the first half was asked");
    // The server takes the moves now: the first half shows, then the second goes
    w.refuse_moves = false;
    w.advance(20);
    let team = |w: &World, c: char| w.teams.iter().find(|(p, _)| *p == id(c)).map(|(_, t)| t.clone()).unwrap_or_default();
    assert_eq!((team(&w, 'a'), team(&w, 'b'), team(&w, 'd')), ("blue".to_owned(), "red".to_owned(), "red".to_owned()), "{:?}", w.moved);
    let first_b = w.moved.iter().position(|(_, p, _)| *p == id('b')).unwrap();
    assert!(w.moved[..first_b].iter().any(|(_, p, t)| *p == id('a') && t == "blue"));
}

#[test]
fn a_switch_of_their_own_is_left_alone_unless_their_side_is_forced() {
    let mut w = World::with(&[("sides.enabled", "true"), ("commands.enabled", "true")]);
    round_on(&mut w, &[('a', "red"), ('b', "red"), ('c', "blue"), ('d', "blue")]);
    w.rank(&id('a'), "Pa", "member");
    w.chat(ALPHA, &id('a'), "!side red");
    playing(&mut w);
    w.advance(6);
    assert!(w.moved.is_empty(), "on Red already: seen there");
    // Pa switches to Blue themselves: theirs to choose, for the rest of this game
    w.teams.retain(|(p, _)| *p != id('a'));
    w.teams.push((id('a'), "blue".into()));
    w.advance(15);
    assert!(w.moved.is_empty(), "left alone: {:?}", w.moved);
    // Held for the season and forced: moved back
    stats::seasons::start(w.db.conn(), "Winter", None, "Host", WALL0 - 600).unwrap();
    w.set("sides.lock_for_season", "true");
    w.set("sides.force_for_season", "true");
    w.advance(8);
    assert_eq!(w.moved, vec![(ALPHA, id('a'), "red".to_owned())], "forced: moved back");
    w.chat(ALPHA, &id('a'), "!togglesides");
    w.advance(1);
    assert!(w.tells_to(&id('a')).contains("held to Red until the season ends"), "{}", w.tells_to(&id('a')));
}

// ---- role sync -----------------------------------------------------------------------------------------------------

#[test]
fn a_big_look_asks_for_a_few_hundred_changes_at_a_time() {
    let mut w = World::with(&[("roles.sync", "true"), ("roles.check_minutes", "60")]);
    w.advance(10);
    // 450 given the admins' role by hand: none of them an admin to Huragok
    for n in 0..450 {
        w.fake.members.insert(format!("{}", 20000 + n), (format!("M{n}"), vec![fake::ADMIN_ROLE.to_owned()]));
    }
    let before = w.fake.role_changes.len();
    let mut most_waiting = 0;
    w.jump(3600);
    for _ in 0..600 {
        most_waiting = most_waiting.max(w.bot.waiting(w.clock().mono).0.iter().filter(|what| what.contains("rank role")).count());
        w.advance(1);
        if w.fake.role_changes.len() - before >= 450 {
            break;
        }
    }
    assert!(most_waiting <= 210, "a look asks for at most 200 changes at a time: {most_waiting} waited");
    assert_eq!(w.fake.role_changes.len() - before, 450, "the rest at the next look, once those had gone (not an hour later)");
    assert!(w.fake.members.values().all(|(_, roles)| !roles.iter().any(|r| r == fake::ADMIN_ROLE)));
    assert!(w.elapsed.as_secs() < 3600 + 3600, "well before the next hourly look");
    w.nothing_refused();
}

#[test]
fn a_role_on_two_ranks_or_a_top_role_that_cant_be_one_waits_and_says_why() {
    // One role on two ranks: given for one and taken off for the other by turns, or a moderator wearing an admin's
    let mut w = World::with(&[("roles.sync", "true"), ("ranks.moderator", &format!("[\"{}\"]", fake::ADMIN_ROLE))]);
    w.jump(16 * 60);
    w.advance(5);
    assert!(w.fake.role_changes.is_empty(), "role sync waits: {:?}", w.fake.role_changes);
    assert!(w.logs.iter().any(|l| l.contains("is on more than one rank")), "{:?}", w.logs);
    // A top role that's a rank role (a leader would be staff), or an integration's
    for (role, why) in [(fake::MOD_ROLE, "is a rank role"), (fake::BOT_ROLE, "belongs to an integration")] {
        let mut w = World::with(&[("roles.sync", "true"), ("roles.top_roles", "true"), ("stats.enabled", "true"), ("roles.top", &format!("{{\"kills all\": \"{role}\"}}"))]);
        w.jump(16 * 60);
        w.advance(5);
        assert!(!w.fake.role_changes.iter().any(|(m, _, r)| r == role && (m == "PUT" || role == fake::BOT_ROLE)), "{role} never given (or, an integration's, taken) as a top role: {:?}", w.fake.role_changes);
        assert!(w.logs.iter().any(|l| l.contains(why)), "{why}: {:?}", w.logs);
    }
}

#[test]
fn the_window_is_told_who_can_read_each_channel() {
    let mut w = World::with(&[("channels.info", &format!("\"{}\"", fake::PUBLIC))]);
    w.fake.make_public(fake::PUBLIC);
    let channel = w.fake.channel(fake::PUBLIC);
    w.dispatch("CHANNEL_UPDATE", channel);
    let clock = w.clock();
    let view = w.bot.view(&discord::Cx { db: w.db.conn(), clock });
    let readers = |key: &str| view.channels.iter().find(|c| c.key == key).map(|c| c.readers.clone()).unwrap();
    assert_eq!(readers("staff"), "private");
    assert_eq!(readers("info"), "@everyone reads");
}
