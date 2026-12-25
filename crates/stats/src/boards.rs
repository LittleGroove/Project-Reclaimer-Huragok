//! Every board and every player's card, as queries over the worked-out tables (the Python version's
//! `servers/leaderboards.py`): what the Discord bot's boards, `/stats`, `/leaderboard`, Carnage Reports and the in-game
//! `!stats` read. The posts are the bot's; these are the numbers.
//!
//! Every leaderboard is a query (decided 29 October 2026): a counted thing, over a period, somewhere. The
//! thing is one of [`STATS`] (`kills`, `win_rate`…), a medal (`medal:overkill`) or a weapon (`weapon:sniper_rifle`); the
//! period a [`Period`]; somewhere a server, a map or a mode, or everywhere. A new board is a new query, never new
//! counting. Rates need [`MIN_GAMES`] so one lucky game doesn't top them. Who's on a board is by player, so a name
//! change carries their record with it; the name shown is the one they last played under.

use std::collections::{HashMap, HashSet};

use db::rusqlite::{Connection, OptionalExtension, Result, ToSql, params};

use crate::seasons;
use crate::store::name_known;

/// Games before a rate counts.
pub const MIN_GAMES: i64 = 5;
/// How many more a board reads for those tied with its last place.
pub const MORE_TIED: usize = 25;
/// A board's rows.
pub const ROWS: usize = 10;
/// Modes where a team is what you are, not a side (their armour colour, decided 3 November 2026): never Red
/// against Blue.
pub const ROLE_MODES: [&str; 2] = ["infection", "juggernaut"];
/// Halo 3's multi-kill medals, lowest first: a card shows the best earned.
pub const MULTI_KILLS: [&str; 9] = [
    "double_kill", "triple_kill", "overkill", "killtacular", "killtrocity", "killimanjaro", "killtastrophe",
    "killpocalypse", "killionaire",
];
/// Halo 3's spree medals, lowest first.
pub const SPREES: [&str; 8] =
    ["killing_spree", "killing_frenzy", "running_riot", "rampage", "untouchable", "invincible", "kills_in_a_row_35", "kills_in_a_row_40"];
/// What nearly every game hands out: not what a card's medals are for.
const EVERYDAY_OWN: [&str; 17] = [
    "kill", "assist", "headshot", "vehicle_kill", "vehicle_destroyed", "vehicle_destroy_assist", "avenger", "revenge",
    "comeback_kill", "reload_this", "protector", "close_call", "snapshot", "first_strike", "last_strike", "flag_taken",
    "flag_returned",
];

/// Whether a medal is an everyday one.
pub fn everyday(medal: &str) -> bool {
    EVERYDAY_OWN.contains(&medal) || MULTI_KILLS.contains(&medal) || SPREES.contains(&medal)
}

/// How a value is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A whole count, with thousands marked: `1,234`.
    Count,
    /// Seconds as hours: `12.5 h`, `340 h`.
    Hours,
    /// A share as a percentage: `64%`.
    Percent,
    /// Two places: `1.25`.
    Two,
    /// One place: `3.4`.
    One,
}

/// A stat a board can count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    /// Its key: `kills`.
    pub key: &'static str,
    /// Its title: `Kills`.
    pub title: &'static str,
    /// Its value over a player's rows (`game_players p`).
    pub sql: &'static str,
    /// A rate: needs [`MIN_GAMES`].
    pub rate: bool,
    /// How it's shown.
    pub shown: Shown,
}

const fn stat(key: &'static str, title: &'static str, sql: &'static str, rate: bool, shown: Shown) -> Stat {
    Stat { key, title, sql, rate, shown }
}

/// Every stat a board can count, as the Python version's `STATS`.
pub const STATS: [Stat; 15] = [
    stat("kills", "Kills", "SUM(p.kills)", false, Shown::Count),
    stat("deaths", "Deaths", "SUM(p.deaths)", false, Shown::Count),
    stat("assists", "Assists", "SUM(p.assists)", false, Shown::Count),
    stat("headshots", "Headshots", "SUM(p.headshots)", false, Shown::Count),
    stat("wins", "Wins", "SUM(p.result = 'win')", false, Shown::Count),
    stat("games", "Games", "COUNT(*)", false, Shown::Count),
    stat("playtime", "Time played", "SUM(p.seconds)", false, Shown::Hours),
    stat("best_streak", "Best streak", "MAX(p.best_streak)", false, Shown::Count),
    stat("score", "Score", "SUM(p.score)", false, Shown::Count),
    stat("kd", "K/D", "CAST(SUM(p.kills) AS REAL) / MAX(1, SUM(p.deaths))", true, Shown::Two),
    stat("kda", "KDA", "CAST(SUM(p.kills) + SUM(p.assists) AS REAL) / MAX(1, SUM(p.deaths))", true, Shown::Two),
    stat(
        "win_rate",
        "Win rate",
        "CAST(SUM(p.result = 'win') AS REAL) / MAX(1, SUM(p.result IN ('win', 'loss', 'tie')))",
        true,
        Shown::Percent,
    ),
    stat("kills_per_game", "Kills a game", "CAST(SUM(p.kills) AS REAL) / COUNT(*)", true, Shown::One),
    stat("betrayals", "Friendly fire", "SUM(p.betrayals)", false, Shown::Count),
    stat("suicides", "Suicides", "SUM(p.suicides)", false, Shown::Count),
];

