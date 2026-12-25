//! Sides (the second half): a player's own team, Red or Blue, and Huragok putting them on it. The Python version's
//! `sides.py` (decided 3 November 2026).
//!
//! - **Choosing**: members and up (each command's row of `command_ranks`, its own default member), `!side red` in game
//!   or `/side` here (as their linked player). Choosing switches it on for them; `!togglesides` (`/togglesides`)
//!   switches it off or on again, for them alone.
//! - **Putting them there**: as a round of a team game is played (the game starts, someone joins), each player with
//!   a side on who's on the other team is moved with the console's `team` command, one move every 2.5 s (the game
//!   waits about 2 s between a player's team changes), never while a `!respawn` is under way. **No move ever empties a
//!   team**, even for a moment. Two who'd each rather be on the other's team swap, the move from the bigger team
//!   first; with one player on each team they can't. Anyone else moves only while the team they join has at most
//!   `[sides] most_apart` (2) more players than the one they leave, whoever joined first first. A move that can't be
//!   made now is tried again as someone joins. A move's answer only says it's on its way, so the next waits until it
//!   shows; one that never shows drops the rest of its plan (a swap's second half would empty a team). Someone seen
//!   on their side who then switches by themselves is left alone for the rest of the game, unless it's forced.
//! - **The season**: `lock_for_season` holds a side chosen in the season until it ends (`force_for_season`: and
//!   `!togglesides` can't switch it off); `reset_at_season_end` clears every side when a season ends.
//! - **Its roles**: `[sides] roles` gives a linked member the side's role (`red_role`, `blue_role`), with role sync.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::json;

use crate::bot::{Bot, Cx, Effect};
use crate::clean::clean;
use crate::model::Interaction;

/// The two sides.
pub const SIDES: [&str; 2] = ["red", "blue"];
/// Between one move and the next.
const MOVE_GAP: Duration = Duration::from_millis(2500);
/// A placement's moves at most.
const MOST_MOVES: usize = 16;

fn other(side: &str) -> &'static str {
    if side == "red" { "blue" } else { "red" }
}

/// (player, the team to move them to), in the order to send them. `teams`: everyone on now and their team; `wanted`:
/// (player, their side) with their side on, whoever joined first first. No move leaves a team empty, even for a
/// moment (a swap's second half refused would start a game with a team empty).
pub fn moves(teams: &[(String, String)], wanted: &[(String, String)], most_apart: i64) -> Vec<(String, String)> {
    const LEAST: i64 = 2;
    let team_of = |p: &str| teams.iter().find(|(id, _)| id == p).map(|(_, t)| t.as_str());
    let mut count: HashMap<&str, i64> = SIDES.iter().map(|s| (*s, teams.iter().filter(|(_, t)| t == s).count() as i64)).collect();
    let mut to: HashMap<&str, Vec<String>> = SIDES
        .iter()
        .map(|side| (*side, wanted.iter().filter(|(p, chose)| chose == side && team_of(p) == Some(other(side))).map(|(p, _)| p.clone()).collect()))
        .collect();
    let mut found = Vec::new();
    while !to["red"].is_empty() && !to["blue"].is_empty() {
        // A swap leaves the numbers as they were: the move from the bigger team first
        let first = if count["blue"] >= count["red"] { "red" } else { "blue" };
        if count[other(first)] < LEAST {
            break; // one each: either move first would empty a team
        }
        let a = to.get_mut(first).map(|v| v.remove(0)).unwrap_or_default();
        let b = to.get_mut(other(first)).map(|v| v.remove(0)).unwrap_or_default();
        found.push((a, first.to_owned()));
        found.push((b, other(first).to_owned()));
    }
    for side in SIDES {
        let leaving = other(side);
        for player in to[side].clone() {
            if count[leaving] >= LEAST && (count[side] + 1) - (count[leaving] - 1) <= most_apart {
                found.push((player, side.to_owned()));
                *count.entry(side).or_default() += 1;
                *count.entry(leaving).or_default() -= 1;
            }
        }
    }
    found
}

impl Bot {
    /// Sides are on here.
    pub(crate) fn sides_on(&self) -> bool {
        self.settings.on("sides.enabled") && self.settings.mode() == "bot"
    }

