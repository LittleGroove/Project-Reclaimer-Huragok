//! The stats in Discord: a finished game's Carnage Report with its kill feed as a file (D21), /stats and /leaderboard,
//! the boards kept in their channel, a season begun and over, and names shown as players chose or hidden as Vergil
//! would. The Python version's test_standings.py, test_seasons_and_sides.py (the stats' half) and
//! test_audit_0_6_1_show.py.

use db::rusqlite::params;
use discord::fake::{self, Fake};
use serde_json::{Value, json};

use crate::world::*;

/// One player's part in a game, as a server reports it.
fn part(player: &str, name: &str, team: i64, place: i64, kills: i64) -> Value {
    json!({"id": player, "name": name, "team": team, "place": place, "score": kills, "kills": kills, "deaths": 1,
           "assists": 0, "betrayals": 0, "suicides": 0, "headshots": 0, "best_streak": kills, "time_played": 600,
           "quit": false, "medals": if kills >= 10 { json!({"killtacular": 1, "double_kill": 2}) } else { json!({}) }})
}

/// A game reported and stored, as the relay stores one: its id.
fn play(w: &World, game_id: &str, parts: Vec<Value>, red: i64, blue: i64) -> i64 {
    let ended = w.now();
    let report = json!({"protocol": 1, "game_id": game_id, "server_name": "Alpha", "map": "guardian", "map_title": "Guardian",
                        "variant": "Team Slayer", "mode": "Slayer", "team_game": true, "ranked": true,
                        "started_at": ended - 600, "ended_at": ended, "team_scores": {"0": red, "1": blue}, "players": parts});
    let game = stats::report::read_game(&report, &stats::report::live_id).expect("a game");
    stats::store::store(w.db.conn(), Some(ALPHA), &game, ended).unwrap().expect("a new game")
}

fn alpha_beats_bravo(w: &World, game_id: &str) -> i64 {
    play(w, game_id, vec![part(&id('a'), "Alpha", 0, 1, 12), part(&id('b'), "Bravo", 1, 2, 3)], 50, 41)
}

fn stats_world(more: &[(&str, &str)]) -> World {
    let mut all = vec![("stats.enabled", "true"), ("commands.enabled", "true"), ("feed.games.enabled", "true"), ("channels.games", "\"4002\""), ("stats.min_games", "1")];
    all.extend_from_slice(more);
    World::with(&all)
}

#[test]
fn a_finished_game_is_one_carnage_report_with_its_kill_feed_as_a_file_and_a_game_of_one_isnt_news() {
    let mut w = stats_world(&[]);
    let game = alpha_beats_bravo(&w, "g-1");
    stats::kills::keep(w.db.conn(), game, &[json!([5, id('a'), "Alpha", id('b'), "Bravo", 11 + 64]), json!([65, id('b'), "Bravo", id('a'), "Alpha", 11])], w.now()).unwrap();
    w.advance(3);
    let posts = w.posts(fake::PUBLIC);
    assert_eq!(posts.len(), 1, "{posts:?}");
    let report = &posts[0];
    assert!(report.contains("Carnage report") && report.contains("Guardian · Team Slayer") && report.contains("Red 50 – 41 Blue") && report.contains("Red wins"), "{report}");
    assert!(report.contains("Top: 1. Alpha · 12 (12/1)") && report.contains("Medals: Alpha: Killtacular"), "{report}");
    let uploads: Vec<(String, usize)> = w.fake.uploads.iter().map(|(_, _, name, size)| (name.clone(), *size)).collect();
    assert_eq!(uploads.len(), 1, "the kill feed as a file, no button: {uploads:?}");
    assert_eq!(uploads[0].0, format!("kill-feed-{game}.txt"));
    assert!(Fake::buttons_of(&w.last(fake::PUBLIC)).is_empty(), "no button sends it to whoever presses it any more");
    assert!(w.logs.iter().any(|l| l.starts_with("Discord took games-report") && l.ends_with("with 1 file")), "the proof a host's test keeps: {:?}", w.logs);
    // Only the post's channel and message are kept, never an attachment's address
    let (message, value): (Option<String>, Option<String>) = w.db.conn().query_row("SELECT message, value FROM discord_posts WHERE key = ?1", [format!("game:{game}")], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(value.as_deref(), Some(fake::PUBLIC));
    assert_eq!(message.as_deref(), Some(w.last(fake::PUBLIC).id.as_str()));
    // A game with fewer than feed.games.min_players isn't news
    play(&w, "g-alone", vec![part(&id('a'), "Alpha", 0, 1, 2)], 2, 0);
    w.advance(3);
    assert_eq!(w.posts(fake::PUBLIC).len(), 1);
    w.nothing_refused();
}

#[test]
fn a_kill_feeds_file_says_each_kills_medals_by_the_kill_that_earned_them() {
    // Decided 4 December 2026: medals go in the kill feed, not as lines of their own
    let mut w = stats_world(&[]);
    let game = alpha_beats_bravo(&w, "g-medals");
    let rows = [
        json!([40, id('a'), "Alpha", id('b'), "Bravo", 21, ["laser_kill"]]),
        json!([41, id('a'), "Alpha", id('b'), "Bravo", 21, ["double_kill", "laser_kill"]]),
        json!([65, id('b'), "Bravo", id('a'), "Alpha", 11]),
    ];
    stats::kills::keep(w.db.conn(), game, &rows, w.now()).unwrap();
    w.advance(3);
    let file = w.fake.upload_bytes.get(&format!("kill-feed-{game}.txt")).expect("its kill feed's file");
    let text = String::from_utf8_lossy(file);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines, ["00:40 Alpha > Bravo · Spartan Laser · Laser Kill", "00:41 Alpha > Bravo · Spartan Laser · Double Kill, Laser Kill", "01:05 Bravo > Alpha · Battle Rifle"]);
    w.nothing_refused();
}

