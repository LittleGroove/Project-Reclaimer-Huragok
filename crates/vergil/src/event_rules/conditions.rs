//! The conditions (ONLY IF, stage 3): each judged at firing time against the servers as they are now, pure. All must
//! hold; they're judged before the limits, so a rule held back by them spends none of its limits (as the spec has
//! it, `design/oni-rcon/07` §4). Huragok's ranks stand in for ONI RCON's console-only roles.

use jiff::tz::TimeZone;

use super::blocks::{Condition, Day, Place, ServerState, minutes_of};
use super::timers::{Firing, at_in};
use crate::rank::Rank;

/// Someone on a server, as the conditions see them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnNow {
    /// Their player ID.
    pub id: String,
    /// Their name (`{staff}`, and whom a step tells).
    pub name: String,
    /// Their rank (Huragok's: every server's).
    pub rank: Rank,
    /// The server's own `admin` flag: counts as an admin.
    pub admin: bool,
}

impl OnNow {
    /// Whether they count as this rank or above.
    pub fn at_least(&self, rank: Rank) -> bool {
        self.rank >= rank || (self.admin && rank <= Rank::Admin)
    }
}

/// A server as the conditions see it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerNow {
    /// Its id.
    pub id: i64,
    /// Its name (`{server}`, and a run's words).
    pub name: String,
    /// Its console is signed in.
    pub up: bool,
    /// How many are on, once known.
    pub count: Option<u32>,
    /// Its slots, once known.
    pub slots: Option<u32>,
    /// Its latest frame rate.
    pub fps: Option<u32>,
    /// Its map's name.
    pub map: String,
    /// Its mode's name.
    pub mode: String,
    /// Who's on.
    pub on: Vec<OnNow>,
    /// Its teams with players and each one's head-count, as its last `players` read gives them (team balance's own
    /// count, [`crate::balance::counts`]); none when nobody's on or anyone's team isn't known (a free-for-all, a joiner
    /// not read yet, a moment as a game starts).
    pub teams: Option<Vec<(String, usize)>>,
}

/// The world a firing's conditions are judged in.
#[derive(Clone, Debug)]
pub struct World<'a> {
    /// Every server.
    pub servers: &'a [ServerNow],
    /// The trigger's player's rank (none: no player, or no rank).
    pub player_rank: Rank,
    /// The trigger's player's kills and deaths this game, as the server counts them.
    pub player_tally: Option<(u32, u32)>,
    /// Now, seconds since 1970.
    pub wall: i64,
    /// The rule's zone (its own, else this machine's).
    pub zone: TimeZone,
}

impl World<'_> {
    /// A server by its id.
    pub fn server(&self, id: i64) -> Option<&ServerNow> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// A server's name, as a run says it (`server 7` for one Huragok doesn't have).
    pub fn name(&self, id: i64) -> String {
        self.server(id).map_or_else(|| format!("server {id}"), |s| s.name.clone())
    }
}

impl Condition {
    /// Whether it holds for a firing now.
    pub fn holds(&self, firing: &Firing, world: &World<'_>) -> bool {
        match self {
            Condition::Players { server, at_least, at_most } => world
                .server(server.unwrap_or(firing.server))
                .is_some_and(|s| s.up && s.count.is_some_and(|n| n >= *at_least && n <= *at_most)),
            Condition::StaffOn { rank, place, on } => {
                let found = world
                    .servers
                    .iter()
                    .filter(|s| s.up)
                    .filter(|s| match place {
                        Place::Any => true,
                        Place::Here => s.id == firing.server,
                        Place::Others => s.id != firing.server,
                    })
                    .any(|s| s.on.iter().any(|p| p.at_least(*rank)));
                found == *on
            }
            Condition::PlayerRank { rank, or_above } => {
                if *or_above {
                    world.player_rank >= *rank
                } else {
                    world.player_rank == *rank
                }
            }
            Condition::Kd { kd, kills } => world.player_tally.is_some_and(|(k, d)| k >= *kills && f64::from(k) / f64::from(d.max(1)) >= *kd),
            Condition::Day { days } => {
                let day = match at_in(world.wall, &world.zone).weekday {
                    0 => Day::Sunday,
                    1 => Day::Monday,
                    2 => Day::Tuesday,
                    3 => Day::Wednesday,
                    4 => Day::Thursday,
                    5 => Day::Friday,
                    _ => Day::Saturday,
                };
                days.contains(&day)
            }
            Condition::Time { from, to } => {
                let at = at_in(world.wall, &world.zone);
                let now = at.hour * 60 + at.minute;
                let (Ok(from), Ok(to)) = (minutes_of(from), minutes_of(to)) else { return false };
                if from <= to { now >= from && now <= to } else { now >= from || now <= to }
            }
            Condition::FrameRateUnder { fps } => world.server(firing.server).and_then(|s| s.fps).is_some_and(|now| now < *fps),
            Condition::Map { words } => contains(world.server(firing.server).map(|s| s.map.as_str()), words),
            Condition::Mode { words } => contains(world.server(firing.server).map(|s| s.mode.as_str()), words),
            Condition::ServerIs { server, state } => {
                let server = world.server(*server);
                let up = server.is_some_and(|s| s.up);
                match state {
                    ServerState::Up => up,
                    ServerState::Down => !up,
                    ServerState::Full => up && server.is_some_and(|s| s.slots.is_some_and(|slots| slots > 0 && s.count.is_some_and(|n| n >= slots))),
                    ServerState::Empty => up && server.is_some_and(|s| s.count == Some(0)),
                }
            }
            Condition::TeamsUneven { gap } => world
                .server(firing.server)
                .filter(|s| s.up)
                .and_then(|s| s.teams.as_ref())
                .filter(|teams| teams.len() >= 2)
                .is_some_and(|teams| {
                    let most = teams.iter().map(|(_, n)| *n).max().unwrap_or(0);
                    let least = teams.iter().map(|(_, n)| *n).min().unwrap_or(0);
                    most - least >= *gap as usize
                }),
        }
    }
}

