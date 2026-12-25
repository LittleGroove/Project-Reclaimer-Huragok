//! The Discord bot as the fleet runs it: its settings and token read from the database, signing in through the real
//! web client and gateway (against the fake Discord on this machine), what it posts, what the local connection shows
//! of it, a claim code made there and typed in Discord, and the token in no line anywhere.

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use db::rusqlite::{Connection, params};
use discord::fake::{self, Fake, serve};
use service::fleet::Fleet;
use service::ipc::{Reply, Request, Secret};
use service::say::Out;
use service::settings::{HURAGOK, Settings};
use service::store::Store;
use service::unit::Msg;

pub struct Running {
    /// The fake Discord's runtime (the fleet's own I/O runs on it too).
    rt: tokio::runtime::Runtime,
    pub fake: serve::Shared,
    served: serve::Served,
    tx: Sender<Msg>,
    fleet: Option<JoinHandle<()>>,
    pub root: PathBuf,
}

/// The service's fleet, with no servers, its bot set up for the fake Discord (no faculty yet).
fn running(test: &str) -> Running {
    running_with(test, |_, _| {})
}

/// The service's fleet, its bot set up for the fake Discord (no faculty yet), after `prepare` has had the servers
/// folder and the database.
pub fn running_with(test: &str, prepare: impl FnOnce(&std::path::Path, &Store)) -> Running {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let fake: serve::Shared = Arc::new(Mutex::new(Fake::new()));
    let served = rt.block_on(serve::serve(fake.clone()));
    let root = std::env::temp_dir().join("huragok-service-rules").join(format!("{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("servers")).unwrap();
    let data = service::DataFolder::new(&root.join("data"));
    std::fs::create_dir_all(data.root()).unwrap();
    let store = Store::open(&data, false).unwrap();
    let rows = [
        ("mode", "\"bot\"".to_owned()),
        ("guild", format!("\"{}\"", fake::GUILD)),
        ("channels.staff", format!("\"{}\"", fake::STAFF)),
        ("channels.logs", format!("\"{}\"", fake::LOGS)),
        ("channels.alerts", format!("\"{}\"", fake::ALERTS)),
        ("feed.alerts.enabled", "true".to_owned()),
    ];
    for (key, value) in rows {
        store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0)", params![key, value]).unwrap();
    }
    store.conn().execute("INSERT INTO secrets (name, value, set_at) VALUES ('discord_token', ?1, 0)", params![fake::TOKEN.as_bytes()]).unwrap();
    prepare(&root.join("servers"), &store);
    drop(store);
    let mut running = Running { rt, fake, served, tx: channel().0, fleet: None, root };
    running.start();
    running
}

/// The firewall, as the fleets here are told it: on, and nothing lets any program in.
fn firewall_shut(_: &std::path::Path) -> warnings::Firewall {
    warnings::Firewall::Windows { profiles_on: 3, rules: 0 }
}

impl Running {
    /// The fleet started on its data folder, as Huragok starts.
    pub fn start(&mut self) {
        let data = service::DataFolder::new(&self.root.join("data"));
        let store = Store::open(&data, false).unwrap();
        let settings = Settings::from_rows(&store.settings(HURAGOK));
        let backend = process::Backend::new().unwrap();
        let (tx, rx) = channel();
        let handle = self.rt.handle().clone();
        let back = tx.clone();
        let servers = self.root.join("servers");
        let endpoints = discord::runner::Endpoints { api: Some(self.served.api.clone()), gateway: Some(self.served.gateway.clone()) };
        let fleet = std::thread::spawn(move || {
            let mut fleet = Fleet::new(data, servers, settings, store, Arc::new(backend), handle, (back, rx), Out { echo: false });
            fleet.discord_at(endpoints);
            fleet.firewall_with(firewall_shut);
            fleet.boot();
            fleet.run();
        });
        self.tx = tx;
        self.fleet = Some(fleet);
    }

    /// One request over the fleet's channel, as the local connection hands it on.
    pub fn ask(&self, request: Request) -> Reply {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.tx.send(Msg::Ask { request, reply }).unwrap();
        answer.blocking_recv().unwrap()
    }

    /// Waits until `done` says so.
    pub fn wait(&self, what: &str, done: impl Fn(&Running) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            assert!(Instant::now() < deadline, "{what} never happened");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn close(&mut self) {
        let _ = self.tx.send(Msg::Close { reply: None });
        if let Some(fleet) = self.fleet.take() {
            fleet.join().unwrap();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it() {
    let mut run = running("discord-signs-in");
    run.wait("the bot online", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    let view = run.ask(Request::Discord).discord.unwrap();
    assert!(view.has_token);
    assert_eq!(view.guild_id, fake::GUILD);
    assert!(!view.guild.is_empty() && !view.bot.is_empty(), "its Discord and its own name, from the gateway: {view:?}");
    let staff = view.channels.iter().find(|c| c.key == "staff").unwrap();
    assert_eq!(staff.id, fake::STAFF);
    assert!(staff.set && !staff.name.is_empty() && staff.blocked.is_none(), "{staff:?}");
    assert_eq!(run.fake.lock().unwrap().identifies, 1);
    // Huragok's start, posted where its kind goes
    run.wait("Huragok's start posted", |r| {
        let fake = r.fake.lock().unwrap();
        fake.in_channel(fake::LOGS).iter().any(|posted| Fake::text_of(posted).contains(&format!("Huragok {} is running", env!("CARGO_PKG_VERSION"))))
    });
    let token_seen = {
        let fake = run.fake.lock().unwrap();
        fake.messages.iter().any(|m| m.body.to_string().contains(fake::TOKEN))
    };
    assert!(!token_seen, "the token is never posted");
    run.close();
    // No line of Huragok's holds the token
    let db = Connection::open(run.root.join("data").join("huragok.db")).unwrap_or_else(|_| Connection::open_in_memory().unwrap());
    let lines: i64 = db.query_row("SELECT count(*) FROM events WHERE text LIKE ?1", params![format!("%{}%", fake::TOKEN)], |row| row.get(0)).unwrap_or(0);
    assert_eq!(lines, 0);
}

#[test]
fn a_claim_code_made_over_the_local_connection_makes_whoever_types_it_faculty() {
    let run = running("discord-claim");
    run.wait("the bot online", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    let made = run.ask(Request::DiscordClaim);
    assert!(made.ok, "{}", made.message);
    let code = made.message.split("code:").nth(1).and_then(|rest| rest.split_whitespace().next()).unwrap().to_owned();
    assert_eq!(code.len(), 9, "two fours, easy to read out: {}", made.message);
    let typed = {
        let mut fake = run.fake.lock().unwrap();
        let typed = fake.slash(fake::PLAYER, "huragok", Some("claim"), &[("code", &code)]);
        fake.outgoing.push_back(("INTERACTION_CREATE".into(), typed.clone()));
        typed
    };
    run.wait("the claim answered", |r| r.fake.lock().unwrap().answer_to(&typed).is_some());
    let answer = run.fake.lock().unwrap().answer_text(&typed);
    assert!(answer.contains("Claimed"), "{answer}");
    // Once: the same code again is refused
    let again = {
        let mut fake = run.fake.lock().unwrap();
        let again = fake.slash(fake::MOD, "huragok", Some("claim"), &[("code", &code)]);
        fake.outgoing.push_back(("INTERACTION_CREATE".into(), again.clone()));
        again
    };
    run.wait("the second claim answered", |r| r.fake.lock().unwrap().answer_to(&again).is_some());
    let answer = run.fake.lock().unwrap().answer_text(&again);
    assert!(!answer.contains("Claimed"), "{answer}");
}

#[test]
fn the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said() {
    let mut run = running("discord-token");
    run.wait("the bot online", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    // Forgotten: it waits for one
    let forgot = run.ask(Request::DiscordToken { token: Secret(String::new()) });
    assert!(forgot.ok, "{}", forgot.message);
    let view = run.ask(Request::Discord).discord.unwrap();
    assert!(!view.has_token && !view.online, "{view:?}");
    assert!(view.phase.contains("no token"), "{}", view.phase);
    // Something that isn't a token is refused, and never said back
    let pasted = "not a token at all, a password perhaps";
    let refused = run.ask(Request::DiscordToken { token: Secret(pasted.into()) });
    assert!(!refused.ok && !refused.message.contains(pasted), "{}", refused.message);
    assert!(!format!("{:?}", Request::DiscordToken { token: Secret(pasted.into()) }).contains(pasted), "a request's Debug hides it");
    // The real one, pasted with Discord's "Bot " in front: kept, and it signs in again
    let kept = run.ask(Request::DiscordToken { token: Secret(format!("Bot {}", fake::TOKEN)) });
    assert!(kept.ok && !kept.message.contains(fake::TOKEN), "{}", kept.message);
    run.wait("the bot online again", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    // Switched off and on
    let off = run.ask(Request::DiscordSwitch { on: false });
    assert_eq!(off.message, "the bot is off");
    let view = run.ask(Request::Discord).discord.unwrap();
    assert_eq!((view.mode.as_str(), view.online), ("off", false));
    run.ask(Request::DiscordSwitch { on: true });
    run.wait("the bot online once it's on", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    run.close();
    let db = Connection::open(run.root.join("data").join("huragok.db")).unwrap();
    let lines: i64 = db
        .query_row("SELECT count(*) FROM events WHERE text LIKE ?1 OR text LIKE ?2", params![format!("%{}%", fake::TOKEN), format!("%{pasted}%")], |row| row.get(0))
        .unwrap();
    assert_eq!(lines, 0, "no line holds the token, nor what was pasted");
}

#[test]
fn keepteam_from_discord_writes_the_keep_list_a_players_card_switches() {
    // Decided 22 December 2026: Vergil's !keepteam (here Discord's /keepteam, faculty
    // only by default) is carried out by the service as a player card's switch is (Fleet::balance_keep)
    let player = "b".repeat(64);
    let run = running_with("discord-keepteam", |_, store| {
        for (key, value) in [("commands.enabled", "true".to_owned()), ("ranks.faculty", format!("[\"{}\"]", fake::OWNER))] {
            store.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0)", params![key, value]).unwrap();
        }
    });
    run.wait("the bot online", |r| r.ask(Request::Discord).discord.is_some_and(|view| view.online));
    let keep = |run: &Running| -> String {
        let db = Connection::open(run.root.join("data").join("huragok.db")).unwrap();
        db.query_row("SELECT value FROM settings WHERE scope = '' AND key = 'balance.keep'", [], |r| r.get(0)).unwrap_or_default()
    };
    let typed = |run: &Running, user: &str| {
        let mut fake = run.fake.lock().unwrap();
        let typed = fake.slash(user, "keepteam", None, &[("player", &player)]);
        fake.outgoing.push_back(("INTERACTION_CREATE".into(), typed.clone()));
        typed
    };
    let refused = typed(&run, fake::MOD);
    run.wait("the moderator answered", |r| r.fake.lock().unwrap().answer_to(&refused).is_some());
    assert!(run.fake.lock().unwrap().answer_text(&refused).contains("for faculty and up"));
    let asked = typed(&run, fake::OWNER);
    run.wait("faculty answered", |r| r.fake.lock().unwrap().answer_to(&asked).is_some());
    let answer = run.fake.lock().unwrap().answer_text(&asked);
    assert!(answer.contains("is never moved by team balance now"), "{answer}");
    run.wait("the keep list written", |r| keep(r).contains(&player));
    assert!(run.ask(Request::Settings).settings.iter().any(|s| s.key == "balance.keep" && s.value.contains(&player)), "the Huragok page's list has them");
    // Again: taken off
    let again = typed(&run, fake::OWNER);
    run.wait("faculty answered again", |r| r.fake.lock().unwrap().answer_to(&again).is_some());
    assert!(run.fake.lock().unwrap().answer_text(&again).contains("may be moved by team balance again"));
    run.wait("the keep list emptied", |r| !keep(r).contains(&player));
}
