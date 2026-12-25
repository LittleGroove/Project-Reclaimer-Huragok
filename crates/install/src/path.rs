//! Huragok on the user's PATH (D27): installing it (never a portable copy) puts its folder where a terminal finds it,
//! so `huragok` works in any terminal opened from then on, and uninstalling takes it off again. Only ever the user's
//! own, never the machine's, never elevated.
//!
//! - **Windows:** the program's folder in the user's own `Path` (`HKCU\Environment`), written back as it was with the
//!   folder added at its end (`%VARIABLES%` and the rest untouched), and running programs told so (`WM_SETTINGCHANGE`):
//!   a terminal opened from then on has it, one already open doesn't.
//! - **macOS:** a link `~/.local/bin/huragok` to the program inside the app. macOS doesn't put `~/.local/bin` on the
//!   PATH by itself: when it isn't there, the line that puts it there is said, never written into a shell's file.
//! - **Linux:** the program is `~/.local/bin/huragok` already (installed elsewhere, a link there to it). Most desktops
//!   put `~/.local/bin` on the PATH; when it isn't there, that's said too.
//!
//! What it does to the PATH is worked out by pure functions ([`with`], [`without`]), tested on every system.

use std::path::{Path, PathBuf};

use crate::autostart::Runner;
use crate::entry::System;

/// Windows' Path entries as written, without empty ones.
fn entries(value: &str) -> impl Iterator<Item = &str> {
    value.split(';').filter(|entry| !entry.trim().is_empty())
}

