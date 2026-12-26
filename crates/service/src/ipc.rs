//! The local connection (04, A4): the GUI and the commands reach the running service over a named pipe on Windows
//! and a Unix socket elsewhere (`interprocess`), named after the data folder. Only the same user on the same machine
//! can connect: on Unix the socket is in a folder only its owner can enter, with only the owner's permissions. And a
//! command or the window talks only to a service its own user runs: one another account listens on is sent nothing.
//!
//! One request per connection, one JSON line each way. It replaces the Python version's mailbox
//! (`records/requests/`) and `records/live.json`, and keeps what they learned:
//!
//! - **A request nobody waits for any more is never acted on late:** the service looks before it acts, and one
//!   whose command has gone (given up, or killed) is dropped.
//! - **Each request waits as long as its work takes**, and no answer means "it may still be doing it". A restart now
//!   is answered once each server's `dedicated check` is over ([`Request::waits_for_check`], [`RESTART_WAIT`]).

use std::io;
use std::time::Duration;

use interprocess::local_socket::tokio::{Listener, Stream, prelude::*};
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, ListenerOptions, Name};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::places::DataFolder;

/// The longest request line read: anything longer isn't a command's.
pub const LONGEST: u64 = 64 * 1024;
/// How long a command waits for the service to answer (a request answers at once; a stop waits for the service to
/// let go of what it holds).
pub const ANSWER_WAIT: Duration = Duration::from_secs(60);
/// How long a restart now is waited on ([`Request::waits_for_check`]): `dedicated check`'s own limit, then a margin for
/// its answer and the service's tick. Never forever: past it, the command says Huragok didn't answer.
pub const RESTART_WAIT: Duration = Duration::from_secs(superintendent::CHECK_WAIT.as_secs() + 30);

/// What a server request does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Start it.
    Start,
    /// Stop it (with a countdown when players are on, unless `immediate`).
    Stop,
    /// Restart it.
    Restart,
    /// Call off its countdown, or its planned restart.
    Cancel,
}

impl Action {
    /// The command's word.
    pub const fn word(self) -> &'static str {
        match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
            Action::Cancel => "cancel",
        }
    }
}

/// When a restart happens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Now (with a countdown when players are on, unless `immediate`).
    #[default]
    Now,
    /// Once the game being played ends.
    AfterGame,
    /// Once nobody is on.
    WhenEmpty,
}

pub use discord::{View as DiscordView, ViewChannel as DiscordChannel};

/// A secret on its way to the service (the bot's token): never shown, its `Debug` hides it and a request's words never
/// hold it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

