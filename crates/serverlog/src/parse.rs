//! The line parsers: one line in, at most one event out. Pure: no files, no state. The order a server.log line is
//! looked at is in [`parse_log_line`]'s docs; the tables below follow it (`TAGGED`, `echo`, `GAME_LINES`, `PATTERNS`,
//! `MOD_LINES`). The Rust `regex` crate has no look-around, and no pattern here needs any.

use std::borrow::Cow;
use std::str::FromStr;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::event::{
    Clock, ConsoleEvent, CountdownStep, CrashKind, Fault, GameSkip, LogEvent, Lockout, ModKind, ModProblem, Parsed,
    SkipKind,
};
use surfaces::Version;

type Build<E> = fn(&Captures<'_>) -> Option<E>;

/// A kind of line: its pattern, and how its parts become the event.
struct Shape<E> {
    regex: Regex,
    build: Build<E>,
    /// One of 0.9's lines that start with a name or other words someone chose: read only from an untagged line, and
    /// never on a server known to run 0.10 or later (it says these its own way).
    only_09: bool,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the patterns are written here, and the tests compile every one")
}

fn shape<E>(pattern: &str, build: Build<E>) -> Shape<E> {
    Shape { regex: re(pattern), build, only_09: false }
}

fn old<E>(pattern: &str, build: Build<E>) -> Shape<E> {
    Shape { regex: re(pattern), build, only_09: true }
}

// ---- what the parts of a match become --------------------------------------------------------------------------

/// A part that's always there when its pattern matched.
fn text(c: &Captures<'_>, name: &str) -> String {
    c.name(name).map_or_else(String::new, |m| m.as_str().to_string())
}

/// A part that may be missing.
fn opt(c: &Captures<'_>, name: &str) -> Option<String> {
    c.name(name).map(|m| m.as_str().to_string())
}

/// A number that's always there. `None` when it isn't one we can hold: then the line isn't one we know.
fn num<T: FromStr>(c: &Captures<'_>, name: &str) -> Option<T> {
    c.name(name)?.as_str().parse().ok()
}

/// A number that may be missing: `Some(None)` when it is, `None` when it's there but isn't one we can hold.
fn opt_num<T: FromStr>(c: &Captures<'_>, name: &str) -> Option<Option<T>> {
    match c.name(name) {
        None => Some(None),
        Some(m) => m.as_str().parse().ok().map(Some),
    }
}

// ---- the tables -----------------------------------------------------------------------------------------------

/// 0.10's `[server] `, `[rcon] `… at the start of a line.
static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"^\[(?P<tag>[a-z][a-z0-9_-]*)\] "));

/// Tags whose lines carry what players typed: never one of the server's own lines, whatever it says.
const SAYS: [&str; 4] = ["chat", "all", "team", "cmd"];

