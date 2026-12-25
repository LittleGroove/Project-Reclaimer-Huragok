//! The checkers' decisions: what's looked at in, findings out, nothing read or written here. The service looks (a
//! server's folder, its supervision.json, its console's version, the firewall) and hands the book what these find,
//! one source at a time: what a source no longer finds is cleared.

use std::path::{Path, PathBuf};

use surfaces::{Guard, Reader, Verdict, listed};

use crate::catalogue::{READER_NEEDS_UPDATE, READERS_BEHIND, version_key};

/// What a warning is about, so a dismissal holds until it changes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum About {
    /// Nothing in particular: a dismissal holds until the warning clears.
    #[default]
    Nothing,
    /// A file (its dedicated.toml): a dismissal holds until its text changes, Huragok's own writes into it aside.
    File(PathBuf),
    /// A fact (the variables over its file, its version): a dismissal holds until it's another.
    Fact(String),
}

impl About {
    /// As stored in the `warnings` table: `""`, `file:<path>`, `fact:<text>`.
    pub fn stored(&self) -> String {
        match self {
            About::Nothing => String::new(),
            About::File(path) => format!("file:{}", path.display()),
            About::Fact(text) => format!("fact:{text}"),
        }
    }

    /// From its stored form.
    pub fn from_stored(text: &str) -> About {
        if let Some(path) = text.strip_prefix("file:") {
            About::File(PathBuf::from(path))
        } else if let Some(fact) = text.strip_prefix("fact:") {
            About::Fact(fact.to_string())
        } else {
            About::Nothing
        }
    }

    /// Its fingerprint now, as a dismissal keeps it: a file's text without what Huragok writes into it (`text:<hash>`,
    /// see [`without_huragoks_own`]), `gone` for a file that isn't there, a fact's text, `""` for nothing.
    ///
    /// A file's was its time and size (the Python version's): every voice toggle and role block Huragok wrote into a
    /// server's dedicated.toml ended the host's dismissals of the warnings about that file (`no-console`,
    /// `steamcmd-missing`…), though nothing of theirs changed (decided 22 December 2026: dismissals carry
    /// over Huragok's own writes). A dismissal kept as a time and size still holds while the file's are the same
    /// ([`About::holds`]).
    pub fn fingerprint(&self) -> String {
        match self {
            About::Nothing => String::new(),
            About::Fact(text) => text.clone(),
            About::File(path) => match std::fs::read(path) {
                Ok(bytes) => format!("{TEXT}{:016x}", fnv(without_huragoks_own(&String::from_utf8_lossy(&bytes)).as_bytes())),
                Err(_) => "gone".into(),
            },
        }
    }

    /// Whether a dismissal kept with fingerprint `kept` still holds: what it's about is the same. A file's kept as its
    /// time and size (the Python version's, carried over, and this version's before 23 December 2026) holds while
    /// those are the same.
    pub fn holds(&self, kept: &str) -> bool {
        match self {
            About::File(path) if !kept.starts_with(TEXT) && kept != "gone" => std::fs::metadata(path).is_ok_and(|meta| {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_nanos());
                kept == format!("{modified}:{}", meta.len())
            }),
            _ => kept == self.fingerprint(),
        }
    }
}

/// How a file's fingerprint begins (its text's), apart from the time and size kept before.
const TEXT: &str = "text:";

/// The voice keys a toggle writes into a server's own `[[server]]` block (the service's `voice::KEYS`).
pub const VOICE_KEYS: [&str; 4] = ["voice", "voice_global", "voice_team", "voice_proximity"];

/// The line above each `[roles.<name>]` block of Huragok's own (vergil's `rank::ROLE_MARK`; the service's tests hold
/// the two the same by writing a block and fingerprinting the file).
const ROLE_MARK: &str = "# Kept by Huragok: its ranks as this server's roles. Delete this line to keep the block as your own.";

