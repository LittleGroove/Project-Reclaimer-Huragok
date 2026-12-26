//! Huragok's updates, run by the service (D25; the decisions are `crates/updates`'s): its own new versions looked for
//! hourly and installed when asked or by itself, Project Reclaimer's releases looked for every 15 minutes, held mod
//! updates heard from each server's console. The fleet (`fleet::updating`) ticks this and carries out what it says;
//! GitHub is asked off the loop, on the runtime, and what it says comes back on a channel read each tick.
//!
//! **Installing** (`huragok update`, the window's Install, or `updates.auto` at a quiet moment): GitHub is asked again
//! (what was found an hour ago may be pulled or overtaken), this computer's file downloaded and checked, then the
//! program swapped by renames (one previous version kept); Huragok closes, leaving every server running (A1), and
//! [`hand_over`] starts the new version fresh and watches it come up. One that doesn't come up and answer within 2
//! minutes, or stops before it has proven itself, is put back and the previous version started again, saying why (the
//! log, the window, Discord: `notes::PUT_BACK`), and that version isn't tried again by itself; one the host stopped
//! (`meta.stopped_by_host`) stays installed and nothing is started behind the stop. A database the new one
//! brought to a schema the previous one doesn't read is set aside first and the copy the new one kept before its
//! migration put back (05 rule 9, `db::put_back`).
//!
//! Nothing is installed while the takeover from Python holds updates back (`updates::notes::hold`). Nothing asks
//! GitHub unless the service was given where it is ([`Setup`]): tests give a fake one, or none.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use updates::github::{self, Release};
use updates::own::Own;
use updates::reclaimer::Reclaimer;
use updates::unpack::Unpacked;
use updates::workshop::Workshop;
use updates::{Target, notes, swap, watch};

use crate::ipc::{self, Reply, Request};
use crate::places::DataFolder;

/// GitHub's API, for real (tests give a fake one's address).
pub const GITHUB: &str = github::API;
/// How long `huragok update` waits for an install's answer: the download's own limit, and a minute more.
pub const INSTALL_WAIT: Duration = Duration::from_secs(updates::fetch::DOWNLOAD_WAIT.as_secs() + 60);

/// Starts the program at a path as this data folder's service, detached and waiting for this process to let go of the
/// data folder; its process number.
pub type Start = Arc<dyn Fn(&Path) -> std::io::Result<u32> + Send + Sync>;

/// What a new version does to its install's icon files as it first starts after an update (decided 2026-12-03): the
/// Mac's app icon and Linux's desktop icons written from its own mark (`install::program::refresh_icons`), so a change
/// to the mark needs no reinstall. What it wrote.
pub type Icons = Arc<dyn Fn() -> Result<Vec<PathBuf>, String> + Send + Sync>;

/// Where the updates come from and what they replace.
#[derive(Clone)]
pub struct Setup {
    /// GitHub's API ([`github::API`]), or a fake one's address in tests.
    pub api: String,
    /// The program an update replaces: the installed one (D11) or a portable copy (D20). `None`: this copy isn't
    /// either, so it can't update itself (it says so).
    pub program: Option<PathBuf>,
    /// How a version is started fresh after an update (and the previous one after a put-back).
    pub start: Start,
    /// The first looks this soon after Huragok starts, in place of the usual (tests).
    pub first_look: Option<Duration>,
    /// Its icon files written again from this version's own mark as it first starts after an update: an installed
    /// program's only, never a portable copy's (`None`).
    pub icons: Option<Icons>,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup").field("api", &self.api).field("program", &self.program).finish_non_exhaustive()
    }
}

/// The new version put in, to be started once Huragok has closed.
#[derive(Clone)]
pub struct Handover {
    /// The program, now the new version.
    pub program: PathBuf,
    /// The new version.
    pub version: String,
    /// The version it replaced (this one).
    pub replaced: String,
    /// How it's started.
    pub start: Start,
}

impl std::fmt::Debug for Handover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handover").field("program", &self.program).field("version", &self.version).finish_non_exhaustive()
    }
}

