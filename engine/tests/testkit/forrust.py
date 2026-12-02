"""A made-up Huragok install with something in every record the exporter for Rust reads (updates/rustdb.py): fake
players, a fake bot token, fake stats keys. tests/updates/test_forrust.py checks the export of it table by table, and
tools/rust_fixture.py writes its export as the Rust db crate's fixture (HURAGOK/crates/db/tests/fixtures)."""

from __future__ import annotations

import gzip
import json
import os
import sqlite3
from contextlib import closing
from pathlib import Path

NOW = 1_800_000_000  # 2027-01-15 08:00 UTC: every time below counts back from it
DAY = 86400
ALICE, BOB, CAROL, DAVE, ERIN = ("a" * 64), ("b" * 64), ("c" * 64), ("d" * 64), ("e" * 64)
FRANK = "f" * 64  # never seen joining: only commands.toml names him
TOKEN = "fake-token-for-tests-only"  # discord.toml's: the export keeps it as a secret
STANDIN_KEY = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
ALPHA_KEY = "ALPHAalphaALPHAalphaALPHAalphaALPHAalpha0="  # a stats key's public half (44 characters, as the program's)
SEED = "never-copied-seed"  # the stats key's secret half: the export never reads it out
WEBHOOK = "https://discord.com/api/webhooks/1/fake-moderation-feed-for-tests"  # discord.toml's: secrets, never settings
ALSO = "https://discord.com/api/webhooks/2/fake-partner-copy-for-tests"

SETTINGS = f"""
database = "records/huragok.sqlite3"
log_file = ""
backend = "process"

[restarts]
daily_restart = "04:00"
backoff_seconds = [5, 10, 30]

[updates]
prepare_for_rust = true
beta = true

[process]
priority = "above_normal"

[watchdog]
memory_mb = 6000

[automod]
forget_after_days = 30
across_servers = true

[[server]]
name = "Bravo"
autostart = false
priority = "normal"
daily_restart = ""
"""

COMMANDS = f"""cooldown_seconds = 5

[faculty]
players = [
    "{ALICE}",  # Alice: the host
]

[moderator]
players = ["{BOB}"]
commands = ["mute"]

[member]
players = ["{CAROL}", "{FRANK}"]

[off]
commands = ["kick"]
"""

WORDS = """# Vergil's word list.
#   words | mutes | kicks | ban | name
badword, -badwordy | 1d, 7d | 2, 1h, 1d | 4 | slurs
rudeword | 1h | | | rude
askword | | | | ask
bad | x | y | z | w | v
noname | 10m
"""

NAMES = """# Banned names
# banned 2026-11-01 by Alice: spam
BadName
*lic*
badname
"""


def server_folder(root: Path, name: str, port: int, key: str | None) -> None:
    folder = root / "SERVERS" / name
    data = folder / "data" / name.lower()
    data.mkdir(parents=True, exist_ok=True)
    (folder / "dedicated.toml").write_text(f'data = "data"\nadmins = ["{ERIN}"]\n\n[rcon]\npassword = "fake"\n\n'
                                           f'[[server]]\nname = "{name}"\nport = {port}\n', encoding="utf-8")
    if key is not None:
        (folder / "data" / "stats-key.json").write_text(json.dumps({"version": 1, "seed": SEED, "public_key": key}),
                                                        encoding="utf-8")
        os.utime(folder / "data" / "stats-key.json", (NOW - 100 * DAY, NOW - 100 * DAY))


