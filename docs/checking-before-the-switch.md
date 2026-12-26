# Checking a computer before the switch

Before a computer that runs the Python Huragok moves over to this one, check it: run the new Huragok's self-test and
its look at the takeover there, beside the Python Huragok, which keeps running, then send one report back. Nothing
of the Python Huragok or its servers changes, and nothing is installed. It takes a few minutes.

## What you need

- The computer, with the Python Huragok running on it as it always does.
- This Huragok's file for that computer, from the **Releases** page ([Getting it](guide.md#getting-it)): the `.exe`
  on Windows, the `.zip` on a Mac.

## On Windows

1. **Make a new folder for the check,** for example `C:\huragok-check`. Not inside the Python Huragok's folder, and
   not inside its servers folder.
2. **Put the downloaded file in it** and rename it `huragok.exe`.
3. **Open PowerShell in that folder** (in File Explorer: **File** → **Open Windows PowerShell**, or type `powershell`
   in the address bar) and run these, one at a time:

   ```
   mkdir check-servers
   .\huragok.exe --data "$PWD\check-data" --servers "$PWD\check-servers" selftest
   .\huragok.exe --data "$PWD\check-data" takeover --check
   .\huragok.exe --data "$PWD\check-data" report -o "$PWD\huragok-check-report.txt"
   .\huragok.exe --data "$PWD\check-data" stop
   ```

4. **Send `huragok-check-report.txt`** from that folder to whoever is helping.
5. **Delete the folder** when they say so. Nothing else was made anywhere.

## On a Mac

Everything is typed in **Terminal** (press **Cmd + Space**, type `Terminal`, press **Return**). Copy one line, paste it
into Terminal (**Cmd + V**), press **Return**, and wait for the `%` prompt to come back before the next. Keep the same
Terminal window open from the first line to the last.

1. **Get this Huragok into a new folder for the check,** `huragok-check` in your home folder (not inside the Python
   Huragok's folder). The first line is the version you were sent: if it isn't `0.8.0`, change it there.

   ```
   v=0.8.0
   mkdir -p ~/huragok-check && cd ~/huragok-check
   curl -fLO "https://github.com/LittleGroove/Project-Reclaimer-Huragok/releases/download/rust-v$v/huragok-$v-macos-arm64.zip"
   ditto -x -k "huragok-$v-macos-arm64.zip" .
   ```

   The folder now holds `Huragok.app`. `curl` downloads it as it is, so macOS runs it without asking.

   **Downloaded in a browser instead?** Run the first two lines, move the `.zip` into `huragok-check` (in Finder,
   **Go** → **Home**), run the `ditto` line, then this one. A browser marks what it downloads, and macOS won't run the
   app until the mark is taken off ([Getting it](guide.md#getting-it) says why). If Safari unzipped it by itself, move
   `Huragok.app` into `huragok-check` instead of the `.zip`, and skip the `ditto` line.

   ```
   xattr -dr com.apple.quarantine Huragok.app
   ```

2. **Run the check,** one line at a time:

   ```
   cd ~/huragok-check
   mkdir -p check-servers
   ./Huragok.app/Contents/MacOS/huragok --data "$PWD/check-data" --servers "$PWD/check-servers" selftest
   ./Huragok.app/Contents/MacOS/huragok --data "$PWD/check-data" takeover --check
   ./Huragok.app/Contents/MacOS/huragok --data "$PWD/check-data" report -o "$PWD/huragok-check-report.txt"
   ./Huragok.app/Contents/MacOS/huragok --data "$PWD/check-data" stop
   ```

   **A Mac that sleeps drops every server.** The Python Huragok kept the Mac awake while it ran, and so does this one
   from 0.8.1 (0.8.0 doesn't: with 0.8.0, set the Mac not to sleep before the switch, in System Settings › Energy:
   prevent automatic sleeping when the display is off). The self-test says whether the Huragok it started keeps the Mac
   awake, and the report (its **This Mac** section) says that and what the Mac's own settings are.

3. **Send `huragok-check-report.txt`** from that folder to whoever is helping (`open ~/huragok-check` shows the folder
   in Finder).
4. **Delete the folder** when they say so (`rm -rf ~/huragok-check`). Nothing else was made anywhere.

Every line above is run as written on GitHub's own Mac each time this Huragok changes, with a Python Huragok running
beside it, the download as `curl` leaves it and as a browser leaves it (`.github/workflows/mac-rehearsal.yml`).

## What each step does

- **`selftest`** checks that this Huragok can run on the computer: the program, a data folder and a database, who it
  runs as, starting by itself (it only looks), the firewall (it only looks), listening, and the local connection,
  for which it starts this Huragok in the background (on a Mac, whether that one keeps the Mac awake). Everything it makes is in `check-data` and `check-servers`,
  the folders named on the line: the servers folder there is empty, so no server is started, stopped or read. It
  never runs as a second Huragok on the Python Huragok's servers: started on those, it refuses and says why. On a Mac,
  its line about the program also says whether macOS runs the app from a read-only copy of its own, whether it still
  carries the quarantine of your browser's download, and whether its signature's seal holds (macOS's own `codesign`
  checks it): with the quarantine taken off by the first line above, it should say only that the seal holds.
- **`takeover --check`** finds the Python Huragok that's running here and says what taking over from it would do,
  step by step, and whether anything stands in the way (an older Python Huragok with no exporter for this one, for
  example). It only reads: the Python Huragok's version, settings, records and start-at-login item, and which of its
  servers are running. Nothing is written, closed or exported. If it says you'd be asked about this Huragok's own
  database, that's the check's own, in `check-data`: nothing to answer now. It also says how the Python Huragok runs
  its servers and how it updates itself (`beta` and `auto_update` in its `[updates]`): **with `beta` on, turn it off
  before the switch**, or the Rust Huragok takes its betas too, as its settings come over as they are.
- **`report`** writes one text file: the versions, the self-test just run, what `takeover --check` says, the startup
  log and the events, and on a Mac whether it's kept awake and its own settings, read only: its macOS version, whether
  it sleeps when idle and starts again after a power cut, and Rosetta 2. **Never a secret, never a player's address,
  never the computer's name or the account's**: each is taken out wherever it shows, and the computer's and account's
  names, and the profile folder, read as `%COMPUTERNAME%`, `%USERNAME%` and `%USERPROFILE%` (`$HOSTNAME`, `$USER` and
  `$HOME` on a Mac, `$HOSTNAME` for each of the Mac's own names too).
- **`stop`** stops the Huragok the self-test started. The Python Huragok and its servers aren't touched.

The self-test says **WARN** where something is worth a look and **FAIL** where something doesn't work; on this check,
**the program** is neither installed nor portable, **starting by itself** is off and the servers folder has no servers
yet, as they should be. The report is what's needed either way: send it even if a step failed.

## Don't

- **Don't run `huragok takeover` without `--check`,** or `huragok install`: that's the switch itself, for later.
- **Don't name the Python Huragok's servers folder** with `--servers`: this check never needs it.
- **Don't open the window** (double-clicking the program): it offers to install. Everything here is typed.
