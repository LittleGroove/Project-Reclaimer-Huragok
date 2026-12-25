# The Discord bot: what each Python test became

Every test of the Python bot (`supervisor/engine/tests/discordbot`, 48 files, 876 tests) and where its behaviour lives in Rust. Five kinds of entry:

- **held**: the Rust test (or tests) that hold the behaviour. `rules::` are `crates/discord/tests/rules` (against the fake Discord), `wire::` `crates/discord/tests/wire.rs` (the real web client and gateway against the fake over sockets), `name::tests::` the unit tests in `crates/discord/src`; `service`, `huragok`, `gui` and `vergil` name those crates' tests. One Rust test often holds several Python ones.
- **changed by design**: built, but differing from the Python test where a decision says so (named in the row, D1-D21 or the inventory's); the part that still applies is held by the test named.
- **waiting**: on the updater, a piece built only once Huragok's own updates were (the server card's update check: built and held now, 2 December 2026). Contact's transcripts waited on a decision until D22 (2 December 2026: they stay, and the bot asks for the Message Content intent when they're on): built and held now.
- **dropped**: gone by design: webhooks (D1), discord.toml as a file (settings are database rows), `[feeds] also`, the typed console (D4: a read-only feed channel per server instead), the Python terminal window, or another crate's (Vergil's in-game side).
- **gap**: a behaviour no Rust test holds yet. None are left (2 December 2026).

## Summary

| Python file | Tests | Held | Changed by design | Dropped | Waiting | Gap |
|---|---|---|---|---|---|---|
| test_a_real_fleet.py | 12 | 12 | 0 | 0 | 0 | 0 |
| test_a_working_day.py | 21 | 18 | 0 | 3 | 0 | 0 |
| test_answers_go.py | 7 | 6 | 0 | 1 | 0 | 0 |
| test_appeals.py | 19 | 19 | 0 | 0 | 0 | 0 |
| test_appeals_again.py | 11 | 11 | 0 | 0 | 0 | 0 |
| test_audit_0_6_1_links.py | 10 | 10 | 0 | 0 | 0 | 0 |
| test_audit_0_6_1_second.py | 3 | 2 | 1 | 0 | 0 | 0 |
| test_audit_0_6_1_show.py | 6 | 6 | 0 | 0 | 0 | 0 |
| test_audit_0_6_1_sides.py | 6 | 6 | 0 | 0 | 0 | 0 |
| test_audit_1106_discord.py | 12 | 9 | 0 | 3 | 0 | 0 |
| test_audit_2026_11.py | 16 | 16 | 0 | 0 | 0 | 0 |
| test_audit_findings.py | 46 | 37 | 1 | 8 | 0 | 0 |
| test_bot_running.py | 26 | 19 | 0 | 7 | 0 | 0 |
| test_cards_do_what_they_say.py | 18 | 16 | 1 | 1 | 0 | 0 |
| test_console.py | 30 | 1 | 0 | 29 | 0 | 0 |
| test_console_clear.py | 25 | 2 | 0 | 23 | 0 | 0 |
| test_contact.py | 27 | 27 | 0 | 0 | 0 | 0 |
| test_discord_config.py | 33 | 26 | 1 | 6 | 0 | 0 |
| test_discord_facts.py | 27 | 21 | 1 | 5 | 0 | 0 |
| test_discord_features.py | 25 | 21 | 0 | 4 | 0 | 0 |
| test_discord_guide.py | 8 | 0 | 0 | 8 | 0 | 0 |
| test_discord_outbox.py | 18 | 18 | 0 | 0 | 0 | 0 |
| test_discord_rules.py | 8 | 8 | 0 | 0 | 0 | 0 |
| test_feeds.py | 52 | 45 | 0 | 7 | 0 | 0 |
| test_first_install.py | 15 | 13 | 0 | 2 | 0 | 0 |
| test_host_calls_sides.py | 5 | 5 | 0 | 0 | 0 | 0 |
| test_it_says_what_it_did.py | 46 | 37 | 0 | 9 | 0 | 0 |
| test_its_all_wired_in.py | 8 | 5 | 0 | 3 | 0 | 0 |
| test_links.py | 7 | 7 | 0 | 0 | 0 | 0 |
| test_notes_and_flags.py | 15 | 14 | 0 | 1 | 0 | 0 |
| test_nothing_gets_out.py | 20 | 17 | 0 | 3 | 0 | 0 |
| test_reports.py | 25 | 25 | 0 | 0 | 0 | 0 |
| test_roles.py | 6 | 6 | 0 | 0 | 0 | 0 |
| test_says_how_far.py | 4 | 4 | 0 | 0 | 0 | 0 |
| test_seasons_and_sides.py | 11 | 9 | 0 | 2 | 0 | 0 |
| test_server_panel.py | 13 | 13 | 0 | 0 | 0 | 0 |
| test_settings_checked.py | 12 | 10 | 1 | 1 | 0 | 0 |
| test_slash.py | 27 | 24 | 0 | 3 | 0 | 0 |
| test_staff_tools.py | 27 | 26 | 1 | 0 | 0 | 0 |
| test_standings.py | 4 | 3 | 0 | 1 | 0 | 0 |
| test_status.py | 22 | 21 | 0 | 1 | 0 | 0 |
| test_tickets.py | 62 | 60 | 0 | 2 | 0 | 0 |
| test_warning_cards.py | 3 | 3 | 0 | 0 | 0 | 0 |
| test_when_discord_goes_wrong.py | 13 | 12 | 0 | 1 | 0 | 0 |
| test_who_and_pings.py | 15 | 15 | 0 | 0 | 0 | 0 |
| test_who_is_who.py | 7 | 7 | 0 | 0 | 0 | 0 |
| test_window_and_files.py | 34 | 18 | 0 | 16 | 0 | 0 |
| test_word_list_reports.py | 9 | 9 | 0 | 0 | 0 | 0 |
| **All** | **876** | **719** | **7** | **150** | **0** | **0** |

## test_a_real_fleet.py

| Python test | Rust |
|---|---|
| `test_banning_someone_who_left_goes_to_a_server_thats_up` | `vergil rules::from_discord::a_command_from_discord_is_the_members_with_their_id_in_the_ledger`, `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did` |
| `test_looking_someone_up_doesnt_care_whats_stopped` | `rules::fleet::looking_someone_up_doesnt_care_whats_stopped_and_with_nothing_up_acting_says_so` |
| `test_a_cards_button_when_the_server_on_the_card_has_stopped` | `rules::fleet::a_cards_button_when_the_server_on_the_card_has_stopped_runs_where_one_is_up` |
| `test_with_nothing_up_it_says_so` | `rules::fleet::looking_someone_up_doesnt_care_whats_stopped_and_with_nothing_up_acting_says_so` |
| `test_where_to_run_goes_where_the_player_is` | `vergil rules::from_discord::a_command_that_needs_a_server_runs_on_the_one_given` |
| `test_switching_features_quickly_is_answered_every_time_and_registered_once` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may`, `rules::signing_in::registration_waits_after_four_in_two_minutes` |
| `test_a_press_doesnt_wait_when_discord_says_to_wait` | `rules::buttons::every_answer_goes_within_three_seconds_and_once` |
| `test_many_changes_over_time_stay_under_discords_limit` | `rules::signing_in::registration_waits_after_four_in_two_minutes`, `rules::tickets::a_busy_channel_keeps_discords_pace_and_nothing_is_refused` |
| `test_a_switch_that_needs_a_new_sign_in_gets_its_answer_first` | `rules::fleet::a_switch_that_needs_a_new_sign_in_gets_its_answer_first` (the switch that needs one is role sync's members intent: the typed console's Message Content is gone, D4) |
| `test_two_quick_switches_that_need_a_sign_in_are_one_sign_in` | `rules::fleet::quick_switches_that_need_a_sign_in_are_one_sign_in` |
| `test_stage_3_from_end_to_end_on_a_fleet` | `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it`, `service rules::discord::a_claim_code_made_over_the_local_connection_makes_whoever_types_it_faculty`, `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did`, `rules::people::a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports` |
| `test_a_stopped_server_isnt_called_healthy` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |

## test_a_working_day.py

| Python test | Rust |
|---|---|
| `test_moderators_in_game_hear_of_a_report` | `rules::reports::moderators_in_game_hear_of_a_report_unless_the_setting_says_not_to` |
| `test_a_setting_stops_that` | `rules::reports::moderators_in_game_hear_of_a_report_unless_the_setting_says_not_to` |
| `test_one_report_makes_a_sound` | `rules::people::enough_different_reporters_ping_staff_once` |
| `test_reports_lists_whats_open_in_game` | `vergil rules::from_discord::the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs` |
| `test_old_chat_isnt_shown_as_what_they_just_said` | `rules::people::calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart` |
| `test_a_clip_sent_second_is_kept` | `rules::reports::a_clip_sent_second_is_added_to_the_report_and_kept` (built: /report takes a clip or a screenshot, `proof`) |
| `test_faulted_changes_the_top_of_the_card_and_pings` | `rules::reports::faulted_after_a_crash_changes_the_top_of_its_card_and_pings` |
| `test_acknowledging_a_server_thats_still_down_doesnt_file_it` | `rules::alerts::a_server_back_closes_its_alert_with_how_long_it_was_down` |
| `test_stopping_it_for_the_night_closes_its_trouble` | `rules::alerts::a_server_stopped_by_someone_ends_what_was_wrong_with_it` |
| `test_a_failed_update_closes_when_one_works` | `rules::signing_in::huragoks_start_is_said_once_the_bot_is_in_its_discord_and_not_after_a_sign_in_long_after` |
| `test_tickets_carries_a_shift_change` | `rules::answers::tickets_lists_whats_open_status_is_for_anyone_and_mods_says_which_staff_are_on` |
| `test_a_card_says_where_they_are_now` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_the_reporter_hears_when_staff_act` | `rules::people::acting_on_a_report_upholds_it_and_tells_the_reporter` |
| `test_a_reporter_in_game_hears_too_and_only_once` | `rules::people::acting_on_a_report_upholds_it_and_tells_the_reporter` |
| `test_a_muted_player_is_told_their_commands_wont_work` | drop: Vergil's (the in-game side, crates/vergil) |
| `test_a_moderator_can_see_a_server_they_cant_power` | `rules::board::an_alert_has_a_way_to_the_server_card_and_a_moderator_sees_it_without_the_power_buttons`, `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` (found /server refused to moderators: anyone with a rank sees the card, its power buttons only for `commands.power_rank` and above) |
| `test_a_ladder_with_no_words_for_voice` | drop: Vergil's ladder (crates/vergil) |
| `test_the_board_says_stopped_and_stays_up_for_a_countdown` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_seeding_goes_when_the_server_does` | `rules::feed::a_seeding_ping_goes_when_its_server_does` (built: a seeding ping was kept by nothing and stayed up through a crash; it is kept by its server now and goes when the server crashes, hangs, faults or fails to start, still going at its own time otherwise) |
| `test_an_acted_on_report_finishes_itself` | `rules::reports::a_report_acted_on_files_itself_after_acted_after_hours` |
| `test_the_settings_file_changing_is_said` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |

## test_answers_go.py

| Python test | Rust |
|---|---|
| `test_the_lengths_are_settings_and_a_private_one_cant_outlive_its_token` | `rules::answers::a_private_answer_is_taken_down_when_its_minutes_are_up_and_one_set_to_stay_stays` |
| `test_an_answer_goes_from_their_screen` | `rules::answers::a_private_answer_is_taken_down_when_its_minutes_are_up_and_one_set_to_stay_stays` |
| `test_nothing_goes_if_its_set_to_stay` | `rules::answers::a_private_answer_is_taken_down_when_its_minutes_are_up_and_one_set_to_stay_stays` |
| `test_tickets_lists_whats_waiting_with_links` | `rules::answers::tickets_lists_whats_open_status_is_for_anyone_and_mods_says_which_staff_are_on` |
| `test_flags_can_be_listed` | `rules::warnings::flags_can_be_listed_with_why` |
| `test_saying_hello_shows_each_channel_works_and_goes_again` | `rules::setup::test_posts_one_from_each_part_and_takes_them_down` |
| `test_the_gallery_doesnt_stay_in_the_channel` | drop: the message gallery isn't built (the GUI will show the messages) |

## test_appeals.py

| Python test | Rust |
|---|---|
| `test_its_a_card_with_the_case_and_their_answers` | `rules::people::an_appeal_lifted_from_its_card_lifts_the_ban_and_tells_them_by_dm` |
| `test_lifting_it_unbans_tells_them_and_closes_it` | `rules::people::an_appeal_lifted_from_its_card_lifts_the_ban_and_tells_them_by_dm` |
| `test_shortening_a_ban_makes_it_a_kick_with_a_time` | `rules::answers::shortening_a_ban_from_its_appeal_makes_it_a_kick_with_a_time_and_needs_one` |
| `test_shortening_needs_a_time` | `rules::answers::shortening_a_ban_from_its_appeal_makes_it_a_kick_with_a_time_and_needs_one` |
| `test_denying_it_says_why_and_lifts_nothing` | `rules::answers::an_appeal_denied_asks_why_lifts_nothing_and_tells_them` |
| `test_closing_it_tells_nobody_and_it_cant_be_decided_after` | `rules::answers::an_appeal_denied_asks_why_lifts_nothing_and_tells_them`, `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log` |
| `test_denying_needs_a_reason` | `rules::answers::an_appeal_denied_asks_why_lifts_nothing_and_tells_them` |
| `test_only_staff_can_decide` | `rules::buttons::a_refusal_comes_before_the_form_opens` |
| `test_lifting_it_in_game_decides_it_too` | `rules::appeals::a_lift_in_game_decides_the_appeals_card_and_they_hear` |
| `test_if_they_cant_be_told_the_card_says_so` | `rules::appeals::if_they_cant_be_told_the_card_says_so` |
| `test_telling_them_can_be_off` | `rules::appeals::telling_them_how_it_went_can_be_off` |
| `test_nothing_against_them_nothing_to_appeal` | `rules::people::an_appeal_with_nothing_to_appeal_or_one_waiting_is_said_plainly` |
| `test_only_what_the_setting_says_can_be_appealed` | `rules::appeals::only_what_the_setting_says_can_be_appealed` |
| `test_the_code_from_their_ban_finds_them_without_a_name` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_a_setting_puts_the_code_in_the_bans_message` | `rules::appeals::a_setting_puts_the_code_in_the_bans_message_and_the_record_keeps_the_reason_alone` (built: the bot hands Vergil `appeals.in_reason` while it takes appeals, and Vergil adds it to a ban's message as it goes out, `{code}` the player's code from the one book /appeal reads; on a ban for good, or a timed kick when `appeals.for` has kicks) |
| `test_only_one_at_a_time` | `rules::people::an_appeal_with_nothing_to_appeal_or_one_waiting_is_said_plainly` |
| `test_after_a_decision_they_wait_unless_something_new_is_against_them` | `rules::answers::a_wait_picked_on_denial_holds_until_its_time_and_something_new_against_them_can_still_be_appealed` |
| `test_their_message_line_can_be_off` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_the_command_is_only_there_when_wanted` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |

## test_appeals_again.py

| Python test | Rust |
|---|---|
| `test_no_more_appeals_is_for_whoever_appealed` | `rules::answers::a_denial_says_when_they_can_appeal_again_no_more_is_for_whoever_appealed_and_letting_them_again_tells_them` |
| `test_with_the_code_its_the_player_who_waits` | `rules::appeals::with_the_code_its_the_player_who_waits` |
| `test_everyone_on_a_card_waits_as_their_own` | `rules::appeals::everyone_on_a_card_waits_as_their_own` |
| `test_a_wait_someone_picked_is_the_wait_for_anyone_asking` | `rules::answers::a_wait_picked_on_denial_holds_until_its_time_and_something_new_against_them_can_still_be_appealed` |
| `test_leaving_the_form_as_it_comes_is_the_usual_wait` | `rules::appeals::leaving_the_form_as_it_comes_is_the_usual_wait` |
| `test_something_new_against_them_can_still_be_appealed` | `rules::appeals::something_new_against_them_can_still_be_appealed` |
| `test_let_them_appeal_again_undoes_it_and_tells_them` | `rules::answers::a_denial_says_when_they_can_appeal_again_no_more_is_for_whoever_appealed_and_letting_them_again_tells_them` |
| `test_a_lifted_appeal_has_nothing_to_let_again` | `rules::answers::a_denial_says_when_they_can_appeal_again_no_more_is_for_whoever_appealed_and_letting_them_again_tells_them` |
| `test_already_says_when_and_shows_staff_the_card` | `rules::people::an_appeal_with_nothing_to_appeal_or_one_waiting_is_said_plainly` |
| `test_a_player_id_will_do_for_someone_whos_forgotten_their_old_name` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_appeals_go_to_their_own_channel_once_its_set_and_reports_until_then` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |

