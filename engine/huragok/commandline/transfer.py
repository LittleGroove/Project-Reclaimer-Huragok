"""`export` and `import`: a host's players and Discord, from one Huragok onto another (plans/export-import.md).

Export picks its parts (all of them unless told otherwise); import takes whatever the zip holds and ADDS it to what's
there: the new install's own players, cases and stats stay, the old install's are put beside them, ranks and bans are
applied again. Every other setting is the new install's own (a clean start: the host's brief, 30 November 2026).

Parts:
- database   records/huragok.sqlite3: players and every name they used, notes, flags, cases, strikes, mutes, kicks
             with a time, !novote, probation, requests, chat (!said), every ban and the admins Huragok made (its own
             list, put on every server's by itself), stats, leaderboards and seasons, and Discord's records (/link,
             tickets, appeals, reports, sides, the boards' and cards' messages). Merged row by row: see merge_database.
- ranks      commands.toml's players: faculty, moderators, members (the rest of commands.toml stays the new one's).
- discord    discord.toml whole (the bot, ranks' roles, channels, every feature and whether it's on), with the bot's
             token unless left out, and which slash commands are registered.
- words      Vergil's word list and banned names (automod.txt, names.txt).
- stats-keys each server folder's data/stats-key.json: the server's identity with the stats service.
- ban-lists  each server's own ban list, for what only it holds (VPN allowances, admins added at its console):
             reference copies, never applied by themselves.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import sqlite3
import tempfile
import time
import tomllib
import uuid
import zipfile
from contextlib import closing
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Iterable

from .. import __version__
from ..core import sysinfo
from ..core.commandsfile import LISTED, OLD_RANK, ROLES, TITLES, player_notes
from ..core.files import copy_without, read_kept, write_atomic
from ..core.settings import Settings
from ..core.tomledit import add_to_list, remove_from_list, set_top_key
from ..updates.engine import UpdateError, version_key
from ..updates.hostfiles import BEFORE_IMPORT, without_token
from . import common
from .common import FAILED, LAUNCHER
from .shell import console as out

FORMAT = 1
PARTS = ("database", "ranks", "discord", "words", "stats-keys", "ban-lists")
PART_TEXT = {
    "database": "players, cases, strikes, mutes, bans and admins, stats, leaderboards, seasons, Discord's records",
    "ranks": "faculty, moderators and members (commands.toml's players)",
    "discord": "the Discord setup: the bot, roles, channels, every feature and whether it's on",
    "words": "Vergil's word list and banned names (automod.txt, names.txt)",
    "stats-keys": "each server's stats key (its identity with the stats service)",
    "ban-lists": "each server's own ban list, as reference (VPN allowances, admins added at its console)",
}
EXPORT_JSON = "export.json"
IMPORTS_RECORD = "imports.json"  # in records/: every export imported here
MOVED_RECORD = "moved.json"  # in records/: `export --final` retired this folder
INSTALL_ID = "install-id.json"  # in records/: which install an export came from
IMPORTED = "imported"  # records/imported/: what import keeps for the host (stats keys, ban lists, a word list)
PENDING_IMPORT = "import-at-start.json"  # in records/: asked for in the window; done as Huragok next starts
DATABASE_IN_ZIP = "huragok.sqlite3"
DISCORD_COMMANDS = "discord-commands.json"  # in records/
EXPORT_LOG = "export.log"
IMPORT_LOG = "import.log"


class TransferError(Exception):
    pass


# Saying it, and keeping it in logs/ (the host far away sends what was said: `report` takes logs/*.log) ----------

class Said:
    """What export and import say: shown (on the console, or to `show` in the window: kind, text), and appended to
    logs/<log_name>."""

    def __init__(self, settings: Settings, log_name: str, show: Callable[[str, str], None] | None = None) -> None:
        self.path = settings.home / "logs" / log_name
        self.lines: list[str] = []
        self.show = show
        self._write(f"---- {time.strftime('%Y-%m-%d %H:%M:%S')} Huragok {__version__} on {sysinfo.system_line()} ----")

    def _shown(self, kind: str, text: str) -> None:
        if self.show is not None:
            self.show(kind, text)
        else:
            {"ok": out.ok, "say": out.say, "warn": out.warn, "fail": out.fail}[kind](text)

    def _write(self, line: str) -> None:
        self.lines.append(line)
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with self.path.open("a", encoding="utf-8") as file:
                file.write(line + "\n")
        except OSError:
            pass

    def ok(self, text: str) -> None:
        self._shown("ok", text)
        self._write(f"OK      {text}")

    def say(self, text: str) -> None:
        self._shown("say", text)
        self._write(f"        {text}")

    def warn(self, text: str) -> None:
        self._shown("warn", text)
        self._write(f"WARNING {text}")

    def fail(self, text: str) -> None:
        self._shown("fail", text)
        self._write(f"FAILED  {text}")


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _read_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def install_id(settings: Settings) -> str:
    """This install's own ID, made the first time it's asked for: an import knows a second export from it."""
    path = settings.records / INSTALL_ID
    data = _read_json(path)
    if isinstance(data, dict) and isinstance(data.get("id"), str) and data["id"]:
        return data["id"]
    made = str(uuid.uuid4())
    path.parent.mkdir(parents=True, exist_ok=True)
    write_atomic(path, json.dumps({"id": made, "made": time.time()}, indent=1))
    return made


def words_paths(settings: Settings) -> tuple[Path, Path]:
    options = settings.parts["automod"].options if "automod" in settings.parts else {}
    return settings.home / str(options.get("words") or "automod.txt"), settings.home / str(options.get("names") or
                                                                                            "names.txt")


def database_path(settings: Settings) -> Path | None:
    return settings.database


def stats_key_path(server: Any) -> Path:
    """data/stats-key.json: one key for every server in the folder, beside each server's own data/<server>/."""
    return Path(server.data_dir).parent / "stats-key.json"


# The database's parts, as this version has them ------------------------------------------------------------------

def schema_owners() -> list[tuple[str, list[str]]]:
    """Every part of the database and its steps (core's are Storage's own): an imported database is brought to this
    version's form before it's merged, the way a start would."""
    from ..discordbot.status import SCHEMA as DISCORD
    from ..players.automod.automod import MIGRATIONS as AUTOMOD
    from ..players.commands.schema import MIGRATIONS as COMMANDS
    from ..servers.stats import SCHEMA as STATS

    return [("automod", list(AUTOMOD)), ("commands", list(COMMANDS)), ("stats", list(STATS)),
            ("discord", list(DISCORD))]


def bring_up_to_date(path: Path) -> dict[str, int]:
    """The database at `path` in this version's form (every part made or moved on, as a start does). Its parts'
    versions, as now."""
    from ..core.storage import Storage

    storage = Storage(path)
    try:
        for owner, steps in schema_owners():
            storage.migrate(owner, steps)
        return {str(row["owner"]): int(row["version"]) for row in storage.db.execute(
            "SELECT owner, version FROM schema_versions")}
    finally:
        storage.close()


def schema_versions(path: Path) -> dict[str, int]:
    with closing(sqlite3.connect(str(path))) as db:
        try:
            return {str(owner): int(version) for owner, version in db.execute("SELECT owner, version FROM schema_versions")}
        except sqlite3.Error:
            return {}


