//! Installing, moving and uninstalling, end to end through the `huragok` program, with every place a test's own: the
//! environment the program reads its places from (`LOCALAPPDATA`, `APPDATA`, `USERPROFILE` on Windows; `HOME` and
//! the `XDG_` folders elsewhere) points into this test's folder, and every data folder but one is named with `--data` (the
//! one that isn't is the default in this test's own home, its system tools only written down), so the
//! entries' names are test names of their own. Nothing here reaches the real program, data or servers folders, and
//! nothing registers an entry for starting by itself (the one test that does is ignored, run by hand, below).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The longest anything here waits.
const PATIENCE: Duration = Duration::from_secs(120);

fn huragok_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huragok"))
}

/// A test's own world: its home, its program folder, its data and servers folders.
struct World {
    root: PathBuf,
    /// The system's own places for the entries (the real systemd user manager reads its units from the real home):
    /// only the ignored test below.
    real: bool,
}

impl World {
    fn new(test: &str) -> World {
        let root = std::env::temp_dir().join("huragok-install-e2e").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        World { root, real: false }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn program_folder(&self) -> PathBuf {
        self.path("Programs Huragok")
    }

    fn program(&self) -> PathBuf {
        self.program_folder().join(if cfg!(windows) { "huragok.exe" } else { "huragok" })
    }

    /// Where an install puts each thing in this world, as the program's own layout has it on this system (the Mac's
    /// places are its own: the tests first ran on one on GitHub's builder, 26 December 2026).
    fn layout(&self) -> install::layout::Layout {
        let home = self.path("home");
        let vars = [
            ("LOCALAPPDATA", home.join("local")),
            ("APPDATA", home.join("roaming")),
            ("USERPROFILE", home.clone()),
            ("HOME", home.clone()),
            ("XDG_DATA_HOME", home.join("share")),
            ("XDG_CONFIG_HOME", home.join("config")),
        ];
        let env = |name: &str| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| value.display().to_string());
        install::layout::Layout::of(install::entry::System::this(), &env)
    }

    /// Where a portable install in `folder` (`--folder`) puts its program: inside an app on macOS.
    fn portable_program(folder: &Path) -> PathBuf {
        install::setup::portable_program(folder, install::entry::System::this())
    }

    /// `program` with `args` in this world's environment.
    fn command(&self, program: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null());
        if self.real && cfg!(unix) {
            return command;
        }
        let home = self.path("home");
        command
            .env("LOCALAPPDATA", home.join("local"))
            .env("APPDATA", home.join("roaming"))
            .env("USERPROFILE", &home)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("share"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            // The user's own Path (Windows), a file of this test's: a test build never touches the real one (D27)
            .env("HURAGOK_TEST_USER_PATH", self.user_path())
            // Settings › Apps' entries (Windows), files of this test's: a test build never touches the registry
            .env("HURAGOK_TEST_APPS", self.apps());
        command
    }

    /// The file standing in for the user's own Path on Windows.
    fn user_path(&self) -> PathBuf {
        self.path("user-path.txt")
    }

    /// The folder standing in for Settings › Apps on Windows: an entry's file each.
    fn apps(&self) -> PathBuf {
        self.path("apps")
    }

    /// The Settings › Apps entries installing wrote, as their files say them.
    fn apps_entries(&self) -> Vec<String> {
        let mut found: Vec<String> = std::fs::read_dir(self.apps()).into_iter().flatten().flatten().map(|entry| std::fs::read_to_string(entry.path()).unwrap()).collect();
        found.sort();
        found
    }

    /// Whether `huragok` is on this world's PATH as installing puts it: the program's folder in the user's own Path on
    /// Windows, a link in `~/.local/bin` elsewhere.
    fn on_path(&self) -> bool {
        if cfg!(windows) {
            std::fs::read_to_string(self.user_path()).unwrap_or_default().split(';').any(|entry| Path::new(entry) == self.program_folder())
        } else {
            std::fs::read_link(self.path("home").join(".local").join("bin").join("huragok")).is_ok_and(|to| to == self.program())
        }
    }

    fn run_with(&self, program: &Path, args: &[&str]) -> Output {
        self.command(program, args).output().unwrap()
    }

