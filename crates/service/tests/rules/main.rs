//! The service's rules, each a test named for it. Which Python test each one carries over is in `PORTED.md`. The
//! whole service, run against the stand-in server, is tested in `crates/huragok/tests/service.rs` (through the
//! commands, as a host uses it).

mod harness;

mod discord;
mod echoes;
mod editing;
mod discovery;
mod identity;
mod lookup;
mod picked_up;
mod transfer;
mod updating;
mod watching;
mod warnings_raised;
