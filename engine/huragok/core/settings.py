"""settings.toml: read and checked, with the folder it sits in (the servers in it: serverfolders.py).

The supervisor's folder (the root) holds:
  start.cmd, start.sh   the one way to start it
  settings.toml   how it runs (this module)
  commands.toml   who's who and who may use which command (commandsfile.py)
  automod.txt     the word list (players/automod)
  SERVERS/        one folder per Project Reclaimer server: what `dedicated init` makes
                  (dedicated.toml, project-reclaimer.exe or on Linux project-reclaimer, game/, data/, ...)
  records/        its database and what it remembers; logs/  its logs

Each server folder's dedicated.toml names that folder's servers ([[server]] blocks,
usually one). We read it and each server's data/<server>/instance.json, but never
write them. instance.json is what the running server actually uses (environment
variables included), so it wins over dedicated.toml when both exist.

The 0.1 layout, the supervisor's folder inside one server folder, still works:
server_folder = ".." names that folder.
"""

from __future__ import annotations

import difflib
import os
import re
import string
from dataclasses import dataclass, field, fields, is_dataclass
from pathlib import Path
from typing import Any

from .. import __version__
from .commandsfile import Permissions, PermissionsError, load_permissions, rank_named, rank_word
from .priority import PRIORITIES
from .priority import DEFAULT as DEFAULT_PRIORITY
from .serverfolders import (SERVERS_FOLDER, FolderProblem, ServerConfig, find_server_folders, read_servers,
                            server_environment_of)
from .serversettings import AUTOMOD_MODES, SERVER_KEYS, WORKSHOP_OLD, WORKSHOP_UPDATES, ServerSettings
from .tables import ConfigError, Table, _read_toml, _shown, check_clock_time


SETTINGS_FILE = "settings.toml"
COMMANDS_FILE = "commands.toml"
LIVE_FILE = "live.json"  # in records/
# A server's console log over CONSOLE_ROTATE_BYTES is rotated as the server starts: to .1, and .1 to .2 (huragok.log
# rotates at the same 5 MB). The server writes straight into the file, so never while it runs.
CONSOLE_ROTATE_BYTES = 5_000_000
CONSOLE_KEEP = 2  # older copies kept: console-<slug>.log.1 and .2
LAUNCHER_VARIABLE = "HURAGOK_LAUNCHER"  # start.cmd and start.sh set it to themselves


def launcher(default: str = "start.cmd" if os.name == "nt" else "./start.sh") -> str:
    """What the host types to run Huragok, for the messages that tell them to: what start.cmd or start.sh set
    (HURAGOK_LAUNCHER), or `default` when Huragok was started some other way (the installed `huragok` command)."""
    return os.environ.get(LAUNCHER_VARIABLE, default)
BACKENDS = ("attach", "process", "docker", "command")
BACKEND_ALIASES = {"windows": "process"}  # 0.1 called the process backend `windows`
CORE_TABLES = {"rcon", "keepalive", "updates", "restarts", "process", "windows", "docker", "command", "server",
               "setup", "relay", "server_updates", "workshop_updates", "export"}
