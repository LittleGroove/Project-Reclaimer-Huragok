//! The install commands (D11, D14): `install`, `uninstall`, `autostart`, `move-data` and `move-servers`, over the
//! `install` crate. Each says what it did, line by line; in a terminal, `install` asks what the command line didn't
//! say (where the servers folder is, whether Huragok starts by itself), and `uninstall` asks before the data.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use install::Start;
use install::autostart::{BootRefused, LOGIN_INSTEAD};
use install::layout::Layout;
use install::setup::{self, Plan};
use service::ipc::{self, Request};
use service::places::{self, DataFolder};
use service::say::printable;

use crate::takeover::tools;
use crate::{Args, DONE, FAILED, USAGE};

/// The environment, as the entries read it.
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Whether `start` is the default data folder.
fn is_default(args: &Args, start: &Path) -> bool {
    args.data.is_none() || places::same_place(&places::plain(start), &places::plain(&places::default_data()))
}

/// The plan for this install, from the command line. `switching`: it's `install`, which may turn a portable copy
/// into an installed program or the other way (D20), bringing the data along.
fn plan(args: &Args, start: &Path, switching: bool) -> Result<Plan, String> {
    let layout = Layout::here();
    let autostart = match &args.autostart {
        Some(word) => {
            let start = Start::parse(word).ok_or_else(|| format!("--autostart {word}: it's {}", Start::words(layout.system).replace('|', ", ")))?;
            // At boot isn't Windows' (decided 24 December 2026): refused before anything is made
            if !start.offered(layout.system) {
                return Err(format!("--autostart {word}: {}", install::NO_BOOT_ON_WINDOWS));
            }
            Some(start)
        }
        None => None,
    };
    let this = std::env::current_exe().ok();
    // A portable copy's data folder (found in the program's folder, or named): its own program, wherever this runs from
    let portable_program = setup::portable_program_of(start, layout.system);
    let base = Plan {
        program: layout.program_in(args.program.as_deref()),
        layout: layout.clone(),
        start: start.to_path_buf(),
        default: is_default(args, start),
        data_to: args.data_folder.clone(),
        servers_to: args.servers_folder.clone(),
        autostart,
        portable: false,
        bring_from: None,
    };
    if args.portable && switching {
        // Run from a folder of its own (--folder, or --program's, or the one it's in), everything inside it; the data
        // it ran with comes along
        let program = match (&args.folder, &args.program, &this) {
            (Some(folder), _, _) => setup::portable_program(&places::plain(folder), layout.system),
            (None, Some(folder), _) => folder.join(install::layout::program_name(layout.system)),
            (None, None, Some(this)) => this.clone(),
            (None, None, None) => return Err("couldn't find its own program".into()),
        };
        let data = setup::portable_data(&program);
        let from = places::resolve(start);
        let bring_from = (!places::same_place(&places::plain(&from), &places::plain(&data))).then_some(from);
        return Ok(Plan { program, start: data, default: false, portable: true, bring_from, ..base });
    }
    if let Some(program) = portable_program {
        if switching {
            // A portable copy installed as a program: its data comes along to the installed place
            let installed = places::default_data();
            return Ok(Plan { start: installed, default: true, bring_from: Some(start.to_path_buf()), ..base });
        }
        return Ok(Plan { program, default: false, portable: true, ..base });
    }
    Ok(base)
}

/// Asks in the terminal; the answer, or `default` for an empty one (or none: the input closed).
pub(crate) fn ask(question: &str, default: &str) -> String {
    print!("{question} [{default}]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        println!();
        return default.to_string();
    }
    let answer = line.trim();
    if answer.is_empty() { default.to_string() } else { answer.to_string() }
}

/// Questions only when someone is there to answer them.
fn asking(args: &Args) -> bool {
    !args.yes && std::io::stdin().is_terminal()
}

/// Asks before the user's account is changed (decided 2 December 2026; on Windows only ever to take back "Log on as a
/// batch job" an earlier copy gave), the question in plain words: in a terminal, yes or no (no on Enter); `--yes` says
/// yes for unattended use; with nobody to answer, no, and nothing changes.
fn confirm_account(args: &Args) -> impl FnMut(&str) -> bool + '_ {
    move |question: &str| {
        if args.yes {
            println!("{}", crate::edit::answered(question, "yes (--yes)"));
            return true;
        }
        if !std::io::stdin().is_terminal() {
            println!("{}", crate::edit::answered(question, "Nobody is here to answer, so nothing about your account is changed: run it in a terminal to be asked, or add --yes"));
            return false;
        }
        println!("{}", printable(question));
        matches!(ask("  Yes or no", "no").to_lowercase().as_str(), "y" | "yes")
    }
}

