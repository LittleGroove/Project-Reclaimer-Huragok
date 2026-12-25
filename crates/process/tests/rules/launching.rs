//! Starting a server: the command, its environment, its console log, and outliving Huragok.

use process::{Backend, Exit, is_running};
use superintendent::is_start_line;

use crate::harness::{Folder, PATIENCE, backend, fake, started, wait_for};

#[test]
fn a_server_starts_in_its_folder_with_huragoks_environment_its_one_server_named_and_its_output_after_its_start_line() {
    let folder = Folder::new("starts");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    assert!(is_running(server.process()) && server.is_child());
    let said = folder.said();
    let first = said.lines().next().unwrap();
    assert!(is_start_line(first), "{first}");
    assert!(first.ends_with("dedicated run --config dedicated.toml ────"), "{first}");
    assert!(said.contains("[Alpha] dedicated run --config dedicated.toml"), "{said}");
    assert!(said.contains("[Alpha] env RECLAIMER_DEDICATED_ONLY=Alpha RECLAIMER_DEDICATED_STATS_SERVER=-"), "{said}");
    // Huragok's environment as it is (0.7.0: a RECLAIMER_DEDICATED_ variable set there is the host's, and wins over
    // the file for the program as it would without Huragok), with the one server on top.
    assert!(said.contains("[Alpha] PATH kept: yes"), "{said}");
    let folder_line = said.lines().find_map(|line| line.strip_prefix("[Alpha] folder ")).unwrap();
    assert_eq!(std::fs::canonicalize(folder_line).unwrap(), std::fs::canonicalize(folder.path()).unwrap());
    backend.end(&mut server, PATIENCE).unwrap();
}

#[test]
fn the_stats_relay_is_passed_in_the_environment_never_written_into_the_servers_files() {
    let folder = Folder::new("stats");
    let toml = std::fs::read(folder.path().join("dedicated.toml")).unwrap();
    let backend = backend();
    let mut launch = folder.launch();
    launch.stats_server = Some("http://127.0.0.1:47392".into());
    let mut server = backend.launch(&launch).unwrap().server;
    let _ends = crate::harness::Ends(server.process());
    wait_for("the stand-in to say its environment", || folder.said().contains("] started (process"));
    assert!(folder.said().contains("RECLAIMER_DEDICATED_STATS_SERVER=http://127.0.0.1:47392"), "{}", folder.said());
    assert_eq!(std::fs::read(folder.path().join("dedicated.toml")).unwrap(), toml); // hands off (B1)
    backend.end(&mut server, PATIENCE).unwrap();
}

#[test]
fn a_program_that_cant_be_run_fails_the_launch_and_says_why() {
    let folder = Folder::new("missing");
    let mut launch = folder.launch();
    launch.program = folder.path().join("project-reclaimer-missing.exe");
    let why = backend().launch(&launch).unwrap_err();
    assert!(why.starts_with("couldn't run "), "{why}");
    assert!(why.contains("project-reclaimer-missing.exe"), "{why}");
    assert!(why.ends_with("project-reclaimer-missing.exe isn't there)"), "{why}");
}

#[test]
fn a_server_outlives_the_backend_and_the_huragok_that_started_it() {
    let folder = Folder::new("outlives");
    let (process, ends) = {
        let backend = backend();
        let (server, ends) = started(&backend, &folder);
        (server.process(), ends)
    }; // the backend and its child handle are gone, as when Huragok closes
    assert!(is_running(process));
    let mut server = Backend::with_helper(fake()).pick_up(process, folder.console(), None).unwrap();
    assert!(server.poll().is_none());
    drop(ends);
    wait_for("the stand-in to end", || !is_running(process));
}

#[test]
fn a_start_that_fails_at_once_comes_back_with_its_exit_code_and_its_consoles_last_lines() {
    let folder = Folder::new("fails");
    folder.mark("fake_crash_on_start");
    let backend = backend();
    let mut server = backend.launch(&folder.launch()).unwrap().server;
    let exited = server.wait(PATIENCE).expect("it exits");
    assert_eq!(exited.exit, Some(Exit::Code(2)));
    assert!(is_start_line(&exited.lines[0]), "{:?}", exited.lines);
    assert_eq!(exited.lines.last().unwrap(), "[Alpha] stopped: its game met an error it could not recover from");
    assert!(exited.notes.is_empty(), "{:?}", exited.notes); // an exit code: its own lines say why
    assert!(server.poll().is_none()); // said once
}

#[test]
fn a_crash_while_running_is_reported_once_with_its_code() {
    let folder = Folder::new("crash");
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    assert!(server.poll().is_none());
    folder.mark("fake_crash");
    let exited = server.wait(PATIENCE).expect("it crashes");
    assert_eq!(exited.exit, Some(Exit::Code(3)));
    assert_eq!(exited.lines.last().unwrap(), "[Alpha] panic");
    assert!(server.poll().is_none() && server.wait(std::time::Duration::ZERO).is_none());
    assert!(backend.stop(&mut server).is_err()); // nothing to ask any more
}

/// A program file written a moment ago and still open for writing somewhere (a child another thread forked while it
/// was being written holds a copy of that handle until it runs its own program) is "busy" on Linux: started at once it
/// was refused, "Text file busy" (a test's copy, a WSL full run, 2026-12-23). `spawn_when_free` waits it out.
#[cfg(target_os = "linux")]
#[test]
fn a_program_file_busy_for_a_moment_is_started_once_its_free() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("busy");
    let program = folder.path().join("project-reclaimer");
    std::fs::copy(fake(), &program).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let writer = std::fs::OpenOptions::new().write(true).open(&program).unwrap();
    let command = || {
        let mut command = std::process::Command::new(&program);
        command.arg("worker").current_dir(folder.path()).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
        command
    };
    let refused = command().spawn().map(|mut child| {
        let _ = child.kill();
        let _ = child.wait();
    });
    assert_eq!(refused.unwrap_err().kind(), std::io::ErrorKind::ExecutableFileBusy, "the file open for writing is busy");
    let free = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(writer);
    });
    let mut child = process::spawn_when_free(&mut command()).expect("started once the file is free");
    free.join().unwrap();
    let _ = child.kill();
    let _ = child.wait();
}
