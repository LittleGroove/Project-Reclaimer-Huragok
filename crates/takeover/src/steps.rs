//! The takeover's steps and their undoing (the crate's docs say what each is). Each step looks at how things stand
//! before it acts, so running it again after a kill does no harm; each is written into the journal as it's done.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use service::DataFolder;
use service::handover::{self, HANDED_BACK, META_TAKEOVER, META_TOOK_OVER_FROM};
use service::places::{plain, same_place, servers_of, servers_setting_text};
use service::store::{EventRow, Store};

use crate::history::{self, Brought};
use crate::item;
use crate::python::{self, Lock, Python};
use crate::{ADOPT_WAIT, CLOSE_WAIT, Choice, FRESH_SECONDS, Line, Plan, Proc, Record, STAGING, Stopped, World};

/// What the takeover holds the updater back with (`updates::notes::hold`).
const HELD_FOR: &str = "the takeover from the Python Huragok is running";
/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(250);
/// How long the Python Huragok has to start again, going back.
const PYTHON_START_WAIT: Duration = Duration::from_secs(90);

/// How many looks fit in a wait (the world's pauses, so a test's world waits for nothing).
fn tries(wait: Duration, every: Duration) -> u32 {
    (wait.as_millis() / every.as_millis().max(1)).max(1) as u32
}

/// What a database set aside before the takeover keeps for this Huragok's install (05): carried into the new one.
const CARRIED: [&str; 2] = ["batch_logon_granted", "autostart_chosen"];

fn staging(data: &DataFolder) -> PathBuf {
    data.root().join(STAGING)
}

fn read_meta(path: &Path, key: &str) -> Option<String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).optional().ok().flatten()
}

fn set_meta(conn: &Connection, key: &str, value: Option<&str>) -> Result<(), String> {
    match value {
        Some(value) => conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        ),
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [key]),
    }
    .map(|_| ())
    .map_err(|error| format!("couldn't write {key} in the database: {error}"))
}

/// Names the servers folder `folder` in the database of the data folder `data` (`settings.servers_folder`), as installing
/// names one (`places::servers_setting_text`): relative to the portable folder the data folder is in when the servers are
/// inside it (a takeover in place, the Python Huragok's own `SERVERS`), so the folder carried to another drive or
/// computer finds them there; whole otherwise. What it named before, read back whole. The takeover wrote it whole, the
/// export's own, and a portable folder carried elsewhere looked for its servers where they had been (found 24 December
/// 2026, after the hands-on takeover test).
fn name_servers_folder(conn: &Connection, data: &DataFolder, folder: &Path, now: i64) -> Result<Option<PathBuf>, String> {
    let before: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |row| row.get(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|json: String| serde_json::from_str::<String>(&json).ok());
    let value = serde_json::Value::String(servers_setting_text(data.root(), folder)).to_string();
    conn.execute(
        "INSERT INTO settings (scope, key, value, changed) VALUES ('', 'servers_folder', ?1, ?2)
         ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value, changed = excluded.changed",
        db::rusqlite::params![value, now],
    )
    .map_err(|error| format!("couldn't set the servers folder: {error}"))?;
    Ok(before.map(|before| servers_of(data.root(), Path::new(&before))))
}

/// Whether the database at `path` is the Python Huragok's export made at `made` (its `meta.made`, and where it came
/// from).
fn is_export(path: &Path, made: i64) -> bool {
    read_meta(path, "made").and_then(|m| m.parse::<i64>().ok()) == Some(made) && read_meta(path, "exported_from").is_some()
}

/// `path`, or the first of `path-2`, `path-3`… that isn't taken (by a file or its `-wal`): never one over another.
fn untaken(path: PathBuf) -> PathBuf {
    let taken = |path: &Path| path.exists() || PathBuf::from(format!("{}-wal", path.display())).exists();
    let mut name = path.clone();
    let mut n = 2;
    while taken(&name) {
        name = PathBuf::from(format!("{}-{n}", path.display()));
        n += 1;
    }
    name
}

/// The players an export of the Python Huragok's makes faculty or the host, as `Alice aaaaaaaa (faculty)`, by name:
/// `None` when it can't be read. An import asks a second time before giving these (D24); the takeover gives them with
/// no second question, being the host's own doing, but names them first (decided 2026-12-22 on the audit
/// of 7 December 2026's call 20).
fn faculty_in(path: &Path) -> Option<Vec<String>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let mut statement = conn
        .prepare("SELECT p.name, p.player_id, r.rank FROM ranks r JOIN players p ON p.id = r.player WHERE r.rank IN ('faculty', 'host') ORDER BY p.name, p.player_id")
        .ok()?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))).ok()?;
    let named = rows
        .flatten()
        .map(|(name, id, rank)| {
            let id = id.get(..8).unwrap_or(&id).to_string();
            if name.trim().is_empty() { format!("{id} ({rank})") } else { format!("{name} {id} ({rank})") }
        })
        .collect();
    Some(named)
}

/// What the faculty and the host coming in are, in words.
fn faculty_said(faculty: &[String]) -> String {
    match faculty {
        [] => "It makes no one faculty or the host".into(),
        named => format!(
            "Faculty and the host come in as its ranks have them, with no second question (the takeover is your own doing; an \
             import asks first): {}",
            named.join(", ")
        ),
    }
}

/// The last takeover this data folder's database keeps (`meta.takeover`).
fn last_takeover(data: &DataFolder) -> Option<Record> {
    if !data.database().exists() {
        return None;
    }
    serde_json::from_str(&read_meta(&data.database(), META_TAKEOVER)?).ok()
}

fn read_journal(data: &DataFolder) -> Result<Option<Record>, String> {
    let path = handover::journal(data);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|error| format!("{} can't be read: {error}", path.display()))?;
    serde_json::from_str(&text).map(Some).map_err(|error| format!("{} can't be read ({error})", path.display()))
}

/// A time as it's said: this computer's own, its zone said (`2026-12-02 06:05 PST`), as `huragok report` says every
/// time; the look is in the report, which mixed UTC with local times (the switch's rehearsal, 2026-12-23).
fn when(at: i64) -> String {
    jiff::Timestamp::from_second(at)
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M %Z").to_string())
        .unwrap_or_else(|_| at.to_string())
}

/// A time in a file's name: `20261202-140500`, in UTC. Left so (2026-12-24): later steps work a kept export's name out
/// again from its time, and a name in this computer's own zone would change with the zone between them.
fn stamp(at: i64) -> String {
    jiff::Timestamp::from_second(at).map(|t| t.strftime("%Y%m%d-%H%M%S").to_string()).unwrap_or_else(|_| at.to_string())
}

/// How long, in a few words: `45 s`, `12 min`, `3 h`, `2 days`.
fn how_long(seconds: i64) -> String {
    match seconds {
        s if s < 120 => format!("{s} s"),
        s if s < 7200 => format!("{} min", s / 60),
        s if s < 172_800 => format!("{} h", s / 3600),
        s => format!("{} days", s / 86_400),
    }
}

/// A database's size in words: its players and servers.
fn counts(path: &Path) -> Option<(i64, i64)> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let count = |table: &str| conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).ok();
    Some((count("players")?, count("servers")?))
}

/// What a database holds of its own, in words (`3 players, 2 servers`), or `None` when it holds none: a database with
/// nothing of its own is simply set aside, as nothing in it could be lost (D49 asks only when there's something).
///
/// Its servers folder alone isn't data of its own: installing always writes it (so a start at boot never depends on
/// the environment), and a takeover makes it the Python Huragok's either way, merged or set aside. Counted, the first
/// start's takeover from the window, which installs first, was always refused for "1 setting", with no question asked
/// and no way to answer it there (the audit of 7 December 2026, F1).
fn own_data(path: &Path) -> Option<String> {
    // One a takeover that set aside handed back is an earlier export of the Python Huragok's: set aside as ever, never
    // merged twice. One a merge handed back holds this Huragok's own data too, and is asked about (D49; decided
    // 2026-12-22 on the audit of 7 December 2026, F6: set aside without asking, it dropped out unsaid)
    if read_meta(path, META_TAKEOVER)
        .and_then(|text| serde_json::from_str::<Record>(&text).ok())
        .is_some_and(|before| before.state == HANDED_BACK && !before.merged)
    {
        return None;
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap_or(0);
    let said: Vec<String> = [
        ("SELECT count(*) FROM players", "player"),
        ("SELECT count(*) FROM servers", "server"),
        ("SELECT count(*) FROM settings WHERE NOT (scope = '' AND key = 'servers_folder')", "setting"),
        ("SELECT count(*) FROM tickets", "Discord ticket"),
    ]
    .into_iter()
    .filter_map(|(sql, word)| {
        let n = count(sql);
        (n > 0).then(|| format!("{n} {word}{}", if n == 1 { "" } else { "s" }))
    })
    .collect();
    (!said.is_empty()).then(|| said.join(", "))
}

/// Whether the database at `path` holds nothing at all: no row in any table but its schema version (and the takeover's
/// hold on updates, an install id) and the servers folder installing wrote. The database `huragok install` makes seconds
/// before a takeover in place is such a one: it's replaced quietly, never set aside as if it held data, with 0-byte
/// `-shm` and `-wal` beside it (the switch's rehearsal, 2026-12-23). Anything more in it (a line of its history, an
/// install's own facts, a row anywhere), or one that can't be read, is set aside as ever: never lose real data.
fn holds_nothing(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return false };
    let tables: Vec<String> = match conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'") {
        Ok(mut statement) => match statement.query_map([], |row| row.get::<_, String>(0)).and_then(Iterator::collect) {
            Ok(tables) => tables,
            Err(_) => return false,
        },
        Err(_) => return false,
    };
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0)).ok();
    let meta = format!("SELECT count(*) FROM meta WHERE key NOT IN ('schema_version', 'install_id', '{}')", updates::notes::HELD);
    !tables.is_empty()
        && tables.iter().all(|table| {
            let rows = match table.as_str() {
                "meta" => count(&meta),
                "settings" => count("SELECT count(*) FROM settings WHERE NOT (scope = '' AND key = 'servers_folder')"),
                other => count(&format!("SELECT count(*) FROM \"{}\"", other.replace('"', "\"\""))),
            };
            rows == Some(0)
        })
}

/// This Huragok's own Discord tickets (in the database at `path`): with any, the Python bot's Discord records come
/// into a merge only after the host's second yes (D26's pattern).
fn own_tickets(path: &Path) -> i64 {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|conn| conn.query_row("SELECT count(*) FROM tickets", [], |row| row.get::<_, i64>(0)))
        .unwrap_or(0)
}

/// The second question, merging into a database with Discord tickets of its own (decided 2026-12-03; D26's
/// pattern): the Python bot's Discord records stay out unless the host says yes twice.
fn discord_question(tickets: i64) -> Option<String> {
    let some = match tickets {
        0 => return None,
        1 => "a Discord ticket".to_string(),
        n => format!("{n} Discord tickets"),
    };
    Some(format!(
        "Merging, the Python bot's Discord records (its tickets, reports, appeals, links and setup) stay out, as this \
         Huragok has {some} of its own. Bring them in too? Its tickets and the export's will sit side by side under one \
         bot: the export's keep their numbers, so this Huragok's own on those numbers move up (numbers your staff quote \
         change), and the bot's boards become the export's. Nothing undoes it by itself"
    ))
}

