"""The process backend against a fake `dedicated`: starting, adopting, clean stops, crashes. Windows and Linux.
And the rest of lifecycle.py: the command backend, the server's command line, the keepalive's hang test."""

from __future__ import annotations

import asyncio
import json
import logging
import os
import subprocess
import sys
import time
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import psutil
import pytest

from conftest import free_port, free_ports, init_files, staff, wait_for, write_root
from testkit import FAKE

from huragok.commandline import common
from huragok.core import winproc
from huragok.core.events import Event, EventBus
from huragok.core.settings import KeepaliveSettings, load
from huragok.huragok import Huragok
from huragok.servers import backends as lifecycle_module
from huragok.servers.backends import CommandBackend, LifecycleError, ProcessBackend
from huragok.servers.keepalive import Keepalive
from huragok.servers.state import ServerState

ONE, TWO = "Alpha Server", "Beta Server"
PYTHON = Path(sys.executable).as_posix()
SLEEPER = f'[process]\ncommand = ["{PYTHON}", "-c", "import time; time.sleep(60)"]\nstop_timeout = 1\n'


def process_root(tmp_path: Path, extra: str = "") -> Path:
    root = tmp_path / "reclaimer"
    ports = free_ports(2)
    python = Path(sys.executable).as_posix()
    body = (f'backend = "process"\n[process]\ncommand = ["{python}", "{FAKE.as_posix()}", "dedicated", "run", '
            f'"--config", "{{config}}"]\nstop_timeout = 5\n[restarts]\nbackoff_seconds = [0.5]\nready_seconds = 30\n'
            f'warn_seconds = [1]\nmax_failures = 2\n' + extra)
    path = write_root(root, [(ONE, ports[0]), (TWO, ports[1])], body, staff(), backend=None)
    for name in (ONE, TWO):
        init_files(root / "SERVERS" / name)
    return path


def reap(*backends: Any) -> None:
    """Collect the processes these backends started once they have ended (a closed Huragok leaves its servers
    running on purpose, so nobody else waits on them; a stopped one's is never asked again)."""
    for backend in backends:
        for managed in backend.managed.values():
            if managed.popen is not None:
                try:
                    managed.popen.wait(10)
                except subprocess.TimeoutExpired:
                    pass


def alive(pid: int | None) -> bool:
    if not pid:
        return False
    try:
        return psutil.Process(pid).status() != psutil.STATUS_ZOMBIE
    except psutil.Error:
        return False


