//! What the host wants of the bot: the `settings` rows of scope `discord` (05), over the defaults in code
//! (`defaults.json`, the Python version's `templates/discord.toml` with what the redesign dropped taken out), and the
//! message kinds (`discord_kinds`), one row each, over their defaults. The GUI and the setup panels (D3) are two
//! editors of these same rows; the Python exporter writes them from `discord.toml` (`rustdb.py`).
//!
//! A row is `table.key` (`tickets.when_closed`, `feed.alerts.repeat_minutes`, `channels.staff`) and a JSON value, as
//! the exporter writes it. Only what differs from the defaults is stored. As in the Python version: a key this version
//! doesn't know is only a problem said (a later version's row still works here), a value of the wrong kind falls back
//! to its default with a problem said, a choice that isn't one of its words is its default, and no timer goes under
//! Discord's floor. A table the defaults leave empty (`text`, `notes.flags`, `status.board.join_address`) is the
//! host's own, taken whole.
//!
//! What's gone with the redesign: `mode = "webhook"` (D1: posts go through the bot alone), every `webhook` address
//! (they're secrets, and unused), `[feeds] also`, the typed console (D4), and the token in a setting (it's the secret
//! `discord_token`).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// The defaults, as the template had them.
const DEFAULTS: &str = include_str!("defaults.json");

/// What a message becomes, by the channel it goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One incident, one card, for staff to act on (`staff`, `reports`, `appeals`, `alerts`).
    Ticket,
    /// The record (`logs`, `huragok-logs`): a card filed away when it's about a player, else one line.
    Log,
    /// Anywhere else: a post.
    Post,
}

impl Shape {
    /// The word a kind's `shape` (Python's `as`) is written with.
    pub fn parse(word: &str) -> Option<Shape> {
        match word.trim().to_lowercase().as_str() {
            "ticket" => Some(Shape::Ticket),
            "log" => Some(Shape::Log),
            "post" => Some(Shape::Post),
            _ => None,
        }
    }

    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            Shape::Ticket => "ticket",
            Shape::Log => "log",
            Shape::Post => "post",
        }
    }
}

/// The channels by what happens in them, and what each becomes.
pub const SHAPES: [(&str, Shape); 6] = [
    ("staff", Shape::Ticket),
    ("reports", Shape::Ticket),
    ("appeals", Shape::Ticket),
    ("alerts", Shape::Ticket),
    ("logs", Shape::Log),
    ("huragok-logs", Shape::Log),
];

/// A channel left unset uses another, so a small Discord can run on just staff and logs.
pub const FALLBACKS: [(&str, &str); 4] = [("reports", "staff"), ("appeals", "reports"), ("alerts", "staff"), ("huragok-logs", "logs")];

/// How a message sent to this `[channels]` name looks: its kind, or a post for anything else.
pub fn shape_of(channel: &str) -> Shape {
    let name = channel.trim();
    let name = if name == "public" { "status" } else { name };
    SHAPES.iter().find(|(n, _)| *n == name).map_or(Shape::Post, |(_, shape)| *shape)
}

/// The colour a card is when nothing names one.
pub const DEFAULT_COLOUR: u32 = 0x95A5A6;

/// Floors on every timer: Discord's limits (the Python version's `FLOORS`).
const FLOORS: [(&str, f64); 6] = [
    ("status_seconds", 60.0),
    ("rename_minutes", 5.0),
    ("voice_status_minutes", 1.0),
    ("presence_seconds", 30.0),
    ("profile_minutes", 15.0),
    ("wait_seconds", 5.0),
];
/// Ceilings: `logins_per_day` stays well under the 1,000 a day that resets the token.
const CEILINGS: [(&str, f64); 2] = [("logins_per_day", 900.0), ("wait_seconds", 60.0)];
/// Each feature's own timer, and the `[limits]` value it can't go under.
const TIMERS: [(&str, &str); 7] = [
    ("status.board.update_seconds", "status_seconds"),
    ("status.presence.rotate_seconds", "presence_seconds"),
    ("status.bio.update_minutes", "profile_minutes"),
    ("status.nickname.update_minutes", "profile_minutes"),
    ("status.channel_names.update_minutes", "rename_minutes"),
    ("status.topics.update_minutes", "rename_minutes"),
    ("status.voice_status.update_minutes", "voice_status_minutes"),
];

