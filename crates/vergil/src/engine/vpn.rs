//! VPN allow and revoke (the ONI RCON package's P12 and C5): `!vpnallow` and `!vpnrevoke`, from Discord (staff), the
//! window and the terminal, never typed in game (an address typed in chat is read by everyone on). Behaviour from
//! ONI RCON's spec, `design/oni-rcon/04` (F1 VPN OK, F4 VPN allowances); the console's words as Project Reclaimer
//! 0.10.12 says them (`crate::vpn`).
//!
//! As bans are (C1, C2): Huragok's own list (`vpn_allowed`) is the truth, put on every server whose console is up as
//! it's given and as each connects (its `vpn` looked at every ten minutes with the other lists); one a server has that
//! Huragok's doesn't (`vpnallow` from another tool, or `dedicated vpn allow`) is taken in, unless Huragok's list
//! revoked it since. Each on the ledger (`vpnallow`, `vpnrevoke`), never in a Discord channel anyone can read: an
//! allowance says a player uses a VPN.

use serde_json::Value;

use super::commands::Caller;
use super::{Cx, Level, Line, Then, Vergil};
use crate::book::{NewAction, VpnRow};
use crate::find::Scope;
use crate::tag::{is_player_id, tag};
use crate::vpn::{allowed, is_address_or_range, said_target};
use crate::who::{by_a_person, who};

/// What `!vpnallow` and `!vpnrevoke` name: the console's target (a player ID, an address or range), the player's key
/// and how they were picked when it's a player, how it's said, and the words after it.
type Named = (String, Option<(i64, String)>, String, Vec<String>);

impl Vergil {
    /// What `!vpnallow` and `!vpnrevoke` name: an address or range as typed, else a player (anyone seen), by their
    /// player ID; the start of a name only with `start` (a revoke, which only lifts). `None` after saying why nobody.
    fn vpn_target(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str, start: bool) -> Option<Named> {
        let rest = rest.trim();
        let first = rest.split_whitespace().next().unwrap_or("");
        if is_address_or_range(first) {
            let words = rest.split_whitespace().skip(1).map(str::to_owned).collect();
            return Some((first.to_lowercase(), None, said_target(first, ""), words));
        }
        let (target, picked, words) = self.target(cx, c, rest, Scope::Seen, start, &|_| false)?;
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
        let shown = self.shown(&target, &picked, c.server);
        Some((target.id.clone(), (key != 0).then_some((key, picked)), shown, words))
    }

    /// The ledger's line for a VPN allowance given or revoked.
    fn vpn_record(&mut self, cx: &Cx<'_>, c: &Caller, kind: &str, target: &str, player: Option<&(i64, String)>, note: &str) -> Option<i64> {
        let dry = self.settings.all_dry;
        let record = NewAction {
            time: cx.clock.wall,
            kind: kind.to_owned(),
            player: player.map(|(key, _)| *key),
            target_ip: player.is_none().then(|| target.to_owned()),
            server: c.server,
            reach: "every",
            by_player: c.key,
            by_name: c.name.clone(),
            by_rank: Some(c.rank.word().to_owned()),
            by_member: c.member.clone(),
            source: c.source.to_owned(),
            reason: note.to_owned(),
            dry_run: dry,
            ok: true,
            reply: dry.then(|| "dry run: not sent".to_owned()),
            picked_as: player.map(|(_, picked)| picked.clone()).filter(|p| !p.is_empty()),
            ..NewAction::default()
        };
        let action = self.db("an action", cx.book.record(&record));
        self.acts += 1;
        (action != 0).then_some(action)
    }

    /// The same console command on every server whose console is up, the first's answer on the ledger.
    fn vpn_everywhere(&mut self, cx: &Cx<'_>, line: &Line, action: Option<i64>, c: &Caller, what: &str) -> usize {
        let servers = self.connected_servers();
        for (i, server) in servers.iter().enumerate() {
            let then = match action {
                Some(action) if i == 0 => Then::Action { action, caller: c.caller(), what: what.to_owned() },
                _ => Then::Nothing,
            };
            self.send_marked(cx, *server, vec![line.clone()], None, false, then);
        }
        servers.len()
    }

