//! Acting: every warn, mute, unmute, kick, ban, unban and let-back goes through [`Vergil::act`], whoever asks (a
//! strike, a moderator's command, the local connection). One place means one ledger, one dry-run rule, and players
//! always reading who acted.
//!
//! - **Recorded as it's decided**, before any server answers: whatever happens to whoever asked, it's on the record
//!   (`test_a_ban_sent_as_its_handler_runs_out_of_time_is_still_recorded`). The server's answer fills in `ok` and
//!   `reply` later.
//! - **Every server** (C2): a ban, a timed kick and an unban go to every server whose console is up (and to the others
//!   as they connect); a mute, an unmute, a plain kick and a let-back go wherever the player is, and Huragok's own list
//!   follows them to every server they join (`standing`, `mutes`).
//! - **A ban is for good; anything timed is a kick** (the server's timed ban underneath). A ban for good takes every
//!   rank but faculty with it.
//! - **Lifts stay narrow.** Letting someone back from a timed kick never lifts a ban for good: with one in force,
//!   nothing is sent (the server's unban would lift both, audit 2026-11, 5.2).

use serde_json::Value;

use super::{Cx, Level, Line, Then, Vergil};
use crate::action::{EVERY_SERVER_NOTE, Kind, describe_left, expires_at, kick_reason, sent_reason, shown_kind, time_at};
use crate::book::{NewAction, StandingRow};
use crate::echo::EchoKind;
use crate::mute::{MuteHow, effective, mute_args};
use crate::rank::Rank;
use crate::tag::{is_player_id, tag};
use crate::who::{acting_name, by_a_person, who};

/// Who acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    /// As players read it, and as the console records it ("Alice (RCON)").
    pub name: String,
    /// Their `players.id`, when they're a player.
    pub key: Option<i64>,
    /// Their rank.
    pub rank: Rank,
    /// The Discord member's ID, when they act from Discord (the ledger's `by_member`).
    pub member: Option<String>,
}

/// When a mute starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Starts {
    /// Now: they're on.
    Now,
    /// When they're next on (after the server's own kick, or given while they were away).
    WhenBack,
    /// Once a timed kick ends.
    At(i64),
}

/// One action, as asked.
#[derive(Clone, Debug)]
pub(crate) struct Act {
    pub kind: Kind,
    /// A player ID, or an address (an unban).
    pub id: String,
    pub name: String,
    /// A mute's time, a kick's (a timed ban underneath).
    pub duration: Option<u64>,
    /// What the ledger keeps.
    pub reason: String,
    /// What the player reads, if not the reason.
    pub told: Option<String>,
    pub by: Actor,
    pub source: &'static str,
    pub evidence: Option<String>,
    /// Where it ran: the server a command was typed on; `None` from outside a game.
    pub server: Option<i64>,
    pub dry: bool,
    pub picked_as: String,
    /// Who to tell if a server refuses it.
    pub caller: Option<(i64, String)>,
    pub starts: Starts,
    /// Its message says how far it reaches itself (Vergil's own): no "(every server)" after it.
    pub quiet: bool,
    /// A mute's kind, and whether they're told (P15): a plain one for everything else.
    pub how: MuteHow,
}

/// What an action did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Done {
    /// Its case number, when it's on the ledger.
    pub action: Option<i64>,
    /// The server the player was on.
    pub on_server: Option<i64>,
    /// The servers it was sent to.
    pub sent: Vec<i64>,
    /// A mute started: when every mute of theirs ends now, in all (`None` inside: for good), and whether this one's
    /// time was added to one already on (mutes stack).
    pub muted: Option<(Option<i64>, bool)>,
}

fn is_address(text: &str) -> bool {
    text.parse::<std::net::IpAddr>().is_ok()
}

impl Vergil {
    /// One action: recorded, then sent (unless it's a dry run), Huragok's own list kept in step. Its ledger row and what
    /// it puts in force or lifts are written as one (the audit of 7 December 2026, A17: a kill between them left a
    /// ledger row with nothing in force); what's sent goes only once it's done.
    pub(crate) fn act(&mut self, cx: &Cx<'_>, a: Act) -> Done {
        let result = cx.book.begin_one();
        self.db("an action", result);
        let done = self.act_now(cx, a);
        let result = cx.book.end_one();
        self.db("an action", result);
        done
    }

