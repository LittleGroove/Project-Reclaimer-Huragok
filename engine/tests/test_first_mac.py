"""What the first real Mac's logs found (29 Nov 2026, Huragok 0.7.0-beta.4, Project Reclaimer 0.10.11, macOS 27.2.1):
each found bug, kept found."""

from __future__ import annotations

import asyncio
import logging
import signal
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from testkit import os_as
from testkit.fleet import build_world, cycle

from huragok.core.serverwarnings import Warnings, load_rules
from huragok.servers import backends as backends_module
from huragok.servers.backends import Managed, ProcessBackend
from huragok.servers.state import Player
from huragok.window import tui


# A copied Windows server folder named Windows' SteamCMD: the warning's text names {server}, and raising it broke ------

def test_a_warning_whose_text_names_the_server_is_raised(tmp_path: Path) -> None:
    """steamcmd-missing's fix says `steam lines "{server}"`: the field collided with set()'s own `server`
    (TypeError), which also skipped the check that holds a server without its game files."""
    warnings = Warnings(load_rules(), tmp_path / "records", None, clock=lambda: 1000.0)
    warnings.sync("SPR LA", "gamefiles", [("steamcmd-missing", "", tmp_path / "dedicated.toml",
                                           {"steamcmd": r"E:\huragok\steamcmd\steamcmd.exe", "server": "SPR LA"})])
    raised = warnings.set("SPR LA", "steamcmd-missing", steamcmd="x", server="SPR LA", launcher="./start.sh")
    assert raised is not None and 'steam lines "SPR LA"' in raised.fix


# Q on a Mac: putting the terminal back was interrupted (EINTR), and the close became a crash -----------------------

class FakeTermios:
    TCSADRAIN, TCSANOW = 1, 0

    class error(Exception):  # noqa: N801 - termios's own name; like termios.error, not an OSError
        pass

    def __init__(self, failures: list[int]) -> None:
        self.failures = list(failures)
        self.calls: list[int] = []

    def tcsetattr(self, fd: int, when: int, saved: object) -> None:
        self.calls.append(when)
        if self.failures:
            raise self.error(self.failures.pop(0), "Interrupted system call")


def _keyboard(monkeypatch: pytest.MonkeyPatch, termios: FakeTermios) -> tui.Keyboard:
    keyboard = tui.Keyboard.__new__(tui.Keyboard)
    keyboard._stop = tui.threading.Event()
    keyboard._thread = None
    keyboard._saved = ["the terminal as it was"]
    monkeypatch.setitem(sys.modules, "termios", termios)
    monkeypatch.setattr(tui, "os", os_as("posix"))
    monkeypatch.setattr(tui.sys, "stdin", SimpleNamespace(fileno=lambda: 0))
    return keyboard


def test_an_interrupted_terminal_put_back_is_tried_again(monkeypatch: pytest.MonkeyPatch) -> None:
    termios = FakeTermios([4, 4])  # EINTR twice, as the Mac did
    keyboard = _keyboard(monkeypatch, termios)
    keyboard.stop()  # never raises
    assert termios.calls == [termios.TCSADRAIN] * 3 and keyboard._saved is None


def test_a_terminal_that_wont_be_put_back_never_ends_huragok_with_an_error(monkeypatch: pytest.MonkeyPatch) -> None:
    termios = FakeTermios([4, 4, 4, 4])
    keyboard = _keyboard(monkeypatch, termios)
    keyboard.stop()
    assert termios.calls == [termios.TCSADRAIN] * 3 + [termios.TCSANOW]  # without waiting for output, last
    termios = FakeTermios([25])  # not a terminal: given up at once
    keyboard = _keyboard(monkeypatch, termios)
    keyboard.stop()
    assert termios.calls == [termios.TCSADRAIN]


# Stopping on Linux and macOS: `dedicated` alone, so it stops its servers itself -----------------------------------

def _posix(monkeypatch: pytest.MonkeyPatch) -> list[tuple[str, int, int]]:
    sent: list[tuple[str, int, int]] = []

    def kill(pid: int, sig: int) -> None:
        sent.append(("kill", pid, sig))

    def killpg(pgid: int, sig: int) -> None:
        sent.append(("killpg", pgid, sig))
        raise ProcessLookupError  # nothing left in the group: the usual case

    monkeypatch.setattr(backends_module, "os", SimpleNamespace(name="posix", kill=kill, killpg=killpg))
    return sent