def snapshot(source: Path, target: Path) -> None:
    """A whole copy of a database in use: SQLite's own backup, so what Huragok is writing meanwhile is in it or not,
    never half."""
    with closing(sqlite3.connect(str(source), timeout=30)) as src, closing(sqlite3.connect(str(target))) as dst:
        src.backup(dst)


# Ranks -----------------------------------------------------------------------------------------------------------

def read_ranks(path: Path) -> dict[str, list[list[str]]]:
    """commands.toml's listed players, by role: [[player ID, note], ...] for faculty (its [owner] before 0.6.1),
    moderator and member."""
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    notes = player_notes(path)
    found: dict[str, list[list[str]]] = {}
    for role in LISTED:
        names = [TITLES[role]] + ([OLD_RANK] if role == "faculty" else [])
        ids: list[str] = []
        for name in names:
            section = data.get(name)
            if isinstance(section, dict) and isinstance(section.get("players"), list):
                ids += [str(item).lower() for item in section["players"] if isinstance(item, str) and len(item) == 64]
        found[role] = [[player, notes.get(player, "")] for player in dict.fromkeys(ids)]
    return found


def merge_ranks(path: Path, ranks: dict[str, list[list[str]]]) -> list[str]:
    """The exported ranks applied to this install's commands.toml, one role each: a player listed in both keeps the
    higher of the two (the ladder in commandsfile.ROLES). What changed, one line each."""
    order = {role: number for number, role in enumerate(ROLES)}
    here = {player: role for role, entries in read_ranks(path).items() for player, _ in entries}
    said = []
    for role in LISTED:
        for player, note in ranks.get(role, []):
            had = here.get(player)
            if had is not None and order[had] >= order[role]:
                continue
            if had is not None:
                remove_from_list(path, TITLES[had], "players", player)
            add_to_list(path, TITLES[role], "players", player, note)
            here[player] = role
            said.append(f"{player[:8]} {role}" + (f" (was {had} here)" if had else "") + (f": {note}" if note else ""))
    return said


# Merging a database into another -------------------------------------------------------------------------------

# Numbered tables: the imported rows keep their numbers (case numbers people quote, the tickets and games Discord's
# buttons name); a row of this install's own on one of those numbers moves up, and what names it with it. A row that's
# here already (its natural key) isn't added twice.
NUMBERED: dict[str, tuple[str, ...]] = {
    "player_notes": ("time", "player_id", "text"),
    "actions": ("time", "kind", "target_id", "by", "server"),
    "automod_mutes": ("time", "player_id", "by"),
    "automod_names_allowed": ("time", "plain"),
    "automod_strikes": ("time", "player_id", "rule", "by"),
    "commands_chat": ("time", "player_id", "text"),
    "commands_every_server": ("time", "kind", "target"),
    "commands_kicks": ("time", "target", "server"),
    "commands_no_votes": ("time", "target"),
    "commands_notices": ("time", "target", "text"),
    "commands_requests": ("time", "by_id", "command", "target"),
    "stats_people": ("player_id",),
    "stats_games": ("game_id",),
    "stats_players": ("game", "person"),
    "stats_seasons": ("started", "name"),
    "discord_tickets": ("opened", "kind", "player_id", "message"),
    "discord_appeals": ("time", "member", "player_id"),
    "discord_reports": ("time", "reporter", "player_id"),
}
# What names a numbered table's rows: (table, column), moved with a row of this install's that moves up.
NAMED_BY: dict[str, tuple[tuple[str, str], ...]] = {
    "stats_people": (("stats_players", "person"), ("stats_versus", "person"), ("stats_versus", "other"),
                     ("stats_official", "person")),
    "stats_games": (("stats_players", "game"), ("stats_kills", "game")),
    "stats_players": (("stats_medals", "part"), ("stats_weapons", "part")),
    "discord_tickets": (("discord_ticket_lines", "ticket"), ("discord_appeals", "ticket"), ("discord_reports", "ticket")),
}
# The imported rows' columns that name another table's numbers: rewritten to where those rows ended up first.
NAMES: dict[str, tuple[tuple[str, str], ...]] = {
    "stats_players": (("game", "stats_games"), ("person", "stats_people")),
    "stats_kills": (("game", "stats_games"),),
    "stats_medals": (("part", "stats_players"),),
    "stats_weapons": (("part", "stats_players"),),
    "stats_versus": (("person", "stats_people"), ("other", "stats_people")),
    "stats_official": (("person", "stats_people"),),
    "discord_ticket_lines": (("ticket", "discord_tickets"),),
    "discord_appeals": (("ticket", "discord_tickets"),),
    "discord_reports": (("ticket", "discord_tickets"),),
}
# Kept by their own key; one here already stays as it is.
KEPT_IF_HERE = ("player_flags", "commands_probation", "discord_alerts", "discord_appeal_codes", "discord_link_codes",
                "discord_links", "discord_sides", "discord_tidy", "stats_kills", "stats_medals", "stats_weapons")
# Without a key of their own: a row exactly like one here isn't added again.
WHOLE_ROWS = ("ballots", "discord_ticket_lines")
# Never brought over: the old computer's servers' state, not the players' (plans/export-import.md). A timed toggle
# running out would write the OLD value into a new server's dedicated.toml; the report files and shared ban lists
# are the old computer's paths.
LEFT_OUT = ("commands_timed_settings", "commands_toggled", "commands_shared_lists", "stats_read")
# The order: what's named before what names it.
ORDER = ("players", "player_names", "player_ips", "player_flags", "player_notes", "actions", "ballots",
         "automod_mutes", "automod_names_allowed", "automod_strikes", "commands_chat", "commands_every_server",
         "commands_kicks", "commands_no_votes", "commands_notices", "commands_probation", "commands_requests",
         "stats_people", "stats_games", "stats_players", "stats_kills", "stats_medals", "stats_weapons",
         "stats_versus", "stats_official", "stats_seasons", "discord_tickets", "discord_ticket_lines",
         "discord_appeals", "discord_reports", "discord_alerts", "discord_appeal_codes", "discord_link_codes",
         "discord_links", "discord_sides", "discord_tidy", "discord_posts")


@dataclass
class Merged:
    added: dict[str, int] = field(default_factory=dict)
    here_already: dict[str, int] = field(default_factory=dict)
    moved_up: dict[str, int] = field(default_factory=dict)
    combined: dict[str, int] = field(default_factory=dict)  # rows in both, put together (players, names, versus...)
    unknown: list[str] = field(default_factory=list)  # tables this version doesn't know: left out, said

    def count(self, kind: dict[str, int], table: str, number: int) -> None:
        if number:
            kind[table] = kind.get(table, 0) + number


def _columns(db: sqlite3.Connection, schema: str, table: str) -> list[str]:
    return [str(row[1]) for row in db.execute(f"PRAGMA {schema}.table_info({table})")]


def _tables(db: sqlite3.Connection, schema: str) -> set[str]:
    return {str(row[0]) for row in db.execute(f"SELECT name FROM {schema}.sqlite_master WHERE type = 'table'")}


