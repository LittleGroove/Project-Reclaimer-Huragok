//! Vergil, acting: the second piece. What happens on the servers (joins, leaves, chat, the console's announcements)
//! comes in; what Vergil decides goes out as [`Effect`]s: commands for a server's console, restarts asked of the
//! Superintendent, lines for the log. The database is the edge on one side ([`Book`]), the consoles on the other (the
//! service carries out each [`Job`] and hands its [`Answer`]s back); a server's `dedicated.toml`, for the voice
//! toggles alone (B2), is behind [`ServerFiles`]. Two clocks (X11): [`Clock::mono`] for every wait, [`Clock::wall`]
//! for what's stored.
//!
//! ```text
//!   vergil.server_added(id, name, mode)            vergil.connected(&cx, id)  -> asks for players, bans, admins, immune, roles
//!   vergil.event(&cx, id, "chat", data)            -> strikes, commands, what the console announced, taken in
//!   vergil.event_at(&cx, id, "kill", data, time)   -> the same, with the server's time: the findings lane (D35)
//!   vergil.players_reply(&cx, id, data, asked)     -> names (0.10's come late), mutes the server lost put back
//!   vergil.answered(&cx, ticket, answers)          -> the ledger's ok and reply; a refusal unmarks its echo
//!   vergil.tick(&cx)                               -> voice put back, the event rules' timers, the 10-minute look at each list
//!   vergil.status_read(&cx, id, &status, asked)    -> what it plays, its phase, its own team settings (team balance)
//!   vergil.medal(&cx, id, player, name, medal)     -> a medal earned (the service's live medals): event rules (E9)
//!   vergil.frame_rate(&cx, id, fps)                -> a frame rate read (the service's): event rules
//!   vergil.server_down(id, how)                    -> how a server that isn't up came to be so: a stop on purpose is no outage
//!   vergil.rule_posted(&cx, run, step, result)     -> how a rule's post went (the bot's outbox took it, or why not)
//!   vergil.set_team_balance(id, on)                -> its team balance on or off (D44, P19)
//!   vergil.request(&cx, request) -> Reply          -> the local connection: players, ban, kick, mute, strikes, pardon…
//!   vergil.rule_edit(&cx, edit, &by, channels)     -> the event rules' editors (E9): list, save, on/off, move, remove, try
//!   vergil.discord(&cx, &member, word, rest)       -> any in-game command from Discord, as that member, at their rank
//!   vergil.set_bot_commands(commands)               -> the bot's own commands players type (Effect::Bot hands them on)
//!   vergil.take_effects()                          -> what to carry out
//! ```
//!
//! **Every server, one truth** (C1, C2): Huragok's database is the truth for bans, timed kicks, admins, the vote-kick
//! immune list, server roles (D17) and mutes; each is put on every server's own list over its console as it's given, again as a server's
//! console connects and every ten minutes, and on a player who gets in anyway. A ban a server's own admin gives there
//! (`/ban`) is taken in, and so reaches every server, unless an admin banned a fellow admin or faculty: that stays on
//! its server, as a command would refuse it. A ban is for good; anything timed is a kick.

mod acting;
mod balance;
mod commands;
mod event_rules;
mod findings;
mod local;
mod roles;
mod rule_editing;
mod settings;
mod staff;
mod stats;
mod taken;
mod timers;
mod vpn;
mod watching;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::book::Book;
use crate::chat::ChatMemory;
use crate::echo::{EchoKind, Echoes};
use crate::find::{Candidate, OnServer};
use crate::findings::{InGame, Lane};
use crate::matcher::Matcher;
use crate::names::{BannedName, NameCheck};
use crate::rank::Rank;
use crate::rules::RuleSet;

pub use event_rules::{Down, Trial};
pub use local::{AppealNote, Ask, BotAsk, BotCommand, Listed, Member, Reply as LocalReply, confirm_why};
pub use roles::ServerRoles;
pub use rule_editing::{CounterShown, GATE_LINES, MarkShown, RuleAnswer, RuleBy, RuleEdit, RuleShown, RulesView, RunShown, STORE_SHOWN, ServerShown, Tried, gate_note, rules_view, rules_view_at};
pub use settings::{MESSAGES, Mode, Settings, server_mode};
pub use findings::{AFTER as FINDING_AFTER, AROUND as FINDING_AROUND, BEFORE as FINDING_BEFORE, LISTED as FINDINGS_LISTED};
pub use staff::{CommandRow, RankChange};

/// Now, on both clocks.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// For every wait.
    pub mono: Instant,
    /// For what's stored: seconds since 1970.
    pub wall: i64,
}

/// How much a line matters.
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

/// One console command: `ban <id> 7d "why"` is word `ban`, args `[id, "7d", "why"]`, `by` whoever it's for (the server
/// records "Alice (RCON)").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The command.
    pub word: String,
    /// Its words.
    pub args: Vec<String>,
    /// Who it's for.
    pub by: Option<String>,
}

impl Line {
    /// A command for someone.
    pub fn new(word: &str, args: &[&str], by: Option<&str>) -> Line {
        Line { word: word.to_owned(), args: args.iter().map(|a| (*a).to_owned()).collect(), by: by.map(str::to_owned) }
    }

    /// What it announces when the server carries it out, and for whom: its echo (X12).
    pub fn echo(&self) -> Option<(EchoKind, String)> {
        match self.word.as_str() {
            "admin" if self.args.len() >= 2 && matches!(self.args[0].as_str(), "add" | "remove") => {
                Some((EchoKind::Admin, self.args[1].to_lowercase()))
            }
            "role" if self.args.len() >= 2 && matches!(self.args[0].as_str(), "add" | "remove") => {
                Some((EchoKind::Role, self.args[1].to_lowercase()))
            }
            word => EchoKind::parse(word).filter(|_| !matches!(word, "admin" | "role")).zip(self.args.first().map(|a| a.to_lowercase())),
        }
    }
}

/// Commands for one server's console, carried out in order, one job at a time per server (its outbox: a frozen server
/// holds up only itself). With `stop_on_refusal`, a refused command ends the job (a name kick's pardon only follows a
/// kick that worked). Jobs with the same `key` waiting are one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// The server.
    pub server: i64,
    /// What its answers are handed back with.
    pub ticket: u64,
    /// One job of this key waits at a time.
    pub key: Option<String>,
    /// The commands.
    pub lines: Vec<Line>,
    /// A refused command ends it.
    pub stop_on_refusal: bool,
}

/// What became of one command of a job.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The server answered.
    Reply {
        /// It did it.
        ok: bool,
        /// What it said.
        text: String,
        /// What it returned (`bans`, `players`, `admin`, `immune list`).
        data: Value,
    },
    /// Never sent (not connected, the job given up, a command before it refused): nothing will be announced.
    NotSent(String),
    /// Sent, and no answer in time: it may still run, so it's never sent again and its echo is still waited for.
    NoReply(String),
}

