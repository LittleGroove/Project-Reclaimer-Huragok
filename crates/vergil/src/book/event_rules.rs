//! Event rules in the database (`event_rules`, `event_rule_servers`, `event_rule_runs`; schema 10, E9): the rules in
//! their order, each checked as it's read (one refused is left out, the others stay in force), kept only once checked
//! and only naming servers Huragok has; and what each did, which is also what their limits are read from.

use db::rusqlite::{OptionalExtension, params};

use super::{Book, Result};
use crate::event_rules::{self as er, Condition, EventRule, LeftOut, RULES_MOST, Scope, Step, TURNS_MOST, Trigger, Where, words};

/// How a run went out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunHow {
    /// Carried out.
    Ran,
    /// Vergil's dry run on that server: planned, never sent; it counts toward the limits as a firing would.
    Dry,
    /// A dry run asked for by hand: it never counts toward the limits.
    Test,
}

impl RunHow {
    /// As kept.
    pub fn word(self) -> &'static str {
        match self {
            RunHow::Ran => "ran",
            RunHow::Dry => "dry",
            RunHow::Test => "test",
        }
    }

    fn parse(word: &str) -> RunHow {
        match word {
            "dry" => RunHow::Dry,
            "test" => RunHow::Test,
            _ => RunHow::Ran,
        }
    }
}

/// One time a rule fired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    /// When.
    pub time: i64,
    /// The rule's id.
    pub rule: i64,
    /// Its name then.
    pub name: String,
    /// The server (none: one since removed).
    pub server: Option<i64>,
    /// The player it was for ('' for none).
    pub player: String,
    /// How it went out.
    pub how: RunHow,
    /// What each step came to.
    pub result: String,
}

/// The longest a run's result is kept.
pub const RESULT_MOST: usize = 600;

/// The longest an interval message's interval goes: a week (an `every` trigger's most).
pub const MESSAGE_EVERY_MOST: i64 = 10_080 * 60;

/// A rule shaped as the fold makes interval messages (schema 11): every N minutes, someone on this server, one
/// `say_in_turn` here, on every server or one. Its minutes, its server (none: every server) and its messages.
pub fn interval_shape(rule: &EventRule) -> Option<(u32, Option<i64>, &[String])> {
    let Trigger::Every { minutes } = rule.when else { return None };
    if rule.only_if != [Condition::Players { server: None, at_least: 1, at_most: 128 }] {
        return None;
    }
    let [Step::SayInTurn { to: Where::Here, texts }] = rule.then.as_slice() else { return None };
    let server = match &rule.servers {
        Scope::Every => None,
        Scope::Some(list) if list.len() == 1 => Some(list[0]),
        Scope::Some(_) => return None,
    };
    Some((minutes, server, texts))
}

/// The rule `huragok messages add` keeps (decided 4 December 2026: interval messages are only rules
/// now, and this is the one shortcut left): `text` added last to the timer rule of that interval (`every` in seconds,
/// rounded up to whole minutes) and server shaped as the fold makes them, when one has room, else a new one named as
/// the fold names it. What's wrong with the message or its interval, if anything; the rule's own checks come at its
/// save.
pub fn interval_added(rules: &[EventRule], every: i64, server: Option<(i64, String)>, text: &str) -> std::result::Result<EventRule, String> {
    let text = words::message(text)?;
    if !(60..=MESSAGE_EVERY_MOST).contains(&every) {
        return Err("an interval message goes once a minute at most, and once a week at least".to_owned());
    }
    let minutes = u32::try_from((every + 59) / 60).unwrap_or(10_080);
    let id = server.as_ref().map(|(id, _)| *id);
    let room = rules.iter().find(|rule| interval_shape(rule).is_some_and(|(m, s, texts)| m == minutes && s == id && texts.len() < TURNS_MOST));
    Ok(match room {
        Some(rule) => {
            let mut rule = rule.clone();
            if let [Step::SayInTurn { texts, .. }] = rule.then.as_mut_slice() {
                texts.push(text);
            }
            rule
        }
        None => interval_rule(minutes, server, vec![text]),
    })
}

/// A rule for interval messages, as the fold names and makes it.
fn interval_rule(minutes: u32, server: Option<(i64, String)>, texts: Vec<String>) -> EventRule {
    let every = if minutes == 1 { "minute".to_owned() } else { format!("{minutes} minutes") };
    let on = server.as_ref().map(|(_, name)| format!(", on {name}")).unwrap_or_default();
    let name: String = format!("Interval messages, every {every}{on}").chars().take(words::NAME_MOST).collect();
    let mut rule = EventRule::new(&name, Trigger::Every { minutes }, vec![Step::SayInTurn { to: Where::Here, texts }]);
    rule.only_if.push(Condition::Players { server: None, at_least: 1, at_most: 128 });
    rule.servers = match server {
        Some((id, _)) => Scope::Some(vec![id]),
        None => Scope::Every,
    };
    rule
}

