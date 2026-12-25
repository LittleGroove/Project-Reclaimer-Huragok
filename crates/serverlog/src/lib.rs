// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! What a Project Reclaimer server writes, read line by line into typed events: its `server.log` (every kind of
//! line the Python version's `servers/logs.py` knew, as [`LogEvent`]) and its program's console (`dedicated run`'s
//! own supervisor, as [`ConsoleEvent`]). Ported from `logs.py` with what it learned (`design/carry-over.md`,
//! `design/inventory/superintendent.md` §5).
//!
//! ```text
//!   parse_log_line(line, version) -> Option<Parsed<LogEvent>>       // pure: one line in, at most one event out
//!   parse_console_line(line)      -> Option<Parsed<ConsoleEvent>>
//!   let mut tail = Tail::server_log(data_dir);   tail.poll() -> Vec<String>      // whole lines since the last poll
//!   let mut log = LogReader::server_log(data_dir);  log.poll() -> Vec<Parsed<LogEvent>>
//! ```
//!
//! Nothing here sleeps or spawns: the caller polls (the Python version did every second) and passes the events on.
//!
//! # The rules it keeps
//!
//! - **What someone typed is never the server's own line.** Lines of chat and players' commands are skipped, and
//!   lines echoing typed text (console commands, refused joins with a ban's reason, kicks) are matched before any of
//!   the server's own, so `say Host roster lost 99 of 99 …` can't restart a server. The order, and why, is in
//!   [`parse_log_line`]'s docs.
//! - **A line cut short is never glued to the next, and a piece of a line is never read as one** ([`Tail`]).
//! - **Rotation loses and doubles nothing:** `server.log.old` (0.9) and `server.previous.log` (0.10) are found by the
//!   file's identity, and files are opened with every share flag on Windows so the server can rotate them
//!   ([`open_shared`]).
//! - **Text stays text:** a player called `007` is a name, a playlist `1.10` isn't 1.1. Numbers are numbers.
//!
//! # Versions
//!
//! - 0.9.18: console commands echoed without who for (`RCON 127.0.0.1:60106: say …`); the fifth wrong password
//!   locks the address out, and the log says so ([`Lockout`]).
//! - 0.9.19-0.9.20, ODST: a player getting in says so in ODST's words (`ODST: player Bravo joined the game in
//!   progress`).
//! - 0.10.0: every line is tagged (`[server] `, `[rcon] `, `[online] `, `[looks] `, `[stats] `…), some in new words,
//!   some as 0.9's with a small first letter. A player is let in under a number with no name
//!   ([`LogEvent::Admitted`]), named once they prove who they are ([`LogEvent::Identified`]), and leaves by number
//!   ([`LogEvent::Left`], whose key [`LogReader`] adds). Its log moves to `server.previous.log` as it starts.
//! - 0.10.6-0.10.9: games it couldn't play ([`GameSkip`]).
//! - 0.10.8: the ballot line ends with how long the vote lasts (`…, Slayer on Valhalla), 20 s`).
//! - 0.10.9: "a visit" lines ([`LogEvent::Visit`]): a look at the server's mods, nobody trying to get in. (Its
//!   status.json, written about once a minute, is the status reader's.)
//! - 0.10.8 to 0.10.12: a game that crashes writes its fault (`[runtime] exception …`, [`LogEvent::Fault`]), and its
//!   supervisor's line quotes it in brackets of its own ("stopped after 757 s (it crashed (exception 0xc0000005 at 0x10
//!   (info 0x8 0x10)); …): starting again in 1 s"): seen on real crashes, a live server's (0.10.8) and
//!   one provoked on a test server (0.10.12, 4 December 2026).
//!
//! The version, when known, only ever narrows what's read: a server known to run 0.10 or later has none of 0.9's
//! name-first lines, so one is someone's words. Unknown reads everything.
//!
//! # Who takes what
//!
//! - **The Superintendent** (`crates/superintendent`): [`ConsoleEvent::Crashed`] is `Input::GameCrashed` (the
//!   program started its game again by itself: the game being played is over). Its [`LogEvent::Fault`] lines are the
//!   crash's detail (the service's `playing`). [`LogEvent::Online`] and
//!   [`ConsoleEvent::Started`] mean its console is up or coming: the console client looks again at once
//!   (`rcon::Rcon::wake`). Game phases and players come from the console, not from here.
//! - **The console client** (`crates/rcon`): [`LogEvent::lockout_minutes`] goes to `rcon::Rcon::lockout_line`.
//! - **The watchdog:** [`LogEvent::Connected`] and [`LogEvent::MachineConnected`] (tries to get in; a
//!   [`LogEvent::Visit`] takes its own connection back: visits aren't join attempts), [`LogEvent::Admitted`],
//!   [`LogEvent::Joined`], [`LogEvent::Left`], [`LogEvent::RosterLost`], [`LogEvent::FallingBehind`],
//!   [`LogEvent::Upload`], and [`ConsoleEvent::Started`] (a fresh run).
//! - **Vergil:** [`LogEvent::VoteRefused`] (0.9's refused vote); [`LogEvent::Identified`] (a name known only after
//!   the join, checked against the banned names).
//! - **The stats relay:** [`LogEvent::StatsReporting`], [`LogEvent::StatsServices`] (0.10.12).
//! - **The live picture:** [`LogEvent::BallotOpened`], [`LogEvent::BallotPicked`], [`LogEvent::GameOverrides`].
//! - **Content and updates:** [`LogEvent::ModProblem`], [`LogEvent::GameSkip`], [`LogEvent::Reload`], and the console's
//!   [`ConsoleEvent::Workshop`], [`ConsoleEvent::MapSkipped`], [`ConsoleEvent::Reloaded`], [`ConsoleEvent::Updating`],
//!   [`ConsoleEvent::SelfUpdate`], [`ConsoleEvent::UpdateDownloading`], [`ConsoleEvent::UpdateFailed`] and
//!   [`ConsoleEvent::GameSkip`].
//! - **The process backend** reads the console's file with a [`Tail`] (from its end, as a run starts) and
//!   [`parse_console_line`].

#![warn(missing_docs)]

mod event;
mod guard;
mod parse;
mod reader;
mod tail;

pub use event::{
    Clock, ConsoleEvent, CountdownStep, CrashKind, Fault, GameSkip, LogEvent, Lockout, ModKind, ModProblem, Parsed,
    SkipKind,
};
pub use guard::{LOG_ANCHORS, LOG_READER, OUTPUT_ANCHORS, OUTPUT_READER, unread_log_line, unread_output_line};
pub use parse::{crash_kind, parse_console_line, parse_log_line};
pub use reader::{KEYS_KEPT, LogReader};
pub use tail::{LONGEST_LINE, MOST_PER_POLL, ROTATED, SERVER_LOG, Tail, open_shared};
pub use surfaces::{Unexpected, Version};
