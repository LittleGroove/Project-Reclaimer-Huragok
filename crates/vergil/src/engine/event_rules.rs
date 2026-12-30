//! Event rules, carried out (E9 stage 4, `design/rules-engine.md`): the facts each server's rules watch kept from
//! what Vergil hears, each moment and each tick's timers fired, the conditions judged and the limits read from the
//! runs, the firing planned ([`crate::event_rules::plan`]) and its steps carried out, the run recorded.
//!
//! - **Through Vergil's own ways out**: `say`, `tell` and `cancelvote` as Vergil's commands (its outbox, one job at a
//!   time per server); `shuffle` and `team` on the ledger as Vergil's (source `rule`, never anyone's rank: the host's
//!   rule is the host's), the shuffle only in a lobby or a round; a post handed to the service for the bot's outbox
//!   ([`Effect::Post`]), never a webhook (D1).
//! - **Vergil's mode** on the server a rule fires on: off runs nothing there, a dry run plans and records, sending
//!   nothing (a line for another server follows that server's mode too).
//! - **The chat limit**: 20 `say`/`tell` lines a server in any minute across every rule; more are dropped and said in
//!   the run. Dry runs never count.
//! - **Waits** on Vergil's tick, never a sleeping thread. A step that fails never stops the next.
//! - **A run** is one row of `event_rule_runs`, kept as it fires (the limits read it) and finished as the last step's
//!   answer comes, and one Vergil line.
//! - **The dry run asked for by hand** (stage 5): [`Vergil::rule_trial`] plans a made-up firing with whom it would
//!   reach now and says each step in full, nothing sent; [`Vergil::rule_trial_send`] carries out exactly those steps,
//!   a run kept as `test` (never counted toward the limits).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::{Answer, Cx, Effect, Level, Line, Mode, Then, Vergil, number_of, text_of};
use crate::balance::Stage;
use crate::book::{NewAction, RunHow, RunRow};
use crate::event_rules::store::{Counters, Marks};
use crate::event_rules::{self as er, EventRule, Firing, Heard, Moment, OnNow, PlayerNow, Planned, Seen, ServerNow, Tally, Trigger, Watch, Who, World};
use crate::matcher::{Entry, Matcher, Mode as MatchMode};
use crate::rank::Rank;

/// The most marks kept at once (storage, never a cap on a rule: a full store says so in the run and the log).
pub const MARKS_MOST: usize = 100_000;
/// How often players' ranks and new Discord links are looked at for the `rank_given`, `rank_taken` and `linked`
/// triggers (they change from the window, the terminal and Discord alike).
const LOOK_EVERY: i64 = 5;
/// How often marks past their time and old players' counters are tidied.
const TIDY_EVERY: i64 = 3600;

/// What a join was to Huragok, for the triggers that read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct JoinFacts {
    /// Their first visit to any of the servers.
    pub first: bool,
    /// Whole days since they were last seen, if they had been.
    pub away_days: Option<u64>,
    /// A name they'd never been seen under (they had been seen).
    pub new_name: bool,
}

/// How a server that isn't up came to be so, as the service tells it (the Superintendent knows): a link that drops
/// is an outage unless the stop was meant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Down {
    /// Running, as far as the Superintendent knows: a console that drops now is an outage.
    #[default]
    Running,
    /// Stopped, starting or restarting on purpose (by the host, a command, or Huragok itself): never an outage.
    OnPurpose,
    /// It crashed, failed to start or was given up on: an outage.
    Crashed,
}

/// A run under way longer than this is written as it stands and forgotten: eight waits of 300 s, and answers.
const RUN_MOST: Duration = Duration::from_secs(3600);
/// How long a dry run asked for by hand is kept for its "send it once" (stage 6).
const TRIAL_KEPT: Duration = Duration::from_secs(15 * 60);
/// The most dry runs kept for sending at once (the oldest goes).
const TRIALS_MOST: usize = 32;

/// A rule's firing being carried out.
#[derive(Clone, Debug)]
struct Run {
    /// Its row in `event_rule_runs` (0: it couldn't be written).
    row: i64,
    /// The rule's id.
    rule: i64,
    /// Its OTHERWISE steps (its conditions didn't hold).
    otherwise: bool,
    /// The rule's name.
    name: String,
    /// Where it fired, and for whom.
    server: i64,
    player: Option<Who>,
    /// Vergil's dry run on that server: planned and recorded, never sent.
    dry: bool,
    /// The steps planned, each in words, and what each came to (none yet: on its way).
    steps: Vec<Planned>,
    words: Vec<String>,
    outcomes: Vec<Option<String>>,
    /// The next step to carry out.
    next: usize,
    /// A wait under way: the next step goes then.
    resume: Option<Instant>,
    /// When it fired.
    started: Instant,
}

impl Run {
    /// What each step came to, as the run's row and line say it.
    fn result(&self) -> String {
        if self.steps.is_empty() {
            return "nothing to do".to_owned();
        }
        let otherwise = if self.otherwise { "OTHERWISE: " } else { "" };
        let parts: Vec<String> = self
            .words
            .iter()
            .zip(&self.outcomes)
            .map(|(words, outcome)| match outcome.as_deref() {
                None => format!("{words}: under way"),
                Some("") => words.clone(),
                Some(outcome) => format!("{words}: {outcome}"),
            })
            .collect();
        format!("{otherwise}{}", parts.join("; "))
    }

    fn done(&self) -> bool {
        self.next >= self.steps.len() && self.outcomes.iter().all(Option::is_some)
    }
}

/// A rule's dry run asked for by hand (stage 5): a made-up firing on a server, planned with whom it would reach now,
/// nothing sent. [`Vergil::rule_trial_send`] carries out exactly these steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    /// The rule.
    pub rule: i64,
    /// Its name.
    pub name: String,
    /// The server it's made up on.
    pub server: i64,
    /// The made-up firing.
    pub firing: Firing,
    /// The steps, as they'd be carried out.
    pub steps: Vec<Planned>,
    /// Each step in a few words, as its run would say it.
    pub words: Vec<String>,
    /// Each step in full (what's said or posted where), or that there's nobody it would tell.
    pub said: Vec<String>,
}

/// The rules, and everything their firing keeps, in Vergil.
#[derive(Default)]
pub(super) struct Rules {
    /// The rules in force, in their order.
    pub(super) list: Vec<EventRule>,
    /// Each server's facts.
    watch: HashMap<i64, Watch>,
    timers: er::Timers,
    turns: er::Turns,
    chat: er::ChatLimit,
    runs: HashMap<u64, Run>,
    next_run: u64,
    /// Each server down not on purpose, since when (wall clock).
    outage: HashMap<i64, i64>,
    /// How each server that isn't up came to be so, as the service says.
    down: HashMap<i64, Down>,
    /// Each player's numbers this game, as the server's own `players` counts them, by server.
    tally: HashMap<i64, HashMap<String, Tally>>,
    /// What each server plays: (map, mode).
    playing: HashMap<i64, (String, String)>,
    /// Dry runs asked for by an editor, kept for their "send it once": (number, when, the dry run).
    trials: Vec<(u64, Instant, Trial)>,
    next_trial: u64,
    /// The rules' marks and counters, kept in the database too (schema 14).
    marks: Marks,
    counters: Counters,
    /// The chat triggers' words, compiled as automod compiles its own (rebuilt as the rules are read).
    chat_words: Option<Matcher>,
    /// When each server's game started (wall clock), as seen: a counter going back to 0 each game counts in it.
    games: HashMap<i64, i64>,
    /// Each player's team at the last `players` read, by server and player ID (`team_changed`).
    teams_seen: HashMap<(i64, String), String>,
    /// The `on_for` times said this visit, by server, player ID and minutes.
    on_for_said: HashSet<(i64, String, u32)>,
    /// The rank each player on was last seen with (`rank_given`, `rank_taken`).
    ranks_seen: HashMap<String, Rank>,
    /// The newest link looked at (`linked`), once read.
    links_since: Option<i64>,
    /// When ranks and links were last looked at, and the stores last tidied (wall clock).
    looked: i64,
    tidied: i64,
    /// What the Superintendent said of a server whose console isn't up yet: fired once it is.
    news: HashMap<i64, Vec<Moment>>,
    /// The Project Reclaimer version each server runs, as the service last said it (the tier C steps' guard).
    pub(super) versions: HashMap<i64, surfaces::Version>,
    /// A rule's timed kicks whose time is up: the `pardon` that sets the server's kick timer back, when it's clean
    /// (wall clock, server, player ID, `players.id`).
    pardons: Vec<(i64, i64, String, i64)>,
    /// Each server's next game, as its last `status` said it (`{next}`, `next_is`; R11).
    next: HashMap<i64, String>,
    /// Each server's playlist weights, as its last `status` gave them (what a weight was before a rule changed it).
    weights: HashMap<i64, Value>,
    /// The calls at each server's vote gate answered lately (by a rule, or by Huragok when none did), and by whom: the
    /// gate takes one answer, and its call numbers start again from 1 when the server's worker does (R10).
    gate_calls: HashMap<(i64, u64), (Instant, String)>,
    /// Each live setting a rule with its restart switch on changed, by server and setting, and the command that puts
    /// back what it was before (sent after the server's next start or restart: the host, 29 December 2026).
    live_before: HashMap<(i64, String), Vec<String>>,
    /// Each live setting a rule with its restart switch off changed last, by server and setting, and the command that
    /// set it: sent again after each start or restart, so the change is kept through restarts on any server, whether
    /// or not its saved state carries it (the host, 29 December 2026: "off for keeping it through restarts").
    live_kept: HashMap<(i64, String), Vec<String>>,
    /// Servers whose live settings go back once their console is up again (a start or a restart said before it was).
    put_back_due: HashSet<i64>,
    /// Whether each server's `dedicated.toml` has the vote gate on (read, never written: the host adds it by hand), and
    /// when they were last read (wall clock).
    gates: HashMap<i64, Option<bool>>,
    gates_read: i64,
    /// What each panel a rule showed on a server shows, as its console took it, by server and id (any case): its buttons'
    /// labels, for a press that names its button by its place (`panel_press`'s fields are assumed: either may come).
    panels: HashMap<(i64, String), Vec<String>>,
    /// The triggers behind the version guard said not to be read on a server (its version not checked), each once until
    /// the server's version changes.
    unheard: HashSet<(i64, &'static str)>,
}

/// How long an answered call at the vote gate is remembered (the gate waits 5 s at most for an answer).
const GATE_KEPT: Duration = Duration::from_secs(120);
/// How often each server's file is read again for its vote gate (the host may add it at any time; the server takes it
/// at its next reload).
const GATES_EVERY: i64 = 60;

/// How long the server's own kick timer counts a kick (`kick_blocks` steps reset after 24 hours, the docs say).
const KICK_STEPS_KEPT: i64 = 86_400;

impl Rules {
    /// A dry run kept for its "send it once": its number.
    pub(super) fn keep_trial(&mut self, trial: Trial, now: Instant) -> u64 {
        self.trials.retain(|(_, at, _)| now.saturating_duration_since(*at) < TRIAL_KEPT);
        if self.trials.len() >= TRIALS_MOST {
            self.trials.remove(0);
        }
        self.next_trial += 1;
        self.trials.push((self.next_trial, now, trial));
        self.next_trial
    }

    /// A dry run kept, taken to be sent (once): none when it's gone, or older than [`TRIAL_KEPT`].
    pub(super) fn take_trial(&mut self, number: u64, now: Instant) -> Option<Trial> {
        let at = self.trials.iter().position(|(n, kept, _)| *n == number && now.saturating_duration_since(*kept) < TRIAL_KEPT)?;
        Some(self.trials.remove(at).2)
    }
}

impl Vergil {
    /// The event rules read again (an edit, a start): one that can't be read is left out and said, the others stay.
    pub(super) fn rules_reload(&mut self, cx: &Cx<'_>) {
        let (rules, left) = self.db("the event rules", cx.book.event_rules());
        for left in left {
            self.log(Level::Warning, None, "rule", format!("an event rule is left out, the others stay in force: {} (rule {}): {}", left.name, left.id, left.why));
        }
        let ids: Vec<i64> = rules.iter().map(|r| r.id).collect();
        let servers: Vec<i64> = self.servers.keys().copied().collect();
        self.automation.turns.keep(&ids, &servers);
        // The chat triggers' words, each rule's its own entry: whole words, disguises undone as automod's are
        let entries: Vec<Entry> = rules
            .iter()
            .filter_map(|r| match &r.when {
                Trigger::Chat { words, .. } => Some(Entry { id: r.id, words: words.clone(), exceptions: Vec::new() }),
                _ => None,
            })
            .collect();
        self.automation.chat_words = (!entries.is_empty()).then(|| Matcher::new(MatchMode::Chat, entries));
        self.automation.list = rules;
    }

