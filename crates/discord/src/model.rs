//! What comes in from Discord, read as the bot needs it: the gateway's dispatches and the web API's answers, each
//! field it uses and nothing else, every one optional, so a field Discord adds or leaves out never stops an event
//! (a press must be answered within 3 seconds, whatever else it carries). Discord sends IDs as text.

use serde::Deserialize;
use serde_json::Value;

/// A message's flag: posted silently, nobody's phone buzzing (SUPPRESS_NOTIFICATIONS).
pub const SILENT: u64 = 4096;
/// A message's flag: no previews of the links in it (SUPPRESS_EMBEDS). It hides the message's own embeds too, so only
/// a line of text carries it.
pub const NO_PREVIEWS: u64 = 4;

/// Someone on Discord.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct User {
    /// Their ID.
    #[serde(default)]
    pub id: String,
    /// Their username.
    #[serde(default)]
    pub username: String,
    /// Their display name.
    #[serde(default)]
    pub global_name: Option<String>,
    /// A bot.
    #[serde(default)]
    pub bot: bool,
}

/// Someone in a Discord.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Member {
    /// Who.
    #[serde(default)]
    pub user: Option<User>,
    /// Their nickname here.
    #[serde(default)]
    pub nick: Option<String>,
    /// Their roles' IDs.
    #[serde(default)]
    pub roles: Vec<String>,
    /// What they may do in the channel an interaction came from, as Discord worked it out (text of a number).
    #[serde(default)]
    pub permissions: Option<String>,
    /// Timed out until then (ISO time), if they are.
    #[serde(default)]
    pub communication_disabled_until: Option<String>,
}

impl Member {
    /// Their ID.
    pub fn id(&self) -> String {
        self.user.as_ref().map(|u| u.id.clone()).unwrap_or_default()
    }

    /// How this Discord shows them: their nickname here, else their display name, else their username (staff are
    /// named one way, H5).
    pub fn shown(&self) -> String {
        let user = self.user.clone().unwrap_or_default();
        self.nick.clone().filter(|n| !n.is_empty()).or(user.global_name.filter(|n| !n.is_empty())).unwrap_or(user.username)
    }

    /// Discord's own Administrator permission, in the channel it came from.
    pub fn administrator(&self) -> bool {
        self.permissions.as_deref().and_then(|p| p.parse::<u64>().ok()).is_some_and(|p| p & (1 << 3) != 0)
    }

    /// Whether they have a permission, in the channel it came from.
    pub fn may(&self, bit: u64) -> bool {
        self.permissions.as_deref().and_then(|p| p.parse::<u64>().ok()).is_some_and(|p| p & bit != 0 || p & (1 << 3) != 0)
    }
}

/// A permission overwrite on a channel.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Overwrite {
    /// The role or member.
    #[serde(default)]
    pub id: String,
    /// 0 a role, 1 a member.
    #[serde(default, rename = "type")]
    pub kind: u8,
    /// Allowed.
    #[serde(default)]
    pub allow: String,
    /// Denied.
    #[serde(default)]
    pub deny: String,
}

/// A channel.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Channel {
    /// Its ID.
    #[serde(default)]
    pub id: String,
    /// Its name.
    #[serde(default)]
    pub name: Option<String>,
    /// 0 text, 2 voice, 4 category, 5 announcement, 11 and 12 threads, 15 forum.
    #[serde(default, rename = "type")]
    pub kind: u8,
    /// Its category.
    #[serde(default)]
    pub parent_id: Option<String>,
    /// Its place.
    #[serde(default)]
    pub position: Option<i64>,
    /// Who may do what in it.
    #[serde(default)]
    pub permission_overwrites: Vec<Overwrite>,
    /// The Discord it's in.
    #[serde(default)]
    pub guild_id: Option<String>,
}

/// A role.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Role {
    /// Its ID.
    #[serde(default)]
    pub id: String,
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// What it allows (text of a number).
    #[serde(default)]
    pub permissions: String,
    /// Its place: the bot manages only roles below its own.
    #[serde(default)]
    pub position: i64,
    /// A bot's own role, or an integration's.
    #[serde(default)]
    pub managed: bool,
}

