"""prepare_for_rust and the Python exporter (updates/forrust.py, updates/rustdb.py): a made-up install's records in the
Rust Huragok's database, table by table, with the install left as it was and no secret said anywhere."""

from __future__ import annotations

import asyncio
import hashlib
import json
import sqlite3
import time
from contextlib import closing
from pathlib import Path
from typing import Any

import pytest

from testkit import ENGINE, REPO
from testkit.forrust import (ALICE, ALPHA_KEY, ALSO, BOB, CAROL, DAVE, ERIN, FRANK, NOW, SEED, STANDIN_KEY, TOKEN,
                             WEBHOOK, made_up_install)

from huragok.core.settings import load, reload_into
from huragok.players.automod.rules import parse_line
from huragok.updates import forrust, rustdb

RUST_SCHEMA = REPO.parent / "HURAGOK" / "crates" / "db" / "src" / "schema_1.sql"
GOLDEN_LADDERS = REPO.parent / "HURAGOK" / "crates" / "vergil" / "tests" / "golden" / "ladders.json"


@pytest.fixture
def exported(tmp_path: Path) -> tuple[Path, sqlite3.Connection]:
    settings = load(str(made_up_install(tmp_path / "install")))
    path = tmp_path / "huragok.db"
    rustdb.export(settings, path, now=NOW, say=lambda line: None)
    db = sqlite3.connect(str(path))
    yield settings, db
    db.close()


def one(db: sqlite3.Connection, sql: str, *params: Any) -> Any:
    row = db.execute(sql, params).fetchone()
    return None if row is None else row[0] if len(row) == 1 else tuple(row)


def unframe(blob: bytes) -> bytes:
    """A zstd frame of raw blocks, read back (rustdb.zstd_frame's own layout): what Rust's zstd reads it as."""
    assert blob[:4] == bytes.fromhex("28b52ffd") and blob[4] == 0xC0 and blob[5] == 0x38
    size, at, out = int.from_bytes(blob[6:14], "little"), 14, bytearray()
    while True:
        header = int.from_bytes(blob[at:at + 3], "little")
        last, kind, length = header & 1, (header >> 1) & 3, header >> 3
        assert kind == 0, "a raw block"
        out += blob[at + 3:at + 3 + length]
        at += 3 + length
        if last:
            break
    assert at == len(blob) and len(out) == size
    return bytes(out)


def unpack(blob: bytes) -> bytes:
    """A zstd blob: a frame of raw blocks read back here, one a zstd module compressed by that module."""
    if blob[4:6] == bytes((0xC0, 0x38)):
        return unframe(blob)
    try:
        from compression import zstd  # type: ignore[import-not-found]

        return bytes(zstd.decompress(blob))
    except ImportError:
        import zstandard  # type: ignore[import-not-found]

        return bytes(zstandard.ZstdDecompressor().decompress(blob, max_output_size=1 << 30))


# The schema -----------------------------------------------------------------------------------------------------------

def test_the_bundled_schema_is_the_rust_db_crates_byte_for_byte() -> None:
    """The release zip has no HURAGOK/: the package carries a copy of the contract, which must never drift from it."""
    if not RUST_SCHEMA.is_file():
        pytest.skip("HURAGOK/ isn't beside this repository")
    bundled = (ENGINE / "huragok" / "updates" / "rust_schema_1.sql").read_bytes()
    assert bundled == RUST_SCHEMA.read_bytes(), ("updates/rust_schema_1.sql differs from HURAGOK/crates/db/src/"
                                                  "schema_1.sql: copy it over, and look at what the exporter writes")


def test_an_export_is_schema_version_1_and_every_link_holds(exported: Any) -> None:
    _, db = exported
    assert one(db, "SELECT value FROM meta WHERE key = 'schema_version'") == "1"
    assert one(db, "SELECT value FROM meta WHERE key = 'schema_sha256'") == hashlib.sha256(
        rustdb.schema_sql().encode("utf-8")).hexdigest(), "which draft of schema 1 it was made for"
    assert db.execute("PRAGMA foreign_key_check").fetchall() == []
    assert one(db, "PRAGMA integrity_check") == "ok"
    fresh = sqlite3.connect(":memory:")
    fresh.executescript(rustdb.schema_sql())
    shape = "SELECT type, name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name"
    assert db.execute(shape).fetchall() == fresh.execute(shape).fetchall()


