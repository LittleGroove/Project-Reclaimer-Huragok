# warnings: what came over from the Python version

The Python version's catalogue is `engine/huragok/templates/warnings.toml` (51 rules), its book
`core/serverwarnings.py`, and its checkers `core/serverfolders.py`, `core/serverenv.py`, `content/gamefiles.py`,
`content/filehealth.py`, `content/playswatch.py`, `content/workshopmods.py`, `superintendent.py`, `servers/stats.py`,
`updates/program.py` and `updates/workshop.py`. Here: `src/catalogue.rs` (the rules as data), `src/checks.rs` (the
decisions), `src/skips.rs`, `src/book.rs`; the service runs them (`crates/service/src/unit.rs`, `fleet.rs`,
`folders.rs`, `firewall.rs`). Rust test names are in `tests/rules/` unless a crate is named.

## The rules

**Ported and raised (18).** Each with its source in the service:

| Rule | Source | Shows |
|---|---|---|
| `no-console` | its folder, as found and whenever it changes | window, check |
| `environment` (a variable's value that may be a secret is never shown, X4) | its folder | window, check |
| `game-files-missing` (Halo 3's own files only; see below) | its folder | window, check, Discord |
| `content-folder-missing` | its folder | window, check |
| `ban-list-missing` | its folder | window, check |
| `steamcmd-missing` (the server program's own `[workshop] steamcmd`: read, never managed) | its folder | window, check |
| `reach-variants-missing` | its folder | window, check |
| `crash-loop` | supervision.json, every 5 s | window, Discord |
| `stats-relay-off` | Huragok's setting, as it starts | window, check |
| `checked-up-to`, folded into `readers-behind` (decided 2 December 2026: one line on a Reclaimer release day): the warning checks are one more reader (`warnings::READER`, verified on every version a rule was checked on), named in the readers' line and on the row | its version, as its console or status.json says it | window, check |
| `plays-reload-refused` | its console's `control` answer to a reload; cleared by one that goes through, the console's "reloaded", or the program's start | window, check, Discord |
| `plays-game-skipped`, `plays-game-unplayable`, `plays-nothing-playable`, `plays-game-passed-over` | its console and server.log | window, Discord |
| `plays-game-retried`, `plays-game-load-failed`, `plays-console-game-failed` | its console and server.log | window |

**Ported as decisions, waiting on the updater (3):** `release-pinned`, `release-overdue`, `release-old-file`
(`checks::releases`). B4 keeps following releases, but Rust's updater isn't built: it passes what it knows (the newest
release, when it was first seen behind, a failed update's words, the old program file) and syncs what this finds, with
`up` only for a server it can restart (the Python version's `test_a_server_huragok_cant_restart_gets_no_busy_warning`).

**New (2), for servers that run with nobody signed in (D18):**
- `program-missing`: its program isn't in its folder, so it can't start (it was only a mistake on its row). Discord
  too: the host must act, and may not be at the computer.
- `firewall-blocked`: the firewall is on and no rule lets players in to its program (Windows: no enabled inbound allow
  rule; macOS: the application firewall blocks it). Windows asks whoever is signed in the first time a new program
  listens (Huragok starts there at login, decided 24 December 2026); a Mac started at boot asks nobody. **Never for a
  server listening on this computer only** (`bind_address` a loopback address: `checks::listens_here_only`), which no
  one from another computer can join (found 24 December 2026 on two 127.0.0.1 test servers:
  `checks::a_server_listening_on_this_computer_only_is_never_warned_about_the_firewall`, `service`'s
  `warnings_raised::a_server_listening_on_this_computer_only_is_never_warned_about_the_firewall_nor_alerted`). Looked at
  off the loop (`service::firewall`), as each program is found and hourly; read only, never written (B3). Linux:
  nothing said (ufw needs root to read). Discord too.

**New (1), for roles (D22):**
- `roles-missing`: its program answered `role` with "Unknown command" (before 0.10.10), where every server is meant to
  run 0.10.12 or later: it needs updating. Vergil keeps Huragok's ranks on its admin and immune lists (faculty on its
  admin list) and tells the service what `role list` showed (`vergil::Effect::Roles`), which raises or clears it. Window
  and check (`checks::a_program_without_roles_needs_updating`; end to end in `huragok`'s
  `service::the_exported_ranks_become_each_servers_roles_and_huragoks_blocks_are_written_into_its_file`).

**Later, with the updater (6):** `mod-update-waiting`, `mod-update-held`, `mod-update-held-shared`,
`mod-update-external`, `mod-update-stuck`, `mod-update-group`. They're B4's "restart a server whose Workshop mod update
is held", which waits on the updater, and they need the held update's own state (`updates/workshop.py`). Their words
are in the Python catalogue to bring over then; `[workshop_updates]` isn't a Rust setting yet.

**Dropped (24), each with why:**

| Rules | Why |
|---|---|
| `plays-refused`, `plays-refused-unused`, `plays-not-checked`, `plays-workshop-names`, `plays-file-left-out` | They come from Huragok running the program's own `dedicated check` on each server by itself (`filehealth.py`, `playswatch.py`), which went with the "what it plays" tools (B3; 02's ~4,000 lines). What a server refuses still shows: as it reloads (`plays-reload-refused`), and as it fails to start (the start-failed alert, in the program's words). `huragok dedicated` can run the check by hand when that's kept |
| `plays-too-many-mod-maps`, `plays-map-id-clash`, `plays-layout-other-version`, `plays-layout-objects`, `plays-options-own-rules`, `plays-label-refused`, `plays-image`, `plays-same-name`, `plays-mode-note` | Huragok's own reading of playlists, maps, layouts and game modes (`games/`, `content/`): the "what it plays" readers, dropped with B3. The program's own lines while it plays (`serverlog`'s `ModProblem`) still reach its console |
| `ban-list-shared` | C2: every ban and rank is every server's already, so sharing the file changes nothing the host must know |
| `used-to-set` | The Python version's own history (what it wrote into servers' files before 0.7.0): Rust never wrote them, and 0.7.0 said it once already |
| `release-image` | Docker (B6) |
| `mod-update-downloading`, `mod-update-players` | They come from Huragok looking at Steam for new versions (B5: no Workshop management; the program updates its own mods) |
| `mod-download-kept`, `mod-leftover`, `mod-hand-copy`, `mod-unlisted`, `mod-steam-folder` | Huragok reading the program's Workshop copies and the PC's Steam folder (`workshopmods.py`, B5/Q15) |
| `steamcmd-missing`'s and the others' fixes naming `repair`, `I`, `G`, `D`, `U` | Not rules: those keys and commands are gone (B5, A6), so each fix says what to do by hand |

**Changed by design:**
- `game-files-missing` looks only for Halo 3's own files (`halo3/halo3.dll`, `halo3/maps/shared.map`), which every
  server needs; what else a server needs comes from what it plays (its playlists' maps), which Rust doesn't read. It
  never holds a start (the Python version waited for the files, which `I` would get): the program says why it can't
  start, and a stand-in or a folder laid out some other way is never kept down on a guess.
- A dismissal holds until what it's about changes **or the warning clears**: the Python version kept a dismissal of a
  warning about no file for good (below).
- What's about a fact is dismissed until the fact changes: `environment` until the variables change,
  `readers-behind` (with the warning checks in it) until the next version, `firewall-blocked` and `program-missing` until it's another program.
- Kept in the database (schema 2's `warnings`), so a restart of Huragok never raises one again (X6), and what a
  server's log said stays shown through it until it lapses.

## Each Python test

| Python test | Rust |
|---|---|
| `core/test_serverwarnings.py::test_the_shipped_rules_load_and_every_one_was_checked` | `catalogue::every_rule_is_whole_named_once_and_was_checked_on_a_version` |
| `…::test_a_rule_that_cant_be_used_is_refused_with_why` | Changed by design: the rules are Rust data, so one without an id, kind or words doesn't compile, and two with one id fail `catalogue::every_rule_is_whole_named_once_and_was_checked_on_a_version`; a checker naming a rule that isn't there is said (`book::a_warning_is_raised_once_kept_up_to_date_silently_and_cleared`) |
| `…::test_a_warning_is_said_once_kept_up_to_date_and_cleared` | `book::a_warning_is_raised_once_kept_up_to_date_silently_and_cleared`; the events: `service` `warnings_raised::a_servers_warnings_are_raised_once_shown_alerted_dismissed_kept_through_a_restart_and_cleared_when_put_right` |
| `…::test_a_checker_hands_over_everything_it_found_and_what_it_didnt_is_cleared` | `book::a_checker_hands_over_all_it_finds_and_what_it_no_longer_finds_is_cleared` |
| `…::test_refused_comes_first_and_the_summary_counts` | `book::refused_comes_first_and_the_summary_counts_what_isnt_dismissed` |
| `…::test_a_dismissed_warning_stays_hidden_until_its_file_changes` | `book::a_dismissal_holds_until_its_file_changes_and_outlives_a_restart`, `book::a_python_dismissal_of_a_file_still_holds` |
| `…::test_a_server_newer_than_every_rule_gets_one_line` | Changed by design (folded into the readers' line): `checks::a_server_newer_than_every_rule_has_the_warning_checks_in_the_readers_one_line`; `catalogue::tests::versions_compare_by_their_numbers` |
| `…::test_a_renamed_server_keeps_its_warnings_and_dismissals` | `book::a_server_gone_loses_its_warnings_silently_and_keeps_its_dismissals_for_when_its_back` (a rename is nothing: the book is by the server's id, X10) |
| `core/test_settings.py::test_no_console_is_a_warning_and_the_server_still_starts` | `service` `discovery::no_console_is_a_warning_and_the_server_still_starts`, `checks::no_console_is_a_warning_about_its_file_and_variables_over_the_file_are_said_with_their_values` |
| `program/test_environment.py::test_a_variable_wins_over_the_file_and_is_said_on_the_server` | `service` `discovery::a_variable_set_where_huragok_runs_wins_over_the_file_and_is_said_on_the_server` (a secret's value never shown), `checks::no_console_is_a_warning_about_its_file_and_variables_over_the_file_are_said_with_their_values` |
| `test_huragok.py::test_a_server_with_no_console_is_listed_with_its_warning` | `service` `warnings_raised::…` (its row) |
| `servers/test_found_running.py::test_a_game_that_keeps_crashing_is_warned_about` | `checks::the_crash_loop_starts_at_the_superintendents_count`; the count from supervision.json: `superintendent`'s `elsewhere` tests |
| `servers/test_tempdiscord.py::test_with_the_relay_off_a_server_is_never_pointed_at_it` (its warning) | `checks::the_stats_relay_off_is_said_for_each_server` |
| `content/test_gamefiles.py::test_a_server_copied_in_is_warned_about_and_its_folder_left_as_it_is` | `checks::a_folder_copied_in_says_each_thing_it_lacks_and_how_to_put_it_right_by_hand`, `service` `discovery::a_folder_copied_in_is_looked_at_for_what_it_lacks_and_left_as_it_is`; its repairs dropped (B5, Q15) |
| `…::test_a_server_sharing_a_ban_list_gets_its_own_copy_when_the_host_asks` | Dropped: `ban-list-shared` (C2) and repair (Q15) |
| `…::test_halo3s_files_are_got_when_the_host_asks_and_the_server_starts_on_them` | Dropped: Huragok gets no game files (B5) |
| `…::test_a_start_that_failed_for_missing_files_waits_for_them` | Changed by design: no start is held (above); a copy that left one map out shows as its failed start, in the program's words |
| `…::test_nothing_is_looked_at_for_a_server_this_pc_doesnt_run` | Dropped: docker (B6) |
| `…::test_the_supervisor_warns_about_a_folder_it_finds_and_gets_files_when_i_asks` | Warned as found: `service` `warnings_raised::…`; getting files dropped (B5) |
| `content/test_filehealth.py::test_every_name_a_playlist_gives_is_answered` | Dropped: the content readers (B3) |
| `…::test_the_cheap_checks_each_with_why` | Dropped: the content readers (B3) |
| `…::test_the_programs_verdict_is_tied_to_the_game_with_why_its_file_is_left_out` | Dropped: Huragok doesn't run `dedicated check` by itself (B3) |
| `…::test_what_it_finds_is_a_warning_until_its_put_right` | Dropped: the same |
| `…::test_a_game_skipped_is_seen_until_its_skip_ends_or_the_server_starts` | `skips::a_game_skipped_is_seen_once_until_its_skip_ends_and_one_skipped_for_good_until_the_program_starts_again` (the start: `unit.rs` on `Event::Starting`, clearing `skips::ENDED_BY_A_START`) |
| `…::test_a_retry_passes_and_a_refused_reload_lasts_until_one_goes_through` | `skips::a_retry_passes_after_30_minutes`, `checks::a_refused_reload_is_a_warning_until_one_goes_through_and_one_refused_for_a_rename_is_nothing` |
| `…::test_a_reload_refused_for_a_rename_is_no_warning_and_a_start_ends_one` | `checks::a_refused_reload_is_a_warning_until_one_goes_through_and_one_refused_for_a_rename_is_nothing`; the start: `skips::ENDED_BY_A_START` holds `plays-reload-refused` |
| `…::test_0_10_9s_own_lines_name_the_game_and_its_skip_lasts_past_its_games_restart` | `skips::zero_ten_nines_own_lines_name_the_game_and_its_skip_outlasts_its_games_restart` (the same lines, read by `serverlog`), `skips::a_game_given_by_its_number_with_no_line_naming_it_is_game_n_of_its_playlist` |
| `updates/test_program_handsoff.py::test_a_server_pinned_by_its_own_file_is_said_once_calmly` | `checks::a_server_pinned_by_its_own_file_is_said_calmly` (once: the book); wired with the updater |
| `…::test_a_busy_server_that_never_empties_for_its_new_program_file_is_warned_about` | `checks::a_busy_server_still_on_its_old_program_file_an_hour_after_updating_itself_is_warned_about`; the restart onto the new file: the updater's |
| `…::test_a_server_huragok_cant_restart_gets_no_busy_warning` | Waits on the updater: it passes `up` only for a server it can restart |
| `…::test_the_warnings_are_in_the_catalogue_with_their_version` | `catalogue::every_rule_is_whole_named_once_and_was_checked_on_a_version`, `catalogue::every_rule_shows_in_the_window_check_shows_the_setup_and_discord_only_what_the_host_must_act_on`; `release-image` dropped (B6) |
| `…::test_on_docker_a_release_is_only_a_warning` | Dropped: docker (B6) |
| `…::test_a_game_the_servers_own_update_cut_is_said_as_such` | Not the catalogue's: the updater's words for a game an update cut (later) |
| `window/test_manage_screens.py::test_a_self_update_that_didnt_arrive_is_warned_about_after_70_minutes` | `checks::a_self_update_that_didnt_arrive_is_overdue_after_70_minutes_and_at_once_when_it_said_it_failed` |
| `…::test_a_failed_self_update_is_warned_about_at_once` | The same |
| `…::test_the_program_update_service_says_a_release_is_out_and_installs_nothing`, `…::test_servers_that_update_themselves_are_left_to_it` | The updater's (later); their `release-pinned`: `checks::a_server_pinned_by_its_own_file_is_said_calmly` |
| `content/test_workshop_mods.py` (all six: hand copy, unlisted, switched off, leftover, download kept, Steam folder) | Dropped (B5) |
| `updates/test_workshop_lifecycle.py::test_nobody_on_its_game_is_restarted_over_the_console_and_the_process_stays`, `…::test_sharing_a_content_folder_the_last_one_up_holding_it_is_restarted` | Later, with the updater (B4) |
| `updates/test_hostfiles.py::test_the_used_to_set_warning_comes_in_the_session_that_updates` | Dropped: `used-to-set` |
| `discordbot/test_warning_cards.py` (all three) | `discord`'s `alerts::a_warning_for_the_staff_is_an_alert_with_what_to_do_and_one_only_for_the_window_says_nothing`; the bot hearing them from the fleet: `service` `warnings_raised::…` |
| `test_first_mac.py::test_a_warning_whose_text_names_the_server_is_raised` | Changed by design: a finding's fields are a list, never an argument a field can collide with; every checker's findings fill every field (`whole` in every `checks::` test) |
| `core/test_event_threads.py::test_an_event_from_a_worker_thread_is_delivered_on_the_loop` | Not the catalogue's; here the firewall's answer comes back to the fleet's loop as `Msg::Firewall` (`service` `warnings_raised::…`) |

## Found in Python (in `design/carry-over.md`)

- A dismissal of a warning about no file holds for good, even after the warning clears and comes back (a crash loop
  dismissed once hides every later one): `core/serverwarnings.py:234-246`. Rust:
  `book::a_dismissal_goes_when_its_warning_clears_so_the_next_time_its_shown`.
- Every warning is raised again at each start (kept in memory), and its Discord alert with it: `serverwarnings.py:137`,
  `:163-164`. Rust: `book::a_restart_of_huragok_raises_nothing_again_and_what_went_meanwhile_is_cleared`, `service`
  `warnings_raised::…`.
- `environment` says every variable's value, a password's too, in the log and the window: `core/serverenv.py:82,87,89`.
  Rust: `service` `discovery::a_variable_set_where_huragok_runs_wins_over_the_file_and_is_said_on_the_server`.
- `steamcmd-missing` looks for a relative `[workshop] steamcmd` from Huragok's own working folder, not the server's:
  `content/gamefiles.py:207`. Rust reads it from the server's folder (`service` `discovery::a_folder_copied_in_…`).
