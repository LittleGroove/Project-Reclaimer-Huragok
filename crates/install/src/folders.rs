//! Moving the data folder and the servers folder (D11, 04), and taking the data away on uninstall without ever touching
//! the servers folder.
//!
//! - **The data folder** moves with Huragok stopped. What it holds moves entry by entry (a rename on one drive, a copy
//!   then a removal across drives), and the folder it started in keeps the pointer ([`service::places::POINTER`]),
//!   so the program always finds its database. Moving it back takes the pointer away. **Never a running server's
//!   console log out from under it** ([`move_data_folder`]): servers keep running with Huragok stopped (A1), writing
//!   into `consoles/`; that folder moves only whole, by a rename its open files go with, or nothing moves.
//! - **The servers folder** moves with Huragok and every server stopped (a running server's files can't move), or
//!   Huragok points at a folder that already holds servers, as it is, nothing copied (how the live install's
//!   `SERVERS` would be taken over where it is, 09). It's a setting in the database (`servers_folder`).
//! - **Never through a link:** a link or junction inside (a server's game files linked to MCC's own folder, say) is
//!   moved as the link it is by a rename, and stops a copy across drives before anything is copied: a copy would copy
//!   what it points at, and the removal after it would reach into it (the Python version's rule: never write into
//!   MCC's folder or a link to it).
//! - **Nothing half done:** a copy is checked whole before anything is removed; a move that fails part way puts back
//!   what it had moved, leaving the old folder as it was and the setting (or the pointer) unchanged, so the next start
//!   reads the database where it was.

use std::io;
use std::path::{Path, PathBuf};

use service::DataFolder;
use service::places::{self, CONSOLES, POINTER};

/// Whether `inner` is `outer` or inside it.
pub fn within(inner: &Path, outer: &Path) -> bool {
    let (inner, outer) = (places::plain(inner), places::plain(outer));
    let mut at = Some(inner.as_path());
    while let Some(path) = at {
        if places::same_place(path, &outer) {
            return true;
        }
        at = path.parent();
    }
    false
}

/// Whether a folder has nothing in it (or isn't there).
pub fn empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).map_or(true, |mut entries| entries.next().is_none())
}

/// Whether a folder holds a server: a folder in it with a `dedicated.toml`.
pub fn holds_servers(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else { return false };
    entries.flatten().any(|entry| entry.path().join("dedicated.toml").is_file())
}

/// What a copy would take: its files, its bytes, and the first link found (a copy stops at one).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Survey {
    /// Files.
    pub files: u64,
    /// Bytes.
    pub bytes: u64,
    /// A link or junction inside.
    pub link: Option<PathBuf>,
}

/// Looks through `folder` without following a link.
pub fn survey(folder: &Path) -> io::Result<Survey> {
    let mut found = Survey::default();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(at) = waiting.pop() {
        for entry in std::fs::read_dir(&at)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                found.link.get_or_insert(entry.path());
            } else if kind.is_dir() {
                waiting.push(entry.path());
            } else {
                found.files += 1;
                found.bytes += entry.metadata()?.len();
            }
        }
    }
    Ok(found)
}

/// Copies `from`'s tree to `to` (made), checking each file's size; never through a link.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            return Err(io::Error::other(format!("{} is a link: it's never copied through", entry.path().display())));
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            let copied = std::fs::copy(entry.path(), &target)?;
            if copied != entry.metadata()?.len() {
                return Err(io::Error::other(format!("{} wasn't copied whole", entry.path().display())));
            }
        }
    }
    Ok(())
}

