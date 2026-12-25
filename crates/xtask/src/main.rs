// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! `cargo xtask`: Huragok's release files (D25). What each file is and what's checked: the library's docs and
//! docs/releasing.md.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use updates::{System, Target};
use xtask::{Spec, asset, clean, icon, inspect, licences, notice, remap, scan, sums};

const HELP: &str = "\
cargo xtask package [--system windows|macos|linux] [--binary <program>] [--out <folder>] [--locked] [--layout-test]
    Makes this system's release file (D25) and SHA256SUMS.txt in <out> (default: target/dist):
      Windows  huragok-<version>-windows-x64.exe     the program itself
      macOS    huragok-<version>-macos-arm64.zip     Huragok.app, signed ad hoc (made on a Mac only)
      Linux    huragok-<version>-linux-x64.tar.gz    huragok, its run bit kept
    Builds the program first (as `cargo xtask build` does) unless --binary names one, which is scanned (cargo
    xtask scan) all the same. The program must answer `huragok version` with this workspace's version when it runs
    here. Every file is read back by the updater's own code before it's kept.

cargo xtask build [--locked]
    Builds the program for release in target/package/release with no path of this computer's in it: Rust's paths
    remapped (--remap-path-prefix: Cargo's home, rustup's, the workspace, the target folder), C's too (MSVC's
    /d1trimfile:, or -ffile-prefix-map), on Windows the C runtime linked in. Then it shows the scan finds a path
    planted in the program's bytes, and scans the program with the private list and this computer's own name, user
    and folders: a hit fails the build.
    --layout-test: the file's layout around any program (the Mac's app around Linux's program, off a Mac), unsigned
    and unchecked, in target/dist-layout-test: a structural test, never a release's file.

cargo xtask sums [<folder>]
    Writes SHA256SUMS.txt for this version's release files in <folder> (default: target/dist).

cargo xtask icon [--check] [--sheet <file.png>]
    Draws Huragok's mark at every size from its grids and rules (crates/xtask/src/icon.rs, the one place its look is
    set) and writes the files the build carries, each only when it changed; commit them:
      crates/huragok/huragok.ico          16-256 px     the exe's icon
      crates/mark/icons/Huragok.icns      16-1024 px    the Mac's app
      crates/mark/icons/huragok-<n>.png   48-512 px     Linux's desktop icons; the 256 is the window's
    --check: writes nothing, and fails when a file isn't what the rules draw (another system's renderer may round a
    level or two apart, which passes).
    --sheet <file.png>: also every size at 1:1 on a dark and a light background, as one picture.

