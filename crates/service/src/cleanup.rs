//! Clean up (X8): everything Huragok made and no longer needs, each with its size, offered to the host; **nothing is
//! ever deleted by itself**, and only what the host picks goes. What's offered:
//!
//! - **The previous version of the program** kept beside it (`huragok.exe.old`, E6: one previous version, to go back
//!   to), and a new version's copy an install left half done (`.new`). On the Mac the app is put in whole, so the one
//!   before is a whole app beside it (`Huragok.app.old`), offered and taken away whole.
//! - **The console spool** (`consoles/server-<id>.log`) of a server that isn't running now: its output is in the
//!   database already (05), and the spool is emptied as the server next starts anyway. A running server's is never
//!   offered: the server is writing it.
//! - **Temporary files** in the data folder: an export or an import Huragok was making when it stopped, a file being
//!   written (`*.part`, `*.tmp`).
//! - **Exports** left in the data folder (`huragok-export-*.db.zst`): they may hold secrets.
//! - **Reports** written for sending (`huragok-report-*.txt`, `selftest-*.txt`).
//! - **Copies of the database** made before an update (`huragok.db.before-<version>`, 05 rule 9: made as a version's
//!   migration raises its schema, for a put-back of it to bring back), never while this version is unproven (as the
//!   previous program); the takeover's (`huragok.db.before-takeover-<when>`); and **a database set aside** as a version
//!   that had raised its schema was put back (`huragok.db.after-<version>`: what it wrote while it was tried).
//! - **What the takeover from the Python Huragok left beside the database** (D25, D49), besides its copy above: the
//!   Python export a merge kept whole (`huragok.db.python-export-<when>`, merged in already; **it holds secrets**, the
//!   bot's token and the stand-in key, and the offer says so), a merged database an undo set aside
//!   (`huragok.db.merge-undone-<when>`), and the logs found where the export was put in place
//!   (`huragok.db-wal.orphan`, `-shm.orphan`, `-journal.orphan`: no database reads them). None of it, the copy
//!   included, while a takeover or its undo is under way (its journal is there: it reads its own files then), nor in
//!   the week before the takeover is proven, while going back to the Python Huragok is still on the cards (as the
//!   Python folder and the webhook addresses wait for it).
//! - **The Python Huragok's folder, about a week after the takeover** (D25: `meta.took_over_from`, written as Rust takes
//!   over a Python install): never removed, only **archived**: moved into an `archive` folder beside it, with a note
//!   saying what it is and how to go back. With its servers folder inside it (the Python version's own `SERVERS`),
//!   everything but that folder moves, and the servers stay where they run (D49; the audit of 7 December 2026, B9). A
//!   takeover in place (a portable install made in the Python folder) archived it there already: not offered.
//! - **The Python bot's webhook addresses** (D16: the `discord_webhook:*` secrets, which came over so going back to the
//!   Python Huragok keeps working; the Rust bot never uses them). Offered once the takeover is proven, a week after it,
//!   and before that (or with no takeover recorded) with a confirm of their own ([`Item::confirm`]).
//!
//! The database, its lock, the startup log and the pointer to moved data are Huragok's working files: never offered.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use jiff::tz::TimeZone;

use crate::places::{CONSOLES, DataFolder};

/// How long after the takeover the Python folder is offered for archiving (D25: "after about a week running well").
pub const ARCHIVE_AFTER: i64 = 7 * 86_400;

/// The Python install Huragok took over (D25), as `meta.took_over_from` says: its folder and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TookOver {
    /// The Python Huragok's folder.
    pub folder: PathBuf,
    /// When it was taken over, seconds since 1970.
    pub at: i64,
    /// The servers folder the takeover went on using, where the Python Huragok's was (`servers_folder`): inside the
    /// Python folder (the Python version's own `SERVERS`), archiving the folder would move the running servers, so
    /// it isn't offered.
    pub servers_folder: Option<PathBuf>,
    /// Taken over in place (a portable install made in the Python Huragok's own folder): its files were archived in
    /// that folder as the takeover's last step, so there's nothing left to archive here.
    pub in_place: bool,
    /// Taken over in place: the archive in that folder, and what it left in place for now (the folders the servers the
    /// Python Huragok started still wrote their console into), offered for the archive once none of them runs.
    pub archive: Option<PathBuf>,
    /// As above.
    pub left: Vec<String>,
}

impl TookOver {
    /// From `meta.took_over_from`'s value: JSON with the folder (`folder`, `path` or `from`) and when (`at`, `time` or
    /// `when` in seconds since 1970, or `date` as `YYYY-MM-DD`). `None` when it doesn't say both.
    pub fn read(value: &str) -> Option<TookOver> {
        let json: serde_json::Value = serde_json::from_str(value).ok()?;
        let folder = ["folder", "path", "from"].iter().find_map(|k| json.get(*k).and_then(serde_json::Value::as_str)).filter(|f| !f.trim().is_empty())?;
        let seconds = ["at", "time", "when"].iter().find_map(|k| json.get(*k).and_then(serde_json::Value::as_i64));
        let dated = || {
            let day = json.get("date")?.as_str()?.trim().get(..10)?.to_owned();
            format!("{day}T00:00:00Z").parse::<jiff::Timestamp>().ok().map(|t| t.as_second())
        };
        let servers_folder = json.get("servers_folder").and_then(serde_json::Value::as_str).filter(|f| !f.trim().is_empty()).map(PathBuf::from);
        let in_place = json.get("in_place").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let archive = json.get("archive").and_then(serde_json::Value::as_str).filter(|a| !a.trim().is_empty()).map(PathBuf::from);
        let left = json.get("left").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(|name| name.as_str().map(str::to_string)).collect();
        Some(TookOver { folder: PathBuf::from(folder), at: seconds.or_else(dated)?, servers_folder, in_place, archive, left })
    }
}

/// One thing Huragok made that it no longer needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// What names it for removing (`old-program`, `console:3`, `file:<name>`).
    pub key: String,
    /// What it is, in a few words.
    pub what: String,
    /// Where it is.
    pub path: String,
    /// Its size, in bytes.
    pub bytes: u64,
    /// Archived (moved aside, never deleted) rather than removed.
    #[serde(default)]
    pub archived: bool,
    /// A question of its own, asked before it goes (empty: none beyond the usual): removing it now may cost something.
    #[serde(default)]
    pub confirm: String,
}

/// How one removal went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    /// The item.
    pub item: Item,
    /// Removed (else `why` says why not).
    pub ok: bool,
    /// Why not.
    pub why: String,
    /// Where it went, when it was archived.
    #[serde(default)]
    pub to: String,
}

/// What clean-up looks at: the data folder, the program (`None`: no program to look beside), the servers by id and
/// name, and those running now (their spools are never offered).
pub struct Looking<'a> {
    /// The data folder.
    pub data: &'a DataFolder,
    /// The program running (its `.old` and `.new` beside it).
    pub program: Option<&'a Path>,
    /// Every server known, by id, with its name.
    pub servers: &'a [(i64, String)],
    /// The servers running now, by id.
    pub running: &'a HashSet<i64>,
    /// The Python install taken over, if one was (D25).
    pub took_over: Option<TookOver>,
    /// This version hasn't proven itself yet (D25): the previous one is kept to go back to, never offered.
    pub unproven: bool,
    /// The Python bot's webhook addresses kept as secrets (D16): how many, and their bytes.
    pub webhooks: (u64, u64),
    /// Now, seconds since 1970.
    pub now: i64,
    /// This computer's time zone: the days it says are the host's own.
    pub zone: TimeZone,
}

/// What names the webhook addresses for removing; the service removes them from its `secrets`.
pub const WEBHOOKS: &str = "webhooks";

/// How many webhook addresses the `secrets` hold, and their bytes (D16), as SQL.
pub const WEBHOOK_SECRETS: &str = "SELECT COUNT(*), COALESCE(SUM(length(value)), 0) FROM secrets WHERE name LIKE 'discord\\_webhook:%' ESCAPE '\\'";

