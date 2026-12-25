//! An event rule's blocks: its trigger (WHEN), its conditions (ONLY IF) and its steps (THEN), as data. Each is kept as
//! JSON with its `kind` and fields (`{"kind": "every", "minutes": 30}`); each checks its own fields and comes back
//! tidied (lists sorted and without repeats, words in lower case). The catalogue and why it's this one:
//! `design/rules-engine.md`.

use serde::{Deserialize, Serialize};

use super::clock::{self, Clock};
use super::words;
use crate::rank::Rank;

/// The teams `team` takes (0.10.12).
pub const TEAMS: [&str; 8] = ["red", "blue", "green", "orange", "purple", "gold", "brown", "pink"];
/// The most messages a `say_in_turn` takes turns with.
pub const TURNS_MOST: usize = 20;

/// What starts a rule (WHEN).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// A player earns a medal: one of these (the game's names), or any (none listed).
    Medal {
        /// The medals, as the game shows them; none: any.
        #[serde(default)]
        medals: Vec<String>,
    },
    /// The first kill of a game seen from its start.
    FirstKill,
    /// A player's kills this game reach exactly this many.
    KillsReached {
        /// 1-500.
        kills: u32,
    },
    /// A player kills a teammate.
    Betrayal,
    /// The frame rate falls under this.
    FrameRateUnder {
        /// 5-59.
        fps: u32,
    },
    /// The frame rate is back to this or more.
    FrameRateBack {
        /// 5-60.
        fps: u32,
    },
    /// A player joins.
    Join,
    /// A player leaves.
    Leave,
    /// A vote is called: of this subject (its first word, as 0.10.12 says it: `kick`), or any.
    Vote {
        /// The subject's first word; none: any.
        #[serde(default)]
        subject: Option<String>,
    },
    /// A game starts.
    GameStart,
    /// A game ends, seen playing.
    GameEnd,
    /// A playlist server's ballot opens.
    Ballot,
    /// The server has been down this long (not stopped or restarted on purpose).
    Down {
        /// 15-3600.
        seconds: u32,
    },
    /// It's back after an outage a `down` rule said.
    Back,
    /// The count reaches the slots.
    Full,
    /// The count drops to 0.
    Empty,
    /// The count goes from under this to this or more.
    PlayersUpTo {
        /// 1-128.
        players: u32,
    },
    /// The count goes from this or more to under it.
    PlayersUnder {
        /// 1-128.
        players: u32,
    },
    /// Every so many minutes, each server's clock from when it was first seen up.
    Every {
        /// 1-10080.
        minutes: u32,
    },
    /// Each minute that matches five clock fields, in the rule's zone.
    At {
        /// Minute, hour, day of the month, month, day of the week.
        clock: String,
    },
}

/// Where staff are looked for, or who's told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Every server.
    #[default]
    Any,
    /// The server the rule fired on.
    Here,
    /// Every server but that one.
    Others,
}

/// A server's state, for `server_is`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    /// Its console is signed in.
    Up,
    /// It isn't.
    Down,
    /// Up, with as many on as it has slots.
    Full,
    /// Up, with nobody on.
    Empty,
}

/// A day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Day {
    /// Monday.
    #[serde(rename = "mon")]
    Monday,
    /// Tuesday.
    #[serde(rename = "tue")]
    Tuesday,
    /// Wednesday.
    #[serde(rename = "wed")]
    Wednesday,
    /// Thursday.
    #[serde(rename = "thu")]
    Thursday,
    /// Friday.
    #[serde(rename = "fri")]
    Friday,
    /// Saturday.
    #[serde(rename = "sat")]
    Saturday,
    /// Sunday.
    #[serde(rename = "sun")]
    Sunday,
}

