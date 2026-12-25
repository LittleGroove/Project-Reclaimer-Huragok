//! The service's close, step by step: each step kept with the moment it started, from the stop on, so a close that's
//! slow, or never ends, says where. A thread of its own watches while the close runs: a step still running after the
//! trace's `slow` is written to the startup log as it runs (the step, how long it has taken, the steps before it with
//! their times and, on Linux, what each of the process's threads waits in), again at 5 and 20 times that, then every
//! 20 times that. A close that ends slow is written whole as it ends ([`Ended`]). A quick close writes nothing.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::places::DataFolder;

/// The close's trace: cheap to clone, every clone the same trace.
#[derive(Clone, Debug)]
pub struct Trace(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    woken: Condvar,
    /// Where a slow step is said.
    data: DataFolder,
    /// How long a step runs before it's said.
    slow: Duration,
}

#[derive(Debug, Default)]
struct State {
    /// Each step as it started, from the stop on.
    steps: Vec<(Instant, String)>,
    /// The close is over: the watching ends.
    over: bool,
}

/// A close that ended: each step and how long it took, in order, from the stop to the end.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    /// Each step with how long it took.
    pub steps: Vec<(String, Duration)>,
    /// From the stop to the end.
    pub total: Duration,
}

impl std::fmt::Display for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&said(&self.steps))
    }
}

/// Steps as they're written: "the stop came 0.0 s, closing the database 4.2 s".
fn said(steps: &[(String, Duration)]) -> String {
    steps.iter().map(|(what, took)| format!("{what} {:.1} s", took.as_secs_f64())).collect::<Vec<_>>().join(", ")
}

/// Each step's time, the last one's up to `now`.
fn timed(steps: &[(Instant, String)], now: Instant) -> Vec<(String, Duration)> {
    steps
        .iter()
        .enumerate()
        .map(|(index, (started, what))| {
            let until = steps.get(index + 1).map_or(now, |(next, _)| *next);
            (what.clone(), until.saturating_duration_since(*started))
        })
        .collect()
}

/// The first step, said as the stop comes.
pub const STOP_CAME: &str = "the stop came";