    fn act_now(&mut self, cx: &Cx<'_>, a: Act) -> Done {
        if a.id.trim().is_empty() {
            // Nobody named: never a player with an empty ID, nor a lift of nothing said as done (the audit of 7
            // December 2026, A5)
            self.log(Level::Warning, a.server, "moderation", format!("{} by {}: no player or address named, nothing done", a.kind.word(), a.by.name));
            return Done::default();
        }
        let now = cx.clock.wall;
        let address = is_address(&a.id);
        let key = if address {
            0
        } else {
            let result = cx.book.player_key(&a.id, &a.name, now);
            self.db("a player", result)
        };
        let on: Vec<i64> = if address { Vec::new() } else { self.on(&a.id).into_iter().map(|(s, _)| s).collect() };
        let on_server = on.first().copied();
        if a.kind == Kind::Kick && on.is_empty() {
            return Done::default(); // the server's plain kick needs them on: nobody to kick
        }
        let duration = a.duration.map(|d| d as i64);
        let expires = match (a.kind, a.starts) {
            (Kind::Mute, Starts::Now) | (Kind::Ban, _) => duration.map(|d| now + d),
            (Kind::Mute, Starts::At(at)) => duration.map(|d| at + d),
            (Kind::Kick, _) => Some(now + 600),
            _ => None,
        };
        let waiting = a.kind == Kind::Mute && (a.starts == Starts::WhenBack || on.is_empty() && a.starts == Starts::Now);
        let reply = if a.dry {
            Some("dry run: not sent".to_owned())
        } else if waiting {
            Some("not on now: as they next join".to_owned())
        } else {
            None
        };
        let record = NewAction {
            time: now,
            kind: a.kind.word().to_owned(),
            player: (key != 0).then_some(key),
            target_ip: address.then(|| a.id.clone()),
            server: a.server,
            on_server,
            reach: if a.kind == Kind::Warn { "one" } else { "every" },
            by_player: a.by.key,
            by_name: a.by.name.clone(),
            by_rank: Some(a.by.rank.word().to_owned()),
            by_member: a.by.member.clone(),
            source: a.source.to_owned(),
            reason: a.reason.clone(),
            duration: if matches!(a.kind, Kind::Mute | Kind::Ban) { duration } else { None },
            expires: if a.kind == Kind::Kick { None } else { expires },
            evidence: a.evidence.clone(),
            dry_run: a.dry,
            ok: true,
            reply,
            picked_as: (!a.picked_as.is_empty()).then(|| a.picked_as.clone()),
        };
        let result = cx.book.record(&record);
        let action = self.db("an action", result);
        let action = (action != 0).then_some(action);
        self.acts += 1;
        let shown = shown_kind(a.kind, if a.kind == Kind::Ban { duration } else { None });
        let who_tag = if address { a.id.clone() } else { tag(&a.name, &a.id, &a.picked_as, &on_server.map(|s| self.server_name(s)).unwrap_or_default(), true) };
        let mut done = Done { action, on_server, sent: Vec::new(), muted: None };
        if a.dry {
            self.log(Level::Info, a.server, "moderation", format!("would {shown} {who_tag} (dry run) by {} via {}", a.by.name, a.source));
            return done;
        }
        let said = a.told.clone().unwrap_or_else(|| {
            if a.quiet || !matches!(a.kind, Kind::Mute | Kind::Kick | Kind::Ban) {
                a.reason.clone()
            } else {
                format!("{} {EVERY_SERVER_NOTE}", a.reason.trim_end()).trim().to_owned()
            }
        });
        let by = Some(a.by.name.as_str());
        match a.kind {
            Kind::Warn => {
                let text = if a.reason.is_empty() { format!("Warning from {}.", a.by.name) } else { format!("Warning from {}: {}", a.by.name, a.reason) };
                let text = lore::callout("warn", &text).unwrap_or(text);
                if on.is_empty() {
                    let result = cx.book.add_notice(key, &text, now);
                    self.db("a notice", result);
                } else {
                    for server in &on {
                        self.tell(*server, &a.id, &text);
                    }
                }
            }
            Kind::Mute => {
                let starts = match a.starts {
                    Starts::Now if !on.is_empty() => Some(now),
                    Starts::At(at) => Some(at),
                    _ => None,
                };
                // Mutes stack (decided 3 December 2026): one on top of one already on adds its time, whatever it
                // silences; nothing is refused for being weaker
                let stacked = starts.is_some_and(|s| !self.db("the mutes", cx.book.mutes_of(key, s)).iter().all(|m| !m.in_force(s)));
                let result = cx.book.add_mute(key, action, now, &a.by.name, &a.reason, duration, starts, a.how);
                self.db("a mute", result);
                if starts == Some(now) {
                    // The server holds one mute: what every one of theirs in force silences (a lighter kind never
                    // loosens a wider one; a shadow mute only while every one is: one they were told of, they know
                    // of), until the last of them ends
                    let mutes = self.db("the mutes", cx.book.mutes_of(key, now));
                    let (how, ends) = effective(&mutes, now).unwrap_or((a.how, duration.map(|d| now + d)));
                    done.muted = Some((ends, stacked));
                    let left = ends.map(|ends| (ends - now).max(1));
                    for (i, server) in on.iter().enumerate() {
                        let reason = if left.is_none() { sent_reason(&said) } else { said.clone() };
                        let args = mute_args(&a.id, how, left, &reason);
                        let line = Line { word: "mute".to_owned(), args, by: by.map(str::to_owned) };
                        let then = if i == 0 { self.action_then(&a, action, "mute") } else { Then::Nothing };
                        self.send_marked(cx, *server, vec![line], None, false, then);
                        done.sent.push(*server);
                    }
                }
            }
            Kind::Unmute => {
                let result = cx.book.lift_mutes(key, &a.by.name, now);
                self.db("a mute lifted", result);
                // Every server, not only where they are: each keeps its own copy through a rejoin (0.10.12's
                // mutes.json), so one they left still held it (the audit of 7 December 2026, A6). Where they are
                // answers for the ledger
                for server in self.connected_servers() {
                    let then = if Some(server) == on_server { self.action_then(&a, action, "unmute") } else { Then::Nothing };
                    self.send_marked(cx, server, vec![Line::new("unmute", &[&a.id], by)], None, false, then);
                    done.sent.push(server);
                }
            }
            Kind::Kick => {
                let result = cx.book.stand("kick", Some(key), None, action, now, expires);
                self.db("a kick on Huragok's list", result);
                for (i, server) in on.iter().enumerate() {
                    let then = if i == 0 { self.action_then(&a, action, "kick") } else { Then::Nothing };
                    self.send_marked(cx, *server, vec![Line::new("kick", &[&a.id, &said], by)], None, false, then);
                    done.sent.push(*server);
                }
            }
            Kind::Ban => {
                let timed = duration.is_some();
                let kind = if timed { "kick" } else { "ban" };
                let (player, ip) = if address { (None, Some(a.id.as_str())) } else { (Some(key), None) };
                let result = cx.book.stand(kind, player, ip, action, now, expires);
                self.db("a ban on Huragok's list", result);
                let said = match (a.told.as_ref(), a.duration) {
                    (None, Some(d)) if !a.quiet => kick_reason(d, &a.reason),
                    _ => said.clone(),
                };
                // While the bot takes appeals of it, what the message adds: how to appeal, with their code
                let note = self.appeal_note.clone().filter(|n| !address && n.kinds.iter().any(|k| k == kind));
                let said = match note {
                    Some(note) => {
                        let text = if note.text.contains("{code}") {
                            let code = self.db("an appeal code", cx.book.appeal_code(key, &a.id, now).map(Some));
                            note.text.replace("{code}", &code.unwrap_or_default())
                        } else {
                            note.text.clone()
                        };
                        format!("{} {}", said.trim_end(), text.trim()).trim().to_owned()
                    }
                    None => said,
                };
                let mut targets = self.connected_servers();
                targets.sort_by_key(|s| Some(*s) != on_server.or(a.server));
                for (i, server) in targets.iter().enumerate() {
                    let mut args = vec![a.id.clone()];
                    if let Some(d) = duration {
                        args.push(format!("{d}s"));
                    }
                    args.push(if timed { said.clone() } else { sent_reason(&said) });
                    let line = Line { word: "ban".to_owned(), args, by: by.map(str::to_owned) };
                    let then = if i == 0 { self.action_then(&a, action, shown) } else { Then::Nothing };
                    self.send_marked(cx, *server, vec![line], None, false, then);
                    done.sent.push(*server);
                }
                if !timed && !address {
                    self.ranks_go_with_a_ban(cx, key, &a.id, &a.name);
                }
            }
            Kind::Unban => {
                let result = cx.book.lift(&["ban", "kick"], &a.id, &a.by.name, now);
                self.db("a ban lifted", result);
                for (i, server) in self.connected_servers().iter().enumerate() {
                    let then = if i == 0 { self.action_then(&a, action, "unban") } else { Then::Nothing };
                    self.send_marked(cx, *server, vec![Line::new("unban", &[&a.id], by)], None, false, then);
                    done.sent.push(*server);
                }
            }
            Kind::Pardon => {
                let kicks = self.db("what's in force", cx.book.standing_on(&["kick"], &a.id, now));
                let banned = !self.db("what's in force", cx.book.standing_on(&["ban"], &a.id, now)).is_empty();
                for row in &kicks {
                    let result = cx.book.lift_one(row.id, &a.by.name, now);
                    self.db("a kick lifted", result);
                }
                // A timed kick is the server's timed ban: its unban lets them back, unless a ban for good stands (the
                // server's unban would lift that too). A plain kick is the server's own block: its pardon. Both in
                // force, both (the audit of 7 December 2026, A10: only the unban went, and the block stood)
                let timed = kicks.iter().any(|r| !r.plain_kick);
                let plain = kicks.iter().any(|r| r.plain_kick) || !timed;
                let mut words = Vec::new();
                if timed && !banned {
                    words.push("unban");
                }
                if plain {
                    words.push("pardon");
                }
                if !words.is_empty() {
                    // Every server's answer counts: let back where any of them lets them back (0.10.12 refuses a
                    // pardon where they weren't kicked, so the first server's answer alone wasn't the one that mattered)
                    let servers = self.connected_servers();
                    if let Some(action) = action
                        && !servers.is_empty()
                    {
                        let what = format!("let back {}", if a.name.is_empty() { a.id.clone() } else { a.name.clone() });
                        self.letting_back.insert(action, super::LetBack { waiting: servers.len(), back: Vec::new(), refused: Vec::new(), caller: a.caller.clone(), what });
                    }
                    for server in servers {
                        let then = action.map_or(Then::Nothing, |action| Then::LetBack { action });
                        let lines = words.iter().map(|word| Line::new(word, &[&a.id], by)).collect();
                        self.send_marked(cx, server, lines, None, false, then);
                        done.sent.push(server);
                    }
                }
            }
        }
        let reach = if matches!(a.kind, Kind::Warn) { String::new() } else { " → every server".to_owned() };
        let reason = if a.reason.is_empty() || a.source == "vergil" { String::new() } else { format!(" ({})", a.reason) };
        let lasting = duration.map(|d| format!(" for {}", crate::time::describe_time(d as u64))).unwrap_or_default();
        self.log(
            Level::Info,
            a.server.or(on_server),
            "moderation",
            format!("{shown} {who_tag}{lasting}{reason} by {} via {}{reach}{}", a.by.name, a.source, if waiting { ": as they next join" } else { "" }),
        );
        done
    }