/// One request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum Request {
    /// What each server is doing.
    Status,
    /// Huragok closes; the servers keep running (A1).
    Stop,
    /// Who's on: every server, or one by name.
    Players {
        /// The server's name; empty for every server.
        #[serde(default)]
        server: String,
    },
    /// Moderation without the game, as the host: `ban`, `unban`, `kick`, `mute`, `unmute`, `pardon` (let back from a
    /// kick) or `warn`, on every server (C2).
    Moderate {
        /// What: ban, unban, kick, mute, unmute, pardon, warn.
        what: String,
        /// The player: a name (spaces and all), a player ID or its first 8 characters.
        player: String,
        /// For how long: `30m`, `7d`, `perm` (a ban for good; a ban with a time is a kick that long).
        #[serde(default)]
        time: Option<String>,
        /// Why: what the player reads.
        #[serde(default)]
        reason: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
        /// A mute's kind (P15): `voice` or `text`; empty for both.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        kind: String,
        /// A shadow mute: they aren't told, and what they say looks sent to them (P15).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shadow: bool,
    },
    /// A player's strikes; with `clear`, cleared (on one list, or every one).
    Strikes {
        /// The player.
        player: String,
        /// Clear them.
        #[serde(default)]
        clear: bool,
        /// Only this list's.
        #[serde(default)]
        rule: Option<String>,
        /// Why.
        #[serde(default)]
        reason: String,
    },
    /// The live feed (`feed`): the connection stays open, and each update comes as a line of its own.
    Watch {
        /// The server whose console comes too: its name, slug, folder, `#n` or id; none for no console.
        #[serde(default)]
        console: Option<String>,
        /// The last event the watcher has: only those after it come (none: the latest few hundred).
        #[serde(default)]
        after: Option<i64>,
    },
    /// Players seen: by name (now or before), player ID or its start, `#n` (`#n Server`) for whoever is on as that
    /// now; empty for the latest seen.
    Find {
        /// What to look for.
        #[serde(default)]
        text: String,
    },
    /// What the Moderation page lists: the ledger, what's in force, word rules, banned names, findings.
    Moderation,
    /// The Discord bot: where it stands, its Discord, its channels and what's posted where.
    Discord,
    /// A one-time code for `/huragok claim` in Discord: whoever types it there becomes faculty of the bot (15 minutes).
    DiscordClaim,
    /// The bot's token, kept as the secret `discord_token` (empty: forgotten).
    DiscordToken {
        /// The token.
        token: Secret,
    },
    /// The bot switched on or off.
    DiscordSwitch {
        /// On.
        on: bool,
    },
    /// Another window was opened for this data folder: the one already open comes forward.
    Raise,
    /// A warning hidden on a server while what it's about stays the same, and until it clears.
    Dismiss {
        /// The server: its name, slug, folder or `#n`.
        server: String,
        /// The warning's id (`no-console`, `plays-game-skipped:slayer on guardian`).
        warning: String,
    },
    /// Every warning dismissed on a server shown again.
    Undismiss {
        /// The server.
        server: String,
    },
    /// A word rule written whole: a new one (`id` none) or one changed (`huragok rules add|edit`, the Moderation page).
    RuleSave {
        /// The rule's id; none for a new one.
        #[serde(default)]
        id: Option<i64>,
        /// Its name: one short word, kept in lower case.
        name: String,
        /// Its words, one each: `word`, `word*`, `*word*`, `-exception`.
        words: Vec<String>,
        /// Its steps, `mute 1d, shadowmute 1d, kick 1h, ban` (each strike's in turn, the last for every one after it);
        /// `report` (or nothing) for a rule that only reports.
        #[serde(default)]
        steps: String,
        /// Player names are checked against it too.
        #[serde(default)]
        match_names: bool,
    },
    /// A word rule taken off: retired when strikes point at it (never deleted then).
    RuleRetire {
        /// Its name or id.
        rule: String,
    },
    /// A word rule moved one place up or down.
    RuleMove {
        /// Its name or id.
        rule: String,
        /// Up; else down.
        up: bool,
    },
    /// A name banned: whoever uses it is kicked as they join, and whoever's on with it now.
    NameBan {
        /// The name.
        name: String,
        /// A note kept beside it.
        #[serde(default)]
        note: String,
    },
    /// A banned name lifted.
    NameLift {
        /// The name.
        name: String,
        /// The banned name's id (the window's: its lists are cleaned for the screen, so the name it shows may not be
        /// the name as kept, G8); the name is then only what's said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<i64>,
    },
    /// The event rules' editors (E9 stage 6): the rules as they are, or one made, changed, turned on or off, moved,
    /// removed, tried (the dry run) or sent once. The same requests Discord's editor sends; from here it's the host's.
    /// Interval messages are timer rules edited here too (decided 4 December 2026: their own requests,
    /// `MessageSave` and `MessageRemove`, are retired).
    EventRule {
        /// What's asked.
        edit: vergil::RuleEdit,
    },
    /// A player moved to a team, wherever they're on (`!team`, D32): red, blue, green, orange, purple, gold, brown or
    /// pink. The console's answer only says it's on its way; the game says in chat whether it went.
    Team {
        /// The player: a name, a player ID or its start.
        player: String,
        /// The team.
        team: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// Someone let through the VPN block on every server (`!vpnallow`), or their allowance taken back (`!vpnrevoke`):
    /// P12.
    Vpn {
        /// Let through (else revoked).
        allow: bool,
        /// A player (a name, a player ID or its start), an address or a range.
        target: String,
        /// Why, kept beside it.
        #[serde(default)]
        note: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// Why an address can or can't join (P13): which VPN list it's on, if any, on every server whose console is up,
    /// and Huragok's own ban list. Answered once every server has.
    CheckIp {
        /// The address.
        ip: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// Findings marked seen (`!clearfindings`, C7; D35): one by its number, everything about or by a player, or `all`.
    ClearFindings {
        /// A finding's number, a player, or `all`.
        what: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// A server's teams shuffled at random, in even sizes (`!shuffle`, D32): Project Reclaimer's own `shuffle`.
    Shuffle {
        /// The server: its name, slug, folder or `#n`.
        server: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// A server's team balance run once (`!balance`, C2): P19's rules until its teams are even, without turning it on.
    Balance {
        /// The server: its name, slug, folder or `#n`.
        server: String,
        /// Who asks (empty: "Host").
        #[serde(default)]
        by: String,
    },
    /// Every command with who may use it now (D45): Vergil's, built or not, and the bot's while it runs.
    Commands,
    /// Who may use a command (D45, D47): `everyone` to `host`, `off`, or `default` (its own again). From here it's the
    /// host's, who may set any.
    CommandRank {
        /// The command (`kick`, `!kick`).
        command: String,
        /// The rank.
        rank: String,
    },
    /// A player's rank set: player (none), member, probationary, moderator, admin, faculty or host. The local
    /// connection is the only way the host rank is given or taken (D24).
    Rank {
        /// The player: a name, a player ID or its start.
        player: String,
        /// The rank.
        rank: String,
        /// The host said yes to the extra confirm giving faculty or the host asks: without it neither is given.
        #[serde(default)]
        sure: bool,
    },
    /// What's kept on a player beyond their record: their rank, staff's notes and flags.
    Player {
        /// The player: their whole player ID (the window), a name or the start of their ID.
        player: String,
    },
    /// A note on a player.
    Note {
        /// The player: a name, a player ID or its start.
        player: String,
        /// What it says.
        text: String,
    },
    /// A note taken away, by its number.
    NoteRemove {
        /// Its number.
        id: i64,
    },
    /// A flag set on a player (`clear`: taken off).
    Flag {
        /// The player: a name, a player ID or its start.
        player: String,
        /// The flag: one of the bot's (`notes.flags`).
        flag: String,
        /// Why.
        #[serde(default)]
        why: String,
        /// Taken off.
        #[serde(default)]
        clear: bool,
    },
    /// A player put on the keep list team balance never moves (`balance.keep`), or taken off it: a player's card's
    /// "Never moved by team balance" (decided 4 December 2026), the same list the Huragok page types.
    BalanceKeep {
        /// The player: a name, a player ID or its start.
        player: String,
        /// Kept (else taken off).
        keep: bool,
    },
    /// Huragok's own settings the host sees, each with what it means.
    Settings,
    /// One of Huragok's own settings (none: back to its default).
    Setting {
        /// Its key.
        key: String,
        /// Its value as typed (`true`, `04:00`, `300, 60`).
        #[serde(default)]
        value: Option<String>,
    },
    /// One of a server's own settings Huragok keeps: `autostart`, `daily_restart`, `priority` (none: Huragok's).
    ServerSetting {
        /// The server: its name, slug, folder or `#n`.
        server: String,
        /// The setting.
        key: String,
        /// Its value as typed.
        #[serde(default)]
        value: Option<String>,
    },
    /// A server's feed channel in Discord (D22): empty turns it off.
    DiscordFeed {
        /// The server.
        server: String,
        /// The channel: its ID or `#name`.
        #[serde(default)]
        channel: String,
    },
    /// Where a kind of the bot's channel is (`staff`, `logs`…): empty for it to fall back.
    DiscordChannel {
        /// The channel's key.
        key: String,
        /// The channel: its ID or `#name`.
        #[serde(default)]
        channel: String,
    },
    /// Where one kind of message posts: a channel's key (`staff`) or a channel.
    DiscordKind {
        /// The message kind (`alerts-crashed`).
        kind: String,
        /// Where.
        channel: String,
    },
    /// One server, or `all`.
    Server {
        /// What to do.
        action: Action,
        /// Which: its name, slug, folder or `#n`; `all` for every server.
        server: String,
        /// For a restart.
        #[serde(default)]
        when: When,
        /// No countdown for the players.
        #[serde(default)]
        immediate: bool,
        /// What players read.
        #[serde(default)]
        reason: String,
    },
    /// An export of this Huragok (E8): the parts and the secrets picked (by their words: `players`, `token`), into a
    /// file (empty: the data folder; a folder: the export's own name in it).
    Export {
        /// The parts.
        parts: Vec<String>,
        /// The secrets, each picked on its own.
        #[serde(default)]
        secrets: Vec<String>,
        /// Where.
        #[serde(default)]
        to: String,
    },
    /// An export from another Huragok, added to this one's (never wiping it); with `check`, only what it would add.
    Import {
        /// The export's file, as this machine names it.
        file: String,
        /// Only look.
        #[serde(default)]
        check: bool,
        /// The host said yes to the extra confirm an import that gives faculty or the host asks (D24).
        #[serde(default)]
        sure: bool,
        /// Only these of the export's parts, by their words (none: every one in it).
        #[serde(default)]
        parts: Vec<String>,
        /// The host said yes, twice, to Discord's part coming into a Huragok that has Discord tickets of its own
        /// (D26: it comes only into a fresh one otherwise).
        #[serde(default)]
        discord_anyway: bool,
    },
    /// Clean up (X8): what Huragok made and no longer needs, and, named by key, what the host picked removed.
    Cleanup {
        /// The keys picked; none: only look.
        #[serde(default)]
        remove: Vec<String>,
        /// The host said yes to what picked items ask of their own ([`crate::cleanup::Item::confirm`]: the webhook
        /// addresses before the takeover is proven, D16).
        #[serde(default)]
        sure: bool,
    },
    /// A `[Server]` line for everyone on a server, or on every server (`all`), as the console's own `say` (D27,
    /// `huragok say`): answered once each server has, with one tally.
    Say {
        /// The server: its name, slug, folder or `#n`; `all` for every server.
        server: String,
        /// What everyone reads.
        text: String,
        /// Who it's said for, as the server's announcement names them (empty: the host).
        #[serde(default)]
        by: String,
    },
    /// Huragok's own updates (D25): ask GitHub now whether a newer version is out; with `install`, install it (the
    /// servers keep running; Huragok starts again on the new version).
    Update {
        /// Install it, not only look.
        #[serde(default)]
        install: bool,
    },
    /// The window's art and sounds kept (D40, P43): what's in each slot, its bytes apart.
    Art,
    /// A slot's file, its bytes in base64, for the window to draw or play.
    ArtGet {
        /// The slot: `mark`, `face.happy`, `sound.alert`.
        slot: String,
    },
    /// The host's own file put in a slot, read from a file on this computer (a request carries no file).
    ArtLoad {
        /// The slot.
        slot: String,
        /// The file.
        file: String,
    },
    /// A slot's file taken off: Huragok's own is used again.
    ArtRemove {
        /// The slot.
        slot: String,
    },
    /// The window's boot (L2): how it plays (`window.boot`) and whether the full boot has played here; `played`: the
    /// full boot is playing now, so it counts as played (the first time is kept).
    Boot {
        /// The full boot is playing.
        #[serde(default)]
        played: bool,
    },
    /// The start-up check's facts (L2, P41): the service's version and time up, the database's quick check, the
    /// Discord bot. Answered once the quick check is done, off the service's loop.
    Clearance,
}

impl Request {
    /// A restart now (a server or `all`; not after the game or when empty): answered once each server's `dedicated
    /// check` is over, with its outcome, so whatever runs the command learns from its output and its exit code what
    /// happened (decided 24 December 2026). Waited on for [`RESTART_WAIT`]. One with a countdown first is answered at
    /// once, as one after the game is: its check runs when the time comes.
    pub fn waits_for_check(&self) -> bool {
        matches!(self, Request::Server { action: Action::Restart, when: When::Now, .. })
    }

    /// What was asked, in plain words for the log: `kick Bravo for 30m (spam), by Alice`, `restart all after the game
    /// (an update)`. Never Rust's own debug text.
    pub fn words(&self) -> String {
        fn why(reason: &str) -> String {
            if reason.trim().is_empty() { String::new() } else { format!(" ({})", reason.trim()) }
        }
        match self {
            Request::Status => "what each server is doing".into(),
            Request::Stop => "stop Huragok".into(),
            Request::Players { server } if server.trim().is_empty() => "who's on, on every server".into(),
            Request::Players { server } => format!("who's on {server}"),
            Request::Moderate { what, player, time, reason, by, kind, shadow } => {
                let time = time.as_deref().map(|time| format!(" for {time}")).unwrap_or_default();
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                let how: Vec<&str> = [kind.trim(), if *shadow { "shadow" } else { "" }].into_iter().filter(|w| !w.is_empty()).collect();
                let how = if how.is_empty() { String::new() } else { format!(" ({})", how.join(", ")) };
                format!("{what} {player}{how}{time}{}{by}", why(reason))
            }
            Request::Strikes { player, clear: false, .. } => format!("{player}'s strikes"),
            Request::Strikes { player, clear: true, rule, reason } => {
                let on = rule.as_deref().map(|rule| format!(" on {rule}")).unwrap_or_default();
                format!("clear {player}'s strikes{on}{}", why(reason))
            }
            Request::Watch { console: Some(server), .. } => format!("the live feed, with {server}'s console"),
            Request::Watch { console: None, .. } => "the live feed".into(),
            Request::Find { text } if text.trim().is_empty() => "the players seen lately".into(),
            Request::Find { text } => format!("the players seen matching \"{text}\""),
            Request::Moderation => "the moderation lists".into(),
            Request::Discord => "the Discord bot".into(),
            Request::DiscordClaim => "a claim code for the Discord bot".into(),
            Request::DiscordToken { token } if token.0.trim().is_empty() => "forget the Discord bot's token".into(),
            Request::DiscordToken { .. } => "the Discord bot's token".into(),
            Request::DiscordSwitch { on: true } => "switch the Discord bot on".into(),
            Request::DiscordSwitch { on: false } => "switch the Discord bot off".into(),
            Request::Raise => "the window brought forward".into(),
            Request::Dismiss { server, warning } => format!("dismiss {server}'s warning {warning}"),
            Request::RuleSave { id: None, name, .. } => format!("make the word rule {name}"),
            Request::RuleSave { id: Some(_), name, .. } => format!("change the word rule {name}"),
            Request::RuleRetire { rule } => format!("take the word rule {rule} off"),
            Request::RuleMove { rule, up } => format!("move the word rule {rule} {}", if *up { "up" } else { "down" }),
            Request::NameBan { name, .. } => format!("ban the name {name}"),
            Request::NameLift { name, .. } => format!("lift the banned name {name}"),
            Request::EventRule { edit } => edit.words(),
            Request::Team { player, team, by } => {
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                format!("move {player} to {team} team{by}")
            }
            Request::ClearFindings { what, by } => {
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                match what.trim() {
                    "all" => format!("mark every finding seen{by}"),
                    number if number.trim_start_matches('#').parse::<i64>().is_ok() => format!("mark finding {} seen{by}", number.trim_start_matches('#')),
                    player => format!("mark the findings about or by {player} seen{by}"),
                }
            }
            Request::Shuffle { server, by } => {
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                format!("shuffle {server}'s teams{by}")
            }
            Request::Balance { server, by } => {
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                format!("balance {server}'s teams once{by}")
            }
            // Never an address in a log line: the window hides them until shown (P30)
            Request::Vpn { allow, target, by, .. } => {
                let by = if by.trim().is_empty() { String::new() } else { format!(", by {}", by.trim()) };
                let who = if vergil::vpn::is_address_or_range(target) { "an address".to_owned() } else { target.trim().to_owned() };
                if *allow { format!("let {who} through the VPN block{by}") } else { format!("take back {who}'s VPN allowance{by}") }
            }
            Request::CheckIp { .. } => "check an address on every server's VPN lists".into(),
            Request::Commands => "who may use each command".into(),
            Request::CommandRank { command, rank } => format!("set who may use {} to {rank}", command.trim()),
            Request::Rank { player, rank, .. } => format!("set {player}'s rank to {rank}"),
            Request::Player { player } => format!("what's kept on {}", player.get(..8).unwrap_or(player)),
            Request::Note { player, .. } => format!("a note on {player}"),
            Request::NoteRemove { id } => format!("take note {id} away"),
            Request::Flag { player, flag, clear: false, .. } => format!("flag {player} {flag}"),
            Request::Flag { player, flag, clear: true, .. } => format!("unflag {player} {flag}"),
            Request::BalanceKeep { player, keep: true } => format!("never move {player} by team balance"),
            Request::BalanceKeep { player, keep: false } => format!("let team balance move {player} again"),
            Request::Settings => "Huragok's settings".into(),
            Request::Setting { key, value: Some(value) } => format!("set {key} to {value}"),
            Request::Setting { key, value: None } => format!("set {key} back to its default"),
            Request::ServerSetting { server, key, value: Some(value) } => format!("set {server}'s {key} to {value}"),
            Request::ServerSetting { server, key, value: None } => format!("set {server}'s {key} back to Huragok's"),
            Request::DiscordFeed { server, channel } if channel.trim().is_empty() => format!("turn {server}'s Discord feed off"),
            Request::DiscordFeed { server, channel } => format!("put {server}'s Discord feed in {channel}"),
            Request::DiscordChannel { key, channel } => format!("set the bot's {key} channel to {}", if channel.trim().is_empty() { "fall back" } else { channel }),
            Request::DiscordKind { kind, channel } => format!("post {kind} in {channel}"),
            Request::Undismiss { server } => format!("show {server}'s dismissed warnings again"),
            Request::Server { action, server, when, immediate, reason } => {
                let when = match (action, when) {
                    (Action::Restart, When::AfterGame) => " after the game",
                    (Action::Restart, When::WhenEmpty) => " when it's empty",
                    _ if *immediate => " now, with no countdown",
                    _ => "",
                };
                format!("{} {server}{when}{}", action.word(), why(reason))
            }
            Request::Export { parts, secrets, .. } if secrets.is_empty() => format!("export {}", parts.join(", ")),
            Request::Export { parts, secrets, .. } => format!("export {}, with {}", parts.join(", "), secrets.join(", ")),
            Request::Import { file, check: true, .. } => format!("look at what the export {file} would add"),
            Request::Import { file, parts, discord_anyway, .. } => {
                let only = if parts.is_empty() { String::new() } else { format!(" (only {})", parts.join(", ")) };
                let anyway = if *discord_anyway { ", Discord's part into a Huragok with tickets of its own, confirmed twice" } else { "" };
                format!("import {file}{only}{anyway}")
            }
            Request::Say { server, text, .. } => format!("say on {}: {}", server.trim(), text.trim()),
            Request::Cleanup { remove, .. } if remove.is_empty() => "what there is to clean up".into(),
            Request::Cleanup { remove, .. } => format!("clean up {}", remove.join(", ")),
            Request::Update { install: false } => "look for a new version of Huragok".into(),
            Request::Update { install: true } => "install Huragok's new version".into(),
            Request::Art => "the art and sounds kept".into(),
            Request::ArtGet { slot } => format!("the file in {}", slot.trim()),
            Request::ArtLoad { slot, file } => format!("put {} in {}", file.trim(), slot.trim()),
            Request::ArtRemove { slot } => format!("put Huragok's own back in {}", slot.trim()),
            Request::Boot { played: false } => "how the window's boot plays".into(),
            Request::Boot { played: true } => "the window's full boot played".into(),
            Request::Clearance => "the start-up check".into(),
        }
    }
}

/// A command and who may use it (D45), for the window and `huragok commands`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRow {
    /// What's typed after the prefix.
    pub name: String,
    /// What follows it.
    pub usage: String,
    /// What it does.
    pub help: String,
    /// Its own default: `everyone` to `host`.
    pub default: String,
    /// Who may use it now: `everyone` to `host`, or `off`.
    pub rank: String,
    /// The host changed it from its default.
    #[serde(default)]
    pub changed: bool,
    /// Not built yet: what it's built with.
    #[serde(default)]
    pub later: Option<String>,
    /// One of the Discord bot's, offered while it runs.
    #[serde(default)]
    pub bot: bool,
}

/// One server's line in `status`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// Its id (what every table points at).
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its slug.
    pub slug: String,
    /// Its folder.
    pub folder: String,
    /// Its game port.
    pub port: u16,
    /// Its phase's word (`running`, `backoff`…).
    pub phase: String,
    /// Its status, as the Servers page says it: `RUNNING  up 1h 0m`.
    pub status: String,
    /// The detail under it.
    pub detail: String,
    /// Players on, once read.
    pub players: Option<u32>,
    /// Its process, while it runs.
    pub pid: Option<u32>,
    /// Its console: `connected`, `not connected` (with why, by kind, once its client has said: `not connected: nothing
    /// answers on its port`), `refused`, `none`.
    pub console: String,
    /// The watchdog's word for it: `healthy`, `degraded`, `critical`.
    pub health: String,
    /// It has a mistake in its settings it can't start with.
    pub config_error: bool,
    /// How long it has been up, seconds, while it's up.
    #[serde(default)]
    pub uptime: Option<u64>,
    /// What else to look at: its own settings' problems, its settings' mistakes, what the watchdog found.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The catalogue's warnings raised on it now, refused first, dismissed ones too (marked).
    #[serde(default)]
    pub raised: Vec<Warned>,
    /// The Superintendent's face for it alone (`[^_^]`).
    #[serde(default)]
    pub face: String,
    /// Its game now: `playing Slayer on Guardian`.
    #[serde(default)]
    pub game: String,
    /// The most players it takes, from its `dedicated.toml` (`max_players`, a `[[server]]` over `[defaults]`): the
    /// window's players gauge. `None`: not said, so no gauge.
    #[serde(default)]
    pub max_players: Option<u32>,
    /// A countdown or a planned restart can be called off.
    #[serde(default)]
    pub can_cancel: bool,
    /// Its own settings Huragok keeps (never its files).
    #[serde(default)]
    pub own: Own,
    /// Its rounds record of the last days in a line (`stats::rounds::line`; decided 4 December 2026):
    /// shown on its row in the window, opened. Empty with none kept.
    #[serde(default)]
    pub rounds: String,
}

/// A server's own settings, as the Servers page edits them: each as typed, empty where Huragok's holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Own {
    /// Started when Huragok starts, and kept up.
    pub autostart: bool,
    /// Its own daily restart (`04:00`, or `none`); empty: Huragok's.
    pub daily_restart: String,
    /// Its own priority; empty: Huragok's.
    pub priority: String,
    /// Huragok's daily restart, which holds where it has none of its own (empty: none).
    pub huragok_daily_restart: String,
    /// Huragok's priority.
    pub huragok_priority: String,
    /// Its own restart for a Project Reclaimer update (`after_game`, `when_empty`); empty: Huragok's.
    #[serde(default)]
    pub reclaimer_update: String,
    /// Its own restart for a mod update; empty: Huragok's.
    #[serde(default)]
    pub mod_update: String,
    /// Huragok's restart for a Project Reclaimer update.
    #[serde(default)]
    pub huragok_reclaimer_update: String,
    /// Huragok's restart for a mod update.
    #[serde(default)]
    pub huragok_mod_update: String,
    /// Its team balance is on (D44, P19; off until turned on).
    #[serde(default)]
    pub team_balance: bool,
    /// Its own `dedicated.toml`'s team settings, in words, when they keep Huragok's balance out ("" otherwise).
    #[serde(default)]
    pub balance_note: String,
}

/// A warning raised on a server, as the window and `huragok check` show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warned {
    /// Its id on the server (what `dismiss` names).
    pub id: String,
    /// Its kind: `refused`, `seen`, `check`, `info`.
    pub kind: String,
    /// What's wrong.
    pub text: String,
    /// What to do (`""`: nothing to say).
    #[serde(default)]
    pub fix: String,
    /// When it was raised, seconds since 1970.
    pub since: i64,
    /// Dismissed, and still about what it was dismissed for.
    #[serde(default)]
    pub dismissed: bool,
    /// `huragok check` shows it (it's about the server's setup).
    #[serde(default)]
    pub check: bool,
}