/// D22: once Discord holds a game's kill feed (its post went up with the file), the database keeps its own copy 2 days;
/// a game whose post carried no kill feed (switched off) keeps its 14 days.
#[test]
fn a_kill_feed_discord_holds_is_kept_two_days_and_one_it_doesnt_its_fourteen() {
    let mut w = stats_world(&[]);
    let game = alpha_beats_bravo(&w, "g-1");
    stats::kills::keep(w.db.conn(), game, &[json!([5, id('a'), "Alpha", id('b'), "Bravo", 11])], w.now()).unwrap();
    w.advance(3);
    assert_eq!(w.fake.uploads.len(), 1);
    let posted: Option<i64> = w.db.conn().query_row("SELECT posted FROM game_kills WHERE game = ?1", params![game], |r| r.get(0)).unwrap();
    assert!(posted.is_some_and(|at| (w.now() - 3..=w.now()).contains(&at)), "Discord holds it from its post: {posted:?}");
    // Kept for a post made again in the meantime; after 2 days it's Discord's alone (the clean-up, as the service runs it)
    let kept = |w: &World| -> i64 { w.count("SELECT COUNT(*) FROM game_kills") };
    let now = w.now();
    w.db.clean_up(now + 86_400).unwrap();
    assert_eq!(kept(&w), 1, "a day on: kept");
    w.db.clean_up(now + 2 * 86_400 + 60).unwrap();
    assert_eq!(kept(&w), 0, "two days on: Discord's alone");
    // The kill feed switched off: the post carries none, and the 14 days apply
    let mut w = stats_world(&[("feed.games.kill_feed", "false")]);
    let game = alpha_beats_bravo(&w, "g-2");
    stats::kills::keep(w.db.conn(), game, &[json!([5, id('a'), "Alpha", id('b'), "Bravo", 11])], w.now()).unwrap();
    w.advance(3);
    assert_eq!(w.posts(fake::PUBLIC).len(), 1);
    assert!(w.fake.uploads.is_empty());
    let posted: Option<i64> = w.db.conn().query_row("SELECT posted FROM game_kills WHERE game = ?1", params![game], |r| r.get(0)).unwrap();
    assert_eq!(posted, None);
    let now = w.now();
    w.db.clean_up(now + 13 * 86_400).unwrap();
    assert_eq!(kept(&w), 1, "its 14 days");
    w.nothing_refused();
}