/// 0.10's own lines, by their tag, looked at for their tag alone.
static TAGGED: LazyLock<Vec<(&'static str, Shape<LogEvent>)>> = LazyLock::new(|| {
    vec![
        // A console command echoed ("[rcon] 127.0.0.1:59795: immune list"), then a tool signing in.
        ("rcon", shape(r"^(?P<address>\S+?)(?: as (?P<by>.+?))?: (?P<command>.+)$", |c| {
            Some(LogEvent::RconCommand { address: text(c, "address"), by: opt(c, "by"), command: text(c, "command") })
        })),
        ("rcon", shape(r"^(?P<address>\S+) signed in \((?P<how>[^)]*)\)", signin)),
        // A player getting in: their machine connecting (its handle), the server letting them in under a number and
        // their network key (no name yet), the name once they've proved who they are, and their leaving.
        ("online", shape(r"^connected to (?P<handle>0x[0-9a-fA-F]+) at (?P<address>\S+?)\.?$", |c| {
            Some(LogEvent::MachineConnected { handle: text(c, "handle"), address: text(c, "address") })
        })),
        // A look from outside, on the connection just made from that address: a game checking the server's mods
        // before it joins (its own connection comes next, from another port), or a bot. Nobody trying to get in.
        ("server", shape(r"^a visit \((?P<what>[^)]*)\) from (?P<address>\S+?)(?:: \S+)?\.?$", |c| {
            Some(LogEvent::Visit { what: text(c, "what"), address: text(c, "address") })
        })),
        ("server", shape(r"^player #(?P<number>\d+) joined: (?P<id>[0-9a-fA-F]{64}) from (?P<address>\S+?)[.,]?(?: .*)?$", |c| {
            Some(LogEvent::Admitted { number: num(c, "number")?, id: text(c, "id").to_lowercase(), address: text(c, "address") })
        })),
        ("looks", shape(r"^(?P<handle>0x[0-9a-fA-F]+)'s player (?P<name>.+) proved their identity\.?$", |c| {
            Some(LogEvent::Identified { handle: text(c, "handle"), name: text(c, "name") })
        })),
        ("server", shape(r"^player #(?P<number>\d+) \((?P<name>.*?)\) left(?:: (?P<reason>.+?))?\.?$", |c| {
            Some(LogEvent::Left { number: num(c, "number")?, name: text(c, "name"), reason: opt(c, "reason"), id: None })
        })),
        ("online", shape(r"^taking joins\.?$", |_| Some(LogEvent::Online { address: None }))),
        // Its game opening a map file (0.10.0 on; the whole path from 0.10.12): "[maps] construct opens D:\…\maps\
        // foundation.map". Not "<map>: opens once the engine's own shared files are open", which says when.
        ("maps", shape(r"^(?P<map>[^\s:]+) opens (?P<path>\S.*?)\s*$", |c| {
            Some(LogEvent::MapOpened { map: text(c, "map"), path: text(c, "path") })
        })),
        // The ballot names its games after the playlist: "Race Tests (Race on Road Course, Death Race on Grand Prix)",
        // and from 0.10.8 how long the vote lasts after them: "…, Slayer on Valhalla), 20 s".
        ("server", shape(r"^playlist lobby voting opened: (?P<playlist>.+?)(?: \((?P<choices>.+)\))?(?:, (?P<seconds>\d+) s)?$", |c| {
            Some(LogEvent::BallotOpened { playlist: text(c, "playlist"), choices: opt(c, "choices"), seconds: opt_num(c, "seconds")? })
        })),
        ("server", shape(r"^(?P<players>\d+) player\(s\) in the lobby: (?P<game>.+) starts in (?P<seconds>\d+) s\.?$", |c| {
            Some(LogEvent::LobbyCountdown { players: num(c, "players")?, game: text(c, "game"), seconds: num(c, "seconds")? })
        })),
        ("server", shape(r"^(?P<text>every player left: ending the game)\.?$", |c| Some(LogEvent::EarlyEnd { text: text(c, "text") }))),
        ("stats", shape(r"^reporting to (?P<url>\S+?) as (?P<key>\S+?)\.?$", |c| {
            Some(LogEvent::StatsReporting { url: text(c, "url"), key: text(c, "key") })
        })),
        // 0.10.12 says its services as it starts, and this build's own (the one an empty stats_server reports to), even
        // with the stats off or sent elsewhere: "[host] services: stats <url>, friends and parties <url> (this build's
        // defaults: stats <url>, friends and parties <url>)"
        ("host", shape(r"^services: stats (?P<url>[^\s,]+),.*\(this build's defaults: stats (?P<default>[^\s,)]+)", |c| {
            Some(LogEvent::StatsServices { url: text(c, "url"), default: text(c, "default") })
        })),
        // A game crashing: its own words of the fault, before it ends (0.10.8 on a live server, 21
        // November 2026; 0.10.12 provoked, 4 December 2026). "exception 0xc0000005 at 0x10 (info 0x8 0x10)", or the
        // same "while the system looked for the last one's handler (2 in a row)"; then where it was.
        ("runtime", shape(
            r"^exception (?P<code>0x[0-9a-fA-F]+) at (?P<at>0x[0-9a-fA-F]+)(?: \(info (?P<info>[0-9a-fA-Fx ]*)\))?(?P<again> while the system looked for the last one's handler \(\d+ in a row\))?\.?$",
            |c| {
                let info = text(c, "info").split_whitespace().map(str::to_owned).collect();
                Some(LogEvent::Fault(Fault::Exception { code: text(c, "code"), at: text(c, "at"), info, again: c.name("again").is_some() }))
            },
        )),
        ("runtime", shape(
            r"^the fault at 0x[0-9a-fA-F]+ is in translated code: (?P<offset>\+0x[0-9a-fA-F]+) in the translation of image (?P<image>0x[0-9a-fA-F]+)\b",
            |c| Some(LogEvent::Fault(Fault::InGameCode { offset: text(c, "offset"), image: text(c, "image") })),
        )),
        ("runtime", shape(r"^guest registers: none, this thread never ran guest code\.?$", |_| Some(LogEvent::Fault(Fault::OutsideGameCode)))),
    ]
});

fn signin(c: &Captures<'_>) -> Option<LogEvent> {
    let how = text(c, "how");
    Some(LogEvent::RconSignin { address: text(c, "address"), host_slot: how.contains("server's machine"), how })
}

