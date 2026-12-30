//! What the console says, as Huragok knows it (D31's guard for RCON): the sign-in's answer, the messages, the event
//! kinds and the fields of the events and replies Huragok has seen on a real server. Anything else is
//! [`surfaces::Unexpected`], said through [`crate::Notice::Unexpected`]: the reader carries on, marks itself
//! unverified, and a warning says it needs an update. Each table says where it was seen.
//!
//! Seen on Project Reclaimer 0.10.12, 2 December 2026, and 0.10.15, 23 December 2026 (`design/surface-guards.md`): a
//! server of its own, a headless player joining it, and every command below sent and answered; on 0.10.15, combat
//! bots playing too, whose kills are the `kill` events seen. Kinds the `RCON.md`s name but no real server here could
//! show (a player's chat or private command, a panel's press) are known by their kind only: their fields aren't checked
//! until they're seen. A poll and a `reclaimer-bot`'s coming and going were seen on 0.10.15 (29 December 2026).

use serde_json::{Map, Value};
use surfaces::{Fields, Reader, Unexpected, Version};

/// The console reader: its sign-in, replies and events.
pub static READER: Reader = Reader {
    id: "rcon",
    name: "console reader",
    reads: "the console's sign-in, replies and events (RCON)",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// The sign-in's answer, signed in or refused (wrong password, a lockout, every spot taken).
pub const SIGN_IN: Fields = Fields { place: "the sign-in's answer", known: &["type", "ok", "protocol", "server", "version", "error", "full"] };

/// How 0.10.12 begins a refused sign-in's words, for a wrong password.
pub const WRONG_PASSWORD: &str = "Sign in first";
/// How 0.10.12 begins them once this address is locked out (5 wrong passwords): "Too many wrong passwords from this
/// address: try again later." (no minutes).
pub const LOCKED_OUT: &str = "Too many wrong passwords from this address";

/// A reply.
pub const REPLY: Fields = Fields { place: "a reply", known: &["type", "id", "ok", "text", "data"] };

/// The message to a tool that fell more than 256 events behind: `{"type": "lagged", "missed": 1274}`.
pub const LAGGED: Fields = Fields { place: "the lagged message", known: &["type", "missed"] };

/// The console's own error, for a message it can't take: `{"type": "error", "text": "Not a command: …"}`.
pub const ERROR: Fields = Fields { place: "the console's error message", known: &["type", "text"] };

/// Every message type: the sign-in's answer, replies, events, a tool fallen behind, the console's own error.
pub const MESSAGES: [&str; 5] = ["auth", "reply", "event", "lagged", "error"];

/// Every event kind 0.10.12 sends (and 0.10.15, whose `RCON.md` lists the same): its `RCON.md`'s list, and two that
/// list leaves out: `kill`, which the live servers send (the kill feed: the Python version's from 0.10.0 on, `killer`,
/// `victim` and `report`; 0.10.14 added `weapon`, seen on 0.10.15), and `cheat`, the anti-cheat's report, seen on a
/// real 0.10.12 server on 3 December 2026 (E6, `design/findings.md`: its own report of game data a normal game never
/// sends, as its test hook `RECLAIMER_TEST_CHEAT_REPORT` makes one). No `medal`. The ones seen here have their fields
/// below.
pub const EVENTS: [&str; 31] = [
    "chat", "join", "leave", "refused", "kick", "ban", "unban", "pardon", "admin_added", "admin_removed", "role_added",
    "role_removed", "mute", "unmute", "vote", "vote_gate", "poll", "panel_press", "command", "staff", "queue",
    "bot_join", "bot_leave", "control", "phase", "server_phase", "saved", "save_failed", "state_restored", "kill",
    "cheat",
];

/// Every event has these.
const EVERY_EVENT: [&str; 3] = ["type", "event", "time"];

/// An event's own fields, for the kinds seen on a real server (with [`EVERY_EVENT`]'s): `None` for a kind whose fields
/// weren't seen here. `by_id` is in every moderation event's: 0.10.12's `RCON.md` says it comes "when known".
pub fn event_fields(kind: &str, data: &Map<String, Value>) -> Option<&'static [&'static str]> {
    Some(match kind {
        "join" => &["admin", "id", "ip", "number", "name"],
        "leave" => &["id", "name", "number"],
        // the server's own lines (with `color` for one said in a colour, `say --color`: 0.10.15, research R7); a
        // player's chat wasn't seen here
        "chat" if data.get("channel").and_then(Value::as_str) == Some("server") => &["channel", "color", "text"],
        "kick" => &["by", "by_id", "id", "name", "reason", "seconds"],
        "ban" => &["by", "by_id", "expires", "id", "name", "reason"],
        "unban" => &["by", "by_id", "target", "name"],
        "pardon" => &["by", "by_id", "name", "target"],
        "mute" => &["by", "by_id", "expires", "id", "kind", "name", "reason", "shadow"],
        "unmute" => &["by", "by_id", "id", "name"],
        "admin_added" | "admin_removed" => &["by", "by_id", "id", "name"],
        "role_added" | "role_removed" => &["by", "by_id", "id", "role", "name"],
        "vote" => &["caller", "state", "subject"],
        // `by` for `joins`, `waiting` for `launch_watchdog` (0.10.15, research R13 and R12)
        "control" => &["action", "by", "ok", "text", "deal", "stage", "moved", "sizes", "waiting"],
        // A player's call held at the vote gate (0.10.15, research R10): `caller` and `target` as `{id, name}`
        "vote_gate" => &["call", "caller", "kind", "target"],
        // A poll opened, cancelled or decided (0.10.15, research R5): `winner` and `command` once decided
        "poll" => &["answers", "by", "command", "id", "question", "state", "winner"],
        // A `reclaimer-bot` came or went (0.10.15, 29 December 2026, a real bot: `design/event-rules-bots-panels.md` Q3):
        // `reason` only when the server removed it (`kick`, `ban`, or the words about its role)
        "bot_join" => &["id", "name"],
        "bot_leave" => &["id", "name", "reason"],
        "phase" => &["map", "mode", "phase"],
        "server_phase" => &["phase", "since"],
        "saved" | "save_failed" => &["by", "by_id", "kind", "result"],
        "refused" => &["id", "ip", "name", "reason"],
        // The anti-cheat's report (E6, 3 December 2026): `action` what it did ("blocked"), `category`
        // ("invalid_game_data"), `detail` in words
        "cheat" => &["action", "category", "detail", "id", "name"],
        // A kill, as 0.10.15 gave its combat bots' (23 December 2026): engine numbers as text, the report byte, and
        // since 0.10.14 `weapon`, the weapon's tag path (`objects\weapons\rifle\assault_rifle\assault_rifle`), left
        // out when there's none (a fall)
        "kill" => &["killer", "victim", "report", "weapon"],
        _ => return None,
    })
}

