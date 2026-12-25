//! Crashes, failed starts, the backoff ladder and FAULTED.

use superintendent::*;

use crate::harness::*;

fn faulted_report(w: &World) -> String {
    w.events()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::Faulted { report, .. } => Some(report.join("\n")),
            _ => None,
        })
        .expect("a FAULTED event")
}

/// Started with a program that won't run: two failed starts, FAULTED.
fn faulted_world(config: Config) -> World {
    let mut w = World::booted(config, Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Faulted);
    w
}

#[test]
fn a_crash_backs_off_then_faults() {
    let mut w = World::up(0);
    w.crash(None);
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    assert!(w.status_line().starts_with("CRASHED - retry in"), "{}", w.status_line());
    assert!(w.saw("server.crashed") && !w.saw("server.stopped"), "a crash is never called a stop");
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 2);
    w.crash(None); // died while starting
    assert_eq!(w.phase(), Phase::Faulted);
    assert!(w.m.record().faulted && w.saved().faulted);
    assert!(w.saw("server.faulted") && w.status_line().contains("FAULTED"));
    assert!(faulted_report(&w).starts_with("Why         2 starts in a row failed"));
    // A start begins again from zero failures
    assert!(w.start().ok);
    assert_eq!(w.m.record().fail_count, 0);
    assert_eq!(w.phase(), Phase::Booting);
}

#[test]
fn a_ban_list_the_program_cant_read_is_named_as_the_cause_once() {
    let mut w = World::booted(config(), Kept::default());
    w.exit_lines = vec![
        "──── 2026-10-26 12:00:00 UTC · started by the Superintendent · project-reclaimer.exe dedicated run ────".into(),
        "Error: D:\\Hosts\\SERVERS\\LZ Test Server\\../../bans.json is not a valid ban list: UUID parsing failed: \
         invalid length: found 12 at line 9 column 29"
            .into(),
        "Error: Dedicated supervisor stopped (exit code: 1)".into(),
    ];
    w.pass(0.0);
    w.crash(Some(Exit::Code(1)));
    assert_eq!(w.phase(), Phase::Backoff);
    w.pass(5.0);
    w.crash(Some(Exit::Code(1)));
    assert_eq!(w.phase(), Phase::Faulted);
    let reason = w.m.record().fault_reason.clone().unwrap();
    assert!(reason.contains("can't read its ban list") && reason.contains("line 9 column 29"), "{reason}");
    assert!(reason.contains("bans.json"));
    assert_eq!(w.logged("it won't start"), 1, "said once, not at every try");
}

#[test]
fn a_crash_is_counted_once_however_many_ticks_follow_and_every_save_is_whole() {
    // In Python a record write that failed stopped the step half way, and the crash was counted again at every tick
    // until a write got through. Here a save is an effect: the machine moves on once, and each save is the whole row,
    // so the next one makes good a write that failed.
    let mut w = World::up(0);
    w.crash(None);
    for _ in 0..3 {
        w.pass(0.0);
    }
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    let counts: Vec<u32> = w
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Save(record) => Some(record.fail_count),
            _ => None,
        })
        .collect();
    assert!(counts.iter().all(|count| *count <= 1), "{counts:?}");
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Booting);
    let saved = w.saved();
    assert_eq!((saved.fail_count, saved.wanted, saved.last_start), (1, true, Some(w.wall())));
}

#[test]
fn faulted_is_a_pause_with_one_more_try_after_each_cool_down() {
    let mut w = faulted_world(config()); // max_failures 2, cool-downs [30, 60] minutes
    let faulted_at = w.wall();
    assert_eq!(w.m.record().retry_at, Some(faulted_at + std::time::Duration::from_secs(1800)));
    assert!(w.status_line().starts_with("FAULTED - tries again in 30m"), "{}", w.status_line());
    let detail = w.detail();
    assert!(detail.contains("next try at") && detail.contains("starting it tries now"), "{detail}");
    let report = faulted_report(&w);
    assert!(report.contains("Next try    at") && report.contains("then every 1h 0m"), "{report}");
    assert!(report.contains("until a run lasts 10m 00s"), "{report}");
    w.pass(1799.0);
    assert_eq!(w.phase(), Phase::Faulted);
    w.pass(1.0); // its cool-down is over: one try, which fails, so straight back
    assert_eq!((w.phase(), w.m.record().retries), (Phase::Faulted, 1));
    assert_eq!(w.m.record().retry_at, Some(w.wall() + std::time::Duration::from_secs(3600)), "the next: an hour");
    assert_eq!(w.times("server.fault_retry"), 1);
    w.launching = Launching::Starts; // whatever it was is over
    w.pass(3600.0);
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 1);
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(!w.m.record().faulted);
    assert_eq!(w.m.record().retries, 2);
    w.pass(600.0); // a run that lasts: back to normal
    assert_eq!((w.m.record().retries, w.m.record().fail_count), (0, 0));
    w.crash(None); // a crash now gets the usual ladder, not FAULTED at once
    assert_eq!(w.phase(), Phase::Backoff);
    assert_eq!(w.logged("STOPPED TRYING FOR NOW - it tries once more at"), 2, "at first, and after its first try");
    assert_eq!(w.logged("trying again after FAULTED (try 1): 2 starts in a row"), 1);
    assert_eq!(w.logged("back to normal after FAULTED: up 10m"), 1);
}

