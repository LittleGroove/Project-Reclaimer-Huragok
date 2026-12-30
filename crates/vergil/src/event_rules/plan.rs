//! The planner (stage 4): a firing becomes the steps it takes, everything decided now (the text filled in, whom it
//! reaches, which of a `say_in_turn`'s messages is next), as ONI RCON's spec plans a run before carrying it out
//! (`design/oni-rcon/07` §5). Pure, so the dry run (stage 5) plans with the same code and shows exactly what would be
//! sent. Also here: the placeholders filled in ([`fill`], one renderer for rules now and anything later, §6) and the
//! chat limit ([`ChatLimit`], §9: 20 lines a server in any minute, across every rule). The dry run's made-up firing
//! ([`made_up`], §14) is here too.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::blocks::{Place, Step, Trigger, Where};
use super::conditions::{World, day_key};
use super::parts::{Change, Counter, Silence, Voice, seconds_word};
use super::store::{CounterKey, MarkKey};
use super::timers::{Firing, at_in};
use super::watch::Who;
use super::words::{COUNT_PREFIX, MESSAGE_MOST, hidden};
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
        Trigger::Death => firing.killer = Some(Who::new("", "Example Killer")),
        Trigger::Chat { words, .. } => firing.words = words.first().map(|w| w.trim_matches('*').to_owned()),
        Trigger::BackAfter { days } => firing.away = Some(u64::from(*days)),
        Trigger::RankGiven { rank } => firing.rank = Some(rank.unwrap_or(Rank::Member)),
        Trigger::RankTaken => firing.rank = Some(Rank::Member),
        Trigger::Cheat => firing.reason = Some("blocked: an example of what the anti-cheat says".to_owned()),
        // A made-up call can't be answered: the server has none waiting (its answer step says so)
        Trigger::VoteGate { .. } | Trigger::VoteEnded { .. } => firing.target = Some("Example Target".to_owned()),
        Trigger::Refused => firing.reason = Some("an example of why the server turns someone away".to_owned()),
        Trigger::TeamScore { .. } => firing.team = Some("Red".to_owned()),
        Trigger::PollAnswered { answer } => firing.answer = Some(answer.clone().unwrap_or_else(|| "Example Answer".to_owned())),
        // A bot is made up as a player is: nobody who plays
        Trigger::BotJoin { name } => firing.bot = Some(Who::new(EXAMPLE_ID, name.as_deref().unwrap_or("Example Bot"))),
        Trigger::BotLeave { name } => {
            firing.bot = Some(Who::new(EXAMPLE_ID, name.as_deref().unwrap_or("Example Bot")));
            firing.reason = Some(super::play::bot_left(None));
        }
        Trigger::PanelPress { panel, button } => {
            firing.panel = Some(panel.clone().unwrap_or_else(|| "example".to_owned()));
            firing.button = Some(button.clone().unwrap_or_else(|| "Example Button".to_owned()));
        }
        _ => {}
    }
    if matches!(rule.when, Trigger::Death | Trigger::Suicide) {
        firing.victim = firing.player.clone();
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
    /// A player kicked by a rule: kept out this long by the server (none: nobody kept out, the console's `0`).
    Kick {
        /// The server.
        server: i64,
        /// Whom.
        player: Who,
        /// Kept out this long; none: not at all.
        seconds: Option<u32>,
        /// Why, filled in.
        reason: String,
    },
    /// A player muted on a server by a rule.
    Mute {
        /// The server.
        server: i64,
        /// Whom.
        player: Who,
        /// What's silenced.
        silence: Silence,
        /// How long; none: as long as the server keeps it.
        seconds: Option<u32>,
        /// Why, filled in.
        reason: String,
    },
    /// A staff note on a player's record.
    Note {
        /// Whom.
        player: Who,
        /// The note, filled in.
        text: String,
    },
    /// Team balance run once on a server.
    Balance {
        /// The server.
        server: i64,
    },
    /// A voice key switched on a server.
    Voice {
        /// The server.
        server: i64,
        /// Which.
        voice: Voice,
        /// On or off.
        on: bool,
        /// Back after this many minutes; none: it stays.
        minutes: Option<u32>,
    },
    /// A rules' counter changed: which value, in which period, how; whose it is for a counter trigger.
    Count {
        /// The counter, as the rule names it.
        counter: Counter,
        /// Which value.
        key: CounterKey,
        /// The period it counts in.
        period: String,
        /// How.
        change: Change,
        /// Whose, for a player's.
        player: Option<Who>,
        /// The firing came from a count step: this count fires no counter trigger.
        from_count: bool,
    },
    /// A rules' mark put on, for so long (none: for good).
    Mark {
        /// Which.
        key: MarkKey,
        /// How long.
        seconds: Option<u32>,
    },
    /// A rules' mark taken off.
    Unmark {
        /// Which.
        key: MarkKey,
    },
    /// A line everyone on a server reads, in a colour of its own (`say --color`, R7).
    Coloured {
        /// The server.
        server: i64,
        /// The line, filled in.
        text: String,
        /// `#rrggbb`.
        color: String,
    },
    /// What a tier C step (or a poll) sends a server's console: the step's kind (the version guard's), its commands in
    /// order, each its word and arguments, and how a run names it.
    Console {
        /// The server.
        server: i64,
        /// The step's kind.
        kind: &'static str,
        /// Each command: its word, then its arguments.
        commands: Vec<Vec<String>>,
        /// In a few words.
        said: String,
    },
    /// A call at the vote gate answered (`votegate <call> allow|deny [reason]`).
    Gate {
        /// The server.
        server: i64,
        /// The call.
        call: u64,
        /// Let through (else turned down).
        allow: bool,
        /// What its caller reads, for a call turned down.
        reason: String,
    },
    /// A live setting changed (R13): which (what goes back at a restart), the command, whether it goes back.
    Live {
        /// The server.
        server: i64,
        /// The step's kind.
        kind: &'static str,
        /// The setting: `name`, `max_ping`, `team_count`, `joins`, or a weight's `weight map guardian`.
        setting: String,
        /// The command: its word, then its arguments.
        command: Vec<String>,
        /// What it was goes back at the server's next start or restart (its rule's switch).
        reset: bool,
        /// In a few words.
        said: String,
    },
    /// A vote called by the console (`startvote`): a kick vote against a player.
    StartVote {
        /// The server.
        server: i64,
        /// One of [`super::play::START_VOTES`].
        vote: String,
        /// Whom a kick vote is against.
        player: Option<Who>,
    },
    /// A restart asked of the Superintendent, on purpose.
    Restart {
        /// The server.
        server: i64,
        /// Once this game ends (else once nobody is on).
        after_game: bool,
    },
    /// A panel shown, changed or hidden on a server (the console's `panel show|update|hide`): what Huragok keeps of it is
    /// its buttons' labels, for a press that names a button by its place.
    Panel {
        /// The server.
        server: i64,
        /// The step's kind (`panel`, `panel_update`, `panel_hide`: the version guard's).
        kind: &'static str,
        /// The panel's id.
        id: String,
        /// The labels it shows now (none: a hide, or an update that leaves them).
        buttons: Option<Vec<String>>,
        /// The command: its word, then its arguments.
        command: Vec<String>,
        /// In a few words.
        said: String,
    },
    /// A Discord direct message to a player's linked account, through the bot.
    Dm {
        /// Whom.
        player: Who,
        /// The message, filled in (as a dry run shows it).
        text: String,
        /// The rule's own words, placeholders and all: the bot fills them in itself, as a post's.
        template: String,
        /// Each placeholder's value, as it came.
        values: BTreeMap<String, String>,
    },
    /// A step that came to nothing as it was planned, and why ("tell the staff: nobody of that rank is on").
    Nothing(String),
}