#[test]
fn stats_is_a_service_record_and_leaderboard_any_stat_period_or_season_privately() {
    let mut w = stats_world(&[]);
    alpha_beats_bravo(&w, "g-1");
    alpha_beats_bravo(&w, "g-2");
    let asked = w.fake.slash(fake::PLAYER, "stats", None, &[("player", "Alpha")]);
    let asked = w.interact(asked);
    let answer = w.fake.answer_to(&asked).unwrap();
    assert_eq!(answer["data"]["flags"], 64, "privately, as stats.private says");
    let card = &answer["data"]["embeds"][0];
    assert_eq!(card["title"], format!("Service record · Alpha {}", &id('a')[..8]));
    assert!(card["description"].as_str().unwrap().starts_with("2 games · 2 won, 0 lost (100%)"), "{card}");
    let nobody = w.fake.slash(fake::PLAYER, "stats", None, &[("player", "Nobody")]);
    let nobody = w.interact(nobody);
    assert!(w.fake.answer_text(&nobody).contains("No reported games for Nobody"));
    let mine = w.fake.slash(fake::PLAYER, "stats", None, &[]);
    let mine = w.interact(mine);
    assert!(w.fake.answer_text(&mine).contains("Whose?"), "not linked: whose?");
    let board = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills")]);
    let board = w.interact(board);
    let card = w.fake.answer_to(&board).unwrap()["data"]["embeds"][0].clone();
    let text = card["description"].as_str().unwrap();
    assert!(text.starts_with("**1.** Alpha · 24") && text.contains("**2.** Bravo · 6"), "{text}");
    let kd = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kd"), ("period", "week")]);
    let kd = w.interact(kd);
    let card = w.fake.answer_to(&kd).unwrap()["data"]["embeds"][0].clone();
    assert!(card["footer"]["text"].as_str().unwrap().starts_with("At least 1 game to be on it"), "{card}");
    assert!(card["description"].as_str().unwrap().contains("(2 games)"), "a rate says its games: {card}");
    let unknown = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "hugs")]);
    let unknown = w.interact(unknown);
    assert!(w.fake.answer_text(&unknown).contains("There's no hugs to count"));
    let past = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("season", "9")]);
    let past = w.interact(past);
    assert!(w.fake.answer_text(&past).contains("There's no season 9"));
    let rb = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "red-blue")]);
    let rb = w.interact(rb);
    let card = w.fake.answer_to(&rb).unwrap()["data"]["embeds"][0].clone();
    assert!(card["description"].as_str().unwrap().contains("All time: Red 2 – 0 Blue"), "{card}");
    // Switched off: said so
    w.set("stats.enabled", "false");
    let off = w.fake.slash(fake::PLAYER, "stats", None, &[("player", "Alpha")]);
    let off = w.interact(off);
    assert!(w.fake.answer_text(&off).contains("aren't switched on"));
    w.nothing_refused();
}

#[test]
fn the_boards_are_kept_one_message_each_edited_only_when_changed_and_one_taken_off_goes() {
    let mut w = stats_world(&[("leaderboards.enabled", "true"), ("leaderboards.channel", "\"4005\""), ("leaderboards.boards", "[\"red-blue\", \"kills all\"]"), ("leaderboards.update_minutes", "5")]);
    alpha_beats_bravo(&w, "g-1");
    w.advance(3);
    let posted = w.fake.in_channel(fake::FEED).len();
    assert_eq!(posted, 2, "one message a board");
    let first: Vec<String> = w.fake.in_channel(fake::FEED).iter().map(|p| Fake::text_of(p)).collect();
    assert!(first[0].contains("Kills") && first[1].contains("Red against Blue"), "all time's first, the season's (Red against Blue) below: {first:?}");
    let edits = |w: &World| w.fake.requests.iter().filter(|(m, p)| m == "PATCH" && p.starts_with(&format!("channels/{}/messages/", fake::FEED))).count();
    // The game came after the boards were first posted: both changed, each edited in place at its next update
    w.jump(6 * 60);
    w.advance(2);
    assert_eq!(edits(&w), 2, "both changed: each edited in place");
    w.jump(6 * 60);
    w.advance(2);
    assert_eq!(edits(&w), 2, "nothing changed since: nothing sent");
    alpha_beats_bravo(&w, "g-2");
    w.advance(2);
    assert_eq!(edits(&w), 2, "not before update_minutes");
    w.jump(6 * 60);
    w.advance(2);
    assert_eq!(edits(&w), 4);
    assert_eq!(w.fake.in_channel(fake::FEED).len(), 2, "never posted again");
    // Taken off the list: its message goes, at once (what the host changes shows as they change it)
    w.set("leaderboards.boards", "[\"kills all\"]");
    w.advance(2);
    assert_eq!(w.fake.in_channel(fake::FEED).len(), 1);
    assert!(Fake::text_of(w.fake.in_channel(fake::FEED)[0]).contains("Kills"));
    w.nothing_refused();
}