    /// As Vergil starts: each `say_in_turn` carries on with the message it had come to, and each `at` rule's clock
    /// picks up from its last run as kept, so a time due while Huragok was starting again (an update, a keeper's fresh
    /// start) is said late, once, and one said just before isn't said twice.
    pub(super) fn rules_boot(&mut self, cx: &Cx<'_>) {
        // Each say_in_turn carries on where it was (decided 22 December 2026)
        let kept = self.db("the event rules' turns", cx.book.event_rule_turns());
        self.automation.turns.load(kept);
        // The rules' marks and counters carry on across restarts (schema 14)
        let marks = self.db("the rules' marks", cx.book.rule_marks());
        self.automation.marks.load(marks);
        let counters = self.db("the rules' counters", cx.book.rule_counters());
        self.automation.counters.load(counters);
        self.automation.links_since = self.db("the Discord links", cx.book.newest_link()).or(Some(0));
        let at: Vec<i64> = self.automation.list.iter().filter(|r| matches!(r.when, er::Trigger::At { .. })).map(|r| r.id).collect();
        for rule in at {
            if !self.automation.timers.at_known(rule) {
                let last = self.db("the event rules' runs", cx.book.event_rule_last_run(rule, cx.clock.wall));
                self.automation.timers.at_ran(rule, last);
            }
        }
    }

    /// The event rules in force, in their order.
    pub fn event_rules(&self) -> &[EventRule] {
        &self.automation.list
    }

    /// How a server that isn't up came to be so (the service's word, each tick and before its link drops): a stop
    /// made on purpose is never an outage.
    pub fn server_down(&mut self, server: i64, how: Down) {
        self.automation.down.insert(server, how);
    }

    /// A medal a player earned on a server (the service's live medals, Perfection from a game's report).
    pub fn medal(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, medal: &str) {
        self.stamp(cx);
        if self.servers.contains_key(&server) {
            self.rules_hear(cx, server, Heard::Medal { player: Who::new(&id.to_lowercase(), name), medal: medal.to_owned() });
        }
    }

    /// A server's frame rate read (the service's: its console's `health`, a game's frames a second; an empty lobby's
    /// 0 is no reading).
    pub fn frame_rate(&mut self, cx: &Cx<'_>, server: i64, fps: u32) {
        self.stamp(cx);
        if self.servers.contains_key(&server) {
            self.rules_hear(cx, server, Heard::FrameRate(fps));
        }
    }

    /// How a rule's post went (the bot's outbox took it, or why not), handed back by the service.
    pub fn rule_posted(&mut self, cx: &Cx<'_>, run: u64, step: usize, result: Result<(), String>) {
        self.stamp(cx);
        let outcome = match result {
            Ok(()) => "handed to the Discord bot".to_owned(),
            Err(why) => format!("not posted ({why})"),
        };
        self.rule_step_done(cx, run, step, outcome);
    }

    // ---- what the rules hear ---------------------------------------------------------------------------------------

    /// One thing heard about a server: its facts kept (whether or not a rule wants them yet), the rules its moments
    /// fire carried out.
    fn rules_hear(&mut self, cx: &Cx<'_>, server: i64, heard: Heard) {
        let playing = matches!(&heard, Heard::Phase(phase) if phase == "playing");
        let moments = self.automation.watch.entry(server).or_default().hear(heard);
        // The game a counter going back to 0 each game counts in: from its start, or from when it was first seen
        if moments.contains(&Moment::GameStart) || (playing && !self.automation.games.contains_key(&server)) {
            self.automation.games.insert(server, self.clock_wall);
        }
        for moment in moments {
            self.rules_moment(cx, server, &moment);
        }
    }

    /// A moment on a server: the rules it fires.
    pub(super) fn rules_moment(&mut self, cx: &Cx<'_>, server: i64, moment: &Moment) {
        if self.automation.list.is_empty() {
            return;
        }
        let firings = er::fired(&self.automation.list, server, moment);
        self.rules_fire(cx, firings);
    }

    /// A server's console signed in: a new link, whose first phase fires nothing; its vote gate's calls count from 1
    /// again (a new worker), and its file is read again for the gate.
    pub(super) fn rules_connected(&mut self, cx: &Cx<'_>, server: i64) {
        self.automation.watch.entry(server).or_default().link_dropped();
        self.automation.outage.remove(&server);
        self.automation.tally.remove(&server);
        self.automation.gate_calls.retain(|(s, _), _| *s != server);
        let gate = cx.files.vote_gate(server).ok();
        self.automation.gates.insert(server, gate);
    }

    /// Whether a server's `dedicated.toml` has the vote gate on, as last read (none: it couldn't be read). Only read:
    /// the host adds the gate by hand (decided 29 December 2026).
    pub fn vote_gate(&self, server: i64) -> Option<bool> {
        self.automation.gates.get(&server).copied().flatten()
    }

    /// The Superintendent's word on a server (E9's next round: `server_started`, `server_restarted`): fired now if its
    /// console is up, else once it is.
    pub fn rules_server_news(&mut self, cx: &Cx<'_>, server: i64, restarted: bool) {
        self.stamp(cx);
        let moment = if restarted { Moment::ServerRestarted } else { Moment::ServerStarted };
        // A server started again shows no panel
        self.automation.panels.retain(|(s, _), _| *s != server);
        if self.servers.get(&server).is_some_and(|s| s.connected) {
            // What rules with their restart switch on changed goes back first, so the server's own rules see it so
            self.rules_put_back(server);
            self.rules_moment(cx, server, &moment);
        } else if self.servers.contains_key(&server) {
            self.automation.put_back_due.insert(server);
            self.automation.news.entry(server).or_default().push(moment);
        }
    }

    /// The live settings rules with their restart switch on changed on a server, put back as they were before (its
    /// next start or restart: the host, 29 December 2026), each through the version guard. On a server where Vergil is
    /// off, or in a dry run, nothing is sent: the log says so.
    fn rules_put_back(&mut self, server: i64) {
        self.automation.put_back_due.remove(&server);
        let mut due: Vec<(String, Vec<String>)> = self.automation.live_before.iter().filter(|((s, _), _)| *s == server).map(|((_, setting), command)| (setting.clone(), command.clone())).collect();
        self.automation.live_before.retain(|(s, _), _| *s != server);
        // What rules with their switch off set is set again: kept through restarts, the file's value or not
        let kept: Vec<(String, Vec<String>)> = self.automation.live_kept.iter().filter(|((s, _), _)| *s == server).map(|((_, setting), command)| (setting.clone(), command.clone())).collect();
        due.extend(kept);
        if due.is_empty() {
            return;
        }
        due.sort();
        let place = self.server_name(server);
        if self.mode(server) != Mode::On {
            self.log(Level::Info, Some(server), "rule", format!("{place} started again: what rules changed of its live settings isn't put back, as Vergil isn't on there"));
            return;
        }
        let me = self.settings.name.clone();
        for (setting, command) in due {
            let kind = if setting.starts_with("weight") { "weight" } else if setting == "name" { "server_name" } else { setting.as_str() };
            if let Err(why) = self.rules_checked(kind, server) {
                self.log(Level::Warning, Some(server), "rule", format!("{place}'s {setting} isn't put back after its restart: {why}"));
                continue;
            }
            let args: Vec<&str> = command[1..].iter().map(String::as_str).collect();
            let how = if self.automation.live_kept.contains_key(&(server, setting.clone())) { "set again as a rule kept it" } else { "put back as it was before a rule changed it" };
            self.log(Level::Info, Some(server), "rule", format!("{place} started again: its {setting} {how} ({})", command.join(" ")));
            self.send(server, vec![Line::new(&command[0], &args, Some(&me))], None, false, Then::Nothing);
        }
    }

    /// The Project Reclaimer version a server runs, as its console or status.json says it (the service's word, each
    /// tick): an event rule's tier C step goes only to a version it was checked on.
    pub fn server_version(&mut self, server: i64, version: Option<&str>) {
        let now = version.and_then(surfaces::Version::parse);
        if self.automation.versions.get(&server).copied() != now {
            // Said again, should the new version not be checked either
            self.automation.unheard.retain(|(s, _)| *s != server);
        }
        match now {
            Some(version) => {
                self.automation.versions.insert(server, version);
            }
            None => {
                self.automation.versions.remove(&server);
            }
        }
    }

    /// Whether a tier C step goes to a server: its version checked (D31), or why not.
    pub(super) fn rules_checked(&self, kind: &str, server: i64) -> Result<(), String> {
        er::checked::guard(kind, self.automation.versions.get(&server).copied(), &self.server_name(server))
    }

    /// An update waits for a server's game to end (a Project Reclaimer release or a mod's): `update_waiting`.
    pub fn rules_update_waiting(&mut self, cx: &Cx<'_>, server: i64) {
        self.stamp(cx);
        if self.servers.contains_key(&server) {
            self.rules_moment(cx, server, &Moment::UpdateWaiting);
        }
    }

    /// A server's console is up and its players read: the Superintendent's word held for it, fired.
    pub(super) fn rules_news_due(&mut self, cx: &Cx<'_>, server: i64) {
        if self.automation.put_back_due.contains(&server) {
            self.rules_put_back(server);
        }
        for moment in self.automation.news.remove(&server).unwrap_or_default() {
            self.rules_moment(cx, server, &moment);
        }
    }

    /// A server's console dropped: what only the link knew goes; unless the stop was meant, its outage starts now.
    pub(super) fn rules_disconnected(&mut self, server: i64) {
        self.automation.watch.entry(server).or_default().link_dropped();
        self.automation.tally.remove(&server);
        if self.automation.down.get(&server).copied().unwrap_or_default() != Down::OnPurpose {
            let wall = self.clock_wall;
            self.automation.outage.entry(server).or_insert(wall);
        }
    }

    /// A server forgotten.
    pub(super) fn rules_gone(&mut self, server: i64) {
        self.automation.watch.remove(&server);
        self.automation.outage.remove(&server);
        self.automation.down.remove(&server);
        self.automation.tally.remove(&server);
        self.automation.playing.remove(&server);
        self.automation.chat.forget(server);
        self.automation.games.remove(&server);
        self.automation.news.remove(&server);
        self.automation.teams_seen.retain(|(s, _), _| *s != server);
        self.automation.on_for_said.retain(|(s, _, _)| *s != server);
        self.automation.next.remove(&server);
        self.automation.weights.remove(&server);
        self.automation.gate_calls.retain(|(s, _), _| *s != server);
        self.automation.live_before.retain(|(s, _), _| *s != server);
        self.automation.live_kept.retain(|(s, _), _| *s != server);
        self.automation.put_back_due.remove(&server);
        self.automation.gates.remove(&server);
        self.automation.panels.retain(|(s, _), _| *s != server);
        self.automation.unheard.retain(|(s, _)| *s != server);
    }

    /// How many are on a server now, once its players have been read on this link (a join or a leave moves it).
    pub(super) fn rules_count(&mut self, cx: &Cx<'_>, server: i64) {
        let known = self.automation.watch.get(&server).is_some_and(|w| w.count.is_some());
        let Some(players) = self.servers.get(&server).map(|s| s.players.len() as u32) else { return };
        if known {
            self.rules_hear(cx, server, Heard::Count { players, slots: None });
        }
    }

    /// A player's join recorded with their name (0.10 names a player a few seconds after they join), with what it was
    /// to Huragok: their first visit, how long they'd been away, a name they've never used here.
    pub(super) fn rules_join(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, came: JoinFacts) {
        let who = Who::new(id, name);
        self.rules_hear(cx, server, Heard::Join(who.clone()));
        if came.first {
            self.rules_moment(cx, server, &Moment::FirstJoin(who));
            return;
        }
        if let Some(days) = came.away_days.filter(|d| *d >= 1) {
            self.rules_moment(cx, server, &Moment::BackAfter { player: who.clone(), days });
        }
        if came.new_name {
            self.rules_moment(cx, server, &Moment::NewName(who));
        }
    }

    /// A player's chat line, for the chat triggers (never a strike: word rules stay moderation's). A command
    /// (`!word`) isn't chat here.
    pub(super) fn rules_chat(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, channel: &str, text: &str) {
        let Some(matcher) = &self.automation.chat_words else { return };
        let mut hits: Vec<(i64, String)> = Vec::new();
        for hit in matcher.find(text) {
            if !hits.iter().any(|(rule, _)| *rule == hit.rule) {
                hits.push((hit.rule, hit.word.trim_matches('*').to_owned()));
            }
        }
        if !hits.is_empty() {
            self.rules_moment(cx, server, &Moment::Chat { player: Who::new(id, name), channel: channel.to_lowercase(), hits });
        }
    }

