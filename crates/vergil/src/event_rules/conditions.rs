//! The conditions (ONLY IF, stage 3): each judged at firing time against the servers as they are now, pure. All must
//! hold; they're judged before the limits, so a rule held back by them spends none of its limits (as the spec has
//! it, `design/oni-rcon/07` §4). Huragok's ranks stand in for ONI RCON's console-only roles. The next round's
//! (`design/event-rules-next.md`): `not` and `any_of`, the player's facts ([`PlayerNow`]), the rules' marks and
//! counters ([`super::store`]), a chance ([`World::roll`]), the date, the phase, a team's size and a vote's target.

use std::cell::Cell;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::blocks::{Condition, Day, Place, ServerState, day_of_year, minutes_of};
use super::parts::{Counter, CounterOf, Reset, Someone, Whom};
use super::store::{CounterKey, Counters, Marks, Until};
use super::timers::{Firing, at_in};
use crate::rank::Rank;
use crate::text::casefold;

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

    /// Whether a rule may never kick or mute them (safety 1): a moderator or above, or the server's own admin.
    pub fn staff(&self) -> bool {
        self.at_least(Rank::Moderator)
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
    /// Its `server_phase` now (`lobby`, `in_game`…), once heard.
    pub phase: Option<String>,
    /// When its game started (seconds since 1970), as Vergil saw it: a counter that goes back to 0 each game counts in
    /// this one. None: no game seen yet.
    pub game: Option<i64>,
    /// Each team's score, as its last `players` or `status` read gives them (R6): empty in a free-for-all, none before
    /// the first read on this link.
    pub scores: Option<Vec<(String, i64)>>,
    /// Its next game, as its last `status` says it (`Slayer on Guardian`, R11), once known.
    pub next: Option<String>,
}

/// A player's numbers this game, as the server's `players` counts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Kills.
    pub kills: u32,
    /// Deaths.
    pub deaths: u32,
    /// Betrayals.
    pub betrayals: u32,
    /// Suicides.
    pub suicides: u32,
}

/// The trigger's player, as the conditions about them see them: from the server now, and from Huragok's records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerNow {
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Their visits, this one counted (0: not known).
    pub visits: i64,
    /// When Huragok first saw them (seconds since 1970).
    pub first_seen: Option<i64>,
    /// This is their first visit to any of the servers.
    pub first_visit: bool,
    /// They've linked their Discord.
    pub linked: bool,
    /// Their team now.
    pub team: Option<String>,
    /// Alive now (none: not in a game).
    pub alive: Option<bool>,
    /// Muted on this server now.
    pub muted: bool,
    /// Their strikes in force.
    pub strikes: u32,
    /// Their numbers this game, once the server has counted them.
    pub tally: Option<Tally>,
    /// Their service tag, as `players` gives it.
    pub tag: Option<String>,
    /// Their device's fingerprint, as `players` gives it (none: the server has none for them).
    pub device: Option<String>,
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
    /// The trigger's player's facts (none: no player, or none known).
    pub player: Option<PlayerNow>,
    /// A vote's target, found on its server by the name the vote gives: their ID and rank. None when no one player
    /// there has that name (nobody, or two: R15).
    pub target: Option<(String, Rank)>,
    /// The rules' marks.
    pub marks: Option<&'a Marks>,
    /// The rules' counters.
    pub counters: Option<&'a Counters>,
    /// Every counter the rules name (`{count:<name>}` reads one a rule doesn't name itself as the others count it).
    pub counter_defs: Vec<Counter>,
    /// The rolls' state: each `chance` rolls afresh from it.
    pub rolls: Cell<u64>,
    /// When the last mark found holding runs out (`{left}`): none yet.
    pub left: Cell<Option<Until>>,
}

