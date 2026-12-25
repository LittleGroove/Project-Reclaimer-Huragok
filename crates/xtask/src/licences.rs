//! `cargo xtask notice`'s second half: the licence texts of the crates by other people that Huragok's program is
//! compiled from, which the program carries (`lore::licences`, printed by `huragok licences`; approved 3
//! December 2026). MIT, Apache and BSD ask for their texts and copyright notices to go with the program, and a
//! release is a bare program with nothing beside it.
//!
//! Made from the crates NOTICE lists ([`crate::notice::crates`]), at each version Cargo.lock holds, and their own
//! sources as cargo keeps them (`cargo metadata` says where; nothing is fetched that a build of the three systems
//! wouldn't fetch). For each crate:
//!
//! - **The licence files at its root**: each file whose name starts with `LICENSE`, `LICENCE`, `COPYING`,
//!   `UNLICENSE`, `NOTICE` (Apache's notices, which must go with the program too), `COPYRIGHT` or `AUTHORS`, in any
//!   case, and its Cargo.toml's `license-file`; and the few kept elsewhere for what a crate carries besides code
//!   ([`ELSEWHERE`]: egui's fonts).
//! - **A crate that ships none** (egui's, objc2's, twilight's and a few more: their repositories have them, their
//!   packages don't) gets the standard text of each licence it declares ([`STANDARD`], from `licences/`, each taken
//!   as it is from the crates that ship it; of a choice, `A OR B`, those there's a text for: [`standing_in`]), with a
//!   note naming its authors as its Cargo.toml does and where its source is. A part of its licence with no standard
//!   text for any choice stops the run, so a new licence is looked at.
//!
//! Each text is read as UTF-8 (else Latin-1), its line ends made `\n`, the spaces at its lines' ends and its blank
//! lines at either end taken off, and kept once ([`make`]): 398 crates' files are about 250 texts. The program carries
//! them compressed with zstd ([`compress`]) in `crates/lore/licences.zst`, committed: a build reads that file and
//! nothing else. `cargo xtask notice` writes it when its texts change; `--check` fails while it isn't what this makes
//! ([`compare`]), a release's step (docs/releasing.md).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use lore::licences::{Crate, File, Licences};

use crate::notice;

/// The standard text of each licence a crate that ships no licence file may declare, by its SPDX id: each as the
/// crates that ship it have it (Apache-2.0 and MIT the texts most crates here ship word for word, BSL-1.0 error-code's,
/// ISC the licence's own words without a copyright line).
pub const STANDARD: [(&str, &str); 4] = [
    ("Apache-2.0", include_str!("../licences/Apache-2.0.txt")),
    ("BSL-1.0", include_str!("../licences/BSL-1.0.txt")),
    ("ISC", include_str!("../licences/ISC.txt")),
    ("MIT", include_str!("../licences/MIT.txt")),
];

/// The licence files a crate keeps away from its root, for what it carries besides code, and the licences they're the
/// texts of. epaint_default_fonts: the fonts egui builds into the window (Hack's licence with Bitstream Vera's, the
/// Ubuntu Font Licence, the emoji icon font's MIT licence and the note on egui's few icons taken from it, and the OFL
/// its Cargo.toml names for Noto Emoji). A file named here that isn't there stops the run.
pub const ELSEWHERE: [(&str, &[&str], &[&str]); 1] = [(
    "epaint_default_fonts",
    &["fonts/Hack-Regular.txt", "fonts/OFL.txt", "fonts/UFL.txt", "fonts/egui-icons.txt", "fonts/emoji-icon-font-mit-license.txt"],
    &["OFL-1.1", "Ubuntu-font-1.0"],
)];

/// How a licence file's name starts, in any case.
const STARTS: [&str; 6] = ["licen", "copying", "unlicense", "notice", "copyright", "authors"];

/// How hard the texts are squeezed (zstd's level): its strongest short of the ultra ones (22 saved 0.2 KB of 29.5).
const LEVEL: i32 = 19;

/// A crate the program is compiled from, at one version, and where cargo keeps its source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// Its name on crates.io.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The licence its authors declare, as NOTICE writes it.
    pub licence: String,
    /// Its source's folder (its Cargo.toml's).
    pub folder: PathBuf,
    /// Its Cargo.toml's `license-file`, from its folder.
    pub licence_file: Option<String>,
    /// Its Cargo.toml's `authors`.
    pub authors: Vec<String>,
    /// Its Cargo.toml's `repository`.
    pub repository: String,
}

