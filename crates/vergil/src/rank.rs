//! Ranks: who a player is to Huragok, one each, on a ladder (the Python version's `roles.py` and the ladder of
//! `commands/roles.py`):
//!
//! ```text
//!   player -> member -> probationary moderator -> moderator -> admin -> faculty -> host
//! ```
//!
//! A rank lives in the database (`ranks`), so it's the same on every server: "admin on one server? admin everywhere"
//! (decided 21 November 2026). Nobody acts on someone of their own rank or above, the host and faculty
//! excepted ([`may_act_on`]). **The host** (D24) is the most powerful: given or taken only from Huragok's window or
//! terminal on the host's own machine (the local connection), never from a game, Discord or any other rank. A
//! probationary moderator (a staff meeting, 29 October 2026) uses moderators' commands: the looking ones as they are,
//! the acting ones as requests a moderator or admin confirms.

use std::fmt;

/// A player's rank, lowest to highest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rank {
    /// Everyone: no row in `ranks`.
    #[default]
    Player,
    /// A member: no vote can kick them.
    Member,
    /// A probationary moderator: moderators' commands, the acting ones as requests.
    Probationary,
    /// A moderator.
    Moderator,
    /// An admin: on every server's own admin list too.
    Admin,
    /// The host's own: changed only by the host.
    Faculty,
    /// The host (D24): given or taken only from Huragok's window or terminal on the host's own machine. Usually one
    /// person, possibly more.
    Host,
}

impl Rank {
    /// Every rank, lowest first.
    pub const ALL: [Rank; 7] = [Rank::Player, Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host];

    /// As `ranks.rank` keeps it (`player` has no row).
    pub const fn word(self) -> &'static str {
        match self {
            Rank::Player => "player",
            Rank::Member => "member",
            Rank::Probationary => "probationary",
            Rank::Moderator => "moderator",
            Rank::Admin => "admin",
            Rank::Faculty => "faculty",
            Rank::Host => "host",
        }
    }

    /// As players read it: "probationary moderator".
    pub const fn said(self) -> &'static str {
        match self {
            Rank::Probationary => "probationary moderator",
            other => other.word(),
        }
    }

    /// With its article, as players read it: "an admin", "a moderator", "faculty", "the host".
    pub fn a(self) -> String {
        match self {
            Rank::Faculty => "faculty".to_owned(),
            Rank::Admin => "an admin".to_owned(),
            Rank::Host => "the host".to_owned(),
            other => format!("a {}", other.said()),
        }
    }

    /// Several of them: "admins", "faculty".
    pub fn plural(self) -> String {
        match self {
            Rank::Faculty => "faculty".to_owned(),
            other => format!("{}s", other.said()),
        }
    }

    /// A rank as kept or typed: `probationary`, `probationary-moderator` (the Python version's), `owner` (read as
    /// faculty, as the Python version did), `everyone` (a player).
    pub fn parse(text: &str) -> Option<Rank> {
        Some(match text.trim().to_lowercase().as_str() {
            "player" | "everyone" => Rank::Player,
            "member" => Rank::Member,
            "probationary" | "probationary-moderator" | "probationary moderator" => Rank::Probationary,
            "moderator" | "mod" => Rank::Moderator,
            "admin" => Rank::Admin,
            "faculty" | "owner" => Rank::Faculty,
            "host" => Rank::Host,
            _ => return None,
        })
    }

    /// One step up.
    pub fn up(self) -> Option<Rank> {
        Rank::ALL.get(self as usize + 1).copied()
    }

    /// One step down.
    pub fn down(self) -> Option<Rank> {
        (self as usize).checked_sub(1).map(|i| Rank::ALL[i])
    }

    /// Whether this rank may do what needs `needed`.
    pub fn allows(self, needed: Rank) -> bool {
        self >= needed
    }

    /// Staff: a probationary moderator or above.
    pub fn staff(self) -> bool {
        self >= Rank::Probationary
    }

    /// The server role this rank is given as, on a server whose program has roles (Project Reclaimer 0.10.10+, D17):
    /// a member VIP, a probationary moderator `prospect`, a moderator Mod, faculty `faculty`, the host Project
    /// Reclaimer's own Host (D24: the standard role, which only the Host or the console may give; Huragok gives it as
    /// the console, so no block is written for it). An admin has none of Huragok's: they're on the server's own admin
    /// list, which gives Admin, as on a program without roles.
    pub const fn role(self) -> Option<&'static str> {
        match self {
            Rank::Player | Rank::Admin => None,
            Rank::Member => Some("vip"),
            Rank::Probationary => Some("prospect"),
            Rank::Moderator => Some("mod"),
            Rank::Faculty => Some("faculty"),
            Rank::Host => Some("host"),
        }
    }

    /// Whether giving this rank asks the host for a confirm first (D24): faculty, the most powerful rank anyone but
    /// the host can give, and the host itself.
    pub const fn asks_first(self) -> bool {
        matches!(self, Rank::Faculty | Rank::Host)
    }

    /// The rank a server role given or taken on a server stands for, as the console names it (`role_added`'s
    /// `role`), when it's taken in: Admin for `admin`. None for `host` (D24: the host rank is given only on the host's
    /// own machine, never taken in from a server) or a role of the host's own.
    pub fn from_role(role: &str) -> Option<Rank> {
        Some(match role.trim().to_lowercase().as_str() {
            "vip" => Rank::Member,
            "prospect" => Rank::Probationary,
            "mod" => Rank::Moderator,
            "admin" => Rank::Admin,
            "faculty" => Rank::Faculty,
            _ => return None,
        })
    }
}

