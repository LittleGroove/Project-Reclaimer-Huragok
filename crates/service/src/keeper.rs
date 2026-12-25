//! Huragok keeps itself well (D19): nothing watches it from outside, so it watches itself.
//!
//! - **A panic on any thread** is written down (the startup log: the database may be what failed) and Huragok starts
//!   afresh: a new copy of itself, detached, then this one ends. The servers keep running and the new copy picks
//!   them up, as it does after any start.
//! - **Its own loop stuck:** a thread of its own asks the service what each server is doing over its own local
//!   connection every [`LOOK_EVERY`], exactly as the window and the commands ask. No answer for [`STUCK_AFTER`] is a
//!   stuck loop (the fleet ticks every second, and nothing slow runs on it: a clean stop and the Ctrl+Break helper
//!   are off it), and Huragok starts afresh the same way. The one long piece of work the loop does itself, an import,
//!   says it's under way ([`Busy`]): its silence then isn't a stuck loop, for [`BUSY_MOST`] at most, so an import
//!   stuck for good is still caught (decided 22 December 2026).
//! - **Never a loop of fresh starts:** each new copy is told the times of the fresh starts before it; a
//!   [`MOST_FRESH_STARTS`]th within [`WITHIN_SECONDS`] isn't made. Huragok stays down, says why loudly, and the servers
//!   keep running.
//! - **A stop is a stop:** once the service is closing (the host's stop, the system's), nothing here starts anything.
//!
//! The new copy waits for this one to end, however long that takes, and up to [`LOCK_WAIT`] more for the data folder's
//! lock once it has ([`take_lock_waiting`]). How a copy is started (detached, outside the job) is the program's
//! (`huragok`), handed in as [`Keeper::relaunch`].

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::ipc::{self, Request};
use crate::places::DataFolder;

/// How often the loop is asked whether it's well.
pub const LOOK_EVERY: Duration = Duration::from_secs(15);
/// How long without an answer is a stuck loop, never a slow one: the fleet ticks every second, and its slowest work
/// (a whole server's console read in after a long gap, the day's clean-up of the database) takes seconds.
pub const STUCK_AFTER: Duration = Duration::from_secs(120);
/// Fresh starts within [`WITHIN_SECONDS`] that mean a loop: the next one isn't made.
pub const MOST_FRESH_STARTS: usize = 3;
/// The window [`MOST_FRESH_STARTS`] is counted over.
pub const WITHIN_SECONDS: i64 = 10 * 60;
/// How long a fresh copy waits for the data folder once the one before it has ended (its wait for that one to end has
/// no limit: [`take_lock_waiting`]).
pub const LOCK_WAIT: Duration = Duration::from_secs(60);
/// How long the loop's own long work ([`Busy`]: an import) holds off the stuck check at most. Years of stats import in
/// well under a minute; past this, its silence counts again, so one stuck for good is still caught.
pub const BUSY_MOST: Duration = Duration::from_secs(15 * 60);

/// Starts a fresh copy of Huragok, detached, told the times of the fresh starts so far (this one's included).
pub type Relaunch = Arc<dyn Fn(&[i64]) -> std::io::Result<()> + Send + Sync>;
/// Asks the service whether it answers, waiting at most the time given.
pub type Probe = Arc<dyn Fn(Duration) -> bool + Send + Sync>;

/// What the service needs to keep itself well.
#[derive(Clone)]
pub struct Keeper {
    /// How a fresh copy is started.
    pub relaunch: Relaunch,
    /// The times of the fresh starts that led to this run (seconds since 1970): none for a start of its own.
    pub fresh_starts: Vec<i64>,
    /// How long without an answer is stuck ([`STUCK_AFTER`]; shorter only in tests).
    pub stuck_after: Duration,
    /// How often it asks ([`LOOK_EVERY`]; shorter only in tests).
    pub look_every: Duration,
    /// How it asks (none: `status` over its own local connection; a stand-in only in tests).
    pub probe: Option<Probe>,
    /// The loop's own long work under way, which the loop marks and the keeper reads.
    pub busy: Busy,
    /// How long a fresh copy waits for the data folder once the one before it has ended ([`LOCK_WAIT`]; shorter only
    /// in tests).
    pub lock_wait: Duration,
}

