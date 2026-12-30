//! Event rules (E9, D36): WHEN something happens on a server, ONLY IF every condition holds, THEN do a few steps in
//! order. Kept in the database (`event_rules`, schema 10), run by the service through Vergil. Behaviour from ONI
//! RCON's spec, `design/oni-rcon/07`, never its code; the names, words and shapes are Huragok's own
//! (`design/rules-engine.md`, which also says the stages).
//!
//! - The model (stage 1): a rule as data ([`EventRule`]), its blocks ([`Trigger`], [`Condition`], [`Step`]), and
//!   everything a rule is refused for ([`EventRule::checked`]). A rule that's refused as the rules are read is left
//!   out, the others stay in force (as word rules are).
//! - The triggers (stage 2): each server's facts and the moments they make ([`Watch`], [`Moment`],
//!   [`Trigger::answers`]), the clock-kept triggers ([`Timers`]), a firing ([`Firing`]) and the limits
//!   ([`timers::held`]).
//! - The conditions (stage 3): each judged at firing time against the servers now ([`World`], [`Condition::holds`],
//!   [`first_failing`]), before the limits.
//! - The steps (stage 4): a firing planned ([`plan::plan`]: the placeholders filled in by [`plan::fill`], whom it
//!   reaches fixed as it fires, each `say_in_turn`'s next message) and the chat limit ([`plan::ChatLimit`]). Carrying
//!   the plan out is Vergil's (`engine::event_rules`): the console's commands through its outbox, a post through
//!   the bot's.
//!
//! - The editors (stage 6): a rule read back in words ([`read`]), written and read as lines the terminal and
//!   Discord edit ([`lines`]), and the templates a rule starts from ([`templates`], in Huragok's own words). The
//!   requests every editor sends are Vergil's ([`crate::engine::RuleEdit`]).
//!
//! Everything here is pure: the clocks and the zone are passed in.

use serde::{Deserialize, Serialize};

mod blocks;
pub mod checked;
pub mod clock;
pub mod conditions;
pub mod lines;
pub mod parts;
pub mod plan;
pub mod play;
pub mod read;
pub mod store;
pub mod templates;
pub mod timers;
pub mod watch;
pub mod words;

pub use blocks::{
    ANY_OF_MOST, CHANNELS, Condition, Day, GAP_LEAST, GAP_MOST, LONGEST, PHASES, Place, ServerState, Step, TEAMS, TURNS_MOST, Trigger, Where, day_of_year,
    minutes_of,
};
pub use parts::{Change, Counter, CounterOf, Reset, Silence, Someone, Span, Voice, Whom};
pub use play::{Game, VoteEnd};
pub use conditions::{OnNow, PlayerNow, ServerNow, Tally, World, first_failing};
pub use plan::{ChatLimit, Planned, Turns, fill, plan};
pub use read::Names;
pub use timers::{Firing, Seen, Timers};
pub use watch::{Heard, Moment, Watch, Who};

/// The medals a medal trigger may name, as the game shows them (the editors offer them).
pub fn medals() -> Vec<&'static str> {
    stats::medals::names()
}

/// The most rules (the editors refuse a new one past it, and so does the database's writer).
pub const RULES_MOST: usize = 128;
/// The most conditions a rule has.
pub const CONDITIONS_MOST: usize = 8;
/// The most steps a rule has (and the fewest is one).
pub const STEPS_MOST: usize = 8;
/// The most servers a rule names.
pub const SERVERS_MOST: usize = 64;
/// The longest cooldown, seconds.
pub const COOLDOWN_MOST: u32 = 86_400;
/// The most firings an hour a rule can be given, on each server (0: no most, the host's to say: a rule's own limits are
/// its maker's, `design/event-rules-next.md`).
pub const PER_HOUR_MOST: u32 = 600;

/// The servers a rule runs on: kept as `"every"`, or the list of their ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every server.
    #[default]
    Every,
    /// These (an empty list, left by the servers' removal, is nowhere: never every server).
    Some(Vec<i64>),
}

impl Serialize for Scope {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Scope::Every => serializer.serialize_str("every"),
            Scope::Some(list) => list.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Scope {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Scope, D::Error> {
        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(word) if word == "every" => Ok(Scope::Every),
            serde_json::Value::Null => Ok(Scope::Every),
            serde_json::Value::Array(items) => items
                .into_iter()
                .map(|item| item.as_i64().ok_or_else(|| serde::de::Error::custom("a rule's servers are their numbers")))
                .collect::<Result<Vec<i64>, D::Error>>()
                .map(Scope::Some),
            _ => Err(serde::de::Error::custom("a rule's servers: \"every\", or a list of their numbers")),
        }
    }
}

