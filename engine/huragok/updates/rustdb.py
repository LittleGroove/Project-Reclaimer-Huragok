"""The Python exporter (HURAGOK/design/05-database.md, "The Python exporter (E7)"): this install's records copied into a
new database in the Rust Huragok's form, so the one live install can switch to Rust without losing anything.

It only ever reads this install: settings.toml and commands.toml (as Huragok loaded them), the word list and the banned
names, the interval messages, discord.toml (as the bot reads it, through config.load), records/ (the database through a
read-only connection, each server's memory, the program files known, the dismissed warnings, the stand-in key) and the
stats reports kept in logs/temp-discord. A server is known by its folder's stats key (data/stats-key.json's public_key,
never its seed), never by its name.

The new file is made from rust_schema_1.sql, a copy of HURAGOK/crates/db/src/schema_1.sql (the contract: where the two
differ, the Rust code wins, and a test holds the copy to it), filled in one transaction, checked (PRAGMA
foreign_key_check and integrity_check) and only then renamed into place: a file half written is never where Rust looks.
What maps where is written out in docs/technical-reference.html ("Getting ready for the Rust Huragok"). What Rust's
version 1 has nowhere to put is said every time (`gaps`), never dropped without a word.
"""

from __future__ import annotations

import gzip
import hashlib
import importlib
import ipaddress
import json
import logging
import os
import re
import shutil
import sqlite3
import tempfile
import time
import uuid
from collections.abc import Callable, Iterable, Iterator
from dataclasses import dataclass, field
from datetime import datetime
from importlib import resources
from pathlib import Path
from typing import Any
from urllib.request import pathname2url

from .. import __version__
from ..core.commandsfile import ENTRY, PROBATION
from ..core.files import mtime, read_text
from ..core.priority import DEFAULT as DEFAULT_PRIORITY
from ..core.settings import Settings, load
from ..core.text import TIME, is_player_id, seconds_of, slug
from ..players.automod.automod import AutoMod, plain_name
from ..players.automod.rules import (NAME, NAME_STRIKE, LeftOut, Rule, RuleError, Step, in_this_layout, is_count,
                                     lines_of, parse_lenient, parse_line)
from ..players.messages.intervals import FILE as MESSAGES_FILE, MessageError, own_file, read_messages
from ..players.reach import MODERATION, across, by_a_person
from ..program.releases import known_releases, known_says
from ..servers.stats import MATCHES, report_files
from ..servers.statsrelay import lookup_give_up, relayed
from ..servers.tempdiscord import DAY_FILE, FOLDER as TEMP_DISCORD, KEY_FILE, REPORTS
from ..servers.watchdog import Watchdog

log = logging.getLogger(__name__)

SCHEMA = "updates/rust_schema_1.sql"  # in the package: the Rust db crate's schema_1.sql, byte for byte
SCHEMA_VERSION = 1
DAY = 86400
IPS_KEPT = 90 * DAY  # a player's address, 90 days after they were last seen from it (05, E5)
CHAT_KEPT = 30 * DAY
BALLOTS_KEPT = 90 * DAY
NOTICES_KEPT = 30 * DAY  # a notice that was given, 30 days after
REPORTS_KEPT_DAYS = 30  # the raw game reports Python keeps (logs/temp-discord/stats-reports)
KILLS_KEPT = 14 * DAY  # a game's kill feed (servers/stats.py KILLS_KEPT_DAYS)
RESTARTS_KEPT = DAY  # the restarts counted toward "6 in an hour" (F1)
LINK_BEFORE, LINK_AFTER = 60.0, 5.0  # a strike's own ledger row is written a moment before the strike's
RANK_WORDS = {"player": "everyone", PROBATION: "probationary", "owner": "faculty"}  # Python's roles as Rust's ranks
TICKET_STATES = ("open", "active", "stale", "closed", "filed")
PERSONA_PARTS = {"superintendent": "SUPT", "vergil": "VRGL", "huragok": "HRGK"}  # a ticket's persona as its part
BANNED_NOTE = re.compile(r"#\s*banned\s+(\d{4}-\d\d-\d\d)\s+by\s+(.+?)(?::\s+(.*))?\s*")  # rules.add_name's line

# Huragok's own settings that the Rust Huragok keeps (service/src/settings.rs reads them as `table.key`), each with how
# to read it from the settings as loaded. Only a value that differs from the default is written (05).
CORE_SETTINGS: dict[str, Callable[[Settings], Any]] = {
    "name": lambda s: s.name,
    "dry_run": lambda s: s.dry_run,
    "restarts.warn_seconds": lambda s: s.restarts.warn_seconds,
    "restarts.after_game_seconds": lambda s: s.restarts.after_game_seconds,
    "restarts.daily_restart": lambda s: s.restarts.daily_restart or None,
    "restarts.min_uptime_seconds": lambda s: s.restarts.min_uptime_seconds,
    "restarts.backoff_seconds": lambda s: s.restarts.backoff_seconds,
    "restarts.good_run_seconds": lambda s: s.restarts.good_run_seconds,
    "restarts.max_failures": lambda s: s.restarts.max_failures,
    "restarts.faulted_retry_minutes": lambda s: s.restarts.faulted_retry_minutes,
    "restarts.ready_seconds": lambda s: s.restarts.ready_seconds,
    "restarts.empty_seconds": lambda s: s.restarts.empty_seconds,
    "keepalive.hang_seconds": lambda s: s.keepalive.hang_seconds,
    "keepalive.check_seconds": lambda s: s.keepalive.check_seconds,
    "keepalive.act": lambda s: s.keepalive.act,
    "rcon.command_timeout": lambda s: s.command_timeout,
    "rcon.use_host_key": lambda s: s.use_host_key,
    "updates.check": lambda s: s.updates.check,
    "updates.check_hours": lambda s: s.updates.check_hours,
    "updates.auto_update": lambda s: s.updates.auto_update,
    "updates.beta": lambda s: s.updates.beta,
    "server_updates.check": lambda s: s.server_updates.check,
    "server_updates.check_minutes": lambda s: s.server_updates.check_minutes,
    "server_updates.follow": lambda s: s.server_updates.follow,
    "workshop_updates.restart": lambda s: s.workshop_updates.restart,
    "process.priority": lambda s: s.backend_options.get("priority", DEFAULT_PRIORITY),
    "process.stop_timeout": lambda s: s.backend_options.get("stop_timeout", 30.0),
}
# The parts' settings Rust keeps, by section (None: every one the part has); `enabled` and `dry_run` too for a part
# that can be switched off. [automod] words and names were files (the tables hold them now), across_servers is
# always on (C2); [eventlog] goes (E3).
PART_SETTINGS: dict[str, tuple[type, tuple[str, ...] | None]] = {
    "watchdog": (Watchdog, None),
    "automod": (AutoMod, ("name", "forget_after_days", "exempt_roles", "check_names", "name_match",
                          "moderators_kick_at_most", "cooldown_seconds", "split_seconds", "messages")),
}
# A server's own settings (its [[server]] block) Rust keeps, in its scope `server:<id>`.
SERVER_SETTINGS = ("autostart", "daily_restart", "warn_seconds", "min_uptime_seconds", "workshop_updates", "priority",
                   "automod", "rcon_host", "rcon_port")
RESULTS = ("win", "loss", "tie", "none")  # game_players.result's words, as stats.py wrote them
OFFICIAL = ("name", "rank", "title", "grade", "exp", "skill", "highest_skill", "games", "wins", "losses", "ties", "quits",
            "kills", "deaths", "assists", "betrayals", "suicides", "headshots", "best_streak", "seconds", "score")
STATS_CAPTURE = "temp-stats-capture.json"  # in records/: statsrelay.py's record of each server's relay
RELAY_PORTS = range(45600, 46000)  # statsrelay.PORTS: an address there is a relay's, never the service


class ExportError(Exception):
    """The export couldn't be written, in the host's words. A file written before stays as it was."""


@dataclass
class Exported:
    path: Path
    rows: dict[str, int] = field(default_factory=dict)  # each table's rows in the new file
    gaps: list[str] = field(default_factory=list)  # what has no table in Rust's version 1 yet: left behind, said
    notes: list[str] = field(default_factory=list)  # what was left out or changed on the way
    seconds: float = 0.0
    compressed: bool = False  # the zstd blobs really compressed (a zstd module here), or zstd's raw blocks


# zstd ---------------------------------------------------------------------------------------------------------------

ZSTD_MAGIC = (0xFD2FB528).to_bytes(4, "little")
RAW_BLOCK = 128 * 1024  # zstd's largest block


def _zstd_compressor() -> Callable[[bytes], bytes] | None:
    """Python's own zstd (3.14 on), or the zstandard package, when this Python has one."""
    try:
        own = importlib.import_module("compression.zstd")
        return lambda data: own.compress(data)
    except ImportError:
        pass
    try:
        package = importlib.import_module("zstandard")
        compressor = package.ZstdCompressor(level=6)
        return lambda data: compressor.compress(data)
    except ImportError:
        return None


_COMPRESS = _zstd_compressor()


def zstd_frame(data: bytes) -> bytes:
    """`data` as one zstd frame of raw blocks (RFC 8878): what every zstd reader reads, only no smaller. The header
    says the size (8 bytes) and a window of 128 KB; no checksum, no dictionary."""
    out = bytearray(ZSTD_MAGIC)
    out += bytes((0xC0, 0x38))  # Frame_Header_Descriptor: content size in 8 bytes; Window_Descriptor: 2^17
    out += len(data).to_bytes(8, "little")
    starts = list(range(0, len(data), RAW_BLOCK)) or [0]
    for start in starts:
        chunk = data[start:start + RAW_BLOCK]
        last = start + RAW_BLOCK >= len(data)
        out += (int(last) | (len(chunk) << 3)).to_bytes(3, "little")  # Last_Block, Block_Type 0 (raw), Block_Size
        out += chunk
    return bytes(out)


def zstd(data: bytes) -> bytes:
    """What Rust keeps compressed (05 rule 6), as zstd: compressed when this Python can, raw blocks otherwise."""
    return _COMPRESS(data) if _COMPRESS is not None else zstd_frame(data)


# Small helpers -------------------------------------------------------------------------------------------------------

def schema_sql() -> str:
    return resources.files("huragok").joinpath(SCHEMA).read_text(encoding="utf-8")


def _when(value: Any) -> int | None:
    """A time as Rust keeps it: whole seconds since 1970. None stays None (for good, or not known)."""
    if value is None or isinstance(value, bool):
        return None
    try:
        return int(float(value))
    except (TypeError, ValueError):
        return None


def _seconds(text: Any) -> int | None:
    """A duration as Python wrote it ("10m", "7d", "123s", or a number) in seconds; None for none, or one it can't
    read."""
    if text is None:
        return None
    if isinstance(text, (int, float)) and not isinstance(text, bool):
        return int(text)
    word = str(text).strip().lower()
    if not word:
        return None
    if TIME.fullmatch(word):
        return seconds_of(word)
    return int(word) if word.isascii() and word.isdecimal() else None


