//! A fake Project Reclaimer console, for tests here and in the crates that run consoles (P7: behaviour from ONI RCON's
//! spec, `design/oni-rcon/02`, "Demo / fake servers as a test pattern"; its words and shapes are Project Reclaimer
//! 0.10.12's own, as `design/surface-guards.md` records them). Built with the `fake` feature, never shipped.
//!
//! - **The real protocol** on `127.0.0.1` (a free port outside the live servers' 49170-49199): a WebSocket, a sign-in,
//!   then commands answered and events announced to every tool signed in.
//! - **Its sign-in as 0.10.12's:** a wrong password is refused "Sign in first: …" and the connection closed; after 5
//!   wrong ones the address is locked out ("Too many wrong passwords from this address: try again later.", right
//!   password or not) for [`Setup::lockout_for`]; 4 tools at once, a fifth refused with `full: true` (which never
//!   counts toward a lockout), and one spot kept for the server's own machine (its host key), never full.
//! - **Its commands as 0.10.12 answers them:** `status`, `players`, `health` and `help` (a reply over 32 KiB), `say`,
//!   `tell`, `kick` (its time an argument of its own: one argument `45m why` is all reason), `ban`, `unban`, `mute`,
//!   `unmute`, `pardon`, `state save` (answered once on disk, then a `saved` event), `quit`; anything else "Unknown
//!   command"; a command with no `id` is answered with `"id": null`, and a message that isn't a command with
//!   `{"type": "error", "text": "Not a command: …"}`.
//! - **A world that ticks** ([`Fake::tick`], or by itself with [`Setup::tick_every`]): players join with no name yet
//!   (0.10's join), chat, kill each other by engine number, leave; games start and end. Seeded, so a test sees the same
//!   world every run.
//! - **Real drops:** [`Fake::drop_all`] cuts every connection; [`Fake::crash`] cuts them and closes the port (a
//!   connection is refused) until [`Fake::come_back`]. And a console that answers late ([`Fake::answer_late`]), not at
//!   all ([`Fake::go_silent`]), drops a link on a command it ran ([`Fake::drop_on_command`]), or can't save a ban
//!   ([`Fake::fail_saves`]).

#![allow(clippy::result_large_err)] // the WebSocket handshake callback's own error type

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::http::HeaderValue;

use crate::{Endpoint, SUBPROTOCOL};

/// A wrong password's refusal, in 0.10.12's words.
pub const WRONG_PASSWORD: &str = "Sign in first: {\"type\": \"auth\", \"password\": \"…\"} with the right password.";
/// A locked-out address's refusal, in 0.10.12's words (no minutes).
pub const LOCKED_OUT: &str = "Too many wrong passwords from this address: try again later.";

/// A full console's refusal, in 0.10.12's words.
pub fn full_words(spots: usize) -> String {
    format!(
        "The remote console is full: {spots} tools are connected. Close one of them, or run dedicated rcon on the \
         server's own machine, which has a spot kept for it."
    )
}

/// How the fake console is set up.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The server's name, as its sign-in says it.
    pub name: String,
    /// Its version, as its sign-in says it.
    pub version: String,
    /// Its console password.
    pub password: String,
    /// The key for the spot kept for the server's own machine.
    pub host_key: Option<String>,
    /// Tools at once on the normal spots.
    pub spots: usize,
    /// Players it takes.
    pub max_players: u32,
    /// Players on as it starts (and as it comes back from a crash).
    pub players: u32,
    /// Wrong passwords within [`Setup::lockout_for`] that lock the address out.
    pub lockout_after: usize,
    /// How long a lockout lasts, and how far back wrong passwords count (10 minutes on 0.10.12).
    pub lockout_for: Duration,
    /// How long it takes to answer a sign-in.
    pub sign_in_delay: Duration,
    /// Its world ticks by itself this often; `None`: only when the test says ([`Fake::tick`]).
    pub tick_every: Option<Duration>,
    /// The seed of its world.
    pub seed: u64,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            name: "Fake".into(),
            version: "0.10.12".into(),
            password: "fake-password".into(),
            host_key: None,
            spots: 4,
            max_players: 16,
            players: 0,
            lockout_after: 5,
            lockout_for: Duration::from_secs(600),
            sign_in_delay: Duration::ZERO,
            tick_every: None,
            seed: 7,
        }
    }
}

