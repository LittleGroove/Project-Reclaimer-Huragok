//! The watchdog's, the keepalive's and the status reader's rules, ported from the Python version's tests
//! (`engine/tests/servers/test_watchdog.py`, `test_statusclient.py`, the keepalive's in `test_backends.py`,
//! `test_surfaces.py` and `test_huragok.py`, and the watchdog's in `test_r010_logs.py`), each named for its rule.
//! PORTED.md says where each Python test went.

mod harness;

mod acting;
mod alert;
mod cases;
mod health;
mod keepalive;
mod no_joins;
mod replay;
mod status;
