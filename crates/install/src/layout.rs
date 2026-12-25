//! Where an install's parts go on each system (D11, 04's table), worked out from the environment as given: tests and
//! test installs give their own (`LOCALAPPDATA` and `APPDATA` on Windows, `HOME` and the `XDG_` folders elsewhere), so
//! nothing here ever reaches the real places unless it's run for real.
//!
//! | | Windows | macOS | Linux |
//! |---|---|---|---|
//! | the program | `%LOCALAPPDATA%\Programs\Huragok\huragok.exe` | `~/Applications/Huragok.app` (`Contents/MacOS/huragok`) | `~/.local/bin/huragok` |
//! | data | `%LOCALAPPDATA%\Huragok` | `~/Library/Application Support/Huragok` | `~/.local/share/huragok` |
//! | servers | `%LOCALAPPDATA%\huragok-servers` | `~/Library/Application Support/huragok-servers` | `~/.local/share/huragok-servers` |
//! | starting by itself | a scheduled task | a LaunchAgent, or a LaunchDaemon at boot | a systemd user unit |
//! | where it's found | a Start menu shortcut | the app, in Applications | a desktop file |
//! | its icon | in the exe | in the app (`Contents/Resources`) | `~/.local/share/icons/hicolor/<size>x<size>/apps` |

use std::path::{Path, PathBuf};

use crate::entry::System;

/// Where everything goes for one system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The system.
    pub system: System,
    /// The program's folder.
    pub program_folder: PathBuf,
    /// The data folder by default (the database; moved, it keeps the pointer).
    pub data: PathBuf,
    /// The servers folder by default.
    pub servers: PathBuf,
    /// Where the shortcut (Windows: the Start menu's programs) or the desktop file (Linux) goes; none on macOS.
    pub menu: Option<PathBuf>,
    /// Linux: the user's own icon theme folder (`hicolor`), where the desktop file's icon goes, a folder per size.
    pub icons: Option<PathBuf>,
    /// Linux: the systemd user units' folder.
    pub units: Option<PathBuf>,
    /// Linux: where systemd notes who lingers (`/var/lib/systemd/linger/<user>`).
    pub lingering: Option<PathBuf>,
    /// macOS: the user's LaunchAgents.
    pub agents: Option<PathBuf>,
    /// macOS: the computer's LaunchDaemons.
    pub daemons: Option<PathBuf>,
    /// Where the Python version's start-at-login item is: the Startup folder's `Huragok.cmd` on Windows; on macOS
    /// and Linux its LaunchAgent and unit have the names the default install's use.
    pub python_startup: Option<PathBuf>,
}

/// The program's file name on `system`.
pub const fn program_name(system: System) -> &'static str {
    match system {
        System::Windows => "huragok.exe",
        _ => "huragok",
    }
}

