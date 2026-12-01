"""Starting the bot over: a Discord that's been wiped, or a test from the top. The token stays, as making a new one isn't what anyone came to do, and so do notes and flags: they're about players, not this Discord.
Used from Huragok's window. With Huragok running it's safe too: the bot reads the file again within seconds, and whatever it's holding for a card that's gone finds nothing there.
"""

from __future__ import annotations

import shutil
import sqlite3
import time
import tomllib
from pathlib import Path

from ..core.files import copy_without, read_kept
from ..core.tomledit import set_top_key
from ..updates.hostfiles import SET_TOKEN, without_token
from .config import DiscordFileError, clean_token, make_file, read, set_mode, set_token

TABLES = ("discord_posts", "discord_tickets", "discord_ticket_lines", "discord_reports", "discord_appeals", "discord_alerts", "discord_tidy")


def written_token(text: str) -> str:
    """The token as the file has it written, read from its line alone: a file that can't be read as a whole (the likeliest reason to start over) still has one to keep.
    The value as written when even that line can't be read, so it's never taken for no token."""
    found = SET_TOKEN.search(text)
    if found is None:
        return ""
    try:
        return clean_token(str(tomllib.loads(f"token = {found.group(2)}")["token"]))
    except tomllib.TOMLDecodeError:
        return found.group(2)


def start_over(path: Path, database: Path) -> list[str]:
    """What it did, to say so. discord.toml is kept beside itself first, as it can hold more than one host's afternoon of choices, but without the token: the new file has it,
    and a copy of it would sit there for good. Webhooks' addresses stay in the copy, the only place they're kept."""
    try:
        config = read(path)
    except DiscordFileError:  # what's the likeliest reason for wanting this
        config = None
    try:
        text = read_kept(path)[0] if path.exists() else ""
    except OSError:
        text = ""
    variable = str(config.data.get("token_variable") or "").strip() if config is not None else ""
    # The token written in the file, which the bot uses before a variable's: kept with the variable when it has both.
    token = clean_token(str(config.data.get("token") or "")) if config is not None else written_token(text)
    mode = str(config.data.get("mode") or "off") if config is not None else "off"
    said: list[str] = []
    if path.exists():
        saved = path.with_name(f"{path.stem}.before-start-over-{time.strftime('%Y%m%d-%H%M%S')}{path.suffix}")
        if written_token(text) in ("", token):  # the new file has it: the copy goes without
            copy_without(path, saved, without_token)
            shutil.copystat(path, saved)  # on Linux and macOS, as private as the file (600)
            said.append(f"The old file is kept as {saved.name}" + (", without the token: the new file has it." if token else "."))
        else:  # a token line that can't be read: the copy is the only place it's kept
            shutil.copy2(path, saved)
            said.append(f"The old file is kept as {saved.name}. It holds the token, so keep it private or delete it.")
        path.unlink()
    make_file(path)
    if token:
        set_token(path, token)
    if variable:
        set_top_key(path, "token_variable", variable)
    if mode == "bot" and (token or variable):
        set_mode(path, "bot")
    said.append("discord.toml is new, with every feature off" + (" and the same token." if token or variable else "."))
    if not database.exists():
        return said
    emptied = 0
    connection = sqlite3.connect(str(database), timeout=10)
    try:
        for table in TABLES:
            try:
                emptied += connection.execute(f"DELETE FROM {table}").rowcount
            except sqlite3.OperationalError:
                continue  # a version before that table: there's nothing in it
        connection.commit()
    finally:
        connection.close()
    said.append(f"The bot's cards and records of this Discord are gone ({emptied} rows). What staff wrote about players stays.")
    return said


__all__ = ["TABLES", "start_over", "written_token"]