    /// The anti-cheat's report on a player (its `cheat` event).
    fn rules_cheat(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        let id = text_of(data, "id").to_lowercase();
        if id.is_empty() {
            return;
        }
        let name = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id)).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| text_of(data, "name"));
        let detail = [text_of(data, "action"), text_of(data, "category"), text_of(data, "detail")].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(": ");
        self.rules_moment(cx, server, &Moment::Cheat { player: Who::new(&id, &name), detail });
    }

    /// A player's call held at a server's vote gate (R10): the rules on `vote_gate` fire, then, if none of them
    /// answered it, Huragok lets it through at once (the gate would otherwise keep it up to 5 s, then do as the file's
    /// `default_allow` says). Where Vergil is off or in a dry run nothing is sent, and the server's own default decides.
    fn rules_vote_gate(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        let Some(call) = number_of(data.get("call")).map(u64::from) else { return };
        let who = |key: &str| -> Option<Who> {
            let entry = data.get(key)?.as_object()?;
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
            (!id.is_empty() || !name.is_empty()).then(|| Who::new(&id, &name))
        };
        let caller = who("caller").unwrap_or_default();
        let moment = Moment::VoteGate { caller, kind: text_of(data, "kind").to_lowercase(), target: who("target"), call };
        self.rules_moment(cx, server, &moment);
        if self.automation.gate_calls.contains_key(&(server, call)) || self.mode(server) != Mode::On || !self.servers.get(&server).is_some_and(|s| s.connected) {
            return;
        }
        if let Err(why) = self.rules_checked("allow_vote", server) {
            self.log(Level::Debug, Some(server), "rule", format!("call {call} at the vote gate isn't let through at once ({why}): the server's own default decides"));
            return;
        }
        self.automation.gate_calls.insert((server, call), (cx.clock.mono, "Huragok, as no rule answered it".to_owned()));
        let me = self.settings.name.clone();
        self.send(server, vec![Line::new("votegate", &[&call.to_string(), "allow"], Some(&me))], None, false, Then::Nothing);
    }

    /// Whether a trigger behind the version guard (bots, panels) is read from a server now: only when a rule that's on
    /// wants it there, and only on a version it was checked on; else its rules don't fire there, said in the log once
    /// (until the server's version changes).
    fn rules_hears(&mut self, kind: &'static str, server: i64) -> bool {
        if !self.automation.list.iter().any(|r| r.on && r.when.kind() == kind && r.servers.takes(server)) {
            return false;
        }
        match er::checked::heard(kind, self.automation.versions.get(&server).copied(), &self.server_name(server)) {
            Ok(()) => true,
            Err(why) => {
                if self.automation.unheard.insert((server, kind)) {
                    self.log(Level::Warning, Some(server), "rule", why);
                }
                false
            }
        }
    }

    /// A bot came or went (`bot_join`, `bot_leave`): never a player, so its rules have none.
    fn rules_bot(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        let kind = if name == "bot_join" { "bot_join" } else { "bot_leave" };
        if !self.rules_hears(kind, server) {
            return;
        }
        let bot = Who::new(&text_of(data, "id").to_lowercase(), text_of(data, "name").trim());
        if bot.id.is_empty() && bot.name.is_empty() {
            return;
        }
        let moment = if kind == "bot_join" { Moment::BotJoin { bot } } else { Moment::BotLeave { bot, reason: Some(text_of(data, "reason")).filter(|r| !r.trim().is_empty()) } };
        self.rules_moment(cx, server, &moment);
    }

    /// A press on a panel's button (its `panel_press` event). **Its fields are assumed** (0.10.15 docs only, 29 December
    /// 2026: `RCON.md` and `help panel` name the event, nothing says its fields, and nothing headless can press a panel,
    /// `design/event-rules-bots-panels.md` Q6), so they're read tolerantly until the session with the host presses one
    /// and confirms them (Q7): [`press_of`].
    fn rules_panel_press(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        if !self.rules_hears("panel_press", server) {
            return;
        }
        let Some(press) = press_of(data) else { return };
        // The presser by ID, else by a name one player on has
        let on = self.servers.get(&server).map(|s| s.players.values().map(|p| (p.id.clone(), p.name.clone())).collect::<Vec<_>>()).unwrap_or_default();
        let (id, name) = match (press.id.as_str(), press.name.as_str()) {
            ("", "") => (String::new(), String::new()),
            ("", name) => match on.iter().filter(|(_, n)| n.eq_ignore_ascii_case(name)).collect::<Vec<_>>().as_slice() {
                [(id, n)] => (id.clone(), n.clone()),
                _ => (String::new(), name.to_owned()),
            },
            (id, name) => (id.to_owned(), on.iter().find(|(p, _)| p == id).map(|(_, n)| n.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| name.to_owned())),
        };
        let button = match press.button {
            Pressed::Label(label) => label,
            Pressed::Place(place) => self
                .automation
                .panels
                .get(&(server, press.panel.to_lowercase()))
                .and_then(|labels| labels.get(place).cloned())
                .unwrap_or_else(|| format!("button {}", place + 1)),
        };
        self.rules_moment(cx, server, &Moment::PanelPress { player: Who::new(&id, &name), panel: press.panel, button });
    }

    /// A player gone.
    pub(super) fn rules_leave(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str) {
        if let Some(tally) = self.automation.tally.get_mut(&server) {
            tally.remove(id);
        }
        self.automation.teams_seen.remove(&(server, id.to_owned()));
        self.automation.on_for_said.retain(|(s, p, _)| !(*s == server && p == id));
        self.rules_hear(cx, server, Heard::Leave(Who::new(id, name)));
        self.rules_count(cx, server);
    }

    /// A `players` reply: each one's tally this game, then the count and the slots.
    pub(super) fn rules_players(&mut self, cx: &Cx<'_>, server: i64, data: &Value) {
        let mut tally = HashMap::new();
        let mut teams: Vec<(String, String, String)> = Vec::new();
        for entry in data.get("players").and_then(Value::as_array).into_iter().flatten() {
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
            if id.is_empty() {
                continue;
            }
            let count = |key: &str| number_of(entry.get(key)).unwrap_or(0);
            tally.insert(id.clone(), Tally { kills: count("kills"), deaths: count("deaths"), betrayals: count("betrayals"), suicides: count("suicides") });
            if let Some(team) = entry.get("team").and_then(Value::as_str).map(str::to_lowercase).filter(|t| !t.is_empty()) {
                let name = entry.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                teams.push((id, name, team));
            }
        }
        for (id, numbers) in &tally {
            if numbers.kills > 0 {
                self.rules_hear(cx, server, Heard::Tally { id: id.clone(), kills: numbers.kills });
            }
        }
        self.automation.tally.insert(server, tally);
        // A team that isn't the one last read is a team changed (the first read of each player only knows it)
        for (id, name, team) in teams {
            let before = self.automation.teams_seen.insert((server, id.clone()), team.clone());
            if let Some(from) = before.filter(|from| *from != team) {
                self.rules_moment(cx, server, &Moment::TeamChanged { player: Who::new(&id, &name), from, to: team });
            }
        }
        let slots = number_of(data.get("max_players"));
        let Some(players) = self.servers.get(&server).map(|s| s.players.len() as u32) else { return };
        self.rules_hear(cx, server, Heard::Count { players, slots });
        if let Some(scores) = scores_of(data) {
            self.rules_hear(cx, server, Heard::Scores(scores));
        }
    }

    /// What a server's `status` says: its slots, what it plays, where its game is. `phase` and `server_phase`: whether
    /// its phase (with what it plays) and its server phase are taken, none heard since it was asked.
    pub(super) fn rules_status(&mut self, cx: &Cx<'_>, server: i64, status: &Value, phase: bool, server_phase: bool) {
        if let Some(slots) = number_of(status.get("max_players")) {
            self.automation.watch.entry(server).or_default().slots = Some(slots);
        }
        let word = |key: &str| status.get(key).and_then(Value::as_str).map(str::to_owned);
        // A phase event since it was asked says where the game is now, and what it plays
        if phase {
            if let (Some(map), Some(mode)) = (word("map"), word("mode")) {
                self.automation.playing.insert(server, (map, mode));
            }
            if let Some(phase) = word("phase") {
                self.rules_hear(cx, server, Heard::Phase(phase));
            }
        }
        if let Some(phase) = word("server_phase").filter(|_| server_phase) {
            self.rules_hear(cx, server, Heard::ServerPhase(phase));
        }
        // What's next (R11), the playlist's weights (R13) and the teams' scores (R6)
        match next_of(status) {
            Some(next) => {
                self.automation.next.insert(server, next);
            }
            None => {
                self.automation.next.remove(&server);
            }
        }
        if let Some(weights) = status.get("weights").filter(|w| w.is_object()) {
            self.automation.weights.insert(server, weights.clone());
        }
        if let Some(scores) = scores_of(status) {
            self.rules_hear(cx, server, Heard::Scores(scores));
        }
    }

    /// One of a server's console events, as the rules hear it: a game's phase, a ballot, a vote called, a kill.
    pub(super) fn rules_event(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        match name {
            "phase" => {
                let (map, mode) = (text_of(data, "map"), text_of(data, "mode"));
                if !map.is_empty() || !mode.is_empty() {
                    self.automation.playing.insert(server, (map, mode));
                }
                let phase = text_of(data, "phase");
                if !phase.is_empty() {
                    self.rules_hear(cx, server, Heard::Phase(phase));
                }
            }
            "server_phase" => {
                let phase = text_of(data, "phase");
                if !phase.is_empty() {
                    self.rules_hear(cx, server, Heard::ServerPhase(phase));
                }
            }
            // 0.10.15: `{caller, state: "passed" | "failed" | "cancelled", subject}` (R4)
            "vote" if er::VoteEnd::parse(&text_of(data, "state")).is_some() => {
                let Some(state) = er::VoteEnd::parse(&text_of(data, "state")) else { return };
                let caller = text_of(data, "caller");
                let subject = text_of(data, "subject");
                let (first, rest) = subject.trim().split_once(char::is_whitespace).unwrap_or((subject.trim(), ""));
                let who = match self.named_in_vote(server, &caller).as_slice() {
                    [(id, name)] => Who::new(id, name),
                    _ => Who::new("", caller.trim()),
                };
                let moment = Moment::VoteEnded { caller: who, subject: first.to_lowercase(), target: rest.trim().to_owned(), state };
                self.rules_moment(cx, server, &moment);
            }
            // R10: `{call, caller: {id, name}, kind, target: {id, name}}`, both by player ID
            "vote_gate" => self.rules_vote_gate(cx, server, data),
            "refused" => {
                let id = text_of(data, "id").to_lowercase();
                if id.is_empty() {
                    return;
                }
                let name = Some(text_of(data, "name")).filter(|n| !n.is_empty()).or_else(|| self.db("a player", cx.book.player(&id)).map(|p| p.name)).unwrap_or_default();
                self.rules_moment(cx, server, &Moment::Refused { player: Who::new(&id, &name), reason: text_of(data, "reason") });
            }
            // A decided poll's `winner` is the 0-based place in `answers` of the answer that won (each `{answer,
            // picks}`), null when nobody picked (checked on 0.10.15, 29 December 2026, with real picks:
            // `design/event-rules-bots-panels.md`, Q6). A name or an `{answer}` in its place is read too.
            "poll" if text_of(data, "state") == "decided" => {
                let answer_of = |w: &Value| match w {
                    Value::String(w) => Some(w.trim().to_owned()),
                    Value::Object(w) => w.get("answer").and_then(Value::as_str).map(|w| w.trim().to_owned()),
                    _ => None,
                };
                let winner = match data.get("winner") {
                    Some(Value::Number(place)) => place
                        .as_u64()
                        .and_then(|place| data.get("answers").and_then(Value::as_array).and_then(|answers| answers.get(usize::try_from(place).ok()?)))
                        .and_then(answer_of),
                    Some(w) => answer_of(w),
                    None => None,
                }
                .filter(|w| !w.is_empty());
                self.rules_moment(cx, server, &Moment::PollDecided { question: text_of(data, "question"), winner });
            }
            // 0.10.12: `{caller, state: "called", subject: "kick <name>"}`: the caller is the player (P21)
            "vote" if text_of(data, "state") == "called" => {
                let caller = text_of(data, "caller");
                let subject = text_of(data, "subject");
                let (first, rest) = subject.trim().split_once(char::is_whitespace).unwrap_or((subject.trim(), ""));
                let who = match self.named_in_vote(server, &caller).as_slice() {
                    [(id, name)] => Who::new(id, name),
                    _ => Who::new("", caller.trim()),
                };
                self.rules_hear(cx, server, Heard::Vote { caller: who, subject: first.to_lowercase(), target: rest.trim().to_owned() });
            }
            "cheat" => self.rules_cheat(cx, server, data),
            // 0.10.15: `bot_join {id, name}`, `bot_leave {id, name, reason?}` (seen with a real bot, 29 December 2026)
            "bot_join" | "bot_leave" => self.rules_bot(cx, server, name, data),
            "panel_press" => self.rules_panel_press(cx, server, data),
            // Named through `players`' engine numbers, as the findings lane names them
            "kill" => {
                let engines = self.servers.get(&server).map(|s| s.engines.clone()).unwrap_or_default();
                let engine = |key: &str| match data.get(key) {
                    Some(Value::String(text)) => text.trim().to_owned(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let (killer, victim) = (engines.get(&engine("killer")).cloned(), engines.get(&engine("victim")).cloned());
                let team_kill = match (&killer, &victim) {
                    (Some(k), Some(v)) => k.team.is_some() && k.team == v.team && !(k.id == v.id && k.name == v.name),
                    _ => false,
                };
                let who = |p: &crate::findings::InGame| Who::new(&p.id, &p.name);
                let heard = Heard::Kill { killer: killer.as_ref().map(who), victim: victim.as_ref().map(who).unwrap_or_default(), team_kill };
                self.rules_hear(cx, server, heard);
            }
            _ => {}
        }
    }

    // ---- firing ----------------------------------------------------------------------------------------------------

    /// Every server as the conditions and the planner see them now.
    fn rules_servers(&mut self, cx: &Cx<'_>) -> Vec<ServerNow> {
        /// A server's id, name, link, who's on (player ID, name, the server's own admin flag), its teams and its phase.
        type View = (i64, String, bool, Vec<(String, String, bool)>, Option<crate::balance::Counts>, Option<String>);
        let views: Vec<View> = self
            .servers
            .values()
            .map(|s| {
                let teams = crate::balance::counts_of(s.players.values().map(|p| p.team.as_deref()));
                (s.id, s.name.clone(), s.connected, s.players.values().map(|p| (p.id.clone(), p.name.clone(), p.admin)).collect(), teams, s.server_phase.clone())
            })
            .collect();
        let mut out = Vec::new();
        for (id, name, up, players, teams, phase) in views {
            let (count, slots, fps) = self.automation.watch.get(&id).map_or((None, None, None), |w| (w.count, w.slots, w.fps));
            let (map, mode) = self.automation.playing.get(&id).cloned().unwrap_or_default();
            let mut on = Vec::new();
            if up {
                for (player, name, admin) in players {
                    let rank = self.rank(cx, &player);
                    on.push(OnNow { id: player, name, rank, admin });
                }
            }
            let scores = self.automation.watch.get(&id).and_then(|w| w.scores.clone());
            out.push(ServerNow {
                id,
                name,
                up,
                count: if up { count } else { None },
                slots,
                fps,
                map,
                mode,
                on,
                teams: if up { teams } else { None },
                phase: if up { phase } else { None },
                game: self.automation.games.get(&id).copied(),
                scores: if up { scores } else { None },
                next: if up { self.automation.next.get(&id).cloned() } else { None },
            });
        }
        out
    }

    /// A rule's zone: its own, else this machine's (P22).
    fn rules_zone(rule: &EventRule) -> TimeZone {
        rule.zone.as_deref().and_then(|zone| TimeZone::get(zone).ok()).unwrap_or_else(TimeZone::system)
    }

    /// The trigger's player's facts, as the conditions about them read them: from the server now (their name, team,
    /// alive, muted) and from Huragok's records (visits, first seen, a Discord link, strikes in force), with their
    /// numbers this game.
    fn rules_player_now(&mut self, cx: &Cx<'_>, server: i64, id: &str) -> Option<PlayerNow> {
        if id.is_empty() {
            return None;
        }
        let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id)).cloned();
        let row = self.db("a player", cx.book.player(id));
        let key = row.as_ref().map(|r| r.key);
        let linked = match key {
            Some(key) => self.db("a Discord link", cx.book.is_linked(key)),
            None => false,
        };
        let strikes = match key {
            Some(key) => self.db("their strikes", cx.book.strikes_in_force(key, cx.clock.wall)),
            None => 0,
        };
        // The server's count, with a kill heard since it was read
        let counted = self.automation.watch.get(&server).and_then(|w| w.kills_of(id)).unwrap_or(0);
        let tally = match self.automation.tally.get(&server).and_then(|t| t.get(id)).copied() {
            Some(t) => Some(Tally { kills: t.kills.max(counted), ..t }),
            None => (counted > 0).then_some(Tally { kills: counted, ..Tally::default() }),
        };
        let visits = row.as_ref().map_or(0, |r| r.visits);
        Some(PlayerNow {
            id: id.to_owned(),
            name: on.as_ref().map(|p| p.name.clone()).filter(|n| !n.is_empty()).or_else(|| row.as_ref().map(|r| r.name.clone())).unwrap_or_default(),
            visits,
            first_seen: row.as_ref().map(|r| r.first_seen),
            first_visit: visits == 1,
            linked,
            team: on.as_ref().and_then(|p| p.team.clone()),
            alive: on.as_ref().and_then(|p| p.alive),
            muted: on.as_ref().is_some_and(|p| p.muted),
            strikes,
            tally,
            tag: on.as_ref().and_then(|p| p.service_tag.clone()),
            device: on.as_ref().and_then(|p| p.device.clone()),
        })
    }

    /// A vote's target, found on its server by the name the vote gives: one player by that name, their ID and rank. Two
    /// players sharing it, or nobody, is none (R15: a kick vote names its target by name alone on 0.10.12).
    fn rules_target(&mut self, cx: &Cx<'_>, firing: &Firing) -> Option<(String, Rank, String)> {
        // The vote gate names its target by player ID (R10)
        if let Some(id) = firing.target_id.clone() {
            let rank = self.rank(cx, &id);
            let name = self.servers.get(&firing.server).and_then(|s| s.players.values().find(|p| p.id == id)).map(|p| p.name.clone()).filter(|n| !n.is_empty());
            return Some((id, rank, name.or_else(|| firing.target.clone()).unwrap_or_default()));
        }
        let name = firing.target.as_deref().map(str::trim).filter(|n| !n.is_empty())?;
        match self.named_in_vote(firing.server, name).as_slice() {
            [(id, name)] => {
                let (id, name) = (id.clone(), name.clone());
                let rank = self.rank(cx, &id);
                Some((id, rank, name))
            }
            _ => None,
        }
    }

    /// A seed for a firing's rolls (`chance`, `say_random`): fresh each time.
    fn rules_seed(firing: &Firing, wall: i64) -> u64 {
        use std::hash::BuildHasher;
        std::collections::hash_map::RandomState::new().hash_one((firing.rule, firing.server, firing.player_id(), wall))
    }

    /// Firings: every one's conditions judged first, as things were when the moment came (decided 29 December 2026,
    /// the plan's call 10: a rule that records a mark never trips one checking for it on the same event), and its
    /// limits read from the runs; then each is planned and carried out, in the list's order. A firing whose conditions
    /// don't hold runs its rule's OTHERWISE steps, if it has any, under the same limits. A server where Vergil is off
    /// runs none.
    fn rules_fire(&mut self, cx: &Cx<'_>, firings: Vec<Firing>) {
        if firings.is_empty() {
            return;
        }
        let servers = self.rules_servers(cx);
        let defs: Vec<er::Counter> = self.automation.list.iter().flat_map(|r| er::counters_of(r).into_iter().cloned()).collect();
        /// A firing to start: its rule, the firing, how, its steps planned and in words, and whether they're OTHERWISE's.
        type Start = (EventRule, Firing, RunHow, Vec<Planned>, Vec<String>, bool);
        let mut starts: Vec<Start> = Vec::new();
        for mut firing in firings {
            let Some(rule) = self.automation.list.iter().find(|r| r.id == firing.rule && r.on).cloned() else { continue };
            let mode = self.mode(firing.server);
            if mode == Mode::Off {
                continue;
            }
            let last = self.db("the event rules' runs", cx.book.event_rule_last_fired(rule.id, firing.server, firing.player_id(), cx.clock.wall));
            let in_hour = self.db("the event rules' runs", cx.book.event_rule_fired_since(rule.id, firing.server, cx.clock.wall - 3600, cx.clock.wall));
            let held = er::timers::held(&rule, last, in_hour, cx.clock.wall).is_some();
            let player_id = firing.player.as_ref().map(|p| p.id.clone()).filter(|id| !id.is_empty());
            let player_rank = match &player_id {
                Some(id) => self.rank(cx, id),
                None => Rank::Player,
            };
            let player = match &player_id {
                Some(id) => self.rules_player_now(cx, firing.server, id),
                None => None,
            };
            // A vote's target found: `{target}` is their name, without the tag 0.10.15 adds (R15)
            let target = self.rules_target(cx, &firing).map(|(id, rank, name)| {
                if !name.is_empty() {
                    firing.target = Some(name);
                }
                (id, rank)
            });
            let mut world = World::new(&servers, cx.clock.wall, Vergil::rules_zone(&rule), Vergil::rules_seed(&firing, cx.clock.wall));
            world.player_tally = player.as_ref().and_then(|p| p.tally).map(|t| (t.kills, t.deaths));
            world.player_rank = player_rank;
            world.player = player;
            world.target = target;
            world.marks = Some(&self.automation.marks);
            world.counters = Some(&self.automation.counters);
            world.counter_defs = defs.clone();
            let holds = er::first_failing(&rule.only_if, &firing, &world).is_none();
            // Held back by its conditions with nothing to do otherwise, or by its limits: nothing happens
            if (!holds && rule.otherwise.is_empty()) || held {
                continue;
            }
            let steps = if holds { er::plan(&rule, &firing, &world, &mut self.automation.turns) } else { er::plan::plan_otherwise(&rule, &firing, &world, &mut self.automation.turns) };
            let words: Vec<String> = steps.iter().map(|s| s.words(&world)).collect();
            drop(world);
            for (rule, step, server, next) in self.automation.turns.take_moved() {
                let kept = cx.book.set_event_rule_turn(rule, step, server, next);
                self.db("an event rule's turn", kept);
            }
            let how = if mode == Mode::DryRun { RunHow::Dry } else { RunHow::Ran };
            starts.push((rule, firing, how, steps, words, !holds));
        }
        for (rule, firing, how, steps, words, otherwise) in starts {
            if !otherwise && matches!(rule.when, er::Trigger::Down { .. }) {
                self.automation.timers.said_outage(firing.server); // its `back` rules say it's back, once it is
            }
            self.rule_start(cx, &rule, &firing, how, steps, words, otherwise);
        }
    }

    /// A run started: its row kept as it fires (the limits read it), then its steps carried out from the first.
    #[allow(clippy::too_many_arguments)] // a run's parts
    fn rule_start(&mut self, cx: &Cx<'_>, rule: &EventRule, firing: &Firing, how: RunHow, steps: Vec<Planned>, words: Vec<String>, otherwise: bool) {
        let row = RunRow {
            time: cx.clock.wall,
            rule: rule.id,
            name: rule.name.clone(),
            server: Some(firing.server),
            player: firing.player_id().to_owned(),
            how,
            result: "under way".to_owned(),
        };
        let row = self.db("an event rule's run", cx.book.add_event_rule_run(&row));
        self.automation.next_run += 1;
        let key = self.automation.next_run;
        let count = steps.len();
        self.automation.runs.insert(
            key,
            Run {
                row,
                rule: rule.id,
                otherwise,
                name: rule.name.clone(),
                server: firing.server,
                player: firing.player.clone(),
                dry: how == RunHow::Dry,
                steps,
                words,
                outcomes: vec![None; count],
                next: 0,
                resume: None,
                started: cx.clock.mono,
            },
        );
        self.rule_go(cx, key);
    }

    // ---- the dry run asked for by hand (stage 5) -------------------------------------------------------------------

    /// A rule's dry run on a server whose console is connected (`design/oni-rcon/07` §14): its trigger made up
    /// ([`er::plan::made_up`]), its conditions, cooldown and most an hour left aside, its steps planned with the
    /// servers as they are (who's on and their ranks, what plays, which message of a `say_in_turn` is next, nothing
    /// moved on), each said in full. Nothing is sent or kept; [`Vergil::rule_trial_send`] carries out exactly these.
    pub fn rule_trial(&mut self, cx: &Cx<'_>, rule: i64, server: i64) -> Result<Trial, String> {
        self.stamp(cx);
        let Some(rule) = self.automation.list.iter().find(|r| r.id == rule).cloned() else {
            return Err(format!("there's no event rule {rule} in force"));
        };
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            return Err(format!("{}'s console isn't connected: a dry run needs who's on and what it plays", self.server_name(server)));
        }
        let (firing, fps) = er::plan::made_up(&rule, server);
        let mut servers = self.rules_servers(cx);
        if let (Some(fps), Some(here)) = (fps, servers.iter_mut().find(|s| s.id == server)) {
            here.fps = Some(fps);
        }
        let hit = self.rules_would_hit(cx, &rule, &firing, &servers);
        let defs: Vec<er::Counter> = self.automation.list.iter().flat_map(|r| er::counters_of(r).into_iter().cloned()).collect();
        let mut world = World::new(&servers, cx.clock.wall, Vergil::rules_zone(&rule), Vergil::rules_seed(&firing, cx.clock.wall));
        world.marks = Some(&self.automation.marks);
        world.counters = Some(&self.automation.counters);
        world.counter_defs = defs;
        let mut turns = self.automation.turns.clone();
        let steps = er::plan(&rule, &firing, &world, &mut turns);
        let words = steps.iter().map(|s| s.words(&world)).collect();
        let mut said: Vec<String> = steps.iter().map(|s| s.told(&world)).collect();
        if said.is_empty() {
            said.push("nobody it would tell".to_owned());
        }
        if !rule.otherwise.is_empty() {
            let otherwise = er::plan::plan_otherwise(&rule, &firing, &world, &mut turns);
            said.extend(otherwise.iter().map(|s| format!("OTHERWISE {}", s.told(&world))));
        }
        drop(world);
        said.extend(hit);
        Ok(Trial { rule: rule.id, name: rule.name.clone(), server, firing, steps, words, said })
    }

    /// For a rule that kicks, mutes or moves a player (safety 4): who on that server now its conditions would pick
    /// out, as if each of them had set it off, and staff it never touches. Nothing for another rule.
    fn rules_would_hit(&mut self, cx: &Cx<'_>, rule: &EventRule, firing: &Firing, servers: &[ServerNow]) -> Vec<String> {
        let acts = rule.then.iter().chain(&rule.otherwise).filter(|s| s.acts_on_player()).map(|s| s.kind()).collect::<Vec<_>>();
        if acts.is_empty() {
            return Vec::new();
        }
        let on: Vec<OnNow> = servers.iter().find(|s| s.id == firing.server).map(|s| s.on.clone()).unwrap_or_default();
        let (mut hit, mut spared, mut staff) = (Vec::new(), Vec::new(), Vec::new());
        for player in on {
            let firing = Firing { player: Some(Who::new(&player.id, &player.name)), ..firing.clone() };
            let facts = self.rules_player_now(cx, firing.server, &player.id);
            let mut world = World::new(servers, cx.clock.wall, Vergil::rules_zone(rule), Vergil::rules_seed(&firing, cx.clock.wall));
            world.player_rank = player.rank;
            world.player_tally = facts.as_ref().and_then(|p| p.tally).map(|t| (t.kills, t.deaths));
            world.player = facts;
            world.marks = Some(&self.automation.marks);
            world.counters = Some(&self.automation.counters);
            let holds = er::first_failing(&rule.only_if, &firing, &world).is_none();
            let shown = if player.name.trim().is_empty() { player.id.chars().take(8).collect() } else { player.name.clone() };
            match (holds, player.staff()) {
                (true, true) => staff.push(shown),
                (true, false) => hit.push(shown),
                (false, _) => spared.push(shown),
            }
        }
        let place = self.server_name(firing.server);
        let what = acts.join(", ");
        let mut said = vec![if hit.is_empty() {
            format!("its {what} would hit nobody on {place} now")
        } else {
            format!("its {what} would hit these on {place} now: {}", hit.join(", "))
        }];
        if !staff.is_empty() {
            said.push(format!("staff its conditions pick out, whom a rule never touches: {}", staff.join(", ")));
        }
        if !spared.is_empty() && !rule.otherwise.is_empty() {
            said.push(format!("its OTHERWISE steps would run for: {}", spared.join(", ")));
        }
        said
    }

    /// A dry run's steps sent for real, exactly as planned, through the usual limits (the chat limit, each server's
    /// Vergil mode, the bot's outbox): a run of its own, kept as `test`, which never counts toward the rule's cooldown
    /// or its most an hour. A rule gone since is said and nothing is sent.
    pub fn rule_trial_send(&mut self, cx: &Cx<'_>, trial: Trial) -> Result<(), String> {
        self.stamp(cx);
        let Some(rule) = self.automation.list.iter().find(|r| r.id == trial.rule).cloned() else {
            return Err(format!("there's no event rule {} in force any more: nothing was sent", trial.rule));
        };
        let place = self.server_name(trial.server);
        self.log(Level::Info, Some(trial.server), "rule", format!("rule {} sent for real from its dry run on {place}", trial.name));
        self.rule_start(cx, &rule, &trial.firing, RunHow::Test, trial.steps, trial.words, false);
        Ok(())
    }

    /// Whether a step for a server goes now: `Ok(true)` only recorded (a dry run), `Ok(false)` sent, or why not.
    fn rule_gate(&mut self, cx: &Cx<'_>, dry: bool, server: i64, chat: bool) -> Result<bool, String> {
        let name = self.server_name(server);
        if !self.servers.contains_key(&server) {
            return Err(format!("skipped: Huragok has no {name}"));
        }
        match self.mode(server) {
            Mode::Off => return Err(format!("skipped: Vergil is off on {name}")),
            Mode::DryRun => return Ok(true),
            Mode::On if dry => return Ok(true),
            Mode::On => {}
        }
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            return Err(format!("skipped: {name}'s console isn't connected"));
        }
        if chat && !self.automation.chat.take(server, cx.clock.mono) {
            return Err(format!("skipped: the chat limit ({} lines a minute on {name})", er::plan::CHAT_MOST));
        }
        Ok(false)
    }

    /// A run's steps carried out in order, from where it is, until a wait or the last.
    fn rule_go(&mut self, cx: &Cx<'_>, key: u64) {
        loop {
            let Some(run) = self.automation.runs.get_mut(&key) else { return };
            if run.next >= run.steps.len() {
                break;
            }
            let index = run.next;
            run.next += 1;
            let (step, dry, name, rule_id, here) = (run.steps[index].clone(), run.dry, run.name.clone(), run.rule, run.server);
            let outcome: Option<String> = match step {
                Planned::Nothing(_) => Some(String::new()),
                Planned::Wait { seconds } => {
                    run.outcomes[index] = Some(String::new());
                    run.resume = Some(cx.clock.mono + Duration::from_secs(u64::from(seconds)));
                    self.rule_write(cx, key);
                    return;
                }
                Planned::Say { server, text } => match self.rule_gate(cx, dry, server, true) {
                    Err(why) => Some(why),
                    Ok(true) => Some("dry run, not sent".to_owned()),
                    Ok(false) => {
                        let lines = crate::tag::wrap(&text, crate::tag::CHAT_LINE).into_iter().map(|line| Line::new("say", &[&line], None)).collect();
                        self.send(server, lines, None, false, Then::Rule { run: key, step: index, action: 0 });
                        None
                    }
                },
                Planned::Tell { server, player, text } => match self.rule_gate(cx, dry, server, true) {
                    Err(why) => Some(why),
                    Ok(true) => Some("dry run, not sent".to_owned()),
                    Ok(false) => {
                        let lines = crate::tag::wrap(&text, crate::tag::CHAT_LINE).into_iter().map(|line| Line::new("tell", &[&player.id, &line], None)).collect();
                        self.send(server, lines, None, false, Then::Rule { run: key, step: index, action: 0 });
                        None
                    }
                },
                Planned::CancelVote { server } => match self.rule_gate(cx, dry, server, false) {
                    Err(why) => Some(why),
                    Ok(true) => Some("dry run, not sent".to_owned()),
                    Ok(false) => {
                        let me = self.settings.name.clone();
                        self.send(server, vec![Line::new("cancelvote", &[], Some(&me))], None, false, Then::Rule { run: key, step: index, action: 0 });
                        None
                    }
                },
                Planned::Shuffle { server } => self.rule_step_shuffle(cx, key, index, dry, server, &name),
                Planned::Move { server, player, team } => self.rule_step_move(cx, key, index, dry, server, &player, &team, &name),
                Planned::Kick { server, player, seconds, reason } => self.rule_step_kick(cx, (key, index), dry, server, &player, seconds, &reason, &name),
                Planned::Mute { server, player, silence, seconds, reason } => {
                    self.rule_step_mute(cx, (key, index), dry, server, &player, (silence, seconds), &reason, &name)
                }
                Planned::Note { player, text } => Some(self.rule_step_note(cx, dry, &player, &text, &name)),
                Planned::Balance { server } => Some(self.rule_step_balance(cx, dry, server, &name)),
                Planned::Voice { server, voice, on, minutes } => Some(self.rule_step_voice(cx, dry, server, voice, on, minutes)),
                Planned::Count { counter, key: which, period, change, player, from_count } => {
                    Some(self.rule_step_count(cx, dry, here, &counter, &which, &period, change, player, from_count))
                }
                Planned::Mark { key: which, seconds } => Some(self.rule_step_mark(cx, dry, which, seconds, rule_id)),
                Planned::Unmark { key: which } => Some(self.rule_step_unmark(cx, dry, &which)),
                Planned::Post { channel, text, template, values } => {
                    if dry {
                        Some("dry run, not posted".to_owned())
                    } else {
                        let server = self.automation.runs.get(&key).map_or(0, |r| r.server);
                        self.out.push(Effect::Post { run: key, step: index, rule: name.clone(), server, channel, text, template, values });
                        None
                    }
                }
                Planned::Coloured { server, text, color } => match self.rule_gate(cx, dry, server, true) {
                    Err(why) => Some(why),
                    Ok(true) => Some("dry run, not sent".to_owned()),
                    Ok(false) => {
                        let lines = crate::tag::wrap(&text, crate::tag::CHAT_LINE).into_iter().map(|line| Line::new("say", &["--color", &color, &line], None)).collect();
                        self.send(server, lines, None, false, Then::RuleSaid { run: key, step: index });
                        None
                    }
                },
                Planned::Console { server, kind, commands, .. } => self.rule_step_console(cx, (key, index), dry, server, kind, &commands),
                Planned::Gate { server, call, allow, reason } => self.rule_step_gate(cx, (key, index), dry, server, (call, allow), &reason, &name),
                Planned::Live { server, kind, setting, command, reset, .. } => self.rule_step_live(cx, (key, index), dry, server, kind, setting, &command, reset),
                Planned::StartVote { server, vote, player } => self.rule_step_start_vote(cx, (key, index), dry, server, &vote, player.as_ref()),
                Planned::Restart { server, after_game } => Some(self.rule_step_restart(cx, dry, server, after_game, &name)),
                Planned::Dm { player, template, values, .. } => self.rule_step_dm(cx, (key, index), dry, here, &player, template, values, &name),
                Planned::Panel { server, kind, id, buttons, command, .. } => self.rule_step_panel(cx, (key, index), dry, server, kind, id, buttons, &command),
            };
            if let Some(outcome) = outcome
                && let Some(run) = self.automation.runs.get_mut(&key)
            {
                run.outcomes[index] = Some(outcome);
            }
        }
        self.rule_finish_if_done(cx, key);
    }

    /// The `shuffle` step: Project Reclaimer's own, only in a lobby or a round, on the ledger as Vergil's (source
    /// `rule`). Never where the server deals its own teams (`auto`) or evens them (`round_balance`): a random shuffle
    /// would undo them, as team balance never crosses them (decided 22 December 2026).
    fn rule_step_shuffle(&mut self, cx: &Cx<'_>, key: u64, index: usize, dry: bool, server: i64, rule: &str) -> Option<String> {
        let only = match self.rule_gate(cx, dry, server, false) {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        if let Some(own) = self.servers.get(&server).and_then(|s| s.own_teams.clone()) {
            let name = self.server_name(server);
            if own.round_balance {
                return Some(format!("skipped: {name} evens its own teams (round_balance in its dedicated.toml)"));
            }
            if own.deals() {
                return Some(format!("skipped: {name} deals its own teams (auto = \"{}\" in its dedicated.toml)", own.auto));
            }
        }
        let stage = self.servers.get(&server).map(|s| Stage::of(s.server_phase.as_deref(), s.phase.as_deref()));
        if !matches!(stage, Some(Stage::Lobby | Stage::Round)) {
            return Some(format!("skipped: {} has no lobby or round under way", self.server_name(server)));
        }
        let action = self.rule_ledger(cx, "shuffle", None, server, &format!("rule: {rule}"), only);
        if only {
            return Some("dry run, only recorded".to_owned());
        }
        let me = self.settings.name.clone();
        self.send(server, vec![Line::new("shuffle", &[], Some(&me))], None, false, Then::Rule { run: key, step: index, action });
        None
    }

    /// The `move_player` step: the console's `team` for the trigger's player, there now, on the ledger as Vergil's.
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_move(&mut self, cx: &Cx<'_>, key: u64, index: usize, dry: bool, server: i64, player: &Who, team: &str, rule: &str) -> Option<String> {
        let only = match self.rule_gate(cx, dry, server, false) {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == player.id)).map(|p| p.name.clone());
        let Some(name) = on else {
            return Some(format!("skipped: they aren't on {} now", self.server_name(server)));
        };
        let name = if name.is_empty() { player.name.clone() } else { name };
        let player_key = self.db("a player", cx.book.player_key(&player.id, &name, cx.clock.wall));
        let colour = er::plan::titled(team);
        let action = self.rule_ledger(cx, "team", (player_key != 0).then_some(player_key), server, &format!("to {colour} team (rule: {rule})"), only);
        if only {
            return Some("dry run, only recorded".to_owned());
        }
        let me = self.settings.name.clone();
        self.send(server, vec![Line::new("team", &[&player.id, team], Some(&me))], None, false, Then::Rule { run: key, step: index, action });
        None
    }

    /// The `kick` and `kick_for` steps: the console's `kick <ID> <time> <reason>` (`0`: nobody kept out), on the ledger
    /// as a rule's (source `rule`, its words "removed by rule …"), its echo marked so the server's own `kick` event is
    /// known as Huragok's and taken for nobody's: no strike, no time kept off, nothing moderation acts on
    /// (`design/event-rules-next.md`). Never on staff (safety 1, asked again as it goes: a rank may have changed).
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_kick(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, player: &Who, seconds: Option<u32>, reason: &str, rule: &str) -> Option<String> {
        let only = match self.rule_gate(cx, dry, server, false) {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        let (name, player_key) = match self.rule_target_on(cx, server, player) {
            Ok(found) => found,
            Err(why) => return Some(why),
        };
        let words = format!("removed by rule “{rule}”: {reason}");
        let action = self.rule_ledger_timed(cx, "kick", (player_key != 0).then_some(player_key), server, &words, only, (seconds.map(i64::from), None));
        if only {
            return Some("dry run, only recorded".to_owned());
        }
        let time = seconds.map_or_else(|| "0".to_owned(), er::parts::seconds_word);
        let me = self.settings.name.clone();
        self.log(Level::Info, Some(server), "rule", format!("rule {rule} kicks {name}: {reason}"));
        let mut lines = vec![Line::new("kick", &[&player.id, &time, reason], Some(&me))];
        // The server counts even a kick that keeps nobody out as a step on its own kick timer (checked on 0.10.15:
        // research R1): a `pardon` sets it back, unless someone else's kick there still counts (the host, 29 December
        // 2026: "pardon when clean"). A timed kick's waits for its time to be up: a pardon now would let them back.
        let clean = !self.db("their kicks", cx.book.kicked_there_since(player_key, server, cx.clock.wall - KICK_STEPS_KEPT));
        match (seconds, clean) {
            (None, true) => lines.push(Line::new("pardon", &[&player.id], Some(&me))),
            (Some(s), true) => self.automation.pardons.push((cx.clock.wall + i64::from(s), server, player.id.clone(), player_key)),
            (_, false) => self.log(
                Level::Info,
                Some(server),
                "rule",
                format!("rule {rule}'s kick of {name} counts on {}'s own kick timer: they were kicked there in the last 24 hours, and a pardon would wipe that", self.server_name(server)),
            ),
        }
        self.send_marked(cx, server, lines, None, false, Then::Rule { run: key, step: index, action });
        None
    }

    /// The `mute` step: the console's `mute <ID> <voice|text|all> [time] <reason>` on this server, on the ledger as a
    /// rule's. Skipped when they're muted there already (the server keeps one mute a player, and a new one replaces
    /// the last: a rule never shortens a moderation mute). Never on staff.
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_mute(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, player: &Who, (silence, seconds): (er::Silence, Option<u32>), reason: &str, rule: &str) -> Option<String> {
        let only = match self.rule_gate(cx, dry, server, false) {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        if self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == player.id)).is_some_and(|p| p.muted) {
            return Some("skipped: they're muted already (a rule never shortens a mute)".to_owned());
        }
        let (name, player_key) = match self.rule_target_on(cx, server, player) {
            Ok(found) => found,
            Err(why) => return Some(why),
        };
        let words = format!("muted by rule “{rule}”: {reason}");
        // What it silences is its evidence: no `mutes` row holds a rule's mute (the readers' audit, 29 December 2026)
        let action = self.rule_ledger_timed(cx, "mute", (player_key != 0).then_some(player_key), server, &words, only, (seconds.map(i64::from), Some(silence.word())));
        if only {
            return Some("dry run, only recorded".to_owned());
        }
        let mut args: Vec<String> = vec![player.id.clone(), silence.word().to_owned()];
        args.extend(seconds.map(er::parts::seconds_word));
        args.push(reason.to_owned());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let me = self.settings.name.clone();
        self.log(Level::Info, Some(server), "rule", format!("rule {rule} mutes {name} ({}): {reason}", silence.word()));
        self.send_marked(cx, server, vec![Line::new("mute", &args, Some(&me))], None, false, Then::Rule { run: key, step: index, action });
        None
    }

    /// Whether a tier C step goes to a server: its kind checked on the version it runs (D31), then Vergil's mode there
    /// and its console ([`Vergil::rule_gate`]): `Ok(true)` only recorded (a dry run), `Ok(false)` sent, or why not.
    fn rule_gate_c(&mut self, cx: &Cx<'_>, dry: bool, server: i64, kind: &str) -> Result<bool, String> {
        self.rules_checked(kind, server)?;
        self.rule_gate(cx, dry, server, false)
    }

    /// A tier C console step (or a poll): its commands in one job, in order, stopping at the first the server refuses (a
    /// `load`'s `endgame` never follows a map it doesn't have); what the server said is the run's (R11: a map or mode
    /// refused, in its own words).
    fn rule_step_console(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, kind: &str, commands: &[Vec<String>]) -> Option<String> {
        match self.rule_gate_c(cx, dry, server, kind) {
            Err(why) => Some(why),
            Ok(true) => Some("dry run, not sent".to_owned()),
            Ok(false) => {
                let me = self.settings.name.clone();
                let lines = commands
                    .iter()
                    .filter(|c| !c.is_empty())
                    .map(|c| {
                        let args: Vec<&str> = c[1..].iter().map(String::as_str).collect();
                        Line::new(&c[0], &args, Some(&me))
                    })
                    .collect();
                self.send(server, lines, None, true, Then::RuleSaid { run: key, step: index });
                None
            }
        }
    }

    /// `panel`, `panel_update` and `panel_hide`: the console's `panel show|update|hide` (behind the version guard, D31;
    /// seen on 0.10.15). What the panel shows of its buttons is kept once the console takes it, for a press that names a
    /// button by its place; a hide forgets it.
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_panel(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, kind: &str, id: String, buttons: Option<Vec<String>>, command: &[String]) -> Option<String> {
        match self.rule_gate_c(cx, dry, server, kind) {
            Err(why) => Some(why),
            Ok(true) => Some("dry run, not sent".to_owned()),
            Ok(false) => {
                let me = self.settings.name.clone();
                let args: Vec<&str> = command[1..].iter().map(String::as_str).collect();
                let then = Then::RulePanel { run: key, step: index, id, buttons, hide: kind == "panel_hide" };
                self.send(server, vec![Line::new(&command[0], &args, Some(&me))], None, false, then);
                None
            }
        }
    }

    /// A panel's answer: what it shows kept (or, hidden, forgotten) once the console took it, then the step's outcome.
    #[allow(clippy::too_many_arguments)] // the answer and what it's for
    pub(super) fn rule_panel_answered(&mut self, cx: &Cx<'_>, server: i64, run: u64, step: usize, id: &str, buttons: Option<Vec<String>>, hide: bool, answers: &[Answer]) {
        if !answers.is_empty() && answers.iter().all(Answer::ok) {
            let slot = (server, id.to_lowercase());
            if hide {
                self.automation.panels.remove(&slot);
            } else if let Some(buttons) = buttons {
                self.automation.panels.insert(slot, buttons);
            } else {
                self.automation.panels.entry(slot).or_default();
            }
        }
        self.rule_answered_with(cx, run, step, 0, answers, true);
    }

    /// `allow_vote` and `deny_vote`: a call at the vote gate answered (`votegate <call> allow|deny [reason]`, R10), once:
    /// a call another rule (or Huragok) answered already is skipped and said.
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_gate(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, (call, allow): (u64, bool), reason: &str, rule: &str) -> Option<String> {
        let kind = if allow { "allow_vote" } else { "deny_vote" };
        let only = match self.rule_gate_c(cx, dry, server, kind) {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        if let Some((_, by)) = self.automation.gate_calls.get(&(server, call)) {
            return Some(format!("skipped: call {call} was answered already, by {by}"));
        }
        if only {
            return Some("dry run, not sent".to_owned());
        }
        self.automation.gate_calls.insert((server, call), (cx.clock.mono, format!("the rule “{rule}”")));
        let me = self.settings.name.clone();
        let call = call.to_string();
        let line = if allow { Line::new("votegate", &[&call, "allow"], Some(&me)) } else { Line::new("votegate", &[&call, "deny", reason], Some(&me)) };
        self.send(server, vec![line], None, false, Then::RuleSaid { run: key, step: index });
        None
    }

    /// A live setting (`server_name`, `max_ping`, `team_count`, `joins`, `weight`, R13), through the console, never the
    /// file. With its rule's restart switch on, what it was before the first rule changed it is kept, to put back after
    /// the server's next start or restart: asked of the console in the same job (a weight's from the server's last
    /// `status`). With it off, the change is kept, and nothing of that setting goes back (the newest change stays).
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_live(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, kind: &str, setting: String, command: &[String], reset: bool) -> Option<String> {
        match self.rule_gate_c(cx, dry, server, kind) {
            Err(why) => return Some(why),
            Ok(true) => return Some("dry run, not sent".to_owned()),
            Ok(false) => {}
        }
        let me = self.settings.name.clone();
        let args: Vec<&str> = command[1..].iter().map(String::as_str).collect();
        let set = Line::new(&command[0], &args, Some(&me));
        let slot = (server, setting.clone());
        if !reset {
            // Kept through restarts: this command is sent again after each one
            self.automation.live_before.remove(&slot);
            self.automation.live_kept.insert(slot, command.to_vec());
        } else if self.automation.live_kept.remove(&slot).is_some() || !self.automation.live_before.contains_key(&slot) {
            if setting.starts_with("weight") {
                let back = weight_before(self.automation.weights.get(&server), command);
                self.automation.live_before.insert(slot, back);
            } else if let Some(ask) = asking(&setting) {
                self.send(server, vec![Line::new(ask, &[], Some(&me)), set], None, true, Then::RuleLive { run: key, step: index, setting });
                return None;
            }
        }
        self.send(server, vec![set], None, false, Then::RuleSaid { run: key, step: index });
        None
    }

    /// A live setting's answers: the console's word on what it was (kept to put back at the next restart, unless a
    /// rule's change before had kept it already), then the setting's own.
    pub(super) fn rule_live_answered(&mut self, cx: &Cx<'_>, server: i64, run: u64, step: usize, setting: &str, answers: &[Answer]) {
        match answers.first().and_then(Answer::data).and_then(|data| before_of(setting, data)) {
            Some(before) => {
                self.automation.live_before.entry((server, setting.to_owned())).or_insert(before);
            }
            None => {
                let place = self.server_name(server);
                self.log(Level::Info, Some(server), "rule", format!("what {place}'s {setting} was before a rule changed it couldn't be read: it isn't put back at its next restart"));
            }
        }
        let own = if answers.len() >= 2 { &answers[1..] } else { answers };
        self.rule_answered_with(cx, run, step, 0, own, true);
    }

    /// `start_vote`: a vote called by the console (`startvote`, R9); a kick vote on the trigger's player, by their
    /// number there, never on staff.
    fn rule_step_start_vote(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, vote: &str, player: Option<&Who>) -> Option<String> {
        let only = match self.rule_gate_c(cx, dry, server, "start_vote") {
            Err(why) => return Some(why),
            Ok(only) => only,
        };
        let mut args = vec![vote.to_owned()];
        if let Some(player) = player {
            if let Err(why) = self.rule_target_on(cx, server, player) {
                return Some(why);
            }
            match self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == player.id)).map(|p| p.number) {
                Some(number) => args.push(format!("#{number}")),
                None => return Some(format!("skipped: they aren't on {} now", self.server_name(server))),
            }
        }
        if only {
            return Some("dry run, not sent".to_owned());
        }
        let me = self.settings.name.clone();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.send(server, vec![Line::new("startvote", &args, Some(&me))], None, false, Then::RuleSaid { run: key, step: index });
        None
    }

    /// `restart_when_empty` and `restart_after_game`: the Superintendent's restart asked (D41's safety: `dedicated
    /// check`, then `state save`), a restart on purpose: never an outage, no `down` rule fires.
    fn rule_step_restart(&mut self, cx: &Cx<'_>, dry: bool, server: i64, after_game: bool, rule: &str) -> String {
        let kind = if after_game { "restart_after_game" } else { "restart_when_empty" };
        match self.rule_gate_c(cx, dry, server, kind) {
            Err(why) => why,
            Ok(true) => "dry run, not asked".to_owned(),
            Ok(false) => {
                let when = if after_game { "once this game ends" } else { "once nobody is on" };
                self.log(Level::Info, Some(server), "rule", format!("rule {rule} asks the Superintendent to restart {} {when}", self.server_name(server)));
                self.out.push(Effect::Restart(super::RestartAsk {
                    server,
                    after_game,
                    when_empty: !after_game,
                    countdown: None,
                    reason: format!("the event rule “{rule}”"),
                    by: format!("rule {rule}"),
                    caller: None,
                }));
                format!("asked of the Superintendent: it restarts {when}")
            }
        }
    }

    /// `dm`: a Discord direct message to the player's linked account, through the bot ([`Effect::Dm`]); nothing for a
    /// player who hasn't linked, said in the run.
    #[allow(clippy::too_many_arguments)] // the step and its run
    fn rule_step_dm(&mut self, cx: &Cx<'_>, (key, index): (u64, usize), dry: bool, server: i64, player: &Who, template: String, values: std::collections::BTreeMap<String, String>, rule: &str) -> Option<String> {
        if dry {
            return Some("dry run, not sent".to_owned());
        }
        let Some(member) = self.db("a Discord link", cx.book.linked_member(&player.id)) else {
            let who = if player.name.is_empty() { player.id.chars().take(8).collect() } else { player.name.clone() };
            return Some(format!("not sent: {who} hasn't linked their Discord"));
        };
        self.out.push(Effect::Dm { run: key, step: index, rule: rule.to_owned(), server, member, template, values });
        None
    }

    /// The player a kick or a mute is for, there now and not staff: their name and `players.id`, or why not.
    fn rule_target_on(&mut self, cx: &Cx<'_>, server: i64, player: &Who) -> Result<(String, i64), String> {
        let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == player.id)).cloned();
        let Some(on) = on else {
            return Err(format!("skipped: they aren't on {} now", self.server_name(server)));
        };
        let name = if on.name.is_empty() { player.name.clone() } else { on.name.clone() };
        if on.admin || self.rank(cx, &player.id) >= Rank::Moderator {
            return Err(format!("skipped: {name} is staff, and a rule never acts on staff"));
        }
        let player_key = self.db("a player", cx.book.player_key(&player.id, &name, cx.clock.wall));
        Ok((name, player_key))
    }

    /// The `note` step: a staff note on the player's record, written by the rule.
    fn rule_step_note(&mut self, cx: &Cx<'_>, dry: bool, player: &Who, text: &str, rule: &str) -> String {
        if dry {
            return "dry run, not noted".to_owned();
        }
        let key = self.db("a player", cx.book.player_key(&player.id, &player.name, cx.clock.wall));
        if key == 0 {
            return "not noted: the database couldn't be written (said in the log)".to_owned();
        }
        let by = format!("rule: {rule}");
        let noted = cx.book.add_rule_note(key, text, &by, cx.clock.wall);
        if self.db("a note", noted) == 0 { "not noted: the database couldn't be written (said in the log)".to_owned() } else { "noted".to_owned() }
    }

    /// The `balance` step: team balance once on this server, with its own guards, its moves a rule's on the ledger.
    fn rule_step_balance(&mut self, cx: &Cx<'_>, dry: bool, server: i64, rule: &str) -> String {
        match self.rule_gate(cx, dry, server, false) {
            Err(why) => why,
            Ok(true) => "dry run, not balanced".to_owned(),
            Ok(false) => match self.balance_once_by_rule(cx, server, rule) {
                Ok(said) | Err(said) => said,
            },
        }
    }

    /// The `voice` step: a voice key switched as the voice toggles switch it (B2), back by itself after its time.
    fn rule_step_voice(&mut self, cx: &Cx<'_>, dry: bool, server: i64, voice: er::Voice, on: bool, minutes: Option<u32>) -> String {
        match self.rule_gate(cx, dry, server, false) {
            Err(why) => why,
            Ok(true) => "dry run, not switched".to_owned(),
            Ok(false) => {
                let by = self.settings.name.clone();
                match self.voice_switch(cx, server, voice.key(), voice.said(), Some(on), minutes.map(|m| u64::from(m) * 60), &by) {
                    Ok(notes) if notes.is_empty() => "done".to_owned(),
                    Ok(notes) => format!("done ({})", notes.join("; ")),
                    Err(why) => format!("not switched: {why}"),
                }
            }
        }
    }

    /// The `count` step: a rules' counter changed (a dry run changes nothing), kept, and the `counter` triggers it
    /// crosses fired, unless a count fired this one (counters can't loop rules on each other).
    #[allow(clippy::too_many_arguments)] // a count's parts
    fn rule_step_count(&mut self, cx: &Cx<'_>, dry: bool, server: i64, counter: &er::Counter, which: &er::store::CounterKey, period: &str, change: er::Change, player: Option<Who>, from_count: bool) -> String {
        let before = self.automation.counters.value(which, period);
        let now = change.apply(before);
        if dry {
            return format!("dry run, not counted ({before} would be {now})");
        }
        self.automation.counters.set(which.clone(), period, now);
        let kept = cx.book.set_rule_counter(which, now, period, cx.clock.wall);
        self.db("a rules' counter", kept);
        if !from_count && before != now {
            self.rules_moment(cx, server, &Moment::Counter { name: counter.name.clone(), before, now, player });
        }
        format!("{before} → {now}")
    }

    /// The `mark` step: a rules' mark put on (again from now, if it was on), kept. A dry run marks nothing.
    fn rule_step_mark(&mut self, cx: &Cx<'_>, dry: bool, which: er::store::MarkKey, seconds: Option<u32>, rule: i64) -> String {
        if dry {
            return "dry run, not marked".to_owned();
        }
        let until = seconds.map(|s| cx.clock.wall + i64::from(s));
        if self.automation.marks.len() >= MARKS_MOST && self.automation.marks.holding(&which.name, &which.player, &which.about, which.server, true, i64::MIN).is_none() {
            self.log(Level::Warning, None, "rule", format!("the rules' marks are full ({MARKS_MOST}): {} wasn't marked", which.name));
            return format!("not marked: the rules' marks are full ({MARKS_MOST})");
        }
        let kept = cx.book.put_rule_mark(&which, until, rule, cx.clock.wall);
        self.db("a rules' mark", kept);
        self.automation.marks.put(which, until);
        "marked".to_owned()
    }

    /// The `unmark` step: a rules' mark taken off.
    fn rule_step_unmark(&mut self, cx: &Cx<'_>, dry: bool, which: &er::store::MarkKey) -> String {
        if dry {
            return "dry run, not taken off".to_owned();
        }
        let kept = cx.book.take_rule_mark(which);
        self.db("a rules' mark", kept);
        if self.automation.marks.take(which) { "taken off".to_owned() } else { "there was no such mark".to_owned() }
    }

    /// A rules' mark lifted by hand (an editor): whether there was one.
    pub(super) fn lift_mark(&mut self, cx: &Cx<'_>, key: &er::store::MarkKey) -> bool {
        let kept = cx.book.take_rule_mark(key);
        let in_book = self.db("a rules' mark", kept);
        self.automation.marks.take(key) || in_book
    }

    /// A rule's act on the ledger: Vergil's, source `rule` (never anyone's rank: the host's rule is the host's).
    fn rule_ledger(&mut self, cx: &Cx<'_>, kind: &str, player: Option<i64>, server: i64, reason: &str, dry: bool) -> i64 {
        self.rule_ledger_timed(cx, kind, player, server, reason, dry, (None, None))
    }

    /// [`Vergil::rule_ledger`] with how long it lasts (a kick's time kept out, a mute's) and its evidence (what a mute
    /// silences).
    #[allow(clippy::too_many_arguments)] // a ledger row's parts
    fn rule_ledger_timed(&mut self, cx: &Cx<'_>, kind: &str, player: Option<i64>, server: i64, reason: &str, dry: bool, (duration, evidence): (Option<i64>, Option<&str>)) -> i64 {
        let record = NewAction {
            time: cx.clock.wall,
            kind: kind.to_owned(),
            player,
            server: Some(server),
            on_server: Some(server),
            reach: "one",
            by_name: self.settings.name.clone(),
            source: "rule".to_owned(),
            reason: reason.to_owned(),
            dry_run: dry,
            ok: true,
            reply: dry.then(|| "dry run: not sent".to_owned()),
            duration,
            evidence: evidence.map(str::to_owned),
            ..NewAction::default()
        };
        let result = cx.book.record(&record);
        self.acts += 1;
        self.db("an action", result)
    }

    /// One step's outcome in (a console's answer, the bot's word on a post).
    pub(super) fn rule_step_done(&mut self, cx: &Cx<'_>, key: u64, step: usize, outcome: String) {
        let Some(run) = self.automation.runs.get_mut(&key) else { return };
        if let Some(slot) = run.outcomes.get_mut(step) {
            *slot = Some(outcome);
        }
        if run.resume.is_some() {
            self.rule_write(cx, key); // a run waiting: its row says how far it's come
        }
        self.rule_finish_if_done(cx, key);
    }

    /// A console's answers to a rule's step.
    pub(super) fn rule_answered(&mut self, cx: &Cx<'_>, key: u64, step: usize, action: i64, answers: &[Answer]) {
        self.rule_answered_with(cx, key, step, action, answers, false);
    }

    /// [`Vergil::rule_answered`], with what the server said kept in the run when it was done too (`said`: the tier B and
    /// C steps', whose answer is what the server took, R11).
    pub(super) fn rule_answered_with(&mut self, cx: &Cx<'_>, key: u64, step: usize, action: i64, answers: &[Answer], said: bool) {
        let ok = !answers.is_empty() && answers.iter().all(Answer::ok);
        let text = answers.iter().map(Answer::text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" | ");
        if action != 0 {
            let result = cx.book.answered(action, ok, &text);
            self.db("an action's answer", result);
        }
        // A poll asked while a vote or poll is on screen waits its turn, and the server says so with ok (research Q6:
        // "The poll opens after the vote or poll on screen."): queued, never failed
        let poll = self.automation.runs.get(&key).and_then(|r| r.steps.get(step)).is_some_and(|s| matches!(s, Planned::Console { kind: "poll", .. }));
        let outcome = if ok && poll && text.contains("opens after") {
            format!("queued ({text})")
        } else if ok {
            if (action != 0 || said) && !text.is_empty() { format!("done ({text})") } else { "done".to_owned() }
        } else {
            match answers.iter().find(|a| !a.ok()) {
                Some(Answer::NoReply(_)) => "no answer in time".to_owned(),
                Some(Answer::NotSent(why)) => format!("not sent ({why})"),
                _ => format!("refused ({text})"),
            }
        };
        self.rule_step_done(cx, key, step, outcome);
    }

    /// A run's row brought up to date.
    fn rule_write(&mut self, cx: &Cx<'_>, key: u64) {
        let Some(run) = self.automation.runs.get(&key) else { return };
        if run.row != 0 {
            let result = cx.book.set_event_rule_run_result(run.row, &run.result());
            self.db("an event rule's run", result);
        }
    }

    /// A run whose every step has come to something: its row written, its line said, forgotten.
    fn rule_finish_if_done(&mut self, cx: &Cx<'_>, key: u64) {
        if !self.automation.runs.get(&key).is_some_and(Run::done) {
            return;
        }
        self.rule_write(cx, key);
        let Some(run) = self.automation.runs.remove(&key) else { return };
        let place = self.server_name(run.server);
        let whom = run.player.as_ref().filter(|p| !p.name.is_empty()).map(|p| format!(" for {}", p.name)).unwrap_or_default();
        let dry = if run.dry { " (dry run)" } else { "" };
        let text = format!("rule {} fired on {place}{whom}{dry}: {}", run.name, run.result());
        self.log(Level::Info, Some(run.server), "rule", text);
    }

    /// `on_for`: each player on long enough for a rule's minutes, once a visit for each.
    fn rules_on_for(&mut self, cx: &Cx<'_>) {
        let mut minutes: Vec<u32> = self.automation.list.iter().filter(|r| r.on).filter_map(|r| if let Trigger::OnFor { minutes } = r.when { Some(minutes) } else { None }).collect();
        if minutes.is_empty() {
            return;
        }
        minutes.sort_unstable();
        minutes.dedup();
        let wall = cx.clock.wall;
        let due: Vec<(i64, Who, u32)> = self
            .servers
            .values()
            .filter(|s| s.connected)
            .flat_map(|s| s.players.values().filter(|p| !p.id.is_empty() && !p.name.is_empty()).map(move |p| (s.id, p)))
            .flat_map(|(server, p)| {
                let on = u32::try_from((wall - p.joined).max(0) / 60).unwrap_or(u32::MAX);
                minutes.iter().filter(move |m| on >= **m).map(move |m| (server, Who::new(&p.id, &p.name), *m))
            })
            .filter(|(server, who, m)| !self.automation.on_for_said.contains(&(*server, who.id.clone(), *m)))
            .collect();
        for (server, who, m) in due {
            self.automation.on_for_said.insert((server, who.id.clone(), m));
            self.rules_moment(cx, server, &Moment::OnFor { player: who, minutes: m });
        }
    }

    /// Every few seconds: the ranks of those on (`rank_given`, `rank_taken`: changed from any editor) and new Discord
    /// links (`linked`), each fired on the server the player is on.
    fn rules_look(&mut self, cx: &Cx<'_>) {
        let wants_ranks = self.automation.list.iter().any(|r| r.on && matches!(r.when, Trigger::RankGiven { .. } | Trigger::RankTaken));
        let wants_links = self.automation.list.iter().any(|r| r.on && matches!(r.when, Trigger::Linked));
        let on: Vec<(i64, String, String)> =
            self.servers.values().filter(|s| s.connected).flat_map(|s| s.players.values().filter(|p| !p.id.is_empty()).map(move |p| (s.id, p.id.clone(), p.name.clone()))).collect();
        if wants_ranks {
            for (server, id, name) in &on {
                let now = self.rank(cx, id);
                match self.automation.ranks_seen.insert(id.clone(), now) {
                    Some(was) if was != now && now > Rank::Player => self.rules_moment(cx, *server, &Moment::RankGiven { player: Who::new(id, name), rank: now }),
                    Some(was) if was != now => self.rules_moment(cx, *server, &Moment::RankTaken { player: Who::new(id, name), was }),
                    _ => {}
                }
            }
            self.automation.ranks_seen.retain(|id, _| on.iter().any(|(_, p, _)| p == id));
        } else {
            self.automation.ranks_seen.clear();
        }
        if wants_links && let Some(since) = self.automation.links_since {
            let links = self.db("the Discord links", cx.book.links_since(since));
            for (id, time) in links {
                self.automation.links_since = Some(time.max(self.automation.links_since.unwrap_or(0)));
                if let Some((server, _, name)) = on.iter().find(|(_, p, _)| *p == id).cloned() {
                    self.rules_moment(cx, server, &Moment::Linked(Who::new(&id, &name)));
                }
            }
        } else if !wants_links {
            self.automation.links_since = self.db("the Discord links", cx.book.newest_link()).or(Some(0));
        }
    }

    /// A rule's timed kicks whose time is up: the server's kick timer set back with a `pardon`, if no one else's kick
    /// there counts since.
    fn rules_pardons(&mut self, cx: &Cx<'_>) {
        let wall = cx.clock.wall;
        let due: Vec<(i64, i64, String, i64)> = self.automation.pardons.iter().filter(|(at, ..)| *at <= wall).cloned().collect();
        self.automation.pardons.retain(|(at, ..)| *at > wall);
        for (_, server, id, key) in due {
            let kicked = self.db("their kicks", cx.book.kicked_there_since(key, server, wall - KICK_STEPS_KEPT));
            if kicked || !self.servers.get(&server).is_some_and(|s| s.connected) {
                continue;
            }
            let me = self.settings.name.clone();
            self.send_marked(cx, server, vec![Line::new("pardon", &[&id], Some(&me))], Some(&format!("rule pardon {id}")), false, Then::Nothing);
        }
    }

    /// Hourly: the rules' marks past their time taken out, and the counters of players last seen long ago.
    fn rules_tidy(&mut self, cx: &Cx<'_>) {
        let wall = cx.clock.wall;
        self.automation.marks.tidy(wall);
        let tidied = cx.book.tidy_rule_marks(wall);
        self.db("the rules' marks", tidied);
        let gone = self.db("the rules' counters", cx.book.forget_old_rule_counters(wall));
        for player in gone {
            self.automation.counters.forget_player(&player);
        }
    }

    /// Once a second: each server's outage clock, the timers fired, the runs whose wait is over carried on, and a run
    /// under way too long written as it stands.
    pub(super) fn rules_tick(&mut self, cx: &Cx<'_>) {
        let wall = cx.clock.wall;
        let views: Vec<(i64, bool)> = self.servers.values().map(|s| (s.id, s.connected)).collect();
        for (id, up) in &views {
            if *up {
                self.automation.outage.remove(id);
                continue;
            }
            match self.automation.down.get(id).copied().unwrap_or_default() {
                Down::OnPurpose => {
                    self.automation.outage.remove(id);
                }
                Down::Crashed => {
                    self.automation.outage.entry(*id).or_insert(wall);
                }
                Down::Running => {}
            }
        }
        let seen: Vec<Seen> = views.iter().map(|(id, up)| Seen { id: *id, up: *up, down_since: self.automation.outage.get(id).copied() }).collect();
        // The Superintendent's word held for a server whose console wasn't up yet
        for (id, up) in &views {
            if *up && self.automation.news.contains_key(id) {
                self.rules_news_due(cx, *id);
            }
        }
        self.rules_on_for(cx);
        if !self.automation.pardons.is_empty() {
            self.rules_pardons(cx);
        }
        if wall - self.automation.looked >= LOOK_EVERY {
            self.automation.looked = wall;
            self.rules_look(cx);
        }
        if wall - self.automation.tidied >= TIDY_EVERY {
            self.automation.tidied = wall;
            self.rules_tidy(cx);
        }
        // Each server's vote gate read again now and then (the host may add it at any time), and the calls answered
        // long enough ago forgotten
        if wall - self.automation.gates_read >= GATES_EVERY {
            self.automation.gates_read = wall;
            for (id, _) in &views {
                let gate = cx.files.vote_gate(*id).ok();
                self.automation.gates.insert(*id, gate);
            }
        }
        let mono = cx.clock.mono;
        self.automation.gate_calls.retain(|_, (at, _)| mono.saturating_duration_since(*at) < GATE_KEPT);
        if !self.automation.list.is_empty() {
            let local = TimeZone::system();
            let firings = self.automation.timers.tick(&self.automation.list, &seen, cx.clock.mono, wall, &local);
            self.rules_fire(cx, firings);
        }
        let now = cx.clock.mono;
        let due: Vec<u64> = self.automation.runs.iter().filter(|(_, r)| r.resume.is_some_and(|at| at <= now)).map(|(k, _)| *k).collect();
        for key in due {
            if let Some(run) = self.automation.runs.get_mut(&key) {
                run.resume = None;
            }
            self.rule_go(cx, key);
        }
        let stale: Vec<u64> = self.automation.runs.iter().filter(|(_, r)| r.resume.is_none() && now.saturating_duration_since(r.started) > RUN_MOST).map(|(k, _)| *k).collect();
        for key in stale {
            if let Some(run) = self.automation.runs.get_mut(&key) {
                run.next = run.steps.len();
                for outcome in run.outcomes.iter_mut().filter(|o| o.is_none()) {
                    *outcome = Some("no word of it".to_owned());
                }
            }
            self.rule_finish_if_done(cx, key);
        }
    }
}