/// An entry as it's compared: `%VARIABLES%` expanded from `env`, quotes and a last `\` off, case ignored.
fn compared(entry: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = entry.trim().trim_matches('"');
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match env(name) {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&format!("%{name}%")),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

/// Whether Windows' Path `value` holds `folder`, however it's written.
pub fn holds(value: &str, folder: &Path, env: &dyn Fn(&str) -> Option<String>) -> bool {
    let wanted = compared(&folder.display().to_string(), env);
    entries(value).any(|entry| compared(entry, env) == wanted)
}

/// Windows' Path with `folder` added at its end, the rest exactly as it was; `None` when it holds it already.
pub fn with(value: Option<&str>, folder: &Path, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let value = value.unwrap_or("");
    if holds(value, folder, env) {
        return None;
    }
    let kept = value.trim_end_matches(';');
    let folder = folder.display().to_string();
    Some(if kept.trim().is_empty() { folder } else { format!("{kept};{folder}") })
}

/// Windows' Path without `folder` (however it's written), the rest exactly as it was; `None` when it doesn't hold it.
pub fn without(value: &str, folder: &Path, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if !holds(value, folder, env) {
        return None;
    }
    let wanted = compared(&folder.display().to_string(), env);
    let kept: Vec<&str> = value.split(';').filter(|entry| entry.trim().is_empty() || compared(entry, env) != wanted).collect();
    Some(kept.join(";").trim_end_matches(';').to_string())
}

/// A Windows program's folder, read from its path's text on any system (a `\` is a separator only on Windows, and
/// these rules are tested everywhere).
fn windows_folder(program: &Path) -> Option<PathBuf> {
    let text = program.to_string_lossy();
    text.rfind(['\\', '/']).map(|at| PathBuf::from(&text[..at]))
}

/// `~/.local/bin`, where a user's own programs go on macOS and Linux.
pub fn user_bin(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME").filter(|home| !home.trim().is_empty()).map(|home| PathBuf::from(home).join(".local").join("bin"))
}

/// Whether the PATH `env` has (`:`-separated) holds `folder`.
fn on_unix_path(folder: &Path, env: &dyn Fn(&str) -> Option<String>) -> bool {
    let wanted = folder.to_string_lossy().trim_end_matches('/').to_string();
    env("PATH").is_some_and(|path| path.split(':').any(|entry| entry.trim_end_matches('/') == wanted))
}

/// The line that puts `~/.local/bin` on the PATH, for the shell that system starts terminals with.
fn path_line(system: System) -> String {
    match system {
        System::MacOs => "add this line to ~/.zprofile, then open a new terminal: export PATH=\"$HOME/.local/bin:$PATH\"".into(),
        _ => "add this line to ~/.profile, then sign in again: export PATH=\"$HOME/.local/bin:$PATH\"".into(),
    }
}

/// Puts the program on the user's PATH as its system does it: what was done, said.
pub fn add(system: System, program: &Path, runner: &mut dyn Runner, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    match system {
        System::Windows => {
            let Some(folder) = windows_folder(program) else { return Vec::new() };
            let folder = folder.as_path();
            let now = match runner.user_path() {
                Ok(now) => now,
                Err(why) => return vec![format!("Not put on your PATH ({why}): type the program's full path, {}", program.display())],
            };
            match with(now.as_deref(), folder, env) {
                None => vec![format!("{} is on your PATH: `huragok` works in any terminal", folder.display())],
                Some(value) => match runner.set_user_path(&value) {
                    Ok(()) => vec![format!(
                        "Put {} on your PATH (your own, not the computer's): `huragok` works in any terminal opened from now on",
                        folder.display()
                    )],
                    Err(why) => vec![format!("Not put on your PATH ({why}): type the program's full path, {}", program.display())],
                },
            }
        }
        System::MacOs | System::Linux => {
            let Some(bin) = user_bin(env) else { return vec!["Not put on your PATH: HOME isn't set".into()] };
            let link = bin.join("huragok");
            let mut said = Vec::new();
            if program != link {
                let installed = crate::layout::Layout::of(system, env).program();
                match place_link(&link, program, &installed) {
                    Ok(true) => said.push(format!("Linked {} to the program, for typing `huragok`", link.display())),
                    Ok(false) => {}
                    Err(why) => return vec![format!("Not put on your PATH ({why}): type the program's full path, {}", program.display())],
                }
            }
            if on_unix_path(&bin, env) {
                said.push(format!("{} is on your PATH: `huragok` works in any terminal", bin.display()));
            } else {
                said.push(format!("{} isn't on your PATH yet, so `huragok` alone isn't found: {}", bin.display(), path_line(system)));
            }
            said
        }
    }
}

/// Whether a link's target `to` is a Huragok program: the program in a Huragok app (`…/Huragok.app/Contents/MacOS/
/// huragok`, an install elsewhere, or one since moved or deleted), or `installed`, the default install's place.
/// Anything else is the user's own.
#[cfg_attr(not(unix), allow(dead_code))]
fn huragoks(to: &Path, installed: &Path) -> bool {
    let tail: Vec<String> = to.components().rev().take(4).map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    to == installed || tail == ["huragok", "MacOS", "Contents", "Huragok.app"]
}

/// `~/.local/bin/huragok` made a link to `program`: whether it made one (`false`: it's one already). A link there to
/// another Huragok program (an install elsewhere, [`huragoks`]) is pointed here now; anything else of that name is the
/// user's, and left alone. Every link there was taken for Huragok's and replaced, wherever it pointed (the audit of 7
/// December 2026, F14).
#[cfg(unix)]
fn place_link(link: &Path, program: &Path, installed: &Path) -> Result<bool, String> {
    match std::fs::read_link(link) {
        Ok(to) if to == program => return Ok(false),
        Ok(to) if huragoks(&link.parent().unwrap_or(Path::new("/")).join(&to), installed) => {
            // A link of Huragok's from before (an install elsewhere): pointed here now
            std::fs::remove_file(link).map_err(|error| format!("couldn't replace {}: {error}", link.display()))?;
        }
        Ok(to) => return Err(format!("{} is a link of your own (to {}), left alone", link.display(), to.display())),
        Err(_) if link.symlink_metadata().is_ok() => return Err(format!("{} is a file of your own, left alone", link.display())),
        Err(_) => {}
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("couldn't make {}: {error}", parent.display()))?;
    }
    std::os::unix::fs::symlink(program, link).map_err(|error| format!("couldn't link {}: {error}", link.display()))?;
    Ok(true)
}

#[cfg(not(unix))]
fn place_link(link: &Path, program: &Path, installed: &Path) -> Result<bool, String> {
    let _ = (program, installed);
    Err(format!("{} can't be linked from here", link.display()))
}

