//! The warnings as the fleet raises them: from a server's folder as it's found and the firewall looked at off the
//! loop, shown on its row, alerted on Discord when the rule says so, dismissed over the local connection, never raised
//! again by Huragok's own restart (X6), and cleared when the problem goes.

use std::path::Path;

use db::rusqlite::params;
use discord::fake::{self, Fake};
use service::folders;
use service::ipc::{Request, Warned};
use service::store::Store;

use crate::discord::{Running, running_with};

const QUIET: &str = "[[server]]\nname = \"Quiet\"\nport = 46460\n";

/// A server with no console and no game files, known to the database already (as server 1), that doesn't start
/// by itself.
fn quiet(servers: &Path, store: &Store) {
    let folder = servers.join("Quiet");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(folders::CONFIG), QUIET).unwrap();
    std::fs::write(folder.join(folders::program_name()), b"MZ").unwrap();
    let folder = service::places::plain(&folder);
    let c = store.conn();
    c.execute(
        "INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'quiet', ?1, 'Quiet', 0)",
        params![folder.display().to_string()],
    )
    .unwrap();
    c.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:1', 'autostart', 'false', 0)", []).unwrap();
}

fn raised(run: &Running) -> Vec<Warned> {
    let status = run.ask(Request::Status).status.unwrap();
    status.rows.into_iter().find(|row| row.name == "Quiet").map(|row| row.raised).unwrap_or_default()
}

fn ids(run: &Running) -> Vec<String> {
    raised(run).into_iter().map(|w| w.id).collect()
}

fn alerts(run: &Running, words: &str) -> usize {
    let fake = run.fake.lock().unwrap();
    fake.in_channel(fake::ALERTS).iter().filter(|posted| Fake::text_of(posted).contains(words)).count()
}

fn starts_posted(run: &Running) -> usize {
    let fake = run.fake.lock().unwrap();
    let started = format!("Huragok {} is running", env!("CARGO_PKG_VERSION"));
    fake.in_channel(fake::LOGS).iter().filter(|posted| Fake::text_of(posted).contains(&started)).count()
}

#[test]
fn a_servers_warnings_are_raised_once_shown_alerted_dismissed_kept_through_a_restart_and_cleared_when_put_right() {
    let mut run = running_with("warnings", quiet);
    run.wait("the folder's and the firewall's warnings", |r| ids(r).len() == 3);
    let shown = raised(&run);
    let rules: Vec<&str> = shown.iter().map(|w| w.id.as_str()).collect();
    for rule in ["no-console", "game-files-missing", "firewall-blocked"] {
        assert!(rules.contains(&rule), "{rules:?}");
    }
    assert!(shown.iter().all(|w| w.kind == "check" && w.check && !w.dismissed && !w.text.is_empty()));
    // On Discord: what the host must act on (no game files, the firewall), never the rest, once each
    run.wait("the alerts posted", |r| alerts(r, "lacks Halo 3's files") == 1 && alerts(r, "no rule lets players in") == 1);
    assert_eq!(alerts(&run, "No console"), 0, "only for the window and check");
    // Dismissed over the local connection; a warning it doesn't have is said
    let dismissed = run.ask(Request::Dismiss { server: "Quiet".into(), warning: "no-console".into() });
    assert!(dismissed.ok, "{}", dismissed.message);
    assert!(!run.ask(Request::Dismiss { server: "Quiet".into(), warning: "nothing".into() }).ok);
    assert!(raised(&run).iter().any(|w| w.id == "no-console" && w.dismissed));
    // Huragok started again: shown at once, nothing raised again, the dismissal kept
    run.close();
    run.start();
    run.wait("Huragok's second start posted", |r| starts_posted(r) == 2);
    assert_eq!(ids(&run).len(), 3, "kept: shown before anything is looked at again");
    std::thread::sleep(std::time::Duration::from_secs(3)); // its first ticks: the folder and the firewall looked at again
    assert_eq!((alerts(&run, "lacks Halo 3's files"), alerts(&run, "no rule lets players in")), (1, 1), "X6: no repeats");
    assert!(raised(&run).iter().any(|w| w.id == "no-console" && w.dismissed));
    // Put right: a console given, seen as the folder is looked at again (every 10 s); its dismissal goes with it
    let config = run.root.join("servers").join("Quiet").join(folders::CONFIG);
    std::fs::write(&config, format!("[rcon]\npassword = \"a-password\"\n\n{QUIET}")).unwrap();
    run.wait("no-console cleared", |r| !ids(r).contains(&"no-console".to_string()));
    run.close();
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    let kept: i64 = db.query_row("SELECT COUNT(*) FROM warnings_dismissed", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 0, "a dismissal goes when its warning clears");
    let lines: i64 = db
        .query_row("SELECT COUNT(*) FROM events WHERE kind = 'warning.raised' AND text LIKE 'Check: No console%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(lines, 1, "raised once in the log, across both runs");
    let cleared: i64 = db.query_row("SELECT COUNT(*) FROM events WHERE kind = 'warning.cleared'", [], |r| r.get(0)).unwrap();
    assert_eq!(cleared, 1);
}

/// Quiet as above, and Local beside it: the same, but listening on this computer only (`bind_address = "127.0.0.1"`).
fn quiet_and_local(servers: &Path, store: &Store) {
    quiet(servers, store);
    let folder = servers.join("Local");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(folders::CONFIG), "bind_address = \"127.0.0.1\"\n\n[[server]]\nname = \"Local\"\nport = 46461\n").unwrap();
    std::fs::write(folder.join(folders::program_name()), b"MZ").unwrap();
    let folder = service::places::plain(&folder);
    let c = store.conn();
    c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (2, 'local', ?1, 'Local', 0)", params![folder.display().to_string()]).unwrap();
    c.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:2', 'autostart', 'false', 0)", []).unwrap();
}

