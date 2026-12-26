//! `huragok service`: the background process (04), in this order (the Python version's `huragok.py`): the data
//! folder's lock (one Huragok per data folder), the database, the settings, the local connection, then the fleet,
//! which picks up the servers still running and starts the rest as their records say. It runs until `huragok stop`
//! (or the OS's stop: Ctrl+C in a terminal, SIGTERM), which leaves every server running (A1). The OS starts it again
//! after a crash (A3): there's no start loop here.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Weak};
use std::time::Duration;

use interprocess::local_socket::tokio::Listener;
use interprocess::local_socket::traits::tokio::Listener as _;
use tokio::io::{AsyncReadExt, BufReader};

use crate::fleet::Fleet;
use crate::ipc::{self, Reply, Request};
use crate::keeper;
use crate::lock::{self, Refused};
use crate::places::{self, DataFolder};
use crate::say::Out;
use crate::settings::{HURAGOK, Settings};
use crate::store::Store;
use crate::unit::Msg;

/// How long a connection has to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// Longer than this from the stop to the data folder let go is said in the startup log, with each step's time; a step
/// of the close running longer than this is said as it runs (`closing`).
const CLOSE_SLOW: Duration = Duration::from_secs(3);
/// The longest a close waits, the data folder already let go, for the answers it gave to be written ([`answered`]).
const ANSWERS_WAIT: Duration = Duration::from_secs(3);

/// How the service is run.
#[derive(Clone, Debug)]
pub struct Options {
    /// The data folder (the database and the lock): D11's default unless given.
    pub data: PathBuf,
    /// The servers folder, over the `servers_folder` setting (for tests and test installs); not stored.
    pub servers: Option<PathBuf>,
    /// Lines go onto the terminal too (run in the foreground).
    pub echo: bool,
    /// Started by its entry (D14): it doesn't come back behind the host's back once they've stopped it, until the
    /// computer next starts (a start the host asks for through the entry clears their stop first).
    pub autostarted: bool,
    /// Keeping itself well (D19, `keeper`): a panic or its loop stuck starts it afresh. None: not kept (tests).
    pub keeper: Option<crate::keeper::Keeper>,
    /// A fresh copy started in place of this process (its number, and its birth when it said it): it waits for it to
    /// end, however long, then for the data folder up to the keeper's `lock_wait` ([`keeper::take_lock_waiting`]);
    /// still held then, a failed start, said.
    pub after: Option<keeper::Before>,
    /// Where Huragok's updates come from and what they replace (D25). None: it never asks GitHub (tests).
    pub updates: Option<crate::updates::Setup>,
}

/// Why the service didn't run.
#[derive(Debug)]
pub enum Failure {
    /// Another Huragok runs for this data folder.
    AlreadyRunning,
    /// Something it can't run without, in the host's words (also in the startup log).
    Fatal(String),
    /// Started by its entry on its own (at a sign-in), after the host stopped Huragok: their stop holds. The window, a
    /// command or `huragok service` start it at any time.
    LeftStopped,
    /// The servers are the Python Huragok's (D25, `handover`): a takeover stopped half way, given back with
    /// `huragok takeover --undo`, or the Python Huragok running again. Why, in the host's words.
    Python(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::AlreadyRunning => f.write_str("Huragok is already running for this data folder"),
            Failure::Fatal(why) => f.write_str(why),
            Failure::LeftStopped => f.write_str(
                "the host stopped Huragok, so it doesn't come back on its own; the window or `huragok` start it at any time",
            ),
            Failure::Python(why) => f.write_str(why),
        }
    }
}

fn fatal(data: &DataFolder, why: String) -> Failure {
    data.note_startup(&format!("HRGK {why}"));
    Failure::Fatal(why)
}

