//! The licence texts of the crates by other people that Huragok's program is compiled from, carried inside the
//! program (approved 3 December 2026). MIT, Apache and BSD ask for their texts and copyright notices to go with
//! the program, not only with its source, and a release is a bare program with nothing beside it.
//!
//! `cargo xtask notice` makes them (`crates/xtask/src/licences.rs`): for each crate in NOTICE's list, at each version
//! Cargo.lock holds, the licence files it ships, or for the few that ship none the standard text of each licence it
//! declares; each text once, with the crates it belongs to. It writes them in this module's form ([`Licences::write`]),
//! compressed with zstd, to [`FILE`], which is committed: a build reads that file and nothing else, with no network.
//! `cargo xtask notice --check` fails while the file isn't what Cargo.lock and the crates' own files make (a release's
//! step, docs/releasing.md). `huragok licences` prints them all ([`Licences::all`]) or one crate's ([`Licences::one`]).
//!
//! The form, one line each, fields apart by tabs (none holds a tab or a line break):
//!
//! ```text
//! huragok licences 1
//! crate     <name> <version> <licence> <note>
//! file      <text> <its file's name in the crate>         (as many as it ships)
//! standard  <text> <a licence's id>                       (a standard text, for a crate that ships none)
//! text      <lines>                                       (then that many lines: the text, in its place)
//! ```

use std::collections::BTreeSet;

/// Where the carried texts are kept, from the workspace's root.
pub const FILE: &str = "crates/lore/licences.zst";

/// The texts as the program carries them: [`Licences::write`]'s form, compressed with zstd.
pub static CARRIED: &[u8] = include_bytes!("../licences.zst");

/// The form's first line, with its version.
pub const HEADER: &str = "huragok licences 1";

/// How wide the printed lists and notes are at most (NOTICE's width).
const WIDTH: usize = 118;

/// Every crate's licence texts, each text once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Licences {
    /// Each crate at each version the program is compiled from, by name, then version.
    pub crates: Vec<Crate>,
    /// Each text once, those most crates share first; a crate's [`File`]s point into it.
    pub texts: Vec<String>,
}

/// One crate at one version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Crate {
    /// Its name on crates.io.
    pub name: String,
    /// Its version, as Cargo.lock has it.
    pub version: String,
    /// The licence its authors declare (its Cargo.toml's `license`), as NOTICE writes it.
    pub licence: String,
    /// Its licence files, each with its text.
    pub files: Vec<File>,
    /// For a crate that ships no licence file of its own: who its Cargo.toml names as its authors and where its source
    /// is. Empty for the rest.
    pub note: String,
}

/// One of a crate's licence files, or a standard text standing in for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The file's name in the crate (`LICENSE-MIT`, `fonts/UFL.txt`); for a standard text, the licence's id (`MIT`).
    pub name: String,
    /// A licence's standard text, for a crate that ships no file of its own for it.
    pub standard: bool,
    /// Its text: its place in [`Licences::texts`].
    pub text: usize,
}

impl File {
    /// What the file is, in words: `its LICENSE-MIT`, `the standard MIT text`.
    pub fn called(&self) -> String {
        if self.standard { format!("the standard {} text", self.name) } else { format!("its {}", self.name) }
    }
}

/// The texts the program carries, read.
pub fn carried() -> Result<Licences, String> {
    let bytes = zstd::decode_all(CARRIED).map_err(|error| format!("the licence texts Huragok carries won't unpack: {error}"))?;
    let form = String::from_utf8(bytes).map_err(|_| "the licence texts Huragok carries aren't text".to_owned())?;
    Licences::read(&form)
}

/// A crate's name made comparable: any case, `-` and `_` alike (as crates.io takes them).
fn key(name: &str) -> String {
    name.trim().to_lowercase().replace('_', "-")
}

