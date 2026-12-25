//! Team balance (the package's D40, README's D44; P19; C2's balance once): even head-counts without pulling people out
//! of fights. Behaviour from ONI RCON's spec, `design/oni-rcon/08` (Studio templates, "Team balance"), with P19's
//! numbers and the facts Project Reclaimer 0.10.12 showed on a real server (`design/team-balance.md`). Pure: the clock
//! is passed in, the players come in as values.
//!
//! ```text
//!   let mut balance = Balancer::default();
//!   balance.look(now, &Look { seats, stage, own, hold }) -> Verdict  // Even, Holding { left }, Move { id, to, … }…
//!   balance.moved(now, &id)                                        // rests 15 s; they aren't moved again for 5 minutes
//! ```
//!
//! - **A gap of [`GAP`] held for [`HOLD`]**: the biggest team and the smallest with players differ by 2 or more, and have
//!   for 60 s (a player rejoining doesn't move anyone). Balance once acts at once on the gap ([`Look::hold`] zero:
//!   decided 4 December 2026); every automatic move waits the minute (decided the same day). Teams nobody's on are never counted, so never filled (the
//!   server's list leaves them out).
//! - **Who moves**: someone on the biggest team, to the smallest; dead players first (`players`' `alive` false), then
//!   the newest; never one [`Kept`] (an admin, the keep list, a player whose side the bot keeps them on), never one
//!   moved in the last [`AGAIN`].
//! - **Nothing** in a free-for-all (0.10.12 gives no team), while anyone's team isn't known (a joiner before `players`
//!   names it; a moment as a game starts), or with fewer than two teams with players.
//! - **A rest of [`REST`]** after each move, so `players` shows it before the next.
//! - **The server's own** (0.10.12's `[teams]`, `status`'s `teams`): with `round_balance` on it evens its own teams
//!   during a round (a dead player respawns on the smaller team), so Huragok's stays out; with `auto` dealing the teams
//!   before each game, Huragok's waits for the round. Team moves go only in the lobby or during a round (0.10.12 refuses
//!   them while a game starts, between rounds and after the game).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::command::TEAMS;

/// The head-count gap that's uneven (P19).
pub const GAP: usize = 2;
/// How long the gap holds before anyone's moved (P19).
pub const HOLD: Duration = Duration::from_secs(60);
/// The rest after a move (P19).
pub const REST: Duration = Duration::from_secs(15);
/// Nobody's moved twice within this (P19).
pub const AGAIN: Duration = Duration::from_secs(300);
/// Balance once (C2) stops after this, even or not.
pub const ONCE_FOR: Duration = Duration::from_secs(120);
/// While it's on, who's on is read at least this often (the spec's own look, every 10 s).
pub const POLL: Duration = Duration::from_secs(10);

/// Why someone is never moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// An admin: the server says so (`players`' `admin`), or their rank is `balance.keep_rank` or above (admin by
    /// default).
    Admin,
    /// On the keep list (`balance.keep`).
    Listed,
    /// The Discord bot's Sides keep them on their side: moved off it, they'd be put back.
    Side,
}

/// One player on a server, as the balance sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Their team, lower case (`red`); `None`: no team (a free-for-all, or a moment as a game starts).
    pub team: Option<String>,
    /// `players`' `alive`: `Some(false)` down, `Some(true)` alive, `None` not in a game (0.10.12: the lobby, after the
    /// game).
    pub alive: Option<bool>,
    /// When they joined, or were first seen on: the newest has the latest.
    pub since: Instant,
    /// Their #number there (it grows with each join): the newest of those seen at once has the highest.
    pub number: u32,
    /// Why they're never moved.
    pub kept: Option<Kept>,
}

/// What a server does with its own teams, as `status`'s `teams` says (Project Reclaimer 0.10.12's `[teams]`, each
/// server's own over `[defaults.teams]`, all off by default).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnTeams {
    /// `round_balance`: during a round, a dead player of a team two or more bigger than another respawns on the
    /// smaller one.
    pub round_balance: bool,
    /// `auto`: the deal before each team game (`shuffle` or `balance`), `off` for none.
    pub auto: String,
    /// `joiners_to_smaller_team`: a joiner goes to the smaller team.
    pub joiners: bool,
}

