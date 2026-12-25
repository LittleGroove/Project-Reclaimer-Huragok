//! What Discord says is true right now: the bot, its application (the portal's switches), its one Discord (D6), the
//! roles and channels there, and what the bot and @everyone may do in each channel, worked out as Discord's documents
//! say (the Python version's `facts.py`).
//!
//! It's kept from the gateway: `READY`, `GUILD_CREATE` (the channels, the roles, the bot itself) and each channel,
//! role and member change, so a burst of changes (a category dragged, permissions ticked one at a time) costs no
//! request at all (X7: the Python version read Discord 7 times on every such event). The application, for the
//! portal's switches, is read once before signing in, through the outbox.

use std::collections::BTreeMap;

use crate::model::{Channel, Guild, Member, Role, User};

/// Every permission.
pub const ALL: u64 = u64::MAX;

/// What a bot can be allowed to do, by the names the bot uses (Discord's bits).
pub mod bits {
    /// Kick Members.
    pub const KICK: u64 = 1 << 1;
    /// Ban Members.
    pub const BAN: u64 = 1 << 2;
    /// Administrator.
    pub const ADMINISTRATOR: u64 = 1 << 3;
    /// Manage Channels.
    pub const MANAGE_CHANNELS: u64 = 1 << 4;
    /// Manage Server.
    pub const MANAGE_GUILD: u64 = 1 << 5;
    /// View Channel.
    pub const VIEW: u64 = 1 << 10;
    /// Send Messages.
    pub const SEND: u64 = 1 << 11;
    /// Manage Messages.
    pub const MANAGE_MESSAGES: u64 = 1 << 13;
    /// Embed Links.
    pub const EMBED: u64 = 1 << 14;
    /// Attach Files.
    pub const ATTACH: u64 = 1 << 15;
    /// Read Message History.
    pub const HISTORY: u64 = 1 << 16;
    /// Manage Roles.
    pub const MANAGE_ROLES: u64 = 1 << 28;
    /// Manage Threads.
    pub const MANAGE_THREADS: u64 = 1 << 34;
    /// Create Public Threads.
    pub const CREATE_THREADS: u64 = 1 << 35;
    /// Create Private Threads.
    pub const CREATE_PRIVATE_THREADS: u64 = 1 << 36;
    /// Send Messages in Threads.
    pub const SEND_IN_THREADS: u64 = 1 << 38;
    /// Timeout Members.
    pub const MODERATE: u64 = 1 << 40;
    /// Pin Messages.
    pub const PIN: u64 = 1 << 51;
}

/// Each permission's name as the portal and the role settings show it.
pub const NAMES: [(u64, &str); 17] = [
    (bits::KICK, "Kick Members"),
    (bits::BAN, "Ban Members"),
    (bits::ADMINISTRATOR, "Administrator"),
    (bits::MANAGE_CHANNELS, "Manage Channels"),
    (bits::MANAGE_GUILD, "Manage Server"),
    (bits::VIEW, "View Channel"),
    (bits::SEND, "Send Messages"),
    (bits::MANAGE_MESSAGES, "Manage Messages"),
    (bits::EMBED, "Embed Links"),
    (bits::ATTACH, "Attach Files"),
    (bits::HISTORY, "Read Message History"),
    (bits::MANAGE_ROLES, "Manage Roles"),
    (bits::MANAGE_THREADS, "Manage Threads"),
    (bits::CREATE_THREADS, "Create Public Threads"),
    (bits::CREATE_PRIVATE_THREADS, "Create Private Threads"),
    (bits::SEND_IN_THREADS, "Send Messages in Threads"),
    (bits::PIN, "Pin Messages"),
];

/// The application's flags for the portal's privileged switches (both the verified and the limited bit).
pub const MESSAGE_CONTENT: u64 = (1 << 18) | (1 << 19);
/// Server Members Intent.
pub const MEMBERS: u64 = (1 << 14) | (1 << 15);

/// Where a message can go: text, announcement, forum, media.
pub const TEXT_KINDS: [u8; 4] = [0, 5, 15, 16];
/// A category.
pub const CATEGORY: u8 = 4;

fn number(text: &str) -> u64 {
    text.trim().parse().unwrap_or(0)
}

