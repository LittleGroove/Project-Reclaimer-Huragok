//! The program in its folder (D11): put there by a swap that works while it runs, and taken away again; and where it's
//! found: a Start menu shortcut on Windows, a desktop file on Linux, its own folder on macOS.
//!
//! **Its icon** (the mark, `crates/mark`): on Windows it's in the exe, which the shortcut shows. The Mac's app gets
//! `Contents/Resources/Huragok.icns`, named by its `Info.plist`. On Linux the desktop file names an icon of its own,
//! a PNG per size in the user's own icon theme (`~/.local/share/icons/hicolor/<size>x<size>/apps/`), put there with
//! the desktop file and taken away with it: never the machine's icons, never a portable copy (which has no desktop
//! file). Each system's program carries only its own: the others' would be dead weight. **An update refreshes them**
//! ([`refresh_icons`], decided 2026-12-03): the new version writes its own mark's bytes over the installed app's
//! icon and the desktop file's PNGs as it first starts, so a change to the mark needs no reinstall.
//!
//! **The swap** (`updates::swap`, which the updater uses too, D25): the new program is copied in beside the old one
//! (`huragok.exe.new`, flushed to the disk), the old one renamed aside (`huragok.exe.old`, the one previous version kept,
//! E6; on Linux and macOS kept by a second link, the new one renamed over the program in one step), and the new one
//! renamed into its place. Windows lets a running program be renamed but never overwritten or deleted, so a
//! Huragok running from the folder never stops an install, and the old version runs on until it's started again.
//!
//! **Taking it away** on Windows, from the program itself: a running program can't delete its own file, so a small
//! PowerShell waits for it to end and then removes the files and the folder (if nothing else is in it), with no window.

use std::io;
use std::path::{Path, PathBuf};

use crate::autostart::{Call, Runner};
use crate::entry::{self, System};
use crate::layout::{Layout, program_name};

pub use updates::swap::{Put, kept, old, put, put_app_from};

/// The app to put in whole for `program` from `this` (the program running), when there's one: on a Mac, this runs from
/// an app (one with its `Info.plist`: a download, or the read-only copy macOS runs it from) and the program goes into an
/// app that's put in whole (`updates::swap::whole_app`). Put in whole, its signature's seal holds, and nothing comes
/// with it that its files' bytes don't hold (a browser download's quarantine): the Mac audit of 26 December 2026
/// found the program alone copied out of the app, with the download's quarantine, into an app made around it with no
/// seal at all.
pub fn whole_app_from(this: &Path, program: &Path) -> Option<PathBuf> {
    let app = updates::swap::app_of(&updates::swap::real(this))?;
    (app.join("Contents").join("Info.plist").is_file() && updates::swap::whole_app(program).is_some()).then_some(app)
}

/// The `.old` and `.new` beside the program.
fn beside(program: &Path, ending: &str) -> PathBuf {
    updates::swap::beside(program, ending)
}

/// What taking the program away did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removed {
    /// Its files are gone (and its folder, if nothing else was in it).
    Gone,
    /// It's running from there: removed once it ends (Windows).
    Once(u32),
    /// It wasn't there.
    NotThere,
}

/// The PowerShell that removes the program once this process has ended: the files and the folder come in variables,
/// never quoted into the script.
pub fn removal_script() -> &'static str {
    "Wait-Process -Id $env:HURAGOK_WAIT -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; \
     foreach ($f in ($env:HURAGOK_FILES -split [char]10)) { if ($f) { Remove-Item -LiteralPath $f -Force -ErrorAction SilentlyContinue } }; \
     if (-not (Get-ChildItem -LiteralPath $env:HURAGOK_FOLDER -Force -ErrorAction SilentlyContinue)) { Remove-Item -LiteralPath $env:HURAGOK_FOLDER -Force -ErrorAction SilentlyContinue }"
}

/// Takes the program at `program` away (with its `.old` and `.new`), and its folder if that leaves it empty. `running`
/// is this process's own program: on Windows it can't be deleted while it runs, so a hidden PowerShell does it once
/// this process ends.
pub fn remove(program: &Path, running: Option<&Path>) -> io::Result<Removed> {
    let files = [program.to_path_buf(), old(program), beside(program, ".new")];
    if !files.iter().any(|file| file.exists()) {
        return Ok(Removed::NotThere);
    }
    let folder = program.parent().unwrap_or(Path::new(".")).to_path_buf();
    let is_running = running.is_some_and(|running| {
        let running = std::fs::canonicalize(running).ok();
        files.iter().any(|file| std::fs::canonicalize(file).ok() == running && running.is_some())
    });
    if cfg!(windows) && is_running {
        let list: Vec<String> = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
        let mut command = std::process::Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", removal_script()])
            .env("HURAGOK_WAIT", std::process::id().to_string())
            .env("HURAGOK_FILES", list.join("\n"))
            .env("HURAGOK_FOLDER", &folder)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Windows' CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP (winbase.h): no window, and outside this console's
            // Ctrl+C
            command.creation_flags(0x0800_0000 | 0x0000_0200);
        }
        process::keep_own_handles();
        command.spawn()?;
        return Ok(Removed::Once(std::process::id()));
    }
    for file in &files {
        match std::fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    if crate::folders::empty(&folder) {
        let _ = std::fs::remove_dir(&folder);
    }
    Ok(Removed::Gone)
}

