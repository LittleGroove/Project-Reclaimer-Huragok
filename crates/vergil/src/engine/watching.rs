//! Watching: who joins and leaves (with their names and addresses recorded), their names against the banned names
//! and the word rules, their mutes put back, what's in force kept on them, and their chat through the matcher and
//! the ladder.

use std::time::Duration;

use serde_json::{Map, Value};

use super::{Cx, Level, Line, Player, Then, Vergil, number_of, text_of};
use crate::action::Kind;
use crate::book::StandingRow;
use crate::command::{find_spec, parse_command};
use crate::engine::acting::{Act, Actor, Starts};
use crate::ladder::{Next, StrikeRow, choose, live_strikes};
use crate::matcher::Hit;
use crate::names::NameVerdict;
use crate::rank::{Needs, Rank};
use crate::rules::Does;
use crate::tag::tag;
use crate::text::plain_name;

/// A name is asked about at most this often: players come and go.
const ASK_EVERY: Duration = Duration::from_secs(3600);
/// What players read for a name kicked, whichever list caught it.
const NAME_LABEL: &str = "banned name";

/// One strike, decided: who, on which rule, what it does.
pub(super) struct Striking {
    pub server: Option<i64>,
    pub id: String,
    pub name: String,
    pub rule: i64,
    pub number: u32,
    pub does: Does,
    pub then: Option<Does>,
    pub source: &'static str,
    pub evidence: String,
    /// The staff's strike (`!strike`): who, with what they wrote.
    pub by: Option<(Actor, String)>,
    pub dry: bool,
    pub picked_as: String,
    pub caller: Option<(i64, String)>,
}

/// What a strike did, for whoever gave it.
pub(super) struct Struck {
    pub away: bool,
    pub waiting: bool,
}

impl Vergil {
    // ---- joins and leaves ------------------------------------------------------------------------------------------

    pub(super) fn joined(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        let Some(number) = number_of(data.get("number")) else { return };
        let id = text_of(data, "id").to_lowercase();
        if id.is_empty() {
            return;
        }
        let Some(view) = self.servers.get_mut(&server) else { return };
        let old = view.players.get(&number).filter(|p| p.id == id).cloned();
        let mut name = text_of(data, "name");
        if name.is_empty() {
            name = old.as_ref().map(|p| p.name.clone()).unwrap_or_default(); // 0.10's join names nobody yet
        }
        let ip = data.get("ip").and_then(Value::as_str).filter(|ip| !ip.is_empty()).map(str::to_owned);
        view.players.insert(
            number,
            Player {
                number,
                id,
                name,
                ip,
                muted: false,
                team: None,
                service_tag: old.as_ref().and_then(|p| p.service_tag.clone()),
                device: old.as_ref().and_then(|p| p.device.clone()),
                alive: None,
                admin: data.get("admin").and_then(Value::as_bool).unwrap_or(false),
                joined: cx.clock.wall,
                since: cx.clock.mono,
                recorded: false,
                came: true,
                checked: None,
            },
        );
        view.asked_names = None;
        self.rules_count(cx, server);
        self.look_at(cx, server, number, true);
    }

    pub(super) fn left(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        let Some(number) = number_of(data.get("number")) else { return };
        let Some(view) = self.servers.get_mut(&server) else { return };
        let Some(gone) = view.players.remove(&number) else { return };
        view.left.retain(|(_, _, at)| cx.clock.mono.saturating_duration_since(*at) < std::time::Duration::from_secs(600));
        view.left.push((number, gone.id.clone(), cx.clock.mono));
        // A join that named nobody (0.10) is recorded once a name is known: a leave that names them does
        let name = text_of(data, "name");
        if !gone.recorded && !name.is_empty() {
            let result = cx.book.record_join(&gone.id, &name, gone.ip.as_deref(), gone.joined);
            self.db("a join", result);
        }
        let name = if name.is_empty() { gone.name.clone() } else { name };
        self.rules_leave(cx, server, &gone.id, &name);
    }

