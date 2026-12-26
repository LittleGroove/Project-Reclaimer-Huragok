//! Where things live (D11, 04): the data folder (the database, the lock, the servers' console logs) and the servers
//! folder, each with its default on every OS, and the local connection's name, which follows the data folder: one
//! Huragok per data folder.

use std::path::{Path, PathBuf};

/// The database's file in the data folder (05).
pub const DATABASE: &str = "huragok.db";
/// The one-instance lock's file in the data folder.
pub const LOCK: &str = "huragok.lock";
/// The one text file besides the database (E4): what went wrong before the database could be opened.
pub const STARTUP_LOG: &str = "startup.log";
/// The folder the servers' console logs go in: the process backend gives each server a file, never a pipe.
pub const CONSOLES: &str = "consoles";
/// The startup log is cut back to its last half once it's this big (X5).
pub const STARTUP_LOG_MOST: u64 = 256 * 1024;
/// The pointer a data folder keeps once its data has moved (04): one line, the folder it's in now. It's the only
/// file outside the database, so the program always finds its database from the default place.
pub const POINTER: &str = "data-moved-to.txt";

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The account's own home folder, from the system's records of it (Linux and macOS: the password database), for when
/// HOME is unset or empty: a process started with a bare environment (`env -i`, some service managers and remote
/// runners) otherwise took the folder it happened to be in for home, and made and started a second Huragok there on an
/// empty database (the audit of 7 December 2026, I9). `None` when even that doesn't say (only an absolute folder
/// counts).
pub fn account_home() -> Option<PathBuf> {
    std::env::home_dir().filter(|home| home.is_absolute())
}

/// Why no data folder can be worked out when none is named: `start`, the default, isn't a whole path, as no home folder
/// could be found (HOME unset and the account has none): Huragok refuses rather than guess one relative to wherever it
/// runs. `None` when `start` is a whole path.
pub fn unplaced(start: &Path) -> Option<String> {
    (!start.is_absolute()).then(|| {
        "Huragok can't tell where your home folder is (HOME isn't set, and your account has none on record), so it won't \
         guess a data folder in whatever folder this runs in: set HOME, or name the data folder with --data"
            .to_string()
    })
}

/// Where per-user program data goes on this OS: `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on
/// macOS, `$XDG_DATA_HOME` or `~/.local/share` elsewhere.
fn base() -> PathBuf {
    if cfg!(windows) {
        if let Some(local) = env_path("LOCALAPPDATA") {
            return local;
        }
        return env_path("USERPROFILE").map_or_else(|| PathBuf::from("."), |home| home.join("AppData").join("Local"));
    }
    let home = env_path("HOME").or_else(account_home).unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        return home.join("Library").join("Application Support");
    }
    env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"))
}

/// The data folder by default: `%LOCALAPPDATA%\Huragok`, `~/Library/Application Support/Huragok`,
/// `~/.local/share/huragok`.
pub fn default_data() -> PathBuf {
    base().join(if cfg!(any(windows, target_os = "macos")) { "Huragok" } else { "huragok" })
}

/// The servers folder by default, beside the data folder: `%LOCALAPPDATA%\huragok-servers` and so on. It's a setting
/// (`servers_folder`), because the OS drive is often small.
pub fn default_servers() -> PathBuf {
    base().join("huragok-servers")
}

/// A portable copy's data folder's name, in its portable folder (D20): `<folder>/huragok-data`.
pub const PORTABLE_DATA: &str = "huragok-data";

/// The servers folder a data folder's `servers_folder` setting names: a relative one is inside the folder the data
/// folder is in, as a portable copy writes it (`huragok-servers`, or the Python Huragok's `SERVERS` taken over in its
/// own folder), so a portable folder carried to another drive or computer finds its servers where they came with it.
pub fn servers_of(data_root: &Path, setting: &Path) -> PathBuf {
    if setting.is_absolute() {
        return plain(setting);
    }
    plain(&data_root.parent().unwrap_or(data_root).join(setting))
}

/// How the `servers_folder` setting names `folder` for the data folder `data_root`: relative to the portable folder
/// when the data folder is a portable copy's (`huragok-data`) and the servers are inside that same folder
/// ([`servers_of`] reads it back), the whole path otherwise. An installed copy's is always whole: its data folder may
/// move apart from its servers (`huragok move-data`).
pub fn servers_setting_text(data_root: &Path, folder: &Path) -> String {
    let folder = plain(folder);
    let root = plain(data_root);
    let portable = root.file_name().is_some_and(|name| name == PORTABLE_DATA);
    if portable && let Some(parent) = root.parent() {
        let parent = plain(parent);
        if let Ok(inside) = folder.strip_prefix(&parent)
            && !inside.as_os_str().is_empty()
        {
            return inside.to_string_lossy().into_owned();
        }
    }
    folder.to_string_lossy().into_owned()
}

/// How a line written to a log names this Windows account: Windows' own variables, never the name itself (a PC's
/// account names are private, decided 24 December 2026). Only what's shown on screen names the account.
pub const ACCOUNT_PLACEHOLDER: &str = "%USERDOMAIN%\\%USERNAME%";

/// This Windows account as Windows names it (`DOMAIN\user`), for what's shown on screen; [`ACCOUNT_PLACEHOLDER`] when
/// the environment doesn't say. Never for a line written to a log.
pub fn account_shown() -> String {
    match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(name)) if !domain.is_empty() && !name.is_empty() => format!("{domain}\\{name}"),
        (_, Ok(name)) if !name.is_empty() => name,
        _ => ACCOUNT_PLACEHOLDER.into(),
    }
}

/// Why this account can't open the data folder `root`, when it's there and its contents can't be listed: Windows' or
/// the system's own words ("Access is denied"). `None` when it opens, or isn't there (a first start makes it).
pub fn unopenable(root: &Path) -> Option<std::io::Error> {
    match std::fs::read_dir(root) {
        Ok(_) => None,
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Some(error),
        Err(_) => None,
    }
}

/// How many of the files and folders that don't open are named ([`Opens::first`]).
pub const SHUT_NAMED: usize = 5;

