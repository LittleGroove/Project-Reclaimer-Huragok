//! Huragok's own updates as the fleet runs them (D25), against a fake GitHub (`updates::fake`): asked to install, the
//! release looked for again, this computer's file downloaded and checked, the program swapped with the previous one
//! kept, Huragok closing for the new one with the servers left running; a wrong checksum, a release with no build here
//! and the takeover's guard changing nothing and saying why; and a new version that dies at once put back within the
//! limit, the previous one started again and saying why as it starts. The Python version's `updates/test_updates.py`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use service::fleet::Fleet;
use service::ipc::{Reply, Request};
use service::say::Out;
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use service::unit::Msg;
use service::updates::{Handover, Setup, Start};
use updates::fake::GitHub;
use updates::github::HURAGOK as REPOSITORY;
use updates::unpack::make;
use updates::{Target, notes};

const NEW: &str = "99.0.0";
const OLD_PROGRAM: &[u8] = b"MZ the version running now, padded out past sixty-four bytes so it reads as a program....";

/// This computer's build of `version`, as a release carries it: (its file's name, its contents).
fn build(version: &str) -> (String, Vec<u8>) {
    let target = Target::this().unwrap();
    let program = make::program(target.system, version);
    match target.system {
        updates::System::Windows => ("huragok.exe".into(), program),
        updates::System::MacOs => (
            format!("Huragok-{version}-macos-arm64.zip"),
            make::zip(&[("Huragok.app/Contents/MacOS/huragok", &program), ("Huragok.app/Contents/Info.plist", version.as_bytes())]),
        ),
        updates::System::Linux => (format!("huragok-{version}-linux-x64.tar.gz"), make::tar_gz(&[("huragok", &program)])),
    }
}

fn release(github: &GitHub, version: &str, beta: bool) {
    let (name, bytes) = build(version);
    github.release(REPOSITORY, &format!("rust-v{version}"), beta, &[(&name, &bytes)]);
}

struct Run {
    root: PathBuf,
    rt: tokio::runtime::Runtime,
    tx: Sender<Msg>,
    fleet: Option<JoinHandle<Option<Handover>>>,
    program: PathBuf,
    started: Arc<Mutex<Vec<PathBuf>>>,
    /// How many times the new version's icon files were written (the installed program's [`Setup::icons`]).
    icons: Arc<Mutex<usize>>,
}

