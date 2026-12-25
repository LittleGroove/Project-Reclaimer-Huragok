# What was ported from the Python version, and what wasn't

The spec is the Python version's tests of `servers/logs.py`: `engine/tests/servers/test_logs.py` (20),
`test_r010_logs.py` (20) and `servers/test_game_skips.py` (3), plus every other test that feeds log or console lines
through the parser or the tailer (12, in 8 files). 55 in all. Each one is below, with the Rust test that holds its
rule now (in `tests/rules/`, by module) or why it was dropped.

**39 ported, 16 dropped.** Dropped means the rule belongs to another piece: the watchdog, the live picture, Vergil,
the status reader, the updates piece or the process backend. Their line shapes are held here (each such row says
where); what they do with an event is theirs. 24 more tests hold rules the Python tests didn't (listed at the end,
with the 5 Python bugs and 3 gaps they found: one in the tailer, two against X5). 64 in all, every one also run on Linux (WSL).

## test_logs.py

| Python test | Rust test, or why not |
|---|---|
| `test_falling_behind` | `lines_09::a_falling_behind_line_gives_its_numbers_and_its_clock` |
| `test_a_name_of_digits_stays_a_name` | `lines_09::a_name_of_digits_stays_a_name` (typed fields hold it; the test keeps the lines) |
| `test_upload` | `lines_09::an_upload_line_gives_its_rate_unit_and_players` |
| `test_roster_lost` | `lines_09::a_roster_loss_keeps_the_engines_own_snapshot` |
| `test_rcon_sign_ins` | `lines_09::console_sign_ins_say_whether_they_took_the_spot_kept_for_the_servers_machine` |
| `test_reload_and_noise` | `lines_09::a_reload_result_is_read_and_noise_is_not` |
| `test_console_lines` | `console::the_09_supervisors_starts_crashes_and_reloads` |
| `test_tail_follows_appends_partial_lines_and_rollover` | `tail::the_tail_follows_appends_waits_for_a_lines_end_and_follows_a_rollover` |
| `test_tail_survives_missing_and_truncated` | `tail::the_tail_survives_a_missing_file_and_a_truncated_one` |
| `test_a_log_that_appears_after_the_first_look_is_read_from_its_start` | `tail::a_log_that_appears_after_the_first_look_is_read_from_its_start` |
| `test_a_line_cut_by_a_rollover_or_truncation_is_never_glued_to_the_next` | `tail::a_line_cut_by_a_rollover_or_truncation_is_never_glued_to_the_next` |
| `test_status_json_caught_mid_write_or_odd_is_skipped` | **Dropped (moved):** status.json is the status reader's (`superintendent`'s docs: it says `Input::Status`). The rule to carry there: missing, half written, not UTF-8 or not a JSON object reads as nothing, tried again next time. It opens the file with this crate's `open_shared` |
| `test_reading_never_stops_the_server_renaming_its_log` | `tail::reading_never_stops_the_server_renaming_or_deleting_its_log` (on every OS, and deleting too) |
| `test_shared_opening_falls_back_to_open` | **Dropped:** there's no ctypes route to fall back from. `open_shared` is std's `OpenOptions` with `share_mode` on Windows, one path. Its other half, a missing file said as missing, is in `tail::reading_never_stops_the_server_renaming_or_deleting_its_log` |
| `test_echoed_commands_and_reasons_are_not_health_lines` | `echoes::echoed_commands_and_reasons_are_never_health_lines` |
| `test_the_servers_own_lines_still_read_as_before` | `echoes::the_servers_own_lines_still_read_as_before` |
| `test_wrong_passwords_and_a_lockout_in_the_log` | `lines_09::wrong_passwords_and_a_lockout_in_the_log` (with `lockout_minutes`, what `rcon::Rcon::lockout_line` takes) |
| `test_the_servers_workshop_lines_become_events` | `console::the_servers_workshop_lines_become_events` |
| `test_what_the_server_logs_about_mods_it_cant_use_becomes_events` | `mods::what_the_server_logs_about_mods_it_cant_use_becomes_events`, `mods::a_refused_cache_and_forge_noise_are_not_mod_problems` |
| `test_a_playlists_ballot_becomes_events` | `lines_09::a_playlists_ballot_becomes_events` |

