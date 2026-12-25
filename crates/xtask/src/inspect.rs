//! What a program is, read from its bytes: the system it runs on and its CPU (Windows' PE, a Mach-O, an ELF), and on
//! Windows whether it carries its version for Explorer and whether it needs the C runtime's DLL.

use updates::{Cpu, System};

/// The system a program runs on and its CPU (`None`: one Huragok isn't built for); `None` when it isn't a program.
pub fn identify(program: &[u8]) -> Option<(System, Option<Cpu>)> {
    let u16_le = |at: usize| program.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_le = |at: usize| program.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let u32_be = |at: usize| program.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if program.starts_with(b"MZ") {
        // The PE header's place is at 0x3c; its machine follows "PE\0\0"
        let pe = u32_le(0x3c)? as usize;
        if program.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let cpu = match u16_le(pe + 4)? {
            0x8664 => Some(Cpu::X64),
            0xaa64 => Some(Cpu::Arm64),
            _ => None,
        };
        return Some((System::Windows, cpu));
    }
    if program.starts_with(b"\x7fELF") {
        let cpu = match u16_le(18)? {
            62 => Some(Cpu::X64),
            183 => Some(Cpu::Arm64),
            _ => None,
        };
        return Some((System::Linux, cpu));
    }
    if program.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) {
        return Some((System::MacOs, mach_cpu(u32_le(4)?)));
    }
    if program.starts_with(&[0xca, 0xfe, 0xba, 0xbe]) {
        // Universal: each CPU's part listed after the count, 20 bytes each
        let count = u32_be(4)? as usize;
        let cpus: Vec<Cpu> = (0..count.min(16)).filter_map(|at| u32_be(8 + 20 * at)).filter_map(mach_cpu).collect();
        let cpu = if cpus.contains(&Cpu::Arm64) { Some(Cpu::Arm64) } else { cpus.first().copied() };
        return Some((System::MacOs, cpu));
    }
    None
}

fn mach_cpu(cputype: u32) -> Option<Cpu> {
    match cputype {
        0x0100_000c => Some(Cpu::Arm64),
        0x0100_0007 => Some(Cpu::X64),
        _ => None,
    }
}

/// A Windows program carries its version resource (Explorer's Details) saying `version`.
pub fn has_version_info(program: &[u8], version: &str) -> bool {
    ["VS_VERSION_INFO", "ProductVersion", version].iter().all(|text| contains(program, &utf16(text)))
}

/// A Windows program needs `VCRUNTIME140.dll` (the Visual C++ Redistributable's, not every Windows has it): built
/// without `+crt-static`.
pub fn needs_c_runtime_dll(program: &[u8]) -> bool {
    let needle = b"vcruntime140";
    program
        .iter()
        .enumerate()
        .filter(|(_, byte)| byte.eq_ignore_ascii_case(&needle[0]))
        .any(|(at, _)| program.get(at..at + needle.len()).is_some_and(|found| found.eq_ignore_ascii_case(needle)))
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    let Some(first) = needle.first() else { return true };
    hay.iter().enumerate().filter(|(_, byte)| *byte == first).any(|(at, _)| hay[at..].starts_with(needle))
}

/// Programs that only look like one (their headers), for tests.
#[cfg(test)]
pub mod fake {
    use super::utf16;

    fn padded(mut bytes: Vec<u8>) -> Vec<u8> {
        bytes.resize(bytes.len().max(256), 0);
        bytes
    }

    /// A Windows program for `machine` (0x8664: x64), carrying `version` for Explorer when given.
    pub fn pe(machine: u16, version: Option<&str>) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x48];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        if let Some(version) = version {
            for text in ["VS_VERSION_INFO", "ProductName", "Huragok", "ProductVersion", version] {
                bytes.extend(utf16(text));
                bytes.extend([0, 0]);
            }
        }
        padded(bytes)
    }

    /// A Linux program for `machine` (62: x86-64).
    pub fn elf(machine: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 64];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2; // 64-bit
        bytes[5] = 1; // little-endian
        bytes[18..20].copy_from_slice(&machine.to_le_bytes());
        padded(bytes)
    }

    /// A macOS program for `cputype` (0x0100000c: arm64).
    pub fn macho(cputype: u32) -> Vec<u8> {
        let mut bytes = vec![0xcf, 0xfa, 0xed, 0xfe];
        bytes.extend(cputype.to_le_bytes());
        padded(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_system_and_cpu_come_from_its_headers() {
        assert_eq!(identify(&fake::pe(0x8664, None)), Some((System::Windows, Some(Cpu::X64))));
        assert_eq!(identify(&fake::pe(0xaa64, None)), Some((System::Windows, Some(Cpu::Arm64))));
        assert_eq!(identify(&fake::pe(0x014c, None)), Some((System::Windows, None)), "32-bit x86: not one of ours");
        assert_eq!(identify(&fake::elf(62)), Some((System::Linux, Some(Cpu::X64))));
        assert_eq!(identify(&fake::elf(183)), Some((System::Linux, Some(Cpu::Arm64))));
        assert_eq!(identify(&fake::macho(0x0100_000c)), Some((System::MacOs, Some(Cpu::Arm64))));
        assert_eq!(identify(&fake::macho(0x0100_0007)), Some((System::MacOs, Some(Cpu::X64))));
        let mut universal = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
        for cputype in [0x0100_0007u32, 0x0100_000c] {
            universal.extend(cputype.to_be_bytes());
            universal.extend([0u8; 16]);
        }
        assert_eq!(identify(&universal), Some((System::MacOs, Some(Cpu::Arm64))), "a universal program has Apple Silicon's part");
        assert_eq!(identify(b"MZ but no PE header"), None);
        assert_eq!(identify(b"<html>a page, not a program</html>"), None);
    }

    #[test]
    fn this_test_program_is_this_computers() {
        let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let this = updates::Target::this().unwrap();
        assert_eq!(identify(&program), Some((this.system, Some(this.cpu))));
    }

    #[test]
    fn a_windows_program_says_its_version_and_whether_it_needs_the_c_runtime_dll() {
        assert!(has_version_info(&fake::pe(0x8664, Some("0.8.0-beta.1")), "0.8.0-beta.1"));
        assert!(!has_version_info(&fake::pe(0x8664, Some("0.8.0-beta.1")), "0.8.0-beta.2"));
        assert!(!has_version_info(&fake::pe(0x8664, None), "0.8.0-beta.1"));
        let mut dynamic = fake::pe(0x8664, None);
        assert!(!needs_c_runtime_dll(&dynamic));
        dynamic.extend(b"KERNEL32.dll\0VCRUNTIME140.dll\0");
        assert!(needs_c_runtime_dll(&dynamic));
    }
}