impl Warned {
    /// Its kind's word: `Refused`, `Seen`, `Check`, `Info`.
    pub fn word(&self) -> &'static str {
        warnings::Kind::from_key(&self.kind).map_or("Info", warnings::Kind::word)
    }

    /// Whether it's something to put right (refused, seen or to check), not only worth knowing.
    pub fn wrong(&self) -> bool {
        self.kind != "info"
    }
}

/// What `status` says about the service itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The service's version.
    pub version: String,
    /// Its process.
    pub pid: u32,
    /// Its data folder.
    pub data: String,
    /// Its servers folder.
    pub servers_folder: String,
    /// The Superintendent's mood line.
    pub mood: String,
    /// Every server.
    pub rows: Vec<Row>,
    /// Server folders left out, and other problems.
    pub problems: Vec<String>,
    /// Huragok's own updates.
    #[serde(default)]
    pub update: UpdateView,
    /// The feed's shape this Huragok writes ([`crate::feed::PROTOCOL`]); 0 from one before it was said.
    #[serde(default)]
    pub protocol: u32,
}

/// Huragok's own updates, as the Huragok page and `status` show them (D25).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateView {
    /// This version.
    pub current: String,
    /// A line while a new version waits (`Huragok 0.8.1 is out`), else empty.
    pub text: String,
    /// The new version, if one is out.
    pub version: String,
    /// Its page on GitHub, with what changed.
    pub page: String,
    /// It's a beta.
    pub beta_release: bool,
    /// Install can be pressed: this copy can update itself, the release has a build for this computer, nothing holds
    /// updates back.
    pub can_install: bool,
    /// An install is under way.
    pub installing: bool,
    /// A version that failed (to install, or to start) and why: not tried again by itself.
    pub failed: String,
    /// Why the last look at GitHub got no answer.
    pub error: String,
    /// When GitHub last answered (seconds since 1970).
    pub looked_at: Option<i64>,
    /// `updates.beta`.
    pub beta: bool,
    /// `updates.auto`.
    pub auto: bool,
    /// Why installs are held back now (the takeover from Python), else empty.
    pub held: String,
    /// Huragok asks GitHub at all (it was told where).
    pub looking: bool,
}