/// A mark's key, as a run names it: `kick_voted on 0123abcd… about 4567cdef…`.
fn mark_words(key: &MarkKey) -> String {
    let short = |id: &str| id.chars().take(8).collect::<String>();
    let about = if key.about.is_empty() { String::new() } else { format!(" about {}", short(&key.about)) };
    format!("{} on {}{about}", key.name, short(&key.player))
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
            Planned::Kick { server, player, seconds: None, .. } => format!("kick {} on {}", shown(player), world.name(*server)),
            Planned::Kick { server, player, seconds: Some(s), .. } => format!("kick {} for {} on {}", shown(player), seconds_word(*s), world.name(*server)),
            Planned::Mute { server, player, silence, seconds, .. } => {
                let time = seconds.map(|s| format!(" for {}", seconds_word(s))).unwrap_or_default();
                format!("mute {} ({}){time} on {}", shown(player), silence.word(), world.name(*server))
            }
            Planned::Note { player, .. } => format!("note on {}'s record", shown(player)),
            Planned::Balance { server } => format!("balance the teams on {}", world.name(*server)),
            Planned::Voice { server, voice, on, minutes } => {
                let back = minutes.map(|m| format!(" for {}", seconds_word(m * 60))).unwrap_or_default();
                format!("turn {} {}{back} on {}", voice.said(), if *on { "on" } else { "off" }, world.name(*server))
            }
            Planned::Count { counter, change, .. } => format!("count {} {}", counter.name, change.word()),
            Planned::Mark { key, seconds } => format!("mark {}{}", mark_words(key), seconds.map(|s| format!(" for {}", seconds_word(s))).unwrap_or_else(|| " for good".to_owned())),
            Planned::Unmark { key } => format!("unmark {}", mark_words(key)),
            Planned::Coloured { server, color, .. } => format!("say on {} in {color}", world.name(*server)),
            Planned::Console { server, said, .. } | Planned::Live { server, said, .. } | Planned::Panel { server, said, .. } => format!("{said} on {}", world.name(*server)),
            Planned::Gate { server, call, allow: true, .. } => format!("allow call {call} on {}", world.name(*server)),
            Planned::Gate { server, call, allow: false, .. } => format!("deny call {call} on {}", world.name(*server)),
            Planned::StartVote { server, vote, player } => match player {
                Some(player) => format!("call a kick vote on {} on {}", shown(player), world.name(*server)),
                None => format!("call a {vote} vote on {}", world.name(*server)),
            },
            Planned::Restart { server, after_game: true } => format!("restart {} after this game", world.name(*server)),
            Planned::Restart { server, after_game: false } => format!("restart {} once it's empty", world.name(*server)),
            Planned::Dm { player, .. } => format!("message {} on Discord", shown(player)),
            Planned::Nothing(why) => why.clone(),
        }
    }

    /// In full, as a dry run shows it: what's said or posted where, in its words.
    pub fn told(&self, world: &World<'_>) -> String {
        match self {
            Planned::Say { text, .. } | Planned::Tell { text, .. } | Planned::Note { text, .. } => format!("{}: “{text}”", self.words(world)),
            Planned::Kick { reason, .. } | Planned::Mute { reason, .. } => format!("{}: “{reason}”", self.words(world)),
            Planned::Coloured { text, .. } | Planned::Dm { text, .. } => format!("{}: “{text}”", self.words(world)),
            Planned::Gate { reason, allow: false, .. } => format!("{}: “{reason}”", self.words(world)),
            Planned::Console { commands, .. } => format!("{} (the console's {})", self.words(world), commands.iter().map(|c| c.join(" ")).collect::<Vec<_>>().join(", then ")),
            Planned::Panel { command, .. } => format!("{} (the console's {})", self.words(world), command.join(" ")),
            Planned::Live { command, reset, .. } => {
                let restart = if *reset { "put back at its next restart" } else { "kept through a restart" };
                format!("{} (the console's {}; {restart})", self.words(world), command.join(" "))
            }
            Planned::Post { channel, text, .. } => format!("post in Discord's channel {channel}: “{text}”"),
            other => other.words(world),
        }
    }

    /// Whether it's a line of chat (the chat limit counts it).
    pub fn chat(&self) -> bool {
        matches!(self, Planned::Say { .. } | Planned::Tell { .. } | Planned::Coloured { .. })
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
        if let Some(next) = &s.next {
            v.insert("next", next.clone());
        }
    }
    if let Some(team) = &firing.team {
        v.insert("team", titled(&team.to_lowercase()));
    }
    if let Some(answer) = &firing.answer {
        v.insert("answer", answer.clone());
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
    v.insert("date", day_key(world.wall, &world.zone));
    if let Some(killer) = &firing.killer {
        v.insert("killer", shown(killer));
    }
    if let Some(reason) = &firing.reason {
        v.insert("reason", reason.clone());
    }
    if let Some(words) = &firing.words {
        v.insert("words", words.clone());
    }
    if let Some(player) = firing.player.as_ref().filter(|p| !p.id.is_empty()) {
        v.insert("player_id", player.id.clone());
        v.insert("rank", world.player_rank.said().to_owned());
    }
    if let Some(p) = &world.player {
        if let Some(team) = &p.team {
            v.insert("team", titled(team));
        }
        if p.visits > 0 {
            v.insert("visits", p.visits.to_string());
        }
        if let Some(first) = p.first_seen {
            v.insert("first_seen", day_key(first, &world.zone));
        }
        if let Some(tally) = p.tally {
            v.insert("deaths", tally.deaths.to_string());
            v.insert("kd", format!("{:.2}", f64::from(tally.kills) / f64::from(tally.deaths.max(1))));
        }
    }
    if let Some(bot) = &firing.bot {
        v.insert("bot", shown(bot));
        if !bot.id.is_empty() {
            v.insert("bot_id", bot.id.clone());
        }
    }
    if let Some(panel) = &firing.panel {
        v.insert("panel", panel.clone());
    }
    if let Some(button) = &firing.button {
        v.insert("button", button.clone());
    }
    if let Some(until) = world.left.get() {
        v.insert("left", until.map_or_else(|| "for good".to_owned(), |t| crate::time::describe_time(u64::try_from(t - world.wall).unwrap_or(0).max(1))));
    }
    v
}

