//! Huragok's settings for the servers, from the database's `settings` rows (05: typed and checked here, with the
//! defaults here, so only a changed value is stored). The keys follow the Python version's settings.toml, a table
//! and a key joined by a dot (`restarts.backoff_seconds`), so the exporter writes them as they were.
//!
//! Huragok's own scope is `''`; a server's is `server:<id>`. A value that doesn't read is said once and its default
//! used: a mistake in one setting never keeps the servers down.

use std::path::PathBuf;

use serde_json::Value;
use superintendent::{DailyTime, Restarts, When};
use watchdog::KeepaliveSettings;

/// Huragok's own scope.
pub const HURAGOK: &str = "";

/// A server's scope.
pub fn server_scope(id: i64) -> String {
    format!("server:{id}")
}

/// Huragok's settings for every server.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// `servers_folder`: where the server folders are (D11); `None` is the default.
    pub servers_folder: Option<PathBuf>,
    /// `name`: who the Superintendent is to players.
    pub name: String,
    /// `[restarts]`.
    pub restarts: Restarts,
    /// `restarts.daily_restart`: every server's, unless its own says otherwise.
    pub daily_restart: Option<DailyTime>,
    /// `process.stop_timeout`, seconds.
    pub stop_timeout: u64,
    /// `process.priority` (`None`: `off`, left as it starts).
    pub priority: Option<process::Priority>,
    /// `[keepalive]`.
    pub keepalive: KeepaliveSettings,
    /// `[watchdog]`.
    pub watchdog: watchdog::Settings,
    /// `stats.relay`: Huragok stands between each server and the stats service (on by default; off, every server
    /// reports straight to it as its own file says, and the stats get nothing new).
    pub stats_relay: bool,
    /// `updates.beta`: Huragok's betas (GitHub's pre-releases) are offered too (off, D25).
    pub updates_beta: bool,
    /// `updates.auto`: a new version of Huragok installs itself at a quiet moment (off: it's said, and waits, D25).
    pub updates_auto: bool,
    /// `restarts.reclaimer_update`: a self-updating server behind a Project Reclaimer release restarts after its game
    /// or when it's empty (D25: after the game).
    pub reclaimer_update: When,
    /// `restarts.mod_update`: a server whose downloaded mod update its map holds up has its game restarted after the
    /// game or when it's empty (D25: after the game).
    pub mod_update: When,
    /// `window.sound`: the window's alert sound (on by default, P36), played by the system's own player (as
    /// picked, B). The window reads it with Huragok's settings; it's here so a value that doesn't read is said.
    pub window_sound: bool,
    /// `window.boot`: the window's boot as it opens (L2, as picked: full by default; the very first start plays
    /// the full boot whatever this says). The window reads it through `Request::Boot`; it's here so a value that
    /// doesn't read is said.
    pub window_boot: crate::clearance::Mode,
    /// What didn't read, in the host's words.
    pub problems: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            servers_folder: None,
            name: "Superintendent".into(),
            restarts: Restarts::default(),
            daily_restart: None,
            stop_timeout: 30,
            priority: Some(process::Priority::DEFAULT),
            keepalive: KeepaliveSettings::default(),
            watchdog: watchdog::Settings::default(),
            stats_relay: true,
            updates_beta: false,
            updates_auto: false,
            reclaimer_update: When::AfterGame,
            mod_update: When::AfterGame,
            window_sound: true,
            window_boot: crate::clearance::Mode::Full,
            problems: Vec::new(),
        }
    }
}

/// When a restart for an update happens, as the settings take it: `after_game` or `when_empty`.
pub const UPDATE_WHENS: &[&str] = &["after_game", "when_empty"];

/// `after_game` or `when_empty` as a restart's when.
pub fn update_when(word: &str) -> Option<When> {
    match word.trim() {
        "after_game" => Some(When::AfterGame),
        "when_empty" => Some(When::WhenEmpty),
        _ => None,
    }
}

/// A restart's when as the settings write it.
pub const fn when_word(when: When) -> &'static str {
    match when {
        When::WhenEmpty => "when_empty",
        When::AfterGame | When::Now => "after_game",
    }
}