PROGRAM_CHECK_MINUTES = 15.0  # how often Huragok looks for a Project Reclaimer release (0.7.0, answer 27)
PROGRAM_CHECK_MIN_MINUTES = 5.0  # GitHub answers 60 looks an hour without signing in, Huragok's own updates' too
RELAY_ROLES = ("moderator", "admin", "faculty")
PROGRAM_RELEASES = "ProjectReclaimer/project-reclaimer-releases"
PART_SWITCHES = {"enabled", "dry_run", "handler_timeout"}
PROCESS_KEYS = {"executable", "command", "stop_timeout", "stop_servers_on_exit", "priority"}
# Every setting of settings.toml, by section ("" is above the first [section]). A key that isn't one does nothing,
# and the host who typed `[relay] enable = true` or appended `daily_restart = "04:00"` at the end (where it lands in
# the last section) thinks it does: `check` and the start name each one. The parts' sections come from the parts.
KNOWN_KEYS: dict[str, set[str]] = {
    "": {"servers_folder", "server_folder", "dedicated_config", "backend", "servers", "name", "dry_run", "database",
         "log_file", "follow_renames"},
    "restarts": {"warn_seconds", "after_game_seconds", "daily_restart", "min_uptime_seconds", "backoff_seconds",
                 "faulted_retry_minutes",
                 "good_run_seconds", "max_failures", "ready_seconds", "empty_seconds"},
    "keepalive": {"hang_seconds", "check_seconds", "act"},
    "rcon": {"use_host_key", "command_timeout"},
    "updates": {"check", "check_hours", "auto_update", "install_on_server_restart", "beta", "repository",
                "prepare_for_rust"},
    "export": {"database", "ranks", "discord", "token", "words", "stats_keys", "ban_lists", "final"},  # EXPORT_KEYS
    "server_updates": {"check", "check_minutes", "check_hours", "install", "repository", "follow", "fallback"},
    # restart (0.7.0); 0.6's install, check_minutes, adopt and layouts are still accepted and do nothing (load() reads
    # install = "off" as restart = false until the update step, updates/hostfiles.py, takes the lines out)
    "workshop_updates": {"restart", "install", "check_minutes", "adopt", "layouts"},
    "setup": {"mcc_folder", "program", "steamcmd", "steam_username"},
    "relay": {"enabled", "address", "port_offset", "source_port_offset", "user"},
    "relay.user": {"name", "password", "role"},
    "process": PROCESS_KEYS,
    "windows": PROCESS_KEYS,  # 0.1's name for [process]
    "docker": {"compose_file", "start", "stop", "restart", "timeout"},
    "command": {"start", "stop", "restart", "timeout"},
}
COMMAND_ACTIONS = ("start", "stop", "restart")
# What Huragok fills in: in [process] command, and in [command]/[docker] start, stop and restart (where the section's
# own other settings, such as compose_file, can be used too).
PROCESS_PLACEHOLDERS = ("executable", "config", "folder", "name")
COMMAND_PLACEHOLDERS = ("name", "slug", "service", "port", "folder", "config")
# The least that makes sense for the timing settings; less turns a check into a busy loop, restarts healthy servers
# (0.10.9 rewrites status.json about once a minute), or makes every start or console command fail at once.
MINIMUMS = {
    ("keepalive", "check_seconds"): 1.0,
    ("keepalive", "hang_seconds"): 30.0,
    ("rcon", "command_timeout"): 1.0,
    ("restarts", "ready_seconds"): 30.0,
    ("restarts", "after_game_seconds"): 0.0,
    ("restarts", "min_uptime_seconds"): 0.0,
    ("restarts", "good_run_seconds"): 0.0,
    ("restarts", "empty_seconds"): 0.0,
}
MIN_HANDLER_TIMEOUT = 1.0
MIN_STOP_TIMEOUT = 1.0
# Settings 0.7.0 reads and ignores ([server_updates] install and fallback: Huragok put releases in place), or reads
# under their new name (check_hours, as check_minutes while that isn't set). A host's settings.toml has them, and so
# does a new host's until the update step takes them out (plan-0.7.0 4.10): accepted, never called mistakes, and not
# offered in the window's settings editor.
OUTGOING = {("server_updates", "install"), ("server_updates", "fallback"), ("server_updates", "check_hours")}
# Settings that once did something and now do nothing: (section, key) -> what to do. A host's settings.toml outlives
# the version that wrote it, so `check` and the start of Huragok name each one still there.
RETIRED = {
    ("process", "disable_auto_update"): "each server's own auto_update (in its dedicated.toml, D in the window) is the "
                                        "only switch for Project Reclaimer updates now: delete the line",
    ("restarts", "restarts_per_hour"): "automatic restarts aren't held to a number an hour since 0.6.0 (one that stopped "
                                       "them stopped updates and the watchdog doing their job): delete the line",
    # 0.7.0 (hands off the servers): a new server is the program's own `dedicated init` and nothing more
    ("setup", "share"): "new servers share nothing from Huragok's folder since 0.7.0: each uses the game and content "
                        "folders its own dedicated.toml names (servers made before keep what they point at): delete "
                        "the line",
    ("setup", "packages_folder"): "packages are gone since 0.7.0 (a new server is the program's own `dedicated init`; "
                                  "PACKAGES/ is left as it is, yours to keep or delete): delete the line",
    ("setup", "auto_update"): "Huragok no longer sets auto_update in new servers since 0.7.0: each server's own "
                              "auto_update (its dedicated.toml) is the switch: delete the line",
    ("setup", "download_game_files"): "Huragok no longer gets game files by itself since 0.7.0: a server missing them "
                                      "is held and warned about, and I or `repair` gets them when you ask: delete "
                                      "the line",
}
ANY_VALUE = object()
# Values earlier versions wrote into settings.toml whose meaning or default has changed since: (section, key, the
# value as written, what it means now). They're legal choices, so they're named as notes, never as problems.
OLD_VALUES: list[tuple[str, str, Any, str]] = [
    ("watchdog", "mode", "watch",
     "is what 0.1 and 0.2.0 wrote: the watchdog only logs and restarts nothing. Since 0.2.1 the default is \"act\" "
     "(it restarts a dead or stuck server). Set mode = \"act\" if you want those restarts"),
    ("watchdog", "slow_frames", ANY_VALUE,
     "is 0.2.1's one switch for both frame cases. It's still read while slow and very_slow aren't set (\"act\" makes "
     "slow \"act\" and very_slow \"actnow\"), but those two are the settings now: replace the line with them"),
    ("server_updates", "check_hours", 6,
     "is what 0.2.0 and 0.2.1 wrote: Huragok looks for a release every 6 hours. Since 0.7.0 the setting is "
     "check_minutes, 15 by default, so Huragok sees a release before the servers' own hourly looks and restarts each "
     "after its game to install it (follow): replace the line with check_minutes = 15"),
    ("updates", "install_on_server_restart", ANY_VALUE,
     "is auto_update's name before 0.4.2, and is read as auto_update while that isn't set: true installs a new "
     "version as soon as Huragok finds it, rather than at the next server restart (which a server that keeps "
     "failing to start never reaches). Huragok renames the line at its next start"),
    ("updates", "repository", "LittleGroove/Project-Reclaimer-Server-Supervisor",
     "is the old name of Huragok's repository; Huragok uses LittleGroove/Project-Reclaimer-Huragok in its place. "
     "Change the line to that"),
]


@dataclass
class UpdateSettings:
    """[updates]: new versions of Huragok, from GitHub."""

    check: bool = True
    check_hours: float = 1.0
    auto_update: bool = False  # true: a new version installs itself once found; false: the host says when (U)
    beta: bool = False  # true: beta releases (GitHub pre-releases) too; false: full releases only
    repository: str = "LittleGroove/Project-Reclaimer-Huragok"
    # true: the records are kept in the Rust Huragok's form too, records/for-rust/huragok.db, written as Huragok starts
    # and hourly (updates/forrust.py), ready for the swap to Rust (HURAGOK/design/09, Stage 1)
    prepare_for_rust: bool = False


@dataclass
class ExportSettings:
    """[export]: what D -> Import and export puts in the next export (commandline/transfer.py's parts), each off until
    picked, and all off again once an export is written: the next one is picked afresh."""

    database: bool = False
    ranks: bool = False
    discord: bool = False
    token: bool = False  # the Discord bot's token, with discord
    words: bool = False
    stats_keys: bool = False
    ban_lists: bool = False
    final: bool = False  # retire this folder once it's written (export --final)

    def parts(self) -> list[str]:
        picked = {"database": self.database, "ranks": self.ranks, "discord": self.discord, "words": self.words,
                  "stats-keys": self.stats_keys, "ban-lists": self.ban_lists}
        return [part for part, on in picked.items() if on]


