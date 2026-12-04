"""export and import (commandline/transfer.py): a host's players and Discord, added onto another Huragok."""

from __future__ import annotations

import json
import sqlite3
import zipfile
from contextlib import closing
from pathlib import Path

import pytest

from conftest import free_port, write_root

from huragok.commandline import cli, common, firstrun, transfer
from huragok.core import desktop
from huragok.core.settings import load
from huragok.updates.hostfiles import WORD_LIST_STEPS, _load_record, _save_record

ALICE, BOB, CAROL, DAVE = ("a" * 64), ("b" * 64), ("c" * 64), ("d" * 64)


@pytest.fixture(autouse=True)
def no_real_startup(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(desktop, "startup_enabled", lambda: None)


def install(root: Path, servers: tuple[str, ...] = ("Alpha",)) -> Path:
    """A Huragok install as its first start leaves it, with a database file of its own."""
    path = write_root(root, [(name, free_port()) for name in servers])
    path.write_text(path.read_text(encoding="utf-8").replace('database = ""', 'database = "records/huragok.sqlite3"'),
                    encoding="utf-8")
    firstrun.write_files(root)
    return path


def database(settings_path: Path) -> sqlite3.Connection:
    path = load(str(settings_path)).database
    assert path is not None
    transfer.bring_up_to_date(path)
    return sqlite3.connect(str(path), isolation_level=None)


def rows(settings_path: Path, sql: str) -> list[tuple]:
    path = load(str(settings_path)).database
    with closing(sqlite3.connect(str(path))) as db:
        return [tuple(row) for row in db.execute(sql)]


def fill_old(settings_path: Path) -> None:
    """The old install: players, cases, stats, Discord records, and the old servers' own state."""
    with closing(database(settings_path)) as db:
        db.executemany("INSERT INTO players (id, first_seen, last_seen, last_name, visits) VALUES (?, ?, ?, ?, ?)",
                       [(ALICE, 100, 900, "Alice", 10), (BOB, 200, 800, "Bob", 4)])
        db.executemany("INSERT INTO player_names (id, name, first_seen, last_seen, folded) VALUES (?, ?, ?, ?, ?)",
                       [(ALICE, "Alice", 100, 900, "alice"), (BOB, "Bob", 200, 800, "bob")])
        db.executemany("INSERT INTO actions (number, time, server, kind, target_id, target_name, by, source, dry_run, "
                       "ok) VALUES (?, ?, 'Alpha', ?, ?, ?, 'Mod', '!', 0, 1)",
                       [(1, 300, "mute", BOB, "Bob"), (2, 400, "kick", BOB, "Bob"), (3, 500, "ban", BOB, "Bob")])
        db.execute("INSERT INTO commands_every_server (number, time, kind, target, name, by) VALUES "
                   "(1, 500, 'ban', ?, 'Bob', 'Mod')", (BOB,))
        db.execute("INSERT INTO commands_probation (target, name, time, by) VALUES (?, 'Carol', 600, 'Admin')",
                   (CAROL,))
        db.execute("INSERT INTO stats_people (number, player_id) VALUES (1, ?), (2, ?)", (ALICE, BOB))
        db.execute("INSERT INTO stats_games (number, game_id, server, map, map_title, variant, mode, team_game, "
                   "ranked, started, ended, winner, players, received) VALUES (1, 'game-old-1', 'Alpha', 'guardian', "
                   "'Guardian', 'Slayer', 'slayer', 0, 0, 1000, 1600, 'Alice', 2, 1601)")
        for number, person, kills in ((1, 1, 25), (2, 2, 10)):
            db.execute("INSERT INTO stats_players (number, game, person, name, place, score, kills, deaths, assists, "
                       "betrayals, suicides, headshots, best_streak, seconds, quit, result, ended) VALUES "
                       "(?, 1, ?, 'x', 1, 0, ?, 5, 0, 0, 0, 0, 0, 600, 0, 'win', 1600)", (number, person, kills))
        db.execute("INSERT INTO stats_medals (part, medal, count) VALUES (1, 'killtacular', 2)")
        db.execute("INSERT INTO stats_kills (game, kills, kept) VALUES (1, X'00', 1601)")
        db.execute("INSERT INTO stats_versus (person, other, month, kills, deaths) VALUES (1, 2, 202611, 7, 3)")
        db.execute("INSERT INTO stats_seasons (number, name, started, started_by) VALUES (1, 'Season 1', 50, 'Host')")
        db.execute("INSERT INTO discord_tickets (number, opened, touched, kind, owner, state, player_id, player_name, "
                   "server, problem, card, persona, open_in, log_in, place, channel, message, thread) VALUES "
                   "(7, 700, 700, 'report', 'staff', 'open', ?, 'Bob', 'Alpha', '', '{}', 'vergil', 'c', 'l', 'p', "
                   "'111', '222', '')", (BOB,))
        db.execute("INSERT INTO discord_ticket_lines (ticket, time, text) VALUES (7, 701, 'opened')")
        db.execute("INSERT INTO discord_appeals (number, time, member, member_name, player_id, player_name, about, "
                   "ticket) VALUES (1, 702, 'm1', 'Bob#1', ?, 'Bob', 'ban', 7)", (BOB,))
        db.execute("INSERT INTO discord_links (player_id, player_name, member, member_name, name_seen, time, by) VALUES "
                   "(?, 'Alice', '555', 'alice', 900, 900, 'link')", (ALICE,))
        db.execute("INSERT INTO discord_posts (key, message, value, time) VALUES ('board:kills all', '999', '', 1)")
        # The old servers' state, never brought over
        db.execute("INSERT INTO commands_timed_settings (server, key, value, before, had_own, until, length, time) "
                   "VALUES ('Alpha', 'voice_global', 0, 1, 0, 5, '10m', 1)")
        db.execute("INSERT INTO commands_toggled (server, key, had_own, time) VALUES ('Alpha', 'voice_global', 0, 1)")
        db.execute("INSERT INTO stats_read (file, size) VALUES ('E:/huragok/x.json', 10)")
    root = settings_path.parent
    (root / "commands.toml").write_text((root / "commands.toml").read_text(encoding="utf-8")
                                        .replace("[faculty]\n", "[faculty]\n", 1), encoding="utf-8")
    from huragok.core.tomledit import add_to_list

    add_to_list(root / "commands.toml", "faculty", "players", ALICE, "Alice: the host")
    add_to_list(root / "commands.toml", "moderator", "players", BOB, "Bob: promoted by Alice")
    add_to_list(root / "commands.toml", "member", "players", CAROL, "Carol: a probationary moderator")
    discord = root / "discord.toml"
    discord.write_text(discord.read_text(encoding="utf-8").replace('mode = "off"', 'mode = "bot"', 1)
                       .replace('token = ""', 'token = "the-old-token"', 1), encoding="utf-8")
    (root / "records" / "discord-commands.json").write_text('{"registered": 1}', encoding="utf-8")
    (root / "automod.txt").write_text("# the old community's list\nfoo = mute 10m\n", encoding="utf-8")
    names = root / "names.txt"
    names.write_text(names.read_text(encoding="utf-8") + "BadName\n", encoding="utf-8")
    folder = root / "SERVERS" / "Alpha"
    (folder / "data" / "stats-key.json").write_text('{"key": "old-alpha"}', encoding="utf-8")
    (folder / "bans.json").write_text('{"players": [], "vpn_allowed": ["x"]}', encoding="utf-8")


def export_all(settings_path: Path, tmp_path: Path, **options) -> Path:
    settings = load(str(settings_path))
    done = transfer.export(settings, options.pop("parts", transfer.PARTS), to=tmp_path / "export.zip", **options)
    return done.path


def import_zip(settings_path: Path, zip_path: Path, tmp_path: Path, *, check: bool = False) -> transfer.Imported:
    settings = load(str(settings_path))
    work = tmp_path / f"work-{len(list(tmp_path.glob('work-*')))}"
    work.mkdir()
    opened = transfer.open_export(zip_path, work)
    transfer.check_version(opened.meta)
    transfer.check_not_imported(settings, opened.meta)
    return transfer.import_export(settings, opened, check=check, say=transfer.Said(settings, "import.log"))


# Into a fresh install --------------------------------------------------------------------------------------------

def test_everything_comes_over_into_a_fresh_install(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path)
    with zipfile.ZipFile(zip_path) as archive:
        names = set(archive.namelist())
    assert {"export.json", "huragok.sqlite3", "ranks.json", "discord.toml", "discord-commands.json", "automod.txt",
            "names.txt", "stats-keys/Alpha/stats-key.json", "ban-lists/Alpha/bans.json"} <= names

    new = install(tmp_path / "new")
    imported = import_zip(new, zip_path, tmp_path)
    root = new.parent
    # The database: case numbers, tickets and games as they were; the old servers' state left behind
    assert rows(new, "SELECT number, kind FROM actions ORDER BY number") == [(1, "mute"), (2, "kick"), (3, "ban")]
    assert rows(new, "SELECT target, kind FROM commands_every_server") == [(BOB, "ban")]
    assert rows(new, "SELECT number FROM discord_tickets") == [(7,)]
    assert rows(new, "SELECT ticket FROM discord_appeals") == [(7,)]
    assert rows(new, "SELECT seq FROM sqlite_sequence WHERE name = 'discord_tickets'") == [(7,)]
    assert rows(new, "SELECT message FROM discord_posts") == [("999",)]
    assert rows(new, "SELECT COUNT(*) FROM commands_timed_settings") == [(0,)]
    assert rows(new, "SELECT COUNT(*) FROM commands_toggled") == [(0,)]
    assert rows(new, "SELECT COUNT(*) FROM stats_read") == [(0,)]
    assert rows(new, "SELECT target FROM commands_probation") == [(CAROL,)]
    # Ranks into the fresh commands.toml, with their notes
    ranks = transfer.read_ranks(root / "commands.toml")
    assert ranks["faculty"] == [[ALICE, "Alice: the host"]] and ranks["moderator"][0][0] == BOB
    assert ranks["member"][0][0] == CAROL
    # Discord, as it was set up, token and all
    discord = (root / "discord.toml").read_text(encoding="utf-8")
    assert 'mode = "bot"' in discord and 'token = "the-old-token"' in discord
    assert (root / "records" / "discord-commands.json").read_text(encoding="utf-8") == '{"registered": 1}'
    # Word lists: the fresh install's were the templates, so the old ones are its own now; names added
    assert "foo = mute 10m" in (root / "automod.txt").read_text(encoding="utf-8")
    assert "BadName" in (root / "names.txt").read_text(encoding="utf-8")
    # The stats key into the same-named folder (it hadn't started: no key of its own); ban lists kept for reference
    assert (root / "SERVERS" / "Alpha" / "data" / "stats-key.json").read_text(encoding="utf-8") == '{"key": "old-alpha"}'
    assert (root / "records" / "imported" / "ban-lists" / "Alpha" / "bans.json").is_file()
    assert json.loads((root / "records" / "imports.json").read_text(encoding="utf-8"))[0]["parts"] == list(transfer.PARTS)
    assert imported.merged is not None and imported.merged.added["actions"] == 3
    assert (root / "logs" / "import.log").is_file()


# Into an install with players and stats of its own: added, nothing lost -------------------------------------------

def test_an_install_with_its_own_players_keeps_them_and_gains_the_old_ones(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path, parts=["database"])
    new = install(tmp_path / "new")
    with closing(database(new)) as db:  # the Mac's own: Alice played here too, Dave only here
        db.executemany("INSERT INTO players (id, first_seen, last_seen, last_name, visits) VALUES (?, ?, ?, ?, ?)",
                       [(ALICE, 50, 1000, "Alice (Mac)", 3), (DAVE, 950, 990, "Dave", 1)])
        db.executemany("INSERT INTO actions (number, time, server, kind, target_id, by, source, dry_run, ok) VALUES "
                       "(?, ?, 'Mac', 'warn', ?, 'Vergil', 'vergil', 0, 1)", [(1, 960, DAVE), (2, 970, DAVE)])
        db.execute("INSERT INTO stats_people (number, player_id) VALUES (1, ?), (2, ?)", (DAVE, ALICE))
        db.execute("INSERT INTO stats_games (number, game_id, server, map, map_title, variant, mode, team_game, "
                   "ranked, started, ended, winner, players, received) VALUES (1, 'game-mac-1', 'Mac', 'pit', "
                   "'The Pit', 'Slayer', 'slayer', 0, 0, 980, 990, 'Dave', 2, 991)")
        for number, person, kills in ((1, 1, 4), (2, 2, 6)):
            db.execute("INSERT INTO stats_players (number, game, person, name, place, score, kills, deaths, assists, "
                       "betrayals, suicides, headshots, best_streak, seconds, quit, result, ended) VALUES "
                       "(?, 1, ?, 'x', 1, 0, ?, 1, 0, 0, 0, 0, 0, 600, 0, 'win', 990)", (number, person, kills))
        db.execute("INSERT INTO stats_medals (part, medal, count) VALUES (2, 'double_kill', 1)")
        db.execute("INSERT INTO stats_versus (person, other, month, kills, deaths) VALUES (2, 1, 202611, 2, 1)")
        db.execute("INSERT INTO stats_versus (person, other, month, kills, deaths) VALUES (1, 2, 202611, 1, 2)")

    import_zip(new, zip_path, tmp_path)
    # Players: in both, put together (earliest first, latest last, visits added); Dave stays
    assert rows(new, f"SELECT first_seen, last_seen, last_name, visits FROM players WHERE id = '{ALICE}'") == \
        [(50.0, 1000.0, "Alice (Mac)", 13)]
    assert rows(new, f"SELECT COUNT(*) FROM players WHERE id = '{DAVE}'") == [(1,)]
    # Cases: the old ones keep their numbers (Discord's cards quote them); this install's two move up
    assert rows(new, "SELECT number, kind, target_id FROM actions ORDER BY number") == [
        (1, "mute", BOB), (2, "kick", BOB), (3, "ban", BOB), (4, "warn", DAVE), (5, "warn", DAVE)]
    # Stats: every player's kills from both installs, each game whole
    totals = dict(rows(new, "SELECT p.player_id, SUM(s.kills) FROM stats_players s JOIN stats_people p "
                            "ON p.number = s.person GROUP BY p.player_id"))
    assert totals == {ALICE: 31, BOB: 10, DAVE: 4}
    assert sorted(rows(new, "SELECT game_id FROM stats_games")) == [("game-mac-1",), ("game-old-1",)]
    medals = rows(new, "SELECT p.player_id, m.medal FROM stats_medals m JOIN stats_players s ON s.number = m.part "
                       "JOIN stats_people p ON p.number = s.person ORDER BY m.medal")
    assert medals == [(ALICE, "double_kill"), (ALICE, "killtacular")]
    assert rows(new, "SELECT g.game_id FROM stats_kills k JOIN stats_games g ON g.number = k.game") == [("game-old-1",)]
    # Head-to-heads: Alice against Bob from the old install; Alice against Dave from this one, untouched
    versus = dict(((a, b), (k, d)) for a, b, k, d in rows(
        new, "SELECT pa.player_id, pb.player_id, v.kills, v.deaths FROM stats_versus v JOIN stats_people pa ON "
             "pa.number = v.person JOIN stats_people pb ON pb.number = v.other"))
    assert versus == {(ALICE, BOB): (7, 3), (ALICE, DAVE): (2, 1), (DAVE, ALICE): (1, 2)}


def test_a_look_writes_nothing(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path)
    new = install(tmp_path / "new")
    root = new.parent
    before = {path: path.read_bytes() for path in root.rglob("*") if path.is_file()}
    looked = import_zip(new, zip_path, tmp_path, check=True)
    assert looked.merged is not None and looked.merged.added["actions"] == 3
    after = {path: path.read_bytes() for path in root.rglob("*") if path.is_file() and path.name != "import.log"}
    assert after == {path: data for path, data in before.items() if path.name != "import.log"}
    assert not (root / "records" / "huragok.sqlite3").exists()  # not even made


# Refused, and why -------------------------------------------------------------------------------------------------

def test_the_same_export_or_a_second_database_from_one_install_is_refused(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    first = export_all(old, tmp_path)
    new = install(tmp_path / "new")
    import_zip(new, first, tmp_path)
    with pytest.raises(transfer.TransferError, match="imported here already"):
        import_zip(new, first, tmp_path)
    second = load(str(old))
    later = transfer.export(second, transfer.PARTS, to=tmp_path / "later.zip").path
    with pytest.raises(transfer.TransferError, match="head-to-heads twice"):
        import_zip(new, later, tmp_path)
    ranks_only = transfer.export(second, ["ranks", "discord"], to=tmp_path / "ranks.zip").path
    import_zip(new, ranks_only, tmp_path)  # without the database: fine again


def test_a_newer_export_and_a_damaged_one_are_refused(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path)
    with zipfile.ZipFile(zip_path) as archive:
        meta = json.loads(archive.read("export.json"))
        contents = {name: archive.read(name) for name in archive.namelist()}
    newer = tmp_path / "newer.zip"
    with zipfile.ZipFile(newer, "w") as archive:
        for name, data in contents.items():
            archive.writestr(name, json.dumps(meta | {"huragok": "9.0.0"}) if name == "export.json" else data)
    work = tmp_path / "w1"
    work.mkdir()
    with pytest.raises(transfer.TransferError, match="newer than this one"):
        transfer.check_version(transfer.open_export(newer, work).meta)
    damaged = tmp_path / "damaged.zip"
    with zipfile.ZipFile(damaged, "w") as archive:
        for name, data in contents.items():
            archive.writestr(name, b"not it" if name == "names.txt" else data)
    work = tmp_path / "w2"
    work.mkdir()
    with pytest.raises(transfer.TransferError, match="damaged"):
        transfer.open_export(damaged, work)


# Options -----------------------------------------------------------------------------------------------------------

def test_without_the_token_this_installs_own_is_kept(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path, parts=["discord"], token=False)
    with zipfile.ZipFile(zip_path) as archive:
        exported = archive.read("discord.toml").decode()
        assert set(archive.namelist()) == {"export.json", "discord.toml", "discord-commands.json"}
    assert 'token = ""' in exported and "the-old-token" not in exported
    new = install(tmp_path / "new")
    discord = new.parent / "discord.toml"
    discord.write_text(discord.read_text(encoding="utf-8").replace('token = ""', 'token = "the-new-token"', 1),
                       encoding="utf-8")
    import_zip(new, zip_path, tmp_path)
    text = discord.read_text(encoding="utf-8")
    assert 'mode = "bot"' in text and 'token = "the-new-token"' in text


def test_what_an_import_sets_aside_never_holds_the_bots_token(tmp_path: Path) -> None:
    """An import that replaces discord.toml keeps the old one in records/before-import-<when>/ first, and the copy
    stays for good: the token in force is in the new discord.toml (this install's own, when the export came without
    one), never in the copy. The rest of the copy is as it was, a webhook's address too (the new file may lack it)."""
    old = install(tmp_path / "old")
    fill_old(old)
    (tmp_path / "without").mkdir()
    (tmp_path / "with").mkdir()
    without = export_all(old, tmp_path / "without", parts=["discord"], token=False)
    with_token = export_all(old, tmp_path / "with", parts=["discord"])
    hook = "https://discord.com/api/webhooks/1/secret-part"

    def imported(name: str, zip_path: Path, discord_text: str) -> tuple[str, str, list[str]]:
        new = install(tmp_path / name)
        discord = new.parent / "discord.toml"
        discord.write_text(discord_text, encoding="utf-8")
        lines = import_zip(new, zip_path, tmp_path).lines
        [copy] = (new.parent / "records").glob("before-import-*/discord.toml")
        return copy.read_text(encoding="utf-8"), discord.read_text(encoding="utf-8"), lines

    fresh = (tmp_path / "old" / "discord.toml").read_text(encoding="utf-8").replace('"the-old-token"', '""')
    own = fresh.replace('token = ""', 'token = "the-new-token"', 1).replace('webhook = ""', f'webhook = "{hook}"', 1)
    # The export without a token: this install's own goes into the new file, and only there.
    kept, now, lines = imported("new", without, own)
    assert kept == own.replace('"the-new-token"', '""') and hook in kept
    assert 'token = "the-new-token"' in now and 'mode = "bot"' in now
    assert any("before-import-" in line and "without the token" in line for line in lines)
    # The export with one: the export's is the one in force, and the one it replaced isn't kept anywhere.
    kept, now, _ = imported("new-2", with_token, own)
    assert "the-new-token" not in kept and "the-old-token" not in kept and 'token = "the-old-token"' in now
    # A discord.toml that can't be read as a whole: its token is still the one kept, in the new file alone.
    kept, now, _ = imported("new-3", without, 'token = "MTIz.broken.file"\nthis isn\'t [ toml\n')
    assert kept == 'token = ""\nthis isn\'t [ toml\n' and 'token = "MTIz.broken.file"' in now


def test_a_rank_held_in_both_keeps_the_higher(tmp_path: Path) -> None:
    from huragok.core.tomledit import add_to_list

    old = install(tmp_path / "old")
    fill_old(old)  # Bob a moderator, Carol a member
    zip_path = export_all(old, tmp_path, parts=["ranks"])
    new = install(tmp_path / "new")
    commands = new.parent / "commands.toml"
    add_to_list(commands, "member", "players", BOB, "Bob: added here")
    add_to_list(commands, "moderator", "players", CAROL, "Carol: made one here")
    import_zip(new, zip_path, tmp_path)
    ranks = {player: role for role, entries in transfer.read_ranks(commands).items() for player, _ in entries}
    assert ranks == {ALICE: "faculty", BOB: "moderator", CAROL: "moderator"}


def test_a_word_list_of_its_own_stays(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = export_all(old, tmp_path, parts=["words"])
    new = install(tmp_path / "new")
    words = new.parent / "automod.txt"
    words.write_text("# the new host's own\nbar = kick\n", encoding="utf-8")
    import_zip(new, zip_path, tmp_path)
    assert words.read_text(encoding="utf-8") == "# the new host's own\nbar = kick\n"
    assert "foo = mute 10m" in (new.parent / "records" / "imported" / "automod.txt").read_text(encoding="utf-8")


def test_the_word_lists_and_discords_update_steps_follow_the_old_install(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    records = old.parent / "records"
    record = _load_record(records)
    record["steps"] = sorted(set(record.get("steps") or []) - set(WORD_LIST_STEPS))  # a list in the old layout
    _save_record(records, record)
    zip_path = export_all(old, tmp_path, parts=["words"])
    new = install(tmp_path / "new")
    assert set(WORD_LIST_STEPS) <= set(_load_record(new.parent / "records").get("steps") or [])  # its own template
    import_zip(new, zip_path, tmp_path)
    assert not set(WORD_LIST_STEPS) & set(_load_record(new.parent / "records").get("steps") or [])  # they run here


def test_a_stats_key_waits_for_its_folder_and_never_replaces_one(tmp_path: Path) -> None:
    old = install(tmp_path / "old", ("Alpha", "Bravo"))
    fill_old(old)
    (old.parent / "SERVERS" / "Bravo" / "data" / "stats-key.json").write_text('{"key": "old-bravo"}', encoding="utf-8")
    zip_path = export_all(old, tmp_path, parts=["stats-keys"])
    new = install(tmp_path / "new")  # Alpha only, and it has started: a key of its own
    (new.parent / "SERVERS" / "Alpha" / "data" / "stats-key.json").write_text('{"key": "new-alpha"}', encoding="utf-8")
    imported = import_zip(new, zip_path, tmp_path)
    assert (new.parent / "SERVERS" / "Alpha" / "data" / "stats-key.json").read_text(encoding="utf-8") == \
        '{"key": "new-alpha"}'
    assert any("Bravo: no server folder called Bravo" in line for line in imported.lines)
    write_root(new.parent, [("Bravo", free_port())])  # set up later
    new.write_text(new.read_text(encoding="utf-8").replace('database = ""', 'database = "records/huragok.sqlite3"'),
                   encoding="utf-8")
    lines = transfer.place_stats_keys(load(str(new)))
    assert any("Bravo: put in place" in line for line in lines)
    assert (new.parent / "SERVERS" / "Bravo" / "data" / "stats-key.json").read_text(encoding="utf-8") == \
        '{"key": "old-bravo"}'


# --final -------------------------------------------------------------------------------------------------------

def test_final_retires_the_old_folder_and_undo_brings_it_back(tmp_path: Path) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    settings = load(str(old))
    lines = transfer.retire(settings, "export.zip")
    discord = old.parent / "discord.toml"
    assert 'mode = "off"' in discord.read_text(encoding="utf-8")
    assert transfer.moved_text(settings) is not None and any("marked moved" in line for line in lines)
    transfer.unretire(settings)
    assert 'mode = "bot"' in discord.read_text(encoding="utf-8") and transfer.moved_text(settings) is None


def rust_marker(settings_path: Path, data: str = "C:/Users/host/AppData/Local/Huragok") -> Path:
    """records/moved.json as the Rust Huragok's takeover writes it (HURAGOK/crates/service/src/handover.rs)."""
    path = settings_path.parent / "records" / transfer.MOVED_RECORD
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"exported": 1796300000, "zip": "the Rust Huragok took this folder's servers over",
                                "discord_mode": None, "startup": False, "by": "rust", "took_over": 1796300000,
                                "python": "0.7.1", "rust": {"version": "0.8.0", "data": data},
                                "undo": "huragok takeover --undo"}), encoding="utf-8")
    return path


def test_a_rust_takeovers_marker_keeps_python_stopped_and_only_rust_gives_the_servers_back(tmp_path: Path,
                                                                                           monkeypatch) -> None:
    """D25: the Rust Huragok's takeover writes this folder's marker (export --final's moved.json). Python says who
    has the servers and how to go back, and --undo-final leaves the marker: removing it here would let both run."""
    old = install(tmp_path / "old")
    settings = load(str(old))
    marker = rust_marker(old)
    text = transfer.moved_text(settings)
    assert text is not None and "The Rust Huragok took this folder's servers over" in text
    assert "huragok takeover --undo" in text and "AppData/Local/Huragok" in text
    assert "the other computer" not in text  # export --final's words are for another computer
    turned_on: list[Path] = []
    monkeypatch.setattr(desktop, "enable_startup", lambda home: turned_on.append(home) or "on")
    assert cli.main(["-c", str(old), "export", "--undo-final"]) == 1
    assert marker.is_file() and not turned_on, "the marker stays, and Python's start at login is never made again"
    # Started anyway (a double click): it ends at once, as MOVED, saying the same
    assert cli.main(["-c", str(old), "start", "--child", "--no-menu"]) == common.MOVED
    # export --final over it is refused before anything is written, and retire() never writes over it (written over,
    # --undo-final would then remove it): the marker is byte for byte the Rust Huragok's
    before = marker.read_bytes()
    zip_path = tmp_path / "final.zip"
    assert cli.main(["-c", str(old), "export", "--yes", "--final", "--only", "database", "-o", str(zip_path)]) == 1
    assert not zip_path.exists()
    assert any("Rust Huragok's" in line for line in transfer.retire(settings, "export.zip"))
    assert marker.read_bytes() == before
    # An export --final marker still undoes as before
    marker.unlink()
    transfer.retire(settings, "export.zip")
    assert "exported with --final" in transfer.moved_text(settings)
    transfer.unretire(settings)
    assert transfer.moved_text(settings) is None


def test_the_commands_end_to_end(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    old = install(tmp_path / "old")
    fill_old(old)
    zip_path = tmp_path / "cli.zip"
    assert cli.main(["-c", str(old), "export", "--yes", "--only", "database,ranks", "-o", str(zip_path)]) == 0
    with zipfile.ZipFile(zip_path) as archive:
        assert set(archive.namelist()) == {"export.json", "huragok.sqlite3", "ranks.json"}
    fresh = tmp_path / "fresh"  # an unzipped Huragok, never started: import writes the first start's files itself
    fresh.mkdir()
    assert cli.main(["-c", str(fresh / "settings.toml"), "import", str(zip_path), "--check"]) == 0
    assert not (fresh / "records" / "imports.json").exists()
    assert cli.main(["-c", str(fresh / "settings.toml"), "import", str(zip_path), "--yes"]) == 0
    assert (fresh / "records" / "huragok.sqlite3").is_file() and (fresh / "records" / "imports.json").is_file()
    assert cli.main(["-c", str(old), "export", "--yes", "--only", "nothing"]) == 1
