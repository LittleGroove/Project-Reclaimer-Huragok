-- Huragok's database, version 1. The contract between the Python exporter and the Rust program (design/05).
-- Rules: never a name as a key; times are seconds since 1970 (UTC); durations are seconds; NULL as an end means for
-- good; big things are zstd blobs; every table's retention is in retention.rs. STRICT tables, so types are checked.

-- Huragok -------------------------------------------------------------------------------------------------------------

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- Only values that differ from the defaults in code. scope: '' for Huragok's own, 'server:<id>', 'discord'.
CREATE TABLE settings (
    scope   TEXT NOT NULL,
    key     TEXT NOT NULL,
    value   TEXT NOT NULL,          -- JSON
    changed INTEGER NOT NULL,
    PRIMARY KEY (scope, key)
) STRICT;

-- Export copies a secret only when the host picks it; report never does.
CREATE TABLE secrets (
    name   TEXT PRIMARY KEY,        -- discord_token, standin_key, ...
    value  BLOB NOT NULL,
    set_at INTEGER NOT NULL
) STRICT;

CREATE TABLE installs (
    version   TEXT PRIMARY KEY,
    installed INTEGER NOT NULL,
    proven    INTEGER,              -- NULL until it has run long enough to keep
    replaced  TEXT
) STRICT;

-- How a server is known: its folder's stats key (data/stats-key.json's public half), plus its slug when one folder
-- holds several. A new server has no key until the program makes one; it's matched by folder until then.
CREATE TABLE servers (
    id        INTEGER PRIMARY KEY,
    stats_key TEXT,
    slug      TEXT NOT NULL,
    folder    TEXT NOT NULL,
    name      TEXT NOT NULL,        -- a rename changes only this
    added     INTEGER NOT NULL,
    gone      INTEGER,              -- when its folder went
    UNIQUE (stats_key, slug)
) STRICT;

CREATE TABLE events (
    id     INTEGER PRIMARY KEY,
    time   INTEGER NOT NULL,
    part   TEXT NOT NULL CHECK (part IN ('HRGK', 'SUPT', 'VRGL')),
    level  TEXT NOT NULL CHECK (level IN ('debug', 'info', 'warning', 'error')),
    server INTEGER REFERENCES servers (id),
    kind   TEXT NOT NULL,
    text   TEXT NOT NULL,
    data   TEXT                     -- JSON
) STRICT;
CREATE INDEX events_by_time ON events (time);
CREATE INDEX events_by_server ON events (server, time);

-- Each server's own output, in zstd chunks.
CREATE TABLE console (
    server    INTEGER NOT NULL REFERENCES servers (id),
    from_time INTEGER NOT NULL,
    to_time   INTEGER NOT NULL,
    bytes     BLOB NOT NULL
) STRICT;
CREATE INDEX console_by_server ON console (server, from_time);

CREATE TABLE warnings_dismissed (
    server      INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    rule        TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    time        INTEGER NOT NULL,
    PRIMARY KEY (server, rule)
) STRICT;

-- Servers: the Superintendent ---------------------------------------------------------------------------------------

-- What the Superintendent must remember through its own restart. A server's settings (autostart, daily restart,
-- priority) are in settings, scope 'server:<id>'.
CREATE TABLE server_state (
    server       INTEGER PRIMARY KEY REFERENCES servers (id) ON DELETE CASCADE,
    wanted       INTEGER NOT NULL DEFAULT 0,
    faulted      INTEGER NOT NULL DEFAULT 0,
    fault_reason TEXT,
    retry_at     INTEGER,
    retries      INTEGER NOT NULL DEFAULT 0,
    fail_count   INTEGER NOT NULL DEFAULT 0,
    daily_fired  TEXT,              -- the local date the daily restart last fired
    last_start   INTEGER
) STRICT;