    /// `!vpnallow <player | player ID | IP | range> [note]`: let them join through a VPN on every server.
    pub(super) fn vpn_allow(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        if rest.trim().is_empty() {
            c.reply(format!("Use: {}vpnallow <player | player ID | IP | range> [note]", self.settings.prefix));
            return;
        }
        // Letting someone through acts: never on the start of a name (the audit of 7 December 2026, A11); taking it
        // back only lifts, which may
        let Some((target, player, shown, words)) = self.vpn_target(cx, c, rest, false) else { return };
        let note = super::commands::joined(&words);
        let now = cx.clock.wall;
        let action = self.vpn_record(cx, c, "vpnallow", &target, player.as_ref(), &note);
        if self.settings.all_dry {
            c.reply(format!("Dry run: would let {} through the VPN block on every server.", lower_first(&shown)));
            return;
        }
        let (key, ip) = match &player {
            Some((key, _)) => (Some(*key), None),
            None => (None, Some(target.as_str())),
        };
        let fresh = self.db("a VPN allowance", cx.book.allow_vpn(key, ip, &note, action, now));
        let mut args = vec![target.as_str()];
        if !note.is_empty() {
            args.push(&note);
        }
        let line = Line::new("vpnallow", &args, Some(&c.name));
        let sent = self.vpn_everywhere(cx, &line, action, c, "let through the VPN block");
        let log_target = if player.is_some() { shown.clone() } else { lower_first(&shown) };
        self.log(Level::Info, c.server, "moderation", format!("{} ({}) let {log_target} through the VPN block on every server", c.name, c.rank.word()));
        let case = action.map(|n| format!(" (case {n})")).unwrap_or_default();
        let again = if fresh { "" } else { " (already, with this note now)" };
        let servers = if sent == 0 { " Nobody's console is connected now: each server's list gets it as it connects.".to_owned() } else { String::new() };
        c.reply(format!("{shown} may join through a VPN on every server{again}{case}.{servers}"));
    }

    /// `!vpnrevoke <player | player ID | IP | range>`: their VPN allowance taken back on every server.
    pub(super) fn vpn_revoke(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        if rest.trim().is_empty() {
            c.reply(format!("Use: {}vpnrevoke <player | player ID | IP | range>", self.settings.prefix));
            return;
        }
        let Some((target, player, shown, _)) = self.vpn_target(cx, c, rest, true) else { return };
        let now = cx.clock.wall;
        let action = self.vpn_record(cx, c, "vpnrevoke", &target, player.as_ref(), "");
        if self.settings.all_dry {
            c.reply(format!("Dry run: would take back {}'s VPN allowance on every server.", lower_first(&shown)));
            return;
        }
        let revoked = self.db("a VPN allowance revoked", cx.book.revoke_vpn(&target, &c.name, now));
        let line = Line::new("vpnrevoke", &[&target], Some(&c.name));
        self.vpn_everywhere(cx, &line, action, c, "take back the VPN allowance of");
        let log_target = if player.is_some() { shown.clone() } else { lower_first(&shown) };
        self.log(Level::Info, c.server, "moderation", format!("{} ({}) took back {log_target}'s VPN allowance on every server", c.name, c.rank.word()));
        let case = action.map(|n| format!(" (case {n})")).unwrap_or_default();
        if revoked == 0 {
            c.reply(format!("{shown} wasn't allowed through the VPN block on Huragok's list; the revoke goes to every server's own all the same{case}."));
        } else {
            c.reply(format!("{shown} meets the VPN block again from their next join, on every server{case}."));
        }
    }