/// A button pressed, as a `panel_press` names it: by its label, or by its place (0 first) in the buttons shown.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pressed {
    Label(String),
    Place(usize),
}

/// A `panel_press` event read: who pressed (by player ID, else by name), on which panel, which button.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Press {
    id: String,
    name: String,
    panel: String,
    button: Pressed,
}

/// A `panel_press` event's fields, read tolerantly, as they're **assumed** (0.10.15 docs only, 29 December 2026; the
/// session with the host confirms them, `design/event-rules-bots-panels.md` Q7):
///
/// - the presser from `id`, else `player_id`, else `by_id` (each taken only as a player ID: 64 hex characters), or a
///   `player` or `by` given as `{id, name}`; their name from `name`, else `player`, else `by`;
/// - the panel from `panel` (or a `{id}` in it), else `panel_id`, else `id` when it isn't the player's;
/// - the button from `button` or `label`: text is its label, a number its place (0 first) in the buttons Huragok showed
///   on that panel; a `{label, index}` either way.
///
/// None when it names no panel or no button.
fn press_of(data: &Map<String, Value>) -> Option<Press> {
    let player_id = |v: &Value| v.as_str().map(|t| t.trim().to_lowercase()).filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    let object = |key: &str| data.get(key).and_then(Value::as_object);
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    let id = ["id", "player_id", "by_id"]
        .iter()
        .find_map(|k| data.get(*k).and_then(player_id))
        .or_else(|| ["player", "by"].iter().find_map(|k| object(k).and_then(|o| o.get("id")).and_then(player_id)))
        .unwrap_or_default();
    let name = text(data.get("name"))
        .or_else(|| text(data.get("player")))
        .or_else(|| text(data.get("by")))
        .or_else(|| ["player", "by"].iter().find_map(|k| text(object(k).and_then(|o| o.get("name")))))
        .unwrap_or_default();
    let own_id = |v: &Value| player_id(v).is_none().then(|| text(Some(v))).flatten();
    let panel = text(data.get("panel"))
        .or_else(|| text(object("panel").and_then(|o| o.get("id"))))
        .or_else(|| text(data.get("panel_id")))
        .or_else(|| data.get("id").and_then(own_id))?;
    let pressed = |v: &Value| match v {
        Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()).map(Pressed::Place),
        Value::String(t) if !t.trim().is_empty() => Some(Pressed::Label(t.trim().to_owned())),
        Value::Object(o) => text(o.get("label")).map(Pressed::Label).or_else(|| o.get("index").or_else(|| o.get("place")).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).map(Pressed::Place)),
        _ => None,
    };
    let button = data.get("button").and_then(pressed).or_else(|| data.get("label").and_then(pressed))?;
    Some(Press { id, name, panel, button })
}

