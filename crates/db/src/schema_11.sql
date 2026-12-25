-- Huragok's database, version 11: Rust's own, on top of schema 10 (E9, design/rules-engine.md, "The fold").
--
-- The interval messages (C8) become timer rules (the ONI RCON package's D32): one rule for each server (or every
-- server) and interval, in the order of each group's first message. WHEN every N minutes (rounded up from the seconds
-- kept, a week at most); ONLY IF someone is on this server (one due while it's empty waits for its next time); THEN
-- one say_in_turn holding the group's messages in their order, at most 20 a rule (a bigger group is several rules).
-- Named "Interval messages, every N minutes", with the server's name for one server's. A message's braces become
-- brackets (a rule's message reads {name} as a placeholder) and the characters a rule's message can't hold (control,
-- invisible) go. Then interval_messages goes: the Python exporter still writes schema 1's, so every Python export is
-- folded as it's opened, and a Rust export from before schema 11 the same way.

CREATE TEMP TABLE fold_texts AS
SELECT m.server AS server,
       m.every AS every,
       m.position AS position,
       m.id AS id,
       substr(trim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(
           m.text, '{', '('), '}', ')'), char(9), ' '), char(10), ' '), char(13), ' '), char(173), ''), char(8203), ''),
           char(8204), ''), char(8205), ''), char(8232), ' '), char(8233), ' '), char(65279), '')), 1, 240) AS text
FROM interval_messages m;

DELETE FROM fold_texts WHERE text = '';

CREATE TEMP TABLE fold_parts AS
SELECT server, every, text, position, id,
       (row_number() OVER (PARTITION BY server, every ORDER BY position, id) - 1) / 20 AS part
FROM fold_texts;

CREATE TEMP TABLE fold_base AS
SELECT coalesce(max(id), 0) AS id, coalesce(max(position), 0) AS position FROM event_rules;

CREATE TEMP TABLE fold_rules AS
SELECT row_number() OVER (ORDER BY min(position), min(id)) AS n,
       server, every, part,
       min(10080, (every + 59) / 60) AS minutes,
       min(position) AS first
FROM fold_parts
GROUP BY server, every, part;

INSERT INTO event_rules (id, name, enabled, every_server, trigger, conditions, steps, cooldown, per_hour, zone, position, made, made_by)
SELECT (SELECT id FROM fold_base) + r.n,
       substr('Interval messages, every ' || CASE WHEN r.minutes = 1 THEN 'minute' ELSE r.minutes || ' minutes' END
              || CASE WHEN r.part > 0 THEN ' (' || (r.part + 1) || ')' ELSE '' END
              || CASE WHEN r.server IS NULL THEN '' ELSE ', on ' || coalesce((SELECT s.name FROM servers s WHERE s.id = r.server), 'server ' || r.server) END,
              1, 80),
       1,
       r.server IS NULL,
       json_object('kind', 'every', 'minutes', r.minutes),
       '[{"kind":"players","server":null,"at_least":1,"at_most":128}]',
       json_array(json_object('kind', 'say_in_turn', 'to', 'here', 'texts',
           json((SELECT json_group_array(p.text ORDER BY p.position, p.id) FROM fold_parts p
                 WHERE p.server IS r.server AND p.every = r.every AND p.part = r.part)))),
       0,
       120,
       NULL,
       (SELECT position FROM fold_base) + r.n,
       CAST(strftime('%s', 'now') AS INTEGER),
       'Huragok (interval messages)'
FROM fold_rules r
ORDER BY r.n;

INSERT INTO event_rule_servers (rule, server)
SELECT (SELECT id FROM fold_base) + r.n, r.server
FROM fold_rules r
WHERE r.server IS NOT NULL;

DROP TABLE fold_rules;
DROP TABLE fold_base;
DROP TABLE fold_parts;
DROP TABLE fold_texts;
DROP TABLE interval_messages;
