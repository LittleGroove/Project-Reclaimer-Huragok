//! The book: every server's warnings now, and what's been dismissed (the Python version's `Warnings`, kept in the
//! database where it kept them in memory).
//!
//! - **Raised once.** A warning is known by its server and its id (rule, and key). Set again with the same words it's
//!   nothing; with other words it's kept up to date, silently. Only a new one is [`Change::Raised`].
//! - **Kept** in the `warnings` table, so Huragok's own restart never raises one again (X6: the Python version raised
//!   every one again at each start, and its Discord alerts with them), and what a server's log said stays shown until
//!   it lapses.
//! - **Cleared** when its checker no longer finds it ([`Book::sync`] per source), or its time is up ([`Book::lapse`]).
//! - **Dismissed** per server: hidden while what it's about is the same (its file unchanged, the same fact), and
//!   until it clears: a warning raised again later is shown again (the Python version kept a dismissal of a warning
//!   about no file for good, so a crash loop dismissed once hid every later one).

use std::collections::{BTreeMap, HashMap};

use db::rusqlite::{Connection, params};

use crate::catalogue::{Kind, Rule, fill, rule_of};
use crate::checks::{About, Finding};

/// A warning raised on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The server's id.
    pub server: i64,
    /// Its id there: the rule's, then `:` and its key when it has one.
    pub id: String,
    /// Its rule.
    pub rule: &'static Rule,
    /// Its words, filled in.
    pub text: String,
    /// What to do, filled in (`""`: nothing to say).
    pub fix: String,
    /// What it's about.
    pub about: About,
    /// The checker that raised it.
    pub source: String,
    /// When it was raised, seconds since 1970.
    pub since: i64,
    /// When it lapses by itself.
    pub until: Option<i64>,
}

impl Warning {
    /// Its kind.
    pub fn kind(&self) -> Kind {
        self.rule.kind
    }

    /// One line, as the log and `huragok check` say it: `Check: No console: … Add password = …`.
    pub fn line(&self) -> String {
        if self.fix.is_empty() { format!("{}: {}", self.kind().word(), self.text) } else { format!("{}: {} {}", self.kind().word(), self.text, self.fix) }
    }
}

/// What changed, for the log, the Discord bot (`warning.raised`, `warning.cleared`) and the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A new warning.
    Raised(Warning),
    /// A warning gone: its problem went, or its time was up.
    Cleared(Warning),
}

/// A warning as it's shown, with whether it's dismissed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The warning.
    pub warning: Warning,
    /// Dismissed, and still about what it was dismissed for.
    pub dismissed: bool,
}

/// Every server's warnings and dismissals.
#[derive(Debug, Default)]
pub struct Book {
    now: BTreeMap<i64, BTreeMap<String, Warning>>,
    /// server -> warning id -> the fingerprint of what it was about when dismissed.
    dismissed: HashMap<i64, HashMap<String, String>>,
    error: Option<String>,
}

