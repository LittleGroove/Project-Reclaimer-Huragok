//! The board and the server power panel: the board's cards kept in order (a server taken away takes its card, the
//! whole list posted again; nothing to show never wipes it; a card Discord won't edit posted fresh, at most hourly),
//! one message for every server; the panel's refusals, a press after things moved on, saying why, picking a server.
//! The Python version's test_status.py and test_server_panel.py.

use std::time::Duration;

use discord::fake::{self, Fake};
use discord::{Cx, OnNow, ServerNow};
use serde_json::Value;

use crate::world::*;

/// A server as the fleet hands it to the bot, with who's on.
fn server(w: &World, id: i64, name: &str) -> ServerNow {
    ServerNow {
        id,
        name: name.to_owned(),
        connected: true,
        up: true,
        state: "running".into(),
        players: w.on.iter().filter(|(s, _, _, _)| *s == id).map(|(_, number, pid, n)| OnNow { number: *number, id: pid.clone(), name: n.clone(), muted: false, team: String::new() }).collect(),
        max: 16,
        map: "Guardian".into(),
        mode: "Slayer".into(),
        address: "203.0.113.4:11774".into(),
        ..ServerNow::default()
    }
}

/// Time passes with only these servers in the fleet (the World's own roster has both, always).
fn with_only(w: &mut World, servers: &[(i64, &str)], seconds: u64) {
    for _ in 0..seconds {
        w.elapsed += Duration::from_secs(1);
        w.fake.now = WALL0 as f64 + w.elapsed.as_secs_f64();
        let now: Vec<ServerNow> = servers.iter().map(|(id, name)| server(w, *id, name)).collect();
        w.bot.roster(now);
        let clock = w.clock();
        w.bot.tick(&Cx { db: w.db.conn(), clock });
        w.settle();
    }
}

fn board_list(w: &World) -> Value {
    let listed: String = w.db.conn().query_row("SELECT value FROM discord_posts WHERE key = 'board:list'", [], |r| r.get(0)).unwrap();
    serde_json::from_str(&listed).unwrap()
}

fn on_the_board() -> World {
    let mut w = World::with(&[("status.board.enabled", "true"), ("status.board.channel", "\"4002\"")]);
    w.advance(2);
    assert_eq!(w.fake.in_channel(fake::PUBLIC).len(), 2, "a card a server");
    w
}

#[test]
fn a_server_taken_away_takes_its_card_and_the_list_is_posted_again_and_nothing_to_show_never_wipes_the_board() {
    let mut w = on_the_board();
    let before: Vec<String> = w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect();
    assert_eq!(board_list(&w)["keys"], serde_json::json!([format!("board:{ALPHA}"), format!("board:{BRAVO}")]));
    with_only(&mut w, &[(ALPHA, "Alpha")], 121);
    let now = w.fake.in_channel(fake::PUBLIC);
    assert_eq!(now.len(), 1, "Bravo's card went with it: {:?}", w.fake.requests);
    assert!(!before.contains(&now[0].id), "Discord can't reorder: the list is posted again");
    assert!(Fake::text_of(now[0]).contains("Alpha"));
    assert_eq!(board_list(&w)["keys"], serde_json::json!([format!("board:{ALPHA}")]));
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM discord_posts WHERE key LIKE 'board:{BRAVO}%'")), 0, "nothing kept of the card that went");
    let kept = now[0].id.clone();
    let requests = w.fake.requests.len();
    with_only(&mut w, &[], 1200);
    assert_eq!(w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect::<Vec<_>>(), [kept], "nothing to show never wipes the board");
    assert!(!w.fake.requests[requests..].iter().any(|(method, _)| method == "DELETE"), "{:?}", &w.fake.requests[requests..]);
    w.nothing_refused();
}

