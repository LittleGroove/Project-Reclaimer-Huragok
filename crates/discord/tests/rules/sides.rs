//! Sides: a member's own team, chosen in game or here, and Huragok putting them on it as a round is played, never
//! emptying a team, one move at a time, told only once it shows; cleared when a season ends if the host says so.
//! The Python version's test_host_calls_sides.py, test_audit_0_6_1_sides.py and the Sides half of
//! test_seasons_and_sides.py.

use discord::fake;
use serde_json::json;

use crate::world::*;

fn sides_world(more: &[(&str, &str)]) -> World {
    let mut all = vec![("sides.enabled", "true"), ("commands.enabled", "true")];
    all.extend_from_slice(more);
    let mut w = World::with(&all);
    for (n, (c, team)) in [('a', "red"), ('b', "red"), ('c', "blue"), ('d', "blue")].into_iter().enumerate() {
        w.join(ALPHA, n as u32 + 1, &format!("P{c}"), &id(c));
        w.teams.push((id(c), team.to_owned()));
    }
    w
}

#[test]
fn a_member_chooses_a_side_in_game_and_is_put_on_it_as_the_round_is_played_and_told_once_it_shows() {
    let mut w = sides_world(&[]);
    w.rank(&id('a'), "Pa", "member");
    w.chat(ALPHA, &id('b'), "!side blue");
    w.advance(1);
    assert!(w.tells_to(&id('b')).contains("for members"), "{}", w.tells_to(&id('b')));
    w.chat(ALPHA, &id('a'), "!side blue");
    w.advance(1);
    assert!(w.tells_to(&id('a')).contains("You fight for Blue"), "{}", w.tells_to(&id('a')));
    assert!(w.moved.is_empty(), "no round under way: nobody's moved yet");
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
    w.advance(4);
    assert_eq!(w.moved, vec![(ALPHA, id('a'), "blue".to_owned())]);
    assert!(w.tells_to(&id('a')).contains("You're on Blue team: your side."), "told once it shows: {}", w.tells_to(&id('a')));
    // On their side now: never moved again
    w.advance(12);
    assert_eq!(w.moved.len(), 1);
    // Switched off for them alone
    w.chat(ALPHA, &id('a'), "!togglesides");
    w.advance(1);
    assert!(w.tells_to(&id('a')).contains("not put on Blue any more"));
    assert_eq!(w.count("SELECT forced FROM sides"), 0);
}

#[test]
fn a_move_that_would_empty_a_team_waits_and_a_free_for_all_moves_nobody() {
    let mut w = World::with(&[("sides.enabled", "true"), ("commands.enabled", "true")]);
    w.join(ALPHA, 1, "Pa", &id('a'));
    w.join(ALPHA, 2, "Pc", &id('c'));
    w.teams = vec![(id('a'), "red".into()), (id('c'), "blue".into())];
    w.rank(&id('a'), "Pa", "member");
    w.chat(ALPHA, &id('a'), "!side blue");
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Team Slayer"}));
    w.advance(12);
    assert!(w.moved.is_empty(), "one on each team: moving would end the game");
    // Someone joins red: now the move can be made
    w.join(ALPHA, 3, "Pb", &id('b'));
    w.teams.push((id('b'), "red".into()));
    w.advance(6);
    assert_eq!(w.moved, vec![(ALPHA, id('a'), "blue".to_owned())], "tried again as someone joined");
    // A free for all: nobody's moved
    let mut w = World::with(&[("sides.enabled", "true")]);
    w.join(ALPHA, 1, "Pa", &id('a'));
    w.join(ALPHA, 2, "Pc", &id('c'));
    w.rank(&id('a'), "Pa", "member");
    w.chat(ALPHA, &id('a'), "!side blue");
    w.console(ALPHA, "phase", json!({"phase": "playing", "map": "Guardian", "mode": "Slayer"}));
    w.advance(12);
    assert!(w.moved.is_empty());
}

#[test]
fn a_linked_member_chooses_here_and_a_season_ending_clears_every_side_when_the_host_says_so() {
    let mut w = sides_world(&[("sides.reset_at_season_end", "true"), ("link.enabled", "true")]);
    w.rank(&id('c'), "Pc", "member");
    let key: i64 = w.db.conn().query_row("SELECT id FROM players WHERE player_id = ?1", [id('c')], |r| r.get(0)).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, shown, names, time, by_name) VALUES (?1, ?2, NULL, '{}', 0, 'code')", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    let chose = w.fake.slash(fake::PLAYER, "side", None, &[("side", "red")]);
    let chose = w.interact(chose);
    assert!(w.fake.answer_text(&chose).contains("You fight for Red"), "{}", w.fake.answer_text(&chose));
    assert_eq!(w.count("SELECT COUNT(*) FROM sides WHERE side = 'red'"), 1);
    let stranger = w.fake.slash(fake::MOD, "side", None, &[("side", "red")]);
    let stranger = w.interact(stranger);
    assert!(w.fake.answer_text(&stranger).contains("Link your player first"));
    stats::seasons::start(w.db.conn(), "One", None, "Host", w.now()).unwrap();
    w.advance(3);
    stats::seasons::end(w.db.conn(), "Host", w.now()).unwrap();
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM sides"), 0, "cleared, to be chosen again");
}

