//! Finding the servers: `core/serverfolders.py`'s rules (Python's `core/test_settings.py`, `core/test_encodings.py`,
//! `program/test_environment.py`).

use std::collections::HashMap;

use service::folders::{self, CONFIG};

use crate::harness::{Servers, block, named, names};

#[test]
fn servers_are_read_from_each_folders_dedicated_toml_as_the_program_runs_them() {
    let servers = Servers::new("reads");
    let folder = servers.server("LZ Test Server", "LZ Test Server", 46420);
    let scan = servers.scan();
    assert_eq!(names(&scan), ["LZ Test Server"]);
    let found = named(&scan, "LZ Test Server");
    assert_eq!(found.slug, "lz-test-server");
    assert_eq!(found.folder, folder);
    assert_eq!(found.config_path(), folder.join(CONFIG));
    assert_eq!(found.data_dir, folder.join("data").join("lz-test-server"));
    assert_eq!((found.game_port, found.rcon_port), (46420, 46420), "its console listens at its game port's number");
    assert!(found.has_console && found.errors.is_empty() && found.look.has_console && found.look.program_missing.is_none());
    assert!(found.look.overrides.is_empty() && !found.look.content_missing && !found.look.bans_missing);
    assert_eq!((found.block, found.in_folder), (1, 1));
    assert!(found.program.is_some());
    assert!(scan.problems.is_empty());
}

#[test]
fn the_servers_folder_holds_one_folder_each_by_name_and_finds_new_ones_without_a_restart() {
    let servers = Servers::new("layout");
    servers.server("Slayer", "Slayer", 46422);
    servers.server("Big Team Battle", "Big Team Battle", 46421);
    assert_eq!(names(&servers.scan()), ["Big Team Battle", "Slayer"]);
    servers.server("Third", "Third", 46423);
    assert_eq!(names(&servers.scan()), ["Big Team Battle", "Slayer", "Third"]);
    // The same port is a per-server error: it can't start, the others can
    servers.server("Clash", "Clash", 46421);
    let scan = servers.scan_knowing(&[("Big Team Battle", &servers.path().join("Big Team Battle"))]);
    assert_eq!(named(&scan, "Clash").errors, ["port 46421 is also used by Big Team Battle"]);
    assert!(named(&scan, "Big Team Battle").errors.is_empty(), "the one already looked after keeps its port");
}

#[test]
fn folders_starting_with_a_dot_or_an_underscore_are_never_servers() {
    let servers = Servers::new("ignored");
    servers.server(".set aside", "Hidden", 46424);
    servers.server("_being made", "Making", 46425);
    servers.server("Real", "Real", 46426);
    std::fs::create_dir_all(servers.path().join("Empty")).unwrap(); // no dedicated.toml: not a server folder
    assert_eq!(names(&servers.scan()), ["Real"]);
}

#[test]
fn no_servers_yet_is_not_an_error_but_a_servers_folder_that_isnt_there_is_said() {
    let servers = Servers::new("none");
    let scan = servers.scan();
    assert!(scan.servers.is_empty() && scan.problems.is_empty());
    let missing = folders::scan(&servers.path().join("nowhere"), &HashMap::new(), &HashMap::new());
    assert!(missing.problems[0].text.contains("isn't there"), "{:?}", missing.problems);
}

#[test]
fn a_broken_or_copied_server_folder_leaves_only_itself_out() {
    let servers = Servers::new("broken");
    let good = servers.server("Good", "Good", 46427);
    let typo = servers.folder("Typo", "[[server]]\nname = \"Typo\nport = 46428\n");
    let copy = servers.server("Copy of Good", "Good", 46429); // sorts first; the folder named after it wins
    let scan = servers.scan();
    assert_eq!(names(&scan), ["Good"]);
    assert_eq!(named(&scan, "Good").folder, good);
    let texts: Vec<&str> = scan.problems.iter().map(|problem| problem.text.as_str()).collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("Typo") && t.ends_with("Its servers are left out until that's fixed")));
    assert!(texts.iter().any(|t| t.contains("two servers are called 'Good'") && t.contains("is left out until one is renamed")));
    let folders: Vec<_> = scan.problems.iter().map(|problem| problem.folder.clone().unwrap()).collect();
    assert!(folders.contains(&typo) && folders.contains(&copy));
    assert_eq!(scan.unreadable, [typo], "a folder that can't be read isn't gone, only unreadable for now");
}

