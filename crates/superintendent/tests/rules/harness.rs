//! A server's manager, with a backend, a console and a port watch that do what they're told and answer at once, and
//! both clocks moved by hand. The Python version's `testkit/fleet.py`, without the event loop: time is a value.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use superintendent::jiff::civil::{Date, date};
use superintendent::jiff::tz::TimeZone;
use superintendent::jiff::{SignedDuration, Timestamp};
use superintendent::*;

/// 2027-01-15 08:00 UTC, as the Python tests' 1_800_000_000.
pub const START: i64 = 1_800_000_000;
pub const PORT: u16 = 49300;

/// Europe/London's rules, as a POSIX TZ string: no time zone database needed, on any OS.
pub fn london() -> TimeZone {
    TimeZone::posix("GMT0BST,M3.5.0/1,M10.5.0").expect("a TZ string")
}

/// The Python tests' `[restarts]`: warnings at 10, 5 and 2 s, backoff 5 then 60 s, FAULTED after 2 failures.
pub fn config() -> Config {
    Config {
        restarts: Restarts {
            warn_seconds: vec![10, 5, 2],
            backoff_seconds: vec![5, 60],
            max_failures: 2,
            good_run_seconds: 600,
            ready_seconds: 30,
            empty_seconds: 4,
            after_game_seconds: 3,
            ..Restarts::default()
        },
        game_port: PORT,
        rcon_port: PORT,
        ..Config::default()
    }
}

/// `day` at `hour:minute` on London's clock.
pub fn local(day: Date, hour: i8, minute: i8) -> Timestamp {
    london().to_timestamp(day.at(hour, minute, 0, 0)).expect("a time")
}

