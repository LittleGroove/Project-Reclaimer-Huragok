//! Huragok's own new versions (D25; the Python version's `UpdateService`, whose tests are the spec): looked for
//! hourly, said once each, installed when asked (`huragok update`, the window's button) or, with `updates.auto`, by
//! itself at a quiet moment. A version whose install failed, or that was put back because it didn't start, isn't
//! tried again by itself: only when someone asks, or once a newer one is out.
//!
//! Pure: what each look found comes in, what to say and whether to install go out. The service does the asking, the
//! saying and the installing.

use crate::github::{Asset, Release};
use crate::target::{self, Target};
use crate::version;

/// How often GitHub is asked (the Python version's `check_hours`, at least 1).
pub const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);
/// The first look, after Huragok starts and its servers are picked up.
pub const FIRST_LOOK: std::time::Duration = std::time::Duration::from_secs(60);
/// An automatic install waits this long at most for a quiet moment (no server mid-countdown, mid-stop or
/// mid-start; the Python version's `RELAUNCH_WAIT`), then goes ahead: the servers keep running either way.
pub const QUIET_WAIT: std::time::Duration = std::time::Duration::from_secs(1800);

/// What one look found, as the service acts on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Looked {
    /// Say that this release is out (once a version, or again when asked).
    pub announce: bool,
    /// Install it now (auto, never a version that failed before).
    pub install: bool,
    /// Why GitHub gave nothing to go by.
    pub error: Option<String>,
}

/// Huragok's own updates as they stand.
#[derive(Clone, Debug)]
pub struct Own {
    current: String,
    target: Option<Target>,
    /// The newest release, newer than this version.
    pub pending: Option<Release>,
    /// Its file for this computer, or why there's none.
    pub asset: Option<Result<Asset, String>>,
    announced: Option<String>,
    /// A version whose install failed or that didn't start, and why: not tried again by itself.
    pub failed: Option<(String, String)>,
    /// Why the last look got no answer ("" when it did).
    pub last_error: String,
    /// An install is under way.
    pub installing: bool,
    /// When the last look was answered (seconds since 1970).
    pub looked_at: Option<i64>,
}

impl Own {
    /// This version's updates on this computer.
    pub fn new(current: &str, target: Option<Target>) -> Own {
        Own {
            current: current.to_string(),
            target,
            pending: None,
            asset: None,
            announced: None,
            failed: None,
            last_error: String::new(),
            installing: false,
            looked_at: None,
        }
    }

    /// This version.
    pub fn current(&self) -> &str {
        &self.current
    }

    /// Whether `version` is the one that failed before (however each is spelled).
    pub fn failed_before(&self, version: &str) -> bool {
        self.failed.as_ref().is_some_and(|(failed, _)| version::same(failed, version))
    }

    /// What a look at GitHub found. `quiet`: a release already said isn't said again (asked, it is). `auto`: install
    /// a new one by itself.
    pub fn looked(&mut self, found: Result<Option<Release>, String>, auto: bool, quiet: bool, now: i64) -> Looked {
        let release = match found {
            Ok(release) => release,
            Err(why) => {
                self.last_error = why.clone();
                return Looked { error: Some(why), ..Looked::default() };
            }
        };
        self.last_error.clear();
        self.looked_at = Some(now);
        let Some(release) = release.filter(|release| version::newer(&release.version, &self.current)) else {
            self.pending = None;
            self.asset = None;
            return Looked::default();
        };
        if self.failed.as_ref().is_some_and(|(failed, _)| version::newer(&release.version, failed)) {
            self.failed = None; // a newer one is out: that one's failure is behind it
        }
        let asset = match self.target {
            Some(target) => target::asset_for(&release, target).cloned(),
            None => Err("Huragok isn't built for this computer's system, so it can't update itself here".to_string()),
        };
        let announce = !quiet || self.announced.as_deref() != Some(release.version.as_str());
        if announce {
            self.announced = Some(release.version.clone());
        }
        let install = auto && asset.is_ok() && !self.installing && !self.failed_before(&release.version);
        self.pending = Some(release);
        self.asset = Some(asset);
        Looked { announce, install, error: None }
    }

    /// An install didn't happen (or the version was put back): not tried again by itself.
    pub fn failed(&mut self, version: &str, why: &str) {
        self.failed = Some((version.to_string(), why.to_string()));
        self.installing = false;
    }

    /// For the window's Huragok page and `status`, while a new version waits ("" when none does).
    pub fn status_text(&self, can_install: bool) -> String {
        let Some(release) = &self.pending else { return String::new() };
        let version = &release.version;
        if self.installing {
            return format!("installing Huragok {version}");
        }
        if self.failed_before(version) {
            return format!("Huragok {version} didn't install: Install tries again");
        }
        let beta = if release.beta { " beta" } else { "" };
        match &self.asset {
            Some(Err(_)) => format!("Huragok {version}{beta} is out, with no build for this computer"),
            _ if !can_install => format!("Huragok {version}{beta} is out (this copy can't update itself)"),
            _ => format!("Huragok {version}{beta} is out"),
        }
    }