-- What's needed to pick a running server back up: its process, known by pid AND start time.
CREATE TABLE server_process (
    server      INTEGER PRIMARY KEY REFERENCES servers (id) ON DELETE CASCADE,
    pid         INTEGER NOT NULL,
    create_time REAL NOT NULL,
    started     INTEGER NOT NULL
) STRICT;

CREATE TABLE restarts (
    server INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    time   INTEGER NOT NULL,
    why    TEXT NOT NULL
) STRICT;
CREATE INDEX restarts_by_server ON restarts (server, time);

CREATE TABLE program_releases (
    sha256  TEXT PRIMARY KEY,
    version TEXT,
    says    TEXT                    -- what --version printed (0.10.1 says it's 0.10.0)
) STRICT;

CREATE TABLE stats_relay (
    server   INTEGER PRIMARY KEY REFERENCES servers (id) ON DELETE CASCADE,
    upstream TEXT,
    port     INTEGER,
    gave_up  INTEGER,
    why      TEXT
) STRICT;

CREATE TABLE ballots (
    time     INTEGER NOT NULL,
    server   INTEGER NOT NULL REFERENCES servers (id),
    playlist TEXT,
    picked   TEXT,
    plays    TEXT
) STRICT;

-- Players and moderation: Vergil ------------------------------------------------------------------------------------

CREATE TABLE players (
    id         INTEGER PRIMARY KEY,
    player_id  TEXT NOT NULL UNIQUE,  -- Project Reclaimer's own hex ID
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL,
    name       TEXT NOT NULL DEFAULT '',
    visits     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE player_names (
    player     INTEGER NOT NULL REFERENCES players (id),
    name       TEXT NOT NULL,
    folded     TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL,
    PRIMARY KEY (player, name)
) STRICT;
CREATE INDEX player_names_folded ON player_names (folded);

CREATE TABLE player_ips (
    player     INTEGER NOT NULL REFERENCES players (id),
    ip         TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL,
    PRIMARY KEY (player, ip)
) STRICT;
CREATE INDEX player_ips_ip ON player_ips (ip);

-- note: who they are, as the host wrote it beside their ID ("Bravo: promoted by Alice on 2026-10-18"): the name to
-- show for someone listed who has never joined.
CREATE TABLE ranks (
    player  INTEGER PRIMARY KEY REFERENCES players (id),
    rank    TEXT NOT NULL CHECK (rank IN ('member', 'probationary', 'moderator', 'admin', 'faculty')),
    by_name TEXT,
    time    INTEGER NOT NULL,
    note    TEXT
) STRICT;

CREATE TABLE command_ranks (
    command TEXT PRIMARY KEY,
    rank    TEXT NOT NULL
            CHECK (rank IN ('everyone', 'member', 'probationary', 'moderator', 'admin', 'faculty', 'off'))
) STRICT;

-- The ledger: every warn, mute, kick, ban, unban and pardon, whoever gave it, whether Huragok sent it or only saw it.
CREATE TABLE actions (
    id        INTEGER PRIMARY KEY,
    time      INTEGER NOT NULL,
    kind      TEXT NOT NULL,
    player    INTEGER REFERENCES players (id),
    target_ip TEXT,
    server    INTEGER REFERENCES servers (id),   -- where it ran
    on_server INTEGER REFERENCES servers (id),   -- where the player was
    reach     TEXT NOT NULL DEFAULT 'every' CHECK (reach IN ('every', 'one')),
    by_player INTEGER REFERENCES players (id),
    by_name   TEXT NOT NULL,
    by_rank   TEXT,
    by_member TEXT,                              -- the Discord member's ID, when one acted from Discord
    source    TEXT NOT NULL,
    reason    TEXT NOT NULL DEFAULT '',
    duration  INTEGER,
    expires   INTEGER,
    evidence  TEXT,
    dry_run   INTEGER NOT NULL DEFAULT 0,
    ok        INTEGER NOT NULL DEFAULT 1,
    reply     TEXT,
    picked_as TEXT                               -- how the player was named: #4, @2, a name
) STRICT;
CREATE INDEX actions_by_player ON actions (player, time);
CREATE INDEX actions_by_time ON actions (time);

-- Huragok's own list of what's in force on every server, pushed to each server's own list over RCON.
CREATE TABLE standing (
    id        INTEGER PRIMARY KEY,
    kind      TEXT NOT NULL CHECK (kind IN ('ban', 'admin', 'kick', 'immune')),
    player    INTEGER REFERENCES players (id),
    ip        TEXT,
    action    INTEGER REFERENCES actions (id),
    since     INTEGER NOT NULL,
    expires   INTEGER,
    lifted    INTEGER,
    lifted_by TEXT,
    CHECK (player IS NOT NULL OR ip IS NOT NULL)
) STRICT;
CREATE INDEX standing_in_force ON standing (kind, lifted, expires);

-- One table for every mute, kept through restarts. time: when it was given. starts NULL: when they're next on (a join
-- after `time`), then starts is that join and ends is starts + duration. ends NULL: for good (once started).
CREATE TABLE mutes (
    id        INTEGER PRIMARY KEY,
    player    INTEGER NOT NULL REFERENCES players (id),
    action    INTEGER REFERENCES actions (id),
    time      INTEGER NOT NULL,
    by_name   TEXT NOT NULL,
    reason    TEXT NOT NULL DEFAULT '',
    duration  INTEGER,
    starts    INTEGER,
    ends      INTEGER,
    lifted    INTEGER,
    lifted_by TEXT
) STRICT;
CREATE INDEX mutes_by_player ON mutes (player);

-- What Huragok sent a server, waiting for the server to announce it (X12): each announcement is matched to one of
-- these, never taken for a new action, through Huragok's restarts too. kind: ban, unban, kick, mute, unmute, pardon,
-- admin. target: a player ID or an address, lower case. until: when it stops waiting (sent + 900 s).
CREATE TABLE echoes (
    id     INTEGER PRIMARY KEY,
    server INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    kind   TEXT NOT NULL CHECK (kind IN ('ban', 'unban', 'kick', 'mute', 'unmute', 'pardon', 'admin')),
    target TEXT NOT NULL,
    until  INTEGER NOT NULL
) STRICT;
CREATE INDEX echoes_by_target ON echoes (server, kind, target);

-- A word rule is never deleted while strikes point at it: it's retired.
CREATE TABLE word_rules (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    words       TEXT NOT NULL,      -- one per line: word, word*, *word*, -exception
    report_only INTEGER NOT NULL DEFAULT 0,
    match_names INTEGER NOT NULL DEFAULT 1,
    position    INTEGER NOT NULL,
    retired     INTEGER
) STRICT;

-- A step holds from its strike on; the last one holds for every strike after it. duration: the mute's or the kick's
-- length (NULL: for good, or the server's own kick). kick: for kick_then_mute only, the kick's own length, with
-- duration the mute's after it.
CREATE TABLE word_rule_steps (
    rule     INTEGER NOT NULL REFERENCES word_rules (id) ON DELETE CASCADE,
    step     INTEGER NOT NULL CHECK (step >= 1),
    does     TEXT NOT NULL CHECK (does IN ('mute', 'kick', 'ban', 'kick_then_mute', 'mute_for_good')),
    duration INTEGER,
    kick     INTEGER CHECK (kick IS NULL OR does = 'kick_then_mute'),
    PRIMARY KEY (rule, step)
) STRICT;

-- does, duration, kick: what the strike did, as a step's row says it (word_rule_steps), whatever the rule says now;
-- NULL where it isn't known. ok: whether the server took it (its ledger row's answer).
CREATE TABLE strikes (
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
    does        TEXT CHECK (does IS NULL OR does IN ('mute', 'kick', 'ban', 'kick_then_mute', 'mute_for_good')),
    duration    INTEGER,
    kick        INTEGER CHECK (kick IS NULL OR does = 'kick_then_mute'),
    ok          INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX strikes_by_player ON strikes (player, rule);

CREATE TABLE banned_names (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL,
    folded  TEXT NOT NULL UNIQUE,
    by_name TEXT,
    time    INTEGER NOT NULL,
    note    TEXT
) STRICT;

CREATE TABLE names_allowed (
    folded  TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    rule    INTEGER REFERENCES word_rules (id),
    by_name TEXT,
    time    INTEGER NOT NULL
) STRICT;

CREATE TABLE no_votes (
    id        INTEGER PRIMARY KEY,
    player    INTEGER NOT NULL REFERENCES players (id),
    by_name   TEXT NOT NULL,
    by_rank   TEXT,
    reason    TEXT,
    server    INTEGER REFERENCES servers (id),
    since     INTEGER NOT NULL,
    until     INTEGER,
    lifted    INTEGER,
    lifted_by TEXT
) STRICT;

-- A probationary moderator's acting commands wait here for a moderator or admin. needs: 'admin' when only an admin
-- may confirm it (a strike whose next step is the ban), NULL for a moderator or admin. ran: what ran when it was
-- confirmed, as the command typed ("!kick Dave 1h spam"); outcome: what the confirmer was told.
CREATE TABLE requests (
    id          INTEGER PRIMARY KEY,
    slot        INTEGER,
    time        INTEGER NOT NULL,
    server      INTEGER REFERENCES servers (id),
    by_player   INTEGER REFERENCES players (id),
    by_name     TEXT NOT NULL,
    command     TEXT NOT NULL,
    target      INTEGER REFERENCES players (id),
    target_name TEXT,
    words       TEXT,               -- JSON
    status      TEXT NOT NULL,
    decided     INTEGER,
    decided_by  TEXT,
    done        INTEGER,
    why         TEXT,
    outcome     TEXT,
    told        INTEGER NOT NULL DEFAULT 0,
    needs       TEXT CHECK (needs IS NULL OR needs = 'admin'),
    ran         TEXT
) STRICT;

CREATE TABLE notices (
    id        INTEGER PRIMARY KEY,
    time      INTEGER NOT NULL,
    player    INTEGER NOT NULL REFERENCES players (id),
    text      TEXT NOT NULL,
    delivered INTEGER
) STRICT;

-- The voice toggles (B2): a timed one running, what to put back, and when.
CREATE TABLE voice_toggles (
    server  INTEGER NOT NULL REFERENCES servers (id),
    key     TEXT NOT NULL,
    value   TEXT NOT NULL,
    before  TEXT,
    had_own INTEGER NOT NULL,
    until   INTEGER NOT NULL,
    by_name TEXT,
    time    INTEGER NOT NULL,
    PRIMARY KEY (server, key)
) STRICT;

-- Each key the toggles put in a server's own block, and whether the block set it itself before they first did: one
-- the toggles wrote, switched back to what [defaults] gives, comes out of the block again.
CREATE TABLE voice_toggled (
    server  INTEGER NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    key     TEXT NOT NULL,
    had_own INTEGER NOT NULL,
    time    INTEGER NOT NULL,
    PRIMARY KEY (server, key)
) STRICT;

CREATE TABLE chat (
    time    INTEGER NOT NULL,
    server  INTEGER REFERENCES servers (id),
    player  INTEGER REFERENCES players (id),
    name    TEXT NOT NULL,
    channel TEXT NOT NULL,
    text    TEXT NOT NULL
) STRICT;
CREATE INDEX chat_by_time ON chat (time);
CREATE INDEX chat_by_player ON chat (player, time);

CREATE TABLE notes (
    id      INTEGER PRIMARY KEY,
    player  INTEGER NOT NULL REFERENCES players (id),
    text    TEXT NOT NULL,
    by_name TEXT NOT NULL,
    by_id   TEXT,
    time    INTEGER NOT NULL,
    expires INTEGER
) STRICT;

CREATE TABLE flags (
    player  INTEGER NOT NULL REFERENCES players (id),
    flag    TEXT NOT NULL,
    why     TEXT,
    by_name TEXT NOT NULL,
    by_id   TEXT,
    time    INTEGER NOT NULL,
    PRIMARY KEY (player, flag)
) STRICT;

-- server NULL: every server. Once a minute at most.
CREATE TABLE interval_messages (
    id       INTEGER PRIMARY KEY,
    server   INTEGER REFERENCES servers (id) ON DELETE CASCADE,
    every    INTEGER NOT NULL CHECK (every >= 60),
    text     TEXT NOT NULL,
    position INTEGER NOT NULL
) STRICT;

-- Discord ------------------------------------------------------------------------------------------------------------

CREATE TABLE discord_kinds (
    kind         TEXT PRIMARY KEY,
    channel      TEXT,
    colour       TEXT,
    ping         TEXT,
    silent       INTEGER,
    post         INTEGER,
    remove_after INTEGER,
    stale_after  INTEGER,
    closes_to    TEXT,
    part         TEXT CHECK (part IN ('HRGK', 'SUPT', 'VRGL')),
    shape        TEXT CHECK (shape IN ('ticket', 'log', 'post'))  -- what it is wherever it's sent (discord.toml's `as`)
) STRICT;

-- A read-only channel showing one server as if you were in it (D14): chat, game changes, votes, joins.
CREATE TABLE server_feeds (
    server  INTEGER PRIMARY KEY REFERENCES servers (id) ON DELETE CASCADE,
    channel TEXT NOT NULL,
    shows   TEXT NOT NULL DEFAULT '["all"]'      -- JSON: what goes in
) STRICT;

-- Ticket numbers are never used twice, even after starting over: AUTOINCREMENT.
-- A name kept beside an id (player_name, reporter_name, member_name) is the name as it was then, for the record: the
-- id says who, and their name now is elsewhere.
CREATE TABLE tickets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    opened      INTEGER NOT NULL,
    touched     INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    state       TEXT NOT NULL CHECK (state IN ('open', 'active', 'stale', 'closed', 'filed')),
    owner       TEXT,
    player      INTEGER REFERENCES players (id),
    player_name TEXT,
    server      INTEGER REFERENCES servers (id),
    problem     TEXT,
    card        TEXT,               -- JSON; dropped 90 days after closing
    part        TEXT,
    places      TEXT                -- JSON: the channels, message and thread it's in
) STRICT;
CREATE INDEX tickets_by_player ON tickets (player);
CREATE INDEX tickets_open ON tickets (state, problem);

