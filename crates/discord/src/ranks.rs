//! Who someone in Discord is to Huragok: the one place the bot's ranks are worked out, so whatever else hangs off a
//! rank later (Project Reclaimer's own roles, say) hangs off this (the Python version's `ranks.py`).
//!
//! - **`ranks` maps Discord roles onto Huragok's ranks**, and nothing counts until it's there. A Discord's own admins
//!   aren't the servers' admins: `ranks.discord_administrators` says what Discord's Administrator permission counts as.
//! - **Faculty are people, never a role**: `ranks.faculty` lists their user IDs, as anyone with Manage Roles can hand
//!   out a role, but only the host can write a setting (or claim the bot, `/huragok claim`).
//! - **A member timed out in Discord can't use their rank meanwhile** (`ranks.timeout_suspends`).
//! - Moderation is every server's (C2), so a rank holds on every server: a role scoped to some servers counts on all.
//! - **Rank roles** go the other way: a linked member wears the role of their Huragok rank (`roles.sync`), and only
//!   Huragok gives those roles ([`crate::rolesync`]).
//! - **The host** (D24) is known here but never given: nothing in Discord maps onto it (no role, no setting, no
//!   panel). A member whose linked player is the host is the host here too ([`with_link`]), above faculty, and wears
//!   faculty's rank role, Discord having none of its own for the host.

use vergil::Rank;

use crate::model::Member;
use crate::settings::Settings;

/// The `ranks` keys, by rank.
pub const KEYS: [(Rank, &str); 4] =
    [(Rank::Member, "member"), (Rank::Probationary, "probationary_moderator"), (Rank::Moderator, "moderator"), (Rank::Admin, "admin")];

fn names_role(settings: &Settings, facts: &crate::facts::Facts, reference: &str, roles: &[String]) -> bool {
    let reference = reference.trim();
    if reference.is_empty() {
        return false;
    }
    if reference.bytes().all(|b| b.is_ascii_digit()) {
        return roles.iter().any(|r| r == reference);
    }
    let _ = settings;
    facts.find_role(reference).is_some_and(|role| roles.contains(&role.id))
}

/// Whether they're faculty of the bot.
pub fn is_faculty(settings: &Settings, user: &str) -> bool {
    !user.is_empty() && settings.list("ranks.faculty").iter().any(|f| f == user)
}

/// Whether they're timed out in Discord now (`now`: seconds since 1970).
pub fn timed_out(member: &Member, now: i64) -> bool {
    member.communication_disabled_until.as_deref().and_then(parse_time).is_some_and(|until| until > now)
}

/// An ISO time as Discord writes one, in seconds since 1970.
pub fn parse_time(text: &str) -> Option<i64> {
    let stamp: jiff::Timestamp = text.trim().parse().ok()?;
    Some(stamp.as_second())
}

/// Their rank, from their roles: the highest their roles give; faculty by their ID; `player` when nothing maps.
pub fn rank_of(settings: &Settings, facts: &crate::facts::Facts, member: &Member, now: i64) -> Rank {
    if is_faculty(settings, &member.id()) {
        return Rank::Faculty;
    }
    if timed_out(member, now) && settings.get("ranks.timeout_suspends").as_bool().unwrap_or(true) {
        return Rank::Player;
    }
    let mut found = Rank::Player;
    for (rank, key) in KEYS {
        if settings.list(&format!("ranks.{key}")).iter().any(|r| names_role(settings, facts, r, &member.roles)) {
            found = found.max(rank);
        }
    }
    if let Some(blocks) = settings.get("ranks.scoped").as_array() {
        for block in blocks {
            let role = block.get("role").and_then(serde_json::Value::as_str).unwrap_or("");
            let rank = block.get("rank").and_then(serde_json::Value::as_str).unwrap_or("").replace('_', "-");
            let rank = match rank.as_str() {
                "probationary-moderator" | "probationary" => Some(Rank::Probationary),
                other => Rank::parse(other),
            };
            if let Some(rank) = rank.filter(|r| *r < Rank::Faculty)
                && names_role(settings, facts, role, &member.roles)
            {
                found = found.max(rank); // every server's (C2)
            }
        }
    }
    if member.administrator() {
        match settings.text("ranks.discord_administrators").as_str() {
            "admin" => found = found.max(Rank::Admin),
            "moderator" => found = found.max(Rank::Moderator),
            _ => {}
        }
    }
    found
}

