//! A data folder another account made, taken over for this account behind Windows' administrator prompt (decided
//! 24 December 2026), its system tools a stand-in that keeps every command and answers the prompt as the test says:
//! never a real administrator prompt. Each folder is this test's own, in the temporary folder.

use std::path::{Path, PathBuf};

use install::account::{self, Step};
use install::autostart::{Call, Ran, Runner, TURNED_DOWN};
use install::carried;
use install::entry;

/// A made-up account's security identifier, for the tests that don't touch a real folder's permissions.
const SID: &str = "S-1-5-21-111-222-333-1001";

/// What the administrator's side does with each tool, standing in for it.
type Effect = Box<dyn FnMut(&Call) -> Ran>;

/// The system's tools, standing in: every call kept; the administrator's prompt answered by `uac`, the step then
/// carried out by `account::elevated` itself, its tools answered by `effect`.
struct Tools {
    calls: Vec<Call>,
    /// The user's answer to Windows' administrator prompt (UAC): false turns it down.
    uac: bool,
    prompts: usize,
    /// Every step the administrator's side was given.
    steps: Vec<Step>,
    elevated: bool,
    effect: Effect,
}

impl Tools {
    fn new() -> Tools {
        Tools { calls: Vec::new(), uac: true, prompts: 0, steps: Vec::new(), elevated: false, effect: Box::new(|_| Ran { ok: true, said: String::new() }) }
    }

    fn lines(&self) -> Vec<String> {
        self.calls.iter().filter(|call| call.program != "powershell.exe").map(Call::line).collect()
    }
}

impl Runner for Tools {
    fn run(&mut self, call: &Call) -> std::io::Result<Ran> {
        self.calls.push(call.clone());
        if call.program == "powershell.exe" {
            // Windows' administrator prompt for this program's hidden command; turned down, it never runs
            self.prompts += 1;
            assert!(call.args.iter().any(|arg| arg.contains("-Verb RunAs")), "{call:?}");
            if !self.uac {
                return Ok(Ran { ok: false, said: "Start-Process : This command cannot be run due to the error: The operation was canceled by the user.".into() });
            }
            let line = call.env.iter().find(|(k, _)| k == "HURAGOK_ARGUMENTS").map(|(_, v)| v.clone()).unwrap();
            let words = entry::windows_split(&line);
            assert_eq!(words[0], account::ELEVATED);
            self.steps.extend(account::parse(&words[1..]).unwrap().1);
            self.elevated = true;
            let code = account::elevated(&words[1..], self);
            self.elevated = false;
            return Ok(Ran { ok: code == 0, said: String::new() });
        }
        assert!(self.elevated, "{} runs only behind the administrator's prompt", call.line());
        Ok((self.effect)(call))
    }
}

/// A folder of this test's own.
fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("huragok-carried-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("Huragok portable").join("huragok-data");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("huragok.db"), b"the database").unwrap();
    folder
}

fn remove(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder.parent().unwrap().parent().unwrap());
}

fn helper() -> PathBuf {
    std::env::temp_dir().join("huragok-helper").join("huragok.exe")
}

/// Takes `folder` over through `tools`, as the account `sid`: what was said, and how it ended.
fn take_over(folder: &Path, sid: &str, tools: &mut Tools) -> (Vec<String>, Result<(), String>) {
    let mut said = Vec::new();
    let ended = carried::take_over(folder, sid, "SPEECH-PC\\host", &helper(), tools, &mut |line| said.push(line.to_string()));
    (said, ended)
}

