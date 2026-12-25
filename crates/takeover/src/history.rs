//! Python's history in a takeover (E3's PROPOSED 4; decided 4 December 2026: as recommended, planned for
//! both cases of `[eventlog]`). Everything about players and games comes over in the export already; what doesn't is
//! the Python Huragok's own activity log and its optional raw event log. Nothing here writes into the Python folder:
//! its files are only read (its final release, 0.7.2, needs no change for this).
//!
//! - **The activity log** (`logs/huragok.log`, or its `log_file`, and the files it rotated it into) comes into this
//!   Huragok's history (`events`), each line **marked as the Python version's** (`kind` [`KIND`]; its text the module
//!   that spoke, then what it said, as the file had them), so trends span the switch. Only what this Huragok's history
//!   keeps comes (X5: `db::retention`'s everyday lines for 30 days, warnings and errors for a year); the rest stays in
//!   the files. Secrets and players' addresses are taken out as `huragok report` takes them out (X4,
//!   `service::scrub`): this Huragok keeps a player's addresses only in `player_ips`, which the export filled. A line
//!   naming a server (`[Alpha] …`) is that server's, when this Huragok knows it by that name.
//! - **The raw event log** (`[eventlog]`, `logs/events/events-<day>.jsonl`, every event the servers sent, players'
//!   IPs among them), on or off: said, never brought (PROPOSED). See [`event_log_said`].

use std::collections::HashMap;
use std::path::Path;

use db::rusqlite::{Connection, OptionalExtension, params};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::python::EventLog;

/// The `kind` of a line brought from the Python Huragok's activity log: the mark that it's the Python version's.
pub const KIND: &str = "python";
/// The longest a line's text is kept, in characters (a long traceback's end is cut: X5).
pub const MOST: usize = 4000;
/// `meta`'s record of what was brought (written with the lines, in one transaction): a run again after a kill sees it
/// and adds nothing twice.
pub const META: &str = "python_history";

/// One record of the activity log: a line with its time and level, and any lines after it that carry it on (a
/// traceback).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// When, seconds since 1970.
    pub time: i64,
    /// `debug`, `info`, `warning` or `error`.
    pub level: &'static str,
    /// The module that spoke, without the package prefix (`servers.fleet`), or empty.
    pub module: String,
    /// What it said, and the lines that carried it on.
    pub said: String,
}

/// What was brought, as `meta` keeps it ([`META`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brought {
    /// Lines brought into the history.
    pub lines: usize,
    /// Lines older than the history keeps, left in the files.
    pub older: usize,
    /// The first line brought (seconds since 1970).
    pub first: Option<i64>,
    /// The last.
    pub last: Option<i64>,
    /// The files read, oldest first (their names).
    pub files: Vec<String>,
    /// The Python Huragok's version.
    pub version: String,
    /// When it was brought.
    pub at: i64,
}

/// A level as Python's `logging` writes it, in the history's words; `None` for a word that isn't one.
fn level(word: &str) -> Option<&'static str> {
    match word {
        "DEBUG" => Some("debug"),
        "INFO" => Some("info"),
        "WARNING" | "WARN" => Some("warning"),
        "ERROR" | "CRITICAL" | "FATAL" => Some("error"),
        _ => None,
    }
}