/// A counter's value for `{count:<name>}`: the counter as this rule names it, else as any rule does (they all agree),
/// with what this rule's own count steps before it have counted (`counted`).
fn count_value(name: &str, rule: &EventRule, firing: &Firing, world: &World<'_>, counted: &HashMap<CounterKey, i64>) -> Option<String> {
    let counter = super::counters_of(rule).into_iter().find(|c| c.name == name).or_else(|| world.counter_defs.iter().find(|c| c.name == name))?;
    let (key, _) = world.counter_key(counter, firing)?;
    Some(counted.get(&key).copied().unwrap_or_else(|| world.counter_value(counter, firing)).to_string())
}

/// Whether a rule may act on a player in game (kick, mute, move them): never on staff (safety 1), a moderator or above
/// by Huragok's ranks, or the server's own admin. Why not, if not.
fn staff_kept(player: &Who, server: i64, world: &World<'_>) -> Option<String> {
    let on = world.server(server).and_then(|s| s.on.iter().find(|p| p.id == player.id));
    let staff = on.map_or(world.player_rank >= Rank::Moderator, |p| p.staff() || world.player_rank >= Rank::Moderator);
    staff.then(|| format!("skipped: {} is staff, and a rule never acts on staff", shown(player)))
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
    plan_steps(rule, &rule.then, 0, firing, world, turns)
}

