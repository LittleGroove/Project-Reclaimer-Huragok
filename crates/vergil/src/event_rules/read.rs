//! A rule read back in words (stage 6): WHEN, each ONLY IF, each THEN, its limits and where it runs, as the editors
//! show it under the rule and before it's saved (`design/oni-rcon/07` §13's read-back, in Huragok's own words). Pure:
//! the servers' and channels' names are handed in ([`Names`]).

use super::blocks::{Condition, Day, Place, ServerState, Step, Trigger, Where};
use super::parts::seconds_word;
use super::plan::titled;
use super::{EventRule, Scope};
use crate::rank::Rank;

/// What the words name servers and channels by: each server's id and name, each channel's id and name (the channels
/// the Discord bot can post in).
#[derive(Clone, Copy, Debug, Default)]
pub struct Names<'a> {
    /// (id, name).
    pub servers: &'a [(i64, String)],
    /// (id, name).
    pub channels: &'a [(String, String)],
}

impl Names<'_> {
    /// A server's name, else its number.
    pub fn server(&self, id: i64) -> String {
        self.servers.iter().find(|(s, _)| *s == id).map_or_else(|| format!("server {id}"), |(_, name)| name.clone())
    }

    /// A channel as Discord shows it (`#staff`), else its id.
    pub fn channel(&self, id: &str) -> String {
        self.channels.iter().find(|(c, _)| c == id).map_or_else(|| id.to_owned(), |(_, name)| format!("#{name}"))
    }
}

/// "a moderator or above", "faculty or above", "an admin or above".
fn or_above(rank: Rank) -> String {
    format!("{} or above", rank.a())
}

/// Several things joined: "a, b or c".
fn either(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn day_name(day: Day) -> &'static str {
    match day {
        Day::Monday => "Monday",
        Day::Tuesday => "Tuesday",
        Day::Wednesday => "Wednesday",
        Day::Thursday => "Thursday",
        Day::Friday => "Friday",
        Day::Saturday => "Saturday",
        Day::Sunday => "Sunday",
    }
}

fn minutes_said(minutes: u32) -> String {
    match minutes {
        1 => "every minute".to_owned(),
        m if m % 60 == 0 => format!("every {}", crate::time::describe_time(u64::from(m) * 60)),
        m => format!("every {m} minutes"),
    }
}

