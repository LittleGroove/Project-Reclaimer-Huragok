//! The first launch's question (D20), driven as a host drives it through AccessKit.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gui::first::{AT_BOOT, AT_LOGIN, AT_LOGIN_RECOMMENDED, CarriedFolder, Choice, FirstLaunch, LEAVE_IT, LoginInstead, Places, TAKE_IT_OVER, Way};

fn places() -> Places {
    Places {
        program: "C:/Users/x/AppData/Local/Programs/Huragok/huragok.exe".into(),
        data: "C:/Users/x/AppData/Local/Huragok".into(),
        servers: "C:/Users/x/AppData/Local/huragok-servers".into(),
        portable_folder: "D:/Huragok".into(),
        portable_servers: String::new(),
        boot: true,
        at_boot: None,
    }
}

/// Windows' places: no at boot (decided 24 December 2026).
fn windows() -> Places {
    Places { boot: false, ..places() }
}

fn page() -> Harness<'static, FirstLaunch> {
    page_with(places())
}

fn page_with(places: Places) -> Harness<'static, FirstLaunch> {
    let mut harness = Harness::builder().with_size([800.0, 520.0]).build_ui_state(|ui, page: &mut FirstLaunch| page.ui(ui), FirstLaunch::new(places));
    harness.run();
    harness
}

fn click(harness: &mut Harness<'static, FirstLaunch>, label: &str) {
    harness.get_by_label(label).hover();
    harness.run();
    harness.get_by_label(label).click();
    harness.run();
}

#[test]
fn installing_is_offered_with_starting_at_boot_recommended() {
    let mut harness = page();
    harness.get_by_label(AT_BOOT);
    click(&mut harness, "Install");
    let chosen = harness.state().chosen.clone();
    assert_eq!(chosen, Some(Some(Choice { way: Way::Install, folder: String::new(), servers: "C:/Users/x/AppData/Local/huragok-servers".into(), start: "boot".into() })));
    // At login taken as it's chosen, nothing asked
    let mut harness = page();
    click(&mut harness, AT_LOGIN);
    click(&mut harness, "Install");
    assert_eq!(harness.state().chosen.clone().unwrap().unwrap().start, "login");
}

/// Decided 24 December 2026: on Windows Huragok starts by itself at login only. The first start offers no at boot
/// there: at login is recommended and chosen to begin with, saying the servers run while someone is signed in.
#[test]
fn windows_offers_at_login_recommended_and_no_at_boot() {
    let mut harness = page_with(windows());
    assert!(harness.query_by_label(AT_BOOT).is_none(), "no at boot on Windows");
    harness.get_by_label(AT_LOGIN_RECOMMENDED);
    assert!(AT_LOGIN_RECOMMENDED.contains("while someone is signed in") && AT_LOGIN_RECOMMENDED.contains("automatic sign-in"));
    click(&mut harness, "Install");
    assert_eq!(harness.state().chosen.clone().unwrap().unwrap().start, "login", "at login to begin with");
    // Portable alike; and off is still a choice
    let mut harness = page_with(windows());
    click(&mut harness, "Portable: everything in one folder");
    assert!(harness.query_by_label(AT_BOOT).is_none());
    click(&mut harness, "Off: the window or a command starts it");
    click(&mut harness, "Make it portable");
    let chosen = harness.state().chosen.clone().unwrap().unwrap();
    assert_eq!((chosen.way, chosen.start.as_str()), (Way::Portable, "off"));
}

#[test]
fn portable_keeps_everything_in_the_folder_picked_and_offers_the_same_starting_choice() {
    // Decided 2 December 2026: portable offered no starting by itself, which wasn't consistent
    let mut harness = page();
    click(&mut harness, "Portable: everything in one folder");
    assert!(harness.query_by_label(AT_BOOT).is_some(), "the same choice as installing");
    click(&mut harness, AT_LOGIN);
    click(&mut harness, "Make it portable");
    let chosen = harness.state().chosen.clone();
    let servers = std::path::Path::new("D:/Huragok").join("huragok-servers").display().to_string();
    assert_eq!(chosen, Some(Some(Choice { way: Way::Portable, folder: "D:/Huragok".into(), servers, start: "login".into() })));
    // And the same default: at boot
    let mut harness = page();
    click(&mut harness, "Portable: everything in one folder");
    click(&mut harness, "Make it portable");
    let chosen = harness.state().chosen.clone().unwrap().unwrap();
    assert_eq!((chosen.way, chosen.start.as_str()), (Way::Portable, "boot"));
}

