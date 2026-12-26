#!/usr/bin/env bash
# The Mac's switch from the Python Huragok to this one, rehearsed on GitHub's Mac (.github/workflows/mac-rehearsal.yml)
# before a Mac host makes it, a part at a time, each part a step of its own:
#
#   bash .github/scripts/mac-rehearsal.sh python | check-kit | takeover | undo | again | put-away
#
#   python     the Python Huragok as a Mac host has it: its release's files in ~/huragok, set up by its own start.sh,
#              two servers (the stand-in as their program), three ranks, a ban and a mute in its records, its
#              LaunchAgent written by its own code and loaded by launchd (as at a sign-in), running its servers
#   check-kit  docs/checking-before-the-switch.md's Mac lines, exactly as they're written, beside it: the download as
#              a browser leaves it (quarantined) and as curl does, then the check
#   takeover   docs/guide.md's switch: `huragok install` answered as a host answers it, `takeover --check`, then
#              `takeover`, everything checked; then starting at login, and the next sign-in as launchd makes it
#   undo       `huragok takeover --undo`: the Python Huragok back under its own LaunchAgent, the same servers
#   again      the takeover again, then starting at boot (sudo asking in the terminal, as in Terminal), and the next
#              boot as launchd makes it
#   put-away   everything this rehearsal started, stopped
#
# Each part stops at its first failing check with one line, `FAIL <check>: expected ...; found ...` (also a GitHub
# error annotation), followed by the logs that say why. Every output, log and report is kept in $REHEARSAL_OUT/<part>/,
# which the workflow uploads whatever happens. Everything here is the runner's own made-up world: made-up players, a
# made-up bot token, servers that are the stand-in, on 127.0.0.1's ports 46411 and 46412. Never a secret.
#
# The environment (the workflow sets each one; the defaults suit a run in a worktree):
#   REHEARSAL_OUT             where everything is kept (target/mac-rehearsal)
#   REHEARSAL_DIST            the release files `cargo xtask package` made (dist)
#   REHEARSAL_STAND_IN        the stand-in server program (target/debug/huragok-stand-in)
#   REHEARSAL_PYTHON_SRC      the Python Huragok's source at its release (python-src: the tag's checkout)
#   REHEARSAL_PYTHON_VERSION  the version that source must be (0.7.2)
#   REHEARSAL_PY              a Python 3 for this script's own reading of JSON and SQLite (python3)
#   REHEARSAL_MODE            real: GitHub's Mac, for real (launchd, the real install, sudo); sandbox: Linux (WSL,
#                             for checking this script), HOME a folder of its own, the system's tools written down,
#                             the program a build with the stand-in (REHEARSAL_SANDBOX, REHEARSAL_PROGRAM)
#
# Written for macOS's own bash 3.2 and BSD tools as much as Linux's: no arrays of names, no `sed -i`, no `timeout`.

set -u -o pipefail
umask 022

part=${1:-}
scripts=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$scripts/../.." && pwd)
mode=${REHEARSAL_MODE:-real}
out=${REHEARSAL_OUT:-$repo/target/mac-rehearsal}
dist=${REHEARSAL_DIST:-$repo/dist}
stand_in=${REHEARSAL_STAND_IN:-$repo/target/debug/huragok-stand-in}
python_src=${REHEARSAL_PYTHON_SRC:-$repo/python-src}
python_version=${REHEARSAL_PYTHON_VERSION:-0.7.2}
rp=${REHEARSAL_PY:-python3}
doc=$repo/docs/checking-before-the-switch.md

case $part in
    python | check-kit | takeover | undo | again | put-away) ;;
    *)
        echo "bash .github/scripts/mac-rehearsal.sh python | check-kit | takeover | undo | again | put-away" >&2
        exit 2
        ;;
esac
mkdir -p "$out/$part" "$out/state"
out=$(CDPATH= cd -- "$out" && pwd)
dir=$out/$part
state=$out/state
log=$dir/rehearsal.log

# ---- The sandbox (Linux, for checking this script): a HOME of its own, the system's tools written down ------------

if [ "$mode" = sandbox ]; then
    sandbox=${REHEARSAL_SANDBOX:?REHEARSAL_SANDBOX: a folder of its own for the sandbox}
    mkdir -p "$sandbox/home" "$sandbox/bin"
    export HOME=$sandbox/home
    unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS
    # The Python Huragok's own code runs systemctl; never the real one here
    for tool in systemctl loginctl; do
        printf '#!/bin/sh\necho "%s $*" >> "%s/python-tools.txt"\n' "$tool" "$sandbox" > "$sandbox/bin/$tool"
        chmod +x "$sandbox/bin/$tool"
    done
    # A Mac's ditto and xattr, as far as the guide's lines need them
    cat > "$sandbox/bin/ditto" <<'SH'
#!/bin/sh
# ditto -x -k <zip> <folder>: unzipped, each file's Unix mode kept (as ditto keeps it)
[ "$1" = -x ] && [ "$2" = -k ] || { echo "sandbox ditto: only -x -k" >&2; exit 1; }
exec "${REHEARSAL_PY:-python3}" -I -c '
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    for info in z.infolist():
        path = z.extract(info, sys.argv[2])
        mode = info.external_attr >> 16
        if mode:
            os.chmod(path, mode & 0o7777)
' "$3" "$4"
SH
    printf '#!/bin/sh\necho "xattr $*" >> "%s/xattr.txt"\ncase "$1" in -p) exit 1 ;; esac\nexit 0\n' "$sandbox" > "$sandbox/bin/xattr"
    chmod +x "$sandbox/bin/ditto" "$sandbox/bin/xattr"
    export PATH=$sandbox/bin:$PATH
    # The Rust Huragok's tools written down too (a build with the stand-in reads this), and the Python Huragok started
    # apart, never through its (written-down) unit
    export HURAGOK_TEST_SYSTEM_TOOLS=$sandbox/system-tools.txt HURAGOK_PYTHON_HEADLESS=1
fi

# ---- Places -----------------------------------------------------------------------------------------------------

system=$(uname -s)
label=io.github.littlegroove.huragok
uid=$(id -u)
pyhome=$HOME/huragok
check=$HOME/huragok-check
download=$HOME/huragok-download
password=rehearsal-rcon-secret-4711
first="Mac Slayer"
second="Mac Infection"
first_port=46411
second_port=46412
if [ "$system" = Darwin ]; then
    rust_program=$HOME/Applications/Huragok.app/Contents/MacOS/huragok
    rust_data="$HOME/Library/Application Support/Huragok"
    python_item=$HOME/Library/LaunchAgents/$label.plist
    daemon=/Library/LaunchDaemons/$label.plist
else
    rust_program=$HOME/.local/bin/huragok
    rust_data=$HOME/.local/share/huragok
    python_item=$HOME/.config/systemd/user/huragok.service
    daemon=
fi

# ---- Saying what happens ----------------------------------------------------------------------------------------

say() { printf '%s\n' "$*" | tee -a "$log"; }
group() { [ -n "${GITHUB_ACTIONS:-}" ] && echo "::group::$1" || echo "---- $1"; }
endgroup() { [ -n "${GITHUB_ACTIONS:-}" ] && echo "::endgroup::" || true; }

pass() {
    say "PASS $*"
    printf 'PASS [%s] %s\n' "$part" "$*" >> "$out/summary.txt"
}

# One property of a GitHub annotation (its title): %, :, comma and line ends written as GitHub reads them
escaped() { printf '%s' "$1" | sed -e 's/%/%25/g' -e 's/:/%3A/g' -e 's/,/%2C/g' | tr '\n' ' '; }

