//! Server roles (D17): Huragok's ranks kept in step with Project Reclaimer's roles (0.10.10+), on every server whose
//! program has them. A member holds VIP, a probationary moderator `prospect`, a moderator Mod, faculty `faculty`, the
//! host Project Reclaimer's own Host (D24: the standard role, given as the console gives it, no block written); an
//! admin is on the server's own admin list, which gives Admin, as before roles.
//!
//! - **Where:** only on a server whose console answers `role list`. One that answers "Unknown command" (before 0.10.10)
//!   keeps the immune list, faculty go on its admin list, and the service warns that it needs updating
//!   ([`super::Effect::Roles`]; D22: every server is meant to run 0.10.12 or later).
//! - **The blocks Huragok needs** (`[roles.faculty]`, `[roles.prospect]`, [`ROLE_BLOCKS`]): each written into the
//!   server's `dedicated.toml` only once someone holds the rank it's for (faculty, a probationary moderator) and the
//!   server's list lacks it, once a connection, then the server reloads. A server with nobody of those ranks is never
//!   written to. The host's own block of that name stands (B2's rule for the voice keys: only what's Huragok's is
//!   written).
//! - **When:** as a server's console connects (Huragok starting, the switch from Python: the exported ranks), every ten
//!   minutes with the other lists, and as a rank changes ([`Vergil::role_lines`], from `set_rank`).
//! - **Only Huragok's own come off** (`added by Vergil (RCON)` in the list): a role the host gave in `dedicated.toml`
//!   or on the console stays. A rank changed in Huragok takes off the console's role it was taken in from too.
//! - **Taken in:** a role someone gives on a server (an admin's own `/role`, a console tool) is the matching rank,
//!   on every server, as an admin made on a server is. One given in Huragok's own name is never taken in: it's
//!   Huragok's, so a late echo is never a new action (X12). **Faculty and the host are never taken in** (D24): they're
//!   given and taken only in Huragok's window or terminal on the host's own machine, faculty with a confirm, so a
//!   `faculty` or Host role given on a server stays the server's own, and a faculty's or the host's rank stays
//!   whatever is given or taken there.
//! - **Roles replace the immune list** (D22): where there are roles, nobody is put on it (VIP, Prospect, Mod, Admin
//!   and faculty all hold `vote.exempt`); Huragok's own entry still comes off someone whose rank has gone.
//! - **Faculty are admins on every server** (D22): their own role's `preset:admin` makes them so where there are roles
//!   (with Admin's 10080-minute bans); where there are none, the admin list does (Huragok's own entries only).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{Answer, Cx, Level, Line, Then, Vergil, text_of};
use crate::echo::EchoKind;
use crate::rank::{ROLE_BLOCKS, Rank, RoleBlock};
use crate::tag::{is_player_id, tag};
use crate::who::{CONSOLE, acting_name, by_a_person, through_console, who};

/// A server's roles, as its `role list` gives them (Project Reclaimer 0.10.12: each role's `name`, `title`, `rank`,
/// `can`, `ban_minutes` and `holders`, each holder `"<player ID> (<where from>)"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerRoles {
    /// The roles it has, by name (lower case).
    pub names: BTreeSet<String>,
    /// Who holds which, by player ID: (role, where from: `admins`, `dedicated.toml`, `added by Alice (RCON)`).
    pub holders: BTreeMap<String, Vec<(String, String)>>,
}

impl ServerRoles {
    /// From `role list`'s data; `None` when it holds no roles.
    pub fn read(data: &Value) -> Option<ServerRoles> {
        let roles = data.get("roles")?.as_array()?;
        let mut read = ServerRoles::default();
        for role in roles {
            let Some(name) = role.get("name").and_then(Value::as_str).map(str::to_lowercase) else { continue };
            for holder in role.get("holders").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let (id, from) = holder.trim().split_once(' ').unwrap_or((holder.trim(), ""));
                let from = from.trim();
                let from = from.strip_prefix('(').and_then(|f| f.strip_suffix(')')).unwrap_or(from);
                read.holders.entry(id.to_lowercase()).or_default().push((name.clone(), from.to_owned()));
            }
            read.names.insert(name);
        }
        Some(read)
    }

    /// The roles someone holds, with where each comes from.
    pub fn held(&self, id: &str) -> &[(String, String)] {
        self.holders.get(id).map_or(&[], Vec::as_slice)
    }
}