/// One server's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The server.
    pub server: String,
    /// Done, or under way.
    pub ok: bool,
    /// What happened.
    pub message: String,
}

/// The answer to a request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// Done, or under way.
    pub ok: bool,
    /// What happened, in the host's words.
    pub message: String,
    /// Each server's answer.
    #[serde(default)]
    pub answers: Vec<Answer>,
    /// For `status`.
    #[serde(default)]
    pub status: Option<Status>,
    /// For `players`: who's on.
    #[serde(default)]
    pub players: Vec<PlayerRow>,
    /// Every command with who may use it, for `commands`.
    #[serde(default)]
    pub commands: Vec<CommandRow>,
    /// For `find`: players seen.
    #[serde(default)]
    pub seen: Vec<crate::feed::Seen>,
    /// For `moderation`.
    #[serde(default)]
    pub moderation: Option<crate::feed::Moderation>,
    /// For `discord`.
    #[serde(default)]
    pub discord: Option<discord::View>,
    /// For `player`.
    #[serde(default)]
    pub player: Option<crate::feed::PlayerCard>,
    /// For `settings`.
    #[serde(default)]
    pub settings: Vec<crate::feed::SettingRow>,
    /// For `export`: what was written.
    #[serde(default)]
    pub exported: Option<crate::transfer::Exported>,
    /// For `import`: what it added, or would.
    #[serde(default)]
    pub imported: Option<crate::transfer::Imported>,
    /// For `cleanup`: what there is to clean up.
    #[serde(default)]
    pub cleanup: Vec<crate::cleanup::Item>,
    /// For `cleanup`: what it holds for now, each in a sentence saying until when ([`crate::cleanup::held`]).
    #[serde(default)]
    pub held: Vec<String>,
    /// For `cleanup` with picks: how each went.
    #[serde(default)]
    pub removed: Vec<crate::cleanup::Removed>,
    /// For `art`: what's kept in each slot.
    #[serde(default)]
    pub art: Vec<crate::art::ArtRow>,
    /// For `art_get`: the slot's file.
    #[serde(default)]
    pub art_file: Option<crate::art::ArtFile>,
    /// For `boot`: how the window's boot plays.
    #[serde(default)]
    pub boot: Option<crate::clearance::BootView>,
    /// For `clearance`: the start-up check's facts.
    #[serde(default)]
    pub clearance: Option<crate::clearance::Facts>,
    /// For `event_rule`: the rules as they are after it, what was saved, a dry run.
    #[serde(default)]
    pub event_rules: Option<vergil::RuleAnswer>,
    /// For a restart now ([`Request::waits_for_check`]): each server's answer is its `dedicated check`'s outcome, waited
    /// for. False from a Huragok before 24 December 2026, which answered before the check (the command says so).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waited: bool,
}

