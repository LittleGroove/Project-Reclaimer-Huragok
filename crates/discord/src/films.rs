//! A game's theater film (D21: Discord is Huragok's free storage). What Project Reclaimer does, from its hosting docs
//! ("Server films", read 2 December 2026) and seen on hidden test servers of 0.10.12 and 0.10.15 (23 December 2026,
//! `design/surface-guards.md`):
//!
//! - **Off until the host turns it on**: `film_recording = true` in `[defaults]` or a `[[server]]` block of
//!   `dedicated.toml` (with `film_keep`, the newest kept, 25, and `film_max_mb`, 2048). A change counts from the
//!   next game.
//! - **Where**: `data/<server>/films` in the server's folder. Only finished films reach it (a server stopped
//!   mid-game leaves none cut short, nor does a film a slow disk stopped), and a game under 10 seconds isn't kept.
//! - **Its name is its game's**: `Slayer on Guardian.film` (0.10.12: `Custom Slayer on Guardian.film`), and the same
//!   game again `Slayer on Guardian (2).film`. Once the oldest go (`film_keep`), a name can come back: a film is told
//!   from another by its SHA-256 as well as its name ([`Film::key`]).
//! - **Beside each film**, `<film>.hash.json` (`film_bytes`, `film_sha256`, `body_offset`, `body_bytes`,
//!   `body_sha256`; the docs' "size" is `film_bytes`) and `<film>.facts.json` (`game`, `release`, `map`, `mode`,
//!   `ended_at`, `seconds`, `players`, `report_game_id`; `mode` was empty on both, `report_game_id` null on 0.10.12).
//! - **Size**: about 0.1 MB a player-minute: a 10-minute game of 16 is about 16 MB, over the 10 MiB a post takes in
//!   a Discord that isn't boosted (then it's named in the post and left out).
//! - **A film and its game**: reports to the stats service don't name films. So a game's film is the one whose game
//!   ended closest to the game's end (its facts' `ended_at`, else when it was written; within a minute before it and
//!   five after), whole (its size as its `.hash.json` says), and not already a game's. The game's post waits up to
//!   [`WAIT_SECONDS`] for it to land.
//!
//! **Guarded (D31):** [`READER`], verified on what 0.10.12 and 0.10.15 wrote. What [`unexpected`] finds in the newest
//! `.hash.json` and `.facts.json` it doesn't know (a field, no size, an `ended_at` that isn't a time) goes to the
//! server's guard as a file read whole, once a minute: the reader reads around it and says it needs an update.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Map, Value};
use surfaces::{Fields, Reader, Unexpected, Version};

/// How long a game's post waits for its film to land, after the game ended.
pub const WAIT_SECONDS: i64 = 90;
/// A film written this long before its game's end can still be its (the clocks of two programs).
const BEFORE: i64 = 60;
/// Or this long after (a big film written out).
const AFTER: i64 = 300;

/// The films reader (D31; the audit of 7 December 2026, C14).
pub static READER: Reader = Reader {
    id: "films",
    name: "films reader",
    reads: "each server's films folder (data/<server>/films): its films, their .hash.json and .facts.json",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// A film's `.hash.json`, as 0.10.12 and 0.10.15 write it.
pub const HASH: Fields =
    Fields { place: "a film's .hash.json", known: &["film_bytes", "film_sha256", "body_offset", "body_bytes", "body_sha256"] };
/// A film's `.facts.json`, as 0.10.12 and 0.10.15 write it.
pub const FACTS: Fields = Fields {
    place: "a film's .facts.json",
    known: &["game", "release", "map", "mode", "ended_at", "seconds", "players", "report_game_id"],
};
/// What follows a film's name in the files beside it.
const BESIDE: [&str; 2] = [".hash.json", ".facts.json"];

/// A film on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Film {
    /// Its file's name.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// Its size, in bytes.
    pub size: u64,
    /// Its SHA-256, as its `.hash.json` says it.
    pub sha256: Option<String>,
}

impl Film {
    /// What tells it from every other film of its server, for "already a game's": its name, and its SHA-256 when it's
    /// known (a name comes back once the film first given it is gone).
    pub fn key(&self) -> String {
        match &self.sha256 {
            Some(sha) => format!("{}:{sha}", self.name),
            None => self.name.clone(),
        }
    }
}

/// The films folder of a server, when it records them: `data/<server>/films` in its folder, `<server>` its data
/// name (what `--data-dir` names: its name in lower case, a dash for anything else), or the one films folder there.
pub fn folder_of(server_folder: &Path, name: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(server_folder.join("dedicated.toml")).ok()?;
    let doc: toml::Table = text.parse().ok()?;
    let block = doc.get("server").and_then(toml::Value::as_array).and_then(|blocks| blocks.iter().find(|b| b.get("name").and_then(toml::Value::as_str) == Some(name)));
    let on = block
        .and_then(|b| b.get("film_recording"))
        .or_else(|| doc.get("defaults").and_then(|d| d.get("film_recording")))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false);
    if !on {
        return None;
    }
    let data = server_folder.join("data");
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let named = data.join(slug.trim_matches('-')).join("films");
    if named.is_dir() {
        return Some(named);
    }
    let found: Vec<PathBuf> = std::fs::read_dir(&data).map(|dir| dir.flatten().map(|e| e.path().join("films")).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    if found.len() == 1 { found.into_iter().next() } else { Some(named) }
}