impl Answer {
    fn ok(&self) -> bool {
        matches!(self, Answer::Reply { ok: true, .. })
    }

    fn text(&self) -> String {
        match self {
            Answer::Reply { text, .. } | Answer::NotSent(text) | Answer::NoReply(text) => text.clone(),
        }
    }

    fn data(&self) -> Option<&Value> {
        match self {
            Answer::Reply { ok: true, data, .. } => Some(data),
            _ => None,
        }
    }
}

/// A restart a command asked of the Superintendent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartAsk {
    /// The server.
    pub server: i64,
    /// Once this game ends.
    pub after_game: bool,
    /// Once nobody is on (an event rule's `restart_when_empty`).
    pub when_empty: bool,
    /// A countdown this long, in place of the usual one.
    pub countdown: Option<u64>,
    /// Why, as players read it.
    pub reason: String,
    /// Who asked.
    pub by: String,
    /// Who to tell how it went: (server, player ID).
    pub caller: Option<(i64, String)>,
}

/// What Vergil decided.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Commands for a server's console.
    Send(Job),
    /// A restart for the Superintendent.
    Restart(RestartAsk),
    /// A server's restart called off (`!cancelrestart`): its countdown, or the one planned after its game. What the
    /// Superintendent answers is told to whoever asked.
    CallOffRestart {
        /// The server.
        server: i64,
        /// Who asked.
        by: String,
        /// Who to tell how it went: (server, player ID).
        caller: Option<(i64, String)>,
    },
    /// A command of the Discord bot's typed in game (`!calladmin`, `!report`, `!link`…): the bot answers it, and its
    /// answer is told to whoever typed it ([`Vergil::tell_player`]).
    Bot(BotAsk),
    /// A player put on team balance's keep list (`balance.keep`), or taken off it (`!keepteam`): the service writes the
    /// list as a player card's switch does (`Fleet::balance_keep`), and tells `caller` if it couldn't.
    KeepTeam {
        /// Their player ID.
        player: String,
        /// On it (else off it).
        keep: bool,
        /// Who asked.
        by: String,
        /// Who to tell if it couldn't be written: (server, player ID).
        caller: Option<(i64, String)>,
    },
    /// What a server's `role list` showed (D22): whether its program has server roles. One without (before 0.10.10)
    /// is warned about, as every server is meant to run 0.10.12 or later.
    Roles {
        /// The server.
        server: i64,
        /// It has them.
        has: bool,
    },
    /// An event rule's post for Discord (E9): the service hands it to the bot's outbox (allowed mentions none, never
    /// a webhook) and says how that went ([`Vergil::rule_posted`]).
    Post {
        /// The run it's part of.
        run: u64,
        /// Its step.
        step: usize,
        /// The rule's name.
        rule: String,
        /// The server it fired on.
        server: i64,
        /// The Discord channel's id.
        channel: String,
        /// The post, filled in.
        text: String,
        /// The rule's own words, placeholders and all: the bot fills them in itself from `values`, each value cleaned
        /// as it cleans a player's words for Discord (audit 2026-12-07, D3).
        template: String,
        /// Each placeholder's value, as it came.
        values: BTreeMap<String, String>,
    },
    /// An event rule's Discord direct message to a player's linked account (E9's tier B `dm`): the service hands it to
    /// the bot, which fills it in as it fills a post, and says how that went ([`Vergil::rule_posted`]).
    Dm {
        /// The run it's part of.
        run: u64,
        /// Its step.
        step: usize,
        /// The rule's name.
        rule: String,
        /// The server it fired on.
        server: i64,
        /// The Discord member's id their link names.
        member: String,
        /// The rule's own words, placeholders and all.
        template: String,
        /// Each placeholder's value, as it came.
        values: BTreeMap<String, String>,
    },
    /// How a `[Server]` line asked with [`Vergil::say_as`] went (`huragok say`), by its ticket: said, or why not.
    Said {
        /// The ticket `say_as` gave.
        ticket: u64,
        /// The server took it.
        ok: bool,
        /// Why not, as the server or the outbox said it.
        why: String,
    },
    /// A line for the log (the events table, part VRGL).
    Log {
        /// How much it matters.
        level: Level,
        /// The server it's about.
        server: Option<i64>,
        /// What kind of line.
        kind: &'static str,
        /// The line.
        text: String,
    },
}

/// The voice keys a server's `dedicated.toml` gives it (B2): each in force, whether its own block sets it, and what it
/// would be without its block's own (`[defaults]`, else the program's default, on).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct VoiceFile {
    /// By key (`voice`, `voice_global`, `voice_team`, `voice_proximity`): (in force, its block sets it, without the block's own).
    pub keys: HashMap<String, (bool, bool, bool)>,
    /// The server re-reads its file by itself (`auto_reload`, on by default).
    pub auto_reload: bool,
}

/// What putting Huragok's roles into a server's `dedicated.toml` came to (D17).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RolesPut {
    /// The file, as the log names it.
    pub path: String,
    /// The blocks written now: new ones, or Huragok's own brought up to date.
    pub written: Vec<String>,
    /// Huragok's own already as it writes them.
    pub ours: Vec<String>,
    /// The host's own (a block without [`crate::rank::ROLE_MARK`]): left alone.
    pub hosts: Vec<String>,
}

/// A server's `dedicated.toml`, for the only two writes Huragok makes into a server's files: the voice keys (B2) and
/// the role blocks its ranks need (D17).
pub trait ServerFiles {
    /// The voice keys as the file gives them now.
    fn voice(&self, server: i64) -> Result<VoiceFile, String>;
    /// One key of the server's own block written (`Some`), or taken out so `[defaults]` applies (`None`). Never
    /// another block, never `[defaults]`.
    fn set_voice(&self, server: i64, key: &str, value: Option<bool>) -> Result<(), String>;
    /// Each of `blocks` as `[roles.<name>]`, marked as Huragok's: written where the file has none, brought up to date
    /// where it has Huragok's own, left alone where it has the host's. Nothing else in the file changes, its
    /// formatting and line endings included.
    fn put_roles(&self, _server: i64, _blocks: &[crate::rank::RoleBlock]) -> Result<RolesPut, String> {
        Err("Huragok doesn't know where this server's dedicated.toml is".to_owned())
    }
    /// Whether the file has Project Reclaimer's vote gate on (`[defaults.votes.gate]`, or the server's own `votes.gate`,
    /// `enabled = true`: research R10). Only read: the host adds the gate by hand, and Huragok never writes it (the host,
    /// 29 December 2026).
    fn vote_gate(&self, _server: i64) -> Result<bool, String> {
        Err("Huragok doesn't know where this server's dedicated.toml is".to_owned())
    }
}

/// No files: a server with none of its own to toggle.
pub struct NoFiles;