impl Book<'_> {
    /// The event rules in their order: those in force, and each one left out with why.
    pub fn event_rules(&self) -> Result<(Vec<EventRule>, Vec<LeftOut>)> {
        let mut servers: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
        {
            let mut statement = self.conn.prepare("SELECT rule, server FROM event_rule_servers ORDER BY rule, server")?;
            for row in statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
                let (rule, server) = row?;
                servers.entry(rule).or_default().push(server);
            }
        }
        let mut statement = self.conn.prepare(
            "SELECT id, name, enabled, every_server, trigger, conditions, steps, cooldown, per_hour, zone, otherwise, reset_at_restart
             FROM event_rules ORDER BY position, id",
        )?;
        type Raw = (i64, String, bool, bool, String, String, String, i64, i64, Option<String>, String, bool);
        let rows: Vec<Raw> = statement
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?))
            })?
            .collect::<Result<_>>()?;
        let (mut kept, mut left) = (Vec::new(), Vec::new());
        for (id, name, on, every, trigger, conditions, steps, cooldown, per_hour, zone, otherwise, reset_at_restart) in rows {
            let read = || -> std::result::Result<EventRule, String> {
                let rule = EventRule {
                    id,
                    name: name.clone(),
                    on,
                    servers: if every { Scope::Every } else { Scope::Some(servers.get(&id).cloned().unwrap_or_default()) },
                    when: serde_json::from_str(&trigger).map_err(|e| format!("its trigger can't be read ({e})"))?,
                    only_if: serde_json::from_str(&conditions).map_err(|e| format!("its conditions can't be read ({e})"))?,
                    then: serde_json::from_str(&steps).map_err(|e| format!("its steps can't be read ({e})"))?,
                    otherwise: serde_json::from_str(&otherwise).map_err(|e| format!("its OTHERWISE steps can't be read ({e})"))?,
                    cooldown: u32::try_from(cooldown).unwrap_or(u32::MAX),
                    per_hour: u32::try_from(per_hour).unwrap_or(0),
                    zone,
                    reset_at_restart,
                };
                rule.checked()
            };
            match read() {
                Ok(rule) => kept.push(rule),
                Err(why) => left.push(LeftOut { id, name, why }),
            }
        }
        Ok((kept, left))
    }

    /// A rule kept: a new one (`id` 0) last in the order, or one changed in place keeping its id, place, limits'
    /// history and on or off. A new one that reads the teams' sizes, kicks or mutes is kept off whatever it says
    /// ([`EventRule::starts_off`]: tried, then turned on by the host). Its id, or why it wasn't kept: what's wrong with
    /// it, what a rule kept from now on is refused for ([`EventRule::refused_as_kept`]), a counter it names that
    /// another rule counts another way, a server it names that Huragok doesn't have, [`RULES_MOST`] rules already, or
    /// no rule of that id.
    pub fn save_event_rule(&self, rule: &EventRule, by: &str, now: i64) -> Result<std::result::Result<i64, String>> {
        let rule = match rule.clone().checked() {
            Ok(rule) => rule,
            Err(why) => return Ok(Err(why)),
        };
        if let Some(why) = rule.refused_as_kept() {
            return Ok(Err(why));
        }
        let (others, _) = self.event_rules()?;
        let others: Vec<EventRule> = others.into_iter().filter(|other| other.id != rule.id).collect();
        if let Some(why) = er::counters_disagree(&rule, &others) {
            return Ok(Err(why));
        }
        for server in rule.servers_named() {
            let known: bool = self.conn.query_row("SELECT count(*) > 0 FROM servers WHERE id = ?1", [server], |r| r.get(0))?;
            if !known {
                return Ok(Err(format!("there's no server {server}")));
            }
        }
        let json = |value: serde_json::Result<String>| value.unwrap_or_else(|_| "null".to_owned());
        let (trigger, conditions, steps) = (json(serde_json::to_string(&rule.when)), json(serde_json::to_string(&rule.only_if)), json(serde_json::to_string(&rule.then)));
        let otherwise = json(serde_json::to_string(&rule.otherwise));
        let every = rule.servers == Scope::Every;
        let tx = self.conn.unchecked_transaction()?;
        let id = if rule.id == 0 {
            let count: i64 = tx.query_row("SELECT count(*) FROM event_rules", [], |r| r.get(0))?;
            if count >= RULES_MOST as i64 {
                return Ok(Err(format!("there are {RULES_MOST} rules already, the most there can be: remove one first")));
            }
            // A number no rule has had while its runs are kept: SQLite would give a removed last rule's number again,
            // and with it that rule's runs, its cooldowns and its last runs
            tx.execute(
                "INSERT INTO event_rules (id, name, enabled, every_server, trigger, conditions, steps, cooldown, per_hour, zone, position, made, made_by, otherwise,
                                          reset_at_restart)
                 VALUES (max(coalesce((SELECT max(id) FROM event_rules), 0), coalesce((SELECT max(rule) FROM event_rule_runs), 0)) + 1,
                         ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, (SELECT coalesce(max(position), 0) + 1 FROM event_rules), ?10, ?11, ?12, ?13)",
                params![rule.name, rule.on && !rule.starts_off(), every, trigger, conditions, steps, rule.cooldown, rule.per_hour, rule.zone, now, by, otherwise, rule.reset_at_restart],
            )?;
            tx.last_insert_rowid()
        } else {
            let changed = tx.execute(
                "UPDATE event_rules SET name = ?2, every_server = ?3, trigger = ?4, conditions = ?5, steps = ?6, cooldown = ?7,
                 per_hour = ?8, zone = ?9, changed = ?10, changed_by = ?11, otherwise = ?12, reset_at_restart = ?13 WHERE id = ?1",
                params![rule.id, rule.name, every, trigger, conditions, steps, rule.cooldown, rule.per_hour, rule.zone, now, by, otherwise, rule.reset_at_restart],
            )?;
            if changed == 0 {
                return Ok(Err(format!("there's no rule {}: it may have been removed", rule.id)));
            }
            tx.execute("DELETE FROM event_rule_servers WHERE rule = ?1", [rule.id])?;
            rule.id
        };
        if let Scope::Some(list) = &rule.servers {
            for server in list {
                tx.execute("INSERT INTO event_rule_servers (rule, server) VALUES (?1, ?2)", params![id, server])?;
            }
        }
        tx.commit()?;
        Ok(Ok(id))
    }

    /// A rule turned on or off: whether there was one with that id.
    pub fn set_event_rule_on(&self, id: i64, on: bool, by: &str, now: i64) -> Result<bool> {
        Ok(self.conn.execute("UPDATE event_rules SET enabled = ?2, changed = ?3, changed_by = ?4 WHERE id = ?1", params![id, on, now, by])? > 0)
    }

    /// A rule moved one place up (or down): whether it moved.
    pub fn move_event_rule(&self, id: i64, up: bool) -> Result<bool> {
        let Some(position) = self.conn.query_row("SELECT position FROM event_rules WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).optional()? else {
            return Ok(false);
        };
        let neighbour = if up {
            "SELECT id, position FROM event_rules WHERE position < ?1 OR (position = ?1 AND id < ?2) ORDER BY position DESC, id DESC LIMIT 1"
        } else {
            "SELECT id, position FROM event_rules WHERE position > ?1 OR (position = ?1 AND id > ?2) ORDER BY position, id LIMIT 1"
        };
        let Some((other, other_position)) = self.conn.query_row(neighbour, params![position, id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional()? else {
            return Ok(false);
        };
        let tx = self.conn.unchecked_transaction()?;
        // Equal places (never made here, but possible by hand) are told apart by moving past the other
        let (mine, theirs) = if other_position == position { if up { (position - 1, position) } else { (position + 1, position) } } else { (other_position, position) };
        tx.execute("UPDATE event_rules SET position = ?2 WHERE id = ?1", params![id, mine])?;
        tx.execute("UPDATE event_rules SET position = ?2 WHERE id = ?1", params![other, theirs])?;
        tx.commit()?;
        Ok(true)
    }

    /// A rule removed (its servers with it; what it did stays): whether there was one with that id.
    pub fn remove_event_rule(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM event_rules WHERE id = ?1", [id])? > 0)
    }

    // ---- interval messages: timer rules (schema 11), made by `huragok messages add` ------------------------------

    /// An interval message added (`every` in seconds, rounded up to whole minutes) as [`interval_added`] makes it:
    /// last among its server's and interval's, a rule of its own when there's none with room. Its rule's id, or why
    /// not.
    pub fn add_message(&self, server: Option<i64>, every: i64, text: &str, by: &str, now: i64) -> Result<std::result::Result<i64, String>> {
        let named = match server {
            Some(id) => match self.server_name(id) {
                Some(name) => Some((id, name)),
                None => return Ok(Err(format!("there's no server {id}"))),
            },
            None => None,
        };
        let (rules, _) = self.event_rules()?;
        match interval_added(&rules, every, named, text) {
            Ok(rule) => self.save_event_rule(&rule, by, now),
            Err(why) => Ok(Err(why)),
        }
    }

    /// A rule's firing kept (its result cut to [`RESULT_MOST`] characters): its row's id, for what its steps come to.
    pub fn add_event_rule_run(&self, run: &RunRow) -> Result<i64> {
        let result: String = run.result.chars().take(RESULT_MOST).collect();
        self.conn.execute(
            "INSERT INTO event_rule_runs (time, rule, name, server, player, how, result) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![run.time, run.rule, run.name, run.server, run.player, run.how.word(), result],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// What a firing's steps came to, as they come (cut to [`RESULT_MOST`] characters).
    pub fn set_event_rule_run_result(&self, row: i64, result: &str) -> Result<()> {
        let result: String = result.chars().take(RESULT_MOST).collect();
        self.conn.execute("UPDATE event_rule_runs SET result = ?2 WHERE id = ?1", params![row, result])?;
        Ok(())
    }

    /// The last runs, newest first (`rule`: that rule's alone).
    pub fn event_rule_runs(&self, rule: Option<i64>, most: i64) -> Result<Vec<RunRow>> {
        let mut statement = self.conn.prepare(
            "SELECT time, rule, name, server, player, how, result FROM event_rule_runs WHERE ?1 IS NULL OR rule = ?1 ORDER BY time DESC, id DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![rule, most], |r| {
            Ok(RunRow {
                time: r.get(0)?,
                rule: r.get(1)?,
                name: r.get(2)?,
                server: r.get(3)?,
                player: r.get(4)?,
                how: RunHow::parse(&r.get::<_, String>(5)?),
                result: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    /// When a rule last fired on a server for a player ('' for none) up to `now`, a dry run of Vergil's counting: the
    /// cooldown. A run stamped later than now (written while the clock ran fast, before it was put right) is no
    /// cooldown: it would hold the rule back until the clock caught up.
    pub fn event_rule_last_fired(&self, rule: i64, server: i64, player: &str, now: i64) -> Result<Option<i64>> {
        self.conn.query_row(
            "SELECT max(time) FROM event_rule_runs WHERE rule = ?1 AND server = ?2 AND player = ?3 AND time <= ?4 AND how != 'test'",
            params![rule, server, player, now],
            |r| r.get(0),
        )
    }

    /// Where each `say_in_turn` step is in its messages, as kept: (rule, step, server, the next message's place).
    pub fn event_rule_turns(&self) -> Result<Vec<(i64, usize, i64, usize)>> {
        let mut statement = self.conn.prepare("SELECT rule, step, server, next FROM event_rule_turns")?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as usize, r.get(2)?, r.get::<_, i64>(3)?.max(0) as usize)))?;
        rows.collect()
    }

    /// A `say_in_turn` step's next message on a server kept, so its turns carry on across restarts (decided
    /// 22 December 2026). Nothing for a rule or a server that's gone meanwhile.
    pub fn set_event_rule_turn(&self, rule: i64, step: usize, server: i64, next: usize) -> Result<()> {
        self.conn.execute(
            "INSERT INTO event_rule_turns (rule, step, server, next)
             SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM event_rules WHERE id = ?1) AND EXISTS (SELECT 1 FROM servers WHERE id = ?3)
             ON CONFLICT (rule, step, server) DO UPDATE SET next = excluded.next",
            params![rule, step as i64, server, next as i64],
        )?;
        Ok(())
    }

    /// When a rule last fired on any server up to `now` (a test run never counts): where an `at` rule's clock picks up
    /// from as Huragok starts.
    pub fn event_rule_last_run(&self, rule: i64, now: i64) -> Result<Option<i64>> {
        self.conn.query_row("SELECT max(time) FROM event_rule_runs WHERE rule = ?1 AND time <= ?2 AND how != 'test'", params![rule, now], |r| r.get(0))
    }

    /// How often a rule fired on a server after `since` and up to `now` (any player): the most an hour. A run stamped
    /// later than now isn't counted, as for the cooldown.
    pub fn event_rule_fired_since(&self, rule: i64, server: i64, since: i64, now: i64) -> Result<u32> {
        self.conn.query_row(
            "SELECT count(*) FROM event_rule_runs WHERE rule = ?1 AND server = ?2 AND time > ?3 AND time <= ?4 AND how != 'test'",
            params![rule, server, since, now],
            |r| r.get(0),
        )
    }
}
