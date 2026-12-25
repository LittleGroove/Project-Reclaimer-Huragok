//! The program out of a release's file (D25), checked before anything changes: the bare `huragok.exe` as it is; the
//! Mac's `Huragok.app` from its `.zip` (the program, `Contents/MacOS/huragok`, and its `Info.plist`); Linux's
//! `huragok` from its `.tar.gz`. Each must be a program for its system (Windows' `MZ`, a Mach-O, an ELF), or it's
//! refused as not what it says.
//!
//! Only the files named are read out, into memory, never written where the archive says: a name in an archive never
//! becomes a path here. A zip's stored and deflated files and a tar's plain, GNU long-name and pax entries are read;
//! anything else in an archive is passed over.

use std::io::Read;

use crate::target::System;

/// The most a program may unpack to (a zip bomb stops here).
pub const MOST_UNPACKED: u64 = 300_000_000;

/// What a release's file holds for this system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    /// The program.
    pub program: Vec<u8>,
    /// The Mac's app's `Info.plist`, when the zip has one.
    pub info_plist: Option<Vec<u8>>,
}

/// The program in `bytes`, a file called `name` from a release, for `system`.
pub fn unpack(name: &str, bytes: &[u8], system: System) -> Result<Unpacked, String> {
    let lower = name.to_lowercase();
    let unpacked = if lower.ends_with(".zip") {
        from_zip(bytes)?
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Unpacked { program: from_tar_gz(bytes)?, info_plist: None }
    } else {
        Unpacked { program: bytes.to_vec(), info_plist: None }
    };
    if !runs_on(&unpacked.program, system) {
        return Err(format!("{name} isn't a program for {}; nothing was changed", system.name()));
    }
    Ok(unpacked)
}