impl Scope {
    /// Whether it takes a server in.
    pub fn takes(&self, server: i64) -> bool {
        match self {
            Scope::Every => true,
            Scope::Some(list) => list.contains(&server),
        }
    }
}

/// One rule. As JSON (an editor's request, `huragok event-rules show --json`, a file to add), its parts by name; a
/// file may leave out `id` (a new one), `on` (on), `servers` (every server), `only_if` (none), `zone` (this machine's)
/// and the limits (its trigger's own).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RuleFile")]
pub struct EventRule {
    /// Its row's id (0: not kept yet).
    pub id: i64,
    /// Its name.
    pub name: String,
    /// It fires (a rule off is kept, and never fires).
    pub on: bool,
    /// Where it runs.
    pub servers: Scope,
    /// WHEN.
    pub when: Trigger,
    /// ONLY IF: all of them.
    pub only_if: Vec<Condition>,
    /// THEN, in order.
    pub then: Vec<Step>,
    /// OTHERWISE, in order: the steps when its trigger fires and its conditions don't hold (0 to 8). Its limits count
    /// them as THEN's.
    pub otherwise: Vec<Step>,
    /// Seconds before it fires again for the same server and player (the server, for a trigger with none).
    pub cooldown: u32,
    /// The most it fires in any hour, on each server (0: no most).
    pub per_hour: u32,
    /// Its time zone by name; none: this machine's local time (P22).
    pub zone: Option<String>,
    /// For a rule that changes a live setting ([`Step::live`]): whether the setting's value from before the rule changed
    /// it goes back after the server's next start or restart (on, as it starts), or the rule's change is kept through
    /// restarts (off: a server that saves its state with `restore_state` keeps it, R13-R14). The host, 29 December 2026:
    /// "setting on for resetting on restart, off for keeping it through restarts".
    pub reset_at_restart: bool,
}

/// A rule as JSON gives it: what's left out takes its default.
#[derive(Deserialize)]
struct RuleFile {
    #[serde(default)]
    id: i64,
    name: String,
    #[serde(default = "on_by_default")]
    on: bool,
    #[serde(default)]
    servers: Scope,
    when: Trigger,
    #[serde(default)]
    only_if: Vec<Condition>,
    then: Vec<Step>,
    #[serde(default)]
    otherwise: Vec<Step>,
    #[serde(default)]
    cooldown: Option<u32>,
    #[serde(default)]
    per_hour: Option<u32>,
    #[serde(default)]
    zone: Option<String>,
    #[serde(default = "on_by_default")]
    reset_at_restart: bool,
}

fn on_by_default() -> bool {
    true
}

impl From<RuleFile> for EventRule {
    fn from(file: RuleFile) -> EventRule {
        let (cooldown, per_hour) = file.when.default_limits();
        EventRule {
            id: file.id,
            name: file.name,
            on: file.on,
            servers: file.servers,
            when: file.when,
            only_if: file.only_if,
            then: file.then,
            otherwise: file.otherwise,
            cooldown: file.cooldown.unwrap_or(cooldown),
            per_hour: file.per_hour.unwrap_or(per_hour),
            zone: file.zone,
            reset_at_restart: file.reset_at_restart,
        }
    }
}

impl EventRule {
    /// A rule on every server, on, with the trigger's own limits.
    pub fn new(name: &str, when: Trigger, then: Vec<Step>) -> EventRule {
        let (cooldown, per_hour) = when.default_limits();
        EventRule {
            id: 0,
            name: name.to_owned(),
            on: true,
            servers: Scope::Every,
            when,
            only_if: Vec::new(),
            then,
            otherwise: Vec::new(),
            cooldown,
            per_hour,
            zone: None,
            reset_at_restart: true,
        }
    }

