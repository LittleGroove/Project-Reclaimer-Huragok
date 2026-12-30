# Changelog

## 0.8.1

### Event rules do much more
**A rule can kick and mute now, and it isn't moderation.** `kick: <reason>` takes a player off and lets them straight
back (`kick_for 10m: …` keeps them out a while); `mute voice 10m: …` silences their voice, text or both on that
server. Each is logged ("removed by rule …", in their record and the feeds) and moderation never acts on it: no
strike, no ladder step, nothing kept off or in force, nothing later harder because of it. The server counts even a kick
that keeps nobody out on its own kick timer, so Huragok pardons it straight after, unless someone else's kick there
still counts. A rule never bans.

**Safeties, never limits.** A rule never kicks, mutes or moves staff; one that kicks or mutes needs a condition about
the player (`WHEN join THEN kick` alone is refused); a new one starts off; and **Try it** names who on that server it
would hit now. A rule's limits are its own: per hour may be none.

**Many more blocks.** WHEN: a chat line's words (disguises undone, never a strike), a first visit, back after days
away, a new name, on so long, a death or a suicide, a team change, a rank given or taken, a Discord link, the
anti-cheat, a start, a restart, an update waiting, a vote's end, a player turned away, a team's score, a poll's
answer. ONLY IF: `not`, `any_of`, the player's name, ID, visits, team, numbers this game, strikes, a link, a mark, a
counter, a chance, the date, the phase, a team's size or score, the next game, a vote's target's rank. THEN: kick,
mute, a note on their record, balance once, a voice key, say one at random, say in colour, a poll, a Discord message
to a linked player, and the rest below.

**The rules make the limits: marks, counters and OTHERWISE.** A mark goes on a player or a pair (who tried to kick
whom) for a time or for good; a counter counts per player, server or all, back to 0 daily or each game; OTHERWISE steps
run when the conditions don't hold. The `kick-vote-wars` template uses them: no kick vote on whoever tried to kick you
for half an hour, nor on the same player twice in an hour. Marks and counters carry on across restarts, go with an
export, and are listed (and a mark lifted) in the window, Discord and `huragok event-rules marks`.

**What plays and the live settings, from a rule** (the one exception to Huragok never changing them, and only through
the console, never a file): votes (call, pass, and with the vote gate a server's own file turns on, allow or deny a
player's call before anyone sees it), the next map and the queue, ending a round or a game, Forge switches, the
server's name, ping limit, teams, joins and playlist weights, saves, and a restart through Huragok's own safe
restart. Each is sent only to a Project Reclaimer version it was checked on (0.10.15 so far); on another it's skipped
and said. Each rule that changes a live setting has a restart switch: on, the setting goes back at the next restart;
off, it's set again after each restart.

**Bots and panels.** A rule can fire when a `reclaimer-bot` joins the server's chat or leaves it (`bot_join`,
`bot_leave`, any bot or one by its name: `{bot}`, `{bot_id}`, and why it left, `{reason}`: kicked, banned, lost its
role, or left). A bot isn't a player, so a bot's rule takes no step or condition for one: its `mute` would reach the
bot, and a rule never acts on your own tool. What a bot says in chat is never moderation's and never sets off a chat
rule. A rule can show a **panel** on every player's screen (`panel news side 30s: Tonight || Next: {next} || buttons:
Yes, No`: a title of up to 40 characters, up to 4 lines of 80, a progress bar a counter can fill, where, a colour, how
long), change it (`panel_update`) and hide it (`panel_hide`). The server refuses a whole panel for one part too long
or empty, so a title is cut to 40, a line to 80, and a line or button its placeholders fill in to nothing is left out
(a title that fills in to nothing isn't sent, and its run says why). **Its buttons are labels only:** Project
Reclaimer can give a button a command, run as whoever presses it with all their role allows, past every safety (a
password included), so a rule never does, and a press comes back as **`panel_press`** for a rule to act on, the
presser as its player, through every safety.
`panel_press` is built from Project Reclaimer's docs, which don't say its fields (nothing but a person at a game can
press a panel): it's to be confirmed with a real press. All of it was checked on 0.10.15 and goes only to that version
or older, as the steps that change what plays do; none of it starts off.

**A rule on a poll's answer fires on a real server.** 0.10.15 names a decided poll's winner by its place among the
answers, and that's how it's read now (in 0.8.1-beta.1 a rule waiting for one answer never fired). **A poll that
waits its turn says so:** one asked while a vote or poll is on screen opens after it, and its run says queued, not
done.

**A rule with every server unticked reads "on no server"**, not "nowhere (its servers were removed)". A line whose
placeholders fill in to nothing (a vote's target, on a join) isn't sent as an empty line: its run says so, as **Try
it** does.

**The window's event rule form is tidy.** Picking a block's kind no longer jumbles its drop-downs and buttons: each
block is two lines, its kind and buttons first, its fields under it, every label with its field.

**Every editor, checked at its limits.** Each block kind, written in the window, the terminal or Discord and read back,
is now the same rule, with the most each editor holds. What that found and fixed: a map with a space in its name and
no mode read back as a map and a mode (`next_map Last Resort ||` now); a counter's range below 0, a mark named `here`
and `not any_of` didn't read back as written; a rule posting in two Discord channels had every post moved to one when
its form was saved; a long WHEN line gave a form Discord refused; a page longer than Discord shows ends saying it's
cut and where to read the rest; `huragok event-rules show` writes a line holding `"` or `$` so it pastes back into
the shell whole, and `try` finds a rule whose name has a space. In the window, every drop-down has its label, a
rule's **Try it on** stays beside its drop-down, a new rule is off only while one of its steps makes it start off, and
no hint is cut short.

### On a Mac
**Huragok keeps the Mac awake while it runs** (decided 26 December 2026), as the Python Huragok did: a Mac that
sleeps drops every server. The service runs macOS's own `caffeinate` beside itself (`-i -s -w`, so the Mac doesn't
sleep, its display may, and it ends with Huragok however Huragok ends), started again if something ends it; if it
can't start, Huragok runs on and says why. The Mac's own Energy settings are never changed. With Huragok stopped the
servers keep running and the Mac may sleep: System Settings › Energy keeps it up then too. Not on Windows or Linux.

