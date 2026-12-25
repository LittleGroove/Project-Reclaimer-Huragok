//! The Python Huragok's start-at-login item, the one its window's W key makes (`core/desktop.py`), turned off as Rust
//! takes over (or both start) and put back byte for byte when the servers go back to Python:
//!
//! | | where Python makes it | what turning it off runs |
//! |---|---|---|
//! | Windows | the Startup folder's `Huragok.cmd` (0.2.1's `Reclaimer Supervisor.cmd`) | nothing: the file goes |
//! | macOS | `~/Library/LaunchAgents/io.github.littlegroove.huragok.plist` | `launchctl bootout gui/<uid>/<label>` (after Python has stopped), then the file goes |
//! | Linux | `~/.config/systemd/user/huragok.service` (0.2.1's `reclaimer-supervisor.service`) | `systemctl --user disable`, the file goes, `daemon-reload` |
//!
//! Only an item that names **this** Python folder (its start.cmd or start.sh) is touched: anything else of the host's,
//! including another Python folder's item or the Rust Huragok's own, is left as it is. Its bytes are kept (in the
//! takeover's journal, then the database) before it goes, so going back writes exactly what was there.
//!
//! The system's tools go through `install::autostart::Runner`: the tests see each command and never run one.

use std::path::{Path, PathBuf};

use install::autostart::{Call, Runner};
use install::entry::System;
use serde::{Deserialize, Serialize};

/// launchd's label for the Python version's LaunchAgent (the Rust Huragok's own default one shares it).
pub const LABEL: &str = "io.github.littlegroove.huragok";

/// What kind of item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A `.cmd` in the Windows Startup folder.
    WindowsStartup,
    /// A macOS LaunchAgent.
    LaunchAgent,
    /// A systemd user unit.
    SystemdUnit,
}

impl Kind {
    /// In a few words.
    pub fn said(self) -> &'static str {
        match self {
            Kind::WindowsStartup => "its Startup folder item",
            Kind::LaunchAgent => "its LaunchAgent",
            Kind::SystemdUnit => "its systemd user unit",
        }
    }
}

/// One item found (and, once turned off, kept).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its kind.
    pub kind: Option<Kind>,
    /// Its file.
    pub path: PathBuf,
    /// Its bytes, as they were (hex).
    pub bytes: String,
    /// Linux: it was enabled (its link in `default.target.wants`).
    #[serde(default)]
    pub enabled: bool,
    /// It's been turned off (its file gone).
    #[serde(default)]
    pub off: bool,
}

/// Where the Python version makes its items on this system, and the user's number (macOS: launchd's domain).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// The system.
    pub system: System,
    /// The folders it looks in.
    pub folders: Vec<PathBuf>,
    /// The file names Python used (the newest first).
    pub names: Vec<&'static str>,
    /// The user's number (Linux and macOS).
    pub uid: Option<u32>,
}

impl Places {
    /// The places on `system`, from the environment `env` gives (tests give their own folders).
    pub fn of(system: System, env: &dyn Fn(&str) -> Option<String>, uid: Option<u32>) -> Places {
        let var = |name: &str| env(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        match system {
            System::Windows => {
                let roaming = var("APPDATA").or_else(|| var("USERPROFILE").map(|home| home.join("AppData").join("Roaming")));
                let folders = roaming
                    .map(|roaming| roaming.join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("Startup"))
                    .into_iter()
                    .collect();
                Places { system, folders, names: vec!["Huragok.cmd", "Reclaimer Supervisor.cmd"], uid }
            }
            System::MacOs => {
                let folders = var("HOME").map(|home| home.join("Library").join("LaunchAgents")).into_iter().collect();
                Places { system, folders, names: vec!["io.github.littlegroove.huragok.plist"], uid }
            }
            System::Linux => {
                // Python writes into ~/.config whatever XDG_CONFIG_HOME says (Path.home()); a set XDG_CONFIG_HOME is
                // looked in too
                let mut folders: Vec<PathBuf> = var("HOME").map(|home| home.join(".config").join("systemd").join("user")).into_iter().collect();
                if let Some(xdg) = var("XDG_CONFIG_HOME").map(|config| config.join("systemd").join("user"))
                    && !folders.contains(&xdg)
                {
                    folders.push(xdg);
                }
                Places { system, folders, names: vec!["huragok.service", "reclaimer-supervisor.service"], uid }
            }
        }
    }

    /// This machine's, from this process's environment.
    pub fn here() -> Places {
        #[cfg(unix)]
        let uid = Some(rustix::process::getuid().as_raw());
        #[cfg(not(unix))]
        let uid = None;
        Places::of(System::this(), &|name| std::env::var(name).ok(), uid)
    }

    fn kind(&self) -> Kind {
        match self.system {
            System::Windows => Kind::WindowsStartup,
            System::MacOs => Kind::LaunchAgent,
            System::Linux => Kind::SystemdUnit,
        }
    }
}

/// Bytes as hex, for keeping them in JSON.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Hex back to bytes.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok()).collect()
}

