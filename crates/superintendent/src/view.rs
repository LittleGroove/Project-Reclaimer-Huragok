//! What the Servers page shows for a server, as far as the machine knows it: its status, its colour, the detail line
//! and which buttons make sense. The GUI adds what the live picture (players, map) and the watchdog know.

use lore::Colour;

use crate::clock::Now;
use crate::machine::{Manager, NOT_CONNECTED_SHOWN, Phase};
use crate::words::format_duration;

/// Which actions make sense for a server now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    /// Start it.
    pub start: bool,
    /// Stop it.
    pub stop: bool,
    /// Restart it.
    pub restart: bool,
    /// Call off its countdown or planned restart.
    pub cancel: bool,
    /// Say something to its players.
    pub talk: bool,
}

impl Manager {
    /// Its status, as the Servers page's column says it: `"RUNNING  up 1h 0m"`, `"RESTART IN 4m 10s"`, `"CRASHED -
    /// retry in 5s"`, `"FAULTED - tries again in 29m 00s"`, `"WAITING"`.
    pub fn status(&self, now: &Now) -> String {
        let up = self.uptime_at(now).map(format_duration).unwrap_or_default();
        match self.phase() {
            Phase::Idle if !self.config().errors.is_empty() => "CONFIG ERROR".into(),
            Phase::Idle if self.waiting().is_some() && self.record().wanted => "WAITING".into(),
            Phase::Idle => "stopped".into(),
            Phase::Launch => "STARTING".into(),
            Phase::Preparing => format!("PREPARING  {}", format_duration(now.mono.since(self.phase_since()))),
            Phase::Booting => format!("STARTING  {}", format_duration(now.mono.since(self.launched_at()))),
            Phase::Running if self.console_dropped(now) => format!("RUNNING  up {up} (RCON not connected)"),
            Phase::Running => format!("RUNNING  up {up}"),
            Phase::Countdown => {
                let countdown = self.countdown();
                let verb = if countdown.is_some_and(|c| c.coming_back) { "RESTART" } else { "STOP" };
                match countdown.filter(|c| !c.go).and_then(|c| c.target) {
                    Some(target) => format!("{verb} IN {}", format_duration(target.since(now.mono))),
                    None => format!("{verb} NOW"),
                }
            }
            Phase::Stopping if self.coming_back() => format!("RESTARTING - {}", self.restart_step().unwrap_or("stopping")),
            Phase::Stopping => "STOPPING".into(),
            Phase::Backoff => format!("CRASHED - retry in {}", format_duration(self.retry_in(now).unwrap_or_default())),
            Phase::Faulted => match self.retry_in(now) {
                Some(left) => format!("FAULTED - tries again in {}", format_duration(left)),
                None => "FAULTED - start it to retry".into(),
            },
            Phase::External => format!("RUNNING  up {up} - not started from here"),
        }
    }

    /// Its line's colour, the way an ODST's VISR marks what it sees ([`lore::VISR`]).
    pub fn colour(&self, now: &Now) -> Colour {
        match self.phase() {
            Phase::Idle if !self.config().errors.is_empty() => Colour::Red,
            Phase::Idle => match self.waiting() {
                Some(waiting) if self.record().wanted && waiting.why.starts_with("getting") => Colour::Cyan,
                Some(_) if self.record().wanted => Colour::Yellow,
                _ => Colour::Gray,
            },
            Phase::Launch | Phase::Preparing | Phase::Booting => Colour::Cyan,
            Phase::Running if self.console_dropped(now) || self.stop_failed().is_some() => Colour::Yellow,
            Phase::Running => Colour::Green,
            Phase::Countdown | Phase::Stopping => Colour::Magenta,
            Phase::Backoff | Phase::Faulted => Colour::Red,
            Phase::External => Colour::Yellow,
        }
    }

    /// The detail under its status: why it waits, why it's FAULTED and when it tries again, what's planned, the
    /// notes parts have put on it (one starting with `!` first).
    pub fn detail(&self, now: &Now) -> String {
        if let Some(error) = self.config().errors.last() {
            return format!("! {error}");
        }
        let (urgent, quiet): (Vec<&str>, Vec<&str>) = self.flags().partition(|flag| flag.starts_with('!'));
        match self.phase() {
            Phase::Idle if self.record().wanted && self.waiting().is_some() => {
                self.waiting().map(|w| w.why.clone()).unwrap_or_default()
            }
            Phase::Idle | Phase::Backoff => [urgent, quiet].concat().join("  |  "),
            Phase::Preparing => {
                format!("before it starts: {}", self.job_running().map_or("jobs", |job| job.label.as_str()))
            }
            Phase::Countdown => {
                let countdown = self.countdown();
                let verb = if countdown.is_some_and(|c| c.coming_back) { "restart" } else { "stop" };
                format!("{verb} reason: {}", countdown.map(|c| c.label()).unwrap_or_default())
            }
            Phase::Faulted => {
                let reason = self.record().fault_reason.clone().unwrap_or_default();
                match (self.record().retry_at, self.retry_due()) {
                    (Some(at), Some(due)) if self.record().wanted => format!(
                        "{reason}   next try at {} (in {}); starting it tries now",
                        now.clock_text(at),
                        format_duration(due.since(now.mono))
                    ),
                    _ => reason,
                }
            }
            Phase::External => {
                "stop it the way it was started, then start it here, to let the Superintendent restart it".into()
            }
            Phase::Running => {
                let mut bits: Vec<String> = urgent.iter().map(|s| s.to_string()).collect();
                if let Some(plan) = self.planned() {
                    let reason = if plan.reason.is_empty() { "no reason" } else { plan.reason.as_str() };
                    bits.push(format!("restart planned {}: {reason}", plan.when.words()));
                }
                let daily = self.next_daily_text(now);
                if !daily.is_empty() {
                    bits.push(daily);
                }
                bits.extend(quiet.iter().map(|s| s.to_string()));
                if let Some(age) = self.status_age(now) {
                    bits.push(format!("status {} s old", age.as_secs()));
                }
                bits.join("  |  ")
            }
            Phase::Launch | Phase::Booting | Phase::Stopping => String::new(),
        }
    }

    /// Which actions make sense now.
    pub fn can(&self) -> Can {
        let phase = self.phase();
        let console_countdown = self.countdown().is_some_and(|c| c.console);
        Can {
            start: matches!(phase, Phase::Idle | Phase::Faulted | Phase::Backoff),
            stop: matches!(
                phase,
                Phase::Running
                    | Phase::Booting
                    | Phase::Launch
                    | Phase::Backoff
                    | Phase::Faulted
                    | Phase::Stopping
                    | Phase::Preparing
            ) || (phase == Phase::Countdown && !console_countdown),
            restart: matches!(
                phase,
                Phase::Running | Phase::Countdown | Phase::Idle | Phase::Faulted | Phase::Backoff | Phase::Stopping
            ),
            cancel: phase == Phase::Countdown || self.planned().is_some(),
            talk: phase.is_up(),
        }
    }

    /// Running, but its console has been gone a while (it plays on: the process is what says it's up).
    fn console_dropped(&self, now: &Now) -> bool {
        !self.reachable_at(now) && now.mono.since(self.phase_since()) > NOT_CONNECTED_SHOWN
    }
}
