//! Findings in the database (`findings`, schema 7; D35, P18): kept with their evidence, the chat they're read from,
//! and who saw them.

use db::rusqlite::{OptionalExtension, Row, params};

use super::{Book, Result};

/// A finding to keep.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewFinding {
    /// When (Huragok's clock).
    pub time: i64,
    /// The server.
    pub server: Option<i64>,
    /// Its type's word (`call`, `kick_votes`…).
    pub kind: String,
    /// For staff to look at (else a highlight).
    pub review: bool,
    /// Whom it's about, as `players.id`.
    pub player: Option<i64>,
    /// Their name, as said.
    pub name: String,
    /// Who brought it, as `players.id`.
    pub by_player: Option<i64>,
    /// Their name.
    pub by_name: String,
    /// In a few words.
    pub title: String,
    /// What's behind it.
    pub detail: String,
    /// Why it's unverified, when it is.
    pub unverified: Option<String>,
    /// The chat around it (JSON), for one to review.
    pub evidence: Option<String>,
    /// While the chat after it is gathered: until when.
    pub capture_until: Option<i64>,
    /// What acting on it did.
    pub acted: Option<String>,
}

/// A finding as kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingRow {
    /// Its number.
    pub id: i64,
    /// When.
    pub time: i64,
    /// The server, by id.
    pub server: Option<i64>,
    /// Its name ("" for none).
    pub server_name: String,
    /// Its type's word.
    pub kind: String,
    /// For staff to look at (else a highlight).
    pub review: bool,
    /// Whom it's about: their player ID ("" when unknown) and name.
    pub player_id: String,
    /// See `player_id`.
    pub name: String,
    /// Who brought it: their player ID ("" when unknown) and name.
    pub by_id: String,
    /// See `by_id`.
    pub by_name: String,
    /// In a few words.
    pub title: String,
    /// What's behind it.
    pub detail: String,
    /// Why it's unverified, when it is.
    pub unverified: Option<String>,
    /// The chat around it (JSON).
    pub evidence: Option<String>,
    /// While the chat after it is gathered: until when.
    pub capture_until: Option<i64>,
    /// What acting on it did.
    pub acted: Option<String>,
    /// The ticket the bot posted it as.
    pub ticket: Option<i64>,
    /// When it was marked seen, and by whom.
    pub seen: Option<i64>,
    /// See `seen`.
    pub seen_by: Option<String>,
}

const FINDING: &str = "SELECT f.id, f.time, f.server, coalesce(s.name, ''), f.kind, f.review, coalesce(p.player_id, ''), f.name,
        coalesce(b.player_id, ''), f.by_name, f.title, f.detail, f.unverified, f.evidence, f.capture_until, f.acted, f.ticket,
        f.seen, f.seen_by
     FROM findings f LEFT JOIN servers s ON s.id = f.server LEFT JOIN players p ON p.id = f.player
     LEFT JOIN players b ON b.id = f.by_player";

fn finding_row(r: &Row<'_>) -> Result<FindingRow> {
    Ok(FindingRow {
        id: r.get(0)?,
        time: r.get(1)?,
        server: r.get(2)?,
        server_name: r.get(3)?,
        kind: r.get(4)?,
        review: r.get::<_, i64>(5)? != 0,
        player_id: r.get(6)?,
        name: r.get(7)?,
        by_id: r.get(8)?,
        by_name: r.get(9)?,
        title: r.get(10)?,
        detail: r.get(11)?,
        unverified: r.get(12)?,
        evidence: r.get(13)?,
        capture_until: r.get(14)?,
        acted: r.get(15)?,
        ticket: r.get(16)?,
        seen: r.get(17)?,
        seen_by: r.get(18)?,
    })
}

/// A line of chat, as evidence takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    /// Its place in `chat` (rows come in order).
    pub row: i64,
    /// When.
    pub time: i64,
    /// Who said it.
    pub name: String,
    /// Where (`all`, `team`).
    pub channel: String,
    /// What.
    pub text: String,
}

/// Which findings are marked seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seeing {
    /// One, by its number.
    One(i64),
    /// Every one about or by a player (`players.id`).
    Player(i64),
    /// Every one posted as this Discord ticket (its ticket closed there: decided 3 December 2026).
    Ticket(i64),
    /// Every one.
    All,
}

