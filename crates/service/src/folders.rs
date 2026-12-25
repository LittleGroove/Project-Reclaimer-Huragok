//! Finding the servers (the Python version's `core/serverfolders.py` and `serverenv.py`): one folder each in the
//! servers folder, the folder `dedicated init` makes, with every enabled `[[server]]` block in its `dedicated.toml`.
//! Folders starting with `.` or `_` are never servers (set aside, or being made). A folder whose file can't be read
//! is left out alone, with why ([`Problem`]); every other server is looked after. Names, slugs and ports are checked
//! across every folder.
//!
//! Each server is read as the program runs it: a `RECLAIMER_DEDICATED_` variable set where Huragok runs wins over the
//! file (the program reads them after the file), so its data folder is where the program writes. Huragok reads the
//! file only; it never writes into a server's folder (hands-off).
//!
//! **Guarded (D31):** [`CONFIG_READER`] knows every key 0.10.12 and 0.10.15 take in each table it reads ([`KEYS`], the
//! programs' own lists: each refuses a file with any other, naming the ones it takes). A key it doesn't know is
//! [`Found::unexpected`]: the server is read as ever, and the warnings say the reader needs an update.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use surfaces::{Fields, Reader, Unexpected, Version};
use toml::{Table, Value};

/// The dedicated.toml reader.
pub static CONFIG_READER: Reader = Reader {
    id: "dedicated.toml",
    name: "dedicated.toml reader",
    reads: "each server folder's dedicated.toml",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// The keys 0.10.12 and 0.10.15 take, table by table, as their own refusal of a key they don't know names them
/// (`dedicated check`, 2 December 2026 and 23 December 2026: "unknown field `x`, expected one of …"). Every key either
/// takes: 0.10.13 added `stats_outbox`, `stats_outbox_files`, `stats_outbox_days`, the `[logs]` table, `older_tools`
/// under `[rcon]` and, for each server, `flashlight`, `required_customization`, `cross_project_play`,
/// `cross_project_kinds`, `vote_choices` and `vote_veto`; 0.10.15's lists no longer name `one_team_ends_scripted_games`,
/// `no_vanilla_characters`, `other_game_characters`, `reach_characters`, `halo3_objects` or `forge_primitives` (its notes:
/// a file that still names the old character switches or `halo3_objects` loads, with a line in its log), which a file
/// written for 0.10.12 may still hold. A table not here (`[diagnostics]`, `[defaults.teams]`, a server's own
/// `[server.campaign]`) isn't looked into.
pub const KEYS: [(&str, Fields); 9] = [
    ("", Fields {
        place: "dedicated.toml",
        known: &[
            "game", "content", "data", "bans", "public_address", "bind_address", "host_name", "admins", "vote_kick_immune",
            "moderators", "roles", "upnp", "auto_reload", "auto_update", "stats_server", "official_stats_server",
            "social_key", "stats_copies", "stats_outbox", "stats_outbox_files", "stats_outbox_days", "film_receivers",
            "film_upload_kbps", "master", "rcon", "diagnostics", "logs", "workshop", "vpn", "defaults", "server",
        ],
    }),
    ("defaults", Fields { place: "dedicated.toml [defaults]", known: SERVER_KEYS_SHARED }),
    ("server", Fields { place: "dedicated.toml [[server]]", known: SERVER_KEYS }),
    ("rcon", Fields { place: "dedicated.toml [rcon]", known: &["password", "address", "older_tools"] }),
    ("logs", Fields {
        place: "dedicated.toml [logs]",
        known: &["link_lines_per_minute", "debug_lines", "file_mb", "total_mb", "line_times"],
    }),
    ("master", Fields { place: "dedicated.toml [master]", known: &["enabled", "port", "peers", "origin"] }),
    ("workshop", Fields {
        place: "dedicated.toml [workshop]",
        known: &["items", "provisioner", "steamcmd", "username", "update_check_minutes", "mcc"],
    }),
    ("vpn", Fields { place: "dedicated.toml [vpn]", known: &["lists", "asns", "asn_table", "fail_closed"] }),
    ("roles", Fields { place: "a dedicated.toml [roles.<name>]", known: &["title", "rank", "can", "players", "playtime_minutes", "icon"] }),
];

/// `[defaults]`' keys: what every server shares.
const SERVER_KEYS_SHARED: &[&str] = &[
    "hidden", "report_games", "password", "max_players", "min_players", "post_game_seconds", "start_countdown_seconds",
    "playlist", "playlists", "variant", "map", "game", "share_mods", "share_rate", "coop_network", "network_model",
    "encode_once", "channel_threads", "node_threads", "voice", "voice_global", "voice_team", "voice_proximity",
    "voice_team_only", "voice_proximity_only", "voice_quality", "text_chat", "chat_log", "direct_messages",
    "film_recording", "film_keep", "film_max_mb", "votes", "welcome", "friendly_fire", "stock_map_defaults",
    "round_outlasts_leavers", "one_team_ends_scripted_games", "flashlight", "team_changing", "camera", "vehicle_camera",
    "force_model",
    "anti_cheat", "anti_cheat_hits", "block_vpn", "max_ping", "failover", "failover_in_game", "load_timeout",
    "campaign_skip_vote_percent", "trust_player_games", "draw_frames", "map_hud", "tick_rate", "customization",
    "required_customization", "require_customization", "no_vanilla_characters", "odst_objects", "reach_objects",
    "halo1_objects", "halo2_objects",
    "halo3_objects", "other_game_characters", "sandbox", "reach_characters", "start_rule", "start_wait_seconds",
    "start_at_limit", "spawn_hold_seconds", "forge_mods", "forge_primitives", "forge_scenery", "forge_scenery_all",
    "moderator_ban_minutes", "devs_as_vip", "allow_bots", "rejoin_stalled_joins", "combat_bots", "bot_pilots",
    "forge_edit", "restore_state", "forge_autosave_minutes", "forge_autosave_keep", "kick_blocks",
    "anti_cheat_hits_rejoin", "cross_project_play", "cross_project_kinds", "server_message_color", "queue_mode",
    "vote_choices", "vote_veto", "weights", "launch_timeout", "joins", "join_gates", "queue_max", "vip_queue_max",
    "vip_priority", "queue_starve_after", "queue_max_wait", "voice_mute", "announce", "command_echo", "teams",
];

/// A `[[server]]` block's keys: `[defaults]`' and its own.
const SERVER_KEYS: &[&str] = &[
    "name", "port", "enabled", "playlist", "playlists", "variant", "map", "game", "base_map", "hidden", "report_games",
    "password", "max_players", "min_players", "post_game_seconds", "start_countdown_seconds", "host_name", "admins",
    "rcon_port", "rcon_password", "share_mods", "share_rate", "coop_network", "network_model", "encode_once",
    "channel_threads", "node_threads", "voice", "voice_global", "voice_team", "voice_proximity", "voice_team_only",
    "voice_proximity_only", "voice_quality", "text_chat", "chat_log", "direct_messages", "film_recording", "film_keep",
    "film_max_mb", "votes", "welcome", "friendly_fire", "stock_map_defaults", "round_outlasts_leavers",
    "one_team_ends_scripted_games", "flashlight", "team_changing", "camera", "vehicle_camera", "force_model", "anti_cheat",
    "anti_cheat_hits", "block_vpn", "max_ping", "failover", "failover_in_game", "load_timeout",
    "campaign_skip_vote_percent", "trust_player_games", "draw_frames", "map_hud", "tick_rate", "customization",
    "required_customization", "require_customization", "no_vanilla_characters", "other_game_characters", "sandbox",
    "reach_characters",
    "start_rule", "start_wait_seconds", "start_at_limit", "spawn_hold_seconds", "odst_objects", "reach_objects",
    "halo1_objects", "halo2_objects", "halo3_objects", "forge_mods", "forge_primitives", "forge_scenery",
    "forge_scenery_all", "vote_kick_immune", "moderators", "roles", "moderator_ban_minutes", "devs_as_vip", "allow_bots",
    "rejoin_stalled_joins", "combat_bots", "bot_pilots", "forge_edit", "restore_state", "forge_autosave_minutes",
    "forge_autosave_keep", "kick_blocks", "anti_cheat_hits_rejoin", "cross_project_play", "cross_project_kinds",
    "server_message_color", "queue_mode", "vote_choices", "vote_veto", "weights", "launch_timeout", "joins",
    "join_gates", "queue_max", "vip_queue_max", "vip_priority", "queue_starve_after", "queue_max_wait", "voice_mute",
    "announce", "command_echo", "metrics_http", "campaign", "odst", "reach", "teams",
];

/// The keys of a dedicated.toml, as one server's block reads it, that [`CONFIG_READER`] doesn't know: the file's own
/// tables and this block.
pub fn unknown_keys(top: &Table, block: &Table) -> Vec<Unexpected> {
    fn names(table: &Table) -> Vec<&str> {
        table.keys().map(String::as_str).collect()
    }
    let mut found = Vec::new();
    for (table, fields) in &KEYS {
        match *table {
            "" => found.extend(fields.check(names(top))),
            "server" => found.extend(fields.check(names(block))),
            "roles" => {
                for role in top.get("roles").and_then(Value::as_table).into_iter().flat_map(|roles| roles.values()) {
                    if let Value::Table(role) = role {
                        found.extend(fields.check(names(role)));
                    }
                }
            }
            name => {
                if let Some(Value::Table(own)) = top.get(name) {
                    found.extend(fields.check(names(own)));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The file a server folder holds.
pub const CONFIG: &str = "dedicated.toml";
/// The program's file on Windows, and the name a Windows program has everywhere.
pub const EXECUTABLE: &str = "project-reclaimer.exe";
/// The program's own file on Linux and macOS (0.10 on: a program of its own, no wine).
pub const NATIVE: &str = "project-reclaimer";
/// Where to get the program.
pub const RELEASES: &str = "https://github.com/ProjectReclaimer/project-reclaimer-releases/releases/latest";
/// The variable prefix the program reads over its file.
pub const PREFIX: &str = "RECLAIMER_DEDICATED_";

/// A server folder (or one server in it) left out until it's fixed; every other server runs as usual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The folder (`None`: not one folder's).
    pub folder: Option<PathBuf>,
    /// What's wrong, and what happens meanwhile.
    pub text: String,
}

/// One enabled `[[server]]` block, as the program runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its name (unique across the servers folder, any case).
    pub name: String,
    /// Its name as its files are named: `lz-test-server`.
    pub slug: String,
    /// Its server folder (plain: absolute, as one string).
    pub folder: PathBuf,
    /// Its `dedicated.toml`'s name in that folder.
    pub config_file: String,
    /// Its block's place among the file's `[[server]]` blocks, from 1.
    pub block: usize,
    /// How many enabled servers its folder holds.
    pub in_folder: usize,
    /// The folder's `data` folder: where `stats-key.json` is.
    pub data_root: PathBuf,
    /// Its own data folder: `status.json`, `server.log`, `supervision.json`, `rcon-host.key`.
    pub data_dir: PathBuf,
    /// Its game port (UDP).
    pub game_port: u16,
    /// Its console's port (TCP): its game port unless set apart.
    pub rcon_port: u16,
    /// Its console has a password: without one its status.json stands in.
    pub has_console: bool,
    /// The program it runs, when its folder has one.
    pub program: Option<PathBuf>,
    /// Its folder's stats key (`data/stats-key.json`'s public half), once the program has made one.
    pub stats_key: Option<String>,
    /// Mistakes it can't start with.
    pub errors: Vec<String>,
    /// What its folder shows, for the warnings' folder checks (no console, variables over its file, its program, its
    /// game files, content folder, ban list and SteamCMD): looked at each time the folder is, so a change is seen.
    pub look: warnings::Look,
    /// Its own file's `auto_update` (the variable over it): the program installs Project Reclaimer's releases itself
    /// (B4: Huragok only restarts it for one).
    pub auto_update: bool,
    /// Its content folder: servers sharing one have a mod update held up together.
    pub content: PathBuf,
    /// Whether it's kept off the public list: its block's `hidden`, else `[defaults]`', else false (read only, D31; the
    /// self-test starts only a hidden server).
    pub hidden: bool,
    /// The most players it takes: its block's `max_players`, else `[defaults]`'s (read only, D31). `None` when neither
    /// says, or what's there isn't a number of players (met, so the reader says so): the window draws no gauge.
    pub max_players: Option<u32>,
    /// The keys of its file the dedicated.toml reader doesn't know (D31).
    pub unexpected: Vec<Unexpected>,
    /// What its folder's stats-key.json holds that its reader doesn't know (D31).
    pub key_unexpected: Vec<Unexpected>,
    /// What it plays from, for the read-only checks of it (D30, P29): its playlist, its character mods, its game and
    /// content folders.
    pub plays: warnings::playlists::Plays,
}

impl Found {
    /// Its `dedicated.toml`.
    pub fn config_path(&self) -> PathBuf {
        self.folder.join(&self.config_file)
    }
}

/// What one look at the servers folder found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Every server that can be looked after, folders in name order, blocks in file order.
    pub servers: Vec<Found>,
    /// What's left out, and why.
    pub problems: Vec<Problem>,
    /// Folders that couldn't be read this time: their servers aren't gone, only unreadable for now.
    pub unreadable: Vec<PathBuf>,
}

/// A name as its files are named (the Python version's `slugify`): lower case, each run of anything but a-z and 0-9
/// one hyphen (`LZ Test Server` -> `lz-test-server`); a name with no Latin letters or digits at all (`Сервер`) gets
/// `server-` and a short hash of the name, the same every time, instead of nothing.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if !out.is_empty() {
        return out;
    }
    let digest = sha1_smol::Sha1::from(name.trim().to_lowercase().as_bytes()).digest().to_string();
    format!("server-{}", &digest[..8])
}

/// Every folder in `servers` holding a `dedicated.toml`, by name (any case), leaving out `.` and `_` ones.
pub fn server_folders(servers: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(servers) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && !name.starts_with('_')
        })
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.join(CONFIG).is_file())
        .map(|path| crate::places::plain(&path))
        .collect();
    found.sort_by_key(|path| path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default());
    found
}

