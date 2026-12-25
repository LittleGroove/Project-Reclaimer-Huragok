//! What starting by itself writes (D14), as text: the scheduled task on Windows (at login only, decided 24 December
//! 2026), the LaunchAgent or LaunchDaemon on macOS, the systemd user unit on Linux, and the Linux desktop file. Pure
//! functions of an [`Entry`], so every system's text is tested on any system, and `huragok autostart <when> --show`
//! prints exactly what would be written.
//!
//! What every entry holds to, whatever the system:
//! - **It runs `huragok service --autostarted`,** which picks the running servers back up, ends at once and without
//!   an error when Huragok already runs, and doesn't come back behind the host's back once they've stopped it (until
//!   the computer next starts; the host starts it again at any time, through the entry).
//! - **Stopping it never stops the servers:** `KillMode=process` on Linux, `AbandonProcessGroup` on macOS (the
//!   Python version's audit 2026-11, 1.3: systemd's default killed every server in the unit's group), and on Windows
//!   the servers are started outside the task's job (`process`'s `CREATE_BREAKAWAY_FROM_JOB`).
//! - **Nothing watches it from outside (D19):** Huragok keeps itself well (`service::keeper`: a panic or its own loop
//!   stuck starts it afresh). The OS's own restart that costs nothing stays (`Restart=on-failure`, `KeepAlive` on a
//!   failed exit), and so does the Windows task's `RestartOnFailure`: Task Scheduler tries again up to 3 times, a
//!   minute apart, only when it couldn't start Huragok at all. Once Huragok runs, nothing outside looks at it again.
//! - **It never takes the servers' frame rate:** normal priority on Windows (Task Scheduler's own is below normal),
//!   `ProcessType Interactive` on macOS.
//! - **Every path works whatever it's called:** a space, an accent, `%`, `$`, quotes, `&` (the Python version's
//!   `test_the_startup_item_works_whatever_the_folder_is_called`).

use crate::Start;

/// Which system an entry is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// Windows: a scheduled task at login, a Start menu shortcut.
    Windows,
    /// macOS: a LaunchAgent (at login) or a LaunchDaemon (at boot).
    MacOs,
    /// Linux: a systemd user unit (at boot: with lingering), a desktop file.
    Linux,
}

impl System {
    /// The system this program runs on.
    pub const fn this() -> System {
        if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::MacOs
        } else {
            System::Linux
        }
    }

    /// Its name, as people say it.
    pub const fn name(self) -> &'static str {
        match self {
            System::Windows => "Windows",
            System::MacOs => "macOS",
            System::Linux => "Linux",
        }
    }
}

/// launchd's label, and systemd's unit and the shortcut's name, for the default data folder.
pub const LABEL: &str = "io.github.littlegroove.huragok";
/// The name of everything for the default data folder (the task, the unit, the shortcut).
pub const NAME: &str = "Huragok";
/// The folders a LaunchAgent's PATH always has (Homebrew on Apple Silicon, then on Intel, then the system's own): a
/// LaunchAgent starts with only the system's folders, and `wine` for a Windows server program is in Homebrew's.
pub const MAC_PATH: [&str; 6] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];
/// What the program is, in its entries' descriptions.
pub const ABOUT: &str = "keeps Project Reclaimer servers up and watches over their players";

/// What an entry runs and what it's called: every part already a plain string for its system.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The task's, unit's or label's name ([`names`]).
    pub name: String,
    /// The installed program.
    pub program: String,
    /// Its folder: the working folder, so nothing holds the data folder (moving it) or a server's.
    pub folder: String,
    /// The data folder Huragok is started with (the one a command names, or the default: the pointer inside it is
    /// followed, so moving the data never changes the entry).
    pub data: String,
    /// Who it runs as: `DOMAIN\user` on Windows, the user's name on macOS and Linux.
    pub user: String,
    /// macOS: their home folder, and their temporary folder (a LaunchDaemon has neither, and the local connection's
    /// socket goes in the temporary folder: the commands and the window must find it there).
    pub home: String,
    /// macOS: as above.
    pub temp: String,
    /// macOS: the PATH the host has as it's set up (before [`MAC_PATH`]).
    pub path: String,
    /// Linux: lingering was turned on by Huragok (turned off again with the entry).
    pub linger_ours: bool,
}

