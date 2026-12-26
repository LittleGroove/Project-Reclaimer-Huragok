"""The Mac rehearsal's Python Huragok, made ready as a host has it (.github/workflows/mac-rehearsal.yml): its settings
kept off the internet, a made-up bot token, three ranked players, a ban and a running mute. Everything is written with
the Python Huragok's own code (its TOML editor, its commands.toml, its database brought up to date as a start does),
the rows as its own tables keep them (the same rows its exporter's tests use: engine/tests/testkit/forrust.py), before
it starts. Run with the Python Huragok's own venv Python and -I, its folder named on the command line:

    python -I rehearsal_records.py <the Python Huragok's folder> <what to print: setup | ids>

`setup` writes it all and prints one line per thing written; `ids` prints the made-up players, one `<role> <id> <name>`
a line, for the rehearsal's checks. Every ID and the token are made up and joined from parts here, never written whole
in this file (a whole one could look like a real one to a scanner).
"""

from __future__ import annotations

import sqlite3
import sys
import time
from contextlib import closing
from pathlib import Path

DAY = 86400


def made_up(pair: str) -> str:
    """A made-up player ID: 64 letters and digits, as Project Reclaimer's are."""
    return pair * 32


# role -> (the pair its ID repeats, its name): names start with "zq", the made-up names the scan allows
RANKED = {"faculty": ("1a", "zqfaculty"), "moderator": ("2b", "zqmoderator"), "member": ("3c", "zqmember")}
BANNED = ("4d", "zqbanned")
MUTED = ("5e", "zqmuted")
# The made-up bot token: never a real token's shape
TOKEN = "FAKE" + "." + "mac-rehearsal-token" + "." + "0123456789abcdef"


def ids() -> list[tuple[str, str, str]]:
    out = [(role, made_up(pair), name) for role, (pair, name) in RANKED.items()]
    out.append(("banned", made_up(BANNED[0]), BANNED[1]))
    out.append(("muted", made_up(MUTED[0]), MUTED[1]))
    return out


def columns(db: sqlite3.Connection, table: str) -> set[str]:
    return {str(row[1]) for row in db.execute(f"PRAGMA table_info({table})")}


def insert(db: sqlite3.Connection, table: str, row: dict[str, object]) -> None:
    """One row, by column name; a column this version's table doesn't have stops everything, saying which."""
    have = columns(db, table)
    if not have:
        raise SystemExit(f"FAIL the Python Huragok's database has no {table} table (its version isn't 0.7.x?)")
    missing = [name for name in row if name not in have]
    if missing:
        raise SystemExit(f"FAIL the Python Huragok's {table} table has no {', '.join(missing)} (its version isn't 0.7.x?)")
    names = list(row)
    db.execute(f"INSERT INTO {table} ({', '.join(names)}) VALUES ({', '.join('?' for _ in names)})", [row[n] for n in names])