enum Out {
    Text(String),
    Cut,
}

struct Session {
    id: u64,
    kept: bool,
    out: mpsc::UnboundedSender<Out>,
}

#[derive(Clone, Debug)]
struct Player {
    number: u32,
    id: String,
    name: String,
    engine: String,
    team: Option<&'static str>,
    kills: i64,
    deaths: i64,
    muted: bool,
}

/// What a command did besides its reply.
enum After {
    Nothing,
    Quit,
}

/// A command's answer: whether it worked, its words, its data, the events it announces, and what follows.
type Answered = (bool, String, Value, Vec<(String, Value)>, After);

/// Its world: who's on, its game, the lists.
struct World {
    rng: u64,
    name: String,
    version: String,
    max_players: u32,
    players: Vec<Player>,
    next_number: u32,
    next_engine: u64,
    phase: &'static str,
    since: i64,
    bans: Vec<Value>,
    started: i64,
}

const MAPS: [(&str, &str); 3] = [("Guardian", "Slayer"), ("Valhalla", "Team Slayer"), ("The Pit", "Capture the Flag")];
const LINES: [&str; 6] = ["gg", "nice one", "who's on the hill?", "rematch after this", "lag spike, sorry", "watch the left side"];

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl World {
    fn new(setup: &Setup) -> World {
        let mut world = World {
            rng: setup.seed,
            name: setup.name.clone(),
            version: setup.version.clone(),
            max_players: setup.max_players,
            players: Vec::new(),
            next_number: 1,
            next_engine: 17_836_570_500_409_088_000,
            phase: "no_game",
            since: unix_now(),
            bans: Vec::new(),
            started: unix_now(),
        };
        for _ in 0..setup.players.min(setup.max_players) {
            world.join();
        }
        world
    }

    /// A random number (splitmix64): the same world for the same seed.
    fn next(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn game(&self) -> (&'static str, &'static str) {
        MAPS[(self.since.unsigned_abs() as usize) % MAPS.len()]
    }

    /// Someone joins: 0.10's join names nobody yet (`players` does).
    fn join(&mut self) -> (String, Value) {
        let number = self.next_number;
        self.next_number += 1;
        let id = format!("{:016x}{:016x}{:016x}{:016x}", self.next(), self.next(), self.next(), self.next());
        self.next_engine += 1;
        let team = if self.players.len().is_multiple_of(2) { "red" } else { "blue" };
        self.players.push(Player {
            number,
            id: id.clone(),
            name: format!("Recruit {number}"),
            engine: self.next_engine.to_string(),
            team: Some(team),
            kills: 0,
            deaths: 0,
            muted: false,
        });
        ("join".into(), json!({"admin": false, "id": id, "ip": "127.0.0.1", "number": number}))
    }

    fn leave_at(&mut self, at: usize) -> (String, Value) {
        let gone = self.players.remove(at);
        ("leave".into(), json!({"id": gone.id, "name": gone.name, "number": gone.number}))
    }

    fn phase_to(&mut self, phase: &'static str, server_phase: &'static str) -> Vec<(String, Value)> {
        self.phase = phase;
        self.since = unix_now().max(self.since + 1);
        let (map, mode) = self.game();
        vec![
            ("server_phase".into(), json!({"phase": server_phase, "since": self.since})),
            ("phase".into(), json!({"map": map, "mode": mode, "phase": phase})),
        ]
    }

    /// One step of its world: what happened, as events.
    fn tick(&mut self) -> Vec<(String, Value)> {
        let roll = self.next() % 100;
        let on = self.players.len();
        let room = (on as u32) < self.max_players;
        match self.phase {
            "no_game" if on >= 2 => self.phase_to("playing", "in_game"),
            "no_game" | "finished" if room && roll < 50 => vec![self.join()],
            "finished" => self.phase_to("no_game", "lobby"),
            "no_game" => Vec::new(),
            _ if roll < 55 && on >= 2 => {
                let killer = (self.next() % on as u64) as usize;
                let victim = (killer + 1 + (self.next() % (on as u64 - 1)) as usize) % on;
                self.players[killer].kills += 1;
                self.players[victim].deaths += 1;
                let report = self.next() % 256;
                vec![("kill".into(), json!({"killer": self.players[killer].engine, "victim": self.players[victim].engine, "report": report}))]
            }
            _ if roll < 80 && on >= 1 => {
                let at = (self.next() % on as u64) as usize;
                let who = self.players[at].clone();
                let line = LINES[(self.next() % LINES.len() as u64) as usize];
                vec![("chat".into(), json!({"channel": "all", "id": who.id, "name": who.name, "text": line}))]
            }
            _ if roll < 88 && room => vec![self.join()],
            _ if roll < 95 && on > 2 => {
                let at = (self.next() % on as u64) as usize;
                vec![self.leave_at(at)]
            }
            _ if roll >= 95 => self.phase_to("finished", "post_game"),
            _ if room => vec![self.join()],
            _ => Vec::new(),
        }
    }

    fn find(&self, who: &str) -> Option<usize> {
        let who = who.trim();
        if let Some(number) = who.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
            return self.players.iter().position(|p| p.number == number);
        }
        self.players.iter().position(|p| p.id.eq_ignore_ascii_case(who) || p.name.eq_ignore_ascii_case(who))
    }

    fn player_data(&self, p: &Player) -> Value {
        json!({
            "admin": false, "alive": true, "assists": 0, "betrayals": 0, "clan_tag": null, "deaths": p.deaths, "device": "c9",
            "engine_id": p.engine, "guest_players": [], "guests": [], "health": 1.0, "id": p.id, "ip": "127.0.0.1",
            "kills": p.kills, "muted": p.muted, "name": p.name, "number": p.number, "score": p.kills,
            "seconds_since_last_death": null, "service_tag": null, "shields": 1.0, "suicides": 0, "team": p.team,
        })
    }

    fn players_data(&self) -> Value {
        let players: Vec<Value> = self.players.iter().map(|p| self.player_data(p)).collect();
        json!({"bots": 0, "count": players.len(), "max_players": self.max_players, "players": players,
               "scores": "live", "team_scores": {}})
    }

    fn status_data(&self, port: u16) -> Value {
        let (map, mode) = self.game();
        let (server_phase, state) = match self.phase {
            "playing" => ("in_game", "playing"),
            "finished" => ("post_game", "post-game"),
            _ => ("lobby", "lobby"),
        };
        json!({
            "address": format!("[::]:{port}"), "anti_cheat": "detect", "anti_cheat_active": true, "anti_cheat_hits": "detect",
            "anti_cheat_hits_rejoin": "none", "block_vpn": false, "bots": 0, "hidden": true, "map": map, "max_ping": 0,
            "max_players": self.max_players, "memory": null, "mode": mode, "name": self.name, "next": null, "next_games": [],
            "password_required": false, "phase": self.phase, "phase_since": self.since, "players": self.players.len(),
            "players_listed": self.players.len(), "playlist_vote": null, "queue_mode": "play", "server_phase": server_phase,
            "state": state, "team_scores": {}, "teams": {"auto": "off"}, "text_chat": true, "voice": true, "vote": null,
            "votes": true, "weights": {},
        })
    }

    fn health_data(&self) -> Value {
        json!({
            "download_bytes_per_second": 1200, "effective": true, "falling_behind": false, "frame_ms_max": 21.0,
            "frame_ms_p50": 16.6, "frame_ms_p99": 17.4, "frame_rate": 60.0, "game_tick_rate": 60, "max_players": self.max_players,
            "memory_mb": 1830, "phase": self.phase, "players": self.players.len(), "ticks_per_second": 60.0,
            "upload_bytes_per_second": 5400, "uptime_seconds": unix_now() - self.started, "version": self.version,
        })
    }

    /// A command: (ok, its words, its data), and the events it announces.
    fn command(&mut self, word: &str, args: &[String], by: &str, port: u16, fail_saves: &mut usize) -> Answered {
        let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
        let rest = |n: usize| args.iter().skip(n).cloned().collect::<Vec<_>>().join(" ");
        let none = |who: &str| -> Answered { (false, format!("No player is named '{who}'; players lists them."), Value::Null, Vec::new(), After::Nothing) };
        match word {
            "status" => (true, format!("{} on {}", self.game().1, self.game().0), self.status_data(port), Vec::new(), After::Nothing),
            "players" | "list" => (true, format!("{} players", self.players.len()), self.players_data(), Vec::new(), After::Nothing),
            "health" => (true, "60 frames a second".into(), self.health_data(), Vec::new(), After::Nothing),
            "help" => {
                // As long as 0.10.12's (32,890 bytes): a reply over 32 KiB
                let lines: Vec<String> = (0..560).map(|n| format!("command {n:03}: what it does, its arguments and an example of it")).collect();
                (true, lines.join("\n"), Value::Null, Vec::new(), After::Nothing)
            }
            "say" => {
                let text = rest(0);
                (true, "Said.".into(), Value::Null, vec![("chat".into(), json!({"channel": "server", "text": text}))], After::Nothing)
            }
            "tell" => match self.find(arg(0)) {
                Some(at) => (true, format!("Told {}.", self.players[at].name), Value::Null, Vec::new(), After::Nothing),
                None => none(arg(0)),
            },
            "kick" => {
                let Some(at) = self.find(arg(0)) else { return none(arg(0)) };
                // Its time is an argument of its own: one argument "45m why" is all reason, and the next step's time
                let (seconds, reason) = match seconds_of(arg(1)) {
                    Some(seconds) if args.len() >= 2 => (seconds, rest(2)),
                    _ => (600, rest(1)),
                };
                let who = self.players[at].clone();
                let kick = json!({"by": by, "id": who.id, "name": who.name, "reason": reason, "seconds": seconds});
                let leave = self.leave_at(at);
                (true, format!("Kicked {}.", who.name), Value::Null, vec![("kick".into(), kick), leave], After::Nothing)
            }
            "ban" => {
                if *fail_saves > 0 {
                    *fail_saves -= 1;
                    let text = format!("Ban by {by} failed: Could not save the ban: Cannot replace bans.json: Access is denied.");
                    return (false, text, Value::Null, Vec::new(), After::Nothing);
                }
                let found = self.find(arg(0));
                let id = found.map_or_else(|| arg(0).to_lowercase(), |at| self.players[at].id.clone());
                let (seconds, reason) = match seconds_of(arg(1)) {
                    Some(seconds) => (Some(seconds), rest(2)),
                    None => (None, rest(1)),
                };
                let expires = seconds.map_or(Value::Null, |s| json!(unix_now() + s));
                self.bans.push(json!({"banned_by": by, "banned_by_id": "", "expires": expires, "id": id, "meta": null, "name": "", "reason": reason}));
                let mut events = vec![("ban".to_string(), json!({"by": by, "expires": expires, "id": id, "reason": reason}))];
                if let Some(at) = found {
                    events.push(self.leave_at(at));
                }
                (true, format!("Banned {id}."), Value::Null, events, After::Nothing)
            }
            "unban" => {
                let target = arg(0).to_lowercase();
                self.bans.retain(|b| b["id"] != target.as_str());
                (true, format!("Unbanned {target}."), Value::Null, vec![("unban".into(), json!({"by": by, "target": target}))], After::Nothing)
            }
            "bans" => (true, format!("{} bans", self.bans.len()), json!({"players": self.bans, "ips": [], "devices": []}), Vec::new(), After::Nothing),
            "mute" => {
                let Some(at) = self.find(arg(0)) else { return none(arg(0)) };
                let kind = if matches!(arg(1), "voice" | "text" | "all") { arg(1) } else { "all" };
                let after_kind = if kind == arg(1) { 2 } else { 1 };
                let seconds = seconds_of(arg(after_kind));
                let reason = rest(after_kind + usize::from(seconds.is_some()));
                let shadow = reason.ends_with("shadow");
                let reason = reason.trim_end_matches("shadow").trim().to_string();
                self.players[at].muted = true;
                let who = self.players[at].clone();
                let expires = seconds.map_or(Value::Null, |s| json!(unix_now() + s));
                let event = json!({"by": by, "expires": expires, "id": who.id, "kind": kind, "name": who.name, "reason": reason, "shadow": shadow});
                (true, format!("Muted {} ({kind}).", who.name), Value::Null, vec![("mute".into(), event)], After::Nothing)
            }
            "unmute" => {
                let Some(at) = self.find(arg(0)) else { return none(arg(0)) };
                self.players[at].muted = false;
                let who = self.players[at].clone();
                (true, format!("Unmuted {}.", who.name), Value::Null, vec![("unmute".into(), json!({"by": by, "id": who.id, "name": who.name}))], After::Nothing)
            }
            "pardon" => {
                let target = arg(0).to_string();
                let event = json!({"by": by, "name": "", "target": target});
                (true, format!("Pardoned {target}."), Value::Null, vec![("pardon".into(), event)], After::Nothing)
            }
            "state" if arg(0) == "save" => {
                let result = "Saved the server's state in data/fake/state.json.".to_string();
                let saved = json!({"by": by, "kind": "state", "result": result});
                (true, result, Value::Null, vec![("saved".into(), saved)], After::Nothing)
            }
            "state" => (true, "restore_state is on".into(), json!({"restore_state": true, "saved": null}), Vec::new(), After::Nothing),
            "quit" => (true, "Stopping.".into(), Value::Null, Vec::new(), After::Quit),
            _ => (false, format!("Unknown command '{word}'; help lists them."), Value::Null, Vec::new(), After::Nothing),
        }
    }
}

