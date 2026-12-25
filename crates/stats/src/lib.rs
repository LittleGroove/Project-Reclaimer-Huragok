// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's stats (D12: player stats, and a compressed record of every game played; E3). The Python version's
//! `servers/statsrelay.py`, `servers/stats.py`, `servers/leaderboards.py` and `servers/weapons.py`, with what they
//! learned (`design/inventory/superintendent.md` §5, `design/inventory/discord.md` §5, `design/carry-over.md`).
//!
//! ```text
//!   server ──POST /v1/matches──► relay (127.0.0.1:<its port>) ──as sent──► the stats service
//!          ◄────── its answer ──                              ◄── its answer ──
//!                                  │ handed on once the server has its answer
//!                                  ▼
//!   store::take ─► game_reports (raw, zstd) ─► games, game_players, game_medals, game_weapons, versus; official
//!   kills::KillFeed (the console's kill events) ─► game_kills (14 days)
//!                                               └► medals::Medals: live medals, kept beside each kill (P25, 41b)
//!   rounds::Rounds (the console's phase events) ─► rounds: each round seen whole, no identities (P26)
//!   boards, seasons: the queries the boards, /stats, /leaderboard and Carnage Reports read
//! ```
//!
//! - [`relay`]: the listeners, passing each request on byte for byte and its answer back; [`plan`]: whether a server
//!   reports through the relay, where to, and giving up (B1: the relay's address goes in the server's environment).
//! - [`report`]: what a report says (who won, each player's part); [`store`]: every game into the database, once, and
//!   rebuilt from the raw reports; [`standin`]: the Python version's copies, their stand-ins turned back into IDs.
//! - [`kills`] and [`weapons`]: each game's kill feed; [`boards`] and [`seasons`]: the queries.
//! - [`medals`]: Halo 3's medals as the game awards them, worked out live from the kill feed, keyed by player ID, kept
//!   in it beside each kill and handed to the event rules (P25; decided 4 December 2026); [`rounds`]: the
//!   rounds record (P26), shown on each server's row.
//!   Behaviour from ONI RCON's spec, `design/oni-rcon/03` and `09`.
//! - [`report::check`] and [`report::READER`]: the game reports' guard (D31): the shapes it reads.
//!
//! The database work is plain functions over a connection (the service's one writer calls them); the relay runs on
//! the service's runtime and hands each exchange back over a channel.

#![warn(missing_docs)]

pub mod boards;
pub mod kills;
pub mod medals;
pub mod plan;
pub mod relay;
pub mod report;
pub mod rounds;
pub mod seasons;
pub mod standin;
pub mod store;
pub mod weapons;

use std::io::Read;

/// The most a blob is let grow to as it's read back (a report or a kill feed is far smaller).
pub const MOST_UNPACKED: u64 = 256 * 1024 * 1024;

/// Bytes as the database keeps big things: zstd (05, rule 6).
pub fn pack(bytes: &[u8]) -> Vec<u8> {
    zstd::bulk::compress(bytes, 6).unwrap_or_else(|_| zstd::encode_all(bytes, 0).unwrap_or_default())
}

/// A zstd blob read back (the Python exporter's frames of raw blocks too); `None` if it isn't one.
pub fn unpack(blob: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    zstd::stream::read::Decoder::new(blob).ok()?.take(MOST_UNPACKED).read_to_end(&mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blob_comes_back_as_it_went_in_and_the_exporters_raw_frames_read_too() {
        let text = b"{\"report\":{\"game_id\":\"g-1\"}}".repeat(50);
        assert_eq!(unpack(&pack(&text)).unwrap(), text);
        // rustdb.zstd_frame(b"hello"): one raw block, the size in the header
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0xC0, 0x38];
        frame.extend_from_slice(&5u64.to_le_bytes());
        frame.extend_from_slice(&(1u32 | (5 << 3)).to_le_bytes()[..3]);
        frame.extend_from_slice(b"hello");
        assert_eq!(unpack(&frame).unwrap(), b"hello");
        assert!(unpack(b"not zstd").is_none());
    }
}