# The first failing check: one line, then the logs that say why, then the part ends
fail() {
    local what=$1 expected=$2 found
    found=$(printf '%s' "$3" | tr '\n' ' ' | cut -c1-500)
    say "FAIL $what: expected $expected; found $found"
    printf 'FAIL [%s] %s: expected %s; found %s\n' "$part" "$what" "$expected" "$found" >> "$out/summary.txt"
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        printf '::error title=%s::%s\n' "$(escaped "Mac rehearsal ($part): $what")" \
            "$(printf 'expected %s; found %s' "$expected" "$found" | sed 's/%/%25/g')"
    fi
    why
    exit 1
}

# A note the run's summary page shows (GitHub), and the log
notice() {
    say "NOTE $*"
    printf 'NOTE [%s] %s\n' "$part" "$*" >> "$out/summary.txt"
    [ -n "${GITHUB_ACTIONS:-}" ] && printf '::notice title=%s::%s\n' "$(escaped "Mac rehearsal ($part)")" "$(printf '%s' "$*" | sed 's/%/%25/g')"
    true
}

shown() {
    local word line=
    for word in "$@"; do
        case $word in
            *[[:space:]\"\'\$]* | '') line="$line '$word'" ;;
            *) line="$line $word" ;;
        esac
    done
    printf '%s' "${line# }"
}

show() {
    group "$1"
    sed 's/^/    /' "$2"
    endgroup
}

# The tail of every log that could say why, folded, on a failure
why() {
    group "what the logs say (the last lines of each)"
    local file
    for file in "$pyhome/logs/start.log" "$pyhome/logs/huragok.log" "$rust_data/startup.log" "$check/check-data/startup.log"; do
        [ -f "$file" ] || continue
        echo "== $file"
        tail -n 40 "$file" | sed 's/^/    /'
    done
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        echo "== launchd's session for this account (launchctl managername): $(launchctl managername 2>&1)"
        echo "== launchctl print gui/$uid/$label"
        launchctl print "gui/$uid/$label" 2>&1 | head -n 40 | sed 's/^/    /'
        echo "== launchctl print system/$label"
        launchctl print "system/$label" 2>&1 | head -n 25 | sed 's/^/    /'
    fi
    echo "== this rehearsal's processes"
    ps -axww -o pid=,ppid=,user=,lstart=,command= 2>/dev/null | grep -E 'huragok|stand-in|project-reclaimer|start\.sh' | grep -v grep | sed 's/^/    /'
    endgroup
}

# run <name> <seconds> <command...>: its output kept in <name>.out and shown, its exit code in $rc
run() {
    local name=$1 limit=$2
    shift 2
    say "\$ $(shown "$@")"
    rc=0
    perl -e '$s = shift @ARGV; alarm $s; exec { $ARGV[0] } @ARGV or die "couldn'"'"'t run $ARGV[0]: $!\n"' "$limit" "$@" \
        < /dev/null > "$dir/$name.out" 2>&1 || rc=$?
    if [ "$rc" = 142 ]; then echo "(rehearsal: still running after $limit s: ended)" >> "$dir/$name.out"; fi
    cat "$dir/$name.out" >> "$log"
    show "$name: exit $rc" "$dir/$name.out"
}

# typed <name> <seconds> <answers> <command...>: run as a host runs it in Terminal (a terminal of its own, so it asks
# and sudo asks there), `answers` typed as it starts (\n for Return); output in <name>.out, the exit code in $rc
typed() {
    local name=$1 limit=$2 answers=$3
    shift 3
    say "\$ $(shown "$@")   (in a terminal of its own; typed: $(printf '%s' "${answers:-nothing}" | sed 's/\\n/ Return /g'))"
    rc=0
    "$rp" -I "$scripts/rehearsal_terminal.py" "$limit" "$answers" "$@" < /dev/null > "$dir/$name.out" 2>&1 || rc=$?
    cat "$dir/$name.out" >> "$log"
    show "$name: exit $rc" "$dir/$name.out"
}

# expect_rc <name> <wanted>: the command just run ended with that exit code
expect_rc() {
    [ "$rc" = "$2" ] || fail "$1" "exit code $2" "exit code $rc: $(tail -n 6 "$dir/$1.out" 2>/dev/null)"
}

# has <name> <text>: the command's output says it (the text as it is, never a pattern)
has() {
    grep -qF -- "$2" "$dir/$1.out" || fail "$1 says \"$2\"" "it in the output" "$(tail -n 8 "$dir/$1.out")"
}

hasnt() {
    if grep -qF -- "$2" "$dir/$1.out"; then fail "$1 never says \"$2\"" "nothing of it" "$(grep -F -- "$2" "$dir/$1.out" | head -n 3)"; fi
}

# wait_for <seconds> <what> <command...>: until the command succeeds; the exit code is whether it did
wait_for() {
    local limit=$1 what=$2 waited=0
    shift 2
    while ! "$@" > /dev/null 2>&1; do
        if [ "$waited" -ge "$limit" ]; then
            say "  ... waited $limit s for $what"
            return 1
        fi
        sleep 2
        waited=$((waited + 2))
    done
    say "  ... $what (after ${waited} s)"
}

sh_quote() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }

# ---- Processes ----------------------------------------------------------------------------------------------------

alive() { kill -0 "$1" 2> /dev/null; }
# A process's start: the same number and the same start is the same process. macOS: as ps says it. Linux: the kernel's
# own count since boot (/proc/<pid>/stat), as ps's clock time moves with the clock (WSL's does by seconds)
began() {
    if [ -r "/proc/$1/stat" ]; then
        sed 's/.*) //' "/proc/$1/stat" 2> /dev/null | awk '{ print "boot+" $20 }'
    else
        ps -o lstart= -p "$1" 2> /dev/null | sed 's/^ *//'
    fi
}

# The Python Huragok's lock's process when it runs (records/huragok.pid, as the takeover reads it), else nothing
python_pid() {
    "$rp" -I - "$pyhome/records/huragok.pid" << 'PY'
import json, os, sys
try:
    pid = int(json.load(open(sys.argv[1], encoding="utf-8"))["pid"])
    os.kill(pid, 0)
except Exception:
    sys.exit(1)
print(pid)
PY
}
python_runs() { python_pid > /dev/null; }
# Any Python Huragok's own process (its start loop or Huragok itself)
python_processes() { ps -axww -o pid=,command= | grep -E -- '-m huragok( -c [^ ]+)? (start|run)' | grep -v grep || true; }
python_gone() { [ -z "$(python_processes)" ] && ! python_runs; }

# The servers the Python Huragok's own record names: `<name>|<pid>` a line (records/running-servers.json)
python_record() {
    "$rp" -I - "$pyhome/records/running-servers.json" << 'PY'
import json, sys
try:
    record = json.load(open(sys.argv[1], encoding="utf-8"))
except Exception:
    sys.exit(1)
for name in sorted(record):
    print(f"{name}|{int(record[name]['pid'])}")
PY
}

# Both servers in the Python Huragok's record, each running
python_has_servers() {
    local record
    record=$(python_record) || return 1
    printf '%s\n' "$record" | grep -q "^$first|" && printf '%s\n' "$record" | grep -q "^$second|" || return 1
    printf '%s\n' "$record" | while IFS='|' read -r name pid; do alive "$pid" || exit 1; done
}

# The Python Huragok runs again (its lock held by a running process) with both servers
python_back() { python_runs && python_has_servers; }

# The Rust Huragok's servers, from `huragok status --json`: `<name>|<pid or ->|<phase>` a line
rust_rows() {
    "$1" status --json 2> /dev/null | "$rp" -I -c '
import json, sys
reply = json.loads(sys.stdin.read())
for row in reply["status"]["rows"]:
    print("%s|%s|%s" % (row["name"], row.get("pid") or "-", row.get("phase", "")))
'
}