impl ServerFiles for NoFiles {
    fn voice(&self, _: i64) -> Result<VoiceFile, String> {
        Err("Huragok doesn't know where this server's dedicated.toml is".to_owned())
    }
    fn set_voice(&self, _: i64, _: &str, _: Option<bool>) -> Result<(), String> {
        Err("Huragok doesn't know where this server's dedicated.toml is".to_owned())
    }
}

/// What one input works with: the database, the clocks, the servers' files.
pub struct Cx<'a> {
    /// Vergil's tables.
    pub book: Book<'a>,
    /// Now.
    pub clock: Clock,
    /// The servers' files.
    pub files: &'a dyn ServerFiles,
}

/// Someone on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    /// Their #number there.
    pub number: u32,
    /// Their player ID.
    pub id: String,
    /// Their name (empty until 0.10 names them).
    pub name: String,
    /// Their address.
    pub ip: Option<String>,
    /// The server says they're muted.
    pub muted: bool,
    /// Their team.
    pub team: Option<String>,
    /// Their service tag, as `players` gives it (searched by `tag:`, P11).
    pub service_tag: Option<String>,
    /// Their device's fingerprint, as `players` gives it (the event rules' `device`); none: the server has none.
    pub device: Option<String>,
    /// `players`' `alive` (0.10.12): `Some(false)` down, `Some(true)` alive, `None` not in a game (team balance's dead
    /// players first).
    pub alive: Option<bool>,
    /// The server says they're an admin (`players`' and `join`'s `admin`): team balance never moves them.
    pub admin: bool,
    /// When they joined (wall clock), or were first seen on.
    pub joined: i64,
    /// The same, on the monotonic clock.
    pub since: Instant,
    /// Their join is recorded, with their name.
    recorded: bool,
    /// Seen joining (a join event), not only listed already on as Huragok looked.
    came: bool,
    /// The name last looked at for the banned names and the rules.
    checked: Option<String>,
}

/// One server, as Vergil sees it.
#[derive(Clone, Debug)]
pub struct ServerView {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its console is signed in.
    pub connected: bool,
    /// Who's on, by number.
    pub players: BTreeMap<u32, Player>,
    /// Vergil on it (its own setting, else Vergil's).
    pub mode: Option<Mode>,
    /// Its game's phase (`playing`, `lobby`…), for `!respawn`.
    pub phase: Option<String>,
    /// Where its game is, as 0.10.12's `server_phase` says (`lobby`, `countdown`, `loading`, `in_game`, `post_game`):
    /// team balance moves players only in the lobby or a round.
    pub server_phase: Option<String>,
    /// Its own team settings, as its `status` last said (0.10.12's `teams`).
    pub own_teams: Option<crate::balance::OwnTeams>,
    /// Its team balance is on (its own setting, off until turned on).
    pub balance_on: bool,
    /// Its team balance's state: when its teams went uneven, its rest, who it moved lately.
    balance: crate::balance::Balancer,
    /// Balance once (`!balance`) under way.
    once: Option<balance::Once>,
    /// When its `players` was last read (or asked for, by the balance).
    players_at: Option<Instant>,
    /// Its program has the vote-kick immune list (`None`: not asked yet).
    pub has_immune: Option<bool>,
    /// The admins its own list names (`admin`), once read.
    pub admins: Option<HashSet<String>>,
    /// Its program has server roles (Project Reclaimer 0.10.10+; `None`: not known yet).
    pub has_roles: Option<bool>,
    /// Its roles and who holds them, as its `role list` last said (kept in step with what it announces since).
    pub roles: Option<ServerRoles>,
    /// Huragok's role blocks put into its file (or found there) since its console connected: each once a connection.
    roles_tried: BTreeSet<String>,
    /// Who's who in its kills: each engine number `players` gave (players and their guests), for the findings (D35).
    engines: HashMap<String, InGame>,
    /// When its lists were last looked at against Huragok's.
    checked: Option<Instant>,
    /// When `players` was last asked, while someone has no name yet.
    asked_names: Option<Instant>,
    /// When a `phase` event was last heard: a `status` asked before then is older than it, and its phase (and what it
    /// plays) isn't taken over the event's (the audit of 7 December 2026, D1).
    phase_heard: Option<Instant>,
    /// The same for `server_phase`.
    server_phase_heard: Option<Instant>,
    /// Who left lately, as heard: (number, player ID, when). A `players` asked before then still lists them, and
    /// doesn't bring them back.
    left: Vec<(u32, String, Instant)>,
}

/// What an answer is for.
#[derive(Clone, Debug)]
enum Then {
    Nothing,
    /// An action on the ledger: its ok and reply; the caller told if it failed.
    Action { action: i64, caller: Option<(i64, String)>, what: String },
    /// One server's answer to a let-back that went to every server ([`LetBack`]): the action's ok and reply once each has
    /// answered.
    LetBack { action: i64 },
    /// A server's ban list, to look at against Huragok's.
    Bans,
    /// A server's admin list.
    Admins,
    /// A server's vote-kick immune list.
    Immune,
    /// A server's VPN block and its allowances (`vpn`, P12).
    Vpn,
    /// A server's roles (`role list`).
    Roles,
    /// The server's reload after Huragok's role blocks were written.
    Reloaded,
    /// Who's on, asked then.
    Players { asked: Instant },
    /// A vote cancelled for someone whose votes are away: tell them.
    Cancelled { player: String, line: String },
    /// A command passed through to the console (`!say`, `!passvote`, `!cancelvote`): what it said, told to whoever
    /// typed it.
    Told { caller: Option<(i64, String)> },
    /// A `[Server]` line asked from outside a game (`huragok say`): how it went, handed back ([`Effect::Said`]).
    Said,
    /// A staff command's console command (`!team`, `!shuffle`, `!savegame`), on the ledger: its ok and reply; whoever
    /// typed it told if it failed, and `done` if it went.
    Staff { action: i64, caller: Option<(i64, String)>, what: String, done: Option<String> },
    /// An event rule's step (E9): what it came to goes into its run; `action`, when not 0, is its row on the ledger.
    Rule { run: u64, step: usize, action: i64 },
    /// An event rule's live setting, sent after the console was asked what it was: that answer kept to put back at the
    /// server's next restart, the rest the step's.
    RuleLive { run: u64, step: usize, setting: String },
    /// An event rule's tier B or C step: what the server said goes into its run, done or not.
    RuleSaid { run: u64, step: usize },
    /// An event rule's panel shown, changed or hidden: what it shows kept once the console took it (its buttons'
    /// labels, for a press that names one by its place), then as [`Then::RuleSaid`].
    RulePanel { run: u64, step: usize, id: String, buttons: Option<Vec<String>>, hide: bool },
}

