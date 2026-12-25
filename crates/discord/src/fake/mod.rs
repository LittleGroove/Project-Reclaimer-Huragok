//! A fake Discord, as the fake `dedicated` is a fake server (the Python version's `testkit/fake_discord.py`): one
//! Discord with its roles, channels and members, the bot's own messages, its commands, the interactions people make,
//! and Discord's rules ([`rules`]). It answers the web API ([`Fake::handle`]) and speaks the gateway ([`serve`]), so a
//! test can drive the bot in-process (its requests answered at once, on a clock the test turns) or run the real
//! twilight client and gateway against it over this machine's network.
//!
//! A standing rule (discord-tests-find-it-first): the fake is never kinder than Discord. It refuses what Discord
//! refuses, and everything it would have refused is kept in [`Fake::refused`], which a test checks is empty unless it
//! provoked a refusal on purpose: 3 seconds to answer an interaction, answering twice, Discord's limits on cards,
//! forms and commands, the bot editing only its own messages, its permissions in each channel, a channel's rate
//! limit, the commands' registration limit, a closed DM, a bulk delete of something too old.

pub mod rules;
pub mod serve;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde_json::{Map, Value, json};

/// The Discord's ID.
pub const GUILD: &str = "1000";
/// The bot.
pub const BOT: &str = "2000";
/// Its application.
pub const APPLICATION: &str = "2001";
/// Whoever claims the bot in the tests (the Discord's owner).
pub const OWNER: &str = "3000";
/// A moderator.
pub const MOD: &str = "3001";
/// An admin.
pub const ADMIN: &str = "3002";
/// Someone with no rank.
pub const PLAYER: &str = "3003";
/// A probationary moderator.
pub const PROBATION: &str = "3004";
/// The staff channel (private).
pub const STAFF: &str = "4001";
/// A public channel.
pub const PUBLIC: &str = "4002";
/// The logs channel (private).
pub const LOGS: &str = "4003";
/// The alerts channel (private).
pub const ALERTS: &str = "4004";
/// A feed channel (private).
pub const FEED: &str = "4005";
/// The admin role.
pub const ADMIN_ROLE: &str = "5001";
/// The moderator role.
pub const MOD_ROLE: &str = "5002";
/// The probationary moderator role.
pub const PROBATION_ROLE: &str = "5003";
/// The member role.
pub const MEMBER_ROLE: &str = "5004";
/// The bot's own role.
pub const BOT_ROLE: &str = "5009";
/// The fake bot token: never a real one.
pub const TOKEN: &str = "fake.bot.token";
/// Discord's: 3 seconds to answer an interaction.
pub const ANSWER_WITHIN: f64 = 3.0;
/// A channel's messages: 5 every 5 seconds (as measured, 30 October 2026).
pub const CHANNEL_LIMIT: (usize, f64) = (5, 5.0);
/// Command registrations: 5 at once, refilling over 30 seconds (measured, 31 October 2026).
pub const REGISTRATIONS: (usize, f64) = (5, 30.0);

/// The permissions the bot's role has: everything a bot needs, not Administrator.
pub const BOT_PERMISSIONS: u64 = (1 << 4) | (1 << 10) | (1 << 11) | (1 << 13) | (1 << 14) | (1 << 15) | (1 << 16) | (1 << 28) | (1 << 34) | (1 << 35) | (1 << 36) | (1 << 38) | (1 << 51);

/// What the web API answers: status, body, headers.
pub type Answer = (u16, Value, Vec<(String, String)>);

/// A message in the fake.
#[derive(Clone, Debug, PartialEq)]
pub struct Posted {
    /// Its ID.
    pub id: String,
    /// Its channel.
    pub channel: String,
    /// Who wrote it.
    pub author: String,
    /// What it holds, as sent (and as last edited).
    pub body: Value,
    /// How many times it was edited.
    pub edits: u32,
    /// Made at (the fake's clock).
    pub at: f64,
    /// Deleted.
    pub deleted: bool,
    /// Pinned.
    pub pinned: bool,
}

/// An interaction people made, and what became of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// Its token.
    pub token: String,
    /// When it was made.
    pub at: f64,
    /// Its answer (the callback's body), once answered.
    pub answer: Option<Value>,
    /// Its answer's message, edited or deleted later.
    pub original: Option<Value>,
}

/// The fake Discord.
pub struct Fake {
    /// Its clock: seconds, turned by the test (in-process) or the wall clock (over the network).
    pub now: f64,
    /// The bot's token.
    pub token: String,
    /// The application's flags: the portal's privileged switches.
    pub flags: u64,
    /// Whether the bot is in the Discord.
    pub joined: bool,
    /// The Discord.
    pub guild: Value,
    /// Its roles.
    pub roles: Vec<Value>,
    /// Its channels.
    pub channels: Vec<Value>,
    /// Its members (not the bot), by ID: (name, roles, permissions in every channel).
    pub members: BTreeMap<String, (String, Vec<String>)>,
    /// Every message, in order.
    pub messages: Vec<Posted>,
    /// Each Discord's commands.
    pub commands: HashMap<String, Vec<Value>>,
    /// Interactions, by ID.
    pub interactions: BTreeMap<String, Made>,
    /// Follow-up messages to interactions' answers: (the interaction's token, what was sent).
    pub followups: Vec<(String, Value)>,
    /// DM channels: user -> channel.
    pub dms: HashMap<String, String>,
    /// Users who don't take DMs from the Discord.
    pub dms_closed: HashSet<String>,
    /// Threads: thread -> (parent channel, private, members).
    pub threads: BTreeMap<String, (String, bool, Vec<String>)>,
    /// Role changes asked for: (PUT or DELETE, member, role).
    pub role_changes: Vec<(String, String, String)>,
    /// What Discord would have refused: a test fails on it unless it provoked one.
    pub refused: Vec<String>,
    /// Every request: (method, path).
    pub requests: Vec<(String, String)>,
    /// Discord can't be reached (every request).
    pub down: bool,
    /// A page in front of Discord answers this status, not JSON.
    pub page: Option<u16>,
    /// The next edit of this message is refused as one too many (30046).
    pub too_many_edits: HashSet<String>,
    /// Paths answered with a 429 once: (part of the path, retry_after, global).
    pub slow_once: Vec<(String, f64, bool)>,
    /// Presences set over the gateway.
    pub presences: Vec<Value>,
    /// Gateway sign-ins (identifies).
    pub identifies: u32,
    /// The gateway refuses with this close code.
    pub close_with: Option<u16>,
    /// Dispatches waiting for the gateway (event, data): the network server sends them, an in-process test takes them.
    /// [`serve::RECONNECT`] there is Discord's Reconnect, sent as Discord sends it.
    pub outgoing: VecDeque<(String, Value)>,
    /// Files posted: (channel, message, file name, size).
    pub uploads: Vec<(String, String, String, usize)>,
    /// Each file sent, by its name, as it was sent (the last of a name).
    pub upload_bytes: std::collections::HashMap<String, Vec<u8>>,
    /// The bot's nickname and bio in its Discord.
    pub profile: BTreeMap<String, String>,
    /// Voice channels' status.
    pub voice: BTreeMap<String, String>,
    /// Requests taken whose answers are lost on the way back (the bot hears nothing: it was taken all the same).
    pub lose_answers: u32,
    /// What one message may carry in files, in bytes (Discord's: 10 MiB, more in a boosted Discord).
    pub upload_limit: usize,
    /// Files sent with commands, as Discord keeps them: their address, their bytes.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Each change to a thread (archived, locked), as it was asked for: (thread, what was sent).
    pub thread_edits: Vec<(String, Value)>,
    /// Threads locked, as the bot asked.
    pub locked: HashSet<String>,
    /// Anyone can invite the bot (the portal's Public Bot).
    pub bot_public: bool,
    /// Invited without `applications.commands`: its commands can be neither added nor read (403, Missing Access).
    pub no_commands_scope: bool,
    /// Reads of the commands that fail on Discord's side (500) before one works.
    pub commands_reads_fail: u32,
    sent: HashMap<String, VecDeque<f64>>,
    registrations: VecDeque<f64>,
    next: u64,
}