/// Runs the service until it's told to stop.
pub fn run(options: Options) -> Result<(), Failure> {
    let data = DataFolder::new(&options.data);
    std::fs::create_dir_all(data.root())
        .map_err(|error| Failure::Fatal(format!("couldn't make the data folder {}: {error}", data.root().display())))?;
    let data = DataFolder::new(&options.data); // made: now its plain name is the one every command uses
    let closing = keeper::Closing::default();
    if let Some(keeper) = &options.keeper {
        keeper::on_panic(&data, keeper, &closing);
    }
    let most = options.keeper.as_ref().map_or(keeper::LOCK_WAIT, |keeper| keeper.lock_wait);
    let taken = match options.after {
        Some(before) => keeper::take_lock_waiting(&data, before, most),
        None => lock::take(&data),
    };
    let lock = match (taken, options.after) {
        (Ok(lock), _) => lock,
        // A fresh copy that waited its time out once the one before it had gone: said, and a failed start, never the
        // quiet "already running" a start by the system ends with (it ended unsaid, and Huragok was down: K1)
        (Err(Refused::Held), Some(keeper::Before { pid: before, .. })) => {
            let why = format!(
                "the data folder is still held {} s after process {before}, the Huragok this copy was started in place \
                 of, ended (another Huragok, or something one left running, has it): `huragok status` says whether \
                 Huragok runs, and the window or `huragok` start it",
                most.as_secs()
            );
            data.note_startup(&format!("HRGK not started: {why}"));
            return Err(Failure::Fatal(why));
        }
        (Err(Refused::Held), None) => return Err(Failure::AlreadyRunning),
        (Err(Refused::Io(error)), _) => return Err(fatal(&data, format!("couldn't take the data folder's lock: {error}"))),
    };
    // A takeover from the Python version stopped half way (D25): not even the database is opened (the export goes there)
    if let Err(why) = crate::handover::journal_allows(&data) {
        data.note_startup(&format!("HRGK not started: {why}"));
        return Err(Failure::Python(why));
    }
    let mut store = Store::open(&data, options.echo)
        .map_err(|error| fatal(&data, format!("couldn't open the database {}: {error}", data.database().display())))?;
    if options.autostarted && stopped_by_host(store.stopped_by_host(), store.stopped_by_host_boot(), this_boot()) {
        data.note_startup("HRGK not started on its own: the host stopped Huragok (the window or `huragok` start it at any time)");
        return Err(Failure::LeftStopped);
    }
    // Never two Huragoks on the same servers (D25): the Python version's, mid-takeover or given back, holds them
    let now = jiff::Timestamp::now().as_second();
    match crate::handover::may_run(&data, store.conn(), env!("CARGO_PKG_VERSION"), now) {
        Ok(None) => {}
        Ok(Some(line)) => {
            data.note_startup(&format!("HRGK {line}"));
            let row = crate::store::EventRow { time: now, part: "HRGK", level: "warning", server: None, kind: "takeover.marker".into(), text: line, data: None };
            store.event(&row, "");
        }
        Err(why) => {
            data.note_startup(&format!("HRGK not started: {why}"));
            return Err(Failure::Python(why));
        }
    }
    store.set_stopped_by_host(None); // any start the host makes, or the first since the computer started
    let settings = Settings::from_rows(&store.settings(HURAGOK));
    // A relative setting is inside the portable folder the data folder is in (`places::servers_of`)
    let setting = settings.servers_folder.as_deref().map(|folder| places::servers_of(data.root(), folder));
    let servers_folder = match options.servers.clone().or(setting) {
        Some(folder) => folder,
        None => {
            let folder = places::default_servers();
            let _ = std::fs::create_dir_all(&folder); // the default is Huragok's own to make
            folder
        }
    };
    let servers_folder = places::plain(&servers_folder);
    // Never beside a Python Huragok running on these same servers (D25): `huragok takeover` takes them over from it
    if let Some((python, pid)) = crate::handover::python_on(&servers_folder) {
        let why = format!(
            "the Python Huragok in {} runs these servers (process {pid}), and two Huragoks must never look after the same \
             servers: `huragok takeover \"{}\"` takes them over from it",
            python.display(),
            python.display()
        );
        data.note_startup(&format!("HRGK not started: {why}"));
        return Err(Failure::Python(why));
    }
    // Never two Huragoks on the same servers (portable copies side by side, each an instance of its own): the servers
    // folder is claimed by one, and a stale claim (its Huragok gone, or naming other servers now) is taken back
    match crate::claim::take(&servers_folder, &data, env!("CARGO_PKG_VERSION"), now) {
        Ok(None) => {}
        Ok(Some(line)) => {
            data.note_startup(&format!("HRGK {line}"));
            let row = crate::store::EventRow { time: now, part: "HRGK", level: "info", server: None, kind: "claim".into(), text: line, data: None };
            store.event(&row, "");
        }
        Err(why) => return Err(fatal(&data, why)),
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("huragok-io")
        .enable_all()
        .build()
        .map_err(|error| fatal(&data, format!("couldn't start its runtime: {error}")))?;
    let listener = runtime
        .block_on(async { ipc::listen(&data) })
        .map_err(|error| fatal(&data, format!("couldn't open the local connection {}: {error}", data.connection())))?;
    let backend = process::Backend::new().map_err(|error| fatal(&data, format!("couldn't find its own program: {error}")))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let answering = Arc::new(());
    let serving = runtime.spawn(serve(listener, tx.clone(), Arc::downgrade(&answering)));
    runtime.spawn(signals(tx.clone()));
    let out = Out { echo: options.echo };
    let data_for_keeper = data.clone();
    let mut fleet =
        Fleet::new(data, servers_folder, settings, store, Arc::new(backend), runtime.handle().clone(), (tx, rx), out);
    if let Some(setup) = options.updates.clone() {
        fleet.updates_with(setup);
    }
    let trace = crate::closing::Trace::said_in(&data_for_keeper, CLOSE_SLOW);
    fleet.closing_with(closing.clone(), trace.clone());
    if let Some(keeper) = &options.keeper {
        fleet.busy_with(keeper.busy.clone());
    }
    // A Mac kept awake while Huragok runs (only the service, only on a Mac: decided 26 December 2026)
    if let Some(awake) = process::awake::KeepAwake::for_this_system() {
        fleet.keep_awake_with(awake);
    }
    fleet.boot();
    if let Some(keeper) = &options.keeper
        && let Err(error) = keeper::watch(&data_for_keeper, keeper, &closing)
    {
        data_for_keeper.note_startup(&format!("HRGK couldn't start watching its own health: {error}"));
    }
    fleet.run();
    closing.now(); // stopping: nothing starts afresh from here (said already if the stop came as a request)
    trace.begin(); // begun already if the stop came as a request or the system's
    // Closed in an order that waits on nothing: the local connection first (nobody reaches a Huragok that's going),
    // the fleet, then the database, then the lock (a new Huragok may start at once), and the runtime's own work last,
    // which the lock never waits for. Each a step of the trace, so a slow one is said as it runs
    let handover = fleet.take_handover();
    trace.step("closing the local connection");
    serving.abort();
    let _ = runtime.block_on(serving);
    trace.step("letting go of the servers' watch, Vergil, the bot and the stats relays");
    let store = fleet.into_store();
    // Its write-ahead log left for the next opening (`db::Db::open_unfolded`): folding it in first would sync the disk, which
    // under heavy writing has taken a minute (WSL, 4 December 2026) with the data folder held all the while
    trace.step("closing the database");
    drop(store);
    trace.step("letting go of the data folder");
    drop(lock);
    let ended = trace.end();
    if ended.total > CLOSE_SLOW {
        data_for_keeper.note_startup(&format!("HRGK slow to close: {:.1} s from the stop to the data folder let go: {ended}", ended.total.as_secs_f64()));
    }
    runtime.block_on(answered(&answering, ANSWERS_WAIT));
    runtime.shutdown_timeout(Duration::from_secs(5));
    if let Some(handover) = handover {
        // Closed for an update (D25): the new version started fresh and watched until it has proven itself, or put
        // back and this one started again
        crate::updates::hand_over(&data_for_keeper, &handover);
    }
    Ok(())
}

/// One start of the computer, as read at a moment: when it started (seconds since 1970, by the clock now) and how long
/// it had been up (seconds, which never goes back within one start).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boot {
    /// When it started, by the clock as read.
    pub at: i64,
    /// How long it had been up.
    pub up: i64,
}