/// The program in a server folder: the Windows program on Windows; on Linux and macOS the program of its own first
/// (an update to 0.10 puts it beside 0.9's), then the Windows one (run through wine); then a release's own name, the
/// newest by its numbers (`-v0.10.10.exe` after `-v0.10.9.exe`).
pub fn program_in(folder: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &[EXECUTABLE] } else { &[NATIVE, EXECUTABLE] };
    if let Some(found) = names.iter().map(|name| folder.join(name)).find(|path| path.is_file()) {
        return Some(found);
    }
    let mut releases: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let rest = name.strip_prefix("project-reclaimer-dedicated")?.strip_suffix(".exe")?.to_string();
            let numbers: Vec<u64> = rest
                .trim_start_matches(['-', 'v'])
                .split(|c: char| !c.is_ascii_digit())
                .take_while(|part| !part.is_empty())
                .filter_map(|part| part.parse().ok())
                .collect();
            Some((numbers, entry.path()))
        })
        .collect();
    releases.sort();
    releases.pop().map(|(_, path)| path)
}

/// Where to get the program, in the host's words, for a folder without one.
pub fn no_program() -> String {
    if cfg!(windows) {
        format!(
            "the server program ({EXECUTABLE}) isn't in its folder: download the dedicated server release from \
             {RELEASES}, rename it {EXECUTABLE} and put it in the server's folder"
        )
    } else {
        let system = if cfg!(target_os = "macos") { "macOS" } else { "Linux" };
        format!(
            "the server program ({NATIVE}) isn't in its folder: download the dedicated server release from \
             {RELEASES} and put the {NATIVE} from its {system} download in the server's folder"
        )
    }
}