def test_a_stop_tells_dedicated_alone(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Told as a group, each server died of SIGINT first and `dedicated` said "starting again in 1 s" (0.10.11 on Linux
    and the Mac); told alone it says "asked to stop: stopping every server" (checked on a real 0.10.11 server)."""
    sent = _posix(monkeypatch)
    managed = SimpleNamespace(pid=4242, server=SimpleNamespace(name="Mac Test"))
    assert ProcessBackend._signal_stop(SimpleNamespace(), managed)  # type: ignore[arg-type]
    assert sent == [("kill", 4242, signal.SIGINT)]
    ProcessBackend._end_leftovers(managed)  # type: ignore[arg-type]
    assert sent[-1] == ("killpg", 4242, signal.SIGTERM)


def test_a_process_left_in_the_group_is_told_to_end(monkeypatch: pytest.MonkeyPatch, caplog) -> None:
    sent: list[tuple[int, int]] = []
    monkeypatch.setattr(backends_module, "os", SimpleNamespace(
        name="posix", killpg=lambda pgid, sig: sent.append((pgid, sig))))
    managed = SimpleNamespace(pid=4242, server=SimpleNamespace(name="Mac Test"))
    with caplog.at_level(logging.WARNING):
        ProcessBackend._end_leftovers(managed)  # type: ignore[arg-type]
    assert sent == [(4242, signal.SIGTERM)]
    assert "a process of its own outlived `dedicated`" in caplog.text


def test_windows_leaves_the_group_alone(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(backends_module, "os", SimpleNamespace(name="nt"))
    ProcessBackend._end_leftovers(SimpleNamespace(pid=1))  # type: ignore[arg-type]  # nothing to call: no error


def test_managed_runs_are_still_what_the_stop_takes() -> None:
    assert "pid" in Managed.__dataclass_fields__  # _end_leftovers numbers the group by the run's process


# The last chat line before a stop ----------------------------------------------------------------------------------

def test_the_last_chat_line_goes_before_the_stop(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, run) -> None:
    """On the Mac the stop signal is instant, and "Server is shutting down now." was lost every time players were on."""
    clock, settings, backend, fleet, manager, client, state, seen = build_world(tmp_path, monkeypatch)
    order: list[str] = []
    said = client.command

    async def command(name: str, *args: str, **options):
        await asyncio.sleep(0.05)  # a real console's round trip: the instant stop signal got there first
        order.append(name)
        return await said(name, *args, **options)

    stopped = backend.stop

    async def stop(server, timeout=None):
        order.append("stop")
        await stopped(server, timeout)

    client.command, backend.stop = command, stop  # type: ignore[method-assign]

    async def scenario() -> None:
        fleet.boot()
        await cycle(manager, clock)
        state.connected = True
        await cycle(manager, clock)
        assert manager.phase == "running"
        state.players[1] = Player(1, "Chief", "a" * 64)  # someone on: the line is said
        assert manager.stop(immediate=True).ok
        for _ in range(5):
            await cycle(manager, clock, 1)
        assert "stop" in order and "say" in order[:order.index("stop")]

    run(scenario())


# A run picked up after Huragok started again: how it ended can't be known ---------------------------------------

def test_a_picked_up_run_that_ends_says_why_nothing_more_is_known(tmp_path: Path, monkeypatch, run, caplog) -> None:
    clock, settings, backend, fleet, manager, client, state, seen = build_world(tmp_path, monkeypatch)

    async def scenario() -> None:
        fleet.boot()
        await cycle(manager, clock)
        state.connected = True
        await cycle(manager, clock)
        manager.adopted = True  # as _adopt() leaves it
        backend.up.clear()
        state.connected = False
        await cycle(manager, clock, 3600)
        assert "the server exited on its own after" in caplog.text
        assert "its exit code can't be known: Huragok picked this run up after starting again" in caplog.text

    caplog.set_level(logging.INFO)
    run(scenario())


# `restart test-pr-mac-server`: the folder's name, not the server's -----------------------------------------------

def test_a_server_is_found_by_its_folders_name(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    clock, settings, backend, fleet, manager, client, state, seen = build_world(tmp_path, monkeypatch)
    folder = settings.servers[0].folder.name
    assert fleet.find(folder) is manager and fleet.find(folder.upper()) is manager
    assert settings.server(folder) is settings.servers[0]
    with pytest.raises(KeyError):
        settings.server("no-such-folder")