EXPORT_KEYS = ("database", "ranks", "discord", "token", "words", "stats_keys", "ban_lists", "final")


RENAMED_REPOSITORIES = {  # a settings.toml written before the rename names the old address
    "LittleGroove/Project-Reclaimer-Server-Supervisor": UpdateSettings.repository,
}


@dataclass
class SetupSettings:
    """[setup]: the program for what isn't one server's (new folders, checks), MCC and SteamCMD. share,
    packages_folder, auto_update and download_game_files are RETIRED (0.7.0): read past, and named by `check`."""

    mcc_folder: str | None = None  # Halo 3's files from here; None: not set ("" would be Steam's default folder)
    program: str = ""  # the server program for making and checking folders, when it isn't in a server folder or at the root
    steamcmd: str = ""  # SteamCMD, for Workshop items and Halo 3's files; empty: looked for in the usual places
    steam_username: str = ""  # the Steam account that owns MCC, signed in to SteamCMD once (never a password here)


@dataclass(frozen=True)
class RelayUser:
    name: str
    password: str
    role: str  # moderator, admin or faculty


@dataclass
class RelaySettings:
    """[relay]: the console relay for moderators elsewhere (the official RCON client through the supervisor)."""

    enabled: bool = False
    address: str = "127.0.0.1"
    port_offset: int = 1000  # each server's relay listens at its game port plus this (WebSocket, the RCON client)
    source_port_offset: int = 2000  # and Source RCON tools at its game port plus this; 0 switches that off
    users: list[RelayUser] = field(default_factory=list)


@dataclass
class ProgramUpdateSettings:
    """[server_updates]: new releases of the server program. Each server installs its own (its auto_update); Huragok
    looks, says so and warns, and never puts a program file in place (0.7.0)."""

    check: bool = True
    check_minutes: float = PROGRAM_CHECK_MINUTES  # how often Huragok looks at GitHub
    repository: str = PROGRAM_RELEASES
    # A release Huragok sees, or one server that updated itself: each server with auto_update on that's behind restarts
    # after its game, so it installs the release as it starts. Off: Huragok never restarts a server for a release.
    follow: bool = True


@dataclass
class WorkshopUpdateSettings:
    """[workshop_updates]: the servers download and install their own mod updates; Huragok restarts a server whose map
    in use holds a downloaded update up (updates/workshop.py)."""

    # Nobody on: at once (RCON `restart`). People on: when the game ends, after telling them (`restart now`). A server's
    # own [[server]] workshop_updates = "off" leaves it out. false: Huragok only warns.
    restart: bool = True


@dataclass
class KeepaliveSettings:
    hang_seconds: float = 180.0
    check_seconds: float = 10.0
    act: bool = True


@dataclass
class RestartSettings:
    """[restarts]: warnings, crashes, the daily restart. warn_seconds, daily_restart and min_uptime_seconds can be
    set again per server, in its settings.toml [[server]] block (SERVER_KEYS)."""

    warn_seconds: list[float] = field(default_factory=lambda: [300.0, 180.0, 60.0, 30.0])
    after_game_seconds: float = 15.0  # notice once a game has ended, for a restart "after this game"
    daily_restart: str = ""  # local "HH:MM"; empty: none
    min_uptime_seconds: float = 900.0  # a new run settles this long before the watchdog's memory and frame cases count
    backoff_seconds: list[float] = field(default_factory=lambda: [5.0, 10.0, 30.0, 60.0, 300.0])
    good_run_seconds: float = 600.0  # dying sooner than this after a start counts as a failed start
    max_failures: int = 5  # failed starts in a row before FAULTED
    # FAULTED is a pause, not the end: one more try after each of these many minutes in turn (the last repeats),
    # until a run lasts good_run_seconds. Empty: it waits for a person (S), as before 0.4.0.
    faulted_retry_minutes: list[float] = field(default_factory=lambda: [30.0, 60.0])
    ready_seconds: float = 300.0  # a started server's RCON must answer within this
    empty_seconds: float = 10.0  # a countdown ends once nobody has been on for this long


@dataclass
class PartSettings:
    """A part's section: [automod], [watchdog]..."""

    enabled: bool = False
    dry_run: bool = False  # record moderation actions as "would have...", never send them
    handler_timeout: float = 10.0
    options: dict[str, Any] = field(default_factory=dict)  # everything else in the section


@dataclass
class Unlisted:
    """A server Huragok's settings don't list (disabled in its dedicated.toml, or left out), as far as its settings
    go: its name only."""

    name: str
    autostart: bool = True
    content_dir: Path | None = None
    daily_restart: str | None = None
    workshop_updates: str | None = None
    priority: str | None = None
    automod: str | None = None

