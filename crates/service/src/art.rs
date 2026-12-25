//! The window's art and sounds, kept in the database (D40, P43; D13: no loose files). Huragok's own art is drawn in
//! code and its own alert sound (Two lamps, as picked, made by `tools/alert-sounds/make.py`) ships inside the
//! window (`gui::theme::ALERT_SOUND`), so they need no row: a row is the host's own file loaded in place of
//! one (`own`), or an entry of a pack (`pack:<name>@<version>`). A pack, the separate Halo pack among them, is simply a
//! set of entries here: [`put`] each, [`remove_pack`] to take it off again. Downloading one (a pinned version, its
//! SHA-256 checked, offered at setup) waits until the host has a pack to offer.
//!
//! A file is taken by what it is, never by its name: its first bytes say PNG or JPEG for an image, WAV for a sound,
//! and anything else is refused, as is anything over [`LARGEST`]. A sound is WAV alone because the window plays it
//! with the system's own player (as picked, B), which takes WAV everywhere; an Ogg, MP3 or FLAC is known by
//! its first bytes so the refusal can say what it is.

use std::path::Path;

use db::rusqlite::{self, Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// What a slot holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A picture (PNG or JPEG).
    Image,
    /// A sound (WAV, Ogg, MP3 or FLAC).
    Sound,
}

impl Kind {
    /// The word stored.
    pub const fn word(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Sound => "sound",
        }
    }
}

/// Something the window draws or plays that the host may put their own in place of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Its key: `mark`, `face.happy`, `sound.alert`.
    pub key: &'static str,
    /// What it holds.
    pub kind: Kind,
    /// What it is, in plain words.
    pub what: &'static str,
}

const fn slot(key: &'static str, kind: Kind, what: &'static str) -> Slot {
    Slot { key, kind, what }
}

/// Every slot, in the order the Huragok page lists them.
pub const SLOTS: [Slot; 13] = [
    slot("mark", Kind::Image, "Huragok's mark, on About"),
    slot("face.happy", Kind::Image, "the Superintendent's [^_^]: servers up, players on"),
    slot("face.neutral", Kind::Image, "its [o_o]: a server starting"),
    slot("face.bored", Kind::Image, "its [-_-]: servers up, nobody on"),
    slot("face.confused", Kind::Image, "its [o_O]: a countdown or a restart"),
    slot("face.sad", Kind::Image, "its [;_;]: a server crashed"),
    slot("face.angry", Kind::Image, "its [>_<]: a server FAULTED"),
    slot("face.sleeping", Kind::Image, "its [-.-]: every server stopped"),
    slot("face.off", Kind::Image, "its [   ]: Huragok isn't answering"),
    slot("sound.alert", Kind::Sound, "the alert sound: a crash, a call for staff (Huragok's own: Two lamps)"),
    slot("boot.huragok", Kind::Image, "the boot's first scene: Huragok, which builds and mends"),
    slot("boot.superintendent", Kind::Image, "the boot's second scene: the Superintendent, which keeps the servers running"),
    slot("boot.vergil", Kind::Image, "the boot's third scene: Vergil, which watches over the players"),
];

/// The largest file taken, in bytes.
pub const LARGEST: usize = 4 * 1024 * 1024;

/// What's kept in a slot (its bytes apart).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtRow {
    /// The slot.
    pub slot: String,
    /// `image` or `sound`.
    pub kind: String,
    /// The file's name as it was loaded.
    pub name: String,
    /// What it is: `image/png`, `audio/wav`…
    pub media: String,
    /// How big, in bytes.
    pub size: i64,
    /// Its SHA-256, in hex.
    pub sha256: String,
    /// `own`, or `pack:<name>@<version>`.
    pub source: String,
    /// When it was put in (seconds since 1970).
    pub added: i64,
}

/// A slot's file, for the window to draw or play: its bytes in base64.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtFile {
    /// The slot.
    pub slot: String,
    /// What it is.
    pub media: String,
    /// Its SHA-256, in hex.
    pub sha256: String,
    /// Its bytes, in base64.
    pub data: String,
}

/// Whether the store takes `bytes` in the slot `key` now, as [`put`] would: a slot it knows, at most [`LARGEST`],
/// what the slot holds, and a sound in WAV. An import's rows are checked so: one from an older Huragok (an MP3 alert)
/// or a slot this one doesn't have is left out.
pub fn takes(key: &str, bytes: &[u8]) -> bool {
    let Some(slot) = slot_named(key) else { return false };
    bytes.len() <= LARGEST && sniff(bytes).is_some_and(|(kind, media)| kind == slot.kind && (kind != Kind::Sound || media == "audio/wav"))
}