/// What came back from off the loop.
pub enum Came {
    /// A look for Huragok's own new version. `asked`: someone waits on it; `install`: install what it finds.
    Own {
        /// What GitHub said.
        found: Result<Option<Release>, String>,
        /// Who waits on it.
        asked: Option<tokio::sync::oneshot::Sender<Reply>>,
        /// Install what it finds.
        install: bool,
    },
    /// A look for Project Reclaimer's newest release.
    Reclaimer(Result<Option<Release>, String>),
    /// The new version, downloaded and checked (or why not).
    Program {
        /// Its version.
        version: String,
        /// The program, or why there's none.
        result: Result<Unpacked, String>,
        /// Who waits on it.
        asked: Option<tokio::sync::oneshot::Sender<Reply>>,
    },
}

/// An install asked for by itself (`updates.auto`), waiting for a quiet moment.
#[derive(Debug)]
pub struct Waiting {
    /// Since when.
    pub since: Instant,
    /// Said that it waits (once).
    pub said: bool,
}

/// Every update's state, owned by the fleet.
pub struct Updates {
    /// Where updates come from; `None`: nothing asks GitHub.
    pub setup: Option<Setup>,
    /// Huragok's own.
    pub own: Own,
    /// Project Reclaimer's releases.
    pub reclaimer: Reclaimer,
    /// Held mod updates.
    pub workshop: Workshop,
    /// Results from off the loop.
    pub tx: Sender<Came>,
    rx: Receiver<Came>,
    /// When Huragok's own next look is due.
    pub next_own: Option<Instant>,
    /// When Project Reclaimer's next look is due.
    pub next_reclaimer: Option<Instant>,
    /// When the servers are next reviewed against the newest release.
    pub next_review: Instant,
    /// A look is out.
    pub looking_own: bool,
    /// A look at Project Reclaimer's is out.
    pub looking_reclaimer: bool,
    /// An automatic install waiting for a quiet moment.
    pub waiting: Option<Waiting>,
    /// The new version is in: Huragok closes and starts it.
    pub handover: Option<Handover>,
    /// The program an update replaces as it was when Huragok started ([`Seen`]): one replaced since isn't installed
    /// over.
    pub program_seen: Option<Seen>,
}

/// A program's file as far as telling it was replaced goes: on Linux and macOS which file it is (device and inode: the
/// swap renames another into its place), and everywhere its size and times (a file renamed or copied in has its own).
/// A link is followed to the program it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    file: Option<(u64, u64)>,
    len: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
}

impl Seen {
    /// `program`'s now, if it's there.
    pub fn of(program: &Path) -> Option<Seen> {
        let meta = std::fs::metadata(swap::real(program)).ok()?;
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let file = None;
        Some(Seen { file, len: meta.len(), modified: meta.modified().ok(), created: meta.created().ok() })
    }
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updates").field("setup", &self.setup).field("own", &self.own).finish_non_exhaustive()
    }
}

impl Updates {
    /// This version's updates, asking nothing until given a [`Setup`].
    pub fn new(version: &str) -> Updates {
        let (tx, rx) = std::sync::mpsc::channel();
        Updates {
            setup: None,
            own: Own::new(version, Target::this()),
            reclaimer: Reclaimer::default(),
            workshop: Workshop::default(),
            tx,
            rx,
            next_own: None,
            next_reclaimer: None,
            next_review: Instant::now(),
            looking_own: false,
            looking_reclaimer: false,
            waiting: None,
            handover: None,
            program_seen: None,
        }
    }

    /// What came back since the last tick.
    pub fn came(&mut self) -> Vec<Came> {
        self.rx.try_iter().collect()
    }

    /// Whether this copy can update itself (it was given a program to replace).
    pub fn can_install(&self) -> bool {
        self.setup.as_ref().is_some_and(|setup| setup.program.is_some())
    }

    /// For the window and `status`.
    pub fn view(&self, beta: bool, auto: bool, held: Option<String>) -> ipc::UpdateView {
        let pending = self.own.pending.as_ref();
        ipc::UpdateView {
            current: self.own.current().to_string(),
            text: self.own.status_text(self.can_install()),
            version: pending.map(|r| r.version.clone()).unwrap_or_default(),
            page: pending.map(|r| r.page.clone()).unwrap_or_default(),
            beta_release: pending.is_some_and(|r| r.beta),
            can_install: self.can_install() && matches!(self.own.asset, Some(Ok(_))) && held.is_none(),
            installing: self.own.installing,
            failed: self.own.failed.as_ref().map(|(version, why)| format!("{version}: {why}")).unwrap_or_default(),
            error: self.own.last_error.clone(),
            looked_at: self.own.looked_at,
            beta,
            auto,
            held: held.unwrap_or_default(),
            looking: self.setup.is_some(),
        }
    }
}

