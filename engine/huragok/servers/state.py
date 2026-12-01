"""A live picture of each server: players, phase, map and mode, kept by events.

RCON events keep it current; a `players` + `status` call on connecting, after a
`lagged`, and every 30 s corrects any drift and doubles as a health check. Each
reply is applied as it comes, and an event that arrives while a reply is on its
way wins over it: the reply may have been made before the event happened.

While RCON is disconnected the picture stays as it was last seen (the window shows
it), but `connected` is False: nothing should be judged on it then.

From Project Reclaimer 0.10 a player joins with no name (the console's `join` says
""): it's known once they've proved who they are, which the server's log says
("[looks] 0x…'s player Bravo proved their identity", log.identified). The console's
`players` is asked then, and every NAMELESS_SECONDS while someone who joined lately
has none; the name, once there, is said as a state.named event (number, id, name).
"""

from __future__ import annotations

import asyncio
import logging
import time
from dataclasses import dataclass, field
from typing import Any

from ..core.background import wait_until
from ..core.events import Event, EventBus
from ..core.text import PLAYER_ID
from ..rcon import RconClient, RconError

log = logging.getLogger(__name__)

NAMELESS_SECONDS = 5.0  # `players` this often while a player who joined lately has no name yet (0.10)…
NAMELESS_FOR = 60.0  # …for this long after their join: one whose name never comes isn't asked about all game


@dataclass
class Player:
    number: int
    name: str
    id: str
    ip: str | None = None
    admin: bool = False
    muted: bool = False
    team: str | None = None
    joined: float = field(default_factory=time.time)
    service_tag: str = ""  # as the players reply has it: what tells two players of one name apart in a vote

    @property
    def short_id(self) -> str:
        return self.id[:8]

    def __str__(self) -> str:
        return f"{self.name} (#{self.number})"


@dataclass
class ServerState:
    name: str
    connected: bool = False
    version: str | None = None
    phase: str | None = None
    team_moving_until: float = 0.0  # time.monotonic(): a team move under way here (sides, !respawn), which another waits for
    phase_since: float | None = None
    map: str | None = None
    mode: str | None = None
    max_players: int | None = None
    next_game: str | None = None  # a `nextmap` override, from `status`'s `next`: "Valhalla Slayer"
    playlist_vote: Any = None  # the playlist ballot under way, as `status` gives it, or None
    players: dict[int, Player] = field(default_factory=dict)
    # False from the console connecting until its first `players` reply: nothing says who's on yet (the console sends
    # no list as it connects), so an empty `players` then isn't an empty server.
    players_known: bool = True
    last_rcon_ok: float | None = None  # monotonic time of the last good reply
    rcon_latency_ms: float | None = None
    status_updated: float | None = None  # status.json's own `updated` (Unix seconds)
    status_seen: float | None = None  # when we last read status.json (Unix seconds)
    pid: int | None = None  # the server's process, when the backend knows it
    admins: set[str] | None = None  # the server's admins (RCON `admin`), None until it answers
    address: str | None = None  # where players join, as the server says it as it starts ("players join at …")
    last_reload: tuple[bool, str, float] | None = None  # (ok, what it said, when) of the last settings reload
    ballot_playlist: str | None = None  # the playlist the last ballot was for, by the name its lobby shows
    picked: str | None = None  # the game that ballot picked: "BR Fiesta CTF on HugeGrass Rebalance"
    picked_overrides: int | None = None  # how many of its own rules and options the server applied to it

    @property
    def empty(self) -> bool:
        """Known to have nobody on: connected, its players read, and none."""
        return self.connected and self.players_known and not self.players

    @property
    def status_age(self) -> float | None:
        """Seconds since the server last rewrote status.json (about once a minute when healthy, on 0.10.9)."""
        return None if self.status_updated is None else max(0.0, time.time() - self.status_updated)

    def player_by_id(self, player_id: str) -> Player | None:
        player_id = player_id.lower()
        return next((p for p in self.players.values() if p.id == player_id), None)

    def find(self, ref: str) -> list[Player]:
        """Players a reference could mean: #number, player ID, exact name, then name start.

        Names can't be trusted to pick a player (one night's log had 30 players
        called "Player"), so anything matching more than one is returned as such
        and the caller asks for a #number instead.
        """
        ref = ref.strip()
        if ref.startswith("#") and ref[1:].isdecimal():
            player = self.players.get(int(ref[1:]))
            return [player] if player else []
        if PLAYER_ID.fullmatch(ref):
            player = self.player_by_id(ref)
            return [player] if player else []
        folded = ref.casefold()
        exact = [p for p in self.players.values() if p.name.casefold() == folded]
        if exact:
            return exact
        return [p for p in self.players.values() if p.name.casefold().startswith(folded)]


