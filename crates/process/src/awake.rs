//! Keeping a Mac awake while Huragok runs (decided 26 December 2026), as the Python Huragok did since 0.7.0: a Mac that
//! sleeps drops every server. The service starts `caffeinate -i -s -w <its own process>` beside itself, macOS's own
//! tool, so no system call of its own is made: `-i` keeps the Mac from sleeping when idle, `-s` from sleeping at all on
//! power (a desktop Mac always is), and `-w` ends it by itself when Huragok's process ends, so a crash or a kill never
//! leaves it behind. The display may sleep: it doesn't matter to the servers. Huragok ends it at a normal close.
//!
//! - Only on macOS, and only the service: never the window or a command ([`KeepAwake::for_this_system`]).
//! - Started once per run; if it ends while Huragok runs (someone ended it), started again at the next tick. A start
//!   that fails (no caffeinate, refused) is said with the system's error and tried again every [`RETRY`]: Huragok
//!   runs on, the Mac may sleep. A failure or a restart is said the first time, then once a minute at most.
//! - The Mac's own settings are never changed (`pmset` needs root, and they're the Mac's host's): they're read for the
//!   report and the self-test ([`PmSet`]).

use std::io;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// macOS's own tool.
pub const CAFFEINATE: &str = "/usr/bin/caffeinate";
/// How soon a start that failed is tried again.
pub const RETRY: Duration = Duration::from_secs(5);
/// A failure, or a restart, is said at most this often.
pub const SAY_EVERY: Duration = Duration::from_secs(60);
/// What a Mac that isn't kept awake risks, in words.
pub const RISK: &str = "the Mac may sleep, and its servers with it";

/// `caffeinate`'s words for keeping the Mac awake as long as process `pid` runs.
pub fn arguments(pid: u32) -> [String; 4] {
    ["-i".into(), "-s".into(), "-w".into(), pid.to_string()]
}

/// Starts the keeper and looks at it: the real `caffeinate` ([`Real`]), or a test's.
pub trait Caffeinate: Send {
    /// Starts it for process `pid`: its own process number, or the system's error.
    fn start(&mut self, pid: u32) -> io::Result<u32>;
    /// Whether the one started last still runs (one that has ended is collected).
    fn running(&mut self) -> bool;
    /// Ends the one started last, if it still runs, and waits for it.
    fn end(&mut self);
}

/// The real `caffeinate`, Huragok's own child: nothing to read or write, in Huragok's own process group.
#[derive(Debug, Default)]
pub struct Real {
    child: Option<Child>,
}

impl Caffeinate for Real {
    fn start(&mut self, pid: u32) -> io::Result<u32> {
        let child = Command::new(CAFFEINATE).args(arguments(pid)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        let id = child.id();
        self.child = Some(child);
        Ok(id)
    }

    fn running(&mut self) -> bool {
        self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    fn end(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill(); // by its handle: it can only be that process
            let _ = child.wait();
        }
    }
}

/// What a look said, for the log: a warning (a failure, a restart) or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// It's a warning.
    pub warning: bool,
    /// Its words.
    pub text: String,
}

/// The service's keeper of the Mac's wakefulness: [`KeepAwake::look`] at every tick, [`KeepAwake::end`] at the close.
pub struct KeepAwake {
    caffeinate: Box<dyn Caffeinate>,
    /// Huragok's own process: what it keeps the Mac awake for.
    pid: u32,
    /// `caffeinate`'s process, while it runs.
    kept: Option<u32>,
    /// When a start that failed may be tried again.
    retry: Option<Instant>,
    /// When a failure or a restart was last said.
    said: Option<Instant>,
}

impl std::fmt::Debug for KeepAwake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeepAwake").field("pid", &self.pid).field("kept", &self.kept).finish_non_exhaustive()
    }
}

impl KeepAwake {
    /// A keeper for process `pid` (the service's own) through `caffeinate`. Nothing starts before the first look.
    pub fn new(caffeinate: Box<dyn Caffeinate>, pid: u32) -> KeepAwake {
        KeepAwake { caffeinate, pid, kept: None, retry: None, said: None }
    }

    /// The service's own keeper on a Mac (the real `caffeinate`, for this process); `None` elsewhere: only a Mac is
    /// kept awake.
    pub fn for_this_system() -> Option<KeepAwake> {
        cfg!(target_os = "macos").then(|| KeepAwake::new(Box::new(Real::default()), std::process::id()))
    }

