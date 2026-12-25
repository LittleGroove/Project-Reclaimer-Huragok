//! The planner (stage 4): a firing becomes the steps it takes, everything decided now (the text filled in, whom it
//! reaches, which of a `say_in_turn`'s messages is next), as ONI RCON's spec plans a run before carrying it out
//! (`design/oni-rcon/07` §5). Pure, so the dry run (stage 5) plans with the same code and shows exactly what would be
//! sent. Also here: the placeholders filled in ([`fill`], one renderer for rules now and anything later, §6) and the
//! chat limit ([`ChatLimit`], §9: 20 lines a server in any minute, across every rule). The dry run's made-up firing
//! ([`made_up`], §14) is here too.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::blocks::{Place, Step, Trigger, Where};
use super::conditions::World;
use super::timers::{Firing, at_in};
use super::watch::Who;
use super::words::{MESSAGE_MOST, hidden};
use super::EventRule;
use crate::rank::Rank;

/// Whom a dry run asked for by hand makes up for a trigger's player: nobody who plays (an ID of 64 zeros, which a
/// server refuses to tell anything).
pub const EXAMPLE_ID: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// A made-up firing of a rule on a server, for a dry run asked for by hand (stage 5, `design/oni-rcon/07` §14): the
/// trigger's player, victim, target, medal, kills and time down made up in Huragok's own example words, and the frame
/// rate a frame-rate trigger would have read; whom its steps reach is planned with the servers as they are.
pub fn made_up(rule: &EventRule, server: i64) -> (Firing, Option<u32>) {
    let mut firing = Firing { rule: rule.id, server, ..Firing::default() };
    if rule.when.has_player() {
        firing.player = Some(Who::new(EXAMPLE_ID, "Example Player"));
    }
    let victim = || Some(Who::new("", "Example Victim"));
    let mut fps = None;
    match &rule.when {
        Trigger::Medal { medals } => firing.medal = Some(medals.first().cloned().unwrap_or_else(|| "Perfection".to_owned())),
        Trigger::FirstKill => {
            firing.victim = victim();
            firing.kills = Some(1);
        }
        Trigger::KillsReached { kills } => {
            firing.victim = victim();
            firing.kills = Some(*kills);
        }
        Trigger::Betrayal => firing.victim = victim(),
        Trigger::Vote { .. } => firing.target = Some("Example Target".to_owned()),
        Trigger::Down { seconds } => firing.down = Some(u64::from(*seconds)),
        Trigger::FrameRateUnder { fps: under } => fps = Some(under.saturating_sub(1)),
        Trigger::FrameRateBack { fps: back } => fps = Some(*back),
        _ => {}
    }
    (firing, fps)
}

/// The most `say` and `tell` lines rules send a server in any [`CHAT_WINDOW`].
pub const CHAT_MOST: usize = 20;
/// The chat limit's window.
pub const CHAT_WINDOW: Duration = Duration::from_secs(60);

/// One step, planned: what's sent where, or why there's nothing to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    /// A line everyone on a server reads.
    Say {
        /// The server.
        server: i64,
        /// The line, filled in.
        text: String,
    },
    /// A private line for one player, on the server they're on.
    Tell {
        /// The server.
        server: i64,
        /// Whom.
        player: Who,
        /// The line, filled in.
        text: String,
    },
    /// The vote under way on a server, cancelled.
    CancelVote {
        /// The server.
        server: i64,
    },
    /// A server's teams shuffled.
    Shuffle {
        /// The server.
        server: i64,
    },
    /// A player moved to a team.
    Move {
        /// The server.
        server: i64,
        /// Whom.
        player: Who,
        /// One of [`super::TEAMS`].
        team: String,
    },
    /// The next step goes this much later.
    Wait {
        /// Seconds.
        seconds: u32,
    },
    /// A post in a Discord channel, through the bot's outbox.
    Post {
        /// The channel's id.
        channel: String,
        /// The post, filled in (as a dry run shows it).
        text: String,
        /// The rule's own words, placeholders and all, and each placeholder's value apart: the bot fills them in
        /// itself, each value cleaned as it cleans a player's words for Discord and the host's words as they are
        /// (audit 2026-12-07, D3).
        template: String,
        /// Each placeholder's value, as it came.
        values: BTreeMap<String, String>,
    },
    /// A step that came to nothing as it was planned, and why ("tell the staff: nobody of that rank is on").
    Nothing(String),
}

