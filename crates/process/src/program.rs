//! The server program: the command that runs it, and what may stop it running here.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use superintendent::Exit;

/// A program file's first bytes, by the system it's for.
const ELF: &[u8] = b"\x7fELF";
const MACH_O: [&[u8]; 5] = [b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xcf", b"\xfe\xed\xfa\xce", b"\xca\xfe\xba\xbe"];
const WINDOWS_EXE: &[u8] = b"MZ";
/// macOS's mark on a web browser's download.
#[cfg(unix)]
pub(crate) const QUARANTINE: &str = "com.apple.quarantine";
/// macOS ends a program it won't let run with signal 9 as it starts: a forced end within this is named as maybe that.
const EARLY: Duration = Duration::from_secs(15);

/// The systems a server runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Os {
    Windows,
    Linux,
    Mac,
}

impl Os {
    pub(crate) const HERE: Os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Linux
    };

    fn name(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Linux => "Linux",
            Os::Mac => "macOS",
        }
    }
}

/// How long [`spawn_when_free`] waits out a busy program file, and how often it tries again.
const BUSY_WAIT: Duration = Duration::from_secs(2);
const BUSY_LOOK: Duration = Duration::from_millis(50);

/// Starts `command`, waiting out a program file that's busy for a moment (Linux's `ETXTBSY`, "Text file busy"): a
/// file written just before it's run (an update's, an installed copy, a test's copy) is refused while any process
/// holds it open for writing, and a child that another thread forks in that moment holds a copy of the writer's
/// handle until it runs its own program (a test's copy, a WSL full run, 2026-12-23). Tried again every 50 ms, up to
/// 2 s; any other error at once.
pub fn spawn_when_free(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let deadline = std::time::Instant::now() + BUSY_WAIT;
    loop {
        match command.spawn() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy && std::time::Instant::now() < deadline => {
                std::thread::sleep(BUSY_LOOK);
            }
            other => return other,
        }
    }
}

fn head(path: &Path, bytes: u64) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    File::open(path)?.take(bytes).read_to_end(&mut head)?;
    Ok(head)
}

fn named_exe(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// A Windows program, which Linux and macOS run through `wine` (Project Reclaimer 0.9's): named `.exe` and a PE file
/// (it starts with `MZ`), or one too short or unreadable to tell. Anything else (0.10's own Linux and macOS programs)
/// runs by itself: wine can't run those.
pub fn is_windows_program(path: &Path) -> bool {
    if !named_exe(path) {
        return false;
    }
    match head(path, 2) {
        Ok(head) => head.len() < 2 || head == WINDOWS_EXE,
        Err(_) => true,
    }
}

/// The command that runs one server: `<program> dedicated run --config <config>`, with `wine` first for a Windows
/// program on Linux or macOS (never for 0.10's own programs). The program runs in the server's folder, where
/// `config` is.
pub fn command_line(program: &Path, config: &str) -> Vec<OsString> {
    command_line_on(Os::HERE, program, config, is_windows_program(program))
}

pub(crate) fn command_line_on(os: Os, program: &Path, config: &str, windows_program: bool) -> Vec<OsString> {
    let mut words: Vec<OsString> = Vec::with_capacity(6);
    if os != Os::Windows && windows_program {
        words.push("wine".into());
    }
    words.push(program.into());
    words.extend(["dedicated", "run", "--config", config].map(OsString::from));
    words
}

/// The command that checks one server folder's settings as the program would read them to start: `<program>
/// dedicated check --config <config>`, run in the folder (with `wine` first as [`command_line`]). Never `--server
/// <file>`: that runs the file as a real server, listed on the public masters.
pub fn check_command_line(program: &Path, config: &str) -> Vec<OsString> {
    let mut words = command_line(program, config);
    if let Some(run) = words.iter().position(|word| word == "run") {
        words[run] = "check".into();
    }
    words
}

/// How many of `dedicated check`'s last lines say what it found, when it doesn't list what isn't ready.
const CHECK_LINES: usize = 12;

/// What a restart's `dedicated check` is about (D41): the server it checks, alone, as its start runs it ([`ONLY`]),
/// and the ports it holds while it runs.
///
/// [`ONLY`]: crate::ONLY
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckOf {
    /// Its name in `dedicated.toml`.
    pub server: String,
    /// The ports it was started with (or found running with), which it holds while it runs; `None` when that isn't
    /// known: then nothing is left out.
    pub holds: Option<Held>,
}

/// The ports a running server holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// Its game port (UDP).
    pub game: u16,
    /// Its console's port (TCP): its game port's number unless its `rcon_port` sets it apart.
    pub rcon: u16,
}