/// A Discord (a guild).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Guild {
    /// Its ID.
    #[serde(default)]
    pub id: String,
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// Its owner.
    #[serde(default)]
    pub owner_id: Option<String>,
    /// Its roles (in GUILD_CREATE).
    #[serde(default)]
    pub roles: Vec<Role>,
    /// Its channels (in GUILD_CREATE).
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// Its threads the bot can see (in GUILD_CREATE).
    #[serde(default)]
    pub threads: Vec<Channel>,
    /// Members (in GUILD_CREATE: the bot itself, at least).
    #[serde(default)]
    pub members: Vec<Member>,
    /// It's having an outage.
    #[serde(default)]
    pub unavailable: Option<bool>,
    /// Its boost tier (0 to 3): what a message may carry in files grows with it.
    #[serde(default)]
    pub premium_tier: Option<u8>,
}

/// A message, as far as the bot reads one.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Message {
    /// Its ID.
    #[serde(default)]
    pub id: String,
    /// Its channel.
    #[serde(default)]
    pub channel_id: String,
    /// Who wrote it.
    #[serde(default)]
    pub author: Option<User>,
    /// What it says (empty without Message Content, for anyone's but the bot's).
    #[serde(default)]
    pub content: String,
    /// Its components, as sent.
    #[serde(default)]
    pub components: Vec<Value>,
}

/// An interaction: a slash command, a press, a pick, a form sent, a name being typed.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Interaction {
    /// Its ID.
    #[serde(default)]
    pub id: String,
    /// The bot's application.
    #[serde(default)]
    pub application_id: String,
    /// 2 a command, 3 a component, 4 autocomplete, 5 a form sent.
    #[serde(default, rename = "type")]
    pub kind: u8,
    /// What it carries.
    #[serde(default)]
    pub data: Value,
    /// Where.
    #[serde(default)]
    pub guild_id: Option<String>,
    /// The channel.
    #[serde(default)]
    pub channel_id: Option<String>,
    /// Who, in a Discord.
    #[serde(default)]
    pub member: Option<Member>,
    /// Who, in a DM.
    #[serde(default)]
    pub user: Option<User>,
    /// For its answer: a secret of a sort (it answers as the bot for 15 minutes), never said.
    #[serde(default)]
    pub token: String,
    /// The message a component is on.
    #[serde(default)]
    pub message: Option<Message>,
}

impl Interaction {
    /// Who, wherever it came from.
    pub fn who(&self) -> Member {
        match (&self.member, &self.user) {
            (Some(member), _) => member.clone(),
            (None, Some(user)) => Member { user: Some(user.clone()), ..Member::default() },
            _ => Member::default(),
        }
    }

    /// A component's or a form's custom_id; a command's name.
    pub fn name(&self) -> String {
        self.data.get("custom_id").or_else(|| self.data.get("name")).and_then(Value::as_str).unwrap_or("").to_owned()
    }

    /// A command's options, flattened: a subcommand's name as `""`, then its options by name.
    pub fn options(&self) -> Vec<(String, Value, bool)> {
        fn walk(options: &[Value], out: &mut Vec<(String, Value, bool)>) {
            for option in options {
                let name = option.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                let kind = option.get("type").and_then(Value::as_u64).unwrap_or(0);
                if kind == 1 || kind == 2 {
                    out.push((String::new(), Value::String(name), false));
                    if let Some(inner) = option.get("options").and_then(Value::as_array) {
                        walk(inner, out);
                    }
                } else {
                    let focused = option.get("focused").and_then(Value::as_bool).unwrap_or(false);
                    out.push((name, option.get("value").cloned().unwrap_or(Value::Null), focused));
                }
            }
        }
        let mut out = Vec::new();
        if let Some(options) = self.data.get("options").and_then(Value::as_array) {
            walk(options, &mut out);
        }
        out
    }

    /// A command option as text ("" when it isn't given).
    pub fn option(&self, name: &str) -> String {
        self.options().into_iter().find(|(n, _, _)| n == name).map_or_else(String::new, |(_, v, _)| match v {
            Value::String(s) => s,
            Value::Null => String::new(),
            other => other.to_string(),
        })
    }

    /// A file sent in a command's option: (its name, size in bytes, kind, Discord's address for it).
    pub fn attachment(&self, name: &str) -> Option<(String, u64, String, String)> {
        let id = self.option(name);
        let file = self.data.get("resolved")?.get("attachments")?.get(&id)?;
        let text = |key: &str| file.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        Some((text("filename"), file.get("size").and_then(Value::as_u64).unwrap_or(0), text("content_type"), text("url")))
    }