/// A time as the console takes one: `0`, `600`, `30s`, `45m`, `2h`, `1d`, `2w`.
fn seconds_of(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let size = match &text[digits.len()..] {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return None,
    };
    digits.parse::<i64>().ok().map(|n| n * size)
}

struct State {
    world: World,
    sessions: Vec<Session>,
    next_session: u64,
    wrong: VecDeque<Instant>,
    locked_until: Option<Instant>,
    host_key: Option<String>,
    sign_ins: Vec<Value>,
    commands: Vec<Value>,
    pushed: Vec<Value>,
    signing_in: usize,
    most_signing_in: usize,
    late_by: Option<Duration>,
    silent: bool,
    drop_on_command: bool,
    fail_saves: usize,
}

struct Shared {
    setup: Setup,
    port: u16,
    state: Mutex<State>,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn accepting(&self) -> MutexGuard<'_, Option<JoinHandle<()>>> {
        self.accepting.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Every tool signed in is told.
fn announce(state: &mut State, events: Vec<(String, Value)>) {
    for (name, data) in events {
        let mut message = json!({"type": "event", "event": name, "time": unix_now()});
        if let (Some(message), Value::Object(data)) = (message.as_object_mut(), data) {
            message.extend(data);
        }
        state.pushed.push(message.clone());
        if state.pushed.len() > 2000 {
            state.pushed.remove(0);
        }
        send_all(state, &message.to_string());
    }
}

fn send_all(state: &State, text: &str) {
    for session in &state.sessions {
        let _ = session.out.send(Out::Text(text.to_string()));
    }
}

fn cut_all(state: &mut State) {
    for session in state.sessions.drain(..) {
        let _ = session.out.send(Out::Cut);
    }
}

/// A fake console, listening.
pub struct Fake {
    shared: Arc<Shared>,
    ticker: Option<JoinHandle<()>>,
}

/// A listener on a free port that isn't one of the live servers' (49170-49199).
async fn free_listener() -> TcpListener {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port on 127.0.0.1");
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        if port != 0 && !(49170..=49199).contains(&port) {
            return listener;
        }
    }
}

