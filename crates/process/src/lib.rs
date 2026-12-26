// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The Superintendent's process backend, the only one (B6): it starts Project Reclaimer's `dedicated run`, one
//! process per server, asks it to stop, ends it, and picks it back up after Huragok's own restart. It decides
//! nothing: the state machine (`superintendent`) does, and the service does what its effects say through this crate.
//! A server started some other way is never one of these: the machine watches it as "external", and nothing here
//! ever stops it.
//!
//! ```text
//!   Effect::Launch  ->  Backend::launch(&launch)   Ok -> Input::Launched(server.process())
//!                                                  Err -> Input::LaunchFailed(why)
//!   Effect::Stop    ->  Backend::stop(&mut server) Err -> Input::StopNotSent
//!   Effect::Kill    ->  Backend::kill(&mut server)
//!   every tick      ->  server.poll()              Some -> Input::Exited { exit, lines }  (log its notes too)
//!   Huragok starts  ->  Backend::pick_up(row, ..)  Some -> Kept::process; None -> forget the row
//! ```
//!
//! The service keeps each server's `server_process` row from [`Server::process`] (written at each launch, removed at
//! each exit) and hands every row back to [`Backend::pick_up`] when Huragok starts again.
//!
//! # What it keeps from the Python version
//!
//! - **Output to a file, never a pipe:** 0.10 never exits while it holds a pipe, and a pipe breaks when Huragok
//!   closes. Each start empties the server's [`ConsoleLog`] (a spool: the service reads it into the database as it's
//!   written) and writes a start line ([`start_line`]) into it; on Windows every handle on it shares writing and
//!   deleting, so a leftover holding it never stops a start.
//! - **Servers outlive Huragok:** their own process group, no window, nothing to read; on Windows outside Huragok's
//!   job object (`CREATE_BREAKAWAY_FROM_JOB`) when Windows allows it. (A systemd unit running the service needs
//!   `KillMode=process`, or stopping the service ends its servers with it.)
//! - **A clean stop:** Ctrl+Break on Windows, which Windows delivers only on the server's own console, so a helper
//!   process (`huragok _ctrl-break <pid>`, [`ctrl_break_main`]) attaches there and sends it; SIGINT to `dedicated`
//!   alone on Linux and macOS (to the whole group, 0.10.11 started its servers again). The machine times the rest:
//!   [`Backend::kill`] ends the whole tree.
//! - **Picked up by number and birth** (X3): [`is_running`], through [`same_process`], the one way. A process's
//!   [`Birth`] is what its system recorded as it made it, compared exactly: Linux's boot id and clock ticks since
//!   boot, Windows' creation time, macOS's recorded start. A record with no birth (from before schema 12, or the
//!   Python version's) is known by its start time within [`SAME_START`], once. A zombie counts as dead, unless (Linux)
//!   another thread of it is still at work: its main thread has ended, and it still holds its files.
//! - **Process priority** on the whole tree, looked at again every 5 s ([`PriorityKeeper`]): High by default.
//! - **A Mac kept awake** while the service runs ([`awake`]): macOS's own `caffeinate -i -s -w <its process>` beside it,
//!   as the Python version's (decided 26 December 2026).
//! - **Ports from the system's socket table, never a blocking connect** ([`PortWatch`]).
//! - **wine** for a Windows program on Linux and macOS, known by its `MZ` bytes, never for 0.10's own programs.
//!
//! Everything here blocks for at most a few milliseconds, except [`Backend::stop`] on Windows (the helper, up to
//! [`HELPER_WAIT`]), [`Server::wait`] and [`Backend::end`]: the service calls them off its event loop.

#![warn(missing_docs)]

pub mod awake;
mod backend;
mod console;
mod ports;
mod priority;
pub mod private;
mod program;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod table;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub use backend::{
    Backend, EXIT_LINES, Exited, HELPER, HELPER_WAIT, KILL_WAIT, Launch, Launched, ONLY, STATS_SERVER, Server,
    ctrl_break_main, keep_own_handles,
};
pub use console::{ConsoleLog, open_shared, start_line};
pub use ports::{PortWatch, SocketTable, tcp_taken, tcp_taken_on, udp_taken, udp_taken_on, udp_taken_on_v6_loopback};
pub use priority::{Outcome, Priority, PriorityKeeper, Said, apply, priority_of, set_priority, short_of};
pub use program::{
    CheckOf, Checked, Held, check, check_command_line, command_line, is_windows_program, maybe_why, program_notes,
    program_problems, read_check, spawn_when_free,
};
pub use table::{
    ProcessTable, SAME_START, is_running, kill_tree, runs_the_program, same_process, started_by, still_its_supervisor,
};

/// Windows: `path` only this user's and SYSTEM's to reach, as 0700 and 0600 are on Linux and macOS: an access list of its
/// own giving the two full control, nothing inherited from the folder or drive it's in, and for a folder (`folder`)
/// inherited by everything in it, there now or made later. `Ok(true)` when it changed; `Ok(false)` when it was so
/// already, or its file system keeps no access lists (FAT, exFAT: a USB stick).
#[cfg(windows)]
pub fn make_private(path: &std::path::Path, folder: bool) -> std::io::Result<bool> {
    windows::make_private(path, folder)
}

/// Windows: whether this process runs elevated, as an administrator (its token's `TokenElevation`). An elevated
/// administrator may open what an access list shuts this account out of: on GitHub's Windows runner (25 December
/// 2026, elevated, its account the built-in Administrator) a folder denied to this account still listed, and files
/// that let only SYSTEM in still opened. Tests whose premise is an account denied something ask this first.
#[cfg(windows)]
pub fn elevated() -> bool {
    windows::is_elevated()
}

/// The security identifier of the user this process runs as, on Windows (`S-1-5-21-…`): the same in every session
/// they have, signed in or started by a task at boot. `None` elsewhere, or if Windows wouldn't say.
pub fn user_sid() -> Option<String> {
    #[cfg(windows)]
    {
        windows::user_sid()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Windows: whether the named pipe a client's handle (`pipe`) is open to is served by this same user, before anything is
/// sent to it (the audit of 7 December 2026, H5): another account could make Huragok's pipe while Huragok isn't
/// running, and be sent the commands' requests, the bot's token among them. The user its server process (`server`,
/// its number as the pipe gives it) runs as decides; where Windows won't let this process read that, the pipe's owner,
/// which Huragok's service names as its own user (`service::ipc::pipe_permissions`) and no other account can name,
/// short of the administrators' restore right. A server can't act as the client before it has read something from it,
/// so nothing sent means nothing to act as the user with.
#[cfg(windows)]
pub fn pipe_is_mine(pipe: std::os::windows::io::BorrowedHandle<'_>, server: Option<u32>) -> bool {
    windows::pipe_is_mine(pipe, server)
}

/// Re-exported: what a process is known by, and how it ended.
pub use superintendent::{Birth, Exit, Process};
