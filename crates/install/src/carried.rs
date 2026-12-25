//! A data folder another account made, taken over for this one behind Windows' administrator prompt (decided
//! 24 December 2026).
//!
//! Huragok makes its data folder its own account's and SYSTEM's alone, since the database holds the bot's token (the
//! audit of 7 December 2026, H3). A portable folder carried to another PC on an NTFS drive (or made by another account
//! on this one) is then this account's to open no more, and Huragok refuses it with the one line an administrator runs
//! (`service::places::refused`). With a person there to say yes, Huragok offers to do it itself:
//!
//! 1. **A full warning, yes or no, before any administrator prompt** ([`Warning`]): what was found, what yes does, why
//!    to be careful (the folder holds the database, the bot's token among it), and that no changes nothing.
//! 2. **Yes: one administrator prompt**, through Huragok's elevated path ([`crate::autostart::elevate`],
//!    `huragok _elevated` with a report), its one step [`Step::TakeOver`]: the account running Huragok (its security
//!    identifier, passed to the administrator's side, never `%USERNAME%` there: the prompt may be answered with another
//!    account's password) made the owner of the folder and everything in it, and let into all of it, whatever list of
//!    its own a file had (`account::take_over_calls`).
//! 3. **Then, as this account:** every file and folder in it must open (`service::places::look_in`: a take-over that
//!    let the folder in but none of its files said it was done, the hands-on takeover test of 24 December 2026), and
//!    it's made private to this account and SYSTEM, Huragok's own way (`service::places::private_folder`), so the
//!    folder's old permissions never stay on the database.
//!
//! Where it asks ([`where_to_ask`]): in the window opened from the desktop, or at a terminal; never for the service the
//! system starts, nor with nobody to answer, nor for `--yes` (taking a folder over is too much to answer blind). Linux
//! and macOS keep the printed `sudo chown` line.

use std::path::Path;

use crate::account::Step;
use crate::autostart::{self, Runner};
use crate::entry::System;

/// Where the question is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// In a window of its own: the window was opened (from the desktop, the Start menu, `huragok` alone).
    Window,
    /// In the terminal it was typed in.
    Terminal,
    /// Nowhere: the line for doing it by hand is printed (and written to the startup log), as before.
    Never,
}

/// Where to ask whether to take the data folder over, for `command` (the first word; `gui` is the window), started by
/// the system (`autostarted`), with `--yes` (`yes`), its input a terminal (`terminal`), on `system`. Only Windows asks.
pub fn where_to_ask(system: System, command: Option<&str>, autostarted: bool, yes: bool, terminal: bool) -> Ask {
    if system != System::Windows {
        return Ask::Never;
    }
    if command == Some("gui") {
        return Ask::Window;
    }
    // The service the system started has nobody to answer; `--yes` never answers this one (an administrator's prompt
    // needs a person anyway)
    if autostarted || yes || !terminal {
        return Ask::Never;
    }
    Ask::Terminal
}

/// Said with the printed line when `--yes` was given at a terminal: it doesn't answer this question.
pub const YES_DOESNT: &str = "--yes doesn't answer this one: taking a folder over for this account is too much to answer blind. Run it again without --yes to be asked";

/// The question's heading, in the window.
pub const TITLE: &str = "Huragok: a data folder another account made";

/// The full warning, before any administrator prompt: each part a paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// What was found.
    pub found: String,
    /// What yes does.
    pub yes: String,
    /// Why to be careful.
    pub careful: String,
    /// What no does, and how to do it by hand.
    pub no: String,
}