impl std::fmt::Debug for Keeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keeper")
            .field("fresh_starts", &self.fresh_starts)
            .field("stuck_after", &self.stuck_after)
            .field("look_every", &self.look_every)
            .field("lock_wait", &self.lock_wait)
            .finish_non_exhaustive()
    }
}

impl Keeper {
    /// A keeper with the real limits, starting copies with `relaunch`.
    pub fn new(relaunch: Relaunch, fresh_starts: Vec<i64>) -> Keeper {
        Keeper {
            relaunch,
            fresh_starts,
            stuck_after: STUCK_AFTER,
            look_every: LOOK_EVERY,
            probe: None,
            busy: Busy::default(),
            lock_wait: LOCK_WAIT,
        }
    }
}

/// The fresh starts so far with one more `now`, or why there won't be one: the [`MOST_FRESH_STARTS`]th within
/// [`WITHIN_SECONDS`]. Older ones are forgotten.
pub fn one_more(before: &[i64], now: i64) -> Result<Vec<i64>, String> {
    let mut recent: Vec<i64> = before.iter().copied().filter(|at| now - at < WITHIN_SECONDS && *at <= now).collect();
    if recent.len() + 1 >= MOST_FRESH_STARTS {
        return Err(format!(
            "it has started afresh {} times in the last {} minutes: something keeps going wrong, so it stays down rather than start over and over",
            recent.len(),
            WITHIN_SECONDS / 60
        ));
    }
    recent.push(now);
    Ok(recent)
}

/// The loop's health, from the answers to the keeper's asking.
#[derive(Clone, Debug)]
pub struct Health {
    answered: Instant,
    limit: Duration,
}

impl Health {
    /// Well as of `now`.
    pub fn new(now: Instant, limit: Duration) -> Health {
        Health { answered: now, limit }
    }

    /// One look: whether it answered, or is busy with its own long work ([`Busy::holds`]), which counts as an
    /// answer. How long it's gone without, once that's past the limit.
    pub fn look(&mut self, answered: bool, now: Instant) -> Option<Duration> {
        if answered {
            self.answered = now;
            return None;
        }
        let silent = now.saturating_duration_since(self.answered);
        (silent >= self.limit).then_some(silent)
    }
}

