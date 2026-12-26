//! What names this computer and the account Huragok runs as, hidden in every line Huragok keeps or sends (decided
//! 24 December 2026): the startup log, the events, the servers' console lines, the reports, Discord's posts and
//! what's said in game. A placeholder stands in for each, the variable that names it as the system's own shell writes
//! it ([`WINDOWS`], [`UNIX`]), so a line still says where a file is: `%USERPROFILE%\AppData\Local\Huragok` opens in
//! File Explorer as it reads.
//!
//! The identity is read once ([`Identity::here`]): the environment's variables (`USERPROFILE`, `USERNAME`,
//! `USERDOMAIN`, `COMPUTERNAME` on Windows; `HOME`, `USER`, `HOSTNAME` on Linux and macOS), and the system's own answer
//! where one can be missing (the computer's name; `HOSTNAME` is the shell's own and rarely handed on). A test's
//! sandbox sets the variables to made-up names.
//!
//! # Exactly what's replaced
//!
//! - **The profile folder** (`C:\Users\<name>`, `/home/<name>`, `/Users/<name>`), by its path: where a path starts
//!   with it and its last folder ends there (`C:\Users\Zq` in `C:\Users\Zq\AppData`, `C:\Users\Zq.` or
//!   `"C:\Users\Zq"`; never in `C:\Users\Zqx` or `C:\Users\Zq.old`). On Windows any case, either slash, a doubled
//!   backslash (JSON's, and a path printed with `{:?}`), `\\?\` before it (taken with it), its short 8.3 form as
//!   Windows gives it (`C:\Users\ZQTEST~1`), and its long form when `USERPROFILE` names it in the short one. On Linux
//!   and macOS as it's written, case and all.
//! - **The account's name** only as a path's folder after `Users` or `home` (`D:\Users\<name>`, `/mnt/c/Users/<name>`),
//!   in `DOMAIN\<name>` (the account's own domain, or this computer's name) and in `<name>@…`. A plain word is never
//!   taken for it elsewhere: an account called `Owner`, `Admin`, `host` or `server` leaves "the host" and "server 3
//!   started" as they are.
//! - **The computer's name**, a whole word only (`ZQ-PC-77` in `ZQ-PC-77.local`, never in `ZQ-PC-770`), any case.
//!   A name of letters alone could be an ordinary word (`SERVER`, `Gaming`): it's replaced only where it stands for a
//!   computer, `\\NAME`, `@NAME` and `NAME.local` (or `.lan`, `.home`, `.localdomain`, `.internal`, `.home.arpa`), so
//!   a player's "SERVER IS LAGGING" and `server.log` stay. A name with a digit, `-`, `_` or anything else but letters
//!   and spaces in it (Windows' own `DESKTOP-4F2K9QZ`, a Mac's `Jo’s Mac`) is replaced wherever it's a word. A
//!   Mac has three names besides the one a network gives it, each hidden too: its `LocalHostName` (`Jos-Mac`, as
//!   in `Jos-Mac.local`), its `ComputerName` (`Jo’s Mac`) and its `HostName`, when set.
//! - **A Windows account's security identifier** (`S-1-5-21-<computer or domain>-<number>`): the part naming the
//!   computer or domain, `S-1-5-21-…-1001`.
//!
//! Nothing else: a folder that doesn't name the account (a portable folder on `D:\Servers`, a server's own) stays, as
//! do players' names. Secrets are `service::scrub`'s, which hides this identity too.

use std::borrow::Cow;
use std::sync::OnceLock;

/// Which system's forms a path takes, and which placeholders stand in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// `C:\Users\<name>`, any case, either slash; `%USERPROFILE%`.
    Windows,
    /// `/home/<name>`, `/Users/<name>`, as written; `$HOME`.
    Unix,
}

impl System {
    /// The system this program runs on.
    pub const HERE: System = if cfg!(windows) { System::Windows } else { System::Unix };

    /// What stands in on it.
    pub const fn placeholders(self) -> Placeholders {
        match self {
            System::Windows => WINDOWS,
            System::Unix => UNIX,
        }
    }
}

/// What stands in for each part: the variable that names it, as the system's own shell writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placeholders {
    /// The account's profile folder.
    pub profile: &'static str,
    /// The account's name.
    pub user: &'static str,
    /// Its domain, in `DOMAIN\name` (Windows only).
    pub domain: Option<&'static str>,
    /// The computer's name.
    pub computer: &'static str,
}

/// Windows' placeholders, as `cmd` writes its variables.
pub const WINDOWS: Placeholders =
    Placeholders { profile: "%USERPROFILE%", user: "%USERNAME%", domain: Some("%USERDOMAIN%"), computer: "%COMPUTERNAME%" };
/// Linux's and macOS's, as a shell writes them.
pub const UNIX: Placeholders = Placeholders { profile: "$HOME", user: "$USER", domain: None, computer: "$HOSTNAME" };
/// What stands in for the computer's or domain's part of an account's security identifier (its own number after it
/// stays: `S-1-5-21-…-1001`).
pub const SID: &str = "S-1-5-21-…";

