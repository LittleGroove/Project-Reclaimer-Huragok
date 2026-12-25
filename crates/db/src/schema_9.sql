-- Huragok's database, version 9: Rust's own, on top of schema 8 (the ONI RCON package's P26: a rounds record built
-- after all, decided 4 December 2026; design/health-and-stats.md).
--
-- Rounds: what each server played, round by round, seen from its start to its end on one console link (a round
-- already on when Huragok first looked, or cut by a lost link, is never kept). No player names, IDs or addresses:
-- only counts. `players_peak`: the most on during it; `players_end`: on as it ended, when known. `seconds`: how long it
-- ran, on the monotonic clock. Kept for good (a few rows a server an hour).
CREATE TABLE rounds (
    id           INTEGER PRIMARY KEY,
    server       INTEGER REFERENCES servers (id),
    map          TEXT NOT NULL,
    mode         TEXT NOT NULL,
    started      INTEGER NOT NULL,
    ended        INTEGER NOT NULL,
    seconds      INTEGER NOT NULL,
    players_peak INTEGER NOT NULL,
    players_end  INTEGER
) STRICT;
CREATE INDEX rounds_by_end ON rounds (ended);