    fn action_then(&self, a: &Act, action: Option<i64>, what: &str) -> Then {
        match action {
            Some(action) => Then::Action { action, caller: a.caller.clone(), what: format!("{what} {}", if a.name.is_empty() { a.id.clone() } else { a.name.clone() }) },
            None => Then::Nothing,
        }
    }

    /// A ban for good takes every rank but faculty's and the host's with it: the rank goes with the right to play (decided
    /// 19 October 2026). Faculty and the host are changed only on the host's own machine (D24).
    pub(super) fn ranks_go_with_a_ban(&mut self, cx: &Cx<'_>, key: i64, id: &str, name: &str) {
        let rank = self.db("a rank", cx.book.rank_of(key));
        match rank {
            Rank::Player => {}
            Rank::Faculty | Rank::Host => {
                let line = format!("{name} ({}) was banned; their rank stays: faculty and the host are changed only by the host, in Huragok", rank.word());
                self.log(Level::Warning, None, "rank", line);
            }
            old => {
                let by = self.settings.name.clone();
                self.set_rank(cx, key, id, old, Rank::Player, &by, None);
                self.log(Level::Info, None, "rank", format!("{name} was banned, and their {} rank went with it", old.said()));
            }
        }
    }

    /// One rank now, every server's lists kept in step: an admin made or unmade on each server's own admin list; on a
    /// server with roles, the role the rank is given as (D17), which replaces the vote-kick immune list there (D22); on
    /// one without, the immune list for everyone with a rank, and faculty on its admin list (faculty are admins on every
    /// server, D22: where there are roles, their own role's `preset:admin` makes them so). `skip`: a server that
    /// announced the change, so has it.
    #[allow(clippy::too_many_arguments)] // a rank change's parts
    pub(super) fn set_rank(&mut self, cx: &Cx<'_>, key: i64, id: &str, old: Rank, new: Rank, by: &str, skip: Option<i64>) {
        let now = cx.clock.wall;
        let result = cx.book.set_rank(key, new, by, now);
        self.db("a rank", result);
        if old == Rank::Probationary && new < Rank::Probationary {
            // Their requests go with the rank, however it went: a ban for good, a role taken off on a server, not only
            // !demote and the window (the audit of 7 December 2026, A8)
            self.drop_requests(cx, key, by);
        }
        if new >= Rank::Member {
            let result = cx.book.stand("immune", Some(key), None, None, now, None);
            self.db("the immune list", result);
        } else {
            let result = cx.book.lift(&["immune"], id, by, now);
            self.db("the immune list", result);
        }
        for server in self.connected_servers().into_iter().filter(|s| Some(*s) != skip) {
            let mut lines = Vec::new();
            let no_roles = self.no_roles(server);
            // Faculty and the host are admins on every server: by their own role where there are roles (D22, D24)
            let on_admin_list = |rank: Rank| rank == Rank::Admin || (no_roles && rank >= Rank::Faculty);
            if on_admin_list(new) && !on_admin_list(old) {
                lines.push(Line::new("admin", &["add", id], Some(by)));
            }
            if on_admin_list(old) && !on_admin_list(new) {
                lines.push(Line::new("admin", &["remove", id], Some(by)));
            }
            // The immune list only where there are no roles; Huragok's own entry still comes off a rank that's gone
            let has = self.servers.get(&server).and_then(|s| s.has_immune) != Some(false);
            if has && no_roles && old < Rank::Member && new >= Rank::Member {
                lines.push(Line::new("immune", &["add", id], Some(&self.settings.name.clone())));
            }
            if has && old >= Rank::Member && new < Rank::Member {
                lines.push(Line::new("immune", &["remove", id], Some(&self.settings.name.clone())));
            }
            // A block the new rank needs that the server lacks: written, then every rank put on once it has reloaded
            if !self.put_needed_roles(cx, server) {
                lines.extend(self.role_lines(server, id, old, new));
            }
            if !lines.is_empty() {
                self.send_marked(cx, server, lines, None, false, Then::Nothing);
            }
        }
    }

