"""How servers run on this machine: the backends.

A backend starts and stops server processes; it decides nothing. The decisions
(when to start, warn, restart, give up) are the per-server managers' (server.py).

  process  one `dedicated` per server, run by the supervisor, on Windows (the exe
           itself) or Linux (its own program from 0.10, 0.9's exe through `wine`, or
           whatever [process] command says)
  docker   one container per server, through `docker compose`
  command  commands the host gives (systemd units, scripts...), Windows or Linux
  attach   the host's own setup runs them; Huragok watches and moderates only

The keepalive (keepalive.py) restarts a server that has stopped responding.
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import shlex
import shutil
import signal
import subprocess
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import psutil

from ..core import platforms, sysinfo
from ..core.events import EventBus
from ..core.files import replace, write_atomic
from ..core.priority import PriorityKeeper
from ..core.serverfolders import ServerConfig
from ..core.settings import CONSOLE_ROTATE_BYTES, Settings, launcher
from ..core.tables import ConfigError, Table
from ..program.dedicated import server_program, windows_program, without_wine
from ..program.environment import server_environment
from .logs import FileTail, open_shared, parse_console_line
from .state import ServerState


log = logging.getLogger(__name__)


class LifecycleUnavailable(Exception):
    """This backend can't do that (e.g. attach mode can't restart)."""


class LifecycleError(Exception):
    """Starting or stopping failed."""


def _on_windows() -> bool:
    """Windows: the server program (project-reclaimer.exe) runs as it is. On Linux 0.10's own program does too, and
    0.9's Windows one runs through wine."""
    return os.name == "nt"


SAME_START = 3.0  # seconds two readings of one process's start time may differ by


def _pid_alive(pid: int, create_time: float) -> bool:
    """That process (the same one: its start time matches, so a reused number doesn't count) is still running. On
    Linux psutil works the start time out from the boot time, a whole second that the clock's corrections move
    between two Huragoks: within a second, a server it left running wasn't picked up again (audit 2026-11, 1.9). A
    number reused within SAME_START of the first process's start would need it to have ended at once."""
    try:
        process = psutil.Process(pid)
        return abs(process.create_time() - create_time) < SAME_START and process.status() != psutil.STATUS_ZOMBIE
    except psutil.Error:
        return False


def _entry_alive(entry: dict[str, Any]) -> bool:
    try:
        return _pid_alive(int(entry["pid"]), float(entry["create_time"]))
    except (KeyError, TypeError, ValueError):
        return False


def kill_tree(pid: int) -> None:
    """End a process and everything it started (a shell's command, `dedicated`'s helpers)."""
    try:
        parent = psutil.Process(pid)
        for process in [*parent.children(recursive=True), parent]:
            try:
                process.kill()
            except psutil.Error:
                pass
    except psutil.Error:
        pass


def rotate_console(paths: list[Path], server: str) -> None:
    """As a server starts, before its process opens the file: its console log (paths: Settings.console_logs) over
    CONSOLE_ROTATE_BYTES moves to .1, .1 to .2, and the oldest goes. Never while it runs: the server writes straight
    into the file, and on Windows it can't be renamed while the server has it open. One that can't be moved (an editor
    holding it, a process of the run before still running) is said, and this run is added to it as before."""
    try:
        if paths[0].stat().st_size <= CONSOLE_ROTATE_BYTES:
            return
    except OSError:
        return  # not there yet: the server's first start
    try:
        for number in range(len(paths) - 2, -1, -1):  # the oldest first, so nothing is written over before it moves
            if number == 0 or paths[number].exists():
                replace(paths[number], paths[number + 1])
    except OSError as error:
        log.warning("[%s] couldn't rotate %s (%s): this run is added to it, and it's rotated at a later start",
                    server, paths[0].name, error)


def last_lines(path: Path, tail: int = 256 * 1024) -> list[str]:
    """The lines with something on them in a file's last `tail` bytes ([] when it can't be read). Opened as the
    server's other files are, so a start rotating it at that moment isn't refused."""
    try:
        with open_shared(path) as file:
            file.seek(0, os.SEEK_END)
            file.seek(max(0, file.tell() - tail))
            lines = file.read().decode("utf-8", errors="replace").splitlines()
    except OSError:
        return []
    return [line.rstrip() for line in lines if line.strip()]