    /// Someone on a server, looked at: their join recorded once their name is known (0.10 names a player a few
    /// seconds after they join), their name checked once for each name, and what follows them applied: at a join
    /// (`fresh`) everything (their mute, a ban or kick in force, the lines waiting for them); from a `players` reply,
    /// their mute if the server lost it.
    pub(super) fn look_at(&mut self, cx: &Cx<'_>, server: i64, number: u32, fresh: bool) {
        let Some(player) = self.servers.get(&server).and_then(|s| s.players.get(&number)).cloned() else { return };
        let key = cx.book.player_key(&player.id, &player.name, cx.clock.wall);
        let key = self.db("a player", key);
        if key == 0 {
            return;
        }
        // A join, as event rules hear it: once recorded with the name (a name kicked for itself never welcomed)
        let came_now = player.came && !player.recorded && !player.name.is_empty();
        // What this join is to Huragok, read before it's recorded: a first visit, back after a while, a new name
        let mut facts = super::event_rules::JoinFacts::default();
        if came_now {
            let before = self.db("a player", cx.book.player_at(key));
            let known = self.db("a name", cx.book.knows_name(key, &player.name));
            if let Some(before) = before {
                facts.first = before.visits == 0;
                facts.away_days = (!facts.first).then(|| u64::try_from((player.joined - before.last_seen).max(0) / 86_400).unwrap_or(0));
                facts.new_name = !facts.first && !known;
            }
        }
        if !player.name.is_empty() && !player.recorded {
            if player.came {
                let result = cx.book.record_join(&player.id, &player.name, player.ip.as_deref(), player.joined);
                self.db("a join", result);
            } else {
                // Already on as Huragok looked (it started, or the console came back): a name, not a new visit
                let result = cx.book.record_name(key, &player.name, cx.clock.wall);
                self.db("a name", result);
            }
        }
        let new_name = !player.name.is_empty() && player.checked.as_deref() != Some(player.name.as_str());
        if let Some(p) = self.servers.get_mut(&server).and_then(|s| s.players.get_mut(&number)) {
            p.recorded |= !player.name.is_empty();
            if new_name {
                p.checked = Some(player.name.clone());
            }
        }
        let exempt = self.exempt(cx, &player.id);
        if new_name && !exempt && self.mode(server) != super::Mode::Off {
            match self.names.judge(&player.name) {
                NameVerdict::Banned(hit) => return self.kick_name(cx, server, &player, &hit, true, None),
                NameVerdict::Word(hit) => return self.kick_name(cx, server, &player, &hit, false, None),
                NameVerdict::Ask(hit) => self.ask_about_name(cx, server, &player, &hit),
                NameVerdict::Fine => {}
            }
        }
        if came_now {
            self.rules_join(cx, server, &player.id, &player.name, facts);
        }
        if fresh {
            self.keep_on(cx, server, &player, key, exempt);
        } else if !exempt {
            self.mute_again(cx, server, &player, key, false);
        }
        self.unmute_lifted(cx, server, &player, key);
    }

    /// The server says they're muted, Huragok has no mute of theirs, and their last was lifted before they joined: a
    /// copy this server kept through their rejoin (0.10.12's mutes.json) of a mute lifted while they were away or on
    /// another server, taken off here too, whatever their rank (the audit of 7 December 2026, A6). Never a mute
    /// Huragok never had, nor one given since they joined, nor an event rule's given since the lift: the server keeps
    /// one mute a player, so the rule's took the lifted one's place, and it's the rule's own to run out
    /// (`design/event-rules-next.md`: a rule's act starts no moderation acting).
    fn unmute_lifted(&mut self, cx: &Cx<'_>, server: i64, player: &Player, key: i64) {
        if !player.muted || key == 0 || self.put_back.get(&player.id).is_some_and(|at| cx.clock.mono.duration_since(*at) < super::PUT_BACK_GAP) {
            return;
        }
        if !self.db("the mutes", cx.book.mutes_of(key, cx.clock.wall)).is_empty() {
            return;
        }
        let Some(lifted) = self.db("the mutes", cx.book.last_mute_lifted(key)) else { return };
        if lifted > player.joined || self.db("a rule's mute", cx.book.rule_muted_since(key, lifted)) {
            return;
        }
        self.put_back.insert(player.id.clone(), cx.clock.mono);
        let me = self.settings.name.clone();
        self.send_marked(cx, server, vec![Line::new("unmute", &[&player.id], Some(&me))], Some(&format!("unmute again {}", player.id)), false, Then::Nothing);
        let shown = if player.name.is_empty() { &player.id[..8.min(player.id.len())] } else { &player.name };
        self.log(Level::Info, Some(server), "mute", format!("{shown}: unmuted here too (this server kept a mute lifted while they were away)"));
    }