/// One of [`STATS`] by its key.
pub fn stat_of(key: &str) -> Option<&'static Stat> {
    STATS.iter().find(|stat| stat.key == key)
}

/// What a board counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted<'a> {
    /// One of [`STATS`].
    Stat(&'static Stat),
    /// A medal, by its name.
    Medal(&'a str),
    /// Kills with a weapon, by its name.
    Weapon(&'a str),
}

fn a_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// What a board's stat names, if it's one a board can count.
pub fn counted(stat: &str) -> Option<Counted<'_>> {
    if let Some(found) = stat_of(stat) {
        return Some(Counted::Stat(found));
    }
    match stat.split_once(':') {
        Some(("medal", name)) if a_name(name) => Some(Counted::Medal(name)),
        Some(("weapon", name)) if a_name(name) => Some(Counted::Weapon(name)),
        _ => None,
    }
}

/// Whether a board can count it.
pub fn known(stat: &str) -> bool {
    counted(stat).is_some()
}

/// A medal or weapon as people say it: `kill_from_the_grave` is "Kill from the grave".
pub fn words_of(name: &str) -> String {
    let text = name.replace('_', " ");
    let text = text.trim();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name.to_string(),
    }
}

/// A board's period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    /// Every game.
    All,
    /// Since the season running began (between seasons, the one just ended).
    Season,
    /// The last 30 days.
    Month,
    /// The last 7 days.
    Week,
    /// The last 24 hours, not the host's day (the Python version's audit 0.6.1, 2.7).
    Day,
}

impl Period {
    /// Every period, as the bot offers them.
    pub const ALL: [Period; 5] = [Period::All, Period::Season, Period::Month, Period::Week, Period::Day];

    /// Its word: `all`, `season`, `month`, `week`, `day`.
    pub fn word(self) -> &'static str {
        match self {
            Period::All => "all",
            Period::Season => "season",
            Period::Month => "month",
            Period::Week => "week",
            Period::Day => "day",
        }
    }

    /// The period a word names.
    pub fn parse(word: &str) -> Option<Period> {
        Period::ALL.into_iter().find(|period| period.word() == word)
    }

    /// How far back it reaches, for the ones that are a length.
    pub fn seconds(self) -> Option<i64> {
        match self {
            Period::Month => Some(30 * 86_400),
            Period::Week => Some(7 * 86_400),
            Period::Day => Some(86_400),
            Period::All | Period::Season => None,
        }
    }

    /// What its title says after the stat.
    pub fn titled(self) -> &'static str {
        match self {
            Period::All => "",
            Period::Season => " · this season",
            Period::Month => " · last 30 days",
            Period::Week => " · last 7 days",
            Period::Day => " · last 24 hours",
        }
    }
}

/// A board: a counted thing, over a period, somewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    /// What it counts: a [`Stat`]'s key, `medal:<name>` or `weapon:<name>`.
    pub stat: String,
    /// Over when.
    pub period: Period,
    /// One server's games (`servers.id`).
    pub server: Option<i64>,
    /// One map's games, by its file name or its title, any case.
    pub map: String,
    /// One mode's games, any case.
    pub mode: String,
    /// How many rows.
    pub rows: usize,
}

impl Board {
    /// A board of a stat over a period, everywhere, [`ROWS`] rows.
    pub fn of(stat: &str, period: Period) -> Board {
        Board { stat: stat.to_string(), period, server: None, map: String::new(), mode: String::new(), rows: ROWS }
    }

