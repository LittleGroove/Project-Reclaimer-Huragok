//! Windows' administrator prompt (`huragok _elevated`) and what it carries out, and the one change to the user's own
//! account an earlier copy of Huragok may have made (decided 2 December 2026, replaced 24 December 2026).
//!
//! **On Windows, Huragok starts by itself at login only** (decided 24 December 2026). Before that, a copy could make a
//! task at boot that ran as the user with nobody signed in and no password stored (S4U), which Windows allows only
//! for an account that may **log on as a batch job** (`SeBatchLogonRight`), and with the user's yes it gave a standard
//! account that right: "a bad method and not reliable". Nothing gives the right or makes such a task now. What stays
//! is tidying up after a copy that did (a test install, the switch's rehearsal of 23 December 2026):
//!
//! - **Its task at boot taken off** behind the administrator prompt (only administrators may remove it), as starting
//!   by itself is set to at login or off, or Huragok is uninstalled.
//! - **The right given back, only when Huragok recorded giving it** (`meta.batch_logon_granted`, [`Granted`]), asked
//!   first in plain words ([`revoke_question`]): a right Huragok didn't give is never touched. Each change is an event
//!   (`HRGK`, `account.right`).
//! - **One administrator prompt** for everything that needs one: the hidden command `huragok _elevated` carries out
//!   its [`Step`]s (the task taken off with `schtasks`, the right through LSA's `LsaRemoveAccountRights`, a data folder
//!   another account made taken over) and writes how each went to a file the command reads back ([`Done`]), so every
//!   failure says why: its window is hidden.
//! - **Never a password**, stored or asked for.

use std::path::{Path, PathBuf};

use service::places::{self, DataFolder};
use service::store::Store;

use crate::autostart::{Call, Runner};

/// The right, as Windows' policy names it.
pub const RIGHT: &str = "SeBatchLogonRight";
/// The right, as Windows shows it to people (Local Security Policy, User Rights Assignment).
pub const RIGHT_SAID: &str = "Log on as a batch job";
/// The hidden command the administrator's side runs (`huragok _elevated --report <file> <steps…>`).
pub const ELEVATED: &str = "_elevated";
/// Where the database keeps what Huragok gave (`meta`).
const KEY: &str = "batch_logon_granted";

/// What's asked before the right Huragok gave is taken back.
pub fn revoke_question(user: &str) -> String {
    format!(
        "An earlier copy of Huragok gave your account ({user}) \"{RIGHT_SAID}\" for a task at boot, which Windows no \
         longer uses for Huragok (it starts at login). Take that right back, as your account was before? (Windows asks \
         for an administrator next.)"
    )
}

/// Said when the user kept the right Huragok gave.
pub fn kept_line(user: &str) -> String {
    format!(
        "Kept \"{RIGHT_SAID}\" on your account ({user}), as you said. Windows' Local Security Policy (secpol.msc: Local \
         Policies, User Rights Assignment) takes it off by hand; while this data folder is kept, `huragok autostart off` asks again"
    )
}

/// Whether `text` is a security identifier and nothing else (`S-1-5-21-…`): only that ever reaches the policy.
pub fn is_sid(text: &str) -> bool {
    let mut parts = text.split('-');
    parts.next() == Some("S")
        && parts.next() == Some("1")
        && text.split('-').count() >= 3
        && text.split('-').skip(1).all(|part| !part.is_empty() && part.len() <= 10 && part.bytes().all(|b| b.is_ascii_digit()))
}

/// One step the administrator's side carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Take the right back from the account (its SID): one an earlier copy gave for its task at boot.
    Revoke(String),
    /// Take the task `name` off: an earlier copy's task at boot, which only administrators may remove.
    RemoveTask(String),
    /// Take a data folder another account made over for the account `sid` (a portable folder carried here: decided
    /// 24 December 2026): that account made the owner of the folder and everything in it, and let into all of it,
    /// whatever list of its own a file had ([`take_over_calls`]).
    /// The account that runs Huragok, by its security identifier, never the administrator's own: the prompt may be
    /// answered with another account's password.
    TakeOver {
        /// The data folder, a whole path.
        folder: String,
        /// The account's security identifier.
        sid: String,
    },
}

impl Step {
    /// The step on the helper's command line.
    pub fn words(&self) -> Vec<String> {
        match self {
            Step::Revoke(sid) => vec!["revoke".into(), sid.clone()],
            Step::RemoveTask(name) => vec!["remove-task".into(), name.clone()],
            Step::TakeOver { folder, sid } => vec!["take-over".into(), folder.clone(), sid.clone()],
        }
    }
}

