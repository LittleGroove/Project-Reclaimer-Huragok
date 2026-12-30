//! The triggers kept by the clock (stage 2): `down` and `back` (each `down` rule on its own, P21), `every` (each
//! server's clock from when it was first seen up, as interval messages are), `at` (five clock fields in the rule's
//! zone, else this machine's, P22); a firing and what it carries; and the limits (the cooldown per rule, server and
//! player; the most an hour per rule and server, P21). Pure: the clocks and the zone are passed in.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp};

use super::clock::{At, Clock};
use super::watch::{Moment, Who};
use super::{EventRule, Trigger};

/// A server as the clock-kept triggers see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// Its id.
    pub id: i64,
    /// Its console is signed in.
    pub up: bool,
    /// Since when it's been down (wall clock), for an outage: never a stop or restart made on purpose.
    pub down_since: Option<i64>,
}

/// One rule firing on one server: what its conditions, its limits and its steps work from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Firing {
    /// The rule.
    pub rule: i64,
    /// The server.
    pub server: i64,
    /// The trigger's player (a vote's caller, P21).
    pub player: Option<Who>,
    /// A vote's target, as the vote names them.
    pub target: Option<String>,
    /// A kill's victim.
    pub victim: Option<Who>,
    /// The medal.
    pub medal: Option<String>,
    /// The kills a moment counts.
    pub kills: Option<u32>,
    /// How long the server's been down, seconds.
    pub down: Option<u64>,
    /// A kill's or a death's killer.
    pub killer: Option<Who>,
    /// What a chat trigger caught: the words, as listed.
    pub words: Option<String>,
    /// A reason the trigger carries (the anti-cheat's words).
    pub reason: Option<String>,
    /// How many days a player was away (`back_after`).
    pub away: Option<u64>,
    /// A rank given or taken.
    pub rank: Option<crate::rank::Rank>,
    /// Fired by a rule's count step: its own count steps fire no counter trigger (counters can't loop rules).
    pub from_count: bool,
    /// A vote's target's player ID, when the event names them by it (the vote gate's, R10).
    pub target_id: Option<String>,
    /// A vote gate's call, for its answer.
    pub call: Option<u64>,
    /// The team a moment is about (`team_score`): `{team}` when there's no player.
    pub team: Option<String>,
    /// The answer that won a poll (`{answer}`).
    pub answer: Option<String>,
    /// The bot a `bot_join` or `bot_leave` is about (`{bot}`, `{bot_id}`): never the trigger's player.
    pub bot: Option<Who>,
    /// The panel whose button was pressed (`{panel}`).
    pub panel: Option<String>,
    /// The button pressed, by its label (`{button}`).
    pub button: Option<String>,
}

impl Firing {
    /// A rule answering a moment.
    pub fn of(rule: i64, server: i64, moment: &Moment) -> Firing {
        let mut firing = Firing { rule, server, player: moment.player().cloned(), ..Firing::default() };
        match moment {
            Moment::Medal { medal, .. } => firing.medal = Some(medal.clone()),
            Moment::FirstKill { player, victim } | Moment::Betrayal { player, victim } => {
                firing.victim = Some(victim.clone());
                firing.killer = Some(player.clone());
            }
            Moment::Kills { player, victim, kills } => {
                firing.victim = Some(victim.clone());
                firing.killer = Some(player.clone());
                firing.kills = Some(*kills);
            }
            Moment::Vote { target, .. } => firing.target = Some(target.clone()),
            Moment::Death { victim, killer } => {
                firing.victim = Some(victim.clone());
                firing.killer = killer.clone();
            }
            // By their own hand or the world's: no killer to name or count
            Moment::Suicide { player } => firing.victim = Some(player.clone()),
            Moment::BackAfter { days, .. } => firing.away = Some(*days),
            Moment::RankGiven { rank, .. } | Moment::RankTaken { was: rank, .. } => firing.rank = Some(*rank),
            Moment::Cheat { detail, .. } => firing.reason = Some(detail.clone()),
            Moment::Counter { .. } => firing.from_count = true,
            Moment::VoteGate { target, call, .. } => {
                firing.target = target.as_ref().map(|t| t.name.clone());
                firing.target_id = target.as_ref().map(|t| t.id.clone()).filter(|id| !id.is_empty());
                firing.call = Some(*call);
            }
            Moment::VoteEnded { target, .. } => firing.target = (!target.is_empty()).then(|| target.clone()),
            Moment::Refused { reason, .. } => firing.reason = Some(reason.clone()),
            Moment::TeamScore { team, .. } => firing.team = Some(team.clone()),
            Moment::PollDecided { winner, .. } => firing.answer = winner.clone(),
            Moment::BotJoin { bot } => firing.bot = Some(bot.clone()),
            Moment::BotLeave { bot, reason } => {
                firing.bot = Some(bot.clone());
                firing.reason = Some(super::play::bot_left(reason.as_deref()));
            }
            Moment::PanelPress { panel, button, .. } => {
                firing.panel = Some(panel.clone());
                firing.button = Some(button.clone());
            }
            _ => {}
        }
        firing
    }