/// A role the console gave (kept in the ban list), not one of `dedicated.toml`'s or the admin list's.
fn console_given(from: &str) -> bool {
    from.starts_with("added by ")
}

impl Vergil {
    /// Where a role Huragok gives comes from, as the server lists it: `added by Vergil (RCON)`.
    fn ours(&self) -> String {
        format!("added by {}{CONSOLE}", self.settings.name)
    }

    /// A server's `role list` answered: what it has. A program with no roles keeps the immune list alone; one lacking a
    /// block someone's rank needs gets it in its file and reloads, once a connection; then every rank is put on.
    pub(super) fn roles_listed(&mut self, cx: &Cx<'_>, server: i64, answer: &Answer) {
        let read = match answer {
            Answer::Reply { ok: true, data, .. } => ServerRoles::read(data),
            Answer::Reply { ok: false, text, .. } if text.to_lowercase().contains("unknown command") => None,
            Answer::Reply { text, .. } => {
                self.log(Level::Warning, Some(server), "rank", format!("couldn't read this server's roles: {text}"));
                return;
            }
            Answer::NotSent(_) | Answer::NoReply(_) => return, // asked again at the next look
        };
        let Some(view) = self.servers.get_mut(&server) else { return };
        let Some(roles) = read else {
            if view.has_roles != Some(false) {
                view.has_roles = Some(false);
                view.roles = None;
                self.log(Level::Warning, Some(server), "rank", "no server roles here (a program before 0.10.10, where every server is meant to run 0.10.12 or later): ranks stay on its admin and immune lists, faculty on its admin list".to_owned());
            }
            self.out.push(super::Effect::Roles { server, has: false });
            return;
        };
        view.has_roles = Some(true);
        view.roles = Some(roles);
        self.out.push(super::Effect::Roles { server, has: true });
        self.sync_roles(cx, server);
    }

    /// The blocks a server lacks that someone's rank needs, into its file, each once a connection. Whether the server
    /// reloads for them: then its roles are asked again, and every rank put on with them.
    pub(super) fn put_needed_roles(&mut self, cx: &Cx<'_>, server: i64) -> bool {
        let Some(view) = self.servers.get(&server).filter(|s| s.connected && s.has_roles == Some(true)) else { return false };
        let Some(roles) = view.roles.as_ref() else { return false };
        let lacking: Vec<RoleBlock> =
            ROLE_BLOCKS.iter().filter(|b| !roles.names.contains(b.name) && !view.roles_tried.contains(b.name)).copied().collect();
        if lacking.is_empty() {
            return false;
        }
        let ranked = self.db("the ranks", cx.book.ranked());
        let needed: Vec<RoleBlock> = lacking.into_iter().filter(|b| ranked.iter().any(|r| r.3.role() == Some(b.name))).collect();
        if needed.is_empty() {
            return false;
        }
        if let Some(view) = self.servers.get_mut(&server) {
            view.roles_tried.extend(needed.iter().map(|b| b.name.to_owned()));
        }
        self.put_roles(cx, server, &needed)
    }

    /// `blocks` into the server's file. Whether it reloads for them.
    fn put_roles(&mut self, cx: &Cx<'_>, server: i64, blocks: &[RoleBlock]) -> bool {
        let missing: Vec<&str> = blocks.iter().map(|b| b.name).collect();
        match cx.files.put_roles(server, blocks) {
            Ok(put) => {
                if !put.written.is_empty() {
                    let blocks = put.written.iter().map(|name| format!("[roles.{name}]")).collect::<Vec<_>>().join(" and ");
                    let line = format!("wrote {blocks} into {} (Huragok's ranks as this server's roles); the server reloads it", put.path);
                    self.log(Level::Info, Some(server), "rank", line);
                }
                for name in put.hosts.iter().filter(|name| missing.contains(&name.as_str())) {
                    let line = format!("[roles.{name}] in {} is the host's own, so Huragok leaves it; the server doesn't have it now (a reload will apply it)", put.path);
                    self.log(Level::Warning, Some(server), "rank", line);
                }
                let waiting = put.ours.iter().any(|name| missing.contains(&name.as_str()));
                if put.written.is_empty() && !waiting {
                    return false;
                }
                if waiting && put.written.is_empty() {
                    self.log(Level::Info, Some(server), "rank", format!("Huragok's roles are in {} but not in force here: the server reloads it", put.path));
                }
                self.send(server, vec![Line::new("reload", &[], None)], Some("roles reload"), false, Then::Reloaded);
                true
            }
            Err(error) => {
                let names = missing.iter().map(|name| format!("[roles.{name}]")).collect::<Vec<_>>().join(" and ");
                let line = format!("couldn't put {names} into this server's dedicated.toml ({error}): no role here for the ranks it's for until it can");
                self.log(Level::Warning, Some(server), "rank", line);
                false
            }
        }
    }