/// Each team's score in a `players` or `status` reply (`team_scores`, R6): the team's name and its score, empty in a
/// free-for-all; none when the reply has none.
fn scores_of(data: &Value) -> Option<Vec<(String, i64)>> {
    let scores = data.get("team_scores")?.as_object()?;
    Some(scores.iter().filter_map(|(team, score)| score.as_i64().or_else(|| score.as_f64().map(|f| f as i64)).map(|n| (team.clone(), n))).collect())
}

/// A server's next game, as its `status` says it (R11): `next` (a game a console's `nextmap` or `load` picked, as
/// "<mode> on <map>"), else the first of `next_games`.
fn next_of(status: &Value) -> Option<String> {
    match status.get("next") {
        Some(Value::Object(next)) => {
            let word = |key: &str| next.get(key).and_then(Value::as_str).map(str::trim).filter(|w| !w.is_empty());
            if let Some(map) = word("map") {
                return Some(match word("game").or_else(|| word("mode")) {
                    Some(mode) => format!("{mode} on {map}"),
                    None => map.to_owned(),
                });
            }
        }
        Some(Value::String(next)) if !next.trim().is_empty() => return Some(next.trim().to_owned()),
        _ => {}
    }
    status.get("next_games")?.as_array()?.first()?.as_str().map(str::trim).filter(|g| !g.is_empty()).map(str::to_owned)
}

