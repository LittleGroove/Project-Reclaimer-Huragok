"""One manager per server: a small state machine, ticked once a second by the fleet.

Nothing in here waits. A five-minute countdown, a start, a stop and a retry are
phases that are looked at on every tick, so every server is looked after at once
and the window never freezes while one of them restarts.

  phase      meaning                                          leaves for
  idle       not running                                      launch, running (adopted), external
  launch     wanted; the start is being sent                  booting, backoff
  booting    started, waiting for RCON to sign in             running, backoff, faulted
  running    up                                               countdown, stopping, backoff
  countdown  warning players before a stop or restart         stopping, running (cancelled)
  stopping   stop sent, waiting for the process to go         idle, launch, running (it couldn't be stopped)
  preparing  stopped; jobs that need it stopped are running   booting, idle (a stop calls them off)
             (the program's old file removed), then it starts
  restarting the backend's own restart command is running     booting, stopping (a stop asked meanwhile)
  backoff    died; trying again at a set time                 launch, idle
  faulted    stopped trying for now; one more try after a      launch
             cool-down (faulted_retry_minutes), or S
  external   running, but not started from here               idle
  offline    (attach) not reachable                           external

What must survive closing the supervisor is in records/servers/<server>.json:
whether the server is wanted running, whether it's faulted and when it tries again,
how many starts in a row failed, the automatic restarts of the last hour, and the
daily restart's date.

How long something has taken (a start, a stop, a backoff, a countdown, a plan's
wait) is measured on the monotonic clock: the clock being set at boot can move
wall-clock time by minutes, which would fail every start in progress or stretch
a backoff. Wall-clock time is kept for what is stored or is a time of day.
"""

from __future__ import annotations

import asyncio
import json
import logging
import re
import signal
import time
from dataclasses import asdict, dataclass, field
from datetime import datetime, timedelta
from pathlib import Path
from typing import TYPE_CHECKING, Any, Awaitable

from ..core import sysinfo
from ..core.background import background
from ..core.events import Event
from ..core.files import write_atomic
from ..core.jobs import StoppedJob
from ..core.requests import Result
from ..core.serverfolders import ServerConfig
from ..core.serversettings import CHANGEABLE, OVERRIDES
from ..core.settings import launcher
from ..core.tables import ConfigError, check_clock_time
from ..core.text import format_duration
from ..core.tomledit import remove_server_setting, set_server_setting
from ..games.plays import console_refusal
from ..lore import SIGN_OFF, callout
from ..rcon import RconClient, RconError, masked
from .state import ServerState
from .statusclient import FRESH_SECONDS

if TYPE_CHECKING:
    from .fleet import Fleet

log = logging.getLogger(__name__)


PHASES = ("idle", "launch", "preparing", "booting", "running", "countdown", "stopping", "restarting", "backoff",
          "faulted",
          "external", "offline")


BUSY = {"launch", "preparing", "booting", "countdown", "stopping", "restarting"}  # mid-flight: nothing else started


SETTLED = {"idle", "faulted", "offline", "external"}  # where `stop everything` is done with a server


UP = {"running", "countdown", "external"}


DOWN = {"idle", "faulted", "backoff", "offline"}  # not running (one in backoff tries again by itself)


WHEN = ("now", "after_game", "when_empty")
# A restart "after this game" waits for the game to end however long it runs: a Forge session's save, or any game,
# is never cut for it (the host, 22 Nov 2026). The last player leaving still sets it off at once (on_leave).


DAILY_WINDOW = 1800.0  # the daily restart only fires within this long after its time
# A daily restart is skipped for a server whose run is younger than this: it was refreshed already (an update, the
# watchdog, a crash, a person), and a restart now would only take its players off again (the host, 2 Nov 2026).
DAILY_FRESH_SECONDS = 6 * 3600.0
# More automatic restarts than this in an hour are said in the log: something may be restarting it again and again.
# Only said. Until 0.6.0 it was a budget that stopped the restarts and FAULTED the server, which stopped restarts that
# were doing their job (an update, the watchdog) and took the players off a working server (the host, 2 Nov 2026).
MANY_RESTARTS = 6


JOB_LIMIT = 1200.0  # a job before a start gets this long; then the server starts anyway


INFERRED_ALIVE_SECONDS = 30.0  # without a process to watch: status.json this fresh means it's up (not seen up yet)
# ...and one seen up stays up while its status.json is this fresh, its console connected or not. Project Reclaimer
# 0.10.9 rewrites the file about once a minute, so at 30 s a console dropping for a moment (docker, command) was taken
# for a crash about half the time, and the server restarted with its players on; attach called it gone (found in the
# tests, 30 Nov 2026). The same 150 s as a server with no console (statusclient.FRESH_SECONDS); a frozen one is the
# keepalive's.
SEEN_UP_ALIVE_SECONDS = FRESH_SECONDS


HISTORY_DAYS = 7  # what records/servers/<server>.json remembers of starts, restarts, crashes


WAIT_RECHECK = 30.0  # a server waiting to start (game files, its port) looks again this often


QUIT_WAIT = 10.0  # after RCON `quit`, how long the process gets to end (S1b: under a second) before the usual stop
ANNOUNCE_SECONDS = 3.0  # a stop waits at most this long for its last chat line ("shutting down now") to go through

OWN_STATUS_SECONDS = 120.0  # status.json written this recently: the server on its port runs from its own folder
SUPERVISION_LOOK = 5.0  # a stopped server's supervision.json is read at most this often


HISTORY_MAX = 60


