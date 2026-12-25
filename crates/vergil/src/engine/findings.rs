//! The findings lane, wired (D35, P16-P18; `design/findings.md`): every console event passes through
//! [`crate::findings`]; what it notices is kept (`findings`) with the chat around it, said as a Vergil line (`call` for
//! a call or an accusation, so the window's alert for a call for staff is raised; `finding` for another to review;
//! `highlight`), acted on through a word rule when its type's setting names one, and posted by the bot, which follows
//! the table. `!clearfindings` (C7) and the window mark them seen.
//!
//! - **The chat around it** is Huragok's own record (`chat`, kept 30 days): up to [`BEFORE`] lines before it within
//!   [`AROUND`] seconds, the line that made it, then up to [`AFTER`] after it within [`AROUND`] seconds, gathered as
//!   they pass ([`Vergil::findings_tick`]). Kept with the finding: for good once the bot posts it (P18).
//! - **Acting (P16)**: a strike on the word rule `findings.act.<type>` names, as Vergil's own (its ladder, the ledger,
//!   the strike's card), on the server's Vergil mode (dry run records it; off doesn't act), never on an exempt rank, and
//!   only on whom the finding's own play is about: never a call, never the accused.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::commands::Caller;
use super::watching::Striking;
use super::{Cx, Level, Mode, Vergil, text_of};
use crate::book::{ChatLine, FindingRow, NewFinding, Seeing};
use crate::command::parse_command;
use crate::findings::chat::{self, Accusing, Heard};
use crate::findings::{CALL_EACH_PLAYER, CALL_EACH_TOPIC, Lane, Noticed, Type, Who};
use crate::ladder::{Next, live_strikes};
use crate::tag::{is_player_id, tag};

/// Lines of chat kept before a finding…
pub const BEFORE: usize = 20;
/// …and after it…
pub const AFTER: usize = 20;
/// …each within this many seconds of it.
pub const AROUND: i64 = 120;
/// The chat after each finding is looked for this often.
const GATHER_EVERY: Duration = Duration::from_secs(5);
/// The latest findings the window lists.
pub const LISTED: usize = 100;