/// Their rank with what their linked player is in Huragok: the host is the host here too (D24: known in Discord,
/// given only on the host's own machine). Any other rank comes from Discord's own roles and settings alone, as before.
pub fn with_link(found: Rank, linked: Rank) -> Rank {
    if linked == Rank::Host { Rank::Host } else { found }
}

/// Who may use one of Discord's own commands or buttons (`/note`, `/server-stop`): its row of `command_ranks` (decided
/// 3 December 2026: Discord's own commands join the same table), else its own default
/// (`vergil::command::DISCORD_OWN`); `None` when it's switched off (only the host does that, D47).
pub fn own_needs(db: &db::rusqlite::Connection, key: &str) -> Option<Rank> {
    let set = vergil::Book::new(db).command_ranks().ok().and_then(|ranks| ranks.get(key).copied());
    match set {
        Some(vergil::rank::Needs::Off) => None,
        Some(vergil::rank::Needs::Rank(rank)) => Some(rank),
        None => vergil::command::discord_spec(key).map(|spec| spec.rank),
    }
}

/// Why a member of this rank may not use one of Discord's own (`None` when they may), in words: "That's for staff." for
/// what's every staff member's, else whose it is, or that it's off.
pub fn own_refused(db: &db::rusqlite::Connection, rank: Rank, key: &str) -> Option<String> {
    match own_needs(db, key) {
        None => Some(format!("{key} is switched off here.")),
        Some(needed) if rank >= needed => None,
        Some(Rank::Probationary) => Some("That's for staff.".to_owned()),
        Some(needed) => Some(format!("{key} is for {} and up here.", needed.plural())),
    }
}

/// The rank whose role a member wears (`roles.sync`): their own, the host wearing faculty's.
pub fn wears(rank: Rank) -> Rank {
    if rank == Rank::Host { Rank::Faculty } else { rank }
}

/// What a rank is when a command runs from Discord: faculty of the bot acts as faculty, unless the settings keep them
/// to admin (`ranks.faculty_in_game`); the host as the host.
pub fn in_game(settings: &Settings, rank: Rank) -> Rank {
    if rank == Rank::Faculty && settings.text("ranks.faculty_in_game") == "admin" { Rank::Admin } else { rank }
}

/// What someone of this rank may read of an answer: whole player IDs only from admin up, unless
/// `ranks.moderators_see_ids`; never in an answer everyone reads.
pub fn as_they_may_see(settings: &Settings, rank: Rank, text: &str, everyone: bool) -> String {
    if !everyone && (rank >= Rank::Admin || settings.on("ranks.moderators_see_ids")) { text.to_owned() } else { crate::clean::cut_ids(text) }
}

/// The role a rank wears, if the settings map one (the first of its roles).
pub fn role_of(settings: &Settings, rank: Rank) -> Option<String> {
    if rank == Rank::Faculty {
        let role = settings.text("roles.faculty");
        return (!role.is_empty()).then_some(role);
    }
    let key = KEYS.iter().find(|(r, _)| *r == rank)?.1;
    settings.list(&format!("ranks.{key}")).into_iter().next()
}

