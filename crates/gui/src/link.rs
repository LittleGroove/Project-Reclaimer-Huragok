//! The window's connection to the running service (04): the live feed (`service::feed`) on a thread of its own, and
//! each request on a thread of its own too, one JSON line each way, as the commands send them, so a request the
//! service answers late (an install, a look at GitHub, an address checked on every server) never holds another back.
//! Nothing here ever waits on the window, and the window never waits on the service: what comes in is picked up at
//! the next frame.
//!
//! [`Link`] is what the window needs of it, so the tests hand the window one of their own.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use service::DataFolder;
use service::feed::Update;
use service::ipc::{self, Reply, Request, Unanswered};

/// How the window stands with the service.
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
    /// It's a newer Huragok than this window reads (an update came while it was open): the window is opened again to
    /// read it (decided 22 December 2026).
    Older,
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
    /// How the window stands with it now.
    State(Connection),
}

/// What the window needs of its connection.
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
/// `ensure_running`): the window is handed it, as it lives in the program.
pub type Starter = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;
/// Wakes the window to draw what came in (egui's `request_repaint`).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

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
    wake: Wake,
}

/// How many servers a `[Server]` line said from the window is waited on for, at most (each round of 4 gets 20 s).
const SAY_SERVERS: usize = 64;

/// How long the feed waits before looking again for a service that isn't running.
const AGAIN: Duration = Duration::from_millis(750);

/// How long it waits before looking again at a Huragok newer than this window.
const OLDER_AGAIN: Duration = Duration::from_secs(10);

/// How long a request is waited on: a `[Server]` line every server's turn (D27), an install of Huragok's update as long
/// as `huragok update` waits for it (the download, then the hand-over), a restart now as long as its `dedicated check`
/// may take (answered with its outcome: decided 24 December 2026), anything else the commands' minute.
pub fn wait_for(request: &Request) -> Duration {
    match request {
        Request::Say { .. } => service::fleet::say_wait(SAY_SERVERS),
        Request::Update { install: true } => service::updates::INSTALL_WAIT,
        request if request.waits_for_check() => ipc::RESTART_WAIT,
        _ => ipc::ANSWER_WAIT,
    }
}

impl ServiceLink {
    /// Connects to the service for `data`: the feed on a thread of its own, from now on.
    pub fn new(data: DataFolder, starter: Starter, wake: Wake) -> ServiceLink {
        let (tx, incoming) = channel();
        let shared = Arc::new(Shared::default());
        {
            let (tx, data, wake, shared) = (tx.clone(), data.clone(), Arc::clone(&wake), Arc::clone(&shared));
            std::thread::Builder::new().name("huragok-feed".into()).spawn(move || feed(&data, &tx, &wake, &shared)).ok();
        }
        ServiceLink { incoming, tx, data, next: 0, shared, starter, wake }
    }
}