/// A role of Huragok's own, as it writes it into each server's `dedicated.toml` (`[roles.<name>]`, D17): the second
/// written exception to hands-off, beside the voice keys.
///
/// Project Reclaimer 0.10.12's standard roles rank (its `role list`, read on a test server, 2 December 2026):
/// Host 40, Admin 30, Mod 20, VIP 10; a role of a configuration's own is ranked 1 to 39 (15 when left out). Nobody
/// acts on a player of an equal or higher rank, so faculty sit between Admin and Host, and a prospect between VIP and
/// Mod. `preset:admin` alone gives a role of one's own temporary bans of 60 minutes at most (Admin's are 10080):
/// `ban.temp:10080` gives faculty Admin's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleBlock {
    /// `[roles.<name>]`, as `role add` names it.
    pub name: &'static str,
    /// Beside players' names (16 characters at most).
    pub title: &'static str,
    /// 1 to 39.
    pub rank: u8,
    /// Its permissions, in order.
    pub can: &'static [&'static str],
}

/// The roles Huragok needs that a server doesn't have by itself. Members, moderators and admins take the standard VIP,
/// Mod and Admin.
pub const ROLE_BLOCKS: [RoleBlock; 2] = [
    RoleBlock { name: "faculty", title: "Faculty", rank: 35, can: &["preset:admin", "ban.temp:10080"] },
    RoleBlock { name: "prospect", title: "Prospect", rank: 15, can: &["preset:vip"] },
];

/// The line above each block Huragok writes, by which it knows the block for its own. One without it is the host's,
/// and left alone.
pub const ROLE_MARK: &str = "# Kept by Huragok: its ranks as this server's roles. Delete this line to keep the block as your own.";

impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.said())
    }
}

/// Who may run a command (`command_ranks`): from a rank up, or nobody (`off`, faculty included).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Needs {
    /// This rank and above.
    Rank(Rank),
    /// Nobody: switched off.
    Off,
}

impl Needs {
    /// As `command_ranks.rank` keeps it.
    pub const fn word(self) -> &'static str {
        match self {
            Needs::Rank(Rank::Player) => "everyone",
            Needs::Rank(rank) => rank.word(),
            Needs::Off => "off",
        }
    }

    /// From `command_ranks.rank`.
    pub fn parse(text: &str) -> Option<Needs> {
        if text.trim().eq_ignore_ascii_case("off") {
            return Some(Needs::Off);
        }
        Rank::parse(text).map(Needs::Rank)
    }
}

/// Who may change who may run a command (D47, decided 2 December 2026; fixed here, never a setting):
/// faculty or above, **and** at least the rank the command is set to now, and never to a rank above their own. A
/// command switched `off` (nobody, faculty included) counts as above every rank but the host's: only the host switches
/// a command off or back on (the strict reading, `design/commands.md`). `None` when they may; else why not, as a
/// sentence.
pub fn may_change(caller: Rank, command: &str, now: Needs, to: Needs) -> Option<String> {
    let reach = |needs: Needs| match needs {
        Needs::Rank(rank) => rank,
        Needs::Off => Rank::Host,
    };
    if caller < Rank::Faculty {
        return Some("Who may use a command is changed by faculty and the host only.".to_owned());
    }
    if reach(now) > caller {
        let set = match now {
            Needs::Off => "switched off".to_owned(),
            Needs::Rank(rank) => format!("set to {}", rank.word()),
        };
        return Some(format!("{} is {set}: only the host changes it.", crate::command::shown_command("!", command)));
    }
    if reach(to) > caller {
        return Some(match to {
            Needs::Off => "Only the host switches a command off.".to_owned(),
            Needs::Rank(rank) => format!("Nobody sets a command above their own rank: {} is above yours.", rank.word()),
        });
    }
    None
}

