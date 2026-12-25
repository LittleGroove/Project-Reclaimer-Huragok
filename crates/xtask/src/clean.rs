//! `cargo xtask clean-tree`: the tree that's published, made from this repository's committed files by rules.
//!
//! Decided 2026-12-22: the published repository gets **a fresh tree with no history**, made from this repository by a
//! tool and scanned clean; this repository and its history stay local, and nothing is pushed until it's decided.
//!
//! - **What goes in or stays out is said by [`RULES`]**, in order, the first that matches a file deciding it: never a
//!   list of today's files, so whatever the repository holds later is sorted the same way. A file no rule matches is
//!   refused rather than guessed at: a new kind of file gets a rule (in or out) before a clean tree is made.
//! - **The files are the commit's** (`--from`, `HEAD` unless said), read from git's own objects: never the working
//!   tree's, so what's published is what was committed, byte for byte, with its run bit.
//! - **The tree is scanned** ([`crate::scan`], the private list included) and then built and tested on its own
//!   (`cargo test --workspace --locked` inside it), before anything is committed.
//! - **`--commit` commits it on the local branch `rust`** ([`BRANCH`]) with no history but its own clean commits,
//!   authored and committed by the publisher alone, its message the version and nothing else, its time in UTC (a time
//!   zone says where someone lives). The published repository is shared with the Python version (decided 24 December
//!   2026): its branch `rust` is this source as this makes it, `python` the Python source, `main` the explanation and
//!   documentation alone; so a version below 0.8.0, the Python line's numbers, is refused ([`rust_line`]). It's written
//!   with git's plumbing and a scratch index of its own: no working tree is checked out or touched, the main tree least
//!   of all. Which commit it was made from is kept in a local note (`refs/notes/clean-tree`, never pushed with a
//!   branch). No remote is added and nothing is pushed. (The local branch was `clean-main` before; it's never read.)

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// In or out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Published.
    In,
    /// Kept local.
    Out,
}

/// A rule: a path pattern from the repository's root (`*` and `?` within a folder's name, `**` any folders), which
/// way its files go, and why.
#[derive(Debug)]
pub struct Rule {
    /// The pattern.
    pub pattern: &'static str,
    /// In or out.
    pub way: Way,
    /// Why.
    pub why: &'static str,
}

/// The rules, in order: the first that matches a file decides it.
pub const RULES: &[Rule] = &[
    Rule { pattern: "**/CLAUDE.md", way: Way::Out, why: "AI instruction files stay in the local repository" },
    Rule { pattern: "**/.claude/**", way: Way::Out, why: "AI instruction files stay in the local repository" },
    Rule { pattern: "design/**", way: Way::Out, why: "the private design notes" },
    Rule { pattern: "private/**", way: Way::Out, why: "the scan's private list, and this PC's own test files' places" },
    Rule { pattern: "crates/**", way: Way::In, why: "the code, its tests and their made-up fixtures" },
    Rule { pattern: "Cargo.toml", way: Way::In, why: "the workspace" },
    Rule { pattern: "Cargo.lock", way: Way::In, why: "the workspace's exact crates" },
    Rule { pattern: ".cargo/**", way: Way::In, why: "cargo's aliases (cargo xtask)" },
    Rule { pattern: ".github/**", way: Way::In, why: "CI and the release workflows" },
    Rule { pattern: ".gitignore", way: Way::In, why: "what git ignores" },
    Rule { pattern: "LICENSE", way: Way::In, why: "the licence" },
    Rule { pattern: "NOTICE", way: Way::In, why: "the notices the licences ask for" },
    Rule { pattern: "README.md", way: Way::In, why: "the user docs" },
    Rule { pattern: "docs/main-branch/**", way: Way::Out, why: "the main branch's own README, published as that branch, not in this one" },
    Rule { pattern: "docs/**", way: Way::In, why: "the user docs" },
    Rule { pattern: "deny.toml", way: Way::In, why: "cargo deny's licence rules" },
    Rule { pattern: "tools/release-*.sh", way: Way::In, why: "release.yml's steps" },
    Rule { pattern: "tools/**", way: Way::Out, why: "local tools for this PC's own tests and probes" },
];

