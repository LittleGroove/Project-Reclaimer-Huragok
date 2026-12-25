//! The clearance check (L2: the ONI RCON package's D34 and P41, `design/README.md`'s D38): what the window's boot
//! checks as it opens (and, later, `huragok console`'s, L3), each line as it stands, the verdict, and when each comes.
//! One model for both: the window draws it as lamps under a sign board (as picked, A: Lights on), the console
//! will print it as lines (C's lines, as picked for the console); neither decides anything about it.
//!
//! The lines (P41): the Huragok service and the local connection to it, the database (its quick check, `huragok
//! selftest`'s cheap step, [`quick_check`]), each server (its process's phase and whether its console answers, as the
//! service already knows them), the Discord bot, and open warnings. Past [`TALLY_PAST`] servers one tally line counts
//! them as they answer, the worst [`WORST`] follow by name (FAULTED, then crashed, then a console not answering), then
//! how many more.
//!
//! It never holds anything back: each line shows a beat after the one before; a line still asking holds the verdict at
//! most [`WAIT`] past the last line, and never past the boot's [`LONGEST`]; then the verdict, in the Superintendent's
//! own words (the lore's notices, unchanged): WELCOME! ACCESS GRANTED!, DETOUR! PROCEED WITH CAUTION! or PLEASE
//! REMAIN CALM!, and PARDON OUR DUST! while it checks. With no service it still ends, in red.
//!
//! Every answer is kept with the moment it came, so a given moment always reads the same (the tests step a clock
//! through it). Behaviour from ONI RCON's spec, `design/oni-rcon/01` §1, §4 and §5 (lines revealed one at a time, the
//! tally past 12 servers, a verdict that never blocks), never its code; the words are Huragok's own and the lore's.

use std::collections::HashMap;
use std::path::Path;

use db::rusqlite::{self, OpenFlags};
use lore::{Colour, Face, Part};
use serde::{Deserialize, Serialize};

use crate::ipc::{Row, Status};

/// Past this many servers, one tally line instead of a line each.
pub const TALLY_PAST: usize = 12;
/// Past the tally, the worst this many by name.
pub const WORST: usize = 5;
/// The longest a line still asking holds the verdict, past the last line (P41).
pub const WAIT: f64 = 3.0;
/// The boot never runs longer than this, whatever it's waiting for (decided 2026-12-03: an alert waits for it).
pub const LONGEST: f64 = 11.0;
/// The lore's notice while it checks.
pub const CHECKING: &str = "dust";

// ---- the boot as the service keeps it -------------------------------------------------------------------------------

/// How the window's boot plays (`window.boot`, as picked: full by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Huragok's three parts, then the check.
    #[default]
    Full,
    /// The check alone.
    Quick,
    /// The window at once.
    Off,
}

impl Mode {
    /// The words `window.boot` takes.
    pub const WORDS: &'static [&'static str] = &["full", "quick", "off"];

    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Quick => "quick",
            Mode::Off => "off",
        }
    }

    /// The mode a word names.
    pub fn named(word: &str) -> Option<Mode> {
        match word.trim() {
            "full" => Some(Mode::Full),
            "quick" => Some(Mode::Quick),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }
}

/// The boot as the service keeps it: `window.boot`, and when the full boot first played (the `meta` table's
/// `boot_played`, D13: one database).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootView {
    /// `window.boot`: `full`, `quick` or `off`.
    pub mode: String,
    /// When the full boot first played here (seconds since 1970); none: never, so the next start plays it.
    #[serde(default)]
    pub played: Option<i64>,
}

impl BootView {
    /// The boot a start plays: the full one until it has played once, whatever the setting; then the setting's.
    pub fn plays(&self) -> Mode {
        if self.played.is_none() { Mode::Full } else { Mode::named(&self.mode).unwrap_or_default() }
    }
}

// ---- what the service says -----------------------------------------------------------------------------------------

/// The Discord bot, as the check reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bot {
    /// Switched on (`mode = "bot"`).
    pub on: bool,
    /// Where it stands, in its words: `off`, `waiting: …`, `signing in`, `online`.
    pub phase: String,
    /// Online in its Discord.
    pub online: bool,
    /// Its Discord's name.
    pub guild: String,
    /// A token is set (never what it is).
    pub token: bool,
    /// What Discord refused.
    pub refused: usize,
    /// What's wrong with its settings.
    pub problems: usize,
}

/// What the service says for the check (`Request::Clearance`), answered once its database's quick check is done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The service's version.
    pub version: String,
    /// How long it has run, seconds.
    pub up: u64,
    /// The database's schema.
    pub schema: String,
    /// Its quick check: `ok`, or what it found.
    pub database: String,
    /// How long the quick check took, ms.
    pub checked_ms: u64,
    /// The Discord bot.
    pub bot: Bot,
}

/// The database's quick check (`PRAGMA quick_check`, as `huragok selftest` runs it): `ok`, or the first thing it found,
/// or why it couldn't be asked. A connection of its own, so the service's isn't held while it reads.
pub fn quick_check(database: &Path) -> String {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let checked = rusqlite::Connection::open_with_flags(database, flags).and_then(|conn| {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
    });
    match checked {
        Ok(found) => found,
        Err(error) => format!("couldn't be checked ({error})"),
    }
}

// ---- the lines -----------------------------------------------------------------------------------------------------

