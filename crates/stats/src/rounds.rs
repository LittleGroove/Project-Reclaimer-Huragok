//! The rounds record (P26, built after all as decided 4 December 2026): what each server played, round by
//! round, with how many were on, kept in the database (`rounds`, schema 9) rather than ONI RCON's `rounds.jsonl`.
//! Behaviour from ONI RCON's spec, `design/oni-rcon/03` ("Rounds played") and `09` ("Rounds played record"), as P26
//! narrows it:
//!
//! - **Only rounds seen from their start count.** A round opens when the server is seen to go into a game from
//!   something else (the lobby, another map or mode) on this connection; the first look after signing in, already
//!   mid-game, opens nothing worth keeping (ONI RCON wrote it marked "not seen whole"; P26 keeps none of them).
//! - **A dropped link drops the round** ([`Rounds::lost`]): its end wasn't seen. So does Huragok closing.
//! - It closes when the server is seen out of the game, or on another map or mode (which opens the next at once).
//! - **No player names, IDs or addresses**: only counts (the most on during it, and how many at its end). The server is
//!   its row in Huragok's own `servers`, never its address. The ReclaimerForge listing field is left out (D28).
//!
//! Fed by the console's `phase` events (as they happen) and its `status` replies (every 30 s): "in game" is the
//! console's `playing` (0.10.12's phase words are `no_game`, `playing`, `finished`; `round_over` and `between_rounds`
//! weren't seen, and are not in a game here, so each round of a game of several is its own).
//!
//! **Shown** (decided 4 December 2026: shown now, to test it): each server's
//! last [`SHOWN_DAYS`] days on its row in the window, opened ([`played`], [`line`]): its rounds by map and mode, most
//! played first, with how many were on at most and how long each ran, on average.

use db::rusqlite::{Connection, Result, params};

/// The console's phase words that are a game being played.
pub const IN_GAME: [&str; 1] = ["playing"];

/// A round played, seen whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Round {
    /// The map, as the server named it.
    pub map: String,
    /// The mode.
    pub mode: String,
    /// When it began, seconds since 1970.
    pub started: i64,
    /// When it ended.
    pub ended: i64,
    /// How long it ran, whole seconds (the monotonic clock: a clock set while it ran changes nothing).
    pub seconds: i64,
    /// The most players on during it.
    pub players_peak: u32,
    /// Players on as it ended, when known.
    pub players_end: Option<u32>,
}

#[derive(Clone, Debug)]
struct Open {
    map: String,
    mode: String,
    started: i64,
    began: f64,
    peak: u32,
    whole: bool,
}

/// One server's rounds, as seen on its console's connection.
#[derive(Clone, Debug, Default)]
pub struct Rounds {
    open: Option<Open>,
    /// What the last look said: in a game, and on what.
    last: Option<(bool, String, String)>,
}

impl Rounds {
    /// None open, nothing seen.
    pub fn new() -> Rounds {
        Rounds::default()
    }

    /// The console's link went (or Huragok is closing): the open round's end can't be seen, so it's never kept, and
    /// what was seen last says nothing of the next connection.
    pub fn lost(&mut self) {
        self.open = None;
        self.last = None;
    }

    /// A look at the server (a `phase` event, or a `status` reply): its phase word, map and mode, players on when
    /// known; `wall` the time (seconds since 1970), `mono` the monotonic clock (seconds). The round it closes, when
    /// it closes one seen whole.
    pub fn look(&mut self, phase: &str, map: &str, mode: &str, players: Option<u32>, wall: i64, mono: f64) -> Option<Round> {
        let in_game = IN_GAME.contains(&phase);
        let mut closed = None;
        if let Some(open) = &self.open
            && (!in_game || open.map != map || open.mode != mode)
        {
            let open = self.open.take().expect("open");
            if open.whole {
                closed = Some(Round {
                    map: open.map,
                    mode: open.mode,
                    started: open.started,
                    ended: wall,
                    seconds: (mono - open.began).max(0.0) as i64,
                    players_peak: open.peak.max(players.unwrap_or(0)),
                    players_end: players,
                });
            }
        }
        if in_game {
            match &mut self.open {
                Some(open) => open.peak = open.peak.max(players.unwrap_or(0)),
                None => {
                    // Seen from its start only when the look before it, on this connection, wasn't this game
                    let whole = self.last.as_ref().is_some_and(|(was_in, was_map, was_mode)| {
                        !was_in || was_map != map || was_mode != mode
                    });
                    self.open = Some(Open {
                        map: map.to_string(),
                        mode: mode.to_string(),
                        started: wall,
                        began: mono,
                        peak: players.unwrap_or(0),
                        whole,
                    });
                }
            }
        }
        self.last = Some((in_game, map.to_string(), mode.to_string()));
        closed
    }

