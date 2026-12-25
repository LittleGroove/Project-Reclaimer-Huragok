//! What deserves attention, as the window's alerts have it (the guide's Alerts): a server's game crashing, a server
//! going FAULTED, a server restarted again and again, a player calling for staff, a finding to review. Each is read
//! from the event's kind as Huragok wrote it, never from the words in a line; only what happens while the console is
//! open counts (what was there as it opened, or a line more than 2 minutes late, is history). Each counts as unseen
//! on the Alerts tab until the Alerts page is looked at; the level beside the tabs is ALERT while any is unseen and
//! for 15 seconds after the last, LOOK HERE while something needs a look, else ALL CLEAR. No sound, no banner: a
//! terminal has the tab's count and the level.

use service::feed::EventLine;
use service::ipc::Row;

use crate::model::Model;

/// The event kinds that are alerts, as Huragok writes them (the window's `alerts`).
pub const KINDS: [(&str, &str); 5] = [
    ("crash", "crashed"),
    ("faulted", "FAULTED"),
    ("server.restart_loop", "restarted again and again"),
    ("call", "a call for staff"),
    ("finding", "a finding to review"),
];

/// Lines older than this when they arrive are history: no alert (the window's 2 minutes).
pub const HISTORY: i64 = 120;
/// The level stays at ALERT this long after the last alert, even once seen (the window's 15 s).
pub const RECENT: f64 = 15.0;
/// Alerts kept, the newest.
pub const KEPT: usize = 500;

/// One alert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    /// When, seconds since 1970.
    pub time: i64,
    /// Its kind's word (`crashed`, `a call for staff`).
    pub what: &'static str,
    /// The server it's about.
    pub server: Option<i64>,
    /// Its name.
    pub server_name: String,
    /// What Huragok said of it.
    pub text: String,
    /// Looked at.
    pub seen: bool,
}

/// How it stands: the one word beside the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Nothing needs anyone.
    Clear,
    /// Something to look at.
    LookHere,
    /// Something unseen, or an alert in the last few seconds.
    Alert,
}

impl Level {
    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            Level::Clear => "ALL CLEAR",
            Level::LookHere => "LOOK HERE",
            Level::Alert => "ALERT",
        }
    }
}

/// The alerts raised since the console opened.
#[derive(Debug, Default)]
pub struct Alerts {
    /// Every alert, oldest first.
    pub list: Vec<Alert>,
    primed: bool,
    seen_event: i64,
    /// When the last came, on the console's clock.
    last: Option<f64>,
}

impl Alerts {
    /// What's new in what came in, `wall` the time now in seconds since 1970 and `now` on the console's clock: how many
    /// alerts were raised.
    pub fn take(&mut self, model: &Model, wall: i64, now: f64) -> usize {
        if !model.up() || model.snapshot.is_none() {
            self.primed = false; // lost: whatever comes when it's back is history again
            return 0;
        }
        let newest = model.events.back().map_or(0, |event| event.id);
        if !self.primed {
            self.primed = true;
            self.seen_event = self.seen_event.max(newest);
            return 0;
        }
        let mut raised = 0;
        for event in model.events.iter().filter(|event| event.id > self.seen_event) {
            if wall - event.time > HISTORY {
                continue;
            }
            if let Some(what) = what_of(event) {
                self.list.push(Alert {
                    time: event.time,
                    what,
                    server: event.server,
                    server_name: event.server_name.clone(),
                    text: event.text.clone(),
                    seen: false,
                });
                raised += 1;
            }
        }
        self.seen_event = self.seen_event.max(newest);
        if raised > 0 {
            self.last = Some(now);
            let over = self.list.len().saturating_sub(KEPT);
            self.list.drain(..over);
        }
        raised
    }

    /// How many aren't seen yet.
    pub fn unseen(&self) -> usize {
        self.list.iter().filter(|alert| !alert.seen).count()
    }

    /// Every alert seen (the Alerts page is looked at).
    pub fn see_all(&mut self) {
        self.list.iter_mut().for_each(|alert| alert.seen = true);
    }