/// What must hold for a rule to go on (ONLY IF): all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    /// A server's count is in a range: this server's, or the one named.
    Players {
        /// The server named; none: the one the rule fired on.
        #[serde(default)]
        server: Option<i64>,
        /// 0-128.
        at_least: u32,
        /// 0-128, at least `at_least`.
        at_most: u32,
    },
    /// Someone of this rank or above is on (or, `on` false, nobody is) somewhere.
    StaffOn {
        /// The lowest rank that counts.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// Where.
        #[serde(default)]
        place: Place,
        /// On (true) or nobody on (false).
        on: bool,
    },
    /// The trigger's player has this rank (or above, with `or_above`).
    PlayerRank {
        /// The rank.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// This rank or any above it.
        or_above: bool,
    },
    /// The trigger's player's kills for each death this game, and kills.
    Kd {
        /// 0-100, to two decimal places.
        kd: f64,
        /// 0-500.
        kills: u32,
    },
    /// Today is one of these.
    Day {
        /// The days, Monday first.
        days: Vec<Day>,
    },
    /// Now is from one time to another (both included, wrapping past midnight).
    Time {
        /// HH:MM.
        from: String,
        /// HH:MM.
        to: String,
    },
    /// The server's frame rate is under this.
    FrameRateUnder {
        /// 5-60.
        fps: u32,
    },
    /// The map's name has these words in it.
    Map {
        /// Matched in any case.
        words: String,
    },
    /// The mode's name has these words in it.
    Mode {
        /// Matched in any case.
        words: String,
    },
    /// A server is in a state now.
    ServerIs {
        /// The server.
        server: i64,
        /// The state.
        state: ServerState,
    },
    /// This server's teams are uneven: the biggest team has at least `gap` players more than the smallest team with
    /// anyone on, as its last `players` read gives them (decided 4 December 2026). Never holds in a free-for-all,
    /// with fewer than two teams with players, or while anyone's team isn't known. A rule reading it starts off.
    TeamsUneven {
        /// [`GAP_LEAST`]-[`GAP_MOST`].
        gap: u32,
    },
}

/// The smallest gap between teams `teams_uneven` takes.
pub const GAP_LEAST: u32 = 1;
/// The biggest: 128 players, at least one on the smallest team.
pub const GAP_MOST: u32 = 127;

// A condition's one number with a fraction (`kd`) is always finite: checked on every save and load, and JSON has no
// NaN to read. So a condition is equal to itself, as `Eq` says.
impl Eq for Condition {}

/// Where a line is said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Where {
    /// The server the rule fired on.
    #[default]
    Here,
    /// Every server that's up.
    Every,
    /// Every server that's up but that one.
    Others,
    /// This one.
    Server(i64),
}

impl Serialize for Where {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Where::Here => serializer.serialize_str("here"),
            Where::Every => serializer.serialize_str("every"),
            Where::Others => serializer.serialize_str("others"),
            Where::Server(id) => serializer.serialize_i64(*id),
        }
    }
}

impl<'de> Deserialize<'de> for Where {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Where, D::Error> {
        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(word) => match word.as_str() {
                "here" => Ok(Where::Here),
                "every" => Ok(Where::Every),
                "others" => Ok(Where::Others),
                other => Err(serde::de::Error::custom(format!("`{other}` isn't where a line is said"))),
            },
            serde_json::Value::Number(n) => n.as_i64().map(Where::Server).ok_or_else(|| serde::de::Error::custom("a server is a whole number")),
            _ => Err(serde::de::Error::custom("where a line is said: here, every, others, or a server's number")),
        }
    }
}

/// What a rule does (THEN), in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// A line everyone reads, on the servers it names.
    Say {
        /// Where.
        #[serde(default)]
        to: Where,
        /// What.
        text: String,
    },
    /// The next of these each time, in turn on each server (interval messages folded in).
    SayInTurn {
        /// Where.
        #[serde(default)]
        to: Where,
        /// The messages, 1 to [`TURNS_MOST`].
        texts: Vec<String>,
    },
    /// A private line for the trigger's player.
    TellPlayer {
        /// What.
        text: String,
    },
    /// A private line for each one on of this rank or above, wherever it names.
    TellStaff {
        /// The lowest rank told.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// Where.
        #[serde(default)]
        place: Place,
        /// What.
        text: String,
    },
    /// The vote under way, cancelled.
    CancelVote,
    /// The teams shuffled (a lobby or a round).
    Shuffle,
    /// The trigger's player moved to a team.
    MovePlayer {
        /// One of [`TEAMS`].
        team: String,
    },
    /// The next step goes this much later.
    Wait {
        /// 1-300.
        seconds: u32,
    },
    /// A post in a Discord channel, through the bot.
    Post {
        /// The channel's id.
        channel: String,
        /// What.
        text: String,
    },
}

