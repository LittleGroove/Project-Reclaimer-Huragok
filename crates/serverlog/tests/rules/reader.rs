//! One server's server.log, from the file to its events: the tail, the parser, and what one line tells a later one.

use serverlog::*;

use crate::harness::*;

fn names(events: &[Parsed<LogEvent>]) -> Vec<&'static str> {
    events.iter().map(|parsed| parsed.event.name()).collect()
}

#[test]
fn the_reader_names_a_leaving_player_by_their_key() {
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    write(&log, b"");
    let mut reader = LogReader::server_log(folder.path());
    assert!(reader.poll().is_empty());
    append(
        &log,
        format!(
            "[server] player #3 joined: {KEY} from 203.0.113.9:51234\n\
             [online] connected to 0x0123456789abcdef at 203.0.113.9:51234\n\
             [looks] 0x0123456789abcdef's player Bravo proved their identity\n\
             [server] player #3 (Bravo) left: closed by the peer (0)\n\
             [server] player #4 () left: timed out\n"
        )
        .as_bytes(),
    );
    let events = reader.poll();
    assert_eq!(names(&events), ["log.admitted", "log.connected", "log.identified", "log.left", "log.left"]);
    assert_eq!(
        events[3].event,
        LogEvent::Left { number: 3, name: s("Bravo"), reason: some("closed by the peer (0)"), id: some(KEY) }
    );
    assert_eq!(events[4].event, LogEvent::Left { number: 4, name: s(""), reason: some("timed out"), id: None });
    assert_eq!(reader.keys_kept(), 0); // the key went with the leave
}

#[test]
fn a_say_that_reads_like_a_roster_loss_is_only_a_command() {
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    write(&log, b"");
    let mut reader = LogReader::server_log(folder.path());
    reader.poll();
    let forged = "Host roster lost 99 of 99 players in one update (0 now present): gg";
    append(
        &log,
        format!(
            "20:01:58 RCON 127.0.0.1:60106 as Alice: say {forged}\n\
             20:01:59 RCON 127.0.0.1:60106: say {forged}\n\
             20:02:00 Refused Bravo from 203.0.113.4 (player ID {}): You are banned from this server. Reason: {forged}\n",
            id_of('d')
        )
        .as_bytes(),
    );
    assert_eq!(names(&reader.poll()), ["log.rcon_command", "log.rcon_command"]);
}

#[test]
fn a_player_connecting_and_every_line_after_them_arrive() {
    // The live 0.4.3 host: the line's player name clashed with the event's own, so every connect killed the file
    // watcher and lost the lines read with it. Here a line that can't be read (bytes that aren't UTF-8, a number too
    // big to hold) never costs the lines after it either.
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    write(&log, b"");
    let mut reader = LogReader::server_log(folder.path());
    reader.poll();
    let mut bytes = format!("17:12:11 Bravo connected from 203.0.113.4 (player ID {}, ping 31 ms).\n", id_of('d')).into_bytes();
    bytes.extend_from_slice(b"17:12:20 \xff\xfe not text\n");
    bytes.extend_from_slice(b"17:12:21 Applied 99999999999999999999 native game option overrides for Slayer\n");
    bytes.extend_from_slice(b"17:12:30 Community roster: Bravo joined the server\n");
    bytes.extend_from_slice(b"17:12:31 Host roster lost 1 of 1 player in one update (0 now present)\n");
    append(&log, &bytes);
    let events = reader.poll();
    assert_eq!(names(&events), ["log.connected", "log.joined", "log.roster_lost"]);
    assert_eq!(events[0].event, LogEvent::Connected { name: s("Bravo"), id: id_of('d') });
    assert_eq!(events[1].clock, clock(17, 12, 30));
}

#[test]
fn a_roster_loss_in_the_log_file_arrives_from_the_reader() {
    // The first look starts at the end of a log that was already there; the loss after it is read (the watchdog's
    // restart is the watchdog's)
    let folder = Folder::new();
    let log = folder.join(SERVER_LOG);
    write(&log, b"04:12:00 Online: players join at 203.0.113.7:49176.\n");
    let mut reader = LogReader::server_log(folder.path());
    assert!(reader.poll().is_empty());
    append(&log, b"04:12:09 Host roster lost 28 of 28 players in one update (0 now present): {}\n");
    assert_eq!(
        reader.poll(),
        [Parsed { clock: clock(4, 12, 9), event: LogEvent::RosterLost { lost: 28, of: 28, present: 0, details: some("{}") } }]
    );
}

#[test]
fn the_keys_waiting_for_a_leave_are_capped_oldest_first() {
    let mut reader = LogReader::new(Tail::new(Folder::new().join("unused.log"), vec![]));
    let key = |n: usize| format!("{n:064x}");
    for n in 0..KEYS_KEPT + 10 {
        reader.read(&format!("[server] player #{n} joined: {} from 203.0.113.9:5000", key(n)));
    }
    assert_eq!(reader.keys_kept(), KEYS_KEPT);
    // The oldest are forgotten: their leave has no key; a recent one's has
    let Some(Parsed { event: LogEvent::Left { id, .. }, .. }) = reader.read("[server] player #0 (A) left") else { panic!() };
    assert_eq!(id, None);
    let last = KEYS_KEPT + 9;
    let Some(Parsed { event: LogEvent::Left { id, .. }, .. }) = reader.read(&format!("[server] player #{last} (B) left")) else {
        panic!()
    };
    assert_eq!(id, Some(key(last)));
    // A number let in again keeps only its newest key
    reader.read(&format!("[server] player #7000 joined: {KEY} from 203.0.113.9:5000"));
    reader.read(&format!("[server] player #7000 joined: {OTHER} from 203.0.113.9:5001"));
    let Some(Parsed { event: LogEvent::Left { id, .. }, .. }) = reader.read("[server] player #7000 (C) left") else { panic!() };
    assert_eq!(id, some(OTHER));
}

#[test]
fn the_version_given_to_the_reader_narrows_its_lines() {
    let mut reader = LogReader::new(Tail::new(Folder::new().join("unused.log"), vec![]));
    let joined = "Community roster: Zed joined the server";
    assert!(reader.read(joined).is_some());
    reader.set_version(Version::parse("0.10.10"));
    assert_eq!(reader.version(), Some(Version::new(0, 10, 10)));
    assert_eq!(reader.read(joined), None);
}
