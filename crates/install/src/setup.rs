//! `huragok install` and `huragok uninstall` as plans carried out: each step said in words, in order, so the command
//! prints them and the tests read them.
//!
//! Install: the program in its folder (or where it already is), the data folder (moved, with its pointer, if asked),
//! the servers folder as a setting in the database (always written out, so a start by the system never depends on the
//! environment), the shortcut (on Linux with its icon), and starting by itself if asked. Uninstall, with Huragok
//! stopped first: starting by itself taken off, the shortcut and its icon, the program; the data only when the host
//! says so; **never the servers folder.**

use std::path::{Path, PathBuf};

use service::places::{self, DataFolder};
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};

use crate::Start;
use crate::autostart::{Autostart, BootRefused, Runner};
use crate::entry::System;
use crate::folders::{self, ServersMove};
use crate::layout::Layout;
use crate::program::{self, Put, Removed};

/// One install, as the command line and the setup questions decided it.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Where everything goes.
    pub layout: Layout,
    /// The program's file (the layout's, or in `--program`'s folder).
    pub program: PathBuf,
    /// The data folder as it's named (the default, or `--data`'s); its pointer is followed for the data itself.
    pub start: PathBuf,
    /// `start` is the default data folder.
    pub default: bool,
    /// Move the data here (`--data-folder`).
    pub data_to: Option<PathBuf>,
    /// The servers folder (`--servers-folder`, or the setup's answer).
    pub servers_to: Option<PathBuf>,
    /// Starting by itself (`--autostart`, or the setup's answer); `None` leaves it as it is.
    pub autostart: Option<Start>,
    /// Portable (D20): run from its folder, everything in it (the program, its data, its servers unless named), no
    /// shortcut, no Settings › Apps entry, nothing elsewhere but starting by itself if chosen.
    pub portable: bool,
    /// The data to bring along, switching between installed and portable: moved in when the data folder has none.
    pub bring_from: Option<PathBuf>,
}

impl Plan {
    /// The data folder `start` means now.
    pub fn data(&self) -> DataFolder {
        DataFolder::new(&places::resolve(&self.start))
    }

    /// The entry for starting by itself, from the environment `env` gives.
    pub fn autostart(&self, env: &dyn Fn(&str) -> Option<String>) -> Autostart {
        Autostart::new(&self.layout, &self.program, &self.start, self.default, env)
    }
}

/// The portable data folder's name, in the portable folder (D20).
pub const PORTABLE_DATA: &str = places::PORTABLE_DATA;
/// The portable servers folder's name, in the portable folder, unless setup names another.
pub const PORTABLE_SERVERS: &str = "huragok-servers";
/// The Mac's app's name, in the portable folder as in `~/Applications`.
pub const APP: &str = "Huragok.app";

/// The portable folder a program is in (decided 2026-12-22: everything, from Huragok's own
/// files to the servers' files, within its folder): the program's own folder on Windows and Linux; on a Mac the folder the app is in
/// (`<folder>/Huragok.app/Contents/MacOS/huragok`), never inside the app, where replacing the app would delete the data
/// (the audit of 7 December 2026, I2).
pub fn portable_root(program: &Path) -> PathBuf {
    match crate::program::bundle_of(program) {
        Some(bundle) => bundle.parent().unwrap_or(Path::new(".")).to_path_buf(),
        None => program.parent().unwrap_or(Path::new(".")).to_path_buf(),
    }
}

/// The program in the portable folder `folder` on `system`: `huragok.exe` or `huragok` in it, or on a Mac its app
/// (`Huragok.app/Contents/MacOS/huragok`).
pub fn portable_program(folder: &Path, system: System) -> PathBuf {
    match system {
        System::MacOs => folder.join(APP).join("Contents").join("MacOS").join(crate::layout::program_name(system)),
        _ => folder.join(crate::layout::program_name(system)),
    }
}

/// A portable program's data folder: in its portable folder.
pub fn portable_data(program: &Path) -> PathBuf {
    portable_root(program).join(PORTABLE_DATA)
}

/// A portable program's servers folder by default: in its portable folder.
pub fn portable_servers(program: &Path) -> PathBuf {
    portable_root(program).join(PORTABLE_SERVERS)
}

/// Where a Mac's portable copy kept its data before 23 December 2026: inside its app, beside the program
/// (`Huragok.app/Contents/MacOS/huragok-data`, I2). Still found, so such a copy keeps working, and brought out into the
/// portable folder by `huragok install --portable`. `None` for a program that isn't in an app.
pub fn old_portable_data(program: &Path) -> Option<PathBuf> {
    crate::program::bundle_of(program).map(|_| program.parent().unwrap_or(Path::new(".")).join(PORTABLE_DATA))
}