#[test]
fn the_same_name_in_two_folders_keeps_the_one_already_looked_after() {
    let servers = Servers::new("same-name");
    let first = servers.server("Zulu", "Slayer", 46430); // looked after already, though another sorts first
    servers.server("Alpha", "Slayer", 46431);
    let scan = servers.scan_knowing(&[("Slayer", &first)]);
    assert_eq!(named(&scan, "Slayer").folder, first);
}

#[test]
fn a_server_entry_that_isnt_a_block_or_a_file_that_isnt_utf8_leaves_that_folder_out() {
    let servers = Servers::new("not-a-block");
    servers.folder("One Bracket", "[server]\nname = \"LZ Test Server\"\nport = 46432\n");
    servers.folder("Not A Table", "server = [\"LZ Test Server\"]\n");
    let ansi = servers.folder("Ansi", "");
    std::fs::write(ansi.join(CONFIG), b"[[server]]\nname = \"Caf\xe9\"\nport = 46433\n").unwrap();
    servers.server("Fine", "Fine", 46434);
    let scan = servers.scan();
    assert_eq!(names(&scan), ["Fine"]);
    assert_eq!(scan.problems.len(), 3, "{:?}", scan.problems);
    let brackets = scan.problems.iter().filter(|p| p.text.contains("[[server]] block (two brackets")).count();
    assert_eq!(brackets, 2, "one bracket or none, each told to use two: {:?}", scan.problems);
    assert!(scan.problems.iter().any(|p| p.text.contains("isn't UTF-8 text") && p.text.contains("save it as UTF-8")));
}

#[test]
fn only_enabled_servers_are_looked_after_and_defaults_say_for_every_block() {
    let servers = Servers::new("enabled");
    servers.folder(
        "Many",
        "[defaults]\nenabled = true\n\n[[server]]\nname = \"First\"\nport = 46435\n\n[[server]]\nname = \"Off\"\n\
         port = 46436\nenabled = false\n\n[[server]]\nname = \"Second\"\nport = 46437\n",
    );
    servers.folder("All Off", "[defaults]\nenabled = false\n\n[[server]]\nname = \"Quiet\"\nport = 46438\n");
    let scan = servers.scan();
    assert_eq!(names(&scan), ["First", "Second"]);
    assert_eq!(named(&scan, "Second").block, 3, "its place among the file's blocks");
    assert_eq!(named(&scan, "First").in_folder, 2);
}

#[test]
fn errors_name_the_setting_and_its_block() {
    let servers = Servers::new("errors");
    servers.folder("Port", "[[server]]\nname = \"A\"\nport = 70000\n");
    servers.folder("Name", "[[server]]\nport = 46439\n");
    servers.folder("Words", "[[server]]\nname = \"B\"\nport = \"46440\"\n");
    let texts: Vec<String> = servers.scan().problems.into_iter().map(|problem| problem.text).collect();
    assert!(texts.iter().any(|t| t.contains("[[server]] 1: port = 70000 isn't a port")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("[[server]] 1: has no name")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("port should be a number")), "{texts:?}");
}

#[test]
fn no_console_is_a_warning_and_the_server_still_starts() {
    let servers = Servers::new("quiet");
    servers.folder("Quiet", "[[server]]\nname = \"Quiet\"\nport = 46441\n");
    let scan = servers.scan();
    let quiet = named(&scan, "Quiet");
    assert!(quiet.errors.is_empty() && !quiet.has_console);
    let found: Vec<&str> = warnings::checks::folder(&quiet.look).iter().map(|f| f.rule).collect();
    assert!(found.contains(&"no-console"), "{found:?}");
}

