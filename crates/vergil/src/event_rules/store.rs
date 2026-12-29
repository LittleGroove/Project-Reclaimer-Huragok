//! The rules' marks and counters as Vergil holds them (`design/event-rules-next.md`, "Counters and marks"): read by
//! the conditions, changed by the steps, kept in the database too (`rule_marks`, `rule_counters`, schema 14). Pure: the
//! clocks are passed in. Both are kept by players' IDs (64 hex, lower case), never by the database's own numbers.

use std::collections::HashMap;

/// One mark: its name, who it's on, whom it's about ('' for one player), and the server it was made for (0: every
/// server).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MarkKey {
    /// The mark's name.
    pub name: String,
    /// Who it's on (their player ID).
    pub player: String,
    /// Whom it's about (their player ID), '' for none.
    pub about: String,
    /// The server it was made for, 0 for every server.
    pub server: i64,
}

/// A mark that holds: until when (none: for good).
pub type Until = Option<i64>;

/// The marks, each with when it runs out.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    map: HashMap<MarkKey, Until>,
}

impl Marks {
    /// None yet.
    pub fn new() -> Marks {
        Marks::default()
    }

    /// The marks as kept.
    pub fn load(&mut self, kept: impl IntoIterator<Item = (MarkKey, Until)>) {
        self.map = kept.into_iter().collect();
    }

    /// A mark put on (or made again, from now: its time is the new one's).
    pub fn put(&mut self, key: MarkKey, until: Until) {
        self.map.insert(key, until);
    }

    /// A mark taken off: whether there was one.
    pub fn take(&mut self, key: &MarkKey) -> bool {
        self.map.remove(key).is_some()
    }

    /// The mark of that name on `player` (about `about`, '' for one player) that holds on `server` now: one made for
    /// that server or for every server (with `here`, only one made for that server). When several hold, the one that
    /// lasts longest. Its end, if one holds.
    pub fn holding(&self, name: &str, player: &str, about: &str, server: i64, here: bool, now: i64) -> Option<Until> {
        if player.is_empty() {
            return None;
        }
        let places: &[i64] = if here { &[server] } else { &[server, 0] };
        places
            .iter()
            .filter_map(|place| {
                let key = MarkKey { name: name.to_owned(), player: player.to_owned(), about: about.to_owned(), server: *place };
                self.map.get(&key).copied()
            })
            .filter(|until| until.is_none_or(|t| t > now))
            .max_by_key(|until| until.unwrap_or(i64::MAX))
    }

    /// The marks past their time, taken out: their keys, to take out of the database too.
    pub fn tidy(&mut self, now: i64) -> Vec<MarkKey> {
        let gone: Vec<MarkKey> = self.map.iter().filter(|(_, until)| until.is_some_and(|t| t <= now)).map(|(k, _)| k.clone()).collect();
        for key in &gone {
            self.map.remove(key);
        }
        gone
    }

    /// Every mark that holds now on a player (on them, or about them), for the editors: sorted by name.
    pub fn of_player(&self, player: &str, now: i64) -> Vec<(MarkKey, Until)> {
        let mut found: Vec<(MarkKey, Until)> = self
            .map
            .iter()
            .filter(|(k, until)| (k.player == player || k.about == player) && until.is_none_or(|t| t > now))
            .map(|(k, u)| (k.clone(), *u))
            .collect();
        found.sort();
        found
    }

    /// Every mark that holds now, sorted (the editors' list).
    pub fn all(&self, now: i64) -> Vec<(MarkKey, Until)> {
        let mut found: Vec<(MarkKey, Until)> = self.map.iter().filter(|(_, until)| until.is_none_or(|t| t > now)).map(|(k, u)| (k.clone(), *u)).collect();
        found.sort();
        found
    }

    /// How many are kept.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether none are.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// One counter's value: its name, a player's (their ID, '' for none) or a server's (its id, 0 for none). Neither: the
/// one for everything.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CounterKey {
    /// The counter's name.
    pub name: String,
    /// The player's ID, '' for none.
    pub player: String,
    /// The server's id, 0 for none.
    pub server: i64,
}