    /// Its title: "Kills · last 7 days · Alpha · Guardian". `server`: its server's name, if it has one.
    pub fn title(&self, server: Option<&str>) -> String {
        let what = match counted(&self.stat) {
            Some(Counted::Medal(name)) => format!("{} medals", words_of(name)),
            Some(Counted::Weapon(name)) => format!("{} kills", words_of(name)),
            Some(Counted::Stat(stat)) => stat.title.to_string(),
            None => self.stat.clone(),
        };
        let place: Vec<&str> =
            [server.unwrap_or(""), self.map.as_str(), self.mode.as_str()].into_iter().filter(|part| !part.is_empty()).collect();
        let place = if place.is_empty() { String::new() } else { format!(" · {}", place.join(" · ")) };
        format!("{what}{}{place}", self.period.titled())
    }
}

/// How a board is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Now, seconds since 1970.
    pub now: i64,
    /// Players not to show (who asked not to be on boards), whose places go to the next (`players.id`).
    pub skip: HashSet<i64>,
    /// Games before a rate counts.
    pub min_games: i64,
    /// Games that ended in this window, instead of the board's period (a season over).
    pub between: Option<(i64, i64)>,
    /// Everyone tied with the last row comes too, past the board's rows (a top role is worn by everyone at the top).
    pub ties: bool,
}

impl Reading {
    /// A plain reading at `now`.
    pub fn at(now: i64) -> Reading {
        Reading { now, skip: HashSet::new(), min_games: MIN_GAMES, between: None, ties: false }
    }
}

/// One row of a board.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Their place: a tie shares it (two first, then third).
    pub place: usize,
    /// The player (`players.id`).
    pub player: i64,
    /// Their player ID.
    pub player_id: String,
    /// The name they last played under.
    pub name: String,
    /// The value.
    pub value: f64,
    /// Games it's from.
    pub games: i64,
    /// The value as shown.
    pub shown: String,
}

/// A whole number with its thousands marked, as Python's `{:,.0f}` (halves to even).
fn grouped(value: f64, places: usize) -> String {
    let text = format!("{:.*}", places, if places == 0 { value.round_ties_even() } else { value });
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole.to_string(), format!(".{fraction}")),
        None => (text.clone(), String::new()),
    };
    let (sign, digits) = match whole.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", whole.as_str()),
    };
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    format!("{sign}{out}{fraction}")
}

/// A value as a board shows it.
pub fn shown_value(stat: &str, value: f64) -> String {
    let shown = stat_of(stat).map_or(Shown::Count, |stat| stat.shown);
    match shown {
        Shown::Count => grouped(value, 0),
        Shown::Hours => {
            let hours = value / 3600.0;
            if hours < 100.0 { format!("{} h", grouped(hours, 1)) } else { format!("{} h", grouped(hours, 0)) }
        }
        Shown::Percent => format!("{}%", (value * 100.0).round_ties_even()),
        Shown::Two => format!("{value:.2}"),
        Shown::One => format!("{value:.1}"),
    }
}

/// When a period starts: `None` for all of it. With no season running, a season board has nobody on it (the Python
/// version's audit 0.6.1, 2.2: it showed all time, titled "this season").
pub fn since(conn: &Connection, period: Period, now: i64) -> Result<Option<i64>> {
    Ok(match period {
        Period::Season => Some(seasons::current(conn)?.map_or(now + 1, |season| season.started)),
        other => other.seconds().map(|seconds| now - seconds),
    })
}

/// The name they last played under: in the stats, or as Huragok last saw them join.
pub fn last_name(conn: &Connection, player: i64) -> Result<String> {
    let played: Option<String> = conn
        .query_row("SELECT name FROM game_players WHERE player = ?1 ORDER BY ended DESC, id DESC LIMIT 1", params![player], |row| row.get(0))
        .optional()?;
    if let Some(name) = played {
        return Ok(name);
    }
    let seen: Option<String> = conn.query_row("SELECT name FROM players WHERE id = ?1", params![player], |row| row.get(0)).optional()?;
    Ok(seen.filter(|name| !name.is_empty()).unwrap_or_else(|| "?".into()))
}