/// How a line came out, in the VISR's meanings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// As it should be.
    Fine,
    /// On its way up: nothing wrong.
    Starting,
    /// A countdown or a planned restart: nothing wrong.
    Countdown,
    /// Stopped, not set up or not asked: nothing to say.
    Off,
    /// Something to look at.
    Look,
    /// Broken.
    Bad,
}

impl State {
    /// Something to look at, or broken.
    pub const fn trouble(self) -> bool {
        matches!(self, State::Look | State::Bad)
    }

    /// Its colour's meaning.
    pub const fn colour(self) -> Colour {
        match self {
            State::Fine => Colour::Green,
            State::Starting => Colour::Cyan,
            State::Countdown => Colour::Magenta,
            State::Off => Colour::Gray,
            State::Look => Colour::Yellow,
            State::Bad => Colour::Red,
        }
    }

    /// Its word in brackets, as the console's lines print it: `ok`, `--`, `look`, `FAIL`.
    pub const fn word(self) -> &'static str {
        match self {
            State::Fine | State::Starting | State::Countdown => "ok",
            State::Off => "--",
            State::Look => "look",
            State::Bad => "FAIL",
        }
    }
}

/// What a line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Still asking: what it's doing (`checking`).
    Asking(String),
    /// Answered: how, and in words.
    Is(State, String),
}

impl Said {
    /// How it came out (none while it's still asking).
    pub fn state(&self) -> Option<State> {
        match self {
            Said::Asking(_) => None,
            Said::Is(state, _) => Some(*state),
        }
    }

    /// Its words.
    pub fn text(&self) -> &str {
        match self {
            Said::Asking(text) | Said::Is(_, text) => text,
        }
    }
}

/// One line of the check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What it's about, the same however it reads: `service`, `server:3`, `servers`, `more`, `bot`.
    pub id: String,
    /// Whose it is.
    pub part: Part,
    /// What's checked: `Database`, `Big Team`.
    pub label: String,
    /// A server's number key (1-9: the window's own keys).
    pub key: Option<usize>,
    /// The service, its connection, the database: if one fails, nothing else can be known.
    pub core: bool,
    /// What it says.
    pub said: Said,
}

impl Line {
    fn new(id: &str, part: Part, label: &str, said: Said) -> Line {
        Line { id: id.into(), part, label: label.into(), key: None, core: false, said }
    }

    fn core(self) -> Line {
        Line { core: true, ..self }
    }

    /// Its label with its number key: `[1] Big Team`.
    pub fn named(&self) -> String {
        match self.key {
            Some(key) => format!("[{key}] {}", self.label),
            None => self.label.clone(),
        }
    }
}

/// How the window (or the console) stands with the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Service {
    /// Reaching it.
    Reaching,
    /// It wasn't running: it's being started.
    Starting,
    /// Watching it.
    Up,
    /// It went quiet or away, or couldn't be started: why.
    Lost(String),
}

/// What's known at a moment.
#[derive(Clone, Copy, Debug)]
pub struct Known<'a> {
    /// How it stands with the service.
    pub service: &'a Service,
    /// How long the first request took to be answered, ms.
    pub answered_in: Option<u64>,
    /// What `status` says (the feed's latest snapshot), while the service answers.
    pub status: Option<&'a Status>,
    /// What the service said for the check, or why it didn't.
    pub facts: Option<&'a Result<Facts, String>>,
    /// The window's (or the console's) own version.
    pub version: &'a str,
}

impl Known<'_> {
    fn up(&self) -> bool {
        *self.service == Service::Up
    }

    fn status(&self) -> Option<&Status> {
        self.status.filter(|_| self.up())
    }
}