/// WHEN, in words: "a player joins".
pub fn when(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Medal { medals } if medals.is_empty() => "a player earns any medal".to_owned(),
        Trigger::Medal { medals } => format!("a player earns {}", either(medals)),
        Trigger::FirstKill => "the first kill of a game".to_owned(),
        Trigger::KillsReached { kills } => format!("a player reaches {kills} kills in a game"),
        Trigger::Betrayal => "a player kills a teammate".to_owned(),
        Trigger::FrameRateUnder { fps } => format!("the frame rate falls under {fps}"),
        Trigger::FrameRateBack { fps } => format!("the frame rate is back to {fps} or more"),
        Trigger::Join => "a player joins".to_owned(),
        Trigger::Leave => "a player leaves".to_owned(),
        Trigger::Vote { subject: None } => "a player calls a vote".to_owned(),
        Trigger::Vote { subject: Some(word) } => format!("a player calls a {word} vote"),
        Trigger::GameStart => "a game starts".to_owned(),
        Trigger::GameEnd => "a game ends".to_owned(),
        Trigger::Ballot => "the vote on what plays next opens".to_owned(),
        Trigger::Down { seconds } => format!("the server has been down {} (not stopped on purpose)", crate::time::describe_time(u64::from(*seconds))),
        Trigger::Back => "the server is back after an outage".to_owned(),
        Trigger::Full => "the server fills up".to_owned(),
        Trigger::Empty => "the last player leaves".to_owned(),
        Trigger::PlayersUpTo { players } => format!("{players} or more players are on, from fewer"),
        Trigger::PlayersUnder { players } => format!("fewer than {players} players are on, from more"),
        Trigger::Every { minutes } => minutes_said(*minutes),
        Trigger::At { clock } => format!("at the times {clock} (minute, hour, day, month, weekday)"),
        Trigger::Chat { words, channel } => {
            let quoted: Vec<String> = words.iter().map(|w| format!("“{w}”")).collect();
            let channel = channel.as_deref().map(|c| format!(" in {c} chat")).unwrap_or_default();
            format!("a player says {}{channel}", either(&quoted))
        }
        Trigger::FirstJoin => "a player joins for the first time ever".to_owned(),
        Trigger::BackAfter { days } => format!("a player comes back after {} or more away", crate::time::describe_time(u64::from(*days) * 86_400)),
        Trigger::NewName => "a player joins under a name they've never used here".to_owned(),
        Trigger::OnFor { minutes } => format!("a player has been on for {} (once a visit)", crate::time::describe_time(u64::from(*minutes) * 60)),
        Trigger::Death => "a player dies".to_owned(),
        Trigger::Suicide => "a player dies by their own hand or a fall".to_owned(),
        Trigger::TeamChanged => "a player's team changes".to_owned(),
        Trigger::RankGiven { rank: None } => "a player is given a rank".to_owned(),
        Trigger::RankGiven { rank: Some(rank) } => format!("a player is made {}", rank.a()),
        Trigger::RankTaken => "a player's rank is taken".to_owned(),
        Trigger::Linked => "a player links their Discord".to_owned(),
        Trigger::Cheat => "the anti-cheat reports a player".to_owned(),
        Trigger::ServerStarted => "the server is started".to_owned(),
        Trigger::ServerRestarted => "the server is restarted on purpose".to_owned(),
        Trigger::UpdateWaiting => "an update waits for the game's end".to_owned(),
        Trigger::Counter { counter, value } => format!("{} reaches {value}", counter.said()),
        Trigger::VoteEnded { state, subject } => {
            let vote = subject.as_ref().map_or_else(|| "a vote".to_owned(), |s| format!("a {s} vote"));
            match state {
                Some(state) => format!("{vote} {}", state.said()),
                None => format!("{vote} ends (passed, failed or cancelled)"),
            }
        }
        Trigger::Refused => "the server turns a player away as they join".to_owned(),
        Trigger::TeamScore { score } => format!("a team's score reaches {score}"),
        Trigger::PollAnswered { answer: None } => "a poll is decided (won by an answer, or by none)".to_owned(),
        Trigger::PollAnswered { answer: Some(answer) } => format!("a poll is won by “{answer}”"),
        Trigger::VoteGate { subject } => {
            let vote = subject.as_ref().map_or_else(|| "a vote".to_owned(), |s| format!("a {s} vote"));
            format!("a player's call for {vote} waits at the vote gate (on a server whose dedicated.toml has it on)")
        }
        Trigger::BotJoin { name: None } => "a bot joins the server's chat (a bot isn't a player)".to_owned(),
        Trigger::BotJoin { name: Some(name) } => format!("the bot “{name}” joins the server's chat (any case; a bot isn't a player)"),
        Trigger::BotLeave { name } => {
            let bot = name.as_ref().map_or_else(|| "a bot".to_owned(), |n| format!("the bot “{n}” (any case)"));
            format!("{bot} leaves: kicked, banned, lost its role, or left by itself ({{reason}})")
        }
        Trigger::PanelPress { panel: None, .. } => "a player presses a button on any panel".to_owned(),
        Trigger::PanelPress { panel: Some(panel), button: None } => format!("a player presses a button on the panel “{panel}”"),
        Trigger::PanelPress { panel: Some(panel), button: Some(button) } => format!("a player presses “{button}” on the panel “{panel}”"),
    }
}

