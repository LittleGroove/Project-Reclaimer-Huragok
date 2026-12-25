# What was ported from the Python version, and what wasn't

Vergil is in two pieces. The **second** (acting) is at the end of this file: players and the one tag, finding players,
ranks, the ledger, what's in force on every server, one mutes table, strikes acting, names at join, the in-game commands,
votes, voice toggles, interval messages and notices, echoes (X12), and requests from outside a game; the 28 tests the
first piece moved to it now each name the Rust test that holds them (in the tables below), and every other Python test
of what it builds is in "The second piece" further down.

The **first** piece of Vergil is the word matcher, word rules as data, and the strike ladder. The spec is the Python
version's tests of `players/automod/` (`matcher.py`, `rules.py`, the ladder in `automod.py`) and `core/text.py`:
`engine/tests/players/test_automod.py` (82), `test_automod_audit.py` (6) and `test_audit_1106_vergil.py` (6), plus the
word list tests elsewhere (12, in 4 files). 106 in all. Each one is below, with the Rust test that holds its rule now
(in `tests/rules/`, by module) or where it went.

**56 ported** (12 of them in part, marked so: the rest of what they check belongs to a later piece, named in the row),
**28 moved** to the second piece (each now names its Rust test; `!report` quoting a word is held by the Discord bot's test), and **22 dropped**
by design (the word list and names files, their layouts and encodings, window D, Python's own migrations). 27 more
tests hold rules the Python tests didn't (a few also hold part of one), including two golden files of cases run through
the Python version itself; they're listed at the end, with the Python bug and the gap found. 76 Rust tests in all,
every one also run on Linux (WSL's Ubuntu 22.04).

The Python tests' strings are golden cases here, word for word. While porting, 33,000 random cases (rules, modes and
lines of every kind of character) went through the Python matcher and this one and agreed on every hit, its word, what
it caught and where, and on `normalise`, `apart` and `plain_name`; every code point normalises as Python's does except
the 5,211 characters new in Unicode 16.0, which Python 3.13 (Unicode 15.1) takes out as unassigned.

The ladder tests are written in the Python version's own word list lines: `tests/rules/legacy.rs` reads a line as
`parse_line` did and turns it into a rule's steps, as the exporter will (below), so each test checks the same line,
strike for strike, with the same words.

## test_automod.py

| Python test | Rust test, or where it went |
|---|---|
| `test_kicks_with_cascading_times_then_a_ban` | `ladder::kicks_with_cascading_times_then_a_ban` |
| `test_the_hosts_examples` | `ladder::the_hosts_examples` |
| `test_mutes_then_kicks_then_the_ban` | `ladder::mutes_then_kicks_then_the_ban` (its check of the line's parsed fields is the five-part layout's: dropped) |
| `test_a_number_last_in_the_mutes_is_the_strikes_before_muted_for_good` | `ladder::a_number_last_in_the_mutes_is_the_strikes_before_muted_for_good` |
| `test_the_hosts_lines_how_many_strikes_before_the_kicks_and_the_ban_before_muted_for_good` | `ladder::the_hosts_lines_how_many_strikes_before_the_kicks_and_the_ban_before_muted_for_good` (the line written back: no file) |
| `test_a_0_in_the_kicks_alone_is_a_plain_kick_forever` | `ladder::a_0_in_the_kicks_alone_is_a_plain_kick_forever` (lines written back: no file) |
| `test_a_line_with_nothing_in_it_only_reports` | `ladder::a_line_with_nothing_in_it_only_reports`. "No name needed when nothing adds up" (`unnamed_ladders`) is gone: every rule has an id |
| `test_the_0_2_layout_reads_as_it_always_did` | `ladder::the_0_2_layout_reads_as_it_always_did` (a three-part line in a 0.2 list being refused is the exporter's: Python reads the file) |
| `test_other_shapes` | `ladder::other_shapes` |
| `test_mute_times_past_the_start_of_the_kicks_kick_then_mute` | `ladder::mute_times_past_the_start_of_the_kicks_kick_then_mute` |
| `test_no_limit_on_the_counts` | `ladder::no_limit_on_the_counts` (and a ban after a billion kicks is two steps) |
| `test_severity_order` | `ladder::the_heavier_step_sorts_later` |
| `test_mistakes_name_the_line` (27 lines) | **In part.** What a rule can still get wrong: `rule_data::what_else_a_rule_cant_hold` (`-onlyallowed`, `two words`, `name`), `rule_data::steps_go_in_order_from_the_first_strike_and_nothing_comes_after_the_ban` (`perm, 1d`), `times::a_time_is_digits_and_a_unit` (`1 hour`, `soon`, `²`). A kick for good can't be written (a kick's time is a time or the server's own). The other lines are mistakes of the five-part layout (counts in the wrong part, more times than strikes, kicks starting after the ban): a list of steps can't say them |
| `test_a_list_says_its_layout_by_the_note_naming_its_parts` | **Dropped:** the file's layouts. The exporter reads both with Python's own `parse_lenient` |
| `test_each_line_of_the_layout_up_to_0_5_0_in_the_new_one` | **Dropped:** as above |
| `test_a_list_in_the_layout_up_to_0_5_0_is_read_in_the_new_one` | **Dropped:** as above |
| `test_a_list_in_the_layout_up_to_0_5_0_isnt_changed_until_its_rewritten` | **Dropped:** editing the file |
| `test_the_whole_file` | **In part:** two rules with one name, `rule_data::a_rule_that_doesnt_read_is_left_out_not_the_whole_list`. Unnamed lines' `rule<n>` names are the exporter's (below) |
| `test_a_line_that_doesnt_read_is_left_out_not_the_whole_list` | `rule_data::a_rule_that_doesnt_read_is_left_out_not_the_whole_list` (it keeps its id and place) |
| `test_vergil_starts_with_the_lines_that_read_and_keeps_watching` | `rule_data::an_edit_that_brings_a_problem_keeps_the_rules_in_force` (noticing an edit is the service's) |
| `test_vergil_forgets_what_only_mattered_for_moments` | `chat::what_is_kept_says_when_it_was_last_touched`, `chat::only_the_last_three_lines_are_kept`, and every other map (@numbers, cooldowns, names asked about, name kicks, mutes put back, votes explained, respawns): `server_side::what_only_mattered_for_moments_is_forgotten` |
| `test_check_points_out_the_old_layout` | **Dropped:** no layouts |
| `test_how_long_is_left` | `acting::mutes_last_through_a_rejoin_and_a_restart_of_the_server` ("23 hours 59 minutes left": `action::describe_left`) |
| `test_disguises_are_caught` | `disguises::disguises_are_caught` |
| `test_capital_greek_and_small_capitals_are_read_as_the_letters_they_look_like` | `disguises::capital_greek_and_small_capitals_are_read_as_the_letters_they_look_like` |
| `test_whole_words_only` | `words::whole_words_only` |
| `test_a_split_word_is_still_the_word` | `words::a_split_word_is_still_the_word` |
| `test_doubled_letters_stay_doubled` | `words::doubled_letters_stay_doubled` |
| `test_stars_and_exceptions` | `words::stars_and_exceptions` |
| `test_phrases` | `words::phrases` |
| `test_innocent_chat_is_left_alone` | `words::innocent_chat_is_left_alone` |
| `test_long_lines_stay_fast` | `speed::long_lines_stay_fast`, and `speed::lines_made_to_be_slow_stay_fast` |
| `test_normalise` | `disguises::a_line_is_normalised_as_the_python_version_did` |
| `test_the_ladder_in_a_game` | What the strike says: `strikes::the_next_strike_says_its_number_what_it_does_and_what_comes_after`; the messages word for word, the mute, the timed kick and the ban sent on every server, the ledger: `acting::the_ladder_in_a_game_mute_then_kick_then_ban_on_every_server_with_vergils_words` |
| `test_mutes_follow_the_ladder_and_last_through_a_rejoin` | The ladder and `!strikes`' words: `strikes::the_next_strike_says_its_number_what_it_does_and_what_comes_after`, `lists::strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave`; through a rejoin: `acting::mutes_last_through_a_rejoin_and_a_restart_of_the_server` |
| `test_a_strike_while_away_mutes_them_when_they_join` | `acting::a_strike_while_away_mutes_them_when_they_join_and_its_time_starts_then` |
| `test_a_mute_the_server_lost_while_huragok_was_off_comes_back` | `acting::a_mute_the_server_lost_while_huragok_was_off_comes_back` |
| `test_split_lines_and_exemptions` | `chat::a_word_split_over_lines_sent_close_together_is_caught`; exempt ranks (their rank anywhere: ranks are every server's): `acting::exempt_ranks_are_never_caught_and_staff_quoting_a_word_in_a_command_arent_struck` |
| `test_a_bad_name_is_kicked_every_join_until_it_changes` | `names::a_name_with_a_listed_word_is_kicked_until_it_changes_with_no_strike`; the kick and the pardon sent, at every join: `acting::a_bad_name_is_kicked_every_join_until_it_changes_with_no_strike_and_let_straight_back` |
| `test_strike_name_bans_the_name_and_unbanname_lifts_it` | `names::a_banned_name_disguised_or_not_is_kicked_and_stars_lift_its_ends`; the commands: `lists::strike_name_bans_the_name_and_a_report_only_list_takes_no_strike`, `lists::banname_bans_a_players_name_or_a_name_itself_kicks_them_and_unbanname_lifts_it` |
| `test_strike_finds_a_name_with_spaces` | `players::a_name_with_spaces_needs_no_quotes_and_its_longest_match_wins` (every command finds its player through `find`) |
| `test_banname_bans_a_players_name_or_a_name_itself` | `names::a_banned_name_disguised_or_not_is_kicked_and_stars_lift_its_ends`, `lists::banname_bans_a_players_name_or_a_name_itself_kicks_them_and_unbanname_lifts_it` (`!banname 9` refused) |
| `test_a_name_banned_in_the_file_kicks_whoever_is_on` | `names::a_banned_name_disguised_or_not_is_kicked_and_stars_lift_its_ends`; whoever's on kicked as the name is banned: `lists::banname_bans_a_players_name_or_a_name_itself_kicks_them_and_unbanname_lifts_it` (no file: names are banned by a command, or the GUI later) |
| `test_how_a_word_catches_a_name` | `names::how_a_word_catches_a_name` (`name_match = "everywhere"` refused: `NameMatch::parse`) |
| `test_a_name_with_a_listed_word_run_into_it_is_kicked` | `names::a_name_with_a_listed_word_is_kicked_until_it_changes_with_no_strike` |
| `test_name_match_words_takes_the_name_apart_first` | `names::name_match_words_takes_the_name_apart_first` |
| `test_banword_adds_a_line_from_the_game` | `lists::banword_adds_words_to_a_list_or_makes_a_new_one` (C5, over the tables; the three parts read by `ladder_text`) |
| `test_rules_bannames_and_changebanword_from_the_game` | `lists::changebanword_gives_new_steps_and_rules_lists_every_list_with_its_words`, `lists::banname_bans_a_players_name_or_a_name_itself_kicks_them_and_unbanname_lifts_it` (`!bannames` and its @numbers) |
| `test_unbanword_takes_a_word_off` | `lists::unbanword_takes_a_word_off_and_a_list_left_with_none_goes_but_keeps_its_strikes` |
| `test_strike_strikes_and_pardonplayer` | `lists::strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave`; a pardoned strike no longer counting: `strikes::only_live_strikes_on_the_rule_count_and_a_dry_runs_count_apart` |
| `test_dry_run_counts_without_acting` | `acting::dry_run_counts_its_strikes_apart_without_acting` (nothing sent; the ledger's row a dry run's), `strikes::only_live_strikes_on_the_rule_count_and_a_dry_runs_count_apart` |
| `test_edits_apply_while_running` | `rule_data::an_edit_that_brings_a_problem_keeps_the_rules_in_force` |
| `test_a_word_of_nothing_is_refused_with_its_line` (7 characters) | `rule_data::a_word_of_nothing_is_refused_with_its_codes` |
| `test_an_exception_of_nothing_is_dropped_and_a_word_of_nothing_never_matches` | `words::an_exception_of_nothing_is_dropped_and_a_word_of_nothing_never_matches` |
| `test_a_number_is_not_a_word` | `words::a_number_is_not_a_word` |
| `test_letters_with_stand_ins_still_are` | `words::letters_with_stand_ins_still_are` |
| `test_a_listed_number_is_matched_as_written` | `words::a_listed_number_is_matched_as_written` |
| `test_more_disguises_are_caught` | `disguises::more_disguises_are_caught` |
| `test_a_typical_list_leaves_everyday_chat_alone` | `words::a_typical_list_leaves_everyday_chat_alone` |
| `test_word_lists_saved_by_windows_editors_are_read` | **Dropped:** no file. The exporter reads them with Python's `read_text` |
| `test_a_list_in_another_encoding_or_held_by_an_editor_keeps_the_rules` | **Dropped:** no file |
| `test_the_names_file_in_utf16_is_kept_and_an_unreadable_one_is_left_alone` | **Dropped:** no file |
| `test_a_moderator_quoting_the_word_in_a_command_isnt_struck` | `acting::exempt_ranks_are_never_caught_and_staff_quoting_a_word_in_a_command_arent_struck` (one they may use; one they may not is chat) |
| `test_who_a_strike_is_for` | `lists::strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave` (the player found as every command finds one: `players`' tests; who gave it on the strike and the ledger) |
| `test_a_strike_lands_on_the_server_they_are_on` | `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes` (muted on Bravo, where they are), `acting::the_ladder_in_a_game_mute_then_kick_then_ban_on_every_server_with_vergils_words` |
| `test_a_strike_on_a_player_also_on_a_frozen_server_holds_nothing_up` | By construction: each server's jobs are its own outbox's (`service::outbox`, a task per server); `every_server::a_frozen_servers_late_echo_neither_bans_again_nor_undoes_an_unban` |
| `test_mutes_come_back_after_a_restart_unseen_and_after_a_shorter_mute` | `acting::mutes_last_through_a_rejoin_and_a_restart_of_the_server`, `acting::a_shorter_mute_from_the_server_running_out_brings_vergils_longer_one_back`, `acting::a_mute_with_under_a_minute_left_isnt_put_back_when_the_servers_runs_out` |
| `test_a_moderators_mute_lasts_its_time_through_a_restart` | One mutes table (C4): `acting::a_mute_the_server_lost_while_huragok_was_off_comes_back`, `every_server::a_mute_given_on_the_server_is_kept_and_an_unmute_anywhere_ends_it` |
| `test_a_mute_for_someone_who_left_waits_for_them_and_nobody_else` | `acting::a_strike_while_away_mutes_them_when_they_join_and_its_time_starts_then` (Charlie joining starts nothing) |
| `test_unmute_reaches_a_player_who_left_and_ends_vergils_mute` | `acting::an_unmute_reaches_a_player_who_left_and_ends_a_mute_waiting_for_them`, `acting::a_shorter_mute_from_the_server_running_out_brings_vergils_longer_one_back` (someone's unmute ends Vergil's) |
| `test_pardonplayer_lifts_only_the_bans_automod_gave` | `lists::strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave` (someone else's ban stands, `automod.py:1782`) |
| `test_a_kick_with_a_mute_removes_them_then_mutes_them_once_back` | `acting::a_timed_kick_then_mute_starts_the_mute_as_the_kick_ends`; the step: `ladder::mute_times_past_the_start_of_the_kicks_kick_then_mute` |
| `test_a_plain_kick_with_a_mute_kicks_them_then_mutes_them_once_back` | `acting::a_kick_with_a_mute_removes_them_then_mutes_them_once_back` (the mute's time from their return) |
| `test_a_brace_in_a_custom_message_is_found_before_it_breaks_a_strike` | `acting::a_hosts_own_line_with_a_stray_brace_is_found_and_the_default_kept` |
| `test_a_message_that_fails_at_run_time_falls_back_to_the_default` | `acting::a_hosts_own_line_with_a_stray_brace_is_found_and_the_default_kept`: a placeholder it doesn't fill reads as nothing (`command::fill`), so a line checked as it's read can't fail at run time |
| `test_check_and_the_start_warn_about_unnamed_lines_whose_strikes_add_up` | **Dropped:** strikes point at an id, so an unnamed line's strikes can't move (the problem C3 removes). The exporter names them (below) |
| `test_lines_close_together_are_one_strike_by_default` | `chat::lines_close_together_are_one_strike` |
| `test_forget_after_days_starts_the_ladder_again` | `strikes::forget_after_days_starts_the_ladder_again` |
| `test_a_database_from_0_2_gets_the_lifted_columns_and_keeps_its_strikes` | **Dropped:** Python's migrations; `schema_1.sql` starts afresh |
| `test_a_database_from_0_4_still_reads_after_a_roll_back` | **Dropped:** as above |
| `test_a_line_break_only_python_sees_doesnt_move_the_word_lists_lines` | `rule_data::the_words_column_splits_at_line_ends_only` (the words column, split at `\n` and `\r` only) |
| `test_a_time_of_0m_is_never_sent_and_check_names_it` | `ladder::a_time_of_0m_becomes_the_servers_plain_kick_never_a_time_of_0` (an old list's 0m), `rule_data::a_time_of_0_is_refused_the_server_may_read_it_as_no_end` (a new 0 refused) |

## test_automod_audit.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_report_quoting_a_word_goes_unstruck_once_a_minute_not_every_line` | `discord rules::strikes::someone_quoting_a_word_in_a_report_isnt_struck_once_a_minute_and_with_no_discord_its_chat` (`!report` and `!calladmin` saying something, while the bot takes them: once a minute, `chat::QUOTED_EVERY`; with no bot they're chat, as in the Python version) |
| `test_a_word_that_only_reports_doesnt_hold_up_a_strike` | `chat::a_word_that_only_reports_doesnt_hold_up_a_strike` |
| `test_digits_glued_to_a_word_dont_hide_it` (18 cases) | `words::digits_glued_to_a_word_dont_hide_it` |
| `test_a_mute_after_the_servers_own_kick_starts_when_theyre_back` | `acting::a_kick_with_a_mute_removes_them_then_mutes_them_once_back` |
| `test_an_unmute_while_theyre_away_ends_a_mute_waiting_for_them` | `acting::an_unmute_reaches_a_player_who_left_and_ends_a_mute_waiting_for_them` |
| `test_a_line_vergil_runs_without_doesnt_stop_changes_to_the_others` | `rule_data::an_edit_that_brings_a_problem_keeps_the_rules_in_force` |

## test_audit_1106_vergil.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_pardon_lets_back_someone_the_servers_kick_removed_before_a_mute` | `every_server::a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back` (`!pardon` lets them back on every server), `acting::a_kick_with_a_mute_removes_them_then_mutes_them_once_back` (the mute still waits) |
| `test_a_word_starting_with_a_hash_is_refused_and_said_so` | **Dropped:** a line starting with `#` was a note in the file. In a table a `#word` is a word, which catches only `#word` (`badtag` already catches `#badtag`); `!banword` may still say so (commands) |
| `test_taking_the_first_word_off_never_turns_a_line_into_a_note` | **Dropped:** as above |
| `test_a_pardon_names_a_list_as_banword_does_or_one_taken_off` | `rule_data::a_typed_rule_name_finds_its_rule_with_an_s_more_or_less` (`RuleSet::called`); a list taken off (retired, its strikes kept) still found by `!pardonplayer`: `lists::unbanword_takes_a_word_off_and_a_list_left_with_none_goes_but_keeps_its_strikes` |
| `test_a_pardon_word_that_isnt_a_list_is_refused_and_a_near_miss_asked_about` | `lists::strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave` (`slurz`: did you mean slurs?) |
| `test_a_moderators_strike_that_would_ban_goes_to_the_admins` | `ranks::a_moderators_strike_that_would_ban_goes_to_an_admin` |

## The other tests of the word list

| Python test | Rust test, or where it went |
|---|---|
| `discordbot/test_a_working_day.py::test_a_ladder_with_no_words_for_voice` | `ladder::a_ladder_with_no_words_for_voice`; no name a mistake, `rule_data::what_else_a_rule_cant_hold` |
| `players/test_kicks_with_a_time.py::test_a_kick_whose_reason_starts_with_never_is_a_kick_and_no_time_is_refused` | `times::never_in_a_reason_isnt_a_time`, `times::a_time_of_0_is_refused`; the kick sent: `ranks::a_moderators_kick_has_a_limit_never_is_a_reason_and_no_time_is_refused` |
| `window/test_files_screens.py::test_rules_are_written_in_their_five_parts_and_read_back` | **In part:** its ladders, `ladder::the_ladder_says_strikes_that_do_the_same_as_one`. Writing lines and editing the file: **dropped** |
| `window/test_files_screens.py::test_banned_names_are_added_and_taken_off_with_their_notes` | **Dropped:** names.txt |
| `window/test_files_screens.py::test_d_adds_vergils_rules_and_banned_names` | **Dropped:** window D; the GUI edits the tables |
| `window/test_files_screens.py::test_d_word_list_changes_and_refusals` | **Dropped:** as above (the refusals are `Problem`s now) |
| `window/test_files_screens.py::test_d_word_list_mutes_for_good_after_a_number_of_strikes` | **Dropped:** as above |
| `updates/test_hostfiles.py::test_a_word_list_from_before_gets_the_mutes_first_once_the_new_version_has_stayed` | **Dropped:** the update's rewrite of the file's layout. The exporter reads either layout |
| `updates/test_hostfiles.py::test_a_word_list_with_no_note_naming_its_parts_says_its_old_layout_first` | **Dropped:** as above |
| `updates/test_hostfiles.py::test_a_word_list_in_the_new_layout_is_left_as_it_is` | **Dropped:** as above |
| `updates/test_hostfiles.py::test_a_line_with_nothing_in_it_goes_on_kicking_after_the_update` | **Dropped:** as above (the exporter reads what the Python version reads, after its rewrite) |
| `updates/test_hostfiles.py::test_a_new_hosts_own_word_list_is_never_taken_for_one_from_before` | **Dropped:** as above |

## Rules the Python tests didn't hold

- **Golden, from the Python version itself:** `golden::the_matcher_finds_what_the_python_version_found` (500 random
  cases: hits, normalise, apart, plain_name) and `golden::every_word_list_line_climbs_the_ladder_the_python_version_climbed`
  (300 random valid lines: each strike's step, the ladder in words, strike n of N). `tests/golden/*.json` say which
  Python made them.
- **The conversion keeps every strike:** `ladder::converting_a_line_keeps_every_strikes_step` (Python's own `step_for`,
  as legacy.rs ports it, against the converted steps, for 1,100 strikes of 35 lines).
- **Text:** `disguises::pythons_own_character_tests_hold_where_rusts_differ`,
  `disguises::invisible_characters_and_accents_are_taken_out_wherever_they_are`,
  `names::a_plain_name_is_what_matching_reads_without_white_space`.
- **The matcher's order and edges:** `words::a_hit_says_which_rule_which_word_what_it_caught_and_where`,
  `words::the_first_listed_word_wins_where_two_could_start` (leftmost-first, as Python's alternation, also when the first
  word's start test fails), `words::a_word_left_out_as_a_number_or_an_exception_uses_up_its_text` (finditer goes on from
  a left-out match's end), `words::whole_words_in_every_script_that_spaces_its_words` (the gap below, now closed),
  `words::a_matcher_and_its_rules_can_be_shared_between_threads`.
- **Speed:** `speed::lines_made_to_be_slow_stay_fast` (eleven lines built to make a backtracking matcher work: the
  slowest takes under 10 ms unoptimised, against the half-second bound), `speed::a_long_list_compiles_quickly_and_a_long_word_still_compiles`.
- **Names:** `names::a_name_with_only_a_reporting_rules_word_is_asked_about_until_the_staff_allow_it`,
  `names::a_rule_that_doesnt_catch_names_leaves_them_alone` (`match_names`).
- **Rules as data:** `rule_data::what_else_a_rule_cant_hold`,
  `rule_data::steps_go_in_order_from_the_first_strike_and_nothing_comes_after_the_ban`,
  `rule_data::a_time_of_0_is_refused_the_server_may_read_it_as_no_end`, `rule_data::steps_read_and_write_as_word_rule_steps_rows`.
- **The ladder and strikes:** `strikes::only_live_strikes_on_the_rule_count_and_a_dry_runs_count_apart`,
  `strikes::a_line_that_caught_several_rules_is_struck_on_the_heaviest_next_step` (the first on a tie, as Python's `max`;
  a report only if every rule caught only reports).
- **Chat:** `chat::lines_further_apart_than_split_seconds_arent_joined`, `chat::lines_that_dont_finish_a_word_catch_nothing`,
  `chat::only_the_last_three_lines_are_kept`, `chat::a_long_line_before_a_split_word_doesnt_hide_it` (the bug below).
- **Times:** `times::a_time_is_digits_and_a_unit`, `times::a_time_is_said_in_its_largest_whole_unit_never_weeks`.

## What reads differently, on purpose

- **Times are seconds,** so a time is said in its largest whole unit, never weeks: "7d" is 7 days as before, but "24h"
  now reads "1 day" and "2w" "14 days" (Python said the unit typed).
- **"strike n of N" toward muted for good** comes for any rule whose last steps are all for good. Python said it only
  for the count form (`1d, 3d, 8`), not for `perm`, a difference the steps no longer keep.
- **"never" is never a time,** for `!mute` and `!ban` too, not only `!kick`: their reason keeps the word (for good was
  already what no time means for them). Only `perm`, `permanent` and `forever` are.
- **Times are ASCII digits:** Python's `\d` also took other scripts' digits ("٣m").
- **A split word is looked for however long the lines before it** (the bug below).
- **A mute for a time after a mute for good is refused** as a rule's steps (Python's "perm can only be the last mute").

## Python bugs and gaps found

| Where in Python | What | Held by |
|---|---|---|
| `players/automod/automod.py:198-201`, with `matcher.py:64` | The split-word check joins the earlier lines and the new one, and `find` cuts the joined text to 600 characters: after a long line (`"spam " * 150`, then `you are a bad`, then `word`) the new line is never looked at, so the split word isn't caught. Checked against the Python code. | `chat::a_long_line_before_a_split_word_doesnt_hide_it` (only the earlier lines' last 600 characters go before the new one) |
| `players/automod/matcher.py:99-103` | A word's edges are `[a-z]` and `[a-z0-9]`, Latin only. A listed word in another script is caught inside longer words of that script (`ж` in `дж`), and another script's digit doesn't make a listed number longer (`88` in `١88`). **Closed (D16, 1 December 2026):** whole words in every script that spaces its words; scripts written without spaces (Chinese, Japanese, Thai, Lao, Khmer, Myanmar) are still read inside the sentence. The golden test allows exactly the three cases this changes. | `words::whole_words_in_every_script_that_spaces_its_words` |

## For the exporter (`design/05-database.md`, E7)

The Python exporter reads `automod.txt` with the Python version's own `rules.parse_lenient`, which knows both layouts
(the kicks-first one up to 0.5.0, through `in_this_layout`, and the 0.2 one line by line) and gives the rules that read,
each named, and the lines left out. `tests/rules/legacy.rs` is the same conversion in Rust.

**Each rule that reads becomes a `word_rules` row,** in file order:

| Column | From |
|---|---|
| `id` | a new integer, in file order; stable from then on |
| `name` | `rule.name`: the line's name, lower case, or for an unnamed line `rule<n>`, its place counting every line that is a rule or didn't read (notes and blank lines don't count). That is exactly the key its strikes were kept under |
| `words` | `rule.words` as listed (stars kept), then `-` and each of `rule.allow`, one per line (`\n`) |
| `report_only` | `rule.reports` (mutes, kicks and ban all empty) |
| `match_names` | 1 ([automod] `check_names` stays a setting, read with `name_match`) |
| `position` | the line number |
| `retired` | NULL |

**Its steps** (none for a rule that only reports): for each `point` in `rule.changes()`, `step = rule.step_for(point)`;
a step equal to the one before is the same run; each run is one row with `step = point + 1` (the strike it starts at,
counted from 1). Each step lasts until the next row's `step`, and the last for good. Times are `seconds_of(text)`:

| Python's `Step` | `does` | `duration` | `kick` (see below) |
|---|---|---|---|
| `ban` | `ban` | NULL | NULL |
| `kick` (`duration` or None) | `kick` | its seconds, or NULL (the server's own kick) | NULL |
| `mute` with a time, no kick | `mute` | its seconds | NULL |
| `mute` for good (`perm`), no kick | `mute_for_good` | NULL | NULL |
| `mute` with `kick` (a timed kick first) | `kick_then_mute` | the mute's seconds, NULL for good | the kick's seconds |
| `mute` with `plain_kick` (the server's own kick first) | `kick_then_mute` | the mute's seconds, NULL for good | NULL |

A time of 0 never reaches a row: `step_for` already turns a mute of 0m into the kick and a kick of 0m into the server's
own (`_timed`), as the Python version sent them.

**A line that doesn't read** keeps its place in the count (as `rule<n>` did). Suggested: a `word_rules` row for it with
`retired` set, its words if its first part splits, no steps, named as Python would have named it, so strikes kept under
it keep a rule; the exporter's report names it, as the Python version did at every start.

**Old strikes** (`automod_strikes`) name their rule by `grp` (always equal to `rule`): the line's name, or `rule<n>`.
Each is matched to the exported rule of that name. A `grp` that names no rule now (a list taken off or renamed) gets a
retired `word_rules` row of that name, no words and no steps, so the strike keeps its history and `!pardonplayer <that
name>` still finds it. An unnamed line's strikes may already sit under the wrong `rule<n>` (a line added above it,
`rules.py:565`); the exporter can't tell, and matches them as the Python version would have.

**Banned names** (`names.txt`): each line that isn't blank or a `#` note is a `banned_names` row: `name` as written
(stripped), `folded` = `plain_name(name)` (Python's `automod.plain_name`, the same as `vergil::text::plain_name`), and
`by_name`, `time` and `note` from the `# banned <date> by <who>: <note>` line above it, if there is one. Of two with one
`folded`, the first.

**Names allowed** (`automod_names_allowed`): `folded` is its `plain` column; `rule` the id of the exported rule its
`rule` column names.

### A kick then a mute: two times

`word_rule_steps` keeps both: `duration` is the mute's (NULL: for good), `kick` the kick's own (NULL: the server's own
kick), on a `kick_then_mute` step only (`db`: `word_rule_steps::a_kick_then_mute_step_keeps_both_times_and_only_it_has_a_kick`).

## The second piece: acting

Players and the one tag (`tag`), finding players (`find`), ranks (`rank`), who acted (`who`), the ledger's words
(`action`), the echo tracker (`echo`), the commands' table (`command`), the ladder's three parts as typed
(`ladder_text`), Vergil's tables (`book`, the edge to the database) and the engine (`engine`: inputs in, effects out,
two clocks). The spec is the Python version's tests of `vergil.py`, `players/` and the 28 moved above:
`engine/tests/players/test_commands.py` (37), `test_every_server.py` (8), `test_interval_messages.py` (19),
`test_kicks_with_a_time.py` (22), `test_ledger_record.py` (1), `test_lifting_takes_the_givers_rank.py` (4),
`test_naming.py` (5), `test_novotes.py` (7), `test_outbox.py` (2), `test_probation.py` (6), `test_respawn.py` (4),
`test_votekicks.py` (9) and `test_relay.py` (11), with `core/test_commandsfile.py` (commands.toml). Rust tests are in
`tests/rules/` (`players`, `acting`, `every_server`, `ranks`, `lists`, `server_side`; `world.rs` is the database in
memory, consoles that answer and announce as Project Reclaimer's do, and the servers' voice keys), unit tests by module
in `src/`, and, through the real service against the stand-in, `e2e::vergil_acts_on_every_server_from_the_game_and_from_the_commands`
(`crates/huragok/tests/service.rs`). Every one also runs on Linux (WSL's Ubuntu 22.04).

The design changed what many of these tests were about: moderation is every server's (C2: the `across_servers = false`
half of each test is gone), the database is the truth (C1: commands.toml, names.txt, intervalmessages.txt and the shared
ban lists are rows), one mutes table (C4), and the relay is dropped (C6).

### test_commands.py

| Python test | Rust test, or where it went |
|---|---|
| `test_split_and_wrap` | `players::a_long_reply_goes_out_as_chat_lines_split_between_words` |
| `test_roles` | `ranks::one_rank_each_moved_a_step_at_a_time_up_to_the_one_below_yours` |
| `test_admin_list_from_rcon` | `ranks::an_admin_made_on_a_server_some_other_way_is_an_admin_everywhere` (each server's `admin` read as its console connects: `admins_listed`) |
| `test_finding_players` | `players::a_name_with_spaces_needs_no_quotes_and_its_longest_match_wins`, `players::players_with_one_name_are_told_apart_and_picked_by_number` |
| `test_registering` | **Dropped:** Python's command registration across parts; one table here, `ranks::every_command_has_one_name_and_novote_is_anyones_who_may_use_it` (one name each, never `!yes` or `!no`) |
| `test_routing_roles_cooldown_and_help` | `ranks::who_may_run_what_is_the_hosts_and_off_is_off_for_faculty_too`, `ranks::a_command_used_again_too_soon_is_dropped_but_admins_wait_for_nothing` |
| `test_a_reply_the_console_cant_deliver_is_dropped_not_raised` | By construction: a reply is a job of `tell`s; its refusal is answered and changes nothing (`Then::Nothing`) |
| `test_slow_replies_dont_switch_the_commands_off` | **Dropped:** no part is switched off for failures here; each server's outbox carries its own jobs (`service::outbox`) |
| `test_every_command_reaches_the_console_as_who_typed_it` | `every_server::a_ban_reaches_every_server_and_one_that_connects_later_or_lost_its_list_gets_it` (`by` Alice) |
| `test_an_action_whose_reply_times_out_is_recorded_once_and_not_sent_again` | `every_server::a_refused_command_unmarks_its_echo_and_one_with_no_answer_keeps_it`, `every_server::an_action_is_on_the_ledger_before_any_server_answers` |
| `test_admins_cant_ban_faculty_or_admins_by_player_id` | `ranks::nobody_acts_on_their_own_rank_or_above_named_by_name_number_or_id` |
| `test_a_name_start_never_lands_on_someone_else` | `players::a_name_start_never_lands_on_someone_else_but_lifting_takes_one`, `players::a_name_with_spaces_needs_no_quotes_and_its_longest_match_wins` (the typo guard) |
| `test_a_name_that_only_looks_like_it_is_asked_about_never_acted_on` | `players::a_name_that_only_looks_like_it_is_asked_about_never_acted_on` |
| `test_players_with_one_name_are_told_apart_and_picked_by_number` | `players::players_with_one_name_are_told_apart_and_picked_by_number`, `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes` |
| `test_bans_and_kicks_are_lists_to_lift_from_by_number` | `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart` |
| `test_said_shows_what_a_player_typed_even_after_they_left` | `players::said_shows_what_a_player_typed_even_after_they_left` |
| `test_kicks_and_bans_reach_every_server` | `every_server::a_ban_reaches_every_server_and_one_that_connects_later_or_lost_its_list_gets_it`, `every_server::a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back` |
| `test_whois_is_a_rap_sheet_of_everything_however_it_was_given` | `players::whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are` |
| `test_huragoks_own_bans_are_on_every_servers_list` | `every_server::a_ban_reaches_every_server_and_one_that_connects_later_or_lost_its_list_gets_it`, `every_server::every_server_is_looked_at_again_every_ten_minutes`, `ranks::an_admin_made_on_a_server_some_other_way_is_an_admin_everywhere`. `!banall` **dropped**: every ban a server's own list holds is taken in by itself (C1) |
| `test_two_frozen_servers_hold_up_neither_a_ban_nor_the_commands` | By construction (an outbox per server, `service::outbox`); `service`'s `outbox::tests::one_job_of_a_key_waits_at_a_time_and_past_two_hundred_the_oldest_goes` |
| `test_a_frozen_servers_late_echo_neither_bans_again_nor_undoes_an_unban` | `every_server::a_frozen_servers_late_echo_neither_bans_again_nor_undoes_an_unban` |
| `test_banall_holds_to_the_ranks_and_a_name_ending_rcon_isnt_the_console` | `every_server::an_admins_ban_of_a_fellow_admin_stays_on_its_server_and_a_name_ending_rcon_isnt_the_console` (`!banall` dropped, above) |
| `test_a_pardon_an_admin_and_an_unmute_are_every_servers_or_this_ones` | `every_server::a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back`, `ranks::an_admin_made_on_a_server_some_other_way_is_an_admin_everywhere`, `every_server::a_mute_given_on_the_server_is_kept_and_an_unmute_anywhere_ends_it`. "Or this one's": **dropped** (C2) |
| `test_the_hosts_calls_on_ranks_roles_unbans_and_old_bans` | `ranks::nobody_acts_on_their_own_rank_or_above_named_by_name_number_or_id`, `every_server::an_unban_lifts_it_everywhere_and_a_server_away_meanwhile_takes_it_off_as_it_connects`. The old shared lists' import: **dropped** (C1) |
| `test_whois_says_where_someone_is_banned_now` | `players::whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are` ("Now: banned by …": Huragok's list, which every server's holds) |
| `test_someone_on_another_server_is_said_to_be_there` | `players::whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are` ("is on Bravo, not this server.") |
| `test_names_with_spaces_need_no_quotes` | `players::a_name_with_spaces_needs_no_quotes_and_its_longest_match_wins` |
| `test_one_role_each_moved_a_step_at_a_time` | `ranks::one_rank_each_moved_a_step_at_a_time_up_to_the_one_below_yours` |
| `test_a_ban_takes_every_role_away` | `ranks::nobody_acts_on_their_own_rank_or_above_named_by_name_number_or_id`, `every_server::an_admins_ban_of_a_fellow_admin_stays_on_its_server_and_a_name_ending_rcon_isnt_the_console` |
| `test_seen_players_by_any_name_in_any_case_and_by_a_long_enough_id_start` | `players::someone_who_left_is_found_by_any_name_and_id_start_and_reached_as_far_as_the_command_goes` |
| `test_admins_switch_each_voice_channel_in_this_servers_own_block` | `server_side::a_voice_toggle_writes_the_servers_block_and_is_put_back_through_huragoks_restart`; the file: `service`'s `voice::tests::only_the_servers_own_block_is_written_and_the_rest_of_the_file_stays_as_written` |
| `test_a_hosts_own_key_stays_and_a_toggled_one_follows_defaults_again` | The same two tests (a key only a toggle wrote comes out again; the host's own stays) |
| `test_a_channel_toggle_with_a_time_switches_back_once_its_up` | `server_side::a_voice_toggle_writes_the_servers_block_and_is_put_back_through_huragoks_restart` |
| `test_togglevoice_turns_voice_off_for_ten_minutes_or_back_on` | `server_side::togglevoice_is_ten_minutes_off_and_typed_again_back_on_and_a_setting_changed_since_is_left_alone` |
| `test_a_voice_toggle_says_what_else_keeps_players_quiet` | **Not yet a test of its own:** the notes are `commands.rs`'s `toggle` (voice off altogether; V, B and N all off; `auto_reload` off) |
| `test_an_admin_restarts_the_server_with_the_usual_countdown` | `server_side::restartserver_asks_the_superintendent_with_its_countdown_or_after_the_game` (the countdown itself is the Superintendent's) |
| `test_a_bare_number_that_is_also_a_players_name_is_asked_about` | `players::a_bare_number_that_is_also_a_name_is_asked_about` |

### test_every_server.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_rank_on_one_server_is_a_rank_on_every_server` | By construction (one `ranks` table); `ranks::an_admin_made_on_a_server_some_other_way_is_an_admin_everywhere` |
| `test_a_ban_on_one_servers_own_list_becomes_every_servers` | `every_server::a_ban_on_a_servers_own_list_from_while_huragok_was_down_is_taken_in_at_its_look`, `every_server::a_ban_a_servers_own_admin_gives_is_taken_in_and_reaches_every_server` |
| `test_an_unban_lifts_every_ban_on_every_server` | `every_server::an_unban_lifts_it_everywhere_and_a_server_away_meanwhile_takes_it_off_as_it_connects` |
| `test_a_staff_strike_is_never_a_servers_vergil_setting` | `acting::a_staff_strike_is_never_a_servers_vergil_setting` |
| `test_lifting_a_timed_kick_takes_its_givers_rank` | **Changed by design (D26, decided 2 December 2026):** whoever may lift lifts, whoever gave it, never their own: `ranks::whoever_may_lift_lifts_whoever_gave_it_but_never_their_own` |
| `test_a_kick_with_a_time_says_every_server_to_them_and_the_staff` | `every_server::a_timed_kick_is_the_servers_timed_ban_on_every_server_and_letting_back_never_lifts_a_ban` |
| `test_kick_and_mute_someone_on_another_server_or_none` | `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes` (muted where they are), `ranks::a_moderators_kick_has_a_limit_never_is_a_reason_and_no_time_is_refused` (kicked by ID while on none) |
| `test_the_update_turns_moderation_every_servers_once` | **Dropped:** there's no switch (C2) |

### test_kicks_with_a_time.py

| Python test | Rust test, or where it went |
|---|---|
| `test_what_its_called`, `test_whois_calls_it_a_kick` | `players::whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are` (`action::shown_kind`) |
| `test_what_the_player_reads`, `test_a_kick_with_a_time_is_the_servers_timed_ban_with_the_reason_saying_so` | `every_server::a_timed_kick_is_the_servers_timed_ban_on_every_server_and_letting_back_never_lifts_a_ban` |
| `test_kicks_lists_it_and_pardon_lifts_it_at_a_pardons_rank` | `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart`, `ranks::whoever_may_lift_lifts_whoever_gave_it_but_never_their_own` |
| `test_pardon_doesnt_lift_a_ban` | `every_server::a_timed_kick_is_the_servers_timed_ban_on_every_server_and_letting_back_never_lifts_a_ban`, `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart` |
| `test_a_kick_with_a_time_that_has_run_out_isnt_lifted` | `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart` (Huragok's list keeps only what's in force) |
| `test_a_kick_with_a_time_leaves_their_role` | `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart` |
| `test_a_kick_for_good_is_a_ban_and_takes_a_bans_rank` | `ranks::a_moderators_kick_has_a_limit_never_is_a_reason_and_no_time_is_refused` |
| `test_a_moderators_kick_has_a_limit`, `test_faculty_have_no_limit` | `ranks::a_moderators_kick_has_a_limit_never_is_a_reason_and_no_time_is_refused` |
| `test_the_limit_is_a_setting`, `test_a_limit_it_cant_read_is_still_a_limit` | `engine::settings::tests::a_moderators_kick_limit_is_a_setting_and_one_that_doesnt_read_is_still_a_limit` |
| `test_a_kick_without_a_time_is_the_servers_own` | `every_server::a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back` |
| `test_an_unban_passed_on_from_another_server_isnt_a_new_action` | `every_server::a_ban_reaches_every_server_and_one_that_connects_later_or_lost_its_list_gets_it` (one row whatever its echoes), `every_server::a_frozen_servers_late_echo_neither_bans_again_nor_undoes_an_unban` |
| `test_an_unban_only_the_server_saw_has_their_name`, `test_an_unban_by_id_knows_who_it_was` | `every_server::a_ban_a_servers_own_admin_gives_is_taken_in_and_reaches_every_server` (its unban on the ledger, by the player it names) |
| `test_what_isnt_a_decision_is_known_by_its_evidence` | By design: a mute put back and a kick passed on aren't on the ledger at all (C4: no "still muted" rows): `acting::mutes_last_through_a_rejoin_and_a_restart_of_the_server` |
| `test_the_pardon_after_a_passed_on_kick_doesnt_lift_the_kick` | `every_server::a_kick_follows_them_to_every_server_as_they_join_and_is_let_straight_back` (Huragok's own pardon is an echo, never a let-back) |
| `test_a_moderators_pardon_of_a_kick_never_lifts_an_admins_ban_beneath_it` | `every_server::a_timed_kick_is_the_servers_timed_ban_on_every_server_and_letting_back_never_lifts_a_ban`, `ranks::whoever_may_lift_lifts_whoever_gave_it_but_never_their_own` |
| `test_an_unban_passed_on_leaves_the_other_servers_own_ban` | **In part:** a ban on Huragok's list is never lifted by letting someone back from a kick (above). A server's own `/ban` kept on its server (an admin's of a fellow admin) isn't on Huragok's list, and the server's `unban` lifts every ban on a player ID: a let-back sent there could lift it. Noted in "Gaps" |
| `test_a_kick_whose_reason_starts_with_never_is_a_kick_and_no_time_is_refused` | In the first piece's table above |

### test_ledger_record.py, test_lifting_takes_the_givers_rank.py, test_naming.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_ban_sent_as_its_handler_runs_out_of_time_is_still_recorded` | `every_server::an_action_is_on_the_ledger_before_any_server_answers` (recorded as it's decided; the answer fills in `ok` and `reply`) |
| `test_an_admins_mute_takes_an_admin_to_lift`, `test_an_admins_kick_takes_an_admin_to_pardon` | **Changed by design (D26):** `ranks::whoever_may_lift_lifts_whoever_gave_it_but_never_their_own` |
| `test_an_admins_novote_takes_an_admin_to_give_back_or_change` | **Changed by design (D26):** `ranks::every_command_has_one_name_and_novote_is_anyones_who_may_use_it` |
| `test_the_kicks_list_outlasts_a_restart` | `every_server::bans_and_kicks_are_lists_to_lift_from_by_number_and_outlast_a_restart` |
| `test_names_finds_the_server_and_the_name_now` | `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes`, `server_side::the_local_connection_lists_players_and_bans_kicks_mutes_and_clears_strikes_as_the_host` (`Name 1a2b3c4d (#4) [Alpha]`) |
| `test_a_server_whose_console_is_down_counts_last` | By construction: only servers whose console is up are read for who's on (`Vergil::on`, `roster`) |
| `test_at_numbers_stick` | `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes` |
| `test_how_a_player_was_picked_is_kept_for_the_ledger` | `actions.picked_as`, written by `act`; `players::whois_is_a_record_of_everything_however_it_was_given_and_says_where_they_are` (nothing typed: none kept) |
| `test_could_be_is_one_player_a_line` | `players::at_numbers_stick_to_whoever_they_were_given_to_ten_minutes` |

### test_novotes.py, test_votekicks.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_player_whose_votes_are_away_has_each_vote_cancelled_until_given_back` | `server_side::a_player_whose_votes_are_away_has_each_vote_cancelled_until_given_back` |
| `test_no_time_is_until_given_back_and_a_new_time_replaces_the_old` | `book.no_vote` (a new row lifts the old); `server_side::a_player_whose_votes_are_away_…` |
| `test_nobody_takes_the_votes_of_their_own_role_or_above_and_bad_times_are_refused` | `ranks::every_command_has_one_name_and_novote_is_anyones_who_may_use_it` |
| `test_someone_who_left_has_it_when_they_rejoin_and_a_shared_name_keeps_their_vote` | By player ID (`no_votes.player`); a shared name: `server_side::a_player_whose_votes_are_away_has_each_vote_cancelled_until_given_back` |
| `test_a_dry_run_only_says_what_it_would_cancel` | `voted` (all of Huragok in dry run logs what it would cancel). **Not yet a test of its own** |
| `test_with_across_servers_off_it_is_the_servers_it_was_given_on` | **Dropped** (C2) |
| `test_a_vote_called_under_someone_elses_name_is_still_theirs` | `server_side::a_player_whose_votes_are_away_has_each_vote_cancelled_until_given_back` ("Bravo (BBB)") |
| `test_member_is_a_role_between_everyone_and_moderator` | By construction (`Rank`'s order); `ranks::one_rank_each_moved_a_step_at_a_time_up_to_the_one_below_yours` |
| `test_check_points_out_a_commands_file_from_before_members`, `test_a_commands_file_gone_for_a_moment_takes_nobody_off_the_list` | **Dropped:** no commands.toml (ranks are rows) |
| `test_the_refusal_line_in_server_log` | `serverlog`'s `lines_09::…` (`LogEvent::VoteRefused`), handed to Vergil by the unit (`ForVergil::VoteRefused`) |
| `test_everyone_listed_is_made_vote_kick_immune_and_taken_off_when_unlisted` | `ranks::everyone_ranked_is_vote_kick_immune_and_only_vergils_own_entries_come_off` (on a server without roles; where there are roles they replace the list, D22: `roles::faculty_are_admins_on_every_server_roles_replace_the_immune_list_and_a_program_without_roles_is_said`) |
| `test_a_refused_vote_is_explained_to_whoever_called_it`, `test_on_a_program_without_the_list_a_vote_on_them_is_cancelled` | `server_side::on_a_program_without_the_immune_list_a_vote_to_kick_a_ranked_player_is_cancelled` |
| `test_dry_run_says_what_it_would_do`, `test_what_goes_wrong_is_logged` | **Not yet tests of their own** (the immune sync's changes are logged; a refused `immune add` isn't said yet) |

### test_probation.py, test_respawn.py, test_outbox.py

| Python test | Rust test, or where it went |
|---|---|
| `test_a_request_waits_for_a_moderator_and_happens_as_theirs` | `ranks::a_probationary_moderators_request_waits_and_happens_as_the_confirmers` |
| `test_no_lapsing_a_player_who_left_is_dealt_with_as_they_come_back` | No lapsing by construction (requests wait until decided); a mute confirmed for someone away waits for them (`acting::a_strike_while_away_mutes_them_…`). **Not yet a test of its own** |
| `test_the_probationary_moderator_hears_how_it_went_when_they_come_back` | `ranks::five_requests_wait_at_most_a_denial_is_told_at_the_next_join_and_a_demotion_drops_them` |
| `test_the_rank_guards_and_a_promotion_by_request` | `ranks::a_probationary_moderators_request_waits_and_happens_as_the_confirmers` (the guards); a promotion by request: **not yet a test of its own** (`!promote` is an acting command, so it's a request) |
| `test_a_request_number_int_cant_read_is_told_not_a_crash` | `ranks::every_command_has_one_name_and_novote_is_anyones_who_may_use_it` |
| `test_five_requests_wait_at_most_and_a_demotion_drops_them` | `ranks::five_requests_wait_at_most_a_denial_is_told_at_the_next_join_and_a_demotion_drops_them` |
| `test_a_player_respawns_themselves_by_a_move_away_and_back`, `test_the_team_they_go_back_to_is_the_one_the_server_has_now` | `server_side::respawn_moves_a_player_away_and_back_during_a_round_of_a_team_game` |
| `test_an_admin_respawns_someone_else_but_not_their_own_rank`, `test_what_the_server_refuses_and_when_theres_no_round_or_no_teams` | `server_side::respawn_moves_a_player_away_and_back_during_a_round_of_a_team_game` (another's, no round). The two moves go as one job, in order; the Python version waited for each move's `control` answer. **Never tried with players** (C7: kept until Project Reclaimer offers better) |
| `test_a_slow_server_holds_up_only_its_own_queue` | By construction: one outbox task per server (`service::outbox`) |
| `test_a_server_not_connected_is_skipped_a_job_that_runs_too_long_given_up_and_one_key_waits_once` | `service`'s `outbox::tests::one_job_of_a_key_waits_at_a_time_and_past_two_hundred_the_oldest_goes`; not connected: answered as never sent (`Answer::NotSent`); a job past 60 s given up (`outbox::JOB_LIMIT`) |

### test_interval_messages.py

| Python test | Rust test, or where it went |
|---|---|
| `test_messages_with_the_same_time_take_turns`, `test_one_due_while_nobody_is_on_or_the_server_is_down_waits_for_its_next_time`, `test_a_servers_clocks_start_when_it_is_first_seen_up`, `test_each_server_says_the_ones_for_every_server_and_its_own`, `test_huragok_says_them_on_a_running_server` | `server_side::interval_messages_take_turns_wait_for_players_and_go_once_a_minute_at_most` (C8: one table, a server's own or every server's) |
| `test_edits_apply_and_a_message_that_was_there_keeps_its_time` | By construction: the table is read each second and each interval keeps its own clock. **Not yet a test of its own** |
| `test_a_long_message_goes_out_as_lines_and_a_server_not_answering_waits` | `say` wraps at 120 (`players::a_long_reply_goes_out_as_chat_lines_split_between_words`); a server not answering holds up only its own outbox |
| The file's own: `test_a_line_is_how_often_then_the_message`, `test_a_line_that_cant_be_read_is_left_out_and_named`, `test_the_files_as_huragok_writes_them_have_notes_and_no_messages`, `test_reading_a_file_as_windows_editors_save_it`, `test_messages_are_added_and_taken_off`, `test_a_server_whose_folder_is_huragoks_has_no_file_of_its_own`, `test_a_file_that_cant_be_read_keeps_what_it_had`, `test_a_host_from_before_gets_the_files_once_and_keeps_its_own`, `test_check_lists_the_messages_and_the_lines_left_out`, `test_init_writes_the_one_for_every_server`, `test_d_adds_and_takes_off_interval_messages`, `test_d_and_o_show_a_file_with_lines_left_out` | **Dropped:** the files (C8: a table; the exporter reads them; the GUI edits the rows). Once a minute at most is the table's own check (`every >= 60`: `db`'s `tests::the_schema_checks_what_it_can`) |

### test_relay.py and core/test_commandsfile.py

Every `test_relay.py` test (11: queries, lines that never go through, moderators and faculty commands, ranks through the
relay, blank or oversized commands, `[off]`, addresses and devices hidden, WebSocket args) is **dropped** with the relay
(C6). `core/test_commandsfile.py` tests commands.toml (reading, reloading by content hash, an empty file mid-save keeping
the old ranks, unknown commands skipped): **dropped** with the file (D13). Ranks and who may run what are rows
(`ranks`, `command_ranks`); an unknown `command_ranks` row is left alone (`Book::command_ranks` reads only ranks it
knows).

### The stats in game: test_standings.py, test_seasons_and_sides.py (`servers/stats.py`)

`!stats`, `!season`, `!newseason` and `!endseason` (`src/engine/stats.rs`) over `crates/stats`' queries, as the Python
version's stats part had them; their tests are in `tests/rules/stats_in_game.rs`. The queries themselves (the card, the
line, Red against Blue, the seasons) are `crates/stats`' and its PORTED.md's. A season begun or ended is a `stats.season`
line in the log, as the service writes one whose time ran out (the Python version's `stats.season` event).

| Python test | Rust test, or where it went |
|---|---|
| `tests/discordbot/test_standings.py::test_stats_in_game` | `stats_in_game::stats_in_game_are_a_players_record_from_every_game_reported` (and someone seen, gone, by their name; the start of a name on) |
| `tests/discordbot/test_seasons_and_sides.py::test_faculty_start_a_season_and_it_runs_until_ended` | `stats_in_game::faculty_start_a_season_and_it_runs_until_ended` (a player refused, no season, begun with no end, a game before it not counted and one in it counted, `!season` Red 1 Blue 0, ended, both said in the log) |
| `tests/discordbot/test_seasons_and_sides.py::test_a_season_given_a_length_ends_by_itself` | `stats_in_game::a_season_given_a_length_ends_by_itself_at_its_time` (`!newseason Spring 30d`, "for 30 days", its end 30 days on); its end at its time is `crates/stats`' `seasons::a_timed_season_ends_at_its_time`, looked at once a minute by the service |
| `tests/discordbot/test_seasons_and_sides.py::test_a_side_can_be_kept_for_the_season_and_cleared_at_its_end` | Sides are the Discord bot's (later); `!newseason` and `!endseason` as it types them: `stats_in_game::faculty_start_a_season_and_it_runs_until_ended` |
| `tests/discordbot/test_slash.py::test_a_command_has_the_options_it_takes` (season, newseason and endseason have no server to pick) | The bot's (later); in game, one season for every server: `stats_in_game::the_seasons_are_one_for_every_server` |
| `tests/servers/test_tempdiscord.py::test_stats_and_game_lines_become_events`, `::test_records_events_and_players_without_anything_private` (`!stats Bravo` kept as a command's word alone) | **Dropped** with temp-discord (E3) |
| `tests/updates/test_hostfiles.py` (`NEW_COMMANDS`: stats, season, newseason, endseason in commands.toml) | **Dropped** with the file (D13): a command's rank is a `command_ranks` row |

More than the Python tests held:
- `stats_in_game::a_player_with_no_game_reported_is_told_when_one_counts`.
- `stats_in_game::a_new_season_ends_the_one_running_and_its_length_is_said_as_typed` ("Season 1 is over. Season 2 (…)
  has begun, for 2 weeks."; a name of 40 characters at most; one with no name of its own named once, 5.10).
- `stats_in_game::a_season_of_no_time_is_refused_and_none_begins` (`0d`, and a time too long to keep).
- `stats_in_game::a_past_season_by_its_number_and_between_seasons_the_one_just_ended_says_its_over` (`!season #1`,
  `!season 9`, a number of 7 digits read as none, 7.7).
- `engine::stats::tests::a_seasons_length_is_said_as_it_was_typed` (`2w` is "2 weeks", as the Python version said it;
  Vergil's own `describe_time` says days).

### Rules the Python tests didn't hold

- **Echoes kept through Huragok's restart (X6, X12):** `every_server::the_echo_tracker_outlives_huragoks_restart` (the
  Python version's tracker was in memory: `across.py:57`).
- **A ban list as 0.10.12 gives it** (no groups, no `banned_at`, found on the real server, 1 December 2026):
  `every_server::a_ban_list_as_0_10_12_gives_it_with_no_times_or_groups_is_still_read_right`.
- **An admin unmade on a server's own list keeps no rank:** `ranks::an_admin_unmade_on_a_servers_own_list_keeps_no_rank_never_a_moderator_by_surprise`.
- **A join with no name (0.10)** recorded once its name comes, asked for every 5 s for a minute:
  `players::a_join_with_no_name_010_is_recorded_once_its_name_comes`.
- **A rule that only reports** opens one ticket (Discord posts it later) and does nothing in game:
  `acting::a_rule_that_only_reports_opens_a_ticket_and_does_nothing_in_game`.
- **The settings** read as the exporter writes them: `engine::settings::tests::each_key_reads_its_table_and_name_and_a_servers_own_mode_is_its_own`.
- **The three parts as typed:** `ladder_text::tests::the_three_parts_read_as_the_python_version_read_them`.
- **Each command names its echo:** `engine::tests::a_moderation_command_names_its_echo_and_others_have_none`.
- **The whole service, end to end:** `e2e::vergil_acts_on_every_server_from_the_game_and_from_the_commands` (a strike from
  chat, its echo matched, `huragok players`, `strikes`, `ban` on both servers, `unban`).

### What reads differently, on purpose

- **No `across_servers`:** every kick, ban, unban, mute, unmute and let-back someone gives is every server's (C2).
- **No "still muted" rows on the ledger:** a mute put back is a command and a log line, not a decision (C4).
- **A plain kick follows them for 10 minutes** (or the seconds the server's announcement gives), on Huragok's list
  (`standing` kind `kick`), where the Python version kept recent kicks in memory for two hours.
- **An admin unmade on a server's own list keeps no rank;** `!admin remove` (faculty's) still makes them a moderator.
- **A host's own line that doesn't read** is refused as the settings are read, and the default used; a placeholder it
  doesn't fill reads as nothing (the Python version fell back at run time).
- **Dropped commands** (B3, anything that changes what plays, and the console pass-throughs): `!map`, `!mode`, `!load`,
  `!nextmap`, `!endgame`, `!endround`, `!shuffle`, `!team`, `!teamcount`, `!startvote`, `!maxping`, `!servername`,
  `!reload`; and `!banall` (every ban on a server's own list is taken in by itself).
- **Kept pass-throughs** (decided 1 December 2026: in regular use): `!say`, `!passvote` and
  `!cancelvote`, sent as whoever typed them, the console's answer told back:
  `server_side::say_passvote_and_cancelvote_go_to_the_console_as_whoever_typed_them_and_its_answer_comes_back`.

### Python bugs and gaps found (the second piece)

| Where in Python | What | Held by |
|---|---|---|
| `players/commands/across.py:549-552` | An address is linked to a player's ban only by `group`, and Project Reclaimer 0.10.12's console `bans` reply has no `group` (checked on the real server, 1 December 2026): the address of every ban with one is taken onto Huragok's list as a ban of its own (`_take_on`, `:568`) and put on every other server; an unban of the player then leaves the address banned there, put back at each 10-minute look | `every_server::a_ban_list_as_0_10_12_gives_it_with_no_times_or_groups_is_still_read_right` (an address with the player's name, giver and reason goes with their ban) |
| `players/commands/across.py:560-567` | "Lifted while this server was away" is judged by `banned_at`, which 0.10.12's `bans` reply doesn't have: a ban lifted on every server while one was down is never taken off it | The same test (known again as the same ban: its giver and reason; another's, given since, is left alone) |
| `servers/stats.py:571-573` | Between seasons `!season` shows the season just ended (decided 3 November 2026), but says it as one running: "Season 1 (Winter), 5 days old: Red 1, Blue 0", its age counted to now, nothing saying it's over | `stats_in_game::a_past_season_by_its_number_and_between_seasons_the_one_just_ended_says_its_over` ("over after 3 days") |
| `servers/stats.py:601-606` | `!newseason Winter 0d` is taken (`TIME` matches a 0): a season begins that has already ended, and the next minute's look ends it | `stats_in_game::a_season_of_no_time_is_refused_and_none_begins` (Vergil's own rule: a time of 0 is refused) |

### Gaps, for later

- A server's own `/ban` that stays on its server (an admin's of a fellow admin) isn't on Huragok's list; a let-back from a
  timed kick sends `unban`, which on that server lifts every ban on the player ID.
- The voice toggle's notes, the immune list's refusals said, a request's promotion, a novote's dry run: no test of their
  own yet (above).
- Tickets are rows only (`vergil-heard`, `vergil-name-asked`); Discord posts them.
