// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The Superintendent's eyes on a running server: the **watchdog** (one that answers but is broken, or runs badly),
//! the **keepalive** (one that has stopped answering), the **restart-loop alert** (F1), and the **status.json
//! reader**. Ported from the Python version's `servers/watchdog.py`, `servers/keepalive.py` and
//! `servers/statusclient.py`, with what they learned (`design/carry-over.md`,
//! `design/inventory/superintendent.md` §5).
//!
//! **It's pure**, like the state machine it feeds. No I/O but [`status::read`], no threads, no clock of its own: what
//! was heard comes in with the moment it was heard ([`superintendent::Mono`]), the server is shown as a value
//! ([`Server`], [`Look`]), the time is passed in ([`superintendent::Now`], both clocks: X11), and what to do goes out
//! as [`Effect`]s.
//!
//! ```text
//!   let mut dog = Watchdog::new(settings, &now);        // one per server
//!   dog.hear(Heard::from_log(&event)?, at)  -> effects  // log lines and the console's join and leave events
//!   dog.minute(&Server::of(&manager, &now, picture, memory), &now) -> effects  // once a minute
//!   let mut keepalive = Keepalive::new(settings);
//!   keepalive.check(&Look::of(&manager, &now, status_age, cadence.every()), &now) -> effects   // every 10 s
//!   let mut alert = RestartAlert::new(kept);
//!   alert.look(&restarts_in_the_table, &now) -> effects
//!   status::read(&path) -> Reading;   Status::parse(bytes);   feed.read(reading, &alive, now.wall) -> Vec<Seen>
//! ```
//!
//! # The watchdog's cases
//!
//! Each minute it looks for these (defaults in [`Settings`], chosen by replaying the live server's logs through the
//! Python version: `replay_watchdog.py`). **Measured on Project Reclaimer 0.9.8 to 0.9.18**
//! (X9): the live server's exports of 16 and 18 October 2026 (27 starts, then 20 runs more), as every live-log number
//! below is:
//!
//! - **dead:** every player dropped at once ("Host roster lost 112 of 112 players in one update (0 now present)"):
//!   seen on the live server ~38 s after a game ended, after which it let nobody back in. A drop that leaves players on
//!   doesn't count (`drop_left`): the one seen mid-game (70 of 73) recovered by itself. Replayed over 46 starts, it
//!   fired exactly on the 13 post-game deaths and nowhere else.
//! - **no_joins:** different players keep trying to get in and none of them does, while there's room. On the live log
//!   (7,652 connections) this happened only while the server was dead, also on versions that don't say "Host roster
//!   lost": one sat dead that way for six hours.
//!   - Joining waits for the map to load, so a connection gets [`JOIN_GRACE`] (120 s) to become a join.
//!   - A join is the log's roster line (or ODST's own), or a player the server let in who was still on 120 s after
//!     connecting: a dead server keeps letting players in and dropping each about 20 s later (none of 300 such
//!     connections on the live log's dead stretches lasted 80 s).
//!   - On 0.10 a try is the log's `[online] connected to 0x… at …`; a join is a player let in who stayed (the
//!     console's join event or the log's `[server] player #N joined`, one admission when both say it), with the
//!     log's `[server] player #N (…) left` as a leave, so it's judged with the console away too.
//!   - **Each player counts once,** however often they try (their player ID on 0.9, their machine's address without
//!     its port on 0.10).
//!   - **0.10's visits aren't tries:** `[server] a visit (mods or a bot) from …` takes back the connection just made
//!     from that address. Counted as tries, a busy server's visits restarted a test server three times in 16
//!     minutes (7 Nov 2026), each time with players getting in.
//! - **stuck:** on the scoreboard after a game with players waiting, for `stuck_minutes`. Healthy, the live server had
//!   its next game running within 109 s of a game ending (51 game ends). **Judged only on a fresh console picture:**
//!   connected, and its players read since it connected (back after a drop, its old "finished" and old players once
//!   restarted a server at once).
//! - **slow** and **very_slow:** falling behind (the server's own "under N frames a second" lines) for a good share of
//!   several minutes, or nearly all the time, minutes on end.
//! - **memory:** the program's whole process tree over `memory_mb`, **having grown past it**: what the run used once
//!   settled was under it (a limit below what a fresh server uses restarted it after every game).
//!
//! The memory and frame cases count only once a run has settled (`min_uptime_seconds`): a fresh server loads its maps.
//!
//! Each case is [`Action::Watch`] (log it and show it), [`Action::Act`] (restart after the game; at once when no game
//! is on or nobody is playing) or [`Action::ActNow`] (restart now, warning players [`NOW_WARNING`] seconds first when
//! there's anyone to warn). `mode = "watch"` makes every case watch. **Only new cases act** (a full server is very
//! slow all game, and dying then must still count), and **a case held while the server was busy** (a countdown, a
//! start) is looked at again while it lasts: the countdown may be called off, and the server is still dead. A server
//! that isn't running any more is left alone: the case went with the run it was about.
//!
//! # The keepalive
//!
//! A server whose console and status.json have both been quiet for `hang_seconds` is hung, and is restarted at once
//! ([`Keepalive`]). It reads the manager's [`superintendent::Manager::quiet_for`] (X1: never the file alone), and
//! **judges each run from its own start**: nothing of the run before counts against it, and one that freezes before
//! writing anything is still found. It acts once a run, again after [`RETRY`] if that run is still hung. The
//! limit is never under what the server can be judged by (X2, [`hang_floor`]): a setting below it is raised to it,
//! and `check` warns ([`KeepaliveSettings::warnings`]).
//!
//! # How the pieces plug in
//!
//! - **The log reader** (`crates/serverlog`): [`Heard::from_log`] takes `Connected`, `MachineConnected`, `Visit`,
//!   `Admitted`, `Left`, `Joined`, `RosterLost`, `FallingBehind` and `Upload`; [`Watchdog::hear_console`] takes the
//!   program's `Started` (a fresh run, settled once that game has been up `min_uptime_seconds`).
//! - **The console** (`crates/rcon`): [`Heard::from_console`] takes its `join` and `leave` events; its `health` reply
//!   (0.10 and later) is [`Heard::Frames`], the second frame-rate source (P27): a minute behind that no log line said
//!   counts as the log's line would ([`frames`]).
//! - **The computer's free memory** ([`FreeMemory`]): under `min_free_mb` said once, again only after it's been back
//!   over 1.1 times it (P28).
//! - **The Superintendent** (`crates/superintendent`): [`Server::of`] and [`Look::of`] read a manager;
//!   [`Watchdog::hear_superintendent`] takes `Event::Restarted` (a fresh run). Every [`Effect::Restart`] goes to the
//!   manager as `Request::Restart` (automatic: `manual: false`), and its answer comes back to [`Watchdog::answered`]
//!   or [`Keepalive::answered`]. The status reader's age goes to it as `Input::Status`; for a server with no console,
//!   the [`StatusFeed`]'s phases are `Input::Game` and its players `Input::Players` ([`StatusFeed::players`]).
//! - **The live picture** fills [`Picture`]: connected, its players read since then, the player list, the phase and
//!   since when.
//! - **The process backend** (`crates/process`) measures the whole tree's memory for [`Server::memory_mb`], and says
//!   whether status.json's process still runs ([`StatusFeed::read`]'s `alive`).
//! - **The database** keeps the `restarts` table [`RestartAlert::look`] reads, and [`RestartAlert::raised_at`] (X6).
//! - **The bus** carries [`Event`]s to the GUI and the Discord bot. [`Watchdog::summary`] is the health line, logged
//!   every `report_minutes` (the Python version's `!health` answered with it; no command asks for it in 0.8.0).

#![warn(missing_docs)]

mod alert;
pub mod frames;
mod io;
mod keepalive;
mod memory;
mod settings;
pub mod status;
mod watchdog;

pub use alert::{ALERT_AT, REPEAT, RestartAlert};
pub use frames::Frames;
pub use memory::{FreeMemory, Memory, REARM};
pub use io::{Case, Effect, Event, Health, Picture, Seat, Server};
pub use keepalive::{Keepalive, Look, REASON, RETRY, is_hung};
pub use settings::{Action, KNOWN_CADENCE, KeepaliveSettings, Mode, Settings, hang_floor};
pub use status::{Cadence, Reading, Seen, Status, StatusFeed, StatusPlayer};
pub use watchdog::{
    BY, CONNECT_SLACK, DROP_MEMORY, FRAMES_FRESH, Heard, JOIN_GRACE, KEPT, NOW_WARNING, SAMPLES_KEPT, STAND_IN_GAP,
    VISIT_SLACK, Watchdog, host, level_of, phase_word, stopped_words,
};
