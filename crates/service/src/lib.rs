// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's service (04): the background process that looks after the servers, and the local connection the
//! commands and the GUI reach it over. It wires the pure pieces to the world:
//!
//! ```text
//!   servers folder ─► folders::scan ─► identity (servers table, by stats key) ─► one Unit per server
//!   Unit = superintendent::Manager + process backend + rcon client + serverlog readers + status.json reader
//!          + watchdog, keepalive, restart-loop alert + priority keeper, its effects carried out, its rows written
//!   Fleet: every Unit ticked once a second, the folder looked at every 10 s, requests answered, closing
//!   run: lock ─► database ─► settings ─► local connection ─► fleet (picks up what runs, starts the rest)
//! ```
//!
//! Threads: the fleet runs on the service's main thread and owns the database (05: one writer); the console clients,
//! the local connection and the signals run on a small tokio runtime and reach the fleet over a channel; a clean stop
//! (the Ctrl+Break helper can take seconds) goes off on a thread of its own.
//!
//! Vergil (`crates/vergil`) is one for every server, on the fleet's thread with the database: the units hand it what
//! their consoles and logs say, and its jobs go out through each server's outbox (`outbox`), one at a time, so a
//! frozen server holds up only itself. Huragok's two writes into a server's file are `voice` (the voice toggles' keys)
//! and `roles` (the role blocks its ranks need, D17).
//!
//! Each server's own output goes into the database as it's read (`output`: zstd chunks in `console`, kept 7 days);
//! its console log is only a spool. The GUI and the commands watch the service live over the local connection
//! (`feed`): the servers, who's on, what's in force, the events and a chosen server's console.
//!
//! The stats (`crates/stats`) are `relay`: each server's relay opened as it starts, its address passed in its
//! environment (B1), every exchange taken in on the fleet's thread, each game's kill feed from its console.
//!
//! The warnings (`crates/warnings`) are one book for every server, on the fleet's thread with the database: each unit
//! syncs what its checkers find into it (its folder, its crash loop, its version, a reload's answer, the games it
//! couldn't play), the firewall is looked at off the loop (`firewall`), and every row of `status` carries them.
//!
//! Huragok's updates (`updates`, `fleet::updating`; the decisions are `crates/updates`'s): its own new versions
//! looked for hourly and installed when asked or by itself, the new one started and watched as this one ends
//! (`updates::hand_over`); Project Reclaimer's releases and held mod updates restarting servers, each with its reason
//! for players and its own setting.
//!
//! The Discord bot (`crates/discord`) runs on the fleet's thread too, with the database: what happens is handed to it
//! (a start, a server's news, its console's), and its requests go out through its own runner on the runtime.
//!
//! The watchdog's memory case is measured: each minute, the server's whole process tree's memory from the process
//! table (`process::ProcessTable::with_memory`), as `watchdog::Server::memory_mb` (decided 4 December
//! 2026; E8's PROPOSED 1 was that nothing measured it).

#![warn(missing_docs)]

pub mod art;
pub mod claim;
pub mod cleanup;
pub mod clearance;
pub mod closing;
pub mod console;
pub mod feed;
pub mod firewall;
pub mod fleet;
pub mod folders;
pub mod guarded;
pub mod handover;
pub mod identity;
pub mod ipc;
pub mod keeper;
pub mod live;
pub mod lock;
pub mod outbox;
pub mod output;
pub mod places;
pub mod playing;
pub mod relay;
pub mod roles;
pub mod run;
pub mod say;
pub mod scrub;
pub mod settings;
pub mod store;
pub mod transfer;
pub mod unit;
pub mod updates;
pub mod voice;

pub use places::DataFolder;
pub use run::{Failure, Options, run};