/// A match found at a place in a text's characters: where it ends, and what goes in its place.
type Matcher<'m> = &'m dyn Fn(&[char], usize) -> Option<(usize, String)>;

/// The endings that make a plain word a computer's name (`gaming.local`).
const LOCAL_SUFFIXES: [&str; 6] = [".localdomain", ".local", ".lan", ".home.arpa", ".home", ".internal"];
/// The folders an account's own is in, on another drive or system (`D:\Users\<name>`, `/home/<name>`).
const HOMES: [&str; 2] = ["Users", "home"];
/// The start of a security identifier with a computer's or domain's part.
const SID_HEAD: &str = "S-1-5-21-";

/// A profile folder as a path to find: its folders, and whether it starts at the root (`/home/zq`, `\\server\…`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Folder {
    rooted: bool,
    parts: Vec<Vec<char>>,
    /// Its last folder in lower case: a line without it can't hold the path.
    key: String,
    length: usize,
}

impl Folder {
    /// Its path written out again (Windows' backslashes).
    fn text(&self, system: System) -> String {
        let separator = if system == System::Windows { "\\" } else { "/" };
        let parts: Vec<String> = self.parts.iter().map(|part| part.iter().collect()).collect();
        let lead = if !self.rooted { "" } else if system == System::Windows { "\\\\" } else { "/" };
        format!("{lead}{}", parts.join(separator))
    }

    fn parse(path: &str, system: System) -> Option<Folder> {
        let path = path.trim();
        let path = if system == System::Windows {
            path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix("//?/")).unwrap_or(path)
        } else {
            path
        };
        let rooted = path.starts_with(|c: char| separator(c, system));
        let parts: Vec<Vec<char>> =
            path.split(|c: char| separator(c, system)).filter(|part| !part.is_empty()).map(|part| part.chars().collect()).collect();
        // Never the whole drive or the root itself: every path would go
        let enough = match system {
            System::Windows if rooted => parts.len() >= 3, // \\server\share\folder
            System::Windows => parts.len() >= 2 && parts[0].len() == 2 && parts[0][1] == ':',
            System::Unix => rooted && !parts.is_empty(),
        };
        if !enough {
            return None;
        }
        let key = parts.last()?.iter().collect::<String>().to_lowercase();
        let length = parts.iter().map(Vec::len).sum::<usize>() + parts.len();
        Some(Folder { rooted, parts, key, length })
    }
}

/// What names this computer and its account, as read once (see the module's doc for exactly what's replaced).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    system: System,
    profiles: Vec<Folder>,
    user: Option<Vec<char>>,
    domain: Option<Vec<char>>,
    /// The computer's names: the one it was read by first, then any other it has (a Mac has three, [`mac_names`]).
    computers: Vec<Vec<char>>,
}

fn chars_of(value: Option<&str>) -> Option<Vec<char>> {
    value.map(str::trim).filter(|value| !value.is_empty()).map(|value| value.chars().collect())
}

impl Identity {
    /// An identity of these parts, matched by `system`'s forms. Empty or missing parts are left out; so is a profile
    /// folder that is a whole drive or the root.
    pub fn new(system: System, profile: Option<&str>, user: Option<&str>, domain: Option<&str>, computer: Option<&str>) -> Identity {
        let mut identity = Identity { system, profiles: Vec::new(), user: chars_of(user), domain: chars_of(domain), computers: Vec::new() };
        if let Some(profile) = profile {
            identity = identity.also_profile(profile);
        }
        if let Some(computer) = computer {
            identity = identity.also_computer(computer);
        }
        if system == System::Unix {
            identity.domain = None; // no `DOMAIN\name` there
        }
        identity
    }

    /// With another name of the computer's (a Mac's own, [`mac_names`]), hidden as its first name is. One already known
    /// (in any case), or empty, adds nothing.
    pub fn also_computer(mut self, name: &str) -> Identity {
        if let Some(name) = chars_of(Some(name))
            && !self.computers.iter().any(|known| same_at(known, 0, &name, true) && known.len() == name.len())
        {
            self.computers.push(name);
        }
        self
    }

    /// With another form of the profile folder's path (its short 8.3 form on Windows).
    pub fn also_profile(mut self, path: &str) -> Identity {
        if let Some(folder) = Folder::parse(path, self.system)
            && !self.profiles.contains(&folder)
        {
            self.profiles.push(folder);
            self.profiles.sort_by_key(|folder| std::cmp::Reverse(folder.length));
        }
        self
    }

