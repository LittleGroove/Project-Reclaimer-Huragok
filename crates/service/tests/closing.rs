//! A service with nothing to do closes at once: the host's stop lets go of the data folder within a few seconds,
//! whatever waits it has under way (the keeper's minute between looks among them). A test binary of its own: the
//! service sets the process's panic hook, as it does when it runs for real.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service::ipc::{self, Request};
use service::keeper::{Keeper, Probe, Relaunch};
use service::{DataFolder, Options};

#[test]
fn a_service_with_nothing_to_do_lets_go_of_its_data_folder_within_a_few_seconds_of_the_stop() {
    let root = std::env::temp_dir().join(format!("huragok-closing-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (data, servers) = (root.join("data"), root.join("servers"));
    std::fs::create_dir_all(&servers).unwrap();
    // Its keeper looks a minute apart, so a stop that waited for the next look would show
    let relaunch: Relaunch = Arc::new(|_| Err(std::io::Error::other("no fresh copy in this test")));
    let probe: Probe = Arc::new(|_| true);
    let keeper = Keeper { look_every: Duration::from_secs(60), probe: Some(probe), ..Keeper::new(relaunch, Vec::new()) };
    let options = Options { data: data.clone(), servers: Some(servers), echo: false, autostarted: false, keeper: Some(keeper), after: None, updates: None };
    let running = std::thread::spawn(move || service::run(options));
    let folder = DataFolder::new(&data);
    let started = Instant::now();
    while ipc::ask(&folder, &Request::Status, Duration::from_secs(5)).is_err() {
        assert!(started.elapsed() < Duration::from_secs(120), "it never answered");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(1)); // its keeper is waiting on its minute now
    let reply = ipc::ask(&folder, &Request::Stop, Duration::from_secs(30)).unwrap();
    assert!(reply.message.contains("Huragok is closing; 0 servers keep running"), "{}", reply.message);
    let stopped = Instant::now();
    while service::lock::held(&folder) {
        assert!(stopped.elapsed() < Duration::from_secs(5), "it still holds its data folder {:?} after the stop", stopped.elapsed());
        std::thread::sleep(Duration::from_millis(20));
    }
    running.join().unwrap().unwrap();
    assert!(stopped.elapsed() < Duration::from_secs(10), "and it ended {:?} after the stop", stopped.elapsed());
    let log = std::fs::read_to_string(folder.startup_log()).unwrap_or_default();
    assert!(!log.contains("slow to close"), "{log}");
    // The database closed at once: its write-ahead log left for the next opening, never folded in (a sync of the disk,
    // which under heavy writing took a minute), and nothing lost
    let wal = folder.root().join("huragok.db-wal");
    assert!(wal.metadata().is_ok_and(|m| m.len() > 0), "the log left as it was");
    let store = service::store::Store::open(&folder, false).unwrap();
    assert!(store.stopped_by_host().is_some(), "the host's stop, written as it closed, read from the log");
    drop(store);
    let _ = std::fs::remove_dir_all(&root);
}
