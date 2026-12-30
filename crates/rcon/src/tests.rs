use super::*;
use crate::fake::{self, Fake, Setup};
use tokio::net::TcpListener;

// ---- the pure parts ------------------------------------------------------------------------------------------------

#[test]
fn an_ipv6_address_is_bracketed() {
    assert_eq!(url_for("127.0.0.1", 49300), "ws://127.0.0.1:49300/");
    assert_eq!(url_for("::1", 49300), "ws://[::1]:49300/");
    assert_eq!(url_for("[::1]", 49300), "ws://[::1]:49300/");
}

#[test]
fn a_lockout_is_told_from_a_wrong_password() {
    assert!(is_lockout("Too many wrong passwords: try again in 9 minutes"));
    assert!(is_lockout("refusing this address"));
    assert!(!is_lockout("wrong password"));
}

#[test]
fn a_line_that_sets_a_password_is_masked() {
    assert_eq!(masked("password hunter2"), "password ********");
    assert_eq!(masked("PASSWORD\thunter2"), "PASSWORD ********"); // a tab before the password hides nothing
    assert_eq!(masked("password"), "password");
    assert_eq!(masked("say password is secret"), "say password is secret");
}

#[test]
fn a_ban_the_server_couldnt_save_is_recognised() {
    assert!(save_failed("Ban by Alice failed: Could not save the ban: Cannot replace bans.json: Access is denied."));
    assert!(save_failed("Could not save the ban list: in use"));
    assert!(save_failed("could not save the allowance: x"));
    assert!(!save_failed("Bravo is banned"));
}