impl Planned {
    /// In a few words, as a run's result names it: `say on Alpha`, `tell Bravo Player on Alpha`, `wait 5 s`.
    pub fn words(&self, world: &World<'_>) -> String {
        match self {
            Planned::Say { server, .. } => format!("say on {}", world.name(*server)),
            Planned::Tell { server, player, .. } => format!("tell {} on {}", shown(player), world.name(*server)),
            Planned::CancelVote { server } => format!("cancel the vote on {}", world.name(*server)),
            Planned::Shuffle { server } => format!("shuffle the teams on {}", world.name(*server)),
            Planned::Move { server, player, team } => format!("move {} to {} team on {}", shown(player), titled(team), world.name(*server)),
            Planned::Wait { seconds } => format!("wait {seconds} s"),
            Planned::Post { .. } => "post to Discord".to_owned(),
            Planned::Nothing(why) => why.clone(),
        }
    }

    /// In full, as a dry run shows it: what's said or posted where, in its words.
    pub fn told(&self, world: &World<'_>) -> String {
        match self {
            Planned::Say { text, .. } | Planned::Tell { text, .. } => format!("{}: “{text}”", self.words(world)),
            Planned::Post { channel, text, .. } => format!("post in Discord's channel {channel}: “{text}”"),
            other => other.words(world),
        }
    }

    /// Whether it's a line of chat (the chat limit counts it).
    pub fn chat(&self) -> bool {
        matches!(self, Planned::Say { .. } | Planned::Tell { .. })
    }
}

/// A player as a run names them: their name, else the start of their ID.
fn shown(player: &Who) -> String {
    if player.name.trim().is_empty() { player.id.chars().take(8).collect() } else { player.name.clone() }
}