/// A dedicated.toml's text without what Huragok itself writes into it: the voice keys in each `[[server]]` block (the
/// voice toggles) and its own `[roles.<name>]` blocks (D17, known by their mark). Huragok writes the rest of the file
/// back as it read it (`toml_edit`), so what's left is the host's alone. A file that isn't TOML (or a playlist's JSON)
/// is its text as it is.
fn without_huragoks_own(text: &str) -> String {
    use toml_edit::{DocumentMut, Item};
    let body = text.trim_start_matches('\u{feff}');
    let Ok(mut doc) = body.parse::<DocumentMut>() else { return text.to_string() };
    if let Some(servers) = doc.get_mut("server").and_then(Item::as_array_of_tables_mut) {
        for server in servers.iter_mut() {
            for key in VOICE_KEYS {
                server.remove(key);
            }
        }
    }
    if let Some(roles) = doc.get_mut("roles").and_then(Item::as_table_mut) {
        let own: Vec<String> = roles
            .iter()
            .filter(|(_, item)| {
                item.as_table().and_then(|table| table.decor().prefix()).and_then(|prefix| prefix.as_str()).is_some_and(|prefix| prefix.lines().any(|line| line.trim() == ROLE_MARK))
            })
            .map(|(name, _)| name.to_string())
            .collect();
        for name in own {
            roles.remove(&name);
        }
    }
    doc.to_string()
}

/// FNV-1a, 64 bits: a change in a file's text, never a secret's keeping (the same on every system and every build).
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

/// One warning a checker found: its rule, a key when the rule can be raised more than once on a server (which game),
/// the fields its words take, what it's about, and when it lapses by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The rule's id.
    pub rule: &'static str,
    /// Which one, when there can be several (`""`: the rule's only one).
    pub key: String,
    /// What its words take.
    pub fields: Vec<(&'static str, String)>,
    /// What it's about.
    pub about: About,
    /// When it lapses by itself, seconds since 1970 (`None`: when its checker no longer finds it).
    pub until: Option<i64>,
}

impl Finding {
    /// A finding of this rule, with nothing else yet.
    pub fn new(rule: &'static str) -> Finding {
        Finding { rule, key: String::new(), fields: Vec::new(), about: About::Nothing, until: None }
    }

    /// Which one.
    pub fn key(mut self, key: impl Into<String>) -> Finding {
        self.key = key.into();
        self
    }

    /// One field its words take.
    pub fn field(mut self, name: &'static str, value: impl Into<String>) -> Finding {
        self.fields.push((name, value.into()));
        self
    }

    /// What it's about.
    pub fn about(mut self, about: About) -> Finding {
        self.about = about;
        self
    }

    /// When it lapses by itself.
    pub fn until(mut self, until: Option<i64>) -> Finding {
        self.until = until;
        self
    }

    /// Its id on its server: the rule's, then `:` and its key when it has one (`plays-game-skipped:slayer`).
    pub fn id(&self) -> String {
        if self.key.is_empty() { self.rule.to_string() } else { format!("{}:{}", self.rule, self.key) }
    }
}

/// What a server's folder shows, looked at and never changed (the service looks; [`folder`] decides).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Its dedicated.toml.
    pub config: PathBuf,
    /// Its console has a password.
    pub has_console: bool,
    /// The `RECLAIMER_DEDICATED_` variables set where Huragok runs, as `NAME = value`, in order.
    pub overrides: Vec<String>,
    /// The program it needs, when its folder has none; and how to get it, in the host's words.
    pub program_missing: Option<(String, String)>,
    /// Its game folder, as its file names it.
    pub game: String,
    /// Its game folder lacks Halo 3's own files (`halo3/halo3.dll`, `halo3/maps/shared.map`).
    pub game_lacks_halo3: bool,
    /// Its game folder has Reach's files but not its game and map variants.
    pub reach_without_variants: bool,
    /// Its content folder, as its file (or a variable) names it.
    pub content: String,
    /// Neither its content folder nor the folder it'd be in is there (one only not there yet the program makes).
    pub content_missing: bool,
    /// Its ban list, as named.
    pub bans: String,
    /// Its ban list is named outside its folder and isn't there (one in its own folder the program writes).
    pub bans_missing: bool,
    /// Its `[workshop] steamcmd`, when it names a program that isn't there.
    pub steamcmd_missing: Option<String>,
    /// Where its game ports listen: its file's `bind_address`, or the variable over it, as written; empty when neither
    /// names one (the program's own default, `::`: every address).
    pub bind_address: String,
}