/// The actions of `control` events: `RCON.md` 0.10.15's list, `weight` (which it leaves out, seen on 0.10.15 in
/// research R13) and `start_again` (the launch watchdog's, seen there too).
pub const CONTROL_ACTIONS: [&str; 11] =
    ["load", "playlist_vote", "reload", "reload_applied", "queue", "joins", "devs_as_vip", "teams", "launch_watchdog", "weight", "start_again"];

/// The words of `phase` events and the `status` reply's `phase`.
pub const PHASES: [&str; 3] = ["no_game", "playing", "finished"];
/// The words of `server_phase` events and the `status` reply's `server_phase` (status.json's `phase`). `voting` is a
/// playlist server's ballot before each game (0.10.12, 3 December 2026: E1 had checked a server with no playlist).
pub const SERVER_PHASES: [&str; 6] = ["lobby", "voting", "countdown", "loading", "in_game", "post_game"];
/// The `status` reply's `state` (status.json's too).
pub const STATES: [&str; 6] = ["lobby", "voting", "countdown", "loading", "playing", "post-game"];

/// The `status` reply's data (`map_unchecked` from 0.10.13: whether the map couldn't be checked for pass-through
/// objects).
pub const STATUS: Fields = Fields {
    place: "the status reply",
    known: &[
        "address", "anti_cheat", "anti_cheat_active", "anti_cheat_hits", "anti_cheat_hits_rejoin", "block_vpn", "bots",
        "hidden", "map", "map_unchecked", "max_ping", "max_players", "memory", "mode", "name", "next", "next_games",
        "password_required",
        "phase", "phase_since", "players", "players_listed", "playlist_vote", "queue_mode", "server_phase", "state",
        "team_scores", "teams", "text_chat", "voice", "vote", "votes", "weights",
    ],
};

