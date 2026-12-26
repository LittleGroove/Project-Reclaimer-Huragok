// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's release files (D25), made and checked: `cargo xtask package` (docs/releasing.md).
//!
//! One file per system in its usual form, named for the updater (`updates::target`) to tell them apart, and the sums:
//!
//! | System | File | Inside |
//! |---|---|---|
//! | Windows x64 | `huragok-<version>-windows-x64.exe` | the program itself |
//! | macOS, Apple Silicon | `huragok-<version>-macos-arm64.zip` | `Huragok.app` (D19), signed ad hoc on a Mac ([`app`]) |
//! | Linux x64 | `huragok-<version>-linux-x64.tar.gz` | `huragok`, its run bit in the archive |
//! | | `SHA256SUMS.txt` | a line per file, as `sha256sum` writes them |
//!
//! **Every file is read back by the updater's own code before it's kept:** `updates::target::asset_for` must take it,
//! and only it, for its system out of a release holding all three and the sums, and `updates::unpack::unpack` must
//! take the same program out of it (on the Mac, the same `Info.plist` too). A release made here is one the updater
//! installs.
//!
//! **The program is checked before it's packed:** one for the file's system and CPU (Windows' PE, a Mach-O, an ELF),
//! and on Windows one that carries its version for Explorer (`crates/huragok/build.rs`) and needs no C runtime DLL a
//! fresh Windows may lack (built with `+crt-static`, as `cargo xtask package` and CI build it).
//!
//! **The program's icon** is drawn here too, apart from packaging: `cargo xtask icon` ([`icon`], where the mark's look
//! is set) writes the files the build carries, which are committed.
//!
//! **NOTICE's list of crates** too: `cargo xtask notice` ([`notice`]) writes the crates by other people the program is
//! compiled from, by licence, from Cargo.lock, and the licence texts of each that the program carries ([`licences`]).
//!
//! **Nothing private in what's published or built:** `cargo xtask scan` ([`scan`]) looks through files, folders,
//! programs and release files for drive paths, user folders, home-network addresses, email addresses and the words
//! only this workspace knows; `cargo xtask clean-tree` ([`clean`]) makes the tree that's published from this
//! repository's committed files by rules, scans it, tests it, and can commit it on a local branch with no history.

#![warn(missing_docs)]

pub mod app;
pub mod archive;
pub mod asset;
pub mod clean;
pub mod icon;
pub mod inspect;
pub mod licences;
pub mod notice;
pub mod remap;
pub mod scan;
pub mod sums;

use std::path::{Path, PathBuf};

use updates::{Asset, Release, System};

/// What to package.
#[derive(Clone, Debug)]
pub struct Spec<'a> {
    /// The system the file is for.
    pub system: System,
    /// The program, as built.
    pub program: &'a [u8],
    /// Its version (the workspace's).
    pub version: &'a str,
    /// The folder the file goes in.
    pub out: &'a Path,
    /// The archives' times: seconds since 1970 (`SOURCE_DATE_EPOCH`).
    pub time: i64,
    /// The Mac's app signed ad hoc (`codesign`: on a Mac only).
    pub sign: bool,
    /// A structural test: any program goes in unchecked (the Mac's app around Linux's program, off a Mac), read back
    /// as the program it is. Never a release's file.
    pub layout_test: bool,
}

/// A file made.
#[derive(Clone, Debug)]
pub struct Made {
    /// Its name.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
    /// Its SHA-256, in hex.
    pub sha256: String,
    /// What's worth saying about it (not signed, …).
    pub notes: Vec<String>,
}

/// Makes `spec.system`'s release file in `spec.out`, read back by the updater first; what was made.
pub fn package(spec: &Spec) -> Result<Made, String> {
    let name = asset::name(spec.version, spec.system);
    let reads_as = if spec.layout_test {
        inspect::identify(spec.program).map_or(spec.system, |(system, _)| system)
    } else {
        check(spec.program, spec.system, spec.version)?;
        spec.system
    };
    std::fs::create_dir_all(spec.out).map_err(|error| format!("couldn't make {}: {error}", spec.out.display()))?;
    let mut notes = Vec::new();
    let packed = match spec.system {
        System::Windows => Packed { file: spec.program.to_vec(), program: spec.program.to_vec(), plist: None, app: None },
        System::Linux => Packed {
            file: archive::tar_gz(asset::LINUX_PROGRAM, spec.program, 0o755, spec.time)
                .map_err(|error| format!("couldn't write the .tar.gz: {error}"))?,
            program: spec.program.to_vec(),
            plist: None,
            app: None,
        },
        System::MacOs => {
            let stage = spec.out.join(format!(".stage-{}", std::process::id()));
            let packed = mac(spec, &stage, &mut notes);
            let _ = std::fs::remove_dir_all(&stage);
            packed?
        }
    };
    read_back(&name, &packed, spec, reads_as)?;
    let path = spec.out.join(&name);
    std::fs::write(&path, &packed.file).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
    Ok(Made { name, path, size: packed.file.len() as u64, sha256: sums::hex(&packed.file), notes })
}