#[test]
fn yes_takes_the_folder_over_for_this_account_behind_one_prompt_and_says_each_step() {
    let folder = folder("yes");
    let mut tools = Tools::new();
    let (said, ended) = take_over(&folder, SID, &mut tools);
    ended.unwrap();
    assert_eq!(tools.prompts, 1, "one administrator prompt");
    // The step names this folder and the account running Huragok, by its security identifier
    let shown = folder.to_string_lossy().into_owned();
    assert_eq!(tools.steps, [Step::TakeOver { folder: shown.clone(), sid: SID.into() }]);
    let wanted: Vec<String> = account::take_over_calls(&shown, SID).iter().map(Call::line).collect();
    assert_eq!(tools.lines(), wanted);
    // Every file and folder reached, whatever list of its own it has (the hands-on takeover test, 24 December 2026)
    let quoted = format!("\"{shown}\"");
    let inside = format!("\"{}\"", folder.join("*").display());
    assert_eq!(wanted[0], format!("takeown /F {quoted} /R /A /D Y"), "the administrators made the owner of everything");
    assert_eq!(wanted[1], format!("icacls {quoted} /reset /Q"), "the folder's own entries gone, a deny among them");
    assert_eq!(
        wanted[2],
        format!("icacls {quoted} /inheritance:r /grant:r *{SID}:(OI)(CI)F *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F /Q"),
        "its own list: the account, SYSTEM and for the moment the administrators, inherited by what's inside"
    );
    assert_eq!(wanted[3], format!("icacls {inside} /reset /T /Q"), "everything inside made to inherit it");
    assert_eq!(wanted[4], format!("icacls {quoted} /setowner *{SID} /T /Q"));
    assert_eq!(wanted[5], format!("icacls {quoted} /remove:g *S-1-5-32-544 /Q"), "the administrators taken out");
    assert!(wanted.iter().all(|line| !line.contains("/C")), "never /C: it ends with 0 after a failure: {wanted:?}");
    // Every step said, in order
    assert!(said[0].starts_with("Windows asks for an administrator next"), "{said:?}");
    assert_eq!(said[1], format!("Made this account (SPEECH-PC\\host) the owner of {} and everything in it, and let it into all of it", folder.display()));
    assert_eq!(said[2], format!("{} opens for this account now, and so does everything in it (2 files and folders)", folder.display()));
    assert!(said[3].starts_with("Made it private to this account and SYSTEM"), "{said:?}");
    assert_eq!(said.len(), 4);
    assert_eq!(std::fs::read(folder.join("huragok.db")).unwrap(), b"the database", "nothing in it touched");
    remove(&folder);
}

#[test]
fn the_prompt_turned_down_changes_nothing() {
    let folder = folder("turned-down");
    let before = permissions(&folder);
    let mut tools = Tools::new();
    tools.uac = false;
    let (said, ended) = take_over(&folder, SID, &mut tools);
    assert_eq!(ended.unwrap_err(), TURNED_DOWN);
    assert_eq!(tools.prompts, 1);
    assert!(tools.lines().is_empty(), "no tool ran: {:?}", tools.lines());
    assert_eq!(said.len(), 1, "only that Windows would ask: {said:?}");
    assert_eq!(permissions(&folder), before, "its permissions as they were");
    remove(&folder);
}

#[test]
fn a_tool_that_fails_is_the_first_failure_and_says_which_and_why() {
    let folder = folder("fails");
    let before = permissions(&folder);
    let mut tools = Tools::new();
    tools.effect = Box::new(|call| {
        if call.args.iter().any(|arg| arg == "/setowner") {
            Ran { ok: false, said: "folder: Access is denied.\r\nSuccessfully processed 0 files; Failed processing 1 files".into() }
        } else {
            Ran { ok: true, said: String::new() }
        }
    });
    let (said, ended) = take_over(&folder, SID, &mut tools);
    let why = ended.unwrap_err();
    assert!(why.starts_with(&format!("couldn't take {} over for this account: icacls ", folder.display())), "{why}");
    assert!(why.contains("/setowner") && why.contains("Access is denied.") && why.contains("Failed processing 1 files"), "{why}");
    let lines = tools.lines();
    assert_eq!(lines.len(), 6, "takeown, the folder's list, everything inside, then the owner, the one that failed: {lines:?}");
    assert!(lines[4].contains("/setowner"), "{lines:?}");
    // The administrators were in the folder's own list for the moment: taken out again
    let shown = folder.to_string_lossy().into_owned();
    assert_eq!(lines[5], Call::new("icacls", &[&shown, "/remove:g", "*S-1-5-32-544", "/Q"]).line(), "{lines:?}");
    assert_eq!(said.len(), 1, "nothing said done: {said:?}");
    assert_eq!(permissions(&folder), before, "never made private after a failure");
    remove(&folder);
}