@pytest.mark.slow
def test_two_servers_run_crash_and_are_adopted(tmp_path: Path, run) -> None:
    settings_path = process_root(tmp_path)

    async def scenario() -> None:
        settings = load(settings_path)
        sup = Huragok(settings)
        seen: list[Event] = []
        sup.bus.subscribe("server.*", seen.append)
        task = asyncio.ensure_future(sup.run())
        managers = sup.superintendent.fleet.managers
        try:
            await wait_for(lambda: all(m.phase == "running" for m in managers.values()), 30)
            assert all(sup.superintendent.states[n].connected for n in (ONE, TWO))
            saved = json.loads((settings.records / "running-servers.json").read_text(encoding="utf-8"))
            assert set(saved) == {ONE, TWO}
            pid_one = managers[ONE].pid
            assert alive(pid_one) and alive(managers[TWO].pid)
            console = settings.logs / "console-alpha-server.log"
            await wait_for(lambda: "started (process" in console.read_text(encoding="utf-8"))
            assert any(e.name == "server.started" and e.server == ONE for e in seen)  # from the console line

            # Stop one server from the dashboard's point of view: a clean stop, the other untouched.
            (name, result), = await sup.superintendent.fleet.verb("stop", TWO, immediate=True)
            assert result.ok and name == TWO
            await wait_for(lambda: managers[TWO].phase == "idle", 15)
            assert not alive(saved[TWO]["pid"])
            assert sup.runners["watchdog"].part.summary(TWO) == "stopped"  # how it is now: this read "healthy, RCON 1 ms" for hours
            row = next(row for row in sup.superintendent.fleet.rows() if row["name"] == TWO)
            assert row["rcon_ms"] is None and row["status_age"] is None
            assert "All servers stopped" in (settings.logs / "console-beta-server.log").read_text(encoding="utf-8")
            assert managers[ONE].phase == "running" and alive(pid_one)
            assert managers[TWO].record.wanted == "stopped"

            # The other crashes: backoff, then a new process, without anyone asking.
            (settings.servers[0].folder / "fake_crash").write_text("", encoding="utf-8")
            await wait_for(lambda: managers[ONE].phase in ("backoff", "launch", "booting"), 15)
            assert any(e.name == "server.stopped" and not e["expected"] for e in seen)
            (settings.servers[0].folder / "fake_crash").unlink()
            await wait_for(lambda: managers[ONE].phase == "running" and managers[ONE].pid != pid_one, 30)
            assert managers[ONE].record.fail_count == 1
            pid_one = managers[ONE].pid
        finally:
            sup.stop()  # the window closes: the servers keep running
            await asyncio.wait_for(task, 20)
        assert alive(pid_one)
        first = sup.superintendent.backend

        # A new supervisor picks it up without restarting it, and starts the stopped one only when asked.
        settings = load(settings_path)
        sup = Huragok(settings)
        seen = []
        sup.bus.subscribe("server.*", seen.append)
        task = asyncio.ensure_future(sup.run())
        try:
            await wait_for(lambda: sup.superintendent.fleet.managers[ONE].phase == "running", 20)
            assert sup.superintendent.fleet.managers[ONE].pid == pid_one and any(e.name == "server.adopted" for e in seen)
            # autostart: the one we stopped is wanted again at a fresh start.
            await wait_for(lambda: sup.superintendent.fleet.managers[TWO].phase == "running", 30)
            await wait_for(lambda: all(sup.superintendent.states[n].connected for n in (ONE, TWO)), 20)
            # stop everything: the servers go, then the supervisor itself.
            sup.stop_everything(immediate=True)
            await asyncio.wait_for(task, 30)
        finally:
            if not task.done():
                sup.stop()
                await asyncio.wait_for(task, 20)
        assert not alive(pid_one) and not alive(sup.superintendent.fleet.managers[TWO].pid)
        assert sup.superintendent.fleet.managers[ONE].phase == "idle" and sup.superintendent.fleet.managers[TWO].phase == "idle"
        reap(first)

    run(scenario())


@pytest.mark.slow
def test_a_server_that_wont_start_faults_and_can_be_retried(tmp_path: Path, run) -> None:
    settings_path = process_root(tmp_path)
    settings = load(settings_path)
    (settings.servers[1].folder / "fake_crash_on_start").write_text("", encoding="utf-8")

    async def scenario() -> None:
        sup = Huragok(settings)
        task = asyncio.ensure_future(sup.run())
        try:
            two = sup.superintendent.fleet.managers[TWO]
            await wait_for(lambda: two.phase == "faulted", 30)
            assert two.record.fail_count == 2 and (settings.logs / "faulted-beta-server.txt").exists()
            await wait_for(lambda: sup.superintendent.fleet.managers[ONE].phase == "running", 30)  # the other one is unaffected
            (settings.servers[1].folder / "fake_crash_on_start").unlink()
            (name, result), = await sup.superintendent.fleet.verb("start", TWO)
            assert result.ok
            await wait_for(lambda: two.phase == "running", 30)
            sup.stop_everything(immediate=True)
            await asyncio.wait_for(task, 30)
        finally:
            if not task.done():
                sup.stop()
                await asyncio.wait_for(task, 20)

    run(scenario())


@pytest.mark.slow
def test_stop_from_the_command_line_with_no_supervisor(tmp_path: Path, run, capsys) -> None:
    """`stop` with nothing running finds the servers a closed supervisor left behind and stops them."""
    from huragok.commandline import cli

    settings_path = process_root(tmp_path)

    async def leave_running() -> tuple[int, Any]:
        sup = Huragok(load(settings_path))
        task = asyncio.ensure_future(sup.run())
        await wait_for(lambda: sup.superintendent.fleet.managers[ONE].phase == "running", 30)
        pid = sup.superintendent.fleet.managers[ONE].pid
        sup.stop()
        await asyncio.wait_for(task, 20)
        return pid, sup.superintendent.backend

    pid, backend = run(leave_running())
    assert alive(pid)
    assert cli.main(["-c", str(settings_path), "status"]) == common.NOT_RUNNING
    assert "nobody is watching" in capsys.readouterr().out
    assert cli.main(["-c", str(settings_path), "stop", "--now"]) == 0
    assert "Stopped:" in capsys.readouterr().out
    deadline = time.monotonic() + 10
    while alive(pid) and time.monotonic() < deadline:
        time.sleep(0.2)
    assert not alive(pid)
    reap(backend)