/// The folder's stats key: `stats-key.json`'s `public_key` in its data folder (05, E1), and what its reader met there
/// that it doesn't know (D31, [`crate::guarded::STATS_KEY_READER`]). The seed beside it is never read. No file yet
/// (the program makes one at its first start) is no key, and nothing met.
pub fn stats_key(data_root: &Path) -> (Option<String>, Vec<Unexpected>) {
    let Ok(text) = std::fs::read_to_string(data_root.join("stats-key.json")) else { return (None, Vec::new()) };
    let value: serde_json::Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(value) => value,
        Err(_) => return (None, vec![Unexpected::shape("stats-key.json isn't JSON")]),
    };
    let met = crate::guarded::stats_key_unexpected(&value);
    let key = value.get("public_key").and_then(serde_json::Value::as_str).map(str::trim).filter(|key| !key.is_empty());
    (key.map(str::to_string), met)
}

/// The program's name in a server folder on this system.
pub fn program_name() -> &'static str {
    if cfg!(windows) { EXECUTABLE } else { NATIVE }
}

/// How to get the program into a folder that lacks it, in the host's words (the `program-missing` warning's fix).
pub fn get_program(folder: &Path) -> String {
    if cfg!(windows) {
        format!(
            "Download the dedicated server release from {RELEASES}, rename it {EXECUTABLE} and put it in its folder ({}).",
            folder.display()
        )
    } else {
        let system = if cfg!(target_os = "macos") { "macOS" } else { "Linux" };
        format!(
            "Download the dedicated server release from {RELEASES} and put the {NATIVE} from its {system} download in its \
             folder ({}).",
            folder.display()
        )
    }
}

/// A variable's value as the warnings say it: one that may hold a secret (a password, a key, a token) never shown
/// (X4).
pub fn shown_value(name: &str, value: &str) -> String {
    let upper = name.to_uppercase();
    if ["PASSWORD", "TOKEN", "SECRET", "KEY"].iter().any(|word| upper.contains(word)) {
        "(set, not shown)".into()
    } else {
        value.to_string()
    }
}

