//! Which of a release's files is this computer's (D25): the bare program on Windows, `Huragok.app` in a `.zip` on the
//! Mac, a `.tar.gz` on Linux (which keeps the program's run bit), chosen by system and CPU. A release's files are
//! `huragok-<version>-windows-x64.exe`, `huragok-<version>-macos-arm64.zip` and `huragok-<version>-linux-x64.tar.gz`
//! (`cargo xtask package` makes them and reads each back through [`asset_for`]); a plain `huragok.exe` is taken too.
//!
//! A file is for a system by its ending (and on the Mac by naming the Mac or the app: a Python release's
//! `huragok-0.7.x.zip` is never taken for one), and for a CPU by naming it (`x64`, `x86_64`, `amd64`; `arm64`,
//! `aarch64`). One that names no CPU is for its system's usual one (D16's builds: Windows x64, macOS Apple Silicon,
//! Linux x64). A file that names another CPU is never taken.

use crate::github::{Asset, Release};

/// An operating system Huragok is built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Linux.
    Linux,
}

/// A processor Huragok is built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cpu {
    /// x86-64.
    X64,
    /// 64-bit Arm (Apple Silicon).
    Arm64,
}

impl System {
    /// As said.
    pub const fn name(self) -> &'static str {
        match self {
            System::Windows => "Windows",
            System::MacOs => "macOS",
            System::Linux => "Linux",
        }
    }

    /// The CPU its builds are for when a file names none.
    pub const fn usual(self) -> Cpu {
        match self {
            System::MacOs => Cpu::Arm64,
            System::Windows | System::Linux => Cpu::X64,
        }
    }
}

impl Cpu {
    /// As said.
    pub const fn name(self) -> &'static str {
        match self {
            Cpu::X64 => "x64",
            Cpu::Arm64 => "arm64",
        }
    }
}

/// A system and a CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The system.
    pub system: System,
    /// The CPU.
    pub cpu: Cpu,
}

impl Target {
    /// This computer, as this program was built for it; `None` for one Huragok isn't built for.
    pub fn this() -> Option<Target> {
        let system = if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::MacOs
        } else if cfg!(target_os = "linux") {
            System::Linux
        } else {
            return None;
        };
        let cpu = match std::env::consts::ARCH {
            "x86_64" => Cpu::X64,
            "aarch64" => Cpu::Arm64,
            _ => return None,
        };
        Some(Target { system, cpu })
    }

    /// As said: `Windows x64`.
    pub fn said(self) -> String {
        format!("{} {}", self.system.name(), self.cpu.name())
    }
}

/// The CPU a file's name names, if one.
fn named_cpu(name: &str) -> Option<Cpu> {
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
    if words.iter().any(|w| matches!(*w, "x64" | "x86_64" | "amd64")) {
        Some(Cpu::X64)
    } else if words.iter().any(|w| matches!(*w, "arm64" | "aarch64")) {
        Some(Cpu::Arm64)
    } else {
        None
    }
}

/// The system a file's name is for, if one.
fn named_system(name: &str) -> Option<System> {
    let name = name.to_lowercase();
    if !name.starts_with("huragok") {
        return None;
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let names = |list: &[&str]| words.iter().any(|w| list.contains(w));
    if name.ends_with(".exe") {
        Some(System::Windows)
    } else if name.ends_with(".zip") && (names(&["mac", "macos", "darwin", "osx", "app"])) {
        Some(System::MacOs)
    } else if (name.ends_with(".tar.gz") || name.ends_with(".tgz")) && !names(&["mac", "macos", "darwin", "osx", "windows", "win"]) {
        Some(System::Linux)
    } else {
        None
    }
}

/// This computer's file in `release`, or why there's none.
pub fn asset_for(release: &Release, target: Target) -> Result<&Asset, String> {
    let mut fitting: Vec<(&Asset, bool)> = release
        .assets
        .iter()
        .filter(|asset| named_system(&asset.name) == Some(target.system))
        .filter_map(|asset| match named_cpu(&asset.name.to_lowercase()) {
            Some(cpu) if cpu == target.cpu => Some((asset, true)),
            None if target.system.usual() == target.cpu => Some((asset, false)),
            _ => None,
        })
        .collect();
    // One that names this CPU first, then the shortest name
    fitting.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.len().cmp(&b.0.name.len())).then(a.0.name.cmp(&b.0.name)));
    fitting.first().map(|(asset, _)| *asset).ok_or_else(|| {
        format!("Huragok {} has no build for {} (its files: {})", release.version, target.said(), names(release))
    })
}

