-- Huragok's database, version 10: Rust's own, on top of schema 9 (the ONI RCON package's D32, D36 in
-- design/README.md; design/rules-engine.md).
--
-- Event rules: WHEN something happens on a server, ONLY IF every condition holds, THEN a few steps in order. Each
-- block is JSON, its `kind` and its fields as Vergil checked them (vergil::event_rules): `trigger` one object,
-- `conditions` 0 to 8, `steps` 1 to 8. `every_server`: 1 runs everywhere, 0 only on its `event_rule_servers` (a list a
-- server's removal empties is nowhere, never everywhere). `cooldown` seconds before it fires again for the same server
-- and player; `per_hour` the most it fires in any hour on each server. `zone`: its time zone by name, NULL this
-- machine's own. `position`: the order they're listed and looked at in.
CREATE TABLE event_rules (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    every_server INTEGER NOT NULL DEFAULT 1 CHECK (every_server IN (0, 1)),
    trigger      TEXT NOT NULL,
    conditions   TEXT NOT NULL DEFAULT '[]',
    steps        TEXT NOT NULL,
    cooldown     INTEGER NOT NULL CHECK (cooldown BETWEEN 0 AND 86400),
    per_hour     INTEGER NOT NULL CHECK (per_hour BETWEEN 1 AND 600),
    zone         TEXT,
    position     INTEGER NOT NULL,
    made         INTEGER NOT NULL,
    made_by      TEXT NOT NULL,
    changed      INTEGER,
    changed_by   TEXT
) STRICT;

CREATE TABLE event_rule_servers (
    rule   INTEGER NOT NULL REFERENCES event_rules (id) ON DELETE CASCADE,
    server INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    PRIMARY KEY (rule, server)
) STRICT;

-- Each time a rule fired: on which server, for which player ('' for none), how (`ran`: carried out; `dry`: Vergil's
-- dry run on that server, planned and never sent; `test`: a dry run asked for by hand, which never counts toward the
-- limits), and what each step came to. The limits are read from here (the cooldown: the last of that rule, server and
-- player; the hour: those of that rule and server), so they hold through a restart. Kept 30 days.
CREATE TABLE event_rule_runs (
    id     INTEGER PRIMARY KEY,
    time   INTEGER NOT NULL,
    rule   INTEGER NOT NULL,
    name   TEXT NOT NULL,
    server INTEGER REFERENCES servers (id) ON DELETE SET NULL,
    player TEXT NOT NULL DEFAULT '',
    how    TEXT NOT NULL CHECK (how IN ('ran', 'dry', 'test')),
    result TEXT NOT NULL
) STRICT;
CREATE INDEX event_rule_runs_by_rule ON event_rule_runs (rule, server, time);
CREATE INDEX event_rule_runs_by_time ON event_rule_runs (time);