/// A game the server couldn't play (0.10.6-0.10.9), as the program's own text has it (the 0.10.8 and 0.10.9 files
/// read as bytes, 22 November 2026: the same in both). The supervisor's lines, on its console, name the server in
/// quotes and end "See <its log>.": (what, pattern after `[server] "<name>": `).
const GAME_SKIPS: [(SkipKind, &str); 5] = [
    (
        SkipKind::Retry,
        r"the map of its game (?P<game>.+?) failed to load \((?P<reason>.*)\), (?P<times>\d+) of (?P<of>\d+) times in a row: starting it again in (?P<wait>\d+) s\.",
    ),
    (
        SkipKind::Skipped,
        r"the map of its game (?P<game>.+?) failed to load (?P<times>\d+) times in a row \((?P<reason>.*)\): starting the next game; it is skipped for (?P<skip>.+?)\.",
    ),
    (
        SkipKind::Unplayable,
        r"its game (?P<game>.+?) cannot be played \((?P<reason>.*)\): starting the next game; it is skipped from now on\.",
    ),
    (SkipKind::NonePlayable, r"no game of its playlist can be played \(the last: (?P<game>.*)\): stopped\."),
    (
        SkipKind::Outside,
        r"a game that is not in the playlist, (?P<game>.+?), could not be played \((?P<reason>.*)\): no game is skipped for it; starting the playlist's next game\.",
    ),
];

const SEE: &str = r"(?: See .*)?$";

