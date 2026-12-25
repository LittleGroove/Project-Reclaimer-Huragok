//! Rank roles (`roles.sync`, the Python version's `rolesync.py`): a linked member wears the role of their rank in
//! Huragok, and only Huragok gives those roles: one given by hand to someone who isn't that rank is taken off at the
//! next look. A look reads the members a page at a time through the outbox (the Python version read them around it),
//! every `roles.check_minutes` and soon after a rank, a link or a role changes, and makes at most 200 changes a look,
//! at the lowest priority, the rest at the next look once those have gone. It needs Manage Roles, the bot's role
//! above the ones it gives, and Server Members Intent. A role on more than one rank makes it wait (it would be given
//! and taken off by turns), and a top role that's a rank role, an integration's or above the bot's is left out: each
//! said once.
//! Which rank wears which role is [`crate::ranks`]'s.

use std::time::Duration;

use serde_json::Value;
use vergil::Rank;

use crate::bot::{Bot, Cx, Then};
use crate::model::Member;
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};

/// Changes one look makes at most.
const MOST_CHANGES: usize = 200;
/// A page of members.
const PAGE: usize = 1000;

impl Bot {
    /// A role's ID, by its reference (an ID or a name), as Discord has it; the reference itself when it isn't found.
    fn role_id(&self, reference: &str) -> String {
        self.facts.find_role(reference).map_or_else(|| reference.trim().to_owned(), |r| r.id.clone())
    }

    /// Why rank roles wait, if they do: a role on more than one rank would be given for one and taken off for the
    /// other by turns (and gave moderators an admin's).
    fn rank_roles_wait(&self) -> Option<String> {
        let mut seen: Vec<(String, Rank)> = Vec::new();
        for (rank, key) in crate::ranks::KEYS.iter().copied().chain([(Rank::Faculty, "faculty")]) {
            let listed = if rank == Rank::Faculty { vec![self.settings.text("roles.faculty")] } else { self.settings.list(&format!("ranks.{key}")) };
            for reference in listed.iter().filter(|r| !r.trim().is_empty()) {
                let id = self.role_id(reference);
                if let Some((_, other)) = seen.iter().find(|(seen_id, other)| *seen_id == id && *other != rank) {
                    return Some(format!("[roles] sync waits: the role {} is on more than one rank ({} and {}): give each rank a role of its own", crate::clean::clean(reference), other.word(), rank.word()));
                }
                seen.push((id, rank));
            }
        }
        None
    }

    /// Why a top role (`[roles] top`) waits, if it does: a rank role (it would make a leader staff), one that belongs
    /// to an integration (Discord refuses it at every look), or one above the bot's own.
    fn top_role_waits(&self, reference: &str) -> Option<String> {
        let id = self.role_id(reference);
        let shown = crate::clean::clean(reference);
        if crate::ranks::rank_roles(&self.settings).iter().any(|(r, _)| self.role_id(r) == id) {
            return Some(format!("[roles] top: {shown} is a rank role, so it isn't given as a top role (a leader would be staff)"));
        }
        let role = self.facts.find_role(reference)?;
        if role.managed {
            return Some(format!("[roles] top: {shown} belongs to an integration: Discord won't let the bot give it"));
        }
        if role.position >= self.facts.top_position() {
            return Some(format!("[roles] top: {shown} is above the bot's own role: move the bot's role above it"));
        }
        None
    }

    /// A look, when it's due.
    pub(crate) fn roles_tick(&mut self, cx: &Cx<'_>) {
        if !self.settings.on("roles.sync") || !self.facts.intent_on(crate::facts::MEMBERS) || self.blocked.contains_key("members") {
            return;
        }
        if let Some(why) = self.rank_roles_wait() {
            self.say_once(&format!("roles-wait:{why}"), crate::bot::Level::Warning, why);
            return;
        }
        let every = Duration::from_secs_f64((self.settings.number("roles.check_minutes").clamp(5.0, 1440.0)) * 60.0);
        let due = self.roles_due || self.roles_looked.is_none_or(|at| cx.clock.mono.duration_since(at) >= every);
        if !due || self.outbox.has_tag("members") {
            return; // a look's changes still going: the next look once they have
        }
        self.roles_due = false;
        self.roles_looked = Some(cx.clock.mono);
        self.read_members(cx, "0", 0);
    }

    fn read_members(&mut self, cx: &Cx<'_>, after: &str, changed: usize) {
        let Some(guild) = self.facts.guild.as_ref().map(|g| g.id.clone()) else { return };
        let call = Call::get(format!("guilds/{guild}/members?limit={PAGE}&after={after}"));
        self.put(cx, Queued::new(call, Priority::Chat, "guild", "reading the members, for rank roles", Then::Members { after: after.to_owned(), changed }).keyed("members").tagged("members"));
    }

    /// A page of members read: each put right, and the next page asked for (`changed`: what the look changed
    /// on the pages before).
    pub(crate) fn members_read(&mut self, cx: &Cx<'_>, _after: &str, changed: usize, data: &Value) {
        let members: Vec<Member> = data.as_array().map(|a| a.iter().filter_map(|m| serde_json::from_value(m.clone()).ok()).collect()).unwrap_or_default();
        let mut changes = changed;
        for member in &members {
            changes += self.put_right(cx, member, MOST_CHANGES - changes);
            if changes >= MOST_CHANGES {
                break;
            }
        }
        if changes >= MOST_CHANGES {
            self.roles_due = true; // the rest at the next look, once these have gone
            return;
        }
        if members.len() == PAGE
            && let Some(last) = members.last()
        {
            let after = last.id();
            self.read_members(cx, &after, changes);
        }
    }