def memory_mb(pid: int | None) -> float | None:
    """What a server's process and everything it started use, in MB as Task Manager counts them (2**20 bytes), or
    None when it isn't known. The watchdog's [watchdog] memory_mb and the window's V card both read this."""
    if not pid:
        return None
    try:
        process = psutil.Process(int(pid))
        total = process.memory_info().rss
        for child in process.children(recursive=True):
            try:
                total += child.memory_info().rss
            except psutil.Error:
                continue  # gone while being counted
        return total / (1 << 20)
    except Exception:  # noqa: BLE001 - psutil.Error, or no such process: just not shown
        return None


class Backend:
    """attach: the host's own setup starts and stops the servers."""

    name = "attach"
    can_start = False
    can_stop = False
    can_restart = False
    sees_processes = False  # True: alive() is certain; False: the manager infers it from RCON and status.json
    restart_only = False  # True: restart() is the only way to restart (a `command` backend with just `restart`)

    def __init__(self, settings: Settings, bus: EventBus, states: dict[str, ServerState]) -> None:
        self.settings = settings
        self.bus = bus
        self.states = states

    def _unavailable(self, what: str) -> LifecycleUnavailable:
        return LifecycleUnavailable(f"backend = {self.name}: the Superintendent doesn't {what} the servers; "
                                    "the host's own setup does")

    async def start(self, server: ServerConfig) -> None:
        raise self._unavailable("start")

    async def stop(self, server: ServerConfig, timeout: float | None = None) -> None:
        raise self._unavailable("stop")

    async def restart(self, server: ServerConfig) -> None:
        await self.stop(server)
        await self.start(server)

    async def revive(self, server: ServerConfig) -> None:
        """Start a server again after it seemed to die or never came up. A backend that sees the process knows it's
        gone, so this is a start; one that only infers it (docker, command) changes that (see CommandBackend)."""
        await self.start(server)

    def alive(self, server: ServerConfig) -> bool | None:
        """True/False when the backend knows the process; None when it can't tell."""
        return None

    def started_at(self, server: ServerConfig) -> float | None:
        """When the server's process started (Unix seconds), if the backend knows."""
        return None

    def exit_code(self, server: ServerConfig) -> int | None:
        return None

    def adopt(self) -> None:
        """Pick up servers a previous supervisor left running."""

    def adopt_server(self, server: ServerConfig) -> bool:
        """One server found while running: pick it up if a previous supervisor left it running."""
        return False

    def forget(self, server: ServerConfig) -> None:
        """The server's process is gone (not stopped by us): drop what we kept about it."""

    def drain(self, server: ServerConfig) -> None:
        """Turn new console output into events."""

    def priority_text(self, server: ServerConfig) -> str:
        """The priority its processes run at, for the window ("" when the backend doesn't set one)."""
        return ""

    def last_console_lines(self, server: ServerConfig, count: int = 200) -> list[str]:
        return []

    def problems(self, server: ServerConfig) -> list[str]:
        """What would stop this backend from starting the server, for `check`."""
        return []

    def program_problems(self, server: ServerConfig) -> list[str]:
        """What stops the server program itself from running here (not marked as a program, the program for another
        system): said again when a server dies at once. Only the process backend knows."""
        return []

    def program_notes(self, server: ServerConfig) -> list[str]:
        """What may stop the server program running here, but needn't (macOS's quarantine): a warning in `check`, and
        a maybe-why when signal 9 ends the server. Only the process backend knows."""
        return []

    async def stop_all(self) -> list[str]:
        """Stop every server this backend runs (for `stop` with no supervisor running). Returns their names."""
        raise self._unavailable("stop")

    async def close(self, stop_servers: bool | None = None) -> None:
        """The supervisor is stopping. stop_servers: True stops them too, False leaves them running, None
        does what the settings say."""


def _quote(value: str) -> str:
    if os.name == "nt":
        return '"' + value.replace('"', '\\"') + '"' if any(c in value for c in ' "&|<>^') else value
    return shlex.quote(value)


