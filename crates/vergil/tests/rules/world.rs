//! A world for Vergil's acting piece: the database in memory, servers whose consoles answer as Project Reclaimer's do
//! (and announce what they carry out, so Huragok's own commands come back as echoes, as on a real server), and their
//! `dedicated.toml`s' voice keys. Every job Vergil sends is carried out at once, in order, unless its server is frozen:
//! then it's held (the job times out) and carried out, late, as the server thaws.

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use db::Db;
use db::rusqlite::params;
use serde_json::{Map, Value, json};
use vergil::engine::RolesPut;
use vergil::rank::RoleBlock;
use vergil::{Answer, Ask, Book, Clock, Cx, Effect, Job, Line, LocalReply, ServerFiles, Settings, Vergil, VoiceFile};

pub const ALPHA: i64 = 1;
pub const BRAVO: i64 = 2;
pub const CHARLIE: i64 = 3;

/// A player ID from a hex digit: "aaaa…" (64 of them).
pub fn id(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

/// One server's console, as the fake answers it.
#[derive(Default)]
pub struct Console {
    pub players: Vec<(u32, String, String, String, bool)>, // number, id, name, team, muted
    pub bans: Vec<Value>,
    /// Address bans (`ips`).
    pub ips: Vec<Value>,
    /// Its `bans` as 0.10.12 gives it: no group, no `banned_at` (the real-server check, 1 December 2026).
    pub bare_list: bool,
    pub admins: Vec<(String, String, i64)>, // id, added_by, added_at
    pub immune: Vec<(String, String)>,      // id, added_by
    pub no_immune: bool,
    /// Its roles by name, with their rank, as 0.10.12's `role list` gives them; `None`: a program before 0.10.10, whose
    /// console answers "Unknown command" to `role`.
    pub roles: Option<Vec<(String, u8)>>,
    /// Who holds a role, and where from: (id, role, `dedicated.toml` or `added by Alice (RCON)`).
    pub holders: Vec<(String, String, String)>,
    /// The role blocks its `dedicated.toml` holds, applied at its next `reload`.
    pub file_roles: Vec<String>,
    /// Its `reload` is refused (a check failed).
    pub reload_refused: bool,
    pub frozen: bool,
    pub held: Vec<Job>,
    /// Every command it carried out, as `word arg arg…`, with who it was for.
    pub ran: Vec<(String, Option<String>)>,
    pub refuse: Vec<String>,
    pub connected: bool,
    /// Its VPN allowances, as 0.10.12's `vpn` lists them (`target`, `note`, `allowed_by`, `allowed_at`).
    pub vpn_allowed: Vec<Value>,
    /// Players down (dead) now: `players` says `alive: false` (true for the rest, as 0.10.12 does in a game).
    pub down: Vec<String>,
    /// No game under way: `players` says `alive: null` for everyone (0.10.12's lobby).
    pub lobby: bool,
    /// Players the server's own admin list names: `players` says `admin: true`.
    pub admin_flag: Vec<String>,
    // ---- the event rules' tiers B and C, as research R5-R14 saw 0.10.15 answer (29 December 2026)
    /// Each player's service tag and device fingerprint, by player ID, as `players` gives them.
    pub tags: HashMap<String, (String, Option<String>)>,
    /// Its live name (`servername`), once one's set; its file's is "Alpha's own name".
    pub live_name: Option<String>,
    /// Its ping limit (0: none).
    pub max_ping: u32,
    /// Its teams dealt (`teamcount`; none: "Teams: unavailable").
    pub team_count: Option<u32>,
    /// Joins closed.
    pub joins_closed: bool,
    /// Its live weights: (`map`/`gametype`/`game`, name) and the weight.
    pub weights: Vec<((String, String), u32)>,
    /// A Forge game is being played (`mapswitch`, `forge save`).
    pub forge: bool,
    /// Its next game, once `nextmap` set one.
    pub next: Option<String>,
    /// Its next-game queue.
    pub queue: Vec<String>,
    /// The calls waiting at its vote gate, and those answered: (call, `allow`/`deny`, reason).
    pub gate_waiting: Vec<u64>,
    pub gate_answers: Vec<(u64, String, String)>,
    // ---- bots and panels, as `design/event-rules-bots-panels.md` saw 0.10.15 answer (29 December 2026)
    /// A vote or a poll on screen: a poll asked now waits its turn ("The poll opens after the vote or poll on screen.").
    pub poll_on_screen: bool,
    /// The panels showing: (id, title, lines, buttons as sent, `button:` and all after it).
    pub panels: Vec<Panel>,
}

/// A panel as the fake console shows it: its id, title, lines and buttons (each as sent after `button:`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub lines: Vec<String>,
    pub buttons: Vec<String>,
    pub progress: Option<String>,
}

impl Console {
    fn player(&self, target: &str) -> Option<(u32, String, String)> {
        self.players
            .iter()
            .find(|p| p.1 == target.to_lowercase() || format!("#{}", p.0) == target)
            .map(|p| (p.0, p.1.clone(), p.2.clone()))
    }
}

/// The voice keys of every server's `dedicated.toml`: its block's own, `[defaults]`'s, `auto_reload`.
#[derive(Default)]
pub struct Files {
    pub own: RefCell<HashMap<(i64, String), bool>>,
    pub defaults: RefCell<HashMap<String, bool>>,
    pub no_reload: RefCell<bool>,
    pub broken: RefCell<bool>,
    /// The `[roles.<name>]` blocks of each server's file: (name, Huragok's own, its rank).
    pub roles: RefCell<HashMap<i64, Vec<RoleInFile>>>,
    /// How many times a role block was written.
    pub role_writes: RefCell<u32>,
    /// Each server's vote gate, as its file has it (none listed: off).
    pub gates: RefCell<HashMap<i64, bool>>,
}

/// A `[roles.<name>]` block of a server's file: (name, Huragok's own, its rank).
pub type RoleInFile = (String, bool, u8);

/// The standard roles, as Project Reclaimer 0.10.12 ranks them.
pub fn standard_roles() -> Vec<(String, u8)> {
    vec![("host".into(), 40), ("admin".into(), 30), ("mod".into(), 20), ("vip".into(), 10)]
}