    /// A member changed (their roles, say): put right at once, by hand-given roles too.
    pub(crate) fn member_changed(&mut self, cx: &Cx<'_>, member: &Member) {
        if self.settings.on("roles.sync") {
            self.put_right(cx, member, MOST_CHANGES);
        }
    }

    /// Their rank roles as their linked player's rank says: what's missing given, what's theirs by hand taken off.
    /// How many changes it made.
    fn put_right(&mut self, cx: &Cx<'_>, member: &Member, most: usize) -> usize {
        let Some(guild) = self.facts.guild.as_ref().map(|g| g.id.clone()) else { return 0 };
        if self.rank_roles_wait().is_some() {
            return 0; // said at the look
        }
        let id = member.id();
        if id.is_empty() || member.user.as_ref().is_some_and(|u| u.bot) {
            return 0;
        }
        let rank = crate::links::player_of(cx.db, &id).map(|(player, _)| vergil::Book::new(cx.db).rank_by_id(&player).unwrap_or(Rank::Player)).unwrap_or(Rank::Player);
        let rank = crate::ranks::wears(rank); // the host wears faculty's (D24)
        let top = self.facts.top_position();
        let mut changes = 0;
        for (reference, role_rank) in crate::ranks::rank_roles(&self.settings) {
            let Some(role) = self.facts.find_role(&reference).cloned() else { continue };
            if role.managed || role.position >= top {
                continue; // the bot can't give it: /huragok check says so
            }
            let wears = member.roles.contains(&role.id);
            let should = role_rank == rank;
            if wears == should || changes >= most {
                continue;
            }
            let method = if should { Method::Put } else { Method::Delete };
            let call = Call::new(method, format!("guilds/{guild}/members/{id}/roles/{}", role.id), None).because("Huragok's rank roles");
            let what = if should { "giving a rank role" } else { "taking off a rank role given by hand" };
            self.put(cx, Queued::new(call, Priority::Chat, "guild", what, Then::Role).tagged("members"));
            changes += 1;
        }
        // A side's role (`[sides] roles`) and the leaders' top roles (`[roles] top_roles`)
        let mut more: Vec<(String, bool)> = Vec::new();
        if self.settings.on("sides.roles") {
            let side = self.side_role_of(cx, &id);
            for (name, key) in [("red", "sides.red_role"), ("blue", "sides.blue_role")] {
                let reference = self.settings.text(key);
                if !reference.is_empty() {
                    more.push((reference, side.as_deref() == Some(name)));
                }
            }
        }
        if self.settings.on("roles.top_roles") {
            let player = crate::links::player_of(cx.db, &id).map(|(p, _)| p);
            for (role, holders) in self.top_holders(cx) {
                if let Some(why) = self.top_role_waits(&role) {
                    self.say_once(&format!("roles-wait:{why}"), crate::bot::Level::Warning, why);
                    continue;
                }
                more.push((role, player.as_ref().is_some_and(|p| holders.contains(p))));
            }
        }
        for (reference, should) in more {
            let Some(role) = self.facts.find_role(&reference).cloned() else { continue };
            if role.managed || role.position >= top || member.roles.contains(&role.id) == should || changes >= most {
                continue;
            }
            let method = if should { Method::Put } else { Method::Delete };
            let call = Call::new(method, format!("guilds/{guild}/members/{id}/roles/{}", role.id), None).because("Huragok's roles");
            self.put(cx, Queued::new(call, Priority::Chat, "guild", if should { "giving a role" } else { "taking off a role" }, Then::Role).tagged("members"));
            changes += 1;
        }
        changes
    }

    /// Who wears each top role: the linked leaders of its board (`[roles] top`, `{board = role}`, the best
    /// `top_count`), worked out at most every 5 minutes.
    fn top_holders(&mut self, cx: &Cx<'_>) -> Vec<(String, std::collections::HashSet<String>)> {
        if let Some((at, held)) = &self.top_holders
            && cx.clock.mono.duration_since(*at) < std::time::Duration::from_secs(300)
        {
            return held.clone();
        }
        let count = (self.settings.number("roles.top_count").max(1.0) as usize).min(25);
        let mut held = Vec::new();
        for (entry, role) in self.settings.table("roles.top") {
            let Some(role) = role.as_str().map(str::to_owned) else { continue };
            let Some(mut board) = crate::standings::board_of_entry(&entry.to_lowercase()) else { continue };
            board.rows = count;
            let mut reading = stats::boards::Reading::at(cx.clock.wall);
            reading.min_games = self.settings.number("stats.min_games").max(1.0) as i64;
            let leaders = stats::boards::board(cx.db, &board, &reading).unwrap_or_default();
            held.push((role, leaders.into_iter().map(|r| r.player_id).collect()));
        }
        self.top_holders = Some((cx.clock.mono, held.clone()));
        held
    }
}
