//! A rule read back in words (stage 6): WHEN, each ONLY IF, each THEN, its limits and where it runs, as the editors
//! show it under the rule and before it's saved (`design/oni-rcon/07` §13's read-back, in Huragok's own words). Pure:
//! the servers' and channels' names are handed in ([`Names`]).

use super::blocks::{Condition, Day, Place, ServerState, Step, Trigger, Where};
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
        Condition::PlayerRank { rank: Rank::Player, .. } => "the player has no rank".to_owned(),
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
        Step::Say { to, text } => format!("say on {}: “{text}”", where_said(*to, names)),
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
    }
}

/// Where it runs, in words: "every server", "Alpha and Bravo", "nowhere (its servers were removed)".
pub fn servers(scope: &Scope, names: &Names<'_>) -> String {
    match scope {
        Scope::Every => "every server".to_owned(),
        Scope::Some(list) if list.is_empty() => "nowhere (its servers were removed)".to_owned(),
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
    let hour = if rule.per_hour == 1 { "once an hour".to_owned() } else { format!("{} times an hour", rule.per_hour) };
    let clock = rule.zone.as_deref().map_or_else(|| "this machine's clock".to_owned(), |zone| format!("{zone}'s clock"));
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
    lines.push(limits(rule));
    lines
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
            Step::Say { to: Where::Server(2), text: "hi".into() },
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
        assert_eq!(super::servers(&Scope::Some(Vec::new()), &names), "nowhere (its servers were removed)");
    }
}
