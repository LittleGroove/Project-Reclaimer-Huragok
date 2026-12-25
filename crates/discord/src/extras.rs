//! What the bot shows of the servers beyond the board and the presence line (the second half, D4's cosmetic extras):
//! its bio and nickname in its Discord, channel names and topics, voice channels' status, seeding pings (a server
//! with a few on, worth filling) and `/notify` (a member pinged when a server reaches a count, or a game type starts).
//! The Python version's `status.py` (profile, channels, voice_status, seeding) and `staff.py` (/notify).
//!
//! - Each is sent only when what it says changed, at most every `update_minutes`; names and topics share Discord's
//!   limit of 2 in 10 minutes a channel (`limits.rename_minutes`), voice status its own.
//! - A refused channel isn't asked again until Discord's read again (the refusal guard).
//! - Seeding and /notify's cooldowns are kept in `cooldowns` (X6): a restart doesn't ping again.

use std::time::Duration;

use serde_json::{Value, json};

use crate::bot::{Bot, Cx, ServerNow, Then};
use crate::clean::clean;
use crate::card::Card;
use crate::model::Interaction;
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::store;
use crate::texts::{fill, heading};

/// A subscription: (id, member, value, server, last pinged).
type Subscription = (i64, String, String, Option<i64>, Option<i64>);

/// Subscriptions a member may have.
pub const MOST_PER_MEMBER: i64 = 5;

impl Bot {
    /// Every placeholder a template can use; with a server, its own too (else the busiest stands in).
    pub(crate) fn template_values(&self, cx: &Cx<'_>, server: Option<&ServerNow>) -> Vec<(&'static str, String)> {
        let up: Vec<&ServerNow> = self.servers.values().filter(|s| s.up).collect();
        let players: usize = up.iter().map(|s| s.players.len()).sum();
        let unique: i64 = cx.db.query_row("SELECT COUNT(*) FROM players", [], |r| r.get(0)).unwrap_or(0);
        let mut values = vec![
            ("players_total", players.to_string()),
            ("servers_up", up.len().to_string()),
            ("servers", self.servers.len().to_string()),
            ("unique_players", unique.to_string()),
        ];
        let row = server.or_else(|| up.iter().max_by_key(|s| s.players.len()).copied());
        if let Some(s) = row {
            values.extend([
                ("server", clean(&s.name)),
                ("map", clean(&s.map)),
                ("mode", clean(&s.mode)),
                ("players", s.players.len().to_string()),
                ("max", if s.max > 0 { s.max.to_string() } else { String::new() }),
                ("state", if s.up { "Online".to_owned() } else { "Offline".to_owned() }),
                ("state_emoji", if s.up { "🟢".to_owned() } else { "🔴".to_owned() }),
                ("uptime", clean(&s.uptime)),
                ("playlist", clean(&s.playlist)),
                ("next", clean(&s.next)),
            ]);
        }
        values
    }

    fn filled(&self, cx: &Cx<'_>, template: &str, server: Option<&ServerNow>) -> String {
        let values = self.template_values(cx, server);
        let pairs: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
        fill(template, &pairs)
    }

    /// Due: `what` hasn't been looked at for `minutes` (kept in memory: a restart looks at once, and sends only
    /// what changed).
    fn extra_due(&mut self, cx: &Cx<'_>, what: &str, minutes: f64) -> bool {
        let every = Duration::from_secs_f64(minutes.max(0.5) * 60.0);
        let due = self.extras_at.get(what).is_none_or(|at| cx.clock.mono.duration_since(*at) >= every);
        if due {
            self.extras_at.insert(what.to_owned(), cx.clock.mono);
        }
        due
    }

