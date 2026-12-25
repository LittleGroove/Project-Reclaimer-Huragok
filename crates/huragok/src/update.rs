//! Huragok's own updates from the program's side (D25): `huragok update [--check]`, which asks the running service
//! (starting it when it isn't running, A4), and what the service is told: where GitHub is, which program an update
//! replaces (this one, when it's installed or portable: D11, D20), and how a version is started fresh after one.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use service::DataFolder;
use service::ipc::{self, Request};
use service::places;
use service::updates::{Icons, Setup, Start};

use crate::{Args, DONE, FAILED, printable};

/// The program an update replaces: this one, when it runs from its install place (D11) or is portable, its data
/// in its folder (D20). Run from anywhere else (where it was built or downloaded), it can't update itself.
pub fn program_to_update(this: Option<&Path>) -> Option<PathBuf> {
    program_to_update_in(&install::layout::Layout::here(), this)
}

/// [`program_to_update`] for the places `layout` says. Always the program itself, a link followed to the program it
/// names: started through D27's `~/.local/bin` link on the Mac, this program's path is the link's, and the update
/// replaced the link and broke the app (the pre-release audit's should-fix 5, 4 December 2026).
fn program_to_update_in(layout: &install::layout::Layout, this: Option<&Path>) -> Option<PathBuf> {
    let this = places::plain(this?);
    let installed = layout.program().is_file() && places::same_place(&this, &places::plain(&layout.program()));
    let portable = install::setup::is_portable(&this);
    (installed || portable).then_some(this)
}

/// Where GitHub is: the real one. A build with the stand-in (tests, never shipped) asks only the fake one a test names
/// in `HURAGOK_TEST_GITHUB`, and nothing without it, so no test ever asks the real GitHub.
pub fn github() -> Option<String> {
    #[cfg(feature = "stand-in")]
    {
        std::env::var("HURAGOK_TEST_GITHUB").ok().filter(|api| !api.trim().is_empty())
    }
    #[cfg(not(feature = "stand-in"))]
    {
        Some(service::updates::GITHUB.to_string())
    }
}

/// How a version is started fresh after an update (or put back): the program given, as this service was started (its
/// data folder, its servers folder, started by its entry or not), detached and outside this one's job, waiting for
/// this process to let go of the data folder.
pub fn start(args: &Args, data: &DataFolder) -> Start {
    let (data, servers, autostarted) = (data.root().to_path_buf(), args.servers.clone(), args.autostarted);
    Arc::new(move |program: &Path| {
        let mut command = Command::new(program);
        command.arg("service").arg("--data").arg(&data);
        if let Some(servers) = &servers {
            command.arg("--servers").arg(servers);
        }
        if autostarted {
            command.arg("--autostarted");
        }
        // This process, by its number and its birth: the new version (or this one put back) waits for it while it
        // holds the data folder, never for a stranger given its number
        command.arg("--after").arg(service::keeper::Before::this().to_string());
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        process::keep_own_handles();
        crate::detached(&mut command).map(|child| child.id())
    })
}

/// The first looks sooner than the usual, for tests: `HURAGOK_TEST_LOOK_SECONDS` in a build with the stand-in.
fn first_look() -> Option<std::time::Duration> {
    #[cfg(feature = "stand-in")]
    {
        std::env::var("HURAGOK_TEST_LOOK_SECONDS").ok().and_then(|s| s.trim().parse::<u64>().ok()).map(std::time::Duration::from_secs)
    }
    #[cfg(not(feature = "stand-in"))]
    {
        None
    }
}

/// What a new version does to its icon files as it first starts after an update (decided 2026-12-03): an installed
/// program writes its own mark over its app's icon (macOS) or its desktop file's PNGs in the user's icon theme
/// (Linux), never the machine's, and on Windows its Start menu shortcut and Settings › Apps entry afresh, the icon named
/// (decided 2026-12-18); a portable copy, or a copy run from anywhere else, writes nothing (`None`).
pub fn icons(args: &Args, data: &DataFolder, this: Option<&Path>) -> Option<Icons> {
    let this = places::plain(this?);
    let layout = install::layout::Layout::here();
    let installed = layout.program().is_file() && places::same_place(&this, &places::plain(&layout.program()));
    if !installed {
        return None;
    }
    let default = args.data.is_none() || places::same_place(&places::plain(data.root()), &places::plain(&places::default_data()));
    let names = install::entry::names(&data.root().to_string_lossy(), default);
    let program = this;
    let data_argument = (!default).then(|| data.root().to_path_buf());
    Some(Arc::new(move || {
        let mut written = install::program::refresh_icons(&layout, &names, &program)?;
        // The shortcut and the Settings › Apps entry written afresh at every update, the icon named (the rule
        // of 2026-12-18), so a fix to either reaches a copy installed before
        if layout.system == install::entry::System::Windows {
            let lines = install::program::refresh_entries(&layout, &names, &program, data_argument.as_deref(), env!("CARGO_PKG_VERSION"), &mut crate::takeover::tools());
            written.extend(lines.into_iter().map(PathBuf::from));
        }
        Ok(written)
    }))
}

/// What the service is told about updates; `None`: it doesn't look (a test's build with no fake GitHub).
pub fn setup(args: &Args, data: &DataFolder, this: Option<&Path>) -> Option<Setup> {
    let icons = icons(args, data, this);
    Some(Setup { api: github()?, program: program_to_update(this), start: start(args, data), first_look: first_look(), icons })
}

/// `huragok update [--check]`: install the new version (the servers keep running, Huragok starts again on it), or with
/// `--check` only look and say.
pub fn update_command(data: &DataFolder, args: &Args) -> u8 {
    let check = args.words.iter().skip(1).any(|word| word == "--check") || args.check;
    if let Err(why) = crate::ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{why}");
        return FAILED;
    }
    let wait = if check { ipc::ANSWER_WAIT } else { service::updates::INSTALL_WAIT };
    if !check {
        println!("Looking for Huragok's new version and installing it; the servers keep running…");
    }
    match ipc::ask(data, &Request::Update { install: !check }, wait) {
        Ok(reply) if reply.ok => {
            println!("{}", printable(&reply.message));
            DONE
        }
        Ok(reply) => {
            eprintln!("{}", printable(&reply.message));
            FAILED
        }
        Err(unanswered) => {
            eprintln!("{unanswered} (it may still be installing: `huragok status` says)");
            FAILED
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The pre-release audit's should-fix 5: run through a link to the installed program (D27's `~/.local/bin` link on
    /// the Mac), the program an update replaces is the one the link names, never the link.
    #[test]
    fn the_program_an_update_replaces_is_the_real_one_never_a_link_to_it() {
        let root = std::env::temp_dir().join("huragok-update-program").join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let env = |name: &str| (name == "HOME").then(|| home.display().to_string());
        let layout = install::layout::Layout::of(install::entry::System::this(), &env);
        std::fs::create_dir_all(layout.program_folder.clone()).unwrap();
        std::fs::write(layout.program(), b"the program").unwrap();
        let link = root.join("bin").join("huragok");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(layout.program(), &link).unwrap();
        let real = places::plain(&layout.program());
        assert_eq!(program_to_update_in(&layout, Some(&link)), Some(real.clone()), "the program the link names");
        assert_eq!(program_to_update_in(&layout, Some(&layout.program())), Some(real));
        let elsewhere = root.join("Downloads").join("huragok");
        std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        std::fs::write(&elsewhere, b"a download").unwrap();
        assert_eq!(program_to_update_in(&layout, Some(&elsewhere)), None, "run from where it was downloaded: none");
        let _ = std::fs::remove_dir_all(&root);
    }
}
