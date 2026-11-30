"""D → E: import and export (commandline/transfer.py), a step at a time, for a host who'd rather not type commands.

  1 Import              where the zip is, what it would add (a look that writes nothing), then yes or no. Huragok
                        starts again to take it in, before anything opens the database (the servers keep running).
  2 What gets exported  each part on or off, as settings.toml's [export] (every one off until picked), with the
                        bot's token and retiring this install afterwards among them
  3 Export              what's picked, asked once more, then written; every pick off again afterwards, so the next
                        export is picked afresh (the host's call, 30 November 2026)
  4 Stats keys          kept stats keys into the server folders of the same name (import --place-keys)
"""

from __future__ import annotations

import sqlite3
import tempfile
import time
from pathlib import Path
from typing import Any

from ...commandline import transfer
from ...core.settings import EXPORT_KEYS
from .base import Screens

PICKS = {  # [export]'s keys: what each is, for the list
    "database": ("The database", "players, cases, strikes, mutes, bans and admins, stats, leaderboards, seasons, "
                                "Discord's records"),
    "ranks": ("Ranks", "faculty, moderators and members"),
    "discord": ("The Discord setup", "the bot, its roles, channels, and every feature and whether it's on"),
    "token": ("The bot's token", "with the Discord setup: the bot comes back in one step (keep the zip private)"),
    "words": ("Vergil's word lists", "the word list and the banned names"),
    "stats_keys": ("Stats keys", "each server's identity with the stats service"),
    "ban_lists": ("Ban lists", "each server's own, for reference: VPN allowances, admins added at its console"),
    "final": ("Retire this install afterwards", "its Discord bot and start at boot off; Huragok closes and won't "
                                                 "start here again (start.cmd export --undo-final brings it back)"),
}


