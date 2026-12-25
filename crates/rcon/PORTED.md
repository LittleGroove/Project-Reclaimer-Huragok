# rcon: where its rules came from

The console client began as the Python version's `rcon.py` (with the rules it learned), was guarded by E1 (D31), and
took four of ONI RCON's ideas in E2 (P4-P7, `design/oni-rcon/12-decisions.md`). Behaviour from ONI RCON's
spec is from `design/oni-rcon/02` only, never its code; the protocol facts are Project Reclaimer 0.10.12's own, as
`design/surface-guards.md` records them.

## What it had before E2 (3 December 2026)

| Rule | Where | From |
|---|---|---|
| One signed-in WebSocket connection per server, shared by every part of Huragok; the `reclaimer-rcon` subprotocol asked for | `Rcon` | the Python version |
| The kept spot: signs in with `data/<server>/rcon-host.key`, so moderators keep all 4 spots; the key read again after signing in, and a late key moved to (120 s) | `Rcon::session` | the Python version |
| Never a lockout: a refused password tried again only at once for a new password, once after the server starts again, and every 10 minutes; never twice in a row for one start; a lockout told from a wrong password by its words or the log's lockout line | `Refusals`, `is_lockout`, `Rcon::lockout_line` | the Python version |
| A command is never sent twice: after a dropped connection it may already have run | `Rcon::command_once` | the Python version |
| A ban the server couldn't save (a file held open, on Windows) sent again a moment later, twice at most | `Rcon::command`, `save_failed` | the Python version |
| A command over 16 KiB isn't sent; what the console sends back may be up to 64 MiB (the WebSocket library's limit) | `request`, `MAX_MESSAGE` | the Python version |
| A ping every 20 s; a console silent for 40 s let go of | `Rcon::session` | the Python version |
| A command waits 10 s for its reply; opening the connection 5 s, the sign-in's answer 10 s | `Options`, `Rcon::session` | the Python version |
| Reconnects after 1, 2, 5, 10, then every 30 s; a link that held 60 s starts again; a full console straight to 30 s | `BACKOFF` (gone, below) | the Python version |
| A password-setting command masked in logs (`password ********`) | `masked` | the Python version |
| Messages read: replies, events, `lagged`, the console's `error`, a type it doesn't know passed on, something that isn't a message | `parse` | the Python version |
| One command on a normal spot, for the command line | `one_shot` | the Python version |
| What it doesn't know is said once, never guessed at: the sign-in, message types, event kinds and fields, the replies Huragok reads | `known`, `Notice::Unexpected` | E1 (D31) |

## What E2 built (behaviour from ONI RCON's spec, `design/oni-rcon/02`)

| Idea | Where | From |
|---|---|---|
| **Three results** (P4): ok, failed, or no reply (sent, may have run, never sent again). A command sent and then cut off is its own error (`Error::Dropped`, was `Unavailable("the connection dropped")`), so callers no longer match words: `Error::may_have_run`, `Outcome::of` | `Outcome`, `Error` | 02, "Commands, correlation IDs, timeouts and never resent" |
| **Late replies logged** (P4): a command that gave up waiting is remembered (the last 200 on each connection, let go of when it ends); its reply, if it comes, is read by the guard like any reply and said as `Notice::LateReply` (a password-setting command masked); the service logs it | `LateList`, `Rcon::late_reply` | 02, the same |
| **Paced reconnects** (P5): 2 s doubling to 60 s, each wait with 0 to half of it more at random (whole seconds); a full console straight to the longest; a link that held 60 s starts again (Huragok's own rule, kept) | `pacing::Pacing` | 02, "Connection states, reconnect backoff, jitter" |
| **At most 8 signing in at once** (P5) across the fleet: a permit held from opening the connection until the sign-in is answered | `pacing::SIGN_INS`, `Options::sign_ins` | 02, "Numbers at a glance" (concurrent sign-ins) |
| **Errors explained by kind** (P6): why the console can't be reached, from the error itself (its I/O kind, Windows' socket error numbers, the WebSocket library's error; a name lookup alone by its words), each kind with a few words and what to do, in Huragok's own words; said as `Notice::Offline` (with the wait before the next try) and kept (`Rcon::offline`); a command while not connected says why. The service logs it once each time the reason changes (calmly for what a restart looks like) and the row says `not connected: <why>` | `why`, `Notice::Offline` | 02, "Failure explanations" (its table keyed on words; here keyed on kinds, the Windows numbers kept) |
| **A fake console** (P7) with 0.10.12's own words and shapes: sign-in, lockout (5 wrong), full (4 tools, never counted toward a lockout), the kept spot; `status`, `players`, `health`, `help` (over 32 KiB), `say`, `tell`, `kick` (its time an argument of its own), `ban`, `unban`, `mute`, `unmute`, `pardon`, `state save` then `saved`, `quit`; `"id": null` for a command with no id; `error` for a message that isn't one; `lagged`; a seeded world that ticks (joins with no name yet, chat, kills by engine number, leaves, games starting and ending); real drops (every link cut; a crash that closes the port until it comes back); late, silent and cut-off answers; a ban that can't be saved. Built with the `fake` feature for other crates' tests; rcon's own tests all run on it (the old inline fake is gone) | `fake` | 02, "Demo / fake servers as a test pattern" |
| **Guarded readings** (D31) for what E2 reads: a refusal's words (0.10.12's "Sign in first…" and "Too many wrong passwords from this address…"; any other is unexpected, `full` read by its flag), the `lagged` and `error` messages' fields, late replies | `known::check_sign_in`, `known::check_note` | E1's facts, `design/surface-guards.md` |

## Waiting

- **P9, private commands** (registering Vergil's commands as the console's private `!words`, 16 a server, staff
  first): waits for Project Reclaimer's update to them (128 words, and the shape may change; the host, D49).
  `design/oni-rcon/07` §8 and `design/surface-guards.md` (fact 33) have what's known.

## Tests

`src/tests.rs`, all against `fake` but the pure ones: `a_command_is_ok_failed_or_no_reply_and_no_reply_is_never_sent_again`,
`a_reply_that_comes_late_is_still_logged_the_password_masked`,
`the_last_200_commands_that_gave_up_are_remembered_and_let_go_of_with_their_connection`,
`reconnects_wait_from_2_s_doubling_to_60_s_with_up_to_half_again_at_random`, `at_most_8_servers_sign_in_at_once` (and
without the gate, more), `an_error_is_known_by_its_kind_windows_numbers_too`,
`a_console_that_cant_be_reached_says_why_by_kind` (nothing listening, no password, a web page, a silent listener, a
WebSocket that isn't a console), `a_server_that_crashes_is_reached_again_once_its_port_is_back`,
`the_fakes_ticking_world_speaks_0_10_12_as_known_has_it`,
`a_kick_takes_its_time_as_an_argument_of_its_own_and_state_save_announces_saved`,
`five_wrong_passwords_lock_the_address_out_and_a_full_console_never_counts`,
`a_refusal_in_words_it_doesnt_know_and_the_lagged_and_error_messages_are_judged`, and the earlier ones moved onto the
fake. In `service`: `warnings_raised::a_console_that_cant_be_reached_says_why_by_kind_on_its_row_and_once_in_the_log`.
