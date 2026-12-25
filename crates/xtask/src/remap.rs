//! `cargo xtask build`: the program built for release with nothing of the computer that built it inside.
//!
//! Decided 2026-12-16 and 2026-12-17: no private path in a built program. A plain release build carries its builder's
//! folders: Rust records source paths for panic messages (Cargo's registry, the toolchain, the workspace, code
//! generated in the target folder), and C code in dependencies (libsqlite3-sys, zstd-sys, ring) records its own through
//! `__FILE__`, which Rust's remapping doesn't reach. So:
//!
//! - **Rust's paths** are rewritten with `--remap-path-prefix`, each folder to a neutral name ([`places`]);
//! - **C's** with MSVC's `/d1trimfile:` (cl.exe), or `-ffile-prefix-map` (clang and gcc), through `CFLAGS`;
//! - every spelling of each folder (a drive letter is `S:` from a shell and `s:` from an editor);
//! - on Windows the C runtime linked in (`+crt-static`, which `CARGO_ENCODED_RUSTFLAGS` would otherwise drop);
//! - **then the program is scanned** ([`crate::scan`], the private list and this computer's own names and folders
//!   added: [`needles`]), after the scan is shown to find a string planted in the same program's bytes.
//!
//! Release builds are made on GitHub's builders (`.github/workflows/ci.yml`), whose folders aren't anyone's; this is
//! for one made on a computer of ours, to test with or to hand over.

use std::path::{Path, PathBuf};

/// A folder that can show up in the program, and the neutral name it gets instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The folder, as the build sees it.
    pub folder: String,
    /// What the program says instead.
    pub becomes: &'static str,
}

/// The folders a build reads from or writes to: Cargo's home (the registry's sources), rustup's (the toolchain), the
/// workspace, Cargo's target folder. Later ones win where one holds another (rustc applies the last that matches).
pub fn places(cargo_home: &Path, rustup_home: &Path, workspace: &Path, target: &Path) -> Vec<Place> {
    let folder = |path: &Path| path.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    vec![
        Place { folder: folder(cargo_home), becomes: "cargo" },
        Place { folder: folder(rustup_home), becomes: "rustup" },
        Place { folder: folder(workspace), becomes: "huragok" },
        Place { folder: folder(target), becomes: "target" },
    ]
}

/// Cargo's home and rustup's: `CARGO_HOME` and `RUSTUP_HOME`, else `.cargo` and `.rustup` in the user's home.
pub fn homes() -> Result<(PathBuf, PathBuf), String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let named = |variable: &str, folder: &str| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(folder)))
            .ok_or_else(|| format!("neither {variable} nor the user's home is set"))
    };
    Ok((named("CARGO_HOME", ".cargo")?, named("RUSTUP_HOME", ".rustup")?))
}

/// Each way a folder may be spelled: as it is, and with its drive letter in the other case.
pub fn spellings(folder: &str) -> Vec<String> {
    let mut spelled = vec![folder.to_string()];
    let mut chars = folder.chars();
    if let (Some(letter), Some(':')) = (chars.next(), chars.next())
        && letter.is_ascii_alphabetic()
    {
        let other = if letter.is_ascii_uppercase() { letter.to_ascii_lowercase() } else { letter.to_ascii_uppercase() };
        spelled.push(format!("{other}{}", &folder[1..]));
    }
    spelled
}

/// The flags for rustc: the C runtime linked in when `static_crt` (Windows), and each place's spellings remapped.
pub fn rust_flags(places: &[Place], static_crt: bool) -> Vec<String> {
    let mut flags = Vec::new();
    if static_crt {
        flags.push("-Ctarget-feature=+crt-static".to_string());
    }
    for place in places {
        for spelled in spellings(&place.folder) {
            flags.push(format!("--remap-path-prefix={spelled}={}", place.becomes));
        }
    }
    flags
}

/// The flags for the C compiler, one string for `CFLAGS`: cl.exe's `/d1trimfile:` when `msvc` (it cuts the folder
/// off), else `-ffile-prefix-map`. A folder with a space can't be carried in `CFLAGS`, so it's refused.
pub fn c_flags(places: &[Place], msvc: bool) -> Result<String, String> {
    let mut flags = Vec::new();
    for place in places {
        if place.folder.contains(char::is_whitespace) {
            return Err(format!("{} has a space in it, which CFLAGS can't carry: build from a folder without one", place.folder));
        }
        for spelled in spellings(&place.folder) {
            let separator = if spelled.contains('\\') { '\\' } else { '/' };
            flags.push(if msvc { format!("/d1trimfile:{spelled}{separator}") } else { format!("-ffile-prefix-map={spelled}={}", place.becomes) });
        }
    }
    Ok(flags.join(" "))
}

