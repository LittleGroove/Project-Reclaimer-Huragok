-- Huragok's database, version 4: Rust's own, on top of schema 3 (D24): the host rank, above faculty. SQLite can't
-- change a CHECK in place, so `ranks` and `command_ranks` are made again with 'host' among their words, their rows
-- copied as they are. Nothing points at either table, so nothing else changes.

CREATE TABLE ranks_4 (
    player  INTEGER PRIMARY KEY REFERENCES players (id),
    rank    TEXT NOT NULL CHECK (rank IN ('member', 'probationary', 'moderator', 'admin', 'faculty', 'host')),
    by_name TEXT,
    time    INTEGER NOT NULL,
    note    TEXT
) STRICT;
INSERT INTO ranks_4 (player, rank, by_name, time, note) SELECT player, rank, by_name, time, note FROM ranks;
DROP TABLE ranks;
ALTER TABLE ranks_4 RENAME TO ranks;

CREATE TABLE command_ranks_4 (
    command TEXT PRIMARY KEY,
    rank    TEXT NOT NULL
            CHECK (rank IN ('everyone', 'member', 'probationary', 'moderator', 'admin', 'faculty', 'host', 'off'))
) STRICT;
INSERT INTO command_ranks_4 (command, rank) SELECT command, rank FROM command_ranks;
DROP TABLE command_ranks;
ALTER TABLE command_ranks_4 RENAME TO command_ranks;
