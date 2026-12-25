//! The program in its folder by a swap that works while it runs (09, E6), and put back when a new one doesn't start
//! (D25). `install::program::put` is this.
//!
//! **The swap:** the new program goes in beside the old one (`huragok.exe.new`, on the disk before anything is
//! renamed), the old one is renamed aside (`huragok.exe.old`, the one previous version kept), and the new one renamed
//! into its place. Windows lets a running program be renamed but never written over or deleted, so a Huragok running
//! from the folder never stops it, and the old version runs on until it's started again. On Linux and macOS the old one
//! is kept by a second link instead and the new one renamed over it in one step, so the program's path never names
//! nothing, even for a moment. A rename that fails puts back what was moved.
//!
//! **Putting back:** the new program renamed aside and the kept one renamed back into its place; then the new one is
//! removed. On the Mac the app's `Info.plist` goes back with it (`Info.plist.old`).

use std::io;
use std::path::{Path, PathBuf};

/// What putting the program in its folder did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Put {
    /// It was already running from there.
    Here,
    /// The same program was already there.
    Same,
    /// Copied in (`true`: over an older one, kept as `.old`).
    Copied(bool),
}

/// A file beside the program: `<program><ending>`.
pub fn beside(program: &Path, ending: &str) -> PathBuf {
    let mut name = program.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    program.with_file_name(name)
}

/// The program's own file: a link followed to the program it names (D27's `~/.local/bin/huragok` on the Mac, Linux's
/// when installed elsewhere), so the swap renames the program and never the link. Through the link, the link itself
/// was renamed `.old`, the app's program it named made 0644, and the new version left as a plain file beside it, the
/// app still the old version and unable to start (the pre-release audit's should-fix 5, 4 December 2026).
pub fn real(program: &Path) -> PathBuf {
    match program.symlink_metadata() {
        Ok(meta) if meta.file_type().is_symlink() => match std::fs::canonicalize(program) {
            Ok(found) => {
                // Windows' canonical form starts `\\?\`, which the programs it's passed to may not take
                let text = found.to_string_lossy();
                match text.strip_prefix(r"\\?\") {
                    Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
                    _ => found,
                }
            }
            Err(_) => program.to_path_buf(),
        },
        _ => program.to_path_buf(),
    }
}

/// The previous version kept beside the program.
pub fn old(program: &Path) -> PathBuf {
    beside(program, ".old")
}

/// Puts `from` at `program`, by the swap.
pub fn put(from: &Path, program: &Path) -> io::Result<Put> {
    let program = &real(program);
    let folder = program.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(from), std::fs::canonicalize(program))
        && a == b
    {
        return Ok(Put::Here);
    }
    if program.is_file() && std::fs::read(from)? == std::fs::read(program)? {
        return Ok(Put::Same);
    }
    let new = beside(program, ".new");
    std::fs::copy(from, &new)?;
    on_disk(&new)?;
    swap_in(&new, program)
}

/// Puts `bytes` (a new version, downloaded and checked) at `program`, by the swap.
pub fn put_bytes(bytes: &[u8], program: &Path) -> io::Result<Put> {
    let program = &real(program);
    let folder = program.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    if program.is_file() && std::fs::read(program)? == bytes {
        return Ok(Put::Same);
    }
    let new = beside(program, ".new");
    std::fs::write(&new, bytes)?;
    on_disk(&new)?;
    swap_in(&new, program)
}

/// The new program's bytes on the disk before it's renamed into place: unflushed, a power cut in the seconds after an
/// update could leave a short or empty program under the program's name (the audit of 7 December 2026, F13).
fn on_disk(new: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(new)?.sync_all()
}

/// The `.new` beside `program` into its place, the old one kept as `.old`. On Linux and macOS the old one is kept by a
/// second link and the new one renamed over the program in one step, so the program's path always names a whole
/// program; Windows never renames over a running program, so there it's renamed aside first, then the new one in.
fn swap_in(new: &Path, program: &Path) -> io::Result<Put> {
    make_runnable(new, true)?;
    let replaced = program.exists();
    if replaced {
        let old = old(program);
        let _ = std::fs::remove_file(&old); // a previous one still running stays; the rename below then fails and says so
        #[cfg(unix)]
        {
            if std::fs::hard_link(program, &old).is_ok() {
                if let Err(error) = std::fs::rename(new, program) {
                    let _ = std::fs::remove_file(&old);
                    let _ = std::fs::remove_file(new);
                    return Err(error);
                }
                let _ = make_runnable(&old, false); // its own file now, the program's name the new one's
                return Ok(Put::Copied(true));
            }
            // A file system with no second links: aside, then in, as on Windows
        }
        if let Err(error) = std::fs::rename(program, &old) {
            let _ = std::fs::remove_file(new);
            return Err(error);
        }
        let _ = make_runnable(&old, false); // the previous version is kept, not a command on the PATH
    }
    if let Err(error) = std::fs::rename(new, program) {
        if replaced {
            let _ = std::fs::rename(old(program), program);
            let _ = make_runnable(program, true);
        }
        let _ = std::fs::remove_file(new);
        return Err(error);
    }
    Ok(Put::Copied(replaced))
}