# Servers and players ------------------------------------------------------------------------------------------------------

def test_a_server_is_known_by_its_stats_key_never_its_seed_or_its_name(exported: Any, tmp_path: Path) -> None:
    settings, db = exported
    rows = {name: (key, slug, gone) for name, key, slug, gone in db.execute(
        "SELECT name, stats_key, slug, gone FROM servers")}
    assert rows["Alpha"] == (ALPHA_KEY, "alpha", None)
    assert rows["Bravo"] == (None, "bravo", None)  # no key yet: known by its folder until it makes one
    assert rows["Charlie"][0] is None  # a folder copied by hand, Alpha's key and all: held
    assert rows["Old Server"][2] is not None  # only the ledger names it: a server that's gone
    assert one(db, "SELECT folder FROM servers WHERE name = 'Alpha'") == str(settings.servers[0].folder)
    assert SEED.encode() not in (tmp_path / "huragok.db").read_bytes()


def test_players_their_names_and_only_the_addresses_of_the_last_90_days(exported: Any) -> None:
    _, db = exported
    assert one(db, "SELECT name, visits FROM players WHERE player_id = ?", BOB) == ("Bob", 9)
    assert one(db, "SELECT COUNT(*) FROM player_names n JOIN players p ON p.id = n.player WHERE p.player_id = ?",
               BOB) == 2
    assert [row[0] for row in db.execute("SELECT ip FROM player_ips")] == ["203.0.113.1"]
    # Named only in commands.toml (never joined): a player of their own, with no visits
    assert one(db, "SELECT visits FROM players WHERE player_id = ?", FRANK) == 0


# Moderation ------------------------------------------------------------------------------------------------------------

def test_the_ledger_keeps_its_case_numbers_and_says_how_far_each_went(exported: Any) -> None:
    _, db = exported
    case = "SELECT kind, duration, expires, reach, by_name, by_rank, target_ip, picked_as FROM actions WHERE id = ?"
    assert one(db, case, 1) == ("mute", 1800, NOW - 5 * 86400 + 1800, "every", "Mod", "moderator", None, "#4")
    assert one(db, case, 2)[:3] == ("ban", 3600, NOW - 4 * 86400 + 3600)
    assert one(db, case, 5)[6] == "198.51.100.7"  # a ban by address
    assert one(db, "SELECT by_player FROM actions WHERE id = 2") == one(db, "SELECT id FROM players WHERE player_id = ?",
                                                                       BOB)
    assert one(db, "SELECT by_player, by_name, by_member FROM actions WHERE id = 3") == (None, "Alice", "555")  # from Discord
    assert one(db, "SELECT COUNT(*) FROM actions WHERE by_member IS NOT NULL") == 1
    assert one(db, "SELECT s.name FROM actions a JOIN servers s ON s.id = a.server WHERE a.id = 6") == "Old Server"


def test_each_line_of_the_word_list_is_a_rule_with_its_steps_and_strikes_point_at_its_id(exported: Any) -> None:
    _, db = exported
    rules = {name: (number, report_only, position, retired) for number, name, report_only, position, retired in
             db.execute("SELECT id, name, report_only, position, retired FROM word_rules")}
    assert [name for name, _ in sorted(rules.items(), key=lambda item: item[1][0])] == [
        "slurs", "rude", "ask", "rule4", "rule5", "oldlist"]
    assert rules["slurs"][:3] == (1, 0, 3) and rules["ask"][1] == 1
    assert rules["rule4"][3] is not None and rules["oldlist"][3] is not None  # a line that doesn't read; a list gone
    assert one(db, "SELECT words FROM word_rules WHERE name = 'slurs'") == "badword\n-badwordy"
    steps = db.execute("SELECT step, does, duration, kick FROM word_rule_steps WHERE rule = 1 ORDER BY step").fetchall()
    assert steps == [(1, "mute", 86400, None), (2, "mute", 604800, None), (3, "kick", 3600, None),
                     (4, "kick", 86400, None), (5, "ban", None, None)]
    assert one(db, "SELECT COUNT(*) FROM word_rule_steps WHERE rule = 3") == 0  # only reports
    strikes = db.execute("SELECT s.id, r.name, s.step, s.action FROM strikes s JOIN word_rules r ON r.id = s.rule "
                         "ORDER BY s.id").fetchall()
    assert strikes == [(1, "slurs", 1, 4), (2, "slurs", 2, None), (3, "oldlist", 1, None), (4, "rule5", 1, None)]
    # What each did as Python wrote it, whatever the rule says now, and whether it worked
    did = db.execute("SELECT does, duration, kick, ok FROM strikes ORDER BY id").fetchall()
    assert did == [("mute", 86400, None, 1), ("mute", 604800, None, 1), ("kick", None, None, 1), ("mute", 600, None, 1)]


