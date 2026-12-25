//! The live feed's watchers: one connecting again gets what it missed.

use std::sync::Arc;
use std::sync::mpsc::channel;

use db::rusqlite::params;
use service::feed::{BACKLOG, QUEUE, Update};
use service::fleet::Fleet;
use service::say::Out;
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use service::unit::Msg;

/// A window let go for falling behind (or after Huragok started again) connects with the last event it has: it gets
/// every event after it, oldest first, in updates of `BACKLOG`, not only the newest 300, which left a silent gap in
/// its log (audit 2026-12-07, B8).
#[test]
fn a_watcher_connecting_again_gets_every_event_it_missed_oldest_first() {
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("watching-missed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let servers = root.join("servers");
    std::fs::create_dir_all(&servers).unwrap();
    let data = service::DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let store = Store::open(&data, false).unwrap();
    store.conn().execute_batch("BEGIN").unwrap();
    for id in 1..=1_000_i64 {
        store.conn().execute("INSERT INTO events (id, time, part, level, kind, text) VALUES (?1, ?1, 'SUPT', 'info', 'log', 't')", params![id]).unwrap();
    }
    store.conn().execute_batch("COMMIT").unwrap();
    let settings = Settings::from_rows(&store.settings(HURAGOK));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let (tx, rx) = channel();
    let mut fleet = Fleet::new(data, servers, settings, store, Arc::new(process::Backend::new().unwrap()), rt.handle().clone(), (tx.clone(), rx), Out { echo: false });
    fleet.firewall_with(|_| warnings::Firewall::Windows { profiles_on: 3, rules: 0 });
    fleet.boot();
    let (queue, mut updates) = tokio::sync::mpsc::channel(QUEUE);
    tx.send(Msg::Watch { console: None, after: Some(100), queue }).unwrap();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    drop(fleet);
    let mut sizes = Vec::new();
    let mut ids = Vec::new();
    while let Ok(line) = updates.try_recv() {
        if let Ok(Update::Events { events }) = serde_json::from_str::<Update>(&line) {
            sizes.push(events.len());
            ids.extend(events.iter().map(|event| event.id));
        }
    }
    drop(rt);
    let _ = std::fs::remove_dir_all(&root);
    assert!(sizes.iter().all(|size| *size <= BACKLOG) && sizes.len() >= 3, "in updates of {BACKLOG} at most: {sizes:?}");
    assert_eq!(ids.first(), Some(&101), "the first it missed comes first");
    let missed: Vec<i64> = ids.iter().copied().filter(|id| *id <= 1_000).collect();
    assert_eq!(missed, (101..=1_000).collect::<Vec<_>>(), "every one it missed, oldest first, once");
}