    /// Once a tick, online: what's due of the extras.
    pub(crate) fn extras(&mut self, cx: &Cx<'_>) {
        if self.settings.on("status.bio.enabled") && self.extra_due(cx, "bio", self.settings.number("status.bio.update_minutes")) {
            let text = self.filled(cx, &self.settings.text("status.bio.text"), None);
            self.profile(cx, "bio", &crate::clean::cut(&text, 190));
        }
        if self.settings.on("status.nickname.enabled") && self.extra_due(cx, "nick", self.settings.number("status.nickname.update_minutes")) {
            let text = self.filled(cx, &self.settings.text("status.nickname.template"), None);
            self.profile(cx, "nick", &crate::clean::cut(&text, 32));
        }
        let names = self.settings.on("status.channel_names.enabled") && self.extra_due(cx, "names", self.settings.number("status.channel_names.update_minutes"));
        let topics = self.settings.on("status.topics.enabled") && self.extra_due(cx, "topics", self.settings.number("status.topics.update_minutes"));
        if names || topics {
            self.channel_texts(cx, names, topics);
        }
        if self.settings.on("status.voice_status.enabled") && self.extra_due(cx, "voice", self.settings.number("status.voice_status.update_minutes")) {
            self.voice_status(cx);
        }
        if self.settings.on("status.seeding.enabled") && self.extra_due(cx, "seeding", 0.5) {
            self.seeding(cx);
        }
        if self.settings.on("notify.enabled") {
            self.notify_counts(cx);
        }
    }

    /// The bot's bio or nickname in its Discord, when it changed.
    fn profile(&mut self, cx: &Cx<'_>, field: &str, text: &str) {
        let key = format!("profile:{field}");
        let guild = self.settings.guild();
        if text.trim().is_empty() || guild.is_empty() || store::post(cx.db, &key).ok().flatten().and_then(|(_, v, _)| v).as_deref() == Some(text) {
            return;
        }
        let call = Call::new(Method::Patch, format!("guilds/{guild}/members/@me"), Some(json!({field: text})));
        let then = Then::Stored { key: key.clone(), value: text.to_owned() };
        self.put(cx, Queued::new(call, Priority::Status, "profile", format!("the bot's {field}"), then).keyed(key.clone()).tagged(key));
    }