/// The question for a database of its own (D49), in the host's words.
fn ask_about(own: &str) -> String {
    format!(
        "This Huragok has a database of its own ({own}): merge the Python Huragok's export into it (`huragok takeover \
         --merge`: everything of both kept, the way an import adds one; a copy of it as it is kept beside it first), or set \
         it aside (`huragok takeover --set-aside`: renamed beside it and kept, never deleted, and Python's export becomes \
         this Huragok's database)"
    )
}

/// Looks at a takeover from the Python Huragok in `folder` without changing anything: what was found, whether it can
/// go ahead, and what it would do (`huragok takeover --check`, the first start's offer).
pub fn look(data: &DataFolder, folder: &Path, world: &mut dyn World) -> Result<Plan, String> {
    let python = match Python::open(folder) {
        Ok(python) => python,
        Err(why) => {
            // Taken over in place: its files are in its archive now
            if let Some(last) = last_takeover(data).filter(|last| last.state == "done" && last.archive.is_some() && same_place(&plain(&last.python), &plain(folder))) {
                return Ok(Plan {
                    python: last.python.clone(),
                    version: last.python_version.clone(),
                    servers_folder: last.servers_folder.clone(),
                    done: last.finished.or(Some(last.started)),
                    steps: vec![format!(
                        "nothing: it was taken over already, in its own folder (its files are in {})",
                        last.archive.as_ref().map(|archive| archive.display().to_string()).unwrap_or_default()
                    )],
                    ..Plan::default()
                });
            }
            return Err(why);
        }
    };
    let mut plan = Plan { python: python.home.clone(), version: python.version().unwrap_or_default(), ..Plan::default() };
    plan.running = world.python_lock(&python).running();
    let started = python.started();
    plan.servers_running = started.iter().filter(|server| world.alive(python::recorded(server.pid, server.create_time))).count();
    plan.servers = python.server_folders().len();
    let ours = python::rust_schema_sha256();
    let mut refused: Vec<String> = Vec::new();
    match python.servers_folder() {
        Ok(folder) => {
            if !folder.is_dir() {
                refused.push(format!("its servers folder {} isn't there", folder.display()));
            }
            plan.servers_folder = Some(folder);
        }
        Err(why) => refused.push(why),
    }
    match python.exporter_sha256() {
        None => refused.push(format!(
            "the Python Huragok {} has no exporter for Rust (it came in 0.7.0-beta.8): update it first ({} update)",
            plan.version,
            launcher()
        )),
        Some(sha) if sha != ours => refused.push(format!(
            "the Python Huragok {}'s exporter writes another draft of the database than this Huragok reads: update the \
             Python Huragok first ({} update), then take over",
            plan.version,
            launcher()
        )),
        Some(_) => {}
    }
    let journal = read_journal(data)?;
    match &journal {
        Some(record) if !same_place(&plain(&record.python), &python.home) => refused.push(format!(
            "a takeover from another Python Huragok ({}) is under way: `huragok takeover --undo` undoes it first",
            record.python.display()
        )),
        Some(record) if record.state == "undoing" => {
            refused.push("giving the servers back to the Python Huragok is under way: `huragok takeover --undo` finishes it".into());
        }
        Some(_) => plan.resume = true,
        None => {}
    }
    if !plan.resume {
        match python.marker() {
            Some(marker) if marker.get("by").and_then(Value::as_str) == Some("rust") => {
                let theirs = marker.get("rust").and_then(|rust| rust.get("data")).and_then(Value::as_str).unwrap_or("");
                if !theirs.is_empty() && !same_place(&plain(Path::new(theirs)), data.root()) {
                    refused.push(format!("another Rust Huragok (its data folder {theirs}) took it over already"));
                } else if let Some(last) = last_takeover(data).filter(|last| last.state == "done" && same_place(&plain(&last.python), &python.home)) {
                    plan.done = last.finished.or(Some(last.started));
                }
            }
            Some(marker) => {
                let at = marker.get("exported").and_then(Value::as_f64).unwrap_or(0.0) as i64;
                refused.push(format!(
                    "it was retired with `export --final` on {} (another computer runs it now), so there's nothing here to \
                     take over; `{} export --undo-final` first, if this computer should run it",
                    when(at),
                    launcher()
                ));
            }
            None => {}
        }
    }
    if plan.done.is_some() {
        plan.steps.push("nothing: it was taken over already".into());
        return Ok(plan);
    }
    if let Some((_, copy)) = python.hourly() {
        let age = world.now() - copy.made;
        plan.notes.push(format!(
            "its hourly copy for Rust (prepare_for_rust) is {} old{}",
            how_long(age.max(0)),
            if copy.sha == ours { "" } else { ", written for another draft" }
        ));
    }
    // Faculty and the host coming in, named before anything is done: from its hourly copy when it has one (the export
    // the takeover makes names them again as it's made)
    match python.hourly().and_then(|(path, copy)| faculty_in(&path).map(|faculty| (faculty, copy))) {
        Some((faculty, copy)) => plan.notes.push(format!("{} (as its copy for Rust has them, {} old)", faculty_said(&faculty), how_long((world.now() - copy.made).max(0)))),
        None => plan.notes.push(
            "Faculty and the host come in as its ranks have them, with no second question (the takeover is your own doing; an \
             import asks first): they're named as its export is made"
                .into(),
        ),
    }
    let (items, others) = item::find(&world.places(), &python.home);
    for other in &others {
        plan.notes.push(format!("{} starts another folder's Python Huragok: left as it is", other.display()));
    }
    if data.database().exists() && !plan.resume {
        match own_data(&data.database()) {
            Some(own) => {
                plan.asks = Some(ask_about(&own));
                plan.discord_asks = discord_question(own_tickets(&data.database()));
            }
            // Just made, holding nothing (an install's, seconds before): replaced quietly, nothing to say
            None if holds_nothing(&data.database()) => {}
            None => {
                let (players, servers) = counts(&data.database()).unwrap_or((0, 0));
                plan.notes.push(format!(
                    "this Huragok's own database ({players} players, {servers} servers) is set aside beside it as it is, never deleted"
                ));
            }
        }
    }
    // A takeover stopped before its database step, its choice not made yet
    if journal.as_ref().is_some_and(|record| plan.resume && record.choice.is_none() && !record.database)
        && data.database().exists()
        && read_meta(&data.database(), "exported_from").is_none()
        && let Some(own) = own_data(&data.database())
    {
        plan.asks = Some(ask_about(&own));
        plan.discord_asks = discord_question(own_tickets(&data.database()));
    }
    // A server folder with no program of its own: picked up while it runs, but never started again (its next restart,
    // daily or after a crash) until the program is there, as this Huragok runs each folder's own (the switch's
    // rehearsal, 2026-12-23: a restart was refused, said only once it was asked for)
    let without: Vec<String> = python
        .server_folders()
        .iter()
        .filter(|folder| service::folders::program_in(folder).is_none())
        .filter_map(|folder| folder.file_name().map(|name| name.to_string_lossy().into_owned()))
        .collect();
    if !without.is_empty() {
        let how = python.runs_servers_with().map(|how| format!(" (the Python Huragok runs them with {how})")).unwrap_or_default();
        plan.notes.push(format!(
            "{} of its {} servers {} no server program in {} own folder ({}){how}: this Huragok picks {} up while {} run, but runs \
             each server's own program, so it can't start {} again (a restart, the daily one, one after a crash) until {} is \
             there",
            without.len(),
            plan.servers,
            if without.len() == 1 { "has" } else { "have" },
            if without.len() == 1 { "its" } else { "their" },
            without.join(", "),
            if without.len() == 1 { "it" } else { "them" },
            if without.len() == 1 { "it" } else { "they" },
            if without.len() == 1 { "it" } else { "them" },
            service::folders::program_name()
        ));
    }
    // How it runs its servers, and its own updates, read only: its settings come over as they are, so `beta` left on
    // comes over as `updates.beta` on (the switch's rehearsal, 2026-12-23)
    plan.notes.push(match python.runs_servers_with() {
        Some(how) => format!("it runs its servers with {how}"),
        None => "it runs each server with the program in that server's own folder, as this Huragok does".into(),
    });
    let (beta, auto_update) = python.updates();
    let said = |flag: Option<bool>| match flag {
        Some(true) => "on",
        Some(false) => "off",
        None => "not set",
    };
    let mut updates = format!("its own updates, in its settings.toml's [updates]: beta {}, auto_update {}", said(beta), said(auto_update));
    if beta == Some(true) {
        updates.push_str(". Turn beta off before the switch, or the Rust Huragok takes its betas too");
    }
    plan.notes.push(updates);
    if world.rust_running(data) {
        plan.notes.push("this Huragok's service runs now: it's stopped first (its servers keep running)".into());
    }
    plan.notes.push(history::event_log_said(python.event_log().as_ref(), &python.home));
    let here = in_place(data, &python.home);
    if let Some(servers) = &plan.servers_folder
        && servers.starts_with(&python.home)
    {
        plan.notes.push(format!(
            "its servers folder is inside its own folder ({}): the servers stay where they are, and archiving the Python \
             folder{} leaves that folder in place",
            servers.display(),
            if here { "'s files" } else { "" }
        ));
    }
    let checked = match plan.running {
        Some(_) => "make one export while it runs, and check it's written for this Huragok's database (or its hourly copy, under a minute old)",
        None => "it isn't running: its last export is the check",
    };
    plan.steps = vec![
        checked.to_string(),
        "mark its folder taken over (records/moved.json), so it doesn't start there any more".into(),
        match plan.running {
            Some(pid) => format!("close it (process {pid}): every server keeps running"),
            None => "(it isn't running: nothing to close)".into(),
        },
        "make its last export, now that it's stopped, and check it again".into(),
        match &plan.asks {
            Some(_) => format!(
                "merge that export into this Huragok's database in {}, or set this one aside and make the export the database: as you choose",
                data.root().display()
            ),
            None => format!("make that export this Huragok's database in {}", data.root().display()),
        },
        history_step(&python),
        format!(
            "use its servers folder where it is ({}) and pick up the servers running ({}) by their process number and start time",
            plan.servers_folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default(),
            plan.servers_running
        ),
        if items.is_empty() {
            "(it has no start-at-login item to turn off)".into()
        } else {
            format!("turn off its start at login ({}), kept to put back", items.iter().map(|i| i.path.display().to_string()).collect::<Vec<_>>().join(", "))
        },
        if here {
            let used = plan.servers_folder.as_deref().map(|servers| service::cleanup::used_by_servers(&python.home, servers)).unwrap_or_default();
            format!(
                "this Huragok is in the Python Huragok's own folder: archive the Python files in it as {} (everything but its \
                 servers folder{} and this Huragok's own files), kept for you to delete by hand once you won't go back; nothing \
                 is deleted, and going back (`huragok takeover --undo`) moves them all back",
                archive_name(&python.home, world.now(), &world.zone()).display(),
                if used.is_empty() { String::new() } else { format!(", what its servers use there ({})", used.join(", ")) }
            )
        } else {
            "leave its folder as it is, apart from the marker: going back is `huragok takeover --undo`".into()
        },
    ];
    if !refused.is_empty() {
        plan.refused = Some(refused.join("; "));
    }
    Ok(plan)
}

fn launcher() -> &'static str {
    if cfg!(windows) { "start.cmd" } else { "./start.sh" }
}

/// How far back the history keeps lines, in words.
const KEPT: &str = "everyday lines 30 days, warnings and errors a year";

/// The history step, as the plan says it (`look`).
fn history_step(python: &Python) -> String {
    let files = python.log_files();
    let Some(newest) = files.last() else { return "(it kept no activity log to bring into this Huragok's history)".into() };
    let older = match files.len() - 1 {
        0 => String::new(),
        1 => " and the older file it rotated it into".into(),
        n => format!(" and the {n} older files it rotated it into"),
    };
    format!(
        "bring its activity log ({}{older}) into this Huragok's history, marked as the Python version's: as far back as \
         the history keeps lines ({KEPT}), secrets and players' addresses taken out; its files stay as they are",
        newest.display()
    )
}