    /// With each other form of each profile folder there is. On Windows its long form (`C:\Users\Zq Tester`), when it
    /// was handed over in its short 8.3 form (GitHub's Windows runner names its `TEMP` so, 25 December 2026, and a path
    /// Huragok shows is its long form), then the short form Windows gives each (`C:\Users\ZQTEST~1`), as the temporary
    /// folder is often named. On Linux and macOS its form with every link resolved, as Huragok names the folders it
    /// shows (macOS's temporary folder is a link, `/var` to `/private/var`: GitHub's macOS builder, 26 December 2026).
    /// With none, as it was.
    pub fn with_every_form(self) -> Identity {
        let other = |identity: Identity, form: fn(&std::path::Path) -> Option<std::path::PathBuf>| {
            let paths: Vec<String> = identity.profiles.iter().map(|folder| folder.text(identity.system)).collect();
            paths.iter().fold(identity, |identity, path| match form(std::path::Path::new(path)) {
                Some(other) => identity.also_profile(&other.to_string_lossy()),
                None => identity,
            })
        };
        #[cfg(windows)]
        {
            other(other(self, crate::windows::long_path), crate::windows::short_path)
        }
        #[cfg(not(windows))]
        {
            other(self, |path| std::fs::canonicalize(path).ok())
        }
    }