    /// `caffeinate`'s process while it keeps the Mac awake.
    pub fn kept(&self) -> Option<u32> {
        self.kept
    }

    /// One look, at every tick: started if it isn't running (the first time, or after it ended, or a failed start's
    /// [`RETRY`] later). What to log: the first start always; a failure or a restart the first time, then once every
    /// [`SAY_EVERY`] at most; a start after failures, once.
    pub fn look(&mut self, now: Instant) -> Option<Said> {
        if self.kept.is_some() && self.caffeinate.running() {
            return None;
        }
        if self.retry.is_some_and(|retry| now < retry) {
            return None;
        }
        let ended = self.kept.take();
        let due = self.said.is_none_or(|said| now.duration_since(said) >= SAY_EVERY);
        match self.caffeinate.start(self.pid) {
            Ok(kept) => {
                self.kept = Some(kept);
                let failed = self.retry.take().is_some();
                let said = match ended {
                    Some(old) => due.then(|| Said {
                        warning: true,
                        text: format!("caffeinate (process {old}) ended while Huragok runs: started again (process {kept}), keeping this Mac awake"),
                    }),
                    None if failed => Some(Said { warning: false, text: format!("keeping this Mac awake now (caffeinate, process {kept})") }),
                    None => Some(Said {
                        warning: false,
                        text: format!("keeping this Mac awake while Huragok runs (caffeinate, process {kept}); the display may sleep"),
                    }),
                };
                if said.as_ref().is_some_and(|said| said.warning) {
                    self.said = Some(now);
                }
                said
            }
            Err(error) => {
                self.retry = Some(now + RETRY);
                if !due {
                    return None;
                }
                self.said = Some(now);
                Some(Said { warning: true, text: format!("couldn't keep this Mac awake: {CAFFEINATE} wouldn't start ({error}), so {RISK}") })
            }
        }
    }

    /// Huragok closes: `caffeinate` ended (it would end by itself as Huragok's process does).
    pub fn end(&mut self) {
        self.caffeinate.end();
        self.kept = None;
    }
}

/// The `caffeinate` keeping the Mac awake for process `pid` now, from the system's process table: one whose program is
/// `caffeinate` and whose words wait for that process (`-w <pid>`). For the report and the self-test, which look at
/// the running service from outside it.
pub fn keeping(pid: u32) -> Option<u32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut system = System::new().ok()?;
    let refresh = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh);
    let mut found: Vec<u32> = system
        .processes()
        .iter()
        .filter(|(_, process)| {
            let name = process.exe().and_then(|exe| exe.file_name()).unwrap_or(process.name());
            name == "caffeinate"
        })
        .filter(|(_, process)| {
            let words: Vec<String> = process.cmd().iter().map(|word| word.to_string_lossy().into_owned()).collect();
            waits_for(&words, pid)
        })
        .map(|(found, _)| found.as_u32())
        .collect();
    found.sort_unstable();
    found.first().copied()
}

/// Whether the Mac is kept awake, in words for the report and the self-test: `service` the running Huragok's process
/// (`None`: none answers), `kept` the `caffeinate` waiting for it ([`keeping`]).
pub fn kept_said(service: Option<u32>, kept: Option<u32>) -> String {
    match (service, kept) {
        (Some(service), Some(kept)) => format!("kept awake by caffeinate (process {kept}) while Huragok runs (process {service})"),
        (Some(service), None) => format!(
            "not kept awake: no caffeinate waits for Huragok's process {service} (its startup log and events say why), so {RISK}"
        ),
        (None, _) => format!("Huragok isn't running, so nothing keeps the Mac awake: its servers run on, and {RISK}"),
    }
}

/// Whether `caffeinate`'s words (its program first) wait for process `pid`: `-w <pid>`, alone or among its other
/// flags (`-isw <pid>`).
pub fn waits_for(words: &[String], pid: u32) -> bool {
    let pid = pid.to_string();
    words.windows(2).any(|pair| pair[1] == pid && pair[0].starts_with('-') && !pair[0].starts_with("--") && pair[0].ends_with('w'))
}

