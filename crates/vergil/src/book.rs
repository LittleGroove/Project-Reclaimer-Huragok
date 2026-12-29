//! Vergil's tables in the one database (05): the players, the ledger, what's in force, mutes, strikes, the lists, and
//! the rest. The edge between Vergil's decisions and the file: every read and write Vergil makes is here, typed. In the
//! service it runs on the thread that owns the connection (05: one writer); tests use a database in memory.
//!
//! Times are seconds since 1970 (wall clock); durations seconds; `None` as an end means for good.

use std::collections::HashMap;

use db::rusqlite::{self, Connection, OptionalExtension, Row, params};

use crate::find::{Seen, SeenPlayer};
use crate::mute::{MuteHow, MuteKind};
use crate::rank::{Needs, Rank};
use crate::rules::{Does, Step, WordRule};
use crate::text::casefold;

mod event_rules;
mod findings;
mod rule_store;
mod search;

pub use event_rules::{MESSAGE_EVERY_MOST, RESULT_MOST as RUN_RESULT_MOST, RunHow, RunRow, interval_added, interval_shape};
pub use findings::{ChatLine, FindingRow, NewFinding, Seeing};

/// A database result.
pub type Result<T> = rusqlite::Result<T>;

/// A word rule's row, as read.
type RuleRow = (i64, String, String, i64, i64, i64, Option<i64>);
/// A step's row, as read.
type StepRow = (i64, String, Option<i64>, Option<i64>);
/// The word rules: the live ones, and (id, name) of each retired one.
pub type Rules = (Vec<WordRule>, Vec<(i64, String)>);
/// A banned name: (id, name as written, by, note).
pub type BannedRow = (i64, String, Option<String>, Option<String>);

/// Vergil's tables, on a connection.
#[derive(Clone, Copy)]
pub struct Book<'c> {
    conn: &'c Connection,
}

/// A player as `players` keeps them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRow {
    /// `players.id`: what every other table points at.
    pub key: i64,
    /// Their player ID.
    pub id: String,
    /// The name they were last seen under.
    pub name: String,
    /// First seen.
    pub first_seen: i64,
    /// Last seen.
    pub last_seen: i64,
    /// Visits.
    pub visits: i64,
}

fn player_row(row: &Row<'_>) -> Result<PlayerRow> {
    Ok(PlayerRow {
        key: row.get(0)?,
        id: row.get(1)?,
        name: row.get(2)?,
        first_seen: row.get(3)?,
        last_seen: row.get(4)?,
        visits: row.get(5)?,
    })
}

const PLAYER: &str = "SELECT id, player_id, name, first_seen, last_seen, visits FROM players";

/// `meta`'s key for the highest word rule id a deleted rule had: never given again ([`Book::next_rule`]).
const RULE_IDS_GIVEN: &str = "word_rules_last_deleted";

/// A join, recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    /// Their `players.id`.
    pub key: i64,
    /// When they were last here before this visit; `None` the first time.
    pub before: Option<i64>,
}

/// One action for the ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAction {
    /// When.
    pub time: i64,
    /// `warn`, `mute`, `unmute`, `kick`, `ban`, `unban`, `pardon`.
    pub kind: String,
    /// The player, if it's one (`players.id`).
    pub player: Option<i64>,
    /// An address, for an address's ban.
    pub target_ip: Option<String>,
    /// Where it ran (`servers.id`); `None` for every server from outside a game.
    pub server: Option<i64>,
    /// Where the player was.
    pub on_server: Option<i64>,
    /// `every` or `one`.
    pub reach: &'static str,
    /// Who acted, if a player (`players.id`).
    pub by_player: Option<i64>,
    /// Who acted, as players read it.
    pub by_name: String,
    /// Their rank then.
    pub by_rank: Option<String>,
    /// The Discord member who acted, by their Discord ID, when one acted from Discord.
    pub by_member: Option<String>,
    /// How it came: `command`, `vergil`, `huragok` (the local connection), `game`, `console`, `vote`, `server`.
    pub source: String,
    /// Why.
    pub reason: String,
    /// For how long, seconds.
    pub duration: Option<i64>,
    /// When it ends.
    pub expires: Option<i64>,
    /// What was said, for a strike.
    pub evidence: Option<String>,
    /// Only recorded: nothing sent.
    pub dry_run: bool,
    /// It worked (or is under way).
    pub ok: bool,
    /// What the server said.
    pub reply: Option<String>,
    /// How the player was named: `#4`, `@2`.
    pub picked_as: Option<String>,
}

/// A row of the ledger, as `!whois` and the lists read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow {
    /// Its number (`actions.id`): the case number.
    pub id: i64,
    /// When.
    pub time: i64,
    /// What.
    pub kind: String,
    /// Where it ran.
    pub server: Option<i64>,
    /// Who.
    pub by_name: String,
    /// Their rank then.
    pub by_rank: Option<String>,
    /// The Discord member who acted, when one did from Discord.
    pub by_member: Option<String>,
    /// How it came.
    pub source: String,
    /// Why.
    pub reason: String,
    /// For how long.
    pub duration: Option<i64>,
    /// Only recorded.
    pub dry_run: bool,
    /// It worked.
    pub ok: bool,
}

/// What's in force on every server: a row of `standing`, with what its action said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingRow {
    /// Its number.
    pub id: i64,
    /// `ban`, `kick`, `admin`, `immune`.
    pub kind: String,
    /// The player (`players.id`).
    pub player: Option<i64>,
    /// Their player ID.
    pub player_id: Option<String>,
    /// Their name now.
    pub name: String,
    /// An address.
    pub ip: Option<String>,
    /// The action it came from.
    pub action: Option<i64>,
    /// Since when.
    pub since: i64,
    /// Until when (`None`: for good).
    pub expires: Option<i64>,
    /// Who gave it.
    pub by_name: String,
    /// Why.
    pub reason: String,
    /// The server it was given on, when it came from one's own list (it has it already).
    pub origin: Option<i64>,
    /// The server it was given on, however it came.
    pub given_on: Option<i64>,
    /// A kick the server's own (out 10 to 120 minutes): kicked as they join elsewhere, never a ban.
    pub plain_kick: bool,
}

impl StandingRow {
    /// What the console takes for it: the player ID, else the address.
    pub fn target(&self) -> String {
        self.player_id.clone().or_else(|| self.ip.clone()).unwrap_or_default()
    }
}

/// A row of `mutes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuteRow {
    /// Its number.
    pub id: i64,
    /// The player.
    pub player: i64,
    /// When it was given.
    pub time: i64,
    /// Who gave it.
    pub by_name: String,
    /// Why.
    pub reason: String,
    /// How long, once started (`None`: for good).
    pub duration: Option<i64>,
    /// When it started (`None`: when they're next on).
    pub starts: Option<i64>,
    /// When it ends (`None`: for good, once started).
    pub ends: Option<i64>,
    /// What it silences, and whether they're told (P15).
    pub how: MuteHow,
}

impl MuteRow {
    /// Waiting for them to be back.
    pub fn waiting(&self) -> bool {
        self.starts.is_none()
    }

    /// In force at `now`: started and not run out.
    pub fn in_force(&self, now: i64) -> bool {
        self.starts.is_some_and(|starts| starts <= now) && self.ends.is_none_or(|ends| ends > now)
    }

    /// When it ends, for picking the longest: for good is longest.
    pub fn end_key(&self) -> i64 {
        self.ends.unwrap_or(i64::MAX)
    }
}

/// Someone who may join through a VPN anyway: a row of `vpn_allowed` in force (P12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnRow {
    /// Its number.
    pub id: i64,
    /// The player, when it's a player's.
    pub player: Option<i64>,
    /// Their player ID.
    pub player_id: Option<String>,
    /// Their name now (empty for an address).
    pub name: String,
    /// The address or range, when it's one.
    pub ip: Option<String>,
    /// Why, as given.
    pub note: String,
    /// The case that gave it.
    pub action: Option<i64>,
    /// Since when.
    pub since: i64,
}

impl VpnRow {
    /// What the console takes for it: the player ID, else the address or range.
    pub fn target(&self) -> String {
        self.player_id.clone().or_else(|| self.ip.clone()).unwrap_or_default()
    }
}

