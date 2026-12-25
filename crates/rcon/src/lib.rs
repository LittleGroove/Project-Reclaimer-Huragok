// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! One signed-in RCON WebSocket connection per server, shared by every part of Huragok. Ported from the Python
//! version's `rcon.py`, with the rules it learned:
//!
//! - **The kept spot.** A server takes 4 signed-in tools, plus one spot kept for its own machine. Huragok signs in on
//!   that spot with the key in `data/<server>/rcon-host.key`, so moderators keep all 4. A stale key still signs in,
//!   silently on a normal spot, so after signing in the key is read again, and Huragok reconnects once if it changed
//!   (the server rewrites it at every start). Signed in before a just-started server wrote its key, Huragok moves to
//!   the kept spot as soon as the key appears.
//! - **Never a lockout.** 5 wrong passwords in 10 minutes lock the address out: every tool on this machine, right
//!   password or not, until the oldest of them is 10 minutes old. So a refused password is tried again only when
//!   trying can't add up to a lockout: at once when the password in the files changes, once after the server starts
//!   again, and otherwise once every 10 minutes ([`Refusals`]). Never twice in a row for one start.
//! - **A command is never sent twice.** After a dropped connection it may already have run.
//! - **A ban the server couldn't save** (a file something else held open, on Windows) is sent again a moment later,
//!   twice at most.
//! - **What it doesn't know is said, never guessed at** (D31): a sign-in, message, event or reply that isn't as
//!   [`known`] has it is passed on as it is and said once a connection as [`Notice::Unexpected`], for the guard.
//!
//! And from ONI RCON's spec (`design/oni-rcon/02`, P4-P7; `PORTED.md` says what came from where):
//!
//! - **Three results** ([`Outcome`]): ok, failed, or no reply (sent, and it may have run: never sent again). A reply
//!   that comes after its command gave up waiting is still logged ([`Notice::LateReply`]), the last 200 such commands
//!   remembered on each connection.
//! - **Paced reconnects** ([`pacing`]): from 2 s doubling to 60 s with a random few seconds more, and at most 8 servers
//!   signing in at once across the fleet.
//! - **Errors explained by kind** ([`Why`]): why the console can't be reached, from the error itself, with a few words
//!   for a row and what to do ([`Notice::Offline`], [`Rcon::offline`]).
//! - **A fake console** ([`fake`], with the `fake` feature): 0.10.12's own words and shapes, a world that ticks, and
//!   real drops.

#![warn(missing_docs)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, Semaphore, mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod known;
pub mod pacing;
pub mod why;

pub use known::READER;
pub use pacing::Pacing;
pub use surfaces::Unexpected;
pub use why::Why;

/// The RCON protocol version this code was written for.
pub const PROTOCOL: i64 = 1;
/// The WebSocket subprotocol the console speaks.
pub const SUBPROTOCOL: &str = "reclaimer-rcon";
/// The longest command Huragok sends in one WebSocket message. What the console sends back has no such limit
/// (0.10.12's `help` is 32,890 bytes): the client takes up to 64 MiB.
pub const MAX_MESSAGE: usize = 16 * 1024;
/// Commands that gave up waiting whose late replies are still logged, on each connection; past it the oldest goes.
pub const LATE_KEPT: usize = 200;
/// Before a refused password is tried again by the clock alone: a lockout lasts 10 minutes.
pub const REFUSED_RETRY: Duration = Duration::from_secs(600);
/// How often a refused client looks for a new password in the files.
pub const REFUSED_POLL: Duration = Duration::from_secs(5);
/// Refusals within [`REFUSED_RETRY`] after which only the clock or a new password tries again.
pub const REFUSED_PER_WINDOW: usize = 2;
/// How long a just-started server has to write its host key before Huragok stops waiting to move spots.
pub const HOST_KEY_WAIT: Duration = Duration::from_secs(120);
const HOST_KEY_POLL: Duration = Duration::from_secs(2);
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_FOR: Duration = Duration::from_secs(40);
const SAVE_RETRIES: [Duration; 2] = [Duration::from_millis(500), Duration::from_millis(1500)];
const SECRET_COMMANDS: [&str; 1] = ["password"];
const LOCKOUT_WORDS: [&str; 5] = ["too many", "locked", "refusing", "try again", "minutes"];
/// Unexpected things said once each on a connection, at most this many (X5).
const SAID_KEPT: usize = 64;

/// `ws://host:port/`, with an IPv6 address in brackets as URLs need it.
pub fn url_for(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("ws://[{host}]:{port}/")
    } else {
        format!("ws://{host}:{port}/")
    }
}

/// Whether a refusal says the address is locked out, rather than that the password was wrong.
pub fn is_lockout(error: &str) -> bool {
    let text = error.to_lowercase();
    LOCKOUT_WORDS.iter().any(|word| text.contains(word))
}