/// The `status` reply's `teams`: the server's own team settings (`[teams]`, each server's over `[defaults.teams]`), as
/// 0.10.12 gave them on 3 December 2026 (E7, `design/team-balance.md`; `announce` is never in it).
pub const TEAMS: Fields = Fields {
    place: "the status reply's teams",
    known: &["auto", "joiners_to_smaller_team", "keep_parties", "lobby_votes", "round_balance", "round_votes", "skill"],
};
/// The words of `teams`' `auto`: the deal before each team game.
pub const DEALS: [&str; 3] = ["off", "shuffle", "balance"];

/// The `status` reply's `playlist_vote`: a playlist server's ballot under way (null otherwise), as 0.10.12 gave it on
/// 3 December 2026 (E8, `design/health-and-stats.md`): read for what plays (D30).
pub const BALLOT: Fields =
    Fields { place: "the status reply's playlist_vote", known: &["none", "options", "playlist", "round", "seconds_left"] };
/// One of the ballot's games.
pub const BALLOT_OPTION: Fields = Fields { place: "a game on the status reply's ballot", known: &["choice", "votes"] };
/// The `status` reply's `next`, a game a console's `load` or `map` picked: its words, as a ballot game's.
pub const NEXT: Fields = Fields { place: "the status reply's next", known: &["base_map", "game", "map", "mode"] };
/// A ballot game's own words.
pub const BALLOT_CHOICE: Fields =
    Fields { place: "a ballot game's choice in the status reply", known: &["base_map", "game", "map", "mode"] };

/// The `players` reply's data.
pub const PLAYERS: Fields =
    Fields { place: "the players reply", known: &["bots", "count", "max_players", "players", "scores", "team_scores"] };

/// One player in the `players` reply (`position` from 0.10.13: `[x, y, z]`, null without a body).
pub const PLAYER: Fields = Fields {
    place: "a player in the players reply",
    known: &[
        "admin", "alive", "assists", "betrayals", "clan_tag", "deaths", "device", "engine_id", "guest_players", "guests",
        "health", "id", "ip", "kills", "muted", "name", "number", "position", "score", "seconds_since_last_death",
        "service_tag", "shields", "suicides", "team",
    ],
};

/// The `health` reply's data (status.json's `health` too). 0.10.13 added where the frame's time goes and what the game
/// holds (`frame_area_p50_ms`, `frame_area_p99_ms`, `frame_area_share_percent`, `frame_part_ms`,
/// `game_thread_cpu_percent`, `objects`, `projectiles`, `ai_actors` and each one's `_most`), seen on 0.10.15.
pub const HEALTH: Fields = Fields {
    place: "the health reply",
    known: &[
        "ai_actors", "ai_actors_most", "download_bytes_per_second", "effective", "falling_behind", "frame_area_ms",
        "frame_area_p50_ms", "frame_area_p99_ms", "frame_area_share_percent", "frame_ms_max", "frame_ms_p50",
        "frame_ms_p99", "frame_part_ms", "frame_rate", "frames_played_0_ticks_percent", "frames_played_1_tick_percent",
        "frames_played_2_plus_ticks_percent", "game_thread_cpu_percent", "game_tick_rate", "max_players", "memory_mb",
        "objects", "objects_most", "phase", "players", "projectiles", "projectiles_most", "seconds_behind_last_minute",
        "tick_ms_max", "tick_ms_p50", "tick_ms_p99", "ticks_per_second", "upload_bytes_per_second", "uptime_seconds",
        "version",
    ],
};

/// The other replies whose data Huragok reads, by their command word: their top-level fields.
fn reply_fields(command: &str, args: &[&str]) -> Option<Fields> {
    let first = args.first().copied().unwrap_or("");
    Some(match (command, first) {
        ("status", _) => STATUS,
        ("players" | "list", _) => PLAYERS,
        ("health", _) => HEALTH,
        ("bans", _) => Fields { place: "the bans reply", known: &["players", "ips", "devices"] },
        ("admin" | "admins" | "immune", "" | "list") => Fields { place: "the admin list", known: &["added", "configured"] },
        ("role", "" | "list") => Fields { place: "the role list", known: &["devs_as_vip", "groups", "roles"] },
        ("vote", _) => Fields { place: "the vote reply", known: &["playlist", "subjects", "vote"] },
        ("queue", "" | "list") => Fields { place: "the queue reply", known: &["queue", "queue_mode"] },
        ("nextmap", "") => Fields { place: "the nextmap reply", known: &["next", "queue", "rotation"] },
        // With a state saved it says which: `build`, `by`, `forge`, `game`, `saved_at`, `settings` (0.10.12 and 0.10.15,
        // 23 December 2026; E1 had asked with none saved)
        ("state", "") => Fields {
            place: "the state reply",
            known: &["build", "by", "forge", "game", "restore_state", "saved", "saved_at", "settings"],
        },
        // The VPN block (P12-P14), as 0.10.12 answered on 3 December 2026 (`design/moderation-additions.md`)
        ("vpn", "") => VPN,
        ("vpn", _) => Fields { place: "the vpn reply for an address", known: &["address", "allowed", "list", "listed", "local", "refused"] },
        _ => return None,
    })
}