    /// The rule checked and tidied, or what's wrong in words (naming the part).
    pub fn checked(self) -> Result<EventRule, String> {
        let name = words::name(&self.name)?;
        let servers = match self.servers {
            Scope::Every => Scope::Every,
            Scope::Some(mut list) => {
                list.sort_unstable();
                list.dedup();
                if list.len() > SERVERS_MOST {
                    return Err(format!("a rule names {SERVERS_MOST} servers at most"));
                }
                Scope::Some(list)
            }
        };
        let when = self.when.checked().map_err(|why| format!("WHEN: {why}"))?;
        if self.only_if.len() > CONDITIONS_MOST {
            return Err(format!("a rule has {CONDITIONS_MOST} conditions at most"));
        }
        if self.then.is_empty() || self.then.len() > STEPS_MOST {
            return Err(format!("a rule has 1 to {STEPS_MOST} steps"));
        }
        let only_if = self
            .only_if
            .into_iter()
            .enumerate()
            .map(|(n, c)| c.checked().map_err(|why| format!("ONLY IF, condition {}: {why}", n + 1)))
            .collect::<Result<Vec<_>, _>>()?;
        let then = self.then.into_iter().enumerate().map(|(n, s)| s.checked().map_err(|why| format!("THEN, step {}: {why}", n + 1))).collect::<Result<Vec<_>, _>>()?;
        if self.otherwise.len() > STEPS_MOST {
            return Err(format!("a rule has {STEPS_MOST} OTHERWISE steps at most"));
        }
        let otherwise =
            self.otherwise.into_iter().enumerate().map(|(n, s)| s.checked().map_err(|why| format!("OTHERWISE, step {}: {why}", n + 1))).collect::<Result<Vec<_>, _>>()?;
        // A bot's trigger has no player, as a timer's hasn't: said so, as the research found `mute` works on a bot, and a
        // rule's mute must never reach the host's own tool (`design/event-rules-bots-panels.md`, Q4)
        let bot = if when.is_bot() { " (a bot isn't a player)" } else { "" };
        for (part, steps) in [("THEN", &then), ("OTHERWISE", &otherwise)] {
            if !when.has_player()
                && let Some(step) = steps.iter().find(|s| s.needs_player())
            {
                return Err(format!("{part}: {} needs a player, and a {} trigger has none{bot}", step.kind(), when.kind()));
            }
        }
        // Whom each block reads, the trigger must carry: a target only a vote has, a killer and a victim only a kill
        let carried = |reads: Vec<Someone>| reads.into_iter().find(|s| !when.carries(*s));
        for (n, condition) in only_if.iter().enumerate() {
            if let Some(someone) = carried(condition.reads()) {
                return Err(format!("ONLY IF, condition {}: a {} trigger has no {}{bot}", n + 1, when.kind(), someone.word()));
            }
        }
        for (part, steps) in [("THEN", &then), ("OTHERWISE", &otherwise)] {
            for (n, step) in steps.iter().enumerate() {
                if let Some(someone) = carried(step.reads()) {
                    return Err(format!("{part}, step {}: a {} trigger has no {}{bot}", n + 1, when.kind(), someone.word()));
                }
            }
        }
        for (part, steps) in [("THEN", &then), ("OTHERWISE", &otherwise)] {
            // A call waits at the vote gate 5 s at most (R10): a rule answers it at once, or Huragok lets it through
            if let Some(step) = steps.iter().find(|s| s.answers_gate())
                && !matches!(when, Trigger::VoteGate { .. })
            {
                return Err(format!("{part}: {} answers a call at the vote gate: its trigger is vote_gate", step.kind()));
            }
            if matches!(when, Trigger::VoteGate { .. })
                && let Some(answer) = steps.iter().position(Step::answers_gate)
                && steps[..answer].iter().any(|s| matches!(s, Step::Wait { .. }))
            {
                return Err(format!("{part}: the vote gate waits 5 s at most for an answer, so a rule on it can't wait before its {}", steps[answer].kind()));
            }
            // A restart that fires on a start would restart the server for ever
            if let Some(step) = steps.iter().find(|s| s.restarts())
                && matches!(when, Trigger::ServerStarted | Trigger::ServerRestarted)
            {
                return Err(format!("{part}: {} on a {} trigger would restart the server each time it starts", step.kind(), when.kind()));
            }
        }
        // Safety 2: a rule that kicks or mutes the player says who (`WHEN join THEN kick` alone would empty every server)
        let kicks = then.iter().chain(&otherwise).find(|s| matches!(s, Step::Kick { .. } | Step::KickFor { .. } | Step::Mute { .. }));
        if let Some(step) = kicks
            && !only_if.iter().any(Condition::about_player)
        {
            return Err(format!("a rule that does {} needs a condition about the player (their name, ID, rank, a mark…): without one it would hit everyone", step.kind()));
        }
        if self.cooldown > COOLDOWN_MOST {
            return Err(format!("a cooldown goes from 0 to {COOLDOWN_MOST} seconds, not {}", self.cooldown));
        }
        if self.per_hour > PER_HOUR_MOST {
            return Err(format!("the most an hour goes from 1 to {PER_HOUR_MOST} (or none), not {}", self.per_hour));
        }
        let zone = match self.zone.map(|z| z.trim().to_owned()).filter(|z| !z.is_empty()) {
            Some(zone) => {
                jiff::tz::TimeZone::get(&zone).map_err(|_| format!("`{zone}` isn't a time zone Huragok knows (as Europe/London or UTC)"))?;
                Some(zone)
            }
            None => None,
        };
        Ok(EventRule {
            id: self.id,
            name,
            on: self.on,
            servers,
            when,
            only_if,
            then,
            otherwise,
            cooldown: self.cooldown,
            per_hour: self.per_hour,
            zone,
            reset_at_restart: self.reset_at_restart,
        })
    }