    /// The player's ID for the limits ('' for none).
    pub fn player_id(&self) -> &str {
        self.player.as_ref().map_or("", |p| p.id.as_str())
    }
}

/// Why a firing is held back by its rule's limits, or none.
pub fn held(rule: &EventRule, last: Option<i64>, in_hour: u32, now: i64) -> Option<String> {
    if let Some(last) = last
        && rule.cooldown > 0
        && now - last < i64::from(rule.cooldown)
    {
        return Some(format!("its cooldown of {} s isn't over", rule.cooldown));
    }
    if rule.per_hour > 0 && in_hour >= rule.per_hour {
        return Some(format!("it fired {in_hour} times in the last hour on this server, its most"));
    }
    None
}

/// The most minutes an `at` rule's time is made up late: a loop held up, or Huragok started again (an update, a
/// keeper's fresh start), over its minute. A time longer gone than this is let go.
pub const AT_LATE_MOST: i64 = 5;
/// The most minutes a clock change can skip whose fixed times are made up (summer time is one hour; a zone's change
/// of offset rarely more).
const SKIPPED_MOST: u32 = 180;

/// The clock-kept triggers' state.
#[derive(Debug, Default)]
pub struct Timers {
    /// `every`: when each (rule, server)'s clock last started (it was first seen up, or the rule last fired there).
    /// Its next time is the rule's period on from then, the period as it is now, so an edit counts from there.
    every: HashMap<(i64, i64), Instant>,
    /// `down`: each (rule, server) said for the outage under way.
    down_said: HashSet<(i64, i64)>,
    /// Servers an outage was said for, until they're back: a `down` firing carried out ([`Timers::said_outage`]),
    /// never one its conditions or limits held back.
    outage_said: HashSet<i64>,
    /// Servers down at the last tick.
    down_seen: HashSet<i64>,
    /// `at`: each rule's last minute looked at (seconds since 1970, divided by 60), or the minute of its last run as
    /// kept when Huragok started ([`Timers::at_ran`]).
    at_last: HashMap<i64, i64>,
    /// Zones by name, read once.
    zones: HashMap<String, TimeZone>,
}

impl Timers {
    /// None yet.
    pub fn new() -> Timers {
        Timers::default()
    }

    /// A `down` rule's firing on a server was carried out (past its conditions and limits): the outage was said, so
    /// the `back` rules fire when it's up again. One held back says nothing, and earns no "back".
    pub fn said_outage(&mut self, server: i64) {
        self.outage_said.insert(server);
    }

    /// When an `at` rule last ran, as its runs keep it (Vergil reads it once, as it starts or the rule is first read):
    /// the first look then makes up a time due since, at most [`AT_LATE_MOST`] minutes late, so a restart over its
    /// minute doesn't lose it, nor say it twice. A rule looked at already, or that never ran, is left as it is (its
    /// first look only looks).
    pub fn at_ran(&mut self, rule: i64, wall: Option<i64>) {
        if let Some(wall) = wall {
            self.at_last.entry(rule).or_insert(wall.div_euclid(60));
        }
    }