impl<'a> World<'a> {
    /// The servers as they are, now, in a zone: nobody's facts, no marks or counters, rolls from `seed`.
    pub fn new(servers: &'a [ServerNow], wall: i64, zone: TimeZone, seed: u64) -> World<'a> {
        World {
            servers,
            player_rank: Rank::Player,
            player_tally: None,
            wall,
            zone,
            player: None,
            target: None,
            marks: None,
            counters: None,
            counter_defs: Vec::new(),
            rolls: Cell::new(seed | 1),
            left: Cell::new(None),
        }
    }

    /// A server by its id.
    pub fn server(&self, id: i64) -> Option<&ServerNow> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// A server's name, as a run says it (`server 7` for one Huragok doesn't have).
    pub fn name(&self, id: i64) -> String {
        self.server(id).map_or_else(|| format!("server {id}"), |s| s.name.clone())
    }

    /// A roll of 1-100 (xorshift: each `chance` in a firing its own).
    pub fn roll(&self) -> u32 {
        let mut x = self.rolls.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rolls.set(x);
        (x % 100) as u32 + 1
    }

    /// The player ID of someone the trigger carries ('' and none are the same: nobody).
    pub fn id_of(&self, someone: Someone, firing: &Firing) -> Option<String> {
        let id = match someone {
            Someone::Player => firing.player.as_ref().map(|p| p.id.clone()),
            Someone::Target => self.target.as_ref().map(|(id, _)| id.clone()),
            Someone::Killer => firing.killer.as_ref().map(|p| p.id.clone()),
            Someone::Victim => firing.victim.as_ref().map(|p| p.id.clone()),
        };
        id.filter(|id| !id.is_empty())
    }

    /// The IDs a mark's whom names: (who it's on, whom it's about or ''). None when anyone of them isn't known.
    pub fn ids_of(&self, whom: Whom, firing: &Firing) -> Option<(String, String)> {
        let on = self.id_of(whom.on, firing)?;
        let about = match whom.about {
            Some(about) => self.id_of(about, firing)?,
            None => String::new(),
        };
        Some((on, about))
    }

    /// A counter's value for a firing: which one (whose), and the period it counts in now. None when whose isn't known
    /// (a player's counter with no such player).
    pub fn counter_key(&self, counter: &Counter, firing: &Firing) -> Option<(CounterKey, String)> {
        let key = match counter.of {
            CounterOf::Each(someone) => CounterKey { name: counter.name.clone(), player: self.id_of(someone, firing)?, server: 0 },
            CounterOf::Server => CounterKey { name: counter.name.clone(), player: String::new(), server: firing.server },
            CounterOf::All => CounterKey { name: counter.name.clone(), player: String::new(), server: 0 },
        };
        let period = match counter.reset {
            Reset::Never => String::new(),
            Reset::Daily => format!("day:{}", day_key(self.wall, &self.zone)),
            Reset::EachGame => format!("game:{}:{}", firing.server, self.server(firing.server).and_then(|s| s.game).map_or_else(|| "none".to_owned(), |g| g.to_string())),
        };
        Some((key, period))
    }

    /// A counter's value now, for a firing (0 when it isn't known).
    pub fn counter_value(&self, counter: &Counter, firing: &Firing) -> i64 {
        match (self.counters, self.counter_key(counter, firing)) {
            (Some(counters), Some((key, period))) => counters.value(&key, &period),
            _ => 0,
        }
    }
}

/// Today's date in a zone, as `2026-12-29`.
pub fn day_key(wall: i64, zone: &TimeZone) -> String {
    Timestamp::from_second(wall).map(|stamp| zone.to_datetime(stamp).date().to_string()).unwrap_or_else(|_| "1970-01-01".to_owned())
}

/// Whether a name is the one written: whole, in any case, a `*` at either end matching anything there.
pub fn name_is(name: &str, written: &str) -> bool {
    let (name, written) = (casefold(name.trim()), casefold(written.trim()));
    let (open_start, open_end) = (written.starts_with('*'), written.ends_with('*') && written.len() > 1);
    let core = written.trim_matches('*');
    match (open_start, open_end) {
        (true, true) => name.contains(core),
        (true, false) => name.ends_with(core),
        (false, true) => name.starts_with(core),
        (false, false) => name == core,
    }
}

/// A name's words: its letters and digits in runs, in any case.
fn words_of(text: &str) -> Vec<String> {
    casefold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// Whether a name holds these words, whole and in this order, in any case.
pub fn name_has(name: &str, words: &str) -> bool {
    let (name, wanted) = (words_of(name), words_of(words));
    !wanted.is_empty() && name.windows(wanted.len()).any(|w| w == wanted.as_slice())
}

impl Condition {
    /// Whether it holds for a firing now.
    pub fn holds(&self, firing: &Firing, world: &World<'_>) -> bool {
        let player = world.player.as_ref();
        let name = firing.player.as_ref().map(|p| p.name.as_str()).filter(|n| !n.is_empty()).or_else(|| player.map(|p| p.name.as_str())).unwrap_or("");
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
            Condition::Not { condition } => !condition.holds(firing, world),
            Condition::AnyOf { conditions } => conditions.iter().any(|c| c.holds(firing, world)),
            Condition::NameIs { name: written } => !name.is_empty() && name_is(name, written),
            Condition::NameHas { words } => !name.is_empty() && name_has(name, words),
            Condition::PlayerId { ids } => firing.player.as_ref().is_some_and(|p| !p.id.is_empty() && ids.iter().any(|id| id.eq_ignore_ascii_case(&p.id))),
            Condition::Marked { mark, whom, here } => {
                let (Some(marks), Some((on, about))) = (world.marks, world.ids_of(*whom, firing)) else { return false };
                match marks.holding(mark, &on, &about, firing.server, *here, world.wall) {
                    Some(until) => {
                        world.left.set(Some(until));
                        true
                    }
                    None => false,
                }
            }
            Condition::FirstTime => player.is_some_and(|p| p.first_visit),
            Condition::Visits { span } => player.is_some_and(|p| p.visits > 0 && span.holds(p.visits)),
            Condition::KnownFor { days } => player.and_then(|p| p.first_seen).is_some_and(|first| world.wall - first >= i64::from(*days) * 86_400),
            Condition::Linked => player.is_some_and(|p| p.linked),
            Condition::Team { team } => player.and_then(|p| p.team.as_deref()).is_some_and(|t| t.eq_ignore_ascii_case(team)),
            Condition::Alive => player.is_some_and(|p| p.alive == Some(true)),
            Condition::Kills { span } => tally(player).is_some_and(|t| span.holds(i64::from(t.kills))),
            Condition::Deaths { span } => tally(player).is_some_and(|t| span.holds(i64::from(t.deaths))),
            Condition::Betrayals { span } => tally(player).is_some_and(|t| span.holds(i64::from(t.betrayals))),
            Condition::Suicides { span } => tally(player).is_some_and(|t| span.holds(i64::from(t.suicides))),
            Condition::Muted => player.is_some_and(|p| p.muted),
            Condition::Strikes { span } => player.is_some_and(|p| span.holds(i64::from(p.strikes))),
            Condition::Counter { counter, span } => world.counter_key(counter, firing).is_some() && span.holds(world.counter_value(counter, firing)),
            Condition::Chance { percent } => world.roll() <= *percent,
            Condition::Date { from, to } => {
                let (Ok(from), Ok(to)) = (day_of_year(from), day_of_year(to)) else { return false };
                let at = at_in(world.wall, &world.zone);
                let today = (at.month as u8, at.day as u8);
                if from <= to { today >= from && today <= to } else { today >= from || today <= to }
            }
            Condition::Phase { phase } => world.server(firing.server).filter(|s| s.up).and_then(|s| s.phase.as_deref()).is_some_and(|p| p == phase),
            Condition::TeamSize { team, span } => world
                .server(firing.server)
                .filter(|s| s.up)
                .and_then(|s| s.teams.as_ref())
                .is_some_and(|teams| span.holds(teams.iter().find(|(t, _)| t.eq_ignore_ascii_case(team)).map_or(0, |(_, n)| *n as i64))),
            Condition::TargetRank { rank, or_above } => world.target.as_ref().is_some_and(|(_, r)| if *or_above { r >= rank } else { r == rank }),
            Condition::Tag { tag } => player.and_then(|p| p.tag.as_deref()).is_some_and(|t| t.trim().eq_ignore_ascii_case(tag)),
            Condition::Device { devices } => match player {
                Some(p) => match p.device.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                    Some(device) => devices.iter().any(|d| d.eq_ignore_ascii_case(device)),
                    None => devices.iter().any(|d| d == super::play::NO_DEVICE),
                },
                None => false,
            },
            Condition::Score { team, span } => scores(world, firing).is_some_and(|s| s.iter().find(|(t, _)| t.eq_ignore_ascii_case(team)).is_some_and(|(_, n)| span.holds(*n))),
            Condition::ScoreGap { span } => scores(world, firing).is_some_and(|s| {
                let mut each: Vec<i64> = s.iter().map(|(_, n)| *n).collect();
                each.sort_unstable_by(|a, b| b.cmp(a));
                each.len() >= 2 && span.holds(each[0] - each[1])
            }),
            Condition::NextIs { words } => {
                world.server(firing.server).filter(|s| s.up).and_then(|s| s.next.as_deref()).is_some_and(|next| next.to_lowercase().contains(&words.to_lowercase()))
            }
        }
    }
}

