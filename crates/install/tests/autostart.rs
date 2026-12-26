//! Starting by itself set and taken off on each system, the system's tools a stand-in that keeps every command (and
//! the task's file as `schtasks` would read it) and answers as the real ones would. Files go into this test's own
//! folders: nothing reaches the real Task Scheduler, systemd, launchd or Startup folder.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use install::Start;
use install::account::{self, Granted};
use install::autostart::{Autostart, BootRefused, Call, Ran, Runner};
use install::entry::{self, System};
use install::layout::Layout;

/// The everyday account's security identifier, as `whoami` gives it.
const SID: &str = "S-1-5-21-111-222-333-1001";

/// The system's tools, standing in: every call kept, answered by `answer`.
struct Tools {
    calls: Vec<Call>,
    /// The task file `schtasks /Create /XML` was given, as it read it.
    task: Option<String>,
    /// Task Scheduler's tasks: name and XML.
    tasks: Vec<(String, String)>,
    /// Answers for a call whose line starts with this: (start, ok, said). Only outside the administrator's prompt.
    refuse: Vec<(String, String)>,
    /// The accounts holding "Log on as a batch job" by name of their SID (Windows' Local Security Policy).
    rights: BTreeSet<String>,
    /// The user's answer to Windows' administrator prompt (UAC): false turns it down.
    uac: bool,
    /// The administrator's side is running (inside the prompt).
    elevated: bool,
    /// How many administrator prompts were shown.
    prompts: usize,
    /// Every step the administrator's side was given.
    steps: Vec<account::Step>,
    /// LSA refuses to change the right (as an administrator), and says this.
    lsa_refuses: Option<String>,
    /// Someone can answer in a terminal (sudo's password); without one, macOS's own administrator prompt is asked.
    terminal: bool,
    /// The scripts root was given (macOS), in order.
    scripts: Vec<String>,
    /// What a call whose line starts with this says, going through (`launchctl print`'s answer).
    answers: Vec<(String, String)>,
    /// launchd's jobs booted out: `launchctl print` finds them no more.
    gone: Vec<String>,
}

impl Tools {
    fn new() -> Tools {
        Tools {
            calls: Vec::new(),
            task: None,
            tasks: Vec::new(),
            refuse: Vec::new(),
            rights: BTreeSet::new(),
            uac: true,
            elevated: false,
            prompts: 0,
            steps: Vec::new(),
            lsa_refuses: None,
            terminal: true,
            scripts: Vec::new(),
            answers: Vec::new(),
            gone: Vec::new(),
        }
    }

    fn lines(&self) -> Vec<String> {
        self.calls.iter().map(Call::line).collect()
    }

    fn read_xml(file: &str) -> String {
        let bytes = std::fs::read(file).unwrap();
        let units: Vec<u16> = bytes[2..].chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        String::from_utf16(&units).unwrap()
    }
}

impl Runner for Tools {
    fn run(&mut self, call: &Call) -> std::io::Result<Ran> {
        self.calls.push(call.clone());
        let line = call.line();
        if !self.elevated
            && let Some((_, said)) = self.refuse.iter().find(|(start, _)| line.starts_with(start.as_str()))
        {
            return Ok(Ran { ok: false, said: said.clone() });
        }
        if let Some(target) = line.strip_prefix("launchctl bootout ") {
            self.gone.push(target.to_string());
        }
        if let Some(target) = line.strip_prefix("launchctl print ")
            && self.gone.iter().any(|gone| gone == target)
        {
            return Ok(Ran { ok: false, said: format!("Could not find service \"{target}\"") });
        }
        if let Some((_, said)) = self.answers.iter().find(|(start, _)| line.starts_with(start.as_str())) {
            return Ok(Ran { ok: true, said: said.clone() });
        }
        // macOS: root's script, by sudo in a terminal or behind macOS's own administrator prompt; turned down, it
        // never runs (`uac` is the answer to either)
        if let Some(script) = root_script(call) {
            self.prompts += 1;
            self.scripts.push(script.clone());
            if !self.uac {
                let said = if call.program == "sudo" { "" } else { "0:248: execution error: User canceled. (-128)" };
                return Ok(Ran { ok: false, said: said.into() });
            }
            as_root(&script);
            return Ok(Ran { ok: true, said: String::new() });
        }
        let arg = |name: &str| call.args.iter().position(|a| a == name).and_then(|at| call.args.get(at + 1)).cloned();
        if call.program == "schtasks" {
            match call.args.first().map(String::as_str) {
                Some("/Create") => {
                    let text = Tools::read_xml(&arg("/XML").unwrap());
                    // Decided 24 December 2026: a Windows build never makes a task at boot (with no password, S4U)
                    assert!(!text.contains("<BootTrigger") && !text.contains("S4U"), "a task at boot made: {text}");
                    assert!(!self.elevated, "the task at login is the user's own: never made as an administrator");
                    self.task = Some(text.clone());
                    let name = arg("/TN").unwrap();
                    self.tasks.retain(|(n, _)| *n != name);
                    self.tasks.push((name, text));
                }
                Some("/Query") => {
                    let name = arg("/TN").unwrap();
                    return Ok(match self.tasks.iter().find(|(n, _)| *n == name) {
                        Some((_, xml)) => Ran { ok: true, said: xml.clone() },
                        None => Ran { ok: false, said: "ERROR: The system cannot find the file specified.".into() },
                    });
                }
                Some("/Delete") => {
                    let name = arg("/TN").unwrap();
                    self.tasks.retain(|(n, _)| *n != name);
                }
                _ => {}
            }
        }
        if call.program == "powershell.exe" {
            // Windows' administrator prompt for this program's hidden command; turned down, it never runs
            self.prompts += 1;
            assert!(call.args.iter().any(|arg| arg.contains("-Verb RunAs")), "{call:?}");
            let program = call.env.iter().find(|(k, _)| k == "HURAGOK_PROGRAM").map(|(_, v)| v.clone()).unwrap();
            assert!(!program.is_empty());
            if !self.uac {
                return Ok(Ran { ok: false, said: "Start-Process : This command cannot be run due to the error: The operation was canceled by the user.".into() });
            }
            let line = call.env.iter().find(|(k, _)| k == "HURAGOK_ARGUMENTS").map(|(_, v)| v.clone()).unwrap();
            let words = entry::windows_split(&line);
            assert_eq!(words[0], account::ELEVATED);
            self.steps.extend(account::parse(&words[1..]).unwrap().1);
            self.elevated = true;
            let code = account::elevated(&words[1..], self);
            self.elevated = false;
            return Ok(Ran { ok: code == 0, said: String::new() });
        }
        Ok(Ran { ok: true, said: String::new() })
    }

    fn terminal(&mut self) -> bool {
        self.terminal
    }