/// One condition (ONLY IF), in words: "a moderator or above is on any server".
pub fn only_if(condition: &Condition, names: &Names<'_>) -> String {
    match condition {
        Condition::Players { server, at_least, at_most } => {
            let place = server.map_or_else(|| "this server".to_owned(), |id| names.server(id));
            match (at_least, at_most) {
                (1, 128) => format!("someone is on {place}"),
                (0, 0) => format!("nobody is on {place}"),
                (low, 128) => format!("{low} or more players are on {place}"),
                (0, high) => format!("{high} players or fewer are on {place}"),
                (low, high) if low == high => format!("exactly {low} players are on {place}"),
                (low, high) => format!("{low} to {high} players are on {place}"),
            }
        }
        Condition::StaffOn { rank, place, on } => {
            let place = match place {
                Place::Any => "any server",
                Place::Here => "this server",
                Place::Others => "another server",
            };
            if *on { format!("{} is on {place}", or_above(*rank)) } else { format!("no {} or above is on {place}", rank.said()) }
        }
        // `player+` is anyone: no rank or any rank (the editors' audit, 29 December 2026: it was said as no rank)
        Condition::PlayerRank { rank: Rank::Player, or_above: true } => "the player is anyone, with a rank or without".to_owned(),
        Condition::PlayerRank { rank: Rank::Player, or_above: false } => "the player has no rank".to_owned(),
        Condition::PlayerRank { rank, or_above: true } => format!("the player is {}", or_above(*rank)),
        Condition::PlayerRank { rank, or_above: false } => format!("the player is {}", rank.a()),
        Condition::Kd { kd, kills } => format!("the player has {kd} kills or more for each death this game, and {kills} kills or more"),
        Condition::Day { days } => {
            let days: Vec<String> = days.iter().map(|d| day_name(*d).to_owned()).collect();
            format!("it's {}", either(&days))
        }
        Condition::Time { from, to } => format!("the time is from {from} to {to}"),
        Condition::FrameRateUnder { fps } => format!("the frame rate is under {fps}"),
        Condition::Map { words } => format!("the map's name has “{words}” in it"),
        Condition::Mode { words } => format!("the game type's name has “{words}” in it"),
        Condition::ServerIs { server, state } => {
            let state = match state {
                ServerState::Up => "up",
                ServerState::Down => "down",
                ServerState::Full => "full",
                ServerState::Empty => "up with nobody on",
            };
            format!("{} is {state}", names.server(*server))
        }
        Condition::TeamsUneven { gap: 1 } => "this server's teams are uneven: the biggest has a player or more than the smallest with anyone on".to_owned(),
        Condition::TeamsUneven { gap } => format!("this server's teams are uneven: the biggest has {gap} players or more than the smallest with anyone on"),
        Condition::Not { condition } => format!("it isn't so that {}", only_if(condition, names)),
        Condition::AnyOf { conditions } => {
            let each: Vec<String> = conditions.iter().map(|c| only_if(c, names)).collect();
            format!("any of these: {}", each.join("; or "))
        }
        Condition::NameIs { name } if name.starts_with('*') || name.ends_with('*') => format!("the player's name matches “{name}” (any case; * is anything)"),
        Condition::NameIs { name } => format!("the player's name is “{name}” (any case)"),
        Condition::NameHas { words } => format!("the player's name has the words “{words}” (any case)"),
        Condition::PlayerId { ids } if ids.len() == 1 => format!("the player's ID is {}", ids[0]),
        Condition::PlayerId { ids } => format!("the player's ID is one of {}", ids.join(", ")),
        Condition::Marked { mark, whom, here } => {
            format!("{} has the mark {mark}{}{}", whom.on.said(), about(*whom), if *here { " made on this server" } else { "" })
        }
        Condition::FirstTime => "it's the player's first visit".to_owned(),
        Condition::Visits { span } => format!("the player's visits are {}", span.said()),
        Condition::KnownFor { days: 0 } => "Huragok has seen the player before (any time)".to_owned(),
        Condition::KnownFor { days } => format!("the player was first seen {} or longer ago", crate::time::describe_time(u64::from(*days) * 86_400)),
        Condition::Linked => "the player has linked their Discord".to_owned(),
        Condition::Team { team } => format!("the player is on {} team", titled(team)),
        Condition::Alive => "the player is alive".to_owned(),
        Condition::Kills { span } => format!("the player's kills this game are {}", span.said()),
        Condition::Deaths { span } => format!("the player's deaths this game are {}", span.said()),
        Condition::Betrayals { span } => format!("the player's betrayals this game are {}", span.said()),
        Condition::Suicides { span } => format!("the player's suicides this game are {}", span.said()),
        Condition::Muted => "the player is muted on this server".to_owned(),
        Condition::Strikes { span } => format!("the player's strikes in force are {}", span.said()),
        Condition::Counter { counter, span } => format!("{} is {}", counter.said(), span.said()),
        Condition::Chance { percent } => format!("a {percent}% chance comes up"),
        Condition::Date { from, to } if from == to => format!("today is {from} (month-day)"),
        Condition::Date { from, to } => format!("today is from {from} to {to} (month-day)"),
        Condition::Phase { phase } => format!("the server's phase is {}", phase.replace('_', " ")),
        Condition::TeamSize { team, span } => format!("{} team has {} players", titled(team), span.said()),
        Condition::TargetRank { rank: Rank::Player, or_above: true } => "the vote's target is anyone, with a rank or without".to_owned(),
        Condition::TargetRank { rank: Rank::Player, or_above: false } => "the vote's target has no rank".to_owned(),
        Condition::TargetRank { rank, or_above: true } => format!("the vote's target is {}", or_above(*rank)),
        Condition::TargetRank { rank, or_above: false } => format!("the vote's target is {}", rank.a()),
        Condition::Tag { tag } => format!("the player's service tag is {tag}"),
        Condition::Device { devices } => {
            let fingerprints: Vec<String> = devices.iter().filter(|d| *d != super::play::NO_DEVICE).cloned().collect();
            let none = devices.iter().any(|d| d == super::play::NO_DEVICE);
            match (fingerprints.as_slice(), none) {
                ([], _) => "the server has no device fingerprint for the player".to_owned(),
                (each, false) => format!("the player's device is {}", either(each)),
                (each, true) => format!("the player's device is {}, or the server has no fingerprint for it", either(each)),
            }
        }
        Condition::Score { team, span } => format!("{} team's score is {}", titled(team), span.said()),
        Condition::ScoreGap { span } => format!("the leading team is ahead of the next by {}", span.said()),
        Condition::NextIs { words } => format!("the next game's map or mode has “{words}” in it"),
    }
}

