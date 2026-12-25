//! The Mac's app (D19): `Huragok.app`, laid out as installing lays out `~/Applications/Huragok.app` (`install::layout`),
//! its `Info.plist` the one installing writes (`install::program::info_plist`, so the app downloaded, the app installed
//! and the app an update puts in all say the same), and signed ad hoc on a Mac.
//!
//! **Signed ad hoc, never with an identity (D3).** Apple Silicon runs nothing unsigned; the linker signs the program
//! alone, which leaves the app's `Info.plist` outside the seal, and a downloaded app sealed that way is called
//! "damaged" with no way to open it. `codesign --sign -` seals the whole app with no identity: Gatekeeper still
//! refuses it at first (not notarized), but the host can open it (D19: right-click and Open, or System Settings,
//! Privacy & Security, Open Anyway from macOS 15; or `xattr -dr com.apple.quarantine`).
//!
//! **Its icon**, the mark, is `Contents/Resources/Huragok.icns` (`mark::ICNS`, drawn by `cargo xtask icon`), named by
//! `CFBundleIconFile` in the `Info.plist`: the same file installing puts in `~/Applications/Huragok.app`.
//!
//! **`LSUIElement` isn't set:** Huragok's window is an ordinary app in the Dock while it's open; the service, run by
//! launchd from the same program, opens no window and so never shows there.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::archive::Entry;

/// The app's folder.
pub const APP: &str = "Huragok.app";
/// The program inside it.
pub const PROGRAM: &str = "Contents/MacOS/huragok";
/// Its Info.plist.
pub const PLIST: &str = "Contents/Info.plist";

/// Lays `Huragok.app` out in `folder` around `program`, for `version`; where it is.
pub fn lay_out(folder: &Path, program: &[u8], version: &str) -> std::io::Result<PathBuf> {
    let app = folder.join(APP);
    if app.exists() {
        std::fs::remove_dir_all(&app)?;
    }
    let exe = app.join(PROGRAM);
    std::fs::create_dir_all(exe.parent().unwrap_or(&app))?;
    std::fs::write(app.join(PLIST), install::program::info_plist(version))?;
    let icon = install::program::icon_of(&app);
    std::fs::create_dir_all(icon.parent().unwrap_or(&app))?;
    std::fs::write(&icon, mark::ICNS)?;
    std::fs::write(&exe, program)?;
    updates::swap::make_runnable(&exe, true)?;
    Ok(app)
}

/// Signs the app ad hoc and checks the seal (`codesign`, a Mac's own).
pub fn sign(app: &Path) -> Result<(), String> {
    codesign(Command::new("codesign").args(["--force", "--sign", "-"]).arg(app))?;
    codesign(Command::new("codesign").args(["--verify", "--strict", "--verbose=2"]).arg(app))
}

fn codesign(command: &mut Command) -> Result<(), String> {
    let ran = command.output().map_err(|error| format!("couldn't run codesign: {error}"))?;
    if ran.status.success() {
        Ok(())
    } else {
        Err(format!("codesign failed ({}): {}", ran.status, String::from_utf8_lossy(&ran.stderr).trim()))
    }
}

/// The app's files and folders for its zip, named from `Huragok.app/` in a fixed order: the program (whatever is in
/// `Contents/MacOS/`) runnable, everything else read-only to all but its owner, folders open.
pub fn entries(app: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries = vec![Entry { name: format!("{APP}/"), data: None, mode: 0o755 }];
    walk(app, APP, &mut entries)?;
    Ok(entries)
}