    /// What follows a player onto a server as they join: their mute, a ban or kick in force (they got in anyway), the
    /// lines waiting for them and how their requests went. Vergil leaves an exempt rank's mutes and kicks alone.
    fn keep_on(&mut self, cx: &Cx<'_>, server: i64, player: &Player, key: i64, exempt: bool) {
        if !exempt {
            self.mute_again(cx, server, player, key, true);
            self.standing_at_join(cx, server, player);
        }
        {
            let notices = self.db("the notices", cx.book.notices_for(key));
            for (id, text) in notices {
                self.tell(server, &player.id, &text);
                let result = cx.book.delivered(id, cx.clock.wall);
                self.db("a notice", result);
            }
            let outcomes = self.db("the requests' outcomes", cx.book.untold_outcomes(key));
            for (id, text) in outcomes {
                if !text.is_empty() {
                    self.tell(server, &player.id, &text);
                }
                let result = cx.book.told_outcome(id);
                self.db("a request's outcome", result);
            }
        }
    }

    // ---- names -----------------------------------------------------------------------------------------------------

    /// A kick, and nothing else: no strike, no ban. They're let straight back in (a pardon, so the server's kick
    /// block doesn't keep them out), to come back as someone else; with the same name, they're kicked again. Players
    /// read "banned name" whichever list caught it. `by`: a moderator's, sent whatever Vergil is on that server.
    pub(super) fn kick_name(&mut self, cx: &Cx<'_>, server: i64, player: &Player, hit: &Hit, banned: bool, by: Option<&Actor>) {
        if let Some((name, at)) = self.name_kicks.get(&player.id)
            && *name == player.name
            && cx.clock.mono.duration_since(*at) < super::RETRY
        {
            return; // kicked for it a moment ago: the server is taking them out
        }
        self.name_kicks.insert(player.id.clone(), (player.name.clone(), cx.clock.mono));
        let notice = lore::notice("name").unwrap_or_default();
        let message = self.settings.message(
            "name",
            &[("notice", &notice), ("detail", NAME_LABEL), ("label", NAME_LABEL), ("action", "kicked"), ("player", &player.name)],
        );
        let actor = by.cloned().unwrap_or_else(|| self.vergil());
        let dry = if by.is_some() { self.settings.all_dry } else { self.mode(server) == super::Mode::DryRun };
        let key = cx.book.player_key(&player.id, &player.name, cx.clock.wall);
        let key = self.db("a player", key);
        let action = crate::book::NewAction {
            time: cx.clock.wall,
            kind: "kick".to_owned(),
            player: (key != 0).then_some(key),
            server: Some(server),
            on_server: Some(server),
            reach: "one",
            by_player: actor.key,
            by_name: actor.name.clone(),
            by_rank: Some(actor.rank.word().to_owned()),
            source: if by.is_some() { "command".to_owned() } else { "vergil".to_owned() },
            reason: message.clone(),
            evidence: Some(format!("name: {}", player.name)),
            dry_run: dry,
            ok: true,
            reply: dry.then(|| "dry run: not sent".to_owned()),
            ..Default::default()
        };
        let case = cx.book.record(&action);
        let case = self.db("an action", case);
        let caught = if banned {
            "a banned name".to_owned()
        } else {
            let rule = self.rules.get(hit.rule).map_or_else(String::new, |r| r.name.clone());
            format!("the {rule} list's {}", hit.word)
        };
        let shown = tag(&player.name, &player.id, "", &self.server_name(server), true);
        if dry {
            self.log(Level::Info, Some(server), "name", format!("{shown}: {caught} → would kick until they change it (dry run)"));
            return;
        }
        let lines = vec![
            Line::new("kick", &[&player.id, &message], Some(&actor.name)),
            Line::new("pardon", &[&player.id], Some(&actor.name)),
        ];
        self.send_marked(cx, server, lines, Some(&format!("name kick {}", player.id)), true, super::Then::Action {
            action: case,
            caller: None,
            what: format!("kick {} for their name", player.name),
        });
        self.log(Level::Info, Some(server), "name", format!("{shown}: {caught} → kicked until they change it"));
    }

