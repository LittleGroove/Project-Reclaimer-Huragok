//! What a server announces that Huragok didn't send: an admin's own `/kick`, `/ban` or `/mute` in game, a console
//! tool's, a vote's, the server's own. Huragok's own commands come back too, as echoes, and are matched one for one
//! (X12): never taken for a new action.
//!
//! - **Taken in, and so every server's** (C2): a kick, ban, unban, mute, unmute, let-back or admin someone gave. A
//!   vote's kick and the server's own stay on the server they happened on: nobody acted.
//! - **Names can fake who acted:** a player named "Mallory (RCON)" isn't the console (`who.py:247`). An admin's own
//!   `/ban` or `/kick` of a fellow admin or of faculty stays on that server, as a command would refuse it
//!   (`across.py:115`).
//! - **Every one is on the ledger**, with how it came: `game`, `console`, `vote`, `server`.

use std::time::Duration;

use serde_json::{Map, Value};

use super::{Cx, Level, Line, Then, Vergil, text_of};
use crate::action::{Kind, describe_left, expires_at};
use crate::book::NewAction;
use crate::echo::EchoKind;
use crate::rank::Rank;
use crate::tag::{is_player_id, tag};
use crate::text::casefold;
use crate::who::{acting_name, by_a_person, from_console, who};

/// A caller is told why their vote went at most this often.
const TELL_GAP: Duration = Duration::from_secs(30);

/// Whether an engine number (digits, as `players` gives `engine_id`) is the one a vote's tag names: its hex digits start
/// with the tag (0.10.15 shows the first three, upper case: R15).
fn engine_tagged(engine: &str, tag: &str) -> bool {
    engine.trim().parse::<u64>().is_ok_and(|n| format!("{n:x}").starts_with(tag) || format!("{n:016x}").starts_with(tag))
}

/// How an action the server announced came: through the console (not a player named like it: `names` are who's on
/// that server), a vote, the server itself, or an admin in game.
fn source_of<'a>(by: &str, names: impl IntoIterator<Item = &'a str>) -> &'static str {
    let text = acting_name(by).trim().to_lowercase();
    if from_console(by, names) {
        "console"
    } else if text == "vote" {
        "vote"
    } else if text == "server" || text == "time" {
        "server"
    } else {
        "game"
    }
}

