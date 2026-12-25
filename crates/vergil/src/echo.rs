//! Echoes (X12): a server announces every moderation command it carries out, Huragok's own included. What Huragok
//! sent is matched to its announcement **one for one, never by time**, so an announcement is never taken for a new
//! action: not a ban put on every server again, not an unban undone (the simulation's B5, 26 October 2026: a server
//! frozen with its console up carried out a held ban a minute late, past the 15 s window then used, and it went on
//! every server again).
//!
//! - Marked as it's sent, before the reply: the announcement can come first.
//! - The first announcement uses a mark up, so a later one (someone banning the same player there again) is new.
//! - A refusal unmarks: nothing will be announced for it. A command that timed out keeps its mark: it may still run.
//! - A mark waits [`ECHO_WINDOW`] at most: a server frozen past the keepalive's limit is restarted, which drops what it
//!   held.
//! - Kept through Huragok's restarts (X6): each mark is a row of `echoes`, with the wall clock's time it lapses at;
//!   waits in memory are on the monotonic clock (X11).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// How long a mark waits for its announcement.
pub const ECHO_WINDOW: Duration = Duration::from_secs(900);

/// What was sent, as its announcement is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EchoKind {
    /// `ban` (a timed one too).
    Ban,
    /// `unban`.
    Unban,
    /// `kick`.
    Kick,
    /// `mute`.
    Mute,
    /// `unmute`.
    Unmute,
    /// `pardon`.
    Pardon,
    /// `admin add` and `admin remove` (announced as `admin_added`, `admin_removed`).
    Admin,
    /// `role add` and `role remove` (announced as `role_added`, `role_removed`; Project Reclaimer 0.10.10+, D17).
    Role,
}

impl EchoKind {
    /// As `echoes.kind` keeps it.
    pub const fn word(self) -> &'static str {
        match self {
            EchoKind::Ban => "ban",
            EchoKind::Unban => "unban",
            EchoKind::Kick => "kick",
            EchoKind::Mute => "mute",
            EchoKind::Unmute => "unmute",
            EchoKind::Pardon => "pardon",
            EchoKind::Admin => "admin",
            EchoKind::Role => "role",
        }
    }

    /// As its `echoes` row keeps it: (kind, target). Schema 1's `echoes.kind` doesn't name `role` (the Python
    /// exporter writes against the same schema, and changes with it), so a role's mark is kept as `admin` with its
    /// target `role:<player ID>`; [`EchoKind::from_row`] reads it back as a role's.
    pub fn row(self, target: &str) -> (&'static str, String) {
        match self {
            EchoKind::Role => ("admin", format!("{ROLE_ROW}{}", target.trim().to_lowercase())),
            kind => (kind.word(), target.trim().to_lowercase()),
        }
    }

    /// From an `echoes` row: (kind, target).
    pub fn from_row(kind: &str, target: &str) -> Option<(EchoKind, String)> {
        match (EchoKind::parse(kind)?, target.strip_prefix(ROLE_ROW)) {
            (EchoKind::Admin, Some(id)) => Some((EchoKind::Role, id.to_owned())),
            (kind, _) => Some((kind, target.to_owned())),
        }
    }

    /// From `echoes.kind`, or the console's event name.
    pub fn parse(text: &str) -> Option<EchoKind> {
        Some(match text {
            "ban" => EchoKind::Ban,
            "unban" => EchoKind::Unban,
            "kick" => EchoKind::Kick,
            "mute" => EchoKind::Mute,
            "unmute" => EchoKind::Unmute,
            "pardon" => EchoKind::Pardon,
            "admin" | "admin_added" | "admin_removed" => EchoKind::Admin,
            "role" | "role_added" | "role_removed" => EchoKind::Role,
            _ => return None,
        })
    }
}

/// How a role's mark is told apart in `echoes` ([`EchoKind::row`]).
const ROLE_ROW: &str = "role:";

/// One mark: (server, kind, target: a player ID or an address, lower case).
pub type EchoKey = (i64, EchoKind, String);