fn boot_mode(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<crate::clearance::Mode> {
    let mode = value.as_str().and_then(crate::clearance::Mode::named);
    if mode.is_none() {
        problems.push(wrong(key, value, "full, quick or off"));
    }
    mode
}

fn update_restart(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<When> {
    let when = value.as_str().and_then(update_when);
    if when.is_none() {
        problems.push(wrong(key, value, "after_game or when_empty"));
    }
    when
}

/// One server's own settings, over Huragok's.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettings {
    /// `autostart`: started when Huragok starts, and kept up.
    pub autostart: bool,
    /// `daily_restart`: its own (`Some(None)`: none, whatever Huragok's says).
    pub daily_restart: Option<Option<DailyTime>>,
    /// `priority`: its own.
    pub priority: Option<Option<process::Priority>>,
    /// `reclaimer_update`: its own, over Huragok's `restarts.reclaimer_update`.
    pub reclaimer_update: Option<When>,
    /// `mod_update`: its own, over Huragok's `restarts.mod_update`.
    pub mod_update: Option<When>,
    /// `team_balance`: Vergil evens its teams (D44, P19), off until turned on.
    pub team_balance: bool,
    /// What didn't read.
    pub problems: Vec<String>,
}

impl Default for ServerSettings {
    fn default() -> ServerSettings {
        ServerSettings { autostart: true, daily_restart: None, priority: None, reclaimer_update: None, mod_update: None, team_balance: false, problems: Vec::new() }
    }
}

fn wrong(key: &str, value: &Value, wanted: &str) -> String {
    format!("the setting {key} = {value} isn't {wanted}; its default is used")
}

fn seconds_list(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<Vec<u64>> {
    let list = value.as_array().and_then(|items| items.iter().map(Value::as_u64).collect::<Option<Vec<u64>>>());
    if list.is_none() {
        problems.push(wrong(key, value, "a list of whole numbers, like [5, 10, 30]"));
    }
    list
}

fn number(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<u64> {
    let number = value.as_u64();
    if number.is_none() {
        problems.push(wrong(key, value, "a whole number"));
    }
    number
}

fn flag(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<bool> {
    let flag = value.as_bool();
    if flag.is_none() {
        problems.push(wrong(key, value, "true or false"));
    }
    flag
}

fn daily(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<Option<DailyTime>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => match DailyTime::parse(text) {
            Ok(time) => Some(time),
            Err(why) => {
                problems.push(format!("the setting {key}: {why}; its default is used"));
                None
            }
        },
        other => {
            problems.push(wrong(key, other, "a time of day like \"04:00\""));
            None
        }
    }
}

fn priority(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<Option<process::Priority>> {
    match value.as_str() {
        Some("off") => Some(None),
        Some(word) if process::Priority::from_word(word).is_some() => Some(process::Priority::from_word(word)),
        _ => {
            let words: Vec<&str> = process::Priority::ALL.iter().map(|level| level.word()).collect();
            problems.push(wrong(key, value, &format!("one of off, {}", words.join(", "))));
            None
        }
    }
}

/// A whole number that fits a `u32`, or the problem said.
fn count(key: &str, value: &Value, problems: &mut Vec<String>) -> Option<u32> {
    let count = value.as_u64().and_then(|n| u32::try_from(n).ok());
    if count.is_none() {
        problems.push(wrong(key, value, "a whole number"));
    }
    count
}

/// One of `[watchdog]`'s keys (`watchdog.dead`, `watchdog.no_joins_minutes`…): each case's action and the numbers it's
/// judged by, as the Python version's settings.toml had them. A value that doesn't read keeps its default.
fn watchdog_key(w: &mut watchdog::Settings, key: &str, value: &Value, p: &mut Vec<String>) {
    let action = |p: &mut Vec<String>| -> Option<watchdog::Action> {
        let action = value.as_str().and_then(watchdog::Action::from_word);
        if action.is_none() {
            p.push(wrong(key, value, "watch, act or actnow"));
        }
        action
    };
    let share = |p: &mut Vec<String>| -> Option<f64> {
        let share = value.as_f64().filter(|share| (0.0..=1.0).contains(share));
        if share.is_none() {
            p.push(wrong(key, value, "a share from 0 to 1"));
        }
        share
    };
    match key.strip_prefix("watchdog.").unwrap_or(key) {
        "mode" => match value.as_str().and_then(watchdog::Mode::from_word) {
            Some(mode) => w.mode = mode,
            None => p.push(wrong(key, value, "act or watch")),
        },
        "report_minutes" => w.report_minutes = count(key, value, p).unwrap_or(w.report_minutes),
        "dead" => w.dead = action(p).unwrap_or(w.dead),
        "drop_players" => w.drop_players = count(key, value, p).unwrap_or(w.drop_players),
        "drop_share" => w.drop_share = share(p).unwrap_or(w.drop_share),
        "drop_left" => w.drop_left = count(key, value, p).unwrap_or(w.drop_left),
        "no_joins" => w.no_joins = action(p).unwrap_or(w.no_joins),
        "no_joins_connections" => w.no_joins_connections = count(key, value, p).unwrap_or(w.no_joins_connections),
        "no_joins_minutes" => w.no_joins_minutes = count(key, value, p).unwrap_or(w.no_joins_minutes),
        "stuck" => w.stuck = action(p).unwrap_or(w.stuck),
        "stuck_minutes" => w.stuck_minutes = count(key, value, p).unwrap_or(w.stuck_minutes),
        "slow" => w.slow = action(p).unwrap_or(w.slow),
        "slow_share" => w.slow_share = share(p).unwrap_or(w.slow_share),
        "slow_minutes" => w.slow_minutes = count(key, value, p).unwrap_or(w.slow_minutes),
        "slow_window_minutes" => w.slow_window_minutes = count(key, value, p).unwrap_or(w.slow_window_minutes),
        "very_slow" => w.very_slow = action(p).unwrap_or(w.very_slow),
        "very_slow_share" => w.very_slow_share = share(p).unwrap_or(w.very_slow_share),
        "very_slow_minutes" => w.very_slow_minutes = count(key, value, p).unwrap_or(w.very_slow_minutes),
        "memory" => w.memory = action(p).unwrap_or(w.memory),
        "memory_mb" => w.memory_mb = number(key, value, p).unwrap_or(w.memory_mb),
        "min_free_mb" => w.min_free_mb = number(key, value, p).unwrap_or(w.min_free_mb),
        _ => {} // another version's, left alone
    }
}

/// Every key of Huragok's own scope these settings read; with Vergil's ([`vergil::Settings::KEYS`]), every key
/// `huragok setting` and the window take ([`known`]).
pub const KEYS: &[&str] = &[
    "servers_folder",
    "name",
    "restarts.warn_seconds",
    "restarts.backoff_seconds",
    "restarts.faulted_retry_minutes",
    "restarts.after_game_seconds",
    "restarts.good_run_seconds",
    "restarts.max_failures",
    "restarts.ready_seconds",
    "restarts.empty_seconds",
    "restarts.daily_restart",
    "restarts.min_uptime_seconds",
    "restarts.reclaimer_update",
    "restarts.mod_update",
    "process.stop_timeout",
    "process.priority",
    "keepalive.hang_seconds",
    "keepalive.check_seconds",
    "keepalive.act",
    "watchdog.mode",
    "watchdog.report_minutes",
    "watchdog.dead",
    "watchdog.drop_players",
    "watchdog.drop_share",
    "watchdog.drop_left",
    "watchdog.no_joins",
    "watchdog.no_joins_connections",
    "watchdog.no_joins_minutes",
    "watchdog.stuck",
    "watchdog.stuck_minutes",
    "watchdog.slow",
    "watchdog.slow_share",
    "watchdog.slow_minutes",
    "watchdog.slow_window_minutes",
    "watchdog.very_slow",
    "watchdog.very_slow_share",
    "watchdog.very_slow_minutes",
    "watchdog.memory",
    "watchdog.memory_mb",
    "watchdog.min_free_mb",
    "stats.relay",
    "updates.beta",
    "updates.auto",
    "window.sound",
    "window.boot",
];

/// Whether the code reads a key of Huragok's own scope: these settings' or Vergil's.
pub fn known(key: &str) -> bool {
    KEYS.contains(&key) || vergil::Settings::KEYS.contains(&key)
}

/// How many single-character edits turn one word into the other (Levenshtein's distance).
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (last + usize::from(ca != *cb)).min(row[j] + 1).min(here + 1);
            last = here;
        }
    }
    row[b.len()]
}

/// The keys the code reads that a key it doesn't read is close to (a typo, the table or the name left off, the other
/// table's), nearest first, three at most.
pub fn close_to(key: &str) -> Vec<&'static str> {
    let key = key.trim().to_lowercase();
    let name = key.rsplit('.').next().unwrap_or(&key).to_string();
    let mut close: Vec<(usize, &'static str)> = KEYS
        .iter()
        .chain(vergil::Settings::KEYS)
        .filter_map(|known| {
            let distance = edits(&key, known);
            let own_name = known.rsplit('.').next().unwrap_or(known);
            let near = distance <= 2.max(key.chars().count() / 4)
                || (name.chars().count() >= 3 && (own_name == name || own_name.starts_with(&name) || known.starts_with(&key)));
            near.then_some((distance, *known))
        })
        .collect();
    close.sort();
    close.into_iter().take(3).map(|(_, known)| known).collect()
}

/// Why a key the code doesn't read is refused, naming the close ones; `None` for a key it reads.
pub fn unknown(key: &str) -> Option<String> {
    let key = key.trim();
    if known(key) {
        return None;
    }
    let close = close_to(key);
    let near = match close.as_slice() {
        [] => String::new(),
        [one] => format!(": did you mean {one}?"),
        [several @ .., last] => format!(": did you mean {} or {last}?", several.join(", ")),
    };
    Some(format!("'{key}' isn't one of Huragok's settings{near} (`huragok settings` lists the main ones; the guide has every one)"))
}

impl Settings {
    /// From Huragok's own rows (`key`, JSON `value`).
    pub fn from_rows(rows: &[(String, String)]) -> Settings {
        let mut settings = Settings::default();
        let mut problems = Vec::new();
        for (key, text) in rows {
            let Ok(value) = serde_json::from_str::<Value>(text) else {
                problems.push(format!("the setting {key} isn't JSON ({text:.40}); its default is used"));
                continue;
            };
            let p = &mut problems;
            let r = &mut settings.restarts;
            match key.as_str() {
                "servers_folder" => match value.as_str() {
                    Some(path) if !path.trim().is_empty() => settings.servers_folder = Some(PathBuf::from(path)),
                    Some(_) | None if value.is_null() => {}
                    _ => p.push(wrong(key, &value, "a folder")),
                },
                "name" => match value.as_str() {
                    Some(name) if !name.trim().is_empty() => settings.name = name.trim().to_string(),
                    _ => p.push(wrong(key, &value, "a name")),
                },
                "restarts.warn_seconds" => r.warn_seconds = seconds_list(key, &value, p).unwrap_or(r.warn_seconds.clone()),
                "restarts.backoff_seconds" => {
                    r.backoff_seconds = seconds_list(key, &value, p).unwrap_or(r.backoff_seconds.clone())
                }
                "restarts.faulted_retry_minutes" => {
                    let before = r.faulted_retry_minutes.clone();
                    r.faulted_retry_minutes = seconds_list(key, &value, p).unwrap_or(before.clone());
                    let problems = superintendent::Config { restarts: r.clone(), ..Default::default() }.problems();
                    if !problems.is_empty() {
                        p.extend(problems.into_iter().map(|why| format!("{why}; its default is used")));
                        r.faulted_retry_minutes = before;
                    }
                }
                "restarts.after_game_seconds" => r.after_game_seconds = number(key, &value, p).unwrap_or(r.after_game_seconds),
                "restarts.good_run_seconds" => r.good_run_seconds = number(key, &value, p).unwrap_or(r.good_run_seconds),
                "restarts.max_failures" => {
                    let max = number(key, &value, p).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
                    r.max_failures = max.unwrap_or(r.max_failures);
                }
                "restarts.ready_seconds" => r.ready_seconds = number(key, &value, p).unwrap_or(r.ready_seconds),
                "restarts.empty_seconds" => r.empty_seconds = number(key, &value, p).unwrap_or(r.empty_seconds),
                "restarts.daily_restart" => settings.daily_restart = daily(key, &value, p).unwrap_or(settings.daily_restart),
                "restarts.min_uptime_seconds" => {
                    let w = &mut settings.watchdog;
                    w.min_uptime_seconds = number(key, &value, p).unwrap_or(w.min_uptime_seconds);
                }
                "process.stop_timeout" => settings.stop_timeout = number(key, &value, p).unwrap_or(settings.stop_timeout),
                "process.priority" => settings.priority = priority(key, &value, p).unwrap_or(settings.priority),
                "keepalive.hang_seconds" => {
                    let k = &mut settings.keepalive;
                    k.hang_seconds = number(key, &value, p).unwrap_or(k.hang_seconds);
                }
                "keepalive.check_seconds" => {
                    let k = &mut settings.keepalive;
                    k.check_seconds = number(key, &value, p).filter(|n| *n > 0).unwrap_or(k.check_seconds);
                }
                "keepalive.act" => settings.keepalive.act = flag(key, &value, p).unwrap_or(settings.keepalive.act),
                key if key.starts_with("watchdog.") => watchdog_key(&mut settings.watchdog, key, &value, p),
                "stats.relay" => settings.stats_relay = flag(key, &value, p).unwrap_or(settings.stats_relay),
                "updates.beta" => settings.updates_beta = flag(key, &value, p).unwrap_or(settings.updates_beta),
                "updates.auto" => settings.updates_auto = flag(key, &value, p).unwrap_or(settings.updates_auto),
                "window.sound" => settings.window_sound = flag(key, &value, p).unwrap_or(settings.window_sound),
                "window.boot" => settings.window_boot = boot_mode(key, &value, p).unwrap_or(settings.window_boot),
                "restarts.reclaimer_update" => {
                    settings.reclaimer_update = update_restart(key, &value, p).unwrap_or(settings.reclaimer_update)
                }
                "restarts.mod_update" => settings.mod_update = update_restart(key, &value, p).unwrap_or(settings.mod_update),
                _ => {} // another part's, or a key this version doesn't know: left alone
            }
        }
        settings.problems = problems;
        settings
    }
}

/// What kind of value a setting the window edits takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// On or off.
    Flag,
    /// A few words.
    Text,
    /// A time of day, `04:00`, or none (empty).
    Time,
    /// One of a few words.
    Choice(&'static [&'static str]),
    /// Whole numbers, `5, 10, 30`.
    List,
    /// A whole number.
    Number,
}