    /// Every server it names: its scope's, its conditions' and its steps'.
    pub fn servers_named(&self) -> Vec<i64> {
        let mut named: Vec<i64> = match &self.servers {
            Scope::Every => Vec::new(),
            Scope::Some(list) => list.clone(),
        };
        named.extend(self.only_if.iter().flat_map(Condition::servers));
        named.extend(self.then.iter().chain(&self.otherwise).flat_map(Step::servers));
        named.sort_unstable();
        named.dedup();
        named
    }

    /// Whether it reads the teams' sizes (`teams_uneven`): such a rule is made switched off whatever asked, for the host
    /// to set its gap and turn it on (decided 4 December 2026: turned on by hand, once a host has set it
    /// right); a rule changed keeps its on or off.
    pub fn reads_teams(&self) -> bool {
        self.only_if.iter().any(|c| matches!(c, Condition::TeamsUneven { .. }))
    }

    /// Whether a new rule like it is made switched off, whatever asked, to be tried before it fires: one that reads
    /// uneven teams, kicks or mutes, or has a tier C step (safety 3). A rule changed keeps its on or off.
    pub fn starts_off(&self) -> bool {
        self.reads_teams() || self.then.iter().chain(&self.otherwise).any(Step::starts_off)
    }

    /// Whether it changes a live setting ([`Step::live`]): its restart switch ([`EventRule::reset_at_restart`]) is said.
    pub fn changes_live(&self) -> bool {
        self.then.iter().chain(&self.otherwise).any(Step::live)
    }

    /// What a rule kept from now on is refused for, past [`EventRule::checked`]: one that moves a player, or calls a kick
    /// vote on them, needs a condition about them, as one that kicks does (safety 2); and a rule its lines
    /// ([`lines`]) can't write, which the terminal and Discord would read back as another. Rules kept before it was asked
    /// stay in force, so it's asked only as a rule is saved.
    pub fn refused_as_kept(&self) -> Option<String> {
        let steps = || self.then.iter().chain(&self.otherwise);
        let about = self.only_if.iter().any(Condition::about_player);
        if steps().any(|s| matches!(s, Step::MovePlayer { .. })) && !about {
            return Some("a rule that moves a player needs a condition about the player (their name, ID, rank, team…): without one it would move everyone".to_owned());
        }
        if steps().any(Step::votes_on_player) && !about {
            return Some("a rule that calls a kick vote on a player needs a condition about the player (their name, ID, rank, a mark…): without one it would call one on everyone".to_owned());
        }
        // What its lines can't write (the terminal and Discord read a rule back from them, the editors' audit of 29
        // December 2026): a `||` parts a say_in_turn's or a say_random's messages and a poll's question from its answers,
        // a comma a chat trigger's words
        let parted = |text: &String| text.contains(lines::TURN_SEPARATOR.trim());
        for step in steps() {
            match step {
                Step::SayInTurn { texts, .. } | Step::SayRandom { texts, .. } if texts.iter().any(parted) => {
                    return Some(format!("a {}'s messages are parted by || on its line, so none may hold || itself", step.kind()));
                }
                Step::Poll { question, .. } if parted(question) => {
                    return Some("a poll's question is parted from its answers by || on its line, so it may not hold || itself".to_owned());
                }
                _ => {}
            }
            if let Some(why) = panel_unwritten(step) {
                return Some(why);
            }
        }
        if let Trigger::Chat { words, .. } = &self.when
            && words.iter().any(|w| w.contains(','))
        {
            return Some("a chat trigger's words are parted by commas, so none may hold a comma itself".to_owned());
        }
        None
    }
}

