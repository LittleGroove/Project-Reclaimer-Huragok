//! Work that needs the server stopped (a Workshop update's swap, the program's old file removed): it runs between the
//! stop and the start, and never keeps the server down.

use superintendent::*;

use crate::harness::*;

const WORKSHOP: &str = "installing new Workshop versions";

fn restart_now(w: &mut World, reason: &str) {
    assert!(w.restart(Restart { countdown: Some(0), ..automatic(reason) }).ok);
}

#[test]
fn a_job_runs_while_the_server_is_stopped() {
    let mut w = World::up(0);
    w.add_job("broken", "a job that fails", JobRuns::Fails("disk full".into()));
    w.add_job("workshop", WORKSHOP, JobRuns::Says("Workshop updated: Hugegrass 13 Oct -> 18 Oct".into()));
    w.flag("workshop", Some("mod update waiting: Hugegrass"));
    assert!(w.detail().contains("mod update waiting: Hugegrass"), "{}", w.detail());
    w.flag("steamcmd", Some("! SteamCMD sign-in failed: press I to sign in again"));
    assert!(w.detail().starts_with("! SteamCMD"), "first, so the line shows it: {}", w.detail());
    w.flag("steamcmd", None);
    restart_now(&mut w, "installing a new version of Hugegrass");
    assert_eq!(w.ran, [("broken".to_string(), false), ("workshop".to_string(), false)], "each once, stopped");
    assert!(w.m.jobs().is_empty());
    assert_eq!(w.logged("a job that fails went wrong; starting it anyway: disk full"), 1);
    assert_eq!(w.logged("Workshop updated: Hugegrass 13 Oct -> 18 Oct"), 1);
    assert_eq!(w.starts.len(), 2, "and then it started again");
    assert_eq!(w.phase(), Phase::Booting);
    assert!(Phase::Preparing.is_busy());
}

#[test]
fn a_job_that_adds_itself_back_doesnt_keep_the_server_stopped() {
    // `dedicated mods` failing made the Workshop job add itself back while it ran; the manager ran it again and again
    // instead of starting, and the server stayed in PREPARING for good.
    let mut w = World::up(0);
    w.add_job("workshop", WORKSHOP, JobRuns::AddsItselfBack(WORKSHOP.into()));
    restart_now(&mut w, "new Workshop versions");
    assert_eq!(w.ran.len(), 1);
    assert_eq!(w.phase(), Phase::Booting);
    assert_eq!(w.starts.len(), 2);
    assert_eq!(w.m.jobs().iter().map(|job| job.key.as_str()).collect::<Vec<_>>(), ["workshop"], "for the next start");
}

#[test]
fn a_job_that_hangs_is_given_up_on_and_a_stop_calls_the_jobs_off() {
    let mut w = World::up(0);
    w.add_job("workshop", WORKSHOP, JobRuns::Hangs);
    restart_now(&mut w, "new Workshop versions");
    assert_eq!(w.phase(), Phase::Preparing, "stopped, and the job started");
    assert!(w.status_line().starts_with("PREPARING"));
    assert_eq!(w.detail(), "before it starts: installing new Workshop versions");
    w.pass(1199.0);
    assert_eq!(w.phase(), Phase::Preparing);
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Booting, "started anyway");
    assert_eq!(w.starts.len(), 2);
    assert!(w.m.jobs().is_empty());
    assert_eq!(w.count(&Effect::CancelJob { key: "workshop".into() }), 1);
    assert_eq!(w.logged("installing new Workshop versions took longer than 20m 00s; starting it anyway"), 1);
    w.connect(0);
    w.add_job("workshop", WORKSHOP, JobRuns::Hangs);
    restart_now(&mut w, "new Workshop versions");
    assert_eq!(w.phase(), Phase::Preparing);
    let answer = w.stop();
    assert!(answer.ok && answer.message.contains("called off"), "{answer:?}");
    assert_eq!(w.phase(), Phase::Idle);
    assert_eq!(w.count(&Effect::CancelJob { key: "workshop".into() }), 2);
    w.pass(1.0);
    assert_eq!(w.phase(), Phase::Idle);
    assert!(!w.m.record().wanted);
    assert_eq!(w.starts.len(), 2);
    assert_eq!(w.m.jobs().iter().map(|job| job.key.as_str()).collect::<Vec<_>>(), ["workshop"], "at the next start");
    // A late answer from the job given up on doesn't count
    w.feed(Input::JobDone { key: "workshop".into(), result: Ok("late".into()) });
    assert_eq!(w.logged("late"), 0);
}

#[test]
fn a_job_taken_back_before_it_runs_doesnt_run() {
    let mut w = World::up(0);
    w.add_job("workshop", WORKSHOP, JobRuns::Says("ran".into()));
    assert!(w.ask(Request::DropJob { key: "workshop".into() }).ok);
    assert!(!w.ask(Request::DropJob { key: "workshop".into() }).ok);
    restart_now(&mut w, "a restart");
    assert!(w.ran.is_empty());
}

#[test]
fn players_are_told_a_restart_that_waits_on_a_job_takes_a_few_minutes() {
    // The drain's job holds a server down for minutes (D48): its last line mustn't say "a minute or two" after its
    // players were told "a few minutes"; a plain restart's says it as before
    let mut w = World::up(3);
    w.add_job("mod-update-drain", "waiting while a mod goes in", JobRuns::Hangs);
    restart_now(&mut w, "a mod is updating");
    assert_eq!(w.says().last().unwrap(), "[-.-] PARDON OUR DUST! Server is restarting now: join again in a few minutes.");
    let mut plain = World::up(3);
    restart_now(&mut plain, "a restart");
    assert_eq!(plain.says().last().unwrap(), "[-.-] PARDON OUR DUST! Server is restarting now: join again in a minute or two.");
}