fn ids_of(run: &Running, name: &str) -> Vec<String> {
    let status = run.ask(Request::Status).status.unwrap();
    let mut ids: Vec<String> = status.rows.into_iter().find(|row| row.name == name).map(|row| row.raised).unwrap_or_default().into_iter().map(|w| w.id).collect();
    ids.sort();
    ids
}

/// Found 24 December 2026: two test servers listening on 127.0.0.1 only were each warned about the firewall, and a
/// Discord alert opened for each. No player from another computer can join such a server whatever the firewall says:
/// with the firewall shut, the server beside it on every address is warned about, this one never, nor alerted.
#[test]
fn a_server_listening_on_this_computer_only_is_never_warned_about_the_firewall_nor_alerted() {
    let run = running_with("warnings-local", quiet_and_local);
    run.wait("Quiet's firewall looked at", |r| ids_of(r, "Quiet").contains(&"firewall-blocked".to_string()));
    run.wait("Local's folder looked at", |r| ids_of(r, "Local").len() >= 2);
    std::thread::sleep(std::time::Duration::from_secs(3)); // the firewall looked at for Local's program too
    assert_eq!(ids_of(&run, "Local"), ["game-files-missing", "no-console"], "never firewall-blocked");
    run.wait("Quiet's alert posted", |r| alerts(r, "no rule lets players in") == 1);
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert_eq!(alerts(&run, "no rule lets players in"), 1, "Quiet's alone");
}

/// Quiet as a newer Project Reclaimer would leave it: its dedicated.toml with a key 0.10.12 doesn't take, its
/// status.json (fresh, written by a process that runs: this test) with a field and a state word it doesn't write and
/// version 0.10.16, its supervision.json with a field more.
fn newer(servers: &Path, store: &Store) {
    quiet(servers, store);
    let folder = servers.join("Quiet");
    std::fs::write(folder.join(folders::CONFIG), format!("lobby_music = true\n\n{QUIET}")).unwrap();
    let data = folder.join("data").join("quiet");
    std::fs::create_dir_all(&data).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let status = serde_json::json!({
        "name": "Quiet", "map": "Guardian", "mode": "Slayer", "state": "warmup", "phase": "lobby", "players": [],
        "max_players": 16, "pid": std::process::id(), "updated": now, "season": 4, "health": {"version": "0.10.16"},
    });
    std::fs::write(data.join("status.json"), status.to_string()).unwrap();
    let supervision = serde_json::json!({"supervisor": 0, "worker": 0, "worker_started": 0, "crashes_in_row": 0, "hangs_in_row": 0});
    std::fs::write(data.join("supervision.json"), supervision.to_string()).unwrap();
}