/// `dedicated check`'s outcome, read (D31: the reader of its words, `service::guarded::CHECK_READER`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// `Ok` when it found nothing wrong: empty, or what was left out (the server's own ports, in use while it runs);
    /// `Err` with what it found (its "Not ready" items but the server's own ports, else its last lines but the content
    /// files it skipped), or why it couldn't run or didn't finish.
    pub result: Result<String, String>,
    /// What its words held that this reader doesn't know: an item naming the server's own port in other words.
    pub unexpected: Vec<String>,
}

impl Checked {
    fn said(result: Result<String, String>) -> Checked {
        Checked { result, unexpected: Vec::new() }
    }
}

/// Runs `dedicated check` on a server folder's own file for one server (D41, P1: before a working server is stopped
/// for a restart), alone as its start runs it ([`ONLY`](crate::ONLY)), waiting at most `limit` (then it's ended).
/// Read by [`read_check`]. Blocks: the service calls it off its loop.
pub fn check(program: &Path, folder: &Path, config: &str, of: &CheckOf, limit: Duration) -> Checked {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let words = check_command_line(program, config);
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).current_dir(folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if !of.server.is_empty() {
        command.env(crate::ONLY, &of.server);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return Checked::said(Err(format!("`dedicated check` couldn't be run ({}): {error}", program.display()))),
    };
    let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                text = String::from_utf8_lossy(&bytes).into_owned();
            }
            text
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => return Checked::said(Err(format!("`dedicated check` couldn't be waited for: {error}"))),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    match status {
        None => Checked::said(Err(format!("`dedicated check` didn't finish within {} s", limit.as_secs()))),
        Some(status) => {
            let mut read = read_check(status.success(), &out, &err, of);
            if read.result.as_ref().is_err_and(String::is_empty) {
                read.result = Err(format!("`dedicated check` failed ({status}) without saying why"));
            }
            read
        }
    }
}

/// The line 0.10.15's `dedicated check` starts its list of what stops a start with, on its error output, each item
/// after it indented on a line of its own (checked 24 December 2026, its Linux build).
const NOT_READY: &str = "Not ready:";
/// What 0.10.15's check says of each content file it passes over (one per Workshop item of another game in the PC's
/// own Steam folder: eight of them filled a refusal on 24 December 2026). Never what stops a start.
const SKIPPED: &str = "Skipped content file";