impl Warning {
    /// The warning for the data folder `folder`, of which this account (`user`, as shown on screen) can't open
    /// `cant_open` (`it (<Windows' words>)`, or what in it: `service::places::Opens::what`), with `by_hand`, the line an
    /// administrator runs to do it by hand.
    pub fn new(folder: &Path, user: &str, cant_open: &str, by_hand: &str) -> Warning {
        let folder = folder.display();
        Warning {
            found: format!(
                "Huragok's data folder {folder} was made by another account, on this computer or another (a portable folder \
                 carried here?), and this account ({user}) can't open {cant_open}."
            ),
            yes: "Yes: after Windows' administrator prompt, Huragok makes this account the owner of the folder and \
                  everything in it and lets it into all of it, checks that every file in it opens, then makes it private \
                  to this account and SYSTEM, as it makes every data folder."
                .into(),
            careful: "Be careful: the folder holds Huragok's database, with the Discord bot's token, the bans and the ranks. \
                      Say yes only if the folder is yours and came from somewhere you trust."
                .into(),
            no: format!(
                "No changes nothing. To do it by hand instead, an administrator runs this once in a Command Prompt opened as \
                 administrator: {by_hand}"
            ),
        }
    }

    /// The paragraphs, in order.
    pub fn paragraphs(&self) -> [&str; 4] {
        [&self.found, &self.yes, &self.careful, &self.no]
    }

    /// As one text, a blank line between the paragraphs (the terminal's).
    pub fn text(&self) -> String {
        self.paragraphs().join("\n\n")
    }
}

/// The question itself, the terminal's (no on Enter).
pub const QUESTION: &str = "Take this folder over for this account? Yes or no";

/// Takes the data folder `folder` over for this account (`sid`, `user` as shown on screen) behind one administrator
/// prompt (`helper`: this program, run as `huragok _elevated`), saying each step as it's done (`said`): the account
/// made the owner of the folder and everything in it, and let into all of it; then, as this account, every file and
/// folder in it opened ([`service::places::look_in`]: the tools' exit codes are never the only word, decided 24
/// December 2026); then made private to this account and SYSTEM. `Err` with the first failure and why, naming the
/// first few that still don't open; the prompt turned down changes nothing.
pub fn take_over(folder: &Path, sid: &str, user: &str, helper: &Path, runner: &mut dyn Runner, said: &mut dyn FnMut(&str)) -> Result<(), String> {
    let shown = folder.display();
    said("Windows asks for an administrator next (a UAC prompt): an administrator's yes, or their name and password");
    let step = Step::TakeOver { folder: folder.to_string_lossy().into_owned(), sid: sid.to_string() };
    let done = autostart::elevate(helper, std::slice::from_ref(&step), runner)?;
    match done.first() {
        Some(done) if done.ok => {}
        Some(done) => return Err(format!("couldn't take {shown} over for this account: {}", autostart::tail(&done.said))),
        None => return Err(format!("couldn't take {shown} over for this account: the administrator's side did nothing")),
    }
    said(&format!("Made this account ({user}) the owner of {shown} and everything in it, and let it into all of it"));
    let opens = service::places::look_in(folder);
    if opens.folder_shut(folder) {
        return Err(format!(
            "{shown} still can't be opened by this account after it was taken over ({}): Windows may deny this account \
             by a rule of its own there",
            opens.first[0].1
        ));
    }
    if !opens.all() {
        return Err(format!(
            "this account still can't open {} after it was taken over: Windows may deny this account by a rule of its own \
             there. It wasn't made private, and Huragok doesn't start on it until everything in it opens: an administrator \
             can give this account full control of each (its Properties, Security), or run the line below",
            opens.what(folder, &format!("in {shown}"))
        ));
    }
    said(&format!("{shown} opens for this account now, and so does everything in it ({} files and folders)", opens.looked));
    service::places::private_folder(folder).map_err(|error| {
        format!("{shown} opens for this account now, but couldn't be made private to this account and SYSTEM: {error}")
    })?;
    said("Made it private to this account and SYSTEM, as Huragok makes every data folder: nobody else can open it");
    Ok(())
}

/// The line written to the startup log once a folder was taken over: the account by Windows' variables, never its name
/// (decided 24 December 2026).
pub fn taken_over_logged(folder: &Path) -> String {
    format!(
        "the data folder {} was another account's: taken over for this account ({}) after Windows' administrator prompt, \
         as the person at the computer said, and made private to it and SYSTEM",
        folder.display(),
        service::places::ACCOUNT_PLACEHOLDER
    )
}