/// A record's first line as the Python version's log writes it (`%(asctime)s %(levelname)-7s %(short)s: %(message)s`,
/// its `commandline/logsetup.py`): `2026-12-03 14:22:05,123 WARNING servers.fleet: [Alpha] …`, the time this
/// computer's own (`zone`). `None` for a line that carries one on.
fn head(line: &str, zone: &TimeZone) -> Option<(i64, &'static str, String, String)> {
    let stamp = line.get(..19)?;
    let civil = DateTime::strptime("%Y-%m-%d %H:%M:%S", stamp).ok()?;
    let mut rest = &line[19..];
    if let Some(after) = rest.strip_prefix(',') {
        rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let rest = rest.strip_prefix(' ')?;
    let (word, said) = rest.split_once(' ').unwrap_or((rest, ""));
    let level = level(word)?;
    let said = said.trim_start();
    // An hour a clock change makes twice, or skips, taken as most systems take it (jiff's "compatible")
    let time = zone.to_timestamp(civil).ok()?.as_second();
    let (module, said) = match said.split_once(": ") {
        Some((module, after)) if !module.is_empty() && !module.contains(char::is_whitespace) => (module.to_string(), after.to_string()),
        _ => (String::new(), said.to_string()),
    };
    Some((time, level, module, said))
}

/// A file's records, in order: each first line with the lines that carry it on (a traceback); lines before the first
/// record (a traceback cut by a rotation) are left out.
pub fn parse(text: &str, zone: &TimeZone) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for line in text.lines() {
        match head(line, zone) {
            Some((time, level, module, said)) => out.push(Line { time, level, module, said }),
            None => {
                if let Some(last) = out.last_mut()
                    && last.said.chars().count() < MOST
                {
                    last.said.push('\n');
                    last.said.push_str(line);
                }
            }
        }
    }
    for line in &mut out {
        if line.said.chars().count() > MOST {
            line.said = format!("{}…", line.said.chars().take(MOST).collect::<String>());
        }
    }
    out
}

/// Which part spoke a line, by its module, as the Python version tells it (`lore.py`'s `SPEAKERS` and `OLD_LOGGERS`):
/// `servers/` and the console links are the Superintendent's, `players/` Vergil's, everything else Huragok's.
pub fn part_of(module: &str) -> &'static str {
    const VERGIL: &str = "VRGL";
    const SUPERINTENDENT: &str = "SUPT";
    let name = module.strip_prefix("huragok.").unwrap_or(module);
    // The module names before the engine was laid out by part (0.4.4 and earlier), matched whole
    if ["chat", "moderation", "permissions", "relay", "storage"].contains(&name) {
        return VERGIL;
    }
    if ["manager", "lifecycle", "state", "runner", "mailbox", "winproc", "events", "files", "core", "supervisor"].contains(&name) {
        return SUPERINTENDENT;
    }
    const SPEAKERS: [(&str, &str); 16] = [
        ("part.automod", VERGIL),
        ("part.commands", VERGIL),
        ("part.messages", VERGIL),
        ("part.watchdog", SUPERINTENDENT),
        ("part.eventlog", SUPERINTENDENT),
        ("part.tempdiscord", SUPERINTENDENT),
        ("part.stats", SUPERINTENDENT),
        ("players", VERGIL),
        ("vergil", VERGIL),
        ("servers", SUPERINTENDENT),
        ("superintendent", SUPERINTENDENT),
        ("rcon", SUPERINTENDENT),
        ("core.runner", SUPERINTENDENT),
        ("core.mailbox", SUPERINTENDENT),
        ("core.events", SUPERINTENDENT),
        ("core.winproc", SUPERINTENDENT),
    ];
    for (prefix, part) in SPEAKERS {
        if name == prefix || name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.')) {
            return part;
        }
    }
    "HRGK"
}

/// Whether the history keeps a line of this level and time as of `now` (`db::retention`'s two rules for `events`).
pub fn kept(level: &str, time: i64, now: i64) -> bool {
    let back = if matches!(level, "debug" | "info") { db::retention::EVENTS_EVERYDAY } else { db::retention::EVENTS_PROBLEMS };
    time >= now - back
}

/// What `meta` says was brought already, if anything.
pub fn brought(conn: &Connection) -> Option<Brought> {
    let text: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = ?1", [META], |row| row.get(0)).optional().ok().flatten();
    text.and_then(|text| serde_json::from_str(&text).ok())
}

