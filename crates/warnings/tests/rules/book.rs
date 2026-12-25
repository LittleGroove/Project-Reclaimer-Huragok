//! The book: raised once, kept up to date silently, kept through a restart (X6), cleared when gone, dismissed until
//! what it's about changes.

use warnings::{About, Book, Finding};

use crate::{cleared, database, ids, raised};

fn refused(why: &str, file: &std::path::Path) -> Finding {
    Finding::new("plays-reload-refused").field("why", why).about(About::File(file.to_path_buf()))
}

fn crash_loop(crashes: u32) -> Finding {
    Finding::new("crash-loop").field("crashes", crashes.to_string())
}

#[test]
fn a_warning_is_raised_once_kept_up_to_date_silently_and_cleared() {
    // The Python version's test_a_warning_is_said_once_kept_up_to_date_and_cleared
    let db = database();
    let mut book = Book::default();
    let file = std::path::Path::new("dedicated.toml");
    let first = book.set(db.conn(), 1, "reload", refused("game 4", file), 100);
    assert_eq!(raised(first.as_slice()), ["plays-reload-refused"]);
    let warning = book.get(1, "plays-reload-refused").unwrap().clone();
    assert_eq!(
        warning.line(),
        "Refused: The server refused its changed files as it reloaded them (game 4): it keeps playing what it played \
         before, and no other change to its dedicated.toml applies until this is fixed. Put the file right: the server \
         reloads it by itself."
    );
    assert!(book.set(db.conn(), 1, "reload", refused("game 4", file), 200).is_none(), "said once");
    assert!(book.set(db.conn(), 1, "reload", refused("game 5", file), 300).is_none(), "kept up to date, silently");
    let now = book.get(1, "plays-reload-refused").unwrap();
    assert!(now.text.contains("(game 5)") && now.since == 100, "since it was first raised");
    assert_eq!(cleared(book.clear(db.conn(), 1, "plays-reload-refused").as_slice()), ["plays-reload-refused"]);
    assert!(ids(&book, 1).is_empty() && book.clear(db.conn(), 1, "plays-reload-refused").is_none());
    assert!(book.set(db.conn(), 1, "x", Finding::new("nonsense"), 400).is_none());
    assert!(book.take_error().is_some_and(|said| said.contains("nonsense")), "a rule the catalogue doesn't have is said");
}

#[test]
fn a_checker_hands_over_all_it_finds_and_what_it_no_longer_finds_is_cleared() {
    // The Python version's test_a_checker_hands_over_everything_it_found_and_what_it_didnt_is_cleared
    let db = database();
    let mut book = Book::default();
    let game = |n: &str| Finding::new("plays-game-retried").key(n).field("game", n);
    book.sync(db.conn(), 1, "skips", vec![game("6"), game("7")], 0);
    book.set(db.conn(), 1, "other", game("9"), 0);
    let changes = book.sync(db.conn(), 1, "skips", vec![game("7")], 1);
    assert_eq!(cleared(&changes), ["plays-game-retried:6"]);
    assert_eq!(ids(&book, 1), ["plays-game-retried:7", "plays-game-retried:9"], "another checker's stays");
}

#[test]
fn refused_comes_first_and_the_summary_counts_what_isnt_dismissed() {
    // The Python version's test_refused_comes_first_and_the_summary_counts
    let db = database();
    let mut book = Book::default();
    book.set(db.conn(), 1, "folder", Finding::new("no-console"), 0);
    book.set(db.conn(), 1, "reload", refused("x", std::path::Path::new("dedicated.toml")), 5);
    book.set(db.conn(), 1, "settings", Finding::new("stats-relay-off"), 9);
    assert_eq!(ids(&book, 1), ["plays-reload-refused", "no-console", "stats-relay-off"]);
    assert_eq!(book.summary(1), "1 refused · 1 to check · 1 for your information");
    assert_eq!(book.summary(2), "");
    book.dismiss(db.conn(), 1, "stats-relay-off", 10);
    assert_eq!(book.summary(1), "1 refused · 1 to check");
}