#[test]
fn a_season_begun_and_over_is_said_in_the_games_feed_with_its_score_and_leaders() {
    let mut w = stats_world(&[]);
    stats::seasons::start(w.db.conn(), "Winter", None, "Host", w.now()).unwrap();
    w.advance(3);
    let begun = w.posts(fake::PUBLIC).join("\n");
    assert!(begun.contains("Season 1 (Winter) has begun"), "{begun}");
    alpha_beats_bravo(&w, "g-1");
    w.advance(2);
    stats::seasons::end(w.db.conn(), "Host", w.now() + 1).unwrap();
    w.advance(3);
    let over = w.posts(fake::PUBLIC).join("\n");
    assert!(over.contains("is over: **Red 1 – 0 Blue**. Red takes it") || over.contains("is over: Red 1 – 0 Blue"), "{over}");
    assert!(over.contains("Most kills: Alpha · 12"), "{over}");
    w.jump(60);
    w.advance(3);
    assert_eq!(w.posts(fake::PUBLIC).iter().filter(|p| p.contains("is over")).count(), 1, "said once");
}

#[test]
fn names_show_as_players_chose_and_one_vergil_wouldnt_let_in_a_game_never_shows() {
    let mut w = stats_world(&[("link.enabled", "true")]);
    play(&w, "g-1", vec![part(&id('a'), "Alpha", 0, 1, 12), part(&id('b'), "Bravo", 1, 2, 3), part(&id('c'), "NastyWord", 1, 3, 1)], 50, 41);
    w.db.conn().execute("INSERT INTO banned_names (name, folded, by_name, time) VALUES ('nasty', 'nasty', 'Host', 0)", []).unwrap();
    let alpha: i64 = w.db.conn().query_row("SELECT id FROM players WHERE player_id = ?1", [id('a')], |r| r.get(0)).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, shown, names, time, by_name) VALUES (?1, ?2, 'both', ?3, 0, 'code')", params![alpha, fake::PLAYER, json!({"member": "Paula"}).to_string()]).unwrap();
    let board = w.fake.slash(fake::PLAYER, "leaderboard", None, &[("stat", "kills")]);
    let board = w.interact(board);
    let text = w.fake.answer_to(&board).unwrap()["data"]["embeds"][0]["description"].as_str().unwrap().to_owned();
    assert!(text.contains("Paula (Alpha)"), "as they chose when they linked: {text}");
    assert!(text.contains("(name hidden)") && !text.to_lowercase().contains("nasty"), "{text}");
    // Linked, /stats with no name is their own
    let mine = w.fake.slash(fake::PLAYER, "stats", None, &[]);
    let mine = w.interact(mine);
    assert!(w.fake.answer_to(&mine).unwrap()["data"]["embeds"][0]["title"].as_str().unwrap().contains("Paula (Alpha)"));
}

/// A film landed in a films folder, written at `at`, with its `.hash.json`.
fn film(folder: &std::path::Path, name: &str, bytes: usize, at: i64) {
    let path = folder.join(name);
    std::fs::write(&path, vec![1u8; bytes]).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at as u64)).unwrap();
    std::fs::write(folder.join(format!("{name}.hash.json")), json!({"size": bytes, "sha256": "x"}).to_string()).unwrap();
}