def test_a_kick_then_a_mute_keeps_both_times() -> None:
    rule = parse_line("w | 10m, perm | 0, 5d, 1d |  | slurs", 1)
    assert rustdb.rule_steps(rule) == [(1, "kick_then_mute", 600, 432000), (2, "kick_then_mute", None, 86400),
                                       (3, "kick", 86400, None)]
    plain = parse_line("w | 1h, 1d | 1 | | x", 1)
    assert rustdb.rule_steps(plain)[1] == (2, "kick_then_mute", 86400, None)  # the server's own kick, then the mute


def short(seconds: int) -> str:
    """vergil's short_time: the largest whole unit, never weeks."""
    for size, unit in ((86400, "d"), (3600, "h"), (60, "m"), (1, "s")):
        if seconds % size == 0:
            return f"{seconds // size}{unit}"
    raise AssertionError(seconds)


def said(does: str, duration: int | None, kick: int | None) -> str:
    """A step row as vergil's Does says it ("kick 1h + mute perm"), as the golden file has Python's steps."""
    mute = "perm" if duration is None else short(duration)
    return {"mute": f"mute {mute}", "mute_for_good": "mute perm", "ban": "ban",
            "kick": "kick" if duration is None else f"kick {mute}",
            "kick_then_mute": ("kick" if kick is None else f"kick {short(kick)}") + f" + mute {mute}"}[does]


def test_every_golden_line_climbs_the_ladder_the_python_version_climbed_strike_for_strike() -> None:
    """Vergil's golden file (300 lines run through this Python): each line converted as the export converts it gives
    Python's own step for every strike."""
    if not GOLDEN_LADDERS.is_file():
        pytest.skip("HURAGOK/ isn't beside this repository")
    cases = json.loads(GOLDEN_LADDERS.read_text(encoding="utf-8"))["lines"]
    for case in cases:
        rows = rustdb.rule_steps(parse_line(case["line"], 1))
        climbed = []
        for strike in range(1, len(case["steps"]) + 1):
            here = [row for row in rows if row[0] <= strike]
            climbed.append(said(*here[-1][1:]) if here else "report")  # a line that only reports has no steps
        assert climbed == case["steps"], case["line"]


def test_both_mute_lists_are_one_and_a_mute_waiting_for_them_has_no_start_yet(exported: Any) -> None:
    _, db = exported
    rows = db.execute("SELECT action, time, by_name, reason, duration, starts, ends FROM mutes ORDER BY id").fetchall()
    assert rows[0] == (1, NOW - 5 * 86400 + 1, "Mod", "spam", 1800, NOW - 5 * 86400 + 1, NOW - 5 * 86400 + 1801)
    assert rows[1][:5] == (4, NOW - 3 * 86400, "Vergil", "slurs", 86400)  # its strike's ledger row
    assert rows[2][5:] == (None, None)  # waiting: it starts as they join, and ends its duration after


def test_huragoks_own_list_ranks_and_command_ranks(exported: Any) -> None:
    _, db = exported
    standing = db.execute("SELECT kind, p.player_id, ip, action, expires FROM standing s LEFT JOIN players p "
                          "ON p.id = s.player ORDER BY s.id").fetchall()
    assert standing[0] == ("kick", BOB, None, 2, NOW - 4 * 86400 + 3601)  # a ban with a time is a kick
    assert standing[1] == ("ban", None, "198.51.100.7", 5, None)
    assert standing[2][:2] == ("admin", ERIN) and standing[3][:2] == ("kick", DAVE)
    ranks = dict(db.execute("SELECT p.player_id, rank FROM ranks r JOIN players p ON p.id = r.player"))
    assert ranks == {ALICE: "faculty", ERIN: "admin", BOB: "moderator", CAROL: "probationary", FRANK: "member"}
    assert dict(db.execute("SELECT command, rank FROM command_ranks")) == {"mute": "moderator", "kick": "off"}