# The Rust Huragok's own process, as it says it (`huragok status --json`)
rust_pid() {
    "$1" status --json 2> /dev/null | "$rp" -I -c 'import json, sys; print(int(json.loads(sys.stdin.read())["status"]["pid"]))'
}
rust_stopped() { ! "$rust_program" status > /dev/null 2>&1; }

# The Rust Huragok answers and runs both servers
rust_has_servers() {
    local rows
    rows=$(rust_rows "$1") || return 1
    printf '%s\n' "$rows" | grep -q "^$first|[0-9]" && printf '%s\n' "$rows" | grep -q "^$second|[0-9]"
}

# Records the servers as they run now (each one's process and start), to hold every later look to them
keep_servers() {
    : > "$state/servers.txt"
    python_record | while IFS='|' read -r name pid; do
        printf '%s|%s|%s\n' "$name" "$pid" "$(began "$pid")" >> "$state/servers.txt"
    done
    [ -s "$state/servers.txt" ] || fail "the servers' record" "both servers in the Python Huragok's record" "none"
}

# Every server still the same process as kept: none restarted, none lost
same_servers() {
    local what=$1 name pid start
    while IFS='|' read -r name pid start; do
        alive "$pid" || fail "$what: $name still runs" "its process $pid running" "it has gone"
        [ "$(began "$pid")" = "$start" ] || fail "$what: $name is the same process" "process $pid started $start" "started $(began "$pid")"
    done < "$state/servers.txt"
    pass "$what: both servers still run, each the same process as before ($(cut -d'|' -f1,2 "$state/servers.txt" | tr '\n' ' '))"
}

# The Rust Huragok runs each server from the process kept (picked up, never restarted)
rust_picked_up() {
    local what=$1 rows name pid start
    rows=$(rust_rows "$rust_program") || fail "$what: huragok status --json" "an answer" "none (is it running?)"
    printf '%s\n' "$rows" > "$dir/status-rows.txt"
    while IFS='|' read -r name pid start; do
        printf '%s\n' "$rows" | grep -qF "$name|$pid|" || fail "$what: the Rust Huragok runs $name as process $pid" \
            "a row \"$name|$pid|...\"" "$(printf '%s' "$rows" | tr '\n' ' ')"
    done < "$state/servers.txt"
    pass "$what: the Rust Huragok has both servers, each the process the Python Huragok started ($(printf '%s' "$rows" | tr '\n' ' '))"
}

# ---- The made-up world's secrets and names: never in anything said or kept ----------------------------------------

# The made-up bot token, from the one place it's made (joined from parts there, never kept in a file here)
token() { "$rp" -I -B -c 'import sys; sys.path.insert(0, sys.argv[1]); import rehearsal_records; print(rehearsal_records.TOKEN)' "$scripts"; }

# Nothing secret in what a command said: neither the made-up bot token nor the servers' console password
no_secret() {
    local what=$1 file=$2 name
    [ -f "$file" ] || fail "$what" "the file $file" "no such file"
    for name in "$(token)" "$password"; do
        if grep -qF -- "$name" "$file"; then fail "$what holds no secret" "neither the bot's token nor a console password" "one of them, at line $(grep -nF -- "$name" "$file" | head -n 1 | cut -d: -f1)"; fi
    done
}

# Nothing secret, and nothing naming this computer, its account or its home folder, in a file Huragok wrote to be sent
clean() {
    local what=$1 file=$2 name
    no_secret "$what" "$file"
    if grep -qF -- "$HOME" "$file"; then
        fail "$what never names the home folder" "\$HOME in its place" "$(grep -nF -- "$HOME" "$file" | head -n 2)"
    fi
    if grep -qF -- "$(id -un)@" "$file"; then
        fail "$what never names the account" "\$USER in its place" "$(grep -nF -- "$(id -un)@" "$file" | head -n 2)"
    fi
    # Each of this computer's names (a Mac has three, and $HOSTNAME), the short ones left out: they'd be found in words
    for name in "$(hostname 2> /dev/null)" "$(hostname -s 2> /dev/null)" "$(scutil --get ComputerName 2> /dev/null)" \
        "$(scutil --get LocalHostName 2> /dev/null)" "$(scutil --get HostName 2> /dev/null)"; do
        [ "${#name}" -ge 6 ] || continue
        if grep -qF -- "$name" "$file"; then fail "$what never names this computer" "\$HOSTNAME in its place" "\"$name\" at line $(grep -nF -- "$name" "$file" | head -n 1 | cut -d: -f1)"; fi
    done
    pass "$what: no secret, and nothing naming this computer, its account or its home folder"
}

# ---- What the Python Huragok's folder holds (its host's own files: what the check never changes) -------------------

host_files() {
    "$rp" -I - "$pyhome" << 'PY'
import hashlib, os, sys
root = sys.argv[1]
for top, dirs, files in os.walk(root):
    rel = os.path.relpath(top, root)
    first = rel.split(os.sep)[0]
    # Left out: what the Python Huragok writes as it runs, its own venv, and its servers' folders (they write into them
    # as they run, and the Rust Huragok adds its claim and its role blocks there: decided, D17)
    if first in ("records", "logs", "SERVERS") or "__pycache__" in rel.split(os.sep) or rel.startswith(os.path.join("engine", ".venv")):
        dirs[:] = []
        continue
    for name in sorted(files):
        path = os.path.join(top, name)
        if os.path.islink(path):
            continue
        with open(path, "rb") as file:
            print(hashlib.sha256(file.read()).hexdigest()[:16], os.path.relpath(path, root))
PY
}

# What starts by itself for this account: its LaunchAgents (macOS) or its systemd units (Linux), each with its digest
starting() {
    local folder=$HOME/Library/LaunchAgents
    [ "$system" = Darwin ] || folder=$HOME/.config/systemd/user
    [ -d "$folder" ] || return 0
    (cd "$folder" && for name in *; do [ -f "$name" ] && printf '%s %s\n' "$("$rp" -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest()[:16])' "$name")" "$name"; done)
}

# Each server's own settings (dedicated.toml), with its digest: the check never touches them
servers_files() {
    (cd "$pyhome/SERVERS" && for name in */dedicated.toml; do printf '%s %s\n' "$("$rp" -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest()[:16])' "$name")" "$name"; done)
}

# ---- Copies of the logs, whatever happened ------------------------------------------------------------------------