#[test]
fn a_games_film_goes_with_its_post_waits_a_moment_to_land_and_one_too_big_is_named_and_left_out() {
    let folder = std::env::temp_dir().join("huragok-discord-rules").join(format!("films-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut w = stats_world(&[]);
    w.films = Some(folder.display().to_string());
    w.roster();
    let game = alpha_beats_bravo(&w, "g-film");
    w.advance(3);
    assert!(w.posts(fake::PUBLIC).is_empty(), "its film may still land: the post waits");
    film(&folder, "game-0001.film", 2_000, w.now() + 2);
    w.advance(3);
    let names: Vec<String> = w.fake.uploads.iter().map(|(_, _, name, _)| name.clone()).collect();
    assert_eq!(names, vec!["game-0001.film".to_owned()], "the film goes with its post (no kill feed was kept for this one)");
    assert_eq!(w.posts(fake::PUBLIC).len(), 1);
    assert_eq!(w.count(&format!("SELECT COUNT(*) FROM discord_posts WHERE key = 'film:1:game-0001.film' AND value = '{game}'")), 1, "a film is one game's");
    // One too big for a post here: named in it, never read, the post goes
    alpha_beats_bravo(&w, "g-big");
    film(&folder, "game-0002.film", 11 * 1024 * 1024, w.now() + 1);
    w.advance(3);
    let text = w.posts(fake::PUBLIC).last().cloned().unwrap();
    assert!(text.contains("game-0002.film, 11.5 MB, is left out: a post here takes 10 MB"), "{text}");
    assert_eq!(w.fake.uploads.len(), 1);
    // None lands: after a minute and a half the post goes without one
    alpha_beats_bravo(&w, "g-none");
    w.advance(3);
    assert_eq!(w.posts(fake::PUBLIC).len(), 2, "waiting for its film");
    w.jump(90);
    w.advance(3);
    assert_eq!(w.posts(fake::PUBLIC).len(), 3);
    w.nothing_refused();
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_board_the_python_version_kept_is_taken_down_where_it_is_and_its_row_never_makes_a_bad_request() {
    let mut w = stats_world(&[("leaderboards.enabled", "true"), ("leaderboards.channel", "\"4005\""), ("leaderboards.boards", "[\"kills all\"]")]);
    // As the exporter brings the Python version's rows: the value is [channel, what it said]
    let old = w.fake.next_id();
    w.fake.messages.push(fake::Posted { id: old.clone(), channel: fake::FEED.into(), author: fake::BOT.into(), body: json!({"content": "an old board"}), edits: 0, at: w.fake.now, deleted: false, pinned: false });
    discord::store::set_post(w.db.conn(), "leaderboard:3:wins season", Some(&old), Some(&json!([fake::FEED, {"title": "Wins"}]).to_string()), 0).unwrap();
    discord::store::set_post(w.db.conn(), "leaderboard:4:kd all", Some("123"), Some("not a channel at all"), 0).unwrap();
    w.jump(16 * 60); // the next look (update_minutes)
    w.advance(3);
    assert!(w.fake.messages.iter().any(|m| m.id == old && m.deleted), "taken down where the Python version kept it");
    assert!(!w.fake.requests.iter().any(|(_, p)| p.contains("not a channel")), "a row that names no channel is only forgotten");
    assert!(!w.logs.iter().any(|l| l.contains("couldn't be made")), "{:?}", w.logs);
    assert_eq!(w.count("SELECT COUNT(*) FROM discord_posts WHERE key IN ('leaderboard:3:wins season', 'leaderboard:4:kd all')"), 0);
}

#[test]
fn a_game_on_and_over_are_cards_in_the_games_feed_and_a_finish_with_no_start_or_too_few_playing_is_nothing() {
    let mut w = stats_world(&[]);
    discord::store::set_setting(w.db.conn(), "feed.games.min_players", &json!(2), 0).unwrap();
    w.db.conn().execute("INSERT INTO discord_kinds (kind, post) VALUES ('games-started', 1) ON CONFLICT (kind) DO UPDATE SET post = 1", []).unwrap();
    w.advance(3);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.console(ALPHA, "phase", json!({"phase": "finished", "map": "Guardian", "mode": "Slayer"}));
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.advance(3);
    assert!(w.posts(fake::PUBLIC).is_empty(), "a finish with no start is nothing; one playing isn't a game worth a card");
    w.join(ALPHA, 5, "Charlie", &id('c'));
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.jump(12 * 60);
    w.console(ALPHA, "phase", json!({"phase": "finished", "map": "Guardian", "mode": "Slayer"}));
    w.advance(3);
    let posts = w.posts(fake::PUBLIC).join("\n");
    assert!(posts.contains("Guardian · Slayer · 2 playing"), "{posts}");
    assert!(posts.contains("Guardian · Slayer: over after 12 minutes · 2 played"), "{posts}");
    w.nothing_refused();
}
