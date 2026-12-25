# The updater's tests: where each Python test went

The Python version's `engine/tests/updates/test_updates.py`, `test_program_handsoff.py`, `test_workshop.py`,
`test_workshop_lifecycle.py` and `test_reclaimer_0_10_1.py`, test by test. Rust's tests are named for their rule:

- `updates::…` are this crate's unit tests (`src/`), `rules::github::…` its tests against the fake GitHub
  (`tests/rules/github.rs`);
- `service::updating::…` the fleet running them (`crates/service/tests/rules/updating.rs`), `service::settings::…`
  the settings' unit tests;
- `superintendent::updates::…` the restarts they plan (`crates/superintendent/tests/rules/updates.rs`);
- `discord::updates::…` the bot's cards (`crates/discord/tests/rules/updates.rs`);
- `e2e::…` the whole program against the stand-in server and a fake GitHub (`crates/huragok/tests/update.rs`).

Verdicts: **held** (the rule holds, in the test named), **changed** (by design, with why), **dropped** (with why).

## What changed by design (D25, D11, D19, D20, B4-B6)

- **One program, not a folder of Python.** A release carries one file per system (the bare `huragok.exe`, the app in a
  `.zip`, a `.tar.gz`); the update is one file swapped by renames (`swap::put_bytes`), with one previous version kept
  (E6), never `records/previous-<v>/` for every version. Packages (`pip`), `engine/`, the start scripts and GitHub's
  own zip of a tag are gone with Python.
- **No start loop (A3):** the version that put a new one in starts it and watches it (`watch`, `service::updates::
  hand_over`); 2 minutes to come up and answer (D25), then put back and started again, saying why (`notes::PUT_BACK`).
