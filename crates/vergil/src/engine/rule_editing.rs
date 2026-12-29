//! The event rules' editors (E9 stage 6): one set of requests ([`RuleEdit`]) every editor sends, the window and
//! `huragok event-rules` over the local connection (as the host, D24), Discord's `/huragok setup` as the faculty member
//! who pressed (P20: "that is the point of the faculty rank"). Each answer carries the rules as they are now, read back
//! in words ([`RulesView`]), so every editor shows what was just done.
//!
//! - **Faculty and the host alone** edit rules: anyone below is refused here, whatever asked.
//! - A save is checked whole ([`crate::Book::save_event_rule`]: the rule's own checks, the servers it names, 128 rules
//!   at most); one refused says why, as a sentence, and nothing is half kept.
//! - **Try it** is the dry run (`Vergil::rule_trial`): what each step would say or do on a server, nothing sent, kept
//!   15 minutes under a number for **send it once** (`Vergil::rule_trial_send`), a run kept as `test` that never counts
//!   toward the rule's limits.

use serde::{Deserialize, Serialize};

use super::{Cx, Level, Vergil};
use crate::book::Book;
use crate::event_rules::{self as er, EventRule, LeftOut, Names, RULES_MOST};
use crate::rank::Rank;

/// How many of the newest runs a view carries.
pub const RUNS_SHOWN: i64 = 60;

/// What an editor asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum RuleEdit {
    /// The rules as they are.
    List,
    /// A rule kept whole: a new one (`id` 0, last in the order) or one changed (its id, place, on or off and its
    /// limits' history kept).
    Save {
        /// The rule.
        rule: EventRule,
    },
    /// A rule turned on or off.
    Switch {
        /// Its id.
        rule: i64,
        /// On.
        on: bool,
    },
    /// A rule moved one place up or down the list.
    Move {
        /// Its id.
        rule: i64,
        /// Up (else down).
        up: bool,
    },
    /// A rule removed (what it did stays in its runs).
    Remove {
        /// Its id.
        rule: i64,
    },
    /// A dry run of a rule on a server whose console is connected: nothing sent.
    Try {
        /// Its id.
        rule: i64,
        /// The server.
        server: i64,
    },
    /// A dry run's steps sent once, as a test run.
    Send {
        /// The dry run's number.
        trial: u64,
    },
    /// A rules' mark lifted by hand (the editors list them with how long each has left).
    Unmark {
        /// Its name.
        mark: String,
        /// Who it's on (their player ID).
        player: String,
        /// Whom it's about ('' for one player).
        #[serde(default)]
        about: String,
        /// The server it was made for (0: every server).
        #[serde(default)]
        server: i64,
    },
}

impl RuleEdit {
    /// What was asked, in plain words for the log.
    pub fn words(&self) -> String {
        match self {
            RuleEdit::List => "the event rules".to_owned(),
            RuleEdit::Save { rule } if rule.id == 0 => format!("make the event rule {}", rule.name.trim()),
            RuleEdit::Save { rule } => format!("change event rule {} ({})", rule.id, rule.name.trim()),
            RuleEdit::Switch { rule, on } => format!("turn event rule {rule} {}", if *on { "on" } else { "off" }),
            RuleEdit::Move { rule, up } => format!("move event rule {rule} {}", if *up { "up" } else { "down" }),
            RuleEdit::Remove { rule } => format!("remove event rule {rule}"),
            RuleEdit::Try { rule, server } => format!("a dry run of event rule {rule} on server {server}"),
            RuleEdit::Send { trial } => format!("send dry run {trial} once"),
            RuleEdit::Unmark { mark, player, .. } => format!("lift the mark {mark} on {}", player.chars().take(8).collect::<String>()),
        }
    }

    /// Whether it changes anything (a list and a dry run don't).
    pub fn changes(&self) -> bool {
        !matches!(self, RuleEdit::List | RuleEdit::Try { .. })
    }
}