/// What a server's folder finds: no console, variables over its file, its program, its game files, its content
/// folder, its ban list, SteamCMD, Reach's variants (the Python version's `serverfolders.py`, `serverenv.py` and
/// `gamefiles.findings`). Every one is about its dedicated.toml, but the variables (about themselves) and the program
/// (about where it should be).
pub fn folder(look: &Look) -> Vec<Finding> {
    let file = || About::File(look.config.clone());
    let mut found = Vec::new();
    if !look.has_console {
        found.push(Finding::new("no-console").about(file()));
    }
    if !look.overrides.is_empty() {
        let said = look.overrides.join("; ");
        found.push(Finding::new("environment").field("overrides", said.clone()).about(About::Fact(said)));
    }
    if let Some((program, how)) = &look.program_missing {
        let folder = look.config.parent().map(|f| f.display().to_string()).unwrap_or_default();
        found.push(
            Finding::new("program-missing")
                .field("program", program.clone())
                .field("how", how.clone())
                .about(About::Fact(format!("{folder}{}{program}", std::path::MAIN_SEPARATOR))),
        );
    }
    if look.game_lacks_halo3 {
        found.push(Finding::new("game-files-missing").field("game", look.game.clone()).field("what", "Halo 3's files").about(file()));
    }
    if look.content_missing {
        found.push(Finding::new("content-folder-missing").field("content", look.content.clone()).about(file()));
    }
    if look.bans_missing {
        found.push(Finding::new("ban-list-missing").field("bans", look.bans.clone()).about(file()));
    }
    if let Some(steamcmd) = &look.steamcmd_missing {
        found.push(Finding::new("steamcmd-missing").field("steamcmd", steamcmd.clone()).about(file()));
    }
    if look.reach_without_variants {
        found.push(Finding::new("reach-variants-missing").field("game", look.game.clone()).about(file()));
    }
    found
}

/// Its game crashing again and again: `crashes` in a row (its supervision.json), from `at_least` on (the
/// Superintendent's `CRASH_LOOP`).
pub fn crash_loop(crashes: u32, at_least: u32) -> Option<Finding> {
    (crashes >= at_least).then(|| Finding::new("crash-loop").field("crashes", crashes.to_string()))
}

/// Huragok's stats relay switched off: every server reports straight to the stats service.
pub fn stats_relay(on: bool) -> Option<Finding> {
    (!on).then(|| Finding::new("stats-relay-off"))
}

/// A server's VPN block, as its `vpn` says (P14; the service reads it guarded, `rcon::known`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VpnBlock {
    /// The block is on.
    pub on: bool,
    /// It refuses everyone but admins and allowed players while no list is loaded (`[vpn] fail_closed`).
    pub fail_closed: bool,
    /// A list is loaded (its `lists` isn't null).
    pub loaded: bool,
    /// The ranges loaded, all lists together.
    pub ranges: u64,
    /// Each list, then the ASN table.
    pub lists: Vec<VpnList>,
}

/// One VPN list (or the ASN table), as the `vpn` reply's `lists` says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VpnList {
    /// As it's named: a web address without its scheme, a file by its name alone.
    pub name: String,
    /// Ranges it gave.
    pub ranges: u64,
    /// Networks (ASNs) it named.
    pub asns: u64,
    /// When it was last fetched, seconds since 1970 (`None`: never).
    pub fetched_at: Option<i64>,
    /// Why it couldn't be fetched, as the server says.
    pub problem: Option<String>,
}

impl VpnList {
    fn size(&self) -> String {
        match (self.ranges, self.asns) {
            (0, 0) => "nothing in it".to_owned(),
            (ranges, 0) => format!("{ranges} ranges"),
            (0, asns) => format!("{asns} networks"),
            (ranges, asns) => format!("{ranges} ranges, {asns} networks"),
        }
    }
}

/// A list fetched longer ago than this is stale (ONI RCON's spec: 7 days).
pub const VPN_STALE: i64 = 7 * 86_400;

/// A server's VPN block (P14): refusing everyone, blocking nobody, a list that couldn't be fetched, a list not fetched
/// for a week. Nothing while the block is off. `file` is its dedicated.toml, as the fixes name it.
pub fn vpn(block: &VpnBlock, now: i64, file: &str) -> Vec<Finding> {
    let mut found = Vec::new();
    if !block.on {
        return found;
    }
    if !block.loaded && block.fail_closed {
        found.push(Finding::new("vpn-refusing-everyone").field("file", file));
        return found;
    }
    if !block.loaded {
        let why = "no VPN list is loaded yet, and until one is it lets every address in";
        found.push(Finding::new("vpn-not-blocking").field("why", why).about(About::Fact(why.to_owned())));
        return found;
    }
    if block.ranges == 0 && block.lists.iter().all(|l| l.asns == 0) {
        let why = "its lists name no network, so every address is let in";
        found.push(Finding::new("vpn-not-blocking").field("why", why).about(About::Fact(why.to_owned())));
    }
    for list in &block.lists {
        let size = list.size();
        if let Some(problem) = &list.problem {
            found.push(
                Finding::new("vpn-list-problem")
                    .key(list.name.clone())
                    .field("list", list.name.clone())
                    .field("problem", problem.clone())
                    .field("size", size.clone())
                    .field("file", file)
                    .about(About::Fact(problem.clone())),
            );
            continue;
        }
        if let Some(at) = list.fetched_at
            && now - at > VPN_STALE
        {
            let days = (now - at) / 86_400;
            found.push(
                Finding::new("vpn-list-stale")
                    .key(list.name.clone())
                    .field("list", list.name.clone())
                    .field("age", format!("{days} days"))
                    .field("size", size)
                    .field("file", file)
                    .about(About::Fact(format!("fetched {at}"))),
            );
        }
    }
    found
}

