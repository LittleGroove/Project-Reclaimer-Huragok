//! Each server's own output, kept in the database (D13, 05's `console`): what its process writes into its console log
//! (a spool, `process::ConsoleLog`) is read line by line, any password a typed command set masked (X4) and what names
//! this computer and its account hidden with a secret's shape (`crate::scrub::kept`, decided 24 December 2026), and written
//! in zstd chunks (`server`, `from_time`, `to_time`, `bytes`: the lines joined by newlines), one at least every
//! minute, kept 7 days (`db::retention`). The GUI reads a server's recent lines back from its newest chunks and what
//! hasn't been written yet, which stays cheap however much is kept.
//!
//! The spool holds one run (each start empties it), so nothing is lost when Huragok itself stops and starts again
//! while a server runs: reading picks up after the lines it stored of this run ([`resume`]). How many those are is
//! kept with each chunk, out of the 7 days' reach (`meta.console_run:<id>`: the run's start line and its lines
//! stored, [`crate::store::Store::console_run`]); a run from before that is counted from its start line in the chunks.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use db::rusqlite::{self, Connection, params};
use serde::{Deserialize, Serialize};

/// A chunk is written once its lines come to this much…
pub const CHUNK_BYTES: usize = 64 * 1024;
/// …or once its first line is this old.
pub const CHUNK_EVERY: Duration = Duration::from_secs(60);
/// zstd's level: quick, and console output shrinks well at it.
pub const LEVEL: i32 = 3;
/// The lines of the last run kept in memory, for a FAULTED report.
pub const RECENT: usize = process::EXIT_LINES;
/// The most lines held for the feed between two looks: a server that floods its console never grows this (X5).
pub const FRESH_MOST: usize = 2000;
/// The most lines read back for the GUI in one go.
pub const HISTORY_MOST: usize = 2000;

/// What a console line is, for its colour: Huragok's own start line, the program's own words read by the log reader
/// (`serverlog::parse_console_line`), or anything else. Never what a line merely contains: a player's chat can't
/// colour it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// An ordinary line.
    #[default]
    Plain,
    /// Huragok's start line: a run begins.
    Start,
    /// Started, reloaded, ready (VISR green).
    Good,
    /// Crashed (VISR red).
    Bad,
    /// A game or map it couldn't use, an update that failed (VISR yellow).
    Warn,
    /// Stopping, updating (VISR magenta: restarts).
    Busy,
}

/// A console line as the feed carries it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleLine {
    /// The line, masked.
    pub text: String,
    /// What it is.
    #[serde(default)]
    pub tone: Tone,
}

/// The tone a line earns by what the log reader makes of it.
pub fn tone(line: &str) -> Tone {
    use serverlog::ConsoleEvent as E;
    if superintendent::is_start_line(line) {
        return Tone::Start;
    }
    match serverlog::parse_console_line(line).map(|parsed| parsed.event) {
        Some(E::Started { .. } | E::Reloaded) => Tone::Good,
        Some(E::Crashed { .. }) => Tone::Bad,
        Some(E::UpdateFailed { .. } | E::MapSkipped { .. } | E::GameSkip(_)) => Tone::Warn,
        Some(E::AllStopped | E::Updating { .. } | E::UpdateDownloading { .. }) => Tone::Busy,
        _ => Tone::Plain,
    }
}

/// A console line as it may be kept: one echoing a typed command that sets a password (`[rcon] 127.0.0.1:59795:
/// password hunter2`, 0.9's `RCON 127.0.0.1:60106 as Alice: password hunter2`) has it masked (X4). Erring toward
/// masking: any `: ` in the echo may be where the command starts.
pub fn mask(line: &str) -> String {
    if !line.to_lowercase().contains("password") {
        return line.to_string();
    }
    // Each place a typed command may start: the line's own start, and after every ": "
    let starts = std::iter::once(0).chain(line.match_indices(": ").map(|(at, _)| at + 2));
    for at in starts {
        let rest = &line[at..];
        let masked = rcon::masked(rest);
        if masked != rest {
            return format!("{}{masked}", &line[..at]);
        }
    }
    line.to_string()
}

/// One chunk, ready to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// When its first line was read, seconds since 1970.
    pub from: i64,
    /// When its last line was read.
    pub to: i64,
    /// Its lines, joined by newlines, zstd-compressed.
    pub bytes: Vec<u8>,
}

/// Lines into one compressed chunk's bytes.
pub fn compress(lines: &[String]) -> std::io::Result<Vec<u8>> {
    zstd::encode_all(lines.join("\n").as_bytes(), LEVEL)
}