/// What everything is called for a data folder: [`NAME`] and [`LABEL`] for the default one, and for any other (a test
/// install, a second Huragok) a name of its own from the folder's name and its hash, so two never share an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    /// The Windows task (`Huragok`, `Huragok-<folder>-<hash>`).
    pub task: String,
    /// The systemd unit's file (`huragok.service`, `huragok-<hash>.service`).
    pub unit: String,
    /// launchd's label (`io.github.littlegroove.huragok`, `….huragok.<hash>`).
    pub label: String,
    /// The shortcut's or desktop file's name, without its ending (`Huragok`, `Huragok <folder> <hash>`).
    pub shortcut: String,
}

/// The names for the data folder `data` (as it's named to the program: the default, or `--data`'s).
pub fn names(data: &str, default: bool) -> Names {
    if default {
        return Names { task: NAME.into(), unit: "huragok.service".into(), label: LABEL.into(), shortcut: NAME.into() };
    }
    let key = data.to_lowercase();
    let hash = format!("{:016x}", service::places::fnv(&key));
    let short = &hash[..8];
    let folder: String = data
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .take(40)
        .collect();
    let folder = folder.trim_matches('-');
    let folder = if folder.is_empty() { "data".to_string() } else { folder.to_string() };
    Names {
        task: format!("{NAME}-{folder}-{short}"),
        unit: format!("huragok-{hash}.service"),
        label: format!("{LABEL}.{hash}"),
        shortcut: format!("{NAME} {folder} {short}"),
    }
}

/// What the entry runs after the program: the service, started by the system, with its data folder.
pub fn arguments(entry: &Entry) -> Vec<String> {
    vec!["service".into(), "--autostarted".into(), "--data".into(), entry.data.clone()]
}

// ---- quoting ----------------------------------------------------------------------------------------------------------

/// Text inside an XML element (a task's or a property list's): `&`, `<` and `>` escaped (quotes need nothing there).
pub fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// One argument on a Windows command line, as programs read theirs back (`CommandLineToArgvW`): quoted when it has
/// a space, a tab or a quote (or is empty), backslashes doubled only before a quote, a quote escaped.
pub fn windows_quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            other => {
                out.push_str(&"\\".repeat(slashes));
                out.push(other);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// A Windows command line read back into its words, as a program reads its arguments (`CommandLineToArgvW`'s rules
/// after the program's name): what [`windows_quote`] wrote comes back as it was.
pub fn windows_split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        if chars.peek().is_none() {
            return words;
        }
        let (mut word, mut quoted, mut slashes) = (String::new(), false, 0usize);
        while let Some(&c) = chars.peek() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    word.push_str(&"\\".repeat(slashes / 2));
                    if slashes % 2 == 1 {
                        word.push('"');
                    } else {
                        quoted = !quoted;
                    }
                    slashes = 0;
                }
                ' ' | '\t' if !quoted => break,
                other => {
                    word.push_str(&"\\".repeat(slashes));
                    word.push(other);
                    slashes = 0;
                }
            }
            chars.next();
        }
        word.push_str(&"\\".repeat(slashes));
        words.push(word);
    }
}

/// One word of a unit's `ExecStart=`: quoted (a space in the path), with systemd's own specials escaped (the Python
/// version's `systemd_quote`).
pub fn systemd_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
    format!("\"{escaped}\"")
}

/// A path as a unit's setting takes it (`WorkingDirectory=`): `%` starts one of systemd's specifiers.
pub fn systemd_path(value: &str) -> String {
    value.replace('%', "%%")
}

