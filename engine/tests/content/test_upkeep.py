"""The upkeep screens: every setting in groups (D: what it plays, shown only; Huragok's own, renaming, a content
folder of its own), the status card (V), and what the dashboard's line says about a server's health."""

from __future__ import annotations

import json
import shutil
import time
from pathlib import Path
from typing import Any

import pytest

from conftest import free_port, staff, write_root
from testkit import os_as
from testkit.fleet import FakeBackend, FakeClient
from testkit.screens import text_of
from testkit.setup import ALPHA, SetupController, setup_root, write_plays
from testkit.upkeep import menu_on

from huragok.core.events import EventBus
from huragok.core.settings import load
from huragok.core.tomledit import read_toml, set_top_key
from huragok.games import files as game_files
from huragok.program import settings as ls
from huragok.servers.fleet import Fleet
from huragok.servers.server import ServerRecord
from huragok.servers.state import ServerState
from huragok.window import statuscard




# The catalogue ------------------------------------------------------------------------------------

def test_every_setting_has_a_group_a_default_or_a_reason(tmp_path: Path) -> None:
    groups = [key for key, _, _ in ls.GROUPS]
    assert all(s.group in groups for s in ls.SETTINGS) and all(ls.group_settings(g) for g in groups)
    assert len({(s.key, s.scope) for s in ls.SETTINGS}) == len(ls.SETTINGS)  # each setting once
    settings_path = setup_root(tmp_path)
    settings = load(settings_path)
    server = settings.servers[0]
    entries = {(s.key, s.scope): (v, w) for s, v, w in ls.catalogue(server.config_path, server.name, settings)}
    assert entries[("autostart", "huragok")] == (True, "default")
    assert entries[("daily_restart", "huragok")] == ("", "[restarts]")
    assert entries[("workshop_updates", "huragok")] == ("on", "[workshop_updates]")
    assert entries[("plays", "plays")][0] == server.plays and entries[("load_timeout", "server")] == (30, "default")
    assert entries[("rcon_port", "server")] == (server.game_port, "its game port")
    assert ls.summary(list(ls.catalogue(server.config_path, server.name, settings)), "joining").startswith("password")
    # Typing checks for the new kinds.
    assert ls.parse(ls.find("daily_restart"), "4:30") == "04:30" and ls.parse(ls.find("daily_restart"), "") == ""
    assert ls.parse(ls.find("items"), "https://steamcommunity.com/sharedfiles/filedetails/?id=2984061723 123456") == \
        [2984061723, 123456]
    assert ls.parse(ls.find("peers"), "https://master.example") == ["https://master.example"]
    for setting, text in ((ls.find("daily_restart"), "25:00"), (ls.find("items"), "hello"),
                          (ls.find("peers"), "master.example"), (ls.find("rcon_password"), "short"),
                          (ls.find("update_check_minutes"), "3"), (ls.find("password", "server"), "x" * 129)):
        with pytest.raises(ValueError):
            ls.parse(setting, text)
    assert ls.check_path(ls.find("game"), server.folder, "nowhere") is not None
    assert ls.check_path(ls.find("game"), server.folder, "game") is None
    assert ls.check_path(ls.find("bans"), server.folder, "bans.json") is None
    # A server plays one kind of thing: writing one takes the others out.
    write_plays(server.config_path, server.name, {"map": "Guardian", "game": "Slayer"})
    block = read_toml(server.config_path)["server"][0]
    assert block["map"] == "Guardian" and "playlist" not in block
    write_plays(server.config_path, server.name, {"campaign": {"mission": 3030, "difficulty": "heroic"}})
    block = read_toml(server.config_path)["server"][0]
    assert "map" not in block and "game" not in block and ls.plays_of(block) == "campaign Tsavo Highway (heroic)"
    with pytest.raises(ValueError):
        ls.write(server.config_path, server.name, ls.find("autostart"), False)


# D --------------------------------------------------------------------------------------------------