/// A range check, in words.
fn within(what: &str, value: u32, low: u32, high: u32) -> Result<(), String> {
    if value < low || value > high {
        return Err(format!("{what} goes from {low} to {high}, not {value}"));
    }
    Ok(())
}

/// The trigger's kinds that are moments (a cooldown of 0 and 120 an hour by default); the rest are states (30 s, 60).
fn moment(trigger: &Trigger) -> bool {
    matches!(
        trigger,
        Trigger::Medal { .. }
            | Trigger::FirstKill
            | Trigger::KillsReached { .. }
            | Trigger::Join
            | Trigger::Leave
            | Trigger::Vote { .. }
            | Trigger::GameStart
            | Trigger::GameEnd
            | Trigger::Ballot
            | Trigger::Every { .. }
            | Trigger::At { .. }
    )
}

impl Trigger {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
            Trigger::Medal { .. } => "medal",
            Trigger::FirstKill => "first_kill",
            Trigger::KillsReached { .. } => "kills_reached",
            Trigger::Betrayal => "betrayal",
            Trigger::FrameRateUnder { .. } => "frame_rate_under",
            Trigger::FrameRateBack { .. } => "frame_rate_back",
            Trigger::Join => "join",
            Trigger::Leave => "leave",
            Trigger::Vote { .. } => "vote",
            Trigger::GameStart => "game_start",
            Trigger::GameEnd => "game_end",
            Trigger::Ballot => "ballot",
            Trigger::Down { .. } => "down",
            Trigger::Back => "back",
            Trigger::Full => "full",
            Trigger::Empty => "empty",
            Trigger::PlayersUpTo { .. } => "players_up_to",
            Trigger::PlayersUnder { .. } => "players_under",
            Trigger::Every { .. } => "every",
            Trigger::At { .. } => "at",
        }
    }

    /// The cooldown and the most an hour a rule with this trigger has unless it says.
    pub fn default_limits(&self) -> (u32, u32) {
        if moment(self) { (0, 120) } else { (30, 60) }
    }

    /// Whether it carries a player (`{player}`, the player conditions and steps).
    pub fn has_player(&self) -> bool {
        matches!(
            self,
            Trigger::Medal { .. } | Trigger::FirstKill | Trigger::KillsReached { .. } | Trigger::Betrayal | Trigger::Join | Trigger::Leave | Trigger::Vote { .. }
        )
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Trigger, String> {
        Ok(match self {
            Trigger::Medal { medals } => {
                let known = stats::medals::names();
                let mut tidy: Vec<String> = Vec::new();
                for medal in medals {
                    let Some(name) = known.iter().find(|name| name.eq_ignore_ascii_case(medal.trim())) else {
                        return Err(format!("`{}` isn't a medal Huragok says (it says {})", medal.trim(), known.join(", ")));
                    };
                    if !tidy.iter().any(|t| t == name) {
                        tidy.push((*name).to_owned());
                    }
                }
                tidy.sort_by_key(|name| known.iter().position(|k| k == name));
                Trigger::Medal { medals: tidy }
            }
            Trigger::KillsReached { kills } => {
                within("kills", kills, 1, 500)?;
                Trigger::KillsReached { kills }
            }
            Trigger::FrameRateUnder { fps } => {
                within("a frame rate to fall under", fps, 5, 59)?;
                Trigger::FrameRateUnder { fps }
            }
            Trigger::FrameRateBack { fps } => {
                within("a frame rate to be back at", fps, 5, 60)?;
                Trigger::FrameRateBack { fps }
            }
            Trigger::Vote { subject } => {
                let subject = subject.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty() && s != "any");
                if let Some(word) = &subject
                    && (word.len() > 24 || !word.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
                {
                    return Err(format!("a vote's subject is one word of letters (as `kick`), not `{word}`"));
                }
                Trigger::Vote { subject }
            }
            Trigger::Down { seconds } => {
                within("seconds down", seconds, 15, 3600)?;
                Trigger::Down { seconds }
            }
            Trigger::PlayersUpTo { players } => {
                within("players", players, 1, 128)?;
                Trigger::PlayersUpTo { players }
            }
            Trigger::PlayersUnder { players } => {
                within("players", players, 1, 128)?;
                Trigger::PlayersUnder { players }
            }
            Trigger::Every { minutes } => {
                within("minutes", minutes, 1, 10080)?;
                Trigger::Every { minutes }
            }
            Trigger::At { clock } => {
                Clock::parse(&clock)?;
                Trigger::At { clock: clock::tidy(&clock) }
            }
            other => other,
        })
    }
}

