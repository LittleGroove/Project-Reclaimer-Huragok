//! What a line can say: [`LogEvent`] for server.log, [`ConsoleEvent`] for the program's console.
//!
//! Each event keeps the Python version's bus name ([`LogEvent::name`], [`ConsoleEvent::name`]), so the two versions'
//! records read alike. Text stays text: a player called `007` is not the number 7, a playlist `1.10` isn't `1.1`.

use std::fmt;

/// The `HH:MM:SS ` (UTC) a 0.9 line starts with. 0.10's lines have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Clock {
    /// Hours.
    pub hour: u8,
    /// Minutes.
    pub minute: u8,
    /// Seconds.
    pub second: u8,
}

impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}

/// A line read: what it says, and its clock when it had one.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed<E> {
    /// The line's own time, when it starts with one (0.9).
    pub clock: Option<Clock>,
    /// What it says.
    pub event: E,
}

/// How far a 0.9 game's countdown got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CountdownStep {
    /// It began.
    Started,
    /// It ran out: the game starts.
    Finished,
    /// It was called off.
    Cancelled,
}

impl CountdownStep {
    /// `"started"`, `"finished"`, `"cancelled"`.
    pub const fn word(self) -> &'static str {
        match self {
            CountdownStep::Started => "started",
            CountdownStep::Finished => "finished",
            CountdownStep::Cancelled => "cancelled",
        }
    }
}

/// The lockout a fifth wrong password brings (0.9.18: "… gave a wrong password 5 times; refusing 127.0.0.1 for 10
/// minutes.").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Lockout {
    /// Wrong passwords in a row.
    pub times: u32,
    /// The address refused (without its port).
    pub refused: String,
    /// For how long.
    pub minutes: u32,
}

/// A game the server couldn't play (0.10.6 and later), from its console or its server.log.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GameSkip {
    /// What happened to it.
    pub what: SkipKind,
    /// The game, as the line names it (0.10.9's console gives a playlist's game by its number: `"1"`).
    pub game: String,
    /// The server named in quotes, on the supervisor's lines.
    pub server: Option<String>,
    /// Why, in the program's words.
    pub reason: Option<String>,
    /// How many times in a row.
    pub times: Option<u32>,
    /// Out of how many (a retry's "1 of 3").
    pub of: Option<u32>,
    /// Seconds until it's started again (a retry).
    pub wait: Option<u32>,
    /// How long it's skipped for, in the program's words (`"30 minutes"`).
    pub skip: Option<String>,
}

/// What happened to a game the server couldn't play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkipKind {
    /// Its map failed to load: the game is started again (0.10.8: up to three times in a row).
    Retry,
    /// Then skipped for a while (0.10.8: 30 minutes; never drawn or on a ballot meanwhile).
    Skipped,
    /// Its content can't be made (too big for memory…): skipped from now on.
    Unplayable,
    /// No game of its playlist can be played: the server stopped.
    NonePlayable,
    /// A game the console chose, outside the playlist, couldn't be played: nothing skipped.
    Outside,
    /// A skipped game's time ran out: it's drawn again.
    SkipEnded,
    /// The game process's side of a failed load: the server starts again.
    LoadFailed,
    /// 0.10.6: a game that ended with no results, twice with players in it, is passed over.
    NoResults,
}

impl SkipKind {
    /// The Python version's word for it (`what`).
    pub const fn word(self) -> &'static str {
        match self {
            SkipKind::Retry => "retry",
            SkipKind::Skipped => "skipped",
            SkipKind::Unplayable => "unplayable",
            SkipKind::NonePlayable => "none_playable",
            SkipKind::Outside => "outside",
            SkipKind::SkipEnded => "skip_ended",
            SkipKind::LoadFailed => "load_failed",
            SkipKind::NoResults => "no_results",
        }
    }
}

/// A mod or content file the program couldn't use (`log.mod_problem`). Some are said again every couple of minutes
/// as the program looks at its content again: whoever shows them says each once a start.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModProblem {
    /// Which kind, with what the line names.
    pub kind: ModKind,
    /// The line itself, without its clock or tag.
    pub text: String,
}

