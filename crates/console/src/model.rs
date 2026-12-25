//! What the console knows, built from what comes in: the snapshot, the events, the chosen server's console, and how
//! it stands with the service. Kept as the service sent it: text is cleaned as it's drawn ([`crate::text::shown`]).

use std::collections::VecDeque;

use service::feed::{EventLine, Snapshot, Update};
use service::ipc::{Reply, Row};
use service::output::ConsoleLine;

use crate::link::{Connection, Incoming};

/// Events kept (X5): the newest.
pub const EVENTS_KEPT: usize = 5000;
/// Console lines kept.
pub const CONSOLE_KEPT: usize = 5000;

/// What the console knows.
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
    /// The server whose console is coming.
    pub console: Option<i64>,
    /// Its lines, oldest first.
    pub console_lines: VecDeque<ConsoleLine>,
    /// Lines it read faster than the feed carried them, left out.
    pub console_dropped: usize,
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
        }
    }
}

impl Model {
    /// Whether the service answers.
    pub fn up(&self) -> bool {
        self.connection == Connection::Up
    }

    /// The servers, as the snapshot has them (none while the service doesn't answer).
    pub fn rows(&self) -> &[Row] {
        match &self.snapshot {
            Some(snapshot) if self.up() => &snapshot.status.rows,
            _ => &[],
        }
    }

    /// A console chosen: its lines come afresh.
    pub fn choose_console(&mut self, server: Option<i64>) {
        if self.console != server {
            self.console = server;
            self.console_lines.clear();
            self.console_dropped = 0;
        }
    }

    /// One line of the feed.
    pub fn take(&mut self, update: Update) {
        match update {
            Update::Snapshot { snapshot } => {
                self.snapshot = Some(*snapshot);
                self.snapshots += 1;
            }
            Update::Events { events } => {
                let last = self.events.back().map_or(0, |event| event.id);
                self.events.extend(events.into_iter().filter(|event| event.id > last));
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
            // Another window opened for this data folder: a terminal has nothing to bring forward
            Update::Raise => {}
        }
    }

    /// What came in: updates taken, the connection's state kept; replies handed back.
    pub fn take_all(&mut self, incoming: Vec<Incoming>) -> Vec<(u64, Result<Reply, String>)> {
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
                Incoming::Reply { ticket, reply } => replies.push((ticket, reply.map(|reply| *reply))),
            }
        }
        replies
    }
}