@dataclass
class Settings:
    path: Path
    servers_folder: Path | None  # SERVERS/: one server folder each
    single_folder: Path | None  # server_folder: one server folder somewhere else (the 0.1 layout)
    config_name: str  # dedicated.toml
    backend: str
    backend_options: dict[str, Any]
    servers: list[ServerConfig]
    server_overrides: dict[str, dict[str, Any]] = field(default_factory=dict)  # [[server]] blocks, by lower name
    only: list[str] = field(default_factory=list)  # `servers = [...]`: lower names; empty: all
    permissions: Permissions = field(default_factory=Permissions)
    name: str = "Superintendent"
    database: Path | None = None
    log_file: Path | None = None
    dry_run: bool = False
    # A server renamed in its own dedicated.toml stays the same server: its settings here, records, stats and lists
    # follow it (0.7.0, answer 32: on by default). Off: Huragok says so, and the new name starts afresh.
    follow_renames: bool = True
    use_host_key: bool = True
    command_timeout: float = 10.0
    keepalive: KeepaliveSettings = field(default_factory=KeepaliveSettings)
    updates: UpdateSettings = field(default_factory=UpdateSettings)
    export: ExportSettings = field(default_factory=ExportSettings)
    restarts: RestartSettings = field(default_factory=RestartSettings)
    setup: SetupSettings = field(default_factory=SetupSettings)
    relay: RelaySettings = field(default_factory=RelaySettings)
    server_updates: ProgramUpdateSettings = field(default_factory=ProgramUpdateSettings)
    workshop_updates: WorkshopUpdateSettings = field(default_factory=WorkshopUpdateSettings)
    parts: dict[str, PartSettings] = field(default_factory=dict)  # every part, on or off
    problems: list[FolderProblem] = field(default_factory=list)  # server folders left out, found when loading
    # settings.toml lines that do nothing: RETIRED settings, and keys that aren't settings (misspelt, or under the
    # wrong [section]). Shown by `check`, logged at the start and listed in the window's problems.
    retired: list[str] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)  # OLD_VALUES found: legal, but not what they may seem

    @property
    def home(self) -> Path:
        """The supervisor's folder: settings.toml, commands.toml, automod.txt, SERVERS/, records/, logs/."""
        return self.path.parent

    @property
    def records(self) -> Path:
        return self.home / "records"

    @property
    def logs(self) -> Path:
        return self.home / "logs"

    @property
    def packages_folder(self) -> Path:
        """Where packages were kept up to 0.6 (PACKAGES/): left as the host has it. Only the update steps name it."""
        return self.home / "PACKAGES"

    @property
    def server_folders(self) -> list[Path]:
        seen: list[Path] = []
        for server in self.servers:
            if server.folder not in seen:
                seen.append(server.folder)
        return seen

    def server(self, name: str) -> ServerConfig:
        """A server by its name (any case); else by its slug (lg-test-server); else by its folder's name in SERVERS/
        when that folder holds it alone; else by its number in the list (2, or #2), as the window numbers them. A
        server really named "2" always wins over the second server."""
        wanted = name.strip()
        for server in self.servers:
            if server.name.lower() == wanted.lower():
                return server
        for server in self.servers:
            if server.slug == wanted.lower():
                return server
        in_folder = [server for server in self.servers if server.folder.name.lower() == wanted.lower()]
        if len(in_folder) == 1:
            return in_folder[0]
        number = wanted.removeprefix("#")
        if number.isascii() and number.isdecimal() and 1 <= int(number) <= len(self.servers):
            return self.servers[int(number) - 1]
        raise KeyError(name)

    # Each server's own files in Huragok's folders, by its slug (the file-safe form of its name).
    def console_log(self, slug: str) -> Path:
        """logs/console-<slug>.log: what the server program printed (the process backend writes it)."""
        return self.logs / f"console-{slug}.log"

    def console_logs(self, slug: str) -> list[Path]:
        """console-<slug>.log, then the copies it was rotated to as the server started: .1, then .2 (the oldest)."""
        path = self.console_log(slug)
        return [path, *(path.with_name(f"{path.name}.{number}") for number in range(1, CONSOLE_KEEP + 1))]

    def record_file(self, slug: str) -> Path:
        """records/servers/<slug>.json: what the Superintendent remembers of the server between runs."""
        return self.records / "servers" / f"{slug}.json"

    def faulted_file(self, slug: str) -> Path:
        """logs/faulted-<slug>.txt: why the Superintendent stopped trying, with the console's last lines."""
        return self.logs / f"faulted-{slug}.txt"

    @property
    def live_file(self) -> Path:
        """records/live.json: what the supervising window sees, for a second window and `status`."""
        return self.records / LIVE_FILE

    def of(self, server: ServerConfig | str) -> ServerSettings:
        """One server's settings as in force: its own [[server]] block's, else every server's (serversettings.py). A
        name Huragok doesn't list (a disabled server's) gets every server's. By its name only: not server()'s slug or
        list number, which would give a disabled server called "1" the first server's settings."""
        if isinstance(server, str):
            wanted = server.strip().lower()
            listed = next((s for s in self.servers if s.name.lower() == wanted), None)
            return ServerSettings(self, listed if listed is not None else Unlisted(server))
        return ServerSettings(self, server)


# settings.toml read again while Huragok runs ---------------------------------------------------------------------

# Read again, these change only what Huragok starts with: which folders it looks after, how it runs them, where its
# database and log are, and the relay's ports (bound once). They wait for the next start, said as waiting.
RESTART_ONLY = ("servers_folder", "single_folder", "config_name", "backend", "backend_options", "only", "database",
                "log_file", "relay")
# What Huragok keeps up itself as it runs: never taken from the file read again (the servers it found since, and its
# own path).
KEPT_RUNNING = ("path", "servers", "problems")
# What each field is called in settings.toml, for what's said about it.
FIELD_NAMES = {"single_folder": "server_folder", "config_name": "dedicated_config", "backend_options": "[process]",
               "only": "servers", "use_host_key": "[rcon] use_host_key", "command_timeout": "[rcon] command_timeout",
               "server_overrides": "[[server]]"}


@dataclass
class Reloaded:
    applied: list[str] = field(default_factory=list)  # settings.toml's names of what applies now
    waiting: list[str] = field(default_factory=list)  # ...of what waits for the next start
    parts: list[str] = field(default_factory=list)  # parts whose section changed: started again with it


# settings.toml's own lines above every [section], by their names there
TOP_LEVEL = {"servers_folder", "backend", "database", "log_file", "name", "dry_run", "follow_renames"}


def _named(name: str) -> str:
    """A field as the host reads it in settings.toml: a line (backend), a [section], or [[server]]."""
    if name in FIELD_NAMES:
        return FIELD_NAMES[name]
    if name == "permissions":
        return "commands.toml"
    return name if name in TOP_LEVEL else f"[{name}]"


def _into(old: Any, new: Any) -> None:
    """`new`'s values into `old`, the same object: whatever holds `old` (the update service holds [updates]) sees them."""
    for each in fields(old):
        value = getattr(new, each.name)
        current = getattr(old, each.name)
        if is_dataclass(current) and not getattr(type(current), "__dataclass_params__").frozen and                 type(current) is type(value):
            _into(current, value)
        elif isinstance(current, dict) and isinstance(value, dict):
            current.clear()
            current.update(value)
        elif isinstance(current, list) and isinstance(value, list):
            current[:] = value
        else:
            setattr(old, each.name, value)


