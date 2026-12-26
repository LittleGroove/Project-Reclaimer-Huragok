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
//!
//! **The Mac's app goes in whole** ([`put_app`], [`put_app_from`]; decided 26 December 2026, from the Mac audit). Its
//! signature seals every file of the app (`_CodeSignature/CodeResources`): a new program under the old seal, an
//! `Info.plist` that isn't the one signed, or a `huragok.old` kept inside it break the seal, and a Mac then calls the
//! app damaged wherever it checks (Gatekeeper on a quarantined copy, `codesign --verify`). So the new version's app is
//! written whole beside the old one (`Huragok.app.new`, every file as it was signed, byte for byte: nothing carries over
//! that a file's bytes don't hold, the quarantine a browser's download leaves on every file of the app included) and
//! swapped with it in one step where the file system can (APFS's `RENAME_SWAP`), so the app's path never names nothing;
//! the app it replaced is kept beside it as `Huragok.app.old`, the one previous version, and put back whole. A portable
//! copy from before 23 December 2026, whose data is inside its app beside the program, is still updated a file at a
//! time, so its data never goes aside with the app.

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
    copy_bytes(from, &new)?;
    on_disk(&new)?;
    swap_in(&new, program)
}

/// `from` copied to `to`. On the Mac byte for byte, never by the system's copy, which takes a file's extended
/// attributes with it (`clonefile`, `fcopyfile`'s metadata): a program copied out of an app a browser downloaded kept
/// its quarantine, and macOS asked about it again, or refused it with nobody there to answer (a start at boot).
fn copy_bytes(from: &Path, to: &Path) -> io::Result<()> {
    if cfg!(target_os = "macos") { std::fs::write(to, std::fs::read(from)?) } else { std::fs::copy(from, to).map(drop) }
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
    app_of(program).map(|app| app.join("Contents").join("Info.plist"))
}

/// The Mac app a program is the program of (`…/Huragok.app` for `…/Huragok.app/Contents/MacOS/huragok`), if it is.
pub fn app_of(program: &Path) -> Option<PathBuf> {
    let macos = program.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|own| own == name);
    (named(macos, "MacOS") && named(contents, "Contents") && app.extension().is_some_and(|ending| ending == "app")).then(|| app.to_path_buf())
}

// ---- the Mac's app, whole ---------------------------------------------------------------------------------------------

/// One file of a Mac app: its place inside the app (`Contents/MacOS/huragok`, `/` between folders), its bytes and its
/// Unix mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFile {
    /// Its place inside the app, from `Contents/`.
    pub path: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its mode (`0o755` for what's in `Contents/MacOS/`, `0o644` for the rest, as `cargo xtask package` zips it).
    pub mode: u32,
}

/// Where a Mac portable copy kept its data before 23 December 2026: inside its app, beside the program
/// (`install::setup::old_portable_data`).
const OLD_PORTABLE_DATA: &str = "huragok-data";

/// The app `program` is in, when it's put in and taken out whole: it's a Mac app's program, and the app holds nothing
/// but the app. A portable copy from before 23 December 2026 kept its data inside its app, beside the program: that one
/// is still updated a file at a time, so its data never goes aside with the app (`None`).
pub fn whole_app(program: &Path) -> Option<PathBuf> {
    let program = real(program);
    let app = app_of(&program)?;
    let data = program.parent()?.join(OLD_PORTABLE_DATA);
    (data.symlink_metadata().is_err()).then_some(app)
}

/// Whether a place inside an app is one Huragok writes: under `Contents/`, each part a plain name (letters, digits, a
/// space, `.`, `_`, `-`, `+`, `@`), never `.` or `..`. A name from a download never becomes a path outside the app.
pub fn plain_inside(path: &str) -> bool {
    path.starts_with("Contents/")
        && path.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && part.chars().all(|c| c.is_ascii_alphanumeric() || "._-+@ ".contains(c))
        })
}