/// What a live setting was, as the console's own answer to asking it says (`servername`, `maxping`, `teamcount`,
/// `joins` with nothing after them, R13): the command that puts it back. None when it can't be said (no teams dealt).
fn before_of(setting: &str, data: &Value) -> Option<Vec<String>> {
    let command = |word: &str, value: String| Some(vec![word.to_owned(), value]);
    match setting {
        "name" => command("servername", data.get("name")?.as_str()?.to_owned()),
        "max_ping" => match data.get("max_ping")?.as_u64()? {
            0 => command("maxping", "off".to_owned()),
            ms => command("maxping", ms.to_string()),
        },
        "team_count" => command("teamcount", data.get("team_count")?.as_u64()?.to_string()),
        "joins" => command("joins", data.get("joins")?.as_str()?.to_owned()),
        _ => None,
    }
}

/// The console's question for what a live setting is now.
fn asking(setting: &str) -> Option<&'static str> {
    match setting {
        "name" => Some("servername"),
        "max_ping" => Some("maxping"),
        "team_count" => Some("teamcount"),
        "joins" => Some("joins"),
        _ => None,
    }
}

/// What a weight was, from the server's `status` (`weights`: `maps` and `game_types` by name; R13): the command that
/// puts it back, `reset` (the file's) when it had none of its own, or for a map in a mode (whose shape wasn't seen).
fn weight_before(weights: Option<&Value>, command: &[String]) -> Vec<String> {
    let (of, name) = (command.get(1).map_or("", String::as_str), command.get(2).map_or("", String::as_str));
    let table = match of {
        "map" => "maps",
        "gametype" => "game_types",
        _ => "",
    };
    let before = weights
        .and_then(|w| w.get(table))
        .and_then(Value::as_object)
        .and_then(|t| t.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)))
        .and_then(|(_, v)| v.as_f64())
        .map(|w| (w.round() as i64).to_string());
    let mut back = command[..command.len().saturating_sub(1)].to_vec();
    back.push(before.unwrap_or_else(|| "reset".to_owned()));
    back
}