/// The team scores of a firing's server, while it's up and once read.
fn scores<'w>(world: &'w World<'_>, firing: &Firing) -> Option<&'w Vec<(String, i64)>> {
    world.server(firing.server).filter(|s| s.up).and_then(|s| s.scores.as_ref())
}

/// The player's numbers this game, if counted.
fn tally(player: Option<&PlayerNow>) -> Option<Tally> {
    player.and_then(|p| p.tally)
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
            ServerNow { id: 1, name: "Alpha".into(), up: true, count: Some(3), slots: Some(16), fps: Some(58), map: "Guardian".into(), mode: "Team Slayer".into(), on: vec![on("a", Rank::Player, false), on("m", Rank::Moderator, false)], teams: None, ..ServerNow::default() },
            ServerNow { id: 2, name: "Bravo".into(), up: true, count: Some(8), slots: Some(8), fps: Some(31), map: "Valhalla".into(), mode: "Big Team Battle".into(), on: vec![on("x", Rank::Member, true)], teams: None, ..ServerNow::default() },
            ServerNow { id: 3, up: false, ..ServerNow::default() },
            ServerNow { id: 4, up: true, count: Some(0), slots: Some(16), ..ServerNow::default() },
        ]
    }

    /// 2026-12-04, a Friday, 20:00 UTC.
    const FRIDAY_8PM: i64 = 1_796_414_400;

    fn world(servers: &[ServerNow]) -> World<'_> {
        World::new(servers, FRIDAY_8PM, TimeZone::UTC, 7)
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
    fn names_are_matched_whole_or_by_their_words_in_any_case() {
        assert!(name_is("John Halo", "john halo") && name_is(" JOHN HALO ", "John Halo"));
        assert!(!name_is("John Halo Jr", "John Halo") && !name_is("Jon Halo", "John Halo"));
        assert!(name_is("xX Halo Xx", "*halo*") && name_is("HaloKing", "halo*") && name_is("TheHalo", "*halo") && !name_is("TheHaloKing", "*halo"));
        assert!(name_has("xX Halo Master Xx", "halo") && name_has("xX Halo Master Xx", "HALO master"));
        assert!(!name_has("Halone", "halo") && !name_has("Master Halo", "halo master"), "whole words, in order");
    }

    #[test]
    fn the_players_facts_a_mark_a_counter_a_date_and_a_team_size() {
        use crate::event_rules::store::{CounterKey, Counters, MarkKey, Marks};
        use crate::event_rules::{Counter, CounterOf, Reset, Someone, Span, Whom};
        let mut servers = servers();
        servers[0].teams = Some(vec![("red".into(), 5), ("blue".into(), 3)]);
        servers[0].phase = Some("in_game".into());
        let mut marks = Marks::new();
        marks.put(MarkKey { name: "regular".into(), player: "a".into(), about: String::new(), server: 0 }, Some(FRIDAY_8PM + 600));
        let mut counters = Counters::new();
        counters.set(CounterKey { name: "games".into(), player: "a".into(), server: 0 }, "", 12);
        let mut w = world(&servers);
        w.marks = Some(&marks);
        w.counters = Some(&counters);
        w.player = Some(PlayerNow { id: "a".into(), name: "Alpha".into(), visits: 1, first_visit: true, team: Some("red".into()), tally: Some(Tally { kills: 12, deaths: 3, betrayals: 1, suicides: 0 }), ..PlayerNow::default() });
        let here = on_server(1);
        let marked = Condition::Marked { mark: "regular".into(), whom: Whom::one(Someone::Player), here: false };
        assert!(marked.holds(&here, &w));
        assert_eq!(w.left.get(), Some(Some(FRIDAY_8PM + 600)), "{{left}}: the mark that matched");
        assert!(!Condition::Marked { mark: "regular".into(), whom: Whom::one(Someone::Player), here: true }.holds(&here, &w), "made for every server, not this one");
        assert!(Condition::FirstTime.holds(&here, &w) && Condition::Visits { span: Span::at_most(1) }.holds(&here, &w));
        assert!(Condition::Team { team: "red".into() }.holds(&here, &w) && !Condition::Alive.holds(&here, &w));
        assert!(Condition::Kills { span: Span::at_least(10) }.holds(&here, &w) && !Condition::Betrayals { span: Span::at_least(2) }.holds(&here, &w));
        let games = Counter { name: "games".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Never };
        assert!(Condition::Counter { counter: games.clone(), span: Span::at_least(12) }.holds(&here, &w));
        assert!(!Condition::Counter { counter: Counter { reset: Reset::Daily, ..games }, span: Span::at_least(1) }.holds(&here, &w), "another period: 0");
        assert!(Condition::TeamSize { team: "red".into(), span: Span::at_least(5) }.holds(&here, &w));
        assert!(Condition::TeamSize { team: "green".into(), span: Span::at_most(0) }.holds(&here, &w), "a team with nobody: 0");
        assert!(Condition::Phase { phase: "in_game".into() }.holds(&here, &w) && !Condition::Phase { phase: "lobby".into() }.holds(&here, &w));
        // 4 December 2026 in UTC: wrapping past New Year
        assert!(Condition::Date { from: "12-01".into(), to: "12-31".into() }.holds(&here, &w));
        assert!(Condition::Date { from: "11-30".into(), to: "01-05".into() }.holds(&here, &w));
        assert!(!Condition::Date { from: "12-24".into(), to: "12-26".into() }.holds(&here, &w));
        let any = Condition::AnyOf { conditions: vec![Condition::Muted, Condition::Linked, Condition::FirstTime] };
        assert!(any.holds(&here, &w) && !Condition::Not { condition: Box::new(any) }.holds(&here, &w));
        // A chance: over many rolls, about as often as it says
        let held = (0..1000).filter(|_| Condition::Chance { percent: 25 }.holds(&here, &w)).count();
        assert!((150..350).contains(&held), "{held} of 1000");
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