/// How long, in a few words: `3d 4h`, `1h 2m`, `45s`.
fn span(seconds: u64) -> String {
    let (d, h, m, s) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// A server's status as a line says it: `RESTART IN 4m 10s` as `restart in 4m 10s`, `CRASHED - retry in 5s` as
/// `crashed: retry in 5s` (FAULTED stays in capitals, as the Servers page has it).
fn plain(status: &str) -> String {
    let words = status.split_whitespace().collect::<Vec<_>>().join(" ").replace(" - ", ": ");
    words.to_lowercase().replace("faulted", "FAULTED").replace("rcon", "RCON")
}

/// What's open to look at on a server: its own warnings and the catalogue's that are wrong and not dismissed (as its
/// row counts them).
pub fn to_look_at(row: &Row) -> usize {
    row.warnings.len() + row.raised.iter().filter(|w| !w.dismissed && w.wrong()).count()
}

/// What a server's line says, from its row; `late`: it's the verdict, and a console still being asked isn't answering.
pub fn server_said(row: &Row, late: bool) -> Said {
    let status = plain(&row.status);
    match row.phase.as_str() {
        "running" | "external" => {
            let running = if row.phase == "external" { "running, not started from here" } else { "running" };
            let console = row.console.as_str();
            if console == "connected" {
                Said::Is(State::Fine, format!("{running}, its console answers"))
            } else if let Some(why) = console.strip_prefix("not connected: ") {
                Said::Is(State::Look, format!("{running}, its console isn't answering: {why}"))
            } else if console == "not connected" {
                if late { Said::Is(State::Look, format!("{running}, its console isn't answering yet")) } else { Said::Asking("asking its console".into()) }
            } else if console == "refused" {
                Said::Is(State::Look, format!("{running}, its console refused Huragok's password"))
            } else if console.starts_with("none") {
                Said::Is(State::Fine, format!("{running}, read from its status.json (no console)"))
            } else {
                Said::Is(State::Look, format!("{running}, its console: {console}"))
            }
        }
        "launch" | "preparing" | "booting" => Said::Is(State::Starting, status),
        "countdown" | "stopping" | "restarting" => Said::Is(State::Countdown, status),
        "backoff" | "faulted" => Said::Is(State::Bad, status),
        _ if row.config_error => Said::Is(State::Bad, "can't start: a mistake in its settings".into()),
        _ if row.status == "WAITING" => Said::Is(State::Starting, "waiting to start".into()),
        "idle" => Said::Is(State::Off, "stopped".into()),
        _ => Said::Is(State::Off, status),
    }
}

/// How bad a server is, worst first: FAULTED or unable to start, then crashed, then something to look at.
fn worst(row: &Row, said: &Said) -> u8 {
    match (row.phase.as_str(), said.state()) {
        ("faulted", _) => 0,
        (_, Some(State::Bad)) if row.config_error => 0,
        (_, Some(State::Bad)) => 1,
        _ => 2,
    }
}

/// A server's line.
fn server_line(index: usize, row: &Row, said: Said) -> Line {
    Line { key: (index < 9).then_some(index + 1), ..Line::new(&format!("server:{}", row.id), Part::Superintendent, &row.name, said) }
}

/// The Discord bot's line, from what the service says of it.
fn bot_said(bot: &Bot, late: bool) -> Said {
    if !bot.on {
        return Said::Is(State::Off, if bot.token { "off".into() } else { "off: not set up".into() });
    }
    if bot.online {
        let place = if bot.guild.is_empty() { "its Discord".to_string() } else { bot.guild.clone() };
        let trouble = bot.refused + bot.problems;
        return match trouble {
            0 => Said::Is(State::Fine, format!("online in {place}")),
            1 => Said::Is(State::Look, format!("online in {place}, with 1 thing to put right (the Discord page)")),
            n => Said::Is(State::Look, format!("online in {place}, with {n} things to put right (the Discord page)")),
        };
    }
    match bot.phase.as_str() {
        "signing in" if late => Said::Is(State::Look, "still signing in".into()),
        "signing in" => Said::Asking("signing in".into()),
        "off" => Said::Is(State::Look, "off: its settings can't be used (the Discord page)".into()),
        phase => Said::Is(State::Look, phase.to_string()),
    }
}

/// The lines as they stand: what's known now. `late`: it's the verdict, so a line still asking says what not
/// answering in time means.
pub fn lines(known: &Known, late: bool) -> Vec<Line> {
    let up = known.up();
    let status = known.status();
    let facts = known.facts.filter(|_| up);
    let mut lines = Vec::new();
    // The service
    let service = match (known.service, status) {
        (Service::Up, Some(status)) => {
            let mut said = format!("running {}", status.version);
            if let Some(Ok(facts)) = facts {
                said.push_str(&format!(", up {}", span(facts.up)));
            }
            if !known.version.is_empty() && status.version != known.version {
                Said::Is(State::Look, format!("{said}: this window is {}", known.version))
            } else {
                Said::Is(State::Fine, said)
            }
        }
        (Service::Lost(why), _) => Said::Is(State::Bad, format!("not answering: {why}")),
        _ if late => Said::Is(State::Bad, "not answering yet: the window keeps trying".into()),
        (Service::Starting, _) => Said::Asking("starting it".into()),
        _ => Said::Asking("asking".into()),
    };
    lines.push(Line::new("service", Part::Huragok, "Huragok service", service).core());
    // The local connection to it
    let connection = match known.service {
        Service::Up => match known.answered_in {
            Some(ms) => Said::Is(State::Fine, format!("open, answered in {ms} ms")),
            None => Said::Is(State::Fine, "open".into()),
        },
        Service::Lost(_) => Said::Is(State::Bad, "closed".into()),
        _ if late => Said::Is(State::Bad, "closed".into()),
        _ => Said::Asking("opening".into()),
    };
    lines.push(Line::new("connection", Part::Huragok, "Local connection", connection).core());
    // The database
    let database = match facts {
        Some(Ok(facts)) if facts.database == "ok" => Said::Is(State::Fine, format!("sound: schema {}, quick check ok", facts.schema)),
        Some(Ok(facts)) => Said::Is(State::Bad, format!("its quick check found a problem: {}", facts.database)),
        Some(Err(why)) => Said::Is(State::Look, format!("not checked: {why}")),
        None if !up && late => Said::Is(State::Off, "not asked: the service keeps it".into()),
        None if !up => Said::Asking("waiting for the service".into()),
        None if late => Said::Is(State::Look, "still being checked".into()),
        None => Said::Asking("checking".into()),
    };
    lines.push(Line::new("database", Part::Huragok, "Database", database).core());
    // The servers
    match status {
        None => {
            let said = match (up, late) {
                (false, true) => Said::Is(State::Off, "not known until the service answers".into()),
                (false, false) => Said::Asking("waiting for the service".into()),
                (true, true) => Said::Is(State::Look, "not known yet".into()),
                (true, false) => Said::Asking("asking".into()),
            };
            lines.push(Line::new("servers", Part::Superintendent, "Servers", said));
        }
        Some(status) if status.rows.len() <= TALLY_PAST => {
            for (index, row) in status.rows.iter().enumerate() {
                lines.push(server_line(index, row, server_said(row, late)));
            }
        }
        Some(status) => lines.extend(tally(&status.rows, late)),
    }
    // The Discord bot
    let bot = match facts {
        Some(Ok(facts)) => bot_said(&facts.bot, late),
        Some(Err(_)) => Said::Is(State::Off, "not known: the service didn't say".into()),
        None if !up && late => Said::Is(State::Off, "not known".into()),
        None if !up => Said::Asking("waiting for the service".into()),
        None if late => Said::Is(State::Look, "not known yet".into()),
        None => Said::Asking("asking".into()),
    };
    lines.push(Line::new("bot", Part::Huragok, "Discord bot", bot));
    // Open warnings
    let warnings = match status {
        Some(status) => warnings_said(status),
        None if late => Said::Is(State::Off, "not known".into()),
        None => Said::Asking("waiting for the service".into()),
    };
    lines.push(Line::new("warnings", Part::Superintendent, "Open warnings", warnings));
    lines
}

/// Past [`TALLY_PAST`] servers: one line counting them as they answer, the worst [`WORST`] by name, then how many more.
fn tally(rows: &[Row], late: bool) -> Vec<Line> {
    let said: Vec<Said> = rows.iter().map(|row| server_said(row, late)).collect();
    let answered = said.iter().filter(|s| s.state().is_some()).count();
    let count = |wanted: fn(State) -> bool| said.iter().filter(|s| s.state().is_some_and(wanted)).count();
    let fine = count(|s| matches!(s, State::Fine | State::Starting | State::Countdown));
    let stopped = count(|s| s == State::Off);
    let trouble = count(State::trouble);
    let line = if answered < rows.len() {
        Said::Asking(format!("{answered} of {} answered", rows.len()))
    } else {
        let state = if trouble > 0 { State::Look } else { State::Fine };
        Said::Is(state, format!("{fine} fine, {stopped} stopped, {trouble} to look at"))
    };
    let mut lines = vec![Line::new("servers", Part::Superintendent, &format!("Servers 1-{}", rows.len()), line)];
    let mut bad: Vec<(u8, usize)> = said
        .iter()
        .enumerate()
        .filter(|(_, s)| s.state().is_some_and(State::trouble))
        .map(|(index, s)| (worst(&rows[index], s), index))
        .collect();
    bad.sort();
    for (_, index) in bad.iter().take(WORST) {
        lines.push(server_line(*index, &rows[*index], said[*index].clone()));
    }
    if bad.len() > WORST {
        let rest: Vec<&str> = bad[WORST..].iter().map(|(_, index)| rows[*index].name.as_str()).collect();
        let names = if rest.len() > 3 { format!("{}, and {} others", rest[..3].join(", "), rest.len() - 3) } else { rest.join(", ") };
        let more = format!("{} more", rest.len());
        lines.push(Line::new("more", Part::Superintendent, &more, Said::Is(State::Look, format!("{names}: on the Servers page"))));
    }
    lines
}

/// The open warnings' line: what's open on each server, and Huragok's own problems.
fn warnings_said(status: &Status) -> Said {
    let open: Vec<(&str, usize)> = status.rows.iter().map(|row| (row.name.as_str(), to_look_at(row))).filter(|(_, n)| *n > 0).collect();
    let mut parts = Vec::new();
    match open.as_slice() {
        [] => {}
        [(name, n)] => parts.push(format!("{n} on {name}")),
        many => parts.push(format!("{} on {} servers", many.iter().map(|(_, n)| n).sum::<usize>(), many.len())),
    }
    if !status.problems.is_empty() {
        parts.push(format!("{} of Huragok's own (the Huragok page)", status.problems.len()));
    }
    if parts.is_empty() { Said::Is(State::Fine, "none".into()) } else { Said::Is(State::Look, parts.join("; ")) }
}

// ---- the verdict ---------------------------------------------------------------------------------------------------

/// How the check ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to look at: WELCOME! ACCESS GRANTED!
    Clear,
    /// Something to look at, or still being asked: DETOUR! PROCEED WITH CAUTION!
    LookHere,
    /// The service, its connection or the database failed: PLEASE REMAIN CALM!
    NotAnswering,
}