/// A console line as logs and transcripts keep it: `password ********` for one that sets a password.
pub fn masked(line: &str) -> String {
    let mut words = line.trim().splitn(2, char::is_whitespace);
    match (words.next(), words.next()) {
        (Some(first), Some(rest))
            if !rest.trim().is_empty() && SECRET_COMMANDS.contains(&first.to_lowercase().as_str()) =>
        {
            format!("{first} ********")
        }
        _ => line.to_string(),
    }
}

/// A change to the ban list the server couldn't save, in the program's words: "Ban by Alice failed: Could not save
/// the ban: Cannot replace bans.json: Access is denied." (a ban), "Could not save the ban list: …" (an unban, an
/// admin, the vote-kick immune list), "Could not save the allowance: …" (vpnallow).
pub fn save_failed(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("could not save the ban") || text.contains("could not save the allowance")
}

/// Where a server's console is, and its password, as the server's own files say now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The host.
    pub host: String,
    /// The TCP port.
    pub port: u16,
    /// The password.
    pub password: String,
}

/// What the client reads from a server's files. Read fresh every time: the files change (a restart rewrites the
/// host key; the host can change the password).
pub trait ServerFiles: Send + Sync + 'static {
    /// The server's name, for messages.
    fn name(&self) -> String;
    /// Its console and password; `None` without a password.
    fn endpoint(&self) -> Option<Endpoint>;
    /// The key for the spot kept for this machine; `None` until the server has written it.
    fn host_key(&self) -> Option<String>;
}

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not connected right now; the command was not sent.
    Unavailable(String),
    /// Sent, but no reply in time. It may still have run: don't resend it (a late reply is still logged).
    Timeout(String),
    /// Sent, then the connection dropped before its reply. It may have run: don't resend it.
    Dropped(String),
    /// The server refused the password.
    Auth(String),
    /// Every spot on the console is taken.
    Full(String),
    /// Too long for one RCON message (16 KiB); not sent.
    TooLong,
    /// The connection couldn't be made or broke: why, by kind, and the error's own words.
    Connection(Why, String),
}

impl Error {
    /// Sent, with no reply: it may have run, and it's never sent again.
    pub fn may_have_run(&self) -> bool {
        matches!(self, Error::Timeout(_) | Error::Dropped(_))
    }

    /// Why, by kind (P6).
    pub fn why(&self) -> Why {
        match self {
            Error::Unavailable(_) => Why::NotConnected,
            Error::Timeout(_) | Error::Dropped(_) => Why::NoReply,
            Error::Auth(error) => {
                if is_lockout(error) {
                    Why::LockedOut
                } else {
                    Why::PasswordRefused
                }
            }
            Error::Full(_) => Why::Full,
            Error::TooLong => Why::TooLong,
            Error::Connection(why, _) => *why,
        }
    }

    fn connection(why: Why, detail: impl Into<String>) -> Error {
        Error::Connection(why, detail.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unavailable(why) | Error::Timeout(why) | Error::Dropped(why) => f.write_str(why),
            Error::Auth(why) => write!(f, "the password was refused: {why}"),
            Error::Full(why) => write!(f, "every spot on the console is taken: {why}"),
            Error::TooLong => f.write_str("command too long for one RCON message (16 KiB)"),
            Error::Connection(why, detail) => write!(f, "{why} ({detail})"),
        }
    }
}

impl std::error::Error for Error {}

/// What became of a command (P4): it ran, it didn't, or nobody knows. Behaviour from ONI RCON's spec,
/// `design/oni-rcon/02` ("Commands, correlation IDs, timeouts and never resent").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The server ran it and said so.
    Ok,
    /// It didn't run: the server refused it, or it was never sent (not connected, too long).
    Failed,
    /// It was sent and no reply came (in time, or before the connection dropped): it may have run, and it's never sent
    /// again. A reply that comes later is still logged.
    NoReply,
}

impl Outcome {
    /// What became of a command, from what [`Rcon::command`] returned.
    pub fn of(result: &Result<Reply, Error>) -> Outcome {
        match result {
            Ok(reply) if reply.ok => Outcome::Ok,
            Ok(_) => Outcome::Failed,
            Err(error) if error.may_have_run() => Outcome::NoReply,
            Err(_) => Outcome::Failed,
        }
    }

    /// Its word: `ok`, `failed`, `no reply`.
    pub const fn word(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::NoReply => "no reply",
        }
    }
}

/// The server's answer to a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// Whether it worked.
    pub ok: bool,
    /// What it said.
    pub text: String,
    /// What it returned, when it returns data (`bans`, `players`).
    pub data: Value,
    /// The whole message.
    pub raw: Value,
}