fn walk(folder: &Path, name: &str, entries: &mut Vec<Entry>) -> std::io::Result<()> {
    let mut children = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(std::fs::DirEntry::file_name);
    for child in children {
        let path = format!("{name}/{}", child.file_name().to_string_lossy());
        if child.file_type()?.is_dir() {
            entries.push(Entry { name: format!("{path}/"), data: None, mode: 0o755 });
            walk(&child.path(), &path, entries)?;
        } else {
            let runs = path.starts_with(&format!("{APP}/Contents/MacOS/"));
            entries.push(Entry { name: path, data: Some(std::fs::read(child.path())?), mode: if runs { 0o755 } else { 0o644 } });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::folder;

    #[test]
    fn the_app_is_laid_out_as_installing_lays_it_out() {
        let folder = folder("app");
        let program = crate::inspect::fake::macho(0x0100_000c);
        let app = lay_out(&folder, &program, "0.8.0-beta.1").unwrap();
        assert_eq!(app, folder.join("Huragok.app"));
        assert_eq!(std::fs::read(app.join(PROGRAM)).unwrap(), program);
        let plist = std::fs::read_to_string(app.join(PLIST)).unwrap();
        assert_eq!(plist, install::program::info_plist("0.8.0-beta.1"));
        for key in [
            "CFBundleExecutable</key>\n\t<string>huragok<",
            "CFBundleShortVersionString</key>\n\t<string>0.8.0<",
            "CFBundleVersion</key>\n\t<string>0.8.0-beta.1<",
            "LSMinimumSystemVersion</key>\n\t<string>11.0<",
            "CFBundleIconFile</key>\n\t<string>Huragok.icns<",
        ] {
            assert!(plist.contains(key), "{key}");
        }
        assert!(!plist.contains("LSUIElement"), "a window app shows in the Dock");
        // The icon the plist names, where it names it: the one installing puts in
        assert_eq!(std::fs::read(app.join("Contents").join("Resources").join("Huragok.icns")).unwrap(), mark::ICNS);
        // The program's place is installing's and the updater's
        assert_eq!(install::program::bundle_of(&app.join(PROGRAM)), Some(app.clone()));
        assert_eq!(updates::swap::info_plist_of(&app.join(PROGRAM)), Some(app.join(PLIST)));
        let names: Vec<(String, u32)> = entries(&app).unwrap().into_iter().map(|entry| (entry.name, entry.mode)).collect();
        assert_eq!(
            names,
            [
                ("Huragok.app/".to_string(), 0o755),
                ("Huragok.app/Contents/".to_string(), 0o755),
                ("Huragok.app/Contents/Info.plist".to_string(), 0o644),
                ("Huragok.app/Contents/MacOS/".to_string(), 0o755),
                ("Huragok.app/Contents/MacOS/huragok".to_string(), 0o755),
                ("Huragok.app/Contents/Resources/".to_string(), 0o755),
                ("Huragok.app/Contents/Resources/Huragok.icns".to_string(), 0o644),
            ]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(app.join(PROGRAM)).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // Laid out again over the last one, nothing of it is left
        std::fs::write(app.join("Contents").join("stale"), b"x").unwrap();
        lay_out(&folder, &program, "0.8.0").unwrap();
        assert!(!app.join("Contents").join("stale").exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// On a Mac (CI's): a real program, this test's own, in the app, sealed ad hoc and the seal checked.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_the_app_is_signed_ad_hoc_and_its_seal_holds() {
        let folder = folder("signed");
        let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let app = lay_out(&folder, &program, "0.8.0-beta.1").unwrap();
        sign(&app).unwrap();
        assert!(app.join("Contents").join("_CodeSignature").join("CodeResources").is_file());
        let shown = Command::new("codesign").args(["--display", "--verbose=2"]).arg(&app).output().unwrap();
        let shown = String::from_utf8_lossy(&shown.stderr);
        assert!(shown.contains("Signature=adhoc"), "{shown}");
        assert!(shown.contains("Identifier=io.github.littlegroove.huragok"), "{shown}");
        // The Info.plist is sealed: changed, the seal breaks
        std::fs::write(app.join(PLIST), install::program::info_plist("9.9.9")).unwrap();
        assert!(sign_checks(&app).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(target_os = "macos")]
    fn sign_checks(app: &Path) -> Result<(), String> {
        codesign(Command::new("codesign").args(["--verify", "--strict"]).arg(app))
    }
}
