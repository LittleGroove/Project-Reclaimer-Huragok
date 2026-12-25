//! The keepalive: a server that has stopped responding, its status.json and its console both quiet. Ported from the
//! Python version's `servers/keepalive.py`. A slow server that still answers is the watchdog's.

use std::time::Duration;

use superintendent::{Answer, Level, Manager, Mono, Now, Phase, Restart, When};

use crate::io::{Effect, Event, log};
use crate::settings::KeepaliveSettings;

/// The same run still hung this long after its restart was asked for: ask again.
pub const RETRY: Duration = Duration::from_secs(600);
/// What players and the history read when it restarts a hung server.
pub const REASON: &str = "not responding";

/// What the keepalive looks at for one server, each time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// Its phase: judged only while up and not mid-flight (running, or started some other way).
    pub phase: Phase,
    /// How long its console and its status.json have both been silent ([`Manager::quiet_for`]); `None` before
    /// either was ever heard.
    pub quiet: Option<Duration>,
    /// How old its status.json was at the last read; `None` while none has been read.
    pub status_age: Option<Duration>,
    /// How often it writes status.json, as measured ([`crate::Cadence::every`]); `None` before it's known.
    pub cadence: Option<Duration>,
}

impl Look {
    /// From its manager at `now`, with what the status reader knows.
    pub fn of(manager: &Manager, now: &Now, status_age: Option<Duration>, cadence: Option<Duration>) -> Look {
        Look { phase: manager.phase(), quiet: manager.quiet_for(now), status_age, cadence }
    }
}

/// Whether a run up `up_for` is hung: its console and its status.json both quiet for longer than `limit`, counted
/// from the run's own start, so nothing from the run before counts against it, and one that freezes before it
/// writes anything is still found (the live server froze twice in a row that way: 76 minutes, then 2 s into the next
/// start). Never on nothing at all: with nothing ever heard, or only a console of the run before and no status.json
/// ever, there's no signal, and that alone mustn't restart it in a loop.
pub fn is_hung(quiet: Option<Duration>, status_age: Option<Duration>, up_for: Duration, limit: Duration) -> bool {
    let Some(quiet) = quiet else { return false };
    let heard_this_run = quiet < up_for;
    if !heard_this_run && status_age.is_none() {
        return false;
    }
    quiet.min(up_for) > limit
}

/// One server's keepalive. Pure: shown the server each `check_seconds`, it says what to do.
#[derive(Clone, Debug)]
pub struct Keepalive {
    settings: KeepaliveSettings,
    hung: bool,
    /// When this run was first seen up, on the monotonic clock.
    up_since: Option<Mono>,
    /// The run it last acted on (its `up_since`), and when.
    acted: Option<(Mono, Mono)>,
}

impl Keepalive {
    /// A keepalive for one server.
    pub fn new(settings: KeepaliveSettings) -> Keepalive {
        Keepalive { settings, hung: false, up_since: None, acted: None }
    }

    /// Its settings changed.
    pub fn set_settings(&mut self, settings: KeepaliveSettings) {
        self.settings = settings;
    }

    /// Its settings.
    pub fn settings(&self) -> &KeepaliveSettings {
        &self.settings
    }

    /// Hung, as last looked at.
    pub fn hung(&self) -> bool {
        self.hung
    }

    /// Look at the server: hung, responding again, and a restart once a run (again after [`RETRY`] if that run is
    /// still hung).
    pub fn check(&mut self, look: &Look, now: &Now) -> Vec<Effect> {
        let mut out = Vec::new();
        if look.phase.is_busy() || !look.phase.is_up() {
            self.up_since = None;
            return out;
        }
        let since = *self.up_since.get_or_insert(now.mono);
        let limit = self.settings.hang(look.cadence);
        if is_hung(look.quiet, look.status_age, now.mono.since(since), limit) {
            if !self.hung {
                self.hung = true;
                let written = match look.status_age {
                    Some(age) => format!("status.json last written {:.0} s ago", age.as_secs_f64()),
                    None => "no status.json read".to_string(),
                };
                out.push(log(Level::Error, format!("not responding: {written}, RCON quiet")));
                out.push(Effect::Event(Event::Hung { status_age: look.status_age }));
            }
            if self.settings.act {
                let same_run = self.acted.is_some_and(|(run, at)| run == since && now.mono.since(at) < RETRY);
                if !same_run {
                    self.acted = Some((since, now.mono));
                    out.push(Effect::Restart(Restart {
                        when: When::Now,
                        countdown: Some(0),
                        reason: REASON.to_string(),
                        manual: false,
                        // Hung: a settings file `dedicated check` refuses stops it, never leaves it hung (decided 22 December 2026)
                        not_working: true,
                        ..Restart::default()
                    }));
                }
            }
        } else if self.hung {
            self.hung = false;
            out.push(log(Level::Info, "responding again"));
            out.push(Effect::Event(Event::Recovered));
        }
        out
    }

    /// The manager's answer to a restart this keepalive asked for: one it couldn't do is said.
    pub fn answered(&mut self, answer: &Answer) -> Vec<Effect> {
        if answer.ok { Vec::new() } else { vec![log(Level::Warning, format!("can't restart it: {}", answer.message))] }
    }
}