/// A file's bytes, and what the updater must take out of it.
struct Packed {
    file: Vec<u8>,
    program: Vec<u8>,
    plist: Option<Vec<u8>>,
    /// The Mac's app, every file of it as signed: the updater puts it in whole (`updates::swap::put_app`).
    app: Option<Vec<updates::swap::AppFile>>,
}

/// The app laid out in `stage`, signed when asked, zipped.
fn mac(spec: &Spec, stage: &Path, notes: &mut Vec<String>) -> Result<Packed, String> {
    let failed = |error: std::io::Error| format!("couldn't lay out the app in {}: {error}", stage.display());
    let app = app::lay_out(stage, spec.program, spec.version).map_err(failed)?;
    if spec.sign {
        app::sign(&app)?;
    } else {
        notes.push("the app isn't signed (codesign is a Mac's): Apple Silicon won't open it as it is".to_string());
    }
    // As signed: the signature is written into the program
    let program = std::fs::read(app.join(app::PROGRAM)).map_err(failed)?;
    let plist = std::fs::read(app.join(app::PLIST)).map_err(failed)?;
    let file = archive::zip(&app::entries(&app).map_err(failed)?, spec.time)?;
    // As the updater and installing read an app: every file of it, its seal's included
    let whole = updates::swap::read_app(&app).map_err(failed)?;
    Ok(Packed { file, program, plist: Some(plist), app: Some(whole) })
}

/// `program` is one for `system`'s file: that system's and its CPU's, and on Windows carrying `version` for Explorer
/// and needing no C runtime DLL.
pub fn check(program: &[u8], system: System, version: &str) -> Result<(), String> {
    let target = asset::target(system);
    match inspect::identify(program) {
        None => return Err("that isn't a Windows, macOS or Linux program".to_string()),
        Some((found, _)) if found != system => {
            return Err(format!("that's a {} program, and this is {}'s file", found.name(), system.name()));
        }
        Some((_, cpu)) if cpu != Some(target.cpu) => {
            return Err(format!("that program is for {}, and this is {}'s file", cpu.map_or("another CPU", |cpu| cpu.name()), target.said()));
        }
        Some(_) => {}
    }
    if system == System::Windows {
        if !inspect::has_version_info(program, version) {
            return Err(format!("the program doesn't carry version {version} for Explorer (crates/huragok/build.rs puts it in)"));
        }
        if inspect::needs_c_runtime_dll(program) {
            return Err("the program needs VCRUNTIME140.dll, which a fresh Windows may not have: build it with -C \
                        target-feature=+crt-static (cargo xtask package does)"
                .to_string());
        }
    }
    Ok(())
}

/// The updater takes this file for its system, and the same program out of it.
fn read_back(name: &str, packed: &Packed, spec: &Spec, reads_as: System) -> Result<(), String> {
    let release = release_of(spec.version);
    let target = asset::target(spec.system);
    let chosen = updates::target::asset_for(&release, target).map_err(|why| format!("the updater takes no file: {why}"))?;
    if chosen.name != name {
        return Err(format!("the updater would take {} on {}, not {name}", chosen.name, target.said()));
    }
    let unpacked = updates::unpack::unpack(name, &packed.file, reads_as).map_err(|why| format!("the updater can't read {name}: {why}"))?;
    if unpacked.program != packed.program {
        return Err(format!("the program the updater takes out of {name} isn't the one put in"));
    }
    if unpacked.info_plist != packed.plist {
        return Err(format!("the Info.plist the updater takes out of {name} isn't the app's"));
    }
    // The app whole, as the updater puts it in: every file as it was signed (a file missing or changed breaks its
    // seal on the Mac it's put on). Modes aside: a Windows build of xtask reads none
    let places = |app: &Option<Vec<updates::swap::AppFile>>| app.as_ref().map(|files| files.iter().map(|file| (file.path.clone(), file.bytes.clone())).collect::<Vec<_>>());
    if places(&unpacked.app) != places(&packed.app) {
        return Err(format!("the app the updater takes out of {name} isn't the app, every file of it as it was signed"));
    }
    Ok(())
}