/// What a server folder shows for the warnings' folder checks, its console aside (the Python version's
/// `gamefiles.read_paths` and its checks): read from its file with the variables over it, looked at, never changed.
fn look_at(folder: &Path, top: &Table, overrides: &HashMap<String, String>, program: Option<&PathBuf>) -> warnings::Look {
    let named = |key: &str, default: &str| -> String {
        let over = overrides.get(&format!("{PREFIX}{}", key.to_uppercase())).map(|v| v.trim().to_string());
        let file = top.get(key).and_then(Value::as_str).map(|v| v.trim().to_string());
        over.or(file).filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string())
    };
    let game_raw = top.get("game").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("game").to_string();
    let content_raw = named("content", "content");
    let bans_raw = named("bans", "bans.json");
    let game = folder.join(&game_raw);
    let content = folder.join(&content_raw);
    let bans = folder.join(&bans_raw);
    let steamcmd = top
        .get("workshop")
        .and_then(Value::as_table)
        .and_then(|workshop| workshop.get("steamcmd"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty());
    let mut said: Vec<String> = overrides.iter().map(|(name, value)| format!("{name} = {}", shown_value(name, value))).collect();
    said.sort();
    warnings::Look {
        config: folder.join(CONFIG),
        has_console: true,
        overrides: said,
        program_missing: program.is_none().then(|| (program_name().to_string(), get_program(folder))),
        game_lacks_halo3: !(game.join("halo3").join("halo3.dll").is_file() && game.join("halo3").join("maps").join("shared.map").is_file()),
        reach_without_variants: game.join("haloreach").join("haloreach.dll").is_file()
            && !game.join("haloreach").join("hopper_game_variants").is_dir(),
        game: game_raw,
        content_missing: !content.exists() && !content.parent().is_some_and(Path::is_dir),
        content: content_raw,
        bans_missing: !bans.parent().is_some_and(|parent| crate::places::same_place(parent, folder)) && !bans.exists(),
        bans: bans_raw,
        steamcmd_missing: steamcmd.filter(|path| !folder.join(path).is_file()).map(str::to_string),
        // Where its game ports listen, as the program reads it (the variable over the file); empty: its default, `::`
        bind_address: named("bind_address", ""),
    }
}

/// The `RECLAIMER_DEDICATED_` variables the program reads over its file, from an environment (Huragok's own: the
/// servers inherit it). `ONLY` is Huragok's own (which server one process runs) and the program doesn't read `GAME`
/// from its environment (0.9.23): neither is an override.
pub fn overrides(environment: impl IntoIterator<Item = (String, String)>) -> HashMap<String, String> {
    environment
        .into_iter()
        .filter_map(|(name, value)| {
            let upper = name.to_uppercase();
            let setting = upper.strip_prefix(PREFIX)?;
            (!matches!(setting, "ONLY" | "GAME") && !value.trim().is_empty())
                .then(|| (upper.clone(), value))
        })
        .collect()
}

struct Where<'a> {
    file: &'a str,
    block: Option<usize>,
}

impl Where<'_> {
    fn says(&self) -> String {
        match self.block {
            Some(number) => format!("{} [[server]] {number}", self.file),
            None => self.file.to_string(),
        }
    }
}

/// A text key's value that isn't text is said by its kind, never itself: the console's password is one of these keys,
/// and the error goes to the log, `huragok status` and the window (audit 2026-12-07, H4).
fn get_str<'t>(table: &'t Table, key: &str, at: &Where<'_>) -> Result<Option<&'t str>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(other) => {
            let kind = match other {
                Value::Integer(_) | Value::Float(_) => "a number",
                Value::Boolean(_) => "true or false",
                Value::Datetime(_) => "a date",
                Value::Array(_) => "a list",
                Value::Table(_) | Value::String(_) => "a table",
            };
            Err(format!("{}: {key} should be text in quotes, not {kind}", at.says()))
        }
    }
}

fn get_bool(table: &Table, key: &str, at: &Where<'_>) -> Result<Option<bool>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::Boolean(flag)) => Ok(Some(*flag)),
        Some(other) => Err(format!("{}: {key} should be true or false, not {other}", at.says())),
    }
}

fn get_port(table: &Table, key: &str, at: &Where<'_>) -> Result<Option<u16>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::Integer(number)) => u16::try_from(*number)
            .map(Some)
            .map_err(|_| format!("{}: {key} = {number} isn't a port (1 to 65535)", at.says())),
        Some(other) => Err(format!("{}: {key} should be a number, not {other}", at.says())),
    }
}

fn sub_table<'t>(top: &'t Table, key: &str, file: &str) -> Result<Option<&'t Table>, String> {
    match top.get(key) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(format!("{file}: [{key}] should be a table")),
    }
}

/// The most players a server takes, as the program reads it: its `[[server]]` block's `max_players` over
/// `[defaults]`'s. A value that isn't a whole number of players (1 or more) is met, said as the reader's (D31), and
/// read as nothing.
/// What a server plays from (D30, read only): its block's `playlist` and `customization`, else `[defaults]`'.
fn plays_of(folder: &Path, config: PathBuf, look: &warnings::Look, block: &Table, defaults: Option<&Table>) -> warnings::playlists::Plays {
    let either = |key: &str| block.get(key).or_else(|| defaults.and_then(|table| table.get(key)));
    let playlist = either("playlist").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).map(str::to_string);
    let characters = match either("customization") {
        Some(Value::Array(names)) => {
            names.iter().filter_map(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
        }
        Some(Value::String(name)) if !name.trim().is_empty() => vec![name.trim().to_string()],
        _ => Vec::new(),
    };
    warnings::playlists::Plays {
        config,
        playlist,
        folder: folder.to_path_buf(),
        game: folder.join(&look.game),
        content: folder.join(&look.content),
        characters,
        vote_choices: either("vote_choices").and_then(Value::as_integer).and_then(|n| u64::try_from(n).ok()),
    }
}

/// Whether a server is kept off the public list, as the program reads it: its `[[server]]` block's `hidden` over
/// `[defaults]`'s, else false. A value that isn't true or false is met, said as the reader's (D31), and read as false.
fn hidden_of(block: &Table, defaults: Option<&Table>, unexpected: &mut Vec<Unexpected>) -> bool {
    let (value, place) = match (block.get("hidden"), defaults.and_then(|table| table.get("hidden"))) {
        (Some(value), _) => (value, "[[server]]"),
        (None, Some(value)) => (value, "[defaults]"),
        (None, None) => return false,
    };
    value.as_bool().unwrap_or_else(|| {
        unexpected.push(Unexpected::shape(format!("hidden in dedicated.toml {place} isn't true or false")));
        false
    })
}

