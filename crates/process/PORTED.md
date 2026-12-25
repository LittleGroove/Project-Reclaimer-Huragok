# What was ported from the Python version, and what wasn't

The spec is the Python version's process backend and its tests: `servers/backends.py` (the `ProcessBackend`),
`core/winproc.py`, `core/priority.py`, `servers/ports.py` and the console log's handling, tested by
`engine/tests/servers/test_backends.py` (22), `test_found_running.py` (6) and `core/test_priority.py` (8). Each test is
below, with the Rust test that holds its rule now (in `tests/rules/`, by module, or a unit test in `src/`) or why it
was dropped.

**Of 36 Python tests: 16 ported (3 of them in part), 20 not here.** Not here means the rule went with the redesign:
the docker and command backends (B6), the request files and the `stop` that worked without the service (A4), the
loose files (D13), or it belongs to another piece (the state machine, the fleet, the keepalive, the watchdog, the
settings). 43 tests in all here (40 run on Windows, 39 on Linux and macOS: all run on Linux too, in WSL's Ubuntu
22.04; macOS only compiles here); 22 hold rules the Python tests didn't (listed at the end).

The real-process tests run a stand-in server, `src/bin/fake_dedicated.rs` (the process part of
`tests/testkit/fake_dedicated.py`), built only with the `stand-in` feature, which the crate's own tests turn on. Every
wait is on a condition, looked at every 50 ms for up to 60 s; none is a fixed sleep.

## test_backends.py