/// What the history step says it brought.
fn brought_said(brought: &Brought) -> String {
    let files = brought.files.join(", ");
    let older = match brought.older {
        0 => String::new(),
        n => format!("; {n} older than the history keeps ({KEPT}) stay in its files only"),
    };
    match (brought.first, brought.last) {
        (Some(first), Some(last)) if brought.lines > 0 => format!(
            "Brought the Python Huragok's activity log into this Huragok's history, marked as the Python version's: {} \
             line{}, {} to {}, from {files}{older}. Secrets and players' addresses were taken out",
            brought.lines,
            if brought.lines == 1 { "" } else { "s" },
            when(first),
            when(last)
        ),
        _ => format!(
            "The Python Huragok's activity log ({files}) holds nothing as recent as this Huragok's history keeps \
             ({KEPT}): it stays in its files only"
        ),
    }
}

/// One takeover or undo being run.
struct Run<'w> {
    data: DataFolder,
    python: Python,
    world: &'w mut dyn World,
    record: Record,
}

/// Why a step stopped.
enum Halt {
    /// Nothing has changed: the takeover can't go ahead.
    Refuse(String),
    /// A step failed: what was done is put back.
    Fail(String),
    /// Cut short (a test's kill).
    Died(String),
}

impl<'w> Run<'w> {
    /// A line for whoever is watching, as it's said; into the journal and then the events as it may be kept
    /// (`service::scrub::kept`: never naming this computer or its account, decided 24 December 2026).
    fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.world.say(&text);
        let at = self.world.now();
        self.record.lines.push(Line { at, text: service::scrub::kept(&text, &[]) });
    }

    /// The journal, written whole: `Fail` when it can't be (a step it can't keep isn't taken).
    fn save(&mut self) -> Result<(), Halt> {
        let text = serde_json::to_string_pretty(&self.record).unwrap_or_default();
        handover::write_whole(&handover::journal(&self.data), text.as_bytes())
            .map_err(|error| Halt::Fail(format!("couldn't keep the takeover's journal {}: {error}", handover::journal(&self.data).display())))
    }

    fn point(&mut self, name: &str) -> Result<(), Halt> {
        self.world.point(name).map_err(Halt::Died)
    }

    /// The lines said since the last time, into the database's events, once there's one to write into: after the
    /// Python Huragok's history, while a takeover brings it, so the history reads in order (the window lists the newest).
    fn log(&mut self) {
        if !self.data.database().exists() || self.record.logged >= self.record.lines.len() {
            return;
        }
        if self.record.state == "taking" && self.record.database && !self.record.history {
            return;
        }
        let Ok(mut store) = Store::open(&self.data, false) else { return };
        for line in &self.record.lines[self.record.logged..] {
            let level = if line.text.starts_with("Couldn't") || line.text.contains("didn't") { "warning" } else { "info" };
            let row = EventRow { time: line.at, part: "HRGK", level, server: None, kind: "takeover".into(), text: line.text.clone(), data: None };
            store.event(&row, "");
        }
        self.record.logged = self.record.lines.len();
    }

    /// The record into `meta.takeover` (and the updater held while it's under way).
    fn keep(&mut self) -> Result<(), Halt> {
        if !self.record.database || !self.data.database().exists() {
            return Ok(());
        }
        self.log();
        let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("couldn't open the database: {error}")))?;
        let text = serde_json::to_string(&self.record).unwrap_or_default();
        set_meta(store.conn(), META_TAKEOVER, Some(&text)).map_err(Halt::Fail)?;
        let finished = matches!(self.record.state.as_str(), "done" | "handed_back");
        let held = if finished { updates::notes::unhold(store.conn()) } else { updates::notes::hold(store.conn(), HELD_FOR) };
        held.map_err(Halt::Fail)
    }

    fn ours(&self) -> String {
        python::rust_schema_sha256()
    }

    // ---- The takeover ------------------------------------------------------------------------------------------------

    fn take(&mut self) -> Result<(), Halt> {
        self.check()?;
        self.mark()?;
        self.close()?;
        self.export()?;
        self.database()?;
        self.history()?;
        self.adopt()?;
        self.items()?;
        self.archive()?;
        self.done()
    }

    fn check(&mut self) -> Result<(), Halt> {
        if self.record.checked.is_some() || self.record.marker {
            return Ok(());
        }
        let ours = self.ours();
        match self.python.exporter_sha256() {
            Some(sha) if sha == ours => {}
            Some(_) => {
                return Err(Halt::Refuse(format!(
                    "the Python Huragok {}'s exporter writes another draft of the database than this Huragok reads: update \
                     the Python Huragok first ({} update), then take over. Nothing was changed",
                    self.record.python_version,
                    launcher()
                )));
            }
            None => {
                return Err(Halt::Refuse(format!(
                    "the Python Huragok {} has no exporter for Rust (0.7.0-beta.8 or later has): update it first ({} update). \
                     Nothing was changed",
                    self.record.python_version,
                    launcher()
                )));
            }
        }
        if !self.record.was_running {
            self.say("The Python Huragok isn't running: its last export is the check");
            self.record.checked = Some(python::Copy::default());
            self.save()?;
            return self.point("checked");
        }
        let now = self.world.now();
        let hourly = self.python.hourly().filter(|(_, copy)| now - copy.made <= FRESH_SECONDS && copy.sha == ours);
        let copy = match hourly {
            Some((_, copy)) => {
                self.say(format!("Its hourly copy for Rust is {} s old and written for this Huragok's database: that's the check", now - copy.made));
                copy
            }
            None => {
                self.say("Checking the Python Huragok's exporter: one export while it runs");
                let to = staging(&self.data).join("check.db");
                clear_export(&to);
                let made = self.world.export(&self.python, &to);
                let facts = made.and_then(|()| python::copy_facts(&to));
                clear_export(&to);
                let copy = facts.map_err(|why| Halt::Refuse(format!("the Python Huragok's export didn't work ({why}): nothing was changed")))?;
                if copy.sha != ours {
                    return Err(Halt::Refuse(format!(
                        "the Python Huragok's export is written for another draft of the database than this Huragok reads: \
                         update the Python Huragok first ({} update). Nothing was changed",
                        launcher()
                    )));
                }
                self.say("Its export is written for this Huragok's database");
                copy
            }
        };
        self.record.checked = Some(copy);
        self.save()?;
        self.point("checked")
    }

    fn mark(&mut self) -> Result<(), Halt> {
        if self.record.marker {
            return Ok(());
        }
        match self.python.marker() {
            Some(marker) if marker.get("by").and_then(Value::as_str) == Some("rust") => {
                let theirs = marker.get("rust").and_then(|rust| rust.get("data")).and_then(Value::as_str).unwrap_or("");
                if !theirs.is_empty() && !same_place(&plain(Path::new(theirs)), self.data.root()) {
                    return Err(Halt::Refuse(format!("another Rust Huragok (its data folder {theirs}) took it over already: nothing was changed")));
                }
            }
            Some(_) => {
                return Err(Halt::Refuse(format!(
                    "it was retired with `export --final` (another computer runs it now): nothing was changed. `{} export \
                     --undo-final` first, if this computer should run it",
                    launcher()
                )));
            }
            None => {
                let text = handover::marker_text(&self.record.python_version, &self.record.rust_version, &self.data, self.world.now());
                let path = handover::marker(&self.python.home);
                handover::write_whole(&path, text.as_bytes())
                    .map_err(|error| Halt::Refuse(format!("couldn't write {} ({error}): nothing was changed", path.display())))?;
            }
        }
        self.say(format!(
            "Marked the Python Huragok's folder taken over ({}): it doesn't start there any more, so nothing starts it behind this one",
            handover::marker(&self.python.home).display()
        ));
        self.record.marker = true;
        self.save()?;
        self.point("marker")
    }

    fn close(&mut self) -> Result<(), Halt> {
        if self.record.closed {
            return Ok(());
        }
        match self.world.python_lock(&self.python) {
            Lock::Running { pid, .. } => {
                self.say(format!("Closing the Python Huragok (process {pid}): every server keeps running"));
                self.world.close(&self.python).map_err(|why| Halt::Fail(format!("the Python Huragok didn't close: {why}")))?;
                let mut looks = tries(CLOSE_WAIT, LOOK);
                while let Some(pid) = self.world.python_lock(&self.python).running() {
                    looks -= 1;
                    if looks == 0 {
                        return Err(Halt::Fail(format!(
                            "the Python Huragok (process {pid}) still holds its folder {} s after it was asked to close",
                            CLOSE_WAIT.as_secs()
                        )));
                    }
                    self.world.pause(LOOK);
                }
                self.say("The Python Huragok has closed; its servers run on");
            }
            Lock::Stale { pid } => self.say(format!("The Python Huragok isn't running (its lock was left by process {pid}, which has gone)")),
            Lock::Free => self.say("The Python Huragok isn't running"),
        }
        self.record.closed = true;
        self.save()?;
        self.point("closed")
    }

    fn export(&mut self) -> Result<(), Halt> {
        if self.record.exported.is_some() {
            return Ok(());
        }
        let to = staging(&self.data).join("huragok.db");
        clear_export(&to);
        self.say("Asking the Python Huragok for its last export, with everything it recorded up to its close");
        let began = Instant::now();
        self.world.export(&self.python, &to).map_err(|why| Halt::Fail(format!("its last export didn't work: {why}")))?;
        let copy = python::copy_facts(&to).map_err(Halt::Fail)?;
        if copy.sha != self.ours() {
            return Err(Halt::Fail(format!(
                "its last export is written for another draft of the database than this Huragok reads: update the Python Huragok first ({} update)",
                launcher()
            )));
        }
        if !copy.from.is_empty() && !same_place(&plain(Path::new(&copy.from)), &self.python.home) {
            return Err(Halt::Fail(format!("the export is another folder's ({}), not {}", copy.from, self.python.home.display())));
        }
        let conn = Connection::open_with_flags(&to, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|error| Halt::Fail(error.to_string()))?;
        let folder: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |row| row.get(0))
            .optional()
            .ok()
            .flatten()
            .and_then(|json: String| serde_json::from_str::<String>(&json).ok());
        let servers_folder = match folder {
            Some(folder) => plain(Path::new(&folder)),
            None => self.python.servers_folder().map_err(Halt::Fail)?,
        };
        if !servers_folder.is_dir() {
            return Err(Halt::Fail(format!(
                "its servers folder {} isn't there (moved?): point the Python Huragok at where its servers are, then take over",
                servers_folder.display()
            )));
        }
        let mut statement = conn
            .prepare("SELECT p.server, s.name, p.pid, p.create_time FROM server_process p JOIN servers s ON s.id = p.server ORDER BY s.name")
            .map_err(|error| Halt::Fail(error.to_string()))?;
        let processes: Vec<Proc> = statement
            .query_map([], |row| Ok(Proc { server: row.get(0)?, name: row.get(1)?, pid: row.get::<_, i64>(2)? as u32, create_time: row.get(3)? }))
            .map_err(|error| Halt::Fail(error.to_string()))?
            .collect::<Result<_, _>>()
            .map_err(|error| Halt::Fail(error.to_string()))?;
        drop(statement);
        let count = |table: &str| conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap_or(0);
        let (servers, players) = (count("servers"), count("players"));
        drop(conn);
        self.say(format!(
            "Its last export: {servers} servers, {players} players, {} servers it started, in {:.0} s",
            processes.len(),
            began.elapsed().as_secs_f64()
        ));
        if let Some(faculty) = faculty_in(&to) {
            self.say(faculty_said(&faculty));
        }
        self.record.exported = Some(copy);
        self.record.servers_folder = Some(servers_folder);
        self.record.processes = processes;
        self.save()?;
        self.point("exported")
    }

    fn database(&mut self) -> Result<(), Halt> {
        if self.record.database {
            return Ok(());
        }
        let lock = match service::lock::take(&self.data) {
            Ok(lock) => lock,
            Err(service::lock::Refused::Held) => {
                // Started meanwhile (the window, its entry): stopped again, its servers left running
                self.world.stop_rust(&self.data).map_err(|why| Halt::Fail(format!("this Huragok's service started meanwhile and wouldn't stop: {why}")))?;
                service::lock::take(&self.data).map_err(|why| Halt::Fail(why.to_string()))?
            }
            Err(why) => return Err(Halt::Fail(why.to_string())),
        };
        let database = self.data.database();
        let staged = staging(&self.data).join("huragok.db");
        let made = self.record.exported.as_ref().map_or(0, |copy| copy.made);
        // The host's choice for a database of its own (D49): merged into, or set aside (the way it always was)
        let merging = self.record.choice.as_deref() == Some(Choice::Merge.word());
        let kept_export = if merging { Some(self.merge_in(&database, &staged, made)?) } else { None };
        if !merging && database.exists() && !is_export(&database, made) {
            // One holding nothing (the install's, made seconds before) is set aside unsaid, and goes below once the export
            // has its place: set aside the same way first, so a kill or an undo before then puts it back as ever
            let empty = holds_nothing(&database);
            let aside = self.aside_name()?;
            if let Ok(conn) = Connection::open(&database) {
                let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            }
            for ending in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{ending}", database.display()));
                if from.exists() {
                    let to = PathBuf::from(format!("{}{ending}", aside.display()));
                    std::fs::rename(&from, &to).map_err(|error| Halt::Fail(format!("couldn't set this Huragok's database aside: {error}")))?;
                }
            }
            if !empty {
                self.say(format!("This Huragok's own database is set aside as {} (kept, never deleted)", aside.display()));
            }
            self.point("set-aside")?;
        }
        // A database set aside keeps what this install knows about itself: carried over
        let mut carried: Vec<(String, String)> = Vec::new();
        if let Some(aside) = self.record.set_aside.clone().filter(|aside| aside.exists()) {
            for key in CARRIED {
                if let Some(value) = read_meta(&aside, key) {
                    carried.push((key.to_string(), value));
                }
            }
            if let Some(before) = read_meta(&aside, META_TAKEOVER).and_then(|text| serde_json::from_str::<Record>(&text).ok())
                && before.state == HANDED_BACK
                && self.record.rust_start_was.is_none()
            {
                self.record.rust_start_was = before.rust_start_was;
            }
        }
        if merging {
            // Merged in place: the database is this Huragok's own, with the export's in it
        } else if staged.exists() {
            // Brought up to this schema where it's staged (as the merge does), its close folding in everything: in
            // place, it's never taken for a database an update is raising, which keeps a copy first (05 rule 9)
            drop(db::Db::open(&staged).map_err(|error| Halt::Fail(format!("the export didn't open: {error}")))?);
            for ending in ["-wal", "-shm", "-journal"] {
                let left = PathBuf::from(format!("{}{ending}", database.display()));
                if left.exists() {
                    let _ = std::fs::rename(&left, PathBuf::from(format!("{}{ending}.orphan", database.display())));
                }
            }
            std::fs::rename(&staged, &database).map_err(|error| Halt::Fail(format!("couldn't put the export in place: {error}")))?;
        } else if !is_export(&database, made) {
            return Err(Halt::Fail(format!("the export isn't in {} any more: take over again", staged.display())));
        }
        let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("the export didn't open as this Huragok's database: {error}")))?;
        let conn = store.conn();
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0)).unwrap_or_default();
        if integrity != "ok" {
            return Err(Halt::Fail(format!("the database doesn't check out ({integrity})")));
        }
        for (key, value) in &carried {
            set_meta(conn, key, Some(value)).map_err(Halt::Fail)?;
        }
        // The export's servers folder is the Python Huragok's, whole: named again as installing names one, inside a
        // portable folder when it's in it (merging, the merge names it)
        if !merging && let Some(folder) = &self.record.servers_folder {
            name_servers_folder(conn, &self.data, folder, self.world.now()).map_err(Halt::Fail)?;
        }
        // The one set aside held nothing at all (just made by the install): replaced, it goes, with the 0-byte `-wal` and
        // `-shm` renamed with it, rather than sit beside the database as if it held data. Never one with anything in it
        if !merging
            && let Some(aside) = self.record.set_aside.clone().filter(|aside| aside.exists() && holds_nothing(aside))
        {
            for ending in ["-wal", "-shm", "-journal", ""] {
                let _ = std::fs::remove_file(PathBuf::from(format!("{}{ending}", aside.display())));
            }
            self.record.set_aside = None;
        }
        let at = self.world.now();
        let from = serde_json::json!({
            "folder": self.python.home.display().to_string(),
            "at": at,
            "version": self.record.python_version,
            "servers_folder": self.record.servers_folder.as_ref().map(|f| f.display().to_string()),
            "data": self.data.root().display().to_string(),
            // Archived in its own folder as the takeover's last step: Clean up has nothing left to archive
            "in_place": in_place(&self.data, &self.python.home),
        });
        set_meta(conn, META_TOOK_OVER_FROM, Some(&from.to_string())).map_err(Halt::Fail)?;
        let closed = match &kept_export {
            Some(kept) => read_meta(kept, "python_tickets_closed"),
            None => conn.query_row("SELECT value FROM meta WHERE key = 'python_tickets_closed'", [], |row| row.get::<_, String>(0)).optional().ok().flatten(),
        }
        .unwrap_or_else(|| "0".into());
        if merging {
            set_meta(conn, "python_tickets_closed", Some(&closed)).map_err(Halt::Fail)?; // the export's fact, kept here too
        }
        let version = store.conn().query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get::<_, String>(0)).unwrap_or_default();
        drop(store);
        drop(lock);
        let _ = std::fs::remove_dir_all(staging(&self.data));
        self.record.database = true;
        let folder = self.record.servers_folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default();
        self.say(match merging {
            true => format!(
                "The export is merged into this Huragok's database (schema {version}; the Python bot's open tickets came over closed: {closed}); its servers folder is {folder}"
            ),
            false => format!(
                "The export is this Huragok's database now (brought up to schema {version}; the Python bot's open tickets came over closed: {closed}); its servers folder is {folder}"
            ),
        });
        self.save()?;
        self.keep()?;
        self.point("database")
    }

    /// The name a database is set aside (or copied) under: the one kept in the journal before the rename (a kill
    /// between the two renames it there on the second run); a database made meanwhile, once the first is aside, gets a
    /// name of its own: never one over another.
    fn aside_name(&mut self) -> Result<PathBuf, Halt> {
        if let Some(aside) = self.record.set_aside.clone().filter(|aside| !aside.exists()) {
            return Ok(aside);
        }
        let mut aside = self.data.root().join(format!("{}.before-takeover-{}", service::places::DATABASE, stamp(self.world.now())));
        let mut n = 2;
        while aside.exists() || PathBuf::from(format!("{}-wal", aside.display())).exists() {
            aside = self.data.root().join(format!("{}.before-takeover-{}-{n}", service::places::DATABASE, stamp(self.world.now())));
            n += 1;
        }
        if self.record.set_aside.is_none() {
            self.record.set_aside = Some(aside.clone());
            self.save()?;
        }
        Ok(aside)
    }

    /// The host chose to merge (D49): a copy of this Huragok's database as it is kept beside it first (going back puts
    /// it back), then Python's export merged into it the way an import is (`service::transfer::merge_whole`: additive,
    /// this Huragok's own settings and secrets kept, Discord's records only into a Huragok without tickets of its own,
    /// or after the host's second yes, [`Record::discord_anyway`]),
    /// the servers Python started given this Huragok's numbers to be picked up by, its servers folder Python's, and the
    /// export itself kept beside it too. Where the export was kept.
    fn merge_in(&mut self, database: &Path, staged: &Path, made: i64) -> Result<PathBuf, Halt> {
        let kept = self.data.root().join(format!("{}.python-export-{}", service::places::DATABASE, stamp(made)));
        if self.record.merged {
            return Ok(kept);
        }
        // Killed once it was kept, before the journal said so: merged already (`merge_whole` knows it by its id)
        let source = match (staged.exists(), kept.exists()) {
            (true, _) => staged.to_path_buf(),
            (false, true) => kept.clone(),
            (false, false) => return Err(Halt::Fail(format!("the export isn't in {} any more: take over again", staged.display()))),
        };
        let staged = source.as_path();
        // 1. A copy of it as it is, kept: never deleted, and what going back puts back. Made whole before it takes its
        // name, so a file of that name is always a whole copy
        let copy = match self.record.set_aside.clone().filter(|aside| aside.exists()) {
            Some(copy) => copy,
            None => {
                let copy = self.aside_name()?;
                make_copy(database, &copy).map_err(|why| Halt::Fail(format!("couldn't keep a copy of this Huragok's database: {why}")))?;
                copy
            }
        };
        self.say(format!("A copy of this Huragok's own database as it was is kept as {} (never deleted): going back puts it back", copy.display()));
        self.point("set-aside")?;
        // 2. The export brought up to this schema, as it would be opened as the database
        drop(db::Db::open(staged).map_err(|error| Halt::Fail(format!("the export didn't open: {error}")))?);
        // 3. Merged in, as an import (known by its own id, so a second run after a kill adds nothing twice)
        let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("couldn't open this Huragok's database: {error}")))?;
        let from = format!("the Python Huragok in {}", self.python.home.display());
        let anyway = self.record.discord_anyway;
        let merged = service::transfer::merge_whole(store.conn(), staged, &format!("takeover-{made}"), &from, made, self.world.now(), anyway)
            .map_err(Halt::Fail)?;
        if !merged.before {
            for line in merged.imported.lines() {
                self.say(format!("Merged: {line}"));
            }
        }
        // 4. The servers it started, under this Huragok's numbers: the service picks them up by number and start time
        // (Python's rows have no birth: picked up by psutil's start time within 3 s once, their birth written in then)
        let export = Connection::open_with_flags(staged, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|error| Halt::Fail(error.to_string()))?;
        type Row = (i64, i64, f64, i64, Option<String>);
        let rows: Vec<Row> = export
            .prepare("SELECT server, pid, create_time, started, birth FROM server_process")
            .and_then(|mut statement| statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?.collect())
            .map_err(|error: db::rusqlite::Error| Halt::Fail(error.to_string()))?;
        drop(export);
        for (theirs, pid, create_time, started, birth) in rows {
            let Some(ours) = merged.servers.get(&theirs).copied() else { continue };
            store
                .conn()
                .execute(
                    "INSERT INTO server_process (server, pid, create_time, started, birth) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT (server) DO UPDATE SET pid = excluded.pid, create_time = excluded.create_time, started = excluded.started,
                         birth = excluded.birth",
                    db::rusqlite::params![ours, pid, create_time, started, birth],
                )
                .map_err(|error| Halt::Fail(format!("couldn't keep the servers Python started: {error}")))?;
        }
        for proc in &mut self.record.processes {
            if let Some(ours) = merged.servers.get(&proc.server) {
                proc.server = *ours;
            }
        }
        // 5. Its servers folder: the Python Huragok's, where the servers it runs are (named inside a portable folder
        // when it's in it: `name_servers_folder`)
        if let Some(folder) = self.record.servers_folder.clone() {
            let before = name_servers_folder(store.conn(), &self.data, &folder, self.world.now()).map_err(Halt::Fail)?;
            if let Some(before) = before.filter(|before| !same_place(before, &folder)) {
                self.say(format!(
                    "Its servers folder is the Python Huragok's now ({}); this Huragok's was {}: servers there aren't looked after until they're moved into it",
                    folder.display(),
                    before.display()
                ));
            }
        }
        drop(store);
        // 6. The export itself, kept beside it (Python's whole record, its history among it)
        if staged != kept {
            std::fs::rename(staged, &kept).map_err(|error| Halt::Fail(format!("couldn't keep the export: {error}")))?;
        }
        self.say(format!(
            "The Python Huragok's export is kept as {} (never deleted by itself: it holds secrets, and Clean up offers it a week after the takeover)",
            kept.display()
        ));
        self.record.merged = true;
        self.save()?;
        Ok(kept)
    }

    /// Python's history (decided 4 December 2026; `history`): its activity log brought into this
    /// Huragok's history with `meta.python_history`, in one transaction, so a run again after a kill adds nothing
    /// twice; its raw event log said, on or off, and left where it is. The Python Huragok's files are only read.
    fn history(&mut self) -> Result<(), Halt> {
        if self.record.history {
            return Ok(());
        }
        let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("couldn't open the database: {error}")))?;
        let mut unread = Vec::new();
        let said = match history::brought(store.conn()) {
            // Brought before a kill, before the journal said so
            Some(brought) => brought_said(&brought),
            None => {
                let files = self.python.log_files();
                if files.is_empty() {
                    "The Python Huragok kept no activity log to bring into this Huragok's history".to_string()
                } else {
                    let zone = self.world.zone();
                    let mut lines = Vec::new();
                    let mut read: Vec<&Path> = Vec::new();
                    for file in &files {
                        match std::fs::read(file) {
                            Ok(bytes) => {
                                lines.extend(history::parse(&String::from_utf8_lossy(&bytes), &zone));
                                read.push(file);
                            }
                            Err(error) => unread.push(format!("Couldn't read {} ({error}): its lines stay in the file only", file.display())),
                        }
                    }
                    let secrets = self.secrets(store.conn());
                    let brought = history::bring(store.conn(), &lines, &secrets, &read, &self.record.python_version, self.world.now())
                        .map_err(|why| Halt::Fail(format!("couldn't bring the Python Huragok's activity log into the history: {why}")))?;
                    brought_said(&brought)
                }
            }
        };
        drop(store);
        // Brought, the journal not yet saying so: a second run finds `meta.python_history` and adds nothing twice
        self.point("history-brought")?;
        for line in unread {
            self.say(line);
        }
        self.say(said);
        self.say(history::event_log_said(self.python.event_log().as_ref(), &self.python.home));
        self.record.history = true;
        self.save()?;
        self.keep()?;
        self.point("history")
    }

    /// The secrets the Python Huragok's lines could hold, to take out: this database's, and merged, its export's kept
    /// beside it (the Python bot's token and the stand-in key are there, D15; a merge keeps this Huragok's own).
    fn secrets(&self, conn: &Connection) -> Vec<String> {
        let mut out = service::scrub::secrets(conn);
        if self.record.merged
            && let Some(made) = self.record.exported.as_ref().map(|copy| copy.made)
            && let Ok(export) = Connection::open_with_flags(
                self.data.root().join(format!("{}.python-export-{}", service::places::DATABASE, stamp(made))),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
        {
            out.extend(service::scrub::secrets(&export));
        }
        out
    }

    fn adopt(&mut self) -> Result<(), Halt> {
        if self.record.adopted {
            return Ok(());
        }
        if self.record.phase != "rust" {
            self.record.phase = "rust".into();
            self.save()?;
            self.keep()?;
            self.point("adopting")?;
        }
        self.say("Starting this Huragok's service: it picks up the running servers by their process number and start time");
        self.world.start_rust(&self.data).map_err(|why| Halt::Fail(format!("this Huragok's service didn't start: {why}")))?;
        let mut looks = tries(ADOPT_WAIT, LOOK * 2);
        let processes = self.record.processes.clone();
        let (picked, missed, gone) = loop {
            let rows = self.world.rust_processes(&self.data).map_err(Halt::Fail)?;
            let mut picked = Vec::new();
            let mut missed = Vec::new();
            let mut gone = Vec::new();
            for proc in &processes {
                let has = rows.iter().any(|(server, pid)| *server == proc.server && *pid == Some(proc.pid));
                if has {
                    picked.push(proc.clone());
                } else if self.world.alive(python::recorded(proc.pid, proc.create_time)) {
                    missed.push(proc.clone());
                } else {
                    gone.push(proc.clone());
                }
            }
            looks -= 1;
            if missed.is_empty() || looks == 0 {
                break (picked, missed, gone);
            }
            self.world.pause(LOOK * 2);
        };
        for proc in &picked {
            self.say(format!("Picked up {} (process {}), still running", proc.name, proc.pid));
        }
        for proc in &gone {
            self.say(format!("{}'s process {} wasn't running any more: it's started as its record says", proc.name, proc.pid));
        }
        for proc in &missed {
            self.say(format!(
                "Couldn't pick up {} (process {} still runs): huragok status says what it sees",
                proc.name, proc.pid
            ));
        }
        if processes.is_empty() {
            self.say("No server was running from the Python Huragok: each is started as its record says");
        }
        self.record.adopted = true;
        self.save()?;
        self.keep()?;
        self.point("adopted")
    }

    fn items(&mut self) -> Result<(), Halt> {
        if self.record.items_done {
            return Ok(());
        }
        let places = self.world.places();
        let (found, others) = item::find(&places, &self.python.home);
        for other in others {
            self.say(format!("Left as it is: {} starts another folder's Python Huragok", other.display()));
        }
        for item in found {
            if !self.record.items.iter().any(|kept| kept.path == item.path) {
                self.record.items.push(item);
                self.save()?;
                self.point("item-kept")?;
            }
        }
        for index in 0..self.record.items.len() {
            if self.record.items[index].off {
                continue;
            }
            let item = self.record.items[index].clone();
            match item::turn_off(&item, &places, self.world.runner()) {
                Ok(lines) => {
                    for line in lines {
                        self.say(line);
                    }
                    self.record.items[index].off = true;
                    self.save()?;
                    self.point("item-off")?;
                }
                Err(why) => self.say(format!(
                    "Couldn't turn the Python Huragok's start at login off ({why}): turn it off in its window (W). Its marker keeps it from starting meanwhile"
                )),
            }
        }
        if self.record.items.is_empty() {
            self.say("The Python Huragok had no start-at-login item to turn off");
        }
        if let Some(was) = self.record.rust_start_was.clone() {
            match self.world.rust_autostart(&self.data, Some(&was)) {
                // As it's set now (on Windows an earlier copy's at boot comes back at login: decided 24 December 2026)
                Ok(now) => self.say(format!("This Huragok starts by itself {} again, as before going back", if now == "boot" { "at boot" } else { "at login" })),
                Err(why) => self.say(format!("Couldn't set this Huragok to start by itself again ({why}): `huragok autostart {was}` does")),
            }
            self.record.rust_start_was = None;
        }
        self.record.items_done = true;
        self.save()?;
        self.keep()?;
        self.point("items")
    }

    /// Taken over in place (decided 2026-12-22): the Python Huragok's files archived in its own folder, everything
    /// but its servers folder and this Huragok's own, for the host to delete by hand. The archive is named in the
    /// journal before anything moves; a run again after a kill moves what's left; an entry that won't move (a file in
    /// use) stays where it is, said, and the takeover stands. Nothing is deleted.
    fn archive(&mut self) -> Result<(), Halt> {
        if self.record.archived || !in_place(&self.data, &self.python.home) {
            return Ok(());
        }
        let home = self.python.home.clone();
        let archive = match self.record.archive.clone() {
            Some(archive) => archive,
            None => {
                let archive = archive_name(&home, self.world.now(), &self.world.zone());
                self.record.archive = Some(archive.clone());
                self.save()?;
                archive
            }
        };
        let keep = kept_in_place(&self.data, &home, self.record.servers_folder.as_deref());
        // The servers the Python Huragok started still write their console into its files, which this Huragok reads
        // until each next starts, found through Python's own record of them (D49; `service::handover::python_console`):
        // those folders stay in place until then, and Clean up offers them for the archive once none of them runs.
        // Moved now, their output went unread (Linux and macOS move a folder with files open in it; Windows refuses)
        if self.record.archive_left.is_empty() {
            let running: Vec<&crate::Proc> = self.record.processes.iter().filter(|proc| self.world.alive(python::recorded(proc.pid, proc.create_time))).collect();
            let names: Vec<String> = running.iter().map(|proc| proc.name.clone()).collect();
            let mut left = console_folders(&home, &names);
            if !names.is_empty() {
                left.insert(0, "records".to_string());
            }
            left.dedup();
            self.record.archive_left = left;
            if !self.record.archive_left.is_empty() {
                self.save()?;
            }
        }
        let left_for_now = self.record.archive_left.clone();
        let (moved, left) = match service::cleanup::archive_entries(&home, &archive, &|name| keep(name) || left_for_now.iter().any(|kept| kept == name)) {
            Ok(done) => done,
            Err(error) => {
                self.say(format!("Couldn't archive the Python Huragok's files in {} ({error}): they're left where they are", archive.display()));
                (Vec::new(), Vec::new())
            }
        };
        let when = day(self.world.now(), &self.world.zone());
        let used = self.record.servers_folder.as_deref().map(|servers| service::cleanup::used_by_servers(&home, servers)).unwrap_or_default();
        let with_them = if used.is_empty() { String::new() } else { format!(" What the servers use there ({}) stayed with them.", used.join(", ")) };
        let note = format!(
            "These are the Python Huragok's files, archived by the Rust Huragok as it took over in this folder on {when}.\n\
             Nothing was deleted. The servers folder stayed where it is, with the servers running.{with_them}\n\n\
             Delete this folder by hand once you're sure you won't go back to the Python Huragok.\n\
             To go back: `huragok takeover --undo` moves everything here back where it was and starts the Python Huragok.\n"
        );
        let note = service::scrub::kept(&note, &[]);
        if archive.is_dir() && let Err(error) = std::fs::write(archive.join(ARCHIVE_NOTE), note) {
            self.say(format!("Couldn't write the archive's note ({error})"));
        }
        if !moved.is_empty() {
            self.say(format!(
                "Archived the Python Huragok's files in {} ({}), kept for you to delete by hand: nothing was deleted, and `huragok takeover --undo` moves them back",
                archive.display(),
                moved.join(", ")
            ));
        }
        if !used.is_empty() {
            self.say(format!("Left where they are, as its servers use them: {}", used.join(", ")));
        }
        if !left.is_empty() {
            self.say(format!("Left where they are (they couldn't be archived): {}", left.join(", ")));
        }
        if !left_for_now.is_empty() {
            self.say(format!(
                "Left in place for now: {} (the servers the Python Huragok started still write their console there, and this Huragok reads it until each next starts); `huragok cleanup` offers them for the archive once they've all started again",
                left_for_now.join(", ")
            ));
        }
        self.note_archive(&archive)?;
        self.point("archive-moved")?;
        self.record.archived = true;
        self.save()?;
        self.keep()?;
        self.point("archived")
    }

    /// The archive, and what's left in place for now, in `meta.took_over_from`, where Clean up reads them.
    fn note_archive(&mut self, archive: &Path) -> Result<(), Halt> {
        if !self.data.database().exists() {
            return Ok(());
        }
        let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("couldn't open the database: {error}")))?;
        let mut from = store
            .conn()
            .query_row("SELECT value FROM meta WHERE key = ?1", [META_TOOK_OVER_FROM], |row| row.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        from["archive"] = Value::String(archive.display().to_string());
        from["left"] = serde_json::json!(self.record.archive_left);
        set_meta(store.conn(), META_TOOK_OVER_FROM, Some(&from.to_string())).map_err(Halt::Fail)
    }

    /// Going back from a takeover in place: everything in the archive moved back where it was, first, so the Python
    /// Huragok is whole again before anything of it is touched. Nothing is put over something there now (said, left in
    /// the archive); the archive's own note goes, and the archive once it's empty.
    fn unarchive(&mut self) -> Result<(), Halt> {
        let Some(archive) = self.record.archive.clone() else { return Ok(()) };
        if !archive.is_dir() {
            self.record.archive = None;
            self.record.archived = false;
            return self.save();
        }
        let home = self.python.home.clone();
        let mut names: Vec<String> = std::fs::read_dir(&archive)
            .map_err(|error| Halt::Fail(format!("couldn't read the archive {}: {error}", archive.display())))?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != ARCHIVE_NOTE)
            .collect();
        names.sort();
        let (mut back, mut stuck) = (Vec::new(), Vec::new());
        for name in names {
            let to = home.join(&name);
            if std::fs::symlink_metadata(&to).is_ok() {
                stuck.push(format!("{name} (one of that name is in {} now)", home.display()));
                continue;
            }
            match std::fs::rename(archive.join(&name), &to) {
                Ok(()) => back.push(name),
                Err(error) => stuck.push(format!("{name} ({error})")),
            }
        }
        if !back.is_empty() {
            self.say(format!("Moved the Python Huragok's files back from {} ({})", archive.display(), back.join(", ")));
        }
        if !stuck.is_empty() {
            return Err(Halt::Fail(format!(
                "couldn't move these back from the archive {}: {}. Move them back by hand, then `huragok takeover --undo` again",
                archive.display(),
                stuck.join(", ")
            )));
        }
        let _ = std::fs::remove_file(archive.join(ARCHIVE_NOTE));
        let _ = std::fs::remove_dir(&archive);
        self.record.archive = None;
        self.record.archived = false;
        self.save()?;
        self.point("unarchived")
    }

    fn done(&mut self) -> Result<(), Halt> {
        let now = self.world.now();
        self.record.state = "done".into();
        self.record.finished = Some(now);
        self.say(format!("Taken over from the Python Huragok {} in {}", self.record.python_version, self.python.home.display()));
        let back = match self.record.archive.clone().filter(|_| self.record.archived) {
            Some(archive) => going_back_in_place(&self.python.home, &archive),
            None => going_back(&self.python.home),
        };
        for line in back {
            self.say(line);
        }
        self.save()?;
        self.keep()?;
        self.point("done")?;
        let _ = std::fs::remove_file(handover::journal(&self.data));
        Ok(())
    }

    // ---- Going back --------------------------------------------------------------------------------------------------

    fn give_back(&mut self) -> Result<(), Halt> {
        if self.world.rust_running(&self.data) {
            self.say("Stopping this Huragok's service: the servers keep running");
            self.world.stop_rust(&self.data).map_err(|why| Halt::Fail(format!("this Huragok's service didn't stop: {why}")))?;
        }
        if self.record.phase != "python" {
            self.record.phase = "python".into();
            self.save()?;
        }
        self.point("undo-stopped")?;
        // Taken over in place: the Python Huragok's files back from their archive before anything of it is touched
        self.unarchive()?;
        // Merged into, and the takeover not finished: the merged one kept aside too (never deleted), the copy of it as it
        // was put back below; only a copy that checks out, never one cut short over a database that opens
        let merged_into = !self.record.database
            && self.record.choice.as_deref() == Some(Choice::Merge.word())
            && self.data.database().exists()
            && self.record.set_aside.as_ref().is_some_and(|copy| copy.exists());
        let copy_whole = match self.record.set_aside.clone().filter(|_| merged_into) {
            Some(copy) => match checks_out(&copy) {
                Ok(()) => true,
                Err(why) => {
                    let merged = if self.record.merged { ", the export merged into it" } else { ", as it was" };
                    self.say(format!(
                        "Couldn't put back the copy of this Huragok's database kept before the merge ({}): it isn't whole ({why}). \
                         The database is left in place{merged}",
                        copy.display()
                    ));
                    false
                }
            },
            None => false,
        };
        if copy_whole {
            let undone = self.data.root().join(format!("{}.merge-undone-{}", service::places::DATABASE, stamp(self.world.now())));
            if let Ok(conn) = Connection::open(self.data.database()) {
                let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            }
            for ending in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{ending}", self.data.database().display()));
                if from.exists() {
                    let to = PathBuf::from(format!("{}{ending}", undone.display()));
                    std::fs::rename(&from, &to).map_err(|error| Halt::Fail(format!("couldn't set the merged database aside: {error}")))?;
                }
            }
            self.say(format!("The database the export was merged into is kept as {} (never deleted)", undone.display()));
        }
        // Python's export in the database's place, and the journal not saying so yet (killed, or failing, between the
        // export's rename into place and the end of the database step): the export is set aside as the export it is
        // (never deleted), so this Huragok's own goes back below, or, with none before, the data folder has none again,
        // as before the takeover. Left, the export stayed the database, unmarked: this Huragok's own sat aside, unsaid
        // (the audit of 7 December 2026, F7), and with none of its own, the next takeover took the export for data of
        // its own and asked to merge it, which counts its players' visits twice
        if !self.record.database
            && self.record.choice.as_deref() != Some(Choice::Merge.word())
            && let Some(made) = self.record.exported.as_ref().map(|copy| copy.made)
            && self.data.database().exists()
            && is_export(&self.data.database(), made)
        {
            let kept = untaken(self.data.root().join(format!("{}.python-export-{}", service::places::DATABASE, stamp(made))));
            for ending in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{ending}", self.data.database().display()));
                if from.exists() {
                    let to = PathBuf::from(format!("{}{ending}", kept.display()));
                    std::fs::rename(&from, &to).map_err(|error| Halt::Fail(format!("couldn't set the Python Huragok's export aside: {error}")))?;
                }
            }
            self.say(format!("The Python Huragok's export, put in this Huragok's database's place, is kept as {} (never deleted)", kept.display()));
        }
        // Nothing replaced a database set aside: put back
        if !self.record.database
            && let Some(aside) = self.record.set_aside.clone()
            && aside.exists()
            && !self.data.database().exists()
        {
            for ending in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{ending}", aside.display()));
                if from.exists() {
                    let _ = std::fs::rename(&from, PathBuf::from(format!("{}{ending}", self.data.database().display())));
                }
            }
            self.say("This Huragok's own database is back in place, as before");
            self.record.set_aside = None;
            self.save()?;
        }
        let _ = std::fs::remove_dir_all(staging(&self.data));
        // This Huragok's own start by itself off: on Linux and macOS it has the Python item's name, and the two must
        // never start together
        if self.record.database {
            match self.world.rust_autostart(&self.data, None) {
                Ok(now) if now != "off" => match self.world.rust_autostart(&self.data, Some("off")) {
                    Ok(_) => {
                        self.say(format!("This Huragok no longer starts by itself (it was {now}); taking over again puts that back"));
                        self.record.rust_start_was = Some(now);
                        self.save()?;
                    }
                    Err(why) => self.say(format!("Couldn't turn this Huragok's start by itself off ({why}): `huragok autostart off` does")),
                },
                Ok(_) => {}
                Err(why) => self.say(format!("Couldn't read whether this Huragok starts by itself ({why})")),
            }
        }
        self.point("undo-autostart")?;
        let places = self.world.places();
        for index in 0..self.record.items.len() {
            if !self.record.items[index].off {
                continue;
            }
            let item = self.record.items[index].clone();
            match item::turn_on(&item, &places, self.world.runner()) {
                Ok(lines) => {
                    for line in lines {
                        self.say(line);
                    }
                    self.record.items[index].off = false;
                    self.save()?;
                }
                Err(why) => self.say(format!("Couldn't put the Python Huragok's start at login back: {why}")),
            }
        }
        self.point("undo-item")?;
        if self.record.database && self.data.database().exists() {
            let store = Store::open(&self.data, false).map_err(|error| Halt::Fail(format!("couldn't open the database: {error}")))?;
            set_meta(store.conn(), META_TOOK_OVER_FROM, None).map_err(Halt::Fail)?;
            let mut back = self.record.clone();
            back.state = HANDED_BACK.into();
            set_meta(store.conn(), META_TAKEOVER, Some(&serde_json::to_string(&back).unwrap_or_default())).map_err(Halt::Fail)?;
            drop(store);
            self.say("This Huragok's database says the servers went back to the Python Huragok: it doesn't start until a takeover runs again");
        }
        self.point("undo-database")?;
        if self.record.database && self.data.database().exists() {
            self.hand_servers_back()?;
        }
        self.point("undo-records")?;
        if let Some(Some(theirs)) = handover::marker_data(&self.python.home)
            && (theirs.as_os_str().is_empty() || same_place(&plain(&theirs), self.data.root()))
        {
            std::fs::remove_file(handover::marker(&self.python.home))
                .map_err(|error| Halt::Fail(format!("couldn't remove the Python Huragok's marker: {error}")))?;
            self.say(format!("Removed the marker ({}): the Python Huragok starts there again", handover::marker(&self.python.home).display()));
        }
        self.record.marker = false;
        self.save()?;
        self.point("undo-marker")?;
        let mut failed = None;
        if self.record.start_python {
            match self.world.python_lock(&self.python) {
                Lock::Running { pid, .. } => self.say(format!("The Python Huragok runs (process {pid})")),
                _ => {
                    self.say("Starting the Python Huragok: it picks the running servers up");
                    match self.world.start_python(&self.python, &self.record.items) {
                        Ok(()) => {
                            let mut looks = tries(PYTHON_START_WAIT, LOOK);
                            loop {
                                if let Some(pid) = self.world.python_lock(&self.python).running() {
                                    self.say(format!("The Python Huragok runs again (process {pid})"));
                                    break;
                                }
                                looks -= 1;
                                if looks == 0 {
                                    failed = Some(format!("the Python Huragok didn't start within 90 s: start it yourself ({} in {})", launcher(), self.python.home.display()));
                                    break;
                                }
                                self.world.pause(LOOK);
                            }
                        }
                        Err(why) => failed = Some(format!("the Python Huragok didn't start ({why}): start it yourself ({} in {})", launcher(), self.python.home.display())),
                    }
                }
            }
        }
        self.point("undo-started")?;
        let now = self.world.now();
        self.record.state = HANDED_BACK.into();
        self.record.undone = Some(now);
        if let Some(why) = &failed {
            self.say(format!("Couldn't: {why}"));
        }
        self.save()?;
        self.keep()?;
        let _ = std::fs::remove_file(handover::journal(&self.data));
        // Nothing is under way any more: the database in place lets the updater go, whether or not the database step
        // ran (`keep` writes only into a database the takeover made its own, so one given back before that step kept the
        // hold for good, and no update ever installed: the audit of 7 December 2026, F3)
        let_updates_go(&self.data);
        // Taken over in place: this Huragok's own files stay in the Python folder, said with what to do with them (the
        // switch's rehearsal, 2026-12-23: going back said nothing of them)
        if failed.is_none() && in_place(&self.data, &self.python.home) {
            self.say(format!(
                "This Huragok's own files stay in {}: its program and its data ({}), and its claim on the servers folder. \
                 Taking over again uses them (`huragok takeover`); `huragok uninstall` from that program removes the program \
                 and, asked first, the data (the claim lapses with them)",
                self.python.home.display(),
                self.data.root().display()
            ));
        }
        match failed {
            Some(why) => Err(Halt::Fail(why)),
            None => Ok(()),
        }
    }
}