/// The counters' values, each with the period it was counted in.
#[derive(Clone, Debug, Default)]
pub struct Counters {
    map: HashMap<CounterKey, (i64, String)>,
}

impl Counters {
    /// None yet.
    pub fn new() -> Counters {
        Counters::default()
    }

    /// The values as kept: (key, value, period).
    pub fn load(&mut self, kept: impl IntoIterator<Item = (CounterKey, i64, String)>) {
        self.map = kept.into_iter().map(|(k, v, p)| (k, (v, p))).collect();
    }

    /// Its value in this period: 0 if it was last counted in another (it went back to 0), or never.
    pub fn value(&self, key: &CounterKey, period: &str) -> i64 {
        self.map.get(key).filter(|(_, p)| p == period).map_or(0, |(v, _)| *v)
    }

    /// Its value set, in this period.
    pub fn set(&mut self, key: CounterKey, period: &str, value: i64) {
        self.map.insert(key, (value, period.to_owned()));
    }

    /// Every value kept, sorted (the editors' list): (key, value, period).
    pub fn all(&self) -> Vec<(CounterKey, i64, String)> {
        let mut found: Vec<(CounterKey, i64, String)> = self.map.iter().map(|(k, (v, p))| (k.clone(), *v, p.clone())).collect();
        found.sort();
        found
    }

    /// A player's values forgotten (they were last seen long ago).
    pub fn forget_player(&mut self, player: &str) {
        self.map.retain(|k, _| k.player != player);
    }

    /// How many are kept.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether none are.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, player: &str, about: &str, server: i64) -> MarkKey {
        MarkKey { name: name.into(), player: player.into(), about: about.into(), server }
    }

    #[test]
    fn a_mark_holds_until_its_time_on_its_server_or_every_server() {
        let mut marks = Marks::new();
        marks.put(key("kick_voted", "a", "b", 0), Some(1000));
        marks.put(key("regular", "a", "", 2), None);
        assert_eq!(marks.holding("kick_voted", "a", "b", 7, false, 999), Some(Some(1000)), "made for every server");
        assert_eq!(marks.holding("kick_voted", "a", "b", 7, false, 1000), None, "run out at its time");
        assert_eq!(marks.holding("kick_voted", "b", "a", 7, false, 0), None, "a pair is one way round");
        assert_eq!(marks.holding("kick_voted", "a", "b", 7, true, 0), None, "here: only one made for this server");
        assert_eq!(marks.holding("regular", "a", "", 2, true, 5), Some(None), "for good");
        assert_eq!(marks.holding("regular", "a", "", 3, false, 5), None, "another server's");
        assert_eq!(marks.holding("regular", "", "", 2, false, 5), None, "nobody");
        marks.put(key("regular", "a", "", 0), Some(50));
        assert_eq!(marks.holding("regular", "a", "", 2, false, 5), Some(None), "the longest of those that hold");
        assert_eq!(marks.of_player("b", 0).len(), 1, "about them counts");
        let mut gone = marks.tidy(1000);
        gone.sort();
        assert_eq!(gone, [key("kick_voted", "a", "b", 0), key("regular", "a", "", 0)], "each past its time");
        assert_eq!(marks.len(), 1, "the one for good stays");
        assert!(marks.take(&key("regular", "a", "", 2)) && !marks.take(&key("regular", "a", "", 2)));
    }

    #[test]
    fn a_counter_counted_in_another_period_reads_0() {
        let mut counters = Counters::new();
        let k = CounterKey { name: "kills_today".into(), player: "a".into(), server: 0 };
        assert_eq!(counters.value(&k, "day:2026-12-29"), 0);
        counters.set(k.clone(), "day:2026-12-29", 7);
        assert_eq!(counters.value(&k, "day:2026-12-29"), 7);
        assert_eq!(counters.value(&k, "day:2026-12-30"), 0, "a new day");
        counters.forget_player("a");
        assert!(counters.is_empty());
    }
}