/// The `vpn` reply's data: the block, its allowances and its lists (`lists` is null until one is fetched).
pub const VPN: Fields = Fields { place: "the vpn reply", known: &["allowed", "block_vpn", "fail_closed", "lists", "ranges"] };
/// An allowance in the `vpn` reply's `allowed` (`allowed_by_id` when the giver is known, as `RCON.md` says of the lists).
pub const VPN_ALLOWED: Fields =
    Fields { place: "an allowance in the vpn reply", known: &["allowed_at", "allowed_by", "allowed_by_id", "note", "target"] };
/// The `vpn` reply's `lists`, once one is fetched.
pub const VPN_LISTS: Fields = Fields { place: "the vpn reply's lists", known: &["memory", "ranges", "refreshed_at", "sources", "table"] };
/// A list in the `vpn` reply's `lists.sources` (`fetched_at` missing, and `problem` there, for one never fetched).
pub const VPN_SOURCE: Fields = Fields { place: "a list in the vpn reply", known: &["asns", "fetched_at", "list", "problem", "ranges"] };
/// The ASN table in the `vpn` reply's `lists.table` (left out when no list names networks).
pub const VPN_TABLE: Fields =
    Fields { place: "the ASN table in the vpn reply", known: &["announced", "asns", "blocks", "fetched_at", "rows", "table"] };

/// A ban in the `bans` reply's `players`.
pub const BANNED: Fields = Fields {
    place: "a ban in the bans reply",
    known: &["banned_by", "banned_by_id", "expires", "id", "meta", "name", "reason", "ip", "group", "banned_at"],
};

fn keys(object: &Map<String, Value>) -> impl Iterator<Item = &str> {
    object.keys().map(String::as_str)
}

/// The sign-in's answer, against what's known: its fields, its protocol, and a refusal's words, which tell a wrong
/// password from a lockout (a full console says so by `full`, whatever its words).
pub fn check_sign_in(answer: &Value) -> Vec<Unexpected> {
    let Value::Object(fields) = answer else { return vec![Unexpected::shape("the sign-in's answer isn't a JSON object")] };
    let mut found = SIGN_IN.check(keys(fields));
    match fields.get("protocol") {
        None | Some(Value::Null) => {}
        Some(protocol) if protocol.as_i64() == Some(crate::PROTOCOL) => {}
        Some(other) => found.push(Unexpected::kind("console protocol", &other.to_string())),
    }
    let refused = fields.get("ok").and_then(Value::as_bool) != Some(true);
    let full = fields.get("full").and_then(Value::as_bool) == Some(true);
    if refused && !full {
        let said = fields.get("error").and_then(Value::as_str).unwrap_or("");
        if !said.starts_with(WRONG_PASSWORD) && !said.starts_with(LOCKED_OUT) {
            let start = said.split_whitespace().take(5).collect::<Vec<_>>().join(" ");
            found.push(Unexpected::kind("sign-in refusal", if start.is_empty() { "(no words)" } else { &start }));
        }
    }
    found
}

/// A `lagged` or `error` message (its whole text), against the fields 0.10.12 gives them.
pub fn check_note(raw: &str) -> Vec<Unexpected> {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    match fields.get("type").and_then(Value::as_str) {
        Some("lagged") => LAGGED.check(keys(&fields)),
        Some("error") => ERROR.check(keys(&fields)),
        _ => Vec::new(),
    }
}

/// A message's type, against what's known: `Some` for one it doesn't know.
pub fn check_message(message: &Value) -> Option<Unexpected> {
    let kind = message.get("type").and_then(Value::as_str).unwrap_or("");
    (!MESSAGES.contains(&kind)).then(|| Unexpected::kind("message type", if kind.is_empty() { "(none)" } else { kind }))
}