    /// Whether Vergil's looked at an `at` rule yet (or been told when it last ran).
    pub fn at_known(&self, rule: i64) -> bool {
        self.at_last.contains_key(&rule)
    }

    /// One tick: each clock-kept rule that fires now, on which server, with its firing. Only rules that are on.
    pub fn tick(&mut self, rules: &[EventRule], servers: &[Seen], mono: Instant, wall: i64, local: &TimeZone) -> Vec<Firing> {
        let mut out = Vec::new();
        let minute = wall.div_euclid(60);
        for rule in rules.iter().filter(|r| r.on) {
            let in_scope = || servers.iter().filter(|s| rule.servers.takes(s.id));
            match &rule.when {
                Trigger::Down { seconds } => {
                    for server in in_scope() {
                        let Some(since) = server.down_since.filter(|_| !server.up) else { continue };
                        let down = (wall - since).max(0) as u64;
                        if down >= u64::from(*seconds) && self.down_said.insert((rule.id, server.id)) {
                            out.push(Firing { rule: rule.id, server: server.id, down: Some(down), ..Firing::default() });
                        }
                    }
                }
                Trigger::Every { minutes } => {
                    let period = Duration::from_secs(u64::from(*minutes) * 60);
                    for server in in_scope().filter(|s| s.up) {
                        let key = (rule.id, server.id);
                        let started = *self.every.entry(key).or_insert(mono);
                        if mono >= started + period {
                            // A stall fires once, never a burst of the periods missed
                            self.every.insert(key, mono);
                            out.push(Firing { rule: rule.id, server: server.id, ..Firing::default() });
                        }
                    }
                }
                Trigger::At { clock } => {
                    let Some(before) = self.at_last.insert(rule.id, minute) else {
                        continue; // the first look (a start mid-minute) only looks
                    };
                    if before >= minute {
                        continue; // this minute looked at already (or the clock set back)
                    }
                    let Ok(clock) = Clock::parse(clock) else { continue };
                    let zone = match &rule.zone {
                        Some(name) => match self.zones.get(name) {
                            Some(zone) => zone.clone(),
                            None => match TimeZone::get(name) {
                                Ok(zone) => self.zones.entry(name.clone()).or_insert(zone).clone(),
                                Err(_) => continue,
                            },
                        },
                        None => local.clone(),
                    };
                    // Every minute since the last looked at, a few at most (a loop held up, a restart): once, not
                    // a burst
                    let since = (before + 1).max(minute - (AT_LATE_MOST - 1));
                    if !(since..=minute).any(|m| at_due(&clock, m, &zone)) {
                        continue;
                    }
                    for server in in_scope().filter(|s| s.up) {
                        out.push(Firing { rule: rule.id, server: server.id, ..Firing::default() });
                    }
                }
                _ => {}
            }
        }
        // Back: a server up again after an outage some `down` rule said, for each `back` rule of it
        for server in servers {
            if !server.up {
                self.down_seen.insert(server.id);
                continue;
            }
            if self.down_seen.remove(&server.id) {
                self.down_said.retain(|(_, s)| *s != server.id);
                if self.outage_said.remove(&server.id) {
                    for rule in rules.iter().filter(|r| r.on && r.when == Trigger::Back && r.servers.takes(server.id)) {
                        out.push(Firing { rule: rule.id, server: server.id, ..Firing::default() });
                    }
                }
            }
        }
        // What's no longer a rule (or a server) is forgotten
        let ids: HashSet<i64> = rules.iter().map(|r| r.id).collect();
        let known: HashSet<i64> = servers.iter().map(|s| s.id).collect();
        self.every.retain(|(rule, server), _| ids.contains(rule) && known.contains(server));
        self.at_last.retain(|rule, _| ids.contains(rule));
        out
    }
}