/// A board's top rows, best first (see [`Reading`]). A tie shares the place, as players see it (2.00 and 2.00): two
/// first, then third (decided 3 November 2026). Ties go to the fewer games (the more, on a rate: 50 games
/// without a death beat 5), then to whoever's been in the stats longest, the same at every look.
///
/// Summed from the players' rows alone, grouped as they're read, and the games joined only for a server, map or
/// mode: on a year of a busy host's games an all-time board took 14.7 s through the player index and 0.84 s this way
/// (the Python version's audit 0.6.1, 2.1).
pub fn board(conn: &Connection, wanted: &Board, reading: &Reading) -> Result<Vec<Row>> {
    let Some(what) = counted(&wanted.stat) else { return Ok(Vec::new()) };
    let mut between = reading.between;
    if between.is_none() && wanted.period == Period::Season && seasons::current(conn)?.is_none() {
        // Between seasons: the one just ended
        match seasons::last(conn)? {
            Some(last) => between = Some((last.started, last.ended.unwrap_or(reading.now))),
            None => return Ok(Vec::new()),
        }
    }
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<Box<dyn ToSql>> = Vec::new();
    let start = if between.is_some() { None } else { since(conn, wanted.period, reading.now)? };
    let mut joined = String::new();
    let (value, games) = match what {
        Counted::Stat(stat) => (stat.sql.to_string(), "COUNT(*)"),
        Counted::Medal(name) | Counted::Weapon(name) => {
            let (kind, table, column, sum) = match what {
                Counted::Medal(_) => ("medal", "game_medals", "medal", "SUM(t.count)"),
                _ => ("weapon", "game_weapons", "weapon", "SUM(t.kills)"),
            };
            let Some(key) = name_known(conn, kind, name)? else { return Ok(Vec::new()) };
            // Over a period, from its players' rows: a medal's every row ever was read (2.5)
            let join = if between.is_some() || start.is_some() { "CROSS JOIN" } else { "JOIN" };
            joined = format!("{join} {table} t ON t.part = p.id AND t.{column} = ?");
            values.push(Box::new(key));
            (sum.to_string(), "COUNT(DISTINCT p.game)")
        }
    };
    if let Some(start) = start {
        clauses.push("p.ended >= ?".into());
        values.push(Box::new(start));
    }
    if let Some((from, to)) = between {
        clauses.push("p.ended >= ? AND p.ended < ?".into());
        values.push(Box::new(from));
        values.push(Box::new(to));
    }
    let somewhere = wanted.server.is_some() || !wanted.map.is_empty() || !wanted.mode.is_empty();
    if let Some(server) = wanted.server {
        clauses.push("g.server = ?".into());
        values.push(Box::new(server));
    }
    if !wanted.map.is_empty() {
        clauses.push("(g.map = ? COLLATE NOCASE OR g.map_title = ? COLLATE NOCASE)".into());
        values.push(Box::new(wanted.map.clone()));
        values.push(Box::new(wanted.map.clone()));
    }
    if !wanted.mode.is_empty() {
        clauses.push("g.mode = ? COLLATE NOCASE".into());
        values.push(Box::new(wanted.mode.clone()));
    }
    let rate = matches!(what, Counted::Stat(stat) if stat.rate);
    // The games a rate is of: win rate's are the games someone won, lost or tied (2.9)
    let of = if wanted.stat == "win_rate" { "SUM(p.result IN ('win', 'loss', 'tie'))" } else { "COUNT(*)" };
    let least = if rate { format!(" AND {of} >= {}", reading.min_games.clamp(1, 10_000)) } else { String::new() };
    let games_joined = if somewhere { "JOIN games g ON g.id = p.game" } else { "" };
    let order = if rate { "DESC" } else { "ASC" };
    let filter = if clauses.is_empty() { "1".to_string() } else { clauses.join(" AND ") };
    let sql = format!(
        "SELECT s.player, pl.player_id, s.value, s.games FROM (
           SELECT p.player AS player, {value} AS value, {games} AS games, MIN(p.id) AS first FROM game_players p {joined}
           {games_joined} WHERE {filter} GROUP BY +p.player HAVING value > 0{least}
           ORDER BY value DESC, games {order}, first LIMIT ?
         ) s JOIN players pl ON pl.id = s.player ORDER BY s.value DESC, s.games {order}, s.first"
    );
    let mut limit = wanted.rows + reading.skip.len() + if reading.ties { MORE_TIED } else { 0 };
    let read = |limit: usize| -> Result<Vec<(i64, String, f64, i64)>> {
        let mut statement = conn.prepare(&sql)?;
        let mut args: Vec<&dyn ToSql> = values.iter().map(|value| value.as_ref()).collect();
        let limit = limit as i64;
        args.push(&limit);
        statement.query_map(args.as_slice(), |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?.collect()
    };
    let mut rows = read(limit)?;
    // Still tied at the last read: everyone tied wears a top role (the Python version's second audit, 7.5)
    while reading.ties
        && rows.len() == limit
        && rows.len() > wanted.rows
        && wanted.rows > 0
        && shown_value(&wanted.stat, rows[rows.len() - 1].2) == shown_value(&wanted.stat, rows[wanted.rows - 1].2)
    {
        limit *= 10;
        rows = read(limit)?;
    }
    let mut found: Vec<Row> = Vec::new();
    for (player, player_id, value, games) in rows {
        if reading.skip.contains(&player) {
            continue;
        }
        let shown = shown_value(&wanted.stat, value);
        let tied = found.last().is_some_and(|last| last.shown == shown);
        if found.len() >= wanted.rows && !(reading.ties && tied) {
            break;
        }
        let place = match found.last() {
            Some(last) if tied => last.place,
            _ => found.len() + 1,
        };
        found.push(Row { place, player, player_id, name: last_name(conn, player)?, value, games, shown });
    }
    Ok(found)
}

