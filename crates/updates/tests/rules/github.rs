use updates::fake::GitHub;
use updates::fetch::Fetcher;
use updates::github::HURAGOK;
use updates::target::{Cpu, System, Target};
use updates::unpack::make;
use updates::{source, target};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

const WINDOWS: Target = Target { system: System::Windows, cpu: Cpu::X64 };
const LINUX: Target = Target { system: System::Linux, cpu: Cpu::X64 };
const MAC: Target = Target { system: System::MacOs, cpu: Cpu::Arm64 };

/// A release with a build for every system, as CI makes them.
fn every_build(github: &GitHub, tag: &str, prerelease: bool) {
    let version = updates::version::from_tag(tag);
    let version = version.as_str();
    let exe = make::program(System::Windows, version);
    let app = make::zip(&[("Huragok.app/Contents/MacOS/huragok", &make::program(System::MacOs, version)), ("Huragok.app/Contents/Info.plist", version.as_bytes())]);
    let tgz = make::tar_gz(&[("huragok", &make::program(System::Linux, version))]);
    github.release(HURAGOK, tag, prerelease, &[
        ("huragok.exe", &exe),
        (&format!("Huragok-{version}-macos-arm64.zip"), &app),
        (&format!("huragok-{version}-linux-x64.tar.gz"), &tgz),
    ]);
}

#[test]
fn stable_takes_the_highest_full_release_and_beta_the_highest_version_betas_and_all() {
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.0", false);
    every_build(&github, "rust-v0.8.1-beta.1", true);
    github.draft(HURAGOK, "rust-v0.9.0");
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0-dev").unwrap();
        let stable = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        assert_eq!((stable.version.as_str(), stable.beta), ("0.8.0", false), "a pre-release is never taken without beta");
        let beta = source::own(&fetcher, &github.base, HURAGOK, true).await.unwrap().unwrap();
        assert_eq!((beta.version.as_str(), beta.beta), ("0.8.1-beta.1", true), "the draft's higher version passed over");
        every_build(&github, "rust-v0.8.1", false);
        let full = source::own(&fetcher, &github.base, HURAGOK, true).await.unwrap().unwrap();
        assert_eq!(full.version, "0.8.1", "the full release passes its betas");
        assert_eq!(source::own(&fetcher, &github.base, "nobody/nothing", false).await.unwrap(), None, "no release yet: nothing");
    });
    let asked = github.asked();
    assert!(!asked.iter().any(|path| path.ends_with("/releases/latest")), "GitHub's latest is the Python version's: {asked:?}");
    assert!(asked.contains(&format!("/repos/{HURAGOK}/releases?per_page=100&page=1")));
}

/// A release of the Python Huragok, as its publish script makes one (`v0.7.x`, its own zip).
fn python_release(github: &GitHub, tag: &str, prerelease: bool) {
    let zip = format!("huragok-{}.zip", tag.trim_start_matches('v'));
    github.release(HURAGOK, tag, prerelease, &[(&zip, b"PK the Python version")]);
}

#[test]
fn the_python_versions_releases_are_never_offered_and_never_hide_this_ones() {
    // Decided 24 December 2026: one repository, two lines; this one's tags are rust-v<version>, 0.8.0 and up
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.0", false);
    python_release(&github, "v0.7.3", false);
    python_release(&github, "v0.7.4-beta.1", true);
    every_build(&github, "v0.9.0", false); // a plain version tag is never this one's, whatever it carries
    every_build(&github, "rust-v0.7.9", false); // nor a rust-v tag below 0.8.0
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0-dev").unwrap();
        for beta in [false, true] {
            let offered = source::own(&fetcher, &github.base, HURAGOK, beta).await.unwrap().unwrap();
            assert_eq!(offered.version, "0.8.0", "beta {beta}: only rust-v releases of 0.8.0 and up");
        }
    });
}

#[test]
fn this_ones_release_is_found_past_a_full_page_of_the_python_versions() {
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.0", false);
    for patch in 3..=104 {
        python_release(&github, &format!("v0.7.{patch}"), false);
    }
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0-dev").unwrap();
        let offered = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        assert_eq!(offered.version, "0.8.0", "on the second page");
    });
    let asked = github.asked();
    assert!(asked.contains(&format!("/repos/{HURAGOK}/releases?per_page=100&page=2")), "{asked:?}");
    assert!(!asked.iter().any(|path| path.ends_with("page=3")), "no further than it had to: {asked:?}");
}