    /// One of Huragok's allowances put on a server's list.
    fn put_vpn(&mut self, cx: &Cx<'_>, server: i64, row: &VpnRow) {
        let target = row.target();
        if target.is_empty() {
            return;
        }
        let mut args = vec![target.as_str()];
        if !row.note.is_empty() {
            args.push(&row.note);
        }
        let line = Line::new("vpnallow", &args, None);
        self.send_marked(cx, server, vec![line], Some(&format!("vpnallow {target}")), false, Then::Nothing);
        let shown = if is_player_id(&target) { tag(&row.name, &target, "", "", true) } else { "an address".to_owned() };
        self.log(Level::Info, Some(server), "moderation", format!("the VPN allowance of {shown} put on this server's list"));
    }

    /// A server's `vpn`: an allowance of Huragok's it lacks is put on; one Huragok's list revoked while it was away is
    /// taken off; one of its own that Huragok's doesn't have is taken in, and so goes on every server's.
    pub(super) fn vpn_listed(&mut self, cx: &Cx<'_>, server: i64, data: &Value) {
        let have = allowed(data);
        let ours = self.db("the VPN allowances", cx.book.vpn_allowed());
        for row in &ours {
            if !have.iter().any(|a| a.target == row.target().to_lowercase()) {
                self.put_vpn(cx, server, row);
            }
        }
        for entry in have {
            if ours.iter().any(|r| r.target().to_lowercase() == entry.target) {
                continue;
            }
            if !by_a_person(&entry.by) && !entry.by.trim().is_empty() {
                continue; // nobody's decision
            }
            let revoked = self.db("the VPN allowances", cx.book.vpn_revoked_at(&entry.target));
            if let Some(revoked) = revoked
                && entry.at.is_none_or(|at| at <= revoked)
            {
                // Revoked on every server while this one was away: taken off here
                self.send_marked(cx, server, vec![Line::new("vpnrevoke", &[&entry.target], None)], None, false, Then::Nothing);
                self.log(Level::Info, Some(server), "moderation", "a VPN allowance revoked on every server while this one was away, taken off here".to_owned());
                continue;
            }
            self.take_in_vpn(cx, server, &entry.target, &who(&entry.by), &entry.note);
        }
    }

    /// An allowance a server's list has that Huragok's doesn't: on Huragok's list, so on every server's.
    fn take_in_vpn(&mut self, cx: &Cx<'_>, server: i64, target: &str, by: &str, note: &str) {
        let now = cx.clock.wall;
        let player = is_player_id(target).then(|| self.db("a player", cx.book.player_key(target, "", now))).filter(|k| *k != 0);
        let record = NewAction {
            time: now,
            kind: "vpnallow".to_owned(),
            player,
            target_ip: player.is_none().then(|| target.to_owned()),
            server: Some(server),
            on_server: Some(server),
            reach: "every",
            by_name: by.to_owned(),
            source: "list".to_owned(),
            reason: note.to_owned(),
            ok: true,
            reply: Some("seen on the server".to_owned()),
            ..NewAction::default()
        };
        let action = self.db("an action", cx.book.record(&record));
        let action = (action != 0).then_some(action);
        let ip = player.is_none().then_some(target);
        if !self.db("a VPN allowance", cx.book.allow_vpn(player, ip, note, action, now)) {
            return;
        }
        let rows = self.db("the VPN allowances", cx.book.vpn_allowed());
        if let Some(row) = rows.iter().find(|r| r.target().eq_ignore_ascii_case(target)).cloned() {
            for other in self.connected_servers().into_iter().filter(|s| *s != server) {
                self.put_vpn(cx, other, &row);
            }
        }
        let shown = if player.is_some() { tag("", target, "", "", true) } else { "an address".to_owned() };
        self.log(Level::Info, Some(server), "moderation", format!("the VPN allowance of {shown} by {by} (its list) → every server"));
    }
}

/// "That address" as it's said inside a sentence: "that address".
fn lower_first(text: &str) -> String {
    if text.starts_with("That ") { format!("t{}", &text[1..]) } else { text.to_owned() }
}
