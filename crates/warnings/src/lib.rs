// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's warnings about a server's own setup and state (the Python version's `core/serverwarnings.py`,
//! `templates/warnings.toml` and the checkers that raise them). Huragok is hands-off (D12, B3): it keeps servers on,
//! oversees them and warns, and a warning never changes anything or stops a server.
//!
//! ```text
//!   the service looks ──► checks (pure: what's looked at in, findings out) ──► Book::sync, one source at a time
//!                                                                              │
//!        warnings table (kept through a restart, X6) ◄── Book ──► Change::Raised / Cleared ──► the log, Discord
//!        warnings_dismissed (until what it's about changes, or it clears)  └──► the window's Servers page, `check`
//! ```
//!
//! - [`catalogue`]: every rule as data: its id, kind, words, what to do, the version it was checked on, where it shows.
//! - [`checks`]: the decisions: a server's folder, its crash loop, its version, a reload's answer, the firewall, the
//!   stats relay, and the updater's (B4) for when it's built.
//! - [`skips`]: the games a server said it couldn't play.
//! - [`playlists`]: what a server plays, read and never changed (D30, P29): a playlist that won't load, its number of
//!   games, Flood Infection without its map, a character mod named but not there; its own reader, guarded (D31).
//! - [`book`]: raised once, kept, cleared, dismissed.
//!
//! The sources the service runs: `folder` (at discovery and whenever its folder changes), `plays` (its playlist and
//! character mods, as often), `settings` (as Huragok
//! starts), `supervision` (each time supervision.json is read), `reload` (its console's reload answers), `skips` (its
//! console and server.log), `firewall` (looked at off the loop, at discovery and hourly), `readers` (the surface
//! guards' version line, as its console or status.json says its version: the warning checks are one more reader,
//! [`READER`]) and `guard` (a reader that met something it doesn't know, D31).

#![warn(missing_docs)]

pub mod book;
pub mod catalogue;
pub mod checks;
pub mod playlists;
pub mod skips;

pub use book::{Book, Change, Shown, Warning};
pub use catalogue::{Area, Kind, READER, READER_NEEDS_UPDATE, READERS_BEHIND, RULES, Rule, Shows, rule_of};
pub use checks::{About, Finding, Firewall, Look, Reload, VpnBlock, VpnList};
pub use skips::Skips;
