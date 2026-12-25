//! Following a file: appends, lines cut short, rotation, truncation, absence. Driven by explicit polls, never by
//! waiting.

use std::path::PathBuf;

use serverlog::*;

use crate::harness::*;

fn old_of(folder: &Folder) -> (PathBuf, PathBuf) {
    (folder.join("server.log"), folder.join("server.log.old"))
}

#[test]
fn the_tail_follows_appends_waits_for_a_lines_end_and_follows_a_rollover() {
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    write(&log, b"before we started\n");
    let mut tail = Tail::new(&log, vec![old.clone()]);
    assert!(tail.poll().is_empty()); // starts at the end
    append(&log, "one\ntw".as_bytes());
    assert_eq!(lines(&tail.poll()), ["one"]);
    append(&log, "o ✓\r\n".as_bytes());
    assert_eq!(lines(&tail.poll()), ["two ✓"]);
    append(&log, b"last line of the old file\n");
    rename(&log, &old);
    write(&log, b"first of the new\n");
    assert_eq!(lines(&tail.poll()), ["last line of the old file", "first of the new"]);
    assert!(tail.poll().is_empty()); // nothing twice
}

#[test]
fn the_tail_survives_a_missing_file_and_a_truncated_one() {
    let folder = Folder::new();
    let log = folder.join("server.log");
    let mut tail = Tail::from_start(&log, vec![]);
    assert!(tail.poll().is_empty());
    write(&log, b"a\nb\n");
    assert_eq!(lines(&tail.poll()), ["a", "b"]);
    write(&log, b"c\n"); // shorter: truncated
    assert_eq!(lines(&tail.poll()), ["c"]);
}

#[test]
fn a_log_that_appears_after_the_first_look_is_read_from_its_start() {
    // A new server's first start: its server.log didn't exist when Huragok started
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    let mut tail = Tail::new(&log, vec![old]);
    assert!(tail.poll().is_empty());
    let online = "00:00:01 Online: players join at 203.0.113.7:49176.";
    let connected = format!("00:00:02 Bravo connected from 203.0.113.4 (player ID {}, ping 31 ms).", id_of('D'));
    write(&log, format!("{online}\n{connected}\n").as_bytes());
    assert_eq!(lines(&tail.poll()), [online, connected.as_str()]);
}

#[test]
fn a_line_cut_by_a_rollover_or_truncation_is_never_glued_to_the_next() {
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    write(&log, b"");
    let mut tail = Tail::new(&log, vec![old.clone()]);
    assert!(tail.poll().is_empty());
    append(&log, b"00:00:04 Host roster lost 20 of 20 players in one upd");
    assert!(tail.poll().is_empty()); // half a line waits
    append(&log, b"ate (0 now present)"); // the old file's last line, without a newline
    rename(&log, &old);
    write(&log, b"00:00:05 first of the new\n");
    assert_eq!(
        lines(&tail.poll()),
        ["00:00:04 Host roster lost 20 of 20 players in one update (0 now present)", "00:00:05 first of the new"]
    );
    append(&log, b"abc");
    assert!(tail.poll().is_empty());
    write(&log, b"x\n"); // truncated, with "abc" waiting: it's dropped, not read as "abcx"
    assert_eq!(lines(&tail.poll()), ["x"]);
}

#[test]
fn reading_never_stops_the_server_renaming_or_deleting_its_log() {
    // What the server does at 20 MB (0.9) or as it starts (0.10); Python's own open() made this fail on Windows
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    write(&log, b"one\n");
    let mut file = open_shared(&log).expect("opened");
    rename(&log, &old);
    let mut read = String::new();
    std::io::Read::read_to_string(&mut file, &mut read).expect("read");
    assert_eq!(read, "one\n");
    assert!(old.exists() && !log.exists());
    std::fs::remove_file(&old).expect("deleted while it's open");
    drop(file);
    assert!(!old.exists());
    // A missing file is said as one
    assert_eq!(open_shared(&log).map(|_| ()).map_err(|e| e.kind()), Err(std::io::ErrorKind::NotFound));
}