impl OwnTeams {
    /// From `status`'s data (its `teams`); `None` when it has none (a program before them).
    pub fn of(status: &Value) -> Option<OwnTeams> {
        let teams = status.get("teams")?.as_object()?;
        let auto = teams.get("auto").and_then(Value::as_str).unwrap_or("off").trim().to_lowercase();
        Some(OwnTeams {
            round_balance: teams.get("round_balance").and_then(Value::as_bool).unwrap_or(false),
            // A word it doesn't know is taken as a deal: Huragok's stays out of the lobby rather than cross it
            auto: if auto.is_empty() { "off".to_owned() } else { auto },
            joiners: teams.get("joiners_to_smaller_team").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// The server deals its teams before each game.
    pub fn deals(&self) -> bool {
        self.auto != "off"
    }
}

/// Where a server's game is, for team moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The lobby: moves go.
    Lobby,
    /// A round under way: moves go.
    Round,
    /// The game starting, between rounds or after the game (0.10.12's `server_phase`): moves are refused.
    Busy(String),
    /// Not known yet.
    Unknown,
}

impl Stage {
    /// From 0.10.12's `server_phase` (`lobby`, `countdown`, `loading`, `in_game`, `post_game`), else its `phase`
    /// (`playing` is a round).
    pub fn of(server_phase: Option<&str>, phase: Option<&str>) -> Stage {
        match (server_phase, phase) {
            (Some("lobby"), _) => Stage::Lobby,
            (Some("in_game"), _) => Stage::Round,
            (Some(other), _) if !other.is_empty() => Stage::Busy(other.to_owned()),
            (_, Some("playing")) => Stage::Round,
            _ => Stage::Unknown,
        }
    }
}

/// What the balance looks at.
pub struct Look<'a> {
    /// Who's on.
    pub seats: &'a [Seat],
    /// Where the game is.
    pub stage: Stage,
    /// The server's own team settings, once read.
    pub own: Option<&'a OwnTeams>,
    /// How long the gap must hold before a move: [`HOLD`] for team balance, none for balance once (staff asking have
    /// judged the gap real already: decided 4 December 2026).
    pub hold: Duration,
}

/// The teams with players, in the game's order (red, blue, green…), each with its head-count.
pub type Counts = Vec<(String, usize)>;

/// What the balance makes of a server now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No teams to balance: a free-for-all, someone's team not known yet, or fewer than two teams with players.
    NoTeams,
    /// Within the gap.
    Even(Counts),
    /// The server evens its own teams during a round (`round_balance`): Huragok's stays out.
    ServerBalances(Counts),
    /// The lobby, where the server deals the teams before each game (`auto`): Huragok's waits for the round.
    ServerDeals(Counts),
    /// Team moves aren't taken now (the game starting, between rounds, after the game), or where the game is isn't
    /// known yet.
    NotNow(Counts),
    /// Uneven, held for less than [`HOLD`]: this long to go.
    Holding {
        /// The teams.
        counts: Counts,
        /// Until it's held long enough.
        left: Duration,
    },
    /// Resting after a move: this long to go.
    Resting {
        /// The teams.
        counts: Counts,
        /// Until the rest is over.
        left: Duration,
    },
    /// Nobody on the biggest team can be moved: each is kept or was moved lately.
    Nobody {
        /// The teams.
        counts: Counts,
        /// The biggest team.
        from: String,
    },
    /// Move this player.
    Move {
        /// Their player ID.
        id: String,
        /// Their name.
        name: String,
        /// The team they're on (the biggest).
        from: String,
        /// The team they go to (the smallest with players).
        to: String,
        /// The teams before the move.
        counts: Counts,
        /// They're dead now (not pulled out of a fight).
        dead: bool,
    },
}

impl Verdict {
    /// The teams it saw, if it got that far.
    pub fn counts(&self) -> Option<&Counts> {
        match self {
            Verdict::NoTeams => None,
            Verdict::Even(c) | Verdict::ServerBalances(c) | Verdict::ServerDeals(c) | Verdict::NotNow(c) => Some(c),
            Verdict::Holding { counts, .. } | Verdict::Resting { counts, .. } | Verdict::Nobody { counts, .. } | Verdict::Move { counts, .. } => Some(counts),
        }
    }
}