def test_what_a_server_plays_is_shown_in_d_and_set_by_hand(tmp_path: Path, run, monkeypatch) -> None:
    """0.7.0: D's What it plays shows its value, read-only like every group of the server's own file: no question,
    O opens the file to change it by hand, and nothing is written."""
    from huragok.core import desktop

    settings_path = setup_root(tmp_path)
    controller = SetupController(settings_path)
    server = controller.settings.servers[0]
    before = server.config_path.read_text(encoding="utf-8")
    opened: list[Path] = []
    monkeypatch.setattr(desktop, "open_path", lambda p: opened.append(p) or f"opened {p}")
    keys = ["1", "ENTER",  # Alpha
            "2", "ENTER",  # What it plays (its only setting): shown, no question
            "O", "ENTER", "x",  # O opens its dedicated.toml
            "ESC", "ESC", "ESC"]  # back out of the group, the server's page and D's list
    menu, terminal = menu_on(controller, keys)
    run(menu.screen_settings())
    text = " ".join(text_of(terminal).split())
    assert "playlist slayer" in text and "Change what it plays?" not in text and "Which setting?" not in text
    assert "read-only · O opens dedicated.toml in your editor" in text
    assert opened == [server.config_path]
    assert server.config_path.read_text(encoding="utf-8") == before


def test_choices_are_numbered_and_huragoks_own_go_through_the_window(tmp_path: Path, run) -> None:
    """0.7.0: a group of the server's own file is shown, never changed; Huragok's own for the server (H) change a step
    at a time, a choice from a numbered list, each through the supervisor, workshop_updates with them."""
    settings_path = setup_root(tmp_path)
    controller = SetupController(settings_path)
    server = controller.settings.servers[0]
    before = server.config_path.read_text(encoding="utf-8")
    keys = ["1", "ENTER",
            "3", "ENTER", "ESC",  # Gameplay: shown, nothing to change
            "H", "ENTER",  # Huragok's own
            "2", "ENTER", *"4:30", "ENTER",  # daily_restart 04:30
            "1", "ENTER", "N",  # autostart off
            "3", "ENTER", "4",  # priority -> 4: normal
            "5", "ENTER", "2",  # workshop_updates -> 2: off
            "ESC", "ESC", "ESC"]
    menu, terminal = menu_on(controller, keys)
    run(menu.screen_settings())
    assert server.config_path.read_text(encoding="utf-8") == before
    assert controller.calls == [("server_setting", ALPHA, {"key": "daily_restart", "value": "04:30"}),
                                ("server_setting", ALPHA, {"key": "autostart", "value": False}),
                                ("server_setting", ALPHA, {"key": "priority", "value": "normal"}),
                                ("server_setting", ALPHA, {"key": "workshop_updates", "value": "off"})]
    text = text_of(terminal)
    assert "team_changing" in text and "Huragok's own" in text and "[4] normal" in text
    assert "Takes effect: at once: Huragok's own setting" in text


def test_huragoks_own_settings_are_written_and_in_force(tmp_path: Path) -> None:
    path = write_root(tmp_path / "reclaimer", [(ALPHA, free_port())], "", staff())
    settings = load(path)
    bus = EventBus()
    state = ServerState(ALPHA)
    fleet = Fleet(settings, FakeBackend(settings, bus, {ALPHA: state}), bus)
    manager = fleet.add(settings.servers[0], FakeClient(state), state)  # type: ignore[arg-type]
    assert manager.set_setting("daily_restart", "4:30").ok and settings.servers[0].daily_restart == "04:30"
    assert manager.set_setting("workshop_updates", "off").ok and settings.of(settings.servers[0]).workshop_updates == "off"
    assert load(path).server_overrides[ALPHA.lower()]["daily_restart"] == "04:30"
    assert manager.set_setting("daily_restart", None).ok and "daily_restart" not in load(path).server_overrides[
        ALPHA.lower()]
    for key, value in (("daily_restart", "25:00"), ("workshop_updates", "sometimes"), ("port", 1)):
        assert not manager.set_setting(key, value).ok