    fn take_back_batch_logon(&mut self, sid: &str) -> Result<bool, String> {
        assert!(self.elevated, "the right is changed only behind the administrator's prompt");
        if let Some(why) = &self.lsa_refuses {
            return Err(why.clone());
        }
        Ok(self.rights.remove(sid))
    }
}

/// `/bin/sh`'s words, as it reads them (single quotes, `\` outside them, `;` ending a command): enough to read back
/// what root's script does with each path.
fn sh_words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if !quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    any = true;
                }
            }
            c if !quoted && (c.is_whitespace() || c == ';') => {
                if any {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

/// What root's script does to files, done here: its copies and removals, up to its `||` (what it takes back when a
/// step fails, which a script that went through never runs).
fn as_root(script: &str) {
    let done = script.split(" || {").next().unwrap_or("");
    let words = sh_words(done);
    for (at, word) in words.iter().enumerate() {
        match word.as_str() {
            "/bin/cp" => {
                let to = Path::new(&words[at + 2]);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::copy(&words[at + 1], to).unwrap();
            }
            "/bin/rm" => {
                let _ = std::fs::remove_file(&words[at + 2]);
            }
            _ => {}
        }
    }
}

/// The script root was given, by `sudo /bin/sh -c` or macOS's administrator prompt (`osascript`).
fn root_script(call: &Call) -> Option<String> {
    match call.program.as_str() {
        "sudo" if call.args.first().map(String::as_str) == Some("/bin/sh") => call.args.get(2).cloned(),
        "/usr/bin/osascript" => call.args.get(6).cloned(),
        _ => None,
    }
}

/// The user's answers, every question kept.
struct Answers {
    yes: bool,
    asked: Vec<String>,
}

impl Answers {
    fn yes() -> Answers {
        Answers { yes: true, asked: Vec::new() }
    }

    fn no() -> Answers {
        Answers { yes: false, asked: Vec::new() }
    }

    fn confirm(&mut self) -> impl FnMut(&str) -> bool + '_ {
        |question: &str| {
            self.asked.push(question.to_string());
            self.yes
        }
    }
}

/// Nobody's asked anything: a question would be a mistake.
fn never(question: &str) -> bool {
    panic!("asked when nothing about the account changes: {question}")
}

/// launchd's domain for this user's agent, `gui/<uid>`, as the code makes it: the tests' own user's number, never a
/// fixed one (WSL runs them as root, 0; GitHub's runner as 1001, where the first CI run found `gui/0` assumed,
/// 25 December 2026).
fn gui() -> String {
    #[cfg(unix)]
    let uid = rustix::process::getuid().as_raw();
    #[cfg(not(unix))]
    let uid = 0;
    format!("gui/{uid}")
}

fn root(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join("huragok-autostart-tests").join(format!("{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn layout(system: System, root: &Path) -> Layout {
    let home = root.join("home").to_string_lossy().into_owned();
    let local = root.join("local").to_string_lossy().into_owned();
    let roaming = root.join("roaming").to_string_lossy().into_owned();
    let mut layout = Layout::of(system, &move |name| match name {
        "HOME" => Some(home.clone()),
        "LOCALAPPDATA" => Some(local.clone()),
        "APPDATA" => Some(roaming.clone()),
        _ => None,
    });
    layout.lingering = Some(root.join("linger"));
    layout.daemons = Some(root.join("LaunchDaemons"));
    layout
}

fn env(name: &str) -> Option<String> {
    match name {
        "USERNAME" | "USER" => Some("host".into()),
        "USERDOMAIN" => Some("LIVEPC".into()),
        "HOME" => Some("/Users/host".into()),
        "TMPDIR" => Some("/var/folders/xy/T/".into()),
        "PATH" => Some("/usr/bin".into()),
        _ => None,
    }
}

fn autostart(layout: &Layout, default: bool) -> Autostart {
    let program = layout.program();
    let data = if default { layout.data.clone() } else { layout.data.with_file_name("test data") };
    Autostart::new(layout, &program, &data, default, &env)
}

#[test]
fn windows_at_login_is_a_task_this_user_makes_alone_and_takes_off() {
    let root = root("windows-login");
    let layout = layout(System::Windows, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    assert_eq!(entry.state(&mut tools), Start::Off);
    let said = entry.set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line == "Made the task Huragok in Task Scheduler"), "{said:?}");
    // What it means, said as Windows has it (decided 24 December 2026): no at boot to compare it with
    let last = said.last().unwrap();
    assert!(last.contains("while you're signed in") && last.contains("automatic sign-in") && !last.contains("at boot"), "{last}");
    let task = tools.task.clone().unwrap();
    assert!(task.contains("<LogonTrigger>") && task.contains("<UserId>LIVEPC\\host</UserId>"));
    assert!(task.contains("<Arguments>service --autostarted --data "), "{task}");
    assert!(!tools.calls.iter().any(|call| call.program == "powershell.exe"), "no administrator for a task at login");
    assert_eq!(entry.state(&mut tools), Start::Login);
    assert!(entry.start_now(&mut tools).is_ok());
    assert_eq!(tools.lines().last().unwrap(), "schtasks /Run /TN Huragok");
    // Off: taken off, never by stopping anything
    let said = entry.set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line == "Took off the task Huragok"));
    assert!(said.last().unwrap().contains("a Huragok running keeps running"));
    assert_eq!(entry.state(&mut tools), Start::Off);
    assert!(!tools.lines().iter().any(|line| line.contains("/End")), "a running Huragok is never ended");
    let _ = std::fs::remove_dir_all(&root);
}