impl Kind {
    /// Its word, for the window.
    pub const fn word(self) -> &'static str {
        match self {
            Kind::Flag => "flag",
            Kind::Text => "text",
            Kind::Time => "time",
            Kind::Choice(_) => "choice",
            Kind::List => "list",
            Kind::Number => "number",
        }
    }
}

/// One of Huragok's own settings the host sees and changes (the Huragok page, `huragok setting`): its key, its title,
/// what it means in plain words, what it takes, and when a change is in force.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    /// The key (`stats.relay`).
    pub key: &'static str,
    /// A few words.
    pub title: &'static str,
    /// What it means.
    pub meaning: &'static str,
    /// What it takes.
    pub kind: Kind,
    /// Its default, as it's typed.
    pub default: &'static str,
    /// When a change is in force.
    pub when: &'static str,
}

/// What `check` and the settings page say of a priority this Huragok can't give its servers (`None` when it can, or
/// for `off`): above normal on Linux and macOS without root, realtime on Windows without administrator
/// (`process::Priority::unavailable`; decided 22 December 2026).
pub fn priority_unavailable(level: Option<process::Priority>) -> Option<String> {
    let level = level?;
    level.unavailable().map(|why| format!("{} can't be given on this computer: {why}", level.word()))
}

/// Process priorities, as `process.priority` takes them.
const PRIORITIES: &[&str] = &["off", "idle", "below_normal", "normal", "above_normal", "high", "realtime"];

