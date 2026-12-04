# Huragok

The Engineer for your [Project Reclaimer](https://projectreclaimer.dev) servers:
one window that runs them. Every server is a folder under `SERVERS/`; the window
shows them all, starts them, keeps them up, and gives you single-key control. It:

- **runs your servers and keeps them up** (the Superintendent): starts them when
  it opens, restarts one that crashed (backing off, and giving up rather than
  thrashing), warns players before any planned restart or stop, and restarts a
  struggling one after the game instead of mid-game;
- **acts on words on your list** (Vergil's automod): each strike in chat is the
  next step on that word's line, mutes (1 day, then 3…), then kicks (out 1 hour,
  then 1 day…), then a ban, as you set it. Mutes last through restarts. A name
  with a listed word, or a name a moderator banned, is kicked as it joins until
  it changes;
- **gives in-game commands to the people you pick** (Vergil): the server's
  console-only commands (mute, map, votes, say…) and its own, each for `everyone`,
  `member`, `probationary-moderator`, `moderator`, `admin` or `faculty`, by player ID, and
  keeps everyone you list safe from votes to kick. One role each, moved a step at a time in game
  (`!promote`, `!demote`), and a ban takes it away;
- **records everything** (Vergil): every player seen (names, visits) and every
  warn, mute, kick and ban, with who did it and why;
- **reads each server's own files and warns** (Huragok): what each server plays,
  from its own `dedicated.toml` and playlists, with every game's map, game mode and
  mod looked up and what will probably fail said with why; a new server made with
  the program's own `dedicated init`; game files and SteamCMD lines put in place
  when you ask;
- **manages them while they run:** a console with the server's events and your name
  on what you do, each server's settings shown with the warnings about them, bans
  and admins, and a **relay** so moderators elsewhere use the official RCON client
  through Huragok, each with their own password and role;
- **keeps them current** (Huragok): the servers install their own Project Reclaimer
  releases and Workshop updates; Huragok restarts each after its game when that
  helps (a release is out, a mod update waits on a map in use), tells players first,
  and warns when an update didn't happen;
- **runs a Discord bot, if you want one** (your own, off until you set it up:
  [docs/discord.md](docs/discord.md)): cards with buttons for what happens on the servers,
  a status board, every in-game command as a slash command, a typed console, alerts, and
  reports, appeals and a private way to reach the staff.

**Closing the window never stops the servers.** They keep running, unsupervised;
open the window again and it picks them straight back up. If Huragok itself stops
unexpectedly, its launcher starts it again within seconds, and it picks the servers
up the same way. Huragok is run on Windows 11. A Mac (Apple Silicon) and Linux work
too, each with Project Reclaimer's own program for it (0.10 on), but they're
experimental: the tests run on both on every change, not yet with real servers end
to end. It never patches the server: it uses what the server offers (its remote
console, its files and its `dedicated` command). It never changes what a server
plays or how it runs: you edit a server's files, and Huragok reads them and warns.
It writes into them only for moderation, for the stats relay while `[stats] relay`
is on, and for what you ask (a quick action, a copy, a repair), each shown before
it's written.

> **Status: 0.7.0-beta.3, on its way to 1.0.** Tested against Project Reclaimer **v0.10.8** (warnings checked up to v0.10.9) on
> Windows 11; macOS and Linux are experimental. Up to 0.2.1 this was
> called Reclaimer Supervisor: see [Coming from Reclaimer Supervisor 0.2.1](#coming-from-reclaimer-supervisor-021).

```text
 HURAGOK 0.7.0   (supervising)   the Engineer for Project Reclaimer servers
 [o_O] SUPERINTENDENT · PLEASE REMAIN CALM! · Slayer restart in 2m 10s
 Sat 18 Oct 2026  21:04:12      C:\reclaimer
 SUPT backend process · servers in SERVERS/ · watchdog (act) · eventlog
 VRGL commands · automod (dry run) · consoles: Alice (Big Team Battle)  |  HRGK discord · server program 0.9.20
 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────
  #  SERVER          PORT   AUTO STATUS                               PLAYERS            GAME
  1  Big Team Battle 49176  yes  RUNNING  up 5h 12m                   14/16 Alice, B...  playing Valhalla Slayer
       daily restart 04:00 (in 6h 55m)  |  RCON 1 ms  |  status 3 s old
  2  Slayer          49177  yes  RESTART IN 2m 10s                    6/16 Cy, Dee, …    finished: Guardian Slayer
       restart reason: new map pack   [K] cancels it
  3  Test            49178  no   stopped
 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────
  SUPERINTENDENT  [S] Start  [X] Stop  [R] Restart  [K] Cancel  [T] Autostart  [L] Log  [V] View a server
  VERGIL          [P] Players  [M] Message  [A] Console  [B] Bans & admins
  HURAGOK         [N] New server  [G] What it plays  [I] SteamCMD  [D] Settings  [J] Discord  [C] Check
                  [O] Open  [U] Updates  [W] Start at boot: ON  [H] Help  [Q] Quit
 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────
  RECENT EVENTS  ·  SUPT Superintendent  VRGL Vergil  HRGK Huragok  ·  logs/huragok.log has them all
  21:01:22 SUPT INFO    [Slayer] restart requested: new map pack
  21:03:52 VRGL INFO    [Big Team Battle] Bo: slurs strike 1 of 3 → kick 1h (dry run)
```

## Who's who
Huragok is named for the Engineer in Halo 3: ODST. During the Battle of Mombasa a
Huragok called [Quick to Adjust](https://www.halopedia.org/Quick_to_Adjust)
reached the data centre beneath New Mombasa, repaired the city's badly damaged AI,
[the Superintendent](https://www.halopedia.org/Superintendent), and took in most
of its data, the subroutine [Vergil](https://www.halopedia.org/Vergil) included.
The ODSTs escorted it out of the city while it shielded them. Huragok can't leave
a broken machine alone; this one runs your servers, and the two minds it carried
are its parts:

| Tag | Part | In New Mombasa | Here |
| --- | --- | --- | --- |
| `HRGK` | **Huragok** (violet) | the Engineer, Quick to Adjust | the program itself, and what it reads and mends: new servers, what each server plays and its file health, game files, the Workshop and SteamCMD, settings files, checks, updates, the window, the Discord bot |
| `SUPT` | **the Superintendent** (amber) | the city's AI, running its signs, traffic and trains | keeps the servers running: starts, stops, restarts, countdowns, crash backoff and FAULTED, the daily restart, the keepalive, the watchdog, the event log |
| `VRGL` | **Vergil** (sky blue) | the subroutine Dr. Endesha wrote to watch over his daughter Sadie through the city's cameras | watches over the players: automod, in-game commands and who may use them, warns, mutes, kicks and bans, the bans and admins screen, the console relay for moderators, the record of every player |

The four-letter tags follow the Rookie's HUD, which labelled the Engineer "VRGL":
the window puts the tag of the part that spoke on every event line, and its keys
and screens are grouped and titled by part. The Superintendent spoke to New Mombasa through its
signs and speakers, and Vergil answered the Rookie through them; here every line
Huragok sends players is one of those phrases, word for word, behind its face as its
cameras showed it (`[>_<]` angry, `[^_^]` happy…), then what happened and why in plain
words: `PLEASE REMAIN CALM!` before a restart, `KEEP IT CLEAN!` for a
mute, `CRIME DOESN'T PAY!` (Vergil's, as the corrupt officer dies in the Data Hive) for
a removal or a ban, and `YOUR TAX DOLLARS AT WORK!` to everyone once Vergil has
acted. They come from the game and Bungie's
["KEEP IT CLEAN"](https://www.halopedia.org/Superintendent_(Viral_Campaign))
campaign; `intervalmessages.txt` lists some for messages of your own. Its face on the
dashboard shows how the servers are doing.

The names change nothing you set: `settings.toml` keeps every section and key it
had (`[watchdog]`, `[automod]`, `[relay]`…).

## Set up
You need Python 3.11 or newer ([python.org](https://www.python.org/downloads/);
on Windows tick "Add python.exe to PATH", or run `winget install -e --id Python.Python.3.12`;
macOS: python.org's installer, or `brew install python@3.13`, as macOS's own `python3` is
older; Debian/Ubuntu: `sudo apt install python3 python3-venv`). On macOS and Linux the
server program is Project Reclaimer's own for that system (`project-reclaimer`, from its
`-macos-aarch64.zip` or `-linux-*.tar.gz`); only 0.9's `.exe` needs `wine`, on Linux.

**On a Mac:** Project Reclaimer needs Apple Silicon and macOS 11 or newer. macOS blocks
a server program downloaded in a browser until you clear it once:
`xattr -dr com.apple.quarantine <the unzipped folder>`. Halo 3's files come from a PC
with MCC (Steam doesn't install MCC on a Mac): copy its folder over, or let **I**
download them with SteamCMD (which needs Rosetta 2:
`softwareupdate --install-rosetta --agree-to-license`). Huragok keeps the Mac awake while
it runs; for servers left running with Huragok closed, and after a power cut, set
System Settings > Energy to keep it awake and start it again, and turn on automatic
login (Users & Groups) so **W** brings Huragok back.
`check`, the window and a failed start name what stops the server program on a Mac (the
quarantine, a program not marked as one, the Linux program by mistake), and `./start.sh report`
gathers everything to send when something goes wrong.

1. Download `huragok-<version>.zip` from the newest 0.7 release on the
   [releases page](https://github.com/LittleGroove/Project-Reclaimer-Huragok/releases)
   (0.8.0 and later are the Rust Huragok, a program of its own: see "Moving to the Rust
   Huragok" below) and unzip it where you want your servers to live. The `huragok` folder it holds
   (rename it as you like) is the **root**:
   ```text
   C:\reclaimer\                  the root: Huragok
     start.cmd  start.sh          ← how your servers start from now on
     settings.toml  commands.toml  automod.txt  names.txt  intervalmessages.txt
                                  ↑ yours, written on the first start
     SERVERS\                     one folder per server
       Big Team Battle\           what `dedicated init` makes: dedicated.toml,
       Slayer\                    project-reclaimer.exe, game\, data\, bans.json…
     engine\  docs\  records\  logs\
   ```
2. **Put each server's folder in `SERVERS\`.** A server folder is what the
   server's own `dedicated init` makes (see the
   [hosting guide](https://projectreclaimer.dev/host)): run
   `project-reclaimer.exe dedicated init "SERVERS\Slayer" --from <your MCC folder>`
   once per server, or move the folder you already have (once Huragok runs, **N** in
   the window makes one the same way). Each folder's
   `dedicated.toml` usually holds one `[[server]]`; two folders must not use the
   same server name or port. Switch RCON on in each: set `[rcon] password` (without
   it a server is still kept on, but Huragok can't tell its players anything or
   moderate it).
3. **Start it** (Windows: double-click `start.cmd`; Linux: `./start.sh`). The first
   time, it installs what it needs (into `engine\.venv`), writes six files for you,
   and stops with the window held open to read them
   (Windows may first warn that the publisher couldn't be verified, because the
   file came from the internet: choose **Run**):

   | File | What it's for |
   | --- | --- |
   | `settings.toml` | How it runs, grouped by part: the Superintendent's restarts, warnings and watchdog; Vergil's automod and relay; Huragok's updates and setup; then how it starts the servers |
   | `commands.toml` | Who's who among your players, and which in-game commands each role can use |
   | `automod.txt` | automod's word list |
   | `names.txt` | the banned names |
   | `intervalmessages.txt` | interval messages every server says (a Discord link, the rules); each server folder has one of its own |
   | `discord.toml` | the Discord bot: every setting, each with its note, and all of it off until you set it up (J in the window; [docs/discord.md](docs/discord.md)) |

4. **Make yourself faculty:** put your player ID under `[faculty]` in `commands.toml`
   (in game: Settings > Online services > Your player ID). Add your moderators
   under `[moderator]`, and regulars no vote should kick under `[member]`. Look
   over `settings.toml`; it explains every setting. Write a Windows path there in
   'single quotes' (`'D:\SteamLibrary\steamapps\common\Halo The Master Chief Collection'`)
   or with forward slashes: inside "double quotes" a backslash starts an escape. A
   setting it doesn't know (a misspelling, or a line under the wrong `[heading]`) is
   named when Huragok starts and by `check`, with what it was likely meant to be.
5. **Stop your servers the way you ran them before** (and remove whatever
   started them, such as a startup task), then **start Huragok again.**
   The window opens and starts every server.

Check everything without starting anything: `start.cmd check` (Linux: `./start.sh check`).

Something wrong you can't work out? `start.cmd report` (Linux and macOS: `./start.sh report`) writes one zip next
to settings.toml with Huragok's logs, each server's console, what `check` says and what this computer is; send it
to whoever is helping. Passwords, tokens and keys are taken out of the settings in it, and discord.toml is never in it.

A Discord bot is yours to add whenever you like, and stays off until you do: [docs/discord.md](docs/discord.md).

## The window
The dashboard redraws every second. Its first line says which version runs and
whether this is the supervising window; the second is the Superintendent's face,
one of its notices and what's going on, in plain words. Under the time and the
folder, each part says what it's running, after its tag (`SUPT`, `VRGL`, `HRGK`).
Then each server's state,
players and game, with a line of detail; the keys, grouped by the part that
answers them; and the latest events, each with the tag of the part that spoke.
Everything a server needs (crash restarts, countdowns, automod, commands) keeps
running while you use a key, and while the window itself is paused (text selected
with Edit > Mark): only the drawing waits. **Ctrl+C** in the window asks first,
like **Q**: it never ends the servers' care by itself.

The face shows the worst thing going on:

| Face | Notice | When |
| --- | --- | --- |
| `[>_<]` angry | METROPOLITAN EMERGENCY! | a server is FAULTED, or its folder has a mistake (CONFIG ERROR) |
| `[;_;]` sad | PARDON OUR DUST! | a server crashed and waits to start again |
| `[o_O]` confused | PLEASE REMAIN CALM! | a countdown, a stop or a restart is under way |
| `[o_o]` neutral | DETOUR! PROCEED WITH CAUTION! | a server is starting |
| `[^_^]` happy | KEEP IT CLEAN! | servers up, with players on |
| `[-_-]` bored | YOUR TAX DOLLARS AT WORK! | servers up, nobody on |
| `[-.-]` sleeping | | every server is stopped |
| `[o_O]` confused | PARDON OUR DUST! | no servers yet |
| `[   ]` off | | in a second window: the supervising window has stopped answering |

Every screen is laid out the same way: a title naming the part whose screen it is
(`SUPERINTENDENT › RESTART`, `VERGIL › BANS, ADMINS AND THE VPN BLOCK`), headings
that show where you are as a path (`Server 1 › What it plays › Playlists`),
numbered lists, and a block of `[key]` options with the way back beneath it. Log
lines and server events that arrive while a question waits are held, shown
together once they stop, and the question is asked again beneath them: a question
on the screen is always still waiting for you.

| Key | Does |
| --- | --- |
| | **The Superintendent** |
| **S / X / R** | start / stop / restart: pick servers by number (`1,2`) or `A` for all. With players on, it asks: **warn them first** (a countdown with chat warnings at 5, 3, 1 minute and 30 seconds) or **right now**. A restart asks for the reason players read. |
| **K** | cancel a countdown; players are told |
| **T** | toggle whether a server starts with Huragok (written to `settings.toml`) |
| **L** | open a separate window following a server's console output, or Huragok's log |
| **V** | a server's **status card**: everything the Superintendent keeps an eye on (running, joining, what it plays, its program version, its mods, health and the last day's restarts, safety, settings, schedule, problems), with keys to its settings, game content, a restart and its console. See [docs/managing.md](docs/managing.md) |
| | **Vergil** |
| **P** | who's on each server |
| **M** | a `[Server]` chat line to a server's players, or all |
| **A** | the console: type RCON commands (`players`, `mute Bravo 30m`, `map Guardian`…) through Huragok's own connection, so no moderator's spot is used; the server's events scroll in as they happen, and your name goes on what you do ("kicked by Alice"). See [docs/managing.md](docs/managing.md) |
| **B** | bans, admins and the VPN block: the lists, unban, ban someone offline, pardon a kick, add or remove an admin, let a player through the VPN block |
| | **Huragok** |
| **N** | a **new server**: a folder in `SERVERS/` made with the server program's own `dedicated init` and nothing more, then three quick actions, each shown line by line before it's written: one server only (`init` makes two), free ports (`init`'s are usually taken) and the console. **G** then shows what it still needs. See [docs/setup.md](docs/setup.md#a-new-server-n-in-the-window-or-new) |
| **G** | **what one server plays, and its file health**: what its own file sets (a playlist, playlists by lobby size, a game), what's on now and next, and every warning about its playlists, game modes, layouts and mods, refused first. **1** Playlists (each as the server reads it, its history and put back, what players pick, a copy to other servers checked by their own program first), **2** Game modes, **3** Maps and layouts (on Project Reclaimer 0.10 every game's), **4** Mods (what the server last said about each Workshop item, and whether each mod is good to go), **5** Check it (its own `dedicated check`), **6** Import from MCC (its matchmaking map and game variants: MLG, Hardcore, Infection…); **F** its folder, **E** its `dedicated.toml`, **X** dismisses a warning until its file changes. Nothing here changes what it plays: playlists and custom games are made by hand, and what a server plays is set in its `dedicated.toml`. See [docs/setup.md](docs/setup.md#what-a-server-plays-g-in-the-window) |
| **I** | SteamCMD: find or install it, sign your Steam account in once (it must own MCC; anonymous can't fetch MCC's items), and write its lines into one server's `dedicated.toml` when you ask (**L**); **every game's files**: Halo 3's, the campaign missions and ODST's, copied from MCC on this PC or downloaded with SteamCMD, and on Project Reclaimer 0.10 Reach's (and its campaign), Combat Evolved's and Halo 2's, copied from MCC; and **R** repairs a server's folder: what it lacks, listed first, and put right only when you say yes. See [docs/setup.md](docs/setup.md#steamcmd-i-in-the-window) |
| **D** | **settings, a step at a time**, with no file format to know. Huragok's own files come first: **S** `settings.toml` in groups (restarts, the watchdog, Vergil, updates, new servers…, and the moderators' console logins), each change checked the way Huragok reads the file as it starts, so one that would stop it starting is never written; **C** `commands.toml`: faculty, moderators and members picked from the players seen lately, which role may use each in-game command, which are off; **A** `automod.txt`: Vergil's rules, the words then what each strike does (ready-made ladders, or your own a question at a time), shown as players will meet them, with a line of chat to try; **N** `names.txt`: banned names added and taken off, with a name to try; **I** `intervalmessages.txt`: the interval messages every server says, added and taken off. Then every server: its `dedicated.toml` shown read-only, in groups, each setting with what it does and the warnings about it, and the variables that override the file (**O** opens it in your editor); **H** Huragok's own settings for it, changed there (autostart, its daily restart, priority, restarts for mod updates, Vergil on this server); **Q** the console for a server without one, shown before it's written; its bans and its own interval messages; and, only when you ask, renaming it (**N**) and a content folder of its own (**C**). See [docs/managing.md](docs/managing.md#settings-d) |
| **J** | the **Discord bot**, a step at a time: webhook only or your own bot and its token, Discord roles onto Huragok's ranks, channels, features, every message, tickets, the typed console, reports, appeals and Contact staff, a check and a test post. `/huragok setup` in Discord does the same. How to make the bot: [docs/discord.md](docs/discord.md) |
| **C** | a server's own `dedicated check`: game files, settings, playlists, maps, ports |
| **O** | **open**: the root folder first, then `settings.toml`, `commands.toml`, `automod.txt`, `names.txt`, `intervalmessages.txt`, or any server's folder, `dedicated.toml`, playlists, ban list and saved game types in your editor: that's how a server is changed (the server applies most edits by itself; the result shows in the events) |
| **U** | four things: **Huragok** itself (servers keep running), the **server program** (each server's version and `auto_update`, the newest release and the warnings; nothing is installed here: each server installs its own releases, and Huragok restarts each self-updating one after its game once a release is out), **Workshop mods** (each item's version and what each server is doing about it; **R** restarts a server whose update waits on its map) and **clean up** (what updates and mods leave behind). See [docs/managing.md](docs/managing.md#updates-u) |
| **W** | start at boot: Windows puts a small file in the Startup folder; Linux a systemd user unit; macOS a LaunchAgent |
| **H / Q** | help: who's who, every key by part, what the colours mean; close the window. **The servers keep running**, but unsupervised |

The colours follow an ODST's VISR: green is friendly (running, healthy, done), red
hostile (crashed, FAULTED, errors), yellow means look here (a warning), cyan is a
server starting and players joining, leaving, chatting and being moderated,
magenta is restarts and countdowns.

Add a server folder to `SERVERS/` while the window is open and it appears within
seconds; remove a folder once its server is stopped and it disappears.

**Opening the window while one is already open** shows the same dashboard and
hands its keys to the first window, the supervising one. When the first window
closes, the second takes over. From another terminal, without the window:

```text
start.cmd status                      what each server is doing
start.cmd stop [server…] [--now]      stop servers (none named: all, then Huragok itself)
start.cmd restart [server…] [--now] [--after-game] [--reason "…"]
                                      none named: every server that's running
start.cmd watch <server|huragok>      follow a server's console output, or Huragok's log
start.cmd say <server|all> <text>     a [Server] chat line
start.cmd rcon [-s server] <command>  one console command
start.cmd check                       check the settings, servers and commands
start.cmd report                      one zip of the logs, what check says and this computer's facts, to send for help
start.cmd new <name> [--all]          a new server folder: the program's own init, then its quick actions (docs/setup.md)
start.cmd repair [server…] [--yes]    what a server's folder lacks, shown, then put right when you say yes
start.cmd content | playlist | variant | workshop | dedicated …   what a server plays (docs/setup.md)
start.cmd steam [status|install|login <account>|files|lines <server>|path]   SteamCMD, game files, a server's SteamCMD lines
start.cmd close                       close Huragok; the servers keep running (Q in the window)
start.cmd update                      update Huragok
start.cmd update --program            the newest Project Reclaimer release and each server's version (docs/managing.md)
start.cmd start --no-menu             run with no window: a plain log, with typed commands (a task at boot)
```
(Linux: `./start.sh …`.) A server is named by its name (in quotes when it has
spaces: `"Big Team Battle"`), its folder's file name (`big-team-battle`) or its
number on the dashboard (`2` or `#2`). They talk to the running window when there
is one, and work without it where they can: `stop` finds and stops the servers a
closed window left running (only those Huragok started), and names any it couldn't
stop. `restart` needs
Huragok running, since the Superintendent brings the server back; with no server
named it restarts the ones that are up and leaves stopped ones as they are. While
Huragok runs, `status` shows the Superintendent's face above the table; with
nothing running it says so and exits with 5, so a script can tell. Each command
waits as long as its work takes (an update up to 15 minutes); when the answer is
late it says so ("It may still be doing it") rather than calling it a failure.
`start.cmd --help` lists them grouped by part, like the window's keys:
the Superintendent's (`status`, `stop`, `restart`, `watch`), Vergil's (`say`,
`rcon`), Huragok's (`check`, `report`, `new`, `repair`, `content`, `playlist`, `variant`,
`workshop`, `steam`, `dedicated`, `init`) and the program's (`start`, `close`,
`update`), with the exit codes: 0 done, 1 it didn't work, 2 a settings problem or
a name it doesn't know, 3 the first start wrote the files, 4 `start` found Huragok
already running, 5 `status` found nothing running. What they print is coloured in
a console and plain into a file or a pipe (`NO_COLOR` turns the colours off).

### How the Superintendent keeps servers up
Each server has a small state machine, looked at every second, so nothing waits
on anything else:

- **Starting:** a server is up once its RCON answers. One that never answers
  within `ready_seconds` is a failed start. Before a start, Huragok looks at what
  the server's folder lacks (its game files, a ban list, a content folder or a
  SteamCMD that isn't on this PC) and warns, naming the fix; it puts nothing right
  by itself (I → R or `start.cmd repair` does, when you ask: see
  [docs/setup.md](docs/setup.md#a-server-folder-from-somewhere-else)). A server
  without its game files shows **WAITING** and why until they're there, and that
  never counts as a failed start.
- **Crashes:** a server that dies is started again after `backoff_seconds` (5 s,
  then 10, 30, 60, 300). Dying within `good_run_seconds` of starting counts as a
  failed start; `max_failures` (5) of those in a row mean **FAULTED**: the
  window says so, `logs/faulted-<server>.txt` holds the reason and the last
  console lines. Restarts that do their job (an update, the watchdog) aren't
  limited: many in an hour are only said in the log. FAULTED is a pause, not the end: the
  Superintendent tries once more after 30 minutes, then every hour
  (`faulted_retry_minutes`), until a run lasts; the server's line shows when.
  **S** starts it at once.
- **Countdowns:** chat warnings at `warn_seconds` before a planned stop or
  restart; skipped when nobody is on, and ended early once everyone has left.
- **Daily restart:** `daily_restart = "04:00"` under `[restarts]` for every server,
  or in a server's own `[[server]]` block for that one (`daily_restart = ""` there:
  no daily restart for it), once a day within half an hour of that time, after
  `min_uptime_seconds`. A time inside the hour the clocks skip in spring still
  happens; countdowns and backoff don't jump when the clock is changed.
- **Hangs:** `status.json` not rewritten and RCON silent for `[keepalive]
  hang_seconds` (3 minutes) means a restart right away.
- **The watchdog's cases:** each minute it looks for the cases below, and each has
  its own line in `[watchdog]`: `"actnow"` restarts right away (30 s of warning
  when players can be warned; the log says `METROPOLITAN EMERGENCY! Restarting it
  now: …`), `"act"` at the end of the game (right away when no game is on or
  nobody is playing), `"watch"` only logs it and shows it. `mode = "watch"` makes
  them all watch. The dashboard's line under the server says what it saw
  (`watchdog: degraded (slow in 3 of the last 5 minutes (longest frame 412 ms))`).

  | Case | What it is | Default | Its numbers |
  | --- | --- | --- | --- |
  | `dead` | every player dropped at once ("Host roster lost 112 of 112"), and nobody can join again | actnow | `drop_players`, `drop_share`, `drop_left` |
  | `no_joins` | different players keep trying to join and none gets in, while there's room: a player counts as in once they're still on 2 minutes after connecting. Each player counts once, and a game only looking at the server's mods (0.10's "a visit") isn't trying | actnow | `no_joins_connections` (different players) in `no_joins_minutes` |
  | `stuck` | on the scoreboard after a game, players waiting (judged only while Huragok's console is connected) | actnow | `stuck_minutes` (3) |
  | `slow` | the server falling behind (its log's "under 54 frames a second") for a good share of several minutes | watch | `slow_share`, `slow_minutes`, `slow_window_minutes` |
  | `very_slow` | falling behind nearly all the time, minutes on end | watch | `very_slow_share`, `very_slow_minutes` |
  | `memory` | the server program using more than `memory_mb` | act | `memory_mb` (0: off) |

  Slow frames don't restart by default: a full server is slow anyway, and on a
  real 128-player server's log restarting for them would have restarted it
  mid-game hundreds of times. The same logs, replayed, had `dead` and `no_joins`
  restart it only while it really was dead. Only the server's own lines count:
  a chat line, a kick reason or a ban reason that quotes "Host roster lost…" is
  never taken for one.
- **Huragok itself:** `start.cmd` (or `start.sh`, or a task at boot) runs Huragok
  in a process of its own and starts it again if it stops unexpectedly: after 5,
  15, 30 and 60 seconds, then every 5 minutes for as long as it takes. The window
  and the log say so (`Huragok stopped unexpectedly (exit code 1); starting it
  again in 5 s.`), the servers are left as they are, and the new Huragok picks
  them up. A new version that won't start is taken back out and the one before
  it started instead.
- **A folder that can't be read:** a `dedicated.toml` with a mistake in it, or two
  folders with the same server name (or names that only differ in punctuation,
  like "LG Slayer" and "LG-Slayer", which would share their records and logs),
  leave out that one folder; every other server runs as usual, and the window and
  `check` say what to fix.
- **What survives closing the window:** whether each server is wanted running,
  its failure count, and which process is its (`records/`). Opening the window
  again adopts what's running without touching it. A stop that couldn't end a
  server's process says so on its line (`! couldn't stop it: …`) instead of
  calling it stopped.

What players read in chat when the Superintendent acts:

| When | They read |
| --- | --- |
| a countdown | `[o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: daily restart.` (`Server shutting down in …` for a stop) |
| the moment it happens | `[-.-] PARDON OUR DUST! Server is restarting now: join again in a minute or two.` (`… shutting down now.`) |
| a restart planned for after the game | `[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after this game: <reason>.` |
| a countdown cancelled (K) | `[^_^] The server restart has been cancelled. Keep it clean!` |

The name it acts under is `name` at the top of `settings.toml` (`"Superintendent"`
when the first start writes it).

### How it runs your servers
`settings.toml` picks one `backend`; the first start chooses it from what's in your server folders:

| Backend | For | |
| --- | --- | --- |
| `process` | Windows, macOS and Linux | The Superintendent runs one `dedicated` per server from its folder: `project-reclaimer.exe` on Windows, the system's own `project-reclaimer` on macOS and Linux (0.9's `.exe` through `wine` on Linux), or whatever `[process] command` says. The default. |
| `docker` | Linux, the official Docker setup | The Superintendent runs `docker compose` for each server's container. Chosen when `compose.yaml` is there. |
| `command` | systemd or your own scripts, anywhere | Your start, stop and restart commands. |
| `attach` | Anything else | Something else starts the servers; Huragok watches and moderates but can't restart them. |

### Starting it at boot
Press **W** in the window. Windows: a file in the Startup folder (`Huragok.cmd`)
opens the window at login and starts every autostart server. Linux: a systemd
user unit (`huragok.service`) runs `start.sh start --no-menu` (no window; open the
dashboard from another terminal with `./start.sh`). macOS: a LaunchAgent
(`~/Library/LaunchAgents/io.github.littlegroove.huragok.plist`) does the same at
login, starts Huragok again after a crash, and leaves the servers running when it
stops. Either way,
`start.cmd start --no-menu` (or a Task Scheduler task / systemd unit running it)
is the way to run it with no window at all: a plain log, each line tagged with the
part that spoke, with typed commands. The Startup folder runs at **login**, not at
boot: after a restart nobody logs in to (Windows Update's, say), no server starts.
A Task Scheduler task that runs `start.cmd start --no-menu` "at startup" is the
way to cover that (W doesn't make one); open the window later from `start.cmd` to
watch it (it shows the same dashboard and hands its keys to the running Huragok).
The servers Huragok starts leave the task's job where Windows allows it, so ending
the task doesn't take them down.

## Who can do what
Vergil looks after the in-game commands. Players type them in game chat, like
`!mute Bravo 30m spam`. `commands.toml` lists, for each role, its players and its
commands; every role can also use the commands of the roles before it:

| Role | Who | Starts with |
| --- | --- | --- |
| `everyone` | every player | `!help` `!strikes` `!respawn` `!calladmin` `!report` `!mods` `!stats` `!season`, and `!link` with the Discord bot |
| `member` | the player IDs you list | `!side` `!togglesides` (with the Discord bot's `[sides]` on); no vote can kick them |
| `moderator` | the player IDs you list | `!players` `!whois` `!said` `!warn` `!mute` `!unmute` `!mutes` `!kick` `!kicks` `!pardon` `!novote` `!allowvote` `!novotes` `!strike` `!rules` `!bannames` `!promote` `!demote` `!roles` `!health` |
| `admin` | the server's own admins (`admins` in `dedicated.toml`, or `!admin add` in game) | `!ban` `!unban` `!bans` `!say` `!map` `!mode` `!load` `!nextmap` `!endgame` `!endround` `!shuffle` `!team` `!teamcount` `!maxping` `!startvote` `!cancelvote` `!passvote` `!servername` `!restartserver` `!toggleglobal` `!toggleteam` `!toggleproxy` `!togglevoice` `!banword` `!unbanword` `!changebanword` `!banname` `!unbanname` `!pardonplayer` |
| `faculty` | the player IDs you list (you), and whoever claimed the Discord bot once they `!link` | `!admin` `!reload` `!newseason` `!endseason` |

A name with spaces needs no quotes, and when a name is more than one player's,
nobody is acted on: you get each of them with their team, time on and the start of
their player ID, numbered `#4` (on this server) or `@1` (not on), and type that.
`!bans`, `!kicks` and `!mutes` number their entries the same way (`!unban @2`).

Move a command to another role's list to change who can use it, or put it in
`[off]` to switch it off. Edits apply within seconds. Roles follow the player ID, never the
name: anyone can use any name. Nobody can act on someone of their own role or
above. **No vote can kick a member, moderator, admin or faculty:** Vergil puts
everyone you list on each server's vote-kick immune list, so the server refuses a
vote to kick them as it's called, and Vergil tells the caller why. See
[docs/commands.md](docs/commands.md).

## automod
Vergil's word list is `automod.txt`: one line per rule, with the words and what
each strike leads to: mutes, then kicks, then a ban.

```text
# words              | mutes          | kicks        | ban | name
badword, otherword   | 1d, 7d         | 2, 1h        | 3   | slurs
rudeword             | 1d, 3d, 7d     |              |     | rude
worstword            |                |              | 0   | threats
kickword             |                | 0
askword
```
The first `slurs` strike mutes a player for a day, the second for a week, the third
keeps them out for an hour, and the fourth is a ban. `rude` mutes from the first
strike (a day, then 3 days, then a week each time) and never kicks or bans; `threats` bans
at once; `kickword` is a plain kick every time; `askword`, with nothing after it, only
reports: a ticket for the staff on Discord, and nothing in game. A muted player stays in the game,
but nobody hears their voice or reads their chat; Vergil mutes them again as they
join, so a mute lasts through restarts and on every server. Digits for letters,
spacing, repeated and lookalike letters are caught for you, while a number stays a
number ("455 kills" is not a three-letter word). The player reads why, and the
server names Vergil as the one who acted:

> [o_O] KEEP IT CLEAN! That isn't allowed here (rude, strike 1): muted for 1 day. Next time: muted for 3 days.

A removal or a ban reads `CRIME DOESN'T PAY!` instead, and everyone on the server reads
`[^_^] YOUR TAX DOLLARS AT WORK! Vergil caught Bravo (rude, strike 1).`

Moderators use `!strike <player> <rule>` for what's said in **voice**, which the
server can't show anyone. Admins change the list from the game: `!banword word |
1d 7d | 2, 1h 1d | 5 | slurs` adds a line (or `!banword word | slurs` adds to one),
`!unbanword word` takes one off. **Names** are kicked, never struck: a name with a
listed word in it (anywhere in it, so DasHitler with `hitler` listed, or as a word of
its own: `name_match`), or one in `names.txt`, is kicked each time it joins until the
player changes it. `!strike <player> name` adds a player's name to `names.txt`. The first
start writes `dry_run = true` under `[automod]`, so automod starts in dry run,
logging what it would do. See [docs/automod.md](docs/automod.md).

## Interval messages
A Discord link, the rules, anything you want every player to read now and then:
one message per line in `intervalmessages.txt`, how often, then the message.

```text
30m | Join us on Discord: discord.gg/yourserver
1h  | Be nice: no slurs, no cheating. Vergil is listening.
```

The one in Huragok's folder is said on every server; the one in each server's folder
only there (a server says both). Each message is said to everyone on the server,
again and again after its own time (once a minute at most); messages with the same
time take turns, and they're only said while someone's on. Edits apply within a few
seconds. **D → I** adds and takes them off without the file (a server's page has its
own **I**), and `check` lists them. See
[docs/managing.md](docs/managing.md#interval-messages-i).

## The folder
```text
reclaimer/                the root
  start.cmd, start.sh     open the window (and run the other commands)
  settings.toml           \
  commands.toml            | yours: written on the first start; an update brings them up to date
  automod.txt              | and never takes away what you wrote (see Updating)
  names.txt               |
  intervalmessages.txt    |  (each server folder has its own too)
  discord.toml            /  the Discord bot, off until you set it up. It can hold the bot's token: keep it to yourself
  SERVERS/                one folder per server (yours); a folder starting with . or _ is ignored
  game/                   every game's files, once I or repair gets them here, shared by the
                          servers whose dedicated.toml points at it
  records/                its database (huragok.sqlite3: players seen, every action, Vergil's
                          strikes and mutes), the lock (huragok.pid), what it remembers about
                          each server, running-servers.json, requests from outside, the copies
                          an update replaced (previous-<version>/; previous-program/ from
                          before 0.7.0), the versions of a server's files it replaced when
                          you asked (playlists/, settings/), and the
                          bot's own (discord-*.json)
  logs/                   huragok.log, each server's console output, faulted-<server>.txt,
                          window.log (every screen as it was shown, asked and answered),
                          launcher.log (only when settings.toml couldn't be read), and
                          temp-discord/, a record for the version that brings players' stats
                          (nothing private in it; kept 30 days)
  engine/                 the program. Don't edit it: updates replace it
  docs/
```
Those are the default names; a `settings.toml` that names other paths
(`database`, `log_file`) keeps them. Coming from 0.1, where this folder sat inside
the one server folder? That still works: `server_folder = ".."` in `settings.toml`
names it. Moving the server folder into `SERVERS/` is the layout to grow into.
Packages are gone since 0.7.0: a `PACKAGES/` folder from before is left where it is,
and a new server is the program's own `dedicated init` (N).

## Updating
Huragok looks for a new version on GitHub when it starts and every few hours.
Unless you set it to install them itself (below), it waits for you: the events say
what's new, and the HURAGOK line on the dashboard keeps saying `Huragok <version> is
out (U)` until it's installed.

- **In the window:** press **U**.
- **From anywhere else** (or when it runs at boot with no window): `start.cmd update`
  (Linux: `./start.sh update`). It shows what's new and asks before installing.

Your servers keep running while it updates. Only the program is replaced
(`engine`, the start scripts, `docs`, `README.md`, `LICENSE`); your settings,
commands, word lists, servers and records stay. If the new version needs Python packages
this one didn't, the update downloads them from PyPI as it installs: 0.6.0's are discord.py
and what it brings with it. If that can't be done, the old version's files go back and it says
why, so a PC that can't reach PyPI stays as it was. Then, as the new version starts, it
brings your files up to date itself: a new setting is added to `settings.toml` with
its comment, a setting that does nothing any more is taken out (a value you'd set
yourself stays as a comment saying where it went), a new in-game command is listed in
`commands.toml`, and a `discord.toml` is written if there isn't one, with the bot off. What
you wrote stays as you wrote it, each file is kept as it was in
`records/previous-files/<version>/` (`discord.toml` without its token and webhook addresses), and `check` lists what the next start will bring
up to date. The servers' own folders aren't touched: each server lists, once, what
Huragok had set there before 0.7.0 (X on G dismisses it). You never need to
reinstall or start over. The install is all or nothing:
anything that can't be moved into place (an antivirus scanning the new files, a
console whose current folder is in `engine`) puts every file back as it was. The
replaced files are kept in `records/previous-<version>/` (a backup of the same
version already there is kept too, as `previous-<version>-<date>`), and U's
**clean up** offers the older ones. Huragok then starts on the new version once no
server is part way through a restart (at most 30 minutes later); if the new
version won't start, the one before it is put back and started, and that version
isn't installed again by itself.
To have it install new versions by itself, as soon as it finds them, set
`auto_update = true` under `[updates]` in `settings.toml` (off unless you turn it on;
0.4.1 and earlier called it `install_on_server_restart` and waited for a server to
restart, which a server that keeps failing to start never does: the next start renames
the line and keeps your value).
To try what's coming before it's a full release, set `beta = true` under `[updates]`
(D → Huragok's own → Huragok's updates): Huragok's beta releases are offered too, and a
full release still passes the betas before it. It's off unless you turn it on, so only
full releases are offered; turning it off later keeps the beta you have until a full
release newer than it is out.

**Trying a beta from 0.4.x.** Versions up to 0.4.4 only ever look for full releases, so
the first beta is installed by hand:

1. Close the window (**Q**, or `start.cmd close`): the servers keep running.
2. Delete the `engine` folder (your settings, servers and records aren't in it), unzip
   the beta's `huragok-<version>.zip`, and copy what's in its `huragok` folder into
   Huragok's folder, replacing `start.cmd`, `start.sh`, `docs`, `README.md` and `LICENSE`.
   Unzipped over the old `engine` without deleting it first, Huragok stops and says so.
3. Start it as usual, then set `beta = true` under `[updates]` (D → Huragok's own →
   Huragok's updates) so the next betas are offered. Full releases reach you either way.

### Moving to the Rust Huragok
Huragok 0.8.0 and later is a new program, written in Rust, published on the same
releases page. 0.7.2 is the last release of this one, the Python Huragok, and its
updates never offer or install the Rust one: they look only at 0.7.x releases, even when
Rust's are newer. The switch is yours to make, by hand, when you choose:

1. Update this Huragok to 0.7.2 first (**U**, or `start.cmd update`).
2. Download the Rust Huragok and open it. Its first start finds this Huragok and offers
   to **take over**: it has this one make a last export of its records and close (your
   servers keep running), then looks after the same servers from the same servers
   folder, and turns this one's start at login off. This folder is left as it was.
3. From then on this folder doesn't start (it says why, and how to go back). Going back
   is the Rust Huragok's to do: `huragok takeover --undo` stops it (the servers keep
   running) and starts this one again. `export --undo-final` here won't undo a takeover.

### Coming from Reclaimer Supervisor 0.2.1
0.2.1 can't update itself to this version (the program was renamed), so install
it by hand, over the old one, in the same folder:

1. Close the old window (**Q**, or `start.cmd close`): the servers keep running.
2. Delete the old `engine` folder (your settings, servers and records aren't in it),
   then unzip `huragok-<version>.zip` and copy what's in its `huragok` folder into
   the root, replacing `start.cmd`, `start.sh`, `docs`, `README.md` and `LICENSE`.
3. Start it as usual (`start.cmd`). It sets its Python packages up again, picks
   the running servers up, and names anything in `settings.toml` an older version
   wrote that means something else now (`check` lists them too).

Your `settings.toml` stays as it is, so it keeps the names it was written with:
`logs/supervisor.log`, `records/supervisor.sqlite3`, and for what players read
`name = "Supervisor"` and `[automod] name = "AutoMod"`. Change them there if you
want the new ones. Its `[process] disable_auto_update` does nothing any more (each
server's `auto_update` is the switch: delete the line), and its old `[updates]
repository` is read as the new one. Start at boot is now `Huragok.cmd` (Linux:
`huragok.service`); an old `Reclaimer Supervisor.cmd` (`reclaimer-supervisor.service`)
still counts as on, and **W** replaces it with the new one (or removes it). A Docker
setup mounts `/huragok` now, not `/supervisor`
([docs/docker-compose.example.yaml](docs/docker-compose.example.yaml)).

## Development
The code is in [engine/huragok](engine/huragok), laid out by the three named
parts: `huragok.py` (the program) builds the Superintendent (`superintendent.py`,
with `servers/`: each server's state machine, the backends, the watchdog) and
Vergil (`vergil.py`, with `players/`: the in-game commands, automod, the relay),
and who's who is `lore.py` (the parts' names, tags, colours, notices and faces).
`games/`, `program/`, `content/`, `updates/`, `discordbot/`, `window/` and `commandline/`
hold the rest, with `core/` under them all.
[docs/development.md](docs/development.md) explains how it's put together and how
to add a command or a part; [.github/CONTRIBUTING.md](.github/CONTRIBUTING.md) has the checklist.

```sh
python -m venv .venv
.venv/Scripts/pip install -e "engine[test]"      # Linux: .venv/bin/pip
.venv/Scripts/python -m pytest engine -q > tests.txt 2>&1
```
The tests use a fake server (its RCON, and a stand-in `dedicated` program that the
process backend really starts and stops), so they need no game; the whole suite
takes a good while. CI runs them on Windows and Linux, Python 3.11 to 3.14,
and from the release zip itself. They stay off the network and away from the
ports real servers use, so they're safe to run on a PC that hosts servers;
[docs/development.md](docs/development.md#running-the-tests) says more.

## Planned
- **vote-mute,** for voice abuse (servers can't tell tools who's talking)
- **more of the Discord bot:** linking Discord accounts to players, role sync, stats and
  leaderboards, medals, game chat, minigames, moderating the Discord itself
- a web panel, and a Windows download with Python included

## License
[GNU GPL v3](LICENSE). Not affiliated with the Project Reclaimer developers.
