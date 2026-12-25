// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's updates (D25; the Python version's `updates/engine.py`, `updates/program.py` and `updates/workshop.py`,
//! whose tests are the spec).
//!
//! **Its own new versions**, from the GitHub releases of `LittleGroove/Project-Reclaimer-Huragok`:
//!
//! ```text
//!   source::look (hourly) ─► own::Own::looked ─► said once (HRGK, the window, Discord)
//!        │ asked (`huragok update`, the window's Install), or updates.auto at a quiet moment
//!        ▼
//!   target::asset_for ─► source::program (size, GitHub's SHA-256, unpack: the .exe, the app's .zip, the .tar.gz)
//!        ─► swap::put_bytes (by renames, one .old kept) ─► the service lets go and starts the new version fresh
//!        ─► watch::Watch: proven (`installs.proven`) stays; not up and answering within 2 minutes: swap::put_back,
//!           the previous version started again, saying why (notes::PUT_BACK), never tried again by itself
//! ```
//!
//! **Project Reclaimer's releases and held mod updates restart servers** (B4): [`reclaimer`] (a release out, a
//! self-updating server behind it; the old program file a self-update leaves) and [`workshop`] (a downloaded mod
//! update the map in use holds up), each with its reason for players and its own setting (after the game or when
//! empty).
//!
//! Nothing here asks the real GitHub unless it's given its address ([`github::API`]); every test uses a fake one
//! ([`fake`]). Nothing is installed while the takeover from Python holds updates back ([`notes::hold`]).

#![warn(missing_docs)]

#[cfg(feature = "fake")]
pub mod fake;
pub mod fetch;
pub mod github;
pub mod notes;
pub mod own;
pub mod reclaimer;
pub mod source;
pub mod swap;
pub mod target;
pub mod unpack;
pub mod version;
pub mod watch;
pub mod workshop;

pub use github::{Asset, Release};
pub use target::{Cpu, System, Target};