/// The marks waiting for their announcements.
#[derive(Debug, Default)]
pub struct Echoes {
    waiting: HashMap<EchoKey, VecDeque<(Instant, i64)>>,
}

fn key(server: i64, kind: EchoKind, target: &str) -> EchoKey {
    (server, kind, target.trim().to_lowercase())
}

impl Echoes {
    /// Empty.
    pub fn new() -> Echoes {
        Echoes::default()
    }

    /// Sent now (`mono`, `wall`): its announcement is waited for. Returns the wall clock's time it lapses at, for its
    /// row.
    pub fn mark(&mut self, server: i64, kind: EchoKind, target: &str, mono: Instant, wall: i64) -> i64 {
        let until = wall + ECHO_WINDOW.as_secs() as i64;
        self.waiting.entry(key(server, kind, target)).or_default().push_back((mono + ECHO_WINDOW, until));
        until
    }

    /// A mark read back from its row after Huragok's restart: it waits what's left of its window.
    pub fn restore(&mut self, server: i64, kind: EchoKind, target: &str, until: i64, mono: Instant, wall: i64) {
        let left = until - wall;
        if left > 0 {
            let deadline = mono + Duration::from_secs(left as u64);
            self.waiting.entry(key(server, kind, target)).or_default().push_back((deadline, until));
        }
    }

    /// The server refused it: nothing will be announced. Returns the lapse time of the mark taken off, for its row.
    pub fn unmark(&mut self, server: i64, kind: EchoKind, target: &str) -> Option<i64> {
        let k = key(server, kind, target);
        let queue = self.waiting.get_mut(&k)?;
        let taken = queue.pop_back().map(|(_, until)| until);
        if queue.is_empty() {
            self.waiting.remove(&k);
        }
        taken
    }

    /// An announcement: whether it's the answer to something sent (and the mark it used up, by its lapse time, for
    /// its row). Each mark answers one announcement.
    pub fn take(&mut self, server: i64, kind: EchoKind, target: &str, now: Instant) -> Option<i64> {
        let k = key(server, kind, target);
        let queue = self.waiting.get_mut(&k)?;
        while queue.front().is_some_and(|(deadline, _)| *deadline <= now) {
            queue.pop_front();
        }
        let taken = queue.pop_front().map(|(_, until)| until);
        if queue.is_empty() {
            self.waiting.remove(&k);
        }
        taken
    }

    /// Whether something sent there still waits for its announcement (a join from before a ban landed isn't banned
    /// again).
    pub fn waiting(&self, server: i64, kind: EchoKind, target: &str, now: Instant) -> bool {
        self.waiting
            .get(&key(server, kind, target))
            .is_some_and(|queue| queue.iter().any(|(deadline, _)| *deadline > now))
    }

    /// Marks past their window go (X5).
    pub fn prune(&mut self, now: Instant) {
        self.waiting.retain(|_, queue| {
            queue.retain(|(deadline, _)| *deadline > now);
            !queue.is_empty()
        });
    }

    /// How many marks wait.
    pub fn len(&self) -> usize {
        self.waiting.values().map(VecDeque::len).sum()
    }

    /// Whether none wait.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::EchoKind;

    #[test]
    fn a_roles_mark_is_kept_in_schema_1s_echoes_and_read_back_as_a_roles() {
        let id = "A".repeat(64);
        let (kind, target) = EchoKind::Role.row(&id);
        assert_eq!((kind, target.as_str()), ("admin", format!("role:{}", id.to_lowercase()).as_str()), "a kind the schema allows");
        assert_eq!(EchoKind::from_row(kind, &target), Some((EchoKind::Role, id.to_lowercase())));
        let (kind, target) = EchoKind::Admin.row(&id);
        assert_eq!(EchoKind::from_row(kind, &target), Some((EchoKind::Admin, id.to_lowercase())), "an admin's stays an admin's");
        assert_eq!(EchoKind::from_row("ban", "203.0.113.4"), Some((EchoKind::Ban, "203.0.113.4".to_owned())));
        assert_eq!(EchoKind::parse("role_added"), Some(EchoKind::Role));
    }
}
