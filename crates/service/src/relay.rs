//! The stats wired in (`crates/stats`): each server's relay, opened as it starts and its address passed in its
//! environment (B1); what its log says about where it reports; every exchange the relay passed on, taken in on the
//! fleet's thread (the one writer); each game's kill feed from its console; seasons ending at their time.
//!
//! Nothing here holds a server up: a relay that can't listen, a service that isn't known yet or one the relay stood
//! aside from, and the server starts reporting on its own (its own `stats_server`), with why said once.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use db::rusqlite::Connection;
use serde_json::{Map, Value};
use serverlog::LogEvent;
use stats::kills::KillFeed;
use stats::medals::{KillSeen, Medal, Medals};
use stats::plan::{self, Plan, Refusals, RelayRow};
use stats::relay::{Exchange, Relay, Target, first_port};
use stats::store::{Exchanged, catch_up, take};
use superintendent::Level;

use crate::unit::Msg;

/// Where the stats' lines come from: the Superintendent's, as the Python version's stats part was.
pub const FROM: &str = "superintendent::stats";
/// Who's who is read again at most this often for a kill naming an engine number not known yet.
const ASK_EVERY: Duration = Duration::from_secs(5);
/// Seasons given a length are looked at this often.
const SEASONS_EVERY: Duration = Duration::from_secs(60);

/// A line to say: its level, its server, its kind, its text.
pub type Said = (Level, Option<i64>, &'static str, String);

/// The stats, for every server.
pub struct Relaying {
    relay: Relay,
    feeds: HashMap<i64, KillFeed>,
    refusals: HashMap<i64, Refusals>,
    asked: HashMap<i64, Instant>,
    said: HashSet<(i64, String)>,
    seasons_due: Instant,
    /// Each server's live medals (P25), worked out from its kill feed and kept in it beside each kill (decided 4 December 2026).
    medals: HashMap<i64, Medals>,
    /// Medals earned since the fleet last took them, for the event rules' moments: (server, player ID, name, medals).
    earned: Vec<Earned>,
    /// What the game report reader met (D31), by server, since the fleet last took it.
    met: Vec<(i64, Vec<surfaces::Unexpected>)>,
}

/// Medals a player earned, for the event rules (P25, E9): the server, their player ID and name, and the medals'
/// names. Each kill's are in its kill feed too; they're no lines of their own (decided 4 December 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earned {
    /// The server.
    pub server: i64,
    /// Their player ID.
    pub id: String,
    /// Their name, as the console last said it.
    pub name: String,
    /// The medals, as the game names them (`Double Kill`, `Perfection`).
    pub medals: Vec<String>,
}

impl Relaying {
    /// The relay on the service's runtime, its exchanges coming back over the fleet's queue; looking for ports from
    /// one of its own for this data folder.
    pub fn new(rt: tokio::runtime::Handle, tx: Sender<Msg>, data: &Path) -> Relaying {
        let tx = std::sync::Mutex::new(tx);
        let hand: stats::relay::Hand = Arc::new(move |exchange| {
            let _ = tx.lock().unwrap_or_else(|p| p.into_inner()).send(Msg::Stats(exchange));
        });
        Relaying {
            relay: Relay::new(rt, first_port(&data.display().to_string()), hand),
            feeds: HashMap::new(),
            refusals: HashMap::new(),
            asked: HashMap::new(),
            said: HashSet::new(),
            seasons_due: Instant::now(),
            medals: HashMap::new(),
            earned: Vec::new(),
            met: Vec::new(),
        }
    }

    fn once(&mut self, server: i64, level: Level, text: String) -> Vec<Said> {
        if self.said.insert((server, text.clone())) { vec![(level, Some(server), "stats", text)] } else { Vec::new() }
    }