/// Whether `folder` may be taken over: a whole path to a folder, never a drive's or the system's root (`C:\`, `/`), so
/// nothing but the folder named is ever handed to the account.
pub fn takeable(folder: &str) -> bool {
    let path = Path::new(folder);
    path.is_absolute() && path.parent().is_some() && path.file_name().is_some()
}

/// What an administrator runs to take `folder` over for the account `sid`, in order, the first failure ending it, so
/// that every file and folder in it is the account's, whatever list of its own it had (the hands-on takeover test, 24
/// December 2026: a grant with inheritance flags and `/T` set nothing on a file with a protected list of its own, and
/// `/setowner` was refused on it, "Access is denied", even right after `takeown`):
///
/// 1. the administrators made the owner of everything in it (`takeown /R /A`), so they may change any list there;
/// 2. the folder's own list emptied of what it had, a deny of the account's among it (`/reset`);
/// 3. its own list, nothing inherited: the account, SYSTEM and, for the moment, the administrators, inherited by
///    everything in it (`/inheritance:r /grant:r`);
/// 4. everything in it made to inherit that list, its own entries gone (`<folder>\* /reset /T`: checked 24 December
///    2026 on files with a protected list of their own, hidden ones and folders among them; an empty folder is 0);
/// 5. the account made the owner of everything (`/setowner /T`), which the administrators may do now that the list of
///    each lets them;
/// 6. the administrators taken out (`/remove:g`), what's inside following the folder's list.
///
/// Never `/C`: with it icacls ends with 0 after "Failed processing 1 files"; without it, its first failure ends it with
/// Windows' error as its code (checked 24 December 2026: 5 for "Access is denied", 1307 for an owner refused), what it
/// failed on said even with `/Q`, which hides only what worked. The exit code is only the first check: the account then
/// opens every file and folder itself (`carried::take_over`), never trusting the tools' word alone. The line Huragok
/// prints for doing it by hand is the same six (`places::by_hand`). Making it private to the account and SYSTEM comes
/// after, as that account (Huragok's own way: `places::private_folder`), which by then changes nothing. Run only once
/// the folder has been looked through and holds no link ([`look_through`]): these tools follow links.
pub fn take_over_calls(folder: &str, sid: &str) -> Vec<Call> {
    let inside = Path::new(folder).join("*").to_string_lossy().into_owned();
    let own = |who: &str| format!("{who}:(OI)(CI)F");
    vec![
        Call::new("takeown", &["/F", folder, "/R", "/A", "/D", "Y"]),
        Call::new("icacls", &[folder, "/reset", "/Q"]),
        Call::new("icacls", &[folder, "/inheritance:r", "/grant:r", &own(&format!("*{sid}")), &own(SYSTEM), &own(ADMINISTRATORS), "/Q"]),
        Call::new("icacls", &[&inside, "/reset", "/T", "/Q"]),
        Call::new("icacls", &[folder, "/setowner", &format!("*{sid}"), "/T", "/Q"]),
        Call::new("icacls", &[folder, "/remove:g", ADMINISTRATORS, "/Q"]),
    ]
}

/// Which of [`take_over_calls`] gives the folder its own list with the administrators in it for the moment: from it
/// on, a step that fails takes them out again.
const OWN_LIST: usize = 2;

/// How one step went, as the administrator's side writes it and the command reads it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The step.
    pub step: Step,
    /// It worked.
    pub ok: bool,
    /// It changed something (a right given or taken back that wasn't already so).
    pub changed: bool,
    /// What Windows said, for a failure (never empty then).
    pub said: String,
}

/// The helper's command line: the report's file, then each step.
pub fn arguments(report: &Path, steps: &[Step]) -> Vec<String> {
    let mut words = vec![ELEVATED.to_string(), "--report".into(), report.to_string_lossy().into_owned()];
    for step in steps {
        words.extend(step.words());
    }
    words
}