/// The local branch the clean commits go on: the published repository's `rust` (decided 24 December 2026).
pub const BRANCH: &str = "rust";

/// This Huragok's versions start here: below it the numbers are the Python version's (v0.7.x), as the updater says
/// (`updates::github::OWN_FROM`).
pub const FROM: [u64; 3] = [0, 8, 0];

/// Whether `version` is the Rust line's, 0.8.0 or later (a beta or a `-dev` of 0.8.0 included); why not when it isn't.
pub fn rust_line(version: &str) -> Result<(), String> {
    let numbers: Option<Vec<u64>> = version.split(['-', '+']).next().unwrap_or("").split('.').map(|part| part.parse().ok()).collect();
    match numbers {
        Some(numbers) if numbers.len() == 3 && numbers.as_slice() >= FROM.as_slice() => Ok(()),
        Some(numbers) if numbers.len() == 3 => Err(format!(
            "the version is {version}: the branch {BRANCH} holds this Huragok's versions, 0.8.0 and up; below that the numbers are the Python version's"
        )),
        _ => Err(format!("the version {version} isn't X.Y.Z (as 0.8.0 or 0.8.0-beta.1)")),
    }
}

/// The note each clean commit gets, naming the commit it was made from: local only.
pub const NOTES: &str = "refs/notes/clean-tree";

/// Who publishes: the clean commits' author and committer.
pub const PUBLISHER: (&str, &str) = ("LittleGroove", "52116607+LittleGroove@users.noreply.github.com");

/// Does `pattern` match `path` (both with `/` between folders)?
pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    folders(&pattern, &path)
}

fn folders(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.first(), path.first()) {
        (None, None) => true,
        (Some(&"**"), _) => folders(&pattern[1..], path) || (!path.is_empty() && folders(pattern, &path[1..])),
        (Some(part), Some(name)) => name_matches(part.as_bytes(), name.as_bytes()) && folders(&pattern[1..], &path[1..]),
        _ => false,
    }
}

fn name_matches(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.first(), name.first()) {
        (None, None) => true,
        (Some(b'*'), _) => name_matches(&pattern[1..], name) || (!name.is_empty() && name_matches(pattern, &name[1..])),
        (Some(b'?'), Some(_)) => name_matches(&pattern[1..], &name[1..]),
        (Some(a), Some(b)) => a == b && name_matches(&pattern[1..], &name[1..]),
        _ => false,
    }
}

/// The rule that decides `path`, if one does.
pub fn rule_for(path: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| matches(rule.pattern, path))
}

/// A file as git holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `100644`, or `100755` for one that runs.
    pub mode: String,
    /// Its blob.
    pub object: String,
    /// From the repository's root, `/` between folders.
    pub path: String,
}

/// A commit's files sorted by the rules.
#[derive(Debug, Default)]
pub struct Sorted<'a> {
    /// In.
    pub kept: Vec<&'a Entry>,
    /// Out, each with the rule that keeps it out.
    pub out: Vec<(&'a Entry, &'static Rule)>,
    /// Matched by no rule.
    pub unruled: Vec<&'a Entry>,
}

/// Sorts `entries` by the rules.
pub fn sort(entries: &[Entry]) -> Sorted<'_> {
    let mut sorted = Sorted::default();
    for entry in entries {
        match rule_for(&entry.path) {
            Some(rule) if rule.way == Way::In => sorted.kept.push(entry),
            Some(rule) => sorted.out.push((entry, rule)),
            None => sorted.unruled.push(entry),
        }
    }
    sorted
}