class CommandBackend(Backend):
    """Runs the host's own commands. {name}, {slug}, {service}, {port}, {folder} and {config} are filled in."""

    name = "command"
    DEFAULTS: dict[str, Any] = {}
    # The server program started by the host's command reads RECLAIMER_DEDICATED_CONTENT and the rest over its
    # dedicated.toml as the process backend's does: left out, as there (audit 6 November). Docker's compose file may use
    # them itself, for the containers' folders, so it keeps them (the containers' own environment is compose's).
    leaves_out_the_environment = True

    def __init__(self, settings: Settings, bus: EventBus, states: dict[str, ServerState]) -> None:
        super().__init__(settings, bus, states)
        options = Table({**self.DEFAULTS, **settings.backend_options}, self.name)
        self.options = options
        self.commands = {action: options.get(action, str, "") for action in ("start", "stop", "restart")}
        self.timeout = options.get("timeout", float, 120.0)
        self.can_start = bool(self.commands["start"])
        self.can_stop = bool(self.commands["stop"])
        self.can_restart = bool(self.commands["restart"] or (self.commands["start"] and self.commands["stop"]))
        self.restart_only = bool(self.commands["restart"]) and not (self.can_start and self.can_stop)
        self._numbers: dict[str, int] = {}

    def _number(self, server: ServerConfig) -> int:
        """The n of the default service `server-<n>`: its place in the list as Huragok started, kept while it runs. A
        folder taken away moved every server after it up one, and a stop or restart then reached another server's
        container (audit 2026-11, 1.10); one added later gets the next number."""
        if not self._numbers:
            self._numbers = {s.name: n for n, s in enumerate(self.settings.servers, 1)}
        if server.name not in self._numbers:
            self._numbers[server.name] = max(self._numbers.values(), default=0) + 1
        return self._numbers[server.name]

    def values(self, server: ServerConfig) -> dict[str, str]:
        index = self._number(server)
        return {"name": server.name, "slug": server.slug, "service": server.service or f"server-{index}",
                "port": str(server.game_port), "folder": str(server.folder), "config": str(server.config_path)}

    def render(self, action: str, server: ServerConfig) -> str:
        template = self.commands[action]
        if not template:
            raise LifecycleUnavailable(f"[{self.name}] {action} isn't set")
        values = {k: _quote(v) for k, v in self.values(server).items()}
        values.update({k: _quote(str(v)) for k, v in self.options.data.items()
                       if k not in ("start", "stop", "restart") and isinstance(v, (str, int, float))})
        return template.format(**values)

    async def _run(self, action: str, server: ServerConfig) -> None:
        command = self.render(action, server)
        log.info("[%s] %s: %s", server.name, action, command)
        # Its output goes to a file, not a pipe: a start command that leaves the server running in the background
        # (`start "" /b …`, `… &`) hands it the pipe, which then never ends, and every start "failed" after the
        # whole timeout (audit 2026-11, 1.4). The command's own exit is what's waited for.
        with tempfile.TemporaryFile() as said:
            await self._run_into(action, server, command, said)

    async def _run_into(self, action: str, server: ServerConfig, command: str, said: Any) -> None:
        process = await asyncio.create_subprocess_shell(command, cwd=server.folder, stdin=asyncio.subprocess.DEVNULL,
                                                        stdout=said, stderr=asyncio.subprocess.STDOUT,
                                                        env=server_environment() if self.leaves_out_the_environment else None)
        try:
            await asyncio.wait_for(process.wait(), self.timeout)
            said.seek(0)
            output = said.read()
        except TimeoutError:
            await asyncio.to_thread(kill_tree, process.pid)
            raise LifecycleError(f"{action} took longer than {self.timeout:.0f} s: {command}") from None
        except asyncio.CancelledError:  # a stop while it was starting: what it ran mustn't carry on by itself
            kill_tree(process.pid)
            # Collected here (killed, so at once), not by a task of its own: one started while the loop is being
            # closed (Huragok stopping) is never run, and is left behind.
            try:
                await asyncio.wait_for(process.wait(), 5)
            except (TimeoutError, asyncio.CancelledError, ProcessLookupError):
                pass
            log.info("[%s] %s called off; its command was ended", server.name, action)
            raise
        text = output.decode("utf-8", errors="replace").strip()
        if process.returncode != 0:
            raise LifecycleError(f"{action} failed with exit code {process.returncode}"
                                 + (f": {text[-500:]}" if text else ""))
        if text:
            log.debug("[%s] %s output: %s", server.name, action, text[-2000:])

    async def start(self, server: ServerConfig) -> None:
        await self._run("start", server)
        self.bus.emit("server.starting", server.name)

    async def stop(self, server: ServerConfig, timeout: float | None = None) -> None:
        self.bus.emit("server.stopping", server.name)
        await self._run("stop", server)
        self.bus.emit("server.stopped", server.name, expected=True)

    async def restart(self, server: ServerConfig) -> None:
        if self.commands["restart"]:
            await self._run("restart", server)
        else:
            await super().restart(server)

    async def revive(self, server: ServerConfig) -> None:
        """Without a process to watch, "dead" means RCON and status.json went quiet: it may only be hung, and a start
        command does nothing to a server still running (`docker compose up -d` on a running container). So it's
        restarted, or stopped then started; a stop that fails there is only logged, as it may be stopped already."""
        if self.commands["restart"]:
            await self._run("restart", server)
            self.bus.emit("server.starting", server.name)
            return
        if self.can_stop:
            try:
                await self.stop(server)
            except LifecycleError as error:
                log.warning("[%s] the stop before starting it again failed (it may be stopped already): %s",
                            server.name, error)
        await self.start(server)

    def problems(self, server: ServerConfig) -> list[str]:
        if not self.can_restart:
            return [f"[{self.name}] needs restart, or start and stop, to control servers"]
        return []

    async def stop_all(self) -> list[str]:
        if not self.can_stop:
            raise self._unavailable("stop")
        stopped = []
        for server in self.settings.servers:
            try:
                await self.stop(server)
                stopped.append(server.name)
            except LifecycleError as error:
                log.error("[%s] not stopped: %s", server.name, error)
        return stopped

    async def close(self, stop_servers: bool | None = None) -> None:
        if stop_servers and self.can_stop:
            await self.stop_all()