impl Default for Fake {
    fn default() -> Fake {
        Fake::new()
    }
}

fn role(id: &str, name: &str, position: i64, permissions: u64, managed: bool) -> Value {
    json!({"id": id, "name": name, "position": position, "permissions": permissions.to_string(), "managed": managed, "color": 0, "hoist": false, "mentionable": false, "flags": 0})
}

fn channel(id: &str, name: &str, private: bool) -> Value {
    let overwrites = if private {
        json!([{"id": GUILD, "type": 0, "allow": "0", "deny": (1u64 << 10).to_string()}, {"id": BOT_ROLE, "type": 0, "allow": (1u64 << 10).to_string(), "deny": "0"}])
    } else {
        json!([])
    };
    json!({"id": id, "name": name, "type": 0, "guild_id": GUILD, "position": 0, "permission_overwrites": overwrites, "parent_id": null})
}

impl Fake {
    /// One Discord: an owner, an admin, a moderator, a probationary moderator and a player; private staff, logs,
    /// alerts and feed channels and a public one; the bot in it with its own role.
    pub fn new() -> Fake {
        let mut members = BTreeMap::new();
        members.insert(OWNER.to_owned(), ("Owner".to_owned(), Vec::new()));
        members.insert(ADMIN.to_owned(), ("Ada Admin".to_owned(), vec![ADMIN_ROLE.to_owned()]));
        members.insert(MOD.to_owned(), ("Mo Mod".to_owned(), vec![MOD_ROLE.to_owned()]));
        members.insert(PROBATION.to_owned(), ("Pat Probation".to_owned(), vec![PROBATION_ROLE.to_owned()]));
        members.insert(PLAYER.to_owned(), ("Plain Player".to_owned(), Vec::new()));
        Fake {
            now: 1_800_000_000.0,
            token: TOKEN.to_owned(),
            flags: 1 << 15,
            joined: true,
            guild: json!({"id": GUILD, "name": "Test Discord", "owner_id": OWNER}),
            roles: vec![
                role(GUILD, "@everyone", 0, (1 << 10) | (1 << 11) | (1 << 31), false),
                role(ADMIN_ROLE, "SPR-Admin", 4, 0, false),
                role(MOD_ROLE, "SPR-Mod", 3, 0, false),
                role(PROBATION_ROLE, "SPR-Probation", 2, 0, false),
                role(MEMBER_ROLE, "SPR-Member", 1, 0, false),
                role(BOT_ROLE, "Huragok", 6, BOT_PERMISSIONS, true),
            ],
            channels: vec![channel(STAFF, "staff", true), channel(PUBLIC, "general", false), channel(LOGS, "logs", true), channel(ALERTS, "alerts", true), channel(FEED, "alpha-feed", true)],
            members,
            messages: Vec::new(),
            commands: HashMap::new(),
            interactions: BTreeMap::new(),
            followups: Vec::new(),
            dms: HashMap::new(),
            dms_closed: HashSet::new(),
            threads: BTreeMap::new(),
            thread_edits: Vec::new(),
            role_changes: Vec::new(),
            refused: Vec::new(),
            requests: Vec::new(),
            down: false,
            page: None,
            too_many_edits: HashSet::new(),
            slow_once: Vec::new(),
            presences: Vec::new(),
            identifies: 0,
            close_with: None,
            outgoing: VecDeque::new(),
            uploads: Vec::new(),
            upload_bytes: std::collections::HashMap::new(),
            lose_answers: 0,
            profile: BTreeMap::new(),
            voice: BTreeMap::new(),
            upload_limit: 10 * 1024 * 1024,
            files: BTreeMap::new(),
            locked: HashSet::new(),
            bot_public: false,
            no_commands_scope: false,
            commands_reads_fail: 0,
            sent: HashMap::new(),
            registrations: VecDeque::new(),
            next: 900_000,
        }
    }

    /// A new ID: a snowflake made now.
    pub fn next_id(&mut self) -> String {
        self.next += 1;
        let millis = (self.now * 1000.0) as u64 - 1_420_070_400_000;
        ((millis << 22) | (self.next & 0x3F_FFFF)).to_string()
    }

    // ---- what the bot can do ------------------------------------------------------------------------------------

    fn role_permissions(&self, id: &str) -> u64 {
        self.roles.iter().find(|r| r["id"] == id).and_then(|r| r["permissions"].as_str()).and_then(|p| p.parse().ok()).unwrap_or(0)
    }