/// A field as the form keeps it: one line, no tabs.
fn field(text: &str) -> String {
    text.split(['\t', '\n', '\r']).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Words wrapped at [`WIDTH`], each line starting with `indent`, a word never split.
fn wrap(words: &[String], indent: &str) -> String {
    let mut out = String::new();
    let mut line = String::from(indent);
    for word in words {
        if line.len() > indent.len() && line.len() + 1 + word.len() > WIDTH {
            out.push_str(line.trim_end());
            out.push('\n');
            line = String::from(indent);
        }
        if line.len() > indent.len() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if line.len() > indent.len() {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// A sentence or two wrapped at [`WIDTH`].
fn wrap_text(text: &str) -> String {
    wrap(&text.split_whitespace().map(str::to_owned).collect::<Vec<_>>(), "")
}

impl Licences {
    /// The form [`read`](Self::read) reads: what `cargo xtask notice` compresses into [`FILE`].
    pub fn write(&self) -> String {
        let mut out = format!("{HEADER}\n");
        for krate in &self.crates {
            out.push_str(&format!("crate\t{}\t{}\t{}\t{}\n", field(&krate.name), field(&krate.version), field(&krate.licence), field(&krate.note)));
            for file in &krate.files {
                let kind = if file.standard { "standard" } else { "file" };
                out.push_str(&format!("{kind}\t{}\t{}\n", file.text, field(&file.name)));
            }
        }
        for text in &self.texts {
            let lines: Vec<&str> = if text.is_empty() { Vec::new() } else { text.split('\n').collect() };
            out.push_str(&format!("text\t{}\n", lines.len()));
            for line in lines {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    /// The form [`write`](Self::write) writes, read; every file's text must be there.
    pub fn read(form: &str) -> Result<Licences, String> {
        let mut lines = form.split('\n').enumerate();
        match lines.next() {
            Some((_, HEADER)) => {}
            _ => return Err(format!("the licence texts don't start with \"{HEADER}\"")),
        }
        let mut licences = Licences::default();
        while let Some((at, line)) = lines.next() {
            let wrong = || format!("the licence texts' line {} isn't one they hold: {line}", at + 1);
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                [""] if lines.clone().all(|(_, rest)| rest.is_empty()) => break,
                ["crate", name, version, licence, note] if !name.is_empty() && !version.is_empty() => licences.crates.push(Crate {
                    name: (*name).to_owned(),
                    version: (*version).to_owned(),
                    licence: (*licence).to_owned(),
                    files: Vec::new(),
                    note: (*note).to_owned(),
                }),
                [kind @ ("file" | "standard"), text, name] => {
                    let text = text.parse().map_err(|_| wrong())?;
                    let krate = licences.crates.last_mut().ok_or_else(wrong)?;
                    krate.files.push(File { name: (*name).to_owned(), standard: *kind == "standard", text });
                }
                ["text", count] => {
                    let count: usize = count.parse().map_err(|_| wrong())?;
                    let mut text = Vec::with_capacity(count);
                    for _ in 0..count {
                        let (_, line) = lines.next().ok_or_else(|| format!("the licence texts end inside a text (line {})", at + 1))?;
                        text.push(line);
                    }
                    licences.texts.push(text.join("\n"));
                }
                _ => return Err(wrong()),
            }
        }
        for krate in &licences.crates {
            if krate.files.is_empty() {
                return Err(format!("the licence texts hold no text for {} {}", krate.name, krate.version));
            }
            if let Some(file) = krate.files.iter().find(|file| file.text >= licences.texts.len()) {
                return Err(format!("{} {}'s {} has no text", krate.name, krate.version, file.name));
            }
        }
        Ok(licences)
    }

    /// Each crate's name once.
    pub fn names(&self) -> BTreeSet<&str> {
        self.crates.iter().map(|krate| krate.name.as_str()).collect()
    }

    /// The crate of that name at each version it's in (any case, `-` and `_` alike).
    pub fn find(&self, name: &str) -> Vec<&Crate> {
        let wanted = key(name);
        self.crates.iter().filter(|krate| key(&krate.name) == wanted).collect()
    }

    /// Names close to one that isn't here: those holding it, or held by it (8 at most).
    pub fn like(&self, name: &str) -> Vec<&str> {
        let wanted = key(name);
        if wanted.is_empty() {
            return Vec::new();
        }
        self.names().into_iter().filter(|other| key(other).contains(&wanted) || wanted.contains(&key(other))).take(8).collect()
    }

    /// Everything, as `huragok licences` prints it: what the texts are, then each text once under the crates it
    /// belongs to.
    pub fn all(&self) -> String {
        let names = self.names().len();
        let mut out = wrap_text(&format!(
            "Huragok's program is compiled from {names} crates by other people ({} counting each version), for Windows \
             x64, macOS on Apple Silicon and Linux x64. Their licence texts and copyright notices follow, as each crate \
             ships them, each text once under the crates it belongs to; a crate that ships none has the standard text \
             of each licence it declares, marked (standard). `huragok licences <crate>` prints one crate's. NOTICE, \
             beside Huragok's source, lists them by licence.",
            self.crates.len()
        ));
        let rule = "=".repeat(WIDTH);
        for (at, text) in self.texts.iter().enumerate() {
            let mut called = BTreeSet::new();
            let mut users = Vec::new();
            for krate in &self.crates {
                for file in krate.files.iter().filter(|file| file.text == at) {
                    called.insert(if file.standard { format!("the standard {} text", file.name) } else { file.name.clone() });
                    let standard = if file.standard { " (standard)" } else { "" };
                    users.push(format!("{} {}{standard}", krate.name, krate.version));
                }
            }
            let count = users.len();
            let last = users.len().saturating_sub(1);
            for user in &mut users[..last] {
                user.push(',');
            }
            out.push_str(&format!("\n{rule}\n"));
            out.push_str(&wrap_text(&format!(
                "Text {} of {}, for {count} crate{}: {}",
                at + 1,
                self.texts.len(),
                if count == 1 { "" } else { "s" },
                called.into_iter().collect::<Vec<_>>().join(", ")
            )));
            out.push_str(&wrap(&users, "  "));
            out.push_str(&format!("{rule}\n\n{text}\n"));
        }
        out
    }

    /// One crate's texts, at each version it's in, as `huragok licences <crate>` prints them; `None` for a crate the
    /// program isn't compiled from.
    pub fn one(&self, name: &str) -> Option<String> {
        let found = self.find(name);
        if found.is_empty() {
            return None;
        }
        let mut out = String::new();
        for (at, krate) in found.into_iter().enumerate() {
            if at > 0 {
                out.push('\n');
            }
            let choice = if krate.licence.contains(" OR ") { " (where it says OR, the choice is the user's)" } else { "" };
            out.push_str(&wrap_text(&format!("{} {}: {}{choice}.", krate.name, krate.version, krate.licence)));
            if !krate.note.is_empty() {
                out.push_str(&wrap_text(&krate.note));
            }
            for file in &krate.files {
                let text = &self.texts[file.text];
                out.push_str(&format!("\n---- {} (text {} of {}) ----\n{text}\n", file.called(), file.text + 1, self.texts.len()));
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn file(name: &str, text: usize) -> File {
        File { name: name.to_owned(), standard: false, text }
    }

    fn sample() -> Licences {
        let krate = |name: &str, version: &str, licence: &str, files: Vec<File>, note: &str| Crate {
            name: name.to_owned(),
            version: version.to_owned(),
            licence: licence.to_owned(),
            files,
            note: note.to_owned(),
        };
        Licences {
            crates: vec![
                krate("egui", "0.38.0", "Apache-2.0 OR MIT", vec![File { name: "Apache-2.0".into(), standard: true, text: 0 }, File { name: "MIT".into(), standard: true, text: 1 }], "It ships no licence file of its own. Its authors, as its Cargo.toml names them: Emil Ernerfeldt."),
                krate("serde", "1.0.228", "Apache-2.0 OR MIT", vec![file("LICENSE-APACHE", 0), file("LICENSE-MIT", 1)], ""),
                krate("windows-sys", "0.52.0", "Apache-2.0 OR MIT", vec![file("license-apache-2.0", 0), file("license-mit", 2)], ""),
                krate("windows-sys", "0.61.2", "Apache-2.0 OR MIT", vec![file("license-apache-2.0", 0), file("license-mit", 2)], ""),
            ],
            texts: vec![
                "                Apache License\n\tVersion 2.0\n\nTERMS".to_owned(),
                "Permission is hereby granted, free of charge\n\nTHE SOFTWARE IS PROVIDED \"AS IS\"".to_owned(),
                "MIT License\n\nCopyright (c) Microsoft Corporation.\n\n".to_owned() + "x",
            ],
        }
    }

    #[test]
    fn the_form_reads_back_as_it_was_written() {
        let licences = sample();
        let form = licences.write();
        assert!(form.starts_with("huragok licences 1\ncrate\tegui\t0.38.0\tApache-2.0 OR MIT\tIt ships"), "{form}");
        assert!(form.contains("\nstandard\t0\tApache-2.0\nstandard\t1\tMIT\ncrate\tserde\t"), "{form}");
        assert_eq!(Licences::read(&form), Ok(licences.clone()));
        // A field never breaks the form
        let mut odd = licences.clone();
        odd.crates[0].note = "two\tparts\nand a line".into();
        assert_eq!(Licences::read(&odd.write()).unwrap().crates[0].note, "two parts and a line");
    }

    #[test]
    fn a_form_that_isnt_whole_is_refused() {
        let form = sample().write();
        assert!(Licences::read("").is_err());
        assert!(Licences::read(&form.replace("huragok licences 1", "huragok licences 2")).is_err(), "another version of the form");
        let cut = &form[..form.len() - 10];
        assert!(Licences::read(cut).is_err(), "cut inside a text");
        assert!(Licences::read(&form.replace("file\t2\tlicense-mit", "file\t9\tlicense-mit")).is_err(), "a text that isn't there");
        assert!(Licences::read(&form.replace("crate\tserde", "krate\tserde")).is_err());
        let none = "huragok licences 1\ncrate\tlonely\t1.0.0\tMIT\t\n";
        assert!(Licences::read(none).unwrap_err().contains("no text for lonely 1.0.0"));
    }

    #[test]
    fn everything_prints_each_text_once_under_the_crates_it_belongs_to() {
        let all = sample().all();
        assert!(all.starts_with("Huragok's program is compiled from 3 crates by other people (4 counting each version)"), "{all}");
        assert_eq!(all.matches("Apache License").count(), 1, "{all}");
        assert!(all.contains("Text 1 of 3, for 4 crates: LICENSE-APACHE, license-apache-2.0, the standard Apache-2.0 text\n  egui 0.38.0 (standard), serde 1.0.228, windows-sys 0.52.0, windows-sys 0.61.2\n"), "{all}");
        assert!(all.contains("Text 3 of 3, for 2 crates: license-mit\n"), "{all}");
        assert!(all.contains("\n\n                Apache License\n\tVersion 2.0\n"), "a text as it was, its spacing kept: {all}");
        assert!(all.lines().filter(|line| !line.starts_with(' ') && !line.starts_with('\t')).all(|line| line.len() <= WIDTH), "{all}");
    }

    #[test]
    fn one_crate_prints_its_own_texts_at_each_version() {
        let licences = sample();
        let serde = licences.one("serde").unwrap();
        assert!(serde.starts_with("serde 1.0.228: Apache-2.0 OR MIT (where it says OR, the choice is the user's).\n"), "{serde}");
        assert!(serde.contains("\n---- its LICENSE-APACHE (text 1 of 3) ----\n                Apache License\n"), "{serde}");
        assert!(serde.contains("\n---- its LICENSE-MIT (text 2 of 3) ----\nPermission is hereby granted"), "{serde}");
        let egui = licences.one("EGUI").unwrap();
        assert!(egui.contains("It ships no licence file of its own. Its authors") && egui.contains("---- the standard MIT text (text 2 of 3) ----"), "{egui}");
        let windows = licences.one("windows_sys").unwrap();
        assert_eq!(windows.matches("windows-sys 0.").count(), 2, "both versions, - and _ alike: {windows}");
        assert_eq!(licences.one("tokio"), None);
        assert_eq!(licences.like("windows"), ["windows-sys"]);
        assert_eq!(licences.like("serde_json"), ["serde"], "held by the name typed");
        assert!(licences.like("").is_empty());
    }

    /// The crates NOTICE lists as the program's (its list between the marks `cargo xtask notice` writes).
    fn notices_crates() -> BTreeSet<String> {
        let notice = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../NOTICE")).expect("NOTICE is the workspace's own");
        let list = notice.split("---- 8<").nth(1).and_then(|rest| rest.split("---- >8").next()).expect("NOTICE's list between its marks");
        list.lines()
            .filter(|line| line.starts_with("    "))
            .flat_map(|line| line.split(','))
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect()
    }

    /// Cargo.lock's packages: each name with its versions.
    fn locked() -> BTreeMap<String, BTreeSet<String>> {
        let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).expect("Cargo.lock is the workspace's own");
        let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut name = None;
        for line in lock.lines() {
            let value = |line: &str, key: &str| line.strip_prefix(key).map(|rest| rest.trim().trim_matches('"').to_owned());
            if let Some(found) = value(line, "name = ") {
                name = Some(found);
            } else if let (Some(version), Some(name)) = (value(line, "version = "), name.take()) {
                packages.entry(name).or_default().insert(version);
            }
        }
        packages
    }

    #[test]
    fn every_crate_in_the_program_is_carried_with_its_texts_at_the_versions_cargo_lock_holds() {
        let carried = carried().expect("the carried texts read");
        let listed = notices_crates();
        assert!(listed.len() > 300, "NOTICE's list is read: {}", listed.len());
        let names: BTreeSet<String> = carried.names().into_iter().map(str::to_owned).collect();
        let missing: Vec<&String> = listed.difference(&names).collect();
        let extra: Vec<&String> = names.difference(&listed).collect();
        assert!(missing.is_empty() && extra.is_empty(), "the carried texts aren't NOTICE's crates (run `cargo xtask notice`): missing {missing:?}, not in NOTICE {extra:?}");
        let locked = locked();
        for krate in &carried.crates {
            let versions = locked.get(&krate.name).cloned().unwrap_or_default();
            assert!(versions.contains(&krate.version), "{} {} isn't in Cargo.lock ({versions:?}): run `cargo xtask notice`", krate.name, krate.version);
            assert!(!krate.files.is_empty(), "{} has no text", krate.name);
            for file in &krate.files {
                assert!(!carried.texts[file.text].trim().is_empty(), "{} {}'s {} is empty", krate.name, krate.version, file.name);
            }
        }
        for (at, text) in carried.texts.iter().enumerate() {
            assert!(carried.crates.iter().any(|krate| krate.files.iter().any(|file| file.text == at)), "text {} belongs to no crate", at + 1);
            assert_eq!(carried.texts.iter().filter(|other| *other == text).count(), 1, "text {} is there twice", at + 1);
        }
        // The ones a bare program needs most: the MIT and Apache texts of the crates every system builds
        for name in ["serde", "tokio", "egui", "rusqlite", "zstd"] {
            let text = carried.one(name).unwrap_or_else(|| panic!("{name} isn't carried"));
            assert!(text.contains("Permission") || text.contains("Apache License") || text.contains("Redistribution"), "{text}");
        }
    }
}