/// Someone on a server, for `players`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerRow {
    /// The server.
    pub server: String,
    /// Their #number there.
    pub number: u32,
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Written the one way: `Name 1a2b3c4d (#4) [Server]`.
    pub tag: String,
    /// Their rank.
    pub rank: String,
    /// Muted, as the server says.
    pub muted: bool,
    /// Their team (`Red`; empty in a free-for-all), for the search's `team:` (P11).
    #[serde(default)]
    pub team: String,
    /// Their service tag, for the search's `tag:` (P11).
    #[serde(default)]
    pub service_tag: String,
}

impl Reply {
    /// Refused, or failed.
    pub fn no(message: impl Into<String>) -> Reply {
        Reply { ok: false, message: message.into(), ..Reply::default() }
    }

    /// Done.
    pub fn yes(message: impl Into<String>) -> Reply {
        Reply { ok: true, message: message.into(), ..Reply::default() }
    }
}

fn name_of(data: &DataFolder) -> io::Result<Name<'static>> {
    named(data.connection())
}

fn named(name: String) -> io::Result<Name<'static>> {
    if cfg!(windows) { name.to_ns_name::<GenericNamespaced>() } else { name.to_fs_name::<GenericFilePath>() }
}

/// A connection to the service for this data folder, looked for in each place it may listen
/// ([`DataFolder::connections`]); none: it isn't running. Only one this same user listens on counts ([`not_mine`]):
/// another's is closed before anything is sent, and said if nothing else answers.
async fn connect(data: &DataFolder) -> Result<Stream, Unanswered> {
    connect_to(data.connections()).await
}

async fn connect_to(names: Vec<String>) -> Result<Stream, Unanswered> {
    let mut refused = None;
    for name in names {
        if let Ok(name) = named(name)
            && let Ok(stream) = Stream::connect(name).await
        {
            match not_mine(&stream) {
                None => return Ok(stream),
                Some(why) => refused = Some(why),
            }
        }
    }
    Err(refused.map_or(Unanswered::NotRunning, Unanswered::NoAnswer))
}

/// Why what listens at the other end of a connection isn't this user's own Huragok, so nothing is sent to it (the
/// audit of 7 December 2026, H5); `None` when it is. Another account could take the connection's name while Huragok
/// isn't running (the named pipe on Windows; on Linux and macOS a socket in a folder of the temporary folder it made
/// first), and be sent the commands' requests, the bot's token among them. Windows: the pipe's server process runs as
/// this user ([`process::pipe_is_mine`]); Linux and macOS: the socket's listener does (its user, as the system gives it
/// for the connection).
fn not_mine(stream: &Stream) -> Option<String> {
    const WHY: &str = "what listens on Huragok's connection isn't run by you, so nothing was sent to it";
    #[cfg(windows)]
    {
        use interprocess::local_socket::traits::StreamCommon;
        use std::os::windows::io::AsHandle;
        let server = stream.peer_creds().ok().and_then(|creds| creds.pid());
        let Stream::NamedPipe(pipe) = stream;
        (!process::pipe_is_mine(pipe.as_handle(), server)).then(|| WHY.to_string())
    }
    #[cfg(unix)]
    {
        use interprocess::local_socket::traits::StreamCommon;
        let me = rustix::process::geteuid().as_raw();
        let theirs = stream.peer_creds().ok().and_then(|creds| creds.euid());
        (theirs != Some(me)).then(|| WHY.to_string())
    }
}

/// Listens on the data folder's connection. The caller holds the data folder's lock, so a socket file left by a
/// Huragok that ended without cleaning up is its own to replace. On Linux and macOS the socket is its user's alone
/// (0600), in a folder only they can enter ([`crate::places::make_socket_folder`]).
pub fn listen(data: &DataFolder) -> io::Result<Listener> {
    crate::places::make_socket_folder()?;
    let options = ListenerOptions::new().name(name_of(data)?).try_overwrite(true);
    // The mode given before the socket is made, where interprocess can (`fchmod` before `bind`)
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
    let options = {
        use interprocess::os::unix::local_socket::ListenerOptionsExt;
        options.mode(0o600)
    };
    #[cfg(windows)]
    let options = match pipe_permissions(process::user_sid().as_deref()) {
        Some(sddl) => {
            use interprocess::os::windows::local_socket::ListenerOptionsExt;
            use interprocess::os::windows::security_descriptor::SecurityDescriptor;
            let text = widestring::U16CString::from_str(&sddl).map_err(io::Error::other)?;
            options.security_descriptor(SecurityDescriptor::deserialize(&text)?)
        }
        None => options,
    };
    let listener = options.create_tokio()?;
    // Elsewhere (macOS) interprocess refuses a mode ("fchmod on sockets is not supported on this platform"), and Huragok
    // couldn't start at all (GitHub's macOS builder, 26 December 2026): set on the socket once it's there. Nobody else
    // could reach it in between, its folder being its user's alone
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "android", target_os = "freebsd"))))]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(data.connection(), std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(listener)
}