#[test]
fn a_card_discord_wont_edit_any_more_is_posted_fresh_at_most_hourly() {
    let mut w = on_the_board();
    let alpha = w.fake.in_channel(fake::PUBLIC)[0].id.clone();
    w.fake.too_many_edits.insert(alpha.clone());
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(125);
    let now: Vec<fake::Posted> = w.fake.in_channel(fake::PUBLIC).into_iter().cloned().collect();
    assert_eq!(now.len(), 2, "the whole list again, in order");
    assert!(!now.iter().any(|m| m.id == alpha), "posted fresh: {:?}", w.fake.requests);
    assert!(Fake::text_of(&now[0]).contains("Alpha") && Fake::text_of(&now[0]).contains("1/16"), "{}", Fake::text_of(&now[0]));
    let fresh = now[0].id.clone();
    w.fake.too_many_edits.insert(fresh.clone());
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.advance(125);
    assert!(w.fake.in_channel(fake::PUBLIC).iter().any(|m| m.id == fresh), "a second refusal within the hour: left as it is");
    w.jump(3600);
    w.fake.too_many_edits.insert(fresh.clone());
    w.join(ALPHA, 6, "Delta", &id('d'));
    w.advance(125);
    assert!(!w.fake.in_channel(fake::PUBLIC).iter().any(|m| m.id == fresh), "an hour on: posted fresh again");
    assert_eq!(w.fake.in_channel(fake::PUBLIC).len(), 2);
    w.nothing_refused();
}

/// Time passes with both servers in the fleet, Alpha's game scored as `score` says (the fleet reads it from `status`).
fn scored(w: &mut World, score: &str, seconds: u64) {
    for _ in 0..seconds {
        w.elapsed += Duration::from_secs(1);
        w.fake.now = WALL0 as f64 + w.elapsed.as_secs_f64();
        let alpha = ServerNow { scores: score.to_owned(), ..server(w, ALPHA, "Alpha") };
        let bravo = server(w, BRAVO, "Bravo");
        w.bot.roster(vec![alpha, bravo]);
        let clock = w.clock();
        w.bot.tick(&Cx { db: w.db.conn(), clock });
        w.settle();
    }
}

fn edits_of(w: &World, from: usize, message: &str) -> usize {
    w.fake.requests[from..].iter().filter(|(method, path)| method == "PATCH" && path.ends_with(&format!("/messages/{message}"))).count()
}

#[test]
fn a_team_games_score_goes_with_the_edits_its_card_makes_and_never_makes_one_of_its_own() {
    // Decided 4 December 2026: the team scores on the server card, with no more edits than it makes
    // (the outbox, X7; Discord's cap on an old message's edits)
    let mut w = on_the_board();
    let alpha = w.fake.in_channel(fake::PUBLIC)[0].id.clone();
    let from = w.fake.requests.len();
    // A score that changes all game, and nothing else: no edit for it, look after look (every 120 s)
    for (n, score) in ["Red 1 · Blue 0", "Red 4 · Blue 2", "Red 9 · Blue 7"].iter().enumerate() {
        scored(&mut w, score, 125);
        assert_eq!(edits_of(&w, from, &alpha), 0, "after score {n}: {:?}", &w.fake.requests[from..]);
    }
    // Something else changes (a player joins): the edit it makes carries the score as it is now
    w.on.push((ALPHA, 4, id('b'), "Bravo".to_owned()));
    scored(&mut w, "Red 12 · Blue 7", 125);
    assert_eq!(edits_of(&w, from, &alpha), 1);
    let card = Fake::text_of(w.fake.in_channel(fake::PUBLIC)[0]);
    assert!(card.contains("Score: Red 12 · Blue 7") && card.contains("Players: 1/16"), "{card}");
    // Between games (no scores) the field goes, with the next edit the card makes
    w.on.retain(|(s, n, _, _)| !(*s == ALPHA && *n == 4));
    scored(&mut w, "", 125);
    let card = Fake::text_of(w.fake.in_channel(fake::PUBLIC)[0]);
    assert!(!card.contains("Score"), "{card}");
    w.nothing_refused();
}

#[test]
fn one_message_for_every_server() {
    let mut w = World::with(&[("status.board.enabled", "true"), ("status.board.channel", "\"4002\""), ("status.board.layout", "\"one\"")]);
    w.advance(2);
    let posts = w.fake.in_channel(fake::PUBLIC);
    assert_eq!(posts.len(), 1, "one message");
    let text = Fake::text_of(posts[0]);
    assert!(text.contains("**Alpha**") && text.contains("**Bravo**"), "every server, a line each: {text}");
    assert!(posts[0].body["components"].as_array().is_none_or(|c| c.is_empty()), "no buttons on it");
    assert_eq!(posts[0].body["embeds"].as_array().unwrap().len(), 1, "one card however many servers: never Discord's ten embeds");
    w.nothing_refused();
}