    /// The server reloaded (or refused to) after Huragok's blocks were written: its roles are asked again, and the
    /// ranks put on with what it has.
    pub(super) fn reloaded(&mut self, server: i64, answer: &Answer) {
        match answer {
            Answer::Reply { ok: true, text, .. } => self.log(Level::Info, Some(server), "rank", format!("the server reloaded: {}", text.trim())),
            other => {
                let line = format!("the server's reload for Huragok's roles didn't go through ({}): the roles apply at its next reload or restart", other.text());
                self.log(Level::Warning, Some(server), "rank", line);
            }
        }
        if self.servers.get(&server).is_some_and(|s| s.connected) {
            self.send(server, vec![Line::new("role", &["list"], None)], Some("roles"), false, Then::Roles);
        }
    }

    /// Every rank put on a server's roles: the role each rank is given as where it's missing; Huragok's own taken off
    /// someone whose rank doesn't give it any more. The host's own (in `dedicated.toml`, or given on the console) stay.
    pub(super) fn sync_roles(&mut self, cx: &Cx<'_>, server: i64) {
        if self.put_needed_roles(cx, server) {
            return; // once the server has reloaded and listed its roles again
        }
        let Some(roles) = self.servers.get(&server).and_then(|s| s.roles.clone()) else { return };
        let ranked = self.db("the ranks", cx.book.ranked());
        let ours = self.ours();
        let me = self.settings.name.clone();
        let mut lines = Vec::new();
        for (_, id, _, rank) in &ranked {
            let held = roles.held(id);
            match rank.role().filter(|role| roles.names.contains(*role)) {
                Some(role) if held.iter().any(|(r, _)| r == role) => {
                    // Theirs another way (the host's file): a stale one of Huragok's would outrank it
                    if held.iter().any(|(r, from)| r != role && *from == ours) {
                        lines.push(Line::new("role", &["remove", id], Some(&me)));
                    }
                }
                Some(role) => lines.push(Line::new("role", &["add", id, role], Some(&me))),
                None if held.iter().any(|(_, from)| *from == ours) => lines.push(Line::new("role", &["remove", id], Some(&me))),
                None => {}
            }
        }
        for (id, held) in &roles.holders {
            if !ranked.iter().any(|r| r.1 == *id) && held.iter().any(|(_, from)| *from == ours) {
                lines.push(Line::new("role", &["remove", id], Some(&me)));
            }
        }
        if lines.is_empty() {
            return;
        }
        let count = lines.len();
        self.roles_sent(server, &lines);
        self.send_marked(cx, server, lines, None, false, Then::Nothing);
        self.log(Level::Info, Some(server), "rank", format!("this server's roles kept in step with Huragok's ranks ({count} changes)"));
    }

    /// The role lines one rank change needs on one server (none until its roles are known: their answer puts every
    /// rank on). The console's role of the old rank comes off with it, taken in from a server or Huragok's own.
    pub(super) fn role_lines(&mut self, server: i64, id: &str, old: Rank, new: Rank) -> Vec<Line> {
        let Some(roles) = self.servers.get(&server).filter(|s| s.has_roles == Some(true)).and_then(|s| s.roles.as_ref()) else {
            return Vec::new();
        };
        let held = roles.held(id);
        let ours = self.ours();
        let me = self.settings.name.clone();
        let lines = match new.role().filter(|role| roles.names.contains(*role)) {
            Some(role) if held.iter().any(|(r, _)| r == role) => Vec::new(),
            Some(role) => vec![Line::new("role", &["add", id, role], Some(&me))],
            None if held.iter().any(|(r, from)| console_given(from) && (*from == ours || Some(r.as_str()) == old.role())) => {
                vec![Line::new("role", &["remove", id], Some(&me))]
            }
            None => Vec::new(),
        };
        self.roles_sent(server, &lines);
        lines
    }