def made_up_install(root: Path) -> Path:
    """The install, its settings.toml's path. Two servers (Alpha with a stats key, Bravo without one yet), a third
    folder copied from Alpha's by hand (Charlie: the same key), and records of every kind."""
    from huragok.discordbot.config import template_text

    root.mkdir(parents=True, exist_ok=True)
    server_folder(root, "Alpha", 47001, ALPHA_KEY)
    server_folder(root, "Bravo", 47002, None)
    server_folder(root, "Charlie", 47003, ALPHA_KEY)
    (root / "settings.toml").write_text(SETTINGS, encoding="utf-8")
    (root / "commands.toml").write_text(COMMANDS, encoding="utf-8")
    (root / "automod.txt").write_text(WORDS, encoding="utf-8")
    (root / "names.txt").write_text(NAMES, encoding="utf-8")
    (root / "intervalmessages.txt").write_text("# every server\n30m | Hello from Mombasa\nnot a message\n",
                                               encoding="utf-8")
    (root / "SERVERS" / "Alpha" / "intervalmessages.txt").write_text("1h | Alpha only\n", encoding="utf-8")
    discord = (template_text().replace('mode = "off"', 'mode = "bot"', 1).replace('token = ""', f'token = "{TOKEN}"', 1)
               .replace('guild = ""', 'guild = "1234567890"', 1).replace('staff = ""', 'staff = "#staff-tickets"', 1))
    discord = discord.replace('vergil-strike            = { channel = "staff", colour = "gold"',
                              'vergil-strike            = { channel = "staff", colour = "#112233"', 1)
    discord = discord.replace('vergil-name-ban          = { channel = "logs", colour = "purple", post = true, ping = "" }',
                              'vergil-name-ban          = { channel = "logs", colour = "purple", post = true, ping = "", as = "post" }', 1)
    assert 'as = "post"' in discord
    discord = discord.replace('[feed.moderation]\nenabled = false\nwebhook = ""',
                              f'[feed.moderation]\nenabled = false\nwebhook = "{WEBHOOK}"', 1)
    discord = discord.replace('also = []', f'also = ["{ALSO}"]', 1)
    assert WEBHOOK in discord and ALSO in discord
    (root / "discord.toml").write_text(discord, encoding="utf-8")
    for path in (root / "commands.toml", root / "names.txt", root / "discord.toml"):
        os.utime(path, (NOW - 5 * DAY, NOW - 5 * DAY))
    records = root / "records"
    (records / "servers").mkdir(parents=True, exist_ok=True)
    (records / "temp-discord.key").write_text(STANDIN_KEY + "\n", encoding="ascii")
    (records / "servers" / "alpha.json").write_text(json.dumps({
        "wanted": "running", "faulted": False, "fault_reason": "", "fail_count": 1, "retry_at": None, "retries": 0,
        "restart_times": [NOW - 600.5, NOW - 3 * DAY], "daily_last_fired": "2027-01-15", "last_start": NOW - 500.25,
        "history": [[NOW - 50 * DAY, "start", "started"], [NOW - 600.5, "restart", "daily restart"]]}), encoding="utf-8")
    (records / "servers" / "bravo.json").write_text(json.dumps({"wanted": "stopped", "faulted": True,
                                                                "fault_reason": "it kept crashing", "fail_count": 5,
                                                                "retry_at": NOW + 1800}), encoding="utf-8")
    (records / "running-servers.json").write_text(json.dumps({
        "Alpha": {"pid": 4242, "create_time": NOW - 500.25, "console": "logs/console-alpha.log"},
        "Gone Server": {"pid": 77, "create_time": NOW - 9.5, "console": "x"}}), encoding="utf-8")
    (records / "program-releases.json").write_text(json.dumps({"releases": {"ab" * 32: "0.10.12"}, "says": {}}),
                                                   encoding="utf-8")
    (records / "warnings-dismissed.json").write_text(json.dumps({"Alpha": {"release-pinned": "123:456"}}),
                                                     encoding="utf-8")
    os.utime(records / "warnings-dismissed.json", (NOW - DAY, NOW - DAY))
    # statsrelay.py's record: Alpha's relay port (a server still running reports there), Bravo stopped by 0.6 on a
    # lookup's 404 (no give-up, as 0.7.0 reads it), Charlie turned down for good on a game's report
    why = "the service turned down 2 reports in a row that came through Huragok"
    (records / "temp-stats-capture.json").write_text(json.dumps({"servers": {
        "Alpha": {"original": "", "upstream": "http://148.251.153.44:8792/", "port": 45777},
        "Bravo": {"original": "", "upstream": "http://148.251.153.44:8792", "port": None, "gave_up": f"{why} (404)",
                  "told": True},
        "Charlie": {"original": "", "upstream": "http://203.0.113.5:8792", "port": 45778, "gave_up": f"{why} (422)",
                    "refused": "POST /v1/matches", "told": True},
        "Gone Server": {"original": "", "upstream": "http://127.0.0.1:45999", "port": 45999}}}), encoding="utf-8")
    reports = root / "logs" / "temp-discord" / "stats-reports"
    reports.mkdir(parents=True, exist_ok=True)
    from huragok.servers.tempdiscord import Scrubber

    alice = Scrubber(bytes.fromhex(STANDIN_KEY)).stand_in(ALICE)  # the copies keep stand-ins for IDs
    report = {"game_id": "game-1", "map": "guardian", "players": [{"id": alice, "name": "Alice"}]}
    answer = {"status": 202, "body": {"json": {"players": [{"id": alice, "name": "Alice", "title": "Sergeant"}]}}}
    lines = [{"at": NOW - 2 * DAY + 0.5, "server": "Alpha", "request": {"method": "POST", "path": "/v1/matches",
                                                                         "body": {"json": {"report": report}}},
              "answer": answer},
             {"at": NOW - 2 * DAY + 5, "server": "Alpha", "request": {"path": "/v1/unlocks/lookup?protocol=4",
                                                                       "body": {"json": {"ids": []}}}}]
    (reports / "stats-reports-2027-01-13.jsonl").write_text("\n".join(json.dumps(line) for line in lines)
                                                           + '\n{"at": 1, "cut short', encoding="utf-8")
    old = dict(lines[0], request={"path": "/v1/matches", "body": {"json": {"report": dict(report, game_id="game-old")}}})
    with gzip.open(reports / "stats-reports-2026-12-01.jsonl.gz", "wt", encoding="utf-8") as file:
        file.write(json.dumps(old) + "\n")  # 45 days before: older than the 30 Python keeps
    fill_database(records / "huragok.sqlite3")
    return root / "settings.toml"