def merge_database(target: Path, source: Path, *, check: bool = False) -> Merged:
    """The source database's rows added to the target's, in one transaction (rolled back with `check`). Both are
    brought to this version's form first. The target's own rows stay; see NUMBERED, KEPT_IF_HERE, WHOLE_ROWS and
    LEFT_OUT for how each table comes over."""
    bring_up_to_date(target)
    bring_up_to_date(source)
    merged = Merged()
    db = sqlite3.connect(str(target), isolation_level=None, timeout=30)
    try:
        db.execute("ATTACH DATABASE ? AS src", (str(source),))
        # Pre-0.6.1 records of what the top rank did say faculty (hostfiles' 0.6.1/faculty, for an old export)
        for name in ("actions", "commands_no_votes"):
            db.execute(f"UPDATE src.{name} SET by_role = 'faculty' WHERE by_role = ?", (OLD_RANK,))
        known = _tables(db, "main")
        theirs = {name for name in _tables(db, "src") if not name.startswith("sqlite_")} - {"schema_versions"}
        merged.unknown = sorted(theirs - known - set(LEFT_OUT))
        db.execute("BEGIN")
        maps: dict[str, dict[int, int]] = {}
        for table in ORDER:
            if table in theirs and table in known:
                _merge_table(db, table, merged, maps)
        if "discord_tickets" in known:  # AUTOINCREMENT's counter past every number now in use
            db.execute("DELETE FROM main.sqlite_sequence WHERE name = 'discord_tickets'")
            db.execute("INSERT INTO main.sqlite_sequence (name, seq) SELECT 'discord_tickets', COALESCE(MAX(number), 0) "
                       "FROM main.discord_tickets")
        db.execute("ROLLBACK" if check else "COMMIT")
    except BaseException:
        if db.in_transaction:
            db.execute("ROLLBACK")
        raise
    finally:
        db.close()
    return merged


def _mapped(row: dict[str, Any], table: str, maps: dict[str, dict[int, int]]) -> dict[str, Any]:
    for column, parent in NAMES.get(table, ()):
        if row.get(column) is not None and parent in maps:
            row[column] = maps[parent].get(int(row[column]), row[column])
    return row


def _merge_table(db: sqlite3.Connection, table: str, merged: Merged, maps: dict[str, dict[int, int]]) -> None:
    columns = [c for c in _columns(db, "main", table) if c in set(_columns(db, "src", table))]
    quoted = ", ".join(f'"{c}"' for c in columns)
    marks = ", ".join("?" for _ in columns)
    rows = [_mapped(dict(zip(columns, row)), table, maps)
            for row in db.execute(f"SELECT {quoted} FROM src.{table}").fetchall()]
    if table == "players":
        _merge_players(db, rows, merged)
    elif table in ("player_names", "player_ips"):
        key = "name" if table == "player_names" else "ip"
        for row in rows:
            here = db.execute(f"SELECT first_seen, last_seen FROM main.{table} WHERE id = ? AND {key} = ?",
                              (row["id"], row[key])).fetchone()
            if here is None:
                db.execute(f"INSERT INTO main.{table} ({quoted}) VALUES ({marks})", [row[c] for c in columns])
                merged.count(merged.added, table, 1)
            else:
                db.execute(f"UPDATE main.{table} SET first_seen = MIN(first_seen, ?), last_seen = MAX(last_seen, ?) "
                           f"WHERE id = ? AND {key} = ?", (row["first_seen"], row["last_seen"], row["id"], row[key]))
                merged.count(merged.combined, table, 1)
    elif table in NUMBERED:
        maps[table] = _merge_numbered(db, table, columns, rows, merged)
    elif table in KEPT_IF_HERE:
        for row in rows:
            done = db.execute(f"INSERT OR IGNORE INTO main.{table} ({quoted}) VALUES ({marks})",
                              [row[c] for c in columns]).rowcount
            merged.count(merged.added if done else merged.here_already, table, 1)
    elif table in WHOLE_ROWS:
        have = {tuple(found) for found in db.execute(f"SELECT {quoted} FROM main.{table}")}
        for row in rows:
            values = [row[c] for c in columns]
            if tuple(values) in have:
                merged.count(merged.here_already, table, 1)
                continue
            db.execute(f"INSERT INTO main.{table} ({quoted}) VALUES ({marks})", values)
            merged.count(merged.added, table, 1)
    elif table == "stats_versus":
        for row in rows:
            key = (row["person"], row["other"], row["month"])
            here = db.execute("SELECT 1 FROM main.stats_versus WHERE person = ? AND other = ? AND month = ?",
                              key).fetchone()
            if here is None:
                db.execute(f"INSERT INTO main.stats_versus ({quoted}) VALUES ({marks})", [row[c] for c in columns])
                merged.count(merged.added, table, 1)
            else:  # each install counted its own games: both counts are the player's
                db.execute("UPDATE main.stats_versus SET kills = kills + ?, deaths = deaths + ? "
                           "WHERE person = ? AND other = ? AND month = ?", (row["kills"], row["deaths"], *key))
                merged.count(merged.combined, table, 1)
    elif table == "stats_official":
        for row in rows:  # the stats service's own numbers for a player: the newer reading wins
            here = db.execute("SELECT as_of FROM main.stats_official WHERE person = ?", (row["person"],)).fetchone()
            if here is None or float(row["as_of"]) > float(here[0]):
                db.execute(f"INSERT OR REPLACE INTO main.stats_official ({quoted}) VALUES ({marks})",
                           [row[c] for c in columns])
                merged.count(merged.added if here is None else merged.combined, table, 1)
            else:
                merged.count(merged.here_already, table, 1)
    elif table == "discord_posts":
        for row in rows:  # the imported Discord setup's messages: its boards and cards are edited, not posted again
            db.execute(f"INSERT OR REPLACE INTO main.discord_posts ({quoted}) VALUES ({marks})",
                       [row[c] for c in columns])
            merged.count(merged.added, table, 1)


def _merge_players(db: sqlite3.Connection, rows: list[dict[str, Any]], merged: Merged) -> None:
    for row in rows:
        here = db.execute("SELECT first_seen, last_seen, last_name, visits FROM main.players WHERE id = ?",
                          (row["id"],)).fetchone()
        if here is None:
            columns = list(row)
            db.execute(f"INSERT INTO main.players ({', '.join(columns)}) VALUES ({', '.join('?' for _ in columns)})",
                       [row[c] for c in columns])
            merged.count(merged.added, "players", 1)
            continue
        first, last, name, visits = here
        newer = float(row["last_seen"]) > float(last)
        db.execute("UPDATE main.players SET first_seen = ?, last_seen = ?, last_name = ?, visits = ? WHERE id = ?",
                   (min(float(first), float(row["first_seen"])), max(float(last), float(row["last_seen"])),
                    row["last_name"] if newer else name, int(visits or 0) + int(row.get("visits") or 0), row["id"]))
        merged.count(merged.combined, "players", 1)


