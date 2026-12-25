//! Who the server says acted, as it announces a kick, ban, mute or pardon (the Python version's `who.py` and
//! `reach.py`):
//!
//! ```text
//!   "Alice (RCON)", "RCON"    through the console: Huragok, Vergil, a console tool (the name is whoever it acted for)
//!   "Alice"                   an admin's own command in the game (/ban)
//!   "vote", "Server", "time"  a vote; the server itself; a mute running out
//! ```
//!
//! Moderation is every server's (C2): whoever gives a kick, ban, mute or pardon, it reaches every server. Only a
//! vote's kick and the server's own stay on the server they happened on: nobody acted.

/// What the server adds to a name that acted through the console.
pub const CONSOLE: &str = " (RCON)";

/// Who acted, as the server names them, when nobody did: a vote, the server itself, a mute's time running out.
const NOBODY: [&str; 3] = ["vote", "server", "time"];

/// Whether the server says an action came through the console: "Alice (RCON)" or "RCON".
pub fn through_console(by: &str) -> bool {
    let text = by.trim();
    text == "RCON" || text.ends_with("(RCON)")
}

/// [`through_console`], for an action announced as it happens: not when a player on that server is called all of
/// `by`. Players pick their own names, and one called "Mallory (RCON)" whose own /ban read as the console's would put
/// it on every server whatever their rank (`who.py:247`).
pub fn from_console<'a>(by: &str, names_on_server: impl IntoIterator<Item = &'a str>) -> bool {
    let text = by.trim();
    through_console(text) && !names_on_server.into_iter().any(|name| name.trim() == text)
}

/// The name that acted, without the console's mark: "Alice (RCON)" is Alice.
pub fn acting_name(by: &str) -> &str {
    by.strip_suffix(CONSOLE).unwrap_or(by)
}

/// Who acted, as players read it: "Alice", not "Alice (RCON)"; "the console", "a vote", "the server", "an admin".
pub fn who(by: &str) -> String {
    match acting_name(by).trim() {
        "" => "an admin".to_owned(),
        "RCON" => "the console".to_owned(),
        "vote" => "a vote".to_owned(),
        "Server" => "the server".to_owned(),
        other => other.to_owned(),
    }
}

/// Whether someone acted (an admin in game, the console, a command, Vergil), not a vote or the server itself.
pub fn by_a_person(by: &str) -> bool {
    let text = acting_name(by).trim().to_lowercase();
    !text.is_empty() && !NOBODY.contains(&text.as_str())
}