    /// As Huragok starts: the relays it had listen again on their ports (a server still running reports there, its
    /// reports reaching the service at once), and the reports kept that aren't in the stats yet are worked out (the
    /// Python exporter's, read through their stand-ins). `logs`: each server's `server.log`, by id.
    pub fn boot(&mut self, conn: &Connection, logs: &HashMap<i64, PathBuf>) -> Vec<Said> {
        let mut said = Vec::new();
        match catch_up(conn) {
            Ok(0) => {}
            Ok(added) => said.push((Level::Info, None, "stats", format!("read in {added} game{} from the reports kept", if added == 1 { "" } else { "s" }))),
            Err(error) => said.push((Level::Warning, None, "stats", format!("couldn't read in the reports kept: {error}"))),
        }
        for (server, port, row) in plan::ports(conn).unwrap_or_default() {
            if row.gave_up.is_some() {
                continue;
            }
            let target = Target { upstream: row.upstream.clone(), log: logs.get(&server).cloned() };
            if let Err(why) = self.relay.listen(server, Some(port), target) {
                said.extend(self.once(server, Level::Warning, format!("the stats relay couldn't listen again: {why}")));
            } else if self.relay.port(server) != Some(port) {
                let mut row = row;
                row.port = self.relay.port(server);
                let _ = plan::save(conn, server, &row);
            }
        }
        said
    }

    /// A server's start: the address its reports go to (the relay's), or `None` for its own `stats_server`, with why
    /// said once. `on`: the `stats.relay` setting.
    pub fn address_for(&mut self, conn: &Connection, on: bool, server: i64, config: &Path, log: &Path) -> (Option<String>, Vec<Said>) {
        let text = std::fs::read_to_string(config).unwrap_or_default();
        let variable = std::env::var(plan::VARIABLE).ok();
        let stats_server = plan::stats_server(&text, variable.as_deref());
        let mut row = plan::row(conn, server).unwrap_or_default();
        let before = row.clone();
        let (plan, back) = plan::plan(on, &stats_server, &mut row);
        let mut said = Vec::new();
        if let Some(line) = back {
            said.push((Level::Info, Some(server), "stats", line));
        }
        let address = match plan {
            Plan::Relay { upstream } => {
                match self.relay.listen(server, row.port, Target { upstream: Some(upstream.clone()), log: Some(log.to_path_buf()) }) {
                    Ok(port) => {
                        row.port = Some(port);
                        said.extend(self.once(server, Level::Info, format!("its game reports go through Huragok (to {upstream})")));
                        Some(format!("http://127.0.0.1:{port}"))
                    }
                    Err(why) => {
                        said.extend(self.once(server, Level::Warning, format!("the stats relay couldn't listen ({why}): it reports on its own")));
                        None
                    }
                }
            }
            Plan::Own { why } => {
                said.extend(self.once(server, Level::Info, why));
                None
            }
        };
        if row != before
            && let Err(error) = plan::save(conn, server, &row)
        {
            said.push((Level::Warning, Some(server), "stats", format!("couldn't keep its stats relay: {error}")));
        }
        (address, said)
    }

    /// What a server's log said about where it reports: learned for its next start, where its `stats_server` leaves
    /// it to the program (one it names is read from its file as it starts).
    pub fn log_said(&mut self, conn: &Connection, server: i64, event: &LogEvent, config: &Path) -> Vec<Said> {
        let url = match event {
            LogEvent::StatsReporting { url, .. } => url,
            LogEvent::StatsServices { default, .. } => default,
            _ => return Vec::new(),
        };
        let text = std::fs::read_to_string(config).unwrap_or_default();
        let variable = std::env::var(plan::VARIABLE).ok();
        if plan::stats_server(&text, variable.as_deref()) != plan::StatsServer::Default {
            return Vec::new();
        }
        let mut row: RelayRow = plan::row(conn, server).unwrap_or_default();
        let Some(line) = plan::learned(&mut row, url) else { return Vec::new() };
        match plan::save(conn, server, &row) {
            Ok(()) => vec![(Level::Info, Some(server), "stats", line)],
            Err(error) => vec![(Level::Warning, Some(server), "stats", format!("couldn't keep where it reports: {error}"))],
        }
    }