/// What this account can open in a folder, every file and folder in it looked at ([`look_in`]).
#[derive(Debug, Default)]
pub struct Opens {
    /// How many files and folders were looked at, the folder itself among them.
    pub looked: usize,
    /// How many of them don't open for this account.
    pub shut: usize,
    /// The first of them ([`SHUT_NAMED`] at most), each with Windows' or the system's words.
    pub first: Vec<(PathBuf, std::io::Error)>,
}

impl Opens {
    /// Everything looked at opens (or there was nothing to look at).
    pub fn all(&self) -> bool {
        self.shut == 0
    }

    /// It's the folder itself that doesn't open (nothing in it could be looked at).
    pub fn folder_shut(&self, root: &Path) -> bool {
        self.first.first().is_some_and(|(path, _)| path == root)
    }

    /// What doesn't open in `root`, as said after "can't open", `place` saying where (`in it`): `3 of the files and
    /// folders in it (huragok.db, consoles: Access is denied. (os error 5))`, the first one's words; for one,
    /// `huragok.db in it (…)`; past [`SHUT_NAMED`], the first named "among them". Each named from the folder.
    pub fn what(&self, root: &Path, place: &str) -> String {
        let named: Vec<String> = self
            .first
            .iter()
            .map(|(path, _)| path.strip_prefix(root).map_or_else(|_| path.display().to_string(), |inside| inside.display().to_string()))
            .collect();
        let named = named.join(", ");
        let error = self.first.first().map(|(_, error)| error.to_string()).unwrap_or_default();
        match self.shut {
            1 => format!("{named} {place} ({error})"),
            count if count > self.first.len() => format!("{count} of the files and folders {place} ({named} among them: {error})"),
            count => format!("{count} of the files and folders {place} ({named}: {error})"),
        }
    }
}

/// Every file and folder in `root`, and `root` itself, looked at as this account: each folder listed and each file
/// opened for reading, never followed through a link (a junction, a symbolic link). A data folder taken over for this
/// account must open whole: a file with an access list of its own kept it after `icacls /grant /T`, and none of a
/// carried folder's files opened though the folder did (the hands-on takeover test, 24 December 2026). Only "access
/// denied" counts (a file another program holds open is still this account's); a folder that isn't there is nothing.
pub fn look_in(root: &Path) -> Opens {
    fn shut(opens: &mut Opens, path: PathBuf, error: std::io::Error) {
        opens.shut += 1;
        if opens.first.len() < SHUT_NAMED {
            opens.first.push((path, error));
        }
    }
    let mut opens = Opens::default();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                opens.looked += 1;
                shut(&mut opens, folder, error);
                continue;
            }
            Err(_) => continue,
        };
        opens.looked += 1;
        // In name order, each folder's files before what's in its folders, so the first named are the same every time
        let mut found: Vec<std::fs::DirEntry> = entries.flatten().collect();
        found.sort_by_key(std::fs::DirEntry::file_name);
        let mut inner = Vec::new();
        for entry in found {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                inner.push(entry.path());
                continue;
            }
            opens.looked += 1;
            if let Err(error) = std::fs::File::open(entry.path())
                && error.kind() == std::io::ErrorKind::PermissionDenied
            {
                shut(&mut opens, entry.path(), error);
            }
        }
        folders.extend(inner.into_iter().rev());
    }
    opens
}

/// The one command that gives the data folder `root` to the account `user` by hand, for an administrator's Command
/// Prompt (`user` as `DOMAIN\name`: typed there, `%USERNAME%` would be the administrator's own), one line to paste. On
/// Windows the administrator's side's steps (`install::account::take_over_calls`, by name), each `&&` the one before
/// it, as icacls ends with an error only without `/C` (checked 24 December 2026: with it, 0 after "Failed processing 1
/// files"): the administrators made the owner of everything (`takeown`); the folder's own list, its old entries gone
/// (`/reset`), then the account, SYSTEM and for the moment the administrators, inherited by what's inside
/// (`/inheritance:r /grant:r`); everything inside made to inherit it (`\* /reset /T`: a file with a list of its own
/// kept it after a grant with `/T`); the account made the owner of everything (`/setowner /T`); the administrators
/// taken out (`/remove:g`). Elsewhere `sudo chown -R`.
pub fn by_hand(root: &Path, user: &str) -> String {
    let shown = root.display();
    if cfg!(windows) {
        let inside = root.join("*");
        let inside = inside.display();
        format!(
            "takeown /F \"{shown}\" /R /A /D Y >nul && icacls \"{shown}\" /reset /Q && icacls \"{shown}\" /inheritance:r \
             /grant:r \"{user}:(OI)(CI)F\" \"*S-1-5-18:(OI)(CI)F\" \"*S-1-5-32-544:(OI)(CI)F\" /Q && icacls \"{inside}\" /reset \
             /T /Q && icacls \"{shown}\" /setowner \"{user}\" /T /Q && icacls \"{shown}\" /remove:g *S-1-5-32-544 /Q"
        )
    } else {
        format!("sudo chown -R \"$(id -un)\" \"{shown}\"")
    }
}

/// Why the data folder `root` can't be opened by this account, when it's there and it, or anything in it, doesn't open
/// ([`look_in`]): on Windows a portable folder carried from another computer, where Huragok made it only that computer's
/// account's and SYSTEM's to open (the audit of 7 December 2026, H3), or a folder given to this account but not its
/// files (a take-over cut short, the line for doing it by hand from before 24 December 2026); on Linux and macOS a
/// folder another account owns (0700). What happened and the one command that gives it to this account ([`by_hand`]),
/// never a bare "access denied". `None` when it all opens, or isn't there (a first start makes it). For the screen: it
/// names this account ([`refused_naming`] with [`ACCOUNT_PLACEHOLDER`] for a log).
pub fn refused(root: &Path) -> Option<String> {
    refused_naming(root, &account_shown())
}