/// The loop's own long work under way (an import, on the fleet's thread, the one writer): marked by the fleet while it
/// runs, read by the keeper, whose stuck check holds off meanwhile, for [`BUSY_MOST`] at most.
#[derive(Clone, Debug, Default)]
pub struct Busy(Arc<Mutex<Option<(&'static str, Instant)>>>);

/// The mark of work under way: taken off when it goes, however the work ends.
#[derive(Debug)]
pub struct BusyMark(Busy);

impl Busy {
    /// `what` is under way from now until the mark goes.
    pub fn begin(&self, what: &'static str) -> BusyMark {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = Some((what, Instant::now()));
        BusyMark(self.clone())
    }

    /// What's under way, and since when.
    pub fn under_way(&self) -> Option<(&'static str, Instant)> {
        *self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether work under way holds off the stuck check at `now`: marked, and for less than `most`.
    pub fn holds(&self, now: Instant, most: Duration) -> bool {
        self.under_way().is_some_and(|(_, since)| now.saturating_duration_since(since) < most)
    }
}

impl Drop for BusyMark {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

/// The service closing: nothing starts afresh from then on, and whatever waits on it is woken at once (a stop is
/// never slept through).
#[derive(Clone, Debug, Default)]
pub struct Closing(Arc<(Mutex<bool>, Condvar)>);

impl Closing {
    /// The service is closing: said as the stop comes, before anything closes.
    pub fn now(&self) {
        let (closing, woken) = &*self.0;
        *closing.lock().unwrap_or_else(|p| p.into_inner()) = true;
        woken.notify_all();
    }

    /// Whether it is.
    pub fn is(&self) -> bool {
        *self.0.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits up to `most`, or until it's closing: whether it is.
    pub fn wait(&self, most: Duration) -> bool {
        let (closing, woken) = &*self.0;
        let guard = closing.lock().unwrap_or_else(|p| p.into_inner());
        let (guard, _) = woken.wait_timeout_while(guard, most, |closing| !*closing).unwrap_or_else(|p| p.into_inner());
        *guard
    }
}

fn seconds_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Starts Huragok afresh for `why` (or stays down, saying why), then ends this process. Never returns.
pub fn start_afresh(data: &DataFolder, keeper: &Keeper, why: &str) -> ! {
    match one_more(&keeper.fresh_starts, seconds_now()) {
        Ok(times) => {
            data.note_startup(&format!("HRGK {why}: Huragok starts afresh; the servers keep running and are picked up again"));
            match (keeper.relaunch)(&times) {
                Ok(()) => std::process::exit(0),
                Err(error) => {
                    data.note_startup(&format!("HRGK couldn't start a fresh copy ({error}): Huragok is down; the servers keep running"));
                    std::process::exit(1);
                }
            }
        }
        Err(loop_found) => {
            // Loudly, and staying down: an exit the system doesn't take for a failure, so it doesn't start it either
            data.note_startup(&format!("HRGK {why}."));
            data.note_startup(&format!("HRGK !!! HURAGOK IS STAYING DOWN: {loop_found}. The servers keep running, unwatched. Look above in this log for why, and start Huragok again yourself once it's fixed (the window, or `huragok`)."));
            eprintln!("{}", crate::scrub::kept(&format!("Huragok is staying down: {loop_found} (see {})", data.startup_log().display()), &[]));
            std::process::exit(0);
        }
    }
}

/// Every panic, on any thread, is written down and Huragok starts afresh (unless it's closing: then only written
/// down). Set as the service starts.
pub fn on_panic(data: &DataFolder, keeper: &Keeper, closing: &Closing) {
    let (data, keeper, closing) = (data.clone(), keeper.clone(), closing.clone());
    let shown = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        data.note_startup(&format!("HRGK crashed: {info}"));
        // What the system keeps of its output (Task Scheduler, systemd, launchd) never names this computer: a panic
        // whose words do is said hidden, alone; any other as the hook before said it
        let said = format!("thread '{}' {info}", std::thread::current().name().unwrap_or("<unnamed>"));
        let hidden = crate::scrub::kept(&said, &[]);
        if hidden == said {
            shown(info);
        } else {
            eprintln!("{hidden}");
        }
        if !closing.is() {
            start_afresh(&data, &keeper, "a panic");
        }
    }));
}

/// The thread that asks the service whether it's well, every [`Keeper::look_every`], from once it has started; a
/// loop stuck past [`Keeper::stuck_after`] starts Huragok afresh. Ends as the service closes: its wait between looks
/// is woken by the stop.
pub fn watch(data: &DataFolder, keeper: &Keeper, closing: &Closing) -> std::io::Result<std::thread::JoinHandle<()>> {
    let (data, keeper, closing) = (data.clone(), keeper.clone(), closing.clone());
    std::thread::Builder::new().name("huragok-keeper".into()).spawn(move || {
        let probe: Probe = keeper.probe.clone().unwrap_or_else(|| {
            let data = data.clone();
            Arc::new(move |wait| ipc::ask(&data, &Request::Status, wait).is_ok())
        });
        let mut health = Health::new(Instant::now(), keeper.stuck_after);
        loop {
            if closing.wait(keeper.look_every) {
                return;
            }
            let answered = probe(keeper.look_every);
            if closing.is() {
                return;
            }
            let now = Instant::now();
            let busy = keeper.busy.holds(now, BUSY_MOST);
            if let Some(silent) = health.look(answered || busy, now) {
                let why = match keeper.busy.under_way() {
                    Some((what, since)) => format!(
                        "its own loop hasn't answered for {} s (stuck in {what}, under way for {} s)",
                        silent.as_secs(),
                        now.saturating_duration_since(since).as_secs()
                    ),
                    None => format!("its own loop hasn't answered for {} s (stuck)", silent.as_secs()),
                };
                start_afresh(&data, &keeper, &why);
            }
        }
    })
}

/// The Huragok a fresh copy was started in place of (`--after`): its process number, and its birth when it said it.
/// A number alone is all a copy from before 24 December 2026 passes (an update from it to this one), and is still
/// taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
    /// Its process number.
    pub pid: u32,
    /// What its system recorded as it made it ([`process::Birth`]), as it said it.
    pub birth: Option<process::Birth>,
}

impl Before {
    /// This process, as a fresh copy started in its place is told it: its number and its birth.
    pub fn this() -> Before {
        let pid = std::process::id();
        Before { pid, birth: process::ProcessTable::of(&[pid]).birth(pid) }
    }

    /// Read back from `--after`'s value: `<pid>`, or `<pid>@<birth>` ([`process::Birth`]'s text). `None` for anything
    /// else.
    pub fn parse(text: &str) -> Option<Before> {
        let (number, birth) = match text.split_once('@') {
            Some((number, birth)) => (number, Some(process::Birth::parse(birth)?)),
            None => (text, None),
        };
        let pid = number.bytes().all(|b| b.is_ascii_digit()).then(|| number.parse::<u32>().ok()).flatten()?;
        Some(Before { pid, birth })
    }

    /// That process as the fresh copy first looks, `seen` being whatever has its number now: `None` when it has gone.
    /// With its birth said, the number's process is it only if it's the same one ([`process::same_process`], the one
    /// way every part of Huragok tells a process from a stranger with its number): a number given to another process
    /// since (Windows hands them out again soonest, every system can) is a stranger, never waited on, as is one whose
    /// birth the system won't give (it always gives this same account's own). With the number alone, whatever has it
    /// now, as before.
    pub fn as_seen(&self, seen: Option<process::Process>) -> Option<process::Process> {
        let Some(birth) = self.birth else { return seen };
        let kept = process::Process { pid: self.pid, started: jiff::Timestamp::UNIX_EPOCH, birth: Some(birth) };
        seen.filter(|seen| process::same_process(kept, *seen)).map(|_| kept)
    }
}

/// As `--after` takes it: `<pid>@<birth>`, or `<pid>` when its birth isn't known.
impl std::fmt::Display for Before {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.birth {
            Some(birth) => write!(f, "{}@{birth}", self.pid),
            None => write!(f, "{}", self.pid),
        }
    }
}