# Stops that go wrong ----------------------------------------------------------------------------------------

def sleeper_backend(tmp_path: Path, names: tuple[str, ...] = ("Alpha",)) -> tuple[ProcessBackend, list[Any]]:
    settings = load(write_root(tmp_path / "root", list(zip(names, free_ports(len(names)))),
                               'backend = "process"\n' + SLEEPER, backend=None))
    backend = ProcessBackend(settings, EventBus(), {s.name: ServerState(s.name) for s in settings.servers})
    return backend, settings.servers


def end(pid: int | None) -> None:
    if pid and alive(pid):
        psutil.Process(pid).kill()


@pytest.mark.skipif(os.name != "nt", reason="the Ctrl+Break helper is Windows's")
def test_a_ctrl_break_helper_that_fails_still_ends_the_process(tmp_path: Path, run, monkeypatch, caplog) -> None:
    """The helper timing out (or failing to run) escaped the stop before the kill: the process kept running, still
    ours, and the manager later took it back as running, the stop undone."""
    backend, (server,) = sleeper_backend(tmp_path)

    def times_out(pid: int, timeout: float = 10.0) -> bool:
        raise subprocess.TimeoutExpired(["python", "-m", "huragok", "_ctrl-break", str(pid)], timeout)

    async def scenario() -> int | None:
        await backend.start(server)
        pid = backend.pid(server)
        monkeypatch.setattr(winproc, "ctrl_break", times_out)
        try:
            await backend.stop(server)
        finally:
            end(pid)
            reap(backend)
        return pid

    with caplog.at_level(logging.WARNING):
        pid = run(scenario())
    assert not alive(pid) and not backend.alive(server)
    assert f"couldn't send Ctrl+Break to process {pid} (TimeoutExpired" in caplog.text


def test_a_process_that_outlives_its_stop_stays_ours_and_the_stop_fails(tmp_path: Path, run, monkeypatch) -> None:
    backend, (server,) = sleeper_backend(tmp_path)

    async def never(managed: Any, timeout: float) -> bool:
        return False

    async def scenario() -> None:
        await backend.start(server)
        pid = backend.pid(server)
        try:
            monkeypatch.setattr(backend, "_signal_stop", lambda managed: False)
            monkeypatch.setattr(backend, "_kill_tree", lambda pid: None)  # as when ending it is refused
            monkeypatch.setattr(backend, "_wait_exit", never)
            with pytest.raises(LifecycleError, match=f"couldn't end process {pid}"):
                await backend.stop(server)
            assert backend.alive(server) and backend.pid(server) == pid  # not forgotten: a start won't run another
            saved = json.loads(backend.state_file.read_text(encoding="utf-8"))
            assert saved[server.name]["pid"] == pid
        finally:
            end(pid)
            reap(backend)

    run(scenario())


# running-servers.json ---------------------------------------------------------------------------------------

