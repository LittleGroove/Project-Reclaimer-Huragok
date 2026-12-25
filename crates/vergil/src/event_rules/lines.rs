//! A rule written and read as lines (stage 6): what `huragok event-rules` takes (`--when`, `--if`, `--then`) and what
//! Discord's form shows and reads back, one line for WHEN, a line for each condition and each step. Each line starts
//! with its block's kind as kept (`every 30`, `players 1-128`, `say: Welcome!`); what follows is its fields. The
//! window edits the same blocks in forms. Writing a rule out and reading it back gives the same rule.
//!
//! | Block | Lines |
//! |---|---|
//! | WHEN | `join`, `leave`, `first_kill`, `betrayal`, `game_start`, `game_end`, `ballot`, `back`, `full`, `empty`, `medal` (any) or `medal Double Kill, Killjoy`, `kills_reached 25`, `frame_rate_under 30`, `frame_rate_back 55`, `vote` (any) or `vote kick`, `down 120`, `players_up_to 8`, `players_under 3`, `every 30`, `at 0 20 * * 5` |
//! | ONLY IF | `players 1-16` (`on Alpha`), `staff_on moderator any` (`here`, `others`), `staff_off …`, `player_rank member` (`member+`: or above), `kd 2.5 10`, `day sat sun`, `time 18:00-23:59`, `frame_rate_under 40`, `map guardian`, `mode slayer`, `server_is up Alpha`, `teams_uneven 2` |
//! | THEN | `say: …` (`say every: …`, `say others: …`, `say on Alpha: …`), `say_in_turn: … \|\| …`, `tell_player: …`, `tell_staff moderator any: …`, `cancel_vote`, `shuffle`, `move_player blue`, `wait 10`, `post #staff: …` (`post: …` keeps the channel picked) |
//!
//! A server is named by its name (`server 9` for one Huragok has no name for); a channel by `#name` or its id.

use super::blocks::{Condition, Day, Place, ServerState, Step, Trigger, Where};
use super::read::Names;
use super::{EventRule, Scope};
use crate::rank::Rank;

/// What separates the messages of a `say_in_turn` on its line.
pub const TURN_SEPARATOR: &str = " || ";

/// A line's kind (its first word, in lower case, `-` read as `_`) and the rest, trimmed.
fn split(line: &str) -> (String, &str) {
    let line = line.trim();
    let end = line.find(|c: char| c.is_whitespace() || c == ':').unwrap_or(line.len());
    (line[..end].to_lowercase().replace('-', "_"), line[end..].trim_start())
}

fn number(what: &str, text: &str) -> Result<u32, String> {
    text.trim().parse().map_err(|_| format!("{what} is a whole number, not `{}`", text.trim()))
}

fn rank(text: &str) -> Result<Rank, String> {
    Rank::parse(text).ok_or_else(|| format!("`{}` isn't a rank: member, probationary, moderator, admin, faculty or host", text.trim()))
}

fn place_word(place: Place) -> &'static str {
    match place {
        Place::Any => "any",
        Place::Here => "here",
        Place::Others => "others",
    }
}

fn place(text: &str) -> Result<Place, String> {
    match text.trim().to_lowercase().as_str() {
        "" | "any" => Ok(Place::Any),
        "here" => Ok(Place::Here),
        "others" | "other" => Ok(Place::Others),
        other => Err(format!("where is any, here or others, not `{other}`")),
    }
}

/// A server by its name (any case), or `server 9`.
fn server(text: &str, names: &Names<'_>) -> Result<i64, String> {
    let text = text.trim();
    if let Some((id, _)) = names.servers.iter().find(|(_, name)| name.eq_ignore_ascii_case(text)) {
        return Ok(*id);
    }
    if let Some(id) = text.to_lowercase().strip_prefix("server ").and_then(|n| n.trim().parse::<i64>().ok()) {
        return Ok(id);
    }
    let known: Vec<&str> = names.servers.iter().map(|(_, name)| name.as_str()).collect();
    Err(format!("there's no server called `{text}` (there's {})", if known.is_empty() { "none".to_owned() } else { known.join(", ") }))
}