def _merge_numbered(db: sqlite3.Connection, table: str, columns: list[str], rows: list[dict[str, Any]],
                    merged: Merged) -> dict[int, int]:
    key = NUMBERED[table]
    quoted_key = ", ".join(f'"{c}"' for c in key)
    # This install's rows by their natural key, read once (a lookup a row was a scan a row: two big installs took hours)
    here = {tuple(found[1:]): int(found[0]) for found in db.execute(f"SELECT number, {quoted_key} FROM main.{table}")}
    mapping: dict[int, int] = {}
    coming: list[dict[str, Any]] = []
    for row in rows:
        same = here.get(tuple(row[c] for c in key))
        if same is not None:
            mapping[int(row["number"])] = same
            merged.count(merged.here_already, table, 1)
        else:
            coming.append(row)
    wanted = {int(row["number"]) for row in coming}
    taken = {int(n) for (n,) in db.execute(f"SELECT number FROM main.{table}")}
    clash = sorted(wanted & taken)
    if clash:
        top = max(taken | wanted)
        moved: dict[int, int] = {}
        for number in clash:  # this install's own row moves up, and whatever names it
            top += 1
            moved[number] = top
            db.execute(f"UPDATE main.{table} SET number = ? WHERE number = ?", (top, number))
            for other, column in NAMED_BY.get(table, ()):
                db.execute(f'UPDATE main.{other} SET "{column}" = ? WHERE "{column}" = ?', (top, number))
        # An imported row found here already may be one that just moved: it's named by where it is now
        mapping = {theirs: moved.get(ours, ours) for theirs, ours in mapping.items()}
        merged.count(merged.moved_up, table, len(clash))
    quoted = ", ".join(f'"{c}"' for c in columns)
    marks = ", ".join("?" for _ in columns)
    for row in coming:
        db.execute(f"INSERT INTO main.{table} ({quoted}) VALUES ({marks})", [row[c] for c in columns])
        mapping[int(row["number"])] = int(row["number"])
    merged.count(merged.added, table, len(coming))
    return mapping


# Export ------------------------------------------------------------------------------------------------------------

def picked(settings: Settings) -> tuple[list[str], bool, bool]:
    """settings.toml's [export] as read now (the window writes it a pick at a time): the parts, the token, --final."""
    from ..core.settings import EXPORT_KEYS

    data = _read_toml(settings.path).get("export")
    data = data if isinstance(data, dict) else {}
    on = {key: data.get(key) is True for key in EXPORT_KEYS}
    parts = [part for part in PARTS if on[part.replace("-", "_")]]
    return parts, on["token"], on["final"]


def set_pick(settings: Settings, key: str, on: bool) -> None:
    """One [export] pick on (its line) or off (its line out, and [export] with it once nothing's left): the section is
    there only while something is picked, so a Huragok from before 0.7.0-beta.6, which refuses a section it doesn't
    know, still starts on this settings.toml once the export is written."""
    from ..core.tomledit import remove_empty_table, remove_table_key, set_table_key

    if on:
        set_table_key(settings.path, "export", key, True)
        return
    remove_table_key(settings.path, "export", key)
    remove_empty_table(settings.path, ("export",))


def reset_picks(settings: Settings) -> None:
    """Every [export] pick off again, once an export is written: the next one is picked afresh (the host's call)."""
    from ..core.settings import EXPORT_KEYS

    data = _read_toml(settings.path).get("export")
    if not isinstance(data, dict):
        return
    for key in EXPORT_KEYS:
        if key in data:
            set_pick(settings, key, False)
    from ..core.tomledit import remove_empty_table

    remove_empty_table(settings.path, ("export",))


def _read_toml(path: Path) -> dict[str, Any]:
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


@dataclass
class Exported:
    path: Path
    parts: list[str]
    files: dict[str, dict[str, Any]]
    left_out: list[str]  # parts asked for that had nothing to export, with why


def export(settings: Settings, parts: Iterable[str], *, token: bool = True, to: Path | None = None,
           final: bool = False, say: Said | None = None) -> Exported:
    parts = [p for p in PARTS if p in set(parts)]
    stamp = time.strftime("%Y-%m-%d-%H%M%S")
    zip_path = to or settings.home / f"huragok-export-{stamp}.zip"
    files: dict[str, Path] = {}
    left_out: list[str] = []
    meta: dict[str, Any] = {
        "format": FORMAT, "huragok": __version__, "export_id": str(uuid.uuid4()), "install_id": install_id(settings),
        "exported": time.time(), "system": sysinfo.system_line(), "root": str(settings.home), "parts": parts,
        "token": None, "final": final, "servers": [
            {"name": s.name, "slug": s.slug, "folder": Path(s.folder).name} for s in settings.servers],
        "host_file_steps": sorted((_read_json(settings.records / "files.json") or {}).get("steps") or []),
    }
    with tempfile.TemporaryDirectory(prefix="huragok-export-") as work_dir:
        work = Path(work_dir)
        if "database" in parts:
            source = database_path(settings)
            if source is None or not source.is_file():
                left_out.append("database: there's no database here yet (records/huragok.sqlite3)")
            else:
                copy = work / DATABASE_IN_ZIP
                snapshot(source, copy)
                files[DATABASE_IN_ZIP] = copy
                meta["database_schema"] = schema_versions(copy)
        if "ranks" in parts:
            ranks = read_ranks(settings.home / "commands.toml")
            if any(ranks.values()):
                path = work / "ranks.json"
                path.write_text(json.dumps(ranks, indent=1), encoding="utf-8")
                files["ranks.json"] = path
            else:
                left_out.append("ranks: commands.toml lists nobody as faculty, moderator or member")
        if "discord" in parts:
            discord = settings.home / "discord.toml"
            if not discord.is_file():
                left_out.append("discord: there's no discord.toml here")
            else:
                copy = work / "discord.toml"
                shutil.copyfile(discord, copy)
                has_token = bool(_top_value(copy, "token"))
                if not token and has_token:
                    set_top_key(copy, "token", "")
                meta["token"] = has_token and token
                files["discord.toml"] = copy
                commands = settings.records / DISCORD_COMMANDS
                if commands.is_file():
                    files[DISCORD_COMMANDS] = commands
        if "words" in parts:
            words, names = words_paths(settings)
            for path, name in ((words, "automod.txt"), (names, "names.txt")):
                if path.is_file():
                    files[name] = path
                else:
                    left_out.append(f"words: {path.name} isn't here")
        if "stats-keys" in parts:
            for folder, key in _stats_keys(settings).items():
                files[f"stats-keys/{folder}/stats-key.json"] = key
            if not any(name.startswith("stats-keys/") for name in files):
                left_out.append("stats-keys: no server folder has a data/stats-key.json yet (a server makes it as it "
                                "first starts)")
        if "ban-lists" in parts:
            for name, path in _ban_lists(settings).items():
                files[f"ban-lists/{name}"] = path
            if not any(name.startswith("ban-lists/") for name in files):
                left_out.append("ban-lists: no server's ban list is here yet")
        listed = {name: {"size": path.stat().st_size, "sha256": _sha256(path)} for name, path in files.items()}
        meta["files"] = listed
        meta["left_out"] = left_out
        partial = zip_path.with_name(zip_path.name + ".partial")
        with zipfile.ZipFile(partial, "w", zipfile.ZIP_DEFLATED, allowZip64=True) as archive:
            archive.writestr(EXPORT_JSON, json.dumps(meta, indent=1))
            for name, path in files.items():
                archive.write(path, name)
        partial.replace(zip_path)
    return Exported(zip_path, parts, listed, left_out)


def _top_value(path: Path, key: str) -> Any:
    try:
        return tomllib.loads(path.read_text(encoding="utf-8")).get(key)
    except (OSError, ValueError):
        return None