#[test]
fn a_person_wins_over_the_cool_down() {
    let mut w = faulted_world(config());
    assert_eq!(w.stop().message, "it will stay stopped", "whatever the cool-down said");
    w.pass(3600.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(!w.saw("server.fault_retry"));
    w.launching = Launching::Starts;
    assert!(w.start().ok, "a start: at once, from nothing");
    let record = w.m.record();
    assert_eq!((record.retry_at, record.retries, record.fail_count), (None, 0, 0));
    assert_eq!(w.phase(), Phase::Booting);
}

#[test]
fn without_cool_downs_faulted_waits_for_a_person() {
    let mut config = config();
    config.restarts.faulted_retry_minutes = vec![];
    let mut w = faulted_world(config);
    assert_eq!(w.m.record().retry_at, None);
    w.pass(86400.0);
    assert_eq!(w.phase(), Phase::Faulted);
    assert!(!w.saw("server.fault_retry"));
    assert_eq!(w.status_line(), "FAULTED - start it to retry");
    assert_eq!(w.logged("THE SERVER WILL NOT COME BACK ON ITS OWN"), 1);
}

#[test]
fn a_failed_start_command_counts_as_a_failure() {
    let mut w = World::booted(config(), Kept::default());
    w.launching = Launching::Fails("the program is missing".into());
    w.pass(0.0);
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Faulted);
    let reason = w.m.record().fault_reason.clone().unwrap();
    assert!(reason.contains("2 starts in a row") && !reason.contains("program is missing"), "{reason}");
    assert_eq!(w.logged("could not start: the program is missing"), 2);
}

#[test]
fn a_start_that_exits_sends_its_console_from_that_start() {
    let mut w = World::new();
    w.exit_lines = [
        "──── 2026-10-18 23:51:00 UTC · started by the Superintendent · old.exe dedicated run ────",
        "Error: an older run's problem",
        "──── 2026-10-18 23:51:24 UTC · started by the Superintendent · new.exe dedicated run ────",
        "Error: dedicated.toml: TOML parse error at line 47, column 1",
        "unknown field `auto_reload`, expected one of `game`, `content`",
    ]
    .map(String::from)
    .to_vec();
    w.crash(None); // it read its settings and stopped
    assert_eq!(w.phase(), Phase::Backoff);
    let failed = w.events().into_iter().find_map(|event| match event {
        Event::StartFailed { why, lines } => Some((why, lines)),
        _ => None,
    });
    let (why, lines) = failed.expect("a failed start");
    assert_eq!(why, "the server exited while it was starting");
    assert_eq!(lines, w.exit_lines[3..].to_vec());
}

#[test]
fn a_good_run_clears_the_failures_before_it() {
    let mut w = World::up(0);
    let back = |w: &mut World| {
        w.pass(5.0);
        w.connect(0);
        assert_eq!(w.phase(), Phase::Running);
    };
    w.crash(None); // right after starting: failure 1 of 2
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    back(&mut w);
    assert_eq!(w.m.record().fail_count, 1);
    w.pass(600.0); // up for good_run_seconds
    assert_eq!(w.m.record().fail_count, 0);
    w.crash(None); // after a long run: failure 1 again, not the second in a row
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
    back(&mut w);
    w.pass(598.0);
    assert_eq!(w.m.record().fail_count, 1);
    w.advance(2.0);
    w.crash(None); // dies as it passes good_run_seconds: the crash itself clears what came before
    assert_eq!((w.phase(), w.m.record().fail_count), (Phase::Backoff, 1));
}

#[test]
fn failures_climb_the_backoff_ladder_then_fault() {
    // With the default ladder (5 s, 10 s, 30 s, 1 min, 5 min) each failure waits the next rung, the last is reused,
    // and max_failures in a row fault it.
    let cases: [(u32, &[u64]); 2] = [(5, &[5, 10, 30, 60]), (7, &[5, 10, 30, 60, 300, 300])];
    for (max_failures, expected) in cases {
        let config = Config { restarts: Restarts { max_failures, ..Restarts::default() }, ..config() };
        let mut w = World::booted(config, Kept::default());
        w.launching = Launching::Fails("the program is missing".into());
        w.pass(0.0);
        let mut delays = Vec::new();
        while w.phase() != Phase::Faulted {
            assert_eq!(w.phase(), Phase::Backoff);
            let delay = w.m.retry_in(&w.now()).unwrap().as_secs();
            delays.push(delay);
            w.pass(delay as f64);
        }
        assert_eq!(delays, expected, "max_failures = {max_failures}");
    }
}