CREATE TABLE ticket_lines (
    ticket INTEGER NOT NULL REFERENCES tickets (id),
    time   INTEGER NOT NULL,
    text   TEXT NOT NULL
) STRICT;
CREATE INDEX ticket_lines_by_ticket ON ticket_lines (ticket, time);

CREATE TABLE reports (
    id            INTEGER PRIMARY KEY,
    time          INTEGER NOT NULL,
    reporter      TEXT NOT NULL,
    reporter_name TEXT,
    player        INTEGER REFERENCES players (id),
    why      TEXT,
    source   TEXT,
    ticket   INTEGER REFERENCES tickets (id),
    upheld   INTEGER
) STRICT;

CREATE TABLE appeals (
    id          INTEGER PRIMARY KEY,
    time        INTEGER NOT NULL,
    member      TEXT NOT NULL,
    member_name TEXT,
    player      INTEGER REFERENCES players (id),
    about   TEXT,
    ticket  INTEGER REFERENCES tickets (id),
    outcome TEXT,
    decided INTEGER,
    proved  INTEGER,
    again   INTEGER
) STRICT;

CREATE TABLE appeal_codes (
    player INTEGER PRIMARY KEY REFERENCES players (id),
    code   TEXT NOT NULL UNIQUE,
    time   INTEGER NOT NULL
) STRICT;