/// A text as it's kept: line ends `\n`, no spaces at the lines' ends, no blank lines at either end, no byte order mark.
pub fn normalise(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let first = lines.iter().position(|line| !line.is_empty()).unwrap_or(lines.len());
    let last = lines.iter().rposition(|line| !line.is_empty()).map_or(first, |at| at + 1);
    lines[first..last].join("\n")
}

/// A file's bytes as text: UTF-8, or else Latin-1 (each byte its character), never a replacement character.
pub fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// The licences an SPDX expression names, each once in order (`X WITH Y` as one; the old `MIT/Apache-2.0` read as
/// `OR`).
pub fn ids(expression: &str) -> Vec<String> {
    let spaced = expression.replace(['(', ')'], " ").replace('/', " OR ");
    let mut ids: Vec<String> = Vec::new();
    let mut words = spaced.split_whitespace();
    while let Some(word) = words.next() {
        match word {
            "OR" | "AND" => {}
            "WITH" => {
                if let (Some(last), Some(exception)) = (ids.last_mut(), words.next()) {
                    *last = format!("{last} WITH {exception}");
                }
            }
            id => ids.push(id.to_owned()),
        }
    }
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids
}

/// An expression's parts joined by `word` (`AND`, `OR`) outside brackets, each without the brackets around it whole.
fn split_outside(expression: &str, word: &str) -> Vec<String> {
    let spaced = expression.replace('(', " ( ").replace(')', " ) ").replace('/', " OR ");
    let mut parts = vec![Vec::new()];
    let mut depth = 0usize;
    for token in spaced.split_whitespace() {
        match token {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && token == word {
            parts.push(Vec::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(token);
        }
    }
    // Whether the first bracket closes at the last token
    let whole = |part: &[&str]| {
        let mut depth = 0usize;
        part.len() >= 2
            && part[0] == "("
            && part[part.len() - 1] == ")"
            && part.iter().enumerate().all(|(at, token)| {
                match *token {
                    "(" => depth += 1,
                    ")" => depth = depth.saturating_sub(1),
                    _ => {}
                }
                depth > 0 || at + 1 == part.len()
            })
    };
    let mut found = Vec::new();
    for mut part in parts {
        while whole(&part) {
            part = part[1..part.len() - 1].to_vec();
        }
        if !part.is_empty() {
            found.push(part.join(" "));
        }
    }
    found
}

/// The licences whose standard texts stand in for a crate that ships no licence file: from each part its expression
/// joins with AND, each choice (OR) whose every licence `known` has a text for (the others are the user's choice too,
/// but have none here). `Err` names a part with no such choice.
pub fn standing_in(expression: &str, known: impl Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let mut wanted: Vec<String> = Vec::new();
    for part in split_outside(expression, "AND") {
        let choices: Vec<Vec<String>> = split_outside(&part, "OR").iter().map(|choice| ids(choice)).collect();
        let known: Vec<&Vec<String>> = choices.iter().filter(|ids| !ids.is_empty() && ids.iter().all(|id| known(id))).collect();
        if known.is_empty() {
            return Err(part);
        }
        for id in known.into_iter().flatten() {
            if !wanted.contains(id) {
                wanted.push(id.clone());
            }
        }
    }
    Ok(wanted)
}

/// The standard text of a licence, by its SPDX id.
pub fn standard(id: &str) -> Option<&'static str> {
    STANDARD.iter().find(|(named, _)| *named == id).map(|(_, text)| *text)
}

/// A file of the crate's, read and made a text (`None` when it's empty).
fn read_text(folder: &Path, name: &str) -> Result<Option<String>, String> {
    let path = folder.join(name);
    let bytes = std::fs::read(&path).map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
    let text = normalise(&decode(&bytes));
    Ok(if text.is_empty() { None } else { Some(text) })
}

/// A crate's own licence files, each with its text, by name: those at its root, its `license-file`, then those kept
/// elsewhere ([`ELSEWHERE`]); an empty file left out.
pub fn files(source: &Source) -> Result<Vec<(String, String)>, String> {
    let entries = std::fs::read_dir(&source.folder).map_err(|error| format!("couldn't read {}: {error}", source.folder.display()))?;
    let mut names: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("couldn't read {}: {error}", source.folder.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        if entry.file_type().is_ok_and(|kind| kind.is_file()) && STARTS.iter().any(|start| lower.starts_with(start)) && !lower.ends_with(".rs") {
            names.push(name);
        }
    }
    names.sort_by_key(|name| (name.to_lowercase(), name.clone()));
    if let Some(file) = &source.licence_file {
        let file = file.replace('\\', "/");
        if !names.contains(&file) {
            names.push(file);
        }
    }
    for (_, paths, _) in ELSEWHERE.iter().filter(|(name, _, _)| *name == source.name) {
        for path in *paths {
            if !source.folder.join(path).is_file() {
                return Err(format!("{} {} has no {path}, which xtask's licences.rs names (ELSEWHERE): look at what it ships now", source.name, source.version));
            }
            names.push((*path).to_owned());
        }
    }
    let mut found = Vec::new();
    for name in names {
        if let Some(text) = read_text(&source.folder, &name)? {
            found.push((name, text));
        }
    }
    Ok(found)
}

/// One of a crate's texts as it's found: the file's name (or the licence's id), whether it's a standard text, the text.
type Found = (String, bool, String);

/// A crate's own files and, where it ships no licence file of its own (at its root, or its `license-file`), the
/// standard texts standing in, with the note that says so.
fn crate_texts(source: &Source) -> Result<(Vec<Found>, String), String> {
    let own = files(source)?;
    let elsewhere: Vec<&str> = ELSEWHERE.iter().filter(|(name, _, _)| *name == source.name).flat_map(|(_, paths, _)| paths.iter().copied()).collect();
    let its_own = own.iter().any(|(name, _)| !elsewhere.contains(&name.as_str()));
    let mut texts: Vec<Found> = own.into_iter().map(|(name, text)| (name, false, text)).collect();
    if its_own {
        return Ok((texts, String::new()));
    }
    let covered: Vec<&str> = ELSEWHERE.iter().filter(|(name, _, _)| *name == source.name).flat_map(|(_, _, ids)| ids.iter().copied()).collect();
    let wanted = standing_in(&source.licence, |id| covered.contains(&id) || standard(id).is_some()).map_err(|part| {
        format!(
            "{} {} ships no licence file, and xtask has no standard text for {part}: add licences/<id>.txt (the licence's \
             own words) and its line in licences.rs' STANDARD, after reading what it asks",
            source.name, source.version
        )
    })?;
    let wanted: Vec<String> = wanted.into_iter().filter(|id| !covered.contains(&id.as_str())).collect();
    if wanted.is_empty() && texts.is_empty() {
        return Err(format!("{} {} ships no licence file and declares no licence", source.name, source.version));
    }
    for id in &wanted {
        texts.push((id.clone(), true, normalise(standard(id).unwrap_or_default())));
    }
    let authors: Vec<&str> = source.authors.iter().map(|author| author.split('<').next().unwrap_or(author).trim()).filter(|a| !a.is_empty()).collect();
    let who = if authors.is_empty() { "Its Cargo.toml names no authors.".to_owned() } else { format!("Its authors, as its Cargo.toml names them: {}.", authors.join(", ")) };
    let source_at = if source.repository.trim().is_empty() { String::new() } else { format!(" Its source: {}.", source.repository.trim()) };
    let note = format!("It ships no licence file for {}, so the standard text stands in. {who}{source_at}", wanted.join(" and "));
    Ok((texts, note))
}

/// A version made comparable: its numbers as numbers (`0.9` before `0.10`).
fn version_key(version: &str) -> Vec<(u64, String)> {
    version.split(['.', '-', '+']).map(|part| (part.parse().unwrap_or(u64::MAX), part.to_owned())).collect()
}

/// The texts of every crate, each text once: those most crates share first (then by the first crate, at its first
/// version, to share it), each crate's files in its own order.
pub fn make(sources: &[Source]) -> Result<Licences, String> {
    let mut sources: Vec<&Source> = sources.iter().collect();
    sources.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| version_key(&a.version).cmp(&version_key(&b.version))));
    let mut found: Vec<(Crate, Vec<Found>)> = Vec::new();
    // Each text with who has it: (crate's place, file's place)
    let mut users: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for (at, source) in sources.iter().enumerate() {
        let (texts, note) = crate_texts(source)?;
        for (file, (_, _, text)) in texts.iter().enumerate() {
            users.entry(text.clone()).or_default().push((at, file));
        }
        let krate = Crate { name: source.name.clone(), version: source.version.clone(), licence: source.licence.clone(), files: Vec::new(), note };
        found.push((krate, texts));
    }
    let mut order: Vec<(String, Vec<(usize, usize)>)> = users.into_iter().collect();
    order.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1[0].cmp(&b.1[0])));
    let mut place: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut licences = Licences::default();
    for (text, who) in order {
        for user in who {
            place.insert(user, licences.texts.len());
        }
        licences.texts.push(text);
    }
    for (at, (mut krate, texts)) in found.into_iter().enumerate() {
        for (file, (name, standard, _)) in texts.into_iter().enumerate() {
            krate.files.push(File { name, standard, text: place[&(at, file)] });
        }
        licences.crates.push(krate);
    }
    Ok(licences)
}