/// The kinds of mod and content trouble, each with what its line names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    /// A content file skipped ("Skipped content file C:\…\7ef5.bin: Expected an MCC BLF variant file").
    Content {
        /// The file.
        path: String,
        /// Why.
        reason: String,
    },
    /// A customization mod's characters left out.
    Characters {
        /// The mod, when named.
        name: Option<String>,
        /// Why, when said.
        reason: Option<String>,
    },
    /// A mod package left out.
    Package {
        /// The package.
        name: String,
        /// Why.
        reason: String,
    },
    /// The server's games use mods it doesn't share: players who lack them can't join (0.9).
    NotShared {
        /// The mods.
        name: String,
    },
    /// The game has more Forge objects, characters and mods than a join can carry.
    TooBig,
    /// Characters or Forge objects not offered as packs.
    Packs {
        /// Why.
        reason: String,
    },
    /// Too many custom maps.
    MapSlots {
        /// How many were left out, when said.
        count: Option<u32>,
    },
    /// A custom map's ID: shared with another, or missing.
    MapId {
        /// The map sharing its engine index.
        name: Option<String>,
        /// The maps with no map ID.
        maps: Option<String>,
    },
    /// Left out of the Forge library, or a map's Forge objects left out.
    Forge {
        /// The maps left out of the library.
        maps: Option<String>,
        /// The map whose objects were left out.
        map: Option<String>,
        /// Why, when said.
        reason: Option<String>,
    },
}

impl ModKind {
    /// The Python version's word for it (`kind`).
    pub const fn word(&self) -> &'static str {
        match self {
            ModKind::Content { .. } => "content",
            ModKind::Characters { .. } => "characters",
            ModKind::Package { .. } => "package",
            ModKind::NotShared { .. } => "not_shared",
            ModKind::TooBig => "too_big",
            ModKind::Packs { .. } => "packs",
            ModKind::MapSlots { .. } => "map_slots",
            ModKind::MapId { .. } => "map_id",
            ModKind::Forge { .. } => "forge",
        }
    }
}