fn most_players(block: &Table, defaults: Option<&Table>, unexpected: &mut Vec<Unexpected>) -> Option<u32> {
    let (value, place) = match (block.get("max_players"), defaults.and_then(|table| table.get("max_players"))) {
        (Some(value), _) => (value, "[[server]]"),
        (None, Some(value)) => (value, "[defaults]"),
        (None, None) => return None,
    };
    match value.as_integer().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0) {
        Some(most) => Some(most),
        None => {
            unexpected.push(Unexpected::shape(format!("max_players in dedicated.toml {place} isn't a whole number of players")));
            None
        }
    }
}

/// 0.9's `data/<folder>/instance.json` files: a server's name (lower case) -> its data folder. Two naming one server
/// (a copy of a folder: Explorer's "slayer - Copy" sorts after "slayer"): the one named as the server's own slug wins,
/// else the one written last (the Python version's audit 2026-11, 4.6).
fn instances(data_root: &Path) -> HashMap<String, PathBuf> {
    let mut found: HashMap<String, (bool, std::time::SystemTime, PathBuf)> = HashMap::new();
    let Ok(entries) = std::fs::read_dir(data_root) else { return HashMap::new() };
    for entry in entries.flatten() {
        let instance = entry.path().join("instance.json");
        let Ok(text) = std::fs::read_to_string(&instance) else { continue };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let Some(name) = value.get("name").and_then(serde_json::Value::as_str) else { continue };
        let written = std::fs::metadata(&instance).and_then(|meta| meta.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let own = entry.file_name().to_string_lossy().to_lowercase() == slug(name);
        let rank = (own, written, entry.path());
        let key = name.to_lowercase();
        if found.get(&key).is_none_or(|kept| (rank.0, rank.1) > (kept.0, kept.1)) {
            found.insert(key, rank);
        }
    }
    found.into_iter().map(|(name, (_, _, folder))| (name, folder)).collect()
}

/// Every enabled server in one folder's `dedicated.toml`, as the program runs it with these variables over it.
pub fn read_folder(folder: &Path, overrides: &HashMap<String, String>) -> Result<Vec<Found>, String> {
    let path = folder.join(CONFIG);
    let text = std::fs::read_to_string(&path).map_err(|error| match error.kind() {
        std::io::ErrorKind::InvalidData => {
            format!("{} isn't UTF-8 text (saved as ANSI?): save it as UTF-8", path.display())
        }
        _ => format!("{}: {error}", path.display()),
    })?;
    // The mistake's place is counted in the text that was parsed, its byte order mark off: counted in the text with the
    // mark, it was 3 bytes early, and could fall inside a character (a panic on the fleet's thread)
    let body = text.trim_start_matches('\u{feff}');
    let top: Table = body.parse().map_err(|error: toml::de::Error| {
        let message = error.message().to_string();
        match error.span() {
            Some(span) => {
                let line = body.get(..span.start.min(body.len())).unwrap_or(body).matches('\n').count() + 1;
                format!("{} line {line}: {message}", path.display())
            }
            None => format!("{}: {message}", path.display()),
        }
    })?;
    let file = CONFIG;
    let at = Where { file, block: None };
    let data_name = match overrides.get(&format!("{PREFIX}DATA")) {
        Some(value) => value.trim().to_string(),
        None => get_str(&top, "data", &at)?.unwrap_or("data").to_string(),
    };
    let data_root = folder.join(data_name);
    let rcon = sub_table(&top, "rcon", file)?;
    let rcon_password = match rcon {
        Some(table) => get_str(table, "password", &Where { file: "dedicated.toml [rcon]", block: None })?,
        None => None,
    };
    let defaults = sub_table(&top, "defaults", file)?;
    let enabled_by_default = match defaults {
        Some(table) => get_bool(table, "enabled", &Where { file: "dedicated.toml [defaults]", block: None })?,
        None => None,
    }
    .unwrap_or(true);
    let blocks = match top.get("server") {
        Some(Value::Array(blocks)) if !blocks.is_empty() => blocks,
        Some(Value::Table(_)) => {
            return Err(format!(
                "{file}: [server] has one bracket on each side; each server is a [[server]] block (two brackets on \
                 each side, then name = \"...\" under it)"
            ));
        }
        _ => return Err(format!("{} has no [[server]] blocks", path.display())),
    };
    let named = instances(&data_root);
    let program = program_in(folder);
    let (key, key_unexpected) = stats_key(&data_root);
    let look = look_at(folder, &top, overrides, program.as_ref());
    let auto_update = match overrides.get(&format!("{PREFIX}AUTO_UPDATE")).map(|v| v.trim().to_lowercase()) {
        Some(over) => matches!(over.as_str(), "true" | "1" | "yes" | "on"),
        None => top.get("auto_update").and_then(Value::as_bool).unwrap_or(false),
    };
    let content = folder.join(&look.content);
    let mut servers = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let number = index + 1;
        let Value::Table(block) = block else {
            return Err(format!(
                "{file}: server {number} isn't a [[server]] block (two brackets on each side, then name = \"...\" under it)"
            ));
        };
        let at = Where { file, block: Some(number) };
        let name = get_str(block, "name", &at)?.unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err(format!("{}: has no name", at.says()));
        }
        if !get_bool(block, "enabled", &at)?.unwrap_or(enabled_by_default) {
            continue;
        }
        let port = get_port(block, "port", &at)?.unwrap_or(0);
        let rcon_port = get_port(block, "rcon_port", &at)?.unwrap_or(port);
        let password = get_str(block, "rcon_password", &at)?.or(rcon_password).unwrap_or("");
        let slug = slug(&name);
        let data_dir = named.get(&name.to_lowercase()).cloned().unwrap_or_else(|| data_root.join(&slug));
        // No console: started and kept up all the same, watched through its status.json (the Python version's answer
        // 7), and a warning
        let look = warnings::Look { has_console: !password.is_empty(), ..look.clone() };
        let mut unexpected = unknown_keys(&top, block);
        let max_players = most_players(block, defaults, &mut unexpected);
        let hidden = hidden_of(block, defaults, &mut unexpected);
        let plays = plays_of(folder, path.to_path_buf(), &look, block, defaults);
        let mut errors = Vec::new();
        if program.is_none() {
            errors.push(no_program());
        }
        servers.push(Found {
            name,
            slug,
            folder: folder.to_path_buf(),
            config_file: CONFIG.into(),
            block: number,
            in_folder: 0,
            data_root: data_root.clone(),
            data_dir,
            game_port: port,
            rcon_port,
            has_console: !password.is_empty(),
            program: program.clone(),
            stats_key: key.clone(),
            errors,
            look,
            auto_update,
            content: content.clone(),
            unexpected,
            key_unexpected: key_unexpected.clone(),
            max_players,
            hidden,
            plays,
        });
    }
    let count = servers.len();
    for server in &mut servers {
        server.in_folder = count;
    }
    Ok(servers)
}