/// Red against Blue between two times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RedBlue {
    /// Games Red (team 0) won.
    pub red: i64,
    /// Games Blue (team 1) won.
    pub blue: i64,
    /// Games they tied.
    pub ties: i64,
    /// Games counted.
    pub games: i64,
}

/// Red against Blue: team games won by each, and tied, between two times (decided 29 October 2026). Only Red
/// against Blue games: none with a third team, nor a mode where a team is what you are ([`ROLE_MODES`]).
pub fn red_blue(conn: &Connection, start: Option<i64>, end: Option<i64>) -> Result<RedBlue> {
    conn.query_row(
        "SELECT coalesce(SUM(winner = '0'), 0), coalesce(SUM(winner = '1'), 0), coalesce(SUM(winner = 'tie'), 0), COUNT(*)
         FROM games g WHERE team_game = 1 AND winner != '' AND ended >= ?1 AND ended < ?2 AND lower(mode) NOT IN (?3, ?4)
         AND NOT EXISTS (SELECT 1 FROM game_players p WHERE p.game = g.id AND p.team > 1)",
        params![start.unwrap_or(0), end.unwrap_or(i64::MAX), ROLE_MODES[0], ROLE_MODES[1]],
        |row| Ok(RedBlue { red: row.get(0)?, blue: row.get(1)?, ties: row.get(2)?, games: row.get(3)? }),
    )
}

/// A player's record on the stats service, as its newest answer gave it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Official {
    /// Their rank's title: "Sergeant".
    pub title: String,
    /// Their rank's number.
    pub rank: Option<i64>,
    /// Its grade.
    pub grade: Option<i64>,
    /// EXP.
    pub exp: Option<i64>,
    /// Skill.
    pub skill: Option<i64>,
    /// Games the service has counted.
    pub games: Option<i64>,
    /// Their wins there.
    pub wins: Option<i64>,
    /// When the answer came.
    pub as_of: i64,
}

/// A player's card: their record, all time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// Their player ID.
    pub player_id: String,
    /// The name they last played under.
    pub name: String,
    /// Games.
    pub games: i64,
    /// Won.
    pub wins: i64,
    /// Lost.
    pub losses: i64,
    /// Tied.
    pub ties: i64,
    /// Kills.
    pub kills: i64,
    /// Deaths.
    pub deaths: i64,
    /// Assists.
    pub assists: i64,
    /// Headshots.
    pub headshots: i64,
    /// Their best streak.
    pub best_streak: i64,
    /// Seconds played.
    pub seconds: i64,
    /// Their medals, rarest first (not counting the everyday ones), and how many.
    pub medals: Vec<(String, i64)>,
    /// The best of [`MULTI_KILLS`] earned, and how often.
    pub best_multi_kill: Option<(String, i64)>,
    /// The best of [`SPREES`] earned, and how often.
    pub best_spree: Option<(String, i64)>,
    /// The weapon they've most kills with, and how many.
    pub weapon: Option<(String, i64)>,
    /// Who's killed them most: (their ID, their name, kills).
    pub nemesis: Option<(String, String, i64)>,
    /// Who they've killed most: (their ID, their name, kills).
    pub victim: Option<(String, String, i64)>,
    /// Their record on the stats service.
    pub official: Option<Official>,
    /// Their first game's end.
    pub first: i64,
    /// Their last game's end.
    pub last: i64,
}

impl Card {
    /// Kills a death.
    pub fn kd(&self) -> f64 {
        self.kills as f64 / self.deaths.max(1) as f64
    }

    /// Won of every game won, lost or tied.
    pub fn win_rate(&self) -> f64 {
        self.wins as f64 / (self.wins + self.losses + self.ties).max(1) as f64
    }
}

