//! The stats' rules, ported from the Python version's tests (`engine/tests/servers/test_stats.py`,
//! `test_audit_0_6_1_stats.py`, `test_tempdiscord.py`'s relay tests, `test_audit_0_6_1_boards.py`,
//! `test_host_calls_boards.py`, `test_r010_integration.py`, and the queries of `tests/discordbot/test_standings.py`,
//! `test_seasons_and_sides.py` and `test_audit_0_6_1_show.py`), each named for its rule. PORTED.md says where each
//! Python test went.

mod kit;

mod boards;
mod games;
mod kills;
mod plan;
mod relay;
mod seasons;
mod python_export;
