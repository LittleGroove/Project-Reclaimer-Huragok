//! Time as a value, players as numbers, and a real Superintendent's manager for the tests that need one. The Python
//! tests' `NOW = 1_800_000_000` is the wall clock here; the monotonic clock reads [`NOW`] seconds at that moment.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::time::Duration;

use superintendent::jiff::tz::TimeZone;
use superintendent::jiff::{SignedDuration, Timestamp};
use superintendent::{
    Config, Console, Effect as SuptEffect, Event as SuptEvent, Input, Kept, Manager, Mono, Now, Phase, Process,
    Request, Restarts,
};
use watchdog::*;

/// 2027-01-15 08:00 UTC, as the Python tests' 1_800_000_000.
pub const START: i64 = 1_800_000_000;
/// The monotonic clock at the Python tests' NOW, in seconds.
pub const NOW: f64 = 10_000.0;

/// `seconds` on the monotonic clock.
pub fn t(seconds: f64) -> Mono {
    Mono::from_millis((seconds * 1000.0).round() as i64)
}

/// `ago` seconds before NOW.
pub fn ago(seconds: f64) -> Mono {
    t(NOW - seconds)
}

/// The moment `seconds` on the monotonic clock, with the wall clock in step.
pub fn at(seconds: f64) -> Now {
    let wall = Timestamp::from_second(START).expect("a time") + SignedDuration::from_secs_f64(seconds - NOW);
    Now::new(t(seconds), wall, TimeZone::UTC)
}

/// NOW.
pub fn now() -> Now {
    at(NOW)
}

/// A player's ID (0.9) or network key (0.10): 64 hex digits.
pub fn pid(n: u32) -> String {
    format!("{n:064x}")
}

/// 0.9's "P<n> connected from …".
pub fn connection(n: u32) -> Heard {
    Heard::Connected { id: pid(n), address: String::new() }
}

/// The console's join event.
pub fn admitted(n: u32) -> Heard {
    Heard::Admitted { number: Some(n), id: pid(n) }
}

/// The console's leave event.
pub fn left(n: u32) -> Heard {
    Heard::Left { number: Some(n), id: pid(n) }
}

/// A watchdog with these settings, made at NOW minus an hour.
pub fn dog(settings: Settings) -> Watchdog {
    Watchdog::new(settings, &at(NOW - 3600.0))
}

/// A watchdog with the defaults.
pub fn default_dog() -> Watchdog {
    dog(Settings::default())
}

pub fn feed(dog: &mut Watchdog, heard: impl IntoIterator<Item = (Heard, Mono)>) -> Vec<Effect> {
    heard.into_iter().flat_map(|(h, at)| dog.hear(h, at)).collect()
}

/// A connected console, with room for `max` and nobody on.
pub fn connected(max: u32) -> Picture {
    Picture { connected: true, players_known: true, max_players: Some(max), ..Picture::default() }
}

/// These players on, as the console's list has them.
pub fn on_server(picture: &mut Picture, numbers: impl IntoIterator<Item = u32>) {
    picture.players = numbers.into_iter().map(|n| Seat::new(n, &pid(n))).collect();
}

pub fn cases(found: &[(Case, String)]) -> Vec<Case> {
    found.iter().map(|(c, _)| *c).collect()
}

pub fn finds(dog: &Watchdog, server: &Server, now: &Now, case: Case) -> bool {
    dog.findings(server, now).iter().any(|(c, _)| *c == case)
}

pub fn seen(dog: &Watchdog, server: &Server, now: &Now, case: Case) -> String {
    dog.findings(server, now).into_iter().find(|(c, _)| *c == case).map(|(_, s)| s).unwrap_or_default()
}

pub fn restarts(effects: &[Effect]) -> Vec<Restart> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Restart(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

pub use superintendent::Restart;

pub fn logs(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Log { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

pub fn events(effects: &[Effect]) -> Vec<Event> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Event(event) => Some(event.clone()),
            _ => None,
        })
        .collect()
}

/// (when, countdown, reason) of a restart, as the Python tests' recorder kept them.
pub fn asked(restart: &Restart) -> (superintendent::When, Option<u64>, &str) {
    (restart.when, restart.countdown, restart.reason.as_str())
}

// ---- a real manager ------------------------------------------------------------------------------------------------

