# What was ported from the Python version, and what wasn't

The service wires the pure crates together, so most of the Python version's rules it holds are already ported, with
their tests, in those crates (`superintendent`, `process`, `serverlog`, `watchdog`, `rcon`). This file covers what's
the service's own: finding servers (`core/serverfolders.py`, `core/serverenv.py`), knowing them (E1, new), the
fleet's lookup and new folders (`servers/fleet.py`, `superintendent.py`), the lock and the local connection
(`core/lock.py`, the mailbox), and the whole program run end to end (`test_huragok.py`).

Rust tests are in `tests/rules/` (by module) and, for the whole program through its commands, in
`crates/huragok/tests/service.rs` (`e2e::` below). Unit tests are by their module in `src/`.

The warnings (the Python version's `core/serverwarnings.py`, `templates/warnings.toml` and the checkers that raise
them) are `crates/warnings/PORTED.md`: every Python warnings test, and where it went. The service runs the checkers;
its own tests for them are `discovery::a_folder_copied_in_is_looked_at_for_what_it_lacks_and_left_as_it_is`,
`discovery::no_console_is_a_warning_and_the_server_still_starts`,
`discovery::a_variable_set_where_huragok_runs_wins_over_the_file_and_is_said_on_the_server`, the firewall's in
`src/firewall.rs`, and the fleet end to end in
`warnings_raised::a_servers_warnings_are_raised_once_shown_alerted_dismissed_kept_through_a_restart_and_cleared_when_put_right`.

## core/test_settings.py (the server-folder half)