/// The teams in words: "Red 6, Blue 4".
pub fn said(counts: &Counts) -> String {
    counts.iter().map(|(team, n)| format!("{} {n}", titled(team))).collect::<Vec<_>>().join(", ")
}

/// A team's word as players read it: `Blue`.
pub fn titled(team: &str) -> String {
    let mut chars = team.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Where a team comes in the game's order (red first), unknown words after, by their word.
fn order(team: &str) -> (usize, String) {
    (TEAMS.iter().position(|t| *t == team).unwrap_or(TEAMS.len()), team.to_owned())
}

/// The teams with players, in order; `None` when someone has no team (a free-for-all, a joiner not read yet, a moment
/// as a game starts) or nobody's on.
pub fn counts(seats: &[Seat]) -> Option<Counts> {
    counts_of(seats.iter().map(|s| s.team.as_deref()))
}

/// The same from each one's team as `players` names it (`Red`: any case); the event rules' `teams_uneven` reads it.
pub fn counts_of<'a>(teams: impl IntoIterator<Item = Option<&'a str>>) -> Option<Counts> {
    let mut by: HashMap<String, usize> = HashMap::new();
    for team in teams {
        let team = team.map(str::trim).filter(|t| !t.is_empty())?;
        *by.entry(team.to_lowercase()).or_default() += 1;
    }
    if by.is_empty() {
        return None;
    }
    let mut counts: Counts = by.into_iter().collect();
    counts.sort_by_key(|(team, _)| order(team));
    Some(counts)
}

/// One server's balance: when its teams went uneven, its rest, and who it moved lately.
#[derive(Clone, Debug, Default)]
pub struct Balancer {
    uneven_since: Option<Instant>,
    rest_until: Option<Instant>,
    moved: HashMap<String, Instant>,
}

impl Balancer {
    /// What it makes of the server now. Noting when the teams went uneven (and forgetting it once they're even again)
    /// is the only thing a look changes: [`Balancer::moved`] says a move was made.
    pub fn look(&mut self, now: Instant, look: &Look<'_>) -> Verdict {
        let Some(counts) = counts(look.seats).filter(|c| c.len() >= 2) else {
            self.uneven_since = None;
            return Verdict::NoTeams;
        };
        let most = counts.iter().map(|(_, n)| *n).max().unwrap_or(0);
        let least = counts.iter().map(|(_, n)| *n).min().unwrap_or(0);
        if most - least < GAP {
            self.uneven_since = None;
            return Verdict::Even(counts);
        }
        let since = *self.uneven_since.get_or_insert(now);
        if look.own.is_some_and(|own| own.round_balance) {
            return Verdict::ServerBalances(counts);
        }
        match look.stage {
            Stage::Lobby if look.own.is_some_and(OwnTeams::deals) => return Verdict::ServerDeals(counts),
            Stage::Lobby | Stage::Round => {}
            Stage::Busy(_) | Stage::Unknown => return Verdict::NotNow(counts),
        }
        let held = now.saturating_duration_since(since);
        if held < look.hold {
            return Verdict::Holding { counts, left: look.hold - held };
        }
        if let Some(until) = self.rest_until.filter(|until| *until > now) {
            return Verdict::Resting { counts, left: until - now };
        }
        // The biggest team and the smallest with players: the first in the game's order when two are level
        let from = counts.iter().find(|(_, n)| *n == most).map(|(t, _)| t.clone()).unwrap_or_default();
        let to = counts.iter().find(|(_, n)| *n == least).map(|(t, _)| t.clone()).unwrap_or_default();
        let lately = |id: &str| self.moved.get(id).is_some_and(|at| now.saturating_duration_since(*at) < AGAIN);
        let pick = look
            .seats
            .iter()
            .filter(|s| s.team.as_deref() == Some(from.as_str()) && s.kept.is_none() && !lately(&s.id))
            // Dead first, then the newest (the latest seen on, then the highest number)
            .max_by_key(|s| (s.alive == Some(false), s.since, s.number));
        match pick {
            Some(seat) => Verdict::Move { id: seat.id.clone(), name: seat.name.clone(), from, to, counts, dead: seat.alive == Some(false) },
            None => Verdict::Nobody { counts, from },
        }
    }