/// The named pipe's permissions (D18): the user it runs as, by their security identifier, and the system; nobody
/// else. Explicit, so the service a task at boot starts in session 0 (S4U) and the user's own commands and window in
/// their desktop session reach each other whatever default each session's token would give; a remote client is
/// refused by the pipe itself. The pipe's owner is that user too, even run as administrator (whose default owner is
/// the Administrators group), so a command that can't read the service's own process sees from the owner that the
/// pipe is its user's ([`process::pipe_is_mine`], the audit of 7 December 2026, H5). `None` (Windows' defaults) when the
/// identifier can't be read. The first instance is made only if no pipe of that name is there (interprocess asks for
/// the first instance), so another account that made it first is never joined.
pub fn pipe_permissions(sid: Option<&str>) -> Option<String> {
    let sid = sid.filter(|sid| sid.starts_with("S-1-") && sid.chars().all(|c| c.is_ascii_digit() || c == '-' || c == 'S'))?;
    Some(format!("O:{sid}D:P(A;;GA;;;SY)(A;;GA;;;{sid})"))
}

/// A reply as one JSON line (for `status --json`).
pub fn to_line(reply: &Reply) -> String {
    serde_json::to_string(reply).unwrap_or_default()
}

/// Reads one request line from a connection (at most [`LONGEST`] bytes).
pub async fn read_request(stream: &mut BufReader<Stream>) -> Result<Request, String> {
    let mut line = String::new();
    let mut limited = (&mut *stream).take(LONGEST);
    limited.read_line(&mut line).await.map_err(|error| format!("couldn't read the request: {error}"))?;
    serde_json::from_str(line.trim()).map_err(|error| format!("that isn't a request this Huragok knows: {error}"))
}

/// Writes one reply line.
pub async fn write_reply(stream: &mut BufReader<Stream>, reply: &Reply) -> io::Result<()> {
    let mut line = serde_json::to_string(reply).map_err(io::Error::other)?;
    line.push('\n');
    stream.get_mut().write_all(line.as_bytes()).await?;
    stream.get_mut().flush().await
}

/// Why a command got no answer.
#[derive(Debug)]
pub enum Unanswered {
    /// Nothing listens: Huragok isn't running (or is only just starting).
    NotRunning,
    /// It was connected to, and went quiet or away: it may still be doing it.
    NoAnswer(String),
    /// Its feed is newer than this program reads ([`crate::feed::PROTOCOL`]): this program is older than the Huragok
    /// running (a window left open across an update), and is opened again to read it.
    Older,
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unanswered::NotRunning => f.write_str("Huragok isn't running"),
            Unanswered::NoAnswer(why) => write!(f, "Huragok didn't answer ({why}); it may still be doing it"),
            Unanswered::Older => f.write_str("this program is older than the Huragok running, so it can't read what Huragok says: open it again"),
        }
    }
}

/// Sends one request to the service for this data folder and waits up to `wait` for its answer.
pub async fn ask_async(data: &DataFolder, request: &Request, wait: Duration) -> Result<Reply, Unanswered> {
    let stream = connect(data).await?;
    let mut stream = BufReader::new(stream);
    let mut line = serde_json::to_string(request).map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    line.push('\n');
    let talk = async {
        stream.get_mut().write_all(line.as_bytes()).await?;
        stream.get_mut().flush().await?;
        let mut answer = String::new();
        stream.read_line(&mut answer).await?;
        Ok::<String, io::Error>(answer)
    };
    let answer = match tokio::time::timeout(wait, talk).await {
        Err(_) => return Err(Unanswered::NoAnswer(format!("nothing in {} s", wait.as_secs()))),
        Ok(Err(error)) => return Err(Unanswered::NoAnswer(error.to_string())),
        Ok(Ok(answer)) => answer,
    };
    if answer.trim().is_empty() {
        return Err(Unanswered::NoAnswer("it closed the connection".into()));
    }
    serde_json::from_str(answer.trim()).map_err(|error| Unanswered::NoAnswer(format!("an answer it can't read: {error}")))
}

/// Watches the service for this data folder: sends `request` (a [`Request::Watch`]) and hands `each` every update as
/// it comes, until the service closes the connection (it's closing, or this watcher fell behind and was let go:
/// watch again), or `each` says to stop (`false`). `Ok` once it was connected and has ended.
pub async fn watch_async(
    data: &DataFolder,
    request: &Request,
    mut each: impl FnMut(crate::feed::Update) -> bool,
) -> Result<(), Unanswered> {
    let stream = connect(data).await?;
    let mut stream = BufReader::new(stream);
    let mut line = serde_json::to_string(request).map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    line.push('\n');
    stream.get_mut().write_all(line.as_bytes()).await.map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    stream.get_mut().flush().await.map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    let mut answer = String::new();
    loop {
        answer.clear();
        match (&mut stream).take(crate::feed::LONGEST_UPDATE).read_line(&mut answer).await {
            Ok(0) | Err(_) => return Ok(()),
            Ok(_) => {}
        }
        let text = answer.trim();
        if text.is_empty() {
            continue;
        }
        let Ok(update) = serde_json::from_str::<crate::feed::Update>(text) else {
            // A refusal comes as a reply: this service doesn't know the feed
            if let Ok(reply) = serde_json::from_str::<Reply>(text) {
                return Err(Unanswered::NoAnswer(reply.message));
            }
            // A snapshot this program can't read: it's older than the Huragok running (decided 22 December 2026). Any other update it
            // doesn't know is a newer Huragok's, and skipped
            if is_snapshot(text) {
                return Err(Unanswered::Older);
            }
            continue;
        };
        if let crate::feed::Update::Snapshot { snapshot } = &update
            && snapshot.status.protocol > crate::feed::PROTOCOL
        {
            return Err(Unanswered::Older);
        }
        if !each(update) {
            return Ok(());
        }
    }
}

/// Whether a feed line is a snapshot, read or not (its `update` is `snapshot`).
fn is_snapshot(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Tagged {
        update: String,
    }
    serde_json::from_str::<Tagged>(text).is_ok_and(|tagged| tagged.update == "snapshot")
}

/// [`watch_async`], from code that isn't async (the GUI's own thread).
pub fn watch(data: &DataFolder, request: &Request, each: impl FnMut(crate::feed::Update) -> bool) -> Result<(), Unanswered> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    runtime.block_on(watch_async(data, request, each))
}