#[test]
fn the_administrators_side_refuses_anything_but_a_whole_folder_and_a_security_identifier() {
    let refuse = |line: &[&str]| account::parse(&line.iter().map(|w| w.to_string()).collect::<Vec<_>>()).is_err();
    let whole = std::env::temp_dir().join("huragok-data").to_string_lossy().into_owned();
    assert!(!refuse(&["--report", "r.json", "take-over", &whole, SID]));
    assert!(refuse(&["--report", "r.json", "take-over", &whole, "S-1-5-21-1;(A;;FA;;;WD)"]), "never anything but a SID");
    assert!(refuse(&["--report", "r.json", "take-over", "huragok-data", SID]), "never a relative folder");
    assert!(refuse(&["--report", "r.json", "take-over", if cfg!(windows) { "C:\\" } else { "/" }, SID]), "never a drive's root");
    assert!(refuse(&["--report", "r.json", "take-over", &whole]), "it needs the account");
    // Read back from the report as it was written
    let done = vec![account::Done { step: Step::TakeOver { folder: whole.clone(), sid: SID.into() }, ok: false, changed: false, said: "takeown /F …: ERROR: x".into() }];
    assert_eq!(account::read_report(&account::report_text(&done)).unwrap(), done);
}

/// The folder's permissions as Windows' own `icacls` says them (Linux and macOS: its mode).
fn permissions(folder: &Path) -> String {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("icacls").arg(folder).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        format!("{:o}", std::fs::metadata(folder).unwrap().permissions().mode())
    }
}

/// Windows' own `icacls` run for real, as this account, on this test's own folders: as their owner it may change any
/// list of theirs, as the administrators may once `takeown` made them the owner. `takeown` itself is answered without
/// running (it needs an administrator, and this test owns them already). Never anything outside the test's folder.
#[cfg(windows)]
fn for_real(call: &Call) -> Ran {
    if call.program == "takeown" {
        return Ran { ok: true, said: String::new() };
    }
    assert_eq!(call.program, "icacls", "{}", call.line());
    let out = std::process::Command::new("icacls").args(&call.args).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ran { ok: out.status.success(), said: said.trim().to_string() }
}