fn accept_on(shared: &Arc<Shared>, listener: TcpListener) -> JoinHandle<()> {
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            tokio::spawn(serve(Arc::clone(&shared), stream));
        }
    })
}

/// What a sign-in comes to.
enum Verdict {
    Refused(Value),
    In { kept: bool },
}

fn judge(shared: &Shared, first: &str) -> Verdict {
    let setup = &shared.setup;
    let mut state = shared.state();
    let message: Value = serde_json::from_str(first).unwrap_or(Value::String(first.to_string()));
    state.sign_ins.push(message.clone());
    let now = Instant::now();
    if state.locked_until.is_some_and(|until| now >= until) {
        state.locked_until = None;
        state.wrong.clear();
    }
    let refused = |error: &str| Verdict::Refused(json!({"type": "auth", "ok": false, "error": error}));
    if message.get("type").and_then(Value::as_str) != Some("auth") {
        return refused(WRONG_PASSWORD);
    }
    if state.locked_until.is_some() {
        return refused(LOCKED_OUT);
    }
    if message.get("password").and_then(Value::as_str) != Some(setup.password.as_str()) {
        state.wrong.push_back(now);
        while state.wrong.front().is_some_and(|at| now.duration_since(*at) >= setup.lockout_for) {
            state.wrong.pop_front();
        }
        if state.wrong.len() >= setup.lockout_after {
            state.locked_until = Some(now + setup.lockout_for);
        }
        return refused(WRONG_PASSWORD);
    }
    let kept = state.host_key.is_some() && message.get("host_key").and_then(Value::as_str) == state.host_key.as_deref();
    let taken = state.sessions.iter().filter(|s| !s.kept).count();
    if !kept && taken >= setup.spots {
        // Never counted toward a lockout
        return Verdict::Refused(json!({"type": "auth", "ok": false, "full": true, "error": full_words(setup.spots)}));
    }
    Verdict::In { kept }
}

