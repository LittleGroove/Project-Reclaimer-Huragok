//! What the window knows, built from what comes in: the snapshot, the events, the chosen server's console, and how
//! it stands with the service. Every piece of text is made fit for the screen as it arrives ([`crate::clean`]).

use std::collections::VecDeque;

use service::feed::{EventLine, Snapshot, Update};
use service::output::ConsoleLine;

use crate::clean::cleaned;
use crate::link::{Connection, Incoming};

/// Events kept in the window (X5): the newest.
pub const EVENTS_KEPT: usize = 5000;
/// Console lines kept in the window.
pub const CONSOLE_KEPT: usize = 5000;

/// What the window knows.
#[derive(Debug)]
pub struct Model {
    /// How it stands with the service.
    pub connection: Connection,
    /// The latest snapshot: the servers, who's on, what's in force.
    pub snapshot: Option<Snapshot>,
    /// How many snapshots have come (so what changed between two is read once).
    pub snapshots: u64,
    /// The events, oldest first.
    pub events: VecDeque<EventLine>,
    /// The server whose console is coming, and its lines, oldest first.
    pub console: Option<i64>,
    /// Its lines.
    pub console_lines: VecDeque<ConsoleLine>,
    /// Lines it read faster than the feed carried them, left out.
    pub console_dropped: usize,
    /// Another window was opened: this one comes forward.
    pub raise: bool,
    /// Events taken since the window opened, counted as they come (what's new is what came since, whatever its id).
    pub taken: u64,
    /// The Huragok whose events these are: its process.
    service: Option<u32>,
    /// The newest event taken from it: a later batch takes only events after it (a line comes in a watch's first batch
    /// and again in the next tick's). `None`: anything, a new Huragok's first.
    floor: Option<i64>,
}

impl Default for Model {
    fn default() -> Model {
        Model {
            connection: Connection::Connecting,
            snapshot: None,
            snapshots: 0,
            events: VecDeque::new(),
            console: None,
            console_lines: VecDeque::new(),
            console_dropped: 0,
            raise: false,
            taken: 0,
            service: None,
            floor: None,
        }
    }
}

impl Model {
    /// Whether the service answers.
    pub fn up(&self) -> bool {
        self.connection == Connection::Up
    }

    /// A console chosen: its lines come afresh.
    pub fn choose_console(&mut self, server: Option<i64>) {
        if self.console != server {
            self.console = server;
            self.console_lines.clear();
            self.console_dropped = 0;
        }
    }

    /// One line of the feed, its text cleaned.
    pub fn take(&mut self, update: Update) {
        match cleaned(update) {
            Update::Snapshot { snapshot } => {
                // Another Huragok (another process): its ids may start again below this window's newest, as after a
                // database put back on its copy (an update that didn't take): its events are taken whatever their ids,
                // where they were dropped until they passed the newest the window had seen (the audit of 7 December
                // 2026, G11: a crash in that stretch raised no alert)
                if self.service.is_some_and(|pid| pid != snapshot.status.pid) {
                    self.floor = None;
                }
                self.service = Some(snapshot.status.pid);
                self.snapshot = Some(*snapshot);
                self.snapshots += 1;
            }
            Update::Events { events } => {
                let floor = self.floor;
                let fresh: Vec<EventLine> = events.into_iter().filter(|event| floor.is_none_or(|newest| event.id > newest)).collect();
                if let Some(newest) = fresh.iter().map(|event| event.id).max() {
                    self.floor = Some(newest);
                }
                self.taken += fresh.len() as u64;
                self.events.extend(fresh);
                while self.events.len() > EVENTS_KEPT {
                    self.events.pop_front();
                }
            }
            Update::Console { server, lines, history, dropped } => {
                if Some(server) != self.console {
                    return; // a console no longer chosen
                }
                if history {
                    self.console_lines.clear();
                }
                self.console_dropped += dropped;
                self.console_lines.extend(lines);
                while self.console_lines.len() > CONSOLE_KEPT {
                    self.console_lines.pop_front();
                }
            }
            Update::Raise => self.raise = true,
        }
    }

    /// What came in: updates taken, the connection's state kept; replies handed back.
    pub fn take_all(&mut self, incoming: Vec<Incoming>) -> Vec<(u64, Result<service::ipc::Reply, String>)> {
        let mut replies = Vec::new();
        for item in incoming {
            match item {
                Incoming::Update(update) => self.take(update),
                Incoming::State(state) => {
                    if state != Connection::Up {
                        self.snapshot = None; // what it showed is no longer known
                    }
                    self.connection = state;
                }
                Incoming::Reply { ticket, reply } => {
                    replies.push((ticket, reply.map(|reply| cleaned(*reply)).map_err(|why| crate::clean::one_line(&why))));
                }
            }
        }
        replies
    }
}