/// What's known.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The bot.
    pub user: Option<User>,
    /// Its application's ID.
    pub application: String,
    /// Its application's flags: the portal's switches. `None` until read.
    pub flags: Option<u64>,
    /// Anyone can invite it to their own Discord (the portal's Public Bot).
    pub bot_public: bool,
    /// Every Discord it's in (id, name).
    pub guilds: BTreeMap<String, String>,
    /// The one it works in, once it's seen there.
    pub guild: Option<Guild>,
    /// Its roles, by ID.
    pub roles: BTreeMap<String, Role>,
    /// Its channels (and threads the bot can see), by ID.
    pub channels: BTreeMap<String, Channel>,
    /// The bot, in that Discord.
    pub member: Option<Member>,
}

impl Facts {
    /// Whether the developer portal lets the bot have this privileged intent.
    pub fn intent_on(&self, flag: u64) -> bool {
        self.flags.is_some_and(|f| f & flag != 0)
    }

    /// The bot's ID.
    pub fn bot_id(&self) -> String {
        self.user.as_ref().map(|u| u.id.clone()).unwrap_or_default()
    }

    /// A Discord's channels, roles and the bot, from its `GUILD_CREATE`, when it's the one the bot works in.
    pub fn guild_created(&mut self, guild: Guild, wanted: &str) {
        if guild.unavailable == Some(true) {
            return;
        }
        self.guilds.insert(guild.id.clone(), guild.name.clone());
        if guild.id != wanted {
            return;
        }
        let bot = self.bot_id();
        self.roles = guild.roles.iter().map(|r| (r.id.clone(), r.clone())).collect();
        self.channels = guild.channels.iter().chain(guild.threads.iter()).map(|c| (c.id.clone(), c.clone())).collect();
        if let Some(me) = guild.members.iter().find(|m| m.id() == bot) {
            self.member = Some(me.clone());
        }
        self.guild = Some(Guild { roles: Vec::new(), channels: Vec::new(), threads: Vec::new(), members: Vec::new(), ..guild });
    }

    /// A Discord changed (`GUILD_UPDATE`: its boosts lapsing or growing, a new name or owner): what's kept of it, when
    /// it's the one the bot works in; its roles, channels and the bot kept as their own events keep them.
    pub fn guild_updated(&mut self, guild: Guild) {
        if self.guilds.contains_key(&guild.id) && !guild.name.is_empty() {
            self.guilds.insert(guild.id.clone(), guild.name.clone());
        }
        let Some(kept) = self.guild.as_mut().filter(|g| g.id == guild.id) else { return };
        if !guild.name.is_empty() {
            kept.name = guild.name;
        }
        kept.owner_id = guild.owner_id.or(kept.owner_id.take());
        kept.premium_tier = guild.premium_tier.or(kept.premium_tier);
    }

    /// The bot left a Discord (or was removed: its commands go with it, unsaid).
    pub fn guild_gone(&mut self, id: &str) {
        self.guilds.remove(id);
        if self.guild.as_ref().is_some_and(|g| g.id == id) {
            self.guild = None;
            self.roles.clear();
            self.channels.clear();
            self.member = None;
        }
    }

    /// A channel made or changed.
    pub fn channel(&mut self, channel: Channel) {
        if self.in_guild(channel.guild_id.as_deref()) {
            self.channels.insert(channel.id.clone(), channel);
        }
    }

    /// A channel deleted.
    pub fn channel_gone(&mut self, id: &str) {
        self.channels.remove(id);
    }

    /// A role made or changed.
    pub fn role(&mut self, guild: &str, role: Role) {
        if self.in_guild(Some(guild)) {
            self.roles.insert(role.id.clone(), role);
        }
    }

    /// A role deleted.
    pub fn role_gone(&mut self, id: &str) {
        self.roles.remove(id);
    }

    /// A member changed: only the bot's own roles matter here.
    pub fn member_changed(&mut self, guild: &str, member: Member) {
        if self.in_guild(Some(guild)) && member.id() == self.bot_id() {
            self.member = Some(member);
        }
    }

    fn in_guild(&self, guild: Option<&str>) -> bool {
        match (&self.guild, guild) {
            (Some(ours), Some(given)) => ours.id == given,
            _ => false,
        }
    }

    /// A role by its ID or name (`@Server Admin`, `Server Admin`, any case).
    pub fn find_role(&self, reference: &str) -> Option<&Role> {
        let text = reference.trim();
        if text.is_empty() {
            return None;
        }
        if text.bytes().all(|b| b.is_ascii_digit()) {
            return self.roles.get(text);
        }
        let name = text.trim_start_matches('@').to_lowercase();
        self.roles.values().find(|r| r.name.to_lowercase() == name)
    }