/// Ranks a staff setting can name.
pub const STAFF_RANKS: [&str; 3] = ["moderator", "admin", "faculty"];
/// One thing out of a few: a wrong one is its default, so it can't be read as something it isn't (a rank nobody has,
/// or one everyone does).
const CHOICES: [(&str, &[&str]); 14] = [
    ("mode", &["off", "bot"]),
    ("voice", &["lore", "plain"]),
    ("tickets.when_closed", &["move", "stay", "thread"]),
    ("commands.staff_permission", &["", "manage_messages", "kick_members", "ban_members", "moderate_members", "manage_guild", "manage_roles", "administrator"]),
    ("ranks.discord_administrators", &["nothing", "moderator", "admin"]),
    ("ranks.faculty_in_game", &["faculty", "admin"]),
    ("feeds.style", &["card", "compact"]),
    ("status.board.layout", &["per-server", "one"]),
    ("status.board.player_list", &["names", "off"]),
    ("status.presence.activity", &["playing", "listening", "watching", "competing", "custom"]),
    ("status.presence.dot", &["health", "online"]),
    ("appeals.tell_outcome", &["dm", "no"]),
    ("reports.tell_reporter", &["acted", "all", "no"]),
    ("link.unlink", &["self", "staff"]),
];
/// The lists whose items have to be words the code knows.
const BUTTONS: &[&str] = &["mute", "kick", "ban", "strike", "warn", "whois", "said", "note"];
const NAMES: [(&str, &[&str]); 7] = [
    ("tickets.buttons", BUTTONS),
    ("reports.buttons", BUTTONS),
    ("appeals.buttons", &["lift", "shorten", "deny", "close"]),
    ("reports.from", &["game", "discord"]),
    ("appeals.for", &["ban", "kick", "mute"]),
    ("commands.power_buttons", &["start", "stop", "restart", "restart-after-game", "restart-when-empty", "cancel", "updates"]),
    ("feed.moderation.sources", &["*", "!", "/", "vergil", "vote", "console", "window", "discord", "huragok", "rule"]),
];
/// Keys that were settings in the Python version and aren't here, said once each (nothing reads them).
const GONE: [(&str, &str); 11] = [
    ("token", "the bot's token is the secret discord_token now"),
    ("token_variable", "the bot's token is the secret discord_token now"),
    ("console", "the typed console is a read-only feed channel per server now (D4)"),
    ("channels.console", "the typed console is a read-only feed channel per server now (D4)"),
    ("feeds.also", "copies to a partner's Discord went with webhooks (D1)"),
    ("personas.voice", "posts go through the bot alone (D1)"),
    ("feed.content", "Huragok manages no Workshop content any more (B5): nothing posts there"),
    ("tickets.close_rank", "who closes a ticket is /ticket-close's rank among the commands' ranks now (huragok commands, the window, /huragok setup)"),
    ("commands.power_rank", "each of /server's buttons has its own rank among the commands' ranks now (/server-start, /server-stop, /server-restart, /server-calloff)"),
    (
        "server_feeds.medals",
        "medals go in each game's kill feed now, by the kill that earned them (its Carnage Report's file), not as lines in the feed channels",
    ),
    (
        "feed.calls.words",
        "the bot's keyword calls are retired: Vergil's findings read calls for staff from chat by a sentence's shape (the findings feed), so a word list would post the same call twice",
    ),
];

/// One message kind's line (`discord_kinds`, over its default in `defaults.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    /// Where it goes: a `[channels]` name (`staff`), or a channel itself (an ID, `#name`).
    pub channel: String,
    /// Its colour, as a name from `[colours]` or `#RRGGBB`; `None` for the default.
    pub colour: Option<String>,
    /// Roles to ping when it's posted: IDs or `@names`.
    pub ping: Vec<String>,
    /// Posted without a notification.
    pub silent: bool,
    /// Posted at all.
    pub post: bool,
    /// The post goes after this many seconds.
    pub remove_after: Option<i64>,
    /// A ticket nobody's touched finishes itself after this many seconds.
    pub stale_after: Option<i64>,
    /// Where a ticket of this kind goes when it's finished: `stay`, `thread`, a channel; `None`: `[tickets] when_closed`.
    pub closes_to: Option<String>,
    /// Which part speaks for it (its embed's author line, D2); `None`: its feed's.
    pub part: Option<lore::Part>,
    /// What it is wherever it's sent (Python's `as`); `None`: the channel decides.
    pub shape: Option<Shape>,
}