/// How often each medal's been earned on these servers: the fewer, the rarer. Counted every row: the caller keeps
/// it an hour (a card read it every time, 16 s on a busy year: the Python version's second audit, 7.4).
pub fn medal_counts(conn: &Connection) -> Result<HashMap<String, i64>> {
    let mut statement =
        conn.prepare("SELECT n.name, SUM(m.count) FROM game_medals m JOIN stat_names n ON n.id = m.medal GROUP BY m.medal")?;
    statement.query_map([], |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)?.unwrap_or(0))))?.collect()
}

fn player_of(conn: &Connection, player_id: &str) -> Result<Option<i64>> {
    conn.query_row("SELECT id FROM players WHERE player_id = ?1", params![player_id.to_ascii_lowercase()], |row| row.get(0)).optional()
}

/// A player's card, all time (`None`: no game in the stats). `rarity`: [`medal_counts`] as last counted, for the
/// rarest medals first (a Killionaire over a thousand rocket kills: decided 3 November 2026).
pub fn card(conn: &Connection, player_id: &str, rarity: &HashMap<String, i64>, medals: usize) -> Result<Option<Card>> {
    let Some(player) = player_of(conn, player_id)? else { return Ok(None) };
    let totals = conn.query_row(
        "SELECT COUNT(*), coalesce(SUM(result = 'win'), 0), coalesce(SUM(result = 'loss'), 0), coalesce(SUM(result = 'tie'), 0),
         coalesce(SUM(kills), 0), coalesce(SUM(deaths), 0), coalesce(SUM(assists), 0), coalesce(SUM(headshots), 0),
         coalesce(MAX(best_streak), 0), coalesce(SUM(seconds), 0), coalesce(MIN(ended), 0), coalesce(MAX(ended), 0)
         FROM game_players WHERE player = ?1",
        params![player],
        |row| {
            let mut out = [0i64; 12];
            for (index, slot) in out.iter_mut().enumerate() {
                *slot = row.get(index)?;
            }
            Ok(out)
        },
    )?;
    if totals[0] == 0 {
        return Ok(None);
    }
    let mut card = Card {
        player_id: player_id.to_ascii_lowercase(),
        name: last_name(conn, player)?,
        games: totals[0],
        wins: totals[1],
        losses: totals[2],
        ties: totals[3],
        kills: totals[4],
        deaths: totals[5],
        assists: totals[6],
        headshots: totals[7],
        best_streak: totals[8],
        seconds: totals[9],
        first: totals[10],
        last: totals[11],
        ..Card::default()
    };
    let mut statement = conn.prepare(
        "SELECT n.name, SUM(m.count) FROM game_medals m JOIN game_players p ON p.id = m.part JOIN stat_names n ON n.id = m.medal
         WHERE p.player = ?1 GROUP BY m.medal",
    )?;
    let earned: HashMap<String, i64> = statement.query_map(params![player], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_>>()?;
    let mut rare: Vec<(String, i64)> = earned.iter().filter(|(medal, _)| !everyday(medal)).map(|(m, n)| (m.clone(), *n)).collect();
    rare.sort_by(|a, b| {
        let seen = |medal: &str| rarity.get(medal).copied().unwrap_or(0);
        seen(&a.0).cmp(&seen(&b.0)).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0))
    });
    rare.truncate(medals);
    card.medals = rare;
    let best = |ladder: &[&str]| ladder.iter().rev().find_map(|medal| earned.get(*medal).filter(|n| **n > 0).map(|n| (medal.to_string(), *n)));
    card.best_multi_kill = best(&MULTI_KILLS);
    card.best_spree = best(&SPREES);
    card.weapon = conn
        .query_row(
            "SELECT n.name, SUM(w.kills) AS k FROM game_weapons w JOIN game_players p ON p.id = w.part JOIN stat_names n ON n.id = w.weapon
             WHERE p.player = ?1 GROUP BY w.weapon HAVING k > 0 ORDER BY k DESC, n.name LIMIT 1",
            params![player],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    for (column, nemesis) in [("deaths", true), ("kills", false)] {
        let top: Option<(i64, i64)> = conn
            .query_row(
                &format!("SELECT other, SUM({column}) AS n FROM versus WHERE player = ?1 GROUP BY other HAVING n > 0 ORDER BY n DESC, other LIMIT 1"),
                params![player],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((other, n)) = top {
            let other_id: String = conn.query_row("SELECT player_id FROM players WHERE id = ?1", params![other], |row| row.get(0))?;
            let entry = Some((other_id, last_name(conn, other)?, n));
            if nemesis {
                card.nemesis = entry;
            } else {
                card.victim = entry;
            }
        }
    }
    card.official = conn
        .query_row(
            "SELECT title, rank, grade, exp, skill, games, wins, as_of FROM official WHERE player = ?1",
            params![player],
            |row| {
                Ok(Official {
                    title: row.get(0)?,
                    rank: row.get(1)?,
                    grade: row.get(2)?,
                    exp: row.get(3)?,
                    skill: row.get(4)?,
                    games: row.get(5)?,
                    wins: row.get(6)?,
                    as_of: row.get(7)?,
                })
            },
        )
        .optional()?;
    Ok(Some(card))
}

/// `!stats` in game: short, as game chat wraps.
pub fn in_game_line(card: &Card) -> String {
    let mut line = format!(
        "{}: {} game{}, {} won ({:.0}%), K/D {:.2}, best streak {}",
        card.name,
        card.games,
        if card.games == 1 { "" } else { "s" },
        card.wins,
        (card.win_rate() * 100.0).round_ties_even(),
        card.kd(),
        card.best_streak
    );
    if let Some((weapon, _)) = &card.weapon {
        line.push_str(&format!(", most kills with the {}", words_of(weapon).to_lowercase()));
    }
    if let Some(official) = card.official.as_ref().filter(|o| !o.title.is_empty()) {
        line.push_str(&format!(". Rank: {}", official.title));
    }
    line + "."
}

/// One player's part in a game, for its Carnage Report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartRow {
    /// Their player ID.
    pub player_id: String,
    /// The name they played under.
    pub name: String,
    /// Their team.
    pub team: Option<i64>,
    /// Their place.
    pub place: i64,
    /// Score.
    pub score: i64,
    /// Kills.
    pub kills: i64,
    /// Deaths.
    pub deaths: i64,
    /// Best streak.
    pub best_streak: i64,
}