/// A chunk's bytes back into its lines (none when they don't read).
pub fn decompress(bytes: &[u8]) -> Vec<String> {
    match zstd::decode_all(bytes) {
        Ok(raw) => String::from_utf8_lossy(&raw).split('\n').map(str::to_string).collect(),
        Err(_) => Vec::new(),
    }
}

/// One server's output on its way into the database.
#[derive(Debug, Default)]
pub struct Output {
    pending: Vec<String>,
    pending_bytes: usize,
    from: Option<i64>,
    to: i64,
    since: Option<Instant>,
    recent: VecDeque<String>,
    fresh: Vec<ConsoleLine>,
    dropped: usize,
}

impl Output {
    /// A line read from its console log at `wall` (seconds since 1970), `mono` on the monotonic clock: masked and
    /// hidden as it may be kept ([`mask`], `crate::scrub::kept`), then waiting for its chunk, among this run's recent
    /// lines and the feed's.
    pub fn push(&mut self, line: &str, tone: Tone, wall: i64, mono: Instant) {
        let text = crate::scrub::kept(&mask(line), &[]);
        if tone == Tone::Start {
            self.recent.clear();
        }
        self.recent.push_back(text.clone());
        while self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        if self.fresh.len() < FRESH_MOST {
            self.fresh.push(ConsoleLine { text: text.clone(), tone });
        } else {
            self.dropped += 1;
        }
        self.pending_bytes += text.len() + 1;
        self.pending.push(text);
        self.from.get_or_insert(wall);
        self.to = wall.max(self.from.unwrap_or(wall));
        self.since.get_or_insert(mono);
    }

    /// Whether a chunk is due: big enough, or its first line old enough.
    pub fn due(&self, mono: Instant) -> bool {
        !self.pending.is_empty()
            && (self.pending_bytes >= CHUNK_BYTES || self.since.is_some_and(|since| mono.duration_since(since) >= CHUNK_EVERY))
    }

    /// The lines waiting, as one chunk (none when nothing waits, or they couldn't be compressed: then they're kept
    /// for the next try).
    pub fn take_chunk(&mut self) -> Option<Chunk> {
        let from = self.from?;
        let bytes = compress(&self.pending).ok()?;
        let chunk = Chunk { from, to: self.to, bytes };
        self.pending.clear();
        self.pending_bytes = 0;
        self.from = None;
        self.since = None;
        Some(chunk)
    }

    /// The lines read but not written yet.
    pub fn pending(&self) -> &[String] {
        &self.pending
    }

    /// The last run's last lines ([`RECENT`] at most), from its start line on.
    pub fn recent(&self) -> Vec<String> {
        self.recent.iter().cloned().collect()
    }

    /// The lines read since the feed last took them, and how many didn't fit ([`FRESH_MOST`]).
    pub fn take_fresh(&mut self) -> (Vec<ConsoleLine>, usize) {
        (std::mem::take(&mut self.fresh), std::mem::take(&mut self.dropped))
    }
}

/// A server's chunks, the newest first, until `count` lines are had; with `pending` (not written yet) after them.
/// The oldest of those lines first.
pub fn recent_lines(conn: &Connection, server: i64, count: usize, pending: &[String]) -> rusqlite::Result<Vec<String>> {
    let count = count.min(HISTORY_MOST);
    let mut lines: Vec<String> = pending.iter().rev().take(count).cloned().collect();
    if lines.len() < count {
        let mut statement = conn.prepare(
            "SELECT bytes FROM console WHERE server = ?1 ORDER BY from_time DESC, rowid DESC",
        )?;
        let mut rows = statement.query(params![server])?;
        while lines.len() < count {
            let Some(row) = rows.next()? else { break };
            let bytes: Vec<u8> = row.get(0)?;
            for line in decompress(&bytes).into_iter().rev() {
                if lines.len() >= count {
                    break;
                }
                lines.push(line);
            }
        }
    }
    lines.reverse();
    Ok(lines)
}

/// The newest start line stored for a server, and how many of its lines are stored from it on (it included):
/// where the stored record of its last run stands.
pub fn since_last_start(conn: &Connection, server: i64) -> rusqlite::Result<Option<(String, usize)>> {
    let mut statement = conn.prepare("SELECT bytes FROM console WHERE server = ?1 ORDER BY from_time DESC, rowid DESC")?;
    let mut rows = statement.query(params![server])?;
    let mut after = 0;
    while let Some(row) = rows.next()? {
        let bytes: Vec<u8> = row.get(0)?;
        for line in decompress(&bytes).into_iter().rev() {
            after += 1;
            if superintendent::is_start_line(&line) {
                return Ok(Some((line, after)));
            }
        }
    }
    Ok(None)
}