/// A `discord_kinds` row as it's read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KindRow {
    /// The kind (`alerts-crashed`).
    pub kind: String,
    /// Its fields; `None` is its default.
    pub channel: Option<String>,
    /// `#RRGGBB` or a colour's name.
    pub colour: Option<String>,
    /// JSON: a list of roles.
    pub ping: Option<String>,
    /// 0 or 1.
    pub silent: Option<i64>,
    /// 0 or 1.
    pub post: Option<i64>,
    /// Seconds.
    pub remove_after: Option<i64>,
    /// Seconds.
    pub stale_after: Option<i64>,
    /// `stay`, `thread`, a channel.
    pub closes_to: Option<String>,
    /// `HRGK`, `SUPT`, `VRGL`.
    pub part: Option<String>,
    /// `ticket`, `log`, `post`.
    pub shape: Option<String>,
}

/// The settings in force.
#[derive(Clone, Debug)]
pub struct Settings {
    tree: Value,
    kinds: BTreeMap<String, Kind>,
    /// What's wrong with what's stored, in the host's words: each value that couldn't be used, and what's used.
    pub problems: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::read(&[], &[])
    }
}

fn defaults() -> (Value, Map<String, Value>) {
    let all: Value = serde_json::from_str(DEFAULTS).expect("defaults.json is the crate's own");
    let settings = all.get("settings").cloned().unwrap_or(Value::Null);
    let messages = all.get("messages").and_then(Value::as_object).cloned().unwrap_or_default();
    (settings, messages)
}

/// What kind of value it is, in words.
fn kind_word(value: &Value) -> &'static str {
    match value {
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "a table",
        Value::Null => "nothing",
    }
}

fn same_kind(default: &Value, value: &Value, key: &str) -> bool {
    if matches!(key, "ping" | "thread_role" | "servers") {
        return matches!(value, Value::String(_) | Value::Array(_));
    }
    matches!(
        (default, value),
        (Value::Bool(_), Value::Bool(_))
            | (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_))
            | (Value::Array(_), Value::Array(_))
            | (Value::Object(_), Value::Object(_))
    )
}

/// A colour's number: a name from `colours`, or `#RRGGBB`.
pub fn colour_of(colours: &Map<String, Value>, name: &str) -> Option<u32> {
    let text = colours.get(name).and_then(Value::as_str).unwrap_or(name).trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
}

fn parse_part(text: &str) -> Option<lore::Part> {
    match text.trim().to_lowercase().as_str() {
        "hrgk" | "huragok" => Some(lore::Part::Huragok),
        "supt" | "superintendent" => Some(lore::Part::Superintendent),
        "vrgl" | "vergil" => Some(lore::Part::Vergil),
        _ => None,
    }
}

