//! The firewall, as the system says it, for each server's program: one nothing lets in may be unreachable from other
//! computers (Windows asks whoever is signed in the first time it listens; with nobody signed in, at boot on a Mac,
//! nobody is asked). A server listening on this computer only is never warned about (`warnings::checks::firewall`).
//! Looked at off the fleet's loop (asking Windows takes a second or two), once for each program as it's found, then hourly; read only, never
//! changed (B3: no firewall rules written). `selftest` asks the same way.
//!
//! - Windows: on in how many of its 3 profiles (`Get-NetFirewallProfile`'s `Enabled`, the same in every language), then
//!   the enabled inbound rules that allow the program (`Get-NetFirewallApplicationFilter`), in one PowerShell.
//! - macOS: `socketfilterfw --getglobalstate`, then `--getappblocked <program>`.
//! - Linux: nothing is said (ufw needs root to read, and most servers have none).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use warnings::Firewall;

/// Each program is asked about again this often.
pub const LOOK_EVERY: Duration = Duration::from_secs(3600);

/// The macOS application firewall's tool.
pub const MAC_TOOL: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";

/// The PowerShell that counts the enabled inbound rules allowing `$env:HURAGOK_PROGRAM`.
pub const RULES: &str = "(Get-NetFirewallApplicationFilter -Program $env:HURAGOK_PROGRAM -ErrorAction SilentlyContinue | Get-NetFirewallRule | Where-Object { $_.Enabled -eq 'True' -and $_.Direction -eq 'Inbound' -and $_.Action -eq 'Allow' }).Count";

/// The PowerShell that counts Windows Firewall's profiles that are on (of 3). `netsh advfirewall`'s state words are in
/// the system's language ("EIN", "ACTIF"), so outside English it read as off in every profile and the `firewall`
/// warning was never raised; `Enabled` is the same in every language (audit 2026-12-07, B12).
pub const PROFILES: &str = "@(Get-NetFirewallProfile -ErrorAction Stop | Where-Object { $_.Enabled -eq 'True' }).Count";

/// How many of Windows Firewall's profiles are on, from what [`PROFILES`] said; `None` when it said no number.
pub fn windows_profiles_on(said: &str) -> Option<usize> {
    said.trim().parse().ok()
}

/// Whether macOS's firewall is on, from `socketfilterfw --getglobalstate` ("Firewall is enabled. (State = 1)").
pub fn mac_on(said: &str) -> bool {
    let said = said.to_lowercase();
    said.contains("enabled") && !said.contains("disabled")
}

/// Whether a program may take incoming connections, from `socketfilterfw --getappblocked` ("… is permitted").
pub fn mac_permitted(said: &str) -> bool {
    said.to_lowercase().contains("permitted")
}

/// What one tool said, or `None` when it couldn't be run or failed. No console window opens for it on Windows.
fn run(program: &str, args: &[&str], env: &[(&str, &Path)]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(std::process::Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Windows' CREATE_NO_WINDOW (winbase.h): the service has no console, and none opens for the tool
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The firewall for `program`, as this system says it.
pub fn probe(program: &Path) -> Firewall {
    if cfg!(windows) {
        let profiles = ["-NoProfile", "-NonInteractive", "-Command", PROFILES];
        let Some(profiles_on) = run("powershell.exe", &profiles, &[]).and_then(|said| windows_profiles_on(&said)) else {
            return Firewall::Unknown;
        };
        if profiles_on == 0 {
            return Firewall::Windows { profiles_on, rules: 0 };
        }
        let args = ["-NoProfile", "-NonInteractive", "-Command", RULES];
        match run("powershell.exe", &args, &[("HURAGOK_PROGRAM", program)]).and_then(|said| said.trim().parse().ok()) {
            Some(rules) => Firewall::Windows { profiles_on, rules },
            None => Firewall::Unknown,
        }
    } else if cfg!(target_os = "macos") {
        let Some(state) = run(MAC_TOOL, &["--getglobalstate"], &[]) else { return Firewall::Unknown };
        let on = mac_on(&state);
        if !on {
            return Firewall::Mac { on, permitted: true };
        }
        match run(MAC_TOOL, &["--getappblocked", &program.to_string_lossy()], &[]) {
            Some(said) => Firewall::Mac { on, permitted: mac_permitted(&said) },
            None => Firewall::Unknown,
        }
    } else {
        Firewall::Unknown
    }
}

/// How a program is asked about: [`probe`], or a stand-in for tests.
pub type Probe = fn(&Path) -> Firewall;

/// When each program was last asked about.
#[derive(Debug, Default)]
pub struct Looks {
    asked: HashMap<PathBuf, Instant>,
}

impl Looks {
    /// Whether `program` is due a look at `now` (never asked, or [`LOOK_EVERY`] since); marked asked when it is.
    pub fn due(&mut self, program: &Path, now: Instant) -> bool {
        let due = self.asked.get(program).is_none_or(|at| now.duration_since(*at) >= LOOK_EVERY);
        if due {
            self.asked.insert(program.to_path_buf(), now);
        }
        due
    }

    /// Asked about again at the next look (its server's program changed, or it was moved).
    pub fn forget(&mut self, program: &Path) {
        self.asked.remove(program);
    }

    /// Only the programs still in use are remembered (X5).
    pub fn keep(&mut self, programs: &[PathBuf]) {
        self.asked.retain(|program, _| programs.contains(program));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_and_macos_say_is_read() {
        assert_eq!(windows_profiles_on("2\r\n"), Some(2));
        assert_eq!(windows_profiles_on("0"), Some(0));
        // netsh's words, in German: never read as a count of profiles (audit 2026-12-07, B12)
        assert_eq!(windows_profiles_on("Domänenprofil Einstellungen:\r\nStatus                                EIN\r\n"), None);
        assert!(mac_on("Firewall is enabled. (State = 1)"));
        assert!(!mac_on("Firewall is disabled. (State = 0)"));
        assert!(mac_permitted("The application /srv/a/project-reclaimer is permitted"));
        assert!(!mac_permitted("The application /srv/a/project-reclaimer is blocked"));
    }

    /// Windows' profiles are counted by PowerShell, whatever the system's language (read only).
    #[cfg(windows)]
    #[test]
    fn windows_says_how_many_profiles_are_on_as_a_number() {
        let profiles = ["-NoProfile", "-NonInteractive", "-Command", PROFILES];
        let on = run("powershell.exe", &profiles, &[]).and_then(|said| windows_profiles_on(&said));
        assert!(on.is_some_and(|on| on <= 3), "{on:?}");
    }

    #[test]
    fn each_program_is_asked_about_once_an_hour_and_again_when_forgotten() {
        let mut looks = Looks::default();
        let program = Path::new("/srv/alpha/project-reclaimer");
        let now = Instant::now();
        assert!(looks.due(program, now));
        assert!(!looks.due(program, now + Duration::from_secs(60)));
        assert!(looks.due(program, now + LOOK_EVERY));
        looks.forget(program);
        assert!(looks.due(program, now + LOOK_EVERY));
        looks.keep(&[]);
        assert!(looks.due(program, now + LOOK_EVERY), "a program no longer used is let go of");
    }
}
