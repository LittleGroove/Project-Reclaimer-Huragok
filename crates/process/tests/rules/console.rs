//! The console log: a spool, emptied as each run starts (the service has the run before in the database), never
//! in the way of a start.

use process::{ConsoleLog, open_shared, start_line};
use superintendent::is_start_line;
use superintendent::jiff::Timestamp;

use crate::harness::{Folder, PATIENCE, backend, started};

/// What a start does to the log before its process opens it: emptied, then the start line.
fn start(console: &ConsoleLog, line: &str) -> std::fs::File {
    let (file, note) = console.begin_run(line).unwrap();
    assert_eq!(note, None);
    file
}

#[test]
fn the_console_log_is_emptied_as_each_run_starts_and_holds_that_run_alone() {
    // logs/console-<server>.log was never rotated (15 MB a day on a busy server), then rotated with two copies kept.
    // Now the database keeps each server's output (7 days): the file is only the run's spool.
    let folder = Folder::new("spool");
    let console = folder.console();
    std::fs::create_dir_all(console.path().parent().unwrap()).unwrap();
    std::fs::write(console.path(), "the run before, in the database already\n").unwrap();
    // Copies an earlier build's rotation kept: in no database, so they go
    for number in [1, 2] {
        std::fs::write(format!("{}.{number}", console.path().display()), "old copy\n").unwrap();
    }
    drop(start(&console, "──── the first run ────"));
    assert_eq!(std::fs::read_to_string(console.path()).unwrap(), "──── the first run ────\n");
    for number in [1, 2] {
        assert!(!std::path::Path::new(&format!("{}.{number}", console.path().display())).exists());
    }
    drop(start(&console, "──── the second run ────"));
    assert_eq!(console.lines(), ["──── the second run ────"]);
    console.empty().unwrap();
    assert_eq!(std::fs::metadata(console.path()).unwrap().len(), 0, "a stopped server's spool holds nothing");
    console.remove();
    assert!(!console.path().exists());
    console.empty().unwrap(); // not there: nothing to do
}

#[test]
fn a_launch_empties_first_and_the_server_writes_after_its_start_line() {
    let folder = Folder::new("spool-launch");
    let console = folder.console();
    std::fs::create_dir_all(console.path().parent().unwrap()).unwrap();
    std::fs::write(console.path(), "the run before\n").unwrap();
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    let said = folder.said();
    assert!(is_start_line(said.lines().next().unwrap()), "{said}");
    assert!(!said.contains("the run before"), "{said}");
    assert!(said.lines().nth(1).unwrap().starts_with("[Alpha] dedicated run"), "{said}");
    backend.end(&mut server, PATIENCE).unwrap();
}

#[cfg(windows)]
#[test]
fn a_console_log_an_editor_holds_is_added_to_and_the_server_still_starts() {
    // An editor that shares reading only: Windows won't let it be written to, let alone emptied. The start goes on,
    // its run added after what was there, and the host is told.
    use std::os::windows::fs::OpenOptionsExt;
    let folder = Folder::new("spool-editor");
    let console = folder.console();
    std::fs::create_dir_all(console.path().parent().unwrap()).unwrap();
    std::fs::write(console.path(), "the run before\n").unwrap();
    let editor = std::fs::OpenOptions::new().read(true).share_mode(0x1).open(console.path()).unwrap();
    let refused = console.begin_run("──── a run ────");
    // Sharing reading only refuses the writing handle too: then the launch says it couldn't open the log
    match refused {
        Ok((_, note)) => {
            let note = note.expect("said");
            assert!(note.starts_with("couldn't empty console-alpha.log ("), "{note}");
            assert!(note.ends_with("): this run is added to it"), "{note}");
        }
        Err(error) => assert_eq!(error.raw_os_error(), Some(32), "a sharing violation: {error}"),
    }
    drop(editor);
    let (_, note) = console.begin_run("──── a run ────").unwrap();
    assert_eq!(note, None);
}

#[test]
fn a_console_log_huragok_or_a_leftover_server_has_open_is_still_emptied() {
    // Every handle Huragok opens on it shares writing and deleting (Windows), so a reader, or a process of the run
    // before still writing into it, never stops the next start; the leftover writes on at the file's new end.
    let folder = Folder::new("spool-shared");
    let console = folder.console();
    use std::io::Write;
    let mut writer = start(&console, "──── the run before ────"); // what that run's process holds
    writer.write_all(&vec![b'x'; 100_000]).unwrap();
    writer.write_all(b"\n").unwrap();
    let reader = open_shared(console.path()).unwrap();
    drop(start(&console, "──── this run ────"));
    writer.write_all(b"the leftover writes on\n").unwrap();
    drop((writer, reader));
    assert_eq!(console.lines(), ["──── this run ────", "the leftover writes on"]);
}

#[test]
fn the_last_console_lines_are_this_runs() {
    let folder = Folder::new("last-lines");
    let console = folder.console();
    std::fs::create_dir_all(console.path().parent().unwrap()).unwrap();
    let header = "──── 2026-11-30 12:00:00 UTC · started by the Superintendent · dedicated run ────";
    std::fs::write(console.path(), format!("{header}\nit failed\n\n   \nhalf a lin")).unwrap();
    assert_eq!(console.last_lines(5), [header, "it failed", "half a lin"]);
    assert_eq!(console.last_lines(1), ["half a lin"]);
    assert_eq!(console.lines(), [header, "it failed"], "a line still being written isn't one yet");
    assert!(ConsoleLog::new(folder.path().join("nowhere.log")).last_lines(5).is_empty());
    assert!(ConsoleLog::new(folder.path().join("nowhere.log")).lines().is_empty());
}

#[test]
fn the_start_line_is_the_one_the_superintendent_knows() {
    let at = Timestamp::from_second(1_796_040_000).unwrap(); // 2026-11-30 12:00:00 UTC
    let line = start_line(at, "project-reclaimer.exe dedicated run --config dedicated.toml");
    assert_eq!(
        line,
        "──── 2026-11-30 12:00:00 UTC · started by the Superintendent · project-reclaimer.exe dedicated run --config \
         dedicated.toml ────"
    );
    assert!(is_start_line(&line));
}