def test_a_server_left_out_at_startup_keeps_its_record_and_is_picked_up_again(tmp_path: Path, run) -> None:
    """A dedicated.toml typo left Beta out at this start: adopt() rewrote running-servers.json without it, so once
    the folder was fixed, its still-running server was "started some other way" for good."""
    backend, servers = sleeper_backend(tmp_path, ("Alpha", "Beta"))
    settings = backend.settings
    child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
    try:
        console = settings.logs / "console-beta.log"
        console.parent.mkdir(parents=True, exist_ok=True)
        console.write_text("", encoding="utf-8")
        settings.records.mkdir(parents=True, exist_ok=True)
        entry = {"pid": child.pid, "create_time": psutil.Process(child.pid).create_time(), "console": str(console)}
        backend.state_file.write_text(json.dumps({"Beta": entry}), encoding="utf-8")
        toml = settings.home / "SERVERS" / "Beta" / "dedicated.toml"
        good = toml.read_text(encoding="utf-8")
        toml.write_text("this is = = not toml", encoding="utf-8")
        broken = load(settings.path)
        assert [s.name for s in broken.servers] == ["Alpha"]

        async def scenario() -> None:
            sup = Huragok(broken)
            sup.superintendent.backend.adopt()
            saved = json.loads(sup.superintendent.backend.state_file.read_text(encoding="utf-8"))
            assert saved["Beta"]["pid"] == child.pid  # kept
            toml.write_text(good, encoding="utf-8")
            sup.superintendent.discover()  # found again while running
            beta = sup.settings.server("Beta")
            assert sup.superintendent.backend.alive(beta) and sup.superintendent.backend.pid(beta) == child.pid  # ours again, not external
            sup.storage.close()

        run(scenario())
    finally:
        child.kill()
        child.wait()


def test_a_damaged_running_servers_file_reads_as_empty_and_is_written_whole(tmp_path: Path, caplog) -> None:
    backend, (server,) = sleeper_backend(tmp_path)
    backend.settings.records.mkdir(parents=True, exist_ok=True)
    backend.state_file.write_text('{"Alpha": {"pid": 12', encoding="utf-8")  # killed mid-write, before 0.2.2
    with caplog.at_level(logging.WARNING):
        backend.adopt()
    assert "is damaged, so servers still running from before aren't picked up" in caplog.text
    backend.state_file.write_text('{"Alpha": {"pid": "twelve"}}', encoding="utf-8")
    with caplog.at_level(logging.WARNING):
        backend.adopt()
    assert "the entry for Alpha is damaged" in caplog.text
    backend._save()
    assert json.loads(backend.state_file.read_text(encoding="utf-8")) == {}
    assert [p.name for p in backend.state_file.parent.iterdir()] == ["running-servers.json"]  # no temporary left


# Starting -----------------------------------------------------------------------------------------------------

@pytest.mark.skipif(os.name != "nt", reason="job objects are Windows's")
def test_servers_start_outside_huragoks_job_object_when_windows_allows(tmp_path: Path, run, monkeypatch,
                                                                      caplog) -> None:
    backend, (server,) = sleeper_backend(tmp_path)
    real_popen = subprocess.Popen
    flags: list[int] = []

    def no_breakaway(command: Any, **options: Any) -> Any:
        flags.append(options.get("creationflags", 0))
        if options.get("creationflags", 0) & winproc.CREATE_BREAKAWAY_FROM_JOB:
            raise PermissionError(13, "Access is denied", None, winproc.ERROR_ACCESS_DENIED)
        return real_popen(command, **options)

    monkeypatch.setattr(lifecycle_module.subprocess, "Popen", no_breakaway)

    async def scenario() -> None:
        for _ in range(2):
            await backend.start(server)
            pid = backend.pid(server)
            assert alive(pid)
            end(pid)
            reap(backend)
            backend.managed.pop(server.name)

    with caplog.at_level(logging.WARNING):
        run(scenario())
    breakaway, plain = winproc.creation_flags(breakaway=True), winproc.creation_flags()
    assert flags == [breakaway, plain, plain]  # refused once: the next ones don't ask again
    assert "Windows won't start servers outside Huragok's job object" in caplog.text


# The console log -----------------------------------------------------------------------------------------------

def without_a_process(backend: ProcessBackend, monkeypatch: pytest.MonkeyPatch) -> list[tuple[str, bytes]]:
    """start() as it is, the server's process left out: what the process would have written into is noted (the
    file's path, and what was in it by then)."""
    handed: list[tuple[str, bytes]] = []

    def popen(server: Any, command: list[str], env: dict[str, str], output: Any) -> Any:
        output.flush()
        handed.append((output.name, Path(output.name).read_bytes()))
        return SimpleNamespace(pid=os.getpid(), poll=lambda: None, returncode=None)

    monkeypatch.setattr(backend, "_popen", popen)
    return handed


def rotated(console: Path, number: int) -> Path:
    return console.with_name(f"{console.name}.{number}")