    // ---- every server's lists against Huragok's (C1) ---------------------------------------------------------------

    /// One ban of Huragok's list onto a server's own, for the time it has left, as its giver gave it.
    pub(super) fn put_ban(&mut self, cx: &Cx<'_>, server: i64, row: &StandingRow) {
        let target = row.target();
        if target.is_empty() {
            return;
        }
        let mut args = vec![target.clone()];
        if let Some(expires) = row.expires {
            let left = expires - cx.clock.wall;
            if left <= 0 {
                return;
            }
            args.push(format!("{left}s"));
        }
        let reason = if row.reason.is_empty() { "banned on every server".to_owned() } else { row.reason.clone() };
        args.push(if row.expires.is_none() { sent_reason(&reason) } else { reason });
        let by = (!row.by_name.is_empty()).then_some(row.by_name.as_str());
        let line = Line { word: "ban".to_owned(), args, by: by.map(str::to_owned) };
        self.send_marked(cx, server, vec![line], None, false, Then::Nothing);
        let shown = if is_player_id(&target) { tag(&row.name, &target, "", "", true) } else { target.clone() };
        // A ban whose giver isn't known (one the Python version brought with no name) says no "(by )"
        let given = by.map(|name| format!(" (by {name})")).unwrap_or_default();
        self.log(Level::Info, Some(server), "moderation", format!("the ban on {shown}{given} put on this server's list"));
    }