/// The slot with this key.
pub fn slot_named(key: &str) -> Option<Slot> {
    SLOTS.into_iter().find(|slot| slot.key == key.trim())
}

/// What the bytes are, by their first bytes: (kind, media type).
pub fn sniff(bytes: &[u8]) -> Option<(Kind, &'static str)> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some((Kind::Image, "image/png"))
    } else if starts(&[0xff, 0xd8, 0xff]) {
        Some((Kind::Image, "image/jpeg"))
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        Some((Kind::Sound, "audio/wav"))
    } else if starts(b"OggS") {
        Some((Kind::Sound, "audio/ogg"))
    } else if starts(b"fLaC") {
        Some((Kind::Sound, "audio/flac"))
    } else if starts(b"ID3") || (bytes.len() > 1 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0) {
        Some((Kind::Sound, "audio/mpeg"))
    } else {
        None
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Puts `bytes` (a file called `name`) in `slot`, from `source` (`own`, or `pack:<name>@<version>`), in place of what
/// was there. Refused, saying why, when the slot isn't one, the file isn't what it holds, or it's too big.
pub fn put(conn: &Connection, slot: &str, name: &str, bytes: &[u8], source: &str, now: i64) -> Result<ArtRow, String> {
    let Some(slot) = slot_named(slot) else {
        let keys: Vec<&str> = SLOTS.iter().map(|s| s.key).collect();
        return Err(format!("'{}' isn't a place for art or a sound: it's one of {}", slot.trim(), keys.join(", ")));
    };
    if bytes.len() > LARGEST {
        return Err(format!("{name} is {} KB: at most {} KB is kept", bytes.len() / 1024, LARGEST / 1024));
    }
    let (kind, media) = match sniff(bytes) {
        Some(found) => found,
        None => return Err(format!("{name} isn't a PNG or JPEG picture, or a WAV sound")),
    };
    if kind != slot.kind {
        let wanted = if slot.kind == Kind::Image { "a picture (PNG or JPEG)" } else { "a sound (WAV)" };
        return Err(format!("{} takes {wanted}; {name} is {media}", slot.key));
    }
    if kind == Kind::Sound && media != "audio/wav" {
        return Err(format!("{name} is {media}: the window plays WAV sounds only (it uses the system's own player), so save it as WAV and load that"));
    }
    if source != "own" && !source.starts_with("pack:") {
        return Err(format!("'{source}' isn't where art comes from: own, or pack:<name>@<version>"));
    }
    let sha256 = hex(&Sha256::digest(bytes));
    conn.execute(
        "INSERT INTO art (slot, kind, name, media, bytes, sha256, source, added) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (slot) DO UPDATE SET kind = excluded.kind, name = excluded.name, media = excluded.media, bytes = excluded.bytes,
             sha256 = excluded.sha256, source = excluded.source, added = excluded.added",
        params![slot.key, kind.word(), name, media, bytes, sha256, source, now],
    )
    .map_err(|error| format!("couldn't keep it ({error})"))?;
    Ok(ArtRow { slot: slot.key.into(), kind: kind.word().into(), name: name.into(), media: media.into(), size: bytes.len() as i64, sha256, source: source.into(), added: now })
}

/// The host's own file for `slot`, read from `file` on this computer.
pub fn load(conn: &Connection, slot: &str, file: &Path, now: i64) -> Result<ArtRow, String> {
    let meta = std::fs::metadata(file).map_err(|error| format!("couldn't read {} ({error})", file.display()))?;
    if !meta.is_file() {
        return Err(format!("{} isn't a file", file.display()));
    }
    if meta.len() > LARGEST as u64 {
        return Err(format!("{} is {} KB: at most {} KB is kept", file.display(), meta.len() / 1024, LARGEST / 1024));
    }
    let bytes = std::fs::read(file).map_err(|error| format!("couldn't read {} ({error})", file.display()))?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    put(conn, slot, &name, &bytes, "own", now)
}

/// Takes `slot`'s file off: Huragok's own is used again. False when there was none.
pub fn remove(conn: &Connection, slot: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM art WHERE slot = ?1", params![slot.trim()])? > 0)
}

/// Takes off every entry of the pack called `pack` (whatever its version). How many went.
pub fn remove_pack(conn: &Connection, pack: &str) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM art WHERE source LIKE ?1", params![format!("pack:{}@%", pack.trim())])
}

