//! Each server's health and stats, as the service follows them (E8; `design/health-and-stats.md`): what it plays, read
//! only (D30: the next game, the vote under way, the team scores, a playlist's ballot), its rounds record (P26), the
//! players a crash dropped (P28), and how it keeps up (its console's `health`, P27). Behaviour from ONI RCON's specs,
//! `design/oni-rcon/03`, `06` and `09`; the facts are 0.10.12's (3 December 2026).

use std::time::{Duration, Instant};

use serde_json::Value;
use serverlog::{CrashKind, Fault};
use stats::rounds::{Round, Rounds};

/// A count of players on is what a crash dropped for this long after it was read (ONI RCON's 180 s).
pub const DROPPED_WITHIN: Duration = Duration::from_secs(180);
/// A fault its server.log wrote is a crash's detail for this long after it was read (the game writes it as it ends,
/// the supervisor's line follows within the second: 0.10.12, 4 December 2026).
pub const FAULT_WITHIN: Duration = Duration::from_secs(60);
/// The first version whose console answers `health` (ONI RCON's gate: 0.10.0).
pub const HEALTH_FROM: surfaces::Version = surfaces::Version::new(0, 10, 0);

/// The game's teams in their own order (0.10.12's `team` takes red … pink).
pub const TEAMS: [&str; 8] = ["red", "blue", "yellow", "green", "purple", "orange", "brown", "pink"];

/// What a server plays, from its console's `status` (read only, D30). Each is empty when it says nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Play {
    /// The next game: `next`, else the first of `next_games` (0.10.12: the queue's games in words).
    pub next: String,
    /// The players' vote under way, in its own words.
    pub vote: String,
    /// A playlist's ballot under way: `Team Slayer on The Pit 1, Narrows' Flood Infection 0; 8 s left`.
    pub ballot: String,
    /// The playlist's name, as its last ballot said it (0.10.12 names it only then).
    pub playlist: String,
    /// The team scores: `Red 23 · Blue 31`.
    pub scores: String,
}

fn words(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).map(str::trim).unwrap_or("").to_string()
}

impl Play {
    /// The `status` reply's data. `before`: what was read last (the playlist's name lasts past its ballot).
    pub fn read(status: &Value, before: &Play) -> Play {
        // A game a console's `load` or `map` picked is an object (0.10.12 and 0.10.15, 23 December 2026), as a
        // ballot's games are
        let mut next = match status.get("next") {
            Some(Value::Object(game)) => {
                let (game, map) = (words(game.get("game")), words(game.get("map")));
                if map.is_empty() { game } else { format!("{game} on {map}") }
            }
            other => words(other),
        };
        if next.is_empty() {
            next = status.get("next_games").and_then(Value::as_array).and_then(|games| games.first()).map(|g| words(Some(g))).unwrap_or_default();
        }
        let scores = match status.get("team_scores") {
            Some(Value::Object(teams)) => {
                let mut teams: Vec<(&String, f64)> = teams.iter().filter_map(|(team, score)| Some((team, score.as_f64()?))).collect();
                // In the game's own order of teams (`team`'s red … pink), any other after them
                let place = |team: &str| TEAMS.iter().position(|t| t.eq_ignore_ascii_case(team)).unwrap_or(TEAMS.len());
                teams.sort_by(|a, b| place(a.0).cmp(&place(b.0)).then_with(|| a.0.cmp(b.0)));
                teams.iter().map(|(team, score)| format!("{team} {score:.0}")).collect::<Vec<_>>().join(" · ")
            }
            _ => String::new(),
        };
        let (ballot, playlist) = match status.get("playlist_vote") {
            Some(Value::Object(ballot)) => {
                let games: Vec<String> = ballot
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|option| {
                        let choice = option.get("choice")?;
                        let game = words(choice.get("game"));
                        let map = words(choice.get("map"));
                        let what = if map.is_empty() { game } else { format!("{game} on {map}") };
                        let votes = option.get("votes").and_then(Value::as_u64).unwrap_or(0);
                        Some(format!("{what} {votes}"))
                    })
                    .collect();
                let left = ballot.get("seconds_left").and_then(Value::as_u64).map(|s| format!("; {s} s left")).unwrap_or_default();
                (format!("{}{left}", games.join(", ")), words(ballot.get("playlist")))
            }
            _ => (String::new(), String::new()),
        };
        Play {
            next,
            vote: words(status.get("vote")),
            ballot,
            playlist: if playlist.is_empty() { before.playlist.clone() } else { playlist },
            scores,
        }
    }

    /// In a line, for its row: `next: Slayer on Guardian  |  Red 23 · Blue 31` (empty when there's nothing to say).
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        if !self.scores.is_empty() {
            parts.push(self.scores.clone());
        }
        if !self.ballot.is_empty() {
            parts.push(format!("ballot: {}", self.ballot));
        }
        if !self.vote.is_empty() {
            parts.push(format!("vote: {}", self.vote));
        }
        if !self.next.is_empty() {
            parts.push(format!("next: {}", self.next));
        }
        parts.join("  |  ")
    }
}

