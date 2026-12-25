# What was ported from the Python version, and what wasn't

The spec is the Python version's tests in `supervisor/engine/tests/servers/`: `test_server.py` (60),
`test_found_running.py` (6), `test_stop_everything.py` (2) and `test_console_restart.py` (4), 72 in all. Each one is
below, with the Rust test that holds its rule now (in `tests/rules/`, by module) or why it was dropped.

**62 ported, 10 dropped.** Dropped means the rule belongs to another piece or went with the redesign: the docker,
command and attach backends (B6), the request files (A4), the rename that no longer exists (E1, D14), or a check that
runs outside the machine now. 26 more tests hold rules the Python tests didn't (listed at the end). 88 in all.

## test_server.py

| Python test | Rust test, or why not |
|---|---|
| `test_a_wanted_server_is_started_and_is_up_once_rcon_signs_in` | `starting::a_wanted_server_is_started_and_is_up_once_its_console_signs_in` |
| `test_the_countdown_ladder_warns_then_restarts` | `countdowns::the_countdown_ladder_warns_then_restarts` |
| `test_a_row_lists_each_player_apart` | **Dropped:** the player list is the live picture's and the GUI's. The machine only counts players |
| `test_cancel_and_the_empty_shortcut` | `countdowns::a_cancelled_shutdown_tells_players_and_keeps_it_running`, `countdowns::everyone_leaving_during_a_countdown_ends_it_after_empty_seconds`, `countdowns::nobody_on_means_no_countdown` |
| `test_a_crash_backs_off_then_faults` | `failures::a_crash_backs_off_then_faults` |
| `test_a_ban_list_the_program_cant_read_is_named_as_the_cause` | `failures::a_ban_list_the_program_cant_read_is_named_as_the_cause_once` |
| `test_known_cause_reads_the_programs_own_line` | `words::known_cause_reads_the_programs_own_line` |
| `test_check_reads_a_ban_list_as_the_program_would` | **Dropped:** `content/gamefiles.py`'s check of a ban list, not the server manager |
| `test_a_record_that_cant_be_written_never_counts_a_crash_twice` | `failures::a_crash_is_counted_once_however_many_ticks_follow_and_every_save_is_whole`. A save is an effect now, always the whole row. Saying a failed write once is the database writer's |
| `test_faulted_is_a_pause_one_more_try_after_each_cool_down` | `failures::faulted_is_a_pause_with_one_more_try_after_each_cool_down` |
| `test_a_person_wins_over_the_cool_down` | `failures::a_person_wins_over_the_cool_down` |
| `test_without_cool_downs_faulted_waits_for_a_person` | `failures::without_cool_downs_faulted_waits_for_a_person` |
| `test_cool_downs_are_whole_minutes` | `words::cool_downs_are_whole_minutes` (`Config::problems`; the types a TOML value can have are the settings piece's) |
| `test_a_failed_start_command_counts_as_a_failure` | `failures::a_failed_start_command_counts_as_a_failure` |
| `test_a_start_that_exits_sends_its_console_from_that_start` | `failures::a_start_that_exits_sends_its_console_from_that_start` |
| `test_many_automatic_restarts_are_counted_and_said_but_never_stopped` | `countdowns::many_automatic_restarts_are_counted_and_said_but_never_stopped` |
| `test_a_daily_restart_is_skipped_for_a_server_restarted_lately` | `daily::a_daily_restart_is_skipped_for_a_server_restarted_lately` |
| `test_the_daily_restart_fires_once_in_its_window` | `daily::the_daily_restart_fires_once_in_its_window` |
| `test_a_daily_restart_close_to_midnight_is_still_due_just_after_it` | `daily::a_daily_restart_close_to_midnight_is_still_due_just_after_it` |
| `test_a_running_server_is_adopted_not_restarted` | `starting::a_running_server_is_adopted_not_restarted` |
| `test_a_server_running_elsewhere_is_external` | `elsewhere::a_server_running_elsewhere_is_external` |
| `test_a_copy_whose_original_holds_its_port_waits_and_is_never_taken_for_it` | `elsewhere::a_copy_whose_original_holds_its_port_waits_and_is_never_taken_for_it` |
| `test_a_server_waits_for_what_it_lacks_and_starts_once_it_has_it` | `starting::a_server_waits_for_what_it_lacks_and_starts_once_it_has_it` |
| `test_a_mistake_in_the_check_before_a_start_never_keeps_a_server_down` | **Dropped (moved):** the check runs outside the machine and says `Input::Lacks`. Its contract (a check that fails says `None`) is in the crate's docs; its test goes with the checker |
| `test_a_planned_restart_waits_for_the_game_then_gives_short_notice` | `countdowns::a_planned_restart_waits_for_the_game_then_gives_short_notice` |
| `test_a_restart_after_the_game_tells_players_its_own_words_and_an_empty_server_restarts_now` | `countdowns::a_restart_after_the_game_tells_players_its_own_words_and_an_empty_server_restarts_now` |
| `test_an_admins_restart_warns_everyone_and_isnt_counted_as_automatic` | `countdowns::an_admins_restart_warns_everyone_and_isnt_counted_as_automatic` |
| `test_a_countdown_of_a_persons_own_length_says_its_seconds_too` | `words::a_countdown_says_its_length_and_its_reason_the_way_players_read_it` (a table) |
| `test_an_admins_own_countdown_warns_at_the_usual_steps_below_it` | `countdowns::an_admins_own_countdown_warns_at_the_usual_steps_below_it` |
| `test_an_admins_restart_after_the_game_isnt_counted_as_automatic` | `countdowns::an_admins_restart_after_the_game_isnt_counted_as_automatic` |
| `test_a_restart_now_replaces_one_planned_after_the_game` | `countdowns::a_restart_now_replaces_one_planned_after_the_game` |
| `test_a_job_runs_while_the_server_is_stopped` | `jobs::a_job_runs_while_the_server_is_stopped` |
| `test_records_and_helpers` | `words::the_record_starts_empty_and_the_defaults_are_the_python_versions`, `words::the_next_daily_restart_is_today_until_its_time_then_tomorrow`, and its `warning_text` lines in `words::a_countdown_says_its_length_and_its_reason_the_way_players_read_it`. Saving and loading the record is the `db` crate's |
| `test_a_tick_with_stopped_servers_never_waits_on_their_ports` | `starting::a_wanted_server_whose_ports_arent_known_yet_is_never_started`. Never blocking is the port watch's: the machine has no I/O to wait on |
| `test_the_daily_restart_joins_a_restart_already_planned_for_after_the_game` | `daily::the_daily_restart_joins_a_restart_already_planned_for_after_the_game` |
| `test_the_daily_restart_waits_for_the_game_to_end` | `daily::the_daily_restart_waits_for_the_game_to_end` |
| `test_a_restart_after_the_game_has_no_time_limit` | `countdowns::a_restart_after_the_game_has_no_time_limit` |
| `test_after_a_crash_the_new_runs_first_lobby_isnt_the_planned_games_end` | `countdowns::after_a_crash_the_new_runs_first_lobby_isnt_the_planned_games_end` |
| `test_a_job_that_adds_itself_back_doesnt_keep_the_server_stopped` | `jobs::a_job_that_adds_itself_back_doesnt_keep_the_server_stopped` |
| `test_a_job_that_hangs_is_given_up_on_and_a_stop_calls_the_jobs_off` | `jobs::a_job_that_hangs_is_given_up_on_and_a_stop_calls_the_jobs_off` |
| `test_a_stop_that_leaves_the_process_running_isnt_called_a_stop` | `stopping::a_stop_that_leaves_the_process_running_isnt_called_a_stop` |
| `test_a_malformed_request_is_answered_and_the_fleet_carries_on` | **Dropped:** request files are gone (A4: commands reach the running service). Booting once is by construction: `Manager::new` is the only boot |
| `test_replies_nobody_picked_up_are_cleared_after_an_hour` | **Dropped:** the mailbox is gone (A4) |
| `test_the_first_server_found_while_running_is_booted` | `starting::a_server_found_while_huragok_runs_is_booted_like_the_rest` |
| `test_restarting_every_server_leaves_the_stopped_ones_alone` | `stopping::restarting_every_server_leaves_the_stopped_ones_alone` (`Restart::if_running`, which the fleet sets for "all") |
| `test_a_server_is_found_by_name_before_its_place_in_the_list` | **Dropped:** the fleet's lookup, not this crate (and X10: a name is never a key) |
| `test_a_stop_during_the_restart_command_is_honoured_and_many_restarts_still_restart` | **Dropped (B6):** the command backend's restart command. "Many restarts still restart" is held by `countdowns::many_automatic_restarts_are_counted_and_said_but_never_stopped` |
| `test_without_a_process_to_watch_a_hung_server_is_restarted_not_just_started` | **Dropped (B6):** docker and command only |
| `test_a_dropped_console_isnt_a_crash_while_status_json_is_written_once_a_minute` (command, docker) | `clocks::a_dropped_console_and_a_quiet_status_file_are_never_a_crash_while_its_process_runs`. The backends went (B6); the rule (X1) is held for the process backend |
| `test_an_attached_server_whose_console_drops_is_still_watched_while_status_json_is_fresh` | `elsewhere::an_external_server_whose_console_drops_is_still_watched_while_its_port_is_held`. Attach went (B6); the rule is held for a server started some other way |
| `test_the_clock_being_set_doesnt_fail_a_start_or_change_a_wait` | `clocks::the_clock_being_set_doesnt_fail_a_start_or_change_a_wait` |
| `test_a_daily_restart_in_the_hour_the_clocks_skip_still_happens` | `clocks::a_daily_restart_in_the_hour_the_clocks_skip_still_happens`. It needed `time.tzset`, so it never ran on Windows; with a POSIX TZ string it runs everywhere |
| `test_a_good_run_clears_the_failures_before_it` | `failures::a_good_run_clears_the_failures_before_it` |
| `test_failures_climb_the_backoff_ladder_then_fault` (2 cases) | `failures::failures_climb_the_backoff_ladder_then_fault` (the same table) |
| `test_a_restart_asked_during_a_failed_starts_clean_up_isnt_announced_as_one` | `failures::a_restart_asked_during_a_failed_starts_clean_up_isnt_announced_as_one` |
| `test_a_server_whose_players_arent_read_yet_isnt_taken_for_empty` | `countdowns::a_server_whose_players_arent_read_yet_isnt_taken_for_empty` |
| `test_a_faulted_server_with_only_a_restart_command_tries_again_by_restarting` | **Dropped (B6):** the restart-only command backend |
| `test_a_cancelled_restart_doesnt_count_towards_the_hourly_budget` | `countdowns::a_cancelled_restart_isnt_counted_among_the_automatic_ones` |
| `test_a_crash_the_program_restarts_by_itself_doesnt_end_the_planned_game` | `countdowns::a_crash_the_program_restarts_by_itself_doesnt_end_the_planned_game` |
| `test_faulted_and_its_next_try_outlast_huragoks_own_restart` | `failures::faulted_and_its_next_try_outlast_huragoks_own_restart` |

## test_found_running.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_supervisor_named_in_supervision_json_counts_only_while_it_runs_and_is_the_program` | **In part:** `elsewhere::its_own_supervisor_counts_only_when_it_isnt_the_process_huragok_runs`. Reading the file, and telling the program's process (or wine's) from another program's, moves to the supervision reader, with its test |
| `test_a_server_whose_own_supervisor_runs_is_watched_not_started_again` | `elsewhere::a_server_whose_own_supervisor_runs_is_watched_not_started_again` |
| `test_a_game_port_taken_on_this_pc_keeps_it_waiting` | `elsewhere::a_game_port_taken_on_this_pc_keeps_it_waiting` |
| `test_a_stopped_server_never_waits_on_its_game_port` | `elsewhere::a_stopped_server_never_waits_on_its_game_port` |
| `test_a_server_renamed_while_it_ran_isnt_started_again_under_its_old_name` | **Dropped (E1, D14):** a server is known by its stats key. A rename changes only `servers.name`, and the launcher reads the current name at each start, so the machine never sees one |
| `test_a_game_that_keeps_crashing_is_warned_about` | `elsewhere::a_game_that_keeps_crashing_is_warned_about`. The count is an input now and the warning an event (`Event::CrashLoop`), not the warnings catalogue's |

## test_stop_everything.py

| Python test | Rust test |
|---|---|
| `test_nothing_starts_again_while_everything_is_stopping` | `stopping::nothing_starts_again_while_everything_is_stopping` |
| `test_a_faulted_servers_try_waits_and_nothing_starts_in_huragoks_last_moments` | `stopping::a_faulted_servers_try_waits_and_nothing_starts_in_huragoks_last_moments` |

## test_console_restart.py

| Python test | Rust test |
|---|---|
| `test_an_update_restarts_a_server_started_elsewhere_through_its_console_after_its_game` | `elsewhere::an_update_restarts_a_server_started_elsewhere_through_its_console_after_its_game` |
| `test_nobody_on_it_restarts_through_its_console_at_once_without_a_word` | `elsewhere::nobody_on_it_restarts_through_its_console_at_once_without_a_word` |
| `test_a_console_restart_is_called_off_when_huragok_stops_and_never_without_a_console` | `elsewhere::a_console_restart_is_called_off_when_huragok_stops_and_never_without_a_console` |
| `test_a_server_huragok_started_restarts_as_ever_whatever_console_says` | `elsewhere::a_server_huragok_started_restarts_as_ever_whatever_console_says` |

## Rules with no Python test before

- `starting::a_start_never_goes_onto_a_port_that_is_taken` (a Python bug, below)
- `starting::a_server_with_no_console_is_up_once_its_status_json_is_written_by_this_run`
- `starting::a_refused_console_is_up_all_the_same_and_says_why`
- `failures::a_start_that_never_answers_is_ended_after_five_seconds_of_asking`
- `countdowns::only_the_last_hours_automatic_restarts_are_kept` (X5)
- `countdowns::a_finished_for_another_game_doesnt_end_the_one_being_played` (0.9.18)
- `countdowns::a_restart_of_its_game_over_the_console_is_answered_once_the_console_replies`
- `countdowns::call_off_cancels_only_the_restart_planned_for_that_reason`
- `elsewhere::readings_from_before_its_own_exit_are_never_trusted` (X3)
- `elsewhere::a_faulted_servers_try_never_starts_a_second_copy_onto_its_port` (X3, a Python bug)
- `clocks::the_clock_being_set_doesnt_move_a_faulted_cool_down` (X11, a Python bug)
- `clocks::a_daily_restart_in_the_hour_the_clocks_repeat_fires_once` (X11)
- `clocks::a_server_is_quiet_only_once_both_its_console_and_status_json_have_been_silent` (X1)
- `jobs::a_job_taken_back_before_it_runs_doesnt_run`
- `stopping::a_stop_waits_for_its_last_chat_line_three_seconds_at_most` (§5)
- `stopping::a_clean_stop_that_isnt_obeyed_ends_the_process_after_stop_timeout`
- `stopping::a_stop_signal_that_cant_be_sent_ends_the_process_at_once`
- `stopping::a_stop_asked_while_the_start_is_on_its_way_stops_it_once_it_has_started`
- `stopping::a_quit_stops_it_over_its_console_and_it_stays_stopped`
- `words::lengths_of_time_are_said_the_way_the_host_reads_them`, `words::exit_codes_and_signals_are_said_in_words`,
  `words::daily_times_are_read_on_the_24_hour_clock`, `words::every_phase_has_a_face_in_the_lore`

## Bugs in the Python version, fixed here

- **A start can go onto a taken port** (X3). `server.py:1349-1354`: S on a server WAITING for its port goes straight to
  `launch`, which never looks at the ports again. The same for a backoff's next try (`server.py:864-865`) and
  FAULTED's (`server.py:1115`): a copy started by hand during a cool-down gets a second one started beside it. Here
  every start goes one way, and looks first.
- **The FAULTED cool-down is waited on the wall clock** (X11). `server.py:1096` compares `time.time()`: setting the
  clock forward an hour ends a half-hour cool-down at once. Here `retry_at` is still stored on the wall clock, and
  waited on the monotonic one.
- **Readings from before its own exit** (latent). The port table and status.json are read without regard to when
  Huragok's own process ended (`server.py:494-519, 543-548`), so a look taken just before a stop, with its fresh
  status.json, reads as "started some other way". Python gets away with it on timing. Here a reading counts only if
  it was taken after the exit (`Effect::Look` asks for a new one).
- Smaller: the start's "took" and the uptime use the wall clock (`server.py:359, 695`); the "now" line checks
  `len(state.players)`, which can be the last run's before the players are read (`server.py:1178`).

## Behaviour that changed with the redesign

- **Phases:** `restarting` (the command backend's restart) and `offline` (attach) are gone (B6). `Launch` now means
  "the start is sent, not confirmed yet".
- **The stop is timed by the machine:** a clean stop, the process ended after `stop_timeout` (5 s for a start that
  never answered), unstoppable 10 s later. The backend only sends what it's told and says when the process exits.
- **Jobs** run one at a time, each timed by the machine (20 minutes, as before); the runner only runs them.
- **What it lacks** (game files) is said to it (`Input::Lacks`) instead of asked every 30 s.
- **"Is this status.json its own?"** uses 150 s, the same `FRESH` as everywhere else, instead of 120 s.
- **Nobody on** said by a refresh (`Players(0)`) sets off a planned restart too; Python waited for a leave event.
- A process of its own found while it's watched as external is picked up (Python kept calling it external).
- `server.starting` and `server.stopped` come from the machine (they were the backend's), and the crash-loop warning
  is `server.crash_loop` / `server.crash_loop_over`. The restarts it counts (F1's alert at 6 in an hour, the
  watchdog's `server.restart_loop`) are its automatic ones and its crashes' (decided 22 December 2026);
  its own `server.many_restarts`, a second warning at the 7th that nothing read, is gone.

## Words that changed (everything else is the Python version's, word for word)

Players' lines are unchanged: they all come from `lore::callout` (`countdown`, `now`, `after game`, `cancelled`), and
an update's own line comes through `Restart::tell`.

- The window's keys are gone (D10): the countdown's detail no longer ends "[K] cancels it"; "[S] starts it now"
  is "starting it tries now"; "FAULTED - [S] to retry" is "FAULTED - start it to retry"; "(V shows why each one
  happened)" is "(its history says why each one happened)".
- No faulted file (D13): "Details and the last lines of its output: logs/faulted-<server>.txt. … S starts it at
  once." is "Details and the last lines of its output are in its history. Fix the cause if they show one; starting
  it tries at once." The report itself is `Event::Faulted`; the service adds the console's last lines. Its "What to
  do" line no longer names the window or the launcher, and "Its folder" and "Its console" are the service's to add.
- A failed job: "<job> went wrong; starting it anyway: <error>" (Python logged the traceback after it).
- New lines: "its game runs again: no more crashes in a row"; "a start answered late: it failed (…)". The
  crash-loop line is the warnings catalogue's text, said as a log line. "`dedicated` didn't stop cleanly; ending
  it" moved from the backend, unchanged.
- A start that has to wait answers "waiting to start: <why>" instead of "starting" (the bug above).
- Answers that named a backend ("backend = docker can't stop servers") are gone (B6).
- Colours follow the lore's VISR: countdowns and stops are magenta ("restarts and countdowns"); the Python window
  showed them yellow.

## Not carried here, on purpose

- `min_uptime_seconds` is the watchdog's (a new run settling before its memory and frame cases count).
- The "maybe why" after an exit (a signal in words for the host, macOS's quarantine) needs the platform and the
  program file: the process backend says it.
- `say` and typed console commands (and ODST's refusals) go straight to the console; `set_autostart` and the other
  settings are the settings piece's, which sends a new `Config`.
- The dashboard row's player names, map, ballot, latency, health and "restarts in 24 h" are the live picture's, the
  watchdog's and the events table's.

## Restart safety (D41): behaviour from ONI RCON's spec, not the Python version

From `design/oni-rcon/05` ("Restart command", "RESTART SERVER: now, or after this game", "Saving the game before a
restart"), as the ONI RCON package's D37 and P1-P3 decided it (`design/oni-rcon/12-decisions.md`); the design note is
`design/restart-safety.md`. Tests in `tests/rules/safety.rs`; the end-to-end one in `huragok`'s `tests/service.rs`.

- **`dedicated check` before a running server is stopped** ([`Effect::Check`], P1): at the end of its countdown,
  before the save and the stop; a failure leaves it running (`server.check_failed`, the Superintendent's alert; an
  automatic restart that didn't happen isn't counted; players warned of it are told it's off). One that doesn't
  answer within `CHECK_WAIT` counts as failed. Only a restart of a server Huragok started: a stop, a restart of its game
  alone and a restart through its own console don't stop its process. The check is of that server alone, as its start
  runs it (`RECLAIMER_DEDICATED_ONLY`), and the ports it holds while it runs, which 0.10.15's check names in use, don't
  count (`process::read_check`; the hands-on takeover test, 24 December 2026, found every restart of a running 0.10.15
  server refused so).
- **`state save` before the stop** (P2): `SAVE_WAIT` for "on disk" (its reply, or its `saved` event); a refusal is
  tried once more `SAVE_RETRY` later; a command with no reply is never sent again (P4, E2's rule): its `saved` is
  listened for `SAVE_RETRY` more. Then the restart goes ahead, `server.save_lost`. Skipped (said) with no console or
  a program before 0.10.3 (`Input::Saves`).
- **The phase rule** (P3) for a restart after the game, with its no-phase fallback (wait for the server to empty);
  Huragok's own findings stand inside it: a `finished` for another game (0.9.18) and the first lobby after its game
  crashed (audit 2026-11, 8.3) aren't the end it waits for.
- **A dropped link calls off a restart planned after the game** (`server.plan_dropped`): restarting it once it's back
  would drop everyone a second time. A restart for when it's empty stays (it drops nobody).
- **Players told** when a restart after the game is set, called off (new: "The restart planned after this game has
  been called off.") and happening.

Kept from Huragok: the process-tree stop (Ctrl+Break or SIGINT, then the whole tree ended), its timing, and the
countdown ladder.