/// The portable program whose data folder is `data` (`<folder>/huragok-data`, or a Mac app's old place inside it),
/// when it's there: what an entry for starting by itself runs, and what starts its service.
pub fn portable_program_of(data: &Path, system: System) -> Option<PathBuf> {
    let data = places::plain(data);
    if data.file_name().is_none_or(|name| name != PORTABLE_DATA) {
        return None;
    }
    let folder = data.parent()?;
    let program = portable_program(folder, system);
    if program.is_file() {
        return Some(program);
    }
    // A bare program in the folder (an older `--program`, or a Mac's program run outside an app)
    let bare = folder.join(crate::layout::program_name(system));
    if bare.is_file() {
        return Some(bare);
    }
    // The Mac's old place: the data inside the app, beside the program
    let program = folder.join(crate::layout::program_name(system));
    (crate::program::bundle_of(&program).is_some() && program.is_file()).then_some(program)
}

/// The program an entry for starting by itself runs for the data folder `data`: its portable program when it's a
/// portable copy's, else the installed one.
pub fn program_for(layout: &Layout, data: &Path) -> PathBuf {
    portable_program_of(data, layout.system).unwrap_or_else(|| layout.program())
}

/// Why a portable copy can't run from where `program` is, if it can't: on a Mac an app opened where it was downloaded,
/// still quarantined, runs from a read-only copy macOS makes at a random place (App Translocation), where its folders
/// can't be made and wouldn't be found again (I2).
pub fn portable_refused(program: &Path) -> Option<String> {
    let text = program.to_string_lossy();
    text.contains("/AppTranslocation/").then(|| {
        "macOS runs this app from a read-only copy of its own (App Translocation, as it does for an app opened where it \
         was downloaded): a portable copy can't keep its folders there. Move Huragok.app into the folder it should run \
         from (Finder: drag it there), or take the quarantine off (`xattr -dr com.apple.quarantine Huragok.app`), then \
         open it again"
            .to_string()
    })
}

/// The data folder this program runs with when no `--data` names one: the portable one in its folder once that exists
/// (D20: the choice, remembered), or a Mac's portable copy's from before, inside its app (I2); otherwise the installed
/// default.
pub fn start_folder(this: Option<&Path>) -> PathBuf {
    let Some(this) = this else { return places::default_data() };
    if let Some(portable) = Some(portable_data(this)).filter(|folder| folder.is_dir()) {
        return portable;
    }
    match old_portable_data(this).filter(|folder| folder.is_dir()) {
        Some(old) => old,
        None => places::default_data(),
    }
}

/// Whether `program` is a portable copy: its data folder is in its folder (or, a Mac's from before, inside its app).
pub fn is_portable(program: &Path) -> bool {
    portable_data(program).is_dir() || old_portable_data(program).is_some_and(|old| old.is_dir())
}

/// Whether this is a first launch (D20): the program isn't in its install place, has no data in its folder, and the
/// installed data folder has no database. Then the window asks: install it as a program, or run it from a folder.
pub fn first_launch(layout: &Layout, this: &Path) -> bool {
    let installed = std::fs::canonicalize(this).ok() == std::fs::canonicalize(layout.program()).ok() && layout.program().is_file();
    let portable = is_portable(this);
    let data = DataFolder::new(&places::resolve(&layout.data));
    !installed && !portable && !data.database().exists()
}

/// The servers folder a data folder's settings name, if any.
pub fn servers_setting(store: &Store) -> Option<PathBuf> {
    Settings::from_rows(&store.settings(HURAGOK)).servers_folder
}

/// Sets the servers folder in a data folder's settings, its whole path.
pub fn set_servers_setting(store: &mut Store, folder: &Path) {
    write_servers_setting(store, &folder.to_string_lossy());
}

/// Sets the servers folder in the settings of the data folder `data`: relative to a portable copy's folder when it's
/// inside it ([`places::servers_setting_text`]), so the folder carried elsewhere keeps its servers; whole otherwise.
pub fn set_servers_setting_in(store: &mut Store, data: &DataFolder, folder: &Path) {
    write_servers_setting(store, &places::servers_setting_text(data.root(), folder));
}

fn write_servers_setting(store: &mut Store, text: &str) {
    let value = serde_json::Value::String(text.to_string()).to_string();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64);
    store.set_setting(HURAGOK, "servers_folder", &value, now);
}

/// The servers folder a data folder uses now: its setting, or the default. Read as the file is, never migrated
/// ([`servers_setting_as_it_is`]): a Huragok still running on it may be an older build (decided 2026-12-22
/// to the audit of 7 December 2026's call 21).
pub fn servers_folder(data: &DataFolder, layout: &Layout) -> PathBuf {
    let setting = servers_setting_as_it_is(data).ok().flatten();
    places::plain(&setting.unwrap_or_else(|| layout.servers.clone()))
}