    /// A server's lists looked at against Huragok's: as its console connects, and every ten minutes.
    pub(super) fn check_lists(&mut self, cx: &Cx<'_>, server: i64) {
        let Some(view) = self.servers.get_mut(&server) else { return };
        if !view.connected {
            return;
        }
        view.checked = Some(cx.clock.mono);
        // Its roles first: whether it has them decides its admin and immune lists (D22)
        if self.servers.get(&server).is_some_and(|s| s.has_roles != Some(false)) {
            self.send(server, vec![Line::new("role", &["list"], None)], Some("roles"), false, Then::Roles);
        }
        self.send(server, vec![Line::new("bans", &[], None)], Some("bans"), false, Then::Bans);
        self.send(server, vec![Line::new("admin", &[], None)], Some("admins"), false, Then::Admins);
        self.send(server, vec![Line::new("immune", &["list"], None)], Some("immune"), false, Then::Immune);
        self.send(server, vec![Line::new("vpn", &[], None)], Some("vpn"), false, Then::Vpn);
    }

    /// The server's program has no roles (it answered `role` with "Unknown command": before 0.10.10). Not known yet is
    /// taken as having them: every server is meant to run 0.10.12 or later (D22).
    pub(super) fn no_roles(&self, server: i64) -> bool {
        self.servers.get(&server).is_some_and(|s| s.has_roles == Some(false))
    }