/// A server as a line names it.
fn server_name(id: i64, names: &Names<'_>) -> String {
    names.server(id)
}

/// A channel by `#name` or its id; empty stays empty (the channel picked elsewhere).
fn channel(text: &str, names: &Names<'_>) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(text.to_owned());
    }
    let wanted = text.trim_start_matches('#');
    match names.channels.iter().find(|(_, name)| name.eq_ignore_ascii_case(wanted)) {
        Some((id, _)) => Ok(id.clone()),
        None => Err(format!("the Discord bot can't post in a channel called #{wanted} (or it isn't online to say)")),
    }
}

/// A channel as a line names it.
fn channel_name(id: &str, names: &Names<'_>) -> String {
    names.channels.iter().find(|(c, _)| c == id).map_or_else(|| id.to_owned(), |(_, name)| format!("#{name}"))
}

// ---- WHEN --------------------------------------------------------------------------------------------------------

/// WHEN as a line: `every 30`.
pub fn trigger_line(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Medal { medals } if medals.is_empty() => "medal".to_owned(),
        Trigger::Medal { medals } => format!("medal {}", medals.join(", ")),
        Trigger::KillsReached { kills } => format!("kills_reached {kills}"),
        Trigger::FrameRateUnder { fps } => format!("frame_rate_under {fps}"),
        Trigger::FrameRateBack { fps } => format!("frame_rate_back {fps}"),
        Trigger::Vote { subject: None } => "vote".to_owned(),
        Trigger::Vote { subject: Some(word) } => format!("vote {word}"),
        Trigger::Down { seconds } => format!("down {seconds}"),
        Trigger::PlayersUpTo { players } => format!("players_up_to {players}"),
        Trigger::PlayersUnder { players } => format!("players_under {players}"),
        Trigger::Every { minutes } => format!("every {minutes}"),
        Trigger::At { clock } => format!("at {clock}"),
        other => other.kind().to_owned(),
    }
}

/// The triggers' kinds, as a line starts.
pub const TRIGGERS: [&str; 20] = [
    "join", "leave", "medal", "first_kill", "kills_reached", "betrayal", "vote", "game_start", "game_end", "ballot", "frame_rate_under", "frame_rate_back", "down", "back", "full",
    "empty", "players_up_to", "players_under", "every", "at",
];

/// WHEN read from a line, checked.
pub fn trigger(line: &str) -> Result<Trigger, String> {
    let (kind, rest) = split(line);
    let nothing_more = |t: Trigger| if rest.is_empty() { Ok(t) } else { Err(format!("`{kind}` takes nothing after it")) };
    let trigger = match kind.as_str() {
        "join" => nothing_more(Trigger::Join)?,
        "leave" => nothing_more(Trigger::Leave)?,
        "first_kill" => nothing_more(Trigger::FirstKill)?,
        "betrayal" => nothing_more(Trigger::Betrayal)?,
        "game_start" => nothing_more(Trigger::GameStart)?,
        "game_end" => nothing_more(Trigger::GameEnd)?,
        "ballot" => nothing_more(Trigger::Ballot)?,
        "back" => nothing_more(Trigger::Back)?,
        "full" => nothing_more(Trigger::Full)?,
        "empty" => nothing_more(Trigger::Empty)?,
        "medal" => {
            let medals: Vec<String> = rest.split(',').map(str::trim).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("any")).map(str::to_owned).collect();
            Trigger::Medal { medals }
        }
        "kills_reached" => Trigger::KillsReached { kills: number("kills", rest)? },
        "frame_rate_under" => Trigger::FrameRateUnder { fps: number("a frame rate", rest)? },
        "frame_rate_back" => Trigger::FrameRateBack { fps: number("a frame rate", rest)? },
        "vote" => Trigger::Vote { subject: (!rest.is_empty()).then(|| rest.to_owned()) },
        "down" => Trigger::Down { seconds: number("seconds down", rest)? },
        "players_up_to" => Trigger::PlayersUpTo { players: number("players", rest)? },
        "players_under" => Trigger::PlayersUnder { players: number("players", rest)? },
        "every" => Trigger::Every { minutes: number("minutes", rest)? },
        "at" => Trigger::At { clock: rest.to_owned() },
        "" => return Err("WHEN is empty: it's one of ".to_owned() + &TRIGGERS.join(", ")),
        other => return Err(format!("`{other}` isn't a WHEN Huragok has: it's one of {}", TRIGGERS.join(", "))),
    };
    trigger.checked()
}