#[test]
fn every_kind_of_message_is_read() {
    assert_eq!(parse(r#"{"type":"reply","id":7,"ok":true}"#), Incoming::Reply(7, json!({"type":"reply","id":7,"ok":true})));
    match parse(r#"{"type":"event","event":"join","time":123.5,"player":"abc","name":"Bob"}"#) {
        Incoming::Notice(Notice::Event { name, data, time }) => {
            assert_eq!(name, "join");
            assert_eq!(time, Some(123.5));
            assert_eq!(data.get("player"), Some(&json!("abc")));
            assert!(!data.contains_key("type") && !data.contains_key("event") && !data.contains_key("time"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(parse(r#"{"type":"event","event":"leave","time":0}"#),
        Incoming::Notice(Notice::Event { time: None, .. })), "a time of 0 is no time");
    assert_eq!(parse(r#"{"type":"lagged","missed":12}"#), Incoming::Notice(Notice::Lagged { missed: json!(12) }));
    assert_eq!(parse(r#"{"type":"error","text":"bad"}"#), Incoming::Notice(Notice::ServerError { text: "bad".into() }));
    assert!(matches!(parse(r#"{"type":"brand-new"}"#), Incoming::Notice(Notice::Unknown { .. })), "passed on, not dropped");
    assert!(matches!(parse("not json"), Incoming::Notice(Notice::Unreadable { .. })));
    assert!(matches!(parse("[1,2]"), Incoming::Notice(Notice::Unreadable { .. })));
}

#[test]
fn a_command_too_long_for_one_message_isnt_sent() {
    let long = "x".repeat(MAX_MESSAGE);
    assert_eq!(request(1, "say", &[&long], None), Err(Error::TooLong));
    let ok = request(1, "say", &["hi"], Some("Alice")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&ok).unwrap(), json!({"type":"command","id":1,"command":"say","args":["hi"],"by":"Alice"}));
}

// ---- never a lockout -----------------------------------------------------------------------------------------------

#[test]
fn a_refused_password_is_tried_again_only_when_it_cant_add_up_to_a_lockout() {
    let start = Instant::now();
    let at = |secs: u64| start + Duration::from_secs(secs);
    let mut refusals = Refusals::default();
    assert!(!refusals.refused(at(0), "wrong password"));

    assert_eq!(refusals.may_try(at(5), at(0), false, false), None, "not by itself");
    assert_eq!(refusals.may_try(at(5), at(0), false, true), Some(TryAgain::NewPassword), "a new password, at once");
    assert_eq!(refusals.may_try(at(5), at(0), true, false), Some(TryAgain::ServerStarted), "once after a restart");

    refusals.refused(at(6), "wrong password"); // refused again after that restart
    assert_eq!(refusals.may_try(at(10), at(6), true, false), None, "never twice in a row for one start");
    assert_eq!(refusals.may_try(at(606), at(6), false, false), Some(TryAgain::LockoutOver), "after 10 minutes");

    refusals.clear(); // signed in at last
    refusals.refused(at(700), "wrong password");
    assert_eq!(refusals.may_try(at(705), at(700), true, false), Some(TryAgain::ServerStarted));
}

#[test]
fn a_refusal_is_a_lockout_when_it_says_so_or_the_log_just_did() {
    let start = Instant::now();
    let mut refusals = Refusals::default();
    assert!(refusals.refused(start, "Too many wrong passwords"));
    let mut quiet = Refusals::default();
    quiet.lockout_line(start);
    assert!(quiet.refused(start + Duration::from_secs(30), "refused"), "the log said so a moment ago");
    assert!(!quiet.refused(start + Duration::from_secs(700), "refused"), "long ago doesn't count");
}

// ---- against the fake console (P7) ---------------------------------------------------------------------------------

#[derive(Default)]
struct Files {
    endpoint: Mutex<Option<Endpoint>>,
    key: Mutex<Option<String>>,
}

impl ServerFiles for Files {
    fn name(&self) -> String {
        "Alpha".into()
    }
    fn endpoint(&self) -> Option<Endpoint> {
        self.endpoint.lock().unwrap().clone()
    }
    fn host_key(&self) -> Option<String> {
        self.key.lock().unwrap().clone()
    }
}

/// A fake console on 0.10.12 with this host key.
async fn fake(host_key: Option<&str>) -> Fake {
    Fake::start(Setup { host_key: host_key.map(str::to_string), ..Setup::default() }).await
}

/// The options tests use: answers are quick, here.
fn quick() -> Options {
    Options { command_timeout: Duration::from_secs(10), connect_timeout: Duration::from_secs(5), ..Options::default() }
}

fn client_with(endpoint: Option<Endpoint>, key: Option<&str>, options: Options) -> (Rcon, Arc<Files>, mpsc::UnboundedReceiver<Notice>) {
    let files = Arc::new(Files::default());
    *files.endpoint.lock().unwrap() = endpoint;
    *files.key.lock().unwrap() = key.map(str::to_string);
    let (tx, rx) = mpsc::unbounded_channel();
    let rcon = Rcon::new(files.clone(), tx, options);
    let runner = rcon.clone();
    tokio::spawn(async move { runner.run().await });
    (rcon, files, rx)
}

fn client(fake: &Fake, key: Option<&str>) -> (Rcon, Arc<Files>, mpsc::UnboundedReceiver<Notice>) {
    client_with(Some(fake.endpoint()), key, quick())
}

/// The next notice the test cares about, within a generous limit (slow CI runners).
async fn next(rx: &mut mpsc::UnboundedReceiver<Notice>, wanted: impl Fn(&Notice) -> bool) -> Notice {
    timeout(Duration::from_secs(20), async {
        loop {
            let notice = rx.recv().await.expect("the client is gone");
            if wanted(&notice) {
                return notice;
            }
        }
    })
    .await
    .expect("the notice never came")
}

async fn connected(rx: &mut mpsc::UnboundedReceiver<Notice>) -> Notice {
    next(rx, |n| matches!(n, Notice::Connected { .. })).await
}

/// Every notice that came, none waited for.
fn so_far(rx: &mut mpsc::UnboundedReceiver<Notice>) -> Vec<Notice> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[tokio::test]
async fn it_signs_in_on_the_kept_spot_and_runs_a_command() {
    let fake = fake(Some("HOSTKEY")).await;
    let (rcon, _files, mut rx) = client(&fake, Some("HOSTKEY"));
    assert_eq!(connected(&mut rx).await, Notice::Connected { version: Some("0.10.12".into()), protocol: Some(1), host_slot: true });
    assert_eq!(fake.sign_ins()[0], json!({"type": "auth", "password": "fake-password", "host_key": "HOSTKEY"}));
    let reply = rcon.command("status", &[], Some("Alice")).await.unwrap();
    assert!(reply.ok);
    assert_eq!(reply.data["name"], json!("Fake"));
    assert_eq!(fake.commands()[0]["by"], json!("Alice"));
    assert!(!so_far(&mut rx).iter().any(|n| matches!(n, Notice::Unexpected(_))), "the fake speaks 0.10.12 as known has it");
    rcon.stop();
}

#[tokio::test]
async fn what_happens_on_the_server_reaches_huragok() {
    let fake = fake(Some("K")).await;
    let (rcon, _files, mut rx) = client(&fake, Some("K"));
    connected(&mut rx).await;
    fake.push("join", json!({"admin": false, "id": ID, "ip": "127.0.0.1", "number": 1}));
    match next(&mut rx, |n| matches!(n, Notice::Event { .. })).await {
        Notice::Event { name, data, time } => {
            assert_eq!(name, "join");
            assert_eq!(data["id"], json!(ID));
            assert!(time.is_some_and(|t| t > 1.7e9), "whole Unix seconds");
        }
        other => panic!("{other:?}"),
    }
    rcon.stop();
}

// ---- three results (P4) --------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_command_is_ok_failed_or_no_reply_and_no_reply_is_never_sent_again() {
    let fake = fake(Some("K")).await;
    let options = Options { command_timeout: Duration::from_millis(400), ..quick() };
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), Some("K"), options);
    connected(&mut rx).await;
    // Ok: it ran
    assert_eq!(Outcome::of(&rcon.command("status", &[], None).await), Outcome::Ok);
    // Failed: refused by the server
    let refused = rcon.command("frobnicate", &[], None).await;
    assert_eq!(Outcome::of(&refused), Outcome::Failed);
    assert_eq!(refused.unwrap().text, "Unknown command 'frobnicate'; help lists them.");
    // No reply: it may have run
    fake.go_silent(true);
    let silent = rcon.command("say", &["hello"], None).await;
    assert_eq!(Outcome::of(&silent), Outcome::NoReply);
    let error = silent.unwrap_err();
    assert!(matches!(error, Error::Timeout(_)) && error.may_have_run() && error.why() == Why::NoReply, "{error:?}");
    assert!(error.to_string().contains("'say hello'") && error.to_string().contains("isn't sent again"), "{error}");
    assert_eq!(fake.commands().iter().filter(|c| c["command"] == "say").count(), 1, "never sent again");
    assert_eq!((Outcome::Ok.word(), Outcome::Failed.word(), Outcome::NoReply.word()), ("ok", "failed", "no reply"));
    rcon.stop();
}

#[tokio::test]
async fn a_command_is_never_sent_twice_after_the_connection_drops() {
    let fake = fake(Some("K")).await;
    let (rcon, _files, mut rx) = client(&fake, Some("K"));
    connected(&mut rx).await;
    fake.drop_on_command(true);
    let answer = rcon.command("ban", &["abc"], None).await;
    assert!(matches!(answer, Err(Error::Dropped(_))), "{answer:?}");
    assert_eq!(Outcome::of(&answer), Outcome::NoReply, "sent, then cut: it may have run");
    fake.drop_on_command(false);
    connected(&mut rx).await; // back again
    assert_eq!(fake.commands().len(), 1, "it may already have run: never resent");
    rcon.stop();
}

#[tokio::test]
async fn a_command_while_disconnected_isnt_sent_and_says_why() {
    let fake = fake(Some("K")).await;
    let mut endpoint = fake.endpoint();
    endpoint.password = "wrong".into();
    let (rcon, _files, mut rx) = client_with(Some(endpoint), Some("K"), quick());
    next(&mut rx, |n| matches!(n, Notice::AuthFailed { .. })).await;
    let answer = rcon.command("status", &[], None).await;
    assert_eq!(answer, Err(Error::Unavailable("Alpha isn't connected".into())));
    assert_eq!(Outcome::of(&answer), Outcome::Failed, "never sent");
    rcon.stop();
    // A console that can't be reached says why, by kind
    let closed = closed_port().await;
    let (rcon, _files, mut rx) = client_with(Some(Endpoint { host: "127.0.0.1".into(), port: closed, password: "x".into() }), None, quick());
    next(&mut rx, |n| matches!(n, Notice::Offline { .. })).await;
    assert_eq!(rcon.command("status", &[], None).await, Err(Error::Unavailable("Alpha isn't connected: nothing answers on its port".into())));
    rcon.stop();
}

#[tokio::test]
async fn a_reply_that_comes_late_is_still_logged_the_password_masked() {
    let fake = fake(Some("K")).await;
    let options = Options { command_timeout: Duration::from_millis(300), ..quick() };
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), Some("K"), options);
    connected(&mut rx).await;
    fake.answer_late(Some(Duration::from_millis(900)));
    assert!(matches!(rcon.command("say", &["hello"], Some("Alice")).await, Err(Error::Timeout(_))));
    match next(&mut rx, |n| matches!(n, Notice::LateReply { .. })).await {
        Notice::LateReply { command, ok, text, after } => {
            assert_eq!((command.as_str(), ok, text.as_str()), ("say hello", true, "Said."));
            assert!(after >= Duration::from_millis(800), "{after:?}");
        }
        other => panic!("{other:?}"),
    }
    // A password is never in the log, late or not
    assert!(rcon.command("password", &["hunter2"], None).await.is_err());
    match next(&mut rx, |n| matches!(n, Notice::LateReply { .. })).await {
        Notice::LateReply { command, ok, .. } => assert_eq!((command.as_str(), ok), ("password ********", false)),
        other => panic!("{other:?}"),
    }
    // A reply that answers nothing asked here (as 0.10.12 answers a command with no id) is let go of
    fake.answer_late(None);
    fake.send_raw(r#"{"type": "reply", "id": null, "ok": false, "text": "Unknown command 'x'; help lists them."}"#);
    assert!(rcon.command("status", &[], None).await.unwrap().ok, "the connection carries on");
    assert!(!so_far(&mut rx).iter().any(|n| matches!(n, Notice::LateReply { .. } | Notice::Unexpected(_))));
    rcon.stop();
}

#[test]
fn the_last_200_commands_that_gave_up_are_remembered_and_let_go_of_with_their_connection() {
    let at = Instant::now();
    let late = |id: u64| Late { id, line: format!("say {id}"), command: "say".into(), args: vec![id.to_string()], asked: at };
    let mut list = LateList::default();
    for id in 1..=(LATE_KEPT as u64 + 1) {
        list.gave_up(late(id));
    }
    assert_eq!(list.len(), LATE_KEPT);
    assert_eq!(list.answered(1), None, "the oldest went");
    assert_eq!(list.answered(201), Some(late(201)));
    assert_eq!(list.answered(201), None, "logged once");
    list.clear();
    assert_eq!(list.answered(2), None, "a reply only ever comes back on the connection that asked");
}

// ---- paced reconnects (P5) -----------------------------------------------------------------------------------------

#[test]
fn reconnects_wait_from_2_s_doubling_to_60_s_with_up_to_half_again_at_random() {
    let mut pacing = Pacing::default();
    let bases: Vec<u64> = (0..8)
        .map(|_| {
            let base = pacing.base().as_secs();
            assert_eq!(pacing.next(0), Duration::from_secs(base), "a roll of 0 adds nothing");
            base
        })
        .collect();
    assert_eq!(bases, [2, 4, 8, 16, 32, 60, 60, 60]);
    for base in [2u64, 5, 32, 60] {
        let base = Duration::from_secs(base);
        let most = (0..500).map(|roll| pacing::jitter(base, roll)).max().unwrap();
        assert_eq!(most, Duration::from_secs(base.as_secs() / 2), "whole seconds from 0 to half of {base:?}");
    }
    assert!((0..50).map(|_| pacing::roll()).collect::<HashSet<_>>().len() > 45, "rolls differ");
    pacing.reset();
    assert_eq!(pacing.base(), Duration::from_secs(2));
    pacing.longest();
    assert_eq!(pacing.base(), Duration::from_secs(60), "every spot taken: straight to the longest");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn at_most_8_servers_sign_in_at_once() {
    static GATE: Semaphore = Semaphore::const_new(pacing::AT_ONCE);
    static OPEN: Semaphore = Semaphore::const_new(100);
    for (gate, most) in [(&GATE, 8), (&OPEN, 12)] {
        let fake = Fake::start(Setup { spots: 20, sign_in_delay: Duration::from_millis(400), ..Setup::default() }).await;
        let mut clients: Vec<_> = (0..12).map(|_| client_with(Some(fake.endpoint()), None, Options { use_host_key: false, sign_ins: gate, ..quick() })).collect();
        for (_, _, rx) in &mut clients {
            connected(rx).await;
        }
        if most == 8 {
            assert_eq!(fake.most_signing_in(), 8, "the ninth waits for one of the eight");
        } else {
            assert!(fake.most_signing_in() > 8, "without the gate they all sign in at once: {}", fake.most_signing_in());
        }
        for (rcon, _, _) in &clients {
            rcon.stop();
        }
    }
}

// ---- errors by kind (P6) -------------------------------------------------------------------------------------------

#[test]
fn an_error_is_known_by_its_kind_windows_numbers_too() {
    use std::io::{Error as Io, ErrorKind};
    assert_eq!(why::of_io(&Io::from(ErrorKind::ConnectionRefused)), Why::PortClosed);
    assert_eq!(why::of_io(&Io::from(ErrorKind::TimedOut)), Why::Silent);
    assert_eq!(why::of_io(&Io::from(ErrorKind::ConnectionReset)), Why::LinkDropped);
    assert_eq!(why::of_io(&Io::from(ErrorKind::HostUnreachable)), Why::Unreachable);
    assert_eq!(why::of_io(&Io::from(ErrorKind::AddrNotAvailable)), Why::BadAddress);
    for (code, why) in [(10061, Why::PortClosed), (11001, Why::NameLookup), (10060, Why::Silent), (10051, Why::Unreachable), (10054, Why::LinkDropped)] {
        assert_eq!(why::of_io(&Io::from_raw_os_error(code)), why, "Windows' {code}");
    }
    let lookup = Io::other("failed to lookup address information: Name or service not known");
    assert_eq!(why::of_io(&lookup), Why::NameLookup);
    assert_eq!(why::of_io(&Io::other("something new")), Why::Other);
    use tokio_tungstenite::tungstenite::error::{Error as Ws, ProtocolError, UrlError};
    assert_eq!(why::of_websocket(&Ws::ConnectionClosed), Why::LinkDropped);
    assert_eq!(why::of_websocket(&Ws::Protocol(ProtocolError::ResetWithoutClosingHandshake)), Why::LinkDropped, "a cut, not another program");
    assert_eq!(why::of_websocket(&Ws::Protocol(ProtocolError::HandshakeIncomplete)), Why::WrongService);
    assert_eq!(why::of_websocket(&Ws::Url(UrlError::NoHostName)), Why::BadAddress);
    assert_eq!(why::of_websocket(&Ws::Io(Io::from(ErrorKind::ConnectionRefused))), Why::PortClosed);
    // Every kind says what it is and what to do, each in its own words
    let shorts: HashSet<&str> = Why::ALL.iter().map(|why| why.short()).collect();
    assert_eq!(shorts.len(), Why::ALL.len());
    for why in Why::ALL {
        assert!(why.advice().ends_with('.') && why.advice().len() > why.short().len(), "{why:?}");
    }
    assert_eq!(Error::Auth(fake::LOCKED_OUT.into()).why(), Why::LockedOut);
    assert_eq!(Error::Auth(fake::WRONG_PASSWORD.into()).why(), Why::PasswordRefused);
    assert_eq!(Error::Full(fake::full_words(4)).why(), Why::Full);
}

/// A port nothing listens on (and not a live server's).
async fn closed_port() -> u16 {
    let listener = free_listener().await;
    listener.local_addr().unwrap().port()
}

async fn free_listener() -> TcpListener {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        if !(49170..=49199).contains(&listener.local_addr().unwrap().port()) {
            return listener;
        }
    }
}

async fn offline_why(endpoint: Option<Endpoint>, options: Options) -> (Why, String, Duration) {
    let (rcon, _files, mut rx) = client_with(endpoint, None, options);
    let found = match next(&mut rx, |n| matches!(n, Notice::Offline { .. })).await {
        Notice::Offline { why, detail, retry_in } => (why, detail, retry_in),
        other => panic!("{other:?}"),
    };
    assert_eq!(rcon.offline().map(|(why, _)| why), Some(found.0), "the client says it too");
    rcon.stop();
    found
}

#[tokio::test]
async fn a_console_that_cant_be_reached_says_why_by_kind() {
    let at = |port: u16| Some(Endpoint { host: "127.0.0.1".into(), port, password: "x".into() });
    // Nothing listens
    let (why, _, retry_in) = offline_why(at(closed_port().await), quick()).await;
    assert_eq!(why, Why::PortClosed);
    assert!((Duration::from_secs(2)..=Duration::from_secs(3)).contains(&retry_in), "the first wait: {retry_in:?}");
    // No password: its console is off
    assert_eq!(offline_why(None, quick()).await.0, Why::NoPassword);
    // A web page answers
    let web = free_listener().await;
    let port = web.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = web.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut asked = [0u8; 1024];
            let _ = stream.read(&mut asked).await;
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
        }
    });
    assert_eq!(offline_why(at(port), quick()).await.0, Why::WrongService);
    // Something takes the connection and says nothing
    let quiet = free_listener().await;
    let port = quiet.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = quiet.accept().await {
            held.push(stream);
        }
    });
    let options = Options { connect_timeout: Duration::from_millis(300), ..quick() };
    assert_eq!(offline_why(at(port), options).await.0, Why::Silent);
    // A WebSocket that answers the sign-in with something that isn't a console's answer
    let other = free_listener().await;
    let port = other.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = other.accept().await {
            tokio::spawn(async move {
                let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else { return };
                let _ = ws.next().await;
                let _ = ws.send(Message::text("hello there")).await;
                sleep(Duration::from_secs(1)).await;
            });
        }
    });
    let (rcon, _files, mut rx) = client_with(at(port), None, Options { use_host_key: false, ..quick() });
    let found = next(&mut rx, |n| matches!(n, Notice::Offline { .. })).await;
    assert!(matches!(found, Notice::Offline { why: Why::WrongService, .. }), "{found:?}");
    rcon.stop();
}

// ---- real drops, and what 0.10.12 says ------------------------------------------------------------------------------

#[tokio::test]
async fn a_server_that_crashes_is_reached_again_once_its_port_is_back() {
    let fake = Fake::start(Setup { players: 3, ..Setup::default() }).await;
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    connected(&mut rx).await;
    // Cut, the port still open: back by itself
    fake.drop_all();
    next(&mut rx, |n| *n == Notice::Disconnected).await;
    connected(&mut rx).await;
    // Crashed: the link cut, then the port refuses, each said by kind, until it's back
    fake.crash();
    next(&mut rx, |n| *n == Notice::Disconnected).await;
    let cut = next(&mut rx, |n| matches!(n, Notice::Offline { .. })).await;
    assert!(matches!(cut, Notice::Offline { why: Why::LinkDropped, .. }), "{cut:?}");
    let refused = next(&mut rx, |n| matches!(n, Notice::Offline { .. })).await;
    assert!(matches!(refused, Notice::Offline { why: Why::PortClosed, .. }), "{refused:?}");
    assert!(!rcon.connected());
    fake.come_back().await;
    rcon.wake(); // the server's log says it's up
    connected(&mut rx).await;
    assert!(rcon.offline().is_none(), "signed in: nothing to explain");
    let players = rcon.command("players", &[], None).await.unwrap();
    assert_eq!(players.data["count"], json!(3), "who's on is who came back");
    rcon.stop();
}

#[tokio::test]
async fn the_fakes_ticking_world_speaks_0_10_12_as_known_has_it() {
    let fake = Fake::start(Setup { players: 4, ..Setup::default() }).await;
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    connected(&mut rx).await;
    for _ in 0..400 {
        fake.tick();
    }
    let pushed = fake.pushed();
    let kinds: HashSet<String> = pushed.iter().filter_map(|e| e["event"].as_str().map(str::to_string)).collect();
    for kind in ["join", "leave", "chat", "kill", "phase", "server_phase"] {
        assert!(kinds.contains(kind), "its world has a {kind}: {kinds:?}");
    }
    for event in &pushed {
        let (name, data) = event_of(event.clone());
        assert_eq!(known::check_event(&name, &data), vec![], "{event}");
    }
    for word in ["status", "players", "health", "bans"] {
        let reply = rcon.command(word, &[], None).await.unwrap();
        assert_eq!(known::check_reply(word, &[], &reply.raw), vec![], "{word}");
    }
    // A reply over 32 KiB comes whole
    let help = rcon.command("help", &[], None).await.unwrap();
    assert!(help.text.len() > 32 * 1024, "{}", help.text.len());
    // Every event passed on (they came before the replies asked after them), nothing unexpected said
    let notices = so_far(&mut rx);
    assert!(!notices.iter().any(|n| matches!(n, Notice::Unexpected(_))), "{:?}", notices.iter().find(|n| matches!(n, Notice::Unexpected(_))));
    assert_eq!(notices.iter().filter(|n| matches!(n, Notice::Event { .. })).count(), pushed.len());
    // A tool that fell behind is told so: read as a message of its own
    fake.lagged(1274);
    assert_eq!(next(&mut rx, |n| matches!(n, Notice::Lagged { .. })).await, Notice::Lagged { missed: json!(1274) });
    assert!(!so_far(&mut rx).iter().any(|n| matches!(n, Notice::Unexpected(_))));
    // The same seed, the same world
    let again = Fake::start(Setup { players: 4, ..Setup::default() }).await;
    for _ in 0..400 {
        again.tick();
    }
    let ids = |events: &[Value]| events.iter().map(|e| (e["event"].clone(), e["id"].clone(), e["killer"].clone())).collect::<Vec<_>>();
    assert_eq!(ids(&again.pushed()), ids(&pushed));
    rcon.stop();
}

#[tokio::test]
async fn a_kick_takes_its_time_as_an_argument_of_its_own_and_state_save_announces_saved() {
    let fake = Fake::start(Setup { players: 2, ..Setup::default() }).await;
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    connected(&mut rx).await;
    assert!(rcon.command("kick", &["#1", "45m", "why"], Some("Alice")).await.unwrap().ok);
    assert!(rcon.command("kick", &["#2", "45m why"], Some("Alice")).await.unwrap().ok);
    let kicks: Vec<Value> = fake.pushed().into_iter().filter(|e| e["event"] == "kick").collect();
    assert_eq!((kicks[0]["seconds"].clone(), kicks[0]["reason"].clone(), kicks[0]["by"].clone()), (json!(2700), json!("why"), json!("Alice (RCON)")));
    assert_eq!((kicks[1]["seconds"].clone(), kicks[1]["reason"].clone()), (json!(600), json!("45m why")), "one argument is all reason");
    let saved = rcon.command("state save", &[], Some("Alice")).await.unwrap();
    assert!(saved.ok && saved.text.starts_with("Saved the server's state"));
    let event = next(&mut rx, |n| matches!(n, Notice::Event { name, .. } if name == "saved")).await;
    assert!(matches!(event, Notice::Event { data, .. } if data["kind"] == "state"));
    rcon.stop();
}

#[tokio::test]
async fn five_wrong_passwords_lock_the_address_out_and_a_full_console_never_counts() {
    let fake = Fake::start(Setup { spots: 1, ..Setup::default() }).await;
    let limit = Duration::from_secs(5);
    let mut wrong = fake.endpoint();
    wrong.password = "wrong".into();
    // Every spot taken: refused as full, three times, never counted toward a lockout
    let (holder, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    connected(&mut rx).await;
    for _ in 0..3 {
        let full = one_shot(&fake.endpoint(), "status", &[], None, limit).await;
        assert_eq!(full.as_ref().map_err(Error::why), Err(Why::Full), "{full:?}");
    }
    holder.stop();
    next(&mut rx, |n| *n == Notice::Disconnected).await;
    for _ in 0..2 {
        assert_eq!(one_shot(&wrong, "status", &[], None, limit).await, Err(Error::Auth(fake::WRONG_PASSWORD.into())));
    }
    assert!(one_shot(&fake.endpoint(), "status", &[], None, limit).await.unwrap().ok, "3 full and 2 wrong: no lockout");
    // Five wrong: the next sign-in is refused as a lockout, right password or not
    for _ in 0..3 {
        assert!(one_shot(&wrong, "status", &[], None, limit).await.is_err());
    }
    let locked = one_shot(&fake.endpoint(), "status", &[], None, limit).await;
    assert_eq!(locked, Err(Error::Auth(fake::LOCKED_OUT.into())));
    assert!(is_lockout(fake::LOCKED_OUT) && !is_lockout(fake::WRONG_PASSWORD));
    // And the client knows it for one, and doesn't keep trying
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    assert_eq!(next(&mut rx, |n| matches!(n, Notice::AuthFailed { .. })).await, Notice::AuthFailed { error: fake::LOCKED_OUT.into(), lockout: true });
    assert!(rcon.stopped_reason().unwrap().starts_with("this machine is locked out of the console"));
    rcon.stop();
}

#[tokio::test]
async fn a_refused_password_waits_until_it_changes() {
    let fake = fake(Some("K")).await;
    let mut endpoint = fake.endpoint();
    endpoint.password = "wrong".into();
    let (rcon, files, mut rx) = client_with(Some(endpoint), Some("K"), quick());
    let refused = next(&mut rx, |n| matches!(n, Notice::AuthFailed { .. })).await;
    assert_eq!(refused, Notice::AuthFailed { error: fake::WRONG_PASSWORD.into(), lockout: false });
    assert!(rcon.stopped_reason().unwrap().starts_with("password refused: Sign in first"));
    sleep(Duration::from_millis(3500)).await; // longer than the first waits
    assert_eq!(fake.sign_ins().len(), 1, "a refused password isn't tried again by itself");
    files.endpoint.lock().unwrap().as_mut().unwrap().password = "fake-password".into();
    rcon.wake();
    connected(&mut rx).await;
    assert_eq!(fake.sign_ins()[1]["password"], json!("fake-password"), "tried at once with the new one");
    rcon.stop();
}

#[tokio::test]
async fn a_full_console_is_said() {
    let fake = Fake::start(Setup { spots: 0, ..Setup::default() }).await;
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), Some("not its key"), quick());
    let full = next(&mut rx, |n| matches!(n, Notice::Full { .. })).await;
    assert_eq!(full, Notice::Full { error: fake::full_words(0) });
    rcon.stop();
}