class DockerBackend(CommandBackend):
    """One container per server, as the official Docker setup runs them."""

    name = "docker"
    leaves_out_the_environment = False
    DEFAULTS = {
        "compose_file": "compose.yaml",
        "start": "docker compose -f {compose_file} up -d {service}",
        "stop": "docker compose -f {compose_file} stop {service}",
        "restart": "docker compose -f {compose_file} restart {service}",
    }


@dataclass
class Managed:
    server: ServerConfig
    pid: int
    create_time: float
    console: FileTail
    console_path: Path
    popen: subprocess.Popen[bytes] | None = None  # None when adopted after our own restart
    stopping: bool = False
    started: float = field(default_factory=time.monotonic)
    exit_code: int | None = None


class ProcessBackend(Backend):
    """Runs `project-reclaimer.exe dedicated run` once per server, each with
    RECLAIMER_DEDICATED_ONLY, so restarting one server never touches the others.

    The process outlives us: its own process group (Windows) or session (Linux), no
    window of its own, output to logs/console-<server>.log (over 5 MB, rotated to .1 and .2
    as it starts: rotate_console), stdin from nowhere. A
    clean stop is Ctrl+Break (Windows: "Stopping every server... All servers stopped.") or SIGINT to `dedicated`
    alone (Linux, macOS: "asked to stop: stopping every server"); it exits in about two seconds.
    On Linux 0.10's own program runs as it is, and 0.9's Windows one through `wine`, unless [process] command says
    otherwise (a `wine` before {executable} there is left out for 0.10's own program, which wine can't run).
    Its processes are kept at [process] priority (High unless set otherwise; priority.py).
    """

    name = "process"
    can_start = True
    can_stop = True
    can_restart = True
    sees_processes = True

    def __init__(self, settings: Settings, bus: EventBus, states: dict[str, ServerState]) -> None:
        super().__init__(settings, bus, states)
        options = Table(settings.backend_options, "process")
        self.executable = options.get("executable", str, "project-reclaimer.exe")
        self.command_template = options.strings("command")
        self.stop_timeout = options.get("stop_timeout", float, 30.0)
        self.stop_on_exit = options.get("stop_servers_on_exit", bool, False)
        self.state_file = settings.records / "running-servers.json"
        self.managed: dict[str, Managed] = {}
        # Entries of running-servers.json for servers not looked after this run (a folder left out by a mistake in
        # its dedicated.toml, or by `servers = [...]`): kept as they were, so the server can be picked up again.
        self.kept: dict[str, dict[str, Any]] = {}
        self.breakaway = True  # False once Windows refused to start a server outside Huragok's job object
        self.priorities = PriorityKeeper()

    # The command ------------------------------------------------------------------

    def executable_for(self, server: ServerConfig) -> Path | None:
        """The server program: in the server's folder (the configured name, or the release's own name), or one
        copy at the root for every server (they must all be on the same version anyway)."""
        return server_program(server.folder, self.settings.home, self.executable)

    def template_for(self, server: ServerConfig) -> list[str]:
        """[process] command for this server: a `wine` before {executable} left out when the program is Linux's own
        (0.10 on), so a command written for 0.9 on Linux keeps working."""
        return without_wine(self.command_template, self.executable_for(server), windows=_on_windows())

    def command_for(self, server: ServerConfig) -> list[str]:
        exe = self.executable_for(server)
        values = {"executable": str(exe) if exe else str(server.folder / self.executable),
                  "config": server.config_path.name, "folder": str(server.folder), "name": server.name}
        if self.command_template:
            return [part.format(**values) for part in self.template_for(server)]
        if exe is None:
            raise LifecycleError(f"{server.folder / self.executable} not found: put the server program in the "
                                 f"server's folder or at {self.settings.home} (one copy for every server), or set "
                                 "[process] command")
        program = [str(exe)] if _on_windows() or not windows_program(exe) else ["wine", str(exe)]
        return [*program, "dedicated", "run", "--config", server.config_path.name]

    def problems(self, server: ServerConfig) -> list[str]:
        found = []
        template = self.template_for(server)
        if not template:
            exe = self.executable_for(server)
            if exe is None:
                found.append(f"{self.executable} is not in {server.folder} or at {self.settings.home} "
                             "(set [process] command to run it another way)")
            elif not _on_windows() and windows_program(exe) and shutil.which("wine") is None:
                system = platforms.system_name()
                found.append(f"wine is not installed, and on {system} {exe.name} (a Windows program: Project Reclaimer "
                             f"0.9) runs through it. Project Reclaimer 0.10 has a {system} program of its own (or set "
                             "[process] command)")
            else:
                found.extend(sysinfo.program_problems(exe))
        elif "{executable}" in template[0]:  # the program itself, through whatever the words say
            if (exe := self.executable_for(server)) is None:
                found.append(f"[process] command starts with {template[0]}, but {self.executable} is "
                             f"not in {server.folder} or at {self.settings.home}")
            else:
                found.extend(sysinfo.program_problems(exe))
        elif shutil.which(template[0]) is None and not Path(template[0]).is_file():
            found.append(f"[process] command: {template[0]} was not found")
        if server.auto_update and not self.command_template:
            found.extend(self.auto_update_problems(server))
        return found

    def program_problems(self, server: ServerConfig) -> list[str]:
        template = self.template_for(server)
        if template and "{executable}" not in template[0]:
            return []  # another program starts it: the host's own words
        exe = self.executable_for(server)
        return sysinfo.program_problems(exe) if exe is not None else []

    def program_notes(self, server: ServerConfig) -> list[str]:
        template = self.template_for(server)
        if template and "{executable}" not in template[0]:
            return []
        exe = self.executable_for(server)
        return sysinfo.program_notes(exe) if exe is not None else []

    def auto_update_problems(self, server: ServerConfig) -> list[str]:
        """auto_update replaces the program file a server runs: that file must be its alone, and writable."""
        exe = self.executable_for(server)
        if exe is None:
            return []
        sharing = []
        for other in self.settings.servers:
            theirs = self.executable_for(other) if other is not server else None
            if theirs is not None and theirs.resolve() == exe.resolve():
                sharing.append(other.name)
        if sharing:
            return [f"auto_update is on, but it runs {exe} together with {', '.join(sharing)}: two servers must "
                    "never update one program file. Give it a copy in its own folder (a hard link is fine)"]
        if not os.access(exe.parent, os.W_OK):
            return [f"auto_update is on, but {exe.parent} can't be written to, so its updates will fail"]
        return []

    # Processes ---------------------------------------------------------------------

    @staticmethod
    def _alive(managed: Managed) -> bool:
        if managed.popen is not None:
            if managed.popen.poll() is None:
                return True
            managed.exit_code = managed.popen.returncode
            return False
        return _pid_alive(managed.pid, managed.create_time)

    def _save(self) -> None:
        """running-servers.json, written whole (a temporary file swapped in): Huragok killed mid-write must not leave
        a file the next start can't read, or it would adopt nothing and every server would look started elsewhere."""
        self.kept = {name: entry for name, entry in self.kept.items()
                     if name not in self.managed and _entry_alive(entry)}
        data: dict[str, Any] = dict(self.kept)
        data.update({name: {"pid": m.pid, "create_time": m.create_time, "console": str(m.console_path)}
                     for name, m in self.managed.items()})
        try:
            self.state_file.parent.mkdir(parents=True, exist_ok=True)
            write_atomic(self.state_file, json.dumps(data, indent=1))
        except OSError as error:
            # Never fails what it's written for (a start, a stop): a start that raised here would leave its process
            # running with nobody looking after it. The file is written whole at the next change.
            log.warning("couldn't write %s (%s); it's written at the next start or stop, and until then a Huragok "
                        "started again wouldn't pick these servers up", self.state_file, error)

    def _saved(self) -> dict[str, dict[str, Any]]:
        """running-servers.json's entries that make sense; a damaged file reads as empty, with a warning."""
        try:
            text = self.state_file.read_text(encoding="utf-8")
        except FileNotFoundError:
            return {}
        except OSError as error:
            log.warning("couldn't read %s: %s; servers still running from before aren't picked up",
                        self.state_file, error)
            return {}
        try:
            data = json.loads(text)
        except ValueError:
            data = None
        if not isinstance(data, dict):
            log.warning("%s is damaged, so servers still running from before aren't picked up: they show as "
                        "started some other way. Stop them (Task Manager) and start them here", self.state_file)
            return {}
        saved = {}
        for name, entry in data.items():
            try:
                saved[str(name)] = {"pid": int(entry["pid"]), "create_time": float(entry["create_time"]),
                                    "console": str(entry["console"])}
            except (TypeError, KeyError, ValueError):
                log.warning("%s: the entry for %s is damaged; it's left out", self.state_file.name, name)
        return saved

    def adopt(self) -> None:
        """Pick up servers we started before our own restart. Entries for servers not looked after this run are
        kept (adopt_server picks one up if its folder is found again while running)."""
        saved = self._saved()
        if not saved:
            return
        names = {server.name for server in self.settings.servers}
        for server in self.settings.servers:
            self._adopt_entry(server, saved.get(server.name))
        for name, entry in saved.items():
            if name not in names and name not in self.managed:
                self.kept[name] = entry
        self._save()

    def adopt_server(self, server: ServerConfig) -> bool:
        """A server found while running (its folder fixed, or added): pick it up if we started it before."""
        if server.name in self.managed:
            return True
        entry = self.kept.pop(server.name, None) or self._saved().get(server.name)
        adopted = self._adopt_entry(server, entry)
        self._save()
        return adopted

    def _adopt_entry(self, server: ServerConfig, entry: dict[str, Any] | None) -> bool:
        if not entry or server.name in self.managed:
            return False
        path = Path(entry["console"])
        tail = FileTail(path, from_start=False)
        tail.read_lines()
        managed = Managed(server, int(entry["pid"]), float(entry["create_time"]), tail, path)
        if not self._alive(managed):
            return False
        self.managed[server.name] = managed
        if server.name in self.states:
            self.states[server.name].pid = None
        log.info("[%s] found our `dedicated` still running (process %s)", server.name, managed.pid)
        return True

    def alive(self, server: ServerConfig) -> bool:
        managed = self.managed.get(server.name)
        return managed is not None and self._alive(managed)

    def started_at(self, server: ServerConfig) -> float | None:
        managed = self.managed.get(server.name)
        return managed.create_time if managed else None

    def exit_code(self, server: ServerConfig) -> int | None:
        managed = self.managed.get(server.name)
        return managed.exit_code if managed else None

    def pid(self, server: ServerConfig) -> int | None:
        managed = self.managed.get(server.name)
        return managed.pid if managed else None

    def console_path(self, server: ServerConfig) -> Path:
        return self.settings.console_log(server.slug)

    async def start(self, server: ServerConfig) -> None:
        current = self.managed.get(server.name)
        if current and self._alive(current):
            return
        command = self.command_for(server)
        logs = self.settings.logs
        logs.mkdir(parents=True, exist_ok=True)
        console_path = self.console_path(server)
        rotate_console(self.settings.console_logs(server.slug), server.name)  # before the process has it open
        console_path.touch()
        tail = FileTail(console_path, from_start=False)
        tail.read_lines()  # start reading at today's end of the file
        # Huragok's environment as it is (0.7.0: a RECLAIMER_DEDICATED_ variable set here is the host's, and wins over
        # the file for the program as it would without Huragok), and the one server this process runs
        env = server_environment(RECLAIMER_DEDICATED_ONLY=server.name)
        stamp = time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime())
        try:
            with console_path.open("ab") as output:
                output.write(f"──── {stamp} UTC · started by the Superintendent · {' '.join(command)} ────\n".encode("utf-8"))
                popen = self._popen(server, command, env, output)
        except OSError as error:
            why = "; ".join(self.program_problems(server))
            raise LifecycleError(f"couldn't run {command[0]}: {error}" + (f" ({why})" if why else "")) from None
        try:
            create_time = psutil.Process(popen.pid).create_time()
        except psutil.Error:
            create_time = time.time()
        self.managed[server.name] = Managed(server, popen.pid, create_time, tail, console_path, popen)
        self._save()
        log.info("[%s] started `dedicated` (process %s)", server.name, popen.pid)
        self.bus.emit("server.starting", server.name, pid=popen.pid)

    def _popen(self, server: ServerConfig, command: list[str], env: dict[str, str],
               output: Any) -> subprocess.Popen[bytes]:
        """Start the process so it outlives us: its own session (Linux), or its own process group with no window
        (Windows), and outside Huragok's job object when Windows allows it. Run from Task Scheduler, Huragok is in
        the task's job, and ending the job (its time limit is three days by default) would end every server too."""
        options: dict[str, Any] = dict(cwd=server.folder, env=env, stdin=subprocess.DEVNULL, stdout=output,
                                       stderr=subprocess.STDOUT)
        if os.name != "nt":
            return subprocess.Popen(command, start_new_session=True, **options)
        from ..core import winproc

        if self.breakaway:
            try:
                popen = subprocess.Popen(command, creationflags=winproc.creation_flags(breakaway=True), **options)
            except OSError as error:
                if getattr(error, "winerror", None) != winproc.ERROR_ACCESS_DENIED:
                    raise
                self.breakaway = False
                log.warning("[%s] Windows won't start servers outside Huragok's job object (the job doesn't allow "
                            "it), so they're started inside it: if whatever started Huragok ends its job (a Task "
                            "Scheduler task's time limit), the servers end with it", server.name)
            else:
                log.debug("[%s] started outside Huragok's job object", server.name)
                return popen
        return subprocess.Popen(command, creationflags=winproc.creation_flags(), **options)

    def _signal_stop(self, managed: Managed) -> bool:
        """Ask `dedicated` to stop cleanly. True when the request reached it; False (and the caller ends the
        process) when it couldn't be sent, including the Windows helper timing out or failing to run."""
        if os.name == "nt":
            from ..core import winproc

            try:
                return winproc.ctrl_break(managed.pid)
            except Exception as error:  # noqa: BLE001 - whatever went wrong, the process must still be ended
                log.warning("[%s] couldn't send Ctrl+Break to process %s (%s: %s)", managed.server.name, managed.pid,
                            type(error).__name__, error)
                return False
        # `dedicated` itself, not its process group: told alone, it stops its servers ("asked to stop: stopping every
        # server", 2 s). Sent to the whole group (before 0.7.0-beta.5), each server died of the signal first and
        # `dedicated` said it was starting it again, then stopped (0.10.11 on Linux and on the first Mac, 29 Nov 2026).
        try:
            os.kill(managed.pid, signal.SIGINT)
            return True
        except OSError:
            return False

    @staticmethod
    def _end_leftovers(managed: Managed) -> None:
        """Linux/macOS: anything still in the group `dedicated` led once it has ended (a server it didn't stop) is told
        to end, so nothing keeps the port. Its group is its own (start_new_session), numbered as its process was."""
        if os.name == "nt":
            return
        try:
            os.killpg(managed.pid, signal.SIGTERM)
        except (ProcessLookupError, PermissionError, OSError):
            return  # none left: the usual case
        log.warning("[%s] a process of its own outlived `dedicated` (process group %s): told to end",
                    managed.server.name, managed.pid)

    async def stop(self, server: ServerConfig, timeout: float | None = None) -> None:
        """Stop it cleanly, or end it. Raises LifecycleError, keeping it as ours, when the process outlives that."""
        managed = self.managed.get(server.name)
        if managed is None:
            return
        managed.stopping = True
        if self._alive(managed):
            self.bus.emit("server.stopping", server.name, pid=managed.pid)
            sent = await asyncio.to_thread(self._signal_stop, managed)
            if not sent or not await self._wait_exit(managed, self.stop_timeout if timeout is None else timeout):
                log.warning("[%s] `dedicated` didn't stop cleanly; ending it", server.name)
                await asyncio.to_thread(self._kill_tree, managed.pid)
                if not await self._wait_exit(managed, 10):
                    managed.stopping = False
                    self.drain(server)
                    raise LifecycleError(f"couldn't end process {managed.pid}: it's still running after being "
                                         "told to stop and then ended")
            await asyncio.to_thread(self._end_leftovers, managed)  # every run here was started in a session of its own
        self.drain(server)
        self.managed.pop(server.name, None)
        self.priorities.forget(server.name)
        self.states[server.name].pid = None
        self._save()
        self.bus.emit("server.stopped", server.name, expected=True, exit_code=managed.exit_code)

    def forget(self, server: ServerConfig) -> None:
        managed = self.managed.pop(server.name, None)
        if managed is None:
            return
        self.drain_managed(managed)
        self.priorities.forget(server.name)
        self.states[server.name].pid = None
        self._save()
        self.bus.emit("server.stopped", server.name, expected=False, exit_code=managed.exit_code)

    async def _wait_exit(self, managed: Managed, timeout: float) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if not self._alive(managed):
                return True
            await asyncio.sleep(0.2)
        return not self._alive(managed)

    _kill_tree = staticmethod(kill_tree)

    # Watching ------------------------------------------------------------------------

    def drain(self, server: ServerConfig) -> None:
        managed = self.managed.get(server.name)
        if managed is not None:
            self.drain_managed(managed)
            if not managed.stopping:
                self.priorities.keep(server.name, managed.pid, self.settings.of(server).priority)

    def priority_text(self, server: ServerConfig) -> str:
        return self.priorities.text(server.name) if server.name in self.managed else ""

    def drain_managed(self, managed: Managed) -> None:
        for line in managed.console.read_lines():
            parsed = parse_console_line(line)
            if parsed is None:
                continue
            name, data = parsed
            data.pop("server", None)
            if name == "server.started":
                self.states[managed.server.name].pid = data.get("pid")
            if name == "server.crashed":
                log.warning("[%s] %s", managed.server.name, line.strip())
            self.bus.emit(name, managed.server.name, **data)

    def last_console_lines(self, server: ServerConfig, count: int = 200) -> list[str]:
        """Its console log's last `count` lines; with the end of the copy before it (.1) when this run's has fewer,
        as when it was rotated as this run started."""
        current, before, *_ = self.settings.console_logs(server.slug)
        lines = last_lines(current)
        if len(lines) < count:
            lines = last_lines(before) + lines
        return lines[-count:]

    async def stop_all(self) -> list[str]:
        if not self.managed:
            self.adopt()  # no supervisor running: the servers a previous one left running
        stopped, failed = [], []
        for name in list(self.managed):
            try:  # one whose process won't end mustn't leave the ones after it running
                await self.stop(self.managed[name].server)
                stopped.append(name)
            except LifecycleError as error:
                failed.append(f"{name}: {error}")
        if failed:
            raise LifecycleError(f"stopped {', '.join(stopped) or 'none'}; not stopped: {'; '.join(failed)}")
        return stopped

    async def close(self, stop_servers: bool | None = None) -> None:
        if self.stop_on_exit if stop_servers is None else stop_servers:
            await self.stop_all()
        else:
            self._save()
            if self.managed:
                typed = launcher()
                log.info("Left running, so players weren't disturbed: %s. Start Huragok again to pick "
                         "them up, or stop them with: %s stop", ", ".join(self.managed), typed)


BACKEND_TYPES: dict[str, type[Backend]] = {
    "attach": Backend, "command": CommandBackend, "docker": DockerBackend, "process": ProcessBackend,
}


def make_backend(settings: Settings, bus: EventBus, states: dict[str, ServerState]) -> Backend:
    try:
        return BACKEND_TYPES[settings.backend](settings, bus, states)
    except KeyError:
        raise ConfigError(f"backend: '{settings.backend}' is not one of {', '.join(BACKEND_TYPES)}") from None


# Keepalive ---------------------------------------------------------------------------------