/// Decided 24 December 2026: on Windows Huragok starts by itself at login only. At boot is refused before anything is
/// run: no task made, no administrator asked for, nothing asked about the account, and at login never put in its place
/// unasked. Shown as not offered, never as a task's text.
#[test]
fn windows_never_makes_a_task_at_boot_nor_asks_anything_for_one() {
    let root = root("windows-no-boot");
    let layout = layout(System::Windows, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    assert_eq!(entry.set(Start::Boot, &mut tools, &mut never).unwrap_err(), install::NO_BOOT_ON_WINDOWS);
    let mut never_offered = |_: &BootRefused| -> bool { panic!("at boot is never tried on Windows: nothing to offer instead") };
    assert_eq!(entry.set_or_login(Start::Boot, &mut tools, &mut never, &mut never_offered).unwrap_err(), install::NO_BOOT_ON_WINDOWS);
    assert!(tools.calls.is_empty(), "nothing run: {:?}", tools.lines());
    assert_eq!(tools.prompts, 0);
    let shown = entry.show(Start::Boot);
    assert_eq!(shown, format!("{}.\n", install::NO_BOOT_ON_WINDOWS));
    assert!(!shown.contains("<BootTrigger") && !shown.contains("UAC"), "{shown}");
    assert_eq!(entry.state(&mut tools), Start::Off, "nothing was made");
    assert!(tools.tasks.is_empty() && tools.rights.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// A task at boot an earlier copy made, as it made them before 24 December 2026: a boot trigger, run as the user with
/// no password (S4U), only administrators allowed to change it.
fn earlier_boot_task(entry: &Autostart) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.4\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n  \
         <RegistrationInfo>\n    <Author>Huragok</Author>\n    <URI>\\{name}</URI>\n    <SecurityDescriptor>D:(A;;FA;;;BA)(A;;FA;;;SY)(A;;FRFX;;;{SID})</SecurityDescriptor>\n  \
         </RegistrationInfo>\n  <Triggers>\n    <BootTrigger>\n      <Enabled>true</Enabled>\n    </BootTrigger>\n  </Triggers>\n  <Principals>\n    \
         <Principal id=\"Author\">\n      <UserId>{user}</UserId>\n      <LogonType>S4U</LogonType>\n    </Principal>\n  </Principals>\n  \
         <Actions Context=\"Author\">\n    <Exec>\n      <Command>{program}</Command>\n      <Arguments>service --autostarted --data \"{data}\"</Arguments>\n    </Exec>\n  \
         </Actions>\n</Task>\n",
        name = entry.names.task,
        user = entry.entry.user,
        program = entry.entry.program,
        data = entry.entry.data,
    )
}

/// What an earlier copy left: its task at boot, an administrator's to take off (Task Scheduler refuses the user), and,
/// when `gave`, "Log on as a batch job" given to the account and recorded in the data folder's database.
fn earlier_copy(entry: &Autostart, tools: &mut Tools, gave: bool) {
    tools.tasks.retain(|(name, _)| *name != entry.names.task);
    tools.tasks.push((entry.names.task.clone(), earlier_boot_task(entry)));
    tools.refuse.retain(|(start, _)| start != "schtasks /Delete");
    tools.refuse.push(("schtasks /Delete".into(), "ERROR: Access is denied.".into()));
    if gave {
        tools.rights.insert(SID.into());
        let granted = Granted { sid: SID.into(), user: "LIVEPC\\host".into(), at: 5 };
        assert!(account::note(Path::new(&entry.entry.data), Some(&granted), "An earlier copy gave the right"));
    }
}

/// The tidy-up after a copy from before 24 December 2026 (a test install, the switch's rehearsal): its task at boot is
/// known for what it is and goes behind one administrator prompt as starting by itself is set to at login, with the
/// right it gave offered back first, in plain words, behind the same prompt; then the user's own task at login.
#[test]
fn windows_an_earlier_copys_task_at_boot_goes_behind_one_prompt_with_the_right_it_gave_offered_back() {
    let root = root("windows-earlier-boot");
    let layout = layout(System::Windows, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    earlier_copy(&entry, &mut tools, true);
    assert_eq!(entry.state(&mut tools), Start::Boot, "known for what it is");
    let mut answers = Answers::yes();
    let said = entry.set(Start::Login, &mut tools, &mut answers.confirm()).unwrap();
    assert_eq!(answers.asked.len(), 1, "{:?}", answers.asked);
    assert!(answers.asked[0].starts_with("An earlier copy of Huragok gave your account (LIVEPC\\host) \"Log on as a batch job\""), "{:?}", answers.asked);
    assert_eq!(tools.prompts, 1, "one administrator prompt for both: {said:?}");
    assert_eq!(tools.steps, [account::Step::RemoveTask("Huragok".into()), account::Step::Revoke(SID.into())]);
    assert!(said.iter().any(|line| line.contains("is a task at boot an earlier copy made") && line.contains("a UAC prompt")), "{said:?}");
    let task_off = said.iter().position(|line| line == "Took off the task Huragok (at boot, an earlier copy's)");
    let right_back = said.iter().position(|line| line.starts_with("Took \"Log on as a batch job\" back from your account (LIVEPC\\host), as you said"));
    let made = said.iter().position(|line| line == "Made the task Huragok in Task Scheduler");
    assert!(task_off.unwrap() < right_back.unwrap() && right_back.unwrap() < made.unwrap(), "{said:?}");
    assert_eq!(entry.state(&mut tools), Start::Login);
    assert!(tools.task.as_ref().unwrap().contains("<LogonTrigger>"));
    assert!(tools.rights.is_empty() && entry.granted().is_none(), "taken back, and no longer recorded");
    let kinds = events(&layout);
    assert_eq!(kinds.len(), 2, "every change to the account written down: {kinds:?}");
    assert!(kinds[1].starts_with("Took \"Log on as a batch job\" back"), "{kinds:?}");
    // Run as an administrator, with no right to give back: taken off at once, no prompt
    earlier_copy(&entry, &mut tools, false);
    tools.refuse.clear();
    tools.prompts = 0;
    let said = entry.set(Start::Off, &mut tools, &mut never).unwrap();
    assert_eq!(tools.prompts, 0, "{said:?}");
    assert!(said.iter().any(|line| line == "Took off the task Huragok (at boot, an earlier copy's)"), "{said:?}");
    assert_eq!(entry.state(&mut tools), Start::Off);
    let _ = std::fs::remove_dir_all(&root);
}

/// The right is given back only when Huragok recorded giving it, and only with the user's yes: a no keeps it (said,
/// with how to take it off by hand) and it's offered again next time; a right Huragok didn't give is never touched.
#[test]
fn windows_only_the_right_an_earlier_copy_recorded_giving_is_offered_back() {
    let root = root("windows-earlier-right");
    let layout = layout(System::Windows, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    earlier_copy(&entry, &mut tools, true);
    // Off, keeping the right: asked, kept, and the task taken off
    let mut answers = Answers::no();
    let said = entry.set(Start::Off, &mut tools, &mut answers.confirm()).unwrap();
    assert_eq!(answers.asked.len(), 1);
    assert!(answers.asked[0].contains("Take that right back"), "{:?}", answers.asked);
    assert!(said.iter().any(|line| line.starts_with("Kept \"Log on as a batch job\" on your account")), "{said:?}");
    assert_eq!(tools.steps, [account::Step::RemoveTask("Huragok".into())]);
    assert!(tools.rights.contains(SID) && entry.granted().is_some(), "kept, and still Huragok's to offer back");
    assert_eq!(entry.state(&mut tools), Start::Off);
    // Off again: offered again (no task now), and taken back behind one prompt
    tools.prompts = 0;
    tools.steps.clear();
    let mut answers = Answers::yes();
    let said = entry.set(Start::Off, &mut tools, &mut answers.confirm()).unwrap();
    assert_eq!((answers.asked.len(), tools.prompts), (1, 1));
    assert!(said.iter().any(|line| line.starts_with("Took \"Log on as a batch job\" back from your account (LIVEPC\\host), as you said")), "{said:?}");
    assert_eq!(tools.steps, [account::Step::Revoke(SID.into())]);
    assert!(tools.rights.is_empty() && entry.granted().is_none());
    // Gone from the record: never offered again, and a right Huragok didn't give is never touched
    tools.rights.insert(SID.into());
    tools.prompts = 0;
    entry.set(Start::Off, &mut tools, &mut never).unwrap();
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(tools.rights.contains(SID) && tools.prompts == 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// Behind the prompt, every failure says why (its window is hidden: what a tool said was once lost, 2 December 2026);
/// turned down, nothing changes.
#[test]
fn windows_taking_an_earlier_copys_task_off_says_why_when_it_cant() {
    let root = root("windows-earlier-why");
    let layout = layout(System::Windows, &root);
    let mut entry = autostart(&layout, true);
    // The prompt turned down: nothing changed, the task still there
    let mut tools = Tools { uac: false, ..Tools::new() };
    earlier_copy(&entry, &mut tools, false);
    let why = entry.set(Start::Login, &mut tools, &mut never).unwrap_err();
    assert_eq!(why, "Windows' administrator prompt was turned down: nothing was changed");
    assert_eq!(entry.state(&mut tools), Start::Boot, "left as it was");
    // Task Scheduler refusing even the administrator: its words come back
    let mut refusing = RefusesDelete(Tools::new());
    earlier_copy(&entry, &mut refusing.0, false);
    let why = entry.set(Start::Login, &mut refusing, &mut never).unwrap_err();
    assert_eq!(why, "couldn't take off the task Huragok: ERROR: The system cannot find the path specified.");
    // LSA refusing to take the right back: said, with how to ask again; the task goes all the same
    let mut tools = Tools { lsa_refuses: Some("Windows wouldn't take the right back: Access is denied. (os error 5) (0xC0000022)".into()), ..Tools::new() };
    earlier_copy(&entry, &mut tools, true);
    let said = entry.set(Start::Off, &mut tools, &mut Answers::yes().confirm()).unwrap();
    assert!(
        said.iter().any(|line| line == "Couldn't take \"Log on as a batch job\" back from your account: Windows wouldn't take the right back: Access is denied. (os error 5) (0xC0000022); `huragok autostart off` asks again"),
        "{said:?}"
    );
    assert!(tools.rights.contains(SID) && entry.granted().is_some(), "still recorded, to be offered again");
    assert_eq!(entry.state(&mut tools), Start::Off);
    // A tool that says nothing at all still gets a reason
    let mut tools = Tools::new();
    tools.refuse.push(("schtasks /Create".into(), String::new()));
    let why = autostart(&layout, false).set(Start::Login, &mut tools, &mut never).unwrap_err();
    assert!(why.ends_with(": it ended with an error and said nothing"), "{why}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Task Scheduler refusing to delete a task, even behind the administrator's prompt.
struct RefusesDelete(Tools);

impl Runner for RefusesDelete {
    fn run(&mut self, call: &Call) -> std::io::Result<Ran> {
        if self.0.elevated && call.program == "schtasks" && call.args.first().is_some_and(|a| a == "/Delete") {
            self.0.calls.push(call.clone());
            return Ok(Ran { ok: false, said: "ERROR: The system cannot find the path specified.".into() });
        }
        if call.program == "powershell.exe" {
            self.0.prompts += 1;
            let line = call.env.iter().find(|(k, _)| k == "HURAGOK_ARGUMENTS").map(|(_, v)| v.clone()).unwrap();
            let words = entry::windows_split(&line);
            self.0.steps.extend(account::parse(&words[1..]).unwrap().1);
            self.0.elevated = true;
            let code = account::elevated(&words[1..], self);
            self.0.elevated = false;
            return Ok(Ran { ok: code == 0, said: String::new() });
        }
        self.0.run(call)
    }

    fn take_back_batch_logon(&mut self, sid: &str) -> Result<bool, String> {
        self.0.take_back_batch_logon(sid)
    }
}

/// The events Huragok wrote about the account, as `report` shows them.
fn events(layout: &Layout) -> Vec<String> {
    let data = service::places::DataFolder::new(&layout.data);
    let store = service::store::Store::open(&data, false).unwrap();
    let mut statement = store.conn().prepare("SELECT text FROM events WHERE kind = 'account.right' ORDER BY id").unwrap();
    statement.query_map([], |row| row.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_launch_daemon_is_started_now_only_by_a_sudo_that_asks_nothing() {
    let root = root("macos-start");
    let layout = layout(System::MacOs, &root);
    let entry = autostart(&layout, true);
    let daemon = entry.daemon_file().unwrap();
    std::fs::create_dir_all(daemon.parent().unwrap()).unwrap();
    std::fs::write(&daemon, entry.text(Start::Boot)).unwrap();
    let mut tools = Tools::new();
    assert!(entry.start_now(&mut tools).is_ok());
    assert_eq!(tools.lines(), ["sudo -n /bin/launchctl kickstart system/io.github.littlegroove.huragok"]);
    assert!(!tools.calls[0].terminal, "a command or the window never asks for a password");
    tools.refuse.push(("sudo -n".into(), "sudo: a password is required".into()));
    assert!(entry.start_now(&mut tools).unwrap_err().contains("a password is required"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn windows_says_the_python_versions_startup_item_is_there_and_leaves_it() {
    let root = root("windows-python");
    let layout = layout(System::Windows, &root);
    let item = layout.python_startup.clone().unwrap();
    std::fs::create_dir_all(item.parent().unwrap()).unwrap();
    std::fs::write(&item, "@echo off\r\nstart \"Huragok\" start.cmd\r\n").unwrap();
    let mut tools = Tools::new();
    let said = autostart(&layout, true).set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("The Python version also starts at login") && line.contains("`huragok takeover` turns it off")), "{said:?}");
    assert!(item.exists(), "never removed: it's the Python install's");
    // A test install's entry is its own: the Python version's item isn't its business
    let said = autostart(&layout, false).set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(!said.iter().any(|line| line.contains("Python")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn linux_at_login_is_a_user_unit_and_at_boot_the_user_lingers() {
    let root = root("linux");
    let layout = layout(System::Linux, &root);
    let mut entry = autostart(&layout, true);
    let unit = entry.unit_file().unwrap();
    let mut tools = Tools::new();
    assert_eq!(entry.state(&mut tools), Start::Off);
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    let text = std::fs::read_to_string(&unit).unwrap();
    assert!(text.contains("KillMode=process\n") && text.contains("--autostarted"));
    assert_eq!(tools.lines(), ["systemctl --user daemon-reload", "systemctl --user enable huragok.service"]);
    assert_eq!(entry.state(&mut tools), Start::Login);
    // At boot: lingering turned on, and remembered as Huragok's own doing
    tools.calls.clear();
    entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    assert_eq!(tools.lines()[0], "loginctl enable-linger");
    std::fs::create_dir_all(root.join("linger")).unwrap();
    std::fs::write(root.join("linger").join("host"), b"").unwrap(); // what logind does
    assert_eq!(entry.state(&mut tools), Start::Boot);
    assert!(std::fs::read_to_string(&unit).unwrap().starts_with("# Huragok starts by itself: at boot, lingering turned on by Huragok"));
    // Off: the unit goes and lingering with it, as Huragok turned it on; nothing is stopped
    tools.calls.clear();
    let said = entry.set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("Turned lingering off again")));
    assert!(!unit.exists());
    assert_eq!(tools.lines(), ["loginctl disable-linger", "systemctl --user disable huragok.service", "systemctl --user daemon-reload"]);
    assert!(!tools.lines().iter().any(|line| line.contains("stop") || line.contains("--now")), "a running Huragok keeps running");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn linux_never_turns_off_lingering_the_host_had_on_and_says_how_when_it_cant_turn_it_on() {
    let root = root("linux-linger");
    let layout = layout(System::Linux, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    std::fs::create_dir_all(root.join("linger")).unwrap();
    std::fs::write(root.join("linger").join("host"), b"").unwrap(); // on before Huragok
    entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    assert!(!tools.lines().iter().any(|line| line.starts_with("loginctl")), "already lingering: nothing to turn on");
    entry.set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(!tools.lines().iter().any(|line| line.starts_with("loginctl")), "the host's own lingering is left on");
    std::fs::remove_file(root.join("linger").join("host")).unwrap();
    tools.refuse.push(("loginctl enable-linger".into(), "Access denied".into()));
    let said = entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("sudo loginctl enable-linger host")), "{said:?}");
    assert!(said.last().unwrap().contains("at login on Linux until lingering is on"), "never said to start at boot when it can't: {said:?}");
    // And never afterwards (the audit of 7 December 2026, I4): what `huragok autostart`, the self-test and the window
    // read says at login, and how to make it at boot, though the unit was written for at boot
    assert_eq!(entry.state(&mut tools), Start::Login, "nothing starts it before someone signs in");
    let waits = entry.waits_for_lingering().expect("said");
    assert!(waits.contains("sudo loginctl enable-linger host"), "{waits}");
    // Lingering turned on by hand since: at boot, and nothing more said
    std::fs::write(root.join("linger").join("host"), b"").unwrap();
    assert_eq!(entry.state(&mut tools), Start::Boot);
    assert_eq!(entry.waits_for_lingering(), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// The audit of 7 December 2026, I5: `sudo huragok autostart boot` (at boot "needs an administrator") on a Mac wrote a
/// LaunchDaemon running Huragok, and every server it starts, as root: the entry's user is USER, which sudo makes root,
/// and nothing refused it. On Linux too an entry is refused for root, and for no user at all. Nothing is written or run.
#[test]
fn linux_and_macos_never_set_up_an_entry_that_runs_as_root() {
    let root = root("as-root");
    let as_root = |name: &str| match name {
        "USER" | "LOGNAME" => Some("root".to_string()),
        "HOME" => Some("/Users/host".to_string()),
        "TMPDIR" => Some("/var/folders/xy/T/".to_string()),
        "PATH" => Some("/usr/bin".to_string()),
        _ => None,
    };
    let nobody = |name: &str| (name == "HOME").then(|| "/home/host".to_string());
    for system in [System::MacOs, System::Linux] {
        let layout = layout(system, &root);
        for (env, word) in [(&as_root as &dyn Fn(&str) -> Option<String>, "never runs as root"), (&nobody, "can't tell which user")] {
            for start in [Start::Boot, Start::Login] {
                let mut entry = Autostart::new(&layout, &layout.program(), &layout.data, true, env);
                let mut tools = Tools::new();
                let why = entry.set(start, &mut tools, &mut never).unwrap_err();
                assert!(why.contains(word), "{system:?} {start:?}: {why}");
                assert!(tools.calls.is_empty(), "nothing run: {:?}", tools.lines());
            }
        }
        for folder in [root.join("LaunchDaemons"), root.join("home")] {
            assert!(!folder.exists(), "nothing written: {}", folder.display());
        }
        // Off is always allowed (taking an entry away)
        let mut entry = Autostart::new(&layout, &layout.program(), &layout.data, true, &as_root);
        assert!(entry.set(Start::Off, &mut Tools::new(), &mut never).is_ok());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn linux_without_systemd_for_the_user_says_so() {
    let root = root("linux-no-systemd");
    let layout = layout(System::Linux, &root);
    let mut tools = Tools::new();
    tools.refuse.push(("systemctl --user daemon-reload".into(), "Failed to connect to bus: No medium found".into()));
    let mut entry = autostart(&layout, true);
    let why = entry.set(Start::Login, &mut tools, &mut never).unwrap_err();
    assert!(why.contains("systemctl --user enable huragok.service failed: Failed to connect to bus"), "{why}");
    assert!(!entry.unit_file().unwrap().exists(), "nothing left behind");
    assert_eq!(entry.state(&mut tools), Start::Off, "never said to be on when it isn't");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn linux_and_macos_never_replace_the_python_versions_item() {
    for system in [System::Linux, System::MacOs] {
        let root = root(&format!("python-{}", system.name()));
        let layout = layout(system, &root);
        let item = layout.python_startup.clone().unwrap();
        std::fs::create_dir_all(item.parent().unwrap()).unwrap();
        std::fs::write(&item, "ExecStart=\"/home/host/huragok/start.sh\" start --no-menu\n").unwrap();
        let mut tools = Tools::new();
        let why = autostart(&layout, true).set(Start::Login, &mut tools, &mut never).unwrap_err();
        assert!(why.contains("the Python version's start-at-login item") && why.contains("never replaces it"), "{why}");
        // The takeover turns it off, keeping it to put back; one turned off by hand in its window can't be put back
        // (the Mac rehearsal's finding, 26 December 2026)
        assert!(why.contains("`huragok takeover`") && !why.contains("(W)"), "{why}");
        assert!(std::fs::read_to_string(&item).unwrap().contains("start.sh"), "left as it was");
        assert!(tools.calls.iter().all(|call| call.program == "schtasks"), "nothing run");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The Python version's start-at-login item as its `core/desktop.py` writes it on `system`, for its folder `home`.
fn python_item(system: System, home: &str) -> String {
    match system {
        System::MacOs => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>AbandonProcessGroup</key>\n\t<true/>\n\t<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>HURAGOK_STARTED_BY</key>\n\t\t<string>launchd</string>\n\t\t<key>PATH</key>\n\t\t<string>/usr/bin:/bin</string>\n\t</dict>\n\t<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>\n\t<key>Label</key>\n\t<string>io.github.littlegroove.huragok</string>\n\t<key>ProcessType</key>\n\t<string>Interactive</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>/bin/sh</string>\n\t\t<string>{home}/start.sh</string>\n\t\t<string>start</string>\n\t\t<string>--no-menu</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>ThrottleInterval</key>\n\t<integer>10</integer>\n\t<key>WorkingDirectory</key>\n\t<string>{home}</string>\n</dict>\n</plist>\n"
        ),
        _ => format!(
            "[Unit]\nDescription=Huragok\nAfter=network-online.target\n\n[Service]\nWorkingDirectory={home}\nExecStart=\"{home}/start.sh\" start --no-menu\nKillMode=process\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n"
        ),
    }
}

#[test]
fn linux_and_macos_never_take_the_python_versions_item_in_the_default_place_for_their_own() {
    // The pre-release audit's release-blocker 2: the default install's entry has the Python item's file, and was read
    // as Huragok's own at login, so starting Huragok through it started the Python Huragok instead
    for system in [System::Linux, System::MacOs] {
        let root = root(&format!("python-default-{}", system.name()));
        let layout = layout(system, &root);
        let item = layout.python_startup.clone().unwrap();
        let entry = autostart(&layout, true);
        assert_eq!(Some(&item), entry.unit_file().or(entry.agent_file()).as_ref(), "the same file: the names clash");
        std::fs::create_dir_all(item.parent().unwrap()).unwrap();
        let text = python_item(system, "/Users/host/huragok");
        std::fs::write(&item, &text).unwrap();
        let mut tools = Tools::new();
        assert_eq!(entry.state(&mut tools), Start::Off, "{}: the Python version's item isn't this Huragok's", system.name());
        let why = entry.start_now(&mut tools).unwrap_err();
        assert!(why.contains("of Huragok's own"), "{why}");
        assert!(tools.calls.is_empty(), "nothing started through it: {:?}", tools.lines());
        assert_eq!(std::fs::read_to_string(&item).unwrap(), text, "left as it was");
        // Huragok's own entry in the same place is still its own
        std::fs::remove_file(&item).unwrap();
        let mut entry = autostart(&layout, true);
        entry.set(Start::Login, &mut tools, &mut never).unwrap();
        assert_eq!(entry.state(&mut tools), Start::Login);
        tools.calls.clear();
        entry.start_now(&mut tools).unwrap();
        assert!(!tools.calls.is_empty(), "started through its own entry");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn linux_and_macos_off_never_removes_the_python_versions_item_nor_writes_over_anything_else() {
    // The pre-release audit's should-fix 10: `autostart off`, `uninstall` and `install --autostart off` deleted the
    // Python version's item in the default place without keeping its bytes, so the live Python install no longer
    // started by itself
    for system in [System::Linux, System::MacOs] {
        let root = root(&format!("python-off-{}", system.name()));
        let layout = layout(system, &root);
        let item = layout.python_startup.clone().unwrap();
        std::fs::create_dir_all(item.parent().unwrap()).unwrap();
        let text = python_item(system, "/Users/host/huragok");
        std::fs::write(&item, &text).unwrap();
        let mut tools = Tools::new();
        let said = autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
        assert!(said.iter().any(|line| line.contains("the Python version's start-at-login item, not this Huragok's: left as it is")), "{said:?}");
        assert_eq!(std::fs::read_to_string(&item).unwrap(), text, "{}: left byte for byte", system.name());
        assert!(tools.calls.is_empty(), "nothing run on it: {:?}", tools.lines());
        // At boot on macOS writes the daemon, and the agent's place holds the Python item: refused, left
        let why = autostart(&layout, true).set(Start::Boot, &mut tools, &mut never).unwrap_err();
        assert!(why.contains("Python version's start-at-login item"), "{why}");
        assert_eq!(std::fs::read_to_string(&item).unwrap(), text);
        // Something of the host's own in the place (not the Python version's): never written over, never removed
        std::fs::write(&item, "# the host's own\n").unwrap();
        let why = autostart(&layout, true).set(Start::Login, &mut tools, &mut never).unwrap_err();
        assert!(why.contains("isn't Huragok's entry: left as it is") && why.contains("move it away first"), "{why}");
        autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
        assert_eq!(std::fs::read_to_string(&item).unwrap(), "# the host's own\n");
        assert!(tools.calls.is_empty(), "{:?}", tools.lines());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn macos_at_login_is_a_launch_agent_and_at_boot_a_launch_daemon_by_sudo() {
    let root = root("macos");
    let layout = layout(System::MacOs, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    let agent = entry.agent_file().unwrap();
    let text = std::fs::read_to_string(&agent).unwrap();
    assert!(text.contains("<key>AbandonProcessGroup</key>\n\t<true/>"));
    assert!(tools.lines()[0].starts_with("launchctl enable gui/"), "{:?}", tools.lines());
    assert_eq!(entry.state(&mut tools), Start::Login);
    // launchctl not working: the file alone does it (unless someone turned it off by hand), said, never a failure
    tools.refuse.push(("launchctl enable".into(), "launchctl: not found".into()));
    let said = entry.set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("that matters only if it was turned off by hand")), "{said:?}");
    tools.refuse.clear();
    // At boot: a LaunchDaemon, put in by root in one go (sudo asking in the terminal), the agent taken away once it's in
    tools.calls.clear();
    let said = entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("sudo asks for your password")), "{said:?}");
    assert_eq!(tools.calls.len(), 1, "one question for the administrator: {:?}", tools.lines());
    assert!(tools.calls[0].program == "sudo" && tools.calls[0].terminal && tools.calls[0].args[..2] == ["/bin/sh", "-c"]);
    let daemon = entry.daemon_file().unwrap();
    let script = &tools.scripts[0];
    for step in ["/bin/cp ", "/usr/sbin/chown root:wheel ", "/bin/chmod 644 ", "/bin/launchctl enable system/io.github.littlegroove.huragok"] {
        assert!(script.contains(step), "{step}: {script}");
    }
    assert!(daemon.exists() && !agent.exists(), "the daemon in, the agent out");
    assert_eq!(entry.state(&mut tools), Start::Boot);
    let _ = std::fs::remove_dir_all(&root);
}

/// The Mac audit of 26 December 2026: what launchd has of the entry's job (loaded or not, running and as which
/// process, how it last ended, a job loaded as it was before its file changed) is said on the self-test's line about
/// starting by itself, so a Mac host's report shows it. Only `launchctl print` is run: nothing changes.
#[test]
fn macos_says_what_launchd_has_of_its_entry() {
    let root = root("macos-launchd-print");
    let linux = layout(System::Linux, &root);
    let layout = layout(System::MacOs, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    assert_eq!(entry.launchd(&mut tools), None, "off: nothing to ask");
    assert!(tools.calls.is_empty());
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    tools.calls.clear();
    let target = format!("{}/io.github.littlegroove.huragok", gui());
    let asked = format!("launchctl print {target}");
    tools.refuse.push((asked.clone(), format!("Could not find service \"io.github.littlegroove.huragok\" in domain for user gui: {}", gui())));
    let said = entry.launchd(&mut tools).unwrap();
    assert!(said.starts_with(&format!("launchd hasn't loaded {target} (`launchctl print`: Could not find service")), "{said}");
    assert!(said.ends_with("nobody is signed in at the Mac (an entry at login runs only in a signed-in session), or it was written since the last sign-in"), "{said}");
    assert_eq!(tools.lines(), std::slice::from_ref(&asked), "only asked");
    tools.refuse.clear();
    let program = layout.program().display().to_string();
    let print = |state: &str, program: &str, rest: &str| {
        format!(
            "{target} = {{\n\tactive count = 1\n\tpath = /x/io.github.littlegroove.huragok.plist\n\ttype = LaunchAgent\n\tstate = {state}\n\n\tprogram = {program}\n\targuments = {{\n\t\t{program}\n\t\tservice\n\t}}\n\n{rest}\tspawn type = interactive (4)\n\tproperties = keepalive | runatload\n\tendpoints = {{\n\t\tstate = 0\n\t}}\n}}\n"
        )
    };
    tools.answers.push((asked.clone(), print("running", &program, "\tpid = 4242\n\truns = 1\n\tlast exit code = (never exited)\n")));
    assert_eq!(entry.launchd(&mut tools).unwrap(), format!("launchd ({target}): running, process 4242, started 1 time since it was loaded, last exit code (never exited)"));
    // Ended by a signal, and loaded as its file was before (another program then): both said
    let before = "/Users/x/Downloads/Huragok.app/Contents/MacOS/huragok";
    tools.answers = vec![(asked.clone(), print("not running", before, "\truns = 3\n\tlast exit code = 0\n\tlast terminating signal = Killed: 9\n"))];
    let said = entry.launchd(&mut tools).unwrap();
    assert_eq!(
        said,
        format!(
            "launchd ({target}): not running, started 3 times since it was loaded, last exit code 0, last ended by Killed: 9, it runs {before} as it was \
             loaded, while its file names {program}: the file is read at its next load"
        )
    );
    // Not a Mac: nothing asked
    assert_eq!(autostart(&linux, true).launchd(&mut tools), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// The Mac audit of 26 December 2026 (the pre-release audit's release-blocker 2, at launchd's end): launchd keeps a job
/// as it was loaded. One loaded under the entry's label from another file (the Python version's item, whose unloading
/// the takeover couldn't do, or this entry before its program changed) is let go before Huragok is started through the
/// entry, so the start runs this entry's program, never the Python Huragok.
#[test]
fn macos_starts_through_its_own_entry_never_a_job_launchd_loaded_from_another_file() {
    let root = root("macos-stale-job");
    let layout = layout(System::MacOs, &root);
    let mut entry = autostart(&layout, true);
    let mut tools = Tools::new();
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    let target = format!("{}/io.github.littlegroove.huragok", gui());
    let print = |program: &str| format!("{target} = {{\n\tstate = not running\n\tprogram = {program}\n\targuments = {{\n\t\t{program}\n\t}}\n}}\n");
    let asked = format!("launchctl print {target}");
    // Loaded from this entry: started again as it is
    tools.calls.clear();
    tools.answers.push((asked.clone(), print(&layout.program().display().to_string())));
    entry.start_now(&mut tools).unwrap();
    assert_eq!(tools.lines(), [asked.clone(), format!("launchctl kickstart {target}")]);
    // Loaded from the Python version's item: let go first, then this entry loaded (which starts it)
    tools.calls.clear();
    tools.answers = vec![(asked.clone(), print("/bin/sh"))];
    entry.start_now(&mut tools).unwrap();
    let lines: Vec<String> = tools.lines().iter().map(|line| line.replace('"', "")).collect();
    let agent = entry.agent_file().unwrap();
    assert_eq!(lines, [asked.clone(), format!("launchctl bootout {target}"), asked.clone(), format!("launchctl bootstrap {} {}", gui(), agent.display())]);
    let _ = std::fs::remove_dir_all(&root);
}

/// Which of `steps` come in `script`, in order (each found after the one before).
fn in_order(script: &str, steps: &[&str]) -> bool {
    let mut from = 0;
    steps.iter().all(|step| match script[from..].find(step) {
        Some(at) => {
            from += at + step.len();
            true
        }
        None => false,
    })
}

#[test]
fn macos_at_boot_is_loaded_now_and_moving_between_login_and_boot_moves_huragok_now() {
    // The pre-release audit's should-fix 4: the LaunchDaemon was written but never loaded (launchd only read it at the
    // next boot), and moving between the agent and the daemon left the old one loaded until a restart
    let root = root("macos-launchd");
    let layout = layout(System::MacOs, &root);
    let mut entry = autostart(&layout, true);
    let (agent, daemon) = (entry.agent_file().unwrap(), entry.daemon_file().unwrap());
    let label = "io.github.littlegroove.huragok";
    let mut tools = Tools::new();
    entry.set(Start::Login, &mut tools, &mut never).unwrap();
    assert!(!entry.loaded, "at login only allowed; started through it when Huragok isn't running (start_now)");
    // At login to at boot: the agent booted out (Huragok with it: its servers keep running), then the daemon loaded,
    // which starts Huragok under it now
    tools.calls.clear();
    let said = entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    let script = tools.scripts.last().unwrap().clone();
    assert!(
        in_order(&script, &["/bin/cp ", "/bin/launchctl enable system/", &format!("/bin/launchctl bootout {}/{label}", gui()), "/bin/launchctl bootstrap system "]),
        "the agent out before the daemon loads: {script}"
    );
    assert!(script.contains(&format!("/bin/launchctl print system/{label}")), "one already loaded stays loaded: {script}");
    assert!(entry.loaded && said.iter().any(|line| line.contains("Loaded it into launchd")), "{said:?}");
    assert!(daemon.exists() && !agent.exists());
    // What a step failing takes back: the daemon removed, the agent loaded again
    let undo = script.split(" || {").nth(1).unwrap();
    assert!(undo.contains("/bin/rm -f ") && undo.contains(&format!("/bin/launchctl bootstrap {} ", gui())) && undo.contains("exit 1"), "{undo}");
    // At boot to at login: the daemon booted out and removed by root, the agent written and loaded now
    tools.calls.clear();
    let mut entry = autostart(&layout, true);
    let said = entry.set(Start::Login, &mut tools, &mut never).unwrap();
    let script = tools.scripts.last().unwrap().clone();
    assert!(in_order(&script, &[&format!("/bin/launchctl bootout system/{label}"), "/bin/rm -f "]), "{script}");
    assert!(!daemon.exists() && agent.exists());
    let load = format!("launchctl bootstrap {} {}", gui(), agent.display());
    assert!(tools.lines().iter().any(|line| line.replace('"', "") == load), "{:?}", tools.lines());
    assert!(entry.loaded && said.iter().any(|line| line.contains("starts Huragok under it now")), "{said:?}");
    // Off, Huragok not running: the agent removed and launchd lets go of it (the takeover's undo then loads the Python
    // item of the same label)
    tools.calls.clear();
    autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(!agent.exists());
    assert_eq!(tools.lines(), [format!("launchctl bootout {}/{label}", gui())]);
    // At boot to off, Huragok not running: booted out too
    autostart(&layout, true).set(Start::Boot, &mut tools, &mut never).unwrap();
    autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(!daemon.exists());
    assert!(tools.scripts.last().unwrap().contains(&format!("/bin/launchctl bootout system/{label}")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn macos_off_never_stops_a_huragok_running_under_its_entry() {
    let root = root("macos-running");
    let layout = layout(System::MacOs, &root);
    let mut tools = Tools::new();
    autostart(&layout, true).set(Start::Boot, &mut tools, &mut never).unwrap();
    std::fs::create_dir_all(&layout.data).unwrap();
    let lock = service::lock::take(&service::DataFolder::new(&layout.data)).unwrap();
    let said = autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
    let script = tools.scripts.last().unwrap();
    assert!(!script.contains("bootout") && script.contains("/bin/rm -f "), "{script}");
    assert!(said.iter().any(|line| line.contains("keeps running")), "{said:?}");
    autostart(&layout, true).set(Start::Login, &mut tools, &mut never).unwrap();
    tools.calls.clear();
    autostart(&layout, true).set(Start::Off, &mut tools, &mut never).unwrap();
    assert!(!tools.lines().iter().any(|line| line.contains("bootout")), "{:?}", tools.lines());
    drop(lock);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn macos_at_boot_from_the_window_asks_through_macos_own_prompt_and_offers_at_login_when_turned_down() {
    // The pre-release audit's should-fix 3: the window has no terminal, so sudo couldn't ask; the first start failed,
    // its reason only in the startup log
    let root = root("macos-window");
    let mut layout = layout(System::MacOs, &root);
    layout.daemons = Some(root.join("Launch Daemons 'quoted' & $x")); // any path reaches root's script whole
    let mut entry = autostart(&layout, true);
    let daemon = entry.daemon_file().unwrap();
    let mut tools = Tools { terminal: false, ..Tools::new() };
    let said = entry.set(Start::Boot, &mut tools, &mut never).unwrap();
    assert!(said.iter().any(|line| line.contains("macOS asks for an administrator's name and password")), "{said:?}");
    assert_eq!(tools.calls.len(), 1, "{:?}", tools.lines());
    let call = &tools.calls[0];
    assert_eq!(call.program, "/usr/bin/osascript");
    assert!(!call.terminal && call.args.iter().any(|arg| arg.contains("with administrator privileges")), "{call:?}");
    assert!(call.args[..6].iter().all(|arg| !arg.contains("LaunchDaemons") && !arg.contains("Launch Daemons")), "paths never in AppleScript's text: {call:?}");
    assert!(daemon.exists(), "read back through the shell's quoting, the daemon is where it should be");
    assert!(!tools.calls.iter().any(|call| call.program == "sudo"));
    // Turned down: nothing changed, why said, and at login offered
    let root2 = self::root("macos-window-no");
    let layout = self::layout(System::MacOs, &root2);
    let mut tools = Tools { terminal: false, uac: false, ..Tools::new() };
    let mut offered = Vec::new();
    let why = autostart(&layout, true)
        .set_or_login(Start::Boot, &mut tools, &mut never, &mut |refused: &BootRefused| {
            offered.push(refused.said());
            false
        })
        .unwrap_err();
    assert!(why.contains("macOS's administrator prompt was turned down") && why.contains("Recommended: start Huragok at login instead"), "{why}");
    assert_eq!(offered.len(), 1);
    let entry = autostart(&layout, true);
    assert!(!entry.daemon_file().unwrap().exists() && !entry.agent_file().unwrap().exists(), "nothing written");
    let (start, said) = autostart(&layout, true).set_or_login(Start::Boot, &mut tools, &mut never, &mut |_: &BootRefused| true).unwrap();
    assert_eq!(start, Start::Login);
    assert!(said[0].contains("turned down"), "{said:?}");
    assert!(entry.agent_file().unwrap().exists());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn root_s_script_quotes_every_path_whole() {
    for path in ["/Library/LaunchDaemons/io.github.littlegroove.huragok.plist", "/tmp/a b/it's & $HOME;`x`\\y.plist", ""] {
        let words = sh_words(&format!("/bin/rm -f {}", install::autostart::sh_quote(path)));
        assert_eq!(words, ["/bin/rm", "-f", path], "{path}");
    }
    let script = install::autostart::daemon_in("/tmp/x y.plist", "/Library/LaunchDaemons/l.plist", "l", None, true);
    assert!(!script.split(" || {").nth(1).unwrap().contains("/bin/rm"), "one there before is never removed by a failed replace: {script}");
    assert_eq!(install::autostart::daemon_out("/L/l.plist", "l", false), "/bin/rm -f /L/l.plist");
}

#[test]
fn show_prints_the_entry_and_its_commands_writing_nothing() {
    for system in [System::Windows, System::Linux, System::MacOs] {
        let root = root(&format!("show-{}", system.name()));
        let layout = layout(system, &root);
        let entry = autostart(&layout, false);
        for start in [Start::Login, Start::Boot] {
            let shown = entry.show(start);
            if !start.offered(system) {
                assert_eq!(shown, format!("{}.\n", install::NO_BOOT_ON_WINDOWS), "at boot isn't on Windows");
                continue;
            }
            assert!(shown.contains(&entry.text(start)), "{shown}");
            assert!(shown.contains("Then:"));
        }
        assert!(entry.show(Start::Off).contains("a Huragok running keeps running"));
        assert!(!root.join("home").exists() && !root.join("roaming").exists(), "nothing written");
        let _ = std::fs::remove_dir_all(&root);
    }
}