/// The mode of a file of an app when nothing else says: what's in `Contents/MacOS/` runs, the rest is read-only to all
/// but its owner (as `cargo xtask package` zips it).
pub fn usual_mode(path: &str) -> u32 {
    if path.starts_with("Contents/MacOS/") { 0o755 } else { 0o644 }
}

/// What reading an app whole leaves out, as not the app: the data a portable copy kept inside it before 23 December
/// 2026, the copies the swap a file at a time keeps beside the program and the `Info.plist` (`.old`, `.new`,
/// `.failed`), and Finder's `.DS_Store`.
fn left_out(path: &str) -> bool {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let kept_copy = [".old", ".new", ".failed"].iter().any(|ending| name.ends_with(ending));
    name == ".DS_Store"
        || (folder == "Contents/MacOS" && (name == OLD_PORTABLE_DATA || kept_copy))
        || (folder == "Contents" && kept_copy && name.starts_with("Info.plist"))
}

/// The most an app's files may come to (a release's program may unpack to as much, [`crate::unpack::MOST_UNPACKED`]).
const MOST_IN_AN_APP: u64 = crate::unpack::MOST_UNPACKED;

fn odd(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Every file of the app at `app` (under its `Contents/`), sorted by place, its bytes and mode: nothing that isn't the
/// app ([`left_out`]). An app with a link in it, or a name Huragok wouldn't write ([`plain_inside`]), isn't read: its
/// copy couldn't be the app as it was signed.
pub fn read_app(app: &Path) -> io::Result<Vec<AppFile>> {
    let mut files = Vec::new();
    let mut total = 0;
    read_folder(&app.join("Contents"), "Contents", &mut files, &mut total)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn read_folder(folder: &Path, inside: &str, files: &mut Vec<AppFile>, total: &mut u64) -> io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let path = format!("{inside}/{}", entry.file_name().to_string_lossy());
        if left_out(&path) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(odd(format!("{} is a link: an app with a link in it isn't copied whole", entry.path().display())));
        }
        if !plain_inside(&path) {
            return Err(odd(format!("{} has a name Huragok doesn't write: the app isn't copied whole", entry.path().display())));
        }
        if kind.is_dir() {
            read_folder(&entry.path(), &path, files, total)?;
            continue;
        }
        let bytes = std::fs::read(entry.path())?;
        *total += bytes.len() as u64;
        if *total > MOST_IN_AN_APP {
            return Err(odd(format!("{} holds more than Huragok ever is", folder.display())));
        }
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            entry.metadata()?.permissions().mode() & 0o777
        };
        #[cfg(not(unix))]
        let mode = usual_mode(&path);
        files.push(AppFile { path, bytes, mode });
    }
    Ok(())
}