/// Asks GitHub for Huragok's own newest release off the loop; what it says comes back as [`Came::Own`].
pub fn look_own(rt: &tokio::runtime::Handle, setup: &Setup, version: &str, beta: bool, tx: Sender<Came>, asked: Option<tokio::sync::oneshot::Sender<Reply>>, install: bool) {
    let (api, version) = (setup.api.clone(), version.to_string());
    rt.spawn(async move {
        // Only this Huragok's own `rust-v` releases, never the Python version's sharing the repository
        let found = match updates::fetch::Fetcher::new(&version) {
            Ok(fetcher) => updates::source::own(&fetcher, &api, github::HURAGOK, beta).await,
            Err(why) => Err(why),
        };
        let _ = tx.send(Came::Own { found, asked, install });
    });
}

/// Asks GitHub for Project Reclaimer's newest release off the loop; what it says comes back as [`Came::Reclaimer`].
pub fn look_reclaimer(rt: &tokio::runtime::Handle, setup: &Setup, version: &str, tx: Sender<Came>) {
    let (api, version) = (setup.api.clone(), version.to_string());
    rt.spawn(async move {
        let found = match updates::fetch::Fetcher::new(&version) {
            Ok(fetcher) => updates::source::look(&fetcher, &api, github::RECLAIMER, false).await.map(updates::reclaimer::with_a_program),
            Err(why) => Err(why),
        };
        let _ = tx.send(Came::Reclaimer(found));
    });
}

/// Downloads and checks this computer's file of `release` off the loop; it comes back as [`Came::Program`].
pub fn download(rt: &tokio::runtime::Handle, version: &str, release: &Release, asset: &updates::Asset, tx: Sender<Came>, asked: Option<tokio::sync::oneshot::Sender<Reply>>) {
    let (asset, new, version) = (asset.clone(), release.version.clone(), version.to_string());
    let Some(target) = Target::this() else {
        let _ = tx.send(Came::Program { version: new, result: Err("Huragok isn't built for this computer".into()), asked });
        return;
    };
    rt.spawn(async move {
        let result = match updates::fetch::Fetcher::new(&version) {
            Ok(fetcher) => updates::source::program(&fetcher, &asset, target).await,
            Err(why) => Err(why),
        };
        let _ = tx.send(Came::Program { version: new, result, asked });
    });
}

/// The new version put in by the swap (the Mac's `Info.plist` with it): what it replaced is kept beside it. `seen`: the
/// program as it was when this Huragok started. One replaced since (another data folder's Huragok sharing the program
/// updated it, perhaps to a beta this one's settings don't take, or an install put another build there) is never
/// installed over: the update was weighed against the version running, not the one in place, so an older release
/// could go over a newer one, leaving that Huragok's next start on a database its program can't read (the audit of 7
/// December 2026, F10). Starting again runs the one there.
///
/// `Ok` with words to say when the program is in but its app's `Info.plist` couldn't follow: the update goes on (it's
/// handed over and watched as any other), as saying it failed left the new program in place, unwatched, to run at the
/// next start with nothing to put it back (audit 2026-12-07, F11).
///
/// **The Mac's app goes in whole** (`swap::put_app`, the Mac audit of 26 December 2026): every file of the new
/// version's app as it was signed, the app before kept beside it whole (`Huragok.app.old`). Put in a file at a time,
/// the new program sat under the old app's seal with `huragok.old` beside it inside the app, and the seal never held
/// after an update. A portable copy from before 23 December 2026 (its data inside its app) is still updated a file at a
/// time.
pub fn put_in(program: &Path, unpacked: &Unpacked, seen: Option<&Seen>) -> Result<Option<String>, String> {
    if let Some(seen) = seen
        && Seen::of(program).as_ref() != Some(seen)
    {
        return Err(format!(
            "the program at {} isn't the one this Huragok started from any more (another Huragok sharing it, or an install, \
             put another there since); nothing was changed. Start Huragok again to run the one there",
            program.display()
        ));
    }
    if let Some(app) = unpacked.app.as_deref()
        && swap::whole_app(program).is_some()
    {
        let had = swap::kept(program).is_some();
        return match swap::put_app(app, program) {
            Ok(swap::Put::Copied(_)) => Ok(None),
            Ok(swap::Put::Same | swap::Put::Here) => Err("the new version's app is the one already in place; nothing was changed".into()),
            Err(error) => {
                let why = format!("couldn't put the new version's app in place ({error})");
                Err(if had && swap::kept(program).is_none() { format!("{why}; the previous version kept beside it is gone") } else { format!("{why}; nothing was changed") })
            }
        };
    }
    let kept = swap::old(program);
    let had_old = kept.is_file();
    match swap::put_bytes(&unpacked.program, program) {
        Ok(swap::Put::Copied(_)) => {}
        Ok(swap::Put::Same | swap::Put::Here) => return Err("the new version's program is the one already in place; nothing was changed".into()),
        Err(error) => {
            let why = format!("couldn't put the new version in place ({error})");
            return Err(if had_old && !kept.is_file() { format!("{why}; the previous version kept beside it is gone") } else { format!("{why}; nothing was changed") });
        }
    }
    if let Some(plist) = &unpacked.info_plist
        && let Err(error) = swap::put_info_plist(program, plist)
    {
        // The program is in: an Info.plist that didn't follow only shows the old version in Finder
        return Ok(Some(format!("the new version is in, but its app's Info.plist couldn't be written ({error}): Finder may show the version before")));
    }
    Ok(None)
}