/// Sets the servers folder in a data folder's database as the file is, never migrated: one that isn't there yet is
/// made, at this build's schema.
pub fn set_servers_setting_as_it_is(data: &DataFolder, folder: &Path) -> Result<(), String> {
    if !data.database().exists() {
        let mut store = Store::open(data, false).map_err(|error| format!("couldn't open the database: {error}"))?;
        set_servers_setting_in(&mut store, data, folder);
        return Ok(());
    }
    let conn = crate::account::as_it_is(data, true).ok_or_else(|| format!("couldn't open the database {}", data.database().display()))?;
    let value = serde_json::Value::String(places::servers_setting_text(data.root(), folder)).to_string();
    conn.execute(
        "INSERT INTO settings (scope, key, value, changed) VALUES (?1, 'servers_folder', ?2, ?3)
         ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value, changed = excluded.changed",
        db::rusqlite::params![HURAGOK, value, crate::account::now()],
    )
    .map(drop)
    .map_err(|error| format!("couldn't write the servers folder into the database: {error}"))
}

/// The servers folder a data folder's database names, read as the file is: never migrated, so a database a newer
/// Huragok raised reads too. `Ok(None)`: no database, or it names none (the default is used). `Err`: why it couldn't be
/// read (damaged, not a database), when where the servers are isn't known.
pub fn servers_setting_as_it_is(data: &DataFolder) -> Result<Option<PathBuf>, String> {
    use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
    let database = data.database();
    if !database.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|error| error.to_string())?;
    let value: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE scope = ?1 AND key = 'servers_folder'", [HURAGOK], |row| row.get(0))
        .optional()
        .map_err(|error| error.to_string())?;
    match value {
        None => Ok(None),
        // An empty one names none, as the service reads it (`Settings::from_rows`): the default
        // A relative one is in the portable folder the data folder is in, as the service reads it
        Some(json) => serde_json::from_str::<String>(&json)
            .map(|folder| {
                Some(PathBuf::from(folder))
                    .filter(|folder| !folder.as_os_str().to_string_lossy().trim().is_empty())
                    .map(|folder| places::servers_of(data.root(), &folder))
            })
            .map_err(|_| format!("its servers_folder setting reads {json}")),
    }
}

/// Every process running a program from inside `folder` (a server, started by Huragok or by hand): its number and
/// program. A server's files can't move while it runs. A program is named as it was started: Windows says a program
/// started by its short 8.3 path (`C:\Users\ZQTEST~1\…`, as GitHub's runner's `TEMP` is, 25 December 2026) by that
/// path, and `folder` is made plain (its long form), so a program whose words aren't the folder's is made plain too
/// before it's told apart: a server started so was never found, and its folder would have been moved from under it.
pub fn running_in(folder: &Path) -> Vec<(u32, PathBuf)> {
    let folder = places::plain(folder);
    let key = |path: &Path| if cfg!(windows) { PathBuf::from(path.to_string_lossy().to_lowercase()) } else { path.to_path_buf() };
    let inside = key(&folder);
    let Ok(mut system) = sysinfo::System::new() else { return Vec::new() };
    let refresh = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh);
    let is_inside = |exe: &Path| key(exe).starts_with(&inside) || key(&places::plain(exe)).starts_with(&inside);
    let mut found: Vec<(u32, PathBuf)> = system
        .processes()
        .iter()
        .filter(|(_, process)| process.thread_kind().is_none())
        .filter_map(|(pid, process)| process.exe().filter(|exe| is_inside(exe)).map(|exe| (pid.as_u32(), exe.to_path_buf())))
        .collect();
    found.sort();
    found
}

/// Says why a folder's servers can't move now, if they can't.
fn servers_busy(folder: &Path) -> Option<String> {
    let running = running_in(folder);
    if running.is_empty() {
        return None;
    }
    let list: Vec<String> = running.iter().take(4).map(|(pid, exe)| format!("{} (process {pid})", exe.display())).collect();
    Some(format!(
        "{} still running from {}: stop them first (`huragok server stop all`), then Huragok (`huragok stop`): {}",
        if running.len() == 1 { "a server is".to_string() } else { format!("{} programs are", running.len()) },
        folder.display(),
        list.join(", ")
    ))
}

/// Moves (or points) the servers folder of `data` to `to`: Huragok must be stopped, and nothing may run from the
/// folder when anything moves. `as_is` points at servers already there. The setting is written on success.
pub fn move_servers(data: &DataFolder, layout: &Layout, to: &Path, as_is: bool) -> Result<Vec<String>, String> {
    if service::lock::held(data) {
        return Err("Huragok is running for this data folder: stop it first (`huragok stop`; the servers keep running)".into());
    }
    let from = servers_folder(data, layout);
    let to = places::plain(to);
    // Another Huragok's servers (portable copies side by side): never two on the same servers
    if let Some(why) = service::claim::refusal(&to, data) {
        return Err(why);
    }
    let plan = ServersMove { from: from.clone(), to: to.clone(), as_is };
    if !as_is && !places::same_place(&from, &to) && !folders::empty(&from) && let Some(why) = servers_busy(&from) {
        return Err(why);
    }
    let said = folders::move_servers(&plan)?;
    std::fs::create_dir_all(data.root()).map_err(|error| format!("couldn't make {}: {error}", data.root().display()))?;
    let mut store = Store::open(data, false).map_err(|error| format!("couldn't open the database: {error}"))?;
    set_servers_setting_in(&mut store, data, &to);
    Ok(said)
}

