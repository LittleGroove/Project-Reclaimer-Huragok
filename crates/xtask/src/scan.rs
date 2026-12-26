//! `cargo xtask scan <path>`: nothing private in what's published or built (decided 2026-12-16 and 2026-12-17: no
//! names, account names, machine names, local paths, home-network addresses or hardware in anything pushed or built).
//!
//! A file or a folder, text and binaries alike: a text file line by line; a binary as the runs of text inside it, in
//! UTF-8 and in UTF-16 (Windows' resources), the way `strings` finds them; a `.zip`, `.tar.gz` or `.tgz` (a release's
//! files) by what's inside. A file's own name is looked at too. `.git` and `target` folders inside a folder are skipped.
//!
//! **The rules here are general and public** ([`RULES`]): drive paths, user folders, home-network and VPN addresses,
//! email addresses, and three words that told of the live hosts in notes. **The words only this workspace knows** (its
//! servers', machines' and folders' names) are in a private list that never leaves it: `private/scan.txt` at the
//! workspace's root ([`PRIVATE_LIST`]), left out of every clean tree (`crate::clean`), or CI's `HURAGOK_SCAN_PRIVATE`
//! ([`PRIVATE_VARIABLE`]) when one is set. Without either, only the public rules apply.
//!
//! **Made-up examples are let through by a short allow list** ([`ALLOWED`]), each with its reason: a hit is allowed
//! when one of its patterns covers the whole of what the rule found.
//!
//! **A hit is said by its file, line and column (a binary's: its byte offset) and the rule's name, never the text it
//! matched**: CI's logs are public, and a private word said there would be published by the scan itself.
//!
//! This file passes its own scan: what its tests plant is spelled with a `§` the tests take out (`planted`).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};

/// The private list, from the workspace's root: one pattern a line. Never in a clean tree.
pub const PRIVATE_LIST: &str = "private/scan.txt";

/// The private list's patterns given another way (a CI secret): the same lines as the file.
pub const PRIVATE_VARIABLE: &str = "HURAGOK_SCAN_PRIVATE";

/// A rule: its name (said with each hit) and what it looks for.
pub struct Public {
    /// Said with each hit.
    pub name: &'static str,
    /// In text: Rust's regex syntax. The first group, when there is one, is the hit; else the whole match.
    pub text: &'static str,
    /// In a binary's runs of text, where a stricter pattern keeps random bytes from passing for a hit (a drive path
    /// in a binary has a folder in it); else `text`.
    pub binary: Option<&'static str>,
    /// What's found is an IPv4 address, a hit only in a home-network or VPN range.
    pub addresses: bool,
}