/// The shortcut's or desktop file's place, for the data folder's names; none on macOS.
pub fn shortcut_file(layout: &Layout, names: &entry::Names) -> Option<PathBuf> {
    let menu = layout.menu.as_ref()?;
    match layout.system {
        System::Windows => Some(menu.join(format!("{}.lnk", names.shortcut))),
        System::Linux => Some(menu.join(format!("{}.desktop", desktop_name(names)))),
        System::MacOs => None,
    }
}

/// The shortcuts (Windows) or desktop files (Linux) of the installs beside this one that may run `program`: each other
/// data folder's install (`--data`) makes one of its own. On Linux a desktop file says what it runs (`Exec=`), so only
/// those naming `program` count; a Windows shortcut is counted whatever it runs (reading its target needs Windows' own
/// shell), so the program is kept whenever another Huragok install's shortcut is there. None on macOS (no shortcut).
pub fn other_shortcuts(layout: &Layout, names: &entry::Names, program: &Path) -> Vec<PathBuf> {
    let (Some(menu), Some(own)) = (layout.menu.as_ref(), shortcut_file(layout, names)) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(menu) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path != &own)
        .filter(|path| {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            match layout.system {
                System::Windows => name.starts_with(&format!("{} ", entry::NAME)) && name.ends_with(".lnk"),
                System::Linux => {
                    name.starts_with("huragok-")
                        && name.ends_with(".desktop")
                        && std::fs::read_to_string(path).is_ok_and(|text| text.contains(&format!("Exec={}", entry::desktop_quote(&program.to_string_lossy()))))
                }
                System::MacOs => false,
            }
        })
        .collect();
    found.sort();
    found
}

/// Linux: the desktop file's name without its ending, and its icon's (`huragok`, `huragok-<folder>-<hash>`).
pub fn desktop_name(names: &entry::Names) -> String {
    names.shortcut.replace(' ', "-").to_lowercase()
}

/// The desktop icons, by size: the Linux program's alone (and these tests'), as no other system's makes a desktop file.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
const DESKTOP_ICONS: &[(u32, &[u8])] = &mark::PNGS;
#[cfg(not(any(all(unix, not(target_os = "macos")), test)))]
const DESKTOP_ICONS: &[(u32, &[u8])] = &[];

/// Linux: the desktop file's icon, a PNG per size in the user's own icon theme
/// (`hicolor/<size>x<size>/apps/<desktop name>.png`), each with its bytes; none elsewhere.
pub fn icon_files(layout: &Layout, names: &entry::Names) -> Vec<(PathBuf, &'static [u8])> {
    let Some(theme) = layout.icons.as_ref().filter(|_| layout.system == System::Linux) else { return Vec::new() };
    let name = format!("{}.png", desktop_name(names));
    DESKTOP_ICONS.iter().map(|(size, bytes)| (theme.join(format!("{size}x{size}")).join("apps").join(&name), *bytes)).collect()
}

/// Puts the desktop file's icon in the user's icon theme (Linux).
fn put_icons(layout: &Layout, names: &entry::Names) -> Result<(), String> {
    for (file, bytes) in icon_files(layout, names) {
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
        std::fs::write(&file, bytes).map_err(|error| format!("couldn't write {}: {error}", file.display()))?;
    }
    Ok(())
}

/// After an update (D25; decided 2026-12-03): the icon files written again from this program's own mark, so a
/// change to the mark needs no reinstall. The Mac's app icon ([`ICON_FILE`]) when `program` is in its app; Linux's PNGs
/// in the user's own icon theme when this install's desktop file is there. Only a file whose bytes differ is written;
/// never the machine's icons, and nothing on Windows (the exe carries its own). The caller passes an installed program
/// only, never a portable copy. What was written.
///
/// A sealed app (its signature's `_CodeSignature/CodeResources` there: one put in whole, as a release's is) is never
/// written into: it came with its own version's icon, and a file written into it breaks its seal.
pub fn refresh_icons(layout: &Layout, names: &entry::Names, program: &Path) -> Result<Vec<PathBuf>, String> {
    let mut wanted: Vec<(PathBuf, &'static [u8])> = Vec::new();
    if let (Some(bundle), Some(bytes)) = (bundle_of(program), APP_ICON)
        && !sealed(&bundle)
    {
        wanted.push((icon_of(&bundle), bytes));
    }
    if shortcut_file(layout, names).is_some_and(|file| file.is_file()) {
        wanted.extend(icon_files(layout, names));
    }
    let mut written = Vec::new();
    for (file, bytes) in wanted {
        if std::fs::read(&file).is_ok_and(|now| now == bytes) {
            continue;
        }
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
        std::fs::write(&file, bytes).map_err(|error| format!("couldn't write {}: {error}", file.display()))?;
        written.push(file);
    }
    Ok(written)
}

/// Takes the desktop file's icon away again (Linux): the theme it was taken from, when any of it was there. The theme's
/// folders stay (other programs' icons share them).
pub fn remove_icons(layout: &Layout, names: &entry::Names) -> Result<Option<PathBuf>, String> {
    let mut removed = false;
    for (file, _) in icon_files(layout, names) {
        match std::fs::remove_file(&file) {
            Ok(()) => removed = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("couldn't remove {}: {error}", file.display())),
        }
    }
    Ok(layout.icons.clone().filter(|_| removed))
}