/// One tool's connection: its sign-in, then its commands answered and the events sent as they come.
async fn serve(shared: Arc<Shared>, stream: TcpStream) {
    let echo = |request: &Request, mut response: Response| {
        if request.headers().contains_key("Sec-WebSocket-Protocol") {
            response.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(SUBPROTOCOL));
        }
        Ok(response)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, echo).await else { return };
    let first = match timeout(Duration::from_secs(10), ws.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => text.as_str().to_string(),
        _ => return,
    };
    {
        let mut state = shared.state();
        state.signing_in += 1;
        state.most_signing_in = state.most_signing_in.max(state.signing_in);
    }
    sleep(shared.setup.sign_in_delay).await;
    let verdict = judge(&shared, &first);
    shared.state().signing_in -= 1;
    let kept = match verdict {
        Verdict::Refused(answer) => {
            let _ = ws.send(Message::text(answer.to_string())).await;
            return; // and closed, with no close status
        }
        Verdict::In { kept } => kept,
    };
    let answer = json!({"type": "auth", "ok": true, "protocol": 1, "server": shared.setup.name, "version": shared.setup.version});
    if ws.send(Message::text(answer.to_string())).await.is_err() {
        return;
    }
    let (out, mut outgoing) = mpsc::unbounded_channel();
    let id = {
        let mut state = shared.state();
        state.next_session += 1;
        let id = state.next_session;
        state.sessions.push(Session { id, kept, out: out.clone() });
        id
    };
    loop {
        tokio::select! {
            message = ws.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    if !command(&shared, &out, text.as_str()) {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            sent = outgoing.recv() => match sent {
                Some(Out::Text(text)) => {
                    if ws.send(Message::text(text)).await.is_err() {
                        break;
                    }
                }
                Some(Out::Cut) | None => break, // dropped as it is: no close frame
            },
        }
    }
    shared.state().sessions.retain(|s| s.id != id);
}