impl Reply {
    fn from_raw(raw: Value) -> Reply {
        Reply {
            ok: raw.get("ok").and_then(Value::as_bool).unwrap_or(false),
            text: raw.get("text").map(|t| t.as_str().map(str::to_string).unwrap_or_else(|| t.to_string())).unwrap_or_default(),
            data: raw.get("data").cloned().unwrap_or(Value::Null),
            raw,
        }
    }
}

/// What the client tells the rest of Huragok.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// Signed in.
    Connected {
        /// The server's version.
        version: Option<String>,
        /// Its RCON protocol; anything but [`PROTOCOL`] may be misread.
        protocol: Option<i64>,
        /// On the spot kept for this machine.
        host_slot: bool,
    },
    /// The connection ended.
    Disconnected,
    /// Every spot was taken.
    Full {
        /// What the server said.
        error: String,
    },
    /// The password was refused; [`Rcon::stopped_reason`] says what that means and what happens next.
    AuthFailed {
        /// What the server said.
        error: String,
        /// The address is locked out, rather than the password wrong.
        lockout: bool,
    },
    /// Something happened on the server: `join`, `leave`, `chat`, `kick`, `ban`, `phase`, …
    Event {
        /// Its name.
        name: String,
        /// Everything else it said.
        data: Map<String, Value>,
        /// When, as the server said it (seconds since 1970).
        time: Option<f64>,
    },
    /// The client fell behind and the server dropped events.
    Lagged {
        /// How many, as the server said.
        missed: Value,
    },
    /// The server reported an error.
    ServerError {
        /// What it said.
        text: String,
    },
    /// A message this version doesn't know, passed on rather than dropped.
    Unknown {
        /// The message.
        message: Value,
    },
    /// Something that wasn't a message at all.
    Unreadable {
        /// The start of it.
        raw: String,
    },
    /// Something it said that this Huragok doesn't know (a field, a kind, a shape), said once a connection, its
    /// sign-in's after [`Notice::Connected`]: the guard's (D31).
    Unexpected(Unexpected),
    /// The reply to a command that had given up waiting for it (P4): it did reach the server. Only on the connection
    /// that sent it, the last [`LATE_KEPT`] such commands remembered.
    LateReply {
        /// The command as it was sent (`password ********` for one that sets a password).
        command: String,
        /// Whether it worked.
        ok: bool,
        /// What it said.
        text: String,
        /// How long after it was sent.
        after: Duration,
    },
    /// The console can't be reached, or its connection ended badly (P6): why, by kind, the error's own words, and when
    /// it's tried again.
    Offline {
        /// Why, by kind.
        why: Why,
        /// The error's own words.
        detail: String,
        /// The wait before the next try.
        retry_in: Duration,
    },
}

/// One message from the server, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// The answer to the command with this id.
    Reply(u64, Value),
    /// Anything else.
    Notice(Notice),
}

/// Reads one message from the server.
pub fn parse(raw: &str) -> Incoming {
    let start = || raw.chars().take(200).collect::<String>();
    let Ok(message) = serde_json::from_str::<Value>(raw) else {
        return Incoming::Notice(Notice::Unreadable { raw: start() });
    };
    let Value::Object(mut fields) = message else {
        return Incoming::Notice(Notice::Unreadable { raw: start() });
    };
    match fields.get("type").and_then(Value::as_str).unwrap_or("") {
        "reply" => {
            let id = fields.get("id").and_then(Value::as_u64).unwrap_or(0);
            Incoming::Reply(id, Value::Object(fields))
        }
        "event" => {
            let name = fields.get("event").and_then(Value::as_str).unwrap_or("unknown").to_string();
            let time = fields.get("time").and_then(Value::as_f64).filter(|t| *t != 0.0);
            for key in ["type", "event", "time"] {
                fields.remove(key);
            }
            Incoming::Notice(Notice::Event { name, data: fields, time })
        }
        "lagged" => Incoming::Notice(Notice::Lagged { missed: fields.get("missed").cloned().unwrap_or(Value::Null) }),
        "error" => Incoming::Notice(Notice::ServerError {
            text: fields.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        }),
        _ => Incoming::Notice(Notice::Unknown { message: Value::Object(fields) }),
    }
}

/// The rule that keeps Huragok from ever locking this machine out of a console: when a refused password may be
/// tried again. Pure, so it's tested as a table.
#[derive(Debug, Default)]
pub struct Refusals {
    times: VecDeque<Instant>,
    lockout_seen: Option<Instant>,
}

/// Why a refused password may be tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryAgain {
    /// The password in the files changed.
    NewPassword,
    /// The server started again: once per start (a server's lockouts don't outlive it).
    ServerStarted,
    /// 10 minutes have passed: any lockout has ended.
    LockoutOver,
}