#[test]
fn who_may_choose_a_side_is_its_row_of_command_ranks_here_and_in_game() {
    // The audit of 4 December 2026: /side and /togglesides checked a fixed "member and up", whatever the host's row said
    let mut w = sides_world(&[("link.enabled", "true")]);
    w.rank(&id('c'), "Pc", "member");
    let key: i64 = w.db.conn().query_row("SELECT id FROM players WHERE player_id = ?1", [id('c')], |r| r.get(0)).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, shown, names, time, by_name) VALUES (?1, ?2, NULL, '{}', 0, 'code')", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    // Switched off by the host: off from Discord too
    w.db.conn().execute("INSERT INTO command_ranks VALUES ('side', 'off'), ('togglesides', 'admin')", []).unwrap();
    let chose = w.fake.slash(fake::PLAYER, "side", None, &[("side", "red")]);
    let chose = w.interact(chose);
    assert!(w.fake.answer_text(&chose).contains("!side is switched off here."), "{}", w.fake.answer_text(&chose));
    let toggled = w.fake.slash(fake::PLAYER, "togglesides", None, &[]);
    let toggled = w.interact(toggled);
    assert!(w.fake.answer_text(&toggled).contains("!togglesides is for admins and up."), "{}", w.fake.answer_text(&toggled));
    assert_eq!(w.count("SELECT COUNT(*) FROM sides"), 0);
    // Given to everyone: a player with no rank chooses, here and in game
    w.db.conn().execute("UPDATE command_ranks SET rank = 'everyone' WHERE command = 'side'", []).unwrap();
    w.db.conn().execute("DELETE FROM ranks WHERE player = ?1", [key]).unwrap();
    let chose = w.fake.slash(fake::PLAYER, "side", None, &[("side", "red")]);
    let chose = w.interact(chose);
    assert!(w.fake.answer_text(&chose).contains("You fight for Red"), "{}", w.fake.answer_text(&chose));
    w.chat(ALPHA, &id('b'), "!side blue");
    w.advance(1);
    assert!(w.tells_to(&id('b')).contains("You fight for Blue"), "{}", w.tells_to(&id('b')));
    assert_eq!(w.count("SELECT COUNT(*) FROM sides"), 2);
}

#[test]
fn a_linked_member_wears_their_sides_role_and_a_leader_their_boards_top_role() {
    let mut w = World::with(&[
        ("roles.sync", "true"),
        ("link.enabled", "true"),
        ("sides.enabled", "true"),
        ("sides.roles", "true"),
        ("sides.red_role", "\"5005\""),
        ("stats.min_games", "1"),
        ("roles.top_roles", "true"),
        ("roles.top", "{\"kills all\": \"5006\"}"),
    ]);
    // Roles of their own: a rank's role as a top role would make a leader staff, so it waits
    for (role, name) in [("5005", "Red"), ("5006", "Top Fragger")] {
        w.fake.roles.push(json!({"id": role, "name": name, "position": 1, "permissions": "0", "managed": false, "color": 0, "hoist": false, "mentionable": false, "flags": 0}));
    }
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    let key = vergil::Book::new(w.db.conn()).player_key(&id('d'), "Dee", WALL0).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, ?2, 0)", db::rusqlite::params![key, fake::PLAYER]).unwrap();
    w.db.conn().execute("INSERT INTO sides (player, side, forced, time) VALUES (?1, 'red', 1, 0)", [key]).unwrap();
    // Dee tops the kills board
    let report = json!({"protocol": 1, "game_id": "g-top", "server_name": "Alpha", "map": "guardian", "map_title": "Guardian", "variant": "Team Slayer", "mode": "Slayer",
        "team_game": true, "ranked": true, "started_at": WALL0 - 600, "ended_at": WALL0, "team_scores": {"0": 5, "1": 1},
        "players": [{"id": id('d'), "name": "Dee", "team": 0, "place": 1, "score": 5, "kills": 5, "deaths": 1, "assists": 0, "betrayals": 0, "suicides": 0, "headshots": 0, "best_streak": 5, "time_played": 600, "quit": false}]});
    let game = stats::report::read_game(&report, &stats::report::live_id).unwrap();
    stats::store::store(w.db.conn(), Some(ALPHA), &game, WALL0).unwrap();
    w.jump(15 * 60 + 1);
    w.advance(8);
    let given: Vec<String> = w.fake.role_changes.iter().filter(|(m, who, _)| m == "PUT" && who == fake::PLAYER).map(|(_, _, r)| r.clone()).collect();
    assert!(given.contains(&"5005".to_owned()), "Red's role: {given:?}");
    assert!(given.contains(&"5006".to_owned()), "the kills board's top role: {given:?}");
}