/// What's kept, slot by slot, in [`SLOTS`]' order.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ArtRow>> {
    let mut statement = conn.prepare("SELECT slot, kind, name, media, length(bytes), sha256, source, added FROM art")?;
    let mut rows: Vec<ArtRow> = statement
        .query_map([], |r| {
            Ok(ArtRow { slot: r.get(0)?, kind: r.get(1)?, name: r.get(2)?, media: r.get(3)?, size: r.get(4)?, sha256: r.get(5)?, source: r.get(6)?, added: r.get(7)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.sort_by_key(|row| SLOTS.iter().position(|s| s.key == row.slot).unwrap_or(usize::MAX));
    Ok(rows)
}

/// A slot's file, its bytes in base64; `None` when Huragok's own is used.
pub fn get(conn: &Connection, slot: &str) -> rusqlite::Result<Option<ArtFile>> {
    use base64::Engine;
    conn.query_row("SELECT media, sha256, bytes FROM art WHERE slot = ?1", params![slot.trim()], |r| {
        let bytes: Vec<u8> = r.get(2)?;
        Ok(ArtFile { slot: slot.trim().into(), media: r.get(0)?, sha256: r.get(1)?, data: base64::engine::general_purpose::STANDARD.encode(bytes) })
    })
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const WAV: &[u8] = b"RIFF\x24\0\0\0WAVEfmt ";

    #[test]
    fn a_file_is_taken_by_what_it_is_for_a_slot_that_holds_it() {
        let db = db::Db::open_in_memory().unwrap();
        let c = db.conn();
        let row = put(c, "face.happy", "happy.png", PNG, "own", 100).unwrap();
        assert_eq!((row.kind.as_str(), row.media.as_str(), row.size), ("image", "image/png", PNG.len() as i64));
        assert_eq!(row.sha256.len(), 64);
        put(c, "sound.alert", "chime.wav", WAV, "own", 101).unwrap();
        // A sound that isn't WAV is refused, saying what it is and what to do
        let mp3 = put(c, "sound.alert", "chime.mp3", b"ID3\x04\0\0\0\0\0\0", "own", 101).unwrap_err();
        assert!(mp3.contains("chime.mp3 is audio/mpeg") && mp3.contains("save it as WAV"), "{mp3}");
        assert!(put(c, "sound.alert", "chime.ogg", b"OggS\0\0\0\0", "own", 101).unwrap_err().contains("WAV sounds only"));
        // Refused, saying why
        assert!(put(c, "sound.alert", "face.png", PNG, "own", 1).unwrap_err().contains("takes a sound"));
        assert!(put(c, "mark", "notes.txt", b"hello", "own", 1).unwrap_err().contains("isn't a PNG or JPEG picture"));
        assert!(put(c, "boot.ring", "x.png", PNG, "own", 1).unwrap_err().contains("isn't a place for art"));
        assert!(put(c, "mark", "huge.png", &[PNG, &vec![0u8; LARGEST]].concat(), "own", 1).unwrap_err().contains("at most"));
        assert_eq!(list(c).unwrap().iter().map(|r| r.slot.as_str()).collect::<Vec<_>>(), ["face.happy", "sound.alert"]);
        // Its bytes come back whole
        use base64::Engine;
        let file = get(c, "face.happy").unwrap().unwrap();
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(file.data).unwrap(), PNG);
        assert_eq!(get(c, "mark").unwrap(), None, "Huragok's own: nothing kept");
        // Another file in its place; taken off, Huragok's own again
        put(c, "face.happy", "happier.png", PNG, "own", 102).unwrap();
        assert_eq!(list(c).unwrap()[0].name, "happier.png");
        assert!(remove(c, "face.happy").unwrap());
        assert!(!remove(c, "face.happy").unwrap());
    }

    #[test]
    fn a_pack_is_a_set_of_entries_and_goes_as_one() {
        let db = db::Db::open_in_memory().unwrap();
        let c = db.conn();
        put(c, "face.happy", "happy.png", PNG, "pack:halo@1.0.0", 1).unwrap();
        put(c, "face.sad", "sad.png", PNG, "pack:halo@1.0.0", 1).unwrap();
        put(c, "mark", "mine.png", PNG, "own", 1).unwrap();
        assert!(put(c, "mark", "x.png", PNG, "the internet", 1).is_err());
        assert_eq!(remove_pack(c, "halo").unwrap(), 2);
        assert_eq!(list(c).unwrap().len(), 1, "the host's own stays");
    }

    #[test]
    fn the_hosts_own_file_is_read_from_where_they_say() {
        let db = db::Db::open_in_memory().unwrap();
        let folder = std::env::temp_dir().join(format!("huragok-art-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("mark.png");
        std::fs::write(&file, PNG).unwrap();
        assert_eq!(load(db.conn(), "mark", &file, 5).unwrap().name, "mark.png");
        assert!(load(db.conn(), "mark", &folder.join("nothing.png"), 5).unwrap_err().starts_with("couldn't read"));
        assert!(load(db.conn(), "mark", &folder, 5).unwrap_err().ends_with("isn't a file"));
        std::fs::remove_dir_all(&folder).ok();
    }
}