| Python test | Rust test, or why not |
|---|---|
| `test_reads_servers_from_dedicated_toml` | `discovery::servers_are_read_from_each_folders_dedicated_toml_as_the_program_runs_them`, and its console in `console::tests::the_console_is_where_its_block_or_rcon_says_and_read_fresh` |
| `test_the_servers_folder_layout` | `discovery::the_servers_folder_holds_one_folder_each_by_name_and_finds_new_ones_without_a_restart` |
| `test_a_broken_or_copied_server_folder_leaves_only_itself_out` | `discovery::a_broken_or_copied_server_folder_leaves_only_itself_out`. The third problem (a settings.toml block for a server that isn't there) went with settings.toml (D13) |
| `test_no_servers_yet_is_not_an_error` | `discovery::no_servers_yet_is_not_an_error_but_a_servers_folder_that_isnt_there_is_said` |
| `test_no_console_is_a_warning_and_the_server_still_starts` | `discovery::no_console_is_a_warning_and_the_server_still_starts`; started through status.json in `e2e::servers_are_started_crash_and_come_back_…` (Bravo) |
| `test_instance_json_wins` | `discovery::a_09_instance_json_names_a_servers_own_data_folder`; its console's endpoint is `console.rs`'s `endpoint` (the same rule as Python) |
| `test_an_instance_json_left_from_09_never_wins` | `console.rs`'s `instance_current` (the same rule, 120 s); **not yet a test of its own** |
| `test_disabled_servers_and_selection` | `discovery::only_enabled_servers_are_looked_after_and_defaults_say_for_every_block`. **Dropped:** `servers = [...]` (settings.toml's selection), gone with the file |
| `test_slugify`, `test_a_name_with_no_latin_letters_gets_a_slug_of_its_own` | `folders::tests::a_name_is_named_as_its_files_are` (with the Python version's own hash for `Сервер`) |
| `test_one_bracket_server_table_says_use_two` | `discovery::a_server_entry_that_isnt_a_block_or_a_file_that_isnt_utf8_leaves_that_folder_out` (in dedicated.toml: settings.toml has no blocks now) |
| `test_two_names_with_one_slug_leave_the_later_one_out` | `discovery::two_names_with_one_slug_leave_the_later_one_out` (the files named are the data folder's now) |
| `test_the_running_server_keeps_its_slug_when_a_new_folder_clashes` | `discovery::the_running_server_keeps_its_slug_when_a_new_folder_clashes` |
| `test_a_server_is_found_by_name_slug_or_number` | `lookup::a_server_is_found_by_name_slug_folder_or_number` |
| `test_a_copy_of_a_servers_data_folder_doesnt_take_its_place` | `discovery::a_copy_of_a_servers_data_folder_doesnt_take_its_place` |
| `test_errors_name_the_setting` | `discovery::errors_name_the_setting_and_its_block` (dedicated.toml's); Huragok's own settings: `settings::tests::a_value_that_doesnt_read_is_said_and_its_default_used` (said, its default used, never a refusal to start) |
| `test_slug_taken_names_…`, `test_two_server_blocks_for_one_server_…`, `test_a_servers_own_rcon_address_in_settings_toml_…`, the retired-key tests | **Dropped:** settings.toml and the rename tool are gone (D13, B3); a server's own settings are rows in `settings` (`server:<id>`) |

## core/test_renames.py, core/test_encodings.py, program/test_environment.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_same_name_in_two_folders_keeps_the_one_already_looked_after` | `discovery::the_same_name_in_two_folders_keeps_the_one_already_looked_after` |
| `test_the_same_file_and_port_is_a_rename`, `test_with_the_port_changed_too_…` | `identity::a_server_is_known_by_its_stats_key_and_a_rename_changes_its_name_alone`, `identity::a_server_renamed_before_its_key_exists_is_still_the_same_server` (by its key, or its folder before the key exists: E1) |
| `test_every_table_naming_the_server_names_the_new_one`, `test_a_rename_takes_the_console_logs_rotated_away_along` | **By construction:** every table points at `servers.id` and the console log is `server-<id>.log`; a rename rewrites only `servers.name` (X10) |
| `test_a_new_server_in_the_place_of_one_whose_port_another_took_isnt_paired` | **Dropped:** pairing by port went with E1 |
| `test_one_dedicated_toml_in_ansi_leaves_that_folder_out_not_every_server`, `test_a_server_entry_that_isnt_a_block_leaves_that_folder_out` | `discovery::a_server_entry_that_isnt_a_block_or_a_file_that_isnt_utf8_leaves_that_folder_out` |
| `test_only_the_programs_own_overrides_count` | `discovery::only_the_programs_own_overrides_count`, `folders::tests::only_settings_the_program_reads_over_its_file_are_overrides` |
| `test_a_variable_wins_over_the_file_and_is_said_on_the_server` | `discovery::a_variable_set_where_huragok_runs_wins_over_the_file_and_is_said_on_the_server` |
| `test_starting_writes_nothing_into_the_servers_files` | `process`'s `launching::the_stats_relay_is_passed_in_the_environment_never_written_into_the_servers_files`; the service only reads a folder |
| `test_a_docker_host_reads_nothing_…`, `test_what_huragok_copied_before_0_7_0_…` | **Dropped:** docker (B6); 0.7.0's copies are Python's to read |

## test_huragok.py, commandline/test_cli.py (the fleet, the lock, requests)

| Python test | Rust test, or why not |
|---|---|
| `test_close_from_outside_leaves_the_servers_running` | `e2e::servers_are_started_crash_and_come_back_restart_outlive_huragok_and_are_picked_up_again` (`huragok stop`) |
| `test_a_server_folder_added_while_running_is_picked_up` | `fleet.rs`'s `discover` every 10 s; the rule for when: `lookup::a_folder_already_left_alone_is_taken_at_once`. **Not yet run end to end** |
| `test_a_folder_dropped_in_waits_until_its_file_is_left_alone_and_a_rename_never_does` | `lookup::a_folder_dropped_in_waits_until_its_file_is_left_alone`, `lookup::a_file_written_in_the_future_waits_a_minute_never_until_the_clock_catches_up`; a rename is matched by `identity` and never waits |
| `test_a_stopped_servers_folder_renamed_by_hand_is_picked_up_where_it_is_now` | `identity::a_moved_folder_keeps_its_server` (and `fleet.rs`'s `refound`, which starts its readers afresh there) |
| `test_a_server_renamed_in_its_dedicated_toml_stays_the_same_server` | `identity::a_server_is_known_by_its_stats_key_and_a_rename_changes_its_name_alone` |
| `test_only_one_supervisor_runs_from_a_folder`, `test_starters_at_the_same_moment_never_both_win` | `lock::tests::the_lock_cant_be_won_twice_and_is_let_go_with_its_holder`, `e2e::one_huragok_per_data_folder_and_a_request_names_its_server` (exit 4) |
| `test_status_trusts_the_lock_when_the_status_file_is_old` | `huragok status` asks the service, and when it doesn't answer looks at the lock (`not_running`); exit 5 in `e2e::servers_are_started_…` |
| `test_commands_wait_as_long_as_the_work_takes` | Every request is answered in the step that takes it; `ipc::ANSWER_WAIT` (60 s) only for a service that's stuck, and `stop` waits for the lock to be let go |
| `test_huragok_takes_the_lock_over_from_its_start_loop_…`, `test_the_loop_holds_the_folder_…`, `test_the_start_loop_goes_on_when_its_lock_cant_be_written` | **Dropped:** no start loop (A3): the OS starts Huragok again |
| `test_watchdog_restarts_a_server_nobody_can_join`, `test_keepalive_restarts_a_hung_server` | The cases are `watchdog`'s tests; the service passes their restarts to the machine (`unit.rs`'s `watched`). **Not yet run end to end** |
| The mailbox's tests (requests refused when stale, half-written files, replies cleared) | **Replaced:** the local connection. A request whose command has gone is dropped, never acted on late (`fleet.rs`'s `Msg::Ask`, `run.rs`'s `connection`) |

## Rules with no Python test before

- `places::tests::one_data_folder_is_one_connection_however_its_named`, `places::tests::the_hash_never_changes` (a
  newer command finds an older running service)
- `identity::a_new_server_is_known_by_its_folder_until_its_key_appears_then_the_key_is_recorded`,
  `identity::a_copied_folder_is_held_and_never_taken_for_the_first`,
  `identity::one_folder_of_several_servers_tells_them_apart_by_slug`,
  `identity::a_folder_gone_keeps_its_row_marked_gone_until_it_comes_back` (E1)
- `discovery::the_program_is_found_by_its_names_and_a_folder_without_one_cant_start`,
  `discovery::the_stats_key_is_its_public_half_and_never_the_seed`,
  `discovery::a_servers_own_console_port_and_password_win_over_rcons`
- `settings::tests::*` (rows, not settings.toml), `say::tests::control_characters_never_reach_the_terminal`,
  `say::tests::each_line_wears_its_parts_tag`, `live::tests::*`, `ipc::tests::requests_and_replies_are_one_json_line_each`
- `e2e::the_commands_say_what_they_need`
- Each server's output in the database (D13): `output::tests::*`, `output::reading_back::*`,
  `e2e::a_servers_output_is_kept_in_the_database_and_nothing_is_lost_or_doubled_when_huragok_starts_again`. The
  Python version's console log (`logs/console-<server>.log`, then rotated) is the database's `console` rows now; the
  file is a spool emptied as each run starts and once a stopped server's last lines are in (`process`'s
  `console::*`)
- The live feed for the window (`feed`): `feed::tests::*`, `e2e::a_window_watches_the_servers_the_events_and_a_servers_console_live`.
  It replaces `records/live.json` and the second window's tailing of `huragok.log`; the window's own tests are in
  `crates/gui/PORTED.md`
- `unit::tests::a_servers_game_is_said_as_the_servers_page_shows_it`
- `ipc::tests::a_request_in_the_log_reads_in_plain_words_never_rusts_debug_text`: what was asked over the local
  connection is logged in the host's words (`kick Bravo for 30m (spam), by Alice`, `restart all after the game`), as
  the Python version's mailbox lines were; the request log said `Act { verb: "kick", … }` before

## Bugs in the Python version, fixed here

- **A new folder's settle time is judged on the wall clock** (X11). `superintendent.py:440-445`
  (`_changed_within`) compares `time.time()` with the file's time: a `dedicated.toml` written before the clock was set
  back is "changed within the last minute" until the clock catches up (an hour, say), and the new server isn't picked
  up meanwhile. Here it waits a minute on the monotonic clock: `lookup::a_file_written_in_the_future_waits_a_minute_never_until_the_clock_catches_up`.

## Behaviour that changed with the redesign

- **A server is known by its stats key** (E1), not its name: the rename machinery (`renames.py`, `follow_renames`)
  is gone. A rename while it runs is followed at once: its readers and console client start again under the new
  name, and its process is picked up again by number and start time.
- **New words:** "its server folder is gone …" and the folder problems are the Python version's; "the servers
  folder" replaces "the SERVERS folder" (01); the program-missing line names the server's folder, not Huragok's.
- **No console means `Console::Absent`** from the start (a stand-in client in Python): status.json's feed stands in.

## Vergil, wired in

Vergil (`crates/vergil`) is one for every server, on the fleet's thread with the database (05: one writer). The units
hand it what their consoles say (`join`, `leave`, `chat`, the server's announcements, the `players` replies) and what
their logs say (`ForVergil`: a 0.10 player named, a 0.9 vote refused); its jobs go out through each server's outbox
(`outbox.rs`, the Python version's `players/outbox.py`), its restarts to the Superintendent as a person's, its lines into
the events table as VRGL's (`say::from::VERGIL`). The one write into a server's files, the voice toggles' keys (B2), is
`voice.rs`. Every Python test of these, and where it went, is in `crates/vergil/PORTED.md` ("The second piece"):

- `test_outbox.py`: `outbox::tests::one_job_of_a_key_waits_at_a_time_and_past_two_hundred_the_oldest_goes`, and by
  construction (one task per server: a frozen server holds up only itself).
- The voice toggles' file: `voice::tests::only_the_servers_own_block_is_written_and_the_rest_of_the_file_stays_as_written`.
- End to end, through the commands, against the stand-in: `e2e::vergil_acts_on_every_server_from_the_game_and_from_the_commands`.

## commandline/test_transfer.py, test_settings_live.py (export and import, E8)

Export and import are `src/transfer.rs`: one zstd-compressed database file of Huragok's own schema holding only the
parts picked (`players`, `moderation`, `ranks`, `discord`, `stats`, `settings`), each secret (`token`, `webhooks`,
`standin-key`) only when picked, saying what it is in its own `meta`. Import is the Python version's rules (additive:
the export's numbers kept, this Huragok's own moved up with what names them, players put together, a rank in both
the higher, head-to-heads added up), on the service's own connection (05: one writer). Tests in
`tests/rules/transfer.rs`; through the commands in `e2e::`; the window's in `crates/gui/tests/window.rs`.

| Python test | Rust test, or why not |
|---|---|
| `test_everything_comes_over_into_a_fresh_install` | `transfer::everything_comes_over_into_a_fresh_install_numbers_and_all` (cases, tickets and what names them, the counter past them, the boards' posts, ranks, word rules and their steps, settings, a server's own following it, stats, links). **Changed by design:** the word lists, discord.toml and commands.toml are rows now (one database, D13), so they're parts, not files; no stats-keys part (a server is known by its key, E1: one not here comes as gone and is picked up by its key once its folder, holding its own `data/stats-key.json`, is); no ban lists as reference (Huragok's `standing` is the record, put on every server's list by itself) |
| `test_an_install_with_its_own_players_keeps_them_and_gains_the_old_ones` | `transfer::an_install_with_its_own_players_keeps_them_and_gains_the_old_ones` (and a strike naming this Huragok's own case follows it up) |
| `test_a_look_writes_nothing` | `transfer::a_look_writes_nothing` (`--check`: done in a transaction and taken back, not even recorded) |
| `test_the_same_export_or_a_second_database_from_one_install_is_refused` | `transfer::the_same_export_or_a_second_ones_stats_from_one_install_are_refused`. **Changed:** only the stats are refused a second time from one install (only head-to-heads would count twice; every other row is matched as it comes) |
| `test_a_newer_export_and_a_damaged_one_are_refused` | `transfer::a_newer_export_a_damaged_one_and_a_file_that_isnt_one_are_refused` (a newer format, a newer schema, cut short, not one at all) |
| `test_without_the_token_this_installs_own_is_kept` | `transfer::a_secret_goes_only_when_picked_each_with_its_warning_and_this_installs_own_is_kept`. **Changed (E8):** the token is never in unless picked (Python's was in unless left out); a secret this Huragok has stays its own, said |
| `test_what_an_import_sets_aside_never_holds_the_bots_token` | **Gone by design:** nothing is set aside: an import only adds rows to the one database, and never replaces a file |
| `test_a_rank_held_in_both_keeps_the_higher` | `transfer::a_rank_held_in_both_keeps_the_higher_and_a_setting_or_word_rule_of_its_own_stays`; an admin is kept on `standing` too, as Vergil keeps one |
| `test_a_word_list_of_its_own_stays` | the same test: a word rule of the same name stays this Huragok's own, with its words and steps, and the export's strikes count on it |
| `test_the_word_lists_and_discords_update_steps_follow_the_old_install` | **Gone by design:** no host files, so no update steps to follow (settings are rows; the schema's own migrations bring an older export up to date) |
| `test_a_stats_key_waits_for_its_folder_and_never_replaces_one` | **Changed by design:** no stats keys are copied (above); the server row waits, gone, for its folder: `transfer::everything_comes_over_…` and `identity::a_moved_folder_keeps_its_server` |
| `test_final_retires_the_old_folder_and_undo_brings_it_back` | **Not built:** `--final` isn't in E8's brief (a direct transfer, one time); a decision still to make |
| `test_the_commands_end_to_end` | `e2e::export_import_report_and_clean_up_through_the_commands` (export alone, a look, the extra confirm for faculty, `--yes`, refused a second time) |
| `test_settings_live.py::test_d_picks_what_goes_in_then_exports_it_and_every_pick_goes_off` | `window::the_huragok_page_exports_the_parts_picked_and_each_secret_only_ticked_with_its_warning`. **Changed:** picks aren't stored (a settings file's `[export]` before); every part is ticked and no secret as the page opens |
| `test_settings_live.py::test_export_says_when_nothing_is_picked` | `transfer::an_export_needs_a_part_and_never_writes_over_a_file`; the window's button waits for a pick |
| `test_settings_live.py::test_d_imports_at_the_next_start` | **Changed:** imported at once through the service (one writer), and what it brought put in force (Vergil's lists and roles, the settings, the bot's): `window::an_import_is_looked_at_first_and_one_that_gives_faculty_asks_the_extra_confirm`, `e2e::export_import_…` |
| `test_settings_live.py::test_the_command_line_exports_what_d_picked` | **Gone:** the window and the command pick each their own; nothing is kept between them |

New with E8 and D24: an import that gives faculty or the host asks the extra confirm, and without it changes nothing
(`transfer::everything_comes_over_…`, `e2e::export_import_…`, the window's test above); nothing outside the parts
picked goes in (the players and servers a part names, as who they are only; never the events, the servers' state, the
voice toggles running or this machine's `servers_folder`): `transfer::everything_comes_over_…`,
`transfer::an_export_needs_a_part_and_never_writes_over_a_file`; a claim code never, whatever's picked:
`transfer::a_secret_goes_only_when_picked_…`.

## test_report.py (`huragok report`)

`report` is `crates/huragok/src/report.rs`: one text file, written whether or not Huragok runs or its database opens.

| Python test | Rust test, or why not |
|---|---|
| `test_secrets_are_taken_out_and_the_rest_kept` | `report::tests::secrets_and_players_addresses_are_taken_out_and_the_rest_kept` (every secret's value, a webhook's address, a token's shape, a `password = …` line, and players' addresses; this machine's own kept) |
| `test_a_report_holds_the_logs_and_settings_but_no_secret` | `e2e::export_import_report_and_clean_up_through_the_commands` (the events, the versions, the status; never the token or an address). **Changed:** no settings files (settings are rows) |
| `test_a_report_is_written_when_the_settings_cant_be_read` | `report::tests::a_report_is_written_when_the_database_wont_open_with_the_startup_log_it_has` |
| `test_the_facts_say_the_system_and_python_everywhere` | the Versions section (Huragok, the system, the database's schema, each install, each server program); no test of its own |
| `test_check_and_a_failed_start_name_what_stops_the_program` | **Changed:** the warnings raised now go in (`check`'s), and the newest self-test |
| `test_an_exit_code_says_a_signal_by_name`, `test_signal_9_at_once_on_a_mac_names_what_macos_does`, `test_a_server_killed_at_once_logs_the_signal_and_maybe_why`, `test_a_server_that_ends_itself_is_never_blamed_on_the_quarantine` | The process crate's (`process/PORTED.md`: `program::tests::a_signal_is_said_in_words_and_a_mac_names_its_quarantine_for_an_early_signal_9`); what's said reaches `report` as events |
| `test_a_mac_names_the_linux_program_a_missing_run_mark_and_the_quarantine`, `test_linux_names_the_mac_program_and_windows_and_exe_files_are_left_alone` | The warnings' (`program-missing`, `crates/warnings/PORTED.md`), in `report` as the warnings raised now |
| `test_a_macs_facts_ask_its_own_tools`, `test_launchd_says_it_started_huragok`, `test_the_start_says_on_what_computer_and_mac`, `test_a_report_on_a_mac_has_the_launch_agent_and_what_launchd_says`, `test_a_launchctl_that_says_no_is_in_the_answer`, `test_a_mac_that_cant_be_kept_awake_says_so`, `test_check_says_the_computer_and_on_a_mac_what_it_needs` | **Later:** a Mac's own facts (pmset, launchd, the launch agent) in `report`, with the Mac's round (`install/PORTED.md` has the entries' side) |
| `test_a_crash_python_cant_catch_goes_to_logs_crash_log` | The keeper's (D19: a crash written where it can be read); its lines are in the startup log, which `report` carries |

## content/test_upkeep.py (clean up, X8)

Clean up is `src/cleanup.rs`, through the service (it knows which servers run): `cleanup::tests::what_huragok_made_and_no_longer_needs_is_listed_with_its_size_and_never_its_working_files`,
`cleanup::tests::sizes_read_as_people_read_them`, the window's `window::clean_up_lists_what_huragok_made_with_its_size_and_removes_only_whats_picked_asked_first`
and `e2e::export_import_report_and_clean_up_through_the_commands`.

| Python test | Rust test, or why not |
|---|---|
| `test_what_can_be_cleaned_up` | The rule (offered with its size, removed only when picked, asked first): the tests above. **Waits on the updater:** what it offered (a server program's `.old`, content set aside, SteamCMD's copies, program downloads) is the updater's to make, and comes with it |
| `test_clean_up_offers_what_0_6_left_and_what_was_set_aside` | **Waits on the updater**, as above; the Python install's own leftovers are the switch's (09) |
| `test_clean_up_keeps_the_newest_huragok_backup_by_version` | **Changed (E6):** one previous version kept beside the program (`.old`), offered like the rest |