/// The public rules.
pub const RULES: &[Public] = &[
    // A drive letter, a colon and a backslash (two, as a Rust string has it; or a slash). In text, not the end of a
    // longer word (`https:`); in a program, where strings lie end to end with nothing between ("…was not loadeds:\…"),
    // anywhere, but with a folder in it
    Public {
        name: "a drive path",
        text: r"(?:^|[^A-Za-z0-9_])([A-Za-z]:(?:\\\\|\\|/))(?:[^\s:*?<>|]|$)",
        binary: Some(r#"([A-Za-z]:(?:\\\\|\\|/))[^\\/:*?"<>|\s]{1,64}(?:\\|/)"#),
        addresses: false,
    },
    // WSL's view of a drive: /mnt/<its letter>/
    Public { name: "a drive path", text: r"(?:^|[^A-Za-z0-9_./])(/mnt/[A-Za-z]/)", binary: None, addresses: false },
    // A user's folder: Windows' and the Mac's \Users\<name>, Linux's /home/<name>. The hit is the name.
    Public {
        name: "a user's folder",
        text: r#"(?i)(?:\\\\|\\|/)(?:users|home)(?:\\\\|\\|/)+([^\\/\s"'<>|:*?,;()\[\]{}`]+)"#,
        binary: None,
        addresses: false,
    },
    // Home-network addresses (10/8, 172.16/12, 192.168/16) and the VPN's (100.64/10): checked by number below
    Public {
        name: "a home-network or VPN address",
        text: r"(?:^|[^0-9.])((?:10|100|172|192)\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3})(?:$|[^0-9.]|\.(?:$|[^0-9]))",
        binary: None,
        addresses: true,
    },
    // The same VPN's own IPv6 range (a /48, the pattern's)
    Public { name: "a home-network or VPN address", text: r"(?i)\bfd7a:115c:a1e0:", binary: None, addresses: false },
    // In a program, the domain in lower case, as real ones are there: machine code's bytes spell lookalikes
    Public {
        name: "an email address",
        text: r"(?:^|[^A-Za-z0-9._%+-])([A-Za-z0-9._%+-]{2,}@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,24})\b",
        binary: Some(r"(?:^|[^A-Za-z0-9._%+-])([A-Za-z0-9._%+-]{2,}@[a-z0-9-]{2,}(?:\.[a-z0-9-]+)*\.[a-z]{2,24})\b"),
        addresses: false,
    },
    // Three words that told of the live hosts in notes: each name in two halves, so this file passes its own scan
    Public { name: concat!("the words \"Mac", " mini\""), text: r"(?i)\bmac[\s-]*mini\b", binary: None, addresses: false },
    Public { name: concat!("the word \"fri", "end\""), text: r"(?i)\bfriends?\b", binary: None, addresses: false },
    Public { name: concat!("the word \"Tail", "scale\""), text: r"(?i)\btailscale\b", binary: None, addresses: false },
];

/// An exception to the rules, with its reason.
pub struct Allowed {
    /// Rust's regex syntax: a hit inside one of its matches is let through.
    pub pattern: &'static str,
    /// Why.
    pub why: &'static str,
}

/// The allow list, kept small.
pub const ALLOWED: &[Allowed] = &[
    Allowed {
        pattern: r"(?i)[CD]:(?:\\\\|\\|/)|/mnt/[cd]/",
        why: "made-up examples' drives (C: and D:, the ones a Windows PC most often has; the guide's `D:\\Servers`, the \
              tests' paths), and GitHub's Windows builder's (D:\\a\\). A private path there is under a user's folder, \
              its own rule, or names a folder the private list knows",
    },
    Allowed {
        pattern: r#"(?i)(?:\\\\|\\|/)(?:users|home)(?:\\\\|\\|/)+(?:x|a|b|u|jo|José|host|host name|mac|you|name|zq[^\\/\s"'<>|:*?,;()\[\]{}`]*|%\w+%|\$\w*)(?:[\\/\s"'<>|:*?,;()\[\]{}`]|$)"#,
        why: "made-up user names in the tests and the guide (x, a, b, u, jo, José, host, mac, you, name; any name \
              starting zq, as Zq-Tester-41 and its short form ZQ-TES~1, made to match nothing real so the privacy tests' \
              search finds only them) and placeholders (%USERNAME%, $USER)",
    },
    Allowed {
        pattern: r"(?:^|[^0-9.])192\.168\.1\.20(?:$|[^0-9])",
        why: "the made-up home-network address examples use",
    },
    Allowed {
        pattern: r"[A-Za-z0-9._%+-]+@(?:users\.noreply\.github\.com|(?:[A-Za-z0-9-]+\.)*example\.(?:com|org|net))\b",
        why: "GitHub's no-reply addresses, and the example domains set aside for documentation (RFC 2606): they name nobody",
    },
    Allowed {
        pattern: r"HK(?:CU|LM|CR|CC|U):(?:\\\\|\\|/)|[A-Za-z]:/rustc/[0-9a-f]{40}/",
        why: "what only looks like a drive's path. PowerShell's registry drives (`HKCU:\\Software\\…`), in the script that \
              writes the Settings › Apps entry: a place in the registry, no disk's. And Rust's standard library, which \
              names its own files `/rustc/<the compiler's commit>/library/…`, the same in every program that compiler \
              builds. In a program the strings run together, so `HKCU:\\` read as drive U's path (a release build was \
              refused for it, 2026-12-23), and a word's last letter and colon before Rust's (`player:`) as a drive \
              (GitHub's Windows release build, 26 December 2026)",
    },
    Allowed {
        pattern: r"(?:CRYPTOGAMS|derived from ARMv4 version) by <appro@openssl\.org>",
        why: "ring's assembly, OpenSSL's CRYPTOGAMS, credits its author inside the program, as its licence asks; on the \
              Mac (ARMv8) one file words it \"GHASH for ARMv8, derived from ARMv4 version by <…>\" (the first macOS \
              release build on CI was refused for it, 25 December 2026)",
    },
    Allowed {
        pattern: r"(?i)\bfriends and parties\b",
        why: "Project Reclaimer's own name for its service, in the log lines Huragok reads",
    },
    Allowed {
        pattern: r"(?i)\b(?:bring your friends|bring a friend|invite a friend)\b",
        why: "Vergil's event-rule templates: chat lines players see, and the guide's words for them",
    },
];

/// Where a hit is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the file's own name.
    Name,
    /// In a text file: line and column, from 1 (the column counts characters).
    Line {
        /// The line.
        line: usize,
        /// The column.
        column: usize,
    },
    /// In a binary: the byte it starts at, from 0 (inside an archive: in the file unpacked).
    Offset(usize),
}