    /// What the bot may do in a channel (or a thread's parent), as Discord works it out.
    pub fn bot_may(&self, channel_id: &str) -> u64 {
        let channel_id = self.threads.get(channel_id).map_or(channel_id, |(parent, _, _)| parent.as_str());
        let mut allowed = self.role_permissions(GUILD) | self.role_permissions(BOT_ROLE);
        if allowed & (1 << 3) != 0 {
            return u64::MAX;
        }
        let Some(channel) = self.channels.iter().find(|c| c["id"] == channel_id) else { return 0 };
        let overwrites = channel["permission_overwrites"].as_array().cloned().unwrap_or_default();
        let number = |o: &Value, k: &str| o[k].as_str().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        for id in [GUILD, BOT_ROLE, BOT] {
            if let Some(o) = overwrites.iter().find(|o| o["id"] == id) {
                allowed = (allowed & !number(o, "deny")) | number(o, "allow");
            }
        }
        allowed
    }

    /// A permission taken from the bot's role.
    pub fn take_permission(&mut self, bit: u64) {
        for r in &mut self.roles {
            if r["id"] == BOT_ROLE {
                let now: u64 = r["permissions"].as_str().and_then(|p| p.parse().ok()).unwrap_or(0);
                r["permissions"] = json!((now & !bit).to_string());
            }
        }
    }

    /// A permission denied the bot's role in one channel (or given back, with `allow`).
    pub fn deny_in(&mut self, channel_id: &str, bit: u64, allow: bool) {
        for c in &mut self.channels {
            if c["id"] == channel_id {
                let mut overwrites = c["permission_overwrites"].as_array().cloned().unwrap_or_default();
                overwrites.retain(|o| o["id"] != BOT_ROLE);
                let view = 1u64 << 10;
                let (allowed, denied) = if allow { (view | bit, 0) } else { (view, bit) };
                overwrites.push(json!({"id": BOT_ROLE, "type": 0, "allow": allowed.to_string(), "deny": denied.to_string()}));
                c["permission_overwrites"] = Value::Array(overwrites);
            }
        }
    }

    /// A channel, as the gateway sends it when it changes.
    pub fn channel(&self, channel_id: &str) -> Value {
        self.channels.iter().find(|c| c["id"] == channel_id).cloned().unwrap_or(Value::Null)
    }

    /// A channel anyone can read.
    pub fn make_public(&mut self, channel_id: &str) {
        for c in &mut self.channels {
            if c["id"] == channel_id {
                c["permission_overwrites"] = json!([]);
            }
        }
    }

    // ---- the web API --------------------------------------------------------------------------------------------

    fn refuse(&mut self, status: u16, code: i64, message: &str, why: String) -> Answer {
        self.refused.push(why);
        (status, json!({"message": message, "code": code}), Vec::new())
    }

    fn form_refused(&mut self, problems: Vec<String>) -> Option<Answer> {
        if problems.is_empty() {
            return None;
        }
        let text = problems.join("; ");
        Some(self.refuse(400, 50035, &format!("Invalid Form Body: {text}"), format!("Discord refuses this form: {text}")))
    }

    /// A channel's rate limit: 5 posts every 5 seconds.
    fn limited(&mut self, bucket: &str) -> Option<Answer> {
        let now = self.now;
        let sent = self.sent.entry(bucket.to_owned()).or_default();
        while sent.front().is_some_and(|at| now - at >= CHANNEL_LIMIT.1) {
            sent.pop_front();
        }
        if sent.len() >= CHANNEL_LIMIT.0 {
            let wait = CHANNEL_LIMIT.1 - (now - sent.front().copied().unwrap_or(now));
            self.refused.push(format!("a channel's rate limit was used up ({bucket})"));
            let headers = vec![("x-ratelimit-scope".to_owned(), "user".to_owned()), ("retry-after".to_owned(), format!("{}", wait.ceil()))];
            return Some((429, json!({"message": "You are being rate limited.", "retry_after": wait, "global": false}), headers));
        }
        sent.push_back(now);
        let remaining = CHANNEL_LIMIT.0 - sent.len();
        let reset = CHANNEL_LIMIT.1 - (now - sent.front().copied().unwrap_or(now));
        let _ = (remaining, reset);
        None
    }

    fn headers_for(&self, bucket: &str) -> Vec<(String, String)> {
        let sent = self.sent.get(bucket).map_or(0, VecDeque::len);
        let first = self.sent.get(bucket).and_then(|s| s.front().copied()).unwrap_or(self.now);
        vec![
            ("x-ratelimit-limit".to_owned(), CHANNEL_LIMIT.0.to_string()),
            ("x-ratelimit-remaining".to_owned(), CHANNEL_LIMIT.0.saturating_sub(sent).to_string()),
            ("x-ratelimit-reset-after".to_owned(), format!("{:.3}", (CHANNEL_LIMIT.1 - (self.now - first)).max(0.0))),
        ]
    }

    /// A request with files (a multipart form): over the limit refused as Discord refuses it (413, 40005); else
    /// handled, and the files kept against the message they came with.
    pub fn handle_with_files(&mut self, method: &str, path: &str, body: Option<&Value>, auth: Option<&str>, files: Vec<(String, Vec<u8>)>) -> Answer {
        if files.is_empty() {
            return self.handle(method, path, body, auth);
        }
        let total: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
        if total > self.upload_limit {
            self.requests.push((method.to_owned(), path.to_owned()));
            self.refused.push(format!("{total} bytes of files, over {}", self.upload_limit));
            return (413, json!({"message": "Request entity too large", "code": 40005}), Vec::new());
        }
        let answer = self.handle(method, path, body, auth);
        // A post's answer is 200 with the message; an interaction's answer, 204 (its files kept against the interaction)
        if answer.0 == 200 || answer.0 == 204 {
            let channel = path.split('/').nth(1).unwrap_or("").to_owned();
            let message = answer.1.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
            let mut answer = answer;
            let listed: Vec<Value> = files.iter().enumerate().map(|(n, (name, bytes))| json!({"id": n.to_string(), "filename": name, "size": bytes.len()})).collect();
            answer.1["attachments"] = Value::Array(listed);
            for (name, bytes) in files {
                self.uploads.push((channel.clone(), message.clone(), name.clone(), bytes.len()));
                self.upload_bytes.insert(name, bytes.to_vec());
            }
            return answer;
        }
        answer
    }

