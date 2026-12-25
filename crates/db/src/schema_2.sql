-- Huragok's database, version 2: Rust's own, on top of schema 1 (the contract with the Python exporter, which writes
-- version 1 and is left as it is). A database the exporter made, or one made before this, gets it as it's opened.

-- The warnings raised on each server now (crates/warnings' catalogue): kept so Huragok's own restart never raises
-- one again (X6), and so what a server's log said stays shown until it lapses. id: the rule's id, then ':' and its key
-- when it has one ('plays-game-skipped:slayer on guardian'), as warnings_dismissed.rule names it; source: the checker
-- that raised it (it clears what it no longer finds); about: what a dismissal is held against ('', 'file:<path>' or
-- 'fact:<text>'); until: when it lapses by itself (NULL: when its checker no longer finds it).
CREATE TABLE warnings (
    server INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    id     TEXT NOT NULL,
    rule   TEXT NOT NULL,
    source TEXT NOT NULL,
    text   TEXT NOT NULL,
    fix    TEXT NOT NULL,
    about  TEXT NOT NULL,
    since  INTEGER NOT NULL,
    until  INTEGER,
    PRIMARY KEY (server, id)
) STRICT;
