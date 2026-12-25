-- Huragok's database, version 13: Rust's own, on top of schema 12 (decided 22 December 2026; the audit
-- of 7 December 2026's D design question 3).
--
-- Where each `say_in_turn` step is in its messages, by rule, step and server: `next` is the place of the message it
-- says next (read modulo the step's messages as they are, so an edit that shortens them still reads). Kept so an
-- interval rule's messages carry on in turn across Huragok's restarts (an update, the keeper's fresh start); held in
-- memory alone, each restart began again from the first, and with 10 messages an hour apart and a restart every few
-- hours the later ones were never said. A rule removed, or a server, takes its turns with it.
CREATE TABLE event_rule_turns (
    rule   INTEGER NOT NULL REFERENCES event_rules (id) ON DELETE CASCADE,
    step   INTEGER NOT NULL CHECK (step >= 0),
    server INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    next   INTEGER NOT NULL CHECK (next >= 0),
    PRIMARY KEY (rule, step, server)
) STRICT;