    /// The subcommand's name ("" for none).
    pub fn subcommand(&self) -> String {
        self.options().into_iter().find(|(n, _, _)| n.is_empty()).and_then(|(_, v, _)| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    /// The option being typed, for autocomplete: its name and what's typed so far.
    pub fn focused(&self) -> Option<(String, String)> {
        self.options().into_iter().find(|(_, _, f)| *f).map(|(n, v, _)| (n, v.as_str().unwrap_or("").to_owned()))
    }

    /// What was picked in a select.
    pub fn values(&self) -> Vec<String> {
        self.data.get("values").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
    }

    /// A form's boxes, by their custom_id: what was typed, or picked.
    pub fn fields(&self) -> Vec<(String, String)> {
        fn walk(components: &[Value], out: &mut Vec<(String, String)>) {
            for c in components {
                if let Some(inner) = c.get("components").and_then(Value::as_array) {
                    walk(inner, out);
                }
                if let Some(inner) = c.get("component") {
                    walk(std::slice::from_ref(inner), out);
                }
                if let Some(id) = c.get("custom_id").and_then(Value::as_str) {
                    let value = match (c.get("value"), c.get("values")) {
                        (Some(Value::String(v)), _) => v.clone(),
                        (_, Some(Value::Array(vs))) => vs.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
                        _ => continue,
                    };
                    out.push((id.to_owned(), value));
                }
            }
        }
        let mut out = Vec::new();
        if let Some(components) = self.data.get("components").and_then(Value::as_array) {
            walk(components, &mut out);
        }
        out
    }

    /// One of a form's boxes.
    pub fn field(&self, id: &str) -> String {
        self.fields().into_iter().find(|(k, _)| k == id).map(|(_, v)| v).unwrap_or_default()
    }

    /// The message a right-click command was on (its resolved message), as Discord sent it.
    pub fn target_message(&self) -> Option<Message> {
        let target = self.data.get("target_id").and_then(Value::as_str)?;
        let message = self.data.get("resolved")?.get("messages")?.get(target)?;
        serde_json::from_value(message.clone()).ok()
    }
}

/// An ID as text, from a value that may be text or a number.
pub fn id_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// When a snowflake was made: seconds since 1970 (a message's age, for what can still be deleted in bulk).
pub fn made_at(snowflake: &str) -> Option<i64> {
    let number: u64 = snowflake.parse().ok()?;
    Some((((number >> 22) + 1_420_070_400_000) / 1000) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_interaction_reads_whatever_fields_it_carries() {
        let press: Interaction = serde_json::from_value(json!({
            "id": "9", "type": 3, "token": "t", "guild_id": "1000", "channel_id": "4001",
            "member": {"user": {"id": "3000", "username": "alice", "global_name": "Alice"}, "roles": ["5002"], "permissions": "8"},
            "data": {"custom_id": "huragok:t:12:kick", "component_type": 2},
            "something_new": {"a": 1}
        }))
        .unwrap();
        assert_eq!(press.name(), "huragok:t:12:kick");
        assert_eq!(press.who().id(), "3000");
        assert_eq!(press.who().shown(), "Alice");
        assert!(press.who().administrator());
        let command: Interaction = serde_json::from_value(json!({"type": 2, "data": {"name": "huragok", "options": [
            {"name": "claim", "type": 1, "options": [{"name": "code", "type": 3, "value": "ABCD-EFGH"}]}]}})).unwrap();
        assert_eq!(command.subcommand(), "claim");
        assert_eq!(command.option("code"), "ABCD-EFGH");
        let form: Interaction = serde_json::from_value(json!({"type": 5, "data": {"custom_id": "f", "components": [
            {"type": 18, "component": {"type": 4, "custom_id": "why", "value": "spam"}},
            {"type": 1, "components": [{"type": 4, "custom_id": "time", "value": "2h"}]}]}})).unwrap();
        assert_eq!(form.field("why"), "spam");
        assert_eq!(form.field("time"), "2h");
    }

    #[test]
    fn a_snowflake_says_when_it_was_made() {
        assert_eq!(made_at("175928847299117063"), Some(1_462_015_105));
    }
}
