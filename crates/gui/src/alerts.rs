//! What deserves attention, and how the window says so: the alert level (ALL CLEAR, LOOK HERE, ALERT in Huragok's
//! VISR words, a lamp at the end of the page tabs), unseen counts on the tabs and on each server's row, toasts (slim
//! signs headed by the face and the lore's words), and the crash banner (a sign board across every page).
//!
//! [`Watch`] reads what changed in what the service sent (who joined, who was muted, kicked or banned, which server
//! crashed, is FAULTED or keeps being restarted, who called for staff) from structured facts only: the snapshot's
//! players and what's in force, and each event's kind as Huragok wrote it, never the words in a line. What was already
//! there as the window opened is history: no reaction, no alert.
//!
//! Behaviour from ONI RCON's spec, `design/oni-rcon/01` §13-17 and `03` ("Alert state"): an alert counts as unseen
//! unless its place is being looked at, clears as it's looked at, and keeps the level at ALERT for 15 s after it even
//! once seen. A server's alerts are seen as its server is opened; a call for staff, counted on the Players tab, also
//! as the Players page is (as the spec's feed sees every station's), and a call with no server is counted there too.

use std::collections::{HashMap, HashSet, VecDeque};

use eframe::egui::Color32;
use lore::{Colour, Face, Page};
use service::ipc::Row;

use crate::model::Model;
use crate::theme::{Happened, Theme};

// ---- what happened -------------------------------------------------------------------------------------------------

/// Something the window noticed in what came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happening {
    /// A player joined: their name, and the server's.
    Join {
        /// Their name.
        name: String,
        /// The server's name.
        server: String,
    },
    /// Someone was muted, kicked or banned (now in force).
    Moderated {
        /// What: a mute, kick or ban.
        what: Happened,
        /// Who.
        name: String,
        /// By whom (`Vergil` for the word rules).
        by: String,
        /// Why, if said.
        reason: String,
    },
    /// A server's game crashed (Huragok tries again).
    Crash {
        /// The server.
        server: i64,
        /// Its name.
        name: String,
        /// What Huragok said of it.
        text: String,
    },
    /// A server is FAULTED (Huragok stopped trying).
    Faulted {
        /// The server.
        server: i64,
        /// Its name.
        name: String,
        /// What Huragok said of it.
        text: String,
    },
    /// A server was restarted again and again (6 in an hour): Huragok keeps restarting it.
    RestartLoop {
        /// The server.
        server: i64,
        /// Its name.
        name: String,
        /// What Huragok said of it.
        text: String,
    },
    /// A player called for staff.
    Call {
        /// The server.
        server: Option<i64>,
        /// Its name.
        name: String,
        /// What Vergil said of it.
        text: String,
    },
    /// Vergil noticed something for staff to review (D35: kick votes, a kill rate, the anti-cheat; a call or an
    /// accusation is a [`Happening::Call`]).
    Finding {
        /// The server.
        server: Option<i64>,
        /// Its name.
        name: String,
        /// What Vergil said of it.
        text: String,
    },
}

/// The event kinds that are alerts, as Huragok writes them: a crash and a fault (the Superintendent's, its history's
/// words), a restart loop (the watchdog's restart alert, 6 restarts in an hour), and a call for staff (Vergil's).
pub const CRASH: &str = "crash";
/// See [`CRASH`].
pub const FAULTED: &str = "faulted";
/// See [`CRASH`].
pub const RESTART_LOOP: &str = "server.restart_loop";
/// See [`CRASH`].
pub const CALL: &str = "call";
/// A finding to review (D35), Vergil's: counted on the Moderation tab.
pub const FINDING: &str = "finding";

/// What's been read of what came in, so each change is noticed once.
#[derive(Debug, Default)]
pub struct Watch {
    /// Something came in since the service was last reached: what was there then is history.
    primed: bool,
    /// Events taken by the model when last looked (`Model::taken`): what's new is what came after, whatever its id (a
    /// Huragok put back on its copy of the database writes ids again from below, G11).
    seen_events: u64,
    snapshots: u64,
    players: HashSet<(String, String)>,
    in_force: HashSet<(String, i64)>,
}