/// The helper's command line read back (after `_elevated`): the report's file and the steps.
pub fn parse(words: &[String]) -> Result<(PathBuf, Vec<Step>), String> {
    let mut words = words.iter().map(String::as_str);
    let report = match (words.next(), words.next()) {
        (Some("--report"), Some(file)) if !file.is_empty() => PathBuf::from(file),
        _ => return Err("huragok _elevated --report <file> <steps…>: run by Huragok itself, as an administrator".into()),
    };
    let mut steps = Vec::new();
    while let Some(kind) = words.next() {
        let mut next = |what: &str| words.next().map(str::to_string).ok_or_else(|| format!("{kind} needs {what}"));
        let step = match kind {
            "revoke" => Step::Revoke(next("a security identifier")?),
            "remove-task" => Step::RemoveTask(next("the task's name")?),
            "take-over" => Step::TakeOver { folder: next("the folder")?, sid: next("a security identifier")? },
            other => return Err(format!("{other} isn't a step")),
        };
        if let Step::Revoke(sid) | Step::TakeOver { sid, .. } = &step
            && !is_sid(sid)
        {
            return Err(format!("{sid} isn't a security identifier"));
        }
        if let Step::TakeOver { folder, .. } = &step
            && !takeable(folder)
        {
            return Err(format!("{folder} isn't a folder to take over (a whole path, never a drive's root)"));
        }
        steps.push(step);
    }
    if steps.is_empty() {
        return Err("no steps".into());
    }
    Ok((report, steps))
}

/// What a tool said, or that it said nothing, for a failure.
fn said_or(said: String, what: &str) -> String {
    if said.trim().is_empty() { format!("{what} ended with an error and said nothing") } else { said.trim().to_string() }
}

/// A tool run, `Err` with why when it failed.
fn run_ok(runner: &mut dyn Runner, call: &Call) -> Result<(), String> {
    match runner.run(call) {
        Ok(ran) if ran.ok => Ok(()),
        Ok(ran) => Err(said_or(ran.said, &call.program)),
        Err(error) => Err(format!("{} couldn't be run: {error}", call.program)),
    }
}

/// The administrators' group, as `icacls` takes it.
const ADMINISTRATORS: &str = "*S-1-5-32-544";
/// SYSTEM, as `icacls` takes it.
const SYSTEM: &str = "*S-1-5-18";

/// The folder to take over and every folder in it looked through as the administrator, before anything goes into it:
/// a link anywhere (a junction or a symbolic link, to a file or a folder) refuses the step. `takeown /R` and `icacls /T`
/// follow links (checked 24 December 2026: both went through a junction to the folder it pointed at), so a carried
/// folder holding one would hand over what it points at too (`C:\Windows`, another account's files) with the
/// administrator's rights. A folder the administrators can't open is let in for them alone, that folder only, never
/// what's in it (`takeown` without `/R`, then their own entry in it), and named in `opened`, so it can be taken out
/// again if the step doesn't go through (once it has, the folder's own list and everything in it made to inherit it
/// have left no entry of theirs). Nothing outside the folder is ever touched.
fn look_through(folder: &str, runner: &mut dyn Runner, opened: &mut Vec<String>) -> Result<(), String> {
    let top = Path::new(folder);
    let kind = std::fs::symlink_metadata(top).map_err(|error| format!("couldn't look at {folder}: {error}"))?.file_type();
    if kind.is_symlink() {
        return Err(link_found(top));
    }
    let mut folders = vec![top.to_path_buf()];
    while let Some(each) = folders.pop() {
        let shown = each.to_string_lossy().into_owned();
        let entries = match std::fs::read_dir(&each) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                run_ok(runner, &Call::new("takeown", &["/F", &shown, "/A"])).map_err(|why| format!("takeown /F {shown} /A: {why}"))?;
                opened.push(shown.clone());
                let grant = format!("{ADMINISTRATORS}:F");
                run_ok(runner, &Call::new("icacls", &[&shown, "/grant", &grant, "/Q"])).map_err(|why| format!("icacls {shown} /grant: {why}"))?;
                std::fs::read_dir(&each).map_err(|error| format!("couldn't look inside {shown} even as the administrator: {error}"))?
            }
            Err(error) => return Err(format!("couldn't look inside {shown}: {error}")),
        };
        for entry in entries {
            let entry = entry.map_err(|error| format!("couldn't look inside {shown}: {error}"))?;
            let kind = entry.file_type().map_err(|error| format!("couldn't look at {}: {error}", entry.path().display()))?;
            if kind.is_symlink() {
                return Err(link_found(&entry.path()));
            }
            if kind.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(())
}

/// Said for a link found in a folder to take over: nothing was taken over.
fn link_found(link: &Path) -> String {
    format!(
        "{} is a link to another place (a junction or a symbolic link): taking the folder over would hand over what it \
         points at too, so nothing was taken over. Delete the link (an administrator's rmdir or del), then try again",
        link.display()
    )
}