/// [`refused`], naming the account `user` in the command (Windows).
pub fn refused_naming(root: &Path, user: &str) -> Option<String> {
    let opens = look_in(root);
    if opens.all() {
        return None;
    }
    let shown = root.display();
    let what = if opens.folder_shut(root) {
        format!("its data folder {shown} ({})", opens.first[0].1)
    } else {
        opens.what(root, &format!("in its data folder {shown}"))
    };
    let fix = by_hand(root, user);
    if cfg!(windows) {
        Some(format!(
            "Huragok can't open {what}. Huragok makes its data folder only its own account's (and SYSTEM's) to open, \
             because the database holds the bot's token: this folder was made by an account on another computer (a \
             portable folder carried here?) or another account on this one. Nothing was changed. To give it to this \
             account, an administrator runs this once in a Command Prompt opened as administrator: {fix}"
        ))
    } else {
        Some(format!(
            "Huragok can't open {what}. Huragok makes its data folder only its own account's to open, because the \
             database holds the bot's token: this folder belongs to another account (a portable folder carried from \
             another computer?). Nothing was changed. To give it to this account: {fix}"
        ))
    }
}

/// The data folder that `start` (the default, or `--data`'s) means: where its pointer says the data moved to, or
/// `start` itself. One step only: moving the data again rewrites the pointer where it started, never a chain.
pub fn resolve(start: &Path) -> PathBuf {
    match moved_to(start) {
        Some(to) => to,
        None => start.to_path_buf(),
    }
}

/// Where `start`'s pointer says its data is, if it has one.
pub fn moved_to(start: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(start.join(POINTER)).ok()?;
    let line = text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with('#'))?;
    Some(PathBuf::from(line))
}

/// Why `start`'s data can't be used, when its pointer names a folder that isn't there (another drive letter now, a
/// drive not connected, an unmounted `/mnt`): Huragok would otherwise make a fresh, empty database there and start on it
/// with no settings, ranks or rules, saying nothing. Where the pointer leads, and how to put it right. `None` with no
/// pointer (a first start makes its folder as ever) or one whose folder is there.
pub fn pointer_problem(start: &Path) -> Option<String> {
    let to = moved_to(start)?;
    if to.is_dir() {
        return None;
    }
    Some(format!(
        "Huragok's data was moved to {}, as {} says, and that folder isn't there (a drive not connected or not mounted, \
         or another drive letter now?). Nothing was started or made, so Huragok never runs on an empty database in its \
         place. Connect or mount that drive and try again; if the data is in another folder now, write that folder on \
         the last line of that file; to start afresh with an empty database in {}, delete that file",
        to.display(),
        start.join(POINTER).display(),
        start.display()
    ))
}

/// A path as one comparable string: made absolute, `\\?\` taken off on Windows (what `canonicalize` adds). One that
/// isn't there yet is its nearest folder that is, made plain, and the rest with `.` and `..` worked out by hand, so
/// it's named the same once it's made (macOS's temporary folder is a link, say).
pub fn plain(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut lexical = PathBuf::new();
    for part in absolute.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                lexical.pop();
            }
            other => lexical.push(other),
        }
    }
    let mut rest = Vec::new();
    let mut at = lexical.as_path();
    let path = loop {
        if let Ok(found) = std::fs::canonicalize(at) {
            break rest.iter().rev().fold(found, |path: PathBuf, part| path.join(part));
        }
        match (at.file_name(), at.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => break lexical.clone(),
        }
    };
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        Some(rest) => PathBuf::from(format!(r"\{}", &rest[3..])),
        None => path,
    }
}

/// Two paths name the same place (Windows' file names ignore case).
pub fn same_place(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
    if cfg!(windows) { a.eq_ignore_ascii_case(&b) } else { a == b }
}

/// The FNV-1a hash of some text: stable across builds and versions, unlike std's hasher, so a newer `huragok`
/// command finds an older running service.
pub fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// What the data folder holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFolder {
    root: PathBuf,
}

impl DataFolder {
    /// The data folder at `root` (made plain: absolute, and the same string from every command).
    pub fn new(root: &Path) -> DataFolder {
        DataFolder { root: plain(root) }
    }

    /// The folder itself.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The database's file.
    pub fn database(&self) -> PathBuf {
        self.root.join(DATABASE)
    }

    /// The lock's file.
    pub fn lock(&self) -> PathBuf {
        self.root.join(LOCK)
    }

    /// The startup log.
    pub fn startup_log(&self) -> PathBuf {
        self.root.join(STARTUP_LOG)
    }

    /// Server `id`'s console log (its id never changes, whatever the server is called).
    pub fn console_log(&self, id: i64) -> PathBuf {
        self.root.join(CONSOLES).join(format!("server-{id}.log"))
    }

    /// The local connection's name: a named pipe on Windows (`huragok-<hash of the folder>`), a socket file
    /// elsewhere, in `$XDG_RUNTIME_DIR` (the user's own) or else a folder of the user's own in the temporary folder.
    pub fn connection(&self) -> String {
        let text = self.root.to_string_lossy();
        let key = if cfg!(windows) { text.to_lowercase() } else { text.into_owned() };
        let name = format!("huragok-{:016x}", fnv(&key));
        if cfg!(windows) {
            return name;
        }
        socket_folder().join(format!("{name}.sock")).to_string_lossy().into_owned()
    }

    /// Every place a command looks for the local connection: where it listens ([`DataFolder::connection`]) first, then
    /// where a service started elsewhere would have listened. On Linux that depends on `XDG_RUNTIME_DIR`, which a
    /// command run from cron, `su` or `sudo -u` doesn't have while the service from the user's session or systemd's
    /// user unit does (and the other way round): the command found nothing, started a second service the lock
    /// refused, and waited 60 s (audit 2026-12-07, B11). Only a folder that is this user's alone is looked in. On
    /// Windows, the one named pipe.
    pub fn connections(&self) -> Vec<String> {
        let first = self.connection();
        if cfg!(windows) {
            return vec![first];
        }
        let file = Path::new(&first).file_name().map(PathBuf::from).unwrap_or_default();
        let mut all = vec![first];
        for folder in socket_folders() {
            let path = folder.join(&file).to_string_lossy().into_owned();
            if !all.contains(&path) && only_mine(&folder) {
                all.push(path);
            }
        }
        all
    }