impl Run {
    /// A fleet with no servers, told GitHub is `github` and the program an update replaces is its own copy.
    fn new(test: &str, github: &GitHub, settings: &[(&str, &str)]) -> Run {
        let root = std::env::temp_dir().join("huragok-service-rules").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("servers")).unwrap();
        let program = root.join("program").join(if cfg!(windows) { "huragok.exe" } else { "huragok" });
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, OLD_PROGRAM).unwrap();
        let data = service::DataFolder::new(&root.join("data"));
        std::fs::create_dir_all(data.root()).unwrap();
        let store = Store::open(&data, false).unwrap();
        for (key, value) in settings {
            store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('', ?1, ?2, 0)", [key, value]).unwrap();
        }
        drop(store);
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let mut run = Run { root, rt, tx: channel().0, fleet: None, program, started: Arc::new(Mutex::new(Vec::new())), icons: Arc::new(Mutex::new(0)) };
        run.start(github);
        run
    }

    fn data(&self) -> service::DataFolder {
        service::DataFolder::new(&self.root.join("data"))
    }

    fn start_closure(&self) -> Start {
        let started = self.started.clone();
        Arc::new(move |program: &Path| {
            started.lock().unwrap().push(program.to_path_buf());
            Ok(0)
        })
    }

    fn start(&mut self, github: &GitHub) {
        let data = self.data();
        let store = Store::open(&data, false).unwrap();
        let settings = Settings::from_rows(&store.settings(HURAGOK));
        let backend = process::Backend::new().unwrap();
        let (tx, rx) = channel();
        let (handle, back, servers) = (self.rt.handle().clone(), tx.clone(), self.root.join("servers"));
        let (icons, icon) = (self.icons.clone(), self.root.join("Huragok.icns"));
        let icons: service::updates::Icons = Arc::new(move || {
            *icons.lock().unwrap() += 1;
            Ok(vec![icon.clone()])
        });
        let setup = Setup { api: github.base.clone(), program: Some(self.program.clone()), start: self.start_closure(), first_look: None, icons: Some(icons) };
        self.fleet = Some(std::thread::spawn(move || {
            let mut fleet = Fleet::new(data, servers, settings, store, Arc::new(backend), handle, (back, rx), Out { echo: false });
            fleet.updates_with(setup);
            fleet.boot();
            fleet.run();
            fleet.take_handover()
        }));
        self.tx = tx;
    }

    fn ask(&self, request: Request) -> Reply {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.tx.send(Msg::Ask { request, reply }).unwrap();
        answer.blocking_recv().unwrap()
    }

    /// The fleet's end, as it closes by itself for an update, with what it hands over.
    fn ended(&mut self) -> Option<Handover> {
        let fleet = self.fleet.take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !fleet.is_finished() {
            assert!(Instant::now() < deadline, "the fleet never closed for the update");
            std::thread::sleep(Duration::from_millis(50));
        }
        fleet.join().unwrap()
    }

    fn close(&mut self) {
        let _ = self.tx.send(Msg::Close { reply: None });
        if let Some(fleet) = self.fleet.take() {
            let _ = fleet.join();
        }
    }

    fn events(&self, kind: &str) -> Vec<String> {
        let db = db::Db::open(&self.data().database()).unwrap();
        let mut statement = db.conn().prepare("SELECT text FROM events WHERE kind = ?1 ORDER BY id").unwrap();
        statement.query_map([kind], |row| row.get::<_, String>(0)).unwrap().flatten().collect()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn asked_it_installs_the_new_version_by_the_swap_keeping_the_previous_and_closes_for_it_leaving_the_servers_running() {
    // test_updates.py::test_installing_when_asked_then_starting_again, ::test_update_asked_from_outside_restarts_with_the_servers_left_running
    let github = GitHub::start();
    release(&github, NEW, false);
    let mut run = Run::new("update-installs", &github, &[]);
    let looked = run.ask(Request::Update { install: false });
    assert!(looked.ok && looked.message.contains(&format!("Update available: Huragok {NEW}")), "{}", looked.message);
    assert!(looked.message.contains("`huragok update`"), "how to install it: {}", looked.message);
    let status = run.ask(Request::Status).status.unwrap();
    assert_eq!(status.update.text, format!("Huragok {NEW} is out"));
    assert!(status.update.can_install && !status.update.installing);
    let installed = run.ask(Request::Update { install: true });
    assert!(installed.ok, "{}", installed.message);
    assert!(installed.message.contains("the servers keep running"), "{}", installed.message);
    let handover = run.ended().expect("the new version handed over");
    assert_eq!(handover.version, NEW);
    assert_eq!(handover.program, run.program);
    let (_, bytes) = build(NEW);
    let new_program = updates::unpack::unpack(&build(NEW).0, &bytes, Target::this().unwrap().system).unwrap().program;
    assert_eq!(std::fs::read(&run.program).unwrap(), new_program, "the new version is in place");
    assert_eq!(std::fs::read(updates::swap::old(&run.program)).unwrap(), OLD_PROGRAM, "the previous one kept beside it");
    let db = db::Db::open(&run.data().database()).unwrap();
    assert_eq!(notes::read(db.conn(), notes::INSTALLED).map(|n| (n.version, n.other)), Some((NEW.into(), env!("CARGO_PKG_VERSION").into())));
    assert!(run.events("update.installed").iter().any(|line| line.starts_with(&format!("Installed Huragok {NEW}"))));
    assert!(github.asked().iter().filter(|path| path.ends_with("/releases?per_page=100&page=1")).count() >= 2, "asked again before installing");
    assert!(!github.asked().iter().any(|path| path.ends_with("/releases/latest")), "never GitHub's latest: the Python version's");
}

#[test]
fn a_download_that_doesnt_match_githubs_checksum_changes_nothing_and_isnt_tried_again_by_itself() {
    // test_updates.py::test_a_checksum_mismatch_is_refused, ::test_a_failed_self_update_isnt_tried_again_at_every_server_start
    let github = GitHub::start();
    release(&github, NEW, false);
    github.wrong_checksum(&build(NEW).0);
    let mut run = Run::new("update-checksum", &github, &[("updates.auto", "true")]);
    let refused = run.ask(Request::Update { install: true });
    assert!(!refused.ok && refused.message.contains("doesn't match GitHub's checksum; nothing was changed"), "{}", refused.message);
    assert_eq!(std::fs::read(&run.program).unwrap(), OLD_PROGRAM, "nothing changed");
    assert!(!updates::swap::old(&run.program).exists());
    let update = run.ask(Request::Status).status.unwrap().update;
    assert_eq!(update.text, format!("Huragok {NEW} didn't install: Install tries again"));
    assert!(update.failed.starts_with(NEW));
    run.close();
    let db = db::Db::open(&run.data().database()).unwrap();
    assert_eq!(notes::read(db.conn(), notes::FAILED).map(|n| n.version), Some(NEW.into()), "remembered through a restart");
}

#[test]
fn beta_is_off_unless_the_host_turns_it_on_and_a_release_with_no_build_here_is_said_never_installed() {
    // test_updates.py::test_beta_is_off_unless_the_host_turns_it_on_and_the_service_asks_as_it_says
    let github = GitHub::start();
    release(&github, "0.9.0-beta.1", true);
    let run = Run::new("update-beta-off", &github, &[]);
    let looked = run.ask(Request::Update { install: false });
    assert!(looked.ok && looked.message.contains("is the newest version"), "{}", looked.message);
    drop(run);
    let run = Run::new("update-beta-on", &github, &[("updates.beta", "true")]);
    let looked = run.ask(Request::Update { install: false });
    assert!(looked.message.contains("Huragok 0.9.0-beta.1 (a beta: updates.beta is on)"), "{}", looked.message);
    drop(run);
    github.release(REPOSITORY, "rust-v99.1.0", false, &[("huragok-for-another-computer.dmg", b"not this one's")]);
    let run = Run::new("update-no-build", &github, &[]);
    let refused = run.ask(Request::Update { install: true });
    assert!(!refused.ok && refused.message.contains("has no build for"), "{}", refused.message);
    assert_eq!(std::fs::read(&run.program).unwrap(), OLD_PROGRAM);
}

/// The audit of 7 December 2026, F10: two data folders' Huragoks share one installed program, and the other one updated
/// it since this one started (to a beta, its own setting). This one's update was weighed against the version it runs,
/// never the program in place, so it put an older release over the newer one (on Linux and macOS the renames go
/// through), and the other's next start ran a program that can't read the database its beta raised. A program
/// replaced since this Huragok started is never installed over: said, nothing changed.
#[test]
fn a_program_replaced_since_huragok_started_is_never_installed_over() {
    let github = GitHub::start();
    release(&github, NEW, false);
    let run = Run::new("update-replaced", &github, &[]);
    assert!(run.ask(Request::Status).status.is_some(), "this Huragok has started (and seen its program)");
    // The other Huragok's own update, by the same swap: the program this one runs kept beside it
    let theirs: &[u8] = b"MZ the other Huragok's newer version, put in by its own update, padded out past sixty-four bytes...";
    updates::swap::put_bytes(theirs, &run.program).unwrap();
    let refused = run.ask(Request::Update { install: true });
    assert!(!refused.ok, "{}", refused.message);
    assert!(refused.message.contains("isn't the one this Huragok started from any more") && refused.message.contains("Start Huragok again"), "{}", refused.message);
    assert_eq!(std::fs::read(&run.program).unwrap(), theirs, "the other's version is left in place");
    assert_eq!(std::fs::read(updates::swap::old(&run.program)).unwrap(), OLD_PROGRAM, "and the one it kept beside it");
}

#[test]
fn nothing_is_installed_while_the_takeover_holds_updates_back() {
    let github = GitHub::start();
    release(&github, NEW, false);
    let mut run = Run::new("update-held", &github, &[]);
    run.close();
    {
        let db = db::Db::open(&run.data().database()).unwrap();
        notes::hold(db.conn(), "the takeover from the Python version is running").unwrap();
    }
    run.start(&github);
    let refused = run.ask(Request::Update { install: true });
    assert_eq!(refused.message, "Nothing is installed while the takeover from the Python version is running.");
    assert!(!refused.ok);
    assert_eq!(run.ask(Request::Status).status.unwrap().update.held, "the takeover from the Python version is running");
    assert_eq!(std::fs::read(&run.program).unwrap(), OLD_PROGRAM);
}

/// A program that ends at once, whatever it's given (`exit 1`).
fn dies_at_once() -> Start {
    Arc::new(|_: &Path| {
        let mut command = if cfg!(windows) {
            let mut command = std::process::Command::new("cmd.exe");
            command.args(["/C", "exit 1"]);
            command
        } else {
            std::process::Command::new("false")
        };
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        command.spawn().map(|child| child.id())
    })
}

#[test]
fn a_new_version_that_dies_at_once_is_put_back_within_the_limit_and_says_why_as_the_previous_one_starts() {
    // D25: one that can't start within 2 minutes is put back by itself, saying why (the Python start loop's put_back)
    let github = GitHub::start();
    let mut run = Run::new("update-put-back", &github, &[]);
    run.close();
    let data = run.data();
    updates::swap::put_bytes(b"MZ the new version, which won't start", &run.program).unwrap();
    let restarted = Arc::new(Mutex::new(0));
    let counted = restarted.clone();
    let dies = dies_at_once();
    let start: Start = Arc::new(move |program: &Path| {
        let mut count = counted.lock().unwrap();
        *count += 1;
        if *count == 1 { dies(program) } else { Ok(0) } // the second start is the previous version's, put back
    });
    let handover = Handover { program: run.program.clone(), version: NEW.into(), replaced: env!("CARGO_PKG_VERSION").into(), start };
    let began = Instant::now();
    let said = service::updates::hand_over(&data, &handover);
    assert!(began.elapsed() < updates::watch::UP_WITHIN, "within the limit: {:?}", began.elapsed());
    assert!(said.contains("didn't come up (it ended at once, without coming up), so"), "{said}");
    assert_eq!(*restarted.lock().unwrap(), 2, "the previous version started again");
    assert_eq!(std::fs::read(&run.program).unwrap(), OLD_PROGRAM, "the previous version is back");
    assert!(!updates::swap::old(&run.program).exists());
    // A schema it reads (05 rule 9): the database isn't touched
    let files: Vec<String> = std::fs::read_dir(data.root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!files.iter().any(|name| name.contains(".after-") || name.contains(".before-")) && !said.contains("schema"), "{files:?} {said}");
    // The previous version, started again, says why, and doesn't try that version again by itself
    run.start(&github);
    let update = run.ask(Request::Status).status.unwrap().update;
    assert!(update.failed.starts_with(&format!("{NEW}: it ended at once")), "{update:?}");
    run.close();
    let put_back = run.events("update.put_back");
    assert_eq!(put_back.len(), 1, "{put_back:?}");
    assert!(put_back[0].starts_with(&format!("Huragok {NEW} didn't come up (it ended at once, without coming up), so {} was put back", env!("CARGO_PKG_VERSION"))));
    let startup = std::fs::read_to_string(data.startup_log()).unwrap_or_default();
    assert!(startup.contains(&format!("starting Huragok {NEW}")) && startup.contains("Putting"), "every step in the startup log: {startup}");
}

#[test]
fn a_new_version_that_raised_the_databases_schema_and_died_is_put_back_with_the_copy_it_kept_before() {
    // 05 rule 9 (Python's rule 5: data an older version can't read waits until the new one has proved itself): the new
    // version brought the database to a schema the previous one doesn't read as it opened it, then didn't come up.
    // Without the copy the previous version, started again, refused its database for good. Putting the new one back
    // puts back the copy it kept before its migration; what it wrote is kept in the one set aside, never deleted
    let github = GitHub::start();
    let mut run = Run::new("update-put-back-schema", &github, &[]);
    run.close();
    let data = run.data();
    let database = data.database();
    updates::swap::put_bytes(b"MZ the new version, which raises the schema, then won't start", &run.program).unwrap();
    let future = db::SCHEMA_VERSION + 1;
    let dies = dies_at_once();
    let restarted = Arc::new(Mutex::new(0));
    let (counted, opened) = (restarted.clone(), database.clone());
    let start: Start = Arc::new(move |program: &Path| {
        let mut count = counted.lock().unwrap();
        *count += 1;
        if *count > 1 {
            return Ok(0); // the previous version's start, put back
        }
        // As the new version opens it: the copy kept first (as `db::Db::open_unfolded` keeps it), then its schema
        // raised and a row written, left in its log as the data folder's database is left
        let conn = db::rusqlite::Connection::open(&opened).unwrap();
        conn.set_db_config(db::rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
        conn.execute("VACUUM INTO ?1", [db::copy_before(&opened, NEW).to_string_lossy()]).unwrap();
        conn.execute("UPDATE meta SET value = ?1 WHERE key = 'schema_version'", [future.to_string()]).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('tried', 'written by the new version while it was tried')", []).unwrap();
        drop(conn);
        dies(program)
    });
    let handover = Handover { program: run.program.clone(), version: NEW.into(), replaced: env!("CARGO_PKG_VERSION").into(), start };
    let said = service::updates::hand_over(&data, &handover);
    assert!(said.contains("didn't come up (it ended at once, without coming up), so"), "{said}");
    assert!(said.contains(&format!("Huragok {NEW} had brought the database to schema {future}")) && said.ends_with(&format!("What {NEW} wrote while it was tried is only there")), "{said}");
    assert_eq!(*restarted.lock().unwrap(), 2, "the previous version started again");
    assert_eq!(std::fs::read(&run.program).unwrap(), OLD_PROGRAM, "the previous version is back");
    // It opens its database again, as it was before the new one started, with the put-back's notes in it
    assert_eq!(db::schema_of(&database).unwrap(), db::SCHEMA_VERSION);
    run.start(&github);
    let update = run.ask(Request::Status).status.unwrap().update;
    assert!(update.failed.starts_with(&format!("{NEW}: it ended at once")), "{update:?}");
    run.close();
    assert_eq!(run.events("update.put_back").len(), 1);
    let tried = |path: &Path| {
        let conn = db::rusqlite::Connection::open_with_flags(path, db::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        conn.query_row("SELECT count(*) FROM meta WHERE key = 'tried'", [], |r| r.get::<_, i64>(0)).unwrap()
    };
    assert_eq!(tried(&database), 0);
    // What the new version wrote is in the one set aside, its log moved with it; the copy is the database now
    let aside = data.root().join(format!("huragok.db.after-{NEW}"));
    assert_eq!((db::schema_of(&aside).unwrap(), tried(&aside)), (future, 1));
    assert!(!db::copy_before(&database, NEW).exists());
    let startup = std::fs::read_to_string(data.startup_log()).unwrap_or_default();
    assert!(startup.contains(&format!("is the database again, as it was before {NEW} started")), "every step in the startup log: {startup}");
}

/// A process standing in for the new version's: nothing it does matters, only that it runs.
fn stand_in() -> std::process::Child {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("ping");
        c.args(["-n", "120", "127.0.0.1"]);
        c
    } else {
        let mut c = std::process::Command::new("sleep");
        c.arg("120");
        c
    };
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.spawn().expect("a stand-in process")
}

/// The host stops Huragok (`huragok stop`, the window's Stop) in the minutes a new version is still proving itself:
/// the version that installed it, still watching, took the stop for a failed start, put itself back in place of the
/// new one, marked the new one failed and started itself again, behind the host's stop (D19: Stop means stop). Now
/// the new version stays installed and nothing is started (audit 2026-12-07, B2). A stand-in plays the new version: it
/// holds the data folder, answers as the new version for 5 s, then the host's stop comes (`meta.stopped_by_host`, as
/// the fleet's close writes it) and it ends.
#[test]
fn the_hosts_stop_of_a_new_version_still_proving_itself_is_never_taken_for_a_failed_start() {
    use interprocess::local_socket::traits::tokio::Listener as _;
    let github = GitHub::start();
    let mut run = Run::new("update-host-stop", &github, &[]);
    run.close();
    let data = run.data();
    updates::swap::put_bytes(b"MZ the new version, stopped by the host as it proves itself", &run.program).unwrap();
    let starts = Arc::new(Mutex::new(0));
    let (counted, data_for_start) = (starts.clone(), data.clone());
    let start: Start = Arc::new(move |_: &Path| {
        let mut count = counted.lock().unwrap();
        *count += 1;
        if *count > 1 {
            return Ok(1); // a start of the version put back: counted, nothing run
        }
        let mut child = stand_in();
        let pid = child.id();
        let data = data_for_start.clone();
        std::thread::spawn(move || {
            let lock = service::lock::take(&data).expect("the new version holds the data folder");
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let listener = service::ipc::listen(&data).unwrap();
                let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                loop {
                    tokio::select! {
                        accepted = listener.accept() => {
                            if let Ok(stream) = accepted {
                                let mut stream = tokio::io::BufReader::new(stream);
                                if service::ipc::read_request(&mut stream).await.is_ok() {
                                    let status = service::ipc::Status { version: NEW.into(), pid, ..Default::default() };
                                    let reply = Reply { ok: true, status: Some(status), ..Default::default() };
                                    let _ = service::ipc::write_reply(&mut stream, &reply).await;
                                }
                            }
                        }
                        _ = tokio::time::sleep_until(deadline) => break,
                    }
                }
            });
            // The host's stop: its close writes when, then lets go of everything
            let mut store = Store::open(&data, false).unwrap();
            store.set_stopped_by_host(Some(jiff::Timestamp::now().as_second()));
            drop(store);
            drop(lock);
            let _ = child.kill();
            let _ = child.wait();
        });
        Ok(pid)
    });
    let handover = Handover { program: run.program.clone(), version: NEW.into(), replaced: env!("CARGO_PKG_VERSION").into(), start };
    let said = service::updates::hand_over(&data, &handover);
    assert!(said.contains(&format!("Huragok {NEW} was stopped by the host before it had proven itself; it stays installed")), "{said}");
    assert_eq!(std::fs::read(&run.program).unwrap(), b"MZ the new version, stopped by the host as it proves itself", "never put back: {said}");
    assert_eq!(std::fs::read(updates::swap::old(&run.program)).unwrap(), OLD_PROGRAM, "the version before kept beside it");
    assert_eq!(*starts.lock().unwrap(), 1, "nothing started behind the host's stop: {said}");
    let db = db::Db::open(&data.database()).unwrap();
    assert!(notes::read(db.conn(), notes::FAILED).is_none() && notes::read(db.conn(), notes::PUT_BACK).is_none(), "never marked failed");
}

