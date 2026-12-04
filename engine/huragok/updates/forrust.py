"""`[updates] prepare_for_rust` (HURAGOK/design/09, Stage 1): while it's on, this install keeps a copy of its records in
the Rust Huragok's form, records/for-rust/huragok.db, so the swap to Rust starts from today's records, not last week's.

The copy is written by the Python exporter (rustdb.py), which only reads this install: as Huragok starts (after two
minutes, once the parts have opened the database), then every hour, and within half a minute of the switch being turned
on (settings.toml applies as it's saved). `export --for-rust` writes it once, on demand, Huragok running or not. Off,
nothing is written, and the copy already there stays as it was.

Every step of every export is written to logs/for-rust.log (the swap runs on a machine nobody else can look at: the
host's rule is that such tests log every step), and how the last one went to records/for-rust/last-export.json, which
the window, `check` and `report` read. Neither ever holds a secret: the copy holds the Discord bot's token and the
stand-in key, and is the host's alone (600 on Linux and macOS), as discord.toml is.
"""

from __future__ import annotations

import asyncio
import json
import logging
import sqlite3
import time
import traceback
from pathlib import Path
from typing import Any, Callable

from .. import __version__
from ..core import sysinfo
from ..core.files import write_atomic
from ..core.settings import Settings
from . import rustdb

log = logging.getLogger(__name__)

FOLDER = "for-rust"  # in records/
DATABASE = "huragok.db"  # what the Rust Huragok opens (05: one file, huragok.db)
STATUS = "last-export.json"  # in records/for-rust/: how the last export went
LOG = "for-rust.log"  # in logs/: every step of every export
LOG_ROTATE_BYTES = 2_000_000  # then it's .1 (report takes both)
EVERY_SECONDS = 3600.0  # while it's on
FIRST_SECONDS = 120.0  # after Huragok starts: the parts have opened the database, the servers are picked up
LOOK_SECONDS = 30.0  # how soon the switch being turned on is seen


def target(settings: Settings) -> Path:
    return settings.records / FOLDER / DATABASE


def status_path(settings: Settings) -> Path:
    return settings.records / FOLDER / STATUS