/// A release of `version` as GitHub lists it: the three files and the sums.
pub fn release_of(version: &str) -> Release {
    let names = asset::SYSTEMS.iter().map(|system| asset::name(version, *system)).chain([asset::SUMS.to_string()]);
    Release {
        version: version.to_string(),
        page: String::new(),
        notes: String::new(),
        beta: updates::version::is_prerelease(version).unwrap_or(true),
        published: None,
        assets: names.map(|name| Asset { url: format!("https://example.invalid/{name}"), name, size: None, digest: None }).collect(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Cursor, Read};
    use std::path::PathBuf;

    use super::*;
    use crate::inspect::fake;

    /// A folder of a test's own, empty.
    pub(crate) fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join("huragok-xtask-tests").join(format!("{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    const VERSION: &str = "0.8.0-beta.1";
    const TIME: i64 = 1_796_236_204;

    fn spec<'a>(system: System, program: &'a [u8], out: &'a Path) -> Spec<'a> {
        Spec { system, program, version: VERSION, out, time: TIME, sign: false, layout_test: false }
    }

    #[test]
    fn each_systems_file_is_made_and_read_back_by_the_updater() {
        let out = folder("each");
        let windows = fake::pe(0x8664, Some(VERSION));
        let made = package(&spec(System::Windows, &windows, &out)).unwrap();
        assert_eq!(made.name, "huragok-0.8.0-beta.1-windows-x64.exe");
        assert_eq!(std::fs::read(&made.path).unwrap(), windows, "the bare exe, as it is");
        assert_eq!((made.size, made.sha256.as_str()), (windows.len() as u64, sums::hex(&windows).as_str()));

        let linux = fake::elf(62);
        let made = package(&spec(System::Linux, &linux, &out)).unwrap();
        assert_eq!(made.name, "huragok-0.8.0-beta.1-linux-x64.tar.gz");
        let packed = std::fs::read(&made.path).unwrap();
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&packed[..]));
        let entry = archive.entries().unwrap().next().unwrap().unwrap();
        assert_eq!((entry.path().unwrap().to_str(), entry.header().mode().unwrap()), (Some("huragok"), 0o755));

        let mac = fake::macho(0x0100_000c);
        let made = package(&spec(System::MacOs, &mac, &out)).unwrap();
        assert_eq!(made.name, "huragok-0.8.0-beta.1-macos-arm64.zip");
        assert_eq!(made.notes.len(), 1, "unsigned, and said");
        let mut zip = zip::ZipArchive::new(Cursor::new(std::fs::read(&made.path).unwrap())).unwrap();
        let mut program = zip.by_name("Huragok.app/Contents/MacOS/huragok").unwrap();
        assert_eq!(program.unix_mode(), Some(0o100_755));
        let mut inside = Vec::new();
        program.read_to_end(&mut inside).unwrap();
        assert_eq!(inside, mac);
        drop(program);
        let mut plist = String::new();
        zip.by_name("Huragok.app/Contents/Info.plist").unwrap().read_to_string(&mut plist).unwrap();
        assert_eq!(plist, install::program::info_plist(VERSION));
        assert!(!out.join(format!(".stage-{}", std::process::id())).exists(), "the staged app is gone");

        let listed: Vec<String> = {
            let mut names: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        assert_eq!(listed, ["huragok-0.8.0-beta.1-linux-x64.tar.gz", "huragok-0.8.0-beta.1-macos-arm64.zip", "huragok-0.8.0-beta.1-windows-x64.exe"]);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_program_for_another_system_or_cpu_or_without_its_windows_resources_is_refused() {
        let out = folder("refused");
        let refused = |system: System, program: Vec<u8>| package(&spec(system, &program, &out)).unwrap_err();
        assert_eq!(refused(System::Linux, fake::pe(0x8664, Some(VERSION))), "that's a Windows program, and this is Linux's file");
        assert_eq!(refused(System::MacOs, fake::elf(62)), "that's a Linux program, and this is macOS's file");
        assert_eq!(refused(System::MacOs, fake::macho(0x0100_0007)), "that program is for x64, and this is macOS arm64's file");
        assert_eq!(refused(System::Linux, fake::elf(183)), "that program is for arm64, and this is Linux x64's file");
        assert_eq!(refused(System::Windows, b"<html>not a program</html>".to_vec()), "that isn't a Windows, macOS or Linux program");
        assert!(refused(System::Windows, fake::pe(0x8664, None)).contains("doesn't carry version 0.8.0-beta.1 for Explorer"));
        assert!(refused(System::Windows, fake::pe(0x8664, Some("0.8.0-beta.0"))).contains("doesn't carry version 0.8.0-beta.1"));
        let mut dynamic = fake::pe(0x8664, Some(VERSION));
        dynamic.extend(b"VCRUNTIME140.dll\0");
        assert!(refused(System::Windows, dynamic).contains("needs VCRUNTIME140.dll"));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "nothing written");
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_layout_test_lays_the_app_out_around_any_program_read_back_as_its_own() {
        let out = folder("layout");
        let linux = fake::elf(62);
        let made = package(&Spec { layout_test: true, ..spec(System::MacOs, &linux, &out) }).unwrap();
        assert_eq!(made.name, "huragok-0.8.0-beta.1-macos-arm64.zip");
        let unpacked = updates::unpack::unpack(&made.name, &std::fs::read(&made.path).unwrap(), System::Linux).unwrap();
        assert_eq!(unpacked.program, linux);
        assert_eq!(unpacked.info_plist.as_deref(), Some(install::program::info_plist(VERSION).as_bytes()));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_release_lists_the_three_files_and_the_sums_as_a_beta_or_not() {
        let release = release_of(VERSION);
        assert!(release.beta);
        assert_eq!(release.assets.len(), 4);
        assert!(!release_of("0.8.0").beta);
    }
}
