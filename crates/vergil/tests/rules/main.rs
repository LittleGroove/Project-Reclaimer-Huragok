//! Vergil's rules, ported from the Python version's tests of the matcher, the word list and the strike ladder
//! (`engine/tests/players/test_automod.py`, `test_automod_audit.py`, `test_audit_1106_vergil.py`, and the word list
//! tests in `test_files_screens.py`, `test_a_working_day.py` and `test_kicks_with_a_time.py`), each named for its rule,
//! with the Python tests' strings as golden cases, plus cases run through the Python version itself (`golden`).
//! PORTED.md says where each Python test went.

mod harness;
mod legacy;

mod chat;
mod disguises;
mod golden;
mod ladder;
mod names;
mod rule_data;
mod speed;
mod strikes;
mod times;
mod words;

// Vergil's second piece: acting (`world` is the database, the consoles and the servers' files they act on)
mod world;

mod players;
mod acting;
mod every_server;
mod ranks;
mod lists;
mod server_side;
mod from_discord;
mod stats_in_game;
mod roles;
mod host;
mod staff;
mod additions;
mod findings;
mod balance;
mod event_rules;
mod firing;
mod editors;
mod next_round;
mod tiers_bc;
mod rule_acts;
mod editors_audit;
mod bots_panels;
mod try_every_step;