/// A hit: where, and which rule. Never the text matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The file, as given or below the folder given (`archive.zip!inside`).
    pub file: String,
    /// Where in it.
    pub place: Place,
    /// The rule's name.
    pub rule: String,
}

impl std::fmt::Display for Hit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.place {
            Place::Name => write!(f, "{} (its name): {}", self.file, self.rule),
            Place::Line { line, column } => write!(f, "{}:{line}:{column}: {}", self.file, self.rule),
            Place::Offset(offset) => write!(f, "{} at byte {offset}: {}", self.file, self.rule),
        }
    }
}

/// What a scan looked at and found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Every hit, by file.
    pub hits: Vec<Hit>,
    /// Text files looked at.
    pub text: usize,
    /// Binaries looked at (an archive's files each count).
    pub binary: usize,
    /// Bytes looked at.
    pub bytes: u64,
}

impl Report {
    /// The files with a hit.
    pub fn files(&self) -> usize {
        self.hits.iter().map(|hit| hit.file.as_str()).collect::<std::collections::BTreeSet<_>>().len()
    }
}

struct Rule {
    name: String,
    text: Regex,
    /// None: text only.
    binary: Option<Regex>,
    address: bool,
}

/// The rules and the allow list, made once.
pub struct Scanner {
    rules: Vec<Rule>,
    allowed: Vec<Regex>,
    /// Every rule's text pattern at once, and the binary patterns with the rule each is: one pass over a piece finds
    /// which rules to look at closely (most pieces, a program's runs above all, match none).
    text_set: RegexSet,
    binary_set: (RegexSet, Vec<usize>),
    /// How many private patterns were given.
    pub private: usize,
}

fn regex(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern).size_limit(1 << 24).build().map_err(|error| format!("{pattern}: {error}"))
}

fn set<'a>(patterns: impl IntoIterator<Item = &'a str>) -> Result<RegexSet, String> {
    RegexSetBuilder::new(patterns).size_limit(1 << 26).dfa_size_limit(1 << 26).build().map_err(|error| error.to_string())
}

impl Scanner {
    /// The public rules and the allow list, and the private list's patterns: one a line, `#` starting a comment line;
    /// matched without regard to case unless the line starts `(?-i)`; in text files and names only when it starts
    /// `text:` (a short word random bytes could spell). `source` names where they came from, for their hits (`the
    /// private list's line 4`).
    pub fn new(private: &str, source: &str) -> Result<Scanner, String> {
        let mut rules = Vec::new();
        for rule in RULES {
            rules.push(Rule {
                name: rule.name.to_string(),
                text: regex(rule.text)?,
                binary: Some(regex(rule.binary.unwrap_or(rule.text))?),
                address: rule.addresses,
            });
        }
        let allowed = ALLOWED.iter().map(|allowed| regex(allowed.pattern)).collect::<Result<_, _>>()?;
        let mut scanner = Scanner { rules, allowed, text_set: set([])?, binary_set: (set([])?, Vec::new()), private: 0 };
        scanner.add(private, source)?;
        Ok(scanner)
    }