impl Outcome {
    /// The lore's notice it's said with.
    pub const fn notice(self) -> &'static str {
        match self {
            Outcome::Clear => "welcome",
            Outcome::LookHere => "detour",
            Outcome::NotAnswering => "calm",
        }
    }

    /// The face it's said with.
    pub const fn face(self) -> Face {
        match self {
            Outcome::Clear => Face::Happy,
            Outcome::LookHere => Face::Confused,
            Outcome::NotAnswering => Face::Off,
        }
    }

    /// Its colour's meaning.
    pub const fn colour(self) -> Colour {
        match self {
            Outcome::Clear => Colour::Green,
            Outcome::LookHere => Colour::Yellow,
            Outcome::NotAnswering => Colour::Red,
        }
    }
}

/// The check's end: when it came, how, the plain words, and the lines as they stood then.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// When it came (seconds into the boot).
    pub at: f64,
    /// How it ends.
    pub outcome: Outcome,
    /// What it means, in plain words.
    pub words: String,
    /// The lines as they stood.
    pub lines: Vec<Line>,
}

/// The page a line's trouble is put right on.
fn page_of(line: &Line) -> &'static str {
    match line.id.as_str() {
        "service" | "connection" | "database" => "Huragok",
        "bot" => "Discord",
        _ => "Servers",
    }
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// How the lines end, and in plain words. Red if the service, its connection or the database failed (nothing else can
/// be known); yellow if anything is to look at or still asking; else green.
pub fn judge(lines: &[Line], status: Option<&Status>) -> (Outcome, String) {
    if let Some(line) = lines.iter().find(|line| line.core && line.said.state() == Some(State::Bad)) {
        let words = if line.id == "database" {
            "The database failed its quick check: the self-test on the Huragok page says more. The window opens anyway."
        } else {
            "The service isn't answering. The window opens anyway and keeps trying; the Huragok page says why."
        };
        return (Outcome::NotAnswering, words.into());
    }
    let tallied = lines.iter().any(|line| line.id == "servers" && line.label.starts_with("Servers 1-"));
    let trouble: Vec<&Line> = lines.iter().filter(|line| line.said.state().is_none_or(State::trouble)).collect();
    if trouble.is_empty() {
        let servers = match status.map(|s| s.rows.len()) {
            Some(0) | None => "no servers yet".to_string(),
            Some(n) => many(n, "server", "servers"),
        };
        let bot = lines.iter().any(|line| line.id == "bot" && line.said.state() == Some(State::Fine));
        let words = if bot { format!("All clear: {servers}, the database and the bot.") } else { format!("All clear: {servers} and the database.") };
        return (Outcome::Clear, format!("{words} The window opens."));
    }
    // Past 12 servers, the servers to look at are the tally's count; its named lines are among them
    let servers_trouble = if tallied {
        status.map_or(0, |s| s.rows.iter().filter(|row| server_said(row, true).state().is_some_and(State::trouble)).count())
    } else {
        trouble.iter().filter(|line| line.id.starts_with("server:")).count()
    };
    let others: Vec<&&Line> = trouble.iter().filter(|line| !line.id.starts_with("server:") && !matches!(line.id.as_str(), "servers" | "more")).collect();
    if tallied && others.is_empty() {
        let words = format!("{} to look at: the Servers page lists them, the worst first. The window opens now.", many(servers_trouble, "server", "servers"));
        return (Outcome::LookHere, words);
    }
    let things = servers_trouble + others.len() + usize::from(!tallied && trouble.iter().any(|line| line.id == "servers"));
    let mut pages: Vec<&str> = Vec::new();
    for line in &trouble {
        let page = page_of(line);
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    let on = match pages.as_slice() {
        [one] => format!("on the {one} page"),
        [rest @ .., last] => format!("on the {} and {last} pages", rest.join(", ")),
        [] => String::new(),
    };
    (Outcome::LookHere, format!("{} to look at, {on}. The window opens now.", many(things, "thing", "things")))
}

// ---- when each comes -----------------------------------------------------------------------------------------------

/// How long each step takes, in seconds: one look's (the window's are in `gui::theme`, the console's below).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// The opening, before the scenes or the check (the board warming up; the banner printed).
    pub intro: f64,
    /// Each of Huragok's three parts' scenes (the full boot only).
    pub scene: f64,
    /// A line after the one before.
    pub every: f64,
    /// Every line out and answered, then this long before the verdict.
    pub beat: f64,
    /// The verdict shows this long…
    pub hold: f64,
    /// …then the boot fades into the window over this.
    pub fade: f64,
}

