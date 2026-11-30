"""settings.toml read again while Huragok runs (core/settings.reload_into, Huragok.reload_settings), and D → E, the
window's import and export (window/screens/transfer.py). Before 0.7.0 every change waited for a restart: the host's
call, 30 November 2026, "seems silly that this isnt how this worked always"."""

from __future__ import annotations

import json
import re
import sqlite3
import zipfile
from contextlib import closing
from pathlib import Path

import pytest

from conftest import free_port, write_root
from testkit.screens import screen, template_root, text_of

from huragok.commandline import firstrun, transfer
from huragok.core import desktop
from huragok.core.settings import load, reload_into
from huragok.core.tomledit import set_table_key, set_top_key
from huragok.huragok import Huragok

PLAYER = "e" * 64


@pytest.fixture(autouse=True)
def no_real_startup(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(desktop, "startup_enabled", lambda: None)


def root_with_settings(tmp_path: Path) -> Path:
    path = write_root(tmp_path / "reclaimer", [("Alpha", free_port())])
    firstrun.write_files(path.parent)
    return path


# What changes, and what waits ----------------------------------------------------------------------------------

def test_a_change_applies_in_place_and_what_only_a_start_takes_waits(tmp_path: Path) -> None:
    path = root_with_settings(tmp_path)
    current = load(path)
    updates, restarts = current.updates, current.restarts  # what the services hold on to
    set_table_key(path, "updates", "beta", True)
    set_table_key(path, "restarts", "warn_seconds", [60, 10])
    set_top_key(path, "backend", "process")
    reloaded = reload_into(current, load(path))
    assert current.updates is updates and updates.beta is True  # the update service sees it: the same object
    assert current.restarts is restarts and restarts.warn_seconds == [60, 10]
    assert current.backend == "attach" and reloaded.waiting[0] == "backend"  # its start's, until the next
    assert "[updates]" in reloaded.applied and "[restarts]" in reloaded.applied
    assert reload_into(current, load(path)).applied == []  # read again unchanged: nothing more


def test_huragok_reads_it_again_and_says_what_waits(tmp_path: Path, run) -> None:
    path = root_with_settings(tmp_path)
    supervisor = Huragok(load(path))
    try:
        assert supervisor.updates.config.beta is False
        set_table_key(path, "updates", "beta", True)
        set_top_key(path, "backend", "process")
        run(supervisor.reload_settings(force=True))
        assert supervisor.updates.config.beta is True  # U asks for betas now, no restart
        supervisor.refresh_problems()
        assert any("when Huragok starts again" in line and "backend" in line for line in supervisor.problems)
        path.write_text(path.read_text(encoding="utf-8") + "\n[updates\n", encoding="utf-8")  # broken
        run(supervisor.reload_settings(force=True))
        assert supervisor.settings.updates.beta is True  # what it had, kept
        assert any("can't be read" in line for line in supervisor.problems)
    finally:
        supervisor.storage.close()


def test_a_parts_section_reaches_it_while_it_runs(tmp_path: Path, run, monkeypatch) -> None:
    path = root_with_settings(tmp_path)
    supervisor = Huragok(load(path))
    try:
        supervisor.start_parts()  # made, not run
        automod = supervisor.runners["automod"]
        config = automod.part.config
        set_table_key(path, "automod", "cooldown_seconds", 42)
        run(supervisor.reload_settings(force=True))
        assert automod.part.config is config and config["cooldown_seconds"] == 42
        monkeypatch.setattr(automod.part, "check_config", lambda: (_ for _ in ()).throw(ValueError("no good")))
        set_table_key(path, "automod", "cooldown_seconds", 7)
        run(supervisor.reload_settings(force=True))
        assert config["cooldown_seconds"] == 42  # a value it can't use: it keeps what it had
        spawned: list[str] = []
        monkeypatch.setattr(supervisor, "spawn", lambda name, factory, restart=True: spawned.append(name))
        assert "eventlog" not in supervisor.runners
        set_table_key(path, "eventlog", "enabled", True)
        run(supervisor.reload_settings(force=True))
        assert "eventlog" in supervisor.runners and spawned == ["eventlog"]  # switched on: started

        async def stopped() -> None:
            return None

        monkeypatch.setattr(supervisor.runners["eventlog"], "stop", stopped)
        set_table_key(path, "eventlog", "enabled", False)
        run(supervisor.reload_settings(force=True))
        assert "eventlog" not in supervisor.runners  # switched off: stopped
    finally:
        supervisor.storage.close()


# D → E: import and export in the window -------------------------------------------------------------------------

def with_a_player(settings_path: Path) -> None:
    database = load(settings_path).database
    assert database is not None
    transfer.bring_up_to_date(database)
    with closing(sqlite3.connect(str(database), isolation_level=None)) as db:
        db.execute("INSERT INTO players (id, first_seen, last_seen, last_name, visits) VALUES (?, 1, 2, 'Echo', 1)",
                   (PLAYER,))


def test_d_picks_what_goes_in_then_exports_it_and_every_pick_goes_off(tmp_path: Path, run) -> None:
    settings_path = template_root(tmp_path)
    with_a_player(settings_path)
    keys = ["E", "ENTER",  # D: Import and export
            "2",  # What gets exported
            "1", "ENTER", "Y",  # the database on
            "2", "ENTER", "Y",  # ranks on
            "ESC",  # back
            "3",  # Export
            "Y",  # write it now
            "x",  # what it said
            "ESC", "ESC"]  # out of Import and export, out of D
    menu, terminal = screen(settings_path, keys)
    run(menu.screen_settings())
    zips = list(settings_path.parent.glob("huragok-export-*.zip"))
    assert len(zips) == 1
    with zipfile.ZipFile(zips[0]) as archive:
        assert {"export.json", "huragok.sqlite3"} <= set(archive.namelist())
        assert json.loads(archive.read("export.json"))["parts"] == ["database", "ranks"]
    assert transfer.picked(load(settings_path)) == ([], False, False)  # all off again
    assert "[export]" not in settings_path.read_text(encoding="utf-8")  # gone: an older Huragok still starts
    assert "Every pick is off again" in " ".join(text_of(terminal).split())


def test_export_says_when_nothing_is_picked(tmp_path: Path, run) -> None:
    settings_path = template_root(tmp_path)
    menu, terminal = screen(settings_path, ["E", "ENTER", "3", "x", "ESC", "ESC"])
    run(menu.screen_settings())
    assert "Nothing's picked yet" in " ".join(text_of(terminal).split())
    assert not list(settings_path.parent.glob("huragok-export-*.zip"))


def test_d_imports_at_the_next_start(tmp_path: Path, run) -> None:
    old = template_root(tmp_path / "old")
    with_a_player(old)
    zip_path = transfer.export(load(old), ["database"], to=tmp_path / "from-old.zip").path
    new = template_root(tmp_path / "new")
    keys = ["E", "ENTER", "1", *str(zip_path), "ENTER",  # Import, and where the zip is
            "Y",  # import it
            "x",  # it's done at the next start
            "ESC", "ESC"]
    menu, terminal = screen(new, keys)
    run(menu.screen_settings())
    text = " ".join(re.sub(r"\x1b\[[0-9;]*m", "", text_of(terminal)).split())  # the listing's colours out
    assert "players 1 added" in text, text[-3000:]  # the look first
    pending = new.parent / "records" / transfer.PENDING_IMPORT
    assert json.loads(pending.read_text(encoding="utf-8"))["zip"] == str(zip_path)
    lines = transfer.import_at_start(load(new))  # what the next start does, before the database is opened
    assert any("Imported from-old.zip" in line for line in lines) and not pending.exists()
    with closing(sqlite3.connect(str(load(new).database))) as db:
        assert db.execute("SELECT last_name FROM players").fetchall() == [("Echo",)]


def test_the_command_line_exports_what_d_picked(tmp_path: Path) -> None:
    from huragok.commandline import cli

    settings_path = template_root(tmp_path)
    with_a_player(settings_path)
    set_table_key(settings_path, "export", "database", True)
    set_table_key(settings_path, "export", "words", True)
    out = tmp_path / "picked.zip"
    assert cli.main(["-c", str(settings_path), "export", "--use-settings", "-o", str(out)]) == 0
    with zipfile.ZipFile(out) as archive:
        assert json.loads(archive.read("export.json"))["parts"] == ["database", "words"]
    assert transfer.picked(load(settings_path)) == ([], False, False)