CREATE TABLE links (
    player  INTEGER PRIMARY KEY REFERENCES players (id),
    member  TEXT NOT NULL UNIQUE,
    shown   TEXT,
    names   TEXT,
    time    INTEGER NOT NULL,
    by_name TEXT
) STRICT;

CREATE TABLE link_codes (
    code    TEXT PRIMARY KEY,
    player  INTEGER NOT NULL REFERENCES players (id),
    expires INTEGER NOT NULL
) STRICT;

CREATE TABLE sides (
    player INTEGER PRIMARY KEY REFERENCES players (id),
    side   TEXT NOT NULL,
    forced INTEGER NOT NULL DEFAULT 0,
    time   INTEGER NOT NULL
) STRICT;

-- /notify: what a member asked to be pinged about, on one server (or every server: server NULL).
CREATE TABLE subscriptions (
    id     INTEGER PRIMARY KEY,
    member TEXT NOT NULL,
    kind   TEXT NOT NULL,
    value  TEXT NOT NULL DEFAULT '',
    server INTEGER REFERENCES servers (id) ON DELETE CASCADE,
    last   INTEGER
) STRICT;
CREATE UNIQUE INDEX subscriptions_one ON subscriptions (member, kind, value, ifnull(server, 0));

CREATE TABLE discord_posts (
    key     TEXT PRIMARY KEY,
    message TEXT,
    value   TEXT,
    time    INTEGER NOT NULL
) STRICT;