    /// One request, as Discord's web API answers it: (status, body, headers). `path` is after `/api/v10/`; `auth`
    /// the Authorization header.
    pub fn handle(&mut self, method: &str, path: &str, body: Option<&Value>, auth: Option<&str>) -> Answer {
        self.requests.push((method.to_owned(), path.to_owned()));
        if self.down {
            return (0, Value::Null, Vec::new());
        }
        if let Some(status) = self.page {
            return (status, Value::String("<html>a page in front of Discord</html>".to_owned()), Vec::new());
        }
        if let Some(at) = self.slow_once.iter().position(|(part, _, _)| path.contains(part.as_str())) {
            let (_, wait, global) = self.slow_once.remove(at);
            let headers = vec![("x-ratelimit-scope".to_owned(), if global { "global" } else { "user" }.to_owned())];
            return (429, json!({"message": "You are being rate limited.", "retry_after": wait, "global": global}), headers);
        }
        let parts: Vec<&str> = path.split('?').next().unwrap_or("").split('/').collect();
        let interaction_path = matches!(parts.first(), Some(&"interactions") | Some(&"webhooks"));
        if !interaction_path && auth != Some(&format!("Bot {}", self.token)) {
            return (401, json!({"message": "401: Unauthorized", "code": 0}), Vec::new());
        }
        let body = body.cloned().unwrap_or(Value::Null);
        match (method, parts.as_slice()) {
            ("GET", ["users", "@me"]) => (200, json!({"id": BOT, "username": "Huragok", "global_name": null, "bot": true, "discriminator": "0"}), Vec::new()),
            ("GET", ["channels", channel]) => {
                // A thread (or a channel) as Discord gives it: its last message's ID says when anything was last said
                let last = self.messages.iter().filter(|m| m.channel == *channel && !m.deleted).map(|m| m.id.clone()).max_by_key(|id| id.parse::<u64>().unwrap_or(0));
                if let Some((parent, private, _)) = self.threads.get(*channel) {
                    return (200, json!({"id": channel, "type": if *private { 12 } else { 11 }, "parent_id": parent, "guild_id": GUILD, "last_message_id": last}), Vec::new());
                }
                match self.channels.iter().find(|c| c["id"] == *channel) {
                    Some(found) => {
                        let mut found = found.clone();
                        found["last_message_id"] = json!(last);
                        (200, found, Vec::new())
                    }
                    None => self.refuse(404, 10003, "Unknown Channel", format!("reading a channel that isn't there ({channel})")),
                }
            }
            ("GET", ["channels", channel, "messages"]) => {
                // Newest first, `limit` at most (100), older than `before`. What people wrote reads as nothing without
                // Message Content Intent (the portal's switch), as Discord gives a bot others' messages
                let query: Vec<(&str, &str)> = path.split_once('?').map(|(_, q)| q.split('&').filter_map(|kv| kv.split_once('=')).collect()).unwrap_or_default();
                let limit = query.iter().find(|(k, _)| *k == "limit").and_then(|(_, v)| v.parse::<usize>().ok()).unwrap_or(50).min(100);
                let before = query.iter().find(|(k, _)| *k == "before").and_then(|(_, v)| v.parse::<u64>().ok()).unwrap_or(u64::MAX);
                if !self.threads.contains_key(*channel) && !self.channels.iter().any(|c| c["id"] == *channel) {
                    return self.refuse(404, 10003, "Unknown Channel", format!("reading the messages of a channel that isn't there ({channel})"));
                }
                let content = self.flags & crate::facts::MESSAGE_CONTENT != 0;
                let number = |m: &Posted| m.id.parse::<u64>().unwrap_or(0);
                let mut found: Vec<&Posted> = self.messages.iter().filter(|m| m.channel == *channel && !m.deleted && number(m) < before).collect();
                found.sort_by_key(|m| std::cmp::Reverse(number(m)));
                let list: Vec<Value> = found
                    .into_iter()
                    .take(limit)
                    .map(|m| {
                        let mine = m.author == BOT;
                        let name = if mine { "Huragok".to_owned() } else { self.members.get(&m.author).map(|(n, _)| n.clone()).unwrap_or_else(|| m.author.clone()) };
                        let readable = mine || content;
                        let part = |key: &str, empty: Value| if readable { m.body.get(key).cloned().unwrap_or(empty) } else { empty };
                        json!({"id": m.id, "channel_id": m.channel, "type": m.body.get("type").cloned().unwrap_or(json!(0)),
                               "author": {"id": m.author, "username": name.to_lowercase().replace(' ', ""), "global_name": name},
                               "content": part("content", json!("")), "embeds": part("embeds", json!([])), "attachments": part("attachments", json!([]))})
                    })
                    .collect();
                (200, Value::Array(list), Vec::new())
            }
            ("GET", ["channels", channel, "messages", message]) => {
                // One message, read back (whether it's still there): only its ID and channel are given here
                if self.messages.iter().any(|m| m.id == *message && m.channel == *channel && !m.deleted) {
                    (200, json!({"id": message, "channel_id": channel}), Vec::new())
                } else {
                    self.refuse(404, 10008, "Unknown Message", format!("reading a message that isn't there ({message})"))
                }
            }
            ("GET", ["applications", "@me"]) => (200, json!({"id": APPLICATION, "name": "Huragok", "flags": self.flags, "bot_public": self.bot_public}), Vec::new()),
            ("POST", ["channels", channel, "messages"]) => self.post(channel, body),
            ("PATCH", ["channels", channel, "messages", message]) => self.edit(channel, message, body),
            ("PATCH", ["guilds", _, "members", "@me"]) => {
                for (field, value) in body.as_object().cloned().unwrap_or_default() {
                    self.profile.insert(field, value.as_str().unwrap_or("").to_owned());
                }
                (200, json!({"user": {"id": BOT}}), Vec::new())
            }
            ("PATCH", ["channels", channel]) => {
                if self.threads.contains_key(*channel) {
                    self.thread_edits.push(((*channel).to_owned(), body.clone()));
                    if body["locked"] == true {
                        self.locked.insert((*channel).to_owned());
                    } else if body["locked"] == false {
                        self.locked.remove(*channel);
                    }
                    return (200, json!({"id": channel}), Vec::new()); // a thread locked or archived
                }
                if !self.channels.iter().any(|c| c["id"] == *channel) {
                    return self.refuse(404, 10003, "Unknown Channel", format!("changing a channel that isn't there ({channel})"));
                }
                if self.bot_may(channel) & (1 << 4) == 0 {
                    return self.refuse(403, 50013, "Missing Permissions", format!("renaming {channel} without Manage Channels"));
                }
                // Discord's own limit: 2 renames in 10 minutes a channel
                let bucket = format!("rename:{channel}");
                let recent = self.sent.get(&bucket).map_or(0, |s| s.iter().filter(|at| self.now - **at < 600.0).count());
                if recent >= 2 {
                    self.refused.push(format!("renamed {channel} a third time in 10 minutes"));
                    return (429, json!({"message": "You are being rate limited.", "retry_after": 300.0, "global": false}), Vec::new());
                }
                let now = self.now;
                self.sent.entry(bucket).or_default().push_back(now);
                if let Some(c) = self.channels.iter_mut().find(|c| c["id"] == *channel) {
                    for key in ["name", "topic"] {
                        if let Some(v) = body.get(key) {
                            c[key] = v.clone();
                        }
                    }
                }
                (200, self.channel(channel), Vec::new())
            }
            ("PUT", ["channels", channel, "voice-status"]) => {
                self.voice.insert((*channel).to_owned(), body["status"].as_str().unwrap_or("").to_owned());
                (204, Value::Null, Vec::new())
            }
            ("DELETE", ["channels", channel, "messages", message]) => self.delete(channel, message),
            ("POST", ["channels", channel, "messages", "bulk-delete"]) => self.bulk_delete(channel, &body),
            ("PUT", ["channels", channel, "messages", "pins", message]) => {
                if self.bot_may(channel) & (1 << 51) == 0 {
                    return self.refuse(403, 50013, "Missing Permissions", format!("pinning in {channel} without Pin Messages"));
                }
                if let Some(m) = self.messages.iter_mut().find(|m| m.id == *message && !m.deleted) {
                    m.pinned = true;
                    (204, Value::Null, Vec::new())
                } else {
                    self.refuse(404, 10008, "Unknown Message", format!("pinning a message that isn't there ({message})"))
                }
            }
            ("POST", ["channels", channel, "messages", message, "threads"]) => {
                if self.bot_may(channel) & (1 << 35) == 0 {
                    return self.refuse(403, 50013, "Missing Permissions", format!("a thread in {channel} without Create Public Threads"));
                }
                if self.threads.contains_key(*message) {
                    return self.refuse(400, 160004, "A thread has already been created for this message", "a second thread on one message".to_owned());
                }
                self.threads.insert((*message).to_owned(), ((*channel).to_owned(), false, Vec::new()));
                (201, json!({"id": message, "type": 11, "parent_id": channel, "name": body["name"]}), Vec::new())
            }
            ("POST", ["channels", channel, "threads"]) => {
                if self.bot_may(channel) & (1 << 36) == 0 {
                    return self.refuse(403, 50013, "Missing Permissions", format!("a private thread in {channel} without Create Private Threads"));
                }
                let id = self.next_id();
                self.threads.insert(id.clone(), ((*channel).to_owned(), true, Vec::new()));
                (201, json!({"id": id, "type": 12, "parent_id": channel, "name": body["name"]}), Vec::new())
            }
            ("PUT", ["channels", thread, "thread-members", user]) => match self.threads.get_mut(*thread) {
                Some((_, _, members)) => {
                    members.push((*user).to_owned());
                    (204, Value::Null, Vec::new())
                }
                None => self.refuse(404, 10003, "Unknown Channel", "adding someone to a thread that isn't there".to_owned()),
            },
            ("POST", ["users", "@me", "channels"]) => {
                let user = body["recipient_id"].as_str().unwrap_or("").to_owned();
                let id = self.dms.get(&user).cloned().unwrap_or_else(|| self.next_id());
                self.dms.insert(user.clone(), id.clone());
                (200, json!({"id": id, "type": 1, "recipients": [{"id": user}]}), Vec::new())
            }
            ("PUT", ["applications", app, "guilds", guild, "commands"]) => {
                if *app != APPLICATION {
                    return self.refuse(403, 50001, "Missing Access", "registering another application's commands".to_owned());
                }
                if self.no_commands_scope {
                    return (403, json!({"message": "Missing Access", "code": 50001}), Vec::new());
                }
                let now = self.now;
                while self.registrations.front().is_some_and(|at| now - at >= REGISTRATIONS.1) {
                    self.registrations.pop_front();
                }
                if self.registrations.len() >= REGISTRATIONS.0 {
                    let wait = REGISTRATIONS.1 - (now - self.registrations[0]);
                    self.refused.push("registered the commands too often".to_owned());
                    return (429, json!({"message": "You are being rate limited.", "retry_after": wait, "global": false}), vec![("x-ratelimit-scope".to_owned(), "user".to_owned())]);
                }
                let list = body.as_array().cloned().unwrap_or_default();
                if let Some(refused) = self.form_refused(rules::command_problems(&list)) {
                    return refused;
                }
                self.registrations.push_back(now);
                let mut registered = Vec::new();
                for mut command in list {
                    command["id"] = json!(self.next_id());
                    command["application_id"] = json!(APPLICATION);
                    registered.push(command);
                }
                self.commands.insert((*guild).to_owned(), registered.clone());
                (200, Value::Array(registered), Vec::new())
            }
            ("GET", ["applications", _, "guilds", _, "commands"]) if self.no_commands_scope => (403, json!({"message": "Missing Access", "code": 50001}), Vec::new()),
            ("GET", ["applications", _, "guilds", _, "commands"]) if self.commands_reads_fail > 0 => {
                self.commands_reads_fail -= 1;
                (500, json!({"message": "500: Internal Server Error", "code": 0}), Vec::new())
            }
            ("GET", ["applications", _, "guilds", guild, "commands"]) => (200, Value::Array(self.commands.get(*guild).cloned().unwrap_or_default()), Vec::new()),
            ("POST", ["interactions", id, token, "callback"]) => self.callback(id, token, body),
            ("PATCH", ["webhooks", _, token, "messages", "@original"]) => self.original(token, Some(body)),
            ("DELETE", ["webhooks", _, token, "messages", "@original"]) => self.original(token, None),
            ("POST", ["webhooks", _, token]) => self.followup(token, body),
            ("GET", ["guilds", guild, "members"]) => {
                if self.flags & ((1 << 14) | (1 << 15)) == 0 {
                    return self.refuse(403, 50001, "Missing Access", "listing members without Server Members Intent".to_owned());
                }
                let members: Vec<Value> = self.members.iter().map(|(id, (name, roles))| json!({"user": {"id": id, "username": name}, "roles": roles})).collect();
                let _ = guild;
                (200, Value::Array(members), Vec::new())
            }
            (method @ ("PUT" | "DELETE"), ["guilds", _, "members", user, "roles", role_id]) => {
                if self.bot_may(STAFF) & (1 << 28) == 0 {
                    return self.refuse(403, 50013, "Missing Permissions", "a role given without Manage Roles".to_owned());
                }
                let position = self.roles.iter().find(|r| r["id"] == *role_id).and_then(|r| r["position"].as_i64()).unwrap_or(99);
                if position >= 6 {
                    return self.refuse(403, 50013, "Missing Permissions", "a role above the bot's own".to_owned());
                }
                self.role_changes.push((method.to_owned(), (*user).to_owned(), (*role_id).to_owned()));
                if let Some((_, roles)) = self.members.get_mut(*user) {
                    if method == "PUT" && !roles.iter().any(|r| r == role_id) {
                        roles.push((*role_id).to_owned());
                    } else if method == "DELETE" {
                        roles.retain(|r| r != role_id);
                    }
                }
                (204, Value::Null, Vec::new())
            }
            _ => self.refuse(404, 0, &format!("404: Not Found ({method} {path})"), format!("a request Discord doesn't have: {method} {path}")),
        }
    }

