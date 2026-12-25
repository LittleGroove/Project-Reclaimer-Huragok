//! The console's connection to the running service (04), the same local connection the window and the commands use:
//! the live feed (`service::feed`) on a thread of its own, and **each request on a thread of its own**, so no request
//! waits behind another (the window's G2: one slow answer held every button for a minute). Nothing here ever waits on
//! the screen, and the screen never waits on the service: what comes in is picked up at the next frame.
//!
//! [`Link`] is what the console needs of it, so the tests hand the console one of their own.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use service::DataFolder;
use service::feed::Update;
use service::ipc::{self, Reply, Request, Unanswered};

/// How the console stands with the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Reaching it.
    Connecting,
    /// Watching it.
    Up,
    /// It isn't running.
    NotRunning,
    /// Starting it.
    Starting,
    /// It was reached and went quiet or away (it may be closing), or couldn't be started: why.
    Lost(String),
}

/// What comes in from the service.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// A line of the feed.
    Update(Update),
    /// The answer to a request: its ticket, and the reply or why there's none.
    Reply {
        /// The ticket [`Link::ask`] gave.
        ticket: u64,
        /// The reply (boxed: a snapshot of every list can be big), or why there's none.
        reply: Result<Box<Reply>, String>,
    },
    /// How the console stands with it now.
    State(Connection),
}

/// What the console needs of its connection.
pub trait Link {
    /// Sends a request; its answer comes in later with the ticket this gives.
    fn ask(&mut self, request: Request) -> u64;
    /// What has come in since the last look.
    fn poll(&mut self) -> Vec<Incoming>;
    /// The server whose console comes with the feed (none: no console).
    fn watch_console(&mut self, server: Option<i64>);
    /// Starts the service (it isn't running): it comes up in the background, and the feed finds it.
    fn start_service(&mut self);
}

/// Starts the service for this data folder in the background and waits for it to answer (`huragok`'s
/// `ensure_running`): the console is handed it, as it lives in the program.
pub type Starter = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

#[derive(Default)]
struct Shared {
    console: Mutex<Option<i64>>,
    generation: AtomicU64,
    closing: AtomicBool,
}

/// The connection to the service for one data folder.
pub struct ServiceLink {
    incoming: Receiver<Incoming>,
    tx: Sender<Incoming>,
    data: DataFolder,
    next: u64,
    shared: Arc<Shared>,
    starter: Starter,
}

/// How many servers a `[Server]` line said from the console is waited on for, at most (each round of 4 gets 20 s).
const SAY_SERVERS: usize = 64;

/// How long the feed waits before looking again for a service that isn't running.
const AGAIN: Duration = Duration::from_millis(750);

/// How long a request is waited on: a `[Server]` line every server's turn (D27), a restart now as long as its
/// `dedicated check` may take (answered with its outcome: decided 24 December 2026), anything else the commands' minute.
pub fn wait_for(request: &Request) -> Duration {
    match request {
        Request::Say { .. } => service::fleet::say_wait(SAY_SERVERS),
        request if request.waits_for_check() => ipc::RESTART_WAIT,
        _ => ipc::ANSWER_WAIT,
    }
}

impl ServiceLink {
    /// Connects to the service for `data`: the feed on a thread of its own, from now on.
    pub fn new(data: DataFolder, starter: Starter) -> ServiceLink {
        let (tx, incoming) = channel();
        let shared = Arc::new(Shared::default());
        {
            let (tx, data, shared) = (tx.clone(), data.clone(), Arc::clone(&shared));
            std::thread::Builder::new().name("console-feed".into()).spawn(move || feed(&data, &tx, &shared)).ok();
        }
        ServiceLink { incoming, tx, data, next: 0, shared, starter }
    }
}