/// Huragok's own settings the host should see (D12: a select few), in the order the Huragok page lists them.
pub const SHOWN: [Shown; 21] = [
    Shown {
        key: "stats.relay",
        title: "The stats relay",
        meaning: "Huragok stands between each server and the stats service, so every game's report is kept: Discord's game posts, /stats and the leaderboards come from it. Off, each server reports straight to the stats service and Huragok gets nothing new.",
        kind: Kind::Flag,
        default: "true",
        when: "as each server next starts",
    },
    Shown {
        key: "name",
        title: "The Superintendent's name",
        meaning: "Who the Superintendent is to players: the name its lines in game speak as.",
        kind: Kind::Text,
        default: "Superintendent",
        when: "at once",
    },
    Shown {
        key: "restarts.daily_restart",
        title: "Daily restart",
        meaning: "Every server restarts once a day at this time, on this computer's clock (04:00); empty for none. A server's own, on the Servers page, goes over it.",
        kind: Kind::Time,
        default: "",
        when: "at once",
    },
    Shown {
        key: "process.priority",
        title: "The servers' priority",
        meaning: if cfg!(windows) {
            "How much of the computer the servers' games get when it's busy: high by default, so the games don't lag; off leaves them as they start. A server's own goes over it."
        } else {
            "How much of the computer the servers' games get when it's busy: normal by default, as above normal needs root here (or on Linux CAP_SYS_NICE); off leaves them as they start. A server's own goes over it."
        },
        kind: Kind::Choice(PRIORITIES),
        default: process::Priority::DEFAULT.word(),
        when: "within a minute",
    },
    Shown {
        key: "restarts.warn_seconds",
        title: "The countdown",
        meaning: "When players on are warned before a restart or a stop, in seconds before it (300, 180, 60, 30).",
        kind: Kind::List,
        default: "300, 180, 60, 30",
        when: "from the next countdown",
    },
    Shown {
        key: "keepalive.act",
        title: "Restart a server that stops answering",
        meaning: "A server whose game stops answering is restarted (on), or only said (off).",
        kind: Kind::Flag,
        default: "true",
        when: "at once",
    },
    Shown {
        key: "watchdog.mode",
        title: "The watchdog",
        meaning: "When a server is unwell (crashing, nobody able to join, using too much memory), the watchdog acts on it (act) or only says what it would have done (watch).",
        kind: Kind::Choice(&["act", "watch"]),
        default: "act",
        when: "at once",
    },
    Shown {
        key: "watchdog.min_free_mb",
        title: "This computer's free memory",
        meaning: "When the memory this whole computer still has for programs (Task Manager's Available) goes under this many MB, Huragok warns once in the log (servers may slow down or crash); it never restarts anything for it, and warns again only after it has been back over a tenth above it. 0: never checked.",
        kind: Kind::Number,
        default: "1024",
        when: "within a minute",
    },
    Shown {
        key: "automod.enabled",
        title: "Vergil's word rules",
        meaning: "Vergil reads chat for the word rules and gives their steps (on), or reads nothing (off). The commands work either way.",
        kind: Kind::Flag,
        default: "true",
        when: "at once",
    },
    Shown {
        key: "automod.dry_run",
        title: "Word rules: only record",
        meaning: "Vergil records what the word rules would have done, and does nothing in game: for trying new rules out.",
        kind: Kind::Flag,
        default: "false",
        when: "at once",
    },
    Shown {
        key: "automod.check_names",
        title: "Names checked",
        meaning: "A player whose name is banned, or holds a word of a rule that checks names, is kicked as they join until they change it.",
        kind: Kind::Flag,
        default: "true",
        when: "at once",
    },
    Shown {
        key: "balance.keep",
        title: "Never moved by team balance",
        meaning: "Players team balance never moves, by their player IDs (64 letters and digits each), separated by spaces. A player's card on the Players page puts them on it and takes them off too, as !keepteam does. The ranks from balance.keep_rank up are never moved anyway. Each server's team balance is switched on on the Servers page.",
        kind: Kind::Text,
        default: "",
        when: "at once",
    },
    Shown {
        key: "balance.keep_rank",
        title: "Never moved by team balance, by rank",
        meaning: "The lowest rank team balance never moves: players of this rank or above stay on their team. A server's own admins (its dedicated.toml's) are never moved either.",
        kind: Kind::Choice(&["member", "probationary", "moderator", "admin", "faculty", "host"]),
        default: "admin",
        when: "at once",
    },
    Shown {
        key: "commands.prefix",
        title: "What commands start with",
        meaning: "What players type before a command in game (!help).",
        kind: Kind::Text,
        default: "!",
        when: "at once",
    },
    Shown {
        key: "source.url",
        title: "Where Huragok's source is",
        meaning: "The link !source gives everyone in game, with Huragok's licence: where its source code is published. The original Huragok's by default; a modified Huragok gives its own.",
        kind: Kind::Text,
        default: lore::credits::SOURCE,
        when: "at once",
    },
    Shown {
        key: "updates.auto",
        title: "Install Huragok's updates by itself",
        meaning: "A new version of Huragok installs itself at a quiet moment (on); or it's said in the log, here and on Discord, and waits for Install or `huragok update` (off). Either way the servers keep running, and a version that doesn't start within 2 minutes is put back.",
        kind: Kind::Flag,
        default: "false",
        when: "at the next look (hourly)",
    },
    Shown {
        key: "updates.beta",
        title: "Huragok's betas",
        meaning: "Betas (GitHub's pre-releases) are offered too (on); or only full releases (off). For test installs: a live host leaves it off.",
        kind: Kind::Flag,
        default: "false",
        when: "at the next look (hourly)",
    },
    Shown {
        key: "restarts.reclaimer_update",
        title: "Restart for a Project Reclaimer update",
        meaning: "A server that updates itself (auto_update in its dedicated.toml) and is behind a new Project Reclaimer release restarts after its game (after_game) or once nobody is on (when_empty), so it installs the release as it starts; its players are told why. A server's own, on the Servers page, goes over it.",
        kind: Kind::Choice(UPDATE_WHENS),
        default: "after_game",
        when: "for the next release",
    },
    Shown {
        key: "restarts.mod_update",
        title: "Restart for a mod update",
        meaning: "A server whose downloaded mod update can't go in while its map is in use has its game restarted after the game (after_game) or once nobody is on (when_empty); its players are told why. A server's own, on the Servers page, goes over it.",
        kind: Kind::Choice(UPDATE_WHENS),
        default: "after_game",
        when: "for the next mod update",
    },
    Shown {
        key: "window.sound",
        title: "Sounds in the window",
        meaning: "The alert sound as an alert comes (a crash, a FAULTED server, a server restarted again and again, a call for staff): Huragok's own, Two lamps (two bell notes going up), or your own WAV (Art and sounds), played by this computer's own player, one at a time. Off keeps the window quiet.",
        kind: Kind::Flag,
        default: "true",
        when: "at once",
    },
    Shown {
        key: "window.boot",
        title: "The window's boot",
        meaning: "What plays as the window opens: full (Huragok's three parts, then the check: about 10 s), quick (the check alone: about 3 s) or off (the window at once). The check is real: the service and its connection, the database, each server, the Discord bot, open warnings. Any key or a click skips it. The very first start plays the full boot whatever this says.",
        kind: Kind::Choice(crate::clearance::Mode::WORDS),
        default: "full",
        when: "as the window next opens",
    },
];

