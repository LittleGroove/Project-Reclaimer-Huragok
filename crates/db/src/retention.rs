//! How long each thing is kept (design/02 E5, design/05). One clean-up job applies every rule; a table not listed
//! here is kept for good: the ledger, strikes, notes, bans, appeals, reports, tickets and their lines, players and
//! their names, raw game reports and the stats worked out from them (a game's kill feed is the one part that goes),
//! and a finding posted as a ticket with its evidence (P18).

use rusqlite::{Connection, params};

const DAY: i64 = 24 * 60 * 60;

/// How long the history (`events`) keeps its everyday lines (`debug`, `info`), in seconds: a takeover brings the
/// Python version's activity log within it too.
pub const EVENTS_EVERYDAY: i64 = 30 * DAY;
/// How long it keeps its warnings and errors.
pub const EVENTS_PROBLEMS: i64 = 365 * DAY;

/// (what it is, the statement, how far back from now its cut-off is in seconds). `?1` is the cut-off; `?2` is now.
pub const RULES: &[(&str, &str, i64)] = &[
    ("events: everyday lines after 30 days", "DELETE FROM events WHERE time < ?1 AND level IN ('debug', 'info')", EVENTS_EVERYDAY),
    ("events: warnings and errors after a year", "DELETE FROM events WHERE time < ?1", EVENTS_PROBLEMS),
    ("each server's console after 7 days", "DELETE FROM console WHERE to_time < ?1", 7 * DAY),
    ("chat after 30 days", "DELETE FROM chat WHERE time < ?1", 30 * DAY),
    (
        "a finding never posted after chat's 30 days, its evidence with it (P18: one posted as a ticket is kept for good)",
        "DELETE FROM findings WHERE time < ?1 AND ticket IS NULL",
        30 * DAY,
    ),
    ("what event rules did, after 30 days", "DELETE FROM event_rule_runs WHERE time < ?1", 30 * DAY),
    ("a player's IPs 90 days after they were last seen from them", "DELETE FROM player_ips WHERE last_seen < ?1", 90 * DAY),
    ("ballot picks after 90 days", "DELETE FROM ballots WHERE time < ?1", 90 * DAY),
    ("restart counts after a day", "DELETE FROM restarts WHERE time < ?1", DAY),
    ("notices 30 days after they were given", "DELETE FROM notices WHERE delivered IS NOT NULL AND delivered < ?1", 30 * DAY),
    (
        "a closed ticket's card 90 days after it closed (the ticket and its lines stay)",
        "UPDATE tickets SET card = NULL WHERE card IS NOT NULL AND state IN ('closed', 'filed') AND touched < ?1",
        90 * DAY,
    ),
    ("link codes once they run out", "DELETE FROM link_codes WHERE expires < ?2", 0),
    ("cooldowns once they run out", "DELETE FROM cooldowns WHERE until < ?2", 0),
    ("warnings whose time is up (a game skipped for a while)", "DELETE FROM warnings WHERE until < ?2", 0),
    ("echoes no announcement came for in their window", "DELETE FROM echoes WHERE until < ?2", 0),
    ("timed voice toggles a year past their time (their server long gone)", "DELETE FROM voice_toggles WHERE until < ?1", 365 * DAY),
    ("kill feeds once their 14 days are up", "DELETE FROM game_kills WHERE kept_until < ?2", 0),
    (
        "a kill feed Discord holds the file of, 2 days after its post went up (D22)",
        "DELETE FROM game_kills WHERE posted IS NOT NULL AND posted < ?1",
        KILLS_DISCORD_HOLDS,
    ),
    ("messages to delete that are long gone", "DELETE FROM tidy WHERE due < ?1", 30 * DAY),
];

/// How long a game's kill feed is kept once Discord holds its file (the games feed's post): Discord is the record from
/// then, and the database's copy is only for a post made again in the meantime (D22).
pub const KILLS_DISCORD_HOLDS: i64 = 2 * DAY;

/// How many installs are remembered.
pub const INSTALLS_KEPT: i64 = 10;