class StateTracker:
    """Keeps every ServerState current from RCON events and periodic refreshes. Servers can be added while running."""

    def __init__(self, bus: EventBus, clients: dict[str, RconClient], refresh_seconds: float = 30.0) -> None:
        self.bus = bus
        self.clients = clients
        self.refresh_seconds = refresh_seconds
        self.states: dict[str, ServerState] = {}
        self._refresh_now: dict[str, asyncio.Event] = {}
        self._loops: dict[str, asyncio.Task[None]] | None = None  # None until run()
        self._meanwhile: dict[str, list[Event]] = {}  # join, leave and phase events while a refresh is under way
        self._unnamed: dict[str, set[str]] = {}  # player IDs that joined with no name (0.10), until it's known
        for name, client in list(clients.items()):
            self.add(name, client)
        bus.subscribe("rcon.*", self._on_event)
        for name in ("log.ballot_opened", "log.ballot_picked", "log.game_overrides"):
            bus.subscribe(name, self._on_ballot)
        bus.subscribe("log.identified", self._on_identified)

    def add(self, name: str, client: RconClient) -> ServerState:
        self.clients[name] = client
        state = self.states.get(name) or ServerState(name)
        self.states[name] = state
        self._refresh_now.setdefault(name, asyncio.Event())
        if self._loops is not None and name not in self._loops:
            self._loops[name] = asyncio.ensure_future(self._refresh_loop(name))
        return state

    def remove(self, name: str) -> None:
        if self._loops is not None and (task := self._loops.pop(name, None)):
            task.cancel()
        self.states.pop(name, None)
        self._refresh_now.pop(name, None)
        self._unnamed.pop(name, None)
        self.clients.pop(name, None)

    def _on_ballot(self, event: Event) -> None:
        state = self.states.get(event.server or "")
        if state is None:
            return
        if event.name == "log.ballot_opened":
            state.ballot_playlist = str(event.get("playlist") or "") or None
        elif event.name == "log.ballot_picked":
            state.picked, state.picked_overrides = str(event.get("picked") or "") or None, None
        elif isinstance(count := event.get("count"), int) and not isinstance(count, bool):  # 0 is a count too
            state.picked_overrides = count

    def _on_event(self, event: Event) -> None:
        state = self.states.get(event.server or "")
        if state is None:
            return
        name, data = event.name, event.data
        if name in ("rcon.join", "rcon.leave", "rcon.phase") and state.name in self._meanwhile:
            self._meanwhile[state.name].append(event)
        if name == "rcon.connected":
            state.connected, state.version, state.players_known = True, data.get("version"), False
            self._refresh_now[state.name].set()
        elif name == "rcon.disconnected":
            state.connected, state.rcon_latency_ms = False, None  # the last answer's time says nothing about now
            state.players_known = False
        elif name == "rcon.lagged":
            self._refresh_now[state.name].set()
        elif name in ("rcon.join", "rcon.leave"):
            self._apply_player_event(state, event)
            self._await_name(state, event)
        elif name in ("rcon.mute", "rcon.unmute"):
            player = state.player_by_id(str(data.get("id", "")))
            if player:
                player.muted = name == "rcon.mute"
        elif name == "rcon.admin_added" or name == "rcon.admin_removed":
            player_id = str(data.get("id", "")).lower()
            added = name == "rcon.admin_added"
            player = state.player_by_id(player_id)
            if player:
                player.admin = added
            if state.admins is not None and player_id:
                (state.admins.add if added else state.admins.discard)(player_id)
        elif name == "rcon.control" and data.get("action") == "reload":
            self._refresh_now[state.name].set()  # dedicated.toml changed: its admins may have too
        elif name == "rcon.phase":
            if data.get("phase") != state.phase:
                state.phase, state.phase_since = data.get("phase"), event.time
            state.map, state.mode = data.get("map", state.map), data.get("mode", state.mode)

    # 0.10: names that come after the join ---------------------------------------------------------------------------

    def _await_name(self, state: ServerState, event: Event) -> None:
        """A join with no name (0.10) waits for it: `players` is asked again in NAMELESS_SECONDS, sooner if the log says
        they've proved who they are. A join with a name, a leave, or a player a `players` reply named already (the
        join's listeners find it in the picture), waits for nothing."""
        player_id = str(event.get("id") or "").lower()
        waiting = self._unnamed.setdefault(state.name, set())
        player = state.player_by_id(player_id) if player_id else None
        if event.name != "rcon.join" or player is None or player.name:
            waiting.discard(player_id)
            return
        waiting.add(player_id)
        wake = self._refresh_now.get(state.name)
        try:
            if wake is not None:
                asyncio.get_running_loop().call_later(NAMELESS_SECONDS, wake.set)
        except RuntimeError:  # no loop running (a test feeding events by hand): the next refresh asks
            pass

    def _on_identified(self, event: Event) -> None:
        """The log says a player proved who they are: their name is the console's to give now."""
        wake = self._refresh_now.get(event.server or "")
        if wake is not None and self._unnamed.get(event.server or ""):
            wake.set()

    def _names_known(self, state: ServerState) -> None:
        """Each player who joined with no name and has one now: a state.named event, once."""
        waiting = self._unnamed.get(state.name)
        if not waiting:
            return
        for player in list(state.players.values()):
            if player.name and player.id in waiting:
                waiting.discard(player.id)
                self.bus.emit("state.named", state.name, number=player.number, id=player.id, name=player.name)

    def _wait(self, name: str) -> float:
        """Seconds to the next refresh: sooner while someone who joined lately has no name yet (0.10)."""
        state, now = self.states.get(name), time.time()
        if state is not None and any(not p.name and now - p.joined < NAMELESS_FOR for p in state.players.values()):
            return min(self.refresh_seconds, NAMELESS_SECONDS)
        return self.refresh_seconds

    async def run(self) -> None:
        self._loops = {name: asyncio.ensure_future(self._refresh_loop(name)) for name in self.clients}
        try:
            await asyncio.Event().wait()
        finally:
            for task in self._loops.values():
                task.cancel()
            self._loops = None

    async def _refresh_loop(self, name: str) -> None:
        wake = self._refresh_now[name]
        while True:
            await wait_until(wake, self._wait(name))
            wake.clear()
            client = self.clients.get(name)
            if client is not None and client.connected:
                try:
                    await self.refresh(name)
                except Exception as error:  # noqa: BLE001 - the keepalive's RCON signal depends on this loop living
                    log.warning("[%s] couldn't read the server's state: %s: %s", name, type(error).__name__, error)

    async def refresh(self, name: str) -> None:
        client, state = self.clients[name], self.states[name]
        meanwhile = self._meanwhile[name] = []
        try:
            started = time.monotonic()
            status = await client.command("status")
            state.rcon_latency_ms = (time.monotonic() - started) * 1000
            state.last_rcon_ok = time.monotonic()
            if isinstance(status.data, dict):
                # A phase event since we asked is newer than the reply: keep it (and when it started).
                self._apply_status(state, status.data, phase=not any(e.name == "rcon.phase" for e in meanwhile))
            meanwhile.clear()
            players = await client.command("players")
            state.last_rcon_ok = time.monotonic()
            if isinstance(players.data, dict):
                self._apply_players(state, players.data)
                for event in meanwhile:  # joins and leaves since we asked happened after the reply was made
                    if event.name != "rcon.phase":
                        self._apply_player_event(state, event)
                self._names_known(state)
                if waiting := self._unnamed.get(name):  # whoever isn't on any more waits for nothing
                    waiting &= {p.id for p in state.players.values()}
            admins = await client.command("admin")
            state.last_rcon_ok = time.monotonic()
            if admins.ok and isinstance(admins.data, dict):
                state.admins = self.admin_ids(admins.data)
        except RconError as error:
            log.debug("[%s] refresh failed: %s", name, error)
        finally:
            if self._meanwhile.get(name) is meanwhile:
                del self._meanwhile[name]

    @staticmethod
    def _apply_player_event(state: ServerState, event: Event) -> None:
        data = event.data
        if event.name == "rcon.join":
            number, player_id = int(data.get("number", 0)), str(data.get("id", "")).lower()
            name, old = str(data.get("name") or ""), state.players.get(number)
            if not name and old is not None and old.id == player_id:
                name = old.name  # 0.10's join names nobody: the name `players` gave them stays
            state.players[number] = Player(number, name, player_id, data.get("ip"), bool(data.get("admin")))
        elif event.name == "rcon.leave":
            state.players.pop(int(data.get("number", -1)), None)

    @staticmethod
    def admin_ids(data: dict[str, Any]) -> set[str]:
        """Player IDs from RCON `admin`: {"configured": [...], "added": [{"id": …}, …]}."""
        ids = set()
        for entry in [*(data.get("configured") or []), *(data.get("added") or [])]:
            value = entry.get("id") if isinstance(entry, dict) else entry
            if isinstance(value, str) and PLAYER_ID.fullmatch(value):
                ids.add(value.lower())
        return ids

    @staticmethod
    def _apply_status(state: ServerState, data: dict[str, Any], phase: bool = True) -> None:
        if phase:
            if data.get("phase") and data["phase"] != state.phase:
                state.phase, state.phase_since = data["phase"], time.time()
            state.map, state.mode = data.get("map", state.map), data.get("mode", state.mode)
        state.max_players = data.get("max_players", state.max_players)
        state.next_game = describe_game(data.get("next"))
        state.playlist_vote = data.get("playlist_vote") or None

    @staticmethod
    def _apply_players(state: ServerState, data: dict[str, Any]) -> None:
        fresh: dict[int, Player] = {}
        for entry in data.get("players") or []:
            number = int(entry.get("number", 0))
            old = state.players.get(number)
            fresh[number] = Player(
                number=number,
                name=str(entry.get("name", "")),
                id=str(entry.get("id", "")).lower(),
                ip=entry.get("ip"),
                admin=bool(entry.get("admin")),
                muted=bool(entry.get("muted")),
                team=entry.get("team"),
                service_tag=str(entry.get("service_tag") or ""),
                joined=old.joined if old and old.id == str(entry.get("id", "")).lower() else time.time(),
            )
        state.players = fresh
        state.players_known = True
        state.max_players = data.get("max_players", state.max_players)


def describe_game(value: Any) -> str | None:
    """A game as `status`/`nextmap` describe one ({"map": …, "mode": …, "game": …}, or text) -> "Valhalla Slayer"."""
    if not value:
        return None
    if isinstance(value, dict):
        words = [str(value.get("map") or ""), str(value.get("game") or value.get("mode") or "")]
        return " ".join(w for w in words if w) or None
    return str(value)