    /// One exchange the relay passed on: a refusal counted, a game's report kept and worked out, its kill feed kept.
    pub fn exchanged(&mut self, conn: &Connection, exchange: Exchange) -> Vec<Said> {
        let server = exchange.server;
        let at = exchange.at.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64);
        let mut said = Vec::new();
        if exchange.method.eq_ignore_ascii_case("POST") && stats::store::is_matches(&exchange.path) {
            // The game report reader's guard (D31): the shapes it reads, never a field it doesn't read
            let found = match serde_json::from_slice::<Value>(&exchange.request) {
                Ok(body) => stats::report::check(&body),
                Err(error) => vec![surfaces::Unexpected::unreadable("a game report", &error.to_string())],
            };
            if !found.is_empty() {
                self.met.push((server, found));
            }
        }
        if let Some(why) = self.refusals.entry(server).or_default().answered(&exchange.method, &exchange.path, exchange.status) {
            let mut row = plan::row(conn, server).unwrap_or_default();
            row.gave_up = Some(at);
            row.why = Some(why.clone());
            let _ = plan::save(conn, server, &row);
            said.push((Level::Warning, Some(server), "stats", format!("the stats relay stands aside for good ({why}): it reports straight to the service from its next start")));
        }
        let x = Exchanged {
            server: Some(server),
            method: &exchange.method,
            path: &exchange.path,
            request: &exchange.request,
            status: exchange.status,
            answer: &exchange.answer,
            received: at,
        };
        match take(conn, &x) {
            Ok(taken) => {
                // Perfection, when the game's own report gives it (P25: 0.10.12 sends no medal event), for the rules
                if taken.game.is_some()
                    && let Some(read) = &taken.read
                {
                    for (id, name) in stats::medals::perfections(read) {
                        self.earned.push(Earned { server, id, name, medals: vec!["Perfection".into()] });
                    }
                }
                if let (Some(game), Some(read)) = (&taken.game, &taken.read) {
                    let rows = self.feeds.entry(server).or_default().take(read, at as f64);
                    if !rows.is_empty()
                        && let Err(error) = stats::kills::keep(conn, game.id, &rows, at)
                    {
                        said.push((Level::Warning, Some(server), "stats", format!("couldn't keep the game's kill feed: {error}")));
                    }
                    let winner = match game.winner.as_str() {
                        "0" => ", Red won".to_string(),
                        "1" => ", Blue won".to_string(),
                        "tie" => ", a tie".to_string(),
                        "" => String::new(),
                        team => format!(", team {team} won"),
                    };
                    let feed = if rows.is_empty() { String::new() } else { format!(", {} kills in its feed", rows.len()) };
                    said.push((Level::Info, Some(server), "stats.game", format!("game reported: {} on {}, {} players{winner}{feed}", game.mode, game.map, game.players)));
                }
            }
            Err(error) => said.push((Level::Warning, Some(server), "stats", format!("a game's report couldn't be kept: {error}"))),
        }
        said
    }

    /// A console event for the kill feed. True when who's who is worth reading again (a new game, or a kill naming
    /// an engine number not known yet), at most every 5 s.
    pub fn console_event(&mut self, server: i64, name: &str, data: &Map<String, Value>, wall: f64) -> bool {
        let feed = self.feeds.entry(server).or_default();
        let ask = match name {
            "phase" => {
                let new = feed.phase(data.get("phase").and_then(Value::as_str).unwrap_or(""));
                if new {
                    self.medals.entry(server).or_default().reset(); // a new game: everyone afresh (P25)
                }
                new
            }
            // A player who joins starts a spree Huragok knows, whatever it knew at the sign-in (decided 22 December 2026)
            "join" => {
                if let Some(id) = data.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) {
                    self.medals.entry(server).or_insert_with(Medals::signed_in).joined(&id.to_lowercase());
                }
                false
            }
            "kill" => {
                // Live medals (P25), keyed by player ID: the kill as the feed knows its players now
                let engine = |key: &str| match data.get(key) {
                    Some(Value::String(text)) => text.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                };
                let (killer, victim) = (engine("killer"), engine("victim"));
                let (killer, victim) = (feed.who(&killer), feed.who(&victim));
                let kill = KillSeen {
                    at: wall,
                    killer: killer.map(|(id, _, _)| id),
                    victim: victim.map(|(id, _, _)| id),
                    killer_team: killer.and_then(|(_, _, team)| team),
                    victim_team: victim.and_then(|(_, _, team)| team),
                    report: data.get("report").and_then(KillSeen::report_of),
                };
                let medals = self.medals.entry(server).or_insert_with(Medals::signed_in).kill(kill);
                if let (false, Some((id, name, _))) = (medals.is_empty(), killer) {
                    let names = medals.iter().map(|m: &Medal| m.name().to_string()).collect();
                    self.earned.push(Earned { server, id: id.to_string(), name: name.to_string(), medals: names });
                }
                // Kept in its kill feed beside the kill that earned them (decided 4 December 2026)
                let keys = medals.iter().map(|m| m.key().to_string()).collect();
                self.feeds.entry(server).or_default().kill_earning(wall, data, keys)
            }
            _ => false,
        };
        if !ask {
            return false;
        }
        let now = Instant::now();
        if self.asked.get(&server).is_some_and(|at| now.duration_since(*at) < ASK_EVERY) {
            return false;
        }
        self.asked.insert(server, now);
        true
    }

    /// A server's console signed in or dropped: its live medals start afresh (only what Huragok saw counts, P25), a
    /// game maybe under way, so nobody's spree is known until they die or join (decided 22 December 2026).
    pub fn connection(&mut self, server: i64) {
        self.medals.insert(server, Medals::signed_in());
    }

    /// The medals earned since the last look, for the event rules' moments (P25, E9).
    pub fn take_earned(&mut self) -> Vec<Earned> {
        std::mem::take(&mut self.earned)
    }

    /// What the game report reader met since the last look, by server (D31).
    pub fn take_met(&mut self) -> Vec<(i64, Vec<surfaces::Unexpected>)> {
        std::mem::take(&mut self.met)
    }

    /// The console's `players` reply: each engine number's player.
    pub fn players(&mut self, server: i64, data: &Value) {
        self.feeds.entry(server).or_default().players(data);
    }

    /// Once a second: a season given a length ended at its time.
    pub fn tick(&mut self, conn: &Connection, now: i64) -> Vec<Said> {
        if Instant::now() < self.seasons_due {
            return Vec::new();
        }
        self.seasons_due = Instant::now() + SEASONS_EVERY;
        match stats::seasons::end_if_due(conn, now) {
            Ok(Some(season)) => {
                let score = stats::boards::red_blue(conn, Some(season.started), season.ended).unwrap_or_default();
                let text = format!(
                    "{} is over ({}): Red {}, Blue {}",
                    stats::seasons::named(season.id, &season.name),
                    stats::seasons::TIME_RAN_OUT,
                    score.red,
                    score.blue
                );
                vec![(Level::Info, None, "stats.season", text)]
            }
            Ok(None) => Vec::new(),
            Err(error) => vec![(Level::Warning, None, "stats", format!("couldn't look at the season: {error}"))],
        }
    }

    /// A server forgotten: its relay stops listening, its feed goes.
    pub fn forget(&mut self, server: i64) {
        self.relay.stop(server);
        self.feeds.remove(&server);
        self.medals.remove(&server);
        self.refusals.remove(&server);
        self.asked.remove(&server);
        self.said.retain(|(id, _)| *id != server);
    }

    /// The port a server's relay listens on.
    pub fn port(&self, server: i64) -> Option<u16> {
        self.relay.port(server)
    }

    /// Huragok closes: nothing listens any more (each server keeps its port in `stats_relay`, for the next Huragok).
    pub fn close(&mut self) {
        self.relay.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("huragok-relay-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wired(dir: &Path) -> (tokio::runtime::Runtime, Relaying, db::Db) {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let relaying = Relaying::new(rt.handle().clone(), tx, dir);
        let db = db::Db::open_in_memory().unwrap();
        db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'alpha', 'A', 'Alpha', 0)", []).unwrap();
        (rt, relaying, db)
    }

    #[test]
    fn a_server_reports_through_the_relay_or_on_its_own_and_why_is_said_once() {
        let dir = folder("plan");
        let (_rt, mut relaying, db) = wired(&dir);
        let config = dir.join("dedicated.toml");
        let log = dir.join("server.log");
        std::fs::write(&config, "stats_server = \"http://203.0.113.9:8792\"\n[[server]]\nname = \"Alpha\"\n").unwrap();
        let (address, said) = relaying.address_for(db.conn(), true, 1, &config, &log);
        let port = relaying.port(1).expect("listening");
        assert_eq!(address, Some(format!("http://127.0.0.1:{port}")));
        assert!(said.iter().any(|(_, _, _, text)| text.contains("go through Huragok (to http://203.0.113.9:8792)")));
        assert_eq!(plan::row(db.conn(), 1).unwrap().port, Some(port), "its port kept for a server still running");
        assert!(relaying.address_for(db.conn(), true, 1, &config, &log).1.is_empty(), "said once");
        // Off in its file, or the relay off: it reports on its own, said once
        std::fs::write(&config, "stats_server = \"off\"\n").unwrap();
        let (address, said) = relaying.address_for(db.conn(), true, 1, &config, &log);
        assert!(address.is_none() && said[0].3.contains("reports nowhere"));
        let (address, _) = relaying.address_for(db.conn(), false, 1, &config, &log);
        assert!(address.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_service_is_learned_from_the_log_only_where_the_file_leaves_it_to_the_program() {
        let dir = folder("learn");
        let (_rt, mut relaying, db) = wired(&dir);
        let config = dir.join("dedicated.toml");
        let services = LogEvent::StatsServices { url: "http://127.0.0.1:45700".into(), default: "http://stats.ibigs.us:8792".into() };
        std::fs::write(&config, "stats_server = \"http://203.0.113.9:8792\"\n").unwrap();
        assert!(relaying.log_said(db.conn(), 1, &services, &config).is_empty(), "a service the file names is read from the file");
        assert_eq!(plan::row(db.conn(), 1).unwrap().upstream, None);
        std::fs::write(&config, "stats_server = \"\"\n").unwrap();
        let said = relaying.log_said(db.conn(), 1, &services, &config);
        assert!(said[0].3.contains("from its next start (to http://stats.ibigs.us:8792)"), "{said:?}");
        let (address, _) = relaying.address_for(db.conn(), true, 1, &config, &dir.join("server.log"));
        assert!(address.is_some(), "relayed from its next start");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn signed_in_mid_game_a_spree_under_way_earns_no_spree_medal_until_its_player_dies_or_joins() {
        let dir = folder("medals");
        let (_rt, mut relaying, _db) = wired(&dir);
        let event = |value: serde_json::Value| value.as_object().cloned().unwrap();
        let earned = |relaying: &mut Relaying| relaying.take_earned().into_iter().flat_map(|e| e.medals).collect::<Vec<String>>();
        relaying.connection(1);
        let ids: Vec<String> = (0..12).map(|n| format!("{n:064x}")).collect();
        let players: Vec<serde_json::Value> = (0..12).map(|n| serde_json::json!({"engine_id": n, "id": ids[n], "name": format!("P{n}")})).collect();
        relaying.players(1, &serde_json::json!({"players": players}));
        // P0 was on a spree before the sign-in: five kills now are no Killing Spree
        for victim in 1..=5 {
            relaying.console_event(1, "kill", &event(serde_json::json!({"killer": 0, "victim": victim})), f64::from(victim) * 10.0);
        }
        assert!(earned(&mut relaying).is_empty());
        // P6 joins: known from the start
        relaying.console_event(1, "join", &event(serde_json::json!({"number": 6, "id": ids[6].to_uppercase()})), 100.0);
        for victim in 7..=11 {
            relaying.console_event(1, "kill", &event(serde_json::json!({"killer": 6, "victim": victim})), 100.0 + f64::from(victim) * 10.0);
        }
        assert_eq!(earned(&mut relaying), ["Killing Spree"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_relay_that_cant_listen_never_holds_the_server_up() {
        let dir = folder("held");
        let (_rt, mut relaying, db) = wired(&dir);
        let config = dir.join("dedicated.toml");
        std::fs::write(&config, "stats_server = \"https://stats.example\"\n").unwrap();
        let (address, said) = relaying.address_for(db.conn(), true, 1, &config, &dir.join("server.log"));
        assert!(address.is_none() && said[0].3.contains("https"), "{said:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