/// A version that proved itself once on this database, installed again (after going back to an older build), proves
/// itself afresh: its proof from before ended the watch at once, so a start that now failed was never put back (audit
/// 2026-12-07, F12).
#[test]
fn a_version_installed_again_proves_itself_afresh() {
    let github = GitHub::start();
    release(&github, NEW, false);
    let mut run = Run::new("update-proven-before", &github, &[]);
    run.close();
    {
        let db = db::Db::open(&run.data().database()).unwrap();
        db.conn().execute("INSERT INTO installs (version, installed, proven) VALUES (?1, 1, 2)", [NEW]).unwrap();
    }
    run.start(&github);
    let installed = run.ask(Request::Update { install: true });
    assert!(installed.ok, "{}", installed.message);
    run.ended().expect("the new version handed over");
    let db = db::Db::open(&run.data().database()).unwrap();
    let proven: Option<i64> = db.conn().query_row("SELECT proven FROM installs WHERE version = ?1", [NEW], |r| r.get(0)).unwrap();
    assert_eq!(proven, None, "its proof from before taken back");
}

/// The Mac: the program swapped in but its app's `Info.plist` couldn't follow. It was said "Update failed, still on X"
/// with the new program already in place, never handed over or watched: the next start ran it untested. Now it's a
/// warning and the update goes on (audit 2026-12-07, F11).
#[test]
fn an_info_plist_that_cant_follow_the_program_is_a_warning_and_the_update_goes_on() {
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("update-plist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let contents = root.join("Huragok.app").join("Contents");
    let program = contents.join("MacOS").join("huragok");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, OLD_PROGRAM).unwrap();
    std::fs::write(contents.join("Info.plist"), b"the version before's").unwrap();
    std::fs::create_dir_all(contents.join("Info.plist.new")).unwrap(); // where it's written first: a folder, so it can't be
    // A release's file with no app in it (as one from before 26 December 2026 is read): a file at a time
    let unpacked = updates::unpack::Unpacked { program: b"the new version".to_vec(), info_plist: Some(b"the new version's".to_vec()), app: None };
    let put = service::updates::put_in(&program, &unpacked, None);
    let in_place = std::fs::read(&program).unwrap();
    let kept = std::fs::read(updates::swap::old(&program)).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    let warning = put.expect("the program is in: no failure").expect("a warning");
    assert!(warning.contains("Info.plist couldn't be written"), "{warning}");
    assert_eq!((in_place.as_slice(), kept.as_slice()), (b"the new version".as_slice(), OLD_PROGRAM));
}