#[tokio::test]
async fn a_ban_the_server_couldnt_save_is_sent_again() {
    let fake = fake(Some("K")).await;
    let (rcon, _files, mut rx) = client(&fake, Some("K"));
    connected(&mut rx).await;
    fake.fail_saves(1);
    let reply = rcon.command("ban", &[ID], Some("Alice")).await.unwrap();
    assert!(reply.ok, "what's answered last counts");
    assert_eq!(fake.commands().len(), 2);
    rcon.stop();
}

#[tokio::test]
async fn it_moves_to_the_kept_spot_when_the_key_appears() {
    let fake = fake(Some("LATE")).await;
    let (rcon, files, mut rx) = client(&fake, None);
    let first = connected(&mut rx).await;
    assert!(matches!(first, Notice::Connected { host_slot: false, .. }));
    *files.key.lock().unwrap() = Some("LATE".into()); // the server just wrote it
    let second = next(&mut rx, |n| matches!(n, Notice::Connected { host_slot: true, .. })).await;
    assert!(matches!(second, Notice::Connected { host_slot: true, .. }));
    assert_eq!(fake.sign_ins().last().unwrap()["host_key"], json!("LATE"));
    rcon.stop();
}

#[tokio::test]
async fn one_command_on_a_normal_spot() {
    let fake = fake(Some("K")).await;
    let reply = one_shot(&fake.endpoint(), "players", &[], None, Duration::from_secs(10)).await.unwrap();
    assert_eq!(reply.data["count"], json!(0));
    assert!(fake.sign_ins()[0].get("host_key").is_none(), "a running Huragok holds the kept spot");
}