/// One argument of a desktop file's `Exec=` (the Desktop Entry spec): quoted, with `"`, `` ` ``, `$` and `\` escaped
/// inside the quotes, `%` doubled (a field code otherwise), then the key file's own `\` escape.
pub fn desktop_quote(arg: &str) -> String {
    let mut quoted = String::from('"');
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\")
}

// ---- Windows ----------------------------------------------------------------------------------------------------------

/// The scheduled task, as Task Scheduler's XML (registered with `schtasks /Create /XML`, the file in UTF-16). **At
/// login only** (decided 24 December 2026): there's no task at boot on Windows any more.
///
/// - A logon trigger for this user alone, run with their own token, at their own rights: no administrator needed (a
///   trigger for any user would need one). Huragok and its servers run while they're signed in.
/// - Settings Task Scheduler would otherwise default against a server: it would stop it after 3 days, on battery, or
///   when idle ends, and run it below normal priority with low I/O.
/// - `RestartOnFailure`: up to 3 more tries, a minute apart, only when Task Scheduler couldn't start the program at all
///   (a start that failed; never a program that ran and ended). Nothing repeats and nothing watches it once it runs
///   (D19).
pub fn windows_task(entry: &Entry) -> String {
    let user = xml(&entry.user);
    let trigger = format!("    <LogonTrigger>\n      <Enabled>true</Enabled>\n      <UserId>{user}</UserId>\n    </LogonTrigger>");
    let arguments: Vec<String> = arguments(entry).iter().map(|arg| windows_quote(arg)).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Huragok</Author>
    <Description>{description}</Description>
    <URI>\{name}</URI>
  </RegistrationInfo>
  <Triggers>
{trigger}
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{program}</Command>
      <Arguments>{arguments}</Arguments>
      <WorkingDirectory>{folder}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#,
        description = xml(&format!(
            "Starts Huragok in the background when you log in: it {ABOUT}. Stopping Huragok never stops the servers."
        )),
        name = xml(&entry.name),
        program = xml(&entry.program),
        arguments = xml(&arguments.join(" ")),
        folder = xml(&entry.folder),
    )
}