/// Decided 2026-12-22: installed wherever it's put, usually where the servers are to be: the
/// folder is the host's to pick, and its servers follow it unless named.
#[test]
fn the_portable_folder_is_picked_and_its_servers_follow_it() {
    let mut harness = page();
    click(&mut harness, "Portable: everything in one folder");
    harness.get_by_label("Portable folder").focus();
    harness.run();
    harness.get_by_label("Portable folder").type_text("2");
    harness.run();
    click(&mut harness, "Make it portable");
    let chosen = harness.state().chosen.clone().unwrap().unwrap();
    assert_eq!(chosen.folder, "D:/Huragok2");
    assert_eq!(chosen.servers, std::path::Path::new("D:/Huragok2").join("huragok-servers").display().to_string(), "the servers in the folder picked");
    // The Python Huragok's servers, offered where they are, for the folder it's in
    let mut harness = page_with(Places { portable_servers: "D:/Huragok/SERVERS".into(), ..places() });
    click(&mut harness, "Portable: everything in one folder");
    click(&mut harness, "Make it portable");
    assert_eq!(harness.state().chosen.clone().unwrap().unwrap().servers, "D:/Huragok/SERVERS");
}

/// The Mac's setup words (decided 2026-12-22): what at boot can and can't do there, said where it's chosen.
#[test]
fn what_at_boot_cant_do_is_said_where_its_chosen() {
    let note = "On a Mac, at boot: Full Disk Access, FileVault.";
    let harness = page_with(Places { at_boot: Some(note.into()), ..places() });
    harness.get_by_label(note);
    assert!(page().query_by_label(note).is_none());
}

#[test]
fn not_now_chooses_nothing() {
    let mut harness = page();
    click(&mut harness, "Not now");
    assert_eq!(harness.state().chosen, Some(None));
}

/// Starting at boot refused on macOS (its administrator prompt turned down). The window says why plainly, and offers at
/// login by a button; either answer is taken.
#[test]
fn at_boot_refused_is_said_plainly_and_at_login_offered_by_a_button() {
    let said = "Starting at boot couldn't be set up on this computer (macOS's administrator prompt was turned down: nothing was changed). Anything given for it was taken back, so nothing is left half done.";
    let recommend = "Recommended: start Huragok at login instead. At login starts Huragok when you sign in: it needs someone signed in on this computer (or automatic sign-in), and its servers stop when they sign out.";
    let page = || {
        let mut harness = Harness::builder().with_size([800.0, 320.0]).build_ui_state(|ui, page: &mut LoginInstead| page.ui(ui), LoginInstead::new(said, recommend));
        harness.run();
        harness
    };
    let mut harness = page();
    harness.get_by_label(said);
    harness.get_by_label(recommend);
    harness.get_by_label("Start Huragok when I sign in").click();
    harness.run();
    assert_eq!(harness.state().chosen, Some(true));
    let mut harness = page();
    harness.get_by_label("Not now: leave it as it is").click();
    harness.run();
    assert_eq!(harness.state().chosen, Some(false));
}

/// A data folder another account made (decided 24 December 2026): the window shows the whole warning, the caution
/// among it, and takes yes or no; nothing is chosen until a button is pressed.
#[test]
fn a_carried_folder_is_offered_with_its_whole_warning_and_either_answer_is_taken() {
    let paragraphs = [
        "Huragok's data folder D:/Huragok/huragok-data was made by another account, on this computer or another (a portable folder carried here?), and this account (SPEECH-PC\\host) can't open it (Access is denied).",
        "Yes: after Windows' administrator prompt, Huragok makes this account the owner of the folder and everything in it, then makes it private to this account and SYSTEM, as it makes every data folder.",
        "Be careful: the folder holds Huragok's database, with the Discord bot's token, the bans and the ranks. Say yes only if the folder is yours and came from somewhere you trust.",
        "No changes nothing. To do it by hand instead, an administrator runs this once in a Command Prompt opened as administrator: takeown /F x",
    ];
    let page = || {
        let mut harness = Harness::builder()
            .with_size([840.0, 480.0])
            .build_ui_state(|ui, page: &mut CarriedFolder| page.ui(ui), CarriedFolder::new("Huragok: a data folder another account made", &paragraphs, 2));
        harness.run();
        harness
    };
    let mut harness = page();
    for paragraph in paragraphs {
        harness.get_by_label(paragraph);
    }
    assert_eq!(harness.state().chosen, None, "nothing until a button is pressed");
    harness.get_by_label(TAKE_IT_OVER).click();
    harness.run();
    assert_eq!(harness.state().chosen, Some(true));
    let mut harness = page();
    harness.get_by_label(LEAVE_IT).click();
    harness.run();
    assert_eq!(harness.state().chosen, Some(false));
}