/// `icacls <path> <args>` for real, which must work.
#[cfg(windows)]
fn icacls(path: &Path, args: &[&str]) {
    let out = std::process::Command::new("icacls").arg(path).args(args).output().unwrap();
    assert!(out.status.success(), "icacls {args:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// Whether an elevated administrator went through what this test shut this account out of (`opened`, looked at by
/// std's own calls, as `service::places::look_in` does): then the test's premise, an account with no rights beyond its
/// access lists, doesn't hold, and it says so and stops, never silently. GitHub's Windows runner runs the tests
/// elevated (25 December 2026): a folder denied to this account still listed there, and files that let only SYSTEM in
/// still opened. Anywhere else the test goes on, and its own checks say what went wrong.
#[cfg(windows)]
fn administrator_got_in(opened: bool, what: &str) -> bool {
    let skipped = opened && process::elevated();
    if skipped {
        // Straight to stderr, which cargo test shows: it keeps what println! says for a test that passes
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "skipped: elevated, and an administrator opens what this test shuts ({what})");
    }
    skipped
}

/// A carried folder for real (Windows): another account's permissions on it, this one denied listing it, every account
/// let in by an entry of its own. The administrator's steps run for real (`icacls`, as this test owns the folder; the
/// stand-in's one part is letting the administrators in to look, which here lifts the deny). Taken over, it opens, and
/// only this account and SYSTEM are in it and in what it holds: nothing of its old permissions is left to open the
/// database to others, and the administrators were taken out again.
#[cfg(windows)]
#[test]
fn taken_over_a_carried_folder_opens_and_is_this_accounts_and_systems_alone() {
    let folder = folder("private");
    let sid = process::user_sid().unwrap();
    icacls(&folder, &["/grant", "*S-1-5-11:(OI)(CI)M"]);
    icacls(&folder, &["/deny", &format!("*{sid}:(OI)(CI)(RD)")]);
    if administrator_got_in(std::fs::read_dir(&folder).is_ok(), "a folder this account is denied listing lists") {
        icacls(&folder, &["/remove:d", &format!("*{sid}")]);
        return remove(&folder);
    }
    assert!(service::places::unopenable(&folder).is_some(), "this account can't open it, as a carried folder");
    let mut tools = Tools::new();
    let (target, me) = (folder.clone(), sid.clone());
    tools.effect = Box::new(move |call| {
        if call.args.iter().any(|arg| arg == "*S-1-5-32-544:F") {
            // The administrators let in to look: this test stands in for them
            icacls(&target, &["/remove:d", &format!("*{me}")]);
        }
        for_real(call)
    });
    let (said, ended) = take_over(&folder, &sid, &mut tools);
    ended.unwrap_or_else(|why| panic!("{why}; said: {said:?}"));
    assert_eq!(tools.steps, [Step::TakeOver { folder: folder.to_string_lossy().into_owned(), sid: sid.clone() }]);
    assert_eq!(std::fs::read(folder.join("huragok.db")).unwrap(), b"the database", "this account's to read");
    let list = permissions(&folder);
    assert!(list.contains("NT AUTHORITY\\SYSTEM:(OI)(CI)(F)"), "{list}");
    assert!(!list.contains("Authenticated Users") && !list.contains("DENY") && !list.contains("(I)"), "nothing of the old list, nothing inherited: {list}");
    assert!(!list.contains("Administrators"), "the administrators taken out again: {list}");
    let database = permissions(&folder.join("huragok.db"));
    assert!(!database.contains("Authenticated Users") && !database.contains("DENY") && !database.contains("Administrators"), "the database inside too: {database}");
    assert!(database.contains("NT AUTHORITY\\SYSTEM:(I)(F)"), "inherited from the folder: {database}");
    remove(&folder);
}

/// What the hands-on takeover test met (24 December 2026): the folder opens, but files and a folder in it have a
/// protected list of their own that lets this account nothing (SYSTEM alone; as their owner this test can still change
/// it back), a hidden one among them.
#[cfg(windows)]
fn with_files_of_their_own(name: &str) -> PathBuf {
    let folder = folder(name);
    let consoles = folder.join("consoles");
    std::fs::create_dir_all(&consoles).unwrap();
    std::fs::write(consoles.join("server-1.log"), b"a console").unwrap();
    std::fs::write(folder.join(".hidden"), b"hidden").unwrap();
    let hidden = std::process::Command::new("attrib").arg("+H").arg(folder.join(".hidden")).output().unwrap();
    assert!(hidden.status.success());
    for shut in [folder.join("huragok.db"), folder.join(".hidden"), consoles.join("server-1.log")] {
        icacls(&shut, &["/inheritance:r", "/grant:r", "*S-1-5-18:F"]);
    }
    // The folder in it lets this account list it, but by a protected list of its own too
    let sid = process::user_sid().unwrap();
    icacls(&consoles, &["/inheritance:r", "/grant:r", &format!("*{sid}:(OI)(CI)RX"), "*S-1-5-18:(OI)(CI)F"]);
    folder
}

/// The test's files given back to it (each list made to inherit again, as their owner) and taken away.
#[cfg(windows)]
fn put_back(folder: &Path) {
    let _ = std::process::Command::new("icacls").arg(folder).args(["/reset", "/T", "/C", "/Q"]).output();
    remove(folder);
}

/// The hands-on takeover test's finding (24 December 2026): a grant with inheritance flags and `/T` set nothing on a
/// file with a protected list of its own, so the folder opened and none of its files did. The administrator's steps for
/// real on such files: every file and folder in it opens for this account, inherits the folder's list (this account and
/// SYSTEM), and is this account's own.
#[cfg(windows)]
#[test]
fn files_with_a_list_of_their_own_are_reached_and_every_one_opens() {
    let folder = with_files_of_their_own("own-lists");
    if administrator_got_in(std::fs::File::open(folder.join("huragok.db")).is_ok(), "a file that lets only SYSTEM in opens") {
        return put_back(&folder);
    }
    let before = service::places::look_in(&folder);
    assert_eq!((before.looked, before.shut), (5, 3), "the folder, consoles and three shut files: {before:?}");
    let named: Vec<String> = before.first.iter().map(|(path, _)| path.strip_prefix(&folder).unwrap().display().to_string()).collect();
    assert_eq!(named, [".hidden", "huragok.db", r"consoles\server-1.log"]);
    let sid = process::user_sid().unwrap();
    let mut tools = Tools::new();
    tools.effect = Box::new(for_real);
    let (said, ended) = take_over(&folder, &sid, &mut tools);
    ended.unwrap_or_else(|why| panic!("{why}; said: {said:?}"));
    assert_eq!(said[2], format!("{} opens for this account now, and so does everything in it (5 files and folders)", folder.display()));
    assert!(service::places::look_in(&folder).all());
    for (file, bytes) in [("huragok.db", &b"the database"[..]), (".hidden", b"hidden"), (r"consoles\server-1.log", b"a console")] {
        assert_eq!(std::fs::read(folder.join(file)).unwrap(), bytes, "{file}");
        let list = permissions(&folder.join(file));
        assert!(list.contains("NT AUTHORITY\\SYSTEM:(I)(F)") && !list.contains("Administrators"), "{file} inherits the folder's list: {list}");
        assert_eq!(list.lines().filter(|line| line.contains(":(")).count(), 2, "this account and SYSTEM alone: {list}");
    }
    let consoles = permissions(&folder.join("consoles"));
    assert!(!consoles.contains("(RX)") && consoles.contains("(I)(OI)(CI)(F)"), "the folder in it too: {consoles}");
    put_back(&folder);
}

/// Never the tools' word alone: the administrator's side ends with every tool's 0 (as icacls does with `/C` after
/// "Failed processing 6 files") and nothing changed. This account's own look finds the files still shut and names them;
/// the folder isn't made private, and the command doesn't carry on.
#[cfg(windows)]
#[test]
fn files_still_shut_after_the_tools_said_yes_are_named_and_nothing_carries_on() {
    let folder = with_files_of_their_own("tools-said-yes");
    if administrator_got_in(std::fs::File::open(folder.join("huragok.db")).is_ok(), "a file that lets only SYSTEM in opens") {
        return put_back(&folder);
    }
    let list_before = permissions(&folder);
    let sid = process::user_sid().unwrap();
    let mut tools = Tools::new(); // every tool "works", and changes nothing
    let (said, ended) = take_over(&folder, &sid, &mut tools);
    let why = ended.unwrap_err();
    assert!(why.starts_with(&format!("this account still can't open 3 of the files and folders in {} (", folder.display())), "{why}");
    assert!(why.contains(r".hidden, huragok.db, consoles\server-1.log: Access is denied."), "the first few named, with Windows' words: {why}");
    assert!(why.contains("It wasn't made private") && why.contains("run the line below"), "{why}");
    assert_eq!(said.len(), 2, "never said to open: {said:?}");
    assert_eq!(permissions(&folder), list_before, "never made private");
    put_back(&folder);
}

/// The line for doing it by hand (`places::by_hand`) works on such a folder: run for real by Windows' own Command
/// Prompt, all but its `takeown` (it needs an administrator, and this test owns the files already), naming this
/// account as the line does. One line, to paste.
#[cfg(windows)]
#[test]
fn the_line_for_doing_it_by_hand_reaches_files_with_a_list_of_their_own() {
    use std::os::windows::process::CommandExt;
    let folder = with_files_of_their_own("by-hand");
    let line = service::places::by_hand(&folder, &service::places::account_shown());
    assert!(!line.contains('\n') && line.starts_with("takeown /F "), "one line");
    assert!(!line.contains("/C"), "never /C: icacls ends with 0 after a failure, and && would carry on");
    let (_, rest) = line.split_once(" >nul && ").unwrap();
    let out = std::process::Command::new("cmd").arg("/C").raw_arg(rest).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let opens = service::places::look_in(&folder);
    assert!(opens.all() && opens.looked == 5, "{opens:?}");
    for file in ["huragok.db", ".hidden", r"consoles\server-1.log"] {
        let list = permissions(&folder.join(file));
        assert!(list.contains("NT AUTHORITY\\SYSTEM:(I)(F)") && !list.contains("Administrators"), "{file}: {list}");
    }
    let top = permissions(&folder);
    assert!(top.contains("NT AUTHORITY\\SYSTEM:(OI)(CI)(F)") && !top.contains("Administrators") && !top.contains("(I)"), "{top}");
    put_back(&folder);
}

/// Taken over, a folder that still won't open for this account (a rule of Windows' own denying it) is the failure, and
/// it's never made private.
#[cfg(windows)]
#[test]
fn a_folder_that_still_wont_open_after_it_was_taken_over_is_said_and_left() {
    let folder = folder("still-shut");
    let sid = process::user_sid().unwrap();
    icacls(&folder, &["/deny", &format!("*{sid}:(OI)(CI)(RD)")]);
    if administrator_got_in(std::fs::read_dir(&folder).is_ok(), "a folder this account is denied listing lists") {
        icacls(&folder, &["/remove:d", &format!("*{sid}")]);
        return remove(&folder);
    }
    // The administrator's side: let in to look (the deny lifted, as the administrators' own entry lets them), then a
    // rule of Windows' own denying this account again once the tools have run
    let mut tools = Tools::new();
    let (target, me) = (folder.clone(), sid.clone());
    tools.effect = Box::new(move |call| {
        if call.args.iter().any(|arg| arg == "*S-1-5-32-544:F") {
            icacls(&target, &["/remove:d", &format!("*{me}")]);
        }
        if call.args.iter().any(|arg| arg == "/setowner") {
            icacls(&target, &["/deny", &format!("*{me}:(OI)(CI)(RD)")]);
        }
        Ran { ok: true, said: String::new() }
    });
    let (said, ended) = take_over(&folder, &sid, &mut tools);
    let why = ended.unwrap_err();
    assert!(why.contains("still can't be opened by this account after it was taken over"), "{why}");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(permissions(&folder).contains("DENY"), "left as it was");
    icacls(&folder, &["/remove:d", &format!("*{sid}")]);
    remove(&folder);
}

/// A folder the administrator can't look into even once let in (a deny of its own): what's in it can't be checked for
/// links, so nothing that goes into folders runs, and the administrators' entry is taken out again.
#[cfg(windows)]
#[test]
fn a_folder_the_administrator_cant_look_through_is_never_taken_over() {
    let folder = folder("unlookable");
    let sid = process::user_sid().unwrap();
    let icacls = |args: &[&str]| assert!(std::process::Command::new("icacls").arg(&folder).args(args).output().unwrap().status.success());
    icacls(&["/deny", &format!("*{sid}:(OI)(CI)(RD)")]);
    if administrator_got_in(std::fs::read_dir(&folder).is_ok(), "a folder this account is denied listing lists") {
        icacls(&["/remove:d", &format!("*{sid}")]);
        return remove(&folder);
    }
    let mut tools = Tools::new(); // the administrator's tools "work", and change nothing
    let (said, ended) = take_over(&folder, &sid, &mut tools);
    let why = ended.unwrap_err();
    assert!(why.contains("even as the administrator"), "{why}");
    assert_eq!(said.len(), 1, "only that Windows would ask: {said:?}");
    let shown = folder.to_string_lossy().into_owned();
    let lines = tools.lines();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], Call::new("takeown", &["/F", &shown, "/A"]).line(), "that folder alone, never /R");
    assert_eq!(lines[1], Call::new("icacls", &[&shown, "/grant", "*S-1-5-32-544:F", "/Q"]).line());
    assert_eq!(lines[2], Call::new("icacls", &[&shown, "/remove:g", "*S-1-5-32-544", "/Q"]).line(), "let out again");
    icacls(&["/remove:d", &format!("*{sid}")]);
    remove(&folder);
}