/// Carries out an install: each step, said. `confirm` asks the user before their account is changed (on Windows,
/// taking back "Log on as a batch job" an earlier copy gave for its task at boot): their yes. `instead` is asked, when
/// starting at boot can't be set up on macOS, whether to start at login instead: the install itself goes on either way,
/// the refusal said. At boot on Windows is refused before anything is made (decided 24 December 2026).
pub fn install(
    plan: &Plan,
    this: &Path,
    runner: &mut dyn Runner,
    env: &dyn Fn(&str) -> Option<String>,
    confirm: &mut dyn FnMut(&str) -> bool,
    instead: &mut dyn FnMut(&BootRefused) -> bool,
) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    // A choice this system doesn't offer (at boot on Windows) refuses the install before anything is made
    if let Some(start) = plan.autostart
        && !start.offered(plan.layout.system)
    {
        return Err(format!("{}. Nothing was made", crate::NO_BOOT_ON_WINDOWS));
    }
    // A database this build can't read stops it before anything changes: with the program put in first, every entry
    // would start a build that refuses its database, while the command said nothing was changed (an older build's
    // install over a newer one's data: the audit of 7 December 2026, F5)
    let databases = std::iter::once(plan.data().database()).chain(plan.bring_from.as_deref().map(|from| from.join(service::places::DATABASE)));
    for database in databases {
        db::readable(&database).map_err(|error| format!("couldn't open the database {}: {error}", database.display()))?;
    }
    // A portable copy run in place from macOS's read-only copy of the app (I2): refused before anything is made
    if plan.portable
        && places::same_place(&places::plain(this), &places::plain(&plan.program))
        && let Some(why) = portable_refused(&plan.program)
    {
        return Err(why);
    }
    // A servers folder another Huragok has (its claim standing) refuses the install before anything is made: a second
    // instance refused there left its program and a data folder behind (the switch's rehearsal, 2026-12-23)
    // (Servers whose claim names the data being brought along, switching installed and portable, are this one's)
    let brought = |claimed: &Path| plan.bring_from.as_deref().is_some_and(|from| places::same_place(&places::plain(claimed), &places::plain(&places::resolve(from))));
    if let Some(to) = &plan.servers_to
        && let Some(why) = service::claim::refusal(&places::plain(to), &plan.data())
        && !service::claim::claimant(&places::plain(to)).is_some_and(|claimed| brought(&claimed))
    {
        return Err(format!("{why}. Nothing was made"));
    }
    // Starting by itself beside the Python Huragok's start-at-login item, which has this entry's names on macOS and
    // Linux: held until the takeover (which turns that item off, keeping it to put back), as the window's first start
    // holds it, and said with what to run then. Set here, it was refused after the program was put in and the data
    // folder made, saying to turn the item off by hand, which `takeover --undo` can't put back (the Mac rehearsal's
    // finding, 26 December 2026)
    let held = plan.autostart.filter(|start| *start != Start::Off).and_then(|start| plan.autostart(env).python_in_the_way().map(|item| (start, item)));
    // The program. On a Mac, the app it runs from, whole (the Mac audit of 26 December 2026): every file as it was
    // signed, so the seal holds, and none of the quarantine a browser's download left on it (copied out alone, the
    // program kept that, in an app made around it with no seal)
    let shown = plan.program.display();
    let mut whole = program::whole_app_from(this, &plan.program);
    let put = match &whole {
        Some(app) => match program::put_app_from(app, &plan.program) {
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                said.push(format!("The app {} isn't copied whole ({error}): its program is put in alone", app.display()));
                whole = None;
                program::put(this, &plan.program)
            }
            put => put,
        },
        None => program::put(this, &plan.program),
    };
    match put {
        Ok(Put::Here) if plan.portable => said.push(format!("Huragok runs from {shown} (portable: this is it)")),
        Ok(Put::Here) => said.push(format!("Huragok is installed at {shown} (this is it)")),
        Ok(Put::Same) => said.push(format!("Huragok is installed at {shown} (this same build)")),
        Ok(Put::Copied(false)) => said.push(format!("Put Huragok at {shown}")),
        Ok(Put::Copied(true)) => said.push(format!(
            "Put this build at {shown}; the one before is kept beside it ({}). A Huragok running goes on with the one it started with until it's started again",
            program::kept(&plan.program).unwrap_or_else(|| program::old(&plan.program)).display()
        )),
        Err(error) => return Err(format!("couldn't put Huragok at {shown}: {error}")),
    }
    match whole {
        Some(_) => {
            if let Some(bundle) = program::bundle_of(&plan.program) {
                said.push(format!(
                    "The app: {} (copied whole, as it was signed; without the quarantine a browser's download puts on it, so macOS doesn't ask about this copy again)",
                    bundle.display()
                ));
            }
        }
        None => match program::make_bundle(&plan.program, env!("CARGO_PKG_VERSION")) {
            Ok(Some(bundle)) => said.push(format!(
                "The app: {} ({}; or run `xattr -dr com.apple.quarantine {}`)",
                bundle.display(),
                program::OPEN_UNSIGNED,
                bundle.display()
            )),
            Ok(None) => {}
            Err(error) => said.push(format!("couldn't make the app around the program: {error}")),
        },
    }
    // On the user's PATH, so `huragok` works in any terminal (D27): installed only, never a portable copy
    if !plan.portable {
        said.extend(crate::path::add(plan.layout.system, &plan.program, runner, env));
    }
    // The data folder
    if let Some(to) = &plan.data_to {
        said.extend(folders::move_data(&plan.start, to)?);
    }
    // Switching between installed and portable (D20, decided 2026-12-22: between portable and a normal
    // install): the data comes along, and the servers folder it names, worked out where the data was (a portable copy
    // names its own relative to its folder)
    let mut brought: Option<(PathBuf, PathBuf)> = None;
    if let Some(from) = plan.bring_from.as_deref().filter(|from| from.join(service::places::DATABASE).is_file()) {
        let to = plan.data();
        if !to.database().exists() && !places::same_place(&places::plain(from), to.root()) {
            let from_data = DataFolder::new(from);
            if service::lock::held(&from_data) {
                return Err(format!("Huragok is running from {}: stop it first (`huragok stop`; the servers keep running)", from.display()));
            }
            let servers = servers_folder(&from_data, &plan.layout);
            said.push(folders::move_data_folder(from, to.root())?);
            // Its setting whole again where the data is now, until the servers' own step below
            set_servers_setting_as_it_is(&plan.data(), &servers)?;
            brought = Some((from_data.root().to_path_buf(), servers));
            if folders::empty(from) {
                let _ = std::fs::remove_dir(from);
            }
        }
    }
    let data = plan.data();
    let running = service::lock::held(&data);
    std::fs::create_dir_all(data.root()).map_err(|error| format!("couldn't make the data folder {}: {error}", data.root().display()))?;
    let data = plan.data(); // made: its plain name now
    said.push(format!("Data folder: {}", data.root().display()));
    // The servers folder, read and written as the database is: never migrated here, as a Huragok still running on it
    // may be the older build this one replaces (the new one migrates it at its own start: decided
    // 2026-12-22 on the audit of 7 December 2026's call 21)
    let had = servers_setting_as_it_is(&data).map_err(|why| format!("couldn't open the database {}: {why}", data.database().display()))?;
    // Brought along, with no servers folder named: servers that were Huragok's own (in the portable folder it came from,
    // or an installed copy's default place) come along too, unless one runs from there; servers anywhere else (the live
    // ones, the Python Huragok's) stay where they are, said. Never a running server moved
    if let Some((from, servers)) = brought.as_ref().filter(|_| plan.servers_to.is_none()) {
        said.extend(servers_along(plan, &data, from, servers)?);
        let after = servers_folder(&data, &plan.layout);
        said.push(format!("Servers folder: {} (each server is a folder in it)", after.display()));
        return finish(plan, runner, env, confirm, instead, running, held.as_ref(), said);
    }
    match &plan.servers_to {
        Some(to) if had.as_ref().is_none_or(|had| !places::same_place(&places::plain(had), &places::plain(to))) => {
            if running {
                return Err("Huragok is running: stop it first to change its servers folder (`huragok stop`; the servers keep running)".into());
            }
            // A data folder that names no servers folder yet has none of its own to move: the one named is pointed at
            // (made if need be), never another install's default emptied into it (a new portable copy beside an installed
            // one)
            let fresh = had.is_none();
            if fresh {
                std::fs::create_dir_all(to).map_err(|error| format!("couldn't make {}: {error}", to.display()))?;
            }
            let as_is = fresh || folders::holds_servers(to);
            said.extend(move_servers(&data, &plan.layout, to, as_is)?);
        }
        _ if had.is_none() => {
            // Written out, so a start at boot never depends on where the environment says the default is
            let folder = places::plain(&if plan.portable { portable_servers(&plan.program) } else { plan.layout.servers.clone() });
            std::fs::create_dir_all(&folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
            set_servers_setting_as_it_is(&data, &folder)?;
        }
        _ => {}
    }
    said.push(format!("Servers folder: {} (each server is a folder in it)", servers_folder(&data, &plan.layout).display()));
    finish(plan, runner, env, confirm, instead, running, held.as_ref(), said)
}