    /// The lines saying a release is out, for the log: what's new, and how to install it.
    pub fn announcement(&self, auto: bool, can_install: bool) -> Vec<String> {
        let Some(release) = &self.pending else { return Vec::new() };
        let beta = if release.beta { " (a beta: updates.beta is on)" } else { "" };
        let mut lines = vec![format!("Update available: Huragok {}{beta} (this is {})", release.version, self.current)];
        lines.extend(crate::github::summary(&release.notes, 6).into_iter().map(|line| format!("    {line}")));
        lines.push(format!("  What's new: {}", release.page));
        match &self.asset {
            Some(Err(why)) => lines.push(format!("  {why}")),
            _ if !can_install => lines.push(
                "  This copy isn't installed or portable (run from where it was built or downloaded), so it can't update \
                 itself: download the new version"
                    .to_string(),
            ),
            _ if auto && !self.failed_before(&release.version) => {
                lines.push("  updates.auto is on: it installs at the next quiet moment. The servers keep running".to_string());
            }
            _ => lines.push(
                "  To install it: Install on the window's Huragok page, or `huragok update`. The servers keep running while \
                 it updates. To have new versions install themselves: huragok setting updates.auto true"
                    .to_string(),
            ),
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::{Cpu, System};

    const WINDOWS: Option<Target> = Some(Target { system: System::Windows, cpu: Cpu::X64 });

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            page: format!("https://github.com/x/y/releases/tag/v{version}"),
            notes: "- Better things".into(),
            beta: version.contains("beta"),
            published: None,
            assets: vec![Asset { name: "huragok.exe".into(), url: "https://x/huragok.exe".into(), size: None, digest: None }],
        }
    }

    #[test]
    fn a_new_version_is_announced_once_and_not_installed() {
        // test_updates.py::test_a_new_version_is_announced_once_and_not_installed
        let mut own = Own::new("0.8.0", WINDOWS);
        let first = own.looked(Ok(Some(release("99.0.0"))), false, true, 1);
        assert_eq!(first, Looked { announce: true, install: false, error: None });
        assert_eq!(own.looked(Ok(Some(release("99.0.0"))), false, true, 2), Looked::default(), "said once");
        assert_eq!(own.status_text(true), "Huragok 99.0.0 is out");
        let lines = own.announcement(false, true);
        assert!(lines[0].starts_with("Update available: Huragok 99.0.0 (this is 0.8.0)"));
        assert!(lines.iter().any(|l| l.contains("- Better things")) && lines.iter().any(|l| l.contains("updates.auto true")));
        assert!(own.looked(Ok(Some(release("99.0.0"))), false, false, 3).announce, "asked: said again");
    }

    #[test]
    fn auto_installs_a_new_version_as_soon_as_its_found_and_never_one_that_failed() {
        // test_updates.py::test_auto_update_installs_a_new_version_as_soon_as_its_found and
        // ::test_a_failed_self_update_isnt_tried_again_at_every_server_start
        let mut own = Own::new("0.8.0", WINDOWS);
        assert!(own.looked(Ok(Some(release("99.0.0"))), true, true, 1).install);
        assert!(own.announcement(true, true).iter().any(|l| l.contains("updates.auto is on: it installs at the next quiet moment")));
        own.failed("99.0.0", "installing it failed");
        for _ in 0..3 {
            assert!(!own.looked(Ok(Some(release("99.0.0"))), true, true, 2).install, "not at every look");
        }
        assert_eq!(own.status_text(true), "Huragok 99.0.0 didn't install: Install tries again");
        assert!(own.looked(Ok(Some(release("99.0.1"))), true, true, 3).install, "a newer release is tried by itself");
        assert_eq!(own.failed, None);
    }

    #[test]
    fn nothing_newer_is_nothing_pending_and_a_failed_look_keeps_what_was_found() {
        let mut own = Own::new("0.8.0", WINDOWS);
        assert_eq!(own.looked(Ok(Some(release("0.8.0"))), true, true, 1), Looked::default());
        assert_eq!(own.looked(Ok(Some(release("0.7.9"))), true, true, 1), Looked::default());
        assert_eq!(own.looked(Ok(None), true, true, 1), Looked::default());
        assert_eq!(own.status_text(true), "");
        own.looked(Ok(Some(release("0.8.1"))), false, true, 2);
        let offline = own.looked(Err("couldn't reach GitHub: no network".into()), false, true, 3);
        assert_eq!(offline.error.as_deref(), Some("couldn't reach GitHub: no network"));
        assert_eq!(own.pending.as_ref().map(|r| r.version.as_str()), Some("0.8.1"), "what was found before stays");
        assert_eq!(own.looked_at, Some(2));
    }

    #[test]
    fn a_beta_is_said_as_one_and_a_release_with_no_build_here_isnt_installed() {
        let mut own = Own::new("0.8.0-beta.1", WINDOWS);
        own.looked(Ok(Some(release("0.8.0-beta.2"))), false, true, 1);
        assert_eq!(own.status_text(true), "Huragok 0.8.0-beta.2 beta is out");
        assert_eq!(own.status_text(false), "Huragok 0.8.0-beta.2 beta is out (this copy can't update itself)");
        let mut mac = Own::new("0.8.0", Some(Target { system: System::MacOs, cpu: Cpu::Arm64 }));
        let found = mac.looked(Ok(Some(release("0.8.1"))), true, true, 1);
        assert!(found.announce && !found.install);
        assert_eq!(mac.status_text(true), "Huragok 0.8.1 is out, with no build for this computer");
        assert!(mac.announcement(true, true).iter().any(|l| l.contains("has no build for macOS arm64")));
    }
}