    fn post(&mut self, channel: &str, body: Value) -> Answer {
        if let Some((user, _)) = self.dms.iter().find(|(_, c)| c.as_str() == channel).map(|(u, c)| (u.clone(), c.clone())) {
            if self.dms_closed.contains(&user) {
                return (403, json!({"message": "Cannot send messages to this user", "code": 50007}), Vec::new()); // theirs to close: not a refusal of the bot's doing
            }
            let id = self.next_id();
            self.messages.push(Posted { id: id.clone(), channel: channel.to_owned(), author: BOT.to_owned(), body, edits: 0, at: self.now, deleted: false, pinned: false });
            return (200, json!({"id": id, "channel_id": channel}), Vec::new());
        }
        let known = self.channels.iter().any(|c| c["id"] == channel) || self.threads.contains_key(channel);
        if !known {
            return self.refuse(404, 10003, "Unknown Channel", format!("posting in a channel that isn't there ({channel})"));
        }
        let may = self.bot_may(channel);
        let needs = (1u64 << 10) | (1 << 11) | if body.get("embeds").is_some_and(|e| e.as_array().is_some_and(|a| !a.is_empty())) { 1 << 14 } else { 0 };
        if may & needs != needs {
            return self.refuse(403, 50013, "Missing Permissions", format!("posting in {channel} without the permissions for it"));
        }
        if let Some(refused) = self.form_refused(rules::message_problems(&body, false, false)) {
            return refused;
        }
        // A nonce Discord enforces: the same one again within minutes is the message it made, never a second
        if body.get("enforce_nonce").and_then(Value::as_bool) == Some(true)
            && let Some(nonce) = body.get("nonce").and_then(Value::as_str)
            && let Some(was) = self.messages.iter().find(|m| m.channel == channel && !m.deleted && self.now - m.at < 300.0 && m.body.get("nonce").and_then(Value::as_str) == Some(nonce))
        {
            return (200, json!({"id": was.id, "channel_id": channel, "author": {"id": BOT}}), Vec::new());
        }
        let bucket = format!("channel:{channel}");
        if let Some(limited) = self.limited(&bucket) {
            return limited;
        }
        let id = self.next_id();
        self.messages.push(Posted { id: id.clone(), channel: channel.to_owned(), author: BOT.to_owned(), body, edits: 0, at: self.now, deleted: false, pinned: false });
        let headers = self.headers_for(&bucket);
        (200, json!({"id": id, "channel_id": channel, "author": {"id": BOT}}), headers)
    }