    /// More patterns, in the private list's form, said by `source`'s line.
    pub fn add(&mut self, patterns: &str, source: &str) -> Result<(), String> {
        for (number, line) in patterns.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (line, text_only) = match line.strip_prefix("text:") {
                Some(rest) => (rest.trim_start(), true),
                None => (line, false),
            };
            let pattern = if line.starts_with("(?-i)") { line.to_string() } else { format!("(?i){line}") };
            // Its line, never its words: a pattern that doesn't compile is said by number too
            let made = regex(&pattern).map_err(|_| format!("{source}'s line {} isn't a pattern Rust's regex reads", number + 1))?;
            let binary = (!text_only).then(|| made.clone());
            self.rules.push(Rule { name: format!("{source}'s line {}", number + 1), text: made, binary, address: false });
            self.private += 1;
        }
        self.text_set = set(self.rules.iter().map(|rule| rule.text.as_str()))?;
        let binary: Vec<usize> = (0..self.rules.len()).filter(|&index| self.rules[index].binary.is_some()).collect();
        let patterns: Vec<&str> = binary.iter().filter_map(|&index| self.rules[index].binary.as_ref().map(Regex::as_str)).collect();
        self.binary_set = (set(patterns)?, binary);
        Ok(())
    }

    /// The public rules alone.
    pub fn public() -> Scanner {
        Scanner::new("", "").expect("the public rules compile")
    }

    /// The hits in one piece of text with no line breaks: each one's byte offset and rule.
    fn piece(&self, text: &str, binary: bool) -> Vec<(usize, &str)> {
        let mut hits = Vec::new();
        let mut allowed: Option<Vec<(usize, usize)>> = None;
        let matched: Vec<usize> = if binary {
            self.binary_set.0.matches(text).iter().map(|index| self.binary_set.1[index]).collect()
        } else {
            self.text_set.matches(text).iter().collect()
        };
        for rule in matched.into_iter().map(|index| &self.rules[index]) {
            let Some(regex) = (if binary { rule.binary.as_ref() } else { Some(&rule.text) }) else { continue };
            for found in regex.captures_iter(text) {
                let span = found.get(1).or_else(|| found.get(0)).expect("a match");
                if rule.address && !private_address(span.as_str()) {
                    continue;
                }
                let covers = allowed.get_or_insert_with(|| {
                    self.allowed.iter().flat_map(|allowed| allowed.find_iter(text).map(|m| (m.start(), m.end()))).collect()
                });
                if covers.iter().any(|&(start, end)| start <= span.start() && span.end() <= end) {
                    continue;
                }
                hits.push((span.start(), rule.name.as_str()));
            }
        }
        hits.sort();
        hits
    }

    /// The hits in a text, line by line.
    pub fn text(&self, text: &str) -> Vec<(Place, String)> {
        let mut hits = Vec::new();
        for (number, line) in text.lines().enumerate() {
            for (at, rule) in self.piece(line, false) {
                let column = line[..at].chars().count() + 1;
                hits.push((Place::Line { line: number + 1, column }, rule.to_string()));
            }
        }
        hits
    }

    /// The hits in a binary's runs of text.
    pub fn binary(&self, bytes: &[u8]) -> Vec<(Place, String)> {
        let mut hits = Vec::new();
        for (start, run, step) in runs(bytes) {
            for (at, rule) in self.piece(&run, true) {
                hits.push((Place::Offset(start + at * step), rule.to_string()));
            }
        }
        hits.sort_by_key(|(place, _)| match place {
            Place::Offset(offset) => *offset,
            _ => 0,
        });
        hits.dedup();
        hits
    }

    /// The hits in a name (a file's, a path's).
    pub fn name(&self, name: &str) -> Vec<String> {
        self.piece(name, false).into_iter().map(|(_, rule)| rule.to_string()).collect()
    }

    /// Scans a file or a folder. Folders: every file below, `.git` and `target` folders left out.
    pub fn path(&self, path: &Path) -> Result<Report, String> {
        let mut report = Report::default();
        if path.is_dir() {
            let mut files = Vec::new();
            walk(path, path, &mut files)?;
            for (relative, full) in files {
                for rule in self.name(&relative) {
                    report.hits.push(Hit { file: relative.clone(), place: Place::Name, rule });
                }
                let bytes = std::fs::read(&full).map_err(|error| format!("couldn't read {}: {error}", full.display()))?;
                self.file(&relative, &bytes, &mut report)?;
            }
        } else {
            let bytes = std::fs::read(path).map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
            let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
            for rule in self.name(&name) {
                report.hits.push(Hit { file: path.display().to_string(), place: Place::Name, rule });
            }
            self.file(&path.display().to_string(), &bytes, &mut report)?;
        }
        Ok(report)
    }

    /// One file's bytes: an archive by what's inside, else text or a binary.
    pub fn file(&self, name: &str, bytes: &[u8], report: &mut Report) -> Result<(), String> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".zip") && bytes.starts_with(b"PK") {
            return self.zip(name, bytes, report);
        }
        if (lower.ends_with(".tar.gz") || lower.ends_with(".tgz")) && bytes.starts_with(&[0x1f, 0x8b]) {
            return self.tar_gz(name, bytes, report);
        }
        report.bytes += bytes.len() as u64;
        let (found, binary) = if is_binary(bytes) {
            (self.binary(bytes), true)
        } else {
            match std::str::from_utf8(bytes) {
                Ok(text) => (self.text(text), false),
                Err(_) => (self.text(&String::from_utf8_lossy(bytes)), false),
            }
        };
        if binary {
            report.binary += 1;
        } else {
            report.text += 1;
        }
        report.hits.extend(found.into_iter().map(|(place, rule)| Hit { file: name.to_string(), place, rule }));
        Ok(())
    }

    fn zip(&self, name: &str, bytes: &[u8], report: &mut Report) -> Result<(), String> {
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|error| format!("couldn't read {name} as a zip: {error}"))?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|error| format!("couldn't read {name}: {error}"))?;
            let path = entry.name().map_err(|error| format!("couldn't read {name}: {error}"))?.to_string();
            let inner = format!("{name}!{path}");
            for rule in self.name(&path) {
                report.hits.push(Hit { file: inner.clone(), place: Place::Name, rule });
            }
            if entry.is_dir() {
                continue;
            }
            let mut content = Vec::new();
            entry.read_to_end(&mut content).map_err(|error| format!("couldn't unpack {inner}: {error}"))?;
            self.file(&inner, &content, report)?;
        }
        Ok(())
    }

    fn tar_gz(&self, name: &str, bytes: &[u8], report: &mut Report) -> Result<(), String> {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        let entries = archive.entries().map_err(|error| format!("couldn't read {name} as a .tar.gz: {error}"))?;
        for entry in entries {
            let mut entry = entry.map_err(|error| format!("couldn't read {name}: {error}"))?;
            let path = entry.path().map_err(|error| format!("couldn't read {name}: {error}"))?.to_string_lossy().to_string();
            let inner = format!("{name}!{path}");
            for rule in self.name(&path) {
                report.hits.push(Hit { file: inner.clone(), place: Place::Name, rule });
            }
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let mut content = Vec::new();
            entry.read_to_end(&mut content).map_err(|error| format!("couldn't unpack {inner}: {error}"))?;
            self.file(&inner, &content, report)?;
        }
        Ok(())
    }
}