/// Where a switch's servers go (a fix of 2026-12-23: switching folders never moved them): `from` is where the
/// data was, `servers` the servers folder it named. Servers inside the portable folder the data came from, or in an
/// installed copy's default place, are Huragok's own and come along into this install's own place, once nothing runs
/// from there; servers anywhere else stay where they are. What was done, in words.
fn servers_along(plan: &Plan, data: &DataFolder, from: &Path, servers: &Path) -> Result<Vec<String>, String> {
    let from = places::plain(from);
    let came_from_portable = from.file_name().is_some_and(|name| name == PORTABLE_DATA);
    let old_folder = from.parent().map(Path::to_path_buf);
    let own = (came_from_portable && old_folder.as_ref().is_some_and(|folder| folders::within(servers, folder)))
        || places::same_place(&places::plain(servers), &places::plain(&plan.layout.servers));
    let target = places::plain(&if plan.portable { portable_servers(&plan.program) } else { plan.layout.servers.clone() });
    if !own {
        set_servers_setting_as_it_is(data, servers)?;
        return Ok(vec![format!(
            "The servers folder {} stays where it is: it isn't in Huragok's own folder (`huragok move-servers <folder>` moves it, every server stopped)",
            servers.display()
        )]);
    }
    if places::same_place(&places::plain(servers), &target) {
        set_servers_setting_as_it_is(data, servers)?;
        return Ok(Vec::new());
    }
    if !servers.is_dir() || folders::empty(servers) {
        std::fs::create_dir_all(&target).map_err(|error| format!("couldn't make {}: {error}", target.display()))?;
        set_servers_setting_as_it_is(data, &target)?;
        if servers.is_dir() {
            let _ = std::fs::remove_dir(servers);
        }
        return Ok(vec![format!("Huragok's own servers folder is {} now (nothing was in {})", target.display(), servers.display())]);
    }
    if let Some(why) = servers_busy(servers) {
        set_servers_setting_as_it_is(data, servers)?;
        return Ok(vec![format!(
            "The servers stay in {} for now, as they're running ({why}); once they're stopped, `huragok move-servers {}` brings them into this install's folder",
            servers.display(),
            target.display()
        )]);
    }
    // A move that can't be made (the place taken by other servers, a link across drives) leaves them where they are,
    // said: the data has come along already, and the install goes on
    let moved = match folders::move_servers(&ServersMove { from: servers.to_path_buf(), to: target.clone(), as_is: false }) {
        Ok(moved) => moved,
        Err(why) => {
            set_servers_setting_as_it_is(data, servers)?;
            return Ok(vec![format!(
                "The servers stay in {} ({why}); `huragok move-servers <folder>` moves them, every server stopped",
                servers.display()
            )]);
        }
    };
    set_servers_setting_as_it_is(data, &target)?;
    // Its claim came with it, naming where the data was: this install's now
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64);
    let _ = service::claim::take(&target, data, env!("CARGO_PKG_VERSION"), now);
    Ok(moved.into_iter().map(|line| format!("{line} (they were in Huragok's own folder, so they came along)")).collect())
}