/// More patterns for the scan, in the private list's form: each place without its drive letter (either slash), the
/// user's folder by name and the computer's name. Matched as written (escaped), without regard to case.
pub fn needles(places: &[Place], user: Option<&str>, computer: Option<&str>) -> String {
    let mut lines = Vec::new();
    for place in places {
        let rest = match place.folder.as_bytes() {
            [letter, b':', ..] if letter.is_ascii_alphabetic() => &place.folder[2..],
            _ => place.folder.as_str(),
        };
        if rest.trim_matches(['\\', '/']).is_empty() {
            continue;
        }
        lines.push(regex::escape(rest));
        lines.push(regex::escape(&rest.replace('\\', "/")));
    }
    if let Some(user) = user.filter(|user| !user.is_empty()) {
        lines.push(format!(r"(?:\\|/)Users(?:\\|/){}\b", regex::escape(user)));
        lines.push(format!(r"/home/{}\b", regex::escape(user)));
    }
    if let Some(computer) = computer.filter(|computer| !computer.is_empty()) {
        lines.push(format!(r"\b{}\b", regex::escape(computer)));
    }
    lines.dedup();
    lines.join("\n")
}

/// A string to plant in a copy of the program, which the scan must find there before its verdict on the program is
/// believed: a registry path in this computer's own user folder.
pub fn planted(user: &str) -> Vec<u8> {
    let user = if user.is_empty() { "planted" } else { user };
    let mut bytes = b"\0".to_vec();
    bytes.extend_from_slice(format!("C:\\{}\\{user}\\.cargo\\registry\\src\\planted.rs", "Users").as_bytes());
    bytes.push(0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> Vec<Place> {
        places(Path::new(r"C:\Users\x\.cargo"), Path::new(r"C:\Users\x\.rustup\"), Path::new(r"D:\Work\huragok"), Path::new("D:/Work/huragok/target"))
    }

    #[test]
    fn every_spelling_of_each_folder_is_remapped_the_target_last() {
        let flags = rust_flags(&here(), true);
        assert_eq!(flags[0], "-Ctarget-feature=+crt-static");
        assert!(flags.contains(&r"--remap-path-prefix=C:\Users\x\.cargo=cargo".to_string()));
        assert!(flags.contains(&r"--remap-path-prefix=c:\Users\x\.cargo=cargo".to_string()));
        assert!(flags.contains(&r"--remap-path-prefix=C:\Users\x\.rustup=rustup".to_string()), "no trailing slash");
        assert_eq!(flags.last().unwrap(), "--remap-path-prefix=d:/Work/huragok/target=target");
        assert!(!rust_flags(&here(), false).iter().any(|flag| flag.contains("crt-static")));
    }

    #[test]
    fn c_is_trimmed_by_cl_or_mapped_by_clang_and_a_space_is_refused() {
        let msvc = c_flags(&here(), true).unwrap();
        assert!(msvc.starts_with(r"/d1trimfile:C:\Users\x\.cargo\ /d1trimfile:c:\Users\x\.cargo\ "), "{msvc}");
        assert!(msvc.contains("/d1trimfile:D:/Work/huragok/target/"));
        let unix = c_flags(&places(Path::new("/home/x/.cargo"), Path::new("/home/x/.rustup"), Path::new("/w/h"), Path::new("/w/h/target")), false).unwrap();
        assert_eq!(unix, "-ffile-prefix-map=/home/x/.cargo=cargo -ffile-prefix-map=/home/x/.rustup=rustup -ffile-prefix-map=/w/h=huragok -ffile-prefix-map=/w/h/target=target");
        let spaced = places(Path::new(r"C:\Users\x\My Builds\.cargo"), Path::new("x"), Path::new("y"), Path::new("z"));
        assert!(c_flags(&spaced, true).unwrap_err().contains("has a space in it"));
    }

    #[test]
    fn the_scan_gets_this_computers_folders_user_and_name() {
        let needles = needles(&here(), Some("x"), Some("BUILD-PC"));
        let scanner = crate::scan::Scanner::new(&needles, "this computer").unwrap();
        let hits = |text: &str| scanner.binary(format!("\0{text}\0").as_bytes()).len();
        assert_eq!(hits(r"at C:\Work\huragok\crates\a.rs"), 1, "the workspace on any drive, a made-up one's too");
        assert_eq!(hits("/Work/huragok/target/release/build/x/out/a.rs"), 2, "the workspace, and the target in it");
        assert_eq!(hits("made on build-pc"), 1);
        assert_eq!(hits("nothing here at all"), 0);
        // The planted string is found, by the public rules alone
        assert_eq!(crate::scan::Scanner::public().binary(&planted("someone")).len(), 1);
    }
}