/// A message from a tool. False when its connection is to be cut.
fn command(shared: &Arc<Shared>, out: &mpsc::UnboundedSender<Out>, text: &str) -> bool {
    let message: Option<Map<String, Value>> = serde_json::from_str::<Value>(text).ok().and_then(|v| v.as_object().cloned());
    let Some(message) = message.filter(|m| m.get("type").and_then(Value::as_str) == Some("command")) else {
        let start: String = text.chars().take(60).collect();
        let _ = out.send(Out::Text(json!({"type": "error", "text": format!("Not a command: {start}")}).to_string()));
        return true;
    };
    let mut state = shared.state();
    state.commands.push(Value::Object(message.clone()));
    if state.silent {
        return true;
    }
    if state.drop_on_command {
        return false; // it ran; the answer never came
    }
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let mut words = message.get("command").and_then(Value::as_str).unwrap_or("").split_whitespace().map(str::to_string);
    let word = words.next().unwrap_or_default().to_lowercase();
    let mut args: Vec<String> = words.collect();
    args.extend(message.get("args").and_then(Value::as_array).into_iter().flatten().map(|a| a.as_str().map_or_else(|| a.to_string(), str::to_string)));
    let by = message.get("by").and_then(Value::as_str).map_or_else(|| "RCON".to_string(), |by| format!("{by} (RCON)"));
    let mut fail_saves = state.fail_saves;
    let (ok, said, data, events, after) = state.world.command(&word, &args, &by, shared.port, &mut fail_saves);
    state.fail_saves = fail_saves;
    let mut reply = json!({"type": "reply", "id": id, "ok": ok, "text": said});
    if !data.is_null() {
        reply["data"] = data;
    }
    let reply = reply.to_string();
    match state.late_by {
        Some(by) => {
            let out = out.clone();
            tokio::spawn(async move {
                sleep(by).await;
                let _ = out.send(Out::Text(reply));
            });
        }
        None => {
            let _ = out.send(Out::Text(reply));
        }
    }
    announce(&mut state, events);
    drop(state);
    if matches!(after, After::Quit) {
        let shared = Arc::clone(shared);
        tokio::spawn(async move {
            sleep(Duration::from_millis(50)).await; // its answer first
            crash(&shared);
        });
    }
    true
}