/// A strike as `!strikes` and `!pardonplayer` read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrikeEntry {
    /// Its number.
    pub id: i64,
    /// When.
    pub time: i64,
    /// The rule's id.
    pub rule: i64,
    /// Its number on the rule, counted from 1, as given.
    pub step: i64,
    /// Who gave it.
    pub by_name: String,
    /// What it was for.
    pub evidence: Option<String>,
    /// The action it did.
    pub action: Option<i64>,
    /// Only recorded.
    pub dry_run: bool,
    /// Pardoned.
    pub pardoned: bool,
    /// What it did, whatever its rule says now (`None`: not known, a strike from before it was kept).
    pub does: Option<Does>,
    /// The server took it.
    pub ok: bool,
}

/// A row of `no_votes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoVoteRow {
    /// Its number.
    pub id: i64,
    /// The player.
    pub player: i64,
    /// Who.
    pub by_name: String,
    /// Their rank then.
    pub by_rank: Option<String>,
    /// Why.
    pub reason: String,
    /// Since when.
    pub since: i64,
    /// Until when (`None`: until given back).
    pub until: Option<i64>,
}

/// A probationary moderator's request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    /// Its row.
    pub id: i64,
    /// Its number, the lowest free among those waiting.
    pub slot: i64,
    /// When.
    pub time: i64,
    /// Where it was typed.
    pub server: Option<i64>,
    /// Who asked.
    pub by_player: Option<i64>,
    /// Their name.
    pub by_name: String,
    /// The command.
    pub command: String,
    /// The player it's for.
    pub target: Option<i64>,
    /// Their name.
    pub target_name: String,
    /// The words after the player (JSON list).
    pub words: Vec<String>,
    /// `Some(Admin)`: only an admin may confirm it (a strike whose next step is the ban); `None`: a moderator or admin.
    pub needs: Option<Rank>,
    /// A mute's kind as the form that asked picked it (schema 8): voice or text only; both when nothing was picked.
    pub kind: MuteKind,
}

/// A timed voice toggle running (`voice_toggles`): what to put back, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToggleRow {
    /// The server.
    pub server: i64,
    /// The key in dedicated.toml.
    pub key: String,
    /// What the toggle set.
    pub value: bool,
    /// What to put back.
    pub before: Option<bool>,
    /// Whether the server's own block set the key before the toggles first touched it.
    pub had_own: bool,
    /// When to put it back.
    pub until: i64,
    /// Who toggled it.
    pub by_name: String,
    /// When.
    pub time: i64,
}

fn yes(value: bool) -> i64 {
    i64::from(value)
}

impl<'c> Book<'c> {
    /// Vergil's tables on this connection.
    pub fn new(conn: &'c Connection) -> Book<'c> {
        Book { conn }
    }

    /// Several writes as one: every one kept, or none. A kill between two of them (a crash, a power cut, an update's
    /// stop at the wrong moment) left half: a word list with no steps, out of force until edited; a rank with its
    /// admin row missing; a ledger row with nothing in force (the audit of 7 December 2026, A17). A savepoint, so it
    /// nests inside a transaction the caller has open.
    pub fn as_one<T>(&self, write: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.begin_one()?;
        match write(self) {
            Ok(value) => {
                self.end_one()?;
                Ok(value)
            }
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK TO vergil_as_one; RELEASE vergil_as_one");
                Err(error)
            }
        }
    }

    /// The start of writes kept as one, made between other work ([`Book::as_one`]); [`Book::end_one`] keeps them.
    pub fn begin_one(&self) -> Result<()> {
        self.conn.execute_batch("SAVEPOINT vergil_as_one")
    }

    /// The writes since [`Book::begin_one`], kept.
    pub fn end_one(&self) -> Result<()> {
        self.conn.execute_batch("RELEASE vergil_as_one")
    }

