//! Starting by itself (D14), set and taken off: the entry's text from `entry`, written where `layout` says, and the
//! system's own tools run through a [`Runner`] (`schtasks`, `systemctl --user`, `loginctl`, `launchctl`), so the
//! tests see every command it would run and never reach the real Task Scheduler, systemd or launchd.
//!
//! **On Windows it's at login only** (decided 24 December 2026): a task the user makes for themselves, no
//! administrator. At boot stays on macOS and Linux (D18).
//!
//! What needs an administrator, and is asked for only for that one step: a macOS LaunchDaemon (`sudo`, or macOS's own
//! prompt), and on Windows taking off a task at boot an earlier copy made (the UAC prompt: only administrators may
//! remove it), with the right it gave offered back. Lingering on Linux is the user's own to turn on where the system
//! allows it; where it doesn't, the command to run is said.
//!
//! Turning it off never stops a Huragok that's running: it only won't start by itself again.

use std::io;
use std::path::{Path, PathBuf};

use crate::Start;
use crate::account::{self, Granted, Step};
use crate::entry::{self, Entry, Names, System};
use crate::layout::Layout;

/// One command for the system's tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The program.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Variables added to its environment (paths are passed this way to PowerShell, never quoted into its script).
    pub env: Vec<(String, String)>,
    /// It may ask the host something in the terminal (`sudo`'s password): the terminal is its own.
    pub terminal: bool,
}

impl Call {
    /// `program` with `args`.
    pub fn new(program: &str, args: &[&str]) -> Call {
        Call { program: program.into(), args: args.iter().map(|arg| arg.to_string()).collect(), env: Vec::new(), terminal: false }
    }

    /// The command line as the host would type it (for `--show` and the messages).
    pub fn line(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .map(|word| if word.contains([' ', '"']) || word.is_empty() { format!("\"{word}\"") } else { word.to_string() })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// How a command went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// It ended with 0.
    pub ok: bool,
    /// What it wrote (its output, then its errors), trimmed.
    pub said: String,
}

/// Runs the system's tools.
pub trait Runner {
    /// Runs `call` and waits for it.
    fn run(&mut self, call: &Call) -> io::Result<Ran>;

    /// Takes "Log on as a batch job" back from the account `sid` (one an earlier copy gave for its task at boot):
    /// whether it changed anything. An administrator's: only the elevated helper runs it, once the user said yes.
    fn take_back_batch_logon(&mut self, sid: &str) -> Result<bool, String> {
        let _ = sid;
        Err("only Windows has it".into())
    }

    /// The user's own `Path` (Windows: `HKCU\Environment`, as written, its `%VARIABLES%` unexpanded); `None` when
    /// they have none (D27).
    fn user_path(&mut self) -> Result<Option<String>, String> {
        Err("only Windows keeps a Path of the user's own".into())
    }

    /// Writes the user's own `Path` (as `REG_EXPAND_SZ`, so its `%VARIABLES%` keep working) and tells running programs
    /// it changed, so a terminal opened from now on has it (D27). Never the machine's.
    fn set_user_path(&mut self, value: &str) -> Result<(), String> {
        let _ = value;
        Err("only Windows keeps a Path of the user's own".into())
    }

    /// Someone can answer a question in a terminal here (`sudo`'s password): this program's input is a terminal. The
    /// window has none (opened from Finder, or apart from the terminal that typed `huragok`), so there an
    /// administrator is asked for through the system's own prompt (macOS). A stand-in says what its test needs.
    fn terminal(&mut self) -> bool {
        false
    }

    /// Writes an installed copy's entry in Windows' Settings › Apps (`HKCU\Software\Microsoft\Windows\CurrentVersion\
    /// Uninstall\<key>`, the user's own, never the machine's), afresh: the key taken away first, then `entry`'s values
    /// written (decided 2026-12-18 for every program: written afresh at every install and update).
    fn set_apps_entry(&mut self, key: &str, entry: &AppsEntry) -> Result<(), String> {
        let _ = (key, entry);
        Err("only Windows has Settings › Apps".into())
    }

    /// Takes that entry away: whether one was there.
    fn remove_apps_entry(&mut self, key: &str) -> Result<bool, String> {
        let _ = key;
        Err("only Windows has Settings › Apps".into())
    }
}

/// An installed copy's entry in Windows' Settings › Apps: what it's called and shows, and what its Uninstall runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppsEntry {
    /// `DisplayName`: "Huragok", or for another data folder's install "Huragok (<its data folder>)".
    pub name: String,
    /// `DisplayVersion`.
    pub version: String,
    /// `Publisher`.
    pub publisher: String,
    /// `InstallLocation`: the program's folder.
    pub folder: String,
    /// `DisplayIcon`: the installed program, its first icon (`<program>,0`), named outright, never left to Windows.
    pub icon: String,
    /// `UninstallString`: `"<program>" uninstall`, with `--data` for another data folder's install.
    pub uninstall: String,
    /// `EstimatedSize`, in KB.
    pub size_kb: u32,
}

impl AppsEntry {
    /// The PowerShell that writes it: the key taken away first, every value in a variable, never quoted into the script.
    pub const SCRIPT: &str = "$k = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\' + $env:HURAGOK_KEY; \
        if (Test-Path -LiteralPath $k) { Remove-Item -LiteralPath $k -Recurse -Force }; \
        New-Item -Path $k -Force | Out-Null; \
        foreach ($n in 'DisplayName','DisplayVersion','Publisher','InstallLocation','DisplayIcon','UninstallString') { \
          New-ItemProperty -LiteralPath $k -Name $n -Value ([Environment]::GetEnvironmentVariable('HURAGOK_' + $n)) -PropertyType String -Force | Out-Null }; \
        New-ItemProperty -LiteralPath $k -Name NoModify -Value 1 -PropertyType DWord -Force | Out-Null; \
        New-ItemProperty -LiteralPath $k -Name NoRepair -Value 1 -PropertyType DWord -Force | Out-Null; \
        New-ItemProperty -LiteralPath $k -Name EstimatedSize -Value ([int]$env:HURAGOK_EstimatedSize) -PropertyType DWord -Force | Out-Null";

    /// The PowerShell that takes it away, saying whether it was there.
    pub const REMOVE: &str = "$k = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\' + $env:HURAGOK_KEY; \
        if (Test-Path -LiteralPath $k) { Remove-Item -LiteralPath $k -Recurse -Force; 'removed' } else { 'none' }";

    /// Its values as the script's variables.
    pub fn variables(&self, key: &str) -> Vec<(String, String)> {
        vec![
            ("HURAGOK_KEY".into(), key.into()),
            ("HURAGOK_DisplayName".into(), self.name.clone()),
            ("HURAGOK_DisplayVersion".into(), self.version.clone()),
            ("HURAGOK_Publisher".into(), self.publisher.clone()),
            ("HURAGOK_InstallLocation".into(), self.folder.clone()),
            ("HURAGOK_DisplayIcon".into(), self.icon.clone()),
            ("HURAGOK_UninstallString".into(), self.uninstall.clone()),
            ("HURAGOK_EstimatedSize".into(), self.size_kb.to_string()),
        ]
    }

    /// As a test's file keeps it: a `name=value` line each.
    pub fn text(&self) -> String {
        format!(
            "DisplayName={}\nDisplayVersion={}\nPublisher={}\nInstallLocation={}\nDisplayIcon={}\nUninstallString={}\nNoModify=1\nNoRepair=1\nEstimatedSize={}\n",
            self.name, self.version, self.publisher, self.folder, self.icon, self.uninstall, self.size_kb
        )
    }
}

