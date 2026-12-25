// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok installed like a real program (D11) and starting by itself (D14).
//!
//! - [`layout`]: where the program, the data, the servers, the shortcut and the entries go on each system, from the
//!   environment as given (tests give their own; nothing here reaches the real places unless it's run for real).
//! - [`entry`]: what starting by itself writes, as text: the Windows scheduled task, the macOS LaunchAgent and
//!   LaunchDaemon, the systemd user unit, the desktop file. Pure, tested for every system on any.
//! - [`autostart`]: setting and taking off those entries with the system's own tools, through a [`autostart::Runner`].
//! - [`account`]: Windows' administrator prompt (`huragok _elevated`) and what it carries out; and "Log on as a batch
//!   job", which a copy from before 24 December 2026 may have given the account for its task at boot, offered back
//!   behind that prompt when that task goes (only a right Huragok recorded giving).
//! - [`carried`]: a data folder another account made (a portable folder carried here), taken over for this account
//!   behind the same administrator prompt, after a full warning and the person's yes (Windows).
//! - [`folders`]: moving the data folder (the pointer it leaves) and the servers folder, and taking the data away
//!   without ever touching the servers folder.
//! - [`program`]: the program in its folder by a swap that works while it runs, taken away again, and its shortcut.
//! - [`setup`]: `huragok install` and `huragok uninstall` as plans carried out step by step.
//!
//! **On Windows, Huragok starts by itself at login only** (decided 24 December 2026): a task at boot with no stored
//! password needs the account to "Log on as a batch job", "a bad method and not reliable". macOS and Linux keep at
//! boot, which needs no such right.
//!
//! No administrator is needed, except to start at boot on macOS (`sudo`, or macOS's own prompt), to take off a task at
//! boot an earlier copy made on Windows (one UAC prompt), and to take over a data folder another account made on
//! Windows (one UAC prompt, after a warning and a yes). Nothing here ever stops a game server: an install, an
//! uninstall, a move or an entry taken off leaves them running. No password is ever stored or asked for.

#![warn(missing_docs)]

use entry::System;

pub mod account;
pub mod autostart;
pub mod carried;
pub mod entry;
pub mod folders;
pub mod layout;
pub mod path;
pub mod program;
pub mod setup;
#[cfg(windows)]
mod windows;

/// When Huragok starts by itself (D14: a choice in setup, on every system).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    /// Never: the window or a command starts it.
    #[default]
    Off,
    /// When the host logs in.
    Login,
    /// When the computer starts, before anyone logs in (macOS and Linux; never made on Windows since 24 December 2026,
    /// where it's only recognised, to take off a task an earlier copy made).
    Boot,
}

/// Said wherever at boot is asked for on Windows (decided 24 December 2026: Windows starts Huragok by itself at login
/// only; its task at boot with no stored password, and the "Log on as a batch job" right it needs, were "a bad method
/// and not reliable").
pub const NO_BOOT_ON_WINDOWS: &str = "On Windows, Huragok starts by itself at login, never at boot: `huragok autostart \
     login`. Its servers then run while someone is signed in. Windows' own automatic sign-in, if you turn it on, signs \
     someone in after a restart; Huragok doesn't set it";

