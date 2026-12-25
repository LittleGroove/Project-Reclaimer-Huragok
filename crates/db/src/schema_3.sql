-- Huragok's database, version 3: Rust's own, on top of schema 2 (D22): when Discord got a game's kill feed, and what
-- Rust does once to a database the Python exporter wrote, as it first opens it.

-- When the games feed's post carrying this game's kill feed as a file went up: from then Discord holds it, and the
-- database keeps its own copy only 2 days more (retention.rs). NULL: Discord doesn't hold it, and the 14 days of
-- kept_until apply.
ALTER TABLE game_kills ADD COLUMN posted INTEGER;

-- The Python bot's tickets come over closed: every ticket from before the export (opened by then) that was still open,
-- active or stale is closed, quietly. Nothing is posted (a migration can't post; the bot never posts for a ticket
-- that's already closed): a line on each says why, for the record, and meta says how many. Its card is kept as it
-- was, and goes 90 days after the export (`touched`), as a closed ticket's does. A database Rust made has no
-- `python_*` rows, so nothing here touches it; filed tickets are already done and stay filed.
INSERT INTO ticket_lines (ticket, time, text)
SELECT id, CAST((SELECT value FROM meta WHERE key = 'made') AS INTEGER),
       'Closed as Huragok moved from its Python version: the Python bot''s tickets come over closed (D22), and nothing was posted'
FROM tickets
WHERE state IN ('open', 'active', 'stale')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'python_game_reports')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'made')
  AND opened <= CAST((SELECT value FROM meta WHERE key = 'made') AS INTEGER);

INSERT INTO meta (key, value)
SELECT 'python_tickets_closed', CAST(COUNT(*) AS TEXT)
FROM tickets
WHERE state IN ('open', 'active', 'stale')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'python_game_reports')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'made')
  AND opened <= CAST((SELECT value FROM meta WHERE key = 'made') AS INTEGER)
HAVING EXISTS (SELECT 1 FROM meta WHERE key = 'python_game_reports');

UPDATE tickets
SET state = 'closed',
    touched = MAX(touched, CAST((SELECT value FROM meta WHERE key = 'made') AS INTEGER))
WHERE state IN ('open', 'active', 'stale')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'python_game_reports')
  AND EXISTS (SELECT 1 FROM meta WHERE key = 'made')
  AND opened <= CAST((SELECT value FROM meta WHERE key = 'made') AS INTEGER);