def last_export(settings: Settings) -> dict[str, Any] | None:
    """records/for-rust/last-export.json: when the last export ran, whether it worked, and what it wrote."""
    try:
        data = json.loads(status_path(settings).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None


class StepLog:
    """Each step of an export: appended to logs/for-rust.log with the time, and handed to `echo` (the console, for
    `export --for-rust`) when there's one."""

    def __init__(self, settings: Settings, echo: Callable[[str], None] | None = None, path: Path | None = None) -> None:
        self.path = path or settings.logs / LOG
        self.echo = echo
        try:
            if self.path.stat().st_size > LOG_ROTATE_BYTES:
                self.path.replace(self.path.with_name(self.path.name + ".1"))
        except OSError:
            pass
        self.write(f"---- Huragok {__version__} on {sysinfo.system_line()} ----")

    def write(self, line: str) -> None:
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with self.path.open("a", encoding="utf-8") as file:
                file.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')} {line}\n")
        except OSError:
            pass

    def __call__(self, line: str) -> None:
        self.write(line)
        if self.echo is not None:
            self.echo(line)


def export_now(settings: Settings, *, to: Path | None = None, echo: Callable[[str], None] | None = None,
               now: float | None = None) -> dict[str, Any]:
    """One export, every step logged, its outcome kept in records/for-rust/last-export.json (only for the usual place:
    one written elsewhere with -o says how it went, its steps in a for-rust.log beside it, and changes nothing here).
    Returns that outcome."""
    path = Path(to) if to is not None else target(settings)
    # One written elsewhere (-o: the Rust Huragok's takeover writes its last one into its own data folder) keeps its
    # steps beside it, so it changes nothing in this install's folder
    steps = StepLog(settings, echo, path.with_name(LOG) if to is not None else None)
    began = time.time()
    outcome: dict[str, Any] = {"huragok": __version__, "started": began, "path": str(path)}
    try:
        done = rustdb.export(settings, path, now=now, say=steps)
    except (rustdb.ExportError, sqlite3.Error, OSError) as error:
        outcome.update(ok=False, error=str(error))
        steps(f"FAILED: {error}")
    except Exception as error:  # noqa: BLE001 - Huragok's bug: said with where, for `report`, and Huragok carries on
        outcome.update(ok=False, error=f"{type(error).__name__}: {error}")
        steps(f"FAILED: {type(error).__name__}: {error}")
        for line in traceback.format_exc().splitlines():
            steps.write(f"    {line}")
    else:
        outcome.update(ok=True, rows=done.rows, gaps=done.gaps, notes=done.notes, seconds=round(done.seconds, 1),
                       size=path.stat().st_size, compressed=done.compressed)
        for line in done.gaps:
            log.debug("for Rust, a gap: %s", line)
    outcome["finished"] = time.time()
    if to is None:
        try:
            write_atomic(status_path(settings), json.dumps(outcome, indent=1) + "\n")
        except OSError as error:
            steps(f"couldn't keep how it went in {status_path(settings)}: {error}")
    return outcome


def summary(outcome: dict[str, Any] | None) -> str:
    """How the last export went, in a few words: for the window, `check` and the log."""
    if not outcome:
        return "not written yet"
    at = float(outcome.get("finished") or outcome.get("started") or 0)
    when = time.strftime("%Y-%m-%d %H:%M", time.localtime(at))
    if outcome.get("ok"):
        rows = sum(int(n) for n in (outcome.get("rows") or {}).values())
        return f"written {when} ({rows} rows, {float(outcome.get('size') or 0) / 1e6:.1f} MB)"
    return f"FAILED {when}: {outcome.get('error') or 'see logs/for-rust.log'}"


class ForRust:
    """The job that keeps records/for-rust/huragok.db fresh while prepare_for_rust is on (Huragok runs it)."""

    def __init__(self, settings: Settings) -> None:
        self.settings = settings
        self.writing = False
        self.last: dict[str, Any] | None = last_export(settings)

    @property
    def on(self) -> bool:
        return bool(self.settings.updates.prepare_for_rust)

    async def run(self) -> None:
        was_on = self.on
        due = time.monotonic() + FIRST_SECONDS
        if was_on:
            log.info("prepare_for_rust is on: Huragok's records are written for the Rust Huragok in %s, in %d minutes "
                     "and every hour after (logs/%s)", target(self.settings), FIRST_SECONDS // 60, LOG)
        while True:
            on = self.on
            if on and not was_on:
                log.info("prepare_for_rust is on now: Huragok's records are written for the Rust Huragok in %s, now "
                         "and every hour after (logs/%s)", target(self.settings), LOG)
                due = time.monotonic()
            elif was_on and not on:
                log.info("prepare_for_rust is off now: no more copies for the Rust Huragok (the last one stays in %s)",
                         target(self.settings))
            was_on = on
            if on and time.monotonic() >= due:
                await self.write()
                due = time.monotonic() + EVERY_SECONDS
            await asyncio.sleep(LOOK_SECONDS)

    async def write(self) -> dict[str, Any]:
        self.writing = True
        try:
            outcome = await asyncio.to_thread(export_now, self.settings)
        finally:
            self.writing = False
        self.last = outcome
        if outcome.get("ok"):
            log.info("For the Rust Huragok: %s, in %s s (logs/%s)", summary(outcome), outcome.get("seconds"), LOG)
        else:
            log.error("For the Rust Huragok: the records couldn't be written: %s. The copy from before stays (logs/%s "
                      "says each step)", outcome.get("error"), LOG)
        return outcome

    def status_text(self) -> str:
        """For the window's HURAGOK line while prepare_for_rust is on."""
        if not self.on:
            return ""
        if self.writing:
            return "for Rust: writing the records"
        return f"for Rust: {summary(self.last)}"


__all__ = ["DATABASE", "FOLDER", "ForRust", "LOG", "STATUS", "export_now", "last_export", "status_path", "summary",
           "target"]
