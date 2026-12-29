//! The rules' marks and counters in the database (`rule_marks`, `rule_counters`, schema 14), and the player's facts the
//! next round's conditions read (`design/event-rules-next.md`): links, strikes in force, the names they've used, and
//! a rule's staff note. Marks and counters are kept by players' IDs, never `players.id`.

use db::rusqlite::{OptionalExtension, params};

use super::{Book, Result};
use crate::event_rules::store::{CounterKey, MarkKey, Until};

/// How long a player's counters are kept after they were last seen.
pub const COUNTERS_KEPT_DAYS: i64 = 30;

impl Book<'_> {
    /// Every mark kept (those past their time too: Vergil tidies them).
    pub fn rule_marks(&self) -> Result<Vec<(MarkKey, Until)>> {
        let mut statement = self.conn.prepare("SELECT name, player, about, server, until FROM rule_marks")?;
        let rows = statement.query_map([], |r| Ok((MarkKey { name: r.get(0)?, player: r.get(1)?, about: r.get(2)?, server: r.get(3)? }, r.get(4)?)))?;
        rows.collect()
    }

    /// A mark put on (made again from now: its time the new one's), by a rule.
    pub fn put_rule_mark(&self, key: &MarkKey, until: Until, rule: i64, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rule_marks (name, player, about, server, until, made, rule) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (name, player, about, server) DO UPDATE SET until = excluded.until, made = excluded.made, rule = excluded.rule",
            params![key.name, key.player, key.about, key.server, until, now, rule],
        )?;
        Ok(())
    }

    /// A mark taken off: whether there was one.
    pub fn take_rule_mark(&self, key: &MarkKey) -> Result<bool> {
        let gone = self.conn.execute(
            "DELETE FROM rule_marks WHERE name = ?1 AND player = ?2 AND about = ?3 AND server = ?4",
            params![key.name, key.player, key.about, key.server],
        )?;
        Ok(gone > 0)
    }

    /// The marks past their time, taken out: how many.
    pub fn tidy_rule_marks(&self, now: i64) -> Result<usize> {
        self.conn.execute("DELETE FROM rule_marks WHERE until IS NOT NULL AND until <= ?1", params![now])
    }

    /// Every counter's value kept: (key, value, period).
    pub fn rule_counters(&self) -> Result<Vec<(CounterKey, i64, String)>> {
        let mut statement = self.conn.prepare("SELECT name, player, server, value, period FROM rule_counters")?;
        let rows = statement.query_map([], |r| Ok((CounterKey { name: r.get(0)?, player: r.get(1)?, server: r.get(2)? }, r.get(3)?, r.get(4)?)))?;
        rows.collect()
    }

    /// A counter's value set, in its period.
    pub fn set_rule_counter(&self, key: &CounterKey, value: i64, period: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rule_counters (name, player, server, value, period, changed) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (name, player, server) DO UPDATE SET value = excluded.value, period = excluded.period, changed = excluded.changed",
            params![key.name, key.player, key.server, value, period, now],
        )?;
        Ok(())
    }

    /// The counters of players last seen more than [`COUNTERS_KEPT_DAYS`] ago taken out: whose (their IDs).
    pub fn forget_old_rule_counters(&self, now: i64) -> Result<Vec<String>> {
        let before = now - COUNTERS_KEPT_DAYS * 86_400;
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT c.player FROM rule_counters c LEFT JOIN players p ON p.player_id = c.player
             WHERE c.player != '' AND coalesce(p.last_seen, c.changed) < ?1",
        )?;
        let gone: Vec<String> = statement.query_map(params![before], |r| r.get(0))?.collect::<Result<_>>()?;
        for player in &gone {
            self.conn.execute("DELETE FROM rule_counters WHERE player = ?1", params![player])?;
        }
        Ok(gone)
    }

    /// Whether a player (`players.id`) was kicked on a server since `since` by anyone but a rule (staff, a vote, the
    /// server itself): a kick that still counts on the server's own kick timer (`kick_blocks`), which a rule's
    /// `pardon` would wipe (the host, 29 December 2026: "pardon when clean").
    pub fn kicked_there_since(&self, key: i64, server: i64, since: i64) -> Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM actions WHERE player = ?1 AND kind = 'kick' AND source <> 'rule' AND ok = 1 AND dry_run = 0
                            AND time > ?3 AND (server = ?2 OR on_server = ?2))",
            params![key, server, since],
            |r| r.get(0),
        )
    }

    /// Whether a player (`players.id`) has linked their Discord.
    pub fn is_linked(&self, key: i64) -> Result<bool> {
        self.conn.query_row("SELECT EXISTS (SELECT 1 FROM links WHERE player = ?1)", params![key], |r| r.get(0))
    }

    /// The Discord member a player's link names, by their player ID (none: they haven't linked).
    pub fn linked_member(&self, id: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT l.member FROM links l JOIN players p ON p.id = l.player WHERE p.player_id = ?1", params![id.to_lowercase()], |r| r.get(0))
            .optional()
    }

    /// The links made after `since` (seconds since 1970): each player's ID and when, oldest first.
    pub fn links_since(&self, since: i64) -> Result<Vec<(String, i64)>> {
        let mut statement = self.conn.prepare("SELECT p.player_id, l.time FROM links l JOIN players p ON p.id = l.player WHERE l.time > ?1 ORDER BY l.time")?;
        let rows = statement.query_map(params![since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    /// When the newest link was made (none: no links).
    pub fn newest_link(&self) -> Result<Option<i64>> {
        self.conn.query_row("SELECT max(time) FROM links", [], |r| r.get(0))
    }

    /// A player's strikes in force now: not pardoned, not a dry run, not run out.
    pub fn strikes_in_force(&self, key: i64, now: i64) -> Result<u32> {
        self.conn.query_row(
            "SELECT count(*) FROM strikes WHERE player = ?1 AND dry_run = 0 AND pardoned IS NULL AND (expires IS NULL OR expires > ?2)",
            params![key, now],
            |r| r.get(0),
        )
    }

    /// Whether a player has been seen under a name before (any case).
    pub fn knows_name(&self, key: i64, name: &str) -> Result<bool> {
        let found: Option<i64> =
            self.conn.query_row("SELECT 1 FROM player_names WHERE player = ?1 AND folded = ?2", params![key, crate::text::casefold(name)], |r| r.get(0)).optional()?;
        Ok(found.is_some())
    }

    /// A staff note on a player's record, by a rule (`by`: as the note names who wrote it).
    pub fn add_rule_note(&self, key: i64, text: &str, by: &str, now: i64) -> Result<i64> {
        self.conn.execute("INSERT INTO notes (player, text, by_name, by_id, time, expires) VALUES (?1, ?2, ?3, NULL, ?4, NULL)", params![key, text, by, now])?;
        Ok(self.conn.last_insert_rowid())
    }
}