fn word(found: &mut Vec<Unexpected>, data: &Map<String, Value>, field: &str, words: &[&str], what: &str) {
    if let Some(said) = data.get(field).and_then(Value::as_str)
        && !said.is_empty()
        && !words.contains(&said)
    {
        found.push(Unexpected::kind(what, said));
    }
}

/// An event (its kind and its fields, the type, kind and time taken off), against what's known.
pub fn check_event(kind: &str, data: &Map<String, Value>) -> Vec<Unexpected> {
    if !EVENTS.contains(&kind) {
        return vec![Unexpected::kind("event", kind)];
    }
    let mut found = Vec::new();
    if let Some(own) = event_fields(kind, data) {
        let place = format!("a {kind} event");
        found.extend(
            keys(data)
                .filter(|key| !own.contains(key) && !EVERY_EVENT.contains(key))
                .map(|key| Unexpected::field(&place, key)),
        );
    }
    match kind {
        "phase" => word(&mut found, data, "phase", &PHASES, "phase word"),
        "server_phase" => word(&mut found, data, "phase", &SERVER_PHASES, "server phase word"),
        "control" => word(&mut found, data, "action", &CONTROL_ACTIONS, "control action"),
        "kill" if data.get("weapon").is_some_and(|v| !v.is_string() && !v.is_null()) => {
            found.push(Unexpected::shape("a kill event's weapon isn't words"));
        }
        _ => {}
    }
    found
}

/// A reply to `command` with `args`, against what's known: its own fields, and its data's for the replies Huragok
/// reads.
pub fn check_reply(command: &str, args: &[&str], reply: &Value) -> Vec<Unexpected> {
    let Value::Object(fields) = reply else { return vec![Unexpected::shape("a reply isn't a JSON object")] };
    let mut found = REPLY.check(keys(fields));
    if fields.get("ok").and_then(Value::as_bool) != Some(true) {
        return found;
    }
    let (command, args) = split_whole(command, args);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(known) = reply_fields(&command, &args) else { return found };
    match fields.get("data") {
        Some(Value::Object(data)) => {
            found.extend(known.check(keys(data)));
            found.extend(inner(&command, data));
        }
        // `mutes` and the like answer in words only; data Huragok reads is always an object
        None | Some(Value::Null) => {}
        Some(_) => found.push(Unexpected::shape(format!("{}'s data isn't a JSON object", known.place))),
    }
    found
}

/// What the `status` reply says of what plays, in the shapes Huragok reads it (D30, read only): the next game (`next`,
/// null, or the game a console's `load` or `map` picked as an object of [`BALLOT_CHOICE`]'s fields, as 0.10.12 and
/// 0.10.15 gave it on 23 December 2026; words are read too; `next_games`, words), the players' vote under way (`vote`,
/// words or null), the team scores (`team_scores`, each team's name and a number) and a playlist's ballot
/// (`playlist_vote`, null or [`BALLOT`]).
fn play_shapes(data: &Map<String, Value>) -> Vec<Unexpected> {
    let mut found = Vec::new();
    match data.get("next") {
        None | Some(Value::Null | Value::String(_)) => {}
        Some(Value::Object(next)) => found.extend(NEXT.check(keys(next))),
        Some(_) => found.push(Unexpected::shape("the status reply's next isn't a game")),
    }
    if data.get("vote").is_some_and(|v| !v.is_string() && !v.is_null()) {
        found.push(Unexpected::shape("the status reply's vote isn't words"));
    }
    match data.get("next_games") {
        None | Some(Value::Null) => {}
        Some(Value::Array(games)) if games.iter().all(Value::is_string) => {}
        Some(_) => found.push(Unexpected::shape("the status reply's next_games isn't a list of words")),
    }
    match data.get("team_scores") {
        None | Some(Value::Null) => {}
        Some(Value::Object(scores)) if scores.values().all(Value::is_number) => {}
        Some(_) => found.push(Unexpected::shape("the status reply's team_scores isn't each team's number")),
    }
    match data.get("playlist_vote") {
        None | Some(Value::Null) => {}
        Some(Value::Object(ballot)) => {
            found.extend(BALLOT.check(keys(ballot)));
            match ballot.get("options") {
                None | Some(Value::Null) => {}
                Some(Value::Array(options)) => {
                    for option in options {
                        let Value::Object(option) = option else {
                            found.push(Unexpected::shape("a game on the status reply's ballot isn't a JSON object"));
                            continue;
                        };
                        found.extend(BALLOT_OPTION.check(keys(option)));
                        if let Some(Value::Object(choice)) = option.get("choice") {
                            found.extend(BALLOT_CHOICE.check(keys(choice)));
                        }
                    }
                }
                Some(_) => found.push(Unexpected::shape("the status reply's ballot games aren't a list")),
            }
        }
        Some(_) => found.push(Unexpected::shape("the status reply's playlist_vote isn't a JSON object")),
    }
    found
}