def _stats_keys(settings: Settings) -> dict[str, Path]:
    found: dict[str, Path] = {}
    for server in settings.servers:
        key = stats_key_path(server)
        folder = Path(server.folder).name
        if folder not in found and key.is_file():
            found[folder] = key
    return found


def _ban_lists(settings: Settings) -> dict[str, Path]:
    from ..content.gamefiles import read_paths

    found: dict[str, Path] = {}
    seen: set[Path] = set()
    for server in settings.servers:
        paths = read_paths(Path(server.folder), settings.config_name)
        if paths is None or not paths.bans.is_file():
            continue
        real = paths.bans.resolve()
        if real in seen:
            continue
        seen.add(real)
        found[f"{Path(server.folder).name}/{paths.bans.name}"] = paths.bans
    return found


# Retiring the old install (export --final) ------------------------------------------------------------------------

def retire(settings: Settings, zip_name: str) -> list[str]:
    """This folder stops being the one that runs: its Discord bot off (the same token on two computers runs the bot
    twice), start-at-boot off, and records/moved.json, which keeps Huragok from starting here until undone."""
    from ..core import desktop

    if taken_over(_read_json(settings.records / MOVED_RECORD)):
        # The Rust Huragok's marker stays as it is: written over with this one, --undo-final would then remove it
        return ["this folder stays marked as the Rust Huragok's (it took the servers over): Huragok won't start here"]
    said = []
    record: dict[str, Any] = {"exported": time.time(), "zip": zip_name, "discord_mode": None, "startup": False}
    discord = settings.home / "discord.toml"
    mode = _top_value(discord, "mode") if discord.is_file() else None
    if isinstance(mode, str) and mode != "off":
        set_top_key(discord, "mode", "off")
        record["discord_mode"] = mode
        said.append(f"Discord bot turned off here (discord.toml mode was {mode})")
    try:
        enabled = desktop.startup_enabled()
    except Exception:  # noqa: BLE001 - a fact that can't be had is no reason to stop
        enabled = None
    if enabled:
        said.append(desktop.disable_startup())
        record["startup"] = True
    write_atomic(settings.records / MOVED_RECORD, json.dumps(record, indent=1))
    said.append(f"this folder is marked moved: Huragok won't start here until `{LAUNCHER} export --undo-final`")
    return said


def unretire(settings: Settings) -> list[str]:
    from ..core import desktop

    path = settings.records / MOVED_RECORD
    record = _read_json(path)
    if not isinstance(record, dict):
        return ["this folder isn't marked moved: nothing to undo"]
    if taken_over(record):
        # Only the Rust Huragok gives its servers back: removing the marker here would let both run at once
        raise TransferError("the Rust Huragok took this folder over, so --undo-final leaves it as it is: go back with "
                            "`huragok takeover --undo`, which stops the Rust Huragok first (its servers left running), "
                            "then starts this one")
    said = []
    mode = record.get("discord_mode")
    discord = settings.home / "discord.toml"
    if isinstance(mode, str) and discord.is_file() and _top_value(discord, "mode") == "off":
        set_top_key(discord, "mode", mode)
        said.append(f"Discord bot back on here (mode = {mode}). Stop the other computer's Huragok first, or the bot "
                    "runs twice")
    if record.get("startup"):
        said.append(desktop.enable_startup(settings.home))
    path.unlink(missing_ok=True)
    said.append("this folder can run Huragok again")
    return said


def taken_over(record: Any) -> bool:
    """The marker is the Rust Huragok's: it took this folder's servers over (`huragok takeover`, D25), not `export
    --final`."""
    return isinstance(record, dict) and record.get("by") == "rust"


def moved_text(settings: Settings) -> str | None:
    """Why Huragok won't start here: `export --final` retired this folder, or the Rust Huragok took it over."""
    record = _read_json(settings.records / MOVED_RECORD)
    if not isinstance(record, dict):
        return None
    when = time.strftime("%Y-%m-%d %H:%M", time.localtime(float(record.get("took_over") or record.get("exported") or 0)))
    if taken_over(record):
        rust = record.get("rust") if isinstance(record.get("rust"), dict) else {}
        where = f" (its data folder {rust.get('data')})" if rust.get("data") else ""
        return (f"The Rust Huragok took this folder's servers over on {when}{where}, so the Python Huragok doesn't start "
                "here any more: the two must never look after the same servers. To go back to the Python Huragok: "
                "`huragok takeover --undo` (it stops the Rust Huragok first, its servers left running, then starts this "
                "one). If a takeover stopped half way, `huragok takeover` finishes it")
    return (f"This folder's players and Discord were exported with --final on {when} ({record.get('zip')}), so Huragok "
            f"doesn't start here any more: the other computer runs them now. To run Huragok here again: {LAUNCHER} "
            "export --undo-final")


# Import ------------------------------------------------------------------------------------------------------------

@dataclass
class Opened:
    meta: dict[str, Any]
    work: Path  # where the zip's files were taken out


def open_export(zip_path: Path, work: Path) -> Opened:
    """The zip's files taken out into `work` and checked against export.json. TransferError when anything's off:
    nothing is written anywhere else."""
    try:
        archive = zipfile.ZipFile(zip_path)
    except (OSError, zipfile.BadZipFile) as error:
        raise TransferError(f"{zip_path.name} can't be read as a zip: {error}") from None
    with archive:
        try:
            meta = json.loads(archive.read(EXPORT_JSON).decode("utf-8"))
        except (KeyError, ValueError):
            raise TransferError(f"{zip_path.name} isn't a Huragok export (it has no {EXPORT_JSON})") from None
        if not isinstance(meta, dict) or not isinstance(meta.get("files"), dict):
            raise TransferError(f"{zip_path.name}'s {EXPORT_JSON} can't be read")
        if int(meta.get("format") or 0) > FORMAT:
            raise TransferError(f"{zip_path.name} was made by a newer Huragok ({meta.get('huragok')}) in a form this "
                                f"one ({__version__}) doesn't know: update this Huragok first")
        for name, facts in meta["files"].items():
            target = (work / name).resolve()
            if work.resolve() not in target.parents:
                raise TransferError(f"{zip_path.name} names a file outside itself ({name}): not imported")
            target.parent.mkdir(parents=True, exist_ok=True)
            try:
                with archive.open(name) as source, target.open("wb") as copy:
                    shutil.copyfileobj(source, copy)
            except KeyError:
                raise TransferError(f"{zip_path.name} lacks {name}, which its {EXPORT_JSON} lists") from None
            if _sha256(target) != facts.get("sha256"):
                raise TransferError(f"{name} in {zip_path.name} isn't the file that was exported (its checksum "
                                    "differs): the zip is damaged. Nothing was imported")
    return Opened(meta, work)


def check_version(meta: dict[str, Any]) -> None:
    theirs = str(meta.get("huragok") or "")
    try:
        newer = version_key(theirs) > version_key(__version__)
    except UpdateError:
        newer = False
    if newer:
        raise TransferError(f"the export is from Huragok {theirs}, newer than this one ({__version__}): its database "
                            f"may have parts this version can't read. Update this Huragok first ({LAUNCHER} update)")


def previous_imports(settings: Settings) -> list[dict[str, Any]]:
    data = _read_json(settings.records / IMPORTS_RECORD)
    return [entry for entry in data if isinstance(entry, dict)] if isinstance(data, list) else []