/// Removes a folder's entry: a link as the link (never what it points at), a folder with all it holds, a file.
fn remove_entry(path: &Path) -> io::Result<()> {
    let kind = std::fs::symlink_metadata(path)?.file_type();
    if kind.is_symlink() {
        // A link to a folder is removed as a folder on Windows (a junction, a directory link), as a file elsewhere
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    } else if kind.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Moves what `from` holds into `to` (made if need be), entry by entry, leaving out `skip`'s names: renamed where
/// one drive holds both, otherwise copied whole (refused before anything is copied if there's a link inside), then
/// removed from `from`. What it did, in words.
///
/// **Nothing half done:** an `Err` leaves `from` as it was. What was renamed into `to` is renamed back and what was
/// copied is removed (a rename back that fails is named, with where it is), so the database is never left in a folder
/// nothing points at. Once `to` holds everything whole, an original that couldn't be removed from `from` is said in the
/// `Ok`'s words, not an `Err`: the move is done, and only that leftover is the host's to remove.
pub fn move_contents(from: &Path, to: &Path, skip: &[&str]) -> Result<String, String> {
    let made = !to.exists();
    std::fs::create_dir_all(to).map_err(|error| format!("couldn't make {}: {error}", to.display()))?;
    let entries: Vec<PathBuf> = match std::fs::read_dir(from) {
        Ok(entries) => entries.flatten().filter(|entry| !skip.iter().any(|name| entry.file_name() == *name)).map(|entry| entry.path()).collect(),
        Err(error) => {
            if made {
                let _ = std::fs::remove_dir(to);
            }
            return Err(format!("couldn't read {}: {error}", from.display()));
        }
    };
    let mut renamed = Vec::new();
    let mut copied = Vec::new();
    for path in &entries {
        let target = to.join(path.file_name().unwrap_or_default());
        if std::fs::rename(path, &target).is_ok() {
            renamed.push((path.clone(), target));
            continue;
        }
        copied.push((path.clone(), target));
    }
    if copied.is_empty() {
        return Ok(format!("moved {} into {}", plural(entries.len(), "thing"), to.display()));
    }
    // A failure from here: what was renamed goes back where it was, and `to` goes if this made it
    let undo = |why: String| -> String {
        let stuck: Vec<String> = renamed
            .iter()
            .rev()
            .filter_map(|(path, target)| std::fs::rename(target, path).err().map(|error| format!("{} ({error})", target.display())))
            .collect();
        if stuck.is_empty() {
            if made && empty(to) {
                let _ = std::fs::remove_dir(to);
            }
            format!("{why}; nothing was moved")
        } else {
            format!("{why}; and couldn't move back what was moved already, which is still in {}: {}", to.display(), stuck.join(", "))
        }
    };
    // Across drives: everything left is copied first, checked, and only then removed
    let mut total = Survey::default();
    for (path, _) in &copied {
        let meta = std::fs::symlink_metadata(path).map_err(|error| undo(format!("couldn't read {}: {error}", path.display())))?;
        if meta.file_type().is_symlink() {
            total.link.get_or_insert(path.clone());
        } else if meta.is_dir() {
            let found = survey(path).map_err(|error| undo(format!("couldn't read {}: {error}", path.display())))?;
            total.files += found.files;
            total.bytes += found.bytes;
            if let Some(link) = found.link {
                total.link.get_or_insert(link);
            }
        } else {
            total.files += 1;
            total.bytes += meta.len();
        }
    }
    if let Some(link) = total.link {
        return Err(undo(format!(
            "{} is a link: across drives it can't be moved without copying what it points at; move it yourself, then point Huragok at the folder",
            link.display()
        )));
    }
    // Only what the copy makes is removed again: never something that was in `to` already
    let fresh: Vec<&PathBuf> = copied.iter().map(|(_, target)| target).filter(|target| std::fs::symlink_metadata(target).is_err()).collect();
    for (path, target) in &copied {
        let done = if path.is_dir() {
            copy_tree(path, target)
        } else {
            std::fs::copy(path, target).map(|_| ())
        };
        if let Err(error) = done {
            for target in &fresh {
                let _ = remove_entry(target);
            }
            return Err(undo(format!("couldn't copy {} to {}: {error}", path.display(), to.display())));
        }
    }
    // Everything is in `to`, whole: what can't be removed from `from` is said, and the move stands
    let left: Vec<String> =
        copied.iter().filter_map(|(path, _)| remove_entry(path).err().map(|error| format!("{} ({error})", path.display()))).collect();
    let mut said = format!(
        "copied {} ({}) into {}, then removed them from {}",
        plural(total.files as usize, "file"),
        size(total.bytes),
        to.display(),
        from.display()
    );
    if !left.is_empty() {
        said.push_str(&format!("; couldn't remove {} (copied whole, so it's only left over: remove it yourself)", left.join(", ")));
    }
    Ok(said)
}

fn plural(count: usize, what: &str) -> String {
    if count == 1 { format!("1 {what}") } else { format!("{count} {what}s") }
}

/// Bytes as people read them.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// The servers Huragok started that run now and write into their console log in `data`'s `consoles/`, each as
/// "Alpha (process 4242)": their `server_process` rows, read from the database without changing it, whose process (the
/// same one, X3) still runs and whose log is there.
fn writing_consoles(data: &DataFolder) -> Result<Vec<String>, String> {
    let rows = service::store::recorded_processes(data).map_err(|error| {
        format!(
            "couldn't read which servers Huragok started from {} ({error}), and a running server's console log in {} can't move under it",
            data.database().display(),
            data.root().join(CONSOLES).display()
        )
    })?;
    Ok(rows
        .into_iter()
        .filter(|(id, _, process)| data.console_log(*id).is_file() && process::is_running(*process))
        .map(|(_, name, process)| format!("{name} (process {})", process.pid))
        .collect())
}

/// Moves what the data folder `from` holds into `to` (its pointer left out), as [`move_contents`] does, but never a
/// running server's console log out from under it. A server Huragok started writes into `consoles/server-<id>.log`
/// while it runs, Huragok stopped or not (A1), and the next Huragok reads it where the data folder is
/// ([`DataFolder::console_log`]). With one running, `consoles/` moves first, as a whole folder by a rename, which its
/// open files go with (one drive, Linux and macOS); if it can't (Windows never renames a folder with a file in use,
/// and across drives it would be copied), nothing moves and the servers are named. A copy would leave them writing into
/// files deleted under them, and Huragok reading copies that never grow: no held mod update's failure, no crash's
/// reason, until each restarts. A failure after that puts `consoles/` back too: nothing is half done.
pub fn move_data_folder(from: &Path, to: &Path) -> Result<String, String> {
    let consoles = from.join(CONSOLES);
    let writing = if empty(&consoles) { Vec::new() } else { writing_consoles(&DataFolder::new(from))? };
    if writing.is_empty() {
        return move_contents(from, to, &[POINTER]);
    }
    let made = !to.exists();
    std::fs::create_dir_all(to).map_err(|error| format!("couldn't make {}: {error}", to.display()))?;
    if let Err(error) = std::fs::rename(&consoles, to.join(CONSOLES)) {
        if made {
            let _ = std::fs::remove_dir(to);
        }
        let (who, them) = match writing.as_slice() {
            [one] => (format!("{one} runs"), "it"),
            more => (format!("{} run", more.join(", ")), "them"),
        };
        return Err(format!(
            "{who}, writing {} console log into {}, and that folder can't be moved whole ({error}): copied, {them} would go on \
             writing into files Huragok no longer reads. Nothing was moved. Stop {them} first (with Huragok running: \
             `huragok server stop all`, or each by name), then `huragok stop`; move the data, then start {them} again \
             (`huragok server start all`)",
            if writing.len() == 1 { "its" } else { "their" },
            consoles.display()
        ));
    }
    move_contents(from, to, &[POINTER]).map_err(|why| match std::fs::rename(to.join(CONSOLES), &consoles) {
        Ok(()) => {
            if made && empty(to) {
                let _ = std::fs::remove_dir(to);
            }
            why
        }
        Err(error) => format!("{why}; and couldn't move {} back ({error}): it's in {}", consoles.display(), to.display()),
    })
}

/// Moves the data folder that `start` means to `to`, Huragok stopped. `start` keeps the pointer (or loses it, when
/// `to` is `start` itself). What was done, in words.
pub fn move_data(start: &Path, to: &Path) -> Result<Vec<String>, String> {
    let from = places::plain(&places::resolve(start));
    let to = places::plain(to);
    let start = places::plain(start);
    if service::lock::held(&DataFolder::new(&from)) {
        return Err("Huragok is running for this data folder: stop it first (`huragok stop`; the servers keep running)".into());
    }
    if places::same_place(&from, &to) {
        return Ok(vec![format!("The data is already in {}", to.display())]);
    }
    if within(&to, &from) || (within(&from, &to) && !places::same_place(&to, &start)) {
        return Err(format!("{} and {} are inside one another: pick a folder of its own", from.display(), to.display()));
    }
    if !places::same_place(&to, &start) && !empty(&to) {
        return Err(format!("{} isn't empty: pick an empty folder, or one that isn't there yet", to.display()));
    }
    let mut said = Vec::new();
    if from.is_dir() {
        said.push(move_data_folder(&from, &to)?);
    } else {
        std::fs::create_dir_all(&to).map_err(|error| format!("couldn't make {}: {error}", to.display()))?;
    }
    // Only this user's to read from now, as opening the database makes it (0700 on Linux and macOS, an access list of
    // this user's and SYSTEM's alone on Windows, which what's moved in inherits): a folder the move made was left at
    // the umask's mode until the next start, the copies kept before a migration in it readable by other accounts (the
    // audit of 7 December 2026, F8), and on Windows one on another drive kept that drive's list, every account let in
    // (H3). On Linux and macOS the files keep their own modes as they move
    if let Err(error) = places::private_folder(&to) {
        said.push(format!("Couldn't make {} only yours to read ({error}): Huragok tries again as it opens it", to.display()));
    }
    if places::same_place(&to, &start) {
        let _ = std::fs::remove_file(start.join(POINTER));
        said.push(format!("The data is back in {}: no pointer left", start.display()));
    } else {
        std::fs::create_dir_all(&start).map_err(|error| format!("couldn't make {}: {error}", start.display()))?;
        let text = format!("# Huragok's data moved here (huragok move-data). This is the only file here.\n{}\n", to.display());
        std::fs::write(start.join(POINTER), text).map_err(|error| format!("couldn't write the pointer in {}: {error}", start.display()))?;
        said.push(format!("{} points there ({POINTER})", start.display()));
    }
    if !places::same_place(&from, &start) && empty(&from) {
        let _ = std::fs::remove_dir(&from);
    }
    Ok(said)
}

/// What moving the servers folder needs to know.
#[derive(Clone, Debug)]
pub struct ServersMove {
    /// The servers folder now.
    pub from: PathBuf,
    /// Where it goes.
    pub to: PathBuf,
    /// Point at `to` as it is, moving nothing (it already holds servers).
    pub as_is: bool,
}

/// Moves (or points) the servers folder; the caller has checked Huragok and every server are stopped when anything
/// moves, and sets the setting on success. What was done, in words.
pub fn move_servers(plan: &ServersMove) -> Result<Vec<String>, String> {
    let (from, to) = (places::plain(&plan.from), places::plain(&plan.to));
    if places::same_place(&from, &to) {
        return Ok(vec![format!("The servers folder is already {}", to.display())]);
    }
    if plan.as_is {
        if !to.is_dir() {
            return Err(format!("{} isn't a folder: --as-is points at one that's already there", to.display()));
        }
        let mut said = vec![format!("Huragok now looks for its servers in {}, as it is (nothing moved)", to.display())];
        if !holds_servers(&to) {
            said.push("(no server folder in it yet: each server is a folder with its dedicated.toml)".to_string());
        }
        return Ok(said);
    }
    if within(&to, &from) || within(&from, &to) {
        return Err(format!("{} and {} are inside one another: pick a folder of its own", from.display(), to.display()));
    }
    if !empty(&to) {
        let hint = if holds_servers(&to) { " (it holds servers: --as-is points Huragok at them, moving nothing)" } else { "" };
        return Err(format!("{} isn't empty{hint}", to.display()));
    }
    if empty(&from) {
        std::fs::create_dir_all(&to).map_err(|error| format!("couldn't make {}: {error}", to.display()))?;
        return Ok(vec![format!("Huragok now looks for its servers in {} (nothing to move)", to.display())]);
    }
    let said = move_contents(&from, &to, &[])?;
    if empty(&from) {
        let _ = std::fs::remove_dir(&from);
    }
    Ok(vec![format!("Moved the servers: {said}")])
}

/// Removes the data folder `data` (and `start`'s pointer, and `start` once empty), leaving `keep` (the servers
/// folder) and everything on the way to it untouched: it's never deleted, wherever it is.
pub fn remove_data(start: &Path, data: &Path, keep: &Path) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    let kept = remove_except(data, keep).map_err(|error| format!("couldn't remove {}: {error}", data.display()))?;
    said.push(if kept {
        format!("Removed the data in {} (the servers folder inside it was left as it is)", data.display())
    } else {
        format!("Removed the data folder {}", data.display())
    });
    if !places::same_place(&places::plain(start), &places::plain(data)) {
        let _ = std::fs::remove_file(start.join(POINTER));
        if empty(start) && !within(keep, start) {
            let _ = std::fs::remove_dir(start);
        }
    }
    Ok(said)
}

