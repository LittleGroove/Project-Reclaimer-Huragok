# What was ported from the Python version, and what wasn't

The stats are the Python version's `servers/statsrelay.py` (the relay), `servers/stats.py` (every game into the
database, the kill feed, seasons, `!stats`), `servers/leaderboards.py` (the boards and cards as queries) and
`servers/weapons.py` (the kill byte), with what their inventories learned (`design/inventory/superintendent.md` §5,
`design/inventory/discord.md` §5). The spec is their tests: `engine/tests/servers/test_stats.py` (9),
`test_audit_0_6_1_stats.py` (8), `test_tempdiscord.py` (20: the stats relay's, and the recorder's),
`test_audit_0_6_1_boards.py` (5), `test_host_calls_boards.py` (5), `test_r010_integration.py` (the stats service's
move in 0.10, 1), and the queries the Discord bot's stats tests check (`tests/discordbot/test_standings.py`,
`test_seasons_and_sides.py`, `test_audit_0_6_1_show.py`). Each is below, with the Rust test that holds its rule now or
why it went.

What changed by design, so some Python tests have no twin:
- **B1:** the relay's address goes in the server's environment (`RECLAIMER_DEDICATED_STATS_SERVER`) as it starts.
  Nothing is written into a server's `dedicated.toml`, so nothing is put back as Huragok stops, and the Python version's
  work around a file left pointing at a dead port (restore, adopt, renamed, put back) has nothing to do. Its ports are
  kept (`stats_relay.port`), and listened on again as Huragok starts: a server still running reports there.
- **E1, X10:** a server is known by its stats key, never its name: a rename changes `servers.name` alone, so the port
  and the service stay with the server whatever it's called.