    /// A channel by its ID or name (`#admin-log`, `admin-log`), never a category by name.
    pub fn find_channel(&self, reference: &str) -> Option<&Channel> {
        let text = reference.trim();
        if text.is_empty() {
            return None;
        }
        if text.bytes().all(|b| b.is_ascii_digit()) {
            return self.channels.get(text);
        }
        let name = text.trim_start_matches('#').to_lowercase();
        self.channels.values().find(|c| c.kind != CATEGORY && c.name.as_deref().is_some_and(|n| n.to_lowercase() == name))
    }

    /// Channels a message can go to, in Discord's order: each category's together, those in none first.
    pub fn message_channels(&self) -> Vec<&Channel> {
        let mut found: Vec<&Channel> = self.channels.values().filter(|c| TEXT_KINDS.contains(&c.kind)).collect();
        found.sort_by_key(|c| {
            let parent = c.parent_id.as_ref().and_then(|p| self.channels.get(p));
            (parent.map_or(0, |p| p.position.unwrap_or(0) + 1), c.position.unwrap_or(0), c.id.parse::<u64>().unwrap_or(0))
        });
        found
    }

    fn everyone(&self) -> u64 {
        self.guild.as_ref().and_then(|g| self.roles.get(&g.id)).map_or(0, |r| number(&r.permissions))
    }

    fn my_roles(&self) -> Vec<String> {
        self.member.as_ref().map(|m| m.roles.clone()).unwrap_or_default()
    }

    /// What the bot may do in the Discord as a whole.
    pub fn base(&self) -> u64 {
        let (Some(guild), Some(_)) = (&self.guild, &self.member) else { return 0 };
        if guild.owner_id.as_deref() == Some(self.bot_id().as_str()) {
            return ALL;
        }
        let mut allowed = self.everyone();
        for role in self.my_roles() {
            if let Some(r) = self.roles.get(&role) {
                allowed |= number(&r.permissions);
            }
        }
        if allowed & bits::ADMINISTRATOR != 0 { ALL } else { allowed }
    }

    /// What the bot may do in this channel: the Discord's, then @everyone's overwrite, its roles', its own. A thread
    /// is its parent's.
    pub fn in_channel(&self, channel: &Channel) -> u64 {
        let channel = if matches!(channel.kind, 10..=12) { channel.parent_id.as_ref().and_then(|p| self.channels.get(p)).unwrap_or(channel) } else { channel };
        let mut allowed = self.base();
        if allowed & bits::ADMINISTRATOR != 0 {
            return ALL;
        }
        let guild = self.guild.as_ref().map(|g| g.id.clone()).unwrap_or_default();
        let find = |id: &str| channel.permission_overwrites.iter().find(|o| o.id == id);
        if let Some(own) = find(&guild) {
            allowed = (allowed & !number(&own.deny)) | number(&own.allow);
        }
        let (mut deny, mut allow) = (0, 0);
        for role in self.my_roles() {
            if let Some(o) = find(&role) {
                deny |= number(&o.deny);
                allow |= number(&o.allow);
            }
        }
        allowed = (allowed & !deny) | allow;
        if let Some(mine) = find(&self.bot_id()) {
            allowed = (allowed & !number(&mine.deny)) | number(&mine.allow);
        }
        allowed
    }

    /// Whether the bot may do this (in a channel, or in the Discord as a whole).
    pub fn has(&self, bit: u64, channel: Option<&Channel>) -> bool {
        let allowed = channel.map_or_else(|| self.base(), |c| self.in_channel(c));
        allowed & bit == bit
    }

    /// Whether a plain member of the Discord can read this channel: what a staff feature must never post in.
    pub fn everyone_reads(&self, channel: &Channel) -> bool {
        self.everyone_can(bits::VIEW, channel)
    }

    /// Whether a plain member can see this channel and do this in it.
    pub fn everyone_can(&self, bit: u64, channel: &Channel) -> bool {
        let mut allowed = self.everyone();
        if allowed & bits::ADMINISTRATOR != 0 {
            return true;
        }
        let guild = self.guild.as_ref().map(|g| g.id.clone()).unwrap_or_default();
        if let Some(o) = channel.permission_overwrites.iter().find(|o| o.id == guild) {
            allowed = (allowed & !number(&o.deny)) | number(&o.allow);
        }
        allowed & bit != 0 && allowed & bits::VIEW != 0
    }