/// Both team balances on (decided 4 December 2026): the server's own `round_balance` (0.10.12's
/// `[teams]`, as its `status` says) and Huragok's `team_balance` for it, where Huragok's stays out of the way. `server`
/// is its name as `huragok server set` takes it (in quotes when it has a space), `file` its dedicated.toml.
pub fn balance_twice(round_balance: bool, team_balance: bool, server: &str, file: &str) -> Option<Finding> {
    let named = if server.contains(char::is_whitespace) { format!("\"{server}\"") } else { server.to_owned() };
    (round_balance && team_balance).then(|| Finding::new("balance-twice").field("server", named).field("file", file))
}

/// What its `role list` showed (D22): a program without server roles (before 0.10.10) needs updating.
pub fn roles(has: bool) -> Option<Finding> {
    (!has).then(|| Finding::new("roles-missing"))
}

/// The readers verified only up to an older Project Reclaimer than the server runs (D31): one line for them all, about
/// its version (dismissed until the next one). Nothing while its version isn't said, or every reader covers it. The
/// warning checks are one more reader ([`crate::READER`]): on a Reclaimer release day a server gets this one line, not
/// a second saying the warnings were checked up to an older version (decided 2 December 2026).
pub fn readers_behind(guard: &Guard) -> Option<Finding> {
    let version = guard.version()?;
    let behind = guard.behind();
    if behind.is_empty() {
        return None;
    }
    let newest = behind.iter().map(|reader| reader.newest()).max().unwrap_or(version);
    let oldest = behind.iter().map(|reader| reader.newest()).min().unwrap_or(version);
    let up_to = if oldest == newest { newest.to_string() } else { format!("{oldest} to {newest}") };
    // "server.log and status.json readers and warning checks": readers named together, anything else after them
    let readers: Vec<&str> = behind.iter().filter_map(|reader| reader.name.strip_suffix(" reader")).collect();
    let mut named: Vec<String> = Vec::new();
    if !readers.is_empty() {
        named.push(format!("{} {}", listed(&readers), if readers.len() == 1 { "reader" } else { "readers" }));
    }
    named.extend(behind.iter().filter(|reader| !reader.name.ends_with(" reader")).map(|reader| reader.name.to_string()));
    let named: Vec<&str> = named.iter().map(String::as_str).collect();
    // One reader is "it"; the warning checks, or several, are "they"
    let one = behind.len() == 1 && readers.len() == 1;
    Some(
        Finding::new(READERS_BEHIND)
            .field("reader", listed(&named))
            .field("need", if one { "needs" } else { "need" })
            .field("version", version.to_string())
            .field("verified", format!("{} verified up to {up_to}", if one { "it was" } else { "they were" }))
            .field("shows", if one { "it shows" } else { "they show" })
            .about(About::Fact(version.to_string())),
    )
}

/// What one reader met that it doesn't know (D31), its own warning keyed by the reader, about this Huragok and the
/// server's version (so a dismissal holds until either changes). Nothing while it has met nothing.
pub fn reader_unexpected(guard: &Guard, reader: &Reader, huragok: &str) -> Option<Finding> {
    let Verdict::Unverified { unexpected, .. } = guard.verdict(reader.id) else { return None };
    if unexpected.is_empty() {
        return None;
    }
    let met: Vec<String> = unexpected.iter().map(ToString::to_string).collect();
    let version = guard.version().map_or_else(|| "(its version not said yet)".to_string(), |v| v.to_string());
    let fix = if reader.id == "dedicated.toml" {
        "Nothing to change if the server runs with it: a newer Huragok reads it. A key misspelt in its dedicated.toml \
         shows here too, and Project Reclaimer refuses such a file as it next reads it."
    } else {
        "Nothing to change on the server: a newer Huragok reads it."
    };
    Some(
        Finding::new(READER_NEEDS_UPDATE)
            .key(reader.id)
            .field("reader", reader.name)
            .field("version", version.clone())
            .field("what", met.join("; "))
            .field("fix", fix)
            .about(About::Fact(format!("{huragok} {version}"))),
    )
}

