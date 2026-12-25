-- Huragok's database, version 6: Rust's own, on top of schema 5 (the ONI RCON package's P12 and P15).
--
-- Mute kinds and shadow mutes, in the one mutes table (P15). Project Reclaimer 0.10.12's
-- `mute <player> [voice|text|all] [time] [reason] [shadow]` (checked on a real server, 3 December 2026): a mute
-- silences their voice, their text or both, and a shadow mute isn't told to them (their chat looks sent and their
-- microphone works, but nobody else hears them). Every mute kept before this is of both, and told: the defaults.
ALTER TABLE mutes ADD COLUMN kind TEXT NOT NULL DEFAULT 'all' CHECK (kind IN ('all', 'voice', 'text'));
ALTER TABLE mutes ADD COLUMN shadow INTEGER NOT NULL DEFAULT 0 CHECK (shadow IN (0, 1));

-- Who may join through a VPN anyway (P12), Huragok's own list: put on each server's (the `vpn_allowed` of its shared
-- ban list, `vpnallow`) as it's given and as each console connects, as bans are. A player (by `player`), or an
-- address or range (`ip`, as typed: `203.0.113.5`, `198.51.100.0/24`). Revoked: `lifted`.
CREATE TABLE vpn_allowed (
    id        INTEGER PRIMARY KEY,
    player    INTEGER REFERENCES players (id),
    ip        TEXT,
    note      TEXT NOT NULL DEFAULT '',
    action    INTEGER REFERENCES actions (id),
    since     INTEGER NOT NULL,
    lifted    INTEGER,
    lifted_by TEXT,
    CHECK (player IS NOT NULL OR ip IS NOT NULL)
) STRICT;
CREATE INDEX vpn_allowed_in_force ON vpn_allowed (lifted);