/// The data folder, made if need be, only this user's to read (`places::private_folder`, as opening the database makes
/// it: 0700 on Linux and macOS, an access list of this user's and SYSTEM's alone on Windows), before anything goes into
/// it: the exports the takeover asks the Python Huragok for hold the bot's token and the stand-in key (D15), and Python
/// writes them there. A folder the takeover made was left at the umask's mode until the database step opened the
/// database, for good if killed before it (the audit of 7 December 2026, F8); on Windows a data folder outside the
/// user's own folders kept its drive's list, every account let in (H3).
fn private(data: &DataFolder) -> std::io::Result<()> {
    std::fs::create_dir_all(data.root())?;
    service::places::private_folder(data.root())
}

/// The updater let go on the database in place (`updates::notes::unhold`), once the journal is gone.
fn let_updates_go(data: &DataFolder) {
    if data.database().exists()
        && let Ok(store) = Store::open(data, false)
    {
        let _ = updates::notes::unhold(store.conn());
    }
}

impl Run<'_> {
    /// The servers this Huragok started while it ran (a crashed one, a daily restart), put into the Python Huragok's
    /// own record of the servers it started (`records/running-servers.json`, pointing at the console file each still
    /// writes), so it picks them up as its own: otherwise it would see them as started some other way, and never
    /// restart one. The servers it started itself are there already, as it left them.
    fn hand_servers_back(&mut self) -> Result<(), Halt> {
        let conn = Connection::open_with_flags(self.data.database(), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| Halt::Fail(format!("couldn't read the database: {error}")))?;
        type Row = (i64, String, u32, f64, Option<String>);
        let rows: Vec<Row> = conn
            .prepare("SELECT p.server, s.name, p.pid, p.create_time, p.birth FROM server_process p JOIN servers s ON s.id = p.server ORDER BY s.name")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? as u32, row.get(3)?, row.get(4)?)))?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error| Halt::Fail(format!("couldn't read the servers' processes: {error}")))?;
        drop(conn);
        let path = self.python.records().join("running-servers.json");
        let mut record: serde_json::Map<String, Value> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        let mut handed = Vec::new();
        for (server, name, pid, created, birth) in rows {
            // This Huragok's row: by its birth (Python's own record below has none)
            let ours = process::Process { birth: birth.as_deref().and_then(process::Birth::parse), ..python::recorded(pid, created) };
            if !self.world.alive(ours) {
                continue;
            }
            let theirs = record.get(&name).and_then(|entry| Some((entry.get("pid")?.as_u64()? as u32, entry.get("create_time")?.as_f64()?)));
            match theirs {
                Some((their_pid, _)) if their_pid == pid => continue,
                Some((their_pid, their_time)) if self.world.alive(python::recorded(their_pid, their_time)) => {
                    self.say(format!("{name}: the Python Huragok's record names another running process ({their_pid}): left as it is"));
                    continue;
                }
                _ => {}
            }
            let console = self.data.console_log(server).display().to_string();
            record.insert(name.clone(), serde_json::json!({"pid": pid, "create_time": created, "console": console}));
            handed.push(format!("{name} (process {pid})"));
        }
        if handed.is_empty() {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&Value::Object(record)).unwrap_or_default();
        handover::write_whole(&path, text.as_bytes()).map_err(|error| Halt::Fail(format!("couldn't write {}: {error}", path.display())))?;
        self.say(format!(
            "The servers this Huragok started go back to the Python Huragok as its own: {}",
            handed.join(", ")
        ));
        Ok(())
    }
}