/// Whether an `at` rule's clock is due at a minute (seconds since 1970, divided by 60) in its zone. A time of day
/// ([`Clock::fixed_time`]) as cron has it at a change of the clocks: one they go back over comes twice and is due at
/// the first only; one they go forward over never comes, and is due as they go forward. A clock that runs every so
/// often goes by the clock as it reads.
fn at_due(clock: &Clock, minute: i64, zone: &TimeZone) -> bool {
    let Ok(stamp) = Timestamp::from_second(minute * 60) else { return false };
    let civil = zone.to_datetime(stamp);
    if clock.fixed_time() {
        if let AmbiguousOffset::Fold { before, after } = zone.to_ambiguous_timestamp(civil).offset()
            && before != after
            && zone.to_offset(stamp) == after
        {
            return false; // the second time round
        }
        if let Ok(previous) = Timestamp::from_second(minute * 60 - 60) {
            let mut skipped = zone.to_datetime(previous);
            for _ in 0..SKIPPED_MOST {
                skipped = match skipped.checked_add(SignedDuration::from_mins(1)) {
                    Ok(next) if next < civil => next,
                    _ => break,
                };
                if clock.matches(at_of(skipped)) {
                    return true;
                }
            }
        }
    }
    clock.matches(at_of(civil))
}

/// A civil time as a clock reads it.
fn at_of(civil: jiff::civil::DateTime) -> At {
    At {
        minute: civil.minute() as u32,
        hour: civil.hour() as u32,
        day: civil.day() as u32,
        month: civil.month() as u32,
        weekday: civil.weekday().to_sunday_zero_offset() as u32,
    }
}

