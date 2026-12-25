//! The servers at a glance, the bot's status line, what's kept posted, tidying, and the bot's own check and test
//! (the Python version's `status.py`, `kept.py`, `tidy.py` and `features.check`).
//!
//! - **The status board**: a card a server (or one for all) in `status`, edited in place, with a Join button for a
//!   public server; never more often than `status.board.update_seconds` (60 at least), and only when what it says has
//!   changed (or every 10 minutes, so its "updated" stays true). A team game's **Score** (decided 4
//!   December 2026) goes with each edit the card makes anyway, and never makes one of its own: a score changes all
//!   game, and the outbox (X7) and Discord's cap on an old message's edits are left as they were. Its messages are kept in `discord_posts`, so a
//!   restart edits the same cards. Its cards stay in order: a server added or taken away, the board moved, a card
//!   deleted by hand or one Discord won't edit any more (at most hourly) deletes the bot's own cards and posts the
//!   list again; nothing to show never wipes it. `layout = "one"` (or `all_servers` below the cards) is every server
//!   in one card, a line each.
//! - **The presence line**: the lines of `status.presence.lines` in turn, through the gateway, never under 30
//!   seconds apart; a line that comes out with nothing to say is skipped; its dot says the servers' health.
//! - **Tidying**: what's only useful for a while goes when that's over (`remove_after`, news that's over). Several
//!   in a channel as one bulk delete where the bot may (only messages under 13 days 20 hours old), one at a time where
//!   it may not; refused here never stops a channel being posted to; a message already gone is the job done.

use std::time::Duration;

use serde_json::{Value, json};

use crate::bot::{Bot, Cx, Level, Then};
use crate::clean::clean;
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::store;

/// `" (unverified)"` after a server's game when the reader that tells it is unverified (D31), as the window marks it;
/// nothing otherwise.
pub(crate) fn unverified_game(server: &crate::bot::ServerNow) -> &'static str {
    if server.game_unverified { " (unverified)" } else { "" }
}

/// The game's own join page.
pub const JOIN_PAGE: &str = "https://projectreclaimer.dev/join?server=";
/// A board with nothing new is edited this often, so its "updated" stays true.
const UNCHANGED_EVERY: Duration = Duration::from_secs(600);
/// A kept post someone deleted is posted again at most this often.
const REPOST_EVERY: i64 = 3600;
/// Which cards the board has, in order, and where.
const BOARD_LIST: &str = "board:list";
/// Discord refuses a bulk delete with anything older than 14 days in it: this leaves room for clocks.
const BULK_LIMIT: i64 = 13 * 86_400 + 20 * 3600;
/// Messages tidied in one sweep.
const MOST_AT_ONCE: usize = 200;

impl Bot {
    fn board_values(&self) -> Vec<(&'static str, String)> {
        let up = self.servers.values().filter(|s| s.up).count();
        let players: usize = self.servers.values().map(|s| s.players.len()).sum();
        vec![("servers_up", up.to_string()), ("servers", self.servers.len().to_string()), ("players_total", players.to_string())]
    }

    /// How a server is, for the board: its word, its colour's name in `status.board.colours`, and its dot.
    fn how(server: &crate::bot::ServerNow) -> (&'static str, &'static str, &'static str) {
        let full = server.max > 0 && server.players.len() as u32 >= server.max;
        if server.up {
            if full { ("Full", "busy", "🟡") } else { ("Online", "up", "🟢") }
        } else if server.stopped_on_purpose {
            ("Stopped", "down", "⚫")
        } else if server.state.contains("restart") || server.state.contains("start") {
            ("Restarting", "restarting", "⚪")
        } else {
            ("Offline", "down", "🔴")
        }
    }

    /// Every server in one card, a line each (`layout = "one"`, or `all_servers` below the cards): however many there
    /// are, never Discord's ten embeds a message.
    pub(crate) fn summary(&self, servers: &[crate::bot::ServerNow]) -> Value {
        let lines: Vec<String> = servers
            .iter()
            .map(|s| {
                let (_, _, emoji) = Bot::how(s);
                let mut line = format!("{emoji} **{}**", clean(&s.name));
                if s.up {
                    if s.connected {
                        line.push_str(&format!(" {}/{}", s.players.len(), s.max));
                    }
                    let game: Vec<String> = [&s.map, &s.mode].iter().filter(|p| !p.is_empty()).map(|p| clean(p)).collect();
                    if !game.is_empty() {
                        line.push_str(&format!(" {}{}", game.join(" · "), unverified_game(s)));
                    }
                }
                if !s.unverified.is_empty() {
                    line.push_str(&format!(" · {}", clean(&s.unverified)));
                }
                line
            })
            .collect();
        let description = if lines.is_empty() { "No servers yet.".to_owned() } else { crate::clean::cut(&lines.join("\n"), 3900) };
        let colour = self.settings.table("status.board.colours").get("up").and_then(Value::as_str).unwrap_or("green").to_owned();
        json!({"title": "Servers", "description": description, "color": self.settings.colour(&colour)})
    }