cargo xtask notice [--check]
    Writes NOTICE's list of the crates by other people the program is compiled from, by licence, for the three
    systems, from Cargo.lock (cargo tree); the rest of NOTICE is left as it is. Then the licence texts the program
    carries (`huragok licences`), from each of those crates' own files: crates/lore/licences.zst, each text once,
    written when they change. Commit both.
    --check: writes nothing, and fails when NOTICE's list or the texts carried aren't what Cargo.lock and the crates'
    files say (a release's step).

cargo xtask scan <file or folder>... [--private <file>] [--rules]
    Fails on anything private in what's published or built: drive paths but made-up examples', user folders,
    home-network and VPN addresses, email addresses but GitHub's no-reply form, three words about the live hosts,
    and the private list's words (private/scan.txt, never published, or HURAGOK_SCAN_PRIVATE). Text,
    programs (their runs of text, UTF-8 and UTF-16), and inside .zip and .tar.gz files; .git and target folders are
    skipped. Each hit is said by file, line and column (a program's: byte) and rule, never what it matched.
    --private <file>: another private list. --rules: says the rules and the allow list, with their reasons.

cargo xtask clean-tree [--out <folder>] [--from <commit>] [--no-test] [--commit] [--check]
    Makes the tree that's published, from a commit's files (HEAD unless --from names one), by the rules in
    crates/xtask/src/clean.rs: the code, the workspace's files, CI and the user docs in; design/, private/,
    CLAUDE.md, .claude/ and the local tools out. A file no rule matches is refused until one does. The tree is
    written to <out> (default: target/clean-tree), scanned (cargo xtask scan, with the private list), then built
    and tested on its own (cargo test --workspace --locked inside it, its build in target/clean-tree-target)
    unless --no-test.
    --commit: then commits it on the local branch rust (the published repository's branch for this source; python
    and main are the Python source's and the docs'), which holds no history but these commits: authored and
    committed by the publisher alone, the message the version, the time in UTC; made with a scratch index, no
    working tree touched; the commit it came from noted in refs/notes/clean-tree. A version below 0.8.0 (the
    Python version's numbers) is refused. Nothing is pushed.
    --check: writes nothing, and fails when the commit holds a file the rules would leave out (CI, on the
    published tree).
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("package") => package(&args[1..]),
        Some("build") => build_command(&args[1..]),
        Some("sums") => write_sums(&args[1..]),
        Some("icon") => icon(&args[1..]),
        Some("notice") => write_notice(&args[1..]),
        Some("scan") => scan(&args[1..]),
        Some("clean-tree") => clean_tree(&args[1..]),
        None | Some("help" | "-h" | "--help") => {
            print!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("there's no task `{other}`\n\n{HELP}")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}

/// This workspace's version: every crate's (`version.workspace = true`), the program's own.
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
struct Options {
    system: Option<System>,
    binary: Option<PathBuf>,
    out: Option<PathBuf>,
    locked: bool,
    layout_test: bool,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = |name: &str| words.next().cloned().ok_or_else(|| format!("{name} needs a value"));
        match word.as_str() {
            "--system" => {
                let named = value("--system")?;
                options.system = Some(asset::system_named(&named).ok_or_else(|| format!("--system {named}: it's windows, macos or linux"))?);
            }
            "--binary" => options.binary = Some(PathBuf::from(value("--binary")?)),
            "--out" => options.out = Some(PathBuf::from(value("--out")?)),
            "--locked" => options.locked = true,
            "--layout-test" => options.layout_test = true,
            other => return Err(format!("package doesn't take {other}\n\n{HELP}")),
        }
    }
    Ok(options)
}

/// The workspace: two folders above this crate.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap_or(Path::new(".")).to_path_buf()
}

/// Cargo's target folder: `CARGO_TARGET_DIR` when it's set (WSL keeps one off the Windows drive), else `target`.
fn target_dir(root: &Path) -> PathBuf {
    // Made whole: a relative CARGO_TARGET_DIR (`target-xtask`) was handed on to builds run in another folder, which
    // put their files beside that folder instead (2026-12-24: the release build's program wasn't where it looked, and
    // the clean tree's test built in target-xtask\clean-tree\target-xtask)
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map_or_else(|| root.join("target"), |dir| std::path::absolute(&dir).unwrap_or(dir))
}

fn package(args: &[String]) -> Result<(), String> {
    let options = options(args)?;
    let here = asset::this_system();
    let system = options.system.or(here).ok_or("Huragok isn't released for this computer's system: name one with --system")?;
    if system == System::MacOs && !options.layout_test && !cfg!(target_os = "macos") {
        return Err("the macOS app is made on a Mac, where it's signed (D19); off a Mac, --layout-test lays it out \
                    around any program as a structural test"
            .to_string());
    }
    let root = root();
    let targets = target_dir(&root);
    let binary = match options.binary {
        Some(binary) => {
            let (cargo_home, rustup_home) = remap::homes()?;
            scan_program(&binary, &remap::places(&cargo_home, &rustup_home, &root, &targets))?;
            binary
        }
        None if Some(system) == here => build(&root, &targets.join("package"), options.locked)?,
        None => return Err(format!("{}'s program isn't built here: build it on {0}, or name it with --binary", system.name())),
    };
    let program = std::fs::read(&binary).map_err(|error| format!("couldn't read {}: {error}", binary.display()))?;
    let runs_here = Target::this().is_some_and(|this| inspect::identify(&program) == Some((this.system, Some(this.cpu))));
    if options.layout_test {
        println!("A layout test: {} goes in unchecked, and the file is never a release's.", binary.display());
    } else if runs_here {
        says_its_version(&binary)?;
        println!("{} says it's huragok {VERSION}.", binary.display());
    } else {
        println!("{} isn't this computer's program: its version wasn't asked.", binary.display());
    }
    let out = options.out.unwrap_or_else(|| targets.join(if options.layout_test { "dist-layout-test" } else { "dist" }));
    let spec = Spec {
        system,
        program: &program,
        version: VERSION,
        out: &out,
        time: stamp(&root),
        sign: system == System::MacOs && !options.layout_test,
        layout_test: options.layout_test,
    };
    let made = xtask::package(&spec)?;
    for note in &made.notes {
        println!("Note: {note}.");
    }
    println!("Made {} ({} bytes, SHA-256 {}), read back by the updater.", made.path.display(), made.size, made.sha256);
    if !options.layout_test {
        sums::write(&out, VERSION)?;
        println!("Wrote {}.", out.join(asset::SUMS).display());
    }
    Ok(())
}

fn write_sums(args: &[String]) -> Result<(), String> {
    let folder = match args {
        [] => target_dir(&root()).join("dist"),
        [folder] => PathBuf::from(folder),
        _ => return Err(format!("sums takes one folder\n\n{HELP}")),
    };
    print!("{}", sums::write(&folder, VERSION)?);
    Ok(())
}

/// `cargo xtask icon`: the mark drawn and its files written (or, with `--check`, checked); the contact sheet if asked.
fn icon(args: &[String]) -> Result<(), String> {
    let (mut check, mut sheet) = (false, None);
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--check" => check = true,
            "--sheet" => sheet = Some(PathBuf::from(words.next().ok_or("--sheet needs a file")?)),
            other => return Err(format!("icon doesn't take {other}\n\n{HELP}")),
        }
    }
    let root = root();
    if check {
        for line in icon::check(&root)? {
            println!("{line}.");
        }
    } else {
        for (file, made, state) in icon::states(&root)? {
            if state == icon::State::Same {
                println!("{} is as drawn.", file.path);
                continue;
            }
            let path = root.join(file.path);
            std::fs::write(&path, &made).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
            println!("Wrote {} ({} bytes).", file.path, made.len());
        }
    }
    if let Some(sheet) = sheet {
        std::fs::write(&sheet, icon::sheet()?).map_err(|error| format!("couldn't write {}: {error}", sheet.display()))?;
        println!("Wrote the contact sheet, {}.", sheet.display());
    }
    Ok(())
}

