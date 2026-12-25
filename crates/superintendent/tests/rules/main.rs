//! The Superintendent's rules, ported from the Python version's tests (`engine/tests/servers/`: `test_server.py`,
//! `test_found_running.py`, `test_stop_everything.py`, `test_console_restart.py`), each named for its rule.
//! PORTED.md says where each Python test went.

mod harness;

mod clocks;
mod countdowns;
mod daily;
mod elsewhere;
mod failures;
mod jobs;
mod starting;
mod safety;
mod stopping;
mod updates;
mod words;