/// A server's own settings Huragok keeps (the Servers page, `huragok server set`): never the server's own files.
pub const SERVER_SHOWN: [Shown; 6] = [
    Shown {
        key: "autostart",
        title: "Starts with Huragok",
        meaning: "Started when Huragok starts, and kept up (on); or only started when asked (off).",
        kind: Kind::Flag,
        default: "true",
        when: "at once",
    },
    Shown {
        key: "daily_restart",
        title: "Its daily restart",
        meaning: "This server's own time to restart each day (04:00), over Huragok's; none for no daily restart; empty for Huragok's.",
        kind: Kind::Time,
        default: "",
        when: "at once",
    },
    Shown {
        key: "priority",
        title: "Its priority",
        meaning: "How much of the computer this server's game gets, over Huragok's; empty for Huragok's.",
        kind: Kind::Choice(PRIORITIES),
        default: "",
        when: "within a minute",
    },
    Shown {
        key: "reclaimer_update",
        title: "Its restart for a Project Reclaimer update",
        meaning: "After its game (after_game) or once nobody is on (when_empty), over Huragok's; empty for Huragok's.",
        kind: Kind::Choice(UPDATE_WHENS),
        default: "",
        when: "for the next release",
    },
    Shown {
        key: "mod_update",
        title: "Its restart for a mod update",
        meaning: "After its game (after_game) or once nobody is on (when_empty), over Huragok's; empty for Huragok's.",
        kind: Kind::Choice(UPDATE_WHENS),
        default: "",
        when: "for the next mod update",
    },
    Shown {
        key: "team_balance",
        title: "Team balance",
        meaning: "Vergil evens its teams (on): when the biggest team has 2 more players than the smallest for a minute, it moves one player at a time from the biggest to the smallest, dead players first, then the newest; never anyone of balance.keep_rank or above (admins, unless you change it), the server's own admins or anyone on the keep list (balance.keep), nobody twice in 5 minutes. Off until turned on. A server whose own dedicated.toml has round_balance on evens its own teams, and Vergil's stays out of it.",
        kind: Kind::Flag,
        default: "false",
        when: "at once",
    },
];