/// Why Settings › Apps is left alone, when it is: the places an install goes were moved for a test (`LOCALAPPDATA` or
/// `APPDATA` isn't this account's own, under `USERPROFILE`), and the entry would name a sandbox's program in the real
/// Settings › Apps (a standing rule: while either is moved, neither the Start menu nor Settings › Apps is touched, writing
/// or taking away).
pub fn sandboxed(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let profile = env("USERPROFILE").filter(|value| !value.is_empty()).map(std::path::PathBuf::from)?;
    let usual = [("LOCALAPPDATA", profile.join("AppData").join("Local")), ("APPDATA", profile.join("AppData").join("Roaming"))];
    for (name, usual) in usual {
        let Some(value) = env(name).filter(|value| !value.is_empty()) else { continue };
        let plain = |path: &std::path::Path| path.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
        if plain(std::path::Path::new(&value)) != plain(&usual) {
            return Some(format!("{name} isn't this account's own ({value}): Settings › Apps is left alone, as it is for a test's sandbox"));
        }
    }
    None
}

/// Test builds (`test-seams`) keep the user's Path in the file `HURAGOK_TEST_USER_PATH` names, and without it read or
/// write nothing: a test never touches this computer's real Path. A shipped build never reads the variable.
const TEST_BUILD: bool = cfg!(feature = "test-seams");

fn test_user_path() -> Result<std::path::PathBuf, String> {
    std::env::var_os("HURAGOK_TEST_USER_PATH").map(std::path::PathBuf::from).ok_or_else(|| "a test build touches no real Path (HURAGOK_TEST_USER_PATH isn't set)".to_string())
}

/// Test builds keep Settings › Apps' entries as files in the folder `HURAGOK_TEST_APPS` names (`<key>.txt`), and without
/// it touch nothing.
fn test_apps(key: &str) -> Result<std::path::PathBuf, String> {
    std::env::var_os("HURAGOK_TEST_APPS")
        .map(|folder| std::path::PathBuf::from(folder).join(format!("{key}.txt")))
        .ok_or_else(|| "a test build touches no real Settings › Apps (HURAGOK_TEST_APPS isn't set)".to_string())
}

/// The real tools.
#[derive(Debug, Default)]
pub struct Os;

impl Runner for Os {
    fn user_path(&mut self) -> Result<Option<String>, String> {
        if TEST_BUILD {
            return match std::fs::read_to_string(test_user_path()?) {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            };
        }
        #[cfg(windows)]
        {
            crate::windows::user_path()
        }
        #[cfg(not(windows))]
        {
            Err("only Windows keeps a Path of the user's own".into())
        }
    }

    fn set_user_path(&mut self, value: &str) -> Result<(), String> {
        if TEST_BUILD {
            return std::fs::write(test_user_path()?, value).map_err(|error| error.to_string());
        }
        #[cfg(windows)]
        {
            crate::windows::set_user_path(value)
        }
        #[cfg(not(windows))]
        {
            let _ = value;
            Err("only Windows keeps a Path of the user's own".into())
        }
    }

    fn terminal(&mut self) -> bool {
        use std::io::IsTerminal;
        std::io::stdin().is_terminal()
    }

    fn set_apps_entry(&mut self, key: &str, entry: &AppsEntry) -> Result<(), String> {
        if TEST_BUILD {
            let file = test_apps(key)?;
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
            }
            return std::fs::write(file, entry.text()).map_err(|error| error.to_string());
        }
        if !cfg!(windows) {
            return Err("only Windows has Settings › Apps".into());
        }
        if let Some(why) = sandboxed(&|name| std::env::var(name).ok()) {
            return Err(why);
        }
        let call = Call { env: entry.variables(key), ..Call::new("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", AppsEntry::SCRIPT]) };
        let ran = self.run(&call).map_err(|error| format!("couldn't run PowerShell: {error}"))?;
        if ran.ok { Ok(()) } else { Err(ran.said) }
    }

    fn remove_apps_entry(&mut self, key: &str) -> Result<bool, String> {
        if TEST_BUILD {
            return match std::fs::remove_file(test_apps(key)?) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error.to_string()),
            };
        }
        if !cfg!(windows) {
            return Err("only Windows has Settings › Apps".into());
        }
        if let Some(why) = sandboxed(&|name| std::env::var(name).ok()) {
            return Err(why);
        }
        let call = Call { env: vec![("HURAGOK_KEY".into(), key.into())], ..Call::new("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", AppsEntry::REMOVE]) };
        let ran = self.run(&call).map_err(|error| format!("couldn't run PowerShell: {error}"))?;
        if ran.ok { Ok(ran.said.trim() == "removed") } else { Err(ran.said) }
    }

    fn take_back_batch_logon(&mut self, sid: &str) -> Result<bool, String> {
        #[cfg(windows)]
        {
            crate::windows::take_back_batch_logon(sid)
        }
        #[cfg(not(windows))]
        {
            let _ = sid;
            Err("only Windows has it".into())
        }
    }

    fn run(&mut self, call: &Call) -> io::Result<Ran> {
        let mut command = std::process::Command::new(&call.program);
        command.args(&call.args);
        for (key, value) in &call.env {
            command.env(key, value);
        }
        if call.terminal {
            let status = command.status()?;
            return Ok(Ran { ok: status.success(), said: String::new() });
        }
        command.stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Windows' CREATE_NO_WINDOW (winbase.h): a tool run from the window opens no console of its own
            command.creation_flags(0x0800_0000);
        }
        let output = command.output()?;
        let mut said = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let errors = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !errors.is_empty() {
            if !said.is_empty() {
                said.push('\n');
            }
            said.push_str(&errors);
        }
        Ok(Ran { ok: output.status.success(), said })
    }
}

/// Runs `call`, its failure to run at all said as a failure.
fn run(runner: &mut dyn Runner, call: &Call) -> Ran {
    runner.run(call).unwrap_or_else(|error| Ran { ok: false, said: format!("{} couldn't be run: {error}", call.program) })
}

/// Runs `steps` as an administrator, behind one UAC prompt: `helper` (this program) run again as `huragok _elevated`,
/// which writes how each step went to a file read back here, so a failure always says why (its window is hidden).
/// How each step went, in order (they stop at the first that fails); `Err` when the prompt was turned down or didn't go
/// through, and nothing was done. The one way Huragok asks for an administrator on Windows: taking off a task at boot
/// an earlier copy made (and the right it gave the account), and a data folder taken over (`carried`).
pub fn elevate(helper: &Path, steps: &[Step], runner: &mut dyn Runner) -> Result<Vec<account::Done>, String> {
    let report = scratch_file("elevated", "json");
    // Made by this user first: the administrator's side writes into a file that's theirs, in their own folder
    std::fs::write(&report, b"").map_err(|error| format!("couldn't write {}: {error}", report.display()))?;
    let words = account::arguments(&report, steps);
    let line: Vec<String> = words.iter().map(|word| entry::windows_quote(word)).collect();
    // PowerShell's Start-Process asks for the administrator; the paths go in variables, never into its script
    let script = "$p = Start-Process -FilePath $env:HURAGOK_PROGRAM -ArgumentList $env:HURAGOK_ARGUMENTS -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode";
    let call = Call {
        program: "powershell.exe".into(),
        args: ["-NoProfile", "-NonInteractive", "-Command", script].iter().map(|arg| arg.to_string()).collect(),
        env: vec![("HURAGOK_PROGRAM".into(), helper.to_string_lossy().into_owned()), ("HURAGOK_ARGUMENTS".into(), line.join(" "))],
        terminal: false,
    };
    let ran = run(runner, &call);
    let text = std::fs::read_to_string(&report).unwrap_or_default();
    let _ = std::fs::remove_file(&report);
    account::read_report(&text).ok_or_else(|| {
        if ran.said.contains("canceled by the user") {
            TURNED_DOWN.to_string()
        } else {
            format!("Windows' administrator prompt didn't go through, so nothing was changed: {}", tail(&ran.said))
        }
    })
}

/// Said when Windows' administrator prompt was turned down.
pub const TURNED_DOWN: &str = "Windows' administrator prompt was turned down: nothing was changed";