def setup(home: Path, server: str) -> None:
    from huragok.commandline.transfer import bring_up_to_date
    from huragok.core.commandsfile import add_player
    from huragok.core.tomledit import set_table_key, set_top_key

    settings = home / "settings.toml"
    # Kept off the internet: no update checks (its own, the server program's), no stats relay (as the hands-on test
    # of 24 December 2026 set it); `beta` off, as the Mac's host has it
    set_table_key(settings, "updates", "check", False)
    set_table_key(settings, "updates", "beta", False)
    set_table_key(settings, "server_updates", "check", False)
    set_table_key(settings, "stats", "relay", False)
    print("settings.toml: [updates] check and beta off, [server_updates] check off, [stats] relay off")
    # The bot stays off; its made-up token is there to be carried (and never shown)
    set_top_key(home / "discord.toml", "token", TOKEN)
    print('discord.toml: mode "off", a made-up token')
    for role, (pair, name) in RANKED.items():
        add_player(home / "commands.toml", role, made_up(pair), name)
        print(f"commands.toml: {name} as {role}")

    database = home / "records" / "huragok.sqlite3"
    database.parent.mkdir(parents=True, exist_ok=True)
    versions = bring_up_to_date(database)
    print(f"records/huragok.sqlite3: brought up to date ({len(versions)} parts)")
    now = time.time()
    faculty_id, faculty = made_up(RANKED["faculty"][0]), RANKED["faculty"][1]
    moderator_id, moderator = made_up(RANKED["moderator"][0]), RANKED["moderator"][1]
    with closing(sqlite3.connect(str(database), isolation_level=None)) as db:
        db.execute("BEGIN")
        for role, player_id, name in ids():
            insert(db, "players", {"id": player_id, "first_seen": now - 30 * DAY, "last_seen": now - DAY, "last_name": name, "visits": 3})
            insert(db, "player_names", {"id": player_id, "name": name, "first_seen": now - 30 * DAY, "last_seen": now - DAY, "folded": name.lower()})
        banned_id, banned = made_up(BANNED[0]), BANNED[1]
        muted_id, muted = made_up(MUTED[0]), MUTED[1]
        # The ban: the faculty player's !ban, for good, across every server (its ledger line and Huragok's own list)
        insert(db, "actions", {
            "number": 1, "time": now - 2 * DAY, "server": server, "kind": "ban", "target_id": banned_id, "target_name": banned,
            "by": faculty, "source": "!", "reason": "mac rehearsal ban", "duration": None, "evidence": None,
            "by_id": faculty_id, "by_role": "faculty", "picked_as": "", "on_server": server, "dry_run": 0, "ok": 1, "reply": "",
        })
        insert(db, "commands_every_server", {
            "number": 1, "time": now - 2 * DAY + 1, "kind": "ban", "target": banned_id, "name": banned,
            "reason": "mac rehearsal ban", "by": faculty, "server": server, "expires": None, "lifted": None, "lifted_by": None,
        })
        # The mute: the moderator's !mute for 30 days, still running at the switch (its ledger line and Vergil's list)
        insert(db, "actions", {
            "number": 2, "time": now - DAY, "server": server, "kind": "mute", "target_id": muted_id, "target_name": muted,
            "by": moderator, "source": "!", "reason": "mac rehearsal mute", "duration": "30d", "evidence": None,
            "by_id": moderator_id, "by_role": "moderator", "picked_as": "", "on_server": server, "dry_run": 0, "ok": 1, "reply": "",
        })
        insert(db, "automod_mutes", {
            "number": 1, "time": now - DAY + 1, "server": server, "player_id": muted_id, "player_name": muted,
            "by": moderator, "reason": "mac rehearsal mute", "duration": "30d", "expires": now - DAY + 1 + 30 * DAY,
        })
        db.execute("COMMIT")
    print(f"records/huragok.sqlite3: 5 players, a ban of {banned} for good, a 30-day mute of {muted}")


def main() -> int:
    if len(sys.argv) < 3 or sys.argv[2] not in ("setup", "ids"):
        print("python -I rehearsal_records.py <the Python Huragok's folder> setup <a server's name> | ids", file=sys.stderr)
        return 2
    home = Path(sys.argv[1]).resolve()
    if sys.argv[2] == "ids":
        for role, player_id, name in ids():
            print(role, player_id, name)
        return 0
    if len(sys.argv) < 4:
        print("setup needs a server's name (the ban and the mute were given there)", file=sys.stderr)
        return 2
    if not (home / "engine" / "huragok" / "__init__.py").is_file():
        print(f"FAIL {home} isn't a Python Huragok's folder (no engine/huragok)", file=sys.stderr)
        return 1
    sys.path.insert(0, str(home / "engine"))  # -I leaves PYTHONPATH out: its own code, from its own folder
    setup(home, sys.argv[3])
    return 0


if __name__ == "__main__":
    sys.exit(main())