/// The game's own lines in server.log, after `[server] ` (the same program text), and the supervisor's should one
/// reach it.
static GAME_LINES: LazyLock<Vec<(SkipKind, Regex)>> = LazyLock::new(|| {
    let mut lines = vec![
        (SkipKind::SkipEnded, re(r"^(?P<game>.+?) is skipped no more: its skip for failed loads ran out\.?$")),
        // 0.10.9: "a game change failed: Slayer on X could not be loaded (Halo 3's error 11: TheFailBoat): the server
        // starts again" (the beta.2 tests, 25 November 2026): the words before the game aren't its name.
        (
            SkipKind::LoadFailed,
            re(r"^(?:a game change failed: )?(?P<game>.+?) could not be loaded \((?P<reason>.*)\): the server starts again\.?$"),
        ),
        (
            SkipKind::NoResults,
            re(r"^(?P<game>.+?) ended with no results (?P<times>\d+) times in a row with players in it: the playlist goes on without it\.?$"),
        ),
    ];
    lines.extend(GAME_SKIPS.iter().map(|(what, pattern)| (*what, re(&format!(r#"^"(?P<server>[^"]+)": {pattern}{SEE}"#)))));
    lines
});

/// The console's lines about a game it couldn't play.
static CONSOLE_SKIPS: LazyLock<Vec<(SkipKind, Regex)>> = LazyLock::new(|| {
    GAME_SKIPS.iter().map(|(what, pattern)| (*what, re(&format!(r#"^\[server\] "(?P<server>[^"]+)": {pattern}{SEE}"#)))).collect()
});

fn game_skip(what: SkipKind, c: &Captures<'_>) -> Option<GameSkip> {
    Some(GameSkip {
        what,
        game: text(c, "game"),
        server: opt(c, "server"),
        reason: opt(c, "reason"),
        times: opt_num(c, "times")?,
        of: opt_num(c, "of")?,
        wait: opt_num(c, "wait")?,
        skip: opt(c, "skip"),
    })
}

/// A console command echoed into server.log by 0.9 ("RCON 127.0.0.1:60106: say …", or "… as Alice: …").
static ECHO_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| re(r"^RCON (?P<address>\S+?)(?: as (?P<by>.+?))?: (?P<command>.+)$"));

/// Lines that carry someone's own words with nothing to report: a refused join with the ban's reason (0.9's
/// "Refused …" and "Public admission rejected: …", 0.10's "[server] refused …"), a kick, ban or mute with its reason.
static ECHO_NOTHING: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        re(r"^(?:Refused |Public admission rejected: )"),
        re(r"^.+? (?:kicked|banned|muted|unmuted|unbanned|pardoned) .*?\(player ID "),
    ]
});

/// 0.9's words: matched at the start of the line, after its clock (and, from 0.10, its tag, with the first letter
/// made a capital).
static PATTERNS: LazyLock<Vec<Shape<LogEvent>>> = LazyLock::new(|| {
    vec![
        shape(
            r"^Server falling behind: under (?P<fps>\d+) frames a second for (?P<behind>\d+) of the last (?P<window>\d+) seconds(?: \((?P<average>[\d.]+)[^)]*?)?.*?longest frame (?P<longest_ms>\d+) ms.*?with (?P<players>\d+) players",
            |c| {
                Some(LogEvent::FallingBehind {
                    fps: num(c, "fps")?,
                    behind: num(c, "behind")?,
                    window: num(c, "window")?,
                    average: opt_num(c, "average")?,
                    longest_ms: num(c, "longest_ms")?,
                    players: num(c, "players")?,
                })
            },
        ),
        shape(
            r"^Network upload over the last (?P<minutes>\d+) minutes: (?P<rate>[\d.]+) (?P<unit>[KMG]?B)/s to (?P<players>\d+) players",
            |c| {
                Some(LogEvent::Upload {
                    minutes: num(c, "minutes")?,
                    rate: num(c, "rate")?,
                    unit: text(c, "unit"),
                    players: num(c, "players")?,
                })
            },
        ),
        // Most or all players dropped at once; details is the engine's own JSON snapshot.
        shape(
            r"^Host roster lost (?P<lost>\d+) of (?P<of>\d+) players? in one update \((?P<present>\d+) now present\)(?:: (?P<details>.+))?$",
            |c| {
                Some(LogEvent::RosterLost {
                    lost: num(c, "lost")?,
                    of: num(c, "of")?,
                    present: num(c, "present")?,
                    details: opt(c, "details"),
                })
            },
        ),
        shape(r"^RCON: (?P<address>\S+) signed in \((?P<how>[^)]*)\)", signin),
        shape(r"^RCON: (?P<address>\S+) was turned away: (?P<reason>.+?)\.?$", |c| {
            Some(LogEvent::RconRefused { address: text(c, "address"), reason: text(c, "reason") })
        }),
        // "RCON: 127.0.0.1:60106 gave a wrong password." and, at the fifth, "… gave a wrong password 5 times; refusing
        // 127.0.0.1 for 10 minutes." (0.9.18).
        shape(
            r"^RCON: (?P<address>\S+) gave a wrong password(?: (?P<times>\d+) times; refusing (?P<refused>\S+) for (?P<minutes>\d+) minutes?)?\.?$",
            |c| {
                let lockout = match c.name("times") {
                    None => None,
                    Some(_) => Some(Lockout { times: num(c, "times")?, refused: text(c, "refused"), minutes: num(c, "minutes")? }),
                };
                Some(LogEvent::RconWrongPassword { address: text(c, "address"), lockout })
            },
        ),
        shape(r"^Reload result: (?P<text>.+)$", |c| Some(LogEvent::Reload { text: text(c, "text") })),
        shape(r"^Online: players join at (?P<address>\S+?)\.?$", |c| Some(LogEvent::Online { address: opt(c, "address") })),
        // A player getting in: connected (past the admission check), then, once the map has loaded, joined.
        old(r"^(?P<name>.+?) connected from \S+ \(player ID (?P<id>[0-9a-fA-F]+)", |c| {
            Some(LogEvent::Connected { name: text(c, "name"), id: text(c, "id").to_lowercase() })
        }),
        old(r"^Community roster: (?P<name>.+) joined the server$", |c| Some(LogEvent::Joined { name: text(c, "name") })),
        // On a Halo 3: ODST server (0.9.19) a player getting into the game says so in ODST's own words.
        old(r"^ODST: player (?P<name>.+?) joined the game in progress\b", |c| Some(LogEvent::Joined { name: text(c, "name") })),
        // A playlist's ballot: opened (the playlist's name, as the lobby shows it), the game players picked ("BR Fiesta
        // CTF on HugeGrass Rebalance · Custom"), and how many of that game's own rules and options were applied.
        shape(r"^Playlist lobby voting opened: (?P<playlist>.+?)$", |c| {
            Some(LogEvent::BallotOpened { playlist: text(c, "playlist"), choices: None, seconds: None })
        }),
        shape(r"^Playlist selected: (?P<picked>.+?)(?: · (?P<kind>[^·]+?))?$", |c| {
            Some(LogEvent::BallotPicked { picked: text(c, "picked"), kind: opt(c, "kind") })
        }),
        shape(r"^Applied (?P<count>\d+) native game option overrides for (?P<mode>\S+)\.?$", |c| {
            Some(LogEvent::GameOverrides { count: num(c, "count")?, mode: text(c, "mode") })
        }),
        // A player's vote the server turned down as they called it: "Bravo could not call a vote: Alice can't be
        // vote-kicked on this server." (or another vote is under way, their last one failed…).
        old(r"^(?P<caller>.+?) could not call a vote: (?P<reason>.+?)$", |c| {
            Some(LogEvent::VoteRefused { caller: text(c, "caller"), reason: text(c, "reason") })
        }),
        // Finished games and the stats service: where the server reports, each report, each player's rank as the
        // service gives it back, and what went wrong. A game's own flow: the countdown, the engine's match report, a
        // game or round ended early, a team change, a slot's time.
        shape(r"^Stats reporting to (?P<url>\S+?); server key (?P<key>\S+)", |c| {
            Some(LogEvent::StatsReporting { url: text(c, "url"), key: text(c, "key") })
        }),
        shape(
            r"^(?P<text>Stats (?:report(?:ing)? (?:skipped|abandoned|attempt|not sent)|service refused|recorded; receipt unreadable).*?)\.?$",
            |c| Some(LogEvent::StatsProblem { text: text(c, "text") }),
        ),
        shape(r"^Stats report: (?P<text>.+?)\.?$", |c| Some(LogEvent::StatsReport { text: text(c, "text") })),
        shape(
            r"^Stats recorded: (?P<name>.+) is (?P<rank>.+?) grade (?P<grade>\d+) \((?P<exp>\d+) EXP, skill (?P<skill>\d+)\)",
            |c| {
                Some(LogEvent::StatsRecorded {
                    name: text(c, "name"),
                    rank: text(c, "rank"),
                    grade: num(c, "grade")?,
                    exp: num(c, "exp")?,
                    skill: num(c, "skill")?,
                })
            },
        ),
        shape(r"^Host shell received a native match report(?P<text>.*?)\.?$", |c| {
            Some(LogEvent::MatchReport { text: text(c, "text") })
        }),
        shape(
            r"^Game countdown (?P<what>started|finished|cancelled)(?:: (?P<seconds>\d+) seconds? \((?P<kind>[^)]*)\))?",
            |c| {
                let step = match c.name("what")?.as_str() {
                    "started" => CountdownStep::Started,
                    "finished" => CountdownStep::Finished,
                    _ => CountdownStep::Cancelled,
                };
                Some(LogEvent::Countdown { step, seconds: opt_num(c, "seconds")?, kind: opt(c, "kind") })
            },
        ),
        shape(r"^Early end: (?P<text>.+?)\.?$", |c| Some(LogEvent::EarlyEnd { text: text(c, "text") })),
        shape(r"^Team change made: (?P<text>.+?)$", |c| Some(LogEvent::TeamChange { text: text(c, "text") })),
        shape(r"^Shell player-time notification: slot=(?P<slot>\d+), seconds=(?P<seconds>[\d.]+)", |c| {
            Some(LogEvent::PlayerTime { slot: num(c, "slot")?, seconds: num(c, "seconds")? })
        }),
    ]
});

/// What the program says about mods and content it couldn't use. (A "Refused custom cache data of …" line can't be
/// told from a refused player's: it's an echo, never read.)
static MOD_LINES: LazyLock<Vec<Shape<ModKind>>> = LazyLock::new(|| {
    vec![
        shape(r"^Skipped content file (?P<path>.+?): (?P<reason>.+?)\.?$", |c| {
            Some(ModKind::Content { path: text(c, "path"), reason: text(c, "reason") })
        }),
        shape(r"^Customization mod (?P<mod>.+?) left out: (?P<reason>.+?)\.?$", |c| {
            Some(ModKind::Characters { name: opt(c, "mod"), reason: opt(c, "reason") })
        }),
        shape(r"^No customization mod is named (?P<mod>.+?): its characters are left out\.?$", |c| {
            Some(ModKind::Characters { name: opt(c, "mod"), reason: None })
        }),
        shape(r"^Customization: could not dress a player's character: (?P<reason>.+?)\.?$", |c| {
            Some(ModKind::Characters { name: None, reason: opt(c, "reason") })
        }),
        shape(r"^Mod package (?P<mod>.+?) left out: (?P<reason>.+?)\.?$", |c| {
            Some(ModKind::Package { name: text(c, "mod"), reason: text(c, "reason") })
        }),
        // 0.9's line names the server first ("Alpha: this server's games use mods it does not share (Canyon). …"), so
        // anything may come before the words: only an untagged line, never a known 0.10's (it has no such line).
        old(r"^.*\bthis server's games use mods it does not share \((?P<mod>.+?)\)", |c| {
            Some(ModKind::NotShared { name: text(c, "mod") })
        }),
        shape(r"^This server's game has more Forge objects, characters and mods than a join can carry", |_| {
            Some(ModKind::TooBig)
        }),
        shape(r"^(?:Characters not offered|Forge objects not offered as packs): (?P<reason>.+?)\.?$", |c| {
            Some(ModKind::Packs { reason: text(c, "reason") })
        }),
        shape(
            r"^(?:Too many custom maps; (?P<count>\d+) left out|Halo 3 could not list the map|Too many custom maps for one session)",
            |c| Some(ModKind::MapSlots { count: opt_num(c, "count")? }),
        ),
        shape(
            r"^(?:Custom map (?P<mod>.+?) shares its engine index with another custom map; left out|Maps whose scenario declares no map ID are unavailable: (?P<maps>.+?))\.?$",
            |c| Some(ModKind::MapId { name: opt(c, "mod"), maps: opt(c, "maps") }),
        ),
        // (Not "Forge library unavailable: the engine refused it (error 6).": test servers have said it at most starts
        // since 0.1.0, with nothing seen to go wrong; noise until shown otherwise.)
        shape(
            r"^(?:Left out of the Forge library: (?P<maps>.+?)|Left out the Forge objects of (?:the (?:mod|campaign) map )?(?P<map>.+?)(?:: (?P<reason>.+?))?)\.?$",
            |c| Some(ModKind::Forge { maps: opt(c, "maps"), map: opt(c, "map"), reason: opt(c, "reason") }),
        ),
    ]
});

/// The program's own supervisor, on its console: 0.9's words, then 0.10's (a tag first, the server named in quotes:
/// strings of the 0.10.1 program; 0.10.0's alike). Matched after the line's clock, when it has one.
static CONSOLE_PATTERNS: LazyLock<Vec<Shape<ConsoleEvent>>> = LazyLock::new(|| {
    vec![
        shape(r"^\[(?P<server>[^\]]+)\] started \(process (?P<pid>\d+)\); players join at (?P<address>\S+?)\.?$", |c| {
            Some(ConsoleEvent::Started { server: text(c, "server"), pid: num(c, "pid")?, address: opt(c, "address"), port: None, game: None })
        }),
        shape(r"^\[(?P<server>[^\]]+)\] stopped: (?P<reason>.+?); restarting in (?P<wait>.+?)\. See", crashed),
        shape(r"^Configuration reloaded\.", |_| Some(ConsoleEvent::Reloaded)),
        shape(r"^All servers stopped\.", |_| Some(ConsoleEvent::AllStopped)),
        shape(r"^Update installed; restarting all servers\.", |_| Some(ConsoleEvent::Updating { version: None })),
        // Its own updater (auto_update): on or not at the start, downloading, failing (it tries again in an hour).
        shape(r"^(?P<text>Automatic updates (?:enabled|requested, but the update feed is disabled).*?)\.?$", |c| {
            Some(ConsoleEvent::SelfUpdate { text: text(c, "text") })
        }),
        shape(r"^Downloading Project Reclaimer v?(?P<version>\d[\w.+-]*?)\.*$", |c| {
            Some(ConsoleEvent::UpdateDownloading { version: text(c, "version") })
        }),
        shape(r"^(?:Automatic update failed; retrying in an hour|The update check failed): (?P<reason>.+?)\.?$", |c| {
            Some(ConsoleEvent::UpdateFailed { reason: text(c, "reason"), version: None })
        }),
        // Workshop items being fetched or checked: "Workshop 2984061723: acquiring from Steam" / "ready (…)" /
        // "installed" / an Error line, and a mod map the server can't use.
        shape(r"^(?:Error: )?Workshop (?P<item>\d+): (?P<text>.+?)\.?$", workshop),
        shape(r"^(?:\[[a-z]+\] )?Skipped map package (?P<path>.+?): (?P<reason>.+?)\.?$", |c| {
            Some(ConsoleEvent::MapSkipped { path: text(c, "path"), reason: text(c, "reason") })
        }),
        // 0.10's supervisor.
        shape(r#"^\[server\] "(?P<server>[^"]+)" on port (?P<port>\d+): (?P<game>.+?) \(pid (?P<pid>\d+)\)$"#, |c| {
            Some(ConsoleEvent::Started {
                server: text(c, "server"),
                pid: num(c, "pid")?,
                address: None,
                port: Some(num(c, "port")?),
                game: opt(c, "game"),
            })
        }),
        // Its reason may hold brackets of its own: "stopped after 757 s (it crashed (exception 0xc0000005 at 0x10 (info
        // 0x8 0x10)); if this keeps happening, send its log with a bug report): starting again in 1 s." (0.10.8 on a
        // live server, 0.10.12 on a test server: a real crash read as nothing until 4 December 2026)
        shape(
            r#"^\[server\] "(?P<server>[^"]+)" stopped after (?P<uptime>.+?) \((?P<reason>.+)\): starting again in (?P<wait>.+?)\. See"#,
            crashed,
        ),
        shape(r#"^\[server\] "(?P<server>[^"]+)" (?P<reason>stopped answering|ran out of memory again)\b"#, crashed),
        shape(
            r#"^\[server\] "(?P<server>[^"]+)":? (?P<reason>the engine ended|stopped: .+?); starting it again with the next game"#,
            crashed,
        ),
        shape(r"^\[reload\] Configuration reloaded(?:: nothing changed)?\.", |_| Some(ConsoleEvent::Reloaded)),
        shape(r"^\[server\] every server is stopped", |_| Some(ConsoleEvent::AllStopped)),
        shape(r"^\[update\] Project Reclaimer v?(?P<version>\d[\w.+-]*) is in place: stopping every server", |c| {
            Some(ConsoleEvent::Updating { version: opt(c, "version") })
        }),
        shape(
            r"^\[update\] (?P<text>(?:automatic updates: checking|auto_update is on, but this build has no release feed).*?)\.?$",
            |c| Some(ConsoleEvent::SelfUpdate { text: text(c, "text") }),
        ),
        shape(r"^\[update\] downloading Project Reclaimer v?(?P<version>\d[\w.+-]*?)\.*$", |c| {
            Some(ConsoleEvent::UpdateDownloading { version: text(c, "version") })
        }),
        shape(
            r"^\[update\] (?:the automatic update failed, trying again in an hour|v?(?P<version>\d[\w.+-]*) was not put in place, the servers keep running): (?P<reason>.+?)\.?$",
            |c| Some(ConsoleEvent::UpdateFailed { reason: text(c, "reason"), version: opt(c, "version") }),
        ),
        shape(r"^\[workshop\] (?P<item>\d+): (?P<text>.+?)\.?$", workshop),
    ]
});

fn crashed(c: &Captures<'_>) -> Option<ConsoleEvent> {
    let reason = text(c, "reason");
    Some(ConsoleEvent::Crashed {
        server: text(c, "server"),
        kind: crash_kind(&reason),
        reason,
        uptime: opt(c, "uptime"),
        wait: opt(c, "wait"),
    })
}

fn workshop(c: &Captures<'_>) -> Option<ConsoleEvent> {
    Some(ConsoleEvent::Workshop { item: num(c, "item")?, text: text(c, "text") })
}

/// The kind of a crash, from the program's words, the first that fits.
const CRASH_KINDS: [(CrashKind, &str); 9] = [
    (CrashKind::Exception, "it crashed (exception"), // 0.10.8 on: its server.log's [runtime] lines say more
    (CrashKind::Hang, "stopped responding"),
    (CrashKind::Hang, "stopped answering"), // 0.10
    (CrashKind::Memory, "out of memory"),   // 0.10
    (CrashKind::EngineExit, "the engine ended"), // 0.10
    (CrashKind::Menus, "return to MCC's menus"),
    (CrashKind::Error, "could not recover"),
    (CrashKind::Panic, "panic"),
    (CrashKind::EngineExit, "Engine probe worker failed"),
];

/// The kind of a crash the program's supervisor reports, from its words.
pub fn crash_kind(reason: &str) -> CrashKind {
    CRASH_KINDS.iter().find(|(_, words)| reason.contains(words)).map_or(CrashKind::Other, |(kind, _)| *kind)
}

// ---- the parsers ----------------------------------------------------------------------------------------------

/// The `HH:MM:SS ` a line starts with (0.9), and the rest.
fn split_clock(line: &str) -> (Option<Clock>, &str) {
    let b = line.as_bytes();
    let digits = |i: usize| b[i].is_ascii_digit() && b[i + 1].is_ascii_digit();
    if b.len() >= 9 && digits(0) && b[2] == b':' && digits(3) && b[5] == b':' && digits(6) && b[8] == b' ' {
        let two = |i: usize| (b[i] - b'0') * 10 + (b[i + 1] - b'0');
        (Some(Clock { hour: two(0), minute: two(3), second: two(6) }), &line[9..])
    } else {
        (None, line)
    }
}

fn first_capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What a line carrying someone's own words says, if it is one: `Some(None)` for one with nothing to report.
fn echo(line: &str) -> Option<Option<LogEvent>> {
    if let Some(c) = ECHO_COMMAND.captures(line) {
        return Some(Some(LogEvent::RconCommand { address: text(&c, "address"), by: opt(&c, "by"), command: text(&c, "command") }));
    }
    ECHO_NOTHING.iter().any(|r| r.is_match(line)).then_some(None)
}

/// A server.log line -> what it says, or `None` if it isn't one Huragok knows (or carries someone's own words with
/// nothing to report). `version` is the server's Project Reclaimer when known: it only ever narrows what's read
/// (0.10 and later have none of 0.9's name-first lines), so `None` reads everything.
///
/// The order a line is looked at, and why:
///
/// 1. **Its clock** (0.9's `HH:MM:SS `) comes off, then **its tag** (0.10's `[server] `, `[rcon] `…).
/// 2. **A line of what players typed is never the server's own**, whatever it says: 0.10's `[chat]` and `[cmd]` (a
///    player's command, `[cmd] Bravo (<key>): /vote endgame`, which starts with their name), and the `[all]` and
///    `[team]` chat the simulated servers write.
/// 3. **0.10's own lines, by their tag**: each starts with fixed words, so what someone typed can't pass for another
///    tag's line. A console command echoed (`[rcon] 127.0.0.1:59795: immune list`) is one of them.
/// 4. **Lines carrying someone's own words**: a console command echoed (0.9's `RCON 127.0.0.1:60106: say …`), a
///    refused join with the ban's reason, a kick or ban with its reason. Matched before any of the server's own lines
///    below, so a `say Host roster lost 99 of 99 …` can't restart a server.
/// 5. **A game the server couldn't play** (`[server]` lines, 0.10.6 and later), whose game names come first.
/// 6. **0.9's words**, which 0.10 writes with a small first letter after its tag (`[server] playlist selected: …`).
///    The ones that start with a name or other words someone chose (`Bravo connected from …`) are read only from an
///    untagged line, and never on a server known to run 0.10 or later, which has none of them.
/// 7. **Mods and content it couldn't use**, with the same care for the one that names the server first.
pub fn parse_log_line(line: &str, version: Option<Version>) -> Option<Parsed<LogEvent>> {
    let (clock, rest) = split_clock(line);
    let found = |event: LogEvent| Some(Parsed { clock, event });
    let (tag, body) = match TAG.captures(rest) {
        Some(c) => (c.name("tag").map(|t| t.as_str()), &rest[c.get(0).map_or(0, |m| m.end())..]),
        None => (None, rest),
    };
    if let Some(tag) = tag {
        if SAYS.contains(&tag) {
            return None;
        }
        for (of, shape) in TAGGED.iter() {
            if *of == tag
                && let Some(event) = shape.regex.captures(body).and_then(|c| (shape.build)(&c))
            {
                return found(event);
            }
        }
    }
    // 0.9's words, which 0.10 writes with a small first letter after its tag ("[server] playlist selected: …")
    let text: Cow<'_, str> = if tag.is_some() { Cow::Owned(first_capital(body)) } else { Cow::Borrowed(body) };
    if let Some(echoed) = echo(&text) {
        return echoed.and_then(found);
    }
    if tag == Some("server") {
        for (what, regex) in GAME_LINES.iter() {
            if let Some(skip) = regex.captures(body).and_then(|c| game_skip(*what, &c)) {
                return found(LogEvent::GameSkip(skip));
            }
        }
    }
    // A line that may start with someone's words: only untagged, and never a known 0.10's
    let old_words = tag.is_none() && !version.is_some_and(Version::tags_its_lines);
    for shape in PATTERNS.iter().filter(|s| old_words || !s.only_09) {
        if let Some(event) = shape.regex.captures(&text).and_then(|c| (shape.build)(&c)) {
            return found(event);
        }
    }
    for shape in MOD_LINES.iter().filter(|s| old_words || !s.only_09) {
        if let Some(kind) = shape.regex.captures(&text).and_then(|c| (shape.build)(&c)) {
            return found(LogEvent::ModProblem(ModProblem { kind, text: body.trim().to_string() }));
        }
    }
    None
}

/// A line of the program's console (`dedicated run`'s own supervisor) -> what it says, or `None`. Its 0.9 and 0.10
/// shapes can't be taken for each other, so it needs no version. The servers' own lines it shows (0.10: `[Alpha]
/// [server] …`) are server.log's, read there.
pub fn parse_console_line(line: &str) -> Option<Parsed<ConsoleEvent>> {
    let (clock, rest) = split_clock(line.trim());
    for (what, regex) in CONSOLE_SKIPS.iter() {
        if let Some(skip) = regex.captures(rest).and_then(|c| game_skip(*what, &c)) {
            return Some(Parsed { clock, event: ConsoleEvent::GameSkip(skip) });
        }
    }
    CONSOLE_PATTERNS
        .iter()
        .find_map(|shape| shape.regex.captures(rest).and_then(|c| (shape.build)(&c)))
        .map(|event| Parsed { clock, event })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        LazyLock::force(&TAG);
        LazyLock::force(&TAGGED);
        LazyLock::force(&GAME_LINES);
        LazyLock::force(&CONSOLE_SKIPS);
        LazyLock::force(&ECHO_COMMAND);
        LazyLock::force(&ECHO_NOTHING);
        LazyLock::force(&PATTERNS);
        LazyLock::force(&MOD_LINES);
        LazyLock::force(&CONSOLE_PATTERNS);
    }

    #[test]
    fn a_clock_is_only_one_of_two_digit_parts() {
        assert_eq!(split_clock("21:04:10 x"), (Some(Clock { hour: 21, minute: 4, second: 10 }), "x"));
        assert_eq!(split_clock("21:04:10x").0, None);
        assert_eq!(split_clock("1:04:10 x").0, None);
        assert_eq!(split_clock("21:04:1").0, None);
        assert_eq!(split_clock("").0, None);
        assert_eq!(split_clock("٢١:04:10 x").0, None); // digits of another script are no clock
    }
}
