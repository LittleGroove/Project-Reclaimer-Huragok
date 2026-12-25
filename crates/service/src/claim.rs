//! A servers folder is one Huragok's (decided 2026-12-22: several portable installs run side by side, neither in
//! the other's way). Each Huragok is its data folder (one lock, one local connection, one entry for starting
//! by itself, its own stats relays' ports), and the servers folder it looks after carries a claim naming that data
//! folder ([`CLAIM`]): a second Huragok pointed at the same servers folder refuses, saying which Huragok has it, rather
//! than picking up, restarting or warning about the other's servers.
//!
//! **A claim stands** while the Huragok it names runs (its data folder's lock is held: the system lets go of it however
//! the process ends) or its database still names this servers folder (a Huragok stopped, or started again by its entry
//! after a crash, comes back to its servers). **It's stale**, and taken back with a line saying so, when neither holds:
//! that data folder is gone (moved, uninstalled, a portable folder carried elsewhere) or names other servers now. A
//! crash never leaves a claim that keeps its own Huragok out: a claim naming this data folder is always this one's.
//!
//! The claim is written whole (a temporary file renamed over it), so a kill in the middle leaves the old claim or the
//! new one, never half of one.

use std::path::{Path, PathBuf};

use crate::places::{self, DataFolder};

/// The claim's file in the servers folder.
pub const CLAIM: &str = "huragok-claim.json";

/// Who holds a servers folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Nobody, or a claim that no longer stands (stale): the data folder it named.
    Free(Option<PathBuf>),
    /// This Huragok.
    Ours,
    /// Another Huragok, its claim standing.
    Theirs {
        /// Its data folder.
        data: PathBuf,
        /// It runs now (else its settings name this folder).
        running: bool,
    },
}

