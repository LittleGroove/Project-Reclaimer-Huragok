//! The release's files by name (D25, Q10): one per system, each named for its system and CPU so the updater
//! (`updates::target`) takes its own and never another's.

use updates::{System, Target};

/// The systems Huragok is released for (Q10): Windows x64, macOS on Apple Silicon, Linux x64.
pub const SYSTEMS: [System; 3] = [System::Windows, System::MacOs, System::Linux];

/// The sums beside the files, as `sha256sum` writes them (no system's: the updater passes it over).
pub const SUMS: &str = "SHA256SUMS.txt";

/// The program's name inside Linux's `.tar.gz`.
pub const LINUX_PROGRAM: &str = "huragok";

/// A system's word in the file names and `--system`.
pub fn word(system: System) -> &'static str {
    match system {
        System::Windows => "windows",
        System::MacOs => "macos",
        System::Linux => "linux",
    }
}

/// The system a word names, if one.
pub fn system_named(word: &str) -> Option<System> {
    SYSTEMS.into_iter().find(|system| self::word(*system) == word.to_lowercase())
}

/// The target a system's file is for: its usual CPU (Q10).
pub fn target(system: System) -> Target {
    Target { system, cpu: system.usual() }
}

/// This computer's system, when Huragok is released for it.
pub fn this_system() -> Option<System> {
    Target::this().map(|this| this.system)
}

/// A system's file: `huragok-0.8.0-windows-x64.exe`, `huragok-0.8.0-macos-arm64.zip`, `huragok-0.8.0-linux-x64.tar.gz`.
pub fn name(version: &str, system: System) -> String {
    let ending = match system {
        System::Windows => "exe",
        System::MacOs => "zip",
        System::Linux => "tar.gz",
    };
    format!("huragok-{version}-{}-{}.{ending}", word(system), system.usual().name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_file_is_named_for_its_system_and_cpu() {
        assert_eq!(name("0.8.0-beta.1", System::Windows), "huragok-0.8.0-beta.1-windows-x64.exe");
        assert_eq!(name("0.8.0-beta.1", System::MacOs), "huragok-0.8.0-beta.1-macos-arm64.zip");
        assert_eq!(name("0.8.0", System::Linux), "huragok-0.8.0-linux-x64.tar.gz");
        assert_eq!(system_named("MacOS"), Some(System::MacOs));
        assert_eq!(system_named("darwin"), None);
    }

    #[test]
    fn the_updater_takes_each_systems_own_file_and_never_the_sums() {
        for version in ["0.8.0-dev", "0.8.0-beta.1", "0.8.0", "1.10.2"] {
            let release = crate::release_of(version);
            for system in SYSTEMS {
                let chosen = updates::target::asset_for(&release, target(system)).unwrap();
                assert_eq!(chosen.name, name(version, system), "{version} on {}", system.name());
            }
            // A CPU no file is for gets none (an Intel Mac, Windows or Linux on Arm)
            for (system, cpu) in [(System::MacOs, updates::Cpu::X64), (System::Windows, updates::Cpu::Arm64), (System::Linux, updates::Cpu::Arm64)] {
                assert!(updates::target::asset_for(&release, Target { system, cpu }).is_err());
            }
        }
    }
}