// ---- ONLY IF -----------------------------------------------------------------------------------------------------

fn day_word(day: Day) -> &'static str {
    match day {
        Day::Monday => "mon",
        Day::Tuesday => "tue",
        Day::Wednesday => "wed",
        Day::Thursday => "thu",
        Day::Friday => "fri",
        Day::Saturday => "sat",
        Day::Sunday => "sun",
    }
}

fn day(text: &str) -> Result<Day, String> {
    let word = text.trim().to_lowercase();
    let short = word.get(..3).unwrap_or(&word);
    Ok(match short {
        "mon" => Day::Monday,
        "tue" => Day::Tuesday,
        "wed" => Day::Wednesday,
        "thu" => Day::Thursday,
        "fri" => Day::Friday,
        "sat" => Day::Saturday,
        "sun" => Day::Sunday,
        _ => return Err(format!("`{}` isn't a day: mon, tue, wed, thu, fri, sat or sun", text.trim())),
    })
}

fn state_word(state: ServerState) -> &'static str {
    match state {
        ServerState::Up => "up",
        ServerState::Down => "down",
        ServerState::Full => "full",
        ServerState::Empty => "empty",
    }
}

/// A condition as a line: `staff_on moderator any`.
pub fn condition_line(condition: &Condition, names: &Names<'_>) -> String {
    match condition {
        Condition::Players { server, at_least, at_most } => {
            let on = server.map(|id| format!(" on {}", server_name(id, names))).unwrap_or_default();
            format!("players {at_least}-{at_most}{on}")
        }
        Condition::StaffOn { rank, place, on } => format!("{} {} {}", if *on { "staff_on" } else { "staff_off" }, rank.word(), place_word(*place)),
        Condition::PlayerRank { rank, or_above } => format!("player_rank {}{}", rank.word(), if *or_above { "+" } else { "" }),
        Condition::Kd { kd, kills } => format!("kd {kd} {kills}"),
        Condition::Day { days } => format!("day {}", days.iter().map(|d| day_word(*d)).collect::<Vec<_>>().join(" ")),
        Condition::Time { from, to } => format!("time {from}-{to}"),
        Condition::FrameRateUnder { fps } => format!("frame_rate_under {fps}"),
        Condition::Map { words } => format!("map {words}").trim_end().to_owned(),
        Condition::Mode { words } => format!("mode {words}").trim_end().to_owned(),
        Condition::ServerIs { server, state } => format!("server_is {} {}", state_word(*state), server_name(*server, names)),
        Condition::TeamsUneven { gap } => format!("teams_uneven {gap}"),
    }
}

/// The conditions' kinds, as a line starts.
pub const CONDITIONS: [&str; 12] = ["players", "staff_on", "staff_off", "player_rank", "kd", "day", "time", "frame_rate_under", "map", "mode", "server_is", "teams_uneven"];