#[test]
fn a_restart_asked_during_a_failed_starts_clean_up_isnt_announced_as_one() {
    // R (or S) while a start that never came up was being stopped kept "coming back": the next first start was posted
    // as "It restarted", with an old reason (audit 2026-11, 1.6).
    let mut w = World::new();
    w.stops_end_it = false;
    w.pass(31.0); // ready_seconds passed with no sign of it: the start failed, and it's being ended
    assert_eq!(w.phase(), Phase::Stopping);
    assert_eq!(w.logged("the server never answered on RCON within 30s"), 1);
    assert_eq!(w.logged("ending the process: it never finished starting"), 1);
    assert!(w.restart(Restart::default()).ok);
    w.crash(Some(Exit::Code(0))); // the stop is done
    assert_eq!(w.phase(), Phase::Backoff);
    assert!(!w.status_line().starts_with("RESTARTING"));
    w.pass(6.0);
    w.connect(0);
    assert_eq!(w.phase(), Phase::Running);
    assert!(w.saw("server.ready") && !w.saw("server.restarted"));
}

#[test]
fn a_stop_asked_during_a_failed_starts_clean_up_ends_it_stopped_never_faulted() {
    // The stop was taken ("it will stay stopped") but the clean-up's end still counted the failure: at the last one
    // allowed, FAULTED and its alert on Discord, for a server a person had just stopped (audit 2026-12-07, E4)
    let mut w = World::new(); // starting; the test config allows 2 failures
    w.pass(31.0); // never answered: ended at once, failure 1
    assert_eq!(w.phase(), Phase::Backoff);
    w.pass(5.0);
    assert_eq!(w.phase(), Phase::Booting);
    w.stops_end_it = false;
    w.pass(31.0); // never answered again: its clean-up stop is under way
    assert_eq!(w.phase(), Phase::Stopping);
    let answer = w.ask(Request::Stop { immediate: false, reason: String::new(), manual: true, by: "Kilo".into() });
    assert!(answer.ok && answer.message.contains("stay stopped"), "{answer:?}");
    w.pass(6.0); // the clean-up's kill ends it
    assert!(!w.m.record().wanted);
    assert_eq!(w.phase(), Phase::Idle, "stopped, as asked");
    assert!(!w.saw("server.faulted"), "no alert that it stopped trying");
    assert!(!w.m.record().faulted);
    assert_eq!(w.m.record().fail_count, 1, "the failure before the stop is kept, this one isn't counted");
    assert!(w.log().lines().any(|line| line.ends_with("stopped")), "{}", w.log());
    let stopped = w.effects.iter().any(|e| *e == Effect::Event(Event::Stopped { by: "Kilo".into(), manual: true }));
    assert!(stopped, "said as the stop Kilo asked for: {:?}", w.names());
}

#[test]
fn a_start_that_never_answers_is_ended_after_five_seconds_of_asking() {
    let mut w = World::new();
    w.stops_end_it = false;
    w.pass(31.0);
    assert_eq!(w.stops(), 1);
    w.pass(4.0);
    assert_eq!(w.kills(), 0);
    w.pass(1.0); // a failed start's clean stop gets 5 s, not stop_timeout
    assert_eq!(w.kills(), 1);
    assert_eq!(w.phase(), Phase::Backoff, "ended: counted as a failed start");
}

#[test]
fn faulted_and_its_next_try_outlast_huragoks_own_restart() {
    // Reset as Huragok started again (a self-update), an autostart server's FAULTED and its cool-downs were gone, so
    // it was tried at once; one that doesn't autostart lost its try. Both stay as they were (decided 2 Nov 2026).
    let mut w = faulted_world(config());
    let (retry_at, reason) = (w.m.record().retry_at.unwrap(), w.m.record().fault_reason.clone());
    w.pass(600.0); // ten minutes into its half-hour cool-down, Huragok starts again
    let kept = Kept { record: w.saved(), ..Kept::default() };
    let mut again = World::at(config(), kept, w.wall(), 0); // a new process: a new monotonic origin
    again.pass(0.0);
    assert_eq!(again.phase(), Phase::Faulted);
    assert!(again.starts.is_empty(), "not tried at once");
    assert_eq!((again.m.record().retry_at, again.m.record().fault_reason.clone()), (Some(retry_at), reason));
    assert_eq!(again.logged("still FAULTED from before Huragok started: it tries again at"), 1);
    let left = retry_at.duration_since(again.wall()).as_secs();
    again.pass((left - 1) as f64);
    assert!(again.starts.is_empty());
    again.launching = Launching::Starts;
    again.pass(1.0); // its try, when it was due
    assert_eq!(again.m.record().retries, 1);
    assert_eq!(again.starts.len(), 1);
}