/// The feed's thread: watches the service, again whenever it's lost or the console chosen changes, each time from
/// the last event it has.
fn feed(data: &DataFolder, tx: &Sender<Incoming>, wake: &Wake, shared: &Shared) {
    let mut after: Option<i64> = None;
    // The Huragok `after` is about (its process): another's ids are its own, from below this one's after a database put
    // back on its copy (an update that didn't take), so the next watch asks from its newest, never this one's (G11)
    let mut service: Option<u32> = None;
    let mut said: Option<Connection> = None;
    let say = |state: Connection, said: &mut Option<Connection>| {
        if said.as_ref() != Some(&state) {
            *said = Some(state.clone());
            let _ = tx.send(Incoming::State(state));
            wake();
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
            if let Update::Snapshot { snapshot } = &update {
                if service.is_some_and(|pid| pid != snapshot.status.pid) {
                    after = None;
                }
                service = Some(snapshot.status.pid);
            }
            if let Update::Events { events } = &update
                && let Some(last) = events.iter().map(|event| event.id).max()
            {
                after = Some(after.map_or(last, |known| known.max(last)));
            }
            if tx.send(Incoming::Update(update)).is_err() {
                return false;
            }
            wake();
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
            Err(Unanswered::Older) => say(Connection::Older, &mut said),
            Ok(()) if up => say(Connection::Lost("Huragok closed the connection".into()), &mut said),
            Ok(()) => {}
        }
        // Looked at again soon, or at once when another console is chosen; a Huragok newer than this window, now and
        // then only (it may be put back, an update that didn't take)
        let again = if said == Some(Connection::Older) { OLDER_AGAIN } else { AGAIN };
        let started = std::time::Instant::now();
        while started.elapsed() < again && shared.generation.load(Ordering::SeqCst) == generation {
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
        // Each on a thread of its own: one the service answers late never holds the rest back (the audit of 7 December
        // 2026, G2: a slow install held every button and list behind it for up to a minute)
        let (tx, data, wake) = (self.tx.clone(), self.data.clone(), Arc::clone(&self.wake));
        let asked = std::thread::Builder::new().name("huragok-ask".into()).spawn(move || {
            let reply = ipc::ask(&data, &request, wait_for(&request)).map(Box::new).map_err(|unanswered| unanswered.to_string());
            let _ = tx.send(Incoming::Reply { ticket, reply });
            wake();
        });
        if asked.is_err() {
            let _ = self.tx.send(Incoming::Reply { ticket, reply: Err("the window couldn't send it (no thread to send it on)".into()) });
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
        let (tx, starter, wake) = (self.tx.clone(), Arc::clone(&self.starter), Arc::clone(&self.wake));
        let _ = tx.send(Incoming::State(Connection::Starting));
        std::thread::Builder::new()
            .name("huragok-start".into())
            .spawn(move || {
                if let Err(why) = starter() {
                    let _ = tx.send(Incoming::State(Connection::Lost(why)));
                }
                wake();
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
    fn an_install_waits_as_long_as_the_command_does_a_say_for_every_server_and_the_rest_a_minute() {
        assert_eq!(wait_for(&Request::Update { install: true }), service::updates::INSTALL_WAIT);
        assert!(service::updates::INSTALL_WAIT > ipc::ANSWER_WAIT);
        assert_eq!(wait_for(&Request::Update { install: false }), ipc::ANSWER_WAIT);
        let say = Request::Say { server: "all".into(), text: "hello".into(), by: String::new() };
        assert!(wait_for(&say) > ipc::ANSWER_WAIT);
        assert_eq!(wait_for(&Request::Status), ipc::ANSWER_WAIT);
        // A restart now is answered once its `dedicated check` is over (decided 24 December 2026): waited on that long
        let restart = |when| Request::Server { action: ipc::Action::Restart, server: "alpha".into(), when, immediate: true, reason: String::new() };
        assert_eq!(wait_for(&restart(ipc::When::Now)), ipc::RESTART_WAIT);
        assert_eq!(wait_for(&restart(ipc::When::AfterGame)), ipc::ANSWER_WAIT);
    }

    #[test]
    fn a_request_the_service_answers_late_never_holds_another_back() {
        use interprocess::local_socket::traits::tokio::Listener as _;
        // A service that answers the first request only after a while and the second at once: the second's answer comes
        // first. Before, one thread sent them in turn, so every click waited for the slow one (G2)
        let folder = std::env::temp_dir().join(format!("huragok-link-g2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let data = DataFolder::new(&folder);
        let served = data.clone();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (ready_tx, ready) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            runtime.block_on(async move {
                let listener = service::ipc::listen(&served).unwrap();
                ready_tx.send(()).unwrap();
                let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
                loop {
                    tokio::select! {
                        accepted = listener.accept() => {
                            let Ok(stream) = accepted else { continue };
                            tokio::spawn(async move {
                                let mut stream = tokio::io::BufReader::new(stream);
                                let Ok(request) = service::ipc::read_request(&mut stream).await else { return };
                                if matches!(request, Request::Watch { .. }) {
                                    return; // the link's own feed: let go
                                }
                                let slow = matches!(request, Request::Update { .. });
                                if slow {
                                    tokio::time::sleep(Duration::from_millis(1500)).await;
                                }
                                let _ = service::ipc::write_reply(&mut stream, &Reply::yes(if slow { "slow" } else { "quick" })).await;
                            });
                        }
                        () = tokio::time::sleep_until(deadline) => break,
                    }
                }
            });
        });
        ready.recv().unwrap();
        let starter: Starter = Arc::new(|| Ok(()));
        let mut link = ServiceLink::new(data, starter, Arc::new(|| {}));
        let slow = link.ask(Request::Update { install: false });
        std::thread::sleep(Duration::from_millis(100));
        let quick = link.ask(Request::Status);
        let mut order = Vec::new();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while order.len() < 2 && std::time::Instant::now() < until {
            for came in link.poll() {
                if let Incoming::Reply { ticket, .. } = came {
                    order.push(ticket);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(link);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(order, [quick, slow], "the quick one's answer came behind the slow one's");
    }
}