/// Whether `caller` may act on someone of rank `target`: nobody acts on their own rank or above, except the host
/// (on anyone) and faculty (on anyone but the host: D24 puts the host above faculty in every comparison).
pub fn may_act_on(caller: Rank, target: Rank) -> bool {
    caller == Rank::Host || target < caller || (caller == Rank::Faculty && target == Rank::Faculty)
}

/// Why `caller` can't act on someone of rank `target` (`None` when they can): [`may_act_on`]. `who` is the target as
/// the caller reads them.
pub fn outranked(caller: Rank, target: Rank, who: &str) -> Option<String> {
    if may_act_on(caller, target) {
        None
    } else {
        Some(format!("{who} is {}; you can't do that to them.", target.a()))
    }
}

/// The words in a rank's note that say a claim of Huragok's Discord bot gave the faculty: "Fran: faculty, as they claimed
/// Huragok's Discord bot (was admin)" (the Python version's `links.py` writes the same, so its notes are read alike).
/// An unlink gives back the rank in its "(was …)" only while that claim's own grant still stands: any later change to
/// the player's rank, from anywhere, clears such a note ([`crate::Book::set_rank`]; decided 4 December 2026).
pub const CLAIMED: &str = "as they claimed Huragok's Discord bot";

/// What carries on after a listed player's name in their note: "Bravo: promoted by Alice on 2026-10-18".
const NOTE_GOES_ON: [&str; 8] = ["added", "promoted", "demoted", "made", "a probationary moderator", "faculty", "member", "moderator"];