/// NOTICE's list of crates and the licence texts the program carries, from Cargo.lock and the crates' own files:
/// written, or with `--check` compared.
fn write_notice(args: &[String]) -> Result<(), String> {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        [other, ..] => return Err(format!("notice doesn't take {other}\n\n{HELP}")),
    };
    let root = root();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let crates = notice::crates(&root, &cargo)?;
    let mut stale = Vec::new();
    // NOTICE's list
    let path = root.join("NOTICE");
    let now = std::fs::read_to_string(&path).map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
    let made = notice::splice(&now, &notice::list(&crates))?;
    let count = crates.iter().map(|c| c.name.as_str()).collect::<std::collections::BTreeSet<_>>().len();
    if made == now {
        println!("NOTICE's list is what Cargo.lock says ({count} crates).");
    } else if check {
        stale.push("NOTICE's list of crates isn't what Cargo.lock says".to_owned());
    } else {
        std::fs::write(&path, made).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
        println!("Wrote NOTICE's list ({count} crates).");
    }
    // The licence texts the program carries
    let texts = licences::make(&licences::sources(&root, &cargo, &crates)?)?;
    let packed = licences::compress(&texts)?;
    let size = |bytes: usize| format!("{:.1} KB", bytes as f64 / 1024.0);
    let said = format!(
        "{} texts for {} crates ({} counting each version), {}, carried as {}",
        texts.texts.len(),
        count,
        texts.crates.len(),
        size(texts.write().len()),
        size(packed.len())
    );
    let path = root.join(lore::licences::FILE);
    match licences::compare(std::fs::read(&path).ok().as_deref(), &texts) {
        Ok(()) => println!("The licence texts the program carries are what Cargo.lock says ({said})."),
        Err(why) if check => stale.push(why),
        Err(why) => {
            std::fs::write(&path, &packed).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
            println!("Wrote the licence texts the program carries, {} ({said}): {why}.", lore::licences::FILE);
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!("{}: run `cargo xtask notice` and commit what it writes", stale.join("; ")))
    }
}