**The report and the self-test say whether the Mac is kept awake.** On a Mac, `huragok report` has a **This Mac**
section, read from the Mac's own tools: its macOS version, whether caffeinate keeps it awake for the Huragok running,
whether it sleeps when idle by its own settings (`pmset`'s sleep, disksleep and displaysleep) and starts again by
itself after a power cut, and whether Rosetta 2 is there for Valve's SteamCMD. The self-test's **keeping the Mac
awake** says the same, a WARN when nothing keeps it awake.

**The check before the switch, on a Mac: lines to paste, nothing to unzip by hand.** Its Mac part
([checking-before-the-switch.md](checking-before-the-switch.md)) downloads this Huragok with `curl` into the check's own
folder and unpacks it there, so macOS runs it without asking; the `xattr` line is only for a copy a browser downloaded.
Every line of it is run as written on GitHub's own Mac each time this Huragok changes, beside a running Python
Huragok, and so is the switch itself, its undo, and the switch again.

**The app is installed whole, as it was signed.** Installing copied the program alone out of `Huragok.app` into an app
it made around it, without the app's signature, and with the quarantine your browser put on the download, so macOS
could ask about the installed copy again, or refuse it at boot with nobody there to answer. Now the whole app is
copied, every file as it was signed, and without the quarantine; opened from the read-only copy macOS makes of an app
opened where it was downloaded, it's copied out of that.

**An update puts the new version's whole app in.** It put the new program and its `Info.plist` under the old app's
signature, with the version before kept inside the app, so the app's signature never held after an update. Now the new
app goes in whole, swapped with the old one in one step, and the version before is kept whole beside it,
`Huragok.app.old`; putting it back puts that whole app back. Clean up offers it once the new version has run well.

**Uninstalling takes the whole app away,** its signature and `Huragok.app.old` too. It left the signature behind, and
with it a broken `Huragok.app` in Applications.

**An uninstall that can't take off starting by itself takes nothing else away.** Turning down the administrator's
password the launch daemon's removal asks for went on to take the program away, leaving a daemon that kept trying
to start a program that wasn't there. Now the program and the data stay, and it says to run
`huragok uninstall` again in Terminal.

**Started at login, only this Huragok's own entry is started.** launchd keeps an entry as it was loaded: one loaded
under Huragok's name from the Python Huragok's item (whose unloading the takeover couldn't do), or from this entry
before its program moved, was what started, the Python Huragok among them. That job is let go first now.

**Installing beside the Python Huragok holds starting by itself until the takeover** (on Linux too). `huragok install
--autostart boot` or `login` there was refused after the program was in and the data folder made, saying to turn the
Python Huragok's start at login off by hand, which `huragok takeover --undo` couldn't put back. Now the install goes
through and says to run `huragok autostart boot` (or `login`) after `huragok takeover`; asked in a terminal, it doesn't
ask what it can't do yet. **And `huragok takeover` says when nothing starts Huragok by itself** afterwards, with the
command that does: the Python Huragok's start at login was turned off as it was taken over, and nothing said that after
a restart nothing would look after the servers.

**The self-test says what only a Mac can show:** whether macOS runs the app from a read-only copy, whether it still
carries a download's quarantine, whether its signature holds, and what launchd has of starting by itself (loaded or
not, running or not, how it last ended). The report carries it.

**Full Disk Access after an update.** The guide now says it: macOS ties the Full Disk Access of an app signed as
Huragok's is (without a developer identity) to that exact build, so it's given again after an update. Servers kept out
of Desktop, Documents, Downloads, iCloud Drive and other drives never need it.

**Commands over SSH find the Huragok running.** Huragok's local connection is in your own temporary folder, which a
session over SSH doesn't name: there `huragok status` would say Huragok wasn't running, and a command that starts
it would try a second one. The folder is now the one macOS names for you, whatever the session.

**The Mac's own names never show in a log or a report.** Besides the name its network gives it, a Mac has its
own: its local name (as in `<name>.local`) and the name it shows on the network (`Jo’s Mac`). Each is taken out
now, as the computer's name always was (`$HOSTNAME`).

**A game port held on IPv6 is seen as taken.** Project Reclaimer listens on every address, IPv6 too, unless told
otherwise; macOS lets only root read which ports are taken, so Huragok tries each port, now on IPv6 as well.

### Everywhere
**Two players with one name are told apart in a vote.** Project Reclaimer 0.10.15 names a vote's player as "Name
(ABC)", the tag the start of their engine number; Huragok read it as the start of their player ID, so a vote on one of
two players sharing a name couldn't say which.

**A server whose folder goes while it waits to try again is forgotten at once.** It was said to be still running
and started again from the folder that wasn't there, five times over, until it was FAULTED.

**A held mod update stops every server with the mod's map open before the holder's game restarts.** A server whose
game had just started on one of the mod's maps could be counted as not using the mod: when its console said its game
was on before Huragok had read the program's line saying that game began (its console log is read once a second), the
line, read second, wiped the map the game had just played. The holder's game then restarted at once while that server
still had the map open, so the update stayed held until it was warned stuck. Now what its console log says is read
first.

## 0.8.0
Released 26 December 2026.

**The first Rust Huragok.** A rebuild, not a port: the Python Huragok grew more features than it could keep stable, so
each piece was judged again. What follows is what changed for a host coming from the Python Huragok 0.7.2, area by
area. The guide is [guide.md](guide.md); the details are in [technical-reference.html](technical-reference.html).

### The program
**One program, no Python.** Huragok is one file per system: `huragok-<version>-windows-x64.exe` on Windows (installed
as `huragok.exe`), `Huragok.app` on the Mac (Apple Silicon, zipped), `huragok` on Linux (x64, in a `.tar.gz`). Python,
`start.cmd`, `start.sh` and their start loop are gone. `huragok --help` and `huragok --version` work as options too.

**A licence of its own: the GNU Affero General Public License, version 3 or any later version** (AGPL-3.0-or-later),
with two additional terms in `NOTICE`: a modified Huragok keeps the About section's credits, and says it's modified and
by whom. The Python Huragok keeps its own licence, the GPL (GPL-3.0-or-later). Everyone on your servers can ask where
Huragok's source is: `!source` in game and `/source` on Discord give its address (the `source.url` setting, this
repository's `rust` branch unless you set another) and its licence.

**An icon of its own.** The Superintendent's happy face `[^_^]` in green lamps on a dark street sign, the face the
window shows: in the exe (Explorer, the Start menu, the taskbar), on the Mac's app, on Linux beside the desktop file,
in your own icon theme (uninstalling takes it away), and on every Huragok window. An update brings a new version's
icon with it on the Mac and Linux too, with no reinstall.

**On your PATH once installed.** Installing (not a portable copy) adds Huragok's folder to your own PATH on Windows,
so `huragok` works in any new terminal, and a link in `~/.local/bin` on the Mac (Linux installs there already); where
`~/.local/bin` isn't on the PATH, installing says the line that puts it there. Never the computer's PATH, never an
administrator. Uninstalling takes it off.

**A window replaces the console dashboard and its keys.** Five pages, one for each thing you look after: Servers,
Players, Moderation, Discord and Huragok. Each is one list, with the log panel always at the bottom (one part or every
part, every server or one, or a server's own console). The mood line and the Superintendent's face head every page.
The second window, held interruptions, transcripts, paging and typed number lists are gone with the console. What
removes or lifts asks first beside its row (a player's Unmute, Pardon, Unban, Clear strikes and Revoke VPN, and In
force's lifts among them), and a player's Reason and Time are their own: they start empty for the next player. A window
left open across an update that can't read the new version says so ("open it again"), never empty pages.

**And a console in a terminal: `huragok console`.** The window's pages full screen in a terminal, for a computer
without a desktop or over SSH, on every system: the boot's check printed a line at a time, then Servers, Players,
Moderation, Event rules, Discord, Huragok, the log and the alerts, each with its keys at the bottom and every key
behind `?`. It's a view like the window, onto its own data folder's Huragok, and goes through the same requests; what
removes or lifts asks first, and a time and a reason are always two fields.

**Huragok runs in the background.** Closing the window or a terminal never stops it. Only `huragok stop` (or **Stop
Huragok** in the window) does, and even then the servers keep running, as `close` did. Every command talks to the
running Huragok over a local connection only you can reach, and starts it first when it isn't running. A command
or the window sends nothing to whatever answers there unless it runs as you, so another account on the computer
that took the connection's name first is never sent your requests (a bot's token among them).
`records/requests/` and `records/live.json` are gone.

**Installed like a real program, or portable.** The first start asks. Installed, the program lives where programs
go (`%LOCALAPPDATA%\Programs\Huragok` on Windows), its data in your user data folder, and its servers in a folder of
their own, each movable (`huragok move-data`, `huragok move-servers`); on Windows it gets a Start menu shortcut and an
entry in Settings › Apps whose Uninstall runs `huragok uninstall`, both written afresh at every install and update with
the program's icon named. **Portable, everything is in one folder you pick:** the program, its data (`huragok-data`)
and its servers (`huragok-servers`); on a Mac the folder holds `Huragok.app` with the data beside it, never inside it.
Each portable folder is a Huragok of its own, so several run side by side: a servers folder belongs to one Huragok
(`huragok-claim.json` in it names that Huragok; another refuses it, saying which one has it, an install before
anything is made), and each needs a Discord
bot of its own. A portable folder names its servers inside itself, so carried to another drive or computer it finds
them; one whose data folder an account there may not open says so, with the one command an administrator runs to give
it to that account. `huragok install`, `huragok install --portable --folder <folder>` and `huragok uninstall` do the
same from a terminal, and swap installed and portable both ways, the data coming along, servers in Huragok's own folder
too (never a running one), and the installed copy taken away once its data is in a portable folder. Starting by itself
is offered for a portable copy too, as for an install. Uninstalling never deletes the servers folder. Wherever the
data folder is (a portable copy on another drive too), it's made yours alone, your account's and the system's, since
its database holds the bot's token.

**It starts by itself: at login on Windows, at boot on a Mac and Linux.** On a Mac and Linux at boot is the
recommended choice, with nobody signed in: a macOS launch daemon that runs as you (never root), a systemd user unit
with lingering on Linux; at login stays a choice. On Windows it starts when you sign in (a scheduled task of your own,
no administrator), and its servers run while someone is signed in; Windows' own automatic sign-in, if you turn it on,
brings them back after a restart, and Huragok doesn't set it. A Windows task at boot with nobody signed in needed your
account to "Log on as a batch job" and wasn't reliable, so it isn't offered (decided 24 December 2026). **A password is
never stored, or asked for.**
- `huragok autostart login|off` (and `boot` on a Mac and Linux), and `--show` to see exactly what would be written.

**Huragok keeps itself well, from inside.** Nothing watches it from outside. A crash, or its own loop stuck for 2
minutes, is written down and a fresh copy started; the servers keep running and are picked up. A third fresh start
within 10 minutes isn't made: it stays down and says why. **Stop means stop:** after `huragok stop` nothing brings it
back behind your back until the computer next starts; any command or the window starts it again at once.

**Everything is in one database.** `huragok.db` holds the settings, ranks, word rules, banned names, interval
messages, players, the record, strikes, mutes, Discord's setup and records, every game's stats and Huragok's own
event log, each with a retention. `settings.toml`, `commands.toml`, `automod.txt`, `names.txt`,
`intervalmessages.txt`, `discord.toml`, `records/` and `logs/` are gone. The one text file left is `startup.log`, for
when the database itself can't be opened.
- **Each server's output is kept 7 days, compressed,** in the database. The console log a server writes is only a
  spool.
- **The event log** keeps everyday lines 30 days and warnings and errors a year.
- **Player addresses** go 90 days after a player was last seen from them; chat after 30 days.
- **One previous version of the program** is kept, not every version ever.

**Settings are edited in the window or with a command,** each checked as it's typed and in force at once:
`huragok settings`, `huragok setting <key> <value>`, and a server's own with `huragok server set`. Only values you
changed are stored. A mistake in one setting is said once and its default used: it never keeps the servers down. **A
setting's name Huragok doesn't read is refused,** naming the close ones ("did you mean stats.relay?"); the Python
version kept a misspelt one and did nothing with it.

**Updates of Huragok itself, from its GitHub releases.** It looks a minute after it starts and then hourly, and says
once when a new version is out: in the log, on the window's Huragok page and on Discord. It installs when you say
(**Install** on the Huragok page, or `huragok update`; `huragok update --check` only looks), or by itself at a quiet
moment with `updates.auto` on. Betas only with `updates.beta` on. The servers keep running throughout; one previous
version is kept, and a new version that doesn't start and answer within 2 minutes is put back by itself, saying why,
and isn't tried again unless you ask. Discord's server card has **Check for updates** for staff. A new version that
changes the database in a way the one before can't read keeps a copy of it first (`huragok.db.before-<version>`); if
it's put back, so is that copy, and what it wrote in its minutes is kept aside (`huragok.db.after-<version>`), never
deleted, so the version put back starts on a database it reads.

**`huragok say` and `huragok logs --follow`.** `huragok say <server|all> <text>` puts a `[Server]` line on one server
or every server, as an admin's `!say` does, and says how many took it ("Sent to 5 of 6: Bravo didn't answer").
`huragok logs --follow` shows the live log in a terminal, one server's or one part's if you like, until Ctrl+C.

**`huragok selftest` checks an install from end to end:** the program, the folders, the database, each server's
program, who Huragok runs as, starting by itself, the local connection, the firewall, and one hidden server started
and stopped. It writes a report to send.

**`huragok report` never holds a secret or a player's address,** and works when Huragok won't start. It carries the
versions, the status, the warnings, the newest self-test, what `huragok takeover --check` says, and the events, every
time in this computer's own time with its zone said.
[Checking a computer before the switch](checking-before-the-switch.md) runs the self-test and that check beside a
running Python Huragok, changing nothing of it, and sends the report back.

**Export and import: one file, every part a choice.** `huragok export` writes one compressed file of the parts you
pick (players, moderation, ranks, Discord, stats, settings). Each secret (the bot's token, the webhook addresses, the
stand-in key) is its own choice, with a warning, and never in unless named. `huragok import` adds to what's there and
never wipes it, as the Python version's 0.7.0 did; `--check` shows what it would add first, and `--parts` takes only
some. An import that gives faculty or the host asks an extra confirm. The same export is never taken twice. **Discord's
part comes only into a fresh Huragok:** into one with Discord tickets of its own it's refused, saying why, unless you
say yes twice; the rest can come without it.

**Clean up knows everything Huragok made,** each with its size: the previous program, old console spools, temporary
files, exports and reports left in the data folder, copies of the database (one made for an update only once that
version has proven itself). Nothing goes unless you pick it. About a week after a takeover it offers to archive the
Python folder, never delete it (all but its `SERVERS` when the servers are in it, which stays where it is with the
servers running), and to remove the Python bot's webhook addresses (before then, with a confirm of its own). What it
holds for now it says, with until when, and its question says an archive is only moved, never deleted.

### The look
**The window wears New Mombasa's street signs at night:** near-black, the VISR's brighter colours, its own fonts
inside the program, and the Superintendent's face as coloured lamps on a sign board, in its mood's colour.
- **The face reacts** for a few seconds to a join, a mute (KEEP IT CLEAN!), a kick or ban (CRIME DOESN'T PAY!) and a
  call for staff (BE A HERO! REPORT VIOLATORS!, pulsing red), then goes back to the mood.
- **An alert level at the end of the page tabs** (ALL CLEAR, LOOK HERE, ALERT), and red counts of what you haven't
  seen, on the tabs and the server rows: crashes, FAULTED servers and servers restarted again and again (each clears as
  you open its server), and calls for staff (also as you open the Players page).
- **Toasts** as slim signs at the top right, and **a banner across every page** when a server crashes or is FAULTED,
  with **Open** and **Dismiss**.
- **Server rows in two lines,** one line each past 12 servers, names shortened by a tag they share, shown as a chip,
  and a gauge of how full each server is (its `dedicated.toml`'s `max_players`).
- **Keys:** Ctrl+K the command palette, 1-9 a server, G the servers busiest first, X players' IPs, ? the field manual.
- **A player opened shows a glyph** drawn from their player ID. **IPs are hidden** each time the window opens, in the
  log panel, the console and the Moderation page too; shown, they stay so until you hide them or the window closes,
  the switch yellow all the while.
- **Saying on one server or every server** from the Servers page, with its tally. **About Huragok** on the Huragok
  page: who made it, its licence and source, the credits (ONI RCON, whose ideas Huragok took), Microsoft's notice for
  the Halo lines it quotes, and what it carries. `NOTICE`, beside the source, has them in full; Discord's `/source`
  gives the credits too. **`huragok licences`** prints the licence texts and copyright notices of the Rust crates
  Huragok is built from, which the program carries inside it (each text once, with its crates; `huragok licences
  <crate>` one crate's), as their MIT, Apache and BSD licences ask of a program shipped on its own; About's **Show the
  licence texts** shows the same in the window.
- **A boot as the window opens:** a sign board lights up, the Superintendent's face wakes on it, and a real check
  rolls in under it (the service and its connection, the database's quick check, each server, the Discord bot, open
  warnings; past 12 servers a tally and the worst five), then the verdict in its words: WELCOME! ACCESS GRANTED!,
  DETOUR! PROCEED WITH CAUTION! or PLEASE REMAIN CALM!. The full boot (the default, about 10 s) shows Huragok's three
  parts first; quick is the check alone (about 3 s); off opens the window at once (`window.boot`, the Huragok page, the
  palette). The very first start plays the full boot. It never runs past 11 s, never holds the window back, and any
  key or a click skips it (1-9, G, Ctrl+K and ? skip it and do their job); an alert while it plays shows once it ends.
- **An alert sound:** Two lamps, Huragok's own (two bell notes, CC0), played by the computer's own player (Windows'
  own, `afplay`, `pw-play`, `paplay` or `aplay`) as a crash, a FAULTED server, a restart loop or a call for staff comes,
  one at a time. `window.sound` turns it off.
- **Your own pictures** in place of the faces, the mark and the boot's three scenes, and your own alert sound (WAV),
  kept in the database (**Art and sounds** on the Huragok page) and carried by an export's `settings` part.

### The servers
**The Superintendent is the same state machine,** with the same defaults: the countdown (5 min, 3 min, 1 min, 30 s),
restarts after the game or when empty, the daily restart, backoff after crashes (5, 10, 30, 60, 300 s), FAULTED after
5 failed starts with a try after 30 minutes and then hourly, and servers running at high priority on Windows (normal
on Linux and macOS, where anything above it needs root).

**Adding a server means making its folder with Project Reclaimer's own `dedicated init`.** Huragok finds a new folder
within 10 seconds and takes it once its `dedicated.toml` has been left alone for a minute. Folders starting with `.` or
`_` are set aside.

**A server is known by its stats key, never its name.** Its folder's `data/stats-key.json` (Project Reclaimer's own)
identifies it. Renaming a server, or moving its folder, keeps its records, stats and settings with it. A folder copied
by hand, with the same key, is held and never taken for the first.

**The stats relay writes nothing into a server's files.** Its address is given to the server as it starts, through
`RECLAIMER_DEDICATED_STATS_SERVER`, which Project Reclaimer reads over `dedicated.toml`'s `stats_server`. Nothing needs
putting back if Huragok stops.

**Huragok writes only two things into a server's `dedicated.toml`:** the voice keys while a voice toggle is on, and its
own role blocks (below).

**A server's game is saved before it's stopped or restarted** (`state save`), so with `restore_state` on it carries
on from the latest game. A restart checks the server's settings first (`dedicated check`) and leaves it running, with
an alert, if they're broken. One that can't be started again (its program isn't in its folder) is refused at once, in
those words, and `huragok server restart` exits 1. A server whose console is down (a hung one the keepalive restarts)
isn't waited for.

**A restart loop raises an alert:** 6 restarts in an hour is an alert in the window (a red count and a toast) and on
Discord, and Huragok keeps trying. Crashes count as restarts too (a server crashing every 15 minutes is a loop), a
restart you asked for never does, nor one that was called off (a countdown cancelled, or its check refusing it). The
Python version only logged it.

**Every watchdog case is a setting, with the numbers it's judged by,** as the Python version's settings.toml had them
(`watchdog.dead`, `watchdog.no_joins_minutes`, `watchdog.memory_mb` and the rest), in force at once on every server.
**The memory case is measured:** each minute, the server's program and every process it started, as Task Manager adds
them up, so `watchdog.memory_mb` with `watchdog.memory act` restarts a server that has grown past it.

**How each server keeps up, from the server itself.** On Project Reclaimer 0.10 Huragok reads its console's `health`
every 30 seconds: the frame rate and frame times show on its row, and a minute it fell behind counts for the slow cases
even when its log line for that minute didn't come. A crash of its game (the program starts it again by itself) is
said with its kind, **the players it dropped** and **what its log says of the fault** (an access violation reading
0x10, in the game's code at +0xafcfff…), and raises the window's crash banner, and **Discord's alert** too (the crash
alert's card, once each repeat window, closed when its game is back). A crash whose reason quotes the game's exception
(0.10.8 on) was read as nothing before. **This computer's free
memory** is watched once a minute: under `watchdog.min_free_mb` (1024 MB) it's said once, and again only after it has
been back over a tenth above it.

**What a server plays, shown and never changed:** its row says the team scores, a playlist's ballot, a vote under way
and the next game, and Discord's server cards say the next game, the playlist and **a team game's score** (with the
edits a card makes anyway: never an edit of its own). Huragok still never changes what a
server plays.

**Project Reclaimer's releases and held mod updates restart servers,** each with the reason players read: a
self-updating server behind a new release ("a Project Reclaimer update came out"), and a server whose mod update its
map holds up, by restarting its game alone ("a mod is updating"). Each waits for the game to end by default
(`restarts.reclaimer_update`, `restarts.mod_update`; `when_empty` instead), and a server's own goes over Huragok's.
Servers sharing a content folder are stopped for a held mod update only if they use the mod, as each server's own log
says (Project Reclaimer 0.10.12 names every map file its game opens), one at a time, and come back once it's in.

**The keepalive's limit can't be set below what a server can be judged by.** Project Reclaimer writes its status file
only about once a minute (0.10.9), so a hang is never under 150 seconds. A lower `keepalive.hang_seconds` is raised to
it, and `huragok check` says so.

**The firewall is looked at, never changed.** Huragok warns (`firewall-blocked`) when the firewall is on and no rule
lets players in to a server's program: on Windows until someone signed in answers Allow when Windows first asks (or a
rule is added), and on a Mac started at boot, where nobody is there to be asked. A server that listens on this
computer only (`bind_address = "127.0.0.1"`) is never warned about. Huragok no longer writes firewall rules.

**Only the process backend.** The docker, command and attach ways of running a server are gone. A server started some
other way is still watched, and never started a second time.

**Gone, with what a server plays** (Huragok keeps its hands off it):
- **N** (new servers), **G** (what it plays: playlists, file health, custom games, co-op games), **I** (SteamCMD and
  game files), repair, quick actions, imports, Forge layouts, content set aside, the rename tool.
- Managing Workshop mods. The servers fetch their own; Huragok only restarts a server whose mod update its map holds
  up (with the updater, below).
- Most warnings about what a server plays from Huragok's own reading of its playlists. What the server itself says
  while it plays (a game skipped, a reload refused) is still warned about, and four read-only checks came back (below,
  Warnings).

### Vergil and moderation
**Moderation is always every server's.** `[automod] across_servers` is gone: a mute, kick, ban, unban or rank reaches
every server, whoever gives it, from wherever.

**Word rules are a table, with their steps written out.** Each rule has a name, its words and a list of steps, one per
strike: `mute 1d, shadowmute 1d, kick 1h, ban`; `5: ban` starts a step at strike 5; `report` only opens a ticket. **The
ladder climbs mute, shadow mute, kick, ban:** a shadow mute is a step of its own (`shadowmute 1d`, `shadowmute perm`),
told to nobody and said nowhere in game; `!banword` and `!changebanword` take `mutes | shadow mutes | kicks | ban`
(their parts of before still read, with no shadow mutes). Every rule keeps the steps it has. Strikes
point at the rule itself, so renaming or reordering rules never loses them. A rule with strikes is retired, never
deleted. This replaces `automod.txt`'s lines. Edited in the window (the ladder shown in words as you type), with
`huragok rules`, or in game with `!banword`, `!unbanword` and `!changebanword` as before.
- **Words match whole words only,** in every alphabet.
- **Strike lines say "1 day",** not "24h".
- **A rule that can't be read is left out alone,** never the whole list, and an edit that would break one is refused
  with the rules in force kept.

**One mutes table.** A strike's mute and a mute given by hand are one list, kept through rejoins and restarts.

**A host rank, above faculty.** The most powerful rank, given or taken **only** from Huragok's window or terminal on the
host's own computer: never from a game, Discord or any other rank. Giving faculty or the host asks an extra confirm.
`huragok rank <player> host`.

**Lifting is anyone's who may use the command, whoever gave it.** Anyone who may unban lifts any ban; the same for
letting back from a kick, unmuting and giving votes back. Everything is logged, a lift with the reason given for it
as a mute or a ban is (`--reason`, a card's Reason, the words after the player in game). Nobody lifts what's on themselves.
(Since 2 November 2026 it had been the giver's rank.)

**Letting back and clearing strikes are separate.** `huragok pardon` lets someone back from a kick and leaves their
strikes; `huragok strikes <player> --clear` clears strikes and lifts what Vergil gave. Each lift in a terminal
(`unmute`, `pardon`, `unban`, `strikes --clear`, `vpn revoke`) asks first; `--yes` says yes for a script.

**A plain kick is every server's too:** the server's own kick, out 10 minutes (longer for repeat kicks), on every
server.

**Someone taken off the admin list by hand** on a server loses their rank.

**Moderation from the terminal, without a game:** `huragok players`, `ban`, `unban`, `kick`, `pardon`, `mute`,
`unmute`, `warn`, `strikes`, `rank`, `note`, `flag`, `names`, `messages add` and `event-rules`.

**Interval messages are event rules,** each interval's messages (for one server or every server) one timer rule,
"Interval messages, every N minutes", listed, changed and removed where every event rule is (the window's **Event
rules**, `huragok event-rules`, Discord); `huragok messages add` is the one shortcut, and their own list is gone.
Messages with the same interval take turns (carrying on where they were when Huragok starts again), and none goes more
often than once a minute. A message can name `{players}`, `{slots}`, `{server}`, `{map}`, `{mode}`, `{time}`, `{staff}`
or `{fps}` and have it filled in as it's said. Intervals are whole minutes (rounded up) and a week at most; `--every 90`
is 90 minutes, as a rule's `every 90` is. The Python version's messages come over as these rules; a brace in one becomes a bracket, an invisible character (one pasted from a
web page) goes, and one longer than 240 characters is split where a word ends into messages that take their turns one
after the other. One change of timing: messages of one interval, some for every server and some for one, each keep their
own turn now, rather than taking turns together on that server.

**Event rules (new):** WHEN something happens on a server (a join, a medal, a vote, a game's start or end, the frame
rate, an outage, the count, a timer…), ONLY IF every condition holds (players on, staff on, the player's rank, the day
and time…), THEN a few steps in order (say, tell the player or the staff, post to Discord, wait, shuffle, move the
player, cancel the vote). Never a kick, ban or mute. 28 templates to start from, in Huragok's own words, each switched
on or off as it's added as you picked (19 on, 9 off), the pickers saying which. Edited in three places that change the
same rules: the window (**Moderation** → **Event rules**), `huragok event-rules`, and Discord's `/huragok setup` →
**Event rules** for faculty. Each can **try** a rule on a server (what each step would say or do, nothing sent) and then
**send it once** as a test run. A rule's Discord post goes to any channel the bot can post in, picked from a list. Each
run is kept 30 days. **Uneven teams** (`teams_uneven 2`: the biggest team 2 or more ahead of the smallest) is a
condition, so the `shuffle-team-games` template shuffles only lopsided teams; a rule reading it always starts switched
off, for you to set its gap and turn it on.

**In-game commands gone:** `!map`, `!mode`, `!load`, `!nextmap`, `!endgame`, `!endround`, `!teamcount`,
`!startvote`, `!maxping`, `!servername` and `!reload` (they changed what a server plays), and `!banall` (a ban on any
server's own list is taken in by itself). **Kept:** `!say`, `!passvote`, `!cancelvote`, `!respawn`, `!novote`, the
voice toggles, probationary moderators' requests (a probationary moderator's acting command is a request whatever
rank you give it, as long as they may use it), and every list command. In game an address's ban is "an address (@3)",
lifted by `!unban @3` (never typed in chat): the address itself only in the window and on Discord. `!strike <player>
name` takes `!banname`'s rank (admin), and a strike that bans takes `!ban`'s.

**New in game:** `!shuffle` (the teams dealt again, at random, in even sizes) and `!team` (a player moved to a team),
moderators and up; `!savegame`, `!cancelrestart` (`!restartserver off` does the same) and `!sayall`, admins and up;
and `!source`, for everyone. All six are slash commands in Discord too; teams are dealt and moved from the terminal and the window as well. **A command
you haven't given a rank yet is faculty only**, so nobody gets it by accident.

**New for staff, faculty only until you give them lower, from Discord, the window and the terminal (never typed in
game: what they name would be read by everyone there):** `!vpnallow` and `!vpnrevoke` (a player, an address or a range
let through the VPN block on every server, or taken back) and `!checkip` (why an address can or can't join: which VPN
list it's on, on each server; said only to whoever asks). A server whose VPN block refuses everyone (no list loaded,
`fail_closed` on) is warned about, and so are VPN lists that fail or go stale.

**Mutes silence voice, text or both, and can be shadow mutes** (the player isn't told: what they say looks sent, and
nobody else hears it). In game `!mute <player> <time> <why>` is one plain command, and **`!shadowmute <player> <time>
<why>` is its own** (moderators and up); voice or text only is picked in a form: the window, `huragok mute --kind
voice`, Discord's `/mute` and `/shadowmute`, and a ticket card's Mute. On Discord, as in game, a shadow mute is
`/shadowmute` (a ticket card's Mute also asks whether they're told). **Mutes stack:** a mute
given while one is on adds its time to it, and none is refused for being shorter or lighter; a lighter mute an admin
gives on the server itself has the whole put back there at once. An unmute reaches every server, so one a player left
never keeps them muted. Lifting a shadow mute is never said in a server's Discord feed, as the mute wasn't. **Finding a player** takes `team:`, `tag:`, `server:` and `id:`, and finds a name a typo or two away (only ever
offered, never acted on): in the window, in game, and in Discord's list of players as a name is typed, where a near
name comes last, marked.

**Findings: Vergil notices things for staff to look at** (calls for staff and accusations read from chat by a
sentence's shape, repeated or back-and-forth kick votes, kill bursts and unusual kill rates, the server's anti-cheat),
each kept with the chat around it (up to 20 lines either side, within 2 minutes): on the window's **Moderation** page,
with an alert on its tab, and posted to Discord's staff channel with the new findings feed. A finding posted is kept
for good; one never posted goes after chat's 30 days. Kills aren't counted in Infection- or SWAT-style games. **Acting
on findings is off for each kind until you pick a word rule for it** (only kick votes, kill bursts and rates and the
anti-cheat may act; calls and accusations never do): its strike is Vergil's own, on the ladder and the ledger.
`/clearfindings` (faculty) marks them seen from Discord, and so does closing a finding's ticket there; the window's
**Seen** does from there (and closes the ticket).

**Team balance: Vergil keeps a server's teams even, off for each server until you turn it on** (the Servers page, or
`huragok server set <server> team_balance on`). When the biggest team has 2 more players than the smallest for a
minute, it moves one player at a time to the smallest: a dead player first, else the newest; never a server's own
admin, anyone of the rank `balance.keep_rank` or above (admin unless you change it), anyone on the keep list
(`balance.keep`, **Never moved by team balance** on a player's card in the window, or **`!keepteam <player>`** in game
and `/keepteam` on Discord, faculty only until you lower it, which puts them on or takes them off and says which) or a
player the bot's Sides keep on their side; nobody twice in 5 minutes. Each move
is on the ledger, and the player is told why. It stays out of a server whose own `round_balance` (Project Reclaimer
0.10.12's `[teams]`) evens its teams (with both on, that server has a warning: one is enough), and out of the lobby
where the server deals its own teams before each game.
**`!balance` runs it once** on a server (`/balance`, **Balance teams once**, `huragok balance`; moderators and up),
at once on a gap of 2 (no minute's wait: whoever asks has judged it): not Project Reclaimer's own balance, which deals
everyone again by skill.

**Who may use each command** is each command's own rank, never shared with another: `huragok commands`, or the
window's **Moderation** page, or `/huragok setup` → **Commands** in Discord. The Python version's come over; faculty
may change one set at or below their own rank, and only the host switches a command off. **Discord's own commands join
the same table:** `/note`, `/flag`, `/case`,
`/ticket`, a ticket's close (`/ticket-close`) and each of `/server`'s buttons (`/server-start`, `/server-stop`,
`/server-restart`, `/server-calloff`, `/server-updates`) have a rank each, in place of `[commands] power_rank` and
`[tickets] close_rank`, which come over as those ranks.

**The console relay for moderators elsewhere is gone** (the WebSocket and Source RCON listener). The window, the
commands and Discord cover remote moderation.

### Project Reclaimer's roles
**Huragok's ranks are each server's roles** (Project Reclaimer 0.10.10 and newer). Members wear VIP, probationary
moderators **Prospect** (a role of Huragok's, between VIP and Mod), moderators Mod, admins are on the admin list,
faculty wear **Faculty** (a role of Huragok's, above Admin, with everything admins can do), and the host wears Host.
- **Huragok writes its two role blocks,** `[roles.faculty]` and `[roles.prospect]`, at the end of a server's
  `dedicated.toml`, only once someone holds that rank. Each is marked; delete the mark and the block is yours. The rest
  of the file, its line endings too, stays as you wrote it.
- **A role changed on a server by hand** is taken in as the matching rank on every server, except faculty and host,
  which are given only in Huragok.
- **Roles replace the vote-kick immune list.** A server without roles (older than 0.10.10) keeps the admin and immune
  lists and is warned: `roles-missing`.

### Discord
**The bot only.** Webhook mode, per-feed webhooks and copies to a partner's Discord (`[feeds] also`) are gone. Each
post shows which part speaks for it in its author line, with the part's face and colour, in place of three webhooks
under three names.

**The bot's settings are in the database.** `discord.toml` is gone. The token goes in through the window's Discord
page or `huragok discord token` (pasted on the next line, not shown as it's pasted, never on the command line, never
shown again). **As soon as
it's kept, Huragok gives the invite link,** asking for exactly the permissions the features you switched on need
(**Copy the invite link** on the Discord page; printed in the terminal): no more building one on the Developer
Portal. `/huragok setup`'s panels stay and edit the same settings as the window, so there are two editors over one
store.

**Each server's own feed channel replaces the typed console.** A read-only channel that shows one server as if you
were in it: chat, joins and leaves, games, votes, what staff do. Typing there does nothing. Its lines, and a log
channel's, show no previews of the links in them (a player's link is never a picture under the bot's name). **No
server has one until you pick its channel** (`huragok discord feed`, the window, or `/huragok setup` → **Server feeds**).

**A game's post carries its files.** Each Carnage Report carries the game's kill feed as a file (the **Kill feed**
button is gone), **each kill with the medals it earned beside it** (worked out as the kills happen, by player ID, as
the game awards them: multi-kills, sprees up to 40 in a row, Killjoy and ten kill medals for how a kill was made, each
checked against real games' reports; no medal for a betrayal, as the game has none; never lines of their own), and
the game's theater film when the server records films, so anyone can download and watch it. A file too big for your
Discord is named and left out. Huragok then keeps a game's kill feed only 2 days, since Discord
holds it.

**Contact staff keeps transcripts while the Message Content intent is granted,** and says so on the window's Discord
page, in `/huragok check` and in the log while it isn't. A Contact thread deleted by hand closes its ticket, so its
member can open another at once.

**The Python bot's tickets come over closed,** with a line saying why, and nothing is posted about them.

**`/unlink` gives back the rank a faculty link took only while that link's faculty still stands.** Any change to their
rank since (a demotion, faculty given again, the host rank, an import) is yours, and `/unlink` leaves it.

**The bot's keyword calls are retired** (`[feed.calls] words`: a call for staff on a word said anywhere in a line).
Vergil's findings read calls for staff from chat by a sentence's shape and post them with the findings feed, so with
both one line made two tickets. Words you had set are taken out as you move over, and the log says so once.

**The bot never pings everyone.** A message pings the roles it names; `@everyone` or `@here` set as its ping pings
nobody, and `/huragok check` and the setup panel's **Messages** and **Who gets told** say so.

**Every request to Discord goes through one outbox,** with its pacing and its guard against refusals. A request
Discord didn't answer holds only its own channel while it's tried again: the Python version paused everything, so one
slow channel (or a game's film uploading) made every slash command and button in the next minutes fail. Alert repeat
windows and cooldowns are kept in the database, so a restart never posts alerts again.

### Stats
**Every game's raw report is kept for good,** compressed, as the record of every game played (but one the stats
service turned down as not the server's). The stats are worked out from the reports once, and can be rebuilt from
them. The Python version kept raw reports only 30 days (in
temp-discord, which is gone).

**Rounds played are kept too:** each server's rounds, seen from start to end, with the map, the mode and how many were
on. Counts only: no names, IDs or addresses. A server's last 7 days show on its row on the Servers page, opened: each
map and mode with its rounds, how many were on at most and how long a round ran.

### Project Reclaimer 0.10.13 to 0.10.15
**Checked against 0.10.15** (23 December 2026, a hidden test server; 0.10.13 and 0.10.14 are
covered by it). Every reader of the servers' files, logs and console was checked again: on 0.10.13 to 0.10.15 a
server's row no longer says its console, logs, status.json, dedicated.toml, playlist or warning checks are unverified,
only `unverified: game report` (no game report could be made on a test server). What changed and is read now: the
console's `kill` names the weapon (a mod's own weapon is named by it in the Carnage Report's kill feed); the new
`dedicated.toml` keys (`[logs]`, `flashlight`, `vote_choices`, `vote_veto`, the stats outbox and the rest) aren't
taken for misspellings; older logs compressed beside `server.log` are left alone; and a playlist voted on with a
ballot of two isn't warned about as too short. The films a server records are guarded too, and a film whose name comes
back (the same map and mode once the oldest films go) is posted with its own game. A game the console picked with
`load` shows as the next game on the row, on 0.10.12 too.

### Warnings
**A catalogue of warnings, each with what to do,** shown on the Servers page, by `huragok check` (which exits with 1
when something is wrong, with `--json` too) and on Discord when the warning says so. A warning raised is kept through a restart and
cleared when its problem goes. **Dismiss** hides one until what it's about changes: for a server's `dedicated.toml`,
your changes, never Huragok's own voice toggles or role blocks (the Python Huragok's ended at any write). New:
`program-missing` and `firewall-blocked`, and four read from what a server plays (never changing it):
`playlist-wont-load`, `playlist-few-games`, `flood-map-missing` and `character-mod-missing`.

### Moving over from Python
**`huragok takeover`** takes over from the Python Huragok on the same computer, with your yes, and the servers keep
running throughout. It checks the Python Huragok's exporter writes this database, marks its folder so nothing starts it
there again, has it close (servers running), takes one last export as its database (setting aside any it had), uses the
servers folder where it is, picks up the running servers by process and start time, and turns off the Python
Huragok's start-at-login item, kept to put back. Each step is kept in a journal: a takeover killed half way is
finished by running it again, or undone. `--check` shows what it would do, and how the Python Huragok runs its
servers and updates itself (turn its `beta` off first: its settings come over as they are); `--undo` gives the servers
back and starts
the Python Huragok. The Python folder is left as it was, apart from its marker. A Rust database with data of its own
is merged or set aside, as you choose (one installing made just before, holding nothing, is simply replaced); merging
into one with Discord tickets of its own brings the Python bot's Discord records only after a second yes.

**The Python Huragok's activity log comes over too,** marked as the Python version's in Huragok's history, so trends
span the switch: as far back as the history keeps lines (everyday ones 30 days, warnings and errors a year), secrets and
players' addresses taken out. Its raw event log, if `[eventlog]` was ever on, is said and stays where it is.

**The window's first start offers the takeover** when it finds a Python Huragok on this computer, saying what it found
and what it would do; nothing happens without your yes, and its steps show as they go. A window opened on a takeover
stopped half way offers to finish it or undo it.

**Or take over in the Python Huragok's own folder.** Pointed at it (the first start's portable folder, or `huragok
install --portable --folder <its folder>`), Huragok offers to take it over there: a portable Huragok made in that folder,
its servers used where they are (the live ones keep running and never move), the takeover run from there with all its
safety, and as its last step the Python files archived in the folder (`python-archive-<date>`) for you to delete by
hand (its `logs` and `records` once the servers it started have started again: Clean up offers them then).
`huragok takeover --undo` moves them all back first.

### Not in 0.8.0 (yet)
These were in the Python version and aren't in this build:
- **Typing console commands from the window** (A's console), and `start.cmd rcon`. A server's console is shown, read
  only, in the log panel. In game, admins have `!say`; in a terminal, `huragok say`.
- **A server's own ban and admin lists** in the window (B). Huragok's own list of what's in force is on the
  Moderation page.
- **Keeping a Mac awake** while Huragok runs.
- **`!health`**, the watchdog's summary in game.
- **Discord's typed console** (replaced by each server's feed channel), and webhooks.