    fn huragok(&self, args: &[&str]) -> Output {
        self.run_with(&huragok_exe(), args)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        for data in ["data", "start", "elsewhere"] {
            let _ = self.huragok(&["stop", "--data", &self.path(data).to_string_lossy()]);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn said(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: Output) -> String {
    let text = said(&output);
    assert!(output.status.success(), "{text}");
    text
}

fn s(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `huragok stop` for a data folder: on a failure, what its startup log says (a close slower than 3 s says its steps
/// there as they run, the one under way named) and which Huragoks are running for it, with what each thread of theirs
/// waits in.
fn stop(world: &World, data: &Path) -> String {
    stop_moved(world, data, data)
}

/// [`stop`] for a data folder given as `data` that holds its data in `moved` (a pointer left where it was).
fn stop_moved(world: &World, data: &Path, moved: &Path) -> String {
    let output = world.huragok(&["stop", "--data", &s(data)]);
    let text = said(&output);
    if !output.status.success() {
        let log = std::fs::read_to_string(moved.join("startup.log")).unwrap_or_else(|_| "(no startup log)".to_owned());
        let running = running_for(data).join("\n");
        panic!("{text}\nits startup log:\n{log}\nrunning for it:\n{running}");
    }
    text
}

/// The processes whose command line names a data folder, each with what its threads wait in (Linux's `/proc`;
/// elsewhere nothing is looked at).
fn running_for(data: &Path) -> Vec<String> {
    let folder = s(data);
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            let line = String::from_utf8_lossy(&line).replace('\0', " ");
            if !line.contains(&folder) {
                return None;
            }
            let pid = entry.file_name().to_string_lossy().into_owned();
            let threads: String = service::closing::threads_of(&pid).iter().map(|thread| format!("\n  {thread}")).collect();
            Some(format!("{pid}: {line}{threads}"))
        })
        .collect()
}

/// Waits for `condition`, looked at every 100 ms up to [`PATIENCE`].
fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !condition() {
        assert!(Instant::now() < deadline, "waited {} s for {what}", PATIENCE.as_secs());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The servers folder a data folder's database names.
fn servers_setting(data: &Path) -> Option<String> {
    let db = db::Db::open(&data.join("huragok.db")).unwrap();
    db.conn()
        .query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |row| row.get::<_, String>(0))
        .ok()
        .map(|value| serde_json::from_str::<String>(&value).unwrap())
}

/// The desktop icons an install put in the user's own icon theme (Linux), wherever they went.
fn icons(world: &World) -> Vec<PathBuf> {
    let theme = world.path("home").join("share").join("icons").join("hicolor");
    let mut found: Vec<PathBuf> = std::fs::read_dir(theme)
        .map(|sizes| sizes.flatten().flat_map(|size| std::fs::read_dir(size.path().join("apps")).into_iter().flatten().flatten()).map(|icon| icon.path()).collect())
        .unwrap_or_default();
    found.sort();
    found
}

/// The shortcut or desktop file an install made, wherever it went.
fn shortcuts(world: &World) -> Vec<PathBuf> {
    let menu = if cfg!(windows) {
        world.path("home").join("roaming").join("Microsoft").join("Windows").join("Start Menu").join("Programs")
    } else {
        world.path("home").join("share").join("applications")
    };
    std::fs::read_dir(menu).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default()
}

#[test]
fn install_puts_the_program_its_folders_and_its_shortcut_where_they_go_and_says_where_it_already_is() {
    let world = World::new("install");
    let (data, servers) = (world.path("data"), world.path("servers"));
    let program_folder = world.program_folder();
    let args = ["install", "--data", &s(&data), "--program", &s(&program_folder), "--servers-folder", &s(&servers), "--yes"];
    let text = ok(world.huragok(&args));
    assert!(text.contains(&format!("Put Huragok at {}", world.program().display())), "{text}");
    assert_eq!(std::fs::read(world.program()).unwrap(), std::fs::read(huragok_exe()).unwrap());
    assert!(data.join("huragok.db").is_file());
    assert!(servers.is_dir());
    assert_eq!(servers_setting(&data).map(PathBuf::from), Some(service::places::plain(&servers)), "the servers folder, written out");
    assert!(text.contains("Starts by itself: off"), "{text}");
    // On the user's PATH (D27): the Windows Path of their own, a link in ~/.local/bin elsewhere; said plainly
    assert!(world.on_path(), "{text}");
    assert!(text.contains("on your PATH"), "{text}");
    // Where it's found: a shortcut in the Start menu (made by Windows' own WScript.Shell), a desktop file on Linux; on
    // macOS the app itself (the layout has no menu), and a program put outside an app, as here, has nothing more
    let made = shortcuts(&world);
    assert_eq!(made.len(), usize::from(world.layout().menu.is_some()), "{made:?}");
    if cfg!(windows) {
        assert_eq!(made[0].extension().unwrap(), "lnk");
        let read = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LINK); $s.TargetPath; $s.Arguments; $s.IconLocation"])
            .env("LINK", &made[0])
            .output()
            .unwrap();
        let back = String::from_utf8_lossy(&read.stdout);
        assert!(back.contains(&s(&world.program())), "{back}");
        assert!(back.contains(&format!("--data {}", s(&data))) || back.contains(&format!("--data \"{}\"", s(&data))), "{back}");
        // Its icon named outright, the installed program's first (decided 2026-12-18)
        assert!(back.contains(&format!("{},0", s(&world.program()))), "{back}");
        // Its entry in Settings › Apps: the program's icon, an Uninstall that runs `huragok uninstall` for this data folder
        let apps = world.apps_entries();
        assert_eq!(apps.len(), 1, "{apps:?}");
        assert!(apps[0].contains(&format!("DisplayIcon={},0\n", s(&world.program()))), "{}", apps[0]);
        assert!(apps[0].contains(&format!("UninstallString=\"{}\" uninstall --data", s(&world.program()))), "{}", apps[0]);
        assert!(apps[0].contains(&format!("DisplayVersion={}\n", env!("CARGO_PKG_VERSION"))) && apps[0].contains("NoModify=1"), "{}", apps[0]);
    } else if let Some(made) = made.first() {
        let text = std::fs::read_to_string(made).unwrap();
        assert!(text.contains(&format!("Exec=\"{}\" --data", world.program().display())), "{text}");
        // Its icon, the mark, by the desktop file's own name, a PNG per size in the user's own icon theme
        let name = made.file_stem().unwrap().to_string_lossy().into_owned();
        assert!(text.contains(&format!("\nIcon={name}\n")), "{text}");
        let theme = world.path("home").join("share").join("icons").join("hicolor");
        let expected: Vec<PathBuf> =
            ["128x128", "256x256", "48x48", "512x512", "64x64"].iter().map(|size| theme.join(size).join("apps").join(format!("{name}.png"))).collect();
        assert_eq!(icons(&world), expected);
    }
    // Again: the same build, said; and from the installed copy: where it is
    assert!(ok(world.huragok(&args)).contains("(this same build)"));
    let text = ok(world.run_with(&world.program(), &args));
    assert!(text.contains("(this is it)"), "{text}");
}

#[test]
fn a_pointer_to_a_data_folder_that_isnt_there_is_refused_saying_where_and_nothing_is_made_there() {
    // The data moved to another drive, and that drive is another letter now (or an unmounted /mnt): Huragok made a
    // fresh, empty database there and ran on it, saying nothing (the audit of 4 December 2026)
    let world = World::new("pointer-gone");
    let pointing = world.path("pointing");
    std::fs::create_dir_all(&pointing).unwrap();
    let gone = world.path("E drive").join("Huragok data");
    std::fs::write(pointing.join(service::places::POINTER), format!("# Huragok's data moved here\n{}\n", gone.display())).unwrap();
    let d = s(&pointing);
    for args in [vec!["service", "--data", &d], vec!["status", "--data", &d], vec!["setting", "servers_folder", "--data", &d], vec!["export", "--data", &d]] {
        // Each must end at once: a service that started instead would run until stopped, so it's ended and said
        let mut child = world.command(&huragok_exe(), &args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let deadline = Instant::now() + PATIENCE;
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = world.huragok(&["stop", "--data", &s(&gone)]);
                panic!("{args:?} didn't end within {} s: it ran on the folder the pointer names", PATIENCE.as_secs());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let output = child.wait_with_output().unwrap();
        let text = said(&output);
        assert!(!output.status.success(), "{args:?}: {text}");
        assert!(text.contains(&gone.display().to_string()) && text.contains("isn't there") && text.contains("delete that file"), "{args:?}: {text}");
    }
    assert!(!gone.exists() && !world.path("E drive").exists(), "nothing made where the pointer leads");
    let left: Vec<_> = std::fs::read_dir(&pointing).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [service::places::POINTER], "nor where it starts");
    // The drive back: it starts on its data there
    std::fs::create_dir_all(&gone).unwrap();
    ok(world.huragok(&["setting", "servers_folder", "--data", &d]));
    assert!(gone.join("huragok.db").is_file() && !pointing.join("huragok.db").exists());
}

/// Whether an elevated administrator went through what this test shut this account out of (`opened`, looked at by
/// std's own calls, as `service::places::look_in` does): then the test's premise, an account with no rights beyond its
/// access lists, doesn't hold, and it says so and stops, never silently. GitHub's Windows runner runs the tests
/// elevated (25 December 2026): a folder denied to this account still listed there, and a file that lets only SYSTEM
/// in still opened. Anywhere else the test goes on, and its own checks say what went wrong.
#[cfg(windows)]
fn administrator_got_in(opened: bool, what: &str) -> bool {
    let skipped = opened && process::elevated();
    if skipped {
        // Straight to stderr, which cargo test shows: it keeps what println! says for a test that passes
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "skipped: elevated, and an administrator opens what this test shuts ({what})");
    }
    skipped
}

/// A portable folder carried to another PC on an NTFS drive (decided 24 December 2026): its data folder is another
/// account's, this one can't open it. At a terminal Huragok gives the full warning and asks; no changes nothing and
/// leaves the line for doing it by hand. With nobody to answer, and with `--yes`, it never asks. Only a folder of this
/// test's own, this account denied everything in it (as its owner it can take that back), and the system's tools only
/// written down, so not even a yes could reach Windows' real administrator prompt.
#[cfg(windows)]
#[test]
fn a_data_folder_another_account_made_is_offered_at_a_terminal_and_no_changes_nothing() {
    let world = World::new("carried");
    let data = world.path("Huragok portable").join("huragok-data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("huragok.db"), b"never opened").unwrap();
    let d = s(&data);
    let sid = process::user_sid().unwrap();
    let icacls = |args: &[&str]| {
        let out = Command::new("icacls").arg(&data).args(args).output().unwrap();
        assert!(out.status.success(), "icacls {args:?}: {}", String::from_utf8_lossy(&out.stdout));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let before = icacls(&[]);
    icacls(&["/deny", &format!("*{sid}:(OI)(CI)(F)")]);
    // Let go of however this test ends: its folder can't be removed while it's denied
    struct Let(PathBuf, String);
    impl Drop for Let {
        fn drop(&mut self) {
            let _ = Command::new("icacls").arg(&self.0).args(["/remove:d", &format!("*{}", self.1)]).output();
        }
    }
    let shut = Let(data.clone(), sid.clone());
    if administrator_got_in(std::fs::read_dir(&data).is_ok(), "a folder this account is denied lists") {
        return;
    }
    // The folder as Huragok names it, its long form (GitHub's Windows runner's TEMP is in its short 8.3 form)
    let shown = s(&service::places::plain(&data));
    let tools = world.path("tools.txt");
    let asked = |extra: &[&str], answer: &str| {
        let mut args = vec!["status", "--data", &d];
        args.extend_from_slice(extra);
        let mut child = world
            .command(&huragok_exe(), &args)
            .env("HURAGOK_TEST_TERMINAL", "1")
            .env("HURAGOK_TEST_SYSTEM_TOOLS", &tools)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        let _ = child.stdin.take().unwrap().write_all(answer.as_bytes());
        child.wait_with_output().unwrap()
    };
    // At a terminal: the whole warning, then the question; no
    let output = asked(&[], "no\n");
    let (out, err) = (String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned());
    assert_eq!(output.status.code(), Some(1), "{out}{err}");
    assert!(out.contains(&format!("Huragok's data folder {shown} was made by another account, on this computer or another (a portable folder carried here?)")), "{out}");
    assert!(out.contains("Yes: after Windows' administrator prompt, Huragok makes this account the owner of the folder and everything in it"), "{out}");
    assert!(out.contains("Be careful: the folder holds Huragok's database, with the Discord bot's token, the bans and the ranks."), "{out}");
    assert!(out.contains("No changes nothing. To do it by hand instead") && out.contains(&format!("takeown /F \"{shown}\" /R /A /D Y")), "{out}");
    assert!(out.contains("Take this folder over for this account? Yes or no [no]: "), "{out}");
    assert!(!out.contains("Windows asks for an administrator"), "no prompt: {out}");
    assert!(err.starts_with("Nothing was changed.") && err.contains(&format!("Huragok can't open its data folder {shown}")), "{err}");
    assert!(!tools.exists(), "no tool run, no administrator asked for: {:?}", std::fs::read_to_string(&tools));
    // Enter alone is a no too
    let output = asked(&[], "\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("Nothing was changed."));
    // --yes never answers it: the line, and why it wasn't asked
    let output = asked(&["--yes"], "yes\n");
    let text = said(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(!text.contains("Take this folder over") && text.contains("--yes doesn't answer this one") && text.contains("Huragok can't open its data folder"), "{text}");
    // Nobody to answer (no terminal: a fresh copy, a pipe): the line alone, never asked
    let output = world.huragok(&["status", "--data", &d]);
    let text = said(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(!text.contains("Take this folder over") && text.contains("Huragok can't open its data folder") && text.contains("/grant:r \""), "{text}");
    assert!(!tools.exists());
    // Nothing changed: its permissions, once this test's own denial is taken back, and what's in it
    drop(shut);
    assert_eq!(icacls(&[]), before, "its permissions as they were");
    let left: Vec<_> = std::fs::read_dir(&data).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(left, ["huragok.db"], "nothing written into it");
    assert_eq!(std::fs::read(data.join("huragok.db")).unwrap(), b"never opened");
}

/// A data folder that opens while its database doesn't (a file with an access list of its own that lets this account
/// nothing: the hands-on takeover test, 24 December 2026, after the take-over let the folder in but none of its files)
/// is refused at every command as the folder itself is, naming the file, with the line for doing it by hand: never
/// started on, never a bare "access denied" from the database. Only this test's own file: as its owner it gives it back.
#[cfg(windows)]
#[test]
fn a_data_folder_whose_database_this_account_cant_open_is_refused_naming_it() {
    let world = World::new("carried-file");
    let data = world.path("Huragok portable").join("huragok-data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("huragok.db"), b"never opened").unwrap();
    let d = s(&data);
    let icacls = |args: &[&str]| assert!(Command::new("icacls").arg(data.join("huragok.db")).args(args).output().unwrap().status.success());
    icacls(&["/inheritance:r", "/grant:r", "*S-1-5-18:F"]);
    if administrator_got_in(std::fs::File::open(data.join("huragok.db")).is_ok(), "a file that lets only SYSTEM in opens") {
        return icacls(&["/reset"]);
    }
    let output = world.huragok(&["status", "--data", &d]);
    let text = said(&output);
    icacls(&["/reset"]);
    assert_eq!(output.status.code(), Some(1), "{text}");
    // The folder as Huragok names it, its long form (GitHub's Windows runner's TEMP is in its short 8.3 form)
    let shown = service::places::plain(&data);
    assert!(text.contains(&format!("Huragok can't open huragok.db in its data folder {} (", shown.display())), "{text}");
    assert!(text.contains(&format!("icacls \"{}\" /reset /T /Q", shown.join("*").display())), "the line for doing it by hand reaches it: {text}");
    assert_eq!(std::fs::read(data.join("huragok.db")).unwrap(), b"never opened", "never opened as a database");
}

#[test]
fn the_data_and_servers_folders_move_and_huragok_follows_its_pointer_and_its_setting() {
    let world = World::new("move");
    let (start, servers) = (world.path("start"), world.path("servers"));
    let d = s(&start);
    ok(world.huragok(&["install", "--data", &d, "--program", &s(&world.program_folder()), "--servers-folder", &s(&servers), "--yes"]));
    std::fs::create_dir_all(servers.join("Alpha")).unwrap();
    std::fs::write(servers.join("Alpha").join("notes.txt"), b"the host's own").unwrap();
    // The data moves, and where it started points there
    let elsewhere = world.path("elsewhere");
    let text = ok(world.huragok(&["move-data", &s(&elsewhere), "--data", &d]));
    assert!(text.contains("points there"), "{text}");
    assert!(elsewhere.join("huragok.db").is_file() && start.join(service::places::POINTER).is_file());
    // The servers move whole
    let servers2 = world.path("servers two");
    let text = ok(world.huragok(&["move-servers", &s(&servers2), "--data", &d]));
    assert!(text.contains("Moved the servers"), "{text}");
    assert_eq!(std::fs::read(servers2.join("Alpha").join("notes.txt")).unwrap(), b"the host's own");
    assert_eq!(servers_setting(&elsewhere).map(PathBuf::from), Some(service::places::plain(&servers2)));
    // Huragok started with the folder it started in finds its data through the pointer, and its servers by the setting
    let mut service = world.command(&huragok_exe(), &["service", "--data", &d]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for("the service to answer", || world.huragok(&["status", "--data", &d]).status.success());
    let status = ok(world.huragok(&["status", "--data", &d]));
    assert!(status.contains(&format!("data {}", service::places::plain(&elsewhere).display())), "{status}");
    assert!(status.contains(&format!("servers {}", service::places::plain(&servers2).display())), "{status}");
    // Neither moves while it runs
    assert!(said(&world.huragok(&["move-data", &s(&world.path("third")), "--data", &d])).contains("stop it first"));
    assert!(said(&world.huragok(&["move-servers", &s(&world.path("third")), "--data", &d])).contains("stop it first"));
    stop_moved(&world, &start, &elsewhere);
    let _ = service.wait();
    // A folder that already holds servers is pointed at as it is
    let other = world.path("other servers");
    std::fs::create_dir_all(other.join("Bravo")).unwrap();
    std::fs::write(other.join("Bravo").join("dedicated.toml"), b"").unwrap();
    assert!(said(&world.huragok(&["move-servers", &s(&other), "--data", &d])).contains("--as-is"));
    assert!(ok(world.huragok(&["move-servers", &s(&other), "--as-is", "--data", &d])).contains("as it is"));
    assert!(servers2.join("Alpha").join("notes.txt").is_file(), "the folder it left is left alone");
}

#[test]
fn a_service_started_by_the_system_ends_quietly_while_huragok_runs_and_stays_stopped_after_the_hosts_stop() {
    let world = World::new("autostarted");
    let (data, servers) = (world.path("data"), world.path("servers"));
    std::fs::create_dir_all(&servers).unwrap();
    let (d, sv) = (s(&data), s(&servers));
    let mut first = world.command(&huragok_exe(), &["service", "--data", &d, "--servers", &sv]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for("the service to answer", || world.huragok(&["status", "--data", &d]).status.success());
    // The system starting it again (Windows' task looking again, launchd, systemd): already running is no failure
    let again = world.huragok(&["service", "--autostarted", "--data", &d, "--servers", &sv]);
    assert_eq!(again.status.code(), Some(0), "{}", said(&again));
    stop(&world, &data);
    let _ = first.wait();
    // The host stopped it: a start by its entry on its own (a later sign-in) stays stopped, quietly
    let started = Instant::now();
    let held = world.huragok(&["service", "--autostarted", "--data", &d, "--servers", &sv]);
    assert_eq!(held.status.code(), Some(0), "{}", said(&held));
    assert!(started.elapsed() < Duration::from_secs(30), "it ended at once");
    assert!(!world.huragok(&["status", "--data", &d]).status.success(), "not running");
    let log = std::fs::read_to_string(data.join("startup.log")).unwrap();
    assert!(log.contains("not started on its own: the host stopped Huragok"), "{log}");
    // The host's own start runs, and clears it
    let mut host = world.command(&huragok_exe(), &["service", "--data", &d, "--servers", &sv]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for("the host's start to answer", || world.huragok(&["status", "--data", &d]).status.success());
    stop(&world, &data);
    let _ = host.wait();
}

/// The Python version's start-at-login item in this world, as its `core/desktop.py` writes it: on macOS and Linux it
/// has the file the default data folder's entry has (its LaunchAgent, its systemd unit). The file and its text.
#[cfg(unix)]
fn python_item(world: &World) -> (PathBuf, String) {
    let home = world.path("home");
    let python = s(&world.path("python huragok"));
    if cfg!(target_os = "macos") {
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>io.github.littlegroove.huragok</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>/bin/sh</string>\n\t\t<string>{python}/start.sh</string>\n\t\t<string>start</string>\n\t\t<string>--no-menu</string>\n\t</array>\n\t<key>WorkingDirectory</key>\n\t<string>{python}</string>\n</dict>\n</plist>\n"
        );
        (home.join("Library").join("LaunchAgents").join("io.github.littlegroove.huragok.plist"), text)
    } else {
        let text = format!(
            "[Unit]\nDescription=Huragok\nAfter=network-online.target\n\n[Service]\nWorkingDirectory={python}\nExecStart=\"{python}/start.sh\" start --no-menu\nKillMode=process\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n"
        );
        (home.join("config").join("systemd").join("user").join("huragok.service"), text)
    }
}

/// Stops the default data folder's Huragok as the test ends, however it ends.
#[cfg(unix)]
struct StopDefault<'w>(&'w World, PathBuf);

#[cfg(unix)]
impl Drop for StopDefault<'_> {
    fn drop(&mut self) {
        let _ = self.0.command(&huragok_exe(), &["stop"]).env("HURAGOK_TEST_SYSTEM_TOOLS", &self.1).output();
    }
}

/// The pre-release audit's release-blocker 2 (4 December 2026), end to end with the **default** data folder, whose
/// entry has the Python version's item's file on macOS and Linux (every other test names its data folder, so its
/// entries have names of their own and never meet it). A command finding Huragok stopped starts it through its entry
/// when it has one: the Python item read as that entry started the Python Huragok instead (during a takeover its
/// marker ends it at once), so this Huragok never answered and the takeover gave everything back after a minute. The
/// system's tools are only written down here (`HURAGOK_TEST_SYSTEM_TOOLS`): nothing reaches the real systemd or
/// launchd.
#[cfg(unix)]
#[test]
fn a_command_starts_this_huragok_never_the_python_versions_item_in_its_entrys_place() {
    let world = World::new("python-item");
    let (item, text) = python_item(&world);
    std::fs::create_dir_all(item.parent().unwrap()).unwrap();
    std::fs::write(&item, &text).unwrap();
    let tools = world.path("system-tools.txt");
    let run = |args: &[&str]| world.command(&huragok_exe(), args).env("HURAGOK_TEST_SYSTEM_TOOLS", &tools).output().unwrap();
    let _stop = StopDefault(&world, tools.clone());
    let started = Instant::now();
    let checked = run(&["check"]);
    let answer = run(&["status"]);
    assert!(answer.status.success(), "this Huragok's service answers (it took {:?}): {}\n{}", started.elapsed(), said(&checked), said(&answer));
    let ran = std::fs::read_to_string(&tools).unwrap_or_default();
    assert!(!ran.contains("start huragok.service") && !ran.contains("kickstart") && !ran.contains("bootstrap"), "never started through the Python item: {ran}");
    assert_eq!(std::fs::read_to_string(&item).unwrap(), text, "the Python item is as it was");
    assert!(ok(run(&["autostart"])).contains("starts by itself: off"), "the Python item isn't this Huragok's entry");
    // Should-fix 10: turning starting by itself off, and uninstalling, deleted the Python item without keeping it
    let off = ok(run(&["autostart", "off"]));
    assert!(off.contains("left as it is"), "{off}");
    let gone = ok(run(&["uninstall", "--keep-data", "--yes"]));
    assert_eq!(std::fs::read_to_string(&item).unwrap(), text, "the Python item is still as it was: {off}\n{gone}");
    let ran = std::fs::read_to_string(&tools).unwrap_or_default();
    assert!(!ran.contains("disable huragok.service") && !ran.contains("bootout"), "nothing run on it: {ran}");
}

/// The window's fixer's N1 (23 December 2026): a data folder's entry for starting by itself is named after the folder
/// as named (`huragok autostart --data X`), and after `huragok move-data` a command for X named it after where the
/// pointer leads, found none and started the service directly, outside the system's care. The system's tools are only
/// written down here (`HURAGOK_TEST_SYSTEM_TOOLS`), so nothing answers the start through the entry: the command is ended
/// once it has asked for it.
#[cfg(unix)]
#[test]
fn after_move_data_a_command_starts_huragok_through_the_entry_named_after_the_folder_named() {
    let world = World::new("entry-moved");
    let (start, moved) = (world.path("start"), world.path("elsewhere"));
    let d = s(&start);
    let tools = world.path("system-tools.txt");
    // A user of its own, never root (WSL runs the tests as root, which an entry refuses to run as)
    let command = |args: &[&str]| {
        let mut command = world.command(&huragok_exe(), args);
        command.env("HURAGOK_TEST_SYSTEM_TOOLS", &tools).env("USER", "nate").env("LOGNAME", "nate");
        command
    };
    ok(command(&["autostart", "login", "--yes", "--data", &d]).output().unwrap());
    let state = ok(command(&["autostart", "--data", &d]).output().unwrap());
    assert!(state.contains("at login"), "{state}");
    let name = state.split_once(" (").and_then(|(_, rest)| rest.split_once(" on ")).map(|(name, _)| name.to_owned()).unwrap();
    ok(command(&["move-data", &s(&moved), "--data", &d]).output().unwrap());
    let _ = std::fs::remove_file(&tools); // what setting it up ran
    // A command for it while Huragok isn't running: started through its entry
    let mut players = command(&["players", "--data", &d]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let asked = |ran: &str| ran.lines().any(|line| line.contains(&name) && (line.contains(" start ") || line.contains("kickstart") || line.contains("bootstrap")));
    wait_for("the command to start Huragok, or to end", || asked(&std::fs::read_to_string(&tools).unwrap_or_default()) || players.try_wait().unwrap().is_some());
    let _ = players.kill();
    let _ = players.wait();
    let ran = std::fs::read_to_string(&tools).unwrap_or_default();
    assert!(asked(&ran), "started through its entry ({name}), never directly: {ran:?}");
}

#[test]
fn uninstall_takes_the_program_and_shortcut_asks_about_the_data_and_never_touches_the_servers() {
    let world = World::new("uninstall");
    let (data, servers) = (world.path("data"), world.path("servers"));
    let (d, p) = (s(&data), s(&world.program_folder()));
    let install = ["install", "--data", d.as_str(), "--program", p.as_str(), "--servers-folder", &s(&servers), "--yes"];
    ok(world.huragok(&install));
    std::fs::write(servers.join("keep me.txt"), b"a server's").unwrap();
    // Kept data
    let text = ok(world.huragok(&["uninstall", "--data", &d, "--program", &p, "--keep-data"]));
    assert!(text.contains("Kept the data folder"), "{text}");
    assert!(text.contains("is left as it is: uninstalling never deletes it"), "{text}");
    assert!(!world.program().exists() && !world.program_folder().exists());
    assert!(shortcuts(&world).is_empty());
    assert!(icons(&world).is_empty(), "the desktop file's icon goes with it: {text}");
    if cfg!(target_os = "linux") {
        assert!(text.contains("Removed its icon from"), "{text}");
    }
    assert!(!world.on_path(), "taken off the PATH as installing put it there: {text}");
    assert!(world.apps_entries().is_empty(), "its Settings › Apps entry goes too: {text}");
    if cfg!(windows) {
        assert!(text.contains("Removed its entry in Settings › Apps"), "{text}");
    }
    assert!(data.join("huragok.db").is_file() && servers.join("keep me.txt").is_file());
    // With no terminal to ask in and nothing said, the data is kept
    ok(world.huragok(&install));
    ok(world.huragok(&["uninstall", "--data", &d, "--program", &p]));
    assert!(data.join("huragok.db").is_file());
    // Removed data, a running Huragok stopped first (its servers would keep running); the servers folder stays. Its
    // process lives on a while after it lets go of its data folder, as a process's own ending does: the program it runs
    // from is in use until it has ended (Windows: "Access is denied" now and then, 2026-12-23), so the uninstall waits
    // for the process, never only the lock
    ok(world.huragok(&install));
    let mut service = world
        .command(&world.program(), &["service", "--data", &d])
        .env("HURAGOK_TEST_LINGER_MS", "3000")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the service to answer", || world.huragok(&["status", "--data", &d]).status.success());
    let text = ok(world.huragok(&["uninstall", "--data", &d, "--program", &p, "--remove-data"]));
    assert!(service.try_wait().unwrap().is_some(), "the uninstall ended once Huragok's process had: {text}");
    let _ = service.wait();
    assert!(text.contains("Huragok is closing"), "{text}");
    assert!(text.contains("Removed the program"), "{text}");
    assert!(!world.program().exists(), "{text}");
    assert!(text.contains("Removed the data folder"), "{text}");
    assert!(!data.exists());
    assert_eq!(std::fs::read(servers.join("keep me.txt")).unwrap(), b"a server's");
}

/// `huragok stop` says Huragok has stopped once its process has ended, never only once it has let go of its data
/// folder: a script that stops it to replace or delete its program found the file still in use on Windows (2026-12-23).
#[test]
fn stop_returns_once_huragoks_process_has_ended_not_only_its_lock() {
    let world = World::new("stop-ended");
    let d = s(&world.path("data"));
    let mut service = world
        .command(&huragok_exe(), &["service", "--data", &d, "--servers", &s(&world.path("servers"))])
        .env("HURAGOK_TEST_LINGER_MS", "3000")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the service to answer", || world.huragok(&["status", "--data", &d]).status.success());
    let text = ok(world.huragok(&["stop", "--data", &d]));
    assert!(text.contains("Huragok has stopped"), "{text}");
    assert!(service.try_wait().unwrap().is_some(), "stopped means its process has ended: {text}");
    let _ = service.wait();
}

#[test]
fn the_installed_program_uninstalls_itself() {
    let world = World::new("self");
    let (d, p) = (s(&world.path("data")), s(&world.program_folder()));
    ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &s(&world.path("servers")), "--yes"]));
    // The program removing itself: on Windows it can't while it runs, so it's removed as the command ends
    let text = ok(world.run_with(&world.program(), &["uninstall", "--data", &d, "--program", &p, "--keep-data"]));
    if cfg!(windows) {
        assert!(text.contains("goes as this command ends"), "{text}");
    }
    wait_for("the program to be gone", || !world.program().exists() && !world.program_folder().exists());
}

#[test]
fn portable_runs_from_beside_the_program_and_switches_to_installed_bringing_its_data() {
    let world = World::new("portable");
    let folder = world.path("Portable Huragok");
    let text = ok(world.huragok(&["install", "--portable", "--program", &s(&folder), "--yes"]));
    let program = folder.join(if cfg!(windows) { "huragok.exe" } else { "huragok" });
    assert!(program.is_file(), "{text}");
    assert!(!world.user_path().exists() && world.path("home").join(".local").join("bin").join("huragok").symlink_metadata().is_err(), "portable: never on the PATH (D27)");
    assert!(folder.join("huragok-data").join("huragok.db").is_file(), "its data beside it");
    assert_eq!(servers_setting(&folder.join("huragok-data")).as_deref(), Some("huragok-servers"), "named inside its own folder, so it goes where the folder goes");
    assert!(text.contains("Portable: open it from"), "{text}");
    assert!(shortcuts(&world).is_empty(), "no Start menu entry");
    let (home, layout) = (world.path("home"), world.layout());
    let theme = home.join("share").join("icons");
    for installed in [layout.data.clone(), layout.servers.clone(), home.join("local").join("Huragok"), home.join("share").join("huragok"), theme] {
        assert!(!installed.exists(), "nothing in the installed places: {}", installed.display());
    }
    // The portable copy finds its data beside it, with no --data
    let status = said(&world.run_with(&program, &["status"]));
    assert!(status.contains(&format!("data folder {}", service::places::plain(&folder.join("huragok-data")).display())), "{status}");
    ok(world.run_with(&program, &["setting", "name", "Test Super"]));
    // Switched: installed as a program, its data brought along, nothing left beside it
    let text = ok(world.run_with(&program, &["install", "--program", &s(&world.program_folder()), "--yes"]));
    assert!(layout.data.join("huragok.db").is_file(), "{text}");
    assert!(!folder.join("huragok-data").exists(), "{text}");
    assert_eq!(ok(world.run_with(&world.program(), &["setting", "name"])).trim(), "name = \"Test Super\"", "the same data");
}

/// Decided 2026-12-22: installed wherever it's put, and a portable install holds everything, from Huragok's own
/// files to the servers' files, in its folder; and an install can swap between portable and installed, both
/// ways. A folder picked with --folder; swapped both
/// ways, twice, the data and the servers in Huragok's own folder coming along; the installed copy going once its data
/// is in a portable folder (the fixer's finding of 2026-12-23); and servers that run left where they are.
#[test]
fn a_portable_folder_is_picked_and_swaps_with_an_install_both_ways_twice_its_servers_coming_along() {
    let world = World::new("swap");
    // The default install's entry, shortcut and Apps entry are this world's alone: the system's tools only written down
    let tools = world.path("system-tools.txt");
    let run = |program: &Path, args: &[&str]| world.command(program, args).env("HURAGOK_TEST_SYSTEM_TOOLS", &tools).output().unwrap();
    let name = if cfg!(windows) { "huragok.exe" } else { "huragok" };
    let (home, layout) = (world.path("home"), world.layout());
    let (installed_data, installed_servers) = (layout.data.clone(), layout.servers.clone());
    let installed = if cfg!(windows) { layout.program() } else { home.join(".local").join("bin").join(name) };
    let program = World::portable_program;
    // A folder picked: the program copied in (into an app on macOS), its data and servers inside it
    let first = world.path("Portable One");
    let text = ok(run(&huragok_exe(), &["install", "--portable", "--folder", &s(&first), "--yes"]));
    assert!(program(&first).is_file() && first.join("huragok-data").join("huragok.db").is_file(), "{text}");
    assert_eq!(servers_setting(&first.join("huragok-data")).as_deref(), Some("huragok-servers"));
    assert!(text.contains(&format!("everything is in {}", service::places::plain(&first).display())), "{text}");
    std::fs::create_dir_all(first.join("huragok-servers").join("Alpha")).unwrap();
    std::fs::write(first.join("huragok-servers").join("Alpha").join("dedicated.toml"), "[[server]]\nname = \"Alpha\"\nport = 46520\n").unwrap();
    ok(run(&program(&first), &["setting", "name", "Test Super"]));
    let mut from = first;
    for round in 1..=2 {
        // Portable to installed: the data and its own servers come along
        let text = ok(run(&program(&from), &["install", "--yes"]));
        assert!(installed_data.join("huragok.db").is_file() && !from.join("huragok-data").exists(), "round {round}: {text}");
        assert!(installed_servers.join("Alpha").join("dedicated.toml").is_file() && !from.join("huragok-servers").exists(), "round {round}: {text}");
        let on_path = || std::fs::read_to_string(world.user_path()).unwrap_or_default().split(';').any(|entry| Path::new(entry) == installed.parent().unwrap());
        assert!(on_path() || !cfg!(windows), "round {round}: installed, on the PATH: {text}");
        if cfg!(windows) {
            assert!(std::fs::read_to_string(&tools).unwrap_or_default().contains("CreateShortcut"), "round {round}: its shortcut made: {text}");
        } else {
            assert_eq!(shortcuts(&world).len(), usize::from(layout.menu.is_some()), "round {round}: {text}");
        }
        // Installed to portable, in a folder of its own: the data, the servers, and the installed copy goes
        let next = world.path(&format!("Portable {}", round + 1));
        let text = ok(run(&installed, &["install", "--portable", "--folder", &s(&next), "--yes"]));
        assert!(next.join("huragok-data").join("huragok.db").is_file() && !installed_data.exists(), "round {round}: {text}");
        assert!(next.join("huragok-servers").join("Alpha").join("dedicated.toml").is_file() && !installed_servers.exists(), "round {round}: {text}");
        assert!(text.contains("The installed copy goes"), "round {round}: {text}");
        assert!(shortcuts(&world).is_empty(), "round {round}: its shortcut went: {text}");
        if cfg!(windows) {
            assert!(!on_path(), "round {round}: off the PATH: {text}");
        }
        wait_for("the installed program to go", || !installed.exists());
        assert_eq!(ok(run(&program(&next), &["setting", "name"])).trim(), "name = \"Test Super\"", "round {round}: the same data");
        from = next;
    }
    // A server running from the portable folder's servers: never moved; they stay, said, and the data comes along
    let stand_in = world.path("stand-in").join(if cfg!(windows) { "project-reclaimer.exe" } else { "project-reclaimer" });
    let alpha = from.join("huragok-servers").join("Alpha").join(stand_in.file_name().unwrap());
    std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), &alpha).unwrap();
    // Started as soon as it's written: waited out while another test's child holds it busy on Linux (ETXTBSY)
    let mut running = process::spawn_when_free(Command::new(&alpha).arg("worker").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())).unwrap();
    wait_for("the stand-in to run", || install::setup::running_in(&from.join("huragok-servers")).len() == 1);
    let text = said(&run(&program(&from), &["install", "--yes"]));
    let _ = running.kill();
    let _ = running.wait();
    assert!(text.contains("The servers stay in") && text.contains("as they're running"), "{text}");
    assert!(installed_data.join("huragok.db").is_file(), "{text}");
    assert_eq!(servers_setting(&installed_data).map(PathBuf::from), Some(service::places::plain(&from.join("huragok-servers"))), "pointing where they are");
}

/// `path`'s short 8.3 form, as Windows' own Command Prompt gives it (`%~sI`); `None` when its drive makes none.
#[cfg(windows)]
fn short_form(path: &Path) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let out = Command::new("cmd").arg("/C").raw_arg(format!("for %I in (\"{}\") do @echo %~sI", path.display())).output().ok()?;
    let short = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && short.contains('~')).then(|| PathBuf::from(short))
}