fn row_detail(run: &Running) -> String {
    let status = run.ask(Request::Status).status.unwrap();
    status.rows.into_iter().find(|row| row.name == "Quiet").map(|row| row.detail).unwrap_or_default()
}

#[test]
fn readers_of_a_newer_program_mark_what_they_show_unverified_and_each_says_what_it_met() {
    let mut run = running_with("guards", newer);
    let wanted = [
        "reader-needs-update:dedicated.toml",
        "reader-needs-update:status.json",
        "reader-needs-update:supervision.json",
        "readers-behind",
    ];
    run.wait("each reader's warning, and the line for the newer version", |r| {
        let ids = ids(r);
        wanted.iter().all(|want| ids.iter().any(|id| id == want))
    });
    let shown = raised(&run);
    let text = |id: &str| shown.iter().find(|w| w.id == id).map(|w| w.text.clone()).unwrap();
    assert_eq!(
        text("reader-needs-update:status.json"),
        "Huragok's status.json reader needs an update for Project Reclaimer 0.10.16: it met a field it doesn't know \
         (season in status.json); a state word in status.json it doesn't know (warmup). What it shows is marked \
         unverified until then; it reads what it can and guesses nothing."
    );
    assert!(text("reader-needs-update:dedicated.toml").contains("a field it doesn't know (lobby_music in dedicated.toml)"));
    assert!(text("reader-needs-update:supervision.json").contains("(hangs_in_row in supervision.json)"));
    // One line for the version, the warning checks in it (no line of their own, decided 2 December 2026)
    assert!(text("readers-behind").starts_with("Huragok's console, server.log, output, status.json, supervision.json, stats-key.json, dedicated.toml, dedicated check, game report, playlist and films readers and warning checks need an update for Project Reclaimer 0.10.16"));
    assert!(!shown.iter().any(|w| w.id == "checked-up-to"));
    assert!(shown.iter().filter(|w| w.id.starts_with("reader")).all(|w| w.check && !w.dismissed));
    // Its row says which readers are unverified
    let detail = row_detail(&run);
    assert!(detail.contains("unverified: console, server.log, output, status.json, supervision.json, stats-key.json, dedicated.toml, dedicated check, game report, playlist, films, warning checks"), "{detail}");
    // Put right in its file: that reader's warning goes; Huragok started again raises nothing again (X6)
    let config = run.root.join("servers").join("Quiet").join(folders::CONFIG);
    std::fs::write(&config, QUIET).unwrap();
    run.wait("dedicated.toml's cleared", |r| !ids(r).contains(&"reader-needs-update:dedicated.toml".to_string()));
    run.close();
    run.start();
    std::thread::sleep(std::time::Duration::from_secs(4)); // its first ticks: status.json and supervision.json read again
    run.close();
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    let raised_lines: i64 = db
        .query_row("SELECT COUNT(*) FROM events WHERE kind = 'warning.raised' AND text LIKE 'Check: Huragok''s status.json reader%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(raised_lines, 1, "raised once in the log, across both runs");
}

/// Quiet with a console password: its console client tries, and nothing listens on its port (it isn't started).
fn with_a_console(servers: &Path, store: &Store) {
    quiet(servers, store);
    std::fs::write(servers.join("Quiet").join(folders::CONFIG), format!("[rcon]\npassword = \"a-password\"\n\n{QUIET}")).unwrap();
}

#[test]
fn a_console_that_cant_be_reached_says_why_by_kind_on_its_row_and_once_in_the_log() {
    // rcon's errors by kind (P6): a row says why its console isn't connected, and the log says it with what to do
    let mut run = running_with("console-why", with_a_console);
    let console = |r: &Running| r.ask(Request::Status).status.and_then(|s| s.rows.into_iter().find(|row| row.name == "Quiet")).map(|row| row.console).unwrap_or_default();
    run.wait("its row saying why", |r| console(r) == "not connected: nothing answers on its port");
    run.close();
    let db = db::rusqlite::Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    let said: Vec<String> = db
        .prepare("SELECT text FROM events WHERE text LIKE '%RCON can''t connect%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(said.len(), 1, "said once while the reason stays: {said:?}");
    assert!(said[0].contains("nothing answers on its port") && said[0].contains("rcon_port") && said[0].contains("Trying again in"), "{said:?}");
}

/// Quiet, stopped, with the supervision.json the program leaves as it stops: its supervisor's number (no process's
/// now) and the crashes in a row it had counted.
fn stopped_after_crashes(servers: &Path, store: &Store) {
    quiet(servers, store);
    let data = servers.join("Quiet").join("data").join("quiet");
    std::fs::create_dir_all(&data).unwrap();
    let supervision = serde_json::json!({"supervisor": 4_294_967_292u32, "worker": null, "worker_started": 1_796_090_786, "crashes_in_row": 5});
    std::fs::write(data.join("supervision.json"), supervision.to_string()).unwrap();
}

#[test]
fn a_stopped_servers_supervision_json_says_no_crashes_in_a_row() {
    // The count is its supervisor's while it runs: a server that isn't running crash-loops nowhere (audit 2026-12-07,
    // E1, whose stale supervisor also made a stopped server "started some other way")
    let mut run = running_with("stale-supervision", stopped_after_crashes);
    run.wait("the folder's and the firewall's warnings", |r| ids(r).len() >= 3);
    std::thread::sleep(std::time::Duration::from_secs(7)); // its supervision.json looked at by a tick (every 5 s)
    let row = run.ask(Request::Status).status.unwrap().rows.into_iter().find(|row| row.name == "Quiet").unwrap();
    assert!(!ids(&run).contains(&"crash-loop".to_string()), "{:?}", ids(&run));
    assert!(!row.detail.contains("not started from here"), "{}", row.detail);
    run.close();
}

/// A priority this computer won't give: realtime on Windows without administrator, above normal on Linux and macOS
/// without root.
fn beyond_reach() -> process::Priority {
    if cfg!(windows) { process::Priority::Realtime } else { process::Priority::High }
}

/// Quiet, with every server's priority and its own set to one this computer may not give.
fn asking_too_much(servers: &Path, store: &Store) {
    quiet(servers, store);
    let word = format!("\"{}\"", beyond_reach().word());
    let c = store.conn();
    c.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('', 'process.priority', ?1, 0)", params![word]).unwrap();
    c.execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:1', 'priority', ?1, 0)", params![word]).unwrap();
}

#[test]
fn a_priority_this_computer_wont_give_is_said_by_check_and_on_the_settings_page() {
    // `Priority::unavailable` was documented "for `check` and the settings page" and called by nothing: on Linux and
    // macOS the default high was refused at every start, silently on the page (decided 22 December 2026; audit 2026-12-07, I6)
    let mut run = running_with("priority-reach", asking_too_much);
    run.wait("its row", |r| !raised(r).is_empty());
    let status = run.ask(Request::Status).status.unwrap();
    let row = status.rows.iter().find(|row| row.name == "Quiet").unwrap();
    let page = service::feed::setting_rows(&[("process.priority".into(), format!("\"{}\"", beyond_reach().word()))]);
    let meaning = page.iter().find(|row| row.key == "process.priority").map(|row| row.meaning.clone()).unwrap();
    match beyond_reach().unavailable() {
        Some(why) => {
            let said = format!("{} can't be given on this computer: {why}", beyond_reach().word());
            assert!(status.problems.contains(&format!("process.priority {said}")), "{:?}", status.problems);
            assert!(row.warnings.contains(&format!("Its own priority {said}")), "{:?}", row.warnings);
            assert!(meaning.ends_with(&format!(" Now {said}.")), "{meaning}");
        }
        None => {
            // Given here (an administrator, root): nothing to say
            assert!(!status.problems.iter().any(|p| p.contains("can't be given")), "{:?}", status.problems);
            assert!(!row.warnings.iter().any(|w| w.contains("can't be given")), "{:?}", row.warnings);
            assert!(!meaning.contains("can't be given"), "{meaning}");
        }
    }
    // The default is always given
    let page = service::feed::setting_rows(&[]);
    let default = page.iter().find(|row| row.key == "process.priority").unwrap();
    assert_eq!(default.value, process::Priority::DEFAULT.word());
    assert!(!default.meaning.contains("can't be given"), "{}", default.meaning);
    run.close();
}