- **E3:** temp-discord goes. Each game's raw report is kept (`game_reports`, zstd, for good), with the service's answer
  beside it, in the same transaction as the game's rows: there's no copy file to write, lose, gzip or prune, and nothing
  to scrub (the database is Huragok's own). The Python version's copies come over through the exporter, their stand-ins
  turned back into IDs with `secrets.standin_key`.

Tests are in `tests/rules/` (by module), unit tests by their module in `src/`; `e2e::` is
`crates/huragok/tests/service.rs` (the whole service, through the commands, against the stand-in), `service::relay::`
the service's wiring (`crates/service/src/relay.rs`), `forrust::` the exporter's tests in
`supervisor/engine/tests/updates/test_forrust.py`.

## test_stats.py

| Python test | Rust |
|---|---|
| `test_a_team_game_is_won_by_the_highest_score` | `games::a_team_game_is_won_by_the_highest_score` |
| `test_a_shared_top_score_is_a_tie_and_one_side_alone_counts_for_nobody` | `games::a_shared_top_score_is_a_tie_and_one_side_alone_counts_for_nobody` |
| `test_free_for_all_is_first_place_only` | `games::free_for_all_is_first_place_only` |
| `test_what_isnt_a_report_is_left_out` | `games::what_isnt_a_report_is_left_out` |
| `test_a_game_goes_in_once_and_versus_is_summed_by_month` | `games::a_game_goes_in_once_and_versus_is_summed_by_month` |
| `test_the_services_record_is_kept_when_its_newer` | `games::the_services_record_is_kept_when_its_newer` |
| `test_the_backfill_turns_stand_ins_back_into_the_players_ids` | `games::the_backfill_turns_stand_ins_back_into_the_players_ids`, `standin::tests::a_stand_in_is_the_python_versions_own` (the Python version's own stand-ins) |
| `test_the_reports_already_kept_are_read_in_once` | `games::the_reports_the_exporter_brought_are_read_in_once_with_their_stand_ins_turned_back`, `python_export::the_exporters_stats_read_with_the_stats_code`. Its "a file grown since is read again" went with the copy files (E3) |
| `test_a_report_through_the_relay_is_counted_and_its_copy_kept` | `games::a_report_through_the_relay_is_kept_raw_and_counted`, `e2e::a_servers_game_reports_go_through_the_relay_to_its_service_and_each_game_is_kept_with_its_kill_feed` |

## test_audit_0_6_1_stats.py

| Python test | Rust |
|---|---|
| `test_a_server_still_running_reports_through_a_clean_restart_and_a_rename` (1.1) | `relay::a_server_listens_again_on_its_port_and_each_server_has_its_own`, `e2e::a_servers_game_reports_…` (the same port after Huragok starts again); the rename is a server's name alone (`service`'s `identity::a_server_is_known_by_its_stats_key_and_a_rename_changes_its_name_alone`) |
| `test_a_copy_that_cant_be_kept_doesnt_lose_the_game` (1.2) | `relay::a_report_is_handed_on_even_when_its_server_has_gone_before_the_answer`; the copy itself went (E3: the raw report is kept with the game, all of it or none) |
| `test_one_odd_line_never_stops_the_backfill` (1.3) | `games::a_count_past_what_a_number_holds_is_read_as_nothing_and_never_stops_the_rest`, `report::tests::a_count_is_read_as_python_read_it` |
| `test_a_report_keeps_its_own_games_kills` (1.4) | `kills::a_report_keeps_its_own_games_kills` |
| `test_a_report_without_an_end_or_an_id` (1.10, 1.11) | `games::a_report_without_an_end_or_an_id` |
| `test_the_kill_bytes_named` (1.9) | `weapons::tests::the_kill_bytes_named` |
| `test_a_timed_season_ends_at_its_time` (1.12) | `seasons::a_timed_season_ends_at_its_time` |
| `test_a_games_kill_feed_goes_into_the_temp_discord_record` | **Dropped** with temp-discord (E3). The feed itself, kept and read back in words: `kills::a_kill_feed_is_kept_two_weeks_and_read_back_in_words` |

## test_tempdiscord.py (the stats relay, and the recorder)

| Python test | Rust |
|---|---|
| `test_scrubber_hides_addresses_and_devices_and_stands_in_for_ids` | The stand-ins: `standin::tests::a_stand_in_is_the_python_versions_own`. The scrubbing **dropped** with temp-discord (E3): nothing leaves the database to be scrubbed for |
| `test_stats_and_game_lines_become_events` | `serverlog`'s `lines_09::stats_and_game_lines_become_events`, `lines_010` (the 0.10 lines, 0.10.12's services line) |
| `test_records_events_and_players_without_anything_private` | **Dropped** with temp-discord (E3) |
| `test_every_server_is_captured_once_it_says_where_it_reports` | `plan::the_service_is_learned_from_the_log_and_off_is_left_alone`, `service::relay::tests::the_service_is_learned_from_the_log_only_where_the_file_leaves_it_to_the_program`; "back as it was as Huragok stops" is B1's: `e2e::a_servers_game_reports_…` (the file never written) |
| `test_two_refusals_in_a_row_stop_it_for_that_server` | `plan::two_refusals_in_a_row_stop_it_for_that_server_and_it_stays_aside` |
| `test_a_lookups_404_is_the_services_answer_never_a_refusal` | `plan::a_lookups_404_is_the_services_answer_never_a_refusal`, `relay::a_lookups_answer_is_passed_back_as_it_is` |
| `test_a_give_up_0_6_made_on_a_404_is_taken_back_once` | The exporter's (a give-up 0.6 made on a lookup's 404 comes over as none): `forrust::test_each_servers_relay_comes_over_with_its_port_and_a_real_give_up`, `db`'s `python_export::each_servers_relay_comes_over_with_its_port` |
| `test_a_give_up_holds_only_while_the_server_reports_to_that_service` | `plan::a_give_up_holds_only_while_the_server_reports_to_that_service` |
| `test_two_huragoks_reach_for_different_ports` | `relay::tests::two_huragoks_reach_for_different_ports` |
| `test_old_days_go_and_finished_ones_are_gzipped` | **Dropped** with the copy files (E3); what's kept compressed is zstd in the database (`tests::a_blob_comes_back_as_it_went_in_and_the_exporters_raw_frames_read_too`) and a kill feed goes after 14 days (`kills::a_kill_feed_is_kept_two_weeks_and_read_back_in_words`) |
| `test_players_are_polled_every_minute_while_a_game_is_on` | **Dropped** with the recorder (E3). Who's who for the kill feed is read at each new game and for an unknown engine number, at most every 5 s (`kills::a_kill_names_its_players_from_whos_who_and_asks_again_for_one_it_doesnt_know`, the service's `relay::ASK_EVERY`) |
| `test_capture_passes_reports_on_unchanged_and_keeps_a_copy` | `relay::the_relay_passes_reports_on_unchanged_and_hands_each_one_on`; the host's note and the file put back are B1's (never written) |
| `test_capture_finds_the_service_in_the_log_and_leaves_off_alone` | `plan::the_service_is_learned_from_the_log_and_off_is_left_alone` |
| `test_capture_answers_502_when_the_service_cant_be_reached` | `relay::the_relay_answers_502_when_the_service_cant_be_reached_or_isnt_known` |
| `test_a_renamed_server_takes_over_the_port_kept_under_its_old_name` | The port is the server's (by its id, known by its stats key), never its name's: `plan::a_servers_relay_row_is_kept_whole_and_its_port_listened_on_again`, `service`'s `identity::a_server_is_known_by_its_stats_key_and_a_rename_changes_its_name_alone` |
| `test_a_copied_server_learns_the_service_but_keeps_its_own_port` | A copied folder is held, never taken for the first (`service`'s `identity::a_copied_folder_is_held_and_never_taken_for_the_first`); each server its own port: `relay::a_server_listens_again_on_its_port_and_each_server_has_its_own` |
| `test_a_relay_address_nobody_knows_is_never_taken_for_the_service` | `plan::a_relay_address_nobody_knows_is_never_taken_for_the_service`, `relay::tests::a_relays_address_is_never_taken_for_the_service` |
| `test_readable_bodies` | The copies' readable form **dropped** (raw bytes are kept); a gzipped body read: `relay::a_gzipped_answer_is_passed_back_as_it_came_and_read_unzipped` |
| `test_the_relay_forwards_on_threads_of_its_own` | Each request a task of its own: `relay::a_service_that_hangs_holds_up_only_its_own_request` |
| `test_with_the_relay_off_a_server_is_never_pointed_at_it` | `plan::the_service_is_learned_from_the_log_and_off_is_left_alone` (`stats.relay` off), `service::relay::tests::a_server_reports_through_the_relay_or_on_its_own_and_why_is_said_once` (said once, the server's own `stats_server` used) |

## test_audit_0_6_1_boards.py, test_host_calls_boards.py, test_r010_integration.py

| Python test | Rust |
|---|---|
| `test_a_season_board_with_no_season_running_has_nobody` (2.2, 2.6, 2.7) | `boards::a_season_board_with_no_season_running_has_nobody`, `boards::tests::a_boards_title_says_what_when_and_where` |
| `test_ties_and_rates` (2.8, 2.9) | `boards::ties_and_rates` |
| `test_medal_choices_and_a_board_read_off_the_loop` (2.1, 2.4) | `boards::medal_choices_and_a_board_over_a_period`. Read off the loop: the queries are plain functions over a connection; the bot runs them where it can wait (the Discord bot's to do) |
| `test_a_season_over_has_its_own_window` (2.10) | `boards::a_season_over_has_its_own_window` |
| `test_counts_from_discord_toml_are_kept_in_range` (2.11) | The Discord bot's settings (later) |
| `test_a_tie_shares_its_place` | `boards::a_tie_shares_its_place` |
| `test_a_cards_medals_are_the_rarest_first` | `boards::a_cards_medals_are_the_rarest_first` |
| `test_red_against_blue_is_only_red_against_blue` | `boards::red_against_blue_is_only_red_against_blue` |
| `test_between_seasons_a_season_board_is_the_season_just_ended` | `boards::between_seasons_a_season_board_is_the_season_just_ended`; the boards' order in a channel is the bot's (later) |
| `test_everyone_tied_at_the_top_and_a_tie_as_players_see_it` | `boards::everyone_tied_at_the_top_and_a_tie_as_players_see_it` |
| `test_a_010_servers_reports_go_to_010s_stats_service` | `relay::tests::a_010_servers_reports_go_to_010s_stats_service`, `relay::tests::the_program_version_is_read_from_the_logs_first_lines` |

## The Discord bot's stats tests: their queries

The posts and the slash commands that say these are the bot's (later); the in-game commands are Vergil's
(`crates/vergil/src/engine/stats.rs`, tested in `crates/vergil/tests/rules/stats_in_game.rs`); the numbers they show are
here.

| Python test | Rust |
|---|---|
| `test_standings.py::test_a_board_is_a_query_over_whats_reported` | `boards::a_board_is_a_query_over_whats_reported` |
| `test_standings.py::test_stats_in_game` | `boards::stats_in_game_and_finding_a_player_by_the_name_they_played_under` (the line); `!stats` itself: Vergil's `stats_in_game::stats_in_game_are_a_players_record_from_every_game_reported` |
| `test_seasons_and_sides.py::test_faculty_start_a_season_and_it_runs_until_ended` | `seasons::faculty_start_a_season_and_it_runs_until_ended`, `boards::red_against_blue_over_a_season_and_a_period`; `!season`, `!newseason` and `!endseason`: Vergil's `stats_in_game::faculty_start_a_season_and_it_runs_until_ended` |
| `test_seasons_and_sides.py::test_a_season_given_a_length_ends_by_itself` | `seasons::a_timed_season_ends_at_its_time`; the service looks once a minute (`service`'s `relay::Relaying::tick`); `!newseason Spring 30d`: Vergil's `stats_in_game::a_season_given_a_length_ends_by_itself_at_its_time` |
| `test_seasons_and_sides.py::test_the_report_byte_says_the_weapon` | `weapons::tests::the_report_byte_says_the_weapon` |
| `test_seasons_and_sides.py::test_a_game_gets_its_carnage_report_and_its_rare_medals` | `boards::a_games_summary_has_its_best_and_every_medal`, `boards::a_cards_medals_are_the_rarest_first` |
| `test_seasons_and_sides.py::test_a_carnage_report_has_its_games_kills_to_see` | `kills::a_kill_feed_is_kept_two_weeks_and_read_back_in_words` |
| `test_audit_0_6_1_show.py::test_seasons_named_once_and_buttons_only_from_the_bot` (5.10) | `seasons::a_seasons_name_is_said_once`; the buttons are the bot's |
| `test_audit_0_6_1_show.py::test_red_against_blue_over_a_period` | `boards::red_against_blue_over_a_season_and_a_period` |

## More than the Python tests held

- `plan::busy_or_unreachable_isnt_a_refusal_and_a_report_taken_starts_the_count_again`, `plan::a_service_the_relay_cant_speak_to_reports_on_its_own`
  (`https://`: the relay speaks plain http), `service::relay::tests::a_relay_that_cant_listen_never_holds_the_server_up`.
- `relay::a_report_sent_in_chunks_or_waiting_to_be_told_to_continue_is_passed_on_whole`, `relay::tests::an_address_is_split_into_where_to_connect_and_what_to_call_it`.
- `games::a_match_posted_with_a_query_string_is_still_a_game` (the Python version's `stats.py:319`, below),
  `games::a_report_turned_down_then_taken_keeps_the_answer_that_counted`,
  `games::a_rebuild_works_every_report_out_again_and_keeps_what_came_over_as_rows_alone`,
  `python_export::a_rebuild_reads_the_exporters_reports_through_their_stand_ins`.
- `kills::a_new_round_isnt_a_new_game`, `kills::one_games_kills_are_capped_and_a_kill_with_nobody_in_it_isnt_kept`.
- `boards::a_board_of_one_server_counts_its_games_alone` (by `servers.id`, never a name).

## The Python bug this holds

`servers/stats.py:319`: the backfill compared a copy's path with `/v1/matches` exactly, but a report posted with a
query string (as the unlocks are: `?protocol=4`, and `?protocol=6` on 0.10.12) is stored live and never read back.
Held by `games::a_match_posted_with_a_query_string_is_still_a_game` (and the exporter splits the query off too:
`rustdb._match_reports`).

## Found on the real-server check

A test install's copy of a 0.10.12 server (`rust-service-test`, hidden, port 46180), 1 December 2026, its `stats_server` set
for the check to a fake stats service on 127.0.0.1:46183 (never the real one) and its relay's port kept at 46182: started
by the Rust service with the relay's address in its environment, it said `[stats] reporting to http://127.0.0.1:46182
as <key>`, and its `GET /health` and two `POST /v1/unlocks/lookup?protocol=6` reached the fake through the relay, as
sent (`ureq/2.12.1`). Its file was never written; its stats key appeared as it first reported, on the same `servers` row.
0.10.12's `[host] services:` line names `stats.ibigs.us:8792` whatever the server reports to (the relay's address, here):
only its `this build's defaults` part is the service an empty `stats_server` reports to, and it's learned from the log
only where the file leaves it to the program. No game was played (a report needs two identified players), so a real
report through the relay is still to see.