fn crash(shared: &Shared) {
    if let Some(accepting) = shared.accepting().take() {
        accepting.abort(); // the listener goes with it: the port refuses
    }
    let mut state = shared.state();
    cut_all(&mut state);
    let world = World::new(&shared.setup);
    state.world = World { rng: state.world.rng, ..world };
}

impl Fake {
    /// A fake console listening on a free port.
    pub async fn start(setup: Setup) -> Fake {
        let listener = free_listener().await;
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let state = State {
            world: World::new(&setup),
            sessions: Vec::new(),
            next_session: 0,
            wrong: VecDeque::new(),
            locked_until: None,
            host_key: setup.host_key.clone(),
            sign_ins: Vec::new(),
            commands: Vec::new(),
            pushed: Vec::new(),
            signing_in: 0,
            most_signing_in: 0,
            late_by: None,
            silent: false,
            drop_on_command: false,
            fail_saves: 0,
        };
        let every = setup.tick_every;
        let shared = Arc::new(Shared { setup, port, state: Mutex::new(state), accepting: Mutex::new(None) });
        *shared.accepting() = Some(accept_on(&shared, listener));
        let ticker = every.map(|every| {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                loop {
                    sleep(every).await;
                    let mut state = shared.state();
                    let events = state.world.tick();
                    announce(&mut state, events);
                }
            })
        });
        Fake { shared, ticker }
    }

    /// Its port.
    pub fn port(&self) -> u16 {
        self.shared.port
    }

    /// Where its console is, with its password.
    pub fn endpoint(&self) -> Endpoint {
        Endpoint { host: "127.0.0.1".into(), port: self.shared.port, password: self.shared.setup.password.clone() }
    }

    /// One step of its world, its events announced.
    pub fn tick(&self) {
        let mut state = self.shared.state();
        let events = state.world.tick();
        announce(&mut state, events);
    }

    /// An event announced to every tool signed in: `{"type": "event", "event": name, "time": …, …data}`.
    pub fn push(&self, event: &str, data: Value) {
        announce(&mut self.shared.state(), vec![(event.to_string(), data)]);
    }

    /// Any text sent to every tool signed in, as it is.
    pub fn send_raw(&self, text: &str) {
        send_all(&self.shared.state(), text);
    }

    /// Every tool is told it fell behind and missed `missed` events (0.10.12's own message, not an event).
    pub fn lagged(&self, missed: u64) {
        send_all(&self.shared.state(), &json!({"type": "lagged", "missed": missed}).to_string());
    }

    /// Who's on, as `players` answers it.
    pub fn players(&self) -> Value {
        self.shared.state().world.players_data()
    }

    /// Every event it announced (the last 2,000).
    pub fn pushed(&self) -> Vec<Value> {
        self.shared.state().pushed.clone()
    }

    /// Tools signed in now.
    pub fn connected(&self) -> usize {
        self.shared.state().sessions.len()
    }

    /// Every connection cut, at once; the port still open.
    pub fn drop_all(&self) {
        cut_all(&mut self.shared.state());
    }

    /// It crashes: every connection cut and its port closed (a connection is refused) until [`Fake::come_back`].
    /// Nobody is on when it comes back but the players it starts with.
    pub fn crash(&self) {
        crash(&self.shared);
    }

    /// Listening on its port again after a crash.
    pub async fn come_back(&self) {
        let address = format!("127.0.0.1:{}", self.shared.port);
        let mut tries = 0;
        let listener = loop {
            match TcpListener::bind(&address).await {
                Ok(listener) => break listener,
                Err(error) => {
                    tries += 1;
                    assert!(tries < 200, "the fake console couldn't listen on {address} again: {error}");
                    sleep(Duration::from_millis(20)).await;
                }
            }
        };
        *self.shared.accepting() = Some(accept_on(&self.shared, listener));
    }

    /// Replies sent this much later than asked (`None`: at once).
    pub fn answer_late(&self, by: Option<Duration>) {
        self.shared.state().late_by = by;
    }

    /// Commands taken and never answered (the link stays up).
    pub fn go_silent(&self, silent: bool) {
        self.shared.state().silent = silent;
    }

    /// A command is taken (it runs), then its connection cut before the answer.
    pub fn drop_on_command(&self, on: bool) {
        self.shared.state().drop_on_command = on;
    }

    /// The next `times` bans can't be saved (a file held open, on Windows).
    pub fn fail_saves(&self, times: usize) {
        self.shared.state().fail_saves = times;
    }

    /// The server's own machine's key, as a restart rewrites it.
    pub fn set_host_key(&self, key: Option<&str>) {
        self.shared.state().host_key = key.map(str::to_string);
    }

    /// Every sign-in message it was sent.
    pub fn sign_ins(&self) -> Vec<Value> {
        self.shared.state().sign_ins.clone()
    }

    /// Every command message it was sent.
    pub fn commands(&self) -> Vec<Value> {
        self.shared.state().commands.clone()
    }

    /// The most sign-ins it was answering at once.
    pub fn most_signing_in(&self) -> usize {
        self.shared.state().most_signing_in
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        if let Some(ticker) = self.ticker.take() {
            ticker.abort();
        }
        crash(&self.shared);
    }
}