/// A film's file, not one of the files beside it.
fn is_film(name: &str) -> bool {
    !BESIDE.iter().any(|beside| name.ends_with(beside)) && !name.ends_with(".temp")
}

/// A JSON object beside a film (`.hash.json`, `.facts.json`), when it's there and reads.
fn beside(path: &Path, what: &str) -> Option<Map<String, Value>> {
    let text = std::fs::read_to_string(PathBuf::from(format!("{}{what}", path.display()))).ok()?;
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(fields)) => Some(fields),
        _ => None,
    }
}

/// The size a `.hash.json` says: `film_bytes` (0.10.12 and 0.10.15), or `size` (as the docs put it).
fn said_size(hash: &Map<String, Value>) -> Option<u64> {
    hash.get("film_bytes").or_else(|| hash.get("size")).and_then(Value::as_u64)
}

/// The film that goes with a game that ended at `ended` (seconds since 1970), among those `taken` doesn't claim (by
/// [`Film::key`]).
pub fn film_for(folder: &Path, ended: i64, taken: &dyn Fn(&str) -> bool) -> Option<Film> {
    let mut best: Option<(i64, Film)> = None;
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_film(&name) || !path.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        // Whole: its `.hash.json` is there and gives the size it has (a film being written isn't in `films` yet, but
        // a size checked costs nothing)
        let Some(hash) = beside(&path, ".hash.json") else { continue };
        if said_size(&hash).is_some_and(|said| said != meta.len()) {
            continue;
        }
        let written = meta.modified().ok().and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        let its_end = beside(&path, ".facts.json").and_then(|facts| facts.get("ended_at").and_then(Value::as_i64)).unwrap_or(written);
        if its_end < ended - BEFORE || its_end > ended + AFTER {
            continue;
        }
        let sha256 = hash.get("film_sha256").and_then(Value::as_str).map(str::to_string);
        let film = Film { name, path, size: meta.len(), sha256 };
        if taken(&film.key()) {
            continue;
        }
        let distance = (its_end - ended).abs();
        if best.as_ref().is_none_or(|(d, _)| distance < *d) {
            best = Some((distance, film));
        }
    }
    best.map(|(_, film)| film)
}