#[test]
fn a_beta_published_without_githubs_pre_release_mark_is_still_a_beta() {
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.0", false);
    every_build(&github, "rust-v0.8.1-beta.1", false); // the mark forgotten
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let stable = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        assert_eq!(stable.version, "0.8.0", "never offered with beta off");
        let beta = source::own(&fetcher, &github.base, HURAGOK, true).await.unwrap().unwrap();
        assert_eq!(beta.version, "0.8.1-beta.1");
    });
}

#[test]
fn each_system_downloads_its_own_build_and_gets_its_program_out() {
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.1", false);
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let release = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        for (target, magic) in [(WINDOWS, &b"MZ"[..]), (LINUX, &b"\x7fELF"[..]), (MAC, &[0xcf, 0xfa, 0xed, 0xfe][..])] {
            let asset = target::asset_for(&release, target).unwrap();
            let unpacked = source::program(&fetcher, asset, target).await.unwrap();
            assert!(unpacked.program.starts_with(magic) && unpacked.program.ends_with(b"0.8.1"), "{}", target.said());
            assert_eq!(unpacked.info_plist.is_some(), target.system == System::MacOs);
        }
    });
    assert!(github.asked().iter().any(|path| path.starts_with("/files/")), "downloads followed GitHub's redirect");
}

#[test]
fn a_download_that_doesnt_match_githubs_checksum_changes_nothing() {
    // test_updates.py::test_a_checksum_mismatch_is_refused
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.1", false);
    github.wrong_checksum("huragok.exe");
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let release = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        let refused = source::program(&fetcher, target::asset_for(&release, WINDOWS).unwrap(), WINDOWS).await.unwrap_err();
        assert_eq!(refused, "huragok.exe doesn't match GitHub's checksum; nothing was changed");
    });
}

#[test]
fn a_file_too_big_is_refused_before_its_downloaded_and_one_cut_short_is_never_used() {
    // test_updates.py::test_a_download_cut_short_is_never_used
    let github = GitHub::start();
    every_build(&github, "rust-v0.8.1", false);
    github.listed_size("huragok.exe", 900_000_000);
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let release = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        let asset = target::asset_for(&release, WINDOWS).unwrap();
        let refused = source::program(&fetcher, asset, WINDOWS).await.unwrap_err();
        assert!(refused.ends_with("is larger than 200 MB; nothing was changed"), "{refused}");
        // Listed as more than it is: the download stops short of it
        let mut short = asset.clone();
        short.size = Some(5_000);
        let cut = source::program(&fetcher, &short, WINDOWS).await.unwrap_err();
        assert!(cut.contains("stopped after") && cut.contains("of 5000 bytes; nothing was changed"), "{cut}");
    });
    assert!(!github.asked().iter().any(|path| path.starts_with("/files/huragok.exe")));
}

#[test]
fn a_release_with_no_file_for_this_computer_says_so_and_offers_nothing_to_install() {
    let github = GitHub::start();
    github.release(HURAGOK, "rust-v0.8.1", false, &[("huragok.exe", &make::program(System::Windows, "0.8.1"))]);
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let release = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap().unwrap();
        assert_eq!(target::asset_for(&release, LINUX).unwrap_err(), "Huragok 0.8.1 has no build for Linux x64 (its files: huragok.exe)");
        let mut own = updates::own::Own::new("0.8.0", Some(LINUX));
        let found = own.looked(Ok(Some(release)), true, true, 1);
        assert!(found.announce && !found.install, "said, never installed");
    });
}

#[test]
fn github_out_of_reach_or_answering_an_error_is_said_never_a_crash() {
    // test_updates.py::test_the_update_screen_says_when_github_couldnt_be_asked
    let github = GitHub::start();
    github.fail("/repos/", 503);
    runtime().block_on(async {
        let fetcher = Fetcher::new("0.8.0").unwrap();
        let said = source::own(&fetcher, &github.base, HURAGOK, false).await.unwrap_err();
        assert!(said.starts_with("GitHub answered 503"), "{said}");
        let nowhere = source::own(&fetcher, "http://127.0.0.1:9", HURAGOK, false).await.unwrap_err();
        assert!(nowhere.starts_with("couldn't reach GitHub"), "{nowhere}");
    });
}