/// The task's text as `schtasks /Create /XML` reads it: UTF-16, little-endian, with its byte order mark.
pub fn utf16(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// Which start a task's XML (as `schtasks /Query /XML` gives it) is: its trigger's kind. A boot trigger is only ever
/// an earlier copy's (before 24 December 2026), found so it can be taken off.
pub fn task_start(xml: &str) -> Start {
    if xml.contains("<BootTrigger") {
        Start::Boot
    } else if xml.contains("<LogonTrigger") {
        Start::Login
    } else {
        Start::Off
    }
}

// ---- Linux ------------------------------------------------------------------------------------------------------------

/// How a unit of Huragok's own begins: its first line ([`unit_marker`]).
pub const UNIT_MARK: &str = "# Huragok starts by itself: ";

/// The first line of the unit: which start it is (lingering is the only difference), and whether Huragok turned
/// lingering on (so turning the entry off turns it off again, and never one the host had on before).
pub fn unit_marker(start: Start, linger_ours: bool) -> String {
    let ours = if linger_ours { ", lingering turned on by Huragok" } else { "" };
    format!("{UNIT_MARK}{}{ours}", start.said())
}

/// Whether an entry's text is Huragok's own, as this program writes it: a unit whose first line is
/// [`unit_marker`]'s, a property list or a task that runs `service --autostarted`. Anything else in an entry's place
/// is never taken for Huragok's, nor started, written over or removed through it: on macOS and Linux the Python
/// version's start-at-login item has the default install's names (its LaunchAgent, its unit), and reading it as
/// Huragok's started the Python Huragok in place of this one, and `autostart off` deleted it (the pre-release audit
/// of 4 December 2026, its release-blocker 2 and should-fix 10).
pub fn is_ours(system: System, text: &str) -> bool {
    match system {
        System::Linux => text.lines().next().is_some_and(|first| first.starts_with(UNIT_MARK)),
        System::MacOs => text.contains("<string>service</string>") && text.contains("<string>--autostarted</string>"),
        System::Windows => text.contains("service --autostarted"),
    }
}

/// An item of the Python version's (it runs its start script), as a message names it.
pub fn is_python_item(text: &str) -> bool {
    text.contains("start.sh") || text.contains("start.cmd")
}

/// The systemd user unit. At login it starts with the user's first session; at boot the user lingers, so their
/// manager starts with the computer and the unit with it (a system unit would have no `XDG_RUNTIME_DIR`, and the
/// commands and the window would look for Huragok's connection somewhere else).
pub fn systemd_unit(entry: &Entry, start: Start) -> String {
    let words: Vec<String> = std::iter::once(&entry.program).chain(arguments(entry).iter()).map(|arg| systemd_quote(arg)).collect();
    format!(
        "{marker}\n\
         [Unit]\n\
         Description=Huragok: {ABOUT}\n\
         After=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exec}\n\
         WorkingDirectory={folder}\n\
         Environment=HURAGOK_STARTED_BY=systemd\n\
         # Only Huragok is told to stop: it closes and leaves the game servers running, and picks them up when it starts\n\
         # again. With systemd's default, every server in the unit's group was killed with it, mid-game.\n\
         KillMode=process\n\
         Restart=on-failure\n\
         RestartSec=10\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        marker = unit_marker(start, entry.linger_ours),
        exec = words.join(" "),
        folder = systemd_path(&entry.folder),
    )
}

/// What a unit's first line says: its start, and whether Huragok turned lingering on.
pub fn unit_start(text: &str) -> (Start, bool) {
    let first = text.lines().next().unwrap_or("");
    let Some(rest) = first.strip_prefix(UNIT_MARK) else { return (Start::Login, false) };
    let start = if rest.starts_with(Start::Boot.said()) { Start::Boot } else { Start::Login };
    (start, rest.contains("lingering turned on by Huragok"))
}

/// The desktop file: Huragok in the desktop's list of programs (its window; the program already starts the service),
/// shown with the icon of that name in the user's icon theme (`program::icon_files` puts it there).
pub fn desktop_file(program: &str, data: Option<&str>, icon: &str) -> String {
    let mut exec = desktop_quote(program);
    if let Some(data) = data {
        exec.push_str(" --data ");
        exec.push_str(&desktop_quote(data));
    }
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Huragok\n\
         GenericName=Game server manager\n\
         Comment=Huragok {ABOUT}\n\
         Exec={exec}\n\
         Icon={icon}\n\
         Terminal=false\n\
         Categories=Network;Game;\n"
    )
}

// ---- macOS ------------------------------------------------------------------------------------------------------------

/// The PATH a LaunchAgent or LaunchDaemon gets: the host's own, then [`MAC_PATH`], each folder once.
pub fn mac_path(own: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for folder in own.split(':').chain(MAC_PATH) {
        if !folder.is_empty() && !seen.contains(&folder) {
            seen.push(folder);
        }
    }
    seen.join(":")
}

