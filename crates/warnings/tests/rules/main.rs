//! The warnings' rules, ported from the Python version's tests (`engine/tests/core/test_serverwarnings.py`, the
//! warnings in `content/test_gamefiles.py`, `content/test_filehealth.py`, `updates/test_program_handsoff.py`,
//! `window/test_manage_screens.py` and the others PORTED.md names), each named for its rule.

mod book;
mod catalogue;
mod checks;
mod skips;

use db::Db;
use warnings::{Book, Change, Finding};

/// A database with servers 1 (Alpha) and 2 (Bravo).
pub fn database() -> Db {
    let db = Db::open_in_memory().unwrap();
    for (id, name) in [(1, "Alpha"), (2, "Bravo")] {
        db.conn()
            .execute(
                "INSERT INTO servers (id, slug, folder, name, added) VALUES (?1, ?2, ?2, ?2, 0)",
                db::rusqlite::params![id, name],
            )
            .unwrap();
    }
    db
}

/// The ids of the warnings a server has now, in the order they're shown.
pub fn ids(book: &Book, server: i64) -> Vec<String> {
    book.of(server).into_iter().map(|shown| shown.warning.id).collect()
}

/// The ids raised among changes.
pub fn raised(changes: &[Change]) -> Vec<String> {
    changes.iter().filter_map(|c| if let Change::Raised(w) = c { Some(w.id.clone()) } else { None }).collect()
}

/// The ids cleared among changes.
pub fn cleared(changes: &[Change]) -> Vec<String> {
    changes.iter().filter_map(|c| if let Change::Cleared(w) = c { Some(w.id.clone()) } else { None }).collect()
}

/// A finding's words filled: none of its `{fields}` left out.
pub fn whole(finding: &Finding) {
    let rule = warnings::rule_of(finding.rule).unwrap_or_else(|| panic!("{} isn't in the catalogue", finding.rule));
    for words in [rule.text, rule.fix] {
        let filled = warnings::catalogue::fill(words, &finding.fields);
        assert!(!filled.contains('{'), "{}: a field its words take wasn't given: {filled}", finding.rule);
    }
}