/// A condition read from a line, checked.
pub fn condition(line: &str, names: &Names<'_>) -> Result<Condition, String> {
    let (kind, rest) = split(line);
    let condition = match kind.as_str() {
        "players" => {
            // ASCII lower case only: it keeps every byte where it was, so the place found is the line's own (a full
            // lower case makes some letters longer or shorter, `İ` or the Kelvin sign, and the slice would split one)
            let (range, on) = match rest.to_ascii_lowercase().find(" on ") {
                Some(at) => (&rest[..at], Some(server(&rest[at + 4..], names)?)),
                None => (rest, None),
            };
            let (low, high) = range.split_once('-').ok_or_else(|| format!("players is a range, as 1-16, not `{}`", range.trim()))?;
            Condition::Players { server: on, at_least: number("at least", low)?, at_most: number("at most", high)? }
        }
        "staff_on" | "staff_off" => {
            let mut words = rest.split_whitespace();
            let rank = rank(words.next().unwrap_or("moderator"))?;
            let place = place(&words.collect::<Vec<_>>().join(" "))?;
            Condition::StaffOn { rank, place, on: kind == "staff_on" }
        }
        "player_rank" => {
            let or_above = rest.trim_end().ends_with('+');
            Condition::PlayerRank { rank: rank(rest.trim_end().trim_end_matches('+'))?, or_above }
        }
        "kd" => {
            let mut words = rest.split_whitespace();
            let kd: f64 = words.next().unwrap_or("").parse().map_err(|_| format!("kd is kills for each death then kills, as kd 2.5 10, not `{rest}`"))?;
            let kills = number("kills", words.next().unwrap_or("0"))?;
            Condition::Kd { kd, kills }
        }
        "day" => Condition::Day { days: rest.split([' ', ',']).filter(|w| !w.trim().is_empty()).map(day).collect::<Result<_, _>>()? },
        "time" => {
            let (from, to) = rest.split_once('-').ok_or_else(|| format!("time is a range, as 18:00-23:59, not `{rest}`"))?;
            Condition::Time { from: from.trim().to_owned(), to: to.trim().to_owned() }
        }
        "frame_rate_under" => Condition::FrameRateUnder { fps: number("a frame rate", rest)? },
        "map" => Condition::Map { words: rest.to_owned() },
        "mode" => Condition::Mode { words: rest.to_owned() },
        "server_is" => {
            let (state, name) = rest.split_once(char::is_whitespace).ok_or_else(|| format!("server_is is a state then a server, as server_is up Alpha, not `{rest}`"))?;
            let state = match state.to_lowercase().as_str() {
                "up" => ServerState::Up,
                "down" => ServerState::Down,
                "full" => ServerState::Full,
                "empty" => ServerState::Empty,
                other => return Err(format!("a server is up, down, full or empty, not `{other}`")),
            };
            Condition::ServerIs { server: server(name, names)?, state }
        }
        "teams_uneven" => Condition::TeamsUneven { gap: number("a gap between the teams", rest)? },
        other => return Err(format!("`{other}` isn't an ONLY IF Huragok has: it's one of {}", CONDITIONS.join(", "))),
    };
    condition.checked()
}

// ---- THEN --------------------------------------------------------------------------------------------------------

fn where_line(to: Where, names: &Names<'_>) -> String {
    match to {
        Where::Here => String::new(),
        Where::Every => " every".to_owned(),
        Where::Others => " others".to_owned(),
        Where::Server(id) => format!(" on {}", server_name(id, names)),
    }
}

fn where_of(text: &str, names: &Names<'_>) -> Result<Where, String> {
    let text = text.trim();
    match text.to_lowercase().as_str() {
        "" | "here" => Ok(Where::Here),
        "every" | "all" => Ok(Where::Every),
        "others" => Ok(Where::Others),
        lower => match lower.strip_prefix("on ") {
            Some(_) => Ok(Where::Server(server(&text[3..], names)?)),
            None => Ok(Where::Server(server(text, names)?)),
        },
    }
}

/// A step as a line: `say every: Welcome!`.
pub fn step_line(step: &Step, names: &Names<'_>) -> String {
    match step {
        Step::Say { to, text } => format!("say{}: {text}", where_line(*to, names)),
        Step::SayInTurn { to, texts } => format!("say_in_turn{}: {}", where_line(*to, names), texts.join(TURN_SEPARATOR)),
        Step::TellPlayer { text } => format!("tell_player: {text}"),
        Step::TellStaff { rank, place, text } => format!("tell_staff {} {}: {text}", rank.word(), place_word(*place)),
        Step::MovePlayer { team } => format!("move_player {team}"),
        Step::Wait { seconds } => format!("wait {seconds}"),
        Step::Post { channel, text } if channel.is_empty() => format!("post: {text}"),
        Step::Post { channel, text } => format!("post {}: {text}", channel_name(channel, names)),
        other => other.kind().to_owned(),
    }
}

/// The steps' kinds, as a line starts.
pub const STEPS: [&str; 9] = ["say", "say_in_turn", "tell_player", "tell_staff", "cancel_vote", "shuffle", "move_player", "wait", "post"];