/// The private list: the file named, else `private/scan.txt` under `root` when it's there; and `HURAGOK_SCAN_PRIVATE`
/// when it's set. Its text and what to call it in hits.
pub fn private_list(root: &Path, named: Option<&Path>) -> Result<(String, String), String> {
    let mut text = String::new();
    let mut said = Vec::new();
    let file = named.map(Path::to_path_buf).or_else(|| Some(root.join(PRIVATE_LIST)).filter(|path| path.is_file()));
    if let Some(file) = file {
        text = std::fs::read_to_string(&file).map_err(|error| format!("couldn't read the private list {}: {error}", file.display()))?;
        said.push("the private list");
    }
    if let Some(more) = std::env::var_os(PRIVATE_VARIABLE).filter(|more| !more.is_empty()) {
        if !text.is_empty() {
            // Their lines counted on from the file's, so each hit still names one line
            text.push('\n');
        }
        text.push_str(&more.to_string_lossy());
        said.push(PRIVATE_VARIABLE);
    }
    Ok((text, if said.is_empty() { "the private list".to_string() } else { said.join(" and ") }))
}

/// Is it one of the home-network or VPN ranges: 10/8, 172.16/12, 192.168/16, 100.64/10?
fn private_address(text: &str) -> bool {
    let parts: Vec<u32> = text.split('.').filter_map(|part| part.parse().ok()).collect();
    if parts.len() != 4 || parts.iter().any(|&part| part > 255) {
        return false;
    }
    match (parts[0], parts[1]) {
        (10, _) => true,
        (172, second) => (16..=31).contains(&second),
        (192, 168) => true,
        (100, second) => (64..=127).contains(&second),
        _ => false,
    }
}

/// Git's own test: a NUL in the first 8000 bytes makes a file binary.
fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8000)].contains(&0)
}

/// A binary's runs of text, each with the byte it starts at: UTF-8 (printable ASCII and whole UTF-8 characters) and
/// UTF-16 little-endian (printable ASCII, at either byte), 4 characters or more. With each, how many of the
/// binary's bytes one of the run's makes: 1 in UTF-8 (the run's bytes are the binary's), 2 in UTF-16.
pub fn runs(bytes: &[u8]) -> Vec<(usize, String, usize)> {
    const SHORTEST: usize = 4;
    let printable = |byte: u8| byte == b'\t' || (0x20..0x7f).contains(&byte);
    let mut found = Vec::new();
    // UTF-8
    let (mut start, mut run, mut index) = (0, String::new(), 0);
    let flush = |start: usize, run: &mut String, found: &mut Vec<(usize, String, usize)>| {
        if run.chars().count() >= SHORTEST {
            found.push((start, std::mem::take(run), 1));
        } else {
            run.clear();
        }
    };
    while index < bytes.len() {
        let byte = bytes[index];
        let width = match byte {
            _ if printable(byte) => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 0,
        };
        let whole = width > 0 && index + width <= bytes.len() && std::str::from_utf8(&bytes[index..index + width]).is_ok();
        if whole {
            if run.is_empty() {
                start = index;
            }
            run.push_str(std::str::from_utf8(&bytes[index..index + width]).expect("checked"));
            index += width;
        } else {
            flush(start, &mut run, &mut found);
            index += 1;
        }
    }
    flush(start, &mut run, &mut found);
    // UTF-16 little-endian, at either byte
    for align in 0..2 {
        let (mut start, mut run, mut index) = (align, String::new(), align);
        while index + 1 < bytes.len() {
            let (low, high) = (bytes[index], bytes[index + 1]);
            if high == 0 && printable(low) {
                if run.is_empty() {
                    start = index;
                }
                run.push(low as char);
            } else if run.chars().count() >= SHORTEST {
                found.push((start, std::mem::take(&mut run), 2));
            } else {
                run.clear();
            }
            index += 2;
        }
        if run.chars().count() >= SHORTEST {
            found.push((start, run, 2));
        }
    }
    found
}