-- Alert repeat windows and call cooldowns, so a restart doesn't post them again.
CREATE TABLE cooldowns (
    key   TEXT PRIMARY KEY,
    until INTEGER NOT NULL
) STRICT;

CREATE TABLE tidy (
    channel TEXT NOT NULL,
    message TEXT NOT NULL,
    due     INTEGER NOT NULL,
    why     TEXT,
    PRIMARY KEY (channel, message)
) STRICT;

-- Stats --------------------------------------------------------------------------------------------------------------

-- Each game's raw report, exactly as the server sent it (the request body, signed), zstd: the record of every game
-- played. status and answer: the stats service's answer to it (the body zstd), which `official` is read from. The
-- reports the Python exporter brought over are its copies, with stand-ins for player IDs (`P-` and 10 letters, made
-- with secrets.standin_key): meta.python_game_reports says which.
CREATE TABLE game_reports (
    id       INTEGER PRIMARY KEY,
    server   INTEGER REFERENCES servers (id),
    game_id  TEXT NOT NULL UNIQUE,
    received INTEGER NOT NULL,
    report   BLOB NOT NULL,
    status   INTEGER,
    answer   BLOB
) STRICT;

-- Worked out from the reports (crates/stats), and rebuilt from them; games older than the raw reports Python kept
-- (30 days) came over as these rows alone. Small numbers stand for the long keys (a player is players.id, a medal or
-- a weapon stat_names.id): written out in full they came to over 1 GB a year.
-- winner: a team's number, 'tie', or '' (free-for-all, or nobody). red, blue: team 0's and team 1's scores.
CREATE TABLE games (
    id        INTEGER PRIMARY KEY,
    game_id   TEXT NOT NULL UNIQUE,
    server    INTEGER REFERENCES servers (id),
    map       TEXT NOT NULL,
    map_title TEXT NOT NULL,
    variant   TEXT NOT NULL,
    mode      TEXT NOT NULL,
    team_game INTEGER NOT NULL,
    ranked    INTEGER NOT NULL,
    started   INTEGER NOT NULL,     -- 0 when the report didn't say
    ended     INTEGER NOT NULL,
    red       INTEGER,
    blue      INTEGER,
    winner    TEXT NOT NULL,
    players   INTEGER NOT NULL,
    received  INTEGER NOT NULL
) STRICT;
CREATE INDEX games_by_ended ON games (ended);