/// The ways Python wrote `home` into an item: as it is, inside a batch file's quotes (`%` doubled), in XML (`&amp;`),
/// in a systemd unit (`%` doubled, `\` and `"` escaped, `$` doubled).
fn written_forms(home: &Path) -> Vec<String> {
    let plain = home.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let mut forms = vec![
        plain.clone(),
        plain.replace('%', "%%"),
        plain.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;").replace('"', "&quot;"),
        plain.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$"),
    ];
    forms.dedup();
    forms
}

/// Whether an item's text runs the Python Huragok in `home` (its start script, in that folder).
pub fn names(text: &str, home: &Path, system: System) -> bool {
    let fold = |text: &str| if system == System::Windows { text.to_lowercase() } else { text.to_string() };
    let text = fold(text);
    let script = if system == System::Windows { "start.cmd" } else { "start.sh" };
    if !text.contains(script) {
        return false;
    }
    let separators: &[char] = if system == System::Windows { &['\\', '/'] } else { &['/'] };
    written_forms(home).iter().any(|form| {
        let form = fold(form);
        // The folder, then its start script: `<home>\start.cmd`, `<home>/start.sh`, or the folder named as the working
        // folder on a line of its own (WorkingDirectory=, /D "<home>")
        separators.iter().any(|sep| text.contains(&format!("{form}{sep}{script}")))
            || text.lines().any(|line| {
                let line = line.trim().trim_matches('"');
                line == form
                    || line.strip_prefix("workingdirectory=").map(|rest| rest.trim_matches('"')) == Some(form.as_str())
                    || line.strip_prefix("<string>").and_then(|rest| rest.strip_suffix("</string>")) == Some(form.as_str())
            })
    })
}

/// Python's items on this machine: those that run the Python Huragok in `home` (to turn off), and those that run
/// another folder's (left as they are, and said).
pub fn find(places: &Places, home: &Path) -> (Vec<Item>, Vec<PathBuf>) {
    let mut ours = Vec::new();
    let mut others = Vec::new();
    for folder in &places.folders {
        for name in &places.names {
            let path = folder.join(name);
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            if names(&text, home, places.system) {
                let enabled = wants_link(&path).is_some_and(|link| link.symlink_metadata().is_ok());
                ours.push(Item { kind: Some(places.kind()), path, bytes: hex(&bytes), enabled, off: false });
            } else if text.contains("start.cmd") || text.contains("start.sh") {
                others.push(path);
            }
        }
    }
    (ours, others)
}

/// A unit's link in `default.target.wants` (what `systemctl --user enable` makes).
fn wants_link(unit: &Path) -> Option<PathBuf> {
    let name = unit.file_name()?;
    if !name.to_string_lossy().ends_with(".service") {
        return None;
    }
    Some(unit.parent()?.join("default.target.wants").join(name))
}

fn run(runner: &mut dyn Runner, call: &Call) -> Result<String, String> {
    match runner.run(call) {
        Ok(ran) if ran.ok => Ok(ran.said),
        Ok(ran) => Err(if ran.said.is_empty() { format!("`{}` failed", call.line()) } else { format!("`{}`: {}", call.line(), ran.said.lines().last().unwrap_or("")) }),
        Err(error) => Err(format!("`{}` couldn't be run: {error}", call.line())),
    }
}

/// Turns an item off: the system told (Linux: disabled; macOS: its job unloaded, Python having stopped), then its
/// file removed. What was done, line by line; `Err` when the file couldn't be removed (it would still start).
pub fn turn_off(item: &Item, places: &Places, runner: &mut dyn Runner) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    if !item.path.exists() {
        return Ok(vec![format!("the Python Huragok's start-at-login item {} is gone already", item.path.display())]);
    }
    let name = item.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match item.kind {
        Some(Kind::SystemdUnit) => {
            if let Err(why) = run(runner, &Call::new("systemctl", &["--user", "disable", &name])) {
                said.push(format!("systemd didn't disable it ({why}): its link is taken away by hand"));
            }
            if let Some(link) = wants_link(&item.path)
                && link.symlink_metadata().is_ok()
            {
                std::fs::remove_file(&link).map_err(|error| format!("couldn't remove {}: {error}", link.display()))?;
            }
        }
        Some(Kind::LaunchAgent) => {
            if let Some(uid) = places.uid {
                let target = format!("gui/{uid}/{LABEL}");
                if let Err(why) = run(runner, &Call::new("launchctl", &["bootout", &target])) {
                    // Not loaded (Python was started by hand, or the Mac signed in since): nothing to unload
                    if !(why.contains("No such process") || why.contains("Could not find") || why.contains("not find service")) {
                        said.push(format!("launchd didn't unload it ({why}): the file going is enough for the next sign-in"));
                    }
                }
            }
        }
        Some(Kind::WindowsStartup) | None => {}
    }
    std::fs::remove_file(&item.path).map_err(|error| format!("couldn't remove {}: {error}", item.path.display()))?;
    if item.kind == Some(Kind::SystemdUnit) {
        let _ = run(runner, &Call::new("systemctl", &["--user", "daemon-reload"]));
    }
    said.push(format!(
        "Turned off the Python Huragok's start at login ({}: {}), so the two never start together",
        item.kind.map_or("its item", Kind::said),
        item.path.display()
    ));
    Ok(said)
}