/// A server started by its short 8.3 path runs, as Windows names it, from that path (as `C:\Users\ZQTEST~1\…`;
/// GitHub's Windows runner's TEMP is in that form, 25 December 2026): it's found running from its folder however the
/// folder is named, so its files are never moved from under it. The stand-in, in a folder of this test's own with a
/// long name, so its drive gives it a short one.
#[cfg(windows)]
#[test]
fn a_server_started_by_its_short_path_is_found_running_from_its_folder() {
    let world = World::new("short-path");
    let servers = world.path("Servers With A Long Name");
    std::fs::create_dir_all(servers.join("Alpha")).unwrap();
    let program = servers.join("Alpha").join("project-reclaimer.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), &program).unwrap();
    let (Some(short), Some(short_servers)) = (short_form(&program), short_form(&servers)) else {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "skipped: 8.3 names are off on this drive, so nothing can be started by a short path");
        return;
    };
    let mut running = process::spawn_when_free(
        Command::new(&short).arg("worker").env(process::stand_in::WATCH, std::process::id().to_string()).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()),
    )
    .unwrap();
    let pid = running.id();
    let deadline = Instant::now() + Duration::from_secs(30);
    let found = loop {
        let found = install::setup::running_in(&servers);
        if !found.is_empty() || Instant::now() > deadline {
            break found;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let by_short = install::setup::running_in(&short_servers);
    let _ = running.kill();
    let _ = running.wait();
    assert_eq!(found.iter().map(|(found, _)| *found).collect::<Vec<_>>(), [pid], "found by its folder's long form: {found:?}");
    assert_eq!(by_short.iter().map(|(found, _)| *found).collect::<Vec<_>>(), [pid], "and by its short one: {by_short:?}");
}

/// A portable folder carried to another drive or computer, moved whole with nothing left where it was (the guide's
/// promise, checked 24 December 2026): its program finds its data beside it, its servers inside it (the setting names
/// them relative to the folder), each the same server as before (its row follows its stats key to the folder it's in
/// now), and the claim on them, naming where its data was, is taken back. The service run from each place, then
/// stopped; the server has no program, so nothing is started.
#[test]
fn a_portable_folder_carried_elsewhere_finds_its_data_and_its_servers_there() {
    let world = World::new("carried-portable");
    let tools = world.path("system-tools.txt");
    let run = |program: &Path, args: &[&str]| world.command(program, args).env("HURAGOK_TEST_SYSTEM_TOOLS", &tools).output().unwrap();
    // Its program inside its folder (inside an app on macOS)
    let program_in = World::portable_program;
    let first = world.path("Portable");
    ok(run(&huragok_exe(), &["install", "--portable", "--folder", &s(&first), "--yes"]));
    let alpha = first.join("huragok-servers").join("Alpha");
    std::fs::create_dir_all(alpha.join("data")).unwrap();
    std::fs::write(alpha.join("dedicated.toml"), "[[server]]\nname = \"Alpha\"\nport = 46190\n").unwrap();
    std::fs::write(alpha.join("data").join("stats-key.json"), r#"{"public_key": "zq-carried-test-key"}"#).unwrap();
    ok(run(&program_in(&first), &["setting", "name", "Test Super"]));
    // Its service, from where it was made: Alpha known, its row's id kept
    struct Stops(Vec<PathBuf>, PathBuf);
    impl Drop for Stops {
        fn drop(&mut self) {
            for program in &self.0 {
                let _ = Command::new(program).arg("stop").env("HURAGOK_TEST_SYSTEM_TOOLS", &self.1).output();
            }
        }
    }
    let carried = world.path("Elsewhere").join("Carried here");
    let _stops = Stops(vec![program_in(&first), program_in(&carried)], tools.clone());
    let serve = |folder: &Path| {
        let program = program_in(folder);
        let mut service = world.command(&program, &["service"]).env("HURAGOK_TEST_SYSTEM_TOOLS", &tools).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        wait_for("the service to answer", || run(&program, &["status"]).status.success());
        wait_for("Alpha to be known", || said(&run(&program, &["status"])).contains("Alpha"));
        let status = ok(run(&program, &["status"]));
        let db = db::Db::open(&folder.join("huragok-data").join("huragok.db")).unwrap();
        let row: (i64, String) = db.conn().query_row("SELECT id, folder FROM servers WHERE name = 'Alpha'", [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        drop(db);
        let claim = service::claim::claimant(&folder.join("huragok-servers")).map(|data| service::places::plain(&data));
        let stopped = said(&run(&program, &["stop"]));
        let _ = service.wait();
        (status, row, claim, stopped)
    };
    let (status, (id, was), claim, _) = serve(&first);
    let plain = service::places::plain;
    assert!(status.contains(&format!("servers {}", plain(&first.join("huragok-servers")).display())), "{status}");
    assert_eq!(plain(Path::new(&was)), plain(&alpha));
    assert_eq!(claim, Some(plain(&first.join("huragok-data"))));
    // Carried: the whole folder moved elsewhere (another drive, another computer), nothing left where it was
    std::fs::create_dir_all(carried.parent().unwrap()).unwrap();
    wait_for("the folder to move", || std::fs::rename(&first, &carried).is_ok());
    assert!(!first.exists());
    assert_eq!(servers_setting(&carried.join("huragok-data")).as_deref(), Some("huragok-servers"), "named inside its folder");
    let (status, (id_now, now), claim, _) = serve(&carried);
    assert!(status.contains(&format!("data {}", plain(&carried.join("huragok-data")).display())), "its data beside its program: {status}");
    assert!(status.contains(&format!("servers {}", plain(&carried.join("huragok-servers")).display())), "its servers inside it: {status}");
    assert_eq!(id_now, id, "the same server, its history kept: {status}");
    assert_eq!(plain(Path::new(&now)), plain(&carried.join("huragok-servers").join("Alpha")), "its row follows it");
    assert_eq!(claim, Some(plain(&carried.join("huragok-data"))), "the claim taken back for where it is now");
    assert_eq!(ok(run(&program_in(&carried), &["setting", "name"])).trim(), "name = \"Test Super\"", "the same data");
}

#[test]
fn a_setting_is_shown_set_checked_and_cleared() {
    let world = World::new("setting");
    let d = s(&world.path("data"));
    let later = " (Huragok isn't running: it's read as Huragok next starts)";
    assert_eq!(ok(world.huragok(&["setting", "stats.relay", "--data", &d])).trim(), "stats.relay: its default");
    assert_eq!(ok(world.huragok(&["setting", "stats.relay", "false", "--data", &d])).trim(), format!("stats.relay = false{later}"));
    assert_eq!(ok(world.huragok(&["setting", "stats.relay", "--data", &d])).trim(), "stats.relay = false");
    assert_eq!(ok(world.huragok(&["setting", "restarts.daily_restart", "04:00", "--data", &d])).trim(), format!("restarts.daily_restart = \"04:00\"{later}"));
    let refused = world.huragok(&["setting", "restarts.max_failures", "lots", "--data", &d]);
    assert!(!refused.status.success() && said(&refused).contains("isn't a whole number"), "{}", said(&refused));
    assert_eq!(ok(world.huragok(&["setting", "stats.relay", "--clear", "--data", &d])).trim(), format!("stats.relay is back to its default{later}"));
    assert_eq!(ok(world.huragok(&["setting", "stats.relay", "--data", &d])).trim(), "stats.relay: its default");
    // A key nothing reads is refused, the close ones named (it was stored without a word), and so is a value Vergil
    // wouldn't take
    let typo = world.huragok(&["setting", "watchdog.daed", "act", "--data", &d]);
    assert!(!typo.status.success() && said(&typo).contains("did you mean watchdog.dead?"), "{}", said(&typo));
    let unread = world.huragok(&["setting", "watchdog.daed", "--data", &d]);
    assert!(!unread.status.success() && said(&unread).contains("isn't one of Huragok's settings"), "{}", said(&unread));
    assert_eq!(ok(world.huragok(&["setting", "watchdog.dead", "act", "--data", &d])).trim(), format!("watchdog.dead = \"act\"{later}"));
    let vergils = world.huragok(&["setting", "commands.prefix", "/", "--data", &d]);
    assert!(!vergils.status.success() && said(&vergils).contains("the game keeps / for itself"), "{}", said(&vergils));
}

#[test]
fn the_program_prints_the_licence_texts_it_carries_without_starting_huragok() {
    let world = World::new("licences");
    let data = world.path("data");
    let all = ok(world.huragok(&["licences", "--data", &s(&data)]));
    assert!(all.starts_with("Huragok's program is compiled from ") && all.contains("Apache License"), "{}", &all[..all.len().min(600)]);
    // Every crate in NOTICE's list is there, by its name, with its version
    for name in ["serde", "tokio", "rusqlite", "egui", "zstd-sys", "twilight-model", "ring"] {
        assert!(all.contains(&format!(" {name} ")) || all.contains(&format!("  {name} ")), "{name}");
    }
    let one = ok(world.huragok(&["licenses", "zstd-sys", "--data", &s(&data)]));
    assert!(one.starts_with("zstd-sys ") && one.contains("---- its LICENSE"), "{one}");
    let unknown = world.huragok(&["licences", "no-such-crate", "--data", &s(&data)]);
    assert_eq!(unknown.status.code(), Some(2), "{}", said(&unknown));
    assert!(!data.exists(), "nothing started, nothing written");
}

/// At boot is recommended on macOS and Linux (D18); on Windows at login (decided 24 December 2026).
#[test]
fn install_recommends_starting_by_itself_when_nothing_is_set() {
    let world = World::new("recommend");
    let (d, p) = (s(&world.path("data")), s(&world.program_folder()));
    let text = ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &s(&world.path("servers")), "--yes"]));
    if cfg!(windows) {
        assert!(text.contains("Starts by itself: off. Recommended: `huragok autostart login`, when you sign in (recommended)"), "{text}");
        assert!(!text.contains("autostart boot"), "{text}");
    } else {
        assert!(text.contains("Starts by itself: off. Recommended: `huragok autostart boot`, when the computer starts, with nobody signed in"), "{text}");
    }
}

/// Decided 24 December 2026: a Windows build never offers or makes a task at boot. `install --autostart boot` is refused
/// before anything is made, and `autostart boot` (with or without `--show`) says why and does nothing; macOS and Linux
/// still take it (Linux's own is proven by `a_real_boot_entry_lingers_and_lets_go_of_lingering_again`).
#[test]
fn a_windows_build_never_offers_or_makes_a_task_at_boot() {
    let world = World::new("no-boot");
    let data = world.path("data");
    let (d, p) = (s(&data), s(&world.program_folder()));
    let servers = s(&world.path("servers"));
    if !cfg!(windows) {
        // Shown only, never made here (a real entry would reach the system's own): at boot's own entry
        ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &servers, "--yes"]));
        let shown = ok(world.huragok(&["autostart", "boot", "--show", "--data", &d, "--program", &p]));
        assert!(shown.starts_with("at boot on "), "{shown}");
        return;
    }
    // Refused before anything is made, so nothing of the system's is ever reached
    let install = world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &servers, "--autostart", "boot", "--yes"]);
    assert_eq!(install.status.code(), Some(2), "{}", said(&install));
    assert!(said(&install).contains("On Windows, Huragok starts by itself at login, never at boot"), "{}", said(&install));
    assert!(!data.exists() && !world.program().exists(), "nothing made");
    ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &servers, "--yes"]));
    for args in [&["autostart", "boot", "--data", &d, "--program", &p][..], &["autostart", "boot", "--show", "--data", &d, "--program", &p][..]] {
        let refused = world.huragok(args);
        assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
        let text = said(&refused);
        assert!(text.contains("`huragok autostart login`") && !text.contains("<BootTrigger"), "{text}");
    }
    assert!(ok(world.huragok(&["autostart", "--data", &d, "--program", &p])).contains("starts by itself: off"), "nothing was registered");
    assert_eq!(said(&world.huragok(&["autostart", "sometimes", "--data", &d])).lines().next(), Some("huragok autostart [off|login] [--show] [--yes]"));
}