    /// Adds a line to the startup log (made if need be; cut back to its last half once it's over
    /// [`STARTUP_LOG_MOST`]), for what goes wrong before the database is open: as it may be kept
    /// ([`crate::scrub::kept`]: what names this computer hidden, a secret's shape taken out).
    pub fn note_startup(&self, line: &str) {
        let line = crate::scrub::kept(line, &[]);
        let path = self.startup_log();
        let _ = std::fs::create_dir_all(&self.root);
        if let Ok(meta) = std::fs::metadata(&path)
            && meta.len() > STARTUP_LOG_MOST
            && let Ok(bytes) = std::fs::read(&path)
        {
            // Cut in the bytes, after the first line's end past the middle (or else at the next character's start): the
            // middle byte can be inside a character, and slicing the text there panicked at every line noted after,
            // the keeper's panic hook and the update's hand-over among them (audit 2026-12-07, B6)
            let half = bytes.len() / 2;
            let cut = match bytes[half..].iter().position(|byte| *byte == b'\n') {
                Some(at) => half + at + 1,
                None => half + bytes[half..].iter().take_while(|byte| *byte & 0xC0 == 0x80).count(),
            };
            let _ = std::fs::write(&path, &bytes[cut..]);
        }
        let stamp = jiff::Timestamp::now().strftime("%Y-%m-%d %H:%M:%S UTC");
        let line = format!("{stamp}  {line}\n");
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// The data folder only its owner's, since the database holds the `secrets` (the bot's token, the stand-in key):
    /// on Linux and macOS the folder only theirs to enter (0700) and the database, its `-wal` and its `-shm` only theirs
    /// to read (0600); on Windows the folder's access list this user's and SYSTEM's alone, nothing inherited from the
    /// drive, and inherited by everything in it ([`private_folder`]). Each opening of the database does it
    /// ([`crate::store::Store::open`]), so an install from before has it at its next start. A database not there yet is
    /// made empty at 0600 first (Linux and macOS): SQLite gives its `-wal` and `-shm` the database's own mode. A folder
    /// that isn't there is left so (nothing is made).
    pub fn make_private(&self) -> std::io::Result<()> {
        if !self.root.is_dir() {
            return Ok(());
        }
        private_folder(&self.root)?;
        #[cfg(unix)]
        {
            let database = self.database();
            if !database.exists() {
                drop(create_private(&database)?);
            }
            for ending in ["", "-wal", "-shm"] {
                let file = PathBuf::from(format!("{}{ending}", database.display()));
                if file.exists() {
                    set_mode(&file, 0o600)?;
                }
            }
        }
        Ok(())
    }

    /// The startup log's last `count` lines.
    pub fn startup_lines(&self, count: usize) -> Vec<String> {
        let text = std::fs::read_to_string(self.startup_log()).unwrap_or_default();
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        lines[lines.len().saturating_sub(count)..].to_vec()
    }
}

/// A folder only this user's: on Linux and macOS only theirs to enter (0700); on Windows an access list of its own,
/// this user's and SYSTEM's alone with nothing inherited from the folder or drive it's in, inherited by everything in
/// it (`process::make_private`). The user's own folders on Windows (`%LOCALAPPDATA%`) let only them, SYSTEM and the
/// administrators in, but a folder elsewhere (a portable copy on another drive, data moved there) took its drive's
/// list, which lets every account on the PC read and change it: the database with the bot's token in it (the audit of
/// 7 December 2026, H3). A file system that keeps no access lists (FAT, exFAT) has nothing to change.
pub fn private_folder(folder: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    set_mode(folder, 0o700)?;
    #[cfg(windows)]
    process::make_private(folder, true)?;
    Ok(())
}

/// Linux and macOS: `path`'s permission bits made `mode`, unless they're that already.
#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(path)?.permissions().mode() & 0o777 != mode {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// A file for writing that only its owner may read (0600 on Linux and macOS, made so even when it was there, emptied;
/// on Windows an access list of its own, this user's and SYSTEM's alone, before anything is written): an export, which
/// may hold secrets, wherever the host writes it (`/tmp`, a shared disk, another drive).
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    set_mode(path, 0o600)?;
    #[cfg(windows)]
    process::make_private(path, false)?;
    Ok(file)
}

/// Where the socket file goes: `$XDG_RUNTIME_DIR` (made by the system for this user alone), or a folder of this
/// user's own in the temporary folder ([`temporary_folder`]; `huragok-<uid>`, only theirs to enter). Only the same user
/// on the same machine can connect (04).
#[cfg(unix)]
fn socket_folder() -> PathBuf {
    if let Some(runtime) = env_path("XDG_RUNTIME_DIR").filter(|folder| folder.is_dir()) {
        return runtime;
    }
    let uid = rustix::process::getuid().as_raw();
    temporary_folder().join(format!("huragok-{uid}"))
}

/// The temporary folder the socket's own folder is made in. On macOS the user's own, as the system names it
/// ([`mac_user_temp`]), whatever this process's environment says: a command over SSH has no `TMPDIR` there, so it
/// would look in `/tmp` for a Huragok listening in the user's own folder, say Huragok wasn't running, and a command that
/// starts one would start a second, which the lock refuses (found reading it, 26 December 2026; the Python version had
/// no socket). Elsewhere, and where the system won't say, the temporary folder (`TMPDIR`, else `/tmp`).
#[cfg(unix)]
fn temporary_folder() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(folder) = mac_user_temp() {
        return folder.clone();
    }
    std::env::temp_dir()
}

/// macOS: the user's own temporary folder (`/var/folders/…/T/`) as the system gives it, the same in every session
/// (`getconf DARWIN_USER_TEMP_DIR`: what a signed-in session's `TMPDIR` is set from, and launchd's for its jobs). Read
/// once. `None` when it won't say, or names no folder.
#[cfg(target_os = "macos")]
pub fn mac_user_temp() -> Option<&'static PathBuf> {
    static FOLDER: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOLDER
        .get_or_init(|| {
            use std::process::{Command, Stdio};
            let said = Command::new("/usr/bin/getconf")
                .arg("DARWIN_USER_TEMP_DIR")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|said| said.status.success())?;
            let folder = PathBuf::from(String::from_utf8(said.stdout).ok()?.trim());
            (folder.is_absolute() && folder.is_dir()).then_some(folder)
        })
        .as_ref()
}

