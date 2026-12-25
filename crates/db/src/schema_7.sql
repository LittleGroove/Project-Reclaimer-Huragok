-- Huragok's database, version 7: Rust's own, on top of schema 6 (the ONI RCON package's D31 and P16-P18; D35 in
-- design/README.md; design/findings.md).
--
-- Findings: what Vergil's findings lane noticed for staff to look at (a call for staff or an accusation in chat, kick
-- votes, a kill burst or rate, the server's anti-cheat), each with its evidence: the chat around it (JSON: the lines
-- before it, the one that made it, the lines after it, and whether any are missing). `review`: for staff to look at
-- (else a highlight). `player`/`name`: whom it's about; `by_player`/`by_name`: who brought it. `unverified`: why what
-- it read couldn't be checked on a real server of its version, when so. `capture_until`: while the chat after it is
-- still being gathered, until when. `acted`: what acting on it did (a strike, P16). `ticket`: the bot posted it as
-- this ticket, so it's kept for good (P18); one never posted goes after chat's 30 days (db::retention). `seen`: when
-- someone marked it seen (the window, !clearfindings), and who.
CREATE TABLE findings (
    id            INTEGER PRIMARY KEY,
    time          INTEGER NOT NULL,
    server        INTEGER REFERENCES servers (id),
    kind          TEXT NOT NULL CHECK (kind IN ('call', 'accusation', 'kick_votes', 'kill_burst', 'kill_rate', 'anti_cheat')),
    review        INTEGER NOT NULL CHECK (review IN (0, 1)),
    player        INTEGER REFERENCES players (id),
    name          TEXT NOT NULL DEFAULT '',
    by_player     INTEGER REFERENCES players (id),
    by_name       TEXT NOT NULL DEFAULT '',
    title         TEXT NOT NULL,
    detail        TEXT NOT NULL DEFAULT '',
    unverified    TEXT,
    evidence      TEXT,
    capture_until INTEGER,
    acted         TEXT,
    ticket        INTEGER REFERENCES tickets (id),
    seen          INTEGER,
    seen_by       TEXT
) STRICT;
CREATE INDEX findings_by_time ON findings (time);
CREATE INDEX findings_unseen ON findings (seen, id);
CREATE INDEX findings_capturing ON findings (capture_until);