impl Timing {
    /// When the check begins: after the opening, and the scenes in the full boot.
    pub fn check(&self, mode: Mode) -> f64 {
        match mode {
            Mode::Full => self.intro + 3.0 * self.scene,
            Mode::Quick | Mode::Off => self.intro,
        }
    }

    /// The three scenes' starts and the end of the last (the full boot only).
    pub fn scenes(&self, mode: Mode) -> Option<[f64; 4]> {
        let s = self.intro;
        (mode == Mode::Full).then_some([s, s + self.scene, s + 2.0 * self.scene, s + 3.0 * self.scene])
    }
}

/// C's timings (as picked for `huragok console`, L3): its full boot. The window's are A's, in `gui::theme`.
pub const CONSOLE_FULL: Timing = Timing { intro: 0.6, scene: 1.0, every: 0.10, beat: 0.10, hold: 0.9, fade: 0.25 };
/// C's quick boot.
pub const CONSOLE_QUICK: Timing = Timing { intro: 0.1, scene: 0.0, every: 0.10, beat: 0.10, hold: 0.8, fade: 0.25 };

/// One boot's check: its lines as they come, each answer's moment, and the verdict once it's given.
#[derive(Clone, Debug)]
pub struct Check {
    mode: Mode,
    timing: Timing,
    lines: Vec<Line>,
    /// When each line first had its answer (seconds into the boot).
    settled: HashMap<String, f64>,
    verdict: Option<Verdict>,
    servers: Option<usize>,
}

impl Check {
    /// A check for a boot of `mode` (full or quick), at `timing`.
    pub fn new(mode: Mode, timing: Timing) -> Check {
        Check { mode, timing, lines: Vec::new(), settled: HashMap::new(), verdict: None, servers: None }
    }

    /// Full or quick.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Its timings.
    pub fn timing(&self) -> &Timing {
        &self.timing
    }

    /// When the check begins (seconds into the boot).
    pub fn starts(&self) -> f64 {
        self.timing.check(self.mode)
    }

    /// The latest the verdict comes: the boot never runs past [`LONGEST`].
    pub fn latest(&self) -> f64 {
        (LONGEST - self.timing.hold - self.timing.fade).max(self.starts())
    }

    /// How long after the one before each line shows: the timing's, or less when there are so many lines that the
    /// boot would otherwise run past its longest.
    pub fn every(&self) -> f64 {
        let n = self.lines().len().max(1) as f64;
        let room = (self.latest() - self.timing.beat - self.starts()) / n;
        self.timing.every.min(room.max(0.02))
    }