    fn edit(&mut self, channel: &str, message: &str, body: Value) -> Answer {
        let Some(at) = self.messages.iter().position(|m| m.id == message && m.channel == channel && !m.deleted) else {
            return self.refuse(404, 10008, "Unknown Message", format!("editing a message that isn't there ({message})"));
        };
        if self.messages[at].author != BOT {
            return self.refuse(403, 50005, "Cannot edit a message authored by another user", "editing someone else's message".to_owned());
        }
        if self.too_many_edits.remove(message) {
            return (400, json!({"message": "This message has been edited too many times. Try again later.", "code": 30046}), Vec::new());
        }
        if let Some(refused) = self.form_refused(rules::message_problems(&body, true, false)) {
            return refused;
        }
        let bucket = format!("channel:{channel}");
        if let Some(limited) = self.limited(&bucket) {
            return limited;
        }
        let posted = &mut self.messages[at];
        if let Value::Object(changes) = body {
            let mut whole: Map<String, Value> = posted.body.as_object().cloned().unwrap_or_default();
            whole.extend(changes);
            posted.body = Value::Object(whole);
        }
        posted.edits += 1;
        let headers = self.headers_for(&bucket);
        (200, json!({"id": message, "channel_id": channel}), headers)
    }

    fn delete(&mut self, channel: &str, message: &str) -> Answer {
        let may = self.bot_may(channel);
        let Some(posted) = self.messages.iter_mut().find(|m| m.id == message && m.channel == channel && !m.deleted) else {
            return (404, json!({"message": "Unknown Message", "code": 10008}), Vec::new()); // gone already: the job's done
        };
        if posted.author != BOT && may & (1 << 13) == 0 {
            return self.refuse(403, 50013, "Missing Permissions", "deleting someone's message without Manage Messages".to_owned());
        }
        posted.deleted = true;
        (204, Value::Null, Vec::new())
    }