impl ServerFiles for Files {
    fn voice(&self, server: i64) -> Result<VoiceFile, String> {
        if *self.broken.borrow() {
            return Err("dedicated.toml couldn't be read".to_owned());
        }
        let mut keys = HashMap::new();
        for key in ["voice", "voice_global", "voice_team", "voice_proximity"] {
            let inherited = self.defaults.borrow().get(key).copied().unwrap_or(true);
            let own = self.own.borrow().get(&(server, key.to_owned())).copied();
            keys.insert(key.to_owned(), (own.unwrap_or(inherited), own.is_some(), inherited));
        }
        Ok(VoiceFile { keys, auto_reload: !*self.no_reload.borrow() })
    }

    fn set_voice(&self, server: i64, key: &str, value: Option<bool>) -> Result<(), String> {
        if *self.broken.borrow() {
            return Err("dedicated.toml couldn't be written".to_owned());
        }
        let mut own = self.own.borrow_mut();
        match value {
            Some(value) => own.insert((server, key.to_owned()), value),
            None => own.remove(&(server, key.to_owned())),
        };
        Ok(())
    }

    fn put_roles(&self, server: i64, blocks: &[RoleBlock]) -> Result<RolesPut, String> {
        if *self.broken.borrow() {
            return Err("dedicated.toml couldn't be written".to_owned());
        }
        let mut roles = self.roles.borrow_mut();
        let file = roles.entry(server).or_default();
        let mut put = RolesPut { path: format!("{}/dedicated.toml", name_of(server)), ..Default::default() };
        for block in blocks {
            match file.iter_mut().find(|(name, _, _)| name == block.name) {
                Some((_, false, _)) => put.hosts.push(block.name.to_owned()),
                Some((_, true, rank)) if *rank == block.rank => put.ours.push(block.name.to_owned()),
                Some((_, true, rank)) => {
                    *rank = block.rank;
                    put.written.push(block.name.to_owned());
                }
                None => {
                    file.push((block.name.to_owned(), true, block.rank));
                    put.written.push(block.name.to_owned());
                }
            }
        }
        *self.role_writes.borrow_mut() += put.written.len() as u32;
        Ok(put)
    }

    fn vote_gate(&self, server: i64) -> Result<bool, String> {
        if *self.broken.borrow() {
            return Err("dedicated.toml couldn't be read".to_owned());
        }
        Ok(self.gates.borrow().get(&server).copied().unwrap_or(false))
    }
}

/// The world.
pub struct World {
    pub db: Db,
    pub vergil: Vergil,
    pub consoles: HashMap<i64, Console>,
    pub files: Files,
    pub start: Instant,
    pub elapsed: Duration,
    pub wall0: i64,
    pub logs: Vec<String>,
    /// Each line said, with its kind (`call`, `finding`, `strike`…).
    pub lines: Vec<(String, String)>,
    pub restarts: Vec<vergil::RestartAsk>,
    /// What each server's `role list` showed, as the service is told it (D22): (server, it has roles).
    pub roles_seen: Vec<(i64, bool)>,
    /// Commands sent, by server, in order: `word arg arg…`.
    pub sent: Vec<(i64, Line)>,
    /// How each `[Server]` line asked with `say_as` went: (ticket, ok, why).
    pub said: Vec<(u64, bool, String)>,
    /// The bot's commands typed in game, handed on.
    pub bot: Vec<vergil::BotAsk>,
    /// Restarts called off (`!cancelrestart`): (server, who asked, who to tell).
    pub called_off: Vec<CalledOff>,
    /// Event rules' posts for Discord: (channel, text).
    pub posts: Vec<(String, String)>,
    /// What the bot says of each post (taken, or why not).
    pub post_answer: Result<(), String>,
    /// The keep list's changes asked of the service (`!keepteam`): (player ID, on it).
    pub kept: Vec<(String, bool)>,
    /// Event rules' Discord direct messages, as the bot fills them in: (member, text).
    pub dms: Vec<(String, String)>,
}

pub const WALL0: i64 = 1_800_000_000;

/// A restart called off: (server, who asked, who to tell: (server, player ID)).
pub type CalledOff = (i64, String, Option<(i64, String)>);

impl World {
    pub fn new() -> World {
        World::with(Settings::default())
    }

    pub fn with(settings: Settings) -> World {
        let db = Db::open_in_memory().unwrap();
        for (id, name) in [(ALPHA, "Alpha"), (BRAVO, "Bravo"), (CHARLIE, "Charlie")] {
            db.conn()
                .execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (?1, ?2, ?2, ?3, 0)", params![id, name.to_lowercase(), name])
                .unwrap();
        }
        let mut world = World {
            db,
            vergil: Vergil::new(settings),
            consoles: HashMap::new(),
            files: Files::default(),
            start: Instant::now(),
            elapsed: Duration::ZERO,
            wall0: WALL0,
            logs: Vec::new(),
            lines: Vec::new(),
            restarts: Vec::new(),
            roles_seen: Vec::new(),
            sent: Vec::new(),
            said: Vec::new(),
            bot: Vec::new(),
            called_off: Vec::new(),
            posts: Vec::new(),
            post_answer: Ok(()),
            kept: Vec::new(),
            dms: Vec::new(),
        };
        world.boot();
        world
    }

    pub fn clock(&self) -> Clock {
        Clock { mono: self.start + self.elapsed, wall: self.wall0 + self.elapsed.as_secs() as i64 }
    }

    pub fn now(&self) -> i64 {
        self.clock().wall
    }

