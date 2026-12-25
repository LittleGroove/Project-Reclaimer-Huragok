//! The real web client (twilight-http, its rate limiter off) and the real gateway (twilight-gateway) against the fake
//! Discord over this machine's network: what only the wire can show. The API version on every request, a slow down
//! read in seconds, a page in front of Discord read as unreachable, a bad token said; signing in, a dispatch handed
//! on, a bad token and an intent the portal hasn't switched on said as Discord's close codes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use discord::fake::{self, Fake, serve};
use discord::runner::{Endpoints, Runner};
use discord::{Call, Effect, Input, Outcome, Token};
use serde_json::json;

/// How long the bot may take to reach the fake: it makes its TLS first, from this computer's certificates, which on
/// Linux are read from disk and took 38 s under heavy writing on the computer (WSL, 4 December 2026). Each exchange's
/// own wait starts once the bot is there.
const REACHING: Duration = Duration::from_secs(120);

struct Wire {
    rt: tokio::runtime::Runtime,
    fake: serve::Shared,
    served: serve::Served,
    got: Arc<Mutex<Vec<Input>>>,
    runner: Runner,
}

fn wire() -> Wire {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let fake: serve::Shared = Arc::new(Mutex::new(Fake::new()));
    let served = rt.block_on(serve::serve(fake.clone()));
    let got: Arc<Mutex<Vec<Input>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = got.clone();
    let deliver: discord::runner::Deliver = Arc::new(move |input| sink.lock().unwrap().push(input));
    let runner = Runner::new(rt.handle().clone(), deliver, Endpoints { api: Some(served.api.clone()), gateway: Some(served.gateway.clone()) });
    Wire { rt, fake, served, got, runner }
}

impl Wire {
    /// How many of what the fake saw say `what`.
    fn seen(&self, what: &str) -> usize {
        self.served.seen.lines().iter().filter(|line| line.contains(what)).count()
    }

