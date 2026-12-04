# Changelog

## 0.7.2
**The last release of the Python Huragok, ready for the Rust one.** The next Huragok, 0.8.0, is a new program written in Rust, published on the same releases page. Nothing moves you to it by itself: when you choose, you download the Rust Huragok and open it, and its first start offers to take over from this one. This release is what that takeover needs from the Python side, and keeps this updater away from Rust's releases. Update to 0.7.2 before you switch (and before the Rust Huragok is out: 0.7.1 and earlier would take its release for theirs, and fail to install it, changing nothing).

**Huragok's updates never take a Rust release.** The Rust Huragok's releases (0.8.0 on: a program for each system, and its Mac download is a `huragok-…-macos-arm64.zip`) are never offered or installed here, newer or not, with `beta` and `auto_update` on or off. Huragok looks only at its own releases, 0.7.x, and finds the newest of them even when Rust's are newer; it downloads only the release's own `huragok-<version>.zip`. Before, it asked GitHub for its latest release, which will be Rust's, and would have tried Rust's Mac zip (and failed, changing nothing).

**Ready for the Rust Huragok's takeover.** What the takeover does, in order: checks this Huragok's export for Rust; marks this folder taken over (`records/moved.json`, saying it's the Rust Huragok's and where its data is); closes this Huragok, your servers kept running; makes a last export into the Rust Huragok's own folder; then looks after the same servers, from the same servers folder, and turns this one's start at login off. Your folder is left as it was. From 0.7.2:
- **A folder the Rust Huragok took over never starts the Python one.** `start.cmd`, a double click, start at login and a crash's restart all stop before anything starts, saying the Rust Huragok has the servers since when, where its data is, and how to go back. Started by the system (launchd on a Mac, systemd on Linux), it ends cleanly, so the system doesn't keep starting it again.
- **Going back is the Rust Huragok's to do:** `huragok takeover --undo` stops the Rust Huragok (the servers keep running), gives the servers back and starts this one. `export --undo-final` here refuses the takeover's mark, and `export --final` over it is refused before anything is written: either would let both Huragoks look after the same servers.
- **The last export changes nothing here.** `export --for-rust -o <file>` (what the takeover runs) writes its steps in a `for-rust.log` beside that file, not in this folder's `logs/`.

## 0.7.1
**Passwords set as variables are never shown.** A `RECLAIMER_DEDICATED_` variable set where Huragok runs (its console or join password, say) was listed with its value in each server's "set where Huragok runs" warning, and so in the log, the window and `report`. A variable that may hold a secret now reads "(set, not shown)". Found while porting the warnings to the Rust Huragok.

**Faculty are admins on every server.** Everyone listed under `[faculty]` in commands.toml is put on every server's own admin list at the next look (as each server connects, and every 10 minutes), so the game's own scoreboard Kick and Ban and `/kick` and `/ban` work for them too. Someone taken off `[faculty]` comes off those lists again; an admin you made yourself is never touched by this.