/// A firing whose conditions didn't hold, planned: its OTHERWISE steps, as [`plan`] plans THEN's. Their turns are kept
/// apart from THEN's (each step's place counted after THEN's last).
pub fn plan_otherwise(rule: &EventRule, firing: &Firing, world: &World<'_>, turns: &mut Turns) -> Vec<Planned> {
    plan_steps(rule, &rule.otherwise, rule.then.len(), firing, world, turns)
}

fn plan_steps(rule: &EventRule, steps: &[Step], first: usize, firing: &Firing, world: &World<'_>, turns: &mut Turns) -> Vec<Planned> {
    let values = values(rule, firing, world);
    // What this rule's count steps have counted so far: a step after one reads the value it left
    let counted: std::cell::RefCell<HashMap<CounterKey, i64>> = std::cell::RefCell::new(HashMap::new());
    let filled = |text: &str| {
        fill(text, |name| values.get(name).cloned().or_else(|| name.strip_prefix(COUNT_PREFIX).and_then(|c| count_value(&c.to_lowercase(), rule, firing, world, &counted.borrow()))))
    };
    let here = firing.server;
    let player = firing.player.as_ref().filter(|p| !p.id.is_empty());
    let mut out = Vec::new();
    for (place, step) in steps.iter().enumerate() {
        let index = first + place;
        match step {
            Step::Say { to, text, color } => {
                let servers = places(*to, here, world);
                if servers.is_empty() {
                    out.push(Planned::Nothing(format!("say on {}: none is up", where_words(*to))));
                }
                out.extend(servers.into_iter().map(|server| match color {
                    Some(color) => Planned::Coloured { server, text: filled(text), color: color.clone() },
                    None => Planned::Say { server, text: filled(text) },
                }));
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
            Step::MovePlayer { team } => match player {
                Some(player) => match staff_kept(player, here, world) {
                    Some(why) => out.push(Planned::Nothing(format!("move the player: {why}"))),
                    None => out.push(Planned::Move { server: here, player: player.clone(), team: team.clone() }),
                },
                None => out.push(Planned::Nothing("move the player: no player to move".to_owned())),
            },
            Step::Kick { reason } | Step::KickFor { reason, .. } => {
                let seconds = if let Step::KickFor { seconds, .. } = step { Some(*seconds) } else { None };
                match player {
                    Some(player) => match staff_kept(player, here, world) {
                        Some(why) => out.push(Planned::Nothing(format!("kick the player: {why}"))),
                        None => out.push(Planned::Kick { server: here, player: player.clone(), seconds, reason: filled(reason) }),
                    },
                    None => out.push(Planned::Nothing("kick the player: no player to kick".to_owned())),
                }
            }
            Step::Mute { silence, seconds, reason } => match player {
                Some(player) => match staff_kept(player, here, world) {
                    Some(why) => out.push(Planned::Nothing(format!("mute the player: {why}"))),
                    None => out.push(Planned::Mute { server: here, player: player.clone(), silence: *silence, seconds: *seconds, reason: filled(reason) }),
                },
                None => out.push(Planned::Nothing("mute the player: no player to mute".to_owned())),
            },
            Step::SayRandom { to, texts } => {
                let servers = places(*to, here, world);
                if servers.is_empty() {
                    out.push(Planned::Nothing(format!("say on {}: none is up", where_words(*to))));
                }
                let pick = world.roll() as usize % texts.len().max(1);
                out.extend(servers.into_iter().map(|server| Planned::Say { server, text: filled(&texts[pick]) }));
            }
            Step::Note { text } => match player {
                Some(player) => out.push(Planned::Note { player: player.clone(), text: filled(text) }),
                None => out.push(Planned::Nothing("note: no player to note".to_owned())),
            },
            Step::Balance => out.push(Planned::Balance { server: here }),
            Step::Voice { voice, on, minutes } => out.push(Planned::Voice { server: here, voice: *voice, on: *on, minutes: *minutes }),
            Step::Count { counter, change } => match world.counter_key(counter, firing) {
                Some((key, period)) => {
                    let before = counted.borrow().get(&key).copied().unwrap_or_else(|| world.counter_value(counter, firing));
                    counted.borrow_mut().insert(key.clone(), change.apply(before));
                    let whose = match counter.of {
                        super::parts::CounterOf::Each(someone) => match someone {
                            super::parts::Someone::Player => firing.player.clone(),
                            super::parts::Someone::Killer => firing.killer.clone(),
                            super::parts::Someone::Victim => firing.victim.clone(),
                            super::parts::Someone::Target => world.target.as_ref().map(|(id, _)| Who::new(id, firing.target.as_deref().unwrap_or(""))),
                        },
                        _ => None,
                    };
                    out.push(Planned::Count { counter: counter.clone(), key, period, change: *change, player: whose, from_count: firing.from_count });
                }
                None => out.push(Planned::Nothing(format!("count {}: nobody it's counted for", counter.name))),
            },
            Step::Mark { mark, whom, seconds, here: this_server } => match world.ids_of(*whom, firing) {
                Some((on, about)) => out.push(Planned::Mark {
                    key: MarkKey { name: mark.clone(), player: on, about, server: if *this_server { here } else { 0 } },
                    seconds: *seconds,
                }),
                None => out.push(Planned::Nothing(format!("mark {mark}: {} isn't one player Huragok can name here", whom.said()))),
            },
            Step::Unmark { mark, whom, here: this_server } => match world.ids_of(*whom, firing) {
                Some((on, about)) => out.push(Planned::Unmark { key: MarkKey { name: mark.clone(), player: on, about, server: if *this_server { here } else { 0 } } }),
                None => out.push(Planned::Nothing(format!("unmark {mark}: {} isn't one player Huragok can name here", whom.said()))),
            },
            Step::Wait { seconds } => out.push(Planned::Wait { seconds: *seconds }),
            Step::Post { channel, text } => out.push(Planned::Post {
                channel: channel.clone(),
                text: filled(text),
                template: text.clone(),
                values: values.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
            }),
            Step::Poll { seconds, question, answers } => {
                // An answer never runs a command: a `|` a placeholder filled in is made a `/`
                let mut command = vec!["poll".to_owned(), filled(question)];
                command.extend(answers.iter().map(|a| filled(a).replace('|', "/")));
                command.push(seconds.to_string());
                out.push(Planned::Console { server: here, kind: "poll", commands: vec![command], said: format!("open a poll for {seconds} s") });
            }
            Step::Dm { text } => match player {
                Some(player) => out.push(Planned::Dm {
                    player: player.clone(),
                    text: filled(text),
                    template: text.clone(),
                    values: values.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
                }),
                None => out.push(Planned::Nothing("message the player on Discord: no player to message".to_owned())),
            },
            Step::AllowVote | Step::DenyVote { .. } => {
                let reason = if let Step::DenyVote { reason } = step { filled(reason) } else { String::new() };
                match firing.call {
                    Some(call) => out.push(Planned::Gate { server: here, call, allow: matches!(step, Step::AllowVote), reason }),
                    None => out.push(Planned::Nothing(format!("{}: no call waits at the vote gate (a dry run makes one up)", step.kind()))),
                }
            }
            Step::StartVote { vote } if vote == "kick" => match player {
                Some(player) => match staff_kept(player, here, world) {
                    Some(why) => out.push(Planned::Nothing(format!("call a kick vote on the player: {why}"))),
                    None => out.push(Planned::StartVote { server: here, vote: vote.clone(), player: Some(player.clone()) }),
                },
                None => out.push(Planned::Nothing("call a kick vote on the player: no player".to_owned())),
            },
            Step::StartVote { vote } => out.push(Planned::StartVote { server: here, vote: vote.clone(), player: None }),
            Step::RestartWhenEmpty | Step::RestartAfterGame => out.push(Planned::Restart { server: here, after_game: matches!(step, Step::RestartAfterGame) }),
            Step::Panel { id, title, lines, buttons, progress, slot, color, timeout } => {
                let labels = labels_now(buttons, &filled);
                let title = text_now(&filled(title), super::play::PANEL_TITLE_MOST);
                if title.is_empty() {
                    // The server refuses an empty or blank title
                    out.push(Planned::Nothing(format!("show the panel {id} on {}: no title to show (its placeholders filled in nothing)", world.name(here))));
                    continue;
                }
                let mut command = vec!["panel".to_owned(), "show".to_owned(), id.clone(), title];
                command.extend(panel_parts(lines, &labels, progress.as_deref(), slot.as_deref(), color.as_deref(), *timeout, &filled));
                out.push(Planned::Panel { server: here, kind: step.kind(), id: id.clone(), buttons: Some(labels), command, said: format!("show the panel {id}") });
            }
            Step::PanelUpdate { id, lines, buttons, progress, slot, color, timeout } => {
                let labels = labels_now(buttons, &filled);
                let parts = panel_parts(lines, &labels, progress.as_deref(), slot.as_deref(), color.as_deref(), *timeout, &filled);
                if parts.is_empty() {
                    out.push(Planned::Nothing(format!("change the panel {id} on {}: nothing to change (its placeholders filled in nothing)", world.name(here))));
                    continue;
                }
                let command = ["panel".to_owned(), "update".to_owned(), id.clone()].into_iter().chain(parts).collect();
                let buttons = (!labels.is_empty()).then_some(labels);
                out.push(Planned::Panel { server: here, kind: step.kind(), id: id.clone(), buttons, command, said: format!("change the panel {id}") });
            }
            Step::PanelHide { id } => {
                let command = vec!["panel".to_owned(), "hide".to_owned(), id.clone()];
                out.push(Planned::Panel { server: here, kind: step.kind(), id: id.clone(), buttons: None, command, said: format!("hide the panel {id}") });
            }
            Step::ServerName { .. } | Step::MaxPing { .. } | Step::TeamCount { .. } | Step::Joins { .. } | Step::Weight { .. } => {
                let (setting, command, said) = live_of(step, &filled);
                out.push(Planned::Live { server: here, kind: step.kind(), setting, command, reset: rule.reset_at_restart, said });
            }
            other => {
                let (commands, said) = console_of(other, world);
                out.push(Planned::Console { server: here, kind: other.kind(), commands, said });
            }
        }
    }
    // A line its placeholders filled in to nothing (a vote's target on a join) is never sent as an empty line (the
    // window's audit, V3: such a `say` went as a job of no lines, and its run read "refused ()")
    out.into_iter()
        .map(|planned| match &planned {
            Planned::Say { server, text } | Planned::Coloured { server, text, .. } if text.trim().is_empty() => {
                Planned::Nothing(format!("say on {}: nothing to say (its placeholders filled in nothing)", world.name(*server)))
            }
            Planned::Tell { server, player, text } if text.trim().is_empty() => {
                Planned::Nothing(format!("tell {} on {}: nothing to tell (its placeholders filled in nothing)", shown(player), world.name(*server)))
            }
            Planned::Live { server, kind: "server_name", command, .. } if command.get(1).is_none_or(|name| name.trim().is_empty()) => {
                Planned::Nothing(format!("rename {}: no name to give it (its placeholders filled in nothing)", world.name(*server)))
            }
            _ => planned,
        })
        .collect()
}

/// A panel's title or line as it goes, filled: trimmed and cut to `most` characters (the server refuses a longer one,
/// and the whole panel with it). Empty when its placeholders filled in nothing. A title goes as an argument of its own,
/// read by its place, so one that starts `button:` is only words (seen on 0.10.15, 29 December 2026).
fn text_now(filled: &str, most: usize) -> String {
    filled.trim().chars().take(most).collect::<String>().trim_end().to_owned()
}

/// A panel's buttons' labels as they go, filled: a `=` a placeholder brought in made a `-` (a label never carries a
/// command), cut to [`super::play::PANEL_LABEL_MOST`]; one filled in to nothing is left out (the server refuses an empty
/// label, and the whole panel with it).
fn labels_now(buttons: &[String], filled: &dyn Fn(&str) -> String) -> Vec<String> {
    buttons.iter().map(|b| text_now(&filled(b).replace('=', "-"), super::play::PANEL_LABEL_MOST)).filter(|l| !l.is_empty()).collect()
}

/// A panel's progress as it goes: `off`, or the number it fills to, clamped to 0-100 (a counter with no value: 0).
fn progress_now(progress: &str, filled: &dyn Fn(&str) -> String) -> String {
    if progress == "off" {
        return progress.to_owned();
    }
    filled(progress).trim().parse::<i64>().map_or(0, |n| n.clamp(0, 100)).to_string()
}

/// A panel's parts as the console's arguments (`line:…`, `button:…`, `progress:…`, `slot:…`, `color:…`, `timeout:…`),
/// in that order, each filled. A line filled in to nothing is left out: the server refuses an empty `line:`, and the
/// whole panel with it (seen on 0.10.15, 29 December 2026).
#[allow(clippy::too_many_arguments)] // a panel's parts
fn panel_parts(lines: &[String], labels: &[String], progress: Option<&str>, slot: Option<&str>, color: Option<&str>, timeout: Option<u32>, filled: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut parts: Vec<String> = lines.iter().map(|l| text_now(&filled(l), super::play::PANEL_LINE_MOST)).filter(|l| !l.is_empty()).map(|l| format!("line:{l}")).collect();
    parts.extend(labels.iter().map(|l| format!("button:{l}")));
    parts.extend(progress.map(|p| format!("progress:{}", progress_now(p, filled))));
    parts.extend(slot.map(|s| format!("slot:{s}")));
    parts.extend(color.map(|c| format!("color:{c}")));
    parts.extend(timeout.map(|t| format!("timeout:{}", super::play::panel_timeout(t))));
    parts
}

/// A game's words as a command's arguments: its map, then its mode if it has one.
fn game_args(game: &super::play::Game) -> Vec<String> {
    std::iter::once(game.map.clone()).chain(game.mode.clone()).collect()
}

/// A live setting's step: its setting's key, its command, and its words.
fn live_of(step: &Step, filled: &dyn Fn(&str) -> String) -> (String, Vec<String>, String) {
    let words = |w: &[&str]| w.iter().map(|w| (*w).to_owned()).collect::<Vec<String>>();
    match step {
        Step::ServerName { text } => {
            let name = filled(text);
            ("name".to_owned(), vec!["servername".to_owned(), name.clone()], format!("rename the server “{name}”"))
        }
        Step::MaxPing { ms: Some(ms) } => ("max_ping".to_owned(), vec!["maxping".to_owned(), ms.to_string()], format!("limit pings to {ms} ms")),
        Step::MaxPing { ms: None } => ("max_ping".to_owned(), words(&["maxping", "off"]), "lift the ping limit".to_owned()),
        Step::TeamCount { teams } => ("team_count".to_owned(), vec!["teamcount".to_owned(), teams.to_string()], format!("deal {teams} teams")),
        Step::Joins { open } => {
            let word = if *open { "open" } else { "closed" };
            ("joins".to_owned(), words(&["joins", word]), format!("joins {word}"))
        }
        Step::Weight { of, name, mode, weight } => {
            let mut command = vec!["weight".to_owned(), of.clone(), name.clone()];
            command.extend(mode.clone());
            command.push(weight.map_or_else(|| "reset".to_owned(), |w| w.to_string()));
            let whose = match mode {
                Some(mode) => format!("{mode} on {name}"),
                None => name.clone(),
            };
            let setting = format!("weight {of} {}", whose.to_lowercase());
            let said = match weight {
                Some(w) => format!("weigh {whose} {w}"),
                None => format!("put {whose}'s weight back"),
            };
            (setting, command, said)
        }
        other => (other.kind().to_owned(), Vec::new(), other.kind().to_owned()),
    }
}

/// A tier C console step's commands, in order, and its words (a `load` is `nextmap` then `endgame`: research R11 saw
/// `load` leave a game going).
fn console_of(step: &Step, world: &World<'_>) -> (Vec<Vec<String>>, String) {
    let words = |w: &[&str]| w.iter().map(|w| (*w).to_owned()).collect::<Vec<String>>();
    match step {
        Step::PassVote => (vec![words(&["passvote"])], "pass the vote".to_owned()),
        Step::NextMap { game: Some(game) } => {
            let mut command = vec!["nextmap".to_owned()];
            command.extend(game_args(game));
            (vec![command], format!("set {} next", game.said()))
        }
        Step::NextMap { game: None } => (vec![words(&["nextmap", "clear"])], "take the next game off the queue".to_owned()),
        Step::QueueAdd { game } => {
            let mut command = words(&["queue", "add"]);
            command.extend(game_args(game));
            (vec![command], format!("queue {}", game.said()))
        }
        Step::QueueClear => (vec![words(&["queue", "clear"])], "clear the queue".to_owned()),
        Step::Load { game } => {
            let mut next = vec!["nextmap".to_owned()];
            next.extend(game_args(game));
            (vec![next, words(&["endgame"])], format!("play {} now", game.said()))
        }
        Step::Next => (vec![words(&["next"])], "play the rotation's next game now".to_owned()),
        Step::Replay => (vec![words(&["replay"])], "play this game again".to_owned()),
        Step::EndRound => (vec![words(&["endround"])], "end the round".to_owned()),
        Step::EndGame => (vec![words(&["endgame"])], "end the game".to_owned()),
        Step::Forge { switch, value } => {
            let mut command = vec!["mapswitch".to_owned(), switch.clone()];
            command.extend(value.split_whitespace().map(str::to_owned));
            (vec![command], format!("switch Forge's {switch} {value}"))
        }
        Step::SaveState => (vec![words(&["state", "save"])], "save the server's state".to_owned()),
        Step::SaveForge { name } => {
            let whole = match name {
                Some(name) => super::play::save_name(name).unwrap_or_else(|_| format!("{}{name}", super::play::SAVE_PREFIX)),
                None => {
                    let at = at_in(world.wall, &world.zone);
                    format!("{}{} {:02}.{:02}", super::play::SAVE_PREFIX, day_key(world.wall, &world.zone), at.hour, at.minute)
                }
            };
            (vec![vec!["forge".to_owned(), "save".to_owned(), whole.clone()]], format!("save the Forge map as {whole}"))
        }
        other => (Vec::new(), other.kind().to_owned()),
    }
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
                ..ServerNow::default()
            },
            ServerNow { id: 2, name: "Bravo".into(), up: true, count: Some(1), slots: Some(8), on: vec![on("x", "Xan", Rank::Member, true)], ..ServerNow::default() },
            ServerNow { id: 3, name: "Charlie".into(), up: false, ..ServerNow::default() },
        ]
    }

    /// 2026-12-04, a Friday, 20:05 UTC.
    const FRIDAY: i64 = 1_796_414_700;

    fn world(servers: &[ServerNow]) -> World<'_> {
        World::new(servers, FRIDAY, TimeZone::UTC, 7)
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
        let said = plan(&rule(vec![Step::Say { to: Where::Here, text: "Hi {player}: {players}/{slots} on {server}, {map} {mode}, {fps} fps at {time}, staff {staff} ({rule}) [{victim}]".into(), color: None }]), &joined(), &w, &mut Turns::new());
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
            Step::Say { to: Where::Others, text: "elsewhere".into(), color: None },
            Step::Say { to: Where::Server(3), text: "down there".into(), color: None },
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
        let planned = plan(&rule(vec![Step::Say { to: Where::Every, text: "x".into(), color: None }, Step::Say { to: Where::Others, text: "y".into(), color: None }]), &joined(), &world(&lonely), &mut Turns::new());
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