/// Reads `dedicated check`'s words (D31; verified on 0.10.15, 24 December 2026, its Linux build in WSL): `passed` is
/// its exit (0 passed), `out` and `err` what it wrote on each.
///
/// What 0.10.15 says, checked: a file it can start with ends `Everything is ready. …` on its output, exit 0. Otherwise
/// exit 1, and either a settings error (`<file>: unknown field …` on its error output, at once) or, last on its error
/// output, `Not ready:` and one indented line per item: `<server>: UDP <port> is in use`, `<server>: RCON's TCP <port>
/// is in use` (its `rcon_port`, or its game port's number), or another problem (`<server>: cannot read <playlist>:
/// …`). With [`ONLY`](crate::ONLY) it checks that server alone (the others `Disabled`). Both port lines came every time
/// with both ports held (four runs), and each alone with one held. It has no option to leave ports out.
///
/// A running server holds its own ports, and a restart's check runs while it does: so those two items, naming
/// exactly the ports in [`CheckOf::holds`], don't count. With nothing else in the list the check passed, saying what
/// was left out. Anything else refuses as before, said without the content files it skipped.
pub fn read_check(passed: bool, out: &str, err: &str, of: &CheckOf) -> Checked {
    if passed {
        return Checked::said(Ok(String::new()));
    }
    let mut unexpected = Vec::new();
    if let Some(items) = not_ready(err) {
        let (mut own, mut others) = (Vec::new(), Vec::new());
        for item in items {
            match own_port(item, of) {
                Ownership::Own(port) => own.push(port),
                Ownership::Other => others.push(item),
                Ownership::Unknown => {
                    unexpected.push(format!("a \"Not ready\" item naming the server's own port in words it doesn't know ({item})"));
                    others.push(item);
                }
            }
        }
        if others.is_empty() && !own.is_empty() {
            let note = format!("the ports it named in use ({}) are this server's own, held while it runs", own.join(", "));
            return Checked { result: Ok(note), unexpected };
        }
        if !others.is_empty() {
            return Checked { result: Err(format!("{NOT_READY} {}", others.join("; "))), unexpected };
        }
        unexpected.push("a \"Not ready\" list with nothing in it".into());
    } else if err.lines().any(|line| line.trim() == NOT_READY) {
        unexpected.push("a \"Not ready\" list followed by more than its items".into());
    }
    let said = format!("{out}\n{err}");
    let lines: Vec<&str> =
        said.lines().map(str::trim_end).filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with(SKIPPED)).collect();
    Checked { result: Err(lines[lines.len().saturating_sub(CHECK_LINES)..].join("\n")), unexpected }
}

/// The items of the check's `Not ready:` list, when its error output ends with one: each indented line after it.
/// `None` when there's none, or when anything but its items comes after it (a form this reader doesn't know: read as
/// any other refusal).
fn not_ready(err: &str) -> Option<Vec<&str>> {
    let lines: Vec<&str> = err.lines().map(str::trim_end).filter(|line| !line.trim().is_empty()).collect();
    let at = lines.iter().rposition(|line| line.trim() == NOT_READY)?;
    let items = &lines[at + 1..];
    if !items.iter().all(|line| line.starts_with([' ', '\t'])) {
        return None;
    }
    Some(items.iter().map(|line| line.trim()).collect())
}

/// Whose an item of the `Not ready:` list is.
enum Ownership {
    /// One of the server's own ports, held while it runs: `UDP 46502`, `RCON's TCP 46502`.
    Own(String),
    /// Anything else: it counts.
    Other,
    /// It names one of the server's own ports, but not in a form this reader knows: it counts, and it's said (D31).
    Unknown,
}

/// The two port items 0.10.15 says, by what comes before the port's number.
const PORT_ITEMS: [&str; 2] = ["UDP ", "RCON's TCP "];

fn own_port(item: &str, of: &CheckOf) -> Ownership {
    let Some(held) = of.holds else { return Ownership::Other };
    let Some(what) = item.strip_prefix(of.server.trim()).and_then(|rest| rest.strip_prefix(": ")) else {
        return Ownership::Other;
    };
    // `UDP <port> is in use`, `RCON's TCP <port> is in use`: its own when the port is the one it holds that way
    for (kind, own) in PORT_ITEMS.into_iter().zip([held.game, held.rcon]) {
        let port = what.strip_prefix(kind).and_then(|rest| rest.strip_suffix(" is in use")).and_then(|port| port.parse::<u16>().ok());
        match port {
            Some(port) if port == own => return Ownership::Own(format!("{kind}{port}")),
            Some(_) => return Ownership::Other,
            None => {}
        }
    }
    // In no form it knows: one naming a port it holds may be the same in other words (a newer program's)
    let names_its_port =
        what.split(|c: char| !c.is_ascii_digit()).filter_map(|word| word.parse::<u16>().ok()).any(|port| port == held.game || port == held.rcon);
    if names_its_port { Ownership::Unknown } else { Ownership::Other }
}