/// The servers in the servers folder now, checked against each other. `known` is the servers already looked after
/// (lower-case name -> folder): when two clash, the one already looked after keeps running and the newcomer is left
/// out, saying why.
pub fn scan(servers: &Path, overrides: &HashMap<String, String>, known: &HashMap<String, PathBuf>) -> Scan {
    let mut scan = Scan::default();
    if !servers.is_dir() {
        scan.problems.push(Problem {
            folder: Some(servers.to_path_buf()),
            text: format!("the servers folder {} isn't there", servers.display()),
        });
        // Not there for now (a drive that dropped, a share): every folder in it unreadable, none gone (audit
        // 2026-12-07, B7)
        scan.unreadable.push(servers.to_path_buf());
        return scan;
    }
    // There, but its list refused (macOS's privacy protections keep Huragok started at boot out of Desktop, Documents,
    // Downloads, iCloud Drive and other drives without Full Disk Access): a problem and every folder in it unreadable,
    // never "no servers" (the audit of 7 December 2026, I1)
    if let Err(error) = std::fs::read_dir(servers) {
        let mac = if cfg!(target_os = "macos") {
            ". On a Mac, Huragok started at boot needs Full Disk Access for a folder in Desktop, Documents, Downloads, iCloud \
             Drive or on another drive (System Settings, Privacy & Security, Full Disk Access: add Huragok.app), or the \
             servers moved where it can read them (`huragok move-servers`)"
        } else {
            ""
        };
        scan.problems.push(Problem {
            folder: Some(servers.to_path_buf()),
            text: format!("the servers folder {} can't be read ({error}): its servers are left as they are{mac}", servers.display()),
        });
        scan.unreadable.push(servers.to_path_buf());
        return scan;
    }
    let mut all = Vec::new();
    for folder in server_folders(servers) {
        match read_folder(&folder, overrides) {
            Ok(found) => all.extend(found),
            Err(text) => {
                let text = if text.contains(&*folder.to_string_lossy()) {
                    text
                } else {
                    format!("{}: {text}", folder.join(CONFIG).display())
                };
                scan.problems.push(Problem {
                    folder: Some(folder.clone()),
                    text: format!("{text}. Its servers are left out until that's fixed"),
                });
                scan.unreadable.push(folder);
            }
        }
    }
    // Names: unique across the servers folder, any case
    let mut unique: Vec<Found> = Vec::new();
    for server in all {
        let key = server.name.to_lowercase();
        let Some(at) = unique.iter().position(|kept| kept.name.to_lowercase() == key) else {
            unique.push(server);
            continue;
        };
        let other = &unique[at];
        let looked_after = known.get(&key);
        let newcomer_kept = match looked_after {
            Some(folder) => crate::places::same_place(folder, &server.folder) && !crate::places::same_place(folder, &other.folder),
            None => folder_named(&server.folder, &key) && !folder_named(&other.folder, &key),
        };
        let (keep, drop) = if newcomer_kept { (server.clone(), other.clone()) } else { (other.clone(), server.clone()) };
        scan.problems.push(Problem {
            folder: Some(drop.folder.clone()),
            text: format!(
                "two servers are called '{}': in {} and {}. Server names must be unique across the servers folder; the \
                 one in {} is left out until one is renamed",
                drop.name,
                other.folder.display(),
                server.folder.display(),
                drop.folder.display()
            ),
        });
        unique[at] = keep;
    }
    // Slugs: two names with one slug ("LZ Slayer", "LZ-Slayer") would share a data folder
    let mut by_slug: Vec<Found> = Vec::new();
    for server in unique {
        let Some(at) = by_slug.iter().position(|kept| kept.slug == server.slug) else {
            by_slug.push(server);
            continue;
        };
        let other = by_slug[at].clone();
        let newcomer_kept = known.contains_key(&server.name.to_lowercase()) && !known.contains_key(&other.name.to_lowercase());
        let (keep, drop) = if newcomer_kept { (server.clone(), other.clone()) } else { (other.clone(), server.clone()) };
        scan.problems.push(Problem {
            folder: Some(drop.folder.clone()),
            text: format!(
                "'{}' (in {}) and '{}' (in {}) would share their files: both are named {} (data/{}). Rename one of \
                 them; '{}' is left out until then",
                other.name,
                other.folder.display(),
                server.name,
                server.folder.display(),
                server.slug,
                server.slug,
                drop.name
            ),
        });
        by_slug[at] = keep;
    }
    // Ports: one already looked after keeps its port; the newcomer can't start, saying why
    let mut order: Vec<usize> = (0..by_slug.len()).collect();
    order.sort_by_key(|&i| !known.contains_key(&by_slug[i].name.to_lowercase()));
    let mut ports: HashMap<u16, String> = HashMap::new();
    for i in order {
        let server = &by_slug[i];
        let mut mine: Vec<u16> = [server.game_port, server.rcon_port].into_iter().filter(|port| *port != 0).collect();
        mine.dedup();
        let mut errors = Vec::new();
        for port in mine {
            match ports.get(&port) {
                Some(other) if *other != server.name => errors.push(format!("port {port} is also used by {other}")),
                _ => {
                    ports.insert(port, server.name.clone());
                }
            }
        }
        by_slug[i].errors.extend(errors);
    }
    scan.servers = by_slug;
    scan
}