impl Watch {
    /// What changed since the last look; `wall` is the time now in seconds since 1970 (events older than the
    /// theme's history when they arrive are history too).
    pub fn take(&mut self, theme: &Theme, model: &Model, wall: i64) -> Vec<Happening> {
        let mut happened = Vec::new();
        let Some(snapshot) = model.snapshot.as_ref().filter(|_| model.up()) else {
            // Lost: whatever comes when it's back is history again
            self.primed = false;
            return happened;
        };
        let players: HashSet<(String, String)> = snapshot.players.iter().map(|p| (p.server.clone(), p.id.clone())).collect();
        let in_force: HashSet<(String, i64)> = snapshot.in_force.iter().map(|f| (f.kind.clone(), f.id)).collect();
        if !self.primed {
            self.primed = true;
            self.seen_events = model.taken;
            self.snapshots = model.snapshots;
            self.players = players;
            self.in_force = in_force;
            return happened;
        }
        if model.snapshots != self.snapshots {
            self.snapshots = model.snapshots;
            for player in &snapshot.players {
                if !self.players.contains(&(player.server.clone(), player.id.clone())) {
                    happened.push(Happening::Join { name: player.name.clone(), server: player.server.clone() });
                }
            }
            for entry in &snapshot.in_force {
                if self.in_force.contains(&(entry.kind.clone(), entry.id)) {
                    continue;
                }
                let what = match entry.kind.as_str() {
                    "mute" => Happened::Mute,
                    "kick" => Happened::Kick,
                    "ban" => Happened::Ban,
                    _ => continue,
                };
                let name = if entry.name.is_empty() { "someone".to_string() } else { entry.name.clone() };
                happened.push(Happening::Moderated { what, name, by: entry.by.clone(), reason: entry.reason.clone() });
            }
            self.players = players;
            self.in_force = in_force;
        }
        let new = usize::try_from(model.taken.saturating_sub(self.seen_events)).unwrap_or(usize::MAX).min(model.events.len());
        for event in model.events.iter().skip(model.events.len() - new) {
            if wall - event.time > theme.time.history {
                continue;
            }
            let name = event.server_name.clone();
            match (event.kind.as_str(), event.server) {
                (CRASH, Some(server)) => happened.push(Happening::Crash { server, name, text: event.text.clone() }),
                (FAULTED, Some(server)) => happened.push(Happening::Faulted { server, name, text: event.text.clone() }),
                (RESTART_LOOP, Some(server)) => happened.push(Happening::RestartLoop { server, name, text: event.text.clone() }),
                (CALL, server) if event.part == "VRGL" => happened.push(Happening::Call { server, name, text: event.text.clone() }),
                (FINDING, server) if event.part == "VRGL" => happened.push(Happening::Finding { server, name, text: event.text.clone() }),
                _ => {}
            }
        }
        self.seen_events = model.taken;
        happened
    }
}

// ---- the alert level -----------------------------------------------------------------------------------------------

/// How it stands: the window's one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Nothing needs anyone.
    Clear,
    /// Something to look at: a server starting, restarting, crashed or FAULTED, a warning open.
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

    /// Its colour (the VISR's).
    pub const fn colour(self, theme: &Theme) -> Color32 {
        match self {
            Level::Clear => theme.green,
            Level::LookHere => theme.yellow,
            Level::Alert => theme.red,
        }
    }
}

/// What raises an alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A server's game crashed.
    Crash,
    /// A server is FAULTED.
    Faulted,
    /// A server was restarted again and again.
    RestartLoop,
    /// A player called for staff.
    Call,
    /// A finding to review (D35).
    Finding,
}

impl Kind {
    /// The page whose tab counts it.
    pub const fn page(self) -> Page {
        match self {
            Kind::Crash | Kind::Faulted | Kind::RestartLoop => Page::Servers,
            Kind::Call => Page::Players,
            Kind::Finding => Page::Moderation,
        }
    }

    fn words(self, count: u32) -> String {
        match (self, count) {
            (Kind::Crash, 1) => "crashed".into(),
            (Kind::Crash, n) => format!("crashed {n} times"),
            (Kind::Faulted, _) => "is FAULTED".into(),
            (Kind::RestartLoop, _) => "keeps being restarted".into(),
            (Kind::Call, 1) => "a call for staff".into(),
            (Kind::Call, n) => format!("{n} calls for staff"),
            (Kind::Finding, 1) => "a finding to review".into(),
            (Kind::Finding, n) => format!("{n} findings to review"),
        }
    }
}

/// A toast: a slim sign headed by a face and the lore's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// Its face.
    pub face: Face,
    /// A notice's key in the lore (`""` for none).
    pub notice: &'static str,
    /// Its title: `Snipers · a call for staff`.
    pub title: String,
    /// The plain words.
    pub text: String,
    /// Its colour's meaning.
    pub colour: Colour,
    /// When it came (the window's clock).
    pub born: f64,
    /// How long it lasts.
    pub life: f64,
}