/// The feed's thread: watches the service, again whenever it's lost or the console chosen changes, each time from
/// the last event it has.
fn feed(data: &DataFolder, tx: &Sender<Incoming>, shared: &Shared) {
    let mut after: Option<i64> = None;
    let mut said: Option<Connection> = None;
    let say = |state: Connection, said: &mut Option<Connection>| {
        if said.as_ref() != Some(&state) {
            *said = Some(state.clone());
            let _ = tx.send(Incoming::State(state));
        }
    };
    while !shared.closing.load(Ordering::SeqCst) {
        let generation = shared.generation.load(Ordering::SeqCst);
        let console = *shared.console.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let request = Request::Watch { console: console.map(|id| id.to_string()), after };
        let mut up = false;
        let result = ipc::watch(data, &request, |update| {
            if !up {
                up = true;
                say(Connection::Up, &mut said);
            }
            if let Update::Events { events } = &update
                && let Some(last) = events.iter().map(|event| event.id).max()
            {
                after = Some(after.map_or(last, |known| known.max(last)));
            }
            if tx.send(Incoming::Update(update)).is_err() {
                return false;
            }
            !shared.closing.load(Ordering::SeqCst) && shared.generation.load(Ordering::SeqCst) == generation
        });
        if shared.closing.load(Ordering::SeqCst) {
            return;
        }
        if shared.generation.load(Ordering::SeqCst) != generation {
            continue; // another console chosen: watched again at once
        }
        match result {
            Err(Unanswered::NotRunning) => say(Connection::NotRunning, &mut said),
            Err(Unanswered::NoAnswer(why)) => say(Connection::Lost(why), &mut said),
            // A Huragok newer than this console reads (decided 22 December 2026, as the window says it)
            Err(Unanswered::Older) => say(Connection::Lost("this console is older than Huragok: open it again".into()), &mut said),
            Ok(()) if up => say(Connection::Lost("Huragok closed the connection".into()), &mut said),
            Ok(()) => {}
        }
        // Looked at again soon, or at once when another console is chosen
        let started = std::time::Instant::now();
        while started.elapsed() < AGAIN && shared.generation.load(Ordering::SeqCst) == generation {
            if shared.closing.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Link for ServiceLink {
    fn ask(&mut self, request: Request) -> u64 {
        self.next += 1;
        let ticket = self.next;
        let (tx, data) = (self.tx.clone(), self.data.clone());
        let asked = std::thread::Builder::new().name("console-ask".into()).spawn(move || {
            let wait = wait_for(&request);
            let reply = ipc::ask(&data, &request, wait).map(Box::new).map_err(|unanswered| unanswered.to_string());
            let _ = tx.send(Incoming::Reply { ticket, reply });
        });
        if asked.is_err() {
            let _ = self.tx.send(Incoming::Reply { ticket, reply: Err("the console couldn't send it (no thread to send it on)".into()) });
        }
        ticket
    }

    fn poll(&mut self) -> Vec<Incoming> {
        self.incoming.try_iter().collect()
    }

    fn watch_console(&mut self, server: Option<i64>) {
        let mut console = self.shared.console.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if *console != server {
            *console = server;
            self.shared.generation.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn start_service(&mut self) {
        let (tx, starter) = (self.tx.clone(), Arc::clone(&self.starter));
        let _ = tx.send(Incoming::State(Connection::Starting));
        std::thread::Builder::new()
            .name("console-start".into())
            .spawn(move || {
                if let Err(why) = starter() {
                    let _ = tx.send(Incoming::State(Connection::Lost(why)));
                }
            })
            .ok();
    }
}

impl Drop for ServiceLink {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_say_waits_for_every_servers_turn_and_the_rest_for_a_minute() {
        let say = Request::Say { server: "all".into(), text: "hi".into(), by: String::new() };
        assert!(wait_for(&say) > ipc::ANSWER_WAIT);
        assert_eq!(wait_for(&Request::Status), ipc::ANSWER_WAIT);
        // A restart now is answered once its `dedicated check` is over (decided 24 December 2026): waited on that long
        let restart = |when| Request::Server { action: ipc::Action::Restart, server: "alpha".into(), when, immediate: false, reason: String::new() };
        assert_eq!(wait_for(&restart(ipc::When::Now)), ipc::RESTART_WAIT);
        assert_eq!(wait_for(&restart(ipc::When::WhenEmpty)), ipc::ANSWER_WAIT);
    }

    #[test]
    fn with_nothing_running_the_feed_says_so_and_a_request_is_answered_with_why() {
        let folder = std::env::temp_dir().join(format!("console-link-{}", std::process::id()));
        let starter: Starter = Arc::new(|| Err("not in this test".into()));
        let mut link = ServiceLink::new(DataFolder::new(&folder), starter);
        let ticket = link.ask(Request::Status);
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let (mut state, mut reply) = (None, None);
        while (state.is_none() || reply.is_none()) && std::time::Instant::now() < deadline {
            for incoming in link.poll() {
                match incoming {
                    Incoming::State(now) => state = Some(now),
                    Incoming::Reply { ticket: t, reply: r } if t == ticket => reply = Some(r),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(state, Some(Connection::NotRunning));
        assert_eq!(reply.expect("answered").unwrap_err(), "Huragok isn't running");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