/// The roles a line pings, from what's stored: one, or a list.
pub fn pings_of(value: &Value) -> Vec<String> {
    let list: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let text = match item {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

fn line_of(default: &Value) -> Kind {
    let text = |key: &str| default.get(key).and_then(Value::as_str).map(str::to_owned);
    let number = |key: &str| default.get(key).and_then(Value::as_f64);
    Kind {
        channel: text("channel").unwrap_or_default(),
        colour: text("colour").filter(|c| !c.is_empty()),
        ping: default.get("ping").map(pings_of).unwrap_or_default(),
        silent: default.get("silent").and_then(Value::as_bool).unwrap_or(true),
        post: default.get("post").and_then(Value::as_bool).unwrap_or(true),
        remove_after: number("remove_after_minutes").map(|m| (m * 60.0) as i64),
        stale_after: number("stale_after_hours").map(|h| (h * 3600.0) as i64),
        closes_to: text("closes_to"),
        part: None,
        shape: text("as").and_then(|s| Shape::parse(&s)),
    }
}

impl Settings {
    /// The settings from what's stored: the `discord` scope's rows (`table.key`, JSON) and the kinds' rows.
    pub fn read(rows: &[(String, String)], kind_rows: &[KindRow]) -> Settings {
        let (mut tree, messages) = defaults();
        let mut problems = Vec::new();
        let console = retired_console(rows);
        for (key, text) in rows {
            let value: Value = match serde_json::from_str(text) {
                Ok(value) => value,
                Err(_) => {
                    problems.push(format!("the Discord setting {key} isn't JSON; its default is used"));
                    continue;
                }
            };
            // Nothing points at the Python version's console channel (D22), whatever the exporter brought over
            if key.ends_with("channel")
                && !key.starts_with("console.")
                && let Some(channel) = value.as_str().filter(|channel| console.contains(&console_key(channel)))
            {
                problems.push(format!(
                    "the Discord setting {key} named the Python version's console channel ({}), which is retired: its default is used",
                    channel.trim()
                ));
                continue;
            }
            apply(&mut tree, key, value, &mut problems);
        }
        if tree.get("mode").and_then(Value::as_str) == Some("webhook") {
            problems.push("mode was \"webhook\": posts go through the bot alone now (D1), so it's off until it's set to bot".to_owned());
            tree["mode"] = json!("off");
        }
        check(&mut tree, &mut problems);
        let mut kinds: BTreeMap<String, Kind> = messages.iter().map(|(kind, line)| (kind.clone(), line_of(line))).collect();
        let colours = tree.get("colours").and_then(Value::as_object).cloned().unwrap_or_default();
        for row in kind_rows {
            let line = kinds.entry(row.kind.clone()).or_insert_with(|| line_of(&Value::Null));
            if let Some(channel) = &row.channel {
                if console.contains(&console_key(channel)) {
                    // The Python version's console (D4 retired it; D22: nothing posts there by default)
                    problems.push(format!(
                        "message {}: its channel was the Python version's console ({}), which is retired: it goes to {} instead",
                        row.kind,
                        channel.trim(),
                        if line.channel.is_empty() { "nowhere until one is picked".to_owned() } else { line.channel.clone() }
                    ));
                } else {
                    line.channel = channel.clone();
                }
            }
            if let Some(colour) = &row.colour {
                if colour_of(&colours, colour).is_some() {
                    line.colour = Some(colour.clone());
                } else {
                    problems.push(format!("message {}: there's no colour '{colour}': a name from colours, or \"#RRGGBB\"", row.kind));
                }
            }
            if let Some(ping) = &row.ping {
                line.ping = serde_json::from_str::<Value>(ping).map(|v| pings_of(&v)).unwrap_or_else(|_| pings_of(&json!(ping)));
            }
            if let Some(silent) = row.silent {
                line.silent = silent != 0;
            }
            if let Some(post) = row.post {
                line.post = post != 0;
            }
            if row.remove_after.is_some() {
                line.remove_after = row.remove_after.filter(|s| *s > 0);
            }
            if row.stale_after.is_some() {
                line.stale_after = row.stale_after;
            }
            if let Some(to) = &row.closes_to {
                line.closes_to = Some(to.clone()).filter(|t| !t.trim().is_empty());
            }
            if let Some(part) = &row.part {
                line.part = parse_part(part);
            }
            if let Some(shape) = &row.shape {
                line.shape = Shape::parse(shape);
            }
        }
        Settings { tree, kinds, problems }
    }

    /// Reads them from the database (a failed read is the defaults, said).
    pub fn load(conn: &db::rusqlite::Connection) -> Settings {
        let rows = conn
            .prepare("SELECT key, value FROM settings WHERE scope = 'discord'")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<(String, String)>, _>>());
        let kinds = conn
            .prepare(
                "SELECT kind, channel, colour, ping, silent, post, remove_after, stale_after, closes_to, part, shape FROM discord_kinds",
            )
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok(KindRow {
                        kind: r.get(0)?,
                        channel: r.get(1)?,
                        colour: r.get(2)?,
                        ping: r.get(3)?,
                        silent: r.get(4)?,
                        post: r.get(5)?,
                        remove_after: r.get(6)?,
                        stale_after: r.get(7)?,
                        closes_to: r.get(8)?,
                        part: r.get(9)?,
                        shape: r.get(10)?,
                    })
                })?
                .collect::<Result<Vec<KindRow>, _>>()
            });
        match (rows, kinds) {
            (Ok(rows), Ok(kinds)) => Settings::read(&rows, &kinds),
            (Err(error), _) | (_, Err(error)) => {
                let mut settings = Settings::default();
                settings.problems.push(format!("couldn't read the Discord settings ({error}); the defaults are used"));
                settings
            }
        }
    }

    /// A value by its path (`tickets.when_closed`); `Null` for one that isn't there.
    pub fn get(&self, path: &str) -> &Value {
        let mut at = &self.tree;
        for part in path.split('.') {
            match at.get(part) {
                Some(next) => at = next,
                None => return &Value::Null,
            }
        }
        at
    }

    /// Text.
    pub fn text(&self, path: &str) -> String {
        match self.get(path) {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    }

    /// True or false.
    pub fn on(&self, path: &str) -> bool {
        self.get(path).as_bool().unwrap_or(false)
    }

    /// A number (0 for none).
    pub fn number(&self, path: &str) -> f64 {
        self.get(path).as_f64().filter(|n| n.is_finite()).unwrap_or(0.0)
    }

    /// A list of words (one word is a list of one).
    pub fn list(&self, path: &str) -> Vec<String> {
        pings_of(self.get(path))
    }

    /// A table.
    pub fn table(&self, path: &str) -> Map<String, Value> {
        self.get(path).as_object().cloned().unwrap_or_default()
    }

    /// A feed's settings: `[feeds]`, under its own `[feed.<name>]`.
    pub fn feed(&self, name: &str) -> Map<String, Value> {
        let mut merged = self.table("feeds");
        merged.extend(self.table(&format!("feed.{name}")));
        merged
    }

    /// Whether a feed is switched on.
    pub fn feed_on(&self, name: &str) -> bool {
        self.on(&format!("feed.{name}.enabled"))
    }

    /// `off` or `bot`.
    pub fn mode(&self) -> String {
        self.text("mode")
    }

    /// The one Discord the bot works in (D6); empty until it's claimed or picked.
    pub fn guild(&self) -> String {
        self.text("guild")
    }

    /// What a feature's `channel` means: the `[channels]` name's value (or the one it falls back on), or the channel
    /// itself (an ID, `#name`).
    pub fn channel_ref(&self, value: &str) -> String {
        let reference = value.trim();
        let reference = if reference == "public" { "status" } else { reference };
        let channels = self.table("channels");
        match channels.get(reference) {
            None => reference.to_owned(),
            Some(named) => {
                let named = match named {
                    Value::String(s) => s.trim().to_owned(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                if named.is_empty() {
                    FALLBACKS.iter().find(|(n, _)| *n == reference).map(|(_, to)| self.channel_ref(to)).unwrap_or_default()
                } else {
                    named
                }
            }
        }
    }

    /// A colour's number: a name from `[colours]`, or `#RRGGBB`; the default colour otherwise.
    pub fn colour(&self, name: &str) -> u32 {
        colour_of(&self.table("colours"), name).unwrap_or(DEFAULT_COLOUR)
    }

    /// One kind's line (a kind nobody knows: a post that goes nowhere).
    pub fn kind(&self, kind: &str) -> Kind {
        self.kinds.get(kind).cloned().unwrap_or_else(|| line_of(&Value::Null))
    }

    /// Every kind, by name.
    pub fn kinds(&self) -> &BTreeMap<String, Kind> {
        &self.kinds
    }

    /// The words of `[limits]`.
    pub fn limit(&self, key: &str) -> f64 {
        self.number(&format!("limits.{key}"))
    }

    /// A hash of what's in force: the commands are registered again when the part of it they're built from changes.
    pub fn tree(&self) -> &Value {
        &self.tree
    }
}

/// A channel as it's compared with the retired console's: an ID as it is, a name without its `#` in any case.
fn console_key(reference: &str) -> String {
    reference.trim().trim_start_matches('#').to_lowercase()
}

/// What the Python version's typed console was (D4 retired it; D22: nothing points a feed there by default): the
/// `[channels]` name `console`, and every channel its rows named for it as the exporter brought them over
/// (`channels.console`, `console.channel`, each of `console.channels`, one per server).
fn retired_console(rows: &[(String, String)]) -> Vec<String> {
    let mut found = vec!["console".to_owned()];
    let mut take = |value: &Value| match value {
        Value::String(text) if !text.trim().is_empty() => found.push(console_key(text)),
        Value::Number(number) => found.push(number.to_string()),
        Value::Object(map) => {
            for value in map.values() {
                if let Some(text) = value.as_str().filter(|text| !text.trim().is_empty()) {
                    found.push(console_key(text));
                }
            }
        }
        _ => {}
    };
    for (key, text) in rows {
        let Ok(value) = serde_json::from_str::<Value>(text) else { continue };
        if key == "channels.console" || key == "console.channel" || key == "console.channels" || key.starts_with("console.channels.") {
            take(&value);
        }
    }
    found
}

/// Tables whose stored value is the whole of them: one taken out stays out.
const OWN_ENTIRELY: [&str; 1] = ["notes.flags"];

/// One row put in its place over the defaults.
fn apply(tree: &mut Value, key: &str, value: Value, problems: &mut Vec<String>) {
    let parts: Vec<&str> = key.split('.').collect();
    if let Some((_, why)) = GONE.iter().find(|(gone, _)| *gone == key || key.starts_with(&format!("{gone}."))) {
        problems.push(format!("the Discord setting {key} is ignored: {why}"));
        return;
    }
    if parts.iter().any(|p| p.contains("webhook")) {
        return; // webhook addresses are secrets, and posts go through the bot alone (D1)
    }
    // Walk the defaults to the key's place
    let mut at: &mut Value = tree;
    for (index, part) in parts.iter().enumerate() {
        let last = index == parts.len() - 1;
        let Some(table) = at.as_object() else {
            problems.push(format!("the Discord setting {key} isn't one this version knows; ignored"));
            return;
        };
        // A table the defaults leave empty (the host's own: [text], notes.flags, join_address) takes any key
        if table.is_empty() {
            set_path(at, &parts[index..], value);
            return;
        }
        if !table.contains_key(*part) {
            // A feed's block can set anything [feeds] sets for them all, as the same kind of value
            if parts.len() == 3 && parts[0] == "feed" && last {
                let shared = default_of(&format!("feeds.{part}"));
                if !shared.is_null() && !same_kind(&shared, &value, part) {
                    problems.push(format!("the Discord setting {key} should be {}; its default is used", if *part == "servers" { "text or a list" } else { kind_word(&shared) }));
                    return;
                }
                if let Some(table) = at.as_object_mut() {
                    table.insert((*part).to_owned(), value);
                }
            } else if parts.first() != Some(&"messages") {
                // (the kinds are discord_kinds' rows, not settings)
                problems.push(format!("the Discord setting {key} isn't one this version knows; ignored"));
            }
            return;
        }
        let next = at.get_mut(*part).expect("checked");
        if last {
            let value = match (&*next, value) {
                (Value::String(_), Value::Number(n)) => Value::String(n.to_string()), // an ID written without quotes
                (_, value) => value,
            };
            if !same_kind(next, &value, part) {
                problems.push(format!("the Discord setting {key} should be {}; its default is used", kind_word(next)));
                return;
            }
            if let (Value::Object(default), Value::Object(given)) = (&mut *next, &value)
                && !default.is_empty()
                && !OWN_ENTIRELY.contains(&key)
            {
                for (k, v) in given {
                    default.insert(k.clone(), v.clone());
                }
                return;
            }
            *next = value;
            return;
        }
        at = next;
    }
}

fn set_path(at: &mut Value, parts: &[&str], value: Value) {
    if parts.len() == 1 {
        if let Value::Object(table) = at {
            table.insert(parts[0].to_owned(), value);
        }
        return;
    }
    if let Value::Object(table) = at {
        let next = table.entry(parts[0].to_owned()).or_insert_with(|| Value::Object(Map::new()));
        set_path(next, &parts[1..], value);
    }
}

fn get_mut<'a>(tree: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    let mut at = tree;
    for part in path.split('.') {
        at = at.get_mut(part)?;
    }
    Some(at)
}

fn default_of(path: &str) -> Value {
    let (tree, _) = defaults();
    let mut at = &tree;
    for part in path.split('.') {
        match at.get(part) {
            Some(next) => at = next,
            None => return Value::Null,
        }
    }
    at.clone()
}

/// What needs more than its kind: choices, known words in lists, the limits, a guild's ID.
fn check(tree: &mut Value, problems: &mut Vec<String>) {
    for (path, known) in CHOICES {
        if let Some(value) = get_mut(tree, path) {
            let word = value.as_str().unwrap_or("").to_owned();
            if !known.contains(&word.as_str()) {
                let usual = default_of(path);
                problems.push(format!(
                    "the Discord setting {path} can't be \"{word}\": it's one of {}. \"{}\" is used",
                    known.iter().map(|k| if k.is_empty() { "empty" } else { k }).collect::<Vec<_>>().join(", "),
                    usual.as_str().unwrap_or("")
                ));
                *value = usual;
            }
        }
    }
    for (path, known) in NAMES {
        if let Some(value) = get_mut(tree, path) {
            let items = pings_of(value);
            let wrong: Vec<&String> = items.iter().filter(|i| !known.contains(&i.as_str())).collect();
            if !wrong.is_empty() {
                problems.push(format!(
                    "the Discord setting {path}: {} isn't one of {}, so it's left out",
                    wrong.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(", "),
                    known.join(", ")
                ));
                let kept: Vec<Value> = items.iter().filter(|i| known.contains(&i.as_str())).map(|i| json!(i)).collect();
                *value = if kept.is_empty() { default_of(path) } else { Value::Array(kept) };
            }
        }
    }
    for (key, floor) in FLOORS {
        let path = format!("limits.{key}");
        if let Some(value) = get_mut(tree, &path)
            && value.as_f64().unwrap_or(floor) < floor
        {
            problems.push(format!("the Discord setting {path} can't go under {floor}; {floor} is used"));
            *value = json!(floor);
        }
    }
    for (key, ceiling) in CEILINGS {
        let path = format!("limits.{key}");
        if let Some(value) = get_mut(tree, &path)
            && value.as_f64().unwrap_or(ceiling) > ceiling
        {
            problems.push(format!("the Discord setting {path} can't go over {ceiling}; {ceiling} is used"));
            *value = json!(ceiling);
        }
    }
    for (path, limit) in TIMERS {
        let floor = tree.get("limits").and_then(|l| l.get(limit)).and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(value) = get_mut(tree, path)
            && value.as_f64().unwrap_or(floor) < floor
        {
            problems.push(format!("the Discord setting {path} can't go under {floor} (limits.{limit}); {floor} is used"));
            *value = json!(floor);
        }
    }
    let guild = tree.get("guild").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    if !guild.is_empty() && !guild.bytes().all(|b| b.is_ascii_digit()) {
        // Not said back: a token pasted a line too low would be in the log
        problems.push("the Discord setting guild has to be a Discord's ID: what's there is ignored".to_owned());
        tree["guild"] = json!("");
    }
    // `servers = "Server 1"`, written as "*" is: one server, as a list (audit 2026-11, 6.2), every feed's own too (a
    // feed matched one written as text as nothing at all, so it posted every server's)
    let feeds: Vec<String> = tree.get("feed").and_then(Value::as_object).map(|f| f.keys().map(|k| format!("feed.{k}.servers")).collect()).unwrap_or_default();
    for path in ["feeds.servers".to_owned(), "status.board.servers".to_owned()].into_iter().chain(feeds) {
        if let Some(value) = get_mut(tree, &path)
            && let Value::String(text) = value
            && text.trim() != "*"
        {
            *value = if text.trim().is_empty() { json!("*") } else { json!([text.trim()]) };
        }
    }
    // Seeding's range: two whole numbers, lowest first (written wrong, the bot never seeded and never said why)
    if let Some(seed) = get_mut(tree, "status.seeding.seed_at") {
        let numbers: Vec<u64> = seed.as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let whole = seed.as_array().is_some_and(|a| a.len() == 2 && numbers.len() == 2);
        if !whole || numbers[0] > numbers[1] {
            problems.push("the Discord setting status.seeding.seed_at has to be two whole numbers, lowest first, like [1, 3]; the usual is used".to_owned());
            *seed = default_of("status.seeding.seed_at");
        }
    }
    // A text the host rewords that's none of this version's does nothing: said, so a typo is found
    if let Some(texts) = tree.get("text").and_then(Value::as_object) {
        for key in texts.keys() {
            if !crate::texts::TEXTS.iter().any(|(k, _)| k == key) {
                problems.push(format!("the Discord setting text: {key} isn't a text of this version; it does nothing"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn only_what_differs_is_stored_and_the_defaults_fill_the_rest() {
        let s = Settings::read(&rows(&[("tickets.when_closed", "\"stay\""), ("feed.alerts.repeat_minutes", "10")]), &[]);
        assert_eq!(s.text("tickets.when_closed"), "stay");
        assert_eq!(s.feed("alerts").get("repeat_minutes"), Some(&json!(10)));
        assert_eq!(s.feed("alerts").get("merge_seconds"), Some(&json!(30)), "[feeds] under each feed");
        assert_eq!(s.text("ranks.discord_administrators"), "nothing");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
    }

    #[test]
    fn a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem() {
        let s = Settings::read(&rows(&[("tickets.stale_after_days", "\"two\""), ("tickets.nonsense", "1"), ("ranks.discord_administrators", "\"everyone\"")]), &[]);
        assert_eq!(s.number("tickets.stale_after_days"), 2.0);
        assert_eq!(s.text("ranks.discord_administrators"), "nothing", "a rank nobody has is never read as one");
        assert_eq!(s.problems.len(), 3, "{:?}", s.problems);
    }

    #[test]
    fn the_rank_settings_that_joined_the_commands_ranks_are_only_said() {
        // Decided 3 December 2026: Discord's own commands join the commands' ranks; schema 8 carried them over
        let s = Settings::read(&rows(&[("tickets.close_rank", "\"admin\""), ("commands.power_rank", "\"faculty\"")]), &[]);
        assert!(s.get("tickets.close_rank").is_null() && s.get("commands.power_rank").is_null());
        assert_eq!(s.problems.len(), 2, "{:?}", s.problems);
        assert!(s.problems.iter().any(|p| p.contains("/ticket-close")) && s.problems.iter().any(|p| p.contains("/server-stop")), "{:?}", s.problems);
    }

    #[test]
    fn no_timer_goes_under_discords_floor_and_logins_stay_under_the_token_reset() {
        let s = Settings::read(&rows(&[("limits.status_seconds", "5"), ("status.board.update_seconds", "10"), ("limits.logins_per_day", "5000")]), &[]);
        assert_eq!(s.limit("status_seconds"), 60.0);
        assert_eq!(s.number("status.board.update_seconds"), 60.0);
        assert_eq!(s.limit("logins_per_day"), 900.0);
    }

    #[test]
    fn webhook_mode_and_every_webhook_address_are_gone() {
        let s = Settings::read(&rows(&[("mode", "\"webhook\""), ("feed.alerts.webhook", "\"https://discord.com/api/webhooks/1/x\""), ("token", "\"x\"")]), &[]);
        assert_eq!(s.mode(), "off");
        assert!(s.get("feed.alerts.webhook").is_null());
        assert!(s.problems.iter().any(|p| p.contains("D1")), "{:?}", s.problems);
        assert!(!s.problems.iter().any(|p| p.contains("https")), "an address is never said");
    }

    #[test]
    fn an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs() {
        let s = Settings::read(&rows(&[("channels.staff", "\"111\""), ("channels.logs", "\"222\"")]), &[]);
        assert_eq!(s.channel_ref("alerts"), "111");
        assert_eq!(s.channel_ref("appeals"), "111", "appeals to reports to staff");
        assert_eq!(s.channel_ref("huragok-logs"), "222");
        assert_eq!(s.channel_ref("#elsewhere"), "#elsewhere");
        assert_eq!(shape_of("alerts"), Shape::Ticket);
        assert_eq!(shape_of("huragok-logs"), Shape::Log);
        assert_eq!(shape_of("#elsewhere"), Shape::Post);
    }

    #[test]
    fn a_kinds_row_changes_only_what_it_names() {
        let row = KindRow { kind: "alerts-crashed".into(), ping: Some("[\"@On Call\"]".into()), shape: Some("post".into()), ..KindRow::default() };
        let s = Settings::read(&[], &[row]);
        let line = s.kind("alerts-crashed");
        assert_eq!(line.channel, "alerts");
        assert_eq!(line.colour.as_deref(), Some("red"));
        assert_eq!(line.ping, vec!["@On Call".to_owned()]);
        assert_eq!(line.shape, Some(Shape::Post));
        assert_eq!(s.colour(line.colour.as_deref().unwrap()), 0xE74C3C);
        assert_eq!(s.kind("reports-many").remove_after, Some(3600));
    }

    #[test]
    fn the_hosts_own_tables_are_taken_whole() {
        let s = Settings::read(&rows(&[("text", "{\"ticket.closed\": \"{who} put it to bed\"}"), ("notes.flags", "{\"cheater\": \"red\"}")]), &[]);
        assert_eq!(s.text("text.ticket.closed"), "");
        assert_eq!(s.table("text").get("ticket.closed"), Some(&json!("{who} put it to bed")));
        assert_eq!(s.table("notes.flags").len(), 1, "the host's flags are the whole of them: one taken out stays out");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
    }
}