def test_a_stopped_server_can_be_renamed_and_given_its_own_content(tmp_path: Path, run) -> None:
    settings_path = setup_root(tmp_path)
    root = tmp_path / "reclaimer"
    shared = root / "content"
    (shared / "Maps").mkdir(parents=True)
    (shared / "Maps" / "arena.json").write_text("{}", encoding="utf-8")
    config = root / "SERVERS" / ALPHA / "dedicated.toml"
    set_top_key(config, "content", "../../content")
    make_second = root / "SERVERS" / "Beta"  # a second server sharing the root's content
    from testkit.setup import make_server_folder

    make_server_folder(make_second, "Beta", free_port())
    set_top_key(make_second / "dedicated.toml", "content", "../../content")
    (root / "records" / "servers").mkdir(parents=True)
    (root / "records" / "servers" / "alpha-server.json").write_text("{}", encoding="utf-8")
    controller = SetupController(settings_path)
    keys = ["1", "ENTER",
            "C", "ENTER", "Y", "x",  # its own content folder
            "N", "ENTER", *"Gamma Server", "ENTER", "x", "ESC"]  # then a new name; back out of D's list
    menu, terminal = menu_on(controller, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    assert "has its own content folder now" in text and "Renamed to Gamma Server" in text
    folder = root / "SERVERS" / "Gamma Server"
    data = read_toml(folder / "dedicated.toml")
    assert data["content"] == "content" and any(b["name"] == "Gamma Server" for b in data["server"])
    assert (folder / "content" / "Maps" / "arena.json").is_file() and (shared / "Maps" / "arena.json").is_file()
    assert (root / "records" / "servers" / "gamma-server.json").is_file() and controller.discovered == 1
    assert "Beta" in [s.name for s in load(settings_path).servers]


def test_a_running_server_is_not_renamed(tmp_path: Path, run) -> None:
    from testkit.manage import ManageController, manage_root

    controller = ManageController(manage_root(tmp_path))
    menu, terminal = menu_on(controller, ["1", "ENTER", "N", "ENTER", "x", "ESC", "ESC"])
    run(menu.screen_settings())
    assert "stop it first (X), then rename it" in text_of(terminal)


# The status card and V ----------------------------------------------------------------------------

def test_the_status_card_says_what_matters(tmp_path: Path) -> None:
    settings_path = setup_root(tmp_path)
    settings = load(settings_path)
    server = settings.servers[0]
    server.workshop_items = [3820687243]
    receipt = server.content_dir / "Mods" / "Workshop" / "3820687243"
    receipt.mkdir(parents=True)
    (receipt / "reclaimer-installed.json").write_text(json.dumps({"item": 3820687243, "files": [], "version": {
        "item": 3820687243, "manifest": 1, "updated": 1792148310}}), encoding="utf-8")  # the receipt the program reads
    row = {"status": "RUNNING  up 3h", "color": "green", "players": "2/16", "rcon_ms": 4, "status_age": 2,
           "pid": 1234, "version": "0.9.18", "health": "degraded", "health_reasons": ["slow for 6 of 10 min"],
           "history": [[time.time() - 600, "restart", "after game"], [time.time() - 300, "crash", "exited after 1m"]],
           "flags": ["! settings NOT reloaded: bad value", "mod update waiting: HugeGrass"], "game": "playing Guardian",
           "address": "203.0.113.4:49190", "daily": "daily restart 04:00 (in 6h)", "planned": "after game: x"}
    sections = dict(statuscard.build(settings, server, row, {"release": "0.9.19", "memory_mb": 610.0,
                                                             "workshop_disk": 3 << 30, "startup": True}))
    flat = {title: " | ".join(f"{label} {text}" for label, text, _ in lines) for title, lines in sections.items()}
    assert "RCON 4 ms" in flat["Running"] and "610 MB in use" in flat["Running"]
    assert "203.0.113.4:49190" in flat["Joining"] and "2/16 players" in flat["Joining"]
    assert "playlist slayer" in flat["What it plays"] and "games" in flat["What it plays"]
    assert "pinned to this version by its own file (auto_update off)" in flat["Program"]  # Huragok installs nothing
    assert "Newest Project Reclaimer 0.9.19" in flat["Program"]
    assert "installed 16 Oct 2026" in flat["Mods"] and "3.0 GB" in flat["Mods"]
    assert "slow for 6 of 10 min" in flat["Health"] and "CRASH: exited after 1m" in flat["Health"]
    assert "enforce" in flat["Safety"] and "Bans" in flat["Safety"]
    assert "daily restart 04:00" in flat["Scheduled"] and "starts at boot" in flat["Scheduled"]
    assert "settings NOT reloaded" in flat["Problems and notes"] and "mod update waiting" in flat["Problems and notes"]
    quiet = dict(statuscard.build(settings, server, {"status": "stopped"}))
    assert "no restarts or crashes" in " ".join(t for _, t, _ in quiet["Health"])
    assert quiet["Problems and notes"] == [("", "none", "green")]


def test_v_shows_the_card_and_jumps_to_its_settings(tmp_path: Path, run) -> None:
    settings_path = setup_root(tmp_path)

    class CardController(SetupController):
        def card(self, server: str) -> list[Any]:
            config = self.settings.server(server)
            return statuscard.build(self.settings, config, self.rows()[0])

    controller = CardController(settings_path)
    keys = ["1", "ENTER", "D", "ESC", "F", "ESC"]  # the card; D opens its settings without asking which server
    menu, terminal = menu_on(controller, keys)
    run(menu.screen_view())
    text = text_of(terminal)
    assert "SERVER STATUS" in text and "What it plays" in text and "Problems and notes" in text
    assert "Huragok's own and every server's" in text and text.count("which server?") == 1  # V's own question
    assert "Vergil's word list" not in text  # straight to the server's page, not D's list


def test_the_dashboard_line_says_why(tmp_path: Path) -> None:
    path = write_root(tmp_path / "reclaimer", [(ALPHA, free_port())], "", staff())
    settings = load(path)
    bus = EventBus()
    state = ServerState(ALPHA)
    backend = FakeBackend(settings, bus, {ALPHA: state})
    fleet = Fleet(settings, backend, bus)
    manager = fleet.add(settings.servers[0], FakeClient(state), state)  # type: ignore[arg-type]
    backend.up.add(ALPHA)
    manager.phase, manager.started = "running", time.time()
    bus.emit("watchdog.health", ALPHA, level="degraded", reasons=["slow for 6 of 10 min"])
    manager.record.remember("restart", "after game")
    row = manager.row(1)
    assert "watchdog: degraded (slow for 6 of 10 min)" in row["detail"] and "1 restart(s)/crash(es) in 24 h" in row["detail"]
    assert row["health_reasons"] == ["slow for 6 of 10 min"] and row["history"][-1][1:] == ["restart", "after game"]
    record = ServerRecord()
    for n in range(80):
        record.remember("restart", str(n), now=time.time() - 9 * 86400 + n)  # old ones age out
    record.remember("crash", "now")
    assert len(record.history) == 1 and record.recent()[0][1] == "crash"


# Upkeep jobs: disk, firewall, the engine file ----------------------------------------

def test_what_can_be_cleaned_up(tmp_path: Path, run) -> None:
    from huragok.content import upkeep

    settings_path = setup_root(tmp_path)
    settings = load(settings_path)
    server = settings.servers[0]
    (server.folder / "project-reclaimer.exe.old").write_bytes(b"x" * 1000)
    for stamp in ("2026-10-01-000000", "2026-10-18-000000"):
        (settings.records / "previous-program" / stamp).mkdir(parents=True)
    aside = server.content_dir.parent / ".huragok-workshop-previous" / "alpha-server-123-20261018"
    aside.mkdir(parents=True)
    (aside / "map.map").write_bytes(b"m" * 2048)
    cache = server.folder / "data" / "workshop-cache" / "steamapps" / "workshop" / "content" / "976730"
    (cache / "999999").mkdir(parents=True)  # no server lists it
    (cache / "123").mkdir()
    server.workshop_items = [123]  # this one is listed: kept
    found = {item.label: item for item in upkeep.cleanable(settings)}
    assert set(found) == {f"{server.folder.name}/project-reclaimer.exe.old", "records/previous-program/2026-10-01-000000",
                          f"{server.folder.name}/.huragok-workshop-previous/alpha-server-123-20261018",
                          f"{server.folder.name}: SteamCMD's copy of 999999"}
    assert found[f"{server.folder.name}/project-reclaimer.exe.old"].size == 1000
    menu, terminal = menu_on(SetupController(settings_path), ["4", "A", "ENTER", "x"])
    from huragok.core import settings as config_module

    original = config_module.load

    def with_items(path: Any) -> Any:  # the window re-reads settings: keep item 123 listed
        loaded = original(path)
        loaded.servers[0].workshop_items = [123]
        return loaded

    menu.controller.refresh_settings = lambda: with_items(settings_path)  # type: ignore[method-assign]
    run(menu.screen_update())
    text = text_of(terminal)
    assert "4 item(s)" in text and "removed" in text
    assert not (server.folder / "project-reclaimer.exe.old").exists() and (cache / "123").is_dir()
    assert (settings.records / "previous-program" / "2026-10-18-000000").is_dir()  # the newest set stays


def test_clean_up_offers_what_0_6_left_and_what_was_set_aside(tmp_path: Path) -> None:
    """Offered, each with its size and what it is, never deleted unless picked: the server program downloads 0.6 kept
    (nothing reads them since 0.7.0), the host's files as updates found them, what was moved out of a content folder
    rather than deleted (nothing puts it back: the offer says so), and engine files an MCC update's copy renamed. A
    game folder that is MCC's own is never offered from: Huragok never writes into MCC."""
    from huragok.content import upkeep

    settings_path = setup_root(tmp_path)
    settings = load(settings_path)
    server = settings.servers[0]
    folder = server.folder.name
    downloads = settings.records / "program-download"
    downloads.mkdir(parents=True)
    (downloads / "project-reclaimer.exe").write_bytes(b"p" * 3000)
    kept = settings.records / "previous-files"
    for version in ("0.6.1", "0.7.0"):
        (kept / version).mkdir(parents=True)
        (kept / version / "settings.toml").write_bytes(b"s" * 100)
    aside = server.content_dir.parent / "content set aside"
    (aside / "Game Modes").mkdir(parents=True)
    (aside / "Game Modes" / "My Slayer.bin").write_bytes(b"g" * 200)
    (aside / "Mods" / "Workshop" / "123").mkdir(parents=True)
    (aside / "Mods" / "Workshop" / "123" / "mod.map").write_bytes(b"m" * 4000)
    game = server.folder / "game" / "halo3"
    (game / "halo3.dll.before-20261101-101010").write_bytes(b"d" * 500)
    (game / "halo3.dll.before-20261102-101010").write_bytes(b"d" * 600)
    found = {item.label: item for item in upkeep.cleanable(settings)}
    assert set(found) == {"records/program-download", "records/previous-files", f"{folder}/content set aside",
                          f"{folder}/game/halo3/halo3.dll.before-20261101-101010",
                          f"{folder}/game/halo3/halo3.dll.before-20261102-101010"}
    assert found["records/program-download"].size == 3000 and "0.6" in found["records/program-download"].why
    assert found["records/previous-files"].size == 200 and "0.6.1 to 0.7.0" in found["records/previous-files"].why
    assert found[f"{folder}/content set aside"].size == 4200
    assert "Nothing puts them back" in found[f"{folder}/content set aside"].why  # deleting it loses what's in it
    assert found[f"{folder}/game/halo3/halo3.dll.before-20261101-101010"].size == 500
    assert all(item.why for item in found.values())
    assert downloads.is_dir() and aside.is_dir() and (game / "halo3.dll.before-20261101-101010").is_file()  # offered only
    # An empty folder set aside is nothing to offer; neither is a game folder that's MCC's own.
    shutil.rmtree(aside)
    aside.mkdir()
    (game.parent / "mcclauncher.exe").write_bytes(b"")
    found = {item.label for item in upkeep.cleanable(settings)}
    assert found == {"records/program-download", "records/previous-files"}


def test_firewall_rules_get_names_of_their_own(tmp_path: Path) -> None:
    from huragok.content import upkeep

    text = """Players need these ports open in the firewall (and forwarded by a home router, or upnp = true):
  New-NetFirewallRule -DisplayName "Reclaimer games" -Direction Inbound -Protocol UDP -LocalPort 49176-49177 -Action Allow
  New-NetFirewallRule -DisplayName "Reclaimer server browser" -Direction Inbound -Protocol TCP -LocalPort 49175 -Action Allow"""
    commands = upkeep.firewall_commands(text)
    assert commands[0] == ("if (-not (Get-NetFirewallRule -DisplayName 'Reclaimer games UDP 49176-49177' -ErrorAction "
                           "SilentlyContinue)) { New-NetFirewallRule -DisplayName 'Reclaimer games UDP 49176-49177' "
                           "-Direction Inbound -Protocol UDP -LocalPort 49176-49177 -Action Allow | Out-Null }")
    assert "Reclaimer server browser TCP 49175" in commands[1] and upkeep.firewall_commands("Everything is ready.") == []
    assert game_files.engine_out_of_date("halo3.dll  Copy halo3.dll again from an up-to-date MCC installation")
    mcc, game = tmp_path / "mcc", tmp_path / "game"
    (mcc / "halo3").mkdir(parents=True)
    (game / "halo3").mkdir(parents=True)
    (mcc / "halo3" / "halo3.dll").write_bytes(b"new")
    (game / "halo3" / "halo3.dll").write_bytes(b"old")
    assert "picks it up as it restarts" in upkeep.copy_engine(game, mcc)
    assert (game / "halo3" / "halo3.dll").read_bytes() == b"new"
    assert [p.read_bytes() for p in (game / "halo3").glob("halo3.dll.before-*")] == [b"old"]
    with pytest.raises(FileNotFoundError):
        upkeep.copy_engine(game, tmp_path / "nowhere")


def test_check_offers_the_firewall_and_the_engine_file(tmp_path: Path, run, monkeypatch) -> None:
    from huragok.content import upkeep

    settings_path = setup_root(tmp_path)
    controller = SetupController(settings_path)
    opened: list[list[str]] = []
    monkeypatch.setattr(upkeep, "open_firewall", lambda commands, folder: opened.append(commands) or "opened")
    from huragok.core import desktop

    monkeypatch.setattr(desktop, "os", os_as("nt"))  # this module alone: never os.name itself
    monkeypatch.setattr("huragok.steam.find_mcc", lambda hint=None: None)  # not this PC's MCC
    menu, terminal = menu_on(controller, ["Y"])
    server = controller.settings.servers[0]
    text = 'New-NetFirewallRule -DisplayName "Reclaimer games" -Direction Inbound -Protocol UDP -LocalPort 1 -Action Allow' \
           "\nCopy halo3.dll again from an up-to-date MCC installation"
    run(menu._after_check(controller.settings, server, text))
    assert opened and "Reclaimer games UDP 1" in opened[0][0]
    assert "don't match this Project Reclaimer" in text_of(terminal)


def test_clean_up_keeps_the_newest_huragok_backup_by_version(tmp_path: Path) -> None:
    from huragok.content import upkeep

    settings = load(setup_root(tmp_path))
    for name in ("previous-0.2.9", "previous-0.2.10", "previous-0.2.10-20261001-101010"):
        (settings.records / name / "engine").mkdir(parents=True)

    def offered() -> list[str]:
        return sorted(l.path.name for l in upkeep.cleanable(settings) if l.label.startswith("records/previous-0"))

    assert offered() == ["previous-0.2.10-20261001-101010", "previous-0.2.9"]  # 0.2.10 is newer than 0.2.9
    (settings.records / "last-update.json").write_text(json.dumps({"backup": "previous-0.2.9"}), encoding="utf-8")
    assert offered() == ["previous-0.2.10-20261001-101010"]  # the backup the last update made is kept too
    # The host's own files from before an update brought them up to date are never offered as a Huragok: once, for
    # what they are (test_clean_up_offers_what_0_6_left_and_what_was_set_aside).
    (settings.records / "previous-files" / "0.4.1").mkdir(parents=True)
    (settings.records / "previous-files" / "0.4.1" / "settings.toml").write_text("[relay]\n", encoding="utf-8")
    assert [l.label for l in upkeep.cleanable(settings) if "previous-files" in l.label] == ["records/previous-files"]
    # Betas in order: beta.10 is newer than beta.2, so it's the one kept.
    for name in ("previous-0.5.0-beta.2", "previous-0.5.0-beta.10"):
        (settings.records / name / "engine").mkdir(parents=True)
    assert "previous-0.5.0-beta.10" not in offered() and "previous-0.5.0-beta.2" in offered()


def test_the_firewall_command_survives_an_apostrophe_and_says_when_it_failed(tmp_path: Path, monkeypatch) -> None:
    import os
    import shutil
    import subprocess

    from huragok.content import upkeep

    commands = upkeep.firewall_commands('New-NetFirewallRule -DisplayName "Bob\'s $(Remove-Item x) games" -Direction '
                                        'Inbound -Protocol UDP -LocalPort 1 -Action Allow')
    assert "-DisplayName 'Bob''s $(Remove-Item x) games UDP 1'" in commands[0]  # single quotes: nothing in it runs
    script = tmp_path / "Bob's Servers" / "records" / "open-firewall.ps1"
    command = upkeep.firewall_command(script)
    assert command[:3] == ["powershell", "-NoProfile", "-Command"]
    assert ("'" + ('"' + str(script) + '"').replace("'", "''") + "'") in command[3]
    assert command[3].endswith("; exit $p.ExitCode") and "-PassThru" in command[3]
    if os.name == "nt" and shutil.which("powershell"):  # PowerShell's own parser (nothing is run)
        check = ("$errors = $null; [void][System.Management.Automation.Language.Parser]::ParseInput("
                 "$env:HURAGOK_TEST_PS, [ref]$null, [ref]$errors); if ($errors) { 'PARSE ERRORS: ' + "
                 "(($errors | ForEach-Object Message) -join '; ') } else { 'parses' }")
        for text in (command[3], upkeep.firewall_script(commands)):
            result = subprocess.run(["powershell", "-NoProfile", "-Command", check], capture_output=True, text=True,
                                    env=dict(os.environ, HURAGOK_TEST_PS=text), timeout=120)
            assert result.stdout.strip() == "parses", result.stdout + result.stderr
    ran: list[list[str]] = []
    answers = [subprocess.CompletedProcess([], 1, "", "Start-Process : This command cannot be run due to the error: "
                                                      "The operation was canceled by the user."),
               subprocess.CompletedProcess([], 0, "", "")]
    monkeypatch.setattr(upkeep.subprocess, "run", lambda command, **options: ran.append(command) or answers.pop(0))
    monkeypatch.setattr(upkeep, "os", os_as("nt"))
    said = upkeep.open_firewall(commands, script.parent)
    assert said.startswith("Windows Firewall wasn't changed: the administrator prompt was declined, or a rule failed "
                           "(exit code 1: Start-Process : This command cannot be run")
    assert upkeep.open_firewall(commands, script.parent) == "the ports are open in Windows Firewall (open-firewall.ps1)"
    assert ran[0] == command and "$ErrorActionPreference = 'Stop'" in script.read_text(encoding="utf-8")


def test_the_engine_file_is_left_alone_when_the_game_folder_is_mccs_own(tmp_path: Path) -> None:
    import os

    from huragok.content import upkeep
    from testkit.setup import make_server_folder

    mcc = tmp_path / "MCC"
    (mcc / "halo3").mkdir(parents=True)
    (mcc / "halo3" / "halo3.dll").write_bytes(b"mcc's own")
    game = tmp_path / "game"
    (game / "halo3").mkdir(parents=True)
    os.link(mcc / "halo3" / "halo3.dll", game / "halo3" / "halo3.dll")  # the very same file
    said = upkeep.copy_engine(game, mcc)
    assert "is MCC's own file" in said and "nothing to copy" in said and "copied" not in said
    assert (mcc / "halo3" / "halo3.dll").read_bytes() == b"mcc's own"
    assert not list(tmp_path.rglob("*.before-*"))  # MCC's own file never renamed away
    if os.name == "nt":  # game\halo3 as a junction to MCC's own folder, as a host may have made it
        import _winapi

        linked = tmp_path / "linked"
        linked.mkdir()
        _winapi.CreateJunction(str(mcc / "halo3"), str(linked / "halo3"))
        assert "is MCC's own file" in upkeep.copy_engine(linked, mcc)
        assert (mcc / "halo3" / "halo3.dll").read_bytes() == b"mcc's own" and not list(mcc.rglob("*.before-*"))
    # Servers sharing one game folder are named, so the screen can say whose file changes.
    settings_path = setup_root(tmp_path / "root")
    beta = tmp_path / "root" / "reclaimer" / "SERVERS" / "Beta"
    make_server_folder(beta, "Beta", free_port())
    set_top_key(beta / "dedicated.toml", "game", f"../{ALPHA}/game")
    settings = load(settings_path)
    shared = settings.server(ALPHA).folder / "game"
    assert upkeep.servers_using(settings, shared) == [ALPHA, "Beta"]
    (mcc / "halo3" / "halo3.dll").unlink()
    (mcc / "halo3" / "halo3.dll").write_bytes(b"new")
    said = upkeep.copy_engine(shared, mcc, upkeep.servers_using(settings, shared))
    assert said.endswith(f"{ALPHA}, Beta pick it up as they restart")


def test_v_says_what_is_playing_what_comes_next_and_what_players_pick(tmp_path: Path) -> None:
    """Decision 7's view: the game the last ballot picked (and its own rules), what's next, a change the server
    refused, and the playlist's most picked games, from what Huragok kept."""
    from huragok.core.storage import Storage
    from huragok.games.halo3 import load_playlist

    settings = load(setup_root(tmp_path))
    server = settings.servers[0]
    settings.database = tmp_path / "records" / "huragok.sqlite3"
    name = load_playlist(server.folder / "playlists" / "slayer.playlist.json").name
    storage = Storage(settings.database)
    for picked in ("Slayer on Guardian", "Slayer on Guardian", "BR Starts on Valhalla"):
        storage.record_pick(server.name, name, picked)
    storage.close()
    row = {"status": "RUNNING", "game": "playing guardian slayer", "picked": "Slayer on Guardian", "overrides": 2,
           "next": "", "voting": True, "reload": [False, "Game 2 duplicates another map/game combination", 0.0]}
    plays = {label: text for label, text, _ in dict(statuscard.build(settings, server, row, {}))["What it plays"]}
    assert plays["Picked"] == "Slayer on Guardian (last ballot; 2 rule(s) and option(s) of its own)"
    assert plays["Up next"] == "players are voting now"
    assert plays["Most picked"] == "Slayer on Guardian (2), BR Starts on Valhalla (1)"
    assert plays["Last change"].startswith("refused by the server: Game 2 duplicates")
    row.update(next="Valhalla Slayer", reload=[True, "applied", 0.0])
    plays = {label: text for label, text, _ in dict(statuscard.build(settings, server, row, {}))["What it plays"]}
    assert plays["Up next"].startswith("Valhalla Slayer (set from the console") and "Last change" not in plays


def test_a_servers_own_content_has_its_own_mod_list(tmp_path: Path) -> None:
    """D -> O hard-linked every file of the shared content/, disabled-mods.json too, which was then written through
    the link: a mod switched off on one server was switched off for every other, and back (audit 2026-11, 7.1)."""
    import json
    from types import SimpleNamespace

    from huragok.content.catalogue import disabled_mods
    from huragok.content.serverops import own_content
    from huragok.core.files import write_atomic

    def switch(content: Path, packages: list[str]) -> None:  # as an editor saving a new copy of the file does
        write_atomic(content / "disabled-mods.json", json.dumps({"packages": packages}))

    shared = tmp_path / "content"
    (shared / "Mods" / "canyon").mkdir(parents=True)
    (shared / "Mods" / "other").mkdir(parents=True)
    (shared / "disabled-mods.json").write_text(json.dumps({"packages": ["Mods/other"]}), encoding="utf-8")
    folder = tmp_path / "SERVERS" / "Alpha"
    folder.mkdir(parents=True)
    config = folder / "dedicated.toml"
    config.write_text('content = "../../content"\n[[server]]\nname = "Alpha"\nport = 1\n', encoding="utf-8")
    server = SimpleNamespace(content_dir=shared, folder=folder, config_path=config, name="Alpha")
    own = own_content(SimpleNamespace(), server, lambda text: None)
    switch(own, ["Mods/other", "Mods/canyon"])
    assert disabled_mods(shared) == ["Mods/other"]  # every other server's, as it was
    switch(shared, [])
    assert disabled_mods(own) == ["Mods/other", "Mods/canyon"]  # Alpha's, as it was


def test_c_never_copies_an_engine_file_into_mccs_own_folder(tmp_path: Path) -> None:
    """With no MCC found, C downloads Halo 3's files and copies their engine file in: into a server whose `game` is
    MCC's own install, that renamed MCC's halo3.dll and put another there (audit 2026-11, 7.7). I refuses MCC already."""
    from huragok.content import upkeep

    mcc = tmp_path / "Halo The Master Chief Collection"
    (mcc / "halo3").mkdir(parents=True)
    (mcc / "mcclauncher.exe").write_bytes(b"")
    (mcc / "halo3" / "halo3.dll").write_bytes(b"mcc's own")
    depot = tmp_path / "depot"
    (depot / "halo3").mkdir(parents=True)
    (depot / "halo3" / "halo3.dll").write_bytes(b"downloaded")
    said = upkeep.copy_engine(mcc, depot)
    assert "never writes into MCC" in said
    assert (mcc / "halo3" / "halo3.dll").read_bytes() == b"mcc's own" and not list(mcc.rglob("*.before-*"))