## test_r010_logs.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_09_lines_read_as_before` | `lines_09::the_09_lines_read_as_before` (its other lines are in `lines_09`'s ballot, stats and vote tests) |
| `test_a_player_getting_in_on_010` | `lines_010::a_player_getting_in_on_010` |
| `test_the_010_game_flow` | `lines_010::the_010_game_flow` |
| `test_the_010_console_lines` | `lines_010::the_010_console_lines_in_its_log`, `echoes::typed_console_text_stays_a_command_however_it_reads` |
| `test_what_players_say_and_wrote_is_never_the_servers_own_line` | `echoes::what_players_say_and_wrote_is_never_the_servers_own_line` |
| `test_the_probe_servers_whole_log_says_only_what_it_should` | `golden::the_probe_servers_whole_log_says_only_what_it_should` (a probe server's log named by `HURAGOK_PROBE_LOG` or the workspace's local `private/probe-log.txt`; without either it passes empty, as in Python) |
| `test_the_file_watcher_names_a_leaving_player_by_their_key` | `reader::the_reader_names_a_leaving_player_by_their_key` |
| `test_the_last_lines_before_010_starts_again_are_read` | `tail::the_last_lines_before_010_starts_again_are_read` |
| `test_a_dead_010_server_lets_players_in_and_drops_them` | **Dropped (moved):** the watchdog's `no_joins`. The lines it takes are here: `Admitted`, `Left` |
| `test_players_who_connect_and_are_never_let_in_are_failed_joins` | **Dropped (moved):** the watchdog's. `MachineConnected` is here |
| `test_players_let_in_who_stay_have_joined_with_the_console_there_or_not` | **Dropped (moved):** the watchdog's |
| `test_a_look_at_the_servers_mods_is_no_try_to_get_in` | **Dropped (moved):** the watchdog's ("visits aren't join attempts"). The `Visit` line, and the connection it names, are read in `lines_010::a_player_getting_in_on_010` and `golden::a_0_10_10_servers_log_says_only_what_it_should` |
| `test_a_player_trying_again_and_again_is_one_player` | **Dropped (moved):** the watchdog's |
| `test_the_three_restarts_of_7_november_were_players_getting_in` | **Dropped (moved):** the watchdog's. Its log lines (connects, visits, a join, a leave) are the shapes `golden::a_0_10_10_servers_log_says_only_what_it_should` reads in order |
| `test_an_address_without_its_port` | **Dropped (moved):** the watchdog's `_host` |
| `test_a_join_with_no_name_keeps_the_name_players_gave` | **Dropped (moved):** the live picture's (`StateTracker`) |
| `test_the_name_proved_in_the_log_is_asked_for_and_said_once` | **Dropped (moved):** the live picture's. `Identified` is read in `lines_010::a_player_getting_in_on_010` |
| `test_vergil_records_a_join_once_its_name_is_known` | **Dropped (moved):** Vergil's |
| `test_a_banned_name_known_only_after_the_join_is_kicked` | **Dropped (moved):** Vergil's (a name proved in the log, `Identified`, checked against the banned names) |
| `test_network_keys_pass_where_player_ids_do` | **Dropped (moved):** the stats store's `live_id` and Vergil's `_named`. A key read here is lower case: `lines_010::a_player_getting_in_on_010` |

## servers/test_game_skips.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_supervisors_lines_about_a_game_it_couldnt_play` (5 cases) | `game_skips::the_supervisors_lines_about_a_game_it_couldnt_play` (a table; console and log) |
| `test_the_games_own_lines_in_its_log` (3 cases) | `game_skips::the_games_own_lines_in_its_log` |
| `test_other_lines_are_left_as_they_were` | `game_skips::other_lines_are_never_a_game_skipped` |

## The other tests that feed lines through logs.py

