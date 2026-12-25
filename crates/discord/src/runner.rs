//! The bot's I/O, on the service's tokio runtime: the web client (hyper, one request sent once: the outbox keeps the
//! pace, D6) and the gateway (twilight-gateway, one shard). Both only carry out what the bot decided
//! ([`crate::Effect`]) and hand back what came of it ([`crate::Input`]) through `deliver`, which the service points at
//! its fleet's channel. Neither ever logs a token: a request is described by its path's start, never its headers.
//!
//! **Why not twilight-http** (found building this, 2 December 2026): with its rate limiter off, its response future
//! sends a request again at once whenever Discord answers 429, in a loop, until it's taken. That's the very thing the
//! outbox exists to stop (a 429 holds its bucket for as long as Discord says; 10,000 refused requests in 10 minutes
//! get the computer's address banned). So the web client is hyper directly, as twilight-http drives it, with the
//! same TLS; every path names the API version (`/api/v10/…`), so a 429's `retry_after` is in seconds.
//!
//! **Making TLS reads the disk** (found 4 December 2026): the web client's connector and the gateway's config each
//! build a certificate verifier from the system's root certificates, which on Linux are read from `/etc/ssl/certs`, a
//! hundred and more files. Under heavy writing on the computer that took 38 s (WSL beside three full builds): on the
//! fleet's thread it held every server's tick, and on the runtime one of its two threads (the consoles, the local
//! connection). Both are made on the runtime's blocking threads, the web client once.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use twilight_gateway::{ConfigBuilder, Intents, Message, Shard, ShardId};

use crate::bot::{Effect, Input, Token};
use crate::rest::{Call, Method, Outcome, judge};

/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The slowest upload a request's files are given time for, in bytes a second (512 kbit/s, a slow home uplink): the
/// time to send the whole body counts, so a post with a 16 MB film has 15 s and 4 minutes more, never 15 s alone
/// (audit 2026-12-07, C4).
const SLOWEST_UPLOAD: u64 = 64 * 1024;
/// The longest answer read.
const MOST_ANSWER: usize = 5_000_000;
/// Who's asking, as Discord asks a bot to say.
const USER_AGENT: &str = concat!("DiscordBot (https://github.com/twilight-rs/twilight, 0.18) Huragok/", env!("CARGO_PKG_VERSION"));

/// The web client.
pub type Web = Client<hyper_rustls::HttpsConnector<HttpConnector>, Full<Bytes>>;

/// Where Discord is: its own addresses unless a test says otherwise (a fake Discord on this machine).
#[derive(Clone, Debug, Default)]
pub struct Endpoints {
    /// The web API's host and port (`127.0.0.1:46510`), spoken to over plain HTTP; `None`: discord.com.
    pub api: Option<String>,
    /// The gateway's address (`ws://127.0.0.1:46511`); `None`: Discord's.
    pub gateway: Option<String>,
}

/// Where what came of it goes.
pub type Deliver = Arc<dyn Fn(Input) + Send + Sync>;

/// The web client, made once by the first request that needs it (tried again by the next while this computer can't
/// make secure connections).
type WebOnce = Arc<tokio::sync::OnceCell<Web>>;

/// The web client and the gateway.
pub struct Runner {
    rt: tokio::runtime::Handle,
    deliver: Deliver,
    endpoints: Endpoints,
    web: WebOnce,
    gateway: Option<(mpsc::UnboundedSender<String>, tokio::task::JoinHandle<()>)>,
}

impl Runner {
    /// A runner on this runtime, handing what comes back to `deliver`.
    pub fn new(rt: tokio::runtime::Handle, deliver: Deliver, endpoints: Endpoints) -> Runner {
        // rustls takes its cryptography from the process: once, whoever else asked first
        let _ = rustls::crypto::ring::default_provider().install_default();
        Runner { rt, deliver, endpoints, web: Arc::default(), gateway: None }
    }

