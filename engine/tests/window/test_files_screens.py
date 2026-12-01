"""D: Huragok's own files a step at a time (settings.toml, commands.toml, automod.txt, names.txt), a server's page
(its bans; its playlists, custom games and mods are G's now), and O, which opens the folder or any file as it is."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from conftest import MOD, FACULTY
from testkit.screens import screen, template_root, text_of
from testkit.setup import ALPHA

from huragok.content.catalogue import DisabledModsError, disabled_mods
from huragok.core import desktop
from huragok.core import hostsettings as hs
from huragok.core.commandsfile import (
    ROLES, PermissionsError, add_player, all_commands, load_permissions, player_notes, remove_player, set_command_off,
    set_command_role, set_top,
)
from huragok.core.settings import OUTGOING
from huragok.core.storage import Storage, recent_players
from huragok.core.tomledit import (
    TomlEditError, add_array_block, read_toml, remove_array_block, remove_top_key, set_array_block_key,
)
from huragok.players.automod.automod import same_name
from huragok.players.automod.rules import (
    RuleError, add_name, change_rule, ladder, line_of, parse_line, read_names, read_rules, remove_name, rule_line,
)
from huragok.window.dashboard import key_rows

BRAVO = "c" * 64


# settings.toml ---------------------------------------------------------------------------------------------

def test_every_setting_the_template_writes_is_in_the_catalogue(tmp_path: Path) -> None:
    path = template_root(tmp_path)
    data = read_toml(path)
    known = {(s.section, s.key) for s in hs.SETTINGS}
    written = {("", key) for key, value in data.items() if not isinstance(value, dict)}
    written |= {(section, key) for section, table in data.items() if isinstance(table, dict)
                for key in table if key != "user"}
    assert written - known - OUTGOING == set()  # (what 0.7.0 reads and ignores isn't offered)
    # [docker] and [command] are there only with their backend; mcc_folder is optional (left out: link instead).
    assert {s.section for s in hs.SETTINGS} - set(data) - {""} == set()
    groups = [key for key, *_ in hs.GROUPS]
    assert all(s.group in groups for s in hs.SETTINGS) and all(any(s.group == g for s in hs.SETTINGS) for g in groups)
    entries = {(s.section, s.key): (v, where) for s, v, where in hs.catalogue(path)}
    assert entries[("automod", "dry_run")] == (True, "the file") and entries[("setup", "mcc_folder")] == (None, "left out")
    assert ("docker", "compose_file") not in entries  # backend attach
    assert hs.problems(path) == []


def test_a_change_is_checked_as_huragok_reads_the_file_before_it_is_made(tmp_path: Path) -> None:
    path = template_root(tmp_path)
    before = path.read_text(encoding="utf-8")
    hs.write(path, hs.find("automod", "dry_run"), False)
    hs.write(path, hs.find("restarts", "warn_seconds"), [120, 30])
    hs.write(path, hs.find("watchdog", "drop_share"), 0.75)
    hs.write(path, hs.find("setup", "mcc_folder"), "D:\\Games\\MCC")
    data = read_toml(path)
    assert data["automod"]["dry_run"] is False and data["restarts"]["warn_seconds"] == [120, 30]
    assert data["watchdog"]["drop_share"] == 0.75 and data["setup"]["mcc_folder"] == "D:\\Games\\MCC"
    text = path.read_text(encoding="utf-8")
    assert "# Vergil acts on the words in automod.txt said in chat" in text  # the comments stay
    assert len(text.splitlines()) == len(before.splitlines())  # the commented mcc_folder example came to life
    hs.write(path, hs.find("setup", "mcc_folder"), None)  # left out again: linked from a server that has them
    assert "mcc_folder" not in read_toml(path)["setup"]
    # A change Huragok would refuse to start with is never written.
    unchanged = path.read_text(encoding="utf-8")
    with pytest.raises(hs.HostSettingsError, match="should look like owner/name"):
        hs.write(path, hs.find("server_updates", "repository"), "not a repository")
    with pytest.raises(hs.HostSettingsError, match="servers_folder|server_folder|not found"):
        hs.write(path, hs.find("", "server_folder"), "no-such-folder")
    assert path.read_text(encoding="utf-8") == unchanged
    assert not list(path.parent.glob(".settings.toml.*"))  # no copy left behind
    # A problem the file had already isn't the change's: it doesn't stop an unrelated one. (A word list without its
    # file stops Vergil; one bad line in it doesn't any more: that line is left out, finding 2.)
    (path.parent / "automod.txt").unlink()
    assert hs.problems(path) and "automod" in hs.problems(path)[0]
    hs.write(path, hs.find("restarts", "daily_restart"), "04:00")
    assert read_toml(path)["restarts"]["daily_restart"] == "04:00"


def test_typed_values_are_read_as_the_file_takes_them() -> None:
    assert hs.parse(hs.find("restarts", "after_game_seconds"), "20") == 20  # a whole number stays one
    assert hs.parse(hs.find("watchdog", "slow_share"), ".5") == 0.5
    assert hs.parse(hs.find("restarts", "backoff_seconds"), "5, 10; 30") == [5, 10, 30]
    assert hs.parse(hs.find("restarts", "daily_restart"), "4:05") == "04:05"
    assert hs.parse(hs.find("automod", "moderators_kick_at_most"), "7d") == "7d"  # a length, not a time of day
    assert hs.parse(hs.find("process", "command"), 'wine "C:/Program Files/x.exe" run') == \
        ["wine", "C:/Program Files/x.exe", "run"]
    for setting, text, why in ((hs.find("restarts", "max_failures"), "0", "between 1 and 100"),
                               (hs.find("watchdog", "drop_share"), "2", "between 0 and 1"),
                               (hs.find("workshop_updates", "restart"), "sometimes", "answer on or off"),
                               (hs.find("restarts", "faulted_retry_minutes"), "30, 0", "each 1 or more"),
                               (hs.find("restarts", "daily_restart"), "25:00", "24-hour clock"),
                               (hs.find("watchdog", "dead"), "restart", "one of watch, act, actnow")):
        with pytest.raises(hs.HostSettingsError, match=why):
            hs.parse(setting, text)


def test_moderators_of_the_console_relay(tmp_path: Path) -> None:
    path = template_root(tmp_path)
    hs.add_relay_user(path, "Alice", "alice-long-password", "moderator")
    hs.add_relay_user(path, "Bob", "bob-long-password", "admin")
    assert [(u.name, u.role) for u in hs.relay_users(path)] == [("Alice", "moderator"), ("Bob", "admin")]
    text = path.read_text(encoding="utf-8")
    assert text.index('# role = "moderator"') < text.index("\n[[relay.user]]") < text.index("# ── HURAGOK ──")
    for name, password, role, why in (("Carol", "bob-long-password", "moderator", "has that password"),
                                      ("alice", "another-password", "moderator", "named Alice already"),
                                      ("Dee", "short", "moderator", "8 to 128"),
                                      ("Dee", "dee-long-password", "god", "the role is one of")):
        with pytest.raises(hs.HostSettingsError, match=why):
            hs.add_relay_user(path, name, password, role)
    hs.change_relay_user(path, "alice", role="faculty")
    hs.change_relay_user(path, "Bob", password="bob-new-password")
    hs.remove_relay_user(path, "Alice")
    users = read_toml(path)["relay"]["user"]
    assert users == [{"name": "Bob", "password": "bob-new-password", "role": "admin"}]
    assert hs.problems(path) == []
    hs.remove_relay_user(path, "Bob")  # the last one: [relay] keeps its own settings
    assert "user" not in read_toml(path)["relay"] and read_toml(path)["relay"]["port_offset"] == 1000
    with pytest.raises(OSError, match="settings.toml: there's no"):
        hs.remove_relay_user(path, "Bob")  # the refusal names the file, not the copy it was tried on


def test_array_blocks_and_top_keys_are_changed_in_place(tmp_path: Path) -> None:
    path = tmp_path / "x.toml"
    path.write_text('name = "x"  # a note\n\n[relay]\nenabled = true\n# Moderators below.\n\n[rcon]\nuse_host_key = true\n',
                    encoding="utf-8")
    add_array_block(path, ("relay", "user"), {"name": "A", "password": "aaaaaaaa", "role": "moderator"})
    add_array_block(path, ("relay", "user"), {"name": "B", "password": "bbbbbbbb", "role": "admin"})
    text = path.read_text(encoding="utf-8")
    assert text.index("# Moderators below.") < text.index('name = "A"') < text.index('name = "B"') < text.index("[rcon]")
    set_array_block_key(path, ("relay", "user"), "b", "role", "faculty")
    remove_array_block(path, ("relay", "user"), "A")
    assert read_toml(path)["relay"] == {"enabled": True, "user": [{"name": "B", "password": "bbbbbbbb", "role": "faculty"}]}
    with pytest.raises(TomlEditError, match="no \\[\\[relay.user\\]\\] block named C"):
        remove_array_block(path, ("relay", "user"), "C")
    only = tmp_path / "only.toml"
    only.write_text("a = 1\n", encoding="utf-8")
    add_array_block(only, ("relay", "user"), {"name": "A"})
    remove_array_block(only, ("relay", "user"), "A")  # the last one: a table only the blocks made goes too
    assert read_toml(only) == {"a": 1}
    assert remove_top_key(path, "name") and not remove_top_key(path, "name") and not remove_top_key(path, "rcon")
    assert "name" not in read_toml(path) and "# Moderators below." in path.read_text(encoding="utf-8")


# commands.toml ---------------------------------------------------------------------------------------------

def test_who_is_who_and_who_may_use_which_command(tmp_path: Path) -> None:
    path = template_root(tmp_path).parent / "commands.toml"
    assert add_player(path, "moderator", BRAVO.upper(), "Bravo: added in the window") == []
    assert player_notes(path)[BRAVO] == "Bravo: added in the window"
    assert add_player(path, "member", BRAVO, "Bravo: a member now") == ["moderator"]  # one role each
    members = load_permissions(path).members
    assert BRAVO in members["member"] and BRAVO not in members["moderator"]
    assert remove_player(path, "member", BRAVO) and not remove_player(path, "member", BRAVO)
    with pytest.raises(PermissionsError, match="not a player ID"):
        add_player(path, "faculty", "Alice", "")
    with pytest.raises(PermissionsError, match="admins are the servers' own"):
        add_player(path, "admin", FACULTY, "")
    set_command_role(path, "kick", "admin")
    permissions = load_permissions(path)
    assert permissions.roles["kick"] == "admin" and "# " + all_commands()["kick"].help in path.read_text(encoding="utf-8")
    set_command_off(path, "kick", True)
    assert "kick" in load_permissions(path).off
    set_command_off(path, "kick", False)
    assert "kick" not in load_permissions(path).off and load_permissions(path).roles["kick"] == "admin"
    unchanged = path.read_text(encoding="utf-8")
    with pytest.raises(PermissionsError, match="not changed .*keeps lines starting with /"):
        set_top(path, "prefix", "/")
    assert path.read_text(encoding="utf-8") == unchanged
    set_top(path, "prefix", "?")
    assert load_permissions(path).prefix == "?"
    assert MOD not in load_permissions(path).members["moderator"]  # the template lists nobody


# automod.txt and names.txt ---------------------------------------------------------------------------------

def test_rules_are_written_in_their_five_parts_and_read_back(tmp_path: Path) -> None:
    assert rule_line(["badword", "-badwordy"], ["1d", "7d"], None, 2, ["1h"], 3, "slurs") == \
        "badword, -badwordy | 1d, 7d | 2, 1h | 3 | slurs"
    assert rule_line(["kickword"], [], None, 0, [], None, "") == "kickword | | 0"  # with nothing, it would only report
    assert rule_line(["askword"], [], None, None, [], None, "ask") == "askword | | | | ask"  # it only reports
    assert rule_line(["word"], [], None, 0, [], 0, "") == "word | | | 0"  # four parts ending in a number: not 0.2's
    assert rule_line(["meanword"], ["1d", "3d", "7d"], 8, 5, [], None, "mean") == "meanword | 1d, 3d, 7d, 8 | 5 | | mean"
    assert rule_line(["w"], ["1d"], None, None, [], None, "") == "w | 1d"  # never kicked
    assert rule_line(["w"], [], None, 0, ["1h"], None, "") == "w | | 1h"  # no mutes: no count before the kicks
    mean = parse_line("meanword | 1d, 3d, 7d, 8 | 5 | | mean", 1)
    assert mean is not None and line_of(mean) == "meanword | 1d, 3d, 7d, 8 | 5 | | mean"
    rule = parse_line("badword, -badwordy | 1d, 7d | 2, 1h | 3 | slurs", 1)
    assert rule is not None and line_of(rule) == "badword, -badwordy | 1d, 7d | 2, 1h | 3 | slurs"
    assert ladder(rule) == ["1st: muted for 1 day", "2nd: muted for 7 days", "3rd: kicked for 1 hour",
                            "4th: banned for good"]
    assert line_of(parse_line("w | 1d | 1h", 1)) == "w | 1d | 1, 1h"  # when the kicks start, written out
    assert ladder(parse_line("w | 1d, 3d", 1)) == ["1st: muted for 1 day", "2nd and after: muted for 3 days"]
    assert ladder(parse_line("w | | 0", 1)) == ["every time: kicked"]
    assert ladder(parse_line("w", 1)) == ["every time: a ticket for the staff, nothing in game"]  # nothing in it: it only reports
    assert ladder(parse_line("w | 1d | 2 | 9", 1)) == ["1st and 2nd: muted for 1 day", "3rd to 9th: kicked",
                                                       "10th: banned for good"]  # strikes that do the same, as one
    path = template_root(tmp_path).parent / "automod.txt"
    header = path.read_text(encoding="utf-8")
    change_rule(path, None, "badword | 1h | | | rude")
    rules = change_rule(path, None, "worstword | | | 0 | threats")
    assert [r.name for r in rules] == ["rude", "threats"]
    line = rules[0].line
    change_rule(path, line, "badword, rudeword | 1h | | | rude")
    with pytest.raises(RuleError, match="is named threats already"):
        change_rule(path, line, "badword | | | | threats")
    with pytest.raises(RuleError, match="isn't a time"):
        change_rule(path, None, "w | soon")
    change_rule(path, rules[1].line, None)
    assert [(r.name, r.words) for r in read_rules(path)] == [("rude", ["badword", "rudeword"])]
    assert path.read_text(encoding="utf-8").startswith(header)  # its notes for the host stay at the top
    with pytest.raises(RuleError, match="isn't a rule any more"):
        change_rule(path, 1, "x")  # line 1 is a note


def test_banned_names_are_added_and_taken_off_with_their_notes(tmp_path: Path) -> None:
    path = tmp_path / "names.txt"
    add_name(path, "BadName", "Alice", "impersonating an admin")
    add_name(path, "*slur*", "Bob")
    text = path.read_text(encoding="utf-8")
    assert "# Vergil's banned names" in text and "by Alice: impersonating an admin\nBadName\n" in text
    assert [n.text for n in read_names(path)] == ["BadName", "*slur*"]
    assert remove_name(path, "BADNAME", same_name) == 1 and "impersonating" not in path.read_text(encoding="utf-8")
    assert remove_name(path, "BadName", same_name) == 0 and [n.text for n in read_names(path)] == ["*slur*"]


# A server's mods, and the players seen -------------------------------------------------------------------------

def test_the_mods_switched_off_are_read_from_the_hosts_file(tmp_path: Path) -> None:
    content = tmp_path / "content"
    (content / "Mods").mkdir(parents=True)
    assert disabled_mods(content) == []
    (content / "disabled-mods.json").write_text('{"packages": ["Mods/canyon"]}', encoding="utf-8")
    assert disabled_mods(content) == ["Mods/canyon"]
    (content / "disabled-mods.json").write_text('{"mods": ["Mods/canyon"]}', encoding="utf-8")
    with pytest.raises(DisabledModsError, match="isn't written as"):
        disabled_mods(content)  # a shape the server doesn't read either: said, never written over
    assert json.loads((content / "disabled-mods.json").read_text(encoding="utf-8")) == {"mods": ["Mods/canyon"]}


def test_the_players_seen_lately(tmp_path: Path) -> None:
    assert recent_players(tmp_path / "none.sqlite3") == [] and recent_players(None) == []
    storage = Storage(tmp_path / "records.sqlite3")
    storage.record_join(FACULTY, "Alice", None, when=100.0)
    storage.record_join(BRAVO, "Bravo", None, when=200.0)
    storage.close()
    assert recent_players(tmp_path / "records.sqlite3") == [(BRAVO, "Bravo", 200.0), (FACULTY, "Alice", 100.0)]


# The screens -------------------------------------------------------------------------------------------------

def test_the_dashboard_has_o_open_and_no_e() -> None:
    keys = " ".join(text for _, text, _ in key_rows(None))
    assert "[O] Open" in keys and "[E]" not in keys and "[D] Settings" in keys


def test_d_changes_settings_toml_a_step_at_a_time(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    keys = ["S", "ENTER",  # D's list: How Huragok runs
            "7", "ENTER",  # Automod
            "2", "ENTER", "N",  # dry_run off
            "7", "ENTER", *"4,5,6", "ENTER",  # exempt_roles: moderator, admin, faculty
            "ESC",
            "8", "ENTER", "M", "ENTER",  # the relay's moderators
            "A", "ENTER", *"Alice", "ENTER", *"alice-long-password", "ENTER", "1",  # Alice, moderator
            "1", "ENTER", "R", "2",  # Alice: admin
            "ESC", "ESC",
            *"10", "ENTER", "3", "ENTER", *"not a repository", "ENTER", "x",  # refused: not owner/name
            "ESC", "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    data = read_toml(path)
    assert data["automod"]["dry_run"] is False and data["automod"]["exempt_roles"] == ["moderator", "admin", "faculty"]
    assert data["relay"]["user"] == [{"name": "Alice", "password": "alice-long-password", "role": "admin"}]
    assert data["server_updates"]["repository"] == "ProjectReclaimer/project-reclaimer-releases"
    assert "dry_run = off, written to settings.toml" in text and "when Huragok starts again" in text
    assert "Alice added as moderator" in text and "Alice is admin now" in text
    assert "Not changed ([server_updates] repository = not a repository)" in text and "owner/name" in text
    assert "alice-long-password" not in text  # typed as stars
    assert "Vergil's word list" in text and ALPHA in text  # D's list: Huragok's files above the servers


def test_d_changes_who_is_who_and_the_commands(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    storage = Storage(path.parent / "records" / "huragok.sqlite3")
    storage.record_join(BRAVO, "Bravo", None)
    storage.close()
    def number(role_of_kick: str) -> str:  # where !kick is in the list, which is in order of role
        ordered = sorted(all_commands().values(), key=lambda s: (ROLES.index(role_of_kick if s.name == "kick"
                                                                             else s.role), s.name))
        return str(1 + [s.name for s in ordered].index("kick"))

    keys = ["C", "ENTER",
            "2", "A", "ENTER", "1", "ENTER", "ESC",  # Moderators: add Bravo, seen lately
            "3", "A", "ENTER", "1", "ENTER", "1", "ENTER", "Y", "ESC",  # Members: Bravo (out of moderators); out again
            "4", *number("moderator"), "ENTER", "4", *number("admin"), "ENTER", "O", "ESC",  # kick: admin, then off
            "5", "/", "ENTER", "x",  # prefix /: refused
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    permissions = load_permissions(path.parent / "commands.toml")
    assert BRAVO not in permissions.members["moderator"] and BRAVO not in permissions.members["member"]
    assert permissions.roles["kick"] == "admin" and "kick" in permissions.off
    # Each as their tag (the name from Huragok's records, the start of their ID).
    assert "Bravo cccccccc is a moderator now." in text
    assert "Bravo cccccccc is a member now (no longer moderator: one role each)." in text
    assert "Take Bravo cccccccc out of the members?" in text and "Bravo cccccccc isn't a member any more." in text
    assert "!kick: admin and up." in text and "!kick is off." in text
    assert "keeps lines starting with /" in text


def test_d_names_role_holders_from_the_records_and_notes_them_as_in_game(tmp_path: Path, run) -> None:
    """Who each is comes from Huragok's records (the name now), not the note in commands.toml (the name then, said
    after when it's another); a player is picked by a name or an ID's start too; the note written is !promote's form,
    on one line whatever the name has in it."""
    path = template_root(tmp_path)
    commands = path.parent / "commands.toml"
    cy = "f" * 64
    storage = Storage(path.parent / "records" / "huragok.sqlite3")
    storage.record_join(BRAVO, "Al:pha", None, 1_700_000_000)
    storage.record_join(BRAVO, "Bravo", None, 1_700_000_100)
    storage.record_join(cy, "Cy\x1b[2J\r", None, 1_700_000_200)  # control characters: tomllib refuses them in a comment
    storage.close()
    add_player(commands, "moderator", BRAVO, "Al:pha: promoted by Alice on 2026-10-18")
    keys = ["C", "ENTER",
            "2", "ESC",  # Moderators: Bravo, promoted as Al:pha
            "3", "A", "ENTER", "1", "ENTER", "ESC",  # Members: Cy, the latest seen
            "1", "A", "ENTER", *BRAVO[:8], "ENTER", "ESC",  # Faculty: Bravo, by the start of their ID
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = " ".join(text_of(terminal).split())
    assert "Bravo cccccccc" in text and "promoted by Alice on 2026-10-18 (as Al:pha)" in text
    members = load_permissions(commands).members  # read as Huragok reads it: the notes didn't break it
    assert cy in members["member"] and BRAVO in members["faculty"] and BRAVO not in members["moderator"]
    notes = player_notes(commands)
    assert notes[cy].startswith("Cy [2J: added as member by the host in Huragok's window on ")
    assert notes[BRAVO].startswith("Bravo: added as faculty by the host in Huragok's window on ")
    assert "Bravo cccccccc is faculty now (no longer moderator: one role each)." in text


def test_d_adds_vergils_rules_and_banned_names(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    keys = ["A", "ENTER",
            "A", "ENTER", *"badword, worseword", "ENTER", "3", *"slurs", "ENTER", "Y",  # mutes, 1 day out, the ban
            "T", "ENTER", *"what a b4dw0rd", "ENTER", "x",  # caught, disguised
            "1", "ENTER", "S", "1", "Y",  # kicked every time instead
            "A", "ENTER", *"rudeword", "ENTER", "6", "Y", *"1d, perm", "ENTER", "Y", *"3", "ENTER", *"30m", "ENTER",
            "N", "ENTER", "Y",  # its own: muted 1 day, then for good, out 30 min from the 4th; unnamed
            "ESC",
            "N", "ENTER",
            "A", "ENTER", *"BadName", "ENTER", *"impersonation", "ENTER",
            "T", "ENTER", *"B4dName", "ENTER", "x",
            "T", "ENTER", *"worseword fan", "ENTER", "x",  # a name with a word from the word list
            "1", "ENTER", "Y",  # taken off again
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    rules = read_rules(path.parent / "automod.txt")
    assert [line_of(r) for r in rules] == ["badword, worseword | | 0 | | slurs", "rudeword | 1d, perm | 3, 30m"]  # 0: kicked every time
    assert "1st: muted for 1 day" in text and "3rd: kicked for 1 day" in text and "4th: banned for good" in text
    assert "Added." in text and "'b4dw0rd' is caught by slurs" in text and "Saved." in text
    assert "2nd and 3rd: muted for good" in text and "4th and after: kicked for 30 minutes" in text
    assert "has no name, so its strikes are kept under rule2" in text
    assert read_names(path.parent / "names.txt") == []
    assert "BadName is banned" in text and "the banned name 'BadName'" in text and "BadName can be used again." in text
    assert "it has 'worseword' in it, the word list's worseword (slurs line)" in text


def test_o_opens_the_folder_and_any_file_as_it_is(tmp_path: Path, run, monkeypatch) -> None:
    """The dashboard's O: Huragok's folder, settings.toml, and a server's folder and its dedicated.toml, each opened
    as it is. (A server's mods, which this test also looked at in D → M, are G's now: test_content.py,
    test_g_lists_a_servers_mods_as_its_disabled_mods_json_has_them.)"""
    path = template_root(tmp_path)
    folder = path.parent / "SERVERS" / ALPHA
    opened: list[Path] = []
    monkeypatch.setattr(desktop, "open_editor", lambda p: opened.append(p) or f"opened {p.name}")
    monkeypatch.setattr(desktop, "open_path", lambda p: opened.append(p) or f"opened {p}")
    for keys in (["1", "ENTER", "x"], ["2", "ENTER", "x"], ["7", "ENTER", "1", "ENTER", "x"],
                 ["7", "ENTER", "2", "ENTER", "x"]):
        menu, terminal = screen(path, keys)
        run(menu.screen_open())
    assert opened == [path.parent, path, folder, folder / "dedicated.toml"]
    assert "OPEN" in text_of(terminal) and "re-checks its files" in text_of(terminal)


def test_d_says_what_it_cant_read(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    (path.parent / "automod.txt").write_text("bad | 5x\n", encoding="utf-8")
    (path.parent / "commands.toml").unlink()
    menu, terminal = screen(path, ["A", "ENTER", "ESC", "C", "ENTER", "N", "ESC"])
    run(menu.screen_settings())
    text = text_of(terminal)
    # A line that doesn't read is left out, not the whole list (finding 2): D counts it, A says why.
    assert "0 rules: none yet · 1 line left out" in text
    assert "Left out: line 1: '5x' isn't a time" in text and "Vergil runs without it; O opens the file" in text
    assert "not there: every command has its default role" in text and "There's no commands.toml" in text
    assert not (path.parent / "commands.toml").exists()


def test_d_settings_toml_refuses_and_takes_out(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    hs.add_relay_user(path, "Alice", "alice-long-password", "moderator")
    keys = ["S", "ENTER",
            "1", "ENTER", "4", "ENTER", "N",  # dry_run off: it's off already
            "1", "ENTER", "4",  # backend: careful; attach is what it is
            "ESC",
            "3", "ENTER", "1", "ENTER", *"none", "ENTER",  # warn_seconds: none
            "2", "ENTER", *"soon", "ENTER", "x",  # after_game_seconds: not a number
            "ESC",
            *"12", "ENTER", "1", "ENTER", *"D:/MCC", "ENTER", "1", "ENTER", "-", "ENTER",  # mcc_folder, then out
            "ESC",
            "7", "ENTER", "7", "ENTER", "-", "ENTER",  # exempt_roles: none
            "ESC",
            "8", "ENTER", "M", "ENTER",
            "A", "ENTER", *"Bob", "ENTER", *"alice-long-password", "ENTER", "1", "x",  # Alice's password: refused
            "1", "ENTER", "P", *"alice-new-password", "ENTER",  # a new password for Alice
            "1", "ENTER", "X", "Y",  # Alice taken out
            "ESC", "ESC", "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    data = read_toml(path)
    assert data["restarts"]["warn_seconds"] == [] and "mcc_folder" not in data["setup"]
    assert data["automod"]["exempt_roles"] == [] and "user" not in data["relay"]
    assert "That's what it is already." in text and "Careful: this changes where Huragok looks" in text
    assert "Not changed: a number." in text
    assert "[setup] mcc_folder = D:/MCC, written" in text and "[setup] mcc_folder taken out of the file" in text
    assert "has that password" in text and "Alice's password changed." in text and "Alice taken out." in text


def test_d_commands_toml_made_faculty_typed_and_the_cooldown(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    commands = path.parent / "commands.toml"
    commands.unlink()
    keys = ["C", "ENTER", "Y",  # made, as init writes it
            "1", "A", "ENTER", *FACULTY, "ENTER", "ESC",  # faculty by player ID (no records yet)
            "1", "A", "ENTER", *"Alice", "ENTER", "x", "ESC",  # not a player ID
            "6", *"5", "ENTER", "6", *"lots", "ENTER",  # the cooldown, then not a number
            "5", "?", "ENTER",  # the prefix
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    permissions = load_permissions(commands)
    assert FACULTY in permissions.members["faculty"] and permissions.cooldown == 5 and permissions.prefix == "?"
    assert player_notes(commands)[FACULTY].startswith("added as faculty by the host in Huragok's window on ")
    assert "No players in Huragok's records yet" in text and f"(no name yet) {FACULTY[:8]} is faculty now." in text
    assert "Nobody called 'Alice' is on a server or in Huragok's records." in text
    assert "Not changed: a number of seconds, 0 to 3600." in text
    assert "cooldown_seconds = 5 written." in text and "Commands start with ? now: !help reads ?help." in text


def test_d_word_list_changes_and_refusals(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    words = path.parent / "automod.txt"
    change_rule(words, None, "badword | 1h | | | rude")
    change_rule(words, None, "worstword | | | 0 | threats")
    keys = ["A", "ENTER",
            "1", "ENTER", "W", *"badword, rudeword", "ENTER", "Y",  # its words
            "1", "ENTER", "N", "BACKSPACE", "BACKSPACE", "BACKSPACE", "BACKSPACE", *"insults", "ENTER", "Y",  # its name
            "2", "ENTER", "X", "Y",  # threats taken out
            "A", "ENTER", *"slur", "ENTER", "1", *"insults", "ENTER", "ESC",  # a name taken already: asked again
            "A", "ENTER", *"spam", "ENTER", "6", "Y", *"soon", "ENTER", *"1d, 3d", "ENTER", "N", "Y", *"x", "ENTER",
            *"1", "ENTER", *"2h", "ENTER", "Y", "1", "ENTER", "ENTER",  # not a time, not a number, too few for the
            # ban; Enter: enough
            *"name", "ENTER", "ENTER", "N",  # a name !strike keeps; then none, and it isn't added
            "ESC", "N", "ENTER",
            "A", "ENTER", *"***", "ENTER", "x",  # nothing left of it: would catch everyone
            "T", "ENTER", *"Charlie", "ENTER", "x",
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    assert [line_of(r) for r in read_rules(words)] == ["badword, rudeword | 1h | | | insults"]
    assert "Strikes players have under rude stay under that name" in text and "Taken out." in text
    assert "A rule is called insults already" in text and "'soon' isn't a time" in text
    assert "A number, 0 or more." in text and "at least 2, so every mute and kick comes first" in text
    assert "A number, 2 or more." in text and "Not name: !strike <player> name bans a player's name." in text
    assert "The line: spam | 1d, 3d | 1, 2h | 2" in text  # Enter: the least the ban can be
    assert "2nd: kicked for 2 hours, then muted for 3 days" in text and "3rd: banned for good" in text
    assert "it would catch everyone" in text and "That name is fine." in text


def test_d_word_list_mutes_for_good_after_a_number_of_strikes(tmp_path: Path, run) -> None:
    path = template_root(tmp_path)
    words = path.parent / "automod.txt"
    keys = ["A", "ENTER",
            "A", "ENTER", *"meanword", "ENTER", "6",  # your own
            "Y", *"1d, 3d, 7d", "ENTER",  # muted 1 day, 3 days, 7 days
            "Y", *"2", "ENTER", *"8", "ENTER",  # for good: too few for the times; then after 8
            "Y", *"5", "ENTER", "ENTER",  # kicked after 5 strikes: the server's plain kick
            "N", *"mean", "ENTER", "Y",  # never banned
            "A", "ENTER", *"rudeword", "ENTER", "6",
            "Y", *"1d", "ENTER", "Y", "ENTER",  # muted 1 day, then for good after 1 (Enter: the least)
            "N", "Y", "ENTER", *"rude", "ENTER", "Y",  # never kicked; the ban: Enter, the least, after muted for good
            "A", "ENTER", *"spam", "ENTER", "6",
            "Y", *"1d, perm", "ENTER",  # perm last: for good already, so not asked
            "N", "N", *"spam", "ENTER", "Y",
            "ESC", "ESC"]
    menu, terminal = screen(path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    assert [line_of(r) for r in read_rules(words)] == ["meanword | 1d, 3d, 7d, 8 | 5 | | mean",
                                                       "rudeword | 1d, 1 | | 2 | rude", "spam | 1d, perm | | | spam"]
    assert "at least 3, so every mute time comes first" in text and "A number, 3 or more." in text
    assert "6th to 8th: kicked" in text and "9th and after: kicked, then muted for good" in text
    assert "2nd: muted for good" in text and "3rd: banned for good" in text
    assert "at least 1, so every mute and kick comes first; Enter: 2, after muted for good" in text  # a ban before it may be typed: it comes first
    assert "(no: 7d each time from then on)" in text and "(no: perm each time" not in text


def test_d_has_a_servers_bans_and_g_its_playlists_and_custom_games(tmp_path: Path, run) -> None:
    """0.7.0: a server's page in D keeps its bans (B); its playlists, custom games and mods are G's (1, 2 and 4), and
    D no longer offers them."""
    from testkit.setup import setup_root

    settings_path = setup_root(tmp_path)
    keys = ["1", "ENTER",
            "B", "ENTER", "x",  # its bans: not running, so the ban list from its folder
            "ESC", "ESC"]
    menu, terminal = screen(settings_path, keys)
    run(menu.screen_settings())
    text = text_of(terminal)
    assert "isn't running: the ban list from its folder" in text
    assert "[ P]" not in text and "[ G]" not in text and "[ M]" not in text  # not D's letters any more
    keys = ["1", "ENTER",  # Alpha; the catalogue is read
            "1", "ESC",  # its playlists
            "2", "ESC",  # its custom games
            "ESC"]
    menu, terminal = screen(settings_path, keys)
    run(menu.screen_content())
    text = text_of(terminal)
    assert "What it plays › Playlists" in text and "What it plays › Custom games" in text
    # Without the server program, the screen that needs it says so.
    path = template_root(tmp_path / "other")
    menu, terminal = screen(path, ["1", "ENTER", "x"])
    run(menu.screen_content())
    assert "project-reclaimer" in text_of(terminal).lower() or "program" in text_of(terminal)


def test_d_puts_back_a_version_of_dedicated_toml_kept_around_a_quick_action(tmp_path: Path, run) -> None:
    """D -> a server -> F: the versions kept before and after each quick action, newest first; one put back as it was,
    the file as it is now kept first."""
    from huragok.content.quickactions import HISTORY, owner_of
    from huragok.core import versions
    from huragok.core.settings import load

    path = template_root(tmp_path)
    config = path.parent / "SERVERS" / ALPHA / "dedicated.toml"
    settings = load(path)
    original = config.read_text(encoding="utf-8")
    versions.keep_current(settings.records, HISTORY, owner_of(config), config)
    config.write_text(original + "\n# a quick action's line\n", encoding="utf-8")
    versions.keep(settings.records, HISTORY, owner_of(config), config, "quick action: a test")
    menu, terminal = screen(path, ["1", "ENTER", "F", "ENTER", "2", "ENTER", "Y", "ESC", "ESC"])
    run(menu.screen_settings())
    text = text_of(terminal)
    assert "History" in text and "Put back." in text
    assert config.read_text(encoding="utf-8") == original


def test_putting_back_a_version_kept_without_the_console_password_keeps_the_one_the_server_has(tmp_path: Path,
                                                                                               run) -> None:
    """A kept version of dedicated.toml never holds the console password ([rcon] password): put back, the server keeps
    the password its file has now, so D → F never takes its console away (or brings back one changed since)."""
    from huragok.content.quickactions import keep_current_version, keep_version, owner_of
    from huragok.core import versions
    from huragok.core.settings import load

    path = template_root(tmp_path)
    config = path.parent / "SERVERS" / ALPHA / "dedicated.toml"
    settings = load(path)
    original = config.read_text(encoding="utf-8")
    assert 'password = "secretsecret"' in original
    first = keep_current_version(settings, owner_of(config), config)
    assert first is not None and "secretsecret" not in versions.read(first)
    assert versions.read(first) == original.replace('"secretsecret"', '""')
    changed = original.replace('"secretsecret"', '"a-newer-secret"') + "\n# a quick action's line\n"
    config.write_text(changed, encoding="utf-8")
    keep_version(settings, owner_of(config), config, "quick action: a test")
    menu, terminal = screen(path, ["1", "ENTER", "F", "ENTER", "2", "ENTER", "Y", "ESC", "ESC"])
    run(menu.screen_settings())
    assert "Put back." in text_of(terminal)
    assert config.read_text(encoding="utf-8") == original.replace('"secretsecret"', '"a-newer-secret"')
    assert load(path).server(ALPHA).rcon_password == "a-newer-secret"
    for version in versions.versions(settings.records, "settings", owner_of(config), config.name):
        assert "secret" not in versions.read(version)