/// Brings `lines` (oldest first, from `files`) into `conn`'s history, in one transaction with [`META`]: those the
/// history keeps as of `now`, each marked [`KIND`], its part from its module, its server from a leading `[name]` this
/// Huragok knows, its text with `secrets` and players' addresses taken out.
pub fn bring(conn: &Connection, lines: &[Line], secrets: &[String], files: &[&Path], version: &str, now: i64) -> Result<Brought, String> {
    let servers: HashMap<String, i64> = conn
        .prepare("SELECT name, id FROM servers")
        .and_then(|mut statement| statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect())
        .map_err(|error| error.to_string())?;
    let mut brought = Brought {
        files: files.iter().filter_map(|file| file.file_name()).map(|name| name.to_string_lossy().into_owned()).collect(),
        version: version.to_string(),
        at: now,
        ..Brought::default()
    };
    let tx = conn.unchecked_transaction().map_err(|error| error.to_string())?;
    {
        let mut insert = tx
            .prepare("INSERT INTO events (time, part, level, server, kind, text, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)")
            .map_err(|error| error.to_string())?;
        for line in lines {
            if !kept(line.level, line.time, now) {
                brought.older += 1;
                continue;
            }
            let server = line.said.strip_prefix('[').and_then(|rest| rest.split_once(']')).and_then(|(name, _)| servers.get(name).copied());
            let text = if line.module.is_empty() { line.said.clone() } else { format!("{}: {}", line.module, line.said) };
            let text = service::scrub::scrub(&text, secrets);
            insert
                .execute(params![line.time, part_of(&line.module), line.level, server, KIND, text])
                .map_err(|error| error.to_string())?;
            brought.lines += 1;
            brought.first = Some(brought.first.map_or(line.time, |first| first.min(line.time)));
            brought.last = Some(brought.last.map_or(line.time, |last| last.max(line.time)));
        }
    }
    let record = serde_json::to_string(&brought).map_err(|error| error.to_string())?;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![META, record],
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(brought)
}