    /// This computer's and account's, read once: the environment's variables, and the system's own answer for the
    /// computer's name (and the home folder on Linux and macOS) where they're missing.
    pub fn here() -> &'static Identity {
        static HERE: OnceLock<Identity> = OnceLock::new();
        HERE.get_or_init(Identity::read)
    }

    fn read() -> Identity {
        let var = |name: &str| std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let host = || sysinfo::System::host_name().ok().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty());
        #[cfg(windows)]
        {
            let profile = var("USERPROFILE");
            let user = var("USERNAME").or_else(|| profile.as_deref().and_then(|profile| owner_of_home(profile, System::Windows)));
            let computer = var("COMPUTERNAME").or_else(host);
            Identity::new(System::Windows, profile.as_deref(), user.as_deref(), var("USERDOMAIN").as_deref(), computer.as_deref())
                .with_every_form()
        }
        #[cfg(not(windows))]
        {
            let profile = var("HOME").or_else(|| std::env::home_dir().map(|home| home.to_string_lossy().into_owned()));
            let user = var("USER").or_else(|| var("LOGNAME")).or_else(|| profile.as_deref().and_then(|profile| owner_of_home(profile, System::Unix)));
            // A name with its domain (`box.example.lan`) is known by its first part
            let first = |name: String| name.split('.').next().unwrap_or_default().to_owned();
            let computer = var("HOSTNAME").or_else(host).map(first);
            let identity = Identity::new(System::Unix, profile.as_deref(), user.as_deref(), None, computer.as_deref());
            // And a Mac's other names, which a network's own name for it can stand apart from
            let identity = mac_names().iter().fold(identity, |identity, name| identity.also_computer(name));
            identity.with_every_form()
        }
    }

    /// The account's name, as read.
    pub fn user(&self) -> Option<String> {
        self.user.as_ref().map(|user| user.iter().collect())
    }

    /// The computer's name, as read (the first it was read by).
    pub fn computer(&self) -> Option<String> {
        self.computers.first().map(|computer| computer.iter().collect())
    }

    /// Whether it names nothing at all (nothing is hidden).
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty() && self.user.is_none() && self.computers.is_empty()
    }

    /// `text` with this identity hidden (see the module's doc); borrowed when nothing was.
    pub fn hide<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if text.is_empty() {
            return Cow::Borrowed(text);
        }
        // A line without any part's words can't hold it (the usual case): looked for once, in lower case
        let lower = text.to_lowercase();
        let holds = |part: &[char]| lower.contains(&part.iter().collect::<String>().to_lowercase());
        let has = |part: &Option<Vec<char>>| part.as_ref().is_some_and(|part| holds(part));
        let mut now = Cow::Borrowed(text);
        fn apply(now: &mut Cow<'_, str>, at: Matcher<'_>) {
            if let Some(changed) = replace(now.as_ref(), at) {
                *now = Cow::Owned(changed);
            }
        }
        let marks = self.system.placeholders();
        for folder in self.profiles.iter().filter(|folder| lower.contains(&folder.key)) {
            apply(&mut now, &|chars, at| self.profile_at(chars, at, folder).map(|end| (end, marks.profile.to_owned())));
        }
        if has(&self.user) {
            apply(&mut now, &|chars, at| self.home_folder_at(chars, at));
            apply(&mut now, &|chars, at| self.domain_at(chars, at));
            apply(&mut now, &|chars, at| self.user_at_sign(chars, at));
        }
        // Each of its names, the longest first (one may hold another)
        let mut names: Vec<&Vec<char>> = self.computers.iter().filter(|name| holds(name)).collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        for name in names {
            apply(&mut now, &|chars, at| self.computer_at(chars, at, name));
        }
        if lower.contains("s-1-5-21-") {
            apply(&mut now, &sid_at);
        }
        now
    }

    fn fold(&self) -> bool {
        self.system == System::Windows
    }

    /// The profile folder's path starting at `at`, where it ends: `\\?\` before it taken with it (Windows).
    fn profile_at(&self, chars: &[char], at: usize, folder: &Folder) -> Option<usize> {
        let system = self.system;
        let mut i = at;
        let verbatim = system == System::Windows && {
            let first = separators(chars, i, system);
            let second = if first > 0 && chars.get(i + first) == Some(&'?') { separators(chars, i + first + 1, system) } else { 0 };
            if second > 0 {
                i += first + 1 + second;
                true
            } else {
                false
            }
        };
        if !verbatim && !starts_clear(chars, at) {
            return None;
        }
        if folder.rooted {
            let run = separators(chars, i, system);
            if run == 0 {
                return None;
            }
            match system {
                // A Unix path from its last slash (`file:///home/zq`'s third)
                System::Unix if run > 1 => return None,
                // A Windows one from the run's start (`\\server`), never inside it
                System::Windows if !verbatim && at.checked_sub(1).is_some_and(|before| separator(chars[before], system)) => return None,
                _ => {}
            }
            i += run;
        }
        for (n, part) in folder.parts.iter().enumerate() {
            if n > 0 {
                let run = separators(chars, i, system);
                if run == 0 {
                    return None;
                }
                i += run;
            }
            if !same_at(chars, i, part, self.fold()) {
                return None;
            }
            i += part.len();
        }
        ends_folder(chars, i, system).then_some(i)
    }

    /// `Users\<name>` or `home/<name>` from the separator before it: the name replaced, the rest kept.
    fn home_folder_at(&self, chars: &[char], at: usize) -> Option<(usize, String)> {
        let system = self.system;
        let user = self.user.as_ref()?;
        if !separator(chars[at], system) || at.checked_sub(1).is_some_and(|before| separator(chars[before], system)) {
            return None;
        }
        let mut i = at + separators(chars, at, system);
        let home = HOMES.iter().map(|home| home.chars().collect::<Vec<char>>()).find(|home| same_at(chars, i, home, self.fold()))?;
        i += home.len();
        let run = separators(chars, i, system);
        if run == 0 {
            return None;
        }
        i += run;
        if !same_at(chars, i, user, self.fold()) || !ends_folder(chars, i + user.len(), system) {
            return None;
        }
        let kept: String = chars[at..i].iter().collect();
        Some((i + user.len(), format!("{kept}{}", self.system.placeholders().user)))
    }

    /// `DOMAIN\<name>` (the account's domain, or this computer's name), Windows only.
    fn domain_at(&self, chars: &[char], at: usize) -> Option<(usize, String)> {
        let marks = self.system.placeholders();
        let (user, domain_mark) = (self.user.as_ref()?, marks.domain?);
        if !starts_clear(chars, at) || at.checked_sub(1).is_some_and(|before| separator(chars[before], self.system)) {
            return None;
        }
        for domain in self.domain.iter().chain(&self.computers) {
            if !same_at(chars, at, domain, true) {
                continue;
            }
            let mut i = at + domain.len();
            let slashes = chars[i..].iter().take_while(|c| **c == '\\').count();
            if !(1..=2).contains(&slashes) {
                continue;
            }
            i += slashes;
            if same_at(chars, i, user, true) && !chars.get(i + user.len()).is_some_and(|c| name_char(*c)) {
                return Some((i + user.len(), format!("{domain_mark}{}{}", "\\".repeat(slashes), marks.user)));
            }
        }
        None
    }

    /// `<name>@…`: the name replaced.
    fn user_at_sign(&self, chars: &[char], at: usize) -> Option<(usize, String)> {
        let user = self.user.as_ref()?;
        if !starts_clear(chars, at) || at.checked_sub(1).is_some_and(|before| matches!(chars[before], '\\' | '/')) {
            return None;
        }
        if !same_at(chars, at, user, self.fold()) {
            return None;
        }
        let end = at + user.len();
        (chars.get(end) == Some(&'@') && chars.get(end + 1).is_some_and(|c| c.is_alphanumeric()))
            .then(|| (end, self.system.placeholders().user.to_owned()))
    }

    /// One of the computer's names (`name`) as a whole word: anywhere for a name with a digit, `-`, `_` or anything else
    /// but letters and spaces (a Mac's `Jo’s Mac`); a name of letters (and spaces) alone only as `\\NAME`,
    /// `@NAME` or `NAME.local`.
    fn computer_at(&self, chars: &[char], at: usize, name: &[char]) -> Option<(usize, String)> {
        if !same_at(chars, at, name, true) {
            return None;
        }
        let end = at + name.len();
        let before = at.checked_sub(1).map(|before| chars[before]);
        if chars.get(end).is_some_and(|c| name_char(*c)) || before.is_some_and(|c| name_char(c) || matches!(c, '$' | '%')) {
            return None;
        }
        let distinctive = name.iter().any(|c| !c.is_alphabetic() && *c != ' ');
        let unc = at >= 2 && matches!(chars[at - 1], '\\' | '/') && matches!(chars[at - 2], '\\' | '/');
        let local = || {
            LOCAL_SUFFIXES.iter().any(|suffix| {
                let suffix: Vec<char> = suffix.chars().collect();
                same_at(chars, end, &suffix, true) && ends_word(chars, end + suffix.len())
            })
        };
        (distinctive || unc || before == Some('@') || local()).then(|| (end, self.system.placeholders().computer.to_owned()))
    }
}

/// [`Identity::here`]'s [`Identity::hide`]: `text` as it may be kept or sent.
pub fn hide(text: &str) -> Cow<'_, str> {
    Identity::here().hide(text)
}