def check_not_imported(settings: Settings, meta: dict[str, Any]) -> None:
    for entry in previous_imports(settings):
        when = time.strftime("%Y-%m-%d %H:%M", time.localtime(float(entry.get("imported") or 0)))
        if entry.get("export_id") == meta.get("export_id"):
            raise TransferError(f"this export was imported here already, on {when}: importing it again changes "
                                "nothing it hasn't already")
        if entry.get("install_id") == meta.get("install_id") and "database" in (entry.get("parts") or []) and \
                "database" in (meta.get("parts") or []):
            raise TransferError(
                f"this install already has the database of the install this export comes from ({entry.get('root')}), "
                f"imported on {when}. A second one would count the same games' head-to-heads twice (they're running "
                f"totals). Export without the database (--only ranks,discord,...), or import into an install that "
                "doesn't have it yet")


@dataclass
class Imported:
    merged: Merged | None = None
    lines: list[str] = field(default_factory=list)


def import_export(settings: Settings, opened: Opened, *, check: bool = False, say: Said) -> Imported:
    meta, work = opened.meta, opened.work
    files = meta.get("files") or {}
    result = Imported()
    stamp = time.strftime("%Y%m%d-%H%M%S")
    aside = settings.records / f"{BEFORE_IMPORT}{stamp}"

    def set_aside(path: Path, scrub: Callable[[str], str] | None = None) -> None:
        """The file as it was, kept in records/before-import-<when>/ for good: `scrub` takes out what has no business
        there (the bot's token, which the new discord.toml has)."""
        if path.is_file() and not check:
            aside.mkdir(parents=True, exist_ok=True)
            if scrub is None:
                shutil.copy2(path, aside / path.name)
            else:
                copy_without(path, aside / path.name, scrub)
                shutil.copystat(path, aside / path.name)  # its time, and on Linux and macOS its privacy (600)

    if DATABASE_IN_ZIP in files:
        target = database_path(settings)
        if target is None:
            say.warn("database: this install keeps its database in memory ([settings] database = \"\"): left out")
        else:
            if check:  # a look: merged into a copy, so even the tables a start would make aren't made here
                copy = work / "this-install-check.sqlite3"
                if target.is_file():
                    snapshot(target, copy)
                merged = merge_database(copy, work / DATABASE_IN_ZIP)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                if target.is_file():
                    aside.mkdir(parents=True, exist_ok=True)
                    snapshot(target, aside / target.name)
                else:
                    for stale in (target.with_name(target.name + "-wal"), target.with_name(target.name + "-shm")):
                        stale.unlink(missing_ok=True)  # another database's would be read as this one's
                merged = merge_database(target, work / DATABASE_IN_ZIP)
            result.merged = merged
            for table in merged.unknown:
                say.warn(f"database: {table} is a table this version doesn't know (from a newer Huragok?): left out")
    if "ranks.json" in files:
        ranks = _read_json(work / "ranks.json") or {}
        commands = settings.home / "commands.toml"
        if check:
            here = {player for entries in read_ranks(commands).values() for player, _ in entries}
            new = [p for entries in ranks.values() for p, _ in entries if p not in here]
            result.lines.append(f"ranks: {len(new)} player(s) to list, the rest are here already")
        else:
            set_aside(commands)
            for line in merge_ranks(commands, ranks):
                result.lines.append(f"rank: {line}")
    if "discord.toml" in files:
        discord = settings.home / "discord.toml"
        if not check:
            had_token = _top_value(discord, "token") if discord.is_file() else None
            if had_token is None and discord.is_file():  # a file that can't be read as a whole: its token line
                from ..discordbot.startover import written_token

                had_token = written_token(read_kept(discord)[0])
            # Without the token: the new file has the one in force (this install's own when the export has none)
            set_aside(discord, without_token)
            shutil.copyfile(work / "discord.toml", discord)
            if not _top_value(discord, "token") and had_token:
                set_top_key(discord, "token", str(had_token))  # exported without it: this install's own is kept
                result.lines.append("discord: the export had no token; this install's own is kept")
            if DISCORD_COMMANDS in files:
                shutil.copyfile(work / DISCORD_COMMANDS, settings.records / DISCORD_COMMANDS)
        result.lines.append("discord: the Discord setup is this install's now" + ("" if meta.get("token") else
                            " (no token in the export: set it with J in the window)"))
    if "automod.txt" in files or "names.txt" in files:
        result.lines += _import_words(settings, work, files, check=check, set_aside=set_aside)
    keys = [name for name in files if name.startswith("stats-keys/")]
    if keys and not check:
        kept = settings.records / IMPORTED / "stats-keys"
        for name in keys:
            target = kept / Path(name).relative_to("stats-keys")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(work / name, target)
        result.lines += place_stats_keys(settings)
    elif keys:
        result.lines.append(f"stats keys: {len(keys)} to keep in records/{IMPORTED}/stats-keys")
    lists = [name for name in files if name.startswith("ban-lists/")]
    if lists and not check:
        kept = settings.records / IMPORTED / "ban-lists"
        for name in lists:
            target = kept / Path(name).relative_to("ban-lists")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(work / name, target)
        result.lines.append(f"ban lists: {len(lists)} kept for reference in records/{IMPORTED}/ban-lists (never "
                            "applied by themselves; every ban is in the database)")
    if not check:
        _host_file_steps(settings, meta, files)
        entries = previous_imports(settings)
        entries.append({key: meta.get(key) for key in ("export_id", "install_id", "root", "system", "huragok",
                                                       "exported", "parts")} | {"imported": time.time()})
        write_atomic(settings.records / IMPORTS_RECORD, json.dumps(entries, indent=1))
        if aside.is_dir():
            result.lines.append(f"what was here before is kept in records/{aside.name}" +
                                (" (discord.toml without the token: the one in force is in discord.toml)"
                                 if (aside / "discord.toml").is_file() else ""))
    return result


def _import_words(settings: Settings, work: Path, files: dict[str, Any], *, check: bool,
                  set_aside: Callable[[Path], None]) -> list[str]:
    from .firstrun import template

    words, names = words_paths(settings)
    lines = []
    if "automod.txt" in files:
        here = words.read_text(encoding="utf-8") if words.is_file() else ""
        if not here.strip() or here.strip() == template("automod.txt").strip():
            if not check:
                set_aside(words)
                shutil.copyfile(work / "automod.txt", words)
            lines.append(f"words: the exported word list is {words.name} now")
        else:  # this install's own list stays: two lists' ladders don't merge line by line
            if not check:
                kept = settings.records / IMPORTED / "automod.txt"
                kept.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(work / "automod.txt", kept)
            lines.append(f"words: this install has a word list of its own, which stays; the exported one is in "
                         f"records/{IMPORTED}/automod.txt to copy from")
    if "names.txt" in files:
        def entries(text: str) -> list[str]:
            return [line.strip() for line in text.splitlines() if line.strip() and not line.lstrip().startswith("#")]

        here_text = names.read_text(encoding="utf-8") if names.is_file() else template("names.txt")
        have = {entry.casefold() for entry in entries(here_text)}
        new = [e for e in entries((work / "names.txt").read_text(encoding="utf-8")) if e.casefold() not in have]
        if new and not check:
            set_aside(names)
            text = here_text.rstrip("\n") + f"\n\n# Imported {time.strftime('%Y-%m-%d')}\n" + "\n".join(new) + "\n"
            write_atomic(names, text)
        lines.append(f"names: {len(new)} banned name(s) added to {names.name}")
    return lines