/// Text, or a word in its place when it's empty.
pub trait IfEmpty {
    /// `self`, or `word` when it's empty.
    fn if_empty(self, word: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, word: &str) -> String {
        if self.is_empty() { word.to_string() } else { self }
    }
}

/// The setting shown for a key (Huragok's own, or a server's with `server`).
pub fn shown(key: &str, server: bool) -> Option<&'static Shown> {
    let list: &[Shown] = if server { &SERVER_SHOWN } else { &SHOWN };
    list.iter().find(|shown| shown.key == key)
}

/// A stored value (JSON) as it's typed: `true`, `04:00`, `5, 10, 30`; `""` for none.
pub fn typed(json: &str) -> String {
    match serde_json::from_str::<Value>(json) {
        Ok(Value::String(text)) => text,
        Ok(Value::Null) => String::new(),
        Ok(Value::Array(items)) => items.iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", "),
        Ok(other) => other.to_string(),
        Err(_) => json.to_string(),
    }
}

/// What's typed for a setting as the JSON it's kept as, checked against what it takes (as a sentence when it isn't).
/// `none` is a server's daily restart turned off (`null`).
pub fn value_of(shown: &Shown, text: &str) -> Result<Value, String> {
    let text = text.trim();
    let title = shown.title;
    match shown.kind {
        Kind::Flag => match text.to_lowercase().as_str() {
            "true" | "on" | "yes" => Ok(Value::Bool(true)),
            "false" | "off" | "no" => Ok(Value::Bool(false)),
            _ => Err(format!("{title} is on or off, not \"{text}\".")),
        },
        Kind::Text if text.is_empty() => Err(format!("{title} can't be empty.")),
        Kind::Text => Ok(Value::String(text.to_string())),
        Kind::Time if text.is_empty() || text.eq_ignore_ascii_case("none") => Ok(Value::Null),
        Kind::Time => match DailyTime::parse(text) {
            Ok(_) => Ok(Value::String(text.to_string())),
            Err(why) => Err(format!("{title}: {why}.")),
        },
        Kind::Choice(words) => match words.iter().find(|word| word.eq_ignore_ascii_case(text)) {
            Some(word) => Ok(Value::String((*word).to_string())),
            None => Err(format!("{title} is one of {}, not \"{text}\".", words.join(", "))),
        },
        Kind::List => {
            let numbers: Result<Vec<u64>, _> = text.split([',', ' ']).filter(|n| !n.is_empty()).map(str::parse::<u64>).collect();
            match numbers {
                Ok(numbers) if !numbers.is_empty() => Ok(Value::from(numbers)),
                _ => Err(format!("{title} is whole numbers of seconds, like 60, 30, 10.")),
            }
        }
        Kind::Number => text.parse::<u64>().map(Value::from).map_err(|_| format!("{title} is a whole number, not \"{text}\".")),
    }
}