    /// Vergil starts (again): the rules, the banned names, the echoes waited for.
    pub fn boot(&mut self) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.boot(&cx);
        self.settle();
    }

    /// Huragok restarts: a new Vergil reads what it keeps; every console reconnects.
    pub fn restart(&mut self, settings: Settings) {
        self.vergil = Vergil::new(settings);
        self.boot();
        let servers: Vec<i64> = self.consoles.keys().copied().collect();
        for server in servers {
            self.vergil.server_added(server, &name_of(server), None);
            self.connect(server);
        }
    }

    /// Time passes, and Vergil's tick runs once at the end.
    pub fn advance(&mut self, seconds: u64) {
        self.elapsed += Duration::from_secs(seconds);
        self.tick();
    }

    pub fn tick(&mut self) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.tick(&cx);
        self.settle();
    }

    /// A server looked after, its console up.
    pub fn server(&mut self, server: i64) {
        self.consoles.entry(server).or_default();
        self.vergil.server_added(server, &name_of(server), None);
        self.connect(server);
    }

    pub fn connect(&mut self, server: i64) {
        self.consoles.get_mut(&server).unwrap().connected = true;
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.connected(&cx, server);
        self.settle();
    }

    pub fn disconnect(&mut self, server: i64) {
        self.consoles.get_mut(&server).unwrap().connected = false;
        self.vergil.disconnected(server);
    }

    /// The Project Reclaimer version a server runs, as the service tells Vergil each tick (the tier C steps' guard).
    pub fn version(&mut self, server: i64, version: Option<&str>) {
        self.vergil.server_version(server, version);
    }

    /// The Superintendent started (or restarted, on purpose) a server: the event rules hear it.
    pub fn started(&mut self, server: i64, restarted: bool) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.rules_server_news(&cx, server, restarted);
        self.settle();
    }

    /// A player's call held at the server's vote gate (R10: caller and target by player ID), waiting for an answer.
    pub fn gate(&mut self, server: i64, call: u64, caller: &str, kind: &str, target: &str) {
        self.consoles.get_mut(&server).unwrap().gate_waiting.push(call);
        let name = |id: &str| self.consoles[&server].players.iter().find(|p| p.1 == id).map(|p| p.2.clone()).unwrap_or_default();
        let data = json!({"call": call, "caller": {"id": caller, "name": name(caller)}, "kind": kind, "target": {"id": target, "name": name(target)}});
        self.event(server, "vote_gate", data);
    }

    /// The server announces something.
    pub fn event(&mut self, server: i64, name: &str, data: Value) {
        let map: Map<String, Value> = data.as_object().cloned().unwrap_or_default();
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.event(&cx, server, name, &map);
        self.settle();
    }

    /// The server announces something, saying when (its own clock, seconds since 1970).
    pub fn event_at(&mut self, server: i64, name: &str, data: Value, time: f64) {
        let map: Map<String, Value> = data.as_object().cloned().unwrap_or_default();
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.event_at(&cx, server, name, &map, Some(time));
        self.settle();
    }

    /// A player joins (with their name, as 0.9 sends it).
    pub fn join(&mut self, server: i64, number: u32, name: &str, player: &str) {
        self.join_on(server, number, name, player, "red");
    }

    pub fn join_on(&mut self, server: i64, number: u32, name: &str, player: &str, team: &str) {
        let console = self.consoles.get_mut(&server).unwrap();
        console.players.retain(|p| p.0 != number);
        console.players.push((number, player.to_owned(), name.to_owned(), team.to_owned(), false));
        self.event(server, "join", json!({"number": number, "name": name, "id": player, "ip": format!("203.0.113.{number}")}));
    }

    /// A player joins as 0.10 does: no name yet. `named` then gives it, as the `players` reply would.
    pub fn join_nameless(&mut self, server: i64, number: u32, player: &str) {
        let console = self.consoles.get_mut(&server).unwrap();
        console.players.retain(|p| p.0 != number);
        console.players.push((number, player.to_owned(), String::new(), "red".to_owned(), false));
        self.event(server, "join", json!({"number": number, "name": "", "id": player, "ip": "203.0.113.50"}));
    }

    pub fn named(&mut self, server: i64, number: u32, name: &str) {
        let console = self.consoles.get_mut(&server).unwrap();
        if let Some(p) = console.players.iter_mut().find(|p| p.0 == number) {
            p.2 = name.to_owned();
        }
        self.advance(5); // Vergil asks `players` again while someone has no name
    }

    pub fn leave(&mut self, server: i64, number: u32) {
        let console = self.consoles.get_mut(&server).unwrap();
        let gone = console.players.iter().find(|p| p.0 == number).cloned();
        console.players.retain(|p| p.0 != number);
        let (id, name) = gone.map(|p| (p.1, p.2)).unwrap_or_default();
        self.event(server, "leave", json!({"number": number, "id": id, "name": name}));
    }

    pub fn chat(&mut self, server: i64, player: &str, text: &str) {
        if text.starts_with('!') {
            // A command a moment after the last: the commands' 3 s between uses never drops one in a test
            self.elapsed += Duration::from_secs(4);
        }
        let name = self.consoles[&server].players.iter().find(|p| p.1 == player).map(|p| p.2.clone()).unwrap_or_default();
        self.event(server, "chat", json!({"channel": "all", "name": name, "id": player, "text": text}));
    }

    /// The service's own read of the server's `status` (every 30 s), handed to Vergil as the service does.
    pub fn status(&mut self, server: i64, status: Value) {
        let asked = self.clock().mono;
        self.status_asked(server, status, asked);
    }

    /// A `status` read asked at `asked` (Vergil's clock), handed over now: as the service's refresh hands it over once
    /// its last reply has come.
    pub fn status_asked(&mut self, server: i64, status: Value, asked: Instant) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.status_read(&cx, server, &status, asked);
        self.settle();
    }

    /// A `players` read asked at `asked`, handed over now.
    pub fn players_asked(&mut self, server: i64, data: &Value, asked: Instant) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.players_reply(&cx, server, data, asked);
        self.settle();
    }

    /// A request from outside a game.
    pub fn ask(&mut self, ask: Ask) -> LocalReply {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        let reply = self.vergil.request(&cx, ask, "");
        self.settle();
        reply
    }

    /// An in-game command from Discord, as a member.
    pub fn discord(&mut self, member: &vergil::Member, word: &str, rest: &str) -> LocalReply {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        let reply = self.vergil.discord(&cx, member, word, rest);
        self.settle();
        reply
    }

    /// The service's own read of who's on (its `players`, every 30 s), handed to Vergil as the service does.
    pub fn refresh(&mut self, server: i64) {
        let line = Line::new("players", &[], None);
        let now = self.now();
        let (answer, _) = run_line(self.consoles.get_mut(&server).unwrap(), &line, now);
        if let Answer::Reply { data, .. } = answer {
            let asked = self.clock().mono;
            self.players_asked(server, &data, asked);
        }
    }

    /// Every job carried out (or held, by a frozen server), every announcement handed back, until nothing's left.
    pub fn settle(&mut self) {
        for _ in 0..50 {
            let effects = self.vergil.take_effects();
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                match effect {
                    Effect::Send(job) => self.carry_out(job),
                    Effect::Log { kind, text, .. } => {
                        self.lines.push((kind.to_owned(), text.clone()));
                        self.logs.push(text);
                    }
                    Effect::Restart(ask) => self.restarts.push(ask),
                    Effect::CallOffRestart { server, by, caller } => self.called_off.push((server, by, caller)),
                    Effect::Bot(ask) => self.bot.push(ask),
                    // As the service writes it (Fleet::balance_keep), read again by Vergil
                    Effect::KeepTeam { player, keep, .. } => {
                        self.kept.push((player.clone(), keep));
                        let mut settings = self.vergil.settings().clone();
                        settings.balance_keep.retain(|id| *id != player);
                        if keep {
                            settings.balance_keep.push(player);
                        }
                        let clock = self.clock();
                        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
                        self.vergil.set_settings(settings, &cx);
                    }
                    Effect::Roles { server, has } => {
                        self.roles_seen.retain(|(s, _)| *s != server);
                        self.roles_seen.push((server, has));
                    }
                    Effect::Said { ticket, ok, why } => self.said.push((ticket, ok, why)),
                    Effect::Post { run, step, channel, text, .. } => {
                        self.posts.push((channel, text));
                        let clock = self.clock();
                        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
                        self.vergil.rule_posted(&cx, run, step, self.post_answer.clone());
                    }
                    // As the bot fills a rule's words in (its own cleaning aside)
                    Effect::Dm { run, step, member, template, values, .. } => {
                        self.dms.push((member, vergil::event_rules::fill(&template, |name| values.get(name).cloned())));
                        let clock = self.clock();
                        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
                        self.vergil.rule_posted(&cx, run, step, self.post_answer.clone());
                    }
                }
            }
        }
        panic!("Vergil never settled");
    }

    fn carry_out(&mut self, job: Job) {
        let console = self.consoles.entry(job.server).or_default();
        if !console.connected {
            let answers = job.lines.iter().map(|_| Answer::NotSent("not connected".to_owned())).collect();
            self.answer(job.ticket, answers);
            return;
        }
        if console.frozen {
            let answers = job.lines.iter().map(|_| Answer::NoReply("no reply in time".to_owned())).collect();
            console.held.push(job.clone());
            self.answer(job.ticket, answers);
            return;
        }
        let (answers, events) = self.run_job(&job);
        self.answer(job.ticket, answers);
        for (name, data) in events {
            self.event(job.server, &name, data);
        }
    }

    fn answer(&mut self, ticket: u64, answers: Vec<Answer>) {
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.answered(&cx, ticket, answers);
    }

    /// The frozen server thaws: what it held is carried out now, its announcements late (nobody waits for its answers).
    pub fn thaw(&mut self, server: i64) {
        let console = self.consoles.get_mut(&server).unwrap();
        console.frozen = false;
        let held = std::mem::take(&mut console.held);
        for job in held {
            let (_, events) = self.run_job(&job);
            for (name, data) in events {
                self.event(server, &name, data);
            }
        }
    }

    fn run_job(&mut self, job: &Job) -> (Vec<Answer>, Vec<(String, Value)>) {
        let mut answers = Vec::new();
        let mut events = Vec::new();
        let mut stopped = false;
        for line in &job.lines {
            if stopped {
                answers.push(Answer::NotSent("a command before it was refused".to_owned()));
                continue;
            }
            self.sent.push((job.server, line.clone()));
            if line.word == "reload" {
                let file: Vec<String> = self.files.roles.borrow().get(&job.server).into_iter().flatten().map(|(name, _, _)| name.clone()).collect();
                self.consoles.get_mut(&job.server).unwrap().file_roles = file;
            }
            let now = self.now();
            let (answer, mut announced) = run_line(self.consoles.get_mut(&job.server).unwrap(), line, now);
            stopped = job.stop_on_refusal && !matches!(answer, Answer::Reply { ok: true, .. });
            answers.push(answer);
            events.append(&mut announced);
        }
        (answers, events)
    }

    // ---- what happened ---------------------------------------------------------------------------------------------

    /// Commands sent to a server, as `word arg…`.
    pub fn sent_to(&self, server: i64) -> Vec<String> {
        self.sent.iter().filter(|(s, _)| *s == server).map(|(_, l)| std::iter::once(l.word.clone()).chain(l.args.iter().cloned()).collect::<Vec<_>>().join(" ")).collect()
    }

    /// Commands of one kind sent to a server.
    pub fn sent_word(&self, server: i64, word: &str) -> Vec<Line> {
        self.sent.iter().filter(|(s, l)| *s == server && l.word == word).map(|(_, l)| l.clone()).collect()
    }

    /// What a player was told (each line), on a server.
    pub fn told(&self, server: i64, player: &str) -> Vec<String> {
        self.sent.iter().filter(|(s, l)| *s == server && l.word == "tell" && l.args[0] == player).map(|(_, l)| l.args[1].clone()).collect()
    }

    /// Everything a player was told, joined.
    pub fn told_all(&self, server: i64, player: &str) -> String {
        self.told(server, player).join(" ")
    }

    /// What everyone on a server read.
    pub fn said(&self, server: i64) -> Vec<String> {
        self.sent.iter().filter(|(s, l)| *s == server && l.word == "say").map(|(_, l)| l.args[0].clone()).collect()
    }

    pub fn clear(&mut self) {
        self.sent.clear();
        self.logs.clear();
        self.lines.clear();
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// The ledger: (kind, source, reach, dry_run) of each row, in order.
    pub fn ledger(&self) -> Vec<(String, String, String, bool)> {
        let mut statement = self.db.conn().prepare("SELECT kind, source, reach, dry_run FROM actions ORDER BY id").unwrap();
        statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))).unwrap().map(Result::unwrap).collect()
    }

    pub fn banned_on(&self, server: i64, player: &str) -> bool {
        self.consoles[&server].bans.iter().any(|e| e.get("id").and_then(Value::as_str) == Some(player))
    }

    pub fn muted_on(&self, server: i64, player: &str) -> bool {
        self.consoles[&server].players.iter().any(|p| p.1 == player && p.4)
    }

    pub fn on(&self, server: i64, player: &str) -> bool {
        self.consoles[&server].players.iter().any(|p| p.1 == player)
    }

    /// A rank, written straight into the database (as the exporter does).
    pub fn rank(&self, player: &str, name: &str, rank: &str) {
        let book = Book::new(self.db.conn());
        let key = book.player_key(player, name, WALL0).unwrap();
        let rank = vergil::Rank::parse(rank).unwrap();
        book.set_rank(key, rank, "Host", WALL0).unwrap();
    }

    /// A rule written straight into the database, then read again.
    pub fn rule(&mut self, rule: vergil::WordRule) {
        Book::new(self.db.conn()).save_rule(&rule).unwrap();
        let clock = self.clock();
        let cx = Cx { book: Book::new(self.db.conn()), clock, files: &self.files };
        self.vergil.reload(&cx);
    }

    /// A setting row.
    pub fn setting(&self, scope: &str, key: &str, value: &str) {
        self.db
            .conn()
            .execute("INSERT INTO settings (scope, key, value, changed) VALUES (?1, ?2, ?3, 0) ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value", params![scope, key, value])
            .unwrap();
    }

    pub fn has_log(&self, text: &str) -> bool {
        self.logs.iter().any(|l| l.contains(text))
    }
}

