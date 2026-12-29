//! The bot: one for the one Discord (D6), run by the service on the thread that owns the database. Everything it does
//! is a decision made here from what comes in ([`Input`]: the gateway's dispatches, what came of each request, the
//! servers' news) and what's in the database, and goes out as [`Effect`]s: requests for the outbox's runner, the
//! gateway's connection, Vergil's commands run as a member, lines told in game, lines for the log. No I/O here:
//! `runner` does Discord's, the service the rest; a test drives it against the fake Discord.
//!
//! ```text
//!   bot.boot(&cx)                 the settings, the token (the secret discord_token), where following starts
//!   bot.input(&cx, input)         a dispatch, a request's outcome, the gateway's state
//!   bot.happened(&cx, what)       the servers' news: alerts, starts and stops, chat, joins, votes, games
//!   bot.roster(servers)           who's on each server now, from Vergil (tags, the board, the buttons)
//!   bot.tick(&cx)                 timers: following the ledger, the board, sweeps, tidying, the feed channels
//!   bot.answered(&cx, ask, reply) a command run as a member, answered by Vergil
//!   bot.take_effects()            what to carry out; bot.due() when to come back for the outbox
//! ```

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use db::rusqlite::Connection;
use serde_json::{Value, json};

use crate::card::Card;
use crate::facts::Facts;
use crate::model::{Channel, Guild, Interaction, Member, Role, User};
use crate::outbox::{Job, Outbox, Priority, Queued, Verdict};
use crate::rest::{Call, Method, Outcome};
use crate::settings::Settings;
use crate::store;

pub use vergil::Clock;

/// What one input works with: the database and the clocks.
pub struct Cx<'a> {
    /// The database (the service's one connection).
    pub db: &'a Connection,
    /// Now, on both clocks (X11).
    pub clock: Clock,
}

/// The bot's token: a password, never shown, logged, or put in a `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// The token as a person pasted it: spaces, quotes and a "Bot " in front are no part of it.
    pub fn new(text: &str) -> Token {
        let token = text.trim().trim_matches('"').trim();
        // By its first four bytes only where they're whole characters: a pasted "Bot" and a no-break space never
        // panics (audit 2026-12-07, C13)
        let token = match token.get(..4) {
            Some(start) if token.len() > 4 && start.eq_ignore_ascii_case("bot ") => token[4..].trim(),
            _ => token,
        };
        Token(token.to_owned())
    }

    /// The token itself, for the gateway and the web client alone.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<hidden>)")
    }
}

/// What comes in.
#[derive(Clone, Debug)]
pub enum Input {
    /// A gateway dispatch: its event's name (`INTERACTION_CREATE`) and its data, as Discord sent them.
    Dispatch {
        /// `READY`, `GUILD_CREATE`, `INTERACTION_CREATE`…
        event: String,
        /// Its `d`.
        data: Value,
    },
    /// The gateway closed: why, Discord's close code if it gave one, and whether trying again can't help.
    Closed {
        /// In words.
        why: String,
        /// Discord's close code (4004 a bad token, 4014 an intent the portal hasn't switched on).
        code: Option<u16>,
        /// Twilight gave up on it.
        fatal: bool,
    },
    /// What came of a request.
    Http {
        /// The request's number, as its effect had it.
        id: u64,
        /// What came of it.
        outcome: Outcome,
    },
}

/// The servers' news, from the service.
#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    /// A server's own news by its bus name (`server.crashed`, `server.ready`, `watchdog.health`, `server.hung`…), its
    /// data as JSON.
    Server {
        /// The server.
        server: i64,
        /// Its bus name.
        name: String,
        /// What it says.
        data: Value,
    },
    /// What a server's console announced (`chat`, `join`, `leave`, `vote`, `phase`, `kick`…), as Vergil hears it.
    Console {
        /// The server.
        server: i64,
        /// The announcement's name.
        name: String,
        /// Its data.
        data: Value,
    },
    /// Huragok itself started (the version).
    Started {
        /// The version.
        version: String,
    },
    /// Huragok's own news by its name (`update.available`, `update.failed`, `update.put_back`), its data as JSON.
    Huragok {
        /// Its name.
        name: String,
        /// What it says.
        data: Value,
    },
}

/// Someone on a server now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnNow {
    /// Their #number.
    pub number: u32,
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Muted, as the server says.
    pub muted: bool,
    /// Their team now (`red`, `blue`…; "" when the game has none, or it isn't known).
    pub team: String,
}

/// A server now: for the board, the tags, and the buttons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerNow {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its console is up: who's on is known.
    pub connected: bool,
    /// Up and answering.
    pub up: bool,
    /// Its state in words (`running`, `stopped`, `restarting in 2 m`).
    pub state: String,
    /// Stopped on purpose (not a problem).
    pub stopped_on_purpose: bool,
    /// Who's on.
    pub players: Vec<OnNow>,
    /// How many it takes.
    pub max: u32,
    /// Its map, mode and what's next, when known.
    pub map: String,
    /// Its mode.
    pub mode: String,
    /// What's next.
    pub next: String,
    /// Its playlist.
    pub playlist: String,
    /// The team scores of the game on, in the game's own order of teams (`Red 23 · Blue 31`; empty in a free-for-all
    /// or between games). Read only (D30); on its card as **Score** (decided 4 December 2026), never
    /// an edit of its own.
    pub scores: String,
    /// How long it's been up.
    pub uptime: String,
    /// Where players join, if it's public.
    pub address: String,
    /// Where it keeps its games' films, when it records them (D21).
    pub films: Option<String>,
    /// Which of Huragok's readers of it are unverified (D31), as the window's row says it: `unverified: console,
    /// status.json`; `""` with none.
    pub unverified: String,
    /// The reader that tells its game is one of them: its game is marked `(unverified)`, as the window marks it.
    pub game_unverified: bool,
    /// Its `dedicated.toml` has the vote gate on, as Vergil last read it (none: not known): the rules editor says when a
    /// rule on the gate runs where it isn't.
    pub gate: Option<bool>,
}

/// What to carry out.
#[derive(Clone, Debug)]
pub enum Effect {
    /// Send this request; hand back what came of it as [`Input::Http`].
    Http {
        /// Its number.
        id: u64,
        /// The request.
        call: Call,
    },
    /// Connect the gateway (closing one that's open), asking for these intents.
    Connect {
        /// The token.
        token: Token,
        /// The intents' bits.
        intents: u64,
    },
    /// Close the gateway.
    Disconnect,
    /// The bot's presence (the gateway's op 3 `d`).
    Presence(Value),
    /// Run an in-game command as this member (Vergil's `discord`), and hand its answer back with
    /// [`Bot::answered`].
    Vergil {
        /// What the answer is for.
        ask: u64,
        /// Who.
        member: vergil::Member,
        /// The command.
        word: String,
        /// Its words.
        rest: String,
        /// What a mute silences, as a form here picked it (`/mute`'s and a ticket card's **silence**): never words in
        /// what's typed.
        kind: vergil::MuteKind,
    },
    /// A private line for a player in game.
    Tell {
        /// The server.
        server: i64,
        /// Their player ID.
        player: String,
        /// The line.
        text: String,
    },
    /// A player moved to a team with the console's `team` (Sides): Vergil's to send (never alongside a `!respawn`).
    Team {
        /// The server.
        server: i64,
        /// Their player ID.
        player: String,
        /// `red` or `blue`.
        team: String,
    },
    /// A server started, stopped, restarted or its countdown called off, as a member asked from Discord: hand the
    /// outcome back with [`Bot::power_answered`].
    Power {
        /// What the answer is for.
        ask: u64,
        /// The server.
        server: i64,
        /// `start`, `stop`, `restart` or `cancel`.
        action: String,
        /// Who asked, as the record names them.
        by: String,
        /// Why, as players read it.
        reason: String,
    },
    /// A server card's Check for updates: Huragok's newer version asked of GitHub, Project Reclaimer's newest said;
    /// hand what came back with [`Bot::updates_checked`].
    CheckUpdates {
        /// What the answer is for.
        ask: u64,
    },
    /// The bot's own commands players may type in game now (Vergil's `set_bot_commands`).
    BotCommands(Vec<vergil::BotCommand>),
    /// What a ban's message adds while appeals are taken here (Vergil's `set_appeal_note`): `None` while they aren't.
    AppealNote(Option<vergil::AppealNote>),
    /// Vergil's rules, names and ranks read again (a name allowed from Discord, a rank a link gave).
    ReloadVergil,
    /// An event rules editor's request (E9, P20: faculty edit rules here), carried out by Vergil as `by`, the channels
    /// the bot can post in handed with it; hand the answer back with [`Bot::rules_answered`].
    Rules {
        /// What the answer is for.
        ask: u64,
        /// Who asks, at the rank their roles give them.
        by: vergil::RuleBy,
        /// The request.
        edit: vergil::RuleEdit,
    },
    /// A line for the log (part HRGK).
    Log {
        /// How much it matters.
        level: Level,
        /// The line.
        text: String,
    },
}

/// How much a log line matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Only in the events table.
    Debug,
    /// What happened.
    Info,
    /// Look here.
    Warning,
    /// Something failed.
    Error,
}

/// Where the bot stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Switched off (`mode = "off"`), or the settings can't be used.
    Off,
    /// On, and waiting for something: a token, a login allowance, the host to fix what Discord refused.
    Waiting(String),
    /// Signing in.
    SigningIn,
    /// Connected, and in its Discord.
    Online,
}