/// When starting at boot can't be set up on macOS (its administrator prompt turned down): why, plainly, then at login
/// offered instead, `[yes]/no` with yes on Enter; `--yes` takes it; with nobody to answer, nothing more is changed and
/// how is said.
fn login_instead(args: &Args) -> impl FnMut(&BootRefused) -> bool + '_ {
    move |refused: &BootRefused| {
        println!("{}", printable(&refused.said()));
        println!("{}", printable(&refused.recommend()));
        if args.yes {
            println!("{}", crate::edit::answered(LOGIN_INSTEAD, "yes (--yes)"));
            return true;
        }
        if !std::io::stdin().is_terminal() {
            println!("{}", crate::edit::answered(LOGIN_INSTEAD, "Nobody is here to answer, so nothing more is changed: `huragok autostart login` does it"));
            return false;
        }
        print!("{LOGIN_INSTEAD} [yes]/no: ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
            println!();
            return true;
        }
        !matches!(line.trim().to_lowercase().as_str(), "n" | "no")
    }
}

fn say_lines(lines: &[String]) {
    for line in lines {
        println!("{}", printable(line));
    }
}

/// The first launch (D20): when this program isn't installed and has no data anywhere, the window asks how it should
/// run, and that's carried out as `install` (or `install --portable --folder`) would. A portable folder holding the
/// Python Huragok is offered for taking over there, in place (decided 2026-12-22). Put somewhere else than where it
/// runs from (the installed place, or the portable folder picked), the copy put there is started and this one ends, so
/// Huragok runs from where it was put. The data folder it runs with now, if it asked; `Err` with the exit code when the
/// host said "not now", it couldn't be done, or the copy put elsewhere was started.
pub(crate) fn first_launch() -> Result<Option<DataFolder>, u8> {
    let Ok(this) = std::env::current_exe() else { return Ok(None) };
    let layout = Layout::here();
    if !setup::first_launch(&layout, &this) {
        return Ok(None);
    }
    let shown = |path: &Path| path.display().to_string();
    // The Python Huragok on this machine (D25), found before anything is asked: its servers folder is the one offered;
    // one in the folder this program is in is the one offered for portable, to be taken over there
    let here = setup::portable_root(&this);
    let python_here = takeover::python::Python::open(&here).ok().map(|python| python.home);
    let python = python_here.clone().or_else(|| takeover::found(&takeover::item::Places::here()).into_iter().next());
    let mut quiet = crate::takeover::Real::new(Box::new(|_| {}));
    let looked = python.as_ref().and_then(|folder| takeover::look(&DataFolder::new(&places::default_data()), folder, &mut quiet).ok());
    let python_servers = looked.as_ref().filter(|plan| plan.done.is_none()).and_then(|plan| plan.servers_folder.clone());
    let places = gui::first::Places {
        program: shown(&layout.program()),
        data: shown(&layout.data),
        servers: shown(python_servers.as_deref().unwrap_or(&layout.servers)),
        portable_folder: shown(&here),
        portable_servers: python_servers.as_deref().map(shown).unwrap_or_default(),
        // On Windows starting by itself is at login only (decided 24 December 2026): at boot isn't offered
        boot: Start::Boot.offered(layout.system),
        at_boot: install::autostart::mac_at_boot_said(layout.system).map(str::to_string),
    };
    let choice = match gui::first::ask(places) {
        Ok(Some(choice)) => choice,
        Ok(None) => return Err(DONE),
        Err(why) => {
            eprintln!("{why}");
            return Err(FAILED);
        }
    };
    let portable = choice.way == gui::first::Way::Portable;
    let program = if portable { setup::portable_program(&places::plain(Path::new(&choice.folder)), layout.system) } else { layout.program() };
    let plan = Plan {
        start: if portable { setup::portable_data(&program) } else { places::default_data() },
        program,
        default: !portable,
        data_to: None,
        servers_to: Some(PathBuf::from(&choice.servers)),
        // Installed or portable alike (decided 2 December 2026); only a choice this system offers
        autostart: Start::parse(&choice.start).filter(|start| start.offered(layout.system)),
        portable,
        bring_from: None,
        layout,
    };
    let mut plan = plan;
    let data = plan.data();
    // The Python Huragok to offer taking over from (D25): the one in the portable folder picked (taken over there, its
    // files archived in the folder), or the one found on this machine. Offered before anything is made; nothing is done
    // without a yes
    let in_folder = portable.then(|| takeover::python::Python::open(&setup::portable_root(&plan.program)).ok()).flatten();
    let offered_python = match &in_folder {
        Some(python) => takeover::look(&data, &python.home, &mut quiet).ok(),
        None => looked.and_then(|found| takeover::look(&data, &found.python, &mut quiet).ok().or(Some(found))),
    };
    let take = match offered_python.filter(|plan| plan.done.is_none()) {
        Some(found) => match gui::first::offer_takeover(offered(&found)) {
            Ok(gui::first::Answer::TakeOver) => Some((found.python, takeover::Answers::default())),
            Ok(gui::first::Answer::Merge { discord }) => {
                Some((found.python, takeover::Answers { choice: Some(takeover::Choice::Merge), discord_anyway: discord }))
            }
            Ok(gui::first::Answer::SetAside) => {
                Some((found.python, takeover::Answers { choice: Some(takeover::Choice::SetAside), discord_anyway: false }))
            }
            Ok(_) if in_folder.is_some() => {
                // A portable copy beside a live Python Huragok, in its own folder, would only be refused: nothing is made
                told_in_a_window(
                    "Huragok: the first start",
                    "Nothing was made: the folder picked holds the Python Huragok, which goes on as it is. Pick another folder, or take it over.",
                );
                return Err(DONE);
            }
            Ok(_) => None,
            Err(why) => {
                eprintln!("{why}");
                None
            }
        },
        None => None,
    };
    // Taking over, starting by itself waits until it's done: on Linux and macOS it shares the Python item's name, and
    // started now it would run beside the Python Huragok
    let start_after = if take.is_some() { plan.autostart.take() } else { None };
    // Nothing about the account is changed from here: the window asked nothing (a first start has no earlier copy's
    // right to give back). At boot refused on macOS: said in a window of its own, with at login offered by a button
    let mut instead = |refused: &BootRefused| match gui::first::login_instead(&refused.said(), &refused.recommend()) {
        Ok(yes) => yes,
        Err(why) => {
            eprintln!("{why}");
            false
        }
    };
    match setup::install(&plan, &this, &mut tools(), &env, &mut |_| false, &mut instead) {
        Ok(lines) => {
            for line in lines {
                data.note_startup(&format!("HRGK first start: {line}"));
            }
        }
        Err(why) => {
            data.note_startup(&format!("HRGK the first start couldn't be done: {why}"));
            eprintln!("{why}");
            told_in_a_window("Huragok: the first start", &format!("The first start couldn't be done: {why}"));
            return Err(FAILED);
        }
    }
    let data = DataFolder::new(&places::resolve(&plan.start));
    if let Some((folder, answers)) = take {
        let taken = take_over_in_a_window(&data, &folder, answers);
        if taken && let Some(start) = start_after.filter(|start| *start != Start::Off) {
            let mut autostart = plan.autostart(&env);
            match autostart.set_or_login(start, &mut tools(), &mut |_| false, &mut instead) {
                Ok((_, lines)) => lines.iter().for_each(|line| data.note_startup(&format!("HRGK first start: {line}"))),
                Err(why) => {
                    data.note_startup(&format!("HRGK first start: starting by itself wasn't set up: {why}"));
                    // Python's start at login is off now: nothing starts either Huragok by itself until this is set
                    told_in_a_window(
                        "Huragok: starting by itself",
                        &format!(
                            "Starting by itself wasn't set up: {why} Nothing starts Huragok by itself now, so after a restart it waits to be opened: `huragok autostart {}` in a terminal sets it.",
                            start.word()
                        ),
                    );
                }
            }
        }
    }
    // Put somewhere else than here: that copy is the one that runs from now on (the rule for every program:
    // "installs itself and starts the installed copy"); its window opens and this one ends
    if !places::same_place(&places::plain(&plan.program), &places::plain(&this)) {
        let mut command = std::process::Command::new(&plan.program);
        command.arg("gui").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        process::keep_own_handles();
        match crate::detached(&mut command) {
            Ok(_) => return Err(DONE),
            Err(error) => data.note_startup(&format!("HRGK first start: couldn't open {} ({error}): this copy's window opens instead", plan.program.display())),
        }
    }
    Ok(Some(data))
}