#[test]
fn a_servers_own_console_port_and_password_win_over_rcons() {
    let servers = Servers::new("own-console");
    servers.folder(
        "Pair",
        "[[server]]\nname = \"A\"\nport = 46442\nrcon_port = 46443\nrcon_password = \"its-own-1\"\n\n\
         [[server]]\nname = \"B\"\nport = 46444\n",
    );
    let scan = servers.scan();
    assert_eq!((named(&scan, "A").rcon_port, named(&scan, "A").has_console), (46443, true));
    assert!(!named(&scan, "B").has_console, "no [rcon] password: no console for B");
}

#[test]
fn two_names_with_one_slug_leave_the_later_one_out() {
    let servers = Servers::new("slugs");
    servers.server("LZ Slayer", "LZ Slayer", 46445);
    servers.server("LZ-Slayer", "LZ-Slayer", 46446);
    servers.server("Halo 3 [EU]", "Halo 3 [EU]", 46447);
    servers.server("Halo 3 EU", "Halo 3 EU", 46448);
    let scan = servers.scan();
    assert_eq!(names(&scan), ["Halo 3 [EU]", "LZ Slayer"]);
    assert_eq!(scan.problems.len(), 2);
    assert!(scan.problems[1].text.contains("both are named lz-slayer"));
    assert!(scan.problems[1].text.contains("Rename one of them; 'LZ-Slayer' is left out until then"));
}

#[test]
fn the_running_server_keeps_its_slug_when_a_new_folder_clashes() {
    let servers = Servers::new("slug-kept");
    let running = servers.server("LZ Slayer", "LZ Slayer", 46449);
    let copy = servers.server("A copy", "LZ-Slayer", 46450); // sorts first
    let scan = servers.scan_knowing(&[("LZ Slayer", &running)]);
    assert_eq!(names(&scan), ["LZ Slayer"]);
    assert_eq!(scan.problems[0].folder.as_ref(), Some(&copy));
}