/// What server.log said: one of the kinds of line Huragok knows (`log.*` in the Python version).
#[derive(Clone, Debug, PartialEq)]
pub enum LogEvent {
    /// A console command echoed: what someone typed, never the server's own line (0.9: `RCON 127.0.0.1:60106 as
    /// Alice: say hi`; 0.10: `[rcon] 127.0.0.1:59795: immune list`).
    RconCommand {
        /// The tool's address.
        address: String,
        /// Who it was typed for (0.9.18 has no `by`).
        by: Option<String>,
        /// The command, as typed.
        command: String,
    },
    /// A tool signed in to the console.
    RconSignin {
        /// Its address.
        address: String,
        /// How (`"WebSocket, from the server's machine"`).
        how: String,
        /// On the spot kept for the server's own machine.
        host_slot: bool,
    },
    /// A tool was turned away ("4 tools are connected").
    RconRefused {
        /// Its address.
        address: String,
        /// Why.
        reason: String,
    },
    /// A tool gave a wrong password; at the fifth (0.9.18) its whole address is locked out. The lockout is what
    /// `rcon::Rcon::lockout_line` takes.
    RconWrongPassword {
        /// The tool's address.
        address: String,
        /// The lockout, when this one brought it.
        lockout: Option<Lockout>,
    },
    /// 0.9: a player connecting, past the admission check (`Bravo connected from … (player ID …, ping 31 ms).`).
    Connected {
        /// Their name.
        name: String,
        /// Their player ID (lower case).
        id: String,
    },
    /// 0.10: a machine connecting (`[online] connected to 0x… at 203.0.113.9:51234`). A visit may follow for it.
    MachineConnected {
        /// The connection's handle.
        handle: String,
        /// Its address.
        address: String,
    },
    /// 0.10.9: the connection just made from this address was a look at the server's mods (or a bot's): nobody
    /// trying to get in.
    Visit {
        /// What kind of visit (`"mods or a bot"`).
        what: String,
        /// The address, with its port.
        address: String,
    },
    /// 0.10: its game opened a map file (`[maps] <map> opens <path>`): from 0.10.12 (3 December 2026) the path is
    /// whole, so a mod's map names the mod's folder (`…\Mods\Workshop\<item>\maps\<map>.map`, Steam's
    /// `…\workshop\content\976730\<item>\…`, a hand copy's `…\Mods\<item>\…`); 0.10.5's named some by their
    /// place in the game folder alone (`halo3\maps\<map>.map`). A game keeps a mod's map open from the first time it
    /// plays it (D48): [`LogEvent::mod_item`] says whose.
    MapOpened {
        /// The map, as the line names it (its slot: a mod map may open in a stock map's place).
        map: String,
        /// The file, as written.
        path: String,
    },
    /// 0.10: the server let a player in, under a number and their network key; their name comes later.
    Admitted {
        /// Their number on this server.
        number: u32,
        /// Their network key, 0.10's player ID (lower case).
        id: String,
        /// Their address.
        address: String,
    },
    /// 0.10: a connection's player proved who they are: their name, at last.
    Identified {
        /// The connection's handle.
        handle: String,
        /// Their name.
        name: String,
    },
    /// 0.10: a player left. Their key comes from the line that let them in ([`crate::LogReader`] fills it in).
    Left {
        /// Their number.
        number: u32,
        /// Their name (empty when it was never known).
        name: String,
        /// Why, when said.
        reason: Option<String>,
        /// Their network key, when the line letting them in was read.
        id: Option<String>,
    },
    /// 0.9: a player got in once the map loaded (`Community roster: Bravo joined the server`, or ODST's own words).
    Joined {
        /// Their name.
        name: String,
    },
    /// The server takes joins (0.9: "Online: players join at 203.0.113.7:49176."; 0.10: `[online] taking joins`).
    Online {
        /// Where players join (0.9 only).
        address: Option<String>,
    },
    /// A playlist's ballot opened.
    BallotOpened {
        /// The playlist, as its lobby shows it.
        playlist: String,
        /// The games on the ballot (0.10: `"Race on Road Course, Death Race on Grand Prix"`).
        choices: Option<String>,
        /// How long the vote lasts (0.10.8 and later).
        seconds: Option<u32>,
    },
    /// The game players picked (`"BR Fiesta CTF on HugeGrass Rebalance"`).
    BallotPicked {
        /// The game.
        picked: String,
        /// Its kind (`"Custom"`), when said.
        kind: Option<String>,
    },
    /// How many of the picked game's own rules and options were applied.
    GameOverrides {
        /// How many.
        count: u32,
        /// The mode they're for.
        mode: String,
    },
    /// 0.9: a game's countdown.
    Countdown {
        /// Started, finished or cancelled.
        step: CountdownStep,
        /// Its length.
        seconds: Option<u32>,
        /// What kind (`"Playlist"`).
        kind: Option<String>,
    },
    /// 0.10: the lobby's countdown to a game (it started).
    LobbyCountdown {
        /// Players in the lobby.
        players: u32,
        /// The game.
        game: String,
        /// Its length.
        seconds: u32,
    },
    /// A game or round ended early ("every player left: ending the game").
    EarlyEnd {
        /// What the line says.
        text: String,
    },
    /// 0.9: a vote the server turned down as it was called ("Bravo could not call a vote: Alice can't be
    /// vote-kicked on this server.").
    VoteRefused {
        /// Who called it.
        caller: String,
        /// Why it was turned down.
        reason: String,
    },
    /// Where the server reports its games, and as which key.
    StatsReporting {
        /// The stats service's address.
        url: String,
        /// The server's public key.
        key: String,
    },
    /// The services the server uses as it starts (0.10.12): its stats service now, and this build's own, which an
    /// empty `stats_server` reports to.
    StatsServices {
        /// The stats service it uses.
        url: String,
        /// This build's own.
        default: String,
    },
    /// A report skipped, refused or abandoned.
    StatsProblem {
        /// What the line says.
        text: String,
    },
    /// A report sent.
    StatsReport {
        /// What the line says.
        text: String,
    },
    /// A player's rank as the stats service gives it back.
    StatsRecorded {
        /// The player.
        name: String,
        /// Their rank.
        rank: String,
        /// Its grade.
        grade: u32,
        /// Their EXP.
        exp: u64,
        /// Their skill.
        skill: u32,
    },
    /// The engine's own match report reached the host.
    MatchReport {
        /// What follows on the line.
        text: String,
    },
    /// A team change.
    TeamChange {
        /// What the line says.
        text: String,
    },
    /// A slot's time in the game.
    PlayerTime {
        /// The slot.
        slot: u32,
        /// Seconds.
        seconds: f64,
    },
    /// The server fell behind its frame rate.
    FallingBehind {
        /// The pace it fell under.
        fps: u32,
        /// Seconds behind…
        behind: u32,
        /// …of the last this many.
        window: u32,
        /// Frames a second on average, when said.
        average: Option<f64>,
        /// The longest frame.
        longest_ms: u32,
        /// Players on.
        players: u32,
    },
    /// What the server sent over the last minutes.
    Upload {
        /// Over how many minutes.
        minutes: u32,
        /// How much a second…
        rate: f64,
        /// …in these units (`"MB"`).
        unit: String,
        /// To how many players.
        players: u32,
    },
    /// Most or all players dropped at once (0.9).
    RosterLost {
        /// How many were lost…
        lost: u32,
        /// …of how many.
        of: u32,
        /// How many are still there.
        present: u32,
        /// The engine's own snapshot (JSON), when given.
        details: Option<String>,
    },
    /// What a reload of the configuration did.
    Reload {
        /// What the line says.
        text: String,
    },
    /// A game the server couldn't play.
    GameSkip(GameSkip),
    /// A mod or content file it couldn't use.
    ModProblem(ModProblem),
    /// Its game met a fault and ends (0.10's `[runtime]` lines, written as it crashes): what and where.
    Fault(Fault),
}

