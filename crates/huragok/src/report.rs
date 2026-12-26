//! `huragok report` (X4, 01's principle 6: everything Huragok does on a machine we can't see lands in `report`): one
//! text file the host can send when something's wrong, written whether or not Huragok runs or its database opens. It
//! holds the versions (Huragok's, the system's, the database's, each server program's), the status (the running
//! service's, or why there's none), the warnings raised now, the newest self-test, what `huragok takeover --check` says
//! of a Python Huragok here (read only, as the check reads), the startup log's end and the events (the last 7 days,
//! and the problems of the last 30).
//!
//! **Never a secret, never a player's address** (the Python version's `report` took the passwords, tokens and keys out
//! of the settings files and left the database, discord.toml and the ban lists out): nothing is read from the
//! `secrets` table but to take each one out wherever it shows; a webhook's address, a bot token's shape and a
//! `password = …` line are taken out too; and every IP address but this machine's own (`127.0.0.1`, `0.0.0.0`,
//! `::1`) is. No server's output, no chat, no event's data (its JSON) goes in: only the events' own lines.
//!
//! **Nor what names this computer or its account** (decided 24 December 2026, `process::private`): the profile
//! folder, the account's name and the computer's name have their placeholders in their place (`%USERPROFILE%`,
//! `%USERNAME%`, `%COMPUTERNAME%`; `$HOME`, `$USER`, `$HOSTNAME`), wherever they show.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use db::rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use service::ipc::{self, Request};
use service::places::DataFolder;
// The scrubber is the service's, shared with the takeover (the Python version's activity log brought over)
use service::scrub::scrub;

/// Events from this many days go in whole…
const EVENT_DAYS: i64 = 7;
/// …and warnings and errors from this many.
const PROBLEM_DAYS: i64 = 30;
/// Events at most (the newest kept).
const EVENTS_MOST: usize = 20_000;
/// The startup log's lines at most (its end).
const STARTUP_LINES: usize = 200;

/// The report's file name for a report written at `now`, in this computer's own time as the self-test's is.
pub fn file_name(now: jiff::Timestamp) -> String {
    format!("huragok-report-{}.txt", now.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y%m%d-%H%M%S"))
}

/// The database, read only; `None` with why when it won't open.
fn open(data: &DataFolder) -> Result<Connection, String> {
    let path = data.database();
    if !path.is_file() {
        return Err(format!("there's no database at {}", path.display()));
    }
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|e| format!("it won't open: {e}"))?;
    conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).map_err(|e| format!("it won't open: {e}"))?;
    Ok(conn)
}

/// A time as the report says every time: this computer's own, its zone said (`2026-12-23 07:40:09 PST`), as the
/// self-test's are. It mixed UTC with the self-test's local times (the switch's rehearsal, 2026-12-23).
pub(crate) fn local(at: jiff::Timestamp) -> String {
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M:%S %Z").to_string()
}

fn when(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds).map(local).unwrap_or_else(|_| seconds.to_string())
}

/// A startup log line (its time written in UTC: `2026-12-23 15:39:56 UTC  …`) with its time as the report says times.
fn startup_line(line: &str) -> String {
    let at = line
        .get(..19)
        .filter(|_| line[19..].starts_with(" UTC"))
        .and_then(|stamp| format!("{}Z", stamp.replacen(' ', "T", 1)).parse::<jiff::Timestamp>().ok());
    match at {
        Some(at) => format!("{}{}", local(at), &line[23..]),
        None => line.to_string(),
    }
}

/// A data folder named with `--data` (the check kit's, say): neither the installed one nor a portable copy's.
fn named_with_data(data: &DataFolder) -> bool {
    use service::places;
    let root = places::plain(data.root());
    let installed = places::plain(&places::resolve(&places::default_data()));
    !places::same_place(&root, &installed) && root.file_name().is_none_or(|name| name != places::PORTABLE_DATA)
}