    /// When line `index` shows.
    pub fn shown(&self, index: usize) -> f64 {
        self.starts() + index as f64 * self.every()
    }

    /// The lines: as they stand, or as they stood at the verdict.
    pub fn lines(&self) -> &[Line] {
        self.verdict.as_ref().map_or(&self.lines, |verdict| &verdict.lines)
    }

    /// The verdict, once it's given.
    pub fn verdict(&self) -> Option<&Verdict> {
        self.verdict.as_ref()
    }

    /// When the verdict comes: once given, when it came; before, as things stand (every line out and answered and a
    /// beat; a line still asking holds it at most [`WAIT`] past the last line; never past [`Check::latest`]).
    pub fn due(&self) -> f64 {
        if let Some(verdict) = &self.verdict {
            return verdict.at;
        }
        let out = self.starts() + self.lines.len() as f64 * self.every();
        let answered = self.lines.iter().all(|line| line.said.state().is_some());
        let due = if answered {
            let last = self.lines.iter().filter_map(|line| self.settled.get(&line.id)).fold(0.0, |a: f64, b| a.max(*b));
            (out + self.timing.beat).max((last + 0.1).min(out + WAIT))
        } else {
            out + WAIT
        };
        due.min(self.latest())
    }

    /// When the boot starts fading into the window: the verdict's hold after it.
    pub fn fades(&self) -> f64 {
        self.due() + self.timing.hold
    }

    /// When the window is all there.
    pub fn ends(&self) -> f64 {
        self.fades() + self.timing.fade
    }

    /// What's known at `t` (seconds into the boot): the lines as they stand, each answer's moment kept; the verdict
    /// given once it's due.
    pub fn observe(&mut self, t: f64, known: &Known) {
        if self.verdict.is_some() {
            return;
        }
        if let Some(status) = known.status() {
            self.servers = Some(status.rows.len());
        }
        self.lines = lines(known, false);
        for line in &self.lines {
            if line.said.state().is_some() {
                self.settled.entry(line.id.clone()).or_insert(t);
            } else {
                self.settled.remove(&line.id);
            }
        }
        let due = self.due();
        if t >= due {
            let lines = lines(known, true);
            let (outcome, words) = judge(&lines, known.status());
            self.verdict = Some(Verdict { at: due, outcome, words, lines });
        }
    }

    /// What's being checked, in a sentence.
    pub fn checking(&self) -> String {
        let servers = match self.servers {
            Some(0) | None => "the servers".to_string(),
            Some(n) => many(n, "server", "servers"),
        };
        format!("Checking the service, its connection, the database, {servers}, the bot and open warnings.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::Warned;

    fn row(id: i64, name: &str, phase: &str, console: &str) -> Row {
        let status = match phase {
            "running" => "RUNNING  up 1h 2m",
            "backoff" => "CRASHED - retry in 5s",
            "faulted" => "FAULTED - start it to retry",
            "countdown" => "RESTART IN 4m 10s",
            "booting" => "STARTING  12s",
            _ => "stopped",
        };
        Row { id, name: name.into(), phase: phase.into(), status: status.into(), console: console.into(), ..Row::default() }
    }

    fn status_of(rows: Vec<Row>) -> Status {
        Status { version: "0.8.0".into(), rows, ..Status::default() }
    }

    fn facts_of(database: &str, online: bool) -> Result<Facts, String> {
        let bot = Bot { on: true, phase: if online { "online".into() } else { "signing in".into() }, online, guild: "Nightshift".into(), token: true, ..Bot::default() };
        Ok(Facts { version: "0.8.0".into(), up: 3 * 86400 + 3600, schema: "7".into(), database: database.into(), checked_ms: 12, bot })
    }

    fn known<'a>(service: &'a Service, status: Option<&'a Status>, facts: Option<&'a Result<Facts, String>>) -> Known<'a> {
        Known { service, answered_in: Some(3), status, facts, version: "0.8.0" }
    }

    fn says(lines: &[Line], id: &str) -> (Option<State>, String) {
        let line = lines.iter().find(|line| line.id == id).unwrap_or_else(|| panic!("no line {id}: {lines:?}"));
        (line.said.state(), line.said.text().to_string())
    }

    const QUICK: Timing = Timing { intro: 0.25, scene: 0.0, every: 0.15, beat: 0.15, hold: 0.9, fade: 0.3 };
    const FULL: Timing = Timing { intro: 2.4, scene: 1.5, every: 0.18, beat: 0.18, hold: 1.2, fade: 0.4 };

    #[test]
    fn the_first_start_plays_the_full_boot_whatever_the_setting_then_the_setting_holds() {
        assert_eq!(BootView { mode: "off".into(), played: None }.plays(), Mode::Full);
        assert_eq!(BootView { mode: "quick".into(), played: Some(1) }.plays(), Mode::Quick);
        assert_eq!(BootView { mode: "off".into(), played: Some(1) }.plays(), Mode::Off);
        assert_eq!(BootView { mode: "sideways".into(), played: Some(1) }.plays(), Mode::Full, "the default");
        assert_eq!(Mode::WORDS.iter().map(|w| Mode::named(w).unwrap().word()).collect::<Vec<_>>(), Mode::WORDS);
    }