/// A server's manager with a backend that starts and stops at once, a console that signs in as soon as the server
/// has started, and the watchdog and keepalive wired to it as the service will: their restarts go in as requests,
/// the manager's events come back to them.
pub struct Fleet {
    pub m: Manager,
    pub dog: Watchdog,
    pub keepalive: Keepalive,
    pub mono: f64,
    pub starts: u32,
    pub players: u32,
    pub supt_events: Vec<SuptEvent>,
    pub effects: Vec<Effect>,
    pub answers: Vec<superintendent::Answer>,
    next_id: u64,
}

impl Fleet {
    pub fn up(settings: Settings) -> Fleet {
        let config = Config {
            restarts: Restarts { warn_seconds: vec![10, 5, 2], max_failures: 3, ..Restarts::default() },
            game_port: 49300,
            rcon_port: 49300,
            ..Config::default()
        };
        let start = at(NOW);
        let (m, _) = Manager::new(config, Kept::default(), &start);
        let mut fleet = Fleet {
            m,
            dog: Watchdog::new(settings, &start),
            keepalive: Keepalive::new(KeepaliveSettings::default()),
            mono: NOW,
            starts: 0,
            players: 0,
            supt_events: Vec::new(),
            effects: Vec::new(),
            answers: Vec::new(),
            next_id: 0,
        };
        fleet.feed(Input::Tick);
        assert_eq!(fleet.m.phase(), Phase::Running, "started and up");
        fleet
    }

    pub fn now(&self) -> Now {
        at(self.mono)
    }

    /// Both clocks on by `seconds`, a tick each second of it.
    pub fn pass(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.mono += 1.0;
            self.feed(Input::Tick);
        }
    }

    pub fn server(&self, picture: Picture) -> Server {
        Server::of(&self.m, &self.now(), picture, None)
    }

    /// What the watchdog hears now.
    pub fn hear(&mut self, heard: Heard) {
        let at = self.now().mono;
        let effects = self.dog.hear(heard, at);
        self.apply(effects);
    }

    /// The watchdog's minute.
    pub fn minute(&mut self, picture: Picture) {
        let server = self.server(picture);
        let effects = self.dog.minute(&server, &self.now());
        self.apply(effects);
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match &effect {
                Effect::Restart(restart) => {
                    self.next_id += 1;
                    let id = self.next_id;
                    self.feed(Input::Request { id, request: Request::Restart(restart.clone()) });
                }
                Effect::Judge => {
                    let server = self.server(connected(16));
                    let more = self.dog.judge(&server, &self.now());
                    self.effects.push(effect);
                    self.apply(more);
                    continue;
                }
                _ => {}
            }
            self.effects.push(effect);
        }
    }

    pub fn feed(&mut self, input: Input) {
        let mut queue = VecDeque::from([input]);
        while let Some(input) = queue.pop_front() {
            let now = self.now();
            for effect in self.m.step(input, &now) {
                match effect {
                    SuptEffect::Launch => {
                        self.starts += 1;
                        queue.push_back(Input::Launched(Process { pid: 4200 + self.starts, started: now.wall, birth: None }));
                        queue.push_back(Input::Console(Console::Connected));
                        queue.push_back(Input::Players(self.players));
                    }
                    SuptEffect::Stop | SuptEffect::Kill => {
                        queue.push_back(Input::Console(Console::Disconnected));
                        queue.push_back(Input::Exited { exit: None, lines: Vec::new() });
                    }
                    SuptEffect::Look => {
                        queue.push_back(Input::Ports(superintendent::Ports::default()));
                        queue.push_back(Input::Supervision(superintendent::Supervision::default()));
                    }
                    SuptEffect::Rcon { call, command } => {
                        queue.push_back(Input::RconDone { call, result: Ok(command.line()) });
                    }
                    // A restart's settings check (D41): its file is fine
                    SuptEffect::Check { call } => queue.push_back(Input::Checked { call, result: Ok(String::new()) }),
                    SuptEffect::Event(event) => {
                        self.dog.hear_superintendent(&event);
                        self.supt_events.push(event);
                    }
                    SuptEffect::Answer { answer, .. } => self.answers.push(answer),
                    _ => {}
                }
            }
        }
    }

    pub fn status_age(&self) -> Option<Duration> {
        None
    }
}