/// One server's health and stats, as followed on its console.
#[derive(Debug, Default)]
pub struct Playing {
    /// What it plays, as its last `status` said.
    pub play: Play,
    /// Its rounds record (P26).
    pub rounds: Rounds,
    /// Players on, as last read, and when: what a crash dropped (P28).
    on: Option<(Instant, u32)>,
    /// The fault its game last wrote in server.log, and when it was read: a crash's detail (decided 4 December 2026).
    fault: Option<(Instant, FaultSeen)>,
}

/// A game's fault, as its server.log's `[runtime]` lines said it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FaultSeen {
    /// The exception's code (`0xc0000005`).
    pub code: String,
    /// Where it happened.
    pub at: String,
    /// The system's parameters.
    pub info: Vec<String>,
    /// Where it was, when said: `Some(true)` in the game's own code (with its place), `Some(false)` in a thread of the
    /// program's own.
    pub in_game: Option<bool>,
    /// Its place in the game's translated image: `+0xafcfff of image 0x180000000`.
    pub place: String,
}

/// Windows' name for an exception's code, for the few a game's crash is likely to show (the codes are the system's).
fn code_name(code: &str) -> Option<&'static str> {
    let code = code.trim_start_matches("0x").trim_start_matches("0X").to_ascii_lowercase();
    Some(match code.as_str() {
        "c0000005" => "an access violation",
        "c00000fd" => "a stack overflow",
        "c0000094" => "a division by zero",
        "c000001d" => "an illegal instruction",
        "c0000096" => "a privileged instruction",
        "c0000409" => "a stack buffer overrun",
        "c0000374" => "a corrupted heap",
        "80000003" => "a breakpoint",
        _ => return None,
    })
}

impl FaultSeen {
    /// As a crash's detail says it: `an access violation reading 0x10 (exception 0xc0000005 at 0x2d7dbbecfff), in the
    /// game's code at +0xafcfff of image 0x180000000`.
    pub fn words(&self) -> String {
        let name = code_name(&self.code);
        // An access violation's parameters are Windows' own: what it tried (0 read, 1 write, 8 execute) and where
        let tried = match (name, self.info.first().map(String::as_str), self.info.get(1)) {
            (Some("an access violation"), Some("0x0" | "0"), Some(address)) => format!(" reading {address}"),
            (Some("an access violation"), Some("0x1" | "1"), Some(address)) => format!(" writing {address}"),
            (Some("an access violation"), Some("0x8" | "8"), Some(address)) => format!(" executing {address}"),
            _ => String::new(),
        };
        let what = match name {
            Some(name) => format!("{name}{tried} (exception {} at {})", self.code, self.at),
            None => format!("exception {} at {}", self.code, self.at),
        };
        match self.in_game {
            Some(true) if !self.place.is_empty() => format!("{what}, in the game's code at {}", self.place),
            Some(true) => format!("{what}, in the game's code"),
            Some(false) => format!("{what}, in a thread of the program's own, not the game's code"),
            None => what,
        }
    }
}

impl Playing {
    /// Players on now, when known.
    pub fn players(&mut self, count: u32, at: Instant) {
        self.on = Some((at, count));
        self.rounds.players(count);
    }

    /// Its console's link went, or its events were missed: an open round's end can't be seen (P26).
    pub fn lost(&mut self) {
        self.rounds.lost();
        self.play.ballot.clear();
        self.play.vote.clear();
    }

    /// A `phase` event: the round it closes, seen whole.
    pub fn phase(&mut self, data: &serde_json::Map<String, Value>, wall: i64, mono: f64) -> Option<Round> {
        let phase = data.get("phase").and_then(Value::as_str)?;
        let word = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let players = self.on.map(|(_, count)| count);
        self.rounds.look(phase, &word("map"), &word("mode"), players, wall, mono)
    }