/// The texts as the program carries them: their form, compressed.
pub fn compress(licences: &Licences) -> Result<Vec<u8>, String> {
    zstd::bulk::compress(licences.write().as_bytes(), LEVEL).map_err(|error| format!("couldn't compress the licence texts: {error}"))
}

/// What's changed between the texts carried and those made: crates in, out, or with other texts.
fn changes(carried: &Licences, made: &Licences) -> Vec<String> {
    let texts = |licences: &Licences| -> BTreeMap<(String, String), Vec<(String, String)>> {
        licences
            .crates
            .iter()
            .map(|krate| {
                let files = krate.files.iter().map(|file| (file.called(), licences.texts[file.text].clone())).collect();
                ((krate.name.clone(), krate.version.clone()), files)
            })
            .collect()
    };
    let (was, now) = (texts(carried), texts(made));
    let named = |keys: Vec<&(String, String)>| keys.iter().take(12).map(|(name, version)| format!("{name} {version}")).collect::<Vec<_>>().join(", ");
    let mut said = Vec::new();
    let new: Vec<&(String, String)> = now.keys().filter(|key| !was.contains_key(*key)).collect();
    let gone: Vec<&(String, String)> = was.keys().filter(|key| !now.contains_key(*key)).collect();
    let changed: Vec<&(String, String)> = now.iter().filter(|(key, files)| was.get(*key).is_some_and(|old| old != *files)).map(|(key, _)| key).collect();
    if !new.is_empty() {
        said.push(format!("{} not carried yet ({})", new.len(), named(new)));
    }
    if !gone.is_empty() {
        said.push(format!("{} carried but no longer in the program ({})", gone.len(), named(gone)));
    }
    if !changed.is_empty() {
        said.push(format!("{} with other texts now ({})", changed.len(), named(changed)));
    }
    if said.is_empty() {
        said.push("the same crates and texts, written otherwise".to_owned());
    }
    said
}