/// [`ask_async`], from code that isn't async (the commands).
pub fn ask(data: &DataFolder, request: &Request, wait: Duration) -> Result<Reply, Unanswered> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Unanswered::NoAnswer(error.to_string()))?;
    runtime.block_on(ask_async(data, request, wait))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_are_one_json_line_each() {
        let request = Request::Server {
            action: Action::Restart,
            server: "Alpha".into(),
            when: When::AfterGame,
            immediate: false,
            reason: "an update".into(),
        };
        let line = serde_json::to_string(&request).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), request);
        assert_eq!(
            serde_json::from_str::<Request>(r##"{"verb":"server","action":"stop","server":"#2"}"##).unwrap(),
            Request::Server { action: Action::Stop, server: "#2".into(), when: When::Now, immediate: false, reason: String::new() }
        );
        assert_eq!(serde_json::from_str::<Request>(r#"{"verb":"status"}"#).unwrap(), Request::Status);
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"verb":"watch","console":"Alpha"}"#).unwrap(),
            Request::Watch { console: Some("Alpha".into()), after: None }
        );
        assert_eq!(serde_json::from_str::<Request>(r#"{"verb":"find"}"#).unwrap(), Request::Find { text: String::new() });
        let old_reply = r#"{"ok":true,"message":"done"}"#; // from a service before the feed: the new parts default
        assert_eq!(serde_json::from_str::<Reply>(old_reply).unwrap(), Reply::yes("done"));
        assert!(serde_json::from_str::<Request>(r#"{"verb":"format_c"}"#).is_err());
        // The interval messages' own requests are retired (decided 4 December 2026): event rules' alone
        assert!(serde_json::from_str::<Request>(r#"{"verb":"message_save","every":"30m","text":"hi"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"verb":"message_remove","id":101}"#).is_err());
    }

    #[test]
    fn a_restart_now_waits_for_its_check_and_a_reply_from_a_huragok_that_didnt_says_so() {
        // Decided 24 December 2026: a restart now is answered with its `dedicated check`'s outcome, so it's waited on
        // past the check's own limit; after the game or when empty, the check comes then, and the answer at once
        let restart = |when| Request::Server { action: Action::Restart, server: "all".into(), when, immediate: false, reason: String::new() };
        assert!(restart(When::Now).waits_for_check());
        assert!(!restart(When::AfterGame).waits_for_check() && !restart(When::WhenEmpty).waits_for_check());
        let stop = Request::Server { action: Action::Stop, server: "Alpha".into(), when: When::Now, immediate: true, reason: String::new() };
        assert!(!stop.waits_for_check() && !Request::Status.waits_for_check());
        assert!(RESTART_WAIT > superintendent::CHECK_WAIT && RESTART_WAIT > ANSWER_WAIT);
        // The request is the same line as before: a Huragok older than the command reads it and answers before the
        // check, its reply without `waited`, which the command says
        assert_eq!(serde_json::to_string(&restart(When::Now)).unwrap(), r#"{"verb":"server","action":"restart","server":"all","when":"now","immediate":false,"reason":""}"#);
        let older = r#"{"ok":true,"message":"Alpha: restarting now, once `dedicated check` finds nothing wrong","answers":[]}"#;
        assert!(!serde_json::from_str::<Reply>(older).unwrap().waited);
        let waited = Reply { waited: true, ..Reply::yes("Alpha: `dedicated check` found nothing wrong in its settings: restarting now") };
        let line = serde_json::to_string(&waited).unwrap();
        assert!(line.contains(r#""waited":true"#), "{line}");
        assert_eq!(serde_json::from_str::<Reply>(&line).unwrap(), waited);
        assert!(!serde_json::to_string(&Reply::yes("done")).unwrap().contains("waited"), "left out when false");
    }

    #[test]
    fn the_pipe_is_the_users_alone_in_every_session() {
        assert_eq!(
            pipe_permissions(Some("S-1-5-21-1-2-3-1001")).as_deref(),
            Some("O:S-1-5-21-1-2-3-1001D:P(A;;GA;;;SY)(A;;GA;;;S-1-5-21-1-2-3-1001)"),
            "owned by the user too, even as administrator"
        );
        assert_eq!(pipe_permissions(None), None);
        assert_eq!(pipe_permissions(Some("S-1-5-21-1)(A;;GA;;;WD")), None, "never anything but a SID");
        if cfg!(windows) {
            assert!(pipe_permissions(process::user_sid().as_deref()).is_some(), "this user's SID is read");
        }
    }

    /// The audit of 7 December 2026, H5: a command talks to Huragok's connection only when this same user listens on
    /// it. Its own service is talked to; on Windows a pipe of that name made first, by anyone, is never joined: the
    /// service's own listening is refused instead.
    #[test]
    fn a_command_talks_to_its_own_users_service_and_a_pipe_made_first_is_never_joined() {
        let here = std::env::temp_dir().join(format!("huragok-ipc-own-{}", std::process::id()));
        let data = DataFolder::new(&here);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let listener = listen(&data).unwrap();
            let serve = async {
                let stream = listener.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                let request = read_request(&mut stream).await.unwrap();
                assert_eq!(request, Request::Status);
                write_reply(&mut stream, &Reply::yes("here")).await.unwrap();
            };
            let (answer, ()) = tokio::join!(ask_async(&data, &Request::Status, Duration::from_secs(10)), serve);
            assert_eq!(answer.unwrap(), Reply::yes("here"));
            if cfg!(windows) {
                assert!(listen(&data).is_err(), "the pipe is there already: never a second, whoever made the first");
            }
        });
    }

    /// On Linux and macOS the socket is its user's alone: set as it's made on Linux, and on macOS, where interprocess
    /// refuses a socket's mode, once it's there (GitHub's macOS builder, 26 December 2026: Huragok couldn't start).
    #[cfg(unix)]
    #[test]
    fn the_socket_is_its_users_alone_on_linux_and_macos() {
        use std::os::unix::fs::PermissionsExt;
        let here = std::env::temp_dir().join(format!("huragok-ipc-mode-{}", std::process::id()));
        let data = DataFolder::new(&here);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let _listener = listen(&data).expect("listens");
            let mode = std::fs::metadata(data.connection()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "the socket's mode: {mode:o}");
        });
    }

    /// The audit of 7 December 2026, H5, on Linux and macOS: a socket another account listens on (one made first in a
    /// folder of the temporary folder) is closed before anything is sent, and said. Only as root, which can run the
    /// listener as another account (`nobody`), with Python's own socket; skipped otherwise.
    #[cfg(unix)]
    #[test]
    fn a_socket_another_account_listens_on_is_never_sent_anything() {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::process::CommandExt;
        if !rustix::process::geteuid().is_root() {
            return;
        }
        let folder = std::env::temp_dir().join(format!("huragok-ipc-theirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o777)).unwrap();
        let (socket, said) = (folder.join("theirs.sock"), folder.join("said.txt"));
        let script = "import socket, sys\n\
                      s = socket.socket(socket.AF_UNIX)\n\
                      s.bind(sys.argv[1])\n\
                      s.listen(1)\n\
                      open(sys.argv[2], 'w').write('listening')\n\
                      c, _ = s.accept()\n\
                      c.settimeout(10)\n\
                      got = c.recv(65536)\n\
                      open(sys.argv[2], 'w').write('got %d' % len(got))\n\
                      c.sendall(b'{\"ok\":true,\"message\":\"taken\"}\\n')\n";
        let Ok(mut child) = std::process::Command::new("python3")
            .args(["-I", "-c", script])
            .arg(&socket)
            .arg(&said)
            .uid(65534)
            .gid(65534)
            .spawn()
        else {
            return; // no Python here
        };
        let started = std::time::Instant::now();
        while std::fs::read_to_string(&said).unwrap_or_default() != "listening" && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let answer = rt.block_on(connect_to(vec![socket.to_string_lossy().into_owned()]));
        match answer {
            Err(Unanswered::NoAnswer(why)) => assert!(why.contains("isn't run by you"), "{why}"),
            Err(Unanswered::NotRunning) => panic!("it listens"),
            Err(Unanswered::Older) => panic!("a connection is never refused for the feed's shape"),
            Ok(_) => panic!("another account's socket was taken for Huragok's"),
        }
        let _ = child.wait();
        assert_eq!(std::fs::read_to_string(&said).unwrap(), "got 0", "nothing sent: the connection was closed at once");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_request_in_the_log_reads_in_plain_words_never_rusts_debug_text() {
        let kick = Request::Moderate {
            what: "kick".into(),
            player: "Bravo".into(),
            time: Some("30m".into()),
            reason: "spam".into(),
            by: "Alice".into(),
            kind: String::new(),
            shadow: false,
        };
        assert_eq!(kick.words(), "kick Bravo for 30m (spam), by Alice");
        let ban = Request::Moderate { what: "ban".into(), player: "Bravo".into(), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false };
        assert_eq!(ban.words(), "ban Bravo");
        let mute = Request::Moderate { what: "mute".into(), player: "Bravo".into(), time: Some("1h".into()), reason: String::new(), by: String::new(), kind: "voice".into(), shadow: true };
        assert_eq!(mute.words(), "mute Bravo (voice, shadow) for 1h");
        let restart = Request::Server {
            action: Action::Restart,
            server: "all".into(),
            when: When::AfterGame,
            immediate: false,
            reason: "an update".into(),
        };
        assert_eq!(restart.words(), "restart all after the game (an update)");
        let stop = Request::Server { action: Action::Stop, server: "Alpha".into(), when: When::Now, immediate: true, reason: String::new() };
        assert_eq!(stop.words(), "stop Alpha now, with no countdown");
        let clear = Request::Strikes { player: "Bravo".into(), clear: true, rule: Some("slurs".into()), reason: "appeal".into() };
        assert_eq!(clear.words(), "clear Bravo's strikes on slurs (appeal)");
        assert_eq!(Request::Players { server: String::new() }.words(), "who's on, on every server");
        assert_eq!(Request::RuleRetire { rule: "slurs".into() }.words(), "take the word rule slurs off");
        assert_eq!(Request::DiscordFeed { server: "Alpha".into(), channel: String::new() }.words(), "turn Alpha's Discord feed off");
        assert_eq!(Request::Player { player: "b".repeat(64) }.words(), "what's kept on bbbbbbbb");
        assert_eq!(Request::EventRule { edit: vergil::RuleEdit::Switch { rule: 4, on: false } }.words(), "turn event rule 4 off");
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"verb":"event_rule","edit":{"do":"move","rule":4,"up":true}}"#).unwrap(),
            Request::EventRule { edit: vergil::RuleEdit::Move { rule: 4, up: true } }
        );
        let every = [
            Request::Status,
            Request::Stop,
            Request::Players { server: "Alpha".into() },
            kick,
            Request::Strikes { player: "Bravo".into(), clear: false, rule: None, reason: String::new() },
            Request::Watch { console: Some("Alpha".into()), after: Some(3) },
            Request::Find { text: "nate".into() },
            Request::Moderation,
            Request::ClearFindings { what: "all".into(), by: String::new() },
            Request::Raise,
            Request::Dismiss { server: "Alpha".into(), warning: "no-console".into() },
            Request::Undismiss { server: "Alpha".into() },
            restart,
            Request::RuleSave { id: Some(1), name: "slurs".into(), words: vec!["x".into()], steps: "ban".into(), match_names: true },
            Request::RuleRetire { rule: "slurs".into() },
            Request::RuleMove { rule: "1".into(), up: true },
            Request::NameBan { name: "Bob".into(), note: String::new() },
            Request::EventRule { edit: vergil::RuleEdit::List },
            Request::EventRule { edit: vergil::RuleEdit::Try { rule: 3, server: 1 } },
            Request::Rank { player: "Bravo".into(), rank: "member".into(), sure: false },
            Request::Player { player: "b".repeat(64) },
            Request::Flag { player: "Bravo".into(), flag: "watch".into(), why: String::new(), clear: true },
            Request::BalanceKeep { player: "Bravo".into(), keep: true },
            Request::Setting { key: "stats.relay".into(), value: None },
            Request::ServerSetting { server: "Alpha".into(), key: "priority".into(), value: Some("high".into()) },
            Request::DiscordFeed { server: "Alpha".into(), channel: String::new() },
            Request::DiscordKind { kind: "alerts-crashed".into(), channel: "staff".into() },
            Request::Export { parts: vec!["ranks".into()], secrets: vec!["token".into()], to: String::new() },
            Request::Import { file: "x.db.zst".into(), check: true, sure: false, parts: vec!["players".into()], discord_anyway: true },
            Request::Cleanup { remove: vec!["console:3".into()], sure: true },
            Request::Say { server: "all".into(), text: "Back in five".into(), by: String::new() },
            Request::Update { install: false },
            Request::Update { install: true },
        ];
        // A secret's name is said, never a value (an export's request holds none)
        assert_eq!(every[every.len() - 6].words(), "export ranks, with token");
        assert_eq!(every[every.len() - 3].words(), "say on all: Back in five");
        assert_eq!(every[every.len() - 1].words(), "install Huragok's new version");
        for request in every {
            let words = request.words();
            assert!(!words.contains('{') && !words.contains("::") && !words.contains("Some("), "{words}");
        }
    }

    /// A stand-in service on `data`'s own connection that answers a watch with these lines, then closes.
    fn feeding(data: &DataFolder, lines: Vec<String>) -> std::thread::JoinHandle<()> {
        let data = data.clone();
        let (ready_tx, ready) = std::sync::mpsc::channel();
        let served = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async move {
                let listener = listen(&data).unwrap();
                ready_tx.send(()).unwrap();
                let stream = listener.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                read_request(&mut stream).await.unwrap();
                for line in lines {
                    stream.get_mut().write_all(format!("{line}\n").as_bytes()).await.unwrap();
                }
                stream.get_mut().flush().await.unwrap();
            });
        });
        ready.recv().unwrap();
        served
    }

    #[test]
    fn a_program_older_than_the_huragok_running_is_told_so_never_shown_nothing() {
        // Decided 22 December 2026 (the audit of 7 December 2026's design question 2, G): a window left open
        // across an update read a snapshot it couldn't parse as nothing, and showed "Up" with empty pages
        let folder = std::env::temp_dir().join(format!("huragok-ipc-older-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let data = DataFolder::new(&folder);
        let watch = Request::Watch { console: None, after: None };
        let snapshot = |protocol: u32| {
            let status = Status { version: "9.9.9".into(), protocol, ..Status::default() };
            crate::feed::Update::Snapshot { snapshot: Box::new(crate::feed::Snapshot { status, ..crate::feed::Snapshot::default() }) }.line().trim().to_owned()
        };
        // A newer feed than this program reads
        let served = feeding(&data, vec![snapshot(crate::feed::PROTOCOL + 1)]);
        let mut came = Vec::new();
        assert!(matches!(watch_blocking(&data, &watch, &mut came), Err(Unanswered::Older)));
        assert!(came.is_empty(), "nothing taken from it: {came:?}");
        served.join().unwrap();
        // A snapshot whose shape this program can't read at all
        let served = feeding(&data, vec![r#"{"update":"snapshot","snapshot":{"status":"a shape of a later version"}}"#.to_owned()]);
        assert!(matches!(watch_blocking(&data, &watch, &mut Vec::new()), Err(Unanswered::Older)));
        served.join().unwrap();
        // Its own, and an update of a kind it doesn't know (a later version's): read, and skipped
        let served = feeding(&data, vec![r#"{"update":"something_new"}"#.to_owned(), snapshot(crate::feed::PROTOCOL)]);
        let mut came = Vec::new();
        assert!(watch_blocking(&data, &watch, &mut came).is_ok());
        assert_eq!(came.len(), 1);
        served.join().unwrap();
        assert!(Unanswered::Older.to_string().contains("open it again"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn watch_blocking(data: &DataFolder, request: &Request, came: &mut Vec<crate::feed::Update>) -> Result<(), Unanswered> {
        watch(data, request, |update| {
            came.push(update);
            true
        })
    }
}