/// Runs git in `root`; its output, or what went wrong.
fn git(root: &Path, args: &[&str], envs: &[(&str, &str)], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command.current_dir(root).args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    for (name, value) in envs {
        command.env(name, value);
    }
    let mut child = command.spawn().map_err(|error| format!("couldn't run git: {error}"))?;
    if let Some(input) = input {
        let mut stdin = child.stdin.take().expect("piped");
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let ran = child.wait_with_output().map_err(|error| format!("git {}: {error}", args.join(" ")))?;
    if ran.status.success() {
        Ok(ran.stdout)
    } else {
        Err(format!("git {} failed: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&ran.stderr).trim()))
    }
}

fn git_text(root: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&git(root, args, &[], None)?).trim().to_string())
}

/// The commit `rev` names, in full.
pub fn commit_of(root: &Path, rev: &str) -> Result<String, String> {
    git_text(root, &["rev-parse", "--verify", &format!("{rev}^{{commit}}")])
}

/// Every file of commit `rev`. A submodule or a symbolic link is refused: the tree has neither, and a clean tree
/// wouldn't know what to make of one.
pub fn tree(root: &Path, rev: &str) -> Result<Vec<Entry>, String> {
    let listed = git(root, &["ls-tree", "-r", "-z", "--full-tree", rev], &[], None)?;
    let mut entries = Vec::new();
    for line in listed.split(|&byte| byte == 0).filter(|line| !line.is_empty()) {
        let line = String::from_utf8(line.to_vec()).map_err(|_| "git listed a file whose name isn't UTF-8".to_string())?;
        let (head, path) = line.split_once('\t').ok_or_else(|| format!("git ls-tree said {line}"))?;
        let parts: Vec<&str> = head.split(' ').collect();
        let [mode, kind, object] = parts[..] else { return Err(format!("git ls-tree said {line}")) };
        if kind != "blob" || !(mode == "100644" || mode == "100755") {
            return Err(format!("{path} is a {kind} ({mode}): a clean tree holds files alone"));
        }
        entries.push(Entry { mode: mode.to_string(), object: object.to_string(), path: path.to_string() });
    }
    Ok(entries)
}

/// The workspace's version at `rev` (Cargo.toml's `[workspace.package]`).
pub fn version_at(root: &Path, rev: &str) -> Result<String, String> {
    let manifest = String::from_utf8_lossy(&git(root, &["show", &format!("{rev}:Cargo.toml")], &[], None)?).to_string();
    version_of(&manifest).ok_or_else(|| format!("{rev}'s Cargo.toml says no [workspace.package] version"))
}

/// `[workspace.package]`'s `version = "…"` in a Cargo.toml.
pub fn version_of(manifest: &str) -> Option<String> {
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[workspace.package]";
        } else if inside && let Some(value) = line.strip_prefix("version").map(str::trim_start).and_then(|rest| rest.strip_prefix('=')) {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// Writes the files kept into `out` from git's objects, emptied first (its `target` folder kept: a test run's build).
/// `out` must be empty, or a clean tree made before: never the repository, a folder holding it, or anything with a
/// `.git`, `design` or `private` in it. The bytes written.
pub fn write(root: &Path, kept: &[&Entry], out: &Path) -> Result<u64, String> {
    prepare(root, out)?;
    let mut child = Command::new("git")
        .current_dir(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("couldn't run git: {error}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let asked: String = kept.iter().map(|entry| format!("{}\n", entry.object)).collect();
    let feeding = std::thread::spawn(move || stdin.write_all(asked.as_bytes()));
    let mut reader = BufReader::new(child.stdout.take().expect("piped"));
    let mut bytes = 0;
    for entry in kept {
        let mut header = String::new();
        reader.read_line(&mut header).map_err(|error| format!("git cat-file: {error}"))?;
        let size: usize = match header.split_whitespace().collect::<Vec<_>>()[..] {
            [object, "blob", size] if object == entry.object => size.parse().map_err(|_| format!("git cat-file said {header}"))?,
            _ => return Err(format!("git cat-file said {} for {}", header.trim(), entry.path)),
        };
        let mut content = vec![0; size + 1];
        reader.read_exact(&mut content).map_err(|error| format!("git cat-file: {error}"))?;
        content.pop(); // the newline after each
        let path = out.join(&entry.path);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| format!("couldn't make {}: {error}", folder.display()))?;
        }
        std::fs::write(&path, &content).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
        runnable(&path, entry.mode == "100755")?;
        bytes += size as u64;
    }
    drop(reader);
    let _ = feeding.join();
    let status = child.wait().map_err(|error| format!("git cat-file: {error}"))?;
    if !status.success() {
        return Err(format!("git cat-file failed ({status})"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn runnable(path: &Path, runs: bool) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if runs { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(|error| format!("couldn't set {}'s mode: {error}", path.display()))
}

#[cfg(not(unix))]
fn runnable(_path: &Path, _runs: bool) -> Result<(), String> {
    Ok(())
}

/// `out` emptied but for its `target`, once it's known to be no repository's and no private folder's.
fn prepare(root: &Path, out: &Path) -> Result<(), String> {
    if !out.exists() {
        return std::fs::create_dir_all(out).map_err(|error| format!("couldn't make {}: {error}", out.display()));
    }
    let full = |path: &Path| path.canonicalize().map_err(|error| format!("couldn't find {}: {error}", path.display()));
    let (root, out_full) = (full(root)?, full(out)?);
    if root.starts_with(&out_full) {
        return Err(format!("{} holds the repository: a clean tree goes in a folder of its own", out.display()));
    }
    let names: Vec<_> = std::fs::read_dir(out)
        .map_err(|error| format!("couldn't list {}: {error}", out.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("couldn't list {}: {error}", out.display()))?;
    let has = |name: &str| names.iter().any(|entry| entry.file_name() == name);
    let anything = names.iter().any(|entry| entry.file_name() != "target");
    if anything && (!has("Cargo.toml") || has(".git") || has("design") || has("private")) {
        return Err(format!("{} holds files that aren't a clean tree's: name an empty folder, or one made by clean-tree", out.display()));
    }
    for entry in names.into_iter().filter(|entry| entry.file_name() != "target") {
        let path = entry.path();
        let gone = if entry.file_type().is_ok_and(|kind| kind.is_dir()) { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        gone.map_err(|error| format!("couldn't empty {}: {error}", path.display()))?;
    }
    Ok(())
}

/// What `--commit` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Committed {
    /// A new clean commit.
    Made(String),
    /// The branch's last clean commit holds this tree already.
    Same(String),
}

/// Commits the files kept on [`BRANCH`] with git's plumbing and a scratch index at `index`: a commit whose parent is
/// the branch's last (none the first time), authored and committed by [`PUBLISHER`] at `time` (UTC), with `message`,
/// noted as made from `source`. Refused when the branch holds a commit this didn't make.
pub fn commit(root: &Path, kept: &[&Entry], message: &str, time: i64, source: &str, index: &Path) -> Result<Committed, String> {
    let reference = format!("refs/heads/{BRANCH}");
    let parent = git_text(root, &["rev-parse", "--verify", "--quiet", &format!("{reference}^{{commit}}")]).ok().filter(|hash| !hash.is_empty());
    if let Some(parent) = &parent {
        // Every commit on it is one of ours, noted: a branch made from history would publish that history
        for commit in git_text(root, &["rev-list", parent])?.lines() {
            if git_text(root, &["notes", &format!("--ref={NOTES}"), "show", commit]).is_err() {
                return Err(format!("{BRANCH} holds {commit}, which clean-tree didn't make: it must hold no history but its own"));
            }
        }
    }
    let index_name = index.to_string_lossy().to_string();
    let _ = std::fs::remove_file(index);
    let env = [("GIT_INDEX_FILE", index_name.as_str())];
    git(root, &["read-tree", "--empty"], &env, None)?;
    let listed: Vec<u8> = kept.iter().flat_map(|entry| format!("{} {}\t{}\0", entry.mode, entry.object, entry.path).into_bytes()).collect();
    git(root, &["update-index", "-z", "--index-info"], &env, Some(&listed))?;
    let tree = String::from_utf8_lossy(&git(root, &["write-tree"], &env, None)?).trim().to_string();
    let _ = std::fs::remove_file(index);
    if let Some(parent) = &parent
        && git_text(root, &["rev-parse", &format!("{parent}^{{tree}}")])? == tree
    {
        return Ok(Committed::Same(parent.clone()));
    }
    let date = format!("{time} +0000");
    let who = [
        ("GIT_AUTHOR_NAME", PUBLISHER.0),
        ("GIT_AUTHOR_EMAIL", PUBLISHER.1),
        ("GIT_AUTHOR_DATE", date.as_str()),
        ("GIT_COMMITTER_NAME", PUBLISHER.0),
        ("GIT_COMMITTER_EMAIL", PUBLISHER.1),
        ("GIT_COMMITTER_DATE", date.as_str()),
    ];
    let mut args = vec!["commit-tree", tree.as_str(), "-F", "-"];
    if let Some(parent) = &parent {
        args.extend(["-p", parent.as_str()]);
    }
    let made = String::from_utf8_lossy(&git(root, &args, &who, Some(format!("{message}\n").as_bytes()))?).trim().to_string();
    let zeros = "0".repeat(made.len());
    let old = parent.as_deref().unwrap_or(&zeros);
    git(root, &["update-ref", "-m", &format!("clean-tree: {message}"), &reference, &made, old], &[], None)?;
    git(root, &["notes", &format!("--ref={NOTES}"), "add", "-f", "-m", &format!("made from {source}"), &made], &who, None)?;
    Ok(Committed::Made(made))
}

/// The scratch index's place, and the clean tree's and its build's defaults, under Cargo's target folder.
pub fn places(target: &Path) -> (PathBuf, PathBuf, PathBuf) {
    (target.join("clean-tree.index"), target.join("clean-tree"), target.join("clean-tree-target"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_by_folder_with_stars_within_a_name_and_double_stars_across() {
        assert!(matches("crates/**", "crates/db/tests/fixtures/python-export.db"));
        assert!(matches("**/CLAUDE.md", "CLAUDE.md") && matches("**/CLAUDE.md", "crates/gui/CLAUDE.md"));
        assert!(matches("tools/release-*.sh", "tools/release-notes.sh"));
        assert!(!matches("tools/release-*.sh", "tools/sub/release-notes.sh"));
        assert!(!matches("Cargo.toml", "crates/db/Cargo.toml"));
        assert!(matches("docs/**", "docs/guide.md") && !matches("docs/**", "docsx/guide.md"));
        assert!(matches("a?c", "abc") && !matches("a?c", "abbc"));
    }

    #[test]
    fn the_first_rule_that_matches_decides() {
        let way = |path| rule_for(path).map(|rule| rule.way);
        assert_eq!(way("crates/xtask/src/clean.rs"), Some(Way::In));
        assert_eq!(way("crates/gui/CLAUDE.md"), Some(Way::Out), "instruction files, wherever they are");
        assert_eq!(way("crates/x/.claude/settings.json"), Some(Way::Out));
        assert_eq!(way("design/README.md"), Some(Way::Out));
        assert_eq!(way("private/scan.txt"), Some(Way::Out));
        assert_eq!(way("tools/release-version.sh"), Some(Way::In), "release.yml runs it");
        assert_eq!(way("tools/takeover-harness.ps1"), Some(Way::Out));
        assert_eq!(way("docs/checking-before-the-switch.md"), Some(Way::In));
        assert_eq!(way("docs/main-branch/README.md"), Some(Way::Out), "the main branch's README is that branch's alone");
        assert_eq!(way("rustfmt.toml"), None, "a new kind of file waits for a rule");
    }

    #[test]
    fn the_branch_is_rust_and_holds_the_rust_lines_versions_alone() {
        assert_eq!(BRANCH, "rust", "the published repository's branch for this source (decided 24 December 2026)");
        for version in ["0.8.0", "0.8.0-beta.1", "0.8.0-dev", "0.8.1", "0.10.0", "1.0.0", "0.8.0+build.1"] {
            assert_eq!(rust_line(version), Ok(()), "{version}");
        }
        for version in ["0.7.2", "0.7.9-beta.1", "0.0.1"] {
            assert!(rust_line(version).unwrap_err().contains("the Python version's"), "{version}");
        }
        for version in ["0.8", "x", "", "0.8.0.1", "v0.8.0"] {
            assert!(rust_line(version).unwrap_err().contains("isn't X.Y.Z"), "{version}");
        }
    }

    #[test]
    fn a_commit_is_sorted_in_out_and_unruled() {
        let entry = |path: &str| Entry { mode: "100644".into(), object: "0".repeat(40), path: path.into() };
        let entries = [entry("Cargo.toml"), entry("design/README.md"), entry("crates/a/src/lib.rs"), entry("notes.txt")];
        let sorted = sort(&entries);
        assert_eq!(sorted.kept.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["Cargo.toml", "crates/a/src/lib.rs"]);
        assert_eq!(sorted.out.iter().map(|(e, rule)| (e.path.as_str(), rule.why)).collect::<Vec<_>>(), [("design/README.md", "the private design notes")]);
        assert_eq!(sorted.unruled.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["notes.txt"]);
    }

    #[test]
    fn the_version_is_the_workspace_packages() {
        let manifest = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nversion = \"0.8.0-dev\"\nedition = \"2024\"\n\n[package]\nversion = \"9\"\n";
        assert_eq!(version_of(manifest).as_deref(), Some("0.8.0-dev"));
        assert_eq!(version_of("[package]\nversion = \"1\"\n"), None);
    }

    /// A repository of its own in the temp folder, with a commit holding a private file and a published one.
    fn repository(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("huragok-clean-tree-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("design")).unwrap();
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        let run = |args: &[&str]| git(&dir, args, &[], None).unwrap();
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "Test"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "core.autocrlf", "false"]);
        std::fs::write(dir.join("Cargo.toml"), "[workspace.package]\nversion = \"1.2.3\"\n").unwrap();
        std::fs::write(dir.join("design").join("notes.md"), "private\n").unwrap();
        std::fs::write(dir.join("tools").join("release-notes.sh"), "#!/bin/sh\necho notes\n").unwrap();
        run(&["add", "Cargo.toml", "design/notes.md", "tools/release-notes.sh"]);
        run(&["update-index", "--chmod=+x", "tools/release-notes.sh"]);
        run(&["commit", "-q", "-m", "first"]);
        dir
    }

    #[test]
    fn the_kept_files_are_written_from_the_commit_and_committed_with_no_history_but_their_own() {
        let dir = repository("commit");
        let entries = tree(&dir, "HEAD").unwrap();
        let sorted = sort(&entries);
        assert_eq!(sorted.kept.len(), 2);
        let out = dir.join("out");
        // A change not committed isn't published: the commit's bytes are
        std::fs::write(dir.join("Cargo.toml"), "changed\n").unwrap();
        assert_eq!(write(&dir, &sorted.kept, &out).unwrap(), 38 + 21);
        assert!(std::fs::read_to_string(out.join("Cargo.toml")).unwrap().contains("1.2.3"));
        assert!(!out.join("design").exists());
        assert_eq!(version_at(&dir, "HEAD").unwrap(), "1.2.3");
        // Written again over itself, its target kept
        std::fs::create_dir_all(out.join("target")).unwrap();
        std::fs::write(out.join("stale.txt"), "x").unwrap();
        write(&dir, &sorted.kept, &out).unwrap();
        assert!(out.join("target").exists() && !out.join("stale.txt").exists());

        let source = commit_of(&dir, "HEAD").unwrap();
        let index = dir.join("scratch.index");
        let Committed::Made(first) = commit(&dir, &sorted.kept, "Huragok 1.2.3", 1_800_000_000, &source, &index).unwrap() else { panic!("made") };
        let said = git_text(&dir, &["log", "-1", "--format=%an <%ae>|%cn <%ce>|%ad|%s|%P", "--date=raw", &first]).unwrap();
        assert_eq!(said, format!("{0} <{1}>|{0} <{1}>|1800000000 +0000|Huragok 1.2.3|", PUBLISHER.0, PUBLISHER.1), "no parent: no history");
        // (`ls-tree --format` is newer than Ubuntu 22.04's git: the mode and the path are cut from its plain lines)
        let listed = git_text(&dir, &["ls-tree", "-r", BRANCH]).unwrap();
        let files: Vec<String> = listed.lines().map(|line| format!("{} {}", &line[..6], line.split('\t').nth(1).unwrap_or(""))).collect();
        assert_eq!(files, ["100644 Cargo.toml", "100755 tools/release-notes.sh"]);
        assert_eq!(git_text(&dir, &["notes", &format!("--ref={NOTES}"), "show", &first]).unwrap(), format!("made from {source}"));
        assert!(!index.exists());
        // The same tree again: nothing new. Another: on top
        assert_eq!(commit(&dir, &sorted.kept, "Huragok 1.2.3", 1_800_000_000, &source, &index).unwrap(), Committed::Same(first.clone()));
        let second = commit(&dir, &sorted.kept[..1], "Huragok 1.2.4", 1_800_000_100, &source, &index).unwrap();
        let Committed::Made(second) = second else { panic!("made") };
        assert_eq!(git_text(&dir, &["rev-parse", &format!("{second}^")]).unwrap(), first);
        // The branch the repository's own work is on was never touched, nor its working tree
        assert_eq!(git_text(&dir, &["rev-parse", "main"]).unwrap(), source);
        assert_eq!(std::fs::read_to_string(dir.join("Cargo.toml")).unwrap(), "changed\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_branch_holding_history_it_didnt_make_is_refused() {
        let dir = repository("refused");
        git(&dir, &["branch", BRANCH], &[], None).unwrap();
        let entries = tree(&dir, "HEAD").unwrap();
        let sorted = sort(&entries);
        let source = commit_of(&dir, "HEAD").unwrap();
        let why = commit(&dir, &sorted.kept, "Huragok 1.2.3", 1_800_000_000, &source, &dir.join("i")).unwrap_err();
        assert!(why.contains("which clean-tree didn't make"), "{why}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_clean_main_left_from_before_is_never_read_or_moved() {
        // The local branch the clean commits went on before (its trial commits never published): the first commit on
        // `rust` has no parent, whatever clean-main holds, and clean-main stays where it was
        let dir = repository("old-branch");
        git(&dir, &["branch", "clean-main"], &[], None).unwrap();
        let before = git_text(&dir, &["rev-parse", "clean-main"]).unwrap();
        let entries = tree(&dir, "HEAD").unwrap();
        let sorted = sort(&entries);
        let source = commit_of(&dir, "HEAD").unwrap();
        let Committed::Made(made) = commit(&dir, &sorted.kept, "Huragok 1.2.3", 1_800_000_000, &source, &dir.join("i")).unwrap() else { panic!("made") };
        assert_eq!(git_text(&dir, &["rev-parse", "refs/heads/rust"]).unwrap(), made);
        assert_eq!(git_text(&dir, &["log", "--format=%P", "-1", &made]).unwrap(), "", "no parent: no history");
        assert_eq!(git_text(&dir, &["rev-parse", "clean-main"]).unwrap(), before);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_that_isnt_a_clean_trees_is_never_emptied() {
        let dir = repository("prepare");
        let mine = dir.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("keep.txt"), "x").unwrap();
        assert!(prepare(&dir, &mine).unwrap_err().contains("aren't a clean tree's"));
        assert!(prepare(&dir, &dir).unwrap_err().contains("holds the repository"));
        assert!(mine.join("keep.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
