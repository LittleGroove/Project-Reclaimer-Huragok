//! The program's console: `dedicated run`'s own supervisor, 0.9's words and 0.10's.

use serverlog::*;

use crate::harness::*;

#[test]
fn the_09_supervisors_starts_crashes_and_reloads() {
    assert_eq!(
        console("23:56:23 [LZ Test Server] started (process 24264); players join at 203.0.113.7:49176."),
        Some(ConsoleEvent::Started {
            server: s("LZ Test Server"),
            pid: 24264,
            address: some("203.0.113.7:49176"),
            port: None,
            game: None
        })
    );
    let crashed = parse_console_line(
        "23:54:21 [LZ Test Server] stopped: Engine probe worker failed: exit code: 1; restarting in 5 s. See \
         D:\\x\\data\\lz-test-server\\server.log.",
    )
    .expect("read");
    assert_eq!(crashed.clock, clock(23, 54, 21));
    assert_eq!(
        crashed.event,
        ConsoleEvent::Crashed {
            server: s("LZ Test Server"),
            reason: s("Engine probe worker failed: exit code: 1"),
            kind: CrashKind::EngineExit,
            uptime: None,
            wait: some("5 s")
        }
    );
    let Some(ConsoleEvent::Crashed { kind, .. }) = console(
        "[Big Team Battle] stopped: its game stopped responding for five minutes; restarting in 5 s. See data.",
    ) else {
        panic!("not read")
    };
    assert_eq!(kind, CrashKind::Hang);
    assert_eq!(console("23:53:53 Configuration reloaded."), Some(ConsoleEvent::Reloaded));
    assert_eq!(console("All servers stopped."), Some(ConsoleEvent::AllStopped));
    assert_eq!(console("[LZ Test Server] RCON listening on TCP 127.0.0.1:49176."), None);
}

#[test]
fn the_servers_workshop_lines_become_events() {
    assert_eq!(
        console("Workshop 2984061723: acquiring from Steam"),
        Some(ConsoleEvent::Workshop { item: 2984061723, text: s("acquiring from Steam") }) // digits become a number
    );
    let Some(ConsoleEvent::Workshop { item, text }) = console(
        "Error: Workshop 2984061723: MCC's Steam runtime was not found. On a headless server configure [workshop] \
         steamcmd and username after signing into SteamCMD once.",
    ) else {
        panic!("not read")
    };
    assert!(item == 2984061723 && text.starts_with("MCC's Steam runtime"));
    let skipped = console(
        r"Skipped map package D:\x\content\Mods\Workshop\3333333333\maps\fixed.map: Map needs matching .mapinfo metadata",
    )
    .expect("read");
    assert_eq!(
        skipped,
        ConsoleEvent::MapSkipped {
            path: s(r"D:\x\content\Mods\Workshop\3333333333\maps\fixed.map"),
            reason: s("Map needs matching .mapinfo metadata")
        }
    );
    assert_eq!((skipped.name(), ConsoleEvent::Workshop { item: 1, text: s("") }.name()), ("server.map_skipped", "server.workshop"));
    assert_eq!(console("11:08:37 Checking the configuration (its files changed)…"), None);
}