/// The rest of an install, once the data and servers folders are set: the shortcut and starting by itself.
#[allow(clippy::too_many_arguments)] // the install's plan, its questions, and how it stands so far
fn finish(
    plan: &Plan,
    runner: &mut dyn Runner,
    env: &dyn Fn(&str) -> Option<String>,
    confirm: &mut dyn FnMut(&str) -> bool,
    instead: &mut dyn FnMut(&BootRefused) -> bool,
    running: bool,
    held: Option<&(Start, PathBuf)>,
    mut said: Vec<String>,
) -> Result<Vec<String>, String> {
    // Where it's found
    let mut autostart = plan.autostart(env);
    let data_argument = (!plan.default).then_some(plan.start.as_path());
    if plan.portable {
        said.push(format!(
            "Portable: open it from {} (everything is in {}: the program, its data and, unless you named others, its servers; nothing else on this computer was touched but starting by itself, if you chose it)",
            plan.program.display(),
            portable_root(&plan.program).display()
        ));
    } else {
        // The shortcut and Settings › Apps entry, written afresh at every install (and update), the icon named
        let lines = program::refresh_entries(&plan.layout, &autostart.names, &plan.program, data_argument, env!("CARGO_PKG_VERSION"), runner);
        if program::shortcut_file(&plan.layout, &autostart.names).is_none() {
            said.push(format!("Open it from {}, or type `huragok`", plan.program.display()));
        }
        said.extend(lines);
    }
    // Starting by itself (held until the takeover beside the Python Huragok's item)
    if let Some((start, item)) = held {
        said.push(crate::autostart::waits_for_takeover(item, *start));
        return Ok(said);
    }
    match plan.autostart {
        Some(start) => {
            let start = match autostart.set_or_login(start, runner, confirm, instead) {
                Ok((start, lines)) => {
                    said.extend(lines);
                    start
                }
                // At boot refused (macOS's administrator prompt turned down) and at login not taken: the install stands,
                // and the refusal is said (it was the first start's failure, the reason only in the startup log: the
                // pre-release audit's should-fix 3)
                Err(why) if start == Start::Boot && plan.layout.system == crate::entry::System::MacOs => {
                    said.push(why);
                    autostart.state(runner)
                }
                Err(why) => return Err(why),
            };
            if start != Start::Off && !running {
                if autostart.loaded {
                    // macOS: loading the entry started it (RunAtLoad)
                    said.push("launchd started Huragok as it loaded the entry, so the system keeps it up from now".into());
                } else {
                    match autostart.start_now(runner) {
                        Ok(()) => said.push("Started Huragok through it, so the system keeps it up from now".into()),
                        Err(why) => said.push(format!("It starts by itself from the next time ({why})")),
                    }
                }
            }
        }
        None => match autostart.state(runner) {
            Start::Off => {
                let recommended = Start::recommended(plan.layout.system);
                said.push(format!(
                    "Starts by itself: off. Recommended: `huragok autostart {}`, {}",
                    recommended.word(),
                    recommended.means(plan.layout.system)
                ));
            }
            // A task at boot an earlier copy made (Windows): said, with how to take it off
            Start::Boot if !Start::Boot.offered(plan.layout.system) => said.push(format!("Starts by itself: {}", crate::autostart::earlier_boot_task(&autostart.names.task))),
            now => said.push(format!("Starts by itself: {}", now.said())),
        },
    }
    Ok(said)
}