impl Phase {
    /// In words.
    pub fn words(&self) -> String {
        match self {
            Phase::Off => "off".to_owned(),
            Phase::Waiting(why) => format!("waiting: {why}"),
            Phase::SigningIn => "signing in".to_owned(),
            Phase::Online => "online".to_owned(),
        }
    }
}

/// What's done with what comes of a request.
#[derive(Clone, Debug)]
pub(crate) enum Then {
    Nothing,
    /// `GET users/@me`: the token works.
    Me,
    /// `GET applications/@me`: the portal's switches.
    App,
    /// A ticket's card posted.
    Posted { ticket: i64, channel: String, thread: bool },
    /// A ticket's card edited.
    Edited { ticket: i64 },
    /// A ticket's thread made.
    Thread { ticket: i64, message: String },
    /// A message deleted (a ticket's old card, something tidied).
    Deleted { channel: String, message: String },
    /// A post or a log line: tidied after `remove_after` seconds.
    Line { channel: String, remove_after: Option<i64> },
    /// A change Discord took: what it now says kept under `key`, so it's sent again only when it changes.
    Stored { key: String, value: String },
    /// A kept post (the board, the Contact button, a feed channel's notice): its message kept under `key`.
    Kept { key: String, channel: String, pin: bool },
    /// A game's post that carried its kill feed as a file: kept as [`Then::Kept`], and from now Discord holds that
    /// kill feed, so the database keeps its own copy only 2 days more (D22, `game_kills.posted`).
    GameKept { key: String, channel: String, game: i64 },
    /// A kept post's edit.
    KeptEdit { key: String },
    /// An interaction answered; its answer goes after `lasts` (14 minutes at most: Discord's limit).
    Answered { token: String, lasts: Option<Duration> },
    /// The commands registered.
    Registered { guild: String, digest: String },
    /// What Discord has registered, read back.
    Registrations { guild: String },
    /// A DM's channel made: then the message.
    DmChannel { body: Value, what: String, then: Box<Then> },
    /// A DM that couldn't go: said on a ticket.
    Dm { ticket: Option<i64> },
    /// A Contact thread made.
    ContactThread { member: String, name: String, category: String, text: String },
    /// A Contact thread read, to see when anything was last said in it.
    ContactQuiet { ticket: i64 },
    /// A page of a closed Contact thread's messages, read for its transcript: what's been read so far (newest first)
    /// and how many pages.
    TranscriptPage { ticket: i64, thread: String, so_far: Vec<Value>, pages: u32 },
    /// A closed Contact thread's transcript posted where its card ends up: its link goes on the ticket.
    TranscriptKept { ticket: i64, channel: String },
    /// A member added to a Contact thread.
    ThreadMember,
    /// A ticket's thread archived or opened again: a 404 is the thread deleted.
    TicketThread { thread: String },
    /// A role given or taken (role sync).
    Role,
    /// A page of members, for role sync.
    Members { after: String, changed: usize },
    /// A file sent with a report, downloaded: then posted where its card will end up.
    ProofFetched { ticket: i64, who: String, name: String, url: String },
    /// That file posted: the card links to it.
    ProofKept { ticket: i64, who: String, name: String, url: String, channel: String },
}

/// A burst of one kind in one place: the first posted, the rest waiting for the window to end.
pub(crate) struct Burst {
    pub until: Instant,
    pub waiting: Vec<Card>,
}

/// What a request was, while it's on its way.
pub(crate) struct Flying {
    pub job: Job<Then>,
}

/// A command run as a member, waiting for Vergil's answer: what to do with it.
#[derive(Clone, Debug)]
pub(crate) enum Asked {
    /// Answer the interaction with what was said.
    Answer { interaction: Box<Interaction>, private: bool, cut: bool },
    /// A ticket's button: its lines from the ledger, then the answer if it didn't take.
    Button { interaction: Box<Interaction>, ticket: i64, action: String, after: i64, cut: bool, by: String },
    /// A request's Confirm or Deny from its card.
    Request { interaction: Box<Interaction>, ticket: i64, cut: bool },
    /// The first of two: the second is asked only if this one took; if it didn't, they hear why and nothing more is
    /// done (a lift that's refused leaves no new kick behind it).
    Then { interaction: Box<Interaction>, next: Box<(vergil::Member, String, String, Asked)> },
    /// An answer that comes later than Discord's 3 seconds (`!checkip`: every server asked, P13): "thinking…" went at
    /// once, privately; the answer takes its place.
    Later { interaction: Box<Interaction>, cut: bool },
}

/// How often the settings are read again.
const RELOAD_EVERY: Duration = Duration::from_secs(2);
/// A setting that needs a new sign-in waits this long: the answer to whoever switched it goes first, and several quick
/// switches are one sign-in.
const SIGN_IN_AFTER: Duration = Duration::from_secs(2);
/// Commands Discord wouldn't take (or say what's there) are tried again this often.
const COMMANDS_RETRY: Duration = Duration::from_secs(300);
/// How long Huragok's start waits for the bot to be in its Discord to say it (the Python version waited 45 s for
/// every part before saying it at all; a sign-in that took longer still says it).
const STARTED_HELD: Duration = Duration::from_secs(300);
/// How often the ledger and the rest are followed.
const FOLLOW_EVERY: Duration = Duration::from_secs(2);
/// How often tickets are swept: stale ones filed, cards Discord wouldn't edit tried again, tidying.
const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// Signing in again after a connection's lost, further apart each time (the Python version's CONNECT_WAITS).
const CONNECT_WAITS: [u64; 5] = [15, 30, 60, 120, 300];

/// The bot's own commands players type in game (offered while the bot runs and what each needs is switched on), at
/// the ranks the rank review's table gives them (`design/commands.md`), unless `command_ranks` says otherwise.
pub const BOT_COMMANDS: [vergil::BotCommand; 7] = {
    use vergil::{BotCommand, Rank};
    [
        BotCommand { name: "mods", usage: "", help: "Which staff are on the servers now", rank: Rank::Player },
        BotCommand { name: "calladmin", usage: "[why]", help: "Call the staff on Discord", rank: Rank::Player },
        BotCommand { name: "report", usage: "<player> [why]", help: "Tell the staff on Discord about a player", rank: Rank::Player },
        BotCommand { name: "reports", usage: "", help: "What's open for staff on Discord: reports and calls, on every server", rank: Rank::Moderator },
        BotCommand { name: "side", usage: "[red | blue]", help: "Your team in every game: you're put on it as each game goes", rank: Rank::Member },
        BotCommand { name: "togglesides", usage: "", help: "Being put on your side, off or on again", rank: Rank::Member },
        BotCommand { name: "link", usage: "", help: "Your stats under your name on Discord: a code, told only to you, to give /link there", rank: Rank::Player },
    ]
};

/// The bot.
pub struct Bot {
    pub(crate) settings: Settings,
    settings_rows: Vec<(String, String)>,
    pub(crate) token: Option<Token>,
    pub(crate) phase: Phase,
    pub(crate) facts: Facts,
    pub(crate) outbox: Outbox<Then>,
    flying: HashMap<u64, Flying>,
    next_id: u64,
    /// Targets Discord refused (a channel, the member list, threads): not asked again until Discord is read again.
    pub(crate) blocked: BTreeMap<String, String>,
    pub(crate) servers: BTreeMap<i64, ServerNow>,
    pub(crate) out: Vec<Effect>,
    pub(crate) bursts: HashMap<(String, Option<i64>), Burst>,
    /// A press's act on a player, for that ticket: (player, member) -> (ticket, until, how many).
    pub(crate) expecting: HashMap<(String, String), (i64, Instant, u32)>,
    /// Messages right-clicked to report, while the reporter fills in why: (member, the form's id) -> (its author's
    /// ID, their name, what it said, when). Discord hands the words over with the right-click alone (Message Content
    /// or not), never with the form.
    pub(crate) quoted: HashMap<(String, String), (String, String, String, Instant)>,
    /// Cards Discord wouldn't edit just now (30046): tried again by the sweep.
    pub(crate) dirty: HashSet<i64>,
    /// Cards that won't post: how many tries, and when next.
    pub(crate) reposts: HashMap<i64, (u32, Instant)>,
    /// Someone told another got there first: (ticket, member) -> when.
    pub(crate) warned: HashMap<(i64, String), Instant>,
    /// Interactions waiting for Vergil's answer.
    pub(crate) asked: HashMap<u64, Asked>,
    pub(crate) next_ask: u64,
    /// Sides' moves waiting, by server: (player, team), one every 2.5 s.
    pub(crate) side_moves: HashMap<i64, VecDeque<(String, String)>>,
    /// When each server's last side move went.
    pub(crate) side_moved: HashMap<i64, Instant>,
    /// Moves sent and not seen yet: (server, player) → (team, when); they're told once it shows.
    pub(crate) side_sent: HashMap<(i64, String), (String, Instant)>,
    /// Faculty picked on the Faculty panel, waiting for the extra confirm giving faculty asks (D24): by who picked
    /// them, the whole list they picked (one each: faculty alone can press, ten at most).
    pub(crate) faculty_asked: HashMap<String, Vec<String>>,
    /// Event rules editors' requests on their way to Vergil, by their ask: where the answer goes (E9 stage 6).
    pub(crate) ruling: HashMap<u64, crate::rules_editor::RuleAsk>,
    /// When the sides were last looked at, by server.
    pub(crate) sides_looked: HashMap<i64, Instant>,
    /// Who's been seen on their side this game, by server: (the game's start, them). One who then switches by
    /// themselves is left alone for the rest of the game, unless their side's forced.
    pub(crate) sides_seen: HashMap<i64, (i64, HashSet<String>)>,
    /// The leaders' top roles: (role, their players), and when they were worked out.
    pub(crate) top_holders: Option<(Instant, TopHolders)>,
    /// The server cards waiting for the service's answer: (the interaction's token, its ID, the server).
    pub(crate) powering: HashMap<u64, (String, String, i64)>,
    /// Private answers to take down: (token, when).
    pub(crate) answers_to_tidy: VecDeque<(String, Instant)>,
    /// Registrations made lately (4 in 120 s, measured on Discord).
    pub(crate) registrations: VecDeque<Instant>,
    pub(crate) commands_due: bool,
    /// A join with no name yet (0.10), waiting for it: (server, player) -> the join's data and when.
    pub(crate) unnamed: HashMap<(i64, String), (Value, Instant)>,
    /// The feed channels' lines waiting: channel -> lines.
    pub(crate) feed_lines: BTreeMap<String, crate::serverfeed::Waiting>,
    /// When each game began (for its length).
    pub(crate) games: HashMap<i64, i64>,
    pub(crate) said: HashSet<String>,
    reloaded: Option<Instant>,
    /// When to sign in again for an intent a setting changed (several quick switches are one sign-in).
    sign_in_at: Option<Instant>,
    /// The intents the gateway was last asked for.
    signed_in_with: u64,
    /// The commands couldn't be registered: when to try again, and why (shown on the Discord page meanwhile).
    commands_retry: Option<(Instant, String)>,
    /// Posts given a nonce.
    nonces: u64,
    /// When each extra (bio, nickname, names, topics, voice, seeding) was last looked at.
    pub(crate) extras_at: HashMap<String, Instant>,
    /// Each server's count as /notify last saw it.
    pub(crate) notify_seen: HashMap<i64, usize>,
    /// When the leaderboards were last brought up to date, and what they were of.
    pub(crate) boards_kept: Option<(Instant, String)>,
    /// Huragok's start, held until the bot is in its Discord (the version, and when Huragok started).
    pub(crate) started: Option<(String, Instant)>,
    followed: Option<Instant>,
    swept: Option<Instant>,
    pub(crate) boarded: Option<Instant>,
    pub(crate) presence_at: Option<Instant>,
    pub(crate) presence_line: usize,
    pub(crate) roles_looked: Option<Instant>,
    pub(crate) roles_due: bool,
    connect_at: Option<Instant>,
    connect_tries: usize,
    connected_at: Option<Instant>,
    pub(crate) app_read: bool,
    /// Discord refused the token: nothing more is sent with it, what waits kept for a new one (audit 2026-12-07, C7).
    token_refused: bool,
    pub(crate) waiting_long: Option<(Instant, String)>,
    /// What each choice offered as someone typed stands for (a salted stand-in, never a player ID).
    pub(crate) chosen: crate::interactions::Chosen,
    pub(crate) salt: String,
}