def fill_database(path: Path) -> None:
    """Huragok's database as this version makes it, with rows in every table the exporter reads."""
    from huragok.commandline.transfer import bring_up_to_date

    bring_up_to_date(path)
    with closing(sqlite3.connect(str(path), isolation_level=None)) as db:
        db.executemany("INSERT INTO players (id, first_seen, last_seen, last_name, visits) VALUES (?, ?, ?, ?, ?)",
                       [(ALICE, NOW - 90 * DAY, NOW - DAY, "Alice", 40), (BOB, NOW - 60 * DAY, NOW - 2 * DAY, "Bob", 9),
                        (DAVE, NOW - 10 * DAY, NOW - 3 * DAY, "Dave", 2)])
        db.executemany("INSERT INTO player_names (id, name, first_seen, last_seen, folded) VALUES (?, ?, ?, ?, ?)",
                       [(ALICE, "Alice", NOW - 90 * DAY, NOW - DAY, "alice"),
                        (BOB, "Bob", NOW - 60 * DAY, NOW - 20 * DAY, "bob"),
                        (BOB, "Bobby", NOW - 20 * DAY, NOW - 2 * DAY, "bobby"),
                        (DAVE, "Dave", NOW - 10 * DAY, NOW - 3 * DAY, "dave")])
        db.executemany("INSERT INTO player_ips (id, ip, first_seen, last_seen) VALUES (?, ?, ?, ?)",
                       [(ALICE, "203.0.113.1", NOW - 90 * DAY, NOW - DAY), (BOB, "203.0.113.2", NOW - 200 * DAY,
                                                                             NOW - 100 * DAY)])
        actions = [
            (1, NOW - 5 * DAY, "Alpha", "mute", BOB, "Bob", "Mod", "!", "spam", "30m", None, None, "moderator", "#4",
             "Alpha"),
            (2, NOW - 4 * DAY, "Alpha", "ban", BOB, "Bob", "Mod", "!", "spam again", "1h", None, BOB, "moderator", "",
             "Alpha"),
            (3, NOW - 3 * DAY - 10, "Bravo", "kick", DAVE, "Dave", "Alice", "discord", "", None, None, "discord:555",
             "faculty", "", None),
            (4, NOW - 3 * DAY, "Alpha", "mute", DAVE, "Dave", "Vergil", "automod", "slurs", "1d", "you badword", None,
             None, "", "Alpha"),
            (5, NOW - 2 * DAY, "Alpha", "ban", "198.51.100.7", None, "Alice", "!", "VPN", None, None, ALICE, "faculty",
             "", None),
            (6, NOW - DAY, "Old Server", "warn", DAVE, "Dave", "Mod", "!", "be nice", None, None, None, "moderator",
             "", None),
        ]
        db.executemany("INSERT INTO actions (number, time, server, kind, target_id, target_name, by, source, reason, "
                       "duration, evidence, by_id, by_role, picked_as, on_server, dry_run, ok, reply) VALUES "
                       "(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 1, '')", actions)
        db.executemany("INSERT INTO automod_strikes (number, time, server, player_id, player_name, rule, grp, source, "
                       "evidence, by, action, duration, kick, expires, dry_run, ok, waiting, pardoned) VALUES "
                       "(?, ?, 'Alpha', ?, ?, ?, ?, 'chat', ?, 'Vergil', ?, ?, NULL, ?, 0, 1, ?, ?)", [
                           (1, NOW - 3 * DAY + 0.3, DAVE, "Dave", "slurs", "slurs", "you badword", "mute", "1d",
                            NOW - 2 * DAY, 0, None),
                           (2, NOW - 2 * DAY, DAVE, "Dave", "slurs", "slurs", "badword again", "mute", "7d", None, 1,
                            None),
                           (3, NOW - 40 * DAY, BOB, "Bob", "oldlist", "oldlist", "old word", "kick", None, None, 0,
                            NOW - 39 * DAY),
                           (4, NOW - DAY, BOB, "Bob", "rule5", "rule5", "noname", "mute", "10m", NOW - DAY + 600, 0,
                            None)])
        db.execute("INSERT INTO automod_mutes (number, time, server, player_id, player_name, by, reason, duration, "
                   "expires) VALUES (1, ?, 'Alpha', ?, 'Bob', 'Mod', 'spam', '30m', ?)",
                   (NOW - 5 * DAY + 1, BOB, NOW - 5 * DAY + 1801))
        db.execute("INSERT INTO automod_names_allowed (number, time, name, plain, rule, by) VALUES "
                   "(1, ?, 'Askwordy', 'askwordy', 'ask', 'Mod')", (NOW - DAY,))
        db.executemany("INSERT INTO commands_every_server (number, time, kind, target, name, reason, by, server, "
                       "expires, lifted, lifted_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", [
                           (1, NOW - 4 * DAY + 1, "ban", BOB, "Bob", "spam again", "Mod", "Alpha", NOW - 4 * DAY + 3601,
                            None, None),
                           (2, NOW - 2 * DAY, "ban", "198.51.100.7", "198.51.100.7", "VPN", "Alice", "Alpha", None, None,
                            None),
                           (3, NOW - 30 * DAY, "admin", ERIN, "Erin", "", "Alice", "Alpha", None, None, None)])
        db.execute("INSERT INTO commands_kicks (number, time, server, target, name, by, reason, seconds, console, "
                   "everywhere) VALUES (1, ?, 'Alpha', ?, 'Dave', 'Mod', 'afk', 600, 1, 0)", (NOW - 3 * DAY - 10, DAVE))
        db.execute("INSERT INTO commands_probation (target, name, time, by) VALUES (?, 'Carol', ?, 'Alice')",
                   (CAROL, NOW - 7 * DAY))
        db.execute("INSERT INTO player_notes (number, player_id, text, by, time, by_id) VALUES (1, ?, 'watch him', "
                   "'Mod', ?, ?)", (BOB, NOW - 6 * DAY, BOB))
        db.execute("INSERT INTO player_flags (player_id, flag, why, by, time) VALUES (?, 'watch', 'spam', 'Mod', ?)",
                   (BOB, NOW - 6 * DAY))
        db.executemany("INSERT INTO commands_chat (number, time, server, player_id, name, channel, text) VALUES "
                       "(?, ?, 'Alpha', ?, ?, 'all', ?)", [(1, NOW - DAY, ALICE, "Alice", "hi all"),
                                                           (2, NOW - 40 * DAY, BOB, "Bob", "too old to keep")])
        db.executemany("INSERT INTO commands_notices (number, time, target, text, delivered) VALUES (?, ?, ?, ?, ?)",
                       [(1, NOW - DAY, DAVE, "you were warned", None), (2, NOW - 60 * DAY, BOB, "old", NOW - 50 * DAY)])
        db.execute("INSERT INTO commands_no_votes (number, time, target, name, reason, by, server, until, length, "
                   "by_role) VALUES (1, ?, ?, 'Dave', 'vote spam', 'Mod', 'Alpha', ?, '1d', 'moderator')",
                   (NOW - DAY, DAVE, NOW))
        db.execute("INSERT INTO commands_requests (number, slot, time, server, by_id, by_name, command, target, "
                   "target_name, words, status, needs) VALUES (1, 1, ?, 'Alpha', ?, 'Carol', 'strike', ?, 'Dave', "
                   "'[\"slurs\"]', 'open', 'admin')", (NOW - 3600, CAROL, DAVE))
        db.execute("INSERT INTO commands_requests (number, slot, time, server, by_id, by_name, command, target, "
                   "target_name, words, status, needs, decided, decided_by, done, outcome, told) VALUES (2, 2, ?, 'Alpha', "
                   "?, 'Carol', 'kick', ?, 'Dave', '[\"1h\", \"spam\"]', 'confirmed', '', ?, 'Bob', '!kick Dave 2h spam', "
                   "'Bob confirmed your request 2', 1)", (NOW - 7200, CAROL, DAVE, NOW - 7000))
        db.executemany("INSERT INTO ballots (time, server, playlist, picked, plays) VALUES (?, 'Alpha', 'Slayer', ?, '')",
                       [(NOW - DAY, "Guardian"), (NOW - 100 * DAY, "too old")])
        db.execute("INSERT INTO commands_timed_settings (server, key, value, before, had_own, until, length, by, time) "
                   "VALUES ('Alpha', 'voice_global', 0, 1, 0, ?, '10m', 'Mod', ?)", (NOW + 300, NOW - 300))
        db.execute("INSERT INTO commands_toggled (server, key, had_own, time) VALUES ('Alpha', 'voice_global', 0, ?)",
                   (NOW - 300,))
        # Three games worked out: game-1 (its raw report is in the copies), game-2 (no copy: its feed hangs off the
        # game), game-old (60 days ago, on a server since gone: rows alone)
        db.executemany("INSERT INTO stats_people (number, player_id) VALUES (?, ?)", [(1, ALICE), (2, BOB)])
        for number, game_id, server, ended in ((1, "game-1", "Alpha", NOW - 2 * DAY), (2, "game-2", "Alpha", NOW - 2 * DAY + 900),
                                               (3, "game-old", "Old Server", NOW - 60 * DAY)):
            db.execute("INSERT INTO stats_games (number, game_id, server, map, map_title, variant, mode, team_game, "
                       "ranked, started, ended, red, blue, winner, players, received) VALUES (?, ?, ?, 'guardian', "
                       "'Guardian', 'Team Slayer', 'Slayer', 1, 1, ?, ?, 50, 41, '0', 2, ?)",
                       (number, game_id, server, ended - 600.5, ended + 0.25, ended + 2))
            db.executemany("INSERT INTO stats_players (number, game, person, name, team, place, score, kills, deaths, "
                           "assists, betrayals, suicides, headshots, best_streak, seconds, quit, result, ended) VALUES "
                           "(?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, 0, ?, ?, 600, 0, ?, ?)",
                           [(number * 2 - 1, number, 1, "Alice", 0, 1, 12, 12, 1, 7, 12, "win", ended),
                            (number * 2, number, 2, "Bob", 1, 2, 1, 1, 12, 0, 1, "loss", ended)])
            db.execute("INSERT INTO stats_medals (part, medal, count) VALUES (?, 'double_kill', 2)", (number * 2 - 1,))
            db.execute("INSERT INTO stats_weapons (part, weapon, kills, deaths, headshots, betrayals, suicides) VALUES "
                       "(?, 'battle_rifle', 10, 0, 7, 0, 0)", (number * 2 - 1,))
            db.execute("INSERT INTO stats_kills (game, kills, kept) VALUES (?, ?, ?)",
                       (number, gzip.compress(json.dumps([[5, ALICE, "Alice", BOB, "Bob", 1]]).encode()), ended))
        db.executemany("INSERT INTO stats_versus (person, other, month, kills, deaths) VALUES (?, ?, ?, ?, ?)",
                       [(1, 2, 202701, 24, 2), (2, 1, 202701, 2, 24), (1, 2, 202611, 12, 1)])
        db.execute("INSERT INTO stats_official (person, name, rank, title, grade, exp, skill, highest_skill, games, wins, "
                   "losses, ties, quits, kills, deaths, assists, betrayals, suicides, headshots, best_streak, seconds, "
                   "score, first_seen, last_seen, as_of) VALUES (1, 'Alice', 8, 'Sergeant', 2, 37, 21, 22, 40, 22, 18, 0, "
                   "0, 400, 300, 10, 1, 2, 120, 15, 36000, 4000, ?, ?, ?)", (NOW - 300 * DAY, NOW - 2 * DAY, NOW - 2 * DAY))
        db.execute("INSERT INTO stats_seasons (number, name, started, ends, started_by) VALUES (1, 'Season 1', ?, ?, "
                   "'Alice')", (NOW - 30 * DAY, NOW + 60 * DAY))
        db.execute("INSERT INTO discord_tickets (number, opened, touched, kind, owner, state, player_id, player_name, "
                   "server, problem, card, persona, open_in, log_in, place, channel, message, thread) VALUES "
                   "(7, ?, ?, 'report', 'staff', 'open', ?, 'Dave', 'Alpha', 'report:dave', '{}', 'vergil', 'c1', "
                   "'l1', 'p', '111', '222', '')", (NOW - DAY, NOW - DAY, DAVE))
        db.execute("UPDATE sqlite_sequence SET seq = 12 WHERE name = 'discord_tickets'")  # Start over emptied 8 to 12
        db.executemany("INSERT INTO discord_ticket_lines (ticket, time, text) VALUES (?, ?, ?)",
                       [(7, NOW - DAY, "opened"), (99, NOW - 9 * DAY, "a ticket Start over took away")])
        db.execute("INSERT INTO discord_reports (number, time, reporter, reporter_name, player_id, player_name, why, "
                   "source, ticket) VALUES (1, ?, '555', 'alice', ?, 'Dave', 'rude', 'discord', 7)", (NOW - DAY, DAVE))
        db.execute("INSERT INTO discord_appeals (number, time, member, member_name, player_id, player_name, about, "
                   "ticket, again) VALUES (1, ?, '666', 'bob#1', ?, 'Bob', 'ban', 99, -1)", (NOW - DAY, BOB))
        db.execute("INSERT INTO discord_appeal_codes (code, player_id, time) VALUES ('K7P-42Q', ?, ?)", (BOB, NOW - DAY))
        db.execute("INSERT INTO discord_links (player_id, player_name, member, member_name, name_seen, shown, time, by) "
                   "VALUES (?, 'Alice', '555', 'alice', ?, 'both', ?, 'link')", (ALICE, NOW - DAY, NOW - 9 * DAY))
        db.executemany("INSERT INTO discord_link_codes (code, player_id, player_name, time, expires) VALUES "
                       "(?, ?, 'Dave', ?, ?)", [("GOOD42", DAVE, NOW - 60, NOW + 3600), ("OLD42", DAVE, NOW - DAY,
                                                                                         NOW - DAY + 600)])
        db.execute("INSERT INTO discord_sides (player_id, side, forced, time) VALUES (?, 'red', 0, ?)", (ALICE, NOW - DAY))
        db.executemany("INSERT INTO discord_alerts (user_id, kind, value, server, last) VALUES ('555', 'players', '8', "
                       "?, ?)", [("Alpha", NOW - 3600), ("Bravo", NOW - 7200)])
        db.execute("INSERT INTO discord_posts (key, message, value, time) VALUES ('board:list', '999', '[]', ?)",
                   (NOW - 60,))
        db.execute("INSERT INTO discord_tidy (channel, message, due, why) VALUES ('111', '333', ?, 'answer')", (NOW + 60,))