/// A ranked player's note (as the host wrote it beside their ID in commands.toml) as (the name it gives them, the
/// rest): `("Bravo", "promoted by Alice on 2026-10-18")`; `("", the note)` when it names nobody. A name can have a `:`
/// in it, so it ends where one of the words that carry a note on comes after one (the Python version's `note_name`).
pub fn note_name(note: &str) -> (String, String) {
    let note = note.trim();
    for (at, _) in note.match_indices(':') {
        let after = note[at + 1..].trim_start();
        let lower = after.to_lowercase();
        let goes_on = NOTE_GOES_ON.iter().any(|word| {
            lower.starts_with(word) && !lower[word.len()..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_')
        });
        if goes_on && !note[..at].trim().is_empty() {
            return (note[..at].trim().to_string(), after.trim().to_string());
        }
    }
    match note.split_once(':') {
        Some((who, how)) if !who.trim().is_empty() => (who.trim().to_string(), how.trim().to_string()),
        _ => (String::new(), note.to_string()),
    }
}

#[cfg(test)]
mod roles {
    use super::{ROLE_BLOCKS, Rank};

    #[test]
    fn each_rank_has_its_role_and_huragoks_own_sit_where_the_host_decided() {
        assert_eq!(Rank::ALL.map(Rank::role), [None, Some("vip"), Some("prospect"), Some("mod"), None, Some("faculty"), Some("host")]);
        for rank in Rank::ALL.into_iter().filter(|r| *r != Rank::Host) {
            if let Some(role) = rank.role() {
                assert_eq!(Rank::from_role(role), Some(rank));
            }
        }
        assert_eq!(Rank::from_role("ADMIN"), Some(Rank::Admin));
        assert_eq!(Rank::from_role("host"), None, "the host wears Host, but a Host given on a server is never taken in (D24)");
        assert!(ROLE_BLOCKS.iter().all(|b| b.name != "host"), "Project Reclaimer's own Host needs no block");
        let (faculty, prospect) = (ROLE_BLOCKS[0], ROLE_BLOCKS[1]);
        // Project Reclaimer 0.10.12: Host 40, Admin 30, Mod 20, VIP 10
        assert!(faculty.rank > 30 && faculty.rank < 40, "above Admin, below Host");
        assert!(prospect.rank > 10 && prospect.rank < 20, "above VIP, below Mod");
        assert!(faculty.can.contains(&"preset:admin") && prospect.can == ["preset:vip"]);
        assert!(ROLE_BLOCKS.iter().all(|b| b.title.chars().count() <= 16 && (1..=39).contains(&b.rank)));
    }
}

#[cfg(test)]
mod host {
    use super::{Needs, Rank, may_act_on, outranked};

    #[test]
    fn the_host_sits_above_faculty_in_every_comparison() {
        assert_eq!(Rank::Faculty.up(), Some(Rank::Host));
        assert_eq!(Rank::Host.up(), None);
        assert_eq!(Rank::Host.down(), Some(Rank::Faculty));
        assert_eq!(Rank::parse("Host"), Some(Rank::Host));
        assert_eq!(Needs::parse("host"), Some(Needs::Rank(Rank::Host)));
        assert_eq!((Rank::Host.word(), Rank::Host.a(), Rank::Host.plural()), ("host", "the host".to_owned(), "hosts".to_owned()));
        assert!(Rank::Host.allows(Rank::Faculty) && !Rank::Faculty.allows(Rank::Host));
        // Who may act on whom: the host on anyone, faculty on anyone but the host, the rest below their own
        assert!(may_act_on(Rank::Host, Rank::Host) && may_act_on(Rank::Host, Rank::Faculty));
        assert!(may_act_on(Rank::Faculty, Rank::Faculty) && !may_act_on(Rank::Faculty, Rank::Host));
        assert!(!may_act_on(Rank::Admin, Rank::Admin) && !may_act_on(Rank::Admin, Rank::Host) && may_act_on(Rank::Admin, Rank::Moderator));
        assert_eq!(outranked(Rank::Faculty, Rank::Host, "Alice").as_deref(), Some("Alice is the host; you can't do that to them."));
        // Giving faculty or the host asks first; nothing below does
        assert_eq!(Rank::ALL.map(Rank::asks_first), [false, false, false, false, false, true, true]);
    }
}

#[cfg(test)]
mod changing {
    use super::{Needs, Rank, may_change};

    #[test]
    fn who_may_change_a_commands_rank_is_fixed_by_d47() {
        let faculty = Needs::Rank(Rank::Faculty);
        // Below faculty: never, whatever the command
        for rank in [Rank::Player, Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin] {
            assert!(may_change(rank, "kick", Needs::Rank(Rank::Moderator), Needs::Rank(Rank::Admin)).is_some(), "{rank:?}");
        }
        // Faculty: anything at or below faculty, to anything at or below faculty
        assert_eq!(may_change(Rank::Faculty, "kick", Needs::Rank(Rank::Moderator), faculty), None);
        assert_eq!(may_change(Rank::Faculty, "shuffle", faculty, Needs::Rank(Rank::Member)), None);
        assert_eq!(may_change(Rank::Faculty, "source", Needs::Rank(Rank::Player), Needs::Rank(Rank::Admin)), None);
        // A host-only command is the host's; nobody sets one above their own rank
        assert_eq!(may_change(Rank::Faculty, "admin", Needs::Rank(Rank::Host), faculty).as_deref(), Some("!admin is set to host: only the host changes it."));
        assert_eq!(
            may_change(Rank::Faculty, "kick", Needs::Rank(Rank::Moderator), Needs::Rank(Rank::Host)).as_deref(),
            Some("Nobody sets a command above their own rank: host is above yours.")
        );
        // Off: above every rank but the host's, both ways (the strict reading)
        assert_eq!(may_change(Rank::Faculty, "kick", Needs::Rank(Rank::Moderator), Needs::Off).as_deref(), Some("Only the host switches a command off."));
        assert_eq!(may_change(Rank::Faculty, "kick", Needs::Off, faculty).as_deref(), Some("!kick is switched off: only the host changes it."));
        // The host: anything
        for (now, to) in [(Needs::Off, Needs::Rank(Rank::Player)), (Needs::Rank(Rank::Host), Needs::Off), (faculty, Needs::Rank(Rank::Host))] {
            assert_eq!(may_change(Rank::Host, "kick", now, to), None);
        }
    }
}

#[cfg(test)]
mod notes {
    use super::note_name;

    #[test]
    fn a_notes_name_ends_where_the_note_goes_on() {
        assert_eq!(note_name("Bravo: promoted by Alice on 2026-10-18"), ("Bravo".into(), "promoted by Alice on 2026-10-18".into()));
        assert_eq!(note_name("Re:Zero: made faculty"), ("Re:Zero".into(), "made faculty".into()));
        assert_eq!(note_name("Alice: the host"), ("Alice".into(), "the host".into()));
        assert_eq!(note_name("just a note"), (String::new(), "just a note".into()));
    }
}