#[test]
fn autostart_show_prints_the_entry_and_writes_nothing() {
    let world = World::new("show");
    let (d, p) = (s(&world.path("data")), s(&world.program_folder()));
    ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &s(&world.path("servers")), "--yes"]));
    let text = ok(world.huragok(&["autostart", "login", "--show", "--data", &d, "--program", &p]));
    assert!(text.contains("--autostarted"), "{text}");
    if cfg!(windows) {
        assert!(text.contains("<LogonTrigger>") && text.contains(&s(&world.program())), "{text}");
    } else if cfg!(target_os = "linux") {
        assert!(text.contains("KillMode=process"), "{text}");
    }
    if !cfg!(windows) {
        let boot = ok(world.huragok(&["autostart", "boot", "--show", "--data", &d, "--program", &p]));
        assert!(boot.contains("at boot"), "{boot}");
        assert_eq!(said(&world.huragok(&["autostart", "sometimes", "--data", &d])).lines().next(), Some("huragok autostart [off|login|boot] [--show] [--yes]"));
    }
    assert!(ok(world.huragok(&["autostart", "--data", &d, "--program", &p])).contains("starts by itself: off"), "nothing was registered");
    assert!(!world.path("home").join("config").exists(), "no unit written");
}

/// A port free on TCP and UDP, in a range nothing live uses (never 49170-49199).
fn free_port() -> u16 {
    for port in 46900..47100u16 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() && std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free port in 46900-47099");
}

