//! The log reader's rules, ported from the Python version's tests (`engine/tests/servers/test_logs.py`,
//! `test_r010_logs.py`, `servers/test_game_skips.py`, and the log lines in `test_tempdiscord.py`, `test_votekicks.py`,
//! `test_odst.py`, `test_watchdog.py`, `test_filehealth.py`, `test_reclaimer_0_10_1.py` and `test_manage_screens.py`),
//! each named for its rule, plus real lines from each Project Reclaimer version (`golden`). PORTED.md says where each
//! Python test went.

mod harness;

mod console;
mod echoes;
mod game_skips;
mod golden;
mod guard;
mod lines_09;
mod lines_010;
mod mods;
mod reader;
mod tail;
mod versions;