fn folder_named(folder: &Path, name: &str) -> bool {
    folder.file_name().is_some_and(|folder| folder.to_string_lossy().to_lowercase() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_named_as_its_files_are() {
        assert_eq!(slug("LZ Test Server"), "lz-test-server");
        assert_eq!(slug("  LZ--Slayer!! "), "lz-slayer");
        assert_eq!(slug("Сервер"), slug("сервер"), "the same every time, any case");
        assert!(slug("Сервер").starts_with("server-") && slug("Сервер").len() == "server-".len() + 8);
        // The Python version's: "server-" + sha1("сервер")[:8]
        assert_eq!(slug("Сервер"), "server-a49bbef0");
    }

    /// A dedicated.toml as 0.10.12's `dedicated init` writes it, with Huragok's roles block and keys of every table.
    const FILE_0_10_12: &str = r#"
game = "../../../game"
content = "content"
data = "data"
bans = "bans.json"
public_address = ""
upnp = false
auto_update = true
auto_reload = true
host_name = "Dedicated server"
admins = ["f69e68515edd04cedea61a33427f3103942ac699f28a1cc6e7afa08d5e63f902"]
stats_server = "off"

[workshop]
steamcmd = 'C:\steamcmd\steamcmd.exe'
username = "someone"

[master]
enabled = false
port = 49175
peers = []
origin = ""

[rcon]
password = "a-long-password"
address = "127.0.0.1"

[vpn]
lists = []

[defaults]
voice = true
voice_global = true
block_vpn = true
hidden = true
max_players = 16
share_rate = 20

[[server]]
name = "Rust Service Test"
port = 46180
playlist = "playlists/team-rotation.playlist.json"
welcome = "testing"

[roles.faculty]
title = "Faculty"
rank = 35
can = ["preset:admin", "ban.temp:10080"]
"#;

    fn first_block(top: &Table) -> &Table {
        top.get("server").and_then(Value::as_array).and_then(|blocks| blocks[0].as_table()).unwrap()
    }

    /// A dedicated.toml 0.10.15 ran (a hidden test server's, 23 December 2026, its password left out), with a key of
    /// each kind 0.10.13 added: the `[logs]` table, `older_tools`, the stats outbox, the flashlight, the vote's size, the
    /// character packs and cross-project play.
    const FILE_0_10_15: &str = r#"
game = "D:/Servers/game"
content = "content"
data = "data"
bans = "bans.json"
public_address = "127.0.0.1"
bind_address = "127.0.0.1"
upnp = false
auto_update = false
auto_reload = true
host_name = "Night tests"
stats_server = "http://127.0.0.1:46192"
stats_outbox = true
stats_outbox_files = 500
stats_outbox_days = 30

[master]
enabled = false

[rcon]
address = "127.0.0.1"
older_tools = false

[logs]
file_mb = 1
total_mb = 4
debug_lines = true
link_lines_per_minute = 240
line_times = false

[defaults]
hidden = true
max_players = 16
film_recording = true
combat_bots = 12
flashlight = true
vote_choices = 5
vote_veto = true
required_customization = []
cross_project_play = false

[[server]]
name = "LZ Night Test"
port = 46188
playlist = "playlists/night.playlist.json"
vote_choices = 0
flashlight = false
cross_project_kinds = []
"#;

    #[test]
    fn hidden_is_read_by_the_guarded_reader_its_blocks_over_defaults() {
        // The self-test starts only a hidden server: `hidden` read here, where the reader's guard is (D31; the audit of 7
        // December 2026, G17: the self-test read it with a toml read of its own)
        let top: Table = FILE_0_10_12.parse().unwrap();
        let defaults = top.get("defaults").and_then(Value::as_table);
        let mut unexpected = Vec::new();
        assert!(hidden_of(first_block(&top), defaults, &mut unexpected), "[defaults] hidden = true");
        let own: Table = "hidden = false".parse().unwrap();
        assert!(!hidden_of(&own, defaults, &mut unexpected), "its block's over [defaults]'");
        assert!(!hidden_of(&Table::new(), None, &mut unexpected), "neither: not hidden");
        assert!(unexpected.is_empty());
        let wrong: Table = "hidden = \"yes\"".parse().unwrap();
        assert!(!hidden_of(&wrong, defaults, &mut unexpected), "not true or false: read as false");
        assert_eq!(unexpected, vec![Unexpected::shape("hidden in dedicated.toml [[server]] isn't true or false")]);
    }

    #[test]
    fn a_file_0_10_12_runs_with_has_only_keys_the_reader_knows() {
        let top: Table = FILE_0_10_12.parse().unwrap();
        assert_eq!(unknown_keys(&top, first_block(&top)), vec![]);
        assert_eq!(CONFIG_READER.newest(), Version::new(0, 10, 15));
    }

    #[test]
    fn a_file_0_10_15_runs_with_has_only_keys_the_reader_knows() {
        let top: Table = FILE_0_10_15.parse().unwrap();
        assert_eq!(unknown_keys(&top, first_block(&top)), vec![]);
        assert!(CONFIG_READER.covers(Version::new(0, 10, 13)) && CONFIG_READER.covers(Version::new(0, 10, 15)));
        assert!(!CONFIG_READER.covers(Version::new(0, 10, 16)));
    }

    #[test]
    fn a_key_the_reader_doesnt_know_is_named_with_its_table_and_the_file_still_reads() {
        let newer = FILE_0_10_12
            .replace("upnp = false", "upnp = false
lobby_music = true")
            .replace("max_players = 16", "max_players = 16
voice_echo = 2")
            .replace("welcome = \"testing\"", "welcome = \"testing\"
region = \"eu\"")
            .replace("address = \"127.0.0.1\"", "address = \"127.0.0.1\"
tls = true")
            .replace("rank = 35", "rank = 35
colour = \"gold\"");
        let top: Table = newer.parse().unwrap();
        assert_eq!(
            unknown_keys(&top, first_block(&top)),
            vec![
                Unexpected::field("a dedicated.toml [roles.<name>]", "colour"),
                Unexpected::field("dedicated.toml", "lobby_music"),
                Unexpected::field("dedicated.toml [[server]]", "region"),
                Unexpected::field("dedicated.toml [defaults]", "voice_echo"),
                Unexpected::field("dedicated.toml [rcon]", "tls"),
            ]
        );
        let dir = std::env::temp_dir().join(format!("huragok-guard-toml-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(CONFIG), &newer).unwrap();
        let found = read_folder(&dir, &HashMap::new()).expect("still read");
        assert_eq!((found[0].name.as_str(), found[0].game_port, found[0].unexpected.len()), ("Rust Service Test", 46180, 5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_servers_most_players_is_its_blocks_over_its_defaults_read_only() {
        // The window's players gauge (decided 2026-12-03)
        let read = |text: &str| {
            let dir = std::env::temp_dir().join(format!("huragok-most-players-{}-{}", std::process::id(), text.len()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(CONFIG), text).unwrap();
            let found = read_folder(&dir, &HashMap::new()).expect("read");
            let _ = std::fs::remove_dir_all(&dir);
            (found[0].max_players, found[0].unexpected.clone())
        };
        assert_eq!(read(FILE_0_10_12), (Some(16), vec![]), "[defaults]'s");
        let own = FILE_0_10_12.replace("welcome = \"testing\"", "welcome = \"testing\"\nmax_players = 24");
        assert_eq!(read(&own), (Some(24), vec![]), "its block's over [defaults]'s");
        let none = FILE_0_10_12.replace("max_players = 16\n", "");
        assert_eq!(read(&none), (None, vec![]), "neither says: no gauge, no guess");
        let odd = FILE_0_10_12.replace("max_players = 16", "max_players = \"sixteen\"");
        assert_eq!(
            read(&odd),
            (None, vec![Unexpected::shape("max_players in dedicated.toml [defaults] isn't a whole number of players")]),
            "met and said (D31), read as nothing"
        );
    }

    /// A mistake in a file saved with a byte order mark (Huragok keeps one when it writes the voice keys): said with its
    /// line, never a panic on the fleet's thread wherever the mark's 3 bytes would have moved the place it's counted at
    /// (audit 2026-12-07, B1).
    #[test]
    fn a_mistake_in_a_file_with_a_byte_order_mark_is_said_with_its_line_never_a_panic() {
        let dir = std::env::temp_dir().join(format!("huragok-bom-mistake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for accent in ["é", "日"] {
            for between in ["", "!", "!!", "!!!"] {
                for (after, line) in [("x", 4), (" x", 4), ("\nx", 5)] {
                    let text = format!("\u{feff}[[server]]\nname = \"Alpha\"\nport = 46200\nwelcome = \"Caf{accent}{between}\"{after}\n");
                    std::fs::write(dir.join(CONFIG), &text).unwrap();
                    let read = std::panic::catch_unwind(|| read_folder(&dir, &HashMap::new()));
                    let said = read.unwrap_or_else(|_| panic!("a panic on {:?}", text.escape_debug().to_string())).unwrap_err();
                    assert!(said.contains(&format!("line {line}:")), "{said}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A console password written without quotes (a number) is refused by its kind, never said back: the error goes to
    /// the log (kept a year), `huragok status` and the window (audit 2026-12-07, H4).
    #[test]
    fn a_console_password_that_isnt_text_is_never_said_in_the_error() {
        let dir = std::env::temp_dir().join(format!("huragok-numeric-password-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for text in [
            "[rcon]\npassword = 31415926\n\n[[server]]\nname = \"Alpha\"\nport = 46400\n",
            "[[server]]\nname = \"Alpha\"\nport = 46400\nrcon_password = 31415926\n",
        ] {
            std::fs::write(dir.join(CONFIG), text).unwrap();
            let said = read_folder(&dir, &HashMap::new()).expect_err("a password that isn't text is refused");
            assert!(!said.contains("31415926"), "{said}");
            assert!(said.contains("password should be text in quotes, not a number"), "{said}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_settings_the_program_reads_over_its_file_are_overrides() {
        let found = overrides([
            ("RECLAIMER_DEDICATED_DATA".to_string(), "elsewhere".to_string()),
            ("reclaimer_dedicated_content".to_string(), "c".to_string()),
            ("RECLAIMER_DEDICATED_ONLY".to_string(), "Alpha".to_string()),
            ("RECLAIMER_DEDICATED_GAME".to_string(), "x".to_string()),
            ("RECLAIMER_DEDICATED_BANS".to_string(), "  ".to_string()),
            ("PATH".to_string(), "/bin".to_string()),
        ]);
        let mut names: Vec<&String> = found.keys().collect();
        names.sort();
        assert_eq!(names, ["RECLAIMER_DEDICATED_CONTENT", "RECLAIMER_DEDICATED_DATA"]);
    }

    /// The audit of 7 December 2026, I1: a servers folder whose list is refused (macOS's privacy protections at boot, a
    /// folder another account owns) is a problem, its servers unreadable for now, never "no servers".
    #[cfg(unix)]
    #[test]
    fn a_servers_folder_whose_list_is_refused_is_a_problem_never_no_servers() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::getuid().is_root() {
            return; // root reads every folder: nothing to refuse it
        }
        let root = std::env::temp_dir().join(format!("huragok-folders-refused-{}", std::process::id()));
        let servers = root.join("servers");
        std::fs::create_dir_all(servers.join("Alpha")).unwrap();
        std::fs::write(servers.join("Alpha").join(CONFIG), "[[server]]\nname = \"Alpha\"\nport = 46410\n").unwrap();
        std::fs::set_permissions(&servers, std::fs::Permissions::from_mode(0o000)).unwrap();
        let scan = scan(&servers, &HashMap::new(), &HashMap::new());
        std::fs::set_permissions(&servers, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(scan.servers.is_empty());
        assert!(scan.problems.iter().any(|problem| problem.text.contains("can't be read")), "{:?}", scan.problems);
        assert_eq!(scan.unreadable, vec![servers.clone()], "its servers kept as they were, never forgotten");
        let _ = std::fs::remove_dir_all(&root);
    }
}