@dataclass
class ServerRecord:
    """What the supervisor remembers about a server between runs."""

    wanted: str = "stopped"  # running | stopped
    faulted: bool = False
    fault_reason: str = ""
    fail_count: int = 0
    retry_at: float | None = None  # FAULTED: when it tries once more, Unix seconds (None: it waits for S)
    retries: int = 0  # tries after FAULTED since the last run that lasted: picks the next cool-down
    restart_times: list[float] = field(default_factory=list)  # automatic restarts, Unix seconds
    daily_last_fired: str = ""  # "2026-10-16"
    last_start: float | None = None
    history: list[list[Any]] = field(default_factory=list)  # [when, kind, what]: start, restart, stop, crash, faulted

    @classmethod
    def load(cls, path: Path) -> ServerRecord:
        record = cls()
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return record
        for key, value in (data.items() if isinstance(data, dict) else []):
            if hasattr(record, key):
                setattr(record, key, value)
        record.restart_times = [float(t) for t in record.restart_times if isinstance(t, (int, float))]
        record.history = [list(h) for h in record.history if isinstance(h, list) and len(h) == 3]
        return record

    def remember(self, kind: str, text: str, now: float | None = None) -> None:
        now = now or time.time()
        cutoff = now - HISTORY_DAYS * 86400
        self.history = [h for h in self.history if float(h[0]) > cutoff][-(HISTORY_MAX - 1):] + [[now, kind, text]]

    def recent(self, seconds: float = 86400, kinds: tuple[str, ...] = ("restart", "crash")) -> list[list[Any]]:
        cutoff = time.time() - seconds
        return [h for h in self.history if float(h[0]) > cutoff and h[1] in kinds]

    def save(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        write_atomic(path, json.dumps(asdict(self), indent=1))


@dataclass
class Countdown:
    reason: str
    coming_back: bool
    manual: bool
    by: str
    pending: list[float]  # rungs still to be said, largest first
    target: float | None  # when it happens (monotonic)
    step: str = "ladder"  # ladder | go
    warned: bool = False
    empty_since: float | None = None  # monotonic
    console: bool = False  # ends in its own console's `restart now`: a server started some other way (answer 30)

    @property
    def label(self) -> str:
        return self.reason or ("manual restart" if self.coming_back else "manual stop")


@dataclass
class PlannedRestart:
    server: str
    when: str
    reason: str
    by: str
    requested: float = field(default_factory=time.time)  # when it was asked for (Unix seconds)
    countdown: float | None = None  # seconds of notice once it's due; None: the after_game setting
    since: float = field(default_factory=time.monotonic)  # the same, monotonic: how long it has waited
    manual: bool = False  # a person asked (!restartserver gameover): not counted among the automatic restarts
    console: bool = False  # through its own console's `restart`: a server started some other way (answer 30)


def since_start(lines: list[str]) -> list[str]:
    """A console's lines from the last start on (the "──── … started by …" line Huragok writes at each one)."""
    starts = [n for n, line in enumerate(lines) if line.startswith("────") and " started by " in line]
    return lines[starts[-1] + 1:] if starts else lines


# What the server program says when it won't start, and what Huragok tells the host for it. Without one of these the
# host reads "5 starts in a row failed" and has to open the faulted file (the simulation, 26 October: a ban list
# with one entry the program couldn't read stopped every server sharing it, three at once).
BAN_LIST_UNREADABLE = re.compile(r"(?:Error: )?(?P<path>.+?) is not a valid ban list: (?P<reason>.+?)\.?$")


def known_cause(lines: list[str]) -> str:
    """Why the program won't start, in the host's words, from its last lines ("" when none is recognised)."""
    for line in reversed(lines):
        if found := BAN_LIST_UNREADABLE.search(line.strip()):
            path = found.group("path").strip()
            try:
                path = str(Path(path).resolve())
            except OSError:
                pass
            return (f"the server program can't read its ban list ({path}: {found.group('reason')}). Nothing was "
                    "changed in it: fix that entry, or move the file aside (the program starts a new, empty one), "
                    "then start the server again")
    return ""


def warning_text(seconds: float, label: str, coming_back: bool) -> str:
    seconds = int(seconds)
    if seconds >= 60:
        minutes, rest = divmod(seconds, 60)
        when = f"{minutes} minute" + ("" if minutes == 1 else "s")
        if rest and minutes < 10:  # a length of a person's own (!restartserver 90s): not "1 minute"
            when += f" {rest} second" + ("" if rest == 1 else "s")
    else:
        when = f"{seconds} second" + ("" if seconds == 1 else "s")
    what = "Server restarting" if coming_back else "Server shutting down"
    if coming_back and label and seconds > 60:
        return callout("countdown", f"{what} in {when}: {label}.")
    return callout("countdown", f"{what} in {when}.")


def daily_slot(spec: str, now: datetime) -> datetime | None:
    """Today's slot for 'HH:MM', or None when there's no daily restart."""
    if not spec:
        return None
    hours, minutes = spec.split(":")
    return now.replace(hour=int(hours), minute=int(minutes), second=0, microsecond=0)


def next_daily(spec: str, now: datetime) -> datetime | None:
    slot = daily_slot(spec, now)
    if slot is None:
        return None
    return slot + timedelta(days=1) if slot <= now else slot


def supervisor_running(server: ServerConfig, ours: int | None = None) -> int | None:
    """The process number of the program's own supervisor for this server, when its supervision.json names one that's
    still running and isn't `ours` (the process Huragok runs for it). None otherwise, or when it can't be told: a
    number reused by another program doesn't count."""
    import psutil

    try:
        data = json.loads((server.data_dir / "supervision.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    pid = data.get("supervisor") if isinstance(data, dict) else None
    if not isinstance(pid, int) or isinstance(pid, bool) or pid <= 0 or pid == ours:
        return None
    try:
        process = psutil.Process(pid)
        names = [process.name()]
        try:  # under Wine the process is wine's: the program's own file is the first word of its command line
            names += process.cmdline()[:1]
        except (psutil.AccessDenied, OSError):
            pass
    except (psutil.Error, OSError):
        return None
    # The program's own file (project-reclaimer.exe, project-reclaimer-dedicated-v0.10.9.exe), not anything run from a
    # folder that happens to have the word in it
    files = [Path(name.replace("\\", "/")).name.lower() for name in names if name]
    return pid if any("reclaimer" in name for name in files) else None


class ServerManager:
    def __init__(self, fleet: Fleet, server: ServerConfig, client: RconClient, state: ServerState) -> None:
        self.fleet = fleet
        self.server = server
        self.client = client
        self.state = state
        self.backend = fleet.backend
        self.settings = fleet.settings
        self.record_path = self.settings.record_file(server.slug)
        self.record = ServerRecord.load(self.record_path)
        self.phase = "idle"
        self.phase_since = time.monotonic()
        self.countdown: Countdown | None = None
        self.planned: PlannedRestart | None = None
        self.playing: tuple[Any, Any] | None = None  # (map, mode) of the game being played, for after_game
        self.coming_back = False  # a stop in progress leads to a start
        self.stop_label = ""
        self.stop_by = ""
        self.stop_manual = False  # a person asked for the stop or restart in progress: not an automatic restart
        self.save_failed = False  # the last write of the record failed (said once until one gets through)
        self.failing = False  # the stop in progress is a failed start being cleaned up
        self.task: asyncio.Task[None] | None = None  # the backend operation in flight
        self.task_error: str | None = None
        self.task_kind = ""
        self.backoff_until = 0.0  # monotonic
        self.cause_said = ""  # the cause of its failed starts last told (known_cause), so it's said once
        self.stop_failed = ""  # why the last stop left the process running ("" when it didn't)
        self.revive = False  # the next start follows a death or a failed start: see Backend.revive
        self.adopted = False  # this run was picked up, not started by this Huragok: its exit code can't be had
        self.started: float | None = None  # when this run began (Unix seconds)
        self.health = "healthy"  # the watchdog's word, for the dashboard
        self.health_reasons: list[str] = []  # what the watchdog saw
        self.notes: dict[str, float] = {}
        self.booted = False
        self.jobs: list[StoppedJob] = []  # run at the next start, while it's stopped
        self.job_running: str = ""  # the label of the one running now
        self.flags: dict[str, str] = {}  # short notes for the dashboard's detail line, by who set them
        self.waiting_for = ""  # why it can't start yet (game files being got, its port taken); "" when it can
        self.waiting_kind = ""  # "files" or "port"
        # Renamed in its dedicated.toml while it ran (0.7.0, answer 32): it isn't started again under the old name, which
        # the file no longer has; once it's stopped Huragok follows the rename (superintendent.discover) and starts it.
        self.renamed_to: str | None = None
        self._supervision_looked = float("-inf")  # when its supervision.json was last read (monotonic)
        self._supervision_seen: int | None = None  # the program's own supervisor for it, running, not ours
        self.waiting_checked = float("-inf")  # monotonic: when it last looked whether it still has to wait

    # What we know -------------------------------------------------------------------

    @property
    def name(self) -> str:
        return self.server.name

    def setting(self, key: str) -> Any:
        return self.settings.of(self.server).restart(key)

    @property
    def alive(self) -> bool:
        """Running, as the backend sees its process; without one to watch, inferred from its console and status.json:
        a server seen up isn't taken for gone until both have been quiet for SEEN_UP_ALIVE_SECONDS."""
        known = self.backend.alive(self.server)
        if known is not None:
            return known
        if self.state.connected:
            return True
        age = self.state.status_age
        return age is not None and age < (SEEN_UP_ALIVE_SECONDS if self.phase in UP else INFERRED_ALIVE_SECONDS)

    @property
    def uptime(self) -> float | None:
        return None if self.started is None else max(0.0, time.time() - self.started)

    @property
    def players(self) -> int:
        return len(self.state.players)

    def note(self, message: str, every: float = 3600, level: int = logging.WARNING) -> None:
        """A warning that won't repeat itself into uselessness."""
        now = time.monotonic()
        if now - self.notes.get(message, -every) < every:
            return
        if len(self.notes) > 200:
            self.notes.clear()
        self.notes[message] = now
        log.log(level, "[%s] %s", self.name, message)

    def _set_phase(self, phase: str) -> None:
        if phase != self.phase:
            log.debug("[%s] %s -> %s", self.name, self.phase, phase)
        self.phase = phase
        self.phase_since = time.monotonic()

    def _save(self) -> None:
        """records/servers/<slug>.json, as the record is now. A write that fails (antivirus holding the file, a full
        disk) never stops the step half way: one crash would be counted again at every tick until a write got
        through. The record stays right in memory and is written whole at the next save."""
        try:
            self.record.save(self.record_path)
        except OSError as error:
            if not self.save_failed:
                log.warning("[%s] couldn't write %s (%s): written at the next change", self.name, self.record_path,
                            error)
            self.save_failed = True
        else:
            self.save_failed = False

    # Booting the manager ----------------------------------------------------------------

    def boot(self) -> None:
        """Once, when the supervisor starts: this is what makes a reboot come back by itself. A FAULTED server stays
        FAULTED, with its next try and its cool-downs as they were: reset by Huragok's own restart (a self-update), an
        autostart server was tried at once and one that doesn't autostart lost its try (the host, 2 Nov 2026)."""
        if self.record.faulted and self.record.wanted == "running":
            pass
        elif self.server.autostart:
            self.record.wanted, self.record.faulted, self.record.fault_reason, self.record.fail_count = \
                "running", False, "", 0
            self.record.retry_at, self.record.retries = None, 0
        elif not self.alive:
            self.record.wanted = "stopped"
        else:
            self.record.wanted = "running"
        self._save()
        self.booted = True

    # The tick -----------------------------------------------------------------------------

    def tick(self, now: float) -> None:
        if self.task is not None and self.task.done():
            task, self.task = self.task, None
            self.task_error = None
            if not task.cancelled():
                error = task.exception()
                if error is not None:
                    self.task_error = str(error) or type(error).__name__
        self.backend.drain(self.server)
        try:
            self._step(now)
        except Exception as error:  # noqa: BLE001 - one bad step must not stop the fleet
            self.note(f"manager error (server untouched): {type(error).__name__}: {error}", 60, logging.ERROR)
            log.debug("[%s] step failed", self.name, exc_info=True)

    def _step(self, now: float) -> None:
        alive = self.alive
        phase = self.phase
        if phase == "idle":
            self._step_idle(alive)
        elif phase == "launch":
            self._step_launch()
        elif phase == "preparing":
            self._step_preparing()
        elif phase == "booting":
            self._step_booting(now, alive)
        elif phase == "running":
            self._step_running(now, alive)
        elif phase == "countdown":
            self._step_countdown(now, alive)
        elif phase == "stopping":
            self._step_stopping(now, alive)
        elif phase == "restarting":
            self._step_restarting(now)
        elif phase == "backoff":
            self._step_backoff(now, alive)
        elif phase == "faulted":
            if alive:
                self._adopt()
            else:
                self._step_faulted()
        elif phase == "external":
            self._step_external(alive)
        elif phase == "offline":
            if alive:
                log.info("[%s] reachable", self.name)
                self._seen_up()

    def _seen_up(self) -> None:
        """The server is up: ours to look after when the backend can control it, otherwise just watched."""
        if self.backend.can_restart:
            self._adopt()
        else:
            self._set_phase("external")
            self.started = self.backend.started_at(self.server) or time.time()

    def _step_idle(self, alive: bool) -> None:
        if alive:
            self._seen_up()
            return
        if self.record.faulted and self.record.wanted == "running":
            log.info("[%s] still FAULTED from before Huragok started%s", self.name,
                     f": it tries again {self._retry_text()}" if self.record.retry_at is not None else "")
            self._set_phase("faulted")  # its try comes when it was due (_step_faulted)
            return
        if not self.backend.can_start:
            self._set_phase("offline")
            return
        if self.backend.sees_processes:
            if (supervisor := self._supervised_elsewhere()) is not None:
                # Its own supervisor runs, started some other way: a second one started beside it crash-loops and
                # wipes the server's status.json and log (S4). Watched and moderated instead, as below.
                self._set_phase("external")
                self.started = self.backend.started_at(self.server) or time.time()
                log.warning("[%s] already running under its own supervisor (process %s, from its supervision.json), "
                            "started some other way. Watching and moderating it; stop it and start it from here to let "
                            "the Superintendent restart it", self.name, supervisor)
                return
            taken = self.fleet.ports.in_use(self.server)
            # Only for a server meant to start: the live servers' ports are in Windows' temporary range (49152+), which
            # any program borrows for a moment, so a stopped one said "waiting to start" now and then (23 Nov 2026)
            if not taken and self.record.wanted == "running" and self.fleet.ports.game_port_in_use(self.server) \
                    and not self._status_is_ours():
                self._wait("port", f"its game port {self.server.game_port} is in use by something else on this PC: "
                                   f"stop that, or change port = {self.server.game_port} in its [[server]] block in "
                                   f"its {self.server.config_path.name} (change its port there)")
                return
            if taken and not self._status_is_ours():
                # Something answers on its port, but not a server writing this folder's status.json: another copy
                # of it running from another folder, or another program. Never watched as if it were this one.
                self._wait("port", f"its port {self.server.rcon_port} is in use by something that isn't this "
                                   "server (the copy it was made from, running from another folder?): stop that, "
                                   f"or change port = {self.server.game_port} in its [[server]] block in its "
                                   f"{self.server.config_path.name} (change its port there)"
                                   + (f", or its rcon_port = {self.server.rcon_port}"
                                      if self.server.rcon_port != self.server.game_port else ""))
                return
            if taken:
                self._set_phase("external")
                self.started = time.time()
                log.warning("[%s] already running, started some other way (something answers on RCON port %s). "
                            "Watching and moderating it; stop it and start it from here to let the "
                            "Superintendent restart it", self.name, self.server.rcon_port)
                return
            if taken is None:
                return  # not known yet (it's being found out in the background): never start onto a taken port
            if self.waiting_kind == "port":
                self._stop_waiting("its port is free")
        if self.record.wanted == "running" and not self.record.faulted and not self.server.errors:
            if self.renamed_to:
                return  # followed under its new name first (see _step_launch)
            if self.waiting_kind == "files" and time.monotonic() - self.waiting_checked < WAIT_RECHECK:
                return
            if self.fleet.stopping_all:
                return  # everything is being stopped: nothing starts meanwhile, or it'd be left running
            self._set_phase("launch")

    def _supervised_elsewhere(self) -> int | None:
        """The program's own supervisor for this server, alive and not one Huragok runs, as its supervision.json names
        it; None otherwise. Looked at most every SUPERVISION_LOOK seconds."""
        now = time.monotonic()
        if now - self._supervision_looked < SUPERVISION_LOOK:
            return self._supervision_seen
        self._supervision_looked = now
        self._supervision_seen = supervisor_running(self.server, self.pid)
        return self._supervision_seen

    def _status_is_ours(self) -> bool:
        """This folder's server writes its status.json every few seconds while it runs."""
        try:
            return time.time() - self.server.status_path.stat().st_mtime < OWN_STATUS_SECONDS
        except OSError:
            return False

    def _wait(self, kind: str, why: str) -> None:
        """It can't start yet: shown as WAITING with why, and looked at again (not counted as a failed start)."""
        if why != self.waiting_for:
            log.warning("[%s] waiting to start: %s", self.name, why)
        self.waiting_for, self.waiting_kind = why, kind
        self.waiting_checked = time.monotonic()
        self._set_phase("idle")

    def _stop_waiting(self, why: str) -> None:
        if self.waiting_for:
            log.info("[%s] no longer waiting: %s", self.name, why)
        self.waiting_for, self.waiting_kind = "", ""
        self.waiting_checked = float("-inf")

    def _prelaunch(self) -> str | None:
        """What the server lacks before it can start (content/gamefiles.py puts right what it can), or None. A mistake in
        that check never keeps a server from starting."""
        check = self.fleet.prelaunch
        if check is None:
            return None
        try:
            return check(self.server)
        except Exception:  # noqa: BLE001 - start it; the program says what's wrong if anything is
            log.exception("[%s] couldn't check what it needs before it starts; starting it anyway", self.name)
            return None

    def _step_launch(self) -> None:
        if not self._still_wanted():
            return
        if self.renamed_to and not self.alive:
            log.info("[%s] not started again under this name: it's %s in its dedicated.toml now, and Huragok picks it "
                     "up under that name within seconds", self.name, self.renamed_to)
            self._set_phase("idle")
            return
        if not self.alive:
            wait = self._prelaunch()
            if wait:
                self._wait("files", wait)
                return
            if self.waiting_kind == "files":
                self._stop_waiting("it has what it needs")
        if self.jobs and not self.alive:
            # The jobs waiting now run, and then it starts whatever they do: a job added while they run (one
            # re-adding itself after failing) waits for the next start instead of keeping it stopped for good.
            jobs, self.jobs = self.jobs, []
            self._run_task("prepare", self._run_jobs(jobs))
            self._set_phase("preparing")
            return
        self._launch()

    def _still_wanted(self) -> bool:
        if self.record.wanted != "running":
            self._set_phase("idle")
            return False
        if self.server.errors:
            self.note("not starting: " + "; ".join(self.server.errors))
            self._set_phase("idle")
            return False
        return True

    def _launch(self) -> None:
        self._run_ended("is starting again")
        self.started = time.time()
        self.record.last_start = self.started
        self._save()
        self.state.players.clear()
        start = self.backend.revive(self.server) if self.revive else self.backend.start(self.server)
        self.revive, self.adopted = False, False
        self._run_task("start", start)
        self._set_phase("booting")
        log.info("[%s] starting; allowing %s for it to answer", self.name, format_duration(self.setting("ready_seconds")))

    def _step_preparing(self) -> None:
        if self.task is not None:
            return
        if self.task_error is not None:
            log.error("[%s] a job before the start failed: %s", self.name, self.task_error)
            self.task_error = None
        if self._still_wanted():
            self._launch()  # always on to the start, never back to the jobs

    async def _run_jobs(self, jobs: list[StoppedJob]) -> None:
        left = list(jobs)
        try:
            while left:
                job = left[0]
                self.job_running = job.label
                log.info("[%s] while it's stopped: %s", self.name, job.label)
                try:
                    said = await asyncio.wait_for(job.run(), JOB_LIMIT)
                except TimeoutError:
                    log.error("[%s] %s took longer than %s; starting it anyway", self.name, job.label,
                              format_duration(JOB_LIMIT))
                except Exception:  # noqa: BLE001 - a job going wrong must never keep the server down
                    log.exception("[%s] %s went wrong; starting it anyway", self.name, job.label)
                else:
                    if said:
                        log.info("[%s] %s", self.name, said)
                left.pop(0)
        except asyncio.CancelledError:
            # Stopped while they ran: what didn't finish runs at the next start, unless a newer one replaced it.
            newer = {j.key for j in self.jobs}
            self.jobs = [j for j in left if j.key not in newer] + self.jobs
            raise
        finally:
            self.job_running = ""

    def add_job(self, job: StoppedJob) -> None:
        """Run `job` at the next start (a newer one with the same key replaces it)."""
        self.jobs = [j for j in self.jobs if j.key != job.key] + [job]

    def drop_job(self, key: str) -> bool:
        before = len(self.jobs)
        self.jobs = [j for j in self.jobs if j.key != key]
        return len(self.jobs) != before

    def _step_booting(self, now: float, alive: bool) -> None:
        if self.task is not None:
            return  # the start command is still running
        if self.task_error is not None:
            error, self.task_error = self.task_error, None
            self._fail(f"could not start: {error}")
            return
        if self.task_kind == "start":
            self.task_kind = ""
            self.client.wake()
        if self.backend.sees_processes and not alive:
            # Ended at once is how macOS stops a program it won't run (signal 9): the code, and what may be why
            code = self.backend.exit_code(self.server)
            self._fail("the server exited while it was starting" + (f" ({sysinfo.exit_text(code)})"
                                                                     if code is not None else ""), show_output=True)
            self._maybe_why(code, time.monotonic() - self.phase_since)
            return
        if self.state.connected or self.client.stopped_reason:
            self._ready(now)
            return
        if time.monotonic() - self.phase_since > float(self.setting("ready_seconds")):
            self._fail(f"the server never answered on RCON within {format_duration(self.setting('ready_seconds'))}",
                       kill=True, show_output=True)

    def _ready(self, now: float) -> None:
        self._set_phase("running")
        self.revive = False
        if self.started is None:
            self.started = self.backend.started_at(self.server) or now
        took = format_duration(now - (self.record.last_start or now))
        self.cause_said = ""  # it started: a cause seen again is said again
        if self.client.stopped_reason:
            log.error("[%s] up, but its console can't be used: %s", self.name, self.client.stopped_reason)
        else:
            log.info("[%s] up and answering RCON after %s", self.name, took)
        if self.coming_back:
            self.coming_back = False
            self.fleet.bus.emit("server.restarted", self.name, reason=self.stop_label, by=self.stop_by)
        else:
            self.fleet.bus.emit("server.ready", self.name, pid=self.pid)

    def _step_running(self, now: float, alive: bool) -> None:
        if not alive:
            self._crashed()
            return
        uptime = self.uptime or 0.0
        if (self.record.fail_count or self.record.retries) and uptime >= float(self.setting("good_run_seconds")):
            if self.record.retries:
                log.info("[%s] back to normal after FAULTED: up %s", self.name, format_duration(uptime))
            self.record.fail_count, self.record.retries = 0, 0
            self._save()
        if self.planned is not None and self.planned.when == "when_empty" and self.state.empty:
            self._trigger_plan()
            return
        if self._daily_due(now):
            if self.started is not None and uptime < DAILY_FRESH_SECONDS:  # not known: not taken for fresh
                log.info("[%s] daily restart skipped: it was restarted %s ago", self.name, format_duration(uptime))
                self.record.remember("restart", f"daily restart skipped: up {format_duration(uptime)}, refreshed already")
                self._save()
            elif self.planned is not None and self.planned.when == "after_game":
                log.info("[%s] daily restart: the restart already planned for after this game does it (%s)", self.name,
                         self.planned.reason or "no reason given")
                self.record.remember("restart", "daily restart: done by the restart planned for after this game")
                self._save()
            else:
                # After the game, like a mod or program update's: a game in progress (a Forge session's save) is never
                # cut for it (the host, 22 Nov 2026). Nobody on: at once. It takes over a restart planned for when
                # nobody's on: that one's jobs run at this restart all the same.
                self.plan("after_game", "daily restart", self.settings.name, None)

    def _daily_due(self, now: float) -> bool:
        spec = self.settings.of(self.server).daily_restart
        local = datetime.fromtimestamp(now)
        # Today's slot, and yesterday's: a slot close to midnight (23:45) is still due a little after it, when the
        # server was busy or not up long enough until then. Each slot fires once, kept by its own date.
        for day in (local, local - timedelta(days=1)):
            slot = daily_slot(spec, day)
            if slot is None:
                return False
            date = slot.strftime("%Y-%m-%d")
            if self.record.daily_last_fired == date:
                continue
            # Only inside a short window after the slot, so a supervisor opened at noon
            # doesn't decide it missed 04:00 and restart everything. Compared as instants, not
            # clock readings: on the night the clocks go forward, a slot inside the skipped hour
            # (02:30) is never read off the clock, but its instant still comes.
            at = slot.timestamp()
            if at <= now < at + DAILY_WINDOW:
                self.record.daily_last_fired = date
                self._save()
                return True
        return False

    def next_daily_text(self) -> str:
        spec = self.settings.of(self.server).daily_restart
        slot = next_daily(spec, datetime.now())
        if slot is None:
            return ""
        return f"daily restart {spec} (in {format_duration((slot - datetime.now()).total_seconds())})"

    def _step_countdown(self, now: float, alive: bool) -> None:
        countdown = self.countdown
        if countdown is None:
            self._set_phase("running")
            return
        if not alive and not countdown.console:  # (one started elsewhere isn't ours to watch: its console says)
            log.warning("[%s] the server exited on its own during the countdown", self.name)
            self.countdown = None
            self.coming_back = countdown.coming_back
            self.stop_manual = countdown.manual
            self._complete_stop(died=True)
            return
        if countdown.step == "ladder" and countdown.target is not None:
            mono = time.monotonic()
            remaining = countdown.target - mono
            due = [r for r in countdown.pending if remaining <= r]
            if due:
                fire = min(due)
                countdown.pending = [r for r in countdown.pending if r < fire]
                self._say(warning_text(fire, countdown.label, countdown.coming_back))
                countdown.warned = True
            if remaining <= 0:
                countdown.step = "go"
            elif self.state.empty:
                countdown.empty_since = countdown.empty_since if countdown.empty_since is not None else mono
                if mono - countdown.empty_since >= float(self.setting("empty_seconds")):
                    log.info("[%s] everyone left during the countdown; %s now", self.name,
                             "restarting" if countdown.coming_back else "stopping")
                    countdown.step = "go"
            else:
                countdown.empty_since = None
        if countdown.step == "go":
            self._begin_stop()

    def _step_stopping(self, now: float, alive: bool) -> None:
        if self.task is not None:
            return
        error, self.task_error = self.task_error, None
        if error is not None:
            log.error("[%s] stopping failed: %s", self.name, error)
        if alive and self.backend.sees_processes:
            # The backend sees the process, so this is certain: it's still running. Calling it stopped would
            # have it picked up again as running at the next tick, the stop (or the restart) silently undone.
            self._stop_failed(error or "its process is still running after the stop")
            return
        if alive and time.monotonic() - self.phase_since < float(getattr(self.backend, "stop_timeout", 30.0)) + 10:
            return  # inferred from its RCON and status.json, which take a while to go quiet
        if alive:
            self.note("still reachable after the stop; carrying on anyway", 60)
        self._complete_stop()

    def _stop_failed(self, why: str) -> None:
        """The stop didn't end the process: it's still up and still ours, so it's running, and nothing pretends
        otherwise (a `stop everything` is told, and a restart reports nothing restarted)."""
        what = "restart" if self.coming_back else "stop"
        pid = self.pid
        self.stop_failed = why
        self.coming_back = self.failing = False
        self.countdown = None
        log.error("[%s] couldn't stop it: %s. It's still running, so the %s didn't happen. End %s by hand "
                  "(Task Manager, or kill), then start it here", self.name, why, what,
                  f"process {pid}" if pid else "its process")
        self.flags["stop"] = f"! couldn't stop it: {why}"[:120]
        self.record.remember("stop", f"couldn't stop it: {why}")
        self._save()
        if self.started is None:
            self.started = self.backend.started_at(self.server) or time.time()
        self._set_phase("running")

    def _step_restarting(self, now: float) -> None:
        if self.task is not None:
            return
        if self.task_error is not None:
            error, self.task_error = self.task_error, None
            self._fail(f"the restart command failed: {error}")
            return
        self._run_ended("is starting again")
        self.started = time.time()
        self.record.last_start = self.started
        self._save()
        self.client.wake()
        if self.record.wanted != "running" and self.backend.can_stop:
            # A stop asked for while the restart command ran: it can't be interrupted, so it's honoured now.
            log.info("[%s] restarted, and a stop was asked for meanwhile: stopping it", self.name)
            self.coming_back = False
            self.stop_label = self.stop_label or "manual stop"
            self._run_task("stop", self.backend.stop(self.server))
            self._set_phase("stopping")
            return
        self._set_phase("booting")

    def _step_backoff(self, now: float, alive: bool) -> None:
        if alive:
            self._adopt()
            return
        if self.record.wanted != "running":
            self._set_phase("idle")
            return
        if time.monotonic() >= self.backoff_until and not self.fleet.stopping_all:
            self._set_phase("launch")

    def _step_external(self, alive: bool) -> None:
        if alive:
            return
        if self.backend.sees_processes and (self.fleet.ports.in_use(self.server) is not False
                                            or self._supervised_elsewhere() is not None):
            return  # its port is still taken (or that isn't known yet), or its own supervisor still runs
        log.info("[%s] no longer running", self.name)
        if self.planned is not None and self.planned.console:
            self.planned = None  # its console's restart: nothing to restart now
        self.started = None
        self._run_ended("stopped")
        self._set_phase("idle" if self.backend.can_start else "offline")

    # Helpers for the steps -------------------------------------------------------------------

    def _run_task(self, kind: str, coroutine: Awaitable[None]) -> None:
        if self.task is not None and not self.task.done():
            self.task.cancel()
        self.task_kind = kind
        self.task_error = None
        self.task = asyncio.ensure_future(coroutine)

    def _say(self, text: str) -> asyncio.Task[Any] | None:
        """A chat line whose answer only matters if it went wrong. Returns its task, for a stop that waits for it."""
        if getattr(self.client, "no_console", False):  # nothing can be said on a server without a console: warned once
            log.debug("[%s] not announced (no console): %s", self.name, text)
            return None
        if not self.client.connected:
            self.note(f"could not announce (RCON not connected): {text}", 60)
            return None

        async def send() -> None:
            try:
                await self.client.command("say", text)
            except RconError as error:
                log.warning("[%s] could not announce (%s): %s", self.name, error, text)

        return background(send(), f"[{self.name}] an announcement", log)

    async def _stop_after(self, said: asyncio.Task[Any] | None) -> None:
        """The stop, once the last chat line ("shutting down now") is through, or ANNOUNCE_SECONDS on. On a Mac the stop
        signal is instant and the line was lost every time with players on (29 Nov 2026); Windows' Ctrl+Break helper
        was slow enough to hide it."""
        if said is not None and not said.done():
            await asyncio.wait({said}, timeout=ANNOUNCE_SECONDS)
        await self.backend.stop(self.server)

    def _adopt(self) -> None:
        """Someone else started it, or a closed supervisor did: take it from here. Nothing about it changes."""
        self.started = self.backend.started_at(self.server) or time.time()
        self.adopted = True
        self.record.wanted, self.record.faulted, self.record.fault_reason = "running", False, ""
        self._save()
        self._set_phase("running")
        pid = self.pid
        log.info("[%s] already running%s (up %s); looking after it now", self.name,
                 f" as process {pid}" if pid else "", format_duration(self.uptime or 0))
        self.fleet.bus.emit("server.adopted", self.name, pid=pid)

    @property
    def pid(self) -> int | None:
        getter = getattr(self.backend, "pid", None)
        return getter(self.server) if getter else self.state.pid

    def _crashed(self) -> None:
        uptime = self.uptime or 0.0
        code = self.backend.exit_code(self.server)
        how = f" ({sysinfo.exit_text(code)})" if code is not None else ""  # a signal by name: SIGKILL, SIGSEGV
        if self.backend.sees_processes:
            # A run picked up after Huragok itself started again isn't its child: how it ended can't be known
            unknown = "" if code is not None or not self.adopted else \
                " (its exit code can't be known: Huragok picked this run up after starting again, so didn't start it)"
            log.error("[%s] the server exited on its own after %s%s%s", self.name, format_duration(uptime), how,
                      unknown)
        else:  # no process to watch: its console and status.json went quiet, so it died or hung
            log.error("[%s] the server stopped answering after %s (RCON gone and status.json not written for %s): "
                      "it died or hung", self.name, format_duration(uptime), format_duration(SEEN_UP_ALIVE_SECONDS))
        self.record.remember("crash", f"exited after {format_duration(uptime)}{how}")
        self.fleet.bus.emit("server.crashed", self.name, why=f"exited after {format_duration(uptime)}{how}",
                            uptime=uptime, exit_code=code)
        for line in self.backend.last_console_lines(self.server, 4):
            log.error("[%s]   | %s", self.name, line)
        self._maybe_why(code, uptime)
        self.backend.forget(self.server)
        self.started = None
        self.state.players.clear()
        self._run_ended("exited")
        self.revive = not self.backend.sees_processes
        if self.record.wanted != "running":
            self._set_phase("idle")
            return
        if uptime >= float(self.setting("good_run_seconds")):
            self.record.fail_count, self.record.retries = 0, 0
        self._register_failure()

    def _maybe_why(self, code: int | None, uptime: float) -> None:
        """What may be why a server ended, for a log that's read far from the computer (the first Mac): a signal said
        in words, and whatever stops the program itself from running (macOS's quarantine ends it with signal 9)."""
        if hint := sysinfo.signal_hint(code, uptime):
            log.error("[%s] %s", self.name, hint)
        if code is not None and code != -getattr(signal, "SIGKILL", 9):
            return  # it ran and ended itself (an exit code), or crashed: its own last lines say why, not the quarantine
        for problem in [*self.backend.program_problems(self.server), *self.backend.program_notes(self.server)]:
            log.error("[%s] maybe why: %s", self.name, problem)

    def _fail(self, why: str, *, kill: bool = False, show_output: bool = False) -> None:
        log.error("[%s] %s", self.name, why)
        lines = self.backend.last_console_lines(self.server, 40) if show_output else []
        for line in lines[-6:]:
            log.error("[%s]   | %s", self.name, line)
        self.fleet.bus.emit("server.start_failed", self.name, why=why, lines=since_start(lines))
        self._run_ended("didn't start")
        self.revive = not self.backend.sees_processes
        # Without a process to watch, one that never answered and writes no status.json may still be running, hung:
        # its stop command runs. (One whose status.json is fresh is up, only its console doesn't answer: left be.)
        stoppable = self.alive if self.backend.sees_processes else self.backend.can_stop and not self.alive
        if kill and stoppable:
            log.warning("[%s] %s: it never finished starting", self.name, "ending the process"
                        if self.backend.sees_processes else "running its stop command")
            self.failing = True
            self.coming_back = False
            self._run_task("stop", self.backend.stop(self.server, timeout=5))
            self._set_phase("stopping")
            return
        self.backend.forget(self.server)
        self.started = None
        self._register_failure()

    def _run_ended(self, how: str) -> None:
        """A run of the server is over (or a new one is starting): what belonged to that run goes with it. A restart
        planned for after its game has in effect happened (a daily restart, a crash, a stop), so it mustn't restart
        the next run; nor may that run's first lobby count as the old game ending. Jobs are kept: they run at the
        next start, whatever brings it."""
        self.playing = None
        self.stop_failed = ""
        self.flags.pop("stop", None)
        if self.planned is not None:
            plan, self.planned = self.planned, None
            log.info("[%s] the restart planned %s (%s) is dropped: the server %s", self.name,
                     plan.when.replace("_", " "), plan.reason or "no reason given", how)

    def _register_failure(self) -> None:
        """Crashes back off, and several in a row mean stop trying rather than thrash all night. A cause the program
        names (known_cause) is said once, and is the fault's reason when it comes to that."""
        self.record.fail_count += 1
        self._save()
        cause = known_cause(since_start(self.backend.last_console_lines(self.server, 40)))
        if cause and cause != self.cause_said:
            log.error("[%s] it won't start: %s", self.name, cause)
        self.cause_said = cause
        limit = int(self.setting("max_failures"))
        fails = self.record.fail_count
        if fails >= limit:
            self._enter_faulted(f"{fails} starts in a row failed: {cause}." if cause
                                else f"{fails} starts in a row failed or died soon after starting.")
            return
        ladder = [float(d) for d in self.setting("backoff_seconds")] or [5.0]
        delay = ladder[min(fails - 1, len(ladder) - 1)]
        if delay > 0:
            log.warning("[%s] trying again in %s (failure %s of %s)", self.name, format_duration(delay), fails, limit)
            self.backoff_until = time.monotonic() + delay
            self._set_phase("backoff")
        else:
            log.warning("[%s] trying again now (failure %s of %s)", self.name, fails, limit)
            self._set_phase("launch")

    def _retry_delay(self) -> float | None:
        """Seconds until the next try after FAULTED (the cool-downs in turn, the last repeating), or None: off."""
        minutes = [float(m) for m in self.setting("faulted_retry_minutes") or []]
        return minutes[min(self.record.retries, len(minutes) - 1)] * 60 if minutes else None

    def _retry_text(self) -> str:
        """When it tries again, as the window and the log say it: "at 03:41 (in 29m)"."""
        at = self.record.retry_at
        if at is None:
            return ""
        return f"at {time.strftime('%H:%M', time.localtime(at))} (in {format_duration(max(0.0, at - time.time()))})"

    def _enter_faulted(self, why: str) -> None:
        delay = self._retry_delay()
        self.record.faulted, self.record.fault_reason = True, why
        self.record.retry_at = time.time() + delay if delay is not None else None
        self.record.remember("faulted", why)
        self._save()
        path = self.settings.faulted_file(self.server.slug)
        typed = launcher()  # what the host types to run Huragok
        then = self._retry_delay_after_this()
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            title = f"{self.name} · stopped trying at {time.strftime('%Y-%m-%d %H:%M:%S')}"
            console = self.settings.console_log(self.server.slug)
            if self.record.retry_at is not None:
                todo = [f"Next try    {self._retry_text()}, then every {format_duration(then)} until a run lasts "
                        f"{format_duration(float(self.setting('good_run_seconds')))}",
                        f"What to do  fix the cause if the lines below show one; S in the window (or {typed} "
                        f"restart \"{self.name}\") starts it at once"]
            else:
                todo = [f"What to do  fix the cause, then start it again: S in the window, or {typed} restart "
                        f"\"{self.name}\""]
            lines = [title, "─" * max(60, len(title)), "",
                     f"Why         {why}",
                     *todo,
                     f"Its folder  {self.server.folder}",
                     f"Its console {console}", "",
                     "──── The last lines of its console ────", "",
                     *self.backend.last_console_lines(self.server, 200)]
            path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        except OSError:
            pass
        if self.record.retry_at is not None:
            log.error("[%s] STOPPED TRYING FOR NOW - it tries once more %s", self.name, self._retry_text())
        else:
            log.error("[%s] STOPPED - THE SERVER WILL NOT COME BACK ON ITS OWN ([restarts] faulted_retry_minutes "
                      "= [])", self.name)
        log.error("[%s] %s", self.name, why)
        log.error("[%s] Details and the last lines of its output: %s. Fix the cause if they show one; S starts it "
                  "at once.", self.name, path)
        self.fleet.bus.emit("server.faulted", self.name, reason=why, retry_at=self.record.retry_at)
        self._set_phase("faulted")

    def _retry_delay_after_this(self) -> float:
        """The cool-down after the coming try, should that fail too (for saying "then every …")."""
        minutes = [float(m) for m in self.setting("faulted_retry_minutes") or []] or [0.0]
        return minutes[min(self.record.retries + 1, len(minutes) - 1)] * 60

    def _step_faulted(self) -> None:
        """FAULTED is a pause: after its cool-down, one more try. A failure brings it straight back here with the
        next cool-down; a run that lasts good_run_seconds is back to normal (_step_running)."""
        at = self.record.retry_at
        if at is None or time.time() < at:
            return
        if self.record.wanted != "running" or self.server.errors or not (self.backend.can_start
                                                                         or self.backend.restart_only):
            return  # stopped by a person since, or it can't be started from here: it waits, as it is
        if self.fleet.stopping_all:
            return  # everything is being stopped: its try waits, or it'd be left running
        self.record.retries += 1
        self.record.retry_at = None
        reason = self.record.fault_reason
        self.record.faulted, self.record.fault_reason = False, ""
        # One try, not a new ladder: a failure goes straight back to FAULTED (and waits the next cool-down).
        self.record.fail_count = max(int(self.setting("max_failures")) - 1, 0)
        self.record.remember("start", f"tried again after FAULTED (try {self.record.retries}): {reason}")
        self._save()
        log.warning("[%s] trying again after FAULTED (try %s): %s", self.name, self.record.retries, reason)
        self.fleet.bus.emit("server.fault_retry", self.name, attempt=self.record.retries, reason=reason)
        if not self.backend.can_start:
            self.revive = True  # only a restart command: the try is a restart (CommandBackend.revive), not a start
        self._set_phase("launch")

    def _begin_countdown(self, reason: str, *, coming_back: bool, manual: bool, by: str, immediate: bool = False,
                         seconds: float | None = None, steps: bool = False, console: bool = False) -> None:
        """`seconds`: a countdown of that length, warned at its start and 10 s before; with `steps` (a person's own
        length: !restartserver 7m), at its start and then at the usual warn_seconds below it. `console`: it ends in the
        server's own console's `restart now` (_restart_by_console)."""
        usual = sorted({float(s) for s in self.setting("warn_seconds") if float(s) > 0}, reverse=True)
        if seconds is None:
            rungs = usual
        elif steps:
            rungs = sorted({float(seconds), *(s for s in usual if s < float(seconds))}, reverse=True)
        else:
            rungs = sorted({s for s in (float(seconds), 10.0) if 0 < s <= float(seconds)}, reverse=True)
        countdown = Countdown(reason, coming_back, manual, by, rungs, None, console=console)
        label = countdown.label
        self.stop_failed = ""  # a new try: a `stop everything` waits for this one
        self.flags.pop("stop", None)
        verb = "restart" if coming_back else "stop"
        log.info("[%s] %s requested: %s", self.name, verb, label)
        self.record.remember(verb, f"{label} (by {by})" if by and by != self.settings.name else label)
        self._save()
        if coming_back and not manual:
            cutoff = time.time() - 3600
            self.record.restart_times = [t for t in self.record.restart_times if t > cutoff] + [time.time()]
            self._save()
            if len(self.record.restart_times) > MANY_RESTARTS:
                log.warning("[%s] %d automatic restarts in the last hour: something may be restarting it again and "
                            "again (V shows why each one happened)", self.name, len(self.record.restart_times))
        if immediate:
            countdown.step = "go"
        elif self.state.empty:  # its players read since the console connected: not just not yet known
            log.info("[%s] skipping the countdown: nobody is connected", self.name)
            countdown.step = "go"
        elif not rungs:
            countdown.step = "go"
        else:
            if not self.state.connected:
                log.warning("[%s] the player count is unknown (RCON not connected), so running the full countdown "
                            "to be safe", self.name)
            countdown.target = time.monotonic() + rungs[0]
        self.countdown = countdown
        self._set_phase("countdown")
        self.fleet.bus.emit("server.countdown", self.name, reason=label, coming_back=coming_back,
                            seconds=rungs[0] if countdown.step == "ladder" and rungs else 0, by=by)
        if countdown.step == "go":
            self._begin_stop()  # right away, not at the next tick

    def _begin_stop(self) -> None:
        countdown = self.countdown
        if countdown is not None and countdown.console:
            self._restart_by_console(countdown)
            return
        self.countdown = None
        coming_back = countdown.coming_back if countdown else self.coming_back
        label = countdown.label if countdown else self.stop_label
        self.coming_back = coming_back
        self.stop_label = label
        self.stop_by = countdown.by if countdown else self.settings.name
        self.stop_manual = bool(countdown and countdown.manual)
        self.stop_failed = ""
        self.flags.pop("stop", None)
        said = None
        if self.state.connected and self.players:
            said = self._say(callout("now", "Server is restarting now: join again in a minute or two." if coming_back
                                     else "Server is shutting down now."))
        if coming_back:
            self.fleet.bus.emit("server.restarting", self.name, reason=label, by=self.stop_by)
        if coming_back and self.backend.restart_only:
            self._run_task("restart", self.backend.restart(self.server))
            self._set_phase("restarting")
            return
        log.info("[%s] %s: stopping the server", self.name, "restart" if coming_back else "stop")
        self._run_task("stop", self._stop_after(said))
        self._set_phase("stopping")

    def _started_elsewhere(self) -> bool:
        """Started some other way, on a backend that sees processes: never stopped, started or killed from here. Its own
        console's `restart` is the one way it's restarted (a countdown to one counts too)."""
        return self.backend.sees_processes and (self.phase == "external" or (
            self.phase == "countdown" and self.countdown is not None and self.countdown.console))

    def _restart_by_console(self, countdown: Countdown) -> None:
        """A server started some other way, restarted through its own console's `restart now`: only its game restarts,
        its process (the program's own supervisor) stays (S1b), so nothing here stops, starts or kills it (0.7.0,
        answer 30). It stays "external" throughout."""
        self.countdown = None
        self._set_phase("external")
        if self.fleet.stopping_all or self.fleet.closing:
            log.info("[%s] its restart is called off: Huragok is stopping (it wasn't started from here, so it's left "
                     "running)", self.name)
            return
        if self.state.connected and self.players:
            self._say(callout("now", "Server is restarting now: join again in a minute or two."))
        self.fleet.bus.emit("server.restarting", self.name, reason=countdown.label, by=countdown.by)
        log.info("[%s] restart: through its own console (`restart now`), as it wasn't started from here: its game "
                 "restarts, its process stays", self.name)

        async def send() -> None:  # the one way a game is restarted over its console (restart_worker)
            result = await self.restart_worker(now=True, reason=countdown.label, by=countdown.by)
            if not result.ok:
                log.warning("[%s] couldn't restart it through its console: %s", self.name, result.message)

        self._run_task("console restart", send())

    def restarts_lately(self) -> int:
        """Automatic restarts in the last hour: a count, shown and logged, that holds nothing up."""
        cutoff = time.time() - 3600
        return sum(1 for t in self.record.restart_times if t > cutoff)

    def _complete_stop(self, *, died: bool = False) -> None:
        self.started = None
        self.state.players.clear()
        self._run_ended("stopped")
        if died:
            self.backend.forget(self.server)
        self.revive = died and not self.backend.sees_processes
        if self.failing:
            self.failing = False
            self.revive = not self.backend.sees_processes
            # An S or R pressed during this clean-up is a start, which the failure's backoff makes anyway: kept,
            # it called the next first start a restart, with an old reason.
            self.coming_back, self.stop_manual = False, False
            self._register_failure()
            return
        if self.coming_back and self.record.wanted == "running":
            self._set_phase("launch")
            return
        self.coming_back = False
        if self.record.wanted != "stopped":
            self.record.wanted = "stopped"
            self._save()
        log.info("[%s] stopped%s", self.name, " (it exited on its own before it could be stopped cleanly)" if died else "")
        self._set_phase("idle")

    # Planned restarts (after this game, when empty) ----------------------------------------------

    def plan(self, when: str, reason: str, by: str, countdown: float | None, *, manual: bool = False,
             tell: str = "", console: bool = False) -> PlannedRestart:
        """`tell`: what players read when it waits for the game to end (a Workshop update's own words); the usual
        "This server restarts after this game" otherwise. `console`: through the server's own console's `restart`
        (a server started some other way)."""
        plan = PlannedRestart(self.name, when, reason, by, requested=time.time(), countdown=countdown,
                              since=time.monotonic(), manual=manual, console=console)
        self.planned = plan
        if not console:  # one started some other way is never started from here: whether it's wanted isn't ours
            self.record.wanted = "running"
            self._save()
        if self.state.phase == "playing" and self.playing is None:
            self.playing = (self.state.map, self.state.mode)
        log.info("[%s] restart planned (%s): %s", self.name, when.replace("_", " "), reason or "no reason given")
        self.fleet.bus.emit("server.restart_planned", self.name, when=when, reason=reason, by=by)
        if self.state.empty:
            log.info("[%s] nobody is on, so it restarts now%s", self.name, f": {reason}" if reason else "")
            self._trigger_plan()
        elif when == "after_game" and self.state.phase == "finished":
            self._trigger_plan()
        elif when == "after_game":
            self._say(tell or callout("after game", "This server restarts after this game"
                                      + (f": {reason.rstrip('.')}." if reason else ".")))
        return plan

    def on_phase(self, event: Event) -> None:
        phase, game = event.get("phase"), (event.get("map"), event.get("mode"))
        if phase == "playing":
            self.playing = game
            return
        # The server can send `finished` for the next game before it starts (seen on
        # 0.9.18), which must not count: only the game that was being played ends it.
        # An ODST server (0.9.19) goes from its game straight back to a new lobby.
        ended = phase == "finished" and self.playing == game or phase == "no_game" and self.playing is not None
        if not ended:
            return
        self.playing = None
        if self.planned is not None and self.planned.when == "after_game" and self.phase == self._plan_phase():
            self._trigger_plan()

    def on_crash(self, event: Event) -> None:
        """The game ended by a crash (the server program restarting its server by itself, or one seen here): the game
        being played is over, so the next run's first lobby isn't its end. A restart planned for after the game, and
        its jobs, wait for the end of the next game: the program's own restart ran none of them (audit 2026-11, 8.3)."""
        self.playing = None

    def on_leave(self, event: Event) -> None:
        if self.planned is None or self.phase != self._plan_phase():
            return
        others = [p for p in self.state.players.values() if p.number != event.get("number")]
        if not others:
            self._trigger_plan()

    def _plan_phase(self) -> str:
        """The phase its planned restart goes ahead from: "external" for one through its own console."""
        return "external" if self.planned is not None and self.planned.console else "running"

    def _trigger_plan(self) -> None:
        phase = self._plan_phase()
        plan, self.planned = self.planned, None
        if plan is None or self.phase != phase:
            return
        seconds = plan.countdown if plan.countdown is not None else float(self.setting("after_game_seconds"))
        self._begin_countdown(plan.reason, coming_back=True, manual=plan.manual, by=plan.by,
                              immediate=seconds is not None and seconds <= 0, seconds=seconds, console=plan.console)

    # What a person asks for ----------------------------------------------------------------------

    def _notice(self) -> None:
        """A request can't wait for the next tick: if the server is up and we haven't seen it yet, see it now."""
        if self.phase in ("idle", "backoff", "faulted", "offline") and self.alive:
            self._seen_up()

    def _stopping_everything(self) -> Result | None:
        """While every server is being stopped (start.cmd stop, the console's stop), none is started, restarted or kept
        running: Huragok waits for each to stop before it goes, so one brought back would keep it waiting for good."""
        if self.fleet.closing:
            return Result(False, "Huragok is closing; start it again once Huragok is back")
        if self.fleet.stopping_all:
            return Result(False, "every server is being stopped, Huragok too; start it again once Huragok is back")
        return None

    def start(self) -> Result:
        self._notice()
        if refused := self._stopping_everything():
            return refused
        if not self.backend.can_start:
            return Result(False, f"backend = {self.backend.name} can't start servers")
        if self.server.errors:
            return Result(False, "not starting: " + "; ".join(self.server.errors))
        if self.phase == "external":
            return Result(False, "it's already running, started some other way")
        self.record.wanted, self.record.faulted, self.record.fault_reason, self.record.fail_count = \
            "running", False, "", 0
        self.record.retry_at, self.record.retries = None, 0
        self.waiting_checked = float("-inf")
        self._save()
        if self.phase in ("idle", "faulted", "backoff", "offline"):
            log.info("[%s] start requested", self.name)
            self.record.remember("start", "started from here")
            self._save()
            self._set_phase("launch")
            return Result(True, "starting")
        if self.phase == "countdown" and self.countdown and not self.countdown.coming_back:
            return self.cancel()
        if self.phase == "stopping":
            self.coming_back = True
            self.stop_manual = True  # asked for: not an automatic restart
            return Result(True, "it will start again once it has stopped")
        return Result(True, "already running" if self.phase in UP else "already starting")

    def stop(self, *, immediate: bool = False, reason: str = "", manual: bool = True,
             by: str = "") -> Result:
        self._notice()
        if self._started_elsewhere():
            return Result(False, "it wasn't started from here, so the Superintendent can't stop it; stop it the way it "
                                 "was started")
        if not self.backend.can_stop:
            return Result(False, f"backend = {self.backend.name} can't stop servers")
        self.planned = None
        self.record.wanted = "stopped"
        self._save()
        phase = self.phase
        if phase in ("running", "external"):
            self._begin_countdown(reason or "manual stop", coming_back=False, manual=manual, by=by or self.settings.name,
                                  immediate=immediate)
            return Result(True, "stopping now" if immediate or self.countdown is None or self.countdown.step == "go"
                          else "stopping (warning players first)")
        if phase == "countdown" and self.countdown:
            self.countdown.coming_back = False
            if immediate:
                self.countdown.step = "go"
            log.info("[%s] the countdown now ends in a stop", self.name)
            return Result(True, "the countdown now ends in a stop")
        if phase in ("booting", "launch"):
            self.coming_back = False
            self.stop_label = reason or "manual stop"
            log.info("[%s] stop requested while starting", self.name)
            self._run_task("stop", self.backend.stop(self.server))
            self._set_phase("stopping")
            return Result(True, "it was still starting; stopping it")
        if phase == "preparing":
            # Stopped already, running the jobs before its start: those are called off (what they hadn't finished
            # runs at its next start) and it stays stopped.
            label = self.job_running or "the jobs before its start"
            if self.task is not None:
                self.task.cancel()
            log.info("[%s] stop requested while it was stopped for %s: called off; it stays stopped", self.name,
                     label)
            self._set_phase("idle")
            return Result(True, f"it was stopped for {label}; that's called off and it stays stopped")
        if phase == "restarting":
            self.coming_back = False
            return Result(True, "its restart command is running; it's stopped once that's done")
        if phase == "stopping":
            self.coming_back = False
            return Result(True, "already stopping; it will stay stopped")
        if phase in ("backoff", "faulted"):
            self._set_phase("idle")
            return Result(True, "it will stay stopped")
        return Result(True, "it is not running")

    def restart(self, *, immediate: bool = False, reason: str = "", manual: bool = True, by: str = "",
                when: str = "now", countdown: float | None = None, tell: str = "", console: bool = False) -> Result:
        """`console`: a server started some other way may be restarted through its own console's `restart` (its game
        restarts, its process stays), for an update (0.7.0, answer 30); a person's restart of one is still refused.
        Ignored for a server Huragok started."""
        self._notice()
        if refused := self._stopping_everything():
            return refused
        console = console and self._started_elsewhere()
        if self._started_elsewhere() and not console:
            return Result(False, "it wasn't started from here, so the Superintendent can't restart it; stop it the way "
                                 "it was started, then start it from here")
        if console and getattr(self.client, "no_console", False):
            return Result(False, "it wasn't started from here and has no console, so it can't be restarted from here")
        if not self.backend.can_restart:
            return Result(False, f"backend = {self.backend.name} can't restart servers")
        if when not in WHEN:
            return Result(False, f"when must be one of {', '.join(WHEN)}")
        by = by or self.settings.name
        if when != "now":
            if self.phase not in ("running", "external"):
                return Result(False, f"it isn't running ({self.phase})")
            self.plan(when, reason, by, countdown, manual=manual, tell=tell, console=console)
            return Result(True, f"restart planned {when.replace('_', ' ')}")
        if self.planned is not None and self.phase in ("running", "external", "countdown"):
            log.info("[%s] the restart planned %s is now a restart now", self.name, self.planned.when.replace("_", " "))
            self.planned = None  # one restart now, not another after the next game
        if not console:
            self.record.wanted = "running"
            self._save()
        phase = self.phase
        if phase in ("running", "external"):
            self._begin_countdown(reason or ("manual restart" if manual else ""), coming_back=True, manual=manual,
                                  by=by, immediate=immediate or (countdown is not None and countdown <= 0),
                                  seconds=countdown if countdown else None, steps=manual, console=console)
            return Result(True, "restarting now" if self.countdown is None or self.countdown.step == "go"
                          else "restarting (warning players first)")
        if phase == "countdown" and self.countdown:
            self.countdown.coming_back = True
            self.countdown.manual = self.countdown.manual or manual
            if immediate:
                self.countdown.step = "go"
            return Result(True, "the countdown now ends in a restart")
        if phase in ("stopping", "restarting"):
            self.coming_back = True
            self.stop_manual = self.stop_manual or manual
            return Result(True, "it will start again once it has stopped")
        if phase in ("booting", "launch", "preparing"):
            return Result(False, "it is still starting")
        return self.start()

    # Over its console: the game worker restarted, or the program stopped its own way -------------------------------

    async def restart_worker(self, *, now: bool = False, reason: str = "", by: str = "") -> Result:
        """RCON `restart` (`restart now` with `now`): the program restarts its game worker and keeps its own
        supervisor, so what the supervisor holds stays (a downloaded Workshop update goes in before the new worker
        opens the map: S1b, back in the lobby within seconds, no crash counted). `restart` alone waits until nobody is
        on; `now` drops whoever is. The process stays up, so the phase doesn't change. The one restart a server
        Huragok didn't start gets (phase external, answer 30): it's never stopped, started or killed from here."""
        if self.phase not in ("running", "external"):
            return Result(False, f"it isn't running ({self.phase})")
        if getattr(self.client, "no_console", False) or not self.client.connected:
            return Result(False, "its console isn't connected")
        line = "restart now" if now else "restart"
        try:
            reply = await self.client.command(line, by=by or self.settings.name, timeout=15)
        except RconError as error:
            return Result(False, str(error))
        if not reply.ok:
            return Result(False, reply.text or "refused", reply.text)
        why = reason or "a restart of its game"
        log.info("[%s] its game restarted over the console (%s): %s", self.name, line, why)
        self.record.remember("restart", f"{why} (its game only, over the console)")
        self._save()
        self.fleet.bus.emit("server.worker_restarted", self.name, reason=why, by=by or self.settings.name, now=now)
        return Result(True, "restarting its game", reply.text)

    def quit(self, *, reason: str = "", by: str = "") -> Result:
        """Stopped with RCON `quit`, the program's own clean stop: it ends in under a second and deletes the Workshop
        download it held, where ending the process leaves that behind as a 1 GB `.workshop-*` folder (S1b). It stays
        stopped until it's started again. Without a console, or if the process outlives the quit, the usual stop."""
        if self.phase == "external":
            return Result(False, "it wasn't started from here, so the Superintendent doesn't stop it")
        if not self.backend.sees_processes:
            return Result(False, f"backend = {self.backend.name} stops it its own way, not over its console")
        if self.phase != "running":
            return Result(False, f"it isn't running ({self.phase})")
        self.planned = None
        self.record.wanted = "stopped"
        self.coming_back = self.stop_manual = False
        self.stop_label, self.stop_by, self.stop_failed = reason or "stop", by or self.settings.name, ""
        self.flags.pop("stop", None)
        log.info("[%s] stop requested: %s (over its console: quit)", self.name, self.stop_label)
        self.record.remember("stop", self.stop_label)
        self._save()
        self._run_task("stop", self._quit_then_stop())
        self._set_phase("stopping")
        return Result(True, "stopping")

    async def _quit_then_stop(self) -> None:
        if self.client.connected and not getattr(self.client, "no_console", False):
            try:
                await self.client.command("quit", by=self.stop_by, timeout=5)
            except RconError:
                pass  # its console closes as the program goes: no answer is expected
            for _ in range(int(QUIT_WAIT / 0.2)):
                if not self.backend.alive(self.server):
                    break
                await asyncio.sleep(0.2)
        await self.backend.stop(self.server)  # gone already: only what's kept about it; still there: the usual stop

    def cancel(self) -> Result:
        if refused := self._stopping_everything():
            return refused
        if self.phase == "countdown" and self.countdown and self.countdown.step == "ladder":
            countdown, self.countdown = self.countdown, None
            if countdown.warned:
                self._say(callout("cancelled", ("The server restart has been cancelled." if countdown.coming_back
                                                else "The server shutdown has been cancelled.") + f" {SIGN_OFF}"))
            if countdown.coming_back and not countdown.manual and self.record.restart_times:
                self.record.restart_times.pop()  # counted as it began: a restart that didn't happen isn't one
            if not countdown.console:
                self.record.wanted = "running"
            self._save()
            log.info("[%s] countdown cancelled (%s)", self.name, countdown.label)
            self.fleet.bus.emit("server.countdown_cancelled", self.name, reason=countdown.label)
            self._set_phase("external" if countdown.console else "running")
            return Result(True, "cancelled")
        if self.planned is not None:
            plan, self.planned = self.planned, None
            log.info("[%s] planned restart cancelled (%s)", self.name, plan.reason)
            self.fleet.bus.emit("server.plan_cancelled", self.name, reason=plan.reason)
            return Result(True, "the planned restart is cancelled")
        return Result(False, "there is no countdown to cancel")

    async def say(self, text: str) -> Result:
        text = text.strip()
        if not text:
            return Result(False, "nothing to say")
        if not self.client.connected:
            return Result(False, "its RCON isn't connected")
        try:
            reply = await self.client.command("say", text)
        except RconError as error:
            return Result(False, str(error))
        log.info("[%s] message to players: %s", self.name, text)
        return Result(reply.ok, "sent" if reply.ok else reply.text, reply.text)

    async def rcon(self, line: str, by: str | None = None) -> Result:
        line = line.strip()
        if not line:
            return Result(False, "nothing to send")
        if refusal := console_refusal(self.server.plays_kind, line, self.state.version):
            log.info("[%s] console command not sent (an ODST server before 0.9.21 plays what its file names): %s",
                     self.name, masked(line))
            return Result(False, "refused", refusal)
        if not self.client.connected:
            return Result(False, "its RCON isn't connected")
        try:
            reply = await self.client.command(line, by=by, timeout=15)
        except RconError as error:
            return Result(False, str(error))
        log.info("[%s] console command: %s", self.name, masked(line))
        return Result(reply.ok, "ok" if reply.ok else "refused", reply.text)

    def set_autostart(self, value: bool) -> Result:
        result = self.set_setting("autostart", value)
        if result.ok:
            log.info("[%s] autostart turned %s", self.name, "ON" if value else "OFF")
            return Result(True, f"autostart {'ON' if value else 'off'}")
        return result

    def set_setting(self, key: str, value: Any) -> Result:
        """One of Huragok's own settings for this server, in its settings.toml [[server]] block (None takes it out,
        so the general setting applies again). In force at once."""
        try:
            if key not in CHANGEABLE:
                raise ConfigError(f"{key} isn't one of Huragok's per-server settings")
            choices = OVERRIDES[key].choices
            if key == "daily_restart" and value is not None:
                value = check_clock_time(str(value), "daily_restart")
            elif key == "autostart":
                value = bool(value) if value is not None else True
            elif value is not None and choices and value not in choices:
                raise ConfigError(f"{key}: one of {', '.join(choices)}")
        except ConfigError as error:
            return Result(False, str(error))
        try:
            if value is None:
                remove_server_setting(self.settings.path, self.name, key)
            else:
                set_server_setting(self.settings.path, self.name, key, value)
        except OSError as error:
            return Result(False, f"couldn't edit {self.settings.path.name}: {error}")
        override = self.settings.server_overrides.setdefault(self.name.lower(), {"name": self.name})
        if value is None:
            override.pop(key, None)
        else:
            override[key] = value
        setattr(self.server, key, value if value is not None or key == "autostart" else None)
        log.info("[%s] %s %s in %s", self.name, key, f"= {value}" if value is not None else "back to the default",
                 self.settings.path.name)
        return Result(True, f"{key} {'= ' + str(value) if value is not None else 'back to the default'}")

    # For the dashboard --------------------------------------------------------------------------

    def row(self, index: int, now: float | None = None) -> dict[str, Any]:
        now = now or time.time()
        mono = time.monotonic()  # what the phase, backoff and countdown times are measured on
        state = self.state
        phase = self.phase
        status, color, detail = "", "gray", ""
        up = format_duration(self.uptime) if self.uptime is not None else ""
        if phase == "idle":
            if self.server.errors:
                status, color = "CONFIG ERROR", "red"
            elif self.waiting_for and self.record.wanted == "running":
                status, detail = "WAITING", self.waiting_for
                color = "cyan" if self.waiting_for.startswith("getting") else "yellow"
            elif not self.backend.can_start:
                status, color = "not running", "gray"
            else:
                status, color = "stopped", "gray"
        elif phase == "launch":
            status, color = "STARTING", "cyan"
        elif phase == "preparing":
            status, color = f"PREPARING  {format_duration(mono - self.phase_since)}", "cyan"
            detail = f"before it starts: {self.job_running or 'jobs'}"
        elif phase == "booting":
            status, color = f"STARTING  {format_duration(mono - self.phase_since)}", "cyan"
            if self.task is not None and not self.backend.sees_processes:
                detail = "running the start command"
        elif phase == "running":
            status, color = f"RUNNING  up {up}", "green"
            if not state.connected:
                age = mono - self.phase_since
                if age > 30:
                    status, color = f"RUNNING  up {up} (RCON not connected)", "yellow"
            if self.health not in ("healthy", ""):
                color = "yellow"
        elif phase == "countdown" and self.countdown:
            verb = "RESTART" if self.countdown.coming_back else "STOP"
            if self.countdown.step == "go" or self.countdown.target is None:
                status = f"{verb} NOW"
            else:
                status = f"{verb} IN {format_duration(self.countdown.target - mono)}"
            color = "yellow"
            detail = f"{verb.lower()} reason: {self.countdown.label}   [K] cancels it"
        elif phase == "stopping":
            status, color = ("RESTARTING - stopping" if self.coming_back else "STOPPING"), "yellow"
        elif phase == "restarting":
            status, color = "RESTARTING", "yellow"
        elif phase == "backoff":
            status, color = f"CRASHED - retry in {format_duration(self.backoff_until - mono)}", "red"
        elif phase == "faulted":
            if self.record.retry_at is not None and self.record.wanted == "running":
                status = f"FAULTED - tries again in {format_duration(max(0.0, self.record.retry_at - time.time()))}"
                detail = f"{self.record.fault_reason}   next try {self._retry_text()}; [S] starts it now"
            else:
                status, detail = "FAULTED - [S] to retry", self.record.fault_reason
            color = "red"
        elif phase == "external":
            if self.backend.can_start and self.backend.sees_processes:
                status, color = f"RUNNING  up {up} - not started from here", "yellow"
                detail = "stop it the way it was started, then start it here, to let the Superintendent restart it"
            elif self.backend.can_start:
                status, color = f"RUNNING  up {up} - started elsewhere", "yellow"
            else:
                status, color = f"RUNNING  up {up} (watching)", "green"
        elif phase == "offline":
            status, color = "not reachable", "gray"
        for error in self.server.errors:
            detail = f"! {error}"
        urgent = [f for f in self.flags.values() if f.startswith("!")]  # first, so the line shows red
        quiet = [f for f in self.flags.values() if not f.startswith("!")]
        if phase in ("idle", "backoff") and not detail and self.flags:
            detail = "  |  ".join(urgent + quiet)
        if phase == "running" and not detail:
            bits = list(urgent)
            if self.planned is not None:
                bits.append(f"restart planned {self.planned.when.replace('_', ' ')}: {self.planned.reason or 'no reason'}")
            daily = self.next_daily_text()
            if daily:
                bits.append(daily)
            if self.health not in ("healthy", ""):
                bits.append(f"watchdog: {self.health}" + (f" ({'; '.join(self.health_reasons)})"
                                                          if self.health_reasons else ""))
            restarts = self.record.recent()
            if restarts:
                bits.append(f"{len(restarts)} restart(s)/crash(es) in 24 h")
            bits.extend(quiet)
            if state.rcon_latency_ms is not None and state.connected:
                bits.append(f"RCON {state.rcon_latency_ms:.0f} ms")
            if state.status_age is not None:
                bits.append(f"status {state.status_age:.0f} s old")
            detail = "  |  ".join(bits)
        players = ""
        names = ""
        online: list[dict[str, Any]] = []
        if phase in UP or phase == "countdown":
            players = str(len(state.players)) + (f"/{state.max_players}" if state.max_players else "")
            # Each player on, apart (`online`: the P list and the window's player finder; a name can have a comma in
            # it). `names` stays, joined, for the dashboard's column and what an older version reads in live.json.
            ordered = sorted(state.players.values(), key=lambda p: p.number)
            names = ", ".join(p.name or "?" for p in ordered)
            online = [{"number": p.number, "name": p.name, "id": p.id, "team": p.team or "", "admin": p.admin,
                       "muted": p.muted, "joined": p.joined} for p in ordered]
        game = ""
        if phase in UP or phase == "countdown":
            phase_word = {"no_game": "lobby:", "playing": "playing", "round_over": "round over:",
                          "between_rounds": "between rounds:", "finished": "finished:"}.get(state.phase or "",
                                                                                          (state.phase or ""))
            words = [phase_word, state.map or "", state.mode or ""]
            game = " ".join(w for w in words if w)
            if state.next_game:
                game = f"{game} → next {state.next_game}" if game else f"next {state.next_game}"
            elif state.playlist_vote:
                game = f"{game} (voting)" if game else "voting"
        return {
            "index": index, "name": self.name, "slug": self.server.slug, "port": self.server.game_port,
            "autostart": self.server.autostart, "phase": phase, "status": status, "color": color,
            "players": players, "names": names, "online": online, "game": game, "detail": detail, "plays": self.server.plays,
            "next": state.next_game or "", "picked": state.picked or "", "overrides": state.picked_overrides,
            "ballot_playlist": state.ballot_playlist or "", "voting": bool(state.playlist_vote),
            "reload": list(state.last_reload) if state.last_reload else None,
            "version": state.version or "", "uptime": up, "health": self.health,
            "connected": state.connected, "errors": list(self.server.errors),
            "warnings": [w.line() for w in self.fleet.warnings.of(self.name)] if self.fleet.warnings else [],
            # each warning as the screens show it, with what dismisses it (G and D, X)
            "warning_items": [{"id": w.id, "kind": w.kind, "text": w.text, "fix": w.fix, "rule": w.rule.id,
                               "area": w.rule.area} for w in self.fleet.warnings.of(self.name)]
            if self.fleet.warnings else [],
            "health_reasons": list(self.health_reasons), "flags": list(self.flags.values()),
            "history": [list(h) for h in self.record.history[-12:]], "address": state.address or "",
            "pid": self.pid, "priority": self.backend.priority_text(self.server),
            "planned": (f"{self.planned.when.replace('_', ' ')}: {self.planned.reason or 'no reason'}"
                                         if self.planned is not None else ""),
            "daily": self.next_daily_text(), "fail_count": self.record.fail_count,
            "fault_reason": self.record.fault_reason if self.record.faulted else "",
            "retry_at": self.record.retry_at if self.record.faulted else None,  # FAULTED: its next try (Unix s)
            "rcon_ms": round(state.rcon_latency_ms) if state.rcon_latency_ms is not None else None,
            "status_age": round(state.status_age) if state.status_age is not None and phase not in DOWN else None,  # the file a stopped server left behind
            "jobs": [job.label for job in self.jobs],
            "waiting": self.waiting_for,
            "can": {
                "start": self.backend.can_start and phase in ("idle", "faulted", "backoff", "offline"),
                "stop": self.backend.can_stop and (phase in ("running", "countdown", "booting", "launch", "backoff",
                                                             "faulted", "stopping", "restarting", "preparing")
                                                   or (phase == "external" and not self.backend.sees_processes)),
                "restart": self.backend.can_restart and (phase in ("running", "countdown", "idle", "faulted",
                                                                   "backoff", "stopping")
                                                         or (phase == "external" and not self.backend.sees_processes)),
                "cancel": phase == "countdown" or self.planned is not None,
                "talk": phase in UP or phase == "countdown",
            },
        }