    /// Waits up to [`REACHING`] for the fake to see one more `what` than it had: the bot reaching it.
    fn reached(&self, what: &str, before: usize) {
        let deadline = Instant::now() + REACHING;
        while self.seen(what) <= before {
            assert!(Instant::now() < deadline, "the bot never reached the fake in {} s ({what}); it saw {:?}", REACHING.as_secs(), self.served.seen.lines());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// One request through the real client: what came of it, within 20 s of the request reaching the fake.
    fn send(&mut self, call: Call, token: &str) -> Outcome {
        self.got.lock().unwrap().clear();
        let token = Token::new(token);
        let before = self.seen("a request");
        self.runner.carry_out(&Effect::Http { id: 7, call }, Some(&token));
        self.reached("a request", before);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(Input::Http { outcome, .. }) = self.got.lock().unwrap().iter().find(|i| matches!(i, Input::Http { .. })).cloned() {
                return outcome;
            }
            assert!(Instant::now() < deadline, "no answer came; the fake saw {:?}", self.served.seen.lines());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The gateway connected with this token and these intents, once it has reached the fake.
    fn connect(&mut self, token: &str, intents: u64) {
        let before = self.seen("a connection");
        self.runner.carry_out(&Effect::Connect { token: Token::new(token), intents }, None);
        self.reached("a connection", before);
    }

    /// Waits up to 30 s for an input that matches.
    fn wait_for(&self, what: &str, matches: impl Fn(&Input) -> bool) -> Input {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(found) = self.got.lock().unwrap().iter().find(|i| matches(i)).cloned() {
                return found;
            }
            assert!(Instant::now() < deadline, "{what} never came: {:?}; the fake saw {:?}", self.got.lock().unwrap(), self.served.seen.lines());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn the_web_client_names_the_api_version_and_judges_discords_answers() {
    let mut w = wire();
    let me = w.send(Call::get("users/@me"), fake::TOKEN);
    assert_eq!(me.data().and_then(|d| d["id"].as_str()), Some(fake::BOT), "{me:?}");
    assert_eq!(*w.served.unversioned.lock().unwrap(), 0, "every request names the API version");
    w.fake.lock().unwrap().slow_once.push(("applications".into(), 0.387, false));
    assert_eq!(w.send(Call::get("applications/@me"), fake::TOKEN), Outcome::SlowDown { retry_after: 0.387, everything: false }, "in seconds, never milliseconds");
    let asked = w.fake.lock().unwrap().requests.iter().filter(|(_, p)| p == "applications/@me").count();
    assert_eq!(asked, 1, "a 429 is never sent again at once (twilight-http's own client would, without its rate limiter)");
    w.fake.lock().unwrap().page = Some(502);
    assert!(matches!(w.send(Call::get("users/@me"), fake::TOKEN), Outcome::Unreachable(_)), "a page in front of Discord");
    w.fake.lock().unwrap().page = None;
    assert!(matches!(w.send(Call::get("users/@me"), "a.wrong.token"), Outcome::BadToken(_)));
    let refused = w.send(Call::new(discord::Method::Post, format!("channels/{}/messages", fake::STAFF), Some(json!({"content": ""}))), fake::TOKEN);
    assert!(matches!(refused, Outcome::Refused { status: 400, .. }), "{refused:?}");
    let posted = w.send(Call::new(discord::Method::Post, format!("channels/{}/messages", fake::STAFF), Some(json!({"content": "hello"}))).because("a test"), fake::TOKEN);
    assert!(matches!(posted, Outcome::Done { remaining: Some(4), .. }), "the rate limit's headers read: {posted:?}");
    let callback = w.send(Call::new(discord::Method::Post, "interactions/1/x/callback", Some(json!({"type": 4, "data": {"content": "x"}}))).without_token(), fake::TOKEN);
    assert!(matches!(callback, Outcome::Refused { status: 404, .. }), "an interaction that isn't there: {callback:?}");
    w.rt.block_on(async { tokio::time::sleep(Duration::from_millis(10)).await });
}

#[test]
fn a_post_with_files_reaches_discord_as_a_form_with_every_byte() {
    let mut w = wire();
    let film: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
    let call = Call::new(discord::Method::Post, format!("channels/{}/messages", fake::STAFF), Some(json!({"content": "Game over"})))
        .with_files(vec![discord::File::new("kills.txt", b"Alpha killed Bravo\n".to_vec()), discord::File::new("game.film", film.clone())]);
    let posted = w.send(call, fake::TOKEN);
    assert!(matches!(posted, Outcome::Done { .. }), "{posted:?}");
    let fake = w.fake.lock().unwrap();
    let names: Vec<(String, usize)> = fake.uploads.iter().map(|(_, _, name, size)| (name.clone(), *size)).collect();
    assert_eq!(names, vec![("kills.txt".to_owned(), 19), ("game.film".to_owned(), film.len())]);
    assert_eq!(fake.in_channel(fake::STAFF).last().map(|p| Fake::text_of(p)), Some("Game over".to_owned()), "the body went as payload_json");
}

/// A post with files is given the time its upload needs on a slow line, not the 15 s of a request without files: here
/// "Discord" reads the upload at about 100 KB/s (a slow home uplink), so 2 MB takes about 20 s, and the post goes
/// (audit 2026-12-07, C4: a film over a home uplink was "unreachable" every time, the whole Carnage Report lost).
#[test]
fn a_post_whose_files_take_longer_than_15_s_to_upload_still_goes() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    // Reads 100 KiB a second, and answers once it has the whole request (the form's last boundary)
    let listener = rt.block_on(serve::listener());
    let address = listener.local_addr().unwrap().to_string();
    rt.spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut chunk = vec![0u8; 10 * 1024];
                let mut read = 0usize;
                let mut tail: Vec<u8> = Vec::new();
                let started = Instant::now();
                loop {
                    match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => {
                            read += n;
                            tail.extend_from_slice(&chunk[..n]);
                            tail.drain(..tail.len().saturating_sub(n + 4));
                        }
                    }
                    if tail.windows(4).any(|w| w == b"--\r\n") {
                        break;
                    }
                    let due = Duration::from_secs_f64(read as f64 / (100.0 * 1024.0));
                    if let Some(wait) = due.checked_sub(started.elapsed()) {
                        tokio::time::sleep(wait).await;
                    }
                }
                let body = br#"{"id": "1", "channel_id": "4006"}"#;
                let head = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(body).await;
            });
        }
    });
    let got: Arc<Mutex<Vec<Input>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = got.clone();
    let deliver: discord::runner::Deliver = Arc::new(move |input| sink.lock().unwrap().push(input));
    let mut runner = Runner::new(rt.handle().clone(), deliver, Endpoints { api: Some(address), gateway: None });
    let film = discord::File::new("game.film", vec![7u8; 2 * 1024 * 1024]);
    let call = Call::new(discord::Method::Post, "channels/4006/messages", Some(json!({"content": "Carnage report"}))).with_files(vec![film]);
    let started = Instant::now();
    runner.carry_out(&Effect::Http { id: 1, call }, Some(&Token::new(fake::TOKEN)));
    let outcome = loop {
        if let Some(Input::Http { outcome, .. }) = got.lock().unwrap().first().cloned() {
            break outcome;
        }
        assert!(started.elapsed() < REACHING, "no outcome in {} s", REACHING.as_secs());
        std::thread::sleep(Duration::from_millis(50));
    };
    let took = started.elapsed().as_secs_f64();
    assert!(matches!(outcome, Outcome::Done { .. }), "after {took:.1} s: {outcome:?}");
    assert!(took > 15.0, "the line was as slow as meant: {took:.1} s");
}

