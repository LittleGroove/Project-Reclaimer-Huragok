//! The console's tests' world: a console on a link of the test's own, drawn into ratatui's `TestBackend`, on a clock the
//! test steps. What the console asks is kept for the test to read and answer.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use console::Console;
use console::link::{Connection, Incoming, Link};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use service::feed::{Snapshot, Update};
use service::ipc::{PlayerRow, Reply, Request, Row, Status};

#[derive(Default)]
struct Held {
    asked: Vec<(u64, Request)>,
    incoming: Vec<Incoming>,
    next: u64,
    console: Option<i64>,
    starts: usize,
}

/// The test's link: what the console asks is kept, what the test sends comes in at the next look.
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<Held>>);

impl Link for Fake {
    fn ask(&mut self, request: Request) -> u64 {
        let mut held = self.0.lock().unwrap();
        held.next += 1;
        let ticket = held.next;
        held.asked.push((ticket, request));
        ticket
    }

    fn poll(&mut self) -> Vec<Incoming> {
        std::mem::take(&mut self.0.lock().unwrap().incoming)
    }

    fn watch_console(&mut self, server: Option<i64>) {
        self.0.lock().unwrap().console = server;
    }

    fn start_service(&mut self) {
        let mut held = self.0.lock().unwrap();
        held.starts += 1;
        held.incoming.push(Incoming::State(Connection::Starting));
    }
}

impl Fake {
    /// Something comes in.
    pub fn send(&self, incoming: Incoming) {
        self.0.lock().unwrap().incoming.push(incoming);
    }

    /// Everything asked so far, with its ticket.
    pub fn asked(&self) -> Vec<(u64, Request)> {
        self.0.lock().unwrap().asked.clone()
    }

    /// How many times the service was started.
    pub fn starts(&self) -> usize {
        self.0.lock().unwrap().starts
    }

    /// The console the feed is asked to carry.
    pub fn console(&self) -> Option<i64> {
        self.0.lock().unwrap().console
    }

    /// The requests asked that `wanted` picks.
    pub fn find(&self, wanted: impl Fn(&Request) -> bool) -> Vec<(u64, Request)> {
        self.asked().into_iter().filter(|(_, request)| wanted(request)).collect()
    }
}

/// A server's row, running with players on.
pub fn row(id: i64, name: &str, players: u32) -> Row {
    Row {
        id,
        name: name.into(),
        slug: name.to_lowercase().replace(' ', "-"),
        folder: format!("<servers folder>/{}", name.to_lowercase()),
        port: 46600 + id as u16,
        phase: "running".into(),
        status: "RUNNING  up 1h 0m".into(),
        players: Some(players),
        pid: Some(4000 + id as u32),
        console: "connected".into(),
        health: "healthy".into(),
        uptime: Some(3600),
        face: "[^_^]".into(),
        game: "playing Slayer on Guardian".into(),
        max_players: Some(16),
        ..Row::default()
    }
}

/// Someone on a server.
pub fn player(server: &str, number: u32, id: &str, name: &str) -> PlayerRow {
    PlayerRow { server: server.into(), number, id: id.into(), name: name.into(), tag: format!("{name} {} (#{number}) [{server}]", &id[..8]), rank: "player".into(), ..PlayerRow::default() }
}

/// A snapshot of these servers and players.
pub fn snapshot(rows: Vec<Row>, players: Vec<PlayerRow>) -> Snapshot {
    let up = rows.len();
    let on: usize = players.len();
    Snapshot {
        status: Status {
            version: env!("CARGO_PKG_VERSION").into(),
            pid: 4242,
            data: "<data folder>".into(),
            servers_folder: "<servers folder>".into(),
            mood: format!("[^_^] SUPERINTENDENT · KEEP IT CLEAN! · {up} of {up} servers up, {on} players on"),
            rows,
            ..Status::default()
        },
        players,
        ..Snapshot::default()
    }
}

/// A player's whole ID: their letter, 64 times.
pub fn id(letter: char) -> String {
    std::iter::repeat_n(letter, 64).collect()
}

/// The world: a console, its link, the screen it draws on and the clock.
pub struct World {
    pub console: Console,
    pub fake: Fake,
    pub terminal: Terminal<TestBackend>,
    pub now: f64,
}

impl World {
    /// A console 120 by 40, on the Servers page, times in UTC, starting nothing by itself.
    pub fn new() -> World {
        World::sized(120, 40)
    }

    /// A console `width` by `height`.
    pub fn sized(width: u16, height: u16) -> World {
        let fake = Fake::default();
        let mut console = Console::new(Box::new(fake.clone()), "<data folder>");
        console.set_zone(jiff::tz::TimeZone::UTC);
        console.set_auto_start(false);
        World { console, fake, terminal: Terminal::new(TestBackend::new(width, height)).unwrap(), now: 0.0 }
    }

    /// The service answers, with this snapshot.
    pub fn up(&mut self, snapshot: Snapshot) {
        self.fake.send(Incoming::State(Connection::Up));
        self.fake.send(Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot) }));
        self.step(0.0);
    }

    /// A new snapshot.
    pub fn snapshot(&mut self, snapshot: Snapshot) {
        self.fake.send(Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot) }));
        self.step(0.0);
    }

    /// `seconds` on: what came in taken, what's due asked, the screen drawn.
    pub fn step(&mut self, seconds: f64) {
        self.now += seconds;
        self.console.pump(self.now);
        let now = self.now;
        let console = &mut self.console;
        self.terminal.draw(|frame| console.draw(frame, now)).unwrap();
    }

    /// The screen as text, a line each row.
    pub fn screen(&mut self) -> String {
        self.step(0.0);
        let buffer = self.terminal.backend().buffer();
        let area = buffer.area;
        (0..area.height).map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol()).collect::<String>().trim_end().to_owned()).collect::<Vec<_>>().join("\n")
    }

    /// A key pressed.
    pub fn press(&mut self, code: KeyCode) {
        self.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    /// A key with Ctrl, Shift or Alt.
    pub fn key(&mut self, key: KeyEvent) {
        self.console.key(key, self.now);
        self.step(0.0);
    }

    /// Text typed, a key at a time.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(KeyCode::Char(c));
        }
    }

    /// The answer to a request asked.
    pub fn answer(&mut self, ticket: u64, reply: Reply) {
        self.fake.send(Incoming::Reply { ticket, reply: Ok(Box::new(reply)) });
        self.step(0.0);
    }

    /// The last request `wanted` picks, with its ticket.
    pub fn last(&self, wanted: impl Fn(&Request) -> bool) -> Option<(u64, Request)> {
        self.fake.find(wanted).pop()
    }
}