/// A moment on the clock in a zone.
pub fn at_in(wall: i64, zone: &TimeZone) -> At {
    let Ok(stamp) = Timestamp::from_second(wall) else { return At { minute: 0, hour: 0, day: 1, month: 1, weekday: 4 } };
    at_of(zone.to_datetime(stamp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_rules::{Scope, Step, Where};

    fn rule(id: i64, when: Trigger) -> EventRule {
        let mut rule = EventRule::new("r", when, vec![Step::Say { to: Where::Here, text: "x".into(), color: None }]);
        rule.id = id;
        rule
    }

    fn up(id: i64) -> Seen {
        Seen { id, up: true, down_since: None }
    }

    fn down(id: i64, since: i64) -> Seen {
        Seen { id, up: false, down_since: Some(since) }
    }

    /// 2026-12-04 (a Friday) 20:00 UTC, in seconds.
    const FRIDAY_8PM: i64 = 1_796_414_400;

    #[test]
    fn every_counts_from_when_each_server_was_first_seen_up_and_a_stall_fires_once() {
        let mut timers = Timers::new();
        let rules = [rule(1, Trigger::Every { minutes: 5 })];
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert!(timers.tick(&rules, &[up(1), down(2, 0)], at(0), 0, &TimeZone::UTC).is_empty());
        assert!(timers.tick(&rules, &[up(1), up(2)], at(120), 120, &TimeZone::UTC).is_empty(), "Bravo's clock starts now");
        let fired: Vec<i64> = timers.tick(&rules, &[up(1), up(2)], at(300), 300, &TimeZone::UTC).iter().map(|f| f.server).collect();
        assert_eq!(fired, [1]);
        let fired: Vec<i64> = timers.tick(&rules, &[up(1), up(2)], at(420), 420, &TimeZone::UTC).iter().map(|f| f.server).collect();
        assert_eq!(fired, [2]);
        // Stalled for three periods: once
        assert_eq!(timers.tick(&rules, &[up(1), down(2, 500)], at(1300), 1300, &TimeZone::UTC).len(), 1);
        assert!(timers.tick(&rules, &[up(1), down(2, 500)], at(1301), 1301, &TimeZone::UTC).is_empty());
        // Off: nothing
        let mut off = rules[0].clone();
        off.on = false;
        assert!(timers.tick(&[off], &[up(1)], at(5000), 5000, &TimeZone::UTC).is_empty());
    }

    #[test]
    fn an_every_rules_changed_period_counts_from_its_last_firing_not_after_the_old_one_runs_out() {
        // A daily rule made every 5 minutes (the same rule, its id kept): every 5 minutes from when its clock started
        let daily = rule(1, Trigger::Every { minutes: 1440 });
        let every_five = EventRule { when: Trigger::Every { minutes: 5 }, ..daily.clone() };
        let mut timers = Timers::new();
        let t0 = Instant::now();
        let at = |minute: u64| t0 + Duration::from_secs(minute * 60);
        assert!(timers.tick(std::slice::from_ref(&daily), &[up(1)], at(0), 0, &TimeZone::UTC).is_empty());
        let fired: usize = (1..=60).map(|m| timers.tick(std::slice::from_ref(&every_five), &[up(1)], at(m), (m * 60) as i64, &TimeZone::UTC).len()).sum();
        assert_eq!(fired, 12, "at 5, 10 … 60 minutes, not nothing until tomorrow");
        // Made longer again: from its last firing (60), not one more at the old short period
        let hourly = EventRule { when: Trigger::Every { minutes: 60 }, ..daily };
        let fired: Vec<u64> = (61..=180).filter(|m| !timers.tick(std::slice::from_ref(&hourly), &[up(1)], at(*m), (*m * 60) as i64, &TimeZone::UTC).is_empty()).collect();
        assert_eq!(fired, [120, 180]);
    }

    #[test]
    fn each_down_rule_fires_on_its_own_and_back_only_after_one_did() {
        let mut timers = Timers::new();
        let rules = [rule(1, Trigger::Down { seconds: 60 }), rule(2, Trigger::Down { seconds: 600 }), rule(3, Trigger::Back)];
        let t0 = Instant::now();
        let tick = |timers: &mut Timers, servers: &[Seen], wall: i64| timers.tick(&rules, servers, t0, wall, &TimeZone::UTC);
        assert!(tick(&mut timers, &[down(1, 1000)], 1059).is_empty());
        let fired = tick(&mut timers, &[down(1, 1000)], 1060);
        assert_eq!(fired.iter().map(|f| (f.rule, f.down)).collect::<Vec<_>>(), [(1, Some(60))]);
        timers.said_outage(1); // Vergil carried it out
        assert!(tick(&mut timers, &[down(1, 1000)], 1100).is_empty(), "once an outage");
        let fired = tick(&mut timers, &[down(1, 1000)], 1600);
        assert_eq!(fired.iter().map(|f| f.rule).collect::<Vec<_>>(), [2], "the longer one fires too (P21: ONI RCON's one flag stopped it)");
        let fired = tick(&mut timers, &[up(1)], 1700);
        assert_eq!(fired.iter().map(|f| f.rule).collect::<Vec<_>>(), [3]);
        assert!(tick(&mut timers, &[up(1)], 1701).is_empty());
        // A short outage nobody said: no back
        tick(&mut timers, &[down(1, 2000)], 2010);
        assert!(tick(&mut timers, &[up(1)], 2020).is_empty());
        // A `down` firing held back (its conditions, its cooldown) said nothing: no back either
        assert_eq!(tick(&mut timers, &[down(1, 3000)], 3060).len(), 1);
        assert!(tick(&mut timers, &[up(1)], 3070).is_empty());
        // A stop on purpose has no outage (down_since none)
        assert!(tick(&mut timers, &[Seen { id: 1, up: false, down_since: None }], 5000).is_empty());
    }

    #[test]
    fn at_fires_each_matching_minute_once_in_the_rules_zone_or_this_machines() {
        let mut timers = Timers::new();
        let friday = rule(1, Trigger::At { clock: "0 20 * * 5".into() });
        let mut london = rule(2, Trigger::At { clock: "0 20 * * 5".into() });
        london.zone = Some("Europe/London".into());
        let mut new_york = rule(3, Trigger::At { clock: "0 15 * * 5".into() });
        new_york.zone = Some("America/New_York".into());
        let rules = [friday, london, new_york];
        let t0 = Instant::now();
        assert!(timers.tick(&rules, &[up(1)], t0, FRIDAY_8PM - 60, &TimeZone::UTC).is_empty(), "the first look only looks");
        let fired: Vec<i64> = timers.tick(&rules, &[up(1), down(2, 0)], t0, FRIDAY_8PM, &TimeZone::UTC).iter().map(|f| f.rule).collect();
        assert_eq!(fired, [1, 2, 3], "20:00 UTC is 20:00 in London in December and 15:00 in New York; on up servers only");
        assert!(timers.tick(&rules, &[up(1)], t0, FRIDAY_8PM + 30, &TimeZone::UTC).is_empty(), "once a minute");
        // This machine's own zone when the rule names none (P22)
        let mut timers = Timers::new();
        let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
        timers.tick(&rules[..1], &[up(1)], t0, FRIDAY_8PM - 60, &tokyo);
        assert!(timers.tick(&rules[..1], &[up(1)], t0, FRIDAY_8PM, &tokyo).is_empty(), "20:00 UTC is 05:00 Saturday in Tokyo");
        assert_eq!(at_in(FRIDAY_8PM, &tokyo), At { minute: 0, hour: 5, day: 5, month: 12, weekday: 6 });
    }

    fn at_rule(id: i64, clock: &str, zone: &str) -> EventRule {
        let mut r = rule(id, Trigger::At { clock: clock.into() });
        r.zone = Some(zone.into());
        r
    }

    fn second(text: &str) -> i64 {
        text.parse::<Timestamp>().unwrap().as_second()
    }

    /// How many times a rule fires, ticking once a minute (on the minute + 1 s) from `from` to `to` (UTC).
    fn fired_each_minute(r: &EventRule, from: &str, to: &str) -> usize {
        let mut timers = Timers::new();
        let (from, to) = (second(from), second(to));
        let t0 = Instant::now();
        (0..)
            .map(|n| from + 1 + n * 60)
            .take_while(|wall| *wall <= to)
            .map(|wall| timers.tick(std::slice::from_ref(r), &[up(1)], t0 + Duration::from_secs((wall - from) as u64), wall, &TimeZone::UTC).len())
            .sum()
    }

    #[test]
    fn a_time_of_day_fires_once_on_the_nights_the_clocks_change_as_cron_has_it() {
        // Europe/London, Sunday 25 October 2026: 02:00 BST is 01:00 GMT again, so 01:00-01:59 comes twice
        let half_one = at_rule(1, "30 1 * * *", "Europe/London");
        assert_eq!(fired_each_minute(&half_one, "2026-10-24T22:00:00Z", "2026-10-25T04:00:00Z"), 1, "the first 01:30 only");
        // Sunday 29 March 2026: 01:00 GMT becomes 02:00 BST, so 01:00-01:59 never comes: said as the clocks go forward
        assert_eq!(fired_each_minute(&half_one, "2026-03-28T22:00:00Z", "2026-03-29T04:00:00Z"), 1, "the skipped time's, at the change");
        // New York, a weekly 02:00 (the audit's): once in November and once in March
        let weekly = at_rule(2, "0 2 * * 0", "America/New_York");
        assert_eq!(fired_each_minute(&weekly, "2026-11-01T04:00:00Z", "2026-11-01T09:00:00Z"), 1);
        assert_eq!(fired_each_minute(&weekly, "2026-03-08T05:00:00Z", "2026-03-08T09:00:00Z"), 1);
        // Every so often goes by the clock as it reads: each quarter hour of the hour that comes twice, none in the
        let quarters = at_rule(3, "*/15 * * * *", "Europe/London");
        // one skipped (from 00:00 UTC; the first look, a minute before, only looks)
        assert_eq!(fired_each_minute(&quarters, "2026-10-24T23:59:00Z", "2026-10-25T01:59:00Z"), 8);
        assert_eq!(fired_each_minute(&quarters, "2026-03-28T23:59:00Z", "2026-03-29T01:59:00Z"), 8);
        // No change, no difference: every day at 01:30 once
        assert_eq!(fired_each_minute(&half_one, "2026-12-01T00:00:00Z", "2026-12-04T00:00:00Z"), 3);
    }

    #[test]
    fn a_tick_held_up_over_the_minute_or_a_restart_says_it_late_once_and_never_twice() {
        // Friday 4 December 2026, 20:00 UTC: game night. The loop is held up 90 s across the minute (a slow disk)
        let night = at_rule(1, "0 20 * * 5", "UTC");
        let rules = std::slice::from_ref(&night);
        let t0 = Instant::now();
        let mut timers = Timers::new();
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM - 30, &TimeZone::UTC).is_empty());
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM - 20, &TimeZone::UTC).is_empty());
        assert_eq!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 70, &TimeZone::UTC).len(), 1, "said late once, not never");
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 80, &TimeZone::UTC).is_empty());
        // Too long gone: let go
        let mut timers = Timers::new();
        timers.tick(rules, &[up(1)], t0, FRIDAY_8PM - 30, &TimeZone::UTC);
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + AT_LATE_MOST * 60, &TimeZone::UTC).is_empty());
        // Huragok started again at 20:00:30 (an update at 19:59:58): its last run, last Friday, is the last look
        let mut timers = Timers::new();
        timers.at_ran(1, Some(FRIDAY_8PM - 7 * 86400 + 2));
        assert!(timers.at_known(1));
        assert_eq!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 30, &TimeZone::UTC).len(), 1, "made up at the first look");
        // Started again after it ran (at 20:00:01): nothing twice
        let mut timers = Timers::new();
        timers.at_ran(1, Some(FRIDAY_8PM + 1));
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 40, &TimeZone::UTC).is_empty());
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 100, &TimeZone::UTC).is_empty());
        // A rule that never ran: its first look only looks, as before
        let mut timers = Timers::new();
        timers.at_ran(1, None);
        assert!(!timers.at_known(1));
        assert!(timers.tick(rules, &[up(1)], t0, FRIDAY_8PM + 30, &TimeZone::UTC).is_empty());
    }

    #[test]
    fn the_limits_are_the_cooldown_for_a_server_and_player_and_the_hour_for_a_server() {
        let mut r = rule(1, Trigger::Join);
        r.cooldown = 60;
        r.per_hour = 2;
        assert_eq!(held(&r, None, 0, 1000), None);
        assert!(held(&r, Some(950), 0, 1000).unwrap().contains("cooldown"));
        assert_eq!(held(&r, Some(940), 1, 1000), None);
        assert!(held(&r, Some(900), 2, 1000).unwrap().contains("2 times in the last hour"));
        r.cooldown = 0;
        assert_eq!(held(&r, Some(1000), 0, 1000), None, "no cooldown");
        let scoped = EventRule { servers: Scope::Some(vec![2]), ..rule(5, Trigger::Every { minutes: 1 }) };
        let mut timers = Timers::new();
        let t0 = Instant::now();
        timers.tick(std::slice::from_ref(&scoped), &[up(1), up(2)], t0, 0, &TimeZone::UTC);
        let fired = timers.tick(&[scoped], &[up(1), up(2)], t0 + Duration::from_secs(60), 60, &TimeZone::UTC);
        assert_eq!(fired.iter().map(|f| f.server).collect::<Vec<_>>(), [2], "its servers alone");
    }

    #[test]
    fn a_firing_carries_what_its_moment_says() {
        let p = Who::new("a", "Alpha");
        let v = Who::new("b", "Bravo");
        let f = Firing::of(4, 1, &Moment::Kills { player: p.clone(), victim: v.clone(), kills: 25 });
        assert_eq!((f.player.as_ref(), f.victim.as_ref(), f.kills, f.player_id()), (Some(&p), Some(&v), Some(25), "a"));
        let f = Firing::of(4, 1, &Moment::Vote { caller: p.clone(), subject: "kick".into(), target: "Bravo".into() });
        assert_eq!((f.player, f.target.as_deref()), (Some(p), Some("Bravo")));
        assert_eq!(Firing::of(4, 1, &Moment::GameStart).player_id(), "");
    }
}