/// Takes the program off the user's PATH as [`add`] put it there: what was done, said (nothing when it wasn't there).
pub fn remove(system: System, program: &Path, runner: &mut dyn Runner, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    match system {
        System::Windows => {
            let Some(folder) = windows_folder(program) else { return Vec::new() };
            let folder = folder.as_path();
            let Ok(Some(now)) = runner.user_path() else { return Vec::new() };
            match without(&now, folder, env) {
                None => Vec::new(),
                Some(value) => match runner.set_user_path(&value) {
                    Ok(()) => vec![format!("Took {} off your PATH", folder.display())],
                    Err(why) => vec![format!("Couldn't take {} off your PATH ({why}): Windows' Edit environment variables for your account does it", folder.display())],
                },
            }
        }
        System::MacOs | System::Linux => {
            let Some(link) = user_bin(env).map(|bin| bin.join("huragok")) else { return Vec::new() };
            if link == program {
                return Vec::new(); // the program itself, which uninstalling removes
            }
            match std::fs::read_link(&link) {
                Ok(to) if to == program => match std::fs::remove_file(&link) {
                    Ok(()) => vec![format!("Removed the link {}", link.display())],
                    Err(error) => vec![format!("Couldn't remove the link {}: {error}", link.display())],
                },
                _ => Vec::new(), // not Huragok's link to this program: left alone
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "LOCALAPPDATA" => Some(r"C:\Users\José\AppData\Local".into()),
            "USERPROFILE" => Some(r"C:\Users\José".into()),
            _ => None,
        }
    }

    #[test]
    fn windows_path_gains_the_folder_at_its_end_once_and_keeps_the_rest_exactly() {
        let folder = Path::new(r"C:\Users\José\AppData\Local\Programs\Huragok");
        let before = r"%USERPROFILE%\.cargo\bin;C:\Tools;";
        assert_eq!(with(Some(before), folder, &env).as_deref(), Some(r"%USERPROFILE%\.cargo\bin;C:\Tools;C:\Users\José\AppData\Local\Programs\Huragok"));
        assert_eq!(with(None, folder, &env).as_deref(), Some(r"C:\Users\José\AppData\Local\Programs\Huragok"), "no Path of their own yet");
        assert_eq!(with(Some(""), folder, &env).as_deref(), Some(r"C:\Users\José\AppData\Local\Programs\Huragok"));
        // Already there, however it's written: nothing changes
        for there in [r"C:\Tools;c:\users\josé\appdata\local\programs\huragok\", r#""%LOCALAPPDATA%\Programs\Huragok";C:\Tools"#, r"C:/Users/José/AppData/Local/Programs/Huragok"] {
            assert_eq!(with(Some(there), folder, &env), None, "{there}");
        }
    }

    #[test]
    fn windows_path_loses_only_the_folder_and_nothing_else() {
        let folder = Path::new(r"C:\Users\José\AppData\Local\Programs\Huragok");
        let after = r"%USERPROFILE%\.cargo\bin;C:\Users\José\AppData\Local\Programs\Huragok;C:\Tools";
        assert_eq!(without(after, folder, &env).as_deref(), Some(r"%USERPROFILE%\.cargo\bin;C:\Tools"));
        assert_eq!(without(r"%LOCALAPPDATA%\Programs\Huragok\", folder, &env).as_deref(), Some(""), "written another way: still the folder");
        assert_eq!(without(r"C:\Tools", folder, &env), None, "not there: nothing to change");
        assert_eq!(without(r"C:\Programs\Huragok2", folder, &env), None, "a folder that only starts the same isn't it");
    }

    #[derive(Default)]
    struct Registry {
        path: Option<String>,
        writes: u32,
    }

    impl Runner for Registry {
        fn run(&mut self, _call: &crate::autostart::Call) -> std::io::Result<crate::autostart::Ran> {
            Err(std::io::Error::other("nothing runs here"))
        }

        fn user_path(&mut self) -> Result<Option<String>, String> {
            Ok(self.path.clone())
        }

        fn set_user_path(&mut self, value: &str) -> Result<(), String> {
            self.path = Some(value.to_string());
            self.writes += 1;
            Ok(())
        }
    }

    #[test]
    fn installing_on_windows_adds_it_once_and_uninstalling_takes_it_off() {
        let program = Path::new(r"C:\Users\José\AppData\Local\Programs\Huragok\huragok.exe");
        let mut registry = Registry { path: Some(r"C:\Tools".into()), writes: 0 };
        let said = add(System::Windows, program, &mut registry, &env);
        assert!(said[0].starts_with(r"Put C:\Users\José\AppData\Local\Programs\Huragok on your PATH (your own, not the computer's)"), "{said:?}");
        assert_eq!(registry.path.as_deref(), Some(r"C:\Tools;C:\Users\José\AppData\Local\Programs\Huragok"));
        let again = add(System::Windows, program, &mut registry, &env);
        assert!(again[0].ends_with("is on your PATH: `huragok` works in any terminal") && registry.writes == 1, "never twice: {again:?}");
        let gone = remove(System::Windows, program, &mut registry, &env);
        assert_eq!(gone, [r"Took C:\Users\José\AppData\Local\Programs\Huragok off your PATH"]);
        assert_eq!(registry.path.as_deref(), Some(r"C:\Tools"));
        assert!(remove(System::Windows, program, &mut registry, &env).is_empty(), "not there: nothing said");
        // Where the user's Path can't be reached, it's said, and the install goes on
        struct Nowhere;
        impl Runner for Nowhere {
            fn run(&mut self, _call: &crate::autostart::Call) -> std::io::Result<crate::autostart::Ran> {
                Err(std::io::Error::other("nothing runs here"))
            }
        }
        assert!(add(System::Windows, program, &mut Nowhere, &env)[0].starts_with("Not put on your PATH (only Windows keeps a Path of the user's own)"));
    }

    /// The audit of 7 December 2026, F14: every link at `~/.local/bin/huragok` was taken for Huragok's and replaced,
    /// wherever it pointed. Only a Huragok program's is: one in a Huragok app (wherever the app is, there or not), or
    /// the default install's place.
    #[test]
    fn a_link_is_huragoks_only_when_it_names_a_huragok_program() {
        let installed = Path::new("/Users/u/Applications/Huragok.app/Contents/MacOS/huragok");
        for theirs in [installed, Path::new("/Applications/Huragok.app/Contents/MacOS/huragok"), Path::new("/Users/u/Downloads/Huragok.app/Contents/MacOS/huragok")] {
            assert!(huragoks(theirs, installed), "{}", theirs.display());
        }
        let linux = Path::new("/home/u/.local/bin/huragok");
        assert!(huragoks(linux, linux));
        for mine in [Path::new("/usr/local/bin/huragok"), Path::new("/home/u/src/huragok/target/release/huragok"), Path::new("/opt/Other.app/Contents/MacOS/huragok"), Path::new("/home/u/bin/huragok.sh")] {
            assert!(!huragoks(mine, installed), "{}", mine.display());
        }
    }

    #[cfg(unix)]
    #[test]
    fn on_macos_and_linux_a_link_in_local_bin_and_whether_the_path_has_it_said_plainly() {
        let root = std::env::temp_dir().join(format!("huragok-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let program = root.join("Applications").join("Huragok.app").join("Contents").join("MacOS").join("huragok");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"the program").unwrap();
        let bin = home.join(".local").join("bin");
        let (home_text, on_path) = (home.display().to_string(), format!("/usr/bin:{}", bin.display()));
        let without_bin = |name: &str| match name {
            "HOME" => Some(home_text.clone()),
            "PATH" => Some("/usr/bin:/bin".to_string()),
            _ => None,
        };
        let with_bin = |name: &str| match name {
            "HOME" => Some(home_text.clone()),
            "PATH" => Some(on_path.clone()),
            _ => None,
        };
        let said = add(System::MacOs, &program, &mut Registry::default(), &without_bin);
        assert_eq!(std::fs::read_link(bin.join("huragok")).unwrap(), program);
        assert!(said[0].starts_with("Linked") && said[1].contains("isn't on your PATH yet") && said[1].contains("~/.zprofile"), "{said:?}");
        let again = add(System::MacOs, &program, &mut Registry::default(), &with_bin);
        assert_eq!(again.len(), 1, "linked already: {again:?}");
        assert!(again[0].ends_with("is on your PATH: `huragok` works in any terminal"));
        // Linux's own install is in ~/.local/bin: nothing to link, only whether the PATH has it
        let linux = add(System::Linux, &bin.join("huragok"), &mut Registry::default(), &with_bin);
        assert_eq!(linux.len(), 1, "{linux:?}");
        // Uninstalling takes Huragok's link away, and never a file of the user's own
        assert_eq!(remove(System::MacOs, &program, &mut Registry::default(), &with_bin).len(), 1);
        assert!(bin.join("huragok").symlink_metadata().is_err());
        std::fs::write(bin.join("huragok"), b"mine").unwrap();
        assert!(add(System::MacOs, &program, &mut Registry::default(), &with_bin)[0].contains("a file of your own, left alone"));
        assert!(remove(System::MacOs, &program, &mut Registry::default(), &with_bin).is_empty());
        assert_eq!(std::fs::read(bin.join("huragok")).unwrap(), b"mine");
        // A link of the user's own to something else is left too, and said (F14); one to another Huragok app is
        // pointed here now
        std::fs::remove_file(bin.join("huragok")).unwrap();
        let theirs = root.join("tools").join("huragok-wrapper");
        std::os::unix::fs::symlink(&theirs, bin.join("huragok")).unwrap();
        let said = add(System::MacOs, &program, &mut Registry::default(), &with_bin);
        assert!(said[0].contains("is a link of your own") && said[0].contains("left alone"), "{said:?}");
        assert_eq!(std::fs::read_link(bin.join("huragok")).unwrap(), theirs);
        std::fs::remove_file(bin.join("huragok")).unwrap();
        let older = root.join("Old").join("Huragok.app").join("Contents").join("MacOS").join("huragok");
        std::os::unix::fs::symlink(&older, bin.join("huragok")).unwrap();
        let said = add(System::MacOs, &program, &mut Registry::default(), &with_bin);
        assert!(said[0].starts_with("Linked"), "{said:?}");
        assert_eq!(std::fs::read_link(bin.join("huragok")).unwrap(), program);
        let _ = std::fs::remove_dir_all(&root);
    }
}