impl Default for Bot {
    fn default() -> Bot {
        Bot::new()
    }
}

impl Bot {
    /// A bot with the defaults: off until [`Bot::boot`] reads what's stored.
    pub fn new() -> Bot {
        Bot {
            settings: Settings::default(),
            settings_rows: Vec::new(),
            token: None,
            phase: Phase::Off,
            facts: Facts::default(),
            outbox: Outbox::default(),
            flying: HashMap::new(),
            next_id: 0,
            blocked: BTreeMap::new(),
            servers: BTreeMap::new(),
            out: Vec::new(),
            bursts: HashMap::new(),
            expecting: HashMap::new(),
            quoted: HashMap::new(),
            dirty: HashSet::new(),
            reposts: HashMap::new(),
            warned: HashMap::new(),
            asked: HashMap::new(),
            next_ask: 0,
            ruling: HashMap::new(),
            powering: HashMap::new(),
            side_moves: HashMap::new(),
            side_moved: HashMap::new(),
            side_sent: HashMap::new(),
            faculty_asked: HashMap::new(),
            sides_looked: HashMap::new(),
            sides_seen: HashMap::new(),
            top_holders: None,
            answers_to_tidy: VecDeque::new(),
            registrations: VecDeque::new(),
            commands_due: false,
            unnamed: HashMap::new(),
            feed_lines: BTreeMap::new(),
            games: HashMap::new(),
            said: HashSet::new(),
            reloaded: None,
            sign_in_at: None,
            signed_in_with: 0,
            commands_retry: None,
            started: None,
            boards_kept: None,
            nonces: 0,
            extras_at: HashMap::new(),
            notify_seen: HashMap::new(),
            followed: None,
            swept: None,
            boarded: None,
            presence_at: None,
            presence_line: 0,
            roles_looked: None,
            roles_due: true,
            connect_at: None,
            connect_tries: 0,
            connected_at: None,
            app_read: false,
            token_refused: false,
            waiting_long: None,
            chosen: VecDeque::new(),
            salt: String::new(),
        }
    }

    /// What one message may carry in files here, in bytes: 10 MiB, 50 MiB in a Discord boosted to tier 2, 100 MiB at
    /// tier 3 (Discord's limits for a bot's upload, as of 2025).
    pub fn upload_limit(&self) -> usize {
        const MIB: usize = 1024 * 1024;
        match self.facts.guild.as_ref().and_then(|g| g.premium_tier) {
            Some(3) => 100 * MIB,
            Some(2) => 50 * MIB,
            _ => 10 * MIB,
        }
    }

    /// A post with files (D21: a finished game's report with its kill feed and theater film) into a channel (a
    /// `[channels]` name or an ID): what fits goes with it, what doesn't is said in it. Kept like any post: the
    /// outbox's pace, the refusal guard; Discord's attachment addresses expire, so none is ever kept.
    pub fn post_with_files(&mut self, cx: &Cx<'_>, channel: &str, mut body: Value, files: Vec<crate::rest::File>, what: &str) {
        let id = self.channel_id(channel);
        if id.is_empty() || self.blocked.contains_key(&format!("channel:{id}")) {
            return;
        }
        let files = self.attach(&mut body, files);
        let call = Call::new(Method::Post, format!("channels/{id}/messages"), Some(body)).with_files(files);
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{id}"), what, Then::Nothing).tagged(format!("channel:{id}")));
    }

    /// The files that fit in one post (D21), in order; each one that doesn't is said at the end of the post's text
    /// (`content`) and left out, so a file too big never fails the post.
    pub fn attach(&self, body: &mut Value, files: Vec<crate::rest::File>) -> Vec<crate::rest::File> {
        let limit = self.upload_limit();
        let mut room = limit;
        let mut kept = Vec::new();
        let mut said = Vec::new();
        for file in files.into_iter().take(10) {
            if file.len() <= room {
                room -= file.len();
                kept.push(file);
            } else {
                said.push(left_out(&file.name, file.len() as u64, limit));
            }
        }
        if !said.is_empty() {
            let before = body.get("content").and_then(Value::as_str).unwrap_or("").to_owned();
            let text = if before.is_empty() { said.join("\n") } else { format!("{before}\n{}", said.join("\n")) };
            body["content"] = Value::String(crate::clean::cut(&text, 2000));
        }
        kept
    }

    /// The token, for the runner's requests (never shown: its `Debug` hides it).
    pub fn token(&self) -> Option<&Token> {
        self.token.as_ref()
    }

    /// The host's token (Huragok's command or window): kept as the secret `discord_token` and read again at once, so a
    /// changed one signs in again. Empty: forgotten. What's said back never holds it.
    pub fn set_token(&mut self, cx: &Cx<'_>, token: &str) -> Result<String, String> {
        let token = Token::new(token);
        let text = token.expose();
        if text.is_empty() {
            store::forget_secret(cx.db, "discord_token").map_err(|e| format!("couldn't forget it ({e})"))?;
            self.reload(cx, false);
            return Ok("the bot's token is forgotten".to_owned());
        }
        // A bot token is three parts with dots between, each of letters, digits, - and _: never said back if not
        let parts: Vec<&str> = text.split('.').collect();
        let looks_right = parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        if !looks_right {
            return Err("that isn't a bot token: copy it from the Discord Developer Portal (the Bot page, Reset Token)".to_owned());
        }
        store::set_secret(cx.db, "discord_token", text, cx.clock.wall).map_err(|e| format!("couldn't keep it ({e})"))?;
        self.reload(cx, false);
        let next = if self.settings.mode() == "bot" { "it signs in with it now" } else { "switch the bot on to sign in" };
        // D27: the invite, at once, asking for exactly what the features turned on need
        let invite = self.invite().map(|link| format!("\nInvite it to your Discord (it asks for exactly what's on): {link}")).unwrap_or_default();
        Ok(format!("the bot's token is kept; {next}{invite}"))
    }