    /// A name with only a reporting rule's word: nothing done to them, nothing said to them. The staff decide: a
    /// ticket (Discord posts it), and the staff on that server are told, to them alone. Once an hour at most a name.
    fn ask_about_name(&mut self, cx: &Cx<'_>, server: i64, player: &Player, hit: &Hit) {
        let folded = plain_name(&player.name);
        if self.names_asked.get(&folded).is_some_and(|at| cx.clock.mono.duration_since(*at) < ASK_EVERY) {
            return;
        }
        self.names_asked.insert(folded.clone(), cx.clock.mono);
        let rule = self.rules.get(hit.rule).map_or_else(|| "a".to_owned(), |r| r.name.clone());
        self.log(
            Level::Info,
            Some(server),
            "name",
            format!("{}: the name has a word of the {rule} list ({}), which only reports → the staff are asked", player.name, hit.word),
        );
        let key = cx.book.player_key(&player.id, &player.name, cx.clock.wall);
        let key = self.db("a player", key);
        let card = serde_json::json!({"name": player.name, "rule": rule, "word": hit.word}).to_string();
        let line = format!("{} joined with a name that has a word of the {rule} list in it", player.name);
        let result = cx.book.open_ticket("vergil-name-asked", Some(key), Some(server), &format!("name:{folded}"), &card, &line, cx.clock.wall);
        self.db("a ticket", result);
        let p = self.settings.prefix.clone();
        let text = format!(
            "{}: {} joined with a name that has a word of the {rule} list in it, which takes no action: nothing was done or \
             said to them. {p}banname #{} bans the name.",
            self.settings.name,
            self.public_tag(&player.id, &player.name),
            player.number
        );
        let staff: Vec<String> = self
            .servers
            .get(&server)
            .map(|s| s.players.values().filter(|p| p.id != player.id).map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        for id in staff {
            if self.rank(cx, &id) >= Rank::Moderator {
                self.tell(server, &id, &text);
            }
        }
    }

    // ---- mutes -----------------------------------------------------------------------------------------------------

    /// Their mute, put back if the server doesn't have it (it forgets every mute when it restarts, and only mutes
    /// players who are on). A mute waiting for them starts now they're back. Not twice within 5 s. Only Huragok's own
    /// (`mutes`): an event rule's mute is on the ledger alone, never put back.
    pub(super) fn mute_again(&mut self, cx: &Cx<'_>, server: i64, player: &Player, key: i64, joined: bool) {
        if key == 0 {
            return;
        }
        let result = cx.book.start_waiting(key, player.joined);
        if self.db("a mute's start", result) > 0 && joined {
            self.log(Level::Debug, Some(server), "mute", format!("{}'s mute starts now they're back", player.name));
        }
        if player.muted && !joined {
            return;
        }
        if self.put_back.get(&player.id).is_some_and(|at| cx.clock.mono.duration_since(*at) < super::PUT_BACK_GAP) {
            return;
        }
        let now = cx.clock.wall;
        let mutes = self.db("the mutes", cx.book.mutes_of(key, now));
        let Some(mute) = mutes.iter().filter(|m| m.in_force(now)).max_by_key(|m| m.end_key()).cloned() else { return };
        // Every mute of theirs in force, as one: what any silences, a shadow mute only if every one is (P15)
        let (how, _) = crate::mute::effective(&mutes, now).unwrap_or((mute.how, mute.ends));
        self.put_back.insert(player.id.clone(), cx.clock.mono);
        let left = mute.ends.map(|ends| ends - now);
        let label = if mute.by_name == self.settings.name {
            mute.reason.split(" (").nth(1).and_then(|r| r.split(')').next()).unwrap_or("muted").to_owned()
        } else if mute.reason.is_empty() {
            format!("muted by {}", mute.by_name)
        } else {
            format!("muted by {}: {}", mute.by_name, mute.reason)
        };
        let left_text = left.map_or_else(|| "for good".to_owned(), |s| format!("{} left", crate::action::describe_left(s)));
        let notice = lore::notice("still muted").unwrap_or_default();
        let message = self.settings.message(
            "muted",
            &[("notice", &notice), ("detail", &label), ("label", &label), ("left", &left_text), ("player", &player.name)],
        );
        let args = crate::mute::mute_args(&player.id, how, left.map(|left| left.max(1)), &crate::action::sent_reason(&message));
        let line = Line { word: "mute".to_owned(), args, by: Some(self.settings.name.clone()) };
        // A mute already decided (a moderator's, a real strike's) isn't Vergil's call to make again: it's put back
        // whatever Vergil is on this server. Not on the ledger: its put-backs were 16% of it (C4)
        self.send_marked(cx, server, vec![line], Some(&format!("mute again {}", player.id)), false, Then::Nothing);
        self.log(Level::Info, Some(server), "mute", format!("{}: still muted ({label}), {left_text}", if player.name.is_empty() { &player.id[..8.min(player.id.len())] } else { &player.name }));
    }

    // ---- what's in force, at a join --------------------------------------------------------------------------------

    /// Someone on Huragok's list who got in anyway (this server's list didn't have it yet, or a kick elsewhere keeps
    /// them off every server): banned here now, or kicked and let straight back (so the server's own kick count
    /// isn't run up). Never where it was given: that server's own list rules there.
    fn standing_at_join(&mut self, cx: &Cx<'_>, server: i64, player: &Player) {
        if self.exempt(cx, &player.id) {
            return;
        }
        let now = cx.clock.wall;
        let mut targets = vec![player.id.clone()];
        targets.extend(player.ip.clone());
        let mut rows: Vec<StandingRow> = Vec::new();
        for target in &targets {
            rows.extend(self.db("what's in force", cx.book.standing_on(&["ban", "kick"], target, now)));
        }
        rows.retain(|row| row.origin != Some(server));
        if let Some(row) = rows.iter().find(|r| !r.plain_kick).cloned() {
            if self.echoes.waiting(server, crate::echo::EchoKind::Ban, &row.target(), cx.clock.mono) {
                return; // sent there a moment ago: that join was from before it landed
            }
            self.put_ban(cx, server, &row);
            return;
        }
        if let Some(row) = rows.iter().find(|r| r.plain_kick).cloned() {
            let left = row.expires.map_or(600, |e| e - now);
            let where_from = row.given_on.map(|s| self.server_name(s)).unwrap_or_else(|| "another server".to_owned());
            let reason = format!(
                "Kicked off every server by {} (on {where_from}){} You can join any server again in {}.",
                row.by_name,
                if row.reason.is_empty() { ".".to_owned() } else { format!(": {}.", crate::action::plain_kick_reason(&row.reason)) },
                crate::action::describe_left(left)
            );
            let lines = vec![
                Line::new("kick", &[&player.id, &reason], Some(&row.by_name)),
                Line::new("pardon", &[&player.id], Some(&row.by_name)),
            ];
            self.send_marked(cx, server, lines, Some(&format!("kicked elsewhere {}", player.id)), true, Then::Nothing);
            self.log(Level::Info, Some(server), "kick", format!("{} kicked here too: kicked by {} on {where_from}, {} left", player.name, row.by_name, crate::action::describe_left(left)));
        }
    }

    // ---- chat ------------------------------------------------------------------------------------------------------

    pub(super) fn chatted(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        let channel = text_of(data, "channel");
        let id = text_of(data, "id").to_lowercase();
        if channel == "server" || id.is_empty() {
            return;
        }
        let text = text_of(data, "text");
        let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id).cloned());
        let name = on.as_ref().map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| text_of(data, "name"));
        let key = cx.book.player_key(&id, &name, cx.clock.wall);
        let key = self.db("a player", key);
        let result = cx.book.add_chat(cx.clock.wall, server, (key != 0).then_some(key), &name, &channel, &text);
        self.db("chat", result);
        let rank = self.rank(cx, &id);
        let mut staff_command = false;
        let prefix = self.settings.prefix.clone();
        if let Some((word, rest)) = parse_command(&text, &prefix) {
            staff_command = self.staff_command(cx, rank, &word);
            let number = on.as_ref().map_or(0, |p| p.number);
            self.in_game(cx, server, &id, &name, number, rank, &word, rest);
        } else {
            // A line of chat (a command isn't): the chat triggers' own matching, never a strike
            self.rules_chat(cx, server, &id, &name, &channel, &text);
        }
        if staff_command || self.mode(server) == super::Mode::Off || self.settings.exempt.contains(&rank) {
            return;
        }
        let telling = self.telling_the_staff(&text, &prefix);
        let memory = self.memory.entry(id.clone()).or_default();
        let Some(heard) = memory.hear(&self.chat, cx.clock.mono, &text, self.settings.split) else { return };
        if telling && memory.quoting(cx.clock.mono) {
            return;
        }
        let only_reports = heard.hits.iter().all(|hit| self.rules.get(hit.rule).is_none_or(|r| r.report_only));
        if memory.held(cx.clock.mono, only_reports, self.settings.cooldown) {
            return;
        }
        let dry = self.mode(server) == super::Mode::DryRun;
        let rows = self.strike_rows(cx, key);
        let now = cx.clock.wall;
        let forget = self.settings.forget;
        let Some(choice) = choose(&self.rules, &heard.hits, |rule| live_strikes(&rows, rule, now, forget, dry)) else { return };
        let hit = heard.hits[choice.hit].clone();
        match choice.next {
            Next::Report => {
                if let Some(memory) = self.memory.get_mut(&id) {
                    memory.reported(cx.clock.mono);
                }
                self.report(cx, server, &id, &name, key, choice.rule, &hit, &heard.evidence, dry);
            }
            Next::Strike { number, does, then } => {
                if let Some(memory) = self.memory.get_mut(&id) {
                    memory.struck(cx.clock.mono);
                }
                self.strike(
                    cx,
                    Striking {
                        server: Some(server),
                        id,
                        name,
                        rule: choice.rule,
                        number,
                        does,
                        then,
                        source: "chat",
                        evidence: heard.evidence,
                        by: None,
                        dry,
                        picked_as: String::new(),
                        caller: None,
                    },
                );
            }
        }
    }

    /// A report or a call for an admin that says something (`!report Alice she said <word>`), while the bot is there
    /// to tell the staff: whoever's helping isn't struck for what they're reporting. With no Discord to tell, it's
    /// chat with a ! on it, as any other line.
    fn telling_the_staff(&self, text: &str, prefix: &str) -> bool {
        parse_command(text, prefix).is_some_and(|(word, rest)| {
            matches!(word.as_str(), "report" | "calladmin") && !rest.trim().is_empty() && self.bot_commands.iter().any(|b| b.name == word)
        })
    }

    /// A command line quoting a word isn't saying it: from a moderator or above, one they may use; from a
    /// probationary moderator, what they can ask for. A player's `!help <word>` is still chat.
    fn staff_command(&mut self, cx: &Cx<'_>, rank: Rank, word: &str) -> bool {
        let Some(spec) = find_spec(word) else { return false };
        let needs = self.needs(cx, spec.name, spec.rank);
        match needs {
            Needs::Off => false,
            Needs::Rank(needed) if rank == Rank::Probationary => needed <= Rank::Moderator,
            Needs::Rank(needed) => rank >= Rank::Moderator && rank >= needed,
        }
    }

    /// Their strikes, as the ladder counts them.
    pub(super) fn strike_rows(&mut self, cx: &Cx<'_>, key: i64) -> Vec<StrikeRow> {
        if key == 0 {
            return Vec::new();
        }
        let rows = self.db("the strikes", cx.book.strikes_of(key));
        rows.iter().map(|s| StrikeRow { rule: s.rule, time: s.time, dry_run: s.dry_run, pardoned: s.pardoned }).collect()
    }

    /// A word of a rule that only reports: nothing done in game, nothing said there, no strike. A ticket for the
    /// staff, who decide: how a word's said can matter more than the word.
    #[allow(clippy::too_many_arguments)] // what the ticket says
    fn report(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, key: i64, rule: i64, hit: &Hit, evidence: &str, dry: bool) {
        let rule_name = self.rules.get(rule).map_or_else(String::new, |r| r.name.clone());
        self.log(
            Level::Info,
            Some(server),
            "heard",
            format!("{name}: {rule_name} ({}), a rule that only reports → a ticket for the staff{}", hit.word, if dry { " (dry run)" } else { "" }),
        );
        let card = serde_json::json!({"rule": rule_name, "word": hit.word, "evidence": evidence, "dry_run": dry, "player": id}).to_string();
        let line = format!("{name}: {evidence}");
        let result = cx.book.open_ticket("vergil-heard", (key != 0).then_some(key), Some(server), &format!("heard:{id}"), &card, &line, cx.clock.wall);
        self.db("a ticket", result);
    }

    /// One strike, acted on: its step on every server, its row, what the player and the server read.
    pub(super) fn strike(&mut self, cx: &Cx<'_>, s: Striking) -> Struck {
        let rule = self.rules.get(s.rule).cloned();
        let rule_name = rule.as_ref().map_or_else(|| format!("rule {}", s.rule), |r| r.name.clone());
        let strike_text = rule.as_ref().map_or_else(|| format!("strike {}", s.number), |r| r.strike_text(s.number));
        let detail = format!("{rule_name}, {strike_text}");
        let mut next = match (s.does, s.then) {
            (Does::Ban, _) | (_, None) => String::new(),
            (_, Some(then)) => self.settings.message("next", &[("next", &then.describe())]),
        };
        if matches!(s.does, Does::Mute(_) | Does::MuteForGood) {
            // Muted chat never arrives, so nothing would answer them, and they'd not know why (a shadow mute tells them
            // nothing at all)
            next.push_str(&format!(" Your {} commands won't work while you're muted.", self.settings.prefix));
        }
        let notice = lore::notice(if s.does == Does::Ban { "ban" } else if s.does.removes() { "kick" } else { "mute" }).unwrap_or_default();
        let done = format!("{} on every server", s.does.describe());
        let (template, by_name, note) = match &s.by {
            Some((actor, written)) => ("manual", actor.name.clone(), if written.is_empty() { String::new() } else { format!(" ({written})") }),
            None => ("chat", String::new(), String::new()),
        };
        let message = self.settings.message(
            template,
            &[
                ("notice", &notice),
                ("detail", &detail),
                ("label", &rule_name),
                ("strike", &strike_text),
                ("action", &done),
                ("next", &next),
                ("by", &by_name),
                ("player", &s.name),
                ("note", &note),
            ],
        );
        let actor = s.by.as_ref().map(|(a, _)| a.clone()).unwrap_or_else(|| self.vergil());
        let source = if s.by.is_some() { s.source } else { "vergil" };
        let base = Act {
            kind: Kind::Mute,
            id: s.id.clone(),
            name: s.name.clone(),
            duration: None,
            reason: message.clone(),
            told: Some(message.clone()),
            by: actor.clone(),
            source,
            evidence: Some(s.evidence.clone()),
            server: s.server,
            dry: s.dry,
            picked_as: s.picked_as.clone(),
            caller: s.caller.clone(),
            starts: Starts::Now,
            quiet: true,
            how: crate::mute::MuteHow::default(),
        };
        let on_any = !self.on(&s.id).is_empty();
        let now = cx.clock.wall;
        let mut struck = Struck { away: false, waiting: false };
        let (done, expires) = match s.does {
            Does::Mute(t) => {
                struck.waiting = !on_any;
                let done = self.act(cx, Act { duration: Some(t), starts: if on_any { Starts::Now } else { Starts::WhenBack }, ..base });
                // Mutes stack: the strike's mute ends with the last of theirs
                let ends = done.muted.and_then(|(ends, _)| ends).unwrap_or(now + t as i64);
                (done, Some(ends))
            }
            Does::MuteForGood => {
                struck.waiting = !on_any;
                (self.act(cx, Act { starts: if on_any { Starts::Now } else { Starts::WhenBack }, ..base }), None)
            }
            // A shadow mute (decided 3 December 2026: the automatic ladder is mute, shadow mute, kick,
            // ban): a mute they aren't told of; what the ledger keeps is the same
            Does::ShadowMute(t) => {
                struck.waiting = !on_any;
                let how = crate::mute::MuteHow::shadow(crate::mute::MuteKind::All);
                let done = self.act(cx, Act { duration: Some(t), starts: if on_any { Starts::Now } else { Starts::WhenBack }, how, ..base });
                let ends = done.muted.and_then(|(ends, _)| ends).unwrap_or(now + t as i64);
                (done, Some(ends))
            }
            Does::ShadowMuteForGood => {
                struck.waiting = !on_any;
                let how = crate::mute::MuteHow::shadow(crate::mute::MuteKind::All);
                (self.act(cx, Act { starts: if on_any { Starts::Now } else { Starts::WhenBack }, how, ..base }), None)
            }
            Does::Kick(None) => {
                struck.away = !on_any;
                (self.act(cx, Act { kind: Kind::Kick, ..base }), None)
            }
            Does::Kick(Some(t)) => (self.act(cx, Act { kind: Kind::Ban, duration: Some(t), ..base }), Some(now + t as i64)),
            Does::KickThenMute { kick, mute } => {
                let kicked = match kick {
                    None => {
                        struck.away = !on_any;
                        self.act(cx, Act { kind: Kind::Kick, ..base.clone() })
                    }
                    Some(k) => self.act(cx, Act { kind: Kind::Ban, duration: Some(k), ..base.clone() }),
                };
                // The mute starts once they're back: after the server's own kick (its count, not ours), or once a timed
                // kick ends (audit 2026-11, 5.10)
                let starts = match kick {
                    None => Starts::WhenBack,
                    Some(k) => Starts::At(now + k as i64),
                };
                self.act(cx, Act { kind: Kind::Mute, duration: mute, starts, told: None, ..base });
                struck.waiting = true;
                (kicked, kick.and_then(|k| mute.map(|m| now + (k + m) as i64)))
            }
            Does::Ban => (self.act(cx, Act { kind: Kind::Ban, ..base }), None),
        };
        let key = cx.book.player_key(&s.id, &s.name, now);
        let key = self.db("a player", key);
        let result = cx.book.add_strike(now, s.server, key, s.rule, i64::from(s.number), s.source, &s.evidence, &actor.name, done.action, expires, s.dry, &s.does);
        self.db("a strike", result);
        let result_text = if s.dry {
            " (dry run)"
        } else if struck.away {
            " (not on now: nobody to kick; the strike counts)"
        } else if struck.waiting && !on_any {
            " (not on now: muted when they next join)"
        } else {
            ""
        };
        let who = tag(&s.name, &s.id, &s.picked_as, &done.on_server.map(|id| self.server_name(id)).unwrap_or_default(), true);
        let line = match &s.by {
            Some((actor, _)) => format!("{} gave {who} {strike_text} for {rule_name}: {} on every server{result_text}", actor.name, s.does.describe()),
            None => format!("{who}: {rule_name} {strike_text} → {} on every server{result_text}", s.does.describe()),
        };
        self.log(Level::Info, s.server, "strike", line);
        // A shadow mute is said nowhere in game: saying it would tell them
        if !s.dry
            && !s.does.shadow()
            && let Some(server) = done.on_server
        {
            let public = self.public_tag(&s.id, &s.name);
            let notice = lore::notice("caught").unwrap_or_default();
            let line = self.settings.message(
                "public",
                &[("notice", &notice), ("by", &actor.name), ("tag", &public), ("detail", &detail), ("label", &rule_name), ("strike", &strike_text), ("player", &s.name)],
            );
            if !line.trim().is_empty() {
                self.say(server, line.trim());
            }
        }
        struck
    }

    /// Vergil itself, as an actor.
    pub(super) fn vergil(&self) -> Actor {
        Actor { name: self.settings.name.clone(), key: None, rank: Rank::Admin, member: None }
    }
}