impl Vergil {
    pub(super) fn announced(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        let by = text_of(data, "by");
        let id = text_of(data, "id").to_lowercase();
        let player_name = text_of(data, "name");
        let reason = text_of(data, "reason");
        let now = cx.clock.wall;
        if matches!(name, "mute" | "unmute")
            && let Some(view) = self.servers.get_mut(&server)
            && let Some(player) = view.players.values_mut().find(|p| p.id == id)
        {
            player.muted = name == "mute";
        }
        match name {
            "kick" => {
                if id.is_empty() || self.echo(cx, server, EchoKind::Kick, &id) {
                    return;
                }
                // One of Huragok's own (a rule's, a name's) announced after its echo ran out, a server frozen past it: as
                // a mute in Huragok's name is, never taken in as someone's (the readers' audit, 29 December 2026)
                if acting_name(&by) == self.settings.name {
                    return;
                }
                let spreads = self.spreads(cx, server, &by, &id);
                let seconds = data.get("seconds").and_then(Value::as_f64).filter(|s| *s > 0.0).map_or(600, |s| s.round() as i64);
                let action = self.seen(cx, server, Kind::Kick, &id, &player_name, &by, &reason, None, spreads);
                if !spreads {
                    return;
                }
                let key = cx.book.player_key(&id, &player_name, now);
                let key = self.db("a player", key);
                let result = cx.book.stand("kick", Some(key), None, action, now, Some(now + seconds));
                self.db("a kick on Huragok's list", result);
                // Off every other server they're on now, and let straight back (the block is the other server's)
                let line = format!(
                    "Kicked off every server by {} (on {}){} You can join any server again in {}.",
                    who(&by),
                    self.server_name(server),
                    if reason.is_empty() { ".".to_owned() } else { format!(": {}.", crate::action::plain_kick_reason(&reason)) },
                    describe_left(seconds)
                );
                for (other, _) in self.on(&id).into_iter().filter(|(s, _)| *s != server) {
                    let lines = vec![Line::new("kick", &[&id, &line], Some(&who(&by))), Line::new("pardon", &[&id], Some(&who(&by)))];
                    self.send_marked(cx, other, lines, Some(&format!("kicked elsewhere {id}")), true, Then::Nothing);
                }
            }
            "ban" => {
                let target = if id.is_empty() { text_of(data, "ip").to_lowercase() } else { id.clone() };
                if target.is_empty() || self.echo(cx, server, EchoKind::Ban, &target) {
                    return;
                }
                let expires = expires_at(data.get("expires"), now);
                if expires.is_some_and(|e| e <= now) {
                    return;
                }
                if !self.spreads(cx, server, &by, &target) {
                    // A vote's, the server's own, or an admin's of someone their rank doesn't reach: this server's alone
                    self.seen(cx, server, Kind::Ban, &target, &player_name, &by, &reason, expires, false);
                    if by_a_person(&by) {
                        self.log(Level::Warning, Some(server), "moderation", format!(
                            "{}'s ban of {} stays on this server: an admin can't do that to a fellow admin or to faculty on every server",
                            who(&by), tag(&player_name, &target, "", "", true)));
                    }
                    return;
                }
                self.take_in_ban(cx, server, &target, &player_name, &who(&by), &reason, expires, self.source(server, &by));
            }
            "unban" => {
                let target = text_of(data, "target").trim().to_lowercase();
                let target = if target.is_empty() { id.clone() } else { target };
                if target.is_empty() || self.echo(cx, server, EchoKind::Unban, &target) || !by_a_person(&by) {
                    return;
                }
                // An unban, whoever gave it, lifts the ban everywhere: off Huragok's list and every server's
                self.seen(cx, server, Kind::Unban, &target, &player_name, &by, "", None, true);
                let result = cx.book.lift(&["ban", "kick"], &target, &who(&by), now);
                self.db("a ban lifted", result);
                for other in self.connected_servers().into_iter().filter(|s| *s != server) {
                    self.send_marked(cx, other, vec![Line::new("unban", &[&target], Some(&who(&by)))], None, false, Then::Nothing);
                }
            }
            "mute" => {
                if id.is_empty() || self.echo(cx, server, EchoKind::Mute, &id) {
                    return;
                }
                if !by_a_person(&by) || acting_name(&by) == self.settings.name {
                    return;
                }
                let expires = expires_at(data.get("expires"), now);
                if expires.is_some_and(|e| e <= now) {
                    return;
                }
                // Kept as a moderator's mute is: it follows them to every server, through the server's restarts
                let action = self.seen(cx, server, Kind::Mute, &id, &player_name, &by, &reason, expires, true);
                let key = cx.book.player_key(&id, &player_name, now);
                let key = self.db("a player", key);
                // What it silences, and whether they're told (0.10.12's `kind` and `shadow`; a mute without them is of both)
                let how = crate::mute::MuteHow {
                    kind: crate::mute::MuteKind::parse(&text_of(data, "kind")).unwrap_or_default(),
                    shadow: data.get("shadow").and_then(Value::as_bool).unwrap_or(false),
                };
                let result = cx.book.add_mute(key, action, now, &who(&by), &reason, expires.map(|e| e - now), Some(now), how);
                self.db("a mute", result);
                // The server holds one mute a player, and its own lighter one just took the place of Huragok's: what
                // every mute of theirs in force silences, stacked, goes back on there at once, never left until the
                // lighter one runs out (decided 22 December 2026; the audit of 7 December's design
                // question 6, A). An exempt rank's mutes are left alone, as ever
                let in_force = self.db("the mutes", cx.book.mutes_of(key, now)).iter().filter(|m| m.in_force(now)).count();
                if in_force > 1
                    && !self.exempt(cx, &id)
                    && let Some(player) = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id).cloned())
                {
                    self.mute_again(cx, server, &player, key, true);
                }
            }
            "unmute" => {
                if id.is_empty() || self.echo(cx, server, EchoKind::Unmute, &id) {
                    return;
                }
                if by.trim().eq_ignore_ascii_case("time") {
                    // The server's mute ran out: Vergil's, if it's longer (a moderator's shorter mute in its place), comes back
                    let key = cx.book.player_key(&id, &player_name, now);
                    let key = self.db("a player", key);
                    let mutes = self.db("the mutes", cx.book.mutes_of(key, now));
                    let longer = mutes.iter().filter(|m| m.in_force(now)).any(|m| m.ends.is_none_or(|e| e - now >= super::MUTE_MARGIN));
                    let on = self.servers.get(&server).and_then(|s| s.players.values().find(|p| p.id == id).cloned());
                    if longer && let Some(player) = on && !self.exempt(cx, &id) {
                        self.mute_again(cx, server, &player, key, false);
                    }
                    return;
                }
                if !by_a_person(&by) {
                    return;
                }
                self.seen(cx, server, Kind::Unmute, &id, &player_name, &by, "", None, true);
                let key = cx.book.player_key(&id, &player_name, now);
                let key = self.db("a player", key);
                let result = cx.book.lift_mutes(key, &who(&by), now);
                if self.db("a mute lifted", result) > 0 {
                    self.log(Level::Info, Some(server), "mute", format!("{} was unmuted by {}: Vergil won't mute them again", tag(&player_name, &id, "", "", true), who(&by)));
                    // Lifted everywhere, as an unban is: every other server keeps its own copy of the mute it put on (the
                    // audit of 7 December 2026, A6)
                    for other in self.connected_servers().into_iter().filter(|s| *s != server) {
                        self.send_marked(cx, other, vec![Line::new("unmute", &[&id], Some(&who(&by)))], None, false, Then::Nothing);
                    }
                }
            }
            "pardon" => {
                let target = if id.is_empty() { text_of(data, "target").to_lowercase() } else { id.clone() };
                if target.is_empty() || self.echo(cx, server, EchoKind::Pardon, &target) || !by_a_person(&by) {
                    return;
                }
                // Letting someone back is every server's, as the kick was
                self.seen(cx, server, Kind::Pardon, &target, &player_name, &by, "", None, true);
                let kicks = self.db("what's in force", cx.book.standing_on(&["kick"], &target, now));
                for row in kicks.iter().filter(|r| r.plain_kick) {
                    let result = cx.book.lift_one(row.id, &who(&by), now);
                    self.db("a kick lifted", result);
                }
                for other in self.connected_servers().into_iter().filter(|s| *s != server) {
                    self.send_marked(cx, other, vec![Line::new("pardon", &[&target], Some(&who(&by)))], None, false, Then::Nothing);
                }
            }
            "admin_added" | "admin_removed" => {
                let id = if id.is_empty() { text_of(data, "target").to_lowercase() } else { id };
                if !is_player_id(&id) || self.echo(cx, server, EchoKind::Admin, &id) || !by_a_person(&by) {
                    return;
                }
                let key = cx.book.player_key(&id, &player_name, now);
                let key = self.db("a player", key);
                let old = self.db("a rank", cx.book.rank_of(key));
                let new = match (name, old) {
                    ("admin_added", rank) if rank >= Rank::Admin => return,
                    ("admin_added", _) => Rank::Admin,
                    // Unmade on a server's own list (a console tool, the game's own): no rank left, as the Python version's
                    // admins were only the servers' lists. Never a moderator by surprise (`!admin remove` is faculty's,
                    // and says so). Found on the real-server check, 1 December 2026
                    (_, Rank::Admin) => Rank::Player,
                    _ => return,
                };
                // Made or unmade some other way than a command (the game's own, a console tool): every server's too
                self.set_rank(cx, key, &id, old, new, &who(&by), Some(server));
                self.log(Level::Info, Some(server), "rank", format!("{} is {} now (was {}), by {} → every server", tag(&player_name, &id, "", "", true), new.a(), old.a(), who(&by)));
            }
            _ => {}
        }
    }

    /// An action the server announced, on the ledger (`reach` every or one). Its number.
    #[allow(clippy::too_many_arguments)] // what the server said
    fn seen(&mut self, cx: &Cx<'_>, server: i64, kind: Kind, target: &str, name: &str, by: &str, reason: &str, expires: Option<i64>, spreads: bool) -> Option<i64> {
        let now = cx.clock.wall;
        let address = target.parse::<std::net::IpAddr>().is_ok();
        let key = if address {
            None
        } else {
            let result = cx.book.player_key(target, name, now);
            Some(self.db("a player", result))
        };
        let record = NewAction {
            time: now,
            kind: kind.word().to_owned(),
            player: key,
            target_ip: address.then(|| target.to_owned()),
            server: Some(server),
            on_server: Some(server),
            reach: if spreads { "every" } else { "one" },
            by_name: who(by),
            source: self.source(server, by).to_owned(),
            reason: reason.to_owned(),
            duration: expires.map(|e| e - now),
            expires,
            ok: true,
            reply: Some("seen on the server".to_owned()),
            ..Default::default()
        };
        let result = cx.book.record(&record);
        let action = self.db("an action", result);
        if kind != Kind::Ban {
            let what = crate::action::shown_kind(kind, None);
            let shown = if address { target.to_owned() } else { tag(name, target, "", "", true) };
            self.log(Level::Info, Some(server), "moderation", format!("{what} {shown} by {} ({}){}", who(by), self.source(server, by), if spreads { " → every server" } else { "" }));
        }
        (action != 0).then_some(action)
    }

    /// How an action a server announced came, as the ledger keeps it.
    fn source(&self, server: i64, by: &str) -> &'static str {
        let names: Vec<String> = self.servers.get(&server).map(|s| s.players.values().map(|p| p.name.clone()).collect()).unwrap_or_default();
        source_of(by, names.iter().map(String::as_str))
    }

    /// Whether an action the server announces is every server's: someone's (not a vote's or the server's own), and
    /// for an admin's own in game, one their rank allows.
    fn spreads(&mut self, cx: &Cx<'_>, server: i64, by: &str, target: &str) -> bool {
        if !by_a_person(by) {
            return false;
        }
        let on: Vec<(String, String)> =
            self.servers.get(&server).map(|s| s.players.values().map(|p| (p.name.clone(), p.id.clone())).collect()).unwrap_or_default();
        if from_console(by, on.iter().map(|(name, _)| name.as_str())) {
            return true;
        }
        if !is_player_id(target) {
            return true; // an address: nobody's rank
        }
        // The game lets only that server's admins kick and ban, so whoever did is one at least, whatever the ranks say
        // (and if they've left already, that's all that's known); a player named like the console isn't it
        let giver = on.iter().find(|(name, _)| name.trim() == by.trim()).map(|(_, id)| id.clone());
        let giving = giver.map_or(Rank::Admin, |id| self.rank(cx, &id)).max(Rank::Admin);
        let taking = self.rank(cx, target);
        crate::rank::may_act_on(giving, taking)
    }

    // ---- votes -----------------------------------------------------------------------------------------------------

    /// The players a vote's name could mean: the exact name, else the name without the server's suffix ("Bravo (A7B)":
    /// how a vote tells two of one name apart, by their player ID's start). Tied to the player ID, never the name.
    pub(super) fn named_in_vote(&self, server: i64, name: &str) -> Vec<(String, String)> {
        let folded = casefold(name.trim());
        if folded.is_empty() {
            return Vec::new();
        }
        let players: Vec<(String, String)> =
            self.servers.get(&server).map(|s| s.players.values().map(|p| (p.id.clone(), p.name.clone())).collect()).unwrap_or_default();
        let exact: Vec<(String, String)> = players.iter().filter(|(_, n)| casefold(n) == folded).cloned().collect();
        if !exact.is_empty() {
            return exact;
        }
        let trimmed = name.trim();
        let Some(open) = trimmed.rfind(" (").filter(|_| trimmed.ends_with(')')) else { return exact };
        let (base, suffix) = (&trimmed[..open], &trimmed[open + 2..trimmed.len() - 1]);
        if !(2..=6).contains(&suffix.len()) || !suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
            return exact;
        }
        let named: Vec<(String, String)> = players.iter().filter(|(_, n)| casefold(n) == casefold(base)).cloned().collect();
        // The tag is the first hex digits of the player's `engine_id` (checked on 0.10.15, 29 December 2026: R15), so it
        // tells apart two players who share a name; a player ID's start is kept as the older reading
        let tag = suffix.to_lowercase();
        let engines = self.servers.get(&server).map(|s| &s.engines);
        let by_engine: Vec<(String, String)> = named
            .iter()
            .filter(|(id, _)| engines.is_some_and(|e| e.iter().any(|(engine, who)| who.id == *id && engine_tagged(engine, &tag))))
            .cloned()
            .collect();
        if by_engine.len() == 1 {
            return by_engine;
        }
        let picked: Vec<(String, String)> = named.iter().filter(|(id, _)| id.starts_with(&tag)).cloned().collect();
        if picked.len() == 1 { picked } else { named }
    }

    /// A vote called: one by a player whose votes are away is cancelled at once, and they're told why (they can still
    /// vote on others'); on a program without the immune list, one to kick a ranked player is cancelled, and everyone
    /// reads why.
    pub(super) fn voted(&mut self, cx: &Cx<'_>, server: i64, data: &Map<String, Value>) {
        if text_of(data, "state") != "called" {
            return;
        }
        let now = cx.clock.wall;
        let caller = text_of(data, "caller");
        let subject = text_of(data, "subject");
        let callers = self.named_in_vote(server, &caller);
        if !callers.is_empty() {
            let rows = self.db("the votes taken away", cx.book.no_votes(now));
            let mut theirs = Vec::new();
            for (id, _) in &callers {
                let key = self.db("a player", cx.book.player(id)).map(|p| p.key);
                theirs.push(key.and_then(|key| rows.iter().find(|r| r.player == key).cloned()));
            }
            // Someone sharing the name could have called it: never theirs to lose
            if theirs.iter().all(Option::is_some)
                && let Some(Some(row)) = theirs.first().cloned()
            {
                let (id, name) = callers[0].clone();
                let what = if subject.is_empty() { "do something".to_owned() } else { subject.clone() };
                if self.settings.all_dry {
                    self.log(Level::Info, Some(server), "vote", format!("would cancel {name}'s vote to {what}: their votes are away (dry run)"));
                    return;
                }
                let away = row.until.map_or_else(|| "until a moderator gives them back".to_owned(), |u| format!("for another {}", describe_left(u - now)));
                let why = if row.reason.is_empty() { String::new() } else { format!(" ({})", row.reason) };
                let line = format!("Your vote was cancelled: {} took your votes away {away}{why}. You can still vote on other players' votes.", row.by_name);
                let line = lore::callout("no votes", &line).unwrap_or(line);
                let me = self.settings.name.clone();
                self.send(server, vec![Line::new("cancelvote", &[], Some(&me))], Some("cancelvote"), false, Then::Cancelled { player: id, line });
                self.log(Level::Warning, Some(server), "vote", format!("cancelled {name}'s vote to {what}: their votes are away {away} (by {})", row.by_name));
                return;
            }
        }
        let has_immune = self.servers.get(&server).and_then(|s| s.has_immune);
        let Some(target) = subject.strip_prefix("kick ").or_else(|| subject.strip_prefix("Kick ")) else { return };
        if has_immune != Some(false) {
            return;
        }
        let targets = self.named_in_vote(server, target);
        if targets.is_empty() {
            return;
        }
        let ranks: Vec<Rank> = targets.iter().map(|(id, _)| self.rank(cx, id)).collect();
        if ranks.iter().any(|r| *r < Rank::Member) {
            return; // nobody, or someone it could rightly mean
        }
        let (id, name) = targets[0].clone();
        if self.settings.all_dry {
            self.log(Level::Info, Some(server), "vote", format!("would cancel the vote to kick {name}, {} here (dry run)", ranks[0].a()));
            return;
        }
        let me = self.settings.name.clone();
        self.send(server, vec![Line::new("cancelvote", &[], Some(&me))], Some("cancelvote"), false, Then::Nothing);
        let line = format!("{} is {} here: no vote can kick them.", self.public_tag(&id, &name), ranks[0].a());
        self.say(server, &lore::callout("immune", &line).unwrap_or(line));
        self.log(Level::Warning, Some(server), "vote", format!("cancelled {caller}'s vote to kick {name}, {} here", ranks[0].a()));
    }

    /// The server turned down a vote to kick someone immune (its log, 0.9): the caller is told why.
    pub fn vote_refused(&mut self, cx: &Cx<'_>, server: i64, caller: &str, reason: &str) {
        self.stamp(cx);
        let Some(name) = reason.trim().strip_suffix('.').unwrap_or(reason.trim()).strip_suffix(" can't be vote-kicked on this server") else { return };
        let targets = self.named_in_vote(server, name);
        let callers = self.named_in_vote(server, caller);
        if targets.len() != 1 || callers.len() != 1 {
            return;
        }
        let rank = self.rank(cx, &targets[0].0);
        if rank < Rank::Member {
            return;
        }
        let key = callers[0].0.clone();
        if self.told.get(&key).is_some_and(|at| cx.clock.mono.duration_since(*at) < TELL_GAP) {
            return;
        }
        self.told.insert(key.clone(), cx.clock.mono);
        let line = format!(
            "{} is {} here, so no vote can kick them. If they're breaking the rules, tell the host.",
            self.public_tag(&targets[0].0, &targets[0].1),
            rank.a()
        );
        self.tell(server, &key, &lore::callout("immune", &line).unwrap_or(line));
    }
}