    /// Switched on or off by the host (the `mode` setting), acted on at once.
    pub fn switch(&mut self, cx: &Cx<'_>, on: bool) -> String {
        let value = Value::String(if on { "bot" } else { "off" }.to_owned());
        if let Err(e) = store::set_setting(cx.db, "mode", &value, cx.clock.wall) {
            return format!("couldn't switch it ({e})");
        }
        self.reload(cx, false);
        match (on, &self.phase) {
            (false, _) => "the bot is off".to_owned(),
            (true, Phase::Waiting(why)) => format!("the bot is on, but waiting: {why}"),
            (true, _) => "the bot is on: it signs in now".to_owned(),
        }
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Where it stands.
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// What Discord says is true.
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// What to carry out, in order.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }

    /// What waits in the outbox, most urgent first, how many are on their way, and how long everything's paused.
    pub fn waiting(&self, now: Instant) -> (Vec<String>, usize, Option<Duration>) {
        (self.outbox.listed().into_iter().map(|(what, _)| what.to_owned()).collect(), self.outbox.in_flight(), self.outbox.paused(now))
    }

    /// When to come back for the outbox (a bucket free again), if anything's waiting that [`Bot::poll`] would send:
    /// nothing while it's held (switched off, or the token refused), or the service's loop would come back at once,
    /// for good, to send nothing.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        if self.held() {
            return None;
        }
        self.outbox.due(now)
    }

    /// Whether the outbox is held: nothing is sent while the bot's switched off or its token was refused (C7).
    fn held(&self) -> bool {
        matches!(self.phase, Phase::Off) || self.token_refused
    }

    /// Huragok is closing: every burst still waiting is said now, and whatever's free to go is sent. The service then
    /// gives it a few seconds, while [`Bot::draining`] says so, before the bot's connections close.
    pub fn stopping(&mut self, cx: &Cx<'_>) {
        for burst in self.bursts.values_mut() {
            burst.until = cx.clock.mono;
        }
        self.flush_bursts(cx);
        self.poll(cx.clock.mono);
    }

    /// Closing: whether to wait until `deadline` for what's left (something on its way, or a request whose channel is
    /// free by then).
    pub fn draining(&self, now: Instant, deadline: Instant) -> bool {
        !self.held() && self.outbox.draining(now, deadline)
    }

    pub(crate) fn log(&mut self, level: Level, text: impl Into<String>) {
        self.out.push(Effect::Log { level, text: text.into() });
    }

    /// Said once (until it's forgotten): a problem that would otherwise be said every tick.
    pub(crate) fn say_once(&mut self, key: &str, level: Level, text: impl Into<String>) {
        if self.said.insert(key.to_owned()) {
            self.log(level, text);
        }
    }

    // ---- starting, the settings, the token ---------------------------------------------------------------------

    /// Reads what's stored and starts as it says.
    pub fn boot(&mut self, cx: &Cx<'_>) {
        self.reload(cx, true);
        self.retired_once(cx);
        self.start_following(cx);
    }

    /// What an update retired that this install had set, said once and then forgotten: the keyword calls
    /// (`feed.calls.words`, schema 8 kept how many words there were; decided 3 December 2026).
    fn retired_once(&mut self, cx: &Cx<'_>) {
        let words: Option<String> = cx.db.query_row("SELECT value FROM meta WHERE key = 'calls_words_retired'", [], |r| r.get(0)).ok();
        if let Some(words) = words {
            let count = if words == "1" { "1 word".to_owned() } else { format!("{words} words") };
            self.log(
                Level::Warning,
                format!(
                    "The bot's keyword calls are retired (feed.calls.words had {count}): Vergil's findings read calls for staff from \
                     chat by a sentence's shape now, posted by the findings feed, so the same call would have been posted twice. \
                     Switch the findings feed on (/huragok setup, What it does) if it isn't."
                ),
            );
            let _ = cx.db.execute("DELETE FROM meta WHERE key = 'calls_words_retired'", []);
        }
    }

    /// The settings and the token read again; what changed acted on (a token or an intent changed signs in again; a
    /// guild changed registers the commands again).
    pub fn reload(&mut self, cx: &Cx<'_>, first: bool) {
        self.reloaded = Some(cx.clock.mono);
        let rows: Vec<(String, String)> = cx
            .db
            .prepare("SELECT key, value FROM settings WHERE scope = 'discord' ORDER BY key")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        let kinds: i64 = cx.db.query_row("SELECT COUNT(*) + COALESCE(SUM(length(kind || COALESCE(channel, '') || COALESCE(colour, '') || COALESCE(ping, '') || COALESCE(closes_to, '') || COALESCE(shape, '') || COALESCE(silent, 2) || COALESCE(post, 2) || COALESCE(part, ''))), 0) FROM discord_kinds", [], |r| r.get(0)).unwrap_or(0);
        let mut seen = rows.clone();
        seen.push(("~kinds".into(), kinds.to_string()));
        let token = store::secret(cx.db, "discord_token").map(|t| Token::new(&t)).filter(|t| !t.expose().is_empty());
        if !first && seen == self.settings_rows && token == self.token {
            return;
        }
        let before = self.settings.clone();
        self.settings = Settings::load(cx.db);
        self.outbox.long_wait = self.settings.limit("wait_seconds");
        self.settings_rows = seen;
        for problem in self.settings.problems.clone() {
            self.say_once(&format!("problem:{problem}"), Level::Warning, problem);
        }
        // A switch turned on that needs what the portal hasn't granted (once the portal's been read)
        for needed in self.intents_needed() {
            self.say_once(&format!("intent:{needed}"), Level::Warning, format!("Discord: {needed}"));
        }
        // A changed setting is worth another try at what was refused
        if !first {
            self.blocked.clear();
            self.log(Level::Info, "the Discord settings changed");
        }
        let token_changed = token != self.token;
        self.token = token;
        let mode = self.settings.mode();
        if mode != "bot" {
            if self.phase != Phase::Off {
                self.stop("switched off");
            }
            self.phase = Phase::Off;
            self.offer_commands();
            return;
        }
        if self.token.is_none() {
            self.out.push(Effect::Disconnect);
            self.phase = Phase::Waiting("there's no token: put the bot's token in Huragok (the secret discord_token)".to_owned());
            self.offer_commands();
            return;
        }
        let guild_changed = before.guild() != self.settings.guild();
        if first || token_changed || matches!(self.phase, Phase::Off) {
            self.sign_in(cx);
        } else if self.intents() != self.intents_of(&before) {
            self.sign_in_at = Some(cx.clock.mono + SIGN_IN_AFTER);
            self.commands_due = true;
        } else if guild_changed {
            self.facts.guild = None;
            self.commands_due = true;
            self.signed_in_with = self.intents();
            self.out.push(Effect::Connect { token: self.token.clone().expect("checked"), intents: self.intents() });
        } else {
            self.commands_due = true;
        }
        self.offer_commands();
    }

    /// The intents the bot asks for: its Discord (always); the members' list for role sync, and Message Content for
    /// Contact's transcripts (D22), each when the portal's switch allows it (asked only when it's on there, or
    /// Discord refuses the whole connection).
    pub fn intents(&self) -> u64 {
        self.intents_of(&self.settings)
    }

    fn intents_of(&self, settings: &Settings) -> u64 {
        const GUILDS: u64 = 1;
        const GUILD_MEMBERS: u64 = 1 << 1;
        const MESSAGE_CONTENT: u64 = 1 << 15;
        let allowed = |flag: u64| self.facts.flags.is_none() || self.facts.intent_on(flag);
        let members = settings.on("roles.sync") && allowed(crate::facts::MEMBERS);
        let content = transcripts_wanted(settings) && allowed(crate::facts::MESSAGE_CONTENT);
        GUILDS | if members { GUILD_MEMBERS } else { 0 } | if content { MESSAGE_CONTENT } else { 0 }
    }

    /// The privileged intents what's switched on needs and the developer portal hasn't granted, in the host's words:
    /// for `/huragok check`, the window's Discord page and a warning in the log (D22). Nothing until the portal's
    /// switches are read.
    pub fn intents_needed(&self) -> Vec<String> {
        let mut needed = Vec::new();
        let Some(flags) = self.facts.flags else { return needed };
        if self.settings.on("roles.sync") && flags & crate::facts::MEMBERS == 0 {
            needed.push(
                "Rank roles need Server Members Intent: switch it on on the developer portal's Bot page (Privileged Gateway Intents), or switch role sync off".to_owned(),
            );
        }
        if transcripts_wanted(&self.settings) && flags & crate::facts::MESSAGE_CONTENT == 0 {
            needed.push(
                "Contact's transcripts need Message Content Intent: switch it on on the developer portal's Bot page (Privileged Gateway Intents), or switch contact.transcript off. Until then a closed thread keeps no transcript".to_owned(),
            );
        }
        needed
    }

    /// Signing in: the token and the portal's switches read first, through the outbox, so a bad token or a missing
    /// switch never costs one of the day's logins.
    fn sign_in(&mut self, cx: &Cx<'_>) {
        self.out.push(Effect::Disconnect);
        self.phase = Phase::SigningIn;
        self.app_read = false;
        self.token_refused = false; // a new token, or another try: what waited goes once it's taken
        self.facts = Facts::default();
        self.connect_at = None;
        self.put(cx, Queued::new(Call::get("users/@me"), Priority::Alert, "app", "reading the bot's own account", Then::Me).keyed("me").gap(Duration::ZERO));
        self.put(cx, Queued::new(Call::get("applications/@me"), Priority::Alert, "app", "reading the developer portal's switches", Then::App).keyed("app").gap(Duration::ZERO));
    }

    /// The gateway connected, if today's logins allow (Discord resets a token at 1,000 a day).
    fn connect(&mut self, cx: &Cx<'_>) {
        let Some(token) = self.token.clone() else { return };
        let allowed = self.settings.limit("logins_per_day") as i64;
        let used = self.logins_today(cx);
        if used >= allowed {
            self.phase = Phase::Waiting(format!(
                "the bot signed in {used} times today (limits.logins_per_day): it stays off until tomorrow, because Discord \
                 resets a token at 1,000. Something keeps restarting it"
            ));
            self.log(Level::Error, format!("Discord: {}", self.phase.words()));
            self.connect_at = Some(Self::tomorrow(cx));
            return;
        }
        self.phase = Phase::SigningIn;
        self.signed_in_with = self.intents();
        self.out.push(Effect::Connect { token, intents: self.intents() });
    }

    fn day(cx: &Cx<'_>) -> i64 {
        cx.clock.wall.div_euclid(86_400)
    }

    /// A minute into the next UTC day, when the day's logins start again: it signs in by itself then, as it says it
    /// will (audit 2026-12-07, C8).
    fn tomorrow(cx: &Cx<'_>) -> Instant {
        cx.clock.mono + Duration::from_secs((86_400 - cx.clock.wall.rem_euclid(86_400)) as u64 + 60)
    }

    /// Logins counted today (UTC).
    pub fn logins_today(&self, cx: &Cx<'_>) -> i64 {
        let Ok(Some((_, Some(value), _))) = store::post(cx.db, "logins") else { return 0 };
        let value: Value = serde_json::from_str(&value).unwrap_or(Value::Null);
        if value.get("day").and_then(Value::as_i64) == Some(Self::day(cx)) { value.get("count").and_then(Value::as_i64).unwrap_or(0) } else { 0 }
    }

    /// A login counted (each READY: twilight signs in again by itself). False once past the day's allowance: the
    /// gateway's closed, until tomorrow.
    fn count_login(&mut self, cx: &Cx<'_>) -> bool {
        let count = self.logins_today(cx) + 1;
        let value = json!({"day": Self::day(cx), "count": count}).to_string();
        let _ = store::set_post(cx.db, "logins", None, Some(&value), cx.clock.wall);
        if count > self.settings.limit("logins_per_day") as i64 {
            self.out.push(Effect::Disconnect);
            self.phase = Phase::Waiting(format!(
                "the bot signed in {count} times today (limits.logins_per_day): it stays off until tomorrow, because Discord resets a token at 1,000. Something keeps restarting it"
            ));
            self.log(Level::Error, format!("Discord: {}", self.phase.words()));
            self.connect_at = Some(Self::tomorrow(cx));
            return false;
        }
        true
    }

    /// Switched off: the gateway closed, what's waiting dropped.
    fn stop(&mut self, why: &str) {
        self.out.push(Effect::Disconnect);
        for job in self.outbox.clear() {
            self.failed(None, job.then, &Outcome::Unreachable(why.to_owned()));
        }
        self.facts = Facts::default();
    }

    /// The bot's own commands players type in game, while it's on and they reach someone.
    fn offer_commands(&mut self) {
        let on = self.settings.mode() == "bot" && self.token.is_some();
        let offered = |name: &str| match name {
            "mods" => true,
            "calladmin" => self.settings.feed_on("calls"),
            "report" => self.settings.on("reports.enabled") && self.settings.list("reports.from").iter().any(|f| f == "game"),
            "reports" => self.settings.feed_on("calls") || self.settings.on("reports.enabled"),
            "side" | "togglesides" => self.settings.on("sides.enabled"),
            "link" => self.settings.on("link.enabled"),
            _ => false,
        };
        let commands: Vec<vergil::BotCommand> = if on { BOT_COMMANDS.iter().filter(|c| offered(c.name)).cloned().collect() } else { Vec::new() };
        self.out.push(Effect::BotCommands(commands));
        let text = self.settings.text("appeals.in_reason").trim().to_owned();
        let note = (on && self.settings.on("appeals.enabled") && !text.is_empty()).then(|| vergil::AppealNote { text, kinds: self.settings.list("appeals.for") });
        self.out.push(Effect::AppealNote(note));
    }

    // ---- the outbox ------------------------------------------------------------------------------------------

    /// How many jobs that are this (their `what`) wait or are on their way.
    pub(crate) fn waiting_as(&self, what: &str) -> usize {
        self.outbox.waiting_as(what) + self.flying.values().filter(|f| f.job.what == what).count()
    }

    /// A job in; whatever is free to go now goes.
    pub(crate) fn put(&mut self, cx: &Cx<'_>, mut job: Queued<Then>) {
        // A post carries a nonce Discord enforces, the same on every try: one that went through but whose answer was
        // lost is found again, never posted twice
        let segments: Vec<&str> = job.call.path.split('/').collect();
        if job.call.method == Method::Post
            && segments.len() == 3
            && segments[0] == "channels"
            && segments[2] == "messages"
            && let Some(body) = job.call.body.as_mut().and_then(Value::as_object_mut)
            && !body.contains_key("nonce")
        {
            self.nonces += 1;
            let nonce: String = format!("h{:x}{:x}", cx.clock.wall, self.nonces).chars().take(25).collect();
            body.insert("nonce".to_owned(), json!(nonce));
            body.insert("enforce_nonce".to_owned(), json!(true));
        }
        if self.blocked.contains_key(&job.tag) && !job.tag.is_empty() {
            self.failed(None, job.then, &Outcome::Refused { status: 403, code: 0, text: "refused before, until Discord is read again".to_owned() });
            return;
        }
        if let Some(dropped) = self.outbox.put(job) {
            self.log(Level::Warning, format!("Too much is waiting to go to Discord; dropped {dropped}"));
        }
        self.poll(cx.clock.mono);
    }

    /// Whatever is free to go, sent.
    pub fn poll(&mut self, now: Instant) {
        if self.held() {
            return;
        }
        let mut expired = Vec::new();
        while let Some(job) = self.outbox.next(now, &mut expired) {
            self.next_id += 1;
            let id = self.next_id;
            self.out.push(Effect::Http { id, call: job.call.clone() });
            self.flying.insert(id, Flying { job });
        }
        for what in expired {
            self.log(Level::Info, format!("{what} is out of date, so it isn't posted"));
        }
    }

    /// What came of a request.
    fn http(&mut self, cx: &Cx<'_>, id: u64, outcome: Outcome) {
        let Some(Flying { job }) = self.flying.remove(&id) else { return };
        let tag = job.tag.clone();
        match self.outbox.finished(job, outcome, cx.clock.mono) {
            Verdict::Done(job, outcome) => {
                if let Outcome::Fetched(bytes) = outcome {
                    self.fetched(cx, job.then, bytes);
                    return;
                }
                let data = outcome.data().cloned().unwrap_or(Value::Null);
                // Each change Discord took, in the events table alone (a host's test on a machine nobody else sees has
                // its proof there): what it was, and the message it made or changed
                if job.call.method != Method::Get {
                    let message = data.get("id").and_then(Value::as_str).map(|id| format!(", message {id}")).unwrap_or_default();
                    let files = data.get("attachments").and_then(Value::as_array).map_or(0, Vec::len);
                    let files = if files > 0 { format!(", with {files} file{}", if files == 1 { "" } else { "s" }) } else { String::new() };
                    self.log(Level::Debug, format!("Discord took {}{message}{files}", job.what));
                }
                self.done(cx, job.then, data);
            }
            Verdict::Again { long: Some(seconds), what } => {
                let text = format!("Discord asked it to wait {:.0} minutes before {what}", seconds / 60.0);
                self.waiting_long = Some((cx.clock.mono + Duration::from_secs_f64(seconds), text.clone()));
                self.log(Level::Warning, text);
            }
            Verdict::Again { .. } => {}
            Verdict::GaveUp(job, outcome) => {
                self.log(Level::Warning, format!("{}; gave up on {}", outcome.said(), job.what));
                self.failed(Some(cx), job.then, &outcome);
            }
            Verdict::Refused(job, outcome) => {
                if let Outcome::BadToken(why) = &outcome {
                    // Nothing more goes with it (each would be refused, a guard's worth of 401s): what waits is kept
                    // until the host puts a new token in, and it's said once
                    if !self.token_refused {
                        self.token_refused = true;
                        self.out.push(Effect::Disconnect);
                        self.phase = Phase::Waiting(format!("Discord refused the token: put the right one in Huragok ({why})"));
                        self.log(Level::Error, format!("Discord: {}", self.phase.words()));
                    }
                    self.failed(Some(cx), job.then, &outcome);
                    return;
                }
                let handled = self.failed(Some(cx), job.then, &outcome);
                if !handled {
                    self.log(Level::Warning, format!("Discord refused {}: {}", job.what, outcome.said()));
                }
                // The refusal guard: a 401, 403 or 404 about a place stops it being asked again until Discord's read
                // again or the settings change (10,000 refusals in 10 minutes bans this computer's address). A 400
                // is one bad card, and says nothing about the channel.
                if matches!(outcome.status(), 401 | 403 | 404) && !tag.is_empty() && !handled {
                    let why = outcome.said();
                    self.say_once(&format!("blocked:{tag}"), Level::Warning, format!("Discord refused {tag}: {why}; nothing more goes there until Discord's read again"));
                    self.blocked.insert(tag.clone(), why);
                    for gone in self.outbox.drop_bucket(&tag) {
                        self.failed(None, gone.then, &outcome);
                    }
                }
            }
        }
        self.poll(cx.clock.mono);
    }

    /// What a request was for, done.
    fn done(&mut self, cx: &Cx<'_>, then: Then, data: Value) {
        match then {
            Then::ProofKept { ticket, who, name, channel, .. } => {
                let message = data.get("id").map(crate::model::id_of).unwrap_or_default();
                let link = format!("https://discord.com/channels/{}/{channel}/{message}", self.settings.guild());
                self.proof_kept(cx, ticket, &who, &name, &link);
            }
            Then::ProofFetched { .. } => {}
            Then::Nothing | Then::ThreadMember | Then::Role | Then::TicketThread { .. } => {}
            Then::Me => {
                self.facts.user = serde_json::from_value::<User>(data).ok();
            }
            Then::App => {
                self.facts.application = data.get("id").map(crate::model::id_of).unwrap_or_default();
                self.facts.flags = data.get("flags").and_then(Value::as_u64).or(Some(0));
                self.facts.bot_public = data.get("bot_public").and_then(Value::as_bool).unwrap_or(false);
                self.app_read = true;
                // What's switched on and the portal hasn't granted: said plainly, once
                for needed in self.intents_needed() {
                    self.say_once(&format!("intent:{needed}"), Level::Warning, format!("Discord: {needed}"));
                }
                if self.phase == Phase::SigningIn {
                    self.connect(cx);
                }
            }
            Then::Posted { ticket, channel, thread } => self.ticket_posted(cx, ticket, &channel, &data, thread),
            Then::Edited { ticket } => {
                self.reposts.remove(&ticket);
            }
            Then::Thread { ticket, message } => self.thread_made(cx, ticket, &message),
            Then::Deleted { channel, message } => {
                let _ = store::tidied(cx.db, &channel, &message);
            }
            Then::Stored { key, value } => {
                let _ = store::set_post(cx.db, &key, None, Some(&value), cx.clock.wall);
            }
            Then::Line { channel, remove_after } => {
                if let (Some(seconds), Some(message)) = (remove_after, data.get("id").map(crate::model::id_of)) {
                    let _ = store::tidy_later(cx.db, &channel, &message, cx.clock.wall + seconds, "its time was up");
                }
            }
            Then::Kept { key, channel, pin } => {
                let message = data.get("id").map(crate::model::id_of).unwrap_or_default();
                let _ = store::set_post(cx.db, &key, Some(&message), Some(&channel), cx.clock.wall);
                // A seeding ping is kept by its server (it goes when the server does) and still goes at its time
                if key.starts_with("news:seeding-wanted:")
                    && let Some(seconds) = self.settings.kind("seeding-wanted").remove_after
                    && !message.is_empty()
                {
                    let _ = store::tidy_later(cx.db, &channel, &message, cx.clock.wall + seconds, "its time was up");
                }
                if pin && !message.is_empty() {
                    let call = Call::new(Method::Put, format!("channels/{channel}/messages/pins/{message}"), None);
                    self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{channel}"), "pinning a feed channel's notice", Then::Nothing));
                }
            }
            Then::GameKept { key, channel, game } => {
                let message = data.get("id").map(crate::model::id_of).unwrap_or_default();
                let _ = store::set_post(cx.db, &key, Some(&message), Some(&channel), cx.clock.wall);
                if !message.is_empty() {
                    let _ = stats::kills::posted(cx.db, game, cx.clock.wall);
                }
            }
            Then::KeptEdit { .. } => {}
            Then::Answered { token, lasts } => {
                if let Some(lasts) = lasts {
                    self.answers_to_tidy.push_back((token, cx.clock.mono + lasts));
                }
            }
            Then::Registered { guild, digest } => {
                let _ = store::set_post(cx.db, &format!("commands:{guild}"), None, Some(&digest), cx.clock.wall);
                self.log(Level::Info, "Discord: the slash commands are registered");
                self.commands_retry = None;
                self.said.remove("commands-refused");
            }
            Then::Registrations { guild } => {
                self.commands_retry = None;
                self.registrations_read(cx, &guild, &data);
            }
            Then::DmChannel { body, what, then } => {
                let channel = data.get("id").map(crate::model::id_of).unwrap_or_default();
                let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
                self.put(cx, Queued::new(call, Priority::Answer, "dm", what, *then));
            }
            Then::Dm { .. } => {}
            Then::ContactThread { member, name, category, text } => self.contact_thread_made(cx, &member, &name, &category, &text, &data),
            Then::ContactQuiet { ticket } => self.contact_quiet(cx, ticket, &data),
            Then::TranscriptPage { ticket, thread, so_far, pages } => self.transcript_page(cx, ticket, &thread, so_far, pages, &data),
            Then::TranscriptKept { ticket, channel } => self.transcript_kept(cx, ticket, &channel, &data),
            Then::Members { after, changed } => self.members_read(cx, &after, changed, &data),
        }
    }

    /// What a request was for, failed (refused, given up on, or dropped). True when it's dealt with: nothing more to
    /// say, and the guard needn't hear of it.
    pub(crate) fn failed(&mut self, cx: Option<&Cx<'_>>, then: Then, outcome: &Outcome) -> bool {
        match then {
            Then::ProofFetched { ticket, who, name, url } | Then::ProofKept { ticket, who, name, url, .. } => {
                // A report's been made by now, whatever became of this: the file's pointed at, while Discord keeps it
                if let Some(cx) = cx {
                    self.proof_pointed_at(cx, ticket, &who, &name, &url);
                }
                true
            }
            Then::Edited { ticket } => {
                if outcome.code() == crate::rest::codes::TOO_MANY_EDITS {
                    self.dirty.insert(ticket); // only behind: the card catches up later, and a second is never posted
                    return true;
                }
                if outcome.status() == 404
                    && let Some(cx) = cx
                {
                    self.post_again(cx, ticket); // someone deleted the card: the ticket goes on
                    return true;
                }
                false
            }
            Then::Thread { ticket, message } => {
                if outcome.code() == crate::rest::codes::THREAD_ALREADY
                    && let Some(cx) = cx
                {
                    self.thread_made(cx, ticket, &message);
                }
                true // the card works without it, and Discuss can try again
            }
            Then::Deleted { channel, message } => {
                if let Some(cx) = cx
                    && matches!(outcome.status(), 404)
                {
                    let _ = store::tidied(cx.db, &channel, &message);
                }
                outcome.status() == 404
            }
            Then::KeptEdit { key } => {
                let too_many = outcome.code() == crate::rest::codes::TOO_MANY_EDITS;
                if key.starts_with("board:")
                    && (outcome.status() == 404 || too_many)
                    && let Some(cx) = cx
                {
                    self.board_edit_failed(cx, &key, too_many);
                    return true;
                }
                if outcome.status() == 404
                    && let Some(cx) = cx
                {
                    let _ = store::forget_post(cx.db, &key); // posted again at the next look, once an hour at most
                    return true;
                }
                too_many
            }
            Then::Answered { .. } => {
                // Too late (3 seconds) or answered twice: nothing more to do, and it says nothing about a channel
                self.log(Level::Warning, format!("an answer to someone in Discord didn't go: {}", outcome.said()));
                true
            }
            Then::Dm { ticket } => {
                if let (Some(cx), Some(ticket)) = (cx, ticket) {
                    let line = crate::texts::say(&self.settings, "appeals.no_dm", &[]);
                    self.add_line(cx, ticket, &line, false);
                    self.show(cx, ticket);
                }
                true
            }
            Then::DmChannel { then, .. } => self.failed(cx, *then, outcome),
            Then::Posted { ticket, .. } => {
                if let Some(cx) = cx {
                    self.repost_later(cx, ticket);
                }
                false
            }
            Then::Me | Then::App => {
                if !matches!(outcome, Outcome::BadToken(_)) {
                    self.phase = Phase::Waiting(format!("can't reach Discord just now ({}); trying again", outcome.said()));
                    self.connect_at = cx.map(|cx| cx.clock.mono + Duration::from_secs(CONNECT_WAITS[0]));
                }
                true
            }
            Then::Registered { .. } | Then::Registrations { .. } => {
                // Invited without applications.commands, Discord says no to both, and tells nobody when that's put
                // right: tried again now and then. A read-back Discord won't give goes by what was sent.
                let words = if outcome.status() == 403 {
                    "the bot isn't allowed to add its commands in its Discord: invite it again with the link /huragok check gives, which asks for applications.commands".to_owned()
                } else {
                    format!("the slash commands couldn't be registered: {}", outcome.said())
                };
                self.say_once("commands-refused", Level::Warning, format!("Discord: {words}"));
                if let Some(cx) = cx {
                    self.commands_retry = Some((cx.clock.mono + COMMANDS_RETRY, words));
                }
                true
            }
            Then::ContactThread { member, .. } => {
                if let Some(cx) = cx {
                    let _ = store::set_cooldown(cx.db, &format!("contact:{member}"), None);
                }
                false
            }
            Then::TranscriptPage { ticket, .. } | Then::TranscriptKept { ticket, .. } => {
                // Closing goes on either way: the ticket says there's no transcript, and why
                if let Some(cx) = cx {
                    let line = crate::texts::say(&self.settings, "contact.transcript_failed", &[("why", &outcome.said())]);
                    self.add_line(cx, ticket, &line, false);
                }
                true
            }
            Then::TicketThread { thread } => {
                // Deleted while nobody was looking (the bot offline): the ticket's discussion is no more (C12)
                if let Some(cx) = cx
                    && outcome.status() == 404
                {
                    self.thread_gone(cx, &thread);
                    return true;
                }
                false
            }
            Then::ContactQuiet { ticket } => {
                // Deleted: there's nothing to wait for
                if let Some(cx) = cx
                    && outcome.status() == 404
                {
                    self.contact_thread_gone(cx, ticket);
                }
                true
            }
            _ => false,
        }
    }

    // ---- what comes in ---------------------------------------------------------------------------------------

    /// One input.
    pub fn input(&mut self, cx: &Cx<'_>, input: Input) {
        match input {
            Input::Http { id, outcome } => self.http(cx, id, outcome),
            Input::Dispatch { event, data } => self.dispatch(cx, &event, data),
            Input::Closed { why, code, fatal } => self.closed(cx, &why, code, fatal),
        }
        self.poll(cx.clock.mono);
    }

    fn closed(&mut self, cx: &Cx<'_>, why: &str, code: Option<u16>, fatal: bool) {
        if matches!(self.phase, Phase::Off) {
            return;
        }
        let (waiting, retry) = match code {
            Some(4004) => ("Discord refused the token: put the right one in Huragok".to_owned(), false),
            Some(4013 | 4014) => (
                "Discord refused an intent: switch on Server Members Intent (for role sync) and Message Content Intent (for Contact's transcripts) on the developer portal's Bot page (Privileged Gateway Intents), or switch those off".to_owned(),
                false,
            ),
            _ if !fatal => {
                // Twilight resumes, or signs in again, by itself. Waiting on the host (no Discord picked, not in it,
                // removed from it), that's still what it waits on: a resume brings no READY or GUILD_CREATE to say it
                // again, and "signing in" would hide what the host has to do for good
                if !matches!(self.phase, Phase::Waiting(_)) {
                    self.phase = Phase::SigningIn;
                }
                self.log(Level::Debug, format!("Discord: the connection closed ({why}); it's opened again"));
                return;
            }
            _ => (format!("can't reach Discord just now ({why}); trying again"), true),
        };
        self.phase = Phase::Waiting(waiting.clone());
        self.log(if retry { Level::Info } else { Level::Error }, format!("Discord: {waiting}"));
        if retry {
            let worked_a_while = self.connected_at.is_some_and(|at| cx.clock.mono.duration_since(at) > Duration::from_secs(CONNECT_WAITS[4]));
            if worked_a_while {
                self.connect_tries = 0;
            }
            let wait = CONNECT_WAITS[self.connect_tries.min(CONNECT_WAITS.len() - 1)];
            self.connect_tries += 1;
            self.connect_at = Some(cx.clock.mono + Duration::from_secs(wait));
        }
    }

    fn dispatch(&mut self, cx: &Cx<'_>, event: &str, data: Value) {
        match event {
            "READY" => {
                if !self.count_login(cx) {
                    return;
                }
                if let Some(user) = data.get("user").and_then(|u| serde_json::from_value::<User>(u.clone()).ok()) {
                    self.facts.user = Some(user);
                }
                if let Some(app) = data.get("application").and_then(|a| a.get("id")) {
                    self.facts.application = crate::model::id_of(app);
                }
                self.connected_at = Some(cx.clock.mono);
                if self.facts.guild.is_none() && matches!(self.phase, Phase::SigningIn | Phase::Waiting(_)) {
                    self.phase = Phase::SigningIn;
                }
                let guilds: Vec<String> = data.get("guilds").and_then(Value::as_array).map(|g| g.iter().filter_map(|g| g.get("id")).map(crate::model::id_of).collect()).unwrap_or_default();
                let wanted = self.settings.guild();
                if !wanted.is_empty() && !guilds.contains(&wanted) {
                    self.phase = Phase::Waiting("it isn't in its Discord: invite it with the link `/huragok check` gives, or pick the Discord it's in".to_owned());
                } else if wanted.is_empty() {
                    self.phase = Phase::Waiting("no Discord picked yet: type /huragok claim with the code Huragok gives you, in the Discord it's for".to_owned());
                }
            }
            "RESUMED" => {
                // The same session, picked up again (after Discord's Reconnect, a dropped line, a missed heartbeat):
                // Discord sends no GUILD_CREATE for it, so this is the bot back in its Discord
                let ours = self.facts.guild.as_ref().is_some_and(|g| g.id == self.settings.guild());
                if ours && self.phase == Phase::SigningIn {
                    self.online(cx);
                }
            }
            "GUILD_CREATE" => {
                if let Ok(guild) = serde_json::from_value::<Guild>(data) {
                    let ours = guild.id == self.settings.guild();
                    self.facts.guild_created(guild, &self.settings.guild());
                    if ours {
                        self.blocked.clear();
                        self.online(cx);
                    } else if self.settings.guild().is_empty() {
                        self.phase = Phase::Waiting("no Discord picked yet: type /huragok claim with the code Huragok gives you, in the Discord it's for".to_owned());
                        self.commands_due = true; // /huragok claim has to be there to type
                    }
                }
            }
            "GUILD_UPDATE" => {
                // Boosts lapse monthly: what a post may carry in files follows the tier (D21; audit 2026-12-07, C6)
                if let Ok(guild) = serde_json::from_value::<Guild>(data) {
                    self.facts.guild_updated(guild);
                }
            }
            "GUILD_DELETE" => {
                let id = data.get("id").map(crate::model::id_of).unwrap_or_default();
                let unavailable = data.get("unavailable").and_then(Value::as_bool).unwrap_or(false);
                if !unavailable {
                    // Removed: its commands went with it, unsaid; read back and registered again if it comes back
                    let _ = store::forget_post(cx.db, &format!("commands:{id}"));
                    self.facts.guild_gone(&id);
                    if id == self.settings.guild() {
                        self.phase = Phase::Waiting("it was removed from its Discord: invite it back (/huragok check has the link)".to_owned());
                    }
                }
            }
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                if let Ok(channel) = serde_json::from_value::<Channel>(data) {
                    self.facts.channel(channel);
                    self.blocked.clear(); // worth another try, once: refused again, it waits again
                }
            }
            "CHANNEL_DELETE" | "THREAD_DELETE" => {
                if let Some(id) = data.get("id").map(crate::model::id_of) {
                    self.facts.channel_gone(&id);
                    if event == "THREAD_DELETE" {
                        self.thread_gone(cx, &id); // a ticket's discussion deleted by hand: Discuss starts another
                    }
                }
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                let guild = data.get("guild_id").map(crate::model::id_of).unwrap_or_default();
                if let Some(role) = data.get("role").and_then(|r| serde_json::from_value::<Role>(r.clone()).ok()) {
                    self.facts.role(&guild, role);
                    self.roles_due = true;
                    self.blocked.clear();
                }
            }
            "GUILD_ROLE_DELETE" => {
                if let Some(id) = data.get("role_id").map(crate::model::id_of) {
                    self.facts.role_gone(&id);
                }
            }
            "GUILD_MEMBER_UPDATE" | "GUILD_MEMBER_ADD" => {
                let guild = data.get("guild_id").map(crate::model::id_of).unwrap_or_default();
                if let Ok(member) = serde_json::from_value::<Member>(data) {
                    if member.id() == self.facts.bot_id() {
                        self.facts.member_changed(&guild, member);
                        self.blocked.clear();
                    } else {
                        self.member_changed(cx, &member);
                    }
                }
            }
            "INTERACTION_CREATE" => {
                if let Ok(interaction) = serde_json::from_value::<Interaction>(data) {
                    self.interaction(cx, interaction);
                }
            }
            _ => {}
        }
    }

    /// In its Discord: the commands registered if they changed, and what waited posted.
    fn online(&mut self, cx: &Cx<'_>) {
        if self.phase != Phase::Online {
            self.log(Level::Info, format!(
                "Discord: online as {} in {}",
                self.facts.user.as_ref().map_or("the bot", |u| u.username.as_str()),
                self.facts.guild.as_ref().map_or("its Discord", |g| g.name.as_str())
            ));
        }
        self.phase = Phase::Online;
        self.connect_tries = 0;
        self.commands_due = true;
        self.roles_due = true;
        self.boarded = None;
        self.reposts.clear();
        // Huragok's start, said now it can be (only soon after it: a sign-in hours later isn't a start)
        if let Some((version, at)) = self.started.take()
            && cx.clock.mono.duration_since(at) <= STARTED_HELD
        {
            self.say_started(cx, &version);
        }
    }

    // ---- the servers ---------------------------------------------------------------------------------------

    /// Who's on each server now, and how each stands (the fleet, once a tick).
    pub fn roster(&mut self, servers: Vec<ServerNow>) {
        self.servers = servers.into_iter().map(|s| (s.id, s)).collect();
    }

    /// A server's name ("" for one Huragok doesn't know).
    pub(crate) fn server_name(&self, cx: &Cx<'_>, id: i64) -> String {
        self.servers.get(&id).map(|s| s.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| vergil::Book::new(cx.db).server_name(id).unwrap_or_default())
    }

    /// The servers a player is on now: (server, their #number, their name there).
    pub(crate) fn on_now(&self, player: &str) -> Vec<(i64, u32, String)> {
        let player = player.to_lowercase();
        self.servers
            .values()
            .filter(|s| s.connected)
            .flat_map(|s| s.players.iter().filter(|p| p.id == player).map(move |p| (s.id, p.number, p.name.clone())))
            .collect()
    }

    /// A player's name now: on a server, else the last one seen, else what's given.
    pub(crate) fn name_of(&self, cx: &Cx<'_>, player: &str, given: &str) -> String {
        if let Some((_, _, name)) = self.on_now(player).into_iter().find(|(_, _, n)| !n.is_empty()) {
            return name;
        }
        let seen = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.name).filter(|n| !n.is_empty());
        seen.unwrap_or_else(|| given.to_owned())
    }

    /// A player as Discord shows one, with the server they're on now.
    pub(crate) fn tag(&self, cx: &Cx<'_>, player: &str, given: &str, bold: bool) -> crate::clean::Shown {
        let name = self.name_of(cx, player, given);
        let server = self.on_now(player).first().map(|(s, _, _)| self.server_name(cx, *s)).unwrap_or_default();
        crate::clean::tagged(&name, player, &server, "", bold)
    }

    /// The same in plain words.
    pub(crate) fn label(&self, cx: &Cx<'_>, player: &str, given: &str) -> String {
        let name = self.name_of(cx, player, given);
        let server = self.on_now(player).first().map(|(s, _, _)| self.server_name(cx, *s)).unwrap_or_default();
        crate::clean::label(&name, player, &server, "")
    }

    // ---- the tick --------------------------------------------------------------------------------------------

    /// Once a tick: what's due.
    pub fn tick(&mut self, cx: &Cx<'_>) {
        let now = cx.clock.mono;
        if self.reloaded.is_none_or(|at| now.duration_since(at) >= RELOAD_EVERY) {
            self.reload(cx, false);
        }
        if self.sign_in_at.is_some_and(|at| now >= at) {
            self.sign_in_at = None;
            // Switched back meanwhile: the connection asks for what's wanted already
            if self.intents() != self.signed_in_with && self.token.is_some() && self.settings.mode() == "bot" {
                self.sign_in(cx);
            }
        }
        if self.connect_at.is_some_and(|at| now >= at) && self.token.is_some() && self.settings.mode() == "bot" {
            self.connect_at = None;
            if self.app_read {
                self.connect(cx);
            } else {
                self.sign_in(cx);
            }
        }
        if self.waiting_long.as_ref().is_some_and(|(until, _)| now >= *until) {
            self.waiting_long = None;
        }
        if self.commands_retry.as_ref().is_some_and(|(at, _)| now >= *at) {
            self.commands_retry = None;
            self.commands_due = true;
        }
        if self.followed.is_none_or(|at| now.duration_since(at) >= FOLLOW_EVERY) {
            self.followed = Some(now);
            self.follow(cx);
        }
        self.flush_bursts(cx);
        self.flush_unnamed(cx);
        self.flush_feeds(cx);
        // Until a Discord is picked, the commands go wherever it is, so `/huragok claim` can be typed there
        let unpicked = self.settings.guild().is_empty() && !self.facts.guilds.is_empty() && matches!(self.phase, Phase::Waiting(_));
        if self.commands_due && unpicked {
            self.register_commands(cx);
        }
        if self.phase == Phase::Online {
            if self.commands_due {
                self.register_commands(cx);
            }
            self.board(cx);
            self.keep_boards(cx);
            self.extras(cx);
            self.sides_tick(cx);
            self.presence(cx);
            self.keep_posts(cx);
            if self.swept.is_none_or(|at| now.duration_since(at) >= SWEEP_EVERY) {
                self.swept = Some(now);
                self.sweep(cx);
                self.tidy(cx);
            }
            self.tidy_answers(cx);
            self.roles_tick(cx);
        }
        self.forget_old(now);
        self.poll(now);
    }

    /// Memory that only mattered for moments, gone (X5).
    fn forget_old(&mut self, now: Instant) {
        self.expecting.retain(|_, (_, until, _)| *until >= now);
        self.warned.retain(|_, at| now.duration_since(*at) < Duration::from_secs(60));
        self.unnamed.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(600));
        if self.said.len() > 500 {
            self.said.clear();
        }
        if self.reposts.len() > 1000 {
            self.reposts.clear();
        }
    }

    // ---- commands run as a member -------------------------------------------------------------------------

    /// A command run as a member through Vergil.
    pub(crate) fn ask_vergil(&mut self, member: vergil::Member, word: &str, rest: &str, then: Asked) {
        self.ask_vergil_as(member, word, rest, vergil::MuteKind::All, then);
    }

    /// The same, a mute's kind picked in a form.
    pub(crate) fn ask_vergil_as(&mut self, member: vergil::Member, word: &str, rest: &str, kind: vergil::MuteKind, then: Asked) {
        self.next_ask += 1;
        let ask = self.next_ask;
        self.asked.insert(ask, then);
        self.out.push(Effect::Vergil { ask, member, word: word.to_owned(), rest: rest.to_owned(), kind });
    }

    /// Vergil's answer to a command run as a member.
    pub fn answered(&mut self, cx: &Cx<'_>, ask: u64, reply: vergil::LocalReply) {
        let Some(then) = self.asked.remove(&ask) else { return };
        self.vergil_answered(cx, then, reply);
        self.poll(cx.clock.mono);
    }

    /// The bot's own command typed in game (`!calladmin`, `!report`…), from Vergil.
    pub fn in_game(&mut self, cx: &Cx<'_>, ask: vergil::BotAsk) {
        let answer = self.game_command(cx, &ask);
        if !answer.is_empty() {
            self.out.push(Effect::Tell { server: ask.server, player: ask.id.clone(), text: answer });
        }
        self.poll(cx.clock.mono);
    }

    /// What the GUI shows of the bot.
    pub fn view(&self, cx: &Cx<'_>) -> View {
        let channels = crate::host::channel_keys()
            .into_iter()
            .map(|name| {
                let reference = self.settings.channel_ref(name);
                let found = self.facts.find_channel(&reference);
                let kinds: Vec<String> = self.settings.kinds().iter().filter(|(_, k)| k.post && k.channel == name).map(|(kind, _)| kind.clone()).collect();
                ViewChannel {
                    key: name.to_owned(),
                    id: found.map(|c| c.id.clone()).unwrap_or(reference.clone()),
                    name: found.and_then(|c| c.name.clone()).unwrap_or_default(),
                    set: !self.settings.text(&format!("channels.{name}")).is_empty(),
                    blocked: found.and_then(|c| self.blocked.get(&format!("channel:{}", c.id)).cloned()),
                    kinds,
                    readers: found
                        .map(|c| if self.facts.everyone_can(crate::facts::bits::VIEW, c) { "@everyone reads" } else { "private" })
                        .unwrap_or_default()
                        .to_owned(),
                }
            })
            .collect();
        let feeds_by_id: Vec<(i64, String, String)> = crate::serverfeed::feeds(cx.db)
            .into_iter()
            .map(|(server, channel, _)| {
                let name = self.facts.find_channel(&channel).and_then(|c| c.name.clone()).unwrap_or_default();
                (server, channel, name)
            })
            .collect();
        let feeds = feeds_by_id
            .iter()
            .map(|(server, channel, name)| {
                (self.servers.get(server).map(|s| s.name.clone()).unwrap_or_else(|| format!("server {server}")), channel.clone(), name.clone())
            })
            .collect();
        View {
            mode: self.settings.mode(),
            phase: self.phase.words(),
            online: self.phase == Phase::Online,
            bot: self.facts.user.as_ref().map(|u| u.username.clone()).unwrap_or_default(),
            guild: self.facts.guild.as_ref().map(|g| g.name.clone()).unwrap_or_default(),
            guild_id: self.settings.guild(),
            has_token: self.token.is_some(),
            invite: self.invite().unwrap_or_default(),
            waiting: self.outbox.waiting(),
            logins_today: self.logins_today(cx),
            blocked: self.blocked.iter().map(|(k, v)| format!("{k}: {v}")).collect(),
            problems: self
                .intents_needed()
                .into_iter()
                .chain(self.settings.problems.iter().cloned())
                .chain(self.commands_retry.as_ref().map(|(_, why)| why.clone()))
                .collect(),
            channels,
            feeds,
            slow: self.waiting_long.as_ref().map(|(_, why)| why.clone()),
            feeds_by_id,
            choices: self.channel_choices(),
            kinds: self.kind_channels(),
        }
    }
}