/// Takes away whatever is at `path`: a folder with everything in it, a file, a link (never what it names). Nothing
/// there is no error.
fn remove_any(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Puts the app `files` make (a new version's, every file of it: the program, its `Info.plist`, its icon and its
/// signature's `_CodeSignature/CodeResources`) in place of the app `program` is in, whole, so the seal its signature
/// puts on every file holds. Written beside it first (`Huragok.app.new`, each file on the disk before anything is
/// renamed), then swapped with it in one step where the file system can, so the app's path never names nothing; the
/// app it replaced is kept as `Huragok.app.old`, the one previous version. Written byte for byte: no extended attribute
/// (a download's quarantine) comes with it. `Put::Same` when the app there is these files already.
pub fn put_app(files: &[AppFile], program: &Path) -> io::Result<Put> {
    let program = real(program);
    let Some(app) = whole_app(&program) else {
        return Err(io::Error::other(format!("{} isn't the program of an app put in whole", program.display())));
    };
    let mut wanted: Vec<&AppFile> = files.iter().collect();
    wanted.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(file) = wanted.iter().find(|file| !plain_inside(&file.path)) {
        return Err(odd(format!("the new app holds {:?}, a name Huragok doesn't write; nothing was changed", file.path)));
    }
    if wanted.windows(2).any(|pair| pair[0].path == pair[1].path) {
        return Err(odd("the new app holds a file twice; nothing was changed".into()));
    }
    let own = format!("Contents/MacOS/{}", program.file_name().unwrap_or_default().to_string_lossy());
    if !wanted.iter().any(|file| file.path == own) {
        return Err(odd(format!("the new app has no {own}; nothing was changed")));
    }
    if app.is_dir() && read_app(&app).is_ok_and(|there| there.iter().eq(wanted.iter().copied())) {
        return Ok(Put::Same);
    }
    let new = beside(&app, ".new");
    remove_any(&new)?;
    if let Err(error) = write_app(&new, &wanted) {
        let _ = remove_any(&new);
        return Err(error);
    }
    swap_app_in(&new, &app)
}

/// Puts the app at `from` (the one this program runs from: where it was unpacked, or the read-only copy macOS runs an
/// app opened where it was downloaded from) in place of the app `program` is in, whole ([`put_app`]): every file of it
/// as it is, nothing that isn't the app. `Put::Here` when it's that app already.
pub fn put_app_from(from: &Path, program: &Path) -> io::Result<Put> {
    let program = real(program);
    if let (Some(app), Ok(from)) = (app_of(&program), std::fs::canonicalize(from))
        && std::fs::canonicalize(&app).is_ok_and(|app| app == from)
    {
        return Ok(Put::Here);
    }
    put_app(&read_app(from)?, &program)
}

/// The app's files written under `to`, each on the disk before it's swapped in.
fn write_app(to: &Path, files: &[&AppFile]) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for file in files {
        let path = file.path.split('/').fold(to.to_path_buf(), |path, part| path.join(part));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&path, &file.bytes)?;
        // On the disk while it's still writable, then its own mode (one read-only to its owner couldn't be opened to
        // flush it)
        on_disk(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(file.mode & 0o777))?;
        }
    }
    Ok(())
}