/// Every file below `folder`, by its path from `base` with `/` between folders, `.git` and `target` left out.
fn walk(base: &Path, folder: &Path, files: &mut Vec<(String, std::path::PathBuf)>) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .map_err(|error| format!("couldn't list {}: {error}", folder.display()))?
        .collect::<Result<_, _>>()
        .map_err(|error| format!("couldn't list {}: {error}", folder.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
        if kind.is_dir() {
            let name = entry.file_name();
            if name == ".git" || name == "target" {
                continue;
            }
            walk(base, &path, files)?;
        } else if kind.is_file() {
            let relative = path.strip_prefix(base).unwrap_or(&path);
            let relative = relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            files.push((relative, path));
        }
    }
    Ok(())
}

/// The hits counted by rule, for a summary.
pub fn by_rule(hits: &[Hit]) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for hit in hits {
        *counts.entry(hit.rule.as_str()).or_default() += 1;
    }
    counts
}

/// Whether `rule` is one of the public rules (never the private list's, nor a computer's own names).
pub fn is_public(rule: &str) -> bool {
    RULES.iter().any(|public| public.name == rule)
}

/// The bytes around `offset`, 48 before and 96 from it, printable ASCII as it is and the rest escaped: for a public
/// rule's find in a program built on GitHub's builders only, where the program is the public tree's and the machine
/// nobody's, so it can be judged (the first CI run's Windows program held "a drive path" no computer of ours could
/// show, 25 December 2026). Never for the private list's finds, never on a computer of ours.
pub fn around(bytes: &[u8], offset: usize) -> String {
    let start = offset.saturating_sub(48).min(bytes.len());
    let end = offset.saturating_add(96).min(bytes.len());
    bytes[start..end].iter().flat_map(|byte| std::ascii::escape_default(*byte)).map(char::from).collect()
}