collect() {
    local code=$? kept=$dir/files
    mkdir -p "$kept"
    for file in "$pyhome/logs/start.log" "$pyhome/logs/huragok.log" "$pyhome/records/running-servers.json" \
        "$pyhome/records/moved.json" "$rust_data/startup.log" "$rust_data/takeover.json" "$python_item" \
        "$state/servers.txt"; do
        [ -f "$file" ] && cp "$file" "$kept/" 2> /dev/null
    done
    if [ -d "$check/check-data" ]; then
        mkdir -p "$kept/check-data"
        cp "$check/check-data/startup.log" "$check/check-data"/selftest-*.txt "$kept/check-data/" 2> /dev/null
    fi
    if [ "$mode" = sandbox ]; then
        cp "$sandbox"/*.txt "$kept/" 2> /dev/null
    fi
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        launchctl print "gui/$uid/$label" > "$kept/launchctl-gui.txt" 2>&1
        launchctl list > "$kept/launchctl-list.txt" 2>&1
        [ -f "$daemon" ] && cp "$daemon" "$kept/" 2> /dev/null
    fi
    ps -axww -o pid=,ppid=,user=,lstart=,command= > "$kept/processes.txt" 2>&1
    # Stopped on a failure: the Rust Huragok's own report too (its events, its startup log; it works stopped)
    if [ "$code" != 0 ] && [ -x "$rust_program" ] && [ -d "$rust_data" ]; then
        perl -e '$s = shift @ARGV; alarm $s; exec { $ARGV[0] } @ARGV' 120 "$rust_program" report -o "$kept/report-at-the-failure.txt" \
            < /dev/null > /dev/null 2>&1
    fi
    if [ "$code" = 0 ]; then say "== $part: every check passed"; else say "== $part: stopped (exit $code)"; fi
}
trap collect EXIT

say "== Mac rehearsal: $part ($(date -u '+%Y-%m-%d %H:%M:%S UTC'), $(uname -sm), mode $mode)"

# The release file and its version
zip_file=$(ls "$dist"/huragok-*-macos-arm64.zip 2> /dev/null | head -n 1)
if [ "$part" != put-away ]; then
    [ -n "$zip_file" ] || fail "the release file" "dist/huragok-<version>-macos-arm64.zip" "$(ls "$dist" 2>&1 | tr '\n' ' ')"
fi
version=$(basename "${zip_file:-huragok-x-macos-arm64.zip}" | sed -e 's/^huragok-//' -e 's/-macos-arm64\.zip$//')

# ---- The parts ----------------------------------------------------------------------------------------------------

part_python() {
    local inside
    inside=$(sed -n 's/^__version__ = "\(.*\)"$/\1/p' "$python_src/engine/huragok/__init__.py" 2> /dev/null)
    [ "$inside" = "$python_version" ] || fail "the Python Huragok's source" "version $python_version" "${inside:-no engine/huragok/__init__.py in $python_src}"
    [ -x "$stand_in" ] || fail "the stand-in server program" "$stand_in, built" "it isn't there"
    [ ! -e "$pyhome" ] || fail "a new home for the Python Huragok" "no $pyhome yet" "one is there (a run before this one?)"

    # Its files as its release zip has them: that zip is `git archive` of its tag (its tests left out)
    mkdir -p "$pyhome"
    if git -C "$python_src" rev-parse --git-dir > /dev/null 2>&1; then
        git -C "$python_src" archive --format=tar HEAD | tar -x -C "$pyhome" || fail "the Python Huragok's files" "its tag's files, as its release zip has them" "git archive failed"
    else
        (cd "$python_src" && tar -c --exclude=./.git --exclude=./.github --exclude=./engine/tests .) | tar -x -C "$pyhome"
    fi
    pass "the Python Huragok $python_version's files in $pyhome, as its release zip has them"

    # Set up by its own start.sh (its venv, its packages, its files), as its host first ran it
    cd "$pyhome" || exit 1
    run init 900 ./start.sh init
    [ "$rc" = 0 ] || [ "$rc" = 3 ] || fail "./start.sh init" "exit code 0 (or 3, its files written)" "exit code $rc"
    [ -x "$pyhome/engine/.venv/bin/python" ] || fail "start.sh's venv" "engine/.venv/bin/python" "none"
    pass "start.sh set it up: engine/.venv ($("$pyhome/engine/.venv/bin/python" -I -c 'import sys; print(sys.version.split()[0])')), its packages, settings.toml and the rest"

    # Two servers as `dedicated init` makes their folders, the stand-in as each one's program
    local name port folder
    for name in "$first" "$second"; do
        if [ "$name" = "$first" ]; then port=$first_port; else port=$second_port; fi
        folder=$pyhome/SERVERS/$name
        mkdir -p "$folder/game/halo3/maps" "$folder/content/Maps" "$folder/content/Mods"
        : > "$folder/game/halo3/halo3.dll"
        : > "$folder/game/halo3/maps/shared.map"
        printf '{"players": [], "ips": []}\n' > "$folder/bans.json"
        cp "$stand_in" "$folder/project-reclaimer" && chmod 755 "$folder/project-reclaimer"
        printf '%s %s' "$port" "$password" > "$folder/fake_rcon"
        printf 'data = "data"\n\n[rcon]\npassword = "%s"\naddress = "127.0.0.1"\n\n[master]\nenabled = false\n\n[[server]]\nname = "%s"\nport = %s\n' \
            "$password" "$name" "$port" > "$folder/dedicated.toml"
    done
    pass "two servers in SERVERS ($first on port $first_port, $second on port $second_port), the stand-in their program"

    # Its records: three ranks, a ban and a running mute, written by its own code before it starts
    run records 120 "$pyhome/engine/.venv/bin/python" -I "$scripts/rehearsal_records.py" "$pyhome" setup "$first"
    expect_rc records 0
    "$pyhome/engine/.venv/bin/python" -I "$scripts/rehearsal_records.py" "$pyhome" ids > "$state/ids.txt" || fail "the made-up players" "their IDs" "none"
    pass "its records: zqfaculty, zqmoderator and zqmember ranked, zqbanned banned for good, zqmuted muted for 30 days"

    # The servers outlive whoever starts them (the stand-in otherwise ends with its parent) for as long as this keeper
    # runs, and at most 4 hours; put-away ends the keeper, and every server with it
    nohup sleep 20000 > /dev/null 2>&1 &
    echo $! > "$state/keeper.pid"
    say "  the servers' keeper: process $(cat "$state/keeper.pid")"

    # Started as its host has it: its LaunchAgent, written by its own code (its window's W), loaded by launchd as at a
    # sign-in
    run startup 60 "$pyhome/engine/.venv/bin/python" -I -c 'import sys; from pathlib import Path; sys.path.insert(0, sys.argv[1] + "/engine"); from huragok.core import desktop; print(desktop.enable_startup(Path(sys.argv[1])))' "$pyhome"
    expect_rc startup 0
    [ -f "$python_item" ] || fail "its start-at-login item" "$python_item, written by its own code" "none"
    if [ "$system" = Darwin ]; then
        # The stand-in's own two variables, which a real server program ignores (a LaunchAgent's job gets only the
        # variables it names), added as Python's plistlib writes it, so it stays its own code's file otherwise
        "$pyhome/engine/.venv/bin/python" -I -c '
import plistlib, sys
path = sys.argv[1]
with open(path, "rb") as file:
    job = plistlib.load(file)
job["EnvironmentVariables"].update({"HURAGOK_STAND_IN_WATCH": sys.argv[2], "HURAGOK_STAND_IN_LIFETIME": "14400"})
with open(path, "wb") as file:
    file.write(plistlib.dumps(job))
' "$python_item" "$(cat "$state/keeper.pid")" || fail "the stand-in's variables in its LaunchAgent" "them added" "plistlib failed"
        plutil -lint "$python_item" > /dev/null || fail "its LaunchAgent" "a property list plutil reads" "$(plutil -lint "$python_item")"
    fi
    cp "$python_item" "$state/python-item"
    pass "its start-at-login item, written by its own code: $python_item"

    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        run bootstrap 60 launchctl bootstrap "gui/$uid" "$python_item"
        expect_rc bootstrap 0
    else
        # Linux: started as its unit's ExecStart starts it
        (cd "$pyhome" && HURAGOK_STAND_IN_WATCH=$(cat "$state/keeper.pid") HURAGOK_STAND_IN_LIFETIME=14400 \
            nohup ./start.sh start --no-menu > "$dir/python-started.out" 2>&1 &)
    fi
    wait_for 240 "the Python Huragok runs both servers" python_has_servers ||
        fail "the Python Huragok starting its servers" "both in its record (records/running-servers.json), running, within 240 s" \
            "$(python_record 2>&1 | tr '\n' ' ')"
    python_runs || fail "the Python Huragok's lock" "records/huragok.pid naming a running process" "$(cat "$pyhome/records/huragok.pid" 2>&1)"
    keep_servers
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        run launchd 30 launchctl print "gui/$uid/$label"
        expect_rc launchd 0
        has launchd "state = running"
        has launchd "$pyhome/start.sh"
        pass "launchd runs it: gui/$uid/$label, its start.sh"
    fi
    pass "the Python Huragok $python_version runs (process $(python_pid)) with both servers: $(cut -d'|' -f1,2 "$state/servers.txt" | tr '\n' ' ')"
    host_files > "$state/host-files.txt"
    starting > "$state/starting.txt"
    servers_files > "$state/servers-files.txt"
}

# The doc's Mac lines: `<block>\t<line>` a line, each block's number from 1 (its fences' indentation taken off)
doc_lines() {
    awk '
        /^## On a Mac/ { on = 1; next }
        on && /^## / { exit }
        on && /^[[:space:]]*```/ { inside = !inside; if (inside) block++; next }
        on && inside { sub(/^[[:space:]]+/, ""); print block "\t" $0 }
    ' "$doc"
}

# The block of the doc's Mac section holding `word`, its lines
doc_block() {
    local number
    number=$(doc_lines | awk -F '\t' -v word="$1" 'index($2, word) { print $1; exit }')
    [ -n "$number" ] || return 1
    doc_lines | awk -F '\t' -v number="$number" '$1 == number { print $2 }'
}

# A line of the doc, run as a host runs it, pasted into Terminal: zsh (on Linux, bash), in the folder the lines before
# it left Terminal in, with the variables they set. Its output in <name>.out, its exit code in $rc.
doc_vars=
doc_pwd=$HOME
doc_line() {
    local name=$1 line=$2 shell script
    if command -v zsh > /dev/null 2>&1; then shell="zsh -f"; else shell="bash --noprofile --norc"; fi
    script=$dir/$name.sh
    {
        printf '%s' "$doc_vars"
        printf 'cd %s || exit 97\n' "$(sh_quote "$doc_pwd")"
        printf '%s\n' "$line"
        printf 'rc=$?\npwd > %s\nexit $rc\n' "$(sh_quote "$dir/$name.pwd")"
    } > "$script"
    say "% $line"
    rc=0
    perl -e '$s = shift @ARGV; alarm $s; exec { $ARGV[0] } @ARGV' 900 $shell "$script" < /dev/null > "$dir/$name.out" 2>&1 || rc=$?
    cat "$dir/$name.out" >> "$log"
    show "$name: exit $rc" "$dir/$name.out"
    [ -f "$dir/$name.pwd" ] && doc_pwd=$(cat "$dir/$name.pwd")
    case $line in
        [A-Za-z_]*=*) doc_vars="$doc_vars$line"$'\n' ;;
    esac
}

part_check_kit() {
    local get xattr_block checks line n
    # The address the doc downloads from (\$v its version), read from this run's own file instead
    local release_address='https://github.com/LittleGroove/Project-Reclaimer-Huragok/releases/download/rust-v$v/'
    [ -f "$doc" ] || fail "the check kit" "$doc" "no such file"
    get=$(doc_block "curl ") || fail "the doc's Mac section" "a block of lines downloading the release with curl" "none"
    xattr_block=$(doc_block "xattr ") || fail "the doc's Mac section" "the xattr line for a browser's download" "none"
    checks=$(doc_block "selftest") || fail "the doc's Mac section" "a block of lines with the self-test" "none"
    # Pasted into Terminal's zsh, a line beginning with # is a command ("command not found: #"), and ! is history
    if doc_lines | cut -f2 | grep -qE '^#|!'; then
        fail "the doc's Mac lines paste into zsh" "no # comment and no ! in them" "$(doc_lines | cut -f2 | grep -E '^#|!' | head -n 2)"
    fi
    printf '%s\n' "$get" | grep -q 'huragok-\$v-macos-arm64\.zip' || fail "the doc's download" "the release's .zip named with \$v" "$(printf '%s' "$get" | tr '\n' ' ')"
    pass "the doc's Mac section: $(printf '%s\n' "$get" | wc -l | tr -d ' ') lines to get it, $(printf '%s\n' "$checks" | wc -l | tr -d ' ') to check, the xattr line for a browser's download"

    local before_pid
    before_pid=$(python_pid) || fail "the Python Huragok beside the check" "it running" "it isn't"
    [ ! -e "$check" ] || fail "a new folder for the check" "no $check yet" "one is there"

    # 1. Downloaded with a browser: the .zip quarantined as Safari leaves it, unpacked with the doc's ditto line, then
    #    the doc's xattr line
    n=0
    printf '%s\n' "$get" > "$dir/doc-get.txt"
    while IFS= read -r line; do
        n=$((n + 1))
        case $line in
            v=*) line="v=$version" ;;
            curl*) continue ;;
            ditto*)
                cp "$zip_file" "$doc_pwd/"
                if [ "$system" = Darwin ]; then
                    xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;" "$doc_pwd/$(basename "$zip_file")"
                fi
                ;;
        esac
        doc_line "browser-$n" "$line"
        expect_rc "browser-$n" 0
    done < "$dir/doc-get.txt"
    [ "$doc_pwd" = "$check" ] || fail "the doc's lines" "Terminal left in $check" "in $doc_pwd"
    [ -x "$check/Huragok.app/Contents/MacOS/huragok" ] || fail "the browser's download, unpacked" "Huragok.app/Contents/MacOS/huragok, runnable" "$(ls -la "$check" | tr '\n' ' ')"
    if [ "$system" = Darwin ]; then
        if xattr -p com.apple.quarantine "$check/Huragok.app/Contents/MacOS/huragok" > /dev/null 2>&1; then
            notice "a browser's .zip unpacked with ditto: Huragok.app is quarantined, so its xattr line is needed"
        else
            notice "a browser's .zip unpacked with ditto: Huragok.app isn't quarantined (ditto didn't carry it over)"
        fi
    fi
    doc_line browser-xattr "$xattr_block"
    expect_rc browser-xattr 0
    if [ "$system" = Darwin ]; then
        if xattr -r -l "$check/Huragok.app" 2> /dev/null | grep -q com.apple.quarantine; then
            fail "the doc's xattr line" "no quarantine left anywhere in Huragok.app" "$(xattr -r -l "$check/Huragok.app" | grep quarantine | head -n 2)"
        fi
    fi
    run browser-version 60 "$check/Huragok.app/Contents/MacOS/huragok" version
    expect_rc browser-version 0
    has browser-version "huragok $version"
    pass "downloaded in a browser: ditto, then the xattr line, and it runs ($(cat "$dir/browser-version.out"))"
    rm -rf "$check"
    doc_vars=
    doc_pwd=$HOME

    # 2. Downloaded with curl, every line as the doc writes it (the release's address read from this run's own file)
    n=0
    while IFS= read -r line; do
        n=$((n + 1))
        case $line in
            v=*) line="v=$version" ;;
            curl*)
                case $line in
                    *"$release_address"*) ;;
                    *) fail "the doc's curl line" "the release's address, ${release_address}huragok-\$v-macos-arm64.zip" "$line" ;;
                esac
                line=${line/"$release_address"/file://$dist/}
                ;;
        esac
        doc_line "get-$n" "$line"
        expect_rc "get-$n" 0
    done < "$dir/doc-get.txt"
    [ "$doc_pwd" = "$check" ] || fail "the doc's lines" "Terminal left in $check" "in $doc_pwd"
    [ -x "$check/Huragok.app/Contents/MacOS/huragok" ] || fail "the download, unpacked" "Huragok.app/Contents/MacOS/huragok, runnable" "$(ls -la "$check" | tr '\n' ' ')"
    if [ "$system" = Darwin ] && xattr -r -l "$check" 2> /dev/null | grep -q com.apple.quarantine; then
        fail "curl's download" "no quarantine (curl never marks what it downloads)" "$(xattr -r -l "$check" | grep quarantine | head -n 2)"
    fi
    pass "downloaded with curl and unpacked with ditto, as the doc's lines say: no quarantine, nothing more to run"

    # 3. The check, every line as the doc writes it, one at a time
    printf '%s\n' "$checks" > "$dir/doc-check.txt"
    local said_selftest= said_takeover= said_report= said_stop=
    n=0
    while IFS= read -r line; do
        n=$((n + 1))
        doc_line "check-$n" "$line"
        case $line in
            *" selftest"*)
                said_selftest=check-$n
                expect_rc "check-$n" 0
                has "check-$n" " 0 failed"
                # The WARNs this check expects (the doc says so): the program isn't installed, nothing starts it by itself
                grep -E '^\[[0-9:.]+\] WARN ' "$dir/check-$n.out" | grep -vE '\] WARN +(the program|starting by itself):' > "$dir/unexpected-warns.txt"
                if [ -s "$dir/unexpected-warns.txt" ]; then fail "the self-test's WARNs" "only the program and starting by itself" "$(cat "$dir/unexpected-warns.txt")"; fi
                grep -qE '\] OK +the local connection:' "$dir/check-$n.out" || fail "the self-test's local connection" "OK" "$(grep 'the local connection' "$dir/check-$n.out")"
                pass "the self-test: $(grep -E 'OK, .* failed' "$dir/check-$n.out" | tr -d '\n') (WARN only for the program and starting by itself)"
                ;;
            *"takeover --check"*)
                said_takeover=check-$n
                expect_rc "check-$n" 0
                has "check-$n" "Python Huragok $python_version in "
                has "check-$n" ": 2 servers (2 running), running (process"
                has "check-$n" "Taking over would:"
                hasnt "check-$n" "It can't be taken over now"
                pass "takeover --check: $(grep -F "Python Huragok $python_version in" "$dir/check-$n.out" | head -n 1), nothing in the way"
                ;;
            *" report -o "*)
                said_report=check-$n
                expect_rc "check-$n" 0
                [ -s "$check/huragok-check-report.txt" ] || fail "the report" "huragok-check-report.txt in $check" "none"
                cp "$check/huragok-check-report.txt" "$dir/"
                grep -qF "Python Huragok $python_version in " "$check/huragok-check-report.txt" || fail "the report says what takeover --check found" "\"Python Huragok $python_version in ...\"" "$(grep -n 'Python' "$check/huragok-check-report.txt" | head -n 3)"
                grep -qE 'OK, .* failed' "$check/huragok-check-report.txt" || fail "the report holds the self-test" "its summary line" "none"
                clean "the check's report" "$check/huragok-check-report.txt"
                ;;
            *" stop"*)
                said_stop=check-$n
                expect_rc "check-$n" 0
                run check-stopped 60 "$check/Huragok.app/Contents/MacOS/huragok" --data "$check/check-data" status
                expect_rc check-stopped 5
                pass "stop: the Huragok the self-test started has stopped"
                ;;
            *) expect_rc "check-$n" 0 ;;
        esac
    done < "$dir/doc-check.txt"
    [ -n "$said_selftest" ] && [ -n "$said_takeover" ] && [ -n "$said_report" ] && [ -n "$said_stop" ] ||
        fail "the doc's check" "selftest, takeover --check, report -o and stop lines" "$(tr '\n' '|' < "$dir/doc-check.txt")"
    [ "$doc_pwd" = "$check" ] || fail "the doc's check lines" "run in $check" "in $doc_pwd"

    # Nothing of the Python Huragok or its servers changed, and nothing installed
    [ "$(python_pid)" = "$before_pid" ] || fail "the Python Huragok after the check" "still process $before_pid" "$(python_pid || echo 'not running')"
    same_servers "after the check"
    host_files > "$dir/host-files-after.txt"
    if ! cmp -s "$state/host-files.txt" "$dir/host-files-after.txt"; then
        fail "the Python Huragok's own files after the check" "every one as it was" "$(diff "$state/host-files.txt" "$dir/host-files-after.txt" | head -n 4)"
    fi
    for line in "$rust_program" "$rust_data" "$HOME/.local/bin/huragok"; do
        [ ! -e "$line" ] || fail "nothing installed by the check" "no $line" "it's there"
    done
    starting > "$dir/starting-after.txt"
    if ! cmp -s "$state/starting.txt" "$dir/starting-after.txt"; then
        fail "nothing set to start by the check" "the start-at-login items as they were" "$(diff "$state/starting.txt" "$dir/starting-after.txt" | head -n 4)"
    fi
    servers_files > "$dir/servers-files-after.txt"
    if ! cmp -s "$state/servers-files.txt" "$dir/servers-files-after.txt"; then
        fail "the servers' own settings after the check" "each dedicated.toml as it was" "$(diff "$state/servers-files.txt" "$dir/servers-files-after.txt" | head -n 4)"
    fi
    pass "the check changed nothing: the Python Huragok (process $before_pid), its servers and its files as they were, nothing installed or set to start"
}

# The Python Huragok is stopped and marked, its start at login off, the Rust Huragok runs every server as it was
taken_over() {
    local what=$1
    wait_for 60 "the Python Huragok has stopped" python_gone ||
        fail "$what: the Python Huragok stopped" "no Python Huragok process, its lock let go" "$(python_processes | tr '\n' ' ')"
    pass "$what: the Python Huragok has stopped (its lock let go, no process of it left)"
    [ -f "$pyhome/records/moved.json" ] || fail "$what: its marker" "records/moved.json" "none"
    grep -q '"by": *"rust"' "$pyhome/records/moved.json" || fail "$what: its marker" "\"by\": \"rust\"" "$(cat "$pyhome/records/moved.json")"
    pass "$what: its folder marked (records/moved.json, by rust), so nothing starts it there again"
    # The Rust Huragok's own item has the same name (install::entry::LABEL), so a takeover that starts this Huragok by
    # itself again (as it did before an undo) writes its own there: the place may hold an item, never the Python one's
    # (which runs start.sh)
    local own_item=""
    if [ -e "$python_item" ]; then
        if grep -qF "start.sh" "$python_item"; then
            fail "$what: its start-at-login item off" "no item running the Python Huragok's start.sh at $python_item" "$(head -c 400 "$python_item")"
        fi
        grep -qF "$rust_program" "$python_item" ||
            fail "$what: the item at $python_item" "the Rust Huragok's own (running $rust_program), or none" "$(head -c 400 "$python_item")"
        own_item=" (the Rust Huragok's own item is there in its place, running $rust_program)"
    fi
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        if launchctl print "gui/$uid/$label" > "$dir/launchd-after.txt" 2>&1; then
            if grep -qF "start.sh" "$dir/launchd-after.txt"; then
                fail "$what: its LaunchAgent unloaded" "launchd no longer runs the Python Huragok's start.sh as gui/$uid/$label" "$(head -n 12 "$dir/launchd-after.txt" | tr '\n' ' ')"
            fi
            own_item="$own_item (launchd has the Rust Huragok's own under that label)"
        elif launchctl list | grep -qF "$label"; then
            fail "$what: its LaunchAgent gone from launchctl list" "no $label" "$(launchctl list | grep -F "$label")"
        fi
        pass "$what: the Python Huragok's LaunchAgent unloaded and its file gone$own_item"
    else
        grep -qF "systemctl --user disable huragok.service" "$HURAGOK_TEST_SYSTEM_TOOLS" ||
            fail "$what: its unit disabled" "systemctl --user disable huragok.service (written down)" "$(cat "$HURAGOK_TEST_SYSTEM_TOOLS" 2>&1)"
        pass "$what: its unit disabled and its file gone"
    fi
    same_servers "$what"
    rust_picked_up "$what"
    carried "$what"
    host_files > "$dir/host-files-after.txt"
    if ! cmp -s "$state/host-files.txt" "$dir/host-files-after.txt"; then
        fail "$what: the Python Huragok's own files" "every one as it was" "$(diff "$state/host-files.txt" "$dir/host-files-after.txt" | head -n 4)"
    fi
    pass "$what: the Python Huragok's own files as they were (apart from its marker)"
}

# Ranks, the ban and the mute in the Rust Huragok's database, as the Python Huragok had them
carried() {
    local what=$1
    "$rp" -I - "$rust_data/huragok.db" "$state/ids.txt" > "$dir/carried.txt" 2>&1 << 'PY'
import pathlib, sqlite3, sys, time
ids = {}
for line in open(sys.argv[2], encoding="utf-8"):
    role, value, _ = line.split()
    ids[role] = value
db = sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri() + "?mode=ro", uri=True)
ranks = dict(db.execute("SELECT p.player_id, r.rank FROM ranks r JOIN players p ON p.id = r.player"))
problems = []
for role in ("faculty", "moderator", "member"):
    if ranks.get(ids[role]) != role:
        problems.append(f"{role}: {ranks.get(ids[role])}")
print("ranks:", ", ".join(f"{ranks.get(ids[r])} {r}" for r in ("faculty", "moderator", "member")))
bans = db.execute("SELECT count(*) FROM standing s JOIN players p ON p.id = s.player WHERE s.kind = 'ban' AND p.player_id = ? "
                  "AND s.lifted IS NULL AND s.expires IS NULL", (ids["banned"],)).fetchone()[0]
print("bans in force for the banned player:", bans)
if bans != 1:
    problems.append(f"bans of the banned player: {bans}")
now = int(time.time())
mutes = db.execute("SELECT count(*) FROM mutes m JOIN players p ON p.id = m.player WHERE p.player_id = ? AND m.lifted IS NULL "
                   "AND (m.ends IS NULL OR m.ends > ?)", (ids["muted"], now)).fetchone()[0]
print("mutes running for the muted player:", mutes)
if mutes != 1:
    problems.append(f"running mutes of the muted player: {mutes}")
if problems:
    print("PROBLEMS:", "; ".join(problems))
    sys.exit(1)
PY
    local code=$?
    show "the Rust Huragok's database" "$dir/carried.txt"
    [ "$code" = 0 ] || fail "$what: ranks, the ban and the mute carried" "faculty, moderator and member ranked, the ban for good, the mute running" "$(tr '\n' ' ' < "$dir/carried.txt")"
    pass "$what: carried into the Rust Huragok: $(tr '\n' ' ' < "$dir/carried.txt")"
}

# The Rust Huragok ended as signing out or shutting down ends it (SIGTERM: never `huragok stop`, the host's own stop,
# which holds until the computer next starts, D19), then started by launchd as the next sign-in or boot starts it
# (`how`: the command that does, `target` the job: gui/<uid>/<label> or system/<label>), its servers the same
starts_under_launchd() {
    local what=$1 target=$2 name=$3 pid
    shift 3
    pid=$(rust_pid "$rust_program") || fail "$what: the Rust Huragok's process" "huragok status --json naming it" "no answer"
    kill -TERM "$pid"
    say "  ended the Rust Huragok (process $pid) as signing out or shutting down does: SIGTERM"
    wait_for 90 "the Rust Huragok has closed" rust_stopped ||
        fail "$what: the Rust Huragok closing on SIGTERM" "it closed within 90 s" "it still answers"
    same_servers "$what: it closed, its servers left running"
    run "$name" 60 "$@"
    expect_rc "$name" 0
    wait_for 120 "the Rust Huragok answers, started by launchd" rust_has_servers "$rust_program" ||
        fail "$what: the Rust Huragok started by launchd" "an answer with both servers within 120 s" "$(rust_rows "$rust_program" 2>&1 | tr '\n' ' ')"
    case $target in
        system/*) run "$name-launchd" 30 sudo -n launchctl print "$target" ;;
        *) run "$name-launchd" 30 launchctl print "$target" ;;
    esac
    expect_rc "$name-launchd" 0
    has "$name-launchd" "state = running"
    has "$name-launchd" "$rust_program"
    pid=$(awk '$1 == "pid" && $2 == "=" { print $3; exit }' "$dir/$name-launchd.out")
    [ -n "$pid" ] && [ "$(ps -o user= -p "$pid" | tr -d ' ')" = "$(id -un)" ] ||
        fail "$what: who launchd runs it as" "the user who owns the servers, never root" "process ${pid:-?}: $(ps -o user= -p "${pid:-0}" 2>&1)"
    [ "$(rust_pid "$rust_program")" = "$pid" ] || fail "$what: the Huragok that answers" "launchd's, process $pid" "process $(rust_pid "$rust_program")"
    pass "$what: launchd runs it ($target, process $pid, as the user) and it answers"
    rust_picked_up "$what: started by launchd"
}

# The sandbox (Linux): the unit written, then taken off again. A build with the stand-in keeps the takeover's own start
# by itself apart from the system's (crates/huragok/src/takeover.rs, Tools::Written), so its undo wouldn't see this one
sandbox_autostart() {
    grep -q -- "--autostarted" "$python_item" 2> /dev/null || fail "huragok autostart $1" "its own unit, $python_item" "$(head -c 300 "$python_item" 2>&1)"
    typed autostart-off 120 '' "$rust_program" autostart off
    expect_rc autostart-off 0
    [ ! -e "$python_item" ] || fail "huragok autostart off" "its unit gone" "$python_item"
    pass "huragok autostart $1, then off again (the sandbox): $(grep -m 1 'start by itself' "$dir/autostart.out")"
}

part_takeover() {
    python_runs || fail "the Python Huragok before the takeover" "it running" "it isn't"
    rm -rf "$download" && mkdir -p "$download"
    run unpack 120 ditto -x -k "$zip_file" "$download"
    expect_rc unpack 0
    # As the guide says for a terminal: the default servers folder kept (Return), never the Python Huragok's, and
    # starting by itself off until the takeover is done (on a Mac the Python Huragok's LaunchAgent holds its place)
    typed install 180 '\n' "$download/Huragok.app/Contents/MacOS/huragok" install --autostart off
    expect_rc install 0
    [ -x "$rust_program" ] || fail "the install" "$rust_program" "none"
    run installed-version 60 "$rust_program" version
    has installed-version "huragok $version"
    if [ "$system" = Darwin ]; then
        # On the PATH: a link in ~/.local/bin, which macOS doesn't put on the PATH by itself (the install says the line)
        [ -L "$HOME/.local/bin/huragok" ] || fail "the install's huragok on the PATH" "a link ~/.local/bin/huragok" "$(ls -la "$HOME/.local/bin" 2>&1 | tr '\n' ' ')"
        run on-path 60 "$HOME/.local/bin/huragok" version
        has on-path "huragok $version"
        grep -iE 'PATH' "$dir/install.out" > "$dir/install-path.txt" || true
        notice "huragok install on the PATH: ~/.local/bin/huragok; it said: $(tr '\n' ' ' < "$dir/install-path.txt" | cut -c1-400)"
    fi
    pass "huragok install --autostart off: $rust_program ($(cat "$dir/installed-version.out"))"

    run takeover-check 180 "$rust_program" takeover --check
    expect_rc takeover-check 0
    has takeover-check "Python Huragok $python_version in "
    has takeover-check ": 2 servers (2 running), running (process"
    hasnt takeover-check "It can't be taken over now"
    pass "huragok takeover --check: $(grep -F "Python Huragok $python_version in" "$dir/takeover-check.out" | head -n 1)"

    cp "$python_item" "$state/python-item"
    typed takeover 600 'y\n' "$rust_program" takeover
    expect_rc takeover 0
    has takeover "Picked up $first"
    has takeover "Picked up $second"
    has takeover "Taken over from the Python Huragok $python_version"
    no_secret "what huragok takeover said" "$dir/takeover.out"
    # Its terminal has closed by now: the Huragok it started has to outlive it, as when a host closes Terminal
    taken_over "the takeover"
    run report 180 "$rust_program" report -o "$dir/report-after-takeover.txt"
    expect_rc report 0
    clean "the report after the takeover" "$dir/report-after-takeover.txt"

    # Starting at login (as the Python Huragok did), then a sign-out and the next sign-in, as launchd makes it
    typed autostart 120 '' "$rust_program" autostart login
    expect_rc autostart 0
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        [ -f "$python_item" ] || fail "huragok autostart login" "its LaunchAgent, $python_item" "none"
        grep -q -- "--autostarted" "$python_item" || fail "huragok autostart login" "the Rust Huragok's own LaunchAgent (service --autostarted)" "$(head -c 600 "$python_item")"
        plutil -lint "$python_item" > /dev/null || fail "the Rust Huragok's LaunchAgent" "a property list plutil reads" "$(plutil -lint "$python_item")"
        pass "huragok autostart login: its own LaunchAgent, $python_item"
        starts_under_launchd "the next sign-in" "gui/$uid/$label" sign-in launchctl bootstrap "gui/$uid" "$python_item"
    else
        sandbox_autostart login
    fi
}

part_undo() {
    typed undo 600 'y\n' "$rust_program" takeover --undo
    expect_rc undo 0
    no_secret "what huragok takeover --undo said" "$dir/undo.out"
    wait_for 240 "the Python Huragok runs again, its lock held, both servers in its record" python_back ||
        fail "the undo: the Python Huragok back" "it running (its lock held) with both servers within 240 s" \
            "lock: $(cat "$pyhome/records/huragok.pid" 2>&1); servers: $(python_record 2>&1 | tr '\n' ' ')"
    same_servers "the undo"
    local name pid start
    while IFS='|' read -r name pid start; do
        python_record | grep -qF "$name|$pid" || fail "the undo: $name is the Python Huragok's again" "$name|$pid in its record" "$(python_record | tr '\n' ' ')"
    done < "$state/servers.txt"
    pass "the undo: the Python Huragok runs again (process $(python_pid)), its record naming both servers as the same processes"
    [ ! -e "$pyhome/records/moved.json" ] || fail "the undo: its marker" "records/moved.json gone" "it's there"
    cmp -s "$python_item" "$state/python-item" || fail "the undo: its start-at-login item" "back byte for byte" "$(head -c 400 "$python_item" 2>&1)"
    pass "the undo: its marker gone, its start-at-login item back byte for byte"
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        run launchd 30 launchctl print "gui/$uid/$label"
        expect_rc launchd 0
        has launchd "state = running"
        has launchd "$pyhome/start.sh"
        pass "the undo: launchd runs the Python Huragok again under its own LaunchAgent (gui/$uid/$label, its start.sh)"
    fi
    run rust-stopped 60 "$rust_program" status
    expect_rc rust-stopped 5
    run rust-autostart 60 "$rust_program" autostart
    has rust-autostart "starts by itself: off"
    pass "the undo: the Rust Huragok stopped, and starting by itself off"
    run report 180 "$rust_program" report -o "$dir/report-after-the-undo.txt"
    expect_rc report 0
    clean "the report after the undo" "$dir/report-after-the-undo.txt"
}

part_again() {
    python_runs || fail "the Python Huragok before taking over again" "it running" "it isn't"
    cp "$python_item" "$state/python-item"
    typed takeover 600 'y\n' "$rust_program" takeover
    expect_rc takeover 0
    has takeover "Picked up $first"
    has takeover "Picked up $second"
    no_secret "what huragok takeover said, again" "$dir/takeover.out"
    taken_over "the takeover again"

    # Starting at boot (recommended on a Mac): sudo asks in the terminal (a runner's sudo needs no password), then a
    # shutdown and the next boot, as launchd makes it
    typed autostart 300 '' "$rust_program" autostart boot
    expect_rc autostart 0
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        [ -f "$daemon" ] || fail "huragok autostart boot" "its LaunchDaemon, $daemon" "none"
        [ "$(stat -f '%Su:%Sg %Lp' "$daemon")" = "root:wheel 644" ] || fail "its LaunchDaemon's owner and mode" "root:wheel 644" "$(stat -f '%Su:%Sg %Lp' "$daemon")"
        grep -qF "<string>$(id -un)</string>" "$daemon" || fail "its LaunchDaemon runs as the user" "UserName $(id -un)" "$(grep -A1 UserName "$daemon" | tr '\n' ' ')"
        [ ! -e "$python_item" ] || fail "huragok autostart boot" "no LaunchAgent left beside the daemon" "$python_item"
        pass "huragok autostart boot: $daemon, root:wheel 644, run as the user"
        starts_under_launchd "the next boot" "system/$label" boot sudo -n launchctl kickstart "system/$label"
    else
        sandbox_autostart boot
    fi
    run report 180 "$rust_program" report -o "$dir/report-at-the-end.txt"
    expect_rc report 0
    clean "the report at the end" "$dir/report-at-the-end.txt"
}

# Everything this rehearsal started, stopped: by its own records and process numbers, never by a program's name
part_put_away() {
    if [ -x "$rust_program" ]; then
        if [ "$system" = Darwin ] && [ -f "${daemon:-/nonexistent}" ]; then
            typed autostart-off 300 '' "$rust_program" autostart off
        elif [ -f "$python_item" ] && grep -q -- "--autostarted" "$python_item" 2> /dev/null; then
            typed autostart-off 120 '' "$rust_program" autostart off
        fi
        run rust-stop 120 "$rust_program" stop
    fi
    if [ "$system" = Darwin ] && [ "$mode" = real ]; then
        # launchd lets go of whichever job is loaded (it stops its process, and never starts it again)
        sudo -n launchctl bootout "system/$label" > /dev/null 2>&1
        launchctl bootout "gui/$uid/$label" > /dev/null 2>&1
    fi
    # The Python Huragok: its own close, then anything of it left (its start loop), by its command line in its folder
    if python_runs; then
        cd "$pyhome" && run python-close 120 env PYTHONPATH="$pyhome/engine" HURAGOK_LAUNCHER=./start.sh \
            "$pyhome/engine/.venv/bin/python" -m huragok close --wait 60
        cd "$repo" || true
    fi
    local pid name start waited=0
    for pid in $(python_processes | grep -F -- "$pyhome/" | awk '{ print $1 }'); do
        kill "$pid" 2> /dev/null && say "  the Python Huragok's process $pid ended by hand"
    done
    wait_for 30 "no Python Huragok process left" python_gone || true
    # Then the keeper, whose end ends every server (each watches it), and any server still there by its own number
    if [ -f "$state/keeper.pid" ]; then
        kill "$(cat "$state/keeper.pid")" 2> /dev/null && say "  the servers' keeper ended"
    fi
    if [ -f "$state/servers.txt" ]; then
        while IFS='|' read -r name pid start; do
            while alive "$pid" && [ "$(began "$pid")" = "$start" ] && [ "$waited" -lt 30 ]; do
                sleep 1
                waited=$((waited + 1))
            done
            if alive "$pid" && [ "$(began "$pid")" = "$start" ]; then
                kill "$pid" 2> /dev/null
                say "  $name (process $pid) ended by hand"
            fi
        done < "$state/servers.txt"
    fi
    sleep 2
    ps -axww -o pid=,command= | grep -F -- "$pyhome/" | grep -v grep > "$dir/left-running.txt"
    if [ -s "$dir/left-running.txt" ]; then
        notice "still running from ~/huragok after putting away: $(tr '\n' ' ' < "$dir/left-running.txt")"
    else
        pass "nothing of the rehearsal's left running"
    fi
}

case $part in
    python) part_python ;;
    check-kit) part_check_kit ;;
    takeover) part_takeover ;;
    undo) part_undo ;;
    again) part_again ;;
    put-away) part_put_away ;;
esac