/// A let-back (`pardon`) sent to every server, its answers gathered: it went through if any server let them back. 0.10.12
/// refuses a pardon on a server that didn't kick them, so the first server's answer alone told the caller "Couldn't let
/// back X on Alpha" though the server that kicked them let them back (Vergil's fixer, December 2026).
#[derive(Clone, Debug)]
struct LetBack {
    /// The servers yet to answer.
    waiting: usize,
    /// Where they were let back.
    back: Vec<i64>,
    /// Where it was refused or never answered: the server and what it said; and whether it was a console turning it
    /// down.
    refused: Vec<(i64, String, bool)>,
    caller: Option<(i64, String)>,
    what: String,
}

/// A request confirmed, waiting on the console's answer to what it ran: confirmed once that went through, still
/// waiting if it didn't (the Python version's `_acted`).
#[derive(Clone, Debug)]
struct Confirming {
    row: crate::book::RequestRow,
    /// Who confirmed it.
    by: String,
    /// Where they confirmed it, for the log.
    server: Option<i64>,
    /// What the one who asked is told.
    told: String,
    /// What ran, as typed.
    ran: String,
    /// The command that ran.
    command: String,
}

#[derive(Clone, Debug)]
struct Pending {
    server: i64,
    marks: Vec<Option<(EchoKind, String, i64)>>,
    then: Then,
}

/// Vergil.
pub struct Vergil {
    settings: Settings,
    rules: RuleSet,
    retired: Vec<(i64, String)>,
    chat: Matcher,
    names: NameCheck,
    banned: Vec<(i64, String)>,
    servers: BTreeMap<i64, ServerView>,
    memory: HashMap<String, ChatMemory>,
    echoes: Echoes,
    picks: HashMap<String, (Instant, Vec<Candidate>)>,
    pending: HashMap<u64, Pending>,
    next_ticket: u64,
    used: HashMap<(String, String), Instant>,
    names_asked: HashMap<String, Instant>,
    name_kicks: HashMap<String, (String, Instant)>,
    put_back: HashMap<String, Instant>,
    told: HashMap<String, Instant>,
    /// What a ban's message adds while the bot takes appeals.
    appeal_note: Option<AppealNote>,
    /// Requests confirmed whose action waits on the console's answer, by that action: decided once it's in.
    confirming: HashMap<i64, Confirming>,
    /// Let-backs waiting on every server's answer, by their action.
    letting_back: HashMap<i64, LetBack>,
    respawned: HashMap<String, Instant>,
    swept: Option<Instant>,
    failed: HashSet<&'static str>,
    out: Vec<Effect>,
    /// Actions taken, for telling a request that acted from one that was refused.
    acts: u64,
    /// The Discord bot's commands players can type in game now (none while the bot is off).
    bot_commands: Vec<BotCommand>,
    /// The input being handled's clocks (set as each comes in).
    clock_wall: i64,
    clock_mono: Instant,
    /// Each server's findings lane (D35).
    lanes: HashMap<i64, Lane>,
    /// When each server's console last signed in (wall clock): chat before it is missing from a finding's evidence.
    link_since: HashMap<i64, i64>,
    /// When each server's link last dropped or its events fell behind (wall clock): a finding's chat after it, gathered
    /// over that, is marked interrupted.
    broke_at: HashMap<i64, i64>,
    /// When the chat after the findings was last gathered.
    gathered: Option<Instant>,
    /// The act settings' rules found not in force, each said once.
    findings_unruled: HashSet<i64>,
    /// The event rules (E9) and what their firing keeps.
    automation: event_rules::Rules,
}

/// How long an @number stands for whoever it was given to, from the last time one was used or shown.
pub const PICKS_FOR: Duration = Duration::from_secs(600);
/// Every server's lists are looked at against Huragok's this often.
pub const SWEEP_EVERY: Duration = Duration::from_secs(600);
/// A name kick the server refused, or a mute that didn't show, is tried again after this long.
pub const RETRY: Duration = Duration::from_secs(60);
/// A mute isn't put back twice within this.
pub const PUT_BACK_GAP: Duration = Duration::from_secs(5);
/// A mute of Vergil's with less than this left isn't put back when the server's runs out.
pub const MUTE_MARGIN: i64 = 60;
/// While someone who joined lately has no name yet (0.10), `players` is asked this often…
pub const NAMELESS_EVERY: Duration = Duration::from_secs(5);
/// …for this long after their join.
pub const NAMELESS_FOR: Duration = Duration::from_secs(60);

impl Vergil {
    /// Vergil with these settings and no rules yet ([`Vergil::boot`] reads them).
    pub fn new(settings: Settings) -> Vergil {
        let rules = RuleSet::default();
        let chat = Matcher::chat(&rules);
        let names = NameCheck::new(&[], &rules, None, Vec::<String>::new());
        Vergil {
            settings,
            rules,
            retired: Vec::new(),
            chat,
            names,
            banned: Vec::new(),
            servers: BTreeMap::new(),
            memory: HashMap::new(),
            echoes: Echoes::new(),
            picks: HashMap::new(),
            pending: HashMap::new(),
            next_ticket: 0,
            used: HashMap::new(),
            names_asked: HashMap::new(),
            name_kicks: HashMap::new(),
            put_back: HashMap::new(),
            told: HashMap::new(),
            appeal_note: None,
            confirming: HashMap::new(),
            letting_back: HashMap::new(),
            respawned: HashMap::new(),
            swept: None,
            failed: HashSet::new(),
            out: Vec::new(),
            acts: 0,
            bot_commands: Vec::new(),
            clock_wall: 0,
            clock_mono: Instant::now(),
            lanes: HashMap::new(),
            link_since: HashMap::new(),
            broke_at: HashMap::new(),
            gathered: None,
            findings_unruled: HashSet::new(),
            automation: event_rules::Rules::default(),
        }
    }

    /// Reads what it keeps: the rules, the banned names, and the echoes still waited for (X12, through Huragok's
    /// restart).
    pub fn boot(&mut self, cx: &Cx<'_>) {
        self.stamp(cx);
        self.reload(cx);
        self.rules_boot(cx);
        let marks = self.db("the echoes waited for", cx.book.echoes(cx.clock.wall));
        for (server, kind, target, until) in marks {
            if let Some((kind, target)) = EchoKind::from_row(&kind, &target) {
                self.echoes.restore(server, kind, &target, until, cx.clock.mono, cx.clock.wall);
            }
        }
        for problem in self.settings.problems.clone() {
            self.log(Level::Warning, None, "log", problem);
        }
    }

    /// The rules, banned names and names allowed read again (an edit from the GUI or a command, a rank the Discord bot
    /// changed): each server's roles are put in step with the ranks again too.
    pub fn reload(&mut self, cx: &Cx<'_>) {
        let (live, retired) = self.db("the word rules", cx.book.rules());
        self.rules = RuleSet::load(live);
        self.retired = retired;
        for left in self.rules.left_out().to_vec() {
            self.log(Level::Warning, None, "log", format!("a word rule is left out, the others stay in force: {left}"));
        }
        self.banned = self.db("the banned names", cx.book.banned_names()).into_iter().map(|(id, name, _, _)| (id, name)).collect();
        self.rules_reload(cx);
        self.rebuild(cx);
        for server in self.connected_servers() {
            self.sync_roles(cx, server);
        }
    }

