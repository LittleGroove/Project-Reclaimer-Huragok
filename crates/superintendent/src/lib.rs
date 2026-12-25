// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The Superintendent: the city AI that kept New Mombasa running keeps every server up. This crate is its core, one
//! state machine per server ([`Manager`]), ported from the Python version's `servers/server.py` with what it learned
//! (`design/carry-over.md`, `design/inventory/superintendent.md` §5).
//!
//! **It's pure.** No I/O, no threads, no tokio, no clock of its own. Everything that happens comes in as an
//! [`Input`], with the time as a value ([`Now`]); everything to be done goes out as [`Effect`]s, in order:
//!
//! ```text
//!   let (manager, effects) = Manager::new(config, kept, &now);   // booted: autostart, FAULTED kept, ...
//!   let effects = manager.step(Input::Tick, &now);                // and every other input, one at a time
//! ```
//!
//! [`Now`] has both clocks (X11): `mono` for every wait (a start's 300 s, a backoff, a countdown, a FAULTED
//! cool-down), `wall` and `zone` for what's stored and for times of day (the daily restart, which still fires on the
//! nights the clocks change and just after midnight).
//!
//! # Phases
//!
//! ```text
//!   phase      meaning                                          leaves for
//!   Idle       not running (maybe WAITING: its port, files)     Launch, Preparing, Running (picked up), External
//!   Preparing  stopped; jobs that need it stopped run first     Launch, Idle (a stop calls them off)
//!   Launch     the start is sent                                Booting, Backoff, Stopping
//!   Booting    started, waiting for its console                 Running, Backoff, Faulted, Stopping
//!   Running    up                                               Countdown, Stopping, Backoff
//!   Countdown  warning players before a stop or a restart       Stopping, Running (cancelled), External
//!   Stopping   the stop is under way                            Idle, Launch (a restart), Running (unstoppable)
//!   Backoff    died; trying again at a set time                 Launch, Idle
//!   Faulted    stopped trying; one more try after a cool-down   Launch, Idle
//!   External   running, not started from here: watched only     Idle
//! ```
//!
//! Every start goes one way: what's on this PC first (its ports, its own supervisor: X3, never onto a taken port,
//! never a second copy, and with no proof either way it waits), then what it lacks, then the jobs, then the start.
//!
//! # How the other pieces plug in
//!
//! The service owns one [`Manager`] per server and does what its effects say:
//!
//! - **The process backend** (the process backend only, B6) runs [`Effect::Launch`], [`Effect::Stop`] (Ctrl+Break on
//!   Windows through a helper, SIGINT to `dedicated` alone elsewhere) and [`Effect::Kill`] (the whole tree), and
//!   answers [`Input::Launched`] / [`Input::LaunchFailed`], [`Input::Exited`] (with the console's last lines), and
//!   [`Input::StopNotSent`]. The machine times the stop: a kill after `stop_timeout`, unstoppable 10 s later. It also
//!   runs [`Effect::Check`] (`dedicated check` in the server's folder, on its own file), answering [`Input::Checked`].
//!   The backend keeps `server_process` (pid and start: its [`Birth`], exactly, and its start time on the wall clock
//!   for people), picks its processes up at Huragok's start by both (a record with no birth by its start time within
//!   3 s; a zombie counts as dead, unless on Linux another thread of it is still at work: X3) and hands them over in
//!   [`Kept::process`], or later as [`Input::Found`]. It also logs its own "maybe why" (a signal in words, macOS's
//!   quarantine) next to an exit.
//! - **The console and the live picture** (the `rcon` crate, and the log tailer) say [`Input::Console`],
//!   [`Input::Players`] (read since the console connected), [`Input::Game`] and [`Input::GameCrashed`], run
//!   [`Effect::Rcon`] (each answered once by [`Input::RconDone`], or [`Input::RconNoReply`] when it may have run; never
//!   sent twice; `state save` waits [`SAVE_WAIT`] for its reply), say [`Input::Saved`] (its `saved` event) and
//!   [`Input::Saves`] (its version has `state save`) and [`Input::Restores`] (its `restore_state`, as its `state`
//!   says), and look again at once on [`Effect::WakeConsole`]. A server with
//!   no console is [`Console::Absent`]; its status.json stands in.
//! - **The status reader** says [`Input::Status`] each time it reads status.json, with the file's age.
//! - **The port watch and the supervision reader** say [`Input::Ports`] (from the socket table, never a blocking
//!   connect) and [`Input::Supervision`] (the supervisor only when alive, really the program and started by the
//!   file's last write), and look again at once on [`Effect::Look`]. Readings from before the server's own exit are
//!   never trusted.
//! - **The checks before a start** say [`Input::Lacks`] (a check that fails says `None`: a mistake in it never keeps
//!   a server down).
//! - **The job runner** runs [`Effect::RunJob`] (answering [`Input::JobDone`]) and drops [`Effect::CancelJob`].
//! - **The database writer** writes [`Effect::Save`] (`server_state`, always the whole row, so a failed write is
//!   made good by the next; it says a failure once), [`Effect::CountRestart`] / [`Effect::UncountRestart`]
//!   (`restarts`), and [`Effect::Remember`] and [`Effect::Log`] (`events`, part `SUPT`). [`Event::Faulted`] gets the
//!   console's last lines added there.
//! - **The bus** carries [`Effect::Event`] to the Discord bot, the watchdog and the GUI.
//! - **The fleet** ticks every manager once a second, sets [`Mode`] for `stop everything` (then asks each unsettled
//!   server to [`Request::Stop`], and is done when every one is [`Manager::settled`]), restarts "all" with
//!   [`Restart::if_running`], and routes [`Input::Request`]s and their [`Effect::Answer`]s.
//! - **The watchdog** reads [`Manager::phase`], [`Manager::players`], [`Manager::in_game`] and
//!   [`Manager::uptime_at`], and asks for a [`Restart`] (after the game, or now with a 30 s countdown, `manual:
//!   false`).
//! - **The keepalive** reads [`Manager::quiet_for`] (the console and status.json both silent: X1) against a run's
//!   own start, and asks for a [`Restart`] now.
//! - **Updates** plan a [`Restart`] after the game with their own words ([`Restart::tell`]), with
//!   [`Request::AddJob`] for what needs the server stopped, restart a server started some other way through its
//!   console ([`Restart::console`], [`Request::RestartGame`]), and [`Request::CallOff`] a restart that's no longer
//!   needed.
//! - **The GUI** shows [`Manager::status`], [`Manager::colour`], [`Manager::detail`] and [`Manager::can`]; the lore's
//!   face takes [`Phase`] as a [`lore::Phase`].
//!
//! # Restart safety (D41, the ONI RCON package's D37 and P1-P3, `design/restart-safety.md`)
//!
//! A restart of a running server Huragok started goes: its countdown, then `dedicated check` ([`Effect::Check`], of
//! that server alone, the ports it holds while it runs not counted: a failure leaves it running,
//! [`Event::CheckFailed`]), then `state save` (on disk within [`SAVE_WAIT`]; a failure tried
//! once more [`SAVE_RETRY`] later, no reply never asked again; then it restarts anyway, [`Event::SaveLost`]), then its
//! last line and the stop. A restart now that waits for its check ([`Restart::answer_once_checked`], the local
//! connection's) is answered with the check's outcome ([`CHECK_PASSED`], or what refused it), not before. A restart
//! after the game is due by the phase rule ([`MID_GAME`]), waits for the server to empty when no phase is reported,
//! and is called off when its console's link drops ([`Event::PlanDropped`]); its players are told when it's set,
//! called off and happening. A stop of a running server Huragok started saves its game the same way (nothing starts,
//! so nothing is checked), so with `restore_state` on its next start carries on from the latest game.

#![warn(missing_docs)]

mod clock;
mod config;
mod io;
mod machine;
mod view;
mod words;

pub use clock::{DailyTime, Mono, Now};
pub use config::{Config, Restarts};
pub use io::{
    Answer, Birth, Call, Command, Console, Effect, Event, Game, GamePhase, History, Input, Kept, Level, Mode, Ports,
    Process, Record, Request, RequestId, Restart, Supervision, When,
};
pub use machine::{
    ANNOUNCE_WAIT, CHECK_PASSED, CHECK_WAIT, CRASH_LOOP, Countdown, DAILY_FRESH, DAILY_WINDOW, FAILED_START_STOP, FRESH, JOB_LIMIT,
    Job, KILL_WAIT, MANY_RESTARTS, MID_GAME, Manager, Phase, Plan, QUIT_WAIT, RESTARTING_ONCE_CHECKED, SAVE_RETRY, SAVE_WAIT,
    WaitKind, Waiting,
};
pub use view::Can;
pub use words::{Exit, format_duration, is_start_line, known_cause, since_start, warning_text};

/// Re-exported for building a [`Now`] and reading a [`Record`].
pub use jiff;