pub fn name_of(server: i64) -> String {
    match server {
        ALPHA => "Alpha",
        BRAVO => "Bravo",
        _ => "Charlie",
    }
    .to_owned()
}

fn by(line: &Line) -> String {
    line.by.as_ref().map_or_else(|| "RCON".to_owned(), |by| format!("{by} (RCON)"))
}

fn seconds(word: &str) -> Option<i64> {
    vergil::parse_time(word).ok().map(|s| s as i64)
}

/// One command, as Project Reclaimer carries it out: its answer, and what it announces.
fn run_line(console: &mut Console, line: &Line, now: i64) -> (Answer, Vec<(String, Value)>) {
    console.ran.push((std::iter::once(line.word.clone()).chain(line.args.iter().cloned()).collect::<Vec<_>>().join(" "), line.by.clone()));
    let ok = |text: &str| Answer::Reply { ok: true, text: text.to_owned(), data: Value::Null };
    if console.refuse.contains(&line.word) {
        return (Answer::Reply { ok: false, text: format!("{} refused", line.word), data: Value::Null }, Vec::new());
    }
    let args = &line.args;
    let mut events = Vec::new();
    let answer = match line.word.as_str() {
        "players" => {
            // 0.10.12's engine_id: digits as text (here the player's number); `alive` true in a game, null in the lobby;
            // `team` as it says it ("Red"), or null in a free-for-all
            let players: Vec<Value> = console
                .players
                .iter()
                .map(|p| {
                    let alive = if console.lobby { Value::Null } else { json!(!console.down.contains(&p.1)) };
                    let team = if p.3.is_empty() { Value::Null } else { json!(p.3) };
                    let (tag, device) = console.tags.get(&p.1).cloned().unwrap_or_default();
                    json!({"number": p.0, "id": p.1, "name": p.2, "team": team, "muted": p.4, "engine_id": p.0.to_string(), "alive": alive, "admin": console.admin_flag.contains(&p.1), "service_tag": tag, "device": device})
                })
                .collect();
            Answer::Reply { ok: true, text: format!("{} players", players.len()), data: json!({"players": players, "max_players": 16}) }
        }
        "bans" => {
            let strip = |entries: &Vec<Value>| -> Vec<Value> {
                entries
                    .iter()
                    .map(|e| {
                        let mut e = e.clone();
                        if console.bare_list && let Some(map) = e.as_object_mut() {
                            map.remove("banned_at");
                            map.remove("group");
                        }
                        e
                    })
                    .collect()
            };
            Answer::Reply { ok: true, text: "bans".to_owned(), data: json!({"players": strip(&console.bans), "ips": strip(&console.ips), "devices": []}) }
        }
        "admin" if args.is_empty() => {
            let added: Vec<Value> = console.admins.iter().map(|(id, by, at)| json!({"id": id, "added_by": by, "added_at": at})).collect();
            Answer::Reply { ok: true, text: "admins".to_owned(), data: json!({"configured": [], "added": added}) }
        }
        "admin" => {
            let target = args[1].to_lowercase();
            if args[0] == "add" {
                if !console.admins.iter().any(|a| a.0 == target) {
                    console.admins.push((target.clone(), by(line), now));
                    events.push(("admin_added".to_owned(), json!({"id": target, "by": by(line)})));
                }
            } else if console.admins.iter().any(|a| a.0 == target) {
                console.admins.retain(|a| a.0 != target);
                events.push(("admin_removed".to_owned(), json!({"id": target, "by": by(line)})));
            }
            ok("done")
        }
        "role" | "moderator" if console.roles.is_none() => Answer::Reply { ok: false, text: format!("Unknown command '{}'", line.word), data: Value::Null },
        "role" if args.first().is_none_or(|a| a == "list") => {
            let mut roles = console.roles.clone().unwrap_or_default();
            roles.sort_by_key(|r| std::cmp::Reverse(r.1));
            let listed: Vec<Value> = roles
                .iter()
                .map(|(name, rank)| {
                    let mut holders: Vec<String> = console.holders.iter().filter(|h| h.1 == *name).map(|h| format!("{} ({})", h.0, h.2)).collect();
                    if name == "admin" {
                        holders.extend(console.admins.iter().map(|a| format!("{} (admins)", a.0)));
                    }
                    json!({"name": name, "title": name.to_uppercase(), "rank": rank, "can": [], "ban_minutes": 60, "holders": holders})
                })
                .collect();
            Answer::Reply { ok: true, text: "roles".to_owned(), data: json!({"roles": listed, "groups": {"members": [], "everyone": []}, "devs_as_vip": false}) }
        }
        "role" if args.len() >= 3 && args[0] == "add" => {
            let (target, role) = (args[1].to_lowercase(), args[2].to_lowercase());
            let names: Vec<String> = console.roles.iter().flatten().map(|r| r.0.clone()).collect();
            if !names.contains(&role) {
                return (Answer::Reply { ok: false, text: format!("No role is named '{role}': {}.", names.join(", ")), data: Value::Null }, Vec::new());
            }
            console.holders.retain(|h| !(h.0 == target && h.2.starts_with("added by ")));
            console.holders.push((target.clone(), role.clone(), format!("added by {}", by(line))));
            events.push(("role_added".to_owned(), json!({"id": target, "role": role, "by": by(line)})));
            ok("holds it on every server sharing the ban list now")
        }
        "role" if args.len() >= 2 && args[0] == "remove" => {
            let target = args[1].to_lowercase();
            match console.holders.iter().position(|h| h.0 == target && h.2.starts_with("added by ")) {
                Some(at) => {
                    let (_, role, _) = console.holders.remove(at);
                    events.push(("role_removed".to_owned(), json!({"id": target, "role": role, "by": by(line)})));
                    ok("no longer holds it")
                }
                None => Answer::Reply { ok: false, text: format!("The console gave {target} no role; role lists who it did."), data: Value::Null },
            }
        }
        "reload" if console.reload_refused => Answer::Reply { ok: false, text: "dedicated.toml: a check failed; nothing changed".to_owned(), data: Value::Null },
        "reload" => {
            let file = console.file_roles.clone();
            if let Some(roles) = console.roles.as_mut() {
                for name in file {
                    if !roles.iter().any(|r| r.0 == name) {
                        roles.push((name, 25));
                    }
                }
            }
            ok("Applied now: roles.")
        }
        "immune" if console.no_immune => Answer::Reply { ok: false, text: "Unknown command 'immune'".to_owned(), data: Value::Null },
        "immune" if args.first().is_none_or(|a| a == "list") => {
            let added: Vec<Value> = console.immune.iter().map(|(id, by)| json!({"id": id, "added_by": by, "added_at": 0})).collect();
            Answer::Reply { ok: true, text: "immune".to_owned(), data: json!({"added": added, "configured": []}) }
        }
        "immune" => {
            let target = args[1].to_lowercase();
            if args[0] == "add" && !console.immune.iter().any(|e| e.0 == target) {
                console.immune.push((target, by(line)));
            } else if args[0] == "remove" {
                console.immune.retain(|e| e.0 != target);
            }
            ok("done")
        }
        "ban" => {
            let target = args[0].to_lowercase();
            let player = console.player(&target);
            let timed = args.get(1).and_then(|w| seconds(w));
            let reason = args.get(if timed.is_some() { 2 } else { 1 }).cloned().unwrap_or_default();
            let mut entry = json!({"id": target, "name": player.as_ref().map(|p| p.2.clone()).unwrap_or_default(), "reason": reason, "banned_by": by(line), "banned_at": now});
            if let Some(t) = timed {
                entry["expires"] = json!(now + t);
            }
            console.bans.retain(|e| e.get("id").and_then(Value::as_str) != Some(&target));
            console.bans.push(entry);
            events.push(("ban".to_owned(), json!({"id": target, "name": player.as_ref().map(|p| p.2.clone()).unwrap_or_default(), "by": by(line), "reason": reason, "expires": timed.map_or(0, |t| now + t)})));
            if let Some((number, id, name)) = player {
                console.players.retain(|p| p.0 != number);
                events.push(("leave".to_owned(), json!({"number": number, "id": id, "name": name})));
            }
            ok("banned")
        }
        "unban" => {
            let target = args[0].to_lowercase();
            let had = console.bans.len();
            console.bans.retain(|e| e.get("id").and_then(Value::as_str) != Some(&target));
            if console.bans.len() == had {
                Answer::Reply { ok: false, text: format!("{target} isn't banned"), data: Value::Null }
            } else {
                events.push(("unban".to_owned(), json!({"target": target, "by": by(line)})));
                ok("unbanned")
            }
        }
        "kick" => match console.player(&args[0]) {
            Some((number, id, name)) => {
                console.players.retain(|p| p.0 != number);
                events.push(("kick".to_owned(), json!({"id": id, "name": name, "by": by(line), "reason": args.get(1).cloned().unwrap_or_default(), "seconds": 600})));
                events.push(("leave".to_owned(), json!({"number": number, "id": id, "name": name})));
                ok("kicked")
            }
            None => Answer::Reply { ok: false, text: "nobody by that".to_owned(), data: Value::Null },
        },
        "pardon" => {
            events.push(("pardon".to_owned(), json!({"id": args[0].to_lowercase(), "by": by(line)})));
            ok("let back")
        }
        "mute" | "unmute" => match console.players.iter_mut().find(|p| p.1 == args[0].to_lowercase()) {
            Some(player) => {
                player.4 = line.word == "mute";
                let mut data = json!({"id": player.1, "name": player.2, "by": by(line)});
                if line.word == "mute" {
                    // As 0.10.12 reads it (3 December 2026): a kind right after the player, then a time, then a
                    // reason; `shadow` last is always the flag
                    let mut rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
                    let kind = match rest.first() {
                        Some(&k) if matches!(k, "voice" | "text" | "all") => {
                            rest.remove(0);
                            k
                        }
                        _ => "all",
                    };
                    let time = rest.first().and_then(|w| seconds(w));
                    if time.is_some() {
                        rest.remove(0);
                    }
                    let shadow = rest.last() == Some(&"shadow");
                    if shadow {
                        rest.pop();
                    }
                    data["expires"] = json!(time.map_or(0, |t| now + t));
                    data["kind"] = json!(kind);
                    data["shadow"] = json!(shadow);
                    if let Some(reason) = rest.first() {
                        data["reason"] = json!(reason);
                    }
                }
                events.push((line.word.clone(), data));
                ok("done")
            }
            None => Answer::Reply { ok: false, text: "only players who are on can be muted".to_owned(), data: Value::Null },
        },
        // As 0.10.12 answers them (3 December 2026): `team` names the move, which the game makes (or refuses) after
        "team" if args.len() < 2 || !vergil::command::TEAMS.contains(&args[1].to_lowercase().as_str()) => {
            Answer::Reply { ok: false, text: "Usage: team <player> <red|blue|green|orange|purple|gold|brown|pink>".to_owned(), data: Value::Null }
        }
        "team" => match console.players.iter_mut().find(|p| p.1 == args[0].to_lowercase() || format!("#{}", p.0) == args[0]) {
            Some(player) => {
                player.3 = args[1].to_lowercase();
                let team = args[1].to_lowercase();
                let title: String = team.chars().take(1).flat_map(char::to_uppercase).chain(team.chars().skip(1)).collect();
                ok(&format!("Moving {} to {title} team.", player.2))
            }
            None => Answer::Reply { ok: false, text: format!("No player is named '{}'; players lists them.", args[0]), data: Value::Null },
        },
        "shuffle" if console.players.len() < 2 => {
            Answer::Reply { ok: false, text: "To shuffle the teams, the game needs teams and at least two players.".to_owned(), data: Value::Null }
        }
        // A round's shuffle as 0.10.12 answers it (E7, 3 December 2026): queued, then its deal confirmed
        "shuffle" => {
            events.push(("control".to_owned(), json!({"action": "teams", "ok": true, "text": "Teams shuffled and balanced; host and clients confirmed"})));
            ok("Team shuffle queued.")
        }
        // As 0.10.12 answers them (3 December 2026): `vpnallow` keeps a player on by their ID, the same target again
        // takes the new note; `vpnrevoke` takes exactly what was given; nothing is announced
        "vpn" if args.is_empty() => Answer::Reply {
            ok: true,
            text: "VPN block off: players may join through a VPN.".to_owned(),
            data: json!({"allowed": console.vpn_allowed, "block_vpn": false, "fail_closed": false, "lists": null, "ranges": null}),
        },
        "vpnallow" => {
            let target = match console.player(&args[0]) {
                Some((_, id, _)) => id,
                None if args[0].len() == 64 || args[0].contains('.') || args[0].contains(':') => args[0].to_lowercase(),
                None => return (Answer::Reply { ok: false, text: format!("No player is named '{}'; players lists them.", args[0]), data: Value::Null }, Vec::new()),
            };
            console.vpn_allowed.retain(|a| a["target"] != target.as_str());
            let mut entry = json!({"target": target, "allowed_by": by(line), "allowed_at": now});
            if let Some(note) = args.get(1) {
                entry["note"] = json!(note);
            }
            console.vpn_allowed.push(entry);
            ok(&format!("{target} may join through a VPN on every server sharing the ban list."))
        }
        "vpnrevoke" => {
            let target = args[0].to_lowercase();
            let had = console.vpn_allowed.len();
            console.vpn_allowed.retain(|a| a["target"] != target.as_str());
            if console.vpn_allowed.len() == had {
                Answer::Reply { ok: false, text: "No VPN allowance matches that player ID or address exactly.".to_owned(), data: Value::Null }
            } else {
                ok(&format!("Revoked: {target} meets the VPN block again from the next time they join."))
            }
        }
        "state" if args.first().is_some_and(|a| a == "save") => {
            let result = "Saved the server's state in data/alpha/state.json.".to_owned();
            events.push(("saved".to_owned(), json!({"by": by(line), "kind": "state", "result": result})));
            ok(&result)
        }
        // ---- tiers B and C, as research R5-R14 saw 0.10.15 answer them
        "say" if args.first().is_some_and(|a| a == "--color") => {
            let color = args.get(1).map(|c| c.to_lowercase()).unwrap_or_default();
            if ["#000000", "#404040", "#0000ff"].contains(&color.as_str()) {
                Answer::Reply { ok: false, text: "That color is too dark to read in chat.".to_owned(), data: Value::Null }
            } else if ["#ff0000", "#ffa500", "#ff4400"].contains(&color.as_str()) {
                Answer::Reply { ok: false, text: "Reds, oranges and golds look like the game's own warnings: choose another color.".to_owned(), data: Value::Null }
            } else {
                events.push(("chat".to_owned(), json!({"channel": "server", "color": color.to_uppercase(), "text": args.get(2).cloned().unwrap_or_default()})));
                ok("Said.")
            }
        }
        "votegate" => {
            let call: u64 = args.first().and_then(|c| c.parse().ok()).unwrap_or(0);
            match console.gate_waiting.iter().position(|c| *c == call) {
                Some(at) => {
                    console.gate_waiting.remove(at);
                    let how = args.get(1).cloned().unwrap_or_default();
                    console.gate_answers.push((call, how.clone(), args.get(2).cloned().unwrap_or_default()));
                    ok(&format!("Call {call} {}.", if how == "allow" { "allowed" } else { "denied" }))
                }
                None => Answer::Reply { ok: false, text: format!("No call {call} waits for the gate."), data: Value::Null },
            }
        }
        "startvote" if args.first().is_some_and(|a| a == "balance") => {
            Answer::Reply { ok: false, text: "This server doesn't take votes to balance the teams during a round.".to_owned(), data: Value::Null }
        }
        "startvote" => {
            let subject = match args.first().map(String::as_str) {
                Some("endround") => "end the round".to_owned(),
                Some("endgame") => "end the game".to_owned(),
                Some("kick") => format!("kick {}", console.player(args.get(1).map_or("", String::as_str)).map(|p| p.2).unwrap_or_default()),
                Some(other) => other.to_owned(),
                None => String::new(),
            };
            events.push(("vote".to_owned(), json!({"caller": "the server", "state": "called", "subject": subject})));
            ok("Vote opened.")
        }
        "passvote" => ok("Vote passed."),
        "nextmap" | "queue" if args.iter().any(|a| a == "Nowhere") => Answer::Reply {
            ok: false,
            text: "no multiplayer map \"Nowhere\" is installed; as a variant: Map 'Nowhere' was not found.".to_owned(),
            data: Value::Null,
        },
        "nextmap" if args.first().is_some_and(|a| a == "clear") => {
            console.next = None;
            ok("Took the next game off the queue.")
        }
        "nextmap" => {
            let game = match args.get(1) {
                Some(mode) => format!("{mode} on {}", args[0]),
                None => args[0].clone(),
            };
            console.next = Some(game.clone());
            events.push(("control".to_owned(), json!({"action": "queue", "text": format!("Queued {game} at 1.")})));
            ok(&format!("Queued {game} at 1."))
        }
        "queue" if args.first().is_some_and(|a| a == "clear") => {
            console.queue.clear();
            ok("Cleared the queue.")
        }
        "queue" if args.first().is_some_and(|a| a == "add") => {
            console.queue.push(args[1..].join(" · "));
            ok(&format!("Queued {} at {}.", args[1..].join(" "), console.queue.len()))
        }
        "endgame" => ok("Ending the game."),
        "endround" => ok("Ending the round."),
        "next" | "replay" => ok("Next Slayer on Guardian."),
        "mapswitch" if !console.forge => Answer::Reply { ok: false, text: "No Forge game is being played: there is no map to change.".to_owned(), data: Value::Null },
        "mapswitch" => ok(&format!("The map is changed for everyone: {}.", args.join(" "))),
        "forge" if !console.forge => Answer::Reply { ok: false, text: "No Forge game is being played: there is no map to save.".to_owned(), data: Value::Null },
        "forge" => {
            let name = args.get(1).cloned().unwrap_or_default();
            events.push(("saved".to_owned(), json!({"by": by(line), "kind": "map", "result": format!("Saved the map as content/Maps/{name}.json.")})));
            ok(&format!("Saved the map as content/Maps/{name}.json."))
        }
        "servername" => {
            if let Some(name) = args.first() {
                console.live_name = Some(name.clone());
            }
            let name = console.live_name.clone().unwrap_or_else(|| "Alpha's own name".to_owned());
            Answer::Reply { ok: true, text: name.clone(), data: json!({"name": name}) }
        }
        "maxping" => {
            match args.first().map(String::as_str) {
                Some("off") => console.max_ping = 0,
                Some(ms) => console.max_ping = ms.parse().unwrap_or(0),
                None => {}
            }
            Answer::Reply { ok: true, text: format!("Players join with a ping up to {} ms.", console.max_ping), data: json!({"max_ping": console.max_ping}) }
        }
        "teamcount" => match args.first().map(|n| n.parse::<u32>()) {
            Some(Ok(n)) if (2..=64).contains(&n) => {
                console.team_count = Some(n);
                Answer::Reply { ok: true, text: format!("Teams: {n} (redistribution queued)"), data: json!({"team_count": n}) }
            }
            Some(_) => Answer::Reply { ok: false, text: "Usage: teamcount [2-64]".to_owned(), data: Value::Null },
            None => Answer::Reply { ok: true, text: "Teams".to_owned(), data: json!({"team_count": console.team_count}) },
        },
        "joins" => {
            match args.first().map(String::as_str) {
                Some("closed") => console.joins_closed = true,
                Some("open") => console.joins_closed = false,
                _ => {}
            }
            let word = if console.joins_closed { "closed" } else { "open" };
            if !args.is_empty() {
                events.push(("control".to_owned(), json!({"action": "joins", "by": by(line), "text": format!("joins {word}")})));
            }
            Answer::Reply { ok: true, text: format!("Joins {word}"), data: json!({"joins": word, "open_now": !console.joins_closed}) }
        }
        "weight" => {
            let (of, value) = (args.first().cloned().unwrap_or_default(), args.last().cloned().unwrap_or_default());
            let name = args[1..args.len() - 1].join(" ");
            console.weights.retain(|((o, n), _)| !(*o == of && *n == name));
            match value.parse::<u32>() {
                Ok(w) if w > 10 => return (Answer::Reply { ok: false, text: format!("A weight is 0 through 10, not {w}."), data: Value::Null }, events),
                Ok(w) => console.weights.push(((of.clone(), name.clone()), w)),
                Err(_) => {}
            }
            events.push(("control".to_owned(), json!({"action": "weight", "text": format!("{of} {name} weighs {value}")})));
            ok(&format!("{of} {name} weighs {value}, from the next ballot."))
        }
        "poll" => {
            let (question, answers) = (args.first().cloned().unwrap_or_default(), &args[1..args.len().saturating_sub(1)]);
            if answers.len() < 2 || answers.len() > 6 {
                return (Answer::Reply { ok: false, text: "A poll has 2 to 6 answers.".to_owned(), data: Value::Null }, events);
            }
            if console.poll_on_screen {
                return (ok("The poll opens after the vote or poll on screen."), events);
            }
            events.push(("poll".to_owned(), json!({"answers": answers, "by": line.by.clone().unwrap_or_default(), "id": 1, "question": question, "state": "opened"})));
            ok(&format!("Poll opened: {question}"))
        }
        // The console's side of panels, as 0.10.15 answered (`design/event-rules-bots-panels.md` Q5; the words found in
        // the program): show, update and hide send no event
        "panel" => panel_line(console, args),
        _ => ok("sent"),
    };
    (answer, events)
}

