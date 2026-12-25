//! `SHA256SUMS.txt`: one line per release file, as `sha256sum` writes them (`<sha256>  <name>`), sorted by name, so
//! `sha256sum -c SHA256SUMS.txt` (Linux) or `shasum -a 256 -c SHA256SUMS.txt` (macOS) checks a download. The updater
//! needs none of it: GitHub lists each file's SHA-256 itself, and the updater checks that.

use std::path::Path;

use sha2::{Digest, Sha256};

use crate::asset;

/// The SHA-256 of `bytes`, in hex.
pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One line: `<sha256>  <name>`.
pub fn line(name: &str, bytes: &[u8]) -> String {
    format!("{}  {name}\n", hex(bytes))
}

/// Writes `SHA256SUMS.txt` in `folder` for `version`'s release files there (any other version's left out); its text.
pub fn write(folder: &Path, version: &str) -> Result<String, String> {
    let mut names: Vec<String> = asset::SYSTEMS.iter().map(|system| asset::name(version, *system)).collect();
    names.sort();
    let mut text = String::new();
    for name in names {
        let path = folder.join(&name);
        if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
            text.push_str(&line(&name, &bytes));
        }
    }
    if text.is_empty() {
        return Err(format!("{} holds no release file of Huragok {version}", folder.display()));
    }
    let path = folder.join(asset::SUMS);
    std::fs::write(&path, &text).map_err(|error| format!("couldn't write {}: {error}", path.display()))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use updates::System;

    #[test]
    fn a_line_is_as_sha256sum_writes_it() {
        assert_eq!(line("x", b"hello"), "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824  x\n");
    }

    #[test]
    fn the_sums_are_this_versions_files_sorted() {
        let folder = crate::tests::folder("sums");
        assert!(write(&folder, "0.8.0").unwrap_err().contains("holds no release file of Huragok 0.8.0"));
        for (version, system, bytes) in [("0.8.0", System::Windows, &b"exe"[..]), ("0.8.0", System::Linux, b"tgz"), ("0.7.9", System::MacOs, b"old")] {
            std::fs::write(folder.join(asset::name(version, system)), bytes).unwrap();
        }
        std::fs::write(folder.join("notes.md"), b"not a release file").unwrap();
        let text = write(&folder, "0.8.0").unwrap();
        assert_eq!(text, format!("{}{}", line("huragok-0.8.0-linux-x64.tar.gz", b"tgz"), line("huragok-0.8.0-windows-x64.exe", b"exe")));
        assert_eq!(std::fs::read_to_string(folder.join("SHA256SUMS.txt")).unwrap(), text);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