impl Refusals {
    /// The server's log said it locked an address out of its console.
    pub fn lockout_line(&mut self, now: Instant) {
        self.lockout_seen = Some(now);
    }

    /// A refusal. Returns whether it's a lockout rather than a wrong password.
    pub fn refused(&mut self, now: Instant, error: &str) -> bool {
        self.times.push_back(now);
        while self.times.front().is_some_and(|t| now.duration_since(*t) >= REFUSED_RETRY) {
            self.times.pop_front();
        }
        is_lockout(error) || self.lockout_seen.is_some_and(|seen| now.duration_since(seen) < REFUSED_RETRY)
    }

    /// Signed in: the slate is clean.
    pub fn clear(&mut self) {
        self.times.clear();
    }

    /// Whether to try again now, `since` the refusal, `woken` by the server starting again, with the password in the
    /// files `changed` from the one refused.
    pub fn may_try(&self, now: Instant, since: Instant, woken: bool, changed: bool) -> Option<TryAgain> {
        if changed {
            return Some(TryAgain::NewPassword);
        }
        let recent = self.times.iter().filter(|t| now.duration_since(**t) < REFUSED_RETRY).count();
        if woken && recent < REFUSED_PER_WINDOW {
            return Some(TryAgain::ServerStarted);
        }
        if now.duration_since(since) >= REFUSED_RETRY {
            return Some(TryAgain::LockoutOver);
        }
        None
    }
}

/// A command that gave up waiting for its reply, remembered so a reply that comes late is still logged.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Late {
    pub(crate) id: u64,
    /// As logs keep it ([`masked`]).
    pub(crate) line: String,
    /// Its word and words, for the guard to read its reply by ([`known::check_reply`]); none kept for one that sets
    /// a password.
    pub(crate) command: String,
    pub(crate) args: Vec<String>,
    pub(crate) asked: Instant,
}

/// The commands on one connection that gave up waiting (P4): the last [`LATE_KEPT`], oldest dropped first; let go of
/// when the connection ends, as a reply only ever comes back on the connection that asked.
#[derive(Debug, Default)]
pub(crate) struct LateList {
    kept: VecDeque<Late>,
}

impl LateList {
    /// One more gave up waiting.
    pub(crate) fn gave_up(&mut self, late: Late) {
        self.kept.push_back(late);
        while self.kept.len() > LATE_KEPT {
            self.kept.pop_front();
        }
    }

    /// The reply with this id came: the command it answers, if it's one of these.
    pub(crate) fn answered(&mut self, id: u64) -> Option<Late> {
        let at = self.kept.iter().position(|late| late.id == id)?;
        self.kept.remove(at)
    }

    pub(crate) fn clear(&mut self) {
        self.kept.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.kept.len()
    }
}

/// How the client behaves.
#[derive(Clone, Debug)]
pub struct Options {
    /// Sign in on the spot kept for this machine.
    pub use_host_key: bool,
    /// How long to wait for a command's reply.
    pub command_timeout: Duration,
    /// How long opening the connection may take.
    pub connect_timeout: Duration,
    /// The sign-ins under way at once, shared by every client of the fleet ([`pacing::SIGN_INS`], 8).
    pub sign_ins: &'static Semaphore,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            use_host_key: true,
            command_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(5),
            sign_ins: &pacing::SIGN_INS,
        }
    }
}

#[derive(Default)]
struct State {
    out: Option<mpsc::UnboundedSender<String>>,
    pending: HashMap<u64, oneshot::Sender<Value>>,
    late: LateList,
    version: Option<String>,
    protocol: Option<i64>,
    host_slot: bool,
    stopped_reason: Option<String>,
    /// Why the console can't be reached now, by kind, and the error's words (P6).
    offline: Option<(Why, String)>,
    password_tried: Option<String>,
    refusals: Refusals,
    /// The unexpected things already said on this connection.
    said: HashSet<Unexpected>,
}

struct Inner {
    files: Arc<dyn ServerFiles>,
    notices: mpsc::UnboundedSender<Notice>,
    options: Options,
    state: Mutex<State>,
    woken: AtomicBool,
    wake: Notify,
    stopping: AtomicBool,
    stop: Notify,
    ids: AtomicU64,
}

/// One server's console connection. Cheap to clone; every clone is the same connection.
#[derive(Clone)]
pub struct Rcon {
    inner: Arc<Inner>,
}