/// Every role the rank roles use: (role, rank).
pub fn rank_roles(settings: &Settings) -> Vec<(String, Rank)> {
    let mut out: Vec<(String, Rank)> = Vec::new();
    for (rank, key) in KEYS {
        if let Some(role) = settings.list(&format!("ranks.{key}")).into_iter().next() {
            out.push((role, rank));
        }
    }
    let faculty = settings.text("roles.faculty");
    if !faculty.is_empty() {
        out.push((faculty, Rank::Faculty));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::User;

    fn member(id: &str, roles: &[&str], permissions: &str) -> Member {
        Member {
            user: Some(User { id: id.into(), ..User::default() }),
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            permissions: Some(permissions.into()),
            ..Member::default()
        }
    }

    #[test]
    fn roles_map_onto_ranks_and_nothing_counts_until_it_is_there() {
        let facts = crate::facts::Facts::default();
        let none = Settings::default();
        assert_eq!(rank_of(&none, &facts, &member("1", &["5001"], "8"), 0), Rank::Player, "a Discord's own admin isn't the servers'");
        let mapped = Settings::read(&[("ranks.admin".into(), "[\"5001\"]".into()), ("ranks.moderator".into(), "[\"5002\"]".into()), ("ranks.faculty".into(), "[\"3000\"]".into())], &[]);
        assert_eq!(rank_of(&mapped, &facts, &member("1", &["5002", "5001"], "0"), 0), Rank::Admin, "the highest");
        assert_eq!(rank_of(&mapped, &facts, &member("3000", &[], "0"), 0), Rank::Faculty, "faculty are people");
        let admins = Settings::read(&[("ranks.discord_administrators".into(), "\"moderator\"".into())], &[]);
        assert_eq!(rank_of(&admins, &facts, &member("1", &[], "8"), 0), Rank::Moderator);
    }

    #[test]
    fn a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say() {
        let facts = crate::facts::Facts::default();
        let mapped = Settings::read(&[("ranks.moderator".into(), "[\"5002\"]".into()), ("ranks.faculty_in_game".into(), "\"admin\"".into())], &[]);
        let mut timed = member("1", &["5002"], "0");
        timed.communication_disabled_until = Some("2030-01-01T00:00:00+00:00".into());
        assert_eq!(rank_of(&mapped, &facts, &timed, 1_800_000_000), Rank::Player);
        assert_eq!(rank_of(&mapped, &facts, &timed, 1_900_000_000), Rank::Moderator, "once it's over");
        assert_eq!(in_game(&mapped, Rank::Faculty), Rank::Admin);
    }

    #[test]
    fn the_host_is_known_by_their_link_never_given_by_a_role_or_a_setting() {
        let facts = crate::facts::Facts::default();
        // A role scoped as "host", or the host named in a setting: nothing maps onto it
        let scoped = Settings::read(&[("ranks.scoped".into(), r#"[{"role": "5009", "rank": "host"}, {"role": "5008", "rank": "faculty"}]"#.into())], &[]);
        assert_eq!(rank_of(&scoped, &facts, &member("1", &["5009", "5008"], "0"), 0), Rank::Player, "neither is a role's to give");
        assert_eq!(with_link(Rank::Player, Rank::Host), Rank::Host, "linked to the host's player: the host here too");
        assert_eq!(with_link(Rank::Moderator, Rank::Faculty), Rank::Moderator, "faculty in game is no rank in Discord by itself");
        assert_eq!(in_game(&Settings::read(&[("ranks.faculty_in_game".into(), "\"admin\"".into())], &[]), Rank::Host), Rank::Host);
        assert_eq!(wears(Rank::Host), Rank::Faculty, "faculty's role: Discord has none for the host");
    }

    #[test]
    fn whole_ids_are_for_admins_and_never_for_everyone() {
        let id = "ab".repeat(32);
        let settings = Settings::default();
        assert_eq!(as_they_may_see(&settings, Rank::Moderator, &id, false), "abababab");
        assert_eq!(as_they_may_see(&settings, Rank::Admin, &id, false), id);
        assert_eq!(as_they_may_see(&settings, Rank::Admin, &id, true), "abababab", "an answer the channel reads is cut whoever asked");
    }
}