/// Who asks: the host over the local connection, or a member of the bot's Discord at the rank their roles give them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleBy {
    /// As the log names them.
    pub name: String,
    /// Their rank.
    pub rank: Rank,
    /// Their Discord ID, from Discord.
    pub member: Option<String>,
}

impl RuleBy {
    /// The host, at Huragok's own window or terminal (D24).
    pub fn host() -> RuleBy {
        RuleBy { name: "Host".to_owned(), rank: Rank::Host, member: None }
    }
}

/// A rule as the editors show it: the rule, and the rule read back in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleShown {
    /// The rule.
    pub rule: EventRule,
    /// Read back in words: WHEN, each ONLY IF, each THEN, its limits.
    pub read: Vec<String>,
}

/// One run, as the editors list them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunShown {
    /// When, seconds since 1970.
    pub time: i64,
    /// The rule's id.
    pub rule: i64,
    /// Its name then.
    pub name: String,
    /// The server's name.
    pub server: String,
    /// The player's ID ('' for none).
    pub player: String,
    /// `ran`, `dry` (Vergil's dry run on that server) or `test` (sent once from a dry run asked for by hand).
    pub how: String,
    /// What each step came to.
    pub result: String,
}

/// A server, as the editors pick one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerShown {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its console is connected (a dry run needs it).
    pub up: bool,
    /// Its `dedicated.toml` has the vote gate on (none: not known). Only read: the host adds it by hand.
    #[serde(default)]
    pub gate: Option<bool>,
}

/// A rules' mark, as the editors list it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkShown {
    /// Its name.
    pub mark: String,
    /// Who it's on: their player ID and name.
    pub player: String,
    /// Their name, as last seen.
    pub player_name: String,
    /// Whom it's about ('' for one player): their player ID and name.
    pub about: String,
    /// Their name.
    pub about_name: String,
    /// The server it was made for (0: every server).
    pub server: i64,
    /// Seconds it has left (none: for good).
    pub left: Option<i64>,
}

/// A rules' counter's value, as the editors list it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterShown {
    /// Its name.
    pub counter: String,
    /// Whose: a player's name ('' for none).
    pub player_name: String,
    /// A server's id (0 for none).
    pub server: i64,
    /// Its value now (0 when it went back since).
    pub value: i64,
}

/// How many marks and counters a view carries at most (the newest marks first; the editors say when there are more).
pub const STORE_SHOWN: usize = 200;

/// The rules as they are, for an editor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesView {
    /// Every rule kept and checked, in order.
    pub rules: Vec<RuleShown>,
    /// Rules kept that don't check (a hand edit, a newer version's), left out of force, and why.
    pub left_out: Vec<LeftOut>,
    /// The newest runs, newest first.
    pub runs: Vec<RunShown>,
    /// Every server.
    pub servers: Vec<ServerShown>,
    /// The channels the Discord bot can post in: (id, name). Empty while it's off or offline.
    pub channels: Vec<(String, String)>,
    /// The most rules there can be.
    pub most: usize,
    /// The rules' marks that hold now (at most [`STORE_SHOWN`], those running out last first), and how many there are.
    #[serde(default)]
    pub marks: Vec<MarkShown>,
    #[serde(default)]
    pub marks_kept: usize,
    /// The rules' counters (at most [`STORE_SHOWN`]), and how many there are.
    #[serde(default)]
    pub counters: Vec<CounterShown>,
    #[serde(default)]
    pub counters_kept: usize,
}

impl RulesView {
    /// The names its words use.
    pub fn server_names(&self) -> Vec<(i64, String)> {
        self.servers.iter().map(|s| (s.id, s.name.clone())).collect()
    }
}

/// What the host adds by hand to a server's `dedicated.toml` to turn the vote gate on (research R10): Huragok only
/// reads it (the host, 29 December 2026). `default_allow = true`, so a Huragok that's down never holds votes up.
pub const GATE_LINES: &str = "[defaults.votes.gate] with enabled = true, timeout_ms = 5000 and default_allow = true";