impl Book<'_> {
    /// A finding kept: its number.
    pub fn add_finding(&self, f: &NewFinding) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO findings (time, server, kind, review, player, name, by_player, by_name, title, detail, unverified,
                                   evidence, capture_until, acted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                f.time,
                f.server,
                f.kind,
                i64::from(f.review),
                f.player,
                f.name,
                f.by_player,
                f.by_name,
                f.title,
                f.detail,
                f.unverified,
                f.evidence,
                f.capture_until,
                f.acted
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// One finding.
    pub fn finding(&self, id: i64) -> Result<Option<FindingRow>> {
        self.conn.query_row(&format!("{FINDING} WHERE f.id = ?1"), params![id], finding_row).optional()
    }

    /// The latest findings, newest first.
    pub fn findings(&self, limit: usize) -> Result<Vec<FindingRow>> {
        let mut statement = self.conn.prepare(&format!("{FINDING} ORDER BY f.id DESC LIMIT ?1"))?;
        statement.query_map(params![limit as i64], finding_row)?.collect()
    }

    /// How many findings to review nobody has marked seen.
    pub fn findings_unseen(&self) -> Result<i64> {
        self.conn.query_row("SELECT count(*) FROM findings WHERE seen IS NULL AND review = 1", [], |r| r.get(0))
    }

    /// The findings whose chat after them is still being gathered, on a server (`None`: every server).
    pub fn findings_capturing(&self, server: Option<i64>) -> Result<Vec<FindingRow>> {
        let mut statement = self.conn.prepare(&format!("{FINDING} WHERE f.capture_until IS NOT NULL AND (?1 IS NULL OR f.server = ?1) ORDER BY f.id"))?;
        statement.query_map(params![server], finding_row)?.collect()
    }

    /// A finding's evidence written again; `until` none once the chat after it is in.
    pub fn set_evidence(&self, id: i64, evidence: &str, until: Option<i64>) -> Result<()> {
        self.conn.execute("UPDATE findings SET evidence = ?2, capture_until = ?3 WHERE id = ?1", params![id, evidence, until])?;
        Ok(())
    }

    /// What acting on a finding did.
    pub fn finding_acted(&self, id: i64, acted: &str) -> Result<()> {
        self.conn.execute("UPDATE findings SET acted = ?2 WHERE id = ?1", params![id, acted])?;
        Ok(())
    }

    /// Findings marked seen, by `by` at `now`: their numbers (those already seen are left as they were).
    pub fn see_findings(&self, which: Seeing, by: &str, now: i64) -> Result<Vec<i64>> {
        let (filter, value) = match which {
            Seeing::One(id) => ("id = ?3", Some(id)),
            Seeing::Player(key) => ("(player = ?3 OR by_player = ?3)", Some(key)),
            Seeing::Ticket(ticket) => ("ticket = ?3", Some(ticket)),
            Seeing::All => ("?3 IS NULL", None),
        };
        let mut statement = self.conn.prepare(&format!("UPDATE findings SET seen = ?1, seen_by = ?2 WHERE seen IS NULL AND {filter} RETURNING id"))?;
        let mut ids: Vec<i64> = statement.query_map(params![now, by, value], |r| r.get(0))?.collect::<Result<_>>()?;
        ids.sort_unstable();
        Ok(ids)
    }

    /// The newest line of chat's place (0 for none): lines after it are after now.
    pub fn chat_top(&self) -> Result<i64> {
        self.conn.query_row("SELECT coalesce(max(rowid), 0) FROM chat", [], |r| r.get(0))
    }

    /// A server's chat from `since` on, up to `before` (a place, inclusive), the last `limit` of it, oldest first.
    pub fn chat_before(&self, server: i64, since: i64, before: i64, limit: usize) -> Result<Vec<ChatLine>> {
        let mut statement = self.conn.prepare(
            "SELECT rowid, time, name, channel, text FROM chat WHERE server = ?1 AND time >= ?2 AND rowid <= ?3
             ORDER BY rowid DESC LIMIT ?4",
        )?;
        let mut lines: Vec<ChatLine> = statement
            .query_map(params![server, since, before, limit as i64], |r| Ok(ChatLine { row: r.get(0)?, time: r.get(1)?, name: r.get(2)?, channel: r.get(3)?, text: r.get(4)? }))?
            .collect::<Result<_>>()?;
        lines.reverse();
        Ok(lines)
    }

    /// A server's chat after a place, up to `until`, the first `limit` of it, oldest first.
    pub fn chat_after(&self, server: i64, after: i64, until: i64, limit: usize) -> Result<Vec<ChatLine>> {
        let mut statement = self.conn.prepare(
            "SELECT rowid, time, name, channel, text FROM chat WHERE server = ?1 AND rowid > ?2 AND time <= ?3 ORDER BY rowid LIMIT ?4",
        )?;
        statement
            .query_map(params![server, after, until, limit as i64], |r| Ok(ChatLine { row: r.get(0)?, time: r.get(1)?, name: r.get(2)?, channel: r.get(3)?, text: r.get(4)? }))?
            .collect()
    }

    /// A line added to a ticket (the bot shows it on the ticket's card).
    pub fn add_ticket_line(&self, ticket: i64, time: i64, text: &str) -> Result<()> {
        self.conn.execute("INSERT INTO ticket_lines (ticket, time, text) VALUES (?1, ?2, ?3)", params![ticket, time, text])?;
        Ok(())
    }
}