/// The crash banner, across every page.
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    /// The server it's about.
    pub server: Option<i64>,
    /// Its face.
    pub face: Face,
    /// The server's name.
    pub name: String,
    /// What Huragok said.
    pub text: String,
    /// When it came.
    pub born: f64,
}

/// Unseen alerts, the last alert's time, the toasts and the banner.
#[derive(Debug, Default)]
pub struct Alerts {
    /// By server (none for a call with no server) and kind.
    unseen: HashMap<(Option<i64>, Kind), u32>,
    names: HashMap<i64, String>,
    last: Option<f64>,
    /// Toasts showing, oldest first.
    pub toasts: VecDeque<Toast>,
    /// The crash banner, if one is up.
    pub banner: Option<Banner>,
    /// Alerts raised since the sound was last played.
    pub sound_due: u32,
}

impl Alerts {
    /// An alert of `kind` on `server` (if it has one) at `now`: the level goes to ALERT, the alert sound is due (a
    /// finding to review is quiet: it waits for staff, and a busy server makes many), and it counts as unseen unless
    /// that server is the one open (`looking_at`).
    pub fn raise(&mut self, kind: Kind, server: Option<(i64, &str)>, looking_at: Option<i64>, now: f64) {
        self.last = Some(now);
        if kind != Kind::Finding {
            self.sound_due += 1;
        }
        let id = server.map(|(id, name)| {
            self.names.insert(id, name.to_string());
            id
        });
        if id.is_none() || looking_at != id {
            *self.unseen.entry((id, kind)).or_default() += 1;
        }
    }

    /// The server opened: its alerts are seen, and its banner goes.
    pub fn seen(&mut self, server: i64) {
        self.unseen.retain(|(id, _), _| *id != Some(server));
        if self.banner.as_ref().is_some_and(|b| b.server == Some(server)) {
            self.banner = None;
        }
    }

    /// Every alert of `kind` seen, wherever it was counted: the page whose tab counts it is being looked at (the
    /// Players page, for calls for staff).
    pub fn seen_kind(&mut self, kind: Kind) {
        self.unseen.retain(|(_, k), _| *k != kind);
    }

    /// Unseen alerts on a server.
    pub fn unseen_on(&self, server: i64) -> u32 {
        self.unseen.iter().filter(|((id, _), _)| *id == Some(server)).map(|(_, n)| n).sum()
    }

    /// Unseen alerts a page's tab counts.
    pub fn unseen_for(&self, page: Page) -> u32 {
        self.unseen.iter().filter(|((_, kind), _)| kind.page() == page).map(|(_, n)| n).sum()
    }

    /// Every unseen alert.
    pub fn unseen(&self) -> u32 {
        self.unseen.values().sum()
    }

    /// A toast; past the theme's most at once, the oldest goes.
    pub fn toast(&mut self, theme: &Theme, toast: Toast) {
        self.toasts.push_back(toast);
        while self.toasts.len() > theme.time.toasts_at_once {
            self.toasts.pop_front();
        }
    }

    /// The boot ended at `now` (L2): what came while it played counts from now, so a toast or the banner raised behind
    /// it shows for its whole time, and the level stays at ALERT its while after. Nothing is lost or hidden for good.
    pub fn hold_until(&mut self, now: f64) {
        for toast in &mut self.toasts {
            toast.born = toast.born.max(now);
        }
        if let Some(banner) = &mut self.banner {
            banner.born = banner.born.max(now);
        }
        self.last = self.last.map(|at| at.max(now));
    }

    /// Toasts and the banner that have had their time, gone.
    pub fn tick(&mut self, theme: &Theme, now: f64) {
        self.toasts.retain(|toast| now < toast.born + toast.life);
        if self.banner.as_ref().is_some_and(|b| now >= b.born + theme.time.banner) {
            self.banner = None;
        }
    }

    /// Whether anything moves (a toast's fuse, the level's recent window), so the window draws again soon.
    pub fn moving(&self, theme: &Theme, now: f64) -> bool {
        !self.toasts.is_empty() || self.banner.is_some() || self.last.is_some_and(|at| now - at < theme.time.alert_recent)
    }

