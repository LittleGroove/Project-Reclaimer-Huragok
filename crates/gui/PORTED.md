# What was ported from the Python version's window, and what wasn't

The Python version's window (`window/`: the dashboard, its keys and screens, the second window) is replaced by the GUI
(D10): five pages by part, each one scrollable list with the log panel below, onto the running service over the local
connection. The window is never the service: closing it leaves Huragok running, and only "Stop Huragok" stops it.
So most of what the console window needed (keys, prompts, held lines, paging, the transcript, the second window and
its takeover) goes with it, and what it learned about the screen carries over: text from players never reaches it
with control characters, secrets never reach it, and supervision never waits on it.

Rust tests are in `tests/window.rs` (`window::`, the window driven through AccessKit with `egui_kittest`, its
connection a stand-in) and by module in `src/` (`clean::tests::`, `look::tests::`). What the window reads comes from
the service: `service::feed` (`feed::tests::`, `output::tests::` in `crates/service/src/`) and, end to end against
the stand-in, `e2e::` in `crates/huragok/tests/service.rs`.

## window/test_dashboard.py

| Python test | Rust test, or why not |
|---|---|
| `test_render_fits_the_width_and_shows_every_server` | `window::every_page_shows_its_list_with_the_log_panel_below_and_the_mood_line_above` (the mood line, a row a server with its status, what to look at, the log panel). Fitting a terminal's width is egui's own layout now; a log line too long for the panel is cut with … and shown whole on hover (`Label::truncate`) |
| `test_keys_drive_the_screens` | **Reshaped:** buttons, not keys. `window::a_servers_buttons_send_the_requests_the_commands_send`, `window::stopping_or_restarting_now_with_players_on_asks_first`, `window::stop_huragok_says_the_servers_keep_running_before_it_asks`. M (a `[Server]` chat line) and A (the typed console) aren't in this round: they come with the commands `say` and `rcon` |
| `test_prompts_cancel_and_time_out` | **Dropped:** no prompts. Fields and buttons, nothing that waits for an answer |
| `test_ctrl_c_asks_before_the_window_closes` | **Reshaped:** closing the window never stops Huragok, so there's nothing to ask; stopping Huragok asks, saying the servers keep running: `window::stop_huragok_says_the_servers_keep_running_before_it_asks` |
| `test_one_ctrl_c_press_is_one_key`, `test_key_names`, `test_quick_edit_is_switched_off_and_nothing_else`, `test_a_grave_is_typed_and_an_arrow_types_nothing` | **Dropped:** the console's keyboard. egui takes the keys and the text |
| `test_a_frame_that_cannot_be_drawn_keeps_the_window` | **By construction:** the window draws values it was sent, cleaned as they came (`clean::cleaned`), and does nothing that can fail on a bad row; if the window itself ended, Huragok wouldn't (it's another process, D10) |
| `test_a_second_window_shows_log_lines_the_way_the_first_shows_its_events` | **Reshaped:** every window watches the same feed, the events table's rows as they're written: `e2e::a_window_watches_the_servers_the_events_and_a_servers_console_live`. One window per data folder: opening a second brings the first forward (`Raise`, in the same e2e test; run for real on 1 December 2026: `huragok gui` again said "Huragok's window is already open for this data folder: it comes forward") |
| `test_lines_arriving_during_a_question_are_held_then_shown_with_the_question_again`, `test_a_menu_block_is_laid_out_in_columns_and_drawn_again_after_held_lines` | **Dropped:** the log panel is apart from the list; nothing interrupts anything |
| `test_a_paused_console_never_holds_up_the_loop` | **Reshaped, on the service's side:** a window that falls behind is let go, never waited for, and connects again from the last event it has: `feed::tests::a_watcher_that_falls_behind_is_let_go_never_waited_for`. The window's side never blocks: its connection's threads (`link::ServiceLink`) hand in what came, picked up at the next frame |
| `test_what_a_paused_console_cannot_hold_is_dropped_and_said` | `output::tests::a_flood_never_grows_what_waits_for_the_feed` (the lines a flood brings past 2000 between two looks are counted and said in the panel: "N lines came too fast to show (they're all kept in the database)"); the window keeps the newest 5000 events and console lines (`model::EVENTS_KEPT`, `CONSOLE_KEPT`) |
| `test_control_characters_from_players_and_servers_never_reach_the_terminal` | `window::what_players_and_servers_wrote_reaches_the_screen_cleaned` (a server's name, a player's tag, an event's text; nothing on the screen carries a control or bidi character), `clean::tests::control_characters_and_bidi_tricks_never_reach_the_screen`, `clean::tests::everything_the_service_sends_is_cleaned_as_it_arrives`. Bidi controls and invisible characters are new here (a Python gap, below) |
| `test_wide_names_keep_one_row_per_line_and_the_columns_lined_up`, `test_a_name_cut_inside_an_emoji_or_a_console_without_the_characters_still_gets_its_frame` | **Dropped:** terminal cells. egui measures text itself, a log line is one row (cut, never wrapped), and the system's fonts stand in for CJK and other scripts egui's own lack (`eframe`'s `system_fonts`; seen in the real run: `サーバー太郎`) |
| `test_a_second_window_keeps_the_last_good_live_file` | **Dropped** with `records/live.json`: the snapshot comes whole over the connection. A window that loses the service says so and never shows what it last knew as if it were still so: `window::a_stopped_service_is_said_plainly_and_started_once_as_the_window_opens` |
| `test_keys_pressed_during_long_work_never_answer_the_next_question` | **By construction:** requests go on the connection's own thread with a ticket; the window never waits, and each answer lands under what asked it (`window::players_seen_are_searched_by_name_id_or_number_and_the_answer_shows_under_the_player`) |
| `test_a_second_window_waits_as_long_as_the_work_takes` | Each request waits on its own thread (`link::wait_for`: up to `ipc::ANSWER_WAIT`, an install of Huragok's update `updates::INSTALL_WAIT` as `huragok update` waits, a `[Server]` line every server's turn), so none waits behind another (`link::tests::a_request_the_service_answers_late_never_holds_another_back`, the audit of 7 December 2026, G2); no answer is said where it was asked ("Huragok didn't answer (…); it may still be doing it", `ipc::Unanswered`) |
| `test_start_at_boot_is_switched_off_the_loop` | **Later:** the window's page for starting by itself. It's built in `crates/install` and the commands (`huragok autostart`, `huragok install`), which run in the foreground (`crates/install/PORTED.md`) |
| `test_the_window_writes_its_transcript_into_its_own_folder` | **Dropped** with `logs/window.log` (the inventory, §3): what the window asks goes into the events table as the service's `request` lines |
| `test_lines_are_coloured_by_what_they_say_everywhere` | **Reshaped:** coloured by what Huragok knows a line is, never by its words: an event by its level, then its kind (`look::tests::lines_are_coloured_by_huragoks_own_kind_never_by_their_words`); a console line by what the log reader made of it (`output::tests::tones_come_from_the_programs_own_words_never_from_what_a_player_said`, `look::tests::console_lines_wear_what_the_log_reader_made_of_them`). `watch`'s colours come with `logs --follow` |
| `test_a_second_window_stops_waiting_when_the_supervising_window_goes` | A service that closes ends the watch at once (`e2e::a_window_watches_…`: "it ends when the service does"), and the window says so (`window::a_stopped_service_is_said_plainly_…`); a request in flight gets "Huragok isn't running" from its own connection, never a 10-minute wait |
| `test_v_reads_the_card_again_when_the_live_picture_changes_under_it` | **Dropped:** the snapshot is a value sent whole; nothing is read across threads while it changes |

## window/test_whoswho.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_records_read_read_only` | **Reshaped:** the window reads nothing itself; the service (the one writer) answers `find`: `feed::tests::players_are_found_by_name_id_or_number_and_the_latest_seen_come_first` (by name now or before, a player ID's start of 5 or more, `#n`/`#n Server` for whoever is on as that now; a search's `%` and `_` are letters) |
| `test_found_the_way_the_game_finds_a_player` | Vergil's finding (`crates/vergil`, `find` tests). The window acts by the player's whole ID, so there's no name to mistake: `window::a_players_buttons_act_on_every_server_by_their_player_id_with_a_reason_and_a_time` |
| `test_a_console_line_and_the_player_in_it`, `test_the_console_finds_the_player_before_it_sends` | **Dropped** with the typed console (it comes back with `rcon`); "kick nate higgins spam" acting on nobody is Vergil's rule for typed names |
| `test_bans_find_the_player_too` | Lifting from the Moderation page names the player ID or the address: `window::whats_in_force_is_lifted_from_the_moderation_page_once_said_yes_to` |
| `test_the_p_list_shows_each_player_as_their_tag` | `window::every_page_shows_…` (`Bravo Player b2b2b2b2 (#4) [Alpha]`, as Vergil writes it) |
| `test_lines_are_coloured_by_huragoks_words_not_a_players_name` | `look::tests::lines_are_coloured_by_huragoks_own_kind_never_by_their_words` (by construction: the words are never read; a Python gap, below) |
| `test_discord_faculty_are_listed_with_the_name_noted_beside_them` | **Later:** Discord |

## window/test_manage_screens.py

| Python test | Rust test, or why not |
|---|---|
| `test_the_settings_catalogue_reads_parses_and_writes`, `test_multi_line_values_are_replaced_whole` | **Reshaped:** settings.toml is gone (D13); the catalogue is `service::settings::SHOWN` (a few, each with its meaning and what it takes), checked as the service reads it: `window::huragoks_own_settings_say_what_each_means_and_change_in_place`, `editing::a_players_rank_notes_and_flags_and_huragoks_own_settings_are_set_through_the_service` |
| `test_events_as_console_lines`, `test_console_lines_write_every_player_as_their_tag` | The events' words are the service's and Vergil's (`vergil` `tag` tests); the window shows them as they are, cleaned |
| `test_the_manage_screens` | **Reshaped:** a server opens in place, its console below: `window::a_server_open_brings_its_console_into_the_panel`, `window::a_server_named_as_the_window_opens_is_open_with_its_console_below` (`huragok gui --server Alpha`). Its own settings (autostart, daily restart, priority), never its files: `window::a_servers_own_settings_are_changed_from_its_row_and_never_its_files`, through the service `editing::a_servers_own_settings_and_where_the_bot_posts_are_set_through_the_service` |
| `test_enter_at_a_new_value_leaves_the_setting_and_passwords_stay_hidden` | Nothing secret is sent to the window: no setting it shows is a secret, and a typed password is masked before it's kept or sent (below). Huragok's own few settings, each with what it means, changed in place and in force at once: `window::huragoks_own_settings_say_what_each_means_and_change_in_place`, `editing::a_players_rank_notes_and_flags_and_huragoks_own_settings_are_set_through_the_service` |
| `test_the_admins_lists_show_who_each_is` | **Later:** a server's own admins and vote-kick immune lists |
| `test_console_lines_that_set_a_password_are_masked` | `output::tests::a_typed_password_is_masked_before_it_is_kept` (`[rcon] 127.0.0.1:59795: password …`, 0.9's `RCON … as Alice: …`, a name with `: ` in it hiding nothing), `e2e::a_servers_output_is_kept_in_the_database_and_nothing_is_lost_or_doubled_when_huragok_starts_again` (never in the database), and `rcon`'s `a_line_that_sets_a_password_is_masked` |
| `test_the_program_update_service_says_a_release_is_out_and_installs_nothing`, `test_servers_that_update_themselves_are_left_to_it`, `test_one_server_updating_itself_brings_the_others_along`, `test_with_follow_off_no_server_is_restarted_for_a_release`, `test_a_self_update_that_didnt_arrive_is_warned_about_after_70_minutes`, `test_a_failed_self_update_is_warned_about_at_once`, `test_a_server_that_updated_itself_as_it_started_is_moved_off_the_old_file`, `test_the_programs_version_comes_from_the_program`, `test_a_program_older_than_its_settings_is_said_and_never_replaced`, `test_a_pre_release_that_doesnt_know_a_setting_is_left_alone`, `test_a_program_older_than_its_settings_when_github_says_no`, `test_auto_update_needs_a_program_file_of_its_own` | **Not the window's:** the updates piece (later). Reading the program's own update lines is `serverlog`'s (`ConsoleEvent::SelfUpdate`, `UpdateFailed`, golden lines) |
| `test_the_programs_own_update_lines_are_read` | `serverlog`'s golden console lines |
| `test_workshop_update_settings` | **Dropped:** Workshop management (Q15) |
| `test_required_roles`, `test_the_relay_signs_moderators_in_and_gates_commands`, `test_relay_settings_are_checked` | **Later:** the moderators' console relay |

## window/test_files_screens.py

| Python test | Rust test, or why not |
|---|---|
| `test_every_setting_the_template_writes_is_in_the_catalogue`, `test_a_change_is_checked_as_huragok_reads_the_file_before_it_is_made`, `test_typed_values_are_read_as_the_file_takes_them`, `test_array_blocks_and_top_keys_are_changed_in_place`, `test_d_changes_settings_toml_a_step_at_a_time`, `test_d_settings_toml_refuses_and_takes_out` | **Dropped:** settings.toml (D13). Settings in the window: later |
| `test_moderators_of_the_console_relay` | **Later:** the relay |
| `test_who_is_who_and_who_may_use_which_command`, `test_d_changes_who_is_who_and_the_commands`, `test_d_names_role_holders_from_the_records_and_notes_them_as_in_game`, `test_d_commands_toml_made_faculty_typed_and_the_cooldown` | **Ranks done:** a player's rank on the Players page (any, the host's; taking one down asks first), with notes and flags: `window::a_players_rank_notes_and_flags_are_edited_from_the_players_page_and_taking_away_asks_first`, `editing::a_players_rank_notes_and_flags_…`. **Later:** who may use which command (`command_ranks`), and the cooldown |
| `test_rules_are_written_in_their_five_parts_and_read_back`, `test_d_adds_vergils_rules_and_banned_names`, `test_d_word_list_changes_and_refusals`, `test_d_word_list_mutes_for_good_after_a_number_of_strikes` | **Reshaped:** the five-part line went with automod.txt; a rule is its name, its words and its steps written each strike in turn (`mute 1d, mute 7d, kick 1h + mute perm, 5: ban`), read back as written (`rule_data::steps_are_written_and_read_back_as_the_window_and_the_commands_write_them`), the ladder shown in words as they're typed, refusals said: `window::word_rules_are_made_edited_moved_and_retired_only_with_a_yes`, `editing::word_rules_and_names_are_written_once_and_a_rule_with_strikes_is_retired_never_deleted`; shown as before: `window::word_rules_show_their_steps_and_their_words_only_when_asked` |
| `test_banned_names_are_added_and_taken_off_with_their_notes` | `window::names_are_banned_and_lifted_with_a_yes_and_interval_messages_are_only_event_rules`, `editing::word_rules_and_names_are_written_once_…` (as `!banname` and `!unbanname` do it, a note kept beside it) |
| `test_the_mods_switched_off_are_read_from_the_hosts_file` | **Dropped:** content management (Q15) |
| `test_the_players_seen_lately` | `feed::tests::players_are_found_by_name_id_or_number_and_the_latest_seen_come_first` (no search: the latest seen first) |
| `test_the_dashboard_has_o_open_and_no_e`, `test_o_opens_the_folder_and_any_file_as_it_is` | **Dropped:** keys, and O (opening files is the console's way; the Huragok page names the folders) |
| `test_d_says_what_it_cant_read` | A request that fails says why, in red, under what asked it (`window::players_seen_are_searched_…`) |
| `test_d_has_a_servers_bans_and_g_its_playlists_and_custom_games` | **Later:** a server's own ban list (Huragok's own is the Moderation page's "In force"); playlists (Q15) |
| `test_d_puts_back_a_version_of_dedicated_toml_kept_around_a_quick_action`, `test_putting_back_a_version_kept_without_the_console_password_keeps_the_one_the_server_has` | **Dropped:** hands-off: Huragok never writes a server's files (D12, Q15) |

## Rules with no Python test before

- `window::a_stopped_service_is_said_plainly_and_started_once_as_the_window_opens`: opening the window starts the
  service once if it isn't running (and never again by itself: after "Stop Huragok" it stays stopped until asked);
  a stopped or lost service is said in words, with "Start Huragok".
- `window::the_log_panel_shows_this_pages_part_or_every_part`, `window::a_server_open_brings_its_console_into_the_panel`
  (its console comes with the feed only while it's shown).
- `feed::tests::updates_are_one_json_line_each`, `feed::tests::a_snapshot_goes_out_only_when_it_changed`,
  `feed::tests::the_events_after_the_last_one_a_window_has_come_and_debug_lines_never_do`.
- `window::the_every_server_row_starts_all_and_restarts_all_that_are_up_with_the_same_confirms`: the Servers page's
  every-server row (the console window's `restart all`, `fleet.py:251-257`): start every server, and restart every
  one that's up with a countdown, now, after the game or when empty, as `huragok server start all` and `huragok server
  restart all` do (the service leaves stopped servers alone, `Restart::if_running`); restarting every one now with
  players on asks first, counting the players on every server that's up; every server's answer under the row.

## Python gaps found while porting (still in Python; held here)

- **Lines coloured by a player's name** (`window/dashboard.py:122-124`, `:255-261`, with `window/tui.py:631-639`).
  `event_colour` takes out only the names of players on now (`players_on(rows)`): a line about someone who has left
  (their leave, a kick or ban after they've gone) is coloured by the words in their name, so a player called
  `FAILED` turns it yellow and `Crashed` red. Here a line's colour comes from its level and kind, never its words.
- **Bidi controls reach the terminal** (`window/tui.py:105`): `_UNSAFE` covers C0, C1 and lone surrogates, not the
  bidi embeddings, overrides and isolates (U+202A-U+202E, U+2066-U+2069), so a name with a right-to-left override
  turns the rest of its line around on a terminal that does bidi. Here they're a `?`, with the invisible characters
  that hide what a name is (`clean.rs`).

## Editing (2 December 2026; rules with no Python test before)

- **Every edit goes through the service, as the commands send it, and is written once:** the requests a page sends,
  `window::word_rules_are_made_…`, `window::names_are_banned_…`, `window::a_players_rank_notes_and_flags_…`,
  `window::a_servers_own_settings_…`, `window::the_discord_page_turns_each_servers_feed_on_in_a_channel_and_picks_where_things_post`,
  `window::with_the_bot_offline_a_channel_is_given_by_its_id`, `window::huragoks_own_settings_…`; what the service
  writes: `service`'s `editing::` tests (`crates/service/tests/rules/editing.rs`); the terminal's commands through the
  real pipe: `e2e::the_commands_edit_what_the_window_edits_through_the_running_service`.
- **Guarded:** anything that removes or lifts (retire, lift, remove, a rank taken down, a note taken away, a flag
  taken off, a feed turned off, a channel unset; a player's Unmute, Pardon, Unban, Clear strikes and Revoke VPN, and
  every lift in In force, decided 22 December 2026) asks first, beside the row it's about; nothing is
  sent before the yes (the same tests, `window::clearing_strikes_and_every_lift_on_a_players_card_ask_first_beside_it`,
  `window::whats_in_force_is_lifted_from_the_moderation_page_once_said_yes_to`).
- **Plain words:** a refusal is a sentence under what asked (`editing::` tests: "Not saved: an interval message goes
  once a minute at most, so every 1m or longer."), and a rule's steps that don't read say why as they're typed.
- **Text from players or the host never reaches the screen raw:** every reply comes through `clean::cleaned`, the
  player's card too (`window::a_players_rank_notes_and_flags_…`: a note's right-to-left override shows as `?`).
- **Screenshots:** `window::screenshots_of_the_editors` (ignored; `HURAGOK_SHOTS=<folder>` renders each editor with
  wgpu, looked at by hand).

## The look (L1, 2–3 December 2026; from ONI RCON's spec, not the Python version)

Behaviour from ONI RCON's spec, `design/oni-rcon/01` and `03`, never its code; the picks and where each is
built are in `design/look.md`. Every colour, font, size, room, corner, face style, reaction and timing is in
`theme.rs`.

- **The face's reactions** (01 §10: priority, the 1.2 s lockout, the hold, dropped never queued):
  `look::the_face_takes_a_join_drops_a_second_too_soon_gives_way_to_a_call_and_goes_back_to_the_mood`,
  `look::a_ban_put_in_force_makes_the_face_say_crime_doesnt_pay_and_raises_a_toast`,
  `face::tests::higher_interrupts_equal_waits_out_the_lockout_and_lower_is_dropped_never_queued`; blinks
  `face::tests::a_blink_is_…`; the faces read off their text `art::tests::every_face_is_read_off_its_text_…`.
- **The alert level and unseen counts** (01 §13, 03 "Alert state"):
  `look::a_crash_raises_the_alert_level_counts_it_unseen_and_puts_up_the_banner_until_its_server_is_opened`,
  `look::a_call_for_staff_is_counted_on_the_players_tab_and_on_its_servers_row`,
  `alerts::tests::the_level_is_alert_while_anything_is_unseen_…`; toasts `alerts::tests::toasts_go_when_…`.
- **Rows, compact past 12, shortened names** (03 "Station cards", "Fleet mode", "Server name shortening"):
  `look::past_twelve_servers_the_rows_are_one_line_each`,
  `look::names_that_share_a_community_tag_show_what_tells_them_apart_with_the_tag_as_a_chip`, `names::tests::`.
- **The palette, keys 1-9, go-to, the field manual** (03 "Command palette", "Fleet navigation", "Field manual"):
  `look::keys_1_to_9_and_the_go_to_list_open_a_server_and_ctrl_k_opens_the_palette`,
  `look::the_palette_asks_first_before_cutting_a_game_short_as_the_rows_button_does`, `overlays::tests::`.
- **IPs hidden, shown for the window's life** (03 "Address redaction", P30):
  `look::ips_are_hidden_as_the_window_opens_and_once_shown_stay_shown_until_it_closes`,
  `look::addresses_in_the_log_panel_are_masked_until_ips_are_shown`, `clean::tests::addresses_are_masked_…`; the
  glyph from the ID (03 "The biometric glyph", Huragok's own pinwheel) `art::tests::one_id_always_draws_one_glyph_…`.
- **Broadcast with a tally** (03 "Talk-back and broadcast", P40, through `huragok say`'s request, D27):
  `look::saying_on_every_server_goes_the_way_huragok_say_does_and_its_tally_shows_with_a_toast`.
- **Art and sounds in the database** (P43): `look::the_hosts_own_picture_takes_a_faces_place_and_its_file_is_loaded_by_the_service`,
  `service::art::tests::`, `db`'s `the_schema_checks_what_it_can`.
- **Screenshots:** `look::screenshots_of_the_look` (ignored; `HURAGOK_SHOTS=<folder>`, needs a GPU adapter): the
  Servers page normal and compact, toasts and the banner, the alarm's peak and low, the palette, go-to, the dossier
  with IPs hidden and shown, About, the field manual's faces, the window's icon, the small faces enlarged.