    /// A player's side and whether being put on it is on: (side, on, chosen when).
    fn side_of(&self, cx: &Cx<'_>, player: &str) -> Option<(String, bool, i64)> {
        cx.db
            .query_row("SELECT s.side, s.forced, s.time FROM sides s JOIN players p ON p.id = s.player WHERE p.player_id = ?1", [player.to_lowercase()], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?)))
            .ok()
    }

    /// The side they're held to until the season ends (`lock_for_season`, chosen while it runs), or "".
    fn locked_to(&self, cx: &Cx<'_>, player: &str) -> String {
        if !self.settings.on("sides.lock_for_season") {
            return String::new();
        }
        let Some(season) = stats::seasons::current(cx.db).ok().flatten() else { return String::new() };
        match self.side_of(cx, player) {
            Some((side, _, at)) if at >= season.started => side,
            _ => String::new(),
        }
    }

    /// Their side chosen, being put on it switched on; or (`""`) none.
    fn choose_side(&mut self, cx: &Cx<'_>, player: &str, name: &str, side: &str) -> String {
        let locked = self.locked_to(cx, player);
        if !locked.is_empty() && locked != side {
            return format!("You're on {} until the season ends.", titled(&locked));
        }
        let Some(key) = crate::store::player_key(cx.db, player, name, cx.clock.wall) else { return "That didn't go through: try again.".to_owned() };
        let _ = cx.db.execute(
            "INSERT INTO sides (player, side, forced, time) VALUES (?1, ?2, 1, ?3) ON CONFLICT (player) DO UPDATE SET side = excluded.side, forced = 1, time = excluded.time",
            db::rusqlite::params![key, side, cx.clock.wall],
        );
        self.roles_due = true;
        // Put there now, if a round's being played where they are
        for (server, _, _) in self.on_now(player) {
            self.place_sides(cx, server);
        }
        format!("You fight for {} now: you're put on that team as each game goes.", titled(side))
    }

    fn toggle_sides(&mut self, cx: &Cx<'_>, player: &str) -> String {
        let Some((side, on, _)) = self.side_of(cx, player) else { return "You haven't chosen a side: `!side red` or `!side blue`.".to_owned() };
        if on && self.settings.on("sides.force_for_season") && !self.locked_to(cx, player).is_empty() {
            return format!("You're held to {} until the season ends.", titled(&side));
        }
        let _ = cx.db.execute("UPDATE sides SET forced = ?2 WHERE player = (SELECT id FROM players WHERE player_id = ?1)", db::rusqlite::params![player.to_lowercase(), i64::from(!on)]);
        if on { format!("You're not put on {} any more (`!togglesides` again to be).", titled(&side)) } else { format!("You're put on {} again.", titled(&side)) }
    }

    /// Why someone of this rank may not use `!side` or `!togglesides` (`None` when they may): the command's row of
    /// `command_ranks`, else its own default (`bot::BOT_COMMANDS`: members); `off` is off. Until the audit of 4
    /// December 2026 both ways in checked a fixed "member and up", so the host's row did nothing from Discord, and
    /// lowering it did nothing in game either.
    fn side_refused(&self, cx: &Cx<'_>, rank: vergil::Rank, name: &str) -> Option<String> {
        let set = vergil::Book::new(cx.db).command_ranks().ok().and_then(|ranks| ranks.get(name).copied());
        let needed = match set {
            Some(vergil::rank::Needs::Off) => return Some(format!("!{name} is switched off here.")),
            Some(vergil::rank::Needs::Rank(needed)) => needed,
            None => crate::bot::BOT_COMMANDS.iter().find(|c| c.name == name).map_or(vergil::Rank::Member, |c| c.rank),
        };
        (rank < needed).then(|| if needed == vergil::Rank::Member { "Choosing a side is for members.".to_owned() } else { format!("!{name} is for {} and up.", needed.plural()) })
    }

    /// `!side red|blue` and `!togglesides` typed in game.
    pub(crate) fn side_in_game(&mut self, cx: &Cx<'_>, ask: &vergil::BotAsk) -> String {
        if !self.sides_on() {
            return String::new();
        }
        if let Some(why) = self.side_refused(cx, ask.rank, &ask.word) {
            return why;
        }
        if ask.word == "togglesides" {
            return self.toggle_sides(cx, &ask.id);
        }
        let side = ask.rest.trim().to_lowercase();
        if !SIDES.contains(&side.as_str()) {
            return match self.side_of(cx, &ask.id) {
                Some((side, on, _)) => format!("You fight for {}{}. `!side red` or `!side blue` to change it.", titled(&side), if on { "" } else { " (not put there: `!togglesides`)" }),
                None => "`!side red` or `!side blue`: you're put on that team as each game goes.".to_owned(),
            };
        }
        self.choose_side(cx, &ask.id, &ask.name, &side)
    }

    /// `/side red|blue` and `/togglesides`, as the member's linked player.
    pub(crate) fn side_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.sides_on() {
            self.answer(cx, i, "Sides aren't switched on here.", None);
            return;
        }
        let Some((player, name)) = crate::links::player_of(cx.db, &i.who().id()) else {
            self.answer(cx, i, "Link your player first: type **!link** in game.", None);
            return;
        };
        let rank = vergil::Book::new(cx.db).rank_by_id(&player).unwrap_or(vergil::Rank::Player);
        if let Some(why) = self.side_refused(cx, rank, &i.name()) {
            self.answer(cx, i, &why, None);
            return;
        }
        let text = if i.name() == "togglesides" { self.toggle_sides(cx, &player) } else { self.choose_side(cx, &player, &name, &i.option("side").to_lowercase()) };
        self.done_answer(cx, i, &text);
    }

    /// A round under way on a server (it started, or someone joined): the moves it needs, queued one every 2.5 s.
    pub(crate) fn place_sides(&mut self, cx: &Cx<'_>, server: i64) {
        if !self.sides_on() || !self.games.contains_key(&server) {
            return;
        }
        let Some(now) = self.servers.get(&server) else { return };
        let teams: Vec<(String, String)> = now.players.iter().filter(|p| SIDES.contains(&p.team.as_str())).map(|p| (p.id.clone(), p.team.clone())).collect();
        if teams.iter().all(|(_, t)| t == "red") || teams.iter().all(|(_, t)| t == "blue") || now.players.iter().any(|p| !p.team.is_empty() && !SIDES.contains(&p.team.as_str())) {
            return; // not a two-team game (free for all, a third team): nobody's moved
        }
        let on: Vec<(String, String)> = now.players.iter().map(|p| (p.id.clone(), p.team.clone())).collect();
        let game = self.games.get(&server).copied().unwrap_or_default();
        if self.sides_seen.get(&server).is_none_or(|(started, _)| *started != game) {
            self.sides_seen.insert(server, (game, std::collections::HashSet::new()));
        }
        let forcing = self.settings.on("sides.force_for_season");
        let mut wanted = Vec::new();
        for (id, team) in on {
            let Some((side, true, _)) = self.side_of(cx, &id) else { continue };
            let seen = self.sides_seen.get_mut(&server).map(|(_, seen)| seen);
            if team == side {
                seen.map(|s| s.insert(id));
                continue;
            }
            // On their side earlier this game and switched by themselves: theirs to choose, unless it's forced
            if seen.is_some_and(|s| s.contains(&id)) && !(forcing && self.locked_to(cx, &id) == side) {
                continue;
            }
            wanted.push((id, side));
        }
        let most_apart = self.settings.get("sides.most_apart").as_i64().unwrap_or(2).clamp(1, 8);
        let planned: Vec<(String, String)> = moves(&teams, &wanted, most_apart).into_iter().take(MOST_MOVES).collect();
        let queue = self.side_moves.entry(server).or_default();
        for (player, team) in planned {
            if !queue.iter().any(|(p, _)| *p == player) {
                queue.push_back((player, team));
            }
        }
    }

    /// Once a tick: each round under way looked at every 5 s (someone joined, a move that couldn't be made then),
    /// the next move of each server's queue sent when its gap is over, and a player told once their move shows.
    pub(crate) fn sides_tick(&mut self, cx: &Cx<'_>) {
        if !self.sides_on() {
            return;
        }
        let playing: Vec<i64> = self.games.keys().copied().collect();
        for server in playing {
            if self.sides_looked.get(&server).is_none_or(|at| cx.clock.mono.duration_since(*at) >= Duration::from_secs(5)) {
                self.sides_looked.insert(server, cx.clock.mono);
                self.place_sides(cx, server);
            }
        }
        let sent: Vec<((i64, String), (String, std::time::Instant))> = self.side_sent.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for ((server, player), (team, at)) in sent {
            let shows = self.servers.get(&server).and_then(|s| s.players.iter().find(|p| p.id == player)).is_some_and(|p| p.team == team);
            if shows {
                self.side_sent.remove(&(server, player.clone()));
                self.out.push(Effect::Tell { server, player, text: format!("You're on {} team: your side.", titled(&team)) });
            } else if cx.clock.mono.duration_since(at) > Duration::from_secs(10) {
                // It didn't go: never told it did, and the rest planned with it dropped (a swap's second half would
                // empty a team); looked at again, from the teams as they are, at the next look
                self.side_sent.remove(&(server, player));
                self.side_moves.remove(&server);
            }
        }
        let servers: Vec<i64> = self.side_moves.keys().copied().collect();
        for server in servers {
            if self.side_moved.get(&server).is_some_and(|at| cx.clock.mono.duration_since(*at) < MOVE_GAP) {
                continue;
            }
            if self.side_sent.keys().any(|(s, _)| *s == server) {
                continue; // a move's answer only says it's on its way: the next waits until it shows
            }
            let Some((player, team)) = self.side_moves.get_mut(&server).and_then(std::collections::VecDeque::pop_front) else { continue };
            let still = self.servers.get(&server).and_then(|s| s.players.iter().find(|p| p.id == player)).is_some_and(|p| p.team != team);
            if still && self.games.contains_key(&server) {
                self.side_moved.insert(server, cx.clock.mono);
                self.out.push(Effect::Team { server, player: player.clone(), team: team.clone() });
                self.side_sent.insert((server, player), (team, cx.clock.mono));
            }
        }
        self.side_moves.retain(|_, q| !q.is_empty());
    }

    /// A season's over: with `reset_at_season_end`, every side cleared, to be chosen again.
    pub(crate) fn sides_season_over(&mut self, cx: &Cx<'_>) {
        if self.settings.on("sides.reset_at_season_end") {
            let gone = cx.db.execute("DELETE FROM sides", []).unwrap_or(0);
            self.roles_due = true;
            if gone > 0 {
                self.log(crate::bot::Level::Info, format!("The season's over: {gone} side{} cleared, to be chosen again", if gone == 1 { "" } else { "s" }));
            }
        }
    }

    /// The side a member's role says they should wear, by their linked player's side (`[sides] roles`).
    pub(crate) fn side_role_of(&self, cx: &Cx<'_>, member: &str) -> Option<String> {
        if !self.settings.on("sides.roles") || !self.sides_on() {
            return None;
        }
        let (player, _) = crate::links::player_of(cx.db, member)?;
        self.side_of(cx, &player).map(|(side, _, _)| side)
    }

    /// `/side`'s and `/togglesides`'s registration.
    pub(crate) fn side_commands(&self) -> Vec<serde_json::Value> {
        if !self.settings.on("sides.enabled") {
            return Vec::new();
        }
        vec![
            json!({"type": 1, "name": "side", "description": "Your team in every game: Red or Blue (members, linked)", "options": [{"type": 3, "name": "side", "description": "Red or Blue", "required": true, "choices": [{"name": "Red", "value": "red"}, {"name": "Blue", "value": "blue"}]}]}),
            json!({"type": 1, "name": "togglesides", "description": "Being put on your side, off or on again"}),
        ]
    }
}

fn titled(side: &str) -> String {
    clean(&format!("{}{}", side[..1.min(side.len())].to_uppercase(), &side[1.min(side.len())..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    #[test]
    fn moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart() {
        // One each: neither can move, not even a swap
        assert!(moves(&on(&[("a", "red"), ("b", "blue")]), &on(&[("a", "blue"), ("b", "red")]), 2).is_empty());
        // Two who'd rather be on each other's team swap, the move from the bigger team first
        let found = moves(&on(&[("a", "red"), ("b", "red"), ("c", "blue"), ("d", "blue"), ("e", "blue")]), &on(&[("c", "red"), ("a", "blue")]), 2);
        assert_eq!(found, on(&[("c", "red"), ("a", "blue")]));
        // Anyone else moves only while the team they join has at most most_apart more than the one they leave
        let found = moves(&on(&[("a", "red"), ("b", "red"), ("c", "blue"), ("d", "blue")]), &on(&[("a", "blue"), ("b", "blue")]), 2);
        assert_eq!(found, on(&[("a", "blue")]), "a second would leave red with none... and 4 against 0");
        // On their side already: nothing
        assert!(moves(&on(&[("a", "red"), ("b", "blue")]), &on(&[("a", "red")]), 2).is_empty());
    }
}