def test_the_players_records_and_what_runs_out_left_out(exported: Any) -> None:
    _, db = exported
    assert one(db, "SELECT text FROM chat") == "hi all"  # the 40-day-old line is past chat's 30 days
    assert one(db, "SELECT COUNT(*) FROM notices") == 1  # one given 50 days ago is past its 30
    assert one(db, "SELECT COUNT(*) FROM ballots") == 1
    assert one(db, "SELECT status, slot, done, words FROM requests") == ("waiting", 1, None, '["slurs"]')
    assert one(db, "SELECT value, before, until FROM voice_toggles") == ("false", "true", NOW + 300)
    assert db.execute("SELECT server, every, text FROM interval_messages ORDER BY id").fetchall() == [
        (None, 1800, "Hello from Mombasa"), (1, 3600, "Alpha only")]
    names = db.execute("SELECT name, folded, by_name, note FROM banned_names ORDER BY id").fetchall()
    assert names == [("BadName", "badname", "Alice", "spam"), ("*lic*", "lic", None, None)]
    assert one(db, "SELECT folded, rule FROM names_allowed") == ("askwordy", 3)


# Settings and secrets ---------------------------------------------------------------------------------------------

def test_only_settings_that_differ_from_the_defaults_and_rust_keeps(exported: Any) -> None:
    settings, db = exported
    rows = {(scope, key): json.loads(value) for scope, key, value in db.execute("SELECT scope, key, value FROM settings")}
    huragok = {key: value for (scope, key), value in rows.items() if scope == ""}
    assert huragok == {"servers_folder": str(settings.servers_folder), "restarts.daily_restart": "04:00",
                       "restarts.backoff_seconds": [5, 10, 30], "updates.beta": True,
                       "process.priority": "above_normal", "watchdog.memory_mb": 6000,
                       "automod.forget_after_days": 30, "commands.cooldown_seconds": 5}
    bravo = one(db, "SELECT id FROM servers WHERE name = 'Bravo'")
    assert {key: value for (scope, key), value in rows.items() if scope == f"server:{bravo}"} == {
        "autostart": False, "priority": "normal", "daily_restart": None}
    discord = {key: value for (scope, key), value in rows.items() if scope == "discord"}
    assert discord == {"mode": "bot", "guild": "1234567890", "channels.staff": "#staff-tickets"}
    assert one(db, "SELECT channel, colour, post FROM discord_kinds WHERE kind = 'vergil-strike'") == ("staff",
                                                                                                        "#112233", 1)
    # A kind's `as` (what it is wherever it's sent) is discord_kinds.shape; one without it has none
    assert one(db, "SELECT shape FROM discord_kinds WHERE kind = 'vergil-name-ban'") == "post"
    assert one(db, "SELECT shape FROM discord_kinds WHERE kind = 'vergil-strike'") is None


def test_the_secrets_are_kept_and_never_said(tmp_path: Path) -> None:
    root = tmp_path / "install"
    settings = load(str(made_up_install(root)))
    said: list[str] = []
    outcome = forrust.export_now(settings, now=NOW, echo=said.append)
    assert outcome["ok"], outcome
    with closing(sqlite3.connect(str(forrust.target(settings)))) as db:
        secrets = dict(db.execute("SELECT name, value FROM secrets"))
        settings_text = "\n".join(value for (value,) in db.execute("SELECT value FROM settings"))
    # Every webhook address is a secret: the moderation feed's, and [feeds] also's (D1 posts through the bot alone,
    # but an address is as good as a password)
    assert secrets == {"discord_token": TOKEN.encode(), "standin_key": bytes.fromhex(STANDIN_KEY),
                       "discord_webhook:feed.moderation.webhook": WEBHOOK.encode(),
                       "discord_webhook:feeds.also.1": ALSO.encode()}
    assert WEBHOOK not in settings_text and ALSO not in settings_text and "webhooks" not in settings_text
    for text in ("\n".join(said), (root / "logs" / forrust.LOG).read_text(encoding="utf-8"),
                 forrust.status_path(settings).read_text(encoding="utf-8")):
        for secret in (TOKEN, STANDIN_KEY, SEED, WEBHOOK, ALSO):
            assert secret not in text


