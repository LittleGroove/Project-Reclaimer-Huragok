"""Every version of a host's file that Huragok keeps, with where it came from: a playlist (or a custom game) before
and after each write Huragok makes at the host's asking (a copy from another server, a version put back), and a
change made by hand, found the next time Huragok looks.

    records/<kind>/<owner>/<file name>/<YYYYMMDD-HHMMSS>[-n]/<file name>   the file as it was
                                                              /about.json   when, how it was made, where from

`kind` is "playlists", "custom-games" or "settings" (a server folder's dedicated.toml), `owner` a server's slug.
Each version is a folder of its own, so the window and a second window keeping versions at once never write the same
file; nothing here is thrown away by itself (they're small). A kind whose file holds a password keeps its versions
without it (`scrub`), and about.json says where each was (`left_out`), so putting one back can keep the password the
file has then.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from .files import read_kept, write_atomic

# What keeps a secret out of a kept version: the file's text without it, and where each one taken out was.
Scrub = Callable[[str], tuple[str, list[str]]]

ABOUT = "about.json"
FIRST = "as Huragok first found it"
BY_HAND = "changed outside Huragok"


@dataclass(frozen=True)
class Version:
    copy: Path  # the kept file
    time: float
    how: str  # "saved in G", "labels written for 0.9.18 as it started", "changed outside Huragok", "from package x"
    source: str = ""  # where it came from: another server, a package, a version put back
    sha256: str = ""
    draft: bool = False  # never written to the file (a draft left unsaved): not what the file was
    left_out: tuple[str, ...] = ()  # where each secret the copy was kept without was ("rcon.password"): the file had it

    @property
    def stamp(self) -> str:
        return time.strftime("%Y-%m-%d %H:%M", time.localtime(self.time))


def _folder(records: Path, kind: str, owner: str, name: str) -> Path:
    return records / kind / owner / name


def _digest(path: Path) -> str | None:
    try:
        return hashlib.sha256(path.read_bytes()).hexdigest()
    except OSError:
        return None


def versions(records: Path, kind: str, owner: str, name: str) -> list[Version]:
    """The kept versions of one file, newest first. A version whose about.json can't be read is left out."""
    folder = _folder(records, kind, owner, name)
    found: list[Version] = []
    if not folder.is_dir():
        return found
    for entry in folder.iterdir():
        try:
            about = json.loads((entry / ABOUT).read_text(encoding="utf-8"))
            found.append(Version(entry / name, float(about["time"]), str(about.get("how") or ""),
                                 str(about.get("from") or ""), str(about.get("sha256") or ""),
                                 bool(about.get("draft")), tuple(str(w) for w in about.get("left_out") or ())))
        except (OSError, ValueError, KeyError, TypeError):
            continue
    return sorted(found, key=lambda v: (v.time, v.copy.parent.name), reverse=True)


def keep(records: Path, kind: str, owner: str, path: Path, how: str, source: str = "", *,
         draft: bool = False, scrub: Scrub | None = None) -> Version | None:
    """The file as it is now, kept with how it was made, unless the newest kept version of the file is the same
    (None then, and when there's no file). A draft is compared with the newest draft. `scrub`: the copy goes without
    what it takes out (a password), the rest as it was; the file itself is what's compared. Raises OSError when it
    can't be written."""
    digest = _digest(path)
    if digest is None:
        return None
    kept = [v for v in versions(records, kind, owner, path.name) if v.draft == draft]
    if kept and kept[0].sha256 == digest:
        return None
    folder = _folder(records, kind, owner, path.name)
    now = time.time()
    stamp = time.strftime("%Y%m%d-%H%M%S", time.localtime(now))
    folder.mkdir(parents=True, exist_ok=True)
    target, number = folder / stamp, 2
    while True:
        try:
            target.mkdir()  # taken in one step: two windows keeping a version in the same second get two folders
            break
        except FileExistsError:
            target, number = folder / f"{stamp}-{number}", number + 1
    left_out: list[str] = []
    if scrub is None:
        shutil.copy2(path, target / path.name)
    else:
        text, encoding = read_kept(path)
        text, left_out = scrub(text)
        write_atomic(target / path.name, text, encoding=encoding, newline="")
        shutil.copystat(path, target / path.name)  # its time, and on Linux and macOS its privacy
    write_atomic(target / ABOUT, json.dumps({"time": now, "how": how, "from": source, "sha256": digest,
                                             "file": str(path), **({"draft": True} if draft else {}),
                                             **({"left_out": left_out} if left_out else {})}, indent=2) + "\n")
    return Version(target / path.name, now, how, source, digest, draft, tuple(left_out))


def keep_current(records: Path, kind: str, owner: str, path: Path, *, scrub: Scrub | None = None) -> Version | None:
    """Before Huragok writes over a file at the host's asking: the file as it is, kept when it isn't the newest
    version kept (the first time Huragok sees it, or after someone changed it by hand); None when it is, or there's
    no file. Raises OSError: a write that can't keep what it replaces doesn't go ahead."""
    how = BY_HAND if any(not v.draft for v in versions(records, kind, owner, path.name)) else FIRST
    return keep(records, kind, owner, path, how, scrub=scrub)


def seen(records: Path, kind: str, owner: str, path: Path) -> Version | None:
    """When Huragok lists them: the file as it is, kept as keep_current keeps it. Never raises."""
    try:
        return keep_current(records, kind, owner, path)
    except OSError:
        return None


def keep_text(records: Path, kind: str, owner: str, name: str, text: str, how: str, source: str = "") -> Version | None:
    """Text kept as a version of the file `name` that was never written there (a draft left unsaved)."""
    import tempfile

    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / name
        path.write_text(text, encoding="utf-8")
        return keep(records, kind, owner, path, how, source, draft=True)


def read(version: Version) -> str:
    """A kept version's text. Raises OSError."""
    return version.copy.read_text(encoding="utf-8")


__all__ = ["ABOUT", "FIRST", "BY_HAND", "Scrub", "Version", "versions", "keep", "keep_current", "seen", "keep_text",
           "read"]