/// Removes `folder` and everything in it except `keep` (if it's inside): whether anything was kept.
pub fn remove_except(folder: &Path, keep: &Path) -> io::Result<bool> {
    if !folder.exists() {
        return Ok(false);
    }
    if within(folder, keep) {
        return Ok(true); // the folder is the servers folder, or inside it
    }
    if !within(keep, folder) {
        remove_entry(folder)?;
        return Ok(false);
    }
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if within(keep, &path) {
            if !places::same_place(&places::plain(&path), &places::plain(keep)) && !std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
                remove_except(&path, keep)?;
            }
            continue;
        }
        remove_entry(&path)?;
    }
    Ok(true)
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
    fn the_data_moves_and_the_folder_it_started_in_points_there_then_back() {
        let root = root("move-data");
        let start = root.join("Huragok");
        std::fs::create_dir_all(start.join("consoles")).unwrap();
        std::fs::write(start.join("huragok.db"), b"the database").unwrap();
        std::fs::write(start.join("consoles").join("server-1.log"), b"a line").unwrap();
        let away = root.join("D drive").join("Huragok data");
        let said = move_data(&start, &away).unwrap();
        assert!(said.iter().any(|line| line.contains("points there")), "{said:?}");
        assert_eq!(std::fs::read(away.join("huragok.db")).unwrap(), b"the database");
        assert!(away.join("consoles").join("server-1.log").is_file());
        assert_eq!(places::resolve(&start), places::plain(&away), "the program finds it from where it started");
        let left: Vec<_> = std::fs::read_dir(&start).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, [POINTER], "the pointer is the only file left");
        // Again: the pointer where it started is rewritten, never a chain
        let further = root.join("E drive");
        move_data(&start, &further).unwrap();
        assert_eq!(places::resolve(&start), places::plain(&further));
        assert!(!away.exists(), "the folder it left, emptied, goes");
        // The folder it's in now is only this user's to read, as opening the database makes it (the audit of 7
        // December 2026, F8: it was the umask's until the next start)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&further).unwrap().permissions().mode() & 0o777, 0o700);
        }
        // On Windows an access list of its own, this user's and SYSTEM's alone, nothing inherited (H3)
        #[cfg(windows)]
        {
            let said = String::from_utf8_lossy(&std::process::Command::new("icacls").arg(&further).output().unwrap().stdout).into_owned();
            assert!(!said.contains("(I)") && said.contains("NT AUTHORITY\\SYSTEM:(OI)(CI)(F)"), "{said}");
        }
        // Back home: no pointer
        move_data(&start, &start).unwrap();
        assert!(start.join("huragok.db").is_file() && !start.join(POINTER).exists());
        assert_eq!(places::resolve(&start), start);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_data_never_moves_while_huragok_runs_or_onto_something() {
        let root = root("move-data-refused");
        let start = root.join("Huragok");
        std::fs::create_dir_all(&start).unwrap();
        std::fs::write(start.join("huragok.db"), b"db").unwrap();
        let lock = service::lock::take(&DataFolder::new(&start)).unwrap();
        assert!(move_data(&start, &root.join("away")).unwrap_err().contains("stop it first"));
        drop(lock);
        let full = root.join("full");
        std::fs::create_dir_all(&full).unwrap();
        std::fs::write(full.join("something"), b"x").unwrap();
        assert!(move_data(&start, &full).unwrap_err().contains("isn't empty"));
        assert!(move_data(&start, &start.join("inside")).unwrap_err().contains("inside one another"));
        assert!(start.join("huragok.db").is_file(), "nothing moved");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_move_that_fails_part_way_puts_back_what_it_had_moved() {
        // The database renamed into the new folder, then a copy failing: before, the database stayed there with no
        // pointer to it, and the next start made a fresh, empty one where it had been (the audit of 4 December 2026)
        let root = root("move-fails");
        let from = root.join("Huragok");
        std::fs::create_dir_all(from.join("consoles")).unwrap();
        std::fs::write(from.join("huragok.db"), b"the database").unwrap();
        std::fs::write(from.join("huragok.db-wal"), b"its log").unwrap();
        std::fs::write(from.join("consoles").join("server-1.log"), b"a line").unwrap();
        std::fs::write(from.join("stuck"), b"a file").unwrap();
        // In the way: a folder where `stuck` goes, which neither a rename nor a copy of a file can replace
        let to = root.join("away");
        std::fs::create_dir_all(to.join("stuck").join("inside")).unwrap();
        let why = move_contents(&from, &to, &[POINTER]).unwrap_err();
        assert!(why.contains("couldn't copy") && why.ends_with("nothing was moved"), "{why}");
        assert_eq!(std::fs::read(from.join("huragok.db")).unwrap(), b"the database", "the database is back where the next start reads it");
        assert_eq!(std::fs::read(from.join("huragok.db-wal")).unwrap(), b"its log");
        assert!(from.join("consoles").join("server-1.log").is_file() && from.join("stuck").is_file());
        let left: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["stuck"], "only what was in the way");
        // A folder it made for a move that fails goes again
        let made = root.join("made");
        assert!(move_contents(&root.join("not there"), &made, &[]).is_err() && !made.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A data folder whose database records server 1, Alpha, as started by Huragok: this test's own process (running),
    /// or one an hour older under the same number (not running).
    fn with_a_server(start: &Path, running: bool) {
        std::fs::create_dir_all(start).unwrap();
        let data = DataFolder::new(start);
        let mut store = service::store::Store::open(&data, false).unwrap();
        store.conn().execute("INSERT OR IGNORE INTO servers (id, slug, folder, name, added) VALUES (1, '', '/servers/Alpha', 'Alpha', 0)", []).unwrap();
        let pid = std::process::id();
        let mut process = process::ProcessTable::of(&[pid]).process(pid).unwrap();
        if !running {
            process = process::Process { started: process.started - std::time::Duration::from_secs(3600), birth: None, ..process };
        }
        store.set_process(1, Some(process), 0);
    }

    #[test]
    fn a_running_servers_console_log_never_moves_out_from_under_it() {
        let root = root("move-running");
        let start = root.join("Huragok");
        with_a_server(&start, true);
        let data = DataFolder::new(&start);
        // Its console log as the process backend opens it for a server it starts: held while the server runs
        let (mut held, _) = process::ConsoleLog::new(data.console_log(1)).begin_run("the server started").unwrap();
        let away = root.join("away");
        if cfg!(windows) {
            // Windows renames no folder with a file in use: refused, naming it, and nothing moved (before, `consoles/`
            // was copied and the log deleted under the running server)
            let why = move_data(&start, &away).unwrap_err();
            assert!(why.contains(&format!("Alpha (process {}) runs", std::process::id())) && why.contains("huragok server stop all"), "{why}");
            assert!(start.join("huragok.db").is_file() && data.console_log(1).is_file() && !start.join(POINTER).exists());
            assert!(!away.exists(), "nothing made for it");
        } else {
            // Linux and macOS: the folder renames whole on one drive and its open file goes with it, so the server's
            // next lines are where the next Huragok reads them
            move_data(&start, &away).unwrap();
            use std::io::Write;
            held.write_all(b"a line after the move\n").unwrap();
            let log = std::fs::read_to_string(DataFolder::new(&away).console_log(1)).unwrap();
            assert!(log.contains("a line after the move"), "{log}");
            move_data(&start, &start).unwrap();
        }
        // Where `consoles/` can't move whole (across drives, say: here a folder of that name in the way), nothing moves
        // on any system, and the servers are named
        let blocked = root.join("blocked");
        std::fs::create_dir_all(blocked.join(CONSOLES).join("in the way")).unwrap();
        let why = move_data_folder(&start, &blocked).unwrap_err();
        assert!(why.contains("Alpha (process") && why.contains("Nothing was moved"), "{why}");
        assert!(start.join("huragok.db").is_file() && data.console_log(1).is_file() && !blocked.join("huragok.db").exists());
        // The server stopped (its record names a process that isn't running): it all moves
        drop(held);
        with_a_server(&start, false);
        move_data(&start, &away).unwrap();
        assert!(DataFolder::new(&away).console_log(1).is_file() && away.join("huragok.db").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_servers_move_whole_or_huragok_points_at_servers_as_they_are() {
        let root = root("move-servers");
        let from = root.join("huragok-servers");
        std::fs::create_dir_all(from.join("Alpha").join("data")).unwrap();
        std::fs::write(from.join("Alpha").join("dedicated.toml"), b"[server]\n").unwrap();
        std::fs::write(from.join("Alpha").join("data").join("server.log"), b"log").unwrap();
        let to = root.join("D").join("servers");
        let said = move_servers(&ServersMove { from: from.clone(), to: to.clone(), as_is: false }).unwrap();
        assert!(said[0].starts_with("Moved the servers"), "{said:?}");
        assert!(to.join("Alpha").join("dedicated.toml").is_file() && !from.exists());
        // A folder that holds servers already: refused for a move, taken as it is with --as-is
        std::fs::create_dir_all(&from).unwrap();
        let refused = move_servers(&ServersMove { from: from.clone(), to: to.clone(), as_is: false }).unwrap_err();
        assert!(refused.contains("--as-is"), "{refused}");
        let said = move_servers(&ServersMove { from: from.clone(), to: to.clone(), as_is: true }).unwrap();
        assert!(said[0].contains("as it is"));
        assert!(to.join("Alpha").join("data").join("server.log").is_file(), "nothing copied or touched");
        // Nothing in the old one: the new one is only made
        let empty_to = root.join("E").join("servers");
        let said = move_servers(&ServersMove { from: root.join("never made"), to: empty_to.clone(), as_is: false }).unwrap();
        assert!(said[0].contains("nothing to move") && empty_to.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_never_deletes_the_servers_folder_even_inside_the_data_folder() {
        let root = root("remove-data");
        let data = root.join("Huragok");
        let servers = data.join("deep").join("servers");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        std::fs::write(servers.join("Alpha").join("dedicated.toml"), b"[server]\n").unwrap();
        std::fs::write(data.join("huragok.db"), b"db").unwrap();
        std::fs::write(data.join("deep").join("other"), b"x").unwrap();
        std::fs::create_dir_all(data.join("consoles")).unwrap();
        let said = remove_data(&data, &data, &servers).unwrap();
        assert!(said[0].contains("left as it is"), "{said:?}");
        assert!(servers.join("Alpha").join("dedicated.toml").is_file(), "the servers are untouched");
        assert!(!data.join("huragok.db").exists() && !data.join("consoles").exists() && !data.join("deep").join("other").exists());
        // The data folder elsewhere: all of it goes, the pointer where it started too; the servers beside it stay
        let start = root.join("start");
        let moved = root.join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(moved.join("huragok.db"), b"db").unwrap();
        std::fs::create_dir_all(&start).unwrap();
        std::fs::write(start.join(POINTER), format!("{}\n", moved.display())).unwrap();
        let beside = root.join("huragok-servers");
        std::fs::create_dir_all(&beside).unwrap();
        remove_data(&start, &moved, &beside).unwrap();
        assert!(!moved.exists() && !start.exists() && beside.is_dir());
        // The data folder inside the servers folder: nothing is removed at all
        let inside = beside.join("data");
        std::fs::create_dir_all(&inside).unwrap();
        assert!(remove_except(&inside, &beside).unwrap() && inside.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_is_never_followed_by_a_copy_or_a_removal() {
        let root = root("links");
        let elsewhere = root.join("MCC");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("game.dll"), b"the game's own").unwrap();
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::os::unix::fs::symlink(&elsewhere, data.join("game")).unwrap();
        assert_eq!(survey(&data).unwrap().link, Some(data.join("game")));
        assert!(copy_tree(&data, &root.join("copy")).unwrap_err().to_string().contains("is a link"));
        remove_except(&data, &root.join("servers")).unwrap();
        assert!(elsewhere.join("game.dll").is_file(), "what the link pointed at is untouched");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_inside_is_never_followed_by_a_copy_or_a_removal() {
        let root = root("junctions");
        let elsewhere = root.join("MCC");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("game.dll"), b"the game's own").unwrap();
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        // A junction, as a server's game files linked to MCC's own folder are (no administrator needed)
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(data.join("game"))
            .arg(&elsewhere)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        assert_eq!(survey(&data).unwrap().link, Some(data.join("game")));
        assert!(copy_tree(&data, &root.join("copy")).unwrap_err().to_string().contains("is a link"));
        remove_except(&data, &root.join("servers")).unwrap();
        assert!(!data.exists());
        assert!(elsewhere.join("game.dll").is_file(), "what the junction pointed at is untouched");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sizes_read_as_people_read_them() {
        assert_eq!(size(512), "512 bytes");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }
}
