//! The per-server feed channel (D4, new; it replaces the Python version's typed console): a Discord channel that
//! shows one server as if you were in the game: who says what, joins and leaves, games starting and ending, votes,
//! what staff do there, the server starting and stopping. `server_feeds` maps a server to its channel, and what goes in
//! (`shows`: `all`, or some of `chat`, `joins`, `games`, `votes`, `moderation`, `server`). Live medals aren't lines
//! here any more (decided 4 December 2026): each is in its game's kill feed, by the kill that earned it
//! (the Carnage Report's file); a channel's old `medals` shows nothing.
//!
//! - **It's for watching.** Typing there does nothing: the bot never reads it (no Message Content, no messages
//!   intent), and says so once, in a post it pins there, rather than answering each line. Staff act on what they see
//!   with the usual commands.
//! - **A busy server never floods it**: lines wait and go together, one message every `server_feeds.merge_seconds`
//!   at most, and only once the last one's gone (the outbox's pace, then Discord's); past 400 waiting, the oldest
//!   are counted, not posted.
//! - What players wrote is cleaned: no address, no formatting of theirs, nobody pinged.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::bot::{Bot, Cx, Then};
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::store;
use crate::texts::say;

/// Lines waiting for one channel at most.
const MOST_WAITING: usize = 400;
/// One message's room.
const ROOM: usize = 1900;

/// A channel's lines waiting.
#[derive(Debug)]
pub struct Waiting {
    pub(crate) lines: Vec<String>,
    pub(crate) since: Instant,
    pub(crate) dropped: usize,
}

/// Every server's feed channel: (server, channel, what goes in).
pub fn feeds(conn: &db::rusqlite::Connection) -> Vec<(i64, String, Vec<String>)> {
    conn.prepare("SELECT server, channel, shows FROM server_feeds ORDER BY server")
        .and_then(|mut s| {
            s.query_map([], |r| {
                let shows: String = r.get(2)?;
                let shows: Vec<String> = serde_json::from_str::<Value>(&shows).ok().map(|v| crate::settings::pings_of(&v)).unwrap_or_else(|| vec!["all".to_owned()]);
                Ok((r.get(0)?, r.get(1)?, shows))
            })?
            .collect()
        })
        .unwrap_or_default()
}

/// A server's feed channel set (or taken away, with an empty channel): the GUI and the setup panels write this.
pub fn set_feed(conn: &db::rusqlite::Connection, server: i64, channel: &str, shows: &[&str]) -> db::rusqlite::Result<()> {
    if channel.trim().is_empty() {
        conn.execute("DELETE FROM server_feeds WHERE server = ?1", [server])?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO server_feeds (server, channel, shows) VALUES (?1, ?2, ?3) ON CONFLICT (server) DO UPDATE SET channel = excluded.channel, shows = excluded.shows",
        db::rusqlite::params![server, channel.trim(), json!(shows).to_string()],
    )?;
    Ok(())
}

/// What was done, as a line says it: `muted`, `kicked`, `let back`.
pub fn verb(kind: &str) -> &'static str {
    match kind {
        "mute" => "muted",
        "unmute" => "unmuted",
        "kick" => "kicked",
        "ban" => "banned",
        "unban" => "unbanned",
        "pardon" => "let back",
        "warn" => "warned",
        _ => "acted on",
    }
}

impl Bot {
    /// One line of what happened on a server, for its feed channel, if it has one that shows this.
    pub(crate) fn feed_line(&mut self, cx: &Cx<'_>, server: i64, kind: &str, line: &str) {
        if self.settings.mode() != "bot" {
            return;
        }
        let shown = self.settings.get(&format!("server_feeds.{kind}")).as_bool().unwrap_or(true);
        if !shown {
            return;
        }
        for (s, channel, shows) in feeds(cx.db) {
            if s != server || !(shows.iter().any(|w| w == "all" || w == kind)) {
                continue;
            }
            let id = self.channel_id(&channel);
            if id.is_empty() {
                continue;
            }
            let waiting = self.feed_lines.entry(id).or_insert_with(|| Waiting { lines: Vec::new(), since: cx.clock.mono, dropped: 0 });
            if waiting.lines.is_empty() {
                waiting.since = cx.clock.mono;
            }
            waiting.lines.push(crate::clean::cut(line, 400));
            if waiting.lines.len() > MOST_WAITING {
                waiting.lines.remove(0);
                waiting.dropped += 1;
            }
        }
    }

    /// The lines that have waited long enough, posted together; each channel's notice posted once.
    pub(crate) fn flush_feeds(&mut self, cx: &Cx<'_>) {
        if self.phase != crate::bot::Phase::Online {
            return;
        }
        let every = Duration::from_secs_f64(self.settings.number("server_feeds.merge_seconds").max(1.0));
        let channels: Vec<String> = self.feed_lines.keys().cloned().collect();
        for channel in channels {
            let key = format!("feed:{channel}");
            if self.outbox.has_key(&key) || self.blocked.contains_key(&format!("channel:{channel}")) {
                continue; // the last one's still waiting: these go with the next
            }
            let Some(waiting) = self.feed_lines.get(&channel) else { continue };
            if waiting.lines.is_empty() || cx.clock.mono.duration_since(waiting.since) < every {
                continue;
            }
            let Some(mut waiting) = self.feed_lines.remove(&channel) else { continue };
            let mut text = String::new();
            if waiting.dropped > 0 {
                text.push_str(&format!("*({} lines not shown: the server was busy)*\n", waiting.dropped));
            }
            let mut rest = Vec::new();
            for line in waiting.lines.drain(..) {
                if text.len() + line.len() + 1 > ROOM {
                    rest.push(line);
                    continue;
                }
                if !rest.is_empty() {
                    rest.push(line);
                    continue;
                }
                text.push_str(&line);
                text.push('\n');
            }
            if !rest.is_empty() {
                self.feed_lines.insert(channel.clone(), Waiting { lines: rest, since: cx.clock.mono - every, dropped: 0 });
            }
            // Silent, and no previews: a link a player types in game chat isn't shown as a picture under the bot's name
            // (SUPPRESS_EMBEDS, 4; decided 22 December 2026)
            let body = json!({"content": text.trim_end(), "allowed_mentions": {"parse": []}, "flags": crate::model::SILENT | crate::model::NO_PREVIEWS});
            let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
            self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{channel}"), "a server's feed", Then::Nothing).keyed(key).tagged(format!("channel:{channel}")));
        }
        // Each feed channel says once what it's for: typing there does nothing
        for (server, channel, _) in feeds(cx.db) {
            let id = self.channel_id(&channel);
            if id.is_empty() || self.blocked.contains_key(&format!("channel:{id}")) {
                continue;
            }
            let key = format!("feednotice:{id}");
            if store::post(cx.db, &key).ok().flatten().is_some() || self.outbox.has_key(&key) {
                continue;
            }
            let name = self.server_name(cx, server);
            let text = say(&self.settings, "feed.notice", &[("server", &crate::clean::clean(&name))]);
            let body = json!({"content": text, "allowed_mentions": {"parse": []}});
            let call = Call::new(Method::Post, format!("channels/{id}/messages"), Some(body));
            self.put(cx, Queued::new(call, Priority::Status, format!("channel:{id}"), "a feed channel's notice", Then::Kept { key: key.clone(), channel: id.clone(), pin: true }).keyed(key).tagged(format!("channel:{id}")));
        }
    }
}