## 0.7.0
**Moderation is every server's, whoever gives it, and everything says so.** After a strike from Discord named one server when it was the player's, the scope audit of 20 November 2026 (plans/scope-audit-2026-11-20) found Huragok naming the server a command ran on where it should say how far the action reaches, and a few places where that server decided things it shouldn't. The host's calls, 21 November 2026:
- **One switch: `[automod] across_servers`.** On, a mute, kick, ban, unban, letting back, and making or unmaking an admin reach every server, whoever gave them: Huragok's `!` commands, Vergil, Discord, the console, the relay, the window, and now the game's own `/kick`, `/ban` and scoreboard too. Off, each server's moderation is its own. Only a vote's kick and the server's own stay on one server, always, as do a server's own settings and commands (`!togglevoice`, `!team`, `!respawn`, restarts).
- **The update turns it on** where a host had it off, once. Turn it off again to keep each server's own.
- **A ban on one server's own list becomes every server's** at the next look (every 10 minutes, and as each server connects): `/ban`s from before. An unban lifts every ban on them on every server, a server's own `/ban` too. Letting someone back from a kick with a time still never lifts a ban for good.
- **A rank on one server is a rank on every server**, in game and in Discord: an admin on one server's list is an admin everywhere, and a Discord role `[ranks]` scopes to some servers counts on all of them. An admin's own `/ban` or `/kick` of a fellow admin or faculty stays on its server, as `!ban` refuses it.
- **`!mute`, `!unmute` and `!kick` act wherever the player is**: on another server they're sent there; on none, a mute waits for them and a kick needs a time (`!kick Bravo 30m`).
- **A staff strike counts and acts whatever Vergil is on that server.** A server's own Vergil setting (on, dry run, off) is about what Vergil catches by itself. Before, a strike from Discord took the setting of whichever server it ran on, and could be refused or never mute.
- **Players read how far:** "Kicked off every server for 1 hour", "muted for 7 days on every server", "spam (every server)".
- **Discord says how far.** A card's footer reads "Every server · case 415" for what reaches every server, "SPR | Minigames only" for what stays on one, and nothing for a strike or clearing strikes, which are the player's. The audit line, the question before a command ("Send `/ban …` to **every server**?") and `/case` say the same. A staff strike right after a person's act on the same player joins that card, as one incident.
- **One word for each thing:** a removal with a time is a kick, everywhere; lifting a kick is letting back, and clearing strikes is clearing strikes ("pardon" is only the commands' names); a strike's punishment is in words, "strike 1 of 2".
- **Fixed on the way:**
  - `!pardon` let a moderator lift an admin's kick with a time.
  - A strike's mute on someone who wasn't on had no record, so Discord's ticket offered Mute, not Unmute, and an appeal saw nothing standing.
  - A card's "Their record" counted the card's own kick and never counted strikes.
  - An offline strike whose step was a plain kick read "Didn't work".
  - `!unban` on a server that didn't hold the ban left it on every other.
  - The "joined, and is banned on another server" card and its Ban everywhere button are gone: with across_servers on, every ban is every server's.

**One way to write a player, everywhere.** Players who share a name were hard to tell apart: one message showed a name, the next only an ID, and the `#4` or `@2` you typed was gone by the time the action was confirmed. The player identity audit of 21 November 2026 (plans/player-identity-audit) found about 700 places that name a player, in some 13 different ways. The host's calls, the same day:
- **Every player reads the same:** `Nate Higgers 1a2b3c4d (#4) [HugeGrass]`. That's the name they go by now, the first 8 characters of their player ID, the `#number` or `@number` that picks them, and the server they're on. Read it from the right: the server in brackets, the number in round brackets, then 8 hex characters, and what's left is the name. A card or a log line leaves the number out (nobody types into those); huragok.log has the whole ID, so one search finds a player in the log, the ban lists and commands.toml.
- **What you typed is what it says back.** `!mute #4 30m spam` answers "Nate Higgers 1a2b3c4d (#4) [HugeGrass] is muted on every server for 30 minutes." The ledger keeps how each player was picked (`#4`, `@2`) and the server they were on, and Discord's cards show it.
- **@numbers stick.** Someone keeps their `@number` for ten minutes in every list and reply that names them, and a new list never renumbers anyone. Before, `!mutes` after `!bans` gave `@2` to someone else, and `!kick @2` acted on whoever the last list had.
- **Everyone a reply names comes with something to type:** their `#number` on your server, else an `@number` of yours. `!whois`, `!roles`, `!said`, `!strikes`, the requests, refusals and confirmations all do it.
- **The ID's first 8 characters work everywhere**, in game and in the window: `!kick 1a2b3c4d`, `!unban 1a2b3c4d`. Hints say that instead of telling you to retype a name several players share.
- **`!players <server>` and `!players all`** list another server's players, or everyone's, each with an `@number` to act on them from where you are.
- **"Could be" answers list one player a line**, each with what tells them apart.
- **Players see the start of an ID too**, as the game's own vote list already shows it. The whole ID is still only for admins.
- **Something done under an older name says so:** "banned 2d ago as Alpha by Alice".
- **`#` only means a player.** A probationary moderator's request is "request 3" (`!confirm 3` still works); in Discord, notes are "Note 3" and tickets "Ticket 12".
- **Long [Server] lines wrap** at 120 characters, as private replies always did.
- **Discord writes players the same way:** **Nate Higgers** `1a2b3c4d` [HugeGrass] on every card, line, answer, choice and form title. Every player choice shows the ID's start, not only when a name repeats; the ticket's **Now** line and the player box add their `#number`. A card from a pick by number says "picked as #4". "Send `!kick #4 spam` to every server?" says who `#4` is. Staff are named one way: their name in the Discord, with their linked player's tag.
- **Discord asks when a name fits several players:** `/appeal` (it took the first with something to appeal) and `/stats` (it folded every "Player" into one and showed whoever had the most games). `/report` lists each player with their server, and its thanks says who was reported. An in-game `!report`'s card names the reported player's server, not the reporter's.
- **The window writes players the same way**, and finds them the way the game does: the console (A), the bans and admins (B) and the roles screen (D → C) take a `#number`, a name or an ID's start, and a name several players share gives a numbered list to pick from instead of going to the server as typed. The console echo names everyone with their ID and `#number`, says who a `kick #3` you typed was, and shows a Project Reclaimer 0.10 join before the name comes ("(no name yet)") and when it does. The P list has one player a line (a name with a comma in it was two). The roles screen names people from Huragok's records, not the note beside them; `check`, the dedicated.toml admins list and the Discord faculty list name each ID. A player named "FAILED" no longer turns the window's lines yellow.
- **Fixed on the way:**
  - Unbanning or letting back by an address, or a name on no list, answered "They is unbanned on every server", and its dry run "would unban None".
  - `!novote`, `!allowvote` and `!promote` on someone on another server said they weren't on, and nobody there was told.
  - `!banname` with two players of the name on banned the text without the rank check.

**Huragok keeps its hands off the servers** (plans/server-files-audit/plan-0.7.0.md). It reads each server's own files, keeps servers on, oversees them and warns; it no longer changes what they play or how they run.
- **Huragok no longer builds or changes what a server plays.** Gone: the playlist builder and editors, the one-game and option editors, the custom game maker, "play here", "use this playlist", D → What it plays, `playlist new` and `playlist use`, and the label rewriting at every start. Playlists and custom games are made by hand (F opens the folder). What stays: every playlist and custom game listed and shown as the server reads it, ballot picks, history and put back, copying a playlist or custom game to another server (if that server's program refuses it, Huragok shows why, asks once, and copies on yes, byte for byte), and set aside instead of delete.
- **Playlists by player count are the server's own** since 0.10.1 (`playlists = [...]` in dedicated.toml), so Huragok's switcher is gone. A host who used it keeps their playlists-by-players.toml; Huragok says so once, with the same steps written as the server's own setting, ready to paste in.
- **Everything a 0.10 server plays is read, never refused:** `playlists = [...]` by lobby size ("small 1-8, big 9+"), co-op games in a playlist ("Campaign: Sierra 117 (heroic)"), values that follow the lobby size, `teams`, and `.rmeg` game modes, which are now listed, copied and protected like the others. Imports put saved maps and layouts in Maps, not Game Modes.
- **File health: what will probably fail, and why.** For each playlist, every game's map, game mode, base map and preview image is looked up: found (where), missing, or there but the server will skip it (why). The server's own check runs on a copy after each change to its files, and what it refuses is said in its words. Huragok's own judgements are warnings, never refusals: too many mod maps in one playlist, two mod maps with one map ID, a layout made for another version of its mod, a saved map past 9,999 objects, options on a Combat Evolved or Halo 2 map, a label the server's version refuses. A game the server skips while it plays ("its map failed to load…") is said too, in the staff channel as well.
- **"Who uses this file?" sees everything** (`playlist`, `playlists`, a custom game, co-op games, `.rmeg`), so a file a server plays is never set aside without a word.
- **"After this game" means after the game.** A restart planned for after the game (a mod or program update, `!restartserver gameover`, the daily restart) waits for the game to end however long it runs, so a Forge session's save is never cut for it. It used to give up after 30 minutes and restart with the usual countdown. Everyone leaving still sets it off at once.
- **The daily restart waits for the game too.** Due with a game on, players are told the server restarts after this game; with nobody on it goes at once, as before. A restart already planned for after the game does both.
- **A server with no console is started and kept on.** Without an `[rcon]` password Huragok used to refuse it. Now it watches the server through its status.json (up or not, its game, who's on), restarts it after a crash or a freeze and after the game as usual, and warns once: it can't tell players anything or moderate until a password is added under `[rcon]`.
- **Never a second copy of a server something else runs.** Before every start Huragok reads the server's own supervision.json: when the program's supervisor for it is running and Huragok didn't start it, Huragok watches and moderates it instead (a second copy crash-loops and wipes its status.json and log). Its game port is checked against everything on the PC, UDP too, not just Huragok's own servers.
- **A server renamed in its dedicated.toml stays the same server.** Same folder and game port (or the same place in the file when the port changed too): Huragok's own settings for it, its records, stats, leaderboards and history follow it to the new name. Its folder isn't touched; D → N still renames everything at once when you ask. A running server is followed as soon as it stops: its next restart does it. `follow_renames = false` in settings.toml turns this off.
- **The same name in two folders:** the one Huragok already looks after keeps running, and the other is left off, and said, until one is renamed. Two servers on one port: the one already looked after keeps it.
- **`RECLAIMER_DEDICATED_` variables are the host's.** Set where Huragok runs, they used to be copied into every server's dedicated.toml and kept from the servers. Now each server gets them as they are, as it would without Huragok, and Huragok reads each server the way the program does, the variable over the file (its content folder, Workshop items, auto_update…). Every override is listed on the server, so you know why it isn't doing what its file says. With docker the containers' environment is compose's, as before.
- **The servers install their own Project Reclaimer releases.** Huragok no longer installs one (`[server_updates] install` and `fallback` are gone, and U → server program only shows each server's version and warnings). It looks every 15 minutes (`check_minutes`), and with `follow` on it restarts each self-updating server after its game once a release is out, telling players first ("PARDON OUR DUST! Project Reclaimer 0.10.9 is out. This server restarts for it after this game…"), so the server's own hourly look doesn't cut a game. When a server's own updater is about to cut a game, players are told it's an update, not a crash. A server pinned on purpose (`auto_update = false` in its own file) is said once, calmly; one that should have updated and didn't is warned about. On Docker, only a warning.
- **Mod updates: the servers do them; Huragok only restarts.** The servers download and install their own Workshop updates, except over a map they have open. `[workshop_updates] restart` (on by default) restarts a server whose update is held up that way: at once with nobody on, at the game's end with players on (told first). Servers sharing a content folder are handled as one group. Huragok no longer writes `[workshop] items` or `update_check_minutes`, takes over hand copies, switches mods off, or swaps copies itself. It warns instead: an update waiting and why, a mod copied in by hand and not listed, leftover downloads, mods only in your own Steam folder. It reads each mod's version the way the program does (`reclaimer-installed.json`).
- **A new server is the program's own.** N (and `start.cmd new`) makes the folder with the program's own `dedicated init` and nothing else: no package, no shared folders, no password, no auto_update, no SteamCMD lines. Then it offers three quick actions, each shown before it's written: one server only (init makes two), free ports (init's are 49176, 49177 and 49175, usually taken), and the console. Packages and the eight starter packages are gone (our starter playlists are archived in tools/archive/starter-packages).
- **Quick actions:** a change Huragok can make to a server's file when you ask, shown line by line before it's written, with the file kept first so it can be put back. D → Q adds the console to a server without one (an `[rcon]` password, and `rcon_port` only when the port is taken).
- **Game files and SteamCMD lines only when you ask.** A server missing its game files is warned about and held, naming the fix (I, or the new `start.cmd repair`), instead of being fetched for by itself. The `[workshop]` SteamCMD lines go into one server's file when you ask (I → L, `start.cmd steam lines <server>`), not into every server's.
- **G shows what a server plays and its file health** (one server's home): what its own file sets, what's on now and next, and every warning about its playlists, game modes, layouts and mods, refused first. 1 Playlists, 2 Game modes, 3 Maps and layouts, 4 Mods, 5 Check it, 6 Import from MCC; F its folder, E its dedicated.toml; X dismisses a warning until its file changes.
- **D shows a server's dedicated.toml, read-only:** each group with the warnings about it, the variables that override the file, and O to open it in your editor. Huragok's own settings for the server (H: autostart, daily restart, priority, Vergil) are changed there as before; renaming (N) and its own content folder (C) stay, when you ask.
- **Existing hosts' settings.toml is brought up to date once:** settings that do nothing any more are taken out (a value you'd set yourself stays as a comment saying where it went), `check_hours` becomes `check_minutes`, and `[workshop_updates] restart`, `[stats] relay` and `follow_renames` come in. This happens two and a half minutes after 0.7.0 first starts, not at once, so going back to 0.6.x in that time (or 0.7.0 failing to start and being put back) leaves a settings.toml 0.6.x can still read; 0.7.0 reads the old one meanwhile. The servers' own folders aren't touched: each server lists, once, what Huragok had set there before (dismiss it with X).
- **The stats relay has a switch:** `[stats] relay` in settings.toml, on by default (as before). Off, every server's own `stats_server` goes back as it was at once and Huragok never touches it again; leaderboards and the kill feed then get nothing new, and every server says so. It was written as a stopgap in 0.5.2; it's now how leaderboards work.
- **Fixed: the stats relay stopped for good on Project Reclaimer 0.10.9 servers.** 0.10.9 asks the stats service for its unlocks as it starts, which the service answers "not found"; Huragok took two of those answers for turned-down game reports and stopped passing that server's reports on, so leaderboards and the kill feed missed its games (players' ranks were never affected). Only a game's report turned down counts now, and a relay that 0.6.x stopped this way comes back on by itself after the update, its service learned again from the server's own log.
- **Fixed (0.7.0-beta.2): warnings from the file checks never reached Discord.** The file checks run beside the window, and a warning one found was handed to Huragok's parts from there, where the Discord part couldn't take it: huragok.log got an error ("no current event loop") and the staff channel never heard. Every event is handed over in Huragok's main loop now.
- **Fixed (0.7.0-beta.2): a stopped server said "waiting to start: its game port is in use" now and then.** Windows lends ports from 49152 up to any program for a moment, and servers' ports are often in that range. A server that's stopped isn't going to start, so only a server meant to run waits on its game port.
- **Fixed (0.7.0-beta.3), found by running beta.2 on test servers beside Project Reclaimer 0.10.10's release:**
  - After a server updated itself as it started, its program went on running from project-reclaimer.exe.old. Huragok restarts it onto the new file once nobody is on, but it gave up when it saw the new version while the server was still coming up, which is how a release restart always goes. It waits for the server to be up now.
  - A server with no console was lost and found again every minute, and the watchdog called it not answering: 0.10.9 rewrites status.json about once a minute, not every 2 seconds. Its game's end is seen as it happens (status.json's "post-game"), and its phases read as the console's ("countdown" is still the lobby).
  - A game skipped for failing to load read "1 was skipped" (0.10.9 gives the game's number in the playlist), and its warning went 2 seconds later, as the server started its game again, though the server skips it for 30 minutes. It's named as the game's own line names it, and stays until the skip ends.
  - Renaming a running server raised "Refused: the server refused its changed files", telling you to put right a file that was fine (its process was started for the old name); it went over to the new name and stayed. A refused reload is also over once the server starts again.
  - A new install's settings.toml gained three settings 0.7.0 doesn't use (`download_game_files`, `adopt`, `layouts`) at its second start, was warned about them, then had them taken out again two and a half minutes later.
  - Every server of a new install, and a server folder added after the update, was told Huragok had set `update_check_minutes = 5` in its file before 0.7.0.
- **Fixed after beta.3, found on a live host running it and by running it on test servers:**
  - A server that updated itself while Huragok was closed, or before Huragok updated itself, stayed on project-reclaimer.exe.old for good: nothing told Huragok it had. As Huragok first hears from a server, an old program file in its folder is tidied away, and one that can't be (the server's own supervisor runs from it) gets the restart onto the new file once nobody is on.
  - A server started with `auto_update = false` after Huragok saw a release, then turned on in its file, was never restarted for that release: Huragok took it for one that had looked for itself as it started. And 0.10's line at every game's start counted as the server starting, which put its "behind for days" warning off game after game. A start is Huragok starting the program now, and a server counts as having looked only if it said its own updater was on.
  - A new server folder given the name of an old one was told what Huragok had set in the old one before 0.7.0 (a Workshop item its own file doesn't list), and its stats were never passed on: the old one's service had turned its reports down on 8 November, and that stood for the new one too, without a word. A Workshop item is said only where the file lists it, and a give-up holds only while the server reports to the service that turned it down.
  - With auto_update on, a new version of Huragok was announced twice, as the install looked at GitHub again.
  - A release's lines for one server read "B3 Update install it themselves" and "restarts after its game to install it as it start".
- **A server folder dropped into SERVERS is picked up once its `dedicated.toml` has been left alone a minute** (0.7.0-beta.3), not within seconds. A folder made with the program's own `dedicated init` has two servers on 49176 and 49177 (where live servers often are) until you edit it; Huragok's port check kept them from starting, but you were racing it. A rename is still followed at once, and a server made with N in the window is picked up at once.
- **Warnings, in one catalogue.** What's wrong with a server, or worth knowing, is said in plain words with what to do, once, from one list of rules kept as data (templates/warnings.toml): refused, seen while running, to check, for your information. A server on a Project Reclaimer version newer than the rules were checked on gets one line saying so.

**Huragok runs on a Mac** (Apple Silicon, macOS 11 or newer, as Project Reclaimer's own macOS program needs; plans/macos-host.md). Project Reclaimer 0.10 runs natively on a Mac, and its macOS servers are the ones it tests most; Huragok mostly took a Mac for Linux, and in places for neither:
- **The server program:** a Mac is told of Project Reclaimer's `-macos-aarch64.zip`, not the Windows .exe, and the zip's checksum is never taken for the program's. A Mac with only the .exe is told to fetch the macOS program, not to install wine.
- **Start at login (W):** a LaunchAgent (`~/Library/LaunchAgents/io.github.littlegroove.huragok.plist`) runs start.sh without a window when you log in, starts it again after a crash (not after a close), leaves the servers running when Huragok stops, and lets them run at full speed. For a Mac that comes back on its own after a power cut, turn on automatic login.
- **The Mac stays awake while Huragok runs** (`caffeinate`): a sleeping Mac drops every game. With Huragok closed the servers keep running, so set System Settings > Energy to keep the Mac awake too.
- **SteamCMD (I):** Valve's macOS download, found in ~/Steam or ~/steamcmd, and Steam's files found in ~/Library/Application Support/Steam. Valve's SteamCMD for macOS is an Intel program: on a Mac without Rosetta 2, Huragok says to run `softwareupdate --install-rosetta --agree-to-license` instead of failing with "Bad CPU type". Its PATH line goes in ~/.zprofile, which zsh reads.
- **Windows:** the console's window (L) and the SteamCMD sign-in open in Terminal, and O opens files in the Mac's text editor; over SSH they say what to run instead.
- **A stopped server never starts onto a game port something else holds,** on a Mac too: macOS gives its table of sockets to root alone, so the port is tried by binding it.
- **What it says:** priority ("above normal needs root on macOS"), the firewall (macOS asks once for each program, when its firewall is on), and settings.toml's notes say macOS where they said only Linux. start.sh says how to get Python 3.11 or newer on a Mac (macOS's own python3 is older).
- **Tested on a Mac on every change:** CI runs the tests and start.sh on Apple Silicon (macos-latest) beside Windows and Linux. Not yet run on a real Mac with real servers.

**When something goes wrong far away, the logs say what** (for the first Mac, run by a host nobody else can look over):
- **`report` (start.sh report, start.cmd report):** one zip to send to whoever is helping, written next to settings.toml: Huragok's log (and its older ones), each server's console and its own server.log, the window's transcript, the start loop's and start.sh's lines, logs/crash.log, what `check` says, each server's dedicated.toml and status.json, and this computer's facts. On a Mac also what pmset (sleep), the firewall, automatic login and launchd (W's runs and last exit code) say, the LaunchAgent itself, macOS's own crash reports of the server program, Python and SteamCMD from the last week, and what macOS's log says of the server program in the last 6 hours (Gatekeeper refusing it, memory pressure ending it). Every password, token and key is taken out of the settings files; discord.toml, the Discord records, the database, the ban lists and the stats key are never in it. Settings that can't be read still give a report.
- **The log's first lines say on what computer:** `Huragok 0.7.0 on macOS 15.3 on Apple Silicon (arm64) · Python 3.13.1 (...)`, what started it (launchd, systemd, SSH, a terminal) and, on a Mac, Rosetta 2, caffeinate, the socket table and W in one line. `check` shows the computer and Python too, and on a Mac a "This Mac" heading.
- **What stops the server program, said before it starts:** on Linux and macOS, `check`, the window's problems and a start that fails name a program that isn't marked as one (`chmod +x`), macOS's quarantine on a browser download (macOS may end it the moment it starts; GitHub's Macs ran it anyway, so it's said as "may": `xattr -dr com.apple.quarantine <folder>` takes it off), and the program for another system (the Linux program on a Mac, or the other way round).
- **A server that ends by a signal says which, and maybe why:** "ended by signal 9 (SIGKILL)", not "exit code -9", whether it ran an hour or died while starting (which used to say no code at all). Signal 9 at once on a Mac adds that macOS ends a program it won't run that way, and whatever stops the program is said under it ("maybe why: ...").
- **A crash Python can't catch** (inside a library written in C) leaves where every thread was in logs/crash.log, on macOS and Linux (on Windows it would also write exceptions a library catches itself).
- **What a Mac couldn't do is in the log:** caffeinate missing or refused (with how to keep the Mac awake instead), `launchctl enable` refused when W is turned on, and start.sh's own lines when launchd starts it (no Python, packages that won't install), which went nowhere: logs/start.log.

**Huragok's own settings apply as they're saved.** Until now, settings.toml was read only as Huragok started, so a change made in D (or in the file) did nothing until Huragok was closed and opened again. On the first Mac, turning on betas and pressing U still said beta.4 was the newest.
- **settings.toml is read again** within half a minute of changing, and at once when the window wrote it.
- **What changed applies where it stands:** the update service's settings, restarts, the watchdog's and Vergil's settings, `[[server]]` blocks, and the rest.
- **A part switched on starts, and one switched off stops.**
- **A value a part can't use** leaves it on what it had, and says why.
- **A few settings wait for the next start, said in red:** the backend, which servers, the folders, the database and log, how the servers are run, and the relay. They decide what Huragok starts with.
- **A file that can't be read** keeps the settings Huragok had, said in red.

**Export and import: your players and Discord onto another Huragok** (plans/export-import.md; docs/managing.md, "Moving to another computer"):
- **`start.cmd export`** writes one zip. You pick its parts:
  - **the database:** players, cases, strikes, mutes, bans and admins, stats, leaderboards, seasons, and Discord's records;
  - **ranks:** faculty, moderators, members;
  - **the Discord setup:** discord.toml, with which features are on, and with or without the bot's token;
  - **Vergil's word lists;**
  - **each server's stats key;**
  - **each server's ban list,** for reference.
- **`./start.sh import <zip>`** adds what the zip holds to any install, on any system. What's there stays:
  - A player in both is one player with the stats from both.
  - Case, ticket and game numbers stay as Discord's cards quote them.
  - A rank in both keeps the higher one.
  - Bans go onto every server's list by themselves.
  - The old servers' own settings state is left behind.
  - `--check` shows what it would add, writing nothing.
  - A copy of what it changes is kept first.
- **Every other setting starts fresh.** The server folders are set up again with the same names.
- **In the window: D → E, Import and export.**
  - **Import** asks where the zip is, shows what it would add, asks yes or no, then starts Huragok again to take it in. The servers keep running.
  - **What gets exported** lists every part, the bot's token and retiring this install, each on or off like any other setting, all off until picked.
  - **Export** asks once more, writes the zip, and turns every pick off again.
  - **Stats keys** puts kept keys in place.
  - The picks are settings.toml's `[export]`. `export --use-settings` exports them from the command line.
- **`export --final`** also retires the old folder: its bot off, start-at-boot off, and Huragok won't start there until `--undo-final`. Two Huragoks never run one bot.

**What the first real Mac found** (the host's logs, 29 November 2026: 0.7.0-beta.4, Project Reclaimer 0.10.11, macOS 27.2.1). A player joined from outside and played; these were wrong:
- **Q closed nothing.** Putting the terminal back as the window closed was interrupted (macOS), the error wasn't one Huragok caught, so it ended "with an error" and the start loop started it again. Under launchd a close would have been taken for a crash too. It's tried again now, and a close is a close whatever the terminal does (Linux too).
- **Every stop said the server was "starting again in 1 s".** On Linux and macOS the stop signal went to the server's whole process group: each server died of it before Project Reclaimer's own supervisor could stop it, and the supervisor said so. It now goes to the supervisor alone, which stops its servers itself ("asked to stop: stopping every server"; checked on a real 0.10.11 server). Anything left in the group after it ends is told to end.
- **"Server is shutting down now." never reached the players.** The stop went out before the last chat line got there (Windows' Ctrl+Break helper was slow enough to hide it). A stop now waits up to 3 seconds for that line.
- **A server folder copied from Windows broke the check that holds a server without its game files.** Its `[workshop] steamcmd` named Windows' SteamCMD; raising that warning failed ("got multiple values for argument 'server'"), and the check before a start failed with it, so a server with no game files was started, five times, and faulted.
- **A config error was blamed on the quarantine.** A server that refused its dedicated.toml (exit code 1, "an RCON password is one line of 8 to 128 characters") got "maybe why: macOS may stop project-reclaimer...". A maybe-why is said only when signal 9 ends a server now: an exit code is the program's own answer, and its last lines say why.
- **The quarantine is a warning, not a PROBLEM.** The host's Mac ran a quarantined Project Reclaimer program, as GitHub's Macs do. `check` still says how to take it off, and it's still a maybe-why for signal 9.
- **A folder moved while its server waited to try again** was said to be "still running", and was started twice from a folder that wasn't there. It's forgotten at once now when it isn't running.
- **`restart test-pr-mac-server`** (the folder's name) found no server. A folder's name works now wherever a server's name does, when that folder holds one server.
- **A server Huragok picked up after starting again** said nothing of how it ended when it died: it says its exit code can't be known (Huragok didn't start that run).

**Fixed after beta.6 (30 November 2026).** What a review of beta.6 found:
- **Console logs stop growing.** Each server's console log (logs/console-<server>.log) is rotated as the server starts once it's over 5 MB; the two before it are kept as .1 and .2.
- **Replies to requests nobody picked up** (records/requests/*.reply.json) are cleared after an hour.
- **Docker, command and attach:** a server whose console drops for a moment is no longer taken for a crash and restarted while its status.json is still being written (Project Reclaimer 0.10.9 writes it about once a minute). `check` no longer says a server isn't running when its status.json is under 150 s old.
- **No passwords in old copies.** When an update changes settings.toml, its kept copy (records/previous-files) goes without the moderators' console passwords, and the update takes them out of the copies earlier updates kept.
- **Starting the bot over keeps the token in one place:** the copy of the old discord.toml goes without it, and copies from before lose it once. A file that couldn't be read keeps its token in the new one.
- **So does an import:** the discord.toml it replaces is kept in records/before-import-<when> without the token (the new discord.toml has the one in force; when the export came without one, this install's own, even from a file that couldn't be read). Copies earlier imports kept lose it once.
- **The versions of dedicated.toml Huragok keeps hold no console password** (records/settings: around a quick action, a repair or a version put back). `[rcon] password` and each server's own `rcon_password` are left out, and the update takes them out of the versions kept before. Putting a version back (D → a server → F) keeps the password the file has then, so it never takes a server's console away; a version that had no console puts back none, as before.
- **Clean up (U) finds more:** the server downloads 0.6 left (records/program-download), old copies of your settings files, what was set aside from a content folder (it says nothing puts that back), and old engine files from an MCC update. Each shows its size; nothing goes unless you pick it.
- **A Huragok restart doesn't repeat alerts or calls:** an ongoing server problem's alert and a player's !calladmin cooldown are kept, so a restart inside the 30 minutes (or the cooldown) doesn't post again at once. The recovery card still says how long the problem lasted.
- **Fewer reads of Discord:** channel and role changes are read once, a few seconds after the last of them, instead of a full read for each.
- **More of what Discord refuses waits:** if Discord refuses the member list (for Huragok's roles), Contact staff's threads or the console's channel, Huragok stops asking until it next reads Discord, and the dashboard says why.

**Getting ready for the Rust Huragok: `[updates] prepare_for_rust`** (off unless you turn it on; HURAGOK/design/05 and 09). The next Huragok is a rebuild in Rust that keeps everything in one database. Turned on, this one keeps a copy of its records in that database's form, ready for the switch:
- **`records/for-rust/huragok.db`**, written as Huragok starts and every hour after, and within half a minute of turning the setting on (settings.toml applies as it's saved). **`start.cmd export --for-rust`** writes it now, whether Huragok is running or not (`-o` writes it elsewhere).
- **It only reads this install.** Your files, records and database stay exactly as they were, and Huragok carries on using them. The copy is made whole beside the last one, checked, and only then put in its place: a copy that failed leaves the one before.
- **What goes in:** the servers (each known by its stats key, never its name), players and their names, addresses from the last 90 days, every case by its number, the word list as rules with their steps, strikes, both mute lists as one, Huragok's own ban and admin list, ranks and who may use which command, notes, flags, chat from the last 30 days, requests, `!novote`, interval messages, banned names, the settings you changed, Discord's setup and records, the servers' memory, every game's stats (the reports of the last 30 days with their kill feeds, and the worked-out stats of every game before), and the seasons. The webhook addresses go in with the token, as secrets.
- **Anything with no place in the new database** would be left behind and named in logs/for-rust.log each time. Today, nothing is.
- **It holds the Discord bot's token**: keep it like discord.toml. `report` never takes it.
- **The window's HURAGOK line, `check` and `report`** say when the copy was last written and whether it worked. logs/for-rust.log says each step.
- **A new package, `zstandard`,** compresses the copy's game reports and kill feeds. The update installs it with pip, as it does the others.

**Fixed after beta.7 (1 December 2026).** Project Reclaimer 0.10.12's ban list no longer says which bans were given together, or when. Found while testing the Rust Huragok on a 0.10.12 server:
- **An address banned along with a player stays part of their ban.** On 0.10.12 Huragok took it for a ban of its own and put it on every server, so lifting the player's ban left their address banned everywhere, put back at every 10-minute look. Now it's known by the player's name, giver and reason, as the list gives them.
- **A ban lifted while a server was away comes off it** on 0.10.12 too: known by its giver and reason, since the list no longer says when it was given. Someone else's ban given since is left alone.

## 0.6.4
**The watchdog's `no_joins` counts only players really trying to get in.** On 7 Nov 2026 it restarted our test server three times in 16 minutes as "nobody can join" (22:53, 22:57 and 23:09). Each time, a game was going on and players were getting in.

On Project Reclaimer 0.10, every game looks at a server's mods before it joins: one connection, which the server logs as `a visit (mods or a bot)`, then the player's own connection from another port. A look from the server list stops after the first. `no_joins` counted every one of those looks as a player trying to join, so on a busy server, people looking added up to "3 players connected in 5 minutes and none got in".
- **A visit is no try.** The connection a visit line is about no longer counts.
- **A player counts once**, however often they try: by their player ID on 0.9, by their machine's address on 0.10. `no_joins_connections` (3) is now that many different players. Its note in settings.toml says so after the update.
- **It says what it counted:** "3 players tried to join in 5 minutes and none got in".
- Replayed over that night's record (40 minutes, 51 connections, 26 players getting in), the old rule fires at the same three times and the new one never does. A dead server is still caught the same way: different players connecting who are never let in, or let in and dropped within 2 minutes.

## 0.6.3
**Huragok 0.6.3 sees that servers on Project Reclaimer 0.10.1 are on 0.10.1.** The 0.10.1 program reports its version as 0.10.0, both in `--version` and as Huragok signs in to its console. That's a slip in the release: the program's own updater goes by the release (v0.10.1), so it doesn't update again. Huragok 0.6.2 believed the number, and every server that had updated itself to 0.10.1 got caught in a loop:
- an hour later Huragok called it "still on 0.10.0", and restarted it to install 0.10.1 (at once when nobody was on, otherwise after its game);
- it found the file was 0.10.1 already;
- it then flagged the server "still on 0.10.0 after 0.10.1 was put in place: it runs another program file. Update that one by hand".

Nothing was wrong with the servers. Huragok now goes by the program file itself: its SHA-256 against the release's own checksum, which GitHub lists. The flags go when Huragok restarts on 0.6.3.
- **How Huragok knows a release.** It asks three sources, in this order:
  1. What the running server writes in its status.json. 0.10.1 puts its real release there, `health.version`.
  2. The checksum of its program file. Every release Huragok looks at or installs is kept in `records/program-releases.json`, and so is every release a server says it put in place itself.
  3. Only then, what the program says.

  That version is used everywhere in Huragok: the window, U, `check` and the update log.
- **A server updated from 0.9 can't lock Huragok out of its console.** 0.9 wrote `data/<server>/instance.json` at each start, with the RCON address, port and password it was using, and Huragok trusted that file over dedicated.toml. 0.10 never writes it, so on every server updated from 0.9 it holds 0.9's last values.
  - The risk: change the RCON password after updating, and Huragok would keep trying the old one. After five refusals the server locks this PC out of every console, all tools included, for 10 minutes at a time.
  - The fix: Huragok now uses `instance.json` only when the server wrote it at its current start (0.9). Otherwise it goes by dedicated.toml.
- **0.10's console is read again.** 0.10 reworded every line its supervisor prints, and 0.6.2 still looked for 0.9's. It missed:
  - a server updating itself (`[update] Project Reclaimer 0.10.1 is in place`), and that update failing;
  - the program restarting a server that crashed, stopped answering or ran out of memory;
  - Workshop installs.

  Each is read again:
  - A self-update is logged and followed: the others restart after their game, and the server is restarted off its old program file once nobody is on.
  - A crash the program restarts by itself reaches the log and Discord's crash alert.
  - A Workshop update that went in makes Huragok look at the mods again.
- **ODST servers start on 0.10.** 0.10 plays ODST, Firefight included, only with Halo 3's campaign beside it. An ODST server without it stops at once, every time:
  - first with `halo3/maps/info/halo3.campaign: The system cannot find the file specified`;
  - then with `Halo 3's campaign missions are not installed`.

  0.6.2 gave an ODST server Halo 3's and ODST's files only, so it never started (found on our test servers). Huragok now gets Halo 3's campaign for an ODST server too: from MCC before its start, linked when on the same drive, and also when a start fails with either line.
- **Classic networking is 0.10.1's default**, and D now says so (it showed enhanced as the default). `coop_network` takes 0.10.1's new `lockstep30` (30 ticks a second, as on the Xbox 360), beside `lockstep` and `host`. The master's port note says it's UDP too.

## 0.6.2
**Huragok 0.6.2 runs Project Reclaimer 0.10 and every Bungie Halo it plays.** Halo: Reach, Halo: Combat Evolved and
Halo 2 join Halo 3 and ODST: their files for a new server or an old one, their maps in every picker, the game types
each game's maps take, their mods, and the settings 0.10 added. 0.9 servers keep working as before until you update
them; Huragok offers the new games only to servers running 0.10.

**Before you update the servers to 0.10:** 0.10 names every player by a new network key instead of the player ID
their profile shows, and gives no way to tell which old ID a key belongs to. So Huragok meets everyone as a new
player: roles given in commands.toml, notes, strikes, mutes, stats and Discord links kept under a 0.9 player ID don't
follow them. Give your staff their roles again under the ID the window or `!whois` shows for them on 0.10. The
server's own admins, bans and roles (bans.json, dedicated.toml) take either ID, so those still hold.
- **Every program command finishes again.** On 0.10 the server program never ends a command (`init`, `check`,
  `content`, `mods`, `playlist`) while Huragok reads its output through a pipe: each one waited out its time limit (2
  to 15 minutes) and was reported as failed, and `new` hung making the server folder (seen on the host's test server, 6
  November 2026). Huragok now has the program write to a file and reads that: `content` takes 3 to 6 seconds.
- **Every game's files, from MCC.** The new-server wizard (N) lists the games MCC on this PC has and the game folder
  lacks, and copies the ones you pick (every game by default, not the campaigns): Halo 3 as before, then Reach (its
  multiplayer and Firefight maps, 7 GB), Reach's campaign (11 GB), Combat Evolved (3.3 GB) and Halo 2 (3.2 GB). On the
  same drive as MCC they're linked, not copied, and take about a second. **I** has a row for each (2 to 8) on 0.10,
  and `huragok steam files reach|reach-campaign|halo1|halo2` and `huragok new --games` do the same from the command
  line. Reach's, Combat Evolved's and Halo 2's files come from MCC only for now: there's no SteamCMD download for
  them yet. Reach's own game and map variants come along: 0.10's `init` leaves them out, and a server without them
  can't play Reach's own game types (`headhunter_054`); a game folder that has Reach without them gets them from
  MCC before its next start.
- **A server gets the games it plays.** Before each start Huragok works out which games a server's map, playlist or
  ODST setting needs (Halo 3 always: every game's maps are built on Guardian) and, when one is missing, holds the
  server and adds it from MCC, as it did for ODST. A failed start that says `this game folder has no Halo: Reach`
  fetches Reach, never Halo 3 again. A game folder that has Halo 3 is never pointed elsewhere because another game is
  missing. **I** and the window say which games each game folder has ("Halo 3, 27 multiplayer maps · campaign · ODST ·
  Reach with its campaign · no CE · no Halo 2").
- **An Every Halo starter package**: a playlist of twelve games, three each from Halo 3, Reach, Combat Evolved and
  Halo 2, each with game types its map takes; checked on 0.10. Packages can say which games they need
  (`needs_games = ["reach", "halo1"]`), and a server saved as a package says it for you.
- **The pickers list what a 0.10 server plays.** 0.10 lists its maps and game types in a new shape, which Huragok
  read as nothing at all: every map and game picker came up empty. It reads both shapes now. On 0.10, one listing
  gives every game's maps (Halo 3's, Reach's, Combat Evolved's, Halo 2's), the mods' maps, Halo 3's game types and
  every map and game variant, in about 4 seconds. A variant listed several times under one name (Reach's matchmaking
  has eleven "Slayer DMRs") shows once, with how many copies there are. 0.10 doesn't list Halo 3 mods' maps in that
  listing, so Huragok adds them from the content folder's mods. Campaign canvases are kept out of the map pickers.
- **Maps by game.** The pickers ask whose maps first (Halo 3, Reach, Combat Evolved, Halo 2, mods), then the maps. A
  map is written by its file name where titles clash: Halo 2's Lockout is `halo2_lockout`, as plain `Lockout` is
  Halo 3's Blackout, the way the program reads it.
- **Each map takes its own game's game types.** Combat Evolved's maps take only Combat Evolved's (Slayer, Capture the
  Flag, Oddball, King of the Hill, Race) and Halo 2's only Halo 2's (Slayer, Capture the Flag, Assault, Oddball, King
  of the Hill, Juggernaut, Territories); Reach's take Halo 3's game types or Reach's own variants. Rules and options
  aren't offered for Combat Evolved and Halo 2 games (the program refuses them there) or for Reach's variants, and
  Huragok saves those games as written, never renumbering their choices through Halo 3's options.
- **Playlists of 1 to 256 games on 0.10** (voted on from three up); 0.9 still takes 3 to 128. The status card says
  which games a playlist mixes ("· Halo 3, Reach, CE"), and a server playing one map says whose it is ("Slayer on
  Sword Base (Reach)").
- **0.10's refusals are shown in its own words.** A playlist or setting the program refuses is named by its reason
  (`game 2: no multiplayer map "Valhala" is installed`, `launch_timeout: 0 to 300 seconds`), not by the first line it
  printed.
- **The settings 0.10 added, in D**, for servers on 0.10 only: who gets in (`joins`, `join_gates`, `launch_timeout`),
  the next-game queue (`queue_mode`), the time after a game and before one (`post_game_seconds`,
  `start_countdown_seconds`), `tick_rate` (60, or 30 to save the host's processor), `stock_map_defaults`, other games'
  Forge objects on Halo 3's maps (`reach_objects`, `halo1_objects`, `halo2_objects`, `odst_objects`,
  `halo3_objects`, `forge_primitives`), voice (`voice_quality`, `voice_mute`, `command_echo`), `vote_kick_immune`,
  `kick_blocks`, `allow_bots`, `bind_address`, `network_model` and `coop_network`. `max_players` goes up to 128 on 0.10.
- **Reach, Combat Evolved and Halo 2 mods are mods.** The mod check called every mod not made for Halo 3 broken ("the
  server ignores it without a word"), and Huragok left them out of the Workshop mods it keeps up to date. On 0.10 each
  says which game it's for, and warns when the server's game folder hasn't that game's files. On 0.9 they're still
  refused, as 0.9 refuses them; a mod for a game no Reclaimer plays (Halo 4) is refused on both. Other games' maps
  aren't run through Halo 3's map checks.
- **0.10's server log is read again.** Every line now starts with a tag (`[server] `, `[rcon] `…) and some wordings
  changed, so most of what Huragok reads from the log went unseen: joins, the ballot, the countdown, uploads, sign-ins.
  Both shapes are read. The log a 0.10 server leaves from its last run, `server.previous.log`, is followed as
  `server.log.old` was.
- **A player's name is checked once it's known.** On 0.10 a player joins with no name; it comes a few seconds later.
  The word list's name check (`name_match`, banned names) ran at the join, on nothing, so a banned name walked in.
  It now runs the moment the name is known (Huragok asks for it as soon as the log says the player proved who they
  are), once per player and name. Vergil records the visit under that name, never a blank one, and a vote to kick
  "nobody yet" matches nobody.
- **Discord's join cards wait for the name too.** A 0.10 join is posted once its name is known, with the staff
  lookalike check; one who leaves before that is posted as they go, under the best name known. Every join is still
  posted once.
- **The watchdog counts 0.10's joins.** A player who connects but is never let in still counts as a failed join; on
  0.10 the log's join line counts as getting in, so a healthy 0.10 server isn't restarted when the console is away.
- **Joins at** (the window, Discord's Join button) comes from the server's status file on 0.10, whose log no longer
  says the address.
- **Linux runs 0.10's own program.** 0.10 ships a native Linux server and no longer runs under Wine. Huragok runs a
  native program directly (Wine only for a Windows `.exe`, as 0.9 needed), and its updater fetches the Linux download
  for the machine (x86-64 or ARM64) when a release has one. Windows is unchanged.
- **/strike offers your word list's lists.** Its `rule` box lists them as you type (`slurs`, `insults`…), each with
  what a strike would do to whoever's in the `player` box ("Strike 3: kicked for 1 day, then muted for 7 days"), or
  what its first strikes do; then `name`, to ban their name. A list that only reports isn't offered: a strike there
  does nothing. `/clearstrikes` offers the lists the player has strikes on, then `all`.
- **The ban can come before muted for good.** `1d, 3d, 7d, 30d, 180d, 5 | 2, 1d, 3d, 5d | 5` was refused ("the mutes are
  for good after 5 strikes but the ban comes after 5"). Now it's taken: muted twice; on the 3rd strike kicked for 1
  day, then muted 7 days once they're back (3 days then 30 days on the 4th, 5 days then 180 days on the 5th); banned
  on the 6th, before muted for good would have started. As before, the kicks' first number is how many strikes come
  before them: `5, 3d, 7d, 30d` kicks for 3 days on the 6th strike, then 7 days, then 30 days.
- **Pardons clear what they say.** `!pardonplayer Bravo slur` cleared every strike Bravo had: only a list's exact name
  counted, and anything else was read as the reason. A list is named as `!banword` names it now (`slur` is `slurs`), or
  by the name of a list taken off the word list that they still have strikes on. **Any other word is refused**, never
  read as the reason, and one close to a list's name asks "did you mean slurs?": a reason for clearing every strike
  comes after `all` (`!pardonplayer Bravo all he apologised`). In Discord, `/clearstrikes` with only a reason clears
  everything, and a `rule` box that isn't a list is refused the same way. Pardon strike on a card clears the lists of
  that card's strikes, not older ones (a card that only heard a word offered to clear yesterday's strike). A pardon
  after "kicked, then muted" lets them back on too.
- **Only Huragok and admins ban.** A moderator's strike (`!strike`, `/strike`, Strike on a card) whose next step is
  the ban for good doesn't ban: it goes to the admins as a request, as a probationary moderator's do, to confirm or
  deny (`!requests`, `!confirm`, `!deny`; in Discord its card, with `[feed.requests]` on). The admins may well ban them
  anyway. A Discord rank held on one server can't give a strike that would remove someone or ban (that reaches every
  server, as a kick with a time does); one that mutes, it can.
- **Discord: a player's name with a space is one player.** `/kick player:"Bob Smyth"`, with only Bob on, kicked Bob for
  "Smyth". A `#3` in a command with no server box (`/clearstrikes`, `/promote`…) is refused with more than one server
  up: it was the first server's #3. "Are you sure?" pressed twice runs once. `/changebanword` with every box empty asks
  first: it makes the list only report.
- **`/changebanword` changes only what you fill in.** A box left empty keeps that part of the list's steps, and `none`
  clears it (`bans: 5` alone used to take the mutes and kicks away). All three left empty is refused. In game,
  `!changebanword slurs | 1d | | 3` is still the whole new line, as typed.
- **A word starting with `#`** (`!banword #tag slurs`) is refused, and why: a line starting with `#` is a note. It
  crashed the command, and taking a line's first word off could turn the rest of it into a note.
- **Huragok always finishes stopping on Python 3.11.** A wait that a stop cancelled at the moment it was woken (the
  Discord queue, a console reconnecting, a server's refresh, the mod check) carried on instead, and the stop waited for
  it for good. Found by the Linux check; Python 3.12 and later never had it.
- **Huragok and the servers agree where the mods are.** The server program takes its content folder (and its
  Workshop items, SteamCMD and a few other settings) from a `RECLAIMER_DEDICATED_…` environment variable over its
  dedicated.toml. Huragok only read the file, so with one set, the server fetched and loaded mods in one folder
  while Huragok checked for, and swapped in, new versions in another: a mod update never went in. Huragok now takes
  these over as it starts: each one set is written into every server folder's dedicated.toml once (a switched-off
  server's too, and one made later), so they keep the folder they've been using, and it's no longer passed to the
  servers (with `backend = "command"` too). With `backend = "docker"` nothing is taken over: the containers'
  environment is compose's. Change them in the file from then on (G, D):
  a start with the variable unset forgets nothing. A server whose file can't be written is tried again at the next
  start. Servers given one absolute folder this way share it, as any servers sharing a content folder do (their mod
  updates go in once nobody's on). `RECLAIMER_DEDICATED_WORKSHOP_UPDATE_CHECK_MINUTES` is only left out:
  `[workshop_updates] check_minutes` sets that for every server. Other variables of the program's that are set are
  named in the log.
- **No restart for a mod update the server already put in.** The server program installs a Workshop mod's new
  version by itself during a game that doesn't use the mod. The restart Huragok had planned for it still ran after the
  game, or after half an hour of it, telling players it was installing the mod (seen on 3 November 2026). It's called
  off now. A restart planned for anything else (an admin's `!restartserver`, an update of the program) is never
  called off with it: the mod update waits for that one instead of planning over it.

## 0.6.1
**Huragok 0.6.1 starts players' stats.** Every game a server reports to the stats service is kept, from each
player's totals to the game's own medals, kills by weapon and who killed whom. Nothing to set: the servers already send
it. On its first start it also reads in what's been kept in logs/temp-discord/stats-reports, up to 30 days.
- **A server renamed or copied keeps its players' ranks.** One whose stats_server still pointed at Huragok's port for
  its old name reported every game into a port nobody listened on, and its players got no rank for those games (seen on
  the live servers, 3 November 2026). It now carries on with that port; a relay address Huragok knows nothing about
  goes back to the project's own service.
- **`!link` (Discord).** With `[link] enabled`, a player types `!link` in game and is told a code privately; `/link`
  that code in your Discord ties the two, and their stats show under their name there (`[link] names`; each can choose
  with `/link show`). `/unlink` undoes it. A link changes nobody's rank.
- **`!stats` in game, `/stats` and `/leaderboard` in Discord (`[stats] enabled`).** A player's record, and the best at
  anything counted: kills, K/D, wins, a medal, a weapon, over a period, on a server, map or mode. A name Vergil wouldn't
  let in a game reads "(name hidden)". They answer privately unless `[stats] private = false` (also on /huragok setup → Stats).
- **Seasons and Red against Blue.** Faculty start a season with `!newseason [name] [length]`; with no length it runs
  until faculty type `!endseason`. `!season` says how Red and Blue stand.
- **Discord: kept boards, game summaries, sides.** `[leaderboards]` keeps boards in the `stats` channel; after each game a
  Carnage report and its rare medals (`[feed.games]`), with a Kill feed button: that game's kills, who killed whom with
  what; `[sides]`: members and up choose a team (`!side red`, `/side`) and are put on it when that can't end the game,
  teams kept within 2; `!togglesides` stops it for them.
- **Huragok's roles (Discord).** Only Huragok gives them, and one given by hand is taken off: rank roles from Huragok's
  ranks (`/promote`, `/demote`), a role for the top of each leaderboard you pick, and a role for each side.
- **The top rank is called faculty now, not owner,** everywhere you read or type it: in game, in Discord, in the window
  and in your files. Once 0.6.1 has stayed up, `[owner]` in commands.toml becomes `[faculty]` (everyone in it kept), and
  settings that name the rank say `faculty` (settings.toml's `exempt_roles` and relay users; discord.toml's `[ranks] faculty`,
  `faculty_in_game` and the ranks in `close_rank`, `power_rank` and `raw_rank`), and so do the records of who gave each
  mute, kick, ban and !novote. Files and records that still say owner read the same, and a `[text]` rewording of
  `console.raw_for_owners` keeps working.
- **Faculty of the bot are faculty in game once linked.** Whoever claimed it (`/huragok claim`) and links their account
  is listed under `[faculty]` in commands.toml (and so is anyone named faculty on the Faculty panel, once linked): with
  writing that file by hand, the only ways to faculty. They say "Yes,
  that's me" first, and undoing the link undoes it.
- **With rank roles on, a rank role counts only on whoever Huragok gives it to:** one given by hand counts for nothing
  in Discord, and goes at the next look. Rank, top and side roles wait while linking is off, and while a role is one the
  bot can't give or one with two jobs (a rank role picked as a top role); setup says which. Have your staff `!link`
  before switching rank roles on: a rank role comes off anyone who isn't linked.
- **The boards don't discriminate:** a spot earned is shown. A name Vergil wouldn't let in a game reads "(name hidden)".
  A tie shares the place (two first, then third), and everyone tied at the top wears its role. All-time boards and
  season boards (in `season_channel`, or below the all-time ones), in your order; between seasons, the season just
  ended. `!season 3` and `/leaderboard season:3` for a past one. Red against Blue counts only Red against Blue games
  (not Infection or Juggernaut, nor a game with a third team). A card's medals, rarest first. One post a game: its
  rare medals are on its Carnage report.
- **Sides in the lobby too,** the teams kept even; whoever couldn't be moved there is moved during the round. Someone who
  switches team themselves isn't moved again that game. `[sides] force_for_season`, with `lock_for_season`: the side's
  forced, and `!togglesides` can't switch it off.
- **Going back to 0.6.0 once 0.6.1 has run a few minutes** needs faculty turned back into owner by hand: `[faculty]` to
  `[owner]` in commands.toml, `faculty` to `owner` in settings.toml's `exempt_roles` and relay users, and discord.toml's
  `faculty` and `faculty_in_game` to `owners` and `owners_in_game`, and `owner` again where `close_rank`, `power_rank` and
  `raw_rank` say `faculty` (or 0.6.0 opens them wider). 0.6.0 doesn't know faculty, and won't start without.
- **Settings a beta host set for what 0.6.0 hadn't built** (0.6.0 kept them as "Not used yet" notes) come back as you
  set them: `[link]`, `[leaderboards]` (its boards, when 0.6.1 can read them all), `[stats]`, `[roles]` (but `sync`,
  which meant something else then: switch rank roles on again yourself), `[channels] stats`.
- **logs/temp-discord keeps recording,** and now also each game's Kill feed as kept, each move sides makes (and the
  game's own refusals), and what each role-sync look changed (role names and counts, no user IDs): to check them
  against real games.
- **Checked before release:** two bug-hunting audits of everything new in 0.6.1, the second after the host's 22 calls
  were built (96 found, 95 fixed, one kept as it is; plans/bug-audit-0.6.1.md in the project's notes). Boards read in a
  thread of their own, so a busy year's board never holds up the servers, and a change to them shows at once.

## 0.6.0
**Huragok 0.6.0 adds a Discord bot, each host making their own.** It stays off until you set it up (J in the window; docs/discord.md).
The update downloads discord.py from PyPI. If it can't, the old version stays and says why.
In game: `!kick` takes a time (`!kick Bravo 7d cheating`). A moderator's is at most 1 day (`[automod] moderators_kick_at_most`).
With Discord set up, players get `!calladmin`, `!report` and `!mods`. Without it `!help` shows nothing new. Moderators' `!reports` is `!requests` now.
Vergil's line now says "kicked for 1 hour" instead of "removed for 1 hour", and `!whois` shows case numbers.
Your servers keep running while it updates.

### What you'll notice in game, with Discord off
| What | Before | Now |
| --- | --- | --- |
| A strike's line | `removed for 1 hour. Next time: removed for 1 day.` | `kicked for 1 hour. Next time: kicked for 1 day.` |
| With a mute | `removed for 1 day, then muted for 7 days` | `kicked for 1 day, then muted for 7 days` |
| `!whois` | `10-30 21:04 Server 1: ban 7d by Alice (!ban): cheating` | `10-30 21:04 case 17 Server 1: kick 7d by Alice (!kick): cheating`, old rows too |
| `!kick` | `<player> [reason]` | `<player> [time] [reason]`; `perm` is a ban |
| `!ban` | no time means for good | that, and a time makes it a kick that long |
| `!bans` | a ban with a time reads "banned" | reads "kicked" |
| A kick on another server | `Kicked from Server 1 by Alice (spam): you can join again in 7m.` | `Kicked from Server 1 by Alice: spam. You can join again in 7 minutes.` |
| `!mute` of someone who's left | `for 7d from now` | `for 7 days from now` |
| `!reports` (moderators) | the probationary moderators' requests | that's `!requests` now, and your `commands.toml` follows. `!reports` is what's open for staff on Discord, and isn't there without the bot |
| The relay, a word it doesn't know | `'foo' needs the admin role...` | `'foo' isn't a console command: help lists them.` |

- **Workshop mods are kept up to date by themselves, however they got there.** A mod copied
  into a server's `content/Mods` by hand that names a Workshop item is taken over: the
  Workshop's copy is fetched while the server runs and takes the hand copy's place after a game
  (the hand copy is kept in `content set aside`), and the item is listed in `[workshop] items`
  (`[workshop_updates] adopt = true`). A Workshop folder left behind by an item taken out of the
  list, which the server loads all the same, is listed again; **R** in the window switches its
  files off now. An item added to the list is fetched at once. The Forge layouts mods ship are
  copied into `content/Maps` and follow each new version (`[workshop_updates] layouts = true`);
  one you changed there is left alone. Players read `[^_^] YOUR TAX DOLLARS AT WORK! A new version
  of HugeGrass is out: this server restarts after this game to put it in.`; with nobody on it
  restarts at once and the log says why. Discord's line names the mod and its dates. See
  managing.md, "Workshop mods Huragok finds".
- **A ban is for good, and anything with a time is a kick.** Underneath it's the server's timed
  ban, with the reason `Kicked for 7 days: cheating`, so the server tells them how long is left
  each time they try to join. Whoever kicked reads `Bravo is kicked for 7 days: the server tells
  them how long is left each time they try to join.` Over the limit: `A moderator's kick lasts 1
  day at most here: an admin can make it longer.` Timed kicks are on `!kicks` for as long as they
  run. See [commands.md](commands.md#kicks-with-a-time-and-bans).
- **Two rank changes you should know about.** A moderator's `!pardon` now lifts a kick with a time,
  if a moderator could have given it: a longer one takes an admin, whoever gave it. And anything
  with a time leaves someone's role alone: only a ban for good takes it.
- **The word list can have a line with no words:** `| 1d, 7d | 2, 1h | 3 | voice`, a ladder only
  staff climb, with `!strike Bravo voice`.
- **A line of the word list with nothing in its mutes, kicks and ban only reports:**
  `theword | | | | badwords`. Nothing is done or said in game and no strike is counted; each time,
  the staff get a ticket on Discord with what was said, and decide. A name with one of its words
  isn't kicked: a ticket asks **Ban the name** or **Allow name**, and moderators in that game are
  told, to them alone. Up to now such a line was the server's kick every time: the update writes a
  `0` into the kicks of yours (`kickword | | 0`), so they go on kicking, and the log names them.
  `!unbanword` takes several words (`a, b`), one line's (`a | slurs`) or a whole line (`| slurs`).
  See automod.md, "Lists that only report".
- **The relay** refuses an address or range that someone of the moderator's own role or above is on.
- **Smaller:** an `!unban` passed around the servers is one line on the record. A confirmed request
  whose action failed stays waiting, and says why. Saving a file while a virus scan has it open is
  tried again. The dashboard says in red when `settings.toml` has changed since Huragok started.
- **The temporary record** from 0.5.2 (`logs/temp-discord`) stays until the version that brings
  players' stats, not 0.6.0 as its notes said. It and its stats reports are now pruned after 30 days, a day that's over is gzipped, and players' totals are read every minute during a game (every 15 s came to about 5 GB a month for a busy server; now about 125 MB).
- **Playlists by player count** (G, a server, then **P**): a playlist for each range of players,
  `up to 10`, `11 to 50`, `51 and up`, put in rotation by the Superintendent as players come and go.
  It writes the server's `playlist =` once a new count has lasted 30 seconds (you can change that),
  each playlist checked by the server's program first, and the server plays it from its next vote,
  without a restart. Off until you set it up, and off puts the default back. A playlist `max_players`
  never reaches is a warning, not a refusal. With Discord, each change posts in `games`
  (`games-playlist`). It's kept in `playlists-by-players.toml` beside the server's `dedicated.toml`, so
  an older Huragok put back ignores it. See [setup.md](setup.md#what-a-server-plays-g-in-the-window).
- **Fixed in the audit before 0.6.0** (84 fixes). The ones you
  might have met:
  - `start.cmd stop` never finished if a server was started, restarted or had its countdown cancelled while it ran.
    While every server is being stopped, those are refused now.
  - Closing or updating Huragok waited for a SteamCMD download or a `dedicated init` to finish, for hours sometimes.
    Closing ends them now.
  - Linux: stopping Huragok's service stopped every server with it. The unit has `KillMode=process`: switch Start at
    Boot off and on again to rewrite yours.
  - With the servers on another drive from Huragok, every server program update failed. It copies across drives now,
    and puts the old ones back across drives if it has to.
  - A server given its own content folder still changed the shared folder's mod list. Switching a mod off in a
    folder other servers share now names them and asks first.
  - Word list: `badword1`, `1badword` and `kys2` got past it. A "kick, then mute" mute ran out during the server's own
    kick; it starts when they're back now. One line Vergil skipped stopped every `!banword` from working.
  - Discord: a rank held on one server could reach every server, from the console, a time typed in /kick's player box,
    or a card's Confirm. Confirm pressed twice acted twice. A form acted on whoever the card was about when it was
    sent, not when it was opened. The claim code's limit on wrong guesses never ran out. A public answer showed whole
    player IDs to the channel.
  - Renaming a server left its console log, FAULTED record and playlist history under the old name, and renamed the
    folder under any other server running from it.
- **Your calls on what that audit found.**
  - **Restarts aren't held to a number an hour any more.** Updates and the watchdog restart a server when it needs
    it; `[restarts] restarts_per_hour` is gone (the update takes the line out, or makes a number of yours a comment).
    More than 6 automatic restarts in an hour are said in the log, nothing more. The daily restart is skipped for a
    server restarted in the 6 hours before it: it's fresh already.
  - **A FAULTED server stays FAULTED through Huragok's own restart** (a self-update), its next try when it was due.
  - **Playlists by player count:** during a game, a change waits for the game to end, and is made only if the count
    still wants it then. Back down to a smaller playlist only 2 players below where the bigger one starts (with a
    cap of 10: up at 11, down at 9; M on the G -> P page changes it). Nothing changes in a server's first 10
    minutes, while its players come back.
  - **The watchdog's memory case only warns unless you turn it on** (`memory = "act"`; the update makes the old
    "act" a "watch" where `memory_mb` was never set). It counts once a run has settled (`[restarts]
    min_uptime_seconds`, whose note says so now), and only memory grown past `memory_mb` from what the settled run
    used. The slow and very slow cases wait for a settled run too.
  - **Lifting takes the rank of whoever gave it:** a moderator's `!unmute`, `!allowvote` or `!pardon` of an admin's
    mute, `!novote` or kick is refused, and says who gave it. Vergil's own can be lifted as before.
  - **Probationary moderators** have 5 requests waiting at most, and theirs are dropped once they aren't on probation
    (demoted, banned, taken out of `commands.toml`).
  - **Kicks passed around the servers**, and kicks waiting for someone away, outlast Huragok's restart.
  - **`!novote`:** a vote called under the name of someone else on is still the caller's, when the server's name
    suffix picks them out.
  - **Discord:** a ticket's card that Discord took but answered too late for isn't posted a second time.
  - **One server's console not answering** holds up only that server's work: Vergil and the rest carry on for the
    others, and that server's work is paused for 10 minutes if it keeps overrunning (the dashboard says so).

**Off until you set it up:** `discord.toml` starts with `mode = "off"` and every feature off. With
the mode off nothing goes to Discord, not even the start loop's webhook, and discord.py isn't
imported. **Not switchable:** kicks with a time, the wording above, the temporary record.

### The Discord bot
Each host makes their own bot in Discord's developer portal; Huragok runs it. No port to open.
[discord.md](discord.md) goes from nothing to a bot that answers, in about ten minutes.

- **Three modes:** off, webhook only (posts, no bot), or your own bot.
- **Setting it up:** J in the window, or `/huragok setup` in Discord, where **Recommended** turns on
  what staff need and says what's left to do. `/huragok check` says what's wrong, `/huragok gallery`
  shows every message, and J, Z starts over. Changes apply within seconds, with no restart.
- **Ranks:** Discord roles mapped onto Huragok's ranks, and nothing counts until it is. Owners by user
  ID, with a claim code. A role can count on only some servers: what reaches every server takes the
  rank someone holds on all of them.
- **The channel decides the shape:** tickets in `staff`, `reports` and `alerts`; records in `logs` and
  `huragok-logs`; posts in `status`, `info` and `games`. Every message has its own line: channel,
  colour, on or off, ping, and whether it makes a sound.
- **One incident, one card,** updated in place, with Mute, Kick with a time, Let back, Ban, Strike,
  Pardon strike, Warn, Whois, Said, Add note, Discuss, Acknowledge and Close, each needing the rank its
  command does. A **Now** field says where the player is and how they stand. One live card per player
  for Vergil's strikes, and a card in a log channel keeps its buttons.
- **Feeds:** what moderators and Vergil did, votes, alerts that close when it's over, servers, games,
  joins, a watch list, calls for an admin, probationary moderators' requests, an audit log.
- **The status board** and more: a live card per server ("Stopped" isn't "Offline", and it stays Online
  through a countdown), seeding pings, `/notify`, the bot's status line, bio and nickname, channel names
  and topics, voice channel status.
- **Every in-game command as a slash command,** at your rank, with a box for each thing it takes. In
  Discord some have the name that doesn't mislead: `/letback`, `/bannedwords`, `/bannednames`,
  `/clearstrikes`, `/reloadserver`. The word list's commands have a box for each part of a line
  (`/banword words: hello mutes: 1d, 3d kicks: 1h bans: 4 listname: badwords`, in any order), and
  `/bannedwords` and `/bannednames` show everything, over as many messages as it takes. `/server` shows a server's state and, for those with the rank, its power buttons.
  `/tickets` lists what's waiting, reports first, with what's been done.
- **The typed console:** lines in a private channel run on a server, as your rank allows. Answers never
  show an address. It clears itself when it's quiet, keeps what was said as a file in the logs, and
  never touches what was there before it first looked.
- **Notes and flags** on players, shown on `!whois` and on cards.
- **Reports:** `!report` in game, `/report`, or a right-click. A report makes a sound, moderators in game
  are told of reports and calls, and whoever reported is told when staff act. A moderator's strike typed
  in game goes on an open report's card. Quoting a listed word in `!report` or `!calladmin` isn't struck, once a minute: a second within the minute is chat like any other.
- **Who a list offers:** as you type a player, `/unban` lists who's banned, `/mute` leaves out who's muted, and so on, each saying how they stand. A whole player ID works in any of them, and what's posted calls someone by the name they were last seen with.
- **Several roles on a ping:** any line of `[messages]`, and Contact's `thread_role`, can be a list. **Who gets told** and each line's panel take as many as it's for.
- **The watchdog's word for a stopped server:** its line in the log, `!health` and `/health` said `healthy · RCON 1 ms` for as long as a server stayed stopped, from what it last saw. They say `stopped` now, or `not answering` when the console's gone and it isn't known why.
- **Appeals:** `/appeal`, in a channel of its own or in `reports`, with **Lift it**, **Shorten it** and **Deny**, told by DM. **Deny** says whether they can appeal again: after the usual wait, another, or no more; **Let them appeal again** undoes it. Codes are random and
  kept. A name alone is accepted unless `code_only` says otherwise, the card says which it was, and only
  a code counts against the player for the wait. An accepted appeal against Vergil takes that strike off.
- **Contact staff:** a button that opens a private thread with the staff.
- **The start loop** can say Huragok is down, through a webhook, when the bot can't.

**What's not in it:** linking Discord accounts to players, role sync, stats, leaderboards, medals, game
chat, minigames, or moderating the Discord itself.

### If you ran 0.6.0-beta.1
Your `discord.toml` is brought up to date as it starts. The token, the mode, which Discord, your
owners, ranks and channels stay, and so does what you set. The log says what it did, along these
lines (the numbers are yours):

```text
discord.toml: [channels] public is status now: only the server cards go there. Make an info channel for the rest
discord.toml: appeals have a channel of their own to set in [channels]: until then, they stay in reports
discord.toml: [reports] buttons: the ones this version has
discord.toml: 69 settings that did nothing any more are gone
discord.toml: feeds ping: each message has its own ping now, and it's on those lines
discord.toml: 53 settings for what isn't built yet are gone: they come back with the version that builds them
discord.toml: [contact] ping is [contact] thread_role now
discord.toml: who can type console lines is [console] raw_rank now: admin
discord.toml: 20 new settings
discord.toml: Huragok's notes as this version writes them
```

- **Make `info` and `logs` channels,** and tell Huragok which they are: most of what used to go to
  `public` goes to `info`, and moderators' actions go to `logs`, which has nothing to fall back on.
  `/huragok check` says what's waiting for one.
- **Settings for what isn't built are gone:** `[link]`, `[roles]`, `[chat]`, `[stats]`, `[achievements]`,
  `[leaderboards]`, `[matches]`, `[community]`, `[games]`, `[moderation]`, `[feed.kills]`, and the
  channels `stats`, `chat`, `minigames` and `minigames-logs`. As it shipped, each just goes. Anything you
  changed stays as a comment saying so, for the version that builds it.
- **Some have a new name,** and yours moves: `[contact] ping` is `thread_role`; `[console] raw` and
  `[ranks] moderators_raw_console` are `[console] raw_rank` (moderator, admin, owner or off); `[commands]
  message_menu` is `[reports] right_click`; `[status.seeding] notify_me` is `[notify] enabled`, with its
  own `cooldown_minutes`; the line `seeding-notify` is `notify-told`; a line's `remove_after` is
  `remove_after_minutes`. `[feed.calls] mods_command` is gone: `mods` under `[off]` in `commands.toml`
  does it, and false moves there.
- **New settings:** `[reports] tell_in_game, tell_reporter, acted_after_hours, most_at_once`; `[appeals]
  lift_clears_strike, code_only`; `[contact] cooldown_minutes`; `[tickets] evidence_minutes`.
- **The backup:** the file as it was is in `records/previous-files/<version>/`, with its token and webhook
  addresses left out of the copy. The copy the first beta kept has them taken out too.

## 0.6.0-beta.1
**The Discord bot's foundation: a beta, the first of several.** 0.6.0 brings a Discord bot
in stages, each a beta; this one is what everything else stands on. It posts nothing by
itself yet. Your own bot (each host makes their own), its setup, and the way it speaks.
Nothing changes unless you set it up: a new `discord.toml` starts with the bot off.

- **`discord.toml`:** a new file, every setting there is, each with its note, every feature
  off. Huragok reads it again within seconds of it changing. A setting it doesn't know is
  only a warning, and a mistake in it never stops Huragok: at the start the bot stays off
  and says why; later, what was in force stays until the file is right again.
- **Three modes:** off, webhook only (posts, no bot), or your own bot.
- **J in the window** sets it up a step at a time: the mode and the bot's token (checked
  before it's kept, and never shown), the invite link with what the bot needs, which
  Discord, Discord roles onto Huragok's ranks, the channels features share, each feature's
  state and its switch, a check of everything, a test post, a claim code.
- **`/huragok` in Discord** does the same with Discord's own pickers, for owners: `setup`,
  `features`, `check`, `test`, `reload`, and `claim <code>`, which makes whoever types the
  window's code an owner. Every answer is private.
- **Ranks:** no role means anything until it's mapped. A mapped admin role is admin on every
  server. Owners are people, named by user ID, never a role.
- **Who speaks:** the Superintendent, Vergil and Huragok post under their own names through
  a webhook the bot keeps in each channel (without Manage Webhooks, as itself); `voice =
  "plain"` drops the theme, and `[text]` rewords anything.
- **Keeping to Discord's limits:** everything sent waits in one queue, most urgent first,
  only the newest of an edit, at each channel's pace, and never into a "slow down". Slash
  commands are registered only when they change, logins are counted, and past
  `logins_per_day` the bot stays off until tomorrow rather than risk the token.
- **The start loop** can say Huragok is down, through a webhook (J → L), when the bot can't.
- **The temporary record:** player IDs are now hidden in field names too (the stats service
  answers some requests with them there).
- **New package:** discord.py, which the update installs.

## 0.5.3
**Probationary moderators: bring new moderators in on probation.** A new role between
member and moderator. They use moderators' commands, but each kick, mute or strike is a
request a moderator or admin confirms (`!reports`, `!confirm 3`, `!deny 3`) before it
happens; `!confirm 3 strike slurs` does something else instead. A moderator promotes a
member to it with `!promote`, an admin promotes them on to moderator. Install it with U:
your files read as they did.

- **The ladder:** player, member, probationary moderator, moderator, admin, owner.
  `!promote` and `!demote` move a step at a time, as before: moderators make members and
  probationary moderators, admins make moderators, owners make admins.
- **What they can do:** the looking commands work as for a moderator (`!players`,
  `!whois`, `!said`, `!kicks`, `!mutes`, `!rules`, `!roles`, `!reports`…). The ones that
  name a player become requests: they read "Sent for review as #3", every moderator and
  admin on any server is told privately (`[o_o] BE A HERO! REPORT VIOLATORS! …`), and the
  player named reads nothing.
- **Deciding:** `!reports` lists what's waiting on every server; `!confirm <number>`
  makes it happen as the confirmer's own, on the server the player is on now;
  `!confirm <number> <command> [words]` does that to the same player instead (a strike,
  a longer mute); `!deny <number> [why]` turns it down. A request's number is the lowest
  free one; a decided one frees it.
- **Nothing runs out:** a request waits until someone decides it, and what's confirmed
  happens then, even to a player who has left: a mute as they next join, a kick keeps
  them off every server for 10 minutes from the confirmation, a warning waits for their
  next join.
- **Their record:** they're told how each request went (now, or as they next join);
  `!whois` shows their tally; the ledger keeps "requested by" beside each action.
- **In `commands.toml`** a probationary moderator is listed under `[member]`, with a note
  saying what they are, and Huragok's database marks them: an older Huragok, if an update
  is ever put back, reads the file and sees a member. `!reports`, `!confirm` and `!deny`
  are listed under `[moderator]` by the update, once it has settled.

## 0.5.2
**Huragok keeps a record for 0.6.0's Discord bot and players' stats.** While people
play, it writes down what your servers send (every kill, each game's start and end, the
players' totals, the report each game sends the stats service) in `logs/temp-discord`,
for whoever builds 0.6.0. Nothing in it is private: no IP addresses, player IDs replaced
by stand-ins, chat as its length only. Always on until 0.6.0; send that folder when asked.
Install it with U: your files read as they did.

- **What's in it:** `logs/temp-discord/temp-discord-<day>.jsonl` (a file per UTC day,
  kept 30 days): every event Huragok sees, the console's `players` reply (each player's
  team, score, kills, deaths, assists, betrayals, suicides, engine number and service
  tag) at each phase of a game and every 15 seconds while one is on, and `status` at each
  phase. Player IDs become `P-` and ten letters, worked out with a key in
  `records/temp-discord.key` that stays on your machine.
- **The stats reports, in their own folder:** after each finished game a server reports
  it to Project Reclaimer's stats service, which gives back each player's rank. Huragok
  now stands in the middle: the report is passed on exactly as the server sent it and the
  service's answer passed back (players' ranks are recorded as before), and a copy of
  both goes in `logs/temp-discord/stats-reports/` (a file per day, kept until 0.6.0). It
  starts with each server's next start, once Huragok knows where that server reports (its
  `dedicated.toml`, or the server saying so in `server.log` as it starts). Huragok points
  each server's `stats_server` at itself while it runs and puts it back as it stops, so a
  server restarted while Huragok is away reports straight to the service. A server set to
  `"off"` is left alone. If the service ever turns down two reports in a row that came
  through Huragok, Huragok steps aside for that server for good: ranks come first.
- **New lines Huragok reads in server.log:** where a server reports finished games
  (`Stats reporting to …`), each report, each player's rank as the stats service gives it
  back (`Stats recorded: … is Sergeant grade 2 (37 EXP, skill 21)`), what went wrong with
  a report, game countdowns, an early end, team changes and the engine's match report.
- **Nothing to set:** no switches. 0.6.0 takes all of this out again once it's built on
  what this finds.

## 0.5.1
**Every line players read is the Superintendent's now, Vergil mutes before it kicks,
and there are new commands.** Each line opens with its face and one of its own phrases
from Halo 3: ODST (`[>_<] CRIME DOESN'T PAY!`). The word list's parts are now `words |
mutes | kicks | ban | name`: your `automod.txt` is brought over by itself. New:
`!novote` for vote spammers, `!respawn` for stuck players, and `!restartserver 7m` or
`gameover`. Install it with U: your files read as they did.

**The Superintendent is watching.** Every line Huragok sends players now opens with
the Superintendent's face, as its cameras showed the squad (`[>_<]`, `[^_^]`…), and one
of its own phrases, word for word from Halo 3: ODST and Bungie's "KEEP IT CLEAN"
campaign, then says plainly what happened, why, and what comes next.
A host's own `[automod] messages` keep their words.

- **Automod's face and phrase harden with what Vergil does:** `[o_O] KEEP IT CLEAN!`
  for a mute, `[>_<] CRIME DOESN'T PAY!` (Vergil's, over the Data Hive's speakers as the
  corrupt officer dies) for a removal or a ban. A name kick reads `[o_O] KEEP IT CLEAN!`,
  a muted player joining `[-_-] KEEP IT CLEAN!`.
- **Everyone reads why.** Once a strike is acted on, everyone on that server reads
  `[^_^] YOUR TAX DOLLARS AT WORK! Vergil caught Bravo (slurs, strike 2 of 3).` The server's
  own line only said what was done. It's the new `public` message under
  `[automod] messages`; `public = ""` turns it off. Messages can use `{notice}` (the
  face and phrase) and `{player}`.
- **The rest:** a countdown reads `[o_O] PLEASE REMAIN CALM!`, a restart planned for
  after the game `[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS!`, the restart itself
  `[-.-] PARDON OUR DUST! Server is restarting now: join again in a minute or two.`, a
  cancelled countdown `[^_^] … Keep it clean!`, a `!warn` `[o_o] OBEY POSTED LIMITS!`, a
  promotion `[^_^] WELCOME! ACCESS GRANTED!`, a vote to kick a member refused
  `[^_^] BE A HERO! REPORT VIOLATORS!`, and the voice toggles `[-.-] PLEASE REMAIN
  CALM!` (off) and `[^_^] YOUR TAX DOLLARS AT WORK!` (on).
- **For your own messages,** the notes in `intervalmessages.txt` list some of the
  Superintendent's phrases, with examples that use them.

**Vergil mutes first.** Each line of the word list now goes mutes, then kicks, then the
ban: `words | mutes | kicks | ban | name`. Your word list is brought over by itself.

- **The new order.** The mutes come first, from the first strike: `1d, 3d, 7d`, with a
  number alone last for muted for good (`1d, 3d, 7d, 8`) as before. The kicks start
  with how many strikes come before them, then each kick's time: `3, 1h, 1d` (with the
  number left out, once the mute times are used; with a number alone, the server's own
  kick). A mute time past the start of the kicks kicks, then mutes, as a kick time past
  the mutes did. Muted for good counts every strike: on a line that kicks by then, each
  strike after it kicks, then mutes for good.
- **Your word list is brought over by itself.** Read the new way as soon as this
  version starts, and rewritten so a couple of minutes later (the version before would
  take the mutes for kicks), with this version's notes: each line's mute times move
  first, and the strikes that came before the mutes now come before the kicks.
  `word | 1d, 2d, 3d | 3, 4d, 5d, 6d, 6 | 10 | hate` becomes
  `word | 4d, 5d, 6d, 6 | 3, 1d, 2d, 3d | 10 | hate`. A line that only muted still only
  mutes, and one that only kicked still only kicks; kick times that would now come after
  the ban are left out (the log says which line). The file as it was is kept in
  `records/previous-files/`.
- **`!banword` and `!changebanword`** take the parts in the new order:
  `!banword word | 1d 7d | 2, 1h 1d | 5 | slurs`. A count first in the mutes, as the old
  order had it, is refused with where it goes now. D → A asks about the mutes first.
- **Of two lines one message trips,** the heavier next step counts: a mute, then a kick
  (a mute after it or not), then the ban.

**`!novote` stops a player calling votes.** For vote spammers: `!novote Bravo 10m
spamming votes` cancels every vote Bravo calls the moment it opens, and tells them
why. They can still vote yes or no on everyone else's votes. Any time works (`30s`,
`10m`, `2h`, `1d`, `2w`); with no time (or `perm`) it lasts until `!allowvote Bravo`.

- For moderators and up. Everyone reads `[-_-] OBEY POSTED LIMITS! Mod took Bravo's
  votes away for 10 minutes: spamming votes. Any vote they call is cancelled.`
- It follows the player ID, so rejoining or a new name keeps it, and so do Huragok's
  restarts. It's on every server, or only the one it was given on with
  `[automod] across_servers = false`.
- `!novotes` lists whose votes are away, numbered for `!allowvote @number`, and
  `!whois` shows it under "Now".
- Your `commands.toml` lists `!novote`, `!allowvote` and `!novotes` under
  `[moderator]` a couple of minutes after the update starts.

**`!respawn` for stuck players.** A player stuck in a wall or under the map types
`!respawn` (with a reason if they like) and comes back to life on their own team;
admins type `!respawn Bravo` for someone else. Everyone reads `[o_o] DETOUR! PROCEED
WITH CAUTION! Bravo respawned on Red team: stuck in a wall.` The server has no kill
command, so Huragok moves them to another team and straight back, as the game's admin
menu does: team games during a round only, not a team's last player. Once a minute for
your own.

**`!restartserver` takes a time, or `gameover`.** `!restartserver 7m lag` counts
down 7 minutes (up to an hour), with the usual warnings below it (5, 3 and 1
minutes, 30 seconds). `!restartserver gameover lag` restarts once this game ends;
everyone reads `[o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after
this game: lag (requested by Alice).` Without either, it's the usual countdown, as
before.

- A restart a person plans for after the game (`gameover`, or the window's R) no
  longer counts against `[restarts] restarts_per_hour`, the limit that catches
  restart loops: like a restart now, it's a person's choice, not a loop.

**Fixed:** three or more copies of Huragok started at the same moment over a lock left
by one that's gone could leave two of them both holding the folder. One at a time
clears it now.

- A ban (or an unban, an admin, a VPN allowance) the server couldn't save, because
  something had its ban list open at that instant, was lost. Huragok sends it again a
  moment later.
- A player Vergil removed read why twice, Vergil's line and then the server's ban
  reason. They read it once now.

## 0.5.0
**Moderation you can rely on: every command picks the right player (names with spaces,
players who share a name told apart and picked by number), mutes that last through
restarts, a kick or ban that reaches every server, a ban list of its own for every
server, and the word list changed from the game.** It also checks every mod before a
game trips over it, and says your interval messages (a Discord link, the rules) on
every server or just one. Install it with U: your files read as they did. `settings.toml`
gets two lines under `[automod]` (`name_match`, `across_servers`), `beta = false` under
`[updates]`, and `"bans"` taken out of `[setup] share`, `commands.toml` has `!banname` moved to `[admin]` as Huragok
starts, and the new commands listed a couple of minutes later. Servers that shared one
ban list each get a copy of it as they next start: nobody is unbanned. Huragok's
folder and every server folder get an `intervalmessages.txt`, with how to set them up
and no messages until you add some. The notes in all your files become this
version's, with every note of your own kept where you put it.

- **Interval messages.** `intervalmessages.txt` in Huragok's folder holds the messages
  every server says, and the one in each server folder that server's own: one per
  line, how often, a bar, then the message as players read it
  (`30m | Join us on Discord: discord.gg/yourserver`). Each is said to everyone on the
  server again and again, after its own time (`30s`, `10m`, `1h`, `1d`, or `1h30m`;
  once a minute at most), and a long one goes out as a few lines. Messages with the
  same time take turns: two every 30 minutes go out 15 minutes apart, each every 30
  minutes, a server's own taking turns with the ones for every server. A message's
  clock starts when Huragok first sees the server up, and one that comes due while
  nobody's on (or while the server is down) waits for its next time, so nobody joins
  to a pile of them. Edits apply within a few seconds, and a message that was there
  keeps its time. A line that can't be read is left out and named (in the log and in
  `check`); the others are still said. **D → I** adds messages (a time picked from a
  list, or typed) and takes them off; a server's page in D has **I** for its own. O
  opens either file. `check` lists every server's with any line left out and why. The
  update writes both files, with their notes and no messages; a new server gets its
  own as it's made. There are no in-game commands for them yet.

- **Is each mod good to go?** Huragok reads every server's mods the way the server
  program does and says, for each, good to go or what's wrong, before a game trips
  over it: a map the server skips because no description names it (the server pairs
  a map with the `multiplayer/*.json` whose `ScenarioFile` ends in the map's file
  name), an old copy of a map left beside the new one (the live server's
  `SomeMap-old.map`, skipped at every start), a mod made for another
  game (ignored without a word), a Workshop item missing files or copied in by hand,
  two maps with one map ID, a Forge layout made on a map that isn't installed, a mod
  too big for players to download, character mods without Halo 3's 27 multiplayer
  maps. It shows in G → the server → 3, in `check`, and in the log as Huragok starts
  and whenever a mod's verdict changes.
- **What the server says about mods while it runs** is now read: characters or a mod
  package left out, mods it doesn't share, too many mod maps for one session, Forge
  objects left out, unreadable variant files. Each is a warning once a start, with
  what it means. A Workshop download or install that fails (incomplete, an account
  without MCC, a different item, another game's mod…) is a warning with what to do;
  some were logged as plain information before.
- **Why a mod map was skipped, in detail.** When the server can't read a mod's map
  it says only "its tag index is damaged" (or "its cache is damaged", "it is not a
  Halo 3 cache", "it has no scenario"), and each of those covers many faults. Huragok
  now reads the map file the way the server does and adds a `why:` line under the
  warning naming the part that is broken (a tag table that runs past the end of the
  map's tag data, more tags than the server takes, a file cut short before its
  header's length…), with the Workshop upload's date to quote to its author, and
  what to do. The Workshop screen says the same. A broken Workshop upload on
  20 October, replaced by its author 45 minutes later, showed the
  server's reason alone wasn't enough to act on.
- **Admins change the word list from the game.** `!banword newword slurs` adds a
  word to the `slurs` line, with its steps (`slur` finds it too); a line that isn't
  there gets an answer with the command to make it. A new line is written as the
  file has them: `!banword newword | 10m 30m 1h 1d 7d | 5, 1h, 1d, 3d, 7d | 10 | hate`
  (in game the times can be split by spaces). It applies at once, in chat and to anyone on with the
  word in their name; a word the list already catches isn't written twice, and a
  mistake is answered with what's wrong and nothing written. `!unbanword <word>`
  takes one off (a line left with no words goes too). Both are admins'.
- **Muted for good after a number of strikes.** The mutes part of a line can now end
  with a number alone (no `s`, `m`, `h`, `d` or `w`): how many strikes come before the
  player is muted for good, counted as the ban counts them. `meanword | | 5, 1d, 3d,
  7d, 8 | | mean` kicks five times, mutes 1 day, 3 days, then 7 days, and mutes for
  good from the 9th strike, with no ban. A bigger number repeats the last time until
  then. A line without the number reads as before (the last time repeats, and `perm`
  last is still for good from that mute). On a line with no ban, players read
  "strike 7 of 8", as they do on the way to a ban. D → A asks for the number after
  the mute times, and `!banword` and `!changebanword` take it (`5 1d 3d 7d 8`).
- **One list for words and names.** A word in `automod.txt` already kept a name
  with it out, but only standing alone: with `hitler` listed, the live server's
  Hitler was kicked and DasHitler and HiElleHitler weren't. Now a listed word
  catches a name anywhere in it (DasHitler, xXhitlerXx, HITLERFAN), which is the
  new `[automod] name_match = "anywhere"`. A server that lists short words can pick
  `"words"`: the name is taken apart where its capitals and digits change and the
  word must stand on its own (DasHitler yes, dashitler no). Either way a listed
  number isn't caught inside a longer one (`88` isn't in Mike1988), and a line's
  `-word` exceptions still let a name through. Every name kick now reads "banned
  name", whichever list caught it. `names.txt` stays, for a name that isn't a word
  to ban in chat. Huragok adds the `name_match` line, with what each choice does,
  to your `settings.toml`.
- **`!banname` is an admin's command** now, beside `!banword`. If your
  `commands.toml` has it under `[moderator]` (where every version from 0.4.0 put
  it), Huragok moves it to `[admin]` once; put it back to keep it your moderators'.
  Moderators still ban a player's name with `!strike <player> name`.
- **Names with spaces work in every command.** `!strike nate higgers name` read
  "nate" as the player and "higgers" as the rule, and so did `!warn`, `!mute`,
  `!kick`, `!ban` and `!pardonplayer` with any name of more than one word (quotes
  worked, but nobody knew). The player is now the longest name the line starts
  with, of someone on the server or a name Vergil has seen: `!mute nate higgers 30m
  being rude`. A typo after a shorter name (`!kick nate higgins spam`, with Nate and
  Nate Higgers both on) acts on nobody and asks for the `#number`. Apostrophes in
  names and reasons stay as typed (they were mangled in `!team`, `!admin add` and
  some reasons). `!whois` finds someone who left, by a name they used, and
  `!startvote kick` takes a player as `!kick` does: never by a name's start, never
  someone of your role or above.
- **Players who share a name are told apart.** Every command that takes a player now
  finds them the same way, and when a name is more than one player's it acts on
  nobody: you get each of them with how their name is written, their team, how long
  they've been on (or when they were last here, or the server they're on), their
  role, a mute and the start of their player ID, numbered: `#4` for someone on this
  server, `@1` for someone who isn't. `!ban @1 7d cheating` bans exactly that one, by
  player ID. A command declares the player it takes, so every new one gets the same
  guards (and rank: nobody acts on their own role or above).
- **Lists to pick from.** `!bans` (admins: who banned, why, how long is left),
  `!kicks` and `!mutes` (moderators) and `!bannames` number their entries, so `!unban
  @2`, `!pardon @1`, `!unmute @3` and `!unbanname @1` lift exactly the one picked;
  given a name that's on more than one entry, `!unban` and `!pardon` ask. `!players
  nate` lists only the players with "nate" in their name, with their #numbers, team
  and time on: a busy server has more players than one answer shows.
- **The word list and banned names from the game.** `!rules` shows each line's name,
  words and what its strikes do (`!rules slurs` one in full); `!bannames` lists the
  banned names; `!changebanword slurs | 30m 2h | 1, 1d 3d | 5` gives a line new steps,
  its words and name kept (admins).
- **What a player said.** `!said <player> [lines]` (moderators) shows the last lines
  they typed in chat, on any server, even after they left. Every player's chat line
  is kept 30 days in Huragok's records for it.
- **A mute lasts its time, and reaches someone who left.** The server forgets every
  mute when it restarts, so `!mute Bravo 1d` ended at the next crash, daily restart
  or watchdog restart. Vergil now keeps every mute as it keeps its own (a
  moderator's `!mute`, an admin's own in game, one from the relay or the console),
  muting the player again as they join until the time is up (no time: until
  `!unmute`). `!mute` on someone who isn't on puts it on the list for their player ID,
  to start as they next join, never on whoever takes the name meanwhile. The automod
  database gains a 4th step (a table of these mutes), the commands' their 1st (the
  chat lines; a 2nd, below); a version before reads them as they were.
- **Vergil on, dry run or off for each server**, on the server's page in the window
  (Huragok's own), applied at once: a server without its own follows `[automod]
  dry_run`. Mutes already decided still follow players everywhere. The window's top
  line and the status card show each server's.
- **`!` for every server, `/` for one.** What Huragok does reaches every server
  (`[automod] across_servers`, on by default, changed in the window): a `!mute` or
  Vergil's mute follows the player to any server they join; a `!kick` keeps them off
  every server until its time is up, kicked as they join one with where and why; a
  `!ban` reaches every server with a ban list of its own, and so does an `!unban`.
  The game's own `/kick` and `/ban` (and a `/mute`, when the game has one) and votes
  stay on the server they were used on: Huragok writes them on the player's record
  and does nothing else with them. The server tells the two apart for Huragok: it
  names an admin in game "Alice", and anything through the console "Alice
  (RCON)". Each server's moderation commands stay its own: `!kick` and `!mute` for
  someone on another server say where they are. Huragok adds the line, with what it
  does, to your `settings.toml`.
- **Every server keeps its own ban list, and Huragok keeps one of its own.** Up to
  0.4.4 new servers shared one `bans.json` at the root, so a `/ban` on one server
  was every server's and a `/ban` couldn't stay on one. Now every server has a ban
  list of its own, always: it isn't a setting (`[setup] share` takes `"game"` and
  `"content"` only, and Huragok takes `"bans"` out of yours). Huragok keeps a list
  of the bans it gives (`!ban`, Vergil, the relay, the window's console) and puts
  each on every server's: as it's given, again whenever a server's console connects
  and every 10 minutes (a server added since, or a list that was reset), and on a
  player who joins a server that doesn't have it yet. Where a ban was given, that
  server's own list rules. An `!unban` takes one off Huragok's list and every
  server's. An admin made with `!admin add` or `!promote` is one on every server the
  same way (and taken off them all with `!admin remove` or `!demote`). A server that
  shares the old list gets a copy of it as it next starts, the moment the server
  reads where its list is (never while it runs), with everything on it: no ban,
  admin, vote-kick immunity or VPN allowance is lost, and the shared file stays
  where it was. VPN allowances are each server's from then on. The commands'
  database gains a 2nd step (Huragok's list); a version before reads it as it was.
- **A `/ban` made every server's.** `!bans` says of each ban whether it's on every
  server or only this one, and `!banall @2` (or a name or player ID; admins) puts
  one of this server's on Huragok's list, and so on every server's, with its time
  left, its reason and who gave it: for when instinct reached for `/ban`. The
  window's B screen does the same with E (by the player ID, address or name the
  list shows), and says which of its choices reach every server.
- **Checked again for one server or every server.** After the ban lists split, every
  command was gone over again for anything still assuming one server or one shared
  list. `!whois` says where someone is banned now from every server's own list ("banned
  on every server, 6d left (by Owner: cheating)", "banned on Other, 3d left (/ban by
  Alice: spam)"); before, it took the latest ban or unban anywhere. A `!kick` keeps
  the player off every server, and now so does its pardon: `!kicks` on any server
  lists the `!` kicks keeping someone off it, and `!pardon` (or a pardon from the
  window or the relay) lifts it where it was given. `!pardonplayer` lifts Vergil's
  kick or ban on the server where Vergil gave it, not the one it's typed on. An admin
  added or removed from the window or the relay is every server's, as `!admin`'s are.
  A server that was down when a ban or an admin came off Huragok's list has it taken
  off as it connects again. `!unmute` of someone on another server says where they
  are, as `!mute` does, instead of leaving them muted there. Only an unmute through
  the console ends a mute Vergil keeps for every server: the game's own (a `/unmute`,
  when it has one) is that server's.
- **Your calls on what that audit found.** Only a ban through Huragok (`!ban`,
  Vergil's, the relay's, the window's) takes a player's roles away; the game's own
  `/ban` is that server's, and the roles stay. A player is protected by the highest
  role they hold on any server: admins are each server's own, and a `!` command
  reaches every one, so an admin of one server can't `!ban` an admin of another, and
  `!roles` lists every server's admins ("(on Server 2)" for one who isn't
  an admin everywhere). `!unban` lifts Huragok's ban on every server and leaves
  another server's own `/ban` of the player, saying where it is ("Still banned on
  Other by Alice (/ban: spam)"). The bans your servers shared before this
  version go on Huragok's list as Huragok starts (they were every server's when
  given), so a server you add later gets them too and `!bans` says "every server";
  each list is read once, so a ban taken off later stays off. The commands' database
  gains a 3rd step for it.
- **A player's whole record.** Every kick, mute, ban and warning goes in Huragok's
  ledger however it was given (a `!` command, the game's `/kick` or `/ban`, Vergil,
  a vote, the relay or console), with who did it, why, for how long and on which
  server. `!whois <player>` reads it back as a rap sheet: who they are and where (on
  a server, or when they were last here), their other names, what's on them now (a
  mute and how long it has left, a kick still keeping them out, a ban), the totals
  ("1 ban, 2 kicks, 1 mute, 1 warn: 2 by !, 1 by /, 1 by vote"), their strikes on
  each line, and the latest entries, each saying how (`!kick`, `/kick`, Vergil, a
  vote, the console): `!whois bravo 15` shows more.
- **Admins switch voice from the game.** `!toggleglobal` (V, everyone hears),
  `!toggleteam` (B, teammates) and `!toggleproxy` (N, players nearby) turn that
  channel on or off on the server they're typed on; `on` or `off` after one sets it
  rather than switching it over, and a time (`10m`, `2h`, `1d`) switches it back once
  that's up, either way. `!togglevoice` turns all voice off for 10 minutes, for
  stopping voice spam: it comes back on by itself, or at once when typed again.
  Everyone reads each change as a `[Server]` line, with how long, and again when it
  switches back. Each writes the key in that server's own block of `dedicated.toml`
  (never `[defaults]`, which every server in the file reads), and the server applies
  it within seconds: no restart, nobody dropped. A timed toggle lasts through a
  restart of Huragok, and someone changing the setting meanwhile wins. The admin is
  told when `voice = false` keeps everyone quiet anyway, when all three channels are
  off, when the file's `auto_reload` is off (it waits for `!reload`), and why, if the
  server refuses the file. They're listed under `[admin]` in `commands.toml` a
  couple of minutes after Huragok starts, as the other new commands.
- **Admins restart the server from the game.** `!restartserver [reason]` restarts
  the server it's typed on when it's running poorly and needs a fresh start: the
  same restart as the window's R with players on, so everyone reads the usual
  countdown (`[restarts] warn_seconds`, 5 minutes unless you changed it) with the
  reason and who asked ("Server restarting in 5 minutes: lag (requested by
  Alice)."), and it goes at once if everyone leaves. A countdown already under way
  keeps its time and ends in a restart. A person's restart, it isn't counted
  against `restarts_per_hour` (the budget that stops automatic restarts looping).
  Listed under `[admin]` in `commands.toml` as the other new commands.
- **The relay holds the ranks.** A moderator using the relay could kick or mute an
  owner, since the server's console acts with the host's authority. `kick`, `ban`,
  `banip`, `mute` and `startvote kick` through the relay are now refused on anyone of
  the user's role or above, as in game.
- **An update that has to be put back can always start.** Up to 0.4.4 a command in
  `commands.toml` that the running version didn't have stopped Huragok starting.
  Huragok lists each new command in your `commands.toml` as it updates, so a new
  version that failed to start and was put back would have met `!banword` there and
  stopped. New commands are now listed only once the new version has been up two
  and a half minutes, past the point where it would be put back (until then they
  work all the same, under their default role). And from this version on, a
  command the file lists that Huragok doesn't have (a typo, or a newer version's)
  is a warning in `check` and the log, and that line does nothing.
- **Huragok's notes in your files keep up with Huragok.** The notes in
  `settings.toml`, `commands.toml`, `automod.txt`, `names.txt` and the
  `intervalmessages.txt` files (the `#` lines saying how each works) were written once,
  by the version your first start ran, and never brought up to date. Now the first start
  of every version puts in its notes as it writes them, and keeps every note you wrote
  where you put it: between Huragok's lines, at the end of a setting, right above a rule.
  Huragok knows its own lines word for word (every note any version since 0.4.0 wrote);
  any other note is yours. A line of Huragok's you reworded keeps your words. Notes of
  Huragok's you deleted come back, and a setting you made a comment
  (`# check_hours = 6`) gets its note above it. The note beside each command in
  `commands.toml` says what the command does now, lined up. Your settings, rules,
  names and messages never change: Huragok reads each file before and after, and
  writes nothing if anything read would differ. Each file is copied to
  `records/previous-files/0.5.0/` first, and `check` lists what the next start
  would change. For a host since 0.4.0, `settings.toml` comes out exactly as this
  version's would be for a new host, apart from your own values.
- **New installs look for a new Huragok every hour** (`[updates] check_hours = 1`, was
  6). A host's own `settings.toml` keeps the value it has: set `check_hours = 1`
  there (or in D) for hourly looks.
- **Beta releases, for hosts who want them.** `[updates] beta = true` (D → Huragok's
  own → Huragok's updates) offers Huragok's beta releases too, to try what's coming
  before it's a full release; a beta can have bugs the full release won't. It's off
  unless you turn it on: then only full releases are offered, as before (and as every
  version up to 0.4.4 does, whatever this says: they ask GitHub for its latest full
  release). With it on, the newest version wins, so a full release passes the betas
  that led up to it. Turning it off doesn't go back to the last full release: the
  beta you have stays until a full release newer than it is out. The window's HURAGOK
  line and `start.cmd update` say when what's offered is a beta. The update adds the
  line, off, to your `settings.toml` (a `# beta = …` you wrote yourself is left as it
  is). Versions are now compared with their beta part: 0.5.0-beta.1 comes before
  0.5.0-beta.2, which comes before 0.5.0.
- **Huragok's code is laid out by its three named parts.** Nothing you see or keep
  changed: the window, the commands, every file of yours and what each setting does
  are as they were. Inside `engine/huragok`, `huragok.py` builds the Superintendent
  (`superintendent.py`, the servers) and then Vergil (`vergil.py`, the players), and
  every other module sits in the folder of what it serves: `servers/`, `players/`,
  `games/` (one module per game), `program/` (the server program), `content/`,
  `updates/`, `window/`, `commandline/`, with `core/` under them all. Each folder uses
  only the ones below it, and a test fails if one reaches up. The tests are laid out
  the same way. `docs/development.md` says where everything is. Two things come of it
  for hosts: an update from now on loads all of the running version before it swaps
  the files, so the old Huragok never runs a piece of the new one while it waits to
  restart, and the files an update from 0.4.0 to 0.4.4 still needs are kept where
  those versions look for them (checked by a test). `huragok.log` names the new
  modules (`servers.server:` where it said `manager:`); a second window still tags an
  older version's lines.
- **What a server plays, put right in several places.**
  - A custom game played on its own (D → What it plays → a saved custom game, or G →
    Custom games → P) now picks its maps. One map plays it every game; three or more
    make a playlist players vote on, checked by the server program before it's
    saved. Two maps can't be played: the server has no rotation without a vote, and
    a playlist needs three games. It used to play on Guardian every game, because
    nothing named a map.
  - Halo 3's own 49 game variants (`team_slayer`, `multi_flag`, `HARDCORE TS`…) are
    in G's and D's lists again. From 0.9.20 the server's listing only counts them;
    Huragok now asks for them.
  - An ODST server from 0.9.21 takes `map`, `mode`, `load`, `nextmap` and `endgame`
    from its console, so Huragok passes them on and leaves the rest to the server's
    own answer. On older versions they're refused as before.
  - Picking ODST again in D keeps what D doesn't ask about (0.9.21's Firefight
    options, story characters). Switching between Firefight and a campaign mission
    says what it left out.
  - A playlist is checked by the server program before it's used (G → U, D → What it
    plays, `playlist use`). One the server can't play is named, with what's wrong,
    and the playlist it plays stays as it was.
  - After a change, the message says when it applies, from the kind of game it played
    before: from the next vote, from the next game, or once nobody is on.
  - A package saved from a server keeps the custom games and map variants that its
    playlist (or the server itself) names by name.
  - A custom game a server plays by name can't be deleted.
  - `playlist list` shows a playlist the server can't read, and why.
  - `check` names files in a server's content folder that aren't MCC variant files
    (the server skips each at every start). `check --set-aside`, or the window's C,
    moves them to a "content set aside" folder beside it; nothing is deleted.
- **Nothing the server would refuse is saved, and no playlist is lost.**
  - Every change to what a server plays is checked first by that server's own
    program, the way its start and its reload check it: a playlist as it's saved or
    used, one map and game type, a custom game, campaign, ODST. The check runs on a
    draft beside the server's file (its own port, nothing started), and only what the
    change brings counts: a problem the server has already doesn't hold it up. Two
    games the same are caught at once, whatever each is called. A playlist the server
    can't play used to be saved anyway when no server played it yet; now it never is.
  - When the check refuses a playlist, the window stays on it. Each problem is named
    with the game it's about ("game 2 (Slayer on Atlantis): Map 'Atlantis' was not
    found"), and the fixes are right there: take those games out and check again,
    change them in the editor, or leave it unsaved, with the draft kept.
  - Every version of every playlist is kept, with how it was made and where it came
    from: saved in G, a package, the labels written at a start, a version put back, a
    change made by hand (found the next time Huragok looks), a draft left unsaved.
    G → Playlists → H shows them, with what each holds, and puts one back through the
    same check. They're in `records/playlists/`.
  - Choices in a playlist are written as numbers, which every program version takes
    the same; the window shows their names. A playlist written with names keeps them
    until Huragok next saves it, and its history keeps the original.
- **What's playing, and what players pick.**
  - Huragok reads each playlist ballot from the server's log: the ballot opening, the
    game picked, and how many of that game's own rules and options were applied. V's
    "What it plays" shows the game the last ballot picked, what's up next (a game set
    from the console, or "players are voting now"), the playlist's most picked games,
    and, in red, a change the server refused, with what it plays meanwhile.
  - Every pick is kept, by playlist. G → Playlists → P shows each game of a playlist
    with how often it was picked and its share, marks the ones never picked, and lists
    picks of games the playlist no longer has. It counts every server that plays a
    playlist of that name, from when Huragok first saw one of its ballots.
- **G is where everything about what a server plays lives.** It's called "What it
  plays" now. A server's page opens on what it's set to, what's on now and next, and
  what players pick. W sets what it plays (the same steps D had), and D → What it
  plays opens the same page.
  - A playlist (G → Playlists → C) or a custom game (G → Custom games → O) can be copied
    to every other server or the ones picked. Each copy is checked first by that
    server's own program, against its own content: a server that lacks a map or
    variant the playlist names keeps what it has, and says what's missing. A playlist
    a server had of its own under that name is replaced only when asked, and stays in
    its history.
- **The watchdog counts memory as the window does.** `[watchdog] memory_mb` was
  compared with a count in millions of bytes, while V and the dashboard show megabytes
  as Task Manager does (1,048,576 bytes each), so a limit set from the number V shows
  acted about 5% early. Both now use the same count, and a helper process that ends
  while it's being counted no longer leaves that minute's check without a number.
- **Fixed in the audit before 0.5.0.**
  - An update from 0.4.0 to 0.4.4 could leave the old Huragok, still running while it
    waited to restart, unable to start or stop a server on Windows (it couldn't load the
    new folder's `winproc.py`): a countdown's stop failed, and a server that crashed then
    couldn't be started until the new version ran. The file now loads in that old process.
  - `!banall` let an admin spread the game's own `/ban` of an owner, or of a fellow admin,
    to every server: it now holds to the ranks as `!ban` does. On a ban whose time had run
    out it failed instead of saying so (and failures switch the commands off for a while).
  - A player could name themselves `Someone (RCON)`, which is how the server marks what
    came through the console: their own `/ban` or `/kick` was then taken for Huragok's,
    put on every server, and the target's roles taken away. A name a player on that
    server has is never taken for the console now.
  - A package someone shared could set `admins` or `rcon_password` under `[defaults]`,
    making its author an admin of every server built from it, or giving them its console:
    a package can't set those there either now (it never could under `[server]`).
  - Clean up (U → 4) offered `records/previous-files/`, the copies of your files from
    before each update brought them up to date, as "an older Huragok": it never does now.
  - A watchdog case seen while a server was busy (say, everyone dropped during a stop's
    countdown) could start the server again after a person stopped it, or hold up a
    Huragok closing or updating. It only restarts a server that's running.
  - A restart of your own (R, S, `!restartserver`) after a server faulted for too many
    automatic restarts in an hour faulted it again for the next hour: only automatic
    restarts are held to `restarts_per_hour` now.
  - With all of Huragok in dry run (`dry_run = true` at the top of `settings.toml`), a
    server set to Vergil "on" told players of strikes that were never carried out, and
    its strikes never went past the first: it's in dry run too now ("off" stays off).
  - A character pasted from the web that Python counts as a line break (U+2028) in
    `automod.txt` or `names.txt` could turn a note's tail into a live rule, and make
    `!unbanword` or a change from the window take out the wrong line.
  - `!banname #9` for a player who had just left banned the name "9", kicking everyone
    with a 9 in their name: it says nobody is #9 now. A time of `0m` in the word list is
    never sent to the server, which might read 0 as no end: a kick of `0m` is the server's
    plain kick, a mute of `0m` kicks instead (as the line does without mutes), `check` and
    the log name the line, and a new `0m` isn't written (`!banword`, the window). A word list
    with one still loads. `!pardonplayer` says again when the server's ban list couldn't be
    read.
  - `check --set-aside` (and the window's offer to move unreadable content aside) stopped
    at the first file it couldn't move: the others still move, and each that couldn't is
    named. A mod's files in a folder called `mods` (not `Mods`) are no longer taken for
    unreadable variants. Mod descriptions and custom games saved with a byte-order mark
    (as some Windows editors do) are read. A number like `²` typed into the window, or in
    a mod's description, is refused instead of failing.
  - The check of what a server plays ran its draft on the server's own console port and
    with its Workshop items: now on a port of its own and without them. A playlist whose
    name has a `"` in it is listed as readable; ballot playlists named like `1.10` and a
    count of 0 overrides are read as they are.
  - `start.cmd say` and `start.cmd rcon` without Huragok running stopped at a server whose
    console connection broke, instead of saying so and going on. A failed install no
    longer leaves U answering "not installed" until Huragok restarts. Copying a playlist or
    custom game to another server no longer holds the window up while it finds that
    server's program, and says when the servers picked aren't among the choices.
  - Typing `inf` or `nan` for a number setting in D is refused; SteamCMD's folder is put
    on PATH for a Windows account with an apostrophe in its name; a console command passed
    on from the game (`!map`, `!servername`…) refuses new lines, as the relay does.
  - **A frozen server no longer holds up the others.** What Huragok passes on to every
    server (a ban, an unban, an admin, a kick, a pardon, its list put back as a server
    connects) used to go to each server in turn, waiting for each: a server frozen with its
    console still connected made each one wait out the console's timeout, and two of them
    were enough to run a command past the in-game commands' time limit, which counts as a
    failure (five switch the commands off for a while). Each server has a queue of its own
    now, worked through in the background a moment apart: the other servers get it at
    once, the frozen one only holds up itself, and the command answers straight away.
    `!banall` says which servers haven't taken the ban yet; `!unban` names the servers
    that didn't answer when it looks for their own bans (6 seconds at most).
  - **Lookalike letters, in the word list and in names.** Capital Greek letters (`ΒΑΝΗΑΜΜΕR`),
    small capitals (`ʙᴀɴʜᴀᴍᴍᴇʀ`) and "fancy text" makers' boxed and circled letters got past
    the word list: they're read as the letters they look like now. And a name that only
    looks like the one typed is never acted on: `!kick bravo` for a player who wrote
    `ΒRAVO` (a Greek Β) answers that nobody is called that and lists who looks like it, to
    pick by number; with the real Bravo on too, it lists both, so an impersonator can't get
    the real player kicked.
  - `!whois Player 2` read the 2 as a number of lines when "Player 2" was on: it's his
    name now, and with "Player" on too it asks which was meant.
  - Work Huragok starts to run by itself (a reply in game, a restart, an install, a ban
    passed on: 21 places) is kept until it ends, a failure is logged at once saying what it
    was, and it's called off cleanly as Huragok closes, before its database closes.
  - A beta whose tag and version are written differently (`v0.5.1-beta.1`, `0.5.1b1`) is
    one version everywhere: one that failed to start isn't installed again every hour.
    Clean up keeps the newest beta's backup (0.5.0-beta.10 is newer than beta.2).
  - Huragok unzipped by hand over an older one (0.4.x's `parts/` folder left in place)
    stops with a message saying to delete the `engine` folder first, instead of running a
    mix of two versions.
  - Vergil's own strikes reach the other servers a player is on through each server's
    queue too (the server they said it on is acted on at once), and so do its name kicks
    and the mutes it puts back: a frozen server could otherwise hold the automod up past its
    time limit, again and again, until it switched itself off.
  - Copying a playlist or custom game over one the other server plays now says so before
    replacing it (and that it plays the copy from its next vote or game). A custom game a
    server plays by its file name without the extension counts as played, so it isn't
    deleted from under it. Leaving a draft unsaved no longer shows the playlist as "changed
    outside Huragok" afterwards. G's line saying how the server is doing stays up to date,
    and V's card and G are put together without holding the window up.
  - Halo 3's, ODST's and the campaign's files are never fetched into MCC's own folder (a
    `game/` that's a link to it): the server waits and says why. Making a new server that
    copies Halo 3's files from MCC puts them into `game/` beside what's there (ODST's
    files, or what's being fetched), instead of deleting it first.
  - A server's record, or the list of running servers, that can't be written for a moment
    (antivirus, a full disk) no longer counts one crash several times, or leaves a server
    that just started running with nobody looking after it. A daily restart close to
    midnight (23:45) is still made when the server was busy until just after it.
  - With `[updates] beta` off, a beta published by mistake as a full release isn't
    offered; and only the release's own `huragok-<version>.zip` (with its checksum) or
    GitHub's zip of the tag is ever downloaded, never another zip attached to it.
  - Linux: SteamCMD's saved sign-in is found in `~/Steam`, where `steamcmd.sh` keeps it,
    and installing SteamCMD works on any Python 3.11 (3.11.0 to 3.11.3 lack the tar filter
    it used).
- **Found by running a simulated busy host.** A host set up at 0.4.4 and used for weeks
  (in minutes: five real servers and three stand-ins with scripted players, bans, mutes,
  strikes, renames, a relay moderator), then updated to this version the way hosts are,
  window open and players on, and put through what live servers go through: frozen and
  crashed servers, a killed Huragok, games stuck and players dropped, a release that
  can't start, half an hour of busy chat. The update itself went through clean every way
  (with U, with a countdown under way, by itself at start, and put back). What it found:
  - **A server frozen with its console up could undo an `!unban` on every server.** It
    held the ban Huragok passed on and carried it out once it thawed, past the 15 s in
    which Huragok took a server's own word for one it sent as an echo: the ban looked new,
    went on Huragok's list and every server's again, and the player's record showed two.
    An echo is matched to what was sent now, however late it comes. And an `!unban` for a
    server whose list doesn't answer is asked again from that server's queue until it
    does, so a ban it was holding is lifted once it's carried out (it stops if the player
    is banned again meanwhile).
  - **One mistake in `automod.txt` at start no longer stops Vergil.** Two lines named
    alike (or any line that doesn't read) used to keep Vergil from starting at all, until
    Huragok was restarted, even once the file was put right. It runs with the lines that
    read now, and says which it left out and why (the log, `check`, D's word list); an
    edit to the other lines applies meanwhile, and the fix brings the line in. An edit
    that brings a new mistake still keeps the list in force, as before.
  - **A ban list the server program can't read is named.** One entry it refuses (a hand
    edit, another tool) stops every server using that list from starting, and the window
    said only "5 starts in a row failed". The program's own reason is read now: said once
    as it happens, and the fault's reason, with the file and where in it; `check` reads
    each ban list the way the program does and names what it would refuse.
  - **`playlist use "<name>"` finds a playlist by the name it was made with.** `playlist
    new "Night Shift"` writes `night-shift.playlist.json`, and `use "Night Shift"` looked
    for `Night Shift.playlist.json` (0.4.x did too). The name, the file's stem or the file
    all work now, in any case.
  - **A voice key switched back by hand leaves the server following `[defaults]` again.**
    `!toggleglobal on` after `!toggleglobal off` left `voice_global = true` in the server's
    block, so a later change to `[defaults]` didn't reach it. Back to what `[defaults]`
    gives, a key only the toggles wrote comes out again (one the host wrote stays). The
    commands' database gains a 5th step for it; a version before reads it as it was.
  - After an update that was put back, the version before named the new settings it
    doesn't know "not a setting, so it does nothing", which read like something broke. A
    key with no setting near it says it may be a newer version's, harmless here.
  - Vergil kept a little about every player it ever saw (their last lines, a strike's
    cooldown, the join a name kick was for) for as long as Huragok ran: a slow climb on a
    busy server. Only moments of it ever mattered; it's let go after an hour now.
  - A server's settings in D listed "host_name Dedicated server" twice: this server's and
    every server's, which share the key. Each is named for which it is.

## 0.4.4
**The servers run at High priority, Vergil's rules can be as long as you like, and a
strike can kick and mute.** It also fixes the log reader stopping each time a player
connected. Install it with U: your `automod.txt` reads as it did (every line that
worked means what it meant), and `settings.toml` gets one new line, `[process] priority`.

- **High priority for the servers.** Windows started them at Normal, level with
  everything else on the PC (a browser, Steam's downloads, a virus scan), so any of
  it could take processor time from the game. Huragok now keeps every process of
  each server it runs at High, the game's own included (Windows doesn't pass High on
  to the processes a program starts, so Huragok looks again every 5 seconds for new
  ones). `[process] priority` picks another: `realtime` puts the servers ahead of
  Windows' own disk, network and input work too, but Windows only gives it to a
  Huragok started as administrator (otherwise it gives High, and Huragok says so,
  as `check` does), and a server that runs away with the processor can leave the PC
  unresponsive; also `above_normal`, `normal`, `below_normal`, or `off` (Huragok
  leaves it alone, for a host who sets it some other way: otherwise a priority
  changed in Task Manager is put back). One server can have its own, on its page
  in D, applied at once; V shows what each runs at. Huragok adds the line, with
  what each choice does, to your `settings.toml` as it starts.

- **No limit on the counts.** The strikes before the mutes and before the ban were
  capped at 20, so a rule with 15 kicks and 15 mutes (a ban after 30) couldn't be
  written. Now any number goes; a line is refused only when a kick or mute time it
  lists would never be reached before the ban.
- **A kick and a mute on the same strike.** List more kick times than strikes before
  the mutes, and the ones past the start of the mutes go with them: that strike
  removes the player for its kick time, then mutes them once they're back. The
  mute's time starts when the kick's ends, so it isn't used up while they're out,
  and Vergil puts it on as they join again. `!pardonplayer` lifts both. Lines like
  this were refused before ("15 kick times but only 5 kicks before the mutes").
- **D → A, a new rule**: the ban question says the fewest strikes it can be (Enter
  takes that), so every kick and mute time comes first; a count too small or a name
  that can't be used is asked again, instead of the whole rule being refused at the
  end. Strikes in a row that do the same are shown as one ("16th to 20th: muted for
  1 day").

- **Fixed: every player who connected stopped Huragok reading the server's log.**
  The player's name in the "connected from" and "joined the server" lines clashed
  with Huragok's own event name, so the log reader failed ("got multiple values for
  argument 'name'" in `huragok.log`) and was restarted 5 seconds later. Each time,
  the lines read with that one were lost, and the watchdog never saw anyone connect
  or join, so its check for a server that lets players in but nobody stays could
  not work.

## 0.4.3
**D is now where every setting is changed, a step at a time: Huragok's own files as
well as each server's, with no file format to know.** D lists Huragok's files above
the servers: **S** how Huragok runs (`settings.toml`), **C** roles and commands
(`commands.toml`), **A** Vergil's word list (`automod.txt`), **N** banned names
(`names.txt`). **E** is gone: **O** (Open) opens the folder first, then every file E
listed, in your editor. Install it with U; your files stay as they are.

- **S, how Huragok runs**: every `settings.toml` setting in thirteen groups (which
  servers and who starts them, how they're run, restarts, the watchdog, the keepalive,
  the event log, automod, the moderators' console, Huragok's updates, the server
  program's, Workshop updates, new servers and SteamCMD, folders and files), each with
  its value, whether it's the default, and what it does. On/off and choices are picked,
  lists of roles by number; `-` puts the default back. **A change that would stop
  Huragok starting is never written**: it's tried on a copy of the file first, read
  the way Huragok reads it as it starts (`check`'s checks too), and refused with why.
  The relay's moderators are here too: add one (name, password, role), change a role
  or password, take one out. Changes apply when Huragok starts again (close the window
  with Q; the servers keep running).
- **C, roles and commands**: owners, moderators and members, added from the players
  Huragok has seen lately (numbered: no player ID to type, though you can) or taken
  out, one role each as `!promote` keeps it; every in-game command with the lowest
  role that may use it, moved to another role or switched off and on; the prefix and
  the cooldown.
- **A, Vergil's word list**: each rule shown as players meet it ("1st: removed for 1
  hour; 2nd: muted for 1 day…"). Add one: its words, then what each strike does from
  four ready-made ladders or your own (a question for the kicks, the mutes and the
  ban), then its name; it's shown before it's added, and a rule the list can't take is
  refused with why. Change a rule's words, strikes or name, take it out, or try a line
  of chat to see what catches it.
- **N, banned names**: add one with a note, take one off, or try a name.
- **A server's page** gains its playlists (P), custom games (G), bans (B) and **its
  mods switched on or off** (M; `content/disabled-mods.json`, applied at its next
  restart, which D offers). The settings in groups are as before; from the D list,
  Esc goes back to the list, and from there to the dashboard.
- **O, Open**: the folder first, then `settings.toml`, `commands.toml`, `automod.txt`,
  `names.txt` and each server's files (its folder first) in your editor, for what D
  doesn't change.

## 0.4.2
A new version of Huragok no longer gets lost among the events: the dashboard's
HURAGOK line says `Huragok <version> is out (U)` until it's installed, in the second
window too. And Huragok can install its own new versions: `[updates] auto_update =
true` installs one as soon as it's found (off unless you turn it on). It replaces
`install_on_server_restart`, which waited for a server to restart. Install it with U.

- **The HURAGOK line** says when a new version is out, when it's installing, and when
  one didn't install (`U tries again`). Before, the only sign was a notice in the
  events, which a server failing its starts pushed off the screen within seconds.
- **The notice says U.** It said "type update here and press Enter", which is how it
  works without the window.
- **`[updates] auto_update = true`** installs a new version as soon as Huragok finds it
  (at its start and every `check_hours`), whatever the servers are doing; they keep
  running while it updates. A version that failed to install, or that didn't start and
  was put back, isn't tried again by itself, only a newer one. `false`, the default,
  waits for U.
- **`install_on_server_restart` is now `auto_update`.** It waited for a server to restart
  or come online, which a server that keeps failing to start never does, so the new
  version that might have fixed it never came. Your `settings.toml` is brought up to
  date at the next start: `true` becomes `auto_update = true` (the old line stays as a
  comment saying so), `false` becomes `auto_update = false`. Until then the old name is
  still read.

**Fixed: a role change that went unseen.** Huragok noticed `commands.toml` changing by
its file time, and Windows moves file times in steps of about 16 ms: two changes in one
step (two `!promote` at once, say) left the second unseen, and the roles in force stayed
the old ones until the file changed again. Now a change Huragok makes itself is read at
once, and any other is noticed by what the file holds, not only its time.

## 0.4.1
Huragok now keeps your files up to date with itself, and puts right what a server
arrives without. A server folder copied in from another Huragok folder or PC gets
its ban list, content folder and Halo 3's files by itself, and waits (WAITING, with
why) instead of failing its starts until it's FAULTED. **I** is SteamCMD now: the
Workshop account as before, plus Halo 3's files. Install it over 0.4.0 as usual
(U, or `start.cmd update`): nothing to reinstall, nothing to start over.

**Your files keep up with Huragok.** An update replaces only the program, so until
now a new setting never reached an existing `settings.toml`. From this version on,
Huragok brings your own files up to date as it starts after an update:

- `settings.toml` gets what's new (this time `[setup] download_game_files`, with
  its comment, and the `[setup] steamcmd` comment that now names Halo 3's files).
  Settings that do nothing any more become comments that say why
  (`[process] disable_auto_update`, retired in 0.4.0), and the repository's old name
  is corrected. Your own values and comments stay exactly as you wrote them: a
  comment you edited, or a setting you wrote as a comment, is left alone.
- `commands.toml` lists in-game commands added since it was written, under their
  default role (a command in no list had that role already: nobody's rights change).
  `PACKAGES/` gets starter packages added since; one you removed stays removed.
- Each file is copied to `records/previous-files/<version>/` before its first change,
  and `records/files.json` says what's been done, so nothing runs twice. `check` lists
  what the next start will bring up to date. A file that can't be read is never
  touched: Huragok says so, as before, and brings it up to date once it's fixed.
- Every release from here on reads your files as any version from 0.4.0 on wrote
  them, and updates them itself.

**A server folder that arrives without what it shared.** A server Huragok makes
shares this folder's `game/` and `bans.json` (`game = "../../game"` in its
`dedicated.toml`). Copied into another Huragok folder without them, it wouldn't start
("missing files copied from your own MCC installation"); worse, the server program
reads a missing ban list as an empty one, so once it did start it would have had no
bans and nobody would have known. Now, as soon as Huragok finds a server folder, and
again before each start:

- **A ban list that isn't there** is made, empty, where the file says (or, when even
  its folder isn't on this PC, the server uses this folder's shared `bans.json`). The
  log says so, and that the old bans stayed where the folder came from.
- **A content folder that isn't there** is made.
- **A game folder without Halo 3's files**: the server is pointed at one here that has
  them. With none, Huragok gets them into this folder's `game/`: copied from MCC when
  it's on this PC (hard links on the same drive: no space used), otherwise downloaded
  with SteamCMD (Halo 3's multiplayer is its own part of MCC on Steam: about 9.3 GB
  down, 5.8 GB kept, since sound is left out). Meanwhile the server shows **WAITING**
  and why, and its failed starts aren't counted. With no way to get them, it waits and
  says to press I. The campaign missions and ODST's files, for a server that plays
  them, come the same way. `[setup] download_game_files = false`: nothing is
  downloaded without you.
- **A start that fails for missing files** (a copy that left out a map) gets them
  before it tries again.
- **A `[workshop] steamcmd` from another PC** is replaced by this folder's SteamCMD.
- **A copy whose original still runs** on the same port waits ("in use by something
  that isn't this server") instead of being watched as if it were this server.
- Only with `backend = "process"`: in a container, or wherever a command runs the
  server, its `dedicated.toml`'s paths aren't this PC's, so they're left alone.

**I is SteamCMD.** It shows SteamCMD and the account, and every game folder: its
Halo 3 maps, the campaign files, ODST, and which servers use it. **1** is SteamCMD
and the account, as before. **2** gets Halo 3's files, **3** the campaign missions,
**4** ODST's files. Each lists every way there is first (copy from MCC here,
download with SteamCMD), with sizes. A download runs in the background while the
window stays free; the servers waiting for the files start once they're in. Without
the window: `start.cmd steam files [halo3|campaign|odst] [--download]`.

- **After an MCC update**, when C's check says to copy `halo3.dll` again and MCC isn't
  on this PC, it offers to download the new files with SteamCMD and swap the engine
  files in (the old ones renamed, as a running server holds them).

**Workshop updates wait for a SteamCMD that can fetch them.** A new version of a
server's mod, when that server's SteamCMD isn't on this PC or its account has no saved
sign-in here, no longer restarts the server: the update waits, flagged "press I", and
players aren't told anything. Before, the server was restarted after each of up to
three games, and each time the old copy went back.

**MCC is found only where Steam says it is**: the registry's Steam folder (Steam's own
links on Linux), the libraries `libraryfolders.vdf` lists with the games each holds,
and the folder MCC's own `appmanifest_976730.acf` names. No drive is searched and no
folder guessed. MCC that Steam doesn't list: name it as `[setup] mcc_folder`.

## 0.4.0
The first release as **Huragok**, for Windows (Linux comes with 0.5.0), with
everything since Reclaimer Supervisor 0.2.1: a setting for every watchdog case,
servers that update themselves, Vergil's mutes and banned names, roles moved a
step at a time in game, Halo 3: ODST servers, and about 180 fixes from an audit of
the whole program before 1.0. A 0.2.1 install can't update itself across the
rename: reinstall it (the README's "Coming from Reclaimer Supervisor 0.2.1").

It was built as 0.2.2 and 0.3.0, neither released on its own; both are in here.

**Reclaimer Supervisor is now Huragok.** It's named for Halo 3: ODST's Engineer,
which mended New Mombasa's dying city AI and carried what was left of it out of
the city. The two minds it carried are its parts now: **the Superintendent** keeps
the servers running (starts, restarts, countdowns, the watchdog), **Vergil**
watches over the players (automod, in-game commands, bans, the moderators' relay),
and **Huragok** itself builds and mends (new servers, content, the Workshop,
updates).

- **The window:** the Superintendent's face on the second line shows how the
  servers are doing, with one of the notices it posted on New Mombasa's signs:
  `[^_^] KEEP IT CLEAN!` with servers up and players on, `[o_O] PLEASE REMAIN
  CALM!` during a countdown, `[>_<] METROPOLITAN EMERGENCY!` when one is FAULTED.
  The keys are grouped by the part that answers them, every screen's title names
  its part (`SUPERINTENDENT › RESTART`), and every event line says who spoke:
  SUPT, VRGL or HRGK, the way the Rookie's HUD labelled the Engineer "VRGL". H
  explains who's who and what the colours mean (the VISR's: green friendly, red
  hostile, yellow look here). `status` shows the face too.
- **What players read:** countdowns start `PLEASE REMAIN CALM!`, the restart itself
  and a restart after the game `PARDON OUR DUST!`, a cancelled countdown ends
  `Keep it clean!`, and automod's messages start `KEEP IT CLEAN!`. A new
  settings.toml has `name = "Superintendent"` (was "Supervisor") and `[automod]
  name = "Vergil"` (was "AutoMod"): players read "removed by Vergil". An existing
  settings.toml keeps what it says.
- **The watchdog's actnow** cases log `METROPOLITAN EMERGENCY! Restarting it now: …`.
- **New names:** the repository is
  [Project-Reclaimer-Huragok](https://github.com/LittleGroove/Project-Reclaimer-Huragok)
  (the old address forwards), the release zip `huragok-<version>.zip`, the command
  `huragok`, the variables `HURAGOK_CONFIG` and `HURAGOK_LAUNCHER`, the start-at-boot
  item `Huragok.cmd` / `huragok.service`, and by default `logs/huragok.log`,
  `records/huragok.sqlite3` and `records/huragok.pid`, and the Docker image's volume
  `/huragok` (was `/supervisor`: a compose file that still mounts `/supervisor`
  starts with fresh files). Settings keeps every key and section name it had
  (`[watchdog]`, `[automod]`…); the settings.toml template groups its sections under
  the part they belong to.
- **Coming from Reclaimer Supervisor 0.2.1: install this version by hand.** 0.2.1
  can't update itself across the rename; the README says how (close the window,
  replace `engine` and the start scripts, start it). Your settings, servers and
  records stay, and 0.2.1's lock (`records/supervisor.pid`) still counts, so the two
  never run at once.

**A setting for every watchdog case.** Each case has its own line in
`[watchdog]`: `"actnow"` restarts right away, `"act"` at the end of the game (right
away when no game is on or nobody is playing), `"watch"` only logs it and shows it;
each has its numbers next to it in settings.toml.

- **`dead`** (actnow): every player dropped at once. **`no_joins`** (actnow, new):
  players keep connecting and none gets in while there's room: a dead server
  even when it doesn't say "Host roster lost". On the live server's log it fired
  only while the server was dead, including the night one sat dead for six hours
  on a version without that line. **`stuck`** (actnow): on the scoreboard after a
  game with players waiting, now after 3 minutes instead of 10 (`stuck_minutes`;
  over 51 healthy game ends on the live server, the next game was loaded and
  running within 109 s). **`slow`** and
  **`very_slow`** (watch): the frame rules. **`memory`** (act, new): the server
  program using more than `memory_mb` (0, off, until you set it).
- Replayed against the live server's log with the real code and these defaults:
  every restart fell inside a stretch where the server was dead; the mid-game drop
  that recovered, the engine crashes and the frame warnings restarted nothing.
- A case that comes up while another is already there still acts (a server shown
  as very slow all game is still restarted when nobody can get in); an actnow case
  turns a restart planned for after the game into one now. A restart now also
  replaces any restart planned for later, which used to come back after the next
  game.
- `check` names a watchdog setting that isn't one, or a case set to something
  other than watch, act or actnow. 0.2.1's `slow_frames` still counts when `slow`
  and `very_slow` aren't set.

**A frozen server comes back in about three minutes.** The live server stopped
twice in a row: nothing in its log for 76 minutes with a player on, then again 2 s
into the next start, for 10 minutes. The cause was reproduced here: text selected
in the server program's own console window holds its log, and after about 75 KB of
output blocks it. Servers Huragok starts have no console window, so that can't
happen to them. And with a test server's game frozen outright, Huragok's keepalive
restarted it 3 minutes 4 seconds later; it was answering again 8 seconds after
that.

- **The players already on are known again.** Since 0.2.0 the 30-second look at
  each server stopped after its first try, so players who were on before Huragok
  connected went unlisted, a countdown could be skipped as if nobody was on, and
  the keepalive judged a hang on `status.json` alone. It now keeps going, and
  says so in the log if a reply ever can't be read.
- **Every run gets its own three minutes.** The keepalive judges a server from
  when this run came up, so one that freezes as it starts is restarted three
  minutes later, not up to ten. It asks once per run; the hourly restart budget
  still stops a loop.
- A server started some other way that hangs is reported ("can't restart it: …")
  instead of an error about an unawaited task.

**A server can update itself.** `auto_update = true` in a server's dedicated.toml
lets Project Reclaimer install its own releases: it looks when it starts and
hourly, checks each download against the release's SHA-256 list, and restarts its
game on the new version (tested: back in 3 seconds; the process Huragok holds stays
up through it). Huragok used to switch this off for every server it started; now the
file decides, and it is the only switch.

- **D shows and switches it**, and offers to restart the server so it takes
  effect: after this game, when nobody's on, now, or later.
- Huragok leaves these servers to it: U and `update --program` install only for the
  servers with auto_update off. The log says when a server updated itself and the
  version it's on now. **`[server_updates] follow`** (on): once one server has
  updated itself, the other self-updating servers restart after their game; they
  look for releases as they start, so they are on the new version within a game
  instead of within the hour.
- **Huragok makes sure it happened** (`[server_updates] fallback`, on). It looks at
  GitHub hourly (`check_hours = 1`, was 6), and reads what each server's console
  says about its own updater. A server that says its update failed, or is still on
  an older version 70 minutes after the release came out, gets the release from
  Huragok instead: downloaded and checked once, put in place of that server's
  program while it's stopped after its game. If it updates itself first, Huragok's
  restart is called off. U and `update --program` reach self-updating servers still
  behind too.
- **A program older than its settings is replaced.** The program reads
  `dedicated.toml` before it looks for releases, so one older than the file stops
  at a setting it doesn't know and can't update itself (0.9.15 can't read a file
  0.9.20 wrote). When a start fails on an unknown setting, Huragok compares the
  program's `--version` with the newest release: older, and the newest is put in
  place before the next try (servers with auto_update on); the newest already, and
  the log says that line is a mistake.
- **Never back to an older program.** U, `update --program` and
  `[server_updates] install` ask each copy its `--version` and leave one that is
  the release or newer (a pre-release, say) as it is, restarting only the servers
  whose copy was replaced. A server whose settings need its newer program would
  otherwise stop starting.
- After a self-update, the `dedicated` Huragok holds still runs from
  `project-reclaimer.exe.old`; once nobody is on, Huragok restarts it on the new file
  and removes the old one, so the next update has nothing in its way.
- **New servers update themselves** (`[setup] auto_update = true`; `new
  --no-auto-update` for one that doesn't), with a copy of the program of their own.
  `check` calls it a PROBLEM when a self-updating server shares its program file with
  another server, or can't write to its folder.
- `[process] disable_auto_update` is gone: in a `settings.toml` from before, it
  silently switched every server's own updater off. `check` (under "Old settings")
  and the dashboard now name it until the line is deleted, and Huragok no longer
  passes `RECLAIMER_DEDICATED_AUTO_UPDATE` to the servers at all.

**Workshop mods get their new versions after the game.** The server program
updates its Workshop items only once nobody is on a server using the mod, which a
busy server may never reach, and players who already have the new version can't
join it meanwhile. Now the Superintendent looks at Steam every 5 minutes
(`[workshop_updates] check_minutes`) and, when a mod has a new version, restarts the
server after its game: the old copy is moved aside, `dedicated mods` fetches the new
one (tested on a real update: 38 seconds for a 2 GB map), and the server starts
again. If the fetch fails, the old copy goes back and the server starts on it.

- Players read why: `PARDON OUR DUST! This server restarts after this game:
  installing a new version of <mod>`. The dashboard shows "mod update waiting" on
  the server's line, and PREPARING while the mod is swapped in.
- `[workshop_updates] install`: `"after_game"` (the default), `"when_empty"` (the
  server's own way), `"off"`; one server can differ with `workshop_updates` in its
  `[[server]]` block. Servers that share a content folder are left to the server's
  own way, which swaps a mod for all of them at once.
- Each server with Workshop items gets `update_check_minutes = 5` in its
  `[workshop]` table, so it downloads the new version during the game and the swap
  is quick. A server that says it downloaded one counts as well.
- **U → Workshop mods** lists every item's installed version and Steam's newest,
  and installs waiting ones after the game or now.
- An expired SteamCMD sign-in is shown in red on the server's line with "press I
  to sign in again"; until then mods can't be fetched or updated.

**A status card per server (V).** One screen with everything the Superintendent
keeps an eye on: running (uptime, RCON, status, process, memory), joining (address,
listed or hidden, password, players, ping limit, welcome), what it plays, its program
version and how it updates, its Workshop items (installed and Steam's versions, a new
one waiting, the SteamCMD account, disk use), health (the watchdog and why, the starts,
restarts and crashes of the last 24 hours with their reasons), safety, settings, the
schedule, and problems. From the card: its settings, game content, restart, console,
updates, clean up, with the server already picked. The dashboard's line under a server
now says why the watchdog is worried, how many restarts and crashes it had in 24
hours, and in red a settings reload that failed, until one goes through. Huragok
keeps each server's starts, restarts, stops and crashes for a week in its record.

**Everything about a server on D.** The settings come in groups (Joining, What it
plays, Gameplay, Voice and chat, Safety and admins, Mods and the Workshop, Updates,
Listing and network, Remote console, Folders and files, Huragok's own), each listed
with how many it holds and its values before you pick. New on D: **what it plays**
(a playlist, one map and game type, a saved custom game, or campaign co-op with the
mission by name, rally point, difficulty, custom characters and modifiers; switching
takes the other kind out), the VPN lists, this server's own admins, console port and
password, the master's peers and origin, Workshop items and SteamCMD, the game,
content, data and ban list folders (checked to be there), and Huragok's own
autostart, daily restart and Workshop update mode. Every choice is a numbered list;
every unset value shows the program's default; passwords show only as "set".
**Rename** a stopped server (its block, settings.toml, data folder, records, console
log and folder all follow), or give one that shares a content folder **its own**.

**Game options without numbers.** The full catalogue of game options (every key the
program accepts, its label, range and the meaning of every number, generated from
the program's own answers) drives two editors laid out like the game's Game Options
screen:
- **One playlist game** (G → Playlists → Edit → Change one game): the name players
  see, weight, the game type's rules and options, traits by who gets them, team
  characters, sprint, a vote image (from `content/Images`, or import one), base map,
  anti-cheat off for that game. Choices are written by their label, so the playlist
  stays readable.
- **Custom games** (G → Custom games): a game type with rules of its own, saved as a
  `.json` in `content/Game Modes`: new from a game type, copy (the shipped scripted
  modes too), edit, show what it changes, play it on the server, delete. The server
  program checks each before it's saved. `variant list | show | check` from a terminal.
- **Playlists from a mod's maps** (G → Playlists → M), named the way the server finds
  the right mod (`workshop:<item>/<map>`).

**Upkeep jobs:**
- **U → Clean up**: what updates and mods leave behind, with sizes: old program
  copies, the old copy of a mod a Workshop update replaced, SteamCMD's copies of mods
  no server lists any more, folders set aside, older Huragok versions. Never chat
  logs or settings.
- **C** offers to open the firewall ports the check prints (in an administrator
  PowerShell, each rule named for its ports and added only once) and, after an MCC
  update, to copy Halo 3's engine file from MCC.
- **New servers keep their own content folder** (`[setup] share = ["game", "bans"]`):
  Workshop updates after their own games, custom games their own. Packages keep the
  folder's `[defaults]` (not the join password or admins).

**The settings screen (D), fixes:**
- **Fixed: changing `admins` broke dedicated.toml.** The file `dedicated init`
  writes has the list over three lines; only the first was replaced, leaving a
  stray `]`, and the server couldn't start again. Lists and other values over
  several lines are replaced whole now, and a `#` inside a quoted value (a
  password) is no longer taken for a comment.
- A welcome line keeps its commas: `|` separates lines.
- A value a server sets itself can be taken out (`-`, or D on on/off settings), so
  `[defaults]` or the program's own default applies again.
- New on D: `auto_update`, `[workshop] update_check_minutes`, `trust_player_games`.
  `admins` must be player IDs. `load_timeout` applies at once (it said "when
  empty").
- Adding `[workshop]` to a file brings the commented example `dedicated init`
  wrote to life instead of adding a second table below it.
- New servers get the SteamCMD account the I key set up, so their Workshop items
  can be fetched from the start.

**Vergil mutes.** A line of `automod.txt` now has five parts,
`words | kicks | mutes | ban | name`, and each strike is the next step down it:
the kicks, then the mutes, then the ban.

```text
rudeword    |    | 0, 1d, 3d, 7d  |     | rude       muted 1 day, then 3 days, then a week each time
worstword   |    |                | 0   | threats    banned the first time
badword     | 1h | 1, 1d, 7d      | 3   | slurs      out 1 hour, muted 1 day, muted 7 days, banned
```

- **mutes** is how many strikes come before the mutes (`0`: the first offence),
  then how long each lasts; the last repeats, and `perm` mutes for good. **ban** is
  how many strikes come before the ban. A line in the old four parts
  (`words | timers | chances | name`) reads as it always did, and `check` points it
  out; a three-part line with chances is now a mistake the log explains.
- **Mutes last.** The server forgets its mutes when it restarts, so Vergil keeps
  its own: a muted player who joins any server is muted again for what's left
  (`KEEP IT CLEAN! You're still muted (rude): 2 days 23 hours left.`). A strike on
  someone who's off mutes them as they join. `!unmute` from anyone ends it for
  good; `!pardonplayer` unmutes. `!strikes` shows how long a mute has left.
- **Names are kicked, not struck.** A name with a listed word in it is kicked as it
  joins, every time, until the player changes it: no strike, no ban, and Vergil
  lets them straight back in so they can return with another name (before, a name
  earned strikes and bans like chat). **`names.txt`** is the new list of banned
  names, written on the first start; `!strike <player> name` adds a player's name
  to it and kicks them, `!unbanname <name>` (admins) takes one off, and edits apply
  within seconds, kicking anyone already on with a name you add. `[automod] names`
  names the file; `check_names` now covers only the word list's words in names.
- **Members, and no vote kicks for anyone you list.** `commands.toml` has a new
  role, `[member]`, between everyone and moderator: players you list by ID, with
  no commands of their own yet. No vote can kick a member, moderator, admin or
  owner now: Vergil keeps each server's vote-kick immune list (the console's
  `immune`) in step with `commands.toml`, so the server refuses a vote to kick
  them as it's called, and Vergil tells the caller why (`BE A HERO! REPORT
  VIOLATORS! Charlie is a member here, so no vote can kick them.`). On a server
  program without the list, a vote on one of them is cancelled at once. An
  existing `commands.toml` has no `[member]` section: add one (`check` points it
  out).
- **One role each, moved a step at a time, in game.** `!promote <player>` moves
  someone one step up the ladder (player, member, moderator, admin), up to the role
  below yours: moderators make members, admins make moderators, owners make admins.
  `!demote <player>` moves someone below you one step down (an admin becomes a
  moderator, a moderator a member). Nobody is two things: moving someone takes them
  out of their old role. `!roles` lists who has which; `!admin add` (owners) makes an
  admin in one step and `!admin remove` a moderator. Moderators and members go into
  `commands.toml` on a line of their own with who they are and who moved them, the
  rest of the file as you wrote it, in force at once (the vote-kick immune list too);
  a player who's on is told. Owners change only in the file; `check` names anyone
  listed under two roles.
- **A ban takes every role away**, however it's given; only an owner can ban an
  admin (nobody acts on their own role or above).
- **`!banname <#number | name>`** (moderators): ban a player's name, or a name
  itself, straight away; whoever uses it is kicked as they join until they change
  it. `!unbanname` stays the admins'.
- **Dry run** no longer tells a player they were removed when nothing was done.
- New events: `automod.name`, `automod.name_banned`, `automod.name_allowed`,
  `supervisor.commands_reloaded`, `log.vote_refused`; a new message, `muted`, for
  `[automod] messages`.

**Project Reclaimer 0.9.19 and 0.9.20.** Halo 3: ODST servers, the camera, and two
renamed game option labels.

- **Halo 3: ODST servers.** **D → What it plays** has a fifth kind, **Halo 3: ODST**:
  a campaign mission (where it starts, the difficulty, the campaign modifiers) or
  Firefight (one of ten maps and one of ODST's Firefight game types), each picked
  from what `dedicated content odst` lists for the server, never typed. An ODST
  server needs ODST's files in its game folder (about 3.5 GB): D, a new server and
  `check` (C) offer to add them from the MCC on this PC that has ODST installed,
  hard-linked on the same drive, into the root's shared `game/` too. A new starter
  package, *ODST Firefight* (`needs_odst = true` is new in `package.toml`), and
  `content odst` lists ODST's missions, maps and game types. The dashboard and the
  status card say what an ODST server plays ("ODST Firefight Crater (Night), Ff
  Classic (heroic)"), where they used to say "Slayer on Guardian".
- **Its console.** Huragok refuses the commands that would change an ODST server's
  game, teams or rounds (`map`, `mode`, `load`, `nextmap <game>`, `endgame`, …),
  from the window, `rcon`, the relay and Vergil's in-game commands (`!map`, `!load`,
  …), with the program's own words: 0.9.20 still
  takes `map`, `mode` and `load` in an ODST lobby and queues a Halo 3 game next,
  though its guide says it refuses them.
- **The Superintendent and ODST.** A game that goes straight back to a new lobby,
  as an ODST server's does, now counts as over for a restart planned after the game
  (it waited for the last player to leave, or 30 minutes). The watchdog's
  "nobody can join" case counts ODST's own "joined the game in progress" line as a
  join, and the console's join event once that player is still on two minutes
  later, so a healthy ODST server can't look like one that lets nobody in. After an
  MCC update, C copies `halo3odst.dll` again beside `halo3.dll` when the game folder
  has ODST's files.
- **The camera** (0.9.20): `camera` in **D → Gameplay** (first_person, the default,
  which now also puts third-person character mods in first person; player_choice;
  third_person), from the next game; the status card shows it.
- **Campaign sprint** (0.9.19): the campaign modifiers in D (Halo 3 and ODST
  campaigns) ask about sprint, its speed (110-200%) and stamina (1-30 s). Modifiers
  D doesn't ask about, such as `skulls`, and a campaign's `customization` are kept.
- **Renamed labels.** 0.9.19 renamed the character set "Vanilla characters" to "Halo
  3", and a playlist naming the label its program doesn't take stops `dedicated
  check`, so the server won't start (0.9.18 refuses "Halo 3", 0.9.19 on refuse the
  old one). The grenade regeneration "On, with firebombs" is what every version calls
  it; the "On with firebombs" some files have is refused by all of them. The game
  option catalogue is re-probed against 0.9.20 (the same keys and ranges otherwise).
  Huragok reads either label; as it starts a server it writes its playlists' labels
  the way that server's program calls them, the option editor writes the character
  set as its number (which every version takes), and `check` names any label a
  server's program would refuse. `tools/reprobe_gameoptions.py` repeats the probe
  after a release.
- Nothing needed for the rest: Huragok's program updates ignore the new
  customization editor download; nothing in Huragok limited character packs (now
  128 a game); Theater and the ODST controls are the players' side. Everyone needs
  the same version, as since 0.9.16: `auto_update` and **U** keep the servers on it.

**The audit before 1.0.** Every part of Huragok was read through and tried against
the real server programs (0.9.15 to 0.9.20), the live server's logs and test
servers; about 180 faults were fixed, each with a test (over 750 tests, from 393). A few
fixes made a choice you may want to undo: each is marked *Decision*.

**Keeping servers up** (the Superintendent)
- **FAULTED is a pause, not the end.** A server that failed `max_failures` starts in
  a row, or restarted more than `restarts_per_hour` times in an hour, used to wait
  for someone to press S, however long that took. The Superintendent now tries once
  more after 30 minutes, then every hour, until a run lasts `good_run_seconds`
  (then everything is back to normal); a try that fails goes straight back to
  FAULTED with the next wait, so it never thrashes. The server's line says when
  (`FAULTED - tries again in 29m`), as do `logs/faulted-<server>.txt` and the
  status card; S starts it at once, X leaves it stopped. `[restarts]
  faulted_retry_minutes = [30, 60]` sets the waits (the last repeats; `[]` waits for
  a person, as before). New event `server.fault_retry`; `server.faulted` has
  `retry_at`.
- **Huragok starts itself again if it stops unexpectedly, and takes a new version
  back out if it won't start.** The launcher (`start.cmd`, `start.sh`, a task at
  boot) runs Huragok as a process of its own and starts it again after 5, 15, 30
  and 60 s, then every 5 minutes, for as long as it takes (back to 5 s after a run
  of 10 minutes), saying so in the window and the log: `launcher: Huragok stopped
  unexpectedly (exit code 1); starting it again in 5 s.` (in `logs/launcher.log`
  when settings.toml can't be read). A new version that ends within 2 minutes of
  starting is replaced by the one before it, noted in `records/failed-update.json`,
  and not installed again by itself (Huragok reads that note as it starts; a person's
  `update`, or a newer release, still tries). None of this touches the servers;
  `start.cmd stop` or `close` during a wait ends it.
- **Every deliberate end has its own exit code**: 0 done, 1 it didn't work, 2 a
  settings problem, 3 first start, 4 already running (was 1, the same as a crash),
  5 `status` with nothing running, 10 start the new version.
- **A settings problem keeps the window open** to read (a double-clicked window
  flashed the error and closed, and so did a crash at start). With `--no-menu` (a
  task at boot, Docker) it's tried again every 5 minutes, or as soon as settings.toml
  changes; meanwhile the folder is let go, so `start.cmd stop` and `status` act at
  once (`stop` used to wait 10 minutes for an answer nothing could give).
- **Stopped servers no longer slow the others down**: each stopped server's port
  check held up every server's care for half a second a second on Windows; ports
  are now read from the system's table, once a second for all of them.
- **A stop that didn't stop says so** (`! couldn't stop it: …`, the process named in
  the log, no restart reported) instead of "Stopped." with the server still up; the
  process is still ended when Windows' Ctrl+Break helper fails. `start.cmd stop`
  names what it couldn't stop. *Decision*: such a server stays running and marked
  stopped.
- **A restart planned after the game ends with the run it was for**: one dropped by
  a restart that came first (the daily restart, a crash, a stop) no longer restarts
  the server a second time; its job still runs at the next start. A new run's first
  lobby no longer counts as the old game ending.
- **PREPARING always ends in a start**: each job before a start (a program swap, a
  Workshop install) has 20 minutes, then the server starts anyway; jobs added
  meanwhile wait for the next start; X during PREPARING calls them off.
- **A new Huragok waits for restarts in progress**: an installed update (or a manual
  `update`) relaunches once no server is part way through a restart, a start, a
  countdown or a job. *Decision*: it waits up to 30 minutes, then goes ahead.
- **A part switched off for failing comes back** after 10 minutes (logged,
  `supervisor.part_enabled`); a slow or restarting server's console error no longer
  counts as the part failing.
- **The servers outlive a Task Scheduler task** (Windows): they leave Huragok's job
  object where Windows allows it.
- **`restart` with no server named** restarts the servers that are up ("not running,
  so not restarted"); naming a stopped one still starts it.
- Timers don't jump with the clock: countdowns, backoff and plan ages run on a
  steady clock, and a daily restart inside the hour the clocks skip still happens.
- docker and command backends: a server that stopped answering is revived with the
  restart command (a "start" did nothing to a running container); a restart-only
  command honours a stop asked meanwhile and counts toward the hourly budget.
- `records/running-servers.json` is written in one step and keeps servers left out
  of this run; a server folder found while running is adopted if its server runs.
- A request file of the wrong shape is answered "not understood" and can't stop the
  fleet.
- The keepalive also covers a first run that froze before writing status.json.
- Start at boot (W) works from a folder with accents or `%` in its name; the Linux
  unit's command is quoted.

**The watchdog and the console** (the Superintendent)
- **`no_joins` works while Huragok's console is connected.** The console's join event
  comes as a player is let in, before the map loads, and a dead server keeps letting
  players in and dropping them, so `no_joins` could never fire. A console join now
  counts once that player is still on 2 minutes after connecting; the log's roster
  line and ODST's "joined the game in progress" count at once. Replayed over the
  live server's logs (12,000 connections): every dead stretch restarted, nothing new
  on the healthy ones.
- **Typed text can't fake a dead server.** A `say Host roster lost 99 of 99 players…`,
  a kick reason, or a banned player's ban reason (echoed at each refused join)
  restarted the server with no warning; seven in an hour FAULTED it. Patterns now
  match only at the start of the server's own lines, and echoes are recognised first.
- **`stuck`, and `no_joins`' "is there room", are judged only while the console is
  connected**: after a console drop, a frozen phase restarted a server mid-game.
- **A server that died during a countdown someone then called off is restarted**: a
  case that came up while the server was busy (a countdown, a start) gets another look
  every minute while it lasts, where it used to wait until it cleared.
- **Names in the server's log stay names**: a player called "007" was the number 7,
  so a vote refused for them never reached Vergil.
- `very_slow`'s reason says "falling behind", as the server does ("under 60 fps" was
  Huragok's own; the server's lines say under 54 frames a second).
- **A refused console password no longer ends Huragok's console for good.** It tries
  again when the server's `instance.json` names another password (looked at every
  5 s; the server writes it as it starts, so a new password in dedicated.toml counts
  from its next start), once after the server restarts (at most twice in 10 minutes, so it can never
  lock the machine out itself), and every 10 minutes. A lockout another tool on the
  machine caused is reported as one (new event `log.rcon_wrong_password`;
  `rcon.auth_failed` has `lockout`), not as a wrong password.
- The console connects to IPv6 addresses (`[::1]`), never goes through a system
  proxy, and survives an unexpected error with its usual backoff.
- The 30-second look at the players no longer undoes joins, leaves and phase
  changes that arrived meanwhile.
- A new server's first log lines are no longer lost; a line cut by the server's log
  rollover is finished or dropped, never glued to the next; on Windows the server
  can always rename its log while Huragok reads it.

**Vergil**
- **An invisible word in automod.txt is refused.** A zero-width space, a lone accent
  or a Hangul filler on a line matched every chat line: everyone banned. The line is
  refused, with the character's code.
- **automod.txt and names.txt saved by any Windows editor are read**: UTF-8 (with or
  without BOM) or Notepad's "Unicode"; an ANSI file is refused with "save it as
  UTF-8". A file an editor is still saving keeps the old rules (automod used to
  switch itself off in 25 s).
- **Numbers aren't words**: "respawn in 45s", "455 kills" and "Team 455" no longer
  hit a three-letter word; a listed number (1488) still matches as written.
  *Decision*: a disguise with more digits than letters ("a55") isn't caught either.
- More disguises caught: up to 4 of any punctuation between letters, `()` for o,
  invisible and tag characters.
- **Moderators quoting a word aren't struck**: `!strike bravo slurs he said <word>`
  from someone who may use `!strike` isn't chat; a player's `!help <word>` still is.
- **Who a command is for** (`!warn !mute !kick !ban !strike !strikes !pardonplayer
  !admin add`): `#number` or the number alone, a full player ID, an exact name on the
  server, a name Vergil has seen, or 8+ characters of an ID. The start of a name
  alone acts on nobody ("Nobody here is called 'bobb'. Did you mean Bobby (#6)? Use
  #6."): with Bob gone, `!ban bob` used to ban Bobby. Kick, mute or warn of a player
  who left: "Bob isn't on this server now." *Decision*: `!ban <a name Vergil has
  seen>` bans that player's ID while they're away.
- **Rank counts for IDs too**: an admin can't `!ban` an owner's player ID ("is an
  owner; you can't do that to them").
- **`!unmute` reaches a player who left** and ends Vergil's own mute too.
- **Mutes come back** after Huragok's console reconnects, and after a moderator's
  shorter mute runs out over Vergil's longer one.
- **`!pardonplayer` lifts only the bans Vergil gave**: it used to lift an owner's
  permanent cheating ban along with an automod strike. With someone else's ban on
  that player it lifts nothing and says whose ban stays.
- **Five slow replies no longer switch every `!` command off**: a reply a slow or
  restarting server can't take is dropped.
- **commands.toml missing for a moment** (an editor saving it) no longer takes
  everyone's role away, or their place on the vote-kick immune list.
- `[automod] messages` with a stray brace: `check` names it (write `{{` or `}}`); at
  run time the default message is used (automod used to switch itself off).
- An unnamed automod.txt line whose strikes add up is pointed out by `check` and the
  log: name it, as its strikes are kept under `rule2` and move if a line is added
  above it.
- A strike's kick lands on the server the player is on; with them on none, the
  strike counts and the reply says nobody was kicked.
- Seen names are found whatever their case (Élodie, ÉLODIE).
- **The relay**: a moderator could clear the owner-only join password (`password`
  with an empty word passed as a question). A command with words is never a
  question now, and blank words, control characters and second lines are refused;
  `[off]` applies through the relay, owners included; moderators below admin get no
  addresses or device fingerprints, in replies or events, on both protocols.
  *Decision*: the relay's `status` hides the server's own address from them too, and
  IP addresses typed in chat. A blank command is refused, and one over 16 KiB is
  answered "Not sent: …" (it ended the moderator's session); a `password` line is
  masked in the logs whatever space follows the word.

**Updates**
- **A failed Workshop fetch no longer keeps a server stopped.** It looped in
  PREPARING forever (an expired SteamCMD sign-in, Steam down). Now the old copy goes
  back, the server starts on it, and the new version is tried after a later game, at
  most 3 times per version (`… didn't install after 3 tries …; Huragok stops trying
  that version until a newer one comes out. To try again: U -> Workshop mods`); a
  fetch that brings back the same version counts as a failure. *Decision*: each try
  is one more restart after a game.
- A Workshop job cut short (Huragok closed or crashed mid-fetch) puts the old copy
  back, at once or at the next start. U → Workshop mods refuses servers that share a
  content folder (the server program installs those).
- **Huragok's own update is all or nothing**: renames only (a "rollback" could leave
  `engine\huragok` empty), checked before it's called done, and the old files go back
  if the new version's Python packages don't install. The backup is
  `records/previous-<version>/` (one already there is kept as
  `previous-<version>-<date>`), named in `records/last-update.json`. A version that
  failed to install isn't tried again at every server restart. U says when GitHub
  can't be reached (it said "the newest version").
- **Commands run the server's own program copy**: once servers updated themselves,
  every Workshop job failed on the root's stale copy. A command for one server folder
  runs its own copy; the rest use `[setup] program`, or else the newest copy here.
- **The server program is never half-written**: it's written as `<file>.new` and
  renamed in, an install over several copies is all or nothing, and a release GitHub
  withdrew is dropped, never installed. *Decision*: a swap that keeps failing (an
  antivirus, Controlled Folder Access) is tried again after 1, 4 and 12 hours, then
  waits for U (`! Project Reclaimer X didn't install (4 tries): U to try again`).
- Downloads are checked against their size; a cut-short one is never used.
- U asks the program copy of each server with auto_update off for its `--version`,
  so a stopped server's old program is offered. *Decision*: a copy that doesn't
  answer isn't counted as behind (and one whose answer can't be read is never
  replaced).
- A `dedicated` command cancelled with Esc, or timed out, ends its whole process
  tree, SteamCMD included.
- Clean up keeps the newest Huragok backup by version number (0.2.10 after 0.2.9)
  and the last update's, and offers a mod's old copy only when the live one is whole.
- The firewall rules (C) report a declined administrator prompt or a failed rule;
  a path with an apostrophe works.
- After an MCC update, C leaves a game folder that is MCC's own alone, and names
  every server sharing the game folder.

**Setting up and D**
- **D's Enter leaves the value as it was**: it emptied it (the console password, the
  admins, the Workshop items). Emptying a value asks first, and the console password
  can't be emptied there. Passwords show as stars while typed and as `********` in
  window.log; a console line with a password is masked in every log.
- **D refuses what the server program would refuse**: min players above max, more
  than 16 on a campaign or ODST server, a host name over 48 characters, a malformed
  stats server, public address, master origin or console address, a port a server
  here uses (disabled ones too), a rally point past the mission's last; and a
  setting the server's program is too old for ("camera needs Project Reclaimer
  0.9.20 or newer (this server has 0.9.18)"). *Decision*: refused, not written with
  a warning.
- **Every change to a host's file is checked before it's written**: the change is
  made in memory and read back, and the file is replaced only if exactly that
  changed; otherwise it's left as it was and the error says to edit it by hand (E).
  Valid but unusual files (dotted keys, inline tables, `[` lines in a list) used to
  be corrupted, and a failed rename tried again made settings.toml unreadable.
- **Rename** needs the server stopped (not waiting to restart after a crash), and a
  step that fails puts every step back.
- **Playlist labels by version**: 0.9.18 servers' valid playlists were rewritten into
  ones 0.9.18 refuses, at every start; now each server's labels are written the way
  its own program calls them. *Decision*: the option editor writes the character set
  as a number, which every version takes. "On, with firebombs" was never a 0.9.19
  rename: every version calls it that.
- **"Use this playlist"** takes out the server's map, game, variant or campaign in
  the same write (the program refused a server with both).
- A playlist a server plays is checked as a draft before the live file is replaced
  ("Leave it unsaved" otherwise).
- **New servers**: names of 1-48 characters with no invisible characters, not a
  Windows device name (CON, NUL…: *Decision*); ports 1024-65535; players 1-127 (16
  for co-op); disabled and broken servers' ports and names count; a failed build
  leaves nothing behind; autostart off is written before the folder appears; with no
  MCC folder given, `--own` links the root's game folder, never MCC's own.
- **Two names, one file name** ("LG Slayer", "LG-Slayer") would share records, the
  console log and the FAULTED report: the later folder is left out with the reason,
  and `new` and rename refuse such a name.
- Content writes (imports, Forge layouts, playlists, custom games, vote images)
  never change a copy hard-linked into another server.
- Packages: a field of the wrong type marks only that package broken; `map` and
  `game` files are named inside the content folder; applying one never replaces a
  content file already there.
- A malformed ModInfo.json skips that mod; a mod titled ".." can't write outside
  Maps/.
- Steam account names are checked (2-64 letters, digits and underscores); Esc at the
  sign-in writes nothing.
- MCC is found through Steam's own library list too; a path pasted in quotes
  (Explorer's "Copy as path") is taken everywhere one is asked for.

**The window**
- **Ctrl+C asks, like Q**: it ended the servers' care with no question. Ctrl+Z is
  ignored on Linux.
- **Selecting text in the window no longer freezes the servers' care**: the window
  writes from a thread of its own, so a paused console (Edit > Mark) holds up only
  the drawing.
- A frame that can't be drawn shows a red line instead of ending the window.
- "à" and other keys that share a code with the arrow keys type correctly on Windows.
- Names, chat and console lines are cleaned of control characters before they reach
  the terminal or window.log; wide characters (CJK, emoji) line up.
- A second window keeps the last good dashboard (no flashes of "no servers"), waits
  as long as each request takes, and says "no answer yet: it may still be doing it"
  rather than calling it failed.
- Long work (a new server, SteamCMD, the catalogue, the clean-up scan) ignores keys
  pressed meanwhile, and nothing a screen does holds up the servers' care.
- N asks again for a port or a player count out of range; G → Custom games won't
  delete one a server plays.
- *Decision*: the A console still gives the window back after two minutes without
  typing, even while events arrive.

**Settings, commands and the launchers**
- **Settings that do nothing are named**: a misspelt key (`[relay] enable`,
  `[automod] dryrun`) or one under the wrong heading is named at the start, on the
  dashboard and by `check` ("Settings that do nothing"), with what it was likely
  meant to be. **Values an older version wrote are named** ("Values from an older
  version"): `[watchdog] mode = "watch"`, `slow_frames`, `[setup] share` with
  content, `[server_updates] check_hours = 6`, the old repository name. Both are
  warnings: `check` still says ready.
- **Wrong types stop the start with the reason, naming settings.toml** (a `[[server]]`
  `warn_seconds` that isn't a list, `[server]` with one bracket…), instead of leaving
  a server out and blaming its dedicated.toml. Timings have minimums
  (`check_seconds`, `command_timeout`, `handler_timeout`, `stop_timeout` 1;
  *Decision*: `hang_seconds` and `ready_seconds` 30).
- **Windows paths**: the template's examples are in 'single quotes', a backslash
  escape error says how to write the path, a path with a control character in it
  (a `\n` typed in "double quotes") is refused, and `init <folder>` writes paths that
  read back.
- `check` also runs each part's own checks and judges playlists' labels by each
  server's program version.
- Commands wait as long as the work takes (an update 15 minutes, `rcon` 30 s); a late
  answer says "it may still be doing it". A server is named by its name, folder name
  or number (`2`, `#2`), with or without Huragok running. `status` exits with 5 when
  nothing runs and says when Huragok is starting again; `say` to an unknown server
  lists the servers; `-c other.toml` is honoured by the first start.
- **start.cmd / start.sh**: Python in a folder with accents or other letters in its
  path is found (the first start failed with "Check the internet connection"); a
  venv whose Python is gone is made again; packages that don't load are installed
  again, then the error is shown.
- The Docker image runs `start --no-menu`, so a settings problem is retried.
- A `[process] command` starting with `{executable}` is judged on the program it
  names.
- Tests and CI: the tests can't reach past the machine or a real server's ports
  (49170-49199), and no fake server outlives a run, so they're safe on a PC that
  hosts servers; an error nobody sees (an asyncio task's, a destructor's) fails the
  test, and a hang ends the run with every thread's stack. `linux-check` now fails
  when the tests fail; CI runs Python 3.11 to 3.14 and the suite from the release
  zip itself.

## 0.2.1
**The watchdog acts by default.** A server that dies after a game (every player
dropped at once, nobody can join again) or sits stuck on the scoreboard with
players waiting is restarted at once, instead of waiting five minutes for the
server program's own rule. `mode = "watch"` still only logs.

- **Slow frames alone restart nothing** unless `slow_frames = "act"`: they're
  logged and shown in the window. Replayed against the live server's log (27
  starts, 100+ players on a 2 GB map), the frame rules would have restarted it
  mid-game 372 times and faulted it in 22 different hours; a full server is slow
  anyway, and a restart doesn't make it faster. The drop rule fired exactly on the
  six post-game deaths in the same log.
- A server already shown as critical for slow frames is still restarted when it
  then dies or gets stuck.
- Existing installs keep what their `settings.toml` says: one written by 0.2.0 says
  `mode = "watch"`; change it to `"act"`.

## 0.2.0
**The window, and one folder per server.** The supervisor is now a live dashboard
with single-key control, and the layout follows the servers: the supervisor at
the root, each server in `SERVERS/<name>/`.

- **The window:** every server's state, players and game, redrawn each second,
  with keys: S/X/R start, stop, restart (with a countdown for the players, or
  right now), K cancel, T toggle autostart, M message players, A an RCON
  console through the supervisor's own connection, P players, L a window
  following a log, U update the supervisor, E/O edit files and open the folder,
  W start at boot, H help, Q quit (servers keep running). Opening a second
  window shows the same dashboard and hands its keys to the first; it takes
  over when the first closes. `start --no-menu` is the old plain log, with
  typed commands.
- **One folder per server** under `SERVERS/`, each what `dedicated init`
  makes. Folders added while running are picked up within seconds. The 0.1
  drop-in layout still works (`server_folder = ".."`).
- **Per-server state machines:** idle, launch, booting (up once RCON answers),
  running, countdown, stopping, backoff, faulted, external. Crashes back off
  (`backoff_seconds`) and `max_failures` in a row or more than
  `restarts_per_hour` automatic restarts mean FAULTED, with
  `logs/faulted-<server>.txt`. Chat warnings before planned restarts follow
  `[restarts] warn_seconds` (5, 3, 1 minute, 30 s), skipped when nobody is on
  and ended early when everyone leaves. A `daily_restart` time, for all servers
  or one. What each server is wanted to do survives closing the window
  (`records/servers/`).
- **The `process` backend runs on Linux too** (the `windows` name still works):
  `project-reclaimer.exe` directly on Windows, through `wine` on Linux, or any
  `[process] command`; a clean stop is Ctrl+Break or SIGINT. Servers run in
  their own process group or session, so closing the supervisor never takes
  them down.
- **From outside:** `status`, `stop [server…] [--now]`, `close` (the supervisor
  closes, the servers keep running), `restart`, `say`, `watch`, and `rcon`
  through the running supervisor's connection, all via `records/requests/`;
  `records/live.json` is what the dashboard shows.
- Two supervisors started at the same instant from one folder can no longer
  both run (the lock is taken atomically).
- Settings: `servers_folder`, `[restarts]`, `[process]`, `[[server]] autostart`
  and `daily_restart`. Events: `server.ready`, `server.adopted`,
  `server.countdown`, `server.countdown_cancelled`, `server.faulted`.
- **Setting servers up** (docs/setup.md): **N** makes a new server from a
  package: `dedicated init`, Halo 3's files, one content folder and one ban list
  shared from the root (`[setup] share`; hard links, so no space is used), the
  package's playlists, content and Workshop items (`dedicated mods`), a made-up
  RCON password, `dedicated check`, then it starts. **G** is what a server plays:
  `dedicated content`, playlists (list, show, new, use, edit), Workshop items
  (add, remove, install), check, save as a package. **C** runs `dedicated check`.
  **E** edits any server's files too, and the server's reload result shows in
  the events. `PACKAGES/` with six starter packages (Team Slayer, Big Team
  Battle, MLG Hardcore, Infection, Scripted Modes, Campaign Co-op). Commands:
  `new`, `package`, `content`, `playlist`, `workshop`, `dedicated`. One
  `project-reclaimer.exe` at the root serves every server. Folders in `SERVERS/`
  starting with `.` or `_` are ignored. The dashboard knows what each server is
  set to play (`plays`).
- **Managing a running server** (docs/managing.md): **A** the console shows the
  server's events as they happen and asks your name once, which the server
  records on what you do. **D** changes a server's settings live: the catalogue
  with current values, written to `dedicated.toml` in place, each with when it
  applies. **B** bans, admins and the VPN block. **U** also updates the **server
  program**: the newest Project Reclaimer release, checked against its
  `SHA256SUMS.txt`, put in place of every copy (the old ones kept in
  `records/previous-program/`), each running server restarted after its game or
  now; `[server_updates]` (check, install = ask / after_game / now);
  `update --program [--now]`; the dashboard header shows the servers' version
  and when a newer one is out. **The console relay** (`[relay]`): moderators
  elsewhere connect the official RCON client to the supervisor at the server's
  game port + 1000, each with their own password and role; only the commands
  their role allows pass (commands.toml's lists), the server reads who acted,
  events are relayed (players' addresses to admins only), five wrong passwords
  lock an address out of the relay, not the server; Source RCON tools use the
  same passwords at game port + 2000. **G** also imports MCC's own matchmaking
  map and game variants (or any folder's) into a server's content
  (`content --import`). The dashboard shows the next game (a `nextmap`
  override) and when a playlist vote is open. Events: `server.program_updated`.
- **Everything to choose from is listed first.** **G** reads the server's whole
  catalogue (maps, mod maps, variants, game types, variants, mods with their Forge
  layouts, Workshop items) and shows it as numbered, pageable lists; playlists are
  **built and edited by picking** maps and game types from those lists (weights,
  leave-outs, vote seconds, rename), checked with the server program and offered
  to the server; packages show their games before you pick one; **D** picks a
  playlist from the files. A mod's shipped Forge layouts can be installed into
  `content/Maps`. **I** / `steam`: SteamCMD for Workshop items: found or
  installed (root or standard folder), the account signed in once in its own
  window, `[workshop]` written into every server, optional PATH; the Workshop
  screen shows its status. Listings with a quoted display name (`"file"
  "Name" · Base`) are read right.
- **Nothing hangs the window any more.** The server program's slow commands
  (`check`, `mods`, `playlist`) show their output as it comes and **Esc
  cancels** them. Adding Workshop items to a *running* server no longer starts a
  second SteamCMD beside the server's own fetch: the screen follows the server's
  console instead, and shows each item's verdict (fetched, or its map skipped
  for missing `.mapinfo`). The server's Workshop lines are events
  (`server.workshop`, `server.map_skipped`) and appear in the dashboard's events.
  Messages on several lines keep their time and level in the dashboard (the
  rest indented under the first); the server's reload replies are logged as one
  line. The dashboard's keys are grouped (Servers / Live / Set up / Program) and
  a server in the lobby reads `lobby: Guardian Slayer`. A playlist the server
  program can't play as built names the games it can't play and offers to drop
  them; a cancelled pick says so. **`logs/window.log`** is a plain copy of every
  screen: what was shown, asked and answered (passwords masked), with the key and
  the time, for finding out what happened afterwards; the supervisor's log notes
  each screen opened and closed.
- **Every screen is laid out the same way:** a title with one line on what the
  screen does, section headings that show where you are as a path (`Server
  1 › Game content › Playlists`), numbered lists in aligned columns with the
  description in gray, and a menu block of `[key]` options in two columns when
  they fit (one when each has a note), with the way back in gray beneath it.
  **Log lines and server events no longer land inside a question.** While a
  question waits they are held, shown together once they stop coming (a quiet
  second, or every few seconds while they keep coming), and the menu block and
  the question are drawn again beneath them, with whatever was typed so far.
  The console (A) shows chat and events the same way, between commands.
- **The commands print in the same look:** `status` draws the dashboard's own
  table; `check` is sectioned (the supervisor, each server, parts, commands) with
  a green or yellow verdict; `package list`, `playlist`, `workshop`, `steam` and
  the first start are numbered, aligned lists with the description in gray;
  `--help` groups the commands as the dashboard groups its keys. Colours only on
  a real console (`NO_COLOR` turns them off); into a file or a pipe the same lines
  come out plain. `logs/supervisor.log` names the part that spoke without the
  package prefix (`manager:`), and the plain log (`--no-menu`) shows warnings in
  yellow and errors in red. `watch` colours what it follows the way the dashboard
  colours its events: time and level in gray, problems red, warnings yellow, a
  server coming up or a reload green, stops and restarts magenta, players and the
  Workshop cyan; the server program's own output (`dedicated`, `playlist show`,
  `workshop install`) gets the same treatment. A server that's off answers `rcon`
  and `say` with "isn't running" instead of a Windows error number. The console
  relay reports a port beyond 65535 as a problem instead of failing. The
  dashboard's Recent events and the lines held during a screen use the same
  colours as `watch` (the window's own `window: G opened` lines stay in the log); the console log's session marker and the
  `logs/faulted-<server>.txt` file are laid out like the rest (why, what to do,
  where its folder and console are, then the last console lines). A second
  window shows the log's lines the way the first shows its events (time, level,
  message), and the Workshop screen's follow of a running server's console
  colours lines as `watch` does. The settings screen says "Takes effect: …" so
  every phrase reads as a sentence; the Workshop screen names S (not I) for the
  SteamCMD setup; N says why a port or player count that isn't a number ends it;
  the Linux launcher is named in the "stop them with" line; the plain log's typed
  `status` no longer ends in a dangling separator. From reading every message the
  main flows don't reach: a package's broken playlist is named once, not twice; a
  failed `dedicated` command says "failed." beneath its red Error line instead of
  repeating it; a stop command that prints nothing no longer leaves a dangling
  colon; the console relay says "the port is in use" instead of two nested error
  numbers; the watchdog's health line says "phase unknown" rather than "?"; and
  `status` with no servers gives the layout help the same "Server folders"
  heading the first start does. From re-reading every screen and command on the
  final build: a cancelled or timed-out line prompt shows "(cancelled)" one
  space after the question, as a key prompt does; wrapped listings break a long
  path after a `\` or `/` instead of mid-name (`status`, `check`, the file
  lists); the "Several servers" refusal reads the same from every command; the
  first start's backend note lost its nested parentheses; and `new`'s final
  "Fix the problems" line is no longer indented on stderr.
- **Keeping servers up, from the live server's crash log** (85,000 lines, 27
  starts): the watchdog's "every player dropped at once" restart now needs nobody
  left (`drop_left = 0`). All seven post-game deaths left nobody; the one
  mid-game drop that left 3 of 73 on recovered by itself, so a drop like that is
  only logged now. A server folder whose `dedicated.toml` can't be read, or
  that repeats another server's name, is left out alone (named in the window, the
  log and `check`) instead of keeping the supervisor from starting at all; the
  folder named after the server wins over a copy, and a running server whose file
  breaks is kept as it was. A `[[server]]` block or `servers` entry in
  settings.toml naming a server that isn't there is a problem shown, not a
  reason to stop. On Windows the window's QuickEdit is switched off: a click in
  the classic console no longer pauses the supervisor until Enter.

## 0.1.1
- The README says what to do when Windows warns that a downloaded `start.cmd`
  comes from an unknown publisher.

## 0.1.0
First version, tested against Project Reclaimer v0.9.18.

- **One folder you put in your server folder.** `start.cmd` (Windows) or
  `start.sh` (Linux) is the one way to start it: the first time it installs
  what it needs into `engine/.venv`, writes `settings.toml`, `commands.toml` and
  `automod.txt`, and picks how to run the servers from what's in the server
  folder. The program lives in `engine/`; updating means replacing it.
- **Keeping servers up:** backends `windows` (the supervisor runs each server),
  `docker`, `command` and `attach`; restarts now, after the game or when empty;
  hang detection. Closing the supervisor leaves the servers running;
  `stop` stops both. Only one supervisor runs from a folder at a time.
- **In-game commands with permissions:** `commands.toml` lists, for each role
  (`everyone`, `moderator`, `admin`, `owner`), its players and its commands, and
  `[off]` for commands nobody can use. Edits apply while running. Admins are the
  server's own, read live over RCON so the lists never drift apart. The
  commands: moderation (`!warn` `!mute` `!kick` `!ban`…), looking people up
  (`!players` `!whois`), and running the server (`!map` `!say` votes, teams…).
- **automod:** one word list, a rule per line: words, cascading timers and
  chances before a ban; `!strike`, `!strikes`, `!pardonplayer`.
- **watchdog** (health, watch mode) and **eventlog**. The watchdog restarts at
  once when the server drops most of its players in one go (`Host roster lost …`
  in `server.log`), without a countdown when nobody is left.
- Core: one RCON connection per server on the host's reserved spot, live server
  state, `server.log` and `status.json` watching, event bus, SQLite records of
  players and actions. Each part runs on its own queue with time limits and is
  switched off alone if it keeps failing.
- **Updates from GitHub releases:** it looks for a new version at start and
  every few hours, says what's new in its window, and installs it only when
  the host types `update` there or runs `start.cmd update` (or, with
  `[updates] install_on_server_restart`, when a server restarts). Servers keep
  running while it updates; only the program files are replaced.
- Commands: `start`, `check`, `stop`, `update`, `rcon`, `init`. Typed in the
  supervisor's window: `update`, `check`, `status`, `stop`, `help`.