    /// A server's ban list: a ban or timed kick of Huragok's it lacks is put on; one Huragok's list let go of while it
    /// was away is taken off; one of its own that Huragok's doesn't have (a `/ban` given while Huragok was down) is
    /// taken in, and so goes on every server's.
    pub(super) fn bans_listed(&mut self, cx: &Cx<'_>, server: i64, data: &Value) {
        let now = cx.clock.wall;
        let entries = |key: &str| data.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let players: Vec<Value> = entries("players").into_iter().filter(|e| e.get("id").and_then(Value::as_str).is_some()).collect();
        let linked: Vec<Value> = players.iter().filter_map(|e| e.get("group").cloned()).filter(|g| !g.is_null()).collect();
        // 0.10.12's `bans` gives no group: an address banned with a player has their name, giver and reason
        let same = |a: &Value, b: &Value, key: &str| a.get(key).and_then(Value::as_str) == b.get(key).and_then(Value::as_str);
        let with_a_player = |ip: &Value| match ip.get("group").filter(|g| !g.is_null()) {
            Some(group) => linked.contains(group),
            None => players.iter().any(|p| {
                p.get("name").and_then(Value::as_str).is_some_and(|n| !n.is_empty()) && same(p, ip, "name") && same(p, ip, "banned_by") && same(p, ip, "reason")
            }),
        };
        let mut have: Vec<(String, Value)> = Vec::new();
        for entry in players.iter().chain(entries("ips").iter()) {
            let target = entry.get("id").or_else(|| entry.get("ip")).and_then(Value::as_str).unwrap_or("").to_lowercase();
            let own = entry.get("id").is_some() || !with_a_player(entry);
            if !target.is_empty() && own {
                have.push((target, entry.clone())); // an address linked to a player's ban goes with theirs
            }
        }
        let mut ours = self.db("what's in force", cx.book.standing("ban", now));
        ours.extend(self.db("what's in force", cx.book.standing("kick", now)).into_iter().filter(|r| !r.plain_kick));
        for row in &ours {
            let target = row.target();
            if row.origin == Some(server) || have.iter().any(|(t, _)| *t == target) {
                continue; // where it was given, its own list has it (an unban made there some other way stands)
            }
            if !self.echoes.waiting(server, EchoKind::Ban, &target, cx.clock.mono) {
                self.put_ban(cx, server, row);
            }
        }
        for (target, entry) in have {
            if ours.iter().any(|r| r.target() == target) {
                continue;
            }
            let by = entry.get("banned_by").and_then(Value::as_str).unwrap_or("").to_owned();
            if !by_a_person(&by) {
                continue; // a vote's: that server's alone
            }
            let given = time_at(entry.get("banned_at"));
            let lifted = self.db("what's been lifted", cx.book.lifted_at(&["ban", "kick"], &target, now));
            if let Some(lifted) = lifted {
                // Lifted on every server while this one was away: taken off here. Known by its time (0.9), or, where the
                // list says nothing of when (0.10.12), by being the same ban: its giver, its reason. Another's, given
                // since, is left alone (`across.py`'s rule: never undo someone's later ban). A ban lifted with no reason
                // is never known so: every later ban by the same giver has it (decided 22 December 2026; the
                // audit of 7 December's design question 4, A)
                let reason = entry.get("reason").and_then(Value::as_str).unwrap_or("");
                let ours = match given {
                    Some(given) => given <= lifted,
                    None => self.db("what's been lifted", cx.book.last_lifted(&["ban", "kick"], &target)).is_some_and(|row| {
                        let theirs = crate::action::plain_kick_reason(&row.reason);
                        let theirs = theirs.trim();
                        !theirs.is_empty() && who(&by) == row.by_name && reason.contains(theirs)
                    }),
                };
                if ours {
                    self.send_marked(cx, server, vec![Line::new("unban", &[&target], None)], None, false, Then::Nothing);
                    self.log(Level::Info, Some(server), "moderation", format!("the ban on {target}, lifted on every server while this one was away, taken off here"));
                }
                continue;
            }
            let expires = expires_at(entry.get("expires"), now);
            if expires.is_some_and(|e| e <= now) {
                continue; // run out: the server drops it
            }
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
            if is_player_id(&target) && self.rank(cx, &target) >= Rank::Admin {
                continue; // an admin's /ban of a fellow admin or of faculty stays on its server
            }
            let reason = entry.get("reason").and_then(Value::as_str).unwrap_or("").to_owned();
            self.take_in_ban(cx, server, &target, &name, &who(&by), &reason, expires, "list");
        }
    }