-- Each player's part in a game. ended: the game's, so a period's rows are read without the games.
CREATE TABLE game_players (
    id          INTEGER PRIMARY KEY,
    game        INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    player      INTEGER NOT NULL REFERENCES players (id),
    name        TEXT NOT NULL,
    team        INTEGER,
    place       INTEGER NOT NULL,
    score       INTEGER NOT NULL,
    kills       INTEGER NOT NULL,
    deaths      INTEGER NOT NULL,
    assists     INTEGER NOT NULL,
    betrayals   INTEGER NOT NULL,
    suicides    INTEGER NOT NULL,
    headshots   INTEGER NOT NULL,
    best_streak INTEGER NOT NULL,
    seconds     INTEGER NOT NULL,
    quit        INTEGER NOT NULL,
    result      TEXT NOT NULL CHECK (result IN ('win', 'loss', 'tie', 'none')),
    ended       INTEGER NOT NULL,
    UNIQUE (game, player)
) STRICT;
CREATE INDEX game_players_by_player ON game_players (player, ended);
CREATE INDEX game_players_by_ended ON game_players (ended);

-- Every medal and weapon a report has named, once.
CREATE TABLE stat_names (
    id   INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('medal', 'weapon')),
    name TEXT NOT NULL,
    UNIQUE (kind, name)
) STRICT;