    /// What's sent changes what the server holds: the snapshot follows, so the next decision sees it.
    fn roles_sent(&mut self, server: i64, lines: &[Line]) {
        let ours = self.ours();
        let Some(roles) = self.servers.get_mut(&server).and_then(|s| s.roles.as_mut()) else { return };
        for line in lines.iter().filter(|l| l.word == "role" && l.args.len() >= 2) {
            let held = roles.holders.entry(line.args[1].to_lowercase()).or_default();
            held.retain(|(_, from)| !console_given(from));
            if line.args[0] == "add"
                && let Some(role) = line.args.get(2)
            {
                held.push((role.clone(), ours.clone()));
            }
        }
        roles.holders.retain(|_, held| !held.is_empty());
    }

    /// A server announced a role given or taken (`role_added`, `role_removed`). Huragok's own is its echo. Someone
    /// else's is the matching rank, on every server: given, that rank; taken, the rank it gave goes (no rank left, as an
    /// admin unmade by hand, D16). Faculty are the host's to change, in Huragok alone.
    pub(super) fn role_announced(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        let id = text_of(data, "id").to_lowercase();
        let role = text_of(data, "role").to_lowercase();
        let by = text_of(data, "by");
        if !is_player_id(&id) {
            return;
        }
        if let Some(roles) = self.servers.get_mut(&server).and_then(|s| s.roles.as_mut()) {
            let held = roles.holders.entry(id.clone()).or_default();
            held.retain(|(_, from)| !console_given(from));
            if name == "role_added" {
                held.push((role.clone(), format!("added by {by}")));
            }
            roles.holders.retain(|_, held| !held.is_empty());
        }
        if self.echo(cx, server, EchoKind::Role, &id) || !by_a_person(&by) {
            return;
        }
        if through_console(&by) && acting_name(&by) == self.settings.name {
            return; // given in Huragok's name: Huragok's own, its mark already gone (a late echo is never a new action)
        }
        let now = cx.clock.wall;
        let player_name = text_of(data, "name");
        let key = cx.book.player_key(&id, &player_name, now);
        let key = self.db("a player", key);
        let old = self.db("a rank", cx.book.rank_of(key));
        let shown = tag(&player_name, &id, "", "", true);
        let how = if name == "role_added" { "given" } else { "taken" };
        if old >= Rank::Faculty {
            let line = format!("{shown} is {}: the server's {role} role {how} by {} changes nothing (faculty and the host are changed only by the host, in Huragok)", old.a(), who(&by));
            self.log(Level::Warning, Some(server), "rank", line);
            return;
        }
        let Some(from) = Rank::from_role(&role) else {
            let line = if role == "host" {
                format!("{shown}: the server's Host role {how} by {}; the host rank is given only in Huragok on the host's own machine, so it stays the server's own", who(&by))
            } else {
                format!("{shown}: the server's {role} role {how} by {}; not one of Huragok's ranks, so it stays the server's own", who(&by))
            };
            self.log(Level::Info, Some(server), "rank", line);
            return;
        };
        if from == Rank::Faculty {
            // Giving faculty asks the host for a confirm, in Huragok (D24): a role given on a server can't be asked
            let line = format!("{shown}: the server's faculty role {how} by {}; faculty are given only in Huragok's window or terminal, with a confirm, so it stays the server's own", who(&by));
            self.log(Level::Warning, Some(server), "rank", line);
            return;
        }
        let new = match name {
            "role_added" if from != old => from,
            "role_removed" if from == old => Rank::Player,
            _ => return,
        };
        self.set_rank(cx, key, &id, old, new, &who(&by), Some(server));
        self.log(Level::Info, Some(server), "rank", format!("{shown} is {} now (was {}), by {} → every server", new.a(), old.a(), who(&by)));
    }
}
