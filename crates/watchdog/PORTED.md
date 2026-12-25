# What was ported from the Python version, and what wasn't

The spec is every Python test of `servers/watchdog.py`, `servers/keepalive.py` and `servers/statusclient.py` (and
`read_status` in `servers/logs.py`): `engine/tests/servers/test_watchdog.py` (18), `test_statusclient.py` (6), the
watchdog's tests in `test_r010_logs.py` (7) and `games/test_odst.py` (1), the keepalive's in `servers/test_backends.py`
(1), `test_surfaces.py` (3) and `test_huragok.py` (1), the watchdog's in `test_huragok.py` (3), status.json's in
`servers/test_logs.py` (1), the health line's in `discordbot/test_a_real_fleet.py` (1) and `servers/test_backends.py`
(a line of a larger test), the whole-tree memory test in `servers/test_backends.py` (1), and the settings tests that
name `[watchdog]` or `[keepalive]` (`core/test_settings.py`, 4; `commandline/test_cli.py`, 1). 49 in all.

**40 ported, 9 dropped.** Dropped means the rule went with the redesign (D7: Python's settings files aren't carried
over), or belongs to another piece (the log reader already holds two; the process backend measures memory; the service
picks a server's console). 34 more tests hold rules the Python tests didn't (listed at the end). 80 in all, every one
also run on Linux (WSL's Ubuntu 22.04). Test names are in `tests/rules/`, by module.

## test_watchdog.py

| Python test | Rust test, or why not |
|---|---|
| `test_a_dead_server_lets_players_in_and_drops_them_so_nobody_joins` | `no_joins::a_dead_server_lets_players_in_and_drops_them_so_nobody_joins` |
| `test_players_the_console_let_in_who_stay_have_joined` | `no_joins::players_the_console_let_in_who_stay_have_joined` |
| `test_a_late_join_counts_from_the_players_own_connection` | `no_joins::a_late_join_counts_from_the_players_own_connection` |
| `test_a_leave_the_console_missed_or_a_second_admission_ends_the_first` | `no_joins::a_leave_the_console_missed_or_a_second_admission_ends_the_first` |
| `test_the_logs_roster_line_is_a_join_at_once` | `no_joins::the_logs_roster_line_is_a_join_at_once` |
| `test_stuck_after_a_game_from_the_servers_state` | `cases::stuck_after_a_game_is_judged_only_on_a_fresh_console_picture` |
| `test_a_full_roster_frozen_with_the_console_away_doesnt_explain_no_joins` | `no_joins::a_full_roster_frozen_with_the_console_away_doesnt_explain_no_joins` |
| `test_the_minute_timer_measures_memory_and_acts` | `cases::memory_measured_each_minute_restarts_it_after_the_game_once_it_has_grown` (the minute is a call; the timer is the service's) |
| `test_it_doesnt_restart_twice_and_only_actnow_replaces_a_plan` | `acting::it_doesnt_restart_twice_and_only_actnow_replaces_a_plan` |
| `test_a_death_seen_during_a_countdown_that_was_called_off_still_restarts_it` | `acting::a_death_seen_during_a_countdown_that_was_called_off_still_restarts_it`, and with a real manager `acting::a_death_during_a_real_countdown_that_is_called_off_restarts_it_once` |
| `test_a_death_seen_during_a_countdown_that_ended_in_a_stop_doesnt_start_it_again` | `acting::a_death_seen_during_a_countdown_that_ended_in_a_stop_doesnt_start_it_again` |
| `test_four_dead_servers_in_an_hour_are_four_restarts` | `acting::four_dead_servers_in_an_hour_are_four_restarts` (with a real `superintendent::Manager`) |
| `test_a_roster_loss_in_the_log_file_reaches_the_watchdog` | `cases::a_roster_loss_read_from_its_log_line_is_dead`, `acting::a_dropped_roster_restarts_it_now_with_no_warning_as_nobody_is_left_to_warn` (the file to the line is `serverlog`'s `reader::a_roster_loss_in_the_log_file_arrives_from_the_reader`) |
| `test_a_say_that_reads_like_a_roster_loss_restarts_nothing` | **Dropped (moved):** `serverlog`'s `reader::a_say_that_reads_like_a_roster_loss_is_only_a_command`: a typed `say` never becomes a `RosterLost`, so nothing reaches the watchdog |
| `test_a_player_connecting_reaches_the_bus_and_the_lines_after_them_too` | **Dropped (moved):** `serverlog`'s `reader::a_player_connecting_and_every_line_after_them_arrive` |
| `test_a_fresh_runs_frames_and_memory_dont_count_till_it_settles` | `cases::a_fresh_runs_frames_and_memory_dont_count_till_it_settles` |
| `test_memory_over_the_limit_from_the_start_is_said_not_restarted` | `cases::memory_over_the_limit_from_the_start_is_said_not_restarted` |
| `test_memory_only_warns_unless_turned_on` | `cases::memory_only_warns_unless_turned_on` |

## test_r010_logs.py and games/test_odst.py (the watchdog's)

| Python test | Rust test |
|---|---|
| `test_a_dead_010_server_lets_players_in_and_drops_them` | `no_joins::a_dead_010_server_lets_players_in_and_drops_them` |
| `test_players_who_connect_and_are_never_let_in_are_failed_joins` | `no_joins::players_who_connect_and_are_never_let_in_are_failed_joins` |
| `test_players_let_in_who_stay_have_joined_with_the_console_there_or_not` | `no_joins::players_let_in_who_stay_have_joined_with_the_console_there_or_not` (its count of admissions kept is internal now; what it means, one stay each, is the leave test above) |
| `test_a_look_at_the_servers_mods_is_no_try_to_get_in` | `no_joins::a_look_at_the_servers_mods_is_no_try_to_get_in` |
| `test_a_player_trying_again_and_again_is_one_player` | `no_joins::a_player_trying_again_and_again_is_one_player` |
| `test_the_three_restarts_of_7_november_were_players_getting_in` | `no_joins::the_three_restarts_of_7_november_were_players_getting_in` (the lines read by `serverlog::parse_log_line` as 0.10.9's, then `Heard::from_log`) |
| `test_an_address_without_its_port` | `no_joins::an_address_without_its_port` (a table) |
| `games/test_odst.py::test_the_console_join_event_is_a_join` | `no_joins::the_console_join_event_is_a_join_even_where_odsts_log_says_nothing`; that the console's `join` is taken at all: `no_joins::the_consoles_join_and_leave_events_are_read_as_admissions_and_leaves` |

## The keepalive (test_backends.py, test_surfaces.py, test_huragok.py)

| Python test | Rust test |
|---|---|
| `test_backends.py::test_the_keepalive_sees_a_hang_before_the_first_status_file` | `keepalive::the_keepalive_sees_a_hang_before_the_first_status_file` (its numbers times three: 60 s is under what 0.10.9 can be judged by now, X2) |
| `test_surfaces.py::test_keepalive_notices_a_server_answering_again` | `keepalive::the_keepalive_notices_a_server_answering_again` |
| `test_surfaces.py::test_keepalive_gives_each_run_its_own_time_and_restarts_a_new_run_that_freezes` | `keepalive::the_keepalive_gives_each_run_its_own_time_and_restarts_a_new_run_that_freezes` |
| `test_surfaces.py::test_keepalive_says_when_it_cant_restart_a_server` | `keepalive::the_keepalive_says_when_it_cant_restart_a_server` (the manager's refusal, handed back) |
| `test_huragok.py::test_keepalive_restarts_a_hung_server` | `keepalive::the_keepalive_reads_the_superintendents_quiet_and_restarts_a_hung_server` (with a real manager) |

## The watchdog through a running Huragok (test_huragok.py)

| Python test | Rust test |
|---|---|
| `test_watchdog_restarts_after_a_mass_drop` | `cases::only_a_drop_of_most_players_that_leaves_nobody_on_is_dead` (a table), `acting::a_full_server_slow_all_game_restarts_nothing_by_default`, `acting::a_dropped_roster_restarts_it_now_with_no_warning_as_nobody_is_left_to_warn` |
| `test_watchdog_restarts_a_server_nobody_can_join` | `acting::nobody_can_join_restarts_it_now_after_warning_players_in_the_superintendents_own_words` |
| `test_watchdog_cases_follow_their_own_settings` | `acting::the_cases_follow_their_own_settings` |

## status.json (test_statusclient.py, test_logs.py)

| Python test | Rust test, or why not |
|---|---|
| `test_the_phase_reads_as_the_console_names_it` | `status::the_phase_reads_as_the_console_names_it` (a table) |
| `test_a_fresh_status_file_is_a_connection_and_its_changes_are_the_consoles_events` | `status::a_fresh_status_file_is_a_connection_and_its_changes_are_the_consoles_events` |
| `test_a_stale_file_or_a_dead_process_is_a_lost_connection` | `status::a_stale_file_or_a_dead_process_is_a_lost_connection` |
| `test_status_and_players_are_answered_from_the_file_and_anything_else_is_refused` | **Dropped:** there's no stand-in console client. A server with no console is `superintendent::Console::Absent`; the live picture takes the feed's `Seen` and the reading itself (what it reads: `status::what_a_status_json_says_is_read_field_by_field_and_odd_fields_are_left_out`), and nothing sends it a console command |
| `test_its_loop_stops_and_says_the_connection_is_gone` | `status::its_feed_stops_and_says_the_connection_is_gone` (the loop is the service's: nothing here sleeps) |
| `test_a_server_without_a_console_gets_its_status_file_in_the_consoles_place` | **Dropped (moved):** which client a server gets is the service's choice (`Console::Absent` with no `[rcon]` password). Its words and read cadence: `status::a_server_with_no_console_is_watched_through_its_status_json_and_read_more_often` |
| `test_logs.py::test_status_json_caught_mid_write_or_odd_is_skipped` | `status::status_json_caught_mid_write_or_odd_is_nothing_this_time`, `status::a_status_file_is_read_from_disk_whole_or_not_at_all` (with `serverlog::open_shared`, as `serverlog`'s PORTED.md asked) |

## The health line and `!health`

| Python test | Rust test, or why not |
|---|---|
| `discordbot/test_a_real_fleet.py::test_a_stopped_server_isnt_called_healthy` | `health::a_stopped_server_isnt_called_healthy`, `health::a_server_whose_console_went_away_isnt_called_healthy_either` (posting the answer is the bot's) |
| `servers/test_backends.py::test_two_servers_run_crash_and_are_adopted`, its `summary(TWO) == "stopped"` line | `health::a_stopped_server_isnt_called_healthy` (the rest of the test is `process`'s and the machine's) |
| `servers/test_backends.py::test_a_servers_memory_counts_its_whole_tree_as_task_manager_does` | **Dropped (moved):** measuring the whole tree is the process backend's (`process`'s `memory::a_servers_memory_counts_its_whole_tree_as_task_manager_does`, carried 4 December 2026); the service measures it each minute and the watchdog takes the number as `Server::memory_mb` |

## Settings

| Python test | Rust test, or why not |
|---|---|
| `core/test_settings.py::test_timing_settings_have_a_least_value`, its `[keepalive]` rows | `keepalive::check_seconds_must_be_at_least_one`; `hang_seconds = 4` is no longer refused: X2 raises it to the floor and `check` warns, `keepalive::a_hang_limit_under_what_the_server_can_be_judged_by_is_raised_and_check_warns`. A negative number can't be written (`u64`) |
| `core/test_settings.py::test_a_key_that_isnt_a_setting_is_named`, its `[watchdog] slowframes` row | **Dropped (D7):** Rust doesn't read Python's settings files; settings are typed rows the GUI edits |
| `core/test_settings.py::test_values_older_versions_wrote_are_named` (`[watchdog] mode = "watch"` of 0.1, `slow_frames` of 0.2.1) | **Dropped (D7)** |
| `core/test_settings.py::test_d_shows_the_watchdogs_frame_cases_as_an_old_slow_frames_sets_them` | **Dropped (D7):** 0.2.1's `slow_frames` isn't carried; `slow` and `very_slow` are set themselves |
| `commandline/test_cli.py::test_check_names_settings_that_do_nothing_and_old_values` (its `[watchdog]` part) | **Dropped (D7)** |

Only consumers of the watchdog's events, not its rules, and so not here: `content/test_upkeep.py` (the row's detail),
`discordbot/test_feeds.py`, `test_cards_do_what_they_say.py` and `test_it_says_what_it_did.py` (`watchdog.health` on
Discord). `core/test_background.py` uses "the keepalive's restart" only as a task's label.

## Rules with no Python test before

- `acting::a_case_already_acted_on_isnt_acted_on_again_each_minute` (§5: only new cases act)
- `acting::stuck_players_on_the_scoreboard_get_no_countdown`
- `acting::in_watch_mode_it_only_says_what_it_would_have_done`
- `acting::a_restart_the_superintendent_refuses_is_said`
- `acting::a_new_case_on_a_degraded_server_is_said_as_also`
- `cases::a_roster_loss_says_the_engines_own_snapshot_with_it`
- `cases::slow_and_very_slow_count_the_minutes_falling_behind` (a table)
- `cases::a_fresh_run_forgets_what_the_old_one_did` (the console's `Started`, the machine's `Restarted`)
- `cases::the_cases_are_said_in_order_and_some_are_critical`
- `cases::shares_are_shares_and_the_defaults_are_the_python_versions`
- `cases::the_clock_being_set_changes_no_case` (X11, a Python bug)
- `no_joins::what_it_keeps_of_a_run_is_capped_and_the_oldest_go_first` (X5)
- `health::the_health_line_says_what_it_measures_and_what_it_found`, `health::the_health_line_is_logged_every_report_minutes`,
  `health::a_change_of_health_is_said_once_with_what_was_seen`
- `keepalive::each_run_is_judged_from_its_own_start`, `keepalive::a_run_still_hung_is_asked_again_after_ten_minutes`,
  `keepalive::a_hung_server_with_no_status_json_says_so_rather_than_a_time` (a Python bug in its words),
  `keepalive::a_server_mid_flight_or_down_is_never_judged_and_its_next_run_starts_afresh`
- X2: `keepalive::a_hang_limit_under_what_the_server_can_be_judged_by_is_raised_and_check_warns`,
  `keepalive::the_floor_holds_in_the_keepalives_own_judging`, `status::the_cadence_is_measured_from_the_servers_own_rewrites`
- F1 and X6: `alert::six_automatic_restarts_in_an_hour_raise_the_alert_once`, `alert::restarts_older_than_an_hour_dont_count`,
  `alert::a_loop_that_carries_on_is_raised_again_each_hour_and_its_end_is_said_once`,
  `alert::an_alert_kept_through_huragoks_restart_isnt_raised_again_within_the_hour`,
  `alert::a_clock_set_back_never_holds_the_alert_up`, `alert::the_alerts_events_have_names_the_bot_and_the_gui_know`
- status.json: `status::a_file_caught_mid_write_changes_nothing_and_the_last_good_one_is_judged_again` (a Python bug),
  `status::its_age_is_from_the_servers_own_time_and_fresh_is_150_seconds`,
  `status::what_a_status_json_says_is_read_field_by_field_and_odd_fields_are_left_out`
- **A live log, replayed** (`tests/replays/live-0.9-october-2026.log`: 71 minutes of a busy 0.9 server, anonymised by
  a script that kept only the lines the watchdog reads and made up every name, player ID and address):
  `replay::the_live_logs_post_game_death_is_restarted_at_once_and_nothing_else_is`,
  `replay::the_live_logs_busy_hour_raises_no_false_no_joins_even_with_dead_only_watched`,
  `replay::the_frame_cases_set_to_act_would_have_restarted_a_full_server_mid_game`. The Python version's
  `replay_watchdog.py`, as tests.

## Bugs in the Python version, fixed here

- **A status.json caught mid-write was a lost console** (`servers/statusclient.py:232-235`). `read_status` returns `None`
  for a half-written file ("try again next time"), and `poll` takes `None` for not fresh: `_lost()` says
  `rcon.disconnected`, and the next good read `rcon.connected` again. A server with no console flapped, its players
  read afresh each time. Here an unreadable read changes nothing; the last good one is judged again, and ages out like
  any other: `status::a_file_caught_mid_write_changes_nothing_and_the_last_good_one_is_judged_again`.
- **Every case was judged on the wall clock** (X11). `watchdog.py:326-368` measures every window from `time.time()`
  (event times, the 120 s grace, `DROP_MEMORY`, `stuck_minutes`), and `_settled` (`:322`) a run's settling the same way.
  Set back an hour, a death stayed "fresh" an hour longer and a scoreboard was never stuck; set forward, a death and
  every try to get in were forgotten at once. Here every wait is on the monotonic clock:
  `cases::the_clock_being_set_changes_no_case`.
- **"status.json last written 0 s ago"** (`keepalive.py:74-75`): with no status.json read, the hang line said the file
  was just written (`state.status_age or 0`). Here: "not responding: no status.json read, RCON quiet".
- Smaller (X5): the watchdog's and the keepalive's maps are keyed by server name and an entry goes only at a fresh run
  (`watchdog.py:308-314`, `keepalive.py:45-47`), so a server removed or renamed keeps its entries for good. Here each
  server has its own watchdog and keepalive, gone with it, and what a run keeps is capped.

## Behaviour that changed with the redesign

- **One watchdog and one keepalive per server,** like the machine, each pure. The minute (`Watchdog::minute`), the
  keepalive's look (`Keepalive::check`, every `check_seconds`) and a judgement at once (`Effect::Judge`, after a roster
  loss that counts) are calls the service makes; the health line's 15 minutes are kept per server.
- **Restarts are effects.** Each is a `superintendent::Restart` the service sends as `Request::Restart`, automatic
  (`manual: false`), by "Watchdog" (the keepalive's by the Superintendent). The manager's refusal comes back to
  `answered` and is said, where Python caught an exception.
- **The keepalive reads the manager's `quiet_for`** (the console and status.json both quiet: X1) plus the status
  reader's age, which keeps Python's "a console heard only in the run before, and no status.json ever, is no signal".
- **X2: `hang_seconds` has a floor** of two and a half of the server's measured status.json writes, never under 150 s
  (`FRESH`); with 0.10.9's minute that's 150 s. A lower setting is raised to it and `check` warns
  (`KeepaliveSettings::warnings`); Python refused anything under 30 and took 30.
- **F1 is new:** six automatic restarts in an hour raise `server.restart_loop` (the GUI and Discord), again each hour
  while it lasts, and `server.restart_loop_over` once when it calms down. When it was last raised is kept (X6).
- **Settings are typed:** minutes are whole numbers (Python allowed fractions), an action is `Action`, and
  `min_uptime_seconds` is the watchdog's own (the machine's PORTED.md moved it here). 0.2.1's `slow_frames` isn't read.
- **Held cases are looked at in the order they're said** (Python iterated a set, so the "not restarted, as [watchdog]
  …" line could list them in any order).
- **The status feed** takes one reading at a time (`StatusFeed::read`), with the process check passed in (`alive`); the
  client's loop, its `wake` and its answers to `status` and `players` are gone (`Console::Absent`).

## Words that changed (everything else is the Python version's, word for word)

- The keepalive's hang line with no status.json read: "not responding: no status.json read, RCON quiet" (the bug
  above).
- New: the F1 alert ("restarted 6 times in the last hour, by Huragok or after a crash: its history says why each time.
  It keeps being started again", and "the restarts have calmed down: 4 in the last hour"),
  and X2's warning ("keepalive.hang_seconds = 30 is under what a server can be judged by: …. 150 s is used instead").
- "can't restart: …" and "can't restart it: …" end with the manager's answer, not a backend's error.
- Log lines don't start with `[<server>]`: the service adds the server, as for the machine's.