// ---- the server power panel --------------------------------------------------------------------------------------

fn labels(answer: &Value) -> Vec<String> {
    answer["data"]["components"].as_array().map(|rows| rows.iter().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["label"].as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn powered_world() -> World {
    World::with(&[("commands.enabled", "true"), ("feed.audit.enabled", "true")])
}

/// An admin's card of Alpha, then a press on it: what the press was answered.
fn pressed(w: &mut World, custom_id: &str) -> Value {
    let card = w.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    w.interact(card);
    let press = w.fake.press_answer(fake::ADMIN, custom_id, &[]);
    let press = w.interact(press);
    w.fake.answer_to(&press).unwrap_or_else(|| panic!("{custom_id} unanswered: {:?}", w.fake.refused))
}

#[test]
fn a_refused_power_request_is_said_on_the_card_and_isnt_on_the_record() {
    let mut w = powered_world();
    w.power_refusal = Some("it's busy".to_owned());
    pressed(&mut w, &format!("huragok:power:{ALPHA}:restart"));
    let yes = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    let yes = w.interact(yes);
    w.advance(3);
    let card = w.fake.interactions[yes["id"].as_str().unwrap()].original.clone().unwrap();
    assert!(card.to_string().contains("Couldn't: it's busy"), "{card}");
    assert!(!w.fake.messages.iter().any(|m| Fake::text_of(m).contains("busy") || Fake::text_of(m).contains("restart")), "never on the record: {:?}", w.posts(fake::LOGS));
    // As it is when it goes through: on the audit feed
    w.power_refusal = None;
    let yes = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    w.interact(yes);
    w.advance(3);
    assert!(w.posts(fake::LOGS).iter().any(|p| p.contains("restarting now")), "{:?}", w.posts(fake::LOGS));
    w.nothing_refused();
}

/// The service answers a power press in the same turn as the press: the card's outcome (an edit of the press's own
/// answer) waits for that answer to be taken, as Discord refuses an edit of an answer that isn't there yet, whatever
/// order it would take two requests in at once (audit 2026-12-07, C5).
#[test]
fn a_cards_outcome_waits_for_the_presss_own_answer() {
    let mut w = powered_world();
    let card = w.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    w.interact(card);
    let yes = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    let clock = w.clock();
    w.bot.input(&Cx { db: w.db.conn(), clock }, discord::Input::Dispatch { event: "INTERACTION_CREATE".into(), data: yes.clone() });
    let first = w.bot.take_effects();
    let answer = first.iter().find_map(|e| match e {
        discord::Effect::Http { id, call } if call.path.ends_with("/callback") => Some((*id, call.clone())),
        _ => None,
    });
    let ask = first.iter().find_map(|e| match e {
        discord::Effect::Power { ask, .. } => Some(*ask),
        _ => None,
    });
    let (answer_id, answer_call) = answer.expect("the press answered");
    w.bot.power_answered(&Cx { db: w.db.conn(), clock }, ask.expect("the power asked"), true, "restarting now");
    let edits = w.bot.take_effects().iter().filter(|e| matches!(e, discord::Effect::Http { call, .. } if call.path.ends_with("messages/@original"))).count();
    assert_eq!(edits, 0, "the outcome's edit never goes while the press's own answer is on its way");
    let outcome = fake::serve::answer(&mut w.fake, &answer_call, Some(fake::TOKEN));
    w.bot.input(&Cx { db: w.db.conn(), clock }, discord::Input::Http { id: answer_id, outcome });
    w.settle();
    w.advance(3);
    let shown = w.fake.original_of(&yes).map(|v| v.to_string()).unwrap_or_default();
    assert!(shown.contains("restarting now"), "the card says how it went: {shown}");
    w.nothing_refused();
}

#[test]
fn a_press_after_things_have_moved_on_says_so_and_asks_nothing() {
    let mut w = powered_world();
    let card = w.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    w.interact(card);
    // Alpha stops while the card's up
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.advance(1);
    for custom_id in [format!("huragok:power:{ALPHA}:stop"), format!("huragok:power:{ALPHA}:stop:yes")] {
        let press = w.fake.press_answer(fake::ADMIN, &custom_id, &[]);
        let press = w.interact(press);
        let shown = w.fake.answer_to(&press).unwrap();
        assert!(shown.to_string().contains("Stop doesn't apply now"), "{shown}");
        assert_eq!(labels(&shown).first().map(String::as_str), Some("Start"), "the card as it is now: {:?}", labels(&shown));
    }
    assert!(w.powered.is_empty(), "nothing asked of the service");
    w.nothing_refused();
}

#[test]
fn saying_why_is_what_players_read() {
    let mut w = powered_world();
    let asked = pressed(&mut w, &format!("huragok:power:{ALPHA}:restart"));
    assert_eq!(labels(&asked), ["Yes, restart", "Yes, and say why", "No"]);
    let why = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:why"), &[]);
    let why = w.interact(why);
    let form = w.fake.answer_to(&why).unwrap();
    assert_eq!(form["type"], 9, "a form for the reason: {form}");
    let sent = w.fake.submit(fake::ADMIN, form["data"]["custom_id"].as_str().unwrap(), &[("why", "the map's broken, back in a minute")], None);
    w.interact(sent);
    let yes = w.fake.press_answer(fake::ADMIN, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    w.interact(yes);
    w.advance(3);
    assert_eq!(w.power_reasons, ["the map's broken, back in a minute", "from Discord"], "what whoever's on reads");
    assert_eq!(w.powered.len(), 2);
    w.nothing_refused();
}

#[test]
fn several_servers_and_no_name_is_a_list_to_pick_from() {
    let mut w = powered_world();
    let asked = w.fake.slash(fake::ADMIN, "server", None, &[]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert_eq!(answer["data"]["flags"], 64);
    let pick = &answer["data"]["components"][0]["components"][0];
    assert_eq!(pick["type"], 3, "a pick: {answer}");
    let names: Vec<&str> = pick["options"].as_array().unwrap().iter().filter_map(|o| o["label"].as_str()).collect();
    assert_eq!(names, ["Alpha", "Bravo"]);
    let text = answer["data"]["embeds"][0]["description"].as_str().unwrap_or("");
    assert!(text.contains("**Alpha**") && text.contains("**Bravo**"), "how each is: {text}");
    let bravo = pick["options"][1]["value"].as_str().unwrap().to_owned();
    let picked = w.fake.press_answer(fake::ADMIN, "huragok:power:pick", &[&bravo]);
    let picked = w.interact(picked);
    let card = w.fake.answer_to(&picked).unwrap();
    assert_eq!(card["data"]["embeds"][0]["title"], "Bravo");
    assert_eq!(labels(&card), ["Stop", "Restart", "Check for updates", "Refresh"]);
    w.nothing_refused();
}

#[test]
fn an_alert_has_a_way_to_the_server_card_and_a_moderator_sees_it_without_the_power_buttons() {
    let mut w = World::with(&[("feed.alerts.enabled", "true"), ("feed.servers.enabled", "true"), ("channels.huragok-logs", "\"4003\""), ("commands.enabled", "true")]);
    w.up = vec![(ALPHA, false), (BRAVO, true)];
    w.server(ALPHA, "server.crashed", serde_json::json!({"why": "exit code 3"}));
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets WHERE kind = 'alerts-crashed'");
    let alert = w.card(ticket);
    assert!(Fake::buttons_of(&alert).contains(&"server".to_owned()), "{:?}", Fake::buttons_of(&alert));
    let by_mod = w.fake.press(fake::MOD, &alert.id, &format!("huragok:t:{ticket}:server"));
    let by_mod = w.interact(by_mod);
    let seen = w.fake.answer_to(&by_mod).unwrap();
    assert_eq!(seen["data"]["flags"], 64, "seen by them alone");
    assert_eq!(seen["data"]["embeds"][0]["title"], "Alpha");
    assert_eq!(labels(&seen), ["Check for updates", "Refresh"], "a moderator can see why it's down, not start it (looking for updates is any staff member's)");
    let by_admin = w.fake.press(fake::ADMIN, &alert.id, &format!("huragok:t:{ticket}:server"));
    let by_admin = w.interact(by_admin);
    let seen = w.fake.answer_to(&by_admin).unwrap();
    assert_eq!(seen["data"]["flags"], 64);
    assert_eq!(labels(&seen), ["Start", "Check for updates", "Refresh"]);
    assert_eq!(w.ticket(ticket).0, "open", "looking acts on nothing");
    w.nothing_refused();
}

// ---- the leaderboards ----------------------------------------------------------------------------------------------

/// A game on Alpha with these players (id, name, kills), stored as the relay stores one.
fn game_of(w: &World, game_id: &str, players: &[(String, String, i64)]) {
    let ended = w.now();
    let parts: Vec<Value> = players
        .iter()
        .enumerate()
        .map(|(n, (player, name, kills))| {
            serde_json::json!({"id": player, "name": name, "team": n % 2, "place": n + 1, "score": kills, "kills": kills, "deaths": 1, "assists": 0, "betrayals": 0,
                               "suicides": 0, "headshots": 0, "best_streak": kills, "time_played": 600, "quit": false, "medals": {}})
        })
        .collect();
    let report = serde_json::json!({"protocol": 1, "game_id": game_id, "server_name": "Alpha", "map": "guardian", "map_title": "Guardian", "variant": "Team Slayer",
                                    "mode": "Slayer", "team_game": true, "ranked": true, "started_at": ended - 600, "ended_at": ended, "team_scores": {"0": 50, "1": 41}, "players": parts});
    let game = stats::report::read_game(&report, &stats::report::live_id).expect("a game");
    stats::store::store(w.db.conn(), Some(ALPHA), &game, ended).unwrap().expect("a new game");
}

fn stats_on(more: &[(&str, &str)]) -> World {
    let mut all = vec![("stats.enabled", "true"), ("commands.enabled", "true"), ("stats.min_games", "1")];
    all.extend_from_slice(more);
    World::with(&all)
}

#[test]
fn a_board_of_25_long_names_or_a_long_map_typed_in_fits_discord() {
    let mut w = stats_on(&[("stats.rows", "25")]);
    let players: Vec<(String, String, i64)> = (0..25).map(|n| (format!("{n:02}{}", "e".repeat(62)), format!("{}_{n:02}", "*_~`|".repeat(24)), 30 - n as i64)).collect();
    game_of(&w, "g-long", &players);
    let asked = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills")]);
    let asked = w.interact(asked);
    let board = w.fake.answer_to(&asked).unwrap();
    let embed = &board["data"]["embeds"][0];
    assert!(embed["description"].as_str().unwrap().chars().count() <= 4096 && embed["description"].as_str().unwrap().contains("**1.**"), "{embed}");
    let long = "x".repeat(300);
    let asked = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills"), ("map", &long)]);
    let asked = w.interact(asked);
    let board = w.fake.answer_to(&asked).unwrap_or_else(|| panic!("{:?}", w.fake.refused));
    assert!(board["data"]["embeds"][0]["title"].as_str().unwrap().chars().count() <= 256);
    w.nothing_refused();
}

#[test]
fn kept_boards_stay_while_discord_isnt_read() {
    let mut w = stats_on(&[("leaderboards.enabled", "true"), ("leaderboards.channel", "\"general\""), ("leaderboards.boards", "[\"kills all\", \"red-blue\"]")]);
    game_of(&w, "g-1", &[(id('a'), "Alpha".into(), 12), (id('b'), "Bravo".into(), 3)]);
    w.advance(3);
    let kept: Vec<String> = w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect();
    assert_eq!(kept.len(), 2, "both boards, in the channel named");
    // Huragok starts again, and the bot signs in before Discord has said what's there (here: not yet in its Discord)
    w.fake.joined = false;
    w.bot = discord::Bot::new();
    let clock = w.clock();
    w.bot.boot(&Cx { db: w.db.conn(), clock });
    w.settle();
    w.advance(600);
    assert!(!w.fake.requests.iter().any(|(method, _)| method == "DELETE"), "nothing taken down meanwhile");
    // And once it's read: the same boards, kept
    w.fake.joined = true;
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    w.advance(3);
    assert!(!w.fake.requests.iter().any(|(method, _)| method == "DELETE"));
    assert_eq!(w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect::<Vec<_>>(), kept);
    w.nothing_refused();
}

#[test]
fn stats_can_answer_for_everyone() {
    let mut w = stats_on(&[]);
    game_of(&w, "g-1", &[(id('a'), "Alpha".into(), 12), (id('b'), "Bravo".into(), 3)]);
    let asked = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills")]);
    let asked = w.interact(asked);
    assert_eq!(w.fake.answer_to(&asked).unwrap()["data"]["flags"], 64, "private, the default");
    w.set("stats.private", "false");
    let asked = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills")]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert!(answer["data"]["flags"].as_u64().unwrap_or(0) & 64 == 0, "for the channel: {answer}");
    w.nothing_refused();
}

#[test]
fn cards_from_before_the_list_was_kept_are_taken_as_they_are() {
    let mut w = on_the_board();
    let before: Vec<String> = w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect();
    // A board kept by a version that didn't keep its list
    w.db.conn().execute("DELETE FROM discord_posts WHERE key = 'board:list'", []).unwrap();
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.advance(125);
    assert!(!w.fake.requests.iter().any(|(method, _)| method == "DELETE"), "the right cards: kept");
    assert_eq!(w.fake.in_channel(fake::PUBLIC).iter().map(|m| m.id.clone()).collect::<Vec<_>>(), before, "edited in place");
    assert_eq!(board_list(&w)["keys"], serde_json::json!([format!("board:{ALPHA}"), format!("board:{BRAVO}")]));
    w.nothing_refused();
}

// ---- what Huragok's readers show unverified (D31) ---------------------------------------------------------------------

#[test]
fn a_servers_cards_mark_its_unverified_readers_and_its_game_as_the_window_does() {
    // Approved 2 December 2026, E1's second point: the same truth everywhere, in the window's words
    let mut w = World::with(&[("status.board.enabled", "true"), ("status.board.channel", "\"4002\""), ("status.board.all_servers", "true")]);
    w.advance(2);
    w.unverified.push((ALPHA, "unverified: console, warning checks".into(), true));
    w.advance(121); // the board's next edit
    let posts = w.fake.in_channel(fake::PUBLIC);
    let card = |title: &str| posts.iter().find(|p| p.body["embeds"][0]["title"] == title).map(|p| Fake::text_of(p)).unwrap_or_default();
    let alpha = card("Alpha");
    assert!(alpha.contains("unverified: console, warning checks"), "its readers, as its row says them: {alpha}");
    assert!(alpha.contains("Map: Guardian\n") && alpha.contains("Mode: Slayer (unverified)"), "its game marked once: {alpha}");
    let bravo = card("Bravo");
    assert!(!bravo.contains("unverified"), "a server whose readers are verified says nothing: {bravo}");
    let all = card("Servers");
    assert!(all.contains("**Alpha** 0/16 Guardian · Slayer (unverified) · unverified: console, warning checks"), "{all}");
    assert!(!all.lines().any(|line| line.contains("**Bravo**") && line.contains("unverified")), "{all}");
    // Readers unverified that don't tell its game: the readers said, the game not marked
    w.unverified = vec![(ALPHA, "unverified: dedicated.toml".into(), false)];
    w.advance(121);
    let posts = w.fake.in_channel(fake::PUBLIC);
    let alpha = posts.iter().find(|p| p.body["embeds"][0]["title"] == "Alpha").map(|p| Fake::text_of(p)).unwrap();
    assert!(alpha.contains("unverified: dedicated.toml") && alpha.contains("Mode: Slayer\n") && !alpha.contains("(unverified)"), "{alpha}");
    // The server's own card (/server) says it too
    let mut w = powered_world();
    w.unverified.push((ALPHA, "unverified: console".into(), true));
    w.advance(1);
    let asked = w.fake.slash(fake::ADMIN, "server", None, &[("server", "Alpha")]);
    let asked = w.interact(asked);
    let card = w.fake.answer_to(&asked).unwrap();
    let description = card["data"]["embeds"][0]["description"].as_str().unwrap_or("").to_owned();
    assert!(description.contains("Slayer on Guardian (unverified)") && description.contains("\nunverified: console"), "{description}");
    w.nothing_refused();
}
