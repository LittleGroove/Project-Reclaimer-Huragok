//! How a server is known (05, E1, X10): by its folder's stats key, never its name; by its folder until the key
//! exists; a copy held, a move followed.

use db::Db;
use service::folders::{Found, Scan};
use service::identity::{self, Known};

use crate::harness::{Servers, named};

const NOW: i64 = 1_800_000_000;

fn id(known: Known) -> i64 {
    match known {
        Known::Server(id) => id,
        Known::Held(why) => panic!("held: {why}"),
    }
}

fn identify(db: &Db, scan: &Scan, name: &str) -> Known {
    identity::identify(db.conn(), named(scan, name), &scan.servers, NOW).unwrap()
}

fn row(db: &Db, id: i64) -> identity::Row {
    identity::row(db.conn(), id).unwrap().unwrap()
}

#[test]
fn a_server_is_known_by_its_stats_key_and_a_rename_changes_its_name_alone() {
    let servers = Servers::new("by-key");
    let folder = servers.server("Lobby", "Old Name", 46460);
    servers.key(&folder, "KEY-1");
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Old Name"));
    assert_eq!(id(identify(&db, &servers.scan(), "Old Name")), first, "found again: the same row");
    servers.server("Lobby", "New Name", 46460);
    let scan = servers.scan();
    assert_eq!(id(identify(&db, &scan, "New Name")), first, "renamed: still the same server");
    let renamed = row(&db, first);
    assert_eq!((renamed.name.as_str(), renamed.slug.as_str()), ("New Name", "new-name"));
    assert_eq!(identity::all(db.conn()).unwrap().len(), 1, "nothing else rewritten, nothing added");
}

#[test]
fn a_new_server_is_known_by_its_folder_until_its_key_appears_then_the_key_is_recorded() {
    let servers = Servers::new("key-later");
    let folder = servers.server("Fresh", "Fresh", 46461);
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Fresh"));
    assert_eq!(row(&db, first).stats_key, None);
    assert_eq!(id(identify(&db, &servers.scan(), "Fresh")), first, "by folder and slug meanwhile");
    servers.key(&folder, "KEY-NEW");
    assert_eq!(id(identify(&db, &servers.scan(), "Fresh")), first);
    assert_eq!(row(&db, first).stats_key.as_deref(), Some("KEY-NEW"), "recorded as soon as it appears");
    assert_eq!(identity::by_key(db.conn(), "KEY-NEW", "fresh").unwrap(), Some(first));
}

#[test]
fn a_server_renamed_before_its_key_exists_is_still_the_same_server() {
    let servers = Servers::new("rename-early");
    servers.server("Lobby", "Before", 46462);
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Before"));
    servers.server("Lobby", "After", 46462);
    assert_eq!(id(identify(&db, &servers.scan(), "After")), first);
}

#[test]
fn a_copied_folder_is_held_and_never_taken_for_the_first() {
    let servers = Servers::new("copy");
    let original = servers.server("Original", "Slayer", 46463);
    servers.key(&original, "KEY-SAME");
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Slayer"));
    let copy = servers.server("Original - Copy", "Slayer Two", 46464);
    servers.key(&copy, "KEY-SAME"); // its data folder copied too
    let scan = servers.scan();
    match identify(&db, &scan, "Slayer Two") {
        Known::Held(why) => assert!(why.contains("a copy of that folder?") && why.contains("stats-key.json"), "{why}"),
        Known::Server(id) => panic!("taken as server {id}"),
    }
    assert_eq!(id(identify(&db, &scan, "Slayer")), first, "the first stays itself");
    assert_eq!(identity::all(db.conn()).unwrap().len(), 1);
}

#[test]
fn a_moved_folder_keeps_its_server() {
    let servers = Servers::new("moved");
    let old = servers.server("Old Folder", "Mover", 46465);
    servers.key(&old, "KEY-MOVER");
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Mover"));
    let new = servers.path().join("New Folder");
    std::fs::rename(&old, &new).unwrap();
    let scan = servers.scan();
    assert_eq!(id(identify(&db, &scan, "Mover")), first);
    assert_eq!(row(&db, first).folder, named(&scan, "Mover").folder);
}

#[test]
fn one_folder_of_several_servers_tells_them_apart_by_slug() {
    let servers = Servers::new("several");
    let folder = servers.folder(
        "Pair",
        "[rcon]\npassword = \"a-password\"\n\n[[server]]\nname = \"Alpha\"\nport = 46466\n\n[[server]]\nname = \"Bravo\"\nport = 46467\n",
    );
    servers.key(&folder, "KEY-PAIR");
    let db = Db::open_in_memory().unwrap();
    let scan = servers.scan();
    let (alpha, bravo) = (id(identify(&db, &scan, "Alpha")), id(identify(&db, &scan, "Bravo")));
    assert_ne!(alpha, bravo, "one key, two servers: the key and the slug");
    assert_eq!(id(identify(&db, &servers.scan(), "Bravo")), bravo);
}

#[test]
fn a_folder_gone_keeps_its_row_marked_gone_until_it_comes_back() {
    let servers = Servers::new("gone");
    let folder = servers.server("Here", "Here", 46468);
    servers.key(&folder, "KEY-HERE");
    let db = Db::open_in_memory().unwrap();
    let first = id(identify(&db, &servers.scan(), "Here"));
    identity::gone(db.conn(), first, NOW).unwrap();
    assert_eq!(row(&db, first).gone, Some(NOW), "its history still points at it");
    assert_eq!(id(identify(&db, &servers.scan(), "Here")), first);
    assert_eq!(row(&db, first).gone, None);
}

#[test]
fn found_server_fields_are_what_identity_reads() {
    // The fields identity relies on, as discovery fills them: a guard against one changing under it.
    let servers = Servers::new("fields");
    let folder = servers.server("F", "F", 46469);
    servers.key(&folder, "K");
    let scan = servers.scan();
    let found: &Found = named(&scan, "F");
    assert_eq!((found.stats_key.as_deref(), found.slug.as_str(), found.in_folder), (Some("K"), "f", 1));
}