impl Book {
    /// The warnings and dismissals kept. A gone server's warnings, and any of a rule this Huragok doesn't have, are
    /// let go of.
    pub fn load(conn: &Connection) -> db::rusqlite::Result<Book> {
        conn.execute("DELETE FROM warnings WHERE server IN (SELECT id FROM servers WHERE gone IS NOT NULL)", [])?;
        let mut book = Book::default();
        let mut unknown = Vec::new();
        {
            let mut rows = conn.prepare("SELECT server, id, rule, source, text, fix, about, since, until FROM warnings")?;
            let kept = rows.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                ))
            })?;
            for kept in kept {
                let (server, id, rule, source, text, fix, about, since, until) = kept?;
                match rule_of(&rule) {
                    Some(rule) => {
                        let warning = Warning { server, id: id.clone(), rule, text, fix, about: About::from_stored(&about), source, since, until };
                        book.now.entry(server).or_default().insert(id, warning);
                    }
                    None => unknown.push((server, id)),
                }
            }
        }
        for (server, id) in unknown {
            conn.execute("DELETE FROM warnings WHERE server = ?1 AND id = ?2", params![server, id])?;
        }
        let mut rows = conn.prepare("SELECT server, rule, fingerprint FROM warnings_dismissed")?;
        let kept = rows.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))?;
        for kept in kept {
            let (server, id, fingerprint) = kept?;
            book.dismissed.entry(server).or_default().insert(id, fingerprint);
        }
        Ok(book)
    }

    /// A database write's outcome: the first failure is kept for whoever says it ([`Book::take_error`]).
    fn wrote(&mut self, result: db::rusqlite::Result<usize>) {
        if let Err(error) = result
            && self.error.is_none()
        {
            self.error = Some(format!("couldn't keep the warnings in the database ({error})"));
        }
    }

    /// The first failure since last asked, to be said once.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    /// A warning, raised (said once) or kept up to date, by `source` at `now`. A rule the catalogue doesn't have is
    /// nothing (and said, through [`Book::take_error`]).
    pub fn set(&mut self, conn: &Connection, server: i64, source: &str, finding: Finding, now: i64) -> Option<Change> {
        let Some(rule) = rule_of(finding.rule) else {
            self.error.get_or_insert_with(|| format!("a warning for a rule the catalogue doesn't have: {}", finding.rule));
            return None;
        };
        let id = finding.id();
        // As they're kept, shown and sent: never naming this computer or its account (decided 24 December 2026)
        let text = process::private::hide(&fill(rule.text, &finding.fields)).into_owned();
        let fix = process::private::hide(&fill(rule.fix, &finding.fields)).into_owned();
        let old = self.now.get(&server).and_then(|mine| mine.get(&id));
        if let Some(old) = old
            && (old.text.as_str(), old.fix.as_str(), &old.about, old.until, old.source.as_str())
                == (text.as_str(), fix.as_str(), &finding.about, finding.until, source)
        {
            return None;
        }
        let raised = old.is_none();
        let since = old.map_or(now, |old| old.since);
        let warning = Warning { server, id: id.clone(), rule, text, fix, about: finding.about, source: source.to_string(), since, until: finding.until };
        let written = conn.execute(
            "INSERT INTO warnings (server, id, rule, source, text, fix, about, since, until)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (server, id) DO UPDATE SET rule = excluded.rule, source = excluded.source, text = excluded.text,
                 fix = excluded.fix, about = excluded.about, since = excluded.since, until = excluded.until",
            params![server, id, rule.id, source, warning.text, warning.fix, warning.about.stored(), since, warning.until],
        );
        self.wrote(written);
        self.now.entry(server).or_default().insert(id, warning.clone());
        raised.then_some(Change::Raised(warning))
    }

    /// A warning gone, and its dismissal with it.
    pub fn clear(&mut self, conn: &Connection, server: i64, id: &str) -> Option<Change> {
        let warning = self.now.get_mut(&server)?.remove(id)?;
        let written = conn.execute("DELETE FROM warnings WHERE server = ?1 AND id = ?2", params![server, id]);
        self.wrote(written);
        if self.dismissed.get_mut(&server).and_then(|mine| mine.remove(id)).is_some() {
            let written = conn.execute("DELETE FROM warnings_dismissed WHERE server = ?1 AND rule = ?2", params![server, id]);
            self.wrote(written);
        }
        Some(Change::Cleared(warning))
    }

    /// The warnings of a server that `which` picks, cleared.
    pub fn clear_where(&mut self, conn: &Connection, server: i64, which: impl Fn(&Warning) -> bool) -> Vec<Change> {
        let ids: Vec<String> = self.now.get(&server).map(|mine| mine.values().filter(|w| which(w)).map(|w| w.id.clone()).collect()).unwrap_or_default();
        ids.iter().filter_map(|id| self.clear(conn, server, id)).collect()
    }

    /// Everything `source` finds on a server now: each set, and what it found before but not now cleared.
    pub fn sync(&mut self, conn: &Connection, server: i64, source: &str, found: Vec<Finding>, now: i64) -> Vec<Change> {
        let keep: Vec<String> = found.iter().map(Finding::id).collect();
        let mut changes: Vec<Change> = found.into_iter().filter_map(|finding| self.set(conn, server, source, finding, now)).collect();
        changes.extend(self.clear_where(conn, server, |w| w.source == source && !keep.contains(&w.id)));
        changes
    }

    /// A server's warnings whose time is up, cleared.
    pub fn lapse(&mut self, conn: &Connection, server: i64, now: i64) -> Vec<Change> {
        self.clear_where(conn, server, |w| w.until.is_some_and(|until| until <= now))
    }

    /// A server no longer looked after (its folder gone): its warnings go, silently; its dismissals stay for when
    /// it's back.
    pub fn forget(&mut self, conn: &Connection, server: i64) {
        if self.now.remove(&server).is_some() {
            let written = conn.execute("DELETE FROM warnings WHERE server = ?1", params![server]);
            self.wrote(written);
        }
    }

    /// Whether a warning is dismissed: it was, and what it's about is the same.
    pub fn is_dismissed(&self, warning: &Warning) -> bool {
        self.dismissed.get(&warning.server).and_then(|mine| mine.get(&warning.id)).is_some_and(|kept| warning.about.holds(kept))
    }

    /// A server's warnings, refused first (then by when they were raised), each with whether it's dismissed.
    pub fn of(&self, server: i64) -> Vec<Shown> {
        let mut shown: Vec<Shown> = self
            .now
            .get(&server)
            .map(|mine| mine.values().map(|warning| Shown { dismissed: self.is_dismissed(warning), warning: warning.clone() }).collect())
            .unwrap_or_default();
        shown.sort_by(|a, b| (a.warning.kind(), a.warning.since, &a.warning.id).cmp(&(b.warning.kind(), b.warning.since, &b.warning.id)));
        shown
    }

    /// One warning of a server.
    pub fn get(&self, server: i64, id: &str) -> Option<&Warning> {
        self.now.get(&server)?.get(id)
    }

    /// How many of each kind a server has, dismissed ones left out: `1 refused · 2 to check` (`""` with none).
    pub fn summary(&self, server: i64) -> String {
        let shown = self.of(server);
        Kind::ALL
            .into_iter()
            .filter_map(|kind| {
                let count = shown.iter().filter(|s| !s.dismissed && s.warning.kind() == kind).count();
                (count > 0).then(|| format!("{count} {}", kind.counted()))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// A warning hidden on its server while what it's about stays the same, and until it clears. False when it isn't
    /// there.
    pub fn dismiss(&mut self, conn: &Connection, server: i64, id: &str, now: i64) -> bool {
        let Some(warning) = self.get(server, id) else { return false };
        let fingerprint = warning.about.fingerprint();
        let written = conn.execute(
            "INSERT INTO warnings_dismissed (server, rule, fingerprint, time) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (server, rule) DO UPDATE SET fingerprint = excluded.fingerprint, time = excluded.time",
            params![server, id, fingerprint, now],
        );
        self.wrote(written);
        self.dismissed.entry(server).or_default().insert(id.to_string(), fingerprint);
        true
    }

    /// Every dismissed warning of a server shown again. How many there were.
    pub fn undismiss(&mut self, conn: &Connection, server: i64) -> usize {
        let gone = self.dismissed.remove(&server).map_or(0, |mine| mine.len());
        if gone > 0 {
            let written = conn.execute("DELETE FROM warnings_dismissed WHERE server = ?1", params![server]);
            self.wrote(written);
        }
        gone
    }
}