/// A Mac's own names for itself, as System Settings › General › Sharing sets them, each of which can stand apart from
/// the name a network gives it (what `hostname` says): its `LocalHostName` (`Jos-Mac`, reached as
/// `Jos-Mac.local`), its `ComputerName` (`Jo’s Mac`, spaces and all) and its `HostName` (often unset), as
/// `scutil --get` gives each, read once with [`Identity::here`]. Empty elsewhere, and for any it won't say.
#[cfg(not(windows))]
fn mac_names() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        let mut names = Vec::new();
        for key in ["LocalHostName", "ComputerName", "HostName"] {
            let Ok(said) = Command::new("/usr/sbin/scutil").args(["--get", key]).stdin(Stdio::null()).stderr(Stdio::null()).output() else { continue };
            let mut name = String::from_utf8_lossy(&said.stdout).trim().to_owned();
            if key == "HostName" {
                name = name.split('.').next().unwrap_or_default().to_owned(); // `box.example.lan`: known by its first part
            }
            if said.status.success() && !name.is_empty() {
                // Its apostrophe as macOS writes it (’) and as typed (')
                let typed = name.replace('\u{2019}', "'");
                if typed != name {
                    names.push(typed);
                }
                names.push(name);
            }
        }
        names
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// A profile folder's account, where it's in `Users` or `home` (`C:\Users\zq`: `zq`).
fn owner_of_home(profile: &str, system: System) -> Option<String> {
    let mut parts = profile.split(|c: char| separator(c, system)).filter(|part| !part.is_empty()).rev();
    let name = parts.next()?;
    let home = parts.next()?;
    HOMES.iter().any(|known| if system == System::Windows { known.eq_ignore_ascii_case(home) } else { *known == home }).then(|| name.to_owned())
}