def _host_file_steps(settings: Settings, meta: dict[str, Any], files: dict[str, Any]) -> None:
    """The update steps for the files that came over (discord.toml, the word list) as far as the old install had
    taken them: one it hadn't run runs here at the next start, and one it had isn't run twice (run on a word list
    already in today's layout, the word list's steps broke it: hostfiles.word_list_written)."""
    from ..updates.hostfiles import STEPS, WORD_LIST_STEPS, _load_record, _save_record

    theirs = set(meta.get("host_file_steps") or [])
    affected: set[str] = set()
    if "discord.toml" in files:
        affected |= {step.key for step in STEPS if "discord" in step.key and not step.always} | {"0.6.1/faculty"}
    if "automod.txt" in files:
        affected |= set(WORD_LIST_STEPS)
    if not affected:
        return
    record = _load_record(settings.records)
    steps = set(record.get("steps") or [])
    steps = (steps - affected) | (theirs & affected)
    record["steps"] = sorted(steps)
    _save_record(settings.records, record)


def place_stats_keys(settings: Settings) -> list[str]:
    """Each kept stats key into the server folder of the same name here, where that folder has none yet. One that
    has a key of its own keeps it (a server that already started made one): said, with where the old one is."""
    kept = settings.records / IMPORTED / "stats-keys"
    if not kept.is_dir():
        return ["stats keys: none kept here (import an export with them first)"]
    folders = {Path(server.folder).name: server for server in settings.servers}
    lines = []
    for key in sorted(kept.glob("*/stats-key.json")):
        folder = key.parent.name
        server = folders.get(folder)
        if server is None:
            lines.append(f"stats key for {folder}: no server folder called {folder} here yet; once there is one, "
                         f"{LAUNCHER} import --place-keys puts it in")
            continue
        target = stats_key_path(server)
        if target.is_file():
            same = target.read_bytes() == key.read_bytes()
            lines.append(f"stats key for {folder}: in place" if same else
                         f"stats key for {folder}: the folder has a key of its own already (it has started), kept; the "
                         f"old one is {key}. To use it, stop the server and copy it over {target}")
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(key, target)
        lines.append(f"stats key for {folder}: put in place ({target})")
    return lines


def ask_at_start(settings: Settings, zip_path: Path) -> None:
    """The window's import: done as Huragok next starts, before anything opens the database (the running parts
    have it open, and some keep what they read)."""
    write_atomic(settings.records / PENDING_IMPORT, json.dumps({"zip": str(zip_path), "asked": time.time()}, indent=1))


def import_at_start(settings: Settings) -> list[str]:
    """An import the window asked for, done now (run.py, before the database is opened). What it said, for the log;
    the request is gone afterwards whatever happened, so a failing zip never stops every start."""
    import logging

    path = settings.records / PENDING_IMPORT
    request = _read_json(path)
    if request is None:
        return []
    path.unlink(missing_ok=True)
    zip_path = Path(str(request.get("zip") or "")) if isinstance(request, dict) else Path()
    lines: list[str] = []
    say = Said(settings, IMPORT_LOG, show=lambda kind, text: lines.append(text))
    try:
        with tempfile.TemporaryDirectory(prefix="huragok-import-") as work_dir:
            opened = open_export(zip_path, Path(work_dir))
            check_version(opened.meta)
            check_not_imported(settings, opened.meta)
            result = import_export(settings, opened, say=say)
        if result.merged is not None:
            for line in summary_lines(result.merged):
                say.say(line)
        for line in result.lines:
            say.ok(line)
        say.ok(f"Imported {zip_path.name}")
    except (TransferError, sqlite3.Error, OSError) as error:
        say.fail(f"Not imported: {error}")
        logging.getLogger("huragok").error("The import asked for in the window didn't happen: %s (logs/%s)", error,
                                           IMPORT_LOG)
    return lines


def summary_lines(merged: Merged) -> list[str]:
    tables = sorted(set(merged.added) | set(merged.here_already) | set(merged.combined) | set(merged.moved_up))
    lines = []
    for table in tables:
        bits = [f"{merged.added.get(table, 0)} added"]
        if merged.combined.get(table):
            bits.append(f"{merged.combined[table]} put together with this install's")
        if merged.here_already.get(table):
            bits.append(f"{merged.here_already[table]} here already")
        if merged.moved_up.get(table):
            bits.append(f"{merged.moved_up[table]} of this install's renumbered")
        lines.append(f"{table:<24} {', '.join(bits)}")
    return lines


# The commands ------------------------------------------------------------------------------------------------------

def _parts_from(args: argparse.Namespace) -> list[str]:
    if not args.only:
        return list(PARTS)
    asked = [part.strip().lower() for part in ",".join(args.only).split(",") if part.strip()]
    unknown = [part for part in asked if part not in PARTS]
    if unknown:
        raise TransferError(f"no part called {', '.join(unknown)}: the parts are {', '.join(PARTS)}")
    return asked


def _pick_parts(parts: list[str]) -> list[str]:
    """At a terminal with no --only: every part shown, Enter takes them all, numbers leave some out."""
    from ..window.tui import is_terminal

    if not is_terminal():
        return parts
    out.heading("What goes in the export")
    for number, part in enumerate(parts, 1):
        out.say(f"  {number}. {part:<11} {PART_TEXT[part]}")
    try:
        answer = input("  Enter for all of them, or the numbers to leave out (e.g. 5 6): ").strip()
    except (EOFError, KeyboardInterrupt):
        raise TransferError("nothing was exported") from None
    left = {int(word) for word in answer.replace(",", " ").split() if word.isdigit()}
    return [part for number, part in enumerate(parts, 1) if number not in left]