    /// A move was made (sent): the server rests, and they aren't moved again for [`AGAIN`].
    pub fn moved(&mut self, now: Instant, id: &str) {
        self.rest_until = Some(now + REST);
        self.moved.retain(|_, at| now.saturating_duration_since(*at) < AGAIN);
        self.moved.insert(id.to_owned(), now);
    }

    /// Who's on isn't known any more (the console dropped): the gap is timed again from the next look. Those moved
    /// lately stay remembered.
    pub fn reset(&mut self) {
        self.uneven_since = None;
        self.rest_until = None;
    }

    /// How long the teams have been uneven.
    pub fn uneven_for(&self, now: Instant) -> Option<Duration> {
        self.uneven_since.map(|since| now.saturating_duration_since(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(t0: Instant, n: u32, team: &str) -> Seat {
        Seat {
            id: format!("{n:064}"),
            name: format!("P{n}"),
            team: (!team.is_empty()).then(|| team.to_owned()),
            alive: Some(true),
            since: t0 + Duration::from_secs(u64::from(n)),
            number: n,
            kept: None,
        }
    }

    fn teams(t0: Instant, red: u32, blue: u32) -> Vec<Seat> {
        (1..=red).map(|n| seat(t0, n, "red")).chain((red + 1..=red + blue).map(|n| seat(t0, n, "blue"))).collect()
    }

    fn look(seats: &[Seat]) -> Look<'_> {
        Look { seats, stage: Stage::Round, own: None, hold: HOLD }
    }

    #[test]
    fn a_gap_of_two_held_sixty_seconds_moves_the_newest_from_the_biggest_team_to_the_smallest() {
        let t0 = Instant::now();
        let seats = teams(t0, 6, 4);
        let mut b = Balancer::default();
        assert_eq!(b.look(t0, &look(&seats)), Verdict::Holding { counts: vec![("red".into(), 6), ("blue".into(), 4)], left: HOLD });
        let v = b.look(t0 + Duration::from_secs(59), &look(&seats));
        assert!(matches!(v, Verdict::Holding { left, .. } if left == Duration::from_secs(1)), "{v:?}");
        match b.look(t0 + HOLD, &look(&seats)) {
            Verdict::Move { name, from, to, dead, .. } => assert_eq!((name.as_str(), from.as_str(), to.as_str(), dead), ("P6", "red", "blue", false), "the newest on Red"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_gap_of_one_is_even_and_evening_out_starts_the_wait_again() {
        let t0 = Instant::now();
        let mut b = Balancer::default();
        assert!(matches!(b.look(t0, &look(&teams(t0, 5, 4))), Verdict::Even(_)));
        assert!(matches!(b.look(t0, &look(&teams(t0, 6, 4))), Verdict::Holding { .. }));
        // Someone came back within the minute: even again, and the next gap is timed afresh
        assert!(matches!(b.look(t0 + Duration::from_secs(30), &look(&teams(t0, 6, 5))), Verdict::Even(_)));
        let v = b.look(t0 + Duration::from_secs(70), &look(&teams(t0, 6, 4)));
        assert!(matches!(v, Verdict::Holding { left, .. } if left == HOLD), "{v:?}");
        assert_eq!(b.uneven_for(t0 + Duration::from_secs(80)), Some(Duration::from_secs(10)));
    }

    #[test]
    fn dead_players_go_first_then_the_newest_and_never_the_kept_or_one_moved_lately() {
        let t0 = Instant::now();
        let mut seats = teams(t0, 6, 4);
        seats[1].alive = Some(false); // P2, on Red, down
        let mut b = Balancer::default();
        b.look(t0, &look(&seats));
        let now = t0 + HOLD;
        assert!(matches!(b.look(now, &look(&seats)), Verdict::Move { ref name, dead: true, .. } if name == "P2"), "the dead one, though older");
        b.moved(now, &seats[1].id);
        // Resting 15 s, then the next: P2 again would be moved twice in 5 minutes, so the newest alive (P6)…
        assert!(matches!(b.look(now + Duration::from_secs(5), &look(&seats)), Verdict::Resting { left, .. } if left == Duration::from_secs(10)));
        assert!(matches!(b.look(now + REST, &look(&seats)), Verdict::Move { ref name, .. } if name == "P6"));
        // …unless they're kept: an admin, the keep list, a side
        seats[5].kept = Some(Kept::Admin);
        seats[4].kept = Some(Kept::Listed);
        seats[3].kept = Some(Kept::Side);
        assert!(matches!(b.look(now + REST, &look(&seats)), Verdict::Move { ref name, .. } if name == "P3"));
        seats[2].kept = Some(Kept::Admin);
        seats[0].kept = Some(Kept::Admin);
        assert_eq!(b.look(now + REST, &look(&seats)), Verdict::Nobody { counts: vec![("red".into(), 6), ("blue".into(), 4)], from: "red".into() });
        // Five minutes on, P2 may move again
        assert!(matches!(b.look(now + AGAIN, &look(&seats)), Verdict::Move { ref name, .. } if name == "P2"));
    }

    #[test]
    fn of_those_seen_at_once_the_highest_number_is_the_newest() {
        let t0 = Instant::now();
        let mut seats = teams(t0, 4, 2);
        for s in &mut seats {
            s.since = t0; // all listed as Huragok's console signed in
        }
        let mut b = Balancer::default();
        b.look(t0, &look(&seats));
        assert!(matches!(b.look(t0 + HOLD, &look(&seats)), Verdict::Move { ref name, .. } if name == "P4"));
    }

    #[test]
    fn nothing_in_a_free_for_all_with_one_team_or_while_a_team_isnt_known() {
        let t0 = Instant::now();
        let mut b = Balancer::default();
        let ffa: Vec<Seat> = (1..=6).map(|n| seat(t0, n, "")).collect();
        assert_eq!(b.look(t0, &look(&ffa)), Verdict::NoTeams, "0.10.12 gives no team in a free-for-all");
        assert_eq!(b.look(t0, &look(&teams(t0, 6, 0))), Verdict::NoTeams, "one team with players: an empty team is never filled");
        let mut joiner = teams(t0, 6, 3);
        joiner.push(seat(t0, 20, ""));
        assert_eq!(b.look(t0, &look(&joiner)), Verdict::NoTeams, "a joiner whose team isn't read yet");
        assert_eq!(b.look(t0, &look(&[])), Verdict::NoTeams);
    }

    #[test]
    fn the_biggest_and_smallest_teams_with_players_of_several() {
        let t0 = Instant::now();
        let mut seats: Vec<Seat> = (1..=2).map(|n| seat(t0, n, "red")).collect();
        seats.extend((3..=6).map(|n| seat(t0, n, "green")));
        seats.extend((7..=10).map(|n| seat(t0, n, "blue")));
        let mut b = Balancer::default();
        b.look(t0, &look(&seats));
        match b.look(t0 + HOLD, &look(&seats)) {
            Verdict::Move { from, to, counts, .. } => {
                assert_eq!((from.as_str(), to.as_str()), ("blue", "red"), "two level biggest: the first in the game's order");
                assert_eq!(said(&counts), "Red 2, Blue 4, Green 4");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_servers_own_balance_keeps_huragoks_out_and_its_deal_keeps_it_out_of_the_lobby() {
        let t0 = Instant::now();
        let seats = teams(t0, 6, 4);
        let mut b = Balancer::default();
        let own = OwnTeams { round_balance: true, auto: "off".into(), joiners: false };
        let l = Look { seats: &seats, stage: Stage::Round, own: Some(&own), hold: HOLD };
        assert!(matches!(b.look(t0 + HOLD * 2, &l), Verdict::ServerBalances(_)));
        let deals = OwnTeams { round_balance: false, auto: "balance".into(), joiners: false };
        let mut b = Balancer::default();
        b.look(t0, &look(&seats));
        let lobby = Look { seats: &seats, stage: Stage::Lobby, own: Some(&deals), hold: HOLD };
        assert!(matches!(b.look(t0 + HOLD, &lobby), Verdict::ServerDeals(_)));
        let round = Look { seats: &seats, stage: Stage::Round, own: Some(&deals), hold: HOLD };
        assert!(matches!(b.look(t0 + HOLD, &round), Verdict::Move { .. }), "in a round it's Huragok's");
        let off = OwnTeams { auto: "off".into(), ..deals };
        assert!(matches!(b.look(t0 + HOLD, &Look { seats: &seats, stage: Stage::Lobby, own: Some(&off), hold: HOLD }), Verdict::Move { .. }));
    }

    #[test]
    fn balance_once_moves_at_once_on_the_gap_with_the_rest_and_the_keeps_as_before() {
        // Decided 4 December 2026: no minute's hold for balance once; its other limits stay
        let t0 = Instant::now();
        let mut seats = teams(t0, 6, 4);
        let mut b = Balancer::default();
        let at_once = |b: &mut Balancer, now, seats: &[Seat]| b.look(now, &Look { seats, stage: Stage::Round, own: None, hold: Duration::ZERO });
        assert!(matches!(at_once(&mut b, t0, &seats), Verdict::Move { ref name, .. } if name == "P6"), "the gap's first read: moved at once");
        b.moved(t0, &seats[5].id);
        assert!(matches!(at_once(&mut b, t0 + Duration::from_secs(5), &seats), Verdict::Resting { .. }), "the rest stays");
        seats[4].kept = Some(Kept::Listed);
        assert!(matches!(at_once(&mut b, t0 + REST, &seats), Verdict::Move { ref name, .. } if name == "P4"), "the keeps and nobody twice stay");
        assert!(matches!(at_once(&mut b, t0, &teams(t0, 5, 4)), Verdict::Even(_)), "a gap of 1 is even");
        // Team balance's own look still waits the minute (decided 4 December 2026)
        let mut b = Balancer::default();
        assert!(matches!(b.look(t0, &look(&seats)), Verdict::Holding { .. }));
    }

    #[test]
    fn moves_wait_while_the_game_starts_between_rounds_and_after_it() {
        let t0 = Instant::now();
        let seats = teams(t0, 6, 4);
        let mut b = Balancer::default();
        assert!(matches!(b.look(t0, &Look { seats: &seats, stage: Stage::of(Some("countdown"), None), own: None, hold: HOLD }), Verdict::NotNow(_)));
        for phase in ["countdown", "loading", "post_game"] {
            let l = Look { seats: &seats, stage: Stage::of(Some(phase), Some("no_game")), own: None, hold: HOLD };
            assert!(matches!(b.look(t0 + HOLD, &l), Verdict::NotNow(_)), "{phase}");
        }
        assert!(matches!(b.look(t0 + HOLD, &Look { seats: &seats, stage: Stage::Unknown, own: None, hold: HOLD }), Verdict::NotNow(_)));
        assert!(matches!(b.look(t0 + HOLD, &look(&seats)), Verdict::Move { .. }), "the gap was timed through them");
        assert_eq!(Stage::of(None, Some("playing")), Stage::Round, "a program without server_phase: its phase");
        assert_eq!(Stage::of(Some("lobby"), Some("no_game")), Stage::Lobby);
        assert_eq!(Stage::of(Some("in_game"), Some("playing")), Stage::Round);
    }

    #[test]
    fn a_dropped_link_times_the_gap_again_and_remembers_who_was_moved() {
        let t0 = Instant::now();
        let seats = teams(t0, 6, 4);
        let mut b = Balancer::default();
        b.look(t0, &look(&seats));
        b.moved(t0 + HOLD, &seats[5].id);
        b.reset();
        assert!(matches!(b.look(t0 + HOLD * 2, &look(&seats)), Verdict::Holding { .. }));
        assert!(matches!(b.look(t0 + HOLD * 3, &look(&seats)), Verdict::Move { ref name, .. } if name == "P5"), "P6 was moved lately");
    }

    #[test]
    fn the_servers_own_team_settings_read_from_its_status() {
        let status = serde_json::json!({"teams": {"auto": "off", "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": false, "round_votes": ["shuffle"], "skill": "recent"}});
        assert_eq!(OwnTeams::of(&status), Some(OwnTeams { round_balance: false, auto: "off".into(), joiners: false }));
        assert!(!OwnTeams::of(&status).unwrap().deals());
        let on = serde_json::json!({"teams": {"auto": "balance", "joiners_to_smaller_team": true, "round_balance": true}});
        let own = OwnTeams::of(&on).unwrap();
        assert!(own.round_balance && own.joiners && own.deals());
        assert!(OwnTeams { auto: "someday".into(), ..own }.deals(), "a word it doesn't know is taken as a deal");
        assert_eq!(OwnTeams::of(&serde_json::json!({"map": "Guardian"})), None, "a program before team settings");
    }
}