    fn bulk_delete(&mut self, channel: &str, body: &Value) -> Answer {
        if self.bot_may(channel) & (1 << 13) == 0 {
            return self.refuse(403, 50013, "Missing Permissions", "a bulk delete without Manage Messages".to_owned());
        }
        let ids: Vec<String> = body["messages"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
        if !(2..=100).contains(&ids.len()) {
            return self.refuse(400, 50035, "Invalid Form Body", format!("a bulk delete of {} messages (2 to 100)", ids.len()));
        }
        let now = self.now;
        if ids.iter().any(|id| crate::model::made_at(id).is_some_and(|at| now - at as f64 > 14.0 * 86_400.0)) {
            return self.refuse(400, 50034, "You can only bulk delete messages that are under 14 days old.", "a bulk delete with something too old".to_owned());
        }
        for m in &mut self.messages {
            if m.channel == channel && ids.contains(&m.id) {
                m.deleted = true;
            }
        }
        (204, Value::Null, Vec::new())
    }

    fn callback(&mut self, id: &str, token: &str, body: Value) -> Answer {
        let now = self.now;
        let Some(made) = self.interactions.get(id).cloned() else {
            return self.refuse(404, 10062, "Unknown interaction", "answering an interaction that isn't there".to_owned());
        };
        if made.token != token {
            return self.refuse(401, 50027, "Invalid Webhook Token", "answering with the wrong token".to_owned());
        }
        if made.answer.is_some() {
            return self.refuse(400, 40060, "Interaction has already been acknowledged.", "answering an interaction twice".to_owned());
        }
        if now - made.at > ANSWER_WITHIN {
            return self.refuse(404, 10062, "Unknown interaction", format!("answering an interaction {:.1} s late (Discord gives 3)", now - made.at));
        }
        let data = body.get("data").cloned().unwrap_or(Value::Null);
        let problems = match body["type"].as_u64() {
            Some(4) => rules::message_problems(&data, false, true),
            Some(7) => rules::message_problems(&data, true, true),
            Some(9) => rules::modal_problems(&data),
            Some(8) => {
                let n = data["choices"].as_array().map_or(0, Vec::len);
                if n > 25 { vec![format!("{n} choices, at most 25")] } else { Vec::new() }
            }
            Some(5 | 6) => Vec::new(),
            other => vec![format!("an answer of type {other:?}")],
        };
        if let Some(refused) = self.form_refused(problems) {
            return refused;
        }
        if let Some(made) = self.interactions.get_mut(id) {
            made.answer = Some(body.clone());
            made.original = Some(data);
        }
        (204, Value::Null, Vec::new())
    }

    /// A follow-up message to an interaction's answer: only once it's answered, within its 15 minutes, and a message
    /// Discord would take (2,000 characters at most).
    fn followup(&mut self, token: &str, body: Value) -> Answer {
        let now = self.now;
        let Some((_, made)) = self.interactions.iter().find(|(_, m)| m.token == token) else {
            return self.refuse(404, 10015, "Unknown Webhook", "a follow-up to an interaction that isn't there".to_owned());
        };
        if now - made.at > 15.0 * 60.0 {
            let late = now - made.at;
            return self.refuse(401, 50027, "Invalid Webhook Token", format!("a follow-up {late:.0} s after (Discord allows 15 minutes)"));
        }
        if made.answer.is_none() {
            return self.refuse(400, 40060, "Interaction has not been acknowledged", "a follow-up before the answer".to_owned());
        }
        let length = body["content"].as_str().map_or(0, |c| c.chars().count());
        if length > 2000 {
            return self.refuse(400, 50035, "Invalid Form Body", format!("a follow-up of {length} characters (Discord takes 2,000)"));
        }
        self.followups.push((token.to_owned(), body));
        let id = self.next_id();
        (200, json!({"id": id}), Vec::new())
    }

    fn original(&mut self, token: &str, edit: Option<Value>) -> Answer {
        let now = self.now;
        let Some((_, made)) = self.interactions.iter_mut().find(|(_, m)| m.token == token) else {
            return self.refuse(404, 10015, "Unknown Webhook", "an answer that isn't there".to_owned());
        };
        if now - made.at > 15.0 * 60.0 {
            let late = now - made.at;
            return self.refuse(401, 50027, "Invalid Webhook Token", format!("touching an answer {late:.0} s after (Discord allows 15 minutes)"));
        }
        if made.answer.is_none() {
            return self.refuse(404, 10008, "Unknown Message", "touching an answer before there is one".to_owned());
        }
        match edit {
            Some(body) => {
                made.original = Some(body);
                (200, json!({"id": "1"}), Vec::new())
            }
            None => {
                made.original = None;
                (204, Value::Null, Vec::new())
            }
        }
    }

    // ---- the gateway's side: what people do ---------------------------------------------------------------------

    /// READY, as the gateway sends it.
    pub fn ready(&self, gateway: &str) -> Value {
        json!({
            "v": 10, "user": {"id": BOT, "username": "Huragok", "bot": true, "discriminator": "0"},
            "guilds": if self.joined { json!([{"id": GUILD, "unavailable": true}]) } else { json!([]) },
            "session_id": "fake-session", "resume_gateway_url": gateway, "shard": [0, 1],
            "application": {"id": APPLICATION, "flags": self.flags}
        })
    }

    /// GUILD_CREATE: the Discord, its roles and channels, the bot itself.
    pub fn guild_create(&self) -> Value {
        let mut guild = self.guild.clone();
        guild["roles"] = Value::Array(self.roles.clone());
        guild["channels"] = Value::Array(self.channels.clone());
        guild["threads"] = json!([]);
        guild["members"] = json!([{"user": {"id": BOT, "username": "Huragok", "bot": true}, "roles": [BOT_ROLE]}]);
        guild
    }

    fn member_json(&self, user: &str, permissions: u64) -> Value {
        let (name, roles) = self.members.get(user).cloned().unwrap_or_else(|| ("Someone".to_owned(), Vec::new()));
        json!({"user": {"id": user, "username": name.to_lowercase().replace(' ', "_"), "global_name": name}, "roles": roles, "permissions": permissions.to_string(), "nick": null})
    }

    fn interaction(&mut self, kind: u8, data: Value, user: &str, channel: &str, message: Option<&Posted>) -> Value {
        let id = self.next_id();
        let token = format!("token-{id}-{}", "x".repeat(60));
        self.interactions.insert(id.clone(), Made { token: token.clone(), at: self.now, answer: None, original: None });
        let permissions = if user == OWNER { u64::MAX } else { (1 << 10) | (1 << 11) };
        let mut interaction = json!({
            "id": id, "application_id": APPLICATION, "type": kind, "data": data, "guild_id": GUILD, "channel_id": channel,
            "member": self.member_json(user, permissions), "token": token, "version": 1, "locale": "en-GB",
        });
        if let Some(message) = message {
            interaction["message"] = json!({"id": message.id, "channel_id": message.channel, "author": {"id": message.author}, "components": message.body["components"].clone()});
        }
        interaction
    }

    /// A slash command sent with a file in one of its options (`proof`): Discord keeps the file at its own address and
    /// hands the bot its name, size, kind and address.
    pub fn slash_with_file(&mut self, user: &str, name: &str, options: &[(&str, &str)], file: (&str, &str, &str, &[u8])) -> Value {
        let (option, filename, kind, bytes) = file;
        let id = self.next_id();
        let url = format!("https://cdn.discordapp.com/attachments/{PUBLIC}/{id}/{filename}?ex=0&is=0&hm=0");
        self.files.insert(url.clone(), bytes.to_vec());
        let mut interaction = self.slash(user, name, None, options);
        if let Some(listed) = interaction["data"]["options"].as_array_mut() {
            listed.push(json!({"name": option, "type": 11, "value": id}));
        }
        interaction["data"]["resolved"] = json!({"attachments": {id.clone(): {"id": id, "filename": filename, "size": bytes.len(), "url": url, "proxy_url": url, "content_type": kind}}});
        interaction
    }

    /// A slash command typed: `/name sub option=value…` (a subcommand's name in `sub`, or none).
    pub fn slash(&mut self, user: &str, name: &str, sub: Option<&str>, options: &[(&str, &str)]) -> Value {
        let options: Vec<Value> = options.iter().map(|(k, v)| json!({"name": k, "type": 3, "value": v})).collect();
        let data = match sub {
            Some(sub) => json!({"id": "1", "name": name, "type": 1, "options": [{"name": sub, "type": 1, "options": options}]}),
            None => json!({"id": "1", "name": name, "type": 1, "options": options}),
        };
        self.interaction(2, data, user, PUBLIC, None)
    }

    /// Someone typing into a command's option.
    pub fn typing(&mut self, user: &str, name: &str, option: &str, typed: &str) -> Value {
        let data = json!({"id": "1", "name": name, "type": 1, "options": [{"name": option, "type": 3, "value": typed, "focused": true}]});
        self.interaction(4, data, user, PUBLIC, None)
    }

    /// A button pressed on a message.
    pub fn press(&mut self, user: &str, message: &str, custom_id: &str) -> Value {
        let posted = self.messages.iter().find(|m| m.id == message).cloned();
        let channel = posted.as_ref().map_or_else(|| PUBLIC.to_owned(), |p| p.channel.clone());
        let data = json!({"custom_id": custom_id, "component_type": 2});
        self.interaction(3, data, user, &channel, posted.as_ref())
    }

    /// A pick in a select on a message.
    pub fn pick(&mut self, user: &str, message: &str, custom_id: &str, values: &[&str]) -> Value {
        let posted = self.messages.iter().find(|m| m.id == message).cloned();
        let channel = posted.as_ref().map_or_else(|| PUBLIC.to_owned(), |p| p.channel.clone());
        let data = json!({"custom_id": custom_id, "component_type": 3, "values": values});
        self.interaction(3, data, user, &channel, posted.as_ref())
    }

    /// A press on what an interaction answered (a setup panel, private: it has no message in a channel).
    pub fn press_answer(&mut self, user: &str, custom_id: &str, values: &[&str]) -> Value {
        let data = if values.is_empty() { json!({"custom_id": custom_id, "component_type": 2}) } else { json!({"custom_id": custom_id, "component_type": 3, "values": values}) };
        self.interaction(3, data, user, PUBLIC, None)
    }

    /// A form sent: its boxes by their custom_id.
    pub fn submit(&mut self, user: &str, custom_id: &str, fields: &[(&str, &str)], message: Option<&str>) -> Value {
        let components: Vec<Value> = fields.iter().map(|(k, v)| json!({"type": 18, "component": {"type": 4, "custom_id": k, "value": v}})).collect();
        let posted = message.and_then(|m| self.messages.iter().find(|p| p.id == m).cloned());
        let channel = posted.as_ref().map_or_else(|| PUBLIC.to_owned(), |p| p.channel.clone());
        self.interaction(5, json!({"custom_id": custom_id, "components": components}), user, &channel, posted.as_ref())
    }

    /// The answer an interaction got.
    pub fn answer_to(&self, interaction: &Value) -> Option<Value> {
        let id = interaction["id"].as_str()?;
        self.interactions.get(id).and_then(|m| m.answer.clone())
    }

    /// Its answer as edited in place since (`webhooks/…/messages/@original`), if it was.
    pub fn original_of(&self, interaction: &Value) -> Option<Value> {
        let id = interaction["id"].as_str()?;
        self.interactions.get(id).and_then(|m| m.original.clone())
    }

    /// Its answer's text (a message's content, a form's title).
    pub fn answer_text(&self, interaction: &Value) -> String {
        self.answer_to(interaction).map(|a| {
            let data = &a["data"];
            data["content"].as_str().or(data["title"].as_str()).map(str::to_owned).unwrap_or_else(|| data.to_string())
        }).unwrap_or_default()
    }

    /// The bot's messages in a channel, not deleted, oldest first.
    pub fn in_channel(&self, channel: &str) -> Vec<&Posted> {
        self.messages.iter().filter(|m| m.channel == channel && !m.deleted).collect()
    }

    /// A message's text: its content and its first embed's author, title, description and fields.
    pub fn text_of(posted: &Posted) -> String {
        let b = &posted.body;
        let mut out = vec![b["content"].as_str().unwrap_or("").to_owned()];
        if let Some(embed) = b["embeds"].as_array().and_then(|e| e.first()) {
            for key in ["title", "description"] {
                out.push(embed[key].as_str().unwrap_or("").to_owned());
            }
            out.push(embed["author"]["name"].as_str().unwrap_or("").to_owned());
            out.push(embed["footer"]["text"].as_str().unwrap_or("").to_owned());
            for f in embed["fields"].as_array().cloned().unwrap_or_default() {
                out.push(format!("{}: {}", f["name"].as_str().unwrap_or(""), f["value"].as_str().unwrap_or("")));
            }
        }
        out.join("\n")
    }

    /// The labels of a message's buttons.
    pub fn buttons_of(posted: &Posted) -> Vec<String> {
        posted.body["components"]
            .as_array()
            .map(|rows| rows.iter().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["custom_id"].as_str().map(|id| id.rsplit(':').next().unwrap_or("").to_owned())).collect())
            .unwrap_or_default()
    }
}