    fn rebuild(&mut self, cx: &Cx<'_>) {
        self.chat = Matcher::chat(&self.rules);
        let banned: Vec<BannedName> = self.banned.iter().map(|(id, name)| BannedName { id: *id, name: name.clone() }).collect();
        let how = self.settings.check_names.then_some(self.settings.name_match);
        let allowed = self.db("the names allowed", cx.book.allowed_names());
        self.names = NameCheck::new(&banned, &self.rules, how, allowed);
    }

    /// New settings (an edit while running).
    pub fn set_settings(&mut self, settings: Settings, cx: &Cx<'_>) {
        self.settings = settings;
        self.findings_unruled.clear();
        self.rebuild(cx);
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The rules in force.
    pub fn rules(&self) -> &RuleSet {
        &self.rules
    }

    /// What to carry out, in order.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }

    /// The servers, as Vergil sees them.
    pub fn servers(&self) -> &BTreeMap<i64, ServerView> {
        &self.servers
    }

    /// How much it keeps in memory about players for moments (chat for split words, , cooldowns, names asked
    /// about, name kicks, mutes put back, votes explained, respawns): each goes once it no longer matters (X5).
    pub fn kept(&self) -> usize {
        self.memory.len() + self.picks.len() + self.used.len() + self.names_asked.len() + self.name_kicks.len() + self.put_back.len() + self.told.len() + self.respawned.len()
    }

    /// How many echoes are waited for.
    pub fn echoes_waiting(&self) -> usize {
        self.echoes.len()
    }

    // ---- servers coming and going ----------------------------------------------------------------------------------

    /// A server looked after, with its own mode (`None`: Vergil's setting).
    pub fn server_added(&mut self, id: i64, name: &str, mode: Option<Mode>) {
        let view = self.servers.entry(id).or_insert_with(|| ServerView {
            id,
            name: name.to_owned(),
            connected: false,
            players: BTreeMap::new(),
            mode,
            phase: None,
            server_phase: None,
            own_teams: None,
            balance_on: false,
            balance: crate::balance::Balancer::default(),
            once: None,
            players_at: None,
            has_immune: None,
            admins: None,
            has_roles: None,
            roles: None,
            roles_tried: BTreeSet::new(),
            engines: HashMap::new(),
            checked: None,
            asked_names: None,
            phase_heard: None,
            server_phase_heard: None,
            left: Vec::new(),
        });
        view.name = name.to_owned();
        view.mode = mode;
    }

    /// A server forgotten.
    pub fn server_gone(&mut self, id: i64) {
        self.servers.remove(&id);
        self.lanes.remove(&id);
        self.link_since.remove(&id);
        self.broke_at.remove(&id);
        self.rules_gone(id);
    }

    /// Vergil on a server: its own mode, else on (or dry run, as Vergil's setting says), off when Vergil is off.
    pub fn mode(&self, server: i64) -> Mode {
        if !self.settings.enabled {
            return Mode::Off;
        }
        if self.settings.all_dry {
            return Mode::DryRun;
        }
        let own = self.servers.get(&server).and_then(|s| s.mode);
        own.unwrap_or(if self.settings.dry_run { Mode::DryRun } else { Mode::On })
    }

    /// A server's console signed in: who's on is read again, and its lists are looked at against Huragok's (a ban, an
    /// admin or an immune player it lacks is put on; one lifted while it was away comes off).
    pub fn connected(&mut self, cx: &Cx<'_>, server: i64) {
        self.stamp(cx);
        let Some(view) = self.servers.get_mut(&server) else { return };
        view.connected = true;
        view.players.clear();
        view.left.clear();
        view.has_immune = None;
        view.admins = None;
        view.has_roles = None;
        view.roles = None;
        view.roles_tried.clear();
        view.engines.clear();
        view.server_phase = None;
        self.link_since.insert(server, cx.clock.wall);
        self.findings_break(server, cx.clock.wall);
        self.balance_break(server);
        self.rules_connected(cx, server);
        self.ask_players(server);
        self.check_lists(cx, server);
    }

    /// A server's console dropped: who's on isn't known until it's back.
    pub fn disconnected(&mut self, server: i64) {
        if let Some(view) = self.servers.get_mut(&server) {
            view.connected = false;
            view.players.clear();
            view.left.clear();
            view.engines.clear();
            let wall = self.clock_wall.max(self.link_since.get(&server).copied().unwrap_or(0));
            self.findings_break(server, wall);
            self.balance_break(server);
            self.rules_disconnected(server);
        }
    }

    fn ask_players(&mut self, server: i64) {
        let asked = self.clock_mono;
        self.send(server, vec![Line::new("players", &[], None)], Some("players"), false, Then::Players { asked });
    }

    /// The log says a player proved who they are (0.10): their name is the console's to give now.
    pub fn named_soon(&mut self, server: i64) {
        if self.servers.get(&server).is_some_and(|s| s.connected && s.players.values().any(|p| p.name.is_empty())) {
            self.ask_players(server);
        }
    }

    /// The console's `players` reply (the service's own refresh, every 30 s, or Vergil's), asked at `asked` (Vergil's
    /// clock). It's handed over after its answer came, so a join or a leave heard since it was asked is newer than it:
    /// a joiner it doesn't list stays on, and a leaver it lists isn't brought back (the audit of 7 December 2026, D1:
    /// the joiner dropped came back as "already on", never welcomed).
    pub fn players_reply(&mut self, cx: &Cx<'_>, server: i64, data: &Value, asked: Instant) {
        self.stamp(cx);
        let Some(entries) = data.get("players").and_then(Value::as_array) else { return };
        let Some(view) = self.servers.get_mut(&server) else { return };
        let gone: Vec<(u32, String)> = view.left.iter().filter(|(_, _, at)| *at > asked).map(|(number, id, _)| (*number, id.clone())).collect();
        view.left.retain(|(_, _, at)| *at > asked); // the older ones this reading knows of
        let mut fresh = BTreeMap::new();
        for entry in entries {
            let Some(number) = number_of(entry.get("number")) else { continue };
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("").to_lowercase();
            if id.is_empty() || gone.iter().any(|(n, left)| *n == number && *left == id) {
                continue;
            }
            let old = view.players.get(&number).filter(|p| p.id == id).cloned();
            let name = entry.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
            let player = Player {
                number,
                name: if name.is_empty() { old.as_ref().map(|p| p.name.clone()).unwrap_or_default() } else { name },
                ip: entry.get("ip").and_then(Value::as_str).map(str::to_owned).or_else(|| old.as_ref().and_then(|p| p.ip.clone())),
                muted: entry.get("muted").and_then(Value::as_bool).unwrap_or(false),
                team: entry.get("team").and_then(Value::as_str).map(str::to_owned),
                service_tag: entry.get("service_tag").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned),
                device: entry.get("device").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty() && !d.eq_ignore_ascii_case("unavailable")).map(str::to_owned),
                alive: entry.get("alive").and_then(Value::as_bool),
                admin: entry.get("admin").and_then(Value::as_bool).unwrap_or(false),
                joined: old.as_ref().map_or(cx.clock.wall, |p| p.joined),
                since: old.as_ref().map_or(cx.clock.mono, |p| p.since),
                recorded: old.as_ref().is_some_and(|p| p.recorded),
                came: old.as_ref().is_some_and(|p| p.came),
                checked: old.as_ref().and_then(|p| p.checked.clone()),
                id,
            };
            fresh.insert(number, player);
        }
        for (number, player) in &view.players {
            if player.came && player.since > asked {
                fresh.insert(*number, player.clone()); // joined since it was asked: theirs, whatever it says
            }
        }
        view.players = fresh;
        view.engines = engines_of(data);
        let numbers: Vec<u32> = view.players.keys().copied().collect();
        for number in numbers {
            self.look_at(cx, server, number, false);
        }
        self.balance_look(cx, server);
        self.rules_players(cx, server, data);
    }

    /// One announcement from a server's console.
    pub fn event(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        self.event_at(cx, server, name, data, None);
    }

    /// One announcement from a server's console, with when the server said it was (`time`, seconds since 1970): then
    /// the findings lane hears it too (D35), counting by the server's own times.
    pub fn event_at(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>, time: Option<f64>) {
        self.stamp(cx);
        if !self.servers.contains_key(&server) {
            return;
        }
        self.heard(cx, server, name, data);
        self.findings_hear(cx, server, name, data, time);
        self.rules_event(cx, server, name, data);
    }

    fn heard(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Map<String, Value>) {
        match name {
            "join" => self.joined(cx, server, data),
            "leave" => self.left(cx, server, data),
            "chat" => self.chatted(cx, server, data),
            "phase" => {
                if let (Some(view), Some(phase)) = (self.servers.get_mut(&server), data.get("phase").and_then(Value::as_str)) {
                    view.phase = Some(phase.to_owned());
                    view.phase_heard = Some(cx.clock.mono);
                }
            }
            // 0.10.12: `{"phase": "in_game", "since": …}`; team balance moves players only in the lobby or a round
            "server_phase" => {
                if let (Some(view), Some(phase)) = (self.servers.get_mut(&server), data.get("phase").and_then(Value::as_str)) {
                    view.server_phase = Some(phase.to_owned());
                    view.server_phase_heard = Some(cx.clock.mono);
                }
            }
            "kick" | "ban" | "unban" | "mute" | "unmute" | "pardon" | "admin_added" | "admin_removed" => {
                self.announced(cx, server, name, data);
            }
            "role_added" | "role_removed" => self.role_announced(cx, server, name, data),
            "vote" => self.voted(cx, server, data),
            _ => {}
        }
    }

    /// An action's answer in: the ledger's ok and reply; when it failed, said in the log and to whoever asked
    /// (`place`: where it failed, "on Alpha"), and a request it confirmed left waiting if a console turned it down
    /// (`refused`); else that request is decided.
    #[allow(clippy::too_many_arguments)] // an answer's parts
    fn action_answered(&mut self, cx: &Cx<'_>, server: i64, action: i64, caller: Option<(i64, String)>, what: &str, ok: bool, text: &str, place: &str, refused: bool) {
        let result = cx.book.answered(action, ok, text);
        self.db("an action's answer", result);
        let mut confirming = self.confirming.remove(&action);
        if !ok {
            self.log(Level::Warning, Some(server), "moderation", format!("couldn't {what} {place}: {text}"));
            let waiting = confirming.as_ref().filter(|_| refused).map(|c| format!(" Request {} is still waiting.", c.row.slot)).unwrap_or_default();
            if let Some((at, id)) = caller {
                self.tell(at, &id, &format!("Couldn't {what} {place}: {text}{waiting}"));
            }
            if refused {
                confirming = None;
            }
        }
        if let Some(confirming) = confirming {
            self.request_confirmed(cx, confirming);
        }
    }

    /// The answers to a job.
    pub fn answered(&mut self, cx: &Cx<'_>, ticket: u64, answers: Vec<Answer>) {
        self.stamp(cx);
        let Some(pending) = self.pending.remove(&ticket) else { return };
        self.unmark_gone(cx, &pending, &answers);
        let first = answers.first().cloned().unwrap_or(Answer::NotSent("nothing was sent".to_owned()));
        match pending.then {
            Then::Nothing => {}
            Then::Action { action, caller, what } => {
                let ok = answers.iter().all(Answer::ok);
                let text = answers.iter().map(Answer::text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" | ");
                // Only a console turning it down leaves a request waiting. One that answered late, or whose link
                // dropped, didn't: what it ran is on Huragok's list already and reaches the server as it can, so the
                // request is decided, never left to be confirmed (and done) twice (the audit of 7 December 2026, A7)
                let refused = answers.iter().any(|a| matches!(a, Answer::Reply { ok: false, .. }));
                let place = format!("on {}", self.server_name(pending.server));
                self.action_answered(cx, pending.server, action, caller, &what, ok, &text, &place, refused);
            }
            Then::LetBack { action } => {
                let Some(mut gathered) = self.letting_back.remove(&action) else { return };
                // Let back here if any of its lines went: a timed kick's unban, or the plain kick's pardon
                if answers.iter().any(Answer::ok) {
                    gathered.back.push(pending.server);
                } else {
                    let text = answers.iter().map(Answer::text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" | ");
                    let refused = answers.iter().any(|a| matches!(a, Answer::Reply { ok: false, .. }));
                    gathered.refused.push((pending.server, text, refused));
                }
                gathered.waiting = gathered.waiting.saturating_sub(1);
                if gathered.waiting > 0 {
                    self.letting_back.insert(action, gathered);
                    return;
                }
                let LetBack { back, refused, caller, what, .. } = gathered;
                let ok = !back.is_empty();
                let not_here = refused.iter().map(|(s, text, _)| format!("{}: {text}", self.server_name(*s))).collect::<Vec<_>>().join(" | ");
                let text = if ok {
                    let here = back.iter().map(|s| self.server_name(*s)).collect::<Vec<_>>().join(", ");
                    if not_here.is_empty() { format!("let back on {here}") } else { format!("let back on {here}; not on {not_here}") }
                } else {
                    not_here
                };
                let any_refused = refused.iter().any(|(_, _, refused)| *refused);
                let server = back.first().or(refused.first().map(|(s, _, _)| s)).copied().unwrap_or(pending.server);
                self.action_answered(cx, server, action, caller, &what, ok, &text, "on any server", any_refused);
            }
            Then::Bans => {
                if let Some(data) = first.data().cloned() {
                    self.bans_listed(cx, pending.server, &data);
                }
            }
            Then::Admins => {
                if let Some(data) = first.data().cloned() {
                    self.admins_listed(cx, pending.server, &data);
                }
            }
            Then::Immune => {
                let data = first.data().cloned();
                self.immune_listed(cx, pending.server, data.as_ref());
            }
            Then::Vpn => {
                if let Some(data) = first.data().cloned() {
                    self.vpn_listed(cx, pending.server, &data);
                }
            }
            Then::Roles => self.roles_listed(cx, pending.server, &first),
            Then::Reloaded => self.reloaded(pending.server, &first),
            Then::Players { asked } => {
                if let Some(data) = first.data().cloned() {
                    self.players_reply(cx, pending.server, &data, asked);
                }
            }
            Then::Cancelled { player, line } => {
                if first.ok() {
                    let gap = self.told.get(&player).is_none_or(|at| cx.clock.mono.duration_since(*at) >= Duration::from_secs(30));
                    if gap {
                        self.told.insert(player.clone(), cx.clock.mono);
                        self.tell(pending.server, &player, &line);
                    }
                }
            }
            Then::Told { caller } => {
                let text = first.text();
                let line = if first.ok() { text } else { format!("Couldn't: {text}") };
                if let Some((at, id)) = caller
                    && !line.trim().is_empty()
                {
                    self.tell(at, &id, &line);
                }
            }
            Then::Staff { action, caller, what, done } => {
                let ok = answers.iter().all(Answer::ok);
                let text = answers.iter().map(Answer::text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" | ");
                if action != 0 {
                    let result = cx.book.answered(action, ok, &text);
                    self.db("an action's answer", result);
                }
                let server = self.server_name(pending.server);
                if !ok {
                    self.log(Level::Warning, Some(pending.server), "staff", format!("couldn't {what} on {server}: {text}"));
                }
                let line = if ok { done } else { Some(format!("Couldn't {what} on {server}: {text}")) };
                if let (Some((at, id)), Some(line)) = (caller, line) {
                    self.tell(at, &id, &line);
                }
            }
            Then::Said => {
                let ok = !answers.is_empty() && answers.iter().all(Answer::ok);
                let why = answers.iter().find(|a| !a.ok()).map(Answer::text).unwrap_or_default();
                self.out.push(Effect::Said { ticket, ok, why });
            }
            Then::Rule { run, step, action } => self.rule_answered(cx, run, step, action, &answers),
            Then::RuleLive { run, step, setting } => self.rule_live_answered(cx, pending.server, run, step, &setting, &answers),
            Then::RuleSaid { run, step } => self.rule_answered_with(cx, run, step, 0, &answers, true),
            Then::RulePanel { run, step, id, buttons, hide } => self.rule_panel_answered(cx, pending.server, run, step, &id, buttons, hide, &answers),
        }
    }

    /// The echo marks of a job's commands that won't be announced taken back, in memory and in `echoes`: refused, or
    /// never sent. One sent with no answer in time may still run, so its mark waits.
    fn unmark_gone(&mut self, cx: &Cx<'_>, pending: &Pending, answers: &[Answer]) {
        for (mark, answer) in pending.marks.iter().zip(answers.iter().map(Some).chain(std::iter::repeat(None))) {
            let Some((kind, target, until)) = mark else { continue };
            let gone = match answer {
                Some(Answer::Reply { ok, .. }) => !ok,
                Some(Answer::NotSent(_)) | None => true,
                Some(Answer::NoReply(_)) => false,
            };
            if gone && self.echoes.unmark(pending.server, *kind, target).is_some() {
                let (row_kind, row_target) = kind.row(target);
                let result = cx.book.remove_echo(pending.server, row_kind, &row_target, *until);
                self.db("an echo", result);
            }
        }
    }

    /// Huragok is closing: a job's answers as its server's outbox gave them back, the jobs still waiting answered as
    /// never sent. Only their echo marks are taken back (nothing else is acted on as it closes), so the next start
    /// waits on no echo that can't come: a ban queued behind a slow server kept its mark through the restart, and for
    /// up to 15 minutes the sweep skipped it and the player it banned could join there (X12, the audit of 4 December
    /// 2026). What was in flight answers late or never, and its mark waits as it must.
    pub fn closing_answered(&mut self, cx: &Cx<'_>, ticket: u64, answers: &[Answer]) {
        self.stamp(cx);
        if let Some(pending) = self.pending.remove(&ticket) {
            self.unmark_gone(cx, &pending, answers);
        }
    }

    /// A `[Server]` line for everyone on a server, as its console's own `say` for `by` (so the server's announcement
    /// names them), the way `!say` sends it (`huragok say`, D27): wrapped into chat lines, control characters taken
    /// out. Its ticket, whose [`Effect::Said`] says how it went; or why it can't go now (the console isn't connected).
    pub fn say_as(&mut self, server: i64, text: &str, by: &str) -> Result<u64, String> {
        let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
        let text = text.trim();
        if text.is_empty() {
            return Err("there's nothing to say".to_owned());
        }
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            return Err("its console isn't connected".to_owned());
        }
        let by = if by.trim().is_empty() { "Host" } else { by.trim() };
        let lines = crate::tag::wrap(text, crate::tag::CHAT_LINE).into_iter().map(|line| Line::new("say", &[&line], Some(by))).collect();
        Ok(self.send(server, lines, None, false, Then::Said))
    }

    // ---- plumbing --------------------------------------------------------------------------------------------------

    fn stamp(&mut self, cx: &Cx<'_>) {
        self.clock_wall = cx.clock.wall;
        self.clock_mono = cx.clock.mono;
    }

    fn log(&mut self, level: Level, server: Option<i64>, kind: &'static str, text: String) {
        self.out.push(Effect::Log { level, server, kind, text });
    }

    /// A database result: a failure is said once for each kind of read or write, and the default stands in.
    fn db<T: Default>(&mut self, what: &'static str, result: crate::book::Result<T>) -> T {
        match result {
            Ok(value) => {
                self.failed.remove(what);
                value
            }
            Err(error) => {
                if self.failed.insert(what) {
                    self.log(Level::Error, None, "log", format!("couldn't read or write {what} in the database ({error}); carrying on"));
                }
                T::default()
            }
        }
    }

    /// Commands for a server, each moderation command's echo marked as it goes (X12). The job's ticket.
    fn send(&mut self, server: i64, lines: Vec<Line>, key: Option<&str>, stop_on_refusal: bool, then: Then) -> u64 {
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.pending.insert(ticket, Pending { server, marks: Vec::new(), then });
        self.out.push(Effect::Send(Job { server, ticket, key: key.map(str::to_owned), lines, stop_on_refusal }));
        ticket
    }

    /// [`Vergil::send`], with the echoes marked now (in memory and in `echoes`), before any answer: the announcement
    /// can come first.
    fn send_marked(&mut self, cx: &Cx<'_>, server: i64, lines: Vec<Line>, key: Option<&str>, stop: bool, then: Then) -> u64 {
        let marks: Vec<Option<(EchoKind, String, i64)>> = lines
            .iter()
            .map(|line| {
                line.echo().map(|(kind, target)| {
                    let until = self.echoes.mark(server, kind, &target, cx.clock.mono, cx.clock.wall);
                    (kind, target, until)
                })
            })
            .collect();
        for (kind, target, until) in marks.iter().flatten() {
            let (row_kind, row_target) = kind.row(target);
            let result = cx.book.add_echo(server, row_kind, &row_target, *until);
            self.db("an echo", result);
        }
        let ticket = self.send(server, lines, key, stop, then);
        if let Some(pending) = self.pending.get_mut(&ticket) {
            pending.marks = marks;
        }
        ticket
    }

    /// Whether an announcement is the answer to something Huragok sent (its mark used up, X12).
    fn echo(&mut self, cx: &Cx<'_>, server: i64, kind: EchoKind, target: &str) -> bool {
        match self.echoes.take(server, kind, target, cx.clock.mono) {
            Some(until) => {
                let (row_kind, row_target) = kind.row(target);
                let result = cx.book.remove_echo(server, row_kind, &row_target, until);
                self.db("an echo", result);
                true
            }
            None => false,
        }
    }

    /// A private line for a player, wrapped as chat lines.
    fn tell(&mut self, server: i64, player_id: &str, text: &str) {
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            return;
        }
        let lines = crate::tag::wrap(text, crate::tag::CHAT_LINE)
            .into_iter()
            .map(|line| Line::new("tell", &[player_id, &line], None))
            .collect();
        self.send(server, lines, None, false, Then::Nothing);
    }

    /// A private line for a player, from outside Vergil (a restart a command asked for that couldn't happen).
    pub fn tell_player(&mut self, server: i64, player_id: &str, text: &str) {
        self.tell(server, player_id, text);
    }

    /// A line everyone on a server reads.
    fn say(&mut self, server: i64, text: &str) {
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            return;
        }
        let lines = crate::tag::wrap(text, crate::tag::CHAT_LINE).into_iter().map(|line| Line::new("say", &[&line], None)).collect();
        self.send(server, lines, None, false, Then::Nothing);
    }

    fn server_name(&self, server: i64) -> String {
        self.servers.get(&server).map_or_else(|| format!("server {server}"), |s| s.name.clone())
    }

    /// Every server a player is on now (connected ones), with them as each sees them.
    fn on(&self, id: &str) -> Vec<(i64, Player)> {
        self.servers
            .values()
            .filter(|s| s.connected)
            .flat_map(|s| s.players.values().filter(|p| p.id == id).map(move |p| (s.id, p.clone())))
            .collect()
    }

    /// Every connected server.
    fn connected_servers(&self) -> Vec<i64> {
        self.servers.values().filter(|s| s.connected).map(|s| s.id).collect()
    }

    /// Everyone on, for the finder.
    fn roster(&self) -> Vec<OnServer> {
        self.servers
            .values()
            .filter(|s| s.connected)
            .flat_map(|s| {
                s.players.values().map(move |p| OnServer {
                    server: s.id,
                    server_name: s.name.clone(),
                    number: p.number,
                    id: p.id.clone(),
                    name: p.name.clone(),
                })
            })
            .collect()
    }

    /// A player as players read them: with their #number where they are.
    fn public_tag(&self, id: &str, name: &str) -> String {
        match self.on(id).first() {
            Some((server, player)) => {
                let name = if player.name.is_empty() { name } else { &player.name };
                crate::tag::tag(name, id, &format!("#{}", player.number), &self.server_name(*server), false)
            }
            None => crate::tag::tag(name, id, "", "", false),
        }
    }

    /// Their rank (the database's; a failed read is no rank).
    fn rank(&mut self, cx: &Cx<'_>, id: &str) -> Rank {
        let result = cx.book.rank_by_id(id);
        self.db("a rank", result)
    }

    /// Whether Vergil leaves them alone: a rank it never catches (their rank anywhere: ranks are every server's).
    fn exempt(&mut self, cx: &Cx<'_>, id: &str) -> bool {
        let rank = self.rank(cx, id);
        self.settings.exempt.contains(&rank)
    }
}