#[test]
fn a_copy_of_a_servers_data_folder_doesnt_take_its_place() {
    let servers = Servers::new("data-copy");
    let folder = servers.server("LZ Test Server", "LZ Test Server", 46451);
    let own = folder.join("data").join("lz-test-server");
    let copy = folder.join("data").join("lz-test-server - Copy");
    for data in [&own, &copy] {
        std::fs::create_dir_all(data).unwrap();
        std::fs::write(data.join("instance.json"), r#"{"name": "LZ Test Server"}"#).unwrap();
    }
    std::fs::write(copy.join("instance.json"), r#"{"name": "LZ Test Server", "later": true}"#).unwrap(); // written later
    assert_eq!(named(&servers.scan(), "LZ Test Server").data_dir, own);
}

#[test]
fn a_09_instance_json_names_a_servers_own_data_folder() {
    let servers = Servers::new("instance");
    let folder = servers.server("Old", "Old Server", 46452);
    let elsewhere = folder.join("data").join("named-by-0.9");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("instance.json"), r#"{"name": "Old Server"}"#).unwrap();
    assert_eq!(named(&servers.scan(), "Old Server").data_dir, elsewhere);
}

#[test]
fn a_variable_set_where_huragok_runs_wins_over_the_file_and_is_said_on_the_server() {
    let servers = Servers::new("variables");
    let folder = servers.server("Moved Data", "Moved Data", 46453);
    let overrides = folders::overrides([("RECLAIMER_DEDICATED_DATA".to_string(), "elsewhere".to_string())]);
    let scan = folders::scan(servers.path(), &overrides, &HashMap::new());
    let found = named(&scan, "Moved Data");
    assert_eq!(found.data_root, folder.join("elsewhere"), "where the program writes, so where Huragok reads");
    assert_eq!(found.data_dir, folder.join("elsewhere").join("moved-data"));
    assert_eq!(found.look.overrides, ["RECLAIMER_DEDICATED_DATA = elsewhere"], "said on the server, as a warning");
    // One that may hold a secret is said, never shown (X4)
    let secret = folders::overrides([("RECLAIMER_DEDICATED_RCON_PASSWORD".to_string(), "hunter2".to_string())]);
    let scan = folders::scan(servers.path(), &secret, &HashMap::new());
    assert_eq!(named(&scan, "Moved Data").look.overrides, ["RECLAIMER_DEDICATED_RCON_PASSWORD = (set, not shown)"]);
}

#[test]
fn a_folder_copied_in_is_looked_at_for_what_it_lacks_and_left_as_it_is() {
    // The Python version's test_a_server_copied_in_is_warned_about_and_its_folder_left_as_it_is (what's looked at)
    let servers = Servers::new("copied-in");
    let body = format!(
        "game = \"game\"\ncontent = \"../../../../elsewhere/content\"\nbans = \"../../bans.json\"\n\n[workshop]\nsteamcmd = \"{}\"\n\n{}",
        "no-such/steamcmd.exe",
        block("Copied", 46457)
    );
    let folder = servers.folder("Copied", &body);
    let before = std::fs::read(folder.join(CONFIG)).unwrap();
    let copied = named(&servers.scan(), "Copied").look.clone();
    assert_eq!(std::fs::read(folder.join(CONFIG)).unwrap(), before, "looked at, never changed");
    assert!(copied.game_lacks_halo3 && copied.content_missing && copied.bans_missing);
    assert_eq!(copied.steamcmd_missing.as_deref(), Some("no-such/steamcmd.exe"));
    assert!(!copied.reach_without_variants);
    let rules: Vec<&str> = warnings::checks::folder(&copied).iter().map(|f| f.rule).collect();
    assert_eq!(rules, ["game-files-missing", "content-folder-missing", "ban-list-missing", "steamcmd-missing"]);
    // Halo 3's files, Reach's without its variants, a content folder only not there yet, a ban list of its own not
    // written yet (the program makes both) and SteamCMD where it says: nothing
    let halo3 = folder.join("game").join("halo3");
    std::fs::create_dir_all(halo3.join("maps")).unwrap();
    std::fs::write(halo3.join("halo3.dll"), b"").unwrap();
    std::fs::write(halo3.join("maps").join("shared.map"), b"").unwrap();
    std::fs::create_dir_all(folder.join("game").join("haloreach")).unwrap();
    std::fs::write(folder.join("game").join("haloreach").join("haloreach.dll"), b"").unwrap();
    std::fs::create_dir_all(folder.join("no-such")).unwrap();
    std::fs::write(folder.join("no-such").join("steamcmd.exe"), b"").unwrap();
    let body = format!("game = \"game\"\n\n[workshop]\nsteamcmd = \"no-such/steamcmd.exe\"\n\n{}", block("Copied", 46457));
    std::fs::write(folder.join(CONFIG), &body).unwrap();
    let mended = named(&servers.scan(), "Copied").look.clone();
    let rules: Vec<&str> = warnings::checks::folder(&mended).iter().map(|f| f.rule).collect();
    assert_eq!(rules, ["reach-variants-missing"], "{mended:?}");
    std::fs::create_dir_all(folder.join("game").join("haloreach").join("hopper_game_variants")).unwrap();
    assert!(warnings::checks::folder(&named(&servers.scan(), "Copied").look).is_empty());
}

/// Where a server's game ports listen, as the program reads it (24 December 2026: the firewall warning was raised for
/// servers on 127.0.0.1 only): its file's `bind_address`, the variable over it, or nothing named (the program's `::`).
#[test]
fn where_a_server_listens_is_read_as_the_program_reads_it() {
    let servers = Servers::new("bind-address");
    servers.folder("Here Only", &format!("bind_address = \"127.0.0.1\"\n\n{}", block("Here Only", 46458)));
    servers.server("Anywhere", "Anywhere", 46459);
    let scan = servers.scan();
    assert_eq!(named(&scan, "Here Only").look.bind_address, "127.0.0.1");
    assert_eq!(named(&scan, "Anywhere").look.bind_address, "", "none named: the program's own, every address");
    assert!(warnings::checks::listens_here_only(&named(&scan, "Here Only").look.bind_address));
    assert!(!warnings::checks::listens_here_only(&named(&scan, "Anywhere").look.bind_address));
    let over = folders::overrides([("RECLAIMER_DEDICATED_BIND_ADDRESS".to_string(), "::".to_string())]);
    let scan = folders::scan(servers.path(), &over, &HashMap::new());
    assert_eq!(named(&scan, "Here Only").look.bind_address, "::", "the variable wins over the file");
}

#[test]
fn only_the_programs_own_overrides_count() {
    let found = folders::overrides([
        ("RECLAIMER_DEDICATED_ONLY".to_string(), "Alpha".to_string()),
        ("RECLAIMER_DEDICATED_GAME".to_string(), "x".to_string()),
        ("RECLAIMER_DEDICATED_CONTENT".to_string(), "c".to_string()),
        ("HOME".to_string(), "/root".to_string()),
    ]);
    assert_eq!(found.keys().collect::<Vec<_>>(), ["RECLAIMER_DEDICATED_CONTENT"]);
}

#[test]
fn the_program_is_found_by_its_names_and_a_folder_without_one_cant_start() {
    let servers = Servers::new("program");
    let folder = servers.server("Has One", "Has One", 46454);
    let bare = servers.path().join("Bare");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::write(bare.join(CONFIG), block("Bare", 46455)).unwrap();
    let releases = servers.path().join("Releases");
    std::fs::create_dir_all(&releases).unwrap();
    std::fs::write(releases.join(CONFIG), block("Releases", 46456)).unwrap();
    for version in ["v0.10.9", "v0.10.10", "v0.9.23"] {
        std::fs::write(releases.join(format!("project-reclaimer-dedicated-{version}.exe")), b"MZ").unwrap();
    }
    let scan = servers.scan();
    assert_eq!(named(&scan, "Has One").program.as_deref().map(|p| p.parent().unwrap().to_path_buf()), Some(folder));
    let bare = named(&scan, "Bare");
    assert!(bare.program.is_none());
    assert_eq!(bare.errors, [folders::no_program()], "a mistake it can't start with, never a start that fails");
    let (program, how) = bare.look.program_missing.clone().unwrap();
    assert_eq!(program, folders::program_name());
    assert!(how.contains(folders::RELEASES), "the warning says where to get it: {how}");
    assert!(folders::no_program().contains(folders::RELEASES));
    let newest = named(&scan, "Releases").program.clone().unwrap();
    assert!(newest.ends_with("project-reclaimer-dedicated-v0.10.10.exe"), "by its numbers: {}", newest.display());
}

#[test]
fn the_stats_key_is_its_public_half_and_never_the_seed() {
    let servers = Servers::new("stats-key");
    let folder = servers.server("Keyed", "Keyed", 46457);
    assert_eq!(named(&servers.scan(), "Keyed").stats_key, None, "not made by the program yet");
    servers.key(&folder, "x+37w28C34/yJtjjWSwsF1vHtVlVhC/yyFkVld9upA4=");
    assert_eq!(named(&servers.scan(), "Keyed").stats_key.as_deref(), Some("x+37w28C34/yJtjjWSwsF1vHtVlVhC/yyFkVld9upA4="));
    assert_eq!(named(&servers.scan(), "Keyed").key_unexpected, vec![], "as 0.10.12 writes it");
    std::fs::write(folder.join("data").join("stats-key.json"), r#"{"seed": "secret"}"#).unwrap();
    assert_eq!(named(&servers.scan(), "Keyed").stats_key, None);
    // Its key moved or renamed by a release: met and said by its reader (D31), never a quiet fall back to the folder
    // and slug (audit 2026-12-07, B13)
    std::fs::write(folder.join("data").join("stats-key.json"), r#"{"version": 2, "seed": "secret", "key": "x"}"#).unwrap();
    let scan = servers.scan();
    let found = named(&scan, "Keyed");
    assert_eq!(found.stats_key, None);
    let met: Vec<String> = found.key_unexpected.iter().map(ToString::to_string).collect();
    assert_eq!(met.len(), 3, "{met:?}");
    assert!(met.iter().all(|what| !what.contains("secret")), "the seed never said: {met:?}");
}