/// `cargo xtask scan`: every path given, looked through for anything private.
fn scan(args: &[String]) -> Result<(), String> {
    let (mut paths, mut private, mut rules) = (Vec::new(), None, false);
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--private" => private = Some(PathBuf::from(words.next().ok_or("--private needs a file")?)),
            "--rules" => rules = true,
            other if other.starts_with("--") => return Err(format!("scan doesn't take {other}\n\n{HELP}")),
            path => paths.push(PathBuf::from(path)),
        }
    }
    let scanner = scanner(private.as_deref())?;
    if rules {
        println!("The rules (a hit is said by its rule's name):");
        for rule in scan::RULES {
            println!("  {}: {}", rule.name, rule.text);
        }
        println!("And {} pattern(s) from the private list, said by their line.\n\nThe allow list:", scanner.private);
        for allowed in scan::ALLOWED {
            println!("  {}\n      {}", allowed.pattern, allowed.why);
        }
        return Ok(());
    }
    if paths.is_empty() {
        return Err(format!("scan needs a file or a folder\n\n{HELP}"));
    }
    let mut hits = Vec::new();
    for path in &paths {
        let report = scanner.path(path)?;
        // A folder's files said from the folder given (`docs/guide.md`)
        let given = path.to_string_lossy().replace('\\', "/");
        let given = given.trim_end_matches('/');
        for hit in &report.hits {
            if path.is_dir() && !given.is_empty() && given != "." {
                println!("{}", scan::Hit { file: format!("{given}/{}", hit.file), ..hit.clone() });
            } else {
                println!("{hit}");
            }
        }
        println!(
            "{}: {} text file(s), {} binar{} ({:.1} MB): {}.",
            path.display(),
            report.text,
            report.binary,
            if report.binary == 1 { "y" } else { "ies" },
            report.bytes as f64 / 1_048_576.0,
            if report.hits.is_empty() { "nothing private".to_string() } else { format!("{} hit(s) in {} file(s)", report.hits.len(), report.files()) }
        );
        hits.extend(report.hits);
    }
    if hits.is_empty() {
        Ok(())
    } else {
        let counts: Vec<String> = scan::by_rule(&hits).iter().map(|(rule, count)| format!("{count} {rule}")).collect();
        Err(format!("{} hit(s): {}. Nothing private may be published or built in", hits.len(), counts.join(", ")))
    }
}

/// The scanner, with the private list when there is one (said either way).
fn scanner(private: Option<&Path>) -> Result<scan::Scanner, String> {
    let (text, source) = scan::private_list(&root(), private)?;
    let scanner = scan::Scanner::new(&text, &source)?;
    if scanner.private == 0 {
        println!("No private list ({} or {}): the public rules alone.", scan::PRIVATE_LIST, scan::PRIVATE_VARIABLE);
    } else {
        println!("The public rules and {} pattern(s) from {source}.", scanner.private);
    }
    Ok(scanner)
}