- **Settings in the database:** `updates.beta` and `updates.auto` (both off); `check` and `check_hours` are gone
  (hourly, as Python's default). Restarts for updates have their own settings, `restarts.reclaimer_update` and
  `restarts.mod_update` (after the game by default), with a server's own over them.
- **B5:** Huragok doesn't look at Steam for Workshop versions any more, manage SteamCMD or sign in: the server does all
  of it. Only a held update (its map in use) is Huragok's, to restart.
- **B6:** the process backend alone: Docker's image (`release-image`), `attach` and `command` are gone.

## test_updates.py

| Python test | Verdict | Where |
|---|---|---|
| `test_versions` | held | `updates::version::tests::versions_are_numbers_not_text` |
| `test_reading_githubs_answer` | held | `updates::github::tests::githubs_answer_is_read_with_its_assets_sizes_and_checksums` (GitHub's zipball fallback dropped: one program per system) |
| `test_a_beta_comes_before_its_release_however_its_written` | held | `updates::version::tests::a_beta_comes_before_its_release_however_its_written`, `…::this_builds_dev_version_comes_before_every_beta_and_trailing_zeros_dont_count` |
| `test_beta_takes_the_newest_release_betas_and_all_and_only_then` | held | `updates::github::tests::beta_takes_the_newest_release_betas_and_all_and_only_then`, `rules::github::stable_takes_the_latest_full_release_and_beta_the_highest_version_betas_and_all` |
| `test_a_beta_published_as_a_full_release_isnt_offered_with_beta_off` | held | `updates::github::tests::a_beta_published_as_a_full_release_isnt_offered_with_beta_off` (GitHub's own mark counts too); "never another zip that happens to be attached": `updates::target::tests::a_release_with_no_file_for_this_system_says_so` |
| `test_beta_is_off_unless_the_host_turns_it_on_and_the_service_asks_as_it_says` | held | `service::updating::beta_is_off_unless_the_host_turns_it_on_and_a_release_with_no_build_here_is_said_never_installed`, `service::settings::tests::updates_are_off_and_their_restarts_after_the_game_unless_set_and_a_servers_own_goes_over_huragoks` |
| `test_installing_replaces_the_program_and_nothing_of_yours` | changed | one file: `updates::swap::tests::a_new_version_goes_in_by_the_swap_and_goes_back_when_it_doesnt_start`; nothing else is in the program's folder (the data is elsewhere, D11, or beside it, D20) |
| `test_githubs_own_zip_works_too` | dropped | a tag's source zip holds no program |
| `test_a_download_that_isnt_what_it_says_changes_nothing` | changed | a file that isn't this system's program is refused before anything changes (`updates::unpack::tests::the_bare_exe_is_taken_as_it_is_once_its_a_windows_program`, `…::the_macs_app_comes_out_of_its_zip_with_its_info_plist`, `…::linuxs_program_comes_out_of_its_tar_gz`); one whose program runs as another version is put back (`updates::watch::tests::one_that_answers_as_another_version_isnt_what_its_release_said`) |
| `test_a_checksum_mismatch_is_refused` | held | `rules::github::a_download_that_doesnt_match_githubs_checksum_changes_nothing`, `service::updating::a_download_that_doesnt_match_githubs_checksum_changes_nothing_and_isnt_tried_again_by_itself` |
| `test_settings` | changed | `service::settings::tests::updates_are_off_and_their_restarts_after_the_game_unless_set_and_a_servers_own_goes_over_huragoks` (no `install_on_server_restart`, no `repository`: D7, no Python setting carried) |
| `test_a_new_version_is_announced_once_and_not_installed` | held | `updates::own::tests::a_new_version_is_announced_once_and_not_installed`, `service::updating::asked_it_installs_…` (what `--check` says) |
| `test_installing_when_asked_then_starting_again` | held | `service::updating::asked_it_installs_the_new_version_by_the_swap_keeping_the_previous_and_closes_for_it_leaving_the_servers_running`, `e2e::an_update_that_dies_at_once_is_put_back_and_the_servers_keep_running` |
| `test_auto_update_installs_a_new_version_as_soon_as_its_found` | changed | at a quiet moment (no server mid-countdown, mid-stop or mid-start; 30 minutes at most): `updates::own::tests::auto_installs_a_new_version_as_soon_as_its_found_and_never_one_that_failed`; the wait is the fleet's (`fleet::updating::install_when_quiet`) |
| `test_the_window_keeps_saying_a_new_version_is_out` | held | `status`'s `update` (`service::updating::asked_it_installs_…`), the Huragok page's Updates section (`crates/gui/src/pages.rs`) |
| `test_a_copy_not_run_from_its_folder_wont_update_itself` | held | installed or portable only (`huragok::update::program_to_update`); otherwise `service::updates::Setup::program` is `None` and Install says why |
| `test_update_asked_from_outside_restarts_with_the_servers_left_running` | held | `service::updating::asked_it_installs_…` (the fleet closes as at the system's stop: every server left running, A1) |
| `test_update_command_checks_and_asks` | held | `huragok update [--check]` (`crates/huragok/src/update.rs`); `e2e::…` |
| `test_an_old_folder_that_cant_be_moved_changes_nothing` | held | `updates::swap::put_bytes`: a rename that fails puts back what was moved (the rename of a running program works on Windows: `install::program::tests::a_running_program_is_renamed_aside_never_overwritten`) |
| `test_a_new_folder_that_cant_be_moved_puts_every_old_one_back` | held | as above |
| `test_a_console_open_in_engine_huragok_stops_the_install_with_nothing_changed` | dropped | one file: no folder a console can hold |
| `test_an_unpacked_release_held_by_something_stops_the_install_with_nothing_changed` | changed | nothing is unpacked to disk: the program is read out of its archive in memory (`updates::unpack`) |
| `test_a_second_install_never_touches_the_first_backup` | changed | one previous version kept (E6), until a newer one is proven (D25: Clean up never offers it before, `service::cleanup::tests::what_huragok_made_and_no_longer_needs_is_listed_with_its_size_and_never_its_working_files`) |
| `test_put_back_restores_what_the_last_update_replaced` | held | `updates::swap::tests::a_new_version_goes_in_by_the_swap_and_goes_back_when_it_doesnt_start`, `…::the_macs_info_plist_goes_in_and_back_with_its_program` |
| `test_update_installs_the_new_packages_or_puts_the_old_version_back` | dropped | no packages (one program) |
| `test_a_download_cut_short_is_never_used` | held | `rules::github::a_file_too_big_is_refused_before_its_downloaded_and_one_cut_short_is_never_used` |
| `test_a_release_tag_that_isnt_a_version_is_an_error_not_a_crash` | held | `updates::github::tests::a_release_tag_that_isnt_a_version_is_an_error_not_a_crash` |
| `test_the_update_loops_survive_a_bad_round` | held | each look is its own task, its answer or error coming back on a channel; the next is planned before it's asked (`fleet::updating::updates_tick`); `rules::github::github_out_of_reach_or_answering_an_error_is_said_never_a_crash` |
| `test_a_failed_self_update_isnt_tried_again_at_every_server_start` | held | `updates::own::tests::auto_installs_…`, `service::updating::a_download_that_doesnt_match_…` (kept in `notes::FAILED` through a restart) |
| `test_a_version_the_start_loop_took_back_out_isnt_installed_again_by_itself` | held | `service::updating::a_new_version_that_dies_at_once_is_put_back_within_the_limit_and_says_why_as_the_previous_one_starts` |
| `test_the_update_screen_says_when_github_couldnt_be_asked` | held | `rules::github::github_out_of_reach_or_answering_an_error_is_said_never_a_crash`; the reply says "Couldn't ask GitHub whether there's a newer Huragok: …" (`fleet::updating::own_looked`) |
| `test_a_timeout_ends_the_whole_process_tree_at_once`, `test_stopping_a_run_ends_it_and_its_children`, `test_esc_on_a_streamed_command_ends_it_and_steamcmd`, `test_the_output_pipe_is_closed_once_read` | dropped | the `dedicated` tool runner (SteamCMD, `dedicated mods`): B3, B5 |
| `test_each_server_folder_runs_its_own_copy_of_the_program`, `test_the_release_named_program_is_picked_by_version` | not here | the process backend's (`crates/process`: a folder's own program) |
| `test_the_programs_version_answer_is_read_loosely_and_unknown_is_never_older` | held | `updates::reclaimer`: a version that isn't one is never behind (`version::newer` is false either way: `updates::version::tests::two_that_arent_versions_are_the_same_only_as_the_same_text`) |
| `test_a_pulled_releases_restarts_are_called_off` | held | `updates::reclaimer::tests::a_pulled_releases_restarts_are_called_off`, `superintendent::updates::a_release_restart_no_longer_needed_is_called_off_and_another_stays` |
| `test_the_old_file_is_tidied_even_when_another_restart_is_planned` | held | the old file's job is added before its restart is asked for, so a restart already planned runs it (`fleet::updating::plan_release_restart`); `superintendent::jobs` holds the jobs running before a start |
| `test_a_version_that_isnt_a_number_is_left_out` | held | as `test_the_programs_version_answer_…` |
| `test_a_stopped_pinned_servers_program_older_than_the_release_is_said_once` | changed | a pinned server is warned as soon as its console says its version (`release-pinned`, `warnings::checks::a_server_pinned_by_its_own_file_is_said_calmly`); a stopped one's program file isn't asked its version (no `--version` runs: B3) |

## test_program_handsoff.py

| Python test | Verdict | Where |
|---|---|---|
| `test_players_are_told_the_moment_the_server_says_it_is_downloading_a_release` | held | `superintendent::updates::a_parts_line_is_said_to_players_on_and_never_to_an_empty_server` (`Request::Say`), `e2e::a_project_reclaimer_release_restarts_a_self_updating_server_and_a_held_mod_update_its_game` (a player on hears it) |
| `test_a_game_the_servers_own_update_cut_is_said_as_such` | changed | the log says it's downloading and restarts in a few seconds; which game it cut isn't named (later, if wanted) |
| `test_a_release_huragok_sees_restarts_each_self_updating_server_after_its_game` | held | `updates::reclaimer::tests::self_updating_servers_behind_a_release_restart_once_each_and_pinned_ones_never`, `superintendent::updates::a_release_restart_after_the_game_tells_players_why_and_stops_and_starts_the_server`, `e2e::a_project_reclaimer_release_restarts_a_self_updating_server_and_a_held_mod_update_its_game` |
| `test_a_server_whose_auto_update_goes_on_while_it_runs_is_restarted_for_the_release` | held | `updates::reclaimer::tests::one_that_started_after_the_release_and_looked_then_isnt_restarted_for_it` |
| `test_one_self_updating_server_is_said_as_one` | changed | "Project Reclaimer X is out (behind it: …)" names each (`fleet::updating::review_releases`) |
| `test_huragok_looks_every_check_minutes` | changed | every 15 minutes (`updates::reclaimer::LOOK_EVERY`); not a setting |
| `test_on_docker_a_release_is_only_a_warning` | dropped | Docker (B6) |
| `test_a_server_pinned_by_its_own_file_is_said_once_calmly` | held | `warnings::checks::a_server_pinned_by_its_own_file_is_said_calmly` (once: the book), synced by `fleet::updating::release_warnings` |
| `test_an_update_seen_while_it_comes_up_still_gets_its_restart_off_the_old_file` | held | the restart is planned once its console says its version (`updates::reclaimer::tests::a_server_that_put_a_release_in_itself_teaches_the_others_and_leaves_its_old_file`), and a restart asked of one still coming up is refused and tried at the next look |
| `test_a_server_found_on_its_old_program_file_is_restarted_onto_the_new_one` | changed | only a server heard updating itself (a `.old` found as Huragok starts isn't looked for: a start of the program by Huragok removes it through the job) |
| `test_a_busy_server_that_never_empties_for_its_new_program_file_is_warned_about` | held | `warnings::checks::a_busy_server_still_on_its_old_program_file_an_hour_after_updating_itself_is_warned_about` |
| `test_a_server_huragok_cant_restart_gets_no_busy_warning` | held | `up` is passed only for a server running from here (`fleet::updating::release_warnings`) |
| `test_the_warnings_are_in_the_catalogue_with_their_version` | held | `warnings::catalogue::every_rule_is_whole_named_once_and_was_checked_on_a_version` |

## test_workshop.py and test_workshop_lifecycle.py

| Python test | Verdict | Where |
|---|---|---|
| `test_the_version_is_read_from_the_programs_own_receipt`, `test_a_new_version_needs_both_a_new_manifest_and_a_newer_time`, `test_a_downloading_line_warns_and_the_staff_channel_hears_it_once`, `test_steams_details_settle_it_once_the_new_version_is_in`, `test_steam_down_is_said_and_nothing_changes`, `test_a_failed_steamcmd_sign_in_is_flagged` | dropped | Huragok looking at Steam, SteamCMD (B5) |
| `test_nobody_on_the_failed_install_sets_off_a_restart_and_updated_confirms_it` | held | `updates::workshop::tests::a_restart_that_puts_it_in_settles_it`, `superintendent::updates::a_held_mod_update_on_an_empty_server_restarts_its_game_at_once_with_a_plain_restart` |
| `test_people_on_are_told_then_the_restart_drops_them` | changed | the usual countdown with the reason (D25): `superintendent::updates::a_held_mod_update_between_games_says_why_then_restarts_its_game_alone_over_its_console`; `restarts.mod_update = when_empty` waits for nobody on (`superintendent::updates::when_empty_waits_for_nobody_to_be_on_however_many_games_go_by`) |
| `test_a_restart_that_didnt_take_is_tried_once_more_then_warned_about` | held | `updates::workshop::tests::a_restart_that_doesnt_take_is_tried_once_more_then_only_warned_about` |
| `test_with_restart_off_it_only_warns_and_the_window_can_put_it_in`, `test_a_servers_own_off_leaves_it_out` | changed | D25 has no "off": after the game or when empty |
| `test_the_lock_line_and_other_lines_set_nothing_off` | held | `updates::workshop::tests::the_servers_words_are_read_as_it_says_them` |
| `test_a_second_update_from_the_console_is_restarted_for_too` | held | a new item joins the held update (`updates::workshop::Workshop::line`) |
| `test_a_server_huragok_didnt_start_is_restarted_over_its_console` | held | a server started elsewhere is restarted through its console only (`superintendent::elsewhere`); the held update's restart asks it with `game` |
| `test_sharing_servers_all_empty_are_restarted_together` | held | `updates::workshop::tests::servers_sharing_its_content_folder_have_their_games_restarted_with_it` |
| `test_the_shutdown_pattern_waits_for_the_new_download_before_its_last_restart`, `test_the_last_one_up_holding_the_download_is_restarted_instead_of_stopped`, `test_one_off_server_holds_the_group_and_is_named`, `test_a_server_huragok_didnt_start_gets_a_warning_instead_of_the_pattern`, `test_a_server_still_retrying_a_stale_copy_is_stopped_and_started_again` | changed (D48, E3) | the shutdown pattern is back, for **the servers using the mod** only (those that played one of its maps since their game last started, or not known): each but the holder stops after its own game through the usual restart (D41's check and save) and is held down by `DRAIN_JOB` (`updates::workshop::tests::servers_sharing_its_content_folder_and_using_the_mod_are_held_down_one_by_one_then_it_goes_in`); the holder's game restarts once they're all down if it uses the mod too ("change 1"), else it puts it in by itself (`…a_holder_that_doesnt_use_the_mod_puts_it_in_by_itself_once_the_users_are_down`); released once it's in, stuck, or the holder goes (`…a_drain_whose_holder_goes_lets_the_others_back_up_and_a_stuck_one_too`). Not carried: the start-everyone-and-download-again path and the stale copy's quit (the holder is never stopped, so it keeps its download); one started elsewhere has its game restarted over its console instead of being stopped |
| `test_the_window_asks_huragok_what_waits_and_to_put_it_in` | changed | the warning says what waits and why; a person's restart of its game (its console's `restart`) puts it in |
| `test_nobody_on_its_game_is_restarted_over_the_console_and_the_process_stays` | held | `superintendent::updates::a_held_mod_update_on_an_empty_server_restarts_its_game_at_once_with_a_plain_restart` |
| `test_people_on_the_line_at_the_games_end_tells_them_then_restart_now` | held | `superintendent::updates::a_held_mod_update_between_games_says_why_then_restarts_its_game_alone_over_its_console` |
| `test_sharing_a_content_folder_the_last_one_up_holding_it_is_restarted` | changed | as the shutdown pattern above |

## test_reclaimer_0_10_1.py

| Python test | Verdict | Where |
|---|---|---|
| `test_the_010_console_lines_are_read`, `test_0100s_own_updater_off_and_failing_are_heard` | held | `serverlog`'s console patterns (`serverlog::console`), heard by `fleet::updating::updates_heard` |
| `test_the_release_a_running_server_writes_in_its_status_wins`, `test_a_status_from_before_the_restart_or_from_09_says_nothing` | held | the version a server runs is what its console or status.json last said (`unit::version_seen`) |
| `test_githubs_checksum_of_the_program_is_read_with_the_release`, `test_a_file_is_known_by_its_checksum_and_kept_in_records`, `test_what_a_server_said_becomes_its_files_release_only_when_that_release_can_say_it`, `test_a_pinned_copy_known_as_the_release_is_never_called_behind`, `test_a_server_on_0101_saying_0100_is_on_the_newest_and_nobody_installs_it`, `test_running_versions_and_the_newest_check_go_by_the_release`, `test_a_server_restarted_for_0101_that_comes_back_saying_0100_is_on_it`, `test_a_restart_planned_before_the_checksum_was_known_goes_once_it_is`, `test_a_09_server_whose_file_is_0101_already_is_still_on_09`, `test_a_0100_server_updating_itself_to_0101_is_seen_and_its_file_learned`, `test_a_server_whose_new_file_waits_for_its_restart_is_still_on_what_it_runs` | dropped | the program-file checksums (`program_releases`) were a workaround for 0.10.1's console saying 0.10.0; every server runs 0.10.12 or later (D22), whose console and status.json say their own release |