/// The archive's own note, in the archive.
const ARCHIVE_NOTE: &str = "ARCHIVED-BY-HURAGOK.txt";

/// Whether a takeover into `data` is in place: this Huragok's data folder is in the Python Huragok's own folder (a
/// portable install made there, decided 2026-12-22: the install pointed at an old Huragok folder builds it as
/// portable by itself). Its last step archives the Python files in that folder.
pub fn in_place(data: &DataFolder, python: &Path) -> bool {
    let (root, home) = (plain(data.root()), plain(python));
    root != home && root.starts_with(&home)
}

/// A day as the host reads it: this computer's own (`zone`), as `2026-12-24`. A takeover's archive made at 17:01 on 24
/// December was named by the UTC day, the 25th (the hands-on takeover test, 24 December 2026).
fn day(at: i64, zone: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_second(at).map(|t| t.to_zoned_datetime(zone.clone()).strftime("%Y-%m-%d").to_string()).unwrap_or_else(|_| at.to_string())
}

/// Where a takeover in place archives the Python files: `python-archive-<YYYY-MM-DD>` in its folder, the day this
/// computer's own (`zone`), `-2`, `-3`… when that's taken.
fn archive_name(home: &Path, now: i64, zone: &jiff::tz::TimeZone) -> PathBuf {
    let day = day(now, zone);
    let mut name = home.join(format!("python-archive-{day}"));
    let mut n = 2;
    while std::fs::symlink_metadata(&name).is_ok() {
        name = home.join(format!("python-archive-{day}-{n}"));
        n += 1;
    }
    name
}