/// Says `why` something wasn't done in a window of its own, with a button to close it: the first start runs with no
/// terminal, and its failures went only to the startup log, so a Mac whose at boot couldn't be set up was left with
/// nothing starting Huragok by itself and nobody told (the pre-release audit's should-fix 3).
fn told_in_a_window(title: &str, why: &str) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(gui::first::Step::Done(Err(why.to_string())));
    drop(tx);
    if let Err(error) = gui::first::progress(title, Vec::new(), rx) {
        eprintln!("{error}");
    }
}

/// A takeover from the Python Huragok that stopped half way (D25), as the window opens: offered to be finished or
/// undone, as the host says; until then neither Huragok looks after the servers by itself (they keep running).
pub(crate) fn interrupted_takeover(data: &DataFolder) {
    let Some(journal) = service::handover::read_journal(data) else { return };
    let Some(folder) = journal.get("python").and_then(|p| p.as_str()).map(PathBuf::from) else { return };
    let mut quiet = crate::takeover::Real::new(Box::new(|_| {}));
    let mut found = match takeover::look(data, &folder, &mut quiet) {
        Ok(plan) => offered(&plan),
        Err(why) => gui::first::Found { found: format!("The Python Huragok in {}: {why}", folder.display()), ..gui::first::Found::default() },
    };
    found.resume = true;
    found.refused = None;
    match gui::first::offer_takeover(found) {
        Ok(gui::first::Answer::TakeOver) => {
            take_over_in_a_window(data, &folder, takeover::Answers::default());
        }
        Ok(gui::first::Answer::Merge { discord }) => {
            take_over_in_a_window(data, &folder, takeover::Answers { choice: Some(takeover::Choice::Merge), discord_anyway: discord });
        }
        Ok(gui::first::Answer::SetAside) => {
            take_over_in_a_window(data, &folder, takeover::Answers { choice: Some(takeover::Choice::SetAside), discord_anyway: false });
        }
        Ok(gui::first::Answer::Undo) => undo_in_a_window(data, &folder),
        Ok(gui::first::Answer::NotNow) => {}
        Err(why) => eprintln!("{why}"),
    }
}

