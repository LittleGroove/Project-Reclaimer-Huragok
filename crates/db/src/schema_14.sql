-- Huragok's database, version 14: Rust's own, on top of schema 13 (decided 26 and 29 December 2026:
-- design/event-rules-next.md, the next round of event rules).
--
-- Event rules get OTHERWISE steps (`otherwise`, JSON like `steps`: 0 to 8, run when a rule's trigger fires and its
-- conditions don't hold), and a rule's most an hour may be none (`per_hour` 0: its maker's to say, "the rules
-- themselves are usually what create the caps"). SQLite can't change a CHECK in place, so the table is made again;
-- its two children (`event_rule_servers`, `event_rule_turns`) cascade from it, so their rows are kept aside and put
-- back after, as they were.
CREATE TEMP TABLE keep_rule_servers AS SELECT rule, server FROM event_rule_servers;
CREATE TEMP TABLE keep_rule_turns AS SELECT rule, step, server, next FROM event_rule_turns;

CREATE TABLE event_rules_14 (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    every_server INTEGER NOT NULL DEFAULT 1 CHECK (every_server IN (0, 1)),
    trigger      TEXT NOT NULL,
    conditions   TEXT NOT NULL DEFAULT '[]',
    steps        TEXT NOT NULL,
    otherwise    TEXT NOT NULL DEFAULT '[]',
    cooldown     INTEGER NOT NULL CHECK (cooldown BETWEEN 0 AND 86400),
    per_hour     INTEGER NOT NULL CHECK (per_hour BETWEEN 0 AND 600),
    zone         TEXT,
    position     INTEGER NOT NULL,
    made         INTEGER NOT NULL,
    made_by      TEXT NOT NULL,
    changed      INTEGER,
    changed_by   TEXT
) STRICT;
INSERT INTO event_rules_14 (id, name, enabled, every_server, trigger, conditions, steps, otherwise, cooldown, per_hour, zone, position, made,
                            made_by, changed, changed_by)
SELECT id, name, enabled, every_server, trigger, conditions, steps, '[]', cooldown, per_hour, zone, position, made, made_by, changed,
       changed_by
FROM event_rules;
DROP TABLE event_rules;
ALTER TABLE event_rules_14 RENAME TO event_rules;

INSERT INTO event_rule_servers (rule, server) SELECT rule, server FROM keep_rule_servers;
INSERT INTO event_rule_turns (rule, step, server, next) SELECT rule, step, server, next FROM keep_rule_turns;
DROP TABLE keep_rule_servers;
DROP TABLE keep_rule_turns;

-- The rules' counters: a name, whose (a player by their player ID, '' for none; a server by its id, 0 for none; both
-- none: the one for everything), its value, and the period it counts in (`''` for a counter that never goes back to 0;
-- `day:2026-12-29` in the counting rule's zone; `game:<server>:<when its game started>`): a counter read in another
-- period is 0. Kept by the players' ID, never `players.id`, so an export carries them to another machine. A player's
-- counters go 30 days after the player was last seen; a server's with the server.
CREATE TABLE rule_counters (
    name    TEXT NOT NULL,
    player  TEXT NOT NULL DEFAULT '',
    server  INTEGER NOT NULL DEFAULT 0,
    value   INTEGER NOT NULL,
    period  TEXT NOT NULL DEFAULT '',
    changed INTEGER NOT NULL,
    PRIMARY KEY (name, player, server)
) STRICT;

-- The rules' marks: a name, on a player (their player ID), about another (a pair: '' for none), made for one server
-- (its id) or every server (0), until a time (seconds since 1970) or for good (NULL), with when and by which rule it
-- was made. One past its time is gone (tidied hourly).
CREATE TABLE rule_marks (
    name   TEXT NOT NULL,
    player TEXT NOT NULL,
    about  TEXT NOT NULL DEFAULT '',
    server INTEGER NOT NULL DEFAULT 0,
    until  INTEGER,
    made   INTEGER NOT NULL,
    rule   INTEGER,
    PRIMARY KEY (name, player, about, server)
) STRICT;
CREATE INDEX rule_marks_by_until ON rule_marks (until);