/// Takes an install's program and its entries away (starting by itself, the shortcut and its icon, the Settings › Apps
/// entry, its place on the PATH), never its data or a servers folder: each step, said. The installed program is every
/// install's: it's kept, and said, while another may run it (the audit of 7 December 2026, F9, both ways: a `--data`
/// install's uninstall while the default install's Huragok runs it, and the default's while another install's shortcut
/// may run it).
/// Takes the installed copy away: each step said, whether any couldn't be done, and whether it stopped before taking
/// anything away because starting by itself is still set up: an entry left would start a program that isn't there at
/// every boot (F9's rule), and a Mac's LaunchDaemon left so is started again by launchd every 10 seconds, for good (the
/// Mac audit of 26 December 2026: its administrator's password turned down, or no terminal and no window to ask in).
fn take_away(plan: &Plan, this: &Path, runner: &mut dyn Runner, env: &dyn Fn(&str) -> Option<String>, confirm: &mut dyn FnMut(&str) -> bool) -> (Vec<String>, bool, bool) {
    let mut said = Vec::new();
    let mut failed = false;
    let mut autostart = plan.autostart(env);
    if autostart.state(runner) != Start::Off || autostart.granted().is_some() {
        match autostart.set(Start::Off, runner, confirm) {
            Ok(lines) => said.extend(lines),
            Err(why) => {
                failed = true;
                said.push(format!("Couldn't take off starting by itself: {why}"));
                if autostart.state(runner) != Start::Off {
                    said.push(format!(
                        "Nothing else was taken away, so its entry still starts a program that's there: run `huragok uninstall` again{}",
                        if plan.layout.system == crate::entry::System::MacOs { " in Terminal, where sudo asks for an administrator's password" } else { "" }
                    ));
                    return (said, failed, true);
                }
            }
        }
    }
    if let Some(file) = program::shortcut_file(&plan.layout, &autostart.names).filter(|file| file.exists()) {
        match std::fs::remove_file(&file) {
            Ok(()) => said.push(format!("Removed {}", file.display())),
            Err(error) => {
                failed = true;
                said.push(format!("Couldn't remove {}: {error}", file.display()));
            }
        }
    }
    // Its entry in Settings › Apps (an installed copy's, Windows)
    if !plan.portable && plan.layout.system == crate::entry::System::Windows {
        match runner.remove_apps_entry(&program::apps_key(&autostart.names)) {
            Ok(true) => said.push("Removed its entry in Settings › Apps".into()),
            Ok(false) => {}
            Err(why) => {
                // A test's sandbox leaves it alone on purpose: that's no failure
                failed |= crate::autostart::sandboxed(env).is_none();
                said.push(format!("Settings › Apps left as it is: {why}"));
            }
        }
    }
    // The desktop file's icon (Linux), as installing put it beside it
    match program::remove_icons(&plan.layout, &autostart.names) {
        Ok(Some(theme)) => said.push(format!("Removed its icon from {}", theme.display())),
        Ok(None) => {}
        Err(why) => {
            failed = true;
            said.push(format!("Couldn't remove its icon: {why}"));
        }
    }
    // The installed program is every data folder's: another data folder's uninstall (a test install's, `--data`) leaves
    // it, and its place on the PATH, while the default data folder has a Huragok whose entry runs it. Taken away, that
    // entry started a program that wasn't there at the next boot (the audit of 7 December 2026, F9)
    let default_data = DataFolder::new(&places::resolve(&plan.layout.data));
    let installed = places::same_place(&places::plain(&plan.program), &places::plain(&plan.layout.program()));
    let shared = !plan.default && !plan.portable && installed && default_data.database().exists();
    // And the other way: the default install's while another install's shortcut may run it
    let others = if plan.default && !plan.portable { program::other_shortcuts(&plan.layout, &autostart.names, &plan.program) } else { Vec::new() };
    if shared {
        said.push(format!(
            "Kept the program {}: the default data folder's Huragok ({}) runs it too (`huragok uninstall` without --data takes it away)",
            plan.program.display(),
            default_data.root().display()
        ));
    } else if !others.is_empty() {
        let list: Vec<String> = others.iter().map(|file| file.display().to_string()).collect();
        said.push(format!(
            "Kept the program {}: another Huragok install's shortcut may run it ({}); `huragok uninstall --data <its data folder>` takes that one away first",
            plan.program.display(),
            list.join(", ")
        ));
    } else {
        // Off the user's PATH, as installing put it there (D27)
        if !plan.portable {
            let lines = crate::path::remove(plan.layout.system, &plan.program, runner, env);
            failed |= lines.iter().any(|line| line.starts_with("Couldn't"));
            said.extend(lines);
        }
        match program::remove(&plan.program, Some(this)) {
            Ok(Removed::Gone) => {
                program::remove_bundle(&plan.program);
                said.push(format!("Removed the program {}", plan.program.display()));
            }
            Ok(Removed::Once(_)) => said.push(format!("The program {} goes as this command ends", plan.program.display())),
            Ok(Removed::NotThere) => said.push(format!("No program at {}", plan.program.display())),
            Err(error) => {
                failed = true;
                said.push(format!("Couldn't remove the program {}: {error}", plan.program.display()));
            }
        }
    }
    (said, failed, false)
}