pub fn d(year: i16, month: i8, day: i8) -> Date {
    date(year, month, day)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launching {
    Starts,
    Fails(String),
    /// No answer: the test gives it.
    Holds,
}

/// How `state save` answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saving {
    /// On disk.
    Saves,
    /// Refused (or never sent).
    Refuses(String),
    /// Sent, no reply: it may have run.
    NoReply,
    /// No reply, then the server says it saved.
    SilentThenSaved,
    /// Left waiting.
    Holds,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobRuns {
    Says(String),
    Fails(String),
    Hangs,
    AddsItselfBack(String),
}

pub struct World {
    pub m: Manager,
    mono: i64,
    wall: Timestamp,
    pub zone: TimeZone,
    pub effects: Vec<Effect>,
    next_id: u64,
    next_pid: u32,
    /// What the port watch and supervision.json say when asked to look.
    pub ports: Ports,
    pub supervision: Supervision,
    pub answer_looks: bool,
    pub launching: Launching,
    pub stops_end_it: bool,
    pub kills_end_it: bool,
    pub quit_ends_it: bool,
    /// Console commands answer (`None`: they're left waiting).
    pub console_answers: Option<Result<(), String>>,
    /// `state save` answers so (`None`: as every console command does); a [`Saving::NoReply`] says it may have run.
    pub saving: Option<Saving>,
    /// `dedicated check` answers so (`None`: it's left running).
    pub checks: Option<Result<(), String>>,
    /// `dedicated check` was run, this many times.
    pub checked: usize,
    pub jobs: HashMap<String, JobRuns>,
    /// Jobs run, in order, with whether its process was up then.
    pub ran: Vec<(String, bool)>,
    /// Processes started.
    pub starts: Vec<u32>,
    /// The console's last lines, given with an exit.
    pub exit_lines: Vec<String>,
}

impl World {
    /// Booted, at the Python tests' moment, with nothing seen yet.
    pub fn booted(config: Config, kept: Kept) -> World {
        World::at(config, kept, Timestamp::from_second(START).expect("a time"), 1_000_000)
    }

    /// Booted at `wall` (and `mono` milliseconds on the monotonic clock: a new Huragok has a new origin).
    pub fn at(config: Config, kept: Kept, wall: Timestamp, mono: i64) -> World {
        let zone = london();
        let now = Now::new(Mono::from_millis(mono), wall, zone.clone());
        let (m, effects) = Manager::new(config, kept, &now);
        World {
            m,
            mono,
            wall,
            zone,
            effects,
            next_id: 0,
            next_pid: 4200,
            ports: Ports::default(),
            supervision: Supervision::default(),
            answer_looks: true,
            launching: Launching::Starts,
            stops_end_it: true,
            kills_end_it: true,
            quit_ends_it: true,
            console_answers: Some(Ok(())),
            saving: None,
            checks: Some(Ok(())),
            checked: 0,
            jobs: HashMap::new(),
            ran: Vec::new(),
            starts: Vec::new(),
            exit_lines: Vec::new(),
        }
    }

    /// The Python tests' world: booted, then its first tick, which starts it (`Booting`).
    pub fn new() -> World {
        let mut w = World::booted(config(), Kept::default());
        w.pass(0.0);
        w
    }

    /// Started and up: its console connected, `players` on.
    pub fn up(players: u32) -> World {
        let mut w = World::new();
        w.connect(players);
        assert_eq!(w.phase(), Phase::Running);
        w
    }

    /// Booted at `wall`, started and up.
    pub fn up_at(config: Config, wall: Timestamp, players: u32) -> World {
        let mut w = World::at(config, Kept::default(), wall, 1_000_000);
        w.pass(0.0);
        w.connect(players);
        assert_eq!(w.phase(), Phase::Running);
        w
    }

    pub fn now(&self) -> Now {
        Now::new(Mono::from_millis(self.mono), self.wall, self.zone.clone())
    }

    pub fn wall(&self) -> Timestamp {
        self.wall
    }

    pub fn phase(&self) -> Phase {
        self.m.phase()
    }

    // ---- time ------------------------------------------------------------------------------------------------------

    /// Both clocks on by `seconds`, without a tick.
    pub fn advance(&mut self, seconds: f64) {
        let ms = (seconds * 1000.0).round() as i64;
        self.mono += ms;
        self.wall += SignedDuration::from_millis(ms);
    }

    /// Both clocks on by `seconds`, then a tick.
    pub fn pass(&mut self, seconds: f64) -> Vec<Effect> {
        self.advance(seconds);
        self.feed(Input::Tick)
    }

    /// Both clocks on to `at`, then one tick (nothing happens in between).
    pub fn pass_until(&mut self, at: Timestamp) {
        let seconds = at.duration_since(self.wall).as_secs_f64();
        assert!(seconds >= 0.0, "time only goes forward here");
        self.pass(seconds);
    }

    /// The computer's clock is set: the wall clock moves, the monotonic one doesn't.
    pub fn set_clock(&mut self, seconds: i64) {
        self.wall += SignedDuration::from_secs(seconds);
    }

    // ---- what goes in ----------------------------------------------------------------------------------------------

    /// One input, then whatever the fakes answer to its effects, in order, until nothing is left to answer.
    pub fn feed(&mut self, input: Input) -> Vec<Effect> {
        let mut queue = VecDeque::from([input]);
        let mut all = Vec::new();
        while let Some(input) = queue.pop_front() {
            let effects = self.m.step(input, &self.now());
            for effect in &effects {
                queue.extend(self.answer(effect));
            }
            all.extend(effects);
        }
        self.effects.extend(all.iter().cloned());
        all
    }

    fn answer(&mut self, effect: &Effect) -> Vec<Input> {
        match effect {
            Effect::Launch => match self.launching.clone() {
                Launching::Starts => {
                    self.next_pid += 1;
                    self.starts.push(self.next_pid);
                    vec![Input::Launched(Process { pid: self.next_pid, started: self.wall, birth: None })]
                }
                Launching::Fails(why) => vec![Input::LaunchFailed(why)],
                Launching::Holds => vec![],
            },
            Effect::Stop if self.stops_end_it => self.ends(Exit::Code(0)),
            Effect::Kill if self.kills_end_it => self.ends(Exit::Code(1)),
            Effect::Look if self.answer_looks => {
                vec![Input::Ports(self.ports), Input::Supervision(self.supervision)]
            }
            Effect::Check { call } => {
                self.checked += 1;
                match self.checks.clone() {
                    Some(result) => vec![Input::Checked { call: *call, result: result.map(|()| String::new()) }],
                    None => vec![],
                }
            }
            Effect::Rcon { call, command: Command::SaveState { .. } } if self.saving.is_some() => {
                match self.saving.clone().expect("a way to answer") {
                    Saving::Saves => vec![Input::RconDone { call: *call, result: Ok("Saved the server's state in data/s/state.json.".into()) }],
                    Saving::Refuses(why) => vec![Input::RconDone { call: *call, result: Err(why) }],
                    Saving::NoReply => vec![Input::RconNoReply { call: *call, why: "no reply to 'state save' within 30 s".into() }],
                    Saving::SilentThenSaved => vec![Input::RconNoReply { call: *call, why: "no reply".into() }, Input::Saved],
                    Saving::Holds => vec![],
                }
            }
            Effect::Rcon { call, command } => {
                let Some(result) = self.console_answers.clone() else {
                    return vec![];
                };
                let mut answers = vec![Input::RconDone { call: *call, result: result.map(|()| format!("{} ok", command.line())) }];
                if matches!(command, Command::Quit { .. }) && self.quit_ends_it {
                    answers.extend(self.ends(Exit::Code(0)));
                }
                answers
            }
            Effect::RunJob { key } => {
                self.ran.push((key.clone(), self.m.process().is_some()));
                let done = |result| Input::JobDone { key: key.clone(), result };
                match self.jobs.get(key).cloned().unwrap_or(JobRuns::Says(String::new())) {
                    JobRuns::Says(text) => vec![done(Ok(text))],
                    JobRuns::Fails(error) => vec![done(Err(error))],
                    JobRuns::Hangs => vec![],
                    JobRuns::AddsItselfBack(label) => {
                        self.next_id += 1;
                        let again = Request::AddJob { key: key.clone(), label };
                        vec![Input::Request { id: self.next_id, request: again }, done(Ok(String::new()))]
                    }
                }
            }
            _ => vec![],
        }
    }

    /// Its process ends: its console drops as it goes.
    fn ends(&self, exit: Exit) -> Vec<Input> {
        let mut inputs = Vec::new();
        if *self.m.console() == Console::Connected {
            inputs.push(Input::Console(Console::Disconnected));
        }
        inputs.push(Input::Exited { exit: Some(exit), lines: self.exit_lines.clone() });
        inputs
    }

    /// It died on its own.
    pub fn crash(&mut self, exit: Option<Exit>) -> Vec<Effect> {
        if *self.m.console() == Console::Connected {
            self.feed(Input::Console(Console::Disconnected));
        }
        self.feed(Input::Exited { exit, lines: self.exit_lines.clone() })
    }

    /// Its console signs in, and its players are read.
    pub fn connect(&mut self, players: u32) {
        self.feed(Input::Console(Console::Connected));
        self.feed(Input::Players(players));
    }

    pub fn players(&mut self, players: u32) {
        self.feed(Input::Players(players));
    }

    pub fn game(&mut self, phase: GamePhase, map: &str, mode: &str) {
        self.feed(Input::Game(Game::new(phase, map, mode)));
    }

    /// Something else on this PC: the port watch's next look says so.
    pub fn set_ports(&mut self, ports: Ports) {
        self.ports = ports;
        self.feed(Input::Ports(ports));
    }

    pub fn set_supervision(&mut self, supervision: Supervision) {
        self.supervision = supervision;
        self.feed(Input::Supervision(supervision));
    }

    /// status.json read: written `age` seconds ago.
    pub fn status(&mut self, age: u64) {
        self.feed(Input::Status { age: Duration::from_secs(age) });
    }

    pub fn ask(&mut self, request: Request) -> Answer {
        self.next_id += 1;
        let id = self.next_id;
        let effects = self.feed(Input::Request { id, request });
        effects
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Answer { id: answered, answer } if answered == id => Some(answer),
                _ => None,
            })
            .expect("an answer")
    }

    /// A request that may be answered later (a restart now waiting for its check): its number, and its answer if it
    /// came at once.
    pub fn ask_later(&mut self, request: Request) -> (u64, Option<Answer>) {
        self.next_id += 1;
        let id = self.next_id;
        self.feed(Input::Request { id, request });
        (id, self.answers_to(id).pop())
    }

    /// Every answer given to request `id`, so far.
    pub fn answers_to(&self, id: u64) -> Vec<Answer> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Answer { id: answered, answer } if *answered == id => Some(answer.clone()),
                _ => None,
            })
            .collect()
    }

    /// The last `dedicated check` asked for: its call, to answer it by hand (with `checks` left at `None`).
    pub fn check_call(&self) -> Call {
        self.effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Check { call } => Some(*call),
                _ => None,
            })
            .expect("a check asked for")
    }

    pub fn start(&mut self) -> Answer {
        self.ask(Request::Start)
    }

    /// A person's stop, as the window's X.
    pub fn stop(&mut self) -> Answer {
        self.ask(Request::Stop { immediate: false, reason: String::new(), manual: true, by: String::new() })
    }

    pub fn stop_now(&mut self, reason: &str) -> Answer {
        self.ask(Request::Stop { immediate: true, reason: reason.into(), manual: true, by: String::new() })
    }

    pub fn restart(&mut self, restart: Restart) -> Answer {
        self.ask(Request::Restart(restart))
    }

    pub fn cancel(&mut self) -> Answer {
        self.ask(Request::Cancel)
    }

    pub fn add_job(&mut self, key: &str, label: &str, runs: JobRuns) {
        self.jobs.insert(key.into(), runs);
        assert!(self.ask(Request::AddJob { key: key.into(), label: label.into() }).ok);
    }

    pub fn flag(&mut self, who: &str, text: Option<&str>) {
        self.feed(Input::Flag { who: who.into(), text: text.map(str::to_string) });
    }

    // ---- what came out ---------------------------------------------------------------------------------------------

    pub fn count(&self, wanted: &Effect) -> usize {
        self.effects.iter().filter(|effect| *effect == wanted).count()
    }

    pub fn stops(&self) -> usize {
        self.count(&Effect::Stop)
    }

    pub fn kills(&self) -> usize {
        self.count(&Effect::Kill)
    }

    /// What players were told, in order.
    pub fn says(&self) -> Vec<String> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Rcon { command: Command::Say(text), .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Every console line sent, as typed.
    pub fn sent(&self) -> Vec<String> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Rcon { command, .. } => Some(command.line()),
                _ => None,
            })
            .collect()
    }

    pub fn events(&self) -> Vec<Event> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Event(event) => Some(event.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Event(event) => Some(event.name()),
                _ => None,
            })
            .collect()
    }

    pub fn saw(&self, name: &str) -> bool {
        self.names().contains(&name)
    }

    pub fn times(&self, name: &str) -> usize {
        self.names().iter().filter(|n| **n == name).count()
    }

    /// The log, Info and up, a line each.
    pub fn log(&self) -> String {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Log { level, text } if *level >= Level::Info => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn logged(&self, text: &str) -> usize {
        self.log().lines().filter(|line| line.contains(text)).count()
    }

    pub fn history(&self) -> Vec<(History, String)> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Remember { kind, text } => Some((*kind, text.clone())),
                _ => None,
            })
            .collect()
    }

    /// The `server_state` row as last written.
    pub fn saved(&self) -> Record {
        self.effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Save(record) => Some(record.clone()),
                _ => None,
            })
            .expect("a save")
    }

    pub fn status_line(&self) -> String {
        self.m.status(&self.now())
    }

    pub fn detail(&self) -> String {
        self.m.detail(&self.now())
    }
}

/// A restart now that a part asks for: counted among the automatic restarts.
pub fn automatic(reason: &str) -> Restart {
    Restart { reason: reason.into(), manual: false, ..Restart::default() }
}

/// A restart after the game that a part asks for.
pub fn after_game(reason: &str) -> Restart {
    Restart { when: When::AfterGame, ..automatic(reason) }
}

/// Automatic restarts counted `seconds` ago each.
pub fn restarts_ago(seconds: &[i64]) -> Vec<Timestamp> {
    seconds.iter().map(|ago| Timestamp::from_second(START - ago).expect("a time")).collect()
}