    /// `{channel: template}` or `{channel: {server, template}}` as (channel ID, its text).
    fn templated(&self, cx: &Cx<'_>, table: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (reference, entry) in self.settings.table(table) {
            let id = self.channel_id(&reference);
            if id.is_empty() {
                continue;
            }
            let (template, server) = match &entry {
                Value::Object(o) => (o.get("template").and_then(Value::as_str).unwrap_or("").to_owned(), o.get("server").and_then(Value::as_str).map(str::to_owned)),
                other => (other.as_str().unwrap_or("").to_owned(), None),
            };
            let row = server.and_then(|name| self.servers.values().find(|s| s.name == name).cloned());
            found.push((id, self.filled(cx, &template, row.as_ref())));
        }
        found
    }

    /// Channel names and topics, one change a channel: they share Discord's 2 in 10 minutes.
    fn channel_texts(&mut self, cx: &Cx<'_>, names: bool, topics: bool) {
        let mut changes: std::collections::BTreeMap<String, serde_json::Map<String, Value>> = std::collections::BTreeMap::new();
        if names {
            for (channel, text) in self.templated(cx, "status.channel_names.channels") {
                if !text.trim().is_empty() {
                    changes.entry(channel).or_default().insert("name".into(), json!(crate::clean::cut(&text, 100)));
                }
            }
        }
        if topics {
            for (channel, text) in self.templated(cx, "status.topics.channels") {
                changes.entry(channel).or_default().insert("topic".into(), json!(crate::clean::cut(&text, 1024)));
            }
        }
        let gap = Duration::from_secs_f64(self.settings.number("limits.rename_minutes").max(5.0) * 60.0);
        for (channel, fields) in changes {
            let key = format!("rename:{channel}");
            let said = Value::Object(fields.clone()).to_string();
            if self.blocked.contains_key(&key) || store::post(cx.db, &key).ok().flatten().and_then(|(_, v, _)| v).as_deref() == Some(said.as_str()) {
                continue;
            }
            let call = Call::new(Method::Patch, format!("channels/{channel}"), Some(Value::Object(fields))).because("Huragok's status");
            let then = Then::Stored { key: key.clone(), value: said };
            let mut job = Queued::new(call, Priority::Status, key.clone(), "a channel's name or topic", then).keyed(key.clone()).tagged(key);
            job.gap = gap;
            self.put(cx, job);
        }
    }

    /// Voice channels' status.
    fn voice_status(&mut self, cx: &Cx<'_>) {
        for (channel, text) in self.templated(cx, "status.voice_status.channels") {
            let key = format!("voice:{channel}");
            let text = crate::clean::cut(&text, 500);
            if self.blocked.contains_key(&key) || store::post(cx.db, &key).ok().flatten().and_then(|(_, v, _)| v).as_deref() == Some(text.as_str()) {
                continue;
            }
            let call = Call::new(Method::Put, format!("channels/{channel}/voice-status"), Some(json!({"status": text})));
            let then = Then::Stored { key: key.clone(), value: text };
            self.put(cx, Queued::new(call, Priority::Status, key.clone(), "a voice channel's status", then).keyed(key.clone()).tagged(key));
        }
    }

    /// A server with a few on (`seed_at`, low to high): worth asking people to come and fill it, once a
    /// `cooldown_minutes` a server (kept in `cooldowns`).
    fn seeding(&mut self, cx: &Cx<'_>) {
        let range = self.settings.get("status.seeding.seed_at").clone();
        let low = range.get(0).and_then(Value::as_u64).unwrap_or(1) as usize;
        let high = range.get(1).and_then(Value::as_u64).unwrap_or(3) as usize;
        let cooldown = (self.settings.number("status.seeding.cooldown_minutes").max(1.0) * 60.0) as i64;
        let wanted: Vec<(i64, String, usize)> = self.servers.values().filter(|s| s.up && (low..=high).contains(&s.players.len())).map(|s| (s.id, s.name.clone(), s.players.len())).collect();
        for (server, name, count) in wanted {
            let key = format!("seeding:{server}");
            if store::cooldown(cx.db, &key, cx.clock.wall).ok().flatten().is_some() {
                continue;
            }
            let _ = store::set_cooldown(cx.db, &key, Some(cx.clock.wall + cooldown));
            let line = format!("{} has {count} on: come and fill it", clean(&name));
            let card = Card::new("seeding-wanted", line, heading(&self.settings, "hello", "Come and play"), lore::Part::Superintendent).on(server, &name);
            self.deliver(cx, card);
        }
    }

    // ---- /notify ------------------------------------------------------------------------------------------------

    /// `/notify players <count> [server]`, `/notify game <mode> [server]`, `/notify list`, `/notify stop`.
    pub(crate) fn notify_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.settings.on("notify.enabled") {
            self.answer(cx, i, "Notifications aren't switched on here.", None);
            return;
        }
        let member = i.who().id();
        let server_name = i.option("server");
        let server: Option<i64> = if server_name.trim().is_empty() {
            None
        } else {
            match self.servers.values().find(|s| s.name.eq_ignore_ascii_case(server_name.trim())) {
                Some(s) => Some(s.id),
                None => {
                    self.answer(cx, i, &format!("There's no server called {} here.", clean(&server_name)), None);
                    return;
                }
            }
        };
        let place = if server_name.trim().is_empty() { "a server".to_owned() } else { clean(server_name.trim()) };
        let sub = i.subcommand();
        let (kind, value, said) = match sub.as_str() {
            "players" => {
                let count: i64 = i.option("count").trim().parse().unwrap_or(0);
                if !(1..=128).contains(&count) {
                    self.answer(cx, i, "How many players: 1 to 128.", None);
                    return;
                }
                ("players", count.to_string(), format!("You'll be pinged when {place} reaches {count} player{}.", if count == 1 { "" } else { "s" }))
            }
            "game" => {
                let mode = i.option("mode").trim().to_owned();
                if mode.chars().count() < 2 {
                    self.answer(cx, i, "Which game type: a word of it will do (Slayer, Infection).", None);
                    return;
                }
                let on = if server_name.trim().is_empty() { "any server".to_owned() } else { place.clone() };
                ("game", mode.clone(), format!("You'll be pinged when {} starts on {on}.", clean(&mode)))
            }
            "list" => {
                let rows: Vec<(String, String, Option<i64>)> = cx
                    .db
                    .prepare("SELECT kind, value, server FROM subscriptions WHERE member = ?1 ORDER BY id")
                    .and_then(|mut s| s.query_map([&member], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
                    .unwrap_or_default();
                let lines: Vec<String> = rows
                    .iter()
                    .map(|(kind, value, server)| {
                        let where_ = server.map(|s| clean(&self.server_name(cx, s)));
                        if kind == "players" {
                            format!("{} reaching {value} players", where_.unwrap_or_else(|| "Any server".into()))
                        } else {
                            format!("{} starting on {}", clean(value), where_.unwrap_or_else(|| "any server".into()))
                        }
                    })
                    .collect();
                let text = if lines.is_empty() { "Nothing yet. `/notify players` or `/notify game` will do it.".to_owned() } else { lines.join("\n") };
                self.look_answer(cx, i, &text);
                return;
            }
            _ => {
                let gone = cx.db.execute("DELETE FROM subscriptions WHERE member = ?1", [&member]).unwrap_or(0);
                let text = if gone > 0 { format!("Stopped {gone} alert{}.", if gone == 1 { "" } else { "s" }) } else { "You had none.".to_owned() };
                self.done_answer(cx, i, &text);
                return;
            }
        };
        let have: i64 = cx.db.query_row("SELECT COUNT(*) FROM subscriptions WHERE member = ?1", [&member], |r| r.get(0)).unwrap_or(0);
        if have >= MOST_PER_MEMBER {
            self.answer(cx, i, &format!("That's the most you can have: {MOST_PER_MEMBER}. `/notify stop` clears them."), None);
            return;
        }
        let _ = cx.db.execute("INSERT INTO subscriptions (member, kind, value, server, last) VALUES (?1, ?2, ?3, ?4, NULL)", db::rusqlite::params![member, kind, value, server]);
        self.done_answer(cx, i, &said);
    }

    /// Each server's count, crossing a member's: they're pinged once (then not before `notify.cooldown_minutes`).
    fn notify_counts(&mut self, cx: &Cx<'_>) {
        let now: Vec<(i64, String, usize)> = self.servers.values().filter(|s| s.up && s.connected).map(|s| (s.id, s.name.clone(), s.players.len())).collect();
        let rows: Vec<Subscription> = cx
            .db
            .prepare("SELECT id, member, value, server, last FROM subscriptions WHERE kind = 'players'")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect())
            .unwrap_or_default();
        for (id, member, value, server, last) in rows {
            let wanted: usize = value.parse().unwrap_or(usize::MAX);
            for (sid, name, count) in &now {
                if server.is_some_and(|s| s != *sid) {
                    continue;
                }
                let before = self.notify_seen.get(sid).copied().unwrap_or(0);
                if *count >= wanted && before < wanted {
                    let text = format!("{} has {count} players on now", clean(name));
                    self.notify_ping(cx, id, &member, last, &text);
                }
            }
        }
        for (sid, _, count) in now {
            self.notify_seen.insert(sid, count);
        }
    }

    /// A game started on a server: those who asked for its type are pinged.
    pub(crate) fn notify_game(&mut self, cx: &Cx<'_>, server: i64, mode: &str) {
        if !self.settings.on("notify.enabled") || mode.is_empty() {
            return;
        }
        let rows: Vec<Subscription> = cx
            .db
            .prepare("SELECT id, member, value, server, last FROM subscriptions WHERE kind = 'game'")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect())
            .unwrap_or_default();
        let name = self.server_name(cx, server);
        for (id, member, value, on, last) in rows {
            if on.is_some_and(|s| s != server) || !mode.to_lowercase().contains(&value.to_lowercase()) {
                continue;
            }
            let text = format!("{} started on {}", clean(mode), clean(&name));
            self.notify_ping(cx, id, &member, last, &text);
        }
    }

    fn notify_ping(&mut self, cx: &Cx<'_>, id: i64, member: &str, last: Option<i64>, text: &str) {
        let cooldown = (self.settings.number("notify.cooldown_minutes").max(1.0) * 60.0) as i64;
        if last.is_some_and(|at| cx.clock.wall - at < cooldown) {
            return;
        }
        let line = self.settings.kind("notify-told");
        let channel = self.channel_id(if line.channel.is_empty() { "info" } else { &line.channel });
        if channel.is_empty() || self.blocked.contains_key(&format!("channel:{channel}")) {
            return;
        }
        let _ = cx.db.execute("UPDATE subscriptions SET last = ?2 WHERE id = ?1", db::rusqlite::params![id, cx.clock.wall]);
        let body = json!({"content": format!("<@{member}> {text}"), "allowed_mentions": {"users": [member]}});
        let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), "a /notify ping", Then::Nothing).tagged(format!("channel:{channel}")));
    }
}