    /// Players on now, while a round is open: its peak follows.
    pub fn players(&mut self, players: u32) {
        if let Some(open) = &mut self.open {
            open.peak = open.peak.max(players);
        }
    }
}

/// A round kept for a server (`servers.id`).
pub fn keep(conn: &Connection, server: i64, round: &Round) -> Result<i64> {
    conn.execute(
        "INSERT INTO rounds (server, map, mode, started, ended, seconds, players_peak, players_end) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![server, round.map, round.mode, round.started, round.ended, round.seconds, round.players_peak, round.players_end],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The days a server's row shows of its rounds.
pub const SHOWN_DAYS: i64 = 7;
/// The maps and modes a row names; the rest are counted.
pub const SHOWN_GAMES: usize = 5;

/// One map and mode's rounds, as the record sums them up.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// The map.
    pub map: String,
    /// The mode.
    pub mode: String,
    /// Rounds of it.
    pub rounds: i64,
    /// The most players on during a round, on average.
    pub peak: f64,
    /// How long a round ran, on average, seconds.
    pub seconds: f64,
}

/// Each map and mode's rounds, most first (one server's, or every server's; `since` seconds since 1970, or all): what
/// the record is for.
pub fn played(conn: &Connection, server: Option<i64>, since: Option<i64>) -> Result<Vec<Played>> {
    let mut statement = conn.prepare(
        "SELECT map, mode, count(*), avg(players_peak), avg(seconds) FROM rounds WHERE ended >= ?1 AND (?2 IS NULL OR server = ?2) \
         GROUP BY map, mode ORDER BY count(*) DESC, map, mode",
    )?;
    statement
        .query_map(params![since.unwrap_or(0), server], |row| {
            Ok(Played { map: row.get(0)?, mode: row.get(1)?, rounds: row.get(2)?, peak: row.get(3)?, seconds: row.get(4)? })
        })?
        .collect()
}

/// A server's rounds of the last [`SHOWN_DAYS`] days in a line, as its row shows them: `Rounds, last 7 days: 12 ·
/// Slayer on Guardian 5 (8 on at most, 10 min) · Team Slayer on The Pit 4 (…) · 1 more`. Empty when there are none.
pub fn line(played: &[Played]) -> String {
    let total: i64 = played.iter().map(|p| p.rounds).sum();
    if total == 0 {
        return String::new();
    }
    let mut parts = vec![format!("Rounds, last {SHOWN_DAYS} days: {total}")];
    for game in played.iter().take(SHOWN_GAMES) {
        let what = [game.mode.trim(), game.map.trim()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" on ");
        let minutes = (game.seconds / 60.0).round().max(1.0);
        parts.push(format!("{what} {} ({:.0} on at most, {minutes:.0} min)", game.rounds, game.peak));
    }
    if played.len() > SHOWN_GAMES {
        parts.push(format!("{} more", played.len() - SHOWN_GAMES));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_seen_from_its_start_to_its_end_is_kept_with_its_crowd() {
        let mut rounds = Rounds::new();
        assert_eq!(rounds.look("no_game", "Guardian", "Slayer", Some(2), 1000, 10.0), None);
        assert_eq!(rounds.look("playing", "Guardian", "Slayer", Some(4), 1010, 20.0), None);
        rounds.players(9);
        assert_eq!(rounds.look("playing", "Guardian", "Slayer", Some(6), 1040, 50.0), None);
        let round = rounds.look("finished", "Guardian", "Slayer", Some(5), 1610, 620.4).expect("kept");
        assert_eq!(
            round,
            Round {
                map: "Guardian".into(),
                mode: "Slayer".into(),
                started: 1010,
                ended: 1610,
                seconds: 600,
                players_peak: 9,
                players_end: Some(5)
            }
        );
    }

    #[test]
    fn a_round_already_on_when_first_seen_or_cut_by_a_lost_link_is_never_kept() {
        let mut rounds = Rounds::new();
        assert_eq!(rounds.look("playing", "Guardian", "Slayer", Some(4), 1000, 0.0), None, "signed in mid-game");
        assert_eq!(rounds.look("finished", "Guardian", "Slayer", Some(4), 1300, 300.0), None, "its start wasn't seen");
        rounds.look("playing", "Valhalla", "CTF", Some(4), 1400, 400.0);
        rounds.lost();
        assert_eq!(rounds.look("finished", "Valhalla", "CTF", Some(4), 1500, 500.0), None, "its end is another link's");
    }

    #[test]
    fn another_map_or_mode_ends_the_round_and_opens_the_next() {
        let mut rounds = Rounds::new();
        rounds.look("no_game", "Guardian", "Slayer", None, 0, 0.0);
        rounds.look("playing", "Guardian", "Slayer", None, 10, 10.0);
        let first = rounds.look("playing", "The Pit", "Team Slayer", Some(3), 400, 400.0).expect("the first ended");
        assert_eq!((first.map.as_str(), first.players_end), ("Guardian", Some(3)));
        let second = rounds.look("finished", "The Pit", "Team Slayer", None, 700, 700.0).expect("the next was seen whole");
        assert_eq!((second.map.as_str(), second.seconds, second.players_end), ("The Pit", 300, None));
    }

    #[test]
    fn rounds_are_kept_and_counted_by_map_and_mode() {
        let db = db::Db::open_in_memory().unwrap();
        db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'a', 'A', 'A', 0)", []).unwrap();
        let round = |map: &str, ended: i64| Round {
            map: map.into(),
            mode: "Slayer".into(),
            started: ended - 60,
            ended,
            seconds: 60,
            players_peak: 4,
            players_end: None,
        };
        for (map, ended) in [("Guardian", 100), ("Guardian", 200), ("Valhalla", 300)] {
            keep(db.conn(), 1, &round(map, ended)).unwrap();
        }
        let counted: Vec<(String, i64)> = played(db.conn(), None, None).unwrap().into_iter().map(|p| (p.map, p.rounds)).collect();
        assert_eq!(counted, [("Guardian".to_string(), 2), ("Valhalla".to_string(), 1)]);
        assert_eq!(played(db.conn(), None, Some(250)).unwrap().len(), 1);
    }

    #[test]
    fn a_servers_row_shows_its_rounds_by_map_and_mode_most_played_first() {
        // Decided 4 December 2026: the record shown, to test it now
        let db = db::Db::open_in_memory().unwrap();
        for (id, name) in [(1, "a"), (2, "b")] {
            db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (?1, ?2, ?2, ?2, 0)", params![id, name]).unwrap();
        }
        let round = |map: &str, mode: &str, ended: i64, seconds: i64, peak: u32| Round {
            map: map.into(),
            mode: mode.into(),
            started: ended - seconds,
            ended,
            seconds,
            players_peak: peak,
            players_end: Some(peak),
        };
        for kept in [
            round("Guardian", "Slayer", 1000, 600, 8),
            round("Guardian", "Slayer", 2000, 540, 10),
            round("The Pit", "Team Slayer", 3000, 900, 12),
            round("Narrows", "Flood Infection", 3500, 30, 0),
        ] {
            keep(db.conn(), 1, &kept).unwrap();
        }
        keep(db.conn(), 2, &round("Valhalla", "CTF", 4000, 1200, 16)).unwrap();
        let alpha = played(db.conn(), Some(1), Some(500)).unwrap();
        assert_eq!(alpha.len(), 3, "its own rounds, never another server's");
        assert_eq!((alpha[0].rounds, alpha[0].peak, alpha[0].seconds), (2, 9.0, 570.0));
        assert_eq!(
            line(&alpha),
            "Rounds, last 7 days: 4 · Slayer on Guardian 2 (9 on at most, 10 min) · Flood Infection on Narrows 1 (0 on at \
             most, 1 min) · Team Slayer on The Pit 1 (12 on at most, 15 min)"
        );
        assert_eq!(line(&[]), "", "none: nothing to say");
        let many: Vec<Played> = (0..7).map(|n| Played { map: format!("Map {n}"), mode: "Slayer".into(), rounds: 1, peak: 2.0, seconds: 60.0 }).collect();
        assert!(line(&many).ends_with("Slayer on Map 4 1 (2 on at most, 1 min) · 2 more"), "{}", line(&many));
        assert_eq!(played(db.conn(), None, None).unwrap().len(), 4, "every server's, for the whole record");
    }
}