/// Where a line goes, in words: "this server", "every server", "Alpha".
pub fn where_said(to: Where, names: &Names<'_>) -> String {
    match to {
        Where::Here => "this server".to_owned(),
        Where::Every => "every server".to_owned(),
        Where::Others => "the other servers".to_owned(),
        Where::Server(id) => names.server(id),
    }
}

/// One step (THEN), in words: "say on this server: “Welcome!”".
pub fn then(step: &Step, names: &Names<'_>) -> String {
    match step {
        Step::Say { to, text, color: None } => format!("say on {}: “{text}”", where_said(*to, names)),
        Step::Say { to, text, color: Some(color) } => format!("say on {} in {color}: “{text}”", where_said(*to, names)),
        Step::SayInTurn { to, texts } => {
            let texts: Vec<String> = texts.iter().map(|t| format!("“{t}”")).collect();
            format!("say the next of {} in turn on {}: {}", texts.len(), where_said(*to, names), texts.join(" / "))
        }
        Step::TellPlayer { text } => format!("tell the player: “{text}”"),
        Step::TellStaff { rank, place, text } => {
            let place = match place {
                Place::Any => "any server",
                Place::Here => "this server",
                Place::Others => "the other servers",
            };
            format!("tell each {} or above on {place}: “{text}”", rank.said())
        }
        Step::CancelVote => "cancel the vote".to_owned(),
        Step::Shuffle => "shuffle the teams (in a lobby or a round)".to_owned(),
        Step::MovePlayer { team } => format!("move the player to {} team", titled(team)),
        Step::Wait { seconds } => format!("wait {seconds} s"),
        Step::Post { channel, text } if channel.is_empty() => format!("post in Discord (no channel picked yet): “{text}”"),
        Step::Post { channel, text } => format!("post in {}: “{text}”", names.channel(channel)),
        Step::Kick { reason } => format!("kick the player, who may come straight back (never staff): “{reason}”"),
        Step::KickFor { seconds, reason } => format!("kick the player and keep them out {} (never staff): “{reason}”", crate::time::describe_time(u64::from(*seconds))),
        Step::Mute { silence, seconds, reason } => {
            let time = seconds.map_or_else(|| "for as long as the server keeps it".to_owned(), |s| format!("for {}", crate::time::describe_time(u64::from(s))));
            format!("mute {} on this server {time}, unless they're muted already (never staff): “{reason}”", silence.said())
        }
        Step::SayRandom { to, texts } => {
            let texts: Vec<String> = texts.iter().map(|t| format!("“{t}”")).collect();
            format!("say one of {} at random on {}: {}", texts.len(), where_said(*to, names), texts.join(" / "))
        }
        Step::Note { text } => format!("note on the player's record: “{text}”"),
        Step::Balance => "balance the teams once, as !balance does".to_owned(),
        Step::Voice { voice, on, minutes } => {
            let back = minutes.map(|m| format!(", back after {}", crate::time::describe_time(u64::from(m) * 60))).unwrap_or_default();
            format!("turn {} {} on this server{back}", voice.said(), if *on { "on" } else { "off" })
        }
        Step::Count { counter, change } => change.said(&counter.said()),
        Step::Mark { mark, whom, seconds, here } => {
            let time = seconds.map_or_else(|| "for good".to_owned(), |s| format!("for {}", crate::time::describe_time(u64::from(s))));
            format!("mark {} {mark}{} {time}{}", whom.on.said(), about(*whom), if *here { ", on this server" } else { "" })
        }
        Step::Unmark { mark, whom, here } => format!("take the mark {mark}{} off {}{}", about(*whom), whom.on.said(), if *here { " (this server's)" } else { "" }),
        Step::Poll { seconds, question, answers } => {
            let answers: Vec<String> = answers.iter().map(|a| format!("“{a}”")).collect();
            format!("open a poll on this server for {seconds} s: “{question}” {} (an answer never runs a command)", answers.join(" / "))
        }
        Step::Dm { text } => format!("send the player a Discord direct message, if they've linked their Discord: “{text}”"),
        Step::AllowVote => "let the call through the vote gate".to_owned(),
        Step::DenyVote { reason } => format!("turn the call down at the vote gate (nobody else sees it, and its caller can call again): “{reason}”"),
        Step::StartVote { vote } => format!("call {}", super::play::vote_said(vote)),
        Step::PassVote => "pass the vote under way".to_owned(),
        Step::NextMap { game: Some(game) } => format!("set the next game to {}, this game going on", game.said()),
        Step::NextMap { game: None } => "take the next game off the queue".to_owned(),
        Step::QueueAdd { game } => format!("add {} to the next-game queue", game.said()),
        Step::QueueClear => "clear the next-game queue".to_owned(),
        Step::Load { game } => format!("play {} now: set it next, then end this game", game.said()),
        Step::Next => "end this game and play the rotation's next (the queue stays as it is)".to_owned(),
        Step::Replay => "play this game again".to_owned(),
        Step::EndRound => "end the round".to_owned(),
        Step::EndGame => "end the game, its scores as they stand".to_owned(),
        Step::Forge { switch, value } => format!("switch Forge's {switch} to {value} on a Forge game (until the next game)"),
        Step::ServerName { text } => format!("rename the server, live: “{text}”"),
        Step::MaxPing { ms: Some(ms) } => format!("let players join with a ping up to {ms} ms, live"),
        Step::MaxPing { ms: None } => "lift the ping limit, live".to_owned(),
        Step::TeamCount { teams } => format!("deal the players into {teams} teams, live"),
        Step::Joins { open: true } => "open joins, live".to_owned(),
        Step::Joins { open: false } => "close joins (new players are kept out), live".to_owned(),
        Step::Weight { of, name, mode, weight } => {
            let what = match (of.as_str(), mode) {
                ("gametype", _) => format!("the game type {name}"),
                (_, Some(mode)) => format!("{mode} on {name}"),
                _ => format!("the map {name}"),
            };
            match weight {
                Some(w) => format!("weigh {what} {w} on the ballot, live"),
                None => format!("put {what}'s weight on the ballot back to the file's, live"),
            }
        }
        Step::SaveState => "save the server's state".to_owned(),
        Step::SaveForge { name } => match name.as_deref().map(super::play::save_name) {
            Some(Ok(whole)) => format!("save the Forge map being played as {whole}"),
            _ => format!("save the Forge map being played as {}<the date and time>", super::play::SAVE_PREFIX),
        },
        Step::RestartWhenEmpty => "restart the server once nobody is on, through the Superintendent (a restart on purpose)".to_owned(),
        Step::RestartAfterGame => "restart the server once this game ends, through the Superintendent (a restart on purpose)".to_owned(),
        Step::Panel { id, title, lines, buttons, progress, slot, color, timeout } => {
            let parts = panel_said(lines, buttons, progress.as_deref(), slot.as_deref(), color.as_deref(), *timeout);
            format!("show the panel {id} on every player's screen on this server: “{title}”{parts}")
        }
        Step::PanelUpdate { id, lines, buttons, progress, slot, color, timeout } => {
            let parts = panel_said(lines, buttons, progress.as_deref(), slot.as_deref(), color.as_deref(), *timeout);
            format!("change the panel {id} on this server, the rest as it is{parts}")
        }
        Step::PanelHide { id } => format!("hide the panel {id} on this server"),
    }
}

