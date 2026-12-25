# Huragok

Huragok runs your Project Reclaimer dedicated servers and watches over the people who play on them. It's named for
the Engineer of Halo 3: ODST, and works in three parts:

- **the Superintendent** keeps every server up: starts, stops, restarts, countdowns, and a watchdog that notices a
  server in trouble;
- **Vergil** watches over the players: word rules, in-game commands, mutes, kicks, bans, ranks and everyone's record;
- **Huragok** is the program itself: the window, the commands, one database, the Discord bot, stats and its own
  updates.

It runs in the background: closing its window or the terminal never stops it. It never changes what a server plays or
how it runs; you edit your servers' own files, and Huragok reads them and warns.

## What you need

- **A computer to run the servers on:** Windows x64, a Mac with Apple Silicon (macOS 11 or later), or Linux x64.
- **Project Reclaimer servers, 0.10.12 or newer,** each a folder made with Project Reclaimer's own `dedicated init`.
- **No administrator rights,** except once, if you want Huragok to start when the computer does.

## Getting it

Take **one file** from this repository's **Releases** page, the one for your system:

| System | File |
|---|---|
| Windows (x64) | `huragok-<version>-windows-x64.exe` |
| macOS (Apple Silicon) | `huragok-<version>-macos-arm64.zip` (`Huragok.app`, zipped) |
| Linux (x64) | `huragok-<version>-linux-x64.tar.gz` |

`SHA256SUMS.txt` beside them holds each file's checksum. Betas are marked **Pre-release**.

This Huragok's releases are tagged `rust-v<version>` and titled "Huragok <version> (Rust)". The same page holds the
Python version's releases (`v0.7.x`, its newest shown as **Latest**): those are the Python Huragok, a separate
program, and the two never update into each other.

Huragok isn't signed, so your system warns the first time you open it: on Windows click **More info**, then **Run
anyway**; on a Mac, see the guide's [Getting it](docs/guide.md#getting-it) for the steps your macOS version needs.

## The first start

Open the program. The first time, a window asks how Huragok should run:

- **Installed as a program**, recommended for the computer that runs the servers: Huragok copies itself where programs
  go, with a Start menu entry (an app in Applications on a Mac, a desktop entry on Linux), and puts itself on your PATH.
- **Portable: everything in one folder.** Pick a folder, and everything Huragok has lives in it: the program, its data
  and its servers. Nothing goes anywhere else on the computer. Each portable folder is a Huragok of its own, so several
  can run side by side, each with its own servers.

It also asks for your **servers folder** (a folder that already holds servers is used as it is) and whether Huragok
should **start by itself**: at login on Windows, at boot or at login on a Mac and Linux. Then it finds your servers and
starts them.

You can change your mind later, both ways: `huragok install --portable --folder <folder>` makes an installed Huragok
portable, and `huragok install`, run from a portable copy, installs it. Coming from the Python Huragok, the first start
offers to take over from it.

## The guide

**[docs/guide.md](docs/guide.md)** says everything: the window, your servers, ranks and moderation, word rules, event
rules, the Discord bot, stats, warnings, updates, moving over from the Python version, uninstalling, and every command
(`huragok help` lists them too). What changed since the Python version is in [docs/changelog.md](docs/changelog.md),
and how it's built in [docs/technical-reference.html](docs/technical-reference.html).

## Building from source

With [Rust](https://rustup.rs) 1.100.0 or newer (on Linux, also `pkg-config` and the development packages of
fontconfig, Wayland, xkbcommon, X11 and D-Bus):

```
cargo build --release --locked      # target/release/huragok (huragok.exe on Windows)
cargo test --workspace --locked
```

The program built runs as a downloaded one does; for a test install of its own, apart from everything else:
`huragok service --data <folder> --servers <folder>`. How the release files are made and checked is in
[docs/releasing.md](docs/releasing.md).

## Licence and credits

Huragok by the Huragok contributors. Free software under the GNU Affero General Public License, version 3 or any
later version (AGPL-3.0-or-later; its text is in [LICENSE](LICENSE)), with two additional terms (section 7): a modified
version keeps the About section's credits, and says it's modified and by whom. [NOTICE](NOTICE) has the terms, the
credits and what Huragok carries in full. The licence texts and copyright notices of the Rust crates it's built from
are inside the program: `huragok licences` prints them. The Python Huragok keeps its own licence, the GPL.

Many of Huragok's ideas come from ONI RCON by Arche Labs (viik), https://github.com/viik2k/oni-rcon, including
features first built by ibigs, LLC (RifleJock), https://github.com/ibigsnet/oni-rcon. Huragok was written from
scratch; it contains none of their code.

Huragok is an unofficial, fan-made program: not made, endorsed or supported by Microsoft, Halo Studios, or Project
Reclaimer's developers. Halo is a trademark of the Microsoft group of companies. Halo 3: ODST © Microsoft
Corporation. Huragok was created under Microsoft's "Game Content Usage Rules" using assets from Halo 3: ODST, and it
is not endorsed by or affiliated with Microsoft ([the rules](https://www.xbox.com/en-US/developers/rules)).