/// Contact keeps transcripts: it's on, and so is `contact.transcript` (D22).
pub(crate) fn transcripts_wanted(settings: &Settings) -> bool {
    settings.on("contact.enabled") && settings.get("contact.transcript").as_bool().unwrap_or(true)
}

/// Each top role and the players who wear it.
pub(crate) type TopHolders = Vec<(String, std::collections::HashSet<String>)>;

/// A file too big for a post here, as the post says it.
pub(crate) fn left_out(name: &str, size: u64, limit: usize) -> String {
    format!("*({name}, {:.1} MB, is left out: a post here takes {} MB of files)*", size as f64 / 1e6, limit / (1024 * 1024))
}

/// What the GUI shows of the bot (read from the service).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct View {
    /// `off` or `bot`.
    pub mode: String,
    /// Where it stands, in words.
    pub phase: String,
    /// Online in its Discord.
    pub online: bool,
    /// The bot's name.
    pub bot: String,
    /// Its Discord's name.
    pub guild: String,
    /// Its Discord's ID.
    pub guild_id: String,
    /// A token is set (never what it is).
    pub has_token: bool,
    /// The link that invites the bot asking for exactly what the features turned on need (D27); empty without a
    /// token.
    #[serde(default)]
    pub invite: String,
    /// Requests waiting to go.
    pub waiting: usize,
    /// Logins today.
    pub logins_today: i64,
    /// What Discord refused, and why.
    pub blocked: Vec<String>,
    /// What's wrong with the settings.
    pub problems: Vec<String>,
    /// The channels by what happens in them.
    pub channels: Vec<ViewChannel>,
    /// The feed channels: (server, channel ID, channel's name).
    pub feeds: Vec<(String, String, String)>,
    /// A long wait Discord asked for.
    pub slow: Option<String>,
    /// The feed channels by server: (server id, channel ID, channel's name). Every server not here has no feed.
    #[serde(default)]
    pub feeds_by_id: Vec<(i64, String, String)>,
    /// The bot's Discord's text channels to pick from: (ID, name), in Discord's order (none while it's offline).
    #[serde(default)]
    pub choices: Vec<(String, String)>,
    /// Every message kind and where it posts: a channel's key (`staff`) or a channel's ID.
    #[serde(default)]
    pub kinds: Vec<(String, String)>,
}

/// One of the channels, for the GUI.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ViewChannel {
    /// Its `[channels]` name.
    pub key: String,
    /// The channel's ID (or what's set, if it isn't found).
    pub id: String,
    /// Its name on Discord.
    pub name: String,
    /// Set (not falling back on another).
    pub set: bool,
    /// Refused, and why.
    pub blocked: Option<String>,
    /// The message kinds that go there.
    pub kinds: Vec<String>,
    /// Who can read it: "private", or "@everyone reads" ("" while it isn't found).
    #[serde(default)]
    pub readers: String,
}