def reload_into(current: Settings, new: Settings) -> Reloaded:
    """settings.toml as read again (`new`) applied to the running Huragok's settings (`current`), in place. What can
    change while it runs does; what can't (RESTART_ONLY) keeps its value and is said as waiting. A part whose section
    changed, or every part when dry_run did, is named: the caller starts it again with its new settings."""
    reloaded = Reloaded()
    for each in fields(Settings):
        name = each.name
        if name in KEPT_RUNNING:
            continue
        old, value = getattr(current, name), getattr(new, name)
        if old == value:
            continue
        if name in RESTART_ONLY:
            reloaded.waiting.append(_named(name))
            continue
        if name == "parts":
            for part in sorted(set(old) | set(value)):
                if old.get(part) != value.get(part):
                    reloaded.parts.append(part)
                    if part in value and part in old:
                        _into(old[part], value[part])
                    elif part in value:
                        old[part] = value[part]
            reloaded.applied += [f"[{part}]" for part in reloaded.parts]
            continue
        if name == "dry_run":
            reloaded.parts = sorted(set(reloaded.parts) | set(current.parts))
        if is_dataclass(old) and type(old) is type(value) and not getattr(type(old), "__dataclass_params__").frozen:
            _into(old, value)
        elif isinstance(old, dict) and isinstance(value, dict):
            old.clear()
            old.update(value)
        elif isinstance(old, list) and isinstance(value, list):
            old[:] = value
        else:
            setattr(current, name, value)
        if name not in ("retired", "notes", "unlisted"):  # what `check` says of the file: kept up, not news
            reloaded.applied.append(_named(name))
    return reloaded