    /// One of the bot's effects that's Discord's to carry out (the rest are the service's): whether it was one.
    pub fn carry_out(&mut self, effect: &Effect, token: Option<&Token>) -> bool {
        match effect {
            Effect::Http { id, call } => {
                let web = Arc::clone(&self.web);
                let deliver = self.deliver.clone();
                let base = self.base();
                let (id, call, token) = (*id, call.clone(), token.cloned());
                self.rt.spawn(async move {
                    let outcome = match web_client(&web).await {
                        Some(web) => send(&web, &base, &call, token.as_ref()).await,
                        None => Outcome::Unreachable("this computer can't make secure connections".to_owned()),
                    };
                    deliver(Input::Http { id, outcome });
                });
                true
            }
            Effect::Connect { token, intents } => {
                self.disconnect();
                let (tx, rx) = mpsc::unbounded_channel();
                let deliver = self.deliver.clone();
                let task = self.rt.spawn(gateway(token.clone(), *intents, self.endpoints.gateway.clone(), deliver, rx));
                self.gateway = Some((tx, task));
                true
            }
            Effect::Disconnect => {
                self.disconnect();
                true
            }
            Effect::Presence(presence) => {
                if let Some((tx, _)) = &self.gateway {
                    let _ = tx.send(json!({"op": 3, "d": presence}).to_string());
                }
                true
            }
            _ => false,
        }
    }

    fn base(&self) -> String {
        match &self.endpoints.api {
            Some(api) => format!("http://{api}/api/v10/"),
            None => "https://discord.com/api/v10/".to_owned(),
        }
    }