def test_the_install_is_left_exactly_as_it_was(tmp_path: Path) -> None:
    root = tmp_path / "install"
    settings = load(str(made_up_install(root)))

    def files() -> dict[str, str]:
        return {path.relative_to(root).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in sorted(root.rglob("*")) if path.is_file()}

    before = files()
    assert forrust.export_now(settings, now=NOW)["ok"]
    after = files()
    written = {name for name in after if name.startswith("records/for-rust/") or name == f"logs/{forrust.LOG}"}
    assert {name: digest for name, digest in after.items() if name not in written} == before
    assert written == {"records/for-rust/huragok.db", "records/for-rust/last-export.json", f"logs/{forrust.LOG}"}


def test_huragok_running_its_database_is_read_where_it_is(tmp_path: Path) -> None:
    """With Huragok running (the database open, in WAL mode), one snapshot is read where it is, and what Huragok
    writes meanwhile isn't half in it."""
    root = tmp_path / "install"
    settings = load(str(made_up_install(root)))
    running = sqlite3.connect(str(settings.database), isolation_level=None)
    running.execute("PRAGMA journal_mode=WAL")
    running.execute("INSERT INTO players (id, first_seen, last_seen, last_name, visits) VALUES (?, 1, 1, 'New', 1)",
                    ("9" * 64,))
    said: list[str] = []
    try:
        done = rustdb.export(settings, tmp_path / "huragok.db", now=NOW, say=said.append)
    finally:
        running.close()
    assert any("read only where it is" in line for line in said)
    assert done.rows["players"] == 7


# Stats and Discord ------------------------------------------------------------------------------------------------

def test_the_last_30_days_raw_reports_their_kill_feeds_and_the_seasons(exported: Any) -> None:
    _, db = exported
    reports = db.execute("SELECT id, game_id, received, report, status, answer FROM game_reports").fetchall()
    assert [(game, received) for _, game, received, *_ in reports] == [("game-1", NOW - 2 * 86400)]  # not the 45-day one
    body = json.loads(unpack(reports[0][3]))
    assert body["report"]["game_id"] == "game-1" and body["report"]["players"][0]["id"].startswith("P-")
    assert reports[0][4] == 202 and json.loads(unpack(reports[0][5]))["players"][0]["title"] == "Sergeant"
    # Which reports are Python's (their IDs are stand-ins): the Rust stats read them with secrets.standin_key
    which = json.loads(one(db, "SELECT value FROM meta WHERE key = 'python_game_reports'"))
    assert (which["first"], which["last"]) == (reports[0][0], reports[0][0]) and "stand-ins" in which["what"]
    # Each game's feed hangs off its game: game-2 has no raw report and keeps its feed; game-old's is past 14 days
    kills = db.execute("SELECT g.game_id, k.kills, k.kept_until FROM game_kills k JOIN games g ON g.id = k.game "
                       "ORDER BY g.id").fetchall()
    assert [(game, until) for game, _, until in kills] == [("game-1", NOW - 2 * 86400 + 14 * 86400),
                                                           ("game-2", NOW - 2 * 86400 + 900 + 14 * 86400)]
    assert json.loads(unpack(kills[0][1]))[0][2] == "Alice"
    assert one(db, "SELECT name, ends, started_by FROM seasons") == ("Season 1", NOW + 60 * 86400, "Alice")