/// `panel show|update|hide`, as 0.10.15 answers it (seen 29 December 2026): an id of 16 characters at most, told apart by
/// case; a title of 1 to 40 (blank refused); 4 panels at most, 4 lines of 1 to 80 characters, 6 buttons of 24 (a button
/// may carry `=<command>`: the server takes it; a rule never sends one). A panel shown again with its id replaces it
/// whole; an update's lines or buttons replace all of them.
fn panel_line(console: &mut Console, args: &[String]) -> Answer {
    let refuse = |text: &str| Answer::Reply { ok: false, text: text.to_owned(), data: Value::Null };
    let ok = |text: &str| Answer::Reply { ok: true, text: text.to_owned(), data: Value::Null };
    let id = args.get(1).cloned().unwrap_or_default();
    if id.chars().count() > 16 {
        return refuse("A panel's id is one word of 16 characters at most.");
    }
    let at = console.panels.iter().position(|p| p.id == id);
    /// A panel's lines, buttons and progress, as sent.
    type Parts = (Vec<String>, Vec<String>, Option<String>);
    let parts_from = |from: usize| -> Result<Parts, String> {
        let (mut lines, mut buttons, mut progress) = (Vec::new(), Vec::new(), None);
        for part in args.iter().skip(from) {
            if let Some(line) = part.strip_prefix("line:") {
                lines.push(line.to_owned());
            } else if let Some(button) = part.strip_prefix("button:") {
                buttons.push(button.to_owned());
            } else if let Some(p) = part.strip_prefix("progress:") {
                progress = Some(p.to_owned());
            } else if !["slot:", "color:", "timeout:", "title:"].iter().any(|w| part.starts_with(w)) {
                return Err(format!("'{part}': write parts as line:, button:, progress:, slot:, color:, timeout:, title:"));
            }
        }
        if lines.len() > 4 || lines.iter().any(|l| l.trim().is_empty() || l.chars().count() > 80) {
            return Err("Up to 4 lines of 80 characters.".to_owned());
        }
        if buttons.len() > 6 || buttons.iter().any(|b| b.split('=').next().is_none_or(|l| l.is_empty() || l.chars().count() > 24)) {
            return Err("Up to 6 buttons of 24 characters.".to_owned());
        }
        Ok((lines, buttons, progress))
    };
    match args.first().map(String::as_str) {
        Some("show") => {
            let (lines, buttons, progress) = match parts_from(3) {
                Ok(parts) => parts,
                Err(why) => return refuse(&why),
            };
            let title = args.get(2).cloned().unwrap_or_default();
            if title.trim().is_empty() || title.chars().count() > 40 {
                return refuse("A panel's title is one line of 40 characters at most.");
            }
            if at.is_none() && console.panels.len() >= 4 {
                return refuse("4 panels show already: hide one first.");
            }
            let panel = Panel { id: id.clone(), title, lines, buttons, progress };
            match at {
                Some(at) => console.panels[at] = panel,
                None => console.panels.push(panel),
            }
            ok(&format!("Panel {id} shows."))
        }
        Some("update") => {
            let Some(at) = at else { return refuse(&format!("No panel {id} shows.")) };
            let (lines, buttons, progress) = match parts_from(2) {
                Ok(parts) => parts,
                Err(why) => return refuse(&why),
            };
            let panel = &mut console.panels[at];
            if !lines.is_empty() {
                panel.lines = lines;
            }
            if !buttons.is_empty() {
                panel.buttons = buttons;
            }
            if progress.is_some() {
                panel.progress = progress;
            }
            ok(&format!("Panel {id} changed."))
        }
        Some("hide") => match at {
            Some(at) => {
                console.panels.remove(at);
                ok(&format!("Panel {id} hidden."))
            }
            None => refuse(&format!("No panel {id} shows.")),
        },
        _ => refuse("Usage: panel show|update|hide|list …"),
    }
}