/// The new app at `new` into `app`'s place, the one there kept as `.old`: swapped in one step where it can be, so the
/// app's path always names a whole app; where it can't (Windows, a file system without it), renamed aside, then in, as
/// a program is on Windows. A rename that fails puts back what was moved.
fn swap_app_in(new: &Path, app: &Path) -> io::Result<Put> {
    if app.symlink_metadata().is_err() {
        if let Err(error) = std::fs::rename(new, app) {
            let _ = remove_any(new);
            return Err(error);
        }
        return Ok(Put::Copied(false));
    }
    let old = beside(app, ".old");
    if let Err(error) = remove_any(&old) {
        let _ = remove_any(new);
        return Err(error);
    }
    if exchange(new, app).is_ok() {
        // `new` names the app it replaced now: kept as the previous version (left as `.new` if even that can't be,
        // which Clean up offers)
        let _ = std::fs::rename(new, &old);
        return Ok(Put::Copied(true));
    }
    if let Err(error) = std::fs::rename(app, &old) {
        let _ = remove_any(new);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(new, app) {
        let _ = std::fs::rename(&old, app);
        let _ = remove_any(new);
        return Err(error);
    }
    Ok(Put::Copied(true))
}

#[cfg(test)]
thread_local! {
    /// A test's own thread swaps as a file system without the one-step swap does.
    static NO_EXCHANGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `a` and `b` swapped in one step, both there: APFS's `RENAME_SWAP` on the Mac (`renameatx_np`), `RENAME_EXCHANGE`
/// on Linux (the tests). An error where the system or the file system can't (Windows; HFS+ or a network drive), and
/// the caller renames one aside first.
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    #[cfg(test)]
    if NO_EXCHANGE.with(std::cell::Cell::get) {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(io::Error::from)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (a, b);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// The previous version kept beside the program, if one is: the Mac's whole app (`Huragok.app.old`), or the program's
/// own `.old`.
pub fn kept(program: &Path) -> Option<PathBuf> {
    let program = real(program);
    if let Some(app) = app_of(&program).map(|app| beside(&app, ".old")).filter(|old| old.is_dir()) {
        return Some(app);
    }
    Some(old(&program)).filter(|old| old.is_file())
}

/// The kept app back in place of the new one, which is removed ([`put_back`] for an app put in whole).
fn put_app_back(app: &Path) -> Result<(), String> {
    let (kept, failed) = (beside(app, ".old"), beside(app, ".failed"));
    let _ = remove_any(&failed);
    if app.symlink_metadata().is_err() {
        return std::fs::rename(&kept, app).map_err(|error| format!("couldn't put {} back ({error}); nothing was changed", kept.display()));
    }
    if exchange(&kept, app).is_ok() {
        // `kept` names the new version now: it goes
        if std::fs::rename(&kept, &failed).is_ok() {
            let _ = remove_any(&failed);
        } else {
            let _ = remove_any(&kept);
        }
        return Ok(());
    }
    if let Err(error) = std::fs::rename(app, &failed) {
        return Err(format!("couldn't move the new version aside ({error}); nothing was changed"));
    }
    if let Err(error) = std::fs::rename(&kept, app) {
        return Err(match std::fs::rename(&failed, app) {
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
    let _ = remove_any(&failed);
    Ok(())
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
    // The Mac's app put in whole: the app it replaced goes back whole
    if let Some(app) = app_of(program).filter(|app| beside(app, ".old").is_dir()) {
        return put_app_back(&app);
    }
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

    /// An app's files as a release holds them: the program, its `Info.plist`, its icon and its seal.
    fn app(version: &str) -> Vec<AppFile> {
        let file = |path: &str, bytes: String| AppFile { path: path.into(), bytes: bytes.into_bytes(), mode: usual_mode(path) };
        vec![
            file("Contents/Info.plist", format!("<plist>{version}</plist>")),
            file("Contents/MacOS/huragok", format!("program {version}")),
            file("Contents/Resources/Huragok.icns", "the mark".into()),
            file("Contents/_CodeSignature/CodeResources", format!("the seal of {version}")),
        ]
    }

    /// The Mac audit of 26 December 2026: an update put the new program and `Info.plist` under the old app's seal and
    /// kept `huragok.old` inside the app, so the seal never held after an update. The app goes in whole, the one before
    /// kept whole beside it, and goes back whole; with the one-step swap and without it (a file system that hasn't it).
    #[test]
    fn a_macs_app_goes_in_whole_and_back_whole() {
        for one_step in [true, false] {
            NO_EXCHANGE.with(|no| no.set(!one_step));
            let root = root(if one_step { "app-swap" } else { "app-renames" });
            let installed = root.join("Applications").join("Huragok.app");
            let program = installed.join("Contents").join("MacOS").join("huragok");
            assert_eq!(whole_app(&program), Some(installed.clone()));
            assert_eq!(put_app(&app("1"), &program).unwrap(), Put::Copied(false));
            assert_eq!(read_app(&installed).unwrap(), app("1"));
            assert_eq!(put_app(&app("1"), &program).unwrap(), Put::Same);
            assert_eq!(kept(&program), None);
            assert_eq!(put_app(&app("2"), &program).unwrap(), Put::Copied(true));
            assert_eq!(read_app(&installed).unwrap(), app("2"), "the new app, every file of it and nothing else");
            let old_app = root.join("Applications").join("Huragok.app.old");
            assert_eq!(read_app(&old_app).unwrap(), app("1"), "the one before kept whole beside it");
            assert_eq!(kept(&program), Some(old_app.clone()));
            for inside in ["huragok.old", "huragok.new"] {
                assert!(!program.with_file_name(inside).exists(), "nothing kept inside the app, where it breaks the seal: {inside}");
            }
            assert!(!installed.join("Contents").join("Info.plist.old").exists());
            assert!(!root.join("Applications").join("Huragok.app.new").exists());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755, "the program runs");
            }
            put_back(&program).unwrap();
            assert_eq!(read_app(&installed).unwrap(), app("1"), "the one before is back, whole");
            for gone in ["Huragok.app.old", "Huragok.app.failed", "Huragok.app.new"] {
                assert!(!root.join("Applications").join(gone).exists(), "{gone}");
            }
            assert!(put_back(&program).unwrap_err().contains("there's no previous version"));
            let _ = std::fs::remove_dir_all(&root);
        }
        NO_EXCHANGE.with(|no| no.set(false));
    }

    /// What isn't the app is never read into its copy, and an app that can't be copied as it was signed isn't.
    #[test]
    fn an_app_read_whole_is_only_the_app() {
        let root = root("app-read");
        let source = root.join("Downloads").join("Huragok.app");
        let installed = root.join("Applications").join("Huragok.app");
        let program = installed.join("Contents").join("MacOS").join("huragok");
        write_app(&source, &app("1").iter().collect::<Vec<_>>()).unwrap();
        // What the swap a file at a time leaves, and Finder's
        for leftover in ["MacOS/huragok.old", "MacOS/huragok.failed", "Info.plist.old", "Resources/.DS_Store"] {
            std::fs::write(source.join("Contents").join(leftover), b"not the app").unwrap();
        }
        assert_eq!(read_app(&source).unwrap(), app("1"));
        assert_eq!(put_app_from(&source, &program).unwrap(), Put::Copied(false));
        assert_eq!(read_app(&installed).unwrap(), app("1"));
        assert_eq!(put_app_from(&installed, &program).unwrap(), Put::Here, "run from the app it's put in");
        // A portable copy from before 23 December 2026, its data inside its app: never put in or taken out whole
        std::fs::create_dir_all(source.join("Contents").join("MacOS").join("huragok-data")).unwrap();
        assert_eq!(whole_app(&source.join("Contents").join("MacOS").join("huragok")), None);
        assert_eq!(read_app(&source).unwrap(), app("1"), "its data is never read as the app");
        // A name Huragok doesn't write: not copied, as the copy couldn't be the app as it was signed
        std::fs::write(source.join("Contents").join("Read me first.txt!"), b"x").unwrap();
        assert!(read_app(&source).unwrap_err().to_string().contains("a name Huragok doesn't write"));
        std::fs::remove_file(source.join("Contents").join("Read me first.txt!")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", source.join("Contents").join("Resources").join("elsewhere")).unwrap();
            assert!(read_app(&source).unwrap_err().to_string().contains("is a link"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A file of the app read-only to its owner (a zip may say so) goes in with its mode, flushed to the disk first.
    #[cfg(unix)]
    #[test]
    fn a_file_read_only_to_its_owner_goes_in_with_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let root = root("app-read-only");
        let program = root.join("Huragok.app").join("Contents").join("MacOS").join("huragok");
        let mut files = app("1");
        files[2].mode = 0o444;
        put_app(&files, &program).unwrap();
        let icon = root.join("Huragok.app").join("Contents").join("Resources").join("Huragok.icns");
        assert_eq!(std::fs::metadata(&icon).unwrap().permissions().mode() & 0o777, 0o444);
        put_app(&app("2"), &program).unwrap();
        put_back(&program).unwrap();
        assert_eq!(read_app(&root.join("Huragok.app")).unwrap(), files, "kept and put back as it was");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The one-step swap the Mac's app goes in by is there on the systems that run these tests on Unix (APFS on GitHub's
    /// Mac, Linux's own file systems), so the tests above went through it, not around it.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn two_folders_swap_in_one_step_here() {
        let root = root("exchange");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("was"), b"a").unwrap();
        std::fs::write(b.join("was"), b"b").unwrap();
        exchange(&a, &b).unwrap();
        assert_eq!((std::fs::read(a.join("was")).unwrap(), std::fs::read(b.join("was")).unwrap()), (b"b".to_vec(), b"a".to_vec()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A name from a download never leaves the app; an app without its program isn't put in; nothing is changed.
    #[test]
    fn a_new_app_that_would_write_outside_it_or_has_no_program_changes_nothing() {
        let root = root("app-refused");
        let installed = root.join("Applications").join("Huragok.app");
        let program = installed.join("Contents").join("MacOS").join("huragok");
        put_app(&app("1"), &program).unwrap();
        for path in ["Contents/../../escaped", "../escaped", "/etc/escaped", "Contents//x", "MacOS/huragok", "Contents/a\\b"] {
            assert!(!plain_inside(path), "{path}");
            let mut files = app("2");
            files.push(AppFile { path: path.into(), bytes: b"x".to_vec(), mode: 0o644 });
            assert!(put_app(&files, &program).is_err(), "{path}");
        }
        let without: Vec<AppFile> = app("2").into_iter().filter(|file| file.path != "Contents/MacOS/huragok").collect();
        assert!(put_app(&without, &program).unwrap_err().to_string().contains("has no Contents/MacOS/huragok"));
        let mut twice = app("2");
        twice.push(app("3").remove(0));
        assert!(put_app(&twice, &program).is_err());
        assert_eq!(read_app(&installed).unwrap(), app("1"), "nothing changed");
        assert!(!root.join("escaped").exists() && !root.join("Applications").join("escaped").exists());
        assert!(!root.join("Applications").join("Huragok.app.new").exists() && !root.join("Applications").join("Huragok.app.old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The audit of 7 December 2026's F13, for the Mac's app: its path names a whole app all the while a new version
    /// goes in (the one-step swap; Linux's here, APFS's on a Mac).
    #[cfg(unix)]
    #[test]
    fn the_apps_program_never_goes_missing_while_a_new_app_goes_in() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let root = root("app-never-missing");
        let program = root.join("Huragok.app").join("Contents").join("MacOS").join("huragok");
        put_app(&app("0"), &program).unwrap();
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
        for n in 1..=30 {
            assert_eq!(put_app(&app(&n.to_string()), &program).unwrap(), Put::Copied(true));
        }
        done.store(true, Ordering::Relaxed);
        watcher.join().unwrap();
        assert_eq!(missing.load(Ordering::Relaxed), 0, "times the app's program named nothing");
        assert_eq!(read_app(&root.join("Huragok.app")).unwrap(), app("30"));
        assert_eq!(read_app(&root.join("Huragok.app.old")).unwrap(), app("29"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Mac audit of 26 December 2026: a program copied out of an app a browser downloaded kept the download's
    /// quarantine (the system's copy takes extended attributes along). The app goes in byte for byte: no attribute
    /// comes with it, the quarantine included.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_the_downloads_quarantine_never_comes_with_the_app() {
        const QUARANTINE: &str = "com.apple.quarantine";
        let root = root("app-quarantine");
        let source = root.join("Downloads").join("Huragok.app");
        write_app(&source, &app("1").iter().collect::<Vec<_>>()).unwrap();
        let mut marked = vec![source.clone()];
        marked.extend(app("1").iter().map(|file| source.join(&file.path)));
        for path in &marked {
            rustix::fs::setxattr(path, QUARANTINE, b"0083;00000000;Safari;", rustix::fs::XattrFlags::empty()).unwrap();
        }
        let installed = root.join("Applications").join("Huragok.app");
        put_app_from(&source, &installed.join("Contents").join("MacOS").join("huragok")).unwrap();
        for file in app("1") {
            let path = installed.join(&file.path);
            assert!(rustix::fs::getxattr_query(&path, QUARANTINE).is_err(), "{} kept the quarantine", path.display());
        }
        assert!(rustix::fs::getxattr_query(&installed, QUARANTINE).is_err());
        // A bare program copied by `put` too
        let bare = root.join("bare");
        std::fs::write(&bare, b"a program").unwrap();
        rustix::fs::setxattr(&bare, QUARANTINE, b"0083;00000000;Safari;", rustix::fs::XattrFlags::empty()).unwrap();
        put(&bare, &root.join("bin").join("huragok")).unwrap();
        assert!(rustix::fs::getxattr_query(root.join("bin").join("huragok"), QUARANTINE).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// On a Mac (GitHub's): a real app, signed ad hoc as a release's is, keeps its seal (`codesign --verify --strict`)
    /// installed from a quarantined download, updated to another signed app, and put back. Updated a file at a time, as
    /// before 26 December 2026, the same app's seal is broken.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_an_app_put_in_whole_keeps_its_seal_and_one_updated_a_file_at_a_time_doesnt() {
        use std::process::Command;
        let root = root("app-seal");
        let signed = |folder: &str, version: &str| -> PathBuf {
            let app = root.join(folder).join("Huragok.app");
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\
                 \t<key>CFBundleExecutable</key>\n\t<string>huragok</string>\n\
                 \t<key>CFBundleIdentifier</key>\n\t<string>io.github.littlegroove.huragok.test</string>\n\
                 \t<key>CFBundleName</key>\n\t<string>Huragok</string>\n\
                 \t<key>CFBundlePackageType</key>\n\t<string>APPL</string>\n\
                 \t<key>CFBundleShortVersionString</key>\n\t<string>{version}</string>\n\
                 \t<key>CFBundleVersion</key>\n\t<string>{version}</string>\n</dict>\n</plist>\n"
            );
            let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
            let files = [
                AppFile { path: "Contents/Info.plist".into(), bytes: plist.into_bytes(), mode: 0o644 },
                AppFile { path: "Contents/MacOS/huragok".into(), bytes: program, mode: 0o755 },
                AppFile { path: "Contents/Resources/Huragok.icns".into(), bytes: format!("the mark {version}").into_bytes(), mode: 0o644 },
            ];
            write_app(&app, &files.iter().collect::<Vec<_>>()).unwrap();
            let ran = Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app).output().unwrap();
            assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
            app
        };
        let seal = |app: &Path| -> Result<(), String> {
            let ran = Command::new("codesign").args(["--verify", "--strict", "--verbose=2"]).arg(app).output().unwrap();
            if ran.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&ran.stderr).into_owned()) }
        };
        let downloaded = signed("Downloads", "1.0.0");
        seal(&downloaded).unwrap();
        for path in [downloaded.clone(), downloaded.join("Contents").join("MacOS").join("huragok")] {
            rustix::fs::setxattr(&path, "com.apple.quarantine", b"0083;00000000;Safari;", rustix::fs::XattrFlags::empty()).unwrap();
        }
        let installed = root.join("Applications").join("Huragok.app");
        let program = installed.join("Contents").join("MacOS").join("huragok");
        put_app_from(&downloaded, &program).unwrap();
        seal(&installed).unwrap();
        // An update to another signed app, and back
        let newer = signed("release", "1.0.1");
        put_app(&read_app(&newer).unwrap(), &program).unwrap();
        seal(&installed).unwrap();
        seal(&root.join("Applications").join("Huragok.app.old")).unwrap();
        put_back(&program).unwrap();
        seal(&installed).unwrap();
        // As before: the new program and Info.plist put under the old seal, the one before kept inside the app
        let by_files = root.join("by-files").join("Huragok.app");
        put_app_from(&downloaded, &by_files.join("Contents").join("MacOS").join("huragok")).unwrap();
        let inside = by_files.join("Contents").join("MacOS").join("huragok");
        put_bytes(&std::fs::read(newer.join("Contents").join("MacOS").join("huragok")).unwrap(), &inside).unwrap();
        put_info_plist(&inside, &std::fs::read(newer.join("Contents").join("Info.plist")).unwrap()).unwrap();
        let broken = seal(&by_files).unwrap_err();
        println!("updated a file at a time, codesign says: {broken}");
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