/// A junction made with Windows' own `mklink /J`, `link` pointing at `target`.
#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let out = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(target).output().unwrap();
    assert!(out.status.success(), "mklink /J: {}", String::from_utf8_lossy(&out.stdout));
}

/// A link anywhere in the folder (here a junction, two folders down, to a folder outside it): `takeown /R` and
/// `icacls /T` follow links (checked 24 December 2026), so taking it over would hand over what it points at too, with
/// the administrator's rights. Refused before any tool runs; nothing in it or outside it changed.
#[cfg(windows)]
#[test]
fn a_link_in_the_folder_refuses_the_take_over_before_any_tool_runs() {
    let folder = folder("link");
    let outside = folder.parent().unwrap().join("somewhere else");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("theirs.txt"), b"not the folder's").unwrap();
    let deeper = folder.join("consoles").join("old");
    std::fs::create_dir_all(&deeper).unwrap();
    junction(&deeper.join("linked"), &outside);
    let (before, outside_before) = (permissions(&folder), permissions(&outside.join("theirs.txt")));
    let mut tools = Tools::new();
    let (said, ended) = take_over(&folder, SID, &mut tools);
    let why = ended.unwrap_err();
    assert!(why.contains("linked is a link to another place") && why.contains("so nothing was taken over"), "{why}");
    assert_eq!(tools.prompts, 1, "found by the administrator's side");
    assert!(tools.lines().is_empty(), "no tool ran: {:?}", tools.lines());
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!((permissions(&folder), permissions(&outside.join("theirs.txt"))), (before, outside_before));
    // The folder itself a junction: refused the same way
    let mut tools = Tools::new();
    let (_, ended) = take_over(&deeper.join("linked"), SID, &mut tools);
    assert!(ended.unwrap_err().contains("is a link to another place"));
    assert!(tools.lines().is_empty(), "no tool ran: {:?}", tools.lines());
    let _ = std::fs::remove_dir(deeper.join("linked")); // the junction alone, never what it points at
    assert!(outside.join("theirs.txt").exists());
    remove(&folder);
}