/// Who's who by engine number in a `players` reply (0.10.12: `engine_id`, digits as text): players, their guests, and
/// the guests listed apart (`guest_players`), each with their player ID ("" for a guest), name and team.
fn engines_of(data: &Value) -> HashMap<String, InGame> {
    let text = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let mut out = HashMap::new();
    let mut take = |row: &Value, host: bool| {
        let engine = text(row.get("engine_id"));
        if engine.is_empty() {
            return;
        }
        let id = if host { text(row.get("id")).to_lowercase() } else { String::new() };
        let team = row.get("team").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_lowercase);
        out.insert(engine, InGame { id, name: text(row.get("name")), team });
    };
    for row in data.get("players").and_then(Value::as_array).into_iter().flatten() {
        take(row, true);
        for guest in row.get("guest_players").and_then(Value::as_array).into_iter().flatten() {
            take(guest, false);
        }
    }
    for guest in data.get("guest_players").and_then(Value::as_array).into_iter().flatten() {
        take(guest, false);
    }
    out
}

/// A number from an event or a reply: a number, or digits in text.
fn number_of(value: Option<&Value>) -> Option<u32> {
    match value? {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn text_of(data: &Map<String, Value>, key: &str) -> String {
    match data.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moderation_command_names_its_echo_and_others_have_none() {
        let ban = Line::new("ban", &["ABC", "7d", "why"], Some("Mod"));
        assert_eq!(ban.echo(), Some((EchoKind::Ban, "abc".to_owned())));
        assert_eq!(Line::new("admin", &["add", "XYZ"], None).echo(), Some((EchoKind::Admin, "xyz".to_owned())));
        assert_eq!(Line::new("admin", &[], None).echo(), None, "the list isn't a change");
        assert_eq!(Line::new("role", &["add", "XYZ", "vip"], None).echo(), Some((EchoKind::Role, "xyz".to_owned())));
        assert_eq!(Line::new("role", &["remove", "XYZ"], None).echo(), Some((EchoKind::Role, "xyz".to_owned())));
        assert_eq!(Line::new("role", &["list"], None).echo(), None, "the list isn't a change");
        assert_eq!(Line::new("reload", &[], None).echo(), None);
        assert_eq!(Line::new("tell", &["abc", "hi"], None).echo(), None);
        assert_eq!(Line::new("players", &[], None).echo(), None);
    }
}