def _plain(value: Any) -> Any:
    """A setting's value as JSON: whole numbers as whole numbers (Rust reads seconds as whole numbers: 300.0 isn't
    one to it), lists and tables throughout, paths as text."""
    if isinstance(value, bool) or value is None or isinstance(value, (int, str)):
        return value
    if isinstance(value, float):
        return int(value) if value.is_integer() else value
    if isinstance(value, Path):
        return str(value)
    if isinstance(value, dict):
        return {str(k): _plain(v) for k, v in value.items()}
    if isinstance(value, (list, tuple, set)):
        return [_plain(v) for v in value]
    return str(value)


def _json(value: Any) -> str:
    return json.dumps(_plain(value), ensure_ascii=False)


def _get(row: sqlite3.Row, key: str, default: Any = None) -> Any:
    """A column of a row, or `default` where an older database doesn't have that column."""
    try:
        value = row[key]
    except (IndexError, KeyError):
        return default
    return default if value is None else value


def _is_address(text: str) -> bool:
    try:
        ipaddress.ip_network(text.strip(), strict=False)
        return True
    except ValueError:
        return False


def _word(value: Any) -> str | None:
    """A voice key's value as Rust keeps it (vergil's set_toggle): "true" or "false"."""
    return None if value is None else "true" if value else "false"


def _rank(role: Any) -> str | None:
    word = str(role or "").strip().lower()
    return RANK_WORDS.get(word, word) or None


def _read_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def stats_public_key(server: Any) -> str | None:
    """The server's stats key: data/stats-key.json's public_key (one for every server in the folder). Only that: the
    seed beside it is the folder's own secret and is never read out."""
    data = _read_json(Path(server.data_dir).parent / "stats-key.json")
    key = data.get("public_key") if isinstance(data, dict) else None
    return key.strip() if isinstance(key, str) and key.strip() else None


def _install_id(settings: Settings) -> str:
    """records/install-id.json's id (export's: commandline/transfer.py), else one worked out from this folder: the same
    every time, and nothing is written here to keep it."""
    data = _read_json(settings.records / "install-id.json")
    if isinstance(data, dict) and isinstance(data.get("id"), str) and data["id"]:
        return str(data["id"])
    return str(uuid.uuid5(uuid.NAMESPACE_URL, settings.home.resolve().as_uri()))


def _private(path: Path) -> None:
    """The file holds the Discord bot's token and the stand-in key: the host's alone, as discord.toml is."""
    if os.name != "nt" and path.exists():
        os.chmod(path, 0o600)


def _open_source(path: Path | None, work: Path, say: Callable[[str], None]) -> sqlite3.Connection | None:
    """Huragok's database, read only. While Huragok has it open (its -wal is there): one snapshot of it where it is,
    whatever Huragok writes meanwhile (one read transaction in WAL mode), as the window's readers do. While nothing
    has it open, it's whole in its one file, and a copy of that is read: a reader would leave a -wal and a -shm beside
    it, which a read-only one can't take away again. One that won't open read-only is read from a copy too."""
    if path is None:
        say("the database: none ([settings] database = \"\" keeps it in memory), so no players or records")
        return None
    if not path.is_file():
        say(f"the database: {path} isn't there yet, so no players or records")
        return None
    wal = path.with_name(path.name + "-wal")
    if wal.is_file():
        try:
            db = sqlite3.connect(f"file:{pathname2url(str(path))}?mode=ro", uri=True, timeout=30, isolation_level=None)
            try:
                db.execute("BEGIN")
                db.execute("SELECT count(*) FROM sqlite_master").fetchone()
            except sqlite3.Error:
                db.close()
                raise
            say(f"the database: {path}, read only where it is (one snapshot: Huragok has it open)")
            db.row_factory = sqlite3.Row
            return db
        except sqlite3.Error as error:
            say(f"the database can't be opened read-only where it is ({error}): reading a copy of it")
    else:
        say(f"the database: {path}, a copy of it (nothing has it open)")
    copy = work / "source.sqlite3"
    shutil.copy2(path, copy)
    if wal.is_file():
        shutil.copy2(wal, copy.with_name(copy.name + "-wal"))
    db = sqlite3.connect(str(copy), isolation_level=None)
    db.execute("BEGIN")
    db.row_factory = sqlite3.Row
    return db


# The export ---------------------------------------------------------------------------------------------------------

def export(settings: Settings, target: Path, *, now: float | None = None,
           say: Callable[[str], None] | None = None) -> Exported:
    """This install's records as a new database at `target`, made whole beside it and renamed into place. Raises
    ExportError (or OSError, sqlite3.Error) when it can't be written; what was at `target` stays as it was."""
    began = time.monotonic()
    now = time.time() if now is None else now
    say = say or log.info
    target = Path(target)
    target.parent.mkdir(parents=True, exist_ok=True)
    partial = target.with_name(f".{target.name}.{os.getpid()}.partial")
    leftovers = [partial, partial.with_name(partial.name + "-journal")]
    for path in leftovers:
        path.unlink(missing_ok=True)
    say(f"writing {target.name} (as {partial.name} until it's whole and checked)")
    try:
        with tempfile.TemporaryDirectory(prefix="huragok-for-rust-") as work_dir:
            work = Path(work_dir)
            source = _open_source(settings.database, work, say)
            try:
                job = _Export(settings, source, partial, now, say, work)
                job.run()
            finally:
                if source is not None:
                    source.close()
        _private(partial)
        # A copy of the last one opened in WAL mode leaves its -wal: read with the new file, it would be its changes
        for stale in (target.with_name(target.name + "-wal"), target.with_name(target.name + "-shm"),
                      target.with_name(target.name + "-journal")):
            stale.unlink(missing_ok=True)
        os.replace(partial, target)
    except BaseException:
        for path in leftovers:
            try:
                path.unlink(missing_ok=True)
            except OSError:
                pass
        raise
    done = job.done
    done.path = target
    done.seconds = time.monotonic() - began
    say(f"written {target} ({target.stat().st_size / 1e6:.1f} MB, {sum(done.rows.values())} rows) in "
        f"{done.seconds:.1f} s")
    return done


