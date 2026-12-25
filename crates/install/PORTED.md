# What was ported from the Python version's install and start-at-login, and what wasn't

The Python version was never installed: it ran from the folder it was unzipped into, its start loop kept it up, and
its W key wrote a start-at-login item (`core/desktop.py`: a `.cmd` in the Startup folder that opened the window on
Windows, a systemd user unit on Linux, a LaunchAgent on macOS). The Rust version is a real program (D11): it installs
itself where programs go, runs as a background service (D10), and starts by itself (D14): at login on Windows (decided
24 December 2026), at login or at boot on macOS and Linux, with no start loop (A3): the system keeps it up.

Rust tests are by module in `src/` (`entry::tests::`, `folders::tests::`, `program::tests::`, `layout::tests::`),
in `tests/autostart.rs` (`autostart::`, the system's tools a stand-in that keeps every command), and end to end
through the real program in `crates/huragok/tests/install.rs` (`e2e::`, every place a test's own). What each rule is
held by is in `design/carry-over.md` ("install: what holds what").

## core/desktop.py: starting at login

| Python test | Rust test, or why not |
|---|---|
| `test_extras.py::test_the_startup_item_works_whatever_the_folder_is_called` | `entry::tests::a_windows_argument_reads_back_as_it_was_whatever_it_holds`, `entry::tests::the_systemd_unit_leaves_the_servers_running_whatever_the_folder_is_called` (`KillMode=process` too), `entry::tests::the_desktop_file_opens_the_window_whatever_the_folder_is_called`, `entry::tests::the_launch_daemon_runs_at_boot_as_the_user_with_their_folders` (XML escaping). **Reshaped on Windows:** no batch file, so no code page (`chcp 65001`) and no `%%`: the task's XML goes to `schtasks` in UTF-16 (`entry::tests::the_task_file_is_utf16_with_its_mark_as_schtasks_reads_it`), and an accented path was registered for real. The `_async` versions: **later**, with the window's page for it (the commands run them in the foreground) |
| `test_surfaces.py::test_starting_at_login_writes_the_startup_item` | `autostart::windows_at_login_is_a_task_this_user_makes_alone_and_takes_off`, `autostart::linux_at_login_is_a_user_unit_and_at_boot_the_user_lingers`, `autostart::linux_without_systemd_for_the_user_says_so` ("Failed to connect to bus" said, and nothing left behind: a Python bug, below) |
| `test_macos.py::test_a_mac_starts_huragok_at_login_with_a_launch_agent` | `entry::tests::the_launch_agent_runs_the_service_at_login_and_leaves_the_servers_running` (`KeepAlive` on a failed exit, `AbandonProcessGroup`, `ProcessType Interactive`, no `StandardOutPath`, the host's PATH first), `autostart::macos_at_login_is_a_launch_agent_and_at_boot_a_launch_daemon_by_sudo` (`launchctl enable`; launchctl failing is said, the file alone does it). **Reshaped:** "never loaded at once, a second Huragok beside this one": a start by the system that finds Huragok running ends at once with no error (`e2e::a_service_started_by_the_system_ends_quietly_while_huragok_runs_and_stays_stopped_after_the_hosts_stop`), so install starts it through the entry when it isn't running |
| `test_lore.py::test_what_the_old_name_left_behind_is_still_understood` | **Reshaped:** 0.2.1's names are gone. The item left behind now is the Python version's own, and it's never replaced or removed (it's another install's until the swap): `autostart::linux_and_macos_never_replace_the_python_versions_item` (same names: refused, saying so), `autostart::windows_says_the_python_versions_startup_item_is_there_and_leaves_it` |
| `test_report.py::test_launchd_says_it_started_huragok` | The entries set `HURAGOK_STARTED_BY` (`launchd`, `systemd`): the entry tests above. Saying it in `report`: **later**, with `report` |
| `test_report.py::test_a_macs_facts_ask_its_own_tools` (the launch agent's row) | **Later**, with `report` |
| `test_macos.py::test_a_mac_stays_awake_while_huragok_runs`, `test_report.py::test_a_mac_that_cant_be_kept_awake_says_so`, `commandline/test_cli.py::test_a_mac_the_start_loop_cant_keep_awake_is_in_the_log` | **Later:** keeping a Mac awake (`caffeinate -is -w <pid>`) is the service's to do as it starts; not built this round |
| `test_macos.py::test_a_mac_opens_terminal_and_its_text_editor`, `test_extras.py::test_a_log_window_on_linux_takes_a_home_folder_with_a_space` | **Dropped:** no log windows and no files to open (the window shows the logs, D13) |
| `window/test_dashboard.py::test_start_at_boot_is_switched_off_the_loop` | **Later:** the window's page for starting by itself (run off the window's thread). The commands (`huragok autostart`, `install`) run in the foreground |

## updates/engine.py: the swap

| Python test | Rust test, or why not |
|---|---|
| `test_a_console_open_in_engine_huragok_stops_the_install_with_nothing_changed` | **Reshaped:** one program file, never a folder, so a console inside it stops nothing; a running program is renamed aside, never written over: `program::tests::a_running_program_is_renamed_aside_never_overwritten`. A swap that can't finish puts the old one back (`program::put`) |
| Every backup kept forever (`engine.py:16`) | **Changed (E6):** one previous version kept, `huragok.exe.old` (not runnable on Unix): `program::tests::the_program_goes_in_by_a_swap_keeping_one_previous_version` |
| The rest of the updater (the release, its checksum, the version, `proven`, the put-back) | **Not this crate:** the updates piece, later; it reuses `program::put` |

## Rules with no Python test before

- **Installing** (D11): `e2e::install_puts_the_program_its_folders_and_its_shortcut_where_they_go_and_says_where_it_already_is`
  (where it goes, the Start menu shortcut made by Windows' own WScript.Shell and read back, the desktop file, the
  servers folder written out as a setting, "this same build", "this is it"); `layout::tests::every_part_goes_where_d11_says_on_each_system`,
  `layout::tests::the_data_and_servers_folders_are_the_ones_the_service_uses`.
- **Starting at boot** (D14, macOS and Linux): `entry::tests::the_launch_daemon_runs_at_boot_as_the_user_with_their_folders`,
  `autostart::linux_never_turns_off_lingering_the_host_had_on_and_says_how_when_it_cant_turn_it_on`.
- **On Windows at login only** (decided 24 December 2026): `tests::on_windows_at_boot_is_never_offered_and_at_login_is_recommended`,
  `entry::tests::the_windows_task_is_never_one_at_boot`, `autostart::windows_never_makes_a_task_at_boot_nor_asks_anything_for_one`,
  `setup::a_windows_install_never_starts_at_boot_and_makes_nothing_when_asked_to`, `gui`'s
  `first::windows_offers_at_login_recommended_and_no_at_boot`, `e2e::a_windows_build_never_offers_or_makes_a_task_at_boot`.
- **An earlier copy's task at boot taken off, the right it gave offered back:** `entry::tests::an_earlier_copys_task_at_boot_is_still_known_for_what_it_is`,
  `autostart::windows_an_earlier_copys_task_at_boot_goes_behind_one_prompt_with_the_right_it_gave_offered_back`,
  `autostart::windows_only_the_right_an_earlier_copy_recorded_giving_is_offered_back`,
  `autostart::windows_taking_an_earlier_copys_task_off_says_why_when_it_cant`, and the self-test's
  `selftest::tests::an_earlier_copys_task_at_boot_or_the_right_it_gave_is_said_with_how_to_take_it_off`.
- **At boot refused on macOS, said plainly with at login offered:** `autostart::macos_at_boot_from_the_window_asks_through_macos_own_prompt_and_offers_at_login_when_turned_down`,
  `gui`'s `first::at_boot_refused_is_said_plainly_and_at_login_offered_by_a_button`.
- **Each data folder its own entry:** `entry::tests::the_default_data_folder_has_the_plain_names_and_any_other_its_own`.
- **Nothing watches it from outside (D19):** no task looks again (`entry::tests::the_windows_task_runs_…`); Huragok
  keeps itself well from inside (`service::keeper`, `crates/huragok/tests/keeper.rs`). The host's stop holds against
  an entry starting on its own, never against the host's own start:
  `run::tests::the_hosts_stop_holds_for_a_start_by_the_system_until_the_computer_starts_again`,
  `run::tests::the_hosts_stop_is_kept_in_the_database_and_cleared`, `e2e::a_service_started_by_the_system_ends_quietly_…`.
- **At boot, recommended and run with nobody signed in on macOS and Linux (D18):** `tests::on_macos_and_linux_at_boot_is_recommended_and_offered_first_and_at_login_says_it_needs_someone_signed_in`,
  `autostart::a_launch_daemon_is_started_now_only_by_a_sudo_that_asks_nothing`,
  `e2e::install_recommends_starting_by_itself_when_nothing_is_set` (at login on Windows).
- **Portable (D20) and the macOS app (D19):** `e2e::portable_runs_from_beside_the_program_and_switches_to_installed_bringing_its_data`,
  `program::tests::a_macos_program_lives_in_its_app_with_an_info_plist`; the window's question is `gui`'s `first::`
  tests.
- **Shown, never written:** `autostart::show_prints_the_entry_and_its_commands_writing_nothing`,
  `e2e::autostart_show_prints_the_entry_and_writes_nothing`.
- **Moving the folders:** `folders::tests::the_data_moves_and_the_folder_it_started_in_points_there_then_back`,
  `folders::tests::the_data_never_moves_while_huragok_runs_or_onto_something`,
  `folders::tests::the_servers_move_whole_or_huragok_points_at_servers_as_they_are`,
  `folders::tests::a_junction_inside_is_never_followed_by_a_copy_or_a_removal` (Windows),
  `folders::tests::a_link_inside_is_never_followed_by_a_copy_or_a_removal` (Linux),
  `e2e::the_data_and_servers_folders_move_and_huragok_follows_its_pointer_and_its_setting` (the service started with
  the folder the data left finds it, and its servers, for real).
- **Uninstalling:** `folders::tests::uninstall_never_deletes_the_servers_folder_even_inside_the_data_folder`,
  `e2e::uninstall_takes_the_program_and_shortcut_asks_about_the_data_and_never_touches_the_servers`,
  `e2e::the_installed_program_uninstalls_itself`.
- **For real, by hand** (`e2e::a_real_login_entry_is_registered_starts_huragok_and_is_taken_off`, `--ignored`): on
  Windows 11 25H2 a login task for a test data folder made without an administrator, Huragok started through it with
  no console, taken off without stopping it; on WSL's Ubuntu 22.04 (systemd for the user) the unit stopped with a
  server up and the server left running, then picked back up, and taken off.

## Python bugs found while porting (still in Python; held here)

- **W says ON when systemd never enabled the unit** (`core/desktop.py:249-271`, with `:159`): the unit file is
  written before `systemctl --user enable` runs and left when it fails, and `startup_enabled()` only looks for the
  file. Here the file is taken away again and the failure said (`autostart::linux_without_systemd_for_the_user_says_so`).