    /// One server's card.
    fn server_card(&self, server: &crate::bot::ServerNow) -> (Value, Vec<Value>) {
        let colours = self.settings.table("status.board.colours");
        let (state, colour, emoji) = Bot::how(server);
        let colour = colours.get(colour).and_then(Value::as_str).unwrap_or("grey");
        let show = self.settings.list("status.board.show");
        let mut fields = Vec::new();
        let mut field = |name: &str, value: String| {
            if !value.is_empty() {
                fields.push(json!({"name": name, "value": crate::clean::cut(&value, 1000), "inline": true}));
            }
        };
        if show.iter().any(|s| s == "state") {
            field("State", format!("{emoji} {state}"));
        }
        // The game marked once, after the last of its parts shown, as the window marks it
        let (map, mode) = (show.iter().any(|s| s == "map"), show.iter().any(|s| s == "mode"));
        if map {
            field("Map", format!("{}{}", clean(&server.map), if mode { "" } else { unverified_game(server) }));
        }
        if mode {
            field("Mode", format!("{}{}", clean(&server.mode), unverified_game(server)));
        }
        if show.iter().any(|s| s == "players") {
            field("Players", if server.connected { format!("{}/{}", server.players.len(), server.max) } else { "?".to_owned() });
        }
        if show.iter().any(|s| s == "score") {
            field("Score", clean(&server.scores));
        }
        if show.iter().any(|s| s == "next") {
            field("Next", clean(&server.next));
        }
        if show.iter().any(|s| s == "uptime") {
            field("Up for", clean(&server.uptime));
        }
        if show.iter().any(|s| s == "playlist") {
            field("Playlist", clean(&server.playlist));
        }
        let mut description = String::new();
        if self.settings.text("status.board.player_list") == "names" && !server.players.is_empty() {
            let names: Vec<String> = server.players.iter().map(|p| clean(&vergil::tag::shown_name(&p.name))).collect();
            description = crate::clean::cut(&names.join(", "), 900);
        }
        if !server.unverified.is_empty() {
            // Its readers that are unverified (D31), in the window's words
            let line = clean(&server.unverified);
            description = if description.is_empty() { line } else { format!("{description}\n{line}") };
        }
        let mut embed = json!({"title": crate::clean::cut(&server.name, 240), "color": self.settings.colour(colour), "fields": fields});
        if !description.is_empty() {
            embed["description"] = json!(description);
        }
        if let Some(author) = crate::card::author(&self.settings, lore::Part::Superintendent, if server.up { lore::Face::Happy } else { lore::Face::Sad }) {
            embed["author"] = author;
        }
        let mut components = Vec::new();
        let address = self.settings.table("status.board.join_address").get(&server.name).and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| server.address.clone());
        if self.settings.get("status.board.join_button").as_bool().unwrap_or(true) && server.up && !address.is_empty() {
            components.push(json!({"type": 1, "components": [{"type": 2, "style": 5, "label": "Join", "url": format!("{JOIN_PAGE}{address}")}]}));
        }
        (embed, components)
    }

    /// The board, when it's due: each card edited in place (keyed, so only the newest waits), or posted.
    pub(crate) fn board(&mut self, cx: &Cx<'_>) {
        if !self.settings.on("status.board.enabled") {
            return;
        }
        let every = Duration::from_secs_f64(self.settings.number("status.board.update_seconds").max(60.0));
        if self.boarded.is_some_and(|at| cx.clock.mono.duration_since(at) < every) {
            return;
        }
        self.boarded = Some(cx.clock.mono);
        let channel = self.channel_id(&self.settings.text("status.board.channel"));
        if channel.is_empty() || self.blocked.contains_key(&format!("channel:{channel}")) {
            return;
        }
        let wanted = self.settings.get("status.board.servers").clone();
        let listed: Option<Vec<&str>> = match &wanted {
            Value::Array(names) if !names.iter().any(|n| n.as_str() == Some("*")) => Some(names.iter().filter_map(Value::as_str).collect()),
            _ => None,
        };
        let mut servers: Vec<crate::bot::ServerNow> = self.servers.values().filter(|s| listed.as_ref().is_none_or(|names| names.contains(&s.name.as_str()))).cloned().collect();
        if let Some(names) = &listed {
            // In the order the host lists them
            servers.sort_by_key(|s| names.iter().position(|n| *n == s.name).unwrap_or(usize::MAX));
        }
        let updated = format!("updated <t:{}:R>", cx.clock.wall);
        // Each card with what it says but its score: a score alone changed is never a reason to edit (decided 4 December 2026)
        let mut cards: Vec<(String, Value, Vec<Value>, String)> = Vec::new();
        if self.settings.text("status.board.layout") != "one" {
            for s in &servers {
                let (embed, components) = self.server_card(s);
                let unscored = crate::bot::ServerNow { scores: String::new(), ..s.clone() };
                let said = json!([self.server_card(&unscored).0]).to_string();
                cards.push((format!("board:{}", s.id), json!({"embeds": [embed], "content": updated}), components, said));
            }
        }
        if self.settings.text("status.board.layout") == "one" || self.settings.on("status.board.all_servers") {
            let embeds = json!([self.summary(&servers)]);
            let said = embeds.to_string();
            cards.push(("board:all".to_owned(), json!({"embeds": embeds, "content": updated}), Vec::new(), said));
        }
        let keys: Vec<String> = cards.iter().map(|(key, _, _, _)| key.clone()).collect();
        if keys.is_empty() {
            return; // nothing to show yet: never a reason to wipe what's there
        }
        self.keep_in_order(cx, &keys, &channel);
        for (key, mut body, components, said) in cards {
            body["components"] = json!(components);
            body["allowed_mentions"] = json!({"parse": []});
            let kept = store::post(cx.db, &key).ok().flatten();
            match kept {
                Some((Some(message), Some(place), at)) if place == channel && !message.is_empty() => {
                    let same = store::post(cx.db, &format!("{key}:said")).ok().flatten().and_then(|(_, v, _)| v) == Some(said.clone());
                    if same && cx.clock.wall - at < UNCHANGED_EVERY.as_secs() as i64 {
                        continue;
                    }
                    let call = Call::new(Method::Patch, format!("channels/{channel}/messages/{message}"), Some(body));
                    self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), "the status board", Then::KeptEdit { key: key.clone() }).keyed(key.clone()).tagged(format!("channel:{channel}")));
                    let _ = store::set_post(cx.db, &key, Some(&message), Some(&channel), cx.clock.wall);
                }
                Some((_, _, at)) if cx.clock.wall - at < REPOST_EVERY && self.outbox.has_key(&key) => {}
                _ => {
                    let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
                    self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), "the status board", Then::Kept { key: key.clone(), channel: channel.clone(), pin: false }).keyed(key.clone()).tagged(format!("channel:{channel}")));
                }
            }
            let _ = store::set_post(cx.db, &format!("{key}:said"), None, Some(&said), cx.clock.wall);
        }
    }

    /// Discord can't reorder messages, so a server added, taken away or renamed, the board moved, or a card someone
    /// deleted means deleting the bot's own cards and posting the list again, in order. Which cards there are, and
    /// where, is kept as `board:list`; a card asks for the whole list again by spoiling it. Cards from before the list
    /// was kept are taken as they are when they're the right ones.
    fn keep_in_order(&mut self, cx: &Cx<'_>, keys: &[String], channel: &str) {
        let wanted = json!({"keys": keys, "where": channel}).to_string();
        let listed = store::post(cx.db, BOARD_LIST).ok().flatten().and_then(|(_, value, _)| value);
        if listed.as_deref() == Some(wanted.as_str()) {
            return;
        }
        let kept = store::posts_like(cx.db, "board:").unwrap_or_default();
        let cards: Vec<&String> = kept.iter().map(|(key, _)| key).filter(|key| *key != BOARD_LIST && !key.ends_with(":said")).collect();
        if listed.is_none() && cards.iter().all(|key| keys.contains(key)) && (cards.is_empty() || cards.len() == keys.len()) {
            // Cards from before the list was kept, and the right ones: as they are
            let _ = store::set_post(cx.db, BOARD_LIST, None, Some(&wanted), cx.clock.wall);
            return;
        }
        let old_where = listed.as_deref().and_then(|l| serde_json::from_str::<Value>(l).ok()).and_then(|l| l["where"].as_str().map(str::to_owned)).unwrap_or_else(|| channel.to_owned());
        for (key, (message, place, _)) in kept {
            if key == BOARD_LIST {
                continue;
            }
            if let Some(message) = message.filter(|m| !m.is_empty()) {
                // A card's row keeps its channel; one in another form (the Python version's) was where the list was
                let place = place.filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).unwrap_or_else(|| old_where.clone());
                self.delete(cx, &place, &message, "an old status card");
            }
            let _ = store::forget_post(cx.db, &key);
        }
        let _ = store::set_post(cx.db, BOARD_LIST, None, Some(&wanted), cx.clock.wall);
    }

    /// A board card Discord wouldn't edit: gone (deleted by hand), or edited too often (30046, Discord's hidden cap
    /// on an older message's edits). The whole list is posted again at the next look, in order; for the cap, at most
    /// once an hour a card.
    pub(crate) fn board_edit_failed(&mut self, cx: &Cx<'_>, key: &str, too_many: bool) {
        if too_many {
            let reposted = format!("reposted:{key}");
            if store::post(cx.db, &reposted).ok().flatten().is_some_and(|(_, _, at)| cx.clock.wall - at < REPOST_EVERY) {
                return;
            }
            let _ = store::set_post(cx.db, &reposted, None, None, cx.clock.wall);
        }
        let _ = store::set_post(cx.db, BOARD_LIST, None, Some("rebuild"), cx.clock.wall); // never the list wanted
        self.boarded = None;
    }

    /// The presence line, in turn, when it's due.
    pub(crate) fn presence(&mut self, cx: &Cx<'_>) {
        if !self.settings.on("status.presence.enabled") {
            return;
        }
        let every = Duration::from_secs_f64(self.settings.number("status.presence.rotate_seconds").max(30.0));
        if self.presence_at.is_some_and(|at| cx.clock.mono.duration_since(at) < every) {
            return;
        }
        self.presence_at = Some(cx.clock.mono);
        let lines = self.settings.list("status.presence.lines");
        if lines.is_empty() {
            return;
        }
        let first = self.servers.values().find(|s| s.up && !s.players.is_empty()).or_else(|| self.servers.values().next());
        let mut values = self.board_values();
        if let Some(s) = first {
            values.push(("server", s.name.clone()));
            values.push(("map", s.map.clone()));
            values.push(("mode", s.mode.clone()));
            values.push(("players", s.players.len().to_string()));
            values.push(("max", s.max.to_string()));
        }
        let mut text = String::new();
        for _ in 0..lines.len() {
            let line = &lines[self.presence_line % lines.len()];
            self.presence_line += 1;
            let names: Vec<&str> = line.split('{').skip(1).filter_map(|p| p.split('}').next()).collect();
            if names.iter().all(|n| values.iter().any(|(k, v)| k == n && !v.is_empty())) {
                let pairs: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
                text = crate::texts::fill(line, &pairs);
                break;
            }
        }
        if text.is_empty() {
            return;
        }
        let kind = match self.settings.text("status.presence.activity").as_str() {
            "playing" => 0,
            "listening" => 2,
            "competing" => 5,
            "custom" => 4,
            _ => 3,
        };
        let status = if self.settings.text("status.presence.dot") == "online" {
            "online"
        } else {
            let down = self.servers.values().filter(|s| !s.up && !s.stopped_on_purpose).count();
            if down == 0 { "online" } else if down < self.servers.len() { "idle" } else { "dnd" }
        };
        let activity = if kind == 4 { json!({"name": "Custom Status", "type": 4, "state": crate::clean::cut(&text, 128)}) } else { json!({"name": crate::clean::cut(&text, 128), "type": kind}) };
        self.out.push(crate::bot::Effect::Presence(json!({"since": null, "activities": [activity], "status": status, "afk": false})));
    }

    /// What's kept posted (the Contact the staff button), put back if someone deleted it, once an hour at most.
    pub(crate) fn keep_posts(&mut self, cx: &Cx<'_>) {
        if !self.settings.on("contact.enabled") {
            return;
        }
        let channel = self.channel_id(&self.settings.text("contact.channel"));
        if channel.is_empty() || self.blocked.contains_key(&format!("channel:{channel}")) {
            return;
        }
        // No button that opens a thread nobody hears of: its card has to have somewhere to go
        let line = self.settings.kind("contact-opened");
        if !line.post || self.channel_id(if line.channel.is_empty() { "reports" } else { &line.channel }).is_empty() {
            return;
        }
        let key = "kept:contact";
        match store::post(cx.db, key).ok().flatten() {
            Some((Some(message), Some(place), at)) if place == channel && !message.is_empty() => {
                // Still there? Read back once an hour (no MESSAGE_DELETE comes without the messages intent): deleted
                // by hand, Discord's 404 forgets it (Then::KeptEdit) and it's posted again at the next look (audit
                // 2026-12-07, C11)
                if cx.clock.wall - at >= REPOST_EVERY && !self.outbox.has_key(key) {
                    let _ = store::set_post(cx.db, key, Some(&message), Some(&place), cx.clock.wall);
                    let call = Call::get(format!("channels/{place}/messages/{message}"));
                    self.put(cx, Queued::new(call, Priority::Status, format!("channel:{place}"), "looking for the Contact the staff button", Then::KeptEdit { key: key.to_owned() }).keyed(key));
                }
                return;
            }
            Some((_, _, at)) if cx.clock.wall - at < REPOST_EVERY => return,
            _ => {}
        }
        if self.outbox.has_key(key) {
            return;
        }
        let _ = store::set_post(cx.db, key, None, Some(&channel), cx.clock.wall);
        let text = crate::texts::say(&self.settings, "contact.card", &[]);
        let label = crate::texts::say(&self.settings, "contact.button", &[]);
        let mut embed = json!({"title": crate::texts::say(&self.settings, "contact.title", &[]), "description": text, "color": self.settings.colour("sky")});
        if let Some(author) = crate::card::author(&self.settings, lore::Part::Vergil, lore::Face::Neutral) {
            embed["author"] = author;
        }
        let body = json!({"embeds": [embed], "components": [{"type": 1, "components": [{"type": 2, "style": 1, "label": crate::clean::cut(&label, 80), "custom_id": "huragok:contact:open"}]}]});
        let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), "the Contact the staff button", Then::Kept { key: key.to_owned(), channel: channel.clone(), pin: false }).keyed(key).tagged(format!("channel:{channel}")));
    }

    /// What's due to go: several in a channel as one bulk delete where the bot may, one at a time where it may not.
    pub(crate) fn tidy(&mut self, cx: &Cx<'_>) {
        let due = store::tidy_due(cx.db, cx.clock.wall, MOST_AT_ONCE).unwrap_or_default();
        let mut by_channel: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
        for (channel, message, _) in due {
            by_channel.entry(channel).or_default().push(message);
        }
        for (channel, messages) in by_channel {
            if self.blocked.contains_key(&format!("tidy:{channel}")) {
                continue;
            }
            let may = self.facts.find_channel(&channel).is_some_and(|c| self.facts.has(crate::facts::bits::MANAGE_MESSAGES, Some(c)));
            let (bulk, alone): (Vec<String>, Vec<String>) = messages.into_iter().partition(|m| may && crate::model::made_at(m).is_some_and(|at| cx.clock.wall - at < BULK_LIMIT));
            let (bulk, alone) = if bulk.len() == 1 { (Vec::new(), [alone, bulk].concat()) } else { (bulk, alone) };
            for chunk in bulk.chunks(100) {
                let call = Call::new(Method::Post, format!("channels/{channel}/messages/bulk-delete"), Some(json!({"messages": chunk}))).because("Huragok: its time was up");
                let gone = chunk.to_vec();
                self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{channel}"), "tidying a channel", Then::Nothing).tagged(format!("tidy:{channel}")));
                for message in gone {
                    let _ = store::tidied(cx.db, &channel, &message);
                }
            }
            for message in alone.into_iter().take(20) {
                let call = Call::new(Method::Delete, format!("channels/{channel}/messages/{message}"), None);
                self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{channel}"), "tidying a channel", Then::Deleted { channel: channel.clone(), message: message.clone() }).tagged(format!("tidy:{channel}")));
            }
        }
        self.contact_sweep(cx);
    }

    /// The permissions the features turned on need, exactly: what `/huragok check` checks the bot's role for and the
    /// invite link asks for (D22: Manage Channels only while renames are on).
    pub(crate) fn wanted_permissions(&self) -> u64 {
        use crate::facts::bits;
        let mut wanted = bits::VIEW | bits::SEND | bits::EMBED | bits::HISTORY;
        if self.settings.on("roles.sync") {
            wanted |= bits::MANAGE_ROLES;
        }
        if self.settings.on("contact.enabled") {
            wanted |= bits::CREATE_PRIVATE_THREADS | bits::SEND_IN_THREADS | bits::MANAGE_THREADS;
        }
        if self.settings.get("tickets.threads").as_bool().unwrap_or(true) {
            wanted |= bits::CREATE_THREADS;
        }
        // Cards that are threads of their own: a thread under each, locked when it's done (Manage Threads)
        let threads = self.settings.text("tickets.when_closed") == "thread" || self.settings.kinds().values().any(|k| k.closes_to.as_deref().map(str::trim) == Some("thread"));
        if threads {
            wanted |= bits::CREATE_THREADS | bits::MANAGE_THREADS;
        }
        // What's on asks for more: files on posts (D21), renames, pins for a feed's notice, tidying
        wanted |= bits::ATTACH | bits::PIN | bits::MANAGE_MESSAGES;
        if self.settings.on("status.channel_names.enabled") || self.settings.on("status.topics.enabled") || self.settings.on("status.voice_status.enabled") {
            wanted |= bits::MANAGE_CHANNELS;
        }
        wanted
    }

    /// The link that invites this bot to a Discord asking for exactly what the features turned on need (D27): shown as
    /// soon as the token is set, before the bot has ever signed in. Its application is Discord's word once it has;
    /// before that, the token's own (a bot token's first part is its bot user's ID, which is its application's).
    /// `None` without a token.
    pub fn invite(&self) -> Option<String> {
        let application = if self.facts.application.is_empty() { self.token.as_ref().and_then(|token| application_of(token.expose()))? } else { self.facts.application.clone() };
        Some(format!(
            "https://discord.com/oauth2/authorize?client_id={application}&scope=bot+applications.commands&permissions={}",
            self.wanted_permissions()
        ))
    }

    /// `/huragok check`: what's on, and what each thing still needs, worked out fresh from what Discord's said. What
    /// to fix comes first, then what's fine, and the whole of it fits one message: what doesn't is counted.
    pub(crate) fn check(&self, cx: &Cx<'_>) -> String {
        use crate::facts::bits;
        let mut head = vec![format!("**Huragok's bot**: {}", self.phase.words())];
        if let Some(guild) = &self.facts.guild {
            head.push(format!("In **{}** as {}", clean(&guild.name), clean(&self.facts.user.as_ref().map(|u| u.username.clone()).unwrap_or_default())));
        }
        let mut bad: Vec<String> = Vec::new();
        let mut good: Vec<String> = Vec::new();
        let known = self.facts.guild.is_some();
        let channel_name = |c: &crate::model::Channel| format!("#{}", clean(c.name.as_deref().unwrap_or("")));
        if self.facts.flags.is_some_and(|f| f & crate::facts::MEMBERS == 0) && self.settings.on("roles.sync") {
            bad.push("⏳ Rank roles need **Server Members Intent**: the developer portal's Bot page, Privileged Gateway Intents".to_owned());
        }
        if self.facts.flags.is_some_and(|f| f & crate::facts::MESSAGE_CONTENT == 0) && crate::bot::transcripts_wanted(&self.settings) {
            bad.push(
                "⏳ Contact's transcripts need **Message Content Intent**: the developer portal's Bot page, Privileged Gateway Intents (or switch contact.transcript off); until then a closed thread keeps none".to_owned(),
            );
        }
        if self.facts.bot_public {
            bad.push("⚠ **Public Bot** is on: anyone can invite this bot to their own Discord. Switch it off on the developer portal's Bot page".to_owned());
        }
        let wanted = self.wanted_permissions();
        // Who runs it, and who's staff: nothing works for anyone until they are
        let faculty = self.settings.list("ranks.faculty");
        if faculty.is_empty() {
            bad.push("⏳ No faculty yet: make a claim code in Huragok (the Discord page, or `huragok discord claim`) and type /huragok claim here".to_owned());
        }
        for person in faculty.iter().filter(|f| !f.bytes().all(|b| b.is_ascii_digit())) {
            bad.push(format!("⏳ Faculty: '{}' isn't a Discord user ID. Faculty are people, by their ID (Developer Mode, then Copy User ID), never a role", clean(person)));
        }
        let ranks = ["ranks.admin", "ranks.moderator", "ranks.probationary_moderator", "ranks.member"];
        if ranks.iter().all(|key| self.settings.list(key).is_empty()) {
            bad.push("⏳ No ranks: give Huragok's ranks to this Discord's roles in /huragok setup, Ranks".to_owned());
        }
        // Each rank's roles are there, and staff can see the tickets their commands make (members aren't told to see them)
        let tickets = self.facts.find_channel(&self.settings.channel_ref("staff"));
        let staff_roles: Vec<String> = ranks[..3].iter().flat_map(|key| self.settings.list(key)).filter_map(|r| self.facts.find_role(&r).map(|role| role.id.clone())).collect();
        if known {
            for key in ranks {
                let rank = key.trim_start_matches("ranks.");
                for reference in self.settings.list(key) {
                    let Some(role) = self.facts.find_role(&reference) else {
                        bad.push(format!("⏳ Rank {rank}: there's no role '{}'", clean(&reference)));
                        continue;
                    };
                    let name = format!("@{}", clean(&role.name));
                    match tickets {
                        Some(channel) if key != "ranks.member" && !self.facts.role_can(&role.id, bits::VIEW, channel) => bad.push(format!(
                            "⏳ Rank {rank}: {name} can't see {}, so they won't see /mute's, /kick's or a report's tickets there: let the role view it",
                            channel_name(channel)
                        )),
                        _ => good.push(format!("✅ Rank {rank}: {name}")),
                    }
                }
            }
        }
        let invite = self.invite().map(|link| format!("Invite, with what's on: <{link}>"));
        let lacks = self.facts.lacks(wanted, None);
        if !lacks.is_empty() && known {
            bad.push(format!("⏳ The bot's role lacks: {}. Tick them on its role (not by removing the bot: that deletes its commands)", lacks.join(", ")));
        }
        // Contact's threads are theirs to write in: everyone needs Send Messages in Threads where the button is
        if self.settings.on("contact.enabled")
            && let Some(channel) = self.facts.find_channel(&self.settings.text("contact.channel"))
            && !self.facts.everyone_can(crate::facts::bits::SEND_IN_THREADS, channel)
        {
            bad.push(format!("⚠ Contact staff: people can't write back in their threads: let @everyone Send Messages in Threads in #{}", clean(channel.name.as_deref().unwrap_or(""))));
        }
        if known && self.facts.bot_is_administrator() {
            bad.push("⚠ The bot's role has **Administrator**: far more than it needs, as it can then do anything anywhere. Take it off; the invite says what it does need".to_owned());
        }
        // Where staff read: private, the bot can post there, and nobody else reads it
        for (name, _) in crate::settings::SHAPES {
            let reference = self.settings.channel_ref(name);
            if reference.is_empty() {
                continue;
            }
            match self.facts.find_channel(&reference) {
                None => bad.push(format!("⏳ {name}: there's no channel '{}'", clean(&reference))),
                Some(channel) => {
                    let shown = channel_name(channel);
                    let feeds = self.feeds_posting_to(name);
                    let allowed = self.settings.on("feeds.public") || (!feeds.is_empty() && feeds.iter().all(|f| self.settings.feed(f).get("public").and_then(Value::as_bool).unwrap_or(false)));
                    if self.facts.everyone_reads(channel) && !allowed {
                        bad.push(format!("⏳ {name}: {shown} can be read by everyone (@everyone can view it), so staff cards don't go there: make it private, or allow it (feeds.public, or a feed's own public)"));
                    } else if !self.facts.has(bits::SEND | bits::EMBED, Some(channel)) {
                        bad.push(format!("⏳ {name}: the bot can't post in {shown}"));
                    } else {
                        let others: Vec<String> = self
                            .facts
                            .roles
                            .values()
                            .filter(|r| !r.managed && Some(r.id.as_str()) != self.facts.guild.as_ref().map(|g| g.id.as_str()) && !staff_roles.contains(&r.id))
                            .filter(|r| !self.facts.everyone_reads(channel) && self.facts.role_can(&r.id, bits::VIEW, channel))
                            .map(|r| format!("@{}", clean(&r.name)))
                            .collect();
                        if others.is_empty() {
                            good.push(format!("✅ {name}: {shown}"));
                        } else {
                            bad.push(format!("⚠ {name}: {shown} is for staff, and {} can read it too", others.join(", ")));
                        }
                    }
                }
            }
        }
        // Channels for reading: the bot alone posts there
        for name in ["status", "info", "games", "stats"] {
            let reference = self.settings.channel_ref(name);
            if reference.is_empty() {
                continue;
            }
            match self.facts.find_channel(&reference) {
                None => bad.push(format!("⏳ {name}: there's no channel '{}'", clean(&reference))),
                Some(channel) if !self.facts.has(bits::VIEW | bits::SEND | bits::EMBED, Some(channel)) => bad.push(format!("⏳ {name}: the bot can't post in {}", channel_name(channel))),
                Some(channel) if self.facts.everyone_can(bits::SEND, channel) => bad.push(format!(
                    "⚠ {name}: anyone can type in {}, a channel for reading: deny @everyone Send Messages there (the bot keeps its own)",
                    channel_name(channel)
                )),
                Some(channel) => good.push(format!("✅ {name}: {}", channel_name(channel))),
            }
        }
        // Each feed that's on: somewhere to go, and something it may post
        let feed_names: Vec<String> = self.settings.table("feed").keys().cloned().collect();
        for feed in feed_names.iter().filter(|f| self.settings.feed_on(f)) {
            let lines: Vec<(&String, &crate::settings::Kind)> = self.settings.kinds().iter().filter(|(k, _)| k.split('-').next() == Some(feed.as_str())).collect();
            if !lines.is_empty() && lines.iter().all(|(_, line)| !line.post) {
                bad.push(format!("⏳ The {feed} feed is on, but its messages are switched off: switch one on in /huragok setup, Messages"));
                continue;
            }
            let mut places: Vec<&str> = lines.iter().filter(|(_, line)| line.post).map(|(_, line)| line.channel.as_str()).collect();
            places.sort_unstable();
            places.dedup();
            for place in places {
                if self.settings.table("channels").contains_key(place) && self.settings.channel_ref(place).is_empty() {
                    bad.push(format!("⏳ The {feed} feed needs a channel: pick {place} in /huragok setup, Channels"));
                }
            }
        }
        // Contact: the button somewhere, and somewhere to tell staff
        if self.settings.on("contact.enabled") {
            let told = self.settings.channel_ref(&self.settings.kind("contact-opened").channel);
            if told.is_empty() {
                bad.push("⏳ Contact staff: there's nowhere to tell staff of a thread: pick reports (or staff) in /huragok setup, Channels".to_owned());
            } else if let Some(channel) = self.facts.find_channel(&told)
                && self.facts.everyone_reads(channel)
            {
                bad.push(format!("⏳ Contact staff: {} can be read by @everyone, so its cards can't go there", channel_name(channel)));
            }
            let button = self.settings.channel_ref(&self.settings.text("contact.channel"));
            if button.is_empty() {
                bad.push("⏳ Contact staff: its button needs a channel: pick one in /huragok setup, Contact staff".to_owned());
            }
        }
        // Everyone is never pinged (decided 22 December 2026), and a ping for a role that's gone pings nobody
        for (kind, line) in self.settings.kinds() {
            if line.ping.iter().any(|p| self.pings_everyone(p)) {
                bad.push(format!("⚠ Message {kind}: it pings everyone. {}: /huragok setup, Messages", Self::NEVER_EVERYONE));
            }
        }
        if known {
            for (kind, line) in self.settings.kinds() {
                if line.ping.iter().any(|p| !self.pings_everyone(p) && self.facts.find_role(p).is_none()) {
                    bad.push(format!("⏳ Message {kind}: it pings a role that isn't there ({}): pick who it pings in /huragok setup, Messages", clean(&line.ping.join(", "))));
                }
            }
        }
        for (server, channel, _) in crate::serverfeed::feeds(cx.db) {
            let name = self.server_name(cx, server);
            match self.facts.find_channel(&channel) {
                None => bad.push(format!("⏳ {}'s feed: there's no channel '{}'", clean(&name), clean(&channel))),
                Some(c) if self.facts.everyone_can(bits::SEND, c) => good.push(format!("✅ {}'s feed: {} (anyone can type there: it does nothing, and the channel says so)", clean(&name), channel_name(c))),
                Some(c) => good.push(format!("✅ {}'s feed: {}", clean(&name), channel_name(c))),
            }
        }
        for (key, why) in &self.blocked {
            bad.push(format!("⏳ Refused: {key} ({}). Tried again once Discord says something's changed", clean(why)));
        }
        for problem in &self.settings.problems {
            bad.push(format!("⚠ {}", clean(problem)));
        }
        head.push(if bad.is_empty() { "**Everything checks out**".to_owned() } else { format!("**{} {} to fix**", bad.len(), if bad.len() == 1 { "thing" } else { "things" }) });
        let mut tail: Vec<String> = invite.into_iter().collect();
        tail.push(format!("Logins today: {} of {}", self.logins_today(cx), self.settings.limit("logins_per_day")));
        fit(head, bad.into_iter().chain(good).collect(), tail, crate::interactions::MOST_SHOWN)
    }

    /// The feeds that are on and post somewhere this `[channels]` name leads.
    fn feeds_posting_to(&self, name: &str) -> Vec<String> {
        let target = self.settings.channel_ref(name);
        let mut feeds: Vec<String> = self
            .settings
            .kinds()
            .iter()
            .filter(|(_, line)| line.post && !target.is_empty() && self.settings.channel_ref(&line.channel) == target)
            .map(|(kind, _)| kind.split('-').next().unwrap_or("").to_owned())
            .filter(|feed| self.settings.feed_on(feed))
            .collect();
        feeds.sort();
        feeds.dedup();
        feeds
    }

    /// `/huragok test`: a post from each part where staff will see them, taken down after `answers.tests_minutes`.
    pub(crate) fn test_posts(&mut self, cx: &Cx<'_>) -> String {
        let channel = self.channel_id("staff");
        if channel.is_empty() {
            return "There's no staff channel to post the tests in: set it in /huragok setup → Channels.".to_owned();
        }
        let minutes = self.settings.number("answers.tests_minutes");
        let remove = (minutes > 0.0).then_some((minutes * 60.0) as i64);
        for (part, key, face) in [
            (lore::Part::Superintendent, "test.superintendent", lore::Face::Happy),
            (lore::Part::Vergil, "test.vergil", lore::Face::Neutral),
            (lore::Part::Huragok, "test.huragok", lore::Face::Bored),
        ] {
            let mut card = crate::card::Card::new("audit-setup", crate::texts::say(&self.settings, key, &[]), crate::texts::heading(&self.settings, "welcome", "A test"), part);
            card.face = face;
            let body = json!({"embeds": [crate::card::embed(&self.settings, &card, part_colour(part))], "allowed_mentions": {"parse": []}});
            let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
            self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), "a test post", Then::Line { channel: channel.clone(), remove_after: remove }).tagged(format!("channel:{channel}")));
        }
        self.log(Level::Info, "Discord: test posts sent to the staff channel");
        "Three test posts are on their way to the staff channel: one from each part.".to_owned()
    }
}

