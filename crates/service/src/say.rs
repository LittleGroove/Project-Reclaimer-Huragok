//! Every line the service says goes into the events table (05, E4), tagged with its part by where it comes from
//! (`lore::speaker`: the servers and their consoles are the Superintendent's, everything else Huragok's), and, run in
//! the foreground, onto the terminal: as it's stored, the secrets and what names this computer taken out
//! (`Store::event`). Text from servers and players never reaches the terminal with its control
//! characters (the Python version's `test_control_characters_from_players_and_servers_never_reach_the_terminal`).

use superintendent::{Level, Now};

use crate::store::{EventRow, Store};

/// Where a line comes from, for its part's tag (`lore::speaker`).
pub mod from {
    /// The state machine's lines and the fleet's.
    pub const SUPERINTENDENT: &str = "superintendent";
    /// The fleet: finding servers, their folders.
    pub const FLEET: &str = "superintendent::fleet";
    /// The watchdog, the keepalive and the restart-loop alert.
    pub const WATCHDOG: &str = "watchdog";
    /// The process backend's notes.
    pub const PROCESS: &str = "process";
    /// The console client.
    pub const RCON: &str = "rcon";
    /// The service itself: starting, stopping, the database.
    pub const SERVICE: &str = "huragok::service";
    /// Vergil: the players and moderation.
    pub const VERGIL: &str = "vergil";
    /// The Discord bot (Huragok's: the program's own).
    pub const DISCORD: &str = "huragok::discord";
    /// The warnings catalogue: a warning raised or cleared (Huragok's).
    pub const WARNINGS: &str = "huragok::warnings";
    /// Huragok's updates, and Project Reclaimer's releases and mod updates as they restart servers (Huragok's).
    pub const UPDATES: &str = "huragok::updates";
}

/// The word stored for a level.
pub const fn level_word(level: Level) -> &'static str {
    match level {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    }
}

/// Text as it may reach a terminal: every control character shown as `\u{..}`, never acted on.
pub fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.push_str(&c.escape_unicode().to_string());
        } else {
            out.push(c);
        }
    }
    out
}

/// One line to say.
#[derive(Clone, Debug)]
pub struct Line<'a> {
    /// Where it comes from (see [`from`]).
    pub target: &'a str,
    /// How much it matters.
    pub level: Level,
    /// The server it's about: its id and name.
    pub server: Option<(i64, &'a str)>,
    /// The kind stored (`log`, `start`, `crash`…).
    pub kind: &'a str,
    /// The line.
    pub text: &'a str,
    /// More, as JSON.
    pub data: Option<String>,
}

/// Says lines: into the events table, and onto the terminal when run in the foreground.
#[derive(Clone, Copy, Debug)]
pub struct Out {
    /// Lines go onto the terminal too (debug lines don't).
    pub echo: bool,
}

impl Out {
    /// Says one line.
    pub fn say(&self, store: &mut Store, now: &Now, line: Line<'_>) {
        let part = lore::speaker(line.target).persona().tag;
        let row = EventRow {
            time: now.wall.as_second(),
            part,
            level: level_word(line.level),
            server: line.server.map(|(id, _)| id),
            kind: line.kind.to_string(),
            text: line.text.to_string(),
            data: line.data,
        };
        let text = store.event(&row, line.server.map_or("", |(_, name)| name));
        if self.echo && line.level != Level::Debug {
            let local = now.zone.to_datetime(now.wall);
            let clock = format!("{:02}:{:02}:{:02}", local.hour(), local.minute(), local.second());
            let server = line.server.map(|(_, name)| format!("[{}] ", printable(name))).unwrap_or_default();
            let mark = match line.level {
                Level::Warning => "! ",
                Level::Error => "!! ",
                _ => "",
            };
            println!("{clock} {part} {server}{mark}{}", printable(&text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(printable("Bravo\u{1b}[2J"), "Bravo\\u{1b}[2J");
        assert_eq!(printable("a\nb\tc"), "a\\u{a}b\\u{9}c");
        assert_eq!(printable("Ünïcode ok"), "Ünïcode ok");
    }

    #[test]
    fn each_line_wears_its_parts_tag() {
        assert_eq!(lore::speaker(from::SUPERINTENDENT).persona().tag, "SUPT");
        assert_eq!(lore::speaker(from::FLEET).persona().tag, "SUPT");
        assert_eq!(lore::speaker(from::WATCHDOG).persona().tag, "SUPT");
        assert_eq!(lore::speaker(from::PROCESS).persona().tag, "SUPT");
        assert_eq!(lore::speaker(from::RCON).persona().tag, "SUPT");
        assert_eq!(lore::speaker(from::SERVICE).persona().tag, "HRGK");
        assert_eq!(lore::speaker(from::VERGIL).persona().tag, "VRGL");
    }
}
