-- Huragok's database, version 8: Rust's own, on top of schema 7 (decided 3 December 2026).

-- The bot's keyword calls retired: `feed.calls.words` called staff on a bare word anywhere in a line, and Vergil's
-- findings read calls for staff from chat by a sentence's shape now (E6, design/findings.md), so with both one line
-- made two tickets. The setting goes; an install that had words set keeps how many in `meta`, and the bot says once
-- that they're retired and why, then forgets it. The words may be the key's own row (a list, or one word as text), or
-- inside a row of the whole `feed.calls` table.
INSERT INTO meta (key, value)
SELECT 'calls_words_retired', CAST(SUM(n) AS TEXT) FROM (
    SELECT CASE json_type(value)
               WHEN 'array' THEN (SELECT count(*) FROM json_each(settings.value) WHERE trim(CAST(json_each.value AS TEXT)) != '')
               WHEN 'text' THEN (trim(json_extract(value, '$')) != '')
               ELSE 0 END AS n
    FROM settings WHERE scope = 'discord' AND key = 'feed.calls.words' AND json_valid(value)
    UNION ALL
    SELECT CASE json_type(value, '$.words')
               WHEN 'array' THEN (SELECT count(*) FROM json_each(settings.value, '$.words') WHERE trim(CAST(json_each.value AS TEXT)) != '')
               WHEN 'text' THEN (trim(json_extract(value, '$.words')) != '')
               ELSE 0 END
    FROM settings WHERE scope = 'discord' AND key = 'feed.calls' AND json_valid(value)
)
HAVING SUM(n) > 0;
DELETE FROM settings WHERE scope = 'discord' AND key = 'feed.calls.words';
UPDATE settings SET value = json_remove(value, '$.words')
WHERE scope = 'discord' AND key = 'feed.calls' AND json_valid(value) AND json_type(value, '$.words') IS NOT NULL;