/// Whether `program` is one `system` runs, by its first bytes.
pub fn runs_on(program: &[u8], system: System) -> bool {
    let start = |magic: &[u8]| program.len() > 64 && program.starts_with(magic);
    match system {
        System::Windows => start(b"MZ"),
        System::Linux => start(b"\x7fELF"),
        // 64-bit Mach-O (little-endian), or a universal one
        System::MacOs => start(&[0xcf, 0xfa, 0xed, 0xfe]) || start(&[0xca, 0xfe, 0xba, 0xbe]),
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// One file in a zip, as its central directory lists it.
struct Entry {
    name: String,
    method: usize,
    crc: u32,
    packed: u64,
    size: u64,
    local: usize,
}

fn zip_entries(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let broken = || "the download isn't a zip file; nothing was changed".to_string();
    // The end of the central directory: 22 bytes and a comment of up to 64 KiB, at the end
    let from = bytes.len().saturating_sub(22 + 65_535);
    let end = (from..bytes.len().saturating_sub(21)).rev().find(|at| u32_at(bytes, *at) == Some(0x0605_4b50)).ok_or_else(broken)?;
    let count = u16_at(bytes, end + 10).ok_or_else(broken)?;
    let mut at = u32_at(bytes, end + 16).ok_or_else(broken)? as usize;
    if count == 0xffff || at == 0xffff_ffff {
        return Err("the download is a zip too large to read (zip64); nothing was changed".to_string());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(bytes, at) != Some(0x0201_4b50) {
            return Err(broken());
        }
        let method = u16_at(bytes, at + 10).ok_or_else(broken)?;
        let crc = u32_at(bytes, at + 16).ok_or_else(broken)?;
        let packed = u64::from(u32_at(bytes, at + 20).ok_or_else(broken)?);
        let size = u64::from(u32_at(bytes, at + 24).ok_or_else(broken)?);
        let name_len = u16_at(bytes, at + 28).ok_or_else(broken)?;
        let extra_len = u16_at(bytes, at + 30).ok_or_else(broken)?;
        let comment_len = u16_at(bytes, at + 32).ok_or_else(broken)?;
        let local = u32_at(bytes, at + 42).ok_or_else(broken)? as usize;
        let name = bytes.get(at + 46..at + 46 + name_len).ok_or_else(broken)?;
        entries.push(Entry { name: String::from_utf8_lossy(name).replace('\\', "/"), method, crc, packed, size, local });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

fn zip_read(bytes: &[u8], entry: &Entry) -> Result<Vec<u8>, String> {
    let broken = || format!("{} in the download can't be read; nothing was changed", entry.name);
    if entry.size > MOST_UNPACKED || entry.packed == 0xffff_ffff {
        return Err(format!("{} in the download is too large; nothing was changed", entry.name));
    }
    if u32_at(bytes, entry.local) != Some(0x0403_4b50) {
        return Err(broken());
    }
    let name_len = u16_at(bytes, entry.local + 26).ok_or_else(broken)?;
    let extra_len = u16_at(bytes, entry.local + 28).ok_or_else(broken)?;
    let start = entry.local + 30 + name_len + extra_len;
    let packed = bytes.get(start..start + entry.packed as usize).ok_or_else(broken)?;
    let data = match entry.method {
        0 => packed.to_vec(),
        8 => {
            let mut out = Vec::with_capacity(entry.size as usize);
            flate2::read::DeflateDecoder::new(packed).take(MOST_UNPACKED + 1).read_to_end(&mut out).map_err(|_| broken())?;
            out
        }
        other => return Err(format!("{} in the download is packed a way Huragok can't read ({other}); nothing was changed", entry.name)),
    };
    let mut crc = flate2::Crc::new();
    crc.update(&data);
    if data.len() as u64 != entry.size || crc.sum() != entry.crc {
        return Err(format!("{} in the download is damaged; nothing was changed", entry.name));
    }
    Ok(data)
}

/// The app in a zip: `…Huragok.app/Contents/MacOS/huragok`, and its `Info.plist`.
fn from_zip(bytes: &[u8]) -> Result<Unpacked, String> {
    let entries = zip_entries(bytes)?;
    let in_app = |entry: &&Entry, tail: &str| {
        let name = entry.name.trim_start_matches('/');
        name.strip_suffix(tail).is_some_and(|app| {
            let app = app.trim_end_matches('/');
            app.rsplit('/').next().is_some_and(|last| last.to_lowercase().ends_with(".app"))
        })
    };
    let program = entries
        .iter()
        .find(|entry| in_app(entry, "Contents/MacOS/huragok"))
        .ok_or_else(|| "the download has no Huragok.app/Contents/MacOS/huragok in it; nothing was changed".to_string())?;
    let plist = entries.iter().find(|entry| in_app(entry, "Contents/Info.plist"));
    Ok(Unpacked { program: zip_read(bytes, program)?, info_plist: plist.map(|entry| zip_read(bytes, entry)).transpose()? })
}

fn octal(field: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(field).ok()?.trim_matches(|c: char| c == '\0' || c == ' ');
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

fn tar_text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// `huragok` out of a `.tar.gz` (at its top, or in a folder).
fn from_tar_gz(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MOST_UNPACKED + 1)
        .read_to_end(&mut tar)
        .map_err(|_| "the download isn't a .tar.gz file; nothing was changed".to_string())?;
    if tar.len() as u64 > MOST_UNPACKED {
        return Err("the download unpacks to more than Huragok ever is; nothing was changed".to_string());
    }
    let broken = || "the download's .tar.gz is damaged; nothing was changed".to_string();
    let mut at = 0;
    let mut long_name: Option<String> = None;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let size = octal(&header[124..136]).ok_or_else(broken)?;
        let kind = header[156];
        let data_at = at + 512;
        let data = tar.get(data_at..data_at + size as usize).ok_or_else(broken)?;
        let mut name = tar_text(&header[0..100]);
        if &header[257..262] == b"ustar" {
            let prefix = tar_text(&header[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        if let Some(long) = long_name.take() {
            name = long;
        }
        match kind {
            b'L' => long_name = Some(tar_text(data)),
            b'x' => {
                // pax: `<length> path=<name>\n` lines
                let text = String::from_utf8_lossy(data);
                long_name = text.lines().find_map(|line| line.split_once(' ').and_then(|(_, rest)| rest.strip_prefix("path=")).map(str::to_string));
            }
            b'0' | 0 if name.trim_end_matches('/').rsplit('/').next() == Some("huragok") => return Ok(data.to_vec()),
            _ => {}
        }
        at = data_at + (size as usize).div_ceil(512) * 512;
    }
    Err("the download has no huragok in it; nothing was changed".to_string())
}

/// For tests (here and in the crates that run the updater): a release's files as CI makes them.
#[cfg(any(test, feature = "fake"))]
pub mod make {
    use std::io::Write;

    fn crc(data: &[u8]) -> u32 {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        crc.sum()
    }

    /// A zip of `files` (name, contents), each deflated.
    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            packed.write_all(data).unwrap();
            let packed = packed.finish().unwrap();
            let local = out.len() as u32;
            let head = |out: &mut Vec<u8>, central: bool| {
                if central {
                    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
                    out.extend_from_slice(&20u16.to_le_bytes()); // made by
                } else {
                    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
                }
                out.extend_from_slice(&20u16.to_le_bytes()); // needed
                out.extend_from_slice(&0u16.to_le_bytes()); // flags
                out.extend_from_slice(&8u16.to_le_bytes()); // deflated
                out.extend_from_slice(&0u32.to_le_bytes()); // time and date
                out.extend_from_slice(&crc(data).to_le_bytes());
                out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes()); // extra
                if central {
                    out.extend_from_slice(&[0; 6]); // comment, disk, internal attributes
                    out.extend_from_slice(&0u32.to_le_bytes()); // external attributes
                    out.extend_from_slice(&local.to_le_bytes());
                }
                out.extend_from_slice(name.as_bytes());
            };
            head(&mut out, false);
            out.extend_from_slice(&packed);
            head(&mut central, true);
        }
        let at = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// A `.tar.gz` of `files` (name, contents), each with its run bit.
    pub fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, data) in files {
            let mut header = [0u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[100..108].copy_from_slice(b"0000755\0");
            header[108..116].copy_from_slice(b"0001750\0");
            header[116..124].copy_from_slice(b"0001750\0");
            header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
            header[136..148].copy_from_slice(b"00000000000\0");
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            header[148..156].copy_from_slice(b"        ");
            let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            tar.extend_from_slice(&header);
            tar.extend_from_slice(data);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.resize(tar.len() + 1024, 0);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    /// A program for `system` that only looks like one (its first bytes), `words` after them.
    pub fn program(system: crate::target::System, words: &str) -> Vec<u8> {
        let magic: &[u8] = match system {
            crate::target::System::Windows => b"MZ",
            crate::target::System::Linux => b"\x7fELF",
            crate::target::System::MacOs => &[0xcf, 0xfa, 0xed, 0xfe],
        };
        let mut out = magic.to_vec();
        out.extend_from_slice(&[0u8; 80]);
        out.extend_from_slice(words.as_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bare_exe_is_taken_as_it_is_once_its_a_windows_program() {
        let exe = make::program(System::Windows, "0.8.0");
        assert_eq!(unpack("huragok.exe", &exe, System::Windows).unwrap(), Unpacked { program: exe.clone(), info_plist: None });
        let refused = unpack("huragok.exe", b"<html>a page, not a program</html>", System::Windows).unwrap_err();
        assert_eq!(refused, "huragok.exe isn't a program for Windows; nothing was changed");
        assert!(unpack("huragok.exe", &make::program(System::Linux, "x"), System::Windows).is_err());
    }

    #[test]
    fn the_macs_app_comes_out_of_its_zip_with_its_info_plist() {
        let program = make::program(System::MacOs, "0.8.0");
        let zip = make::zip(&[
            ("Huragok.app/Contents/Info.plist", b"<plist>0.8.0</plist>"),
            ("Huragok.app/Contents/MacOS/huragok", &program),
            ("README.txt", b"read me"),
        ]);
        let unpacked = unpack("Huragok-macos-arm64.zip", &zip, System::MacOs).unwrap();
        assert_eq!(unpacked.program, program);
        assert_eq!(unpacked.info_plist.as_deref(), Some(&b"<plist>0.8.0</plist>"[..]));
        let in_a_folder = make::zip(&[("Huragok-0.8.0/Huragok.app/Contents/MacOS/huragok", &program)]);
        assert_eq!(unpack("x.zip", &in_a_folder, System::MacOs).unwrap().info_plist, None);
        let python = make::zip(&[("engine/huragok/__init__.py", b"__version__ = \"0.7.3\"")]);
        assert!(unpack("huragok-0.7.3.zip", &python, System::MacOs).unwrap_err().contains("no Huragok.app/Contents/MacOS/huragok"));
        assert!(unpack("x.zip", b"not a zip at all", System::MacOs).unwrap_err().contains("isn't a zip"));
    }

    #[test]
    fn a_damaged_zip_is_refused_never_half_read() {
        let program = make::program(System::MacOs, "0.8.0");
        let mut zip = make::zip(&[("Huragok.app/Contents/MacOS/huragok", &program)]);
        zip[30 + 34 + 6] ^= 0xff; // in the deflated program, after its local header and name
        assert!(unpack("x.zip", &zip, System::MacOs).is_err());
    }

    #[test]
    fn linuxs_program_comes_out_of_its_tar_gz() {
        let program = make::program(System::Linux, "0.8.0");
        let tgz = make::tar_gz(&[("LICENSE", b"GPL"), ("huragok-0.8.0/huragok", &program)]);
        assert_eq!(unpack("huragok-linux-x64.tar.gz", &tgz, System::Linux).unwrap().program, program);
        let none = make::tar_gz(&[("huragok-stand-in", &program)]);
        assert!(unpack("huragok.tar.gz", &none, System::Linux).unwrap_err().contains("no huragok in it"));
        assert!(unpack("huragok.tar.gz", b"not gzip", System::Linux).unwrap_err().contains("isn't a .tar.gz"));
        let windows = make::tar_gz(&[("huragok", &make::program(System::Windows, "x"))]);
        assert!(unpack("huragok.tar.gz", &windows, System::Linux).unwrap_err().contains("isn't a program for Linux"));
    }
}