    /// A ban a server announced or listed that Huragok's list doesn't have: on Huragok's list, so on every server's
    /// (but the one it was given on, which has it). A ban for good takes the ranks with it.
    #[allow(clippy::too_many_arguments)] // a ban's parts, as the server gave them
    pub(super) fn take_in_ban(&mut self, cx: &Cx<'_>, server: i64, target: &str, name: &str, by: &str, reason: &str, expires: Option<i64>, source: &str) {
        let now = cx.clock.wall;
        let address = is_address(target);
        let key = if address {
            None
        } else {
            let result = cx.book.player_key(target, name, now);
            Some(self.db("a player", result))
        };
        let record = NewAction {
            time: now,
            kind: "ban".to_owned(),
            player: key,
            target_ip: address.then(|| target.to_owned()),
            server: Some(server),
            on_server: Some(server),
            reach: "every",
            by_name: by.to_owned(),
            source: source.to_owned(),
            reason: reason.to_owned(),
            duration: expires.map(|e| e - now),
            expires,
            ok: true,
            reply: Some("seen on the server".to_owned()),
            ..Default::default()
        };
        let result = cx.book.record(&record);
        let action = self.db("an action", result);
        let kind = if expires.is_some() { "kick" } else { "ban" };
        let result = cx.book.stand(kind, if address { None } else { key }, address.then_some(target), (action != 0).then_some(action), now, expires);
        if !self.db("a ban on Huragok's list", result) {
            return; // in force already
        }
        let row = self
            .db("what's in force", cx.book.standing_on(&[kind], target, now))
            .into_iter()
            .last();
        if let Some(row) = row {
            for other in self.connected_servers().into_iter().filter(|s| *s != server) {
                self.put_ban(cx, other, &row);
            }
        }
        let shown = if address { target.to_owned() } else { tag(name, target, "", "", true) };
        let what = shown_kind(Kind::Ban, expires.map(|e| e - now));
        self.log(Level::Info, Some(server), "moderation", format!("{what} {shown} by {by} ({source}) → every server{}", if reason.is_empty() { String::new() } else { format!(": {reason}") }));
        if expires.is_none()
            && let Some(key) = key
        {
            self.ranks_go_with_a_ban(cx, key, target, name);
        }
    }

    /// A server's admin list: an admin of Huragok's it lacks is made one there; one Huragok's list unmade while it was
    /// away is unmade there (dedicated.toml's own admins are the host's: left alone).
    pub(super) fn admins_listed(&mut self, cx: &Cx<'_>, server: i64, data: &Value) {
        let now = cx.clock.wall;
        let id_of = |entry: &Value| -> Option<String> {
            entry.get("id").and_then(Value::as_str).or_else(|| entry.as_str()).map(str::to_lowercase).filter(|id| is_player_id(id))
        };
        let configured: Vec<String> = data.get("configured").and_then(Value::as_array).map(|e| e.iter().filter_map(id_of).collect()).unwrap_or_default();
        let added: Vec<Value> = data.get("added").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut have: std::collections::HashSet<String> = configured.into_iter().collect();
        have.extend(added.iter().filter_map(id_of));
        if let Some(view) = self.servers.get_mut(&server) {
            view.admins = Some(have.clone());
        }
        let mut admins: std::collections::HashSet<String> = std::collections::HashSet::new();
        for row in self.db("the admins", cx.book.standing("admin", now)) {
            let Some(id) = row.player_id.clone() else { continue };
            admins.insert(id.clone());
            if !have.contains(&id) {
                let by = self.settings.name.clone();
                self.send_marked(cx, server, vec![Line::new("admin", &["add", &id], Some(&by))], None, false, Then::Nothing);
                self.log(Level::Info, Some(server), "rank", format!("{} made an admin here too (Huragok's list)", tag(&row.name, &id, "", "", true)));
                have.insert(id);
            }
        }
        // Faculty are admins on every server (D22): where there are no roles to make them so, the admin list does
        let no_roles = self.no_roles(server);
        let ranked = if no_roles { self.db("the ranks", cx.book.ranked()) } else { Vec::new() };
        for (_, id, name, rank) in &ranked {
            if *rank >= Rank::Faculty && !have.contains(id) {
                let me = self.settings.name.clone();
                self.send_marked(cx, server, vec![Line::new("admin", &["add", id], Some(&me))], None, false, Then::Nothing);
                self.log(Level::Info, Some(server), "rank", format!("{} ({}) made an admin here: this server has no roles to make them one", tag(name, id, "", "", true), rank.word()));
                have.insert(id.clone());
            }
        }
        let ours = format!("{} (RCON)", self.settings.name);
        for entry in &added {
            let Some(id) = id_of(entry) else { continue };
            let by = entry.get("added_by").and_then(Value::as_str).unwrap_or("");
            let at = time_at(entry.get("added_at"));
            if !by_a_person(by) {
                continue;
            }
            // Huragok's own entry for someone no longer faculty or an admin, where faculty are put on the list
            let gone = no_roles && by == ours && !admins.contains(&id) && ranked.iter().find(|r| r.1 == id).is_none_or(|r| r.3 < Rank::Admin);
            if gone {
                let me = self.settings.name.clone();
                self.send_marked(cx, server, vec![Line::new("admin", &["remove", &id], Some(&me))], None, false, Then::Nothing);
                self.log(Level::Info, Some(server), "rank", format!("{id} is no longer an admin here either (neither faculty nor an admin now)"));
                continue;
            }
            let lifted = self.db("what's been lifted", cx.book.lifted_at(&["admin"], &id, now));
            if let (Some(lifted), Some(at)) = (lifted, at)
                && at <= lifted
            {
                let me = self.settings.name.clone();
                self.send_marked(cx, server, vec![Line::new("admin", &["remove", &id], Some(&me))], None, false, Then::Nothing);
                self.log(Level::Info, Some(server), "rank", format!("{id} is no longer an admin here either (unmade while this server was away)"));
            }
        }
    }

