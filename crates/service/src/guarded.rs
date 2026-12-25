//! The surface guards as the service runs them (D31, `design/surface-guards.md`): every reader of a server's
//! Project Reclaimer surfaces, and the one the service reads itself (supervision.json). Each server's unit keeps a
//! `surfaces::Guard` over [`READERS`]: what a reader meets that it doesn't know raises that reader's warning
//! (`reader-needs-update`), a server newer than a reader raises one line for them all (`readers-behind`), and the
//! server's row says which readers are unverified.

use serde_json::Value;
use surfaces::{Fields, Reader, Unexpected, Version};

/// This Huragok, as a kept reader warning says it: a newer one reads what the old one met afresh.
pub const HURAGOK: &str = env!("CARGO_PKG_VERSION");

/// The supervision.json reader.
pub static SUPERVISION_READER: Reader = Reader {
    id: "supervision.json",
    name: "supervision.json reader",
    reads: "each server's data/<server>/supervision.json",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// supervision.json's fields, as 0.10.12 and 0.10.15 write them (and 0.10.8, the hands-off tests of 21 November 2026).
pub const SUPERVISION_FIELDS: Fields =
    Fields { place: "supervision.json", known: &["supervisor", "worker", "worker_started", "crashes_in_row"] };

/// The stats-key.json reader: a server folder's stats key is what its servers are known by (E1, D14), so a release that
/// moved or renamed `public_key` would lose a renamed or moved server's tracking without a word (audit 2026-12-07, B13).
pub static STATS_KEY_READER: Reader = Reader {
    id: "stats-key.json",
    name: "stats-key.json reader",
    reads: "each server folder's data/stats-key.json (its public_key: what its servers are known by)",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// stats-key.json's fields, as 0.10.12 and 0.10.15 write them (checked 22 and 23 December 2026 on test servers'
/// files, names only: the seed is never read). Its `version` is 1.
pub const STATS_KEY_FIELDS: Fields = Fields { place: "stats-key.json", known: &["version", "seed", "public_key"] };

/// The reader of `dedicated check`'s words before a restart (`process::read_check`): its "Not ready" list, so a
/// running server's own ports, which 0.10.15's check names in use, don't refuse its restart (found in the hands-on
/// takeover test, 24 December 2026). Checked on 0.10.15's Linux build that day; 0.10.12's program holds the same words
/// (its strings, not run).
pub static CHECK_READER: Reader = Reader {
    id: "dedicated check",
    name: "dedicated check reader",
    reads: "what `dedicated check` says before a restart: its \"Not ready\" list, the server's own ports in it left out",
    verified: &[Version::new(0, 10, 15)],
};

/// Every reader a server's guard watches, and the warning checks as one more (their line folded into the readers'
/// one, decided 2 December 2026).
pub static READERS: [&Reader; 12] = [
    &rcon::READER,
    &serverlog::LOG_READER,
    &serverlog::OUTPUT_READER,
    &watchdog::status::READER,
    &SUPERVISION_READER,
    &STATS_KEY_READER,
    &crate::folders::CONFIG_READER,
    &CHECK_READER,
    &stats::report::READER,
    &warnings::playlists::READER,
    &discord::films::READER,
    &warnings::READER,
];

/// What a supervision.json holds that its reader doesn't know.
pub fn supervision_unexpected(value: &Value) -> Vec<Unexpected> {
    match value {
        Value::Object(fields) => SUPERVISION_FIELDS.check(fields.keys().map(String::as_str)),
        _ => vec![Unexpected::shape("supervision.json isn't a JSON object")],
    }
}

/// What a stats-key.json holds that its reader doesn't know: a field, a `version` but 1, or no `public_key` as text.
/// The seed's value is never looked at.
pub fn stats_key_unexpected(value: &Value) -> Vec<Unexpected> {
    let Value::Object(fields) = value else { return vec![Unexpected::shape("stats-key.json isn't a JSON object")] };
    let mut found = STATS_KEY_FIELDS.check(fields.keys().map(String::as_str));
    match fields.get("version") {
        None => {}
        Some(version) if version.as_i64() == Some(1) => {}
        Some(version) => found.push(Unexpected::shape(format!("stats-key.json's version is {version}, not 1"))),
    }
    if !fields.get("public_key").is_some_and(Value::is_string) {
        found.push(Unexpected::shape("stats-key.json has no public_key as text"));
    }
    found
}

/// Which readers are unverified, as the server's row says it (`""` with none): `unverified: status.json, console`.
pub fn shown(guard: &surfaces::Guard) -> String {
    let names: Vec<&str> = guard.unverified().iter().map(|reader| reader.name.strip_suffix(" reader").unwrap_or(reader.name)).collect();
    if names.is_empty() { String::new() } else { format!("unverified: {}", names.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn supervision_json_as_0_10_12_writes_it_is_known_and_another_field_is_named() {
        let file = json!({"supervisor": 51932, "worker": 67028, "worker_started": 1796277362, "crashes_in_row": 0});
        assert_eq!(supervision_unexpected(&file), vec![]);
        let newer = json!({"supervisor": 1, "worker": 2, "worker_started": 3, "crashes_in_row": 0, "hangs_in_row": 1});
        assert_eq!(supervision_unexpected(&newer), vec![Unexpected::field("supervision.json", "hangs_in_row")]);
        assert_eq!(supervision_unexpected(&json!([1])), vec![Unexpected::shape("supervision.json isn't a JSON object")]);
    }

    #[test]
    fn every_reader_is_guarded_once_and_its_row_says_which_are_unverified() {
        let mut ids: Vec<&str> = READERS.iter().map(|reader| reader.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), READERS.len(), "each reader once");
        let mut guard = surfaces::Guard::new(&READERS);
        guard.set_version(Version::parse("0.10.12"));
        assert_eq!(shown(&guard), "", "all verified on 0.10.12");
        guard.saw("status.json", Unexpected::field("status.json", "season"));
        assert_eq!(shown(&guard), "unverified: status.json");
        // 0.10.13 to 0.10.15: every reader checked on 0.10.15 covers them, but the game reports (none seen there)
        guard.set_version(Version::parse("0.10.13"));
        assert_eq!(shown(&guard), "unverified: game report");
        guard.set_version(Version::parse("0.10.16"));
        assert_eq!(
            shown(&guard),
            "unverified: console, server.log, output, status.json, supervision.json, stats-key.json, dedicated.toml, dedicated check, game report, playlist, films, warning checks"
        );
    }

    /// stats-key.json as 0.10.12 writes it is known; a field it doesn't know, another version, or its key gone or
    /// renamed is met and said, never a guess (audit 2026-12-07, B13).
    #[test]
    fn stats_key_json_as_0_10_12_writes_it_is_known_and_a_change_is_met() {
        let file = json!({"version": 1, "seed": "s", "public_key": "k"});
        assert_eq!(stats_key_unexpected(&file), vec![]);
        let renamed = json!({"version": 1, "seed": "s", "key": "k"});
        assert_eq!(
            stats_key_unexpected(&renamed),
            vec![Unexpected::field("stats-key.json", "key"), Unexpected::shape("stats-key.json has no public_key as text")]
        );
        let newer = json!({"version": 2, "seed": "s", "public_key": "k"});
        assert_eq!(stats_key_unexpected(&newer), vec![Unexpected::shape("stats-key.json's version is 2, not 1")]);
        assert_eq!(stats_key_unexpected(&json!("k")), vec![Unexpected::shape("stats-key.json isn't a JSON object")]);
    }
}