/// The webhook addresses as Clean up offers them (D16), when there are any: without a question of their own once the
/// takeover is a week old (proven), with one before that or when no takeover is recorded.
fn webhooks(looking: &Looking<'_>) -> Option<Item> {
    let (count, bytes) = looking.webhooks;
    if count == 0 {
        return None;
    }
    let proven = looking.took_over.as_ref().is_some_and(|took| looking.now - took.at >= ARCHIVE_AFTER);
    let confirm = if proven {
        String::new()
    } else if looking.took_over.is_some() {
        "The takeover isn't a week old yet, so it isn't proven: going back to the Python Huragok needs its bot's webhook \
         addresses. Remove them anyway?"
            .into()
    } else {
        "Going back to the Python Huragok would need its bot's webhook addresses (this Huragok never uses them). Remove \
         them anyway?"
            .into()
    };
    let what = if count == 1 { "1 address".to_owned() } else { format!("{count} addresses") };
    Some(Item {
        key: WEBHOOKS.into(),
        what: format!("the Python bot's webhook addresses ({what}), kept as secrets for going back to it; the bot here never uses them"),
        path: "the database's secrets".into(),
        bytes,
        archived: false,
        confirm,
    })
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// An entry's size: a folder's everything in it, a file's own (a folder's own size, 4096 on Linux, never counted).
fn entry_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => folder_size(path),
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    }
}

/// A folder's size, everything in it (links not followed).
fn folder_size(folder: &Path) -> u64 {
    let mut total = 0;
    let mut left = vec![folder.to_path_buf()];
    while let Some(at) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => left.push(entry.path()),
                Ok(kind) if kind.is_file() => total += entry.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// Where the Python folder is archived: `archive/<its name>` beside it (`-2`, `-3`… when that's taken).
fn archive_place(folder: &Path) -> PathBuf {
    let parent = folder.parent().unwrap_or(Path::new("."));
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "python-huragok".into());
    let archive = parent.join("archive");
    let mut place = archive.join(&name);
    let mut n = 2;
    while place.exists() {
        place = archive.join(format!("{name}-{n}"));
        n += 1;
    }
    place
}

/// The entries of `folder` (by their name there) that the servers in `servers` use by their `dedicated.toml`: what its
/// `game`, `content`, `data` and `bans` name (with the `.lock` the program keeps beside a file it writes),
/// `[workshop] steamcmd`, and each `[[server]]`'s `playlist` and `playlists`, wherever they lead into `folder`
/// outside the servers folder itself. The Python version's own layout puts some there: its game files in `game`
/// beside `SERVERS` (`game = "../../game"`, the Python version's `I` and `repair`) and a ban list shared at the top
/// (`bans = "../../bans.json"`). Archiving one would take it from under the running servers: the switch's rehearsal
/// (2026-12-23) archived the shared `bans.json` as a server read it, which then wrote a new one holding none of its
/// bans, and on Linux and macOS `game` would have gone too (Windows refused only because its maps were open).
/// Read by its path as written, never through a link, so a `game` that's a link into MCC's folder is still `game`;
/// only the folders above it are looked up when its words aren't `folder`'s (a short 8.3 name, a link on the way:
/// [`names_inside`]).
pub fn used_by_servers(folder: &Path, servers: &Path) -> Vec<String> {
    let folder = crate::places::plain(folder);
    let servers_at = crate::places::plain(servers);
    // Each said by its name as it is there (a path may be written in other letters' case on Windows)
    let there: Vec<String> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    let as_there = |name: String| there.iter().find(|real| same_name(real, &name)).cloned().unwrap_or(name);
    let mut used: Vec<String> = Vec::new();
    for server in crate::folders::server_folders(servers) {
        let Ok(text) = std::fs::read_to_string(server.join(crate::folders::CONFIG)) else { continue };
        let Ok(table) = text.trim_start_matches('\u{feff}').parse::<toml::Table>() else { continue };
        let text_of = |value: Option<&toml::Value>| value.and_then(toml::Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let mut named: Vec<(String, bool)> = Vec::new();
        for (key, default, file) in [("game", "game", false), ("content", "content", false), ("data", "data", false), ("bans", "bans.json", true)] {
            named.push((text_of(table.get(key)).unwrap_or_else(|| default.to_string()), file));
        }
        if let Some(steamcmd) = text_of(table.get("workshop").and_then(|workshop| workshop.get("steamcmd"))) {
            named.push((steamcmd, false));
        }
        for block in table.get("server").and_then(toml::Value::as_array).into_iter().flatten() {
            named.extend(text_of(block.get("playlist")).map(|playlist| (playlist, false)));
            for playlist in block.get("playlists").and_then(toml::Value::as_array).into_iter().flatten() {
                named.extend(text_of(Some(playlist)).map(|playlist| (playlist, false)));
            }
        }
        for (path, file) in named {
            let path = Path::new(&path);
            let at = lexical(&if path.is_absolute() { path.to_path_buf() } else { server.join(path) });
            if names_inside(&at, &servers_at).is_some() {
                continue;
            }
            let Some(inside) = names_inside(&at, &folder) else { continue };
            let Some(top) = inside.first().cloned().map(&as_there) else { continue };
            // The program keeps a lock beside the file it writes (`bans.json.lock`), when that file is at the top
            let lock = (file && inside.len() == 1).then(|| as_there(format!("{top}.lock")));
            for name in std::iter::once(top).chain(lock) {
                if !used.iter().any(|known| same_name(known, &name)) {
                    used.push(name);
                }
            }
        }
    }
    used.sort_by_key(|name| name.to_lowercase());
    used
}

/// A path made absolute and its `.` and `..` worked out by its words alone, never through a link.
fn lexical(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    let text = out.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => out,
    }
}

/// Two names in one folder are one entry: on Windows whatever their letters' case.
fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

/// The names below `folder` that lead to `path`, when it's inside it (or is it: none), by each name ([`same_name`]).
fn within(path: &Path, folder: &Path) -> Option<Vec<String>> {
    let words = |path: &Path| path.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let (path, folder) = (words(path), words(folder));
    let same = path.len() >= folder.len() && path.iter().zip(&folder).all(|(a, b)| same_name(a, b));
    same.then(|| path[folder.len()..].to_vec())
}

/// The names below `folder` (made plain: `places::plain`) that lead to `path` (as written, `.` and `..` worked out):
/// by its words first; when they aren't `folder`'s, by the nearest folder above it that is `folder` once made plain.
/// A dedicated.toml may name the same folder by other words: its short 8.3 form (`C:\Users\ZQTEST~1\…`, as GitHub's
/// Windows runner's `TEMP` is, 25 December 2026, while `plain` gives the long one), or through a link on the way
/// (macOS's `/var` is `/private/var`). Only what's above is looked up, never the names below it: a `game` that's a link
/// is still `game`.
fn names_inside(path: &Path, folder: &Path) -> Option<Vec<String>> {
    if let Some(names) = within(path, folder) {
        return Some(names);
    }
    path.ancestors()
        .find(|above| within(&crate::places::plain(above), folder).is_some_and(|rest| rest.is_empty()))
        .and_then(|above| within(path, above))
}

/// Moves every entry of `folder` into `archive` (made if need be) but those `keep` says stay: the names moved, and the
/// ones that couldn't be (each with why), which stay where they are. Nothing is deleted, nothing is put over something
/// already in the archive (a name taken there stays in `folder`, said), and links are moved as the links they are.
pub fn archive_entries(folder: &Path, archive: &Path, keep: &dyn Fn(&str) -> bool) -> std::io::Result<(Vec<String>, Vec<String>)> {
    std::fs::create_dir_all(archive)?;
    let mut names: Vec<String> = std::fs::read_dir(folder)?.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let archive_name = archive.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let (mut moved, mut left) = (Vec::new(), Vec::new());
    for name in names {
        if keep(&name) || name == archive_name {
            continue;
        }
        let to = archive.join(&name);
        if std::fs::symlink_metadata(&to).is_ok() {
            left.push(format!("{name} (the archive has one of that name already)"));
            continue;
        }
        match std::fs::rename(folder.join(&name), &to) {
            Ok(()) => moved.push(name),
            Err(error) => left.push(format!("{name} ({error})")),
        }
    }
    Ok((moved, left))
}