## test_audit_0_6_1_links.py

| Python test | Rust |
|---|---|
| `test_rank_roles_wait_while_linking_is_off` | `rules::feed::rank_roles_follow_huragoks_ranks_and_a_role_given_by_hand_is_taken_off` |
| `test_a_rank_role_given_by_hand_counts_for_nothing` | `rules::feed::rank_roles_follow_huragoks_ranks_and_a_role_given_by_hand_is_taken_off` |
| `test_faculty_say_whose_code_it_is_and_unlinking_takes_it_back` | `rules::people::faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank` |
| `test_faculty_kept_to_admin_in_game_arent_made_faculty_by_a_link` | `ranks::tests::a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say` |
| `test_a_big_look_asks_for_a_few_hundred_changes_at_a_time` | `rules::fleet::a_big_look_asks_for_a_few_hundred_changes_at_a_time` |
| `test_a_role_with_two_jobs_or_one_the_bot_cant_give_waits` | `rules::fleet::a_role_on_two_ranks_or_a_top_role_that_cant_be_one_waits_and_says_why` |
| `test_unlinking_someone_else_takes_an_admin_everywhere_and_never_a_higher_rank` | `rules::people::faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank` |
| `test_wrong_codes_are_limited` | `rules::people::link_codes_go_from_the_game_to_discord_three_an_hour_one_player_one_member` |
| `test_old_owners_and_new_faculty_both_count` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_rank_roles_scope_and_faculty_by_their_user_id` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |

## test_audit_0_6_1_second.py

| Python test | Rust |
|---|---|
| `test_a_role_for_one_server_is_worn_with_the_one_for_every_server` | changed by design (D14, 02-inventory C1 and C2): a rank is every server's (one `ranks` table, no one-server rank; Vergil's PORTED.md drops "or this one's" by C2), so there's no one-server rank role to wear beside an every-server one: each rank's role is `ranks::rank_roles`, held by `rules::feed::rank_roles_follow_huragoks_ranks_and_a_role_given_by_hand_is_taken_off` |
| `test_a_rejoin_isnt_a_switch_and_most_apart_is_kept_in_range` | `sides::tests::moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart` |
| `test_an_unlink_gives_back_the_rank_a_claim_took_and_two_by_one_name_are_asked_apart` | `rules::people::faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank` |

## test_audit_0_6_1_show.py

| Python test | Rust |
|---|---|
| `test_names_are_cleaned_once_and_a_hidden_one_never_shows` | `rules::stats::names_show_as_players_chose_and_one_vergil_wouldnt_let_in_a_game_never_shows` |
| `test_a_board_fits_discord` | `rules::board::a_board_of_25_long_names_or_a_long_map_typed_in_fits_discord` |
| `test_kept_boards_stay_while_discord_isnt_read` | `rules::board::kept_boards_stay_while_discord_isnt_read` |
| `test_seasons_named_once_and_buttons_only_from_the_bot` | `rules::stats::a_season_begun_and_over_is_said_in_the_games_feed_with_its_score_and_leaders` |
| `test_a_change_to_the_boards_shows_at_the_next_tick` | `rules::stats::the_boards_are_kept_one_message_each_edited_only_when_changed_and_one_taken_off_goes` |
| `test_red_against_blue_over_a_period` | `rules::stats::stats_is_a_service_record_and_leaderboard_any_stat_period_or_season_privately` |

## test_audit_0_6_1_sides.py

| Python test | Rust |
|---|---|
| `test_a_swap_stops_when_its_first_half_doesnt_happen` | `rules::fleet::a_swap_stops_when_its_first_half_doesnt_happen` |
| `test_a_swap_is_made_a_move_at_a_time` | `sides::tests::moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart`, `rules::sides::a_member_chooses_a_side_in_game_and_is_put_on_it_as_the_round_is_played_and_told_once_it_shows` |
| `test_joins_together_move_someone_once` | `rules::sides::a_member_chooses_a_side_in_game_and_is_put_on_it_as_the_round_is_played_and_told_once_it_shows` |
| `test_respawn_and_sides_never_move_players_at_once` | `vergil rules::from_discord::a_sides_move_is_the_consoles_team_and_never_goes_alongside_a_respawn` |
| `test_a_leave_lets_a_waiting_move_happen_and_the_first_to_join_goes_first` | `rules::sides::a_move_that_would_empty_a_team_waits_and_a_free_for_all_moves_nobody` |
| `test_a_side_is_a_players_never_the_discord_consoles` | `rules::sides::a_linked_member_chooses_here_and_a_season_ending_clears_every_side_when_the_host_says_so` |

## test_audit_1106_discord.py

| Python test | Rust |
|---|---|
| `test_a_name_with_a_space_is_one_player_never_a_player_and_a_reason` | `people::tests::a_reported_name_with_spaces_is_quoted` |
| `test_a_number_in_a_command_with_no_server_box_isnt_guessed` | `vergil rules::from_discord::a_command_that_needs_a_server_runs_on_the_one_given` |
| `test_pardon_strike_on_a_card_whose_list_was_taken_off_clears_only_that_list` | `rules::strikes::clear_strikes_on_a_card_whose_list_was_taken_off_clears_only_that_list` (found every Vergil strike card missing: the ledger of strikes was read with a column that isn't there, `strikes.by`; and Clear strikes and a card's Strike sent the list's name in quotes, which Vergil read as no list) |
| `test_a_card_that_heard_a_word_pardons_only_the_strikes_that_joined_it` | `rules::strikes::a_card_that_heard_a_word_clears_only_the_strikes_that_joined_it` |
| `test_name_and_all_are_offered_however_many_lists` | `rules::strikes::name_and_all_are_offered_however_many_lists_there_are` (not built: /strike and /clearstrikes had no list box offered as it's typed; built) |
| `test_changebanword_keeps_what_its_left_empty` | drop: Vergil's command (crates/vergil) |
| `test_yes_pressed_twice_sends_it_once` | `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log` |
| `test_strikes_offered_on_a_dry_run_server_count_as_the_strike_would` | drop: Vergil's (crates/vergil) |
| `test_a_rule_box_that_isnt_a_list_is_refused_never_a_reason` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_the_cards_strike_on_a_list_taken_off_says_so_and_shows_no_id` | `rules::strikes::a_cards_strike_on_a_list_taken_off_while_its_form_was_open_says_so_names_the_lists_and_shows_no_id` |
| `test_clearstrikes_with_only_a_reason_clears_everything` | drop: Vergil's command (crates/vergil) |
| `test_a_strike_that_bans_from_a_moderator_goes_to_the_admins_and_a_one_server_rank_cant_remove` | `vergil rules::from_discord::nobody_acts_from_discord_on_their_own_rank_or_above`, `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |

## test_audit_2026_11.py

| Python test | Rust |
|---|---|
| `test_a_time_anywhere_in_a_kick_takes_the_rank_held_everywhere` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_a_one_server_moderator_cant_confirm_a_kick_off_every_server_from_the_card` | `rules::appeals::a_moderator_through_a_role_for_one_server_confirms_a_kick_off_every_server_from_its_card` (its across_servers off half, where the Confirm was refused, is gone: C2, moderation is every server's and a rank on one server is a rank on all) |
| `test_a_one_server_rank_cant_reach_every_server_from_the_console_or_the_player_box` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_a_form_opened_about_one_player_does_nothing_once_the_card_is_about_another` | `rules::buttons::a_press_from_an_old_copy_says_where_the_card_is` |
| `test_confirm_pressed_twice_acts_once` | `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log`, `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_a_moderators_pick_from_the_list_is_found` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_the_claim_code_stops_working_for_whoever_ran_out_of_tries` | `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person` |
| `test_a_public_answer_never_shows_a_whole_id` | `ranks::tests::whole_ids_are_for_admins_and_never_for_everyone`, `rules::buttons::whole_ids_are_cut_below_admin` |
| `test_a_pick_just_offered_is_the_last_forgotten` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_close_pressed_twice_on_a_contact_thread_keeps_one_transcript` | `rules::contact::closing_it_keeps_a_transcript_where_its_card_ends_up_once_however_often_its_pressed` (D22; closing twice closes once and says so once in the thread: `rules::contact::closing_it_says_so_in_the_thread_locks_it_and_files_the_card_once_however_often_its_pressed`) |
| `test_a_clip_that_cant_be_posted_keeps_its_link` | `rules::reports::a_clip_that_cant_be_posted_keeps_its_link` (a post Discord refuses, or a download that fails, points at the file while Discord keeps it) |
| `test_shortening_by_someone_admin_on_one_server_lifts_nothing` | `rules::appeals::shortening_by_someone_admin_through_a_role_for_one_server_lifts_nothing_a_faculty_gave`, `rules::appeals::a_mute_shortened_is_a_mute_with_a_time` (its across_servers off half is gone: C2) |
| `test_a_kept_post_tried_again_while_discord_is_down_is_one_job` | `outbox::tests::a_keyed_job_takes_the_waiting_ones_place_and_only_the_newest_is_sent`, `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_an_error_answer_that_cant_be_read_is_tried_again` | `rest::tests::a_page_that_isnt_discords_or_its_own_trouble_is_unreachable_never_a_refusal` |
| `test_a_board_refused_reaches_the_refused_channels` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_ticket_card_discord_took_but_answered_late_for_is_one_card` | `rules::tickets::a_card_discord_took_but_whose_answer_was_lost_is_one_card_its_nonce_the_same_on_every_try` |

## test_audit_findings.py

| Python test | Rust |
|---|---|
| `test_every_panel_builds_and_fits` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_a_kicks_reason_cant_change_what_it_does` | `people::tests::a_reported_name_with_spaces_is_quoted`, `moderation::tests::a_length_is_read_however_its_written` |
| `test_a_bans_reason_is_only_its_reason` | `people::tests::a_reported_name_with_spaces_is_quoted` |
| `test_a_failed_lift_leaves_the_appeal_open_and_says_nothing_to_them` | `rules::staff::a_lift_that_didnt_go_through_leaves_the_appeal_open_and_tells_them_nothing` |
| `test_shortening_when_the_new_time_doesnt_go_on_says_so_and_stays_open` | `rules::staff::a_shortening_that_cant_go_on_says_so_before_anything_is_lifted_and_stays_open` (found: a kick's appeal shortened by a moderator was refused, as it lifted with `!unban` and kicked again with `!ban`, and past a moderator's longest kick it would have lifted first; now a kick is pardoned and kicked again, a mute unmuted and muted again, and a moderator's longest kick is checked before anything's lifted) |
| `test_a_failed_press_on_a_report_isnt_it_being_acted_on` | `rules::staff::a_press_on_a_report_that_didnt_go_through_isnt_acting_on_it` |
| `test_a_press_that_failed_leaves_the_next_thing_they_do_its_own_card` | `rules::staff::after_a_press_the_next_thing_they_do_to_that_player_is_a_card_of_its_own` |
| `test_a_confirmed_request_that_failed_isnt_marked_confirmed` | `rules::staff::a_confirmed_request_that_failed_isnt_marked_confirmed_and_one_that_went_through_is` (built in Vergil: a confirmed request was marked confirmed whatever the console answered; it's decided once what ran has left its mark, a ledger entry or a strike, and the console's answer is in, the Python version's `_acted`; turned down, it stays waiting and the confirmer hears so) |
| `test_a_number_alone_isnt_guessed_when_several_servers_are_up` | `vergil rules::from_discord::a_command_that_needs_a_server_runs_on_the_one_given` |
| `test_two_people_with_a_name_on_different_servers_arent_guessed` | `rules::commands::a_name_on_two_servers_isnt_guessed_and_one_picked_from_the_list_goes_where_they_are` |
| `test_lifting_goes_where_it_was_given` | drop: Vergil's (crates/vergil: lifting goes where it was given) |
| `test_a_hung_servers_picture_isnt_trusted` | `rules::staff::a_server_whose_console_isnt_answering_isnt_trusted_for_whos_on` |
| `test_a_report_of_a_name_two_people_share_isnt_guessed` | `rules::staff::a_report_of_a_name_two_players_share_isnt_guessed` (found: /report of a name two players share said nobody of that name had been seen; now it says there's more than one) |
| `test_picking_between_players_shows_a_plain_player_each_ones_tag` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids`, `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_a_rank_for_one_server_counts_on_that_server` | `vergil rules::from_discord::a_command_that_needs_a_server_runs_on_the_one_given` |
| `test_faculty_taken_off_cant_go_on_using_an_open_panel` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_asking_about_updates_gets_its_answer_however_long_that_takes` | `rules::setup::the_server_cards_check_for_updates_only_looks_so_any_staff_member_may_and_the_card_says_what_came_back` (built over the updater: the card says it's looking at once, and edits itself with what GitHub said whenever it answers) |
| `test_a_panel_thats_gone_says_so` | `rules::setup::a_panel_from_before_a_restart_still_works` |
| `test_something_failing_in_a_panel_gets_a_word_back` | `rules::buttons::every_answer_goes_within_three_seconds_and_once` |
| `test_a_long_answer_is_measured_as_it_goes_out` | `card::tests::a_card_never_goes_over_discords_six_thousand_characters` |
| `test_emptying_the_questions_doesnt_kill_appeal` | `rules::staff::an_appeal_with_no_questions_left_still_opens_its_form` |
| `test_two_categories_the_same_dont_kill_the_contact_button` | `rules::staff::contact_categories_named_twice_blank_or_too_long_still_make_a_form_discord_takes` (found: two the same, a blank one or one over 100 characters made a form Discord refuses; each is trimmed, cut to 100 and kept once) |
| `test_ticket_buttons_named_twice_are_one_button` | `rules::staff::ticket_buttons_named_twice_are_one_button` |
| `test_a_ban_only_on_huragoks_own_list_can_be_appealed` | `rules::people::an_appeal_lifted_from_its_card_lifts_the_ban_and_tells_them_by_dm` |
| `test_an_unmute_the_server_refused_still_counts_as_off_the_list` | drop: Vergil's (crates/vergil) |
| `test_banall_of_a_timed_ban_stays_a_kick` | drop: Vergil's (crates/vergil) |
| `test_a_pardon_typed_in_the_console_reaches_the_record` | drop: Vergil's ledger (crates/vergil); the bot follows the ledger (nopast, kickcard) |
| `test_an_unban_by_a_command_means_no_banned_elsewhere` | changed by design (C2, 02-inventory: moderation is always every server's): a ban is never one server's, so there's no "banned elsewhere" to clear; what's in force is the one `standing` table, lifted by an unban (`rules::commands::a_whole_id_is_always_answered_in_the_list_saying_how_they_stand_and_lifts`) |
| `test_an_admin_cant_reach_faculty_by_their_address` | drop: Vergil's (crates/vergil) |
| `test_one_switch_is_one_sign_in_however_often_the_part_looks` | `rules::signing_in::signing_in_reads_the_token_and_the_portals_switches_first_and_counts_each_login` |
| `test_a_switch_the_portal_has_off_costs_no_sign_in` | `rules::signing_in::role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it` |
| `test_a_change_while_commands_are_being_registered_isnt_lost` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_discord_going_away_isnt_huragok_failing` | `outbox::tests::no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through`, `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it` |
| `test_a_card_doesnt_go_where_everyone_can_read` | `rules::tickets::a_private_feed_never_posts_where_everyone_can_read` |
| `test_with_discord_not_read_yet_it_doesnt_hold_things_up` | `rules::tickets::nothing_of_the_past_is_posted_when_the_bot_starts` |
| `test_the_console_doesnt_run_where_everyone_can_read_unless_its_allowed` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_after_the_bot_is_removed_and_added_back_a_card_is_posted_again_once` | `rules::tickets::a_card_someone_deleted_is_posted_again_and_its_ticket_goes_on`, `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_changing_the_voice_doesnt_strand_the_cards_already_up` | `rules::staff::changing_the_voice_leaves_the_cards_already_up_where_they_are` (D1, D2: every post is the bot's own, a part is its embed's author line, so a card is edited whatever the voice) |
| `test_contact_keeps_its_private_thread_when_cards_have_threads` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_a_kept_post_stays_while_things_are_only_unknown` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_a_ticket_whose_post_was_refused_gets_another_go` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_one_bad_card_doesnt_stop_a_whole_channel` | `outbox::tests::a_refusal_is_never_tried_again` |
| `test_a_wrong_webhook_address_isnt_a_bad_token` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_status_boards_dead_webhook_stops_being_asked` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_uptime_alone_isnt_worth_an_edit` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_every_setting_is_read_by_something` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |

## test_bot_running.py

| Python test | Rust |
|---|---|
| `test_a_new_file_changes_nothing_and_connects_nowhere` | `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_the_bot_signs_in_says_who_it_is_and_registers_its_commands_once` | `rules::signing_in::signing_in_reads_the_token_and_the_portals_switches_first_and_counts_each_login`, `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them`, `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it` |
| `test_the_token_goes_nowhere_but_discord` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said`, `rest::tests::a_call_never_shows_an_interactions_token` |
| `test_a_refused_token_stops_it_without_spending_a_login_and_a_good_one_brings_it_back` | `rules::signing_in::a_bad_token_never_costs_a_login`, `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said` |
| `test_a_name_in_the_file_becomes_its_id` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_invited_without_the_commands_scope_it_says_so_and_tries_again` | `rules::fleet::invited_without_the_commands_scope_it_says_so_and_tries_again` |
| `test_joining_its_discord_later_brings_it_up` | `rules::setup::until_a_discord_is_picked_the_commands_are_wherever_the_bot_is_and_once_one_is_they_leave_the_rest` |
| `test_a_slow_down_on_a_real_webhook_address_is_seconds_and_the_post_arrives` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_long_wait_is_on_the_dashboard_until_it_is_over` | `rules::fleet::a_long_wait_is_on_the_discord_page_until_it_is_over` |
| `test_past_the_logins_a_day_it_stays_off` | `rules::signing_in::logins_stop_at_the_days_allowance` |
| `test_going_to_webhook_mode_signs_the_bot_out` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_broken_file_on_a_reload_keeps_what_is_in_force_and_says_so` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_a_broken_file_at_the_start_leaves_the_bot_off_and_the_servers_alone` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_claim_makes_faculty_once_and_picks_the_discord` | `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person`, `service rules::discord::a_claim_code_made_over_the_local_connection_makes_whoever_types_it_faculty` |
| `test_another_discord_gets_nothing_from_it` | `facts::tests::another_discords_news_changes_nothing_here_and_leaving_forgets_it_all` |
| `test_a_role_alone_is_never_an_faculty` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_the_check_says_what_is_wrong_first` | `rules::setup::check_says_what_each_thing_still_needs` |
| `test_the_test_posts_as_each_persona_through_the_bots_webhook` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_without_manage_webhooks_it_posts_as_itself` | `card::tests::each_post_shows_its_part_in_the_author_line_with_its_face` |
| `test_the_gallery_shows_every_message_to_whoever_asked` | drop: the message gallery isn't built (the GUI will show the messages) |
| `test_setup_writes_what_is_picked_to_the_file_comments_kept` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_the_messages_panel_changes_one_line` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may`, `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_the_features_panel_switches_what_is_built` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_removing_the_bot_and_adding_it_back_brings_its_commands_back` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_commands_gone_while_it_was_down_are_put_back_as_it_signs_in` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_if_discord_wont_say_whats_there_it_goes_by_what_it_sent` | `rules::fleet::if_discord_wont_say_whats_there_it_goes_by_what_it_sent` |

## test_cards_do_what_they_say.py

| Python test | Rust |
|---|---|
| `test_a_report_can_be_muted_warned_and_struck` | `rules::people::acting_on_a_report_upholds_it_and_tells_the_reporter`, `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did` |
| `test_a_refusal_comes_before_the_form_not_after_it` | `rules::buttons::a_refusal_comes_before_the_form_opens` |
| `test_acting_on_a_card_says_nothing_unless_it_fails` | `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did` |
| `test_a_kick_on_someone_whos_left_asks_for_a_time_up_front` | `rules::cards::a_kick_on_someone_whos_left_asks_for_a_time_up_front_and_without_one_needs_them_on` |
| `test_a_label_gone_stale_says_so_and_the_card_catches_up` | `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |
| `test_every_live_card_on_a_player_follows_how_they_stand` | `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |
| `test_banned_on_one_server_and_on_another_still_has_buttons` | changed by design (D14, the inventory's C2: `across_servers = false` is dropped, so every ban is every server's and nobody is banned on one server alone; the card it was about, "joined, and banned elsewhere", has nothing to be about) |
| `test_banned_on_one_server_is_banned_on_the_next_with_across_on` | drop: Vergil's every-server bans (crates/vergil) |
| `test_a_wrong_strike_can_be_taken_back_from_its_card` | `rules::cards::a_strikes_card_has_the_buttons_the_settings_name_then_clear_strikes_discuss_and_acknowledge` |
| `test_one_person_rejoining_is_one_card` | `rules::cards::one_person_rejoining_after_a_kick_is_one_card` |
| `test_sign_in_failures_are_one_card_that_closes_itself` | `rules::cards::sign_in_failures_are_one_card_that_closes_itself` (the service hands the bot its console's refusals and sign-ins: `rcon.auth_failed`, `rcon.connected`) |
| `test_running_slowly_closes_itself_when_its_healthy_again` | `rules::alerts::performance_alerts_wait_the_grace_after_a_start`, `rules::alerts::a_server_back_closes_its_alert_with_how_long_it_was_down` |
| `test_an_alert_reopened_isnt_the_next_incident` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart` |
| `test_a_second_press_of_close_does_nothing` | `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log` |
| `test_a_lost_move_isnt_left_behind` | `rules::cards::a_lost_move_leaves_no_copy_behind` |
| `test_automatic_tickets_finish_themselves_by_kind` | `rules::alerts::a_server_back_closes_its_alert_with_how_long_it_was_down`, `rules::tickets::stale_tickets_are_filed_after_their_time_and_peoples_wait` |
| `test_a_line_sent_to_its_own_channel_stays_what_it_was` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_faculty_can_be_kept_to_admin_rank_in_game` | `ranks::tests::a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say` |

## test_console.py

| Python test | Rust |
|---|---|
| `test_a_console_line_runs_and_its_answer_comes_back_as_a_reply` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_bang_is_a_huragok_command_with_your_rank` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_on_probation_a_line_is_a_request` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_people_without_a_rank_arent_heard` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_or_their_lines_can_be_deleted` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_elsewhere_nothing_is_a_line` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_raw_lines_are_for_admins_unless_the_host_says` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_raw_can_be_off_for_everyone` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_the_relays_checks_hold_a_line_to_its_rank` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_moderators_see_the_start_of_an_id_unless_the_host_says` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_one_line_at_a_time` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_what_can_do_harm_asks_first_and_only_whoever_typed_it_can_answer` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_every_line_is_on_the_record_with_secrets_hidden` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_with_one_server_there_is_nothing_to_ask` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_with_several_it_asks_once_then_remembers` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_line_can_name_its_server_however_its_spaced` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_colon_after_anything_else_is_part_of_the_line` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_server_of_its_own_needs_no_asking` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_the_menu_is_posted_pinned_follows_the_servers_and_goes_when_its_not_wanted` | `rules::feed::a_feed_channel_says_once_that_typing_there_does_nothing` |
| `test_a_menu_someone_deleted_comes_back` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_the_menu_keeps_each_persons_own_choice` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_the_menu_is_only_for_those_with_a_rank` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_one_server_for_everyone_is_a_setting` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_one_server_for_everyone_is_staffs_to_change` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_long_answer_is_a_file` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_or_several_messages` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_answers_can_go_in_a_thread` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_without_message_content_it_says_what_it_needs_and_nothing_runs` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_turning_it_on_in_the_portal_is_picked_up_without_a_restart` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_the_setting_that_needs_it_asks_for_it_at_sign_in` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |

## test_console_clear.py

| Python test | Rust |
|---|---|
| `test_a_quiet_console_goes_to_the_logs_and_the_menu_stays` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_what_comes_after_a_clear_is_left_alone` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_press_or_a_line_still_running_means_its_not_quiet` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_without_manage_messages_nothing_happens_and_it_says_so` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_nothings_touched_unless_the_file_got_there` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_what_should_stay_stays` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_channel_with_another_job_is_never_cleared` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_nowhere_to_keep_it_means_not_cleared_unless_youve_said_so` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_it_can_just_be_cleared` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_it_can_be_switched_off_and_has_a_floor` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_lot_goes_in_bulk_and_the_old_one_at_a_time` | `rules::feed::tidying_deletes_in_bulk_what_is_young_enough_and_one_by_one_the_rest` |
| `test_a_long_backlog_carries_on_with_no_gaps` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_an_answers_thread_goes_with_its_line` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_thread_still_being_talked_in_stops_it` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_blank_messages_arent_kept_as_a_blank_transcript` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_password_goes_at_once_and_never_reaches_the_logs` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_tidying_refused_never_loops_and_gone_is_done` | `rules::feed::tidying_deletes_in_bulk_what_is_young_enough_and_one_by_one_the_rest` |
| `test_an_answer_a_while_later_is_gone_from_the_channel` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_what_was_there_before_it_was_the_console_is_never_touched` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_console_waiting_on_a_public_channel_isnt_cleared` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_transcript_doesnt_go_where_anyone_can_read_it` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_line_pointed_at_the_console_by_name_stops_the_clear` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_password_with_a_colon_in_it_isnt_in_the_transcript` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_stickers_arent_mistaken_for_message_content_being_off` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_console_discord_wont_let_it_read_isnt_asked_again_until_discord_is_read` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |

## test_contact.py

| Python test | Rust |
|---|---|
| `test_the_button_is_kept_where_the_setting_says` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_it_opens_a_private_thread_with_them_in_it_and_a_ticket_for_staff` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_the_role_named_is_brought_in` | `rules::contact::the_role_named_is_brought_into_each_thread` |
| `test_several_roles_are_all_brought_in` | `rules::contact::several_roles_are_all_brought_in` |
| `test_one_at_a_time_for_each_person` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_discuss_brings_staff_into_it` | `rules::contact::discuss_on_its_card_brings_whoever_presses_it_into_the_private_thread` |
| `test_closing_it_locks_the_thread_keeps_a_transcript_and_files_the_card` | `rules::contact::closing_it_keeps_a_transcript_where_its_card_ends_up_once_however_often_its_pressed` (D22: the file where the card ends up, its link on the ticket), `rules::contact::closing_it_says_so_in_the_thread_locks_it_and_files_the_card_once_however_often_its_pressed` |
| `test_whoever_opened_it_can_close_it_and_nobody_else_who_isnt_staff` | `rules::contact::whoever_opened_it_can_close_it_and_nobody_else_who_isnt_staff` |
| `test_without_message_content_it_says_theres_no_transcript` | `rules::contact::without_message_content_there_is_no_transcript_and_it_is_said_everywhere` (D22: the ticket says so, and `/huragok check`, the window's Discord page and a warning in the log say the intent is missing) |
| `test_a_thread_with_nothing_said_closes_after_a_while` | `rules::contact::a_thread_with_nothing_said_closes_after_a_while` |
| `test_with_nowhere_for_its_card_to_go_it_opens_no_thread` | `rules::contact::with_nowhere_for_its_card_to_go_it_opens_no_thread` |
| `test_the_check_says_when_people_cant_write_back` | `rules::contact::the_check_says_when_people_cant_write_back` |
| `test_a_transcript_is_what_people_said` | `rules::contact::a_transcript_is_what_people_said` |
| `test_ids_tell_the_time` | `model::tests::a_snowflake_says_when_it_was_made` |
| `test_without_the_permissions_it_says_what_it_needs_and_stays_quiet` | `rules::setup::check_says_what_each_thing_still_needs` |
| `test_the_intent_is_asked_for_only_if_a_transcript_is_wanted` | `rules::contact::closing_it_keeps_a_transcript_where_its_card_ends_up_once_however_often_its_pressed` (asked with the portal's switch on), `rules::contact::without_message_content_there_is_no_transcript_and_it_is_said_everywhere` (never asked while it's off, nothing needed once transcripts are off), as role sync's `rules::signing_in::role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it` |
| `test_status_is_for_anyone_and_can_name_a_server` | `rules::contact::status_is_for_anyone_and_can_name_a_server` |
| `test_case_shows_staff_what_happened` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_the_panels_write_what_is_picked` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_what_can_be_appealed_is_several_at_once` | `rules::contact::the_appeals_panel_picks_several_at_once_and_its_questions_are_one_to_a_line` |
| `test_a_switch_on_a_panel_flips` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_questions_are_one_to_a_line` | `rules::contact::the_appeals_panel_picks_several_at_once_and_its_questions_are_one_to_a_line` |
| `test_the_panel_says_where_the_button_is_and_can_switch_it` | `rules::contact::the_contact_panel_says_where_the_button_is_switches_it_and_links_to_it` |
| `test_once_its_set_the_panel_links_to_it` | `rules::contact::the_contact_panel_says_where_the_button_is_switches_it_and_links_to_it` |
| `test_a_second_form_doesnt_make_a_second_thread` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_contact_cant_be_opened_again_straight_away` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_a_thread_discord_refuses_isnt_asked_for_at_every_press` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |

## test_discord_config.py

| Python test | Rust |
|---|---|
| `test_the_template_is_every_feature_off_and_no_secret` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest`, `settings::tests::webhook_mode_and_every_webhook_address_are_gone` |
| `test_a_new_file_reads_with_nothing_to_say` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_the_feed_called_servers_is_a_feed` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_no_file_is_every_default` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_what_it_does_not_know_is_a_warning_never_a_stop` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_the_wrong_kind_of_value_falls_back_to_its_default` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_an_old_owner_role_is_refused_with_the_reason` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_every_timer_keeps_to_its_floor` | `settings::tests::no_timer_goes_under_discords_floor_and_logins_stay_under_the_token_reset` |
| `test_the_hosts_own_keys_are_theirs` | `settings::tests::the_hosts_own_tables_are_taken_whole` |
| `test_a_feed_has_the_feeds_defaults_beneath_it` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_a_feeds_block_can_set_what_feeds_sets_for_all` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_servers_can_be_every_server_or_a_list` | `rules::kinds::a_feeds_servers_are_every_server_or_a_list_and_anything_else_is_said` |
| `test_one_server_written_as_text_is_that_server` | `rules::kinds::a_feeds_servers_are_every_server_or_a_list_and_anything_else_is_said`, `rules::kinds::a_feed_switched_off_posts_nothing_and_its_servers_and_sources_narrow_it` |
| `test_a_channel_means_the_shared_name_or_itself` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |
| `test_a_channel_left_unset_falls_back_and_old_names_still_mean_something` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |
| `test_what_shape_a_channel_gives_a_message` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_an_old_name_written_by_hand_says_what_its_called_now` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_what_was_only_ever_planned_is_just_not_a_setting` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_reworded_text_works_quoted_or_not` | `texts::tests::the_hosts_words_keep_their_placeholders_and_a_misspelled_one_stays_readable` |
| `test_a_text_under_a_name_it_used_to_have_still_counts` | changed by design (D7: Rust doesn't carry the Python version's settings over, so no text has an older name to honour); a text's own words used: `rules::kinds::a_text_that_rewords_nothing_is_said_and_one_that_does_is_used` |
| `test_a_text_that_rewords_nothing_reaches_the_check` | `rules::kinds::a_text_that_rewords_nothing_is_said_and_one_that_does_is_used` |
| `test_an_id_without_quotes_is_still_an_id` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_a_token_as_people_paste_it` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said` |
| `test_the_token_can_live_in_a_variable_and_is_never_in_a_repr` | drop: the token lives in the database's secrets alone (its Debug hides it: svctoken) |
| `test_a_token_in_the_file_wins` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_a_broken_file_keeps_the_bot_off_at_the_start` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_an_unknown_mode_is_a_mistake_not_a_guess` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_reload_only_comes_when_the_file_changes` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_every_change_keeps_the_notes_and_only_changes_itself` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_the_ranks_are_exactly_what_is_picked_each_once` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_faculty_are_added_and_taken_off` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may`, `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person` |
| `test_the_start_loops_webhook_never_fails_it` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_defaults_are_a_copy` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |

## test_discord_facts.py

| Python test | Rust |
|---|---|
| `test_what_a_mistaken_long_wait_looked_like_is_never_read_again` | `rest::tests::a_slow_down_is_in_seconds_and_holds_everything_only_when_discord_says_so`, `wire::the_web_client_names_the_api_version_and_judges_discords_answers` |
| `test_a_bad_token_is_said_and_never_repeated_in_the_error` | `rest::tests::a_401_is_the_tokens_only_when_the_token_was_sent`, `wire::the_web_client_names_the_api_version_and_judges_discords_answers` |
| `test_slow_down_says_how_long_and_whom` | `rest::tests::a_slow_down_is_in_seconds_and_holds_everything_only_when_discord_says_so` |
| `test_a_webhooks_address_as_discord_gives_it_goes_to_the_version_we_use` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_however_an_address_is_written_it_goes_to_one_place` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_reading_back_a_webhooks_post_has_no_text_without_message_content` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_refusals_and_trouble_are_told_apart` | `rest::tests::a_page_that_isnt_discords_or_its_own_trouble_is_unreachable_never_a_refusal`, `rest::tests::a_refusal_keeps_discords_code_and_a_done_its_rate_limit` |
| `test_nobody_home_is_unreachable` | `rest::tests::a_page_that_isnt_discords_or_its_own_trouble_is_unreachable_never_a_refusal`, `wire::the_web_client_names_the_api_version_and_judges_discords_answers` |
| `test_a_webhooks_address` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_not_a_webhooks_address` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_invite_asks_for_what_it_needs_and_where` | `rules::setup::check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on` |
| `test_reply_says_how_much_of_the_limit_is_left` | `rest::tests::a_refusal_keeps_discords_code_and_a_done_its_rate_limit` |
| `test_gather_reads_the_bot_and_its_discord` | `rules::signing_in::signing_in_reads_the_token_and_the_portals_switches_first_and_counts_each_login`, `wire::the_gateway_signs_in_and_hands_on_each_dispatch` |
| `test_a_discord_the_bot_is_not_in_is_only_absent` | `facts::tests::another_discords_news_changes_nothing_here_and_leaving_forgets_it_all` |
| `test_roles_and_channels_by_id_or_name` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs`, `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does` |
| `test_permissions_add_up_from_everyone_and_the_bots_roles` | `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does` |
| `test_administrator_and_ownership_are_everything` | `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does` |
| `test_overwrites_go_everyone_then_roles_then_the_member` | `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does` |
| `test_what_at_everyone_can_read` | `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does`, `rules::tickets::a_private_feed_never_posts_where_everyone_can_read` |
| `test_nothing_counts_until_it_is_mapped` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_the_highest_mapped_role_counts_by_id_or_name` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_faculty_are_named_never_given` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_discords_own_administrators_count_only_as_the_file_says` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |
| `test_a_timeout_suspends_a_rank_but_not_an_faculty` | `ranks::tests::a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say` |
| `test_a_rank_on_some_servers_only` | changed by design (D14, C2: moderation is every server's, so a rank scoped to some servers counts on all, `ranks.rs`) |
| `test_who_can_act` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there`, `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_ranks_can_be_set_from_a_real_role_list` | `ranks::tests::roles_map_onto_ranks_and_nothing_counts_until_it_is_there` |

## test_discord_features.py

| Python test | Rust |
|---|---|
| `test_every_switch_in_the_template_is_a_feature` | `rules::check::every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is` |
| `test_every_feature_has_a_real_switch_in_the_template` | `rules::check::every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is` |
| `test_keys_are_unique_and_only_personas_starts_on` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_what_is_not_built_is_coming_whatever_its_switch_says` | `rules::check::every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is` (every switch in Rust is built and real, so none is "coming"), the invite asking only for what's on: `rules::setup::check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on` |
| `test_off_means_off` | `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_webhook_mode_can_only_post` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_channel_a_staff_feed_needs` | `rules::check::a_feed_that_is_on_needs_somewhere_it_may_post_and_a_message_that_posts` |
| `test_a_channel_the_bot_cant_post_in` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_the_portals_switches` | `rules::signing_in::signing_in_reads_the_token_and_the_portals_switches_first_and_counts_each_login`, `rules::signing_in::role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it` |
| `test_a_feature_says_which_permission_it_lacks` | `rules::setup::check_says_what_each_thing_still_needs` |
| `test_a_switch_that_is_not_true_or_false` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_the_bot_asks_only_for_the_intents_what_is_on_wants` | `rules::signing_in::role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it` |
| `test_the_invite_asks_for_exactly_what_is_on` | `rules::setup::check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on` |
| `test_names_become_ids_once_discord_can_say_which` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |
| `test_the_check_on_a_good_setup` | `rules::check::the_check_on_a_good_setup_finds_nothing_to_fix_and_names_what_it_found` |
| `test_the_check_says_when_a_staff_channel_is_public` | `rules::setup::check_says_what_each_thing_still_needs`, `rules::tickets::a_private_feed_never_posts_where_everyone_can_read` |
| `test_the_check_says_what_to_fix_first` | `rules::check::the_check_says_what_to_fix_first` |
| `test_the_check_with_no_faculty_points_at_the_claim` | `rules::setup::check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on` |
| `test_the_check_without_a_token_or_a_good_one` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said`, `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_the_check_with_a_discord_not_picked_or_not_joined` | `rules::setup::until_a_discord_is_picked_the_commands_are_wherever_the_bot_is_and_once_one_is_they_leave_the_rest` |
| `test_the_check_tries_each_webhook` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_check_on_a_broken_file_says_only_that` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_the_check_says_when_anyone_can_type_in_a_channel_for_reading` | `rules::check::the_check_says_when_anyone_can_type_in_a_channel_for_reading` |
| `test_the_personas_need_manage_webhooks_to_show` | drop: personas are the embed's author line now (D2), no webhook |
| `test_every_message_off_says_so_rather_than_naming_no_channel` | `rules::check::a_feed_that_is_on_needs_somewhere_it_may_post_and_a_message_that_posts` |

## test_discord_guide.py

| Python test | Rust |
|---|---|
| `test_it_names_every_slash_command_and_no_other` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_it_names_every_key_of_the_window_and_no_other` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_it_lists_every_permission_the_invite_asks_for` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_it_lists_every_shared_channel` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_what_it_says_about_a_channels_privacy_is_what_huragok_enforces` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_it_says_where_messages_are_set` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_it_has_no_ones_own_names_and_no_address` | drop: the Python install guide (docs); the Rust guide is to write |
| `test_the_window_points_to_it_in_the_order_discord_needs` | drop: the Python install guide (docs); the Rust guide is to write |

## test_discord_outbox.py

| Python test | Rust |
|---|---|
| `test_the_most_urgent_goes_first_then_oldest_first` | `outbox::tests::the_most_urgent_goes_first_in_order_within_each` |
| `test_only_the_newest_status_edit_goes` | `outbox::tests::a_keyed_job_takes_the_waiting_ones_place_and_only_the_newest_is_sent` |
| `test_a_channel_keeps_its_pace_and_others_carry_on` | `outbox::tests::each_channel_keeps_its_own_pace_and_one_at_a_time`, `rules::tickets::a_busy_channel_keeps_discords_pace_and_nothing_is_refused` |
| `test_discords_own_count_can_lengthen_the_gap` | `rest::tests::a_refusal_keeps_discords_code_and_a_done_its_rate_limit`, `rules::tickets::a_busy_channel_keeps_discords_pace_and_nothing_is_refused` |
| `test_a_slow_down_holds_that_channel_only_and_the_post_waits` | `outbox::tests::a_slow_down_holds_its_channel_and_a_global_one_everything` |
| `test_a_slow_down_for_the_whole_bot_holds_everything` | `outbox::tests::a_slow_down_holds_its_channel_and_a_global_one_everything` |
| `test_a_long_wait_is_kept_to_and_said` | `outbox::tests::a_slow_down_holds_its_channel_and_a_global_one_everything` |
| `test_a_newer_one_replaces_a_slowed_one` | `outbox::tests::a_keyed_job_takes_the_waiting_ones_place_and_only_the_newest_is_sent` |
| `test_a_refusal_is_never_tried_again_and_is_heard` | `outbox::tests::a_refusal_is_never_tried_again` |
| `test_no_answer_is_tried_again_further_apart_and_kept_while_nothings_getting_through` | `outbox::tests::no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through` |
| `test_a_post_only_it_cant_send_goes_once_others_are_getting_through` | `outbox::tests::no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through` |
| `test_one_bad_post_never_stops_the_rest` | `outbox::tests::a_refusal_is_never_tried_again` |
| `test_what_follows_a_post_hears_its_answer` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches`, `rules::tickets::a_card_someone_deleted_is_posted_again_and_its_ticket_goes_on` |
| `test_too_much_waiting_loses_the_least_urgent` | `outbox::tests::news_that_was_true_for_a_while_isnt_sent_late_and_past_two_thousand_the_least_urgent_goes` |
| `test_it_runs_by_itself_and_wakes_for_new_work` | `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it` |
| `test_stopping_sends_what_it_can_in_the_time_it_has` | `outbox::tests::stopping_sends_what_it_can_in_the_time_it_has` (built: as Huragok closes, the service gives the bot up to 5 s, `service::fleet::DISCORD_DRAIN`, while something's on its way or a channel is free in time; one that isn't free isn't pushed through) |
| `test_a_post_tried_again_after_a_timeout_carries_the_same_nonce` | `rules::tickets::a_card_discord_took_but_whose_answer_was_lost_is_one_card_its_nonce_the_same_on_every_try` |
| `test_a_persona_discord_would_refuse_speaks_under_its_own_name` | `card::tests::each_post_shows_its_part_in_the_author_line_with_its_face` |

## test_discord_rules.py

| Python test | Rust |
|---|---|
| `test_components_it_catches` | held by the fake's own rules (crates/discord/src/fake/rules.rs), run on every request of every rules test |
| `test_good_components_pass` | as above |
| `test_embeds_it_catches` | as above |
| `test_messages_it_catches` | as above |
| `test_forms_it_catches` | as above |
| `test_commands_it_catches` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_every_kind_of_card_the_bot_posts_passes` | `rules::setup::test_posts_one_from_each_part_and_takes_them_down` |
| `test_a_card_with_everything_at_its_longest_passes` | `card::tests::a_card_never_goes_over_discords_six_thousand_characters` |

## test_feeds.py

| Python test | Rust |
|---|---|
| `test_a_kick_says_who_what_why_and_its_case` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_the_plain_voice_has_plain_headings` | `texts::tests::a_heading_ends_with_the_superintendents_own_words_unless_the_voice_is_plain` |
| `test_the_compact_style_makes_a_post_one_line` | `rules::kinds::a_feeds_own_compact_style_makes_its_post_one_line` |
| `test_in_a_log_channel_what_has_nothing_to_act_on_is_one_line` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_a_person_acting_is_a_card_in_a_log_channel` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_vergils_own_action_makes_no_card_as_its_strike_does` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card` |
| `test_any_text_can_be_reworded` | `texts::tests::the_hosts_words_keep_their_placeholders_and_a_misspelled_one_stays_readable` |
| `test_no_address_is_ever_posted` | `clean::tests::no_address_is_ever_posted` |
| `test_a_players_name_cant_format_or_ping` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_a_failed_action_says_so` | `rules::kinds::a_failed_action_says_so_on_its_card` |
| `test_an_action_for_someone_not_on_says_when` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_a_cards_colour_is_its_lines` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_every_key_a_card_uses_has_its_words` | `texts::tests::every_key_is_there_once` |
| `test_a_feed_thats_off_or_not_built_posts_nothing` | `rules::kinds::a_feed_switched_off_posts_nothing_and_its_servers_and_sources_narrow_it` (every feed is built: a kind with no feed has no switch to be on) |
| `test_mode_off_posts_nothing` | `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_servers_and_sources_narrow_a_feed` | `rules::kinds::a_feed_switched_off_posts_nothing_and_its_servers_and_sources_narrow_it` (a kick reaches every server (C2), so a feed narrowed to another server has it too; a warning stays its server's) |
| `test_dry_run_is_for_vergils_feed_alone` | `rules::kinds::what_vergil_only_would_have_done_is_for_its_own_feed_alone` |
| `test_a_copy_goes_to_a_partners_webhook` | drop: [feeds] also (a partner's webhook) is gone |
| `test_webhook_mode_posts_only_where_it_has_an_address` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_ping_only_for_the_kinds_it_says` | `rules::people::enough_different_reporters_ping_staff_once` |
| `test_every_line_of_the_file_has_a_card_and_every_card_a_line` | `texts::tests::every_key_is_there_once`, `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_message_goes_where_its_line_says` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_one_message_can_be_switched_off_and_the_rest_of_its_feed_stays` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_refused_channel_doesnt_stop_the_feeds_others` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_colour_that_isnt_one_is_said` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_every_default_colour_is_on_the_wheel_and_there_are_plenty` | `rules::kinds::every_default_colour_is_on_the_wheel_and_there_are_plenty` |
| `test_the_gallery_is_every_message_in_a_few_posts` | drop: the message gallery isn't built (the GUI will show the messages) |
| `test_set_message_changes_only_what_it_says` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may`, `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_burst_is_the_first_then_one_card` | `rules::tickets::a_burst_of_one_kind_is_one_post_when_its_window_is_over` |
| `test_a_big_burst_is_still_one_card` | `rules::tickets::a_burst_of_one_kind_is_one_post_when_its_window_is_over` |
| `test_stopping_says_what_was_waiting` | `rules::tickets::stopping_says_what_was_waiting_in_a_burst` (built: `Bot::stopping` says every burst still waiting, then the drain above sends it) |
| `test_different_kinds_and_servers_arent_merged` | `rules::tickets::a_burst_of_one_kind_is_one_post_when_its_window_is_over` |
| `test_an_ongoing_problem_posts_once_then_says_when_its_over` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart`, `rules::alerts::a_server_back_closes_its_alert_with_how_long_it_was_down` |
| `test_an_ongoing_problem_said_before_a_restart_isnt_said_again_at_once` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart` |
| `test_what_a_restart_keeps_of_a_problem_goes_once_its_window_is_over` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart` |
| `test_a_restart_on_purpose_isnt_a_recovery` | `rules::alerts::a_server_stopped_by_someone_ends_what_was_wrong_with_it` |
| `test_performance_alerts_wait_out_a_start` | `rules::alerts::performance_alerts_wait_the_grace_after_a_start` |
| `test_a_refused_feed_stops_until_discord_is_read_again` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_game_starts_and_ends_and_a_false_finished_is_nothing` | `rules::stats::a_game_on_and_over_are_cards_in_the_games_feed_and_a_finish_with_no_start_or_too_few_playing_is_nothing` |
| `test_a_game_with_too_few_players_isnt_posted` | `rules::stats::a_game_on_and_over_are_cards_in_the_games_feed_and_a_finish_with_no_start_or_too_few_playing_is_nothing`, `rules::stats::a_finished_game_is_one_carnage_report_with_its_kill_feed_as_a_file_and_a_game_of_one_isnt_news` |
| `test_a_playlist_put_in_rotation_by_the_player_count_posts_in_games` | drop: Huragok never changes what plays (hands-off): no playlists by player count |
| `test_a_playlist_change_follows_the_games_switch_and_its_own_line` | drop: as above |
| `test_only_first_joins_post_unless_asked` | `rules::joins::a_first_join_a_new_name_a_regular_back_and_someone_turned_away_are_the_joins_feeds_and_an_ordinary_join_isnt` |
| `test_a_new_name_on_a_known_player` | `rules::joins::a_first_join_a_new_name_a_regular_back_and_someone_turned_away_are_the_joins_feeds_and_an_ordinary_join_isnt` |
| `test_a_regular_back_after_a_long_time` | `rules::joins::a_first_join_a_new_name_a_regular_back_and_someone_turned_away_are_the_joins_feeds_and_an_ordinary_join_isnt` |
| `test_refused_joins_and_leaves` | `rules::joins::a_first_join_a_new_name_a_regular_back_and_someone_turned_away_are_the_joins_feeds_and_an_ordinary_join_isnt` |
| `test_every_source_of_moderation_reaches_the_channel_once` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches`, `rules::tickets::nothing_of_the_past_is_posted_when_the_bot_starts` |
| `test_a_refused_channel_stops_posting_and_comes_back_with_the_file` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_the_window_only_shows_what_is_built` | drop: the Python terminal window; the GUI's Discord page is new (and only shows, for now) |
| `test_setup_is_on_the_audit_feed` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_facts_are_read_for_the_channel` | `facts::tests::what_the_bot_and_everyone_may_do_is_worked_out_as_discord_does` |
| `test_a_mod_update_names_the_mod_and_its_versions` | drop: Workshop management is gone (B5, Q15): Huragok installs no mod updates, so there's none to name (`content-workshop` and `servers-workshop-updated` are kinds nothing posts) |

## test_first_install.py

| Python test | Rust |
|---|---|
| `test_home_says_whats_left_and_whats_next` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_recommended_switches_on_what_staff_need_and_nothing_public` | `rules::check::recommended_switches_on_what_staff_need_and_nothing_public` |
| `test_a_channel_pick_says_at_once_if_it_works` | `rules::check::a_channel_picked_says_at_once_whether_it_works` |
| `test_what_isnt_built_stays_out_of_the_way` | `rules::check::every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is` (staff and logs come first; every switch shown is a real one, and none isn't built) |
| `test_every_built_feature_says_what_it_does` | `rules::check::every_switch_is_on_the_panels_saying_what_it_does_and_nothing_else_is` |
| `test_who_gets_told_sets_every_line_of_a_group` | `rules::check::who_gets_told_sets_every_line_of_a_group_at_once` |
| `test_a_call_for_an_admin_is_never_silent` | `rules::people::calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart` |
| `test_nothing_says_share_a_channel_on_the_defaults` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |
| `test_a_role_with_a_rank_that_cant_see_its_tickets_is_named` | `rules::check::a_rank_that_cant_see_its_tickets_is_named_and_a_member_never_is` |
| `test_no_ranks_says_so` | `rules::setup::check_points_at_the_claim_and_the_ranks_and_gives_an_invite_asking_for_what_is_on` |
| `test_what_contact_needs_includes_somewhere_to_tell_staff` | `rules::check::contact_needs_somewhere_to_tell_staff` |
| `test_a_call_that_cant_reach_anyone_isnt_told_it_did` | `rules::people::calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart` |
| `test_the_feed_public_switch_doesnt_open_the_console` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_starting_over_keeps_the_token_and_what_staff_wrote` | drop: start-over of discord.toml is gone (settings are rows) |
| `test_every_panel_can_be_drawn` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |

## test_host_calls_sides.py

| Python test | Rust |
|---|---|
| `test_moved_in_the_lobby_too_never_emptying_a_team` | `sides::tests::moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart`, `rules::sides::a_move_that_would_empty_a_team_waits_and_a_free_for_all_moves_nobody` |
| `test_no_moves_in_a_role_mode_or_with_a_third_team` | `rules::sides::a_move_that_would_empty_a_team_waits_and_a_free_for_all_moves_nobody` |
| `test_a_switch_of_their_own_is_left_alone_unless_their_side_is_forced` | `rules::fleet::a_switch_of_their_own_is_left_alone_unless_their_side_is_forced` |
| `test_a_forced_player_an_admin_moved_goes_back_only_as_the_teams_allow` | `sides::tests::moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart` |
| `test_told_when_moved_and_never_when_not` | `rules::sides::a_member_chooses_a_side_in_game_and_is_put_on_it_as_the_round_is_played_and_told_once_it_shows` |

## test_it_says_what_it_did.py

| Python test | Rust |
|---|---|
| `test_ban_everywhere_runs_where_the_ban_is_and_does_it` | drop: Vergil's (crates/vergil) |
| `test_ban_everywhere_doesnt_claim_what_didnt_happen` | drop: Vergil's (crates/vergil) |
| `test_lifting_one_of_two_bans_doesnt_tell_them_its_over` | drop: Vergil's (crates/vergil) |
| `test_a_kick_on_one_server_doesnt_hide_a_ban_on_another` | `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |
| `test_a_command_unban_lifts_a_servers_own_ban_in_the_record_too` | drop: Vergil's (crates/vergil) |
| `test_a_lift_goes_where_that_thing_was_given` | drop: Vergil's (crates/vergil) |
| `test_a_strike_that_did_nothing_says_so_and_changes_nothing` | `rules::strikes::a_strike_that_did_nothing_says_so_and_changes_nothing_on_the_card` |
| `test_on_probation_a_strike_is_a_request` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears`, `vergil rules::from_discord::a_probationary_members_act_from_discord_is_a_request_a_moderator_confirms` |
| `test_a_strike_typed_in_game_reaches_the_report_it_answers` | `rules::strikes::a_strike_typed_in_game_reaches_the_report_it_answers` |
| `test_what_a_moderator_writes_on_a_strike_goes_where_it_says` | `rules::strikes::what_a_moderator_writes_on_a_strike_is_on_the_card_in_what_they_read_and_the_record_is_the_members` |
| `test_one_live_card_per_player_for_strikes` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card` |
| `test_a_rule_keeps_its_name_for_pardon_strike` | `rules::strikes::a_rule_keeps_its_card_for_clear_strikes_whatever_its_name_is_written_with` (the card keeps the rule by its id, which no markdown or rename changes) |
| `test_someone_elses_ban_a_moment_ago_stops_a_lift_going_through` | `rules::strikes::someone_elses_act_a_moment_ago_stops_a_lift_once_and_pressed_again_its_meant` (found a lift (Unmute, Let back, Unban) never asked: only Mute, Kick, Ban and Warn were) |
| `test_buttons_stay_where_they_were` | `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |
| `test_each_servers_list_numbers_on_with_nobody_twice` | drop: Vergil's (crates/vergil) |
| `test_letback_at_a_number_goes_to_the_server_it_was_given_on` | drop: Vergil's (crates/vergil) |
| `test_whois_and_bans_call_a_kick_a_kick` | drop: Vergil's (crates/vergil) |
| `test_a_confirmed_kick_keeps_to_whoever_confirmed_its_limit` | `vergil rules::from_discord::a_probationary_members_act_from_discord_is_a_request_a_moderator_confirms` |
| `test_on_probation_looking_works_in_the_typed_console` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_moderators_shorten_on_a_ban_is_refused_before_the_form` | `rules::buttons::a_refusal_comes_before_the_form_opens` |
| `test_someone_quoting_the_word_in_a_report_isnt_struck` | `rules::strikes::someone_quoting_a_word_in_a_report_isnt_struck_once_a_minute_and_with_no_discord_its_chat` (built in Vergil: a `!report` or `!calladmin` that says something, while the bot takes it, goes unstruck once a minute; the time it was quoted is kept with the rest of a player's chat memory, or the memory was forgotten at the next tick and every line went unstruck) |
| `test_with_no_discord_a_report_line_is_just_chat` | `vergil rules::from_discord::the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs` |
| `test_the_sweep_doesnt_stack_a_card_while_the_first_is_waiting` | `rules::tickets::a_card_someone_deleted_is_posted_again_and_its_ticket_goes_on` |
| `test_a_card_that_wont_post_isnt_tried_every_minute` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_channel_made_again_gets_its_cards_back` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_refused_channel_keeps_the_ticket_for_later` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_a_feeds_own_public_lets_its_tickets_through` | `rules::tickets::a_private_feed_never_posts_where_everyone_can_read` |
| `test_slow_again_after_being_healthy_is_news` | `rules::alerts::performance_alerts_wait_the_grace_after_a_start` |
| `test_a_stranger_with_only_a_name_cant_lock_the_player_out` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_a_code_is_kept_and_only_finds_who_it_was_given_to` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_someone_with_the_code_joins_a_strangers_appeal_and_is_who_hears` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_a_new_appeal_on_a_decided_card_is_a_new_card_with_its_words` | `rules::reports::a_new_appeal_on_a_decided_card_brought_back_is_a_new_card_with_its_own_words` |
| `test_an_accepted_appeal_takes_vergils_strike_off` | `rules::reports::an_appeal_lifted_against_vergils_mute_takes_its_strike_off` (not built: `appeals.lift_clears_strike` was read by nothing; built) |
| `test_a_refused_command_isnt_on_the_audit_log` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_the_audit_log_cuts_a_players_whole_id` | `clean::tests::whole_ids_are_cut_below_admin_and_a_bots_name_isnt_passed_for` |
| `test_answers_name_commands_as_they_are_here` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_restartserver_has_no_for_good` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_public_and_hidden_take_either_name` | `rules::strikes::the_word_lists_command_is_hidden_or_public_by_either_of_its_names` (found hidden and public reading only the game's name: bannedwords named so stayed) |
| `test_a_word_where_a_number_goes_is_said_and_left_out` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_scoped_rank_written_wrong_cant_stop_anything` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_wrong_name_in_a_list_is_left_out_as_it_says` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_press_from_discord_is_a_source_of_its_own` | `vergil rules::from_discord::a_command_from_discord_is_the_members_with_their_id_in_the_ledger` |
| `test_who_acted_is_on_the_record_by_id` | `vergil rules::from_discord::a_command_from_discord_is_the_members_with_their_id_in_the_ledger` |
| `test_start_over_keeps_numbers_going_and_copes_with_a_broken_file` | `rules::tickets::a_ticket_number_is_never_used_twice` |
| `test_a_press_on_a_card_that_isnt_the_tickets_is_refused` | `rules::buttons::a_press_from_an_old_copy_says_where_the_card_is` |
| `test_set_message_is_still_how_a_line_changes` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |

## test_its_all_wired_in.py

| Python test | Rust |
|---|---|
| `test_the_part_runs_the_clear_and_the_tidying_by_itself` | `rules::feed::tidying_deletes_in_bulk_what_is_young_enough_and_one_by_one_the_rest`, `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it` |
| `test_that_runs_on_a_timer` | `rules::feed::tidying_deletes_in_bulk_what_is_young_enough_and_one_by_one_the_rest` |
| `test_a_press_counts_as_someone_being_there` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_line_still_running_holds_a_clear_off_in_the_real_path` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_talk_with_no_command_holds_a_clear_off` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_refused_appeal_deny_doesnt_open_its_form` | `rules::buttons::a_refusal_comes_before_the_form_opens` |
| `test_faculty_in_game_reaches_what_they_can_do` | `ranks::tests::a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say` |
| `test_a_channel_event_gets_discord_read_again` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |

## test_links.py

| Python test | Rust |
|---|---|
| `test_a_code_told_in_game_links_them_here` | `rules::people::link_codes_go_from_the_game_to_discord_three_an_hour_one_player_one_member` |
| `test_one_player_one_member` | `rules::people::link_codes_go_from_the_game_to_discord_three_an_hour_one_player_one_member` |
| `test_a_code_runs_out_and_only_so_many_are_given` | `rules::people::link_codes_go_from_the_game_to_discord_three_an_hour_one_player_one_member`, `links::tests::a_code_is_read_however_its_typed` |
| `test_the_stats_show_them_as_they_choose` | `rules::stats::names_show_as_players_chose_and_one_vergil_wouldnt_let_in_a_game_never_shows` |
| `test_unlinking_puts_the_game_name_back` | `rules::people::faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank` |
| `test_only_staff_unlink_when_the_setting_says_so` | `rules::contact::only_staff_undo_links_when_the_setting_says_so` |
| `test_the_commands_are_only_there_when_wanted` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |

## test_notes_and_flags.py

| Python test | Rust |
|---|---|
| `test_notes_last_until_their_time_and_go_with_their_number` | `rules::warnings::notes_last_until_their_time_newest_first_and_go_with_their_number` |
| `test_a_flag_is_once_on_a_player_and_comes_off` | `rules::notes::a_note_and_a_flag_from_the_list_go_on_the_player_one_off_the_list_is_refused_and_each_change_is_audited` |
| `test_a_hosts_own_flags_arent_a_warning` | `settings::tests::the_hosts_own_tables_are_taken_whole` |
| `test_the_commands_come_and_go_with_the_switch` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_a_note_written_read_and_taken_away` | `rules::buttons::a_note_from_a_card_is_on_the_record_and_the_card`, `rules::warnings::notes_last_until_their_time_newest_first_and_go_with_their_number` |
| `test_a_note_can_run_out` | `rules::warnings::notes_last_until_their_time_newest_first_and_go_with_their_number` |
| `test_who_may_do_what` | `rules::notes::a_note_and_a_flag_from_the_list_go_on_the_player_one_off_the_list_is_refused_and_each_change_is_audited`, `rules::warnings::flags_can_be_listed_with_why` |
| `test_only_staff_get_suggestions_of_who_has_played` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_a_flag_that_isnt_on_the_list_is_refused` | `rules::notes::a_note_and_a_flag_from_the_list_go_on_the_player_one_off_the_list_is_refused_and_each_change_is_audited` |
| `test_two_players_with_one_name_have_to_be_picked_between` | `rules::warnings::two_players_with_one_name_have_to_be_picked_between` |
| `test_a_flagged_player_joining_tells_staff_in_the_flags_colour` | `rules::joins::staff_are_told_of_someone_back_soon_after_a_kick_new_on_a_quiet_server_flagged_like_staff_or_caught_by_the_anti_cheat` |
| `test_a_flag_not_in_watch_flags_stays_quiet` | `rules::warnings::a_flag_the_host_doesnt_watch_for_stays_quiet` |
| `test_a_case_shows_the_flags_and_notes` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_whois_shows_them_in_game` | drop: Vergil's !whois (crates/vergil) |
| `test_a_change_is_on_the_audit_feed` | `rules::notes::a_note_and_a_flag_from_the_list_go_on_the_player_one_off_the_list_is_refused_and_each_change_is_audited` |

## test_nothing_gets_out.py

| Python test | Rust |
|---|---|
| `test_a_console_answer_has_no_address_in_it_whoever_asked` | `clean::tests::no_address_is_ever_posted` |
| `test_a_name_cant_put_a_link_or_a_heading_on_a_card` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_compressed_addresses_go_too` | `clean::tests::no_address_is_ever_posted` |
| `test_a_players_whole_id_isnt_in_what_report_offers` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_a_rank_on_one_server_doesnt_reach_every_server` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_contact_cant_be_opened_again_and_again` | `rules::people::contact_opens_a_private_thread_and_a_card_one_at_a_time` |
| `test_a_token_in_the_wrong_box_isnt_said_back` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said`, `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_a_public_log_keeps_a_card_where_it_is` | `rules::tickets::a_private_feed_never_posts_where_everyone_can_read` |
| `test_a_name_like_vergils_isnt_taken_for_vergil` | `clean::tests::whole_ids_are_cut_below_admin_and_a_bots_name_isnt_passed_for` |
| `test_who_it_really_is_is_on_the_card` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_a_quoted_name_is_refused_unless_its_plain` | `people::tests::a_reported_name_with_spaces_is_quoted` |
| `test_a_password_goes_when_they_say_no` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_password_goes_when_their_rank_is_refused` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_reason_thats_only_a_time_isnt_read_as_how_long` | `people::tests::a_reported_name_with_spaces_is_quoted`, `moderation::tests::a_length_is_read_however_its_written` |
| `test_wrong_claim_codes_from_one_person_dont_burn_it_for_everyone` | `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person` |
| `test_the_check_says_when_other_roles_can_read_what_staff_read` | `rules::check::the_check_says_who_else_reads_what_staff_read_and_more_than_the_bot_needs` |
| `test_the_check_warns_of_more_than_the_bot_needs` | `rules::check::the_check_says_who_else_reads_what_staff_read_and_more_than_the_bot_needs` |
| `test_the_rank_check_doesnt_tell_a_host_to_open_staff_to_members` | `rules::check::a_rank_that_cant_see_its_tickets_is_named_and_a_member_never_is` |
| `test_a_ping_for_a_deleted_role_gets_a_finding` | `rules::check::a_ping_for_a_role_thats_gone_is_a_finding` |
| `test_start_over_keeps_a_token_variable` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |

## test_reports.py

| Python test | Rust |
|---|---|
| `test_in_game_it_opens_a_card_for_staff_and_thanks_them` | `rules::people::a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports`, `vergil rules::from_discord::the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs` |
| `test_staff_can_be_reported_too` | `rules::reports::staff_can_be_reported_never_yourself_and_someone_who_just_left_still_can` |
| `test_not_yourself` | `rules::reports::staff_can_be_reported_never_yourself_and_someone_who_just_left_still_can` |
| `test_someone_who_just_left_can_be_reported` | `rules::reports::staff_can_be_reported_never_yourself_and_someone_who_just_left_still_can` |
| `test_switched_off_it_says_so` | `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_a_setting_says_where_reports_come_from` | `rules::reports::reports_from_only_discord_leaves_report_out_of_the_game` |
| `test_their_message_line_can_be_off_too` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_another_persons_report_is_added_to_the_card` | `rules::people::a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports` |
| `test_the_same_person_again_is_added_to_their_report` | `rules::people::a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports` |
| `test_reporting_too_fast_waits` | `rules::people::a_report_is_one_ticket_a_player_and_a_reporter_waits_between_reports` |
| `test_enough_people_ping_staff_once` | `rules::people::enough_different_reporters_ping_staff_once` |
| `test_dismissing_it_closes_it_to_logs_and_is_for_staff` | `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log` |
| `test_acting_on_it_counts_for_everyone_who_reported` | `rules::people::acting_on_a_report_upholds_it_and_tells_the_reporter` |
| `test_their_record_shows_on_their_next_report` | `rules::reports::a_reporters_record_shows_on_their_next_report` (found the reporter in bold whole, tag and all: only their name is bold now, as the reported player's is) |
| `test_dealing_with_them_in_game_goes_on_the_reports_card` | `rules::reports::a_reported_player_dealt_with_in_game_is_on_the_reports_card_and_counts_as_acted_on` |
| `test_slash_report_for_someone_picked` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_a_name_typed_in_full_is_found_even_if_theyve_left` | `rules::reports::from_discord_a_name_in_full_finds_someone_whos_left_and_part_of_one_searches_only_whos_on` |
| `test_part_of_a_name_doesnt_search_who_has_been_here` | `rules::reports::from_discord_a_name_in_full_finds_someone_whos_left_and_part_of_one_searches_only_whos_on` |
| `test_what_it_offers_is_only_whos_on_now` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_a_clip_with_it_is_kept_and_linked` | `rules::reports::a_clip_with_a_report_is_kept_where_its_card_will_end_up_and_linked`, `rest::tests::a_download_goes_only_to_discords_own_files_and_never_with_the_token` (built: a picture or a clip that fits is downloaded from Discord's own store and posted where the card will end up, `Call::fetch`) |
| `test_a_right_click_reports_a_message` | `rules::reports::a_right_click_reports_a_message_with_what_it_said_and_only_discuss_and_dismiss` (found the card saying "a message by **someone**" with nothing of what it said: who wrote it and its words, which come with the right-click alone, are kept until the form is sent) |
| `test_the_commands_are_there_only_when_theyre_wanted` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_slash_commands_dont_offer_the_in_game_one_as_well` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them` |
| `test_a_list_of_buttons_with_a_name_it_doesnt_know_says_so` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_file_thats_not_a_picture_or_a_clip_is_only_pointed_at` | `rules::reports::a_file_thats_not_a_picture_or_a_clip_is_only_pointed_at_never_read_or_posted` |

## test_roles.py

| Python test | Rust |
|---|---|
| `test_rank_roles_follow_huragoks_ranks_and_nothing_else` | `rules::feed::rank_roles_follow_huragoks_ranks_and_a_role_given_by_hand_is_taken_off` |
| `test_top_roles_are_worn_by_the_linked_leaders_alone` | `rules::sides::a_linked_member_wears_their_sides_role_and_a_leader_their_boards_top_role` |
| `test_a_side_has_its_role` | `rules::sides::a_linked_member_wears_their_sides_role_and_a_leader_their_boards_top_role` |
| `test_faculty_of_the_bot_are_faculty_in_game_once_linked` | `rules::people::faculty_linking_is_asked_first_and_unlinking_gives_back_the_rank` |
| `test_without_the_server_members_switch_nothing_is_touched` | `rules::signing_in::role_sync_asks_for_the_members_intent_only_when_the_portal_allows_it` |
| `test_a_member_list_discord_refused_isnt_asked_for_again_until_discord_is_read` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |

## test_says_how_far.py

| Python test | Rust |
|---|---|
| `test_a_moderation_card_says_every_server_or_that_server_only` | `card::tests::a_card_says_how_far_it_reaches`, `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_a_strike_is_the_players_and_says_what_it_did_and_how_far` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card`, `card::tests::a_card_says_how_far_it_reaches` |
| `test_the_word_lists_and_banned_names_are_every_servers` | `card::tests::a_card_says_how_far_it_reaches` |
| `test_a_burst_merged_keeps_its_reach_only_when_its_cards_agree` | `rules::tickets::a_burst_of_one_kind_is_one_post_when_its_window_is_over` |

## test_seasons_and_sides.py

| Python test | Rust |
|---|---|
| `test_faculty_start_a_season_and_it_runs_until_ended` | drop: Vergil's !newseason (crates/vergil: stats_in_game) |
| `test_a_season_given_a_length_ends_by_itself` | drop: Vergil's (crates/vergil: stats_in_game) |
| `test_moves_never_empty_a_team_and_keep_them_within_two` | `sides::tests::moves_never_empty_a_team_swap_the_bigger_teams_first_and_keep_within_most_apart` |
| `test_a_member_is_put_on_their_side` | `rules::sides::a_member_chooses_a_side_in_game_and_is_put_on_it_as_the_round_is_played_and_told_once_it_shows` |
| `test_a_move_that_cant_be_made_waits_for_someone_to_join` | `rules::sides::a_move_that_would_empty_a_team_waits_and_a_free_for_all_moves_nobody` |
| `test_a_side_can_be_kept_for_the_season_and_cleared_at_its_end` | `rules::sides::a_linked_member_chooses_here_and_a_season_ending_clears_every_side_when_the_host_says_so` |
| `test_a_game_gets_its_carnage_report_and_its_rare_medals` | `rules::stats::a_finished_game_is_one_carnage_report_with_its_kill_feed_as_a_file_and_a_game_of_one_isnt_news` |
| `test_the_boards_are_kept_in_their_channel` | `rules::stats::the_boards_are_kept_one_message_each_edited_only_when_changed_and_one_taken_off_goes` |
| `test_the_report_byte_says_the_weapon` | `stats rules::kills::a_kill_feed_is_kept_two_weeks_and_read_back_in_words` |
| `test_a_carnage_report_has_its_games_kills_to_see` | `rules::stats::a_finished_game_is_one_carnage_report_with_its_kill_feed_as_a_file_and_a_game_of_one_isnt_news`, `rules::stats::a_games_film_goes_with_its_post_waits_a_moment_to_land_and_one_too_big_is_named_and_left_out` |
| `test_stats_can_answer_for_everyone` | `rules::board::stats_can_answer_for_everyone` |

## test_server_panel.py

| Python test | Rust |
|---|---|
| `test_the_panel_is_private_and_has_the_power_buttons` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` (private, Start, Stop, Restart, Call off, Check for updates and Refresh; not yet Restart after the game or Restart when empty: the service takes only start, stop, restart and cancel from Discord) |
| `test_each_asks_first_then_does_it_and_its_on_the_record` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` |
| `test_saying_no_does_nothing` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` |
| `test_a_refusal_says_so_and_isnt_on_the_record` | `rules::board::a_refused_power_request_is_said_on_the_card_and_isnt_on_the_record` |
| `test_only_the_rank_set_can` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may`, `rules::board::an_alert_has_a_way_to_the_server_card_and_a_moderator_sees_it_without_the_power_buttons` |
| `test_an_alert_has_a_way_to_it` | `rules::board::an_alert_has_a_way_to_the_server_card_and_a_moderator_sees_it_without_the_power_buttons` |
| `test_status_is_for_anyone` | `rules::answers::tickets_lists_whats_open_status_is_for_anyone_and_mods_says_which_staff_are_on` |
| `test_the_buttons_are_what_can_be_done_now` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` |
| `test_the_card_says_whats_going_on` | `rules::setup::the_server_card_asks_first_then_the_service_does_it_as_the_members_and_only_the_rank_set_may` |
| `test_a_press_after_things_have_moved_on_says_so` | `rules::board::a_press_after_things_have_moved_on_says_so_and_asks_nothing` |
| `test_checking_for_updates_doesnt_ask_first` | `rules::setup::the_server_cards_check_for_updates_only_looks_so_any_staff_member_may_and_the_card_says_what_came_back` (any staff member, nothing asked first; Huragok's own looked for as `huragok update --check` does, Project Reclaimer's newest as the last look found it, with the servers behind it) |
| `test_saying_why_is_what_players_read` | `rules::board::saying_why_is_what_players_read` |
| `test_several_servers_and_no_name_is_a_list_to_pick_from` | `rules::board::several_servers_and_no_name_is_a_list_to_pick_from` |

## test_settings_checked.py

| Python test | Rust |
|---|---|
| `test_one_thing_out_of_a_few` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_every_closed_settings_default_passes_its_own_check` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_every_a_or_b_in_a_note_is_what_the_check_knows` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_seeding_numbers_cant_take_the_bot_down` | `rules::kinds::seeding_numbers_written_wrong_cant_take_the_bot_down` |
| `test_a_guild_thats_a_name_is_said_not_crashed_on` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_colour_that_isnt_says_so` | `settings::tests::a_value_of_the_wrong_kind_is_its_default_and_an_unknown_key_only_a_problem` |
| `test_a_mistyped_message_line_says_so` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_line_can_say_what_it_is` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_server_named_in_text_isnt_part_of_another_name` | changed by design (D14, C2: moderation is every server's, so a rank scoped to some servers counts on all and no server's name is matched for it); a server named as text in a feed is never part of another's name: `rules::kinds::a_feed_switched_off_posts_nothing_and_its_servers_and_sources_narrow_it` |
| `test_flags_taken_out_stay_out` | `settings::tests::the_hosts_own_tables_are_taken_whole` |
| `test_the_faculty_rank_in_game_is_only_what_it_says` | `ranks::tests::a_member_timed_out_can_t_use_their_rank_and_faculty_act_as_the_settings_say` |
| `test_every_template_line_is_valid_toml_after_all_that` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |

## test_slash.py

| Python test | Rust |
|---|---|
| `test_they_come_and_go_with_the_switch` | `rules::signing_in::the_commands_are_registered_once_and_again_only_when_they_change_or_discord_lost_them`, `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_a_command_has_the_options_it_takes` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_every_command_gets_boxes_that_mean_something` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_staffs_only_show_to_those_with_the_permission` | `rules::commands::staff_commands_show_only_to_members_who_can_manage_messages_and_everyones_to_everyone` |
| `test_names_and_hidden_are_settings` | `rules::commands::a_commands_name_here_and_which_are_left_out_are_the_hosts_settings` (`reloadserver` and `endgame` aren't commands any more: B3) |
| `test_a_mute_from_discord_is_the_games_own_mute` | `vergil rules::from_discord::a_command_from_discord_is_the_members_with_their_id_in_the_ledger` |
| `test_a_player_can_be_typed_by_name_too` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_the_rank_is_the_games` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_nobody_acts_on_their_own_rank_or_above` | `vergil rules::from_discord::nobody_acts_from_discord_on_their_own_rank_or_above` |
| `test_on_probation_its_a_request` | `vergil rules::from_discord::a_probationary_members_act_from_discord_is_a_request_a_moderator_confirms`, `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_which_server_is_worked_out_or_asked` | `vergil rules::from_discord::a_command_that_needs_a_server_runs_on_the_one_given` |
| `test_answers_are_private_unless_the_setting_says` | `rules::commands::answers_are_private_unless_the_host_makes_a_command_public_and_a_public_one_goes_after_its_minutes` (found: a public answer's 10 minutes waited behind a look's 14 in the queue of answers to take down; each now goes at its own time) |
| `test_a_reason_is_only_ever_a_reason` | `people::tests::a_reported_name_with_spaces_is_quoted` |
| `test_a_time_it_cant_read_stops_it` | `moderation::tests::a_length_is_read_however_its_written` |
| `test_a_refusal_is_private_even_on_a_public_command` | `rules::commands::a_refusal_is_private_even_on_a_public_command` (found: a refusal on a public command was posted for the channel, naming `!kick`; now private, and Vergil's `!kick` is the `/kick` typed here) |
| `test_what_the_console_asks_first_its_asked_here_too` | drop: the typed console is gone (D4: a read-only feed channel per server instead) |
| `test_a_list_isnt_cut_short_for_game_chat` | `rules::commands::a_list_is_shown_whole_a_line_each_not_cut_short_as_game_chat_is` |
| `test_a_long_answer_is_a_file_with_no_address_in_it` | `rules::commands::a_long_answer_is_a_file_with_no_address_in_it`, `rest::tests::a_post_with_files_is_the_form_discord_takes_its_body_first_then_each_file_whole`, `clean::tests::no_address_is_ever_posted` (found: an answer over 1,900 characters was cut short; now it's a file, `answer.txt`, as private as the answer, its addresses hidden and nothing escaped, named in the answer's own message as Discord reads one) |
| `test_a_toggle_says_what_it_did` | `rules::commands::a_voice_toggle_from_discord_says_what_it_did` (the toggle's own words: `vergil`'s voice tests) |
| `test_one_answer_for_each_server_when_none_is_named` | `rules::commands::with_no_server_named_a_look_is_one_answer_a_server_and_a_change_is_never_guessed` (found: a change with no server or a wrong one said "!passvote is for someone in a game"; now "Which server?" with the list, or "There's no server called …", and with only one server it's that one) |
| `test_a_name_on_two_servers_isnt_guessed` | `rules::commands::a_name_on_two_servers_isnt_guessed_and_one_picked_from_the_list_goes_where_they_are` |
| `test_an_unmute_goes_where_they_are_now` | drop: Vergil's (crates/vergil) |
| `test_help_lists_what_their_rank_can_use` | `vergil rules::from_discord::the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs` |
| `test_a_banned_name_is_the_name_even_when_picked_from_the_list` | `rules::commands::a_name_banned_from_the_list_is_the_players_name_never_their_id` |
| `test_an_answer_cant_ping` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_only_staff_are_offered_players` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_a_command_switched_off_in_commands_toml_isnt_offered` | drop: commands.toml is gone (commands are Vergil's rows) |

## test_staff_tools.py

| Python test | Rust |
|---|---|
| `test_a_case_shows_what_they_said_and_their_record` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_what_a_case_shows_can_be_turned_down` | `rules::staff::what_a_case_shows_can_be_turned_down` |
| `test_someone_back_soon_after_a_kick` | `rules::joins::staff_are_told_of_someone_back_soon_after_a_kick_new_on_a_quiet_server_flagged_like_staff_or_caught_by_the_anti_cheat` |
| `test_back_after_a_kick_counts_from_when_the_block_ends` | `rules::staff::back_after_a_kick_counts_from_when_its_block_ends_and_a_second_kick_in_a_day_blocks_longer` |
| `test_a_pardon_means_theyre_welcome_back` | `rules::staff::a_pardon_means_theyre_welcome_back` |
| `test_a_kick_passed_on_from_another_server_isnt_a_second_kick` | `rules::staff::back_after_a_kick_counts_from_when_its_block_ends_and_a_second_kick_in_a_day_blocks_longer` (C2, 02-inventory: a kick is one row for every server, never passed on from one to another, so it counts once wherever they come back) |
| `test_a_name_like_a_staff_members` | `feeds::tests::a_staff_lookalike_is_told_apart_by_how_a_name_looks_at_a_glance` |
| `test_what_looks_the_same_at_a_glance` | `feeds::tests::a_staff_lookalike_is_told_apart_by_how_a_name_looks_at_a_glance` |
| `test_a_different_name_isnt_a_lookalike` | `feeds::tests::a_staff_lookalike_is_told_apart_by_how_a_name_looks_at_a_glance` |
| `test_someone_new_on_a_quiet_server` | `rules::joins::staff_are_told_of_someone_back_soon_after_a_kick_new_on_a_quiet_server_flagged_like_staff_or_caught_by_the_anti_cheat` |
| `test_someone_banned_on_another_server` | changed by design (C2, 02-inventory: moderation is always every server's, `across_servers = false` dropped): a ban is on every server, so there's no "banned on another server" card; its `across = true` half (no such card) holds by there being none |
| `test_the_anti_cheat_acting` | `rules::joins::staff_are_told_of_someone_back_soon_after_a_kick_new_on_a_quiet_server_flagged_like_staff_or_caught_by_the_anti_cheat` |
| `test_the_watch_list_can_be_narrowed_a_line_at_a_time` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_calladmin_tells_staff_with_the_chat_and_keeps_to_its_cooldown` | `rules::people::calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart` |
| `test_a_calls_cooldown_outlives_a_restart` | `rules::people::calladmin_opens_a_ticket_with_the_recent_chat_and_its_cooldown_outlives_a_restart` |
| `test_with_no_discord_there_are_no_discord_commands` | `vergil rules::from_discord::the_bots_commands_typed_in_game_are_handed_on_with_who_typed_them_and_help_offers_them_only_while_it_runs`, `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_a_call_doesnt_claim_to_have_reached_a_refused_channel` | `rules::staff::a_call_to_a_channel_discord_refused_tells_them_it_reached_nobody` (found: a call to a channel Discord had refused told the player the staff had it; now it says it can't reach anyone) |
| `test_a_word_in_chat_calls_too` | `rules::staff::a_word_in_chat_calls_too` |
| `test_mods_says_who_is_on` | `rules::answers::tickets_lists_whats_open_status_is_for_anyone_and_mods_says_which_staff_are_on` |
| `test_a_server_with_a_few_on_asks_once_per_cooldown` | `rules::feed::seeding_asks_people_to_fill_a_server_with_a_few_on_once_a_cooldown_kept_through_a_restart` |
| `test_the_cooldown_outlives_a_restart` | `rules::feed::seeding_asks_people_to_fill_a_server_with_a_few_on_once_a_cooldown_kept_through_a_restart` |
| `test_notify_is_there_only_when_its_switched_on` | `rules::feed::notify_pings_a_member_once_when_a_server_reaches_their_count_or_their_game_starts` |
| `test_anyone_can_ask_list_and_stop_up_to_a_limit` | `rules::feed::notify_pings_a_member_once_when_a_server_reaches_their_count_or_their_game_starts` |
| `test_reaching_a_number_pings_who_asked_once` | `rules::feed::notify_pings_a_member_once_when_a_server_reaches_their_count_or_their_game_starts` |
| `test_a_game_starting_pings_who_asked` | `rules::feed::notify_pings_a_member_once_when_a_server_reaches_their_count_or_their_game_starts` |
| `test_every_line_has_a_colour_in_the_palette` | `texts::tests::every_key_is_there_once` |
| `test_every_new_line_is_in_the_file` | `texts::tests::every_key_is_there_once` |

## test_standings.py

| Python test | Rust |
|---|---|
| `test_a_board_is_a_query_over_whats_reported` | `rules::stats::stats_is_a_service_record_and_leaderboard_any_stat_period_or_season_privately` |
| `test_stats_and_the_board_in_discord` | `rules::stats::stats_is_a_service_record_and_leaderboard_any_stat_period_or_season_privately`, `rules::stats::the_boards_are_kept_one_message_each_edited_only_when_changed_and_one_taken_off_goes` |
| `test_stats_in_game` | drop: Vergil's !stats (crates/vergil: stats_in_game) |
| `test_the_commands_are_only_there_when_wanted` | `rules::fleet::stats_and_leaderboard_are_only_there_while_the_stats_are_on` |

## test_status.py

| Python test | Rust |
|---|---|
| `test_how_a_server_is` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_a_template_never_fails_and_has_no_gaps` | `texts::tests::the_hosts_words_keep_their_placeholders_and_a_misspelled_one_stays_readable` |
| `test_every_status_feature_is_built` | `rules::feed::the_bots_nickname_bio_channel_names_topics_and_voice_status_say_how_the_servers_are_only_when_it_changes`, `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted`, `rules::feed::the_presence_line_takes_turns_and_skips_a_line_with_nothing_to_say` |
| `test_the_board_posts_once_and_edits_from_then_on` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_a_restart_edits_the_same_message` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_a_deleted_board_is_posted_again` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_one_edited_too_often_is_posted_fresh_at_most_hourly` | `rules::board::a_card_discord_wont_edit_any_more_is_posted_fresh_at_most_hourly` |
| `test_a_server_taken_away_takes_its_card_with_it_and_the_list_is_posted_again` | `rules::board::a_server_taken_away_takes_its_card_and_the_list_is_posted_again_and_nothing_to_show_never_wipes_the_board` |
| `test_nothing_to_show_never_wipes_the_board` | `rules::board::a_server_taken_away_takes_its_card_and_the_list_is_posted_again_and_nothing_to_show_never_wipes_the_board` |
| `test_cards_from_before_the_list_was_kept_are_taken_as_they_are` | `rules::board::cards_from_before_the_list_was_kept_are_taken_as_they_are` (the Rust board's own cards; the Python version's, keyed by name, are taken down and posted again) |
| `test_the_join_button_goes_to_the_games_own_page` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |
| `test_one_message_for_every_server` | `rules::board::one_message_for_every_server` |
| `test_a_player_name_cant_ping_from_the_board` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_webhook_mode_keeps_a_board_too` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_status_line_rotates_and_says_how_the_servers_are` | `rules::feed::the_presence_line_takes_turns_and_skips_a_line_with_nothing_to_say` |
| `test_bio_and_nickname_only_when_they_change` | `rules::feed::the_bots_nickname_bio_channel_names_topics_and_voice_status_say_how_the_servers_are_only_when_it_changes` |
| `test_channel_names_and_topics_go_as_one_change_and_only_when_changed` | `rules::feed::the_bots_nickname_bio_channel_names_topics_and_voice_status_say_how_the_servers_are_only_when_it_changes` |
| `test_voice_channel_status` | `rules::feed::the_bots_nickname_bio_channel_names_topics_and_voice_status_say_how_the_servers_are_only_when_it_changes` |
| `test_a_refused_rename_stops_and_is_on_the_dashboard_and_posting_goes_on` | `rules::tickets::a_refused_channel_isnt_asked_again_until_discord_says_something_changed` |
| `test_nothing_is_sent_with_mode_off` | `rules::signing_in::switched_off_it_closes_and_offers_no_commands_in_game` |
| `test_loads_clean` | `settings::tests::only_what_differs_is_stored_and_the_defaults_fill_the_rest` |
| `test_the_dot_is_about_what_is_meant_to_be_up` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |

## test_tickets.py

| Python test | Rust |
|---|---|
| `test_a_strike_is_one_card_with_everything_to_act_on` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card` |
| `test_a_second_strike_goes_on_the_first_ones_card` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card` |
| `test_a_moderators_own_action_is_a_card_on_the_record` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_a_moderators_own_strike_is_on_the_record_too` | `rules::cards::a_moderators_own_strike_is_on_the_record_in_logs` |
| `test_what_has_nothing_to_act_on_is_one_line` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_where_a_channel_is_unset_it_falls_back` | `settings::tests::an_unset_channel_falls_back_so_a_small_discord_runs_on_staff_and_logs` |
| `test_webhook_mode_has_no_tickets` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_copy_to_a_partner_has_no_buttons` | drop: [feeds] also (a partner's copy) is gone |
| `test_nothing_locks_mute_undo_kick_undo_ban_undo_on_one_card` | `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did`, `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |
| `test_an_action_on_a_card_touches_it` | `rules::cards::acting_on_a_card_touches_it_and_looking_touches_nothing` |
| `test_looking_touches_nothing` | `rules::cards::acting_on_a_card_touches_it_and_looking_touches_nothing` |
| `test_a_note_touches_it_and_shows_on_it` | `rules::buttons::a_note_from_a_card_is_on_the_record_and_the_card` |
| `test_the_file_says_which_buttons_there_are` | `rules::cards::a_strikes_card_has_the_buttons_the_settings_name_then_clear_strikes_discuss_and_acknowledge` |
| `test_acknowledging_files_it_with_huragok_and_it_stays_usable` | `rules::buttons::acting_on_a_filed_card_brings_it_back` |
| `test_acting_on_a_filed_card_sends_it_back_to_be_acknowledged_again` | `rules::buttons::acting_on_a_filed_card_brings_it_back` |
| `test_a_moderators_card_comes_back_to_staff_and_closes_to_logs` | `rules::buttons::closing_twice_acts_once_and_a_finished_card_moves_to_its_log` |
| `test_nobody_touching_vergils_for_a_week_files_it_as_stale` | `rules::tickets::stale_tickets_are_filed_after_their_time_and_peoples_wait` |
| `test_stale_can_be_switched_off` | `rules::cards::stale_switched_off_never_files_a_card` |
| `test_a_persons_request_waits_until_someone_closes_it` | `rules::tickets::stale_tickets_are_filed_after_their_time_and_peoples_wait` |
| `test_saying_who_a_call_is_about_gives_it_the_buttons` | `rules::cards::saying_who_a_call_is_about_gives_it_their_buttons` |
| `test_a_problem_is_one_ticket_until_its_over` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart` |
| `test_a_problem_said_before_a_restart_isnt_said_again_when_huragok_is_back` | `rules::alerts::a_crash_is_one_ticket_and_its_repeat_window_outlives_a_restart` |
| `test_a_card_someone_deleted_comes_back` | `rules::tickets::a_card_someone_deleted_is_posted_again_and_its_ticket_goes_on` |
| `test_an_edit_refused_for_now_catches_up_and_never_posts_another` | `rules::tickets::an_edit_refused_as_one_too_many_leaves_the_card_to_catch_up_never_a_second_card` |
| `test_a_button_from_before_a_restart_still_works` | `rules::setup::a_panel_from_before_a_restart_still_works`, `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did` |
| `test_a_card_that_gets_long_keeps_the_latest_and_fits` | `card::tests::a_card_never_goes_over_discords_six_thousand_characters` |
| `test_colours_are_settings` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_finished_card_can_stay_where_it_is` | `rules::answers::a_finished_card_can_stay_where_it_is` |
| `test_going_stale_stays_put_too` | `rules::cards::going_stale_stays_put_when_finished_cards_stay` |
| `test_a_card_can_be_its_own_thread` | `rules::cards::a_card_can_be_its_own_thread_locked_when_its_done_and_opened_again_when_its_acted_on` |
| `test_a_thread_it_cant_make_doesnt_stop_the_card` | `rules::cards::a_thread_it_cant_make_doesnt_stop_the_card` |
| `test_a_kind_of_card_can_have_a_log_channel_of_its_own` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_kind_of_card_can_share_a_log_channel` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_kind_of_card_can_stay_while_the_rest_move` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_problem_thats_over_stays_too_when_told_to` | `rules::cards::a_problem_thats_over_stays_put_when_finished_cards_stay` |
| `test_the_setup_has_all_of_it` | `rules::cards::the_tickets_panel_has_all_of_it` |
| `test_the_invite_asks_for_manage_threads_only_when_cards_are_threads` | `rules::cards::the_invite_asks_for_manage_threads_only_when_cards_are_threads` |
| `test_a_request_is_a_ticket_with_confirm_and_deny` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_confirming_does_it_says_so_and_closes_it_to_logs` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_denying_asks_why_tells_the_card_and_does_nothing` | `rules::answers::a_request_denied_asks_why_tells_its_card_and_does_nothing` |
| `test_deciding_in_game_closes_the_card_too` | `rules::cards::a_request_decided_in_game_closes_its_card_too` |
| `test_only_a_moderator_can_decide` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_your_own_request_is_for_someone_else_to_confirm` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_slash_ticket_gives_the_buttons_for_anyone` | `rules::cards::slash_ticket_gives_a_players_buttons_and_is_for_staff` |
| `test_someone_without_a_rank_cant_press` | `rules::buttons::a_refusal_comes_before_the_form_opens` |
| `test_a_moderator_cant_ban_where_the_game_says_admins` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_nobody_acts_on_their_own_rank_or_above` | `vergil rules::from_discord::nobody_acts_from_discord_on_their_own_rank_or_above` |
| `test_a_probationary_moderator_can_look_and_write_but_not_act_or_close` | `rules::buttons::a_probationary_press_is_a_request_a_moderator_confirms_from_its_card_and_the_asker_hears` |
| `test_what_how_long_understands` | `moderation::tests::a_length_is_read_however_its_written` |
| `test_what_how_long_doesnt` | `moderation::tests::a_length_is_read_however_its_written` |
| `test_a_forms_hint_fits_on_its_line` | `rules::cards::every_forms_hint_fits_on_its_line` |
| `test_a_time_it_cant_read_does_nothing_and_says_so` | `moderation::tests::a_length_is_read_however_its_written` |
| `test_a_ban_is_for_good_and_asks_only_why` | `rules::buttons::a_press_runs_the_command_as_the_member_and_the_card_tells_what_it_did` |
| `test_a_kick_with_a_time_is_on_the_card_as_a_kick` | `rules::tickets::a_moderators_kick_is_a_card_filed_in_logs_with_its_case_and_how_far_it_reaches` |
| `test_a_kick_with_no_time_needs_them_to_be_on` | `rules::cards::a_kick_on_someone_whos_left_asks_for_a_time_up_front_and_without_one_needs_them_on` |
| `test_a_moderators_kick_from_a_card_keeps_to_the_limit` | `vergil rules::from_discord::a_member_below_a_commands_rank_is_refused_and_nothing_is_recorded` |
| `test_discuss_makes_one_thread_and_touches_the_card` | `rules::buttons::discuss_makes_one_thread_under_the_card_and_a_second_press_points_to_it` |
| `test_discuss_on_a_filed_card_brings_it_back_and_starts_there` | `rules::cards::discuss_on_a_filed_card_brings_it_back_and_starts_there` |
| `test_discuss_says_what_the_bot_is_missing` | `rules::cards::discuss_says_what_the_bot_is_missing` |
| `test_a_button_from_an_older_test_says_so` | `rules::setup::a_panel_from_before_a_restart_still_works` |
| `test_a_button_this_version_doesnt_know_says_so` | `rules::setup::a_panel_from_before_a_restart_still_works` |
| `test_how_they_stand_comes_from_the_ledger` | `rules::buttons::a_stale_label_says_so_and_the_card_catches_up` |

## test_warning_cards.py

| Python test | Rust |
|---|---|
| `test_a_warning_for_the_staff_is_an_alert_with_what_to_do` | `rules::alerts::a_warning_for_the_staff_is_an_alert_with_what_to_do_and_one_only_for_the_window_says_nothing` (built: `warning.raised` with `discord` true is an alert with its fix, its kind `alerts-warning-<kind>` as every alert's kind starts with its feed; the heading says refused, seen, to check or for your information) |
| `test_one_only_for_the_window_says_nothing_in_discord` | `rules::alerts::a_warning_for_the_staff_is_an_alert_with_what_to_do_and_one_only_for_the_window_says_nothing` |
| `test_the_bot_hears_warnings_raised` | `rules::alerts::a_warning_for_the_staff_is_an_alert_with_what_to_do_and_one_only_for_the_window_says_nothing` (the bot's half: a server's `warning.raised` news; the service raises none yet, its warnings catalogue still to carry, design/carry-over.md) |

## test_when_discord_goes_wrong.py

| Python test | Rust |
|---|---|
| `test_discords_calls_are_on_threads_of_their_own` | `service rules::discord::the_fleet_signs_the_bot_in_posts_its_start_and_the_local_connection_shows_it`, `wire::the_web_client_names_the_api_version_and_judges_discords_answers` |
| `test_a_burst_of_events_is_one_read_and_one_after_it` | held by design (X7): no REST reads of Discord's state at all; facts come from the gateway (perms, otherdiscord) |
| `test_changes_in_discord_one_after_another_are_one_read_once_they_stop` | as above |
| `test_an_outage_doesnt_throw_away_the_most_urgent` | `outbox::tests::news_that_was_true_for_a_while_isnt_sent_late_and_past_two_thousand_the_least_urgent_goes`, `outbox::tests::no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through` |
| `test_a_post_only_it_cant_send_is_given_up_on_and_says_so` | `outbox::tests::no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through` |
| `test_what_was_only_true_for_a_while_isnt_posted_hours_late` | `outbox::tests::news_that_was_true_for_a_while_isnt_sent_late_and_past_two_thousand_the_least_urgent_goes` |
| `test_cloudflares_answer_isnt_discords_refusal` | `rest::tests::a_page_that_isnt_discords_or_its_own_trouble_is_unreachable_never_a_refusal`, `wire::the_web_client_names_the_api_version_and_judges_discords_answers` |
| `test_an_empty_file_doesnt_switch_a_running_bot_off` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_the_dashboard_says_what_was_silent` | `gui tests/window.rs::the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token` |
| `test_a_part_switched_off_is_on_the_dashboard` | `gui tests/window.rs::the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token`, `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_a_stray_refusal_of_the_token_doesnt_stay_for_good` | `rules::signing_in::a_bad_token_never_costs_a_login`, `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said` |
| `test_exact_names_are_found_however_many_have_them_in_theirs` | `rules::staff::a_whole_name_is_found_however_many_have_it_in_theirs` (found: a list as someone typed "Bob" showed 25 Bobbys seen since and never Bob; a whole name comes first now) |
| `test_an_outcome_of_lost_kept_post_is_tried_again` | `rules::feed::the_board_is_edited_in_place_and_posted_again_if_deleted` |

## test_who_and_pings.py

| Python test | Rust |
|---|---|
| `test_a_lift_only_offers_who_it_could_lift_and_says_how_they_stand` | `rules::commands::a_lift_only_offers_who_it_could_lift_and_says_how_they_stand` (not built till now: every list offered everyone; /letback, the game's !pardon, lifts a kick alone, D16) |
| `test_acting_on_someone_leaves_out_who_it_already_stands_for` | `rules::commands::acting_on_someone_leaves_out_who_it_already_stands_for_and_says_how_they_stand` (who's been here is searched once two letters are typed, as it was before) |
| `test_what_only_works_in_a_game_only_offers_whos_in_one` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_votes_and_ranks_too` | `rules::commands::votes_and_ranks_offer_who_they_could_change_too` |
| `test_every_choice_is_the_players_tag_so_two_of_a_name_are_told_apart` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids`, `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_someone_found_by_an_old_name_reads_under_the_one_they_use_now` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_a_whole_id_does_for_someone_whos_left` | `vergil rules::from_discord::a_command_from_discord_is_the_members_with_their_id_in_the_ledger` |
| `test_a_whole_id_lifts_and_is_answered_for_in_the_list` | `rules::commands::a_whole_id_is_always_answered_in_the_list_saying_how_they_stand_and_lifts` |
| `test_a_card_uses_the_name_they_were_last_seen_under` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_a_line_can_ping_several_roles` | `rules::people::enough_different_reporters_ping_staff_once` |
| `test_one_role_is_still_written_plainly` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_a_deleted_role_among_several_gets_a_finding` | `rules::check::a_ping_for_a_role_thats_gone_is_a_finding` (the check reads every role a message pings, so one gone among several is found) |
| `test_nobody_outside_staff_sees_the_list` | `rules::setup::case_shows_one_case_and_choices_carry_stand_ins_never_player_ids` |
| `test_who_gets_told_takes_several_roles_and_says_them` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_channels_in_the_setup_offer_every_one_there_is` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |

## test_who_is_who.py

| Python test | Rust |
|---|---|
| `test_a_card_says_who_the_one_way` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_what_was_written_for_discord_is_cleaned_once` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_the_part_writes_players_the_one_way` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_a_forms_title_fits_and_keeps_the_id` | `rules::staff::a_forms_title_fits_and_keeps_the_start_of_their_id` |
| `test_staff_are_named_one_way` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |
| `test_an_appeal_by_a_shared_name_isnt_guessed` | `rules::people::an_appeal_with_only_a_name_cant_lock_the_player_out` |
| `test_a_card_is_about_where_they_were` | `clean::tests::a_player_is_written_the_one_way_with_their_id_in_a_code_box` |

## test_window_and_files.py

| Python test | Rust |
|---|---|
| `test_the_key_is_on_the_dashboard_and_goes_to_huragok` | drop: the Python terminal window; the GUI's Discord page is new (and only shows, for now) |
| `test_setting_the_token_checks_it_and_never_shows_it` | `gui tests/window.rs::the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token`, `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said`, `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_a_refused_token_changes_nothing` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said` |
| `test_webhook_mode_and_off` | `service rules::discord::the_host_sets_the_token_and_switches_the_bot_over_the_local_connection_and_the_token_is_never_said` |
| `test_picking_the_discord` | `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person` |
| `test_with_no_token_the_steps_say_so` | `huragok tests/service.rs::the_discord_command_shows_the_bot_and_never_takes_a_token_on_the_command_line` |
| `test_ranks_from_the_discords_own_roles` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_faculty_by_user_id` | `rules::setup::claim_makes_the_member_faculty_picks_the_discord_and_counts_wrong_codes_per_person` |
| `test_channels_numbered_with_who_can_read_them` | `rules::fleet::the_window_is_told_who_can_read_each_channel`, `gui tests/window.rs::the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token` (built: the view carries who can read each channel, private or @everyone reads, and the window's Discord page shows it beside the channel; the numbered menu was the Python terminal window's, dropped) |
| `test_features_show_what_is_built_and_switch` | `rules::setup::the_setup_panels_edit_the_rows_the_gui_reads_and_only_faculty_may` |
| `test_every_message_in_the_window` | `gui tests/window.rs::the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token` |
| `test_the_update_adds_new_message_lines_and_leaves_the_rest` | `settings::tests::a_kinds_row_changes_only_what_it_names` |
| `test_the_check_in_the_window` | drop: the Python terminal window; the GUI's Discord page is new (and only shows, for now) |
| `test_a_test_post_from_the_window` | drop: the Python terminal window; the GUI's Discord page is new (and only shows, for now) |
| `test_a_test_post_through_a_webhook` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_claim_code_works_once` | `service rules::discord::a_claim_code_made_over_the_local_connection_makes_whoever_types_it_faculty` |
| `test_the_start_loops_webhook_is_checked_before_it_is_kept` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_every_text_is_listed` | `texts::tests::every_key_is_there_once` |
| `test_a_broken_file_is_said_and_can_be_opened` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_the_voice_and_the_hosts_own_words` | `texts::tests::the_hosts_words_keep_their_placeholders_and_a_misspelled_one_stays_readable`, `texts::tests::a_heading_ends_with_the_superintendents_own_words_unless_the_voice_is_plain` |
| `test_who_it_posts_as` | `card::tests::each_post_shows_its_part_in_the_author_line_with_its_face` |
| `test_nothing_pings_unless_named` | `clean::tests::what_players_type_cant_format_ping_or_head_a_card` |
| `test_a_deleted_webhook_is_only_a_post_as_the_bot_and_a_new_one_next_time` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_webhook_without_its_url_is_still_found` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_channel_full_of_webhooks_gets_posts_from_the_bot` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_check_fits_in_one_message` | `rules::check::the_check_fits_one_message_and_counts_what_doesnt` |
| `test_a_plain_voice_posts_as_the_bot_itself` | `texts::tests::a_heading_ends_with_the_superintendents_own_words_unless_the_voice_is_plain` |
| `test_webhook_mode_posts_through_the_outbox_under_each_name` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_start_loop_says_huragok_is_down_when_a_webhook_is_set` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_a_webhook_that_fails_never_stops_the_start_loop` | drop: webhooks are gone (D1: every post goes through the bot) |
| `test_the_first_start_writes_it_off` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_an_update_writes_it_once_and_never_again` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_notes_are_kept_up_to_date_and_the_hosts_values_and_notes_stay` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |
| `test_the_token_stays_through_the_notes_step` | drop: discord.toml is gone; the settings are database rows (the checks on values are in settings.rs) |

## test_word_list_reports.py

| Python test | Rust |
|---|---|
| `test_a_word_on_a_list_that_only_reports_is_a_ticket_and_nothing_else` | `rules::tickets::vergils_heard_ticket_is_posted_and_more_words_join_the_same_card` |
| `test_a_strike_on_a_list_that_only_reports_does_nothing_and_says_so` | `rules::strikes::a_strike_on_a_list_that_only_reports_does_nothing_and_the_strike_button_offers_only_lists_a_strike_does_something_on` (found the Strike button offering every list, one that only reports and one taken off too) |
| `test_a_name_with_a_word_that_only_reports_asks_the_staff` | `rules::tickets::a_name_vergil_asks_about_is_one_card_that_staff_allow_or_ban_and_allowed_isnt_asked_again` |
| `test_a_name_the_staff_allow_isnt_asked_about_again` | `rules::tickets::a_name_vergil_asks_about_is_one_card_that_staff_allow_or_ban_and_allowed_isnt_asked_again` |
| `test_a_name_banned_another_way_closes_its_card` | `rules::strikes::a_name_vergil_asks_about_banned_another_way_closes_its_card` (found the banned names followed with a column that isn't there, `banned_names.by`: a name banned never closed its card, nor was carded) |
| `test_banword_has_a_box_for_each_part_in_any_order` | `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_strike_offers_the_lists_there_are` | `rules::strikes::strike_and_clearstrikes_offer_the_lists_there_are_with_what_a_strike_would_do`, `interactions::tests::a_game_commands_boxes_come_from_its_usage_line` |
| `test_the_lists_come_whole_and_private_over_as_many_messages_as_it_takes` | `rules::strikes::a_word_list_comes_whole_and_private_over_as_many_messages_as_it_takes`, `rules::strikes::every_list_and_every_banned_name_come_whole_from_discord_and_in_game_only_in_short` (built in Vergil: from Discord, `!rules` with no list named gave each list's name, count and ladder, and `!bannames` the latest ten names; now every list with every word, its exceptions and what each strike does or that it only reports, and every banned name with how many; in game they stay short) |
| `test_pages_break_between_lines_and_long_lines_between_words` | `interactions::tests::pages_break_between_lines_and_a_long_line_between_words`, `rules::strikes::a_word_list_comes_whole_and_private_over_as_many_messages_as_it_takes` (not built: every answer was cut at one message; the word lists and banned names now come over as many private follow-ups as it takes) |

## The host's edits from Huragok's window and commands (2 December 2026; no Python test before)

`host.rs`: each server's feed turned on in a channel (none by default, D22) or off, where each kind of the bot's channel
is, where each message kind posts, and staff's notes and flags on a player, written once to the same rows the setup
panels and the slash commands write, said in the audit feed and in force at once. A channel is picked from the bot's
Discord (`View.choices`), or given by its ID while it's offline; one it can't see is refused as a sentence. Tested
through the service: `service`'s `editing::a_servers_own_settings_and_where_the_bot_posts_are_set_through_the_service`
(against the fake Discord) and `editing::a_players_rank_notes_and_flags_and_huragoks_own_settings_are_set_through_the_service`.

## What Huragok's readers show unverified (D31; decided 2 December 2026; no Python test before)

The service hands each server's verdict over with the rest (`ServerNow.unverified`, the window's row words
`unverified: console, status.json`; `ServerNow.game_unverified`, the reader that tells its game among them). The
board's card says the readers under who's on and marks its game once (`Mode: Slayer (unverified)`), the one card for
every server ends the server's line with them, `/server`'s card says them under its game (`Slayer on Guardian
(unverified)`), and the server's feed channel marks its game's lines where the window marks its game (`Guardian ·
Slayer started (unverified)`): `rules::board::a_servers_cards_mark_its_unverified_readers_and_its_game_as_the_window_does`,
`rules::feed::a_feed_channel_marks_the_game_where_the_window_does_when_its_console_reader_is_unverified`. The warnings
about it stay off Discord (there's nothing to do on the server).