/// Whether a kept `reader-needs-update` warning is about another Huragok or another Project Reclaimer than now: as
/// its fact says (`<huragok> <version>`), so a newer Huragok, or a server's new program, clears what the old one met.
/// One raised before the server said its version (a file read as Huragok starts) is about whatever version it says.
pub fn reader_warning_outdated(about: &About, huragok: &str, version: Option<&str>) -> bool {
    let About::Fact(fact) = about else { return true };
    let mut parts = fact.splitn(2, ' ');
    let (said_huragok, said_version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let said_any = said_version.is_empty() || said_version.starts_with('(');
    said_huragok != huragok || version.is_some_and(|version| !said_any && said_version != version)
}

/// What a reload's answer does to `plays-reload-refused`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reload {
    /// Refused: the warning, raised or kept.
    Refused(Finding),
    /// It went through: the warning, cleared.
    Applied,
    /// Nothing to say: refused only because its `[[server]]` block has another name now (or is gone), which Huragok
    /// follows at its next start, so there's nothing in the file to put right (the beta.2 tests, 25 November 2026).
    Nothing,
}

/// The console's `control` event for a reload (`action` `reload` or `reload_applied`; `ok`; `text`), about its
/// dedicated.toml `config`.
pub fn reload(ok: bool, text: &str, config: &Path) -> Reload {
    if ok {
        return Reload::Applied;
    }
    if renamed_away(text) {
        return Reload::Nothing;
    }
    let why = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let why = if why.is_empty() { "no details".to_string() } else { why };
    Reload::Refused(Finding::new("plays-reload-refused").field("why", why).about(About::File(config.to_path_buf())))
}

/// `RECLAIMER_DEDICATED_ONLY: "<name>" names no [[server]]` (the Python version's `RENAMED_AWAY`).
fn renamed_away(text: &str) -> bool {
    let Some(at) = text.find("RECLAIMER_DEDICATED_ONLY: \"") else { return false };
    let rest = &text[at + "RECLAIMER_DEDICATED_ONLY: \"".len()..];
    rest.find('"').is_some_and(|close| rest[close + 1..].starts_with(" names no [[server]]"))
}

/// The firewall, as the system says it, for one program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Firewall {
    /// Windows Firewall: on in this many of its 3 profiles, and this many enabled inbound rules allow the program.
    Windows {
        /// Profiles it's on in.
        profiles_on: usize,
        /// Inbound rules that let the program in.
        rules: usize,
    },
    /// macOS's application firewall: on, and the program permitted.
    Mac {
        /// It's on.
        on: bool,
        /// The program may take incoming connections.
        permitted: bool,
    },
    /// Couldn't tell (no such firewall, or reading it needs an administrator): nothing said.
    Unknown,
}

/// Whether a server whose game ports listen on `bind_address` (its `dedicated.toml`'s, as [`Look::bind_address`] has
/// it) can be reached from this computer only: a loopback address, IPv4's `127.0.0.0/8` or IPv6's `::1` (in brackets
/// too, or IPv4-mapped, `::ffff:127.0.0.1`), or the name `localhost`. Empty is Project Reclaimer's own default, `::`
/// (every address), and anything else (every address, a network card's own, another name) can be reached from outside.
pub fn listens_here_only(bind_address: &str) -> bool {
    let address = bind_address.trim();
    let address = address.strip_prefix('[').and_then(|inside| inside.strip_suffix(']')).unwrap_or(address);
    if address.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match address.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_loopback(),
        Ok(std::net::IpAddr::V6(v6)) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        Err(_) => false,
    }
}