class _Export:
    """One export: the steps in order, each said as it's done."""

    def __init__(self, settings: Settings, source: sqlite3.Connection | None, path: Path, now: float,
                 say: Callable[[str], None], work: Path) -> None:
        self.settings = settings
        self.src = source
        self.path = path
        self.now = now
        self.say = say
        self.work = work
        self.done = Exported(path, compressed=_COMPRESS is not None)
        self.dst: sqlite3.Connection
        self.server_ids: dict[str, int] = {}  # a server's name, lower case -> servers.id
        self.gone: dict[int, list[int]] = {}  # servers known only by a name in the records -> [first, last] seen
        self.player_ids: dict[str, int] = {}  # a player ID as Python keeps it (and in lower case) -> players.id
        self.stubs: dict[int, list[int]] = {}  # players known only from what names them -> [first, last]
        self.actions: dict[str, list[tuple[float, str, int, str]]] = {}  # target -> (time, kind, case, evidence)
        self.cases: set[int] = set()
        self.linked: set[int] = set()  # ledger rows a strike, mute or ban was matched to already
        self.rule_ids: dict[str, int] = {}
        self.strike_actions: dict[int, int | None] = {}
        self.tickets: set[int] = set()
        self.reports: dict[str, int] = {}  # a game's id -> game_reports.id
        self.games: dict[str, int] = {}  # a game's id -> games.id (stats.py's own number)
        self.discord_token = ""  # read with discord.toml, kept in secrets
        self.webhooks: dict[str, str] = {}  # where discord.toml has it -> a webhook address, kept in secrets
        self.automod = {**AutoMod.defaults, **(settings.parts["automod"].options if "automod" in settings.parts
                                               else {})}

    # Saying and counting

    def note(self, text: str) -> None:
        self.done.notes.append(text)
        self.say(f"note: {text}")

    def gap(self, text: str) -> None:
        self.done.gaps.append(text)
        self.say(f"gap: {text}")

    def rows(self, sql: str, params: Iterable[Any] = ()) -> list[sqlite3.Row]:
        """Rows of this install's database; none when there's no database, or the table isn't there (a part that
        never started)."""
        if self.src is None:
            return []
        try:
            return self.src.execute(sql, tuple(params)).fetchall()
        except sqlite3.OperationalError as error:
            if "no such table" in str(error):
                return []
            raise

    def insert(self, table: str, values: dict[str, Any], *, ignore: bool = False) -> int:
        """A row; its rowid (the new id), or 0 when `ignore` left it out (one like it is there already)."""
        columns = ", ".join(values)
        marks = ", ".join("?" for _ in values)
        verb = "INSERT OR IGNORE" if ignore else "INSERT"
        cursor = self.dst.execute(f"{verb} INTO {table} ({columns}) VALUES ({marks})", list(values.values()))
        return int(cursor.lastrowid or 0) if cursor.rowcount else 0

    def run(self) -> None:
        self.dst = sqlite3.connect(str(self.path), isolation_level=None)
        try:
            # The schema and every row in one transaction: a failure leaves nothing but the partial file, removed
            self.dst.executescript("BEGIN;\n" + schema_sql())
            for step in (self.meta, self.servers, self.players, self.ledger, self.word_rules, self.strikes, self.mutes,
                         self.standing, self.ranks, self.command_ranks, self.player_records, self.ballots,
                         self.voice_toggles, self.interval_messages, self.banned_names, self.names_allowed,
                         self.settings_rows, self.discord, self.secrets, self.server_records, self.program_releases,
                         self.warnings_dismissed, self.stats, self.discord_tables, self.finish):
                step()
            self.dst.execute("COMMIT")
        except BaseException:
            if self.dst.in_transaction:
                self.dst.execute("ROLLBACK")
            raise
        finally:
            self.dst.close()

    # Huragok --------------------------------------------------------------------------------------------------------

    def meta(self) -> None:
        values = {
            "schema_version": str(SCHEMA_VERSION),
            # Schema 1 is still a draft until the first Rust release: the Rust Huragok takes over only a copy made for
            # its own schema, byte for byte (a copy from an older draft is written again first)
            "schema_sha256": hashlib.sha256(schema_sql().encode("utf-8")).hexdigest(),
            "install_id": _install_id(self.settings),
            "made": str(int(self.now)),
            "made_by": f"Huragok {__version__} (the Python exporter, updates/rustdb.py)",
            "exported_from": str(self.settings.home),
            # Which game reports are Python's, and what they are (_raw_reports below fills in their ids), and how its
            # blobs are packed
            "python_game_reports": json.dumps({"first": None, "last": None, "what": "none came over"}),
            "python_zstd": "compressed" if _COMPRESS is not None else "raw blocks (no zstd module in this Python)",
        }
        for key, value in values.items():
            self.insert("meta", {"key": key, "value": value})
        self.say(f"meta: schema version {SCHEMA_VERSION}, install {values['install_id']}")

    def servers(self) -> None:
        """Each server Huragok looks after, known by its folder's stats key (and its slug, where one folder holds
        several); one with no key yet by its folder. Two folders with one key (a folder copied by hand): the later
        is held, known by its folder alone (05)."""
        folders: dict[str, Path] = {}  # a stats key -> the folder that has it first
        taken: set[tuple[str, str]] = set()
        keyed = 0
        for server in self.settings.servers:
            key = stats_public_key(server)
            folder = Path(server.folder).resolve()
            if key is not None and (folders.setdefault(key, folder) != folder or (key, server.slug) in taken):
                self.note(f"{server.name}: its folder has the same stats key as {folders[key].name}'s (a folder copied "
                          "by hand?): it's known by its folder until it has a key of its own")
                key = None
            if key is not None:
                taken.add((key, server.slug))
                keyed += 1
            number = self.insert("servers", {"stats_key": key, "slug": server.slug, "folder": str(server.folder),
                                             "name": server.name, "added": self._added(server)})
            self.server_ids[server.name.lower()] = number
        count = len(self.settings.servers)
        self.say(f"servers: {count} ({keyed} known by their stats key, {count - keyed} by their folder until a server "
                 "makes one)")

    def _added(self, server: Any) -> int:
        """When the server was first known: its memory's oldest line, or when it made its stats key."""
        found: list[float] = []
        record = _read_json(self.settings.record_file(server.slug))
        if isinstance(record, dict):
            found += [float(h[0]) for h in record.get("history") or [] if isinstance(h, list) and h
                      and isinstance(h[0], (int, float))]
            if isinstance(record.get("last_start"), (int, float)):
                found.append(float(record["last_start"]))
        key_file = Path(server.data_dir).parent / "stats-key.json"
        if key_file.is_file():
            found.append(mtime(key_file))
        return int(min(found)) if found else int(self.now)

    def server(self, name: Any, when: Any = None) -> int | None:
        """servers.id for a name in the records. One no server has now (taken away, or renamed before 0.7.0 followed
        renames) is a server of its own, marked gone."""
        text = str(name or "").strip()
        if not text:
            return None
        at = _when(when) or int(self.now)
        number = self.server_ids.get(text.lower())
        if number is not None:
            if number in self.gone:
                seen = self.gone[number]
                seen[0], seen[1] = min(seen[0], at), max(seen[1], at)
            return number
        number = self.insert("servers", {"stats_key": None, "slug": slug(text, "server"), "folder": "", "name": text,
                                         "added": at, "gone": at})
        self.server_ids[text.lower()] = number
        self.gone[number] = [at, at]
        return number

    # Players --------------------------------------------------------------------------------------------------------

    def players(self) -> None:
        for row in self.rows("SELECT * FROM players ORDER BY first_seen, id"):
            player_id = str(row["id"])
            number = self.insert("players", {"player_id": player_id, "first_seen": _when(row["first_seen"]),
                                             "last_seen": _when(row["last_seen"]),
                                             "name": str(_get(row, "last_name", "")),
                                             "visits": int(_get(row, "visits", 0))})
            self.player_ids[player_id] = number
            self.player_ids.setdefault(player_id.lower(), number)
        names = 0
        for row in self.rows("SELECT * FROM player_names"):
            player = self.player(row["id"], row["name"], row["first_seen"])
            name = str(row["name"])
            names += self.dst.execute(
                "INSERT OR IGNORE INTO player_names (player, name, folded, first_seen, last_seen) "
                "VALUES (?, ?, ?, ?, ?)",
                (player, name, str(_get(row, "folded", "")) or name.casefold(), _when(row["first_seen"]),
                 _when(row["last_seen"]))).rowcount
        cutoff = self.now - IPS_KEPT
        kept = old = 0
        for row in self.rows("SELECT * FROM player_ips"):
            if float(row["last_seen"]) < cutoff:
                old += 1
                continue
            player = self.player(row["id"], "", row["first_seen"])
            kept += self.dst.execute("INSERT OR IGNORE INTO player_ips (player, ip, first_seen, last_seen) VALUES "
                                     "(?, ?, ?, ?)", (player, str(row["ip"]), _when(row["first_seen"]),
                                                      _when(row["last_seen"]))).rowcount
        self.say(f"players: {len(set(self.player_ids.values()))}, {names} names they went by, {kept} addresses seen in "
                 f"the last 90 days ({old} older left out: 05 keeps them 90 days)")

    def player(self, player_id: Any, name: Any = "", when: Any = None) -> int | None:
        """players.id for a player ID in the records. One never seen joining (listed in commands.toml, banned by ID)
        gets a row of their own: visits 0, seen when the first record names them."""
        text = str(player_id or "").strip()
        if not text:
            return None
        at = _when(when) or int(self.now)
        number = self.player_ids.get(text) or self.player_ids.get(text.lower())
        if number is not None:
            if number in self.stubs:
                seen = self.stubs[number]
                seen[0], seen[1] = min(seen[0], at), max(seen[1], at)
            return number
        stored = text.lower() if is_player_id(text) else text
        number = self.insert("players", {"player_id": stored, "first_seen": at, "last_seen": at,
                                         "name": str(name or ""), "visits": 0})
        self.player_ids[stored] = number
        self.player_ids.setdefault(text, number)
        self.stubs[number] = [at, at]
        return number

    # The ledger -----------------------------------------------------------------------------------------------------

    def ledger(self) -> None:
        """Every action, by its case number (people quote them). A Discord member who acted (by_id `discord:<id>`) is
        kept by their Discord ID (by_member), with the name they had then."""
        everywhere = across(self.settings)
        members = unread = 0
        for row in self.rows("SELECT * FROM actions ORDER BY number"):
            number, at = int(row["number"]), float(row["time"])
            kind = str(row["kind"])
            target = str(_get(row, "target_id", "")).strip()
            player = ip = None
            if target:
                known = target in self.player_ids or target.lower() in self.player_ids
                if not known and not is_player_id(target) and _is_address(target):
                    ip = target
                else:
                    player = self.player(target, _get(row, "target_name", ""), at)
            by_id = str(_get(row, "by_id", "")).strip()
            by_player = self.player(by_id, _get(row, "by", ""), at) if is_player_id(by_id) else None
            by_member = by_id.removeprefix("discord:").strip() or None if by_id.startswith("discord:") else None
            if by_member:
                members += 1
            duration = _seconds(_get(row, "duration"))
            if _get(row, "duration") and duration is None:
                unread += 1
            source, by = str(_get(row, "source", "")), str(_get(row, "by", ""))
            reach = "every" if everywhere and kind in MODERATION and source != "vote" and by_a_person(by) else "one"
            self.insert("actions", {
                "id": number, "time": int(at), "kind": kind, "player": player, "target_ip": ip,
                "server": self.server(_get(row, "server"), at), "on_server": self.server(_get(row, "on_server"), at),
                "reach": reach, "by_player": by_player, "by_name": by, "by_rank": _rank(_get(row, "by_role")),
                "by_member": by_member,
                "source": source, "reason": str(_get(row, "reason", "")), "duration": duration,
                "expires": int(at) + duration if duration and kind in ("mute", "kick", "ban") else None,
                "evidence": _get(row, "evidence"), "dry_run": int(_get(row, "dry_run", 0)),
                "ok": int(_get(row, "ok", 1)),
                "reply": _get(row, "reply"), "picked_as": _get(row, "picked_as")})
            self.cases.add(number)
            if target:
                self.actions.setdefault(target.lower(), []).append((at, kind, number, str(_get(row, "evidence", ""))))
        self.say(f"the ledger: {len(self.cases)} actions, by their case numbers"
                 + (f" ({members} given from Discord, kept by the member's Discord ID)" if members else ""))
        if unread:
            self.note(f"actions: {unread} durations weren't a time Huragok reads: left empty")

    def link(self, target: Any, kinds: Iterable[str], at: float, *, evidence: Any = None,
             before: float = LINK_BEFORE, after: float = LINK_AFTER) -> int | None:
        """The ledger row a strike, a mute or a ban on Huragok's list went with: the same player, a kind it could be,
        written close by (with the same evidence, where there's one), never one matched already. Python kept no
        link between them."""
        kinds = set(kinds)
        found = [(abs(when - at), number, said)
                 for when, kind, number, said in self.actions.get(str(target).lower(), [])
                 if kind in kinds and at - before <= when <= at + after and number not in self.linked]
        if evidence:
            same = [item for item in found if item[2] == str(evidence)]
            found = same or found
        if not found:
            return None
        number = min(found)[1]
        self.linked.add(number)
        return number

    # Word rules -----------------------------------------------------------------------------------------------------

    def word_rules(self) -> None:
        """automod.txt as rules, read with Python's own parse_lenient: each line that reads is a rule in file order, its
        ladder as steps strike for strike (PORTED.md, "For the exporter"). A line that doesn't read keeps its place in
        the count and is a retired rule, so strikes kept under its name keep a rule."""
        path = self.settings.home / str(self.automod["words"])
        try:
            text = read_text(path, RuleError)
        except FileNotFoundError:
            self.note(f"{path.name} isn't there: no word rules")
            text = ""
        except (RuleError, OSError) as error:
            self.note(f"{path.name} can't be read ({error}): no word rules")
            text = ""
        rules, left = parse_lenient(text) if text else ([], [])
        lines = lines_of(in_this_layout(text).text) if text else []
        places: dict[int, int] = {}  # each line that's a rule or doesn't read: its place (an unnamed one's rule<n>)
        for number, line in enumerate(lines, 1):
            if line.strip() and not line.strip().startswith("#"):
                places[number] = len(places) + 1
        names = {rule.name for rule in rules}
        retired: dict[int, tuple[str, list[str]]] = {}
        for item in left:
            line = lines[item.line - 1] if 0 < item.line <= len(lines) else item.text
            if _reads(line, item.line):  # named as a line above it: its strikes were that line's all along
                self.note(f"{path.name} line {item.line} is named as a line above it, so Python ran without it; its "
                          "strikes are that line's")
                continue
            name = _left_name(line)
            if not name or name in names:
                name = f"rule{places.get(item.line, item.line)}"
            while name in names:
                name += "-x"
            names.add(name)
            fields = line.strip().split("|")
            retired[item.line] = (name, [w.strip() for w in fields[0].split(",") if w.strip()])
            self.note(f"{path.name} line {item.line} doesn't read ({item.why}): kept as the retired rule {name}, "
                      "so its strikes keep a rule")
        number = steps = 0
        entries: list[tuple[int, Rule | None]] = sorted([(r.line, r) for r in rules] + [(n, None) for n in retired],
                                                        key=lambda entry: entry[0])
        for line_number, rule in entries:
            number += 1
            if rule is None:
                name, words = retired[line_number]
                self.insert("word_rules", {"id": number, "name": name, "words": "\n".join(words), "report_only": 0,
                                           "match_names": 1, "position": line_number, "retired": int(self.now)})
                self.rule_ids[name] = number
                continue
            self.insert("word_rules", {"id": number, "name": rule.name,
                                       "words": "\n".join([*rule.words, *(f"-{word}" for word in rule.allow)]),
                                       "report_only": int(rule.reports), "match_names": 1, "position": rule.line})
            self.rule_ids[rule.name] = number
            for step, does, duration, kick in rule_steps(rule):
                self.insert("word_rule_steps", {"rule": number, "step": step, "does": does, "duration": duration,
                                                "kick": kick})
                steps += 1
        self.say(f"word rules: {len(rules)} from {path.name} with {steps} steps, {len(retired)} lines that don't read "
                 "kept as retired rules")

    def _retired_rule(self, name: str) -> int:
        """A rule for strikes kept under a name the word list has no more (a line taken off or renamed): retired, no
        words and no steps, so the strike keeps its history and a pardon of that name still finds it."""
        position = int(self.dst.execute("SELECT COALESCE(MAX(position), 0) FROM word_rules").fetchone()[0]) + 1
        number = self.insert("word_rules", {"name": name, "words": "", "report_only": 0, "match_names": 1,
                                            "position": position, "retired": int(self.now)})
        self.rule_ids[name] = number
        return number

    def strikes(self) -> None:
        """Each strike on the rule its name (or rule<n>) names now. `step` is the strike's number on that rule as it
        was given (the strikes before it that still counted, plus one), which Python worked out and never kept."""
        forget = float(self.automod.get("forget_after_days") or 0) * DAY
        rows = self.rows("SELECT * FROM automod_strikes ORDER BY time, number")
        before: dict[tuple[str, str, int], list[sqlite3.Row]] = {}
        new_rules = set()
        unknown = 0
        for row in rows:
            at = float(row["time"])
            player_id, grp = str(row["player_id"]), str(_get(row, "grp", "") or _get(row, "rule", ""))
            dry = int(_get(row, "dry_run", 0))
            earlier = before.setdefault((player_id.lower(), grp, dry), [])
            counted = sum(1 for e in earlier if (_get(e, "pardoned") is None or float(e["pardoned"]) > at)
                          and (not forget or float(e["time"]) >= at - forget))
            earlier.append(row)
            rule = self.rule_ids.get(grp)
            if rule is None:
                rule = self._retired_rule(grp)
                new_rules.add(grp)
            action = self.link(player_id, ("mute", "kick", "ban", "warn"), at, evidence=_get(row, "evidence"))
            self.strike_actions[int(row["number"])] = action
            does, duration, kick = self._strike_did(row, rule, counted + 1)
            if does is None:
                unknown += 1
            self.insert("strikes", {
                "id": int(row["number"]), "time": int(at), "server": self.server(_get(row, "server"), at),
                "player": self.player(player_id, _get(row, "player_name", ""), at), "rule": rule, "step": counted + 1,
                "source": str(_get(row, "source", "")), "evidence": _get(row, "evidence"),
                "by_name": str(_get(row, "by", "")), "action": action, "expires": _when(_get(row, "expires")),
                "dry_run": dry, "pardoned": _when(_get(row, "pardoned")), "pardoned_by": _get(row, "pardoned_by"),
                "does": does, "duration": duration, "kick": kick, "ok": 1 if int(_get(row, "ok", 1)) else 0})
        linked = sum(1 for action in self.strike_actions.values() if action is not None)
        gone = ", ".join(sorted(new_rules))
        self.say(f"strikes: {len(rows)} ({linked} matched to their ledger row)"
                 + (f"; {len(new_rules)} under names the word list has no more, kept as retired rules: {gone}"
                    if new_rules else ""))
        if unknown:
            self.note(f"strikes: {unknown} say an action Rust's steps don't have: what they did is left empty "
                      "(their ledger row says it, where one was matched)")

    def _strike_did(self, row: sqlite3.Row, rule: int, step: int) -> tuple[str | None, int | None, int | None]:
        """What a strike did as Rust keeps it (vergil's Does::row): Python wrote its step's action, duration and kick
        (the mute's kick first, as a time). A mute after the server's own kick wrote no kick: the rule's own step at
        that strike says so, where it agrees with the row."""
        action = str(_get(row, "action", "")).strip().lower()
        duration = _seconds(_get(row, "duration"))
        kick = _seconds(_get(row, "kick"))
        if action == "ban":
            return "ban", None, None
        if action == "kick":
            return "kick", duration or None, None  # an old list's 0m was the server's plain kick
        if action != "mute":
            return None, None, None
        if kick is not None:
            return "kick_then_mute", duration, kick
        step_row = self.dst.execute("SELECT does, duration, kick FROM word_rule_steps WHERE rule = ? AND step <= ? "
                                    "ORDER BY step DESC LIMIT 1", (rule, step)).fetchone()
        if step_row is not None and step_row[0] == "kick_then_mute" and step_row[1] == duration and step_row[2] is None:
            return "kick_then_mute", duration, None  # the server's own kick, then the mute
        return ("mute", duration, None) if duration is not None else ("mute_for_good", None, None)

    def mutes(self) -> None:
        """Both of Python's mute lists in one (C4): a moderator's !mute that Vergil keeps (automod_mutes), and each
        strike's mute (automod_strikes). A mute waiting for them to be back (after the server's own kick, or given
        while they were away) has no start or end yet: it starts at their next join, and ends its duration after."""
        kept = 0
        for row in self.rows("SELECT * FROM automod_mutes ORDER BY number"):
            at = float(row["time"])
            self.insert("mutes", {
                "player": self.player(row["player_id"], _get(row, "player_name", ""), at),
                "action": self.link(row["player_id"], ("mute",), at, before=30, after=30), "time": int(at),
                "by_name": str(_get(row, "by", "")), "reason": str(_get(row, "reason", "")),
                "duration": _seconds(_get(row, "duration")), "starts": int(at), "ends": _when(_get(row, "expires")),
                "lifted": _when(_get(row, "lifted")), "lifted_by": _get(row, "lifted_by")})
            kept += 1
        struck = 0
        for row in self.rows("SELECT * FROM automod_strikes WHERE action = 'mute' AND dry_run = 0 ORDER BY number"):
            at = float(row["time"])
            waiting = bool(_get(row, "waiting", 0))
            lifted, lifted_by = _get(row, "lifted"), _get(row, "lifted_by")
            pardoned = _get(row, "pardoned")
            if pardoned is not None and (lifted is None or float(pardoned) < float(lifted)):
                lifted, lifted_by = pardoned, _get(row, "pardoned_by")
            self.insert("mutes", {
                "player": self.player(row["player_id"], _get(row, "player_name", ""), at),
                "action": self.strike_actions.get(int(row["number"])), "time": int(at),
                "by_name": str(_get(row, "by", "")),
                "reason": str(_get(row, "grp", "")), "duration": _seconds(_get(row, "duration")),
                "starts": None if waiting else int(at) + (_seconds(_get(row, "kick")) or 0),
                "ends": None if waiting else _when(_get(row, "expires")),
                "lifted": _when(lifted), "lifted_by": lifted_by})
            struck += 1
        self.say(f"mutes: {kept} moderators' mutes Vergil kept and {struck} strikes' mutes, in one table")

    def standing(self) -> None:
        """Huragok's own list of what's on every server's: its bans (one with a time is a kick: a ban is for good), the
        admins it made, and the plain kicks it passes around the servers."""
        counts: dict[str, int] = {}
        for row in self.rows("SELECT * FROM commands_every_server ORDER BY number"):
            at, target = float(row["time"]), str(row["target"] or "").strip()
            kind = str(row["kind"])
            if not target:
                continue
            expires = _when(_get(row, "expires"))
            if kind == "ban" and expires is not None:
                kind = "kick"
            if kind not in ("ban", "admin", "kick", "immune"):
                self.note(f"Huragok's list: a '{kind}' entry isn't something Rust keeps there: left out")
                continue
            player = ip = None
            if not is_player_id(target) and target not in self.player_ids and _is_address(target):
                ip = target
            else:
                player = self.player(target, _get(row, "name", ""), at)
            action = self.link(target, ("ban",), at, before=120, after=120) if kind in ("ban", "kick") else None
            self.insert("standing", {"kind": kind, "player": player, "ip": ip, "action": action, "since": int(at),
                                     "expires": expires, "lifted": _when(_get(row, "lifted")),
                                     "lifted_by": _get(row, "lifted_by")})
            counts[kind] = counts.get(kind, 0) + 1
        for row in self.rows("SELECT * FROM commands_kicks ORDER BY number"):
            at = float(row["time"])
            self.insert("standing", {"kind": "kick", "player": self.player(row["target"], _get(row, "name", ""), at),
                                     "action": self.link(row["target"], ("kick",), at),
                                     "since": int(at), "expires": int(at + float(_get(row, "seconds", 0)))})
            counts["kick"] = counts.get("kick", 0) + 1
        self.say("Huragok's own list: " + (", ".join(f"{n} {kind}" for kind, n in sorted(counts.items())) or "empty"))

    def ranks(self) -> None:
        """One rank a player, the highest: faculty, moderators and members from commands.toml (a member on probation
        a probationary moderator, from the database), admins from each server's dedicated.toml and the ones Huragok
        made. commands.toml's note beside an ID (who they are) goes with their rank (ranks.note)."""
        members = self.settings.permissions.members
        notes = _listed_notes(self.settings.home / "commands.toml")
        probation = {str(row["target"]).lower(): row for row in self.rows("SELECT * FROM commands_probation")}
        listed_at = int(mtime(self.settings.home / "commands.toml") or self.now)
        admins: dict[str, int] = {}
        for server in self.settings.servers:
            for admin in server.admins:
                admins.setdefault(str(admin).lower(), int(mtime(server.config_path) or self.now))
        for row in self.rows("SELECT * FROM commands_every_server WHERE kind = 'admin' AND lifted IS NULL"):
            admins.setdefault(str(row["target"]).lower(), int(float(row["time"])))
        done: dict[str, str] = {}
        for rank, players in (("faculty", members.get("faculty", set())), ("admin", set(admins)),
                              ("moderator", members.get("moderator", set())), ("member", members.get("member", set()))):
            for player_id in sorted(str(p).lower() for p in players):
                if player_id in done:
                    continue
                on_probation = rank == "member" and player_id in probation
                row = probation.get(player_id) if on_probation else None
                at = int(float(row["time"])) if row is not None else admins.get(player_id, listed_at)
                self.insert("ranks", {"player": self.player(player_id, "", at),
                                      "rank": "probationary" if on_probation else rank,
                                      "by_name": _get(row, "by") if row is not None else None, "time": at,
                                      "note": notes.get(player_id) or None})
                done[player_id] = rank
                if rank == "admin":  # an admin is on every server's list too (vergil's set_rank): Huragok's own
                    self._admin_listed(player_id, at)
        counts: dict[str, int] = {}
        for rank in done.values():
            counts[rank] = counts.get(rank, 0) + 1
        dropped = [p for p in probation if done.get(p) != "member"]
        self.say("ranks: " + (", ".join(f"{n} {rank}" for rank, n in sorted(counts.items())) or "none") +
                 (f" ({sum(1 for p in probation if done.get(p) == 'member')} of the members on probation)"
                  if probation else ""))
        if dropped:
            self.note(f"ranks: {len(dropped)} on probation who aren't listed as members any more: not probationary")
        noted = sum(1 for player, text in notes.items() if text and player in done)
        if noted:
            self.say(f"ranks: commands.toml's notes beside {noted} listed IDs kept with their ranks")

    def _admin_listed(self, player_id: str, at: int) -> None:
        player = self.player(player_id, "", at)
        if not self.dst.execute("SELECT 1 FROM standing WHERE kind = 'admin' AND player = ? AND lifted IS NULL",
                                (player,)).fetchone():
            self.insert("standing", {"kind": "admin", "player": player, "since": at})

    def command_ranks(self) -> None:
        """The commands commands.toml lists, each at its rank (every one listed: the host's choice), and [off]."""
        permissions = self.settings.permissions
        for command, role in sorted(permissions.roles.items()):
            self.insert("command_ranks", {"command": command, "rank": _rank(role)})
        for command in sorted(permissions.off):
            self.dst.execute("INSERT OR REPLACE INTO command_ranks (command, rank) VALUES (?, 'off')", (command,))
        self.say(f"command ranks: {len(permissions.roles)} listed in commands.toml, {len(permissions.off)} off")

    def player_records(self) -> None:
        """Notes, flags, chat (the last 30 days), notices, !novote, and probationary moderators' requests."""
        count: dict[str, int] = {}

        def add(table: str, values: dict[str, Any]) -> None:
            self.insert(table, values)
            count[table] = count.get(table, 0) + 1

        for row in self.rows("SELECT * FROM player_notes ORDER BY number"):
            add("notes", {"id": int(row["number"]), "player": self.player(row["player_id"], "", row["time"]),
                          "text": str(row["text"]), "by_name": str(_get(row, "by", "")), "by_id": _get(row, "by_id"),
                          "time": int(float(row["time"])), "expires": _when(_get(row, "expires"))})
        for row in self.rows("SELECT * FROM player_flags"):
            add("flags", {"player": self.player(row["player_id"], "", row["time"]), "flag": str(row["flag"]),
                          "why": _get(row, "why"), "by_name": str(_get(row, "by", "")), "by_id": _get(row, "by_id"),
                          "time": int(float(row["time"]))})
        for row in self.rows("SELECT * FROM commands_chat WHERE time >= ? ORDER BY number", (self.now - CHAT_KEPT,)):
            at = float(row["time"])
            add("chat", {"time": int(at), "server": self.server(_get(row, "server"), at),
                         "player": self.player(row["player_id"], _get(row, "name", ""), at),
                         "name": str(_get(row, "name", "")), "channel": str(_get(row, "channel", "")),
                         "text": str(row["text"])})
        for row in self.rows("SELECT * FROM commands_notices ORDER BY number"):
            delivered = _when(_get(row, "delivered"))
            if delivered is not None and delivered < self.now - NOTICES_KEPT:
                continue
            add("notices", {"id": int(row["number"]), "time": int(float(row["time"])),
                            "player": self.player(row["target"], "", row["time"]), "text": str(row["text"]),
                            "delivered": delivered})
        for row in self.rows("SELECT * FROM commands_no_votes ORDER BY number"):
            at = float(row["time"])
            add("no_votes", {"id": int(row["number"]), "player": self.player(row["target"], _get(row, "name", ""), at),
                             "by_name": str(_get(row, "by", "")), "by_rank": _rank(_get(row, "by_role")),
                             "reason": _get(row, "reason"), "server": self.server(_get(row, "server"), at),
                             "since": int(at), "until": _when(_get(row, "until")), "lifted": _when(_get(row, "lifted")),
                             "lifted_by": _get(row, "lifted_by")})
        for row in self.rows("SELECT * FROM commands_requests ORDER BY number"):
            at = float(row["time"])
            status = str(_get(row, "status", ""))
            waiting = status == "open"  # Rust's word for a request nobody has decided yet
            decided = _when(_get(row, "decided"))
            add("requests", {
                "id": int(row["number"]), "slot": _get(row, "slot") if waiting else None, "time": int(at),
                "server": self.server(_get(row, "server"), at),
                "by_player": self.player(row["by_id"], _get(row, "by_name", ""), at) if is_player_id(str(row["by_id"]))
                else None,
                "by_name": str(_get(row, "by_name", "") or _get(row, "by_id", "")), "command": str(row["command"]),
                "target": self.player(row["target"], _get(row, "target_name", ""), at),
                "target_name": _get(row, "target_name"), "words": _get(row, "words"),
                "status": "waiting" if waiting else status, "decided": decided, "decided_by": _get(row, "decided_by"),
                "done": None if waiting else decided,
                "why": _get(row, "why"), "outcome": _get(row, "outcome"), "told": int(_get(row, "told", 0)),
                # Only an admin confirms one that bans (Python's needs, a role: always "admin" when there's one)
                "needs": "admin" if str(_get(row, "needs", "")).strip() else None,
                "ran": _get(row, "done") or None})  # Python's done: what ran when it was confirmed, as typed
        self.say("players' records: " + (", ".join(f"{n} {table}" for table, n in count.items()) or "none") +
                 " (chat from the last 30 days)")

    def ballots(self) -> None:
        kept = 0
        for row in self.rows("SELECT * FROM ballots WHERE time >= ? ORDER BY time", (self.now - BALLOTS_KEPT,)):
            at = float(row["time"])
            server = self.server(row["server"], at)
            if server is None:  # a ballot always has its server: one without says nothing about a server
                continue
            self.insert("ballots", {"time": int(at), "server": server,
                                    "playlist": _get(row, "playlist"), "picked": _get(row, "picked"),
                                    "plays": _get(row, "plays")})
            kept += 1
        self.say(f"ballots: {kept} picks from the last 90 days")

    def voice_toggles(self) -> None:
        """A timed !togglevoice still running: what to put back, and when (B2), the values as Rust writes them (true or
        false); and each key the toggles put in a server's own block, with whether the block set it itself before
        (commands_toggled -> voice_toggled)."""
        kept = 0
        for row in self.rows("SELECT * FROM commands_timed_settings"):
            at = float(row["time"])
            server = self.server(row["server"], at)
            until = _when(row["until"])
            if server is None or until is None:
                continue
            self.insert("voice_toggles", {"server": server, "key": str(row["key"]),
                                          "value": _word(row["value"]), "before": _word(row["before"]),
                                          "had_own": int(row["had_own"]), "until": until,
                                          "by_name": _get(row, "by"), "time": int(at)})
            kept += 1
        toggled = 0
        for row in self.rows("SELECT * FROM commands_toggled"):
            at = float(row["time"])
            server = self.server(row["server"], at)
            if server is None:
                continue
            toggled += self.dst.execute("INSERT OR IGNORE INTO voice_toggled (server, key, had_own, time) VALUES "
                                        "(?, ?, ?, ?)", (server, str(row["key"]), int(bool(row["had_own"])),
                                                         int(at))).rowcount
        self.say(f"voice toggles: {kept} running, {toggled} keys the toggles wrote into a server's own block")

    def interval_messages(self) -> None:
        """intervalmessages.txt for every server (server NULL), and each server's own, in their files' order."""
        home = self.settings.home
        files: list[tuple[int | None, Path | None, str]] = [(None, home / MESSAGES_FILE, "every server")]
        files += [(self.server_ids.get(s.name.lower()), own_file(s.folder, home), s.name)
                  for s in self.settings.servers]
        kept = 0
        for server, path, where in files:
            if path is None:
                continue
            try:
                messages, problems = read_messages(path)
            except (MessageError, OSError) as error:
                self.note(f"interval messages ({where}): {path.name} can't be read ({error}): left out")
                continue
            for line in problems:
                self.note(f"interval messages ({where}): {line}: left out, as Python leaves it out")
            for message in messages:
                self.insert("interval_messages", {"server": server, "every": message.seconds, "text": message.text,
                                                  "position": message.line})
                kept += 1
        self.say(f"interval messages: {kept}")

    def banned_names(self) -> None:
        """names.txt: each name (as written; folded as Vergil compares names), with who banned it and why from the
        `# banned <date> by <who>: <note>` line above it. Of two that fold alike, the first."""
        path = self.settings.home / str(self.automod["names"])
        try:
            text = read_text(path, RuleError)
        except FileNotFoundError:
            self.say(f"banned names: {path.name} isn't there")
            return
        except (RuleError, OSError) as error:
            self.note(f"banned names: {path.name} can't be read ({error}): left out")
            return
        written = int(mtime(path) or self.now)
        above: tuple[str, str, str | None] | None = None
        kept = alike = 0
        for line in lines_of(text):
            stripped = line.strip()
            if not stripped:
                above = None
                continue
            if stripped.startswith("#"):
                match = BANNED_NOTE.fullmatch(stripped)
                above = (match[1], match[2].strip(), match[3]) if match else None
                continue
            folded = plain_name(stripped)
            if not folded:
                self.note(f"banned names: '{stripped}' is nothing once matching has taken out what it ignores: "
                          "left out")
                above = None
                continue
            at = written
            if above is not None:
                try:
                    at = int(time.mktime(datetime.strptime(above[0], "%Y-%m-%d").timetuple()))
                except ValueError:
                    pass
            done = self.dst.execute("INSERT OR IGNORE INTO banned_names (name, folded, by_name, time, note) VALUES "
                                    "(?, ?, ?, ?, ?)", (stripped, folded, above[1] if above else None, at,
                                                        (above[2] or None) if above else None)).rowcount
            kept += done
            alike += 1 - done
            above = None
        self.say(f"banned names: {kept}" + (f" ({alike} folding like one above them left out)" if alike else ""))

    def names_allowed(self) -> None:
        kept = 0
        for row in self.rows("SELECT * FROM automod_names_allowed ORDER BY number"):
            rule = self.rule_ids.get(str(_get(row, "rule", "")))
            kept += self.dst.execute("INSERT OR IGNORE INTO names_allowed (folded, name, rule, by_name, time) VALUES "
                                     "(?, ?, ?, ?, ?)", (str(row["plain"]), str(row["name"]), rule, _get(row, "by"),
                                                         int(float(row["time"])))).rowcount
        self.say(f"names the staff allowed: {kept}")

    # Settings and secrets ---------------------------------------------------------------------------------------------

    def settings_rows(self) -> None:
        """settings.toml (and commands.toml's prefix and cooldown): only values that differ from the defaults, only
        the settings Rust keeps (CORE_SETTINGS, PART_SETTINGS, SERVER_SETTINGS), keyed `table.key` as Rust reads them.
        servers_folder is always written, as a whole path: Rust's default is elsewhere, and the servers stay where they
        are."""
        settings = self.settings
        empty = self.work / "defaults"
        empty.mkdir(exist_ok=True)
        (empty / "settings.toml").write_text("", encoding="utf-8")
        defaults = load(empty / "settings.toml")  # the defaults in code, as Huragok reads a settings.toml without them
        written: dict[tuple[str, str], Any] = {}
        if settings.servers_folder is not None:
            written[("", "servers_folder")] = str(settings.servers_folder)
        for key, read in CORE_SETTINGS.items():
            value, default = _plain(read(settings)), _plain(read(defaults))
            if value != default:
                written[("", key)] = value
        for section, (cls, keys) in PART_SETTINGS.items():
            if section not in settings.parts:
                continue
            part, usual = settings.parts[section], defaults.parts[section]
            for switch in ("enabled", "dry_run"):
                if getattr(part, switch) != getattr(usual, switch):
                    written[("", f"{section}.{switch}")] = getattr(part, switch)
            values, plain = {**cls.defaults, **part.options}, dict(cls.defaults)
            for key in keys or tuple(cls.defaults):
                if key in values and _plain(values[key]) != _plain(plain.get(key)):
                    written[("", f"{section}.{key}")] = values[key]
        stats = settings.parts.get("stats")
        if stats is not None and stats.options.get("relay", True) is not True:
            written[("", "stats.relay")] = stats.options.get("relay")
        permissions = settings.permissions
        if permissions.prefix != "!":
            written[("", "commands.prefix")] = permissions.prefix
        if permissions.cooldown != 3.0:
            written[("", "commands.cooldown_seconds")] = permissions.cooldown
        for server in settings.servers:
            block = settings.server_overrides.get(server.name.lower(), {})
            scope = f"server:{self.server_ids[server.name.lower()]}"
            for key in SERVER_SETTINGS:
                if key not in block or (key == "autostart" and block[key] is True):
                    continue
                value = block[key]
                written[(scope, key)] = None if key == "daily_restart" and not value else value
        for (scope, key), value in written.items():
            self.insert("settings", {"scope": scope, "key": key, "value": _json(value), "changed": int(self.now)})
        self.say(f"settings: {len(written)} that differ from the defaults (servers_folder always)")
        self._settings_left_behind()

    def _settings_left_behind(self) -> None:
        """What settings.toml says that Rust won't do, said (02 decided each)."""
        settings = self.settings
        if settings.backend != "process":
            self.note(f"backend = \"{settings.backend}\" isn't carried: Rust starts every server itself (B6)")
        if settings.only:
            self.note("servers = [...] isn't carried: Rust looks after every server in the servers folder")
        if settings.single_folder is not None:
            self.note("server_folder (one server folder elsewhere) isn't carried: Rust finds servers in servers_folder")
        if not settings.follow_renames:
            self.note("follow_renames = false isn't carried: Rust knows a server by its stats key, whatever its name")
        if settings.relay.enabled:
            self.note("[relay] isn't carried: the console relay is dropped (C6)")
        if settings.backend_options.get("stop_servers_on_exit"):
            self.note("[process] stop_servers_on_exit isn't carried: closing Huragok leaves the servers running (A1)")
        if "eventlog" in settings.parts and settings.parts["eventlog"].enabled:
            self.note("[eventlog] isn't carried: events go in the database (E3, E4)")
        if self.automod.get("across_servers") is False:
            self.note("[automod] across_servers = false isn't carried: moderation is every server's (C2)")

    def discord(self) -> None:
        """discord.toml as the bot reads it (config.load: the one reader allowed for it): its settings that differ from
        the defaults (scope `discord`), and its message kinds (discord_kinds). The token and every webhook address
        (each feed's, each message's, the launcher's, [feeds] also) are secrets: they go to secrets, never to
        settings (D1 posts through the bot alone, but an address is as good as a password while it exists)."""
        from ..discordbot import config as discord_config  # the bot's own reader (tests/architecture: let through)

        path = self.settings.home / discord_config.FILE
        if not path.is_file():
            self.say("Discord: no discord.toml")
            self.discord_token = ""
            return
        config = discord_config.load(path)
        self.discord_token = config.token if not config.error else ""
        if config.error:
            self.note(f"Discord: discord.toml can't be read ({config.error}): its settings are left out")
            return
        count = 0
        for key, value in _differences(config.data, discord_config.defaults()):
            top = key.split(".", 1)[0]
            if top in ("token", "token_variable", "messages"):
                continue
            if _is_webhook_key(key):
                self.webhooks.update(_webhooks_of(key, value))
                continue
            value, found = _without_webhooks(value, key)
            self.webhooks.update(found)
            self.insert("settings", {"scope": "discord", "key": key, "value": _json(value), "changed": int(self.now)})
            count += 1
        kinds = 0
        colours = config.data.get("colours") or {}
        for kind, line in (config.data.get("messages") or {}).items():
            if not isinstance(line, dict):
                continue
            if isinstance(line.get("webhook"), str) and line["webhook"].strip():
                self.webhooks[f"messages.{kind}.webhook"] = line["webhook"].strip()
            colour = discord_config.colour_value_of(colours, line.get("colour")) if line.get("colour") else None
            pings = discord_config.pings_of(line.get("ping"))
            remove, stale = line.get("remove_after_minutes"), line.get("stale_after_hours")
            self.insert("discord_kinds", {
                "kind": str(kind), "channel": None if line.get("channel") is None else str(line.get("channel")),
                "colour": None if colour is None else f"#{colour:06X}", "ping": json.dumps(pings) if pings else None,
                "silent": None if line.get("silent") is None else int(bool(line.get("silent"))),
                "post": None if line.get("post") is None else int(bool(line.get("post"))),
                "remove_after": None if remove is None else int(float(remove) * 60),
                "stale_after": None if stale is None else int(float(stale) * 3600),
                "closes_to": None if line.get("closes_to") is None else str(line.get("closes_to")), "part": None,
                "shape": _shape(line.get("as"))})
            kinds += 1
        self.say(f"Discord: {count} settings that differ from the defaults, {kinds} message kinds"
                 + (f", {len(self.webhooks)} webhook addresses (kept as secrets)" if self.webhooks else ""))

    def secrets(self) -> None:
        """The bot's token, its webhook addresses and the stand-in key, each said by name only (a webhook's as
        `discord_webhook:<where discord.toml had it>`)."""
        names = []
        token = self.discord_token
        at = int(mtime(self.settings.home / "discord.toml") or self.now)
        if token:
            self.insert("secrets", {"name": "discord_token", "value": token.encode("utf-8"), "set_at": at})
            names.append("discord_token")
        for where, address in sorted(self.webhooks.items()):
            self.insert("secrets", {"name": f"discord_webhook:{where}", "value": address.encode("utf-8"), "set_at": at})
        if self.webhooks:
            names.append(f"{len(self.webhooks)} discord_webhook:*")
        path = self.settings.records / KEY_FILE
        try:
            key = bytes.fromhex(path.read_text(encoding="ascii").strip())
        except (OSError, ValueError):
            key = b""
        if len(key) >= 16:
            self.insert("secrets", {"name": "standin_key", "value": key, "set_at": int(mtime(path) or self.now)})
            names.append("standin_key")
        self.say(f"secrets: {', '.join(names) or 'none'} (never shown)")

    # The servers' own memory ------------------------------------------------------------------------------------------

    def server_records(self) -> None:
        """records/servers/<slug>.json (what the Superintendent remembers through its own restart), the restarts of the
        last day, and running-servers.json (the processes Huragok started, to pick back up)."""
        states = restarts = 0
        for server in self.settings.servers:
            record = _read_json(self.settings.record_file(server.slug))
            if not isinstance(record, dict):
                continue
            number = self.server_ids[server.name.lower()]
            self.insert("server_state", {
                "server": number, "wanted": int(record.get("wanted") == "running"),
                "faulted": int(bool(record.get("faulted"))), "fault_reason": record.get("fault_reason") or None,
                "retry_at": _when(record.get("retry_at")), "retries": int(record.get("retries") or 0),
                "fail_count": int(record.get("fail_count") or 0), "daily_fired": record.get("daily_last_fired") or None,
                "last_start": _when(record.get("last_start"))})
            states += 1
            history = [h for h in record.get("history") or [] if isinstance(h, list) and len(h) == 3]
            for at in record.get("restart_times") or []:
                if not isinstance(at, (int, float)) or at < self.now - RESTARTS_KEPT:
                    continue
                why = min(((abs(float(h[0]) - at), str(h[2])) for h in history if h[1] == "restart"
                           and isinstance(h[0], (int, float))), default=(0.0, "restart"))[1]
                self.insert("restarts", {"server": number, "time": int(at), "why": why})
                restarts += 1
        processes = 0
        running = _read_json(self.settings.records / "running-servers.json")
        for name, entry in (running.items() if isinstance(running, dict) else []):
            number = self.server_ids.get(str(name).lower())
            try:
                pid, created = int(entry["pid"]), float(entry["create_time"])
            except (TypeError, KeyError, ValueError):
                continue
            if number is None:
                self.note(f"running-servers.json: {name} isn't a server here now: its process is left out")
                continue
            self.insert("server_process", {"server": number, "pid": pid, "create_time": created,
                                           "started": int(created)})
            processes += 1
        self.say(f"the servers' memory: {states} states, {restarts} restarts in the last day, {processes} processes "
                 "Huragok started")

    def program_releases(self) -> None:
        releases, says = known_releases(self.settings), known_says(self.settings)
        for digest, version in sorted(releases.items()):
            self.insert("program_releases", {"sha256": digest, "version": version, "says": says.get(digest)})
        self.say(f"program releases known by their checksum: {len(releases)}")

    def warnings_dismissed(self) -> None:
        from ..core.serverwarnings import DISMISSED

        path = self.settings.records / DISMISSED
        data = _read_json(path)
        at = int(mtime(path) or self.now)
        kept = 0
        for server, dismissed in (data.items() if isinstance(data, dict) else []):
            if not isinstance(dismissed, dict) or not dismissed:
                continue
            number = self.server(server, at)
            if number is None:
                continue
            for rule, fingerprint in dismissed.items():
                self.insert("warnings_dismissed", {"server": number, "rule": str(rule), "fingerprint": str(fingerprint),
                                                   "time": at})
                kept += 1
        self.say(f"warnings dismissed: {kept}")

    # Stats ------------------------------------------------------------------------------------------------------------

    def stats(self) -> None:
        """The stats: every game Python worked out (its stats_* rows, older than its raw reports too: games, their
        players, medals, weapons, versus by month, the service's records), the last 30 days' raw game reports with the
        service's answers, each game's kill feed still kept, the seasons, and each server's relay (statsrelay.py's
        record: its port, the service, a give-up)."""
        self._worked_out()
        self._raw_reports()
        self._kill_feeds()
        seasons = 0
        for row in self.rows("SELECT * FROM stats_seasons ORDER BY number"):
            self.insert("seasons", {"id": int(row["number"]), "name": str(row["name"]),
                                    "started": int(float(row["started"])), "ends": _when(_get(row, "ends")),
                                    "ended": _when(_get(row, "ended")), "started_by": _get(row, "started_by"),
                                    "ended_by": _get(row, "ended_by")})
            seasons += 1
        self.say(f"seasons: {seasons}")
        self._relays()

    def _worked_out(self) -> None:
        """stats.py's rows, by the same numbers (a game's, a player's part): players by players.id, medals and weapons
        by stat_names.id."""
        people = {int(row["number"]): str(row["player_id"]) for row in self.rows("SELECT number, player_id FROM stats_people")}

        def who(number: Any, name: Any = "", when: Any = None) -> int | None:
            player_id = people.get(int(number))
            return self.player(player_id, name, when) if player_id else None

        for row in self.rows("SELECT * FROM stats_games ORDER BY number"):
            at = float(row["ended"])
            self.insert("games", {
                "id": int(row["number"]), "game_id": str(row["game_id"]), "server": self.server(row["server"], at),
                "map": str(row["map"]), "map_title": str(row["map_title"]), "variant": str(row["variant"]),
                "mode": str(row["mode"]), "team_game": int(bool(row["team_game"])), "ranked": int(bool(row["ranked"])),
                "started": int(float(row["started"])), "ended": int(at), "red": _get(row, "red"),
                "blue": _get(row, "blue"), "winner": str(row["winner"]), "players": int(row["players"]),
                "received": int(float(row["received"]))})
            self.games[str(row["game_id"])] = int(row["number"])
        numbers = set(self.games.values())
        parts: set[int] = set()
        left = 0
        for row in self.rows("SELECT * FROM stats_players ORDER BY number"):
            player = who(row["person"], row["name"], row["ended"])
            if int(row["game"]) not in numbers or player is None:
                left += 1
                continue
            result = str(row["result"])
            self.insert("game_players", {
                "id": int(row["number"]), "game": int(row["game"]), "player": player, "name": str(row["name"]),
                "team": _get(row, "team"), "place": int(row["place"]), "score": int(row["score"]),
                "kills": int(row["kills"]), "deaths": int(row["deaths"]), "assists": int(row["assists"]),
                "betrayals": int(row["betrayals"]), "suicides": int(row["suicides"]), "headshots": int(row["headshots"]),
                "best_streak": int(row["best_streak"]), "seconds": int(row["seconds"]), "quit": int(bool(row["quit"])),
                "result": result if result in RESULTS else "none", "ended": int(float(row["ended"]))})
            parts.add(int(row["number"]))
        names: dict[tuple[str, str], int] = {}

        def named(kind: str, name: str) -> int:
            if (kind, name) not in names:
                names[(kind, name)] = self.insert("stat_names", {"kind": kind, "name": name})
            return names[(kind, name)]

        medals = weapons = 0
        for row in self.rows("SELECT * FROM stats_medals ORDER BY part, medal"):
            if int(row["part"]) in parts:
                medals += self.dst.execute("INSERT OR IGNORE INTO game_medals (part, medal, count) VALUES (?, ?, ?)",
                                           (int(row["part"]), named("medal", str(row["medal"])),
                                            int(row["count"]))).rowcount  # WITHOUT ROWID: no lastrowid to count by
        for row in self.rows("SELECT * FROM stats_weapons ORDER BY part, weapon"):
            if int(row["part"]) in parts:
                weapons += self.dst.execute(
                    "INSERT OR IGNORE INTO game_weapons (part, weapon, kills, deaths, headshots, betrayals, suicides) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?)", (int(row["part"]), named("weapon", str(row["weapon"])),
                                                     int(row["kills"]), int(row["deaths"]), int(row["headshots"]),
                                                     int(row["betrayals"]), int(row["suicides"]))).rowcount
        versus = 0
        for row in self.rows("SELECT * FROM stats_versus"):
            player, other = who(row["person"]), who(row["other"])
            if player is None or other is None:
                continue
            versus += self.dst.execute("INSERT OR IGNORE INTO versus (player, other, month, kills, deaths) VALUES "
                                       "(?, ?, ?, ?, ?)", (player, other, int(row["month"]), int(row["kills"]),
                                                           int(row["deaths"]))).rowcount
        official = 0
        for row in self.rows("SELECT * FROM stats_official"):
            player = who(row["person"], row["name"], row["as_of"])
            if player is None:
                continue
            values = {key: _get(row, key) for key in OFFICIAL}
            values.update(player=player, name=str(row["name"]), title=str(_get(row, "title", "")),
                          first_seen=_when(_get(row, "first_seen")), last_seen=_when(_get(row, "last_seen")),
                          as_of=int(float(row["as_of"])))
            official += self.insert("official", values, ignore=True) and 1
        self.say(f"stats: {len(self.games)} games worked out, {len(parts)} players' parts in them, {medals} medal and "
                 f"{weapons} weapon counts, {versus} versus by month, {official} players' records on the service")
        if left:
            self.note(f"stats: {left} players' parts name a game or a player stats.py has no row for: left out")

    def _raw_reports(self) -> None:
        """The last 30 days' raw reports (temp-discord's copies: all Python keeps), with the service's answers; which
        they are (their player IDs are stand-ins) goes in meta.python_game_reports."""
        folder = self.settings.home / TEMP_DISCORD / REPORTS
        oldest = time.strftime("%Y-%m-%d", time.gmtime(self.now - REPORTS_KEPT_DAYS * DAY))
        files = [path for path in (report_files(folder) if folder.is_dir() else [])
                 if (match := DAY_FILE.fullmatch(path.name)) and match["day"] >= oldest]
        games = broken = again = 0
        for path in files:
            for at, server, body, status, answer in _match_reports(path):
                if body is None:
                    broken += 1
                    continue
                game_id = str(body["report"]["game_id"])
                data = json.dumps(body, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
                said = (None if answer is None else
                        zstd(json.dumps(answer, ensure_ascii=False, separators=(",", ":")).encode("utf-8")))
                number = self.insert("game_reports", {"server": self.server(server, at), "game_id": game_id,
                                                      "received": int(at), "report": zstd(data), "status": status,
                                                      "answer": said}, ignore=True)
                if number:
                    self.reports[game_id] = number
                    games += 1
                else:
                    again += 1
        if self.reports:
            what = {"first": min(self.reports.values()), "last": max(self.reports.values()),
                    "what": "the request body the server sent the stats service (/v1/matches), as "
                            "logs/temp-discord/stats-reports kept it: player IDs as stand-ins (P- and 10 letters, made "
                            "with secrets.standin_key), no addresses; answer: the service's, keyed the same way"}
            self.dst.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('python_game_reports', ?)",
                             (json.dumps(what),))
        self.say(f"game reports: {games} from {len(files)} days of stats reports (the last 30)"
                 + (f", {again} sent again" if again else "") + (f", {broken} lines that don't read" if broken else ""))

    def _kill_feeds(self) -> None:
        """Each game's kill feed still kept (14 days), on its game: one whose raw report is gone keeps its feed too."""
        kills = gone = 0
        for row in self.rows("SELECT k.game, k.kills, k.kept FROM stats_kills k"):
            until = int(float(row["kept"]) + KILLS_KEPT)
            if int(row["game"]) not in self.games.values() or until < self.now:
                gone += 1
                continue
            try:
                feed = gzip.decompress(bytes(row["kills"]))
            except (OSError, EOFError, ValueError):
                gone += 1
                continue
            self.insert("game_kills", {"game": int(row["game"]), "kills": zstd(feed), "kept_until": until})
            kills += 1
        self.say(f"kill feeds: {kills}" + (f" ({gone} past their 14 days, or of no game, left out)" if gone else ""))

    def _relays(self) -> None:
        """statsrelay.py's record (records/temp-stats-capture.json): each server's relay port (a server still running
        reports there: the Rust relay listens on it again), the service it reports to, and a give-up made on a game's
        refused report (one 0.6 made on a lookup's 404 is no give-up, as 0.7.0 reads it)."""
        data = _read_json(self.settings.records / STATS_CAPTURE)
        entries = data.get("servers") if isinstance(data, dict) else None
        kept = 0
        for name, entry in (entries.items() if isinstance(entries, dict) else []):
            number = self.server_ids.get(str(name).lower())
            if number is None or not isinstance(entry, dict):
                continue
            upstream = entry.get("upstream")
            upstream = upstream.rstrip("/") if isinstance(upstream, str) and upstream and not relayed(upstream) else None
            port = entry.get("port") if isinstance(entry.get("port"), int) and entry["port"] in RELAY_PORTS else None
            gave_up = bool(entry.get("gave_up")) and not lookup_give_up(entry)
            why = (str(entry["gave_up"]) + (f": {entry['refused']}" if entry.get("refused") else "")) if gave_up else None
            self.insert("stats_relay", {"server": number, "upstream": upstream, "port": port,
                                        "gave_up": int(self.now) if gave_up else None, "why": why})
            kept += 1
        self.say(f"stats relays: {kept}")

    # Discord's records ------------------------------------------------------------------------------------------------

    def discord_tables(self) -> None:
        count: dict[str, int] = {}

        def add(table: str, values: dict[str, Any], *, ignore: bool = False) -> int:
            number = self.insert(table, values, ignore=ignore)
            if number:
                count[table] = count.get(table, 0) + 1
            return number

        for row in self.rows("SELECT * FROM discord_tickets ORDER BY number"):
            state = str(row["state"])
            if state not in TICKET_STATES:
                self.note(f"Discord: ticket {row['number']} is '{state}', not a state Rust has: left out")
                continue
            at = float(row["opened"])
            places = {key: _get(row, key, "") for key in ("open_in", "log_in", "place", "channel", "message", "thread",
                                                          "replacing")}
            add("tickets", {"id": int(row["number"]), "opened": int(at), "touched": int(float(row["touched"])),
                            "kind": str(row["kind"]), "state": state, "owner": _get(row, "owner"),
                            "player": self.player(_get(row, "player_id"), _get(row, "player_name", ""), at),
                            "player_name": _get(row, "player_name") or None,
                            "server": self.server(_get(row, "server"), at), "problem": _get(row, "problem"),
                            "card": _get(row, "card"), "part": PERSONA_PARTS.get(str(_get(row, "persona", ""))),
                            "places": json.dumps(places, ensure_ascii=False)})
            self.tickets.add(int(row["number"]))
        sequence = self.rows("SELECT seq FROM sqlite_sequence WHERE name = 'discord_tickets'")
        if sequence:  # a number is never used twice, even after Start over emptied the table (sqlite_sequence has no
            # key of its own: the row inserting the tickets made is replaced, never added to)
            top = max(int(sequence[0]["seq"]), *self.tickets) if self.tickets else int(sequence[0]["seq"])
            self.dst.execute("DELETE FROM sqlite_sequence WHERE name = 'tickets'")
            self.dst.execute("INSERT INTO sqlite_sequence (name, seq) VALUES ('tickets', ?)", (top,))
        orphans = 0
        for row in self.rows("SELECT * FROM discord_ticket_lines ORDER BY ticket, time"):
            if int(row["ticket"]) not in self.tickets:
                orphans += 1
                continue
            add("ticket_lines", {"ticket": int(row["ticket"]), "time": int(float(row["time"])),
                                 "text": str(row["text"])})
        if orphans:
            self.note(f"Discord: {orphans} ticket lines whose ticket is gone (Start over): left out")

        def ticket(value: Any) -> int | None:
            return int(value) if value is not None and int(value) in self.tickets else None

        for row in self.rows("SELECT * FROM discord_reports ORDER BY number"):
            at = float(row["time"])
            add("reports", {"id": int(row["number"]), "time": int(at), "reporter": str(row["reporter"]),
                            "reporter_name": _get(row, "reporter_name") or None,
                            "player": self.player(row["player_id"], _get(row, "player_name", ""), at),
                            "why": _get(row, "why"), "source": _get(row, "source"),
                            "ticket": ticket(_get(row, "ticket")),
                            "upheld": int(_get(row, "upheld", 0))})
        for row in self.rows("SELECT * FROM discord_appeals ORDER BY number"):
            at = float(row["time"])
            add("appeals", {"id": int(row["number"]), "time": int(at), "member": str(row["member"]),
                            "member_name": _get(row, "member_name") or None,
                            "player": self.player(row["player_id"], _get(row, "player_name", ""), at),
                            "about": _get(row, "about"), "ticket": ticket(_get(row, "ticket")),
                            "outcome": _get(row, "outcome") or None, "decided": _when(_get(row, "decided")),
                            "proved": int(_get(row, "proved", 0)), "again": _when(_get(row, "again"))})
        for row in self.rows("SELECT * FROM discord_appeal_codes"):
            add("appeal_codes", {"player": self.player(row["player_id"], "", row["time"]), "code": str(row["code"]),
                                 "time": int(float(row["time"]))}, ignore=True)
        for row in self.rows("SELECT * FROM discord_links"):
            at = float(row["time"])
            names = {"player": _get(row, "player_name", ""), "member": _get(row, "member_name", ""),
                     "seen": _when(_get(row, "name_seen"))}
            add("links", {"player": self.player(row["player_id"], _get(row, "player_name", ""), at),
                          "member": str(row["member"]), "shown": _get(row, "shown"),
                          "names": json.dumps(names, ensure_ascii=False), "time": int(at), "by_name": _get(row, "by")},
                ignore=True)
        for row in self.rows("SELECT * FROM discord_link_codes WHERE expires >= ?", (self.now,)):
            player = self.player(row["player_id"], _get(row, "player_name", ""), row["time"])
            add("link_codes", {"code": str(row["code"]), "player": player, "expires": int(float(row["expires"]))},
                ignore=True)
        for row in self.rows("SELECT * FROM discord_sides"):
            add("sides", {"player": self.player(row["player_id"], "", row["time"]), "side": str(row["side"]),
                          "forced": int(_get(row, "forced", 0)), "time": int(float(row["time"]))}, ignore=True)
        for row in self.rows("SELECT * FROM discord_alerts ORDER BY last DESC"):
            # Each on its own server, as Python keyed them (its server "": every server, NULL)
            add("subscriptions", {"member": str(row["user_id"]), "kind": str(row["kind"]),
                                  "value": str(_get(row, "value", "")),
                                  "server": self.server(_get(row, "server"), row["last"]),
                                  "last": _when(_get(row, "last"))}, ignore=True)
        for row in self.rows("SELECT * FROM discord_posts"):
            add("discord_posts", {"key": str(row["key"]), "message": _get(row, "message"), "value": _get(row, "value"),
                                  "time": int(float(row["time"]))})
        for row in self.rows("SELECT * FROM discord_tidy"):
            add("tidy", {"channel": str(row["channel"]), "message": str(row["message"]), "due": int(float(row["due"])),
                         "why": _get(row, "why")})
        self.say("Discord's records: " + (", ".join(f"{n} {table}" for table, n in count.items()) or "none"))

    # The end --------------------------------------------------------------------------------------------------------

    def finish(self) -> None:
        """The servers and players known only from the records, given the times they were seen; then the checks Rust
        makes of it, before anything is renamed into place."""
        for number, (first, last) in self.gone.items():
            self.dst.execute("UPDATE servers SET added = ?, gone = ? WHERE id = ?", (first, last, number))
        for number, (first, last) in self.stubs.items():
            self.dst.execute("UPDATE players SET first_seen = ?, last_seen = ? WHERE id = ?", (first, last, number))
        if self.gone:
            names = [row[0] for row in self.dst.execute(
                f"SELECT name FROM servers WHERE id IN ({','.join(str(n) for n in self.gone)}) ORDER BY id")]
            self.note(f"servers known only by a name in the records (taken away, or renamed before Huragok followed "
                      f"renames): {', '.join(names)}: kept as servers that are gone")
        if self.stubs:
            self.say(f"players known only from what names them (never seen joining): {len(self.stubs)}")
        broken = self.dst.execute("PRAGMA foreign_key_check").fetchall()
        if broken:
            first = broken[0]
            raise ExportError(f"the new file's links don't hold ({len(broken)}, the first: {first[0]} row {first[1]} "
                              f"names a missing {first[2]}): nothing was written. This is Huragok's bug: send `report`")
        checked = self.dst.execute("PRAGMA integrity_check").fetchone()[0]
        if checked != "ok":
            raise ExportError(f"the new file doesn't check out ({checked}): nothing was written")
        tables = [row[0] for row in self.dst.execute(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
        self.done.rows = {table: int(self.dst.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0])
                          for table in tables}
        self.say("checked: every link holds (foreign_key_check), integrity ok")


def rule_steps(rule: Rule) -> list[tuple[int, str, int | None, int | None]]:
    """A word list line's ladder as word_rule_steps rows: (step, does, duration, kick). For each strike where the step
    may change (Rule.changes, counted from 0), the step Rule.step_for gives; one that does what the one before does is
    the same run. A rule that only reports has none."""
    if rule.reports:
        return []
    steps: list[tuple[int, str, int | None, int | None]] = []
    for point in rule.changes():
        does = _does(rule.step_for(point))
        if not steps or steps[-1][1:] != does:
            steps.append((point + 1, *does))
    return steps


def _does(step: Step) -> tuple[str, int | None, int | None]:
    """A Python step as Rust's (vergil `Does::row`): does, duration (the mute's, or the kick's), and a kick_then_mute's
    own kick (NULL: the server's own kick)."""
    def seconds(text: str | None) -> int | None:
        return None if text is None else seconds_of(text)

    if step.action == "ban":
        return ("ban", None, None)
    if step.action == "kick":
        return ("kick", seconds(step.duration), None)
    if step.action == "mute" and step.kick is None and not step.plain_kick:
        return ("mute", seconds(step.duration), None) if step.duration is not None else ("mute_for_good", None, None)
    if step.action == "mute":
        return ("kick_then_mute", seconds(step.duration), seconds(step.kick))
    raise ValueError(f"'{step.action}' isn't a step a rule's ladder has")


def _reads(line: str, number: int) -> bool:
    try:
        return parse_line(line, number) is not None
    except RuleError:
        return False


def _left_name(line: str) -> str:
    """The name a line that doesn't read gives itself, where it gives one that could be a name."""
    fields = [part.strip() for part in line.strip().split("|")]
    name = ""
    if len(fields) == 5:
        name = fields[4].lower()
    elif len(fields) == 4 and fields[3] and not is_count(fields[3]):  # the 0.2 layout
        name = fields[3].lower()
    return name if NAME.fullmatch(name) and name != NAME_STRIKE else ""


def _listed_notes(path: Path) -> dict[str, str]:
    """Each listed player ID's note in commands.toml (who they are), read as Huragok reads the file (load_permissions:
    UTF-8 with or without a BOM, or Notepad's UTF-16). core/commandsfile.py's player_notes reads UTF-8 only, so a file
    saved as "Unicode" lost its notes without a word (HURAGOK/design/carry-over.md)."""
    try:
        text = read_text(path, ValueError)
    except (OSError, ValueError):
        return {}
    return {m.group(1).lower(): (m.group("note") or "").strip() for m in (ENTRY.match(line) for line in text.split("\n")) if m}


def _match_reports(path: Path) -> Iterator[tuple[float, str, dict[str, Any] | None, int | None, Any]]:
    """(when, server, the request body, the answer's status, the answer's body) for each game's report in one day's
    copies (a body of None: a line that doesn't read). The rest of the copies (the unlocks) aren't game reports. A path
    with a query string is still a game's (stats.py:319 compared it exactly)."""
    opener: Any = gzip.open if path.suffix == ".gz" else open
    try:
        with opener(path, "rt", encoding="utf-8") as file:
            for line in file:
                if MATCHES not in line and line.strip().endswith("}"):
                    continue  # most lines are the unlocks' lookups: read only what can be a game's report
                try:
                    copy = json.loads(line)
                except ValueError:
                    yield 0.0, "", None, None, None  # cut short as Huragok stopped: the rest are read
                    continue
                request = copy.get("request") if isinstance(copy, dict) else None
                if not isinstance(request, dict) or str(request.get("path") or "").split("?", 1)[0] != MATCHES:
                    continue
                body = (request.get("body") or {}).get("json") if isinstance(request.get("body"), dict) else None
                report = body.get("report") if isinstance(body, dict) else None
                if not isinstance(report, dict) or not str(report.get("game_id") or "").strip():
                    yield 0.0, "", None, None, None
                    continue
                answer = copy.get("answer") if isinstance(copy.get("answer"), dict) else {}
                status = answer.get("status") if isinstance(answer.get("status"), int) else None
                said = (answer.get("body") or {}).get("json") if isinstance(answer.get("body"), dict) else None
                yield float(_when(copy.get("at")) or 0), str(copy.get("server") or ""), body, status, said
    except (OSError, EOFError, ValueError):
        return  # a gzip cut short: what was read stands


def _differences(data: dict[str, Any], defaults: dict[str, Any],
                 path: tuple[str, ...] = ()) -> Iterator[tuple[str, Any]]:
    """discord.toml's settings that differ from the defaults, as `table.key` and its value. A table the defaults
    fill in is gone into; one they leave empty (text, a feed of the host's own) is one value."""
    for key, value in data.items():
        here = (*path, str(key))
        usual = defaults.get(key) if isinstance(defaults, dict) else None
        if isinstance(value, dict) and isinstance(usual, dict) and usual:
            yield from _differences(value, usual, here)
        elif key not in defaults or value != usual:
            yield ".".join(here), value


def _shape(value: Any) -> str | None:
    """A kind's `as` (what it is wherever it's sent), as discord_kinds.shape keeps it: ticket, log or post; anything
    else (the config reader warned of it already) is none."""
    word = str(value or "").strip().lower()
    return word if word in ("ticket", "log", "post") else None


def _is_webhook_key(key: str) -> bool:
    """A discord.toml key that holds webhook addresses: any `webhook` (a feed's, the launcher's), and `also` (the
    addresses copies went to)."""
    last = key.rsplit(".", 1)[-1]
    return "webhook" in last or last == "also"


def _webhooks_of(key: str, value: Any) -> dict[str, str]:
    """The webhook addresses a key holds, each by where it is (`feeds.also.1` for a list's)."""
    if isinstance(value, str):
        return {key: value.strip()} if value.strip() else {}
    if isinstance(value, list):
        found: dict[str, str] = {}
        for number, item in enumerate(value, 1):
            found.update(_webhooks_of(f"{key}.{number}", item))
        return found
    return {}


def _without_webhooks(value: Any, key: str = "") -> tuple[Any, dict[str, str]]:
    """A value without its webhook addresses, and the addresses taken out, each by where it was (they're secrets)."""
    if isinstance(value, dict):
        kept, found = {}, {}
        for name, item in value.items():
            here = f"{key}.{name}" if key else str(name)
            if _is_webhook_key(here):
                found.update(_webhooks_of(here, item))
                continue
            kept[name], inside = _without_webhooks(item, here)
            found.update(inside)
        return kept, found
    if isinstance(value, list):
        items = [_without_webhooks(item, f"{key}.{number}") for number, item in enumerate(value, 1)]
        found = {}
        for _, inside in items:
            found.update(inside)
        return [item for item, _ in items], found
    return value, {}


__all__ = ["Exported", "ExportError", "export", "rule_steps", "schema_sql", "stats_public_key", "zstd", "zstd_frame"]
