//! The relay between each server and the stats service (`tests/servers/test_tempdiscord.py`'s statsrelay tests,
//! `test_audit_0_6_1_stats.py`), against a fake service.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use stats::relay::{Exchange, Relay, Target, first_port};

use crate::kit::*;

/// A relay on this test's runtime, and what it hands on.
fn relay(seed: &str) -> (Relay, Arc<Mutex<Vec<Exchange>>>) {
    let handed: Arc<Mutex<Vec<Exchange>>> = Arc::default();
    let kept = Arc::clone(&handed);
    let relay = Relay::new(tokio::runtime::Handle::current(), first_port(seed), Arc::new(move |x| kept.lock().unwrap().push(x)));
    (relay, handed)
}

async fn handed_once(handed: &Arc<Mutex<Vec<Exchange>>>, count: usize) -> Vec<Exchange> {
    for _ in 0..200 {
        if handed.lock().unwrap().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    handed.lock().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_relay_passes_reports_on_unchanged_and_hands_each_one_on() {
    let service = FakeService::start(201).await;
    let (relay, handed) = relay("passes-on");
    let port = relay.listen(1, None, Target { upstream: Some(service.url()), log: None }).unwrap();
    assert!(stats::relay::PORTS.contains(&port));
    let report = json!({"report": usual("g-1", ENDED), "key": "k=", "signature": "s="}).to_string();
    let (status, answer) = send(port, "POST", "/v1/matches?protocol=2", report.as_bytes(), "").await;
    assert_eq!(status, 201);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&answer).unwrap()["players"][0]["title"], "Sergeant");
    let (first, headers, body) = service.received().remove(0);
    assert_eq!(first, "POST /v1/matches?protocol=2 HTTP/1.1", "the path and its query string as sent");
    assert_eq!(body, report.as_bytes(), "byte for byte: it's signed");
    let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    assert_eq!(header("x-signature").as_deref(), Some("sig=="));
    assert_eq!(header("content-type").as_deref(), Some("application/json"));
    assert_eq!(header("host"), Some(format!("127.0.0.1:{}", service.port)), "the service's own");
    let x = handed_once(&handed, 1).await.remove(0);
    assert_eq!((x.server, x.method.as_str(), x.path.as_str(), x.status), (1, "POST", "/v1/matches?protocol=2", 201));
    assert_eq!(x.request, report.as_bytes());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lookups_answer_is_passed_back_as_it_is() {
    // 0.10.9 asks GET /v1/unlocks/revision as it starts, which the service answers 404: passed back as it is
    let service = FakeService::start(404).await;
    let (relay, handed) = relay("lookups");
    let port = relay.listen(1, None, Target { upstream: Some(service.url()), log: None }).unwrap();
    for _ in 0..3 {
        assert_eq!(send(port, "GET", "/v1/unlocks/revision", b"", "").await.0, 404);
    }
    assert_eq!(service.received()[0].0, "GET /v1/unlocks/revision HTTP/1.1");
    assert_eq!(handed_once(&handed, 3).await.len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_relay_answers_502_when_the_service_cant_be_reached_or_isnt_known() {
    let (relay, handed) = relay("unreachable");
    let nobody = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let gone = nobody.local_addr().unwrap().port();
    drop(nobody); // nothing listens there now
    let port = relay.listen(1, None, Target { upstream: Some(format!("http://127.0.0.1:{gone}")), log: None }).unwrap();
    assert_eq!(send(port, "POST", "/v1/matches", b"{}", "").await.0, 502);
    assert_eq!(handed_once(&handed, 1).await[0].status, 502);
    let unknown = relay.listen(2, None, Target::default()).unwrap();
    let (status, body) = send(unknown, "POST", "/v1/matches", b"{}", "").await;
    assert_eq!(status, 502);
    assert!(String::from_utf8_lossy(&body).contains("doesn't know where"));
}

/// The stats service's answer (plain http: the service, or anyone on the way) with a chunk of size 2^64-1 after a first
/// chunk overflowed the body's size and panicked the relay's task (Huragok started afresh at each); it's a bad answer
/// now, a 502 to the server, and the relay goes on (audit 2026-12-07, H1).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stats_services_chunked_answer_of_any_size_is_a_bad_answer_never_a_panic() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let upstream = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let service = upstream.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = upstream.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0u8; 65536];
                let _ = stream.read(&mut buffer).await;
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nA\r\nffffffffffffffff\r\nA\r\n").await;
                tokio::time::sleep(Duration::from_secs(5)).await;
            });
        }
    });
    let (relay, handed) = relay("huge-chunk-answer");
    let port = relay.listen(1, None, Target { upstream: Some(format!("http://127.0.0.1:{service}")), log: None }).unwrap();
    let report = json!({"report": usual("h-answer", ENDED), "key": "k=", "signature": "s="}).to_string();
    let (status, body) = send(port, "POST", "/v1/matches", report.as_bytes(), "").await;
    assert_eq!(status, 502, "{}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("answered badly"));
    assert_eq!(handed_once(&handed, 1).await[0].status, 502, "handed on, the task alive to the end");
    // A request's chunk of that size from anything on this machine: refused, and the relay still serves
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(b"POST /v1/matches HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nA\r\nffffffffffffffff\r\nA\r\n").await.unwrap();
    let mut nothing = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut nothing)).await;
    assert!(nothing.is_empty(), "closed with no answer: {}", String::from_utf8_lossy(&nothing));
    assert_eq!(send(port, "POST", "/v1/matches", report.as_bytes(), "").await.0, 502, "still serving");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_listens_again_on_its_port_and_each_server_has_its_own() {
    // The port is kept (stats_relay.port): a server still running when Huragok comes back finds it there again
    let service = FakeService::start(201).await;
    let (relay, _) = relay("ports");
    let target = Target { upstream: Some(service.url()), log: None };
    let first = relay.listen(1, None, target.clone()).unwrap();
    let second = relay.listen(2, None, target.clone()).unwrap();
    assert_ne!(first, second);
    assert_eq!(relay.listen(1, None, target.clone()).unwrap(), first, "already listening");
    relay.close();
    // Closing lets go of the ports as the runtime drops its tasks (a moment later): as Huragok's own restart does
    for _ in 0..200 {
        if std::net::TcpListener::bind(("127.0.0.1", first)).is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (again, _) = self::relay("ports");
    assert_eq!(again.listen(1, Some(first), target.clone()).unwrap(), first);
    assert_eq!(send(first, "POST", "/v1/matches", b"{}", "").await.0, 201);
    // A port something else holds: the next free one
    let held = std::net::TcpListener::bind(("127.0.0.1", second)).unwrap();
    assert_ne!(again.listen(2, Some(second), target).unwrap(), second);
    drop(held);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_report_sent_in_chunks_or_waiting_to_be_told_to_continue_is_passed_on_whole() {
    let service = FakeService::start(201).await;
    let (relay, handed) = relay("chunked");
    let port = relay.listen(1, None, Target { upstream: Some(service.url()), log: None }).unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream
        .write_all(b"POST /v1/matches HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n")
        .await
        .unwrap();
    let mut told = [0u8; 25];
    stream.read_exact(&mut told).await.unwrap();
    assert_eq!(&told, b"HTTP/1.1 100 Continue\r\n\r\n");
    stream.write_all(b"5\r\n{\"a\":\r\n3\r\n 1}\r\n0\r\n\r\n").await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 201"));
    assert_eq!(service.received()[0].2, b"{\"a\": 1}");
    assert_eq!(handed_once(&handed, 1).await[0].request, b"{\"a\": 1}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_0_10_server_reporting_to_0_9s_address_goes_to_0_10s() {
    // test_r010_integration.py: the relay passes a 0.10 server's reports to 0.10's address for the public service
    let dir = std::env::temp_dir().join(format!("huragok-stats-relay-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("server.log");
    std::fs::write(&log, "[host] Project Reclaimer 0.10.12 (rcl-engine)\n").unwrap();
    assert_eq!(stats::relay::program_in_log(&log).as_deref(), Some("0.10.12"));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_service_that_hangs_holds_up_only_its_own_request() {
    // The Python version's audits 0.6.1 1.5 and 2026-11 8.8: a hung service held Huragok's shared threads, and a slow
    // lookup held other servers' reports behind it. Here each request is a task of its own
    let hung = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let hung_port = hung.local_addr().unwrap().port();
    let holding = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = hung.accept().await {
            held.push(stream); // never answered
        }
    });
    let service = FakeService::start(202).await;
    let (relay, handed) = relay("hung");
    let slow = relay.listen(1, None, Target { upstream: Some(format!("http://127.0.0.1:{hung_port}")), log: None }).unwrap();
    let quick = relay.listen(2, None, Target { upstream: Some(service.url()), log: None }).unwrap();
    let lookup = tokio::spawn(async move { send(slow, "POST", "/v1/unlocks/lookup?protocol=4", b"{\"ids\": []}", "").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let report = tokio::time::timeout(Duration::from_secs(5), send(quick, "POST", "/v1/matches", b"{}", "")).await;
    assert_eq!(report.expect("not held up").0, 202);
    assert_eq!(handed_once(&handed, 1).await[0].server, 2);
    lookup.abort();
    holding.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_report_is_handed_on_even_when_its_server_has_gone_before_the_answer() {
    // The Python version's audit 0.6.1, 1.2: whatever goes wrong after the service has the report (there, writing its
    // copy), the game is still counted, as the server, answered, never sends it again
    let service = FakeService::start(202).await;
    let (relay, handed) = relay("gone");
    let port = relay.listen(1, None, Target { upstream: Some(service.url()), log: None }).unwrap();
    use tokio::io::AsyncWriteExt;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(b"POST /v1/matches HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
    drop(stream); // gone before its answer
    let handed = handed_once(&handed, 1).await;
    assert_eq!((handed.len(), handed[0].status), (1, 202));
    assert_eq!(service.received().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_gzipped_answer_is_passed_back_as_it_came_and_read_unzipped() {
    // statsrelay.readable: a body sent gzipped is read gzipped
    use std::io::Write;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let upstream = listener.local_addr().unwrap().port();
    let mut zipped = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    zipped.write_all(b"{\"players\": []}").unwrap();
    let zipped = zipped.finish().unwrap();
    let sent = zipped.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = [0u8; 4096];
        // The whole request (its head and body may come in two reads): Windows answers a close with unread bytes
        // with a reset, which the relay would read as the service failing
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n{}") {
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => request.extend_from_slice(&buffer[..n]),
            }
        }
        let head = format!("HTTP/1.1 202 Accepted\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n", sent.len());
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&sent).await.unwrap();
        let _ = stream.shutdown().await;
    });
    let (relay, handed) = relay("gzip");
    let port = relay.listen(1, None, Target { upstream: Some(format!("http://127.0.0.1:{upstream}")), log: None }).unwrap();
    let (status, body) = send(port, "POST", "/v1/matches", b"{}", "").await;
    assert_eq!((status, body), (202, zipped), "passed back as it came");
    assert_eq!(handed_once(&handed, 1).await[0].answer, b"{\"players\": []}");
}