def test_a_console_log_over_5_mb_is_rotated_as_the_server_starts_and_two_old_ones_kept(tmp_path: Path, run,
                                                                                     monkeypatch) -> None:
    """logs/console-<server>.log was never rotated (15 MB a day on a busy server). The server writes straight into it,
    so it's rotated only as the server starts, before the process opens it: over 5 MB it moves to .1, .1 to .2, and
    the oldest goes."""
    backend, (server,) = sleeper_backend(tmp_path)
    handed = without_a_process(backend, monkeypatch)
    console = backend.console_path(server)

    async def start() -> None:
        backend.managed.pop(server.name, None)  # the run before is over
        await backend.start(server)

    console.parent.mkdir(parents=True, exist_ok=True)
    console.write_bytes(b"a small run\n")
    run(start())
    assert not rotated(console, 1).exists() and console.read_bytes().startswith(b"a small run\n")  # added to
    first = console.read_bytes() + b"x" * 5_000_000 + b"\nthe first big run\n"
    console.write_bytes(first)
    run(start())
    assert rotated(console, 1).read_bytes() == first and not rotated(console, 2).exists()
    text = console.read_text(encoding="utf-8")
    assert text.startswith("──── ") and " started by the Superintendent " in text and text.count("\n") == 1
    assert handed[-1] == (str(console), console.read_bytes())  # the process was given the new file, its line first
    second = console.read_bytes() + b"y" * 5_000_000 + b"\nthe second big run\n"
    console.write_bytes(second)
    run(start())
    assert rotated(console, 1).read_bytes() == second and rotated(console, 2).read_bytes() == first
    third = console.read_bytes() + b"z" * 5_000_000 + b"\n"
    console.write_bytes(third)
    run(start())
    assert rotated(console, 1).read_bytes() == third and rotated(console, 2).read_bytes() == second  # two kept
    assert not rotated(console, 3).exists()


def test_a_console_log_that_cant_be_rotated_is_added_to_and_the_server_still_starts(tmp_path: Path, run, monkeypatch,
                                                                                    caplog) -> None:
    """Something holding the file (an editor; on Windows a leftover process of the run before) mustn't stop a start."""
    backend, (server,) = sleeper_backend(tmp_path)
    handed = without_a_process(backend, monkeypatch)
    console = backend.console_path(server)
    console.parent.mkdir(parents=True, exist_ok=True)
    big = b"x" * 5_000_001 + b"\n"
    console.write_bytes(big)

    def refused(source: Path, target: Path) -> None:
        raise PermissionError(13, "The process cannot access the file because it is being used by another process")

    monkeypatch.setattr(lifecycle_module, "replace", refused)
    with caplog.at_level(logging.WARNING):
        run(backend.start(server))
    assert backend.alive(server) and handed and console.read_bytes().startswith(big)
    assert not rotated(console, 1).exists()
    assert f"couldn't rotate {console.name}" in caplog.text


def test_the_last_console_lines_reach_back_past_a_rotation(tmp_path: Path) -> None:
    """The FAULTED note's last 200 lines: a run that failed just after its console log was rotated still shows the
    lines before it, as before rotation."""
    backend, (server,) = sleeper_backend(tmp_path)
    console = backend.console_path(server)
    console.parent.mkdir(parents=True, exist_ok=True)
    rotated(console, 1).write_text("".join(f"old {n}\n" for n in range(300)), encoding="utf-8")
    header = "──── 2026-11-30 12:00:00 UTC · started by the Superintendent · dedicated run ────"
    console.write_text(f"{header}\nit failed\n", encoding="utf-8")
    assert backend.last_console_lines(server, 5) == ["old 297", "old 298", "old 299", header, "it failed"]
    assert backend.last_console_lines(server, 2) == [header, "it failed"]
    rotated(console, 1).unlink()
    assert backend.last_console_lines(server, 5) == [header, "it failed"]