/// Registers a real login entry for a test data folder once, proves it starts Huragok (on Windows with no console),
/// that taking it off never stops Huragok, and on Linux that stopping the unit never stops a game server (KillMode),
/// then takes it all off. Run by hand only: `cargo test -p huragok --test install -- --ignored`. Never an entry at
/// boot (that needs an administrator). On Linux it needs systemd for the user (WSL's Ubuntu with systemd=true).
#[test]
#[ignore]
fn a_real_login_entry_is_registered_starts_huragok_and_is_taken_off() {
    let mut world = World::new("huragok-test-login");
    world.real = true;
    let data = world.path("huragok-test-login-data");
    let servers = world.path("servers");
    let (d, p) = (s(&data), s(&world.program_folder()));
    let systemctl = |args: &[&str]| Command::new("systemctl").arg("--user").args(args).output().unwrap();
    let mut server_port = None;
    if cfg!(target_os = "linux") {
        // A server, the stand-in, kept up by this test's process rather than by the service the unit runs
        let port = free_port();
        let folder = servers.join("Alpha");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_huragok-stand-in"), folder.join("project-reclaimer")).unwrap();
        let toml = format!("[master]\nenabled = false\n\n[[server]]\nname = \"Alpha\"\nport = {port}\n");
        std::fs::write(folder.join("dedicated.toml"), toml).unwrap();
        let watch = format!("{}={}", process::stand_in::WATCH, std::process::id());
        let lifetime = format!("{}=600", process::stand_in::LIFETIME_VAR);
        assert!(systemctl(&["set-environment", &watch, &lifetime]).status.success());
        server_port = Some(port);
    }
    let text = ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &s(&servers), "--autostart", "login", "--yes"]));
    println!("{text}");
    // Started through it: the system keeps it up from now
    wait_for("the service started through the entry to answer", || world.huragok(&["status", "--data", &d]).status.success());
    let status = ok(world.huragok(&["status", "--data", &d]));
    println!("{status}");
    let state = ok(world.huragok(&["autostart", "--data", &d, "--program", &p]));
    println!("{state}");
    assert!(state.contains("starts by itself: at login"), "{state}");
    let service_pid = |status: &str| -> u32 { status.split("process ").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap() };
    if cfg!(windows) {
        let name = text.lines().find_map(|line| line.strip_prefix("Made the task ").map(|rest| rest.trim_end_matches(" in Task Scheduler").to_string()));
        let name = name.expect("a task was made");
        let query = Command::new("schtasks").args(["/Query", "/TN", &name, "/XML"]).output().unwrap();
        let xml = String::from_utf8_lossy(&query.stdout).into_owned();
        assert!(xml.contains("LogonTrigger") && xml.contains("--autostarted"), "{xml}");
        // No console: no console host under the service the task started
        let pid = service_pid(&status);
        let children = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &format!("(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | ForEach-Object {{ $_.Name }}) -join ','")])
            .output()
            .unwrap();
        let children = String::from_utf8_lossy(&children.stdout).trim().to_string();
        println!("the service ({pid}) started by the task has children: [{children}]");
        assert!(!children.contains("conhost"), "a console was opened: {children}");
    }
    if let Some(port) = server_port {
        let unit = text.lines().find_map(|line| line.strip_prefix("Enabled ").map(|rest| rest.trim_end_matches(" (systemctl --user)").to_string())).unwrap();
        let shown = String::from_utf8_lossy(&systemctl(&["show", &unit, "-p", "KillMode", "-p", "MainPID", "-p", "ActiveState"]).stdout).into_owned();
        println!("{shown}");
        assert!(shown.contains("KillMode=process") && shown.contains("ActiveState=active"), "{shown}");
        assert!(shown.contains(&format!("MainPID={}", service_pid(&status))), "the unit runs the service: {shown}");
        // Alpha's process, from the status as JSON
        let alpha = || -> Option<u64> {
            let json: serde_json::Value = serde_json::from_slice(&world.huragok(&["status", "--json", "--data", &d]).stdout).ok()?;
            let row = json["status"]["rows"].as_array()?.first()?.clone();
            (row["phase"] == "running").then(|| row["pid"].as_u64()).flatten()
        };
        wait_for("Alpha to run", || alpha().is_some());
        let pid = alpha().unwrap();
        println!("{}\nAlpha on port {port} is process {pid}", ok(world.huragok(&["status", "--data", &d])));
        let alive = |pid: u64| std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "));
        // Stopping the unit: Huragok closes, the server keeps running
        assert!(systemctl(&["stop", &unit]).status.success());
        wait_for("the service to end", || !world.huragok(&["status", "--data", &d]).status.success());
        let inactive = String::from_utf8_lossy(&systemctl(&["show", &unit, "-p", "ActiveState"]).stdout).into_owned();
        assert!(inactive.contains("ActiveState=inactive"), "{inactive}");
        assert!(alive(pid), "Alpha (process {pid}) still runs after the unit stopped");
        println!("the unit stopped ({}); Alpha (process {pid}) still runs", inactive.trim());
        // Started again: the same server picked back up
        assert!(systemctl(&["start", &unit]).status.success());
        wait_for("the service to answer again", || world.huragok(&["status", "--data", &d]).status.success());
        wait_for("Alpha picked back up", || alpha().is_some());
        assert_eq!(alpha(), Some(pid), "the same process, picked back up");
        println!("{}", ok(world.huragok(&["status", "--data", &d])));
        println!("{}", ok(world.huragok(&["server", "stop", "all", "--now", "--data", &d])));
        wait_for("Alpha to stop", || !alive(pid));
        let phase = || -> String {
            let json: serde_json::Value = serde_json::from_slice(&world.huragok(&["status", "--json", "--data", &d]).stdout).unwrap_or_default();
            json["status"]["rows"][0]["phase"].as_str().unwrap_or("").to_string()
        };
        let stopping = Instant::now();
        wait_for("Alpha, picked up, to be seen stopped", || phase() == "idle");
        println!("Alpha seen stopped {} ms after its process ended", stopping.elapsed().as_millis());
        println!("{}", ok(world.huragok(&["status", "--data", &d])));
    }
    // Taken off: Huragok keeps running, and only stops when asked
    let off = ok(world.huragok(&["autostart", "off", "--data", &d, "--program", &p]));
    println!("{off}");
    assert!(world.huragok(&["status", "--data", &d]).status.success(), "taking it off never stops Huragok");
    assert!(ok(world.huragok(&["autostart", "--data", &d, "--program", &p])).contains("starts by itself: off"));
    println!("{}", ok(world.huragok(&["uninstall", "--data", &d, "--program", &p, "--remove-data"])));
    if cfg!(target_os = "linux") {
        let _ = systemctl(&["unset-environment", process::stand_in::WATCH, process::stand_in::LIFETIME_VAR]);
    }
}