/// The Mac audit of 26 December 2026: an update put the new program and its `Info.plist` under the old app's seal and
/// kept `huragok.old` inside the app, so the app's seal never held after an update. The new version's app goes in
/// whole, the one before kept whole beside it, and a put-back brings that one back whole. A portable copy from before
/// 23 December 2026, its data inside its app, is updated a file at a time still, its data never moved.
#[test]
fn on_a_mac_the_new_versions_app_goes_in_whole_and_the_one_before_is_kept_whole_beside_it() {
    use updates::swap::{AppFile, read_app};
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("update-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let app_of = |version: &str| -> Vec<AppFile> {
        let file = |path: &str, bytes: String| AppFile { path: path.into(), bytes: bytes.into_bytes(), mode: updates::swap::usual_mode(path) };
        vec![
            file("Contents/Info.plist", format!("<plist>{version}</plist>")),
            file("Contents/MacOS/huragok", format!("program {version}")),
            file("Contents/Resources/Huragok.icns", "the mark".into()),
            file("Contents/_CodeSignature/CodeResources", format!("the seal of {version}")),
        ]
    };
    let app = root.join("Applications").join("Huragok.app");
    let program = app.join("Contents").join("MacOS").join("huragok");
    updates::swap::put_app(&app_of("1"), &program).unwrap();
    let new = updates::unpack::Unpacked { program: b"program 2".to_vec(), info_plist: Some(b"<plist>2</plist>".to_vec()), app: Some(app_of("2")) };
    let seen = service::updates::Seen::of(&program);
    assert_eq!(service::updates::put_in(&program, &new, seen.as_ref()), Ok(None));
    let (now, before) = (read_app(&app).unwrap(), read_app(&root.join("Applications").join("Huragok.app.old")).unwrap());
    assert!(!program.with_file_name("huragok.old").exists(), "nothing kept inside the app");
    assert_eq!(updates::swap::kept(&program), Some(root.join("Applications").join("Huragok.app.old")));
    let again = service::updates::put_in(&program, &new, None);
    updates::swap::put_back(&program).unwrap();
    let back = read_app(&app).unwrap();
    // An old portable copy, its data inside its app beside the program: a file at a time, its data where it was
    let old_portable = root.join("old-portable").join("Huragok.app");
    let inside = old_portable.join("Contents").join("MacOS").join("huragok");
    std::fs::create_dir_all(inside.with_file_name("huragok-data")).unwrap();
    std::fs::write(inside.with_file_name("huragok-data").join("huragok.db"), b"its database").unwrap();
    std::fs::write(&inside, OLD_PROGRAM).unwrap();
    let put = service::updates::put_in(&inside, &new, None);
    let (program_now, data) = (std::fs::read(&inside).unwrap(), std::fs::read(inside.with_file_name("huragok-data").join("huragok.db")).unwrap());
    let aside = root.join("old-portable").join("Huragok.app.old").exists();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!((now, before), (app_of("2"), app_of("1")));
    assert!(again.unwrap_err().contains("the one already in place"), "the same app again: nothing to do");
    assert_eq!(back, app_of("1"), "put back whole");
    assert_eq!(put, Ok(None));
    assert_eq!((program_now.as_slice(), data.as_slice()), (b"program 2".as_slice(), b"its database".as_slice()));
    assert!(!aside, "its app (and its data) never moved aside");
}