    /// How many a crash at `at` dropped: the players on as last read, if that was within [`DROPPED_WITHIN`].
    pub fn dropped(&self, at: Instant) -> Option<u32> {
        self.on.filter(|(read, _)| at.saturating_duration_since(*read) <= DROPPED_WITHIN).map(|(_, count)| count)
    }

    /// A `[runtime]` line of its server.log (a game that crashed): an exception starts a fault, where it was fills it
    /// in. A fault while handling the last one (`again`) adds nothing: the first is what went wrong.
    pub fn fault_line(&mut self, fault: &Fault, at: Instant) {
        match fault {
            Fault::Exception { again: true, .. } => {}
            Fault::Exception { code, at: address, info, .. } => {
                let seen = FaultSeen { code: code.clone(), at: address.clone(), info: info.clone(), ..FaultSeen::default() };
                self.fault = Some((at, seen));
            }
            Fault::InGameCode { offset, image } => {
                if let Some((_, seen)) = &mut self.fault {
                    seen.in_game = Some(true);
                    seen.place = format!("{offset} of image {image}");
                }
            }
            Fault::OutsideGameCode => {
                if let Some((_, seen)) = &mut self.fault {
                    seen.in_game = Some(false);
                }
            }
        }
    }

    /// The fault its game wrote within [`FAULT_WITHIN`] of `at`, taken for a crash's detail (once).
    pub fn take_fault(&mut self, at: Instant) -> Option<FaultSeen> {
        let (read, seen) = self.fault.take()?;
        (at.saturating_duration_since(read) <= FAULT_WITHIN).then_some(seen)
    }

    /// A new game worker: a fault its last one wrote is that one's.
    pub fn game_started(&mut self) {
        self.fault = None;
    }
}

/// A crash's class, in a word or two (P28): what the program's own supervisor said, by kind.
pub fn crash_class(kind: CrashKind) -> &'static str {
    match kind {
        CrashKind::Hang => "stopped answering",
        CrashKind::Exception => "an exception",
        CrashKind::Memory => "out of memory",
        CrashKind::EngineExit => "the engine ended",
        CrashKind::Menus => "back to the menus",
        CrashKind::Error => "couldn't recover",
        CrashKind::Panic => "a panic",
        CrashKind::Other => "another fault",
    }
}

/// The players a crash dropped, as its line says them (`; 2 players dropped`; empty when not known).
pub fn dropped_words(dropped: Option<u32>) -> String {
    match dropped {
        Some(0) => "; nobody was on".to_string(),
        Some(1) => "; 1 player dropped".to_string(),
        Some(n) => format!("; {n} players dropped"),
        None => String::new(),
    }
}

/// A game's crash as the Discord bot hears it (`server.game_crashed`, decided 4 December 2026): its class, the program's
/// own words, the players it dropped (`null`: not known) and what its log said of the fault (`null`: nothing).
pub fn game_crash_news(kind: CrashKind, reason: &str, dropped: Option<u32>, fault: Option<&FaultSeen>) -> Value {
    serde_json::json!({
        "class": crash_class(kind),
        "kind": kind.word(),
        "why": reason,
        "dropped": dropped,
        "fault": fault.map(FaultSeen::words),
    })
}