impl ServerSettings {
    /// From a server's rows.
    pub fn from_rows(rows: &[(String, String)]) -> ServerSettings {
        let mut settings = ServerSettings::default();
        let mut problems = Vec::new();
        for (key, text) in rows {
            let Ok(value) = serde_json::from_str::<Value>(text) else {
                problems.push(format!("the setting {key} isn't JSON ({text:.40}); its default is used"));
                continue;
            };
            let p = &mut problems;
            match key.as_str() {
                "autostart" => settings.autostart = flag(key, &value, p).unwrap_or(settings.autostart),
                "daily_restart" => settings.daily_restart = daily(key, &value, p).or(settings.daily_restart),
                "priority" => settings.priority = priority(key, &value, p).or(settings.priority),
                "reclaimer_update" => settings.reclaimer_update = update_restart(key, &value, p).or(settings.reclaimer_update),
                "mod_update" => settings.mod_update = update_restart(key, &value, p).or(settings.mod_update),
                "team_balance" => settings.team_balance = flag(key, &value, p).unwrap_or(settings.team_balance),
                _ => {}
            }
        }
        settings.problems = problems;
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn only_changed_values_are_stored_and_the_rest_are_the_defaults() {
        let settings = Settings::from_rows(&[]);
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.restarts, Restarts::default());
        // High on Windows, normal on Linux and macOS, where above normal needs root (decided 22 December 2026)
        let default = if cfg!(windows) { process::Priority::High } else { process::Priority::Normal };
        assert_eq!(settings.priority, Some(default));
        let shown = shown("process.priority", false).unwrap();
        assert_eq!(shown.default, default.word());
        assert_eq!(shown.meaning.contains("high by default"), cfg!(windows), "{}", shown.meaning);
    }