/// A size in words: `812 KB`, `14.2 MB`.
fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// What the takeover says of the Python Huragok's raw event log, in both cases of `[eventlog]` (the host can't check
/// the live setting in time): what's there, and that it stays where it is, never brought into this Huragok's history.
/// **PROPOSED:** it isn't brought, even with a yes. Everything in it this Huragok keeps came in the export (players
/// and their addresses, chat, games and their kill feeds, moderation); 02's E3 dropped the event log part; its IPs
/// would sit in lines this Huragok keeps none in; and the history's 30 days for everyday lines would drop most of it
/// within days. The alternative: with a yes, its last 30 days as the Superintendent's debug lines, addresses taken out.
pub fn event_log_said(log: Option<&EventLog>, python: &Path) -> String {
    let Some(log) = log else { return "It kept no raw event log (its settings.toml gives [eventlog] no folder)".into() };
    let switch = if log.on { "on" } else { "off" };
    if log.files == 0 {
        return match log.on {
            true => format!("Its raw event log is on ([eventlog]) but holds nothing in {}", log.folder.display()),
            false => format!("It kept no raw event log ([eventlog] is {switch} in its settings.toml)"),
        };
    }
    let days = match (&log.first, &log.last) {
        (Some(first), Some(last)) if first != last => format!("{first} to {last}"),
        (Some(day), _) => day.clone(),
        _ => String::new(),
    };
    let stays = if log.folder.starts_with(python) {
        "it stays in the Python folder, never deleted, and is archived with it when Clean up archives the folder a week on"
    } else {
        "it stays where it is, never touched"
    };
    format!(
        "Its raw event log ([eventlog] {switch}): {} file{}, {days}, {}, in {}: every event its servers sent, players' \
         addresses among them. It isn't brought into this Huragok's history: what this Huragok keeps of it came in the \
         export (players and their addresses, chat, games, moderation); {stays}",
        log.files,
        if log.files == 1 { "" } else { "s" },
        size(log.bytes),
        log.folder.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "2026-12-03 14:22:05,123 INFO    servers.fleet: [Alpha] started (process 4242)\r\n\
                       2026-12-03 14:22:06,001 WARNING players.automod.automod: Bravo struck for slurs\r\n\
                       2026-12-03 14:23:00,500 ERROR   discordbot.bot: the bot stopped\r\n\
                       Traceback (most recent call last):\r\n\
                       \x20 File \"bot.py\", line 3, in run\r\n\
                       ValueError: no\r\n\
                       2026-12-03 14:24:00,000 CRITICAL core: a word with no module\r\n\
                       2026-12-03 14:25:00 INFO    a line with neither millis nor a module\r\n";

    #[test]
    fn a_python_log_line_is_read_with_its_time_level_module_and_the_lines_carrying_it_on() {
        let lines = parse(LOG, &TimeZone::UTC);
        assert_eq!(lines.len(), 5, "{lines:#?}");
        let at = |text: &str| jiff::Timestamp::strptime("%Y-%m-%d %H:%M:%S %z", format!("{text} +0000")).unwrap().as_second();
        assert_eq!(lines[0], Line { time: at("2026-12-03 14:22:05"), level: "info", module: "servers.fleet".into(), said: "[Alpha] started (process 4242)".into() });
        assert_eq!((lines[1].level, lines[1].module.as_str()), ("warning", "players.automod.automod"));
        assert_eq!(lines[2].said, "the bot stopped\nTraceback (most recent call last):\n  File \"bot.py\", line 3, in run\nValueError: no", "a traceback carries its line on");
        assert_eq!((lines[3].level, lines[3].module.as_str(), lines[3].said.as_str()), ("error", "core", "a word with no module"));
        assert_eq!((lines[4].module.as_str(), lines[4].said.as_str()), ("", "a line with neither millis nor a module"));
        // In this computer's own time: the same line two hours ahead of UTC is two hours earlier
        let east = TimeZone::fixed(jiff::tz::offset(2));
        assert_eq!(parse(LOG, &east)[0].time, lines[0].time - 7200);
        // A traceback cut by a rotation (no line before it) is left out; a line too long is cut
        assert!(parse("  File \"x.py\", line 1\nValueError\n", &TimeZone::UTC).is_empty());
        let long = format!("2026-12-03 14:22:05,1 INFO    servers.fleet: {}\n", "x".repeat(MOST + 50));
        assert_eq!(parse(&long, &TimeZone::UTC)[0].said.chars().count(), MOST + 1);
    }

    #[test]
    fn each_line_is_spoken_by_its_part_as_the_python_version_tells_it() {
        for (module, part) in [
            ("servers.fleet", "SUPT"),
            ("huragok.servers.watchdog", "SUPT"),
            ("part.watchdog", "SUPT"),
            ("rcon", "SUPT"),
            ("core.runner", "SUPT"),
            ("supervisor", "SUPT"),
            ("players.automod.automod", "VRGL"),
            ("part.commands", "VRGL"),
            ("moderation", "VRGL"),
            ("discordbot.bot", "HRGK"),
            ("core.settings", "HRGK"),
            ("serversx", "HRGK"),
            ("", "HRGK"),
        ] {
            assert_eq!(part_of(module), part, "{module}");
        }
    }

    #[test]
    fn what_the_history_keeps_is_its_own_retention() {
        let now = 1_800_000_000;
        let day = 86_400;
        assert!(kept("info", now - 29 * day, now) && !kept("info", now - 31 * day, now) && !kept("debug", now - 31 * day, now));
        assert!(kept("warning", now - 300 * day, now) && kept("error", now - 364 * day, now) && !kept("error", now - 366 * day, now));
    }

    #[test]
    fn the_raw_event_log_is_said_in_both_cases_and_never_brought() {
        let python = Path::new("/srv/huragok");
        assert!(event_log_said(None, python).contains("no raw event log"));
        let off = EventLog { folder: python.join("logs").join("events"), ..EventLog::default() };
        assert!(event_log_said(Some(&off), python).contains("[eventlog] is off"), "{}", event_log_said(Some(&off), python));
        let empty = EventLog { on: true, ..off.clone() };
        assert!(event_log_said(Some(&empty), python).contains("holds nothing"));
        let kept = EventLog { on: true, files: 3, bytes: 3 * 1024 * 1024, first: Some("2026-11-01".into()), last: Some("2026-11-03".into()), ..off.clone() };
        let said = event_log_said(Some(&kept), python);
        assert!(said.contains("[eventlog] on") && said.contains("3 files, 2026-11-01 to 2026-11-03, 3.0 MB") && said.contains("isn't brought"), "{said}");
        assert!(said.contains("archived with it"), "{said}");
        let elsewhere = EventLog { folder: Path::new("/var/events").to_path_buf(), ..kept };
        assert!(event_log_said(Some(&elsewhere), python).contains("never touched"));
    }
}
