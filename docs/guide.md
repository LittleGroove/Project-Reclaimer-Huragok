# Huragok: the host's guide

This guide is for **Huragok 0.8.0**, the first Rust version. It says how to get Huragok, set it up, and use it day
to day. It's written for whoever runs the servers, not for developers. The technical details are in
[technical-reference.html](technical-reference.html), and what changed since the Python version is in
[changelog.md](changelog.md).

## Contents

1. [What Huragok is](#what-huragok-is)
2. [What you need](#what-you-need)
3. [Getting it](#getting-it)
4. [The first start](#the-first-start)
5. [Starting by itself](#starting-by-itself)
6. [Typing commands](#typing-commands)
7. [The window](#the-window)
8. [The console](#the-console)
9. [Your servers](#your-servers)
10. [Ranks](#ranks)
11. [Project Reclaimer's roles](#project-reclaimers-roles)
12. [Word rules](#word-rules)
13. [Mutes, kicks and bans](#mutes-kicks-and-bans)
14. [Findings](#findings)
15. [Team balance](#team-balance)
16. [Event rules](#event-rules)
17. [Voice toggles, interval messages and the rest](#voice-toggles-interval-messages-and-the-rest)
18. [The Discord bot](#the-discord-bot)
19. [Stats](#stats)
20. [Warnings and the self-test](#warnings-and-the-self-test)
21. [Export, import, report and Clean up](#export-import-report-and-clean-up)
22. [Huragok's own settings](#huragoks-own-settings)
23. [Updates](#updates)
24. [Moving over from the Python version](#moving-over-from-the-python-version)
25. [Moving folders and uninstalling](#moving-folders-and-uninstalling)
26. [When something goes wrong](#when-something-goes-wrong)
27. [Every command](#every-command)

---

## What Huragok is

Huragok runs your Project Reclaimer servers and watches over the people who play on them.

It's named for the Engineer of Halo 3: ODST. In the Battle of Mombasa an Engineer called Quick to Adjust found New
Mombasa's city AI, the Superintendent, dying. It mended it and carried it out of the city, with Vergil, the
subroutine that watched over Sadie. Here the three are Huragok's parts. Every line in the log carries its part's tag
and colour.

| Tag | Part | What it does here |
|---|---|---|
| `SUPT` (amber) | **the Superintendent** | Keeps every server up: starts, stops, restarts, countdowns, and the watchdog that notices a server in trouble. |
| `VRGL` (sky blue) | **Vergil** | Watches over the players: word rules, in-game commands, mutes, kicks, bans, ranks and everyone's record. |
| `HRGK` (violet) | **Huragok** | The program itself: installing, updating, the window, the database, the Discord bot. |

What players read is always one of the Superintendent's real lines from the game, then plain words:
`[o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: daily restart.`

**What Huragok won't do:**

- **Change what a server plays or how it runs.** You edit a server's own files. Huragok reads them and warns. It
  writes into a server's `dedicated.toml` only two things: the voice keys while a voice toggle is on, and its own
  role blocks ([Project Reclaimer's roles](#project-reclaimers-roles)).
- **Keep loose files.** Everything Huragok keeps is in one database, `huragok.db`.
- **Need a window open.** Huragok runs in the background. Closing the window or the terminal never stops it.

---

## What you need

- **A computer to run the servers on:** Windows x64, a Mac with Apple Silicon, or Linux x64.
- **Project Reclaimer servers, 0.10.12 or newer.** Each server is a folder made with Project Reclaimer's own
  `dedicated init`. An older server still runs, but Huragok warns that it needs updating (it has no server roles).
  What Huragok reads of a server (its console, logs, files) was checked on 0.10.12 and 0.10.15. On a newer release
  its row says `unverified: …` until Huragok catches up, and one warning line says which parts; on 0.10.13 to 0.10.15
  only `unverified: game report` (no game report could be made on a test server).
- **No administrator rights,** except once on a Mac, to start Huragok at boot (and, on Windows, once to take over a
  portable folder carried from another computer: [Carrying a portable folder elsewhere](#carrying-a-portable-folder-elsewhere)).

---

## Getting it

Huragok comes from the **Releases** page of `LittleGroove/Project-Reclaimer-Huragok` on GitHub. Take **one file**, the
one for your system:

| System | The file | What it is |
|---|---|---|
| Windows (x64) | `huragok-<version>-windows-x64.exe` | the program itself (installing copies it as `huragok.exe`) |
| macOS (Apple Silicon, macOS 11 or later) | `huragok-<version>-macos-arm64.zip` | `Huragok.app`, zipped |
| Linux (x64) | `huragok-<version>-linux-x64.tar.gz` | the program, packed so it stays runnable |

`SHA256SUMS.txt` beside them holds each file's checksum. Betas are marked **Pre-release** on that page.

**Take one of this Huragok's releases:** they're tagged `rust-v<version>` and titled "Huragok <version> (Rust)". The
same page holds the Python version's releases (tagged `v0.7.x`, its newest shown as **Latest**, each a
`huragok-<version>.zip`): those are the Python Huragok, and neither version ever updates into the other
([Updates](#updates)).

**Huragok isn't signed** (signing costs too much), so your system warns the first time:

- **Windows:** SmartScreen says "Windows protected your PC". Click **More info**, then **Run anyway**.
- **macOS:** unzip it. On **macOS 15 or later**, open `Huragok.app` once (macOS blocks it), then go to **System
  Settings** → **Privacy & Security**, click **Open Anyway** under Security, and confirm. On **macOS 14 or
  earlier**, right-click `Huragok.app` and choose **Open**, then **Open** again. Or, in Terminal:
  `xattr -dr com.apple.quarantine ~/Downloads/Huragok.app`. Open it where you unzipped it and choose **Install** (next
  section): Huragok puts its app in your own Applications folder, `~/Applications`, and runs from there. A copy you drag
  into the Mac's `/Applications` yourself runs, but isn't the installed one, and can't update itself.
- **Linux:** unpack it with `tar -xzf huragok-<version>-linux-x64.tar.gz`, then run `./huragok`.

---

## The first start

Open the program: double-click the `.exe` you downloaded or `Huragok.app`, or type `./huragok` on Linux. The first
time, a window asks **"How should it run?"**

- **Install Huragok as a program** (recommended for the computer that runs the servers). Huragok copies itself where
  programs go and adds a Start menu entry on Windows, with an entry in **Settings › Apps** whose **Uninstall** runs
  `huragok uninstall` (an app in Applications on macOS, a desktop entry on Linux). It also puts itself on your PATH, so
  `huragok` works in any terminal ([Typing commands](#typing-commands)). The shortcut and the Settings › Apps entry are
  written afresh at every install and every update.
- **Portable: everything in one folder.** Pick the folder (it offers the one the program is in): Huragok copies itself
  into it if it isn't there, and everything it has lives in it: the program, its data (`huragok-data`) and its servers
  (`huragok-servers`, unless you pick another servers folder). Nothing goes in your user folders and there's no Start
  menu entry. On a Mac the folder holds `Huragok.app`, with `huragok-data` and `huragok-servers` beside the app, never
  inside it, so replacing the app never touches them (a portable copy made before 23 December 2026 kept them inside the
  app, and keeps working). macOS runs an app opened where it was downloaded from a hidden read-only copy: move
  `Huragok.app` into its folder first (or take the quarantine off), or portable is refused, saying so. A folder that
  holds the Python Huragok is offered for **taking over there**:
  [Taking over in its own folder](#taking-over-in-its-own-folder).

Wherever the data folder is, Huragok makes it yours alone (your account and the system's, on Windows too), as its
database holds your bot's token.

Put somewhere other than where you opened it (the installed place, or the portable folder you picked), the copy put
there opens and the one you opened closes, so Huragok always runs from where it was put.

**On a Mac, the whole app is copied, as it was signed,** into `~/Applications` (or the portable folder): its program,
its `Info.plist`, its icon and its signature's seal, which covers every file of the app. The quarantine your browser
put on the download isn't copied, so macOS doesn't ask again about the copy Huragok runs from, and a start at boot,
with nobody there to answer, isn't stopped by it. Opened from the read-only copy macOS makes of an app opened where it
was downloaded (see above), installing works all the same: the app is copied out of it.

Where an installed Huragok puts things:

| | Windows | macOS | Linux |
|---|---|---|---|
| The program | `%LOCALAPPDATA%\Programs\Huragok\huragok.exe` | `~/Applications/Huragok.app` | `~/.local/bin/huragok` |
| Its data (the database) | `%LOCALAPPDATA%\Huragok` | `~/Library/Application Support/Huragok` | `~/.local/share/huragok` |
| The servers, unless you pick a folder | `%LOCALAPPDATA%\huragok-servers` | `~/Library/Application Support/huragok-servers` | `~/.local/share/huragok-servers` |

The same window asks two more things:

- **Servers folder.** Each server is a folder in it. A folder that already holds servers is used as it is: nothing is
  copied or moved.
- **Start Huragok by itself:** on Windows at login (recommended) or off; on a Mac or Linux at boot (recommended), at
  login, or off. See [Starting by itself](#starting-by-itself).

Then Huragok starts, finds your servers and starts them.

**From a terminal instead,** `install` does the same. It asks what the command line doesn't say:

```
huragok install
huragok install --servers-folder D:\Servers --autostart login
huragok install --portable
```

In a terminal, `--folder` names the portable folder (with none, the one the program is in):

```
huragok install --portable --folder D:\Huragok
```

**You can change your mind later,** both ways and as often as you like: `huragok install --portable --folder <folder>`
turns an installed Huragok portable, and `huragok install` (run from the portable copy) turns a portable one into an
installed one. Either way:

- **The data comes along.**
- **Servers that were in Huragok's own place come along too:** the portable folder's `huragok-servers`, or an installed
  Huragok's default servers folder. Never a running server (however it was started, by its folder's short form too):
  while one runs from there, the servers stay where they are, Huragok points at them there, says so, and `huragok
  move-servers` brings them over once they're stopped. Servers anywhere else (the live ones, the Python Huragok's
  `SERVERS`) stay where they are, said.
- **Installed to portable, the installed copy goes:** its starting by itself, its shortcut, its Settings › Apps entry,
  its place on the PATH and the program. The program stays, said, while another Huragok install's shortcut may run it.

An older Huragok's `install` over data a newer one has used is refused before anything changes, the program included:
install the newer version again.

### Several Huragoks side by side

**Each portable folder is a Huragok of its own,** so several can run on one computer without stepping on each other's
toes: each has its own data, its own servers, its own local connection (the commands and the window it answers), its
own entry for starting by itself and its own ports for the stats relay. Open each from its own folder, or name its data
folder: `huragok status --data D:\Huragok2\huragok-data`.

- **A servers folder belongs to one Huragok.** It keeps a small file in it, `huragok-claim.json`, naming that Huragok's
  data folder. A second Huragok pointed at it refuses to start (and `move-servers` refuses to point there), saying which
  Huragok has it; an install naming it as its servers folder is refused before anything is made, leaving no program or
  data folder behind. The claim stands while that Huragok runs or its settings still name the folder; once it's gone (its
  folder moved, uninstalled, or naming other servers), the next Huragok takes it over and says so. A crash never locks
  a Huragok out of its own servers.
- **Each needs a Discord bot of its own.** Two Huragoks given one bot's token would both answer every command and post
  everything twice: make a new application in the Developer Portal for each ([Setting it up](#setting-it-up)).

### Carrying a portable folder elsewhere

A portable Huragok names its servers inside its folder, so carried to another drive or another computer, it finds them
there: its data beside its program, its servers inside the folder (a Python Huragok's folder taken over in place too,
its `SERVERS`), each the same server as before, known by its stats key, with its records, stats and settings. Move it
whole: a copy started while the folder it came from is still there finds its servers held as copies of the first's (each
has the same stats key) until that folder is gone. On Windows, though, Huragok makes its data folder only your account's
and the system's (it holds your bot's token): on another computer, on an NTFS drive, Windows won't let anyone there open
it. The same goes for a folder another account made on the same computer.

**Huragok offers to fix it for you.** Opened from the desktop, or with a command typed in a terminal, it first shows a
full warning and asks yes or no, before anything else:

- what it found: the data folder was made by another account, and this account can't open it;
- what yes does: after Windows' administrator prompt, your account becomes the owner of the folder and everything in
  it and is let into all of it, Huragok checks that every file in it opens, and the folder is made private to your
  account and the system, as Huragok makes every data folder;
- why to be careful: the folder holds Huragok's database, with your bot's token, the bans and the ranks. Say yes only
  if the folder is yours and came from somewhere you trust;
- no changes nothing.

Yes brings up Windows' administrator prompt once: an administrator's yes, or their name and password. The folder is
given to the account Huragok runs as, even when the prompt is answered with another account's password. Every file
and folder in it is reached, even one with permissions of its own (an export Huragok made private, say), and then
Huragok opens each of them as your account before it says it's done, never trusting Windows' tools' word alone. Each
step is said as it's done; once everything in the folder opens and it's private, Huragok carries on with what you
asked. If something in it still won't open, Huragok names it (the first few), leaves the folder as it is and doesn't
carry on: an administrator can give your account full control of each in its Properties (Security), or run the line
below. If the prompt is turned down, nothing changes.

Before it changes anything, the administrator's side looks through the whole folder. **A link anywhere in it** (a
junction or a symbolic link) stops it, and nothing is taken over. Windows' own tools would follow the link and hand over
whatever it points at too, another folder of the computer's included. Delete the link (as an administrator), then try
again. The line below has the same catch: run it only on a folder with no links in it.

Huragok never asks when there's nobody to answer: when the computer starts it by itself, with `--yes` (taking a folder
over is too much to answer blind), or from a program with no terminal. Then, and after a no, it says what happened,
never a bare "access denied", with the one line an administrator can run there instead, in a Command Prompt opened as
administrator, to give it to your account on that computer (one line, however it wraps here):

```
takeown /F "D:\Huragok\huragok-data" /R /A /D Y >nul && icacls "D:\Huragok\huragok-data" /reset /Q && icacls "D:\Huragok\huragok-data" /inheritance:r /grant:r "PC\you:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-544:(OI)(CI)F" /Q && icacls "D:\Huragok\huragok-data\*" /reset /T /Q && icacls "D:\Huragok\huragok-data" /setowner "PC\you" /T /Q && icacls "D:\Huragok\huragok-data" /remove:g *S-1-5-32-544 /Q
```

It does what yes does, step by step: the administrators made the owner of everything in the folder; the folder given
permissions of its own (your account, the system and, for the moment, the administrators); everything in it made to
follow them, a file with permissions of its own included; your account made the owner of everything; the administrators
taken out. Each step runs only if the one before worked. Huragok also looks at every file in its data folder whenever it
starts or a command runs: a folder that opens while something in it doesn't (a line from before 24 December 2026 gave
the folder to your account but not a file with permissions of its own) is said, and offered, the same way.

A USB stick formatted exFAT or FAT has no permissions to set. On Linux and macOS a folder another account owns is the
same, with `sudo chown -R "$(id -un)" "<folder>"` to run yourself: Huragok doesn't offer to do it there.

---

## Starting by itself

Huragok can start by itself, so your servers come back after a restart without you opening anything.

**On Windows it starts at login** (decided 24 December 2026): when you sign in, Huragok starts, and its servers with
it. They run while someone is signed in, and stop when they sign out. Windows' own automatic sign-in, if you turn it
on, signs someone in after a restart (a power cut, an update at night), so the servers come back by themselves; that's
your choice to make, and Huragok doesn't set it. A Windows task at boot with nobody signed in needed a special right
on your account and wasn't reliable, so Huragok no longer offers it.

**On a Mac and on Linux, at boot is recommended:** your servers come up when the computer starts, with nobody signed
in. Nobody needs to sign in, and nobody needs automatic sign-in turned on.

| | At boot (recommended on a Mac and Linux) | At login (Windows' only way, and recommended there) |
|---|---|---|
| When it starts | when the computer starts, before anyone signs in | when you sign in |
| Signing out | changes nothing | stops Huragok and its servers |
| **Windows** | not offered | a scheduled task that runs as you when you sign in. No administrator needed. |
| **macOS** | a launch daemon that runs as you (never as root). Asks for an administrator's password once: `sudo` in a terminal, macOS's own password window from Huragok's window. | a launch agent. No password needed. |
| **Linux** | a systemd user service, with "lingering" on so it starts with the computer | a systemd user service |

To change it at any time:

```
huragok autostart login
huragok autostart off
huragok autostart boot      (a Mac or Linux)
huragok autostart
```

`huragok autostart` alone says how it's set now. Add `--show` to see exactly what would be written, writing nothing:
`huragok autostart login --show`. On Windows, `huragok autostart boot` (and `install --autostart boot`) says it isn't
offered there and changes nothing.

**On Windows, a task at boot from an earlier copy.** A Huragok from before 24 December 2026 (a test install, say) may
have made a task at boot, and given your account the right to "Log on as a batch job" for it, with your yes. Huragok
says so (`huragok autostart`, the self-test), and `huragok autostart login` (or `off`, or uninstalling) takes that task
off. Only an administrator may take it off, so Windows asks once (a UAC prompt). If Huragok gave your account the
right, it asks you in plain words first whether to take it back, behind the same prompt; say no and the right stays
(Local Security Policy takes it off by hand later), and Huragok asks again next time. A right Huragok didn't give is
never touched. Huragok never stores or asks for your password.

**On macOS,** at boot needs an administrator once, to put the launch daemon in. Type `huragok autostart boot` as
yourself, never with `sudo` in front: Huragok refuses to set up anything that would run it, and its servers, as root
(on Linux too). Typed in a terminal, `sudo` asks for your password there; chosen in Huragok's window (the first start, or after a takeover), macOS shows its own password
window. Huragok never sees or keeps the password. Turn that window down and Huragok says so, changes nothing, and
offers **at login** instead ("Start Huragok when you sign in instead? [yes]/no"); a failure is said in a window too.
The change takes effect at once: moving between at login and at boot moves Huragok to the new entry now (its servers
keep running), and at boot loads the daemon now, so it doesn't wait for a restart. Starting Huragok later (a command, the window) can't go through the
daemon without the password, so it starts in your session until the next boot.

**On Linux,** at boot turns on lingering for your account (`loginctl enable-linger`). Where the system doesn't allow
it (WSL, for one, or over SSH where polkit refuses), Huragok says so and doesn't claim to start at boot: from then on
`huragok autostart` and the self-test say at login, with the `sudo loginctl enable-linger` line that makes it at boot
(the self-test as a warning), and the same if lingering is turned off later.

**A portable copy is offered starting by itself too,** the same choices as an install, in the first start's window
and by `huragok install --portable`. Its entry runs the portable copy's own program with its own data folder, under a
name of its own, so each portable folder starts by itself apart from the others.

**On a Mac, said where you choose it:** macOS keeps a program started at boot out of Desktop, Documents, Downloads,
iCloud Drive and other drives until it has **Full Disk Access**. If the servers or Huragok's folder are in one of those,
give `Huragok.app` Full Disk Access (System Settings → Privacy & Security → Full Disk Access), or keep them elsewhere.
Huragok's app is signed without a developer identity (it isn't paid for), and macOS ties such an app's Full Disk Access
to that exact build: after an update, give it again (take `Huragok.app` off the list and add it back). Kept out of those
folders, the servers never need it. A servers folder Huragok can't read is a warning it says, never taken for "no
servers". And with **FileVault** on (a new Mac's default), nothing starts after an unplanned restart (a power cut, a
crash) until someone types the password at the Mac, which also signs them in: at boot then does no more than at login.
A restart you plan can skip that: `sudo fdesetup authrestart`.

**A Mac is kept awake while Huragok runs.** A Mac that sleeps drops every server, so Huragok runs macOS's own
`caffeinate` beside itself, as the Python Huragok did: the Mac doesn't sleep, though its display may. It ends with
Huragok, and the Mac's own Energy settings are never changed. With Huragok stopped, the servers keep running and the Mac
may sleep: to keep it up then too, set System Settings › Energy to prevent automatic sleeping when the display is off.
`huragok report` and the self-test say whether it's kept awake, and what the Mac's own settings say.

**Some rules that always hold:**

- **Nothing watches Huragok from outside.** If Huragok crashes or gets stuck, it notices by itself, writes down why,
  and starts afresh. The servers keep running and are picked up again. If that happens three times in ten minutes,
  it stays down and says why.
- **Stop means stop.** After `huragok stop` (or **Stop Huragok** in the window), nothing brings Huragok back behind
  your back until the computer next starts. You can start it again at any moment: open the window, or type any
  command.
- **Turning starting-by-itself off never stops a Huragok that's running.**
- **The Python Huragok's own start-at-login item is left alone.** On Windows Huragok says it's there. On macOS and
  Linux, where the names clash, Huragok refuses to set its own until the Python one is off. Huragok knows its own
  entry by what's written in it, so it never takes the Python one for its own, never starts Huragok through it, and
  `huragok autostart off` or `huragok uninstall` never removes it. The same goes for any other file in that place.
  `huragok install` there holds starting by itself until the takeover, which turns the Python one off (keeping it to
  put back): it installs and says to run `huragok autostart boot` (or `login`) after `huragok takeover`. Never turn
  the Python one off by hand in its window: `huragok takeover --undo` can only put back what the takeover turned off.
  After `huragok takeover`, if nothing starts Huragok by itself, it says so, with the command that does.

---

## Typing commands

Every command starts with the program's name. `huragok help` lists them all ([Every command](#every-command)).

Where to type it: **installing puts Huragok on your PATH** (your own, never the computer's, and no administrator
needed), so `huragok status` works in any terminal opened afterwards. Uninstalling takes it off again. What installing
does on each system, and says as it does it:

- **Windows:** its folder, `%LOCALAPPDATA%\Programs\Huragok`, is added to your own `Path`. A terminal that was
  already open doesn't see it: open a new one (PowerShell or Command Prompt).
- **macOS:** a link, `~/.local/bin/huragok`, to the program inside the app. macOS doesn't look in `~/.local/bin` by
  itself: if installing said it isn't on your PATH, add this line to `~/.zprofile` and open a new terminal:
  `export PATH="$HOME/.local/bin:$PATH"`. Huragok started through the link runs the program inside the app, and an
  update replaces that program and leaves the link as it is. A `huragok` of your own already in `~/.local/bin` (a file,
  or a link to something that isn't Huragok) is left alone, and installing says so.
- **Linux:** the program is `~/.local/bin/huragok`, which most desktops put on the PATH. If installing said yours
  doesn't, add the same line to `~/.profile` and sign in again.

**A portable Huragok isn't put on the PATH.** Type its full path, or go to its folder first (on Windows, the file's
own name, `.\huragok-<version>-windows-x64.exe status`).

The rest of this guide writes every command as `huragok …`.

**How commands work:**

- Commands talk to the Huragok that's running. If it isn't running, the command starts it first. Two never start it:
  `huragok status` and `huragok stop`.
- **Naming a server:** its name (`"Big Team Battle"`), its folder, or its number in `huragok status` (`#2`). `all`
  means every server, so a server called All is named by its number (the window and the console do that for you).
- **Naming a player:** their name, their player ID or its first 8 characters (`1a2b3c4d`), their `#number` on a
  server (`#4`), or an `@number` a list gave you (`@2`).
- **Anything that removes or lifts asks first.** `--yes` says yes for you, for scripts. The question is still printed,
  with the answer on the line under it (`  yes (--yes)`), so a script's log shows what was asked and how it was
  answered; with nobody at a terminal and no `--yes`, the line under it says nothing was done.
- **A reason** goes with `--reason`: `huragok kick Bravo 1h --reason "spawn killing"`.
- **Times** are written `30m`, `2h`, `7d`, 100 years at most. `perm` means for good. A time that doesn't read as one
  (`1 hour`) is refused, and nothing is done; a reason is only ever a reason, even one starting `7d` or `perm`.

Players are always written the same way: `Name 1a2b3c4d (#4) [Server]`. That's their name, the first 8 characters of
their player ID, the number that picks them, and the server they're on.

---

## The window

Open it from the Start menu (Windows), the app (macOS), the desktop entry (Linux), or with `huragok` alone in a
terminal. `huragok gui --page players` opens it on a page, and `huragok gui --server "Big Team Battle"` with that
server open.

**Huragok's icon** is the Superintendent's happy face `[^_^]` in green lamps on a dark sign: on the program, the Mac's
app, Linux's menu entry and every Huragok window.

**The window is only a view.** Closing it leaves Huragok running. Only **Stop Huragok** stops Huragok, and even then
the servers keep running. There's one window per data folder: opening a second brings the first forward.

### The boot

As the window opens, a sign board lights up over it, lamp by lamp; the Superintendent's face wakes on it (`[-.-]`, then
`[o_o]`) and HURAGOK lights letter by letter. In the **full** boot Huragok's three parts take the board in turn
(Huragok, the Superintendent, Vergil), each with its picture under it. Then the check rolls in under the board, a line
at a time, PARDON OUR DUST! on the board while it does:

| Line | What it says |
|---|---|
| Huragok service | running, its version and how long it's been up; or that it isn't answering yet |
| Local connection | open, and how long the window's first question took |
| Database | its quick check (the self-test's): `sound: schema 13, quick check ok`, or what it found |
| each server | running and its console answering, starting, a countdown, crashed, FAULTED, stopped; past 12 servers one line counts them as they answer, then the worst five by name (FAULTED, then crashed, then a console not answering) and how many more |
| Discord bot | online in your Discord, off, or what it's waiting for |
| Open warnings | none, or how many and where |

Then the board gives the verdict in the Superintendent's words, the face taking its face: **WELCOME! ACCESS GRANTED!**
(`[^_^]`, all clear), **DETOUR! PROCEED WITH CAUTION!** (`[o_O]`, something to look at, and where), or **PLEASE REMAIN
CALM!** (`[   ]`, the service, its connection or the database failing). A moment later the boot fades into the window.

- **It never holds anything back.** The window is there underneath all along, its servers already watched. A line
  still asking holds the verdict at most 3 seconds past the last line, and the boot never runs longer than 11 seconds:
  with the service not answering it ends in red, and the window opens anyway and keeps trying.
- **Any key or a click skips it.** **1** to **9**, **G**, **Ctrl+K** (Cmd+K on a Mac) and **?** skip it and then do what
  they do in the window ([Keys](#keys)).
- **An alert while it plays waits for it:** its toast and the crash banner show, and the alert sound plays, once the
  boot has ended, each for its whole time. Nothing is lost.
- **Full, quick or off:** **The window's boot** on the Huragok page (`window.boot`, **full** by default: about 10
  seconds), or the palette's **The window's boot: quick** / **: off** / **: full**. Quick is the check alone (about 3
  seconds); off opens the window at once. **The very first start plays the full boot** whatever it says, and counts as
  played as it starts, skipped or not. If Huragok isn't running as the window opens, the window can't read the setting
  yet and plays the full boot.
- **The three parts' pictures** are Huragok's own stand-ins, marked **PLACEHOLDER**, until you put your own in
  `boot.huragok`, `boot.superintendent` and `boot.vergil` ([Your own pictures and sounds](#your-own-pictures-and-sounds)).

Every page has the same shape:

```
[^_^]  SUPERINTENDENT                                                                 the mood line, a sign board
       KEEP IT CLEAN!
       2 of 2 servers up, 14 players on
(after a crash, the banner crosses here: Open, Dismiss)
SUPT Servers  VRGL Players  VRGL Moderation  HRGK Discord  HRGK Huragok  ● ALL CLEAR  the pages, the alert level
──────────────────────────────────────────────────────────────────────────
one list: a row for each server, player or ban. Click a row to open it.
──────────────────────────────────────────────────────────────────────────
the log panel: what's happening, tagged SUPT, VRGL, HRGK in their colours
```

**The mood line** at the top is a sign board: the Superintendent's face drawn in lamps, what it says, and how the
servers stand. The worst thing going on wins, and the face wears that mood's colour:

| Face | Colour | It means |
|---|---|---|
| `[^_^]` | green | servers up, players on |
| `[-_-]` | green | servers up, nobody on |
| `[o_o]` | cyan | a server is starting |
| `[o_O]` | yellow | a countdown, a stop or a restart |
| `[;_;]` | red | a server crashed |
| `[>_<]` | red | a server is FAULTED, or has a mistake in its settings |
| `[-.-]` | grey | every server is stopped |
| `[   ]` | grey | Huragok isn't answering |

**The face reacts** when something happens, for a few seconds, the mood line saying what in plain words
(`Alice muted Bravo (spam)`). Then it goes back to the mood:

| What happens | The face | For |
|---|---|---|
| a player joins | `[^_^]` | 4 s |
| someone is muted | `[o_O]` KEEP IT CLEAN! | 4 s |
| someone is kicked or banned | `[>_<]` CRIME DOESN'T PAY! | 4.5 s |
| a player calls for staff (`!calladmin`, or a call or an accusation read from chat) | `[o_O]` BE A HERO! REPORT VIOLATORS!, pulsing red | 6 s |

A bigger one cuts in on a smaller one (a call for staff is the biggest, then a kick or a ban). A smaller one, or one as
big within 1.2 seconds of the last, is skipped, never kept for later.

**The tabs** under it take you to the five pages. At their end is **the alert level**, and red counts sit on the tabs
and rows: see [Alerts](#alerts).

### Servers

A row for each server, in two lines. The first: its number key (1 to 9, for the first nine), its face in lamps, its
name, what it's doing, who's on with a small gauge of how full it is (its most players, from its `dedicated.toml`'s
`max_players`; yellow once it's full; none when the file doesn't say), and a red count of alerts you haven't seen. The
second: its community tag, what it
plays, `! 2 to look at` when something needs you, and a small trace of the players on, a minute at a time, over the
last 16 minutes (it starts empty each time the window opens). **Past 12 servers, a line each:** a coloured lamp in
place of the face, and the rest in columns.

**Names are shortened by a tag they share.** When two or more servers' names start the same way
(`LZ Forge`, `LZ Firefight`), or share a tag before a `·`, `|`, `-` or `:` (`LZ · Big Team`), that part moves to a
small chip beside the name: the row says **Forge** with **LZ** beside it. A server on its own keeps its whole name, and
so do two that would otherwise read the same.

Click a server to open it (its red count clears):

- Its port, how long it's been up, its process, its console, its health and its folder. While its console is signed
  in, the line under its state also says **how it keeps up** and **what it plays**, as the server itself says them
  (Huragok reads them and never changes them): `59 fps · p99 17.2 ms · longest 29.9 ms` (`idle` in an empty lobby),
  the team scores (`Red 23 · Blue 31`), a playlist's ballot while players vote (`ballot: Team Slayer on The Pit 1,
  Flood Infection on Narrows 0; 8 s left`), a players' vote under way, and the next game when one is queued.
- Its **warnings**, each with what to do. **Dismiss** hides one until what it's about changes, or it clears.
- **Reason**: what players read (you can leave it empty).
- **Start**, **Stop** (with a countdown for the players), **Stop now** (no countdown), **Restart**, **Restart now**,
  **Restart after the game**, **Restart when empty**, **Cancel** (calls off a countdown or a planned restart). Stopping
  or restarting now with players on asks first.
- **Say on Big Team Battle** (while it's up): type a line, then **Send to Big Team Battle** ([Saying something to
  everyone](#saying-something-to-everyone)).
- **Its settings, kept by Huragok** (never in its own files): whether it **starts with Huragok**, **its daily
  restart**, **its priority**.
- The log panel below shows **its console** (what the server writes). Click **Events** to see Huragok's lines.

The **Every server** row at the top does the same for all of them: **Start all**, **Restart all**, **Restart all
now**, **Restart all after the game**, **Restart all when empty**, and **Say on every server**.

### Players

Type in **Find a player**: a name, a player ID, `#4`, or `#4 Alpha`; or a field: `team:red`, `tag:LZ` (their service
tag), `server:alpha`, `id:1a2b`, `name:bravo`. Several words must all fit the same player (`bravo team:red`), and
`"Master Chief"` in quotes is one. A name a typo or two away is found too, after those found as typed, marked **near
the name typed**. You see **On now** (with rank and whether they're muted) and **Seen** (other names, last seen,
visits). Discord's list of players, as you type a name into a command there, finds them the same way; it says how
each stands (muted, strikes, a ban) to staff only, so `/report`'s list shows anyone else the names alone.

Click a player to open them. At the top: **their glyph**, a pinwheel drawn from their player ID (the same player always
has the same glyph, whatever name they use), their player ID in full, and their last IP. Fill in a **Reason** and a
**Time** (`30m`, `7d`, `perm`: a time written otherwise is refused), then **Warn**, **Mute**, **Unmute**, **Kick**, **Pardon**, **Ban** or **Unban**.
**Mute silences** picks voice and text, voice only, or text only, and **Shadow** makes it a shadow mute. **Strikes**
shows their strikes, and **Clear strikes** clears them. **Allow through VPN** lets them join through a VPN (the reason
is its note), **Revoke VPN** takes it back. **Unmute**, **Pardon**, **Unban**, **Clear strikes** and **Revoke VPN** ask
first, beside the buttons: nothing is lifted until you say yes. The **Reason**, **Time**, **Mute silences** and
**Shadow** are each player's own: they start empty as you open another player, so nothing you set for one carries to
the next (the Servers page's **Reason** likewise, as you open another server). Below that: **their rank**, **Never moved by team balance** (the keep
list, [Team balance](#team-balance)), **notes and flags**, to change.

Everything here reaches every server.

**IPs are hidden** each time the window opens: an address shows as `███.███.███.███`. **Show IPs**, beside **Find a
player**, shows them (so does the X key, from any page), and the switch says **IPs shown** in yellow: "until this
window closes: mind your stream". They stay shown on every page until you click **Hide IPs**, press X again, or close
the window. While they're hidden, addresses are hidden in the log panel, a server's console, the Moderation page and
the toasts too. (An IPv6 address written inside a line still shows there; only IPv4 ones are caught in lines.)

### Moderation

- **Findings:** what Vergil noticed for staff to look at, newest first, each with the chat around it, **Seen** (or
  **Mark all seen**), and **Act on findings**: which word rule each kind that may act goes through ([Findings](#findings)).
- **In force:** every ban, timed kick, mute and VPN allowance now, each with a button to lift it, which asks first.
- **VPN block:** an address or range (typed hidden while IPs are), and a note. **Allow through the VPN block** lets
  it join through a VPN on every server; **Check this address** says why it can or can't join (below).
- **The ledger:** the newest 300 things done, by whom and why.
- **Word rules:** each rule's steps (its words only when you ask). **New rule**, **Edit**, **Retire**, **Up** and
  **Down**.
- **Banned names:** ban a name with a note, or **Lift** one.
- **Event rules:** each read back in words, switched on or off by its box; **New rule**, **From a template** and
  **Open it**, **Edit** (WHEN, ONLY IF, THEN, where it runs and its limits, in plain forms, read back and checked as
  you write), **Up**, **Down**, **Try it** on a server and **Send it once**, **Remove**; and their last runs
  ([Event rules](#event-rules)).
- **Interval messages** are event rules: each interval's messages are one timer rule under **Event rules**
  ([Interval messages](#interval-messages)).

### Discord

Where the bot stands, its token and claim code, the invite link (**Copy the invite link**), switching it on and off,
each server's feed, the bot's channels, and where each kind of message posts. See [The Discord bot](#the-discord-bot).

### Huragok

The version and process, **updates** (a new version and what's new, **Install**, **Look now**), the data and servers
folders, **Stop Huragok**, **Run the self-test**, Huragok's own settings (**Sounds in the window** and **The window's
boot** among them),
**Export**, **Import**, **Clean up**, **Write a report to send**, and **Art and sounds** ([Your own pictures and
sounds](#your-own-pictures-and-sounds)).

At the end, **About Huragok**: its mark, its three parts, who made it, its licence and where its source is (the
`source.url` setting), the credits (ONI RCON, whose ideas Huragok took; rcburke92), Microsoft's notice for the Halo
lines Huragok quotes, and what it carries (its alert sound, its fonts, the Rust crates it's built from). `NOTICE`,
beside Huragok's source, says it all in full. The crates' own licence texts and copyright notices are inside the
program: **Show the licence texts**, under the crates' line, opens them right there (scroll inside the box; **Hide the
licence texts** closes it), and `huragok licences` prints the same in a terminal (each text once, with the crates it
belongs to), `huragok licences <crate>` one crate's. The palette's **About Huragok** takes you straight there.

### The log panel

Always at the bottom. Choose **SUPT only** (or the page's own part) or **Every part**, and **Every server** or one
server. Warnings start with `!`, errors with `!!`. On the Servers page, with a server open, it shows **Console:**
that server; **Events** switches back.

If Huragok isn't running, the window says so and shows a **Start Huragok** button. Servers Huragok started keep
running meanwhile, unwatched.

### Alerts

Five things raise an alert: a server's game **crashing**, a server going **FAULTED**, a server **restarted again and
again** (6 times in an hour), a player **calling for staff** (`!calladmin` while the Discord bot is on, or a call for
staff or an accusation Vergil reads in chat), and **a finding to review** (kick votes, a kill rate, the anti-cheat:
[Findings](#findings)). Each one:

- **Sets the alert level,** the lamp at the end of the page tabs, with what it's about written beside it:
  - **ALERT** (red) while any alert is unseen, and for 15 seconds after the last one.
  - **LOOK HERE** (yellow) while a server is starting, restarting, crashed or FAULTED, has a mistake in its settings
    or a warning open, or Huragok isn't answering.
  - **ALL CLEAR** (green) otherwise.
- **Counts in red until you've seen it:** on the **Servers** tab (crashes, FAULTED, restarts again and again), on the
  **Players** tab (calls for staff, a call with no server too), on the **Moderation** tab (findings to review), and on
  the server's own row. **A count clears as you look at it:** open its server (click its row, press its number, pick
  it from the go-to list or the palette, or click **Open** on the banner); a call for staff also clears as you open the
  **Players** page, and a finding as you open the **Moderation** page. An alert on the server you already have open, a
  call while the Players page shows, or a finding while the Moderation page shows, is seen at once.
- **Puts up a toast** for 12 seconds.
- **Plays the alert sound** (all but a finding to review, which waits quietly for staff): Huragok's own, **Two lamps**
  (two bell notes going up), or yours. This computer's own player plays it: Windows' own, `afplay` on a Mac, and
  `pw-play`, `paplay` or `aplay` on Linux, whichever is there. One at a time, never on top of another; with no player
  there, the window stays quiet. **Sounds in the window** on the Huragok page (`window.sound`) turns it off.
- **For a crash or FAULTED, puts up the banner** across the top of every page: METROPOLITAN EMERGENCY!, the server's
  name and what happened, with **Open** (that server) and **Dismiss**. It goes when you dismiss it, open its server, or
  after 30 seconds. There's no banner for the server you have open.

**Toasts** are slim signs at the top right, under the tabs, each headed by a face and the Superintendent's words, a
line along its bottom running down as its time goes. Besides alerts, a toast says when someone is muted, kicked or
banned, how something you asked of a server went (a start, a restart, a shuffle), and how saying something went. They
last 6 seconds (an alert's 12), 6 at most at once. Click one to close it.

Only what happens while the window is open counts: what was already there as it opened, or a line that comes in more
than 2 minutes late, raises nothing.

### Keys

| Key | What it does |
|---|---|
| **Ctrl+K** (Cmd+K on a Mac) | the command palette |
| **1** to **9** | opens that server (the number on its row) on the Servers page, from any page |
| **G** | the go-to list: every server, busiest first |
| **X** | shows or hides players' IPs |
| **?** | the field manual: what everything in the window means, its faces and their colours too |
| **Esc** | closes whatever is open |

Ctrl+K works anywhere; the others work while you aren't typing in a box. While the boot plays, any key skips it; these
skip it and then do their job.

**The command palette** drops down under the tabs, the page still readable beneath. Type a few words of anything
Huragok can do (a server's name, `restart`, `IPs`, `about`); Up and Down pick a line, Enter does it. It has every
page; each server (open it; restart it with a countdown, after the game, when empty or now; stop it with a countdown;
or start it); every server at once; saying something on every server; showing or hiding IPs; the field manual; and
About. Restarting now with players on asks first, in the server's row, as its button does.

**The go-to list** (G) shows every server, those up first, then the busiest, each with its number, players and what it
plays. Type to narrow it (a name, what it plays, or its number), then press Enter or click one to open it.

### Your own pictures and sounds

Huragok's art is drawn by the program itself. You can put your own picture in place of each of the Superintendent's
eight faces, of Huragok's mark on About, and of each of the boot's three scenes (`boot.huragok`,
`boot.superintendent`, `boot.vergil`: about 1200 by 660 pixels is sharp), and your own alert sound. On the **Huragok**
page, open **Art and sounds**, type the file's full path beside its slot, and click **Load into …**. **Huragok's own …**
takes yours off again.

- **Pictures** are PNG or JPEG, **sounds** WAV, 4 MB at most. A file is taken by what it is, not by its name. A sound
  that isn't WAV (an MP3, an Ogg) is refused, saying so: save it as WAV and load that, so it plays alike on every
  system.
- **It's kept in Huragok's database,** not as a loose file, so you can move or delete your copy afterwards. **It goes
  with an export's `settings` part** and comes back on import, so a new computer brings your pictures and sounds; a
  slot the Huragok you import into has filled itself keeps its own (the import says so).
- **Your picture shows wherever its face does:** the mood line, the server rows, toasts, the banner and the field
  manual. Your mark shows on About; the program's icon stays Huragok's own.

**The alert sound** is Huragok's own, **Two lamps** (two bell notes going up a fifth, made by Huragok's own script
from arithmetic alone, offered as CC0), until you load your own WAV into `sound.alert`; it plays as an alert comes
([Alerts](#alerts)). **Sounds in the window** on the Huragok page (`window.sound`, on by default) turns it off.

---

## The console

`huragok console` is Huragok in a terminal, full screen: the window's pages for a computer without a desktop, or over
SSH. It works the same on Windows, macOS and Linux, in the terminal's own colours, dark or light. Like the window it's
only a view: quitting it leaves Huragok and its servers running, and it starts Huragok first if it isn't running. It
talks to the Huragok of its data folder (`huragok console --data <folder>`), so two portable Huragoks on one computer
each have their own. Open as many as you like, one in each terminal.

**It opens with the boot's check,** the same as the window's boot ([The boot](#the-boot)), printed a line at a time:
the banner, Huragok's three parts in the full boot, then PARDON OUR DUST! and each line with its word, `[ ok ]`,
`[ -- ]` (off, nothing to say), `[look]` or `[FAIL]`, and the verdict in the Superintendent's words. Full, quick or off
as **The window's boot** says (`window.boot`). Any key skips it; **q** quits.

```
 [^_^] SUPERINTENDENT · KEEP IT CLEAN! · 2 of 2 servers up, 14 players on          the mood line
  Servers  Players  Moderation  Event rules  Discord  Huragok  Log  Alerts  ● ALL CLEAR   the pages, the alert level
 ──────────────────────────────────────────────────────────────────────────
 the page: a list, what's picked opened under it with Enter
 ──────────────────────────────────────────────────────────────────────────
 the last answer, green when done, red when refused
 the keys this page takes; ? lists every key
```

**The pages:**

- **Servers:** each server's number, name, what it's doing, players of its most, its game, and what's open to look at,
  under an **Every server** row. **Enter** opens one: its port, uptime, process, console, health, folder, game,
  rounds, its settings kept by Huragok, and its warnings each with what to do. **s** start, **o** stop (with a
  countdown), **O** stop now, **r** restart, **R** restart now, **g** restart after the game, **e** restart when
  empty, **c** cancel, **y** say a `[Server]` line. A stop or a restart asks the reason players read; one that cuts
  players off asks first.
- **Players:** who's on, by server; **/** finds anyone Huragok has seen, as the window's **Find a player** does (Esc
  goes back to who's on). **Enter** opens a player: their player ID, rank, last IP (hidden until you show IPs), notes,
  flags, strikes and what's in force on them. **w** warn, **m** mute, **h** shadow mute, **k** kick, **b** ban: each
  asks its **time** and its **reason** in two fields of their own. **u** unmute, **p** pardon, **n** unban and **c**
  clear strikes ask first. Everything here reaches every server.
- **Moderation:** five lists, **Left** and **Right** between them: what's in force (**l** lifts one, asking first),
  findings (**Enter** shows the chat around one, **v** marks it seen, **a** marks every one seen), word rules (**o**
  turns Vergil's word rules on or off; **Enter** shows a rule's words), banned names (**b** bans a name, **l** lifts
  one, asking first) and the ledger. Making or changing a word rule is `huragok rules`.
- **Event rules:** each rule read back, on or off; **Enter** shows its lines whole, **o** turns it on or off. Writing
  or changing one is `huragok event-rules` ([In a terminal](#in-a-terminal)).
- **Discord:** where the bot stands, its channels and feeds; **o** switches it on or off. Its token and where it
  posts are set in the window or with `huragok discord`.
- **Huragok:** its version, process and folders, and Huragok's own settings, each with what it means: **Enter**
  changes the one picked (a yes or no flips), **d** puts it back to its default.
- **Log:** Huragok's events as they come, following new lines (**Up** looks back, **End** follows again); **p** one
  part, **v** one server, **/** only lines holding some words, **c** a server's own console instead.
- **Alerts:** what the window raises an alert for, since the console opened ([Alerts](#alerts)). The **Alerts** tab
  counts those you haven't seen; the level beside the tabs is the window's. No sound and no banner.

**Keys everywhere:** **Tab** and **Shift+Tab** go between the pages (**F1** to **F8** to one by its place), **Up**,
**Down**, **Page Up**, **Page Down**, **Home** and **End** move in a list, **Enter** opens what's picked, **1** to **9**
open a server from any page, **x** shows or hides players' IPs (hidden each time it opens), **?** lists every key,
**q** quits, **Esc** closes what's open (and with nothing open, quits), **Ctrl+C** quits from anywhere. In a form,
**Tab** goes to the next field, **Enter** sends it and **Esc** closes it, keeping what you typed.

**When Huragok isn't running,** each page says so and the console keeps trying; **s** starts it.

What the console leaves to the window and the commands: Stop Huragok (`huragok stop`), updates (`huragok update`),
the self-test, export, import, report and clean up, art and sounds, ranks, notes and flags, team moves, the VPN box,
the Discord bot's token and channels, a server's own settings, and writing word rules and event rules.

---

## Your servers

### Adding a server

Make a server folder inside your servers folder with Project Reclaimer's own `dedicated init`. Huragok looks for new
folders every 10 seconds. It takes a new one once its `dedicated.toml` hasn't changed for a minute, so it never
starts a server you're still setting up. Folders whose names start with `.` or `_` are never servers: use that to
set one aside. A server whose folder goes (moved or deleted) is forgotten once it stops, or at once if it isn't
running (stopped, or waiting to try again after a crash): it's never started again from a folder that isn't there.

**Give each server an `[rcon]` password** in its `dedicated.toml`. Without one Huragok still starts the server and
keeps it on, watching its status file. But it can't tell players anything or moderate there, and it warns you
(`no-console`).

Huragok knows each server by its folder's **stats key** (`data/stats-key.json`, which Project Reclaimer makes), never
by its name. Rename a server in its `dedicated.toml` and its records, stats and settings follow it.

### Starting, stopping and restarting

```
huragok status
huragok server start "Big Team Battle"
huragok server start all
huragok server stop "Big Team Battle" --reason "maintenance"
huragok server stop #2 --now
huragok server restart "Big Team Battle" --after-game
huragok server restart all --when-empty
huragok server cancel "Big Team Battle"
```

- **A countdown** warns players 5 minutes, 3 minutes, 1 minute and 30 seconds before a stop or restart. It ends early
  once nobody is on.
- **`--now`** skips the countdown.
- **`--after-game`** waits for the game being played to end, however long it runs.
- **`--when-empty`** waits until nobody is on.
- **`huragok server cancel`** calls off a countdown or a planned restart.
- **The game in progress is saved first** (Project Reclaimer's `state save`), before a stop as before a restart, so a
  server with `restore_state` on carries on from the latest game when it next starts. A save that's refused is tried
  once more 30 seconds later; then the stop or restart goes ahead anyway. A server with no console, or whose console
  is down at that moment (a hung server the keepalive restarts), isn't saved: nothing can ask it to, and the log says
  so. A restart also checks the server's settings first (`dedicated check`) and leaves it running if they're broken.
  The check is of that server alone, as its start runs it. Project Reclaimer 0.10.15's check says a running server's
  own ports are in use ("UDP 46502 is in use", "RCON's TCP 46502 is in use"): they are, by the server itself, so
  Huragok doesn't count those two (the ports it was started or found running with), and the log says it left them
  out. Anything else the check lists as not ready, a port the server doesn't hold among them, still refuses the
  restart, said without those two and without the content files it skipped. One that can't be started again (its program isn't in its folder, or another server has its port) is refused: a
  restart you ask for says so at once, in those words, with nothing stopped and nobody warned, and `huragok server
  restart` exits 1.
- **A restart now waits for the check** (decided 24 December 2026), so what the command prints, and its exit code,
  say what really happened, for a script or a log as much as for you. The check takes about half a minute on a good
  file, and 2 minutes at most:
  - it found nothing wrong: "`dedicated check` found nothing wrong in its settings: restarting now", exit 0;
  - it found a problem: "not restarted (…): `dedicated check` found a problem in its dedicated.toml or what it names:
    …", in the same words as the server's row, then "It was left running as it was", exit 1;
  - it didn't finish within 2 minutes (it may be downloading a big Workshop item the file names): "not restarted (…):
    `dedicated check` didn't finish within 2m 00s", the server left running and its next restart checking again,
    exit 1;
  - Huragok closed, or stopped answering, before the check finished: said, exit 1. The server's row and the log say
    how it went.

  The window's Restart buttons and the console wait the same way: the server's row shows "checking its settings"
  meanwhile, and the answer under it says how it went. A restart with a countdown first (players on, no `--now`),
  `--after-game` or `--when-empty` is answered at once, exit 0: its check runs when the time comes, and the answer
  says so. If that check then finds a problem, the server is left running, its row says why, and players who were
  warned hear it's off.
- A server that isn't working (hung, or one nobody can play on: it dropped everyone, nobody can join, or it's stuck
  after a game) has nothing to keep running: when the keepalive or the watchdog restarts it and its settings are
  broken, or its check doesn't finish, it's **stopped** instead, said in the log, as an alert in the window and on
  Discord, and it stays stopped until you fix its settings and start it.

**The daily restart.** Set one time for every server with `huragok setting restarts.daily_restart 04:00`, or one
server's own with `huragok server set "Big Team Battle" daily_restart 05:00` (`none` turns it off for that server).
It uses this computer's clock, and waits for the game in progress.

**Priority.** On Windows, servers run at **high** priority by default, so their games don't lag when the computer is
busy. On Linux and macOS the default is **normal**: anything above it needs root there (or, on Linux, the
`CAP_SYS_NICE` capability: `--cap-add SYS_NICE` in Docker), and Huragok runs as you. Change it for all with
`huragok setting process.priority normal`, or for one with `huragok server set "Big Team Battle" priority
above_normal`. The choices are `off` (left as it starts), `idle`, `below_normal`, `normal`, `above_normal`, `high` and
`realtime`. A priority this computer won't give (above normal without root; `realtime` on Windows without
administrator, which gets high instead) is said by `huragok check`, on the Servers page and beside the setting.

**Starts with Huragok.** Every server starts when Huragok starts, and is kept up. To keep one off until you start it
yourself: `huragok server set "Test" autostart false`.

### When a server crashes

Huragok starts it again, waiting longer each time it fails in a row: 5, 10, 30, 60, then 300 seconds. A run of 10
minutes clears the count. After 5 failed starts in a row the server is **FAULTED**: Huragok stops trying, then tries
once more after 30 minutes, and then every hour. Each try is one start, not a new round of five.

If a server restarts **6 times in an hour**, Huragok raises an alert in the window and on Discord, and keeps trying.
Every restart counts but yours: each crash it's started again from (by Huragok, or its game by Project Reclaimer
itself), and Huragok's own automatic restarts (the watchdog, the keepalive, the daily restart, updates).

On Project Reclaimer 0.10, the program starts **its game** again by itself when it crashes, and the server keeps
running. Huragok says each one in the log, with **what kind of crash** it was (an exception, stopped answering, out of
memory, the engine ended…) and **how many players it dropped** (those on as last read, within 3 minutes of it), and the
window raises its crash banner. One crash is one line, however many lines the program writes about it (a game that
stops answering is three), in the words of its last:

```
its game crashed (the engine ended) and the program starts it again: the engine ended; 12 players dropped
```

With the Discord bot's **Alerts** on, a game's crash is an alert there too, as the server's own crash is (its card,
channel and ping): with the players it dropped and what its log said, at most once each `repeat_minutes` (30) for a
server, and closed by itself once its game is back ("Its game is back").

A game that crashes with an exception writes what went wrong in its `server.log` as it ends (`[runtime] exception
0xc0000005 at …`), and Huragok adds it to the line in plain words, so you can tell one crash from another and know
what to put in a bug report:

```
its game crashed (an exception) and the program starts it again: it crashed (exception 0xc0000005 at 0x2d7dbbecfff
(info 0x0 0x10)); if this keeps happening, send its log with a bug report; 9 players dropped. Its log: an access
violation reading 0x10 (exception 0xc0000005 at 0x2d7dbbecfff), in the game's code at +0xafcfff of image 0x180000000
```

### The watchdog and the keepalive

**The keepalive** catches a server that has frozen. If neither its console nor its status file says anything for 3
minutes, it's restarted at once. Huragok never judges a server by its status file alone: Project Reclaimer writes that
file only about once a minute.

**The watchdog** catches a server that still answers but is broken. It looks once a minute:

| Case | What it means | What Huragok does |
|---|---|---|
| dead | 8 or more players dropped at once, leaving nobody (seen after a game on a live server, which then let nobody back in) | restarts it now (30 seconds' warning if anyone's there) |
| no joins | 3 or more different players tried to get in within 5 minutes, and none did | restarts it now |
| stuck | on the scoreboard after a game for 3 minutes, with players waiting | restarts it now |
| slow, very slow | the server falling behind for minutes (its own log lines; on 0.10 its console's `health` too, for a minute its log didn't speak of) | only says so |
| memory | the server using more memory than a limit you set (none by default), having grown past it: measured once a minute, the server's program and every process it started, as Task Manager adds them up | only says so |

**This computer's free memory** is looked at once a minute too: the memory the whole computer still has for
programs (Task Manager's *Available*), not one server's (that's the memory case above). When it falls under
**1024 MB**, Huragok writes one warning in the log: servers may slow down or crash, and closing other programs or
running fewer servers frees some. It only warns; it never restarts anything for it. It warns again only after the
computer has had more than 1127 MB available (a tenth over the limit) and fallen under it once more, so a computer
hovering around the line isn't warned about again and again.

1024 MB is a starting value, kept for now: a server uses about 2 GB once it has played a game (Project Reclaimer
0.10.12), so a computer running several may want a higher limit, and the default may change. `huragok setting
watchdog.min_free_mb 2048` sets another (`0`: never checked); it's on the window's Huragok page too.

`huragok setting watchdog.mode watch` makes the watchdog only say what it would have done. `huragok setting
keepalive.act false` does the same for the keepalive.

**Each case is a setting of its own:** `watchdog.dead`, `watchdog.no_joins`, `watchdog.stuck`, `watchdog.slow`,
`watchdog.very_slow` and `watchdog.memory`, each `watch` (only say so), `act` (restart after the game, or at once when
nobody is playing) or `actnow` (restart now, with 30 seconds' warning). The numbers each is judged by are settings too
([Huragok's own settings](#huragoks-own-settings)). For example, to restart a server that grows past 6 GB after its
game:

```
huragok setting watchdog.memory_mb 6000
huragok setting watchdog.memory act
```

**What a server played lately:** click a server on the Servers page, and under its folder is its **rounds record** of
the last 7 days, most played first: `Rounds, last 7 days: 37 · Team Slayer on The Pit 12 (14 on at most, 11 min) ·
…`, each map and mode with how many were on at most and how long a round ran, on average. Only rounds Huragok saw from
start to end count, and only counts are kept: no names. `huragok status --json` carries the same line.

The limit is for growth: a server that already uses more than `memory_mb` once it has settled (15 minutes after its
start, or after Project Reclaimer last started its game again, after a crash say) isn't restarted for it, and the log
says to set the limit above what a fresh server uses. Each server's memory
is in the watchdog's health line in the log every 15 minutes (`memory 2140 MB`).

A change is in force at once, on every server.

### Saying something to everyone

```
huragok say "Big Team Battle" Restarting for an update in 10 minutes
huragok say all Join our Discord: discord.gg/example
```

A `[Server]` line everyone on that server reads (with `all`, every server), sent as the server's own `say`, as an
admin's `!say` is. It names you as the host; `--by Alice` names someone else. With `all` it goes to 4 servers at a
time, then says how it went: `Sent to 5 of 6: Bravo didn't answer.` A server that's stopped, or whose console isn't
connected, is named with why.

**From the window:** on the Servers page, open a server that's up, type in **Say on Big Team Battle** and click **Send
to Big Team Battle**; or open the **Every server** row and use **Say on every server**. It names you as the host, and
how it went shows under the box and as a toast.

### Servers started some other way

A server Huragok didn't start (started by hand, or by another tool) is **watched, never started a second time and
never stopped**. Huragok never starts a server on a port that's already taken.

### When Huragok stops

`huragok stop` stops Huragok. **The servers keep running**, unwatched. When Huragok starts again, it picks every
running server back up without restarting it. "Huragok has stopped" comes once Huragok's process has ended, so a
script can replace or delete its program straight after (`huragok uninstall` waits the same way). On a Mac, Huragok no
longer keeps it awake once it has stopped ([Starting by itself](#starting-by-itself)).

---

## Ranks

Every player has one rank, the same on every server. From lowest to highest:

| Rank | Who | What they can do (by default) |
|---|---|---|
| player | everyone | `!help`, `!strikes`, `!stats`, `!season`, `!respawn` |
| member | regulars you trust | no vote can kick them |
| probationary moderator | moderators in training | moderators' looking commands; their acting ones become **requests** a moderator or admin confirms, even one you set to their own rank or below |
| moderator | | warn, mute, kick (for a day at most: `automod.moderators_kick_at_most`), strike, take votes away, `!promote` and `!demote` up to the rank below theirs |
| admin | | ban and unban, edit word rules and banned names, `!say`, `!passvote`, `!cancelvote`, `!restartserver`, the voice toggles |
| faculty | your own trusted staff | start and end seasons, make admins; admins on every server |
| host | you | everything. Given or taken **only** from Huragok's window or terminal on your own computer |

**Nobody acts on someone of their own rank or above.** The two exceptions: the host acts on anyone, and faculty act
on anyone but the host.

**Lifting is anyone's who may use the command,** whoever gave it. Anyone who may unban can lift any ban. Everything is
logged, so you can always see who lifted what. Nobody lifts what's on themselves.

**Giving ranks:**

```
huragok rank Alice moderator
huragok rank Alice member
huragok rank Alice player
huragok rank Alice faculty
huragok rank Me host
```

- `player` takes their rank away. Taking a rank down asks first.
- **Giving faculty or host asks an extra confirm.** They're the most powerful ranks. `--yes` confirms it for you.
- In the window: the Players page, open a player, **Set the rank**.
- In game: `!promote Bravo` and `!demote Bravo` move someone one step. `!admin add Bravo` (faculty) makes an admin.
- In Discord: `/huragok setup` → **Ranks** says which Discord roles are moderators, admins and so on, for what
  they do from Discord. Faculty there are people, picked one by one, never a role. Discord never gives the host rank.

**Who may use each command:** each command has its own rank, never shared with another. The Python version's come
over when you move. Change one:

```
huragok commands
huragok commands shuffle admin
huragok commands kick off
huragok commands shuffle default
```

- `huragok commands` lists every command, who may use it now, and its own default (`*` marks one you changed).
  Discord's own commands and buttons are there too, named as Discord shows them (`/note`, `/server-stop`).
- A rank (`everyone`, `member`, `probationary`, `moderator`, `admin`, `faculty`, `host`), `off` (nobody, you
  included), or `default` (its own again).
- **Each command's own rank is the one you gave it** in the rank review (`!shuffle`, `!team` and `!balance`
  moderators'; `!savegame`, `!cancelrestart` and `!sayall` admins'). **A new command you haven't given a rank yet is
  faculty only**, so nobody gets it by accident. `!source` is everyone's.
- Faculty may change a command's rank too, but only one set at or below their own rank, and never above it. Only you
  switch a command off or back on.
- In the window: **Moderation** → **Who may use each command**.
- In Discord: `/huragok setup` → **Commands**, for faculty away from your computer (and you, once your account is
  linked): pick a command, then who may use it. It offers only what that person may set, and each change goes on the
  audit feed.

---

## Project Reclaimer's roles

Project Reclaimer 0.10.10 and newer have **server roles**: Host, Admin, Mod and VIP, and up to 12 of your own. A role
shows on a player's name and decides what they can do on that server. Huragok keeps these in step with its ranks, on
every server:

| Huragok's rank | Their role on each server |
|---|---|
| member | VIP |
| probationary moderator | **Prospect** (a role of Huragok's: above VIP, below Mod) |
| moderator | Mod |
| admin | on the server's admin list (Admin) |
| faculty | **Faculty** (a role of Huragok's: above Admin, with everything admins can do) |
| host | Host |

**Huragok writes two role blocks** into a server's `dedicated.toml`, at the end, only once someone holds that rank:

```toml
# Kept by Huragok: its ranks as this server's roles. Delete this line to keep the block as your own.
[roles.faculty]
title = "Faculty"
rank = 35
can = ["preset:admin", "ban.temp:10080"]

# Kept by Huragok: its ranks as this server's roles. Delete this line to keep the block as your own.
[roles.prospect]
title = "Prospect"
rank = 15
can = ["preset:vip"]
```

The rest of the file stays exactly as you wrote it, line endings too. Delete the `# Kept by Huragok` line above a
block and it's yours: Huragok leaves it alone.

**A role changed on a server by hand** (an admin's own `/role`) counts as a rank change on every server: a role given
gives that rank; a role taken off takes the rank away. **Faculty and host are the exception:** they're given and taken
only in Huragok. A Faculty or Host role given on a server stays that server's own.

**Roles replace the vote-kick immune list.** On a server with roles, nobody is put on that list. On a server without
roles (older than 0.10.10), Huragok uses the admin and immune lists instead and warns: `roles-missing`, "it needs
updating".

---

## Word rules

Vergil reads chat for your word rules. A rule has a **name**, its **words**, and its **steps**: what each strike
does. Strikes count per rule.

```
huragok rules
huragok rules add slurs --words "word1, word2, word3" --steps "mute 1d, shadowmute 1d, kick 1h, ban"
huragok rules words slurs
huragok rules edit slurs --steps "kick 1h, ban"
huragok rules edit slurs --names-too yes
huragok rules move slurs up
huragok rules retire slurs
```

**Steps** are each strike's step in turn. The last step holds for every strike after it. The ladder climbs **mute,
shadow mute, kick, ban**. A step is one of:

| Step | What it does |
|---|---|
| `mute 1d` | muted for 1 day |
| `mute perm` | muted for good |
| `shadowmute 1d` | shadow-muted for 1 day: they aren't told, and nothing is said in game (what they say looks sent to them, but nobody else hears or reads it) |
| `shadowmute perm` | shadow-muted for good |
| `kick` | the server's own kick |
| `kick 1h` | kept off every server for 1 hour |
| `kick 1h + mute 1d` | kicked, then muted once they're back |
| `ban` | banned for good. Nothing comes after a ban. |

- `"mute 1d, shadowmute 1d, kick 1h, ban"`: the 1st strike mutes for a day, the 2nd shadow-mutes for a day, the 3rd
  kicks for an hour, the 4th and after ban.
- A mute on a mute still on adds its time to it: mutes stack.
- `"5: ban"` makes a step start at strike 5: `"mute 1d, 5: ban"` mutes for strikes 1 to 4, bans from the 5th.
- `report` means the rule only reports: no strike and nothing in game, just a ticket for your staff on Discord.
- `--names-too yes`: a player whose name holds one of the words is kicked as they join, until they change it.

Words are matched as whole words, through tricks like `b4dw0rd`. A word split over two lines, and a burst of lines,
count as one strike. Players read what happened in words: "strike 1 of 2".

**A rule with strikes is retired, never deleted:** its strikes stay on the record. A rule with none is removed.

In the window: **Moderation** → **Word rules**. As you type the steps, the window says what each strike would do.

**Settings for Vergil's word rules:**

```
huragok setting automod.enabled false
huragok setting automod.dry_run true
huragok setting automod.check_names false
huragok setting automod.forget_after_days 90
```

- `automod.enabled false`: Vergil reads nothing. The commands still work.
- `automod.dry_run true`: Vergil records what it would have done, and does nothing in game. Good for trying a new
  rule.
- `automod.check_names false`: names aren't checked.
- `automod.forget_after_days 90`: strikes older than 90 days stop counting (0, the default, never forgets).
- By default Vergil never catches admins, faculty or the host.

**In game,** admins can edit the rules too: `!banword badword slurs` adds a word to a rule, `!unbanword badword` takes
it off, `!changebanword` gives a rule new steps, `!rules` lists them. A new rule's ladder is typed in the ladder's
order, `mutes | shadow mutes | kicks | ban`: `!banword badword | 1d 7d | 1d | 1h 1d | 5 | slurs` mutes the 1st and 2nd
strikes, shadow-mutes the 3rd, kicks the 4th and 5th, and bans the 6th. The parts of before (`mutes | kicks | ban`, no
shadow mutes) still work. `!strike Bravo slurs` gives a strike by hand (for
what was said in voice, say).

### Banned names

Whoever uses a banned name is kicked as they join, until they change it. Whoever's on with it now is kicked now,
except someone of your own rank or above, and the ranks Vergil never catches (`automod.exempt_roles`), as at a join:
they're named to you as left on.

```
huragok names
huragok names ban "BadName" --note "impersonating staff"
huragok names lift "BadName"
```

In game: `!banname`, `!unbanname`, `!bannames`.

---

## Mutes, kicks and bans

**Everything reaches every server,** whoever gives it and wherever they give it.

| | What it does | Terminal | In game |
|---|---|---|---|
| **Warn** | a private warning, recorded (given as they next join, for someone away) | `huragok warn Bravo --reason "spawn killing"` | `!warn Bravo spawn killing` |
| **Mute** | nobody hears their voice or reads their chat. It follows them through rejoins and restarts. Someone away is muted as they join. A form can silence voice only or text only (the window, `--kind`, Discord's `/mute` and a ticket card's Mute); in game a mute is always both. | `huragok mute Bravo 30m --reason spam`, `--kind voice` | `!mute Bravo 30m spam` |
| **Shadow mute** | a mute they aren't told of: what they say looks sent to them, but nobody else hears or reads it (the server's Mod role and up read it, tagged). Its own command, moderators and up. | `huragok mute Bravo 30m --shadow` | `!shadowmute Bravo 30m spam` |
| **Unmute** | lifts a mute, on every server: one they left keeps its own copy, and is told too (or at their return) | `huragok unmute Bravo` | `!unmute Bravo` |
| **Kick** | with no time: the server's own kick (out 10 minutes, longer for repeat kicks). With a time: kept off every server that long (a moderator's a day at most, `automod.moderators_kick_at_most`). | `huragok kick Bravo 7d --reason cheating` | `!kick Bravo 7d cheating` |
| **Pardon** | lets a kicked player back now | `huragok pardon Bravo` | `!pardon Bravo` |
| **Ban** | banned for good | `huragok ban Bravo --reason cheating` | `!ban Bravo cheating` |
| **Unban** | lifts a ban (a name, an ID or an address; in game an address by its `@number` from `!bans`, never typed) | `huragok unban Bravo` | `!unban Bravo` |
| **Strikes** | their strikes; `--clear` clears them and lifts what Vergil gave | `huragok strikes Bravo --clear` | `!strikes Bravo`, `!pardonplayer Bravo` |

**A ban is for good. Anything with a time is a kick.** So `huragok ban Bravo 7d` is a 7-day kick.

**Mutes stack.** A mute given while one is on adds its time to it: an hour's mute on a day's leaves a day and an hour.
Nothing is refused for being shorter or lighter, so it's always your call. A server holds one mute a player, so what
it's given silences everything any of theirs does (a voice mute over a day's mute of both still silences both), and a
shadow mute over one they were told of is told: they know already. A lighter mute an admin gives on the server itself
(`/mute Bravo voice 5m` over a day's mute of both) is added to the rest, and the whole is put back there at once. A mute
given while they're away starts as they join, its time added to what's still on. A shadow mute is never in a server's Discord feed channel, nor is its
lifting: an unmute of someone whose last mute was a shadow one would tell them of it.

**The VPN block** (each server's `block_vpn`): who may join through a VPN anyway, on every server, and why an address
can or can't join. Never typed in game (what they name would be read by everyone there): from Discord, the window or
the terminal.

| | What it does | Terminal | Discord |
|---|---|---|---|
| **Let through** | a player (by their ID), an address or a range joins through a VPN on every server | `huragok vpn allow Bravo --note "a regular"` | `/vpnallow` |
| **Take back** | they meet the block again from their next join | `huragok vpn revoke Bravo` | `/vpnrevoke` |
| **Check an address** | which VPN list it's on, if any, on each server; allowed through; local; or a server refusing everyone because no list is loaded yet; and Huragok's own bans. The answer never names the address, nor a list's user, password or key in its web address | `huragok vpn check 203.0.113.5` | `/checkip` (only you read it) |

A server's VPN lists are looked at every ten minutes: one refusing everyone (no list loaded, `fail_closed` on) is
warned about in the window and on Discord; one blocking nobody, a list that couldn't be fetched, or one not fetched
for a week, in the window.

**Clearing strikes is its own act.** `pardon` lets someone back from a kick and leaves their strikes. `strikes --clear`
clears strikes (all of them, or one rule's with `--rule slurs`).

**A lift asks first:** `unmute`, `pardon`, `unban`, `strikes --clear` and `vpn revoke` in a terminal, as **Unmute**,
**Pardon**, **Unban**, **Clear strikes**, **Revoke VPN** and In force's buttons do in the window. `--yes` says yes for
you (a script with nobody to answer gets no, and nothing is lifted).

**Lists in game,** each with `@numbers` to act on: `!mutes`, `!kicks`, `!bans`, `!novotes` (an address's ban is "an
address (@3)" there: its address only in the window and on Discord). `!whois Bravo` shows a player's whole record.
`!said Bravo` shows what they typed lately (chat is kept 30 days).

**Probationary moderators' requests:** their `!mute`, `!kick` and the like become requests. A moderator or admin
types `!requests`, then `!confirm 3` or `!deny 3 not enough`.

**Notes and flags** (staff only):

```
huragok note Bravo
huragok note Bravo --text "warned about teamkilling in voice"
huragok note remove 3
huragok flag Bravo watch --reason "reported twice this week"
huragok flag Bravo watch --clear
```

`huragok note Bravo` with no text shows their rank, notes and flags.

---

## Findings

Vergil also notices things for staff to look at, on every server, and keeps each as a **finding**, with the chat
around it. They're on the window's **Moderation** page, and posted to Discord's staff channel once its findings feed
is on (`/huragok setup` → **What it does** → **Findings**).

| Finding | What Vergil noticed |
|---|---|
| **A call for staff** | a player asking for staff, or for help, in chat: "mods please", "are there any admins on", "need some help over here" |
| **An accusation** | a player asking staff to remove someone ("admin, ban zed please", "zed should be muted"), or saying someone cheats ("zed is hacking", "zed is using an aimbot", "there's a hacker on red") |
| **Kick votes** | 3 votes to kick one player within 5 minutes, from anyone; or two players each calling 2 or more against the other |
| **A kill burst** | 5 kills in 10 seconds of 3 different players: a highlight, not a misdeed |
| **An unusual kill rate** | 12 kills in 3 seconds of 6 different players: more than anyone plays |
| **The anti-cheat** | the server's own anti-cheat reporting a player |

- **Chat is read by the shape of a sentence, never a word in it:** "nice mod pack", "how do I votekick", "zed isn't
  hacking" and "help me grab the flag" are nothing, and neither is a command (`!calladmin` is its own). English only.
  Whoever is named is the player on that server with that name (or ID), when only one has it; "him" names nobody.
- **Once, not five times:** five people asking for an admin within two minutes are one finding.
- **Kills aren't counted in Infection- or SWAT-style games** (the mode or the server's name says infection, infected,
  swat or fat kid), nor team kills or suicides.
- **The chat around it:** up to 20 lines before it and 20 after it, within 2 minutes either side, from what Huragok
  keeps of chat. It says when some is missing (Huragok had only just connected, the chat was busy, or the link to the
  server dropped). **A finding posted to Discord is kept for good, with its chat; one never posted goes after 30
  days**, as chat does.
- **Unverified:** kill bursts and rates are read from who killed whom. Project Reclaimer 0.10.15 was seen sending
  its combat bots' kills on a test server here, but never two real players' (a test server can't have them fighting).
  Each such finding says so.

**Seen:** a finding's **Seen** (or **Mark all seen**) on the Moderation page; in Discord, `/clearfindings` with a
finding's number, a player, or `all` (faculty, until you give it to lower ranks; never typed in game, where what it
names would be read by everyone). It works both ways: a finding seen closes its Discord ticket, saying who saw it, and
**closing a finding's ticket in Discord** (Acknowledge, Close or Dismiss) marks the finding seen, by whoever pressed.
A ticket that only goes stale marks nothing.

**Acting on findings: off for each kind until you turn it on.** Only findings about a player's own play may act: kick
votes (on whoever called them, never the one voted against), kill bursts and rates, and the anti-cheat. Calls and
accusations never act. On the Moderation page, **Act on findings**: pick the word rule each one goes through, or **Report
only**. A finding then gives a strike on that rule, as Vergil's own: its steps (mute, kick, ban), the ledger, the
strike's card on Discord, never on an admin or faculty, only recorded while Vergil is in dry run. A rule with no
words is a ladder only strikes climb: make one for it (say `cheating`, `kick 1h, ban`). From the terminal:

```
huragok setting findings.act.anti_cheat 7
huragok setting findings.act.anti_cheat --clear
```

(7 is the rule's number, from `huragok rules`. A rule's number is never given to another, even once it's taken off,
so a finding whose rule is gone only reports.) A kill burst is good play as often as not: best left reporting.

---

## Team balance

Vergil can keep a server's teams even by head-count, without pulling people out of fights. **It's off for each server
until you turn it on:** the window's **Servers** page, the server's **Team balance: Vergil evens its teams**; or
`huragok server set Alpha team_balance on`.

- **When:** the biggest team has **2 more players** than the smallest team with anyone on it, and has had for **a
  minute** (someone rejoining moves nobody). An empty team is never filled.
- **Who:** one player at a time from the biggest team to the smallest: **a dead player first**, else the newest to
  join. They're told why ("You're moved to Blue team to even the teams (Red 6, Blue 4)."). Then it rests 15 seconds,
  so the next look sees the move, and moves another if the gap is still 2.
- **Never:** a server's own admins, anyone of the rank `balance.keep_rank` or above (admin by default: Huragok's admins,
  faculty and you; `huragok setting balance.keep_rank moderator` keeps moderators too), anyone on the keep list, or a
  player the Discord bot's Sides keep on their side (Sides would put them back). Nobody is moved twice in 5 minutes.
- **Not at all:** in a free-for-all, with fewer than two teams with players, while a game is starting or after it
  (Project Reclaimer refuses team moves then), or for a moment after someone joins, until their team is read.
- **On the ledger:** each move is Vergil's own ("to Blue team (team balance: Red 6, Blue 4)"), and Discord's server
  feed says it. With all of Huragok holding back (`dry_run`), moves are only recorded.
- **The keep list:** a player's **Never moved by team balance** switch (the Players page, on their card), the
  Huragok page's **Never moved by team balance** (the same list, as text), `!keepteam <player>` in game or
  `/keepteam` on Discord (puts them on it, or takes them off if they're on it, and says which; faculty, unless you
  lower it), or `huragok setting balance.keep "<player ID> <player ID>"`: whole player IDs, separated by spaces.
- **Unverified:** a dead player is one the server lists as down. Project Reclaimer 0.10.12 couldn't be seen saying
  so on a test server here (it needs a player to die); where nobody reads as dead, the newest goes.

**Balance once:** `!balance` (in game), `/balance` (Discord, the server picked), a server's **Balance teams once**
(the window) or `huragok balance Alpha` runs the same rules on that server until its teams are even (2 minutes at
most), without turning team balance on. **It acts at once on a gap of 2**, without the minute's wait (you've judged
the gap already); dead players first, the keeps, the rest and nobody twice in 5 minutes as ever. Moves are on the
ledger as yours, and you're told how it went. One at a time on a server: asked again while it's under way, you're told
whose it is, and they're told how it goes. Moderators and up.

**Project Reclaimer's own team settings.** 0.10.12 has its own, off by default, in a `[teams]` table of
`dedicated.toml` (`[defaults.teams]`, or a server's `[server.teams]`), marked experimental. Huragok reads them from the
server and never works against them:

| Its setting | What it does | Huragok's balance |
|---|---|---|
| `round_balance = true` | during a round, a dead player of a team 2 or more bigger respawns on the smaller one | **stays out of that server**: it does the same job itself. The Servers page says so beside the switch, and with Huragok's switched on too it's a warning (`balance-twice`): one of them is enough |
| `auto = "shuffle"` or `"balance"` | deals the teams before each team game (with 4 players or more) | leaves the lobby to it, and balances during the round |
| `joiners_to_smaller_team = true` | a joiner goes to the smaller team | works alongside it |

An event rule's `shuffle` keeps out of the first two as well: on a server with `round_balance` or `auto` its shuffle
is skipped, and its run says why (a random shuffle would undo the server's own deal).

**Not Project Reclaimer's `balance`.** The console's own `balance` (and the players' vote to balance) deals
*everyone* onto the teams again by skill. Huragok's moves one player at a time and only when the head-counts are 2
apart. Huragok never sends Reclaimer's.

---

## Event rules

**WHEN** something happens on a server, **ONLY IF** every condition holds, **THEN** a few steps, in order: say
something, tell someone, post to Discord or message a player there, open a poll, show a panel on every player's
screen, shuffle the teams, kick or mute a player, mark them, count something; and, for a rule alone, change what plays
or the server's live settings, call or answer a vote, save, or restart the server. **OTHERWISE** steps run when the
conditions don't hold. Vergil carries them out on the servers each rule runs on.

**A rule's kick or mute isn't moderation.** It's logged (the player's record, the feeds, the rule's runs: "removed by
rule …"), and moderation never acts on it: no strike, no step on a ladder, nothing kept off or in force, nothing to
lift or appeal, and nothing later is harder because of it. A rule's plain `kick` keeps nobody out (the console's `kick
<ID> 0`): a player kicked for their name can come straight back under another. A rule **never bans**.

**The safeties** (each guards against a mistake; none limits what a rule does):

- A rule **never kicks, mutes or moves staff**: moderators and above, and anyone with the server's own admin flag. The
  step is skipped and its run says why.
- A rule that kicks or mutes (or, from now on, moves) a player needs **a condition about the player**: their name, ID,
  rank, a mark, their numbers… `WHEN join THEN kick` alone is refused, as it would empty every server.
- A new rule that kicks or mutes, or changes what plays, a live setting, a vote or the server itself (below), **starts
  switched off**: try it, then turn it on.
- **Try it** names who on that server now the rule would hit.
- **What plays and the live settings** are a rule's to change alone: the window, the terminal, Discord and Huragok itself
  never change them. A rule changes them **through the console only, never a file** (the server's `dedicated.toml` stays
  yours), and each such step was **checked on a Project Reclaimer version** (0.10.15): on a newer server, or one whose
  version isn't known yet, the step is skipped, its run says why, and it's sent again once it's checked there.
- A rule **restarts a server only through the Superintendent** (its settings checked, then its state saved, as every
  restart): a restart on purpose, so no `down` rule fires. A restart step on a `server_started` or `server_restarted`
  rule is refused (it would restart the server each time it starts).
- **Never in a rule:** a join password (`joins closed` does the job, and a password in a rule's words would show in its
  read-back, its runs and the logs), `quit`, `reload` (it applies whatever the file holds now, even half-edited), or any
  command typed in full.

The limits are the rules' own to make: a rule's marks and counters (below) say who may do what, how often.

Three editors change the same rules, each checked whole before it's kept (what's wrong is said as a sentence, and
nothing is half kept):

- **The window:** **Moderation** → **Event rules**.
- **A terminal:** `huragok event-rules` (below).
- **Discord:** `/huragok setup` → **Event rules**, for **faculty** only ("that is the point of the faculty rank").

At most **128 rules**, an import's too (those past it are left out, and the import says so). A rule turned off is kept
and never fires. Vergil's mode counts on each server: where it's off no rule runs, and where it's a dry run a rule's
steps are only recorded.

### Starting from a template

Each template is a whole rule, on every server, to keep as it is or change before or after it's kept. **Each starts on
or off as it's added** (the Starts column; the pickers say "(starts off)"): turn one on in the list once it's as you
want it, or add one that starts on switched off. A template that posts to Discord needs its channel first: one the bot
can post in, picked from the list (in the window and Discord), or `--channel #name` in a terminal.

| Template (its key) | What it does, once on | Starts |
|---|---|---|
| `welcome` | tells each player who joins, privately, where they are and that `!help` lists what they can use | on |
| `members-back` | says in chat when a member (or higher) joins, once in 10 minutes for each | on |
| `staff-on-duty` | says in chat that a moderator or above has joined | off |
| `weekend-hello` | on Saturdays and Sundays, a private hello for each player who joins | off |
| `game-start` | says the game type and map as each game starts | on |
| `game-end` | thanks everyone as each game ends | on |
| `ballot-open` | on a playlist server, a nudge to vote as the vote on what's next opens | on |
| `shuffle-team-games` | shuffles the teams as a game with "team" in its type starts with 4 or more on **and its teams 2 or more apart**, and says so. Check its gap before you turn it on | off |
| `first-kill` | says who scored a game's first kill, and on whom | on |
| `kills-25` | says when a player reaches 25 kills in one game | on |
| `big-medals` | says each Killtacular or better, and each Running Riot or better | on |
| `perfection-everywhere` | a Perfection, said on every server | on |
| `betrayal-to-staff` | tells staff privately when a player kills a teammate | on |
| `kick-vote-to-staff` | tells staff privately, and posts to Discord, when a vote to kick someone is called | on |
| `staff-on-reminder` | every 20 minutes, while staff are on, names them | off |
| `rules-reminder` | your house rules every 45 minutes while someone's on (put your own in it) | off |
| `discord-invite` | your Discord's invite every hour while someone's on (put your own link in it) | off |
| `game-night` | at 20:00 on Fridays, says game night has started | off |
| `low-frame-rate` | under 30 frames a second: staff told privately, players told it's been seen | on |
| `frame-rate-back` | tells staff when the frame rate is back to 55 or more | on |
| `full-server` | thanks the players when every slot is taken | on |
| `quiet-server` | when fewer than 3 are left on, asks those there to bring a friend | on |
| `busy-to-discord` | posts to Discord when 8 or more are on | on |
| `full-to-discord` | posts to Discord when every slot is taken | on |
| `empty-to-discord` | posts to Discord when the last player leaves | off |
| `outage-to-discord` | posts to Discord when a server's been down 2 minutes without being stopped on purpose | on |
| `back-up` | tells staff on the other servers, and posts to Discord, when a server's back after an outage | on |
| `hourly-status` | every hour, posts each server's count and what it's playing | off |
| `name-guard` | kicks anyone who joins under a name that belongs to someone else (put the name and its owner's player ID in); nobody is kept out | off |
| `kick-vote-wars` | no kick vote on whoever tried to kick you for half an hour, nor a second kick vote on the same player for an hour: the vote is cancelled and its caller told how long is left | off |
| `first-time-hello` | says in chat when someone joins any of the servers for the first time | on |
| `hundredth-visit` | says in chat when a player joins for the hundredth time | on |
| `gg-back` | says gg back when a player says gg or good game, at most once a minute | off |
| `holiday-hello` | from 24 to 26 December, a private "happy holidays" for each player who joins | off |
| `kills-today` | counts each player's kills today (back to 0 at midnight) for other rules: `{count:kills_today}`, or `counter kills_today killer daily 50` | on |
| `kick-vote-wars-gate` | as `kick-vote-wars`, but the call is turned down at the vote gate before anyone sees it, and its caller can call again. Needs the gate in the server's file (below) | off |
| `full-server-name` | every minute, renames the server live to say how many are on; its own name back at the next restart | off |
| `late-night-weights` | from 23:00 to 06:59 on a playlist server, Slayer weighs 10 on the ballot and Infection 0; the rest of the day both go back to the file's weights (put your own in) | off |

### What a rule is made of

Each block below is a line in a terminal and in Discord's form (the window has a form for each). A server is named by
its name; a channel by `#name`, one the bot can post in.

| WHEN (one) | Line |
|---|---|
| a player joins, or leaves | `join`, `leave` |
| a player earns a medal: any, or one of the game's names | `medal`, `medal Double Kill, Killjoy` |
| the first kill of a game (seen from its start) | `first_kill` |
| a player reaches so many kills in a game | `kills_reached 25` |
| a player kills a teammate | `betrayal` |
| a player calls a vote: any, or one kind (the caller is "the player") | `vote`, `vote kick` |
| a game starts, or ends; a playlist's vote on what's next opens | `game_start`, `game_end`, `ballot` |
| the frame rate falls under, or is back to | `frame_rate_under 30`, `frame_rate_back 55` |
| the server's been down so many seconds (never a stop on purpose); it's back | `down 120`, `back` |
| the server fills up; the last player leaves | `full`, `empty` |
| the count reaches, or falls under | `players_up_to 8`, `players_under 3` |
| every so many minutes (each server's clock from when it was first seen up) | `every 30` |
| at set times: minute, hour, day, month, weekday (a time missed by a few minutes, Huragok held up or starting again, is said late, once) | `at 0 20 * * 5` |
| a player's chat line holds any of these words: whole words, disguises undone as word rules undo them (`word*`, `*word*` too); a command (`!word`) isn't chat. Never a strike | `chat gg, good game`, `chat team: gl hf` |
| a player's first time on any of the servers; back after so many days away; under a name they've never used here | `first_join`, `back_after 30`, `new_name` |
| a player has been on this long (once a visit) | `on_for 60` |
| a player dies (`{killer}`: who killed them); dies by their own hand or a fall | `death`, `suicide` |
| a player's team changes | `team_changed` |
| a player is given a rank (any, or one); their rank is taken | `rank_given`, `rank_given member`, `rank_taken` |
| a player links their Discord | `linked` |
| the anti-cheat reports a player (`{reason}`: what it said) | `cheat` |
| the server is started; restarted on purpose; an update waits for its game's end | `server_started`, `server_restarted`, `update_waiting` |
| a counter reaches a number (below) | `counter kills_today killer daily 50` |
| a vote ends: passed, failed or cancelled (any, or one); of one kind, or any (the caller is "the player"; one the console called is "the server") | `vote_ended`, `vote_ended passed kick` |
| the server turns a player away as they join (`{reason}`: its words) | `refused` |
| a team's score reaches a number (`{team}`: which) | `team_score 50` |
| a poll is decided: any outcome, or won by one answer (`{answer}`: the answer that won) | `poll_answered`, `poll_answered Slayer` |
| a player's call for a vote waits at the **vote gate** for an answer (any, or one kind; caller and target named by their player IDs). Only on a server whose file has the gate on: below | `vote_gate`, `vote_gate kick` |
| a `reclaimer-bot` joins the server's chat, or leaves it: any bot, or one by its name (`{bot}`, `{bot_id}`; on a leave `{reason}`: kicked, banned, lost its role, or left). **A bot isn't a player:** below | `bot_join`, `bot_join DJ1`, `bot_leave`, `bot_leave DJ1` |
| a player presses a button on a panel (below): any panel's, one panel's, or one button of it, by its label (`{panel}`, `{button}`; the player is whoever pressed it) | `panel_press`, `panel_press news`, `panel_press news Yes` |

| ONLY IF (up to 8, all of them) | Line |
|---|---|
| so many players are on this server (or one named) | `players 1-16`, `players 4-128 on Alpha` |
| someone of a rank or above is on any server, this one or the others; or nobody is | `staff_on moderator any`, `staff_off admin here` |
| the player has a rank (or above) | `player_rank member`, `player_rank member+` |
| the player's kills for each death this game, with at least so many kills | `kd 2.5 10` |
| it's one of these days; it's between two times (past midnight is fine) | `day sat sun`, `time 18:00-23:59` |
| the frame rate is under | `frame_rate_under 40` |
| the map's or game type's name has these words | `map guardian`, `mode team` |
| a server is up, down, full or empty | `server_is up Alpha` |
| this server's teams are uneven: the biggest team has at least so many players more than the smallest with anyone on | `teams_uneven 2` |
| the condition doesn't hold | `not <any condition>`, as `not player_id <ID>` |
| any one of several holds (a line `any_of`, then a line `or …` for each; one level) | `any_of` / `or first_time` / `or not linked` |
| the player's name is this (any case; `*` at either end is anything); has these words | `name_is John Halo`, `name_is *halo*`, `name_has halo` |
| the player is one of these (their player IDs, as their record shows them) | `player_id <ID>, <ID>` |
| a mark (below) is on the player, or a pair | `marked regulars player`, `marked kick_voted player+target` |
| the player's first visit; their visits (this one counted); first seen so many days ago | `first_time`, `visits 100-`, `known_for 30` |
| the player has linked their Discord; is on a team; is alive | `linked`, `team red`, `alive` |
| the player's numbers this game, as the server counts them | `kills 10-`, `deaths -5`, `betrayals 3-`, `suicides 2-` |
| the player is muted here; their strikes in force (read only: a rule never changes them) | `muted`, `strikes 1-` |
| a counter is in a range | `counter kills_today killer daily 10-` |
| a chance: 1 to 99 in 100 | `chance 25` |
| today is from one day of the year to another (past New Year is fine), in the rule's zone | `date 12-24..12-26` |
| the server's phase now | `phase lobby` (`voting`, `countdown`, `loading`, `in_game`, `post_game`) |
| so many on a team now | `team_size red 4-` |
| for a vote: the rank of the player voted against | `target_rank member+` |
| the player's service tag | `tag ABC` |
| the player's device, as `players` names it: its fingerprint, or `none` for a player the server has none for | `device <fingerprint>, <fingerprint>`, `device none` |
| a team's score now; how far the leading team is ahead of the next (team games only) | `score red 40-`, `score_gap 10-` |
| the next game's map or mode has these words (as the server's status says it) | `next_is guardian` |

A range is `10-` (10 or more), `-5` (5 or fewer), `3-8`, or one number. A vote names its target by name and the tag
the server adds (its engine number's first three digits), which tells two players of one name apart; only two sharing
both can't be told apart, and then a condition or mark about the target doesn't hold. The vote gate names both by
their player IDs.

| THEN (1 to 8, in order) | Line |
|---|---|
| say to everyone: on this server, every server, the others, or one; in a colour of its own (`#RRGGBB`, last before the colon). The server refuses colours too dark to read, and reds, oranges and golds (they pass for the game's own warnings): those it was seen to refuse are refused as a rule is kept, and one it refuses later is said in the run | `say: …`, `say every: …`, `say others: …`, `say on Alpha: …`, `say #33aaff: …` |
| say the next of several, in turn, each time | `say_in_turn: one \|\| two \|\| three` |
| tell the player, privately | `tell_player: …` |
| tell each staff member of a rank or above, privately | `tell_staff moderator any: …` |
| post to Discord (no one is pinged; a player's name in it can't format the post) | `post #staff: …` |
| wait (300 seconds at most) | `wait 10` |
| shuffle the teams (in a lobby or a round; never on a server that deals or evens its own teams, below); move the player | `shuffle`, `move_player blue` |
| cancel the vote | `cancel_vote` |
| kick the player, who may come straight back; kick them and have the server keep them out a while | `kick: <reason>`, `kick_for 10m: <reason>` |
| mute the player on this server: voice, text or all; for a while, or as long as the server keeps it (skipped if they're muted already: a rule never shortens a mute, and never unmutes) | `mute voice 10m: <reason>`, `mute all: <reason>` |
| say one of several, picked at random | `say_random: one \|\| two \|\| three` |
| a staff note on the player's record | `note: …` |
| balance the teams once, as `!balance` does | `balance` |
| a voice key on this server, as the voice toggles switch it, back by itself after a while | `voice global off 10m`, `voice team on` |
| count: add, take away, or set | `count kills_today killer daily +1`, `count night server = 0` |
| mark a player or a pair, for a while or for good (`here`: this server only); take a mark off | `mark kick_voted player+target 1h`, `mark regulars player`, `unmark regulars player` |
| open a poll on this server, 10 to 300 seconds, 2 to 6 answers (a `poll_answered` rule acts on the answer that won: an answer **never runs a command**, so none may hold a `\|`). One asked while a vote or poll is on screen waits its turn: its run says queued | `poll 60: Next one? \|\| Slayer \|\| Oddball` |
| a Discord direct message to the player, from the bot, if they've linked their Discord (nothing otherwise: the run says so); nobody pinged | `dm: …` |
| **What plays** (each checked, below): set the next game without ending this one, or take it off the queue; add a game to the queue, or clear it; play a game now (set next, then this game ended); the rotation's next now (the queue stays); this game again; end the round, or the game | `next_map Guardian Slayer`, `next_map Last Resort \|\| Capture the Flag`, `next_map clear`, `queue_add …`, `queue_clear`, `load Guardian Slayer`, `next`, `replay`, `end_round`, `end_game` |
| **Votes:** call one (`endround`, `endgame`, `shuffle`, `balance`, `playlist`, or `kick` against the player: never staff, and only with a condition about them); pass the one under way | `start_vote endround`, `start_vote kick`, `pass_vote` |
| **The vote gate**, for a `vote_gate` rule: let the call through, or turn it down (nobody but its caller sees anything, they read the reason, and they may call again). No `wait` before the answer: the gate waits 5 seconds at most | `allow_vote`, `deny_vote: <reason>` |
| **Forge**, on a Forge game until the next one: `gravity` (10 to 500 per cent, or off), `noclip`, `walls`, `guardians`, `respawn`, `pause`, `freezeai` (on or off), `sky` (a name, or off), `atmosphere` (`fog=off`, or off). The server takes any value, so Huragok checks them | `forge gravity 50`, `forge noclip on` |
| **Live settings** (the restart switch, below): the server's name (placeholders filled in), its ping limit, how many teams, whether new players get in, a ballot weight (a map's, a game type's, or a map in a mode's; 0 to 10, or `reset` to the file's) | `server_name: {server} ({players}/{slots} on)`, `max_ping 150`, `max_ping off`, `team_count 4`, `joins closed`, `weight map Guardian 10`, `weight gametype Oddball reset`, `weight game Guardian Slayer 5` |
| save the server's state; save the Forge map being played, always as `rule-<name>` so a rule never writes over your maps (no name: the date and time) | `save_state`, `save_forge`, `save_forge Night build` |
| restart the server once nobody is on, or once this game ends, through the Superintendent | `restart_when_empty`, `restart_after_game` |
| **A panel** on every player's screen on this server (below): its id, then, each left out for the server's own, where (`top`, `side`, `center`), a colour (`#RRGGBB`, or `color off`), how long (`30s`, `5m`, or `stays` until it's hidden) and a progress bar (`progress 40`, `progress {count:votes}`, clamped to 0-100, or `progress off`); after the colon its title, up to 4 lines and up to 6 buttons, **labels only** | `panel news side #33aaff 30s progress 40: Tonight on {server} \|\| Next: {next} \|\| buttons: Yes, No` |
| change a panel showing (only the parts given: the rest stay as they are; its lines and buttons after a colon); hide it | `panel_update news progress {count:votes}`, `panel_update news: A new line \|\| buttons: Yes, No`, `panel_hide news` |
| **OTHERWISE**: any step above, after `otherwise:`, among the THEN lines (up to 8) | `otherwise: mark kick_voted player+target 1h` |

A map or mode with a space in it is written with `||` between them (`Last Resort || Capture the Flag`), and a map with
a space in it and no mode with `||` after it (`next_map Last Resort ||`: in the mode played now); a mod's map as
the server names it (`workshop:<item>/<map>`). A map or mode the server doesn't have is refused by the server, in its
own words, said in the run (and a `load` then doesn't end the game).

**The vote gate is yours to turn on, by hand.** Project Reclaimer holds players' vote calls for an answer only when
the server's `dedicated.toml` says so; Huragok never writes it. Add this (in `[defaults]`, or a server's own block):

```toml
[defaults.votes.gate]
enabled = true
timeout_ms = 5000
default_allow = true
```

The server takes it at its next reload, by itself. Every editor says when a rule on the gate runs on a server whose
file hasn't it. A call no rule answers is let through at once (where Vergil is on; in a dry run, the server's own
`default_allow` decides after its 5 seconds), and a call takes one answer: a second rule's is skipped and said.
Without the gate, `cancel_vote` on a `vote kick` rule still works, but everyone sees the vote called and cancelled, and
its caller waits before calling another.

**Live settings and restarts.** A rule changes the server's name, ping limit, teams, joins or weights live, never in
its file. Each rule that does has its own **restart switch**, on as it starts: at the server's next start or restart,
what each setting was before the rule first changed it goes back (asked of the server as it changes; a weight's from its
last status). Off, the rule's change is kept through restarts: Huragok sets it again after each start or restart,
whether or not the server's saved state carried it. In its lines it's `restart reset` or `restart keep` among the
limits; in the window, a tick box beside them. What goes back, or is set again, is kept while Huragok runs (a Huragok
restart in between forgets it).

**Bots and panels** were checked on Project Reclaimer 0.10.15 (a test server with a real `reclaimer-bot`, 29 December
2026), and, as every step that changes what plays, they're read and sent only on that version or an older one: on a
newer server, or one whose version isn't known yet, their rules don't fire there (said once in the log) and their
steps are skipped and said in the run. They change nothing about the game, so a rule with one starts on.

- **A bot isn't a player.** It has no slot, team, score or vote, and a step or condition for a player is refused on a
  bot's rule (`kick`, `mute`, `tell_player`, a mark or a count on the player, `name_is`…): the server would refuse
  most, but its `mute` reaches a bot, and a rule never acts on your own tool. What a bot says in chat is never
  moderation's (no strike, no finding, kept in no chat history) and never sets off a `chat` rule. A bot with no role
  that lets it run is turned away with no event, so no rule sees it.
- **A panel's buttons are labels only, never a command.** Project Reclaimer can give a button a command, run as
  whoever presses it with everything their role allows, past every safety here (a `password` included). So a rule's
  panel shows labels, a label with `=` in it is refused, and a press comes back as `panel_press` for a rule to act on,
  through every safety. A placeholder that brings a `=` into a label has it made a `-`. A server shows 4 panels at most:
  a fifth is refused in the server's words, said in the run. Showing a panel again with an id that's up replaces it
  whole. The server's limits: an id of 16 characters (`News` and `news` are two panels), a title of 40, a line of 80; a
  longer one is refused as the rule is kept, and one its placeholders make longer is cut to fit. A title its
  placeholders fill in to nothing isn't sent (the run says so), and a line or label that does is left out, since the
  server refuses the whole panel for an empty one.
- **`panel_press` is built from Project Reclaimer's docs**, which name the event and not its fields, and nothing but a
  person at a game can press a panel: Huragok reads a press by whoever pressed it, the panel's id, and the button by its
  label or its place among the buttons the rule showed. It's to be confirmed with a real press, in a short session with
  the host; until then, a rule on it may not fire.

**Marks** have a name and are on a player, or a pair (who it's on, then whom it's about): `player`, `target` (a
vote's), `killer`, `victim`, or two joined by `+`. A mark lasts its time or for good, and counts on every server unless
`here`. **Counters** have a name, whose they are (`player`, `target`, `killer`, `victim`, `server` or `all`) and when
they go back to 0 (`daily`, in the rule's zone; `each_game`; or never, said by leaving it out). Every rule naming one
counter counts it the same way. Every rule hearing one event judges its conditions as things were when it came, then the
steps run in the list's order: a rule that marks never trips one that checks for the mark on the same vote.

Both carry on across restarts, go with an export's settings and come back with an import. `huragok event-rules marks`
(and the window's list) shows each mark, whom it's on and about, and how long it has left, and lifts one; the counters'
values too.

```
name       No kick vote wars
WHEN       vote kick
IF         any_of
or         marked kick_voted_by player+target     the one they're voting against tried to kick them
or         marked kick_voted player+target        they already voted against this one
THEN       cancel_vote
THEN       tell_player: You can't call a kick vote on {target} yet ({left} left).
OTHERWISE  mark kick_voted player+target 1h
OTHERWISE  mark kick_voted_by target+player 30m
```

**Uneven teams never act by themselves.** A rule with `teams_uneven` is always made **switched off**, however it was
asked for: set its gap (the number: 2 means 6 against 4 is uneven and 5 against 4 isn't), keep it, then turn it on in
the list (`huragok event-rules on <rule>`). It reads the teams from the server's last list of who's on, so it never
holds in a free-for-all, with fewer than two teams with players, or while someone's team isn't known yet. A rule you
change keeps its on or off.

**Limits:** not again for so many seconds on a server for the same player (the server, for a trigger with no player),
and at most so many times an hour on each server, or none: `cooldown 30, per_hour 60` (`per_hour none`, or 0: no most), and for
a rule that changes a live setting, its restart switch: `restart reset` or `restart keep`. They're
the rule's own, and count its OTHERWISE runs too. Moments start at 0 seconds and 120 an
hour, the rest at 30 and 60. **Times** are this machine's clock, or a rule's own zone: `zone Europe/London`. When the
clocks change, a set time of day (`at 30 1 * * *`) comes once as cron has it: on the night they go back, the first
01:30 only; on the night they go forward over it, as they go forward. One with a star in its minute or hour
(`at */15 * * * *`) goes by the clock as it reads.

**What a message can fill in:** `{server}`, `{players}`, `{slots}`, `{map}`, `{mode}`, `{staff}` (staff on any
server, or "none"), `{time}`, `{date}`, `{fps}` and `{rule}` always; `{player}`, `{target}` (a vote's), `{victim}`,
`{killer}`, `{medal}`, `{kills}`, `{down}`, `{reason}` (the anti-cheat's words, or why the server turned a player
away, or why a bot left), `{words}` (what a chat trigger caught, as you listed it), `{answer}` (the answer that won a
poll), `{bot}` and `{bot_id}` (a bot that came or went), `{panel}` and `{button}` (a panel's button pressed) where the
trigger has them; the player's `{player_id}`, `{rank}`, `{team}` (a `team_score`'s team when there's no player),
`{deaths}`, `{kd}`, `{visits}` and `{first_seen}`; `{next}` (the next game, once the server's status has said it);
`{left}` (how long the mark a condition found has left); and `{count:<name>}`, a counter's value. A rule never repeats a player's whole chat line. Any other word in braces is refused. A line its placeholders fill in to
nothing (a vote's target on a join) isn't said, and its run says so. At most 20 lines a server in a
minute, across every rule; more are dropped and said.

### Trying a rule

**Try it** shows what each step would say or do on a server whose console is connected, now: who'd be told, what
they'd read, where a post would go. A trigger's player is made up ("Example Player"), and its conditions and limits are
left aside. A rule that kicks, mutes or moves a player (or calls a kick vote on them) also says who on that server now its
conditions would pick out (and any staff it never touches). A rule on the vote gate has no real call to answer, so its
answer says so; its other steps show as usual. **Nothing is sent.** **Send it once** then does exactly that, for real, kept as a test run that never counts
toward the rule's limits (a tell to the made-up player is refused by the server). A dry run waits 15 minutes for it. It
shows a rule's OTHERWISE steps too, but sends only its THEN steps.

### In a terminal

```
huragok event-rules
huragok event-rules templates
huragok event-rules add --template welcome
huragok event-rules add --template full-to-discord --channel #staff --off
huragok event-rules add Server full --when full --if "players 2-16" --then "say: {server} is full, thanks!" --limits "cooldown 600"
huragok event-rules show "Server full"
huragok event-rules edit "Server full" --then "say: Full house!" --then "post #staff: {server} is full"
huragok event-rules edit "Server full" --if none --on-servers "Alpha, Bravo"
huragok event-rules off "Server full"
huragok event-rules move "Server full" up
huragok event-rules try "Server full" Alpha
huragok event-rules try "Server full" Alpha --send
huragok event-rules remove "Server full"
huragok event-rules add "Not the real John Halo" --when join --if "name_is John Halo" --if "not player_id <ID>" --then "kick: You are not the real John Halo, change your name" --limits "cooldown 0"
huragok event-rules edit "No kick vote wars" --then cancel_vote --then "otherwise: mark kick_voted player+target 1h"
huragok event-rules marks
huragok event-rules unmark 3
```

- A rule is named by its number or its name. `--if` and `--then` are given once for each line, and replace all of a
  rule's conditions or steps; `--if none` takes them all away. An `any_of` is an `--if any_of`, then an `--if "or …"`
  for each; OTHERWISE's steps are `--then "otherwise: …"`. `--off` adds a rule switched off.
- `marks` numbers the marks; `unmark <number>` lifts one (asked first).
- `show` reads a rule back in words, then as the lines that make it (each in quotes that paste back into the shell:
  single ones where a line holds a `"`, a `$` or the like), then its last runs. Given back to `edit`, those lines change
  nothing. `show <rule> --json` writes it as a file `add --file` and `edit --file` read.
- `--channel` points every post of the rule there, OTHERWISE's too. `--on-servers` takes servers' names, `all`, or
  `nowhere` (no server: as `show` writes it of a rule with every server unticked, or its servers removed).
- `try` names the server last; with only one whose console is connected, it may be left out. `--send` asks first
  (`--yes` says yes). `remove` asks too.
- `huragok rules` is the **word rules**' (above); the event rules are `huragok event-rules`.

### In Discord

`/huragok setup` → **Event rules**: every rule (25 a page), on or off; the templates; **A rule from scratch** (a form
of the lines above). A rule's page reads it back with its last runs, and has **Turn on**/**Turn off**, **Up**, **Down**,
**Change its lines** (a form, filled with what it has), where it runs, where its posts go (Discord's own channel list),
**Try it on a server** (the dry run, shown only to you) with **Send it once**, and **Remove** (asked first). A post's
channel is picked on the page, for every post of the rule, OTHERWISE's too; a form's `post:` line keeps it, and a post
that goes to another channel (a rule made in the window or a terminal may post in two) is written with it
(`post #logs: …`). OTHERWISE steps are `otherwise: …` lines in the THEN box. A page longer than Discord shows says where
the rest is read. What faculty change is on the audit feed.

---

## Voice toggles, interval messages and the rest

### Voice toggles (admins, in game)

| Command | What it does |
|---|---|
| `!toggleglobal off 10m` | global voice (V, everyone hears) off on this server for 10 minutes, then back on by itself |
| `!toggleteam off` | team voice (B) off until switched back |
| `!toggleproxy on` | proximity voice (N) on |
| `!togglevoice` | all voice off for 10 minutes; typed again, back on now |

A toggle changes the voice keys in that server's own block of `dedicated.toml`, and the server applies them within
seconds. When its time is up the old values go back, even if Huragok restarted meanwhile.

### Interval messages

Lines said to everyone on a server, every so often. **They're event rules** ([Event rules](#event-rules)): each
interval's messages, on every server or on one, are one timer rule named "Interval messages, every N minutes" (",
on Alpha" for one server's), WHEN `every N`, ONLY IF someone's on, THEN `say_in_turn` of its messages. **They're
listed, changed, turned off and removed where every rule is**: the window's **Moderation** → **Event rules**,
`huragok event-rules`, or Discord's `/huragok setup` → **Event rules**. One shortcut adds one from a terminal:

```
huragok messages add "Join our Discord: discord.gg/example" --every 30m
huragok messages add "Big Team night on Fridays!" --every 1h --server "Big Team Battle"
huragok event-rules show "Interval messages, every 30 minutes"
```

- Without `--server`, a message goes on every server.
- Messages with the same interval **take turns**: those for every server among themselves, and those for one server
  among themselves (each group keeps its own turn, on the same clock).
- A message goes only while players are on. A missed one isn't made up later.
- **Once a minute at most, once a week at least:** `--every 1m` to `--every 7d`, in whole minutes (`90s` is every
  2 minutes). A bare number is minutes, as a rule's `every 90` is: `--every 90` is every 90 minutes.
- A message can fill in what's true as it's said: `{players}` and `{slots}` (who's on and how many fit), `{server}`,
  `{map}`, `{mode}`, `{time}`, `{staff}` (staff on any server, or "none"), `{fps}`. `Join us! {players}/{slots} on
  {server}` might say `Join us! 6/16 on Big Team Battle`. Any other word in braces is refused, so a typo can't slip
  through.
- `messages add` puts the message last in its interval's and server's rule (up to 20 messages a rule), or makes
  that rule when there's none with room. To change a message, change its rule's `say_in_turn` line (in the window's
  form, or `huragok event-rules edit "Interval messages, every 30 minutes" --then "say_in_turn: one || two"`); its
  interval is the rule's `every`, its server where the rule runs. `huragok event-rules off` and `remove` work on them
  as on any rule.
- There's no separate list of them any more: every message you had is in these rules.

### Other in-game commands

- `!novote Bravo 10m spamming votes`: they can't call votes (any vote they call is cancelled). `!allowvote Bravo`
  gives them back.
- `!respawn`: a player stuck in a team game respawns themselves. An admin can name a player: `!respawn Bravo stuck`.
- `!say <text>`: a `[Server]` line for everyone (admins).
- `!passvote` and `!cancelvote`: pass or end the vote under way (admins).
- `!restartserver`: restart this server after the usual countdown. `!restartserver 7m` counts down 7 minutes;
  `!restartserver gameover` waits for the game to end (admins). `!restartserver off` calls it off, the same as
  `!cancelrestart` (and with its rank).
- `!players`, `!players all`: who's on, with `#numbers` and `@numbers`.
- `!shuffle`: Project Reclaimer deals the players onto the teams again, at random, in even sizes. It needs a team
  game and two players.
- `!team Bravo blue`: moves a player to a team (red, blue, green, orange, purple, gold, brown or pink), on whichever
  server they're on. The game says in chat whether it went: it won't empty a team mid-round.
- `!savegame`: saves this server's game now, as a restart does first. With `restore_state` on, it carries on from
  there after a restart.
- `!cancelrestart` (or `!restartserver off`, whichever you remember): calls off this server's restart: the countdown,
  or the one planned after this game (`!restartserver gameover`).
- `!sayall <text>`: a `[Server]` line on every server.
- `!players team:red`, `!players server:alpha`: who's on by team, service tag (`tag:`), server or ID's start
  (`id:`); a name a typo away is found too.
- `!source`: where Huragok's source is, and its licence (everyone). The link is the original Huragok's source unless
  you set another (`huragok setting source.url "https://..."`, as a modified Huragok does). Discord's `/source` gives
  the credits too: who made Huragok, ONI RCON's credit, rcburke92's, and Microsoft's notice for the Halo lines.
- `!help` lists what you may type. `!help mute` explains one.

- `!balance`: evens this server's teams once, as [team balance](#team-balance) does: one player at a time, dead
  players first. It isn't Project Reclaimer's own balance, which deals everyone again by skill.

`!shuffle`, `!team` and `!balance` are moderators' and up; `!savegame`, `!cancelrestart` and `!sayall` admins' and up
(your ranks for them). From the terminal: `huragok team Bravo blue`, `huragok shuffle Alpha`, `huragok balance
Alpha`. In the window: a player's **Move to** row, a server's **Shuffle teams** and **Balance teams once**. In
Discord: `/team`, `/shuffle`, `/balance`, `/savegame`, `/cancelrestart`, `/sayall`, `/source`. `/vpnallow`, `/vpnrevoke` and `/checkip` (faculty) are Discord's, the window's and the
terminal's alone (see [Mutes, kicks and bans](#mutes-kicks-and-bans)).

Commands start with `!` (the game keeps `/` for itself). Change it with `huragok setting commands.prefix "?"`.

---

## The Discord bot

Huragok can run **your own** Discord bot, for **one** Discord. It's off until you set it up, and every feature is off
until you switch it on.

What it can do:

- **Feeds:** a card for each mute, kick and ban; a ticket for each strike, crash or call for an admin; lines for
  votes, joins and server starts.
- **Tickets:** one card per incident, with buttons to act. The card becomes the record. A card's **Mute** asks how
  long, what it silences (voice and text, voice only, text only) and whether they're told (a shadow mute isn't, and
  takes `!shadowmute`'s rank).
- **A status board:** a live card per server, with who's on and what's playing, and a team game's **Score**
  (`Red 23 · Blue 31`). The score goes with each edit the card makes anyway (a player joining, its time up), never an
  edit of its own, so a busy game doesn't spend Discord's edits; it can be up to a couple of minutes behind. `score`
  in `status.board.show` puts it there (on by default).
- **Slash commands:** every in-game command as a slash command, plus `/server`, `/status`, `/ticket`, `/case`.
  `/server` shows staff a server's card: start, stop, restart and call off (admins by default), and **Check for
  updates**, for any staff member: it looks for a new Huragok and says Project Reclaimer's newest release and the
  servers behind it.
- **Discord's own commands have their ranks in the same table as the game's** ([Who may use each
  command](#ranks)): `/note`, `/flag`, `/case` and `/ticket` (staff), `/ticket-close` (a ticket card's Acknowledge,
  Close and Dismiss: moderators), and each of `/server`'s buttons on its own (`/server-start`, `/server-stop`,
  `/server-restart`, `/server-calloff`: admins; `/server-updates`: staff). `huragok commands /server-stop moderator`
  lets moderators stop a server from Discord, and nothing else. Removing a note, or setting or clearing a flag, takes
  a moderator at least, whatever `/note`'s or `/flag`'s rank.
- **People reaching staff:** `!report` and `!calladmin` in game; `/report`, right-click **Report message**, `/appeal`
  and a **Contact staff** button in Discord.
- **Each server's own feed channel:** a read-only channel that shows one server as if you were in it.
- **Stats:** `/stats`, `/leaderboard`, boards kept in a channel, and a post after each game with its kill feed and its
  film.
- **Linking:** players tie their game name to their Discord account (`!link` in game, `/link` in Discord).
- **Rank roles, Sides, seeding pings, `/notify`,** and cosmetic extras (its bio, nickname, channel names and topics,
  voice-channel status).

### Setting it up

**1. Make the bot.** On the Discord Developer Portal (<https://discord.com/developers/applications>):

1. **New Application**, give it a name.
2. On **Installation**, set **Install Link** to **None** and save.
3. On **Bot**: switch **Public Bot** off. Leave **Requires OAuth2 Code Grant** off. Save.
4. Still on **Bot**: **Reset Token**, and copy the token.

**The token is a password.** Never post it or put it in a screenshot. If it gets out, **Reset Token** makes a new one.

**2. Give Huragok the token.** In the window: **Discord** page, paste it under **The bot's token**, then **Keep the
token**. Or in a terminal, type this and paste the token on the next line:

```
huragok discord token
```

Huragok never shows the token again, and never takes it on the command line (it would stay in your shell's history).
What you paste in the terminal isn't shown either, so it never sits on the screen or a stream.

**One bot for each Huragok.** Running several Huragoks on one computer ([Several Huragoks side by
side](#several-huragoks-side-by-side)), make a new application, and so a new bot and token, for each: two Huragoks on
one token would both answer every command and post everything twice.

**3. Switch the bot on:** **Switch the bot on** on the Discord page, or `huragok discord on`.

**4. Invite it to your Discord.** As soon as the token is kept, Huragok gives you a link that invites the bot asking
for **exactly the permissions the features you've switched on need**: **Copy the invite link** on the Discord page, or
the link `huragok discord token` prints (`huragok discord` shows it again). Open it in a browser and pick your
Discord. Switch more features on later and the link asks for more; `/huragok check` gives it too, and says what the
bot's role still lacks.

**5. Claim it.** On the Discord page, **Make a claim code**, or type `huragok discord claim`. In your Discord, type:

```
/huragok claim code:K7P42Q
```

(with your code). It works once, for 15 minutes. Whoever types it becomes the bot's **faculty**, and that Discord
becomes its Discord.

**6. Set it up in Discord:** `/huragok setup`. Its buttons: **Channels**, **Ranks**, **What it does**, **Server
feeds**, **Tickets**, **Messages**, **Who gets told**, **Contact staff**, **Appeals**, **Check**, **Commands** (who
may use each command, [Ranks](#ranks)) and **Event rules** ([Event rules](#event-rules)). Only faculty can use it. It
changes the same settings as the window, so use whichever you like. A message pings **roles** only: `@everyone` and
`@here` are never pinged, so a message set to them pings nobody, and **Messages**, **Who gets told** and
`/huragok check` say so.

**7. Check it:** `/huragok check` says what's on and what each thing still needs. `/huragok test` posts a test from
each part, so you see how they look.

**Two switches on the Developer Portal's Bot page** (under **Privileged Gateway Intents**), only if you use these:

- **Server Members Intent:** for **rank roles** (Huragok giving Discord roles by rank).
- **Message Content Intent:** for **Contact staff transcripts**. Without it, a closed Contact thread keeps no
  transcript, and `/huragok check` and the window say so.

### Channels

The bot posts by what happens: `staff` (tickets about what Vergil did), `reports`, `appeals`, `alerts`, `logs` (the
record of what people did), `huragok-logs` (what Vergil and the Superintendent did), `status` (the server cards),
`info` (news and the Contact button), `games` and `stats`. A channel you leave unset falls back to another (`alerts`
and `reports` to `staff`, `appeals` to `reports`, `huragok-logs` to `logs`).

Set them in `/huragok setup` → **Channels**, on the window's Discord page, or in a terminal:

```
huragok discord
huragok discord channel staff 123456789012345678
huragok discord channel staff --clear
huragok discord kind alerts-crashed 123456789012345678
```

A channel is given by its ID (in Discord: right-click the channel, **Copy Channel ID**). `huragok discord` alone shows
where the bot stands and where each channel is. Staff channels should be private: `/huragok check` warns when everyone
can read one.

### Each server's feed channel

A read-only channel that shows one server as if you were there: chat, joins and leaves, games, votes, what staff do,
the server starting and stopping. Typing in it does nothing: staff use their usual commands. Its lines are silent and
show **no previews**: a link a player types in game chat stays a link, never a picture under the bot's name (the lines
of a log channel likewise; cards show as ever). **No server has one until you pick its channel:**

```
huragok discord feed "Big Team Battle" 123456789012345678
huragok discord feed "Big Team Battle" off
```

Or on the window's Discord page, or `/huragok setup` → **Server feeds**.

Medals aren't lines here: each one is in its game's **kill feed**, beside the kill that earned it (see
[Stats](#stats)). `server_feeds.medals` is gone: one you had set is said once in the log and does nothing.

### Tickets

**One incident, one card.** A ticket is a card with buttons (mute, kick, ban, whois, note). What staff do on it updates
the same card, and it becomes the record:

- **open:** nobody has touched it yet.
- **active:** someone acted on it.
- **stale:** Vergil's or the Superintendent's, untouched too long: moved to `huragok-logs`.
- **closed:** someone acknowledged it, or its problem is over: moved to its log channel.

An ongoing problem on a server (a crash loop) is one ticket, added to now and then, closed with how long it lasted.
Nothing posted is posted twice, even across a restart. `/tickets` lists what's open for staff; `/case 415` shows one
case of the record.

### Reports, appeals and Contact staff

- **Reports:** `!report Bravo teamkilling` in game, `/report` in Discord (with a clip or screenshot if they have one),
  or right-click a message → **Report message**. One ticket per player while it's open, however many report them.
  Reporters are told when staff act. Nobody else is told who reported whom.
- **Appeals:** `/appeal` with their name, player ID, or the code from their ban message. Staff can lift, shorten (a
  ban becomes a timed kick) or deny with a reason. The answer goes by DM.
- **Contact staff:** a button in a channel opens a private thread between one person and the staff. A thread
  deleted by hand closes its ticket, so they can open another.
- **`!calladmin`** in game opens a ticket for staff. A call for staff Vergil reads in chat is a finding
  ([Findings](#findings)), posted by the findings feed. (The bot's own calls on a word said in chat are retired: with
  the findings, one line made two tickets.)

### Linking and rank roles

A player types `!link` in game and gets a code, privately. They type `/link code:<code>` in Discord. Now their stats
show under their Discord name. One player, one member.

The bot's faculty are asked first ("Is this you?"): linking makes them faculty in game too, the most powerful rank
anyone else can give. Someone taken off the bot's faculty before they answer gets the link alone. Undoing the link (`/unlink`) takes that faculty away and gives back the rank they had before,
but only while nothing has changed their rank since the link: once their rank is changed (in the window, the terminal
or by an import), even back to faculty, it's yours, and `/unlink` leaves it as it is.

With **rank roles** on (`/huragok setup` → **What it does**), a linked member wears the Discord role of their rank,
and only Huragok gives those roles. The bot needs **Manage Roles**, its own role above the ones it gives, and the
Server Members Intent.

---

## Stats

Huragok keeps **every game your servers play**, for good, compressed.

How: Huragok's **stats relay** stands between each server and Project Reclaimer's stats service. Each server sends its
game reports to Huragok on this computer, and Huragok passes them on exactly as they were sent. Nothing is written
into the server's files: the relay's address is given to the server as it starts. A report the stats service turns
down (as not that server's) isn't kept as a game; one it takes, or can't be reached for, is.

- **In game:** `!stats` (your record), `!stats Bravo`, `!season` (the season running, Red against Blue).
- **Seasons** (faculty): `!newseason Summer 30d` starts one for 30 days; `!newseason` alone runs until
  `!endseason`.
- **In Discord** (with **Stats** on): `/stats` and `/leaderboard`; with **Leaderboards** on, boards kept up to date in
  a channel.
- **After each game** (with **Games** on): a **Carnage Report** post, with the game's **kill feed** as a file, each
  kill with the medals it earned beside it:

  ```
  00:40 Alpha > Bravo · Spartan Laser · Laser Kill
  00:41 Alpha > Bravo · Spartan Laser · Double Kill, Laser Kill
  01:05 Bravo > Alpha · Battle Rifle, headshot · Headshot
  ```

  Huragok works the medals out as the kills happen, by player ID, **as the game awards them**: the multi-kills, the
  sprees up to Unfrigginbelievable II (40 in a row), Killjoy, and a kill's own medal for how it was made (Sniper Kill,
  Headshot, Laser Kill, Sword Kill, Hammer Kill, Rocket Kill, Brute Shot Kill, Fuel Rod Kill, Sentinel Beam Kill,
  Incineration). A betrayal or a suicide earns nothing: the game has no betrayal medal. A spree under way when Huragok
  started, or the server's console signed in again, can't be counted: that player's spree medals (and a Killjoy for
  ending it) wait until they next die. The game's own report keeps
  every medal of the game (Perfection, Assists, Splatters, the flag medals and the rest a kill doesn't tell), and the
  post names its rare ones. Event rules can say a medal anywhere you like (the `big-medals` template).
- **The game's film** goes on the post too, when the server records films (`film_recording = true` in its
  `dedicated.toml`): the one whose game ended with this one (Project Reclaimer names a film after its game, `Slayer on
  Guardian.film`, and notes when that game ended beside it). A film too big for your Discord is named in the post and
  left out.

**Rounds played.** Huragok also keeps a count of what each server played, round by round: the map, the mode, when it
began and ended, and how many were on (the most, and at the end). Only rounds it saw from their start to their end
count: a game already on when its console signed in, or one whose console dropped before it ended, isn't kept. No
names, player IDs or addresses go in, only counts. It goes with the stats in an export.

The relay is on by default. To turn it off (each server then reports straight to the stats service, and Huragok's
stats get nothing new):

```
huragok setting stats.relay false
```

It counts from each server's next start.

---

## Warnings and the self-test

### Warnings

Huragok looks at each server's setup and what it says while it plays, and warns. **A warning never stops a server.**

You see them on the **Servers** page (with what to do), on Discord's alerts if you set that up, and here:

```
huragok check
huragok check "Big Team Battle"
huragok check --dismissed
huragok check dismiss "Big Team Battle" no-console
huragok check undismiss "Big Team Battle"
```

`huragok check` exits with 1 when something is wrong, so a script can tell (with `--json` too). Each warning shows its id in
`[brackets]`, for `dismiss`. A dismissed warning stays hidden until what it's about changes, or it clears. For a
warning about a server's `dedicated.toml`, that's a change of yours: Huragok's own writes into it (the voice toggles,
its role blocks) don't bring it back.

Each warning starts with its kind: **Refused** (the server said no), **Seen** (what it said while it played),
**Check** (Huragok's own judgement) or **Info**.

Some you may meet:

| Warning | What it means |
|---|---|
| `no-console` | no `[rcon]` password: Huragok can't moderate or tell players anything |
| `program-missing` | its Project Reclaimer program isn't in its folder |
| `game-files-missing` | its game folder lacks Halo's files: it can't start |
| `firewall-blocked` | the firewall is on and no rule lets players in to its program (never for a server whose `bind_address` keeps it on this computer, such as `127.0.0.1`). On Windows, Windows asks whoever is signed in the first time a new server program listens: Allow lets players in |
| `content-folder-missing`, `ban-list-missing` | its `dedicated.toml` names a folder or ban list that isn't on this computer |
| `crash-loop` | its game keeps crashing (the program keeps starting it again) |
| `roles-missing` | older than 0.10.10: it needs updating |
| `stats-relay-off` | the stats relay is off |
| `plays-game-skipped` and the other `plays-` warnings | a game it couldn't play, and why |
| `playlist-wont-load` | its playlist file won't load (not there, not JSON, not version 2, no games, or a key the program refuses): the server won't start |
| `playlist-few-games` | its playlist is too short for a vote between games: a ballot of three (the default) needs three games, any other size two (`vote_choices`, Project Reclaimer 0.10.13 on; 0 is no vote, and isn't warned about) |
| `flood-map-missing` | its playlist has Flood Infection, but `050_floodvoi.map` isn't in its game folder's `halo3/maps` |
| `character-mod-missing` | its `dedicated.toml` names a character mod (`customization`) that isn't in its content folder's `Mods` |
| `balance-twice` | its own `round_balance` and Huragok's team balance are both on: Huragok's does nothing there, so one is enough (on Discord's alerts too) |

The playlist and character mod warnings are read from the server's own files, looked at once a minute; Huragok never
changes what a server plays.

### The self-test

```
huragok selftest
```

Or **Run the self-test** on the Huragok page. It checks this install from end to end, timing each step: the program,
the data folder, the database, the servers folder and each server's program, who Huragok runs as (never root),
starting by itself (on Windows, a task at boot an earlier copy left, with how to take it off), the local connection,
the firewall, and listening. Then it **starts and stops one server**, but only one marked `hidden = true` that's
stopped, so nothing shows publicly and no game is cut short.

It writes a report in the data folder (`selftest-….txt`) that you can send. It holds no secret.

---

## Export, import, report and Clean up

### Export

A copy of what Huragok keeps, to bring into another Huragok once (moving to a new computer, say).

```
huragok export
huragok export --parts players,moderation,ranks
huragok export --secret token -o D:\Backup
```

- **Parts:** `players` (players and their records), `moderation` (the ledger, bans, mutes, strikes, word rules,
  banned names), `ranks`, `discord` (its setup and records), `stats`, `settings` (Huragok's settings, each server's
  own, interval messages, and the pictures and sounds you loaded). Every part unless `--parts` names some.
- **Secrets** go in only when you name each one: `token` (the bot's token), `webhooks`, `standin-key`. Each comes with
  a warning: **keep that file private**.
- The file (`huragok-export-<date>-<time>.db.zst`, in your computer's own time) goes in the data folder unless `-o`
  says where. Export works whether Huragok runs or not. On Linux and macOS only your account can read it, wherever
  it's written, as only your account can read the data folder and its database.

### Import

```
huragok import D:\Backup\huragok-export-2026-12-02.db.zst --check
huragok import D:\Backup\huragok-export-2026-12-02.db.zst
```

- **`--check` first:** it shows what would be added, and changes nothing.
- **Import adds; it never wipes.** Players are put together by their player ID. Case numbers are kept. A rank in both
  keeps the higher. A setting, secret or word rule you already have stays yours.
- **Once:** the same export is refused a second time.
- An import that gives **faculty or host** asks an extra confirm (`--yes` gives it).
- **`--parts`** takes only the parts you name: `huragok import <file> --parts players,moderation`.
- **Discord's part comes only into a fresh Huragok,** one with no Discord tickets of its own. Into one that has them,
  two bots' tickets and cards would be mixed under one bot, so the import is refused, saying why, and nothing changes.
  Import the rest without it (`--parts` without `discord`; in the window, **Import the rest, without Discord's
  part**). To bring it in anyway, add `--yes` and then type `yes` when asked again (the window asks twice): the
  export's tickets keep their numbers, so this Huragok's own on those numbers move up.

In the window: the Huragok page, **Export** and **Import** (**Look first**, then **Import it**).

### Report

When something's wrong, make a report and send it:

```
huragok report
huragok report -o D:\report.txt
```

One text file: the versions, the status, the warnings, the newest self-test, what `huragok takeover --check` says of a
Python Huragok here, on a Mac whether it's kept awake and its own settings (its macOS version, whether it sleeps when
idle and starts again after a power cut, and Rosetta 2), and the events, every time in this computer's own time with its
zone said. **Never a secret, never a player's address, never this computer's name or your account's** ([What Huragok's
logs never hold](#what-huragoks-logs-never-hold)). It works even when Huragok won't start. In the window: **Write a
report to send**.

### Clean up

```
huragok cleanup
huragok cleanup remove 1 3
huragok cleanup remove all
```

`huragok cleanup` lists what Huragok made and no longer needs, each with its size and a number: the previous version of
the program, old console spools, temporary files, exports and reports left in the data folder, copies of the database.
**Nothing goes unless you pick it,** and it asks first: what's removed is gone for good, what's archived is only moved
into an archive folder, and the question says which. What it holds for now it lists too, each with until when: the
previous version until this one has run well for a couple of minutes, what a takeover left until a week after it, the
Python Huragok's `records` and `logs` while the servers it started still run. About a week after taking over from the
Python Huragok, it also offers to **archive** the Python folder: moved into an `archive` folder beside it, never
deleted. When its servers are in its own `SERVERS` folder (as the live installs have them), everything else goes into
the archive and `SERVERS` stays where it is, with the servers running. What the servers use in the Python folder stays
too, named in the offer: its `game` folder (`game = "../../game"` in their `dedicated.toml`, or its whole path, even in
its short form such as `C:\PROGRA~1\…`), a ban list they share at its top. A Python folder taken over in place was
archived in its own folder already ([Taking over in its own folder](#taking-over-in-its-own-folder)): it isn't offered.

About a week after a takeover, it offers what the takeover left beside the database: its copy of this Huragok's
database, **the Python Huragok's whole export** when you chose to merge (merged in already, all but the Python
Huragok's history, which the Python folder keeps too; and **it holds secrets**: the Python bot's token and the
stand-in key), and any old log files it found in the way (`.orphan`). Never while a takeover or its undo is under way.

It also offers **the Python bot's webhook addresses**. They came over as secrets so going back to the Python Huragok
keeps working; this Huragok never uses them. A week after the takeover they're offered like anything else; before
that (or when they came in an import), removing them asks a confirm of its own.

---

## Huragok's own settings

```
huragok settings
huragok setting process.priority
huragok setting process.priority normal
huragok setting process.priority --clear
```

`huragok settings` lists them with what each means. `--clear` puts one back to its default. While Huragok runs, a
change goes through it and is in force at once (unless the table says otherwise); while it's stopped, the change is
kept and read as Huragok next starts. Values are typed as they read: `true`, `30`, `04:00`, `"text"`.

**A name Huragok doesn't read is refused**, with the close ones named: `huragok setting stats.realy false` says
"'stats.realy' isn't one of Huragok's settings: did you mean stats.relay?". The servers folder isn't set here: it's
moved with `huragok move-servers`.

| Setting | Default | What it means |
|---|---|---|
| `stats.relay` | `true` | the stats relay (see [Stats](#stats)); counts from each server's next start |
| `name` | `Superintendent` | who the Superintendent is to players |
| `restarts.daily_restart` | none | every server restarts daily at this time (`04:00`) |
| `process.priority` | `high` on Windows, `normal` on Linux and macOS | the servers' priority (above normal needs root on Linux and macOS); in force within a minute |
| `restarts.warn_seconds` | `[300, 180, 60, 30]` | when players are warned before a restart or stop |
| `keepalive.act` | `true` | restart a server that stops answering (off: only say so) |
| `watchdog.mode` | `act` | `act`, or `watch` to only say |
| `automod.enabled` | `true` | Vergil reads chat for the word rules |
| `automod.dry_run` | `false` | Vergil only records what the rules would do |
| `automod.check_names` | `true` | banned names and rule words keep names out |
| `findings.act.kick_votes`, `findings.act.kill_burst`, `findings.act.kill_rate`, `findings.act.anti_cheat` | none | the word rule (its number) that finding acts through; none only reports ([Findings](#findings)) |
| `balance.keep` | none | players [team balance](#team-balance) never moves, by their player IDs |
| `balance.keep_rank` | `admin` | the lowest rank [team balance](#team-balance) never moves: that rank and above |
| `commands.prefix` | `!` | what in-game commands start with |
| `source.url` | the original's | the link `!source` gives everyone in game: where Huragok's source is published (`https://github.com/LittleGroove/Project-Reclaimer-Huragok/tree/rust`; a modified Huragok sets its own) |
| `updates.auto` | `false` | a new version of Huragok installs itself at a quiet moment ([Updates](#updates)) |
| `updates.beta` | `false` | betas are offered too; for test installs |
| `restarts.reclaimer_update` | `after_game` | a self-updating server behind a Project Reclaimer release restarts after its game, or `when_empty` |
| `restarts.mod_update` | `after_game` | a server whose mod update is held up has its game restarted after the game, or `when_empty` |
| `window.sound` | `true` | the alert sound (**Sounds in the window** on the Huragok page): see [Alerts](#alerts) |
| `window.boot` | `full` | what plays as the window opens: `full`, `quick` or `off` (**The window's boot**; the very first start plays the full one): see [The boot](#the-boot) |

**The rest**, for those who want them, set the same way (`huragok settings` lists only the ones above):

| Setting | Default | What it means |
|---|---|---|
| `restarts.backoff_seconds` | `[5, 10, 30, 60, 300]` | the wait after each failed start in a row; the last repeats |
| `restarts.max_failures` | `5` | failed starts in a row before a server is FAULTED |
| `restarts.faulted_retry_minutes` | `[30, 60]` | a FAULTED server is tried once more after each of these, the last repeating; `[]` waits for you |
| `restarts.good_run_seconds` | `600` | a run this long clears the failed starts before it; one that dies sooner is a failed start |
| `restarts.ready_seconds` | `300` | a started server's console must answer within this |
| `restarts.after_game_seconds` | `15` | the notice once a game has ended, for a restart after the game |
| `restarts.empty_seconds` | `10` | a countdown ends once nobody has been on for this long |
| `restarts.min_uptime_seconds` | `900` | a run settles this long after it starts: until then the watchdog's memory and frame cases don't count |
| `process.stop_timeout` | `30` | seconds a clean stop gets before it becomes a kill |
| `keepalive.hang_seconds` | `180` | a server whose status and console are both quiet this long is hung (never under 150) |
| `keepalive.check_seconds` | `10` | how often the keepalive looks |
| `dry_run` | `false` | all of Huragok holds back, the staff's actions too: recorded, never sent |
| `automod.name` | `Vergil` | who players read acted, for Vergil's own actions |
| `automod.forget_after_days` | `0` | strikes older than this stop counting (`0`: never) |
| `automod.exempt_roles` | `["admin", "faculty"]` | ranks Vergil never catches (the host too, wherever faculty are) |
| `automod.name_match` | `anywhere` | how a rule's word catches a name: `anywhere` in it, or only as whole `words` |
| `automod.moderators_kick_at_most` | `1d` | the longest kick below an admin gives: a moderator's `!kick Bravo 7d` is refused |
| `automod.cooldown_seconds` | `10` | a burst of lines within this is one strike |
| `automod.split_seconds` | `10` | a word split over lines sent within this is caught |
| `automod.messages` | `{}` | your own words for the lines players read, by name: `chat`, `name`, `manual`, `next`, `muted`, `public` |
| `commands.cooldown_seconds` | `3` | between uses of a command, per player; admins and above wait for nothing |
| `commands.max_reply_lines` | `8` | lines in one reply |

`servers_folder` is `huragok move-servers`'s, never set here.

**The watchdog's cases** ([The watchdog and the keepalive](#the-watchdog-and-the-keepalive)), each `watch`, `act` or
`actnow`, with the numbers it's judged by:

| Setting | Default | |
|---|---|---|
| `watchdog.dead` | `actnow` | with `watchdog.drop_players` (`8`), `watchdog.drop_share` (`0.5`, of those on) and `watchdog.drop_left` (`0`) |
| `watchdog.no_joins` | `actnow` | with `watchdog.no_joins_connections` (`3` players trying) in `watchdog.no_joins_minutes` (`5`) |
| `watchdog.stuck` | `actnow` | with `watchdog.stuck_minutes` (`3`) |
| `watchdog.slow` | `watch` | with `watchdog.slow_share` (`0.25`), `watchdog.slow_minutes` (`3`) of `watchdog.slow_window_minutes` (`5`) |
| `watchdog.very_slow` | `watch` | with `watchdog.very_slow_share` (`0.9`) for `watchdog.very_slow_minutes` (`3`) in a row |
| `watchdog.memory` | `watch` | with `watchdog.memory_mb` (`0`: never checked) |
| `watchdog.min_free_mb` | `1024` | this computer's free memory under it is said once, again only once back over 1.1 times it (`0`: never checked) |

`watchdog.report_minutes` (`15`; `0` never) writes a health line in the log. A count or a length of `0` turns its case
off; a share is from `0` to `1`.

**A server's own settings** go over Huragok's:

```
huragok server set "Big Team Battle" autostart false
huragok server set "Big Team Battle" daily_restart 05:00
huragok server set "Big Team Battle" daily_restart none
huragok server set "Big Team Battle" priority normal
huragok server set "Big Team Battle" daily_restart --clear
huragok server set "Big Team Battle" mod_update when_empty
huragok server set "Big Team Battle" team_balance on
```

A server's own are `autostart`, `daily_restart`, `priority`, `reclaimer_update`, `mod_update` and `team_balance`.
`--clear` goes back to Huragok's. These are kept in Huragok's database, never in the server's files.

---

## Updates

Huragok updates itself from its GitHub releases. **The servers keep running** through an update of Huragok.

**Only this Huragok's own releases are offered** (tagged `rust-v0.8.0` and so on). The Python version's releases sit
on the same page, tagged `v0.7.x`; neither ever offers or installs the other's. Moving from the Python version is done
once, by hand ([Moving over from the Python version](#moving-over-from-the-python-version)), never by an update.

- **It looks a minute after it starts, then every hour,** and says once when a new version is out: in the log, on the
  window's **Huragok** page (with what's new), and on Discord.
- **It installs when you say:** **Install Huragok 0.x.y** on the Huragok page, or:

  ```
  huragok update --check
  huragok update
  ```

  `--check` only looks and says what's out. `huragok update` asks GitHub again, downloads this computer's file, checks
  it (its size and GitHub's checksum), and swaps the program in, keeping the one before beside it. Then Huragok closes,
  the new version starts, and it picks the servers up.
- **To have new versions install themselves:** `huragok setting updates.auto true`. It then waits for a quiet moment,
  when no server is in the middle of a countdown, a stop or a start (30 minutes at most).
- **Betas** come only with `updates.beta` on (off by default). A live install leaves it off.
- **Put back by itself.** The new version must start and answer within 2 minutes. One that doesn't is ended, the
  previous version is put back and started again, and it says why as it starts: in the log, on the Huragok page and on
  Discord. That version isn't tried again by itself: **Install**, or `huragok update`, tries it again, and a newer
  release is still offered. **Stop Huragok** (or `huragok stop`) in those minutes is a stop, not a failure: the new
  version stays installed, and nothing starts again until you start Huragok.
- **One previous version is kept** (`huragok.exe.old`, or `huragok.old`; on a Mac the whole app, `Huragok.app.old`
  beside `Huragok.app`). Clean up offers it only once the new version has run well for a couple of minutes.
- **On a Mac the new version's app goes in whole,** every file as it was signed, so its seal holds: written beside the
  app first, then swapped with it in one step, so the app is never missing. Putting the previous version back puts its
  whole app back. A portable copy made before 23 December 2026 (its data inside its app) is updated a file at a time, as
  before, so its data never moves.
- **Installed or portable only.** A copy run from where it was downloaded can't update itself, and says so.
- **A window left open across an update** keeps working while the new version reads as it did. One that can't read
  the new version says **This window is older than Huragok: open it again.** (the console the same): close it and
  open it again.

**Project Reclaimer's own updates.** Each server installs its own releases (its `auto_update` in `dedicated.toml`).
Huragok looks for new releases every 15 minutes and restarts each self-updating server, so it installs the release
as it starts. Players are told why: "a Project Reclaimer update came out". By default this waits for the game to end
(`restarts.reclaimer_update`: after the game, or when empty). A server pinned to its version by its own file is never
restarted for it; Huragok warns instead (`release-pinned`).

**Mod updates.** A server can't put a mod update in while its game has the mod's map open. Huragok then restarts the
server's game, telling players "a mod is updating". By default after the game (`restarts.mod_update`). Only the game
restarts, over the server's console: its program keeps the download and puts it in before the new game opens the map.
Servers sharing its content folder that use the mod are stopped after their own game, one at a time, until it's in.
A server uses the mod when its own log says its game opened one of the mod's map files since it last started (Project
Reclaimer 0.10.12 and later; before that, when it played one of the mod's maps). Servers that don't use it are left
alone. If two restarts don't put it in, Huragok stops trying and warns (`mod-update-stuck`).

A server's own `reclaimer_update` and `mod_update` (`huragok server set`, or the Servers page) go over Huragok's.

---

## Moving over from the Python version

The switch is **manual**, you say yes before anything changes, and nothing is lost. **Your servers keep running the
whole time.**

**Before the switch,** a computer can be checked with this Huragok's self-test and its look at the takeover, beside
the Python Huragok and changing nothing of it: [Checking a computer before the switch](checking-before-the-switch.md).

**What you need:** a Python Huragok of 0.7.0-beta.8 or newer (it has the exporter for Rust), whose exporter writes
this Rust Huragok's database. If it doesn't match, nothing changes, and you're told to update the Python Huragok
first. You don't need to turn on its `prepare_for_rust`: the takeover asks the Python Huragok for a fresh export
itself.

**1. Install the Rust Huragok** on the same computer ([The first start](#the-first-start)). Its first start finds the
Python Huragok and offers its servers folder as the servers folder: keep it (this Huragok never runs beside the Python
Huragok on its servers), and say yes to the takeover it offers next; its steps, below, show in its window, and starting
by itself is set once it's done. From a terminal instead:

```
huragok install --autostart off
```

and keep the default servers folder when it asks: don't point it at the Python Huragok's servers, which the Python
Huragok still runs (the takeover uses that folder where it is). Starting by itself comes after the takeover (step 4),
as the window does it: until then the Python Huragok's own start at login is on, and on a Mac or Linux it holds the very
place this Huragok's would take, so a start asked for now is held until the takeover (the install says so). On a Mac, run the install from the app you downloaded
(`./Huragok.app/Contents/MacOS/huragok install --autostart off`), and until `~/.local/bin` is on your PATH (the install
says the line that puts it there) type `~/Applications/Huragok.app/Contents/MacOS/huragok` where the lines below say
`huragok`.

**2. See what it would do,** changing nothing:

```
huragok takeover --check
```

With no folder named, it finds the Python Huragok that's running here, or that starts at login here. If there are
several, name the one: `huragok takeover D:\Huragok --check`. It names the players the Python Huragok has as faculty:
they come in as faculty with no second question (an import asks one, as it's you taking over your own Huragok), and the
takeover names them again as it makes the export. It says how the Python Huragok runs its servers, and how it updates
itself (`beta` and `auto_update` in its `[updates]`): its settings come over as they are, so **turn `beta` off before
the switch**, or this Huragok takes its betas too (it says so when `beta` is on).

**3. Take over:**

```
huragok takeover
```

It asks "Take over from it now?". Step by step, each said as it goes:

1. **The check:** one export from the Python Huragok, to prove it writes this Huragok's database.
2. **Its folder is marked** (`records/moved.json`), so nothing starts the Python Huragok there behind this one.
3. **The Python Huragok closes.** Every server keeps running.
4. **One last export,** with everything it recorded up to its close.
5. **That export becomes this Huragok's database.** If this Huragok already has a database with data of its own
   (players, servers, settings, Discord tickets; the servers folder installing wrote doesn't count, as the takeover
   uses the Python Huragok's either way), it asks you, and never chooses for you: **set it aside** (renamed
   beside it, `huragok.db.before-takeover-…`, never deleted), or **merge** the export into it the way an import adds
   (a copy of it as it was is kept first, and your own settings and secrets stay yours). `--set-aside` or `--merge`
   answers ahead. Merging into one with Discord tickets of its own, the Python bot's Discord records (its tickets,
   reports, appeals, links and setup) stay out, so two bots' tickets aren't mixed under one bot; to bring them in too,
   add `--yes` and type `yes` when asked (`--yes` alone doesn't answer that), or in the window say yes twice to **Bring
   them in too…**. Left out, they're still in the Python Huragok's export, kept beside the database. One with nothing
   of its own is simply set aside, and one holding nothing at all (installing made it just before, with only its
   servers folder) is replaced, nothing kept of it. The servers folder is the Python Huragok's, where it is: nothing is
   moved.
6. **The Python Huragok's activity log comes into this Huragok's history** (`logs/huragok.log` and the older files
   it rotated it into), each line marked as the Python version's, so trends span the switch: as far back as the
   history keeps lines (everyday ones 30 days, warnings and errors a year; older ones stay in its files), with
   secrets and players' addresses taken out. Its **raw event log** (`[eventlog]`, if it was ever on) is said, how
   much and where, and stays where it is: what Huragok keeps of it came in the export. The Python Huragok's files are
   only read.
7. **The running servers are picked up,** each by its process and start time, and checked.
8. **The Python Huragok's start-at-login item is turned off,** kept exactly as it was so it can go back.
9. **Done.** The Python folder is left as it was, apart from its marker.

**4. Start it by itself,** from a terminal (the window has done it already): the Python Huragok's start at login is off
now, so this Huragok's can take its place ([Starting by itself](#starting-by-itself)).

```
huragok autostart boot      (a Mac or Linux: recommended; on a Mac it asks for your password once)
huragok autostart login     (Windows; or at login on a Mac or Linux)
```

**If it stops half way** (a crash, a power cut): run `huragok takeover` again to finish it, or `huragok takeover
--undo` to undo it. Until one of those, neither Huragok starts by itself. A step that fails puts everything back by
itself.

**Going back:**

```
huragok takeover --undo
```

This Huragok stops (the servers keep running) and its own start-by-itself goes off. The Python Huragok's start-at-login
item goes back as it was, the marker is removed, and the Python Huragok starts and picks the servers up. By hand it's
the same: stop this Huragok, turn its start by itself off (`huragok autostart off`), delete `records/moved.json` in the
Python folder, and start the Python Huragok.

**About a week later,** Clean up offers to archive the Python folder (all but its `SERVERS`, when the servers are in
it). It's never deleted by itself.

### Taking over in its own folder

The Python Huragok's folder can become a portable Rust Huragok, taken over where it is: point the install at it, in the
first start's window (the portable folder) or in a terminal:

```
huragok install --portable --folder D:\Huragok
```

It sees the Python Huragok there, says what taking over would do (as `huragok takeover --check` does), and asks first;
a no changes nothing. On a yes:

1. **A portable Huragok is made in that folder:** its program, and its data in `huragok-data`. Nothing comes from
   another install. Its servers folder is the Python Huragok's, used where it is: **the live servers keep running and
   never move.**
2. **The takeover runs from there,** every step above, with its safety: its journal, `--check` changing nothing, a step
   that fails putting everything back, a second run finishing one cut short.
3. **Its last step archives the Python files in the folder,** as `python-archive-<date>` (the day on your computer's
   clock): everything but the servers folder, what the servers use there (the Python version's `game` folder, a ban
   list they share at its top: whatever their `dedicated.toml` names in it, said) and the Rust Huragok's own files, for you to **delete by hand** once you're
   sure you won't go back. Nothing is ever deleted. The archive comes last, so nothing before it reads a file that has moved. The servers the Python
   Huragok started still write their console into its `logs`, which this Huragok reads until each next starts: while
   any of them runs, `logs` and `records` stay in the folder for now, said, and `huragok cleanup` offers them for the
   archive once they've all started again.
4. Starting by itself is set once it's taken over (at login on Windows; at boot recommended on a Mac and Linux).

**Going back** is the same `huragok takeover --undo`, run from the folder: it first moves everything in the archive back
where it was, then gives the servers back as above, so the Python Huragok is exactly as it was. By hand: stop this
Huragok and turn its start by itself off, move everything in `python-archive-<date>` back into the folder, delete
`records/moved.json`, and start the Python Huragok. This Huragok's own files (its program, `huragok-data`, its claim on
the servers folder) stay in the folder, said: taking over again uses them, and `huragok uninstall` from that program
removes them, asking about the data first. The `[roles.…]` blocks it wrote into each server's `dedicated.toml` stay too
(the Python version leaves them be).

What comes over: players and their names, every case of the record by its number, bans, mutes, strikes, word rules
(as rules with steps), banned names, ranks and who may use each command, notes, flags, interval messages, the
settings you changed, Discord's setup and records (its token too), and every game's stats. The Python bot's open
tickets come over **closed**, with a line saying why, and nothing is posted about them.

What doesn't: Python's settings that no longer exist, its servers' console logs, its raw event log, backups and window
files (all stay in the Python folder; its own activity log comes into the history, above). **No server gets a Discord
feed channel** until you pick one.

**From the window instead:** on its first start, the window finds a Python Huragok on this computer and offers the
takeover, saying what it found and what it would do. Nothing happens without your yes; its steps show as they go.
A window opened on a takeover stopped half way offers to finish it or undo it.

---

## Moving folders and uninstalling

**Moving the data folder** (Huragok stopped):

```
huragok stop
huragok move-data D:\HuragokData
```

Where it was keeps a small pointer file (`data-moved-to.txt`), so Huragok always finds its database, and its start
by itself stays as it was: the commands start Huragok through it as before.

Servers keep running while Huragok is stopped, and each one Huragok started writes its output into the data folder
(`consoles`). On Windows, or to another drive, that folder can't move while they write into it: `move-data` then
moves nothing and names them. Stop them first (`huragok server stop all`, with Huragok running), then `huragok stop`,
move the data, and start them again (`huragok server start all`). On Linux and macOS, on the same drive, they can keep
running. A move that fails part way puts back what it had moved, so Huragok finds its data where it was.

If the folder the pointer names isn't there when Huragok starts (the drive has another letter now, or a disk isn't
connected or mounted), Huragok doesn't start and makes nothing there: it says where the pointer leads. Connect or mount
the drive and start it again. If the data is somewhere else now, write that folder on the last line of
`data-moved-to.txt`. To start afresh with an empty database where the pointer is, delete that file. Started by itself
on Linux or macOS, it tries again every 10 seconds, so a disk mounted a little late is picked up.

**Moving the servers folder** (Huragok and every server stopped):

```
huragok move-servers D:\Servers
huragok move-servers D:\Servers --as-is
```

`--as-is` points Huragok at servers already in that folder, moving nothing. A folder that holds links (game files
linked to MCC's own folder, say) is never copied across drives: the move stops first and says why.

**Uninstalling:**

```
huragok uninstall
huragok uninstall --keep-data
huragok uninstall --remove-data
```

It stops Huragok (the servers keep running), takes away starting by itself, the shortcut, the Settings › Apps entry
(Windows), its place on the PATH and the program. It asks before removing the data. **It never deletes the servers
folder:** if the database that names it can't be read, `--remove-data` keeps the data folder and says why, as the
servers may be inside it. The installed program is shared: uninstalling a second data folder's Huragok
(`huragok uninstall --data D:\Test`) leaves it while the default one uses it, and uninstalling the default one leaves it
while another install's shortcut may run it (on Windows and Linux; a Mac has no shortcut to tell by). Each is said.
On Windows, **Uninstall** in Settings › Apps runs the same `huragok uninstall`. On a Mac it takes the whole app away
(its seal too) and the previous version kept beside it (`Huragok.app.old`), and its launch agent or launch daemon is
let go by launchd as its file goes (the daemon asks for an administrator, as setting it up did). **If starting by
itself can't be taken off** (that password turned down, say), nothing else is taken away, the data included, as the
entry would start a program that's gone: it says so, and `huragok uninstall` run again in Terminal finishes it.

---

## When something goes wrong

1. **`huragok status`**: what each server is doing. A line starting `!` points at `huragok check`.
2. **`huragok check`**: what's wrong with each server's setup, and what to do.
3. **The log panel** in the window, set to **Every part**. In a terminal, `huragok logs --follow` shows the same
   lines as they're written (the last 20 first), until Ctrl+C; `--server "Big Team Battle"` and `--part supt` narrow
   it.
4. **`huragok selftest`**: checks the install from end to end.
5. **`huragok report`**: one file to send. It works even when Huragok won't start.

**Huragok won't start at all?** Look at `startup.log` in the data folder: it's the one text file Huragok writes, for
when the database itself can't be opened.

**"Huragok is already running for this data folder":** only one Huragok runs per data folder. Use the one that's
running, or `huragok stop` it first.

**Exit codes** for scripts: 0 done, 1 failed (or `check` found something wrong, a question was answered no or nobody
was there to answer it, `uninstall` couldn't do a step, or a restart now wasn't made: its `dedicated check` refused it
or didn't finish), 2 the command line wasn't right, 4 already running, 5 not running.

### What Huragok's logs never hold

Nothing Huragok keeps or sends holds a secret, or what names this computer or the account Huragok runs as: not
`startup.log`, the events (the log panel, `huragok logs`, the console), each server's console lines, the warnings,
the self-test's and the report's files, the takeover's lines, the notes it and Clean up leave in an archived folder,
Discord's posts, or what's said in game.

- **Secrets:** the bot's token, a webhook's address and the stand-in key are taken out wherever they'd show, and so
  is a password a typed console command sets.
- **This computer and your account:** the variable that names each stands in for it, as Windows or the shell writes
  it, so a line still says where a file is (`%USERPROFILE%\AppData\Local\Huragok\startup.log` opens as it reads in
  File Explorer's address bar):

  | What | Windows | Linux and macOS |
  |---|---|---|
  | Your profile folder (`C:\Users\<you>`, `/home/<you>`) | `%USERPROFILE%` | `$HOME` |
  | Your account's name | `%USERNAME%` (`%USERDOMAIN%\%USERNAME%`) | `$USER` |
  | The computer's name | `%COMPUTERNAME%` | `$HOSTNAME` |

  Your profile folder goes by its path; your account's name only as a folder after `Users` or `home` (on another
  drive) and as an account (`DOMAIN\<name>`, `<name>@…`); the computer's name as a whole word, and on a Mac each of
  its own names too (its local name, as in `<name>.local`, and the name it shows on the network, `Jo’s Mac`). A name
  that's an ordinary word is never taken for them elsewhere: with an account called `host` or a computer called `GAMING`,
  "the host" and "gaming tonight" read as they are (a computer whose name is letters alone only goes as
  `\\GAMING`, `@GAMING` or `GAMING.local`).

What stays: folders that don't name you (a portable folder on `D:\Servers`, a server's own) and players' names, since
the log is there to say where things are and who did what. What's shown rather than kept is as it is: a command's
answer in your terminal, and the window's own settings and folders, so you can find them. A running server's own
console file (`consoles` in the data folder) holds what the server writes, as it writes it, until it's in the
database, and is emptied when the server stops. An export is your own backup, with your settings as they are.

---

## Every command

This is `huragok help` from this build, word for word, after its banner and who's who:

```
Commands:
  huragok (none)
      open the window apart from this terminal, starting Huragok in the background if it isn't running
  huragok gui [--page servers|players|moderation|discord|huragok] [--server <name>]
      open the window here (--server: that server open, its console below); closing it leaves Huragok running
  huragok console
      Huragok in this terminal, full screen (over SSH too): the boot's check, then the window's pages; starting Huragok in the background if it isn't running. q quits (Huragok keeps running), ? lists every key
  huragok service
      run Huragok in the foreground: what starting by itself runs
  huragok status [--json]
      what each server is doing
  huragok check [<server>] [--dismissed] [--json] | check dismiss <server> <warning> | check undismiss <server>
      what's wrong with each server's setup, and what to do about it (--dismissed: the dismissed ones too); dismiss hides one until what it's about changes, undismiss shows a server's again
  huragok stop
      stop Huragok; the servers keep running
  huragok logs --follow [--server <name>] [--part hrgk|supt|vrgl]
      the live log here, as the window's log panel shows it (one server's lines, one part's), until Ctrl+C; the last 20 first
  huragok server start <name>
      start one server (or all)
  huragok server stop <name> [--now] [--reason <text>]
      stop one server; --now: no countdown for the players
  huragok server restart <name> [--now|--after-game|--when-empty] [--reason <text>]
      restart one server, or all that are up. A restart now waits for the server's own `dedicated check` (2 minutes at most) and says how it went: under way (exit 0), or not restarted and why, its settings refused or the check out of time, the server left running (exit 1). With a countdown first, --after-game or --when-empty it's answered at once, its check coming then
  huragok server cancel <name>
      call off a countdown or a planned restart
  huragok players [server]
      who's on, on every server (or one): written Name 1a2b3c4d (#4) [Server], with their rank
  huragok ban <player> [time | perm] [--reason <text>]
      ban them from every server; a time makes it a kick that long
  huragok unban <player | ID | address> [--reason <text>] [--yes]
      lift a ban on every server; asks first (--yes says yes)
  huragok kick <player> [time] [--reason <text>]
      off every server: the server's own kick, or kept off for the time given
  huragok pardon <player> [--reason <text>] [--yes]
      let a kicked player back on every server; asks first (--yes says yes)
  huragok mute <player> [time] [--reason <text>] [--kind voice|text] [--shadow]
      nobody hears their voice or reads their chat, on every server (as they join, for someone away); --kind silences only that; --shadow: they aren't told, and what they say looks sent to them
  huragok unmute <player> [--reason <text>] [--yes]
      lift a mute, on every server; asks first (--yes says yes)
  huragok say <server|all> <text> [--by <name>]
      a [Server] line everyone on the server reads (all: every server, 4 at a time), as the console's own say for the host (--by: for someone else); then how many took it
  huragok warn <player> [--reason <text>]
      a private warning, recorded (as they next join, for someone away)
  huragok team <player> <red|blue|green|orange|purple|gold|brown|pink> [--by <name>]
      move a player to a team, wherever they're on (the game says in chat whether it went); on the ledger
  huragok shuffle <server> [--by <name>]
      deal the players on a server onto its teams again, at random, in even sizes; on the ledger
  huragok balance <server> [--by <name>]
      even a server's teams once, as its team balance does but at once on a gap of 2 (no minute's hold), one player at a time from the biggest team, dead players first, never one of the rank balance.keep_rank or above (admins, unless changed) or anyone on the keep list (not Project Reclaimer's own balance, by skill); on the ledger
  huragok vpn allow <player | ID | address | range> [--note <text>] | vpn revoke <player | ID | address | range> | vpn check <address>
      who may join through a VPN anyway, on every server (on the ledger); revoke asks first (--yes says yes); check: why an address can or can't join (which VPN list it's on, on each server, and Huragok's own bans)
  huragok commands [<command> <everyone|member|probationary|moderator|admin|faculty|host|off|default>]
      every command with who may use it (each its own, D45; one you haven't given a rank yet is faculty only); with a command and a rank, set it (default: its own again)
  huragok strikes <player> [--clear [--rule <list>]] [--reason <text>] [--yes]
      their strikes; --clear clears them, and lifts what Vergil gave, asking first (--yes says yes)
  huragok rules [words <rule>] | rules add <name> --words <w, w> [--steps <steps>] [--names-too yes|no] | rules edit <rule> [--name <name>] [--words <w, w>] [--steps <steps>] [--names-too yes|no] | rules retire <rule> | rules move <rule> up|down
      Vergil's word rules: each strike's step in turn (--steps "mute 1d, shadowmute 1d, kick 1h, ban": the ladder climbs mute, shadow mute, kick, ban; "5: ban" starts one at strike 5; report: a ticket for the staff only); a rule with strikes is retired, never deleted. Taking anything off asks first (--yes says yes)
  huragok names [ban <name> [--note <text>] | lift <name>]
      banned names: whoever uses one is kicked as they join, until they change it
  huragok messages add <text> --every <time> [--server <name>]
      an interval message, on every server or one, once a minute at most: added to the turns of its interval's timer rule ("Interval messages, every N minutes"), or a new one. Listed, changed and removed as event rules (event-rules)
  huragok event-rules [show <rule> [--json] | templates | add --template <key> [--name <name>] [--channel <#channel>] [--off] | add --file <rule.json> [--off] | add <name> --when <line> [--if <line>]… --then <line>… [--on-servers <names|all>] [--limits <line>] [--off] | edit <rule> [--name <name>] [--when <line>] [--if <line>|none]… [--then <line>]… [--on-servers <names|all>] [--limits <line>] [--channel <#channel>] [--file <rule.json>] | on <rule> | off <rule> | move <rule> up|down | remove <rule> | try <rule> [<server>] [--send] | marks | unmark <number>]
      Vergil's event rules: WHEN something happens on a server, ONLY IF every condition holds, THEN its steps (say, tell, post to Discord, show a panel whose buttons are labels only…). Made from a template (templates lists them; one that posts needs --channel), a file (show --json writes one) or lines (--when join, --if "players 2-16", --then "say: Hi {player}"), read back in words, turned on and off, moved and removed (asked first; --yes says yes). try: what each step would do on a server, nothing sent; --send then sends its THEN steps once, as a test run that never counts toward its limits. marks lists the rules' marks and counters; unmark <number> lifts a mark (asked first)
  huragok rank <player> <player|member|probationary|moderator|admin|faculty|host> [--yes]
      set a player's rank, on every server; giving faculty or the host (given and taken only here, on the host's own machine) asks an extra confirm, and taking a rank down asks first (--yes says yes)
  huragok note <player> [--text <text>] | note remove <number>
      staff's notes on a player; with no text, their rank, notes and flags
  huragok flag <player> <flag> [--reason <why>] [--clear]
      a flag on a player (one of the Discord bot's: watch, trusted…), or taken off
  huragok server set <server> autostart|daily_restart|priority|reclaimer_update|mod_update|team_balance [<value> | --clear]
      a server's own settings Huragok keeps (never its files; team_balance: Vergil evens its teams, off until on); --clear: Huragok's
  huragok settings
      Huragok's own few settings, each with what it means
  huragok discord feed <server> <channel|off> | discord channel <key> <channel> | --clear | discord kind <kind> <channel>
      where the bot posts: a server's feed (none until its channel is picked), each kind of channel, each kind of message
  huragok discord [claim | token [--clear] | on | off] [--json]
      the Discord bot: where it stands, what's posted where, and the link that invites it asking for exactly what's on; claim: a code for /huragok claim in your Discord; token: the bot's token, pasted on the next line (kept as a secret, never shown), then the invite link; on, off
  huragok install [--portable [--folder <folder>]] [--program <folder>] [--servers-folder <folder>] [--data-folder <folder>] [--autostart boot|login|off] [--yes]
      put Huragok where programs go (or say where it is) and set it up: where the servers are, and whether it starts by itself (at login on Windows; at boot recommended on macOS and Linux); --portable runs it from a folder of its own instead (--folder, or the one it's in), everything inside it: the program, its data and its servers, each folder a Huragok of its own. From an installed or another portable copy the data comes along, and servers that were in Huragok's own folder too. A folder holding the Python Huragok is offered for taking over in place: its files archived in the folder, its servers left running where they are
  huragok uninstall [--program <folder>] [--remove-data | --keep-data] [--yes]
      take Huragok away (stopped first; the servers keep running); it asks before the data, and never deletes the servers folder
  huragok autostart [off|login|boot] [--show] [--yes]
      whether Huragok starts by itself: at login, or on macOS and Linux at boot (Windows has at login only); --show prints what it would write, writing nothing. On Windows, a task at boot an earlier copy made is taken off (Windows asks for an administrator), and "Log on as a batch job" it gave your account offered back (--yes says yes)
  huragok move-data <folder>
      move the data folder (Huragok stopped); where it was keeps a pointer, so it's always found
  huragok move-servers <folder> [--as-is]
      move the servers folder (every server stopped); --as-is points at servers already in that folder, moving nothing
  huragok takeover [<folder>] [--check] [--undo] [--merge | --set-aside] [--yes]
      take over from the Python Huragok (its folder, or the one found running here): its last export becomes this Huragok's database, it closes with its servers left running, its activity log comes into the history (marked as the Python version's), they're picked up, and its start at login goes off; --check shows what it would do, changing nothing; --undo gives the servers back to it. A database this Huragok has of its own is your choice, asked: --merge brings the export into it (a copy of it as it was kept first), --set-aside renames it beside and kept. Merging into one with Discord tickets of its own leaves the Python bot's Discord records out, unless --yes and then yes typed when asked bring them too. Each step is logged; a takeover stopped half way is finished by running it again
  huragok update [--check]
      install Huragok's new version from its GitHub releases (the servers keep running; one that doesn't start within 2 minutes is put back); --check only looks and says what's out
  huragok selftest
      check this install end to end on this machine (folders, database, connection, starting by itself, firewall, a hidden server started and stopped) and write a report to send
  huragok report [-o <file>]
      one text file to send when something's wrong: the versions, the status, the warnings, the newest self-test, what `takeover --check` says and the events (never a secret, never a player's address); works when Huragok won't start
  huragok export [--parts players,moderation,ranks,discord,stats,settings] [--secret token|webhooks|standin-key]… [-o <file.db.zst or folder>]
      a copy of what Huragok keeps, to bring into another Huragok once: every part unless --parts names some; a secret only when named, each with its warning (the file goes in the data folder unless -o says where); works whether Huragok runs or not
  huragok import <file> [--check] [--parts <p,p>] [--yes]
      an export from another Huragok, added to this one's (it never wipes anything): --check shows what it would add and changes nothing; --parts takes only those; one that gives faculty or the host asks first; Discord's part comes only into a Huragok with no Discord tickets of its own, unless --yes and a second yes typed here
  huragok cleanup [remove <number>… | remove all] [--yes]
      what Huragok made and no longer needs (the previous version, old console logs, temporary files, exports and reports left in its folder, the Python bot's webhook addresses once the takeover is proven), each with its size; nothing goes unless you pick it
  huragok setting <key> [<value> | --clear]
      one of Huragok's own settings (stats.relay, restarts.warn_seconds…): shown, set (as JSON: true, 30, "04:00"), or back to its default; while Huragok runs it's in force at once (`huragok settings` says when, for the few that wait), otherwise as Huragok next starts. A key Huragok doesn't read is refused, naming the close ones
  huragok licences [<crate>]
      the licence texts and copyright notices of the crates by other people Huragok is built from, which it carries inside it: every text once with its crates, or one crate's; it never starts Huragok

Every command takes --data <folder> (the data folder: one Huragok each) and --servers <folder> (the servers
folder, over its setting). A server is named by its name, its folder, or #n; `all` is every server.
```

`huragok version` (or `huragok --version`, `-V`) prints the version; `huragok --help` (`-h`) is `huragok help`;
`huragok licenses` is `huragok licences`.

**In-game commands** and who may use each by default:

| Command | Rank | What it does |
|---|---|---|
| `!help [command]` | everyone | what you can type here |
| `!strikes [player]` | everyone | your strikes (moderators: anyone's) |
| `!respawn [player] [reason]` | everyone | stuck? respawn yourself; admins name a player |
| `!stats [player]` | everyone | a record from every game reported |
| `!season [number]` | everyone | the season now, or a past one |
| `!newseason [name] [length]`, `!endseason` | faculty | start or end a season |
| `!players [name \| server \| all \| team:red \| tag: \| server: \| id:]` | moderator | who's on |
| `!whois <player>` | moderator | a player's whole record |
| `!said <player> [lines]` | moderator | what they typed lately |
| `!warn`, `!mute`, `!shadowmute`, `!unmute`, `!kick`, `!pardon` | moderator | see [Mutes, kicks and bans](#mutes-kicks-and-bans) |
| `!mutes`, `!kicks` | moderator | who's muted, who's kicked |
| `!ban`, `!unban`, `!bans` | admin | bans |
| `!strike <player> <rule \| name> [note]` | moderator | a strike by hand; `name` bans their name, at `!banname`'s rank (admin unless you change it). One that bans takes `!ban`'s rank as you set it (below it, a request for an admin) |
| `!pardonplayer <player> [rule \| all]` | admin | clear strikes and lift what they did |
| `!rules`, `!bannames` | moderator | the word rules, the banned names |
| `!banword`, `!unbanword`, `!changebanword` | admin | edit word rules |
| `!banname`, `!unbanname` | admin | banned names |
| `!novote`, `!allowvote`, `!novotes` | moderator | votes taken away |
| `!passvote`, `!cancelvote` | admin | the vote under way |
| `!promote`, `!demote` | moderator | one step up or down the ranks |
| `!admin [list \| add \| remove]` | faculty | the admins |
| `!roles` | moderator | who has which rank |
| `!requests`, `!confirm`, `!deny` | moderator | probationary moderators' requests |
| `!say <text>` | admin | a `[Server]` line for everyone |
| `!restartserver [time \| gameover \| off]` | admin | restart this server; `off` is `!cancelrestart` |
| `!toggleglobal`, `!toggleteam`, `!toggleproxy`, `!togglevoice` | admin | voice toggles |
| `!shuffle` | moderator | the teams dealt again, at random |
| `!team <player> <team>` | moderator | a player moved to a team |
| `!balance` | moderator | this server's teams evened once |
| `!keepteam <player>` | faculty | team balance never moves them (the keep list), or, typed again, may move them again |
| `!savegame` | admin | this server's game saved now |
| `!cancelrestart` | admin | this server's restart called off |
| `!sayall <text>` | admin | a `[Server]` line on every server |
| `!source` | everyone | where Huragok's source is, and its licence |
| `!vpnallow`, `!vpnrevoke` (Discord) | faculty | let through the VPN block, or take it back |
| `!checkip <IP>` (Discord) | faculty | why an address can or can't join, said only to you |
| `!clearfindings` (Discord) | faculty | findings marked seen |

While the Discord bot is on: `!mods` (which staff are on), `!calladmin [why]`, `!report <player> [why]`, `!reports`
(staff), `!link`, and `!side` and `!togglesides` (members, with Sides on).

*Keep it clean! Feet first into hell.*