def test_the_server_command_line(tmp_path: Path, monkeypatch) -> None:
    root = tmp_path / "root"
    settings = load(write_root(root, [("Alpha", free_port())], 'backend = "process"\n', backend=None, exe=True))
    backend = ProcessBackend(settings, EventBus(), {"Alpha": ServerState("Alpha")})
    server = settings.servers[0]
    exe = str(server.folder / "project-reclaimer.exe")
    monkeypatch.setattr(lifecycle_module, "_on_windows", lambda: True)
    assert backend.command_for(server) == [exe, "dedicated", "run", "--config", "dedicated.toml"]
    assert backend.problems(server) == []
    monkeypatch.setattr(lifecycle_module, "_on_windows", lambda: False)  # Linux: through wine
    assert backend.command_for(server) == ["wine", exe, "dedicated", "run", "--config", "dedicated.toml"]
    monkeypatch.setattr(lifecycle_module.shutil, "which", lambda name: None)
    assert any("wine is not installed" in p for p in backend.problems(server))
    (server.folder / "project-reclaimer.exe").unlink()
    with pytest.raises(LifecycleError, match="not found: put the server program"):
        backend.command_for(server)
    assert any("project-reclaimer.exe is not in" in p for p in backend.problems(server))
    backend.command_template = ["/nowhere/run-it", "{executable}", "{config}"]
    assert backend.command_for(server) == ["/nowhere/run-it", exe, "dedicated.toml"]
    assert backend.problems(server) == ["[process] command: /nowhere/run-it was not found"]


# The command backend --------------------------------------------------------------------------------------------

def command_backend(tmp_path: Path, **commands: str) -> tuple[CommandBackend, Any, Path]:
    marker = tmp_path / "ran.txt"
    lines = ['backend = "command"', "[command]"]
    for action, code in commands.items():
        lines.append(f"{action} = '''\"{PYTHON}\" -c \"{code}\"'''")
    settings = load(write_root(tmp_path / "root", [("Alpha", free_port())], "\n".join(lines) + "\n", backend=None))
    backend = CommandBackend(settings, EventBus(), {"Alpha": ServerState("Alpha")})
    return backend, settings.servers[0], marker


def note(marker: Path, word: str) -> str:
    return f"open(r'{marker.as_posix()}', 'a').write('{word} ')"


def test_reviving_a_server_without_a_process_to_watch_restarts_it(tmp_path: Path, run) -> None:
    """Seen dead only because RCON and status.json went quiet, it may be hung: a start command does nothing to a
    server still running, so it's restarted, or stopped then started (a stop failing there doesn't stop the start)."""
    marker = tmp_path / "ran.txt"
    backend, server, _ = command_backend(tmp_path / "a", start=note(marker, "start"), stop=note(marker, "stop"),
                                         restart=note(marker, "restart"))
    run(backend.revive(server))
    assert marker.read_text().split() == ["restart"]
    marker.unlink()
    backend, server, _ = command_backend(tmp_path / "b", start=note(marker, "start"),
                                         stop="import sys; sys.exit(1)")
    run(backend.revive(server))
    assert marker.read_text().split() == ["start"]


def test_a_start_command_called_off_is_ended(tmp_path: Path, run) -> None:
    pid_file = tmp_path / "pid.txt"
    backend, server, _ = command_backend(
        tmp_path, start=f"import os, time; open(r'{pid_file.as_posix()}', 'w').write(str(os.getpid())); time.sleep(60)",
        stop="pass")

    async def scenario() -> int:
        task = asyncio.ensure_future(backend.start(server))
        await wait_for(lambda: pid_file.exists() and pid_file.read_text(), 20)
        pid = int(pid_file.read_text())
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        await asyncio.sleep(0.5)  # the ended command is collected
        return pid

    pid = run(scenario())
    deadline = time.monotonic() + 10
    while alive(pid) and time.monotonic() < deadline:
        time.sleep(0.1)
    assert not alive(pid)


# The keepalive ------------------------------------------------------------------------------------------------------