/// Takes the data folder's lock for a fresh copy started in place of the process `before` (the keeper's, or an
/// update's): waiting for as long as that process still runs (its number and birth: [`Before::as_seen`]), however
/// long, and up to `most` once it has gone (from now, if it had gone already). A process ends only once its every
/// thread has, and one in a disk's wait (a sync under load has taken most of a minute) or on a network drive that has
/// gone holds it until that returns (on Linux, even once its main thread has ended and it shows as a zombie:
/// `process::is_running`): with a limit counted from the fresh copy's start, it gave up first and ended quietly, then the
/// old one ended, and Huragok was down with nothing said (the keeper's handover, K1, 23 December 2026). A wait past
/// `most` while it still runs is said in the startup log, once. Still held `most` after it has gone:
/// [`Refused::Held`](crate::lock::Refused::Held), for the caller to say.
pub fn take_lock_waiting(data: &DataFolder, before: Before, most: Duration) -> Result<crate::lock::Lock, crate::lock::Refused> {
    let began = Instant::now();
    let mut running = before.as_seen(process::ProcessTable::of(&[before.pid]).process(before.pid));
    let before = before.pid;
    let mut gone_at = began;
    let mut said = false;
    loop {
        match crate::lock::take(data) {
            Err(crate::lock::Refused::Held) => {}
            Ok(lock) => {
                if said {
                    let waited = began.elapsed().as_secs();
                    data.note_startup(&format!("HRGK process {before} has ended, after {waited} s: this copy starts"));
                }
                return Ok(lock);
            }
            other => return other,
        }
        let now = Instant::now();
        match running {
            Some(process) if process::is_running(process) => {
                if !said && now.saturating_duration_since(began) >= most {
                    said = true;
                    data.note_startup(&format!(
                        "HRGK waiting for process {before}, the Huragok this copy was started in place of, to end: it \
                         still holds the data folder after {} s (a disk or a network drive that doesn't answer keeps a \
                         process from ending until it does); this copy starts once it has",
                        most.as_secs()
                    ));
                }
            }
            Some(_) => {
                running = None;
                gone_at = now;
            }
            None if now.saturating_duration_since(gone_at) >= most => return Err(crate::lock::Refused::Held),
            None => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_third_fresh_start_within_ten_minutes_isnt_made() {
        let now = 1_800_000_000;
        assert_eq!(one_more(&[], now), Ok(vec![now]));
        assert_eq!(one_more(&[now - 60], now), Ok(vec![now - 60, now]));
        let refused = one_more(&[now - 120, now - 60], now).unwrap_err();
        assert!(refused.contains("2 times in the last 10 minutes") && refused.contains("stays down"), "{refused}");
        // Long ago: forgotten
        assert_eq!(one_more(&[now - 3600, now - 1200], now), Ok(vec![now]));
        // A time from the future (the clock set back) isn't counted, and never grows the list
        assert_eq!(one_more(&[now + 500], now), Ok(vec![now]));
    }

    #[test]
    fn a_loop_is_stuck_only_once_it_has_gone_unanswered_past_the_limit() {
        let start = Instant::now();
        let mut health = Health::new(start, Duration::from_secs(120));
        assert_eq!(health.look(false, start + Duration::from_secs(60)), None, "slow is not stuck");
        assert_eq!(health.look(true, start + Duration::from_secs(90)), None);
        assert_eq!(health.look(false, start + Duration::from_secs(200)), None, "counted from the last answer");
        assert_eq!(health.look(false, start + Duration::from_secs(210)), Some(Duration::from_secs(120)));
    }

    /// An import runs on the loop's own thread: while it's marked under way its silence isn't a stuck loop, but only for
    /// so long, so an import stuck for good is still caught (decided 22 December 2026).
    #[test]
    fn the_loops_own_long_work_holds_off_the_stuck_check_for_so_long() {
        let start = Instant::now();
        let busy = Busy::default();
        assert!(!busy.holds(start, BUSY_MOST), "nothing under way");
        let mark = busy.begin("an import");
        assert!(busy.holds(start + Duration::from_secs(300), BUSY_MOST), "minutes into an import: not stuck");
        assert!(!busy.holds(start + BUSY_MOST + Duration::from_secs(1), BUSY_MOST), "past the bound: silence counts again");
        assert_eq!(busy.under_way().map(|(what, _)| what), Some("an import"));
        drop(mark);
        assert!(busy.under_way().is_none(), "taken off as the work ends");
        // The keeper's looks: silent through the import, the limit counted from its end
        let mut health = Health::new(start, STUCK_AFTER);
        let held = |at: u64| busy.holds(start + Duration::from_secs(at), BUSY_MOST);
        let mark = busy.begin("an import");
        assert_eq!(health.look(held(200), start + Duration::from_secs(200)), None, "200 s silent, importing");
        drop(mark);
        assert_eq!(health.look(held(260), start + Duration::from_secs(260)), None, "60 s after the import: slow, not stuck");
        assert!(health.look(held(330), start + Duration::from_secs(330)).is_some(), "120 s after it: stuck");
        assert!(BUSY_MOST >= Duration::from_secs(600) && BUSY_MOST <= Duration::from_secs(3600));
    }

    #[test]
    fn the_limits_are_the_documented_ones() {
        assert_eq!(STUCK_AFTER, Duration::from_secs(120));
        assert_eq!(LOOK_EVERY, Duration::from_secs(15));
        assert!(STUCK_AFTER >= LOOK_EVERY * 4, "several looks before a loop is called stuck");
        assert_eq!((MOST_FRESH_STARTS, WITHIN_SECONDS), (3, 600));
    }

    #[test]
    fn nothing_starts_afresh_once_closing() {
        let closing = Closing::default();
        assert!(!closing.is());
        assert!(!closing.wait(Duration::from_millis(10)), "a wait with no stop runs its time");
        closing.clone().now();
        assert!(closing.is(), "seen by every copy of it");
        assert!(closing.wait(Duration::from_secs(60)), "and a wait after it is no wait");
    }

    /// Not a test of its own: the copy before, run by `a_fresh_copy_waits_for_the_one_before_it_to_end_however_long`
    /// as a process of its own. It ends once the file its caller names is there.
    #[test]
    #[ignore = "the process a_fresh_copy_waits_for_the_one_before_it_to_end_however_long waits for"]
    fn the_copy_before() {
        let Some(end) = std::env::var_os("HURAGOK_KEEPER_TEST_END") else { return };
        while !std::path::Path::new(&end).exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The copy before holds the data folder until every thread of it has ended (one in a disk's wait, on a network
    /// drive that has gone): the fresh copy waits for it however long, and its limit counts only from that end (K1,
    /// 23 December 2026: it counted from its own start, gave up first, and Huragok was down with nothing said).
    #[test]
    fn a_fresh_copy_waits_for_the_one_before_it_to_end_however_long() {
        let root = std::env::temp_dir().join(format!("huragok-keeper-wait-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let data = DataFolder::new(&root);
        // The data folder held as the copy before holds it (and, once it has ended, as another Huragok would)
        let held = crate::lock::take(&data).unwrap();
        let end = root.join("end now");
        // Ended however this test ends: left waiting, it would hold the test run's output open
        struct Ends(std::process::Child);
        impl Drop for Ends {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut before = Ends(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "keeper::tests::the_copy_before", "--ignored"])
                .env("HURAGOK_KEEPER_TEST_END", &end)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let pid = before.0.id();
        // Known by its number and its birth, as a copy now passes it
        let known = Before { pid, birth: process::ProcessTable::of(&[pid]).birth(pid) };
        assert!(known.birth.is_some() || !cfg!(any(target_os = "linux", windows, target_os = "macos")), "{known:?}");
        let most = Duration::from_millis(300);
        let waiting = {
            let data = data.clone();
            std::thread::spawn(move || take_lock_waiting(&data, known, most))
        };
        // Past its limit: still waiting, and saying so (whenever a starved machine gets there), then many times past it
        let said = format!("waiting for process {pid}, the Huragok this copy was started in place of, to end");
        let patience = Instant::now() + Duration::from_secs(60);
        while !std::fs::read_to_string(data.startup_log()).unwrap_or_default().contains(&said) {
            assert!(!waiting.is_finished(), "it waits as long as the copy before runs");
            assert!(Instant::now() < patience, "it never said it waits");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(most * 5);
        assert!(!waiting.is_finished(), "it waits as long as the copy before runs");
        // It ends; the data folder stays held: the limit, from its end
        let asked = Instant::now();
        std::fs::write(&end, b"").unwrap();
        before.0.wait().unwrap();
        let taken = waiting.join().unwrap();
        assert!(matches!(taken, Err(crate::lock::Refused::Held)), "still held once it has gone: given up");
        assert!(asked.elapsed() >= most, "the limit counted from the end, {:?}", asked.elapsed());
        // Gone already as the fresh copy starts: the limit alone, from its start
        let started = Instant::now();
        assert!(matches!(take_lock_waiting(&data, known, most), Err(crate::lock::Refused::Held)));
        assert!(started.elapsed() >= most, "{:?}", started.elapsed());
        // Let go: taken at once
        drop(held);
        assert!(take_lock_waiting(&data, Before { pid, birth: None }, most).is_ok(), "the number alone, as an older copy passes it");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `--after`'s value: the number and the birth a copy passes now, or the number alone, as a copy from before
    /// 24 December 2026 passes it (an update from it to this one).
    #[test]
    fn the_copy_before_is_read_with_its_birth_or_by_its_number_alone() {
        let windows = process::Birth::Windows { created: 134_100_000_000_000_000 };
        let linux = process::Birth::parse("linux:3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71:60000").unwrap();
        assert_eq!(Before::parse("4242"), Some(Before { pid: 4242, birth: None }), "the old form");
        assert_eq!(Before::parse("4242@windows:134100000000000000"), Some(Before { pid: 4242, birth: Some(windows) }));
        assert_eq!(Before::parse("4242@linux:3f2c9a1e-07b4-4d6e-9a10-5c3b2e8f4d71:60000"), Some(Before { pid: 4242, birth: Some(linux) }));
        for before in [Before { pid: 4242, birth: None }, Before { pid: 4242, birth: Some(windows) }, Before { pid: 7, birth: Some(linux) }] {
            assert_eq!(Before::parse(&before.to_string()), Some(before), "{before}");
        }
        for not in ["", "x", "-1", "+4242", "4242@", "4242@windows:", "4242@somewhere:1", "@windows:1", "4242@windows:1@windows:2", "99999999999"] {
            assert_eq!(Before::parse(not), None, "{not}");
        }
        let this = Before::this();
        assert_eq!(this.pid, std::process::id());
        if cfg!(any(target_os = "linux", windows, target_os = "macos")) {
            assert!(this.birth.is_some(), "{this:?}");
        }
    }

    /// The number's process as the fresh copy first sees it: with the birth said, only the same process is the copy
    /// before; a number given to another process since is a stranger, never waited on (decided 24 December 2026).
    #[test]
    fn a_number_given_to_another_process_since_is_never_the_copy_before() {
        let at = jiff::Timestamp::from_second(1_800_000_000).unwrap();
        let birth = process::Birth::Windows { created: 134_100_000_000_000_000 };
        let it = process::Process { pid: 4242, started: at, birth: Some(birth) };
        let stranger = process::Process { birth: Some(process::Birth::Windows { created: 134_100_000_000_000_001 }), ..it };
        let unsaid = process::Process { birth: None, ..it };
        let known = Before { pid: 4242, birth: Some(birth) };
        assert!(known.as_seen(Some(it)).is_some_and(|seen| seen.birth == Some(birth)), "the same process");
        assert_eq!(known.as_seen(Some(stranger)), None, "another process with its number: gone");
        assert_eq!(known.as_seen(Some(unsaid)), None, "one whose birth the system won't give: not this account's copy");
        assert_eq!(known.as_seen(None), None, "nothing has the number: gone");
        // The number alone (an older copy's): whatever has it now, as before
        let number = Before { pid: 4242, birth: None };
        assert_eq!(number.as_seen(Some(stranger)), Some(stranger));
        assert_eq!(number.as_seen(None), None);
    }

    /// The handover's corner case on every system: the copy before has ended and its number is another process's by
    /// the fresh copy's first look (here this very test, running, named with another birth). The fresh copy never
    /// waits on it: the data folder still held (as by another Huragok), it gives up at its limit. Before, it waited for
    /// as long as the stranger ran.
    #[test]
    fn a_fresh_copy_never_waits_on_a_stranger_given_the_copy_befores_number() {
        let root = std::env::temp_dir().join(format!("huragok-keeper-stranger-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let data = DataFolder::new(&root);
        let held = crate::lock::take(&data).unwrap();
        let me = std::process::id();
        let mine = process::ProcessTable::of(&[me]).birth(me).expect("this test's own birth");
        let other = match mine {
            process::Birth::Windows { created } => process::Birth::Windows { created: created - 1 },
            process::Birth::Linux { boot, ticks } => process::Birth::Linux { boot, ticks: ticks.saturating_sub(1) },
            process::Birth::MacOs { seconds } => process::Birth::MacOs { seconds: seconds - 1 },
        };
        let most = Duration::from_millis(300);
        let started = Instant::now();
        let waiting = {
            let data = data.clone();
            std::thread::spawn(move || take_lock_waiting(&data, Before { pid: me, birth: Some(other) }, most))
        };
        let patience = started + Duration::from_secs(30);
        while !waiting.is_finished() {
            assert!(Instant::now() < patience, "it waited on a running stranger with the copy before's number");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(matches!(waiting.join().unwrap(), Err(crate::lock::Refused::Held)), "given up at its limit");
        assert!(started.elapsed() >= most, "{:?}", started.elapsed());
        assert!(!std::fs::read_to_string(data.startup_log()).unwrap_or_default().contains("waiting for process"), "never said it waits on it");
        drop(held);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_keepers_wait_between_looks_is_woken_by_the_stop() {
        let root = std::env::temp_dir().join(format!("huragok-keeper-test-{}", std::process::id()));
        let data = DataFolder::new(&root);
        let relaunch: Relaunch = Arc::new(|_| Err(std::io::Error::other("never in this test")));
        let looks = Arc::new(Mutex::new(0u32));
        let counted = Arc::clone(&looks);
        let probe: Probe = Arc::new(move |_| {
            *counted.lock().unwrap() += 1;
            true
        });
        // A look a minute apart: the stop mustn't wait for the next
        let keeper = Keeper { look_every: Duration::from_secs(60), probe: Some(probe), ..Keeper::new(relaunch, Vec::new()) };
        let closing = Closing::default();
        let thread = watch(&data, &keeper, &closing).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let stopped = Instant::now();
        closing.now();
        thread.join().unwrap();
        assert!(stopped.elapsed() < Duration::from_secs(2), "it ended in {:?}", stopped.elapsed());
        assert_eq!(*looks.lock().unwrap(), 0, "and never looked again");
        let _ = std::fs::remove_dir_all(&root);
    }
}