/// The PowerShell that makes a Windows shortcut (`WScript.Shell`, as Windows' own tools make them): every value in a
/// variable, never quoted into the script. Its icon is named outright, the program's own first icon, never left to
/// Windows (decided 2026-12-18: a shortcut made before a program had its icon kept a blank one through every
/// update).
pub fn shortcut_script() -> &'static str {
    "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:HURAGOK_LINK); \
     $s.TargetPath = $env:HURAGOK_TARGET; $s.Arguments = $env:HURAGOK_ARGUMENTS; \
     $s.WorkingDirectory = $env:HURAGOK_FOLDER; $s.Description = $env:HURAGOK_ABOUT; $s.IconLocation = $env:HURAGOK_ICON; $s.Save()"
}

/// The key of an installed copy's entry in Settings › Apps: the entries' own name for the data folder (`Huragok`, or
/// `Huragok-<folder>-<hash>` for another data folder's install).
pub fn apps_key(names: &entry::Names) -> String {
    names.task.clone()
}

/// An installed copy's entry in Settings › Apps (Windows): its name (with the data folder for another data folder's
/// install), this version, the program's folder, its icon named outright (the program, icon 0), and an Uninstall that
/// runs `huragok uninstall` for that data folder.
pub fn apps_entry(program: &Path, data: Option<&Path>, version: &str) -> crate::autostart::AppsEntry {
    let name = match data {
        Some(data) => format!("{} ({})", entry::NAME, data.display()),
        None => entry::NAME.to_string(),
    };
    // Always quoted, as Windows reads the line (a Windows path never holds a quote)
    let mut uninstall = format!("\"{}\" uninstall", program.display());
    if let Some(data) = data {
        uninstall.push_str(&format!(" --data \"{}\"", data.display()));
    }
    let size_kb = std::fs::metadata(program).map(|meta| meta.len() / 1024).unwrap_or(0);
    crate::autostart::AppsEntry {
        name,
        version: version.to_string(),
        publisher: "the Huragok contributors".into(),
        folder: program.parent().unwrap_or(Path::new(".")).to_string_lossy().into_owned(),
        icon: format!("{},0", program.display()),
        uninstall,
        size_kb: u32::try_from(size_kb).unwrap_or(u32::MAX),
    }
}

/// Writes an installed copy's shortcut and its Settings › Apps entry afresh (Windows), as every install and every update
/// does (decided 2026-12-18), so a fix to either reaches copies installed before; a Linux desktop file and its
/// icons likewise. Never a portable copy's (the caller passes an installed program only). What was written, in words.
pub fn refresh_entries(layout: &Layout, names: &entry::Names, program: &Path, data: Option<&Path>, version: &str, runner: &mut dyn Runner) -> Vec<String> {
    let mut said = Vec::new();
    match make_shortcut(layout, names, program, data, runner) {
        Ok(Some(file)) => said.push(format!("Shortcut: {}", file.display())),
        Ok(None) => {}
        Err(why) => said.push(format!("No shortcut: {why}")),
    }
    if layout.system == System::Windows {
        match runner.set_apps_entry(&apps_key(names), &apps_entry(program, data, version)) {
            Ok(()) => said.push(format!("Settings › Apps: {} {version}, its Uninstall runs `huragok uninstall`", entry::NAME)),
            Err(why) => said.push(format!("Settings › Apps entry not written: {why}")),
        }
    }
    said
}

/// Makes the shortcut (Windows) or desktop file (Linux) opening the window for this install, afresh: one there before is
/// taken away first, never written over (decided 2026-12-18). `data` is given for a data folder that isn't
/// the default one. Where it went, if anywhere.
pub fn make_shortcut(layout: &Layout, names: &entry::Names, program: &Path, data: Option<&Path>, runner: &mut dyn Runner) -> Result<Option<PathBuf>, String> {
    let Some(file) = shortcut_file(layout, names) else { return Ok(None) };
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
    match std::fs::remove_file(&file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(format!("couldn't take the old {} away: {error}", file.display())),
        _ => {}
    }
    match layout.system {
        System::Windows => {
            let arguments = data.map(|data| format!("--data {}", entry::windows_quote(&data.to_string_lossy()))).unwrap_or_default();
            let call = Call {
                env: vec![
                    ("HURAGOK_LINK".into(), file.to_string_lossy().into_owned()),
                    ("HURAGOK_TARGET".into(), program.to_string_lossy().into_owned()),
                    ("HURAGOK_ARGUMENTS".into(), arguments),
                    ("HURAGOK_FOLDER".into(), program.parent().unwrap_or(Path::new(".")).to_string_lossy().into_owned()),
                    ("HURAGOK_ABOUT".into(), format!("Huragok {}", entry::ABOUT)),
                    ("HURAGOK_ICON".into(), format!("{},0", program.display())),
                ],
                ..Call::new("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", shortcut_script()])
            };
            let ran = runner.run(&call).map_err(|error| format!("couldn't run PowerShell for the shortcut: {error}"))?;
            if !ran.ok {
                return Err(format!("couldn't make the shortcut {}: {}", file.display(), ran.said));
            }
        }
        _ => {
            put_icons(layout, names)?;
            let text = entry::desktop_file(&program.to_string_lossy(), data.map(|data| data.to_string_lossy()).as_deref(), &desktop_name(names));
            std::fs::write(&file, text).map_err(|error| format!("couldn't write {}: {error}", file.display()))?;
        }
    }
    Ok(Some(file))
}

