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

use std::collections::HashMap;
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::{Answer, Cx, Effect, Level, Line, Mode, Then, Vergil, number_of, text_of};
use crate::balance::Stage;
use crate::book::{NewAction, RunHow, RunRow};
use crate::event_rules::{self as er, EventRule, Firing, Heard, Moment, OnNow, Planned, Seen, ServerNow, Watch, Who, World};
use crate::rank::Rank;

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
        parts.join("; ")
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
    /// Each player's kills and deaths this game, as the server's own `players` counts them, by server.
    tally: HashMap<i64, HashMap<String, (u32, u32)>>,
    /// What each server plays: (map, mode).
    playing: HashMap<i64, (String, String)>,
    /// Dry runs asked for by an editor, kept for their "send it once": (number, when, the dry run).
    trials: Vec<(u64, Instant, Trial)>,
    next_trial: u64,
}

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
        self.automation.list = rules;
    }

    /// As Vergil starts: each `say_in_turn` carries on with the message it had come to, and each `at` rule's clock
    /// picks up from its last run as kept, so a time due while Huragok was starting again (an update, a keeper's fresh
    /// start) is said late, once, and one said just before isn't said twice.
    pub(super) fn rules_boot(&mut self, cx: &Cx<'_>) {
        // Each say_in_turn carries on where it was (decided 22 December 2026)
        let kept = self.db("the event rules' turns", cx.book.event_rule_turns());
        self.automation.turns.load(kept);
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
        let moments = self.automation.watch.entry(server).or_default().hear(heard);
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

    /// A server's console signed in: a new link, whose first phase fires nothing.
    pub(super) fn rules_connected(&mut self, server: i64) {
        self.automation.watch.entry(server).or_default().link_dropped();
        self.automation.outage.remove(&server);
        self.automation.tally.remove(&server);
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
    }

    /// How many are on a server now, once its players have been read on this link (a join or a leave moves it).
    pub(super) fn rules_count(&mut self, cx: &Cx<'_>, server: i64) {
        let known = self.automation.watch.get(&server).is_some_and(|w| w.count.is_some());
        let Some(players) = self.servers.get(&server).map(|s| s.players.len() as u32) else { return };
        if known {
            self.rules_hear(cx, server, Heard::Count { players, slots: None });
        }
    }

    /// A player's join recorded with their name (0.10 names a player a few seconds after they join).
    pub(super) fn rules_join(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str) {
        self.rules_hear(cx, server, Heard::Join(Who::new(id, name)));
    }

    /// A player gone.
    pub(super) fn rules_leave(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str) {
        if let Some(tally) = self.automation.tally.get_mut(&server) {
            tally.remove(id);
        }
        self.rules_hear(cx, server, Heard::Leave(Who::new(id, name)));
        self.rules_count(cx, server);
    }

    /// A `players` reply: each one's tally this game, then the count and the slots.
    pub(super) fn rules_players(&mut self, cx: &Cx<'_>, server: i64, data: &Value) {
        let mut tally = HashMap::new();
        for entry in data.get("players").and_then(Value::as_array).into_iter().flatten() {
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
            if id.is_empty() {
                continue;
            }
            let kills = number_of(entry.get("kills")).unwrap_or(0);
            let deaths = number_of(entry.get("deaths")).unwrap_or(0);
            tally.insert(id, (kills, deaths));
        }
        for (id, (kills, _)) in &tally {
            if *kills > 0 {
                self.rules_hear(cx, server, Heard::Tally { id: id.clone(), kills: *kills });
            }
        }
        self.automation.tally.insert(server, tally);
        let slots = number_of(data.get("max_players"));
        let Some(players) = self.servers.get(&server).map(|s| s.players.len() as u32) else { return };
        self.rules_hear(cx, server, Heard::Count { players, slots });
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
        /// A server's id, name, link, who's on (player ID, name, the server's own admin flag) and its teams.
        type View = (i64, String, bool, Vec<(String, String, bool)>, Option<crate::balance::Counts>);
        let views: Vec<View> = self
            .servers
            .values()
            .map(|s| {
                let teams = crate::balance::counts_of(s.players.values().map(|p| p.team.as_deref()));
                (s.id, s.name.clone(), s.connected, s.players.values().map(|p| (p.id.clone(), p.name.clone(), p.admin)).collect(), teams)
            })
            .collect();
        let mut out = Vec::new();
        for (id, name, up, players, teams) in views {
            let (count, slots, fps) = self.automation.watch.get(&id).map_or((None, None, None), |w| (w.count, w.slots, w.fps));
            let (map, mode) = self.automation.playing.get(&id).cloned().unwrap_or_default();
            let mut on = Vec::new();
            if up {
                for (player, name, admin) in players {
                    let rank = self.rank(cx, &player);
                    on.push(OnNow { id: player, name, rank, admin });
                }
            }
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
            });
        }
        out
    }

    /// A rule's zone: its own, else this machine's (P22).
    fn rules_zone(rule: &EventRule) -> TimeZone {
        rule.zone.as_deref().and_then(|zone| TimeZone::get(zone).ok()).unwrap_or_else(TimeZone::system)
    }

    /// Firings: each one's conditions judged, then its limits read from the runs (a rule held back by its conditions
    /// spends none of them), then planned, recorded and carried out. A server where Vergil is off runs none.
    fn rules_fire(&mut self, cx: &Cx<'_>, firings: Vec<Firing>) {
        if firings.is_empty() {
            return;
        }
        let servers = self.rules_servers(cx);
        for firing in firings {
            let Some(rule) = self.automation.list.iter().find(|r| r.id == firing.rule && r.on).cloned() else { continue };
            let mode = self.mode(firing.server);
            if mode == Mode::Off {
                continue;
            }
            let player = firing.player.as_ref().map(|p| p.id.clone()).filter(|id| !id.is_empty());
            let player_rank = match &player {
                Some(id) => self.rank(cx, id),
                None => Rank::Player,
            };
            let player_tally = player.as_ref().and_then(|id| {
                let (kills, deaths) = self.automation.tally.get(&firing.server).and_then(|t| t.get(id)).copied().unwrap_or((0, 0));
                let counted = self.automation.watch.get(&firing.server).and_then(|w| w.kills_of(id)).unwrap_or(0);
                let known = self.automation.tally.get(&firing.server).is_some_and(|t| t.contains_key(id)) || counted > 0;
                known.then_some((kills.max(counted), deaths))
            });
            let world = World { servers: &servers, player_rank, player_tally, wall: cx.clock.wall, zone: Vergil::rules_zone(&rule) };
            if er::first_failing(&rule.only_if, &firing, &world).is_some() {
                continue;
            }
            let last = self.db("the event rules' runs", cx.book.event_rule_last_fired(rule.id, firing.server, firing.player_id(), cx.clock.wall));
            let in_hour = self.db("the event rules' runs", cx.book.event_rule_fired_since(rule.id, firing.server, cx.clock.wall - 3600, cx.clock.wall));
            if er::timers::held(&rule, last, in_hour, cx.clock.wall).is_some() {
                continue;
            }
            if matches!(rule.when, er::Trigger::Down { .. }) {
                self.automation.timers.said_outage(firing.server); // its `back` rules say it's back, once it is
            }
            let steps = er::plan(&rule, &firing, &world, &mut self.automation.turns);
            for (rule, step, server, next) in self.automation.turns.take_moved() {
                let kept = cx.book.set_event_rule_turn(rule, step, server, next);
                self.db("an event rule's turn", kept);
            }
            let words: Vec<String> = steps.iter().map(|s| s.words(&world)).collect();
            let how = if mode == Mode::DryRun { RunHow::Dry } else { RunHow::Ran };
            self.rule_start(cx, &rule, &firing, how, steps, words);
        }
    }

    /// A run started: its row kept as it fires (the limits read it), then its steps carried out from the first.
    fn rule_start(&mut self, cx: &Cx<'_>, rule: &EventRule, firing: &Firing, how: RunHow, steps: Vec<Planned>, words: Vec<String>) {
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
        let world = World { servers: &servers, player_rank: Rank::Player, player_tally: None, wall: cx.clock.wall, zone: Vergil::rules_zone(&rule) };
        let mut turns = self.automation.turns.clone();
        let steps = er::plan(&rule, &firing, &world, &mut turns);
        let words = steps.iter().map(|s| s.words(&world)).collect();
        let mut said: Vec<String> = steps.iter().map(|s| s.told(&world)).collect();
        if said.is_empty() {
            said.push("nobody it would tell".to_owned());
        }
        Ok(Trial { rule: rule.id, name: rule.name.clone(), server, firing, steps, words, said })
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
        self.rule_start(cx, &rule, &trial.firing, RunHow::Test, trial.steps, trial.words);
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
            let (step, dry, name) = (run.steps[index].clone(), run.dry, run.name.clone());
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
                Planned::Post { channel, text, template, values } => {
                    if dry {
                        Some("dry run, not posted".to_owned())
                    } else {
                        let server = self.automation.runs.get(&key).map_or(0, |r| r.server);
                        self.out.push(Effect::Post { run: key, step: index, rule: name.clone(), server, channel, text, template, values });
                        None
                    }
                }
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

    /// A rule's act on the ledger: Vergil's, source `rule` (never anyone's rank: the host's rule is the host's).
    fn rule_ledger(&mut self, cx: &Cx<'_>, kind: &str, player: Option<i64>, server: i64, reason: &str, dry: bool) -> i64 {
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
        let ok = !answers.is_empty() && answers.iter().all(Answer::ok);
        let text = answers.iter().map(Answer::text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" | ");
        if action != 0 {
            let result = cx.book.answered(action, ok, &text);
            self.db("an action's answer", result);
        }
        let outcome = if ok {
            if action != 0 && !text.is_empty() { format!("done ({text})") } else { "done".to_owned() }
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