/// The status as `huragok status` says it; for a data folder named with `--data` holding no servers (on purpose: the
/// check kit's), never "add one on the Servers page" (the switch's rehearsal, 2026-12-23).
fn status_said(status: &service::ipc::Status, data: &DataFolder) -> String {
    let text = crate::status_text(status);
    if !status.rows.is_empty() || !named_with_data(data) {
        return text;
    }
    text.replacen(lore::NO_SERVERS_YET, "no servers in its servers folder (a data folder of its own, named with --data)", 1)
}

/// The report's text (its secrets and addresses not yet taken out). `python`: what `huragok takeover --check` says
/// here ([`crate::takeover::look_said`]), given so a test never looks at the computer it runs on.
pub fn write_text(data: &DataFolder, now: jiff::Timestamp, python: &str) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut secrets = Vec::new();
    let _ = writeln!(text, "Huragok {} report, written {}", env!("CARGO_PKG_VERSION"), local(now));
    let _ = writeln!(text, "No secret is in this file, nor any player's address: each is taken out wherever it shows.");
    let marks = process::private::System::HERE.placeholders();
    let _ = writeln!(
        text,
        "Nor this computer's name or its account's: {}, {} and {} stand in for the profile folder, the account and the computer.",
        marks.profile, marks.user, marks.computer
    );
    let _ = writeln!(text, "Data folder: {}\n", data.root().display());
    let _ = writeln!(text, "== Versions");
    let _ = writeln!(text, "huragok   {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(text, "system    {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let db = open(data);
    match &db {
        Ok(conn) => {
            secrets = service::scrub::secrets(conn);
            let schema: String = conn.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get(0)).unwrap_or_default();
            let size = std::fs::metadata(data.database()).map(|m| m.len()).unwrap_or(0);
            let _ = writeln!(text, "database  schema {schema} ({})", service::cleanup::shown_size(size));
            if let Ok(mut statement) = conn.prepare("SELECT version, installed, proven FROM installs ORDER BY installed DESC LIMIT 10") {
                for (version, installed, proven) in statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?))).into_iter().flatten().flatten() {
                    let proven = proven.map_or_else(|| "not proven yet".to_owned(), |p| format!("proven {}", when(p)));
                    let _ = writeln!(text, "install   {version}: first started {}, {proven}", when(installed));
                }
            }
            if let Ok(mut statement) = conn.prepare("SELECT substr(sha256, 1, 12), COALESCE(version, ''), COALESCE(says, '') FROM program_releases") {
                for (sha, version, says) in statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).into_iter().flatten().flatten() {
                    let _ = writeln!(text, "program   {sha}…: {version} (says {says})");
                }
            }
            let imported: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = 'imports'", [], |r| r.get(0)).optional().ok().flatten();
            if let Some(imported) = imported {
                let _ = writeln!(text, "imports   {imported}");
            }
        }
        Err(why) => {
            let _ = writeln!(text, "database  couldn't be read: {why}");
        }
    }
    // The running service's own status, never started for this: asked once, for the Mac's section and the status's
    let asked = ipc::ask(data, &Request::Status, std::time::Duration::from_secs(10));
    let mac = this_mac(asked.as_ref().ok().and_then(|reply| reply.status.as_ref()).map(|status| status.pid));
    if !mac.is_empty() {
        let _ = writeln!(text, "\n== This Mac (its own settings, read only)");
        for line in mac {
            let _ = writeln!(text, "{line}");
        }
    }
    let _ = writeln!(text, "\n== Status");
    match asked {
        Ok(reply) => match reply.status {
            Some(status) => text.push_str(&status_said(&status, data)),
            None => {
                let _ = writeln!(text, "the service answered without a status: {}", reply.message);
            }
        },
        Err(why) => {
            let held = service::lock::held(data);
            let _ = writeln!(text, "{}", if held { format!("Huragok holds this data folder but isn't answering ({why})") } else { "Huragok isn't running".to_owned() });
        }
    }
    if let Ok(conn) = &db {
        let _ = writeln!(text, "\n== Servers");
        if let Ok(mut statement) = conn.prepare("SELECT id, name, slug, folder, gone FROM servers ORDER BY id") {
            for (id, name, slug, folder, gone) in statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<i64>>(4)?))).into_iter().flatten().flatten() {
                let gone = gone.map(|g| format!(", its folder went {}", when(g))).unwrap_or_default();
                let _ = writeln!(text, "#{id} {name} ({slug}) in {folder}{gone}");
            }
        }
        let _ = writeln!(text, "\n== Warnings raised now");
        if let Ok(mut statement) = conn.prepare("SELECT s.name, w.id, w.text, w.since FROM warnings w JOIN servers s ON s.id = w.server ORDER BY s.name, w.id") {
            let rows: Vec<(String, String, String, i64)> = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).into_iter().flatten().flatten().collect();
            if rows.is_empty() {
                let _ = writeln!(text, "none");
            }
            for (server, id, said, since) in rows {
                let _ = writeln!(text, "{server}: {id}: {said} (since {})", when(since));
            }
        }
    }
    let _ = writeln!(text, "\n== The newest self-test");
    match newest_selftest(data.root()) {
        Some((path, said)) => {
            let _ = writeln!(text, "({})", path.display());
            text.push_str(&said);
        }
        None => {
            let _ = writeln!(text, "none has been run here: `huragok selftest` runs one");
        }
    }
    let _ = writeln!(text, "\n== The Python Huragok here (what `huragok takeover --check` says; nothing changed)");
    text.push_str(python);
    let _ = writeln!(text, "\n== The startup log (its last {STARTUP_LINES} lines)");
    let lines = data.startup_lines(STARTUP_LINES);
    if lines.is_empty() {
        let _ = writeln!(text, "empty");
    }
    for line in lines {
        let _ = writeln!(text, "{}", startup_line(&line));
    }
    if let Ok(conn) = &db {
        let since = now.as_second() - EVENT_DAYS * 86_400;
        let problems = now.as_second() - PROBLEM_DAYS * 86_400;
        let _ = writeln!(text, "\n== Events (the last {EVENT_DAYS} days, and warnings and errors from the last {PROBLEM_DAYS})");
        let query = "SELECT e.time, e.part, e.level, COALESCE(s.name, ''), e.kind, e.text FROM events e LEFT JOIN servers s ON s.id = e.server
                     WHERE (e.time >= ?1 AND e.level != 'debug') OR (e.time >= ?2 AND e.level IN ('warning', 'error'))
                     ORDER BY e.time DESC, e.id DESC LIMIT ?3";
        if let Ok(mut statement) = conn.prepare(query) {
            let mut rows: Vec<(i64, String, String, String, String, String)> = statement
                .query_map(params![since, problems, EVENTS_MOST as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            rows.reverse();
            if rows.len() == EVENTS_MOST {
                let _ = writeln!(text, "(the newest {EVENTS_MOST} only)");
            }
            for (time, part, level, server, kind, said) in rows {
                let server = if server.is_empty() { String::new() } else { format!(" [{server}]") };
                let _ = writeln!(text, "{} {part} {level:<7}{server} {kind}: {said}", when(time));
            }
        }
    }
    (text, secrets)
}

/// Where Rosetta 2 is once it's installed: Valve's SteamCMD for macOS, which a server's `[workshop]` may run, is an
/// Intel program, and an Apple Silicon Mac runs one only through it ("Bad CPU type in executable" without).
const ROSETTA: &str = "/Library/Apple/usr/share/rosetta/rosetta";

/// macOS: the Mac's own state as it bears on its servers, for a report read far from it (the Python version's report
/// said these; 0.8.0's didn't): its macOS version; whether it's kept awake, `service` being the running Huragok's process
/// (`process::awake`: the `caffeinate` waiting for it); whether it sleeps by its own settings and starts again after a
/// power cut (`pmset -g`, read only); and Rosetta 2. Each as the system's own tools say it. Empty elsewhere.
fn this_mac(service: Option<u32>) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        use process::awake;
        let said = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|said| said.status.success())
            .map(|said| String::from_utf8_lossy(&said.stdout).trim().to_owned());
        let version = said.unwrap_or_else(|| "(sw_vers didn't say)".into());
        let mut lines = vec![format!("macOS     {version} ({})", std::env::consts::ARCH)];
        lines.push(format!("awake     {}", awake::kept_said(service, service.and_then(awake::keeping))));
        match awake::pmset() {
            Some(pmset) => {
                lines.push(format!("sleep     {}", pmset.sleep_said()));
                lines.push(format!("restart   {}", pmset.restart_said()));
            }
            None => lines.push("sleep     (pmset -g didn't say)".into()),
        }
        let rosetta = if Path::new(ROSETTA).exists() {
            "installed (Valve's SteamCMD for macOS, an Intel program, can run)"
        } else {
            "not installed: Valve's SteamCMD for macOS, an Intel program, won't run (\"Bad CPU type in executable\") until `softwareupdate --install-rosetta --agree-to-license`"
        };
        lines.push(format!("rosetta   {rosetta}"));
        lines
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, ROSETTA);
        Vec::new()
    }
}