def load(path: str | os.PathLike[str]) -> Settings:
    path = Path(path).resolve()
    top = Table(_read_toml(path, ": start Huragok once to make it"))
    base = path.parent

    servers_folder_name = top.path("servers_folder", SERVERS_FOLDER)
    servers_folder = (base / servers_folder_name).resolve() if servers_folder_name else None
    single_name = top.path("server_folder", "")
    single_folder = (base / single_name).resolve() if single_name else None
    config_name = top.get("dedicated_config", str, "dedicated.toml")
    if single_folder is not None and not (single_folder / config_name).is_file():
        raise ConfigError(f"{single_folder / config_name} not found: server_folder should name a server folder "
                          f"(the one holding {config_name}), or be left empty to use {servers_folder_name}/")

    backend = top.get("backend", str, "process")
    backend = BACKEND_ALIASES.get(backend, backend)
    if backend not in BACKENDS:
        raise ConfigError(f"backend: '{backend}' is not one of {', '.join(BACKENDS)}")
    backend_options = dict(top.table(backend).data)
    if backend == "process":  # the 0.1 name for its section still counts
        backend_options = {**top.table("windows").data, **backend_options}
    check_backend_options(backend, backend_options)

    overrides = _server_overrides(top)
    only = top.strings("servers")
    folders = find_server_folders(base, servers_folder, single_folder, config_name)
    problems: list[FolderProblem] = []
    servers = read_servers(folders, config_name, overrides, only, problems,
                           environment=server_environment_of(backend))
    known = {s.name.lower() for s in servers}
    chosen = {n.lower() for n in only}
    if folders:  # with no folders at all, the first start's hints are the useful message
        # A folder taken away (or left out above) must not keep the rest from starting. A block for a server that
        # `servers = [...]` leaves out on purpose is fine as it is.
        for name in [overrides[n]["name"] for n in overrides if n not in known and (not chosen or n in chosen)]:
            problems.append(FolderProblem(None, f"[[server]] '{name}' in {path.name} is not an enabled server in any "
                                                "server folder, so its settings there do nothing"))

    rcon = top.table("rcon")
    keep = top.table("keepalive")
    updates = top.table("updates")
    exporting = top.table("export")
    restarts = top.table("restarts")
    setup = top.table("setup")  # share, packages_folder, auto_update and download_game_files: RETIRED, never read
    relay = top.table("relay")
    users: list[RelayUser] = []
    raw_users = relay.data.get("user", [])
    if not isinstance(raw_users, list):
        raise ConfigError("[relay]: list moderators as [[relay.user]] blocks, each with name, password and role")
    for number, raw in enumerate(raw_users, 1):
        entry = Table(raw if isinstance(raw, dict) else {}, f"[[relay.user]] {number}")
        name = entry.get("name", str, "").strip()
        password = entry.get("password", str, "")
        role = rank_named(entry.get("role", str, "moderator"))
        if not name:
            raise ConfigError(f"{entry.where}: has no name")
        if not 8 <= len(password) <= 128:
            raise ConfigError(f"[[relay.user]] {name}: password must be 8 to 128 characters")
        if any(u.password == password for u in users):
            raise ConfigError(f"[[relay.user]] {name}: another user has the same password, and the password is "
                              "what tells users apart")
        if role not in RELAY_ROLES:
            raise ConfigError(f"[[relay.user]] {name}: role must be one of {', '.join(rank_word(one) for one in RELAY_ROLES)}")
        users.append(RelayUser(name, password, role))
    program_updates = top.table("server_updates")
    workshop_updates = top.table("workshop_updates")
    # 0.6's install, check_minutes, adopt and layouts are accepted and do nothing (KNOWN_KEYS), except that install =
    # "off" (the host chose no automatic mod swaps) stands for restart = false until the line is taken out.
    old_install = workshop_updates.data.get("install")
    workshop_restart = workshop_updates.get(
        "restart", bool, not (isinstance(old_install, str) and old_install.strip().lower() == "off"))
    program_repository = program_updates.get("repository", str, PROGRAM_RELEASES)
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", program_repository):
        raise ConfigError(f"server_updates.repository: '{program_repository}' should look like owner/name")
    repository = updates.get("repository", str, UpdateSettings.repository)
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repository):
        raise ConfigError(f"updates.repository: '{repository}' should look like owner/name, as in its GitHub address")
    repository = RENAMED_REPOSITORIES.get(repository, repository)
    if moved := sorted(k for k in ("roles", "commands") if k in top.data):
        raise ConfigError(f"[{moved[0]}]: who's who and who may use which command are set in {COMMANDS_FILE}")
    parts = _parts(top)
    try:
        permissions = load_permissions(base / COMMANDS_FILE)
    except PermissionsError as error:
        raise ConfigError(str(error)) from None

    def optional_path(key: str, default: str) -> Path | None:
        value = top.path(key, default)
        return base / value if value else None

    def seconds(table: Table, key: str, default: float) -> float:
        """A timing setting, held to its MINIMUMS."""
        minimum = MINIMUMS.get((table.where, key))
        return table.get(key, float, default) if minimum is None else table.at_least(key, default, minimum)

    def retry_minutes(table: Table) -> list[float]:
        """[restarts] faulted_retry_minutes: whole minutes, 1 or more each (a retry every few seconds is the very
        thrashing FAULTED stops); an empty list switches the retries off."""
        value = table.data.get("faulted_retry_minutes", [30, 60])
        if not isinstance(value, list) or not all(isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 1
                                                  for v in value):
            raise ConfigError("restarts.faulted_retry_minutes must be a list of minutes, each 1 or more, like "
                              "[30, 60] (the last repeats; [] waits for a person)")
        return [float(v) for v in value]

    max_failures = restarts.get("max_failures", int, 5)
    if max_failures < 1:
        raise ConfigError("restarts: max_failures must be 1 or more")

    return Settings(
        path=path,
        servers_folder=servers_folder,
        single_folder=single_folder,
        config_name=config_name,
        backend=backend,
        backend_options=backend_options,
        servers=servers,
        server_overrides=overrides,
        only=only,
        permissions=permissions,
        name=top.get("name", str, "Superintendent"),
        database=optional_path("database", "records/huragok.sqlite3"),
        log_file=optional_path("log_file", "logs/huragok.log"),
        dry_run=top.get("dry_run", bool, False),
        follow_renames=top.get("follow_renames", bool, True),
        use_host_key=rcon.get("use_host_key", bool, True),
        command_timeout=seconds(rcon, "command_timeout", 10.0),
        keepalive=KeepaliveSettings(
            hang_seconds=seconds(keep, "hang_seconds", 180.0),
            check_seconds=seconds(keep, "check_seconds", 10.0),
            act=keep.get("act", bool, True),
        ),
        updates=UpdateSettings(
            check=updates.get("check", bool, True),
            check_hours=max(1.0, updates.get("check_hours", float, 1.0)),
            # 0.4.0 and 0.4.1 called it install_on_server_restart: read as auto_update until the start renames it
            auto_update=updates.get("auto_update", bool, updates.get("install_on_server_restart", bool, False)),
            beta=updates.get("beta", bool, False),
            repository=repository,
            prepare_for_rust=updates.get("prepare_for_rust", bool, False),
        ),
        export=ExportSettings(**{key: exporting.get(key, bool, False) for key in EXPORT_KEYS}),
        restarts=RestartSettings(
            warn_seconds=restarts.numbers("warn_seconds", [300, 180, 60, 30]),
            after_game_seconds=seconds(restarts, "after_game_seconds", 15.0),
            daily_restart=check_clock_time(restarts.get("daily_restart", str, ""), "restarts.daily_restart"),
            min_uptime_seconds=seconds(restarts, "min_uptime_seconds", 900.0),
            backoff_seconds=restarts.numbers("backoff_seconds", [5, 10, 30, 60, 300]) or [5.0],
            good_run_seconds=seconds(restarts, "good_run_seconds", 600.0),
            max_failures=max_failures,
            faulted_retry_minutes=retry_minutes(restarts),
            ready_seconds=seconds(restarts, "ready_seconds", 300.0),
            empty_seconds=seconds(restarts, "empty_seconds", 10.0),
        ),
        setup=SetupSettings(
            mcc_folder=setup.path("mcc_folder", None),
            program=setup.path("program", "") or "",
            steamcmd=setup.path("steamcmd", "") or "",
            steam_username=setup.get("steam_username", str, ""),
        ),
        relay=RelaySettings(
            enabled=relay.get("enabled", bool, False),
            address=relay.get("address", str, "127.0.0.1") or "127.0.0.1",
            port_offset=relay.get("port_offset", int, 1000),
            source_port_offset=relay.get("source_port_offset", int, 2000),
            users=users,
        ),
        server_updates=ProgramUpdateSettings(
            check=program_updates.get("check", bool, True),
            check_minutes=program_check_minutes(program_updates),
            repository=program_repository,
            follow=program_updates.get("follow", bool, True),
        ),
        workshop_updates=WorkshopUpdateSettings(restart=workshop_restart),
        parts=parts,
        problems=problems,
        retired=retired_settings(top) + unknown_settings(top) + repeated_server_blocks(top),
        notes=old_values(top),
    )


def program_check_minutes(table: Table) -> float:
    """[server_updates] check_minutes; an older settings.toml's check_hours in minutes while it isn't set; 15 when
    neither is. Never under PROGRAM_CHECK_MIN_MINUTES."""
    if "check_minutes" in table.data:
        minutes = table.get("check_minutes", float, PROGRAM_CHECK_MINUTES)
    elif "check_hours" in table.data:
        minutes = table.get("check_hours", float, 1.0) * 60
    else:
        minutes = PROGRAM_CHECK_MINUTES
    return max(PROGRAM_CHECK_MIN_MINUTES, minutes)


def retired_settings(top: Table) -> list[str]:
    """The RETIRED settings still in settings.toml, each with what to do about it, named under the section they're
    in (0.1 wrote [windows] for what is [process] now)."""
    found = []
    for (section, key), advice in RETIRED.items():
        tables = [section, *(old for old, new in BACKEND_ALIASES.items() if new == section)]
        for name in tables:
            if key in top.table(name).data:
                found.append(f"{SETTINGS_FILE} [{name}] {key} does nothing any more: {advice}")
    return found