#[test]
fn the_010_console_lines_are_read() {
    let cases = [
        (
            r#"[server] "LZ Test Server" on port 49176: Death Race on Road Course (pid 4312)"#,
            ConsoleEvent::Started {
                server: s("LZ Test Server"),
                pid: 4312,
                address: None,
                port: Some(49176),
                game: some("Death Race on Road Course"),
            },
        ),
        (
            r#"[server] "LZ Test Server" stopped after 35 s (code -1073741819): starting again in 1 s. See D:\x\server.log"#,
            ConsoleEvent::Crashed {
                server: s("LZ Test Server"),
                reason: s("code -1073741819"),
                kind: CrashKind::Other,
                uptime: some("35 s"),
                wait: some("1 s"),
            },
        ),
        (
            r#"[server] "LZ Test Server" stopped answering: starting it again"#,
            ConsoleEvent::Crashed {
                server: s("LZ Test Server"),
                reason: s("stopped answering"),
                kind: CrashKind::Hang,
                uptime: None,
                wait: None,
            },
        ),
        (
            r#"[server] "LZ Test Server" ran out of memory again: it will keep failing to start until memory is freed."#,
            ConsoleEvent::Crashed {
                server: s("LZ Test Server"),
                reason: s("ran out of memory again"),
                kind: CrashKind::Memory,
                uptime: None,
                wait: None,
            },
        ),
        (
            r#"[server] "LZ Test Server": the engine ended; starting it again with the next game"#,
            ConsoleEvent::Crashed {
                server: s("LZ Test Server"),
                reason: s("the engine ended"),
                kind: CrashKind::EngineExit,
                uptime: None,
                wait: None,
            },
        ),
        ("[reload] Configuration reloaded.", ConsoleEvent::Reloaded),
        ("[reload] Configuration reloaded: nothing changed.", ConsoleEvent::Reloaded),
        ("[server] every server is stopped", ConsoleEvent::AllStopped),
        (
            "[update] Project Reclaimer 0.10.1 is in place: stopping every server to start it",
            ConsoleEvent::Updating { version: some("0.10.1") },
        ),
        ("[update] downloading Project Reclaimer 0.10.1", ConsoleEvent::UpdateDownloading { version: s("0.10.1") }),
        (
            "[update] automatic updates: checking now and hourly; an update restarts every server",
            ConsoleEvent::SelfUpdate { text: s("automatic updates: checking now and hourly; an update restarts every server") },
        ),
        ("[workshop] 2222222222: installed", ConsoleEvent::Workshop { item: 2222222222, text: s("installed") }),
        (
            "[workshop] 2222222222: downloading the version of 6 Nov 2026 (installed: 3 Nov 2026)",
            ConsoleEvent::Workshop { item: 2222222222, text: s("downloading the version of 6 Nov 2026 (installed: 3 Nov 2026)") },
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(console(line), Some(expected), "{line}");
    }
    // 0.9's, as before
    assert_eq!(console("Update installed; restarting all servers."), Some(ConsoleEvent::Updating { version: None }));
    assert!(matches!(console("[Alpha] started (process 12); players join at 1.2.3.4:49176."), Some(ConsoleEvent::Started { .. })));
    // The servers' own lines in the console are server.log's, read there
    assert_eq!(console("[LZ Test Server] [server] game over: 1 players in the results"), None);
    assert_eq!(console(&format!("[LZ Test Server] [server] player #1 joined: {KEY} from 203.0.113.9:44330")), None);
}

#[test]
fn the_programs_own_update_lines_are_read() {
    assert_eq!(
        console("Automatic updates enabled: checking now and hourly; updates restart all servers."),
        Some(ConsoleEvent::SelfUpdate { text: s("Automatic updates enabled: checking now and hourly; updates restart all servers") })
    );
    assert!(matches!(
        console("Automatic updates requested, but the update feed is disabled (local build or RECLAIMER_UPDATE_URL=off)."),
        Some(ConsoleEvent::SelfUpdate { .. })
    ));
    assert_eq!(console("Downloading Project Reclaimer 0.9.19..."), Some(ConsoleEvent::UpdateDownloading { version: s("0.9.19") }));
    assert_eq!(
        parse_console_line("11:08:01 Automatic update failed; retrying in an hour: The download stopped before it finished. Try again."),
        Some(Parsed {
            clock: clock(11, 8, 1),
            event: ConsoleEvent::UpdateFailed { reason: s("The download stopped before it finished. Try again"), version: None }
        })
    );
    // 0.10's own updater, off and failing
    assert!(matches!(
        console("[update] auto_update is on, but this build has no release feed (a local build, or RECLAIMER_UPDATE_URL=off)"),
        Some(ConsoleEvent::SelfUpdate { .. })
    ));
    assert_eq!(
        console("[update] the automatic update failed, trying again in an hour: The update check failed: timed out"),
        Some(ConsoleEvent::UpdateFailed { reason: s("The update check failed: timed out"), version: None })
    );
    assert_eq!(
        console("[update] 0.10.1 was not put in place, the servers keep running: Access is denied"),
        Some(ConsoleEvent::UpdateFailed { reason: s("Access is denied"), version: some("0.10.1") })
    );
}

#[test]
fn a_crash_is_known_by_its_words() {
    let cases = [
        ("its game stopped responding for five minutes", CrashKind::Hang),
        ("stopped answering", CrashKind::Hang),
        ("ran out of memory again", CrashKind::Memory),
        ("the engine ended", CrashKind::EngineExit),
        ("it had to return to MCC's menus", CrashKind::Menus),
        ("it could not recover", CrashKind::Error),
        ("a panic in the engine", CrashKind::Panic),
        ("Engine probe worker failed: exit code: 1", CrashKind::EngineExit),
        ("code -1073741819", CrashKind::Other),
    ];
    for (reason, kind) in cases {
        assert_eq!(crash_kind(reason), kind, "{reason}");
    }
    assert_eq!(CrashKind::EngineExit.word(), "engine_exit");
}

#[test]
fn a_real_crash_whose_reason_has_brackets_of_its_own_is_read() {
    // Decided 4 December 2026: the supervisor quotes the game's exception in brackets inside its own,
    // and `[^)]*` read the line as nothing, so a real crash was never said. 0.10.12's, provoked on a test server of
    // its own, then 0.10.8's from a live server (21 November 2026); their paths put plainly
    let provoked = r#"[server] "Health Crash" stopped after 757 s (it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10)); if this keeps happening, send its log with a bug report): starting again in 1 s. See C:\Servers\Health Crash\data\health-crash\server.log."#;
    assert_eq!(
        console(provoked),
        Some(ConsoleEvent::Crashed {
            server: s("Health Crash"),
            reason: s("it crashed (exception 0xc0000005 at 0x10 (info 0x8 0x10)); if this keeps happening, send its log with a bug report"),
            kind: CrashKind::Exception,
            uptime: some("757 s"),
            wait: some("1 s"),
        })
    );
    let live = r#"[server] "LZ Night Test" stopped after 1368 s (it crashed (exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10)); if this keeps happening, send its log with a bug report): starting again in 1 s. See D:\Servers\LZ Night Test\data\lz-night-test\server.log."#;
    let Some(ConsoleEvent::Crashed { reason, kind, uptime, .. }) = console(live) else { panic!("read") };
    assert_eq!((kind, uptime.as_deref()), (CrashKind::Exception, Some("1368 s")));
    assert!(reason.starts_with("it crashed (exception 0xc0000005 at 0x2d7dbbecfff (info 0x0 0x10));"), "{reason}");
    // 0.10.12's other reasons (its strings), each with brackets of its own
    let panic = r#"[server] "Health Crash" stopped after 12 s (it crashed (a panic; its log has the details)): starting again in 5 s. See C:\x\server.log."#;
    assert!(matches!(console(panic), Some(ConsoleEvent::Crashed { kind: CrashKind::Panic, .. })));
    let error = r#"[server] "Health Crash" stopped after 90 s (its game met an error it could not recover from (Halo 3's error 11)): starting again in 1 s. See C:\x\server.log."#;
    assert!(matches!(console(error), Some(ConsoleEvent::Crashed { kind: CrashKind::Error, .. })));
    assert_eq!(CrashKind::Exception.word(), "exception");
}
