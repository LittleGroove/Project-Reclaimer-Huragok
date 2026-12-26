//! `setup::install` and `setup::uninstall` called directly, every place this test's own (a home of its own given as the
//! environment), and the system's tools a stand-in that answers nothing: no task, no unit, no Path is reached.

use std::path::{Path, PathBuf};

use install::autostart::{Call, Ran, Runner};
use install::entry::System;
use install::layout::Layout;
use install::setup::{Plan, set_servers_setting, uninstall};
use service::places::DataFolder;
use service::store::Store;

/// The system's tools: every call refused, nothing run.
struct Nothing;

impl Runner for Nothing {
    fn run(&mut self, _call: &Call) -> std::io::Result<Ran> {
        Ok(Ran { ok: false, said: String::new() })
    }
}

fn root(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join("huragok-setup-tests").join(format!("{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// The environment of a home at `home`, on every system.
fn env_of(home: &Path) -> impl Fn(&str) -> Option<String> + use<> {
    let home = home.to_path_buf();
    move |name: &str| -> Option<String> {
        let path = match name {
            "LOCALAPPDATA" => home.join("AppData").join("Local"),
            "APPDATA" => home.join("AppData").join("Roaming"),
            "USERPROFILE" | "HOME" => home.clone(),
            _ => return None,
        };
        Some(path.display().to_string())
    }
}

/// The default install's plan on this system's layout.
fn plan(layout: &Layout, portable: bool) -> Plan {
    Plan {
        layout: layout.clone(),
        program: layout.program(),
        start: layout.data.clone(),
        default: true,
        data_to: None,
        servers_to: None,
        autostart: None,
        portable,
        bring_from: None,
    }
}

/// A servers folder holding one server, Alpha.
fn with_a_server(servers: &Path) {
    std::fs::create_dir_all(servers.join("Alpha")).unwrap();
    std::fs::write(servers.join("Alpha").join("dedicated.toml"), b"[[server]]\nname = \"Alpha\"\n").unwrap();
}

/// The audit of 7 December 2026, F2: the servers folder uninstalling keeps was read with `Store::open`, and a database
/// it couldn't open (one a newer Huragok raised, a damaged one) was taken to name the default: a servers folder inside
/// the data folder was deleted with it, and the last line named the default folder as "left as it is".
#[test]
fn removing_the_data_never_deletes_the_servers_folder_inside_it_whatever_the_database() {
    let root = root("uninstall-unreadable");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    let data = layout.data.clone();
    let servers = data.join("servers");
    with_a_server(&servers);
    {
        let mut store = Store::open(&DataFolder::new(&data), false).unwrap();
        set_servers_setting(&mut store, &servers);
        // A newer Huragok ran on it since (the program being uninstalled is the older one)
        store.conn().execute("UPDATE meta SET value = '999' WHERE key = 'schema_version'", []).unwrap();
    }
    let this = root.join("elsewhere").join(layout.program().file_name().unwrap());
    let said = uninstall(&plan(&layout, false), &this, &mut Nothing, &env, true, &mut |_| false).said;
    assert!(servers.join("Alpha").join("dedicated.toml").is_file(), "the servers folder is never removed: {said:#?}");
    assert!(!data.join("huragok.db").exists(), "the rest of the data went, as asked: {said:#?}");
    assert!(said.iter().any(|line| line.contains("the servers folder inside it was left as it is")), "{said:#?}");
    assert!(said.last().unwrap().starts_with(&format!("The servers folder {} is left as it is", service::places::plain(&servers).display())), "the right folder named: {said:#?}");

    // A database that can't be read at all: where the servers are isn't known, so the data folder is kept whole
    std::fs::write(data.join("huragok.db"), b"not a database, damaged beyond reading").unwrap();
    std::fs::write(data.join("startup.log"), b"a line").unwrap();
    let done = uninstall(&plan(&layout, false), &this, &mut Nothing, &env, true, &mut |_| false);
    assert!(done.failed, "the data was asked to go and was kept: a step not done, so the command exits 1 (G15)");
    let said = done.said;
    assert!(servers.join("Alpha").join("dedicated.toml").is_file() && data.join("huragok.db").is_file() && data.join("startup.log").is_file(), "{said:#?}");
    // Named as Huragok names a folder, its long form (GitHub's Windows runner's TEMP is in its short 8.3 form)
    let shown = service::places::plain(&data);
    assert!(said.iter().any(|line| line.starts_with(&format!("Kept the data folder {}: its database", shown.display())) && line.contains("couldn't be read")), "{said:#?}");
    assert_eq!(said.last().unwrap(), "The servers folder (the one the database names) is left as it is: uninstalling never deletes it");
    let _ = std::fs::remove_dir_all(&root);
}

/// Decided 24 December 2026: on Windows Huragok starts by itself at login only. An install asked to start at boot there
/// is refused before anything is made (no program put, no data folder, no entry, nothing asked); the same on macOS and
/// Linux goes ahead (their at boot stays). Pure: a Windows layout on any system.
#[test]
fn a_windows_install_never_starts_at_boot_and_makes_nothing_when_asked_to() {
    let root = root("install-windows-boot");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::Windows, &env);
    let new = root.join("Downloads").join(layout.program().file_name().unwrap());
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(&new, b"the program").unwrap();
    let at_boot = Plan { autostart: Some(install::Start::Boot), ..plan(&layout, false) };
    let mut asked = |question: &str| -> bool { panic!("nothing is asked: {question}") };
    let why = install::setup::install(&at_boot, &new, &mut Nothing, &env, &mut asked, &mut |_| panic!("nothing offered")).unwrap_err();
    assert_eq!(why, format!("{}. Nothing was made", install::NO_BOOT_ON_WINDOWS));
    assert!(!layout.program().exists() && !layout.data.exists() && !layout.servers.exists(), "nothing made");
    // What install recommends with nothing set: at login on Windows
    let said = install::setup::install(&plan(&layout, false), &new, &mut Nothing, &env, &mut asked, &mut |_| panic!("nothing offered")).unwrap();
    assert!(
        said.iter().any(|line| line.starts_with("Starts by itself: off. Recommended: `huragok autostart login`, when you sign in (recommended)")),
        "{said:#?}"
    );
    assert!(!said.iter().any(|line| line.contains("autostart boot")), "{said:#?}");
    for system in [System::MacOs, System::Linux] {
        assert!(install::Start::Boot.offered(system), "at boot stays on {}", system.name());
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The servers folder read as the file is names none when its setting is empty, as the service reads it
/// (`Settings::from_rows`): the default, never an empty path kept in its place.
#[test]
fn an_empty_servers_folder_setting_names_the_default() {
    let root = root("servers-setting-empty");
    let data = DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let mut store = Store::open(&data, false).unwrap();
    store.set_setting("", "servers_folder", "\"  \"", 1);
    drop(store);
    assert_eq!(install::setup::servers_setting_as_it_is(&data), Ok(None));
    let _ = std::fs::remove_dir_all(&root);
}

/// A database at the schema before this build's, as an older Huragok left it (and may still be running on).
fn older_database(data: &Path) -> u32 {
    use db::rusqlite::Connection;
    std::fs::create_dir_all(data).unwrap();
    let conn = Connection::open(data.join("huragok.db")).unwrap();
    let older = db::SCHEMA_VERSION - 1;
    for &(number, sql) in db::MIGRATIONS.iter().filter(|(n, _)| *n <= older) {
        conn.execute_batch(sql).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', ?1) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [number.to_string()]).unwrap();
    }
    older
}

/// Decided 2026-12-22 on the audit of 7 December 2026's call 21: a newer build's `install` (or
/// `autostart`) opened the database with the store, which migrated it under an older Huragok still running on it, who
/// then worked on a schema it doesn't know until it started again. Now they read and write what they need as the
/// database is, and the new build's service migrates it at its own start.
#[test]
fn install_and_starting_by_itself_never_migrate_the_database() {
    let root = root("never-migrate");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    let data = DataFolder::new(&layout.data);
    let older = older_database(data.root());
    let new = root.join("Downloads").join(layout.program().file_name().unwrap());
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(&new, b"the newer build").unwrap();
    let said = install::setup::install(&plan(&layout, true), &new, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert_eq!(db::schema_of(&data.database()).unwrap(), older, "left for the new service to migrate: {said:#?}");
    let servers = service::places::plain(&install::setup::portable_servers(&layout.program()));
    assert_eq!(install::setup::servers_setting_as_it_is(&data), Ok(Some(servers.clone())), "what install needs, written as it is");
    assert!(said.iter().any(|line| *line == format!("Servers folder: {} (each server is a folder in it)", servers.display())), "{said:#?}");
    // What starting by itself keeps (its choice, the right it gave) and writes down
    assert!(install::account::set_meta(data.root(), "autostart_chosen", Some("{\"start\": \"boot\", \"at\": 5}")));
    assert_eq!(install::account::meta(data.root(), "autostart_chosen").as_deref(), Some("{\"start\": \"boot\", \"at\": 5}"));
    let granted = install::account::Granted { sid: "S-1-5-21-1-2-3-1001".into(), user: "PC\\host".into(), at: 5 };
    assert!(install::account::note(data.root(), Some(&granted), "gave the right"));
    assert_eq!(install::account::granted(data.root()), Some(granted));
    assert!(install::account::event(data.root(), "autostart.boot_refused", "warning", "refused"));
    assert_eq!(db::schema_of(&data.database()).unwrap(), older, "still as it was");
    // The newer service's own start migrates it
    drop(Store::open(&data, false).unwrap());
    assert_eq!(db::schema_of(&data.database()).unwrap(), db::SCHEMA_VERSION);
    let _ = std::fs::remove_dir_all(&root);
}

/// The audit of 7 December 2026, F5: `install` put the program in place first and opened the data folder's database
/// after; run from a build older than the one that raised its schema, the database refused it ("nothing was changed"),
/// but the program every entry starts was the older build by then, which can't open it at the next start.
#[test]
fn an_install_of_a_build_that_cant_read_the_database_changes_nothing() {
    let root = root("install-older");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    let data = layout.data.clone();
    // The newer build installed and run: its program in place, the database at its schema
    std::fs::create_dir_all(&layout.program_folder).unwrap();
    std::fs::write(layout.program(), b"the newer build").unwrap();
    std::fs::create_dir_all(&data).unwrap();
    {
        let store = Store::open(&DataFolder::new(&data), false).unwrap();
        store.conn().execute("UPDATE meta SET value = '999' WHERE key = 'schema_version'", []).unwrap();
    }
    // An older build's `huragok install` (portable, so nothing is put on the user's Path or Start menu by this test)
    let older = root.join("Downloads").join(layout.program().file_name().unwrap());
    std::fs::create_dir_all(older.parent().unwrap()).unwrap();
    std::fs::write(&older, b"the older build").unwrap();
    let refused = install::setup::install(&plan(&layout, true), &older, &mut Nothing, &env, &mut |_| false, &mut |_| false);
    let error = refused.expect_err("the database is newer than this build reads");
    assert!(error.contains("the database is from a newer Huragok (schema 999") && error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(layout.program()).unwrap(), b"the newer build", "the program is as it was: {error}");
    assert!(!install::program::old(&layout.program()).exists(), "nothing put beside it");
    let _ = std::fs::remove_dir_all(&root);
}

/// The audit of 7 December 2026, F9: `huragok uninstall --data <folder>` took off that install's entry and shortcut,
/// and the installed program with them, which the default install's task, unit or LaunchDaemon runs: at the next boot
/// that entry started a program that wasn't there.
#[test]
fn another_data_folders_uninstall_leaves_the_program_the_default_install_runs() {
    let root = root("uninstall-shared");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    std::fs::create_dir_all(&layout.program_folder).unwrap();
    std::fs::write(layout.program(), b"the installed program").unwrap();
    // The default install, with its data
    std::fs::create_dir_all(&layout.data).unwrap();
    drop(Store::open(&DataFolder::new(&layout.data), false).unwrap());
    // A test install beside it, on the same program
    let test = root.join("test data");
    std::fs::create_dir_all(&test).unwrap();
    let plan = Plan { start: test.clone(), default: false, ..plan(&layout, false) };
    let this = root.join("elsewhere").join(layout.program().file_name().unwrap());
    let said = uninstall(&plan, &this, &mut Nothing, &env, false, &mut |_| false).said;
    assert_eq!(std::fs::read(layout.program()).unwrap(), b"the installed program", "{said:#?}");
    assert!(said.iter().any(|line| line.starts_with(&format!("Kept the program {}: the default data folder's Huragok", layout.program().display()))), "{said:#?}");
    // With no default install, the program goes with the last one
    std::fs::remove_dir_all(&layout.data).unwrap();
    let said = uninstall(&plan, &this, &mut Nothing, &env, false, &mut |_| false).said;
    assert!(!layout.program().exists(), "{said:#?}");
    assert!(said.iter().any(|line| *line == format!("Removed the program {}", layout.program().display())), "{said:#?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Portable (decided 2026-12-22): everything, from Huragok's own files to the servers' files, within its
/// folder. The program, its data and its servers in one folder; on a Mac the folder holds the app, the data beside it,
/// never inside it (the audit of 7 December 2026, I2).
#[test]
fn a_portable_folder_holds_the_program_its_data_and_its_servers_and_a_macs_app_never_holds_the_data() {
    use install::setup::{portable_data, portable_program, portable_root, portable_servers};
    let folder = PathBuf::from("/srv/Huragok One");
    for system in [System::Windows, System::Linux] {
        let program = portable_program(&folder, system);
        assert_eq!(program, folder.join(install::layout::program_name(system)));
        assert_eq!(portable_root(&program), folder);
    }
    let app = portable_program(&folder, System::MacOs);
    assert_eq!(app, folder.join("Huragok.app").join("Contents").join("MacOS").join("huragok"));
    assert_eq!(portable_root(&app), folder, "the folder the app is in");
    assert_eq!(portable_data(&app), folder.join("huragok-data"), "beside the app, never inside it");
    assert_eq!(portable_servers(&app), folder.join("huragok-servers"));
    // App Translocation (an app opened where it was downloaded, still quarantined): refused, saying how
    let moved = PathBuf::from("/private/var/folders/x/T/AppTranslocation/ABCD/d/Huragok.app/Contents/MacOS/huragok");
    assert!(install::setup::portable_refused(&moved).is_some_and(|why| why.contains("App Translocation") && why.contains("xattr")));
    assert_eq!(install::setup::portable_refused(&app), None);
}

/// A downloaded app's files: its program, `Info.plist`, icon and signature's seal, `version` in each.
fn downloaded_app(app: &Path, version: &str) {
    for (path, text) in [
        ("Info.plist", format!("<plist>{version}</plist>")),
        ("MacOS/huragok", format!("the program, {version}")),
        ("Resources/Huragok.icns", format!("the mark, {version}")),
        ("_CodeSignature/CodeResources", format!("the seal of {version}")),
    ] {
        let file = app.join("Contents").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
}

/// The Mac audit of 26 December 2026: installing copied the program alone out of the app (with the quarantine a
/// browser's download leaves on it) into an app made around it, with no seal; uninstalling then left the seal of an
/// app copied whole, a broken `Huragok.app` in Applications. The app goes in whole, the one before kept whole beside
/// it, and uninstalling takes both away. The Mac's places on every system.
#[test]
fn on_a_mac_the_app_is_installed_whole_and_uninstalled_whole() {
    use updates::swap::read_app;
    let root = root("mac-app-whole");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::MacOs, &env);
    let installed = root.join("home").join("Applications").join("Huragok.app");
    assert_eq!(layout.program(), installed.join("Contents").join("MacOS").join("huragok"));
    let first = root.join("Downloads").join("Huragok.app");
    downloaded_app(&first, "1");
    std::fs::write(first.join("Contents").join("MacOS").join("huragok.old"), b"what an older update left").unwrap();
    let this = first.join("Contents").join("MacOS").join("huragok");
    let said = install::setup::install(&plan(&layout, false), &this, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(said.iter().any(|line| line.contains("copied whole, as it was signed")), "{said:#?}");
    assert_eq!(read_app(&installed).unwrap(), read_app(&first).unwrap(), "every file of the app as it was, nothing else");
    assert!(installed.join("Contents").join("_CodeSignature").join("CodeResources").is_file());
    assert!(!installed.join("Contents").join("MacOS").join("huragok.old").exists());
    // A newer download installed over it: the one before kept whole beside it
    let second = root.join("Downloads 2").join("Huragok.app");
    downloaded_app(&second, "2");
    let said = install::setup::install(&plan(&layout, false), &second.join("Contents").join("MacOS").join("huragok"), &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    let old_app = root.join("home").join("Applications").join("Huragok.app.old");
    assert!(said.iter().any(|line| line.contains(&format!("the one before is kept beside it ({})", old_app.display()))), "{said:#?}");
    assert_eq!(read_app(&installed).unwrap(), read_app(&second).unwrap());
    assert_eq!(read_app(&old_app).unwrap(), read_app(&first).unwrap());
    // Run from the installed app: it's there already
    let said = install::setup::install(&plan(&layout, false), &layout.program(), &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(said.iter().any(|line| line.contains("(this is it)")), "{said:#?}");
    // Uninstalled: the app, its seal and the one kept beside it, all gone; the downloads untouched
    let done = uninstall(&plan(&layout, false), &first.join("Contents").join("MacOS").join("huragok"), &mut Nothing, &env, false, &mut |_| false);
    assert!(!installed.exists() && !old_app.exists(), "{:#?}", done.said);
    assert!(first.join("Contents").join("_CodeSignature").join("CodeResources").is_file() && second.join("Contents").join("MacOS").join("huragok").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

/// The Mac audit of 26 December 2026: an uninstall whose LaunchDaemon couldn't be taken off (the administrator's
/// password turned down, or no terminal and no window to ask in) went on to take the program away, leaving a daemon
/// launchd starts again every 10 seconds, for good, on a program that isn't there (F9's rule: an entry never starts a
/// program that's gone). It stops instead, saying how to finish, and takes nothing else away, the data included.
#[test]
fn an_uninstall_whose_start_at_boot_cant_be_taken_off_takes_nothing_else_away() {
    let root = root("mac-daemon-left");
    let env = env_of(&root.join("home"));
    let mut layout = Layout::of(System::MacOs, &env);
    layout.daemons = Some(root.join("LaunchDaemons"));
    let downloaded = root.join("Downloads").join("Huragok.app");
    downloaded_app(&downloaded, "1");
    let this = downloaded.join("Contents").join("MacOS").join("huragok");
    install::setup::install(&plan(&layout, false), &this, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    let autostart = plan(&layout, false).autostart(&env);
    let daemon = autostart.daemon_file().unwrap();
    std::fs::create_dir_all(daemon.parent().unwrap()).unwrap();
    std::fs::write(&daemon, autostart.text(install::Start::Boot)).unwrap();
    assert_eq!(autostart.state(&mut Nothing), install::Start::Boot);
    // Every tool refused: macOS's administrator prompt doesn't go through
    let done = uninstall(&plan(&layout, false), &this, &mut Nothing, &env, true, &mut |_| false);
    assert!(done.failed, "{:#?}", done.said);
    assert!(done.said.iter().any(|line| line.starts_with("Couldn't take off starting by itself")), "{:#?}", done.said);
    assert!(done.said.iter().any(|line| line.starts_with("Nothing else was taken away") && line.contains("in Terminal, where sudo asks")), "{:#?}", done.said);
    assert!(daemon.is_file() && layout.program().is_file(), "the daemon still runs a program that's there: {:#?}", done.said);
    assert!(layout.data.is_dir(), "the data kept too, though its removal was asked: {:#?}", done.said);
    let _ = std::fs::remove_dir_all(&root);
}

/// The Mac rehearsal's finding of 26 December 2026: `huragok install --autostart login|boot` beside the Python
/// Huragok's start-at-login item (the same names as this install's entry on macOS and Linux) was refused after the
/// program was put in and the data folder made, saying to turn the item off by hand, which `takeover --undo` can't put
/// back (on Linux it exited 1; on a Mac at boot, then at login instead, were refused and the install stood). Starting
/// by itself is held until the takeover, as the window's first start holds it: the install goes through, the Python
/// item is untouched, nothing is set or started, and what to run after the takeover is said.
#[test]
fn an_install_beside_the_python_versions_item_holds_starting_by_itself_until_the_takeover() {
    for system in [System::Linux, System::MacOs] {
        for start in [install::Start::Boot, install::Start::Login] {
            let root = root(&format!("held-{}-{}", system.name(), start.word()));
            // As a host's own session has it: who the entry would run as
            let home = env_of(&root.join("home"));
            let env = move |name: &str| if name == "USER" { Some("u".to_string()) } else { home(name) };
            let mut layout = Layout::of(system, &env);
            layout.daemons = Some(root.join("LaunchDaemons"));
            layout.lingering = Some(root.join("linger"));
            let item = layout.python_startup.clone().unwrap();
            let python = "[Unit]\nDescription=Huragok\n\n[Service]\nExecStart=\"/home/u/huragok/start.sh\" start --no-menu\n<string>/Users/u/huragok/start.sh</string>\n";
            std::fs::create_dir_all(item.parent().unwrap()).unwrap();
            std::fs::write(&item, python).unwrap();
            let downloaded = root.join("Downloads").join(layout.program().file_name().unwrap());
            std::fs::create_dir_all(downloaded.parent().unwrap()).unwrap();
            std::fs::write(&downloaded, b"the program").unwrap();
            let asked = Plan { autostart: Some(start), ..plan(&layout, false) };
            let said = install::setup::install(&asked, &downloaded, &mut Nothing, &env, &mut |_| false, &mut |_| panic!("nothing offered")).unwrap();
            let held = said.last().unwrap();
            assert!(held.starts_with(&format!("Starting by itself ({}) waits for the takeover", start.said())), "{system:?}: {said:#?}");
            assert!(held.ends_with(&format!("After `huragok takeover`, run `huragok autostart {}`", start.word())), "{said:#?}");
            assert!(layout.program().is_file() && layout.data.join("huragok.db").is_file(), "the install went through: {said:#?}");
            assert_eq!(std::fs::read_to_string(&item).unwrap(), python, "the Python Huragok's item untouched");
            assert_eq!(asked.autostart(&env).state(&mut Nothing), install::Start::Off, "nothing set");
            assert!(!root.join("LaunchDaemons").exists(), "no LaunchDaemon either");
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

/// A Mac's portable copy from before 23 December 2026 kept its data inside its app: it keeps working (found, its entry
/// runs its program), and a copy laid out the new way wins.
#[test]
fn a_portable_copy_laid_out_the_old_way_keeps_working() {
    use install::setup::{first_launch, is_portable, old_portable_data, portable_program_of, start_folder};
    let root = root("old-portable");
    let program = root.join("Huragok.app").join("Contents").join("MacOS").join("huragok");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, b"the program").unwrap();
    let old = old_portable_data(&program).unwrap();
    assert_eq!(old, program.parent().unwrap().join("huragok-data"));
    std::fs::create_dir_all(&old).unwrap();
    assert_eq!(start_folder(Some(&program)), old, "found where it was");
    assert!(is_portable(&program));
    let layout = Layout::of(System::MacOs, &env_of(&root.join("home")));
    assert!(!first_launch(&layout, &program), "never asked again");
    // The program as Huragok names it, its long form (GitHub's Windows runner's TEMP is in its short 8.3 form)
    let named = service::places::plain(&program);
    assert_eq!(portable_program_of(&old, System::MacOs), Some(named.clone()), "its entry runs its program");
    // Laid out the new way too: the new place wins
    std::fs::create_dir_all(root.join("huragok-data")).unwrap();
    assert_eq!(start_folder(Some(&program)), root.join("huragok-data"));
    assert_eq!(portable_program_of(&root.join("huragok-data"), System::MacOs), Some(named));
    let _ = std::fs::remove_dir_all(&root);
}

/// Swapping both ways, twice (decided 2026-12-22: portable to installed, and installed
/// to portable), with the fixer's finding of 2026-12-23: the servers that were in Huragok's own folder come along, and
/// the installed copy goes once its data is in a portable folder.
#[test]
fn portable_and_installed_swap_both_ways_twice_the_data_and_huragoks_own_servers_coming_along() {
    let root = root("swap");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    let downloaded = root.join("Downloads").join(layout.program().file_name().unwrap());
    std::fs::create_dir_all(downloaded.parent().unwrap()).unwrap();
    std::fs::write(&downloaded, b"the program").unwrap();
    let portable = |folder: &Path, bring: Option<PathBuf>| {
        let program = install::setup::portable_program(folder, System::this());
        Plan { program: program.clone(), start: install::setup::portable_data(&program), default: false, portable: true, bring_from: bring, ..plan(&layout, false) }
    };
    let setting = |data: &Path| install::setup::servers_setting_as_it_is(&DataFolder::new(data)).unwrap().unwrap();
    // A portable copy in a folder picked, with a server and a setting of its own
    let first = root.join("Portable One");
    let said = install::setup::install(&portable(&first, None), &downloaded, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(install::setup::portable_program(&first, System::this()).is_file(), "copied into the folder: {said:#?}");
    assert!(first.join("huragok-data").join("huragok.db").is_file());
    assert_eq!(setting(&first.join("huragok-data")), service::places::plain(&first.join("huragok-servers")));
    with_a_server(&first.join("huragok-servers"));
    Store::open(&DataFolder::new(&first.join("huragok-data")), false).unwrap().set_setting("", "name", "\"Test Super\"", 1);
    let mut from = first.clone();
    for round in 1..=2 {
        // Portable to installed: the data and its own servers come along to the installed places
        let program = install::setup::portable_program(&from, System::this());
        let installed = Plan { bring_from: Some(from.join("huragok-data")), ..plan(&layout, false) };
        let said = install::setup::install(&installed, &program, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
        assert!(layout.data.join("huragok.db").is_file() && !from.join("huragok-data").exists(), "round {round}: {said:#?}");
        assert!(layout.servers.join("Alpha").join("dedicated.toml").is_file(), "round {round}: the servers came along: {said:#?}");
        assert!(!from.join("huragok-servers").exists(), "round {round}: {said:#?}");
        assert_eq!(setting(&layout.data), service::places::plain(&layout.servers), "round {round}");
        assert!(said.iter().any(|line| line.contains("they were in Huragok's own folder, so they came along")), "round {round}: {said:#?}");
        // Installed to portable, in another folder: the data, the servers, and the installed copy goes
        let next = root.join(format!("Portable {}", round + 1));
        let said = install::setup::install(&portable(&next, Some(layout.data.clone())), &layout.program(), &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
        assert!(next.join("huragok-data").join("huragok.db").is_file() && !layout.data.exists(), "round {round}: {said:#?}");
        assert!(next.join("huragok-servers").join("Alpha").join("dedicated.toml").is_file() && !layout.servers.exists(), "round {round}: {said:#?}");
        assert_eq!(setting(&next.join("huragok-data")), service::places::plain(&next.join("huragok-servers")), "round {round}");
        let gone = install::setup::retire_installed(&layout, &install::setup::portable_program(&next, System::this()), &mut Nothing, &env, &mut |_| false);
        assert!(!layout.program().exists(), "round {round}: the installed copy went: {gone:#?}");
        let store = Store::open(&DataFolder::new(&next.join("huragok-data")), false).unwrap();
        assert!(store.settings("").iter().any(|(key, value)| key == "name" && value == "\"Test Super\""), "round {round}: the same data");
        drop(store);
        from = next;
    }
    // Servers that aren't in Huragok's own folder (the live ones) stay where they are, said
    let live = root.join("live servers");
    with_a_server(&live);
    install::setup::set_servers_setting_as_it_is(&DataFolder::new(&from.join("huragok-data")), &live).unwrap();
    let program = install::setup::portable_program(&from, System::this());
    let installed = Plan { bring_from: Some(from.join("huragok-data")), ..plan(&layout, false) };
    let said = install::setup::install(&installed, &program, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(live.join("Alpha").join("dedicated.toml").is_file(), "{said:#?}");
    assert_eq!(setting(&layout.data), service::places::plain(&live));
    assert!(said.iter().any(|line| line.contains("stays where it is: it isn't in Huragok's own folder")), "{said:#?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The audit of 7 December 2026, F9, the other way (a fix of 2026-12-23): uninstalling the default install
/// removed the program a `--data` install's shortcut runs.
#[test]
fn the_default_installs_uninstall_keeps_the_program_another_installs_shortcut_may_run() {
    if System::this() == System::MacOs {
        return; // no shortcuts on a Mac: listed for the host
    }
    let root = root("uninstall-default-shared");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    std::fs::create_dir_all(&layout.program_folder).unwrap();
    std::fs::write(layout.program(), b"the installed program").unwrap();
    let names = install::entry::names(&root.join("test data").to_string_lossy(), false);
    let theirs = install::program::shortcut_file(&layout, &names).unwrap();
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    let text = install::entry::desktop_file(&layout.program().to_string_lossy(), Some(&root.join("test data").to_string_lossy()), "huragok-test");
    std::fs::write(&theirs, text).unwrap();
    let this = root.join("elsewhere").join(layout.program().file_name().unwrap());
    let said = uninstall(&plan(&layout, false), &this, &mut Nothing, &env, false, &mut |_| false).said;
    assert!(layout.program().is_file(), "{said:#?}");
    assert!(said.iter().any(|line| line.starts_with(&format!("Kept the program {}: another Huragok install's shortcut", layout.program().display()))), "{said:#?}");
    std::fs::remove_file(&theirs).unwrap();
    let said = uninstall(&plan(&layout, false), &this, &mut Nothing, &env, false, &mut |_| false).said;
    assert!(!layout.program().exists(), "{said:#?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The rule for an installed copy (decided 2026-12-16 and 2026-12-18): an entry in Windows' Settings › Apps whose Uninstall
/// runs `huragok uninstall`, its icon named outright; and with the install's places moved for a test (`LOCALAPPDATA` or
/// `APPDATA` not the account's own), Settings › Apps is left alone.
#[test]
fn an_installed_copys_apps_entry_names_its_icon_and_uninstall_and_a_sandbox_is_left_alone() {
    let program = PathBuf::from(r"C:\Users\x\AppData\Local\Programs\Huragok\huragok.exe");
    let entry = install::program::apps_entry(&program, None, "0.8.0");
    assert_eq!(entry.name, "Huragok");
    assert_eq!(entry.icon, format!("{},0", program.display()));
    assert_eq!(entry.uninstall, format!("\"{}\" uninstall", program.display()));
    assert_eq!(entry.folder, program.parent().unwrap().display().to_string());
    let other = install::program::apps_entry(&program, Some(Path::new(r"D:\Test Data")), "0.8.0");
    assert_eq!(other.name, r"Huragok (D:\Test Data)");
    assert!(other.uninstall.ends_with(r#" uninstall --data "D:\Test Data""#), "{}", other.uninstall);
    let text = entry.text();
    assert!(text.contains("DisplayIcon=") && text.contains("NoModify=1\nNoRepair=1\n"), "{text}");
    let home = |local: &str, roaming: &str| {
        let (local, roaming) = (local.to_string(), roaming.to_string());
        move |name: &str| match name {
            "USERPROFILE" => Some(r"C:\Users\x".to_string()),
            "LOCALAPPDATA" => Some(local.clone()),
            "APPDATA" => Some(roaming.clone()),
            _ => None,
        }
    };
    if cfg!(windows) {
        assert_eq!(install::autostart::sandboxed(&home(r"C:\Users\x\AppData\Local", r"c:\users\x\appdata\roaming\")), None, "the account's own");
    }
    assert!(install::autostart::sandboxed(&home(r"C:\Temp\sandbox\local", r"C:\Users\x\AppData\Roaming")).is_some_and(|why| why.contains("LOCALAPPDATA")));
    assert!(install::autostart::sandboxed(&home(r"C:\Users\x\AppData\Local", r"C:\Temp\roaming")).is_some_and(|why| why.contains("APPDATA")));
}

/// Installing writes the Apps entry (Windows) and uninstalling takes it away, through the system's tools.
#[test]
fn installing_writes_the_apps_entry_and_uninstalling_takes_it_away() {
    #[derive(Default)]
    struct Apps(Vec<String>);
    impl Runner for Apps {
        fn run(&mut self, _call: &Call) -> std::io::Result<Ran> {
            Ok(Ran { ok: false, said: String::new() })
        }
        fn set_apps_entry(&mut self, key: &str, entry: &install::autostart::AppsEntry) -> Result<(), String> {
            self.0.push(format!("set {key}: {}", entry.uninstall));
            Ok(())
        }
        fn remove_apps_entry(&mut self, key: &str) -> Result<bool, String> {
            self.0.push(format!("remove {key}"));
            Ok(true)
        }
    }
    let root = root("apps-entry");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::Windows, &env);
    let this = root.join("Downloads").join("huragok.exe");
    std::fs::create_dir_all(this.parent().unwrap()).unwrap();
    std::fs::write(&this, b"the program").unwrap();
    let mut apps = Apps::default();
    let said = install::setup::install(&plan(&layout, false), &this, &mut apps, &env, &mut |_| false, &mut |_| false).unwrap();
    assert_eq!(apps.0, vec![format!("set Huragok: \"{}\" uninstall", layout.program().display())], "{said:#?}");
    assert!(said.iter().any(|line| line.starts_with("Settings › Apps: Huragok")), "{said:#?}");
    let done = uninstall(&plan(&layout, false), &this, &mut apps, &env, false, &mut |_| false);
    assert!(!done.failed, "every step done, so the command exits 0 (G15): {:#?}", done.said);
    let said = done.said;
    assert_eq!(apps.0.last().map(String::as_str), Some("remove Huragok"), "{said:#?}");
    assert!(said.iter().any(|line| line == "Removed its entry in Settings › Apps"), "{said:#?}");
    // A portable copy has none
    let mut portable = Apps::default();
    let folder = root.join("Portable");
    let program = install::setup::portable_program(&folder, System::Windows);
    let plan = Plan { program: program.clone(), start: install::setup::portable_data(&program), default: false, portable: true, ..plan(&layout, false) };
    install::setup::install(&plan, &this, &mut portable, &env, &mut |_| false, &mut |_| false).unwrap();
    uninstall(&plan, &this, &mut portable, &env, false, &mut |_| false);
    assert!(portable.0.is_empty(), "{:?}", portable.0);
    let _ = std::fs::remove_dir_all(&root);
}

/// A second Huragok pointed at servers another Huragok has is refused before anything is made: no program put in its
/// folder, no data folder, nothing left behind (the switch's rehearsal, 2026-12-23: a refused second instance left its
/// `huragok.exe` and a data folder there). Servers nobody has install as ever.
#[test]
fn an_install_onto_another_huragoks_servers_is_refused_before_anything_is_made() {
    let root = root("claimed");
    let env = env_of(&root.join("home"));
    let layout = Layout::of(System::this(), &env);
    // The first Huragok: its settings naming its servers, and its claim on them
    let servers = root.join("servers");
    with_a_server(&servers);
    let first = DataFolder::new(&root.join("One").join("huragok-data"));
    std::fs::create_dir_all(first.root()).unwrap();
    {
        let mut store = Store::open(&first, false).unwrap();
        install::setup::set_servers_setting_in(&mut store, &first, &servers);
    }
    service::claim::take(&servers, &first, "0.8.0", 1).unwrap();
    // A second, portable in a folder of its own, named the same servers
    let folder = root.join("Two");
    let program = install::setup::portable_program(&folder, layout.system);
    let start = install::setup::portable_data(&program);
    let second = Plan { program: program.clone(), start, default: false, servers_to: Some(servers.clone()), ..plan(&layout, true) };
    let this = root.join("Downloads").join(layout.program().file_name().unwrap());
    std::fs::create_dir_all(this.parent().unwrap()).unwrap();
    std::fs::write(&this, b"the build").unwrap();
    let why = install::setup::install(&second, &this, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap_err();
    assert!(why.contains("another Huragok's") && why.contains(&first.root().display().to_string()) && why.ends_with("Nothing was made"), "{why}");
    assert!(!folder.exists(), "no program, no data folder: nothing left behind");
    assert_eq!(service::claim::claimant(&servers).map(|data| service::places::plain(&data)), Some(first.root().to_path_buf()), "still the first's");
    // The first's own data brought along (a switch to a portable folder), naming the same servers: its own, never refused
    let folder = root.join("Three");
    let program = install::setup::portable_program(&folder, layout.system);
    let switch = Plan { program: program.clone(), start: install::setup::portable_data(&program), bring_from: Some(first.root().to_path_buf()), ..second.clone() };
    install::setup::install(&switch, &this, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(switch.data().database().is_file() && !first.database().exists(), "the data came along");
    // Servers of its own: installed as ever
    let program = install::setup::portable_program(&root.join("Two"), layout.system);
    let own = Plan { servers_to: Some(root.join("Two").join("huragok-servers")), ..second };
    install::setup::install(&own, &this, &mut Nothing, &env, &mut |_| false, &mut |_| false).unwrap();
    assert!(program.is_file() && own.data().database().is_file());
    let _ = std::fs::remove_dir_all(&root);
}
