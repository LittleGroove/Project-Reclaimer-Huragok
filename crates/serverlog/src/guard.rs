//! The guard over what's read here (D31): the server.log reader and the output reader, the versions each was
//! verified against, and the lines whose words they don't know.
//!
//! Most lines are the engine's own (`[capture]`, `[ui]`, `[c11]`…), new ones in every release, and none is read: a
//! tag nobody reads is no news. What the guard watches is the lines Huragok does read. Each kind starts with fixed
//! words (its anchor); one that starts so and still reads as nothing is in words this Huragok doesn't know, and says
//! so as an [`Unexpected`]: the line is passed over (never guessed at), the reader marks itself unverified, and a
//! warning says it needs an update. Only the anchor is said, never the line (it can hold addresses and player IDs).
//!
//! Verified against Project Reclaimer 0.10.12 on 2 December 2026 (`design/surface-guards.md`): every server.log and
//! console line of a server of its own on this PC, through starts, a headless player joining, playing, being kicked,
//! banned and refused, and every line of a test install's 0.10.x logs that starts with an anchor. And against 0.10.15 on 23
//! December 2026: every line of a hidden test server's four runs (a headless player, the console's commands, a kick,
//! a ban refused, combat bots, a five-game ballot), none of a kind it reads in words it doesn't know. 0.10.13 added a
//! start line before the first (`Project Reclaimer 0.10.15, server started …`, still the program's version first),
//! `[clock]` lines, a leave's "; was on foot", and keeps older logs compressed beside server.log
//! (`server.log.<date>_<time>.gz`), which no reader opens: the tail follows server.log through `server.previous.log`
//! and `server.log.old` as before ([`crate::ROTATED`]).

use surfaces::{Reader, Unexpected, Version};

/// The server.log reader.
pub static LOG_READER: Reader = Reader {
    id: "server.log",
    name: "server.log reader",
    reads: "each server's data/<server>/server.log",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// The output reader: the program's own console (`dedicated run`).
pub static OUTPUT_READER: Reader = Reader {
    id: "output",
    name: "output reader",
    reads: "the program's own console output (dedicated run)",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// server.log's lines Huragok reads, by their tag and the words they start with. `[maps]` lines are read only for
/// a map file opened (`<map> opens <path>`), never `<map>: opens once …`.
pub const LOG_ANCHORS: [(&str, &str); 12] = [
    ("server", "player #"),
    ("server", "a visit ("),
    ("server", "playlist lobby voting opened"),
    ("online", "connected to "),
    ("online", "taking joins"),
    ("rcon", ""), // every [rcon] line: a tool signing in, or a command echoed (`<address>[ as <by>]: <command>`)
    ("looks", "0x"),
    ("stats", "reporting to "),
    ("host", "services: "),
    ("maps", ""),
    ("runtime", "exception "),
    ("runtime", "the fault at "),
];

/// The console's lines Huragok reads, by the words they start with and words they hold.
pub const OUTPUT_ANCHORS: [(&str, &str); 5] = [
    ("[server] \"", "\" on port "),
    ("[server] \"", "\" stopped answering"),
    ("[server] \"", "\" stopped after "),
    ("[update] ", "Project Reclaimer"),
    ("[reload] ", "Configuration reloaded"),
];

/// A server.log line that read as nothing: `Some` when it's one of the kinds Huragok reads, in words it doesn't know.
/// `[looks]` lines are read only for "proved their identity".
pub fn unread_log_line(line: &str) -> Option<Unexpected> {
    let rest = line.trim_start();
    let close = rest.strip_prefix('[')?.find(']')?;
    let tag = &rest[1..=close];
    let body = rest[close + 2..].trim_start();
    let (_, anchor) = LOG_ANCHORS.iter().find(|(of, anchor)| *of == tag && body.starts_with(anchor))?;
    if tag == "looks" && !body.contains("proved their identity") {
        return None;
    }
    if tag == "maps" && (!body.contains(" opens ") || body.contains(": opens once")) {
        return None;
    }
    let shown = if tag == "rcon" || tag == "looks" || tag == "maps" { "" } else { anchor };
    Some(Unexpected::shape(if shown.is_empty() {
        format!("a [{tag}] line of a kind it reads, in words it doesn't know")
    } else {
        format!("a [{tag}] line starting \"{shown}\" in words it doesn't know")
    }))
}

/// A console line that read as nothing: `Some` when it's one of the kinds Huragok reads, in words it doesn't know.
pub fn unread_output_line(line: &str) -> Option<Unexpected> {
    let line = line.trim();
    let (start, holds) = OUTPUT_ANCHORS.iter().find(|(start, holds)| line.starts_with(start) && line.contains(holds))?;
    Some(Unexpected::shape(format!("a console line starting \"{}…{}\" in words it doesn't know", start.trim(), holds.trim())))
}