impl Start {
    /// The choices `system` offers, in the order setup offers them: the recommended one first. At boot on macOS and
    /// Linux (D18: the servers run with nobody signed in, and nobody has to turn on signing in by itself); on Windows
    /// at login, with no at boot at all (decided 24 December 2026).
    pub const fn choices(system: System) -> &'static [Start] {
        match system {
            System::Windows => &[Start::Login, Start::Off],
            System::MacOs | System::Linux => &[Start::Boot, Start::Login, Start::Off],
        }
    }

    /// The choice setup recommends and offers first on `system`.
    pub const fn recommended(system: System) -> Start {
        Start::choices(system)[0]
    }

    /// Whether `system` offers it: at boot isn't on Windows.
    pub fn offered(self, system: System) -> bool {
        Start::choices(system).contains(&self)
    }

    /// What it means on `system`, as setup says it.
    pub const fn means(self, system: System) -> &'static str {
        match (self, system) {
            (Start::Boot, _) => "when the computer starts, with nobody signed in (recommended)",
            (Start::Login, System::Windows) => {
                "when you sign in (recommended): it and its servers run while someone is signed in, and stop when they sign \
                 out (Windows' own automatic sign-in, if you turn it on, signs someone in after a restart)"
            }
            (Start::Login, _) => "when you sign in: it needs someone signed in, and stops with its servers when they sign out",
            (Start::Off, _) => "never by itself: the window or a command starts it",
        }
    }

    /// The words typed for `system`'s choices, as a usage line has them (`off|login`, `off|login|boot`).
    pub fn words(system: System) -> &'static str {
        if Start::Boot.offered(system) { "off|login|boot" } else { "off|login" }
    }

    /// The word typed for it.
    pub const fn word(self) -> &'static str {
        match self {
            Start::Off => "off",
            Start::Login => "login",
            Start::Boot => "boot",
        }
    }

    /// As it's said: `off`, `at login`, `at boot`.
    pub const fn said(self) -> &'static str {
        match self {
            Start::Off => "off",
            Start::Login => "at login",
            Start::Boot => "at boot",
        }
    }

    /// The choice a word means (`login`, `at login`, `boot`, `startup`, `off`, `no`…).
    pub fn parse(word: &str) -> Option<Start> {
        match word.trim().to_lowercase().trim_start_matches("at ").trim() {
            "off" | "no" | "never" | "none" => Some(Start::Off),
            "login" | "logon" | "log in" | "logging in" | "sign in" => Some(Start::Login),
            "boot" | "startup" | "start up" | "start" => Some(Start::Boot),
            _ => None,
        }
    }
}