-- Discord's own commands join the commands' ranks (decided 3 December 2026: one table for both): `/note`,
-- `/flag`, `/case`, `/ticket`, `/ticket-close` (a ticket card's Acknowledge, Close and Dismiss) and each of `/server`'s
-- buttons are rows of `command_ranks` (vergil::command::DISCORD_OWN), their defaults the gates they had. Two of those
-- gates were settings: `commands.power_rank` (the four power buttons, admin) and `tickets.close_rank` (moderator). An
-- install's own choice comes over as rows, so nothing changes for anyone; one that was the default, or no rank the
-- setting could take (read as its default, as the bot read it: exactly one of its three words), needs no row. The settings go, a whole table's row too.
WITH picked (setting, value) AS (
    SELECT key, json_extract(value, '$') FROM settings
    WHERE scope = 'discord' AND key IN ('commands.power_rank', 'tickets.close_rank') AND json_valid(value)
    UNION ALL
    SELECT 'commands.power_rank', json_extract(value, '$.power_rank') FROM settings
    WHERE scope = 'discord' AND key = 'commands' AND json_valid(value) AND json_type(value, '$.power_rank') = 'text'
    UNION ALL
    SELECT 'tickets.close_rank', json_extract(value, '$.close_rank') FROM settings
    WHERE scope = 'discord' AND key = 'tickets' AND json_valid(value) AND json_type(value, '$.close_rank') = 'text'
),
rows (command, setting, usual) AS (
    VALUES ('/server-start', 'commands.power_rank', 'admin'), ('/server-stop', 'commands.power_rank', 'admin'),
           ('/server-restart', 'commands.power_rank', 'admin'), ('/server-calloff', 'commands.power_rank', 'admin'),
           ('/ticket-close', 'tickets.close_rank', 'moderator')
)
INSERT INTO command_ranks (command, rank)
SELECT rows.command, picked.value FROM rows JOIN picked ON picked.setting = rows.setting
WHERE picked.value IN ('moderator', 'admin', 'faculty') AND picked.value != rows.usual
ON CONFLICT (command) DO NOTHING;
DELETE FROM settings WHERE scope = 'discord' AND key IN ('commands.power_rank', 'tickets.close_rank');
UPDATE settings SET value = json_remove(value, '$.power_rank')
WHERE scope = 'discord' AND key = 'commands' AND json_valid(value) AND json_type(value, '$.power_rank') IS NOT NULL;
UPDATE settings SET value = json_remove(value, '$.close_rank')
WHERE scope = 'discord' AND key = 'tickets' AND json_valid(value) AND json_type(value, '$.close_rank') IS NOT NULL;

-- A mute is one plain command in game again, `!mute <player> <time> <why>`, and a shadow mute its own,
-- `!shadowmute` (decided 3 December 2026: arguments on in-game commands confuse staff). What a mute silences is
-- picked in a form (Discord's `/mute`, a ticket card's Mute, the window), so a probationary moderator's request keeps
-- what its form picked, voice or text only (NULL: both), for whoever confirms it.
ALTER TABLE requests ADD COLUMN kind TEXT CHECK (kind IS NULL OR kind IN ('voice', 'text'));

-- Shadow mutes on the strike ladder (decided 3 December 2026: mute, shadow mute, kick, ban): a word
-- rule's step, and a strike's record of what it did, may shadow-mute, for a time (`shadow_mute`) or for good
-- (`shadow_mute_for_good`). SQLite can't change a CHECK in place, so both tables are made again with the two among
-- their words, their rows copied as they are; nothing points at either. Every rule keeps its own steps: none is given
-- a shadow mute it didn't have.
CREATE TABLE word_rule_steps_8 (
    rule     INTEGER NOT NULL REFERENCES word_rules (id) ON DELETE CASCADE,
    step     INTEGER NOT NULL CHECK (step >= 1),
    does     TEXT NOT NULL
             CHECK (does IN ('mute', 'kick', 'ban', 'kick_then_mute', 'mute_for_good', 'shadow_mute', 'shadow_mute_for_good')),
    duration INTEGER,
    kick     INTEGER CHECK (kick IS NULL OR does = 'kick_then_mute'),
    PRIMARY KEY (rule, step)
) STRICT;
INSERT INTO word_rule_steps_8 (rule, step, does, duration, kick) SELECT rule, step, does, duration, kick FROM word_rule_steps;
DROP TABLE word_rule_steps;
ALTER TABLE word_rule_steps_8 RENAME TO word_rule_steps;

CREATE TABLE strikes_8 (
    id          INTEGER PRIMARY KEY,
    time        INTEGER NOT NULL,
    server      INTEGER REFERENCES servers (id),
    player      INTEGER NOT NULL REFERENCES players (id),
    rule        INTEGER NOT NULL REFERENCES word_rules (id),
    step        INTEGER NOT NULL,
    source      TEXT NOT NULL,
    evidence    TEXT,
    by_name     TEXT NOT NULL,
    action      INTEGER REFERENCES actions (id),
    expires     INTEGER,
    dry_run     INTEGER NOT NULL DEFAULT 0,
    pardoned    INTEGER,
    pardoned_by TEXT,
    does        TEXT CHECK (does IS NULL
                            OR does IN ('mute', 'kick', 'ban', 'kick_then_mute', 'mute_for_good', 'shadow_mute', 'shadow_mute_for_good')),
    duration    INTEGER,
    kick        INTEGER CHECK (kick IS NULL OR does = 'kick_then_mute'),
    ok          INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT INTO strikes_8 (id, time, server, player, rule, step, source, evidence, by_name, action, expires, dry_run, pardoned, pardoned_by, does, duration, kick, ok)
SELECT id, time, server, player, rule, step, source, evidence, by_name, action, expires, dry_run, pardoned, pardoned_by, does, duration, kick, ok FROM strikes;
DROP TABLE strikes;
ALTER TABLE strikes_8 RENAME TO strikes;
CREATE INDEX strikes_by_player ON strikes (player, rule);