/// What stops this server program from running here, each with what to do: a Windows program without wine, the
/// program for another system, one not marked as a program. Windows runs what it runs. Said when a start fails.
pub fn program_problems(program: &Path) -> Vec<String> {
    if !program.is_file() {
        return vec![format!("{} isn't there", program.display())];
    }
    if Os::HERE == Os::Windows {
        return Vec::new();
    }
    match head(program, 4) {
        Ok(head) => problems_of(Os::HERE, program, &head, executable(program), on_path("wine")),
        Err(error) => vec![format!("{} can't be read: {error}", program.display())],
    }
}

pub(crate) fn problems_of(os: Os, program: &Path, head: &[u8], executable: bool, wine: bool) -> Vec<String> {
    let name = program.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let native = head.starts_with(ELF) || MACH_O.iter().any(|magic| head.starts_with(magic));
    if os == Os::Windows {
        return Vec::new();
    }
    if head.starts_with(WINDOWS_EXE) || (named_exe(program) && !native) {
        // A Windows program, or named as one (an empty .exe can't say): wine runs it, no program mark needed.
        if wine {
            return Vec::new();
        }
        let system = os.name();
        return vec![format!(
            "wine is not installed, and on {system} {name} (a Windows program: Project Reclaimer 0.9) runs through \
             it. Project Reclaimer 0.10 has a {system} program of its own"
        )];
    }
    let mut found = Vec::new();
    if os == Os::Mac && head.starts_with(ELF) {
        found.push(format!(
            "{} is the Linux program: macOS needs project-reclaimer from Project Reclaimer's -macos-aarch64.zip \
             download",
            program.display()
        ));
    } else if os == Os::Linux && MACH_O.iter().any(|magic| head.starts_with(magic)) {
        found.push(format!(
            "{} is the macOS program: Linux needs project-reclaimer from Project Reclaimer's -linux-<machine>.tar.gz \
             download",
            program.display()
        ));
    }
    if !executable {
        found.push(format!(
            "{name} isn't marked as a program (unpacked without it): in a terminal, chmod +x \"{}\"",
            program.display()
        ));
    }
    found
}

/// What may stop this server program running here, but needn't: macOS's quarantine. The first real Mac (29 Nov
/// 2026) ran a quarantined Project Reclaimer program, as GitHub's Macs do; it's named as a maybe-why when signal 9
/// ends a server.
pub fn program_notes(program: &Path) -> Vec<String> {
    #[cfg(unix)]
    if program.is_file() && crate::unix::quarantined(program) {
        let name = program.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = program.parent().unwrap_or(program).display();
        return vec![format!(
            "{name} still carries macOS's quarantine (it came from a web browser's download): macOS may stop it with \
             signal 9 as it starts. Take it off once, in Terminal: xattr -dr {QUARANTINE} \"{folder}\""
        )];
    }
    let _ = program;
    Vec::new()
}

/// What may be why a server ended, for a log read far from the computer (the first Mac): a signal said in words, and,
/// when it was forced to end or its end can't be known, whatever stops the program running here. Each is a line to
/// log next to the exit.
pub fn maybe_why(exit: Option<Exit>, uptime: Duration, program: Option<&Path>) -> Vec<String> {
    let problems = || program.map(|program| program_problems(program).into_iter().chain(program_notes(program)).collect()).unwrap_or_default();
    maybe_why_of(Os::HERE, exit, uptime, problems)
}