/// What a test plants, spelled with a `§` that's taken out: so this file's own text passes the scan it tests.
#[cfg(test)]
pub(crate) fn planted(text: &str) -> String {
    text.replace('§', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> Vec<String> {
        Scanner::public().text(&planted(text)).into_iter().map(|(_, rule)| rule).collect()
    }

    const NONE: [&str; 0] = [];

    #[test]
    fn a_drive_path_off_the_made_up_drives_is_found_in_every_spelling() {
        for path in [r"S§:\Work\thing", r"s§:\work", r#""S§:\\Work\\thing""#, "S§:/Work/thing", r"see (H§:\) here", r"E§:\"] {
            assert_eq!(rules(path), ["a drive path"], "{path}");
        }
        assert_eq!(rules("cd /mnt§/s/Work && make"), ["a drive path"]);
        for fine in [r"D:\Servers", r"C:\x\server.log", "C:/Program Files/x.exe", "https://example.com", "players:\n", "/mnt/c/x"] {
            assert_eq!(rules(fine), NONE, "{fine}");
        }
    }

    #[test]
    fn a_users_folder_is_found_unless_its_name_is_made_up() {
        for path in [r"C:\Us§ers\pat\AppData", "/ho§me/pat/.cargo", "/Us§ers/pat/Library", r"C:\\Us§ers\\pat\\x"] {
            assert_eq!(rules(path), ["a user's folder"], "{path}");
        }
        for fine in [r"C:\Users\x\AppData", "/Users/mac/R&D", r"C:\Users\José\a", "/home/you/huragok", r"C:\Users\%USERNAME%\x", "/Users/<you>/x"] {
            assert_eq!(rules(fine), NONE, "{fine}");
        }
        // A name that merely starts like a made-up one isn't one
        assert_eq!(rules(r"C:\Us§ers\xavier\a"), ["a user's folder"]);
    }

    #[test]
    fn only_home_network_and_vpn_addresses_are_found() {
        for address in ["10§.1.2.3", "at 192§.168.0.7.", "172§.20.0.1:80", "100§.101.102.103", "fd7a§:115c:a1e0::1"] {
            assert_eq!(rules(address), ["a home-network or VPN address"], "{address}");
        }
        for fine in ["203.0.113.7", "172.32.0.1", "100.128.0.1", "10.0.19041", "version 1.10.2.3.4", "192.168.1.20", "127.0.0.1"] {
            assert_eq!(rules(fine), NONE, "{fine}");
        }
    }

    /// What GitHub's builder shows around a public rule's find: the bytes escaped; only the public rules count.
    #[test]
    fn around_a_find_the_bytes_are_shown_escaped_and_only_for_the_public_rules() {
        assert_eq!(around(b"\x00\x01abc:\\x\\def\xff", 2), "\\x00\\x01abc:\\\\x\\\\def\\xff");
        assert_eq!(around(b"abc", 99), "", "past the end: nothing");
        assert_eq!(around(&[b'a'; 300], 150).len(), 144, "48 before and 96 from it");
        assert!(is_public("a drive path") && is_public("an email address"));
        assert!(!is_public("the private list's line 4") && !is_public("this computer's names and folders"));
    }

    #[test]
    fn an_email_is_found_but_githubs_no_reply_form_and_the_example_domains() {
        assert_eq!(rules("write to pat.smith@ex§ample-mail.net"), ["an email address"]);
        assert_eq!(rules("52116607+someone@users.noreply.github.com, gamma@example.org, a@mail.example.com"), NONE);
        assert_eq!(rules("serde@1.0.228 and icon@2§x.png"), ["an email address"], "a file name can look like one");
    }

    #[test]
    fn the_words_are_found_but_where_the_allow_list_covers_them() {
        assert_eq!(rules("runs on a Mac§ mini"), [planted("the words \"Mac§ mini\"")]);
        assert_eq!(rules("the fri§end's install"), [planted("the word \"fri§end\"")]);
        assert_eq!(rules("over Tail§scale"), [planted("the word \"Tail§scale\"")]);
        assert_eq!(rules("a friendly name"), NONE);
        assert_eq!(rules("[host] services: stats x, friends and parties y"), NONE);
        assert_eq!(rules("Invite a friend and we'll get a game going."), NONE);
    }

    #[test]
    fn a_hit_is_said_by_line_and_column_never_by_what_it_matched() {
        let found = Scanner::public().text(&planted("fine\n  é S§:\\Secret\\place\n"));
        assert_eq!(found, [(Place::Line { line: 2, column: 5 }, "a drive path".to_string())]);
        let hit = Hit { file: "docs/x.md".into(), place: found[0].0.clone(), rule: found[0].1.clone() };
        assert_eq!(hit.to_string(), "docs/x.md:2:5: a drive path");
        assert!(!hit.to_string().contains("Secret"));
    }

    #[test]
    fn the_private_list_adds_its_patterns_without_regard_to_case_and_names_them_by_line() {
        let scanner = Scanner::new("# a comment\n\nsecret-box\n(?-i)\\bXY\\b\ntext: \\bQQ\\b\n", "the private list").unwrap();
        assert_eq!(scanner.private, 3);
        let found: Vec<String> = scanner.text("on SECRET-BOX, xy, XY, qq").into_iter().map(|(_, rule)| rule).collect();
        assert_eq!(found, ["the private list's line 3", "the private list's line 4", "the private list's line 5"]);
        // A `text:` pattern isn't looked for in a binary, where random bytes could spell it
        let found: Vec<String> = scanner.binary(b"\x00on secret-box, QQ, XY\x00").into_iter().map(|(_, rule)| rule).collect();
        assert_eq!(found, ["the private list's line 3", "the private list's line 4"]);
        let bad = Scanner::new("fine\n(unclosed", "the private list").err().unwrap();
        assert_eq!(bad, "the private list's line 2 isn't a pattern Rust's regex reads");
    }

    #[test]
    fn a_binary_is_read_as_its_runs_of_text_in_utf8_and_utf16() {
        let mut bytes = vec![0u8, 1, 2, 0xff];
        bytes.extend_from_slice(planted("panicked at S§:\\Work\\crate\\src\\lib.rs").as_bytes());
        bytes.extend_from_slice(&[0, 0, 0x90]);
        let at = bytes.len();
        for unit in planted("/ho§me/pat/x").encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        let found = Scanner::public().binary(&bytes);
        assert_eq!(found, [(Place::Offset(16), "a drive path".to_string()), (Place::Offset(at + 12), "a user's folder".to_string())]);
        // A drive letter with no folder after it is no path in a binary: random bytes look like that. With one, it
        // is, even run on from the string before it
        assert_eq!(Scanner::public().binary(planted("\0\0#Q§:\\ab\0\0").as_bytes()), []);
        assert_eq!(Scanner::public().binary(planted("\0was not loadeds§:\\Work\\x\0").as_bytes()), [(Place::Offset(15), "a drive path".to_string())]);
        assert_eq!(Scanner::public().binary(b"\0accesskitC:\\Program Files\\x\0"), [], "a made-up example's drive, run on too");
        // PowerShell's registry drive, in the script for the Settings › Apps entry, is no disk's path
        assert_eq!(Scanner::public().binary(b"\0bin$k = 'HKCU:\\Software\\Microsoft\\Windows\\Uninstall\\' + $x\0"), []);
        assert_eq!(Scanner::public().binary(planted("\0hkcuQ§:\\Work\\x\0").as_bytes()).len(), 1, "only the registry's own drives");
        // Rust's own library, run on from a word ending in a colon: no drive (GitHub's Windows builder, 26 December 2026)
        let library = b"\0valueplayer:/rustc/0ef1bc386059596dada8fb65b50425aab2ea637a/library/std\\src\\sync\\mpmc\\waker.rs\0";
        assert_eq!(Scanner::public().binary(library), [], "the compiler's own path");
        assert_eq!(Scanner::public().binary(planted("\0playerQ§:/rustc/my-folder/x\0").as_bytes()).len(), 1, "a folder called rustc on a drive still is");
        // Machine code spells email-like words; a real address's domain is in lower case
        assert_eq!(Scanner::public().binary(planted("\0r=I.@ H..t4@8k§gu.Hc.H\0").as_bytes()), []);
        assert_eq!(Scanner::public().binary(planted("\0write to pat@ex§ample-mail.net\0").as_bytes()).len(), 1);
        assert_eq!(Scanner::public().binary(b"\0SHA512 for x86_64, CRYPTOGAMS by <appro@openssl.org>\0"), []);
        assert_eq!(Scanner::public().binary(b"\0GHASH for ARMv8, derived from ARMv4 version by <appro@openssl.org>\0"), [], "the Mac's wording");
        assert_eq!(Scanner::public().binary(planted("\0written by <pat@ex§ample-mail.net>\0").as_bytes()).len(), 1, "anyone else's still found");
    }

    #[test]
    fn a_planted_hit_is_found_in_a_text_file_a_binary_and_an_archive() {
        let dir = std::env::temp_dir().join(format!("huragok-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("docs").join("guide.md"), planted("# Guide\n\nKeep it in D:\\Servers.\nOr Q§:\\Planted\\here.\n")).unwrap();
        let mut program = b"MZ\x00\x00\x00".to_vec();
        program.extend_from_slice(planted("C:\\Us§ers\\planted\\.cargo\\registry\\src\\x.rs\0").as_bytes());
        std::fs::write(dir.join("huragok.exe"), &program).unwrap();
        std::fs::write(dir.join("target").join("skipped.txt"), planted("Q§:\\Planted\\here")).unwrap();
        let tar = crate::archive::tar_gz("huragok", &program, 0o755, 0).unwrap();
        std::fs::write(dir.join("huragok-linux-x64.tar.gz"), tar).unwrap();
        let report = Scanner::public().path(&dir).unwrap();
        let said: Vec<String> = report.hits.iter().map(ToString::to_string).collect();
        assert_eq!(
            said,
            [
                "docs/guide.md:4:4: a drive path",
                "huragok-linux-x64.tar.gz!huragok at byte 14: a user's folder",
                "huragok.exe at byte 14: a user's folder",
            ]
        );
        assert_eq!((report.text, report.binary, report.files()), (1, 2, 3));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_allowed_pattern_compiles_and_says_why() {
        for allowed in ALLOWED {
            assert!(regex(allowed.pattern).is_ok() && allowed.why.len() > 20, "{}", allowed.pattern);
        }
        assert!(ALLOWED.len() <= 8, "the allow list stays small");
    }

    #[test]
    fn this_file_passes_its_own_scan() {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("scan.rs")).unwrap();
        assert_eq!(Scanner::public().text(&text), []);
    }
}