/// What a panel's line ([`lines`]) can't write, or none: its title, a line or a label holding the `||` that parts them,
/// a line starting `buttons:` (the line's word for its buttons), or a label holding the comma that parts the labels.
fn panel_unwritten(step: &Step) -> Option<String> {
    let (title, rows, labels) = match step {
        Step::Panel { title, lines, buttons, .. } => (Some(title), lines, buttons),
        Step::PanelUpdate { lines, buttons, .. } => (None, lines, buttons),
        _ => return None,
    };
    let parted = |text: &String| text.contains(lines::TURN_SEPARATOR.trim());
    if title.is_some_and(parted) || rows.iter().any(parted) || labels.iter().any(parted) {
        return Some(format!("a {}'s title, lines and buttons are parted by || on its line, so none may hold || itself", step.kind()));
    }
    if rows.iter().any(|l| l.trim().to_lowercase().starts_with(lines::BUTTONS)) {
        return Some(format!("a {}'s line may not start with `{}`: its line names the buttons with it", step.kind(), lines::BUTTONS));
    }
    if labels.iter().any(|b| b.contains(',')) {
        return Some(format!("a {}'s buttons are parted by commas on its line, so none may hold a comma itself", step.kind()));
    }
    None
}

/// Every counter a rule names: in its trigger, its conditions (within `not` and `any_of` too) and its steps.
pub fn counters_of(rule: &EventRule) -> Vec<&Counter> {
    let mut out: Vec<&Counter> = Vec::new();
    if let Trigger::Counter { counter, .. } = &rule.when {
        out.push(counter);
    }
    out.extend(rule.only_if.iter().flat_map(conditions_counters));
    out.extend(rule.then.iter().chain(&rule.otherwise).filter_map(|s| if let Step::Count { counter, .. } = s { Some(counter) } else { None }));
    out
}

/// The counters within one condition.
fn conditions_counters(condition: &Condition) -> Vec<&Counter> {
    match condition {
        Condition::Counter { counter, .. } => vec![counter],
        Condition::Not { condition } => conditions_counters(condition),
        Condition::AnyOf { conditions } => conditions.iter().flat_map(conditions_counters).collect(),
        _ => Vec::new(),
    }
}

/// Why a rule can't be kept beside the others for its counters, or none: every block naming one counter, in every
/// rule, counts it the same way (whose, and when it goes back to 0).
pub fn counters_disagree(rule: &EventRule, others: &[EventRule]) -> Option<String> {
    let mine = counters_of(rule);
    for counter in &mine {
        if let Some(other) = mine.iter().find(|c| c.name == counter.name && (c.of, c.reset) != (counter.of, counter.reset)) {
            return Some(format!("the counter {} is counted two ways in this rule ({} and {}): say it the same way each time", counter.name, counter.word(), other.word()));
        }
        for rule in others {
            if let Some(theirs) = counters_of(rule).into_iter().find(|c| c.name == counter.name && (c.of, c.reset) != (counter.of, counter.reset)) {
                return Some(format!(
                    "the counter {} is counted as `{}` in rule {} ({}): a counter is counted one way in every rule",
                    counter.name,
                    theirs.word(),
                    rule.id,
                    rule.name
                ));
            }
        }
    }
    None
}

/// The rules a moment on a server fires, in their order: those on, running there, whose trigger answers it. Several
/// may fire on one moment (there's no first match that wins).
pub fn fired(rules: &[EventRule], server: i64, moment: &Moment) -> Vec<Firing> {
    rules
        .iter()
        .filter(|r| r.on && r.servers.takes(server))
        .filter_map(|r| match (&r.when, moment) {
            // A chat trigger answers for the rules its words caught, in its channel: the words that did ride along
            (Trigger::Chat { channel: want, .. }, Moment::Chat { hits, channel, .. }) => {
                let caught = hits.iter().find(|(rule, _)| *rule == r.id)?;
                want.as_ref().is_none_or(|w| w.eq_ignore_ascii_case(channel)).then(|| Firing { words: Some(caught.1.clone()), ..Firing::of(r.id, server, moment) })
            }
            (when, moment) if when.answers(moment) => Some(Firing::of(r.id, server, moment)),
            _ => None,
        })
        .collect()
}