def test_the_worked_out_stats_come_over_by_the_same_numbers_older_games_too(exported: Any) -> None:
    """stats.py's rows: games older than the 30 days of raw reports exist only as these, so they all come over."""
    _, db = exported
    games = db.execute("SELECT g.id, g.game_id, s.name, s.gone IS NOT NULL, g.ended, g.winner FROM games g "
                       "JOIN servers s ON s.id = g.server ORDER BY g.id").fetchall()
    assert [row[:4] for row in games] == [(1, "game-1", "Alpha", 0), (2, "game-2", "Alpha", 0),
                                          (3, "game-old", "Old Server", 1)]
    assert games[0][4:] == (NOW - 2 * 86400, "0"), "times in whole seconds"
    parts = db.execute("SELECT p.id, p.game, pl.player_id, p.result, p.kills FROM game_players p JOIN players pl "
                       "ON pl.id = p.player ORDER BY p.id").fetchall()
    assert parts[:2] == [(1, 1, ALICE, "win", 12), (2, 1, BOB, "loss", 1)] and len(parts) == 6
    assert db.execute("SELECT n.kind, n.name, SUM(m.count) FROM game_medals m JOIN stat_names n ON n.id = m.medal "
                      "GROUP BY n.id").fetchall() == [("medal", "double_kill", 6)]
    assert one(db, "SELECT SUM(w.headshots) FROM game_weapons w JOIN stat_names n ON n.id = w.weapon "
                   "WHERE n.name = 'battle_rifle'") == 21
    versus = db.execute("SELECT me.player_id, them.player_id, v.month, v.kills FROM versus v JOIN players me ON "
                        "me.id = v.player JOIN players them ON them.id = v.other ORDER BY v.month, me.player_id").fetchall()
    assert versus == [(ALICE, BOB, 202611, 12), (ALICE, BOB, 202701, 24), (BOB, ALICE, 202701, 2)]
    assert one(db, "SELECT o.title, o.exp, o.seconds, o.as_of FROM official o JOIN players p ON p.id = o.player "
                   "WHERE p.player_id = ?", ALICE) == ("Sergeant", 37, 36000, NOW - 2 * 86400)


def test_each_servers_relay_comes_over_with_its_port_and_a_real_give_up(exported: Any) -> None:
    """statsrelay.py's record: a server still running after the switch reports to its old port, which the Rust relay
    listens on again; a give-up 0.6 made on a lookup's 404 is none (as 0.7.0 takes it back), one on a refused game
    holds; a relay's address is never taken for the service."""
    _, db = exported
    relays = {name: row for name, *row in db.execute(
        "SELECT s.name, r.upstream, r.port, r.gave_up, r.why FROM stats_relay r JOIN servers s ON s.id = r.server")}
    assert relays["Alpha"] == ["http://148.251.153.44:8792", 45777, None, None]
    assert relays["Bravo"][2] is None, "stopped by 0.6 on a lookup's 404: not a give-up"
    assert relays["Charlie"][2] == NOW and "(422): POST /v1/matches" in relays["Charlie"][3]
    assert "Gone Server" not in relays


def test_discords_records_and_a_ticket_number_never_used_twice(exported: Any) -> None:
    _, db = exported
    assert one(db, "SELECT id, state, part, json_extract(places, '$.message') FROM tickets") == (7, "open", "VRGL", "222")
    assert one(db, "SELECT seq FROM sqlite_sequence WHERE name = 'tickets'") == 12  # Start over emptied 8 to 12
    assert one(db, "SELECT COUNT(*) FROM ticket_lines") == 1  # not the gone ticket's
    assert one(db, "SELECT ticket, again FROM appeals") == (None, -1)
    assert one(db, "SELECT ticket FROM reports") == 7
    assert one(db, "SELECT code FROM link_codes") == "GOOD42"  # the one run out isn't
    # Each /notify on its own server, as Python keyed them
    assert db.execute("SELECT s.name, n.last FROM subscriptions n JOIN servers s ON s.id = n.server "
                      "ORDER BY s.name").fetchall() == [("Alpha", NOW - 3600), ("Bravo", NOW - 7200)]
    # The names as they were then, beside who they are
    assert one(db, "SELECT player_name FROM tickets") == "Dave"
    assert one(db, "SELECT reporter, reporter_name FROM reports") == ("555", "alice")
    assert one(db, "SELECT member, member_name FROM appeals") == ("666", "bob#1")
    assert json.loads(one(db, "SELECT names FROM links"))["member"] == "alice"


