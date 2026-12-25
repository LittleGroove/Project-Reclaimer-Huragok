//! The process backend's rules, each a test named for it. The ones that run processes run the stand-in server
//! (`src/bin/fake_dedicated.rs`); every wait is on a condition, never a fixed sleep. Which Python test each one
//! carries over is in `PORTED.md`.

mod harness;

mod checking;
mod console;
mod launching;
mod memory;
mod picking_up;
mod ports;
mod priority;
mod stopping;