/// What `pmset -g` says of sleeping, read only: the Mac's own settings, never changed (`pmset` needs root).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PmSet {
    /// Minutes idle before the Mac sleeps (`sleep`; 0 never), and `pmset`'s own words after it (`(sleep prevented by
    /// …)`).
    pub sleep: Option<(String, String)>,
    /// Minutes before the disks sleep (`disksleep`).
    pub disksleep: Option<String>,
    /// Minutes before the display sleeps (`displaysleep`): it doesn't matter to the servers.
    pub displaysleep: Option<String>,
    /// Sleep turned off for the whole Mac (`SleepDisabled 1`, pmset's `disablesleep`).
    pub disabled: bool,
    /// It starts again by itself after a power cut (`autorestart`).
    pub autorestart: Option<bool>,
}

impl PmSet {
    /// `pmset -g`'s words, read.
    pub fn read(said: &str) -> PmSet {
        let mut pmset = PmSet::default();
        for line in said.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["sleep", minutes, rest @ ..] => pmset.sleep = Some((minutes.to_string(), rest.join(" "))),
                ["disksleep", minutes, ..] => pmset.disksleep = Some(minutes.to_string()),
                ["displaysleep", minutes, ..] => pmset.displaysleep = Some(minutes.to_string()),
                ["SleepDisabled", "1", ..] => pmset.disabled = true,
                ["autorestart", on, ..] => pmset.autorestart = Some(*on == "1"),
                _ => {}
            }
        }
        pmset
    }

    /// Its sleep settings in words: whether the Mac sleeps when idle by its own settings, then the three numbers.
    pub fn sleep_said(&self) -> String {
        let value = |value: &Option<String>| value.clone().unwrap_or_else(|| "not said".into());
        let numbers = format!(
            "pmset: sleep {}, disksleep {}, displaysleep {} (the display sleeping doesn't matter)",
            self.sleep.as_ref().map_or_else(|| "not said".into(), |(minutes, _)| minutes.clone()),
            value(&self.disksleep),
            value(&self.displaysleep)
        );
        let after = |said: &str| if said.is_empty() { String::new() } else { format!(" {said}") };
        match &self.sleep {
            _ if self.disabled => format!("never by its own settings, turned off for the whole Mac (pmset's disablesleep); {numbers}"),
            Some((minutes, said)) if minutes == "0" => format!("never by its own settings{}; {numbers}", after(said)),
            Some((minutes, said)) => format!("after {minutes} min idle by its own settings{}; {numbers}", after(said)),
            None => format!("its own settings say nothing of it; {numbers}"),
        }
    }

    /// Whether it starts again by itself after a power cut, in words.
    pub fn restart_said(&self) -> String {
        match self.autorestart {
            Some(true) => "after a power cut: by itself (pmset's autorestart 1)".into(),
            Some(false) => "after a power cut: stays off until someone starts it (System Settings › Energy: start up automatically after a power failure)".into(),
            None => "after a power cut: pmset -g doesn't say".into(),
        }
    }
}