#[test]
fn the_gateway_signs_in_and_hands_on_each_dispatch() {
    let mut w = wire();
    w.connect(fake::TOKEN, 1);
    let ready = w.wait_for("READY", |i| matches!(i, Input::Dispatch { event, .. } if event == "READY"));
    let Input::Dispatch { data, .. } = ready else { unreachable!() };
    assert_eq!(data["user"]["id"], fake::BOT);
    w.wait_for("GUILD_CREATE", |i| matches!(i, Input::Dispatch { event, .. } if event == "GUILD_CREATE"));
    assert_eq!(w.fake.lock().unwrap().identifies, 1);
    w.fake.lock().unwrap().outgoing.push_back(("INTERACTION_CREATE".into(), json!({"id": "9", "type": 2, "token": "t", "data": {"name": "huragok"}})));
    w.wait_for("an interaction", |i| matches!(i, Input::Dispatch { event, .. } if event == "INTERACTION_CREATE"));
    w.runner.carry_out(&Effect::Presence(json!({"since": null, "activities": [{"name": "2 on", "type": 3}], "status": "online", "afk": false})), None);
    let deadline = Instant::now() + Duration::from_secs(20);
    while w.fake.lock().unwrap().presences.is_empty() {
        assert!(Instant::now() < deadline, "the presence never came");
        std::thread::sleep(Duration::from_millis(20));
    }
    w.runner.disconnect();
}

/// Discord's Reconnect (op 7): twilight closes, connects again and resumes the session. What's handed on is a close
/// that isn't fatal, then RESUMED and no new sign-in: the bot takes RESUMED as being back in its Discord, since a
/// resumed session gets no GUILD_CREATE (audit 2026-12-07, C1).
#[test]
fn a_reconnect_from_discord_is_resumed_and_handed_on_as_resumed() {
    let mut w = wire();
    w.connect(fake::TOKEN, 1);
    w.wait_for("GUILD_CREATE", |i| matches!(i, Input::Dispatch { event, .. } if event == "GUILD_CREATE"));
    let before = w.seen("a connection");
    w.fake.lock().unwrap().outgoing.push_back((serve::RECONNECT.into(), json!(null)));
    w.reached("a connection", before);
    w.wait_for("RESUMED", |i| matches!(i, Input::Dispatch { event, .. } if event == "RESUMED"));
    let inputs = w.got.lock().unwrap().clone();
    let closes: Vec<&Input> = inputs.iter().filter(|i| matches!(i, Input::Closed { .. })).collect();
    assert!(!closes.is_empty() && closes.iter().all(|c| matches!(c, Input::Closed { fatal: false, .. })), "a resume is a close the bot never gives up on: {closes:?}");
    assert_eq!(w.fake.lock().unwrap().identifies, 1, "resumed, not signed in again");
    w.runner.disconnect();
}

#[test]
fn a_bad_token_and_an_intent_the_portal_refuses_are_said_as_discords_close_codes() {
    let mut w = wire();
    w.connect("a.wrong.token", 1);
    let closed = w.wait_for("a close", |i| matches!(i, Input::Closed { .. }));
    assert!(matches!(closed, Input::Closed { code: Some(4004), fatal: true, .. }), "{closed:?}");
    w.got.lock().unwrap().clear();
    w.fake.lock().unwrap().flags = 0;
    w.connect(fake::TOKEN, 3);
    let closed = w.wait_for("a close", |i| matches!(i, Input::Closed { .. }));
    assert!(matches!(closed, Input::Closed { code: Some(4014), fatal: true, .. }), "{closed:?}");
}