/// Whether the texts carried (the file's bytes, if it's there) are those made: `Err` says why not.
pub fn compare(carried: Option<&[u8]>, made: &Licences) -> Result<(), String> {
    let file = lore::licences::FILE;
    let carried = carried.ok_or_else(|| format!("{file} isn't there"))?;
    let unpacked = zstd::decode_all(carried).map_err(|error| format!("{file} won't unpack: {error}"))?;
    let form = String::from_utf8(unpacked).map_err(|_| format!("{file} isn't text"))?;
    if form == made.write() {
        return Ok(());
    }
    match Licences::read(&form) {
        Ok(was) => Err(format!("{file} isn't what Cargo.lock and the crates' own files make: {}", changes(&was, made).join("; "))),
        Err(why) => Err(format!("{file} can't be read: {why}")),
    }
}

/// Where cargo keeps each crate's source, with its Cargo.toml's authors, repository and licence file, from `cargo
/// metadata` (with `--locked`, as `cargo tree` is asked), once for each of the three systems: Linux's cargo 1.100.1
/// panics given all three `--filter-platform`s at once (3 December 2026; Windows' 1.100.0 took them).
pub fn sources(root: &Path, cargo: &OsStr, crates: &BTreeSet<notice::Crate>) -> Result<Vec<Source>, String> {
    let mut packages: Vec<serde_json::Value> = Vec::new();
    for target in notice::TARGETS {
        let ran = Command::new(cargo)
            .current_dir(root)
            .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", target])
            .output()
            .map_err(|error| format!("couldn't run cargo metadata: {error}"))?;
        if !ran.status.success() {
            return Err(format!("cargo metadata for {target} failed: {}", String::from_utf8_lossy(&ran.stderr).trim()));
        }
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&ran.stdout).map_err(|error| format!("cargo metadata's answer isn't JSON: {error}"))?;
        let Some(serde_json::Value::Array(more)) = metadata.get_mut("packages").map(serde_json::Value::take) else {
            return Err("cargo metadata's answer has no packages".to_owned());
        };
        packages.extend(more);
    }
    let mut found = Vec::new();
    for krate in crates {
        let package = packages
            .iter()
            .find(|package| package["name"] == krate.name.as_str() && package["version"] == krate.version.as_str())
            .ok_or_else(|| format!("cargo metadata doesn't know {} {}", krate.name, krate.version))?;
        let manifest = package["manifest_path"].as_str().ok_or_else(|| format!("{} {} has no manifest_path", krate.name, krate.version))?;
        let text = |key: &str| package[key].as_str().unwrap_or_default().to_owned();
        found.push(Source {
            name: krate.name.clone(),
            version: krate.version.clone(),
            licence: krate.licence.clone(),
            folder: Path::new(manifest).parent().map(Path::to_path_buf).unwrap_or_default(),
            licence_file: package["license_file"].as_str().map(str::to_owned),
            authors: package["authors"].as_array().map(|all| all.iter().filter_map(|a| a.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
            repository: text("repository"),
        });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::folder;

    /// A crate's source folder with these files, in a test's folder.
    fn source(root: &Path, name: &str, version: &str, licence: &str, files: &[(&str, &str)]) -> Source {
        let folder = root.join(format!("{name}-{version}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(folder.join("README.md"), "Licensed under MIT or Apache-2.0.\n").unwrap();
        for (file, text) in files {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Source { name: name.into(), version: version.into(), licence: licence.into(), folder, ..Source::default() }
    }

    const MIT_ALPHA: &str = "MIT License\r\n\r\nCopyright (c) 2026 Alpha's authors   \r\n\r\nPermission is hereby granted.\r\n\r\n";

    #[test]
    fn a_text_is_kept_as_written_but_for_its_line_ends_and_the_spaces_after_them() {
        assert_eq!(normalise("\u{feff}\n\n  Title  \r\n\tbody\r\rend \n\n"), "  Title\n\tbody\n\nend");
        assert_eq!(normalise(" \n\t\n"), "");
        assert_eq!(decode("Copyright © 2015".as_bytes()), "Copyright © 2015");
        assert_eq!(decode(b"Copyright \xa9 2015"), "Copyright © 2015", "Latin-1 when it isn't UTF-8");
    }

    #[test]
    fn an_expressions_licences_are_named_once_each() {
        assert_eq!(ids("MIT OR Apache-2.0"), ["MIT", "Apache-2.0"]);
        assert_eq!(ids("(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0"), ["MIT", "Apache-2.0", "OFL-1.1", "Ubuntu-font-1.0"]);
        assert_eq!(ids("MIT/Apache-2.0"), ["MIT", "Apache-2.0"]);
        assert_eq!(ids("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT"), ["Apache-2.0 WITH LLVM-exception", "Apache-2.0", "MIT"]);
        assert_eq!(ids("ISC OR ISC"), ["ISC"]);
        assert_eq!(split_outside("((MIT OR Apache-2.0)) AND ISC", "AND"), ["MIT OR Apache-2.0", "ISC"]);
        assert_eq!(split_outside("(MIT) OR (ISC)", "OR"), ["MIT", "ISC"]);
        // A crate that ships none: a standard text for each choice there's one for, in every part joined by AND
        let known = |id: &str| standard(id).is_some();
        assert_eq!(standing_in("Apache-2.0 OR MIT OR Zlib", known), Ok(vec!["Apache-2.0".to_owned(), "MIT".to_owned()]), "Zlib is a choice too: none here");
        let fonts = standing_in("(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0", |id| known(id) || id.starts_with("OFL") || id.starts_with("Ubuntu"));
        assert_eq!(fonts, Ok(["MIT", "Apache-2.0", "OFL-1.1", "Ubuntu-font-1.0"].map(str::to_owned).to_vec()));
        assert_eq!(standing_in("MPL-2.0", known), Err("MPL-2.0".to_owned()));
        assert_eq!(standing_in("MIT AND (Zlib OR MPL-2.0)", known), Err("Zlib OR MPL-2.0".to_owned()), "every part needs a choice with a text");
        for (id, text) in STANDARD {
            assert!(!normalise(text).is_empty() && !text.contains('\r'), "{id}");
            assert_eq!(standard(id), Some(text));
        }
        assert!(standard("Apache-2.0").unwrap().contains("Apache License") && standard("MIT").unwrap().starts_with("Permission is hereby granted"));
    }

    #[test]
    fn a_crates_licence_files_are_those_at_its_root_and_those_named_elsewhere() {
        let root = folder("licence-files");
        let mut alpha = source(&root, "alpha", "1.0.0", "MIT OR Apache-2.0", &[
            ("LICENSE-MIT", MIT_ALPHA),
            ("license-apache", "Apache License\n"),
            ("COPYRIGHT", "Copyright 2026 Alpha's authors.\n"),
            ("NOTICE.md", "Alpha includes Beta.\n"),
            ("UNLICENSE", "This is free and unencumbered software.\n"),
            ("LICENSE-EMPTY", "\n  \n"),
            ("licence.rs", "// code\n"),
            ("docs/LICENSE-OTHER", "not at the root\n"),
            ("misc/terms.txt", "Its own terms.\n"),
        ]);
        std::fs::create_dir_all(alpha.folder.join("LICENSES")).unwrap();
        alpha.licence_file = Some("misc/terms.txt".into());
        let names: Vec<String> = files(&alpha).unwrap().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["COPYRIGHT", "license-apache", "LICENSE-MIT", "NOTICE.md", "UNLICENSE", "misc/terms.txt"], "README, code, a folder, an empty file and a file elsewhere left out");
        let mit = files(&alpha).unwrap().into_iter().find(|(name, _)| name == "LICENSE-MIT").unwrap().1;
        assert_eq!(mit, "MIT License\n\nCopyright (c) 2026 Alpha's authors\n\nPermission is hereby granted.");
        // egui's fonts are named, and one gone stops the run
        let fonts = source(&root, "epaint_default_fonts", "0.38.0", "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0", &[
            ("fonts/Hack-Regular.txt", "Hack's licence\n"),
            ("fonts/OFL.txt", "SIL Open Font License\n"),
            ("fonts/UFL.txt", "UBUNTU FONT LICENCE\n"),
            ("fonts/egui-icons.txt", "A subset of emoji-icon-font\n"),
        ]);
        assert!(files(&fonts).unwrap_err().contains("fonts/emoji-icon-font-mit-license.txt"));
        std::fs::write(fonts.folder.join("fonts/emoji-icon-font-mit-license.txt"), "MIT License, John Slegers\n").unwrap();
        assert_eq!(files(&fonts).unwrap().len(), 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_text_is_kept_once_and_a_crate_with_none_gets_the_standard_texts_with_its_authors() {
        let root = folder("make");
        let apache = standard("Apache-2.0").unwrap();
        let mut sources = vec![
            source(&root, "alpha", "1.0.0", "Apache-2.0 OR MIT", &[("LICENSE-MIT", MIT_ALPHA), ("LICENSE-APACHE", apache)]),
            source(&root, "beta", "0.10.0", "Apache-2.0", &[("LICENSE", &apache.replace('\n', "\r\n"))]),
            source(&root, "beta", "0.9.0", "Apache-2.0", &[("LICENSE", apache)]),
            source(&root, "gamma", "2.0.0", "ISC", &[]),
            source(&root, "epaint_default_fonts", "0.38.0", "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0", &[
                ("fonts/Hack-Regular.txt", "Hack's licence\n"),
                ("fonts/OFL.txt", "SIL Open Font License\n"),
                ("fonts/UFL.txt", "UBUNTU FONT LICENCE\n"),
                ("fonts/egui-icons.txt", "A subset of emoji-icon-font\n"),
                ("fonts/emoji-icon-font-mit-license.txt", "MIT License, John Slegers\n"),
            ]),
        ];
        sources[3].authors = vec!["Gamma's Author <gamma@example.org>".into(), "The Gamma Contributors".into()];
        sources[3].repository = "https://example.org/gamma".into();
        let made = make(&sources).unwrap();
        let named: Vec<String> = made.crates.iter().map(|c| format!("{} {}", c.name, c.version)).collect();
        assert_eq!(named, ["alpha 1.0.0", "beta 0.9.0", "beta 0.10.0", "epaint_default_fonts 0.38.0", "gamma 2.0.0"], "by name, then version as numbers");
        // Apache's text once, for four crates (one written with Windows' line ends, one the standard text), first
        assert_eq!(made.texts[0], normalise(apache));
        assert_eq!(made.texts.iter().filter(|t| t.contains("Apache License")).count(), 1);
        let on_text_0: Vec<String> = made.crates.iter().filter(|c| c.files.iter().any(|f| f.text == 0)).map(|c| c.name.clone()).collect();
        assert_eq!(on_text_0, ["alpha", "beta", "beta", "epaint_default_fonts"]);
        let gamma = &made.crates[4];
        assert_eq!(gamma.files, [File { name: "ISC".into(), standard: true, text: gamma.files[0].text }]);
        assert_eq!(made.texts[gamma.files[0].text], normalise(standard("ISC").unwrap()));
        assert_eq!(gamma.note, "It ships no licence file for ISC, so the standard text stands in. Its authors, as its Cargo.toml names them: Gamma's Author, The Gamma Contributors. Its source: https://example.org/gamma.");
        let fonts = &made.crates[3];
        let files: Vec<String> = fonts.files.iter().map(|f| f.called()).collect();
        assert_eq!(files[5..], ["the standard MIT text", "the standard Apache-2.0 text"], "its fonts' own files, then the standard texts for what they don't cover: {files:?}");
        assert!(fonts.note.starts_with("It ships no licence file for MIT and Apache-2.0, so the standard text stands in. Its Cargo.toml names no authors."), "{}", fonts.note);
        assert!(made.crates[0].note.is_empty());
        // Read back as the program reads it, the same
        assert_eq!(Licences::read(&made.write()).unwrap(), made);
        // A licence with no standard text stops the run
        let odd = vec![source(&root, "delta", "1.0.0", "MPL-2.0", &[])];
        assert!(make(&odd).unwrap_err().contains("no standard text for MPL-2.0"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_check_catches_texts_that_arent_what_the_lock_makes() {
        let root = folder("compare");
        let sources = vec![
            source(&root, "alpha", "1.0.0", "MIT", &[("LICENSE-MIT", MIT_ALPHA)]),
            source(&root, "beta", "0.9.0", "Apache-2.0", &[("LICENSE", standard("Apache-2.0").unwrap())]),
        ];
        let made = make(&sources).unwrap();
        let carried = compress(&made).unwrap();
        assert_eq!(compare(Some(&carried), &made), Ok(()));
        assert!(carried.len() < made.write().len() / 2, "compressed: {} of {}", carried.len(), made.write().len());
        // A crate bumped: the old version carried, the new one not
        let mut bumped = sources.clone();
        bumped[1] = source(&root, "beta", "0.10.0", "Apache-2.0", &[("LICENSE", standard("Apache-2.0").unwrap())]);
        let why = compare(Some(&carried), &make(&bumped).unwrap()).unwrap_err();
        assert!(why.contains("1 not carried yet (beta 0.10.0)") && why.contains("1 carried but no longer in the program (beta 0.9.0)"), "{why}");
        // A crate's text changed
        std::fs::write(sources[0].folder.join("LICENSE-MIT"), "MIT License\n\nCopyright (c) 2027 Alpha's authors\n").unwrap();
        let why = compare(Some(&carried), &make(&sources).unwrap()).unwrap_err();
        assert!(why.contains("1 with other texts now (alpha 1.0.0)"), "{why}");
        // No file, or one that isn't the texts
        assert!(compare(None, &made).unwrap_err().contains("isn't there"));
        assert!(compare(Some(b"not zstd at all"), &made).unwrap_err().contains("won't unpack"));
        let other = zstd::bulk::compress(b"huragok licences 0\n", 3).unwrap();
        assert!(compare(Some(&other), &made).unwrap_err().contains("can't be read"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