/// The last few hundred characters of what a tool said, for a message; never nothing (the empty error the boot test
/// found: "couldn't make the task …: " and nothing after).
pub fn tail(said: &str) -> String {
    let said = said.trim();
    if said.is_empty() {
        return "it ended with an error and said nothing".into();
    }
    let start = said.char_indices().rev().nth(299).map_or(0, |(at, _)| at);
    said[start..].replace(['\r', '\n'], " ").replace("  ", " ")
}

/// A Windows build's number, as `sysinfo` reads it (`26200`).
pub fn windows_build() -> Option<u32> {
    sysinfo::System::kernel_version().ok()?.trim().split('.').next_back()?.parse().ok()
}

/// Where the database keeps what starting by itself was last set to (`meta`; carried by the takeover).
const CHOSEN: &str = "autostart_chosen";

/// Starting at boot couldn't be set up on macOS (its administrator prompt turned down, or a step failing and taken
/// back): why. Anything put in for it was already taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootRefused {
    /// Why, as the step that failed said it.
    pub why: String,
}

/// What at login needs, said wherever it's offered instead of at boot.
pub const AT_LOGIN_NEEDS: &str = "At login starts Huragok when you sign in: it needs someone signed in on this computer (or automatic sign-in), and its servers stop when they sign out.";

/// The offer, as the terminal asks it (`[yes]/no`, yes on Enter) and the window's button answers it.
pub const LOGIN_INSTEAD: &str = "Start Huragok when you sign in instead?";

/// What starting at boot can and can't do on a Mac, said up front where it's chosen (decided 2026-12-22, from the
/// audit of 7 December 2026's I1 and I3): macOS's privacy protections keep a program started at boot out of some
/// folders until it's given Full Disk Access, and with FileVault on nothing at all starts after an unplanned restart
/// until someone types the password. Only on macOS.
pub const MAC_AT_BOOT: &str = "On a Mac, at boot: (1) macOS keeps a program started at boot out of Desktop, Documents, \
     Downloads, iCloud Drive and other drives until it has Full Disk Access: if the servers or Huragok's folder are in one \
     of those, give Huragok.app Full Disk Access (System Settings, Privacy & Security, Full Disk Access), again after each \
     update (macOS ties it to the exact build of an app signed as Huragok is), or keep them elsewhere. (2) With FileVault \
     on (a new Mac's default), nothing starts after an unplanned restart (a power cut, a \
     crash) until someone types the password at the Mac, which also signs them in: at boot then does no more than at \
     login. A restart you plan can skip it: sudo fdesetup authrestart.";

/// [`MAC_AT_BOOT`] on macOS, `None` elsewhere.
pub const fn mac_at_boot_said(system: System) -> Option<&'static str> {
    match system {
        System::MacOs => Some(MAC_AT_BOOT),
        _ => None,
    }
}

impl BootRefused {
    /// What happened, plainly: what was refused and why, and that nothing was left half done.
    pub fn said(&self) -> String {
        let why = self.why.trim().trim_end_matches('.');
        format!("Starting at boot couldn't be set up on this computer ({why}). Anything given for it was taken back, so nothing is left half done.")
    }

    /// The recommendation, in plain words.
    pub fn recommend(&self) -> String {
        format!("Recommended: start Huragok at login instead. {AT_LOGIN_NEEDS}")
    }
}

/// Said of a task at boot an earlier copy made on Windows, found in this install's place (the self-test, `huragok
/// autostart`): Windows starts Huragok at login only now, and how to take it off.
pub fn earlier_boot_task(task: &str) -> String {
    format!(
        "{task} is a task at boot an earlier copy of Huragok made: on Windows Huragok starts by itself at login only now \
         (decided 24 December 2026). `huragok autostart login` takes it off and starts Huragok when you sign in (or \
         `huragok autostart off`); taking it off needs an administrator, so Windows asks"
    )
}

/// Said where starting by itself `start` waits for the takeover from the Python Huragok, whose start-at-login item at
/// `item` holds this entry's place ([`Autostart::python_in_the_way`]): what to run once it's taken over.
pub fn waits_for_takeover(item: &Path, start: Start) -> String {
    format!(
        "Starting by itself ({}) waits for the takeover: the Python Huragok's start-at-login item at {} has this entry's \
         name, and the takeover turns it off, keeping it to put back. After `huragok takeover`, run `huragok autostart {}`",
        start.said(),
        item.display(),
        start.word()
    )
}