/// The kill event's engine number, as text (a number or digits).
fn engine(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn line_json(line: &ChatLine, at: &str) -> Value {
    json!({"row": line.row, "time": line.time, "at": at, "name": line.name, "channel": line.channel, "text": line.text})
}

impl Vergil {
    /// The lane of a server (made as it's first needed).
    fn lane(&mut self, server: i64) -> &mut Lane {
        self.lanes.entry(server).or_default()
    }

    /// What the findings lane makes of one of a server's events; `time` as the server said it.
    pub(super) fn findings_hear(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>, time: Option<f64>) {
        let at = time.filter(|t| t.is_finite()).unwrap_or(cx.clock.wall as f64);
        match name {
            "chat" => self.chat_finding(cx, server, data, at),
            "vote" => {
                let subject = text_of(data, "subject");
                let target = subject.get(..5).filter(|start| start.eq_ignore_ascii_case("kick ")).map(|_| subject[5..].trim().to_owned());
                if text_of(data, "state") != "called" {
                    return;
                }
                let Some(target) = target else { return };
                let caller = text_of(data, "caller");
                let mut lane = self.lanes.remove(&server).unwrap_or_default();
                let found = {
                    let who = |name: &str| self.who_on(server, name);
                    lane.kick_vote(at, &caller, &target, &who)
                };
                self.lanes.insert(server, lane);
                for noticed in found {
                    self.keep_finding(cx, server, noticed, None);
                }
            }
            "kill" => {
                let engines = self.servers.get(&server).map(|s| s.engines.clone()).unwrap_or_default();
                let who = |engine: &str| engines.get(engine).cloned();
                let (killer, victim) = (engine(data.get("killer")), engine(data.get("victim")));
                let found = self.lane(server).kill(at, time.is_some(), &killer, &victim, &who);
                for noticed in found {
                    self.keep_finding(cx, server, noticed, None);
                }
            }
            // The anti-cheat's report, as 0.10.12 sends it (not in its RCON.md; seen on a real server, E6): `id`, `name`,
            // `detail` in words, `action` what it did ("blocked"), `category`
            "cheat" => {
                let who = self.cheat_subject(server, data);
                let (action, category) = (text_of(data, "action"), text_of(data, "category"));
                let mut what = text_of(data, "detail").trim().to_owned();
                if !action.trim().is_empty() {
                    what = format!("{what}; {}", action.trim()).trim_start_matches("; ").to_owned();
                }
                if !category.trim().is_empty() {
                    what = format!("{what} ({})", category.trim()).trim_start().to_owned();
                }
                if let Some(noticed) = self.lane(server).cheat(at, who, &what) {
                    self.keep_finding(cx, server, noticed, None);
                }
            }
            "phase" => {
                let server_name = self.server_name(server);
                let lane = self.lane(server);
                lane.reset();
                lane.play(&text_of(data, "map"), &text_of(data, "mode"), &server_name);
            }
            _ => {}
        }
    }

    /// A server's link changed (signed in, dropped) or it fell behind (`lagged`) at `wall`: counting starts again, and
    /// the chat after a finding there whose 2 minutes this falls in is marked interrupted (some may be missing).
    pub(super) fn findings_break(&mut self, server: i64, wall: i64) {
        self.lane(server).reset();
        self.broke_at.insert(server, wall);
    }

    /// A server's console fell more than 256 events behind and they were dropped (`lagged`): what's counted starts
    /// again, and the chat after a finding is marked interrupted.
    pub fn lagged(&mut self, cx: &Cx<'_>, server: i64) {
        self.stamp(cx);
        self.findings_break(server, cx.clock.wall);
    }

    /// What a server is playing, as its `status` says (the service's look every 30 s): kills go quiet in Infection- and
    /// SWAT-style modes (P17) even before a `phase` event says so.
    pub fn playing(&mut self, server: i64, map: &str, mode: &str) {
        if !self.servers.contains_key(&server) {
            return;
        }
        let name = self.server_name(server);
        self.lane(server).play(map, mode, &name);
    }

    /// Someone on a server by what's said of them: a player ID, or a name (any case), when exactly one player there
    /// has it; anyone else is the words as said.
    fn who_on(&self, server: i64, words: &str) -> Who {
        let words = words.trim();
        if is_player_id(words)
            && let Some(p) = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id.eq_ignore_ascii_case(words)))
        {
            return Who { id: p.id.clone(), name: p.name.clone() };
        }
        match self.named_in_vote(server, words).as_slice() {
            [(id, name)] => Who { id: id.clone(), name: name.clone() },
            _ => Who::named(words),
        }
    }

    /// Whom a `cheat` event is about: its `id` (their player ID, as 0.10.12 sends it), else its `name` on that server.
    fn cheat_subject(&self, server: i64, data: &Map<String, Value>) -> Who {
        let named = text_of(data, "name");
        let id = text_of(data, "id").to_lowercase();
        if is_player_id(&id) {
            let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id));
            let name = on.map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or(named);
            return Who { id, name };
        }
        self.who_on(server, &named)
    }

    /// A line of chat read for its shape: a call for staff or for help, or someone named to staff.
    fn chat_finding(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>, at: f64) {
        let channel = text_of(data, "channel");
        let id = text_of(data, "id").to_lowercase();
        let text = text_of(data, "text");
        if channel == "server" || id.is_empty() || parse_command(&text, &self.settings.prefix).is_some() {
            return;
        }
        let Some(heard) = chat::hear(&text) else { return };
        let name = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id)).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| text_of(data, "name"));
        let reporter = Who { id: id.clone(), name: if name.is_empty() { "someone".to_owned() } else { name } };
        let said: String = chat::normalise(&text).chars().take(300).collect();
        let (kind, about, title, topic) = match heard {
            Heard::Call { help } => {
                let title = format!("{} {}", reporter.name, if help { "asked for help" } else { "called for staff" });
                (Type::Call, None, title, if help { "help".to_owned() } else { "staff".to_owned() })
            }
            Heard::Accuses { target, how } => {
                let about = target.as_deref().map(|words| self.who_on(server, words));
                let shown = about.as_ref().map(|w| w.name.clone());
                let title = match (how, &shown) {
                    (Accusing::Remove(verb), Some(target)) => format!("{} asked staff to {verb} {target}", reporter.name),
                    (Accusing::Remove(verb), None) => format!("{} asked staff to {verb} someone they didn't name", reporter.name),
                    (Accusing::Cheats, Some(target)) => format!("{} says {target} is cheating", reporter.name),
                    (Accusing::Cheats, None) => format!("{} says someone is cheating, naming nobody", reporter.name),
                };
                let topic = about.as_ref().map_or_else(|| "someone".to_owned(), |w| format!("player:{}", if w.known() { w.id.clone() } else { w.name.to_lowercase() }));
                (Type::Accusation, about, title, topic)
            }
        };
        let keys = [(format!("by:{id}:{}", kind.word()), CALL_EACH_PLAYER), (format!("topic:{topic}"), CALL_EACH_TOPIC)];
        if !self.lane(server).allow(at, &keys) {
            return;
        }
        let detail = format!("They said: \"{said}\" (player chat, as typed). Read the chat around it before acting.");
        let noticed = Noticed { kind, about, by: Some(reporter), title, detail, acts_on: Vec::new() };
        self.keep_finding(cx, server, noticed, Some(id));
    }

    /// A finding kept: the chat around it (one to review), acted on if its type's setting says so, said as a line.
    /// `trigger`: the speaker of the line of chat that made it (the newest line there).
    fn keep_finding(&mut self, cx: &Cx<'_>, server: i64, n: Noticed, trigger: Option<String>) {
        let now = cx.clock.wall;
        let key = |vergil: &mut Vergil, who: &Option<Who>| -> Option<i64> {
            let who = who.as_ref().filter(|w| w.known())?;
            let key = vergil.db("a player", cx.book.player_key(&who.id, &who.name, now));
            (key != 0).then_some(key)
        };
        let (player, by_player) = (key(self, &n.about), key(self, &n.by));
        let (evidence, until) = if n.kind.review() { (Some(self.chat_before(cx, server, trigger.as_deref()).to_string()), Some(now + AROUND)) } else { (None, None) };
        let acted = self.act_on_finding(cx, server, &n);
        let row = NewFinding {
            time: now,
            server: Some(server),
            kind: n.kind.word().to_owned(),
            review: n.kind.review(),
            player,
            name: n.about.as_ref().map(|w| w.name.clone()).unwrap_or_default(),
            by_player,
            by_name: n.by.as_ref().map(|w| w.name.clone()).unwrap_or_default(),
            title: n.title.clone(),
            detail: n.detail.clone(),
            unverified: n.kind.unverified().map(str::to_owned),
            evidence,
            capture_until: until,
            acted: acted.clone(),
        };
        let id = self.db("a finding", cx.book.add_finding(&row));
        let server_name = self.server_name(server);
        let tag_of = |who: &Who| {
            let number = self.servers.get(&server).and_then(|s| s.players.values().find(|p| who.known() && p.id == who.id)).map(|p| format!("#{}", p.number)).unwrap_or_default();
            if who.known() { tag(&who.name, &who.id, &number, &server_name, false) } else { who.name.clone() }
        };
        // Its line, by the player's tag (never what was said: that's chat's to keep, P18)
        let line = match (n.kind, &n.by, &n.about) {
            (Type::Call, Some(by), _) => n.title.replacen(&by.name, &tag_of(by), 1),
            (Type::Accusation, Some(by), about) => {
                let line = n.title.replacen(&by.name, &tag_of(by), 1);
                match about.as_ref().filter(|w| w.known()) {
                    Some(about) => line.replacen(&format!(" {}", about.name), &format!(" {}", tag_of(about)), 1),
                    None => line,
                }
            }
            _ => n.title.clone(),
        };
        let unverified = if n.kind.unverified().is_some() { " (unverified)" } else { "" };
        let acted = acted.map(|a| format!("; acted on: {a}")).unwrap_or_default();
        let (level, kind) = match n.kind {
            Type::Call | Type::Accusation => (Level::Warning, "call"),
            Type::KillBurst => (Level::Info, "highlight"),
            _ => (Level::Warning, "finding"),
        };
        self.log(level, Some(server), kind, format!("{line}{unverified} (finding {id}){acted}"));
    }

    /// The chat before a finding on a server, as its evidence starts (JSON): the last [`BEFORE`] lines within
    /// [`AROUND`] seconds (since Huragok's console signed in), and the line that made it (`trigger`'s, the newest).
    fn chat_before(&mut self, cx: &Cx<'_>, server: i64, trigger: Option<&str>) -> Value {
        let now = cx.clock.wall;
        let joined = self.link_since.get(&server).copied().unwrap_or(i64::MIN);
        let since = (now - AROUND).max(joined);
        let top = self.db("chat", cx.book.chat_top());
        let mut lines = self.db("chat", cx.book.chat_before(server, since, top, BEFORE + 2));
        let said = trigger.and_then(|_| lines.pop());
        let busy = lines.len() > BEFORE;
        if busy {
            lines.drain(..lines.len() - BEFORE);
        }
        let mut shown: Vec<Value> = lines.iter().map(|l| line_json(l, "before")).collect();
        shown.extend(said.iter().map(|l| line_json(l, "trigger")));
        json!({
            "status": "collecting",
            "since": since,
            "until": now + AROUND,
            "after_row": top,
            "busy": busy,
            "partial": joined > now - AROUND,
            "lines": shown,
        })
    }

    /// Acting on a finding (P16): a strike on the rule its type's setting names, for each it's about. What it did, in
    /// a few words; `None` when it doesn't act.
    fn act_on_finding(&mut self, cx: &Cx<'_>, server: i64, n: &Noticed) -> Option<String> {
        if !n.kind.may_act() || n.acts_on.is_empty() {
            return None;
        }
        let rule_id = self.settings.acts_through(n.kind)?;
        let Some(rule) = self.rules.get(rule_id).cloned() else {
            if self.findings_unruled.insert(rule_id) {
                let key = n.kind.setting().unwrap_or_default();
                self.log(Level::Warning, None, "log", format!("{key} names word rule {rule_id}, which isn't in force: these findings only report until it names one that is"));
            }
            return None;
        };
        let mode = self.mode(server);
        if mode == Mode::Off {
            return Some("nothing: Vergil is off on this server".to_owned());
        }
        let dry = mode == Mode::DryRun;
        let now = cx.clock.wall;
        let mut done = Vec::new();
        for who in &n.acts_on {
            if self.exempt(cx, &who.id) {
                done.push(format!("{}: their rank is never caught", who.name));
                continue;
            }
            let key = self.db("a player", cx.book.player_key(&who.id, &who.name, now));
            let rows = self.strike_rows(cx, key);
            match rule.next(live_strikes(&rows, rule.id, now, self.settings.forget, dry)) {
                Next::Report => done.push(format!("{}: the {} rule only reports", who.name, rule.name)),
                Next::Strike { number, does, then } => {
                    self.strike(
                        cx,
                        Striking {
                            server: Some(server),
                            id: who.id.clone(),
                            name: who.name.clone(),
                            rule: rule.id,
                            number,
                            does,
                            then,
                            source: "finding",
                            evidence: format!("{}: {}", n.title, n.detail),
                            by: None,
                            dry,
                            picked_as: String::new(),
                            caller: None,
                        },
                    );
                    let would = if dry { " (dry run: would have)" } else { "" };
                    done.push(format!("{} got {} on {}: {}{would}", who.name, rule.strike_text(number), rule.name, does.describe()));
                }
            }
        }
        (!done.is_empty()).then(|| done.join("; "))
    }

    /// The chat after each finding gathered once its 2 minutes are up, or its 20 lines are in (every few seconds).
    pub(super) fn findings_tick(&mut self, cx: &Cx<'_>) {
        let now = cx.clock.mono;
        if self.gathered.is_some_and(|at| now.duration_since(at) < GATHER_EVERY) {
            return;
        }
        self.gathered = Some(now);
        for finding in self.db("the findings", cx.book.findings_capturing(None)) {
            self.gather(cx, finding);
        }
    }

    /// The chat after a finding, put with it once its time is up or its lines are in: "interrupted" when the link
    /// dropped (or the server's events fell behind) meanwhile.
    fn gather(&mut self, cx: &Cx<'_>, finding: FindingRow) {
        let now = cx.clock.wall;
        let mut evidence: Value = finding.evidence.as_deref().and_then(|e| serde_json::from_str(e).ok()).unwrap_or_else(|| json!({"lines": []}));
        let until = finding.capture_until.unwrap_or(now);
        let after_row = evidence.get("after_row").and_then(Value::as_i64).unwrap_or(i64::MAX);
        let after = match finding.server {
            Some(server) => self.db("chat", cx.book.chat_after(server, after_row, until, AFTER)),
            None => Vec::new(),
        };
        let full = after.len() >= AFTER;
        if !full && now < until && finding.server.is_some() {
            return; // still gathering
        }
        let broken = finding.server.and_then(|s| self.broke_at.get(&s)).is_some_and(|at| *at >= finding.time && *at <= until);
        let status = if full { "limited" } else if broken { "interrupted" } else { "complete" };
        if let Some(lines) = evidence.get_mut("lines").and_then(Value::as_array_mut) {
            lines.extend(after.iter().map(|l| line_json(l, "after")));
        }
        evidence["status"] = json!(status);
        self.db("a finding", cx.book.set_evidence(finding.id, &evidence.to_string(), None));
        // Posted already: the chat after it goes on its ticket too, kept with it for good
        if let Some(ticket) = finding.ticket {
            let count = if after.len() == 1 { "1 line".to_owned() } else { format!("{} lines", after.len()) };
            let mut text = match (after.is_empty(), status) {
                (true, "interrupted") => "No chat came after it; Huragok's link to the server dropped meanwhile, so some may be missing.".to_owned(),
                (true, _) => "Nobody said anything in the 2 minutes after it.".to_owned(),
                (false, "interrupted") => format!("The chat after it ({count}; Huragok's link to the server dropped meanwhile, so some may be missing):"),
                (false, "limited") => format!("The chat after it ({count}; more came within the 2 minutes):"),
                (false, _) => format!("The chat in the 2 minutes after it ({count}):"),
            };
            for line in &after {
                text.push_str(&format!("\n{}: {} ({} s after)", line.name, line.text, (line.time - finding.time).max(0)));
            }
            self.db("a ticket's line", cx.book.add_ticket_line(ticket, now, &text));
        }
    }

    /// `!clearfindings <number | player | all>` (C7): findings marked seen, one, everything about or by a player, or
    /// everything; who and how many said.
    pub(super) fn clear_findings(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        let rest = rest.trim().trim_start_matches('#');
        let mut about = String::new();
        let which = if rest.is_empty() {
            c.reply(format!("Use: {p}clearfindings <number | player | all>. The window's Moderation page lists the findings with their numbers."));
            return;
        } else if rest.eq_ignore_ascii_case("all") {
            Seeing::All
        } else if let Ok(number) = rest.parse::<i64>() {
            if self.db("the findings", cx.book.finding(number)).is_none() {
                c.reply(format!("There's no finding {number}: it may have gone with chat's 30 days."));
                return;
            }
            Seeing::One(number)
        } else {
            let Some((target, _, _)) = self.target(cx, c, rest, crate::find::Scope::Seen, false, &|_| false) else { return };
            let key = self.db("a player", cx.book.player(&target.id)).map(|p| p.key);
            about = tag(&target.name, &target.id, "", "", false);
            match key {
                Some(key) => Seeing::Player(key),
                None => {
                    c.reply(format!("No finding names {about}."));
                    return;
                }
            }
        };
        let seen = self.db("the findings", cx.book.see_findings(which, &c.name, cx.clock.wall));
        let what = match which {
            Seeing::One(n) => format!("finding {n}"),
            Seeing::Player(_) => format!("the findings about or by {about}"),
            Seeing::Ticket(n) => format!("the findings of ticket {n}"),
            Seeing::All => "every finding".to_owned(),
        };
        if seen.is_empty() {
            c.reply(format!("Nothing to clear: {what} was seen already."));
            return;
        }
        let count = if seen.len() == 1 { "1 finding".to_owned() } else { format!("{} findings", seen.len()) };
        self.log(Level::Info, c.server, "finding.seen", format!("{} cleared {count} ({what})", c.name));
        c.reply(format!("Cleared {count}: marked seen, by you."));
    }
}