#[cfg(not(unix))]
fn socket_folder() -> PathBuf {
    std::env::temp_dir()
}

/// Every folder the socket may be in, whatever this process's environment: `$XDG_RUNTIME_DIR`, the system's own
/// `/run/user/<uid>` (which a session's `XDG_RUNTIME_DIR` names), and the user's folder in the temporary folder
/// ([`temporary_folder`]), and in this process's own (`TMPDIR`, else `/tmp`: where 0.8.0 listened on a Mac).
#[cfg(unix)]
fn socket_folders() -> Vec<PathBuf> {
    let uid = rustix::process::getuid().as_raw();
    let mut folders: Vec<PathBuf> = env_path("XDG_RUNTIME_DIR").into_iter().collect();
    folders.push(PathBuf::from(format!("/run/user/{uid}")));
    folders.push(temporary_folder().join(format!("huragok-{uid}")));
    folders.push(std::env::temp_dir().join(format!("huragok-{uid}")));
    let mut found: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if folder.is_dir() && !found.contains(&folder) {
            found.push(folder);
        }
    }
    found
}

#[cfg(not(unix))]
fn socket_folders() -> Vec<PathBuf> {
    Vec::new()
}

/// A folder this user owns that nobody else may write into (another account's folder of that name is never used).
#[cfg(unix)]
fn only_mine(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(folder).is_ok_and(|meta| meta.uid() == rustix::process::getuid().as_raw() && meta.mode() & 0o022 == 0)
}

#[cfg(not(unix))]
fn only_mine(_folder: &Path) -> bool {
    true
}

