-- Huragok's database, version 15: Rust's own, on top of schema 14 (decided 29 December 2026:
-- design/event-rules-next.md, tiers B and C of event rules).
--
-- A rule that changes a live setting (the server's name, its ping limit, its teams, joins, a playlist weight) has a
-- switch of its own (the host: "setting on for resetting on restart, off for keeping it through restarts"): on (1, as a
-- rule starts), the value from before the rule changed it goes back after the server's next start or restart; off (0),
-- the rule's change is kept (a server that saves its state with restore_state carries it through).
ALTER TABLE event_rules ADD COLUMN reset_at_restart INTEGER NOT NULL DEFAULT 1 CHECK (reset_at_restart IN (0, 1));