/// The app bundle a macOS program is inside (`…/Huragok.app` for `…/Huragok.app/Contents/MacOS/huragok`), if it is.
pub fn bundle_of(program: &Path) -> Option<PathBuf> {
    updates::swap::app_of(program)
}

/// What a Mac's app says of itself, for the self-test's line about the program (the Mac audit of 26 December 2026:
/// what only a Mac can show, written where the report carries it): whether macOS runs it from a read-only copy of its
/// own (App Translocation, as it does an app opened where it was downloaded, still quarantined) and of which app,
/// whether it carries a browser download's quarantine, and whether its seal holds (`codesign --verify --strict`, a
/// Mac's own). Nothing for a program that isn't a Mac app's.
pub fn app_notes(program: &Path, system: System, runner: &mut dyn Runner) -> Vec<String> {
    let Some(app) = bundle_of(program).filter(|_| system == System::MacOs) else { return Vec::new() };
    let mut notes = Vec::new();
    if program.to_string_lossy().contains("/AppTranslocation/") {
        let of = translocated_from(program).map(|from| format!(" of {}", from.display())).unwrap_or_default();
        notes.push(format!("macOS runs it from a read-only copy{of} (App Translocation: an app opened where it was downloaded, still quarantined)"));
    }
    if quarantined(&app) || quarantined(program) {
        notes.push("it carries the quarantine of a browser's download".to_string());
    }
    let app_text = app.to_string_lossy().into_owned();
    notes.push(match runner.run(&Call::new("/usr/bin/codesign", &["--verify", "--strict", &app_text])) {
        Ok(ran) if ran.ok => "its seal holds (codesign --verify)".to_string(),
        Ok(ran) => format!("its seal doesn't hold (codesign --verify: {})", crate::autostart::tail(&ran.said)),
        Err(error) => format!("codesign couldn't be run ({error})"),
    });
    notes
}

/// The app macOS's read-only copy is of (App Translocation mounts the app where it was downloaded at a random place:
/// the mount says what it was made from).
#[cfg(target_os = "macos")]
fn translocated_from(program: &Path) -> Option<PathBuf> {
    let mounted = rustix::fs::statfs(program).ok()?;
    let from: Vec<u8> = mounted.f_mntfromname.iter().take_while(|byte| **byte != 0).map(|byte| *byte as u8).collect();
    Some(PathBuf::from(String::from_utf8(from).ok()?)).filter(|from| from.is_absolute())
}

#[cfg(not(target_os = "macos"))]
fn translocated_from(_program: &Path) -> Option<PathBuf> {
    None
}

/// Whether a file carries macOS's quarantine (a browser's download, and everything unpacked from one).
#[cfg(target_os = "macos")]
fn quarantined(path: &Path) -> bool {
    rustix::fs::getxattr_query(path, "com.apple.quarantine").is_ok()
}

#[cfg(not(target_os = "macos"))]
fn quarantined(_path: &Path) -> bool {
    false
}

/// The seal an app's signature puts on its files (`codesign`'s), inside the app.
pub const SEAL: [&str; 3] = ["Contents", "_CodeSignature", "CodeResources"];

/// Whether an app carries its signature's seal ([`SEAL`]): one put in whole, as a release's is.
pub fn sealed(bundle: &Path) -> bool {
    SEAL.iter().fold(bundle.to_path_buf(), |path, part| path.join(part)).is_file()
}

/// How an unsigned app is let through the first time (D3), as every message and doc says it: right-click and Open up to
/// macOS 14; from macOS 15 Open Anyway in System Settings (Apple took the right-click way out); or the quarantine taken
/// off in Terminal.
pub const OPEN_UNSIGNED: &str = "unsigned: the first time, on macOS 15 or later open it once, then click Open Anyway in System \
                                 Settings, Privacy & Security; on macOS 14 or earlier right-click it and choose Open";

/// The three numbers of a version, as `CFBundleShortVersionString` must be (`0.8.0-beta.1` is `0.8.0`, `0.10` is
/// `0.10.0`).
pub fn short_version(version: &str) -> String {
    let numbers = version.split(['-', '+']).next().unwrap_or_default();
    let mut parts: Vec<u64> = numbers.split('.').map_while(|part| part.parse().ok()).take(3).collect();
    parts.resize(3, 0);
    parts.iter().map(u64::to_string).collect::<Vec<_>>().join(".")
}

/// The app's icon in `Contents/Resources/`, as its `Info.plist` names it (`CFBundleIconFile`).
pub const ICON_FILE: &str = "Huragok.icns";