/// What a game that crashed wrote of its fault in server.log (`[runtime] …`), before its supervisor starts it again.
/// Seen on a real crash: 0.10.8's on a live server (21 November 2026) and 0.10.12's, provoked on a test
/// server (4 December 2026; `design/health-and-stats.md`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    /// `exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)`: the exception's code, where, and the system's
    /// parameters (an access violation's: 0 a read, 1 a write, 8 an execute; then the address).
    Exception {
        /// Its code, as written (`0xc0000005`).
        code: String,
        /// Where it happened.
        at: String,
        /// The system's parameters, as written.
        info: Vec<String>,
        /// It came while the system looked for the last one's handler (a fault while handling a fault).
        again: bool,
    },
    /// `the fault at 0x… is in translated code: +0xafcfff in the translation of image 0x180000000 placed at …`: in
    /// the game's own code (0.10 runs Halo 3's code translated), and where in it.
    InGameCode {
        /// Its place in the translated image (`+0xafcfff`).
        offset: String,
        /// The image's preferred base (`0x180000000`: Halo 3's).
        image: String,
    },
    /// `guest registers: none, this thread never ran guest code`: in a thread of the program's own, not the game's.
    OutsideGameCode,
}

impl LogEvent {
    /// The Workshop item whose file its game opened ([`LogEvent::MapOpened`]): the number right after a folder named
    /// `Workshop`, `Mods` or Steam's MCC app (`976730`) in its path, read with either slash. `None` for a file of no
    /// mod's folder (the game's own, or a path that names none).
    pub fn mod_item(&self) -> Option<u64> {
        let LogEvent::MapOpened { path, .. } = self else { return None };
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
        parts.windows(2).rev().find_map(|pair| {
            let before = pair[0].to_ascii_lowercase();
            let digits = !pair[1].is_empty() && pair[1].bytes().all(|b| b.is_ascii_digit());
            (digits && matches!(before.as_str(), "workshop" | "mods" | "976730")).then(|| pair[1].parse().ok()).flatten()
        })
    }

    /// The Python version's bus name: `"log.connected"`, `"log.game_skip"`…
    pub const fn name(&self) -> &'static str {
        match self {
            LogEvent::RconCommand { .. } => "log.rcon_command",
            LogEvent::RconSignin { .. } => "log.rcon_signin",
            LogEvent::RconRefused { .. } => "log.rcon_refused",
            LogEvent::RconWrongPassword { .. } => "log.rcon_wrong_password",
            LogEvent::Connected { .. } | LogEvent::MachineConnected { .. } => "log.connected",
            LogEvent::Visit { .. } => "log.visit",
            LogEvent::MapOpened { .. } => "log.map_opened",
            LogEvent::Admitted { .. } => "log.admitted",
            LogEvent::Identified { .. } => "log.identified",
            LogEvent::Left { .. } => "log.left",
            LogEvent::Joined { .. } => "log.joined",
            LogEvent::Online { .. } => "log.online",
            LogEvent::BallotOpened { .. } => "log.ballot_opened",
            LogEvent::BallotPicked { .. } => "log.ballot_picked",
            LogEvent::GameOverrides { .. } => "log.game_overrides",
            LogEvent::Countdown { .. } | LogEvent::LobbyCountdown { .. } => "log.countdown",
            LogEvent::EarlyEnd { .. } => "log.early_end",
            LogEvent::VoteRefused { .. } => "log.vote_refused",
            LogEvent::StatsReporting { .. } => "log.stats_reporting",
            LogEvent::StatsServices { .. } => "log.stats_services",
            LogEvent::StatsProblem { .. } => "log.stats_problem",
            LogEvent::StatsReport { .. } => "log.stats_report",
            LogEvent::StatsRecorded { .. } => "log.stats_recorded",
            LogEvent::MatchReport { .. } => "log.match_report",
            LogEvent::TeamChange { .. } => "log.team_change",
            LogEvent::PlayerTime { .. } => "log.player_time",
            LogEvent::FallingBehind { .. } => "log.falling_behind",
            LogEvent::Upload { .. } => "log.upload",
            LogEvent::RosterLost { .. } => "log.roster_lost",
            LogEvent::Reload { .. } => "log.reload",
            LogEvent::GameSkip(_) => "log.game_skip",
            LogEvent::ModProblem(_) => "log.mod_problem",
            LogEvent::Fault(_) => "log.fault",
        }
    }

    /// The minutes of a lockout this line says the server imposed on a tool's address, for
    /// `rcon::Rcon::lockout_line`.
    pub fn lockout_minutes(&self) -> Option<u32> {
        match self {
            LogEvent::RconWrongPassword { lockout: Some(lockout), .. } => Some(lockout.minutes),
            _ => None,
        }
    }
}