/// A part's own colour, as a card's.
fn part_colour(part: lore::Part) -> u32 {
    match part {
        lore::Part::Huragok => 0x8E6BD8,
        lore::Part::Superintendent => 0xF5A623,
        lore::Part::Vergil => 0x5DADE2,
    }
}

/// Lines that fit one message: the heading and the end kept whole, as many lines between as fit, the rest counted.
fn fit(head: Vec<String>, lines: Vec<String>, tail: Vec<String>, most: usize) -> String {
    let size = |v: &[String]| v.iter().map(|l| l.chars().count() + 1).sum::<usize>();
    let mut room = most.saturating_sub(size(&head) + size(&tail) + 60);
    let mut kept = Vec::new();
    let mut left = 0;
    for line in lines {
        let n = line.chars().count() + 1;
        if left == 0 && n <= room {
            room -= n;
            kept.push(line);
        } else {
            left += 1;
        }
    }
    let mut all = head;
    all.extend(kept);
    if left > 0 {
        all.push(format!("…and {left} more: fix these, then check again"));
    }
    all.extend(tail);
    crate::clean::cut(&all.join("\n"), most)
}

/// The application a bot token is for: its first part is the bot user's ID in base64 (unpadded), which is its
/// application's ID. `None` when it doesn't read as one. Only the ID is ever said, never the token.
pub(crate) fn application_of(token: &str) -> Option<String> {
    let first = token.split('.').next()?;
    let mut bits: u32 = 0;
    let mut count = 0;
    let mut out = Vec::new();
    for byte in first.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    let id = String::from_utf8(out).ok()?;
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tokens_first_part_is_its_bots_id_and_nothing_else_of_it_is_read() {
        // base64 of "123456789012345678" (unpadded, as Discord writes it); the rest is made up
        assert_eq!(super::application_of("MTIzNDU2Nzg5MDEyMzQ1Njc4.fake.fake-fake_fake"), Some("123456789012345678".into()));
        assert_eq!(super::application_of("bm90IGFuIGlk.fake.fake"), None, "\"not an id\" isn't an ID");
        assert_eq!(super::application_of("$$$.fake.fake"), None);
    }
}