/// Makes the socket's folder, only its owner's to enter. On Windows a named pipe needs none.
pub fn make_socket_folder() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        let folder = socket_folder();
        if !folder.exists() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        }
        let meta = std::fs::metadata(&folder)?;
        if meta.uid() != rustix::process::getuid().as_raw() {
            return Err(std::io::Error::other(format!(
                "{} belongs to another user: Huragok won't put its connection there",
                folder.display()
            )));
        }
        if meta.permissions().mode() & 0o077 != 0 && Some(&folder) != env_path("XDG_RUNTIME_DIR").as_ref() {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A portable copy names its servers relative to its own folder, so the folder carried elsewhere (another drive
    /// letter, another computer) finds them where they came with it; anything else is named whole.
    #[test]
    fn a_portable_copys_servers_are_named_inside_its_folder_and_found_wherever_it_goes() {
        let here = std::env::temp_dir().join(format!("huragok-places-servers-{}", std::process::id()));
        let portable = here.join("Portable").join(PORTABLE_DATA);
        let inside = here.join("Portable").join("huragok-servers");
        assert_eq!(servers_setting_text(&portable, &inside), "huragok-servers");
        assert_eq!(servers_setting_text(&portable, &here.join("Portable").join("SERVERS")), "SERVERS");
        let elsewhere = here.join("Elsewhere").join("servers");
        assert_eq!(PathBuf::from(servers_setting_text(&portable, &elsewhere)), plain(&elsewhere), "outside: whole");
        let installed = here.join("Huragok");
        assert_eq!(PathBuf::from(servers_setting_text(&installed, &here.join("huragok-servers"))), plain(&here.join("huragok-servers")), "an installed copy's: whole");
        // Read back where the data folder is now
        assert_eq!(servers_of(&portable, Path::new("huragok-servers")), plain(&inside));
        let carried = here.join("Carried").join(PORTABLE_DATA);
        assert_eq!(servers_of(&carried, Path::new("huragok-servers")), plain(&here.join("Carried").join("huragok-servers")));
        assert_eq!(servers_of(&carried, &elsewhere), plain(&elsewhere), "a whole path is itself");
    }

    #[test]
    fn a_data_folder_that_opens_or_isnt_there_is_never_refused() {
        // A folder of this test's own: every file in a data folder is looked at, and the temporary folder holds others'
        let here = std::env::temp_dir().join(format!("huragok-opens-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&here);
        std::fs::create_dir_all(here.join("consoles")).unwrap();
        std::fs::write(here.join("huragok.db"), b"db").unwrap();
        std::fs::write(here.join("consoles").join("server-1.log"), b"log").unwrap();
        assert_eq!(refused(&here), None);
        let opens = look_in(&here);
        assert_eq!((opens.looked, opens.shut), (4, 0), "{opens:?}");
        assert_eq!(refused(&here.join(format!("huragok-not-there-{}", std::process::id()))), None);
        std::fs::remove_dir_all(&here).unwrap();
    }

    /// Whether an elevated administrator went through what this test shut this account out of (`opened`, looked at by
    /// std's own calls, as [`look_in`] does): then the test's premise, an account with no rights beyond its access
    /// lists, doesn't hold, and it says so and stops, never silently. GitHub's Windows runner runs the tests elevated
    /// (25 December 2026): a folder denied to this account still listed there, and a file that lets only SYSTEM in still
    /// opened. Anywhere else the test goes on, and its own checks say what went wrong.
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

    /// A data folder this account may not list (as a carried portable folder is: H3's private list, made for another
    /// computer's account) is refused saying what happened and the one command, which names the account on screen and
    /// Windows' variables in place of it for a log (decided 24 December 2026). Only a folder of this test's own: this
    /// account denied listing it, which as its owner it can take back.
    #[cfg(windows)]
    #[test]
    fn a_data_folder_this_account_cant_list_is_refused_naming_the_account_only_on_screen() {
        let root = std::env::temp_dir().join(format!("huragok-refused-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("huragok-data");
        std::fs::create_dir_all(&folder).unwrap();
        let sid = process::user_sid().unwrap();
        let icacls = |args: &[&str]| assert!(std::process::Command::new("icacls").arg(&folder).args(args).output().unwrap().status.success());
        icacls(&["/deny", &format!("*{sid}:(OI)(CI)(RD)")]);
        if administrator_got_in(std::fs::read_dir(&folder).is_ok(), "a folder this account is denied listing lists") {
            icacls(&["/remove:d", &format!("*{sid}")]);
            std::fs::remove_dir_all(&root).unwrap();
            return;
        }
        let screen = refused(&folder).expect("refused");
        let user = account_shown();
        assert!(screen.contains(&format!("Huragok can't open its data folder {}", folder.display())), "{screen}");
        assert!(screen.ends_with(&by_hand(&folder, &user)), "{screen}");
        assert!(screen.contains(&format!("/grant:r \"{user}:(OI)(CI)F\"")) && screen.contains(&format!("/setowner \"{user}\"")), "{screen}");
        let logged = refused_naming(&folder, ACCOUNT_PLACEHOLDER).unwrap();
        assert!(logged.contains("/grant:r \"%USERDOMAIN%\\%USERNAME%:(OI)(CI)F\""), "{logged}");
        if let Ok(name) = std::env::var("USERNAME") {
            assert!(!logged.contains(&format!("\\{name}:")), "never the account's name: {logged}");
        }
        icacls(&["/remove:d", &format!("*{sid}")]);
        assert_eq!(refused(&folder), None, "opens again");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// What doesn't open is said from the folder, the first few named with the first one's words.
    #[test]
    fn what_doesnt_open_is_named_from_the_folder_the_first_few_and_how_many() {
        let root = Path::new("data");
        let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let one = Opens { looked: 4, shut: 1, first: vec![(root.join("huragok.db"), denied())] };
        assert!(one.what(root, "in it").starts_with("huragok.db in it ("), "{}", one.what(root, "in it"));
        assert!(!one.all() && !one.folder_shut(root));
        let two = Opens { looked: 4, shut: 2, first: vec![(root.join("a"), denied()), (root.join("consoles").join("b"), denied())] };
        let b = Path::new("consoles").join("b");
        assert!(two.what(root, "in it").starts_with(&format!("2 of the files and folders in it (a, {}: ", b.display())), "{}", two.what(root, "in it"));
        let many = Opens { looked: 40, shut: 9, first: (0..SHUT_NAMED).map(|n| (root.join(format!("f{n}")), denied())).collect() };
        assert!(many.what(root, "in it").starts_with("9 of the files and folders in it (f0, f1, f2, f3, f4 among them: "), "{}", many.what(root, "in it"));
        let folder = Opens { looked: 1, shut: 1, first: vec![(root.to_path_buf(), denied())] };
        assert!(folder.folder_shut(root));
        assert!(Opens::default().all(), "nothing looked at: nothing shut");
    }

    /// A data folder that opens while a file in it doesn't (a file with a list of its own that lets this account
    /// nothing: the hands-on takeover test, 24 December 2026) is refused too, naming it, with the line for doing it by
    /// hand: every file is looked at, not only the folder. Only this test's own files: as their owner, it gives them
    /// back.
    #[cfg(windows)]
    #[test]
    fn a_file_in_the_data_folder_this_account_cant_open_is_refused_naming_it() {
        let root = std::env::temp_dir().join(format!("huragok-refused-file-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("huragok-data");
        std::fs::create_dir_all(folder.join("consoles")).unwrap();
        std::fs::write(folder.join("huragok.db"), b"db").unwrap();
        std::fs::write(folder.join("consoles").join("server-1.log"), b"log").unwrap();
        assert_eq!(refused(&folder), None);
        let shut = |file: &Path, args: &[&str]| assert!(std::process::Command::new("icacls").arg(file).args(args).output().unwrap().status.success());
        shut(&folder.join("huragok.db"), &["/inheritance:r", "/grant:r", "*S-1-5-18:F"]);
        if administrator_got_in(std::fs::File::open(folder.join("huragok.db")).is_ok(), "a file that lets only SYSTEM in opens") {
            shut(&folder.join("huragok.db"), &["/reset"]);
            std::fs::remove_dir_all(&root).unwrap();
            return;
        }
        let opens = look_in(&folder);
        assert_eq!((opens.looked, opens.shut), (4, 1), "{opens:?}");
        let screen = refused(&folder).expect("refused");
        assert!(screen.starts_with(&format!("Huragok can't open huragok.db in its data folder {} (", folder.display())), "{screen}");
        assert!(screen.ends_with(&by_hand(&folder, &account_shown())), "{screen}");
        shut(&folder.join("huragok.db"), &["/reset"]);
        assert_eq!(refused(&folder), None, "opens again");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The same on Linux and macOS: a file in the data folder this account can't read (not root, which reads anything).
    #[cfg(unix)]
    #[test]
    fn a_file_in_the_data_folder_this_account_cant_read_is_refused_naming_it() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::getuid().is_root() {
            return;
        }
        let root = std::env::temp_dir().join(format!("huragok-refused-file-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("huragok-data");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("huragok.db"), b"db").unwrap();
        std::fs::set_permissions(folder.join("huragok.db"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let screen = refused(&folder).expect("refused");
        assert!(screen.starts_with(&format!("Huragok can't open huragok.db in its data folder {} (", folder.display())), "{screen}");
        assert!(screen.ends_with(&by_hand(&folder, "x")), "{screen}");
        std::fs::set_permissions(folder.join("huragok.db"), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(refused(&folder), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_data_folder_is_one_connection_however_its_named() {
        let here = std::env::temp_dir();
        let a = DataFolder::new(&here);
        let b = DataFolder::new(&here.join(".").join("x").join(".."));
        assert_eq!(a.connection(), b.connection());
        assert_ne!(a.connection(), DataFolder::new(&here.join("elsewhere")).connection());
        assert!(a.connection().contains("huragok-"));
    }

    /// A command looks for the service wherever it may listen, its own place first: on Linux one run without
    /// `XDG_RUNTIME_DIR` (cron, `su`, `sudo -u`) finds a service started in the user's session, and the other way round
    /// (audit 2026-12-07, B11). Never in a folder another account could write into.
    #[test]
    fn a_command_looks_for_the_service_wherever_it_may_listen() {
        let data = DataFolder::new(&std::env::temp_dir().join("huragok-connections-test"));
        let all = data.connections();
        assert_eq!(all[0], data.connection(), "its own place first");
        let mut unique = all.clone();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
        #[cfg(windows)]
        assert_eq!(all.len(), 1, "the one named pipe");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let uid = rustix::process::getuid().as_raw();
            let temp = std::env::temp_dir().join(format!("huragok-{uid}"));
            std::fs::create_dir_all(&temp).unwrap();
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o700)).unwrap();
            let run = PathBuf::from(format!("/run/user/{uid}"));
            let all = data.connections();
            for folder in [Some(temp), run.is_dir().then_some(run)].into_iter().flatten() {
                assert!(all.iter().any(|name| Path::new(name).parent() == Some(folder.as_path())), "{} in {all:?}", folder.display());
            }
            let open = std::env::temp_dir().join(format!("huragok-open-test-{}", std::process::id()));
            std::fs::create_dir_all(&open).unwrap();
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
            assert!(!only_mine(&open), "a folder anyone may write into is never looked in");
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert!(only_mine(&open));
            let _ = std::fs::remove_dir_all(&open);
        }
    }

    #[test]
    fn the_defaults_are_d11s() {
        let data = default_data();
        let servers = default_servers();
        assert_eq!(data.parent(), servers.parent(), "side by side");
        assert_eq!(servers.file_name().unwrap(), "huragok-servers");
        if cfg!(windows) {
            assert_eq!(data.file_name().unwrap(), "Huragok");
        }
    }

    #[test]
    fn a_data_folder_that_moved_is_found_through_its_pointer_one_step_only() {
        let root = std::env::temp_dir().join(format!("huragok-pointer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let start = root.join("Huragok");
        std::fs::create_dir_all(&start).unwrap();
        assert_eq!(resolve(&start), start, "no pointer: the data is where it starts");
        let moved = root.join("D drive").join("Huragok data");
        std::fs::write(start.join(POINTER), format!("# Huragok's data moved here
{}
", moved.display())).unwrap();
        assert_eq!(resolve(&start), moved);
        // A pointer inside the new place too is never followed: moving again rewrites the first one
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(moved.join(POINTER), "/elsewhere
").unwrap();
        assert_eq!(resolve(&start), moved);
        assert_eq!(resolve(&root.join("not there")), root.join("not there"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pointer_to_a_folder_that_isnt_there_says_where_it_leads_and_how_to_put_it_right() {
        let root = std::env::temp_dir().join(format!("huragok-pointer-gone-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let start = root.join("Huragok");
        std::fs::create_dir_all(&start).unwrap();
        assert_eq!(pointer_problem(&start), None, "no pointer: a first start makes its folder as ever");
        assert_eq!(pointer_problem(&root.join("never made")), None);
        let gone = root.join("E drive").join("Huragok data");
        std::fs::write(start.join(POINTER), format!("# Huragok's data moved here\n{}\n", gone.display())).unwrap();
        let why = pointer_problem(&start).unwrap();
        assert!(why.contains(&gone.display().to_string()) && why.contains(&start.join(POINTER).display().to_string()), "{why}");
        assert!(why.contains("isn't there") && why.contains("delete that file"), "{why}");
        assert!(!gone.exists(), "nothing made");
        std::fs::create_dir_all(&gone).unwrap();
        assert_eq!(pointer_problem(&start), None, "there again: used");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn on_unix_the_data_folder_and_the_database_with_its_log_are_only_their_owners_to_read() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let files = |root: &Path| ["huragok.db", "huragok.db-wal", "huragok.db-shm"].map(|name| root.join(name));
        let root = std::env::temp_dir().join(format!("huragok-private-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // A fresh data folder, made as every command makes one (0755 with the usual umask): its first opening
        let fresh = root.join("fresh");
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let data = DataFolder::new(&fresh);
        let mut store = crate::store::Store::open(&data, false).unwrap();
        store.set_setting("", "a_test", "1", 1);
        assert_eq!(mode(&fresh), 0o700);
        for file in files(&fresh) {
            assert_eq!(mode(&file), 0o600, "{} (the log SQLite made takes the database's mode)", file.display());
        }
        drop(store);
        // An install from before: the folder and its files as they were made (0755, 0644), at its next start
        let before = root.join("before");
        std::fs::create_dir_all(&before).unwrap();
        let db = db::Db::open_unfolded(&before.join("huragok.db"), "0.8.0-dev").unwrap();
        db.conn().execute("INSERT INTO meta (key, value) VALUES ('a_test', '1')", []).unwrap();
        drop(db);
        std::fs::set_permissions(&before, std::fs::Permissions::from_mode(0o755)).unwrap();
        for file in files(&before) {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        drop(crate::store::Store::open(&DataFolder::new(&before), false).unwrap());
        assert_eq!(mode(&before), 0o700);
        for file in files(&before) {
            assert_eq!(mode(&file), 0o600, "{}", file.display());
        }
        // A folder that isn't there is left so: nothing made
        let missing = root.join("missing");
        DataFolder::new(&missing).make_private().unwrap();
        assert!(!missing.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The audit of 7 December 2026, H3: on Windows a data folder outside the user's own folders (a portable copy, one
    /// moved to another drive) took its drive's access list, which lets every account on the PC read and change the
    /// database with the bot's token in it. Its first opening makes it this user's and SYSTEM's alone, the database in
    /// it too; an export written elsewhere is theirs alone as it's made. Read back with Windows' own `icacls`. Only
    /// this test's own folders, under the temporary folder, every account let in first as a drive's root does.
    #[cfg(windows)]
    #[test]
    fn on_windows_a_data_folder_anywhere_and_an_export_are_only_this_users_and_systems() {
        let icacls = |path: &Path| String::from_utf8_lossy(&std::process::Command::new("icacls").arg(path).output().unwrap().stdout).into_owned();
        let root = std::env::temp_dir().join(format!("huragok-private-acl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let open = std::process::Command::new("icacls").arg(&root).args(["/grant", "*S-1-5-11:(OI)(CI)M"]).output().unwrap();
        assert!(open.status.success());
        let folder = root.join("portable").join("huragok-data");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(icacls(&folder).contains("Authenticated Users:(I)(OI)(CI)(M)"), "every account let in, as on another drive: {}", icacls(&folder));
        let data = DataFolder::new(&folder);
        let mut store = crate::store::Store::open(&data, false).unwrap();
        store.set_setting("", "a_test", "1", 1);
        for path in [folder.clone(), data.database()] {
            let said = icacls(&path);
            assert!(!said.contains("Authenticated Users") && !said.contains("BUILTIN\\Users") && said.contains("NT AUTHORITY\\SYSTEM:"), "{said}");
        }
        assert!(!icacls(&folder).contains("(I)"), "nothing inherited from above: {}", icacls(&folder));
        drop(store);
        // Opened again: it's still the host's, and reads
        drop(crate::store::Store::open(&data, false).unwrap());
        // An export written outside it
        let export = root.join("huragok-export.db.zst");
        drop(create_private(&export).unwrap());
        let said = icacls(&export);
        assert!(!said.contains("Authenticated Users") && !said.contains("(I)") && said.contains("NT AUTHORITY\\SYSTEM:(F)"), "{said}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The audit of 7 December 2026, I9: no home folder to be found, the default data folder came out relative to the
    /// folder a command ran in, and a second Huragok was made there. A default that isn't a whole path is refused,
    /// saying how to put it right; the account's own home is always a whole path.
    #[test]
    fn a_data_folder_that_would_be_guessed_is_refused_and_the_accounts_home_is_whole() {
        let why = unplaced(Path::new(".local/share/huragok")).expect("refused");
        assert!(why.contains("set HOME, or name the data folder with --data"), "{why}");
        assert_eq!(unplaced(&std::env::temp_dir().join("huragok")), None);
        assert!(account_home().is_some_and(|home| home.is_absolute()), "this account has a home");
    }

    /// The startup log past its most is cut back at a line's end, whatever character its middle byte falls in; with no
    /// line's end past the middle, at a character's start (audit 2026-12-07, B6).
    #[test]
    fn the_startup_log_is_cut_back_whatever_character_its_middle_falls_in() {
        let root = std::env::temp_dir().join(format!("huragok-startup-cut-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let data = DataFolder::new(&root);
        // 300,001 bytes and no line's end: its middle, byte 150,000, is inside an é
        std::fs::write(data.startup_log(), format!("a{}", "é".repeat(150_000))).unwrap();
        let noted = std::panic::catch_unwind(|| data.note_startup("HRGK a line"));
        assert!(noted.is_ok(), "note_startup panicked");
        let text = std::fs::read_to_string(data.startup_log()).expect("still text");
        assert!(text.len() < 160_000 && text.starts_with('é') && text.ends_with("HRGK a line\n"), "{}", text.len());
        // Lines: cut after the first line's end past the middle, the newest kept whole
        let lines: String = (0..30_000).map(|n| format!("{n:05} vérifié\n")).collect();
        std::fs::write(data.startup_log(), &lines).unwrap();
        data.note_startup("HRGK another");
        let text = std::fs::read_to_string(data.startup_log()).unwrap();
        let first = text.lines().next().unwrap();
        assert!(first.ends_with(" vérifié") && first.len() == "00000 vérifié".len(), "a whole line first: {first}");
        assert!(text.contains("29999 vérifié\n") && text.ends_with("HRGK another\n") && text.len() < lines.len() / 2 + 100);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_hash_never_changes() {
        assert_eq!(fnv(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
    }

    /// A socket's path holds 103 bytes at most on macOS (104 with its end), 107 on Linux: the connection's is named by
    /// the data folder's hash, never its path, so a long home or data folder (a space in it, as Application Support
    /// has) never makes it too long.
    #[cfg(unix)]
    #[test]
    fn the_connections_path_fits_the_systems_limit_whatever_the_data_folder() {
        let long = std::env::temp_dir().join("Library").join("Application Support").join("x".repeat(120)).join("Huragok");
        let limit = if cfg!(target_os = "macos") { 104 } else { 108 };
        for data in [DataFolder::new(&long), DataFolder::new(&default_data())] {
            let path = data.connection();
            assert!(path.len() < limit, "{} bytes: {path}", path.len());
            assert!(data.connections().iter().all(|path| path.len() < limit), "{:?}", data.connections());
        }
    }

    /// macOS: the socket's folder is in the user's own temporary folder as the system names it, the folder a signed-in
    /// session's `TMPDIR` is, so a command over SSH (no `TMPDIR`) finds the Huragok a session or launchd started. Only
    /// GitHub's Mac runs it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_socket_folder_is_the_users_own_whatever_tmpdir_says() {
        let user = mac_user_temp().expect("getconf DARWIN_USER_TEMP_DIR names a folder");
        let uid = rustix::process::getuid().as_raw();
        assert_eq!(temporary_folder(), *user);
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            assert_eq!(socket_folder(), user.join(format!("huragok-{uid}")));
        }
        // A session's own TMPDIR is that folder (one set to another on purpose is left alone)
        if let Some(tmpdir) = env_path("TMPDIR").filter(|tmpdir| plain(tmpdir).starts_with("/private/var/folders")) {
            assert_eq!(plain(&tmpdir), plain(user), "a signed-in session's TMPDIR is that folder");
        }
    }

    /// macOS's disk ignores case by default, and a path named in another case is the same folder: [`plain`] names it as
    /// the disk does (macOS's own `realpath`), so two Huragoks never take one servers folder for two (the Python
    /// version's find on the first real Mac, 29 November 2026: its paths compared case and all). Only GitHub's Mac
    /// runs it; a disk that keeps case apart (made so on purpose) is said and skipped.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_named_in_another_case_is_the_same_place_on_a_mac() {
        let root = std::env::temp_dir().join(format!("huragok-case-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ZqServers")).unwrap();
        let other = root.join("zqservers");
        if !other.is_dir() {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "skipped: this disk keeps case apart");
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        let (named, shown) = (plain(&other), plain(&root.join("ZqServers")));
        let _ = std::fs::remove_dir_all(&root);
        assert!(same_place(&named, &shown), "{} and {}", named.display(), shown.display());
        assert!(named.ends_with("ZqServers"), "named as the disk has it: {}", named.display());
    }
}