/// What stays in the Python folder as a takeover in place archives it: its servers folder (the servers run on where
/// they are), what its servers use there ([`service::cleanup::used_by_servers`]: `game`, a shared `bans.json`), this
/// Huragok's own files (its program and the copies an update keeps beside it, the Mac's app, its data folder, a servers
/// folder of its own) and an archive made before.
fn kept_in_place(data: &DataFolder, home: &Path, servers: Option<&Path>) -> impl Fn(&str) -> bool + use<> {
    let top = |path: &Path| plain(path).strip_prefix(plain(home)).ok().and_then(|inside| inside.components().next()).map(|part| part.as_os_str().to_string_lossy().into_owned());
    let mut kept: Vec<String> = [Some(data.root().to_path_buf()), servers.map(Path::to_path_buf)].into_iter().flatten().filter_map(|path| top(&path)).collect();
    let program = install::layout::program_name(install::entry::System::this());
    for ending in ["", ".old", ".new", ".failed"] {
        kept.push(format!("{program}{ending}"));
        // The Mac's app is put in whole, the one before kept whole beside it (decided 26 December 2026)
        kept.push(format!("Huragok.app{ending}"));
    }
    kept.extend(["Huragok.app".to_string(), "huragok-servers".to_string(), service::places::PORTABLE_DATA.to_string()]);
    // What the servers use there (the Python version's game files beside SERVERS, a ban list shared at its top): moved,
    // it went from under them (the switch's rehearsal, 2026-12-23: a running server's shared ban list)
    if let Some(servers) = servers {
        kept.extend(service::cleanup::used_by_servers(home, servers));
    }
    move |name: &str| {
        let same = |kept: &String| if cfg!(windows) { kept.eq_ignore_ascii_case(name) } else { kept == name };
        kept.iter().any(same) || name.starts_with("python-archive-")
    }
}