CREATE TABLE game_medals (
    part  INTEGER NOT NULL REFERENCES game_players (id) ON DELETE CASCADE,
    medal INTEGER NOT NULL REFERENCES stat_names (id),
    count INTEGER NOT NULL,
    PRIMARY KEY (part, medal)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_medals_by_medal ON game_medals (medal);

CREATE TABLE game_weapons (
    part      INTEGER NOT NULL REFERENCES game_players (id) ON DELETE CASCADE,
    weapon    INTEGER NOT NULL REFERENCES stat_names (id),
    kills     INTEGER NOT NULL,
    deaths    INTEGER NOT NULL,
    headshots INTEGER NOT NULL,
    betrayals INTEGER NOT NULL,
    suicides  INTEGER NOT NULL,
    PRIMARY KEY (part, weapon)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_weapons_by_weapon ON game_weapons (weapon);

-- Kills and deaths between two players, summed by month (yyyymm, UTC): nemesis, head to head.
CREATE TABLE versus (
    player INTEGER NOT NULL REFERENCES players (id),
    other  INTEGER NOT NULL REFERENCES players (id),
    month  INTEGER NOT NULL,
    kills  INTEGER NOT NULL,
    deaths INTEGER NOT NULL,
    PRIMARY KEY (player, other, month)
) STRICT, WITHOUT ROWID;

-- Each player's record on the stats service, as its newest answer gave it (one game behind: the answer is the record
-- from before the game just sent).
CREATE TABLE official (
    player        INTEGER PRIMARY KEY REFERENCES players (id),
    name          TEXT NOT NULL,
    rank          INTEGER,
    title         TEXT NOT NULL,
    grade         INTEGER,
    exp           INTEGER,
    skill         INTEGER,
    highest_skill INTEGER,
    games         INTEGER,
    wins          INTEGER,
    losses        INTEGER,
    ties          INTEGER,
    quits         INTEGER,
    kills         INTEGER,
    deaths        INTEGER,
    assists       INTEGER,
    betrayals     INTEGER,
    suicides      INTEGER,
    headshots     INTEGER,
    best_streak   INTEGER,
    seconds       INTEGER,
    score         INTEGER,
    first_seen    INTEGER,
    last_seen     INTEGER,
    as_of         INTEGER NOT NULL
) STRICT;

-- A game's kill feed, kept 14 days: JSON [[seconds into the game, killer ID, killer's name, victim ID, victim's name,
-- the kill's report byte], ...], zstd.
CREATE TABLE game_kills (
    game       INTEGER PRIMARY KEY REFERENCES games (id) ON DELETE CASCADE,
    kills      BLOB NOT NULL,
    kept_until INTEGER NOT NULL
) STRICT;

CREATE TABLE seasons (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    started    INTEGER NOT NULL,
    ends       INTEGER,
    ended      INTEGER,
    started_by TEXT,
    ended_by   TEXT
) STRICT;
