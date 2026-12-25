//! F1: a server restarted again and again. There's no cap (until 0.6.0 a budget FAULTED it, taking players off a
//! working server): the restarts carry on, and an alert goes to the GUI and to Discord.

use std::time::Duration;

use superintendent::jiff::Timestamp;
use superintendent::{Level, MANY_RESTARTS, Now};

use crate::io::{Effect, Event, log};

/// Restarts in the last hour that raise the alert (F1: "alert at 6 in an hour"): Huragok's own automatic ones and its
/// crashes' (decided 22 December 2026), as the Superintendent counts them ([`MANY_RESTARTS`]).
pub const ALERT_AT: usize = MANY_RESTARTS;
/// While the restarts carry on, the alert is raised again this often, never more (kept through Huragok's restart:
/// X6).
pub const REPEAT: Duration = Duration::from_secs(3600);

const HOUR: Duration = Duration::from_secs(3600);

/// One server's restart-loop alert. Pure: shown the server's restarts (the `restarts` table, wall times),
/// it says when to raise the alert and when it's over. What it keeps ([`RestartAlert::raised_at`]) goes in the
/// database, so Huragok's own restart doesn't raise it again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestartAlert {
    /// When it was last raised, on the wall clock (it's stored), while the loop lasts.
    raised_at: Option<Timestamp>,
}

impl RestartAlert {
    /// With what was kept: when it was last raised, if the loop was still on.
    pub fn new(raised_at: Option<Timestamp>) -> RestartAlert {
        RestartAlert { raised_at }
    }

    /// When it was last raised, while the loop lasts: what's kept.
    pub fn raised_at(&self) -> Option<Timestamp> {
        self.raised_at
    }

    /// Look at the server's restarts (any order; only the last hour's count): raise the alert when they
    /// reach [`ALERT_AT`] in an hour, again every [`REPEAT`] while they stay there, and say once when they've calmed
    /// down.
    pub fn look(&mut self, restarts: &[Timestamp], now: &Now) -> Vec<Effect> {
        let count = restarts.iter().filter(|at| **at <= now.wall && now.since(**at) < HOUR).count();
        let mut out = Vec::new();
        if count >= ALERT_AT {
            // A clock set back (a raise "in the future") counts as long ago: the alert is never held up by it.
            let due = self.raised_at.is_none_or(|at| at > now.wall || now.since(at) >= REPEAT);
            if due {
                self.raised_at = Some(now.wall);
                out.push(log(
                    Level::Warning,
                    format!(
                        "restarted {count} times in the last hour, by Huragok or after a crash: its history says why \
                         each time. It keeps being started again"
                    ),
                ));
                out.push(Effect::Event(Event::RestartLoop { count }));
            }
        } else if self.raised_at.take().is_some() {
            out.push(log(Level::Info, format!("the restarts have calmed down: {count} in the last hour")));
            out.push(Effect::Event(Event::RestartLoopOver { count }));
        }
        out
    }
}