/// The LaunchAgent (at login) or LaunchDaemon (at boot, run as the user), as a property list.
///
/// - `RunAtLoad`, and `KeepAlive` on a failed exit only: a crash starts it again, the host's stop stays stopped.
/// - `AbandonProcessGroup`: only Huragok is stopped with the job; launchd would otherwise kill what's left in its
///   group, the servers.
/// - `ProcessType Interactive`: launchd would otherwise throttle the job's processor and disk use, and its servers'.
/// - The daemon runs as the user (`UserName`; launchd then takes their primary group, so `GroupName` isn't needed),
///   never as root, with their home, name and temporary folder (launchd gives a daemon none of them, and the
///   connection's socket is in the temporary folder).
pub fn launchd_plist(entry: &Entry, start: Start) -> String {
    let mut program = vec![format!("\t\t<string>{}</string>", xml(&entry.program))];
    program.extend(arguments(entry).iter().map(|arg| format!("\t\t<string>{}</string>", xml(arg))));
    let mut environment = vec![
        ("PATH", mac_path(&entry.path)),
        ("HURAGOK_STARTED_BY", "launchd".to_string()),
    ];
    let mut user = String::new();
    if start == Start::Boot {
        environment.push(("HOME", entry.home.clone()));
        environment.push(("USER", entry.user.clone()));
        environment.push(("LOGNAME", entry.user.clone()));
        environment.push(("TMPDIR", entry.temp.clone()));
        user = format!("\t<key>UserName</key>\n\t<string>{}</string>\n", xml(&entry.user));
    }
    let environment: Vec<String> = environment
        .iter()
        .map(|(key, value)| format!("\t\t<key>{key}</key>\n\t\t<string>{}</string>", xml(value)))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{label}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n{program}\n\t</array>\n\
         \t<key>WorkingDirectory</key>\n\
         \t<string>{folder}</string>\n\
         {user}\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>KeepAlive</key>\n\
         \t<dict>\n\
         \t\t<key>SuccessfulExit</key>\n\
         \t\t<false/>\n\
         \t</dict>\n\
         \t<key>ThrottleInterval</key>\n\
         \t<integer>10</integer>\n\
         \t<key>AbandonProcessGroup</key>\n\
         \t<true/>\n\
         \t<key>ProcessType</key>\n\
         \t<string>Interactive</string>\n\
         \t<key>EnvironmentVariables</key>\n\
         \t<dict>\n{environment}\n\t</dict>\n\
         </dict>\n\
         </plist>\n",
        label = xml(&entry.name),
        program = program.join("\n"),
        folder = xml(&entry.folder),
        environment = environment.join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(program: &str, folder: &str, data: &str) -> Entry {
        Entry {
            name: NAME.into(),
            program: program.into(),
            folder: folder.into(),
            data: data.into(),
            user: "HOST\\José".into(),
            home: "/Users/mac".into(),
            temp: "/var/folders/xy/T/".into(),
            path: "/Users/mac/.cargo/bin:/usr/bin".into(),
            linger_ours: false,
        }
    }

    #[test]
    fn the_default_data_folder_has_the_plain_names_and_any_other_its_own() {
        let plain = names("C:/Users/x/AppData/Local/Huragok", true);
        assert_eq!((plain.task.as_str(), plain.unit.as_str(), plain.label.as_str()), ("Huragok", "huragok.service", LABEL));
        let test = names(r"C:\Temp\huragok-test-login", false);
        assert!(test.task.starts_with("Huragok-huragok-test-login-"), "{}", test.task);
        assert!(test.unit.starts_with("huragok-") && test.unit.ends_with(".service"));
        assert!(test.label.starts_with("io.github.littlegroove.huragok."));
        assert_ne!(test, names(r"C:\Temp\other", false), "two data folders never share an entry");
        let other_case = names(r"c:\temp\HURAGOK-TEST-LOGIN", false);
        assert_eq!((&other_case.unit, &other_case.label), (&test.unit, &test.label), "one folder however it's cased");
        // Names Task Scheduler and systemd take: no spaces, slashes or odd characters in the task or unit
        let odd = names("/home/jo sé/50% off & more", false);
        assert!(odd.task.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{}", odd.task);
        assert!(odd.unit.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'), "{}", odd.unit);
    }

    #[test]
    fn a_windows_argument_reads_back_as_it_was_whatever_it_holds() {
        assert_eq!(windows_quote("service"), "service");
        assert_eq!(windows_quote(r"C:\Users\José\Huragok"), r"C:\Users\José\Huragok");
        assert_eq!(windows_quote(r"C:\Program Files\Huragok"), r#""C:\Program Files\Huragok""#);
        assert_eq!(windows_quote(r"D:\ "), r#""D:\ ""#);
        assert_eq!(windows_quote(r"D:\a b\"), r#""D:\a b\\""#, "a backslash before the closing quote is doubled");
        assert_eq!(windows_quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(windows_quote(""), r#""""#);
        // Read back as the program reads its arguments, every one of them, side by side
        let words = [
            "_elevated",
            r"C:\Users\José\Huragok",
            r"C:\Program Files\Huragok",
            r"D:\ ",
            r"D:\a b\",
            r#"say "hi""#,
            "",
            r"\\server\share\x.xml",
            r#"a\"b"#,
        ];
        let line: Vec<String> = words.iter().map(|word| windows_quote(word)).collect();
        assert_eq!(windows_split(&line.join(" ")), words);
        assert_eq!(windows_split("  one\ttwo  "), ["one", "two"]);
    }

    #[test]
    fn the_windows_task_runs_the_service_at_login_for_this_user_alone() {
        let e = entry(r"C:\Users\José\AppData\Local\Programs\Huragok\huragok.exe", r"C:\Users\José\AppData\Local\Programs\Huragok", r"C:\Users\José\AppData\Local\Huragok & 100%");
        let text = windows_task(&e);
        assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-16\"?>"));
        assert!(text.contains("<LogonTrigger>\n      <Enabled>true</Enabled>\n      <UserId>HOST\\José</UserId>"), "this user alone: no administrator needed");
        assert!(text.contains("<LogonType>InteractiveToken</LogonType>") && text.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(text.contains(r#"<Arguments>service --autostarted --data "C:\Users\José\AppData\Local\Huragok &amp; 100%"</Arguments>"#), "{text}");
        assert!(text.contains(r"<Command>C:\Users\José\AppData\Local\Programs\Huragok\huragok.exe</Command>"));
        assert!(text.contains(r"<WorkingDirectory>C:\Users\José\AppData\Local\Programs\Huragok</WorkingDirectory>"));
        // What Task Scheduler would do to a server otherwise: stop it after 3 days, on battery, below normal priority
        for setting in [
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
            "<StopOnIdleEnd>false</StopOnIdleEnd>",
            "<Priority>4</Priority>",
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
        ] {
            assert!(text.contains(setting), "{setting}");
        }
        // Nothing from outside looks again once it runs (D19); Huragok keeps itself well. Task Scheduler's own retry
        // stays: up to 3 tries a minute apart, only for a start that failed
        assert!(!text.contains("<Repetition>"));
        assert!(text.contains("<RestartOnFailure>\n      <Interval>PT1M</Interval>\n      <Count>3</Count>\n    </RestartOnFailure>"), "{text}");
        assert_eq!(task_start(&text), Start::Login);
    }

    /// Decided 24 December 2026: on Windows Huragok starts by itself at login only. Its task never runs at boot, never
    /// without the user's own sign-in, and never needs an administrator.
    #[test]
    fn the_windows_task_is_never_one_at_boot() {
        let text = windows_task(&entry(r"C:\P\huragok.exe", r"C:\P", r"C:\D"));
        assert!(!text.contains("<BootTrigger") && !text.contains("S4U") && !text.contains("SecurityDescriptor"), "{text}");
        assert!(!text.contains("Password"), "never a password stored");
        assert!(text.contains("when you log in"), "{text}");
    }

    /// A task at boot an earlier copy made (before 24 December 2026) is still known for what it is, so it can be taken
    /// off; and it's Huragok's.
    #[test]
    fn an_earlier_copys_task_at_boot_is_still_known_for_what_it_is() {
        let earlier = "<Task><Triggers><BootTrigger><Enabled>true</Enabled></BootTrigger></Triggers><Principals><Principal id=\"Author\">\
                       <UserId>HOST\\x</UserId><LogonType>S4U</LogonType></Principal></Principals><Actions Context=\"Author\"><Exec>\
                       <Command>C:\\P\\huragok.exe</Command><Arguments>service --autostarted --data C:\\D</Arguments></Exec></Actions></Task>";
        assert_eq!(task_start(earlier), Start::Boot);
        assert!(is_ours(System::Windows, earlier));
        assert_eq!(task_start("<Task></Task>"), Start::Off);
    }

    #[test]
    fn the_task_file_is_utf16_with_its_mark_as_schtasks_reads_it() {
        let bytes = utf16("<a>é</a>\n");
        assert_eq!(&bytes[..2], [0xFF, 0xFE]);
        let units: Vec<u16> = bytes[2..].chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "<a>é</a>\r\n");
    }

    #[test]
    fn the_systemd_unit_leaves_the_servers_running_whatever_the_folder_is_called() {
        let e = entry("/home/jo sé/.local/bin/huragok", "/home/jo sé/.local/bin", "/home/jo sé/50% off/$HOME \"data\"");
        let unit = systemd_unit(&e, Start::Login);
        assert!(unit.starts_with("# Huragok starts by itself: at login\n[Unit]\n"));
        assert!(unit.contains("KillMode=process\n"), "its servers outlive Huragok's unit");
        assert!(unit.contains("Restart=on-failure\nRestartSec=10\n"));
        assert!(unit.contains("WantedBy=default.target\n"));
        assert!(
            unit.contains(r#"ExecStart="/home/jo sé/.local/bin/huragok" "service" "--autostarted" "--data" "/home/jo sé/50%% off/$$HOME \"data\"""#),
            "{unit}"
        );
        assert!(unit.contains("WorkingDirectory=/home/jo sé/.local/bin\n"));
        assert_eq!(systemd_quote(r#"a "b" $HOME \ c"#), r#""a \"b\" $$HOME \\ c""#);
        assert_eq!(unit_start(&unit), (Start::Login, false));
        let boot = systemd_unit(&Entry { linger_ours: true, ..e }, Start::Boot);
        assert_eq!(unit_start(&boot), (Start::Boot, true));
        assert_eq!(unit_start("[Unit]\n"), (Start::Login, false), "a unit without the line is one at login");
    }

    #[test]
    fn an_entry_is_huragoks_only_when_its_text_says_so() {
        let e = entry("/home/u/.local/bin/huragok", "/home/u/.local/bin", "/home/u/.local/share/huragok");
        for start in [Start::Login, Start::Boot] {
            assert!(is_ours(System::Linux, &systemd_unit(&e, start)));
            assert!(is_ours(System::MacOs, &launchd_plist(&e, start)));
        }
        assert!(is_ours(System::Windows, &windows_task(&e)));
        // The Python version's items, as its core/desktop.py writes them, in the default install's places on macOS and
        // Linux: never Huragok's
        let python_unit = "[Unit]\nDescription=Huragok\nAfter=network-online.target\n\n[Service]\nWorkingDirectory=/home/u/huragok\nExecStart=\"/home/u/huragok/start.sh\" start --no-menu\nKillMode=process\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n";
        assert!(!is_ours(System::Linux, python_unit) && is_python_item(python_unit));
        let python_plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>HURAGOK_STARTED_BY</key>\n\t\t<string>launchd</string>\n\t</dict>\n\t<key>Label</key>\n\t<string>io.github.littlegroove.huragok</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>/bin/sh</string>\n\t\t<string>/Users/mac/huragok/start.sh</string>\n\t\t<string>start</string>\n\t\t<string>--no-menu</string>\n\t</array>\n</dict>\n</plist>\n";
        assert!(!is_ours(System::MacOs, python_plist) && is_python_item(python_plist));
        assert!(!is_ours(System::Linux, "") && !is_ours(System::MacOs, "") && !is_ours(System::Windows, "<Task></Task>"));
        // The marker must be the first line, as Huragok writes it
        assert!(!is_ours(System::Linux, &format!("[Unit]\n{}\n", unit_marker(Start::Login, false))));
    }

    #[test]
    fn the_desktop_file_opens_the_window_whatever_the_folder_is_called() {
        let text = desktop_file("/home/jo sé/.local/bin/huragok", Some("/tmp/50% $x \\ \"q\""), "huragok");
        assert!(text.starts_with("[Desktop Entry]\nType=Application\nName=Huragok\n"));
        assert!(text.contains("Terminal=false\n"));
        assert!(text.contains("\nIcon=huragok\n"), "the icon by its name in the user's theme: {text}");
        assert!(text.contains(r#"Exec="/home/jo sé/.local/bin/huragok" --data "/tmp/50%% \\$x \\\\ \\"q\\"""#), "{text}");
        assert!(desktop_file("/usr/bin/huragok", None, "huragok").contains("Exec=\"/usr/bin/huragok\"\n"));
    }

    #[test]
    fn the_launch_agent_runs_the_service_at_login_and_leaves_the_servers_running() {
        let e = entry("/Users/mac/Applications/Huragok/huragok", "/Users/mac/Applications/Huragok", "/Users/mac/Library/Application Support/Huragok");
        let text = launchd_plist(&e, Start::Login);
        assert!(text.contains("<key>Label</key>\n\t<string>Huragok</string>"));
        assert!(text.contains(
            "\t\t<string>/Users/mac/Applications/Huragok/huragok</string>\n\t\t<string>service</string>\n\t\t<string>--autostarted</string>\n\t\t<string>--data</string>\n\t\t<string>/Users/mac/Library/Application Support/Huragok</string>"
        ));
        assert!(text.contains("<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>"), "a crash starts it again; a stop stays stopped");
        assert!(text.contains("<key>AbandonProcessGroup</key>\n\t<true/>"), "the servers outlive Huragok's job");
        assert!(text.contains("<key>ProcessType</key>\n\t<string>Interactive</string>"), "launchd doesn't throttle the servers");
        assert!(text.contains("<string>/Users/mac/.cargo/bin:/usr/bin:/opt/homebrew/bin:/usr/local/bin:/bin:/usr/sbin:/sbin</string>"));
        assert!(text.contains("<key>HURAGOK_STARTED_BY</key>\n\t\t<string>launchd</string>"));
        assert!(!text.contains("UserName") && !text.contains("StandardOutPath"), "an agent runs as whoever logs in");
    }

    #[test]
    fn the_launch_daemon_runs_at_boot_as_the_user_with_their_folders() {
        let e = entry("/Users/mac/Applications/Huragok/huragok", "/Users/mac/Applications/Huragok", "/D & <E>");
        let text = launchd_plist(&Entry { user: "mac".into(), ..e }, Start::Boot);
        assert!(text.contains("<key>UserName</key>\n\t<string>mac</string>"));
        assert!(text.contains("<key>HOME</key>\n\t\t<string>/Users/mac</string>"));
        assert!(text.contains("<key>TMPDIR</key>\n\t\t<string>/var/folders/xy/T/</string>"), "where the connection's socket is");
        assert!(text.contains("<key>USER</key>\n\t\t<string>mac</string>") && text.contains("<key>LOGNAME</key>"));
        assert!(!text.contains("<string>root</string>") && !text.contains("GroupName"), "never root; the user's own group");
        assert!(text.contains("<string>/D &amp; &lt;E&gt;</string>"));
    }

    #[test]
    fn xml_text_is_escaped() {
        assert_eq!(xml(r#"a & b < c > "d" 'e'"#), r#"a &amp; b &lt; c &gt; "d" 'e'"#);
    }
}