def test_a_zstd_frame_of_raw_blocks_holds_any_size() -> None:
    for size in (0, 1, rustdb.RAW_BLOCK - 1, rustdb.RAW_BLOCK, rustdb.RAW_BLOCK + 1, 3 * rustdb.RAW_BLOCK + 7):
        data = bytes(range(256)) * (size // 256) + bytes(size % 256)
        assert unframe(rustdb.zstd_frame(data)) == data


# What the export says, and the switch ---------------------------------------------------------------------------------------

def test_every_kind_of_record_has_a_place_and_whats_left_out_is_said(tmp_path: Path) -> None:
    """The gaps the first export found (1 December 2026) each have a place in Rust's schema now: nothing is left
    behind, and what's left out on purpose is said."""
    settings = load(str(made_up_install(tmp_path / "install")))
    done = rustdb.export(settings, tmp_path / "huragok.db", now=NOW, say=lambda line: None)
    assert done.gaps == []
    assert any("Gone Server" in note for note in done.notes)


def test_requests_keep_who_may_confirm_them_and_what_ran(exported: Any) -> None:
    _, db = exported
    rows = db.execute("SELECT id, status, needs, ran FROM requests ORDER BY id").fetchall()
    assert rows == [(1, "waiting", "admin", None), (2, "confirmed", None, "!kick Dave 2h spam")]


def test_ranks_keep_commands_tomls_notes_read_as_huragok_reads_the_file(tmp_path: Path) -> None:
    """commands.toml saved as Notepad's "Unicode" (UTF-16): core/commandsfile.py's player_notes read UTF-8 only and
    lost every note without a word; the exporter reads it as load_permissions does."""
    root = tmp_path / "install"
    settings_path = made_up_install(root)
    commands = root / "commands.toml"
    commands.write_bytes(commands.read_text(encoding="utf-8").encode("utf-16"))
    settings = load(str(settings_path))
    rustdb.export(settings, tmp_path / "huragok.db", now=NOW, say=lambda line: None)
    with closing(sqlite3.connect(str(tmp_path / "huragok.db"))) as db:
        notes = dict(db.execute("SELECT p.player_id, r.note FROM ranks r JOIN players p ON p.id = r.player"))
    assert notes[ALICE] == "Alice: the host" and notes[BOB] is None


def test_a_key_the_toggles_wrote_comes_over_apart_from_a_timer(exported: Any) -> None:
    _, db = exported
    assert db.execute("SELECT s.name, t.key, t.had_own, t.time FROM voice_toggled t JOIN servers s ON s.id = t.server"
                      ).fetchall() == [("Alpha", "voice_global", 0, NOW - 300)]


def test_a_failed_export_leaves_the_one_before_and_no_half_file(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    settings = load(str(made_up_install(tmp_path / "install")))
    assert forrust.export_now(settings, now=NOW)["ok"]
    target = forrust.target(settings)
    before = target.read_bytes()

    def broken(self: Any) -> None:
        raise sqlite3.OperationalError("disk I/O error")

    monkeypatch.setattr(rustdb._Export, "ballots", broken)
    outcome = forrust.export_now(settings, now=NOW)
    assert not outcome["ok"] and "disk I/O error" in outcome["error"]
    assert target.read_bytes() == before
    assert sorted(path.name for path in target.parent.iterdir()) == ["huragok.db", "last-export.json"]
    assert forrust.last_export(settings)["ok"] is False
    assert "FAILED" in forrust.summary(forrust.last_export(settings))


def test_export_for_rust_on_the_command_line(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    from huragok.commandline import cli

    path = made_up_install(tmp_path / "install")
    assert cli.main(["-c", str(path), "export", "--for-rust", "-o", str(tmp_path / "elsewhere.db")]) == 0
    assert (tmp_path / "elsewhere.db").is_file()
    assert not forrust.status_path(load(str(path))).exists()  # one written elsewhere changes nothing here
    shown = capsys.readouterr().out
    assert "Written" in shown and "left behind" not in shown and TOKEN not in shown


def test_an_export_written_elsewhere_keeps_its_steps_beside_it_and_changes_nothing_here(tmp_path: Path) -> None:
    """The Rust Huragok's takeover asks for its last export with -o into its own data folder (D25): the install's
    folder is then left byte for byte as it was, and every step is still written down, beside the export."""
    root = tmp_path / "install"
    settings = load(str(made_up_install(root)))

    def files() -> dict[str, str]:
        return {path.relative_to(root).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in sorted(root.rglob("*")) if path.is_file()}

    before = files()
    elsewhere = tmp_path / "rust-data" / "takeover" / "huragok.db"
    outcome = forrust.export_now(settings, to=elsewhere, now=NOW)
    assert outcome["ok"], outcome
    assert files() == before
    steps = (elsewhere.parent / forrust.LOG).read_text(encoding="utf-8")
    assert "written" in steps and TOKEN not in steps


def test_prepare_for_rust_is_off_by_default_and_applies_as_its_saved(tmp_path: Path) -> None:
    path = made_up_install(tmp_path / "install")
    settings = load(str(path))
    assert settings.updates.prepare_for_rust is True
    path.write_text(path.read_text(encoding="utf-8").replace("prepare_for_rust = true\n", ""), encoding="utf-8")
    reloaded = reload_into(settings, load(str(path)))
    assert settings.updates.prepare_for_rust is False and "[updates]" in reloaded.applied
    template = (ENGINE / "huragok" / "templates" / "settings.toml").read_text(encoding="utf-8")
    assert "\nprepare_for_rust = false\n" in template


def test_the_job_writes_while_its_on_and_stops_when_its_off(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    settings = load(str(made_up_install(tmp_path / "install")))
    monkeypatch.setattr(forrust, "FIRST_SECONDS", 0.0)
    monkeypatch.setattr(forrust, "LOOK_SECONDS", 0.05)
    job = forrust.ForRust(settings)
    assert job.status_text() == "for Rust: not written yet"

    async def scenario() -> None:
        task = asyncio.ensure_future(job.run())
        try:
            for _ in range(600):
                if job.last is not None:
                    break
                await asyncio.sleep(0.05)
            assert job.last is not None and job.last["ok"], job.last
            assert job.status_text().startswith("for Rust: written ")
            settings.updates.prepare_for_rust = False
            await asyncio.sleep(0.2)
            assert job.status_text() == ""
            stamp = forrust.target(settings).stat().st_mtime_ns
            await asyncio.sleep(0.3)
            assert forrust.target(settings).stat().st_mtime_ns == stamp  # off: nothing new
        finally:
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)

    asyncio.run(scenario())


def test_the_windows_huragok_line_says_how_the_last_export_went(tmp_path: Path, run: Any) -> None:
    from conftest import free_port, staff, write_server_folder, write_settings

    from huragok.huragok import Huragok
    from huragok.window.controllers import LocalController, RemoteController

    async def scenario() -> None:
        write_server_folder(tmp_path / "server", free_port())
        settings = load(write_settings(tmp_path, tmp_path / "server", "[updates]\nprepare_for_rust = true\n",
                                       commands=staff()))
        supervisor = Huragok(settings)
        local = LocalController(supervisor, None)
        assert any(line.startswith("HRGK") and "for Rust: not written yet" in line for line in local.header())
        supervisor.for_rust.last = {"ok": True, "finished": NOW, "rows": {"players": 2}, "size": 2_000_000}
        assert any("for Rust: written " in line and "(2 rows, 2.0 MB)" in line for line in local.header())
        supervisor.superintendent.fleet.write_live()
        live = json.loads((settings.records / "live.json").read_text(encoding="utf-8"))
        assert live["for_rust"].startswith("for Rust: written ")
        assert any("process 4242 · for Rust: written " in line for line in RemoteController(settings, lambda: 4242).header())
        settings.updates.prepare_for_rust = False
        assert not any("for Rust" in line for line in local.header())
        supervisor.storage.close()

    run(scenario())


def test_check_says_how_the_last_export_went(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    import argparse

    from huragok.commandline.check import cmd_check

    path = made_up_install(tmp_path / "install")
    assert forrust.export_now(load(str(path)), now=time.time())["ok"]
    capsys.readouterr()
    cmd_check(argparse.Namespace(config=str(path), set_aside=False))
    shown = capsys.readouterr().out
    assert "For the Rust Huragok" in shown and "on: written as Huragok starts and every hour" in shown
    assert "written " in shown and "no place in Rust's database" not in shown  # every kind has one now


def test_report_takes_how_it_went_never_the_copy(tmp_path: Path) -> None:
    import zipfile

    from huragok.commandline.report import write_report

    path = made_up_install(tmp_path / "install")
    assert forrust.export_now(load(str(path)), now=NOW)["ok"]
    zip_path, _ = write_report(str(path))
    with zipfile.ZipFile(zip_path) as archive:
        names = archive.namelist()
        assert "records/for-rust/last-export.json" in names and f"logs/{forrust.LOG}" in names
        assert not any(name.endswith("huragok.db") for name in names)
        for name in names:
            assert TOKEN.encode() not in archive.read(name), name