    #[test]
    fn all_clear_reads_each_line_as_the_service_knows_it_and_says_welcome() {
        let mut rows = vec![row(1, "Big Team", "running", "connected"), row(2, "Forge", "countdown", "connected"), row(3, "Firefight", "booting", "not connected")];
        rows.push(row(4, "Idle", "idle", "none"));
        let status = status_of(rows);
        let facts = facts_of("ok", true);
        let up = Service::Up;
        let lines = lines(&known(&up, Some(&status), Some(&facts)), false);
        assert_eq!(says(&lines, "service"), (Some(State::Fine), "running 0.8.0, up 3d 1h".into()));
        assert_eq!(says(&lines, "connection"), (Some(State::Fine), "open, answered in 3 ms".into()));
        assert_eq!(says(&lines, "database"), (Some(State::Fine), "sound: schema 7, quick check ok".into()));
        assert_eq!(says(&lines, "server:1"), (Some(State::Fine), "running, its console answers".into()));
        assert_eq!(says(&lines, "server:2"), (Some(State::Countdown), "restart in 4m 10s".into()));
        assert_eq!(says(&lines, "server:3"), (Some(State::Starting), "starting 12s".into()));
        assert_eq!(says(&lines, "server:4"), (Some(State::Off), "stopped".into()));
        assert_eq!(says(&lines, "bot"), (Some(State::Fine), "online in Nightshift".into()));
        assert_eq!(says(&lines, "warnings"), (Some(State::Fine), "none".into()));
        assert_eq!(lines.iter().find(|l| l.id == "server:1").unwrap().named(), "[1] Big Team");
        let (outcome, words) = judge(&lines, Some(&status));
        assert_eq!((outcome, outcome.notice(), outcome.face()), (Outcome::Clear, "welcome", Face::Happy));
        assert_eq!(words, "All clear: 4 servers, the database and the bot. The window opens.");
        assert_eq!(lore::notice_text(outcome.notice()), Some("WELCOME! ACCESS GRANTED!"));
        assert_eq!(lore::notice_text(CHECKING), Some("PARDON OUR DUST!"));
    }

    #[test]
    fn trouble_is_named_where_its_put_right_and_a_console_still_asked_waits_then_isnt_answering() {
        let mut snipers = row(2, "Snipers", "running", "connected");
        snipers.raised = vec![Warned { id: "a".into(), kind: "seen".into(), ..Warned::default() }, Warned { id: "b".into(), kind: "check".into(), ..Warned::default() }];
        let rows = vec![row(1, "Firefight", "backoff", "none"), snipers, row(3, "Swat", "running", "not connected")];
        let status = status_of(rows);
        let facts = facts_of("ok", false);
        let up = Service::Up;
        let now = lines(&known(&up, Some(&status), Some(&facts)), false);
        assert_eq!(says(&now, "server:1"), (Some(State::Bad), "crashed: retry in 5s".into()));
        assert_eq!(says(&now, "server:3"), (None, "asking its console".into()));
        assert_eq!(says(&now, "bot"), (None, "signing in".into()));
        assert_eq!(says(&now, "warnings"), (Some(State::Look), "2 on Snipers".into()));
        let late = lines(&known(&up, Some(&status), Some(&facts)), true);
        assert_eq!(says(&late, "server:3"), (Some(State::Look), "running, its console isn't answering yet".into()));
        assert_eq!(says(&late, "bot"), (Some(State::Look), "still signing in".into()));
        let (outcome, words) = judge(&late, Some(&status));
        assert_eq!(outcome, Outcome::LookHere);
        assert_eq!(words, "4 things to look at, on the Servers and Discord pages. The window opens now.");
    }

    #[test]
    fn past_twelve_servers_one_tally_line_then_the_worst_five_worst_first_then_how_many_more() {
        let mut rows: Vec<Row> = (1..=24).map(|i| row(i, &format!("Server {i}"), "running", "connected")).collect();
        rows[3] = row(4, "Quiet One", "running", "not connected: nothing answers on its port");
        rows[5] = row(6, "Crashed One", "backoff", "none");
        rows[8] = row(9, "Quiet Two", "running", "not connected: nothing answers on its port");
        rows[10] = row(11, "Faulted One", "faulted", "none");
        rows[14] = row(15, "Stopped", "idle", "none");
        rows[17] = row(18, "Quiet Three", "running", "not connected: nothing answers on its port");
        rows[20] = row(21, "Quiet Four", "running", "not connected: nothing answers on its port");
        rows[22] = row(23, "Asking", "running", "not connected");
        let status = status_of(rows);
        let facts = facts_of("ok", true);
        let up = Service::Up;
        let now = lines(&known(&up, Some(&status), Some(&facts)), false);
        assert_eq!(says(&now, "servers"), (None, "23 of 24 answered".into()));
        assert_eq!(now.iter().find(|l| l.id == "servers").unwrap().label, "Servers 1-24");
        let late = lines(&known(&up, Some(&status), Some(&facts)), true);
        assert_eq!(says(&late, "servers"), (Some(State::Look), "16 fine, 1 stopped, 7 to look at".into()));
        let named: Vec<&str> = late.iter().filter(|l| l.id.starts_with("server:")).map(|l| l.label.as_str()).collect();
        assert_eq!(named, ["Faulted One", "Crashed One", "Quiet One", "Quiet Two", "Quiet Three"], "FAULTED, crashed, then by place");
        assert_eq!(late.iter().find(|l| l.label == "Quiet Two").unwrap().key, Some(9));
        assert_eq!(says(&late, "more"), (Some(State::Look), "Quiet Four, Asking: on the Servers page".into()));
        assert_eq!(late.iter().find(|l| l.id == "more").unwrap().label, "2 more");
        let (outcome, words) = judge(&late, Some(&status));
        assert_eq!(outcome, Outcome::LookHere);
        assert_eq!(words, "7 servers to look at: the Servers page lists them, the worst first. The window opens now.");
    }

