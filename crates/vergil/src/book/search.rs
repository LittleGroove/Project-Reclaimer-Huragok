//! Who a search could be about, in the database (the ONI RCON package's P11, `crate::search`): one place, so the
//! window's Find a player and Discord's pick lists find the same players (decided 3 December 2026: near names in
//! Discord's pick list, so one search behaves the same everywhere).

use db::rusqlite::params;

use super::{Book, Result};
use crate::search::{Field, Term, allowance, near};
use crate::text::plain;

impl Book<'_> {
    /// The players a search's terms could be about (`players.id`, each once, `most` per way at most): a name they have
    /// or had holding a term as typed, a player ID starting with one (an `id:` term, or a plain one of 5 hexadecimal
    /// characters or more), or a name a typo or two from one ([`near`], never an ID or a tag). Who they are is then
    /// scored by [`crate::search::score`] with what's known of them.
    pub fn search_keys(&self, terms: &[Term], most: usize) -> Result<Vec<i64>> {
        let mut keys: Vec<i64> = Vec::new();
        let add = |key: i64, keys: &mut Vec<i64>| {
            if !keys.contains(&key) {
                keys.push(key);
            }
        };
        for term in terms.iter().filter(|t| !t.text.is_empty()) {
            let like = format!("%{}%", term.text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let mut statement = self.conn.prepare(
                "SELECT p.id FROM players p WHERE lower(p.name) LIKE ?1 ESCAPE '\\'
                    OR EXISTS (SELECT 1 FROM player_names n WHERE n.player = p.id AND lower(n.name) LIKE ?1 ESCAPE '\\')
                    OR (?2 != '' AND lower(p.player_id) LIKE ?2)
                 ORDER BY p.last_seen DESC LIMIT ?3",
            )?;
            let id_start = match term.field {
                Some(Field::Id) => format!("{}%", term.text),
                None if term.text.chars().count() >= 5 && term.text.chars().all(|c| c.is_ascii_hexdigit()) => format!("{}%", term.text),
                _ => String::new(),
            };
            let found: Vec<i64> = statement.query_map(params![like, id_start, most as i64], |r| r.get(0))?.collect::<Result<_>>()?;
            for key in found {
                add(key, &mut keys);
            }
        }
        // Names a typo or two away: every name looked at once (a few thousand at most), never an ID
        let near_terms: Vec<&str> = terms
            .iter()
            .filter(|t| matches!(t.field, None | Some(Field::Name)) && allowance(t.text.chars().count()) > 0)
            .map(|t| t.text.as_str())
            .collect();
        if !near_terms.is_empty() {
            let mut statement = self.conn.prepare("SELECT id, name FROM players UNION ALL SELECT player, name FROM player_names")?;
            let rows = statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (key, name) = row?;
                if keys.len() >= most * 2 {
                    break;
                }
                let folded = plain(&name);
                if near_terms.iter().any(|term| near(term, &folded).is_some()) {
                    add(key, &mut keys);
                }
            }
        }
        Ok(keys)
    }

    /// The names a player went by before (not the one they have now), the latest first, `most` at most.
    pub fn other_names(&self, key: i64, most: usize) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT n.name FROM player_names n JOIN players p ON p.id = n.player WHERE n.player = ?1 AND n.name != p.name
             ORDER BY n.last_seen DESC LIMIT ?2",
        )?;
        statement.query_map(params![key, most as i64], |r| r.get(0))?.collect()
    }
}