/// HH:MM, as minutes into the day.
pub fn minutes_of(text: &str) -> Result<u32, String> {
    let wrong = || format!("a time is HH:MM, from 00:00 to 23:59, not `{text}`");
    let (h, m) = text.trim().split_once(':').ok_or_else(wrong)?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| wrong())?, m.parse().map_err(|_| wrong())?);
    if h > 23 || m > 59 || text.trim().len() > 5 {
        return Err(wrong());
    }
    Ok(h * 60 + m)
}

impl Condition {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
            Condition::Players { .. } => "players",
            Condition::StaffOn { .. } => "staff_on",
            Condition::PlayerRank { .. } => "player_rank",
            Condition::Kd { .. } => "kd",
            Condition::Day { .. } => "day",
            Condition::Time { .. } => "time",
            Condition::FrameRateUnder { .. } => "frame_rate_under",
            Condition::Map { .. } => "map",
            Condition::Mode { .. } => "mode",
            Condition::ServerIs { .. } => "server_is",
            Condition::TeamsUneven { .. } => "teams_uneven",
        }
    }

    /// The servers it names.
    pub fn servers(&self) -> Vec<i64> {
        match self {
            Condition::Players { server: Some(id), .. } | Condition::ServerIs { server: id, .. } => vec![*id],
            _ => Vec::new(),
        }
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Condition, String> {
        Ok(match self {
            Condition::Players { server, at_least, at_most } => {
                within("at least", at_least, 0, 128)?;
                within("at most", at_most, 0, 128)?;
                if at_least > at_most {
                    return Err(format!("at least {at_least} and at most {at_most} players can't both hold"));
                }
                Condition::Players { server, at_least, at_most }
            }
            Condition::Kd { kd, kills } => {
                if !kd.is_finite() || !(0.0..=100.0).contains(&kd) {
                    return Err(format!("kills for each death goes from 0 to 100, not {kd}"));
                }
                within("kills", kills, 0, 500)?;
                Condition::Kd { kd: (kd * 100.0).round() / 100.0, kills }
            }
            Condition::Day { mut days } => {
                days.sort();
                days.dedup();
                if days.is_empty() {
                    return Err("name a day at least".to_owned());
                }
                Condition::Day { days }
            }
            Condition::Time { from, to } => {
                let (a, b) = (minutes_of(&from)?, minutes_of(&to)?);
                Condition::Time { from: format!("{:02}:{:02}", a / 60, a % 60), to: format!("{:02}:{:02}", b / 60, b % 60) }
            }
            Condition::FrameRateUnder { fps } => {
                within("a frame rate", fps, 5, 60)?;
                Condition::FrameRateUnder { fps }
            }
            Condition::Map { words } | Condition::Mode { words } if words.chars().count() > 40 || words.chars().any(words::hidden) => {
                return Err("a map's or mode's words are one line of 40 characters at most".to_owned());
            }
            Condition::Map { words } => Condition::Map { words: words.trim().to_owned() },
            Condition::Mode { words } => Condition::Mode { words: words.trim().to_owned() },
            Condition::TeamsUneven { gap } => {
                within("a gap between the teams", gap, GAP_LEAST, GAP_MOST)?;
                Condition::TeamsUneven { gap }
            }
            other => other,
        })
    }
}