/// `cargo xtask clean-tree`: the published tree made, scanned, tested and (asked) committed; or (`--check`) the
/// commit's files checked against the rules.
fn clean_tree(args: &[String]) -> Result<(), String> {
    let (mut out, mut from, mut test, mut commit, mut check) = (None, "HEAD".to_string(), true, false, false);
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--out" => out = Some(PathBuf::from(words.next().ok_or("--out needs a folder")?)),
            "--from" => from = words.next().ok_or("--from needs a commit")?.clone(),
            "--no-test" => test = false,
            "--commit" => commit = true,
            "--check" => check = true,
            other => return Err(format!("clean-tree doesn't take {other}\n\n{HELP}")),
        }
    }
    let root = root();
    let source = clean::commit_of(&root, &from)?;
    let entries = clean::tree(&root, &source)?;
    let sorted = clean::sort(&entries);
    let mut kept_out = std::collections::BTreeMap::<&str, usize>::new();
    for (_, rule) in &sorted.out {
        *kept_out.entry(rule.pattern).or_default() += 1;
    }
    if !sorted.unruled.is_empty() {
        let names: Vec<&str> = sorted.unruled.iter().map(|entry| entry.path.as_str()).collect();
        return Err(format!(
            "{} file(s) match no rule: {}. Add a rule for each (in or out) to crates/xtask/src/clean.rs",
            names.len(),
            names.join(", ")
        ));
    }
    if check {
        if sorted.out.is_empty() {
            println!("Every one of {}'s {} files is one the rules let in.", &source[..12], entries.len());
            return Ok(());
        }
        let names: Vec<String> = sorted.out.iter().map(|(entry, rule)| format!("{} ({})", entry.path, rule.why)).collect();
        return Err(format!("{} file(s) the rules keep out are here: {}", names.len(), names.join(", ")));
    }
    let version = clean::version_at(&root, &source)?;
    if commit {
        // Refused before anything is written or tested: the branch holds the Rust line alone
        clean::rust_line(&version)?;
    }
    println!("Huragok {version} from {}: {} files in, {} out:", &source[..12], sorted.kept.len(), sorted.out.len());
    for (pattern, count) in &kept_out {
        let why = clean::RULES.iter().find(|rule| rule.pattern == *pattern).map_or("", |rule| rule.why);
        println!("  {count:>4} {pattern} ({why})");
    }
    let targets = target_dir(&root);
    let (index, default_out, build) = clean::places(&targets);
    let out = out.unwrap_or(default_out);
    let bytes = clean::write(&root, &sorted.kept, &out)?;
    println!("Wrote {} ({:.1} MB).", out.display(), bytes as f64 / 1_048_576.0);
    // Scanned, the commit's message too
    let scanner = scanner(None)?;
    let report = scanner.path(&out)?;
    let message = format!("Huragok {version}");
    let mut hits: Vec<String> = report.hits.iter().map(ToString::to_string).collect();
    hits.extend(scanner.text(&message).into_iter().map(|(_, rule)| format!("the commit's message: {rule}")));
    if !hits.is_empty() {
        for hit in &hits {
            println!("{hit}");
        }
        return Err(format!("the clean tree isn't clean: {} hit(s). Fix them at the source and commit", hits.len()));
    }
    println!("Scanned: {} text files and {} binaries, nothing private.", report.text, report.binary);
    if test {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        println!("Testing it on its own: cargo test --workspace --locked, built in {}.", build.display());
        let status = Command::new(cargo)
            .current_dir(&out)
            .args(["test", "--workspace", "--locked", "--no-fail-fast"])
            .env("CARGO_TARGET_DIR", &build)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_PROFILE_DEV_DEBUG", "line-tables-only")
            .status()
            .map_err(|error| format!("couldn't run cargo: {error}"))?;
        if !status.success() {
            return Err(format!("the clean tree's tests failed ({status})"));
        }
        println!("The clean tree builds and its tests pass on their own.");
    }
    if commit {
        let time: i64 = String::from_utf8_lossy(
            &Command::new("git").current_dir(&root).args(["log", "-1", "--format=%ct", &source]).output().map_err(|error| error.to_string())?.stdout,
        )
        .trim()
        .parse()
        .map_err(|_| "couldn't read the commit's time".to_string())?;
        match clean::commit(&root, &sorted.kept, &message, time, &source, &index)? {
            clean::Committed::Made(hash) => println!("Committed {hash} on {} (\"{message}\"), made from {source}.", clean::BRANCH),
            clean::Committed::Same(hash) => println!("{} already holds this tree: {hash}.", clean::BRANCH),
        }
    }
    Ok(())
}

/// `cargo xtask build`: the program for release, nothing of this computer's in it, scanned.
fn build_command(args: &[String]) -> Result<(), String> {
    let locked = match args {
        [] => false,
        [flag] if flag == "--locked" => true,
        [other, ..] => return Err(format!("build doesn't take {other}\n\n{HELP}")),
    };
    let root = root();
    let program = build(&root, &target_dir(&root).join("package"), locked)?;
    println!("Built {}.", program.display());
    Ok(())
}

/// Builds the program for release in `target` (a folder of its own: the flags would otherwise rebuild everything in
/// `target/release` each time) with every folder the build reads or writes remapped (`xtask::remap`), on Windows
/// with the C runtime linked in, then scans it; where it is.
fn build(root: &Path, target: &Path, locked: bool) -> Result<PathBuf, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let (cargo_home, rustup_home) = remap::homes()?;
    let places = remap::places(&cargo_home, &rustup_home, root, target);
    // CARGO_ENCODED_RUSTFLAGS wins over every other source of flags (.cargo/config.toml's, RUSTFLAGS): the C runtime
    // goes in with the remaps
    let rust = remap::rust_flags(&places, cfg!(windows)).join("\u{1f}");
    let c = remap::c_flags(&places, cfg!(target_env = "msvc"))?;
    let mut command = Command::new(cargo);
    command
        .current_dir(root)
        .args(["build", "--release", "--package", "huragok", "--bin", "huragok"])
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_ENCODED_RUSTFLAGS", rust)
        .env("CFLAGS", &c)
        .env("CXXFLAGS", &c);
    if locked {
        command.arg("--locked");
    }
    println!("Building huragok {VERSION} for release in {}, every folder of this computer's remapped.", target.display());
    let status = command.status().map_err(|error| format!("couldn't run cargo: {error}"))?;
    if !status.success() {
        return Err(format!("the build failed ({status})"));
    }
    let program = target.join("release").join(if cfg!(windows) { "huragok.exe" } else { "huragok" });
    scan_program(&program, &places)?;
    Ok(program)
}

