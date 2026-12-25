//! The host's own edits from Huragok's window and its commands (D10, D22): each server's feed channel, where each
//! kind of channel is, where each message kind posts, and staff's notes and flags on a player. Each is written once,
//! to the same rows the setup panels and the slash commands write, said in the audit feed, and in force at once (the
//! settings read again; a player's cards say what changed). A refusal is a sentence; nothing here posts a secret.

use serde_json::Value;

use crate::bot::{Bot, Cx};
use crate::clean::{Shown, clean};
use crate::store;

/// Who the audit feed names for the host's edits.
const HOST: &str = "The host (Huragok's window or a command)";

/// The channels by what happens in them, as the GUI lists them: the panels' eight, then the games feed and the stats
/// boards.
pub fn channel_keys() -> Vec<&'static str> {
    crate::settings::SHAPES.iter().map(|(name, _)| *name).chain(["status", "info", "games", "stats"]).collect()
}

impl Bot {
    fn host(&self) -> Shown {
        Shown(HOST.to_owned())
    }

    /// A channel as typed (its ID, `#name` or `name`): its ID, checked against the bot's Discord when it's online.
    fn picked_channel(&self, channel: &str) -> Result<String, String> {
        let text = channel.trim();
        if let Some(found) = self.facts().find_channel(text) {
            return Ok(found.id.clone());
        }
        if self.facts().guild.is_some() {
            return Err(format!("There's no channel {} in the bot's Discord: pick one it can see.", clean(text)));
        }
        if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(text.to_owned());
        }
        Err(format!("The bot isn't online, so {} can't be looked up: give the channel's ID (right-click it in Discord, Copy Channel ID).", clean(text)))
    }

    /// The channel's name for what's said back: `#name`, or `<#id>` while it isn't known.
    fn channel_said(&self, id: &str) -> String {
        self.facts().find_channel(id).and_then(|c| c.name.clone()).map_or_else(|| format!("<#{id}>"), |name| format!("#{}", clean(&name)))
    }

    fn setup_audit(&mut self, cx: &Cx<'_>, what: &str) {
        let who = self.host();
        let line = crate::texts::say(self.settings(), "audit.setup", &[("who", who.as_str()), ("what", what)]);
        self.audit(cx, "audit-setup", &line);
    }

    /// A server's feed channel (D22: none until the host picks one): `channel` empty turns it off.
    pub fn host_feed(&mut self, cx: &Cx<'_>, server: i64, server_name: &str, channel: &str) -> Result<String, String> {
        let name = clean(server_name);
        if channel.trim().is_empty() {
            crate::serverfeed::set_feed(cx.db, server, "", &[]).map_err(|e| format!("Couldn't change it ({e})."))?;
            self.setup_audit(cx, &format!("{name}'s feed channel: none"));
            self.reload(cx, false);
            return Ok(format!("{name}'s feed is off: nothing of it is posted in Discord now."));
        }
        let id = self.picked_channel(channel)?;
        crate::serverfeed::set_feed(cx.db, server, &id, &["all"]).map_err(|e| format!("Couldn't change it ({e})."))?;
        self.setup_audit(cx, &format!("{name}'s feed channel: <#{id}>"));
        self.reload(cx, false);
        Ok(format!("{name}'s feed is on, in {}: chat, games, votes and joins, as if you were there.", self.channel_said(&id)))
    }

    /// Where a kind of channel is (`channels.<key>`): `channel` empty puts it back to falling back on another.
    pub fn host_channel(&mut self, cx: &Cx<'_>, key: &str, channel: &str) -> Result<String, String> {
        let key = key.trim().to_lowercase();
        if !channel_keys().contains(&key.as_str()) {
            return Err(format!("'{}' isn't one of the bot's channels: {}.", clean(&key), channel_keys().join(", ")));
        }
        let setting = format!("channels.{key}");
        if channel.trim().is_empty() {
            store::unset_setting(cx.db, &setting).map_err(|e| format!("Couldn't change it ({e})."))?;
            self.setup_audit(cx, &format!("{setting}: as it falls back"));
            self.reload(cx, false);
            return Ok(format!("The {key} channel isn't set now: what goes there falls back as it does when unset."));
        }
        let id = self.picked_channel(channel)?;
        store::set_setting(cx.db, &setting, &Value::String(id.clone()), cx.clock.wall).map_err(|e| format!("Couldn't change it ({e})."))?;
        self.setup_audit(cx, &format!("{setting}: <#{id}>"));
        self.reload(cx, false);
        Ok(format!("The {key} channel is {} now.", self.channel_said(&id)))
    }

    /// Where one message kind posts: one of the channel keys (`staff`), or a channel itself.
    pub fn host_kind_channel(&mut self, cx: &Cx<'_>, kind: &str, channel: &str) -> Result<String, String> {
        let kind = kind.trim();
        if !self.settings().kinds().contains_key(kind) {
            return Err(format!("'{}' isn't a kind of message the bot posts.", clean(kind)));
        }
        let channel = channel.trim().to_lowercase();
        let value = if channel_keys().contains(&channel.as_str()) { channel.clone() } else { self.picked_channel(&channel)? };
        let sql = "INSERT INTO discord_kinds (kind, channel) VALUES (?1, ?2) ON CONFLICT (kind) DO UPDATE SET channel = excluded.channel";
        cx.db.execute(sql, db::rusqlite::params![kind, value]).map_err(|e| format!("Couldn't change it ({e})."))?;
        let shown = if channel_keys().contains(&value.as_str()) { format!("the {value} channel") } else { self.channel_said(&value) };
        self.setup_audit(cx, &format!("{kind} posts in {shown}"));
        self.reload(cx, false);
        Ok(format!("{kind} posts in {shown} now."))
    }

    /// The flags staff may set on a player (`notes.flags`).
    pub fn flag_words(&self) -> Vec<String> {
        self.settings().table("notes.flags").keys().map(|k| k.to_lowercase()).collect()
    }

    /// A note on a player (by player ID), kept as the usual (`notes.expire_days`): its number.
    pub fn host_note(&mut self, cx: &Cx<'_>, player: &str, text: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("The note says nothing.".to_owned());
        }
        let key = store::player_key(cx.db, player, "", cx.clock.wall).ok_or_else(|| "Huragok has never seen that player.".to_owned())?;
        let days = self.settings().number("notes.expire_days");
        let expires = (days > 0.0).then(|| cx.clock.wall + (days * 86_400.0) as i64);
        cx.db
            .execute(
                "INSERT INTO notes (player, text, by_name, by_id, time, expires) VALUES (?1, ?2, 'Host', 'huragok', ?3, ?4)",
                db::rusqlite::params![key, crate::clean::cut(text, 1000), cx.clock.wall, expires],
            )
            .map_err(|e| format!("That note couldn't be kept ({e})."))?;
        let number = cx.db.last_insert_rowid();
        let who = self.host();
        let tag = self.tag(cx, player, "", false);
        let line = crate::texts::say(self.settings(), "audit.note.add", &[("who", who.as_str()), ("player", tag.as_str())]);
        self.audit(cx, "audit-notes", &line);
        self.of_player(cx, player, None);
        Ok(format!("Noted on {}: note {number}.", tag.as_str()))
    }

    /// A note taken away, by its number.
    pub fn host_unnote(&mut self, cx: &Cx<'_>, number: i64) -> Result<String, String> {
        let gone: Option<(String, String)> =
            cx.db.query_row("SELECT p.player_id, p.name FROM notes n JOIN players p ON p.id = n.player WHERE n.id = ?1", [number], |r| Ok((r.get(0)?, r.get(1)?))).ok();
        let Some((player, name)) = gone else { return Err(format!("There's no note {number}: it may have run out or been taken away.")) };
        cx.db.execute("DELETE FROM notes WHERE id = ?1", [number]).map_err(|e| format!("Couldn't take it away ({e})."))?;
        let who = self.host();
        let tag = self.tag(cx, &player, &name, false);
        let line = crate::texts::say(self.settings(), "audit.note.remove", &[("who", who.as_str()), ("player", tag.as_str())]);
        self.audit(cx, "audit-notes", &line);
        self.of_player(cx, &player, None);
        Ok(format!("Note {number} is gone, from {}.", tag.as_str()))
    }

    /// A flag set on a player (one of `notes.flags`), with why.
    pub fn host_flag(&mut self, cx: &Cx<'_>, player: &str, flag: &str, why: &str) -> Result<String, String> {
        let flag = flag.trim().to_lowercase();
        let listed = self.flag_words();
        if !listed.contains(&flag) {
            return Err(format!("There's no flag called {}: it's one of {}.", clean(&flag), listed.join(", ")));
        }
        let key = store::player_key(cx.db, player, "", cx.clock.wall).ok_or_else(|| "Huragok has never seen that player.".to_owned())?;
        cx.db
            .execute(
                "INSERT INTO flags (player, flag, why, by_name, by_id, time) VALUES (?1, ?2, NULLIF(?3, ''), 'Host', 'huragok', ?4)
                 ON CONFLICT (player, flag) DO UPDATE SET why = excluded.why, by_name = excluded.by_name, by_id = excluded.by_id, time = excluded.time",
                db::rusqlite::params![key, flag, why.trim(), cx.clock.wall],
            )
            .map_err(|e| format!("Couldn't flag them ({e})."))?;
        self.flag_audit(cx, player, &flag, false);
        Ok(format!("Flagged {} {flag}.", self.tag(cx, player, "", false).as_str()))
    }

    /// A flag taken off a player.
    pub fn host_unflag(&mut self, cx: &Cx<'_>, player: &str, flag: &str) -> Result<String, String> {
        let flag = flag.trim().to_lowercase();
        let tag = self.tag(cx, player, "", false);
        let key = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key);
        let taken = key.map_or(0, |key| cx.db.execute("DELETE FROM flags WHERE player = ?1 AND flag = ?2", db::rusqlite::params![key, flag]).unwrap_or(0));
        if taken == 0 {
            return Err(format!("{} isn't flagged {}.", tag.as_str(), clean(&flag)));
        }
        self.flag_audit(cx, player, &flag, true);
        Ok(format!("Unflagged {} {flag}.", tag.as_str()))
    }

    fn flag_audit(&mut self, cx: &Cx<'_>, player: &str, flag: &str, clear: bool) {
        let who = self.host();
        let tag = self.tag(cx, player, "", false);
        let key = if clear { "audit.flag.clear" } else { "audit.flag.set" };
        let line = crate::texts::say(self.settings(), key, &[("who", who.as_str()), ("player", tag.as_str()), ("flag", &format!("**{}**", clean(flag)))]);
        self.audit(cx, "audit-notes", &line);
        self.of_player(cx, player, None);
    }

    /// What the window lists of the bot's Discord to pick from: its text channels, `(id, name)`, in Discord's order.
    pub fn channel_choices(&self) -> Vec<(String, String)> {
        self.facts().message_channels().into_iter().map(|c| (c.id.clone(), c.name.clone().unwrap_or_default())).collect()
    }

    /// The channels the bot can post in now (it sees them and may send there), `(id, name)`, in Discord's order: what an
    /// event rule's post is picked from (decided 3 December 2026: any channel the bot can post in, from a list).
    pub fn postable_channels(&self) -> Vec<(String, String)> {
        let facts = self.facts();
        let wanted = crate::facts::bits::VIEW | crate::facts::bits::SEND;
        facts.message_channels().into_iter().filter(|c| facts.has(wanted, Some(c))).map(|c| (c.id.clone(), c.name.clone().unwrap_or_default())).collect()
    }

    /// Every message kind and where it posts (a channel key or a channel), for the window.
    pub fn kind_channels(&self) -> Vec<(String, String)> {
        self.settings().kinds().iter().map(|(kind, k)| (kind.clone(), k.channel.clone())).collect()
    }
}