/// `pmset -g` on this Mac, read only; `None` elsewhere, or when it won't say.
pub fn pmset() -> Option<PmSet> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let said = Command::new("/usr/bin/pmset").arg("-g").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    said.status.success().then(|| PmSet::read(&String::from_utf8_lossy(&said.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A stand-in `caffeinate`: each start answers from `starts` (a process number, or an error), and the one running
    /// ends when the test says.
    #[derive(Clone, Default)]
    struct Fake {
        seen: Arc<Mutex<Vec<String>>>,
        starts: Arc<Mutex<Vec<io::Result<u32>>>>,
        up: Arc<Mutex<bool>>,
    }

    impl Fake {
        fn answers(&self, starts: Vec<io::Result<u32>>) {
            *self.starts.lock().unwrap() = starts;
        }
        fn ends(&self) {
            *self.up.lock().unwrap() = false;
        }
        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl Caffeinate for Fake {
        fn start(&mut self, pid: u32) -> io::Result<u32> {
            self.seen.lock().unwrap().push(format!("start {pid}"));
            let answer = self.starts.lock().unwrap().remove(0);
            *self.up.lock().unwrap() = answer.is_ok();
            answer
        }
        fn running(&mut self) -> bool {
            *self.up.lock().unwrap()
        }
        fn end(&mut self) {
            self.seen.lock().unwrap().push("end".into());
            *self.up.lock().unwrap() = false;
        }
    }

    fn missing() -> io::Result<u32> {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }

    #[test]
    fn the_mac_is_kept_awake_from_the_first_look_and_said_once() {
        let fake = Fake::default();
        fake.answers(vec![Ok(700)]);
        let mut awake = KeepAwake::new(Box::new(fake.clone()), 4242);
        let at = Instant::now();
        assert_eq!(awake.kept(), None, "nothing starts before the first look");
        let said = awake.look(at).expect("the first start is said");
        assert!(!said.warning && said.text.starts_with("keeping this Mac awake while Huragok runs (caffeinate, process 700)"), "{said:?}");
        assert_eq!(awake.kept(), Some(700));
        for second in 1..120 {
            assert_eq!(awake.look(at + Duration::from_secs(second)), None, "running: nothing to do or say");
        }
        assert_eq!(fake.seen(), ["start 4242"], "started once, for Huragok's own process");
        awake.end();
        assert_eq!(fake.seen(), ["start 4242", "end"]);
        assert_eq!(awake.kept(), None);
    }

    #[test]
    fn one_that_ends_while_huragok_runs_is_started_again_at_the_next_look_said_once_a_minute() {
        let fake = Fake::default();
        fake.answers(vec![Ok(700), Ok(701), Ok(702), Ok(703)]);
        let mut awake = KeepAwake::new(Box::new(fake.clone()), 4242);
        let at = Instant::now();
        awake.look(at);
        fake.ends(); // someone ended it
        let said = awake.look(at + Duration::from_secs(1)).expect("said the first time");
        assert!(said.warning && said.text == "caffeinate (process 700) ended while Huragok runs: started again (process 701), keeping this Mac awake", "{said:?}");
        assert_eq!(awake.kept(), Some(701));
        fake.ends();
        assert_eq!(awake.look(at + Duration::from_secs(2)), None, "started again, said once a minute at most");
        assert_eq!(awake.kept(), Some(702));
        fake.ends();
        assert!(awake.look(at + Duration::from_secs(61)).is_some_and(|said| said.warning), "a minute on: said again");
        assert_eq!(fake.seen().len(), 4, "each time at the next look: {:?}", fake.seen());
    }

    #[test]
    fn a_start_that_fails_is_said_with_why_tried_again_and_never_stops_huragok() {
        let fake = Fake::default();
        fake.answers(vec![missing(), missing(), missing(), Ok(900)]);
        let mut awake = KeepAwake::new(Box::new(fake.clone()), 4242);
        let at = Instant::now();
        let said = awake.look(at).expect("the first failure is said");
        assert!(said.warning && said.text.starts_with("couldn't keep this Mac awake: /usr/bin/caffeinate wouldn't start (") && said.text.ends_with("so the Mac may sleep, and its servers with it"), "{said:?}");
        assert_eq!(awake.look(at + Duration::from_secs(1)), None, "tried again only after RETRY");
        assert_eq!(fake.seen().len(), 1);
        assert_eq!(awake.look(at + RETRY), None, "tried again, failing: said once a minute at most");
        assert_eq!(fake.seen().len(), 2);
        assert!(awake.look(at + SAY_EVERY + RETRY).is_some_and(|said| said.warning), "a minute on: said again");
        let back = awake.look(at + SAY_EVERY + RETRY * 2).expect("its start after failures is said");
        assert_eq!(back, Said { warning: false, text: "keeping this Mac awake now (caffeinate, process 900)".into() });
        assert_eq!(awake.kept(), Some(900));
    }

    #[test]
    fn only_a_mac_is_kept_awake() {
        assert_eq!(KeepAwake::for_this_system().is_some(), cfg!(target_os = "macos"));
        if !cfg!(target_os = "macos") {
            assert_eq!(pmset(), None, "never asked elsewhere");
        }
        assert_eq!(arguments(4242), ["-i", "-s", "-w", "4242"]);
    }

    #[test]
    fn whether_the_mac_is_kept_awake_is_said_plainly() {
        assert_eq!(kept_said(Some(4242), Some(700)), "kept awake by caffeinate (process 700) while Huragok runs (process 4242)");
        assert!(kept_said(Some(4242), None).starts_with("not kept awake: no caffeinate waits for Huragok's process 4242"));
        assert!(kept_said(Some(4242), None).ends_with("the Mac may sleep, and its servers with it"));
        assert!(kept_said(None, None).starts_with("Huragok isn't running, so nothing keeps the Mac awake"));
    }

    #[test]
    fn caffeinates_words_are_read_for_the_process_it_waits_for() {
        let words = |line: &str| line.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        assert!(waits_for(&words("/usr/bin/caffeinate -i -s -w 4242"), 4242));
        assert!(waits_for(&words("caffeinate -isw 4242"), 4242), "the flags run together, as the Python Huragok's -is -w");
        assert!(waits_for(&words("caffeinate -is -w 4242"), 4242));
        assert!(!waits_for(&words("caffeinate -i -s -w 42420"), 4242));
        assert!(!waits_for(&words("caffeinate -t 4242"), 4242), "a time, not a process");
        assert!(!waits_for(&words("caffeinate -i 4242"), 4242));
        assert!(!waits_for(&words("caffeinate"), 4242));
    }

    /// `pmset -g`'s words as macOS prints them (the numbers made up): the sleep settings read, the display's said not
    /// to matter, and nothing ever written.
    #[test]
    fn pmsets_sleep_settings_are_read_and_said() {
        let said = "System-wide power settings:\nCurrently in use:\n standby              1\n Sleep On Power Button 1\n autorestart          1\n \
                    hibernatefile        /var/vm/sleepimage\n disksleep            10\n sleep                1 (sleep prevented by caffeinate, sharingd)\n \
                    displaysleep         10\n womp                 1\n";
        let pmset = PmSet::read(said);
        assert_eq!(pmset.sleep, Some(("1".into(), "(sleep prevented by caffeinate, sharingd)".into())));
        assert_eq!((pmset.disksleep.as_deref(), pmset.displaysleep.as_deref(), pmset.autorestart), (Some("10"), Some("10"), Some(true)));
        assert_eq!(
            pmset.sleep_said(),
            "after 1 min idle by its own settings (sleep prevented by caffeinate, sharingd); pmset: sleep 1, disksleep 10, displaysleep 10 (the display sleeping doesn't matter)"
        );
        assert_eq!(pmset.restart_said(), "after a power cut: by itself (pmset's autorestart 1)");
        let never = PmSet::read("Currently in use:\n sleep                0\n displaysleep         15\n autorestart          0\n");
        assert_eq!(never.sleep_said(), "never by its own settings; pmset: sleep 0, disksleep not said, displaysleep 15 (the display sleeping doesn't matter)");
        assert!(never.restart_said().starts_with("after a power cut: stays off until someone starts it"));
        let disabled = PmSet::read("System-wide power settings:\n SleepDisabled\t\t1\nCurrently in use:\n sleep                10\n");
        assert!(disabled.sleep_said().starts_with("never by its own settings, turned off for the whole Mac"), "{}", disabled.sleep_said());
        let nothing = PmSet::read("");
        assert!(nothing.sleep_said().starts_with("its own settings say nothing of it;") && nothing.restart_said().ends_with("doesn't say"));
        assert_eq!(PmSet::read(" displaysleep 10\n disksleep 10\n").sleep, None, "displaysleep and disksleep aren't the Mac's sleep");
    }

    /// The real `caffeinate`, beside a short-lived process: it runs while that process does, the process table finds it
    /// waiting for that process, and it ends by itself when that process ends. Only GitHub's Mac runs it.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_caffeinate_ends_with_the_process_it_keeps_the_mac_awake_for() {
        let mut child = Command::new("/bin/sleep").arg("30").stdin(Stdio::null()).spawn().expect("a short-lived process");
        let mut real = Real::default();
        let kept = real.start(child.id()).expect("caffeinate starts");
        assert!(real.running());
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut found = None;
        while found.is_none() && Instant::now() < deadline {
            found = keeping(child.id());
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        let deadline = Instant::now() + Duration::from_secs(20);
        while real.running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        let ended = !real.running();
        real.end();
        assert_eq!(found, Some(kept), "the process table finds it waiting for that process");
        assert!(ended, "caffeinate ended by itself with the process it kept the Mac awake for");
        if let Some(pmset) = pmset() {
            assert!(pmset.sleep_said().contains("pmset: sleep "), "{pmset:?}");
        }
    }
}