    #[test]
    fn with_no_service_every_line_waits_then_the_verdict_is_red_and_the_window_opens_anyway() {
        let starting = Service::Starting;
        let now = lines(&known(&starting, None, None), false);
        assert_eq!(now.iter().map(|l| l.said.text()).collect::<Vec<_>>(), ["starting it", "opening", "waiting for the service", "waiting for the service", "waiting for the service", "waiting for the service"]);
        let late = lines(&known(&starting, None, None), true);
        assert_eq!(says(&late, "service"), (Some(State::Bad), "not answering yet: the window keeps trying".into()));
        assert_eq!(says(&late, "database"), (Some(State::Off), "not asked: the service keeps it".into()));
        let (outcome, words) = judge(&late, None);
        assert_eq!((outcome, outcome.face(), lore::notice_text(outcome.notice())), (Outcome::NotAnswering, Face::Off, Some("PLEASE REMAIN CALM!")));
        assert!(words.starts_with("The service isn't answering. The window opens anyway"), "{words}");
        // A database that fails its quick check is red too
        let status = status_of(vec![row(1, "Big Team", "running", "connected")]);
        let broken = facts_of("*** in database main ***\nPage 12: btreeInitPage() returns error code 11", true);
        let up = Service::Up;
        let lines = lines(&known(&up, Some(&status), Some(&broken)), true);
        assert_eq!(says(&lines, "database").0, Some(State::Bad));
        assert!(judge(&lines, Some(&status)).1.starts_with("The database failed its quick check"));
    }

    #[test]
    fn the_verdict_comes_a_beat_after_the_last_line_or_waits_at_most_three_seconds_for_one_still_asking() {
        let status = status_of(vec![row(1, "Big Team", "running", "connected"), row(2, "Swat", "running", "not connected")]);
        let facts = facts_of("ok", true);
        let up = Service::Up;
        let mut check = Check::new(Mode::Quick, QUICK);
        let known_now = known(&up, Some(&status), Some(&facts));
        check.observe(0.0, &known_now);
        // 7 lines from 0.25 s, one each 0.15 s: out at 1.30 s; Swat's console still asked holds it to 4.30 s
        assert_eq!(check.lines().len(), 7);
        assert!((check.shown(6) - 1.15).abs() < 1e-9);
        assert!((check.due() - 4.3).abs() < 1e-9, "{}", check.due());
        check.observe(2.0, &known_now);
        assert!(check.verdict().is_none());
        // Swat's console answers at 2.5 s: the verdict a tenth after it
        let mut answered = status.clone();
        answered.rows[1].console = "connected".into();
        let known_then = known(&up, Some(&answered), Some(&facts));
        check.observe(2.5, &known_then);
        assert!((check.due() - 2.6).abs() < 1e-9, "{}", check.due());
        check.observe(2.65, &known_then);
        let verdict = check.verdict().unwrap();
        assert!((verdict.at - 2.6).abs() < 1e-9 && verdict.outcome == Outcome::Clear, "{verdict:?}");
        assert!((check.ends() - (2.6 + 0.9 + 0.3)).abs() < 1e-9);
        // Everything known at once: a beat after the last line
        let mut quick = Check::new(Mode::Quick, QUICK);
        quick.observe(0.0, &known_then);
        assert!((quick.due() - (0.25 + 7.0 * 0.15 + 0.15)).abs() < 1e-9, "{}", quick.due());
    }

    #[test]
    fn the_boot_never_runs_past_eleven_seconds_however_many_lines_or_whatever_is_still_asking() {
        let rows: Vec<Row> = (1..=12).map(|i| row(i, &format!("Server {i}"), "running", "not connected")).collect();
        let status = status_of(rows);
        let up = Service::Up;
        let mut check = Check::new(Mode::Full, FULL);
        check.observe(0.0, &known(&up, Some(&status), None));
        assert_eq!(check.lines().len(), 17);
        assert!(check.every() < FULL.every, "the lines come faster to fit: {}", check.every());
        assert!(check.ends() <= LONGEST + 1e-9, "{}", check.ends());
        check.observe(check.due(), &known(&up, Some(&status), None));
        let verdict = check.verdict().expect("given at its latest");
        assert!((verdict.at - (LONGEST - FULL.hold - FULL.fade)).abs() < 1e-9);
        assert_eq!(verdict.outcome, Outcome::LookHere);
        // The full boot with five servers, all known: the prototype's 10.48 s
        let rows: Vec<Row> = (1..=5).map(|i| row(i, &format!("Server {i}"), "running", "connected")).collect();
        let status = status_of(rows);
        let facts = facts_of("ok", true);
        let mut full = Check::new(Mode::Full, FULL);
        full.observe(0.5, &known(&up, Some(&status), Some(&facts)));
        assert!((full.ends() - 10.48).abs() < 1e-6, "{}", full.ends());
        // C's for the console: the same check, its own pace
        assert!((CONSOLE_FULL.check(Mode::Full) - 3.6).abs() < 1e-9 && CONSOLE_QUICK.scenes(Mode::Quick).is_none());
    }
}