#[test]
fn just_updated_it_writes_its_install_icon_files_from_its_own_mark_as_it_first_starts() {
    // Decided 2026-12-03: a future change to the mark needs no reinstall
    let github = GitHub::start();
    let mut run = Run::new("update-icons", &github, &[]);
    run.ask(Request::Status);
    assert_eq!(*run.icons.lock().unwrap(), 0, "an ordinary start writes nothing");
    run.close();
    // The update before it left its note: this version was just installed
    {
        let db = db::Db::open(&run.data().database()).unwrap();
        let note = notes::Note { version: env!("CARGO_PKG_VERSION").into(), other: "0.7.9".into(), why: String::new(), at: 1 };
        notes::write(db.conn(), notes::INSTALLED, &note).unwrap();
    }
    run.start(&github);
    run.ask(Request::Status);
    assert_eq!(*run.icons.lock().unwrap(), 1, "written once, as it first starts");
    let said = run.events("update.icons");
    assert!(said.iter().any(|line| line.starts_with("Its icon and entries are this version's own now: ") && line.ends_with("Huragok.icns")), "{said:?}");
    run.close();
    run.start(&github);
    run.ask(Request::Status);
    assert_eq!(*run.icons.lock().unwrap(), 1, "the note is taken: the next start writes nothing");
}