/// A rule left out as the rules were read, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Why.
    pub why: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rank::Rank;

    fn reminder() -> EventRule {
        let mut rule = EventRule::new("Reminder", Trigger::Every { minutes: 30 }, vec![Step::Say { to: Where::Here, text: "Be kind, {player}".into(), color: None }]);
        rule.only_if.push(Condition::Players { server: None, at_least: 1, at_most: 128 });
        rule
    }

    #[test]
    fn a_rule_is_checked_whole_and_whats_wrong_names_its_part() {
        assert!(reminder().checked().is_ok());
        let mut rule = reminder();
        rule.then.clear();
        assert!(rule.checked().unwrap_err().contains("1 to 8 steps"));
        let mut rule = reminder();
        rule.then = vec![Step::Wait { seconds: 1 }; 9];
        assert!(rule.checked().is_err());
        let mut rule = reminder();
        rule.only_if = vec![Condition::Map { words: String::new() }; 9];
        assert!(rule.checked().unwrap_err().contains("8 conditions"));
        let mut rule = reminder();
        rule.only_if.push(Condition::Players { server: None, at_least: 5, at_most: 1 });
        assert!(rule.checked().unwrap_err().starts_with("ONLY IF, condition 2:"));
        let mut rule = reminder();
        rule.then.push(Step::Wait { seconds: 0 });
        assert!(rule.checked().unwrap_err().starts_with("THEN, step 2:"));
        let mut rule = reminder();
        rule.when = Trigger::Every { minutes: 0 };
        assert!(rule.checked().unwrap_err().starts_with("WHEN:"));
        let mut rule = reminder();
        rule.cooldown = 86_401;
        assert!(rule.checked().is_err());
        let mut rule = reminder();
        rule.per_hour = 601;
        assert!(rule.checked().is_err());
        let mut rule = reminder();
        rule.per_hour = 0;
        assert!(rule.checked().is_ok(), "no most an hour: its maker's to say");
        let mut rule = reminder();
        rule.name = " ".into();
        assert!(rule.checked().is_err());
    }

    #[test]
    fn a_step_for_the_player_needs_a_trigger_with_one() {
        let mut rule = reminder();
        rule.then.push(Step::TellPlayer { text: "hi".into() });
        assert!(rule.clone().checked().unwrap_err().contains("tell_player needs a player, and a every trigger has none"));
        rule.when = Trigger::Join;
        assert!(rule.checked().is_ok());
    }

    #[test]
    fn a_moment_fires_every_rule_on_there_whose_trigger_answers_it_in_order() {
        let join = |id: i64, servers: Scope, on: bool| EventRule {
            id,
            servers,
            on,
            ..EventRule::new("j", Trigger::Join, vec![Step::TellPlayer { text: "hi".into() }])
        };
        let rules = [join(1, Scope::Every, true), join(2, Scope::Some(vec![2]), true), join(3, Scope::Every, false), join(4, Scope::Some(vec![1]), true), reminder()];
        let moment = Moment::Join(Who::new("p", "P"));
        let fired: Vec<i64> = fired(&rules, 1, &moment).iter().map(|f| f.rule).collect();
        assert_eq!(fired, [1, 4], "on, there, answering");
        assert_eq!(super::fired(&rules, 1, &moment)[0].player, Some(Who::new("p", "P")));
    }

    #[test]
    fn a_zone_is_one_the_time_zone_database_knows() {
        let mut rule = reminder();
        rule.zone = Some(" UTC ".into());
        assert_eq!(rule.clone().checked().unwrap().zone.as_deref(), Some("UTC"));
        rule.zone = Some("Mars/Olympus".into());
        assert!(rule.clone().checked().unwrap_err().contains("isn't a time zone"));
        rule.zone = Some(String::new());
        assert_eq!(rule.checked().unwrap().zone, None, "none: this machine's own");
    }

    #[test]
    fn the_servers_a_rule_names_are_its_scopes_its_conditions_and_its_steps() {
        let mut rule = reminder();
        rule.servers = Scope::Some(vec![4, 2, 4]);
        rule.only_if.push(Condition::ServerIs { server: 9, state: ServerState::Up });
        rule.then.push(Step::Say { to: Where::Server(7), text: "x".into(), color: None });
        rule.then.push(Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: "y".into() });
        let rule = rule.checked().unwrap();
        assert_eq!(rule.servers, Scope::Some(vec![2, 4]));
        assert_eq!(rule.servers_named(), vec![2, 4, 7, 9]);
        assert!(rule.servers.takes(2) && !rule.servers.takes(3));
        assert!(Scope::Every.takes(3) && !Scope::Some(Vec::new()).takes(3), "a list left empty is nowhere");
    }
}