/// The folders in the Python Huragok's folder (by their name there) holding the console files its own record gives the
/// servers `names` (`records/running-servers.json`'s `console`, `logs/console-<slug>.log` as it writes them).
fn console_folders(home: &Path, names: &[String]) -> Vec<String> {
    let Some(record) = std::fs::read_to_string(home.join("records").join("running-servers.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in names {
        let Some(console) = record.get(name).and_then(|entry| entry.get("console")).and_then(Value::as_str) else { continue };
        let console = Path::new(console.trim());
        let path = if console.is_relative() { home.join(console) } else { console.to_path_buf() };
        if let Ok(inside) = plain(&path).strip_prefix(plain(home))
            && inside.components().count() > 1
            && let Some(top) = inside.components().next()
        {
            let top = top.as_os_str().to_string_lossy().into_owned();
            if !out.contains(&top) {
                out.push(top);
            }
        }
    }
    out
}

/// The Python Huragok a takeover's record names: its folder as it is, or, once its files are archived in it (a
/// takeover in place), the folder as the record has it, its files moved back before anything reads them.
fn python_of(record: &crate::Record) -> Result<Python, String> {
    match Python::open(&record.python) {
        Ok(python) => Ok(python),
        Err(_) if record.archive.as_ref().is_some_and(|archive| archive.is_dir()) => Ok(Python { home: plain(&record.python), interpreter: None }),
        Err(why) => Err(why),
    }
}

/// How to go back to the Python Huragok, as the window and the log say it.
pub fn going_back(python: &Path) -> Vec<String> {
    vec![
        "To go back to the Python Huragok: `huragok takeover --undo` (it stops this Huragok, its servers left running, and starts the Python Huragok again)".into(),
        format!(
            "By hand: `huragok autostart off` and `huragok stop`, delete {}, then start the Python Huragok ({} in {})",
            handover::marker(python).display(),
            launcher(),
            python.display()
        ),
    ]
}

/// How to go back from a takeover in place, its files archived in its folder.
fn going_back_in_place(python: &Path, archive: &Path) -> Vec<String> {
    vec![
        "To go back to the Python Huragok: `huragok takeover --undo` (it moves its files back from their archive, stops this Huragok, its servers left running, and starts the Python Huragok again)".into(),
        format!(
            "By hand: `huragok autostart off` and `huragok stop`, move everything in {} back into {}, delete {}, then start the Python Huragok ({})",
            archive.display(),
            python.display(),
            handover::marker(python).display(),
            launcher()
        ),
    ]
}

/// A copy of the database at `from` kept at `copy` as the data folder's copies before a migration are (`db`'s): `VACUUM
/// INTO` a file of this process's own beside it, checked whole ([`checks_out`]), then renamed. Made straight at its
/// name, a copy cut short (a kill, a full disk, an I/O error: an interrupted `VACUUM INTO` leaves its file behind, at 0
/// bytes) was taken for the copy, and going back put it over the database (the audit of 7 December 2026, F4). One that
/// fails is removed; a `.making` file a kill leaves is offered by Clean up.
fn make_copy(from: &Path, copy: &Path) -> Result<(), String> {
    let name = copy.file_name().unwrap_or_default().to_string_lossy();
    let making = copy.with_file_name(format!(".{name}.{}.making", std::process::id()));
    let _ = std::fs::remove_file(&making); // this process's own, left by a run before with its number
    let made = Connection::open(from)
        .and_then(|conn| conn.execute("VACUUM INTO ?1", [making.display().to_string()]))
        .map_err(|error| error.to_string())
        .and_then(|_| checks_out(&making))
        .and_then(|()| std::fs::rename(&making, copy).map_err(|error| error.to_string()));
    if made.is_err() {
        let _ = std::fs::remove_file(&making);
    }
    made
}

/// Whether a copy of a database is whole: it has a schema this Huragok reads (an empty file has none) and SQLite's
/// integrity check passes. Why not, when it isn't.
fn checks_out(path: &Path) -> Result<(), String> {
    match db::schema_of(path) {
        Ok(schema) if (1..=db::SCHEMA_VERSION).contains(&schema) => {}
        Ok(0) => return Err("it holds no database".into()),
        Ok(schema) => return Err(format!("it's at schema {schema}, which this Huragok doesn't read")),
        Err(error) => return Err(error.to_string()),
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|error| error.to_string())?;
    let integrity: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(|error| error.to_string())?;
    if integrity == "ok" { Ok(()) } else { Err(integrity) }
}

/// Removes an export file and what its writer leaves beside it.
fn clear_export(path: &Path) {
    let _ = std::fs::remove_file(path);
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().map(|name| name.to_string_lossy().into_owned())) else { return };
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let other = entry.file_name().to_string_lossy().into_owned();
            if other.starts_with(&format!(".{name}.")) || other == format!("{name}-wal") || other == format!("{name}-shm") || other == format!("{name}-journal") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn halted(run: &mut Run<'_>, halt: Halt) -> Stopped {
    match halt {
        Halt::Died(at) => Stopped::Died(at),
        Halt::Refuse(why) => {
            run.say(format!("Couldn't take over: {why}"));
            run.data.note_startup(&format!("HRGK takeover refused: {why}"));
            let _ = std::fs::remove_dir_all(staging(&run.data));
            let _ = std::fs::remove_file(handover::journal(&run.data));
            let_updates_go(&run.data);
            Stopped::Refused(why)
        }
        Halt::Fail(why) => {
            run.say(format!("Couldn't take over: {why}. Putting everything back as it was"));
            run.data.note_startup(&format!("HRGK takeover failed: {why}"));
            run.record.state = "undoing".into();
            run.record.start_python = run.record.was_running;
            if run.save().is_err() {
                return Stopped::Failed(format!("{why}; and the journal couldn't be written to put things back: `huragok takeover --undo`"));
            }
            match run.give_back() {
                Ok(()) => Stopped::Failed(format!("{why}. Everything was put back as it was")),
                Err(Halt::Died(at)) => Stopped::Died(at),
                Err(Halt::Refuse(more) | Halt::Fail(more)) => Stopped::Failed(format!(
                    "{why}; putting things back stopped too ({more}): `huragok takeover --undo` finishes it"
                )),
            }
        }
    }
}

/// Takes over from the Python Huragok in `folder` (the journal's, when a takeover stopped half way is finished; then
/// `folder` may be left out). The host has said yes before this is called.
pub fn take_over(data: &DataFolder, folder: Option<&Path>, world: &mut dyn World) -> Result<Record, Stopped> {
    take_over_with(data, folder, world, None)
}

/// [`take_over`], with the host's answer for a database this Huragok has of its own (D49): merge Python's export into
/// it, or set it aside. Without an answer where one is needed, nothing is changed and the question is said. Merging,
/// the Python bot's Discord records stay out when this Huragok has Discord tickets of its own
/// ([`take_over_answered`] brings them after the host's second yes).
pub fn take_over_with(data: &DataFolder, folder: Option<&Path>, world: &mut dyn World, choice: Option<Choice>) -> Result<Record, Stopped> {
    take_over_answered(data, folder, world, crate::Answers { choice, discord_anyway: false })
}

/// [`take_over_with`], with every answer the host gave: merging into a database with Discord tickets of its own, the
/// Python bot's Discord records come too when `discord_anyway` (said yes to twice, D26's pattern; decided
/// 2026-12-03). A takeover stopped half way keeps the answers it was given (its journal); a yes given to finish one
/// whose database step hasn't run is taken too.
pub fn take_over_answered(data: &DataFolder, folder: Option<&Path>, world: &mut dyn World, answers: crate::Answers) -> Result<Record, Stopped> {
    let crate::Answers { choice, discord_anyway } = answers;
    let journal = read_journal(data).map_err(Stopped::Refused)?;
    let mut record = match journal {
        Some(record) if record.state == "undoing" => {
            return Err(Stopped::Refused("giving the servers back to the Python Huragok is under way: `huragok takeover --undo` finishes it".into()));
        }
        Some(record) => {
            if let Some(folder) = folder
                && !same_place(&plain(folder), &plain(&record.python))
            {
                return Err(Stopped::Refused(format!(
                    "a takeover from another Python Huragok ({}) is under way: finish it (`huragok takeover`) or undo it first",
                    record.python.display()
                )));
            }
            // Stopped before its database step with its choice not made yet: asked now (D49)
            if record.choice.is_none()
                && choice.is_none()
                && !record.database
                && data.database().exists()
                && read_meta(&data.database(), "exported_from").is_none()
                && let Some(own) = own_data(&data.database())
            {
                return Err(Stopped::Refused(format!("{}. Nothing more was changed", ask_about(&own))));
            }
            world.say(&format!("Finishing the takeover from {} that stopped half way", record.python.display()));
            record
        }
        None => {
            let Some(folder) = folder else {
                return Err(Stopped::Refused("name the Python Huragok's folder: `huragok takeover <folder>`".into()));
            };
            let plan = look(data, folder, world).map_err(Stopped::Refused)?;
            if let Some(at) = plan.done {
                world.say(&format!("Already taken over from {} on {}: nothing to do", plan.python.display(), when(at)));
                return Ok(last_takeover(data).unwrap_or_default());
            }
            if let Some(why) = plan.refused {
                data.note_startup(&format!("HRGK takeover refused: {why}"));
                return Err(Stopped::Refused(format!("{why}. Nothing was changed")));
            }
            if let Some(question) = plan.asks.as_ref().filter(|_| choice.is_none()) {
                // Never without the host's answer (D49)
                return Err(Stopped::Refused(format!("{question}. Nothing was changed")));
            }
            if world.rust_running(data) {
                world.say("Stopping this Huragok's service first: its servers keep running");
                world.stop_rust(data).map_err(|why| Stopped::Refused(format!("this Huragok's service didn't stop ({why}): nothing was changed")))?;
            }
            Record {
                python: plan.python.clone(),
                python_version: plan.version.clone(),
                rust_version: env!("CARGO_PKG_VERSION").into(),
                data: data.root().to_path_buf(),
                state: "taking".into(),
                phase: "python".into(),
                started: world.now(),
                was_running: plan.running.is_some(),
                choice: plan.asks.as_ref().and(choice).map(|choice| choice.word().to_string()),
                discord_anyway: discord_anyway && plan.discord_asks.is_some() && choice == Some(Choice::Merge),
                ..Record::default()
            }
        }
    };
    if record.choice.is_none()
        && !record.database
        && let Some(choice) = choice
        && data.database().exists()
        && own_data(&data.database()).is_some()
    {
        record.choice = Some(choice.word().to_string());
    }
    // The second yes, given to finish a takeover whose merge hasn't run yet
    if discord_anyway && !record.merged && !record.database && record.choice.as_deref() == Some(Choice::Merge.word()) {
        record.discord_anyway = true;
    }
    let mut python = python_of(&record).map_err(Stopped::Refused)?;
    python.interpreter = interpreter();
    let mut run = Run { data: data.clone(), python, world, record };
    if run.record.lines.is_empty() {
        let found = format!("Taking over from the Python Huragok {} in {}", run.record.python_version, run.record.python.display());
        run.say(found);
    }
    if let Err(error) = private(data) {
        run.say(format!("Couldn't make the data folder {} only this user's to read ({error})", data.root().display()));
    }
    let started = run.save().and_then(|()| {
        if run.data.database().exists()
            && let Ok(store) = Store::open(&run.data, false)
        {
            let _ = updates::notes::hold(store.conn(), HELD_FOR);
        }
        run.point("journal")
    });
    match started.and_then(|()| run.take()) {
        Ok(()) => Ok(run.record),
        Err(halt) => Err(halted(&mut run, halt)),
    }
}

/// Gives the servers back to the Python Huragok: undoes the takeover this data folder's journal or database names
/// (one stopped half way, or one done), and starts the Python Huragok.
pub fn undo(data: &DataFolder, world: &mut dyn World) -> Result<Record, Stopped> {
    let mut record = match read_journal(data).map_err(Stopped::Refused)? {
        Some(record) => record,
        None => match last_takeover(data) {
            Some(record) if record.state == "done" => record,
            Some(record) if record.state == HANDED_BACK => {
                world.say(&format!(
                    "The servers went back to the Python Huragok in {} on {} already: nothing to undo",
                    record.python.display(),
                    when(record.undone.unwrap_or(record.started))
                ));
                return Ok(record);
            }
            _ => return Err(Stopped::Refused("there's no takeover from the Python Huragok to undo here".into())),
        },
    };
    if record.state != "undoing" {
        record.state = "undoing".into();
        record.start_python = true;
        let line = format!("Giving the servers back to the Python Huragok in {}", record.python.display());
        world.say(&line);
        record.lines.push(Line { at: world.now(), text: line });
    }
    let mut python = python_of(&record).map_err(|why| Stopped::Refused(format!("{why}: the Python Huragok can't be given the servers back")))?;
    python.interpreter = interpreter();
    let mut run = Run { data: data.clone(), python, world, record };
    let gone = run.save().and_then(|()| {
        if run.data.database().exists()
            && let Ok(store) = Store::open(&run.data, false)
        {
            let _ = updates::notes::hold(store.conn(), HELD_FOR);
        }
        run.point("undo-journal")
    });
    match gone.and_then(|()| run.give_back()) {
        Ok(()) => Ok(run.record),
        Err(Halt::Died(at)) => Err(Stopped::Died(at)),
        Err(Halt::Refuse(why) | Halt::Fail(why)) => Err(Stopped::Failed(why)),
    }
}

/// The Python that runs the Python Huragok's commands, when it isn't its own `engine/.venv`'s (`HURAGOK_PYTHON`: a
/// test's, or a host whose venv is elsewhere).
fn interpreter() -> Option<PathBuf> {
    std::env::var_os("HURAGOK_PYTHON").filter(|value| !value.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_is_named_by_this_computers_own_day() {
        // The hands-on takeover test's (24 December 2026): made at 17:01 local time on the 24th, it was named the 25th
        let at = 1_798_160_460; // 2026-12-25 01:01 UTC
        let west = jiff::tz::TimeZone::fixed(jiff::tz::offset(-8));
        let home = std::env::temp_dir().join(format!("huragok-archive-name-{}", std::process::id()));
        assert_eq!(archive_name(&home, at, &west), home.join("python-archive-2026-12-24"));
        assert_eq!(archive_name(&home, at, &jiff::tz::TimeZone::UTC), home.join("python-archive-2026-12-25"));
        assert_eq!(day(at, &jiff::tz::TimeZone::fixed(jiff::tz::offset(9))), "2026-12-25");
    }

    /// The Mac audit of 26 December 2026: the Mac's app is put in whole, the one before kept whole beside it
    /// (`Huragok.app.old`). A takeover in place archives the Python Huragok's files and leaves this Huragok's own,
    /// the app kept beside it included.
    #[test]
    fn a_takeover_in_place_leaves_the_macs_app_and_the_one_kept_beside_it() {
        let home = std::env::temp_dir().join(format!("huragok-kept-in-place-{}", std::process::id()));
        let keep = kept_in_place(&DataFolder::new(&home.join(service::places::PORTABLE_DATA)), &home, None);
        for name in ["Huragok.app", "Huragok.app.old", "Huragok.app.new", "Huragok.app.failed", service::places::PORTABLE_DATA, "huragok-servers"] {
            assert!(keep(name), "{name}");
        }
        for name in ["start.sh", "engine", "settings.toml", "Huragok.app.zip"] {
            assert!(!keep(name), "{name}");
        }
    }
}