/// Says in a window of its own why Huragok didn't open (opened from the desktop, nobody reads its terminal).
pub(crate) fn refused_in_a_window(title: &str, why: &str) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(gui::first::Step::Done(Err(why.to_string())));
    if let Err(error) = gui::first::progress(title, Vec::new(), rx) {
        eprintln!("{error}");
    }
}

/// Gives the servers back to the Python Huragok, its lines shown in a window as they come.
fn undo_in_a_window(data: &DataFolder, folder: &Path) {
    let (tx, rx) = std::sync::mpsc::channel();
    let data_for = data.clone();
    let work = std::thread::spawn(move || {
        let said = tx.clone();
        let mut world = crate::takeover::Real::new(Box::new(move |line| {
            let _ = said.send(gui::first::Step::Said(line.to_string()));
        }));
        let ended = match takeover::undo(&data_for, &mut world) {
            Ok(_) => Ok("Given back: the Python Huragok looks after the servers again".to_string()),
            Err(stopped) => Err(stopped.to_string()),
        };
        let _ = tx.send(gui::first::Step::Done(ended));
    });
    let after = vec![format!("`huragok takeover \"{}\"` takes over from it again", folder.display())];
    if let Err(why) = gui::first::progress("Huragok: giving the servers back to the Python Huragok", after, rx) {
        eprintln!("{why}");
    }
    let _ = work.join();
}

/// The takeover's look, as the first start's offer shows it.
fn offered(plan: &takeover::Plan) -> gui::first::Found {
    gui::first::Found {
        found: plan.found(),
        steps: plan.steps.clone(),
        notes: plan.notes.clone(),
        refused: plan.refused.clone(),
        resume: plan.resume,
        going_back: Vec::new(),
        asks: plan.asks.clone(),
        discord_asks: plan.discord_asks.clone(),
    }
}