/// The Python folder moved into its archive, with a note on what it is and how to go back. Nothing is deleted. With
/// the servers folder inside it (the Python version's own `SERVERS`, the live installs' layout), everything but that
/// folder goes, and it stays where it is with its servers running (D49: "archiving the Python folder leaves `SERVERS` in
/// place"; the audit of 7 December 2026, B9: it was never offered).
fn archive(folder: &Path, took_over: i64, servers: Option<&Path>, zone: &TimeZone) -> std::io::Result<PathBuf> {
    let place = archive_place(folder);
    if let Some(parent) = place.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let inside = servers.and_then(|servers| crate::places::plain(servers).strip_prefix(crate::places::plain(folder)).ok().map(Path::to_path_buf));
    let top = inside.as_ref().and_then(|inside| inside.components().next()).map(|part| part.as_os_str().to_string_lossy().into_owned());
    // What the servers use in it (its game files, a ban list shared at its top) stays with them, as the servers folder does
    let used = servers.map(|servers| used_by_servers(folder, servers)).unwrap_or_default();
    let whole = top.is_none() && used.is_empty();
    let left = if whole {
        std::fs::rename(folder, &place)?;
        Vec::new()
    } else {
        let (_, left) = archive_entries(folder, &place, &|name| top.as_deref().is_some_and(|top| same_name(top, name)) || used.iter().any(|kept| same_name(kept, name)))?;
        left
    };
    let when = day(took_over, zone);
    let mut stayed = match &top {
        None => String::new(),
        Some(top) => format!(
            "\nIts servers folder ({top}) stayed where it is, in {}, with the servers the Rust Huragok runs.\n",
            folder.display()
        ),
    };
    if !used.is_empty() {
        stayed.push_str(&format!(
            "{}What the servers use there ({}) stayed with them, in {}.\n",
            if stayed.is_empty() { "\n" } else { "" },
            used.join(", "),
            folder.display()
        ));
    }
    let not_moved = if left.is_empty() { String::new() } else { format!("\nLeft where they were (they couldn't be moved): {}\n", left.join(", ")) };
    let back = if whole {
        "move this folder back to where it was".to_string()
    } else {
        format!("move everything in this folder back into {} (leave this note)", folder.display())
    };
    let note = format!(
        "This is the Python Huragok's folder, archived by the Rust Huragok's Clean up.\n\n\
         The Rust Huragok took it over on {when}: it brought its database across and has run the servers since.\n\
         Nothing in it was deleted. It was moved here from {}.\n{stayed}{not_moved}\n\
         To go back to the Python Huragok: stop the Rust Huragok (huragok stop), {back},\n\
         and start the Python Huragok as before.\n",
        folder.display()
    );
    // Kept in the folder for good: never naming this computer or its account (`%USERPROFILE%` reads in File Explorer)
    std::fs::write(place.join("ARCHIVED-BY-HURAGOK.txt"), crate::scrub::kept(&note, &[]))?;
    Ok(place)
}

fn beside(program: &Path, ending: &str) -> PathBuf {
    let mut name = program.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    program.with_file_name(name)
}

/// A data folder file's kind, by its name: (what it is), or `None` for one of Huragok's working files or someone
/// else's.
fn file_kind(name: &str) -> Option<&'static str> {
    if name.starts_with("huragok-export-") && name.ends_with(crate::transfer::ENDING) {
        return Some("an export left here (it may hold secrets)");
    }
    if name.starts_with("huragok-report-") && name.ends_with(".txt") {
        return Some("a report written for sending");
    }
    if name.starts_with("selftest-") && name.ends_with(".txt") {
        return Some("a self-test's report");
    }
    let database = crate::places::DATABASE;
    if name.starts_with(&format!("{database}.python-export-")) {
        return Some(
            "the Python Huragok's export, kept whole by the takeover that merged it into this database (all but its \
             history, which only it and the Python folder keep); it holds secrets: the Python bot's token and the \
             stand-in key",
        );
    }
    if name.starts_with(&format!("{database}.merge-undone-")) {
        return Some("a database a takeover's merge had made, set aside as that takeover was undone");
    }
    if name.starts_with(&format!("{database}.before-takeover-")) {
        return Some("a copy of this Huragok's database kept as a takeover began");
    }
    if TAKEOVER_ORPHANS.iter().any(|ending| name == format!("{database}{ending}")) {
        return Some("a database's log left where the takeover put the Python export in place: no database reads it");
    }
    if name.starts_with(&format!("{database}.before-")) {
        return Some("a copy of the database made before an update");
    }
    if name.starts_with(&format!("{}.after-", crate::places::DATABASE)) {
        return Some("a database set aside as the version that had raised its schema was put back: what it wrote while it was tried");
    }
    if (name.starts_with("import-") && name.ends_with(".db")) || (name.starts_with('.') && name.ends_with(".making")) {
        return Some("an export or import Huragok was making when it stopped");
    }
    if name.ends_with(".part") || name.ends_with(".tmp") {
        return Some("a file Huragok was writing when it stopped");
    }
    None
}

/// The logs the takeover renames aside where it puts the Python export in place as the database (`takeover::steps`).
const TAKEOVER_ORPHANS: [&str; 3] = ["-wal.orphan", "-shm.orphan", "-journal.orphan"];

/// What a takeover from the Python Huragok left beside the database: its copy of this Huragok's database (and its
/// log), the Python export a merge kept, a merged database an undo set aside, the logs it found in the way. Never
/// offered while a takeover or its undo is under way (it reads them), nor before the takeover is proven.
fn is_takeover_leftover(name: &str) -> bool {
    let database = crate::places::DATABASE;
    ["before-takeover-", "python-export-", "merge-undone-"].iter().any(|kind| name.starts_with(&format!("{database}.{kind}")))
        || TAKEOVER_ORPHANS.iter().any(|ending| name == format!("{database}{ending}"))
}

/// A copy of the database kept before a version's migration (05 rule 9), not the takeover's.
fn is_update_copy(name: &str) -> bool {
    let database = crate::places::DATABASE;
    name.starts_with(&format!("{database}.before-")) && !name.starts_with(&format!("{database}.before-takeover-"))
}

/// Everything there is to clean up now, biggest first.
pub fn look(looking: &Looking<'_>) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(program) = looking.program {
        for (ending, key, what) in [
            (".old", "old-program", "the previous version of Huragok, kept to go back to"),
            (".new", "new-program", "a new version's copy an install left half done"),
            (".failed", "failed-program", "a new version that didn't start and was put back"),
        ] {
            if ending == ".old" && looking.unproven {
                continue; // kept until this version has proven itself
            }
            let path = beside(program, ending);
            if path.is_file() {
                items.push(Item { key: key.into(), what: what.into(), bytes: size(&path), path: path.display().to_string(), ..Item::default() });
            }
            // The Mac's app, put in whole: the one before kept whole beside it (`Huragok.app.old`), and so on
            let app = updates::swap::app_of(&updates::swap::real(program)).map(|app| beside(&app, ending)).filter(|app| app.is_dir());
            if let Some(app) = app {
                let key = key.replace("-program", "-app");
                items.push(Item { key, what: what.replace("version of Huragok", "version of Huragok's app"), bytes: entry_size(&app), path: app.display().to_string(), ..Item::default() });
            }
        }
    }
    // The console spool: a server not running now (its output is in the database), or one that's gone
    if let Ok(entries) = std::fs::read_dir(looking.data.root().join(CONSOLES)) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_prefix("server-").and_then(|n| n.strip_suffix(".log")).and_then(|n| n.parse::<i64>().ok()) else { continue };
            if looking.running.contains(&id) || !path.is_file() {
                continue;
            }
            let what = match looking.servers.iter().find(|(known, _)| *known == id) {
                Some((_, server)) => format!("{server}'s console log from its last run (its output is in the database)"),
                None => "the console log of a server that's gone".to_owned(),
            };
            items.push(Item { key: format!("console:{id}"), what, bytes: size(&path), path: path.display().to_string(), ..Item::default() });
        }
    }
    // A takeover under way, or not a week old (not proven: going back is still on the cards), holds what it left
    let taking_over = crate::handover::in_progress(looking.data)
        || looking.took_over.as_ref().is_some_and(|took| looking.now - took.at < ARCHIVE_AFTER);
    if let Ok(entries) = std::fs::read_dir(looking.data.root()) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_file() {
                continue;
            }
            if looking.unproven && is_update_copy(&name) {
                continue; // what putting this version back brings back: kept until it has proven itself, as the previous program is
            }
            if taking_over && is_takeover_leftover(&name) {
                continue; // held while a takeover is under way or unproven
            }
            if let Some(what) = file_kind(&name) {
                items.push(Item { key: format!("file:{name}"), what: what.into(), bytes: size(&path), path: path.display().to_string(), ..Item::default() });
            }
        }
    }
    // The Python Huragok's folder, about a week after the takeover: archived, never deleted (D25). With the servers
    // inside it (the Python version's own SERVERS), everything but that folder, which stays where it is with its
    // servers running (D49; B9). Taken over in place, it was archived in its own folder already
    if let Some(took) = &looking.took_over
        && looking.now - took.at >= ARCHIVE_AFTER
        && !took.in_place
        && took.folder.is_dir()
    {
        let when = day(took.at, &looking.zone);
        let servers_inside = took.servers_folder.as_ref().filter(|servers| crate::places::plain(servers).starts_with(crate::places::plain(&took.folder)));
        let used = took.servers_folder.as_ref().map(|servers| used_by_servers(&took.folder, servers)).unwrap_or_default();
        let used_bytes: u64 = used.iter().map(|name| entry_size(&took.folder.join(name))).sum();
        let and_used = if used.is_empty() { String::new() } else { format!(" and what its servers use there ({})", used.join(", ")) };
        let (what, bytes) = match servers_inside {
            Some(servers) => (
                format!(
                    "the Python Huragok's folder, taken over on {when}: everything in it moved into an archive folder beside it, never deleted, but its servers folder ({}){and_used}, which stays where it is with the servers running",
                    servers.display()
                ),
                folder_size(&took.folder).saturating_sub(folder_size(servers)).saturating_sub(used_bytes),
            ),
            None if !used.is_empty() => (
                format!("the Python Huragok's folder, taken over on {when}: everything in it moved into an archive folder beside it, never deleted, but what its servers use there ({}), which stays where it is", used.join(", ")),
                folder_size(&took.folder).saturating_sub(used_bytes),
            ),
            None => (format!("the Python Huragok's folder, taken over on {when}: moved into an archive folder beside it, never deleted"), folder_size(&took.folder)),
        };
        items.push(Item { key: "archive-python".into(), what, path: took.folder.display().to_string(), bytes, archived: true, confirm: String::new() });
    }
    // Taken over in place: what its archive left in place while the servers the Python Huragok started still wrote
    // their console there, once none of those processes runs
    if let Some(took) = &looking.took_over
        && let Some(archive) = took.archive.as_ref().filter(|archive| archive.is_dir())
    {
        let left: Vec<&String> = took.left.iter().filter(|name| took.folder.join(name.as_str()).exists()).collect();
        if !left.is_empty() && python_started_running(&took.folder).is_empty() {
            let names: Vec<String> = left.iter().map(|name| name.to_string()).collect();
            items.push(Item {
                key: ARCHIVE_REST.into(),
                what: format!(
                    "the rest of the Python Huragok's files in its folder ({}), left there while the servers it started wrote into them: moved into its archive ({}), never deleted",
                    names.join(", "),
                    archive.display()
                ),
                path: took.folder.display().to_string(),
                bytes: left.iter().map(|name| entry_size(&took.folder.join(name.as_str()))).sum(),
                archived: true,
                confirm: String::new(),
            });
        }
    }
    items.extend(webhooks(looking));
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.key.cmp(&b.key)));
    items
}