/// A team's word as players read it: `Blue`.
pub fn titled(team: &str) -> String {
    let mut chars = team.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Which of each `say_in_turn`'s messages is next, by rule, step and server: each server takes its own turns. Kept in
/// the database too (`event_rule_turns`, schema 13), so the turns carry on across restarts ([`Turns::load`],
/// [`Turns::take_moved`]: decided 22 December 2026).
#[derive(Clone, Debug, Default)]
pub struct Turns {
    next: HashMap<(i64, usize, i64), usize>,
    /// Those moved on since they were last kept: (rule, step, server) and its next.
    moved: HashMap<(i64, usize, i64), usize>,
}

impl Turns {
    /// None taken yet.
    pub fn new() -> Turns {
        Turns::default()
    }

    /// The turns as they were kept: (rule, step, server, the next message's place).
    pub fn load(&mut self, kept: impl IntoIterator<Item = (i64, usize, i64, usize)>) {
        for (rule, step, server, next) in kept {
            self.next.insert((rule, step, server), next);
        }
    }

    /// The message to say now (an index into `count` of them), and the next one after it.
    pub fn take(&mut self, rule: i64, step: usize, server: i64, count: usize) -> usize {
        let next = self.next.entry((rule, step, server)).or_insert(0);
        let now = *next % count.max(1);
        *next = (now + 1) % count.max(1);
        self.moved.insert((rule, step, server), *next);
        now
    }

    /// Those moved on since the last look, to keep: (rule, step, server, the next message's place).
    pub fn take_moved(&mut self) -> Vec<(i64, usize, i64, usize)> {
        self.moved.drain().map(|((rule, step, server), next)| (rule, step, server, next)).collect()
    }

    /// The message that would be said now, nothing taken (a dry run asked for by hand).
    pub fn peek(&self, rule: i64, step: usize, server: i64, count: usize) -> usize {
        self.next.get(&(rule, step, server)).copied().unwrap_or(0) % count.max(1)
    }

    /// What isn't a rule any more (or a server) forgotten.
    pub fn keep(&mut self, rules: &[i64], servers: &[i64]) {
        self.next.retain(|(rule, _, server), _| rules.contains(rule) && servers.contains(server));
    }
}

/// The chat limit: at most [`CHAT_MOST`] `say` and `tell` lines a server in any [`CHAT_WINDOW`], across every rule.
/// More are dropped (and said in the run), never queued: a backlog would be stale. Dry runs never count.
#[derive(Clone, Debug, Default)]
pub struct ChatLimit {
    sent: HashMap<i64, VecDeque<Instant>>,
}

impl ChatLimit {
    /// Room for one more line on a server now: taken if so.
    pub fn take(&mut self, server: i64, now: Instant) -> bool {
        let sent = self.sent.entry(server).or_default();
        while sent.front().is_some_and(|at| now.saturating_duration_since(*at) >= CHAT_WINDOW) {
            sent.pop_front();
        }
        if sent.len() >= CHAT_MOST {
            return false;
        }
        sent.push_back(now);
        true
    }

    /// A server forgotten.
    pub fn forget(&mut self, server: i64) {
        self.sent.remove(&server);
    }
}

/// A value as it goes into a line: control and invisible characters out, one line, trimmed.
pub fn clean(value: &str) -> String {
    let one: String = value.chars().map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    one.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A message with its placeholders filled in: each `{name}` by `value` (cleaned; a name it has nothing for is empty),
/// the finished line cut to [`MESSAGE_MOST`] characters.
pub fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        out.push_str(&clean(&value(&after[..close]).unwrap_or_default()));
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(MESSAGE_MOST).collect()
}

/// Every placeholder's value for a firing: always `{server}`, `{players}`, `{slots}`, `{map}`, `{mode}`, `{staff}`,
/// `{time}` (the rule's zone, else this machine's), `{fps}` (P21), `{rule}`; by trigger `{player}` (a vote's caller),
/// `{target}`, `{victim}`, `{medal}`, `{kills}`, `{down}`. One with no value is left out (filled as nothing).
pub fn values(rule: &EventRule, firing: &Firing, world: &World<'_>) -> HashMap<&'static str, String> {
    let mut v = HashMap::new();
    let here = world.server(firing.server);
    v.insert("server", world.name(firing.server));
    if let Some(count) = here.and_then(|s| s.count) {
        v.insert("players", count.to_string());
    }
    if let Some(slots) = here.and_then(|s| s.slots).filter(|s| *s > 0) {
        v.insert("slots", slots.to_string());
    }
    if let Some(s) = here {
        v.insert("map", s.map.clone());
        v.insert("mode", s.mode.clone());
    }
    if let Some(fps) = here.and_then(|s| s.fps) {
        v.insert("fps", fps.to_string());
    }
    let mut staff: Vec<String> = Vec::new();
    for s in world.servers.iter().filter(|s| s.up) {
        for p in s.on.iter().filter(|p| p.at_least(Rank::Moderator)) {
            let name = if p.name.trim().is_empty() { p.id.chars().take(8).collect() } else { p.name.clone() };
            if !staff.contains(&name) {
                staff.push(name);
            }
        }
    }
    v.insert("staff", if staff.is_empty() { "none".to_owned() } else { staff.join(", ") });
    let at = at_in(world.wall, &world.zone);
    v.insert("time", format!("{:02}:{:02}", at.hour, at.minute));
    v.insert("rule", rule.name.clone());
    if let Some(player) = &firing.player {
        v.insert("player", shown(player));
    }
    if let Some(target) = &firing.target {
        v.insert("target", target.clone());
    }
    if let Some(victim) = &firing.victim {
        v.insert("victim", shown(victim));
    }
    if let Some(medal) = &firing.medal {
        v.insert("medal", medal.clone());
    }
    if let Some(kills) = firing.kills {
        v.insert("kills", kills.to_string());
    }
    if let Some(down) = firing.down {
        v.insert("down", crate::time::describe_time(down.max(1)));
    }
    v
}

/// The servers a line goes to: this one (up or not: carrying it out says so), or each up now.
fn places(to: Where, here: i64, world: &World<'_>) -> Vec<i64> {
    match to {
        Where::Here => vec![here],
        Where::Every => world.servers.iter().filter(|s| s.up).map(|s| s.id).collect(),
        Where::Others => world.servers.iter().filter(|s| s.up && s.id != here).map(|s| s.id).collect(),
        Where::Server(id) => vec![id],
    }
}

/// Where a line goes, in words, for a step that found nowhere to say it.
fn where_words(to: Where) -> &'static str {
    match to {
        Where::Every => "every server",
        Where::Others => "the other servers",
        _ => "this server",
    }
}

/// A firing of a rule, planned: each step in order becomes what it sends (a step that reaches several servers or
/// players is one planned step each), or why it sends nothing. `turns` moves each `say_in_turn` on.
pub fn plan(rule: &EventRule, firing: &Firing, world: &World<'_>, turns: &mut Turns) -> Vec<Planned> {
    let values = values(rule, firing, world);
    let filled = |text: &str| fill(text, |name| values.get(name).cloned());
    let here = firing.server;
    let mut out = Vec::new();
    for (index, step) in rule.then.iter().enumerate() {
        match step {
            Step::Say { to, text } => {
                let servers = places(*to, here, world);
                if servers.is_empty() {
                    out.push(Planned::Nothing(format!("say on {}: none is up", where_words(*to))));
                }
                out.extend(servers.into_iter().map(|server| Planned::Say { server, text: filled(text) }));
            }
            Step::SayInTurn { to, texts } => {
                let servers = places(*to, here, world);
                if servers.is_empty() {
                    out.push(Planned::Nothing(format!("say on {}: none is up", where_words(*to))));
                }
                for server in servers {
                    let turn = turns.take(rule.id, index, server, texts.len());
                    out.push(Planned::Say { server, text: filled(&texts[turn]) });
                }
            }
            Step::TellPlayer { text } => match firing.player.as_ref().filter(|p| !p.id.is_empty()) {
                Some(player) => out.push(Planned::Tell { server: here, player: player.clone(), text: filled(text) }),
                None => out.push(Planned::Nothing("tell the player: no player to tell".to_owned())),
            },
            Step::TellStaff { rank, place, text } => {
                let mut told = 0;
                for s in world.servers.iter().filter(|s| s.up) {
                    let there = match place {
                        Place::Any => true,
                        Place::Here => s.id == here,
                        Place::Others => s.id != here,
                    };
                    if !there {
                        continue;
                    }
                    for p in s.on.iter().filter(|p| p.at_least(*rank) && !p.id.is_empty()) {
                        told += 1;
                        out.push(Planned::Tell { server: s.id, player: Who::new(&p.id, &p.name), text: filled(text) });
                    }
                }
                if told == 0 {
                    out.push(Planned::Nothing(format!("tell the staff: nobody {} or above is on", rank.word())));
                }
            }
            Step::CancelVote => out.push(Planned::CancelVote { server: here }),
            Step::Shuffle => out.push(Planned::Shuffle { server: here }),
            Step::MovePlayer { team } => match firing.player.as_ref().filter(|p| !p.id.is_empty()) {
                Some(player) => out.push(Planned::Move { server: here, player: player.clone(), team: team.clone() }),
                None => out.push(Planned::Nothing("move the player: no player to move".to_owned())),
            },
            Step::Wait { seconds } => out.push(Planned::Wait { seconds: *seconds }),
            Step::Post { channel, text } => out.push(Planned::Post {
                channel: channel.clone(),
                text: filled(text),
                template: text.clone(),
                values: values.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;
    use crate::event_rules::{OnNow, ServerNow, Trigger};

    fn servers() -> Vec<ServerNow> {
        let on = |id: &str, name: &str, rank, admin| OnNow { id: id.into(), name: name.into(), rank, admin };
        vec![
            ServerNow {
                id: 1,
                name: "Alpha".into(),
                up: true,
                count: Some(3),
                slots: Some(16),
                fps: Some(58),
                map: "Guardian".into(),
                mode: "Team Slayer".into(),
                on: vec![on("a", "Ann", Rank::Player, false), on("m", "Mo", Rank::Moderator, false)],
                teams: None,
            },
            ServerNow { id: 2, name: "Bravo".into(), up: true, count: Some(1), slots: Some(8), on: vec![on("x", "Xan", Rank::Member, true)], ..ServerNow::default() },
            ServerNow { id: 3, name: "Charlie".into(), up: false, ..ServerNow::default() },
        ]
    }

    /// 2026-12-04, a Friday, 20:05 UTC.
    const FRIDAY: i64 = 1_796_414_700;

    fn world(servers: &[ServerNow]) -> World<'_> {
        World { servers, player_rank: Rank::Player, player_tally: None, wall: FRIDAY, zone: TimeZone::UTC }
    }

    fn rule(then: Vec<Step>) -> EventRule {
        EventRule { id: 7, ..EventRule::new("Welcome", Trigger::Join, then) }
    }

    fn joined() -> Firing {
        Firing { rule: 7, server: 1, player: Some(Who::new("p", "Pat\u{202e}<3")), ..Firing::default() }
    }

    #[test]
    fn placeholders_are_filled_cleaned_and_the_line_cut() {
        let servers = servers();
        let w = world(&servers);
        let said = plan(&rule(vec![Step::Say { to: Where::Here, text: "Hi {player}: {players}/{slots} on {server}, {map} {mode}, {fps} fps at {time}, staff {staff} ({rule}) [{victim}]".into() }]), &joined(), &w, &mut Turns::new());
        assert_eq!(said, [Planned::Say { server: 1, text: "Hi Pat<3: 3/16 on Alpha, Guardian Team Slayer, 58 fps at 20:05, staff Mo, Xan (Welcome) []".into() }]);
        let long = fill(&"x".repeat(200), |_| None) + &"y".repeat(100);
        assert_eq!(fill(&long, |_| None).chars().count(), MESSAGE_MOST);
        assert_eq!(fill("a {player} b", |_| Some("two\nlines\u{200b}".into())), "a two lines b");
        assert_eq!(fill("{nope", |_| Some("x".into())), "{nope", "a brace that isn't closed stays as written");
    }

    #[test]
    fn where_a_line_goes_and_whom_a_step_tells_are_fixed_as_it_fires() {
        let servers = servers();
        let w = world(&servers);
        let steps = vec![
            Step::Say { to: Where::Others, text: "elsewhere".into() },
            Step::Say { to: Where::Server(3), text: "down there".into() },
            Step::TellStaff { rank: Rank::Admin, place: Place::Any, text: "{player} joined {server}".into() },
            Step::TellStaff { rank: Rank::Faculty, place: Place::Any, text: "nobody".into() },
            Step::TellPlayer { text: "welcome".into() },
            Step::Wait { seconds: 5 },
            Step::MovePlayer { team: "blue".into() },
            Step::Post { channel: "123456789012345678".into(), text: "{player} on {server}".into() },
        ];
        let planned = plan(&rule(steps), &joined(), &w, &mut Turns::new());
        let words: Vec<String> = planned.iter().map(|p| p.words(&w)).collect();
        assert_eq!(
            words,
            [
                "say on Bravo",
                "say on Charlie",
                "tell Xan on Bravo",
                "tell the staff: nobody faculty or above is on",
                "tell Pat\u{202e}<3 on Alpha",
                "wait 5 s",
                "move Pat\u{202e}<3 to Blue team on Alpha",
                "post to Discord"
            ],
            "the server's own admin flag counts as an admin; a named server is said on even if it's down (the run says so)"
        );
        let Planned::Post { channel, text, template, values } = &planned[7] else { panic!("{:?}", planned[7]) };
        assert_eq!((channel.as_str(), text.as_str()), ("123456789012345678", "Pat<3 on Alpha"));
        // The bot fills a post in itself, each value cleaned for Discord (audit 2026-12-07, D3)
        assert_eq!(template, "{player} on {server}");
        assert_eq!((values.get("player").map(String::as_str), values.get("server").map(String::as_str)), (Some("Pat\u{202e}<3"), Some("Alpha")));
        let lonely = [ServerNow { id: 1, name: "Alpha".into(), up: true, ..ServerNow::default() }];
        let planned = plan(&rule(vec![Step::Say { to: Where::Every, text: "x".into() }, Step::Say { to: Where::Others, text: "y".into() }]), &joined(), &world(&lonely), &mut Turns::new());
        assert_eq!(planned, [Planned::Say { server: 1, text: "x".into() }, Planned::Nothing("say on the other servers: none is up".into())]);
        let timer = Firing { rule: 7, server: 1, ..Firing::default() };
        assert_eq!(plan(&rule(vec![Step::TellPlayer { text: "x".into() }]), &timer, &w, &mut Turns::new()), [Planned::Nothing("tell the player: no player to tell".into())]);
    }

    #[test]
    fn messages_take_turns_on_each_server_on_its_own() {
        let servers = servers();
        let w = world(&servers);
        let r = rule(vec![Step::SayInTurn { to: Where::Every, texts: vec!["one".into(), "two".into(), "three".into()] }]);
        let mut turns = Turns::new();
        let on = |p: Vec<Planned>| p.into_iter().map(|p| if let Planned::Say { server, text } = p { format!("{server}:{text}") } else { String::new() }).collect::<Vec<_>>();
        assert_eq!(on(plan(&r, &joined(), &w, &mut turns)), ["1:one", "2:one"]);
        let alpha_only = Firing { server: 1, ..joined() };
        let r_here = EventRule { then: vec![Step::SayInTurn { to: Where::Here, texts: vec!["one".into(), "two".into(), "three".into()] }], ..r.clone() };
        assert_eq!(turns.peek(7, 0, 1, 3), 1);
        assert_eq!(on(plan(&r, &alpha_only, &w, &mut turns)), ["1:two", "2:two"]);
        assert_eq!(on(plan(&r, &alpha_only, &w, &mut turns)), ["1:three", "2:three"]);
        assert_eq!(on(plan(&r, &alpha_only, &w, &mut turns)), ["1:one", "2:one"], "round again");
        assert_eq!(on(plan(&r_here, &Firing { server: 2, ..joined() }, &w, &mut turns)), ["2:two"], "the same step on one server is that server's turn");
        turns.keep(&[7], &[1]);
        assert_eq!(turns.peek(7, 0, 2, 3), 0, "a server gone starts again");
        // What moved on is there to keep, once; kept turns carry on where they were
        let mut moved = turns.take_moved();
        moved.sort_unstable();
        assert_eq!(moved, [(7, 0, 1, 1), (7, 0, 2, 2)]);
        assert!(turns.take_moved().is_empty());
        let mut again = Turns::new();
        again.load(moved);
        assert_eq!(on(plan(&r, &alpha_only, &w, &mut again)), ["1:two", "2:three"], "each server where it was");
    }

    #[test]
    fn a_made_up_firing_has_an_example_of_what_its_trigger_carries() {
        let (welcome, fps) = made_up(&rule(vec![Step::TellPlayer { text: "x".into() }]), 2);
        assert_eq!((welcome.server, welcome.player.map(|p| p.id), fps), (2, Some(EXAMPLE_ID.to_owned()), None));
        let with = |when| EventRule { when, ..rule(vec![Step::Wait { seconds: 1 }]) };
        let (ten, _) = made_up(&with(Trigger::KillsReached { kills: 10 }), 1);
        assert_eq!((ten.kills, ten.victim.map(|v| v.name)), (Some(10), Some("Example Victim".to_owned())));
        assert_eq!(made_up(&with(Trigger::Medal { medals: vec![] }), 1).0.medal.as_deref(), Some("Perfection"));
        assert_eq!(made_up(&with(Trigger::Medal { medals: vec!["Killjoy".into()] }), 1).0.medal.as_deref(), Some("Killjoy"));
        assert_eq!(made_up(&with(Trigger::FrameRateUnder { fps: 30 }), 1).1, Some(29));
        assert_eq!(made_up(&with(Trigger::Down { seconds: 120 }), 1).0.down, Some(120));
        let (timer, _) = made_up(&with(Trigger::Every { minutes: 5 }), 1);
        assert!(timer.player.is_none(), "a timer has nobody");
    }

    #[test]
    fn the_chat_limit_is_twenty_lines_a_server_in_any_minute() {
        let mut limit = ChatLimit::default();
        let t0 = Instant::now();
        for n in 0..CHAT_MOST {
            assert!(limit.take(1, t0 + Duration::from_millis(n as u64)));
        }
        assert!(!limit.take(1, t0 + Duration::from_secs(30)), "the 21st in a minute is dropped");
        assert!(limit.take(2, t0 + Duration::from_secs(30)), "each server its own");
        assert!(limit.take(1, t0 + Duration::from_secs(60)), "a minute on, the first has gone out of the window");
        assert!(!limit.take(1, t0 + Duration::from_secs(60)));
    }
}