/// The execute bits on Unix (a copied file keeps them, a download may not have them); nothing on Windows.
pub fn make_runnable(path: &Path, runnable: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(if runnable { 0o755 } else { 0o644 }))?;
    }
    let _ = (path, runnable);
    Ok(())
}

/// The Mac's app's `Info.plist` beside a program in an app (`…/Contents/MacOS/huragok`), if it's in one.
pub fn info_plist_of(program: &Path) -> Option<PathBuf> {
    let macos = program.parent()?;
    let contents = macos.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|own| own == name);
    let app = contents.parent()?;
    (named(macos, "MacOS") && named(contents, "Contents") && app.extension().is_some_and(|e| e == "app"))
        .then(|| contents.join("Info.plist"))
}

/// The app's `Info.plist` replaced by a new version's (the old one kept as `Info.plist.old`, to go back with it). An
/// `Info.plist.old` an earlier update left is the version before last's: it goes first, so a write that fails leaves
/// none, and putting the program back then leaves the plist in place as it is. Kept, a put-back restored that older
/// plist over the one that goes with the program put back (found while fixing the audit of 7 December 2026, F11).
pub fn put_info_plist(program: &Path, plist: &[u8]) -> io::Result<()> {
    let Some(path) = info_plist_of(&real(program)) else { return Ok(()) };
    match std::fs::remove_file(old(&path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let new = beside(&path, ".new");
    std::fs::write(&new, plist)?;
    if path.exists() {
        std::fs::rename(&path, old(&path))?;
    }
    std::fs::rename(&new, &path)
}

/// The kept version back in place of the new one, which is removed; on the Mac its `Info.plist` too. What's said
/// when it can't be: nothing was changed, or (a rename failing half way, never seen yet) where each file is.
pub fn put_back(program: &Path) -> Result<(), String> {
    let program = &real(program);
    let kept = old(program);
    if !kept.is_file() {
        return Err(format!("there's no previous version beside {} to put back", program.display()));
    }
    let failed = beside(program, ".failed");
    let _ = std::fs::remove_file(&failed);
    if program.exists()
        && let Err(error) = std::fs::rename(program, &failed)
    {
        return Err(format!("couldn't move the new version aside ({error}); nothing was changed"));
    }
    if let Err(error) = std::fs::rename(&kept, program) {
        let back = std::fs::rename(&failed, program);
        return Err(match back {
            Ok(()) => format!("couldn't put {} back ({error}); nothing was changed", kept.display()),
            Err(again) => format!(
                "couldn't put {} back ({error}), nor the new version back in place ({again}): the new version is {}, the \
                 previous one {}",
                kept.display(),
                failed.display(),
                kept.display()
            ),
        });
    }
    let _ = make_runnable(program, true);
    let _ = std::fs::remove_file(&failed);
    if let Some(plist) = info_plist_of(program)
        && old(&plist).is_file()
    {
        let _ = std::fs::rename(old(&plist), &plist);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join("huragok-updates-tests").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_new_version_goes_in_by_the_swap_and_goes_back_when_it_doesnt_start() {
        let root = root("swap");
        let program = root.join("Programs").join("Huragok").join("huragok.exe");
        assert_eq!(put_bytes(b"version 1", &program).unwrap(), Put::Copied(false));
        assert_eq!(put_bytes(b"version 1", &program).unwrap(), Put::Same);
        assert_eq!(put_bytes(b"version 2", &program).unwrap(), Put::Copied(true));
        assert_eq!(std::fs::read(&program).unwrap(), b"version 2");
        assert_eq!(std::fs::read(old(&program)).unwrap(), b"version 1", "one previous version kept");
        assert!(!beside(&program, ".new").exists());
        put_back(&program).unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"version 1", "the previous version is back");
        assert!(!old(&program).exists() && !beside(&program, ".failed").exists(), "the one that didn't start is gone");
        assert!(put_back(&program).unwrap_err().contains("there's no previous version"));
        assert_eq!(std::fs::read(&program).unwrap(), b"version 1", "nothing changed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_macs_info_plist_goes_in_and_back_with_its_program() {
        let root = root("plist");
        let app = root.join("Huragok.app");
        let program = app.join("Contents").join("MacOS").join("huragok");
        assert_eq!(info_plist_of(&program), Some(app.join("Contents").join("Info.plist")));
        assert_eq!(info_plist_of(&root.join("huragok")), None, "a program not in an app has none");
        put_bytes(b"version 1", &program).unwrap();
        std::fs::write(app.join("Contents").join("Info.plist"), b"<plist>1</plist>").unwrap();
        put_bytes(b"version 2", &program).unwrap();
        put_info_plist(&program, b"<plist>2</plist>").unwrap();
        assert_eq!(std::fs::read(app.join("Contents").join("Info.plist")).unwrap(), b"<plist>2</plist>");
        put_back(&program).unwrap();
        assert_eq!(std::fs::read(app.join("Contents").join("Info.plist")).unwrap(), b"<plist>1</plist>");
        // An update whose plist can't be written (here its .new can't be made) after one that kept an Info.plist.old:
        // putting it back leaves the plist that goes with the program put back, never the version before last's
        let plist = app.join("Contents").join("Info.plist");
        put_bytes(b"version 2", &program).unwrap();
        put_info_plist(&program, b"<plist>2</plist>").unwrap();
        assert_eq!(std::fs::read(old(&plist)).unwrap(), b"<plist>1</plist>", "kept by the update before");
        put_bytes(b"version 3", &program).unwrap();
        std::fs::create_dir_all(beside(&plist, ".new")).unwrap();
        assert!(put_info_plist(&program, b"<plist>3</plist>").is_err());
        assert!(!old(&plist).exists(), "the version before last's goes first");
        put_back(&program).unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"version 2");
        assert_eq!(std::fs::read(&plist).unwrap(), b"<plist>2</plist>", "the plist of the program put back");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn the_program_in_place_runs_and_the_kept_one_isnt_a_command() {
        use std::os::unix::fs::PermissionsExt;
        let root = root("bits");
        let program = root.join("huragok");
        put_bytes(b"version 1", &program).unwrap();
        put_bytes(b"version 2", &program).unwrap();
        assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::metadata(old(&program)).unwrap().permissions().mode() & 0o777, 0o644);
        put_back(&program).unwrap();
        assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755, "put back, it runs again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The audit of 7 December 2026, F13: the swap renamed the program aside, then the new one in, so between the two
    /// renames there was no program at its path at all (a power cut there, and the entry starts nothing at the next
    /// boot). On Linux and macOS the program is kept as `.old` by a second link and the new one renamed over it in one
    /// step: its path always names a whole program. Looked at all the while a new version goes in, again and again.
    #[cfg(unix)]
    #[test]
    fn the_programs_path_never_goes_missing_while_a_new_version_goes_in() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let root = root("never-missing");
        let program = root.join("huragok");
        put_bytes(b"version 0", &program).unwrap();
        let (done, missing) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let watcher = {
            let (done, missing, program) = (done.clone(), missing.clone(), program.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    if std::fs::symlink_metadata(&program).is_err() {
                        missing.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
        };
        for n in 1..=50 {
            assert_eq!(put_bytes(format!("version {n}").as_bytes(), &program).unwrap(), Put::Copied(true));
        }
        done.store(true, Ordering::Relaxed);
        watcher.join().unwrap();
        assert_eq!(missing.load(Ordering::Relaxed), 0, "times the program's path named nothing");
        assert_eq!(std::fs::read(&program).unwrap(), b"version 50");
        assert_eq!(std::fs::read(old(&program)).unwrap(), b"version 49", "the one before kept");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The pre-release audit's should-fix 5: given D27's `~/.local/bin` link to the program inside the Mac's app (as
    /// a service started through it gives its program), the swap renamed the link `.old`, made the app's program 0644
    /// and left the new version as a plain file beside the link.
    #[cfg(unix)]
    #[test]
    fn through_a_link_the_program_it_names_is_swapped_and_the_link_stays_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let root = root("link");
        let app = root.join("Applications").join("Huragok.app");
        let program = app.join("Contents").join("MacOS").join("huragok");
        put_bytes(b"version 1", &program).unwrap();
        std::fs::write(app.join("Contents").join("Info.plist"), b"<plist>1</plist>").unwrap();
        let link = root.join("home").join(".local").join("bin").join("huragok");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&program, &link).unwrap();
        assert_eq!(real(&link), std::fs::canonicalize(&program).unwrap());
        assert_eq!(real(&program), program, "a program that isn't a link is itself");
        assert_eq!(put_bytes(b"version 2", &link).unwrap(), Put::Copied(true));
        put_info_plist(&link, b"<plist>2</plist>").unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink(), "the link is still a link");
        assert_eq!(std::fs::read_link(&link).unwrap(), program, "naming the same program");
        assert_eq!((std::fs::read(&program).unwrap(), mode(&program)), (b"version 2".to_vec(), 0o755), "the app's program is the new version, and runs");
        assert_eq!(std::fs::read(old(&program)).unwrap(), b"version 1", "the previous version kept beside the app's program");
        assert_eq!(std::fs::read(app.join("Contents").join("Info.plist")).unwrap(), b"<plist>2</plist>", "the app's Info.plist with it");
        assert!(!old(&link).exists() && !beside(&link, ".new").exists(), "nothing beside the link");
        put_back(&link).unwrap();
        assert_eq!((std::fs::read(&program).unwrap(), mode(&program)), (b"version 1".to_vec(), 0o755), "put back through the link too");
        assert_eq!(std::fs::read(app.join("Contents").join("Info.plist")).unwrap(), b"<plist>1</plist>");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        let _ = std::fs::remove_dir_all(&root);
    }
}