def test_the_keepalive_sees_a_hang_before_the_first_status_file(tmp_path: Path) -> None:
    """A new server's first run, frozen before it wrote status.json: with no file, RCON going quiet counted for
    nothing, so it was never found hung."""
    keepalive = Keepalive(KeepaliveSettings(hang_seconds=60), None, {}, EventBus())  # type: ignore[arg-type]
    state = ServerState("Alpha")
    state.last_rcon_ok = time.monotonic() - 100  # its console answered as it came up, then nothing
    assert keepalive.is_hung(state, up_for=120)
    state.last_rcon_ok = time.monotonic() - 5  # still answering
    assert not keepalive.is_hung(state, up_for=120)
    state.last_rcon_ok = None  # its console never answered this run (unusable): no signal at all, so no restart
    assert not keepalive.is_hung(state, up_for=120)
    state.last_rcon_ok = time.monotonic() - 500  # the run before's
    assert not keepalive.is_hung(state, up_for=120)
    state.status_updated = time.time() - 100  # with the file, as before
    state.last_rcon_ok = time.monotonic() - 100
    assert keepalive.is_hung(state, up_for=120)


def test_a_servers_memory_counts_its_whole_tree_as_task_manager_does() -> None:
    """The V card and [watchdog] memory_mb read the same number: MB of 1,048,576 bytes."""
    rss = sum(p.memory_info().rss for p in [psutil.Process(), *psutil.Process().children(recursive=True)])
    assert lifecycle_module.memory_mb(os.getpid()) == pytest.approx(rss / (1 << 20), rel=0.25)
    assert lifecycle_module.memory_mb(None) is None and lifecycle_module.memory_mb(0) is None


@pytest.mark.slow
def test_servers_stopped_as_huragok_closes_arent_taken_for_crashes(tmp_path: Path, run) -> None:
    """stop_servers_on_exit: the backend stops them one by one as Huragok closes. The fleet went on ticking meanwhile,
    took the first one's clean stop for a crash and started it again, left running once Huragok had gone (audit
    2026-11, 2.2)."""
    from huragok.core.tomledit import set_table_key

    settings_path = process_root(tmp_path)
    set_table_key(settings_path, "process", "stop_servers_on_exit", True)
    seen: list[str] = []

    async def close_with_them() -> tuple[Huragok, dict[str, int | None]]:
        sup = Huragok(load(settings_path))
        sup.bus.subscribe("server.*", lambda event: seen.append(f"{event.name} {event.server}"))
        task = asyncio.ensure_future(sup.run())
        managers = sup.superintendent.fleet.managers
        await wait_for(lambda: all(m.phase == "running" for m in managers.values()), 40)
        backend = sup.superintendent.backend
        original = backend._signal_stop

        def slow(managed: Any) -> Any:  # a real server's clean stop takes a few seconds
            if managed.server.name == TWO:
                time.sleep(3)
            return original(managed)

        backend._signal_stop = slow
        pids = {name: managers[name].pid for name in (ONE, TWO)}
        seen.clear()
        sup.stop()
        await asyncio.wait_for(task, 60)
        return sup, pids

    sup, pids = run(close_with_them())
    assert not any(alive(pid) for pid in pids.values())
    assert not any("crashed" in line or "starting" in line or "started" in line for line in seen), seen
    managers = sup.superintendent.fleet.managers
    assert not any(alive(m.pid) for m in managers.values())


def test_stopping_every_server_goes_on_past_one_that_wont_end(tmp_path: Path, run) -> None:
    """The first process that wouldn't end stopped the loop: the servers after it were left running, and only the
    failing one was named (audit 2026-11, 1.5)."""
    from types import SimpleNamespace

    settings = load(process_root(tmp_path))
    backend = ProcessBackend(settings, EventBus(), {})
    one, two = settings.servers
    backend.managed = {one.name: SimpleNamespace(server=one), two.name: SimpleNamespace(server=two)}
    asked: list[str] = []

    async def stop(server: Any, timeout: float | None = None) -> None:
        asked.append(server.name)
        if server.name == one.name:
            raise LifecycleError("couldn't end process 4242")

    backend.stop = stop  # type: ignore[method-assign]
    with pytest.raises(LifecycleError) as raised:
        run(backend.stop_all())
    assert asked == [ONE, TWO]
    assert str(raised.value) == f"stopped {TWO}; not stopped: {ONE}: couldn't end process 4242"