#[test]
fn the_last_lines_before_010_starts_again_are_read() {
    // 0.10 moves server.log to server.previous.log as it starts (0.9 rolled it to server.log.old at 20 MB), and each
    // run begins with the same line
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    let mut tail = Tail::server_log(folder.path());
    assert_eq!(tail.path(), log);
    write(&log, b"[host] Project Reclaimer 0.10.0 (rcl-engine)\n");
    assert!(tail.poll().is_empty());
    append(&log, b"[server] every player left: ending the game\n");
    rename(&log, &folder.join("server.previous.log"));
    write(&log, b"[host] Project Reclaimer 0.10.0 (rcl-engine)\n");
    assert_eq!(
        lines(&tail.poll()),
        ["[server] every player left: ending the game", "[host] Project Reclaimer 0.10.0 (rcl-engine)"]
    );
}

#[test]
fn the_last_lines_before_0_10_15_starts_again_are_read_and_its_compressed_logs_never_are() {
    // 0.10.13 on (seen on 0.10.15, 23 December 2026): as the server starts again, server.log becomes
    // server.previous.log, the one before is compressed beside it as server.log.<date>_<time>.gz, and the oldest go
    // past [logs] total_mb; a full log stays server.log.old. Each run begins with its start line
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    let previous = folder.join("server.previous.log");
    write(&previous, b"Project Reclaimer 0.10.15, server started 2026-12-23 04:26:05.278 UTC+00:00, linux x86_64\n");
    let mut tail = Tail::server_log(folder.path());
    write(&log, b"Project Reclaimer 0.10.15, server started 2026-12-23 04:33:54.905 UTC+00:00, linux x86_64\n");
    assert!(tail.poll().is_empty(), "a log there at the first look is history");
    append(&log, b"[server] game 1: round 1 of 1 ended\n");
    assert_eq!(lines(&tail.poll()), ["[server] game 1: round 1 of 1 ended"]);
    // The next start: the run before compressed, this one the previous, a new one begun
    append(&log, b"[server] \"LZ Night Test\" stopped\n");
    rename(&previous, &folder.join("server.log.2026-12-23_044437.gz"));
    write(&folder.join("server.log.2026-12-23_044437.gz"), &[0x1f, 0x8b, 0x08, 0x00, 0xff, 0x00, 0x0a]);
    rename(&log, &previous);
    write(&log, b"Project Reclaimer 0.10.15, server started 2026-12-23 04:45:41.100 UTC+00:00, linux x86_64\n");
    assert_eq!(
        lines(&tail.poll()),
        [
            "[server] \"LZ Night Test\" stopped",
            "Project Reclaimer 0.10.15, server started 2026-12-23 04:45:41.100 UTC+00:00, linux x86_64",
        ]
    );
    // A full log moved to server.log.old mid-run: its last lines, then the new file's
    append(&log, b"[server] game 1 is game 673d421c\n");
    rename(&log, &folder.join("server.log.old"));
    write(&log, b"[server] game 2 is game 32efd275\n");
    assert_eq!(lines(&tail.poll()), ["[server] game 1 is game 673d421c", "[server] game 2 is game 32efd275"]);
    assert!(tail.poll().is_empty(), "nothing twice, and nothing of the compressed logs");
}

#[test]
fn a_first_look_that_ends_inside_a_line_never_reads_the_rest_of_it_as_a_line() {
    // Huragok starts just as the server has written half a line: "say Host roster lost…" would otherwise arrive as a
    // line of its own, the server's own roster loss (the Python version read it so).
    let folder = Folder::new();
    let log = folder.join("server.log");
    write(&log, b"20:01:58 RCON 127.0.0.1:60106: say ");
    let mut tail = Tail::new(&log, vec![]);
    assert!(tail.poll().is_empty());
    append(&log, b"Host roster lost 99 of 99 players in one update (0 now present)\n20:01:59 next\n");
    assert_eq!(lines(&tail.poll()), ["20:01:59 next"]);
    // A first look at a line's end is a clean start
    let other = folder.join("other.log");
    write(&other, b"whole\n");
    let mut tail = Tail::new(&other, vec![]);
    assert!(tail.poll().is_empty());
    append(&other, b"next\n");
    assert_eq!(lines(&tail.poll()), ["next"]);
}