/// Carries the steps out, as an administrator, in order, stopping at the first that fails.
pub fn carry_out(steps: &[Step], runner: &mut dyn Runner) -> Vec<Done> {
    let mut done: Vec<Done> = Vec::new();
    for step in steps {
        let outcome = match step {
            Step::Revoke(sid) if !is_sid(sid) => Done { step: step.clone(), ok: false, changed: false, said: format!("{sid} isn't a security identifier") },
            Step::Revoke(sid) => match runner.take_back_batch_logon(sid) {
                Ok(changed) => Done { step: step.clone(), ok: true, changed, said: String::new() },
                Err(why) => Done { step: step.clone(), ok: false, changed: false, said: said_or(why, "LSA") },
            },
            Step::RemoveTask(name) => match runner.run(&Call::new("schtasks", &["/Delete", "/F", "/TN", name])) {
                Ok(ran) => Done { step: step.clone(), ok: ran.ok, changed: ran.ok, said: if ran.ok { String::new() } else { said_or(ran.said, "schtasks") } },
                Err(error) => Done { step: step.clone(), ok: false, changed: false, said: format!("schtasks couldn't be run: {error}") },
            },
            Step::TakeOver { folder, .. } if !takeable(folder) => {
                Done { step: step.clone(), ok: false, changed: false, said: format!("{folder} isn't a folder to take over") }
            }
            Step::TakeOver { sid, .. } if !is_sid(sid) => {
                Done { step: step.clone(), ok: false, changed: false, said: format!("{sid} isn't a security identifier") }
            }
            Step::TakeOver { folder, sid } => {
                // Looked through first: a link anywhere in it refuses the step before any tool that goes into folders
                // runs (`takeown /R` and `icacls /T` follow links, checked 24 December 2026)
                let mut opened = Vec::new();
                let mut outcome = match look_through(folder, runner, &mut opened) {
                    Ok(()) => Done { step: step.clone(), ok: true, changed: true, said: String::new() },
                    Err(why) => Done { step: step.clone(), ok: false, changed: false, said: why },
                };
                // Each tool in turn, the first failure ending it with what that tool said (its command line first, so
                // the failure says which)
                if outcome.ok {
                    let calls = take_over_calls(folder, sid);
                    for (at, call) in calls.iter().enumerate() {
                        if let Err(why) = run_ok(runner, call) {
                            outcome = Done { step: step.clone(), ok: false, changed: false, said: format!("{}: {why}", call.line()) };
                            // The folder's own list holds the administrators for the moment: taken out again, unless
                            // that's what failed
                            if at > OWN_LIST && at + 1 < calls.len() && !opened.contains(folder) {
                                opened.push(folder.clone());
                            }
                            break;
                        }
                    }
                }
                // The administrators let in are let out again when it didn't go through (once it has, nothing of theirs
                // is left in it, and the folder is the account's alone to change)
                if !outcome.ok {
                    for each in &opened {
                        let _ = runner.run(&Call::new("icacls", &[each, "/remove:g", ADMINISTRATORS, "/Q"]));
                    }
                }
                outcome
            }
        };
        let failed = !outcome.ok;
        done.push(outcome);
        if failed {
            break;
        }
    }
    done
}

/// The report the administrator's side writes: one JSON object per step.
pub fn report_text(done: &[Done]) -> String {
    let list: Vec<serde_json::Value> = done
        .iter()
        .map(|d| serde_json::json!({ "step": d.step.words(), "ok": d.ok, "changed": d.changed, "said": d.said }))
        .collect();
    serde_json::Value::Array(list).to_string()
}

/// The report read back; `None` when there's none (the administrator's prompt was turned down, or never came).
pub fn read_report(text: &str) -> Option<Vec<Done>> {
    let list: Vec<serde_json::Value> = serde_json::from_str(text.trim()).ok()?;
    let mut done = Vec::new();
    for item in list {
        let words: Vec<String> = item.get("step")?.as_array()?.iter().filter_map(|w| w.as_str().map(str::to_string)).collect();
        let mut line = vec!["--report".to_string(), "-".to_string()];
        line.extend(words);
        let (_, steps) = parse(&line).ok()?;
        done.push(Done {
            step: steps.into_iter().next()?,
            ok: item.get("ok")?.as_bool()?,
            changed: item.get("changed")?.as_bool()?,
            said: item.get("said")?.as_str()?.to_string(),
        });
    }
    Some(done)
}