/// A step read from a line, checked (a `post:` with no channel is kept with none, for the editor to fill).
pub fn step(line: &str, names: &Names<'_>) -> Result<Step, String> {
    let (kind, rest) = split(line);
    // What comes before the line's text, and its text
    let (head, text) = match rest.find(':') {
        Some(at) => (rest[..at].trim(), Some(rest[at + 1..].trim())),
        None => (rest.trim(), None),
    };
    let text_of = || text.map(str::to_owned).ok_or_else(|| format!("`{kind}` says something: write it after a colon, as `{kind}: hello`"));
    let step = match kind.as_str() {
        "say" => {
            let text = text_of()?;
            Step::Say { to: where_of(head, names)?, text }
        }
        "say_in_turn" => {
            let texts = text_of()?.split("||").map(|t| t.trim().to_owned()).collect();
            Step::SayInTurn { to: where_of(head, names)?, texts }
        }
        "tell_player" => Step::TellPlayer { text: text_of()? },
        "tell_staff" => {
            text_of()?;
            let mut words = head.split_whitespace();
            let rank = rank(words.next().unwrap_or("moderator"))?;
            let place = place(&words.collect::<Vec<_>>().join(" "))?;
            Step::TellStaff { rank, place, text: text_of()? }
        }
        "cancel_vote" if rest.is_empty() => Step::CancelVote,
        "shuffle" if rest.is_empty() => Step::Shuffle,
        "cancel_vote" | "shuffle" => return Err(format!("`{kind}` takes nothing after it")),
        "move_player" => Step::MovePlayer { team: head.to_owned() },
        "wait" => Step::Wait { seconds: number("a wait's seconds", head.trim_end_matches('s'))? },
        "post" => {
            let channel = channel(head, names)?;
            let text = text_of()?;
            if channel.is_empty() {
                // Checked as one with a channel would be; the channel is the editor's to fill
                let checked = Step::Post { channel: "1".to_owned(), text }.checked()?;
                let Step::Post { text, .. } = checked else { unreachable!("a post checks into a post") };
                return Ok(Step::Post { channel: String::new(), text });
            }
            Step::Post { channel, text }
        }
        other => return Err(format!("`{other}` isn't a THEN Huragok has: it's one of {}", STEPS.join(", "))),
    };
    step.checked()
}

// ---- limits and servers ------------------------------------------------------------------------------------------

/// The limits and zone as a line: `cooldown 30, per_hour 60, zone local`.
pub fn limits_line(rule: &EventRule) -> String {
    format!("cooldown {}, per_hour {}, zone {}", rule.cooldown, rule.per_hour, rule.zone.as_deref().unwrap_or("local"))
}

/// The limits and zone read from a line (or lines) onto a rule: what isn't named stays.
pub fn limits(text: &str, rule: &mut EventRule) -> Result<(), String> {
    for part in text.split([',', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let (key, value) = split(part);
        match key.as_str() {
            "cooldown" => rule.cooldown = number("a cooldown", value.trim_end_matches('s'))?,
            "per_hour" => rule.per_hour = number("the most an hour", value)?,
            "zone" => rule.zone = (!value.eq_ignore_ascii_case("local") && !value.is_empty()).then(|| value.to_owned()),
            other => return Err(format!("`{other}` isn't a limit: cooldown, per_hour or zone")),
        }
    }
    Ok(())
}

/// Where it runs as a line: `every server`, `Alpha, Bravo`.
pub fn servers_line(scope: &Scope, names: &Names<'_>) -> String {
    match scope {
        Scope::Every => "every server".to_owned(),
        Scope::Some(list) => list.iter().map(|id| server_name(*id, names)).collect::<Vec<_>>().join(", "),
    }
}

/// Where it runs, read from a line.
pub fn servers(text: &str, names: &Names<'_>) -> Result<Scope, String> {
    let text = text.trim();
    if text.is_empty() || ["every server", "every", "all"].iter().any(|w| text.eq_ignore_ascii_case(w)) {
        return Ok(Scope::Every);
    }
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| server(s, names)).collect::<Result<Vec<_>, _>>().map(Scope::Some)
}