/// A day as Clean up says it: `2026-12-02`, this computer's own (`zone`): the host reads it in their own day (a
/// takeover's archive was named by the UTC day, the next one, in the hands-on takeover test of 24 December 2026).
fn day(at: i64, zone: &TimeZone) -> String {
    jiff::Timestamp::from_second(at).map(|t| t.to_zoned_datetime(zone.clone()).strftime("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// What Clean up holds for now, each in a sentence saying until when: what [`look`] leaves out today and offers later.
/// "Nothing to clean up" said alone while the Python Huragok's `records` and `logs` waited for its servers was untrue
/// (the switch's rehearsal, 2026-12-23). A running server's console spool isn't held but in use: never said.
pub fn held(looking: &Looking<'_>) -> Vec<String> {
    const RUN_WELL: &str = "until this version has run well for a couple of minutes";
    let mut held = Vec::new();
    let files: Vec<String> = std::fs::read_dir(looking.data.root())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    if looking.unproven {
        if let Some(old) = looking.program.and_then(updates::swap::kept) {
            held.push(format!("the previous version of Huragok ({}), kept to go back to {RUN_WELL}", old.display()));
        }
        let copies = files.iter().filter(|name| is_update_copy(name)).count();
        if copies > 0 {
            let what = if copies == 1 { "a copy of the database".to_owned() } else { format!("{copies} copies of the database") };
            held.push(format!("{what} made before an update, kept {RUN_WELL}"));
        }
    }
    let young = looking.took_over.as_ref().filter(|took| looking.now - took.at < ARCHIVE_AFTER);
    let leftovers: Vec<&str> = files.iter().filter(|name| is_takeover_leftover(name)).map(String::as_str).collect();
    if !leftovers.is_empty() {
        if crate::handover::in_progress(looking.data) {
            held.push(format!("what the takeover left beside the database ({}), kept while a takeover or its undo is under way", leftovers.join(", ")));
        } else if let Some(took) = young {
            held.push(format!(
                "what the takeover left beside the database ({}), kept until {}, a week after the takeover, while going back to the Python Huragok is still on the cards",
                leftovers.join(", "),
                day(took.at + ARCHIVE_AFTER, &looking.zone)
            ));
        }
    }
    if let Some(took) = young.filter(|took| !took.in_place && took.folder.is_dir()) {
        held.push(format!(
            "the Python Huragok's folder ({}), offered for its archive from {}, a week after the takeover",
            took.folder.display(),
            day(took.at + ARCHIVE_AFTER, &looking.zone)
        ));
    }
    if let Some(took) = &looking.took_over
        && let Some(archive) = took.archive.as_ref().filter(|archive| archive.is_dir())
    {
        let left: Vec<&str> = took.left.iter().filter(|name| took.folder.join(name.as_str()).exists()).map(String::as_str).collect();
        let running = python_started_running(&took.folder);
        if !left.is_empty() && !running.is_empty() {
            held.push(format!(
                "the rest of the Python Huragok's files in its folder ({}), kept while the servers it started still run and write their console there ({}): offered for its archive ({}) once each has started again",
                left.join(", "),
                running.join(", "),
                archive.display()
            ));
        }
    }
    held
}

/// What cleaning these up does, for its question: what's removed is gone for good, what's archived is only moved into
/// an archive folder. "Removed ones are gone for good" over an archive alone was untrue (the switch's rehearsal,
/// 2026-12-23).
pub fn what_goes(removed: usize, archived: usize) -> &'static str {
    match (removed, archived) {
        (_, 0) => "It's gone for good",
        (0, 1) => "Nothing is deleted: it's only moved into an archive folder",
        (0, _) => "Nothing is deleted: they're only moved into an archive folder",
        _ => "What's archived is only moved into an archive folder, never deleted; the rest is gone for good",
    }
}

/// What an archive did, in a sentence: the Python Huragok's files moved from its folder into the archive folder named,
/// nothing deleted (it read "Archived <folder> to <its own subfolder>" for a takeover in place's rest).
pub fn archived_said(removed: &Removed) -> String {
    let what = if removed.item.key == ARCHIVE_REST { "the rest of the Python Huragok's files" } else { "the Python Huragok's files" };
    format!("Moved {what} from {} into the archive folder {} (nothing deleted)", removed.item.path, removed.to)
}

/// What names the rest of a Python folder taken over in place, for its archive.
pub const ARCHIVE_REST: &str = "archive-python-rest";

/// The servers the Python Huragok in `folder` started that still run, the same processes (its own record of them,
/// `records/running-servers.json`, by number and start time: the Python version's records have no birth).
pub fn python_started_running(folder: &Path) -> Vec<String> {
    let Some(record) = std::fs::read_to_string(folder.join("records").join("running-servers.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).ok())
    else {
        return Vec::new();
    };
    let Some(entries) = record.as_object() else { return Vec::new() };
    let mut running = Vec::new();
    for (name, entry) in entries {
        let (Some(pid), Some(created)) = (entry.get("pid").and_then(serde_json::Value::as_u64), entry.get("create_time").and_then(serde_json::Value::as_f64)) else { continue };
        let Ok(pid) = u32::try_from(pid) else { continue };
        let millis = (created * 1000.0).round();
        let Some(started) = millis.is_finite().then(|| jiff::Timestamp::from_millisecond(millis as i64).ok()).flatten() else { continue };
        if process::is_running(process::Process { pid, started, birth: None }) {
            running.push(name.clone());
        }
    }
    running
}

/// Removes what the host picked (by key), each only if it's still there to clean up now (looked at again first: a
/// server started since keeps its spool). Anything else named is refused, never touched.
pub fn remove(looking: &Looking<'_>, picked: &[String]) -> Vec<Removed> {
    let now = look(looking);
    let mut out = Vec::new();
    for key in picked {
        let Some(item) = now.iter().find(|item| item.key == *key) else {
            out.push(Removed { item: Item { key: key.clone(), ..Item::default() }, ok: false, why: "it isn't something to clean up now (look again)".into(), to: String::new() });
            continue;
        };
        if item.key == WEBHOOKS {
            // In the database: the service takes them out of its secrets
            out.push(Removed { item: item.clone(), ok: false, why: "the service removes these".into(), to: String::new() });
            continue;
        }
        if item.key == ARCHIVE_REST
            && let Some(took) = &looking.took_over
            && let Some(archive) = &took.archive
        {
            let left = took.left.clone();
            match archive_entries(&took.folder, archive, &|name| !left.iter().any(|kept| kept == name)) {
                Ok((_, stuck)) if stuck.is_empty() => out.push(Removed { item: item.clone(), ok: true, why: String::new(), to: archive.display().to_string() }),
                Ok((_, stuck)) => out.push(Removed { item: item.clone(), ok: false, why: format!("left where they are: {}", stuck.join(", ")), to: String::new() }),
                Err(error) => out.push(Removed { item: item.clone(), ok: false, why: error.to_string(), to: String::new() }),
            }
            continue;
        }
        if item.archived {
            let took = looking.took_over.as_ref().map_or(0, |t| t.at);
            let servers = looking.took_over.as_ref().and_then(|t| t.servers_folder.as_deref());
            match archive(Path::new(&item.path), took, servers, &looking.zone) {
                Ok(to) => out.push(Removed { item: item.clone(), ok: true, why: String::new(), to: to.display().to_string() }),
                Err(error) => out.push(Removed { item: item.clone(), ok: false, why: error.to_string(), to: String::new() }),
            }
            continue;
        }
        // A folder only as the Mac's app kept whole beside the program (`Huragok.app.old`); never one through a link
        let path = Path::new(&item.path);
        let gone = if item.key.ends_with("-app") && path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        match gone {
            Ok(()) => out.push(Removed { item: item.clone(), ok: true, why: String::new(), to: String::new() }),
            Err(error) => out.push(Removed { item: item.clone(), ok: false, why: error.to_string(), to: String::new() }),
        }
    }
    out
}

/// A size as people read it: `512 bytes`, `12.3 KB`, `4.5 MB`, `1.2 GB`.
pub fn shown_size(bytes: u64) -> String {
    match bytes {
        b if b < 1000 => format!("{b} bytes"),
        b if b < 1_000_000 => format!("{:.1} KB", b as f64 / 1e3),
        b if b < 1_000_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b => format!("{:.1} GB", b as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_days_are_this_computers_own() {
        // 17:01 on 24 December, 8 hours behind UTC: the 24th, never the UTC day (the hands-on takeover test, 2026-12-24)
        let at = 1_798_160_460; // 2026-12-25 01:01 UTC
        assert_eq!(day(at, &TimeZone::fixed(jiff::tz::offset(-8))), "2026-12-24");
        assert_eq!(day(at, &TimeZone::UTC), "2026-12-25");
    }

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("huragok-cleanup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(CONSOLES)).unwrap();
        root
    }

    #[test]
    fn what_huragok_made_and_no_longer_needs_is_listed_with_its_size_and_never_its_working_files() {
        let root = folder("look");
        let data = DataFolder::new(&root);
        let program = root.join("bin").join("huragok.exe");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        for (path, bytes) in [
            (program.clone(), 10),
            (beside(&program, ".old"), 3000),
            (root.join(CONSOLES).join("server-1.log"), 50),
            (root.join(CONSOLES).join("server-2.log"), 60),
            (root.join(CONSOLES).join("server-9.log"), 70),
            (root.join("huragok-export-2026-12-02-120000.db.zst"), 400),
            (root.join("huragok-report-2026-12-02-120000.txt"), 20),
            (root.join("selftest-20261202-120000.txt"), 30),
            (root.join("huragok.db.before-0.8.0"), 900),
            (root.join("huragok.db.before-takeover-2026-12-02-120000"), 850),
            (root.join("huragok.db.after-0.8.0"), 800),
            (root.join("import-1-abc.db"), 5),
            (root.join(".huragok-export-x.db.zst.making"), 6),
            (root.join("huragok.db"), 9999),
            (root.join("huragok.lock"), 1),
            (root.join("startup.log"), 1),
            (root.join("notes of my own.txt"), 1),
        ] {
            std::fs::write(&path, vec![b'x'; bytes]).unwrap();
        }
        let running = HashSet::from([2]);
        let servers = [(1, "Alpha".to_owned()), (2, "Bravo".to_owned())];
        let looking = Looking { data: &data, program: Some(&program), servers: &servers, running: &running, took_over: None, now: 0, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        let items = look(&looking);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "old-program",
                "file:huragok.db.before-0.8.0",
                "file:huragok.db.before-takeover-2026-12-02-120000",
                "file:huragok.db.after-0.8.0",
                "file:huragok-export-2026-12-02-120000.db.zst",
                "console:9",
                "console:1",
                "file:selftest-20261202-120000.txt",
                "file:huragok-report-2026-12-02-120000.txt",
                "file:.huragok-export-x.db.zst.making",
                "file:import-1-abc.db",
            ],
            "biggest first; never the database, its lock, the startup log, a running server's spool or the host's own files"
        );
        assert_eq!(items[0].bytes, 3000);
        assert!(items.iter().any(|i| i.what.starts_with("Alpha's console log")));
        assert!(items.iter().any(|i| i.what == "the console log of a server that's gone"));
        // Only what's picked goes; anything else named is refused
        let removed = remove(&looking, &["console:1".into(), "file:huragok.db".into(), "console:2".into()]);
        assert_eq!(removed.iter().map(|r| r.ok).collect::<Vec<_>>(), [true, false, false]);
        assert!(!root.join(CONSOLES).join("server-1.log").exists());
        assert!(root.join("huragok.db").exists() && root.join(CONSOLES).join("server-2.log").exists(), "never touched");
        assert!(root.join(CONSOLES).join("server-9.log").exists(), "not picked: kept");
        // D25: until this version has proven itself the previous one is kept to go back to, never offered or removed
        // Held, and said with until when, never a bare "nothing to clean up" (the switch's rehearsal, 2026-12-23)
        assert!(held(&looking).is_empty(), "{:?}", held(&looking));
        let unproven = Looking { unproven: true, zone: TimeZone::UTC, ..looking };
        assert!(!look(&unproven).iter().any(|i| i.key == "old-program"));
        let said = held(&unproven);
        assert_eq!(
            said,
            [
                format!("the previous version of Huragok ({}), kept to go back to until this version has run well for a couple of minutes", beside(&program, ".old").display()),
                "a copy of the database made before an update, kept until this version has run well for a couple of minutes".to_owned(),
            ]
        );
        assert!(!remove(&unproven, &["old-program".into()])[0].ok);
        assert!(beside(&program, ".old").exists());
        // So is the copy of the database kept before its migration (05 rule 9): putting it back brings that back. The
        // takeover's copy and a database set aside by a put-back are offered as ever
        let offered: Vec<String> = look(&unproven).into_iter().map(|i| i.key).collect();
        assert!(!offered.contains(&"file:huragok.db.before-0.8.0".to_owned()), "{offered:?}");
        assert!(offered.contains(&"file:huragok.db.before-takeover-2026-12-02-120000".to_owned()) && offered.contains(&"file:huragok.db.after-0.8.0".to_owned()), "{offered:?}");
        assert!(!remove(&unproven, &["file:huragok.db.before-0.8.0".into()])[0].ok);
        assert!(root.join("huragok.db.before-0.8.0").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Mac audit of 26 December 2026: the Mac's app goes in whole, the one before kept whole beside it
    /// (`Huragok.app.old`, a folder). Offered once this version has proven itself, held until then, and taken away whole.
    #[test]
    fn the_macs_app_kept_whole_beside_it_is_offered_held_and_taken_away_whole() {
        let root = folder("app");
        let data = DataFolder::new(&root);
        let program = root.join("Applications").join("Huragok.app").join("Contents").join("MacOS").join("huragok");
        let old_app = root.join("Applications").join("Huragok.app.old");
        for (path, bytes) in [(program.clone(), 10), (old_app.join("Contents").join("MacOS").join("huragok"), 4000), (old_app.join("Contents").join("Info.plist"), 50)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![b'x'; bytes]).unwrap();
        }
        let (running, servers) = (HashSet::new(), Vec::new());
        let looking = Looking { data: &data, program: Some(&program), servers: &servers, running: &running, took_over: None, now: 0, unproven: true, webhooks: (0, 0), zone: TimeZone::UTC };
        assert!(!look(&looking).iter().any(|i| i.key == "old-app"), "held until this version has proven itself");
        assert_eq!(
            held(&looking)[0],
            format!("the previous version of Huragok ({}), kept to go back to until this version has run well for a couple of minutes", old_app.display())
        );
        assert!(!remove(&looking, &["old-app".into()])[0].ok && old_app.is_dir());
        let proven = Looking { unproven: false, zone: TimeZone::UTC, ..looking };
        let items = look(&proven);
        let item = items.iter().find(|i| i.key == "old-app").expect("offered once proven");
        assert_eq!((item.bytes, item.path.as_str()), (4050, old_app.display().to_string().as_str()));
        assert_eq!(item.what, "the previous version of Huragok's app, kept to go back to");
        assert!(remove(&proven, &["old-app".into()])[0].ok);
        assert!(!old_app.exists() && program.is_file(), "the app kept beside it goes whole, the app itself stays");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_a_takeover_left_beside_the_database_is_offered_once_it_is_proven_the_export_saying_it_holds_secrets() {
        // X8: the merge kept the Python export whole (with the bot's token and the stand-in key) and the logs it found
        // in the way, and Clean up never offered them (the audit of 4 December 2026)
        let root = folder("takeover");
        let data = DataFolder::new(&root);
        for (name, bytes) in [
            ("huragok.db.python-export-2026-12-02-120000", 700),
            ("huragok.db.before-takeover-2026-12-02-120000", 600),
            ("huragok.db.merge-undone-2026-12-02-130000", 500),
            ("huragok.db-wal.orphan", 40),
            ("huragok.db-shm.orphan", 30),
            ("huragok.db", 9999),
            ("huragok.db-wal", 99),
        ] {
            std::fs::write(root.join(name), vec![b'x'; bytes]).unwrap();
        }
        let (servers, running) = (Vec::new(), HashSet::new());
        let looking = Looking { data: &data, program: None, servers: &servers, running: &running, took_over: None, now: 0, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        let leftovers = [
            "file:huragok.db.python-export-2026-12-02-120000",
            "file:huragok.db.before-takeover-2026-12-02-120000",
            "file:huragok.db.merge-undone-2026-12-02-130000",
            "file:huragok.db-wal.orphan",
            "file:huragok.db-shm.orphan",
        ];
        // A takeover (or its undo) under way: its journal is there, and none of its files is offered or removed
        std::fs::write(crate::handover::journal(&data), "{}").unwrap();
        assert!(look(&looking).is_empty(), "{:?}", look(&looking));
        assert!(held(&looking).iter().any(|said| said.contains("huragok.db.python-export-") && said.ends_with("kept while a takeover or its undo is under way")), "{:?}", held(&looking));
        assert!(!remove(&looking, &[leftovers[0].into()])[0].ok);
        assert!(root.join("huragok.db.python-export-2026-12-02-120000").exists());
        // Done, but not a week old (not proven, as the Python folder and the webhook addresses wait): still held
        std::fs::remove_file(crate::handover::journal(&data)).unwrap();
        let took = TookOver { folder: root.join("HuragokPython"), at: 1_796_000_000, servers_folder: None, in_place: false, archive: None, left: Vec::new() };
        let young = Looking { took_over: Some(took.clone()), now: took.at + ARCHIVE_AFTER - 60, zone: TimeZone::UTC, ..looking };
        assert!(look(&young).is_empty(), "{:?}", look(&young));
        assert!(held(&young).iter().any(|said| said.contains("huragok.db.merge-undone-") && said.contains("kept until 2026-12-07, a week after the takeover")), "{:?}", held(&young));
        // Proven, or no takeover recorded: each offered, biggest first, never the database or its own log
        let proven = Looking { took_over: Some(took), now: 1_796_000_000 + ARCHIVE_AFTER, zone: TimeZone::UTC, ..looking };
        assert_eq!(look(&proven).iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), leftovers);
        let items = look(&looking);
        assert_eq!(items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), leftovers);
        assert!(items[0].what.contains("holds secrets") && items[0].what.contains("token") && items[0].what.contains("stand-in key"), "{}", items[0].what);
        assert!(items[0].what.contains("all but its history"), "what's only there is said: {}", items[0].what);
        assert!(items[1].what.contains("as a takeover began"), "{}", items[1].what);
        assert!(items[3].what.contains("no database reads it"), "{}", items[3].what);
        // Only what's picked goes
        let removed = remove(&looking, &[leftovers[0].into(), leftovers[3].into()]);
        assert!(removed.iter().all(|r| r.ok), "{removed:?}");
        assert!(!root.join("huragok.db.python-export-2026-12-02-120000").exists() && !root.join("huragok.db-wal.orphan").exists());
        assert!(root.join("huragok.db-shm.orphan").exists() && root.join("huragok.db-wal").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_python_folder_is_offered_a_week_after_the_takeover_and_only_ever_archived() {
        // D25: never deleted, only offered, about a week after `meta.took_over_from`
        let root = folder("archive");
        let data = DataFolder::new(&root.join("data"));
        let python = root.join("HuragokPython");
        std::fs::create_dir_all(python.join("records")).unwrap();
        std::fs::write(python.join("records").join("huragok.sqlite3"), vec![b'x'; 2000]).unwrap();
        std::fs::write(python.join("settings.toml"), "x").unwrap();
        let took = TookOver::read(&format!(r#"{{"folder": {}, "at": 1796000000}}"#, serde_json::json!(python.display().to_string()))).unwrap();
        assert_eq!(TookOver::read(r#"{"path": "C:/Python", "date": "2026-12-02"}"#).map(|t| t.at), Some(1_796_169_600), "a date alone is that day");
        assert_eq!(TookOver::read(r#"{"at": 1}"#), None, "no folder: nothing to offer");
        let (servers, running) = ([], HashSet::new());
        let at = |now: i64| Looking { data: &data, program: None, servers: &servers, running: &running, took_over: Some(took.clone()), now, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        assert!(look(&at(1_796_000_000 + ARCHIVE_AFTER - 60)).is_empty(), "not before a week");
        assert_eq!(
            held(&at(1_796_000_000 + ARCHIVE_AFTER - 60)),
            [format!("the Python Huragok's folder ({}), offered for its archive from 2026-12-07, a week after the takeover", python.display())],
            "but said, with when"
        );
        assert!(held(&at(1_796_000_000 + ARCHIVE_AFTER)).is_empty(), "offered now: nothing held");
        let items = look(&at(1_796_000_000 + ARCHIVE_AFTER));
        assert_eq!(items.len(), 1);
        assert!(items[0].archived && items[0].bytes == 2001 && items[0].what.contains("taken over on 2026-11-30"), "{items:?}");
        let done = remove(&at(1_796_000_000 + ARCHIVE_AFTER), &["archive-python".into()]);
        assert!(done[0].ok, "{done:?}");
        let moved = root.join("archive").join("HuragokPython");
        assert_eq!(PathBuf::from(&done[0].to), moved);
        assert_eq!(archived_said(&done[0]), format!("Moved the Python Huragok's files from {} into the archive folder {} (nothing deleted)", python.display(), moved.display()));
        assert!(!python.exists() && moved.join("records").join("huragok.sqlite3").is_file(), "moved whole, nothing deleted");
        let note = std::fs::read_to_string(moved.join("ARCHIVED-BY-HURAGOK.txt")).unwrap();
        // Where it came from, as everything kept says it: never naming this computer or its account (24 December 2026)
        let came_from = process::private::hide(&python.display().to_string()).into_owned();
        assert!(note.contains("To go back to the Python Huragok") && note.contains(&came_from), "{note}");
        assert!(look(&at(1_796_000_000 + ARCHIVE_AFTER)).is_empty(), "archived: not offered again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// D49: "archiving the Python folder leaves `SERVERS` in place". The live installs keep their servers in the Python
    /// version's own SERVERS, inside its folder, and Clean up never offered the archive there (the audit of 7 December
    /// 2026, B9): now everything but the servers folder goes into the archive, and the servers stay where they run.
    #[test]
    fn a_python_folder_holding_the_servers_is_archived_all_but_its_servers_folder() {
        let root = folder("archive-servers");
        let data = DataFolder::new(&root);
        let python = root.join("HuragokPython");
        std::fs::create_dir_all(python.join("SERVERS").join("Alpha")).unwrap();
        std::fs::write(python.join("SERVERS").join("Alpha").join("dedicated.toml"), vec![b'x'; 500]).unwrap();
        std::fs::create_dir_all(python.join("engine").join("huragok")).unwrap();
        std::fs::write(python.join("engine").join("huragok").join("__init__.py"), vec![b'x'; 300]).unwrap();
        std::fs::write(python.join("settings.toml"), vec![b'x'; 20]).unwrap();
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "version": "0.7.1",
            "servers_folder": python.join("SERVERS").display().to_string()});
        let took = TookOver::read(&value.to_string()).unwrap();
        assert_eq!(took.servers_folder.as_deref(), Some(python.join("SERVERS").as_path()));
        let (servers, running) = (Vec::new(), HashSet::new());
        let looking = Looking { data: &data, program: None, servers: &servers, running: &running, took_over: Some(took), now: 1_796_000_000 + ARCHIVE_AFTER, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        let items = look(&looking);
        let offer = items.iter().find(|item| item.key == "archive-python").expect("offered");
        assert!(offer.what.contains("but its servers folder") && offer.what.contains("stays where it is"), "{}", offer.what);
        assert_eq!(offer.bytes, 320, "what goes, not the servers");
        let done = remove(&looking, &["archive-python".into()]);
        assert!(done[0].ok, "{done:?}");
        let moved = root.join("archive").join("HuragokPython");
        assert!(python.join("SERVERS").join("Alpha").join("dedicated.toml").is_file(), "the servers stay where they run");
        assert!(!python.join("engine").exists() && !python.join("settings.toml").exists());
        assert!(moved.join("engine").join("huragok").join("__init__.py").is_file() && moved.join("settings.toml").is_file(), "moved, nothing deleted");
        let note = std::fs::read_to_string(moved.join("ARCHIVED-BY-HURAGOK.txt")).unwrap();
        assert!(note.contains("Its servers folder (SERVERS) stayed where it is") && note.contains("move everything in this folder back"), "{note}");
        // Elsewhere, the whole folder goes, as ever; taken over in place (archived in its own folder then), never offered
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "servers_folder": root.join("servers").display().to_string()});
        let looking = Looking { took_over: TookOver::read(&value.to_string()), zone: TimeZone::UTC, ..looking };
        assert!(look(&looking).iter().any(|item| item.key == "archive-python" && !item.what.contains("but its servers folder")));
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "in_place": true});
        let looking = Looking { took_over: TookOver::read(&value.to_string()), zone: TimeZone::UTC, ..looking };
        assert!(look(&looking).iter().all(|item| item.key != "archive-python"), "archived in place already");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Python version's own layout puts what its servers use beside SERVERS: its game files (`game =
    /// "../../game"`) and a ban list shared at its top (`bans = "../../bans.json"`, with the program's lock beside it).
    /// Archived, they went from under the running servers (the switch's rehearsal, 2026-12-23): they stay, and are said.
    #[test]
    fn what_the_servers_use_in_the_python_folder_stays_with_them_when_it_is_archived() {
        let root = folder("archive-used");
        let data = DataFolder::new(&root);
        let python = root.join("HuragokPython");
        let servers = python.join("SERVERS");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        std::fs::create_dir_all(servers.join("Bravo")).unwrap();
        std::fs::write(
            servers.join("Alpha").join("dedicated.toml"),
            "game = \"../../game\"\ncontent = \"content\"\nbans = \"../../bans.json\"\n[[server]]\nname = \"Alpha\"\nport = 46601\n",
        )
        .unwrap();
        // Another written its own way: the game folder named whole (in another case of letters on Windows), SteamCMD
        // beside the folder's own, a playlist at the top
        let shared = python.join("shared-game").display().to_string().replace('\\', "/");
        let shared = if cfg!(windows) { shared.to_uppercase() } else { shared };
        std::fs::write(
            servers.join("Bravo").join("dedicated.toml"),
            format!("game = \"{shared}\"\n[workshop]\nsteamcmd = \"../../steamcmd/steamcmd.exe\"\n[[server]]\nname = \"Bravo\"\nport = 46602\nplaylist = \"../../playlists/big.json\"\n"),
        )
        .unwrap();
        // A file that isn't a server's settings is no server
        std::fs::create_dir_all(servers.join("Charlie")).unwrap();
        std::fs::write(servers.join("Charlie").join("notes.txt"), "game = \"../../other\"").unwrap();
        for folder in ["game", "shared-game", "steamcmd", "playlists", "engine", "other"] {
            std::fs::create_dir_all(python.join(folder)).unwrap();
            std::fs::write(python.join(folder).join("x"), vec![b'x'; 100]).unwrap();
        }
        std::fs::write(python.join("bans.json"), vec![b'x'; 10]).unwrap();
        std::fs::write(python.join("bans.json.lock"), "").unwrap();
        std::fs::write(python.join("settings.toml"), vec![b'x'; 20]).unwrap();
        let used = used_by_servers(&python, &servers);
        assert_eq!(
            used,
            ["bans.json", "bans.json.lock", "game", "playlists", "shared-game", "steamcmd"],
            "each named once as it's there; the servers' own content and the folders nothing names left out"
        );
        // Clean up's archive, a week on: they stay with the servers, said in the offer and the note
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "servers_folder": servers.display().to_string()});
        let (listed, running) = (Vec::new(), HashSet::new());
        let looking = Looking { data: &data, program: None, servers: &listed, running: &running, took_over: TookOver::read(&value.to_string()), now: 1_796_000_000 + ARCHIVE_AFTER, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        let offer = look(&looking).into_iter().find(|item| item.key == "archive-python").expect("offered");
        assert!(offer.what.contains("what its servers use there (") && offer.what.contains("bans.json"), "{}", offer.what);
        assert_eq!(offer.bytes, 220, "what goes: engine, other and settings.toml");
        assert!(remove(&looking, &["archive-python".into()])[0].ok);
        for name in ["game", "shared-game", "steamcmd", "playlists", "bans.json", "bans.json.lock", "SERVERS"] {
            assert!(python.join(name).exists(), "{name} stays where the servers find it");
        }
        let moved = root.join("archive").join("HuragokPython");
        assert!(moved.join("engine").join("x").is_file() && moved.join("other").join("x").is_file() && moved.join("settings.toml").is_file());
        let note = std::fs::read_to_string(moved.join("ARCHIVED-BY-HURAGOK.txt")).unwrap();
        assert!(note.contains("What the servers use there (") && note.contains("stayed with them"), "{note}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// With its servers elsewhere but using its game files, the Python folder is archived all but those, not moved whole.
    #[test]
    fn a_python_folder_whose_game_files_servers_elsewhere_use_is_archived_all_but_those() {
        let root = folder("archive-used-elsewhere");
        let data = DataFolder::new(&root);
        let python = root.join("HuragokPython");
        let servers = root.join("servers");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        let game = python.join("game").display().to_string().replace('\\', "/");
        std::fs::write(servers.join("Alpha").join("dedicated.toml"), format!("game = \"{game}\"\n[[server]]\nname = \"Alpha\"\nport = 46601\n")).unwrap();
        std::fs::create_dir_all(python.join("game")).unwrap();
        std::fs::create_dir_all(python.join("engine")).unwrap();
        std::fs::write(python.join("engine").join("x"), "x").unwrap();
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "servers_folder": servers.display().to_string()});
        let (listed, running) = (Vec::new(), HashSet::new());
        let looking = Looking { data: &data, program: None, servers: &listed, running: &running, took_over: TookOver::read(&value.to_string()), now: 1_796_000_000 + ARCHIVE_AFTER, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        assert!(remove(&looking, &["archive-python".into()])[0].ok);
        assert!(python.join("game").is_dir() && !python.join("engine").exists(), "the game files stay, the rest goes");
        assert!(root.join("archive").join("HuragokPython").join("engine").join("x").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `path` reached through a link made at `link` (Windows: a junction, which needs no administrator).
    fn link(link: &Path, path: &Path) {
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(path).output().unwrap();
            assert!(made.status.success(), "mklink /J: {}", String::from_utf8_lossy(&made.stdout));
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(path, link).unwrap();
    }

    /// `path`'s short 8.3 form, as Windows' own Command Prompt gives it (`%~sI`); `None` when its drive makes none.
    #[cfg(windows)]
    fn short_form(path: &Path) -> Option<PathBuf> {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("cmd").arg("/C").raw_arg(format!("for %I in (\"{}\") do @echo %~sI", path.display())).output().ok()?;
        let short = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && short.contains('~')).then(|| PathBuf::from(short))
    }

    /// A dedicated.toml may name what it uses in the Python folder by other words than the folder's own, made plain:
    /// through a link above it (macOS's `/var` is `/private/var`), or by its short 8.3 form on Windows (GitHub's
    /// runner's TEMP is in that form, while a folder made plain is its long form: found 25 December 2026). It's
    /// the same folder, and it stays with the servers; a link inside the folder is still named by its own name.
    #[test]
    fn what_the_servers_name_by_another_path_to_the_python_folder_stays_with_them() {
        let root = folder("archive-used-other-words");
        let real = root.join("real");
        let python = real.join("Huragok Python Folder");
        let servers = root.join("servers");
        for inside in ["game", "steamcmd", "engine", "mcc"] {
            std::fs::create_dir_all(python.join(inside)).unwrap();
        }
        let via = root.join("via");
        link(&via, &real);
        // A link inside the folder, to a folder outside it (a `content` reaching MCC's): still its own name
        link(&python.join("content"), &python.join("mcc"));
        let whole = |path: &Path| path.display().to_string().replace('\\', "/");
        let mut toml = format!("game = \"{}\"\ncontent = \"{}\"\n", whole(&via.join("Huragok Python Folder").join("game")), whole(&python.join("content")));
        let mut wanted = vec!["content", "game"];
        #[cfg(windows)]
        let short = short_form(&python);
        #[cfg(not(windows))]
        let short: Option<PathBuf> = None;
        if let Some(short) = short {
            toml.push_str(&format!("[workshop]\nsteamcmd = \"{}\"\n", whole(&short.join("steamcmd").join("steamcmd.exe"))));
            wanted.push("steamcmd");
        } else if cfg!(windows) {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "skipped the short form: 8.3 names are off on this drive");
        }
        toml.push_str("[[server]]\nname = \"Alpha\"\nport = 46601\n");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        std::fs::write(servers.join("Alpha").join("dedicated.toml"), toml).unwrap();
        assert_eq!(used_by_servers(&python, &servers), wanted);
        // Named through the link, the Python folder is the same one
        assert_eq!(used_by_servers(&via.join("Huragok Python Folder"), &servers), wanted);
        let _ = std::fs::remove_dir_all(&root); // the links taken as links, never followed
    }

    /// A takeover in place left the Python Huragok's records and logs in its folder while the servers it started still
    /// wrote their console there: offered for its archive once none of those processes runs, moved there, nothing deleted.
    #[test]
    fn what_a_takeover_in_place_left_for_its_servers_is_offered_for_the_archive_once_they_have_started_again() {
        let root = folder("archive-rest");
        let data = DataFolder::new(&root.join("python").join("huragok-data"));
        let python = root.join("python");
        let archive = python.join("python-archive-2027-01-15");
        std::fs::create_dir_all(python.join("records")).unwrap();
        std::fs::create_dir_all(python.join("logs")).unwrap();
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::write(python.join("logs").join("console-alpha.log"), vec![b'x'; 100]).unwrap();
        // Python's record names a process that still runs (this test's own): held
        let me = std::process::id();
        let started = process::ProcessTable::of(&[me]).started(me).unwrap().as_millisecond() as f64 / 1000.0;
        let record = |pid: u32, created: f64| serde_json::json!({"Alpha": {"pid": pid, "create_time": created, "console": "logs/console-alpha.log"}}).to_string();
        std::fs::write(python.join("records").join("running-servers.json"), record(me, started)).unwrap();
        let value = serde_json::json!({"folder": python.display().to_string(), "at": 1_796_000_000, "in_place": true,
            "archive": archive.display().to_string(), "left": ["records", "logs"]});
        let took = TookOver::read(&value.to_string()).unwrap();
        assert_eq!((took.archive.as_deref(), took.left.clone()), (Some(archive.as_path()), vec!["records".to_string(), "logs".to_string()]));
        let (servers, running) = (Vec::new(), HashSet::new());
        let looking = Looking { data: &data, program: None, servers: &servers, running: &running, took_over: Some(took), now: 1_796_000_000, unproven: false, webhooks: (0, 0), zone: TimeZone::UTC };
        assert_eq!(python_started_running(&python), ["Alpha"]);
        assert!(look(&looking).iter().all(|item| item.key != ARCHIVE_REST), "held while Alpha's Python-started process runs");
        // And said so, with until when, rather than "nothing to clean up" (the switch's rehearsal, 2026-12-23)
        assert_eq!(
            held(&looking),
            [format!(
                "the rest of the Python Huragok's files in its folder (records, logs), kept while the servers it started still run and write their console there (Alpha): offered for its archive ({}) once each has started again",
                archive.display()
            )]
        );
        // That process gone (started again since): offered, and moved
        std::fs::write(python.join("records").join("running-servers.json"), record(me, 1_000.0)).unwrap();
        let offer = look(&looking).into_iter().find(|item| item.key == ARCHIVE_REST).expect("offered");
        assert!(offer.what.contains("records, logs") && offer.archived, "{}", offer.what);
        assert!(held(&looking).is_empty(), "offered now: nothing held");
        let done = remove(&looking, &[ARCHIVE_REST.into()]);
        assert!(done[0].ok, "{done:?}");
        // Said as what moved where, never "Archived <folder> to <its own subfolder>"
        assert_eq!(archived_said(&done[0]), format!("Moved the rest of the Python Huragok's files from {} into the archive folder {} (nothing deleted)", python.display(), archive.display()));
        assert!(!python.join("records").exists() && !python.join("logs").exists());
        assert!(archive.join("logs").join("console-alpha.log").is_file() && archive.join("records").join("running-servers.json").is_file(), "moved, nothing deleted");
        assert!(look(&looking).iter().all(|item| item.key != ARCHIVE_REST), "nothing left to offer");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_python_bots_webhook_addresses_are_offered_once_the_takeover_is_proven_and_before_that_with_a_confirm() {
        // D16: they came over so going back keeps working; Clean up offers them once the takeover is a week old
        let root = folder("webhooks");
        let data = DataFolder::new(&root);
        let (servers, running) = (Vec::new(), HashSet::new());
        let took = TookOver { folder: root.join("HuragokPython"), at: 1_796_000_000, servers_folder: None, in_place: false, archive: None, left: Vec::new() };
        let at = |now: i64, took: Option<TookOver>, webhooks: (u64, u64)| Looking { data: &data, program: None, servers: &servers, running: &running, took_over: took, now, unproven: false, webhooks, zone: TimeZone::UTC };
        assert!(look(&at(1_796_000_000, Some(took.clone()), (0, 0))).is_empty(), "none kept: nothing offered");
        let early = look(&at(1_796_000_000 + 3600, Some(took.clone()), (2, 180)));
        assert_eq!(early.len(), 1);
        assert_eq!((early[0].key.as_str(), early[0].bytes), (WEBHOOKS, 180));
        assert!(early[0].what.contains("webhook addresses (2 addresses)") && early[0].confirm.contains("isn't a week old yet"), "{early:?}");
        let proven = look(&at(1_796_000_000 + ARCHIVE_AFTER, Some(took), (2, 180)));
        assert!(proven[0].confirm.is_empty(), "a week on: offered as anything else is");
        let imported = look(&at(1_796_000_000, None, (1, 90)));
        assert!(imported[0].what.contains("(1 address)") && imported[0].confirm.contains("Remove them anyway?"), "no takeover recorded: a confirm");
        // The files' side never removes them: the service does, from its secrets
        let removed = remove(&at(1_796_000_000, None, (1, 90)), &[WEBHOOKS.into()]);
        assert!(!removed[0].ok && removed[0].why == "the service removes these");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The question before a clean-up says what each kind does: an archive is only moved, never "gone for good" (the
    /// switch's rehearsal, 2026-12-23).
    #[test]
    fn the_question_says_whats_deleted_and_whats_only_archived() {
        assert_eq!(what_goes(1, 0), "It's gone for good");
        assert_eq!(what_goes(0, 1), "Nothing is deleted: it's only moved into an archive folder");
        assert_eq!(what_goes(0, 2), "Nothing is deleted: they're only moved into an archive folder");
        assert!(what_goes(2, 1).contains("only moved") && what_goes(2, 1).contains("the rest is gone for good"));
        assert!(!what_goes(0, 1).contains("gone for good"));
    }

    #[test]
    fn sizes_read_as_people_read_them() {
        assert_eq!(shown_size(512), "512 bytes");
        assert_eq!(shown_size(12_345), "12.3 KB");
        assert_eq!(shown_size(150_000_000), "150.0 MB");
        assert_eq!(shown_size(2_100_000_000), "2.1 GB");
    }
}
