//! A data folder this account can't open (a portable folder carried here from another PC, on an NTFS drive), as any
//! command meets it: on Windows, with someone to answer, offered to be taken over for this account behind Windows'
//! administrator prompt after a full warning (decided 24 December 2026; `install::carried`); otherwise refused with the
//! one line for doing it by hand, as before. The window asks in a window, a terminal at the terminal; the service the
//! system starts, `--yes` and anything with nobody to answer never ask.

use std::io::IsTerminal;

use install::carried::{self, Ask, Warning};
use service::places::{self, DataFolder};
use service::say::printable;

use crate::{Args, FAILED};

/// Whether someone can answer at this terminal: its input is one. A build with the stand-in (tests, never shipped)
/// takes `HURAGOK_TEST_TERMINAL` for one too, the answers read from its input as given.
fn terminal() -> bool {
    #[cfg(feature = "stand-in")]
    if std::env::var_os("HURAGOK_TEST_TERMINAL").is_some() {
        return true;
    }
    std::io::stdin().is_terminal()
}

/// The data folder `data`, if this account can't open it or anything in it: offered to be taken over (Windows, someone
/// to answer), and `Ok` once it was, for the command to carry on; otherwise said, with the line for doing it by hand,
/// and the exit code. `Ok` at once for a folder that opens whole. `title` heads the refusal's window.
pub(crate) fn offer(args: &Args, command: Option<&str>, data: &DataFolder, title: &str) -> Result<(), u8> {
    let root = data.root();
    // The folder, or anything in it (a take-over cut short, the line for doing it by hand from before 24 December 2026)
    let opens = places::look_in(root);
    if opens.all() {
        return Ok(());
    }
    let cant_open = if opens.folder_shut(root) { format!("it ({})", opens.first[0].1) } else { opens.what(root, "in it") };
    let Some(why) = places::refused(root) else { return Ok(()) };
    let ask = carried::where_to_ask(install::entry::System::this(), command, args.autostarted, args.yes, terminal());
    // The account that runs Huragok, by its security identifier: what the administrator's side gives the folder to
    let sid = process::user_sid();
    let refuse = |note_yes: bool| {
        eprintln!("{}", printable(&why));
        if note_yes {
            eprintln!("{}", carried::YES_DOESNT);
        }
        // The account by Windows' variables, never its name; it lands only if the folder takes it (it's the folder that
        // can't be opened)
        if let Some(logged) = places::refused_naming(root, places::ACCOUNT_PLACEHOLDER) {
            data.note_startup(&format!("HRGK {}", carried::refused_logged(&logged)));
        }
        if command == Some("gui") {
            crate::setup::refused_in_a_window(title, &why);
        }
        Err(FAILED)
    };
    let Some(sid) = sid else { return refuse(false) };
    let user = places::account_shown();
    let warning = Warning::new(root, &user, &cant_open, &places::by_hand(root, &user));
    match ask {
        Ask::Never => refuse(args.yes && terminal() && cfg!(windows)),
        Ask::Terminal => at_terminal(data, &warning, &why, &sid, &user),
        Ask::Window => in_window(data, &warning, &why, &sid, &user),
    }
}

/// This program, run again as an administrator for the step (`huragok _elevated`).
fn helper() -> std::path::PathBuf {
    crate::own_program().unwrap_or_else(|_| std::path::PathBuf::from("huragok"))
}

/// The warning and the question at the terminal (no on Enter); yes takes it over, saying each step.
fn at_terminal(data: &DataFolder, warning: &Warning, why: &str, sid: &str, user: &str) -> Result<(), u8> {
    for (at, paragraph) in warning.paragraphs().iter().enumerate() {
        if at > 0 {
            println!();
        }
        println!("{}", printable(paragraph));
    }
    println!();
    let answer = crate::setup::ask(carried::QUESTION, "no");
    if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
        eprintln!("Nothing was changed.");
        eprintln!("{}", printable(why));
        return Err(FAILED);
    }
    let mut tools = crate::takeover::tools();
    let done = carried::take_over(data.root(), sid, user, &helper(), &mut tools, &mut |line| println!("{}", printable(line)));
    match done {
        Ok(()) => {
            data.note_startup(&format!("HRGK {}", carried::taken_over_logged(data.root())));
            Ok(())
        }
        Err(failed) => {
            eprintln!("{}", printable(&failed));
            eprintln!("To do it by hand instead, an administrator runs this once in a Command Prompt opened as administrator: {}", printable(&places::by_hand(data.root(), user)));
            Err(FAILED)
        }
    }
}

/// The warning in a window, yes or no; yes takes it over, its steps shown in a window as they come, and the window
/// carries on once it's closed.
fn in_window(data: &DataFolder, warning: &Warning, why: &str, sid: &str, user: &str) -> Result<(), u8> {
    let paragraphs = warning.paragraphs();
    match gui::first::take_folder_over(carried::TITLE, &paragraphs, 2) {
        Ok(true) => {}
        Ok(false) => {
            eprintln!("{}", printable(why));
            return Err(FAILED);
        }
        Err(failed) => {
            eprintln!("{failed}");
            eprintln!("{}", printable(why));
            return Err(FAILED);
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let (root, sid, user) = (data.root().to_path_buf(), sid.to_string(), user.to_string());
    let work = std::thread::spawn(move || {
        let said = tx.clone();
        let mut tools = crate::takeover::tools();
        let done = carried::take_over(&root, &sid, &user, &helper(), &mut tools, &mut |line| {
            let _ = said.send(gui::first::Step::Said(line.to_string()));
        });
        let ended = match &done {
            Ok(()) => Ok("Taken over: Huragok opens once this is closed".to_string()),
            Err(failed) => Err(format!(
                "{failed}. To do it by hand instead, an administrator runs this once in a Command Prompt opened as administrator: {}",
                places::by_hand(&root, &user)
            )),
        };
        let _ = tx.send(gui::first::Step::Done(ended));
        done.is_ok()
    });
    if let Err(failed) = gui::first::progress("Huragok: taking the data folder over for this account", Vec::new(), rx) {
        eprintln!("{failed}");
    }
    // Closing the window early never stops the work: it's waited for
    if work.join().unwrap_or(false) {
        data.note_startup(&format!("HRGK {}", carried::taken_over_logged(data.root())));
        Ok(())
    } else {
        Err(FAILED)
    }
}