/// `huragok _elevated --report <file> <steps…>`, run through `runner`: the steps carried out and the report written.
/// The exit code: 0 when every step worked, 1 when one didn't, 2 for a command line that isn't one.
pub fn elevated(words: &[String], runner: &mut dyn Runner) -> u8 {
    let (report, steps) = match parse(words) {
        Ok(parsed) => parsed,
        Err(why) => {
            eprintln!("{why}");
            return 2;
        }
    };
    let done = carry_out(&steps, runner);
    let all = done.iter().all(|d| d.ok);
    if let Err(error) = std::fs::write(&report, report_text(&done)) {
        eprintln!("couldn't write {}: {error}", report.display());
        return 1;
    }
    if all { 0 } else { 1 }
}

/// What Huragok gave, as the database keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Granted {
    /// The account's security identifier.
    pub sid: String,
    /// Its name (`DOMAIN\user`), for what's said.
    pub user: String,
    /// When, seconds since 1970.
    pub at: i64,
}

/// The data folder an entry names (its pointer followed).
fn data_folder(data: &Path) -> DataFolder {
    DataFolder::new(&places::resolve(data))
}

/// A data folder's database as the file is, never migrated (`write`: for writing too), its `meta`, `settings` and
/// `events` being the same at every schema: `install` and `autostart` read and write what they need through it, and the
/// new build's service migrates the database at its own start. Opening it with the store migrated it under a Huragok
/// still running on it, perhaps the older build being replaced, which then worked on a schema it doesn't know until it
/// started again (decided 2026-12-22 on the audit of 7 December 2026's call 21). `None`: there's none, or
/// it doesn't open.
pub(crate) fn as_it_is(data: &DataFolder, write: bool) -> Option<db::rusqlite::Connection> {
    use db::rusqlite::{Connection, OpenFlags};
    if !data.database().exists() {
        return None;
    }
    let access = if write { OpenFlags::SQLITE_OPEN_READ_WRITE } else { OpenFlags::SQLITE_OPEN_READ_ONLY };
    let conn = Connection::open_with_flags(data.database(), access | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(10)); // a running Huragok writes too
    Some(conn)
}

/// What Huragok gave from this data folder, if it did (never making a database that isn't there).
pub fn granted(data: &Path) -> Option<Granted> {
    let conn = as_it_is(&data_folder(data), false)?;
    let value: String = conn.query_row("SELECT value FROM meta WHERE key = ?1", [KEY], |row| row.get(0)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&value).ok()?;
    let sid = json.get("sid")?.as_str()?.to_string();
    is_sid(&sid).then(|| Granted { sid, user: json.get("user").and_then(|u| u.as_str()).unwrap_or_default().to_string(), at: json.get("at").and_then(|a| a.as_i64()).unwrap_or(0) })
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Keeps (`Some`) or clears what Huragok gave, and writes the change down as an event (`HRGK`, `account.right`):
/// whether the database took it.
pub fn note(data: &Path, granted: Option<&Granted>, said: &str) -> bool {
    let folder = data_folder(data);
    if std::fs::create_dir_all(folder.root()).is_err() {
        return false;
    }
    // A database that isn't there yet is made at this build's schema; one there is written as it is (never migrated)
    if !folder.database().exists() && Store::open(&folder, false).is_err() {
        return false;
    }
    let Some(conn) = as_it_is(&folder, true) else { return false };
    let kept = match granted {
        Some(granted) => {
            let value = serde_json::json!({ "sid": granted.sid, "user": granted.user, "at": granted.at }).to_string();
            conn.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [KEY, value.as_str()])
        }
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [KEY]),
    }
    .is_ok();
    let data = granted.map(|granted| serde_json::json!({ "right": RIGHT, "sid": granted.sid }).to_string());
    write_event(&conn, "account.right", "info", said, data.as_deref());
    kept
}

/// An `HRGK` line written into a database's events as it is (the table is the same at every schema): its words and
/// data as they may be kept (`service::scrub::kept`: the secrets and what names this computer and its account taken
/// out, decided 24 December 2026), as the service writes its own.
fn write_event(conn: &db::rusqlite::Connection, kind: &str, level: &str, said: &str, data: Option<&str>) -> bool {
    let secrets = service::scrub::secrets(conn);
    let said = service::scrub::kept(said, &secrets);
    let data = data.map(|data| service::scrub::kept(data, &secrets));
    conn.execute(
        "INSERT INTO events (time, part, level, server, kind, text, data) VALUES (?1, 'HRGK', ?2, NULL, ?3, ?4, ?5)",
        db::rusqlite::params![now(), level, kind, said, data],
    )
    .is_ok()
}