def _known_keys() -> dict[str, set[str]]:
    """KNOWN_KEYS with the parts' sections: their switches and the settings their defaults name."""
    from ..parts import PARTS

    known = dict(KNOWN_KEYS)
    for name, cls in PARTS.items():
        if not cls.always_on:
            known[name] = PART_SWITCHES | set(cls.defaults) | set(cls.old_options)
        elif cls.defaults:  # always on, with settings of its own ([stats] relay): no switch to turn it off
            known[name] = set(cls.defaults) | set(cls.old_options)
    return known


def unknown_settings(top: Table) -> list[str]:
    """Keys of settings.toml that aren't settings, each with the setting it was probably meant to be: a close
    spelling in the same section, or the same key in the section it belongs to."""
    known = _known_keys()
    retired = {(section, key) for section, key in RETIRED} | {
        (old, key) for section, key in RETIRED for old, new in BACKEND_ALIASES.items() if new == section}

    def where(section: str) -> str:
        return f"[[{section}]]" if section == "relay.user" else f"[{section}]" if section else \
            "(above the first [section])"

    def place(section: str) -> str:
        return f"under {where(section)}" if section else "at the top, above the first [section]"

    def advice(section: str, key: str) -> str:
        homes = [s for s, keys in known.items() if key in keys and s not in (section, "windows")]
        if homes:
            places = [place(h) for h in homes[:3]]
            text = places[0] if len(places) == 1 else ", ".join(places[:-1]) + " or " + places[-1]
            return f": it belongs {text}" + (" (a line belongs to the [section] heading above it)" if section else "")
        close = difflib.get_close_matches(key, sorted(known.get(section, set())), n=1, cutoff=0.6)
        if close:
            return f" (did you mean {close[0]}?)"
        # Most often a newer version's setting: an update that couldn't start was put back, and the lines it added
        # stay (they do nothing here, and are in force again once that version runs). The simulation's finding 6:
        # right after a failed update, "does nothing" alone read like something broke.
        return (f" in Huragok {__version__} (a newer version's? An update that was put back leaves the settings it "
                "added; they're harmless here)")

    found = []

    def look(section: str, data: dict[str, Any], skip: set[str] | None = None) -> None:
        for key in data:
            if key in known.get(section, set()) or key in (skip or ()) or (section, key) in retired:
                continue
            named = f"{where(section)} {key}" if section else f"{key} {where(section)}"
            found.append(f"{SETTINGS_FILE} {named} isn't a setting, so it does nothing{advice(section, key)}")

    look("", {k: v for k, v in top.data.items() if not isinstance(v, dict) and k != "server"})
    for section in known:
        data = top.data.get(section)
        if section in ("", "relay.user") or not isinstance(data, dict):
            continue
        skip: set[str] = set()
        if section in ("command", "docker"):  # its other settings can be filled into its commands
            skip = {k for k in data if any(k in _fields(str(data.get(a) or "")) for a in COMMAND_ACTIONS)}
        look(section, data, skip)
    for raw in top.table("relay").data.get("user", []) if isinstance(top.data.get("relay"), dict) else []:
        if isinstance(raw, dict):
            look("relay.user", raw)
    return found


def old_values(top: Table) -> list[str]:
    """OLD_VALUES found in settings.toml, each with what it means now."""
    found = []
    for section, key, value, meaning in OLD_VALUES:
        data = top.data.get(section)
        if not isinstance(data, dict) or key not in data:
            continue
        written = data[key]
        if value is ANY_VALUE or written == value:
            shown = _shown(written) if not isinstance(written, list) else \
                "[" + ", ".join(_shown(v) for v in written) + "]"
            found.append(f"{SETTINGS_FILE} [{section}] {key} = {shown} {meaning}")
    return found


def _fields(template: str) -> list[str]:
    """The {placeholders} in a command; ValueError for a brace that isn't one."""
    names = []
    for _, field_name, _, _ in string.Formatter().parse(template):
        if field_name is not None:
            names.append(re.split(r"[.\[]", field_name, maxsplit=1)[0])
    return names


def _check_placeholders(template: str, allowed: set[str], where: str) -> None:
    try:
        names = _fields(template)
    except ValueError as error:
        raise ConfigError(f"{where}: {error}; write {{{{ and }}}} for a brace itself") from None
    for name in names:
        if name not in allowed:
            shown = ", ".join("{" + a + "}" for a in sorted(allowed))
            raise ConfigError(f"{where}: {{{name}}} isn't something Huragok fills in. It fills in {shown} "
                              "(write {{ and }} for a brace itself)")


def check_backend_options(backend: str, options: dict[str, Any]) -> None:
    """The backend's section, checked as settings.toml is read: a wrong type there would otherwise stop
    `check`, `stop` and the start with a traceback, and a placeholder Huragok doesn't fill in would fail every
    server start."""
    if backend == "process":
        table = Table(options, "process")
        table.path("executable", "")
        command = options.get("command", [])
        if not isinstance(command, list) or not all(isinstance(word, str) for word in command):
            raise ConfigError('process.command must be a list of words in quotes, like ["{executable}", "dedicated", '
                              '"run", "--config", "{config}"], or [] for the usual way')
        for word in command:
            _check_placeholders(word, set(PROCESS_PLACEHOLDERS), "[process] command")
        table.at_least("stop_timeout", 30.0, MIN_STOP_TIMEOUT)
        table.get("stop_servers_on_exit", bool, False)
        if table.get("priority", str, DEFAULT_PRIORITY) not in PRIORITIES:
            raise ConfigError(f"[process] priority: must be one of {', '.join(PRIORITIES)}")
    elif backend in ("command", "docker"):
        table = Table(options, backend)
        for action in COMMAND_ACTIONS:
            table.get(action, str, "")
        table.at_least("timeout", 120.0, MIN_STOP_TIMEOUT)
        if backend == "docker":
            table.path("compose_file", "compose.yaml")
        extra = {k for k, v in options.items() if k not in COMMAND_ACTIONS and isinstance(v, (str, int, float))
                 and not isinstance(v, bool)}
        allowed = set(COMMAND_PLACEHOLDERS) | extra | ({"compose_file"} if backend == "docker" else set())
        for action in COMMAND_ACTIONS:
            if options.get(action):
                _check_placeholders(options[action], allowed, f"[{backend}] {action}")