/// What the films reader doesn't know in a films folder: the newest `.hash.json` and `.facts.json` there, against what
/// 0.10.12 and 0.10.15 wrote (no folder, or no film yet: nothing).
pub fn unexpected(folder: &Path) -> Vec<Unexpected> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut newest: [Option<(SystemTime, PathBuf)>; 2] = [None, None];
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(at) = BESIDE.iter().position(|beside| name.ends_with(beside)) else { continue };
        let Some(written) = entry.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
        if newest[at].as_ref().is_none_or(|(when, _)| written > *when) {
            newest[at] = Some((written, entry.path()));
        }
    }
    let mut found = Vec::new();
    for (at, kept) in newest.iter().enumerate() {
        let Some((_, path)) = kept else { continue };
        let (fields, what) = if at == 0 { (HASH, "a film's .hash.json") } else { (FACTS, "a film's .facts.json") };
        let Ok(text) = std::fs::read_to_string(path) else { continue }; // caught mid-write or gone: looked at again
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(&text) else {
            found.push(Unexpected::shape(format!("{what} isn't a JSON object")));
            continue;
        };
        found.extend(fields.check(object.keys().map(String::as_str)));
        if at == 0 && said_size(&object).is_none() {
            found.push(Unexpected::shape("a film's .hash.json says no size (film_bytes)"));
        }
        if at == 1 && object.get("ended_at").is_some_and(|v| v.as_i64().is_none() && !v.is_null()) {
            found.push(Unexpected::shape("a film's .facts.json's ended_at isn't a time"));
        }
    }
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join("huragok-discord-films").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// A film of `bytes` written at `at`, with a `.hash.json` saying `hash_size` (as 0.10.15 writes it) when given.
    fn film(dir: &Path, name: &str, bytes: usize, at: i64, hash_size: Option<usize>) {
        let path = dir.join(name);
        std::fs::write(&path, vec![7u8; bytes]).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at as u64)).unwrap();
        if let Some(size) = hash_size {
            let hash = serde_json::json!({"film_bytes": size, "film_sha256": format!("{name}-sha"), "body_offset": 65044,
                "body_bytes": 1, "body_sha256": "x"});
            std::fs::write(dir.join(format!("{name}.hash.json")), hash.to_string()).unwrap();
        }
    }

    /// Its `.facts.json`, as 0.10.15 writes it, saying its game ended at `ended_at`.
    fn facts(dir: &Path, name: &str, ended_at: i64) {
        let facts = serde_json::json!({"game": "halo3", "release": "0.10.15", "map": "guardian", "mode": "", "ended_at": ended_at,
            "seconds": 176, "players": [], "report_game_id": "de6eab6e-d1ea-4b4e-8079-aa9bf0838fd5"});
        std::fs::write(dir.join(format!("{name}.facts.json")), facts.to_string()).unwrap();
    }

    #[test]
    fn a_games_film_is_the_whole_one_closest_to_its_end_not_already_anothers() {
        let dir = folder("closest");
        let ended = 1_800_000_000;
        film(&dir, "a.film", 10, ended - 400, Some(10)); // the game before
        film(&dir, "b.film", 20, ended + 4, Some(20)); // this game's
        facts(&dir, "b.film", ended + 4);
        film(&dir, "c.film", 30, ended + 30, Some(31)); // not whole yet
        film(&dir, "d.film", 40, ended + 3, None); // no hash yet
        let found = film_for(&dir, ended, &|_| false).unwrap();
        assert_eq!((found.name.as_str(), found.size, found.key()), ("b.film", 20, "b.film:b.film-sha".to_string()));
        assert!(film_for(&dir, ended, &|key| key == "b.film:b.film-sha").is_none(), "one already a game's is never another's");
        assert!(film_for(&dir, ended - 10_000, &|_| false).is_none(), "none near that game's end");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_name_that_comes_back_is_another_film_and_its_facts_say_when_its_game_ended() {
        // 0.10.15, 23 December 2026: the same game again was `Slayer on Guardian (2).film`; once the oldest go, the
        // first name is free again. Its facts' ended_at is its game's end, whenever the file was written
        let dir = folder("again");
        let ended = 1_800_000_000;
        film(&dir, "Slayer on Guardian.film", 20, ended + 200, Some(20));
        facts(&dir, "Slayer on Guardian.film", ended + 2);
        let posted_weeks_ago = "Slayer on Guardian.film:an-older-film-sha";
        let found = film_for(&dir, ended, &|key| key == posted_weeks_ago).expect("another film of the same name");
        assert_eq!(found.name, "Slayer on Guardian.film");
        // Its game ended 2 s after this one: closer than a film written 4 s after it but whose game ended long before
        film(&dir, "Slayer on Narrows.film", 20, ended + 4, Some(20));
        facts(&dir, "Slayer on Narrows.film", ended - 500);
        assert_eq!(film_for(&dir, ended, &|_| false).unwrap().name, "Slayer on Guardian.film");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_0_10_12_and_0_10_15_write_beside_a_film_is_known_and_anything_else_is_said() {
        let dir = folder("known");
        assert!(unexpected(&dir).is_empty(), "no film yet: nothing");
        // As 0.10.15 wrote them on 23 December 2026 (0.10.12's the same, its report_game_id null)
        std::fs::write(dir.join("Slayer on Guardian.film"), b"x").unwrap();
        std::fs::write(
            dir.join("Slayer on Guardian.film.hash.json"),
            r#"{"film_bytes": 1895155, "film_sha256": "135b83f6", "body_offset": 65044, "body_bytes": 908435, "body_sha256": "c9a7d745"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("Slayer on Guardian.film.facts.json"),
            r#"{"game": "halo3", "release": "0.10.12", "map": "guardian", "mode": "", "ended_at": 1798030819, "seconds": 13, "players": [], "report_game_id": null}"#,
        )
        .unwrap();
        assert_eq!(unexpected(&dir), vec![]);
        assert!(!is_film("Slayer on Guardian.film.facts.json") && !is_film("x.film.hash.json") && is_film("Slayer on Guardian (2).film"));
        // A newer program's: a field it doesn't know, no size
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("b.film.hash.json"), r#"{"bytes": 3, "film_sha256": "y"}"#).unwrap();
        assert_eq!(
            unexpected(&dir),
            vec![Unexpected::field("a film's .hash.json", "bytes"), Unexpected::shape("a film's .hash.json says no size (film_bytes)")]
        );
        assert_eq!(READER.newest(), Version::new(0, 10, 15));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn films_are_looked_for_only_where_recording_is_on_in_the_servers_data_folder() {
        let dir = folder("where");
        std::fs::write(dir.join("dedicated.toml"), "[defaults]\nfilm_recording = false\n\n[[server]]\nname = \"LZ Night Test\"\nport = 46180\nfilm_recording = true\n\n[[server]]\nname = \"Other\"\nport = 46181\n").unwrap();
        assert_eq!(folder_of(&dir, "LZ Night Test"), Some(dir.join("data").join("lz-night-test").join("films")));
        assert_eq!(folder_of(&dir, "Other"), None, "off in [defaults], and its block doesn't turn it on");
        std::fs::create_dir_all(dir.join("data").join("lz-night-srv").join("films")).unwrap();
        assert_eq!(folder_of(&dir, "LZ Night Test"), Some(dir.join("data").join("lz-night-srv").join("films")), "the one films folder there");
        let _ = std::fs::remove_dir_all(dir);
    }
}