/// The line written to the startup log for a folder this account can't open, nobody asked or nobody saying yes: the
/// refusal with Windows' variables in place of the account's name, and how to read them.
pub fn refused_logged(refusal: &str) -> String {
    if cfg!(windows) {
        format!(
            "{refusal} (your account's name in place of {}: typed in an administrator's own Command Prompt, those would name \
             the administrator)",
            service::places::ACCOUNT_PLACEHOLDER
        )
    } else {
        refusal.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_asks_and_only_with_someone_to_answer() {
        let ask = |command, autostarted, yes, terminal| where_to_ask(System::Windows, command, autostarted, yes, terminal);
        assert_eq!(ask(Some("gui"), false, false, false), Ask::Window, "the window, opened from the desktop");
        assert_eq!(ask(Some("status"), false, false, true), Ask::Terminal);
        assert_eq!(ask(Some("service"), false, false, true), Ask::Terminal, "typed at a terminal");
        assert_eq!(ask(Some("service"), true, false, true), Ask::Never, "the service the system started");
        assert_eq!(ask(Some("service"), false, false, false), Ask::Never, "nobody to answer: a fresh copy, a pipe");
        assert_eq!(ask(Some("install"), false, true, true), Ask::Never, "--yes never answers it");
        assert_eq!(ask(Some("status"), false, false, false), Ask::Never);
        for system in [System::Linux, System::MacOs] {
            assert_eq!(where_to_ask(system, Some("gui"), false, false, true), Ask::Never, "{system:?} keeps its printed line");
            assert_eq!(where_to_ask(system, Some("status"), false, false, true), Ask::Never);
        }
    }

    #[test]
    fn the_warning_says_what_was_found_what_yes_does_why_to_be_careful_and_that_no_changes_nothing() {
        let line = r#"takeown /F "D:\Huragok\huragok-data" /R /A /D Y >nul && icacls "D:\Huragok\huragok-data" /grant "SPEECH-PC\host:(OI)(CI)F" /T /C"#;
        let warning = Warning::new(Path::new(r"D:\Huragok\huragok-data"), r"SPEECH-PC\host", "it (Access is denied. (os error 5))", line);
        assert!(warning.found.contains("was made by another account, on this computer or another (a portable folder carried here?)"), "{}", warning.found);
        assert!(warning.found.contains(r"this account (SPEECH-PC\host) can't open it (Access is denied. (os error 5))"), "{}", warning.found);
        assert!(warning.yes.starts_with("Yes: after Windows' administrator prompt"));
        assert!(warning.yes.contains("the owner of the folder and everything in it and lets it into all of it, checks that every file in it opens, then makes it private to this account and SYSTEM"), "{}", warning.yes);
        let inside = Warning::new(Path::new(r"D:\Huragok\huragok-data"), r"SPEECH-PC\host", "huragok.db in it (Access is denied. (os error 5))", line);
        assert!(inside.found.ends_with(r"this account (SPEECH-PC\host) can't open huragok.db in it (Access is denied. (os error 5))."), "{}", inside.found);
        assert!(warning.careful.contains("the Discord bot's token, the bans and the ranks"));
        assert!(warning.careful.contains("Say yes only if the folder is yours and came from somewhere you trust"));
        assert!(warning.no.starts_with("No changes nothing.") && warning.no.ends_with(line), "{}", warning.no);
        assert_eq!(warning.text().split("\n\n").count(), 4);
    }

    #[test]
    fn a_logged_line_names_the_account_by_windows_variables_alone() {
        let taken = taken_over_logged(Path::new("D:/Huragok/huragok-data"));
        assert!(taken.contains("(%USERDOMAIN%\\%USERNAME%)"), "{taken}");
        let refused = refused_logged("Huragok can't open its data folder …");
        if cfg!(windows) {
            assert!(refused.contains("your account's name in place of %USERDOMAIN%\\%USERNAME%"), "{refused}");
        } else {
            assert_eq!(refused, "Huragok can't open its data folder …");
        }
    }
}
