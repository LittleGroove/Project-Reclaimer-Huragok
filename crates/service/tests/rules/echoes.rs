//! Echo marks (X12) as Huragok closes: a console command still waiting in its server's outbox is answered as never
//! sent when the outbox stops, and its mark is taken back, so the next start never waits on an echo that can't come.

use std::sync::Arc;
use std::sync::mpsc::channel;

use db::rusqlite::{Connection, params};
use service::fleet::Fleet;
use service::ipc::Request;
use service::say::Out;
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use service::unit::Msg;

const BRAVO: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

#[test]
fn a_ban_never_sent_as_huragok_closes_leaves_no_echo_mark_to_hold_back_the_real_one() {
    // The audit of 4 December 2026 (minor 1): the close read the outbox's "never sent" answers and dropped them, so the
    // ban's mark was restored at the next start, and for up to 15 minutes the sweep skipped that ban on that server
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("closing-echoes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let servers = root.join("servers");
    let folder = servers.join("Alpha");
    std::fs::create_dir_all(&folder).unwrap();
    // A server folder that never starts here (its port outside the live range, and never listened on)
    std::fs::write(folder.join(service::folders::CONFIG), crate::harness::block("Alpha", 46991)).unwrap();
    let program = if cfg!(windows) { service::folders::EXECUTABLE } else { service::folders::NATIVE };
    std::fs::write(folder.join(program), b"MZ").unwrap();
    let data = service::DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let store = Store::open(&data, false).unwrap();
    store.conn().execute("INSERT INTO players (id, player_id, first_seen, last_seen, name, visits) VALUES (1, ?1, 1, 1, 'Bravo', 1)", params![BRAVO]).unwrap();
    store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('server:1', 'autostart', 'false', 0)", []).unwrap();
    let settings = Settings::from_rows(&store.settings(HURAGOK));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let (tx, rx) = channel();
    let mut fleet = Fleet::new(data, servers, settings, store, Arc::new(process::Backend::new().unwrap()), rt.handle().clone(), (tx.clone(), rx), Out { echo: false });
    fleet.firewall_with(|_| warnings::Firewall::Windows { profiles_on: 3, rules: 0 });
    fleet.boot();
    let (id, generation) = fleet.units().first().map(|unit| (unit.id, unit.generation)).expect("Alpha found");
    // Lined up before the fleet reads any of them: its console heard signed in, a ban from the window, then the close.
    // The ban's job is answered "never sent" as the fleet carries it out, so its answer lands behind the close, as a
    // job waiting in an outbox when it stops does
    let notice = rcon::Notice::Connected { version: Some("0.10.12".into()), protocol: Some(rcon::PROTOCOL), host_slot: false };
    tx.send(Msg::Rcon { id, generation, notice }).unwrap();
    let ban = Request::Moderate { what: "ban".into(), player: BRAVO.into(), time: None, reason: "cheating".into(), by: String::new(), kind: String::new(), shadow: false };
    let (reply, answer) = tokio::sync::oneshot::channel();
    tx.send(Msg::Ask { request: ban, reply }).unwrap();
    tx.send(Msg::Close { reply: None }).unwrap();
    fleet.run();
    let said = answer.blocking_recv().unwrap();
    assert!(said.ok, "{}", said.message);
    drop(fleet);
    let db = Connection::open(root.join("data").join("huragok.db")).unwrap();
    let banned: i64 = db.query_row("SELECT count(*) FROM actions WHERE kind = 'ban'", [], |r| r.get(0)).unwrap();
    assert_eq!(banned, 1, "the ban is on the ledger and in force, for the next start's sweep to put on");
    let marks: Vec<(String, String)> = db.prepare("SELECT kind, target FROM echoes").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
    assert!(marks.is_empty(), "no echo waits for a ban that was never sent: {marks:?}");
    drop(db);
    drop(rt);
    let _ = std::fs::remove_dir_all(&root);
}
