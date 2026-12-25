-- Huragok's database, version 5: Rust's own, on top of schema 4 (D40, P43): the window's art and sounds, kept here,
-- never as loose files. Huragok's own art is drawn in code and its placeholder sound made in code, so they need no
-- row: a row is the host's own file loaded in place of one (source 'own'), or an entry from a pack the host added
-- ('pack:<name>@<version>', the separate Halo pack among them). A slot names what an entry stands in for: 'mark',
-- 'face.happy' and the other faces, 'sound.alert'. Kept until it's taken off; never exported (yet).
CREATE TABLE art (
    slot   TEXT PRIMARY KEY,
    kind   TEXT NOT NULL CHECK (kind IN ('image', 'sound')),
    name   TEXT NOT NULL,
    media  TEXT NOT NULL,
    bytes  BLOB NOT NULL,
    sha256 TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source = 'own' OR source LIKE 'pack:%'),
    added  INTEGER NOT NULL
) STRICT;