/// The data folder a servers folder's claim names, if it has one that reads.
pub fn claimant(servers: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(servers.join(CLAIM)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json.get("data").and_then(serde_json::Value::as_str).filter(|data| !data.trim().is_empty()).map(PathBuf::from)
}

/// The servers folder the database in `data` names, read as the file is (never migrated, never written): its
/// setting, else the default. `None` when there's no database there, or it can't be read.
fn named_by(data: &DataFolder) -> Option<PathBuf> {
    use db::rusqlite::{Connection, OpenFlags, OptionalExtension};
    let database = data.database();
    if !database.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let value: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE scope = '' AND key = 'servers_folder'", [], |row| row.get(0))
        .optional()
        .ok()?;
    let setting = value.and_then(|json| serde_json::from_str::<String>(&json).ok()).filter(|folder| !folder.trim().is_empty());
    Some(match setting {
        Some(folder) => places::servers_of(data.root(), Path::new(&folder)),
        None => places::plain(&places::default_servers()),
    })
}

/// Who holds `servers` now, as `ours` (this Huragok's data folder) sees it.
pub fn holder(servers: &Path, ours: &DataFolder) -> Holder {
    let Some(data) = claimant(servers) else { return Holder::Free(None) };
    let theirs = DataFolder::new(&data);
    if places::same_place(theirs.root(), ours.root()) {
        return Holder::Ours;
    }
    if crate::lock::held(&theirs) {
        return Holder::Theirs { data: theirs.root().to_path_buf(), running: true };
    }
    let servers = places::plain(servers);
    match named_by(&theirs) {
        Some(named) if places::same_place(&named, &servers) => Holder::Theirs { data: theirs.root().to_path_buf(), running: false },
        _ => Holder::Free(Some(data)),
    }
}

/// Why `ours` may not use `servers`, when another Huragok's claim on it stands: in the host's words, naming that
/// Huragok. `None` when it's free, stale or this one's.
pub fn refusal(servers: &Path, ours: &DataFolder) -> Option<String> {
    match holder(servers, ours) {
        Holder::Theirs { data, running } => Some(format!(
            "the servers folder {} is another Huragok's: the one whose data folder is {} ({}). Two Huragoks never look \
             after the same servers: give this one a servers folder of its own (`huragok move-servers <folder>`), or stop \
             and uninstall that one first",
            places::plain(servers).display(),
            data.display(),
            if running { "it's running now" } else { "it isn't running, but its settings name this servers folder" }
        )),
        _ => None,
    }
}

/// Takes `servers` for `ours` (its data folder), written whole: `Err` naming the Huragok whose claim stands; `Ok` with
/// a line to say when a stale claim was taken back. A servers folder that isn't there is left alone (nothing to claim
/// until it is).
pub fn take(servers: &Path, ours: &DataFolder, version: &str, now: i64) -> Result<Option<String>, String> {
    if !servers.is_dir() {
        return Ok(None);
    }
    let said = match holder(servers, ours) {
        Holder::Ours => return Ok(None),
        Holder::Theirs { .. } => return Err(refusal(servers, ours).unwrap_or_default()),
        Holder::Free(None) => None,
        Holder::Free(Some(stale)) => Some(format!(
            "took over the servers folder {}'s claim from the Huragok whose data folder was {}: that one isn't running and no \
             longer names these servers",
            places::plain(servers).display(),
            stale.display()
        )),
    };
    let text = serde_json::json!({
        "data": ours.root().display().to_string(),
        "version": version,
        "claimed": now,
        "about": "This servers folder is looked after by the Huragok whose data folder is named above. Another Huragok \
                  refuses it while that one runs or still names it. Huragok writes this file: leave it be.",
    });
    let bytes = serde_json::to_string_pretty(&text).unwrap_or_default();
    crate::handover::write_whole(&servers.join(CLAIM), bytes.as_bytes())
        .map_err(|error| format!("couldn't claim the servers folder {} ({error})", servers.display()))?;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("huragok-claim-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn database_naming(data: &DataFolder, servers: &Path) {
        std::fs::create_dir_all(data.root()).unwrap();
        let mut store = crate::store::Store::open(data, false).unwrap();
        let value = serde_json::Value::String(places::servers_setting_text(data.root(), servers)).to_string();
        store.set_setting("", "servers_folder", &value, 1);
    }

    #[test]
    fn a_servers_folder_is_one_huragoks_while_it_runs_or_still_names_it_and_a_stale_claim_is_taken_back() {
        let root = root("stands");
        let servers = root.join("servers");
        std::fs::create_dir_all(&servers).unwrap();
        let (a, b) = (DataFolder::new(&root.join("a")), DataFolder::new(&root.join("b")));
        // Unclaimed: the first takes it, and it's its own from then on
        assert_eq!(take(&servers, &a, "0.8.0", 1), Ok(None));
        assert_eq!(holder(&servers, &a), Holder::Ours);
        assert_eq!(claimant(&servers).map(|data| places::plain(&data)), Some(a.root().to_path_buf()));
        // A's data folder gone (nothing names it, nothing runs): stale, and B takes it back, saying so
        let said = take(&servers, &b, "0.8.0", 2).unwrap().unwrap();
        assert!(said.contains("took over the servers folder") && said.contains(&a.root().display().to_string()), "{said}");
        // B running: A refused, naming B and saying it runs
        database_naming(&b, &servers);
        let lock = crate::lock::take(&b).unwrap();
        let why = take(&servers, &a, "0.8.0", 3).unwrap_err();
        assert!(why.contains(&b.root().display().to_string()) && why.contains("it's running now"), "{why}");
        // B stopped (its lock let go, as a crash lets go too), its settings still naming these servers: still B's
        drop(lock);
        let why = refusal(&servers, &a).unwrap();
        assert!(why.contains("isn't running, but its settings name this servers folder"), "{why}");
        assert_eq!(holder(&servers, &b), Holder::Ours, "and B's own, coming back after a crash");
        // B moved to other servers: stale, A takes it back
        let other = root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        database_naming(&b, &other);
        assert!(take(&servers, &a, "0.8.0", 4).unwrap().is_some());
        assert_eq!(holder(&servers, &a), Holder::Ours);
        // A servers folder that isn't there: nothing claimed
        assert_eq!(take(&root.join("not-there"), &a, "0.8.0", 5), Ok(None));
        assert!(!root.join("not-there").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_portable_copys_claim_follows_its_relative_setting() {
        // A portable copy names its servers relative to its folder: read back where its data folder is
        let root = root("relative");
        let portable = root.join("Portable");
        let data = DataFolder::new(&portable.join(places::PORTABLE_DATA));
        let servers = portable.join("huragok-servers");
        std::fs::create_dir_all(&servers).unwrap();
        database_naming(&data, &servers);
        take(&servers, &data, "0.8.0", 1).unwrap();
        let other = DataFolder::new(&root.join("other"));
        assert!(refusal(&servers, &other).is_some_and(|why| why.contains("its settings name this servers folder")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