/// The app's icon: the Mac program's alone (and these tests'), as no other system's makes an app.
#[cfg(any(target_os = "macos", test))]
const APP_ICON: Option<&[u8]> = Some(mark::ICNS);
#[cfg(not(any(target_os = "macos", test)))]
const APP_ICON: Option<&[u8]> = None;

/// The app's `Info.plist` (D19: macOS ships as an `.app`, unsigned for now, D3). Opened from Finder it runs the
/// program with no words, which opens the window. Unsigned, a downloaded copy is let through the first time as
/// [`OPEN_UNSIGNED`] says, or after `xattr -dr com.apple.quarantine ~/Applications/Huragok.app`.
/// `CFBundleShortVersionString` is the version's three numbers, as macOS reads it (`0.8.0`); `CFBundleVersion` the
/// whole version (`0.8.0-beta.1`), which Finder's Get Info shows beside it. `CFBundleIconFile` is the mark,
/// [`ICON_FILE`] in `Contents/Resources/`.
pub fn info_plist(version: &str) -> String {
    let short = short_version(version);
    let version = crate::entry::xml(version);
    let label = crate::entry::LABEL;
    let keys = [
        ("CFBundleName", "Huragok".to_string()),
        ("CFBundleDisplayName", "Huragok".to_string()),
        ("CFBundleIdentifier", label.to_string()),
        ("CFBundleExecutable", "huragok".to_string()),
        ("CFBundleIconFile", ICON_FILE.to_string()),
        ("CFBundlePackageType", "APPL".to_string()),
        ("CFBundleShortVersionString", short),
        ("CFBundleVersion", version),
        ("LSMinimumSystemVersion", "11.0".to_string()),
    ];
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    for (key, value) in keys {
        out.push_str(&format!("\t<key>{key}</key>\n\t<string>{value}</string>\n"));
    }
    out.push_str("\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n");
    out
}

/// The app's icon file in the app `bundle`.
pub fn icon_of(bundle: &Path) -> PathBuf {
    bundle.join("Contents").join("Resources").join(ICON_FILE)
}

/// Makes a macOS program's app around it: its `Info.plist` and its icon (a program not in a bundle: nothing). Where it
/// went.
pub fn make_bundle(program: &Path, version: &str) -> std::io::Result<Option<PathBuf>> {
    let Some(bundle) = bundle_of(program) else { return Ok(None) };
    let plist = bundle.join("Contents").join("Info.plist");
    std::fs::create_dir_all(plist.parent().unwrap_or(&bundle))?;
    std::fs::write(&plist, info_plist(version))?;
    if let Some(bytes) = APP_ICON {
        let icon = icon_of(&bundle);
        std::fs::create_dir_all(icon.parent().unwrap_or(&bundle))?;
        std::fs::write(&icon, bytes)?;
    }
    Ok(Some(bundle))
}

/// Takes a macOS app away once its program is gone: what an app of Huragok's holds (its `Info.plist`, its icon, its
/// signature's seal, and the copies an update a file at a time kept beside them), then each folder left empty; and the
/// app an update kept whole beside it (`Huragok.app.old`, `.new`, `.failed`). Anything else in the app stays, and its
/// folders with it: a portable copy from before 23 December 2026 kept its data inside it, beside the program. Before
/// the Mac audit of 26 December 2026 the seal was left, and with it a broken `Huragok.app` in Applications.
pub fn remove_bundle(program: &Path) {
    let Some(bundle) = bundle_of(program) else { return };
    let contents = bundle.join("Contents");
    let seal = SEAL.iter().fold(bundle.clone(), |path, part| path.join(part));
    for file in [contents.join("Info.plist"), contents.join("Info.plist.old"), contents.join("Info.plist.new"), icon_of(&bundle), seal] {
        let _ = std::fs::remove_file(file);
    }
    for folder in [contents.join("_CodeSignature"), contents.join("Resources"), contents.join("MacOS"), contents, bundle.clone()] {
        if crate::folders::empty(&folder) {
            let _ = std::fs::remove_dir(&folder);
        }
    }
    for ending in [".old", ".new", ".failed"] {
        let kept = updates::swap::beside(&bundle, ending);
        let whole = kept.symlink_metadata().is_ok_and(|meta| meta.is_dir());
        // Never one holding a portable copy's data (an app is only ever kept whole without it)
        if whole && !kept.join("Contents").join("MacOS").join(service::places::PORTABLE_DATA).exists() {
            let _ = std::fs::remove_dir_all(&kept);
        }
    }
}