/// A panel's parts in words, each after a semicolon: its lines, its buttons (labels only), its progress, where, its
/// colour and how long it shows; nothing for a part it doesn't give.
fn panel_said(lines: &[String], buttons: &[String], progress: Option<&str>, slot: Option<&str>, color: Option<&str>, timeout: Option<u32>) -> String {
    let quoted = |items: &[String]| items.iter().map(|i| format!("“{i}”")).collect::<Vec<_>>().join(" / ");
    let mut parts = Vec::new();
    if !lines.is_empty() {
        parts.push(format!("lines {}", quoted(lines)));
    }
    if !buttons.is_empty() {
        parts.push(format!("buttons {} (labels only: a press is a panel_press)", quoted(buttons)));
    }
    match progress {
        Some("off") => parts.push("no progress bar".to_owned()),
        Some(p) => parts.push(format!("progress {p}")),
        None => {}
    }
    if let Some(slot) = slot {
        parts.push(if slot == "side" { "at the side".to_owned() } else { format!("at the {slot}") });
    }
    match color {
        Some("off") => parts.push("in the server's own colour".to_owned()),
        Some(c) => parts.push(format!("in {c}")),
        None => {}
    }
    match timeout {
        Some(0) => parts.push("until it's hidden".to_owned()),
        Some(s) => parts.push(format!("for {}", crate::time::describe_time(u64::from(s)))),
        None => {}
    }
    parts.into_iter().map(|p| format!("; {p}")).collect()
}