/// Takes over from the Python Huragok in `folder` (with the host's answers: their choice for a database of its own,
/// D49, and whether the Python bot's Discord records come into a merge), its lines shown in a window as they come:
/// whether it was taken over. Closing the window early never stops it.
fn take_over_in_a_window(data: &DataFolder, folder: &Path, answers: takeover::Answers) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let (data_for, folder_for) = (data.clone(), folder.to_path_buf());
    let work = std::thread::spawn(move || {
        let said = tx.clone();
        let mut world = crate::takeover::Real::new(Box::new(move |line| {
            let _ = said.send(gui::first::Step::Said(line.to_string()));
        }));
        let result = takeover::take_over_answered(&data_for, Some(&folder_for), &mut world, answers);
        let ended = match &result {
            Ok(_) => Ok("Taken over: this Huragok looks after the servers now".to_string()),
            Err(stopped) => Err(stopped.to_string()),
        };
        let _ = tx.send(gui::first::Step::Done(ended));
        result.is_ok()
    });
    let going_back = takeover::going_back(folder);
    if let Err(why) = gui::first::progress("Huragok: taking over from the Python Huragok", going_back, rx) {
        eprintln!("{why}");
    }
    work.join().unwrap_or(false)
}

/// `huragok install`.
pub(crate) fn install_command(args: &Args, start: &Path) -> u8 {
    if args.words.len() > 1 {
        eprintln!("install takes options only (`huragok help`)");
        return USAGE;
    }
    let mut plan = match plan(args, start, true) {
        Ok(plan) => plan,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    let this = match std::env::current_exe() {
        Ok(this) => this,
        Err(error) => {
            eprintln!("couldn't find its own program: {error}");
            return FAILED;
        }
    };
    // A portable folder holding the Python Huragok (decided 2026-12-22): made portable there, taking over from it
    if plan.portable
        && let Ok(python) = takeover::python::Python::open(&setup::portable_root(&plan.program))
    {
        return take_over_in_place(args, plan, &this, &python.home);
    }
    // Switching between installed and portable: the data comes along, and where the servers go is worked out from it
    let switching = plan.bring_from.as_deref().is_some_and(|from| from.join(places::DATABASE).is_file());
    if asking(args) {
        println!("Setting up Huragok {} (Enter keeps what's in brackets)", env!("CARGO_PKG_VERSION"));
        if plan.servers_to.is_none() && !switching {
            let mut now = setup::servers_folder(&plan.data(), &plan.layout);
            if plan.portable && !plan.data().database().exists() {
                now = setup::portable_servers(&plan.program);
            }
            let answer = ask("Where the servers are (each server a folder in it)", &now.to_string_lossy());
            plan.servers_to = Some(PathBuf::from(answer));
        }
        // Beside the Python Huragok's start-at-login item (the same names on macOS and Linux), starting by itself waits
        // for the takeover: nothing asked now that couldn't be done, the install says what to run after it
        if plan.autostart.is_none() && plan.autostart(&env).python_in_the_way().is_some() {
            plan.autostart = Some(Start::recommended(plan.layout.system));
        } else if plan.autostart.is_none() {
            ask_autostart(&mut plan);
        }
    }
    let mut confirm = confirm_account(args);
    // From the installed copy's data to a portable folder: the installed copy is taken away after (a fix of
    // 2026-12-23: its program, PATH entry and shortcut were left pointing at data that had moved away)
    let from_installed = plan.portable
        && switching
        && plan.bring_from.as_deref().is_some_and(|from| places::same_place(&places::plain(from), &places::plain(&places::resolve(&places::default_data()))));
    match setup::install(&plan, &this, &mut tools(), &env, &mut confirm, &mut login_instead(args)) {
        Ok(mut lines) => {
            if from_installed {
                lines.extend(setup::retire_installed(&plan.layout, &this, &mut tools(), &env, &mut confirm_account(args)));
            }
            say_lines(&lines);
            DONE
        }
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}

/// Asks whether Huragok starts by itself, the recommended choice offered first and taken by default unless something
/// else is set already: at boot on macOS and Linux (D18), at login on Windows, where at boot isn't offered (decided
/// 24 December 2026); installed or portable alike (decided 2026-12-22).
fn ask_autostart(plan: &mut Plan) {
    let system = plan.layout.system;
    let now = plan.autostart(&env).state(&mut tools());
    // A task at boot an earlier copy made (Windows) isn't kept: at login is offered in its place
    let default = if now == Start::Off || !now.offered(system) { Start::recommended(system) } else { now };
    println!("Huragok can start by itself:");
    for start in Start::choices(system) {
        println!("  {:<5}  {}", start.word(), start.means(system));
    }
    if let Some(mac) = install::autostart::mac_at_boot_said(system) {
        println!("{}", printable(mac));
    }
    let choices: Vec<&str> = Start::choices(system).iter().map(|start| start.word()).collect();
    let listed = match choices.split_last() {
        Some((last, first)) if !first.is_empty() => format!("{} or {last}", first.join(", ")),
        _ => choices.join(""),
    };
    loop {
        let answer = ask(&format!("Start it by itself: {listed}"), default.word());
        match Start::parse(&answer) {
            Some(start) if start.offered(system) => {
                plan.autostart = Some(start);
                break;
            }
            Some(_) => println!("  {}", printable(install::NO_BOOT_ON_WINDOWS)),
            None => println!("  it's {listed}"),
        }
    }
}

/// `huragok install --portable --folder <the Python Huragok's folder>` (decided 2026-12-22: the install pointed
/// at an old Huragok folder builds a portable install there and takes over from it): what taking over
/// would do is said, and with the host's yes a portable Huragok is made in that folder (its data in `huragok-data`, its
/// servers folder the Python Huragok's, used where it is, nothing brought from another install) and takes over from
/// there: the takeover's every step and safety, its last step archiving the Python files in the folder for the host to
/// delete by hand. Starting by itself is set once it's taken over. A no changes nothing.
fn take_over_in_place(args: &Args, mut plan: Plan, this: &Path, folder: &Path) -> u8 {
    let data = plan.data();
    let mut world = crate::takeover::Real::terminal();
    let look = match takeover::look(&data, folder, &mut world) {
        Ok(look) => look,
        Err(why) => {
            eprintln!("{}", printable(&why));
            return FAILED;
        }
    };
    println!(
        "{} holds the Python Huragok: Huragok can be made portable in it and take over from it, its servers used where they are and its files archived in the folder for you to delete by hand",
        folder.display()
    );
    for line in crate::takeover::plan_lines(&look) {
        println!("{}", printable(&line));
    }
    if look.refused.is_some() {
        println!("Nothing was changed.");
        return FAILED;
    }
    let choice = match &look.asks {
        Some(question) => match crate::takeover::chosen(args, question) {
            Some(choice) => Some(choice),
            None => return DONE,
        },
        None if !crate::takeover::agreed(args, "Make Huragok portable in this folder and take over from the Python Huragok?") => {
            println!("Nothing was changed.");
            return DONE;
        }
        None => None,
    };
    let discord_anyway = match &look.discord_asks {
        Some(question) if choice == Some(takeover::Choice::Merge) => crate::takeover::discord_too(args, question),
        _ => false,
    };
    if asking(args) && plan.autostart.is_none() {
        ask_autostart(&mut plan);
    }
    // Its own portable Huragok, the Python Huragok's servers where they are; starting by itself once it's taken over (on
    // Linux and macOS it shares the Python item's name, and started now it would run beside the Python Huragok)
    plan.bring_from = None;
    plan.servers_to = look.servers_folder.clone();
    let start_after = plan.autostart.take();
    match setup::install(&plan, this, &mut tools(), &env, &mut |_| false, &mut |_| false) {
        Ok(lines) => say_lines(&lines),
        Err(why) => {
            eprintln!("{}", printable(&why));
            return FAILED;
        }
    }
    let taken = takeover::take_over_answered(&data, Some(folder), &mut world, takeover::Answers { choice, discord_anyway });
    let code = crate::takeover::ended(taken);
    if code != DONE {
        return code;
    }
    if let Some(start) = start_after.filter(|start| *start != Start::Off) {
        let mut autostart = plan.autostart(&env);
        match autostart.set_or_login(start, &mut tools(), &mut confirm_account(args), &mut login_instead(args)) {
            Ok((_, lines)) => say_lines(&lines),
            Err(why) => println!(
                "Starting by itself wasn't set up: {} Nothing starts Huragok by itself now: `huragok autostart {}` sets it",
                printable(&why),
                start.word()
            ),
        }
    }
    println!("Open it from {} from now on", plan.program.display());
    DONE
}

/// Stops Huragok for this data folder if it runs (the servers keep running): whether it's stopped.
fn stop_first(data: &DataFolder) -> bool {
    if !service::lock::held(data) {
        return true;
    }
    // Its process too, never only its lock: the program it runs from is the one taken away next (2026-12-23)
    let running = crate::service_process(data);
    match ipc::ask(data, &Request::Stop, ipc::ANSWER_WAIT) {
        Ok(reply) => println!("{}", printable(&reply.message)),
        Err(unanswered) => {
            eprintln!("Huragok is running but didn't answer ({unanswered}): stop it first");
            return false;
        }
    }
    match crate::wait_stopped(data, running) {
        Ok(()) => true,
        Err(why) => {
            eprintln!("{why}");
            false
        }
    }
}

/// `huragok uninstall`.
pub(crate) fn uninstall_command(args: &Args, start: &Path, data: &DataFolder) -> u8 {
    let plan = match plan(args, start, false) {
        Ok(plan) => plan,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    let this = std::env::current_exe().unwrap_or_default();
    if !stop_first(data) {
        return FAILED;
    }
    let remove_data = if args.remove_data {
        true
    } else if args.keep_data || !asking(args) || !data.root().exists() {
        false
    } else {
        let question = format!(
            "Remove the data folder {} too (players, bans, stats, settings; the servers folder is never removed)? y or n",
            data.root().display()
        );
        matches!(ask(&question, "n").to_lowercase().as_str(), "y" | "yes")
    };
    let done = setup::uninstall(&plan, &this, &mut tools(), &env, remove_data, &mut confirm_account(args));
    say_lines(&done.said);
    // A step that couldn't be done exits 1, so a script can tell (the audit of 7 December 2026, G15)
    if done.failed { FAILED } else { DONE }
}

/// `huragok autostart [off|login|boot] [--show]` (at boot only on macOS and Linux).
pub(crate) fn autostart_command(args: &Args, start: &Path) -> u8 {
    let plan = match plan(args, start, false) {
        Ok(plan) => plan,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    let system = plan.layout.system;
    let choice = match args.words.get(1) {
        None => None,
        Some(word) => match Start::parse(word) {
            // At boot isn't Windows' (decided 24 December 2026): said, and nothing done or shown
            Some(choice) if args.words.len() == 2 && !choice.offered(system) => {
                eprintln!("{}", printable(install::NO_BOOT_ON_WINDOWS));
                return USAGE;
            }
            Some(choice) if args.words.len() == 2 => Some(choice),
            _ => {
                eprintln!("huragok autostart [{}] [--show] [--yes]", Start::words(system));
                return USAGE;
            }
        },
    };
    let mut plan = plan;
    if !plan.program.is_file() && choice.is_some_and(|choice| choice != Start::Off) {
        // Not installed: the entry runs this program where it is
        if let Ok(this) = std::env::current_exe() {
            println!("Huragok isn't installed at {} (`huragok install`): the entry runs {}", plan.program.display(), this.display());
            plan.program = this;
        }
    }
    let mut autostart = plan.autostart(&env);
    let Some(choice) = choice else {
        let now = autostart.state(&mut tools());
        println!("Huragok starts by itself: {} ({} on {})", now.said(), autostart.entry.name, plan.layout.system.name());
        if let Some(why) = autostart.waits_for_lingering() {
            println!("It's {why}");
        }
        // A task at boot an earlier copy made (Windows): how it's taken off
        if !now.offered(plan.layout.system) {
            println!("{}", printable(&install::autostart::earlier_boot_task(&autostart.names.task)));
        }
        return DONE;
    };
    if args.show {
        print!("{}", autostart.show(choice));
        return DONE;
    }
    match autostart.set_or_login(choice, &mut tools(), &mut confirm_account(args), &mut login_instead(args)) {
        Ok((_, lines)) => {
            say_lines(&lines);
            DONE
        }
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}

/// `huragok move-data <folder>`.
pub(crate) fn move_data_command(args: &Args, start: &Path) -> u8 {
    let (Some(to), 2) = (args.words.get(1), args.words.len()) else {
        eprintln!("huragok move-data <folder>");
        return USAGE;
    };
    match install::folders::move_data(start, Path::new(to)) {
        Ok(lines) => {
            say_lines(&lines);
            DONE
        }
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}

/// `huragok setting <key> [<value> | --clear]`: one of Huragok's own settings (scope `''`), its value as JSON. Checked
/// as the service reads it, a value it wouldn't take refused, and a key nothing reads refused with the close ones
/// named. While Huragok runs the change goes through it and is in force at once; otherwise it's kept, and read as
/// Huragok next starts. (Secrets are never settings.)
pub(crate) fn setting_command(args: &Args, data: &DataFolder) -> u8 {
    let Some(key) = args.words.get(1).map(String::as_str) else {
        eprintln!("huragok setting <key> [<value> | --clear]");
        return USAGE;
    };
    let value = args.words.get(2..).map(|rest| rest.join(" ")).unwrap_or_default();
    let unknown = service::settings::unknown(key);
    if let Some(why) = &unknown
        && !value.is_empty()
        && !args.clear
    {
        eprintln!("{}", printable(why));
        return USAGE;
    }
    if key == "servers_folder" && !value.is_empty() && !args.clear {
        eprintln!("The servers folder is moved with `huragok move-servers <folder>` (Huragok and every server stopped), or pointed at servers already there with --as-is");
        return USAGE;
    }
    if let Err(error) = std::fs::create_dir_all(data.root()) {
        eprintln!("couldn't make the data folder {}: {error}", data.root().display());
        return FAILED;
    }
    let mut store = match service::store::Store::open(data, false) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("couldn't open the database {}: {error}", data.database().display());
            return FAILED;
        }
    };
    let scope = service::settings::HURAGOK;
    let stored = store.settings(scope).into_iter().find(|(name, _)| name == key).map(|(_, value)| value);
    let running = service::lock::held(data);
    if running && (args.clear || !value.is_empty()) {
        // Through Huragok, which checks it, keeps it and puts it in force at once
        drop(store);
        return crate::edit::setting_through_service(data, args, key, (!args.clear).then_some(value));
    }
    // Huragok isn't running: kept in the database, read as it next starts
    let later = " (Huragok isn't running: it's read as Huragok next starts)";
    if args.clear {
        if let Err(error) = store.conn().execute("DELETE FROM settings WHERE scope = ?1 AND key = ?2", [scope, key]) {
            eprintln!("couldn't clear it: {error}");
            return FAILED;
        }
        println!("{key} is back to its default{later}");
        return DONE;
    }
    if value.is_empty() {
        match (stored, &unknown) {
            (Some(value), None) => println!("{key} = {}", printable(&value)),
            (Some(value), Some(_)) => println!("{key} = {} (Huragok doesn't read it: `huragok setting {key} --clear` takes it off)", printable(&value)),
            (None, None) => println!("{key}: its default"),
            (None, Some(why)) => {
                eprintln!("{}", printable(why));
                return USAGE;
            }
        }
        return DONE;
    }
    // A word that isn't JSON is taken as text ("04:00" may be typed without its quotes)
    let json = match serde_json::from_str::<serde_json::Value>(&value) {
        Ok(json) => json,
        Err(_) => serde_json::Value::String(value.clone()),
    };
    let text = json.to_string();
    let row = [(key.to_string(), text.clone())];
    let mut problems = service::settings::Settings::from_rows(&row).problems;
    problems.extend(vergil::Settings::from_rows(&row).problems);
    if let Some(problem) = problems.first() {
        eprintln!("{}", printable(problem).replace("; its default is used", ""));
        return USAGE;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64);
    store.set_setting(scope, key, &text, now);
    println!("{key} = {}{later}", printable(&text));
    DONE
}

/// `huragok move-servers <folder> [--as-is]`.
pub(crate) fn move_servers_command(args: &Args, data: &DataFolder) -> u8 {
    let (Some(to), 2) = (args.words.get(1), args.words.len()) else {
        eprintln!("huragok move-servers <folder> [--as-is]");
        return USAGE;
    };
    match setup::move_servers(data, &Layout::here(), Path::new(to), args.as_is) {
        Ok(lines) => {
            say_lines(&lines);
            DONE
        }
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}