/// The program's file name here.
pub fn name() -> &'static str {
    program_name(System::this())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join("huragok-install-tests").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn the_program_goes_in_by_a_swap_keeping_one_previous_version() {
        let root = root("put");
        let (first, second) = (root.join("first"), root.join("second"));
        std::fs::write(&first, b"version 1").unwrap();
        std::fs::write(&second, b"version 2").unwrap();
        let program = root.join("Programs").join("Huragok").join(name());
        assert_eq!(put(&first, &program).unwrap(), Put::Copied(false));
        assert_eq!(put(&first, &program).unwrap(), Put::Same, "the same program: nothing to do");
        assert_eq!(put(&program, &program).unwrap(), Put::Here, "run from where it's installed");
        assert_eq!(put(&second, &program).unwrap(), Put::Copied(true));
        assert_eq!(std::fs::read(&program).unwrap(), b"version 2");
        assert_eq!(std::fs::read(old(&program)).unwrap(), b"version 1", "one previous version kept");
        assert!(!beside(&program, ".new").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(std::fs::metadata(old(&program)).unwrap().permissions().mode() & 0o777, 0o644, "not a command");
        }
        assert_eq!(remove(&program, None).unwrap(), Removed::Gone);
        assert!(!program.exists() && !old(&program).exists() && !program.parent().unwrap().exists());
        assert_eq!(remove(&program, None).unwrap(), Removed::NotThere);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_running_program_is_renamed_aside_never_overwritten() {
        // Windows: a running program can be renamed, never written over; the swap only renames it
        let root = root("put-running");
        let program = root.join("Huragok").join(name());
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        let this = std::env::current_exe().unwrap();
        std::fs::copy(&this, &program).unwrap();
        // A copy of these tests, running the one that stays up until it's told to end (started as soon as it's written:
        // waited out while another test's child holds it busy on Linux, ETXTBSY)
        let (up, end) = (root.join("up"), root.join("end"));
        let mut running = process::spawn_when_free(
            std::process::Command::new(&program)
                .args(["--ignored", "--exact", "program::tests::stays_up_until_told", "--nocapture"])
                .env("HURAGOK_STAY_UP", &root)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null()),
        )
        .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !up.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(up.exists(), "the copy is running");
        let newer = root.join("newer");
        std::fs::write(&newer, b"a newer build").unwrap();
        let done = put(&newer, &program);
        std::fs::write(&end, b"").unwrap();
        let _ = running.wait();
        assert_eq!(done.unwrap(), Put::Copied(true));
        assert_eq!(std::fs::read(&program).unwrap(), b"a newer build");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Run only by `a_running_program_is_renamed_aside_never_overwritten`, in a copy of these tests: says it's up,
    /// then stays up until it's told to end (60 s at most).
    #[test]
    #[ignore]
    fn stays_up_until_told() {
        let Some(root) = std::env::var_os("HURAGOK_STAY_UP").map(PathBuf::from) else { return };
        std::fs::write(root.join("up"), b"").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !root.join("end").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn a_macos_program_lives_in_its_app_with_an_info_plist() {
        let root = root("bundle");
        let app = root.join("Applications").join("Huragok.app");
        let program = app.join("Contents").join("MacOS").join("huragok");
        assert_eq!(bundle_of(&program), Some(app.clone()));
        assert_eq!(bundle_of(&root.join("huragok")), None);
        let plist = info_plist("0.8.0-beta.1");
        for key in ["<key>CFBundleExecutable</key>\n\t<string>huragok</string>", "<string>APPL</string>", "<string>io.github.littlegroove.huragok</string>"] {
            assert!(plist.contains(key), "{key}: {plist}");
        }
        // macOS takes three numbers as the version people read; the whole one is the bundle's version beside it
        assert!(plist.contains("<key>CFBundleShortVersionString</key>\n\t<string>0.8.0</string>"), "{plist}");
        assert!(plist.contains("<key>CFBundleVersion</key>\n\t<string>0.8.0-beta.1</string>"), "{plist}");
        for (version, short) in [("0.8.0", "0.8.0"), ("0.8.0-dev", "0.8.0"), ("0.10", "0.10.0"), ("1.2.3+build.4", "1.2.3"), ("12.0.1-beta.10", "12.0.1")] {
            assert_eq!(short_version(version), short, "{version}");
        }
        // Its icon, the mark, named as the app's
        assert!(plist.contains("<key>CFBundleIconFile</key>\n\t<string>Huragok.icns</string>"), "{plist}");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"the program").unwrap();
        assert_eq!(make_bundle(&program, "1.0").unwrap(), Some(app.clone()));
        assert!(app.join("Contents").join("Info.plist").is_file());
        assert_eq!(icon_of(&app), app.join("Contents").join("Resources").join("Huragok.icns"));
        assert_eq!(std::fs::read(icon_of(&app)).unwrap(), mark::ICNS);
        // Its seal, and the app an update kept whole beside it (the Mac audit of 26 December 2026: the seal was left,
        // and with it a broken Huragok.app); never an app beside it holding a portable copy's data
        let seal = SEAL.iter().fold(app.clone(), |path, part| path.join(part));
        let old_app = root.join("Applications").join("Huragok.app.old");
        let with_data = root.join("Applications").join("Huragok.app.failed").join("Contents").join("MacOS").join("huragok-data");
        for file in [seal.clone(), old_app.join("Contents").join("MacOS").join("huragok"), with_data.join("huragok.db")] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"x").unwrap();
        }
        assert_eq!(remove(&program, None).unwrap(), Removed::Gone);
        remove_bundle(&program);
        assert!(!app.exists(), "the whole app goes, its icon and its seal too");
        assert!(!old_app.exists(), "and the one kept beside it");
        assert!(with_data.join("huragok.db").is_file(), "never data");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `codesign` as a stand-in: its answer, and every line it was asked.
    struct Codesign {
        holds: bool,
        asked: Vec<String>,
    }

    impl Runner for Codesign {
        fn run(&mut self, call: &crate::autostart::Call) -> io::Result<crate::autostart::Ran> {
            self.asked.push(call.line());
            let said = if self.holds { "" } else { "/Users/x/Applications/Huragok.app: a sealed resource is missing or invalid\nfile added: /Users/x/Applications/Huragok.app/Contents/MacOS/huragok.old" };
            Ok(crate::autostart::Ran { ok: self.holds, said: said.into() })
        }
    }

    /// The Mac audit of 26 December 2026: what only a Mac can show about its app (macOS running it from a read-only
    /// copy, the download's quarantine, whether its seal holds) is said on the self-test's line about the program, so
    /// a Mac host's report shows it.
    #[test]
    fn a_macs_app_says_where_macos_runs_it_from_and_whether_its_seal_holds() {
        let program = Path::new("/Users/x/Applications/Huragok.app/Contents/MacOS/huragok");
        let mut holds = Codesign { holds: true, asked: Vec::new() };
        assert_eq!(app_notes(program, System::MacOs, &mut holds), ["its seal holds (codesign --verify)"]);
        assert_eq!(holds.asked, ["/usr/bin/codesign --verify --strict /Users/x/Applications/Huragok.app"]);
        let notes = app_notes(program, System::MacOs, &mut Codesign { holds: false, asked: Vec::new() });
        assert!(notes[0].starts_with("its seal doesn't hold (codesign --verify: ") && notes[0].contains("file added"), "{notes:?}");
        let moved = Path::new("/private/var/folders/x/T/AppTranslocation/ABCD/d/Huragok.app/Contents/MacOS/huragok");
        let notes = app_notes(moved, System::MacOs, &mut Codesign { holds: true, asked: Vec::new() });
        assert!(notes[0].starts_with("macOS runs it from a read-only copy") && notes[0].contains("(App Translocation: "), "{notes:?}");
        // Not a Mac app's program, or not on a Mac: nothing said, nothing run
        let mut none = Codesign { holds: true, asked: Vec::new() };
        assert!(app_notes(Path::new("/home/u/.local/bin/huragok"), System::MacOs, &mut none).is_empty());
        assert!(app_notes(program, System::Linux, &mut none).is_empty() && none.asked.is_empty());
    }

    /// On a Mac (GitHub's): the real `codesign` on a real app, signed ad hoc as a release's is, and its quarantine.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_the_apps_seal_and_quarantine_are_said_as_they_are() {
        let root = root("app-notes");
        let app = root.join("Huragok.app");
        let program = app.join("Contents").join("MacOS").join("huragok");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        std::fs::write(app.join("Contents").join("Info.plist"), info_plist("1.0.0")).unwrap();
        let signed = std::process::Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app).output().unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        let mut os = crate::autostart::Os;
        assert_eq!(app_notes(&program, System::MacOs, &mut os), ["its seal holds (codesign --verify)"]);
        rustix::fs::setxattr(&app, "com.apple.quarantine", b"0083;00000000;Safari;", rustix::fs::XattrFlags::empty()).unwrap();
        std::fs::write(program.with_file_name("huragok.old"), b"kept inside the app, as before 26 December 2026").unwrap();
        let notes = app_notes(&program, System::MacOs, &mut os);
        assert_eq!(notes[0], "it carries the quarantine of a browser's download");
        assert!(notes[1].starts_with("its seal doesn't hold (codesign --verify: "), "{notes:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Runs nothing: Linux's desktop file is written, never made by a tool.
    struct Nothing;

    impl Runner for Nothing {
        fn run(&mut self, _call: &crate::autostart::Call) -> io::Result<crate::autostart::Ran> {
            Err(io::Error::other("nothing runs here"))
        }
    }

    #[test]
    fn the_desktop_file_shows_the_mark_from_the_users_own_icon_theme_and_takes_it_away_again() {
        let root = root("icons");
        let home = root.join("home").to_string_lossy().into_owned();
        let linux = Layout::of(System::Linux, &|name| (name == "HOME").then(|| home.clone()));
        let theme = root.join("home").join(".local").join("share").join("icons").join("hicolor");
        assert_eq!(linux.icons.as_ref(), Some(&theme), "the user's own: never the machine's");
        let program = root.join("home").join(".local").join("bin").join("huragok");
        assert_eq!(desktop_name(&entry::names("", true)), "huragok");
        for names in [entry::names("", true), entry::names("/tmp/huragok test", false)] {
            let name = desktop_name(&names);
            let file = make_shortcut(&linux, &names, &program, None, &mut Nothing).unwrap().unwrap();
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains(&format!("\nIcon={name}\n")), "{text}");
            assert_eq!(file.file_name().unwrap().to_string_lossy(), format!("{name}.desktop"), "the icon is named as its desktop file");
            let files = icon_files(&linux, &names);
            assert_eq!(files.len(), 5, "{files:?}");
            for ((path, bytes), size) in files.iter().zip([48, 64, 128, 256, 512]) {
                assert_eq!(path, &theme.join(format!("{size}x{size}")).join("apps").join(format!("{name}.png")));
                assert_eq!(std::fs::read(path).unwrap(), *bytes);
                assert_eq!(*bytes, mark::png(size).unwrap());
            }
        }
        // Each install takes its own away, and only its own; the theme's folders stay for other programs' icons
        let test = entry::names("/tmp/huragok test", false);
        assert_eq!(remove_icons(&linux, &test).unwrap(), Some(theme.clone()));
        assert!(icon_files(&linux, &test).iter().all(|(path, _)| !path.exists()));
        assert!(icon_files(&linux, &entry::names("", true)).iter().all(|(path, _)| path.is_file()), "the default install's are left");
        assert_eq!(remove_icons(&linux, &test).unwrap(), None, "nothing there: nothing said");
        assert_eq!(remove_icons(&linux, &entry::names("", true)).unwrap(), Some(theme.clone()));
        assert!(theme.join("48x48").join("apps").is_dir());
        // Windows' exe and the Mac's app carry their own: nothing in a theme
        for system in [System::Windows, System::MacOs] {
            let layout = Layout::of(system, &|name| (name == "HOME" || name == "APPDATA").then(|| home.clone()));
            assert!(icon_files(&layout, &entry::names("", true)).is_empty(), "{system:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_update_writes_the_icons_again_from_the_new_programs_own_mark_and_only_where_its_install_put_them() {
        // Decided 2026-12-03: a future change to the mark needs no reinstall
        let root = root("refresh");
        let home = root.join("home").to_string_lossy().into_owned();
        let linux = Layout::of(System::Linux, &|name| (name == "HOME").then(|| home.clone()));
        let names = entry::names("", true);
        let program = root.join("home").join(".local").join("bin").join("huragok");
        // No desktop file (a portable copy has none, or it was never made): nothing written, the theme untouched
        assert_eq!(refresh_icons(&linux, &names, &program).unwrap(), Vec::<PathBuf>::new());
        assert!(icon_files(&linux, &names).iter().all(|(path, _)| !path.exists()));
        // Installed: last version's icons replaced by this one's, each once; the same bytes aren't written again
        make_shortcut(&linux, &names, &program, None, &mut Nothing).unwrap();
        for (path, _) in icon_files(&linux, &names) {
            std::fs::write(&path, b"last version's mark").unwrap();
        }
        let written = refresh_icons(&linux, &names, &program).unwrap();
        assert_eq!(written.len(), 5, "{written:?}");
        assert!(icon_files(&linux, &names).iter().all(|(path, bytes)| std::fs::read(path).unwrap() == *bytes));
        assert_eq!(refresh_icons(&linux, &names, &program).unwrap(), Vec::<PathBuf>::new(), "up to date: nothing written");
        // Another install's are left alone
        let other = entry::names("/tmp/huragok test", false);
        assert!(icon_files(&linux, &other).iter().all(|(path, _)| !path.exists()));
        // The Mac's app: its icon written over, in the app the program is in
        let mac = Layout::of(System::MacOs, &|name| (name == "HOME").then(|| home.clone()));
        let app = root.join("Applications").join("Huragok.app");
        let inside = app.join("Contents").join("MacOS").join("huragok");
        std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
        make_bundle(&inside, "1.0").unwrap();
        std::fs::write(icon_of(&app), b"last version's icns").unwrap();
        assert_eq!(refresh_icons(&mac, &entry::names("", true), &inside).unwrap(), vec![icon_of(&app)]);
        assert_eq!(std::fs::read(icon_of(&app)).unwrap(), mark::ICNS);
        // A sealed app (put in whole, as a release's): never written into, as a file written there breaks its seal
        // (the Mac audit of 26 December 2026)
        let seal = SEAL.iter().fold(app.clone(), |path, part| path.join(part));
        std::fs::create_dir_all(seal.parent().unwrap()).unwrap();
        std::fs::write(&seal, b"the seal").unwrap();
        std::fs::write(icon_of(&app), b"its own version's icns").unwrap();
        assert!(sealed(&app));
        assert_eq!(refresh_icons(&mac, &entry::names("", true), &inside).unwrap(), Vec::<PathBuf>::new());
        assert_eq!(std::fs::read(icon_of(&app)).unwrap(), b"its own version's icns");
        // A program in no app: nothing
        assert_eq!(refresh_icons(&mac, &entry::names("", true), &root.join("huragok")).unwrap(), Vec::<PathBuf>::new());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_shortcut_goes_in_the_start_menu_and_the_desktop_file_in_applications() {
        let windows = Layout::of(System::Windows, &|name| (name == "APPDATA").then(|| r"C:\Users\x\AppData\Roaming".to_string()));
        let plain = entry::names("", true);
        let file = shortcut_file(&windows, &plain).unwrap();
        assert!(file.ends_with(Path::new("Start Menu").join("Programs").join("Huragok.lnk")));
        let linux = Layout::of(System::Linux, &|name| (name == "HOME").then(|| "/home/u".to_string()));
        let test = entry::names("/tmp/huragok test", false);
        let file = shortcut_file(&linux, &test).unwrap();
        assert!(file.starts_with(Path::new("/home/u").join(".local").join("share").join("applications")));
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("huragok-huragok-test-") && name.ends_with(".desktop"), "{name}");
        assert_eq!(shortcut_file(&Layout::of(System::MacOs, &|_| None), &plain), None);
    }
}