    /// The level now, and what it says about why. `rows` are the servers; `answering` false when the service isn't.
    pub fn level(&self, theme: &Theme, now: f64, rows: &[Row], answering: bool) -> (Level, String) {
        let unseen = self.unseen();
        if unseen > 0 {
            let mut by_server: Vec<(String, Vec<String>)> = Vec::new();
            let mut keys: Vec<&(Option<i64>, Kind)> = self.unseen.keys().collect();
            keys.sort_by_key(|(id, kind)| (*id, *kind as u8));
            for key in keys {
                let name = key.0.and_then(|id| self.names.get(&id).cloned()).unwrap_or_default();
                let words = key.1.words(self.unseen[key]);
                match by_server.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, list)) => list.push(words),
                    None => by_server.push((name, vec![words])),
                }
            }
            let what: Vec<String> = by_server
                .into_iter()
                .map(|(name, list)| if name.is_empty() { list.join(", ") } else { format!("{name}: {}", list.join(", ")) })
                .collect();
            let calls = self.unseen.keys().filter(|(_, kind)| *kind == Kind::Call).count();
            let findings = self.unseen.keys().filter(|(_, kind)| *kind == Kind::Finding).count();
            let how = if calls == self.unseen.len() {
                "the Players page sees them"
            } else if findings == self.unseen.len() {
                "the Moderation page sees them"
            } else if calls > 0 && findings > 0 {
                "each clears as you open its server, a call for staff on the Players page too, a finding on the Moderation page"
            } else if calls > 0 {
                "each clears as you open its server, a call for staff on the Players page too"
            } else if findings > 0 {
                "each clears as you open its server, a finding on the Moderation page too"
            } else {
                "each clears as you open its server"
            };
            return (Level::Alert, format!("{unseen} unseen ({}) · {how}", what.join("; ")));
        }
        if let Some(at) = self.last
            && now - at < theme.time.alert_recent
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
            let open = row.warnings.len() + row.raised.iter().filter(|w| !w.dismissed && w.wrong()).count();
            match open {
                0 => {}
                1 => reasons.push(format!("1 warning open on {}", row.name)),
                n => reasons.push(format!("{n} warnings open on {}", row.name)),
            }
        }
        if !reasons.is_empty() {
            let more = if reasons.len() > 2 { format!(" (and {} more)", reasons.len() - 2) } else { String::new() };
            return (Level::LookHere, format!("{}{more}", reasons[..reasons.len().min(2)].join(" · ")));
        }
        let up = rows.iter().filter(|r| matches!(r.phase.as_str(), "running" | "external")).count();
        (Level::Clear, format!("{up} of {} servers up · nothing unseen", rows.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::current;

    fn row(name: &str, phase: &str) -> Row {
        Row { id: 0, name: name.into(), phase: phase.into(), ..Row::default() }
    }

    #[test]
    fn the_level_is_alert_while_anything_is_unseen_and_for_a_while_after_then_look_here_then_all_clear() {
        let theme = current();
        let mut alerts = Alerts::default();
        let rows = [row("Big Team", "running"), row("Snipers", "running"), Row { id: 3, ..row("Swat", "backoff") }];
        assert_eq!(alerts.level(theme, 0.0, &rows, true).0, Level::LookHere, "Swat crashed: look here");
        alerts.raise(Kind::Call, Some((2, "Snipers")), None, 10.0);
        alerts.raise(Kind::Call, Some((2, "Snipers")), None, 11.0);
        alerts.raise(Kind::Crash, Some((3, "Swat")), None, 12.0);
        let (level, says) = alerts.level(theme, 13.0, &rows, true);
        assert_eq!(level, Level::Alert);
        assert_eq!(says, "3 unseen (Snipers: 2 calls for staff; Swat: crashed) · each clears as you open its server, a call for staff on the Players page too");
        assert_eq!((alerts.unseen_for(Page::Servers), alerts.unseen_for(Page::Players)), (1, 2));
        assert_eq!(alerts.unseen_on(2), 2);
        assert_eq!(alerts.sound_due, 3);
        // Opening a server sees its alerts
        alerts.seen(2);
        alerts.seen(3);
        assert_eq!(alerts.unseen(), 0);
        assert_eq!(alerts.level(theme, 20.0, &rows, true).0, Level::Alert, "an alert under 15 s ago still says ALERT");
        assert_eq!(alerts.level(theme, 27.5, &rows, true).0, Level::LookHere, "Swat is still crashed");
        let fine = [row("Big Team", "running"), row("Snipers", "idle")];
        assert_eq!(alerts.level(theme, 30.0, &fine, true), (Level::Clear, "1 of 2 servers up · nothing unseen".into()));
        assert_eq!(alerts.level(theme, 30.0, &fine, false).0, Level::LookHere);
    }

    #[test]
    fn an_alert_on_the_server_open_is_seen_at_once_and_the_banner_goes_as_its_server_is_opened() {
        let mut alerts = Alerts::default();
        alerts.raise(Kind::Crash, Some((3, "Swat")), Some(3), 1.0);
        assert_eq!(alerts.unseen(), 0);
        alerts.banner = Some(Banner { server: Some(3), face: Face::Sad, name: "Swat".into(), text: "crashed".into(), born: 1.0 });
        alerts.tick(current(), 30.0);
        assert!(alerts.banner.is_some());
        alerts.tick(current(), 31.0);
        assert!(alerts.banner.is_none(), "the banner's 30 s are over");
        alerts.banner = Some(Banner { server: Some(3), face: Face::Sad, name: "Swat".into(), text: "crashed".into(), born: 40.0 });
        alerts.seen(3);
        assert!(alerts.banner.is_none());
    }

    #[test]
    fn calls_for_staff_are_seen_on_the_players_page_and_one_with_no_server_is_counted_there_too() {
        let theme = current();
        let mut alerts = Alerts::default();
        alerts.raise(Kind::Call, Some((2, "Snipers")), None, 1.0);
        alerts.raise(Kind::Call, None, None, 2.0);
        alerts.raise(Kind::RestartLoop, Some((3, "Swat")), None, 3.0);
        assert_eq!((alerts.unseen_for(Page::Players), alerts.unseen_for(Page::Servers)), (2, 1));
        assert_eq!((alerts.unseen_on(2), alerts.unseen_on(3)), (1, 1));
        let (_, says) = alerts.level(theme, 4.0, &[], true);
        assert_eq!(says, "3 unseen (a call for staff; Snipers: a call for staff; Swat: keeps being restarted) · each clears as you open its server, a call for staff on the Players page too");
        // The Players page looked at: every call seen, the server's own row's too; the restart loop waits for Swat
        alerts.seen_kind(Kind::Call);
        assert_eq!((alerts.unseen_for(Page::Players), alerts.unseen_on(2), alerts.unseen()), (0, 0, 1));
        alerts.seen(3);
        assert_eq!(alerts.unseen(), 0);
        // Calls alone: the Players page is what sees them
        alerts.raise(Kind::Call, None, Some(2), 5.0);
        assert_eq!(alerts.unseen(), 1, "a call with no server is never the open server's");
        assert_eq!(alerts.level(theme, 6.0, &[], true).1, "1 unseen (a call for staff) · the Players page sees them");
    }

    #[test]
    fn a_finding_to_review_is_counted_on_the_moderation_tab_and_seen_as_that_page_is() {
        let theme = current();
        let mut alerts = Alerts::default();
        alerts.raise(Kind::Finding, Some((2, "Snipers")), None, 1.0);
        alerts.raise(Kind::Call, Some((2, "Snipers")), None, 2.0);
        assert_eq!((alerts.unseen_for(Page::Moderation), alerts.unseen_for(Page::Players)), (1, 1));
        let (_, says) = alerts.level(theme, 3.0, &[], true);
        assert_eq!(says, "2 unseen (Snipers: a call for staff, a finding to review) · each clears as you open its server, a call for staff on the Players page too, a finding on the Moderation page");
        alerts.seen_kind(Kind::Finding);
        assert_eq!((alerts.unseen_for(Page::Moderation), alerts.unseen()), (0, 1));
        alerts.raise(Kind::Finding, None, None, 4.0);
        alerts.seen_kind(Kind::Call);
        assert_eq!(alerts.level(theme, 5.0, &[], true).1, "1 unseen (a finding to review) · the Moderation page sees them");
    }

    #[test]
    fn toasts_go_when_their_time_is_up_and_the_oldest_goes_past_six() {
        let theme = current();
        let mut alerts = Alerts::default();
        for i in 0..8 {
            let toast = Toast { face: Face::Happy, notice: "", title: format!("t{i}"), text: String::new(), colour: Colour::Cyan, born: i as f64, life: 6.0 };
            alerts.toast(theme, toast);
        }
        assert_eq!(alerts.toasts.len(), 6);
        assert_eq!(alerts.toasts[0].title, "t2");
        alerts.tick(theme, 9.5);
        assert_eq!(alerts.toasts.front().map(|t| t.title.as_str()), Some("t4"));
    }
}