impl Trace {
    /// A trace whose steps running past `slow` are said in `data`'s startup log.
    pub fn said_in(data: &DataFolder, slow: Duration) -> Trace {
        Trace(Arc::new(Shared { state: Mutex::new(State::default()), woken: Condvar::new(), data: data.clone(), slow }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The stop came: the trace starts with it, and its watching (once; again is nothing).
    pub fn begin(&self) {
        let first = {
            let mut state = self.state();
            let first = state.steps.is_empty();
            if first {
                state.steps.push((Instant::now(), STOP_CAME.to_owned()));
            }
            first
        };
        if first {
            let shared = Arc::clone(&self.0);
            // No thread, no watching: the close goes on all the same, and a slow one is still said as it ends
            let _ = std::thread::Builder::new().name("huragok-closing".into()).spawn(move || watch(&shared));
        }
    }

    /// The next step starts (the one before it ends): said as what's under way, "closing the database".
    pub fn step(&self, what: &str) {
        self.begin();
        self.state().steps.push((Instant::now(), what.to_owned()));
        self.0.woken.notify_all();
    }

    /// The close is over: the watching ends, each step and its time.
    pub fn end(&self) -> Ended {
        let now = Instant::now();
        let mut state = self.state();
        state.over = true;
        let steps = timed(&state.steps, now);
        let total = state.steps.first().map_or(Duration::ZERO, |(stopped, _)| now.saturating_duration_since(*stopped));
        drop(state);
        self.0.woken.notify_all();
        Ended { steps, total }
    }
}

/// How many times `slow` a step has run each time it's said: 1, 5, 20, then every 20 more.
fn said_after(times: u32) -> u32 {
    match times {
        0 => 1,
        1 => 5,
        n => 20 * (n - 1),
    }
}

/// The watching thread: a step still running past its time is said, until the close is over.
fn watch(shared: &Shared) {
    // The step said last and how many times
    let mut said_for: Option<(usize, u32)> = None;
    let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    loop {
        if state.over {
            return;
        }
        let Some((started, _)) = state.steps.last() else { return };
        let (index, started) = (state.steps.len() - 1, *started);
        let times = match said_for {
            Some((step, times)) if step == index => times,
            _ => 0,
        };
        let due = started + shared.slow * said_after(times);
        let now = Instant::now();
        if now < due {
            state = shared.woken.wait_timeout(state, due - now).unwrap_or_else(|p| p.into_inner()).0;
            continue;
        }
        let steps = timed(&state.steps, now);
        let since = now.saturating_duration_since(state.steps[0].0);
        drop(state);
        let (what, took) = steps.last().cloned().unwrap_or_default();
        let before = if steps.len() > 1 { format!("; before it: {}", said(&steps[..steps.len() - 1])) } else { String::new() };
        shared.data.note_startup(&format!(
            "HRGK slow to close: {what} has taken {:.1} s so far, {:.1} s after the stop came{before}",
            took.as_secs_f64(),
            since.as_secs_f64()
        ));
        for thread in threads_of("self") {
            shared.data.note_startup(&format!("HRGK   {thread}"));
        }
        said_for = Some((index, times + 1));
        state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    }
}

/// What each thread of a process waits in, one line each (Linux's `/proc/<pid>/task`; `self` for this process): its
/// name and number, its state, the kernel function it sleeps in and the system call it's in, and its kernel stack
/// where that may be read (root alone may). Nothing elsewhere.
pub fn threads_of(pid: &str) -> Vec<String> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let task = std::path::Path::new("/proc").join(pid).join("task");
    let mut threads: Vec<(u64, String)> = std::fs::read_dir(&task)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let tid = entry.file_name().to_string_lossy().parse::<u64>().ok()?;
            let read = |name: &str| std::fs::read_to_string(entry.path().join(name)).map(|text| text.trim().to_owned()).unwrap_or_default();
            let stat = read("stat");
            // The name is in brackets and may hold spaces: the state is the first field after its last bracket
            let state = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next().map(str::to_owned)).unwrap_or_default();
            let syscall = read("syscall");
            let call = syscall.split_whitespace().next().unwrap_or("?");
            let kernel = read("stack");
            let stack: Vec<&str> = kernel.lines().filter_map(|line| line.split_whitespace().nth(1)).take(8).collect();
            let stack = if stack.is_empty() { String::new() } else { format!(", kernel stack {}", stack.join(" < ")) };
            Some((tid, format!("thread {} ({tid}): state {state}, waiting in {}, system call {call}{stack}", read("comm"), read("wchan"))))
        })
        .collect();
    threads.sort();
    threads.into_iter().map(|(_, line)| line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> DataFolder {
        let root = std::env::temp_dir().join(format!("huragok-closing-trace-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        DataFolder::new(&root)
    }

    #[test]
    fn a_step_that_runs_past_its_time_is_said_while_it_runs_and_the_close_whole_as_it_ends() {
        let data = folder("slow");
        let trace = Trace::said_in(&data, Duration::from_millis(200));
        trace.begin();
        trace.step("closing every server's console");
        trace.step("closing the database");
        let started = Instant::now();
        let deadline = started + Duration::from_secs(20);
        // Its threads are said after it, on Linux
        let last = if cfg!(target_os = "linux") { "thread huragok-closing" } else { "slow to close" };
        let said = loop {
            let log = std::fs::read_to_string(data.startup_log()).unwrap_or_default();
            if log.contains(last) {
                break log;
            }
            assert!(Instant::now() < deadline, "never said: {log:?}");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(started.elapsed() >= Duration::from_millis(200), "not before its time");
        assert!(said.contains("HRGK slow to close: closing the database has taken"), "the step under way named: {said}");
        assert!(said.contains("before it: the stop came 0.0 s, closing every server's console 0.0 s"), "{said}");
        if cfg!(target_os = "linux") {
            assert!(said.contains("state S, waiting in"), "each thread's state and wait said on Linux: {said}");
        }
        let ended = trace.end();
        let names: Vec<&str> = ended.steps.iter().map(|(what, _)| what.as_str()).collect();
        assert_eq!(names, [STOP_CAME, "closing every server's console", "closing the database"]);
        assert!(ended.steps[2].1 >= Duration::from_millis(200) && ended.total >= ended.steps[2].1, "{ended:?}");
        assert!(ended.to_string().starts_with("the stop came 0.0 s, closing every server's console 0.0 s, closing the database "), "{ended}");
        let _ = std::fs::remove_dir_all(data.root());
    }

    #[test]
    fn a_quick_close_says_nothing_and_its_watching_ends() {
        let data = folder("quick");
        let trace = Trace::said_in(&data, Duration::from_secs(5));
        trace.step("closing the database");
        trace.step("letting go of the data folder");
        let ended = trace.end();
        assert_eq!(ended.steps.len(), 3, "the stop came first, by itself: {ended:?}");
        assert_eq!(ended.steps[0].0, STOP_CAME);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!data.startup_log().exists(), "nothing written");
        trace.begin(); // again: nothing
        assert_eq!(trace.end().steps.len(), 3);
        let _ = std::fs::remove_dir_all(data.root());
    }

    #[test]
    fn a_step_is_said_again_ever_further_apart() {
        assert_eq!([0, 1, 2, 3, 4].map(said_after), [1, 5, 20, 40, 60]);
    }
}