    /// The gateway closed (the bot off, or a new connection coming).
    pub fn disconnect(&mut self) {
        if let Some((_, task)) = self.gateway.take() {
            task.abort();
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// The web client, made on a blocking thread the first time (its TLS reads the system's certificates); `None` while
/// this computer can't make secure connections.
async fn web_client(web: &WebOnce) -> Option<Web> {
    let made = web.get_or_try_init(|| async {
        tokio::task::spawn_blocking(|| {
            let https = hyper_rustls::HttpsConnectorBuilder::new().try_with_platform_verifier().ok()?.https_or_http().enable_http1().build();
            Some(Client::builder(TokioExecutor::new()).build(https))
        })
        .await
        .ok()
        .flatten()
        .ok_or(())
    });
    made.await.ok().cloned()
}

/// The most a download takes: Discord's largest upload for a bot (a Discord boosted to its top tier).
const MOST_FETCHED: usize = 100 * 1024 * 1024;

/// A file Discord keeps, downloaded: from its own addresses alone, never with the token.
async fn fetch(web: &Web, url: &str) -> Outcome {
    if !crate::rest::is_discords_file(url) {
        return Outcome::Refused { status: 0, code: 0, text: "that isn't one of Discord's files".to_owned() };
    }
    let Ok(request) = http::Request::builder().method(http::Method::GET).uri(url).header(http::header::USER_AGENT, USER_AGENT).body(Full::new(Bytes::new())) else {
        return Outcome::Refused { status: 0, code: 0, text: "the request couldn't be made".to_owned() };
    };
    let response = match tokio::time::timeout(TIMEOUT, web.request(request)).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => return Outcome::Unreachable("couldn't reach Discord".to_owned()),
        Err(_) => return Outcome::Unreachable("Discord didn't answer in time".to_owned()),
    };
    let status = response.status().as_u16();
    if status != 200 {
        return Outcome::Refused { status, code: 0, text: format!("Discord didn't give the file ({status})") };
    }
    match tokio::time::timeout(TIMEOUT * 4, Limited::new(response.into_body(), MOST_FETCHED).collect()).await {
        Ok(Ok(collected)) => Outcome::Fetched(collected.to_bytes().to_vec()),
        _ => Outcome::Unreachable("the file was cut off".to_owned()),
    }
}

/// How long a request may take to be sent and answered: its files' upload on a slow line on top.
fn time_for(call: &Call) -> Duration {
    let bytes: u64 = call.files.iter().map(|f| f.bytes.len() as u64).sum();
    TIMEOUT + Duration::from_secs(bytes / SLOWEST_UPLOAD)
}

/// One request, sent once, and what came of it judged. Its texts and its reason never name this computer or its
/// account ([`crate::rest::hidden`]).
pub async fn send(web: &Web, base: &str, call: &Call, token: Option<&Token>) -> Outcome {
    if call.fetch {
        return fetch(web, &call.path).await;
    }
    let method = match call.method {
        Method::Get => http::Method::GET,
        Method::Post => http::Method::POST,
        Method::Patch => http::Method::PATCH,
        Method::Put => http::Method::PUT,
        Method::Delete => http::Method::DELETE,
    };
    let mut builder = http::Request::builder().method(method).uri(format!("{base}{}", call.path)).header(http::header::USER_AGENT, USER_AGENT);
    let sent_token = call.auth && token.is_some();
    if call.auth
        && let Some(token) = token
    {
        builder = builder.header(http::header::AUTHORIZATION, format!("Bot {}", token.expose()));
    }
    if let Some(reason) = &call.reason {
        let reason = process::private::hide(reason);
        let encoded: String = reason.bytes().map(|b| if b.is_ascii_alphanumeric() || b" .,:;-_()'!?".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        builder = builder.header("x-audit-log-reason", encoded);
    }
    let body = match &call.body {
        _ if !call.files.is_empty() => {
            let boundary = format!("huragok{:x}{:x}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            let (kind, bytes) = call.multipart(&boundary);
            builder = builder.header(http::header::CONTENT_TYPE, kind);
            Full::new(Bytes::from(bytes))
        }
        Some(body) => {
            builder = builder.header(http::header::CONTENT_TYPE, "application/json");
            Full::new(Bytes::from(serde_json::to_vec(&crate::rest::hidden(body)).unwrap_or_default()))
        }
        None => Full::new(Bytes::new()),
    };
    let Ok(request) = builder.body(body) else {
        return Outcome::Refused { status: 0, code: 0, text: "the request couldn't be made".to_owned() };
    };
    let response = match tokio::time::timeout(time_for(call), web.request(request)).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => return Outcome::Unreachable("couldn't reach Discord".to_owned()),
        Err(_) => return Outcome::Unreachable("Discord didn't answer in time".to_owned()),
    };
    let status = response.status().as_u16();
    let headers: Vec<(String, String)> = response.headers().iter().map(|(k, v)| (k.as_str().to_lowercase(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
    let body = match tokio::time::timeout(TIMEOUT, Limited::new(response.into_body(), MOST_ANSWER).collect()).await {
        Ok(Ok(collected)) => collected.to_bytes(),
        _ => return Outcome::Unreachable("Discord's answer was cut off".to_owned()),
    };
    judge(status, &body, sent_token, &|name| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()))
}

/// The gateway: one shard, connected with these intents, its dispatches handed on as they come, presence updates sent
/// as asked. Twilight resumes and reconnects by itself; a close it gives up on is handed on (4004 a bad token, 4014
/// an intent the portal hasn't switched on).
async fn gateway(token: Token, intents: u64, url: Option<String>, deliver: Deliver, mut commands: mpsc::UnboundedReceiver<String>) {
    // Its config makes its TLS from the system's certificates: on a blocking thread (twilight panics on a system with
    // none, which the web client says as it can't make secure connections)
    let made = tokio::task::spawn_blocking(move || {
        let config = ConfigBuilder::new(token.expose().to_owned(), Intents::from_bits_truncate(intents));
        match url {
            Some(url) => config.proxy_url(url).build(),
            None => config.build(),
        }
    })
    .await;
    let Ok(config) = made else {
        deliver(Input::Closed { why: "this computer can't make secure connections".to_owned(), code: None, fatal: true });
        return;
    };
    let mut shard = Shard::with_config(ShardId::ONE, config);
    loop {
        tokio::select! {
            message = shard.next() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let Ok(value) = serde_json::from_str::<Value>(&text) else { continue };
                        if value.get("op").and_then(Value::as_u64) == Some(0)
                            && let Some(event) = value.get("t").and_then(Value::as_str)
                        {
                            deliver(Input::Dispatch { event: event.to_owned(), data: value.get("d").cloned().unwrap_or(Value::Null) });
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let code = frame.as_ref().map(|f| f.code);
                        let fatal = code.is_some_and(|c| c == 4004 || (4010..=4014).contains(&c));
                        deliver(Input::Closed { why: frame.map(|f| f.reason.into_owned()).unwrap_or_else(|| "closed".to_owned()), code, fatal });
                        if fatal {
                            return;
                        }
                    }
                    Some(Err(_)) => {} // twilight tries again by itself
                    None => {
                        deliver(Input::Closed { why: "the connection ended".to_owned(), code: None, fatal: true });
                        return;
                    }
                }
            }
            command = commands.recv() => {
                match command {
                    Some(json) => shard.send(json),
                    None => return,
                }
            }
        }
    }
}