/// Conditions, one a line (blank lines and `none` skipped): what's wrong names its line.
pub fn conditions(text: &str, names: &Names<'_>) -> Result<Vec<Condition>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("none")).collect();
    lines.iter().enumerate().map(|(n, line)| condition(line, names).map_err(|why| format!("ONLY IF, line {}: {why}", n + 1))).collect()
}

/// Steps, one a line (blank lines skipped): what's wrong names its line.
pub fn steps(text: &str, names: &Names<'_>) -> Result<Vec<Step>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.iter().enumerate().map(|(n, line)| step(line, names).map_err(|why| format!("THEN, line {}: {why}", n + 1))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<T>(f: impl FnOnce(&Names<'_>) -> T) -> T {
        let servers = vec![(1, "Alpha".to_owned()), (2, "Big Team".to_owned())];
        let channels = vec![("123456789012345678".to_owned(), "staff".to_owned())];
        f(&Names { servers: &servers, channels: &channels })
    }

    #[test]
    fn every_block_written_as_a_line_reads_back_the_same() {
        with(|names| {
            let triggers = [
                Trigger::Join,
                Trigger::Medal { medals: vec![] },
                Trigger::Medal { medals: vec!["Double Kill".into(), "Killjoy".into()] },
                Trigger::KillsReached { kills: 25 },
                Trigger::FrameRateUnder { fps: 30 },
                Trigger::FrameRateBack { fps: 55 },
                Trigger::Vote { subject: None },
                Trigger::Vote { subject: Some("kick".into()) },
                Trigger::Down { seconds: 120 },
                Trigger::PlayersUpTo { players: 8 },
                Trigger::PlayersUnder { players: 3 },
                Trigger::Every { minutes: 30 },
                Trigger::At { clock: "0 20 * * 5".into() },
                Trigger::GameEnd,
            ];
            for t in triggers {
                assert_eq!(trigger(&trigger_line(&t)).unwrap(), t, "{}", trigger_line(&t));
            }
            let conditions = [
                Condition::Players { server: None, at_least: 1, at_most: 128 },
                Condition::Players { server: Some(2), at_least: 0, at_most: 4 },
                Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: true },
                Condition::StaffOn { rank: Rank::Admin, place: Place::Others, on: false },
                Condition::PlayerRank { rank: Rank::Member, or_above: true },
                Condition::PlayerRank { rank: Rank::Player, or_above: false },
                Condition::Kd { kd: 2.5, kills: 10 },
                Condition::Day { days: vec![Day::Saturday, Day::Sunday] },
                Condition::Time { from: "18:00".into(), to: "23:59".into() },
                Condition::FrameRateUnder { fps: 40 },
                Condition::Map { words: "guardian".into() },
                Condition::Mode { words: "team slayer".into() },
                Condition::ServerIs { server: 2, state: ServerState::Full },
                Condition::TeamsUneven { gap: 2 },
            ];
            for c in conditions {
                assert_eq!(condition(&condition_line(&c, names), names).unwrap(), c, "{}", condition_line(&c, names));
            }
            let steps = [
                Step::Say { to: Where::Here, text: "Hi {player}: welcome".into() },
                Step::Say { to: Where::Every, text: "x".into() },
                Step::Say { to: Where::Others, text: "x".into() },
                Step::Say { to: Where::Server(2), text: "x".into() },
                Step::SayInTurn { to: Where::Here, texts: vec!["one".into(), "two".into()] },
                Step::TellPlayer { text: "hello".into() },
                Step::TellStaff { rank: Rank::Moderator, place: Place::Here, text: "look".into() },
                Step::CancelVote,
                Step::Shuffle,
                Step::MovePlayer { team: "blue".into() },
                Step::Wait { seconds: 10 },
                Step::Post { channel: "123456789012345678".into(), text: "{server} is full".into() },
                Step::Post { channel: "999999999999999999".into(), text: "x".into() },
            ];
            for s in steps {
                assert_eq!(step(&step_line(&s, names), names).unwrap(), s, "{}", step_line(&s, names));
            }
        });
    }

    #[test]
    fn lines_are_read_kindly_and_whats_wrong_is_said() {
        with(|names| {
            assert_eq!(trigger(" First-Kill ").unwrap(), Trigger::FirstKill);
            assert!(trigger("weapon sniper").unwrap_err().contains("isn't a WHEN Huragok has"));
            assert!(trigger("every 0").unwrap_err().contains("minutes goes from 1"));
            assert!(trigger("join now").unwrap_err().contains("takes nothing after it"));
            assert_eq!(condition("players 2-10 on big team", names).unwrap(), Condition::Players { server: Some(2), at_least: 2, at_most: 10 });
            assert!(condition("players 2-10 on Zulu", names).unwrap_err().contains("no server called `Zulu`"));
            assert_eq!(condition("players 2-10 ON alpha", names).unwrap(), Condition::Players { server: Some(1), at_least: 2, at_most: 10 });
            assert_eq!(condition("day Saturday, Sunday", names).unwrap(), Condition::Day { days: vec![Day::Saturday, Day::Sunday] });
            assert_eq!(condition("staff_on admin", names).unwrap(), Condition::StaffOn { rank: Rank::Admin, place: Place::Any, on: true });
            assert_eq!(condition("Teams-Uneven 3", names).unwrap(), Condition::TeamsUneven { gap: 3 });
            assert!(condition("teams_uneven", names).unwrap_err().contains("a gap between the teams is a whole number"));
            assert!(condition("teams_uneven 0", names).unwrap_err().contains("goes from 1 to 127"));
            assert_eq!(step("post #STAFF: hi", names).unwrap(), Step::Post { channel: "123456789012345678".into(), text: "hi".into() });
            assert_eq!(step("post: {server} filled up", names).unwrap(), Step::Post { channel: String::new(), text: "{server} filled up".into() }, "the channel's the editor's to pick");
            assert!(step("post #general: hi", names).unwrap_err().contains("can't post in a channel called #general"));
            assert!(step("say hi", names).unwrap_err().contains("after a colon"));
            assert!(step("say: {nope}", names).unwrap_err().contains("{nope} isn't a placeholder"));
            assert_eq!(step("say on Alpha: time: {time}", names).unwrap(), Step::Say { to: Where::Server(1), text: "time: {time}".into() }, "the text may hold a colon");
            assert_eq!(step("wait 30s", names).unwrap(), Step::Wait { seconds: 30 });
            assert!(steps("say: a\n\nkick: b", names).unwrap_err().starts_with("THEN, line 2: `kick` isn't a THEN"));
            assert_eq!(conditions("none", names).unwrap(), Vec::new());
            assert_eq!(servers("alpha, Big Team", names).unwrap(), Scope::Some(vec![1, 2]));
            assert_eq!(servers("every server", names).unwrap(), Scope::Every);
            let mut rule = EventRule::new("x", Trigger::Join, vec![Step::Shuffle]);
            limits("cooldown 30s, per_hour 5, zone Europe/London", &mut rule).unwrap();
            assert_eq!((rule.cooldown, rule.per_hour, rule.zone.as_deref()), (30, 5, Some("Europe/London")));
            assert_eq!(limits_line(&rule), "cooldown 30, per_hour 5, zone Europe/London");
            limits("zone local", &mut rule).unwrap();
            assert_eq!(rule.zone, None);
            assert!(limits("speed 3", &mut rule).is_err());
        });
    }

    #[test]
    fn a_players_line_is_read_without_panicking_whatever_its_letters() {
        // "İ" is 2 bytes and lower-cases to "i̇", 3 bytes; the Kelvin sign is 3 and lower-cases to "k", 1: a " on "
        // found in the full lower case sits a byte off from the line's own, and slicing there split a letter
        let servers = vec![(1, "Ärger".to_owned()), (2, "Kelvin".to_owned())];
        let channels: Vec<(String, String)> = Vec::new();
        let names = Names { servers: &servers, channels: &channels };
        assert!(condition("players İ1-16 on Ärger", &names).unwrap_err().contains("at least"), "a range that isn't one is refused in words");
        assert!(condition("players \u{212a}1-16 on Kelvin", &names).is_err());
        assert_eq!(condition("players 1-16 on Ärger", &names).unwrap(), Condition::Players { server: Some(1), at_least: 1, at_most: 16 });
    }
}