    #[test]
    fn each_key_reads_its_table_and_name() {
        let settings = Settings::from_rows(&rows(&[
            ("servers_folder", r#""D:\\Servers""#),
            ("restarts.backoff_seconds", "[1, 2]"),
            ("restarts.max_failures", "3"),
            ("restarts.daily_restart", r#""04:00""#),
            ("process.stop_timeout", "10"),
            ("process.priority", r#""off""#),
            ("keepalive.act", "false"),
            ("watchdog.mode", r#""watch""#),
            ("discord.token_channel", "1"), // someone else's
        ]));
        assert_eq!(settings.servers_folder, Some(PathBuf::from(r"D:\Servers")));
        assert_eq!(settings.restarts.backoff_seconds, [1, 2]);
        assert_eq!(settings.restarts.max_failures, 3);
        assert_eq!(settings.daily_restart, DailyTime::parse("04:00").unwrap());
        assert_eq!(settings.stop_timeout, 10);
        assert_eq!(settings.priority, None);
        assert!(!settings.keepalive.act);
        assert_eq!(settings.watchdog.mode, watchdog::Mode::Watch);
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
    }

    #[test]
    fn a_value_that_doesnt_read_is_said_and_its_default_used() {
        let settings = Settings::from_rows(&rows(&[
            ("restarts.backoff_seconds", r#""soon""#),
            ("restarts.faulted_retry_minutes", "[0]"),
            ("restarts.daily_restart", r#""25:00""#),
            ("process.priority", r#""turbo""#),
            ("name", "not json"),
        ]));
        assert_eq!(settings.restarts, Restarts::default());
        assert_eq!(settings.daily_restart, None);
        assert_eq!(settings.priority, Some(process::Priority::DEFAULT));
        assert_eq!(settings.problems.len(), 5, "{:?}", settings.problems);
        assert!(settings.problems.iter().all(|problem| problem.contains("default")));
    }

    #[test]
    fn updates_are_off_and_their_restarts_after_the_game_unless_set_and_a_servers_own_goes_over_huragoks() {
        // D25: beta off, auto off, both restarts after the game
        let settings = Settings::from_rows(&[]);
        assert!(!settings.updates_beta && !settings.updates_auto);
        assert_eq!((settings.reclaimer_update, settings.mod_update), (When::AfterGame, When::AfterGame));
        let set = Settings::from_rows(&rows(&[
            ("updates.beta", "true"),
            ("updates.auto", "true"),
            ("restarts.reclaimer_update", r#""when_empty""#),
            ("restarts.mod_update", r#""now""#),
        ]));
        assert!(set.updates_beta && set.updates_auto);
        assert_eq!((set.reclaimer_update, set.mod_update), (When::WhenEmpty, When::AfterGame), "a word it doesn't take: the default");
        assert_eq!(set.problems.len(), 1, "{:?}", set.problems);
        assert!(set.problems[0].contains("after_game or when_empty"));
        let own = ServerSettings::from_rows(&rows(&[("reclaimer_update", r#""after_game""#), ("mod_update", r#""when_empty""#)]));
        assert_eq!((own.reclaimer_update, own.mod_update), (Some(When::AfterGame), Some(When::WhenEmpty)));
        assert_eq!(ServerSettings::default().mod_update, None, "Huragok's unless its own is set");
        let mod_update = shown("restarts.mod_update", false).unwrap();
        assert_eq!(value_of(mod_update, "when_empty").unwrap(), Value::String("when_empty".into()));
        assert!(value_of(mod_update, "soon").is_err());
        assert!(shown("mod_update", true).is_some() && shown("reclaimer_update", true).is_some(), "the Servers page shows both");
    }

    #[test]
    fn each_watchdog_case_and_its_numbers_are_read_and_one_that_doesnt_read_keeps_its_default() {
        let set = Settings::from_rows(&rows(&[
            ("watchdog.report_minutes", "0"),
            ("watchdog.dead", r#""act""#),
            ("watchdog.drop_players", "12"),
            ("watchdog.drop_share", "0.75"),
            ("watchdog.drop_left", "2"),
            ("watchdog.no_joins", r#""watch""#),
            ("watchdog.no_joins_connections", "5"),
            ("watchdog.no_joins_minutes", "10"),
            ("watchdog.stuck", r#""act""#),
            ("watchdog.stuck_minutes", "6"),
            ("watchdog.slow", r#""act""#),
            ("watchdog.slow_share", "0.5"),
            ("watchdog.slow_minutes", "4"),
            ("watchdog.slow_window_minutes", "8"),
            ("watchdog.very_slow", r#""actnow""#),
            ("watchdog.very_slow_share", "0.8"),
            ("watchdog.very_slow_minutes", "2"),
            ("watchdog.memory", r#""act""#),
            ("watchdog.memory_mb", "6000"),
        ]));
        assert!(set.problems.is_empty(), "{:?}", set.problems);
        let expected = watchdog::Settings {
            report_minutes: 0,
            dead: watchdog::Action::Act,
            drop_players: 12,
            drop_share: 0.75,
            drop_left: 2,
            no_joins: watchdog::Action::Watch,
            no_joins_connections: 5,
            no_joins_minutes: 10,
            stuck: watchdog::Action::Act,
            stuck_minutes: 6,
            slow: watchdog::Action::Act,
            slow_share: 0.5,
            slow_minutes: 4,
            slow_window_minutes: 8,
            very_slow: watchdog::Action::ActNow,
            very_slow_share: 0.8,
            very_slow_minutes: 2,
            memory: watchdog::Action::Act,
            memory_mb: 6000,
            ..watchdog::Settings::default()
        };
        assert_eq!(set.watchdog, expected);
        // Wrong words, shares past 1, negative numbers: said, and the default kept
        let wrong = Settings::from_rows(&rows(&[
            ("watchdog.dead", r#""restart""#),
            ("watchdog.drop_share", "1.5"),
            ("watchdog.slow_share", r#""half""#),
            ("watchdog.stuck_minutes", "-1"),
            ("watchdog.memory_mb", "1.5"),
        ]));
        assert_eq!(wrong.watchdog, watchdog::Settings::default());
        assert_eq!(wrong.problems.len(), 5, "{:?}", wrong.problems);
        assert!(wrong.problems[0].contains("watch, act or actnow") && wrong.problems[1].contains("a share from 0 to 1"), "{:?}", wrong.problems);
    }

    #[test]
    fn every_key_listed_is_read_and_one_nothing_reads_is_refused_naming_the_close_ones() {
        // Each listed key takes a value that isn't one of its kind as a problem: it's read (by these settings or Vergil's)
        for key in KEYS {
            let read = Settings::from_rows(&rows(&[(key, "[[[]]]")]));
            assert_eq!(read.problems.len(), 1, "{key}: {:?}", read.problems);
        }
        for shown in &SHOWN {
            assert!(known(shown.key), "the window's {} is one the code reads", shown.key);
        }
        assert!(known("automod.forget_after_days") && known("watchdog.dead") && known("updates.auto"));
        assert_eq!(unknown("stats.relay"), None);
        // A typo, a key without its table, the wrong table: the close ones named
        let typo = unknown("stats.realy").unwrap();
        assert!(typo.contains("'stats.realy' isn't one of Huragok's settings: did you mean stats.relay?"), "{typo}");
        assert_eq!(close_to("dead"), ["watchdog.dead"]);
        assert_eq!(close_to("watchdog.memory_gb").first(), Some(&"watchdog.memory_mb"));
        assert!(close_to("restarts.prefix").contains(&"commands.prefix"), "{:?}", close_to("restarts.prefix"));
        let nothing = unknown("frobnicate").unwrap();
        assert!(nothing.ends_with("isn't one of Huragok's settings (`huragok settings` lists the main ones; the guide has every one)"), "{nothing}");
    }

    /// The audit of 7 December 2026, I8: a mistyped setting's refusal says the guide has every one, which it didn't
    /// (15 keys, the moderators' 1-day kick limit among them). Its section on Huragok's own settings names every key the
    /// code reads, and every server's own where it says which they are.
    #[test]
    fn the_guide_names_every_setting_the_code_reads_and_every_servers_own_one() {
        let guide = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide.md")).unwrap().replace("\r\n", "\n");
        let start = guide.find("## Huragok's own settings").expect("its section");
        let section = &guide[start..start + guide[start..].find("\n## Updates").expect("the next section")];
        let missing: Vec<&str> = KEYS.iter().chain(vergil::Settings::KEYS).filter(|key| !section.contains(&format!("`{key}`"))).copied().collect();
        assert!(missing.is_empty(), "the guide's settings don't name {missing:?}");
        let own = &section[section.find("A server's own are").expect("the server's own")..];
        let own = &own[..own.find("\n\n").unwrap_or(own.len())];
        for shown in SERVER_SHOWN {
            assert!(own.contains(&format!("`{}`", shown.key)), "{own}");
        }
    }

    #[test]
    fn a_servers_own_settings_go_over_huragoks() {
        let own = ServerSettings::from_rows(&rows(&[
            ("autostart", "false"),
            ("daily_restart", "null"),
            ("priority", r#""normal""#),
        ]));
        assert!(!own.autostart);
        assert_eq!(own.daily_restart, Some(None));
        assert_eq!(own.priority, Some(Some(process::Priority::Normal)));
        assert_eq!(ServerSettings::from_rows(&[]), ServerSettings::default());
        // Team balance (P19): off for each server until turned on
        assert!(!ServerSettings::default().team_balance);
        assert!(ServerSettings::from_rows(&rows(&[("team_balance", "true")])).team_balance);
        assert!(shown("team_balance", true).is_some_and(|s| s.kind == Kind::Flag && s.default == "false"));
    }
}