/// Whom a pair's mark is about, as a read-back says it after the mark's name: " about the vote's target" (nothing for one
/// player).
fn about(whom: super::parts::Whom) -> String {
    whom.about.map(|a| format!(" about {}", a.said())).unwrap_or_default()
}

/// A time in a line's words, for the editors' fields: `10m`.
pub fn time_word(seconds: u32) -> String {
    seconds_word(seconds)
}

/// Where it runs, in words: "every server", "Alpha and Bravo", "no server" (every one unticked, or its servers removed:
/// the window's audit, 29 December 2026, V4: it was "nowhere (its servers were removed)" for one just unticked too).
pub fn servers(scope: &Scope, names: &Names<'_>) -> String {
    match scope {
        Scope::Every => "every server".to_owned(),
        Scope::Some(list) if list.is_empty() => "no server".to_owned(),
        Scope::Some(list) => {
            let named: Vec<String> = list.iter().map(|id| names.server(*id)).collect();
            match named.as_slice() {
                [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
                _ => named.join(""),
            }
        }
    }
}

/// Its limits and its clock, in words.
pub fn limits(rule: &EventRule) -> String {
    let whom = if rule.when.has_player() { "the same server and player" } else { "the same server" };
    let again = match rule.cooldown {
        0 => "It may fire again at once".to_owned(),
        s => format!("Not again for {} for {whom}", crate::time::describe_time(u64::from(s))),
    };
    let clock = rule.zone.as_deref().map_or_else(|| "this machine's clock".to_owned(), |zone| format!("{zone}'s clock"));
    if rule.per_hour == 0 {
        return format!("{again}, as often as it's asked; its times on {clock}.");
    }
    let hour = if rule.per_hour == 1 { "once an hour".to_owned() } else { format!("{} times an hour", rule.per_hour) };
    format!("{again}, at most {hour} on each server; its times on {clock}.")
}

/// The whole rule, read back: WHEN (and where), each ONLY IF, each THEN, then its limits.
pub fn read_back(rule: &EventRule, names: &Names<'_>) -> Vec<String> {
    let mut lines = vec![format!("WHEN {}, on {}", when(&rule.when), servers(&rule.servers, names))];
    for (n, condition) in rule.only_if.iter().enumerate() {
        lines.push(format!("{} {}", if n == 0 { "ONLY IF" } else { "AND" }, only_if(condition, names)));
    }
    for (n, step) in rule.then.iter().enumerate() {
        lines.push(format!("{} {}", if n == 0 { "THEN" } else { "AND THEN" }, then(step, names)));
    }
    for (n, step) in rule.otherwise.iter().enumerate() {
        lines.push(format!("{} {}", if n == 0 { "OTHERWISE" } else { "AND OTHERWISE" }, then(step, names)));
    }
    // OTHERWISE runs when a condition doesn't hold: with none, never
    if rule.only_if.is_empty() && !rule.otherwise.is_empty() {
        lines.push("Its OTHERWISE steps never run: it has no ONLY IF to fail.".to_owned());
    }
    lines.push(limits(rule));
    if let Some(restart) = restart(rule) {
        lines.push(restart);
    }
    lines
}

/// A rule's restart switch, in words: for one that changes a live setting, whether what it changed goes back at the
/// server's next start or restart (the host, 29 December 2026). None for any other rule.
pub fn restart(rule: &EventRule) -> Option<String> {
    if !rule.changes_live() {
        return None;
    }
    Some(if rule.reset_at_restart {
        "At the server's next start or restart, the live settings it changed go back to what they were before it changed them.".to_owned()
    } else {
        "The live settings it changes are kept through a restart on a server that saves its state (restore_state); one that doesn't reads its own file again.".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type Named = (Vec<(i64, String)>, Vec<(String, String)>);

    fn names() -> Named {
        (vec![(1, "Alpha".into()), (2, "Bravo".into())], vec![("123456789012345678".into(), "staff".into())])
    }

    #[test]
    fn a_rule_reads_back_in_words_naming_servers_and_channels() {
        let (servers, channels) = names();
        let names = Names { servers: &servers, channels: &channels };
        let mut rule = EventRule::new("Lag", Trigger::FrameRateUnder { fps: 30 }, vec![
            Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: "{server} at {fps}".into() },
            Step::Post { channel: "123456789012345678".into(), text: "lag".into() },
            Step::Say { to: Where::Server(2), text: "hi".into(), color: None },
        ]);
        rule.only_if = vec![Condition::Players { server: None, at_least: 1, at_most: 128 }, Condition::StaffOn { rank: Rank::Admin, place: Place::Here, on: false }];
        rule.servers = Scope::Some(vec![1, 2]);
        rule.cooldown = 900;
        assert_eq!(
            read_back(&rule, &names),
            [
                "WHEN the frame rate falls under 30, on Alpha and Bravo",
                "ONLY IF someone is on this server",
                "AND no admin or above is on this server",
                "THEN tell each moderator or above on any server: “{server} at {fps}”",
                "AND THEN post in #staff: “lag”",
                "AND THEN say on Bravo: “hi”",
                "Not again for 15 minutes for the same server, at most 60 times an hour on each server; its times on this machine's clock.",
            ]
        );
    }

    #[test]
    fn every_trigger_condition_and_step_has_its_words() {
        let (servers, channels) = names();
        let names = Names { servers: &servers, channels: &channels };
        assert_eq!(when(&Trigger::Medal { medals: vec!["Double Kill".into(), "Killjoy".into(), "Perfection".into()] }), "a player earns Double Kill, Killjoy or Perfection");
        assert_eq!(when(&Trigger::Every { minutes: 120 }), "every 2 hours");
        assert_eq!(when(&Trigger::Every { minutes: 45 }), "every 45 minutes");
        assert_eq!(when(&Trigger::Vote { subject: Some("kick".into()) }), "a player calls a kick vote");
        assert_eq!(only_if(&Condition::PlayerRank { rank: Rank::Member, or_above: true }, &names), "the player is a member or above");
        assert_eq!(only_if(&Condition::Day { days: vec![Day::Saturday, Day::Sunday] }, &names), "it's Saturday or Sunday");
        assert_eq!(only_if(&Condition::ServerIs { server: 9, state: ServerState::Down }, &names), "server 9 is down", "a server Huragok doesn't name: its number");
        assert_eq!(only_if(&Condition::TeamsUneven { gap: 2 }, &names), "this server's teams are uneven: the biggest has 2 players or more than the smallest with anyone on");
        assert_eq!(then(&Step::SayInTurn { to: Where::Every, texts: vec!["a".into(), "b".into()] }, &names), "say the next of 2 in turn on every server: “a” / “b”");
        assert_eq!(then(&Step::MovePlayer { team: "blue".into() }, &names), "move the player to Blue team");
        assert_eq!(then(&Step::Post { channel: "999999999999999999".into(), text: "x".into() }, &names), "post in 999999999999999999: “x”");
        assert_eq!(then(&Step::TellStaff { rank: Rank::Faculty, place: Place::Others, text: "x".into() }, &names), "tell each faculty or above on the other servers: “x”");
        assert_eq!(super::servers(&Scope::Some(Vec::new()), &names), "no server", "right whether its servers were unticked or removed");
    }

    #[test]
    fn tiers_b_and_c_read_back_in_words_and_the_restart_switch_is_said() {
        use crate::event_rules::{Game, Span, VoteEnd};
        let (servers, channels) = names();
        let names = Names { servers: &servers, channels: &channels };
        assert_eq!(when(&Trigger::VoteEnded { state: Some(VoteEnd::Passed), subject: Some("kick".into()) }), "a kick vote passes");
        assert_eq!(when(&Trigger::VoteGate { subject: Some("kick".into()) }), "a player's call for a kick vote waits at the vote gate (on a server whose dedicated.toml has it on)");
        assert_eq!(when(&Trigger::TeamScore { score: 50 }), "a team's score reaches 50");
        assert_eq!(only_if(&Condition::ScoreGap { span: Span::at_least(10) }, &names), "the leading team is ahead of the next by 10 or more");
        assert_eq!(only_if(&Condition::Score { team: "red".into(), span: Span::at_least(40) }, &names), "Red team's score is 40 or more");
        assert_eq!(only_if(&Condition::Device { devices: vec!["none".into()] }, &names), "the server has no device fingerprint for the player");
        assert_eq!(then(&Step::Load { game: Game { map: "Guardian".into(), mode: Some("Slayer".into()) } }, &names), "play Slayer on Guardian now: set it next, then end this game");
        assert_eq!(then(&Step::Say { to: Where::Here, text: "x".into(), color: Some("#33aaff".into()) }, &names), "say on this server in #33aaff: “x”");
        assert_eq!(then(&Step::SaveForge { name: Some("Night".into()) }, &names), "save the Forge map being played as rule-Night");
        let mut rule = EventRule::new("Night", Trigger::Every { minutes: 30 }, vec![Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight: Some(10) }]);
        assert!(read_back(&rule, &names).last().unwrap().starts_with("At the server's next start or restart, the live settings it changed go back"));
        rule.reset_at_restart = false;
        assert!(read_back(&rule, &names).last().unwrap().contains("kept through a restart on a server that saves its state"));
        assert!(restart(&EventRule::new("x", Trigger::Join, vec![Step::Balance])).is_none(), "said only for a rule that changes a live setting");
    }
}