/// A crash said as its line: its class, the program's own words, the players it dropped when known, and what its
/// server.log said of the fault (decided 4 December 2026), when it said.
pub fn crash_words(kind: CrashKind, reason: &str, dropped: Option<u32>, fault: Option<&FaultSeen>) -> String {
    let players = dropped_words(dropped);
    let fault = fault.map(|fault| format!(". Its log: {}", fault.words())).unwrap_or_default();
    format!("its game crashed ({}) and the program starts it again: {reason}{players}{fault}", crash_class(kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_plays_reads_as_0_10_12_says_it() {
        // 3 December 2026, E8's own server: during a playlist's ballot, then in a game with a game queued and a vote
        let ballot = json!({"next": null, "next_games": [], "team_scores": {}, "vote": null, "playlist_vote": {"none": 0,
            "options": [{"choice": {"base_map": "The Pit", "game": "Team Slayer", "map": "The Pit", "mode": "Slayer"}, "votes": 1},
                        {"choice": {"base_map": "Narrows", "game": "Flood Infection", "map": "Narrows", "mode": "Slayer"}, "votes": 0}],
            "playlist": "E8 probe", "round": "c0dc3ce1", "seconds_left": 8}});
        let play = Play::read(&ballot, &Play::default());
        assert_eq!(play.ballot, "Team Slayer on The Pit 1, Flood Infection on Narrows 0; 8 s left");
        assert_eq!(play.playlist, "E8 probe");
        assert_eq!(play.line(), "ballot: Team Slayer on The Pit 1, Flood Infection on Narrows 0; 8 s left");
        let game = json!({"next": null, "next_games": ["Slayer on Guardian"], "team_scores": {"Red": 23, "Blue": 31},
            "vote": "vote 1 to end the game called by the server: 0 yes, 0 no, 1 needed of 2 voters, 29 s left (open)", "playlist_vote": null});
        let play = Play::read(&game, &play);
        assert_eq!(play.next, "Slayer on Guardian");
        assert_eq!(play.playlist, "E8 probe", "named only during its ballot, kept after");
        assert_eq!(
            play.line(),
            "Red 23 · Blue 31  |  vote: vote 1 to end the game called by the server: 0 yes, 0 no, 1 needed of 2 voters, 29 s left (open)  |  next: Slayer on Guardian"
        );
        assert_eq!(Play::read(&json!({"next": "Oddball on Guardian", "next_games": ["x"]}), &Play::default()).next, "Oddball on Guardian");
        // `load Guardian Slayer` from a console, as 0.10.12 and 0.10.15 said it on 23 December 2026
        let loaded = json!({"next": {"base_map": "Guardian", "game": "Slayer", "map": "Guardian", "mode": "Slayer"}, "next_games": []});
        assert_eq!(Play::read(&loaded, &Play::default()).next, "Slayer on Guardian");
        assert_eq!(Play::read(&json!({"team_scores": [1, 2], "vote": {"id": 1}}), &Play::default()), Play::default(), "another shape says nothing");
    }

    #[test]
    fn a_crash_says_its_class_and_the_players_on_as_last_read() {
        let mut playing = Playing::default();
        let read = Instant::now();
        playing.players(7, read);
        assert_eq!(playing.dropped(read + Duration::from_secs(30)), Some(7));
        assert_eq!(playing.dropped(read + Duration::from_secs(181)), None, "too long ago to say");
        assert_eq!(
            crash_words(CrashKind::Hang, "its game stopped answering (no heartbeat or live status for 90 s)", Some(7), None),
            "its game crashed (stopped answering) and the program starts it again: its game stopped answering (no \
             heartbeat or live status for 90 s); 7 players dropped"
        );
        assert_eq!(crash_words(CrashKind::EngineExit, "the engine ended", Some(0), None), "its game crashed (the engine ended) and the program starts it again: the engine ended; nobody was on");
        assert!(!crash_words(CrashKind::Other, "x", None, None).contains("dropped"));
    }

    /// Reads server.log's lines as the service does.
    fn read(playing: &mut Playing, lines: &[&str], at: Instant) {
        for line in lines {
            if let Some(serverlog::Parsed { event: serverlog::LogEvent::Fault(fault), .. }) = serverlog::parse_log_line(line, None) {
                playing.fault_line(&fault, at);
            }
        }
    }

    #[test]
    fn a_crashs_detail_is_what_its_game_wrote_of_the_fault_as_real_crashes_wrote_it() {
        // Decided 4 December 2026. 0.10.8's own words, a live server's crash (21 November
        // 2026): a fault in the game's own (translated) code
        let mut playing = Playing::default();
        let read_at = Instant::now();
        read(&mut playing, &[
            "[runtime] exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)",
            "[runtime] the fault at 0x2d7dbbecfff is in translated code: +0xafcfff in the translation of image 0x180000000 placed at 0x2d7db0f0000",
            "[runtime] guest rax=0x0 rcx=0x2d7da83b610 rdx=0x0 rbx=0x0 rsp=0x2d7f780fa40 rbp=0x0 rsi=0x0 rdi=0x0",
            "[runtime] host stack value 0x2d7db122d09 is in translated code: +0x32d09 in the translation of image 0x180000000 placed at 0x2d7db0f0000",
        ], read_at);
        let fault = playing.take_fault(read_at + Duration::from_secs(1)).expect("its fault");
        assert_eq!(fault.words(), "an access violation reading 0x10 (exception 0xc0000005 at 0x2d7dbbecfff), in the game's code at +0xafcfff of image 0x180000000");
        assert!(playing.take_fault(read_at).is_none(), "taken once");
        // 0.10.12's, provoked on a test server of its own (4 December 2026): a thread started at an unmapped address
        read(&mut playing, &[
            "[runtime] exception 0xc0000005 at 0x10 (info 0x8 0x10)",
            "[runtime] guest registers: none, this thread never ran guest code",
            "[runtime] fault code 0xc0000005, flags 0x0, 2 parameters",
        ], read_at);
        let fault = playing.take_fault(read_at).expect("its fault");
        assert_eq!(fault.words(), "an access violation executing 0x10 (exception 0xc0000005 at 0x10), in a thread of the program's own, not the game's code");
        let reason = "it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10)); if this keeps happening, send its log with a bug report";
        assert_eq!(
            crash_words(CrashKind::Exception, reason, Some(2), Some(&fault)),
            "its game crashed (an exception) and the program starts it again: it crashed (exception 0xc0000005 at 0x10 \
             (info 0x8 0x10)); if this keeps happening, send its log with a bug report; 2 players dropped. Its log: an \
             access violation executing 0x10 (exception 0xc0000005 at 0x10), in a thread of the program's own, not the game's code"
        );
        // A fault while handling the last adds nothing; one read too long ago, or before a new game worker, is no detail
        read(&mut playing, &["[runtime] exception 0xc00000fd at 0x7ff6 (info 0x0 0x0)"], read_at);
        read(&mut playing, &["[runtime] exception 0xc0000005 at 0x7ff7 while the system looked for the last one's handler (2 in a row)"], read_at);
        assert_eq!(playing.take_fault(read_at).unwrap().words(), "a stack overflow (exception 0xc00000fd at 0x7ff6)");
        read(&mut playing, &["[runtime] exception 0xdeadbeef at 0x1"], read_at);
        assert!(playing.take_fault(read_at + FAULT_WITHIN + Duration::from_secs(1)).is_none(), "too long ago");
        read(&mut playing, &["[runtime] exception 0xdeadbeef at 0x1"], read_at);
        playing.game_started();
        assert!(playing.take_fault(read_at).is_none(), "the last worker's");
        read(&mut playing, &["[runtime] exception 0xdeadbeef at 0x1"], read_at);
        assert_eq!(playing.take_fault(read_at).unwrap().words(), "exception 0xdeadbeef at 0x1", "a code with no name said as written");
    }

    #[test]
    fn a_game_crash_reaches_discord_with_its_class_the_players_it_dropped_and_its_fault() {
        // Decided 4 December 2026: what the bot's alert is made from (discord's alerts test reads the same)
        let fault = FaultSeen { code: "0xc0000005".into(), at: "0x10".into(), info: vec!["0x8".into(), "0x10".into()], in_game: Some(false), place: String::new() };
        let news = game_crash_news(CrashKind::Exception, "it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10))", Some(7), Some(&fault));
        assert_eq!(
            news,
            json!({"class": "an exception", "kind": "exception", "why": "it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10))", "dropped": 7,
                   "fault": "an access violation executing 0x10 (exception 0xc0000005 at 0x10), in a thread of the program's own, not the game's code"})
        );
        let news = game_crash_news(CrashKind::EngineExit, "the engine ended", None, None);
        assert_eq!((news["dropped"].clone(), news["fault"].clone()), (Value::Null, Value::Null), "not known: said as nothing");
    }

    #[test]
    fn a_round_follows_the_phase_events_with_the_players_on() {
        let mut playing = Playing::default();
        let at = Instant::now();
        let event = |phase: &str| json!({"phase": phase, "map": "The Pit", "mode": "Team Slayer"}).as_object().unwrap().clone();
        playing.players(2, at);
        assert!(playing.phase(&event("no_game"), 100, 1.0).is_none());
        assert!(playing.phase(&event("playing"), 110, 11.0).is_none());
        playing.players(5, at);
        let round = playing.phase(&event("finished"), 400, 301.0).expect("seen whole");
        assert_eq!((round.players_peak, round.players_end, round.seconds), (5, Some(5), 290));
        playing.phase(&event("playing"), 500, 400.0);
        playing.lost();
        assert!(playing.phase(&event("finished"), 800, 700.0).is_none(), "a lost link drops it");
    }
}