/// A program scanned for anything private (`xtask::scan`, with the private list, and this computer's own name, user
/// and `places`), once the scan is seen to find a path planted in the program's own bytes.
fn scan_program(program: &Path, places: &[remap::Place]) -> Result<(), String> {
    let bytes = std::fs::read(program).map_err(|error| format!("couldn't read {}: {error}", program.display()))?;
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok();
    let computer = std::env::var(if cfg!(windows) { "COMPUTERNAME" } else { "HOSTNAME" }).ok();
    let (private, source) = scan::private_list(&root(), None)?;
    let mut scanner = scan::Scanner::new(&private, &source)?;
    scanner.add(&remap::needles(places, user.as_deref(), computer.as_deref()), "this computer's names and folders")?;
    // The scan is believed once it finds what was planted in the same bytes (the end of them: the whole is next)
    let tail = bytes.len().saturating_sub(1 << 16);
    let mut planted = bytes[tail..].to_vec();
    planted.extend(remap::planted(user.as_deref().unwrap_or_default()));
    let found = scanner.binary(&planted);
    if !found.iter().any(|(place, _)| matches!(place, scan::Place::Offset(at) if *at >= bytes.len() - tail)) {
        return Err(format!("the scan didn't find a path planted in {}'s bytes: its word on the program can't be trusted", program.display()));
    }
    let hits = scanner.binary(&bytes);
    // On GitHub's builders the program is the public tree's, built on a machine that's nobody's: a public rule's find
    // is shown there, to be judged (`scan::around`); never the private list's, never on a computer of ours
    let on_github = std::env::var("GITHUB_ACTIONS").is_ok_and(|value| value == "true");
    for (place, rule) in &hits {
        println!("{}", scan::Hit { file: program.display().to_string(), place: place.clone(), rule: rule.clone() });
        if let scan::Place::Offset(at) = place
            && on_github
            && scan::is_public(rule)
        {
            println!("  around it (GitHub's builder): {}", scan::around(&bytes, *at));
        }
    }
    if !hits.is_empty() {
        return Err(format!("{} holds {} private thing(s): it's never to be handed over", program.display(), hits.len()));
    }
    println!(
        "Scanned {} ({:.1} MB): the scan found a path planted in its bytes, and nothing private in them.",
        program.display(),
        bytes.len() as f64 / 1_048_576.0
    );
    Ok(())
}

/// The program answers `huragok version` with this workspace's version, within a minute. (`version`, the word, which
/// every build answers: until 2 December 2026 the program's option parser refused `--version`.)
fn says_its_version(binary: &Path) -> Result<(), String> {
    let mut child = Command::new(binary)
        .arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("couldn't run {}: {error}", binary.display()))?;
    let began = Instant::now();
    while child.try_wait().map_err(|error| error.to_string())?.is_none() {
        if began.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            return Err(format!("{} didn't answer `version` within a minute", binary.display()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let ran = child.wait_with_output().map_err(|error| error.to_string())?;
    let said = String::from_utf8_lossy(&ran.stdout).trim().to_string();
    if ran.status.success() && said == format!("huragok {VERSION}") {
        Ok(())
    } else {
        Err(format!("{} says \"{said}\" ({}), not \"huragok {VERSION}\": is it this workspace's build?", binary.display(), ran.status))
    }
}

/// The archives' time: `SOURCE_DATE_EPOCH`, else the last commit's, else now.
fn stamp(root: &Path) -> i64 {
    let given = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|text| text.trim().parse().ok());
    given
        .or_else(|| {
            let ran = Command::new("git").current_dir(root).args(["log", "-1", "--format=%ct"]).stderr(Stdio::null()).output().ok()?;
            String::from_utf8_lossy(&ran.stdout).trim().parse().ok()
        })
        .unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
        })
}