/// How far two readings of one start's time may differ (the clock set right since, the reading's own second).
pub const BOOT_SLACK: i64 = 60;

/// This start of the computer, as read now (`None` when it can't be read).
pub fn this_boot() -> Option<Boot> {
    let at = sysinfo::System::boot_time().ok().and_then(|booted| i64::try_from(booted).ok()).filter(|at| *at > 0)?;
    let up = sysinfo::System::uptime().ok().and_then(|up| i64::try_from(up).ok())?;
    Some(Boot { at, up })
}

/// Whether a start by its entry on its own stays stopped: the host stopped Huragok (`huragok stop`, the window's Stop
/// Huragok) at `stopped`, in the start of the computer `stopped_in` (read as it stopped), and the computer hasn't
/// started since (`now`). That's a login entry at a later sign-in, or systemd's user manager starting again: nothing
/// brings Huragok back behind the host's back (D19). The host's own start through the entry clears the stop first; a
/// start at boot is always a start. It's the same start when it has been up at least as long as at the stop and its
/// start time reads the same: comparing the stop's wall time with the boot's, a boot whose clock read behind the stop
/// (a slow clock before time sync) was taken for the same start, and Huragok stayed down at boot (audit 2026-12-07,
/// B10). A stop from before the start was noted with it is judged by the wall times, as before.
pub fn stopped_by_host(stopped: Option<i64>, stopped_in: Option<Boot>, now: Option<Boot>) -> bool {
    let (Some(stopped), Some(now)) = (stopped, now) else { return false };
    match stopped_in {
        Some(then) => now.up >= then.up && (now.at - then.at).abs() <= BOOT_SLACK,
        None => stopped >= now.at,
    }
}

