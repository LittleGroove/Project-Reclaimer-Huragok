"""Runs one command as a host types it in a terminal, for the Mac rehearsal (.github/workflows/mac-rehearsal.yml): in a
terminal of its own (a pty), so each question is asked there, and sudo asks there rather than through macOS's own
password window, which nobody on a runner could answer. The answers are typed as it starts, a line each; what it
writes comes out here with the terminal's carriage returns taken out; its exit code is this one's (128 + the signal
when one ended it, 124 when it ran past the time limit and was ended). The same on macOS and Linux.

    python -I rehearsal_terminal.py <seconds> <answers, \\n between> <command> [<argument>...]

The command is the terminal's session leader, as a shell is: what it starts apart from itself (Huragok's service, in a
process group of its own) has to outlive the terminal closing, as it must when the host closes Terminal's window.
"""

from __future__ import annotations

import fcntl
import os
import pty
import select
import signal
import struct
import sys
import termios
import time


def main() -> int:
    if len(sys.argv) < 4:
        print("python -I rehearsal_terminal.py <seconds> <answers> <command> [<argument>...]", file=sys.stderr)
        return 2
    limit = float(sys.argv[1])
    answers = sys.argv[2].replace("\\n", "\n").encode()
    command = sys.argv[3:]
    pid, master = pty.fork()
    if pid == 0:
        os.environ.setdefault("TERM", "xterm-256color")
        try:
            os.execvp(command[0], command)
        except OSError as error:
            os.write(2, f"couldn't run {command[0]}: {error}\n".encode())
        os._exit(127)
    # A window as big as Terminal's usual one, so nothing wraps at 0 columns
    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 160, 0, 0))
    if answers:
        os.write(master, answers)
    out = sys.stdout.buffer
    deadline = time.monotonic() + limit
    status: int | None = None
    ended_at = 0.0
    closed = False  # its terminal gave end of file (nothing holds it open any more)
    while True:
        if status is None and time.monotonic() >= deadline:
            out.write(f"\n(rehearsal: still running after {limit:.0f} s: ended)\n".encode())
            out.flush()
            os.kill(pid, signal.SIGTERM)
            time.sleep(2)
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
            os.close(master)
            return 124
        if not closed:
            ready, _, _ = select.select([master], [], [], 0.2)
            if ready:
                try:
                    data = os.read(master, 65536)
                except OSError:  # EIO: nothing holds the terminal any more
                    data = b""
                if data:
                    out.write(data.replace(b"\r", b""))
                    out.flush()
                    continue
                closed = True
        else:
            time.sleep(0.1)
        if status is None:
            done, code = os.waitpid(pid, os.WNOHANG)
            if done:
                status, ended_at = code, time.monotonic()
        # Ended and its terminal closed, or ended a moment ago: never waiting on whatever it left running
        if status is not None and (closed or time.monotonic() - ended_at > 1.0):
            break
    os.close(master)
    out.flush()
    if os.WIFSIGNALED(status):
        return 128 + os.WTERMSIG(status)
    return os.WEXITSTATUS(status)


if __name__ == "__main__":
    sys.exit(main())