/// For a rule on the vote gate, what every editor says of the servers it runs on that lack the gate (or whose file
/// couldn't be read), or none: without the gate no call waits for an answer, and the rule never fires there.
pub fn gate_note(rule: &EventRule, servers: &[ServerShown]) -> Option<String> {
    if !matches!(rule.when, er::Trigger::VoteGate { .. }) {
        return None;
    }
    let mine: Vec<&ServerShown> = servers.iter().filter(|s| rule.servers.takes(s.id)).collect();
    // "Alpha", "Alpha and Bravo", "Alpha, Bravo and Charlie"
    let names = |want: Option<bool>| -> String {
        let each: Vec<&str> = mine.iter().filter(|s| s.gate == want).map(|s| s.name.as_str()).collect();
        match each.as_slice() {
            [] => String::new(),
            [one] => (*one).to_owned(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    };
    let (lacking, unknown) = (names(Some(false)), names(None));
    let mut said = Vec::new();
    if !lacking.is_empty() {
        said.push(format!(
            "The vote gate isn't on in the dedicated.toml of {lacking}, so no call waits there and this rule never fires there: the host adds {GATE_LINES} by hand (Huragok never writes it)."
        ));
    }
    if !unknown.is_empty() {
        said.push(format!("Huragok couldn't read whether the dedicated.toml of {unknown} has the vote gate on ({GATE_LINES}, added by hand)."));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// A dry run, as an editor shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tried {
    /// Its number, for "send it once".
    pub trial: u64,
    /// The rule's id.
    pub rule: i64,
    /// Its name.
    pub name: String,
    /// The server it's made up on.
    pub server: i64,
    /// Its name.
    pub server_name: String,
    /// Each step in full: what's said or posted where, or that there's nobody it would tell.
    pub said: Vec<String>,
}

/// The answer to an editor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleAnswer {
    /// Done (or nothing was wrong with asking).
    pub ok: bool,
    /// What happened, as a sentence (empty for a list).
    pub message: String,
    /// The rule saved: its id.
    #[serde(default)]
    pub saved: Option<i64>,
    /// The rules as they are now.
    #[serde(default)]
    pub view: Option<RulesView>,
    /// A dry run's steps.
    #[serde(default)]
    pub tried: Option<Tried>,
}

/// The rules as they are, read back in words, with the newest runs: what every editor's answer carries, and what
/// Discord's pages read for themselves between requests. `servers`: every server, `channels`: those the bot can post in.
pub fn rules_view(book: &Book<'_>, servers: Vec<ServerShown>, channels: &[(String, String)]) -> crate::book::Result<RulesView> {
    rules_view_at(book, servers, channels, jiff::Timestamp::now().as_second())
}

/// [`rules_view`] at a time (seconds since 1970): the marks' time left counted from it.
pub fn rules_view_at(book: &Book<'_>, servers: Vec<ServerShown>, channels: &[(String, String)], now: i64) -> crate::book::Result<RulesView> {
    let (rules, left_out) = book.event_rules()?;
    let pairs: Vec<(i64, String)> = servers.iter().map(|s| (s.id, s.name.clone())).collect();
    let names = Names { servers: &pairs, channels };
    let rules = rules.into_iter().map(|rule| RuleShown { read: er::read::read_back(&rule, &names), rule }).collect();
    let runs = book
        .event_rule_runs(None, RUNS_SHOWN)?
        .into_iter()
        .map(|run| RunShown {
            time: run.time,
            rule: run.rule,
            name: run.name,
            server: run.server.map_or_else(|| "a server since removed".to_owned(), |id| names.server(id)),
            player: run.player,
            how: run.how.word().to_owned(),
            result: run.result,
        })
        .collect();
    let name_of = |id: &str| -> crate::book::Result<String> {
        if id.is_empty() {
            return Ok(String::new());
        }
        Ok(book.player(id)?.map_or_else(|| id.chars().take(8).collect(), |p| p.name))
    };
    let mut held: Vec<(crate::event_rules::store::MarkKey, Option<i64>)> = book.rule_marks()?.into_iter().filter(|(_, until)| until.is_none_or(|t| t > now)).collect();
    held.sort_by_key(|(key, until)| (std::cmp::Reverse(until.unwrap_or(i64::MAX)), key.clone()));
    let marks_kept = held.len();
    let mut marks = Vec::new();
    for (key, until) in held.into_iter().take(STORE_SHOWN) {
        marks.push(MarkShown {
            player_name: name_of(&key.player)?,
            about_name: name_of(&key.about)?,
            mark: key.name,
            player: key.player,
            about: key.about,
            server: key.server,
            left: until.map(|t| t - now),
        });
    }
    let kept = book.rule_counters()?;
    let counters_kept = kept.len();
    let mut counters = Vec::new();
    for (key, value, _) in kept.into_iter().take(STORE_SHOWN) {
        counters.push(CounterShown { counter: key.name, player_name: name_of(&key.player)?, server: key.server, value });
    }
    Ok(RulesView { rules, left_out, runs, servers, channels: channels.to_vec(), most: RULES_MOST, marks, marks_kept, counters, counters_kept })
}

/// What a request came to: done, its sentence, the rule saved, a dry run.
type Outcome = (bool, String, Option<i64>, Option<Tried>);

fn no(message: String) -> Outcome {
    (false, message, None, None)
}

/// A reason ended with a full stop.
fn ended(text: &str) -> String {
    format!("{}.", text.trim().trim_end_matches('.'))
}

/// A sentence from a reason: its first letter up, a full stop at its end.
fn sentence(text: &str) -> String {
    let text = text.trim().trim_end_matches('.');
    let mut chars = text.chars();
    let first: String = chars.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    format!("{first}{}.", chars.as_str())
}

impl Vergil {
    /// One editor's request, as `by` (faculty and the host alone), with the channels the Discord bot can post in now
    /// (for the words that name them). The answer always carries the rules as they are after it, but to someone refused.
    pub fn rule_edit(&mut self, cx: &Cx<'_>, edit: RuleEdit, by: &RuleBy, channels: &[(String, String)]) -> RuleAnswer {
        self.stamp(cx);
        if by.rank < Rank::Faculty {
            return RuleAnswer { ok: false, message: "Editing event rules is for faculty.".to_owned(), ..RuleAnswer::default() };
        }
        let who = if by.name.trim().is_empty() { "Host".to_owned() } else { by.name.trim().to_owned() };
        let who = if by.member.is_some() { format!("{who} (from Discord)") } else { who };
        let (ok, message, saved, tried) = match edit {
            RuleEdit::List => (true, String::new(), None, None),
            RuleEdit::Save { rule } => self.rule_kept(cx, rule, &who),
            RuleEdit::Switch { rule, on } => self.rule_switched(cx, rule, on, &who),
            RuleEdit::Move { rule, up } => self.rule_moved(cx, rule, up, &who),
            RuleEdit::Remove { rule } => self.rule_removed(cx, rule, &who),
            RuleEdit::Try { rule, server } => self.rule_tried(cx, rule, server, &who, channels),
            RuleEdit::Send { trial } => self.rule_sent(cx, trial, &who),
            RuleEdit::Unmark { mark, player, about, server } => self.rule_unmarked(cx, crate::event_rules::store::MarkKey { name: mark, player, about, server }, &who),
        };
        let view = self.rules_view(cx, channels);
        RuleAnswer { ok, message, saved, view: Some(view), tried }
    }

    /// The rules as they are, read back in words.
    fn rules_view(&mut self, cx: &Cx<'_>, channels: &[(String, String)]) -> RulesView {
        let servers: Vec<ServerShown> = self.servers.values().map(|s| ServerShown { id: s.id, name: s.name.clone(), up: s.connected, gate: self.vote_gate(s.id) }).collect();
        let view = rules_view_at(&cx.book, servers.clone(), channels, cx.clock.wall);
        self.db("the event rules", view.map(Some)).unwrap_or_else(|| RulesView { servers, channels: channels.to_vec(), most: RULES_MOST, ..RulesView::default() })
    }

    /// A rule's name by its id, kept or left out ("rule 7" for none).
    fn rule_name(&mut self, cx: &Cx<'_>, id: i64) -> Option<String> {
        let (rules, left) = self.db("the event rules", cx.book.event_rules());
        rules.into_iter().find(|r| r.id == id).map(|r| r.name).or_else(|| left.into_iter().find(|l| l.id == id).map(|l| l.name))
    }

    fn rule_kept(&mut self, cx: &Cx<'_>, rule: EventRule, who: &str) -> Outcome {
        let new = rule.id == 0;
        match cx.book.save_event_rule(&rule, who, cx.clock.wall) {
            Ok(Ok(id)) => {
                self.rules_reload(cx);
                let name = rule.name.trim();
                let (said, done) = if new {
                    let tier_c = rule.then.iter().chain(&rule.otherwise).any(er::Step::tier_c);
                    let on = if rule.reads_teams() {
                        "off: a rule that reads uneven teams always starts off, so check its gap, then turn it on"
                    } else if tier_c {
                        "off: a rule that changes what plays, the server's live settings, its votes, or restarts it always starts off, so try it on a server, then turn it on"
                    } else if rule.starts_off() {
                        "off: a rule that kicks or mutes always starts off, so try it on a server, then turn it on"
                    } else if rule.on {
                        "on: it fires from now on"
                    } else {
                        "off: it fires once it's turned on"
                    };
                    (format!("The event rule “{name}” is made (rule {id}), {on}."), "made")
                } else {
                    (format!("The event rule “{name}” is saved."), "changed")
                };
                self.log(Level::Info, None, "rule", format!("{who} {done} the event rule {name} (rule {id})"));
                (true, said, Some(id), None)
            }
            Ok(Err(why)) => no(format!("Not saved: {}", ended(&why))),
            Err(error) => {
                self.db::<()>("an event rule", Err(error));
                no("Not saved: the database couldn't be written (said in the log).".to_owned())
            }
        }
    }

    fn rule_switched(&mut self, cx: &Cx<'_>, id: i64, on: bool, who: &str) -> Outcome {
        let Some(name) = self.rule_name(cx, id) else { return no(format!("There's no event rule {id}: it may have been removed.")) };
        if !self.db("an event rule", cx.book.set_event_rule_on(id, on, who, cx.clock.wall)) {
            return no(format!("There's no event rule {id}: it may have been removed."));
        }
        self.rules_reload(cx);
        self.log(Level::Info, None, "rule", format!("{who} turned the event rule {name} {}", if on { "on" } else { "off" }));
        let said = if on { format!("“{name}” is on: it fires from now on.") } else { format!("“{name}” is off: it's kept, and fires no more until it's on again.") };
        (true, said, None, None)
    }

    fn rule_moved(&mut self, cx: &Cx<'_>, id: i64, up: bool, who: &str) -> Outcome {
        let (rules, _) = self.db("the event rules", cx.book.event_rules());
        let Some(at) = rules.iter().position(|r| r.id == id) else { return no(format!("There's no event rule {id} in force: it may have been removed.")) };
        let name = rules[at].name.clone();
        let other = if up { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < rules.len()) };
        let Some(other) = other.map(|n| rules[n].name.clone()) else {
            return no(format!("“{name}” is {} already.", if up { "first" } else { "last" }));
        };
        if !self.db("an event rule", cx.book.move_event_rule(id, up)) {
            return no(format!("“{name}” couldn't be moved."));
        }
        self.rules_reload(cx);
        let place = if up { "above" } else { "below" };
        self.log(Level::Info, None, "rule", format!("{who} moved the event rule {name} {place} {other}"));
        (true, format!("“{name}” is now {place} “{other}”."), None, None)
    }

    fn rule_removed(&mut self, cx: &Cx<'_>, id: i64, who: &str) -> Outcome {
        let Some(name) = self.rule_name(cx, id) else { return no(format!("There's no event rule {id}: it may have been removed already.")) };
        if !self.db("an event rule", cx.book.remove_event_rule(id)) {
            return no(format!("There's no event rule {id}: it may have been removed already."));
        }
        self.rules_reload(cx);
        self.log(Level::Info, None, "rule", format!("{who} removed the event rule {name} (rule {id})"));
        (true, format!("“{name}” is removed. What it did stays in its runs, for 30 days."), None, None)
    }

    fn rule_tried(&mut self, cx: &Cx<'_>, id: i64, server: i64, who: &str, channels: &[(String, String)]) -> Outcome {
        if !self.event_rules().iter().any(|r| r.id == id) {
            self.rules_reload(cx); // kept since Vergil last read them (an import): read again before saying there's none
        }
        let trial = match self.rule_trial(cx, id, server) {
            Ok(trial) => trial,
            Err(why) => return no(format!("Not tried: {}", ended(&why))),
        };
        let place = self.server_name(server);
        // The channel a post goes to, by its name where the bot can say it
        let said: Vec<String> = trial
            .said
            .iter()
            .map(|line| {
                channels.iter().fold(line.clone(), |line, (channel, name)| line.replace(&format!("post in Discord's channel {channel}:"), &format!("post in #{name}:")))
            })
            .collect();
        let (rule, name) = (trial.rule, trial.name.clone());
        let number = self.automation.keep_trial(trial, cx.clock.mono);
        self.log(Level::Debug, Some(server), "rule", format!("{who} asked for a dry run of the event rule {name} on {place}: nothing sent"));
        let tried = Tried { trial: number, rule, name: name.clone(), server, server_name: place.clone(), said };
        (true, format!("A dry run of “{name}” on {place}: nothing was sent."), None, Some(tried))
    }

    fn rule_unmarked(&mut self, cx: &Cx<'_>, key: crate::event_rules::store::MarkKey, who: &str) -> Outcome {
        if !self.lift_mark(cx, &key) {
            return no(format!("There's no mark {} on that player now: it may have run out.", key.name));
        }
        self.log(Level::Info, None, "rule", format!("{who} lifted the mark {} on {}", key.name, key.player.chars().take(8).collect::<String>()));
        (true, format!("The mark {} is lifted.", key.name), None, None)
    }

    fn rule_sent(&mut self, cx: &Cx<'_>, number: u64, who: &str) -> Outcome {
        let Some(trial) = self.automation.take_trial(number, cx.clock.mono) else {
            return no("That dry run has gone (each is kept 15 minutes, and sent once at most): try it again.".to_owned());
        };
        let (name, place) = (trial.name.clone(), self.server_name(trial.server));
        match self.rule_trial_send(cx, trial) {
            Ok(()) => {
                self.log(Level::Info, None, "rule", format!("{who} sent the event rule {name} once on {place}, as a test run"));
                (true, format!("“{name}” was sent once on {place}, as a test run: it never counts toward its limits."), None, None)
            }
            Err(why) => no(sentence(&why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_one_json_object_tagged_with_what_it_does() {
        let save = RuleEdit::Save { rule: EventRule::new("Hi", er::Trigger::Join, vec![er::Step::TellPlayer { text: "hi".into() }]) };
        let json = serde_json::to_value(&save).unwrap();
        assert_eq!(json["do"], "save");
        assert_eq!(json["rule"]["when"], serde_json::json!({"kind": "join"}));
        assert_eq!(json["rule"]["servers"], "every");
        assert_eq!(serde_json::from_value::<RuleEdit>(json).unwrap(), save);
        assert_eq!(serde_json::from_str::<RuleEdit>(r#"{"do":"try","rule":3,"server":1}"#).unwrap(), RuleEdit::Try { rule: 3, server: 1 });
        assert_eq!(save.words(), "make the event rule Hi");
        assert!(!RuleEdit::List.changes() && RuleEdit::Remove { rule: 1 }.changes());
        assert_eq!(sentence("there's no rule 7: it may have been removed"), "There's no rule 7: it may have been removed.");
    }
}