/// How long between looks at the new version.
const LOOK: Duration = Duration::from_secs(1);

/// Whether a version has recorded its proof (`installs.proven`), read without holding the database.
fn proven(data: &DataFolder, version: &str) -> bool {
    use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
    let Ok(conn) = Connection::open_with_flags(data.database(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) else {
        return false;
    };
    conn.query_row("SELECT proven FROM installs WHERE version = ?1", [version], |row| row.get::<_, Option<i64>>(0))
        .optional()
        .ok()
        .flatten()
        .flatten()
        .is_some()
}

/// When the host last stopped Huragok (`meta.stopped_by_host`, seconds since 1970), read without holding the database.
fn stopped_by_host(data: &DataFolder) -> Option<i64> {
    use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
    let conn = Connection::open_with_flags(data.database(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    conn.query_row("SELECT value FROM meta WHERE key = 'stopped_by_host'", [], |row| row.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|value| value.parse().ok())
}

/// Seconds since 1970, now.
fn wall_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Whether process `pid` still runs (a zombie is dead).
fn alive(pid: u32) -> bool {
    process::ProcessTable::of(&[pid]).started(pid).is_some()
}

/// Ends one process, never what it started (the servers outlive Huragok, A1).
fn end_one(pid: u32) {
    let Ok(mut system) = sysinfo::System::new() else { return };
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    if let Some(process) = system.process(pid) {
        let _ = process.kill();
    }
}

/// After Huragok has closed for an update: the new version started fresh and watched until it has proven itself, or
/// put back and the previous one started again, saying why (D25). Every step is in the startup log (the database is
/// the new version's while it runs). Returns what came of it, as said.
pub fn hand_over(data: &DataFolder, handover: &Handover) -> String {
    let note = |text: &str| data.note_startup(&format!("HRGK {text}"));
    note(&format!("starting Huragok {} (updated from {}); the servers keep running", handover.version, handover.replaced));
    let began = wall_now();
    let started = Instant::now();
    let pid = match (handover.start)(&handover.program) {
        Ok(pid) => Some(pid),
        Err(error) => {
            note(&format!("couldn't start Huragok {}: {error}", handover.version));
            None
        }
    };
    let mut watching = watch::Watch::new(&handover.version, pid);
    let verdict = loop {
        std::thread::sleep(LOOK);
        let answer = ipc::ask(data, &Request::Status, Duration::from_secs(2)).ok().and_then(|reply| reply.status);
        let look = watch::Look {
            at: started.elapsed(),
            answered: answer.as_ref().map(|status| status.version.clone()),
            pid: answer.as_ref().map(|status| status.pid),
            held: crate::lock::held(data),
            alive: pid.is_some_and(alive),
            proven: proven(data, &handover.version),
        };
        match watching.look(&look) {
            watch::Verdict::Wait => continue,
            verdict => break verdict,
        }
    };
    let (why, running) = match verdict {
        watch::Verdict::PutBack { why, running } => (why, running),
        _ => {
            let said = format!("Huragok {} is up and has proven itself; {} is kept beside it until a newer one is", handover.version, handover.replaced);
            note(&said);
            return said;
        }
    };
    // Gone because the host stopped it (`huragok stop`, the window's Stop): Stop means stop (D19). It isn't a failed
    // start: nothing is put back or started behind the host's stop (audit 2026-12-07, B2)
    if running.is_none() && stopped_by_host(data).is_some_and(|at| at >= began) {
        let said = format!(
            "Huragok {} was stopped by the host before it had proven itself; it stays installed ({} is kept beside it), \
             and starting Huragok starts it",
            handover.version, handover.replaced
        );
        note(&said);
        return said;
    }
    note(&format!("Huragok {} didn't come up: {why}. Putting {} back", handover.version, handover.replaced));
    if let Some(pid) = running {
        end_one(pid);
        let deadline = Instant::now() + Duration::from_secs(30);
        while crate::lock::held(data) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    if crate::lock::held(data) {
        let said = format!(
            "Huragok {} didn't come up ({why}) and something still holds the data folder, so {} wasn't put back: end it \
             (Task Manager, or kill), then start Huragok",
            handover.version, handover.replaced
        );
        note(&said);
        return said;
    }
    if let Err(error) = swap::put_back(&handover.program) {
        let said = format!("Huragok {} didn't come up ({why}), and {} couldn't be put back: {error}", handover.version, handover.replaced);
        note(&said);
        return said;
    }
    // A database this version reads again before anything opens it (05 rule 9): the new one may have raised its schema
    // as it opened it
    let database = database_back(data, handover);
    if let Some(line) = &database {
        note(line);
    }
    let at = wall_now();
    let put_back = notes::Note { version: handover.version.clone(), other: handover.replaced.clone(), why: why.clone(), at };
    match db::Db::open(&data.database()) {
        Ok(db) => {
            let _ = notes::write(db.conn(), notes::PUT_BACK, &put_back);
            let _ = notes::write(db.conn(), notes::FAILED, &put_back);
            let _ = notes::clear(db.conn(), notes::INSTALLED);
        }
        Err(error) => note(&format!("couldn't write why in the database ({error}); it's here instead")),
    }
    let said = format!("Huragok {} didn't come up ({why}), so {} was put back", handover.version, handover.replaced);
    match (handover.start)(&handover.program) {
        Ok(_) => note(&format!("{said} and started again")),
        Err(error) => note(&format!("{said}, but couldn't be started again: {error}. Start Huragok yourself")),
    }
    match database {
        Some(line) => format!("{said}. {line}"),
        None => said,
    }
}

/// After the program was put back: the data folder's database made one this version reads again (05 rule 9, Python's
/// rule that data an older version can't read waits until the new one has proved itself). The new version raised its
/// schema as it opened it, past what this one knows: that database is set aside, never deleted, and the copy the new
/// version kept before its migration put in its place ([`db::put_back`]). What it costs: what the new version wrote
/// while it was tried stays in the one set aside. What was done, as said; `None` when the database is one this
/// version reads (nothing touched).
fn database_back(data: &DataFolder, handover: &Handover) -> Option<String> {
    let (new, back) = (&handover.version, &handover.replaced);
    match db::put_back(&data.database(), new) {
        Ok(db::PutBack::Readable) => None,
        Ok(db::PutBack::Restored { found, copy, aside }) => Some(format!(
            "Huragok {new} had brought the database to schema {found}, which {back} doesn't read: the copy it kept before \
             ({}) is the database again, as it was before {new} started, and the one {new} left is set aside as {} \
             (never deleted). What {new} wrote while it was tried is only there",
            copy.display(),
            aside.display()
        )),
        Ok(db::PutBack::Left { found, why }) => Some(format!(
            "Huragok {new} had brought the database to schema {found}, which {back} doesn't read, and {why}: the database \
             is left as it is, so {back} won't open it. Install {new} again"
        )),
        Err(why) => Some(format!("the database couldn't be made one {back} reads again: {why}")),
    }
}