impl Step {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
            Step::Say { .. } => "say",
            Step::SayInTurn { .. } => "say_in_turn",
            Step::TellPlayer { .. } => "tell_player",
            Step::TellStaff { .. } => "tell_staff",
            Step::CancelVote => "cancel_vote",
            Step::Shuffle => "shuffle",
            Step::MovePlayer { .. } => "move_player",
            Step::Wait { .. } => "wait",
            Step::Post { .. } => "post",
        }
    }

    /// Whether it needs the trigger's player.
    pub fn needs_player(&self) -> bool {
        matches!(self, Step::TellPlayer { .. } | Step::MovePlayer { .. })
    }

    /// The servers it names.
    pub fn servers(&self) -> Vec<i64> {
        match self {
            Step::Say { to: Where::Server(id), .. } | Step::SayInTurn { to: Where::Server(id), .. } => vec![*id],
            _ => Vec::new(),
        }
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Step, String> {
        Ok(match self {
            Step::Say { to, text } => Step::Say { to, text: words::message(&text)? },
            Step::SayInTurn { to, texts } => {
                if texts.is_empty() || texts.len() > TURNS_MOST {
                    return Err(format!("taking turns needs 1 to {TURNS_MOST} messages, not {}", texts.len()));
                }
                Step::SayInTurn { to, texts: texts.iter().map(|t| words::message(t)).collect::<Result<_, _>>()? }
            }
            Step::TellPlayer { text } => Step::TellPlayer { text: words::message(&text)? },
            Step::TellStaff { rank, place, text } => Step::TellStaff { rank, place, text: words::message(&text)? },
            Step::MovePlayer { team } => {
                let team = team.trim().to_lowercase();
                if !TEAMS.contains(&team.as_str()) {
                    return Err(format!("a team is one of {}, not `{team}`", TEAMS.join(", ")));
                }
                Step::MovePlayer { team }
            }
            Step::Wait { seconds } => {
                within("a wait's seconds", seconds, 1, 300)?;
                Step::Wait { seconds }
            }
            Step::Post { channel, text } => {
                let channel = channel.trim().to_owned();
                // Picked from the channels the bot can post in (stage 6), so its id: a number Discord gave it
                if channel.is_empty() {
                    return Err("a post needs its Discord channel: pick one the bot can post in".to_owned());
                }
                if channel.len() > 20 || !channel.chars().all(|c| c.is_ascii_digit()) {
                    return Err(format!("a Discord channel is picked from those the bot can post in (its id, up to 20 digits), not `{channel}`"));
                }
                Step::Post { channel, text: words::message(&text)? }
            }
            other => other,
        })
    }
}

/// A rank kept as its word (`moderator`).
mod rank_word {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::rank::Rank;