| Python test | Rust test, or why not |
|---|---|
| `test_two_servers_run_crash_and_are_adopted` | **In part**, piece by piece: `launching::a_server_starts_in_its_folder_with_huragoks_environment_its_one_server_named_and_its_output_after_its_start_line`, `stopping::a_clean_stop_is_ctrl_break_on_windows_and_sigint_on_posix_and_the_server_stops_itself`, `launching::a_crash_while_running_is_reported_once_with_its_code`, `picking_up::a_running_server_is_picked_up_by_number_and_start_time_and_stopped_cleanly_after_huragoks_restart`. The backoff after the crash is the machine's (`superintendent` `failures::a_crash_backs_off_then_faults`); the whole program run end to end waits for the service, and the watchdog's summary and the dashboard row are theirs |
| `test_a_server_that_wont_start_faults_and_can_be_retried` | `launching::a_start_that_fails_at_once_comes_back_with_its_exit_code_and_its_consoles_last_lines`. FAULTED and its retry are the machine's (`failures::a_crash_backs_off_then_faults`, `failures::a_person_wins_over_the_cool_down`) |
| `test_stop_from_the_command_line_with_no_supervisor` | **Dropped (A4):** every command goes through the running service, which a command starts if it's down. The pieces it used are here: `Backend::pick_up` and `Backend::end` |
| `test_a_ctrl_break_helper_that_fails_still_ends_the_process` | `stopping::a_stop_that_cant_be_sent_is_said_and_the_kill_still_ends_the_server`: the helper failing is an `Err` (`Input::StopNotSent`), and the machine ends it at once (`superintendent` `stopping::a_stop_signal_that_cant_be_sent_ends_the_process_at_once`). The helper taking longer than `HELPER_WAIT` (10 s) takes the same path in the code; no test waits 10 s for it |
| `test_a_process_that_outlives_its_stop_stays_ours_and_the_stop_fails` | **In part, by construction:** `Backend::end` takes the server by `&mut` and returns `Err("couldn't end process …")` with the server still held, so it's never forgotten; no real process can be made to survive a kill for a test. The machine's side: `superintendent` `stopping::a_stop_that_leaves_the_process_running_isnt_called_a_stop` |
| `test_a_server_left_out_at_startup_keeps_its_record_and_is_picked_up_again` | **Moved:** `running-servers.json` is the `server_process` table now, keyed by the server's stable id (E1, D13), so a folder left out at one start never rewrites another server's row. Keeping the row while its process runs is the service's; picking it up is `picking_up::a_running_server_is_picked_up_by_number_and_start_time_and_stopped_cleanly_after_huragoks_restart` |
| `test_a_damaged_running_servers_file_reads_as_empty_and_is_written_whole` | **Dropped (D13):** no file; the database writes whole rows in transactions |
| `test_servers_start_outside_huragoks_job_object_when_windows_allows` | `backend::tests::servers_start_outside_huragoks_job_object_when_windows_allows` (the same decision: asked once, refused with "access denied", said once, never asked again). Also seen for real: the tests here run inside a job that refuses breakaway, and every launch took the fallback and said so (`harness::besides_the_job`) |
| `test_a_console_log_over_5_mb_is_rotated_as_the_server_starts_and_two_old_ones_kept` | **Reshaped (D13):** the database keeps each server's output (the service's `console` rows, 7 days), so the file is a spool emptied as each run starts: `console::the_console_log_is_emptied_as_each_run_starts_and_holds_that_run_alone` (an earlier build's `.1` and `.2` removed too), and with a real launch `console::a_launch_empties_first_and_the_server_writes_after_its_start_line`. Reading it into the database is the service's (`output::tests::*`, `crates/service/tests/rules/output.rs`) |
| `test_a_console_log_that_cant_be_rotated_is_added_to_and_the_server_still_starts` | `console::a_console_log_an_editor_holds_is_added_to_and_the_server_still_starts` (Windows: a handle sharing reading only) |
| `test_the_last_console_lines_reach_back_past_a_rotation` | **Reshaped:** an exit's lines are this run's alone (the run before is in the database): `console::the_last_console_lines_are_this_runs`, and with a real exit `picking_up::an_exit_is_said_with_this_runs_lines_alone` |
| `test_the_server_command_line` | `program::tests::the_command_line_is_dedicated_run_with_its_config_and_wine_only_for_a_windows_program_off_windows`, `program::tests::what_stops_the_program_running_here_is_said_with_what_to_do`, `launching::a_program_that_cant_be_run_fails_the_launch_and_says_why`. `[process] command` (a host's own command template) isn't carried: B6 keeps the process backend only, and nothing in the design asks for a template. Finding the program file (`server_program`) is the caller's, as part of the Reclaimer adapter |
| `test_reviving_a_server_without_a_process_to_watch_restarts_it` | **Dropped (B6):** the command backend |
| `test_a_start_command_called_off_is_ended` | **Dropped (B6):** the command backend |
| `test_the_keepalive_sees_a_hang_before_the_first_status_file` | **Not here:** the keepalive's. The machine's reading of it is `superintendent` `clocks::a_server_is_quiet_only_once_both_its_console_and_status_json_have_been_silent` |
| `test_a_servers_memory_counts_its_whole_tree_as_task_manager_does` | `memory::a_servers_memory_counts_its_whole_tree_as_task_manager_does` (`ProcessTable::with_memory`, `tree_memory_mb`: each process's resident set, added up over `ProcessTable::tree`; carried 4 December 2026, as decided that day, so the watchdog's memory case is measured) |
| `test_servers_stopped_as_huragok_closes_arent_taken_for_crashes` | **Moved:** "stop Huragok" leaves the servers running (A1, Q12), and stopping everything is the fleet's, with the machine's `Mode::StoppingAll` (`superintendent` `stopping::nothing_starts_again_while_everything_is_stopping`) |
| `test_stopping_every_server_goes_on_past_one_that_wont_end` | **Moved:** the fleet's. `Backend::end` answers each server on its own, so one that won't end never stops the next |
| `test_a_start_command_that_leaves_the_server_in_the_background_is_done_at_once` | **Dropped (B6):** the command backend. Its lesson, output to a file and never a pipe, is how every launch here works |
| `test_a_process_is_ours_with_its_start_time_a_second_or_two_out` | `picking_up::a_process_is_the_same_one_with_its_start_time_a_second_or_two_out_never_three` (the lock's half is the service's) |
| `test_the_default_docker_service_keeps_its_number_as_folders_come_and_go` | **Dropped (B6):** docker |
| `test_the_host_commands_start_a_server_with_huragoks_environment_as_it_is` | **Dropped (B6)** with the command backend; its rule, Huragok's environment as it is with `RECLAIMER_DEDICATED_ONLY` on top, is held for the process backend by `launching::a_server_starts_in_its_folder_with_huragoks_environment_its_one_server_named_and_its_output_after_its_start_line` |

## test_found_running.py

All six are the state machine's or the supervision reader's; `crates/superintendent/PORTED.md` has each. The one
piece that touches processes, "the supervisor in supervision.json counts only while it runs and is the program", needs
the program's name or command line from the process table: it goes with the supervision reader (`ProcessTable` gives
it the number, the start time and the birth).

## test_priority.py

| Python test | Rust test, or why not |
|---|---|
| `test_every_process_in_a_servers_tree_is_set_and_new_ones_are_found` | `priority::every_process_in_a_servers_tree_is_set_and_new_ones_are_found`, on a server launched for real (its tree: `dedicated`, its worker, and on Windows the console host of its hidden console, as the real server's). On Linux every thread of every process too (a nice value is a thread's there: a Python bug, below), and the
tree is processes only (Linux's table lists threads beside them). Read robustly, after the macOS runner once read nice
as "high" where +5 was set: no exact process counts, every level read back one process at a time (one that has gone is left out), waited on as a condition, and a nice value read as the nearest level at or below it (`priority::a_nice_value_reads_as_the_nearest_level_at_or_below_it`; rustix tells a nice of -1 from a failure) |
| `test_windows_gives_high_to_a_realtime_it_wont_allow_and_says_why` | `priority::windows_gives_high_to_a_realtime_it_wont_allow_and_says_why` (ran here: not elevated) |
| `test_the_keeper_says_each_outcome_once_a_run` | `priority::the_keeper_says_each_outcome_once_a_run` |
| `test_the_keeper_looks_in_a_thread_and_not_too_often` | `priority::the_keeper_looks_at_most_every_five_seconds`. The thread is the caller's now: the keeper is plain blocking code, and the crate's docs say to call it off the event loop |
| `test_high_unless_settings_toml_says_otherwise` | **In part:** `priority::high_is_the_default_and_each_level_has_its_word_and_its_label`. Reading the setting is the settings piece's |
| `test_a_server_run_by_huragok_is_kept_at_its_priority` | `priority::every_process_in_a_servers_tree_is_set_and_new_ones_are_found` (launched, kept, its words) and `priority::off_leaves_a_server_as_it_starts_and_shows_nothing` |
| `test_one_servers_own_priority_from_its_page` | **Not here:** the settings and the GUI |
| `test_check_names_each_servers_priority` | **Not here:** `check`. Its warning is `Priority::unavailable` |

## Rules with no Python test before

- `launching::the_stats_relay_is_passed_in_the_environment_never_written_into_the_servers_files` (B1)
- `launching::a_server_outlives_the_backend_and_the_huragok_that_started_it` (A1)
- `launching::a_crash_while_running_is_reported_once_with_its_code`
- `stopping::sigint_goes_to_dedicated_alone_never_its_whole_group` (Linux and macOS: 0.10.11)
- `stopping::a_server_that_ignores_its_stop_is_ended_after_the_timeout`
- `stopping::a_kill_ends_the_whole_process_tree`
- `stopping::a_number_another_process_has_now_is_never_stopped_or_killed` (X3)
- `stopping::what_a_dedicated_that_ended_left_behind_is_told_to_end` (Linux and macOS; a Python bug, below)
- `picking_up::a_server_whose_process_has_gone_isnt_picked_up`
- `picking_up::a_zombie_counts_as_dead` (Linux and macOS)
- `console::a_console_log_huragok_or_a_leftover_server_has_open_is_still_emptied` (Windows' share flags; a Python
  near miss, below)
- `console::the_start_line_is_the_one_the_superintendent_knows`
- `ports::the_socket_table_shows_a_listening_tcp_port_and_a_bound_udp_port_until_they_close`,
  `ports::where_the_table_cant_be_read_a_bind_answers_at_once`,
  `ports::the_port_watch_reads_the_table_at_most_once_a_second_for_every_server`,
  `ports::checking_stopped_servers_ports_never_waits_on_a_connect`, and the unit test
  `ports::tests::linuxs_tables_give_listening_tcp_ports_and_every_bound_udp_port`
- `priority::off_leaves_a_server_as_it_starts_and_shows_nothing`,
  `priority::a_nice_value_reads_as_the_nearest_level_at_or_below_it`
- `program::tests::a_windows_program_is_known_by_its_mz_bytes_and_its_name`,
  `program::tests::a_signal_is_said_in_words_and_a_mac_names_its_quarantine_for_an_early_signal_9`
- `backend::tests::the_helper_needs_a_process_number`

## Bugs and near misses in the Python version, fixed here

- **On Linux the priority reaches only each process's first thread.** `core/priority.py:84` sets `process.nice()`,
  which is `setpriority(PRIO_PROCESS, pid)`, and Linux keeps a nice value for each thread: only the thread numbered
  as the process moves (checked in WSL's Ubuntu 22.04: the main thread at 5, the other still at 0). The game's
  threads started before the first look stay at normal, so "High" barely applied to a Linux server. Here every thread
  of every process is set (`ProcessTable::threads`).
- **A crashed server's leftovers keep its port** (Linux and macOS). `backends.py:715` `_end_leftovers` runs only in
  `stop()`; `forget()` (`backends.py:752`), which a crash goes through, never calls it. A game worker that outlives a
  crashed `dedicated` keeps the port, and since 0.7.0 a server never starts onto a taken port, so it waits. Here every
  exit Huragok sees ends what's left in the group.
- **The server's own console handle doesn't share deleting** (Windows, near miss). The readers open the log with
  every share flag (`logs.py:343-366`), but the handle the server is given is Python's `open("ab")`
  (`backends.py:652`), which shares reading and writing only. A process of the run before still holding it (the case
  `rotate_console`'s docstring names) makes the next start's rotation fail; the start goes on, appending. Here the
  server's handle shares writing and deleting too, so the next start empties the spool all the same.
- **A kill by number alone** (latent). `kill_tree(managed.pid)` (`backends.py:86`, called at `:738`) doesn't look at
  the start time, so a number reused meanwhile by another process would be ended. Here the tree is ended only if its
  root is still the same process, and on Windows each process is checked on its handle before it's ended.
- Smaller: `last_lines` (`backends.py:118-128`) returns the line cut by the 256 KiB tail's start as if it were
  whole; here it's left out.

## Behaviour that changed with the redesign

- **The backend times nothing.** The machine sends `Stop`, waits its `stop_timeout`, then sends `Kill`
  (`superintendent` docs). `Backend::end` does all three for a caller with nothing else timing it.
- **No `running-servers.json`:** the service keeps `server_process` from `Server::process` and hands each row to
  `Backend::pick_up`.
- **The exit's last lines** (40) come with the exit, as `Input::Exited` needs, together with the "maybe why" lines
  the Python manager logged (`server.py:962-970`) and the leftovers note.
- **The priority keeper is plain blocking code** (no thread of its own), one per server, and takes one shared look
  at the process table.
- **A port closed is a condition, not an instant** (in the tests): on Linux a process being started has a copy of
  every descriptor from its fork until its exec, close-on-exec ones too, so a socket another thread has just closed
  can stay in the table for a moment. The tests wait until the system lets go; a port read as taken for that moment
  only makes a start wait a tick.
- **Ports where the table can't be read** (macOS) are tried with a bind, for TCP too; Python connected, in a thread.
  A bind answers at once.
- **POSIX servers get a process group of their own** (`process_group(0)`), not a session: `setsid` on a `Command` is
  still unstable. With nothing to read and output to a file, a server never touches a terminal, and a terminal's
  Ctrl+C or hang-up reaches only the group in front. A systemd unit running the service needs `KillMode=process`, or
  stopping the service ends the servers in its cgroup.