#[test]
fn a_dismissal_holds_until_its_file_changes_and_outlives_a_restart() {
    // The Python version's test_a_dismissed_warning_stays_hidden_until_its_file_changes
    let db = database();
    let dir = std::env::temp_dir().join(format!("huragok-warnings-dismissed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dedicated.toml");
    std::fs::write(&file, "{}").unwrap();
    let mut book = Book::default();
    book.set(db.conn(), 1, "folder", Finding::new("no-console").about(About::File(file.clone())), 0);
    book.set(db.conn(), 1, "settings", Finding::new("stats-relay-off"), 0); // about nothing in particular
    assert!(book.dismiss(db.conn(), 1, "no-console", 1) && book.dismiss(db.conn(), 1, "stats-relay-off", 1));
    assert!(book.of(1).iter().all(|shown| shown.dismissed));
    let again = Book::load(db.conn()).unwrap(); // Huragok started again
    assert!(again.of(1).iter().all(|shown| shown.dismissed), "kept across a restart");
    std::fs::write(&file, "{\"games\": []}").unwrap();
    let shown: Vec<String> = again.of(1).into_iter().filter(|s| !s.dismissed).map(|s| s.warning.id).collect();
    assert_eq!(shown, ["no-console"], "the host changed its file: shown again");
    let mut again = again;
    assert_eq!(again.undismiss(db.conn(), 1), 2);
    assert!(again.of(1).iter().all(|shown| !shown.dismissed));
    assert!(!again.dismiss(db.conn(), 1, "nothing", 2));
    std::fs::remove_dir_all(&dir).ok();
}

/// Decided 22 December 2026 (the audit of 7 December's H design question 1): a dismissal of a warning about
/// a server's dedicated.toml carries over Huragok's own writes into it, a voice toggle's key and its role blocks, and
/// still ends when the host changes the file. Its time and size went with every write before, so a moderator's
/// `!toggleglobal` brought back the host's dismissed `no-console`.
#[test]
fn a_dismissal_of_a_files_warning_carries_over_huragoks_own_writes_into_it() {
    let db = database();
    let dir = std::env::temp_dir().join(format!("huragok-warnings-own-writes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dedicated.toml");
    let hosts = "# the host's note\r\n[defaults]\r\nvoice = true\r\n\r\n[[server]]\r\nname = \"Alpha\"\r\nport = 46200\r\n";
    std::fs::write(&file, hosts).unwrap();
    let mut book = Book::default();
    book.set(db.conn(), 1, "folder", Finding::new("no-console").about(About::File(file.clone())), 0);
    assert!(book.dismiss(db.conn(), 1, "no-console", 1));
    let mark = "# Kept by Huragok: its ranks as this server's roles. Delete this line to keep the block as your own.";
    // Huragok's writes, as the voice toggle and the role blocks leave the file (CRLF kept, a moment later)
    std::thread::sleep(std::time::Duration::from_millis(20));
    let toggled = hosts.replace("port = 46200\r\n", "port = 46200\r\nvoice_global = false\r\n");
    std::fs::write(&file, &toggled).unwrap();
    assert!(book.of(1)[0].dismissed, "a voice toggle's key: still dismissed");
    let roles = format!("{toggled}\r\n{mark}\r\n[roles.faculty]\r\ntitle = \"Faculty\"\r\nrank = 35\r\ncan = [\"preset:admin\"]\r\n");
    std::fs::write(&file, &roles).unwrap();
    assert!(book.of(1)[0].dismissed, "Huragok's role block: still dismissed");
    let mut again = Book::load(db.conn()).unwrap(); // Huragok started again
    again.set(db.conn(), 1, "folder", Finding::new("no-console").about(About::File(file.clone())), 2);
    assert!(again.of(1)[0].dismissed, "and across a restart");
    // The host's own changes end it: a block of theirs under roles, or any other line
    std::fs::write(&file, roles.replace("[roles.faculty]", "[roles.dj]\r\ntitle = \"DJ\"\r\n\r\n[roles.faculty]")).unwrap();
    assert!(!again.of(1)[0].dismissed, "a role block of the host's: shown again");
    std::fs::write(&file, &roles).unwrap();
    assert!(again.of(1)[0].dismissed, "back as it was");
    std::fs::write(&file, roles.replace("port = 46200", "port = 46210")).unwrap();
    assert!(!again.of(1)[0].dismissed, "the host's port: shown again");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_dismissal_goes_when_its_warning_clears_so_the_next_time_its_shown() {
    // The Python version kept a dismissal of a warning about no file for good: a crash loop dismissed once hid every
    // later one (core/serverwarnings.py:236-243)
    let db = database();
    let mut book = Book::default();
    book.set(db.conn(), 1, "supervision", crash_loop(3), 0);
    book.dismiss(db.conn(), 1, "crash-loop", 1);
    book.set(db.conn(), 1, "supervision", crash_loop(5), 2);
    assert!(book.of(1)[0].dismissed, "the same crash loop, crashing on: still dismissed");
    book.sync(db.conn(), 1, "supervision", vec![], 3); // it ran again
    let changes = book.sync(db.conn(), 1, "supervision", vec![crash_loop(3)], 4);
    assert_eq!(raised(&changes), ["crash-loop"]);
    assert!(!book.of(1)[0].dismissed, "a new crash loop is shown");
    let kept: i64 = db.conn().query_row("SELECT COUNT(*) FROM warnings_dismissed", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 0);
}

#[test]
fn a_restart_of_huragok_raises_nothing_again_and_what_went_meanwhile_is_cleared() {
    // X6: the Python version kept its warnings in memory and raised every one again at each start (and its Discord
    // alerts with them)
    let db = database();
    let mut book = Book::default();
    let found = || vec![Finding::new("no-console"), Finding::new("game-files-missing").field("game", "game").field("what", "Halo 3's files")];
    assert_eq!(raised(&book.sync(db.conn(), 1, "folder", found(), 0)).len(), 2);
    book.set(db.conn(), 1, "skips", Finding::new("plays-game-unplayable").key("forge").field("game", "Forge"), 0);
    let mut again = Book::load(db.conn()).unwrap();
    assert_eq!(ids(&again, 1), ids(&book, 1), "shown at once, before anything is looked at");
    assert!(again.sync(db.conn(), 1, "folder", found(), 60).is_empty(), "the same again: nothing raised");
    let changes = again.sync(db.conn(), 1, "folder", vec![Finding::new("no-console")], 61);
    assert_eq!(cleared(&changes), ["game-files-missing"], "its files came while Huragok was off");
    assert_eq!(ids(&again, 1), ["plays-game-unplayable:forge", "no-console"], "what its log said is kept");
}

#[test]
fn a_warning_lapses_at_its_time() {
    let db = database();
    let mut book = Book::default();
    book.set(db.conn(), 1, "skips", Finding::new("plays-game-retried").key("a").field("game", "A").until(Some(100)), 0);
    book.set(db.conn(), 1, "folder", Finding::new("no-console"), 0);
    assert!(book.lapse(db.conn(), 1, 99).is_empty());
    assert_eq!(cleared(&book.lapse(db.conn(), 1, 100)), ["plays-game-retried:a"]);
    assert_eq!(ids(&book, 1), ["no-console"]);
}

#[test]
fn a_server_gone_loses_its_warnings_silently_and_keeps_its_dismissals_for_when_its_back() {
    // The Python version's test_a_renamed_server_keeps_its_warnings_and_dismissals: a rename is nothing here (the book
    // is by the server's id, X10); forget is the rest of it
    let db = database();
    let mut book = Book::default();
    book.set(db.conn(), 1, "folder", Finding::new("no-console"), 0);
    book.set(db.conn(), 2, "folder", Finding::new("no-console"), 0);
    book.dismiss(db.conn(), 1, "no-console", 1);
    db.conn().execute("UPDATE servers SET name = 'Alpha Prime' WHERE id = 1", []).unwrap();
    assert_eq!(ids(&book, 1), ["no-console"], "renamed: the same server");
    book.forget(db.conn(), 1);
    assert!(ids(&book, 1).is_empty() && ids(&book, 2) == ["no-console"]);
    let kept: i64 = db.conn().query_row("SELECT COUNT(*) FROM warnings_dismissed WHERE server = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 1);
    // A server marked gone while Huragok was off: let go of as Huragok starts
    db.conn().execute("UPDATE servers SET gone = 5 WHERE id = 2", []).unwrap();
    let again = Book::load(db.conn()).unwrap();
    assert!(ids(&again, 2).is_empty());
}

#[test]
fn a_python_dismissal_of_a_file_still_holds() {
    // The exporter brings records/warnings-dismissed.json over as it was: the file's st_mtime_ns:st_size
    let db = database();
    let dir = std::env::temp_dir().join(format!("huragok-warnings-python-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dedicated.toml");
    std::fs::write(&file, "[rcon]\n").unwrap();
    let meta = std::fs::metadata(&file).unwrap();
    let ns = meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    db.conn()
        .execute("INSERT INTO warnings_dismissed (server, rule, fingerprint, time) VALUES (1, 'no-console', ?1, 0)", [format!("{ns}:{}", meta.len())])
        .unwrap();
    let mut book = Book::load(db.conn()).unwrap();
    book.set(db.conn(), 1, "folder", Finding::new("no-console").about(About::File(file)), 0);
    assert!(book.of(1)[0].dismissed);
    std::fs::remove_dir_all(&dir).ok();
}
