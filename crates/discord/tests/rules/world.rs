//! A world for the bot: the database in memory, Vergil (the real one) for every command run from Discord, servers
//! whose consoles answer as Project Reclaimer's do, and the fake Discord, whose web API answers each request at once
//! and whose gateway's dispatches are handed in as the real gateway would. Time is the test's: a tick a second.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use db::Db;
use db::rusqlite::params;
use discord::fake::{self, Fake};
use discord::{Bot, Clock, Cx, Effect, Happened, Input, OnNow, ServerNow};
use serde_json::{Value, json};
use vergil::{Answer, Book, Vergil};

pub const ALPHA: i64 = 1;
pub const BRAVO: i64 = 2;
pub const WALL0: i64 = 1_800_000_000;

/// A player ID from a hex digit.
pub fn id(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

/// The world.
pub struct World {
    pub db: Db,
    pub bot: Bot,
    pub vergil: Vergil,
    pub fake: Fake,
    start: Instant,
    pub elapsed: Duration,
    /// Who's on, by server: (number, id, name, muted).
    pub on: Vec<(i64, u32, String, String)>,
    /// Lines told in game: (server, player, text).
    pub told: Vec<(i64, String, String)>,
    /// What every server says of an address checked (`/checkip`, P13), as the service would gather it.
    pub checked: Vec<vergil::vpn::Checked>,
    /// Lines the bot said.
    pub logs: Vec<String>,
    /// Commands Vergil sent the consoles: (server, line).
    pub sent: Vec<(i64, String)>,
    /// The bot's commands Vergil offers in game.
    pub bot_commands: Vec<String>,
    /// The gateway's connections: (intents) each time it connected.
    pub connects: Vec<u64>,
    /// Up and answering, by server.
    pub up: Vec<(i64, bool)>,
    /// Where Alpha keeps its films, when it records them.
    pub films: Option<String>,
    /// What the service was asked to do to a server from Discord: (server, action, by).
    pub powered: Vec<(i64, String, String)>,
    /// Each player's team, as the server has it: (player, team).
    pub teams: Vec<(String, String)>,
    /// Sides' moves the bot asked for: (server, player, team).
    pub moved: Vec<(i64, String, String)>,
    /// Console commands the servers refuse, by their word (`unban`), as Project Reclaimer refuses one.
    pub refuse: Vec<String>,
    /// When set, the service turns down what's asked of a server from Discord, saying this.
    pub power_refusal: Option<String>,
    /// The reason given with each, as players will read it.
    pub power_reasons: Vec<String>,
    /// The card's Check for updates asked: each ask, answered at once with "Huragok 0.8.0 is the newest version.".
    pub update_checks: Vec<u64>,
    /// The servers refuse sides' moves (the player left a moment ago): the bot asks, nothing changes.
    pub refuse_moves: bool,
    /// Huragok's readers of a server that are unverified (D31), as the service hands them over: (server, the row's
    /// words, its game's reader one of them).
    pub unverified: Vec<(i64, String, bool)>,
}

impl World {
    /// A world where the bot is set up: its token, its Discord, the usual channels and the ranks' roles.
    pub fn new() -> World {
        World::with(&[])
    }

    /// The same, with these settings as well (`table.key`, JSON).
    pub fn with(settings: &[(&str, &str)]) -> World {
        let db = Db::open_in_memory().unwrap();
        for (id, name) in [(ALPHA, "Alpha"), (BRAVO, "Bravo")] {
            db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (?1, ?2, ?2, ?3, 0)", params![id, name.to_lowercase(), name]).unwrap();
        }
        let mut rows: Vec<(String, String)> = vec![
            ("mode".into(), "\"bot\"".into()),
            ("guild".into(), format!("\"{}\"", fake::GUILD)),
            ("channels.staff".into(), format!("\"{}\"", fake::STAFF)),
            ("channels.logs".into(), format!("\"{}\"", fake::LOGS)),
            ("channels.alerts".into(), format!("\"{}\"", fake::ALERTS)),
            ("ranks.admin".into(), format!("[\"{}\"]", fake::ADMIN_ROLE)),
            ("ranks.moderator".into(), format!("[\"{}\"]", fake::MOD_ROLE)),
            ("ranks.probationary_moderator".into(), format!("[\"{}\"]", fake::PROBATION_ROLE)),
            ("ranks.member".into(), format!("[\"{}\"]", fake::MEMBER_ROLE)),
            ("ranks.faculty".into(), format!("[\"{}\"]", fake::OWNER)),
        ];
        for (k, v) in settings {
            rows.retain(|(key, _)| key != k);
            rows.push(((*k).into(), (*v).into()));
        }
        for (key, value) in &rows {
            db.conn().execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0)", params![key, value]).unwrap();
        }
        db.conn().execute("INSERT INTO secrets (name, value, set_at) VALUES ('discord_token', ?1, 0)", params![fake::TOKEN.as_bytes()]).unwrap();
        let mut world = World {
            db,
            bot: Bot::new(),
            vergil: Vergil::new(vergil::Settings::default()),
            fake: Fake::new(),
            start: Instant::now(),
            elapsed: Duration::ZERO,
            on: Vec::new(),
            told: Vec::new(),
            checked: Vec::new(),
            logs: Vec::new(),
            sent: Vec::new(),
            bot_commands: Vec::new(),
            connects: Vec::new(),
            up: vec![(ALPHA, true), (BRAVO, true)],
            films: None,
            powered: Vec::new(),
            teams: Vec::new(),
            moved: Vec::new(),
            refuse: Vec::new(),
            power_refusal: None,
            power_reasons: Vec::new(),
            update_checks: Vec::new(),
            refuse_moves: false,
            unverified: Vec::new(),
        };
        world.fake.now = WALL0 as f64;
        {
            let clock = world.clock();
            let cx = vergil::Cx { book: Book::new(world.db.conn()), clock, files: &vergil::NoFiles };
            world.vergil.boot(&cx);
            for (server, name) in [(ALPHA, "Alpha"), (BRAVO, "Bravo")] {
                world.vergil.server_added(server, name, None);
                world.vergil.connected(&cx, server);
            }
        }
        world.settle_vergil();
        world.roster();
        let clock = world.clock();
        world.bot.boot(&Cx { db: world.db.conn(), clock });
        world.settle();
        world.advance(1);
        world
    }

    pub fn clock(&self) -> Clock {
        Clock { mono: self.start + self.elapsed, wall: WALL0 + self.elapsed.as_secs() as i64 }
    }

    pub fn now(&self) -> i64 {
        self.clock().wall
    }

    /// Time passes, a tick a second.
    pub fn advance(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.elapsed += Duration::from_secs(1);
            self.fake.now = WALL0 as f64 + self.elapsed.as_secs_f64();
            self.tick();
        }
    }

    /// Time passes in one step (one tick at its end).
    pub fn jump(&mut self, seconds: u64) {
        self.elapsed += Duration::from_secs(seconds);
        self.fake.now = WALL0 as f64 + self.elapsed.as_secs_f64();
        self.tick();
    }

    pub fn tick(&mut self) {
        let clock = self.clock();
        let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
        self.vergil.tick(&cx);
        self.settle_vergil();
        self.roster();
        self.bot.tick(&Cx { db: self.db.conn(), clock });
        self.settle();
    }

    /// The fleet's roster, as the service hands it to the bot.
    pub fn roster(&mut self) {
        let servers = [(ALPHA, "Alpha"), (BRAVO, "Bravo")]
            .iter()
            .map(|(server, name)| ServerNow {
                id: *server,
                name: (*name).to_owned(),
                connected: true,
                up: self.up.iter().find(|(s, _)| s == server).is_none_or(|(_, u)| *u),
                state: "running".into(),
                players: self.on.iter().filter(|(s, _, _, _)| s == server).map(|(_, number, pid, n)| OnNow { number: *number, id: pid.clone(), name: n.clone(), muted: false, team: self.teams.iter().find(|(p, _)| p == pid).map(|(_, t)| t.clone()).unwrap_or_default() }).collect(),
                max: 16,
                map: "Guardian".into(),
                mode: "Slayer".into(),
                address: "203.0.113.4:11774".into(),
                films: if *server == ALPHA { self.films.clone() } else { None },
                unverified: self.unverified.iter().find(|(s, _, _)| s == server).map(|(_, words, _)| words.clone()).unwrap_or_default(),
                game_unverified: self.unverified.iter().any(|(s, _, game)| s == server && *game),
                ..ServerNow::default()
            })
            .collect();
        self.bot.roster(servers);
    }

    /// Everything the bot asked carried out (its requests answered by the fake at once), until nothing's left.
    pub fn settle(&mut self) {
        for _ in 0..200 {
            let effects = self.bot.take_effects();
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                self.carry_out(effect);
            }
        }
        panic!("the bot never settled");
    }

    fn carry_out(&mut self, effect: Effect) {
        let clock = self.clock();
        match effect {
            Effect::Http { id, call } => {
                let token = discord::store::secret(self.db.conn(), "discord_token").map(|t| discord::Token::new(&t).expose().to_owned());
                let outcome = fake::serve::answer(&mut self.fake, &call, token.as_deref());
                self.bot.input(&Cx { db: self.db.conn(), clock }, Input::Http { id, outcome });
            }
            Effect::Connect { intents, .. } => {
                self.connects.push(intents);
                self.fake.identifies += 1;
                if let Some(code) = self.fake.close_with {
                    self.bot.input(&Cx { db: self.db.conn(), clock }, Input::Closed { why: "refused".into(), code: Some(code), fatal: true });
                    return;
                }
                if intents & 2 != 0 && self.fake.flags & ((1 << 14) | (1 << 15)) == 0 {
                    self.bot.input(&Cx { db: self.db.conn(), clock }, Input::Closed { why: "Disallowed intent(s).".into(), code: Some(4014), fatal: true });
                    return;
                }
                let ready = self.fake.ready("ws://fake");
                self.dispatch("READY", ready);
                if self.fake.joined {
                    let guild = self.fake.guild_create();
                    self.dispatch("GUILD_CREATE", guild);
                }
            }
            Effect::Disconnect => {}
            Effect::Presence(p) => self.fake.presences.push(p),
            // As the service does it (P13): Vergil's rank check, then every server asked (here, none connected), answered
            // later
            Effect::Vergil { ask, member, word, rest, .. } if word == "checkip" => {
                let allowed = {
                    let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                    self.vergil.may_use(&cx, &member, &word)
                };
                let reply = match allowed {
                    Ok(()) if rest.trim().parse::<std::net::IpAddr>().is_ok() => vergil::LocalReply { ok: true, message: vergil::vpn::check_text(&self.checked, None).1, listed: Vec::new() },
                    Ok(()) => vergil::LocalReply { ok: false, message: "That isn't an address.".into(), listed: Vec::new() },
                    Err(why) => vergil::LocalReply { ok: false, message: why, listed: Vec::new() },
                };
                self.bot.answered(&Cx { db: self.db.conn(), clock }, ask, reply);
            }
            Effect::Vergil { ask, member, word, rest, kind } => {
                let reply = {
                    let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                    self.vergil.discord_mute(&cx, &member, &word, &rest, kind)
                };
                self.settle_vergil();
                self.bot.answered(&Cx { db: self.db.conn(), clock }, ask, reply);
            }
            Effect::Tell { server, player, text } => self.told.push((server, player, text)),
            Effect::BotCommands(commands) => {
                self.bot_commands = commands.iter().map(|c| c.name.to_owned()).collect();
                self.vergil.set_bot_commands(commands);
            }
            Effect::AppealNote(note) => self.vergil.set_appeal_note(note),
            Effect::ReloadVergil => {
                let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                self.vergil.reload(&cx);
            }
            // As the service does it (E9 stage 6): Vergil carries the editor's request out as the member, with the
            // channels the bot can post in, and the bot draws the answer
            Effect::Rules { ask, by, edit } => {
                let channels = self.bot.postable_channels();
                let answer = {
                    let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                    self.vergil.rule_edit(&cx, edit, &by, &channels)
                };
                self.settle_vergil();
                self.bot.rules_answered(&Cx { db: self.db.conn(), clock }, ask, answer);
            }
            Effect::Log { text, .. } => self.logs.push(text),
            Effect::Team { server, player, team } => {
                // The server does as it's told (unless it's refusing them): the next roster shows it
                self.moved.push((server, player.clone(), team.clone()));
                if !self.refuse_moves {
                    self.teams.retain(|(p, _)| *p != player);
                    self.teams.push((player, team));
                }
            }
            Effect::CheckUpdates { ask } => {
                self.update_checks.push(ask);
                self.bot.updates_checked(&Cx { db: self.db.conn(), clock }, ask, true, "**Huragok:** Huragok 0.8.0 is the newest version.");
            }
            Effect::Power { ask, server, action, by, reason } => {
                self.power_reasons.push(reason);
                self.powered.push((server, action.clone(), by));
                match self.power_refusal.clone() {
                    Some(why) => self.bot.power_answered(&Cx { db: self.db.conn(), clock }, ask, false, &why),
                    None => self.bot.power_answered(&Cx { db: self.db.conn(), clock }, ask, true, &format!("{action}ing now")),
                }
            }
        }
    }

    /// Vergil's jobs carried out by consoles that do what they're told, and its asks of the bot handed on.
    pub fn settle_vergil(&mut self) {
        for _ in 0..100 {
            let effects = self.vergil.take_effects();
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                match effect {
                    vergil::Effect::Send(job) => {
                        let mut answers = Vec::new();
                        for line in &job.lines {
                            self.sent.push((job.server, std::iter::once(line.word.clone()).chain(line.args.iter().cloned()).collect::<Vec<_>>().join(" ")));
                            if line.word == "tell" && line.args.len() >= 2 {
                                self.told.push((job.server, line.args[0].clone(), line.args[1].clone()));
                            }
                            let data = match line.word.as_str() {
                                "players" => {
                                    let players: Vec<Value> = self.on.iter().filter(|(s, _, _, _)| *s == job.server).map(|(_, n, pid, name)| json!({"number": n, "id": pid, "name": name, "team": "red", "muted": false})).collect();
                                    json!({"players": players, "max_players": 16})
                                }
                                "bans" => json!({"players": [], "ips": [], "devices": []}),
                                "admin" | "immune" => json!({"configured": [], "added": []}),
                                _ => Value::Null,
                            };
                            let refused = self.refuse.contains(&line.word);
                            answers.push(Answer::Reply { ok: !refused, text: if refused { "Refused.".to_owned() } else { String::new() }, data });
                        }
                        let clock = self.clock();
                        let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                        self.vergil.answered(&cx, job.ticket, answers);
                    }
                    vergil::Effect::Bot(ask) => {
                        let clock = self.clock();
                        self.bot.in_game(&Cx { db: self.db.conn(), clock }, ask);
                        self.settle();
                    }
                    vergil::Effect::Log { text, .. } => self.logs.push(text),
                    // An event rule's post, as the service hands it to the bot (E9)
                    vergil::Effect::Post { run, step, channel, template, values, .. } => {
                        let clock = self.clock();
                        let result = self.bot.rule_post(&Cx { db: self.db.conn(), clock }, &channel, &template, &values);
                        self.settle();
                        let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                        self.vergil.rule_posted(&cx, run, step, result);
                    }
                    // An event rule's direct message, as the service hands it to the bot (E9's tier B)
                    vergil::Effect::Dm { run, step, member, template, values, .. } => {
                        let clock = self.clock();
                        let result = self.bot.rule_dm(&Cx { db: self.db.conn(), clock }, &member, &template, &values);
                        self.settle();
                        let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
                        self.vergil.rule_posted(&cx, run, step, result);
                    }
                    vergil::Effect::Restart(_) | vergil::Effect::CallOffRestart { .. } | vergil::Effect::Roles { .. } | vergil::Effect::Said { .. } | vergil::Effect::KeepTeam { .. } => {}
                }
            }
        }
    }

    /// A dispatch from the gateway.
    pub fn dispatch(&mut self, event: &str, data: Value) {
        let clock = self.clock();
        self.bot.input(&Cx { db: self.db.conn(), clock }, Input::Dispatch { event: event.to_owned(), data });
        self.settle();
    }

    /// An interaction made in the fake, handed in as its dispatch: it's returned, to read its answer.
    pub fn interact(&mut self, interaction: Value) -> Value {
        self.dispatch("INTERACTION_CREATE", interaction.clone());
        interaction
    }

    /// The servers' news.
    pub fn happened(&mut self, what: Happened) {
        let clock = self.clock();
        self.bot.happened(&Cx { db: self.db.conn(), clock }, what);
        self.settle();
    }

    /// Someone joins a server (Vergil and the bot both hear it).
    pub fn join(&mut self, server: i64, number: u32, name: &str, player: &str) {
        self.on.retain(|(s, n, _, _)| !(*s == server && *n == number));
        self.on.push((server, number, player.to_owned(), name.to_owned()));
        let data = json!({"number": number, "name": name, "id": player, "ip": "203.0.113.9"});
        self.console(server, "join", data);
    }

    /// Someone leaves.
    pub fn leave(&mut self, server: i64, number: u32) {
        let gone = self.on.iter().find(|(s, n, _, _)| *s == server && *n == number).cloned();
        self.on.retain(|(s, n, _, _)| !(*s == server && *n == number));
        let (id, name) = gone.map(|g| (g.2, g.3)).unwrap_or_default();
        self.console(server, "leave", json!({"number": number, "id": id, "name": name}));
    }

    /// Someone says something.
    pub fn chat(&mut self, server: i64, player: &str, text: &str) {
        if text.starts_with('!') {
            self.elapsed += Duration::from_secs(4);
            self.fake.now = WALL0 as f64 + self.elapsed.as_secs_f64();
        }
        let name = self.on.iter().find(|(_, _, p, _)| p == player).map(|(_, _, _, n)| n.clone()).unwrap_or_default();
        self.console(server, "chat", json!({"channel": "all", "name": name, "id": player, "text": text}));
    }

    /// An announcement from a server's console: to the bot first (it reads who was here before), then Vergil.
    pub fn console(&mut self, server: i64, name: &str, data: Value) {
        self.roster();
        let clock = self.clock();
        self.bot.happened(&Cx { db: self.db.conn(), clock }, Happened::Console { server, name: name.to_owned(), data: data.clone() });
        self.settle();
        let map = data.as_object().cloned().unwrap_or_default();
        let cx = vergil::Cx { book: Book::new(self.db.conn()), clock, files: &vergil::NoFiles };
        self.vergil.event(&cx, server, name, &map);
        self.settle_vergil();
        self.roster();
    }

    /// A server's own news.
    pub fn server(&mut self, server: i64, name: &str, data: Value) {
        self.happened(Happened::Server { server, name: name.to_owned(), data });
    }

    /// A rank, written straight into the database.
    pub fn rank(&self, player: &str, name: &str, rank: &str) {
        let book = Book::new(self.db.conn());
        let key = book.player_key(player, name, WALL0).unwrap();
        book.set_rank(key, vergil::Rank::parse(rank).unwrap(), "Host", WALL0).unwrap();
    }

    /// A setting written, as the GUI writes one.
    pub fn set(&mut self, key: &str, value: &str) {
        self.db
            .conn()
            .execute("INSERT INTO settings (scope, key, value, changed) VALUES ('discord', ?1, ?2, 0) ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value", params![key, value])
            .unwrap();
        self.advance(3);
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// The bot's messages in a channel, as text.
    pub fn posts(&self, channel: &str) -> Vec<String> {
        self.fake.in_channel(channel).iter().map(|p| Fake::text_of(p)).collect()
    }

    /// The bot's last message in a channel.
    pub fn last(&self, channel: &str) -> fake::Posted {
        self.fake.in_channel(channel).last().cloned().cloned().unwrap_or_else(|| panic!("nothing in {channel}: {:?}", self.fake.requests))
    }

    /// The message a ticket's card is, now.
    pub fn card(&self, ticket: i64) -> fake::Posted {
        let places: String = self.db.conn().query_row("SELECT places FROM tickets WHERE id = ?1", [ticket], |r| r.get(0)).unwrap();
        let places: Value = serde_json::from_str(&places).unwrap();
        let message = places["message"].as_str().unwrap().to_owned();
        self.fake.messages.iter().find(|m| m.id == message).cloned().unwrap_or_else(|| panic!("ticket {ticket}'s card isn't posted: {places}"))
    }

    /// A ticket's state and where it's meant to be.
    pub fn ticket(&self, ticket: i64) -> (String, String) {
        self.db.conn().query_row("SELECT state, json_extract(places, '$.channel') FROM tickets WHERE id = ?1", [ticket], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    }

    /// Nothing Discord would have refused.
    pub fn nothing_refused(&self) {
        assert!(self.fake.refused.is_empty(), "Discord would have refused: {:?}", self.fake.refused);
    }

    /// The bot online: what it does by default is the World's settings.
    pub fn online(&self) -> bool {
        self.bot.phase() == &discord::Phase::Online
    }

    pub fn tells_to(&self, player: &str) -> String {
        self.told.iter().filter(|(_, p, _)| p == player).map(|(_, _, t)| t.clone()).collect::<Vec<_>>().join(" ")
    }
}