/// Puts an item back as it was. `Err` when something else is at its place now (the Rust Huragok's own item, still
/// on), or its file couldn't be written.
pub fn turn_on(item: &Item, places: &Places, runner: &mut dyn Runner) -> Result<Vec<String>, String> {
    let Some(bytes) = unhex(&item.bytes) else { return Err(format!("the kept copy of {} can't be read", item.path.display())) };
    match std::fs::read(&item.path) {
        Ok(there) if there == bytes => {}
        Ok(_) => {
            return Err(format!(
                "{} holds something else now (the Rust Huragok's own item?): left as it is; turn the Python Huragok's start at login on in its window (W)",
                item.path.display()
            ));
        }
        Err(_) => service::handover::write_whole(&item.path, &bytes).map_err(|error| format!("couldn't write {}: {error}", item.path.display()))?,
    }
    let mut said = Vec::new();
    let name = item.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match item.kind {
        Some(Kind::SystemdUnit) => {
            let _ = run(runner, &Call::new("systemctl", &["--user", "daemon-reload"]));
            if item.enabled
                && let Err(why) = run(runner, &Call::new("systemctl", &["--user", "enable", &name]))
            {
                said.push(format!("systemd didn't enable it again ({why}): `systemctl --user enable {name}` does"));
            }
        }
        Some(Kind::LaunchAgent) => {
            // As the Python version's W does: not loaded now (that would start a second Huragok), only allowed again
            if let Some(uid) = places.uid {
                let _ = run(runner, &Call::new("launchctl", &["enable", &format!("gui/{uid}/{LABEL}")]));
            }
        }
        Some(Kind::WindowsStartup) | None => {}
    }
    said.push(format!("The Python Huragok's start at login is back ({})", item.path.display()));
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_the_python_folders_only_when_it_runs_that_folders_start_script() {
        let windows = "@echo off\r\nchcp 65001 >nul\r\nstart \"Huragok\" /D \"D:\\Servers\\100%% Huragok\" \"D:\\Servers\\100%% Huragok\\start.cmd\"\r\n";
        assert!(names(windows, Path::new(r"D:\Servers\100% Huragok"), System::Windows));
        assert!(names(windows, Path::new(r"d:\servers\100% huragok\"), System::Windows), "Windows' names ignore case");
        assert!(!names(windows, Path::new(r"D:\Servers\100% Huragok\other"), System::Windows));
        assert!(!names(windows, Path::new(r"D:\Servers"), System::Windows), "a folder above it isn't it");
        let unit = "[Unit]\nDescription=Huragok\n\n[Service]\nWorkingDirectory=/home/u/my huragok\nExecStart=\"/home/u/my huragok/start.sh\" start --no-menu\nKillMode=process\n";
        assert!(names(unit, Path::new("/home/u/my huragok"), System::Linux));
        assert!(!names(unit, Path::new("/home/u/My Huragok"), System::Linux), "Linux's names keep their case");
        assert!(!names(unit, Path::new("/home/u"), System::Linux));
        let plist = "<dict>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>/bin/sh</string>\n\t\t<string>/Users/mac/R&amp;D/start.sh</string>\n\t</array>\n\t<key>WorkingDirectory</key>\n\t<string>/Users/mac/R&amp;D</string>\n";
        assert!(names(plist, Path::new("/Users/mac/R&D"), System::MacOs));
        // The Rust Huragok's own unit runs its program, never a start script
        let rust = "# Huragok starts by itself: at boot\n[Service]\nExecStart=\"/home/u/.local/bin/huragok\" service --autostarted\n";
        assert!(!names(rust, Path::new("/home/u/.local/bin"), System::Linux));
    }

    #[test]
    fn bytes_go_into_text_and_back_exactly() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(unhex(&hex(&bytes)).unwrap(), bytes);
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }
}