fn names(release: &Release) -> String {
    if release.assets.is_empty() {
        return "none".to_string();
    }
    release.assets.iter().map(|asset| asset.name.as_str()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(names: &[&str]) -> Release {
        Release {
            version: "0.8.0".into(),
            page: String::new(),
            notes: String::new(),
            beta: false,
            published: None,
            assets: names.iter().map(|name| Asset { name: (*name).into(), url: format!("https://x/{name}"), size: None, digest: None }).collect(),
        }
    }

    const WINDOWS: Target = Target { system: System::Windows, cpu: Cpu::X64 };
    const MAC: Target = Target { system: System::MacOs, cpu: Cpu::Arm64 };
    const LINUX: Target = Target { system: System::Linux, cpu: Cpu::X64 };

    #[test]
    fn each_system_takes_its_own_file_in_its_usual_form() {
        // A release's own names, as `cargo xtask package` makes them
        let released = release(&["huragok-0.8.0-windows-x64.exe", "huragok-0.8.0-macos-arm64.zip", "huragok-0.8.0-linux-x64.tar.gz", "SHA256SUMS.txt"]);
        assert_eq!(asset_for(&released, WINDOWS).unwrap().name, "huragok-0.8.0-windows-x64.exe");
        assert_eq!(asset_for(&released, MAC).unwrap().name, "huragok-0.8.0-macos-arm64.zip");
        assert_eq!(asset_for(&released, LINUX).unwrap().name, "huragok-0.8.0-linux-x64.tar.gz");
        let all = release(&["huragok.exe", "Huragok-0.8.0-macos-arm64.zip", "huragok-0.8.0-linux-x64.tar.gz", "SHA256SUMS"]);
        assert_eq!(asset_for(&all, WINDOWS).unwrap().name, "huragok.exe");
        assert_eq!(asset_for(&all, MAC).unwrap().name, "Huragok-0.8.0-macos-arm64.zip");
        assert_eq!(asset_for(&all, LINUX).unwrap().name, "huragok-0.8.0-linux-x64.tar.gz");
        let plain = release(&["huragok.exe", "Huragok.app.zip", "huragok.tar.gz"]);
        assert_eq!(asset_for(&plain, MAC).unwrap().name, "Huragok.app.zip", "the app in a zip");
        assert_eq!(asset_for(&plain, LINUX).unwrap().name, "huragok.tar.gz");
    }

    #[test]
    fn a_release_with_no_file_for_this_system_says_so() {
        let windows_only = release(&["huragok.exe", "huragok-0.7.3.zip"]);
        let none = asset_for(&windows_only, MAC).unwrap_err();
        assert_eq!(none, "Huragok 0.8.0 has no build for macOS arm64 (its files: huragok.exe, huragok-0.7.3.zip)");
        assert!(asset_for(&windows_only, LINUX).is_err(), "a Python release's zip is no one's");
        assert!(asset_for(&release(&[]), WINDOWS).unwrap_err().ends_with("(its files: none)"));
    }

    #[test]
    fn a_file_for_another_cpu_is_never_taken() {
        let arm = release(&["huragok-arm64.exe", "huragok-linux-aarch64.tar.gz", "Huragok-macos-x64.zip"]);
        assert!(asset_for(&arm, WINDOWS).is_err());
        assert!(asset_for(&arm, LINUX).is_err());
        assert!(asset_for(&arm, MAC).is_err());
        let both = release(&["huragok.exe", "huragok-arm64.exe"]);
        assert_eq!(asset_for(&both, WINDOWS).unwrap().name, "huragok.exe");
        assert_eq!(asset_for(&both, Target { system: System::Windows, cpu: Cpu::Arm64 }).unwrap().name, "huragok-arm64.exe");
        let named = release(&["huragok.tar.gz", "huragok-linux-x64.tar.gz"]);
        assert_eq!(asset_for(&named, LINUX).unwrap().name, "huragok-linux-x64.tar.gz", "the one naming this CPU first");
        assert!(asset_for(&release(&["huragok.tar.gz"]), Target { system: System::Linux, cpu: Cpu::Arm64 }).is_err(), "unnamed is x64's");
    }

    #[test]
    fn this_computer_is_one_huragok_is_built_for() {
        let this = Target::this().expect("the systems the tests run on");
        assert!(matches!(this.system, System::Windows | System::Linux | System::MacOs));
    }
}