/// Words in a name, in any case (no words: anything).
fn contains(name: Option<&str>, words: &str) -> bool {
    words.trim().is_empty() || name.is_some_and(|name| name.to_lowercase().contains(&words.trim().to_lowercase()))
}

/// Whether every condition holds: the first that doesn't (counted from 1), if one.
pub fn first_failing(conditions: &[Condition], firing: &Firing, world: &World<'_>) -> Option<usize> {
    conditions.iter().position(|c| !c.holds(firing, world)).map(|at| at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_rules::Who;

    fn on(id: &str, rank: Rank, admin: bool) -> OnNow {
        OnNow { id: id.into(), name: id.to_uppercase(), rank, admin }
    }

    fn servers() -> Vec<ServerNow> {
        vec![
            ServerNow { id: 1, name: "Alpha".into(), up: true, count: Some(3), slots: Some(16), fps: Some(58), map: "Guardian".into(), mode: "Team Slayer".into(), on: vec![on("a", Rank::Player, false), on("m", Rank::Moderator, false)], teams: None },
            ServerNow { id: 2, name: "Bravo".into(), up: true, count: Some(8), slots: Some(8), fps: Some(31), map: "Valhalla".into(), mode: "Big Team Battle".into(), on: vec![on("x", Rank::Member, true)], teams: None },
            ServerNow { id: 3, up: false, ..ServerNow::default() },
            ServerNow { id: 4, up: true, count: Some(0), slots: Some(16), ..ServerNow::default() },
        ]
    }

    /// 2026-12-04, a Friday, 20:00 UTC.
    const FRIDAY_8PM: i64 = 1_796_414_400;

    fn world(servers: &[ServerNow]) -> World<'_> {
        World { servers, player_rank: Rank::Player, player_tally: None, wall: FRIDAY_8PM, zone: TimeZone::UTC }
    }

    fn on_server(server: i64) -> Firing {
        Firing { rule: 1, server, player: Some(Who::new("a", "Alpha")), ..Firing::default() }
    }

    #[test]
    fn counts_staff_and_servers_now() {
        let servers = servers();
        let w = world(&servers);
        let here = on_server(1);
        assert!(Condition::Players { server: None, at_least: 1, at_most: 128 }.holds(&here, &w));
        assert!(!Condition::Players { server: Some(4), at_least: 1, at_most: 128 }.holds(&here, &w), "another's");
        assert!(!Condition::Players { server: Some(3), at_least: 0, at_most: 128 }.holds(&here, &w), "a server down has no count");
        let staff = |rank, place, on| Condition::StaffOn { rank, place, on };
        assert!(staff(Rank::Moderator, Place::Here, true).holds(&here, &w));
        assert!(!staff(Rank::Admin, Place::Here, true).holds(&here, &w));
        assert!(staff(Rank::Admin, Place::Others, true).holds(&here, &w), "the server's own admin flag counts as an admin");
        assert!(!staff(Rank::Faculty, Place::Any, true).holds(&here, &w) && staff(Rank::Faculty, Place::Any, false).holds(&here, &w));
        assert!(staff(Rank::Moderator, Place::Others, false).holds(&on_server(2), &w) == !staff(Rank::Moderator, Place::Others, true).holds(&on_server(2), &w));
        let is = |server, state| Condition::ServerIs { server, state };
        assert!(is(2, ServerState::Full).holds(&here, &w) && !is(1, ServerState::Full).holds(&here, &w));
        assert!(is(3, ServerState::Down).holds(&here, &w) && is(99, ServerState::Down).holds(&here, &w), "one Huragok doesn't know is down");
        assert!(is(4, ServerState::Empty).holds(&here, &w) && !is(3, ServerState::Empty).holds(&here, &w));
        assert!(Condition::FrameRateUnder { fps: 40 }.holds(&on_server(2), &w) && !Condition::FrameRateUnder { fps: 40 }.holds(&here, &w));
        assert!(!Condition::FrameRateUnder { fps: 40 }.holds(&on_server(4), &w), "no reading: false");
        assert!(Condition::Map { words: "guard".into() }.holds(&here, &w) && Condition::Mode { words: "team slayer".into() }.holds(&here, &w));
        assert!(Condition::Map { words: String::new() }.holds(&on_server(4), &w) && !Condition::Mode { words: "swat".into() }.holds(&here, &w));
    }

    #[test]
    fn the_player_their_rank_and_their_game() {
        let servers = servers();
        let mut w = world(&servers);
        let here = on_server(1);
        assert!(Condition::PlayerRank { rank: Rank::Player, or_above: false }.holds(&here, &w), "no rank");
        w.player_rank = Rank::Member;
        assert!(Condition::PlayerRank { rank: Rank::Member, or_above: false }.holds(&here, &w));
        assert!(!Condition::PlayerRank { rank: Rank::Moderator, or_above: true }.holds(&here, &w));
        assert!(Condition::PlayerRank { rank: Rank::Player, or_above: true }.holds(&here, &w));
        let kd = Condition::Kd { kd: 2.5, kills: 10 };
        assert!(!kd.holds(&here, &w), "not counted: false");
        w.player_tally = Some((10, 4));
        assert!(kd.holds(&here, &w));
        w.player_tally = Some((10, 5));
        assert!(!kd.holds(&here, &w));
        w.player_tally = Some((12, 0));
        assert!(kd.holds(&here, &w), "no deaths count as one");
        w.player_tally = Some((9, 0));
        assert!(!kd.holds(&here, &w), "too few kills");
    }

    #[test]
    fn uneven_teams_are_a_gap_at_least_that_big_between_teams_with_players_known() {
        let mut servers = servers();
        let teams = |sizes: &[(&str, usize)]| Some(sizes.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect::<Vec<_>>());
        let uneven = |gap| Condition::TeamsUneven { gap };
        let here = on_server(1);
        assert!(!uneven(1).holds(&here, &world(&servers)), "no teams read: never");
        servers[0].teams = teams(&[("red", 6), ("blue", 4)]);
        let w = world(&servers);
        assert!(uneven(2).holds(&here, &w) && uneven(1).holds(&here, &w));
        assert!(!uneven(3).holds(&here, &w), "a gap of 2 isn't 3");
        assert!(!uneven(2).holds(&on_server(2), &w), "this server's teams, not another's");
        servers[0].teams = teams(&[("red", 2), ("blue", 5), ("green", 5)]);
        assert!(uneven(3).holds(&here, &world(&servers)), "the biggest against the smallest of several");
        servers[0].teams = teams(&[("red", 6)]);
        assert!(!uneven(1).holds(&here, &world(&servers)), "one team with players: an empty team isn't counted");
        servers[0].teams = teams(&[("red", 6), ("blue", 4)]);
        servers[0].up = false;
        assert!(!uneven(1).holds(&here, &world(&servers)), "a server down has no teams now");
    }

    #[test]
    fn days_and_times_in_the_rules_zone_and_first_failing_says_which() {
        let servers = servers();
        let mut w = world(&servers);
        let here = on_server(1);
        let weekend = Condition::Day { days: vec![Day::Saturday, Day::Sunday] };
        assert!(!weekend.holds(&here, &w), "Friday in UTC");
        let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
        w.zone = tokyo;
        assert!(weekend.holds(&here, &w), "already Saturday in Tokyo");
        let time = |from: &str, to: &str| Condition::Time { from: from.into(), to: to.into() };
        assert!(time("05:00", "05:00").holds(&here, &w) && !time("05:01", "23:59").holds(&here, &w));
        assert!(time("22:00", "05:30").holds(&here, &w), "wrapping past midnight");
        w.zone = TimeZone::UTC;
        assert!(time("18:00", "23:59").holds(&here, &w) && !time("22:00", "05:30").holds(&here, &w));
        let conditions = [Condition::Players { server: None, at_least: 1, at_most: 128 }, weekend, time("18:00", "23:59")];
        assert_eq!(first_failing(&conditions, &here, &w), Some(2));
        assert_eq!(first_failing(&conditions[..1], &here, &w), None);
    }
}