// ---- what it knows (D31's guard) -------------------------------------------------------------------------------------

/// A player ID of the headless player that joined the 0.10.12 server on 2 December 2026.
const ID: &str = "aa7a36462dbac4afcb00ff0ab7575fb9a39886d9fda951902e994aeefe2f9d09";

fn event_of(raw: Value) -> (String, Map<String, Value>) {
    match parse(&raw.to_string()) {
        Incoming::Notice(Notice::Event { name, data, .. }) => (name, data),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_0_10_12_says_is_all_known() {
    // Its sign-in's answers: signed in, and every spot taken (as 0.10.12 said them)
    assert_eq!(known::check_sign_in(&json!({"ok": true, "protocol": 1, "server": "E1 Verify", "type": "auth", "version": "0.10.12"})), vec![]);
    let full = "The remote console is full: 4 tools are connected. Close one of them, or run dedicated rcon on the server's own machine, which has a spot kept for it.";
    assert_eq!(known::check_sign_in(&json!({"error": full, "full": true, "ok": false, "type": "auth"})), vec![]);
    assert_eq!(known::check_sign_in(&json!({"error": "Too many wrong passwords from this address: try again later.", "ok": false, "type": "auth"})), vec![]);
    // Its events
    for raw in [
        json!({"admin": false, "event": "join", "id": ID, "ip": "127.0.0.1", "number": 1, "time": 1, "type": "event"}),
        json!({"event": "leave", "id": ID, "name": "Recomp", "number": 1, "time": 1, "type": "event"}),
        json!({"channel": "server", "event": "chat", "text": "Slayer on Guardian starts in 3 seconds.", "time": 1, "type": "event"}),
        json!({"event": "phase", "map": "Guardian", "mode": "Slayer", "phase": "playing", "time": 1, "type": "event"}),
        json!({"event": "phase", "map": "Guardian", "mode": "Slayer", "phase": "finished", "time": 1, "type": "event"}),
        json!({"event": "server_phase", "phase": "countdown", "since": 1, "time": 1, "type": "event"}),
        json!({"event": "server_phase", "phase": "post_game", "since": 1, "time": 1, "type": "event"}),
        json!({"caller": "the server", "event": "vote", "state": "called", "subject": "end the round", "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "kick", "id": ID, "name": "Recomp", "reason": "e1", "seconds": 2700, "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "ban", "expires": 2, "id": ID, "reason": "e1", "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "pardon", "name": "Recomp", "target": ID, "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "mute", "expires": 2, "id": ID, "kind": "voice", "name": "Recomp", "reason": "e1", "shadow": true, "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "unmute", "id": ID, "name": "Recomp", "time": 1, "type": "event"}),
        json!({"by": "E1 probe (RCON)", "event": "saved", "kind": "state", "result": "Saved the server's state in x.", "time": 1, "type": "event"}),
        json!({"action": "reload", "event": "control", "ok": true, "text": "Nothing changed.", "time": 1, "type": "event"}),
        json!({"action": "load", "event": "control", "ok": true, "text": "Selected Slayer on Guardian", "time": 1, "type": "event"}),
        // a player's chat: its kind is known, its fields weren't seen here, so they aren't judged
        json!({"channel": "all", "event": "chat", "id": ID, "name": "Recomp", "text": "hi", "anything": 1, "time": 1, "type": "event"}),
    ] {
        let (name, data) = event_of(raw.clone());
        assert_eq!(known::check_event(&name, &data), vec![], "{raw}");
    }
    // Its replies
    let status = json!({"type": "reply", "id": 2, "ok": true, "text": "…", "data": {
        "address": "[::]:46188", "anti_cheat": "detect", "anti_cheat_active": true, "anti_cheat_hits": "detect",
        "anti_cheat_hits_rejoin": "none", "block_vpn": false, "bots": 0, "hidden": true, "map": "Guardian", "max_ping": 0,
        "max_players": 16, "memory": null, "mode": "Slayer", "name": "E1 Verify", "next": null, "next_games": [],
        "password_required": false, "phase": "no_game", "phase_since": 1, "players": 0, "players_listed": 0,
        "playlist_vote": null, "queue_mode": "play", "server_phase": "lobby", "state": "lobby", "team_scores": {},
        "teams": {"auto": "off"}, "text_chat": true, "voice": true, "vote": null, "votes": true, "weights": {}}});
    assert_eq!(known::check_reply("status", &[], &status), vec![]);
    // Its team settings, as 0.10.12 gave them (E7, 3 December 2026): the defaults, then [defaults.teams] turned on
    for teams in [
        json!({"auto": "off", "joiners_to_smaller_team": false, "keep_parties": false, "lobby_votes": [], "round_balance": false, "round_votes": ["shuffle"], "skill": "recent"}),
        json!({"auto": "balance", "joiners_to_smaller_team": true, "keep_parties": false, "lobby_votes": [], "round_balance": true, "round_votes": ["shuffle"], "skill": "recent"}),
    ] {
        let status = json!({"type": "reply", "id": 2, "ok": true, "data": {"phase": "playing", "server_phase": "in_game", "state": "playing", "teams": teams}});
        assert_eq!(known::check_reply("status", &[], &status), vec![], "{teams}");
    }
    // A player outside a game: alive null (the lobby, after the game)
    let lobby = json!({"type": "reply", "id": 1, "ok": true, "data": {"count": 1, "players": [{"id": ID, "alive": null, "team": "Red"}], "scores": null, "team_scores": {}}});
    assert_eq!(known::check_reply("players", &[], &lobby), vec![]);
    let players = json!({"type": "reply", "id": 1, "ok": true, "text": "…", "data": {"bots": 0, "count": 1, "max_players": 16,
        "players": [{"admin": false, "alive": true, "assists": 0, "betrayals": 0, "clan_tag": null, "deaths": 0, "device": "c9",
        "engine_id": "17836570500409088596", "guest_players": [], "guests": [], "health": 1.0, "id": ID, "ip": "127.0.0.1",
        "kills": 0, "muted": false, "name": "Recomp", "number": 1, "score": 0, "seconds_since_last_death": null,
        "service_tag": null, "shields": 1.0, "suicides": 0, "team": null}], "scores": "live", "team_scores": {}}});
    assert_eq!(known::check_reply("players", &[], &players), vec![]);
    let bans = json!({"type": "reply", "id": 4, "ok": true, "text": "…", "data": {"ips": [], "players": [{"banned_by": "E1 probe (RCON)",
        "banned_by_id": "", "expires": 2, "id": ID, "meta": null, "name": "", "reason": "e1"}]}});
    assert_eq!(known::check_reply("bans", &[], &bans), vec![]);
    let admins = json!({"type": "reply", "id": 5, "ok": true, "text": "…", "data": {"added": [], "configured": ["ab"]}});
    assert_eq!(known::check_reply("admin", &["list"], &admins), vec![]);
    assert_eq!(known::check_reply("admins", &[], &admins), vec![]);
    // A command given whole is read by its first word
    assert_eq!(known::check_reply("admin list", &[], &admins), vec![]);
    // A refusal, and `mutes`' words-only answer, have nothing more to judge
    assert_eq!(known::check_reply("frobnicate", &[], &json!({"id": 34, "ok": false, "text": "Unknown command 'frobnicate'; help lists them.", "type": "reply"})), vec![]);
    assert_eq!(known::check_reply("mutes", &[], &json!({"id": 8, "ok": true, "text": "No mutes.", "type": "reply"})), vec![]);
    // The VPN block (P12-P14), as 0.10.12 answered on 3 December 2026: no list yet, then lists with one failing
    let vpn = json!({"type": "reply", "id": 9, "ok": true, "text": "…", "data": {"allowed": [{"allowed_at": 1796309561, "allowed_by": "E5 (RCON)", "note": "a regular", "target": "203.0.113.9"}], "block_vpn": true, "fail_closed": true, "lists": null, "ranges": null}});
    assert_eq!(known::check_reply("vpn", &[], &vpn), vec![]);
    let vpn = json!({"type": "reply", "id": 9, "ok": true, "text": "…", "data": {"allowed": [], "block_vpn": true, "fail_closed": true, "ranges": 45487, "lists": {
        "memory": 654622, "ranges": 45487, "refreshed_at": 1796309782,
        "sources": [{"asns": 0, "fetched_at": 1796309783, "list": "https://example.org/ipv4.txt", "ranges": 7072}, {"asns": 0, "list": "no-such-list.txt", "problem": "not found", "ranges": 0}],
        "table": {"announced": 808, "asns": 971, "blocks": 107038, "fetched_at": 1796309783, "rows": 719149, "table": "https://example.org/ip2asn.tsv.gz"}}}});
    assert_eq!(known::check_reply("vpn", &[], &vpn), vec![]);
    let check = json!({"type": "reply", "id": 9, "ok": true, "text": "…", "data": {"address": "8.8.8.8", "allowed": false, "list": null, "listed": false, "local": false, "refused": false}});
    assert_eq!(known::check_reply("vpn", &["8.8.8.8"], &check), vec![]);
    let odd = json!({"type": "reply", "id": 9, "ok": true, "data": {"address": "8.8.8.8", "fail_closed": true, "allowed": false}});
    assert_eq!(known::check_reply("vpn", &["8.8.8.8"], &odd), vec![Unexpected::field("the vpn reply for an address", "fail_closed")]);
    // Its messages
    for kind in ["auth", "reply", "event", "lagged", "error"] {
        assert_eq!(known::check_message(&json!({"type": kind})), None);
    }
}

#[test]
fn what_0_10_15_says_is_all_known() {
    // 23 December 2026: a hidden 0.10.15 server of its own (Linux, 127.0.0.1 only), a headless player, then twelve
    // combat bots playing a five-game playlist; every line as it came, the player's ID made up
    assert_eq!(known::check_sign_in(&json!({"ok": true, "protocol": 1, "server": "LZ Night Test", "type": "auth", "version": "0.10.15"})), vec![]);
    for raw in [
        json!({"admin": false, "event": "join", "id": ID, "ip": "127.0.0.1", "number": 1, "time": 1798028913, "type": "event"}),
        json!({"event": "leave", "id": ID, "name": "Nate Hill", "number": 1, "time": 1798029109, "type": "event"}),
        json!({"event": "refused", "id": ID, "ip": "127.0.0.1", "reason": "You are banned from this server for another 60 minutes. Reason: night ban", "time": 1798029780, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "kick", "id": ID, "name": "Nate Hill", "reason": "night kick", "seconds": 60, "time": 1798029109, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "pardon", "name": "Nate Hill", "target": ID, "time": 1798029109, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "ban", "expires": 1798033375, "id": ID, "reason": "night ban", "time": 1798029775, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "unban", "target": ID, "time": 1798029814, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "mute", "expires": 1798029110, "id": ID, "kind": "all", "name": "Nate Hill", "reason": "test", "shadow": true, "time": 1798028990, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "unmute", "id": ID, "name": "Nate Hill", "time": 1798028990, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "admin_added", "id": ID, "name": "Nate Hill", "time": 1798028990, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "admin_removed", "id": ID, "name": "Nate Hill", "time": 1798028990, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "role_added", "id": ID, "name": "Nate Hill", "role": "vip", "time": 1798028991, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "role_removed", "id": ID, "name": "Nate Hill", "role": "vip", "time": 1798028991, "type": "event"}),
        json!({"caller": "the server", "event": "vote", "state": "cancelled", "subject": "end the round", "time": 1798028991, "type": "event"}),
        json!({"by": "Night probe (RCON)", "event": "saved", "kind": "state", "result": "Saved the server's state in x.", "time": 1798029003, "type": "event"}),
        json!({"action": "queue", "event": "control", "ok": true, "text": "Queued Slayer on Valhalla at 1.", "time": 1798029003, "type": "event"}),
        json!({"action": "playlist_vote", "event": "control", "ok": true, "text": "start", "time": 1798029945, "type": "event"}),
        json!({"event": "server_phase", "phase": "voting", "since": 1798029945, "time": 1798029945, "type": "event"}),
        json!({"channel": "server", "event": "chat", "text": "[To Lobby] Nate Hill was kicked by Night probe.", "time": 1798029109, "type": "event"}),
        // A fall (the report byte 1) names no weapon; a kill with one names it by its tag path (0.10.14 on)
        json!({"event": "kill", "killer": "144397373237380178", "report": 1, "time": 1798029281, "type": "event", "victim": "144397373237380178"}),
        json!({"event": "kill", "killer": "144678848214090834", "report": 16, "time": 1798029578, "type": "event", "victim": "144397373237380178", "weapon": "objects\\weapons\\rifle\\assault_rifle\\assault_rifle"}),
    ] {
        let (name, data) = event_of(raw.clone());
        assert_eq!(known::check_event(&name, &data), vec![], "{raw}");
    }
    let (name, data) = event_of(json!({"event": "kill", "killer": "1", "victim": "2", "report": 16, "weapon": 7, "time": 1, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![Unexpected::shape("a kill event's weapon isn't words")]);
    // Its replies: status in a game (with the memory once a game was played, and map_unchecked), players with a
    // player's position, health with where the frame's time goes, and a saved state
    let status = json!({"type": "reply", "id": 2, "ok": true, "data": {"address": "127.0.0.1:46188", "anti_cheat": "detect",
        "anti_cheat_active": true, "anti_cheat_hits": "detect", "anti_cheat_hits_rejoin": "none", "block_vpn": false, "bots": 12,
        "hidden": true, "map": "Narrows", "map_unchecked": false, "max_ping": 0, "max_players": 16,
        "memory": {"engine_heap_mib": 1295, "games": 2, "resident_mib": 2403, "since_start_mib": 1526, "this_game_mib": 327},
        "mode": "Slayer", "name": "LZ Night Test", "next": null, "next_games": [], "password_required": false, "phase": "playing",
        "phase_since": 1798030266, "players": 12, "players_listed": 12, "playlist_vote": null, "queue_mode": "play",
        "server_phase": "in_game", "state": "playing", "team_scores": {}, "teams": {"auto": "off", "joiners_to_smaller_team": false,
        "keep_parties": false, "lobby_votes": [], "round_balance": false, "round_votes": ["shuffle"], "skill": "recent"},
        "text_chat": true, "voice": true, "vote": null, "votes": true, "weights": {"game_types": {}, "games": [], "maps": {}}}});
    assert_eq!(known::check_reply("status", &[], &status), vec![]);
    let players = json!({"type": "reply", "id": 2, "ok": true, "data": {"bots": 0, "count": 1, "max_players": 16, "players": [{
        "admin": false, "alive": true, "assists": 0, "betrayals": 0, "clan_tag": null, "deaths": 0, "device": null,
        "engine_id": "13627666483512100035", "guest_players": [], "guests": [], "health": 1.0, "id": ID, "ip": "127.0.0.1", "kills": 0,
        "muted": false, "name": "Nate Hill", "number": 1, "position": [10.700534, 0.11278087, 16.563211], "score": 0,
        "seconds_since_last_death": null, "service_tag": null, "shields": 1.0, "suicides": 0, "team": null}], "scores": "live", "team_scores": {}}});
    assert_eq!(known::check_reply("players", &[], &players), vec![]);
    let health = json!({"type": "reply", "id": 3, "ok": true, "data": {"ai_actors": 0, "ai_actors_most": 0,
        "download_bytes_per_second": 3825.29, "effective": {"channel_threads": "off", "draw_frames": "off", "encode_once": "off",
        "max_players": "16", "network_model": "enhanced", "tick_rate": "game's own (60 a second)"}, "falling_behind": false,
        "frame_area_ms": {"receive": 0.0479, "send": 0.1571, "ticks": 0.9025}, "frame_area_p50_ms": {"ai": 0.02968, "objects": 0.334057},
        "frame_area_p99_ms": {"ai": 0.080212, "objects": 0.666083}, "frame_area_share_percent": {"ai": 0.703, "ticks": 20.85},
        "frame_ms_max": 56.36, "frame_ms_p50": 16.67, "frame_ms_p99": 16.96, "frame_part_ms": {"ai": 0.0304, "ticks": 0.9025},
        "frame_rate": 59.9, "frames_played_0_ticks_percent": 4.47, "frames_played_1_tick_percent": 95.45,
        "frames_played_2_plus_ticks_percent": 0.08, "game_thread_cpu_percent": 10.86, "game_tick_rate": 60, "max_players": 16,
        "memory_mb": 1796, "objects": 161, "objects_most": 161, "phase": "in_game", "players": 1, "projectiles": 0, "projectiles_most": 0,
        "seconds_behind_last_minute": 3, "tick_ms_max": 53.86, "tick_ms_p50": 0.86, "tick_ms_p99": 1.64, "ticks_per_second": 48.9,
        "upload_bytes_per_second": 4380.21, "uptime_seconds": 114, "version": "0.10.15"}});
    assert_eq!(known::check_reply("health", &[], &health), vec![]);
    let state = json!({"type": "reply", "id": 22, "ok": true, "data": {"build": "0.10.15", "by": "Night probe (RCON)", "forge": null,
        "game": 0, "restore_state": false, "saved": true, "saved_at": 1798028999, "settings": []}});
    assert_eq!(known::check_reply("state", &[], &state), vec![]);
    // A ballot of five games, with None of the above (vote_choices = 5, vote_veto = true): the same shape as 0.10.12's
    let game = |map: &str| json!({"choice": {"base_map": map, "game": "Slayer", "map": map, "mode": "Slayer"}, "votes": 0});
    let ballot = json!({"type": "reply", "id": 1, "ok": true, "data": {"phase": "no_game", "server_phase": "voting", "state": "voting",
        "playlist_vote": {"none": 0, "options": [game("The Pit"), game("Valhalla"), game("Construct"), game("High Ground"), game("Guardian")],
        "playlist": "Night ballot", "round": "83d479f8-d750-de55-0000-000000000002", "seconds_left": 17}}});
    assert_eq!(known::check_reply("status", &[], &ballot), vec![]);
    let roles = json!({"type": "reply", "id": 7, "ok": true, "data": {"devs_as_vip": false, "groups": {"everyone": ["chat.tell"], "members": []},
        "roles": [{"ban_minutes": 60, "can": ["kick"], "holders": [], "name": "mod", "rank": 20, "title": "MOD"}]}});
    assert_eq!(known::check_reply("role", &["list"], &roles), vec![]);
}

#[test]
fn a_playlist_servers_ballot_and_what_plays_read_as_0_10_12_gives_them() {
    // E8, 3 December 2026: a hidden server of its own with a 4-game playlist and two headless players. During the
    // ballot its phase and state are "voting" (E1 had checked a server with no playlist), and status carries the ballot
    let ballot = json!({"type": "reply", "id": 1, "ok": true, "data": {"map": "Valhalla", "mode": "Slayer", "next": null,
        "next_games": [], "phase": "no_game", "server_phase": "voting", "state": "voting", "team_scores": {}, "vote": null,
        "playlist_vote": {"none": 0, "options": [{"choice": {"base_map": "The Pit", "game": "Team Slayer", "map": "The Pit",
        "mode": "Slayer"}, "votes": 0}], "playlist": "E8 probe", "round": "c0dc3ce1-55fe-5396-0000-000000000001", "seconds_left": 8}}});
    assert_eq!(known::check_reply("status", &[], &ballot), vec![]);
    let (name, data) = event_of(json!({"event": "server_phase", "phase": "voting", "since": 1796338794, "time": 1796338794, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![]);
    // In a game: the team scores by name; a queued game in next_games; a players' vote in words
    let playing = json!({"type": "reply", "id": 2, "ok": true, "data": {"phase": "playing", "server_phase": "in_game", "state": "playing",
        "team_scores": {"Red": 0}, "next": null, "next_games": ["Slayer on Guardian"],
        "vote": "vote 1 to end the game called by the server: 0 yes, 0 no, 1 needed of 2 voters, 29 s left (open)", "playlist_vote": null}});
    assert_eq!(known::check_reply("status", &[], &playing), vec![]);
    let health = json!({"type": "reply", "id": 3, "ok": true, "data": {"download_bytes_per_second": 5562.8, "falling_behind": true,
        "frame_ms_max": 1495.4681, "frame_ms_p50": 16.6457, "frame_ms_p99": 17.3724, "frame_rate": 58.509, "memory_mb": 1772,
        "players": 2, "seconds_behind_last_minute": 33, "upload_bytes_per_second": 3344.47, "uptime_seconds": 35, "version": "0.10.12"}});
    assert_eq!(known::check_reply("health", &[], &health), vec![]);
    // Another shape is said, and read around
    let odd = json!({"type": "reply", "id": 4, "ok": true, "data": {"next_games": [{"map": "Guardian"}], "team_scores": [3, 4],
        "vote": {"id": 1}, "playlist_vote": {"options": [{"choice": {"map": "Guardian", "skin": 1}, "votes": 0}], "closes": 3}}});
    assert_eq!(
        known::check_reply("status", &[], &odd),
        vec![
            Unexpected::field("a ballot game's choice in the status reply", "skin"),
            Unexpected::field("the status reply's playlist_vote", "closes"),
            Unexpected::shape("the status reply's next_games isn't a list of words"),
            Unexpected::shape("the status reply's team_scores isn't each team's number"),
            Unexpected::shape("the status reply's vote isn't words"),
        ]
    );
    // A game a console's `load` picked is `next` as an object (0.10.12 and 0.10.15, 23 December 2026); another shape
    // is said
    let loaded = json!({"type": "reply", "id": 3, "ok": true, "data": {"phase": "playing", "server_phase": "in_game", "state": "playing",
        "next": {"base_map": "Guardian", "game": "Slayer", "map": "Guardian", "mode": "Slayer"}, "next_games": []}});
    assert_eq!(known::check_reply("status", &[], &loaded), vec![]);
    let odd = json!({"type": "reply", "id": 3, "ok": true, "data": {"next": {"map": "Guardian", "weight": 2}}});
    assert_eq!(known::check_reply("status", &[], &odd), vec![Unexpected::field("the status reply's next", "weight")]);
    let odd = json!({"type": "reply", "id": 3, "ok": true, "data": {"next": 3}});
    assert_eq!(known::check_reply("status", &[], &odd), vec![Unexpected::shape("the status reply's next isn't a game")]);
    let odd = json!({"type": "reply", "id": 5, "ok": true, "data": {"frame_rate": "60", "falling_behind": "no"}});
    assert_eq!(
        known::check_reply("health", &[], &odd),
        vec![
            Unexpected::shape("the health reply's falling_behind isn't true or false"),
            Unexpected::shape("the health reply's frame_rate isn't a number"),
        ]
    );
}

#[test]
fn what_it_doesnt_know_is_named() {
    let (name, data) = event_of(json!({"event": "medal", "name": "Bob", "time": 1, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![Unexpected::kind("event", "medal")]);
    let (name, data) = event_of(json!({"event": "join", "id": ID, "number": 1, "region": "eu", "time": 1, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![Unexpected::field("a join event", "region")]);
    let (name, data) = event_of(json!({"event": "phase", "phase": "overtime", "time": 1, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![Unexpected::kind("phase word", "overtime")]);
    assert_eq!(known::check_message(&json!({"type": "heartbeat"})), Some(Unexpected::kind("message type", "heartbeat")));
    assert_eq!(known::check_message(&json!({"no": "type"})), Some(Unexpected::kind("message type", "(none)")));
    assert_eq!(
        known::check_sign_in(&json!({"ok": true, "protocol": 2, "type": "auth", "version": "0.11.0", "session": "x"})),
        vec![Unexpected::field("the sign-in's answer", "session"), Unexpected::kind("console protocol", "2")]
    );
    let status = json!({"type": "reply", "id": 1, "ok": true, "data": {"phase": "intermission", "state": "lobby", "map": "Guardian", "ping_limit": 0}});
    assert_eq!(
        known::check_reply("status", &[], &status),
        vec![Unexpected::field("the status reply", "ping_limit"), Unexpected::kind("phase word in the status reply", "intermission")]
    );
    let teams = json!({"type": "reply", "id": 1, "ok": true, "data": {"teams": {"auto": "always", "round_balance": "yes", "fairness": 1}}});
    assert_eq!(
        known::check_reply("status", &[], &teams),
        vec![
            Unexpected::field("the status reply's teams", "fairness"),
            Unexpected::kind("automatic deal in the status reply's teams", "always"),
            Unexpected::shape("the status reply's teams' round_balance isn't true or false"),
        ]
    );
    let alive = json!({"type": "reply", "id": 1, "ok": true, "data": {"players": [{"id": ID, "alive": "down"}]}});
    assert_eq!(known::check_reply("players", &[], &alive), vec![Unexpected::shape("a player's alive in the players reply isn't true, false or null")]);
    let players = json!({"type": "reply", "id": 1, "ok": true, "data": {"players": {"1": {}}}});
    assert_eq!(known::check_reply("players", &[], &players), vec![Unexpected::shape("the players reply's players isn't a list")]);
    let players = json!({"type": "reply", "id": 1, "ok": true, "data": {"count": 1, "players": [{"id": ID, "region": "eu"}]}});
    assert_eq!(known::check_reply("players", &[], &players), vec![Unexpected::field("a player in the players reply", "region")]);
    let odd = json!({"type": "reply", "id": 1, "ok": true, "data": [1, 2], "trace": "x"});
    assert_eq!(
        known::check_reply("health", &[], &odd),
        vec![Unexpected::field("a reply", "trace"), Unexpected::shape("the health reply's data isn't a JSON object")]
    );
}

#[test]
fn a_refusal_in_words_it_doesnt_know_and_the_lagged_and_error_messages_are_judged() {
    // 0.10.12's refusals are known by their words (a wrong password, a lockout); a full console by `full`
    for error in [fake::WRONG_PASSWORD, fake::LOCKED_OUT] {
        assert_eq!(known::check_sign_in(&json!({"type": "auth", "ok": false, "error": error})), vec![], "{error}");
    }
    assert_eq!(known::check_sign_in(&json!({"type": "auth", "ok": false, "full": true, "error": "Any words at all."})), vec![]);
    assert_eq!(
        known::check_sign_in(&json!({"type": "auth", "ok": false, "error": "This address is banned from the console for now."})),
        vec![Unexpected::kind("sign-in refusal", "This address is banned from")]
    );
    assert_eq!(known::check_note(r#"{"type": "lagged", "missed": 1274}"#), vec![]);
    assert_eq!(known::check_note(r#"{"type": "error", "text": "Not a command: x"}"#), vec![]);
    assert_eq!(known::check_note(r#"{"type": "lagged", "missed": 3, "since": 9}"#), vec![Unexpected::field("the lagged message", "since")]);
}

#[tokio::test]
async fn what_it_doesnt_know_is_said_once_and_still_passed_on() {
    let fake = fake(Some("K")).await;
    let (rcon, _files, mut rx) = client(&fake, Some("K"));
    connected(&mut rx).await;
    for _ in 0..2 {
        fake.push("medal", json!({"name": "Bob"}));
    }
    fake.push("leave", json!({"id": ID, "name": "Bob", "number": 1}));
    let mut medals = 0;
    let mut said = Vec::new();
    loop {
        match next(&mut rx, |n| matches!(n, Notice::Event { .. } | Notice::Unexpected(_))).await {
            Notice::Event { name, .. } if name == "leave" => break,
            Notice::Event { name, .. } if name == "medal" => medals += 1,
            Notice::Unexpected(what) => said.push(what),
            _ => {}
        }
    }
    assert_eq!(medals, 2, "passed on as it is, every time");
    assert_eq!(said, vec![Unexpected::kind("event", "medal")], "said once");
    rcon.stop();
}

#[tokio::test]
async fn what_it_doesnt_know_is_said_again_on_a_new_connection() {
    // The guard forgets what each reader met when the server's program says another version (D31): said once for the
    // client's whole life, what an updated program still sends was never learnt again (audit 2026-12-07, E6)
    let fake = Fake::start(Setup::default()).await;
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), None, Options { use_host_key: false, ..quick() });
    let season = || Notice::Unexpected(Unexpected::kind("event", "season_started"));
    let heard = |rx: &mut mpsc::UnboundedReceiver<Notice>| {
        let notices = so_far(rx);
        notices.iter().filter(|n| **n == season()).count()
    };
    connected(&mut rx).await;
    fake.push("season_started", json!({"season": 2}));
    next(&mut rx, |n| *n == season()).await;
    fake.push("season_started", json!({"season": 2}));
    next(&mut rx, |n| matches!(n, Notice::Event { name, .. } if name == "season_started")).await;
    assert_eq!(heard(&mut rx), 0, "said once on a connection");
    // The server starts again (a crash, or its update putting a new program in place)
    fake.crash();
    next(&mut rx, |n| *n == Notice::Disconnected).await;
    fake.come_back().await;
    rcon.wake();
    connected(&mut rx).await;
    fake.push("season_started", json!({"season": 2}));
    next(&mut rx, |n| *n == season()).await;
    rcon.stop();
}

#[tokio::test]
async fn what_its_sign_in_doesnt_know_is_said_after_its_version() {
    // Said before `Connected`, a new program's version then made the guard forget it (audit 2026-12-07, E6)
    let listener = free_listener().await;
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
                use tokio_tungstenite::tungstenite::http::HeaderValue;
                #[allow(clippy::result_large_err)] // the handshake callback's own error type
                let console = |_: &Request, mut response: Response| {
                    response.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(SUBPROTOCOL));
                    Ok(response)
                };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, console).await else { return };
                let _ = ws.next().await;
                let answer = json!({"type": "auth", "ok": true, "protocol": 1, "server": "Raw", "version": "0.10.13", "season": 4});
                let _ = ws.send(Message::text(answer.to_string())).await;
                while let Some(Ok(_)) = ws.next().await {}
            });
        }
    });
    let endpoint = Endpoint { host: "127.0.0.1".into(), port, password: "x".into() };
    let (rcon, _files, mut rx) = client_with(Some(endpoint), None, Options { use_host_key: false, ..quick() });
    let first = next(&mut rx, |n| matches!(n, Notice::Connected { .. } | Notice::Unexpected(_))).await;
    assert!(matches!(first, Notice::Connected { .. }), "{first:?}");
    let then = next(&mut rx, |n| matches!(n, Notice::Unexpected(_))).await;
    assert_eq!(then, Notice::Unexpected(Unexpected::field("the sign-in's answer", "season")));
    rcon.stop();
}

#[tokio::test]
async fn a_save_waits_its_own_time_for_its_reply_and_is_still_sent_once() {
    // `state save` answers once the game is on disk (D41, P2: 30 s), longer than a command's usual wait
    let fake = fake(Some("K")).await;
    let options = Options { command_timeout: Duration::from_millis(300), ..quick() };
    let (rcon, _files, mut rx) = client_with(Some(fake.endpoint()), Some("K"), options);
    connected(&mut rx).await;
    fake.answer_late(Some(Duration::from_millis(700)));
    let usual = rcon.command("state save", &[], Some("Superintendent")).await;
    assert_eq!(Outcome::of(&usual), Outcome::NoReply, "the usual wait is too short");
    let saved = rcon.command_within("state save", &[], Some("Superintendent"), Duration::from_secs(5)).await;
    assert_eq!(Outcome::of(&saved), Outcome::Ok, "{saved:?}");
    assert_eq!(fake.commands().iter().filter(|c| c["command"] == "state save").count(), 2, "each sent once");
    rcon.stop();
}

/// What research R4-R14 saw 0.10.15 send for the event rules' tiers B and C (29 December 2026, a hidden test server,
/// `design/event-rules-research.md`): the vote gate's call, a poll opened and decided, a line said in a colour, the
/// control actions `weight` (which `RCON.md` leaves out), `joins` with who acted, the launch watchdog's `waiting`, a
/// vote's every end and a refusal. Each is known, so none marks the reader unverified.
#[test]
fn what_the_rules_research_saw_on_0_10_15_is_known() {
    for raw in [
        json!({"call": 2, "caller": {"id": ID, "name": "Recomp"}, "event": "vote_gate", "kind": "kick", "target": {"id": ID, "name": "Recomp"}, "time": 1798535711, "type": "event"}),
        json!({"answers": ["Slayer", "Oddball"], "by": "Rules probe", "event": "poll", "id": 1, "question": "Next one?", "state": "opened", "time": 1798536104, "type": "event"}),
        json!({"event": "poll", "id": 1, "question": "Next one?", "state": "cancelled", "time": 1798536107, "type": "event"}),
        json!({"answers": [{"answer": "Yes", "picks": 0}, {"answer": "No", "picks": 0}], "command": null, "event": "poll", "id": 2, "question": "Again?", "state": "decided", "time": 1798536129, "type": "event", "winner": null}),
        json!({"channel": "server", "color": "#33AAFF", "event": "chat", "text": "R7 colour test #33aaff", "time": 1798535909, "type": "event"}),
        json!({"action": "weight", "event": "control", "ok": true, "text": "map Guardian weighs 10, from the next ballot.", "time": 1798535928, "type": "event"}),
        json!({"action": "joins", "by": "Rules probe (RCON)", "event": "control", "ok": true, "text": "joins closed", "time": 1798535926, "type": "event"}),
        json!({"action": "launch_watchdog", "event": "control", "ok": true, "text": "asked again", "time": 1798536200, "type": "event", "waiting": []}),
        json!({"action": "teams", "event": "control", "ok": false, "text": "the game has no teams", "time": 1798535925, "type": "event"}),
        json!({"caller": "the server", "event": "vote", "state": "passed", "subject": "end the game", "time": 1798534222, "type": "event"}),
        json!({"caller": "Recomp (A71)", "event": "vote", "state": "failed", "subject": "kick Recomp (FAF)", "time": 1798534250, "type": "event"}),
        json!({"event": "refused", "id": ID, "ip": "127.0.0.1", "reason": "The host is getting every player's next map ready.", "time": 1798536300, "type": "event"}),
        // A bot's coming and going (`design/event-rules-bots-panels.md` Q3): no reason when it quit or went quiet
        json!({"event": "bot_join", "id": ID, "name": "DJ1", "time": 1798540000, "type": "event"}),
        json!({"event": "bot_leave", "id": ID, "name": "DJ1", "reason": "kick", "time": 1798540010, "type": "event"}),
        json!({"event": "bot_leave", "id": ID, "name": "DJ1", "time": 1798540020, "type": "event"}),
    ] {
        let (name, data) = event_of(raw.clone());
        assert_eq!(known::check_event(&name, &data), vec![], "{raw}");
    }
    let (name, data) = event_of(json!({"action": "teleport", "event": "control", "ok": true, "text": "x", "time": 1, "type": "event"}));
    assert_eq!(known::check_event(&name, &data), vec![Unexpected::kind("control action", "teleport")], "an action it doesn't know is said");
}