/// One word for `/bin/sh`: as it is when it can't be misread, otherwise in single quotes (a `'` in it closed, escaped
/// and opened again), so any path reaches root's script whole whatever it's called.
pub fn sh_quote(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c)) {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Waits (up to 20 s) until launchd no longer has `target` (`system/<label>`, `gui/<uid>/<label>`): a job booted out
/// is gone once its process has ended, which `bootout` waits for itself (launchd's own behaviour, assumed: not run on
/// a Mac here); the wait is only so a slow close never meets the next start holding Huragok's lock.
fn gone(target: &str) -> String {
    format!("n=0; while /bin/launchctl print {target} >/dev/null 2>&1 && [ $n -lt 100 ]; do /bin/sleep 0.2; n=$((n+1)); done")
}

/// What root runs to put the LaunchDaemon in and load it (macOS at boot): copied from `from` to `to`, root's and
/// readable (launchd refuses a daemon anyone else may write), allowed again, the LaunchAgent at login booted out first
/// when Huragok moves from it (`agent`: the user's number and the agent's file), then **bootstrapped**, so launchd
/// loads it now and starts Huragok as it does (`RunAtLoad`), not only at the next boot (the pre-release audit's
/// should-fix 4). One already loaded is left loaded. Any step failing takes back what was put in (the daemon removed
/// unless one was there before, `replacing`; the agent loaded again), so nothing is left half done.
pub fn daemon_in(from: &str, to: &str, label: &str, agent: Option<(u32, &str)>, replacing: bool) -> String {
    let (from_q, to_q) = (sh_quote(from), sh_quote(to));
    let mut steps = vec![
        format!("/bin/cp {from_q} {to_q}"),
        format!("/usr/sbin/chown root:wheel {to_q}"),
        format!("/bin/chmod 644 {to_q}"),
        format!("/bin/launchctl enable system/{label}"),
    ];
    let mut undo = Vec::new();
    if !replacing {
        undo.push(format!("/bin/rm -f {to_q}"));
    }
    if let Some((uid, file)) = agent {
        let target = format!("gui/{uid}/{label}");
        steps.push(format!("{{ /bin/launchctl bootout {target} 2>/dev/null; {}; true; }}", gone(&target)));
        undo.push(format!("/bin/launchctl bootstrap gui/{uid} {} 2>/dev/null", sh_quote(file)));
    }
    steps.push(format!("{{ /bin/launchctl bootstrap system {to_q} 2>/dev/null || /bin/launchctl print system/{label} >/dev/null; }}"));
    undo.push("exit 1".into());
    format!("{{ {}; }} || {{ {}; }}", steps.join(" && "), undo.join("; "))
}

/// What root runs to take the LaunchDaemon out (macOS, at boot to at login or off): booted out first when `unload`
/// (Huragok moves to at login now, or isn't running), so launchd lets go of it now; then its file removed.
pub fn daemon_out(to: &str, label: &str, unload: bool) -> String {
    let to_q = sh_quote(to);
    if unload {
        let target = format!("system/{label}");
        format!("{{ /bin/launchctl bootout {target} 2>/dev/null; {}; true; }} && /bin/rm -f {to_q}", gone(&target))
    } else {
        format!("/bin/rm -f {to_q}")
    }
}

/// What macOS's administrator prompt says, setting the LaunchDaemon up (its own window and password box: Huragok never
/// sees the password).
const MAC_PROMPT_ON: &str = "Huragok is to start by itself when this Mac starts, with nobody signed in: a LaunchDaemon that runs Huragok as you, never as root. Setting it up needs an administrator once.";
/// What it says taking the LaunchDaemon off.
const MAC_PROMPT_OFF: &str = "Huragok is no longer to start by itself when this Mac starts: taking its LaunchDaemon off needs an administrator once.";

/// What's in an entry's place.
enum There {
    /// Nothing.
    Nothing,
    /// Huragok's own entry, its text.
    Ours(String),
    /// Something else (the Python version's item, a file of the host's): never started, written over or removed.
    /// Its file and its text.
    Other(PathBuf, String),
}

/// What's said of something else in an entry's place, left as it is.
fn left_alone(file: &Path, text: &str) -> String {
    if entry::is_python_item(text) {
        format!(
            "{} is the Python version's start-at-login item, not this Huragok's: left as it is (the takeover turns it off, keeping it to put back)",
            file.display()
        )
    } else {
        format!("{} isn't Huragok's entry: left as it is", file.display())
    }
}

/// One install's entry for starting by itself: what it's called, what it runs, and where it's written.
#[derive(Clone, Debug)]
pub struct Autostart {
    /// The layout (where a unit, an agent or a daemon goes).
    pub layout: Layout,
    /// What it's called.
    pub names: Names,
    /// What it runs.
    pub entry: Entry,
    /// The data folder is the default one (the Python version's own item is looked for only then: it's that install's).
    pub default: bool,
    /// Windows: this program, run as an administrator for the steps that need one (`huragok _elevated`): taking off a
    /// task at boot an earlier copy made.
    pub helper: PathBuf,
    /// [`Autostart::set`] loaded the entry into the system just now, which starts Huragok if it isn't running (macOS:
    /// a LaunchDaemon bootstrapped, or the LaunchAgent moving back from one, `RunAtLoad`): nothing more to start.
    pub loaded: bool,
}

impl Autostart {
    /// The entry for the program at `program`, started with the data folder `data` (the default one when `default`),
    /// on `layout`'s system, the rest from the environment `env` gives.
    pub fn new(layout: &Layout, program: &Path, data: &Path, default: bool, env: &dyn Fn(&str) -> Option<String>) -> Autostart {
        let names = entry::names(&data.to_string_lossy(), default);
        let var = |name: &str| env(name).filter(|value| !value.is_empty());
        let user = match layout.system {
            System::Windows => {
                let name = var("USERNAME").unwrap_or_default();
                match var("USERDOMAIN") {
                    Some(domain) => format!("{domain}\\{name}"),
                    None => name,
                }
            }
            _ => var("USER").or_else(|| var("LOGNAME")).unwrap_or_default(),
        };
        let name = match layout.system {
            System::Windows => names.task.clone(),
            System::MacOs => names.label.clone(),
            System::Linux => names.unit.trim_end_matches(".service").to_string(),
        };
        let entry = Entry {
            name,
            program: program.to_string_lossy().into_owned(),
            folder: program.parent().unwrap_or(Path::new(".")).to_string_lossy().into_owned(),
            data: data.to_string_lossy().into_owned(),
            user,
            home: var("HOME").unwrap_or_default(),
            temp: var("TMPDIR").unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned()),
            path: var("PATH").unwrap_or_default(),
            linger_ours: false,
        };
        let helper = std::env::current_exe().unwrap_or_else(|_| program.to_path_buf());
        Autostart { layout: layout.clone(), names, entry, default, helper, loaded: false }
    }

    /// Huragok runs for this entry's data folder now (its lock is held).
    fn running(&self) -> bool {
        let data = service::places::DataFolder::new(&service::places::resolve(Path::new(&self.entry.data)));
        service::lock::held(&data)
    }

    /// What an earlier copy gave this account for its task at boot, as this data folder's database keeps it.
    pub fn granted(&self) -> Option<Granted> {
        account::granted(Path::new(&self.entry.data))
    }

    /// Linux: the unit's file.
    pub fn unit_file(&self) -> Option<PathBuf> {
        self.layout.units.as_ref().map(|units| units.join(&self.names.unit))
    }

    /// macOS: the LaunchAgent's file.
    pub fn agent_file(&self) -> Option<PathBuf> {
        self.layout.agents.as_ref().map(|agents| agents.join(format!("{}.plist", self.names.label)))
    }

    /// macOS: the LaunchDaemon's file.
    pub fn daemon_file(&self) -> Option<PathBuf> {
        self.layout.daemons.as_ref().map(|daemons| daemons.join(format!("{}.plist", self.names.label)))
    }

    /// Linux: the file systemd keeps while the user lingers.
    fn linger_file(&self) -> Option<PathBuf> {
        let user = &self.entry.user;
        self.layout.lingering.as_ref().filter(|_| !user.is_empty()).map(|folder| folder.join(user))
    }

    /// Linux: the user lingers (their services start with the computer, nobody signed in).
    fn lingers(&self) -> bool {
        self.linger_file().is_some_and(|file| file.exists())
    }

    /// Linux: the unit is set up for at boot, but the user doesn't linger, so it starts at login until they do: what
    /// to run for at boot, said wherever starting by itself is (`huragok autostart`, the self-test). `None` otherwise.
    pub fn waits_for_lingering(&self) -> Option<String> {
        if self.layout.system != System::Linux || self.lingers() {
            return None;
        }
        match self.there(self.unit_file()) {
            There::Ours(text) if entry::unit_start(&text).0 == Start::Boot => Some(format!(
                "set up for at boot, but lingering is off, so it starts at login until `sudo loginctl enable-linger {}` is run",
                if self.entry.user.is_empty() { "$USER" } else { &self.entry.user }
            )),
            _ => None,
        }
    }

    /// What's in an entry's place: nothing, Huragok's own entry (its text), or something else.
    fn there(&self, file: Option<PathBuf>) -> There {
        let Some(file) = file else { return There::Nothing };
        match std::fs::read(&file) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if entry::is_ours(self.layout.system, &text) { There::Ours(text) } else { There::Other(file, text) }
            }
            // A file that can't be read (a link to nowhere, no permission) is still something in the way
            Err(error) if error.kind() != io::ErrorKind::NotFound => There::Other(file, String::new()),
            Err(_) => There::Nothing,
        }
    }

    /// When it starts by itself now, as the system has it. Only an entry whose text is Huragok's own counts
    /// ([`entry::is_ours`]): the Python version's item in the same place is off as far as this one goes. On Linux a
    /// unit set up for at boot starts at login while the user doesn't linger (lingering refused as it was set up, or
    /// turned off since): said so, never at boot ([`Autostart::waits_for_lingering`]; the audit of 7 December 2026, I4).
    pub fn state(&self, runner: &mut dyn Runner) -> Start {
        match self.layout.system {
            System::Windows => {
                let ran = run(runner, &Call::new("schtasks", &["/Query", "/TN", &self.names.task, "/XML"]));
                if ran.ok { entry::task_start(&ran.said) } else { Start::Off }
            }
            System::Linux => match self.there(self.unit_file()) {
                There::Ours(text) => match entry::unit_start(&text).0 {
                    Start::Boot if !self.lingers() => Start::Login,
                    start => start,
                },
                _ => Start::Off,
            },
            System::MacOs => {
                if matches!(self.there(self.daemon_file()), There::Ours(_)) {
                    Start::Boot
                } else if matches!(self.there(self.agent_file()), There::Ours(_)) {
                    Start::Login
                } else {
                    Start::Off
                }
            }
        }
    }

    /// macOS: what launchd says of this entry's job, for the self-test (the Mac audit of 26 December 2026: what only a
    /// Mac can show, written where the report carries it): whether launchd has it loaded, its state and process, how it
    /// last ended, and the program it runs when that isn't the entry's (launchd keeps a job as it was loaded, the entry's
    /// file written since read at its next load). `None` elsewhere, and when it doesn't start by itself.
    pub fn launchd(&self, runner: &mut dyn Runner) -> Option<String> {
        if self.layout.system != System::MacOs {
            return None;
        }
        let label = &self.names.label;
        let (target, not_loaded) = match self.state(runner) {
            Start::Off => return None,
            Start::Boot => (
                format!("system/{label}"),
                "it loads when the Mac next starts (`huragok autostart boot` loads it now, asking for an administrator)",
            ),
            Start::Login => (
                format!("gui/{}/{label}", uid()),
                "nobody is signed in at the Mac (an entry at login runs only in a signed-in session), or it was written since the last sign-in",
            ),
        };
        let ran = run(runner, &Call::new("launchctl", &["print", &target]));
        Some(if ran.ok {
            format!("launchd ({target}): {}", launchd_said(&ran.said, &self.entry.program))
        } else {
            format!("launchd hasn't loaded {target} (`launchctl print`: {}): {not_loaded}", tail(&ran.said))
        })
    }

    /// The entry's text for `start` (on Windows always the task at login: there's no other).
    pub fn text(&self, start: Start) -> String {
        match self.layout.system {
            System::Windows => entry::windows_task(&self.entry),
            System::Linux => entry::systemd_unit(&self.entry, start),
            System::MacOs => entry::launchd_plist(&self.entry, start),
        }
    }

    /// What setting `start` would write and run, writing and running nothing (`huragok autostart <when> --show`); for
    /// a choice this system doesn't offer (at boot on Windows), why not.
    pub fn show(&self, start: Start) -> String {
        if !start.offered(self.layout.system) {
            return format!("{}.\n", crate::NO_BOOT_ON_WINDOWS);
        }
        let mut out = String::new();
        let name = &self.entry.name;
        let (place, calls): (String, Vec<String>) = match (self.layout.system, start) {
            (_, Start::Off) => (String::new(), Vec::new()),
            (System::Windows, _) => (
                format!("Task Scheduler, as the task {name} (Task Scheduler Library)"),
                vec![
                    format!("schtasks /Create /F /TN {} /XML <this text, in UTF-16>", entry::windows_quote(name)),
                    format!("schtasks /Run /TN {}   (if Huragok isn't running)", entry::windows_quote(name)),
                ],
            ),
            (System::Linux, start) => {
                let mut calls = vec!["systemctl --user daemon-reload".to_string(), format!("systemctl --user enable {}", self.names.unit)];
                if start == Start::Boot {
                    calls.push("loginctl enable-linger   (the user's manager starts with the computer)".into());
                }
                calls.push(format!("systemctl --user start {}   (if Huragok isn't running)", self.names.unit));
                (display(self.unit_file()), calls)
            }
            (System::MacOs, Start::Login) => (
                display(self.agent_file()),
                vec![format!("launchctl enable gui/<uid>/{name}"), format!("launchctl bootstrap gui/<uid> {}   (if Huragok isn't running)", display(self.agent_file()))],
            ),
            (System::MacOs, Start::Boot) => (
                display(self.daemon_file()),
                vec![
                    "as an administrator, once (sudo in a terminal; from the window, macOS's own prompt):".to_string(),
                    format!("  copied there, owned by root:wheel, mode 644; launchctl enable system/{name}"),
                    format!("  launchctl bootout gui/<uid>/{name}   (if it starts at login now: Huragok moves to the daemon)"),
                    format!("  launchctl bootstrap system {}   (launchd loads it now, which starts Huragok)", display(self.daemon_file())),
                ],
            ),
        };
        if start == Start::Off {
            out.push_str(&format!("Off: the entry {name} is taken off, if there is one; a Huragok running keeps running.\n"));
            return out;
        }
        out.push_str(&format!("{} on {}: written to {place}\n\n", start.said(), self.layout.system.name()));
        out.push_str(&self.text(start));
        out.push_str("\nThen:\n");
        for call in calls {
            out.push_str(&format!("  {call}\n"));
        }
        out
    }

    /// Makes it start by itself `start` (or never, `Off`): what was done, line by line, or why it couldn't be. A choice
    /// this system doesn't offer (at boot on Windows, decided 24 December 2026) is refused before anything is done.
    ///
    /// `confirm` asks the user, in plain words, before their account is changed (Windows: taking back "Log on as a
    /// batch job", only one an earlier copy recorded giving for its task at boot): their yes. A no changes nothing about
    /// the account.
    pub fn set(&mut self, start: Start, runner: &mut dyn Runner, confirm: &mut dyn FnMut(&str) -> bool) -> Result<Vec<String>, String> {
        if !start.offered(self.layout.system) {
            return Err(crate::NO_BOOT_ON_WINDOWS.to_string());
        }
        // Never an entry that runs Huragok, and every server it starts, as root: `sudo huragok autostart boot` (at boot
        // "needs an administrator") made macOS's LaunchDaemon run as root, its user taken from USER, which sudo makes
        // root (the audit of 7 December 2026, I5). Huragok asks for the administrator itself where it needs one
        if start != Start::Off && self.layout.system != System::Windows {
            if self.entry.user == "root" {
                return Err("Huragok never runs as root, nor do its servers: run this as the user who owns the servers, without sudo (Huragok asks for an administrator itself where it needs one)".into());
            }
            if self.entry.user.is_empty() {
                return Err("Huragok can't tell which user it would run as (USER and LOGNAME aren't set): run this in your own session".into());
            }
        }
        let now = self.state(runner);
        let mut said = Vec::new();
        if self.default && start != Start::Off {
            self.python_item(&mut said)?;
        }
        self.in_the_way(start)?;
        match self.layout.system {
            System::Windows => self.set_windows(start, now, runner, confirm, &mut said)?,
            System::Linux => self.set_linux(start, runner, &mut said)?,
            System::MacOs => self.set_mac(start, now, runner, &mut said)?,
        }
        said.push(match start {
            Start::Off => "Huragok won't start by itself (a Huragok running keeps running)".to_string(),
            Start::Login if self.layout.system == System::Windows => "Huragok will start by itself at login on Windows: it and its servers run while \
                 you're signed in, and stop when you sign out (Windows' own automatic sign-in, if you turn it on, signs you in after a restart; \
                 Huragok doesn't set it)"
                .to_string(),
            Start::Login => format!(
                "Huragok will start by itself {} on {}: it needs someone signed in, and stops with its servers when they sign out (at boot runs them with nobody signed in)",
                start.said(),
                self.layout.system.name()
            ),
            Start::Boot if self.layout.system == System::Linux && !self.lingers() => format!(
                "Huragok will start by itself at login on Linux until lingering is on (`sudo loginctl enable-linger {}`); then at boot, with nobody signed in",
                if self.entry.user.is_empty() { "$USER" } else { &self.entry.user }
            ),
            Start::Boot => format!(
                "Huragok will start by itself {} on {}, with nobody signed in, and keep its servers up through anyone signing in or out",
                start.said(),
                self.layout.system.name()
            ),
        });
        self.remember(start);
        Ok(said)
    }

    /// Kept in the data folder's database (never making one), as what this install chose.
    fn remember(&self, start: Start) {
        let value = serde_json::json!({ "start": start.word(), "at": account::now() }).to_string();
        account::set_meta(Path::new(&self.entry.data), CHOSEN, Some(&value));
    }

    /// Writes one of Huragok's own lines into this data folder's events (so a remote report shows it).
    fn note(&self, kind: &str, level: &'static str, said: &str) {
        account::event(Path::new(&self.entry.data), kind, level, said);
    }

    /// [`Autostart::set`], and when starting at boot can't be set up on macOS (its administrator prompt turned down, or
    /// a step failing and taken back), said plainly and at login offered instead: `instead` is asked, with why, whether
    /// to start Huragok when the user signs in (the terminal's `[yes]/no`, the window's button). Each step is written as
    /// an event (`HRGK`: `autostart.boot_refused`, `autostart.login_instead`). What it starts as now, and what was done.
    /// (Windows never tries at boot: asked for, it's refused before anything is done, decided 24 December 2026.)
    pub fn set_or_login(
        &mut self,
        start: Start,
        runner: &mut dyn Runner,
        confirm: &mut dyn FnMut(&str) -> bool,
        instead: &mut dyn FnMut(&BootRefused) -> bool,
    ) -> Result<(Start, Vec<String>), String> {
        let why = match self.set(start, runner, confirm) {
            Ok(said) => return Ok((start, said)),
            // macOS's administrator prompt turned down or failing: at login offered
            Err(why) if start == Start::Boot && self.layout.system == System::MacOs => why,
            Err(why) => return Err(why),
        };
        let refused = BootRefused { why };
        self.note("autostart.boot_refused", "warning", &format!("{} {}", refused.said(), refused.recommend()));
        if !instead(&refused) {
            let now = self.state(runner);
            let line = format!("At login wasn't taken instead: Huragok starts by itself {}, as before", now.said());
            self.note("autostart.login_instead", "info", &line);
            return Err(format!(
                "{} {} (`huragok autostart login`; `huragok autostart boot` tries at boot again). Huragok starts by itself {}, as before.",
                refused.said(),
                refused.recommend(),
                now.said()
            ));
        }
        let mut said = vec![refused.said()];
        match self.set(Start::Login, runner, confirm) {
            Ok(more) => {
                self.note("autostart.login_instead", "info", "Starting at boot couldn't be set up, so Huragok starts at login instead, as the user said");
                said.extend(more);
                Ok((Start::Login, said))
            }
            Err(why) => {
                let line = format!("At login couldn't be set up either: {why}");
                self.note("autostart.login_instead", "warning", &line);
                Err(format!("{} {line}", refused.said()))
            }
        }
    }

    /// The Python version's own start-at-login item: never replaced or removed here (it's another install's, until
    /// the swap); where it's in the way, said and refused.
    fn python_item(&self, said: &mut Vec<String>) -> Result<(), String> {
        let Some(item) = &self.layout.python_startup else { return Ok(()) };
        let Ok(text) = std::fs::read_to_string(item) else { return Ok(()) };
        match self.layout.system {
            System::Windows => said.push(format!(
                "The Python version also starts at login, from {}: `huragok takeover` turns it off as this Huragok takes over (keeping it to put back), or both start",
                item.display()
            )),
            _ if text.contains("start.sh") => {
                return Err(format!(
                    "the Python version's start-at-login item is at {} (it runs start.sh), with this entry's name: starting by itself is set after the takeover, which turns it off keeping it to put back (`huragok takeover`, then this again); Huragok never replaces it",
                    item.display()
                ));
            }
            _ => {}
        }
        Ok(())
    }

    /// The Python Huragok's start-at-login item, when it holds this entry's place: on macOS and Linux the default data
    /// folder's LaunchAgent and unit have its names, so starting by itself is set only after the takeover, which turns
    /// the item off keeping it to put back (`huragok takeover --undo` puts it back; one turned off by hand in its window
    /// can't be). Where it is; `None` on Windows (its item has another name: only said), for another data folder's
    /// entry, or when there's none.
    pub fn python_in_the_way(&self) -> Option<PathBuf> {
        if !self.default || self.layout.system == System::Windows {
            return None;
        }
        let item = self.layout.python_startup.as_ref()?;
        let text = std::fs::read_to_string(item).ok()?;
        entry::is_python_item(&text).then(|| item.clone())
    }

    /// Something else in the place `start` writes this entry (the Python version's item, a file of the host's): never
    /// written over (the pre-release audit's should-fix 10), refused and said.
    fn in_the_way(&self, start: Start) -> Result<(), String> {
        let place = match (self.layout.system, start) {
            (_, Start::Off) | (System::Windows, _) => None,
            (System::Linux, _) => self.unit_file(),
            (System::MacOs, Start::Login) => self.agent_file(),
            (System::MacOs, Start::Boot) => self.daemon_file(),
        };
        match self.there(place) {
            There::Other(file, text) => Err(format!("{}; move it away first to set Huragok's own there", left_alone(&file, &text))),
            _ => Ok(()),
        }
    }

    /// Runs `steps` as an administrator, behind one UAC prompt ([`elevate`]). What changed is said and kept; the first
    /// failure is the error.
    fn elevate(&self, steps: &[Step], runner: &mut dyn Runner, said: &mut Vec<String>) -> Result<(), String> {
        let done = elevate(&self.helper, steps, runner)?;
        let user = self.entry.user.clone();
        let data = Path::new(&self.entry.data);
        let mut failure: Option<String> = None;
        for step in &done {
            match (&step.step, step.ok) {
                (Step::Revoke(_), true) => {
                    let line = if step.changed {
                        format!(
                            "Took \"{}\" back from your account ({user}), as you said: an earlier copy of Huragok had given it for its task at boot",
                            account::RIGHT_SAID
                        )
                    } else {
                        format!("Your account ({user}) no longer held \"{}\": nothing to take back", account::RIGHT_SAID)
                    };
                    account::note(data, None, &line);
                    said.push(line);
                }
                (Step::Revoke(_), false) => said.push(format!(
                    "Couldn't take \"{}\" back from your account: {}; `huragok autostart off` asks again",
                    account::RIGHT_SAID,
                    tail(&step.said)
                )),
                (Step::RemoveTask(name), true) => said.push(format!("Took off the task {name} (at boot, an earlier copy's)")),
                (Step::RemoveTask(name), false) => failure = Some(format!("couldn't take off the task {name}: {}", tail(&step.said))),
                // Never one of starting by itself's steps (`carried::take_over`'s)
                (Step::TakeOver { folder, .. }, true) => said.push(format!("Took {folder} over for your account")),
                (Step::TakeOver { folder, .. }, false) => failure = Some(format!("couldn't take {folder} over: {}", tail(&step.said))),
            }
        }
        match failure {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// Windows: the task at login, the user's own (no administrator), made or taken off. A task at boot an earlier copy
    /// made (before 24 December 2026) is taken off on the way, as only an administrator may (one UAC prompt, unless this
    /// runs as one), and "Log on as a batch job", when this data folder records that Huragok gave it for that task, is
    /// offered back, asking first, behind the same prompt. Nothing here ever gives the right or makes a task at boot.
    fn set_windows(
        &mut self,
        start: Start,
        now: Start,
        runner: &mut dyn Runner,
        confirm: &mut dyn FnMut(&str) -> bool,
        said: &mut Vec<String>,
    ) -> Result<(), String> {
        let task = self.names.task.clone();
        // The right an earlier copy gave for its task at boot, offered back (asking again each time it's kept)
        let mut give_back = None;
        if let Some(granted) = self.granted() {
            if confirm(&account::revoke_question(&granted.user)) {
                give_back = Some(granted);
            } else {
                said.push(account::kept_line(&granted.user));
            }
        }
        let delete = Call::new("schtasks", &["/Delete", "/F", "/TN", &task]);
        if now == Start::Boot {
            // An administrator's task: taken off at once when this runs as one and no right is to go back with it,
            // otherwise behind the prompt, the right going too (if it does)
            let direct = give_back.is_none().then(|| run(runner, &delete));
            match direct {
                Some(ran) if ran.ok => said.push(format!("Took off the task {task} (at boot, an earlier copy's)")),
                _ => {
                    said.push(format!(
                        "{task} is a task at boot an earlier copy made: on Windows Huragok starts by itself at login only now, and taking it off needs an administrator: Windows asks (a UAC prompt)"
                    ));
                    let mut steps = vec![Step::RemoveTask(task.clone())];
                    steps.extend(give_back.take().map(|granted| Step::Revoke(granted.sid)));
                    self.elevate(&steps, runner, said)?;
                }
            }
        } else if now == Start::Login && start == Start::Off {
            // The user's own task: theirs to take off
            let ran = run(runner, &delete);
            if !ran.ok {
                return Err(format!("couldn't take off the task {task}: {}", tail(&ran.said)));
            }
            said.push(format!("Took off the task {task}"));
        }
        if let Some(granted) = give_back.take() {
            said.push("Taking the right back needs an administrator: Windows asks (a UAC prompt)".into());
            self.elevate(&[Step::Revoke(granted.sid)], runner, said)?;
        }
        if start == Start::Off {
            return Ok(());
        }
        // At login: the user's own task, made afresh (one there before is replaced)
        let file = scratch_file("task", "xml");
        std::fs::write(&file, entry::utf16(&self.text(start))).map_err(|error| format!("couldn't write the task's file {}: {error}", file.display()))?;
        let path = file.to_string_lossy().into_owned();
        let ran = run(runner, &Call::new("schtasks", &["/Create", "/F", "/TN", &task, "/XML", &path]));
        let _ = std::fs::remove_file(&file);
        if !ran.ok {
            return Err(format!("couldn't make the task {task}: {}", tail(&ran.said)));
        }
        said.push(format!("Made the task {task} in Task Scheduler"));
        Ok(())
    }

    fn set_linux(&mut self, start: Start, runner: &mut dyn Runner, said: &mut Vec<String>) -> Result<(), String> {
        let Some(file) = self.unit_file() else { return Err("no folder for systemd's user units".into()) };
        let unit = self.names.unit.clone();
        let before = match self.there(Some(file.clone())) {
            There::Ours(text) => Some(entry::unit_start(&text)),
            There::Nothing => None,
            // Never Huragok's to remove (or, turning it on, to write over: refused before here)
            There::Other(file, text) => {
                said.push(left_alone(&file, &text));
                return Ok(());
            }
        };
        let ours_before = before.is_some_and(|(_, ours)| ours);
        let lingering = self.lingers();
        let mut ours = ours_before && lingering;
        if start != Start::Boot && ours {
            let ran = run(runner, &Call::new("loginctl", &["disable-linger"]));
            if ran.ok {
                said.push("Turned lingering off again (Huragok had turned it on)".into());
            } else {
                said.push(format!("Couldn't turn lingering off ({}); `loginctl disable-linger` does", tail(&ran.said)));
            }
            ours = false;
        }
        if start == Start::Off {
            if before.is_none() {
                return Ok(());
            }
            let ran = run(runner, &Call::new("systemctl", &["--user", "disable", &unit]));
            if !ran.ok {
                said.push(format!("systemctl --user disable {unit} didn't work ({}); the file is gone anyway", tail(&ran.said)));
            }
            std::fs::remove_file(&file).map_err(|error| format!("couldn't remove {}: {error}", file.display()))?;
            let _ = run(runner, &Call::new("systemctl", &["--user", "daemon-reload"]));
            said.push(format!("Removed {}", file.display()));
            return Ok(());
        }
        if start == Start::Boot && !lingering {
            let ran = run(runner, &Call::new("loginctl", &["enable-linger"]));
            if ran.ok {
                ours = true;
                said.push("Turned lingering on: your user's services start with the computer, before anyone logs in".into());
            } else {
                let user = if self.entry.user.is_empty() { "$USER".to_string() } else { self.entry.user.clone() };
                said.push(format!(
                    "Couldn't turn lingering on ({}): until `sudo loginctl enable-linger {user}` is run, Huragok starts at login only",
                    tail(&ran.said)
                ));
            }
        }
        self.entry.linger_ours = ours;
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
        std::fs::write(&file, self.text(start)).map_err(|error| format!("couldn't write {}: {error}", file.display()))?;
        said.push(format!("Wrote {}", file.display()));
        let reload = run(runner, &Call::new("systemctl", &["--user", "daemon-reload"]));
        let enable = if reload.ok { run(runner, &Call::new("systemctl", &["--user", "enable", &unit])) } else { reload };
        if !enable.ok {
            // Taken away again, so it's never said to be on when it isn't (the Python version left it, and W said ON)
            let _ = std::fs::remove_file(&file);
            return Err(format!(
                "systemctl --user enable {unit} failed: {} (systemd isn't running for this user?); nothing was left behind",
                tail(&enable.said)
            ));
        }
        said.push(format!("Enabled {unit} (systemctl --user)"));
        Ok(())
    }

    /// Runs `script` (`/bin/sh`'s) as root behind one administrator's question: `sudo` in a terminal, which asks for
    /// the password there; without one (the window, opened from Finder or apart from a terminal), macOS's own
    /// administrator prompt (`osascript`'s `with administrator privileges`), as Windows asks through UAC. `sudo` had
    /// no terminal to ask in there, so at boot chosen in the window failed with the reason only in the startup log
    /// (the pre-release audit's should-fix 3). The script goes to `osascript` as an argument, never into AppleScript's
    /// own text. Huragok never sees or keeps a password.
    fn as_root(&self, script: &str, prompt: &str, runner: &mut dyn Runner) -> Result<(), String> {
        if runner.terminal() {
            let ran = run(runner, &Call { terminal: true, ..Call::new("sudo", &["/bin/sh", "-c", script]) });
            return if ran.ok {
                Ok(())
            } else {
                Err("sudo didn't do it (the password wasn't taken, or a step failed and what it did was taken back): nothing is left half done".into())
            };
        }
        let call = Call::new(
            "/usr/bin/osascript",
            &["-e", "on run argv", "-e", "do shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges", "-e", "end run", script, prompt],
        );
        let ran = run(runner, &call);
        if ran.ok {
            Ok(())
        } else if ran.said.contains("-128") || ran.said.to_lowercase().contains("user canceled") {
            Err("macOS's administrator prompt was turned down: nothing was changed".into())
        } else {
            Err(format!("macOS's administrator prompt didn't go through, so nothing is left half done: {}", tail(&ran.said)))
        }
    }

    /// How an administrator is asked for, said before it is.
    fn admin_said(&self, what: &str, runner: &mut dyn Runner, file: &Path) -> String {
        if runner.terminal() {
            format!("{what} needs an administrator: sudo asks for your password ({})", file.display())
        } else {
            format!("{what} needs an administrator: macOS asks for an administrator's name and password in its own window ({})", file.display())
        }
    }

    fn set_mac(&mut self, start: Start, now: Start, runner: &mut dyn Runner, said: &mut Vec<String>) -> Result<(), String> {
        let (Some(agent), Some(daemon)) = (self.agent_file(), self.daemon_file()) else {
            return Err("no folder for LaunchAgents".into());
        };
        let label = self.names.label.clone();
        let user = uid();
        let to = daemon.to_string_lossy().into_owned();
        // Turning starting by itself off never stops a Huragok that's running: launchd lets go of its job only when
        // Huragok isn't running
        let running = self.running();
        if now == Start::Boot && start != Start::Boot {
            // To at login: off the daemon now (Huragok with it, started again under the agent below); off: unloaded
            // unless Huragok runs under it
            let unload = start == Start::Login || !running;
            said.push(self.admin_said("Taking the LaunchDaemon off", runner, &daemon));
            self.as_root(&daemon_out(&to, &label, unload), MAC_PROMPT_OFF, runner)
                .map_err(|why| format!("couldn't take {} off: {why}", daemon.display()))?;
            said.push(if unload {
                format!("Removed {} and let launchd go of it", daemon.display())
            } else {
                format!("Removed {}: the Huragok running under it keeps running until it stops or the Mac restarts", daemon.display())
            });
        }
        let agent_ours = matches!(self.there(Some(agent.clone())), There::Ours(_));
        match self.there(Some(agent.clone())) {
            There::Ours(_) if start == Start::Off => {
                std::fs::remove_file(&agent).map_err(|error| format!("couldn't remove {}: {error}", agent.display()))?;
                said.push(format!("Removed {}", agent.display()));
                if !running {
                    // launchd lets go of it now too (the takeover's undo then loads the Python item of the same label)
                    let _ = run(runner, &Call::new("launchctl", &["bootout", &format!("gui/{user}/{label}")]));
                }
            }
            // Never Huragok's to remove: the Python version's item in the default install's place, say
            There::Other(file, text) if start == Start::Off => said.push(left_alone(&file, &text)),
            _ => {}
        }
        match start {
            Start::Off => {}
            Start::Login => {
                let folder = agent.parent().unwrap_or(Path::new("."));
                std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
                std::fs::write(&agent, self.text(start)).map_err(|error| format!("couldn't write {}: {error}", agent.display()))?;
                said.push(format!("Wrote {}", agent.display()));
                // The file alone is enough, unless someone turned it off by hand (`launchctl disable`)
                let ran = run(runner, &Call::new("launchctl", &["enable", &format!("gui/{user}/{label}")]));
                if !ran.ok {
                    said.push(format!("launchctl enable didn't work ({}); that matters only if it was turned off by hand", tail(&ran.said)));
                }
                if now == Start::Boot {
                    // Moved off the daemon (Huragok with it, if it ran there): loaded under the agent now, which starts it
                    let ran = run(runner, &Call::new("launchctl", &["bootstrap", &format!("gui/{user}"), &agent.to_string_lossy()]));
                    if ran.ok {
                        self.loaded = true;
                        said.push("Loaded it into launchd, which starts Huragok under it now if it isn't running (its servers kept running)".into());
                    } else {
                        said.push(format!("Couldn't load it now ({}): `huragok` starts Huragok, and so does your next sign-in", tail(&ran.said)));
                    }
                }
                said.push("macOS may say a background item was added; for a Mac that comes back by itself after a restart, turn on automatic login".into());
            }
            Start::Boot => {
                let file = scratch_file("daemon", "plist");
                std::fs::write(&file, self.text(start)).map_err(|error| format!("couldn't write {}: {error}", file.display()))?;
                said.push(self.admin_said("A LaunchDaemon", runner, &daemon));
                let (from, agent_text) = (file.to_string_lossy().into_owned(), agent.to_string_lossy().into_owned());
                let script = daemon_in(&from, &to, &label, agent_ours.then_some((user, agent_text.as_str())), now == Start::Boot);
                let done = self.as_root(&script, MAC_PROMPT_ON, runner);
                let _ = std::fs::remove_file(&file);
                done?;
                said.push(format!("Wrote {}", daemon.display()));
                said.push("Loaded it into launchd, which starts Huragok under it now if it isn't running".into());
                self.loaded = true;
                if agent_ours {
                    std::fs::remove_file(&agent).map_err(|error| format!("couldn't remove {}: {error}", agent.display()))?;
                    said.push(format!("Removed {}: Huragok moved from it to the LaunchDaemon, its servers kept running", agent.display()));
                }
            }
        }
        Ok(())
    }

    /// Starts Huragok through its entry now, so the system keeps it up (a crash started again) and, at boot, outside
    /// anyone's session; or why it couldn't. For a service that isn't running: one that is would end at once.
    ///
    /// The task at boot lets its user run it (its permissions). **A LaunchDaemon can't be started this way by its
    /// user:** it's in launchd's system domain, which only root may start (`launchctl kickstart system/<label>`), and a
    /// command or the window never asks for a password just to start Huragok. So `sudo -n`: it works only while sudo
    /// still remembers the password (minutes after `huragok autostart boot` in the same terminal); otherwise it fails,
    /// saying so, and the caller starts Huragok in this session (until the next boot, when launchd starts it). Setting
    /// at boot loads the daemon (`launchctl bootstrap`), which starts Huragok then and there (`RunAtLoad`,
    /// [`Autostart::loaded`]), so a fresh at boot needs no start from here (the pre-release audit's should-fix 4).
    pub fn start_now(&self, runner: &mut dyn Runner) -> Result<(), String> {
        // Only through an entry of Huragok's own: the Python version's item in its place would start the Python
        // Huragok, which its marker ends at once during a takeover (the pre-release audit's release-blocker 2)
        let own = |file: Option<PathBuf>| matches!(self.there(file), There::Ours(_));
        let call = match self.layout.system {
            System::Windows => Call::new("schtasks", &["/Run", "/TN", &self.names.task]),
            System::Linux if !own(self.unit_file()) => return Err("there's no systemd unit of Huragok's own".into()),
            System::Linux => Call::new("systemctl", &["--user", "start", &self.names.unit]),
            System::MacOs if own(self.daemon_file()) => {
                Call::new("sudo", &["-n", "/bin/launchctl", "kickstart", &format!("system/{}", self.names.label)])
            }
            System::MacOs => {
                // Loaded already (at login): started again; not loaded yet (just written): loaded, which starts it
                let Some(agent) = self.agent_file().filter(|file| own(Some(file.clone()))) else {
                    return Err("there's no LaunchAgent of Huragok's own".into());
                };
                let domain = format!("gui/{}", uid());
                let target = format!("{domain}/{}", self.names.label);
                // launchd keeps a job as it was loaded: one loaded from another file under this label (the Python
                // version's item, whose unloading the takeover couldn't do, or this entry before its program changed)
                // is let go first, so the start runs this entry's program and never the Python Huragok (the Mac audit
                // of 26 December 2026; the pre-release audit's release-blocker 2 at launchd's end)
                let print = run(runner, &Call::new("launchctl", &["print", &target]));
                let other = print.ok.then(|| launchd_value(&print.said, "program")).flatten().filter(|runs| *runs != self.entry.program);
                if other.is_some() {
                    let _ = run(runner, &Call::new("launchctl", &["bootout", &target]));
                    // Gone once its process has ended (a moment); loaded again too soon, launchd would refuse it
                    for _ in 0..50 {
                        if !run(runner, &Call::new("launchctl", &["print", &target])).ok {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                } else if run(runner, &Call::new("launchctl", &["kickstart", &target])).ok {
                    return Ok(());
                }
                Call::new("launchctl", &["bootstrap", &domain, &agent.to_string_lossy()])
            }
        };
        let ran = run(runner, &call);
        if ran.ok { Ok(()) } else { Err(format!("`{}` didn't work: {}", call.line(), tail(&ran.said))) }
    }
}

/// What `launchctl print`'s answer for a job says, in a line: its state and process, how many times launchd ran it,
/// how it last ended, and the program it runs when that isn't `program`, the entry's. Its answer is for people, not
/// programs (its words may change between macOS versions): only the job's own `key = value` lines are read (one tab
/// in), and anything not found is left out.
pub fn launchd_said(print: &str, program: &str) -> String {
    let value = |key: &str| launchd_value(print, key);
    let mut said = vec![value("state").unwrap_or_else(|| "loaded".into())];
    if let Some(pid) = value("pid") {
        said.push(format!("process {pid}"));
    }
    if let Some(runs) = value("runs") {
        said.push(format!("started {runs} time{} since it was loaded", if runs == "1" { "" } else { "s" }));
    }
    if let Some(code) = value("last exit code") {
        said.push(format!("last exit code {code}"));
    }
    if let Some(signal) = value("last terminating signal") {
        said.push(format!("last ended by {signal}"));
    }
    if let Some(runs) = value("program").filter(|runs| runs != program) {
        said.push(format!("it runs {runs} as it was loaded, while its file names {program}: the file is read at its next load"));
    }
    said.join(", ")
}

/// One of a job's own `key = value` lines in `launchctl print`'s answer (one tab in: never one of a block inside it).
fn launchd_value(print: &str, key: &str) -> Option<String> {
    print.lines().filter(|line| line.starts_with('\t') && !line.starts_with("\t\t")).find_map(|line| {
        let (name, value) = line.trim().split_once(" = ")?;
        (name == key).then(|| value.trim().to_string())
    })
}

fn display(path: Option<PathBuf>) -> String {
    path.map(|path| path.display().to_string()).unwrap_or_default()
}

/// This user's number, for launchd's domain.
fn uid() -> u32 {
    #[cfg(unix)]
    {
        rustix::process::getuid().as_raw()
    }
    #[cfg(not(unix))]
    {
        0
    }
}

/// A file of its own in the temporary folder for an entry's text on its way in (one per call: two at once never share).
fn scratch_file(what: &str, ending: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("huragok-{what}-{}-{n}.{ending}", std::process::id()))
}