/// Answers the local connection: each connection one request.
async fn serve(listener: Listener, tx: Sender<Msg>, answering: Weak<()>) {
    loop {
        match listener.accept().await {
            Ok(stream) => {
                let (tx, answering) = (tx.clone(), answering.clone());
                tokio::spawn(async move { connection(BufReader::new(stream), tx, answering).await });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Waits, at most `longest`, for every request handed to the fleet to have its answer written: each connection holds
/// `answering` from just before handing its request over until then ([`connection`]). The fleet is gone by now, so one
/// it never answered ends at once. Without the wait, the runtime's shutdown dropped an answer given just before a close
/// (an update's "Installed Huragok …") before it was written, and the command read nothing: "it closed the connection"
/// (`huragok update` on GitHub's Windows builder, 26 December 2026). A pipe's flush on Windows waits for the command
/// to read it, so there it's read, too.
async fn answered(answering: &Arc<()>, longest: Duration) {
    let until = tokio::time::Instant::now() + longest;
    while Arc::strong_count(answering) > 1 && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn connection(mut stream: BufReader<interprocess::local_socket::tokio::Stream>, tx: Sender<Msg>, answering: Weak<()>) {
    let request = match tokio::time::timeout(REQUEST_WAIT, ipc::read_request(&mut stream)).await {
        Ok(Ok(request)) => request,
        Ok(Err(why)) => {
            let _ = ipc::write_reply(&mut stream, &Reply::no(why)).await;
            return;
        }
        Err(_) => return,
    };
    if let Request::Watch { console, after } = request {
        watch(stream, tx, console, after).await;
        return;
    }
    // Held from before the request is handed over until its answer is written, so a close waits for it ([`answered`])
    let _answering = answering.upgrade();
    let (reply, answer) = tokio::sync::oneshot::channel();
    let msg = match request {
        Request::Stop => Msg::Close { reply: Some(reply) },
        request => Msg::Ask { request, reply },
    };
    if tx.send(msg).is_err() {
        let _ = ipc::write_reply(&mut stream, &Reply::no("Huragok is closing")).await;
        return;
    }
    // The answer, unless the command goes first: then nobody waits, and the request is dropped, never acted on late
    let mut probe = [0u8; 1];
    let reply = tokio::select! {
        reply = answer => reply.ok(),
        _ = stream.read(&mut probe) => None,
    };
    if let Some(reply) = reply {
        let _ = ipc::write_reply(&mut stream, &reply).await;
    }
}

/// A window watching (`feed`): its updates written as they come, until it closes the connection or the fleet lets it
/// go (closing, or it fell too far behind: it connects again).
async fn watch(
    mut stream: BufReader<interprocess::local_socket::tokio::Stream>,
    tx: Sender<Msg>,
    console: Option<String>,
    after: Option<i64>,
) {
    use tokio::io::AsyncWriteExt;
    let (queue, mut updates) = tokio::sync::mpsc::channel(crate::feed::QUEUE);
    if tx.send(Msg::Watch { console, after, queue }).is_err() {
        let _ = ipc::write_reply(&mut stream, &Reply::no("Huragok is closing")).await;
        return;
    }
    let mut probe = [0u8; 1];
    loop {
        tokio::select! {
            update = updates.recv() => {
                let Some(line) = update else { return };
                if stream.get_mut().write_all(line.as_bytes()).await.is_err() || stream.get_mut().flush().await.is_err() {
                    return;
                }
            }
            read = stream.read(&mut probe) => {
                if !matches!(read, Ok(n) if n > 0) {
                    return; // the window closed
                }
            }
        }
    }
}

/// The OS's stop: Ctrl+C in a terminal, closing its window, SIGTERM (systemd's stop). Huragok closes and its servers
/// keep running. A hang-up (the terminal it was started from closing) doesn't stop it.
async fn signals(tx: Sender<Msg>) {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut terminate), Ok(mut interrupt), Ok(mut hangup)) =
            (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup()))
        else {
            return;
        };
        loop {
            tokio::select! {
                _ = terminate.recv() => { let _ = tx.send(Msg::Close { reply: None }); }
                _ = interrupt.recv() => { let _ = tx.send(Msg::Close { reply: None }); }
                _ = hangup.recv() => {}
            }
        }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
        let (Ok(mut c), Ok(mut brk), Ok(mut close)) = (ctrl_c(), ctrl_break(), ctrl_close()) else { return };
        loop {
            tokio::select! {
                _ = c.recv() => {}
                _ = brk.recv() => {}
                _ = close.recv() => {}
            }
            let _ = tx.send(Msg::Close { reply: None });
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = tx;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hosts_stop_holds_for_a_start_by_the_system_until_the_computer_starts_again() {
        let booted = 1_800_000_000;
        let read = |up: i64| Some(Boot { at: booted, up });
        // A stop from before its start was noted: by the wall times
        assert!(stopped_by_host(Some(booted + 60), None, read(600)), "stopped since the computer started: stays stopped");
        assert!(!stopped_by_host(Some(booted - 60), None, read(600)), "stopped before it started: starts");
        assert!(!stopped_by_host(None, read(60), read(600)), "never stopped by the host");
        assert!(!stopped_by_host(Some(booted + 60), read(60), None), "a start it couldn't read never holds Huragok down");
        // The same start of the computer: up longer since, its start read the same (or near, the clock set right)
        assert!(stopped_by_host(Some(booted + 60), read(60), read(3_600)), "a sign-in later: stays stopped");
        let set_right = Some(Boot { at: booted + 20, up: 3_600 });
        assert!(stopped_by_host(Some(booted + 60), read(60), set_right), "the clock set right by seconds since");
    }

    /// The host stops Huragok and starts the computer again at once, and its clock reads behind the stop as it boots (a
    /// slow clock before time sync, a clock kept as local time): the start at boot is a start (audit 2026-12-07, B10).
    #[test]
    fn a_start_of_the_computer_whose_clock_reads_behind_the_stop_is_a_new_start() {
        let stopped = 1_800_000_000;
        let then = Some(Boot { at: stopped - 7_200, up: 7_200 });
        let behind = Some(Boot { at: stopped - 3_600 - 30, up: 30 }); // up 30 s, its clock an hour behind
        assert!(stopped_by_host(Some(stopped), None, behind), "the wall times alone took it for the same start (the finding)");
        assert!(!stopped_by_host(Some(stopped), then, behind), "up less long than at the stop: another start");
        let later = Some(Boot { at: stopped + 600, up: 7_200 }); // another start, up longer than the stop's by now
        assert!(!stopped_by_host(Some(stopped), then, later), "its start reads another time: another start");
    }

    #[test]
    fn the_hosts_stop_is_kept_in_the_database_and_cleared() {
        let root = std::env::temp_dir().join(format!("huragok-stopped-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = DataFolder::new(&root);
        std::fs::create_dir_all(data.root()).unwrap();
        let mut store = Store::open(&data, false).unwrap();
        assert_eq!(store.stopped_by_host(), None);
        store.set_stopped_by_host(Some(1_800_000_123));
        assert_eq!(store.stopped_by_host(), Some(1_800_000_123));
        drop(store);
        let mut store = Store::open(&data, false).unwrap();
        assert_eq!(store.stopped_by_host(), Some(1_800_000_123), "kept through a restart");
        let boot = store.stopped_by_host_boot().expect("the start of the computer it was in, noted with it");
        assert!(stopped_by_host(store.stopped_by_host(), Some(boot), this_boot()), "within this start: stays stopped");
        store.set_stopped_by_host(None);
        assert_eq!((store.stopped_by_host(), store.stopped_by_host_boot()), (None, None));
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A close waits for an answer still being written, and no longer than its limit for one that never is.
    #[test]
    fn a_close_waits_for_the_answers_being_written_and_no_longer_than_its_limit() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let answering = Arc::new(());
            let started = tokio::time::Instant::now();
            answered(&answering, Duration::from_secs(5)).await;
            assert!(started.elapsed() < Duration::from_millis(500), "nothing being answered: no wait");
            let writing = Arc::downgrade(&answering).upgrade();
            let written = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                drop(writing);
            });
            let started = tokio::time::Instant::now();
            answered(&answering, Duration::from_secs(5)).await;
            let waited = started.elapsed();
            assert!(waited >= Duration::from_millis(300) && waited < Duration::from_secs(4), "until it was written: {waited:?}");
            written.await.unwrap();
            let _never = Arc::downgrade(&answering).upgrade();
            let started = tokio::time::Instant::now();
            answered(&answering, Duration::from_millis(400)).await;
            let waited = started.elapsed();
            assert!(waited >= Duration::from_millis(400) && waited < Duration::from_secs(4), "an answer never written: the limit: {waited:?}");
        });
    }
}