    pub fn serialize<S: Serializer>(rank: &Rank, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(rank.word())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rank, D::Error> {
        let word = String::deserialize(deserializer)?;
        Rank::parse(&word).ok_or_else(|| serde::de::Error::custom(format!("`{word}` isn't a rank")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_block_is_kept_as_its_kind_and_fields() {
        let trigger: Trigger = serde_json::from_value(json!({"kind": "every", "minutes": 30})).unwrap();
        assert_eq!(trigger, Trigger::Every { minutes: 30 });
        assert_eq!(serde_json::to_value(Trigger::Join).unwrap(), json!({"kind": "join"}));
        let condition: Condition = serde_json::from_value(json!({"kind": "staff_on", "rank": "moderator", "on": false})).unwrap();
        assert_eq!(condition, Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: false });
        let step: Step = serde_json::from_value(json!({"kind": "say", "to": 3, "text": "hi"})).unwrap();
        assert_eq!(step, Step::Say { to: Where::Server(3), text: "hi".into() });
        assert_eq!(serde_json::to_value(Step::Say { to: Where::Every, text: "x".into() }).unwrap(), json!({"kind": "say", "to": "every", "text": "x"}));
        let days: Condition = serde_json::from_value(json!({"kind": "day", "days": ["sun", "fri", "fri"]})).unwrap();
        assert_eq!(days.checked().unwrap(), Condition::Day { days: vec![Day::Friday, Day::Sunday] });
        assert!(serde_json::from_value::<Trigger>(json!({"kind": "weapon_kill"})).is_err(), "not one Huragok has");
        assert!(serde_json::from_value::<Step>(json!({"kind": "say", "to": "nowhere", "text": "x"})).is_err());
        assert!(serde_json::from_value::<Condition>(json!({"kind": "player_rank", "rank": "general", "or_above": true})).is_err());
    }

    #[test]
    fn fields_out_of_range_are_refused_with_what_they_are() {
        assert!(Trigger::Every { minutes: 0 }.checked().unwrap_err().contains("minutes goes from 1 to 10080"));
        assert!(Trigger::Down { seconds: 5 }.checked().is_err());
        assert!(Trigger::FrameRateUnder { fps: 60 }.checked().is_err() && Trigger::FrameRateBack { fps: 60 }.checked().is_ok());
        assert!(Trigger::At { clock: "0 20 * *".into() }.checked().unwrap_err().contains("five fields"));
        assert_eq!(Trigger::At { clock: " 0  20 * * 5".into() }.checked().unwrap(), Trigger::At { clock: "0 20 * * 5".into() });
        assert!(Condition::Players { server: None, at_least: 9, at_most: 4 }.checked().unwrap_err().contains("can't both hold"));
        assert_eq!(Condition::Kd { kd: 2.456, kills: 5 }.checked().unwrap(), Condition::Kd { kd: 2.46, kills: 5 });
        assert!(Condition::Time { from: "24:00".into(), to: "01:00".into() }.checked().is_err());
        assert_eq!(Condition::Time { from: "9:05".into(), to: "23:59".into() }.checked().unwrap(), Condition::Time { from: "09:05".into(), to: "23:59".into() });
        assert!(Condition::TeamsUneven { gap: 0 }.checked().unwrap_err().contains("a gap between the teams goes from 1 to 127"));
        assert!(Condition::TeamsUneven { gap: 128 }.checked().is_err() && Condition::TeamsUneven { gap: 2 }.checked().is_ok());
        let uneven: Condition = serde_json::from_value(json!({"kind": "teams_uneven", "gap": 3})).unwrap();
        assert_eq!((uneven.kind(), uneven), ("teams_uneven", Condition::TeamsUneven { gap: 3 }));
        assert!(Step::Wait { seconds: 301 }.checked().is_err());
        assert!(Step::MovePlayer { team: "Teal".into() }.checked().is_err());
        assert_eq!(Step::MovePlayer { team: " Blue".into() }.checked().unwrap(), Step::MovePlayer { team: "blue".into() });
        assert!(Step::Post { channel: "general".into(), text: "x".into() }.checked().unwrap_err().contains("its id, up to 20 digits"));
        assert!(Step::Post { channel: String::new(), text: "x".into() }.checked().unwrap_err().contains("needs its Discord channel"));
        assert!(Step::SayInTurn { to: Where::Here, texts: vec![] }.checked().is_err());
        assert!(Step::Say { to: Where::Here, text: "{nope}".into() }.checked().is_err());
    }

    #[test]
    fn medals_are_the_games_names_in_any_case_and_order() {
        let medals = Trigger::Medal { medals: vec!["killjoy".into(), "Double Kill".into(), "double kill".into()] }.checked().unwrap();
        assert_eq!(medals, Trigger::Medal { medals: vec!["Double Kill".into(), "Killjoy".into()] });
        assert!(Trigger::Medal { medals: vec!["Betrayal".into()] }.checked().unwrap_err().contains("isn't a medal"));
        assert_eq!(Trigger::Vote { subject: Some(" Kick ".into()) }.checked().unwrap(), Trigger::Vote { subject: Some("kick".into()) });
        assert_eq!(Trigger::Vote { subject: Some("any".into()) }.checked().unwrap(), Trigger::Vote { subject: None });
    }

    #[test]
    fn moments_and_states_have_their_own_limits() {
        assert_eq!(Trigger::Join.default_limits(), (0, 120));
        assert_eq!(Trigger::Every { minutes: 5 }.default_limits(), (0, 120));
        assert_eq!(Trigger::Betrayal.default_limits(), (30, 60));
        assert_eq!(Trigger::Down { seconds: 60 }.default_limits(), (30, 60));
        assert!(Trigger::Vote { subject: None }.has_player() && !Trigger::Full.has_player());
    }
}