/// One game, for its Carnage Report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Its number (`games.id`).
    pub id: i64,
    /// Its own ID.
    pub game_id: String,
    /// Its server (`servers.id`).
    pub server: Option<i64>,
    /// The map's title (its file name when it has none).
    pub map: String,
    /// The game variant.
    pub variant: String,
    /// The mode.
    pub mode: String,
    /// A team game.
    pub team_game: bool,
    /// Red's and Blue's scores.
    pub red: Option<i64>,
    /// Blue's score.
    pub blue: Option<i64>,
    /// A team's number, `tie`, or `""`.
    pub winner: String,
    /// When it ended.
    pub ended: i64,
    /// The best of it, by place, then score, then kills.
    pub top: Vec<PartRow>,
    /// How many played.
    pub players: usize,
    /// The game's best streak, when anyone had one.
    pub best_streak: Option<PartRow>,
    /// Every medal earned in it: (player ID, name, medal, count).
    pub medals: Vec<(String, String, String, i64)>,
    /// Whether its kill feed is still kept.
    pub kill_feed: bool,
}

/// One game, for its Carnage Report: where, what, the score, the best `top` of it, and every medal earned in it.
pub fn game_summary(conn: &Connection, game_id: &str, top: usize) -> Result<Option<Summary>> {
    let game = conn
        .query_row(
            "SELECT id, game_id, server, map, map_title, variant, mode, team_game, red, blue, winner, ended FROM games WHERE game_id = ?1",
            params![game_id],
            |row| {
                let map: String = row.get(3)?;
                let title: String = row.get(4)?;
                Ok(Summary {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    server: row.get(2)?,
                    map: if title.is_empty() { map } else { title },
                    variant: row.get(5)?,
                    mode: row.get(6)?,
                    team_game: row.get::<_, i64>(7)? != 0,
                    red: row.get(8)?,
                    blue: row.get(9)?,
                    winner: row.get(10)?,
                    ended: row.get(11)?,
                    top: Vec::new(),
                    players: 0,
                    best_streak: None,
                    medals: Vec::new(),
                    kill_feed: false,
                })
            },
        )
        .optional()?;
    let Some(mut game) = game else { return Ok(None) };
    let mut statement = conn.prepare(
        "SELECT pl.player_id, p.name, p.team, p.place, p.score, p.kills, p.deaths, p.best_streak FROM game_players p
         JOIN players pl ON pl.id = p.player WHERE p.game = ?1 ORDER BY p.place, p.score DESC, p.kills DESC, p.id",
    )?;
    let everyone: Vec<PartRow> = statement
        .query_map(params![game.id], |row| {
            Ok(PartRow {
                player_id: row.get(0)?,
                name: row.get(1)?,
                team: row.get(2)?,
                place: row.get(3)?,
                score: row.get(4)?,
                kills: row.get(5)?,
                deaths: row.get(6)?,
                best_streak: row.get(7)?,
            })
        })?
        .collect::<Result<_>>()?;
    game.players = everyone.len();
    // The first of the best: Python's max() keeps the first it meets
    game.best_streak =
        everyone.iter().fold(None::<&PartRow>, |best, row| match best { Some(b) if b.best_streak >= row.best_streak => Some(b), _ => Some(row) })
            .filter(|row| row.best_streak > 0)
            .cloned();
    game.top = everyone.into_iter().take(top).collect();
    let mut statement = conn.prepare(
        "SELECT pl.player_id, p.name, n.name, m.count FROM game_medals m JOIN game_players p ON p.id = m.part
         JOIN players pl ON pl.id = p.player JOIN stat_names n ON n.id = m.medal WHERE p.game = ?1 ORDER BY p.id, n.name",
    )?;
    game.medals = statement.query_map(params![game.id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?.collect::<Result<_>>()?;
    game.kill_feed = conn.query_row("SELECT EXISTS (SELECT 1 FROM game_kills WHERE game = ?1)", params![game.id], |row| row.get(0))?;
    Ok(Some(game))
}

/// What's been seen of a kind, for suggestions as someone types: `medal`, `weapon`, `map`, `mode` or `server` (a
/// server's name now). Medals and weapons match typed spaces as their underscores.
pub fn choices(conn: &Connection, kind: &str, typed: &str, most: usize) -> Result<Vec<String>> {
    let sql = match kind {
        "medal" => "SELECT name FROM stat_names WHERE kind = 'medal'",
        "weapon" => "SELECT name FROM stat_names WHERE kind = 'weapon'",
        "map" => "SELECT DISTINCT map_title FROM games",
        "mode" => "SELECT DISTINCT mode FROM games",
        "server" => "SELECT DISTINCT s.name FROM games g JOIN servers s ON s.id = g.server",
        _ => return Ok(Vec::new()),
    };
    let mut statement = conn.prepare(sql)?;
    let mut names: Vec<String> = statement.query_map([], |row| row.get::<_, String>(0))?.collect::<Result<_>>()?;
    names.retain(|name| !name.is_empty());
    names.sort();
    let wanted = typed.to_lowercase().replace(' ', if matches!(kind, "medal" | "weapon") { "_" } else { " " });
    Ok(names.into_iter().filter(|name| name.to_lowercase().contains(&wanted)).take(most).collect())
}

/// The player with the most games under a name, any case: someone in the stats Huragok never saw join (their games
/// read in from elsewhere). (Their player ID, the name.)
pub fn by_stats_name(conn: &Connection, name: &str) -> Result<Option<(String, String)>> {
    conn.query_row(
        "SELECT pl.player_id, p.name, COUNT(*) AS games FROM game_players p JOIN players pl ON pl.id = p.player
         WHERE p.name = ?1 COLLATE NOCASE GROUP BY p.player ORDER BY games DESC LIMIT 1",
        params![name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

/// How many games a player has in the stats.
pub fn games_of(conn: &Connection, player_id: &str) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM game_players p JOIN players pl ON pl.id = p.player WHERE pl.player_id = ?1",
        params![player_id.to_ascii_lowercase()],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_shown_as_the_python_version_showed_them() {
        assert_eq!(shown_value("kills", 1234.0), "1,234");
        assert_eq!(shown_value("kills", 2.5), "2", "halves to even, as Python's format");
        assert_eq!(shown_value("playtime", 45_000.0), "12.5 h");
        assert_eq!(shown_value("playtime", 3_600_000.0), "1,000 h");
        assert_eq!(shown_value("win_rate", 0.6449), "64%");
        assert_eq!(shown_value("kd", 2.004), "2.00");
        assert_eq!(shown_value("kills_per_game", 3.45), "3.5");
        assert_eq!(shown_value("medal:overkill", 12.0), "12");
    }

    #[test]
    fn a_boards_title_says_what_when_and_where() {
        assert_eq!(Board::of("kills", Period::Day).title(None), "Kills · last 24 hours");
        let mut board = Board::of("medal:kill_from_the_grave", Period::Season);
        board.map = "Guardian".into();
        assert_eq!(board.title(Some("Alpha")), "Kill from the grave medals · this season · Alpha · Guardian");
        assert_eq!(Board::of("weapon:battle_rifle", Period::All).title(None), "Battle rifle kills");
        assert!(known("medal:overkill") && known("kd") && !known("medal:Over Kill") && !known("nothing"));
    }
}