/// On a Windows older than 11 24H2, a program Windows opened a console for alone (a double click, a scheduled task)
/// lets go of it, so the service and the window run with no console window. From 24H2 the program's manifest means
/// there's none to let go of; in a terminal it's shared, and kept. Whether it let go of one. Nothing elsewhere.
pub fn let_go_of_own_console() -> bool {
    #[cfg(windows)]
    {
        windows::alone_on_a_console() && windows::let_go_of_the_console()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// What's typed on this terminal isn't shown while this lives, and is shown again as it's dropped: a secret pasted (the
/// bot's token, `huragok discord token`) never sits on the screen or in its scrollback (the audit of 7 December 2026,
/// G16). Nothing changes when standard input isn't a terminal.
pub struct Unechoed {
    #[cfg(windows)]
    was: Option<u32>,
    #[cfg(unix)]
    was: Option<rustix::termios::Termios>,
}

/// Typing hidden on this terminal until the [`Unechoed`] is dropped.
pub fn unechoed() -> Unechoed {
    #[cfg(windows)]
    {
        Unechoed { was: windows::input_echo_off() }
    }
    #[cfg(unix)]
    {
        Unechoed { was: echo_off(std::io::stdin()) }
    }
    #[cfg(not(any(windows, unix)))]
    {
        Unechoed {}
    }
}

/// A terminal's echo turned off: its settings as they were, to put back; `None` when it isn't a terminal.
#[cfg(unix)]
fn echo_off(terminal: impl std::os::fd::AsFd) -> Option<rustix::termios::Termios> {
    use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
    tcgetattr(&terminal).ok().filter(|was| {
        let mut quiet = was.clone();
        quiet.local_modes.remove(LocalModes::ECHO);
        tcsetattr(&terminal, OptionalActions::Now, &quiet).is_ok()
    })
}

impl Unechoed {
    /// Whether typing is hidden now (standard input is a terminal whose echo could be turned off).
    pub fn hidden(&self) -> bool {
        #[cfg(any(windows, unix))]
        {
            self.was.is_some()
        }
        #[cfg(not(any(windows, unix)))]
        {
            false
        }
    }
}

impl Drop for Unechoed {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(mode) = self.was {
            windows::set_input_mode(mode);
        }
        #[cfg(unix)]
        if let Some(was) = &self.was {
            let _ = rustix::termios::tcsetattr(std::io::stdin(), rustix::termios::OptionalActions::Now, was);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_left_alone_where_standard_input_isnt_a_terminal() {
        // The tests' standard input is never a terminal here: nothing to hide, and dropping it changes nothing
        use std::io::IsTerminal;
        if !std::io::stdin().is_terminal() {
            let typing = unechoed();
            assert!(!typing.hidden());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_terminals_echo_is_off_while_a_secret_is_typed_and_back_after() {
        // A terminal of its own (a pseudo-terminal): what's typed is shown, then not while hidden, then shown again
        use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
        use rustix::termios::{LocalModes, tcgetattr};
        let controller = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&controller).unwrap();
        unlockpt(&controller).unwrap();
        let name = ptsname(&controller, Vec::new()).unwrap();
        let terminal = std::fs::OpenOptions::new().read(true).write(true).open(name.to_str().unwrap()).unwrap();
        let echoes = || tcgetattr(&terminal).unwrap().local_modes.contains(LocalModes::ECHO);
        assert!(echoes(), "a new terminal shows what's typed");
        let was = echo_off(&terminal).expect("it's a terminal");
        assert!(!echoes(), "hidden while the token is pasted (the audit of 7 December 2026, G16)");
        let mut hidden = Unechoed { was: Some(was) };
        assert!(hidden.hidden());
        // Put back as it's dropped: Unechoed puts back standard input's, so this terminal's is put back by hand here
        let was = hidden.was.take().unwrap();
        drop(hidden);
        rustix::termios::tcsetattr(&terminal, rustix::termios::OptionalActions::Now, &was).unwrap();
        assert!(echoes());
        assert!(echo_off(std::fs::File::open(std::env::temp_dir()).unwrap()).is_none(), "a folder isn't a terminal");
    }

    #[test]
    fn a_choice_reads_however_its_typed() {
        for start in [Start::Boot, Start::Login, Start::Off] {
            assert_eq!(Start::parse(start.word()), Some(start));
            assert_eq!(Start::parse(start.said()), Some(start));
        }
        assert_eq!(Start::parse(" At Boot "), Some(Start::Boot));
        assert_eq!(Start::parse("startup"), Some(Start::Boot));
        assert_eq!(Start::parse("logon"), Some(Start::Login));
        assert_eq!(Start::parse("sometimes"), None);
    }

    #[test]
    fn on_macos_and_linux_at_boot_is_recommended_and_offered_first_and_at_login_says_it_needs_someone_signed_in() {
        for system in [System::MacOs, System::Linux] {
            assert_eq!(Start::choices(system), [Start::Boot, Start::Login, Start::Off]);
            assert_eq!(Start::recommended(system), Start::Boot);
            assert!(Start::Boot.offered(system));
            assert_eq!(Start::words(system), "off|login|boot");
            let boot = Start::Boot.means(system);
            assert!(boot.contains("nobody signed in") && boot.contains("recommended"), "{boot}");
            assert!(Start::Login.means(system).contains("needs someone signed in"));
        }
    }

    /// Decided 24 December 2026: on Windows, Huragok starts by itself at login only. At boot is never offered there,
    /// and at login is the recommendation, saying the servers run while someone is signed in.
    #[test]
    fn on_windows_at_boot_is_never_offered_and_at_login_is_recommended() {
        assert_eq!(Start::choices(System::Windows), [Start::Login, Start::Off]);
        assert_eq!(Start::recommended(System::Windows), Start::Login);
        assert!(!Start::Boot.offered(System::Windows) && Start::Login.offered(System::Windows) && Start::Off.offered(System::Windows));
        assert_eq!(Start::words(System::Windows), "off|login");
        let login = Start::Login.means(System::Windows);
        assert!(login.contains("(recommended)") && login.contains("while someone is signed in") && login.contains("automatic sign-in"), "{login}");
        assert!(!login.contains("at boot") && !login.contains("nobody signed in"), "{login}");
        assert!(NO_BOOT_ON_WINDOWS.contains("at login") && NO_BOOT_ON_WINDOWS.contains("`huragok autostart login`"), "{NO_BOOT_ON_WINDOWS}");
    }

    #[test]
    fn a_terminal_keeps_its_console() {
        // The tests run in a terminal, or with no console at all: never alone on one Windows made for them
        assert!(!let_go_of_own_console());
    }
}