pub(crate) fn clean_up(conn: &mut Connection, now: i64) -> Result<Vec<(&'static str, usize)>, crate::Error> {
    let tx = conn.transaction()?;
    let mut done = Vec::with_capacity(RULES.len() + 1);
    for &(what, sql, back) in RULES {
        let uses_now = sql.contains("?2");
        let uses_cutoff = sql.contains("?1");
        let removed = match (uses_cutoff, uses_now) {
            (true, true) => tx.execute(sql, params![now - back, now])?,
            (true, false) => tx.execute(sql, params![now - back])?,
            (false, true) => tx.execute(&sql.replace("?2", "?1"), params![now])?,
            (false, false) => tx.execute(sql, [])?,
        };
        done.push((what, removed));
    }
    let removed = tx.execute(
        "DELETE FROM installs WHERE version NOT IN (SELECT version FROM installs ORDER BY installed DESC LIMIT ?1)",
        params![INSTALLS_KEPT],
    )?;
    done.push(("installs beyond the last 10", removed));
    tx.commit()?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use crate::Db;
    use rusqlite::params;

    const DAY: i64 = super::DAY;
    const NOW: i64 = 1_800_000_000;

    fn count(db: &Db, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn everyday_events_go_after_30_days_and_problems_after_a_year() {
        let mut db = Db::open_in_memory().unwrap();
        let add = |db: &Db, age: i64, level: &str| {
            db.conn()
                .execute(
                    "INSERT INTO events (time, part, level, kind, text) VALUES (?1, 'SUPT', ?2, 'k', 't')",
                    rusqlite::params![NOW - age, level],
                )
                .unwrap();
        };
        add(&db, 31 * DAY, "info"); // goes
        add(&db, 29 * DAY, "info"); // stays
        add(&db, 200 * DAY, "error"); // stays
        add(&db, 400 * DAY, "warning"); // goes
        db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM events"), 2);
        assert_eq!(count(&db, "SELECT count(*) FROM events WHERE level = 'error'"), 1);
    }

    #[test]
    fn a_warning_whose_time_is_up_goes_and_one_with_no_time_stays_until_cleared() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0)", []).unwrap();
        let add = |id: &str, until: Option<i64>| {
            c.execute(
                "INSERT INTO warnings (server, id, rule, source, text, fix, about, since, until) VALUES (1, ?1, 'r', 's', 't', '', '', 0, ?2)",
                rusqlite::params![id, until],
            )
            .unwrap();
        };
        add("skipped:slayer", Some(NOW - 1)); // goes
        add("retried:slayer", Some(NOW + 60)); // stays
        add("no-console", None); // stays
        assert!(
            c.execute("INSERT INTO warnings (server, id, rule, source, text, fix, about, since) VALUES (1, 'no-console', 'r', 's', 't', '', '', 0)", []).is_err(),
            "one warning per server and id"
        );
        db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM warnings"), 2);
        assert_eq!(count(&db, "SELECT count(*) FROM warnings WHERE id = 'skipped:slayer'"), 0);
    }

    #[test]
    fn a_players_ips_go_90_days_after_last_seen_but_the_player_stays() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'p1', 0, 0)", []).unwrap();
        c.execute("INSERT INTO player_ips VALUES (1, '198.51.100.1', 0, ?1)", [NOW - 91 * DAY]).unwrap();
        c.execute("INSERT INTO player_ips VALUES (1, '198.51.100.2', 0, ?1)", [NOW - DAY]).unwrap();
        db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM player_ips"), 1);
        assert_eq!(count(&db, "SELECT count(*) FROM players"), 1);
    }

    /// P18: a finding's evidence is kept with it; one posted as a ticket is kept for good, one never posted goes after
    /// chat's 30 days.
    #[test]
    fn a_finding_never_posted_goes_after_30_days_and_one_posted_as_a_ticket_stays() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO tickets (id, opened, touched, kind, state) VALUES (7, 0, 0, 'findings-call', 'closed')", []).unwrap();
        let add = |age: i64, ticket: Option<i64>| {
            c.execute(
                "INSERT INTO findings (time, kind, review, title, evidence, ticket) VALUES (?1, 'call', 1, 'x', '{}', ?2)",
                params![NOW - age, ticket],
            )
            .unwrap();
        };
        add(31 * DAY, None); // goes
        add(29 * DAY, None); // stays
        add(400 * DAY, Some(7)); // posted: stays
        let done = db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM findings"), 2);
        assert_eq!(count(&db, "SELECT count(*) FROM findings WHERE ticket = 7 AND evidence IS NOT NULL"), 1);
        assert!(done.iter().any(|(what, n)| what.starts_with("a finding never posted") && *n == 1));
    }

    #[test]
    fn a_closed_tickets_card_goes_but_the_ticket_stays() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute(
            "INSERT INTO tickets (opened, touched, kind, state, card) VALUES (0, ?1, 'report', 'closed', '{}')",
            [NOW - 91 * DAY],
        )
        .unwrap();
        c.execute(
            "INSERT INTO tickets (opened, touched, kind, state, card) VALUES (0, ?1, 'report', 'open', '{}')",
            [NOW - 91 * DAY],
        )
        .unwrap();
        db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM tickets"), 2);
        assert_eq!(count(&db, "SELECT count(*) FROM tickets WHERE card IS NULL"), 1);
    }

    #[test]
    fn what_has_run_out_goes_and_the_record_stays() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO players (id, player_id, first_seen, last_seen) VALUES (1, 'p1', 0, 0)", []).unwrap();
        c.execute("INSERT INTO cooldowns VALUES ('alert:crash:1', ?1)", [NOW - 1]).unwrap();
        c.execute("INSERT INTO cooldowns VALUES ('alert:crash:2', ?1)", [NOW + 60]).unwrap();
        c.execute("INSERT INTO link_codes VALUES ('K7P-42Q', 1, ?1)", [NOW - 1]).unwrap();
        c.execute(
            "INSERT INTO actions (time, kind, player, by_name, source) VALUES (?1, 'ban', 1, 'Mod', 'command')",
            [NOW - 3000 * DAY],
        )
        .unwrap();
        let done = db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM cooldowns"), 1);
        assert_eq!(count(&db, "SELECT count(*) FROM link_codes"), 0);
        assert_eq!(count(&db, "SELECT count(*) FROM actions"), 1, "the ledger is kept for good");
        assert!(done.iter().any(|(what, n)| what.starts_with("cooldowns") && *n == 1));
    }

    /// D22: once Discord holds a game's kill feed, the database keeps it 2 days; otherwise its 14 days apply.
    #[test]
    fn a_kill_feed_discord_holds_goes_after_two_days_and_one_it_doesnt_keeps_its_fourteen() {
        let mut db = Db::open_in_memory().unwrap();
        let c = db.conn();
        c.execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'alpha', 'Alpha', 0)", []).unwrap();
        for game in 1..=3 {
            c.execute(
                "INSERT INTO games (id, game_id, server, map, map_title, variant, mode, team_game, ranked, started, ended, winner, players, received)
                 VALUES (?1, 'g-' || ?1, 1, 'guardian', 'Guardian', 'Slayer', 'Slayer', 0, 0, 0, 100, '', 1, 100)",
                [game],
            )
            .unwrap();
        }
        // All three kept 14 days from 3 days ago: the first posted with its file 3 days ago, the second an hour ago
        let until = NOW - 3 * DAY + 14 * DAY;
        c.execute("INSERT INTO game_kills (game, kills, kept_until, posted) VALUES (1, x'00', ?1, ?2)", params![until, NOW - 3 * DAY]).unwrap();
        c.execute("INSERT INTO game_kills (game, kills, kept_until, posted) VALUES (2, x'00', ?1, ?2)", params![until, NOW - 3600]).unwrap();
        c.execute("INSERT INTO game_kills (game, kills, kept_until) VALUES (3, x'00', ?1)", params![until]).unwrap();
        let done = db.clean_up(NOW).unwrap();
        let kept: Vec<i64> = db.conn().prepare("SELECT game FROM game_kills ORDER BY game").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(kept, [2, 3], "Discord has held the first's for 3 days; the second's only an hour; the third's isn't Discord's");
        assert!(done.iter().any(|(what, n)| what.starts_with("a kill feed Discord holds") && *n == 1));
        // The third keeps its 14 days, Discord or not
        db.clean_up(until + 1).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM game_kills WHERE game = 3"), 0);
    }

    #[test]
    fn only_the_last_ten_installs_are_remembered() {
        let mut db = Db::open_in_memory().unwrap();
        for n in 0..12 {
            db.conn()
                .execute("INSERT INTO installs (version, installed) VALUES (?1, ?2)", rusqlite::params![format!("0.8.{n}"), n])
                .unwrap();
        }
        db.clean_up(NOW).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM installs"), 10);
        assert_eq!(count(&db, "SELECT count(*) FROM installs WHERE version = '0.8.0'"), 0);
    }
}