impl Layout {
    /// The layout on `system`, from the environment `env` gives (an empty value counts as unset). On macOS and Linux a
    /// HOME that isn't given is the account's own ([`service::places::account_home`]), never the folder this runs in
    /// (the audit of 7 December 2026, I9).
    pub fn of(system: System, env: &dyn Fn(&str) -> Option<String>) -> Layout {
        let var = |name: &str| env(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        match system {
            System::Windows => {
                let profile = var("USERPROFILE").unwrap_or_else(|| PathBuf::from("."));
                let local = var("LOCALAPPDATA").unwrap_or_else(|| profile.join("AppData").join("Local"));
                let roaming = var("APPDATA").unwrap_or_else(|| profile.join("AppData").join("Roaming"));
                let menu = roaming.join("Microsoft").join("Windows").join("Start Menu").join("Programs");
                Layout {
                    system,
                    program_folder: local.join("Programs").join("Huragok"),
                    data: local.join("Huragok"),
                    servers: local.join("huragok-servers"),
                    python_startup: Some(menu.join("Startup").join("Huragok.cmd")),
                    menu: Some(menu),
                    icons: None,
                    units: None,
                    lingering: None,
                    agents: None,
                    daemons: None,
                }
            }
            System::MacOs => {
                let home = var("HOME").or_else(service::places::account_home).unwrap_or_else(|| PathBuf::from("."));
                let support = home.join("Library").join("Application Support");
                Layout {
                    system,
                    program_folder: home.join("Applications").join("Huragok.app").join("Contents").join("MacOS"),
                    data: support.join("Huragok"),
                    servers: support.join("huragok-servers"),
                    menu: None,
                    icons: None,
                    units: None,
                    lingering: None,
                    python_startup: Some(home.join("Library").join("LaunchAgents").join(format!("{}.plist", crate::entry::LABEL))),
                    agents: Some(home.join("Library").join("LaunchAgents")),
                    daemons: Some(PathBuf::from("/Library/LaunchDaemons")),
                }
            }
            System::Linux => {
                let home = var("HOME").or_else(service::places::account_home).unwrap_or_else(|| PathBuf::from("."));
                let share = var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"));
                let config = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
                let units = config.join("systemd").join("user");
                Layout {
                    system,
                    program_folder: home.join(".local").join("bin"),
                    data: share.join("huragok"),
                    servers: share.join("huragok-servers"),
                    menu: Some(share.join("applications")),
                    icons: Some(share.join("icons").join("hicolor")),
                    python_startup: Some(units.join("huragok.service")),
                    units: Some(units),
                    lingering: Some(PathBuf::from("/var/lib/systemd/linger")),
                    agents: None,
                    daemons: None,
                }
            }
        }
    }

    /// This system's layout, from this process's environment.
    pub fn here() -> Layout {
        Layout::of(System::this(), &|name| std::env::var(name).ok())
    }

    /// The program's file in its folder.
    pub fn program(&self) -> PathBuf {
        self.program_folder.join(program_name(self.system))
    }

    /// The program in `folder` (`--program`'s), or in the default folder.
    pub fn program_in(&self, folder: Option<&Path>) -> PathBuf {
        folder.map_or_else(|| self.program(), |folder| folder.join(program_name(self.system)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string())
    }

    #[test]
    fn every_part_goes_where_d11_says_on_each_system() {
        let windows = Layout::of(System::Windows, &env(&[("LOCALAPPDATA", r"C:\Users\x\AppData\Local"), ("APPDATA", r"C:\Users\x\AppData\Roaming")]));
        assert_eq!(windows.program(), PathBuf::from(r"C:\Users\x\AppData\Local").join("Programs").join("Huragok").join("huragok.exe"));
        assert_eq!(windows.data, PathBuf::from(r"C:\Users\x\AppData\Local").join("Huragok"));
        assert_eq!(windows.servers, PathBuf::from(r"C:\Users\x\AppData\Local").join("huragok-servers"));
        assert!(windows.menu.as_ref().unwrap().ends_with(Path::new("Microsoft").join("Windows").join("Start Menu").join("Programs")));
        assert!(windows.python_startup.as_ref().unwrap().ends_with(Path::new("Startup").join("Huragok.cmd")));

        let mac = Layout::of(System::MacOs, &env(&[("HOME", "/Users/mac")]));
        assert_eq!(mac.program(), Path::new("/Users/mac").join("Applications").join("Huragok.app").join("Contents").join("MacOS").join("huragok"));
        assert_eq!(mac.data, Path::new("/Users/mac").join("Library").join("Application Support").join("Huragok"));
        assert!(mac.menu.is_none(), "the app itself is what's opened");
        assert_eq!(mac.daemons, Some(PathBuf::from("/Library/LaunchDaemons")));

        let linux = Layout::of(System::Linux, &env(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "")]));
        assert_eq!(linux.program(), Path::new("/home/u").join(".local").join("bin").join("huragok"));
        assert_eq!(linux.data, Path::new("/home/u").join(".local").join("share").join("huragok"), "an empty variable counts as unset");
        assert_eq!(linux.units, Some(Path::new("/home/u").join(".config").join("systemd").join("user")));
        let xdg = Layout::of(System::Linux, &env(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "/srv/share"), ("XDG_CONFIG_HOME", "/srv/config")]));
        assert_eq!(xdg.servers, Path::new("/srv/share").join("huragok-servers"));
        assert_eq!(xdg.menu, Some(Path::new("/srv/share").join("applications")));
        assert_eq!(linux.icons, Some(Path::new("/home/u").join(".local").join("share").join("icons").join("hicolor")));
        assert_eq!(xdg.icons, Some(Path::new("/srv/share").join("icons").join("hicolor")), "the desktop file's icon beside it");
        assert_eq!((windows.icons, mac.icons), (None, None), "the exe and the app carry their own");
    }

    /// The audit of 7 December 2026, I9: with HOME unset (a bare environment), the data folder, the servers folder and
    /// the program were worked out relative to wherever the command ran. Now they're the account's own home's.
    #[test]
    fn without_home_the_places_are_the_accounts_never_relative_to_the_working_folder() {
        for system in [System::Linux, System::MacOs] {
            let unset = |_: &str| None::<String>;
            let empty = |name: &str| (name == "HOME").then(String::new);
            for env in [&unset as &dyn Fn(&str) -> Option<String>, &empty] {
                let layout = Layout::of(system, env);
                for (what, path) in [("data", &layout.data), ("servers", &layout.servers), ("program", &layout.program_folder)] {
                    assert!(path.is_absolute(), "{system:?}'s {what} folder without HOME: {}", path.display());
                    assert!(path.starts_with(service::places::account_home().unwrap()), "the account's home: {}", path.display());
                }
            }
        }
    }

    #[test]
    fn the_data_and_servers_folders_are_the_ones_the_service_uses() {
        let here = Layout::here();
        assert_eq!(here.data, service::places::default_data());
        assert_eq!(here.servers, service::places::default_servers());
    }
}