    /// The level now, and what it's about.
    pub fn level(&self, now: f64, rows: &[Row], answering: bool) -> (Level, String) {
        let unseen = self.unseen();
        if unseen > 0 {
            return (Level::Alert, format!("{} unseen (the Alerts page)", unseen));
        }
        if let Some(at) = self.last
            && now - at < RECENT
        {
            return (Level::Alert, format!("an alert {}s ago", (now - at).max(0.0) as u64));
        }
        if !answering {
            return (Level::LookHere, "Huragok isn't answering".into());
        }
        let mut reasons: Vec<String> = Vec::new();
        for row in rows {
            let phase = match row.phase.as_str() {
                "faulted" => Some("is FAULTED"),
                "backoff" => Some("crashed"),
                "launch" | "preparing" | "booting" => Some("is starting"),
                "countdown" | "stopping" | "restarting" => Some("is restarting"),
                _ if row.config_error => Some("has a mistake in its settings"),
                _ => None,
            };
            if let Some(words) = phase {
                reasons.push(format!("{} {words}", row.name));
            }
            match service::clearance::to_look_at(row) {
                0 => {}
                1 => reasons.push(format!("1 warning open on {}", row.name)),
                n => reasons.push(format!("{n} warnings open on {}", row.name)),
            }
        }
        if !reasons.is_empty() {
            let more = if reasons.len() > 2 { format!(" (and {} more)", reasons.len() - 2) } else { String::new() };
            return (Level::LookHere, format!("{}{more}", reasons[..reasons.len().min(2)].join(" · ")));
        }
        (Level::Clear, String::new())
    }
}

/// The alert an event is, if it's one: a crash, a fault or a restart loop on a server (the Superintendent's), a call
/// for staff or a finding (Vergil's).
fn what_of(event: &EventLine) -> Option<&'static str> {
    let (kind, what) = KINDS.iter().find(|(kind, _)| *kind == event.kind)?;
    match *kind {
        "call" | "finding" => (event.part == "VRGL").then_some(*what),
        _ => event.server.is_some().then_some(*what),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Connection;
    use service::feed::Snapshot;

    fn event(id: i64, time: i64, kind: &str, part: &str, server: Option<i64>) -> EventLine {
        EventLine { id, time, part: part.into(), level: "error".into(), server, server_name: "Alpha".into(), kind: kind.into(), text: format!("{kind} {id}") }
    }

    #[test]
    fn only_what_happens_while_open_raises_and_the_page_sees_it() {
        let mut model = Model { connection: Connection::Up, snapshot: Some(Snapshot::default()), ..Model::default() };
        model.events.push_back(event(1, 1000, "crash", "SUPT", Some(1)));
        let mut alerts = Alerts::default();
        assert_eq!(alerts.take(&model, 1000, 0.0), 0, "there as it opened: history");
        model.events.push_back(event(2, 1010, "crash", "SUPT", Some(1)));
        model.events.push_back(event(3, 1010, "call", "VRGL", None));
        model.events.push_back(event(4, 1010, "call", "SUPT", None));
        model.events.push_back(event(5, 800, "faulted", "SUPT", Some(1)));
        model.events.push_back(event(6, 1010, "start", "SUPT", Some(1)));
        assert_eq!(alerts.take(&model, 1010, 5.0), 2, "a crash and Vergil's call; never a late line or another kind");
        assert_eq!(alerts.level(6.0, &[], true).0, Level::Alert);
        alerts.see_all();
        assert_eq!(alerts.level(6.0, &[], true).1, "an alert 1s ago");
        assert_eq!(alerts.level(30.0, &[], true).0, Level::Clear);
        assert_eq!(alerts.level(30.0, &[], false), (Level::LookHere, "Huragok isn't answering".into()));
        let crashed = Row { name: "Alpha".into(), phase: "backoff".into(), ..Row::default() };
        assert_eq!(alerts.level(30.0, &[crashed], true), (Level::LookHere, "Alpha crashed".into()));
    }
}