/// Linux at boot for real (D18): choosing it turns lingering on (the user's manager starts with the computer, nobody
/// signed in), the unit runs Huragok, and turning it off turns lingering off again, as Huragok turned it on. Run by
/// hand: `cargo test -p huragok --test install -- --ignored`, as a user lingering isn't on for (WSL's root is not).
#[test]
#[ignore]
#[cfg(target_os = "linux")]
fn a_real_boot_entry_lingers_and_lets_go_of_lingering_again() {
    let mut world = World::new("huragok-test-boot");
    world.real = true;
    let user = std::env::var("USER").unwrap_or_else(|_| "root".into());
    let lingering = || std::path::Path::new("/var/lib/systemd/linger").join(&user).exists();
    if lingering() {
        println!("{user} lingers already: nothing to prove here");
        return;
    }
    let data = world.path("huragok-test-boot-data");
    let (d, p) = (s(&data), s(&world.program_folder()));
    let text = ok(world.huragok(&["install", "--data", &d, "--program", &p, "--servers-folder", &s(&world.path("servers")), "--autostart", "boot", "--yes"]));
    println!("{text}");
    if text.contains("Couldn't turn lingering on") {
        // A system that won't let this user linger (WSL's logind: "No such device or address"): said honestly, the
        // sudo command given, and never claimed to start at boot
        assert!(text.contains("sudo loginctl enable-linger") && text.contains("at login on Linux until lingering is on"), "{text}");
        wait_for("the service started through the unit", || world.huragok(&["status", "--data", &d]).status.success());
        ok(world.huragok(&["autostart", "off", "--data", &d, "--program", &p]));
        ok(world.huragok(&["stop", "--data", &d]));
        println!("{}", ok(world.huragok(&["uninstall", "--data", &d, "--program", &p, "--remove-data"])));
        println!("lingering can't be turned on here: what's said about it was checked instead");
        return;
    }
    assert!(lingering(), "lingering on: {text}");
    let shown = String::from_utf8_lossy(&Command::new("loginctl").args(["show-user", &user, "-p", "Linger"]).output().unwrap().stdout).into_owned();
    assert!(shown.contains("Linger=yes"), "{shown}");
    wait_for("the service started through the unit", || world.huragok(&["status", "--data", &d]).status.success());
    assert!(ok(world.huragok(&["autostart", "--data", &d, "--program", &p])).contains("starts by itself: at boot"));
    let off = ok(world.huragok(&["autostart", "off", "--data", &d, "--program", &p]));
    println!("{off}");
    assert!(off.contains("Turned lingering off again"), "{off}");
    assert!(!lingering(), "Huragok's own lingering taken back");
    ok(world.huragok(&["stop", "--data", &d]));
    println!("{}", ok(world.huragok(&["uninstall", "--data", &d, "--program", &p, "--remove-data"])));
}