def _server_overrides(top: Table) -> dict[str, dict[str, Any]]:
    """settings.toml's [[server]] blocks, by lowercase name, each value checked here so a mistake names
    settings.toml (and not the server's dedicated.toml, which only seems to leave the server out)."""
    raw = top.data.get("server", [])
    if not isinstance(raw, list) or not all(isinstance(block, dict) for block in raw):
        raise ConfigError(f"{SETTINGS_FILE}: settings for one server go in a [[server]] block (two brackets on "
                          "each side), one block per server, starting with name = \"<its name in dedicated.toml>\"")
    overrides: dict[str, dict[str, Any]] = {}
    for number, block in enumerate(raw, 1):
        name = Table(block, f"{SETTINGS_FILE} [[server]] {number}").get("name", str, "")
        if not name:
            raise ConfigError(f"{SETTINGS_FILE} [[server]] {number}: name the server as its dedicated.toml does")
        if stray := sorted(set(block) - SERVER_KEYS):
            close = difflib.get_close_matches(stray[0], sorted(SERVER_KEYS), n=1, cutoff=0.6)
            raise ConfigError(f"[[server]] {name}: '{stray[0]}' isn't a setting a server can have here"
                              + (f" (did you mean {close[0]}?)" if close else ""))
        entry = Table(block, f"{SETTINGS_FILE} [[server]] {name}")
        override = dict(block)
        for key, kind in (("autostart", bool), ("daily_restart", str), ("service", str), ("rcon_host", str),
                          ("rcon_port", int), ("workshop_updates", str), ("priority", str), ("automod", str)):
            entry.get(key, kind, None)
        entry.path("data", None)
        if "daily_restart" in block:  # "5:00" read as "05:00", as [restarts] daily_restart is
            override["daily_restart"] = check_clock_time(block["daily_restart"],
                                                         f"{SETTINGS_FILE} [[server]] {name} daily_restart")
        if block.get("workshop_updates", "on") not in (*WORKSHOP_UPDATES, *WORKSHOP_OLD):  # 0.6's values still read
            raise ConfigError(f"[[server]] {name} workshop_updates: must be one of {', '.join(WORKSHOP_UPDATES)}")
        if block.get("priority", DEFAULT_PRIORITY) not in PRIORITIES:
            raise ConfigError(f"[[server]] {name} priority: must be one of {', '.join(PRIORITIES)}")
        if block.get("automod", "on") not in AUTOMOD_MODES:
            raise ConfigError(f"[[server]] {name} automod: must be one of {', '.join(AUTOMOD_MODES)}")
        if "rcon_port" in block and not 1 <= block["rcon_port"] <= 65535:
            raise ConfigError(f"{SETTINGS_FILE} [[server]] {name}.rcon_port must be a port number, 1 to 65535")
        if "warn_seconds" in block:  # as [restarts] reads them: the manager counts down with these
            override["warn_seconds"] = entry.numbers("warn_seconds", [])
        if "min_uptime_seconds" in block:
            override["min_uptime_seconds"] = entry.at_least("min_uptime_seconds", 0.0, 0.0)
        # Two blocks for one server read as one, the later's keys over the earlier's: before, the earlier was dropped
        # whole, and the window's changes, written to the first, were ignored (audit 2026-11, 4.3).
        overrides[name.lower()] = {**overrides.get(name.lower(), {}), **override}
    return overrides


def repeated_server_blocks(top: Table) -> list[str]:
    """A server with more than one [[server]] block in settings.toml: read as one, said so it can be tidied."""
    raw = top.data.get("server", [])
    names = [str(b.get("name", "")).strip() for b in raw if isinstance(b, dict)] if isinstance(raw, list) else []
    seen: dict[str, int] = {}
    found = []
    for number, name in enumerate(names, 1):
        if name.lower() in seen:
            found.append(f"[[server]] {name} (block {number}) is a second block for {names[seen[name.lower()] - 1]} "
                         f"(block {seen[name.lower()]}): they're read as one, the later one's settings winning; "
                         "put them in one block")
        else:
            seen[name.lower()] = number
    return found


def _parts(top: Table) -> dict[str, PartSettings]:
    """One section per part that has settings; a section that isn't one is a mistake worth naming."""
    from ..parts import PARTS  # here, not at the top: the parts import this module

    sections = {k: v for k, v in top.data.items() if isinstance(v, dict) and k not in CORE_TABLES}
    optional = [name for name, cls in PARTS.items() if not cls.always_on or cls.defaults]
    if unknown := sorted(set(sections) - set(optional)):
        close = difflib.get_close_matches(unknown[0], sorted((CORE_TABLES - {"windows", "server"}) | set(optional)),
                                          n=1, cutoff=0.6)
        raise ConfigError(f"[{unknown[0]}] isn't a section of {SETTINGS_FILE}"
                          + (f" (did you mean [{close[0]}]?)" if close else "")
                          + f"; the parts with settings are {', '.join(optional)}")
    result = {}
    for name, cls in PARTS.items():
        section = Table(sections.get(name, {}), name)
        result[name] = PartSettings(
            enabled=cls.always_on or section.get("enabled", bool, cls.enabled_by_default),
            dry_run=section.get("dry_run", bool, False),
            handler_timeout=section.at_least("handler_timeout", 10.0, MIN_HANDLER_TIMEOUT),
            options={k: v for k, v in section.data.items() if k not in PART_SWITCHES},
        )
    return result