    /// The connection.
    pub fn conn(&self) -> &'c Connection {
        self.conn
    }

    // ---- servers ---------------------------------------------------------------------------------------------------

    /// A server's name, by its id.
    pub fn server_name(&self, id: i64) -> Option<String> {
        self.conn.query_row("SELECT name FROM servers WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()
    }

    // ---- players ---------------------------------------------------------------------------------------------------

    /// A player by their player ID.
    pub fn player(&self, id: &str) -> Result<Option<PlayerRow>> {
        self.conn
            .query_row(&format!("{PLAYER} WHERE player_id = ?1"), params![id.to_lowercase()], player_row)
            .optional()
    }

    /// A player by `players.id`.
    pub fn player_at(&self, key: i64) -> Result<Option<PlayerRow>> {
        self.conn.query_row(&format!("{PLAYER} WHERE id = ?1"), params![key], player_row).optional()
    }

    /// Their `players.id`, made now if they've never been seen (a ban by ID of someone who never came).
    pub fn player_key(&self, id: &str, name: &str, now: i64) -> Result<i64> {
        let id = id.to_lowercase();
        self.conn.execute(
            "INSERT INTO players (player_id, first_seen, last_seen, name, visits) VALUES (?1, ?2, ?2, ?3, 0)
             ON CONFLICT (player_id) DO NOTHING",
            params![id, now, name],
        )?;
        self.conn.query_row("SELECT id FROM players WHERE player_id = ?1", params![id], |r| r.get(0))
    }

    /// A visit: their row, their name and their address, each with when it was last seen. A join with no name yet
    /// (0.10) is recorded once the name is known.
    pub fn record_join(&self, id: &str, name: &str, ip: Option<&str>, now: i64) -> Result<Joined> {
        let id = id.to_lowercase();
        let before: Option<i64> =
            self.conn.query_row("SELECT last_seen FROM players WHERE player_id = ?1", params![id], |r| r.get(0)).optional()?;
        self.conn.execute(
            "INSERT INTO players (player_id, first_seen, last_seen, name, visits) VALUES (?1, ?2, ?2, ?3, 1)
             ON CONFLICT (player_id) DO UPDATE SET last_seen = excluded.last_seen,
                 name = CASE WHEN excluded.name = '' THEN players.name ELSE excluded.name END,
                 visits = players.visits + 1",
            params![id, now, name],
        )?;
        let key: i64 = self.conn.query_row("SELECT id FROM players WHERE player_id = ?1", params![id], |r| r.get(0))?;
        self.record_name(key, name, now)?;
        if let Some(ip) = ip.filter(|ip| !ip.trim().is_empty()) {
            self.conn.execute(
                "INSERT INTO player_ips (player, ip, first_seen, last_seen) VALUES (?1, ?2, ?3, ?3)
                 ON CONFLICT (player, ip) DO UPDATE SET last_seen = excluded.last_seen",
                params![key, ip.trim(), now],
            )?;
        }
        Ok(Joined { key, before })
    }

    /// A name they're seen under now.
    pub fn record_name(&self, key: i64, name: &str, now: i64) -> Result<()> {
        if name.trim().is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO player_names (player, name, folded, first_seen, last_seen) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT (player, name) DO UPDATE SET last_seen = excluded.last_seen",
            params![key, name, casefold(name), now],
        )?;
        self.conn.execute("UPDATE players SET name = ?2, last_seen = max(last_seen, ?3) WHERE id = ?1", params![key, name, now])?;
        Ok(())
    }

    /// Every name they've been seen under, the latest first.
    pub fn names_of(&self, key: i64) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare("SELECT name FROM player_names WHERE player = ?1 ORDER BY last_seen DESC")?;
        statement.query_map(params![key], |r| r.get(0))?.collect()
    }

    /// Their address last seen, if one is kept.
    pub fn last_ip(&self, key: i64) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT ip FROM player_ips WHERE player = ?1 ORDER BY last_seen DESC LIMIT 1", params![key], |r| r.get(0))
            .optional()
    }

    // ---- ranks -----------------------------------------------------------------------------------------------------

    /// Their rank: their `ranks` row, or an admin Huragok put on every server's list.
    pub fn rank_of(&self, key: i64) -> Result<Rank> {
        let word: Option<String> =
            self.conn.query_row("SELECT rank FROM ranks WHERE player = ?1", params![key], |r| r.get(0)).optional()?;
        let ranked = word.as_deref().and_then(Rank::parse).unwrap_or(Rank::Player);
        let admin: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM standing WHERE kind = 'admin' AND player = ?1 AND lifted IS NULL)",
            params![key],
            |r| r.get(0),
        )?;
        Ok(if admin { ranked.max(Rank::Admin) } else { ranked })
    }

    /// Their rank by player ID (a player never seen has none).
    pub fn rank_by_id(&self, id: &str) -> Result<Rank> {
        match self.player(id)? {
            Some(row) => self.rank_of(row.key),
            None => Ok(Rank::Player),
        }
    }

    /// Whether the Discord bot's Sides keep this player on their side (`sides`, being put there switched on): team
    /// balance never moves them, or Sides would put them back.
    pub fn side_on(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT s.forced FROM sides s JOIN players p ON p.id = s.player WHERE p.player_id = ?1",
                params![id.to_lowercase()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some_and(|forced| forced != 0))
    }

    /// Their one rank now (`Player`: none). An admin is kept on `standing` too, so every server's list has them. A rank
    /// that changes ends a Discord claim's note ([`crate::rank::CLAIMED`]): the rank it would give back at an unlink
    /// speaks only for the claim's own grant, never over a change made since (decided 4 December 2026). Any other note
    /// (who they are) stays.
    pub fn set_rank(&self, key: i64, rank: Rank, by: &str, now: i64) -> Result<()> {
        self.as_one(|book| book.set_rank_now(key, rank, by, now))
    }

    fn set_rank_now(&self, key: i64, rank: Rank, by: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE ranks SET note = NULL WHERE player = ?1 AND rank != ?2 AND instr(note, ?3) > 0",
            params![key, rank.word(), crate::rank::CLAIMED],
        )?;
        if rank == Rank::Player {
            self.conn.execute("DELETE FROM ranks WHERE player = ?1", params![key])?;
        } else {
            self.conn.execute(
                "INSERT INTO ranks (player, rank, by_name, time) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (player) DO UPDATE SET rank = excluded.rank, by_name = excluded.by_name, time = excluded.time",
                params![key, rank.word(), by, now],
            )?;
        }
        if rank == Rank::Admin {
            let listed: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM standing WHERE kind = 'admin' AND player = ?1 AND lifted IS NULL)",
                params![key],
                |r| r.get(0),
            )?;
            if !listed {
                self.conn.execute("INSERT INTO standing (kind, player, since) VALUES ('admin', ?1, ?2)", params![key, now])?;
            }
        } else {
            self.conn.execute(
                "UPDATE standing SET lifted = ?2, lifted_by = ?3 WHERE kind = 'admin' AND player = ?1 AND lifted IS NULL",
                params![key, now, by],
            )?;
        }
        Ok(())
    }

    /// Everyone with a rank, highest first: (key, player ID, name, rank).
    pub fn ranked(&self) -> Result<Vec<(i64, String, String, Rank)>> {
        let mut statement = self.conn.prepare(
            "SELECT p.id, p.player_id, p.name, r.rank FROM ranks r JOIN players p ON p.id = r.player
             UNION SELECT p.id, p.player_id, p.name, 'admin' FROM standing s JOIN players p ON p.id = s.player
             WHERE s.kind = 'admin' AND s.lifted IS NULL AND p.id NOT IN (SELECT player FROM ranks WHERE rank IN ('faculty', 'host'))",
        )?;
        let rows: Vec<(i64, String, String, String)> =
            statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_>>()?;
        let notes = self.rank_notes()?;
        let mut best: HashMap<i64, (i64, String, String, Rank)> = HashMap::new();
        for (key, id, name, word) in rows {
            let rank = Rank::parse(&word).unwrap_or(Rank::Player);
            // Someone listed who has never joined is known by the name their note gives them
            let name = if name.is_empty() { notes.get(&key).map(|note| crate::rank::note_name(note).0).unwrap_or_default() } else { name };
            let entry = best.entry(key).or_insert((key, id, name, rank));
            entry.3 = entry.3.max(rank);
        }
        let mut out: Vec<_> = best.into_values().collect();
        out.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
        Ok(out)
    }

    /// The notes kept beside ranked players (who each one is, as the host wrote it in commands.toml): by `players.id`.
    pub fn rank_notes(&self) -> Result<HashMap<i64, String>> {
        let mut statement = self.conn.prepare("SELECT player, note FROM ranks WHERE note IS NOT NULL AND note != ''")?;
        statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// A ranked player's note.
    pub fn set_rank_note(&self, key: i64, note: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE ranks SET note = ?2 WHERE player = ?1", params![key, note])?;
        Ok(())
    }

    /// Who may run each command, where the host changed it.
    pub fn command_ranks(&self) -> Result<HashMap<String, Needs>> {
        let mut statement = self.conn.prepare("SELECT command, rank FROM command_ranks")?;
        let rows: Vec<(String, String)> = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
        Ok(rows.into_iter().filter_map(|(command, rank)| Needs::parse(&rank).map(|needs| (command, needs))).collect())
    }

    /// Who may run a command set (`None`: back to its own default, the row taken away). Who may change it is
    /// [`crate::rank::may_change`]'s, checked before.
    pub fn set_command_rank(&self, command: &str, needs: Option<Needs>) -> Result<()> {
        match needs {
            Some(needs) => self.conn.execute(
                "INSERT INTO command_ranks (command, rank) VALUES (?1, ?2) ON CONFLICT (command) DO UPDATE SET rank = excluded.rank",
                params![command, needs.word()],
            )?,
            None => self.conn.execute("DELETE FROM command_ranks WHERE command = ?1", params![command])?,
        };
        Ok(())
    }

    // ---- the ledger ------------------------------------------------------------------------------------------------

    /// One action, recorded as it's decided (before the server answers: whatever happens to whoever asked, it's on
    /// the record). Its number, the case number.
    pub fn record(&self, action: &NewAction) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO actions (time, kind, player, target_ip, server, on_server, reach, by_player, by_name, by_rank,
                                  source, reason, duration, expires, evidence, dry_run, ok, reply, picked_as, by_member)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                action.time,
                action.kind,
                action.player,
                action.target_ip,
                action.server,
                action.on_server,
                if action.reach.is_empty() { "every" } else { action.reach },
                action.by_player,
                action.by_name,
                action.by_rank,
                action.source,
                action.reason,
                action.duration,
                action.expires,
                action.evidence,
                yes(action.dry_run),
                yes(action.ok),
                action.reply,
                action.picked_as,
                action.by_member,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// A player's appeal code, made the first time it's asked for: six hex digits, kept for good, the same for that
    /// player (the bot's /appeal takes it as proof it's them).
    pub fn appeal_code(&self, key: i64, player: &str, now: i64) -> Result<String> {
        if let Some(code) = self.conn.query_row("SELECT code FROM appeal_codes WHERE player = ?1", [key], |r| r.get::<_, String>(0)).optional()? {
            return Ok(code);
        }
        use std::hash::{BuildHasher, Hasher};
        let mut last = None;
        for attempt in 0..20u64 {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write(player.as_bytes());
            hasher.write_i64(now);
            hasher.write_u64(attempt);
            let code = format!("{:06X}", hasher.finish() & 0xFF_FFFF);
            match self.conn.execute("INSERT INTO appeal_codes (player, code, time) VALUES (?1, ?2, ?3)", params![key, code, now]) {
                Ok(_) => return Ok(code),
                Err(error) => last = Some(error),
            }
        }
        Err(last.expect("twenty tries"))
    }

    /// The ledger's and the strikes' last rows now: what a confirmed request does is what comes after.
    pub fn marks(&self) -> Result<(i64, i64)> {
        self.conn.query_row("SELECT (SELECT COALESCE(MAX(id), 0) FROM actions), (SELECT COALESCE(MAX(id), 0) FROM strikes)", [], |r| Ok((r.get(0)?, r.get(1)?)))
    }

    /// What was done to a player since [`Book::marks`]: (the ledger's actions that weren't a dry run, strikes). An
    /// event rule's act meanwhile is no mark of a request's: it never confirms one ([`crate::action::RULE_SOURCE`]).
    pub fn marked_since(&self, key: i64, since: (i64, i64)) -> Result<(Vec<i64>, i64)> {
        let mut statement = self.conn.prepare("SELECT id FROM actions WHERE id > ?1 AND player = ?2 AND dry_run = 0 AND source <> 'rule' ORDER BY id")?;
        let actions = statement.query_map(params![since.0, key], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        let strikes = self.conn.query_row("SELECT COUNT(*) FROM strikes WHERE id > ?1 AND player = ?2", params![since.1, key], |r| r.get(0))?;
        Ok((actions, strikes))
    }

    /// What the server answered an action (and the strike it was for, whether it worked).
    pub fn answered(&self, id: i64, ok: bool, reply: &str) -> Result<()> {
        self.conn.execute("UPDATE actions SET ok = ?2, reply = ?3 WHERE id = ?1", params![id, yes(ok), reply])?;
        self.conn.execute("UPDATE strikes SET ok = ?2 WHERE action = ?1", params![id, yes(ok)])?;
        Ok(())
    }

    /// Who gave their latest `kind` that's someone's decision (mute; kick: a plain one, or a ban with a time; ban: one
    /// for good), and their rank: lifting it takes that rank (decided 2 November 2026). A vote's, the server's own and
    /// an event rule's are nobody's decision, and never in force to lift.
    pub fn latest_giver(&self, key: i64, kind: &str) -> Result<Option<(String, Option<String>)>> {
        let which = match kind {
            "kick" => "(kind = 'kick' OR (kind = 'ban' AND duration IS NOT NULL))",
            "ban" => "(kind = 'ban' AND duration IS NULL)",
            _ => "kind = ?2",
        };
        // ?2 is bound for every kind; only the plain kinds read it
        self.conn
            .query_row(
                &format!(
                    "SELECT by_name, by_rank FROM actions WHERE player = ?1 AND {which} AND ok = 1 AND dry_run = 0
                     AND source NOT IN ('vote', 'server', 'rule') AND ?2 IS NOT NULL ORDER BY id DESC LIMIT 1"
                ),
                params![key, kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
    }

    /// Their ledger, newest first.
    pub fn actions_of(&self, key: i64, limit: usize) -> Result<Vec<ActionRow>> {
        let mut statement = self.conn.prepare(
            "SELECT id, time, kind, server, by_name, by_rank, source, reason, duration, dry_run, ok, by_member FROM actions
             WHERE player = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        statement
            .query_map(params![key, limit as i64], |r| {
                Ok(ActionRow {
                    id: r.get(0)?,
                    time: r.get(1)?,
                    kind: r.get(2)?,
                    server: r.get(3)?,
                    by_name: r.get(4)?,
                    by_rank: r.get(5)?,
                    by_member: r.get(11)?,
                    source: r.get(6)?,
                    reason: r.get(7)?,
                    duration: r.get(8)?,
                    dry_run: r.get::<_, i64>(9)? != 0,
                    ok: r.get::<_, i64>(10)? != 0,
                })
            })?
            .collect()
    }

    /// How many of each kind of action they have on the record (not dry runs); an event rule's counted apart, as a
    /// rule's ("rule kick"), never with staff's.
    pub fn counts_of(&self, key: i64) -> Result<Vec<(String, i64)>> {
        let mut statement = self.conn.prepare(
            "SELECT CASE WHEN source = 'rule' THEN 'rule ' ELSE '' END || CASE WHEN kind = 'ban' AND duration IS NOT NULL THEN 'kick' ELSE kind END AS shown,
                    count(*)
             FROM actions WHERE player = ?1 AND dry_run = 0 GROUP BY shown ORDER BY shown",
        )?;
        statement.query_map(params![key], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    // ---- what's in force -------------------------------------------------------------------------------------------

    fn standing_rows(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<StandingRow>> {
        let sql = format!(
            "SELECT s.id, s.kind, s.player, p.player_id, coalesce(p.name, ''), s.ip, s.action, s.since, s.expires,
                    coalesce(a.by_name, ''), coalesce(a.reason, ''), a.server, a.source, a.kind
             FROM standing s LEFT JOIN players p ON p.id = s.player LEFT JOIN actions a ON a.id = s.action
             WHERE {filter} ORDER BY s.since, s.id"
        );
        let mut statement = self.conn.prepare(&sql)?;
        statement
            .query_map(args, |r| {
                let source: Option<String> = r.get(12)?;
                let kind: Option<String> = r.get(13)?;
                Ok(StandingRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    player: r.get(2)?,
                    player_id: r.get(3)?,
                    name: r.get(4)?,
                    ip: r.get(5)?,
                    action: r.get(6)?,
                    since: r.get(7)?,
                    expires: r.get(8)?,
                    by_name: r.get(9)?,
                    reason: r.get(10)?,
                    // Taken in from a server's own list: that server has it already
                    origin: if source.as_deref().is_some_and(|s| s == "game" || s == "console" || s == "list") {
                        r.get(11)?
                    } else {
                        None
                    },
                    given_on: r.get(11)?,
                    plain_kick: kind.as_deref() == Some("kick"),
                })
            })?
            .collect()
    }

    /// Everything of `kind` in force at `now` (not lifted, not run out).
    pub fn standing(&self, kind: &str, now: i64) -> Result<Vec<StandingRow>> {
        self.standing_rows("s.kind = ?1 AND s.lifted IS NULL AND (s.expires IS NULL OR s.expires > ?2)", &[&kind, &now])
    }

    /// What's in force on one player or address.
    pub fn standing_on(&self, kinds: &[&str], target: &str, now: i64) -> Result<Vec<StandingRow>> {
        let target = target.to_lowercase();
        let mut rows = Vec::new();
        for kind in kinds {
            rows.extend(self.standing_rows(
                "s.kind = ?1 AND s.lifted IS NULL AND (s.expires IS NULL OR s.expires > ?2) AND (p.player_id = ?3 OR s.ip = ?3)",
                &[kind, &now, &target],
            )?);
        }
        Ok(rows)
    }

    /// On every server's list from now: for good (`expires` `None`) or until then. One in force already is kept, and
    /// a later end (or none) lengthens it: then `false`. A plain kick (its case a `kick`: the server's own block) and a
    /// timed one (the server's timed ban) are kept apart, as the server holds both and each is lifted its own way
    /// (`pardon`, `unban`): merged, a timed kick made the plain one's row its own, and a let-back sent only the unban
    /// (the audit of 7 December 2026, A10).
    pub fn stand(&self, kind: &str, player: Option<i64>, ip: Option<&str>, action: Option<i64>, now: i64, expires: Option<i64>) -> Result<bool> {
        let plain = |action: Option<i64>| -> Result<bool> {
            let Some(action) = action else { return Ok(false) };
            let kind: Option<String> = self.conn.query_row("SELECT kind FROM actions WHERE id = ?1", params![action], |r| r.get(0)).optional()?;
            Ok(kind.as_deref() == Some("kick"))
        };
        let wanted = if kind == "kick" { Some(plain(action)?) } else { None };
        let mut statement = self.conn.prepare(
            "SELECT id, expires, action FROM standing WHERE kind = ?1 AND lifted IS NULL AND (expires IS NULL OR expires > ?4)
             AND ((?2 IS NOT NULL AND player = ?2) OR (?2 IS NULL AND ip = ?3)) ORDER BY id DESC",
        )?;
        let rows: Vec<(i64, Option<i64>, Option<i64>)> =
            statement.query_map(params![kind, player, ip, now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?;
        let mut existing = None;
        for (id, held, was) in rows {
            if wanted.is_none() || Some(plain(was)?) == wanted {
                existing = Some((id, held));
                break;
            }
        }
        if let Some((id, held)) = existing {
            if let Some(held) = held
                && expires.is_none_or(|new| new > held)
            {
                self.conn.execute("UPDATE standing SET expires = ?2, action = coalesce(?3, action) WHERE id = ?1", params![id, expires, action])?;
            }
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO standing (kind, player, ip, action, since, expires) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![kind, player, ip.map(str::to_lowercase), action, now, expires],
        )?;
        Ok(true)
    }

    /// Off every server's list: each of `kinds` in force on this player (or address). How many.
    pub fn lift(&self, kinds: &[&str], target: &str, by: &str, now: i64) -> Result<usize> {
        let target = target.to_lowercase();
        let mut lifted = 0;
        for kind in kinds {
            lifted += self.conn.execute(
                "UPDATE standing SET lifted = ?3, lifted_by = ?4 WHERE kind = ?1 AND lifted IS NULL
                 AND (expires IS NULL OR expires > ?3)
                 AND (ip = ?2 OR player IN (SELECT id FROM players WHERE player_id = ?2))",
                params![kind, target, now, by],
            )?;
        }
        Ok(lifted)
    }

    /// One row off the list (a plain kick let back), by its number.
    pub fn lift_one(&self, id: i64, by: &str, now: i64) -> Result<()> {
        self.conn.execute("UPDATE standing SET lifted = ?2, lifted_by = ?3 WHERE id = ?1 AND lifted IS NULL", params![id, now, by])?;
        Ok(())
    }

    /// The last of `kinds` taken off Huragok's list for this target: who gave it and why, to know it again on a
    /// server's list that says nothing of when its entries were given (0.10.12's `bans`).
    pub fn last_lifted(&self, kinds: &[&str], target: &str) -> Result<Option<StandingRow>> {
        let target = target.to_lowercase();
        let mut latest: Option<StandingRow> = None;
        for kind in kinds {
            let rows = self.standing_rows(
                "s.kind = ?1 AND s.lifted IS NOT NULL AND (p.player_id = ?2 OR s.ip = ?2)",
                &[kind, &target],
            )?;
            if let Some(row) = rows.into_iter().last()
                && latest.as_ref().is_none_or(|l| row.since >= l.since)
            {
                latest = Some(row);
            }
        }
        Ok(latest)
    }

    /// When a ban on this target last came off Huragok's list, if none is in force now: a server away meanwhile
    /// still has it, and takes it off as it connects.
    pub fn lifted_at(&self, kinds: &[&str], target: &str, now: i64) -> Result<Option<i64>> {
        if !self.standing_on(kinds, target, now)?.is_empty() {
            return Ok(None);
        }
        let target = target.to_lowercase();
        let mut latest: Option<i64> = None;
        for kind in kinds {
            let at: Option<i64> = self.conn.query_row(
                "SELECT max(lifted) FROM standing WHERE kind = ?1 AND lifted IS NOT NULL
                 AND (ip = ?2 OR player IN (SELECT id FROM players WHERE player_id = ?2))",
                params![kind, target],
                |r| r.get(0),
            )?;
            latest = latest.max(at);
        }
        Ok(latest)
    }

    // ---- mutes -----------------------------------------------------------------------------------------------------

    fn mute_rows(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<MuteRow>> {
        let sql = format!(
            "SELECT id, player, time, by_name, reason, duration, starts, ends, kind, shadow FROM mutes WHERE {filter} ORDER BY id"
        );
        let mut statement = self.conn.prepare(&sql)?;
        statement
            .query_map(args, |r| {
                Ok(MuteRow {
                    id: r.get(0)?,
                    player: r.get(1)?,
                    time: r.get(2)?,
                    by_name: r.get(3)?,
                    reason: r.get(4)?,
                    duration: r.get(5)?,
                    starts: r.get(6)?,
                    ends: r.get(7)?,
                    how: MuteHow { kind: MuteKind::parse(&r.get::<_, String>(8)?).unwrap_or_default(), shadow: r.get::<_, i64>(9)? != 0 },
                })
            })?
            .collect()
    }

    /// Their mutes not lifted and not run out: in force, or waiting for them to be back.
    pub fn mutes_of(&self, key: i64, now: i64) -> Result<Vec<MuteRow>> {
        self.mute_rows("player = ?1 AND lifted IS NULL AND (ends IS NULL OR ends > ?2)", &[&key, &now])
    }

    /// Every mute not lifted and not run out.
    pub fn mutes(&self, now: i64) -> Result<Vec<MuteRow>> {
        self.mute_rows("lifted IS NULL AND (ends IS NULL OR ends > ?1)", &[&now])
    }

    /// Where a mute starting at `at` begins counting its own time: after every mute of theirs started and not lifted
    /// that runs past `at` (mutes stack: decided 3 December 2026, a mute on one already
    /// active adds its time), else at `at`. One for good adds nothing to count after: it holds anyway.
    pub fn mute_stack_end(&self, key: i64, at: i64) -> Result<i64> {
        let end: Option<i64> = self.conn.query_row(
            "SELECT max(ends) FROM mutes WHERE player = ?1 AND lifted IS NULL AND starts IS NOT NULL AND ends > ?2",
            params![key, at],
            |r| r.get(0),
        )?;
        Ok(end.unwrap_or(at).max(at))
    }

    /// A mute, kept through rejoins and restarts. `starts` `None`: it starts when they're next on. `how`: what it
    /// silences, and whether they're told. Started, its time is added to the mutes of theirs already on
    /// ([`Book::mute_stack_end`]): it ends that much after the last of them.
    #[allow(clippy::too_many_arguments)] // a mute's columns
    pub fn add_mute(&self, key: i64, action: Option<i64>, time: i64, by: &str, reason: &str, duration: Option<i64>, starts: Option<i64>, how: MuteHow) -> Result<i64> {
        let ends = match (starts, duration) {
            (Some(starts), Some(d)) => Some(self.mute_stack_end(key, starts)? + d),
            _ => None,
        };
        self.conn.execute(
            "INSERT INTO mutes (player, action, time, by_name, reason, duration, starts, ends, kind, shadow) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![key, action, time, by, reason, duration, starts, ends, how.kind.word(), i64::from(how.shadow)],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// They're back (joined at `joined`): a mute waiting for them starts now, if it was given before this join (a
    /// player still listed from before the strike hasn't been back since), its time added to theirs already on and to
    /// each waiting before it (mutes stack). How many started.
    pub fn start_waiting(&self, key: i64, joined: i64) -> Result<usize> {
        let waiting: Vec<(i64, Option<i64>)> = self
            .conn
            .prepare("SELECT id, duration FROM mutes WHERE player = ?1 AND starts IS NULL AND lifted IS NULL AND time < ?2 ORDER BY id")?
            .query_map(params![key, joined], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (id, duration) in &waiting {
            let ends = match duration {
                Some(d) => Some(self.mute_stack_end(key, joined)? + d),
                None => None,
            };
            self.conn.execute("UPDATE mutes SET starts = ?2, ends = ?3 WHERE id = ?1", params![id, joined, ends])?;
        }
        Ok(waiting.len())
    }

    /// When their last mute was lifted, if it was (not run out, nor still on).
    pub fn last_mute_lifted(&self, key: i64) -> Result<Option<i64>> {
        Ok(self.conn.query_row("SELECT lifted FROM mutes WHERE player = ?1 ORDER BY id DESC LIMIT 1", params![key], |r| r.get(0)).optional()?.flatten())
    }

    /// Whether an event rule muted them on a server at `since` or after (sent, and taken). The server keeps one mute a
    /// player, so a mute it holds since then may be the rule's: the rule's own to run out, never Huragok's to lift or
    /// put back (`design/event-rules-next.md`). A rule's mute is only on the ledger: never a row of `mutes`.
    pub fn rule_muted_since(&self, key: i64, since: i64) -> Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM actions WHERE player = ?1 AND kind = 'mute' AND source = 'rule' AND ok = 1 AND dry_run = 0 AND time >= ?2)",
            params![key, since],
            |r| r.get(0),
        )
    }

    /// Every mute of theirs lifted (in force or waiting). How many.
    pub fn lift_mutes(&self, key: i64, by: &str, now: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE mutes SET lifted = ?3, lifted_by = ?2 WHERE player = ?1 AND lifted IS NULL AND (ends IS NULL OR ends > ?3)",
            params![key, by, now],
        )
    }

    /// The mutes a strike's case gave, lifted (a pardoned strike's): its own, and a "kick, then mute" step's mute, a
    /// case of its own recorded with the kick (the same player, time and evidence). Until the audit of 7 December
    /// 2026 (A2) only the kick's case was looked at, so that mute stayed and silenced them on their return.
    pub fn lift_mutes_of(&self, action: i64, by: &str, now: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE mutes SET lifted = ?3, lifted_by = ?2 WHERE lifted IS NULL AND action IN (
                 SELECT b.id FROM actions a JOIN actions b ON b.player IS a.player AND b.time = a.time AND b.evidence IS a.evidence
                 WHERE a.id = ?1 AND (b.id = a.id OR (b.id > a.id AND b.kind = 'mute' AND a.kind IN ('kick', 'ban'))))",
            params![action, by, now],
        )
    }

    // ---- who may join through a VPN anyway (P12) -------------------------------------------------------------------

    /// Every VPN allowance in force, oldest first.
    pub fn vpn_allowed(&self) -> Result<Vec<VpnRow>> {
        let mut statement = self.conn.prepare(
            "SELECT v.id, v.player, p.player_id, coalesce(p.name, ''), v.ip, v.note, v.action, v.since
             FROM vpn_allowed v LEFT JOIN players p ON p.id = v.player WHERE v.lifted IS NULL ORDER BY v.id",
        )?;
        statement
            .query_map([], |r| {
                Ok(VpnRow {
                    id: r.get(0)?,
                    player: r.get(1)?,
                    player_id: r.get(2)?,
                    name: r.get(3)?,
                    ip: r.get(4)?,
                    note: r.get(5)?,
                    action: r.get(6)?,
                    since: r.get(7)?,
                })
            })?
            .collect()
    }

    /// Someone (a player, or an address or range) may join through a VPN: `false` when they may already (its note
    /// brought up to date, as the console's own `vpnallow` does).
    pub fn allow_vpn(&self, player: Option<i64>, ip: Option<&str>, note: &str, action: Option<i64>, now: i64) -> Result<bool> {
        let ip = ip.map(str::to_lowercase);
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM vpn_allowed WHERE lifted IS NULL AND ((?1 IS NOT NULL AND player = ?1) OR (?1 IS NULL AND ip = ?2))",
                params![player, ip],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            self.conn.execute("UPDATE vpn_allowed SET note = ?2, action = coalesce(?3, action) WHERE id = ?1", params![id, note, action])?;
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO vpn_allowed (player, ip, note, action, since) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![player, ip, note, action, now],
        )?;
        Ok(true)
    }

    /// A VPN allowance revoked, by its player ID or its address or range as given. How many.
    pub fn revoke_vpn(&self, target: &str, by: &str, now: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE vpn_allowed SET lifted = ?3, lifted_by = ?2 WHERE lifted IS NULL
             AND (ip = ?1 OR player IN (SELECT id FROM players WHERE player_id = ?1))",
            params![target.to_lowercase(), by, now],
        )
    }

    /// Who gave a case on the ledger, by its number.
    pub fn action_by(&self, action: Option<i64>) -> Result<String> {
        let Some(action) = action else { return Ok(String::new()) };
        Ok(self.conn.query_row("SELECT by_name FROM actions WHERE id = ?1", params![action], |r| r.get(0)).optional()?.unwrap_or_default())
    }

    /// When the last VPN allowance for a target was revoked, while none is in force.
    pub fn vpn_revoked_at(&self, target: &str) -> Result<Option<i64>> {
        let target = target.to_lowercase();
        let in_force: i64 = self.conn.query_row(
            "SELECT count(*) FROM vpn_allowed WHERE lifted IS NULL AND (ip = ?1 OR player IN (SELECT id FROM players WHERE player_id = ?1))",
            params![target],
            |r| r.get(0),
        )?;
        if in_force > 0 {
            return Ok(None);
        }
        self.conn.query_row(
            "SELECT max(lifted) FROM vpn_allowed WHERE ip = ?1 OR player IN (SELECT id FROM players WHERE player_id = ?1)",
            params![target],
            |r| r.get(0),
        )
    }

    // ---- strikes ---------------------------------------------------------------------------------------------------

    /// Their strikes, oldest first.
    pub fn strikes_of(&self, key: i64) -> Result<Vec<StrikeEntry>> {
        let mut statement = self.conn.prepare(
            "SELECT id, time, rule, step, by_name, evidence, action, dry_run, pardoned, does, duration, kick, ok FROM strikes
             WHERE player = ?1 ORDER BY id",
        )?;
        statement
            .query_map(params![key], |r| {
                let does: Option<String> = r.get(9)?;
                Ok(StrikeEntry {
                    id: r.get(0)?,
                    time: r.get(1)?,
                    rule: r.get(2)?,
                    step: r.get(3)?,
                    by_name: r.get(4)?,
                    evidence: r.get(5)?,
                    action: r.get(6)?,
                    dry_run: r.get::<_, i64>(7)? != 0,
                    pardoned: r.get::<_, Option<i64>>(8)?.is_some(),
                    does: does.and_then(|does| Does::from_row(&does, r.get(10).ok().flatten(), r.get(11).ok().flatten()).ok()),
                    ok: r.get::<_, i64>(12)? != 0,
                })
            })?
            .collect()
    }

    /// A strike, with what it did (`does`, as a step's row says it).
    #[allow(clippy::too_many_arguments)] // a strike's columns
    pub fn add_strike(&self, time: i64, server: Option<i64>, key: i64, rule: i64, step: i64, source: &str, evidence: &str, by: &str, action: Option<i64>, expires: Option<i64>, dry_run: bool, does: &Does) -> Result<i64> {
        let (word, duration, kick) = does.row();
        self.conn.execute(
            "INSERT INTO strikes (time, server, player, rule, step, source, evidence, by_name, action, expires, dry_run, does, duration, kick)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![time, server, key, rule, step, source, evidence, by, action, expires, yes(dry_run), word, duration, kick],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Their strikes pardoned: on one rule, or every one (`None`). The strikes pardoned.
    pub fn pardon_strikes(&self, key: i64, rule: Option<i64>, by: &str, now: i64) -> Result<Vec<StrikeEntry>> {
        let mine: Vec<StrikeEntry> = self
            .strikes_of(key)?
            .into_iter()
            .filter(|s| !s.pardoned && rule.is_none_or(|rule| s.rule == rule))
            .collect();
        for strike in &mine {
            self.conn.execute("UPDATE strikes SET pardoned = ?2, pardoned_by = ?3 WHERE id = ?1", params![strike.id, now, by])?;
        }
        Ok(mine)
    }

    // ---- word rules and names --------------------------------------------------------------------------------------

    /// The word rules, live and retired (a retired rule keeps its strikes, and `!pardonplayer` still finds it).
    pub fn rules(&self) -> Result<Rules> {
        let mut statement =
            self.conn.prepare("SELECT id, name, words, report_only, match_names, position, retired FROM word_rules ORDER BY position, id")?;
        let rows: Vec<RuleRow> = statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
            .collect::<Result<_>>()?;
        let mut steps_of = self.conn.prepare("SELECT step, does, duration, kick FROM word_rule_steps WHERE rule = ?1 ORDER BY step")?;
        let mut live = Vec::new();
        let mut retired = Vec::new();
        for (id, name, words, report_only, match_names, position, gone) in rows {
            if gone.is_some() {
                retired.push((id, name));
                continue;
            }
            let rows: Vec<StepRow> =
                steps_of.query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_>>()?;
            let mut rule = WordRule::new(id, &name).with_words(WordRule::words_from(&words));
            rule.report_only = report_only != 0;
            rule.match_names = match_names != 0;
            rule.position = position;
            // A step row that doesn't read leaves the rule with none: RuleSet::load leaves it out, and says why
            rule.steps = WordRule::steps_from_rows(rows).unwrap_or_default();
            live.push(rule);
        }
        Ok((live, retired))
    }

    /// A rule written whole: its row and its steps, as one ([`Book::as_one`]).
    pub fn save_rule(&self, rule: &WordRule) -> Result<()> {
        self.as_one(|book| book.save_rule_now(rule))
    }

    fn save_rule_now(&self, rule: &WordRule) -> Result<()> {
        self.conn.execute(
            "INSERT INTO word_rules (id, name, words, report_only, match_names, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, words = excluded.words, report_only = excluded.report_only,
                 match_names = excluded.match_names, position = excluded.position, retired = NULL",
            params![rule.id, rule.name, rule.words_text(), yes(rule.report_only), yes(rule.match_names), rule.position],
        )?;
        self.conn.execute("DELETE FROM word_rule_steps WHERE rule = ?1", params![rule.id])?;
        for Step { from, does } in &rule.steps {
            let (word, duration, kick) = does.row();
            self.conn.execute(
                "INSERT INTO word_rule_steps (rule, step, does, duration, kick) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![rule.id, i64::from(*from), word, duration, kick],
            )?;
        }
        Ok(())
    }

    /// A rule taken off: retired if strikes point at it (they keep their history), else deleted.
    pub fn remove_rule(&self, id: i64, now: i64) -> Result<()> {
        let struck: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM strikes WHERE rule = ?1)", params![id], |r| r.get(0))?;
        let named: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM names_allowed WHERE rule = ?1)", params![id], |r| r.get(0))?;
        if struck || named {
            self.conn.execute("UPDATE word_rules SET retired = ?2 WHERE id = ?1", params![id, now])?;
        } else {
            // Its id is never given again: a setting naming the rule (findings.act.<type>) would act through the next
            // one made, unsaid (the audit of 7 December 2026, A12)
            self.conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = CAST(max(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER)) AS TEXT)",
                params![RULE_IDS_GIVEN, id.to_string()],
            )?;
            self.conn.execute("DELETE FROM word_rules WHERE id = ?1", params![id])?;
        }
        Ok(())
    }

    /// A free id and place for a new rule (after every one, retired ones too): an id never given before, a deleted
    /// rule's included.
    pub fn next_rule(&self) -> Result<(i64, i64)> {
        self.conn.query_row(
            "SELECT max(coalesce(max(id), 0), coalesce((SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?1), 0)) + 1,
                    coalesce(max(position), 0) + 1 FROM word_rules",
            params![RULE_IDS_GIVEN],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// The banned names: (id, name as written, by, note), the oldest first.
    pub fn banned_names(&self) -> Result<Vec<BannedRow>> {
        let mut statement = self.conn.prepare("SELECT id, name, by_name, note FROM banned_names ORDER BY time, id")?;
        statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
    }

    /// A name banned. False when one that reads the same is banned already.
    pub fn ban_name(&self, name: &str, folded: &str, by: &str, note: &str, now: i64) -> Result<bool> {
        let added = self.conn.execute(
            "INSERT INTO banned_names (name, folded, by_name, time, note) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (folded) DO NOTHING",
            params![name, folded, by, now, if note.is_empty() { None } else { Some(note) }],
        )?;
        Ok(added > 0)
    }

    /// A banned name taken off, by its id.
    pub fn unban_name(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM banned_names WHERE id = ?1", params![id])? > 0)
    }

    /// The names the staff allowed, as `plain_name` reads them.
    pub fn allowed_names(&self) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare("SELECT folded FROM names_allowed")?;
        statement.query_map([], |r| r.get(0))?.collect()
    }

    /// A name the staff allowed. False when it was allowed already.
    pub fn allow_name(&self, folded: &str, name: &str, rule: Option<i64>, by: &str, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT INTO names_allowed (folded, name, rule, by_name, time) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (folded) DO NOTHING",
            params![folded, name, rule, by, now],
        )? > 0)
    }

    // ---- votes, requests, notices ----------------------------------------------------------------------------------

    /// Whose votes are away now, newest first.
    pub fn no_votes(&self, now: i64) -> Result<Vec<NoVoteRow>> {
        let mut statement = self.conn.prepare(
            "SELECT id, player, by_name, by_rank, coalesce(reason, ''), since, until FROM no_votes
             WHERE lifted IS NULL AND (until IS NULL OR until > ?1) ORDER BY since DESC, id DESC",
        )?;
        statement
            .query_map(params![now], |r| {
                Ok(NoVoteRow {
                    id: r.get(0)?,
                    player: r.get(1)?,
                    by_name: r.get(2)?,
                    by_rank: r.get(3)?,
                    reason: r.get(4)?,
                    since: r.get(5)?,
                    until: r.get(6)?,
                })
            })?
            .collect()
    }

    /// Their votes taken away: a new one replaces the old.
    #[allow(clippy::too_many_arguments)] // a row's columns
    pub fn no_vote(&self, key: i64, by: &str, rank: Rank, reason: &str, server: Option<i64>, now: i64, until: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE no_votes SET lifted = ?2, lifted_by = 'a newer !novote' WHERE player = ?1 AND lifted IS NULL",
            params![key, now],
        )?;
        self.conn.execute(
            "INSERT INTO no_votes (player, by_name, by_rank, reason, server, since, until) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![key, by, rank.word(), reason, server, now, until],
        )?;
        Ok(())
    }

    /// Their votes given back. How many rows.
    pub fn allow_votes(&self, key: i64, by: &str, now: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE no_votes SET lifted = ?2, lifted_by = ?3 WHERE player = ?1 AND lifted IS NULL AND (until IS NULL OR until > ?2)",
            params![key, now, by],
        )
    }

    fn request_rows(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<RequestRow>> {
        let sql = format!(
            "SELECT id, coalesce(slot, 0), time, server, by_player, by_name, command, target, coalesce(target_name, ''),
                    coalesce(words, '[]'), needs, kind FROM requests WHERE {filter} ORDER BY slot, id"
        );
        let mut statement = self.conn.prepare(&sql)?;
        statement
            .query_map(args, |r| {
                let words: String = r.get(9)?;
                let needs: Option<String> = r.get(10)?;
                let kind: Option<String> = r.get(11)?;
                Ok(RequestRow {
                    kind: kind.as_deref().and_then(MuteKind::parse).unwrap_or_default(),
                    needs: needs.as_deref().and_then(Rank::parse),
                    id: r.get(0)?,
                    slot: r.get(1)?,
                    time: r.get(2)?,
                    server: r.get(3)?,
                    by_player: r.get(4)?,
                    by_name: r.get(5)?,
                    command: r.get(6)?,
                    target: r.get(7)?,
                    target_name: r.get(8)?,
                    words: serde_json::from_str(&words).unwrap_or_default(),
                })
            })?
            .collect()
    }

    /// The requests waiting, lowest number first.
    pub fn waiting_requests(&self) -> Result<Vec<RequestRow>> {
        self.request_rows("status = 'waiting'", &[])
    }

    /// A request, waiting under the lowest number free; `needs`: `Some(Admin)` when only an admin may confirm it;
    /// `kind`: a mute's, when a form picked voice or text only. Its number.
    #[allow(clippy::too_many_arguments)] // a request's columns
    pub fn add_request(&self, now: i64, server: Option<i64>, by: Option<i64>, by_name: &str, command: &str, target: Option<i64>, target_name: &str, words: &[String], needs: Option<Rank>, kind: Option<MuteKind>) -> Result<i64> {
        let taken: Vec<i64> = self.waiting_requests()?.into_iter().map(|r| r.slot).collect();
        let slot = (1..).find(|n| !taken.contains(n)).unwrap_or(1);
        let needs = needs.filter(|rank| *rank == Rank::Admin).map(|rank| rank.word());
        let kind = kind.filter(|k| *k != MuteKind::All).map(MuteKind::word);
        self.conn.execute(
            "INSERT INTO requests (slot, time, server, by_player, by_name, command, target, target_name, words, status, needs, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'waiting', ?10, ?11)",
            params![slot, now, server, by, by_name, command, target, target_name, serde_json::to_string(words).unwrap_or_default(), needs, kind],
        )?;
        Ok(slot)
    }

    /// A request decided: `confirmed` (`ran`: what ran, as the command typed), `denied`, `dropped`. Its number is free
    /// again.
    #[allow(clippy::too_many_arguments)] // a decision's columns
    pub fn decide_request(&self, id: i64, status: &str, by: &str, why: &str, outcome: &str, ran: Option<&str>, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE requests SET status = ?2, decided = ?6, decided_by = ?3, why = ?4, outcome = ?5, slot = NULL, done = ?6, ran = ?7
             WHERE id = ?1",
            params![id, status, by, why, outcome, now, ran],
        )?;
        Ok(())
    }

    /// What ran when a request was confirmed.
    pub fn request_ran(&self, id: i64) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT ran FROM requests WHERE id = ?1", params![id], |r| r.get(0)).optional()?.flatten())
    }

    /// Requests decided that the one who asked hasn't been told about: (id, line).
    pub fn untold_outcomes(&self, by: i64) -> Result<Vec<(i64, String)>> {
        let mut statement = self.conn.prepare(
            "SELECT id, coalesce(outcome, '') FROM requests WHERE by_player = ?1 AND status != 'waiting' AND told = 0 ORDER BY id",
        )?;
        statement.query_map(params![by], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// The one who asked has been told.
    pub fn told_outcome(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE requests SET told = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// A line to give a player when they next join.
    pub fn add_notice(&self, key: i64, text: &str, now: i64) -> Result<()> {
        self.conn.execute("INSERT INTO notices (time, player, text) VALUES (?1, ?2, ?3)", params![now, key, text])?;
        Ok(())
    }

    /// Their lines waiting.
    pub fn notices_for(&self, key: i64) -> Result<Vec<(i64, String)>> {
        let mut statement = self.conn.prepare("SELECT id, text FROM notices WHERE player = ?1 AND delivered IS NULL ORDER BY id")?;
        statement.query_map(params![key], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// A line given.
    pub fn delivered(&self, id: i64, now: i64) -> Result<()> {
        self.conn.execute("UPDATE notices SET delivered = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    // ---- voice toggles ---------------------------------------------------------------------------------------------

    fn toggle_rows(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<ToggleRow>> {
        let sql = format!("SELECT server, key, value, before, had_own, until, coalesce(by_name, ''), time FROM voice_toggles WHERE {filter} ORDER BY until");
        let mut statement = self.conn.prepare(&sql)?;
        statement
            .query_map(args, |r| {
                let value: String = r.get(2)?;
                let before: Option<String> = r.get(3)?;
                Ok(ToggleRow {
                    server: r.get(0)?,
                    key: r.get(1)?,
                    value: value == "true",
                    before: before.map(|b| b == "true"),
                    had_own: r.get::<_, i64>(4)? != 0,
                    until: r.get(5)?,
                    by_name: r.get(6)?,
                    time: r.get(7)?,
                })
            })?
            .collect()
    }

    /// A server's timed toggle running for a key.
    pub fn toggle(&self, server: i64, key: &str) -> Result<Option<ToggleRow>> {
        Ok(self.toggle_rows("server = ?1 AND key = ?2", &[&server, &key])?.into_iter().next())
    }

    /// The toggles whose time is up.
    pub fn toggles_due(&self, now: i64) -> Result<Vec<ToggleRow>> {
        self.toggle_rows("until <= ?1", &[&now])
    }

    /// Whether the toggles wrote a key into a server's own block, and if so whether the block set it itself before
    /// (`voice_toggled`): `Some(had_own)`.
    pub fn toggled(&self, server: i64, key: &str) -> Result<Option<bool>> {
        self.conn
            .query_row("SELECT had_own FROM voice_toggled WHERE server = ?1 AND key = ?2", params![server, key], |r| r.get::<_, i64>(0))
            .optional()
            .map(|had| had.map(|had| had != 0))
    }

    /// The toggles wrote a key into a server's own block (the first time only: what the block had before stays).
    pub fn set_toggled(&self, server: i64, key: &str, had_own: bool, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO voice_toggled (server, key, had_own, time) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (server, key) DO NOTHING",
            params![server, key, yes(had_own), now],
        )?;
        Ok(())
    }

    /// A key the toggles wrote came out of the block again: as before any toggle.
    pub fn drop_toggled(&self, server: i64, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM voice_toggled WHERE server = ?1 AND key = ?2", params![server, key])?;
        Ok(())
    }

    /// A timed toggle's record written whole.
    pub fn set_toggle(&self, row: &ToggleRow) -> Result<()> {
        let word = |b: bool| if b { "true" } else { "false" };
        self.conn.execute(
            "INSERT INTO voice_toggles (server, key, value, before, had_own, until, by_name, time) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (server, key) DO UPDATE SET value = excluded.value, before = excluded.before, had_own = excluded.had_own,
                 until = excluded.until, by_name = excluded.by_name, time = excluded.time",
            params![row.server, row.key, word(row.value), row.before.map(word), yes(row.had_own), row.until, row.by_name, row.time],
        )?;
        Ok(())
    }

    /// A timed toggle's record gone.
    pub fn drop_toggle(&self, server: i64, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM voice_toggles WHERE server = ?1 AND key = ?2", params![server, key])?;
        Ok(())
    }

    // ---- chat, messages, tickets -----------------------------------------------------------------------------------

    /// A line of chat (600 characters at most), kept 30 days.
    pub fn add_chat(&self, now: i64, server: i64, key: Option<i64>, name: &str, channel: &str, text: &str) -> Result<()> {
        let text: String = text.chars().take(crate::text::MAX_LENGTH).collect();
        self.conn.execute(
            "INSERT INTO chat (time, server, player, name, channel, text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now, server, key, name, channel, text],
        )?;
        Ok(())
    }

    /// Their last lines of chat, newest first: (time, server, text).
    pub fn said(&self, key: i64, limit: usize) -> Result<Vec<(i64, Option<i64>, String)>> {
        let mut statement = self.conn.prepare("SELECT time, server, text FROM chat WHERE player = ?1 ORDER BY time DESC, rowid DESC LIMIT ?2")?;
        statement.query_map(params![key, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
    }

    /// How many strikes point at a rule (taken off, it's retired when there are any: they keep their history).
    pub fn strikes_on_rule(&self, id: i64) -> Result<i64> {
        self.conn.query_row("SELECT count(*) FROM strikes WHERE rule = ?1", params![id], |r| r.get(0))
    }

    /// Two rules put in new places, each `(id, place)` (moving one up or down the list).
    pub fn swap_rules(&self, a: (i64, i64), b: (i64, i64)) -> Result<()> {
        self.conn.execute("UPDATE word_rules SET position = ?2 WHERE id = ?1", params![a.0, a.1])?;
        self.conn.execute("UPDATE word_rules SET position = ?2 WHERE id = ?1", params![b.0, b.1])?;
        Ok(())
    }

    /// A ticket for the staff (Discord posts it later): its number. One open with the same `problem` is touched instead.
    #[allow(clippy::too_many_arguments)] // a ticket's parts
    pub fn open_ticket(&self, kind: &str, player: Option<i64>, server: Option<i64>, problem: &str, card: &str, line: &str, now: i64) -> Result<i64> {
        let open: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM tickets WHERE problem = ?1 AND state IN ('open', 'active') ORDER BY id DESC LIMIT 1",
                params![problem],
                |r| r.get(0),
            )
            .optional()?;
        let id = match open {
            Some(id) => {
                self.conn.execute("UPDATE tickets SET touched = ?2 WHERE id = ?1", params![id, now])?;
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO tickets (opened, touched, kind, state, player, server, problem, card, part)
                     VALUES (?1, ?1, ?2, 'open', ?3, ?4, ?5, ?6, 'VRGL')",
                    params![now, kind, player, server, problem, card],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        self.conn.execute("INSERT INTO ticket_lines (ticket, time, text) VALUES (?1, ?2, ?3)", params![id, now, line])?;
        Ok(id)
    }

    // ---- echoes ----------------------------------------------------------------------------------------------------

    /// A mark kept (X12).
    pub fn add_echo(&self, server: i64, kind: &str, target: &str, until: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO echoes (server, kind, target, until) VALUES (?1, ?2, ?3, ?4)",
            params![server, kind, target.to_lowercase(), until],
        )?;
        Ok(())
    }

    /// A mark used up or taken back: one row.
    pub fn remove_echo(&self, server: i64, kind: &str, target: &str, until: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM echoes WHERE id = (SELECT id FROM echoes WHERE server = ?1 AND kind = ?2 AND target = ?3 AND until = ?4 LIMIT 1)",
            params![server, kind, target.to_lowercase(), until],
        )?;
        Ok(())
    }

    /// The marks still waiting: (server, kind, target, until).
    pub fn echoes(&self, now: i64) -> Result<Vec<(i64, String, String, i64)>> {
        let mut statement = self.conn.prepare("SELECT server, kind, target, until FROM echoes WHERE until > ?1 ORDER BY id")?;
        statement.query_map(params![now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
    }
}

impl Seen for Book<'_> {
    fn named(&self, plain: &str) -> Vec<SeenPlayer> {
        let read = || -> Result<Vec<SeenPlayer>> {
            let mut statement = self.conn.prepare(
                "SELECT p.player_id, n.name, p.last_seen FROM player_names n JOIN players p ON p.id = n.player
                 WHERE n.folded = ?1 GROUP BY p.id ORDER BY p.last_seen DESC LIMIT 20",
            )?;
            statement.query_map(params![plain], |r| Ok(SeenPlayer { id: r.get(0)?, name: r.get(1)?, last_seen: r.get(2)? }))?.collect()
        };
        read().unwrap_or_default()
    }

    fn names_starting(&self, word: &str) -> Vec<String> {
        let read = || -> Result<Vec<String>> {
            let pattern = format!("{} %", word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let mut statement =
                self.conn.prepare("SELECT DISTINCT name FROM player_names WHERE folded LIKE ?1 ESCAPE '\\' LIMIT 50")?;
            statement.query_map(params![pattern], |r| r.get(0))?.collect()
        };
        read().unwrap_or_default()
    }

    fn by_id(&self, id: &str) -> Option<SeenPlayer> {
        self.player(id).ok().flatten().map(|row| SeenPlayer { id: row.id, name: row.name, last_seen: row.last_seen })
    }

    fn id_starting(&self, start: &str) -> Vec<SeenPlayer> {
        let read = || -> Result<Vec<SeenPlayer>> {
            let mut statement = self.conn.prepare(&format!("{PLAYER} WHERE player_id LIKE ?1 ORDER BY last_seen DESC LIMIT 10"))?;
            statement
                .query_map(params![format!("{}%", start.to_lowercase())], player_row)?
                .map(|row| row.map(|row| SeenPlayer { id: row.id, name: row.name, last_seen: row.last_seen }))
                .collect()
        };
        read().unwrap_or_default()
    }
}

/// A rule's steps written as the ladder reads them, for `!rules` (kept here so the book and the commands agree).
pub fn steps_text(rule: &WordRule) -> String {
    if rule.report_only {
        return "reports only".to_owned();
    }
    rule.steps.iter().map(|step| format!("{}: {}", step.from, step.does)).collect::<Vec<_>>().join(", ")
}

/// A step's kind, for code that only needs to know whether it removes them.
pub fn removes(does: &Does) -> bool {
    does.removes()
}