impl Rcon {
    /// A client for the server whose files these are. What happens is sent to `notices`. Nothing connects until
    /// [`Rcon::run`].
    pub fn new(files: Arc<dyn ServerFiles>, notices: mpsc::UnboundedSender<Notice>, options: Options) -> Rcon {
        Rcon {
            inner: Arc::new(Inner {
                files,
                notices,
                options,
                state: Mutex::new(State::default()),
                woken: AtomicBool::new(false),
                wake: Notify::new(),
                stopping: AtomicBool::new(false),
                stop: Notify::new(),
                ids: AtomicU64::new(1),
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn notify(&self, notice: Notice) {
        let _ = self.inner.notices.send(notice);
    }

    /// What it met that this Huragok doesn't know, each said once a connection.
    fn unexpected(&self, found: Vec<Unexpected>) {
        for what in found {
            let new = {
                let mut state = self.state();
                state.said.len() < SAID_KEPT && state.said.insert(what.clone())
            };
            if new {
                self.notify(Notice::Unexpected(what));
            }
        }
    }

    fn name(&self) -> String {
        self.inner.files.name()
    }

    /// Signed in right now.
    pub fn connected(&self) -> bool {
        self.state().out.is_some()
    }

    /// Why the console can't be used right now (its password refused, this machine locked out), if it can't.
    pub fn stopped_reason(&self) -> Option<String> {
        self.state().stopped_reason.clone()
    }

    /// Why the console couldn't be reached at the last try, by kind, and the error's own words (P6): `None` once
    /// signed in, and before the first try fails.
    pub fn offline(&self) -> Option<(Why, String)> {
        self.state().offline.clone()
    }

    /// The server's version and RCON protocol, as it said when signing in.
    pub fn server_version(&self) -> (Option<String>, Option<i64>) {
        let state = self.state();
        (state.version.clone(), state.protocol)
    }

    /// Try to connect now instead of waiting out the backoff (the server just started).
    pub fn wake(&self) {
        self.inner.woken.store(true, Ordering::SeqCst);
        self.inner.wake.notify_one();
    }

    /// Disconnect and stay disconnected.
    pub fn stop(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        self.inner.stop.notify_one();
        self.inner.wake.notify_one();
    }

    fn stopping(&self) -> bool {
        self.inner.stopping.load(Ordering::SeqCst)
    }

    /// The server's log said a tool gave a wrong password and the server locked its address out for `minutes`.
    pub fn lockout_line(&self, minutes: u32) {
        let mut state = self.state();
        state.refusals.lockout_line(Instant::now());
        if state.stopped_reason.is_some() {
            state.stopped_reason = Some(format!("this machine is locked out of the console for {minutes} minutes"));
        }
    }

    /// Waits up to `limit`, or until woken or stopped. True when woken.
    async fn pause(&self, limit: Duration) -> bool {
        if !self.stopping() && !self.inner.woken.load(Ordering::SeqCst) {
            tokio::select! {
                _ = self.inner.wake.notified() => {}
                _ = sleep(limit) => {}
            }
        }
        self.inner.woken.swap(false, Ordering::SeqCst)
    }

    /// Stays connected until [`Rcon::stop`], reconnecting at [`pacing`]'s pace (2 s doubling to 60 s, with jitter; a
    /// link that held 60 s starts it again); a refused password waits (see the top).
    pub async fn run(&self) {
        let mut pacing = Pacing::default();
        while !self.stopping() {
            let started = Instant::now();
            let mut offline = None;
            match self.session().await {
                Err(Error::Auth(error)) => {
                    let refused = self.state().password_tried.clone();
                    self.refused(&error);
                    self.wait_after_refusal(refused).await;
                    pacing.reset();
                    continue;
                }
                Err(Error::Full(error)) => {
                    self.notify(Notice::Full { error });
                    pacing.longest(); // trying again soon won't free a spot
                }
                Err(Error::Connection(why, detail)) => {
                    self.state().offline = Some((why, detail.clone()));
                    offline = Some((why, detail));
                }
                Err(_) | Ok(()) => {}
            }
            if started.elapsed() > pacing::HELD {
                pacing.reset();
            }
            if self.stopping() {
                break;
            }
            let wait = pacing.next(pacing::roll());
            if let Some((why, detail)) = offline {
                self.notify(Notice::Offline { why, detail, retry_in: wait });
            }
            self.pause(wait).await;
        }
    }

    fn refused(&self, error: &str) {
        let name = self.name();
        let mut state = self.state();
        let locked = state.refusals.refused(Instant::now(), error);
        state.stopped_reason = Some(if locked {
            format!(
                "this machine is locked out of the console: {error}. Five wrong passwords from tools on this machine \
                 lock its address out, right password or not. Huragok tries again in 10 minutes, or as soon as \
                 {name} restarts; until then it can't moderate this server or warn its players"
            )
        } else {
            format!(
                "password refused: {error}. Huragok won't keep trying it: five wrong passwords lock out every tool on \
                 this machine. It tries again as soon as the password in {name}'s files changes, once after the \
                 server restarts, and every 10 minutes"
            )
        });
        drop(state);
        self.notify(Notice::AuthFailed { error: error.to_string(), lockout: locked });
    }

    /// Until trying again can't add up to a lockout: a new password, the server starting again, 10 minutes.
    async fn wait_after_refusal(&self, refused: Option<String>) {
        self.inner.woken.store(false, Ordering::SeqCst); // a wake from before the refusal doesn't count
        let since = Instant::now();
        while !self.stopping() {
            let woken = self.pause(REFUSED_POLL).await;
            if self.stopping() {
                return;
            }
            let changed = self.inner.files.endpoint().is_some_and(|e| Some(e.password) != refused);
            if self.state().refusals.may_try(Instant::now(), since, woken, changed).is_some() {
                return;
            }
        }
    }

    async fn session(&self) -> Result<(), Error> {
        let files = &self.inner.files;
        let endpoint = files
            .endpoint()
            .ok_or_else(|| Error::connection(Why::NoPassword, "no [rcon] password in its dedicated.toml"))?;
        let key = if self.inner.options.use_host_key { files.host_key() } else { None };
        // At most 8 servers signing in at once across the fleet (P5): the permit is held until the console answers
        let permit = tokio::select! {
            permit = self.inner.options.sign_ins.acquire() => permit.ok(),
            _ = self.inner.stop.notified() => return Ok(()),
        };
        let mut ws = open(&endpoint, self.inner.options.connect_timeout).await?;

        let mut auth = json!({"type": "auth", "password": endpoint.password});
        if let Some(key) = &key {
            auth["host_key"] = Value::String(key.clone());
        }
        self.state().password_tried = Some(endpoint.password.clone());
        ws.send(Message::text(auth.to_string())).await.map_err(broke)?;
        let reply = timeout(SIGN_IN_WAIT, next_text(&mut ws))
            .await
            .map_err(|_| Error::connection(Why::Silent, "no answer to signing in within 10 s"))??;
        drop(permit);
        let reply = read_sign_in(&reply)?;
        let met = known::check_sign_in(&reply);
        if let Err(refused) = refusal(&reply) {
            self.unexpected(met);
            return Err(refused);
        }
        {
            let mut state = self.state();
            state.stopped_reason = None;
            state.offline = None;
            state.refusals.clear();
            // Signed in, perhaps to a new program, whose guard starts afresh (D31): what it meets is said again, once
            // on this connection. Said once for the client's whole life, an update's program was never learnt again
            // (audit 2026-12-07, E6)
            state.said.clear();
        }
        if self.inner.options.use_host_key && files.host_key() != key {
            // The server (re)started and wrote its key while we signed in: we're on a normal spot. Sign in again.
            let _ = ws.close(None).await;
            return Ok(());
        }

        let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
        let version = reply.get("version").and_then(Value::as_str).map(str::to_string);
        let protocol = reply.get("protocol").and_then(Value::as_i64);
        {
            let mut state = self.state();
            state.out = Some(out);
            state.version = version.clone();
            state.protocol = protocol;
            state.host_slot = key.is_some();
        }
        self.notify(Notice::Connected { version, protocol, host_slot: key.is_some() });
        // What its sign-in met, once its version is said: before it, a new program's version made the guard forget it
        self.unexpected(met);

        // Signed in before a just-started server wrote its key: move to the kept spot as soon as it appears, so
        // Huragok doesn't hold one of the moderators' spots.
        let mut move_until = (self.inner.options.use_host_key && key.is_none()).then(|| Instant::now() + HOST_KEY_WAIT);
        let mut look = tokio::time::interval_at(Instant::now() + HOST_KEY_POLL, HOST_KEY_POLL);
        let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        let mut heard = Instant::now();
        let ended = loop {
            tokio::select! {
                message = ws.next() => match message {
                    None => break Ok(()),
                    Some(Err(error)) => break Err(broke(error)),
                    Some(Ok(message)) => {
                        heard = Instant::now();
                        match message {
                            Message::Text(text) => self.dispatch(text.as_str()),
                            Message::Binary(bytes) => self.dispatch(&String::from_utf8_lossy(&bytes)),
                            Message::Close(_) => break Ok(()),
                            _ => {}
                        }
                    }
                },
                Some(text) = outgoing.recv() => {
                    if let Err(error) = ws.send(Message::text(text)).await {
                        break Err(broke(error));
                    }
                }
                _ = look.tick(), if move_until.is_some() => {
                    if files.host_key().is_some() {
                        let _ = ws.close(None).await;
                        break Ok(());
                    }
                    if move_until.is_some_and(|until| Instant::now() >= until) {
                        move_until = None;
                    }
                }
                _ = ping.tick() => {
                    if heard.elapsed() > SILENT_FOR {
                        break Err(Error::connection(Why::StoppedAnswering, "nothing heard for 40 s, not even a ping's answer"));
                    }
                    let _ = ws.send(Message::Ping(Default::default())).await;
                }
                _ = self.inner.stop.notified() => {
                    let _ = ws.close(None).await;
                    break Ok(());
                }
            }
        };
        {
            let mut state = self.state();
            state.out = None;
            state.pending.clear(); // every waiting command hears the connection dropped
            state.late.clear(); // a reply only ever comes back on the connection that asked
        }
        self.notify(Notice::Disconnected);
        ended
    }

    fn dispatch(&self, raw: &str) {
        match parse(raw) {
            Incoming::Reply(id, reply) => {
                let mut state = self.state();
                if let Some(waiting) = state.pending.remove(&id) {
                    drop(state);
                    let _ = waiting.send(reply);
                } else if let Some(late) = state.late.answered(id) {
                    drop(state);
                    self.late_reply(late, reply);
                }
                // A reply that answers nothing asked here (`"id": null`, as 0.10.12 answers a command sent with no id):
                // nothing waits for it
            }
            Incoming::Notice(notice) => {
                let found = match &notice {
                    Notice::Event { name, data, .. } => known::check_event(name, data),
                    Notice::Unknown { message } => known::check_message(message).into_iter().collect(),
                    Notice::Unreadable { .. } => vec![Unexpected::unreadable("a console message", "not a JSON object")],
                    Notice::Lagged { .. } | Notice::ServerError { .. } => known::check_note(raw),
                    _ => Vec::new(),
                };
                self.notify(notice);
                self.unexpected(found);
            }
        }
    }

    /// A reply to a command that had given up waiting: read by the guard as any reply, and logged (P4).
    fn late_reply(&self, late: Late, reply: Value) {
        let args: Vec<&str> = late.args.iter().map(String::as_str).collect();
        self.unexpected(known::check_reply(&late.command, &args, &reply));
        let reply = Reply::from_raw(reply);
        self.notify(Notice::LateReply { command: late.line, ok: reply.ok, text: reply.text, after: late.asked.elapsed() });
    }

    /// Runs one command. With `args`, `command` is the name alone and `args` its words; `by` is who it's for (the
    /// server records "Alice (RCON)"). A change to the ban list the server couldn't save is sent again a moment
    /// later, twice at most: what's answered last counts. Never sent again after the connection drops.
    pub async fn command(&self, command: &str, args: &[&str], by: Option<&str>) -> Result<Reply, Error> {
        let wait = self.inner.options.command_timeout;
        let mut reply = self.command_once(command, args, by, wait).await?;
        for pause in SAVE_RETRIES {
            if reply.ok || !save_failed(&reply.text) {
                return Ok(reply);
            }
            sleep(pause).await;
            reply = self.command_once(command, args, by, wait).await?;
        }
        Ok(reply)
    }

    /// Runs one command that answers only once its work is done, waiting up to `wait` for its reply instead of the
    /// usual time: `state save` answers once the game is on disk (D41, P2: 30 s). Sent once, as every command.
    pub async fn command_within(&self, command: &str, args: &[&str], by: Option<&str>, wait: Duration) -> Result<Reply, Error> {
        self.command_once(command, args, by, wait).await
    }

    async fn command_once(&self, command: &str, args: &[&str], by: Option<&str>, wait: Duration) -> Result<Reply, Error> {
        let id = self.inner.ids.fetch_add(1, Ordering::SeqCst);
        let encoded = request(id, command, args, by)?;
        let (answer, waiting) = oneshot::channel();
        let asked = Instant::now();
        {
            let mut state = self.state();
            let Some(out) = state.out.clone() else {
                let why = state.offline.as_ref().map(|(why, _)| format!(": {why}")).unwrap_or_default();
                return Err(Error::Unavailable(format!("{} isn't connected{why}", self.name())));
            };
            state.pending.insert(id, answer);
            if out.send(encoded).is_err() {
                state.pending.remove(&id);
                return Err(Error::Unavailable(format!("{} disconnected", self.name())));
            }
        }
        match timeout(wait, waiting).await {
            Ok(Ok(reply)) => {
                self.unexpected(known::check_reply(command, args, &reply));
                Ok(Reply::from_raw(reply))
            }
            Ok(Err(_)) => Err(Error::Dropped(format!(
                "the connection to {} dropped before '{}' was answered: it may have run, and isn't sent again",
                self.name(),
                masked(&line_of(command, args))
            ))),
            Err(_) => {
                let line = masked(&line_of(command, args));
                let secret = line != line_of(command, args);
                let mut state = self.state();
                if state.pending.remove(&id).is_some() {
                    // Still on the connection that sent it: a reply that comes now is logged (P4)
                    let (command, args) = if secret { (String::new(), Vec::new()) } else { (command.to_string(), args.iter().map(|a| a.to_string()).collect()) };
                    state.late.gave_up(Late { id, line: line.clone(), command, args, asked });
                }
                drop(state);
                let waited = wait.as_secs_f64();
                Err(Error::Timeout(format!(
                    "no reply to '{line}' from {} within {waited} s: it may have run, and isn't sent again",
                    self.name()
                )))
            }
        }
    }
}

/// A command and its words as one line.
fn line_of(command: &str, args: &[&str]) -> String {
    std::iter::once(command).chain(args.iter().copied()).collect::<Vec<_>>().join(" ")
}

/// How long the console has to answer a sign-in.
const SIGN_IN_WAIT: Duration = Duration::from_secs(10);

/// The sign-in's answer, read: something that isn't a JSON object didn't come from a console.
fn read_sign_in(text: &str) -> Result<Value, Error> {
    match serde_json::from_str::<Value>(text) {
        Ok(reply @ Value::Object(_)) => Ok(reply),
        _ => {
            let start: String = text.chars().take(80).collect();
            Err(Error::connection(Why::WrongService, format!("the sign-in was answered with {start:?}, not a console's answer")))
        }
    }
}

/// A refused sign-in, as its answer says: every spot taken (`full`, which never counts toward a lockout), or the
/// password refused (a wrong one, or this address locked out).
fn refusal(reply: &Value) -> Result<(), Error> {
    if reply.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(());
    }
    let error = reply.get("error").and_then(Value::as_str).or_else(|| reply.get("text").and_then(Value::as_str));
    Err(if reply.get("full").and_then(Value::as_bool).unwrap_or(false) {
        Error::Full(error.unwrap_or("full").into())
    } else {
        Error::Auth(error.unwrap_or("refused").into())
    })
}

fn request(id: u64, command: &str, args: &[&str], by: Option<&str>) -> Result<String, Error> {
    let mut request = json!({"type": "command", "id": id, "command": command});
    if !args.is_empty() {
        request["args"] = json!(args);
    }
    if let Some(by) = by.filter(|by| !by.is_empty()) {
        request["by"] = json!(by);
    }
    let encoded = request.to_string();
    if encoded.len() > MAX_MESSAGE {
        return Err(Error::TooLong);
    }
    Ok(encoded)
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The WebSocket library's error, by kind (P6), with its own words.
fn broke(error: tokio_tungstenite::tungstenite::Error) -> Error {
    Error::Connection(why::of_websocket(&error), error.to_string())
}

async fn open(endpoint: &Endpoint, limit: Duration) -> Result<Socket, Error> {
    let mut request = url_for(&endpoint.host, endpoint.port).into_client_request().map_err(broke)?;
    request.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(SUBPROTOCOL));
    let (ws, _) = timeout(limit, tokio_tungstenite::connect_async(request))
        .await
        .map_err(|_| Error::connection(Why::Silent, format!("port {} didn't answer within {} s", endpoint.port, limit.as_secs_f64())))?
        .map_err(broke)?;
    Ok(ws)
}

async fn next_text(ws: &mut Socket) -> Result<String, Error> {
    loop {
        match ws.next().await {
            None | Some(Ok(Message::Close(_))) => return Err(Error::connection(Why::LinkDropped, "the console closed the connection")),
            Some(Err(error)) => return Err(broke(error)),
            Some(Ok(Message::Text(text))) => return Ok(text.as_str().to_string()),
            Some(Ok(Message::Binary(bytes))) => return Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Some(Ok(_)) => {}
        }
    }
}

/// Signs in, runs one command, signs out. Uses a normal spot: a running Huragok holds the one kept for this machine.
pub async fn one_shot(endpoint: &Endpoint, command: &str, args: &[&str], by: Option<&str>, limit: Duration) -> Result<Reply, Error> {
    let mut ws = open(endpoint, limit).await?;
    ws.send(Message::text(json!({"type": "auth", "password": endpoint.password}).to_string())).await.map_err(broke)?;
    let answer = timeout(limit, next_text(&mut ws)).await.map_err(|_| Error::connection(Why::Silent, "no answer to signing in"))??;
    refusal(&read_sign_in(&answer)?)?;
    ws.send(Message::text(request(1, command, args, by)?)).await.map_err(broke)?;
    loop {
        let text = timeout(limit, next_text(&mut ws))
            .await
            .map_err(|_| Error::Timeout(format!("no reply to '{}': it may have run", masked(&line_of(command, args)))))?
            .map_err(|error| match error {
                // Sent, then cut: it may have run
                Error::Connection(..) => Error::Dropped(format!("the connection dropped before '{command}' was answered: {error}")),
                other => other,
            })?;
        match parse(&text) {
            Incoming::Reply(1, reply) => {
                let _ = ws.close(None).await;
                return Ok(Reply::from_raw(reply));
            }
            Incoming::Notice(Notice::ServerError { text }) => return Err(Error::connection(Why::Other, text)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