/// The newest self-test report in the data folder, and what it says.
fn newest_selftest(folder: &Path) -> Option<(PathBuf, String)> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("selftest-") && n.to_string_lossy().ends_with(".txt")))
        .collect();
    found.sort();
    let path = found.pop()?;
    let said = std::fs::read_to_string(&path).ok()?;
    Some((path, said))
}

/// `huragok report [-o <file>]`.
pub(crate) fn report_command(args: &crate::Args, data: &DataFolder) -> u8 {
    let now = jiff::Timestamp::now();
    let (text, secrets) = write_text(data, now, &crate::takeover::look_said(data));
    let text = scrub(&text, &secrets);
    let file = args.output.clone().unwrap_or_else(|| data.root().join(file_name(now)));
    if let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    match std::fs::write(&file, &text) {
        Ok(()) => {
            println!("The report: {} ({})", file.display(), service::cleanup::shown_size(text.len() as u64));
            println!("It holds the versions, the status, the warnings raised now, the newest self-test, what `huragok takeover --check` says, the startup log's end and the events of the last {EVENT_DAYS} days (problems from {PROBLEM_DAYS}).");
            println!("No secret is in it, nor any player's address, nor this computer's name or its account's. Send it to whoever is helping.");
            crate::DONE
        }
        Err(error) => {
            eprintln!("couldn't write the report {} ({error})", file.display());
            crate::FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use service::scrub::ADDRESS;

    #[test]
    fn a_report_is_written_when_the_database_wont_open_with_the_startup_log_it_has() {
        // The Python version's test_a_report_is_written_when_the_settings_cant_be_read: the logs are wanted most then
        let root = std::env::temp_dir().join(format!("huragok-report-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("huragok.db"), b"this is not a database at all, not even close to one").unwrap();
        let data = DataFolder::new(&root);
        data.note_startup("the database couldn't be opened: file is not a database (from 198.51.100.4)");
        let (text, secrets) = write_text(&data, jiff::Timestamp::from_second(1_796_000_000).unwrap(), "No Python Huragok found running or starting at login here\n");
        let text = scrub(&text, &secrets);
        assert!(text.contains("== Versions") && text.contains("== Status") && text.contains("Huragok isn't running"), "{text}");
        assert!(text.contains("database  couldn't be read: it won't open: file is not a database"), "{text}");
        assert!(text.contains("the database couldn't be opened: file is not a database (from (an address))"), "{text}");
        assert!(!text.contains("198.51.100.4"));
        assert!(text.contains("== The Python Huragok here (what `huragok takeover --check` says; nothing changed)\nNo Python Huragok found"), "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Every file and folder below `folder`, each file with its size and time: a Python Huragok's folder, to show it's
    /// only read. (A folder's own time isn't compared: Windows writes the one its parent lists a moment late.)
    fn listing(folder: &Path) -> Vec<(PathBuf, u64, Option<std::time::SystemTime>)> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let meta = std::fs::metadata(entry.path()).unwrap();
            if meta.is_dir() {
                out.extend(listing(&entry.path()));
                out.push((entry.path(), 0, None));
            } else {
                out.push((entry.path(), meta.len(), Some(meta.modified().unwrap())));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn the_report_says_what_takeover_check_says_and_the_python_huragok_is_only_read() {
        let root = std::env::temp_dir().join(format!("huragok-report-takeover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let python = root.join("python");
        std::fs::create_dir_all(python.join("engine").join("huragok")).unwrap();
        std::fs::create_dir_all(python.join("SERVERS").join("Alpha")).unwrap();
        std::fs::create_dir_all(python.join("records")).unwrap();
        std::fs::write(python.join("engine").join("huragok").join("__init__.py"), "__version__ = \"0.7.0\"\n").unwrap();
        std::fs::write(python.join("settings.toml"), "backend = \"process\"\n").unwrap();
        std::fs::write(python.join("SERVERS").join("Alpha").join("dedicated.toml"), "[[server]]\nname = \"Alpha\"\nport = 46180\n").unwrap();
        std::fs::write(python.join("records").join("running-servers.json"), "{}").unwrap();
        let before = listing(&python);
        let data = DataFolder::new(&root.join("data"));
        let said = crate::takeover::look_said_at(&data, std::slice::from_ref(&python), &mut crate::takeover::Real::new(Box::new(|_| {})));
        assert!(said.starts_with("Python Huragok 0.7.0 in ") && said.contains(": 1 server (0 running), not running\n"), "{said}");
        assert!(said.contains("Taking over would:\n  1. ") && said.contains("has no exporter for Rust"), "{said}");
        let (text, _) = write_text(&data, jiff::Timestamp::from_second(1_796_000_000).unwrap(), &said);
        assert!(text.contains(&format!("== The Python Huragok here (what `huragok takeover --check` says; nothing changed)\n{said}")), "{text}");
        assert_eq!(listing(&python), before, "the Python Huragok's folder is only read");
        assert!(!root.join("data").join("huragok.db").exists(), "nor is a database made for the report");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One time throughout, this computer's own with its zone said, as the self-test's: the report mixed UTC with the
    /// self-test's local times (the switch's rehearsal, 2026-12-23).
    #[test]
    fn every_time_in_the_report_is_this_computers_own_with_its_zone() {
        let root = std::env::temp_dir().join(format!("huragok-report-times-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let data = DataFolder::new(&root);
        data.note_startup("the first start: a line");
        let now = jiff::Timestamp::from_second(1_796_000_000).unwrap();
        let (text, _) = write_text(&data, now, "No Python Huragok found running or starting at login here\n");
        assert!(text.starts_with(&format!("Huragok {} report, written {}\n", env!("CARGO_PKG_VERSION"), local(now))), "{text}");
        let zone = now.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Z").to_string();
        let startup = text.lines().find(|line| line.ends_with("  the first start: a line")).expect("the startup log's line");
        assert!(startup.contains(&format!(" {zone}  ")) && (zone == "UTC" || !startup.contains(" UTC")), "{startup}");
        assert_eq!(startup_line("2026-11-30 00:53:20 UTC  HRGK a line"), format!("{}  HRGK a line", local(now)));
        assert_eq!(startup_line("not a time  a line"), "not a time  a line");
        // The takeover's look, in the report, the same
        let done = takeover::Plan { done: Some(now.as_second()), ..takeover::Plan::default() };
        assert!(crate::takeover::plan_lines(&done).contains(&format!("  taken over already ({})", local(now))));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A data folder named with `--data` (the check kit's) holds no servers on purpose: its status line never says to add
    /// one on the Servers page (the switch's rehearsal, 2026-12-23). The installed one and a portable copy's still do.
    #[test]
    fn a_check_folders_status_never_asks_for_a_server() {
        let status = service::ipc::Status { mood: lore::mood(&[], true).line(), ..service::ipc::Status::default() };
        let check = DataFolder::new(&std::env::temp_dir().join("check-data"));
        let said = status_said(&status, &check);
        assert!(said.contains("no servers in its servers folder (a data folder of its own, named with --data)") && !said.contains("Servers page"), "{said}");
        let portable = DataFolder::new(&std::env::temp_dir().join("Huragok One").join(service::places::PORTABLE_DATA));
        assert!(status_said(&status, &portable).contains(lore::NO_SERVERS_YET));
    }

    /// A Mac that sleeps drops every server: on a Mac (GitHub's) the report says whether it's kept awake, what its own
    /// settings say of sleeping, its version and Rosetta 2, from its own tools; nothing elsewhere.
    #[test]
    fn the_report_says_whether_a_mac_is_kept_awake_and_its_own_sleep_settings() {
        let mac = this_mac(Some(std::process::id()));
        if cfg!(target_os = "macos") {
            assert!(mac.len() == 5 && mac[0].starts_with("macOS     ") && !mac[0].contains("didn't say"), "{mac:?}");
            assert!(mac[1].starts_with("awake     not kept awake: no caffeinate waits for Huragok's process"), "this test keeps nothing awake: {mac:?}");
            assert!(mac[2].starts_with("sleep     ") && mac[2].contains("pmset: sleep ") && mac[3].starts_with("restart   after a power cut"), "{mac:?}");
            assert!(mac[4].starts_with("rosetta   "), "{mac:?}");
            assert!(this_mac(None)[1].starts_with("awake     Huragok isn't running"));
        } else {
            assert!(mac.is_empty(), "said on a Mac alone");
        }
    }

    #[test]
    fn secrets_and_players_addresses_are_taken_out_and_the_rest_kept() {
        // Made up, and joined here from its three parts so the source holds nothing shaped like a bot token (GitHub's
        // push protection refuses one, 25 December 2026).
        let token = ["MTA0NjY4ODk2NTMyNTU4ODUxMg", "GhIjKl", "abcdefghijklmnopqrstuvwxyz0123"].join(".");
        let text = format!(
            "the bot signed in with {token}\n\
             relay password = \"hunter22\"\n\
             stats.relay = true\n\
             posted to https://discord.com/api/webhooks/123/abcDEF\n\
             Bravo joined from 203.0.113.7:2302 at 12:30:45\n\
             listening on 0.0.0.0:46180 and 127.0.0.1:4000\n\
             a v6 player at [2001:db8::42]:2302 and fe80::1\n\
             a kept one: the-stand-in-key-value\n\
             player 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef banned\n"
        );
        let out = scrub(&text, &["the-stand-in-key-value".to_owned()]);
        for gone in [token.as_str(), "hunter22", "/api/webhooks/123", "203.0.113.7", "2001:db8::42", "fe80::1", "the-stand-in-key-value"] {
            assert!(!out.contains(gone), "{gone} left in:\n{out}");
        }
        for kept in ["stats.relay = true", "12:30:45", "0.0.0.0:46180", "127.0.0.1:4000", "Bravo joined from", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef banned"] {
            assert!(out.contains(kept), "{kept} taken out:\n{out}");
        }
        assert!(out.contains(&format!("{ADDRESS}:2302")), "the port stays: {out}");
    }
}