/// Where reading a spool picks up, Huragok having started again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    /// From its start, the first `n` lines (already stored) left out.
    After(usize),
    /// From its end, as any file is followed: it isn't a run of Huragok's own.
    End,
}

/// When the newest chunk of a server's stored lines was read (its `to_time`), if any are stored.
pub fn newest_stored(conn: &Connection, server: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT max(to_time) FROM console WHERE server = ?1", params![server], |row| row.get(0))
}

/// When a start line says its run began, seconds since 1970 (`──── 2026-11-30 12:00:00 UTC · started by …`).
pub fn start_time(line: &str) -> Option<i64> {
    let at = line.strip_prefix("──── ")?.split(" UTC").next()?;
    let civil = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", at).ok()?;
    Some(jiff::tz::TimeZone::UTC.to_timestamp(civil).ok()?.as_second())
}

/// Where to pick up reading a spool whose lines are `spool`, the record of its last run being `stored` (where reading
/// stood, else [`since_last_start`]) and the newest stored chunk read at `newest`: after the lines stored of the run
/// that's in it; from its start when none of that run is stored; from its end when it holds no run Huragok started,
/// or when lines of its run are stored (a chunk newer than its start line) but not its start: the run is older than
/// the console's 7 days, or the database was put back, and reading it from its start would act on every line of it
/// again, as new (audit 2026-12-07, B3).
pub fn resume(spool: &[String], stored: Option<&(String, usize)>, newest: Option<i64>) -> Resume {
    if let Some((start, count)) = stored
        && let Some(at) = spool.iter().position(|line| line == start)
    {
        return Resume::After((at + count).min(spool.len()));
    }
    match spool.iter().rev().find(|line| superintendent::is_start_line(line)) {
        Some(start) if newest.zip(start_time(start)).is_some_and(|(newest, began)| newest > began) => Resume::End,
        Some(_) => Resume::After(0),
        None => Resume::End,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_password_is_masked_before_it_is_kept() {
        assert_eq!(mask("[rcon] 127.0.0.1:59795: password hunter2"), "[rcon] 127.0.0.1:59795: password ********");
        assert_eq!(mask("12:00:01 RCON 127.0.0.1:60106 as Alice: PASSWORD\thunter2"), "12:00:01 RCON 127.0.0.1:60106 as Alice: PASSWORD ********");
        assert_eq!(mask("RCON 127.0.0.1:1 as Al: ice: password x"), "RCON 127.0.0.1:1 as Al: ice: password ********", "a name with ': ' in it hides nothing");
        assert_eq!(mask("password hunter2"), "password ********");
        assert_eq!(mask("[chat] Bob: my password is hunter2"), "[chat] Bob: my password is hunter2");
        assert_eq!(mask("[rcon] 127.0.0.1:1: password"), "[rcon] 127.0.0.1:1: password", "nothing set");
        assert_eq!(mask("[server] players: 3"), "[server] players: 3");
    }

    #[test]
    fn a_chunk_is_its_lines_compressed_and_due_by_size_or_age() {
        let mut output = Output::default();
        let at = Instant::now();
        assert!(!output.due(at) && output.take_chunk().is_none());
        output.push("──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────", Tone::Start, 100, at);
        output.push("[Alpha] started (process 5)", Tone::Good, 101, at);
        assert!(!output.due(at + Duration::from_secs(59)));
        assert!(output.due(at + CHUNK_EVERY));
        assert_eq!(output.recent().len(), 2);
        let chunk = output.take_chunk().unwrap();
        assert_eq!((chunk.from, chunk.to), (100, 101));
        assert_eq!(decompress(&chunk.bytes)[1], "[Alpha] started (process 5)");
        assert!(output.pending().is_empty() && !output.due(at + CHUNK_EVERY * 2));
        let big = "x".repeat(1000);
        for second in 0..70 {
            output.push(&big, Tone::Plain, 200 + second, at);
        }
        assert!(output.due(at), "64 KiB is a chunk whatever its age");
        let (fresh, dropped) = output.take_fresh();
        assert_eq!((fresh.len(), dropped), (72, 0));
        assert_eq!(fresh[1].tone, Tone::Good);
        assert_eq!(output.recent().len(), RECENT);
    }

    #[test]
    fn a_flood_never_grows_what_waits_for_the_feed() {
        let mut output = Output::default();
        let at = Instant::now();
        for n in 0..FRESH_MOST + 10 {
            output.push(&format!("line {n}"), Tone::Plain, 1, at);
            if output.due(at) {
                output.take_chunk();
            }
        }
        let (fresh, dropped) = output.take_fresh();
        assert_eq!((fresh.len(), dropped), (FRESH_MOST, 10));
    }

    #[test]
    fn reading_picks_up_after_what_the_database_has_of_the_run() {
        let start = "──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────".to_string();
        let spool: Vec<String> = [start.as_str(), "one", "two", "three"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resume(&spool, Some(&(start.clone(), 2)), None), Resume::After(2), "the start line and one");
        assert_eq!(resume(&spool, Some(&(start.clone(), 9)), None), Resume::After(4));
        let older = "──── 2026-11-30 04:00:00 UTC · started by the Superintendent · x ────".to_string();
        assert_eq!(resume(&spool, Some(&(older.clone(), 50)), None), Resume::After(0), "none of this run is stored");
        assert_eq!(resume(&spool, None, None), Resume::After(0));
        assert_eq!(resume(&["a server's own lines".to_string()], None, None), Resume::End);
        assert_eq!(resume(&[], None, None), Resume::End);
    }

    /// A run whose start line's chunk has gone (older than the console's 7 days, or a database put back) while later
    /// chunks of it are stored is read from its end, never again from its start as new; nothing of it stored yet (a
    /// chunk older than, or as old as, its start): from its start (audit 2026-12-07, B3).
    #[test]
    fn a_run_whose_start_line_is_no_longer_stored_is_read_from_its_end() {
        let start = "──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────".to_string();
        let began = start_time(&start).unwrap();
        assert_eq!(jiff::Timestamp::from_second(began).unwrap().to_string(), "2026-12-01T12:00:00Z");
        let spool: Vec<String> = [start.as_str(), "one", "two"].iter().map(|s| s.to_string()).collect();
        let older = "──── 2026-11-20 04:00:00 UTC · started by the Superintendent · x ────".to_string();
        assert_eq!(resume(&spool, None, Some(began + 86_400 * 8)), Resume::End, "its start aged out, a later chunk kept");
        assert_eq!(resume(&spool, Some(&(older, 3)), Some(began + 60)), Resume::End, "an older run's start is the newest stored");
        assert_eq!(resume(&spool, None, Some(began)), Resume::After(0), "the last run's last lines, read as it started");
        assert_eq!(resume(&spool, None, Some(began - 60)), Resume::After(0), "only an older run's lines stored");
        assert_eq!(resume(&spool, Some(&(start.clone(), 2)), Some(began + 86_400 * 8)), Resume::After(2), "where reading stood, kept");
        assert_eq!(start_time("──── not a time UTC · started by the Superintendent ────"), None);
    }

    #[test]
    fn tones_come_from_the_programs_own_words_never_from_what_a_player_said() {
        assert_eq!(tone("──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────"), Tone::Start);
        assert_eq!(tone("[Alpha] started (process 24264); players join at 127.0.0.1:46301"), Tone::Good);
        assert_eq!(tone("[chat] Bob: crashed started (process 1)"), Tone::Plain);
        assert_eq!(tone("anything else"), Tone::Plain);
    }
}

#[cfg(test)]
mod reading_back {
    use super::*;

    fn with_chunks(chunks: &[&[&str]]) -> db::Db {
        let db = db::Db::open_in_memory().unwrap();
        db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'f', 'Alpha', 0)", []).unwrap();
        for (at, lines) in chunks.iter().enumerate() {
            let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            db.conn()
                .execute(
                    "INSERT INTO console (server, from_time, to_time, bytes) VALUES (1, ?1, ?1, ?2)",
                    params![at as i64, compress(&lines).unwrap()],
                )
                .unwrap();
        }
        db
    }

    #[test]
    fn a_servers_recent_lines_come_from_its_newest_chunks_and_what_waits() {
        let db = with_chunks(&[&["one", "two"], &["three", "four"], &["five"]]);
        let pending = vec!["six".to_string()];
        assert_eq!(recent_lines(db.conn(), 1, 3, &pending).unwrap(), ["four", "five", "six"]);
        assert_eq!(recent_lines(db.conn(), 1, 99, &pending).unwrap(), ["one", "two", "three", "four", "five", "six"]);
        assert_eq!(recent_lines(db.conn(), 1, 1, &pending).unwrap(), ["six"]);
        assert_eq!(recent_lines(db.conn(), 2, 5, &[]).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn the_stored_record_of_a_run_is_counted_from_its_start_line() {
        let start = "──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────";
        let db = with_chunks(&[&["old run"], &[start, "a"], &["b", "c"]]);
        assert_eq!(since_last_start(db.conn(), 1).unwrap(), Some((start.to_string(), 4)));
        assert_eq!(since_last_start(db.conn(), 2).unwrap(), None);
    }
}