/// Writes one of Huragok's own lines (`HRGK`) into this data folder's events, so a remote report shows it: whether the
/// database took it. Never makes a database that isn't there (nothing to report from yet).
pub fn event(data: &Path, kind: &str, level: &'static str, said: &str) -> bool {
    let Some(conn) = as_it_is(&data_folder(data), true) else { return false };
    write_event(&conn, kind, level, said, None)
}

/// A value Huragok keeps about itself (`meta`), from this data folder's database if it has one.
pub fn meta(data: &Path, key: &str) -> Option<String> {
    let conn = as_it_is(&data_folder(data), false)?;
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).ok()
}

/// Keeps (`Some`) or clears a value of `meta`, in a database that's there already: whether it took it.
pub fn set_meta(data: &Path, key: &str, value: Option<&str>) -> bool {
    let Some(conn) = as_it_is(&data_folder(data), true) else { return false };
    match value {
        Some(value) => conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        ),
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [key]),
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_security_identifier_is_one() {
        assert!(is_sid("S-1-5-21-3623811015-3361044348-30300820-1013"));
        assert!(is_sid("S-1-5-32-544"));
        for not in ["", "S-1", "S-1-5-21-1;(A;;FA;;;WD)", "S-1-5--1", "s-1-5-21", "S-1-5-21-1 ", "S-1-5-99999999999", "X-1-5"] {
            assert!(!is_sid(not), "{not}");
        }
    }

    #[test]
    fn the_helpers_command_line_reads_back_and_refuses_anything_else() {
        let steps = vec![
            Step::RemoveTask("Huragok-x".into()),
            Step::Revoke("S-1-5-21-1-2-3-1001".into()),
            Step::TakeOver { folder: std::env::temp_dir().join("Huragok portable").join("huragok-data").to_string_lossy().into_owned(), sid: "S-1-5-21-1-2-3-1001".into() },
        ];
        let words = arguments(Path::new("C:/temp/report.json"), &steps);
        assert_eq!(words[0], ELEVATED);
        assert_eq!(parse(&words[1..]).unwrap(), (PathBuf::from("C:/temp/report.json"), steps));
        let refuse = |line: &[&str]| parse(&line.iter().map(|w| w.to_string()).collect::<Vec<_>>()).is_err();
        assert!(refuse(&["--report", "r.json"]), "no steps");
        assert!(refuse(&["revoke", "S-1-5-21-1"]), "no report");
        assert!(refuse(&["--report", "r.json", "revoke", "S-1-5-21-1;(A;;FA;;;WD)"]), "never anything but a SID");
        assert!(refuse(&["--report", "r.json", "remove-task"]), "a task needs its name");
        assert!(refuse(&["--report", "r.json", "format", "C:"]));
        // Decided 24 December 2026: the administrator's side never gives the right or makes a task (at boot) any more
        assert!(refuse(&["--report", "r.json", "grant", "S-1-5-21-1-2-3-1001"]), "the right is never given");
        assert!(refuse(&["--report", "r.json", "make-task", "Huragok", "t.xml"]), "no task is made as an administrator");
    }

    #[test]
    fn the_report_reads_back_as_it_was_written() {
        let done = vec![
            Done { step: Step::RemoveTask("Huragok".into()), ok: true, changed: true, said: String::new() },
            Done { step: Step::Revoke("S-1-5-21-1-2-3-1001".into()), ok: false, changed: false, said: "Access is denied.\n\"quoted\"".into() },
        ];
        assert_eq!(read_report(&report_text(&done)).unwrap(), done);
        assert_eq!(read_report(""), None, "no report: the prompt was turned down");
        assert_eq!(read_report("[{\"step\":[\"format\",\"C:\"],\"ok\":true,\"changed\":true,\"said\":\"\"}]"), None);
    }

    #[test]
    fn taking_the_right_back_is_asked_in_plain_words() {
        let back = revoke_question("SPEECH-PC\\host");
        assert!(back.starts_with("An earlier copy of Huragok gave your account (SPEECH-PC\\host) \"Log on as a batch job\""), "{back}");
        assert!(back.contains("Take that right back") && back.ends_with("(Windows asks for an administrator next.)"), "{back}");
        let kept = kept_line("SPEECH-PC\\host");
        assert!(kept.contains("secpol.msc") && kept.contains("`huragok autostart off` asks again"), "{kept}");
    }
}