def cmd_export(args: argparse.Namespace) -> int:
    from ..core import lock

    settings = common.load_settings(args.config)
    if args.for_rust:
        return export_for_rust(settings, Path(args.output).resolve() if args.output else None)
    say = Said(settings, EXPORT_LOG)
    if args.undo_final:
        try:
            lines = unretire(settings)
        except TransferError as error:
            say.fail(str(error))
            return FAILED
        for line in lines:
            say.ok(line)
        return 0
    try:
        if args.use_settings:  # what D -> E picked: [export] in settings.toml
            parts, token_picked, final_picked = picked(settings)
            args.without_token = args.without_token or not token_picked
            args.final = args.final or final_picked
            args.yes = True
        else:
            parts = _parts_from(args)
        if not args.only and not args.yes:
            parts = _pick_parts(parts)
        if not parts:
            raise TransferError("no part picked: nothing was exported")
        if args.final and taken_over(_read_json(settings.records / MOVED_RECORD)):
            raise TransferError("the Rust Huragok took this folder over, so --final has nothing to retire: its "
                                "players and Discord are the Rust Huragok's now (export from there)")
        if args.final and lock.running_supervisor(settings):
            raise TransferError(f"--final retires this folder, so Huragok must be closed first: {LAUNCHER} close (the "
                                f"servers keep running) or {LAUNCHER} stop")
        token = not args.without_token
        if "discord" in parts and token and not args.yes and not args.without_token:
            from ..window.tui import is_terminal

            if is_terminal():
                answer = input("  Put the Discord bot's token in it (it comes back in one step)? [Y/n] ").strip().lower()
                token = answer not in ("n", "no")
        out.heading("Export", note=str(settings.home))
        done = export(settings, parts, token=token, to=Path(args.output).resolve() if args.output else None,
                      final=args.final, say=say)
    except TransferError as error:
        say.fail(str(error))
        return FAILED
    for part in done.parts:
        say.say(f"{part:<11} {PART_TEXT[part]}")
    for line in done.left_out:
        say.warn(line)
    size = done.path.stat().st_size
    say.ok(f"Written {done.path} ({size / 1_000_000:.1f} MB, {len(done.files)} files)")
    secret = "discord" in done.parts and token
    say.warn("It holds " + ("the Discord bot's token, webhook links, " if secret else "") + "players' IP addresses and "
             "chat: keep it like discord.toml. Move it by USB or a private message, never a public channel.")
    say.say(f"On the other computer, in a fresh Huragok: {LAUNCHER} import \"{done.path.name}\" (--check first shows "
            "what it would add)")
    if args.use_settings:
        reset_picks(settings)
    if args.final:
        for line in retire(settings, done.path.name):
            say.ok(line)
    else:
        say.say(f"This install is left as it was. Before the other computer's Huragok runs the same Discord bot, stop "
                f"this one, or export again with --final")
    return 0


def export_for_rust(settings: Settings, to: Path | None) -> int:
    """`export --for-rust`: this install's records in the Rust Huragok's form, now (what prepare_for_rust keeps
    fresh): records/for-rust/huragok.db, or `to`. It only reads this install, so Huragok can be running."""
    from ..updates import forrust

    path = to or forrust.target(settings)
    out.heading("Export for the Rust Huragok", note=str(path))
    outcome = forrust.export_now(settings, to=to, echo=out.say)
    if not outcome.get("ok"):
        out.fail(f"Not written: {outcome.get('error')} (each step is in logs/{forrust.LOG})")
        return FAILED
    for line in outcome.get("gaps") or []:
        out.warn(f"left behind: {line}")
    out.ok(f"Written {path}: {forrust.summary(outcome)}")
    out.warn("It holds the Discord bot's token and players' IP addresses and chat: keep it like discord.toml.")
    if not settings.updates.prepare_for_rust:
        out.say("To keep it fresh by itself (as Huragok starts, and every hour): [updates] prepare_for_rust = true")
    return 0


def cmd_import(args: argparse.Namespace) -> int:
    from ..core import lock
    from .firstrun import write_files

    path = Path(args.config).resolve()
    if not path.exists():  # a fresh unzip: the first start's files first, as a start would write them
        write_files(path.parent, settings_path=path)
    settings = common.load_settings(args.config)
    say = Said(settings, IMPORT_LOG)
    if args.place_keys:
        for line in place_stats_keys(settings):
            say.say(line)
        return 0
    if not args.file:
        say.fail(f"Name the export: {LAUNCHER} import huragok-export-<date>.zip")
        return 2
    if lock.running_supervisor(settings) and not args.check:
        say.fail(f"Huragok is running from this folder: close it first ({LAUNCHER} close; the servers keep running), "
                 "then import")
        return FAILED
    zip_path = Path(args.file).expanduser().resolve()
    out.heading("Import" + (" (a look only: nothing is written)" if args.check else ""), note=str(zip_path))
    try:
        with tempfile.TemporaryDirectory(prefix="huragok-import-") as work_dir:
            opened = open_export(zip_path, Path(work_dir))
            meta = opened.meta
            check_version(meta)
            check_not_imported(settings, meta)
            when = time.strftime("%Y-%m-%d %H:%M", time.localtime(float(meta.get("exported") or 0)))
            say.say(f"from {meta.get('root')} ({meta.get('system')}), Huragok {meta.get('huragok')}, exported {when}")
            say.say(f"parts: {', '.join(meta.get('parts') or [])}")
            if not args.check and not args.yes:
                from ..window.tui import is_terminal

                if not is_terminal():
                    say.fail(f"Nothing was imported: add --yes (or --check to look first)")
                    return 1
                answer = input("  Add all of it to this install? What's here now stays, and a copy is kept first "
                               "[y/N] ").strip().lower()
                if answer not in ("y", "yes"):
                    say.say("Nothing was imported.")
                    return 0
            result = import_export(settings, opened, check=args.check, say=say)
    except (TransferError, sqlite3.Error, OSError) as error:
        say.fail(f"Not imported: {error}")
        return FAILED
    if result.merged is not None:
        out.heading("The database" + (" would get" if args.check else ""))
        for line in summary_lines(result.merged):
            say.say(line)
    for line in result.lines:
        say.ok(line)
    if args.check:
        say.say(f"Nothing was written. To import it: {LAUNCHER} import \"{zip_path.name}\"")
        return 0
    say.ok("Imported")
    say.say("Next: set the servers up with the same names as before (their cases, stats and boards go by name); "
            f"bans and admins go on each server's own list by themselves once it runs. J checks Discord. Stop "
            "Huragok on the other computer before this one runs the same Discord bot.")
    return 0


def add_parsers(commands: Any) -> None:
    export_parser = commands.add_parser(
        "export", help="Export this install's players and Discord for another Huragok: the database, ranks, the "
                       "Discord setup, word lists, stats keys, ban lists (all, or --only some)")
    export_parser.add_argument("--only", action="append", metavar="PARTS",
                               help=f"only these parts, comma separated: {', '.join(PARTS)}")
    export_parser.add_argument("--without-token", action="store_true", help="leave the Discord bot's token out")
    export_parser.add_argument("--final", action="store_true",
                               help="also retire this folder: its Discord bot off, start-at-boot off, and Huragok "
                                    "won't start here until --undo-final")
    export_parser.add_argument("--undo-final", action="store_true", help="undo --final: this folder runs again")
    export_parser.add_argument("-o", "--output", help="where to write the zip (default: beside settings.toml)")
    export_parser.add_argument("-y", "--yes", action="store_true", help="no questions: every part asked for, token "
                                                                         "included unless --without-token")
    export_parser.add_argument("--use-settings", action="store_true",
                               help="what's picked in settings.toml's [export] (D -> E in the window), which is all "
                                    "off again once it's written")
    export_parser.add_argument("--for-rust", action="store_true",
                               help="instead: this install's records in the form the Rust Huragok reads, "
                                    "records/for-rust/huragok.db (or -o), what [updates] prepare_for_rust keeps "
                                    "fresh; it only reads this install, so Huragok can be running")
    export_parser.set_defaults(func=cmd_export)
    import_parser = commands.add_parser(
        "import", help="Add an export's players and Discord to this install: what's here stays (--check: a look only)")
    import_parser.add_argument("file", nargs="?", help="the export's zip")
    import_parser.add_argument("--check", action="store_true", help="show what it would add, writing nothing")
    import_parser.add_argument("--place-keys", action="store_true",
                               help="put kept stats keys into server folders of the same name (made since the import)")
    import_parser.add_argument("-y", "--yes", action="store_true", help="import without asking")
    import_parser.set_defaults(func=cmd_import)