/// [`maybe_why`] on `os`, `problems` being what stops the program running there (its problems, then its notes: macOS's
/// quarantine), asked only for an end that may be theirs: signal 9, or an end that can't be known. An exit code is the
/// program's own answer, and a crash its own: their last lines say why, never the quarantine (the Python version's find
/// on the first real Mac, 29 November 2026: a dedicated.toml it refused, exit code 1, got "maybe why: macOS may stop
/// project-reclaimer…").
pub(crate) fn maybe_why_of(os: Os, exit: Option<Exit>, uptime: Duration, problems: impl FnOnce() -> Vec<String>) -> Vec<String> {
    let mut said: Vec<String> = signal_hint(os, exit, uptime).into_iter().collect();
    if matches!(exit, None | Some(Exit::Signal(9))) {
        said.extend(problems().into_iter().map(|problem| format!("maybe why: {problem}")));
    }
    said
}

/// A signal's end in words; `None` when nothing more can be said.
pub(crate) fn signal_hint(os: Os, exit: Option<Exit>, uptime: Duration) -> Option<String> {
    let Some(Exit::Signal(signal)) = exit else { return None };
    let bus = if os == Os::Mac { 10 } else { 7 };
    if signal == 9 {
        if os == Os::Mac && uptime < EARLY {
            return Some(
                "macOS ends a program with signal 9 when it won't let it run (quarantine, a damaged signature) or \
                 when memory runs out"
                    .into(),
            );
        }
        return Some("signal 9 is a forced end: something ended it (the system, when memory runs out, or someone)".into());
    }
    if signal == 11 || signal == 6 || signal == bus {
        return Some(
            "the server program itself crashed: its console's last lines (and data/<server>/server.log) say more"
                .into(),
        );
    }
    None
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(_path: &Path) -> bool {
    true
}

/// A program by that name is on the PATH.
fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(name).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn the_command_line_is_dedicated_run_with_its_config_and_wine_only_for_a_windows_program_off_windows() {
        let exe = PathBuf::from("D:/servers/alpha/project-reclaimer.exe");
        let native = PathBuf::from("/srv/alpha/project-reclaimer");
        let words = |list: Vec<OsString>| list.into_iter().map(|w| w.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let run = ["dedicated", "run", "--config", "dedicated.toml"];
        assert_eq!(words(command_line_on(Os::Windows, &exe, "dedicated.toml", true)), [&[exe.to_str().unwrap()][..], &run].concat());
        assert_eq!(
            words(command_line_on(Os::Linux, &exe, "dedicated.toml", true)),
            [&["wine", exe.to_str().unwrap()][..], &run].concat()
        );
        assert_eq!(
            words(command_line_on(Os::Mac, &exe, "dedicated.toml", true)),
            [&["wine", exe.to_str().unwrap()][..], &run].concat()
        );
        // 0.10's own program: never through wine, which can't run it.
        assert_eq!(words(command_line_on(Os::Linux, &native, "dedicated.toml", false)), [&[native.to_str().unwrap()][..], &run].concat());
    }

    #[test]
    fn a_windows_program_is_known_by_its_mz_bytes_and_its_name() {
        let folder = std::env::temp_dir().join(format!("huragok-process-program-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        assert!(is_windows_program(&file("project-reclaimer.exe", b"MZ\x90\x00")));
        assert!(is_windows_program(&file("short.exe", b"M"))); // too short to tell: named as one
        assert!(!is_windows_program(&file("linux.exe", b"\x7fELF\x02"))); // 0.10's Linux program, named .exe
        assert!(!is_windows_program(&file("project-reclaimer", b"MZ\x90\x00"))); // not named .exe
        assert!(is_windows_program(&folder.join("missing.exe"))); // unreadable: named as one
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn what_stops_the_program_running_here_is_said_with_what_to_do() {
        let exe = Path::new("/srv/a/project-reclaimer.exe");
        let native = Path::new("/srv/a/project-reclaimer");
        assert_eq!(problems_of(Os::Linux, exe, b"MZ\x90\x00", false, true), Vec::<String>::new());
        let without_wine = problems_of(Os::Linux, exe, b"MZ\x90\x00", false, false);
        assert_eq!(without_wine.len(), 1);
        assert!(without_wine[0].starts_with("wine is not installed, and on Linux project-reclaimer.exe"));
        assert!(problems_of(Os::Mac, native, ELF, true, true)[0].contains("is the Linux program: macOS needs"));
        assert!(problems_of(Os::Linux, native, MACH_O[0], true, true)[0].contains("is the macOS program: Linux needs"));
        let unmarked = problems_of(Os::Linux, native, ELF, false, true);
        assert_eq!(unmarked, ["project-reclaimer isn't marked as a program (unpacked without it): in a terminal, chmod +x \"/srv/a/project-reclaimer\""]);
        assert!(problems_of(Os::Linux, native, ELF, true, false).is_empty());
        assert!(problems_of(Os::Windows, exe, b"", false, false).is_empty()); // Windows runs what it runs
    }

    /// What 0.10.15's `dedicated check` wrote on its error output for a server whose ports were held (24 December
    /// 2026, its Linux build in WSL, a hidden test server on 127.0.0.1), its log lines first.
    const HELD_0_10_15: &str = "[reach] Halo: Reach installed in /srv/game\n\
        [mods] 0 packages, 0 multiplayer maps, 0 campaigns in content\n\
        [odst] Halo 3: ODST installed in /srv/game\n\
        Not ready:\n  Zq Check: UDP 46185 is in use\n  Zq Check: RCON's TCP 46185 is in use\n";
    /// Its output on the same run (the end of it).
    const OUT_0_10_15: &str = "Server         Zq Check · UDP 46185 (IN USE) · playlist playlists/zq.playlist.json · hidden\n\
        Ports          UDP 46185\n";

    fn of(server: &str, game: u16, rcon: u16) -> CheckOf {
        CheckOf { server: server.into(), holds: Some(Held { game, rcon }) }
    }

    #[test]
    fn the_running_servers_own_ports_in_use_are_left_out_and_the_check_passes_saying_so() {
        let read = read_check(false, OUT_0_10_15, HELD_0_10_15, &of("Zq Check", 46185, 46185));
        assert_eq!(read.result, Ok("the ports it named in use (UDP 46185, RCON's TCP 46185) are this server's own, held while it runs".into()));
        assert!(read.unexpected.is_empty());
        // One of the two alone (seen with one held), and its console on a port of its own (`rcon_port`)
        let udp = "Not ready:\n  Zq Check: UDP 46185 is in use\n";
        assert!(read_check(false, "", udp, &of("Zq Check", 46185, 46185)).result.is_ok());
        let apart = "Not ready:\n  Zq Check: UDP 46185 is in use\n  Zq Check: RCON's TCP 46186 is in use\n";
        assert!(read_check(false, "", apart, &of("Zq Check", 46185, 46186)).result.is_ok());
        // Windows' line endings, as the program writes there
        assert!(read_check(false, "", &HELD_0_10_15.replace('\n', "\r\n"), &of("Zq Check", 46185, 46185)).result.is_ok());
        // Passed outright: nothing to add
        assert_eq!(read_check(true, "Everything is ready. Open these ports …: UDP 46185\n", "", &of("Zq Check", 46185, 46185)).result, Ok(String::new()));
    }

    #[test]
    fn anything_else_not_ready_still_refuses_said_without_the_servers_own_ports() {
        // Another problem beside its own ports (a playlist it can't read, as 0.10.15 says it)
        let playlist = "Not ready:\n  Zq Check: cannot read playlists/missing.playlist.json: No such file or directory (os error 2)\n  \
                        Zq Check: UDP 46185 is in use\n  Zq Check: RCON's TCP 46185 is in use\n";
        let read = read_check(false, "", playlist, &of("Zq Check", 46185, 46185));
        assert_eq!(read.result, Err("Not ready: Zq Check: cannot read playlists/missing.playlist.json: No such file or directory (os error 2)".into()));
        // A port it doesn't hold: its file now names another port, which something else has (a port changed while it runs)
        let other = "Not ready:\n  Zq Check: UDP 46190 is in use\n  Zq Check: RCON's TCP 46190 is in use\n";
        let read = read_check(false, "", other, &of("Zq Check", 46185, 46185));
        assert_eq!(read.result, Err("Not ready: Zq Check: UDP 46190 is in use; Zq Check: RCON's TCP 46190 is in use".into()));
        assert!(read.unexpected.is_empty(), "a form it knows");
        // Another server's item (a program that ignored RECLAIMER_DEDICATED_ONLY)
        let second = "Not ready:\n  Zq Second: UDP 46185 is in use\n";
        assert!(read_check(false, "", second, &of("Zq Check", 46185, 46185)).result.is_err());
        // Its ports not known (never started or found running here): nothing left out
        let unknown = CheckOf { server: "Zq Check".into(), holds: None };
        assert!(read_check(false, OUT_0_10_15, HELD_0_10_15, &unknown).result.is_err());
        // A settings error: at once, no list (0.10.15, a key it doesn't know)
        let key = "badkey.toml: unknown field `restore_stat`, expected one of `game`, `content`\n";
        assert_eq!(read_check(false, "", key, &of("Zq Check", 46185, 46185)).result, Err(key.trim().into()));
    }

    #[test]
    fn its_own_port_in_words_it_doesnt_know_still_refuses_and_is_said_as_met() {
        let newer = "Not ready:\n  Zq Check: UDP port 46185 is held by another program\n";
        let read = read_check(false, "", newer, &of("Zq Check", 46185, 46185));
        assert_eq!(read.result, Err("Not ready: Zq Check: UDP port 46185 is held by another program".into()));
        assert_eq!(read.unexpected.len(), 1);
        assert!(read.unexpected[0].contains("UDP port 46185 is held by another program"), "{:?}", read.unexpected);
        // Something after the list: a form it doesn't know, read as any refusal
        let after = "Not ready:\n  Zq Check: UDP 46185 is in use\nFix these, then run it again\n";
        let read = read_check(false, "", after, &of("Zq Check", 46185, 46185));
        assert!(read.result.as_ref().is_err_and(|why| why.ends_with("Fix these, then run it again")), "{read:?}");
        assert_eq!(read.unexpected, ["a \"Not ready\" list followed by more than its items"]);
    }

    #[test]
    fn a_refusal_without_a_list_leaves_out_the_content_files_it_skipped() {
        // The hands-on test's refusal (24 December 2026, Windows): eight such lines from the PC's own Workshop folder
        let mut err = String::new();
        for n in 0..8 {
            err.push_str(&format!("Skipped content file D:\\Steam\\steamapps\\workshop\\content\\976730\\{n}\\font.bin: Expected an MCC BLF variant file\n"));
        }
        err.push_str("Error: playlists/zq.playlist.json: the game `Slayr` isn't one of the content's game variants\n");
        let read = read_check(false, "", &err, &of("Zq Check", 46185, 46185));
        assert_eq!(read.result, Err("Error: playlists/zq.playlist.json: the game `Slayr` isn't one of the content's game variants".into()));
    }

    #[test]
    fn a_signal_is_said_in_words_and_a_mac_names_its_quarantine_for_an_early_signal_9() {
        let early = Duration::from_secs(5);
        let late = Duration::from_secs(600);
        assert!(signal_hint(Os::Mac, Some(Exit::Signal(9)), early).unwrap().starts_with("macOS ends a program with signal 9"));
        assert!(signal_hint(Os::Mac, Some(Exit::Signal(9)), late).unwrap().starts_with("signal 9 is a forced end"));
        assert!(signal_hint(Os::Linux, Some(Exit::Signal(9)), early).unwrap().starts_with("signal 9 is a forced end"));
        for (os, signal) in [(Os::Linux, 11), (Os::Linux, 6), (Os::Linux, 7), (Os::Mac, 10)] {
            assert!(signal_hint(os, Some(Exit::Signal(signal)), late).unwrap().starts_with("the server program itself crashed"));
        }
        assert_eq!(signal_hint(Os::Linux, Some(Exit::Signal(10)), late), None); // SIGUSR1 on Linux
        assert_eq!(signal_hint(Os::Linux, Some(Exit::Signal(2)), late), None); // its clean stop
        assert_eq!(signal_hint(Os::Windows, Some(Exit::Code(0xC000_0005)), late), None); // its own last lines say
        assert_eq!(signal_hint(Os::Linux, None, early), None);
    }

    /// The Python version's find on the first real Mac (29 November 2026): a server that refused its dedicated.toml
    /// (exit code 1) was told "maybe why: … quarantine". What stops the program running is a maybe-why for signal 9,
    /// or an end that can't be known (a server picked up), never for an exit code or a crash: their last lines say why.
    #[test]
    fn the_quarantine_is_a_maybe_why_only_for_signal_9_or_an_end_that_cant_be_known() {
        let quarantine = "project-reclaimer still carries macOS's quarantine (it came from a web browser's download)";
        let asked = std::cell::Cell::new(0);
        let problems = || {
            asked.set(asked.get() + 1);
            vec![quarantine.to_string()]
        };
        let early = Duration::from_secs(2);
        let said = maybe_why_of(Os::Mac, Some(Exit::Signal(9)), early, problems);
        assert!(said[0].starts_with("macOS ends a program with signal 9") && said[1] == format!("maybe why: {quarantine}"), "{said:?}");
        assert_eq!(maybe_why_of(Os::Mac, None, Duration::from_secs(3600), problems), [format!("maybe why: {quarantine}")], "picked up: its end can't be known");
        assert_eq!(asked.get(), 2);
        assert!(maybe_why_of(Os::Mac, Some(Exit::Code(1)), early, problems).is_empty(), "its own answer: an exit code");
        assert_eq!(maybe_why_of(Os::Mac, Some(Exit::Code(0)), early, problems), Vec::<String>::new());
        let crashed = maybe_why_of(Os::Mac, Some(Exit::Signal(11)), early, problems);
        assert_eq!(crashed.len(), 1, "a crash in words, and no maybe-why: {crashed:?}");
        assert!(maybe_why_of(Os::Mac, Some(Exit::Signal(2)), early, problems).is_empty(), "its clean stop");
        assert_eq!(asked.get(), 2, "what stops the program is never looked at for those");
    }

    /// macOS: a program carrying the quarantine (as a browser's download unpacks) is said so with how to take it off, and
    /// is a maybe-why for signal 9 alone. Only GitHub's Mac runs it, with a quarantine set on a file of its own.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_quarantined_program_is_noted_and_a_maybe_why_only_for_signal_9() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("huragok-process-quarantine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("project-reclaimer");
        std::fs::write(&program, MACH_O[0]).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(program_notes(&program).is_empty(), "no quarantine yet");
        rustix::fs::setxattr(&program, QUARANTINE, b"0083;67000000;Safari;", rustix::fs::XattrFlags::empty()).unwrap();
        let notes = program_notes(&program);
        let (killed, refused) = (maybe_why(Some(Exit::Signal(9)), Duration::from_secs(1), Some(&program)), maybe_why(Some(Exit::Code(1)), Duration::from_secs(1), Some(&program)));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("still carries macOS's quarantine") && notes[0].contains("xattr -dr com.apple.quarantine"), "{notes:?}");
        assert!(killed.iter().any(|said| said.starts_with("maybe why: project-reclaimer still carries macOS's quarantine")), "{killed:?}");
        assert!(refused.is_empty(), "{refused:?}");
    }
}