| Python test | Rust test, or why not |
|---|---|
| `servers/test_tempdiscord.py::test_stats_and_game_lines_become_events` | `lines_09::stats_and_game_lines_become_events` |
| `players/test_votekicks.py::test_the_refusal_line_in_server_log` | `lines_09::a_refused_vote_names_its_caller_and_why` |
| `games/test_odst.py::test_odst_joins_count_for_the_watchdog` | `lines_09::an_odst_servers_own_words_for_a_join_are_a_join` (counting it is the watchdog's) |
| `servers/test_watchdog.py::test_a_roster_loss_in_the_log_file_reaches_the_watchdog` | `reader::a_roster_loss_in_the_log_file_arrives_from_the_reader` (the restart is the watchdog's) |
| `servers/test_watchdog.py::test_a_say_that_reads_like_a_roster_loss_restarts_nothing` | `reader::a_say_that_reads_like_a_roster_loss_is_only_a_command` |
| `servers/test_watchdog.py::test_a_player_connecting_reaches_the_bus_and_the_lines_after_them_too` | `reader::a_player_connecting_and_every_line_after_them_arrive` (and a line that can't be read costs none after it) |
| `content/test_filehealth.py::test_0_10_9s_own_lines_name_the_game_and_its_skip_lasts_past_its_games_restart` | `game_skips::the_lines_0_10_9_wrote_as_a_map_failed_to_load_three_times` (the warnings are the content checker's) |
| `updates/test_reclaimer_0_10_1.py::test_the_010_console_lines_are_read` | `console::the_010_console_lines_are_read` |
| `updates/test_reclaimer_0_10_1.py::test_0100s_own_updater_off_and_failing_are_heard` | `console::the_programs_own_update_lines_are_read` (what the updater makes of them is the updates piece's) |
| `updates/test_reclaimer_0_10_1.py::test_a_0100_server_updating_itself_to_0101_is_seen_and_its_file_learned` | **Dropped (moved):** the updates piece's. Its three console lines are in `console::the_010_console_lines_are_read` |
| `window/test_manage_screens.py::test_the_programs_own_update_lines_are_read` | `console::the_programs_own_update_lines_are_read` |
| `test_surfaces.py::test_a_process_that_ignores_the_stop_request_is_ended` | **Dropped (moved):** the process backend's; it only holds a `FileTail` of the console |

## Rules the Python tests didn't hold

| Rust test | The rule |
|---|---|
| `echoes::a_players_own_command_is_never_the_servers_line` | 0.10's `[cmd]` lines (a player's command, starting with their name) are what players typed. **Python bug** |
| `echoes::a_refused_joins_reason_is_never_a_game_the_server_couldnt_play` | Echoes come before the game-skip lines, whose game names come first. **Python bug** |
| `echoes::a_mod_line_that_may_start_with_anyones_words_is_only_read_untagged` | 0.9's "this server's games use mods it does not share" may follow anything, so only an untagged line. **Python bug** |
| `lines_010::the_ballot_of_0_10_8_names_its_playlist_without_its_games_or_its_seconds` | 0.10.8's ballot line ends ", 20 s". **Python bug** |
| `lines_010::on_010_a_wrong_password_line_is_typed_text_never_a_lockout` | 0.10.12's refused password, `[rcon] <address>: wrong password`, is shaped like a command echoed: typed text wins, and it brings no lockout |
| `tail::a_first_look_that_ends_inside_a_line_never_reads_the_rest_of_it_as_a_line` | Never a piece of a line as a line. **Python bug** |
| `tail::a_file_written_over_past_where_reading_stopped_is_read_from_its_start` | The bytes before where reading stopped must still be there, or it's another file (truncated and grown back, or a file system without stable file numbers). **Python gap**: it read on from the old place |
| `tail::a_line_too_long_to_hold_is_dropped_whole_never_in_pieces` | The waiting piece of a line is capped, and its rest dropped up to its newline. **X5 gap** in Python |
| `tail::a_big_backlog_is_read_over_several_polls_losing_nothing` | A poll reads at most 8 MB; the rest comes next |
| `tail::a_rotation_seen_before_the_new_file_is_there_waits_and_loses_nothing` | A rotation caught between the rename and the new file loses nothing |
| `tail::a_rotated_file_that_cant_be_found_is_never_glued_or_doubled` | Moved somewhere unknown: the piece waiting is dropped, the new file read from its start |
| `tail::blank_lines_and_line_ends_are_left_out_and_odd_bytes_replaced` | UTF-8 with replacement, no `\r`, no blank lines |
| `reader::the_keys_waiting_for_a_leave_are_capped_oldest_first` | The number-to-key map is capped; a number let in again keeps its newest key. **X5 gap** in Python |
| `reader::the_version_given_to_the_reader_narrows_its_lines` | The reader reads for the version it's given |
| `versions::a_version_is_read_the_way_servers_and_releases_say_it` | `Version::parse` |
| `versions::a_server_known_to_run_010_never_reads_09s_name_first_lines` | A known 0.10 has none of 0.9's name-first lines (0.10.12's program has none of their words) |
| `versions::an_unknown_version_reads_everything_the_python_version_read` | Unknown reads all; a 0.9 server's tagged line is still read (a self-update to 0.10 says its first lines before the console tells the new version) |
| `console::a_crash_is_known_by_its_words` | The crash kinds, as a table |
| `golden::golden_server_log_lines_of_each_version` | Real lines of 0.9.18, 0.9.19 (ODST), 0.9.21, 0.10.0, 0.10.8, 0.10.9 and 0.10.10, each read the same with the version known or not |
| `golden::golden_console_lines_of_each_version` | Real console lines of 0.9.21 and 0.10.8 |
| `golden::a_0_10_10_servers_log_says_only_what_it_should` | A stretch of a real 0.10.10 log (anonymised, `tests/golden/`), event by event, the leave carrying the key |
| `golden::a_0_9_21_servers_log_says_only_what_it_should` | A stretch of a live server's 0.9.21 log (anonymised), event by event |
| `parse::tests::every_pattern_compiles` | Every pattern compiles (a unit test) |
| `parse::tests::a_clock_is_only_one_of_two_digit_parts` | The `HH:MM:SS ` prefix, ASCII digits only (a unit test) |

Two of these are unit tests in `src/parse.rs`; the rest are in `tests/rules/`. Every rule test above was checked to
fail when its rule is taken out of the code.

## Seen in real logs, not read (in Python or here)

- 0.10's own stats lines: `[stats] game not reported: fewer than two identified players`, `[stats] report of 6 players
  sent`, `[stats] left out (no identity): …`, `[stats] game <id> stored; it counts once the stats service whitelists
  this server`. The Python version reads 0.9's stats words only. Left for `03-reclaimer-contract.md`.
- The program's banner, `[host] Project Reclaimer 0.10.10 (rcl-engine)`, the first line of each 0.10 run: it could tell
  the version before the console does. Not read, as in Python.