    /// Whether someone with this role (and nothing else) can see this channel and do this in it: the Discord's
    /// @everyone, the role's own, then the channel's overwrites for @everyone and for the role.
    pub fn role_can(&self, role: &str, bit: u64, channel: &Channel) -> bool {
        let mut allowed = self.everyone() | self.roles.get(role).map_or(0, |r| number(&r.permissions));
        if allowed & bits::ADMINISTRATOR != 0 {
            return true;
        }
        let guild = self.guild.as_ref().map(|g| g.id.clone()).unwrap_or_default();
        for id in [guild.as_str(), role] {
            if let Some(o) = channel.permission_overwrites.iter().find(|o| o.id == id) {
                allowed = (allowed & !number(&o.deny)) | number(&o.allow);
            }
        }
        allowed & bit == bit && allowed & bits::VIEW != 0
    }

    /// Whether the bot's own roles hold Administrator: more than it needs, as it can then do anything anywhere.
    pub fn bot_is_administrator(&self) -> bool {
        self.my_roles().iter().filter_map(|r| self.roles.get(r)).any(|r| number(&r.permissions) & bits::ADMINISTRATOR != 0)
    }

    /// The bot's highest role's place: it can only give and take roles below it.
    pub fn top_position(&self) -> i64 {
        self.my_roles().iter().filter_map(|r| self.roles.get(r)).map(|r| r.position).max().unwrap_or(0)
    }

    /// The permissions it lacks of `wanted`, in the Discord as a whole, by name.
    pub fn lacks(&self, wanted: u64, channel: Option<&Channel>) -> Vec<&'static str> {
        NAMES.iter().filter(|(bit, _)| wanted & bit != 0 && !self.has(*bit, channel)).map(|(_, name)| *name).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Overwrite;

    fn facts() -> Facts {
        let mut facts = Facts { user: Some(User { id: "2000".into(), ..User::default() }), ..Facts::default() };
        let guild = Guild {
            id: "1000".into(),
            name: "Test".into(),
            owner_id: Some("3000".into()),
            roles: vec![
                Role { id: "1000".into(), name: "@everyone".into(), permissions: ((1u64 << 10) | (1 << 11)).to_string(), position: 0, managed: false },
                Role { id: "5009".into(), name: "Huragok".into(), permissions: ((1u64 << 13) | (1 << 14) | (1 << 28)).to_string(), position: 4, managed: true },
                Role { id: "5002".into(), name: "SPR-Mod".into(), permissions: "0".into(), position: 2, managed: false },
            ],
            channels: vec![
                Channel {
                    id: "4001".into(),
                    name: Some("admin-log".into()),
                    kind: 0,
                    permission_overwrites: vec![
                        Overwrite { id: "1000".into(), kind: 0, allow: "0".into(), deny: (1u64 << 10).to_string() },
                        Overwrite { id: "5009".into(), kind: 0, allow: (1u64 << 10).to_string(), deny: "0".into() },
                    ],
                    ..Channel::default()
                },
                Channel { id: "4002".into(), name: Some("servers".into()), kind: 0, ..Channel::default() },
            ],
            members: vec![Member { user: Some(User { id: "2000".into(), ..User::default() }), roles: vec!["5009".into()], ..Member::default() }],
            ..Guild::default()
        };
        facts.guild_created(guild, "1000");
        facts
    }

    #[test]
    fn what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does() {
        let facts = facts();
        let staff = facts.find_channel("#admin-log").unwrap().clone();
        let public = facts.find_channel("servers").unwrap().clone();
        assert!(!facts.everyone_reads(&staff), "@everyone is denied View there");
        assert!(facts.everyone_reads(&public));
        assert!(facts.has(bits::VIEW | bits::SEND, Some(&staff)), "its role is allowed back in");
        assert!(facts.has(bits::MANAGE_ROLES, None));
        assert_eq!(facts.lacks(bits::MANAGE_ROLES | bits::MANAGE_THREADS, None), vec!["Manage Threads"]);
        assert_eq!(facts.find_role("@spr-mod").map(|r| r.id.as_str()), Some("5002"));
        assert_eq!(facts.top_position(), 4);
    }

    #[test]
    fn another_discords_news_changes_nothing_here_and_leaving_forgets_it_all() {
        let mut facts = facts();
        facts.channel(Channel { id: "9".into(), name: Some("elsewhere".into()), guild_id: Some("77".into()), ..Channel::default() });
        assert!(facts.find_channel("9").is_none());
        facts.guild_gone("1000");
        assert!(facts.guild.is_none() && facts.channels.is_empty());
    }
}