def test_a_start_command_that_leaves_the_server_in_the_background_is_done_at_once(tmp_path: Path, run) -> None:
    """The server it left running held the output pipe, so every start "failed" after the whole timeout and counted
    towards FAULTED (audit 2026-11, 1.4)."""
    background = 'start "" /b ping -n 6 127.0.0.1' if os.name == "nt" else "sleep 5 &"
    body = f'backend = "command"\n[command]\nstart = \'{background}\'\nstop = "echo stopped"\ntimeout = 20\n'
    settings = load(write_root(tmp_path / "reclaimer", [(ONE, free_port())], body, staff(), backend=None))
    backend = CommandBackend(settings, EventBus(), {ONE: ServerState(ONE)})
    started = time.monotonic()
    run(backend.start(settings.servers[0]))
    assert time.monotonic() - started < 10


def test_a_process_is_ours_with_its_start_time_a_second_or_two_out(monkeypatch) -> None:
    """Linux works a process's start time out from the boot time, which the clock's corrections move by a second:
    within 1 s, servers left running weren't picked up again, and a running Huragok's lock could look stale (audit
    2026-11, 1.9). An hour out is another process with the same number."""
    from huragok.core import lock

    me = psutil.Process()
    started = me.create_time()
    for off_by in (0.0, 1.5, -2.0):
        assert lifecycle_module._pid_alive(me.pid, started + off_by)
        assert lock.process_alive(me.pid, started + off_by)
    assert not lifecycle_module._pid_alive(me.pid, started - 3600)
    assert not lock.process_alive(me.pid, started - 3600)


def test_the_default_docker_service_keeps_its_number_as_folders_come_and_go(tmp_path: Path) -> None:
    """`server-<n>` was the server's place in the list as it is now: a folder taken away while running moved the ones
    after it up, so a stop or restart reached another server's container (audit 2026-11, 1.10)."""
    body = 'backend = "command"\n[command]\nstart = "up {service}"\nstop = "down {service}"\n'
    ports = free_ports(3)
    settings = load(write_root(tmp_path / "reclaimer", [("A", ports[0]), ("B", ports[1]), ("C", ports[2])], body,
                               staff(), backend=None))
    backend = CommandBackend(settings, EventBus(), {})
    a, b, c = settings.servers
    assert [backend.values(s)["service"] for s in (a, b, c)] == ["server-1", "server-2", "server-3"]
    settings.servers.remove(b)  # its folder taken away while Huragok runs
    assert backend.values(c)["service"] == "server-3"
    d = SimpleNamespace(name="D", slug="d", service=None, game_port=1, folder=tmp_path, config_path=tmp_path)
    settings.servers.append(d)  # a new folder
    assert backend.values(d)["service"] == "server-4"  # type: ignore[arg-type]


def test_the_host_commands_start_a_server_with_huragoks_environment_as_it_is(tmp_path: Path, monkeypatch) -> None:
    """0.7.0 (plan 4.2): a RECLAIMER_DEDICATED_ variable set where Huragok runs is the host's, passed on as it is, and
    Huragok reads the server as the program does, the variable over the file. Before, it was kept from the servers."""
    from huragok.servers.backends import CommandBackend, DockerBackend

    out = tmp_path / "seen.txt"
    code = ("import os,sys; open(sys.argv[1],'w').write(str(os.environ.get('RECLAIMER_DEDICATED_CONTENT')) + ' ' + "
            "str(os.environ.get('RECLAIMER_DEDICATED_WORKSHOP_ITEMS')) + ' ' + str(os.environ.get('KEPT_HERE')))")
    start = f'"{sys.executable}" -c "{code}" "{out}"'
    path = write_root(tmp_path, [("Alpha", free_port())], f"backend = \"command\"\n[command]\nstart = '''{start}'''\nstop = 'echo stop'\n",
                      backend=None)
    monkeypatch.setenv("RECLAIMER_DEDICATED_CONTENT", "content2")
    monkeypatch.setenv("RECLAIMER_DEDICATED_WORKSHOP_ITEMS", "1,2")
    monkeypatch.setenv("KEPT_HERE", "yes")
    settings = load(path)
    asyncio.run(CommandBackend(settings, EventBus(), {}).start(settings.server("Alpha")))
    assert out.read_text() == "content2 1,2 yes"
    assert not DockerBackend.leaves_out_the_environment