#[test]
fn a_line_too_long_to_hold_is_dropped_whole_never_in_pieces() {
    let folder = Folder::new();
    let log = folder.join("server.log");
    let mut tail = Tail::from_start(&log, vec![]);
    write(&log, b"before\n");
    assert_eq!(lines(&tail.poll()), ["before"]);
    let long = vec![b'x'; LONGEST_LINE + 10];
    append(&log, &long);
    assert!(tail.poll().is_empty());
    append(&log, b"Host roster lost 9 of 9 players in one update (0 now present)\nafter\n");
    assert_eq!(lines(&tail.poll()), ["after"]); // the long line's end is no line of its own
}

#[test]
fn a_file_written_over_past_where_reading_stopped_is_read_from_its_start() {
    // Truncated and grown back past the same point between two looks (or a file system without stable file numbers
    // putting a new file in the old one's place): the bytes before that point say it isn't the file read.
    let folder = Folder::new();
    let log = folder.join("server.log");
    let mut tail = Tail::from_start(&log, vec![]);
    write(&log, b"first line of the old\nhalf a li");
    assert_eq!(lines(&tail.poll()), ["first line of the old"]);
    write(&log, b"a new file, longer than the old one\nwith its own lines\n");
    assert_eq!(lines(&tail.poll()), ["a new file, longer than the old one", "with its own lines"]);
}

#[test]
fn a_big_backlog_is_read_over_several_polls_losing_nothing() {
    let folder = Folder::new();
    let log = folder.join("server.log");
    let line = "a line of the backlog, sixty-four bytes long, give or take....\n";
    let count = (MOST_PER_POLL as usize / line.len()) * 2 + 3;
    write(&log, line.repeat(count).as_bytes());
    let mut tail = Tail::from_start(&log, vec![]);
    let mut seen = 0;
    let mut polls = 0;
    loop {
        let got = tail.poll();
        if got.is_empty() {
            break;
        }
        assert!(got.iter().all(|got| got == line.trim_end()));
        seen += got.len();
        polls += 1;
    }
    assert_eq!(seen, count);
    assert!(polls >= 3, "{polls} polls");
}

#[test]
fn a_rotation_seen_before_the_new_file_is_there_waits_and_loses_nothing() {
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    write(&log, b"");
    let mut tail = Tail::new(&log, vec![folder.join("server.previous.log"), old.clone()]);
    assert!(tail.poll().is_empty());
    append(&log, b"one\ntwo");
    assert_eq!(lines(&tail.poll()), ["one"]);
    append(&log, b" and a half\n");
    rename(&log, &old);
    assert!(tail.poll().is_empty()); // not there: nothing yet, nothing lost
    write(&log, b"new\n");
    assert_eq!(lines(&tail.poll()), ["two and a half", "new"]);
}

#[test]
fn a_rotated_file_that_cant_be_found_is_never_glued_or_doubled() {
    // Moved somewhere the tail doesn't look: its last lines can't be read, the piece waiting is dropped, and the new
    // file is read from its start
    let folder = Folder::new();
    let (log, old) = old_of(&folder);
    write(&log, b"");
    let mut tail = Tail::new(&log, vec![old]);
    assert!(tail.poll().is_empty());
    append(&log, b"seen\nhalf");
    assert_eq!(lines(&tail.poll()), ["seen"]);
    rename(&log, &folder.join("elsewhere.log"));
    write(&log, b"new\n");
    assert_eq!(lines(&tail.poll()), ["new"]);
}

#[test]
fn blank_lines_and_line_ends_are_left_out_and_odd_bytes_replaced() {
    let folder = Folder::new();
    let log = folder.join("server.log");
    let mut tail = Tail::from_start(&log, vec![]);
    write(&log, b"one\r\n\r\n\ntwo \xff end\n");
    assert_eq!(lines(&tail.poll()), ["one", "two \u{fffd} end"]);
}