/// How the program's own supervisor says its server's game stopped, as the crash alert words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CrashKind {
    /// It stopped responding (0.10: answering).
    Hang,
    /// It crashed with an exception (0.10: "it crashed (exception 0xc0000005 at …)"): its server.log says more
    /// ([`Fault`]).
    Exception,
    /// Out of memory (0.10).
    Memory,
    /// The engine ended, or its probe worker failed.
    EngineExit,
    /// It went back to MCC's menus.
    Menus,
    /// It couldn't recover.
    Error,
    /// A panic.
    Panic,
    /// Anything else.
    Other,
}

impl CrashKind {
    /// The Python version's word for it (`kind`).
    pub const fn word(self) -> &'static str {
        match self {
            CrashKind::Hang => "hang",
            CrashKind::Exception => "exception",
            CrashKind::Memory => "memory",
            CrashKind::EngineExit => "engine_exit",
            CrashKind::Menus => "menus",
            CrashKind::Error => "error",
            CrashKind::Panic => "panic",
            CrashKind::Other => "other",
        }
    }
}

/// What the program's console said (`dedicated run`'s own supervisor; `server.*` in the Python version).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ConsoleEvent {
    /// Its server (re)started: 0.9 `[Alpha] started (process 24264); players join at …`, 0.10 `[server] "Alpha" on
    /// port 49176: Death Race on Road Course (pid 4312)`.
    Started {
        /// The server, as the console names it.
        server: String,
        /// Its game process.
        pid: u32,
        /// Where players join (0.9).
        address: Option<String>,
        /// Its game port (0.10).
        port: Option<u16>,
        /// The game it starts with (0.10).
        game: Option<String>,
    },
    /// Its server's game stopped and the program starts it again by itself: the game being played is over (the
    /// Superintendent's `Input::GameCrashed`).
    Crashed {
        /// The server, as the console names it.
        server: String,
        /// Why, in the program's words (what the crash alert says).
        reason: String,
        /// The kind, from those words.
        kind: CrashKind,
        /// How long it had run (0.10), in the program's words.
        uptime: Option<String>,
        /// When it starts again, in the program's words (`"5 s"`).
        wait: Option<String>,
    },
    /// The configuration was reloaded.
    Reloaded,
    /// Every server is stopped.
    AllStopped,
    /// An update is in place: every server stops to start on it.
    Updating {
        /// The new version (0.10).
        version: Option<String>,
    },
    /// What its own updater (`auto_update`) says at the start: on, or asked for without a feed.
    SelfUpdate {
        /// What the line says.
        text: String,
    },
    /// It's downloading an update.
    UpdateDownloading {
        /// The version.
        version: String,
    },
    /// An update failed (it tries again in an hour).
    UpdateFailed {
        /// Why.
        reason: String,
        /// The version not put in place (0.10), when said.
        version: Option<String>,
    },
    /// A Workshop item being fetched or checked ("acquiring from Steam", "installed", an error).
    Workshop {
        /// The item.
        item: u64,
        /// What the line says about it.
        text: String,
    },
    /// A mod map it can't use.
    MapSkipped {
        /// The map file.
        path: String,
        /// Why.
        reason: String,
    },
    /// A game it couldn't play.
    GameSkip(GameSkip),
}

impl ConsoleEvent {
    /// The Python version's bus name: `"server.started"`, `"server.crashed"`…
    pub const fn name(&self) -> &'static str {
        match self {
            ConsoleEvent::Started { .. } => "server.started",
            ConsoleEvent::Crashed { .. } => "server.crashed",
            ConsoleEvent::Reloaded => "server.reloaded",
            ConsoleEvent::AllStopped => "server.all_stopped",
            ConsoleEvent::Updating { .. } => "server.updating",
            ConsoleEvent::SelfUpdate { .. } => "server.self_update",
            ConsoleEvent::UpdateDownloading { .. } => "server.update_downloading",
            ConsoleEvent::UpdateFailed { .. } => "server.update_failed",
            ConsoleEvent::Workshop { .. } => "server.workshop",
            ConsoleEvent::MapSkipped { .. } => "server.map_skipped",
            ConsoleEvent::GameSkip(_) => "server.game_skip",
        }
    }
}