class TransferScreens(Screens):
    def _transfer_summary(self, settings: Any) -> str:
        parts, _, _ = transfer.picked(settings)
        if parts:
            return f"{len(parts)} part{'s' if len(parts) != 1 else ''} picked for the next export: {', '.join(parts)}"
        return "your players and Discord, to or from another Huragok"

    async def _transfer(self, settings: Any) -> None:
        while True:
            settings = self._settings()
            parts, _, _ = transfer.picked(settings)
            options = [
                ("1", "Import", "an export's players and Discord added to this install: what's here stays"),
                ("2", "What gets exported", self._picks_text(settings)),
                ("3", "Export", "write the zip with what's picked" if parts else "nothing picked yet: 2 first")]
            if (settings.records / transfer.IMPORTED / "stats-keys").is_dir():
                options.append(("4", "Stats keys", "kept stats keys into the server folders of the same name"))
            self.heading("Huragok", "Import and export", note="your players and Discord, to or from another Huragok; "
                                                              "every other setting is each install's own")
            choice = await self.choose("Which?", options, back="Esc goes back")
            if choice is None:
                return
            if choice == "1":
                await self._import(settings)
            elif choice == "2":
                await self._export_picks(settings)
            elif choice == "3":
                if await self._export(settings) == "quit":
                    return
            elif choice == "4":
                for line in transfer.place_stats_keys(settings):
                    self.note(line, "green" if "put in place" in line else None)
                await self.wait_any_key(10)

    def _picks_text(self, settings: Any) -> str:
        parts, token, final = transfer.picked(settings)
        if not parts:
            return "nothing picked yet"
        extra = (" + the token" if token and "discord" in parts else "") + (" · retires this install" if final else "")
        return ", ".join(parts) + extra

    # 2: what gets exported -----------------------------------------------------------------------------------------

    async def _export_picks(self, settings: Any) -> None:
        while True:
            data = transfer._read_toml(settings.path).get("export")
            data = data if isinstance(data, dict) else {}
            on = {key: data.get(key) is True for key in EXPORT_KEYS}
            self.heading("Huragok", "Import and export", "What gets exported",
                         note="each one off until you pick it; all off again once an export is written")
            rows = [(PICKS[key][0], "on" if on[key] else "off", PICKS[key][1]) for key in EXPORT_KEYS]
            panel = self.listing(rows, colours=["green" if on[key] else None for key in EXPORT_KEYS], wrap=True)
            answer = await self.prompt_line("  Which? (number; Esc goes back)", panel=panel)
            if not answer:
                return
            answer = answer.strip()
            if not answer.isdecimal() or not 1 <= int(answer) <= len(EXPORT_KEYS):
                self.note(f"'{answer}' is not one of the choices.", "yellow")
                continue
            key = EXPORT_KEYS[int(answer) - 1]
            picked = await self.choose(f"{PICKS[key][0]}?", [("Y", "on", "now" if on[key] else ""),
                                                            ("N", "off", "now" if not on[key] else "")],
                                       back="Esc leaves it")
            if picked is None or (picked == "Y") == on[key]:
                continue
            try:
                transfer.set_pick(settings, key, picked == "Y")
            except (OSError, ValueError) as error:
                self.note(f"Not changed: {error}", "yellow")
                await self.wait_any_key(6)
                continue
            getattr(self.controller, "settings_saved", lambda: None)()
            if key == "token" and picked == "Y" and not on["discord"]:
                self.note("The token goes in with the Discord setup: pick that too.", "yellow")

    # 3: export --------------------------------------------------------------------------------------------------

    async def _export(self, settings: Any) -> str | None:
        parts, token, final = transfer.picked(settings)
        self.heading("Huragok", "Import and export", "Export")
        if not parts:
            self.note("Nothing's picked yet: 2 (What gets exported) picks what goes in.", "yellow")
            await self.wait_any_key(8)
            return None
        self.listing([(part, transfer.PART_TEXT[part]) for part in parts], wrap=True)
        if "discord" in parts:
            self.note("With the bot's token: it comes back in one step." if token else
                      "Without the bot's token: the other install keeps its own, or sets one with J.")
        if final:
            self.note("Then this install retires: its Discord bot and start at boot go off, Huragok closes (the "
                      "servers keep running) and won't start here again.", "yellow")
        name = f"huragok-export-{time.strftime('%Y-%m-%d-%H%M%S')}.zip"
        if not await self.prompt_yes_no(f"  Write the export now ({name}, beside settings.toml)?", False):
            self.note("Nothing was written.")
            return None
        said: list[tuple[str, str]] = []
        say = transfer.Said(settings, transfer.EXPORT_LOG, show=lambda kind, text: said.append((kind, text)))
        try:
            done = await self.slow(lambda: transfer.export(settings, parts, token=token, to=settings.home / name,
                                                           final=final, say=say),
                                   note="Writing the export: keys pressed meanwhile are ignored until it's done.")
        except (transfer.TransferError, sqlite3.Error, OSError) as error:
            self.note(f"Not exported: {error}", "red")
            await self.wait_any_key(10)
            return None
        transfer.reset_picks(settings)
        getattr(self.controller, "settings_saved", lambda: None)()
        for line in done.left_out:
            say.warn(line)
        size = done.path.stat().st_size
        say.ok(f"Written {done.path} ({size / 1_000_000:.1f} MB). Every pick is off again for the next one.")
        say.warn("It holds " + ("the Discord bot's token, webhook links, " if "discord" in parts and token else "") +
                 "players' IP addresses and chat: keep it like discord.toml. Move it by USB or a private message.")
        say.say("On the other computer: D → E → Import, and the zip's path (or: start.sh import <the zip>).")
        if final:
            for line in transfer.retire(settings, done.path.name):
                say.ok(line)
        for kind, text in said:
            self.note(text, {"ok": "green", "warn": "yellow", "fail": "red"}.get(kind))
        await self.wait_any_key(30)
        if final:
            quit_now = getattr(self.controller, "request_quit", None)
            if quit_now is not None:
                quit_now()  # retired: this Huragok closes; the servers keep running until they're stopped
                return "quit"
        return None

    # 1: import --------------------------------------------------------------------------------------------------

    async def _import(self, settings: Any) -> None:
        self.heading("Huragok", "Import and export", "Import",
                     note="added to what's here: this install's own players, stats and settings stay")
        answer = await self.prompt_line("  The export's zip, its full path (or the folder it's in; Esc goes back)")
        if not answer:
            return
        path = Path(answer.strip().strip('"').strip("'")).expanduser()
        if path.is_dir():
            zips = sorted(path.glob("huragok-export-*.zip"), key=lambda p: p.stat().st_mtime)
            if not zips:
                self.note(f"No huragok-export-….zip in {path}.", "yellow")
                await self.wait_any_key(8)
                return
            path = zips[-1]
            self.note(f"The newest export there: {path.name}")
        if not path.is_file():
            self.note(f"{path} isn't there.", "yellow")
            await self.wait_any_key(8)
            return
        said: list[tuple[str, str]] = []
        say = transfer.Said(settings, transfer.IMPORT_LOG, show=lambda kind, text: said.append((kind, text)))

        def look() -> tuple[dict[str, Any], transfer.Imported]:
            with tempfile.TemporaryDirectory(prefix="huragok-import-") as work:
                opened = transfer.open_export(path, Path(work))
                transfer.check_version(opened.meta)
                transfer.check_not_imported(settings, opened.meta)
                return opened.meta, transfer.import_export(settings, opened, check=True, say=say)

        try:
            meta, result = await self.slow(look, note="Reading the export (a look: nothing is written)…")
        except (transfer.TransferError, sqlite3.Error, OSError) as error:
            self.note(f"It can't be imported: {error}", "red")
            await self.wait_any_key(12)
            return
        when = time.strftime("%Y-%m-%d %H:%M", time.localtime(float(meta.get("exported") or 0)))
        self.note(f"From {meta.get('root')} ({meta.get('system')}), Huragok {meta.get('huragok')}, exported {when}: "
                  f"{', '.join(meta.get('parts') or [])}")
        if result.merged is not None:
            self.listing([tuple(line.split(None, 1)) for line in transfer.summary_lines(result.merged)], wrap=True)
        for line in result.lines:
            self.note(line)
        if not await self.prompt_yes_no("  Import it? Huragok starts again to take it in (the servers keep running), "
                                        "and keeps a copy of what it changes first", False):
            self.note("Nothing was imported.")
            return
        transfer.ask_at_start(settings, path)
        supervisor = getattr(self.controller, "supervisor", None)
        if supervisor is not None:
            self.note("Huragok starts again now to import it (once no server is part way through a restart). "
                      "logs/import.log says how it went.", "green")
            await self.wait_any_key(6)
            supervisor.relaunch_now()
        else:
            self.note("It's imported when Huragok next starts: close Huragok's own window (Q) and start it again. "
                      "logs/import.log says how it went.", "green")
            await self.wait_any_key(10)