    /// A server's vote-kick immune list (the program's own, undocumented `immune`): on a server without roles, everyone
    /// with a rank is on it; where there are roles they replace it (D22: their `vote.exempt`), so nobody is put on.
    /// Either way the entries Vergil added for someone without a rank any more come off. Only Vergil's own entries are
    /// ever taken off: the host's (added on the console, or dedicated.toml's `vote_kick_immune`) stay. A program
    /// without the list (`None`): votes on ranked players are cancelled as they're called.
    pub(super) fn immune_listed(&mut self, cx: &Cx<'_>, server: i64, data: Option<&Value>) {
        let Some(data) = data else {
            if let Some(view) = self.servers.get_mut(&server) {
                view.has_immune = Some(false);
            }
            return;
        };
        if let Some(view) = self.servers.get_mut(&server) {
            view.has_immune = Some(true);
        }
        let ours = format!("{} (RCON)", self.settings.name);
        let id_of = |entry: &Value| entry.get("id").and_then(Value::as_str).or_else(|| entry.as_str()).map(str::to_lowercase);
        let added: Vec<(String, String)> = data
            .get("added")
            .and_then(Value::as_array)
            .map(|e| {
                e.iter()
                    .filter_map(|entry| Some((id_of(entry)?, entry.get("added_by").and_then(Value::as_str).unwrap_or("").to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let configured: Vec<String> = data.get("configured").and_then(Value::as_array).map(|e| e.iter().filter_map(id_of).collect()).unwrap_or_default();
        let ranked = self.db("the ranks", cx.book.ranked());
        // Huragok's own list of who's immune, kept in step with the ranks (an exported rank, a rank changed while away)
        let now = cx.clock.wall;
        for (key, id, _, rank) in &ranked {
            let result = if *rank >= Rank::Member { cx.book.stand("immune", Some(*key), None, None, now, None).map(|_| 0) } else { cx.book.lift(&["immune"], id, "Vergil", now) };
            self.db("the immune list", result);
        }
        let wanted: Vec<String> = ranked.into_iter().filter(|r| r.3 >= Rank::Member).map(|r| r.1).collect();
        let me = self.settings.name.clone();
        let mut lines = Vec::new();
        for id in wanted.iter().filter(|_| self.no_roles(server)) {
            if !added.iter().any(|(a, _)| a == id) && !configured.contains(id) {
                lines.push(Line::new("immune", &["add", id], Some(&me)));
            }
        }
        for (id, by) in &added {
            if acting_name(by) == me && by == &ours && !wanted.contains(id) {
                lines.push(Line::new("immune", &["remove", id], Some(&me)));
            }
        }
        if !lines.is_empty() {
            let count = lines.len();
            self.send(server, lines, Some("immune sync"), false, Then::Nothing);
            self.log(Level::Debug, Some(server), "rank", format!("the vote-kick immune list kept in step ({count} changes)"));
        }
    }

    /// How long a mute has left, as players read it.
    pub(super) fn left_text(ends: Option<i64>, now: i64) -> String {
        ends.map_or_else(|| "for good".to_owned(), |ends| format!("{} left", describe_left(ends - now)))
    }
}