/// A firewall that's on with nothing letting players in to `program`, whose game ports listen on `bind_address`: a
/// rule's worth adding, or the question to answer, before players from other computers can join. Never for a server
/// that listens on this computer only ([`listens_here_only`]): no player from outside can join it whatever the firewall
/// says (found 24 December 2026 on two test servers on `127.0.0.1`, each warned about, and a Discord alert opened).
/// What the system does about a new program listening is said as it is: Windows asks whoever is signed in (Huragok
/// starts there at login, decided 24 December 2026); macOS asks too, but nobody is asked with nobody signed in (at
/// boot, D18). Huragok only counts the rules that allow the program in; one that blocks it isn't looked for.
pub fn firewall(firewall: &Firewall, program: &Path, bind_address: &str) -> Option<Finding> {
    if listens_here_only(bind_address) {
        return None;
    }
    let shown = program.display().to_string();
    let (name, asks, how) = match firewall {
        Firewall::Windows { profiles_on, rules } if *profiles_on > 0 && *rules == 0 => (
            "Windows Firewall",
            "Windows asks whoever is signed in the first time a new program listens, if they're at the screen to answer: \
             until someone answers Allow (or a rule lets it in), players from other computers may not be able to join. \
             After a Cancel, Windows keeps it out without asking again.",
            format!(
                "Let it in, as an administrator: Windows Security, Firewall & network protection, Allow an app through \
                 firewall; or New-NetFirewallRule -DisplayName \"Project Reclaimer\" -Direction Inbound -Action Allow \
                 -Program \"{shown}\" in PowerShell."
            ),
        ),
        Firewall::Mac { on: true, permitted: false } => (
            "The macOS firewall",
            "macOS asks whoever is signed in the first time a new program listens; started at boot with nobody signed in, \
             nobody is asked, so players from other computers may not be able to join.",
            format!(
                "Let it in: sudo /usr/libexec/ApplicationFirewall/socketfilterfw --add \"{shown}\", then --unblockapp \
                 \"{shown}\"."
            ),
        ),
        _ => return None,
    };
    Some(
        Finding::new("firewall-blocked")
            .field("firewall", name)
            .field("program", shown.clone())
            .field("asks", asks)
            .field("how", how)
            .about(About::Fact(shown)),
    )
}

/// A server and the newest release, as the updater knows them (B4), for [`releases`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Releases<'a> {
    /// The release the server runs.
    pub version: &'a str,
    /// The newest release, its time (seconds since 1970) and that time as said (`14:05`, or with its date), and its
    /// page.
    pub newest: Option<(&'a str, i64, &'a str, &'a str)>,
    /// Its own file has `auto_update` on.
    pub auto_update: bool,
    /// It's up.
    pub up: bool,
    /// When it was first seen behind the newest (seconds since 1970).
    pub behind_since: i64,
    /// What it said when its own update failed.
    pub failed: Option<&'a str>,
    /// It updated itself and still runs from the old file: to which version, since when (and that as said), the old
    /// file's name.
    pub old_file: Option<(&'a str, i64, &'a str, &'a str)>,
    /// Its dedicated.toml.
    pub config: &'a Path,
    /// Now.
    pub now: i64,
}

/// A self-updating server still behind is overdue this long after the release (or after it was first seen behind):
/// the program looks at its start and hourly, then a few minutes to download and restart.
pub const OVERDUE: i64 = 70 * 60;
/// Still running from the old program file this long after a self-update: warned.
pub const OLD_FILE_WARN: i64 = 3600;

/// What the updater finds (the Python version's `ProgramUpdates.found`): pinned by its own file, its own update
/// overdue (at once when it said it failed), or still on the old program file after updating itself.
pub fn releases(look: &Releases<'_>) -> Vec<Finding> {
    let mut found = Vec::new();
    if let Some((newest, out, out_said, page)) = look.newest
        && !look.version.is_empty()
        && version_key(look.version) < version_key(newest)
    {
        if !look.auto_update {
            found.push(
                Finding::new("release-pinned")
                    .field("version", look.version)
                    .field("newest", newest)
                    .about(About::File(look.config.to_path_buf())),
            );
        } else if look.up && (look.failed.is_some() || look.now >= out.max(look.behind_since) + OVERDUE) {
            let why = look.failed.map(|said| format!(" (it said: {said})")).unwrap_or_default();
            found.push(
                Finding::new("release-overdue")
                    .field("version", look.version)
                    .field("newest", newest)
                    .field("out", out_said)
                    .field("why", why)
                    .field("page", page),
            );
        }
    }
    if let Some((version, since, since_said, old)) = look.old_file
        && look.up
        && look.now - since >= OLD_FILE_WARN
    {
        found.push(Finding::new("release-old-file").field("version", version).field("since", since_said).field("old", old));
    }
    found
}