/// After the installed copy's data went into a portable folder (`huragok install --portable` from it): the installed
/// copy taken away, its start by itself, shortcut, Settings › Apps entry, place on the PATH and program (a
/// fix of 2026-12-23: they were left pointing at a program whose data had moved away), the program kept and said while
/// another install may run it. Nothing of the data (it moved) or the servers. Each step, said.
pub fn retire_installed(layout: &Layout, this: &Path, runner: &mut dyn Runner, env: &dyn Fn(&str) -> Option<String>, confirm: &mut dyn FnMut(&str) -> bool) -> Vec<String> {
    let plan = Plan {
        layout: layout.clone(),
        program: layout.program(),
        start: layout.data.clone(),
        default: true,
        data_to: None,
        servers_to: None,
        autostart: None,
        portable: false,
        bring_from: None,
    };
    let mut said = vec![format!("The installed copy goes, as its data is in the portable folder now ({}):", layout.program().display())];
    said.extend(take_away(&plan, this, runner, env, confirm).0.into_iter().map(|line| format!("  {line}")));
    said
}

/// Carries out an uninstall, Huragok already stopped: each step, said. `remove_data`: the host said yes to removing
/// the data folder. The servers folder is never touched: it's read from the database as the file is (one a newer
/// Huragok raised too), and when it can't be read at all the data folder is kept, as the servers may be inside it.
/// `confirm` asks before the right an earlier copy gave the account for its task at boot is taken back (Windows; only
/// then, and only one Huragok recorded giving).
pub fn uninstall(
    plan: &Plan,
    this: &Path,
    runner: &mut dyn Runner,
    env: &dyn Fn(&str) -> Option<String>,
    remove_data: bool,
    confirm: &mut dyn FnMut(&str) -> bool,
) -> Uninstalled {
    let data = plan.data();
    // Before, a database that wouldn't open (a newer Huragok's, a damaged one) was taken to name the default, and a
    // servers folder inside the data folder was deleted with it (the audit of 7 December 2026, F2)
    let setting = servers_setting_as_it_is(&data);
    let servers = places::plain(&setting.clone().ok().flatten().unwrap_or_else(|| plan.layout.servers.clone()));
    let (mut said, mut failed, stopped) = take_away(plan, this, runner, env, confirm);
    if stopped {
        if data.root().exists() {
            said.push(format!("Kept the data folder {} too: nothing is taken away while starting by itself still runs Huragok", data.root().display()));
        }
        return Uninstalled { said, failed };
    }
    match &setting {
        Err(why) if remove_data && data.root().exists() => {
            failed = true;
            said.push(format!(
                "Kept the data folder {}: its database {} couldn't be read ({why}), so the servers folder it names isn't known, \
                 and the servers may be inside it. Remove the data folder yourself once you've seen where the servers are",
                data.root().display(),
                data.database().display()
            ));
        }
        _ if remove_data => match folders::remove_data(&plan.start, data.root(), &servers) {
            Ok(lines) => said.extend(lines),
            Err(why) => {
                failed = true;
                said.push(why);
            }
        },
        _ if data.root().exists() => {
            said.push(format!("Kept the data folder {} (players, bans, stats, settings): installing again picks it up", data.root().display()));
        }
        _ => {}
    }
    if setting.is_err() {
        said.push("The servers folder (the one the database names) is left as it is: uninstalling never deletes it".into());
        return Uninstalled { said, failed };
    }
    let running = running_in(&servers).len();
    let keep = match running {
        0 => String::new(),
        1 => "; 1 server still runs from it, unwatched".into(),
        n => format!("; {n} programs still run from it, unwatched"),
    };
    said.push(format!("The servers folder {} is left as it is: uninstalling never deletes it{keep}", servers.display()));
    Uninstalled { said, failed }
}

/// What an uninstall did: each step, said, and whether any couldn't be done (`huragok uninstall` then exits 1, so a
/// script can tell: the audit of 7 December 2026, G15).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uninstalled {
    /// Each step, said.
    pub said: Vec<String>,
    /// A step couldn't be done (a file left, the entry left, the data kept though its removal was asked for).
    pub failed: bool,
}
