//! The stand-ins the Python version's copies of the reports carry instead of player IDs (its `tempdiscord.Scrubber`):
//! `P-` and the first 10 letters of sha256(key + the ID in lower case), the key `records/temp-discord.key`, which the
//! exporter brings over as `secrets.standin_key`. The reports it brought over (`meta.python_game_reports`) are read
//! with each stand-in turned back into the ID of someone Huragok has seen join, as the Python version's backfill did
//! (`stats.real_ids`).

use std::collections::HashMap;

use db::rusqlite::{Connection, OptionalExtension, Result};
use sha2::{Digest, Sha256};

use crate::report::live_id;

/// The secret the stand-ins were made with.
pub const SECRET: &str = "standin_key";

/// One player's stand-in, with this key.
pub fn stand_in(key: &[u8], player_id: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(key);
    hash.update(player_id.to_ascii_lowercase().as_bytes());
    let digest = hash.finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("P-{}", &hex[..10])
}

/// Whether a text is a stand-in: `P-` and 10 letters and digits (a-f).
pub fn is_stand_in(text: &str) -> bool {
    text.len() == 12 && text.starts_with("P-") && text[2..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The stand-ins of everyone Huragok has seen, turned back into their IDs.
#[derive(Clone, Debug, Default)]
pub struct StandIns {
    back: HashMap<String, String>,
}

impl StandIns {
    /// The stand-ins `key` makes of these player IDs.
    pub fn new<'a>(key: &[u8], known: impl IntoIterator<Item = &'a str>) -> StandIns {
        let back = known.into_iter().map(|id| (stand_in(key, id), id.to_ascii_lowercase())).collect();
        StandIns { back }
    }

    /// The stand-ins of every player in the database, made with its `standin_key` (none without one).
    pub fn of(conn: &Connection) -> Result<StandIns> {
        let key: Option<Vec<u8>> =
            conn.query_row("SELECT value FROM secrets WHERE name = ?1", [SECRET], |row| row.get(0)).optional()?;
        let Some(key) = key.filter(|key| key.len() >= 16) else { return Ok(StandIns::default()) };
        let mut statement = conn.prepare("SELECT player_id FROM players")?;
        let ids: Vec<String> = statement.query_map([], |row| row.get(0))?.collect::<Result<_>>()?;
        Ok(StandIns::new(&key, ids.iter().map(String::as_str)))
    }

    /// An ID as the copies give it: a stand-in for someone seen joining, or a whole ID (the copies before 0.6.0 kept
    /// those as they were, where the service keyed its answer by them); anyone else is nobody.
    pub fn real(&self, found: &str) -> Option<String> {
        if is_stand_in(found) {
            return self.back.get(found).cloned();
        }
        live_id(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_is_the_python_versions_own() {
        // tempdiscord.Scrubber(b"k" * 32).stand_in("a" * 64), worked out by the Python version
        let key = [b'k'; 32];
        let alice = "a".repeat(64);
        let made = stand_in(&key, &alice);
        assert_eq!(made, "P-01ea57ce04");
        assert_eq!(stand_in(&key, &"b".repeat(64)), "P-b9806d2f2d");
        assert_eq!(made, stand_in(&key, &alice.to_uppercase()), "any case");
        assert!(is_stand_in(&made) && made.len() == 12);
        assert_ne!(stand_in(&[b'x'; 32], &alice), made, "another machine's key, other stand-ins");
    }
}