/// `S-1-5-21-<three numbers>`: [`SID`] in their place.
fn sid_at(chars: &[char], at: usize) -> Option<(usize, String)> {
    let head: Vec<char> = SID_HEAD.chars().collect();
    if !starts_clear(chars, at) || !same_at(chars, at, &head, true) {
        return None;
    }
    let mut i = at + head.len();
    for n in 0..3 {
        let digits = chars[i.min(chars.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        i += digits;
        if n < 2 {
            if chars.get(i) != Some(&'-') {
                return None;
            }
            i += 1;
        }
    }
    (!chars.get(i).is_some_and(|c| c.is_alphanumeric())).then(|| (i, SID.to_owned()))
}

/// Every match from left to right, each replaced; `None` when there was none.
fn replace(text: &str, at: Matcher<'_>) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < chars.len() {
        match at(&chars, i) {
            Some((end, with)) if end > i => {
                out.push_str(&with);
                i = end;
                changed = true;
            }
            _ => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    changed.then_some(out)
}

fn separator(c: char, system: System) -> bool {
    c == '/' || (system == System::Windows && c == '\\')
}

/// How many separators in a row start at `at`: a doubled backslash is one, as JSON and `{:?}` write it.
fn separators(chars: &[char], at: usize, system: System) -> usize {
    chars.get(at..).map_or(0, |rest| rest.iter().take_while(|c| separator(**c, system)).count())
}

/// A character that goes on with a name.
fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// Nothing of a name or a placeholder right before `at`.
fn starts_clear(chars: &[char], at: usize) -> bool {
    at.checked_sub(1).is_none_or(|before| !(name_char(chars[before]) || matches!(chars[before], '.' | '~' | '$' | '%')))
}

/// A folder's name ends at `at`: nothing after it, a separator, or what can't go on with a name (a `.` only when
/// nothing of a name follows it: a sentence's end, not `.old`).
fn ends_folder(chars: &[char], at: usize, system: System) -> bool {
    match chars.get(at) {
        None => true,
        Some(&c) if separator(c, system) => true,
        Some(&c) if name_char(c) || c == '~' => false,
        Some('.') => !chars.get(at + 1).is_some_and(|c| name_char(*c)),
        Some(_) => true,
    }
}

/// A word ends at `at`: nothing of a name after it (a `.` only at a sentence's end).
fn ends_word(chars: &[char], at: usize) -> bool {
    match chars.get(at) {
        None => true,
        Some(&c) if name_char(c) => false,
        Some('.') => !chars.get(at + 1).is_some_and(|c| name_char(*c)),
        Some(_) => true,
    }
}

/// `word` at `at`, in any case when `fold`.
fn same_at(chars: &[char], at: usize, word: &[char], fold: bool) -> bool {
    chars.get(at..at + word.len()).is_some_and(|there| {
        there.iter().zip(word).all(|(a, b)| a == b || (fold && (a.eq_ignore_ascii_case(b) || a.to_lowercase().eq(b.to_lowercase()))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows() -> Identity {
        Identity::new(System::Windows, Some(r"C:\Users\Zq-Tester-41"), Some("Zq-Tester-41"), Some("ZQ-PC-77"), Some("ZQ-PC-77"))
            .also_profile(r"C:\Users\ZQ-TES~1")
    }

    fn unix() -> Identity {
        Identity::new(System::Unix, Some("/home/zq-tester-41"), Some("zq-tester-41"), None, Some("zq-pc-77"))
    }

    fn check(identity: &Identity, pairs: &[(&str, &str)]) {
        for (text, wanted) in pairs {
            let once = identity.hide(text);
            assert_eq!(once, *wanted, "{text}");
            assert_eq!(identity.hide(&once), once, "hidden again, unchanged: {text}");
        }
    }

    #[test]
    fn windows_profile_folder_goes_by_its_path_in_every_form_it_takes() {
        check(&windows(), &[
            (r"C:\Users\Zq-Tester-41\AppData\Local\Huragok\startup.log", r"%USERPROFILE%\AppData\Local\Huragok\startup.log"),
            (r"c:\users\zq-tester-41\AppData", r"%USERPROFILE%\AppData"),
            ("C:/Users/Zq-Tester-41/AppData", "%USERPROFILE%/AppData"),
            (r"opened \\?\C:\Users\Zq-Tester-41\huragok.db", r"opened %USERPROFILE%\huragok.db"),
            (r#"{"folder":"C:\\Users\\Zq-Tester-41\\Servers"}"#, r#"{"folder":"%USERPROFILE%\\Servers"}"#),
            (r"C:\Users\ZQ-TES~1\AppData\Local\Temp\x.txt", r"%USERPROFILE%\AppData\Local\Temp\x.txt"),
            (r"its data is in C:\Users\Zq-Tester-41.", r"its data is in %USERPROFILE%."),
            (r#""C:\Users\Zq-Tester-41" (the folder)"#, r#""%USERPROFILE%" (the folder)"#),
            ("file:///C:/Users/Zq-Tester-41/a.html", "file:///%USERPROFILE%/a.html"),
            (r"C:\Users\Zq-Tester-41", "%USERPROFILE%"),
        ]);
    }

    #[test]
    fn a_folder_that_only_starts_like_the_profile_is_another() {
        check(&windows(), &[
            (r"C:\Users\Zq-Tester-410\x", r"C:\Users\Zq-Tester-410\x"),
            (r"C:\Users\Zq-Tester-41.old\x", r"C:\Users\Zq-Tester-41.old\x"),
            (r"D:\C\Users\Zq-Tester-41x", r"D:\C\Users\Zq-Tester-41x"),
            (r"D:\Servers\Alpha\dedicated.toml", r"D:\Servers\Alpha\dedicated.toml"),
        ]);
    }

    #[test]
    fn the_account_goes_as_a_home_folder_elsewhere_and_in_its_account_forms() {
        check(&windows(), &[
            (r"D:\Users\Zq-Tester-41\Servers", r"D:\Users\%USERNAME%\Servers"),
            ("/mnt/c/Users/zq-tester-41/x", "/mnt/c/Users/%USERNAME%/x"),
            (r"runs as ZQ-PC-77\Zq-Tester-41, not root", r"runs as %USERDOMAIN%\%USERNAME%, not root"),
            (r"zq-pc-77\\zq-tester-41", r"%USERDOMAIN%\\%USERNAME%"),
            ("mail zq-tester-41@example.net", "mail %USERNAME%@example.net"),
            ("Zq-Tester-41@ZQ-PC-77", "%USERNAME%@%COMPUTERNAME%"),
            ("ZQ-PC-77.local", "%COMPUTERNAME%.local"),
        ]);
    }

    #[test]
    fn the_computer_goes_as_a_whole_word() {
        check(&windows(), &[
            ("running on ZQ-PC-77 since noon", "running on %COMPUTERNAME% since noon"),
            ("reach it at zq-pc-77.local.", "reach it at %COMPUTERNAME%.local."),
            (r"\\zq-pc-77\share", r"\\%COMPUTERNAME%\share"),
            ("ZQ-PC-770 and XZQ-PC-77 are others", "ZQ-PC-770 and XZQ-PC-77 are others"),
            ("S-1-5-21-1111111111-2222222222-3333333333-1001", "S-1-5-21-…-1001"),
            ("(S-1-5-21-1-2-3)", "(S-1-5-21-…)"),
            ("S-1-5-32-544 is the administrators", "S-1-5-32-544 is the administrators"),
        ]);
    }

    #[test]
    fn a_plain_word_is_never_taken_for_the_account_or_the_computer() {
        for (user, computer) in [("Owner", "SERVER"), ("Admin", "HOST"), ("host", "Gaming"), ("server", "owner")] {
            let identity = Identity::new(System::Windows, Some(&format!(r"C:\Users\{user}")), Some(user), Some(computer), Some(computer));
            check(&identity, &[
                ("server 3 started", "server 3 started"),
                ("the host stopped Huragok", "the host stopped Huragok"),
                ("[chat] Bob: SERVER IS LAGGING, owner pls", "[chat] Bob: SERVER IS LAGGING, owner pls"),
                ("Admin: kicked Bob (#4) [Alpha]", "Admin: kicked Bob (#4) [Alpha]"),
                ("Gaming night is on", "Gaming night is on"),
                (r"D:\Servers\server\host\Owner\server.log", r"D:\Servers\server\host\Owner\server.log"),
                ("players join at host:46301", "players join at host:46301"),
            ]);
            let p = WINDOWS;
            assert_eq!(identity.hide(&format!(r"C:\Users\{user}\AppData")), format!(r"{}\AppData", p.profile));
            assert_eq!(identity.hide(&format!(r"D:\Users\{user}\x")), format!(r"D:\Users\{}\x", p.user));
            assert_eq!(identity.hide(&format!(r"as {computer}\{user}")), format!(r"as {}\{}", p.domain.unwrap(), p.user));
            assert_eq!(identity.hide(&format!(r"\\{computer}\share")), format!(r"\\{}\share", p.computer));
            assert_eq!(identity.hide(&format!("{computer}.local")), format!("{}.local", p.computer));
            assert_eq!(identity.hide(&format!("{user}@{computer}")), format!("{}@{}", p.user, p.computer));
        }
    }

    #[test]
    fn linux_and_macos_forms_as_written() {
        check(&unix(), &[
            ("/home/zq-tester-41/.local/share/huragok/startup.log", "$HOME/.local/share/huragok/startup.log"),
            ("file:///home/zq-tester-41/x", "file://$HOME/x"),
            ("\"/home/zq-tester-41\"", "\"$HOME\""),
            ("/home/zq-tester-410/x and /srv/home/zq-tester-41x", "/home/zq-tester-410/x and /srv/home/zq-tester-41x"),
            ("/HOME/ZQ-TESTER-41/x", "/HOME/ZQ-TESTER-41/x"),
            ("/mnt/data/home/zq-tester-41/x", "/mnt/data/home/$USER/x"),
            ("/Users/zq-tester-41/Library", "/Users/$USER/Library"),
            ("ssh zq-tester-41@zq-pc-77", "ssh $USER@$HOSTNAME"),
            ("ZQ-PC-77 is up", "$HOSTNAME is up"),
            (r"ZQ-PC-77\zq-tester-41", r"$HOSTNAME\zq-tester-41"),
        ]);
        let mac = Identity::new(System::Unix, Some("/Users/zq"), Some("zq"), None, Some("Zqs-iMac"));
        check(&mac, &[("/Users/zq/Library/Application Support/Huragok", "$HOME/Library/Application Support/Huragok"), ("Zqs-iMac.local", "$HOSTNAME.local")]);
        let root = Identity::new(System::Unix, Some("/root"), Some("root"), None, None);
        check(&root, &[("/root/huragok", "$HOME/huragok"), ("never as root; /rooted", "never as root; /rooted")]);
    }

    /// A Mac has three names besides the one its network gives it (`hostname`, which may be the router's name for it):
    /// its `LocalHostName`, its `ComputerName` (spaces and a typographic apostrophe) and its `HostName`. Each is
    /// hidden, the computer's own placeholder in its place; a name of letters and spaces alone (`Zq Mac`) only where it
    /// stands for a computer, so the words in it stay elsewhere.
    #[test]
    fn a_macs_other_names_go_too() {
        let mac = Identity::new(System::Unix, Some("/Users/zq"), Some("zq"), None, Some("zq-router-name-7"))
            .also_computer("Zqs-Mac")
            .also_computer("Zq\u{2019}s Mac")
            .also_computer("Zq's Mac")
            .also_computer("ZQS-MAC") // the same as one known: nothing added
            .also_computer(" ");
        assert_eq!(mac.computer().as_deref(), Some("zq-router-name-7"), "the first it was read by");
        check(&mac, &[
            ("Zqs-Mac.local answers", "$HOSTNAME.local answers"),
            ("zq-router-name-7 and zqs-mac", "$HOSTNAME and $HOSTNAME"),
            ("Zq\u{2019}s Mac is up", "$HOSTNAME is up"),
            ("shared as Zq's Mac.", "shared as $HOSTNAME."),
            ("Zqs-Mac2 and Zq\u{2019}s Macs are others", "Zqs-Mac2 and Zq\u{2019}s Macs are others"),
        ]);
        let plain = Identity::new(System::Unix, None, None, None, Some("zq-box-1")).also_computer("Zq Mac");
        check(&plain, &[("a Zq Mac game", "a Zq Mac game"), ("Zq Mac.local", "$HOSTNAME.local"), ("@Zq Mac", "@$HOSTNAME")]);
    }

    /// macOS: the Mac's own names, as `scutil` gives them, are hidden in everything kept or sent. Only GitHub's Mac runs
    /// it; elsewhere there are none to read.
    #[cfg(not(windows))]
    #[test]
    fn this_macs_own_names_are_read_and_hidden() {
        let names = mac_names();
        if !cfg!(target_os = "macos") {
            assert!(names.is_empty());
            return;
        }
        assert!(!names.is_empty(), "scutil names this Mac");
        for name in names {
            assert_eq!(hide(&format!("from {name}.local now")), "from $HOSTNAME.local now", "{name}");
        }
    }

    #[test]
    fn a_whole_drive_or_the_root_is_never_a_profile_and_empty_parts_hide_nothing() {
        assert!(Identity::new(System::Unix, Some("/"), None, None, None).is_empty());
        assert!(Identity::new(System::Windows, Some(r"C:\"), Some(" "), Some(""), None).is_empty());
        let none = Identity::new(System::Windows, None, None, None, None);
        assert!(matches!(none.hide(r"C:\Users\Zq-Anyone\x"), Cow::Borrowed(_)));
        assert!(matches!(windows().hide("nothing to hide here"), Cow::Borrowed(_)));
    }

    #[test]
    fn a_profile_with_spaces_and_letters_beyond_ascii_goes_too() {
        let identity = Identity::new(System::Windows, Some(r"C:\Users\José Ñandú"), Some("José Ñandú"), None, Some("DESKTOP-4F2K9QZ"));
        check(&identity, &[
            (r"C:\USERS\JOSÉ ÑANDÚ\Documents", r"%USERPROFILE%\Documents"),
            (r"D:\Users\josé ñandú\x", r"D:\Users\%USERNAME%\x"),
            ("desktop-4f2k9qz", "%COMPUTERNAME%"),
        ]);
    }

    /// The short 8.3 form Windows gives a long folder's name is hidden as the folder is (when its drive makes them), and
    /// the long form when the folder was handed over in its short one.
    #[cfg(windows)]
    #[test]
    fn a_long_profile_folders_short_form_goes_too_and_its_long_form_when_given_the_short() {
        let profile = std::env::temp_dir().join(format!("Zq Long Profile Name {}", std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let identity = Identity::new(System::Windows, Some(&profile.to_string_lossy()), None, None, None).with_every_form();
        let short = crate::windows::short_path(&profile);
        // Its long form as Windows' own `canonicalize` writes it, every name long (the temporary folder's too)
        let long = std::fs::canonicalize(&profile).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
        // Handed over in its short form (GitHub's runner's `TEMP`, 25 December 2026): its long form goes too, as the
        // paths Huragok shows are written
        let from_short = short.as_ref().map(|short| Identity::new(System::Windows, Some(&short.to_string_lossy()), None, None, None).with_every_form());
        let _ = std::fs::remove_dir(&profile);
        let (Some(short), Some(from_short)) = (short, from_short) else {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "skipped: 8.3 names are off on this drive, so there's no short form to hide");
            return;
        };
        assert!(short.to_string_lossy().contains('~'), "{}", short.display());
        assert_eq!(identity.hide(&format!(r"{}\x.txt", profile.display())), r"%USERPROFILE%\x.txt", "as it was given");
        for identity in [&identity, &from_short] {
            assert_eq!(identity.hide(&format!(r"{}\x.txt", short.display())), r"%USERPROFILE%\x.txt");
            assert_eq!(identity.hide(&format!(r"{long}\x.txt")), r"%USERPROFILE%\x.txt");
        }
    }

    /// A profile folder reached through a link (macOS's temporary folder, `/var` to `/private/var`) is hidden in its
    /// form with the link resolved too, as Huragok names the folders it shows (GitHub's macOS builder, 26 December 2026:
    /// the report's data folder kept its home folder's path).
    #[cfg(unix)]
    #[test]
    fn a_profile_folder_reached_through_a_link_goes_in_its_resolved_form_too() {
        let root = std::env::temp_dir().join(format!("huragok-private-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("real").join("zq-home")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let given = root.join("link").join("zq-home");
        let resolved = std::fs::canonicalize(&given).unwrap();
        let identity = Identity::new(System::Unix, Some(&given.to_string_lossy()), None, None, None).with_every_form();
        let _ = std::fs::remove_dir_all(&root);
        assert_ne!(resolved, given, "a link on the way");
        assert_eq!(identity.hide(&format!("{}/Huragok data", given.display())), "$HOME/Huragok data", "as it was given");
        assert_eq!(identity.hide(&format!("{}/Huragok data", resolved.display())), "$HOME/Huragok data", "resolved");
    }

    /// This computer's own identity hides its own profile folder (read from the environment, as the service reads it).
    #[test]
    fn this_computers_own_profile_folder_is_hidden() {
        let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let Some(profile) = std::env::var(variable).ok().filter(|profile| Folder::parse(profile, System::HERE).is_some()) else { return };
        let separator = if cfg!(windows) { '\\' } else { '/' };
        let line = format!("the data folder {}{separator}huragok", profile.trim_end_matches(separator));
        assert_eq!(hide(&line), format!("the data folder {}{separator}huragok", System::HERE.placeholders().profile));
    }

    #[test]
    fn a_profile_folders_owner_is_read_from_its_path() {
        assert_eq!(owner_of_home(r"C:\Users\Zq", System::Windows).as_deref(), Some("Zq"));
        assert_eq!(owner_of_home("/home/zq/", System::Unix).as_deref(), Some("zq"));
        assert_eq!(owner_of_home("/root", System::Unix), None);
    }
}