/// A command given whole (`"command": "role list"`, as `RCON.md`'s example) is its first word and the rest.
fn split_whole(command: &str, args: &[&str]) -> (String, Vec<String>) {
    let mut words = command.split_whitespace();
    let first = words.next().unwrap_or("").to_lowercase();
    let rest: Vec<String> = words.map(str::to_string).chain(args.iter().map(|a| a.to_string())).collect();
    (first, rest)
}

fn inner(command: &str, data: &Map<String, Value>) -> Vec<Unexpected> {
    let mut found = Vec::new();
    match command {
        "status" => {
            word(&mut found, data, "phase", &PHASES, "phase word in the status reply");
            word(&mut found, data, "server_phase", &SERVER_PHASES, "server phase word in the status reply");
            word(&mut found, data, "state", &STATES, "state in the status reply");
            found.extend(play_shapes(data));
            match data.get("teams") {
                Some(Value::Object(teams)) => {
                    found.extend(TEAMS.check(keys(teams)));
                    word(&mut found, teams, "auto", &DEALS, "automatic deal in the status reply's teams");
                    if teams.get("round_balance").is_some_and(|v| !v.is_boolean()) {
                        found.push(Unexpected::shape("the status reply's teams' round_balance isn't true or false"));
                    }
                }
                None | Some(Value::Null) => {}
                Some(_) => found.push(Unexpected::shape("the status reply's teams isn't a JSON object")),
            }
        }
        "players" | "list" => match data.get("players") {
            Some(Value::Array(players)) => {
                for player in players {
                    match player {
                        Value::Object(player) => {
                            found.extend(PLAYER.check(keys(player)));
                            // Team balance's dead players first: true in a game, null outside one (0.10.12)
                            if player.get("alive").is_some_and(|v| !v.is_boolean() && !v.is_null()) {
                                found.push(Unexpected::shape("a player's alive in the players reply isn't true, false or null"));
                            }
                        }
                        _ => found.push(Unexpected::shape("a player in the players reply isn't a JSON object")),
                    }
                }
            }
            None | Some(Value::Null) => {}
            Some(_) => found.push(Unexpected::shape("the players reply's players isn't a list")),
        },
        "health" => {
            // What the watchdog and the window read of it (P27): figures, and whether it's falling behind
            for key in [
                "frame_rate", "frame_ms_p50", "frame_ms_p99", "frame_ms_max", "seconds_behind_last_minute",
                "upload_bytes_per_second", "download_bytes_per_second", "memory_mb", "players",
            ] {
                if data.get(key).is_some_and(|v| !v.is_number() && !v.is_null()) {
                    found.push(Unexpected::shape(format!("the health reply's {key} isn't a number")));
                }
            }
            if data.get("falling_behind").is_some_and(|v| !v.is_boolean() && !v.is_null()) {
                found.push(Unexpected::shape("the health reply's falling_behind isn't true or false"));
            }
        }
        "bans" => {
            if let Some(Value::Array(bans)) = data.get("players") {
                for ban in bans.iter().filter_map(Value::as_object) {
                    found.extend(BANNED.check(keys(ban)));
                }
            }
        }
        "vpn" if data.contains_key("block_vpn") => {
            if let Some(Value::Array(allowed)) = data.get("allowed") {
                for entry in allowed.iter().filter_map(Value::as_object) {
                    found.extend(VPN_ALLOWED.check(keys(entry)));
                }
            }
            if let Some(Value::Object(lists)) = data.get("lists") {
                found.extend(VPN_LISTS.check(keys(lists)));
                if let Some(Value::Array(sources)) = lists.get("sources") {
                    for source in sources.iter().filter_map(Value::as_object) {
                        found.extend(VPN_SOURCE.check(keys(source)));
                    }
                }
                if let Some(Value::Object(table)) = lists.get("table") {
                    found.extend(VPN_TABLE.check(keys(table)));
                }
            }
        }
        _ => {}
    }
    found.sort();
    found.dedup();
    found
}
