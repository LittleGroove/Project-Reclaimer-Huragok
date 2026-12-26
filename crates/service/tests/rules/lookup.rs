//! Naming a server in a command (`fleet.py:77-96`), and the new-folder rule (`superintendent.py`'s
//! `NEW_FOLDER_SETTLE`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use service::fleet::{NEW_FOLDER_SETTLE, NewFolders, Settled, find, means_all};

fn servers() -> Vec<(String, String, PathBuf)> {
    // In the list's order (folders by name): 2, LZ Test Server, Zulu; and two in one folder
    vec![
        ("2".into(), "2".into(), PathBuf::from("/s/Two")),
        ("LZ Test Server".into(), "lz-test-server".into(), PathBuf::from("/s/Lobby")),
        ("Zulu".into(), "zulu".into(), PathBuf::from("/s/Pair")),
        ("Yankee".into(), "yankee".into(), PathBuf::from("/s/Pair")),
    ]
}

fn look(name: &str) -> Vec<usize> {
    let owned = servers();
    let entries: Vec<(&str, &str, &Path)> = owned.iter().map(|(n, s, f)| (n.as_str(), s.as_str(), f.as_path())).collect();
    find(&entries, name)
}

#[test]
fn a_server_is_found_by_name_slug_folder_or_number() {
    assert_eq!(look("lz test server"), [1], "any case");
    assert_eq!(look("lz-test-server"), [1], "its slug");
    assert_eq!(look("Lobby"), [1], "its folder, holding it alone");
    // The Python version's find on the first real Mac (29 November 2026): `restart test-pr-mac-server`, the folder's
    // name, found no server. Its folder's name in any case, as a Mac's disk takes it
    assert_eq!(look("LOBBY"), [1], "its folder's name in any case");
    assert_eq!(look("Pair"), Vec::<usize>::new(), "a folder of two names neither");
    assert_eq!(look("2"), [0], "a server really named 2 wins over the second in the list");
    assert_eq!(look("#2"), [1]);
    assert_eq!(look("3"), [2]);
    assert!(look("5").is_empty() && look("#0").is_empty() && look("nobody").is_empty());
    assert_eq!(look("²"), Vec::<usize>::new(), "a digit to Unicode, not a place in the list");
}

#[test]
fn all_means_every_server() {
    assert!(means_all("all") && means_all(" ALL ") && means_all("*") && means_all(""));
    assert_eq!(look("all"), [0, 1, 2, 3]);
    assert!(!means_all("allie"));
}

#[test]
fn a_folder_dropped_in_waits_until_its_file_is_left_alone() {
    let mut new = NewFolders::default();
    let path = Path::new("/s/Dropped/dedicated.toml");
    let (mono, wall) = (Instant::now(), SystemTime::now());
    assert_eq!(new.look(path, Some(wall), mono, wall), Settled::Wait { first: true }, "just written");
    assert_eq!(new.look(path, Some(wall), mono + Duration::from_secs(30), wall), Settled::Wait { first: false }, "said once");
    // Edited again meanwhile: the minute starts again
    let edited = wall + Duration::from_secs(40);
    assert_eq!(new.look(path, Some(edited), mono + Duration::from_secs(40), edited), Settled::Wait { first: false });
    let later = mono + Duration::from_secs(40) + NEW_FOLDER_SETTLE;
    assert_eq!(new.look(path, Some(edited), later, edited + NEW_FOLDER_SETTLE), Settled::Take);
}

#[test]
fn a_folder_already_left_alone_is_taken_at_once() {
    let mut new = NewFolders::default();
    let wall = SystemTime::now();
    let old = wall - NEW_FOLDER_SETTLE - Duration::from_secs(5);
    assert_eq!(new.look(Path::new("/s/Old/dedicated.toml"), Some(old), Instant::now(), wall), Settled::Take);
}

#[test]
fn a_file_written_in_the_future_waits_a_minute_never_until_the_clock_catches_up() {
    // The clock set back after it was written: Python's wall-clock comparison held it until the clock got there
    let mut new = NewFolders::default();
    let path = Path::new("/s/Future/dedicated.toml");
    let (mono, wall) = (Instant::now(), SystemTime::now());
    let future = wall + Duration::from_secs(3600);
    assert_eq!(new.look(path, Some(future), mono, wall), Settled::Wait { first: true });
    assert_eq!(new.look(path, Some(future), mono + NEW_FOLDER_SETTLE, wall + NEW_FOLDER_SETTLE), Settled::Take);
}

#[test]
fn the_computers_time_zone_is_read_for_times_of_day() {
    // Found on the first real run: without a zone database Windows' zone couldn't be read, and the daily restart
    // would have been judged in UTC
    assert_eq!(service::fleet::zone_problem(), None);
    assert!(service::fleet::local_zone().iana_name().is_some() || std::env::var_os("TZ").is_some());
}
