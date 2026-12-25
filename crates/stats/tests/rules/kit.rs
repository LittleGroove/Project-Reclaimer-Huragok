//! What every stats test needs: the Python tests' reports (`tests/servers/test_stats.py`'s `report` and `player`), a
//! database with servers in it, and a fake stats service.

use std::sync::{Arc, Mutex};

use db::Db;
use db::rusqlite::{Connection, params};
use serde_json::{Value, json};
use stats::report::{Game, live_id, read_game};

pub const ALICE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
pub const BRAVO: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
pub const CHARLIE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
/// 2026-11-01, UTC.
pub const ENDED: i64 = 1_793_500_000;
/// The server most games are on (`servers.id`).
pub const SPR1: i64 = 1;
pub const SPR2: i64 = 2;

/// A database with two servers.
pub fn database() -> Db {
    let db = Db::open_in_memory().unwrap();
    db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (1, 'spr-1', 'A', 'SPR 1', 0)", []).unwrap();
    db.conn().execute("INSERT INTO servers (id, slug, folder, name, added) VALUES (2, 'spr-2', 'B', 'SPR 2', 0)", []).unwrap();
    db
}

/// One player's part, as a server reports it.
pub fn player(id: &str, name: &str, team: i64, place: i64, kills: i64) -> Value {
    json!({"id": id, "name": name, "team": team, "place": place, "score": kills, "kills": kills, "deaths": 1,
           "assists": 0, "betrayals": 0, "suicides": 0, "headshots": 0, "best_streak": kills, "time_played": 600,
           "quit": false})
}

/// A part with more in it.
pub fn with(mut part: Value, more: Value) -> Value {
    for (key, value) in more.as_object().unwrap() {
        part[key] = value.clone();
    }
    part
}

/// Alpha (Red) beats Bravo on Guardian, as a server reports it: test_stats.py's `report`.
pub fn alpha_beats_bravo() -> Vec<Value> {
    vec![
        with(
            player(ALICE, "Alpha", 0, 1, 12),
            json!({"medals": {"double_kill": 2, "killing_spree": 1},
                   "weapons": {"battle_rifle": {"kills": 10, "deaths": 0, "headshots": 7, "betrayals": 0, "suicides": 0},
                               "melee": {"kills": 2, "deaths": 1, "headshots": 0, "betrayals": 0, "suicides": 0}},
                   "versus": {BRAVO: {"kills": 12, "deaths": 1}}}),
        ),
        with(player(BRAVO, "Bravo", 1, 2, 1), json!({"versus": {ALICE: {"kills": 1, "deaths": 12}}})),
    ]
}

/// A game's report.
pub fn report(game_id: &str, team_game: bool, scores: Value, players: Vec<Value>, ended: i64) -> Value {
    json!({"protocol": 1, "game_id": game_id, "server_name": "SPR 1", "map": "guardian", "map_title": "Guardian",
           "variant": "Team Slayer", "mode": "Slayer", "team_game": team_game, "ranked": true,
           "started_at": ended - 600, "ended_at": ended, "team_scores": scores, "players": players})
}

/// The usual game: team Slayer, 50 to 41, Alpha beating Bravo.
pub fn usual(game_id: &str, ended: i64) -> Value {
    report(game_id, true, json!({"0": 50, "1": 41}), alpha_beats_bravo(), ended)
}

/// A report read as one going by.
pub fn read(report: &Value) -> Game {
    read_game(report, &live_id).expect("a game")
}

/// A game played: read and stored on SPR 1.
pub fn played(conn: &Connection, report: &Value) -> i64 {
    let game = read(report);
    let ended = game.ended;
    stats::store::store(conn, Some(SPR1), &game, ended).unwrap().expect("a new game")
}

/// The usual game with these players, ended then.
pub fn played_by(conn: &Connection, game_id: &str, players: Vec<Value>, ended: i64) {
    played(conn, &report(game_id, true, json!({"0": 50, "1": 41}), players, ended));
}

pub fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// (other's ID, month, kills, deaths) for a player.
pub fn versus_of(conn: &Connection, player_id: &str) -> Vec<(String, i64, i64, i64)> {
    let mut statement = conn
        .prepare(
            "SELECT them.player_id, v.month, v.kills, v.deaths FROM versus v JOIN players me ON me.id = v.player
             JOIN players them ON them.id = v.other WHERE me.player_id = ?1 ORDER BY v.month",
        )
        .unwrap();
    statement.query_map(params![player_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect()
}

/// A request a fake service received: (its first line, its headers in lower case, its body).
pub type Received = (String, Vec<(String, String)>, Vec<u8>);

/// The stats service, faked: answers every request with `status` and a receipt naming Alice, and keeps what came.
pub struct FakeService {
    pub port: u16,
    pub received: Arc<Mutex<Vec<Received>>>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeService {
    /// Listening on a free port (never 49170-49199).
    pub async fn start(status: u16) -> FakeService {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received: Arc<Mutex<Vec<Received>>> = Arc::default();
        let kept = Arc::clone(&received);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { continue };
                let kept = Arc::clone(&kept);
                tokio::spawn(async move { serve(stream, kept, status).await });
            }
        });
        FakeService { port, received, task }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }
}

impl Drop for FakeService {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(mut stream: tokio::net::TcpStream, kept: Arc<Mutex<Vec<Received>>>, code: u16) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let read = stream.read(&mut chunk).await.unwrap_or(0);
        if read == 0 {
            return;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    let length: usize = headers.iter().find(|(n, _)| n == "content-length").map_or(0, |(_, v)| v.parse().unwrap_or(0));
    let mut body = buffer[head_end..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    kept.lock().unwrap().push((first, headers, body));
    let answer = json!({"players": [{"id": ALICE, "name": "Alpha", "rank": 8, "title": "Sergeant", "grade": 2}]}).to_string();
    let reason = if code < 300 { "Created" } else { "Refused" };
    let out = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
    let _ = stream.write_all(out.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// A request as a server makes one: (status, body) of the answer.
pub async fn send(port: u16, method: &str, path: &str, body: &[u8], extra: &str) -> (u16, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nX-Signature: sig==\r\n{extra}Content-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let text = String::from_utf8_lossy(&answer).to_string();
    let status: u16 = text.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n").map_or(answer.len(), |at| at + 4);
    (status, answer[at..].to_vec())
}
