//! The boot in the window (L2, picked 2026-12-03): A, Lights on, driven as the window opens with a clock
//! stepped a tenth of a second at a time. The full boot every day; the quick one when `window.boot` says so; the very
//! first start's full boot whatever it says; any key or a click skipping it, the window's own keys going on to do their
//! job; an alert waiting for it to end, then shown; past twelve servers a tally; no service, and the window opens
//! anyway, in red. Its connection is a stand-in that answers as the service would.

use std::cell::RefCell;
use std::rc::Rc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use eframe::egui::{Key, Modifiers};
use gui::Gui;
use gui::link::{Connection, Incoming, Link};
use lore::Page;
use service::clearance::{Bot, BootView, Facts, Mode};
use service::feed::{EventLine, Snapshot, Update};
use service::ipc::{Reply, Request, Row, Status};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
struct Wire {
    asked: Vec<Request>,
    incoming: Vec<Incoming>,
    replies: Vec<(Request, Reply)>,
}

struct FakeLink(Rc<RefCell<Wire>>);

impl Link for FakeLink {
    fn ask(&mut self, request: Request) -> u64 {
        let mut wire = self.0.borrow_mut();
        wire.asked.push(request.clone());
        let ticket = wire.asked.len() as u64;
        if let Some((_, reply)) = wire.replies.iter().find(|(r, _)| std::mem::discriminant(r) == std::mem::discriminant(&request)) {
            let reply = reply.clone();
            wire.incoming.push(Incoming::Reply { ticket, reply: Ok(Box::new(reply)) });
        }
        ticket
    }

    fn poll(&mut self) -> Vec<Incoming> {
        std::mem::take(&mut self.0.borrow_mut().incoming)
    }

    fn watch_console(&mut self, _server: Option<i64>) {}

    fn start_service(&mut self) {}
}

fn row(id: i64, name: &str, phase: &str, console: &str) -> Row {
    let status = match phase {
        "running" => "RUNNING  up 1h 2m",
        "backoff" => "CRASHED - retry in 5s",
        "faulted" => "FAULTED - start it to retry",
        _ => "stopped",
    };
    Row {
        id,
        name: name.into(),
        slug: name.to_lowercase().replace(' ', "-"),
        phase: phase.into(),
        status: status.into(),
        players: (phase == "running").then_some(2),
        console: console.into(),
        face: "[^_^]".into(),
        ..Row::default()
    }
}

fn snapshot_of(rows: Vec<Row>) -> Snapshot {
    let up = rows.iter().filter(|r| r.phase == "running").count();
    let status = Status {
        version: VERSION.into(),
        pid: 4242,
        data: "C:/huragok-data".into(),
        servers_folder: "C:/servers".into(),
        mood: format!("[^_^] SUPERINTENDENT · KEEP IT CLEAN! · {up} of {} servers up, 0 players on", rows.len()),
        rows,
        ..Status::default()
    };
    Snapshot { status, players: Vec::new(), in_force: Vec::new(), art: Vec::new() }
}

fn five() -> Snapshot {
    let names = ["Big Team", "Snipers", "Forge", "Firefight", "Swat"];
    snapshot_of(names.iter().enumerate().map(|(i, name)| row(i as i64 + 1, name, "running", "connected")).collect())
}

fn boot(mode: &str, played: Option<i64>) -> (Request, Reply) {
    (Request::Boot { played: false }, Reply { ok: true, boot: Some(BootView { mode: mode.into(), played }), ..Reply::default() })
}

fn clearance() -> (Request, Reply) {
    let bot = Bot { on: true, phase: "online".into(), online: true, guild: "Nightshift".into(), token: true, ..Bot::default() };
    let facts = Facts { version: VERSION.into(), up: 3 * 86400, schema: "7".into(), database: "ok".into(), checked_ms: 4, bot };
    (Request::Clearance, Reply { ok: true, clearance: Some(facts), ..Reply::default() })
}

/// The window opening on the Servers page with `snapshot`, standing with the service as `connection`, the boot asked
/// for as the program asks for it.
fn opening(connection: Connection, snapshot: Option<Snapshot>, replies: Vec<(Request, Reply)>) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    opening_stepped(0.1, connection, snapshot, replies)
}

/// [`opening`], its clock stepped `dt` at a time.
fn opening_stepped(dt: f32, connection: Connection, snapshot: Option<Snapshot>, replies: Vec<(Request, Reply)>) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    let wire = Rc::new(RefCell::new(Wire { replies, ..Wire::default() }));
    wire.borrow_mut().incoming.push(Incoming::State(connection));
    if let Some(snapshot) = snapshot {
        wire.borrow_mut().incoming.push(Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot) }));
    }
    let mut gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    gui.set_auto_start(false);
    gui.play_boot("NIGHTSHIFT-PC");
    // Built, it has drawn its first frame: the window has just opened
    let harness = Harness::builder().with_size([1180.0, 780.0]).with_step_dt(dt).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    (harness, wire)
}

/// The window's clock.
fn clock(harness: &Harness<'static, Gui>) -> f64 {
    harness.ctx.input(|input| input.time)
}

/// Seconds into the boot playing (none once it's over).
fn into(harness: &Harness<'static, Gui>) -> Option<f64> {
    harness.state().booting().map(|boot| boot.t(clock(harness)))
}

/// Steps until the boot playing is `t` seconds in (or over).
fn at(harness: &mut Harness<'static, Gui>, t: f64) {
    for _ in 0..400 {
        match into(harness) {
            Some(now) if now + 1e-9 < t => harness.step(),
            _ => return,
        }
    }
    panic!("the boot never reached {t} s");
}

/// Steps until the boot is over; returns the window's clock then.
fn until_over(harness: &mut Harness<'static, Gui>) -> f64 {
    for _ in 0..400 {
        if harness.state().booting().is_none() {
            return clock(harness);
        }
        harness.step();
    }
    panic!("the boot never ended");
}

fn steps(harness: &mut Harness<'static, Gui>, seconds: f64) {
    for _ in 0..(seconds * 10.0).round() as usize {
        harness.step();
    }
}

fn has(harness: &Harness<'static, Gui>, text: &str) -> bool {
    harness.query_by_label_contains(text).is_some()
}

#[test]
fn the_everyday_boot_is_the_full_one_frame_by_frame_and_ends_in_the_window_its_servers_already_watched() {
    let (mut harness, wire) = opening(Connection::Up, Some(five()), vec![boot("full", Some(1_700_000_000)), clearance()]);
    assert_eq!(harness.state().booting().map(|b| b.mode()), Some(Mode::Full));
    // The board warms up, its lamps on one by one: HURAGOK, not yet lit
    at(&mut harness, 0.3);
    harness.get_by_label("HURAGOK");
    harness.get_by_label("Huragok's boot: any key or a click skips it");
    // Huragok's three parts take the board in turn, the host's art (a placeholder for now) under it
    at(&mut harness, 3.2);
    harness.get_by_label("HURAGOK · HURAGOK · builds and mends: installing, updating, the GUI, the database");
    at(&mut harness, 4.7);
    assert!(has(&harness, "HURAGOK · SUPERINTENDENT · keeps the servers running"));
    at(&mut harness, 6.2);
    assert!(has(&harness, "HURAGOK · VERGIL · watches over the players"));
    // The check rolls in under the board, PARDON OUR DUST! on it; each line as the service knows it
    at(&mut harness, 7.9);
    harness.get_by_label("HURAGOK · PARDON OUR DUST! · Checking the service, its connection, the database, 5 servers, the bot and open warnings.");
    harness.get_by_label(&format!("Huragok service: running {VERSION}, up 3d 0h"));
    assert!(has(&harness, "Local connection: open, answered in "));
    harness.get_by_label("Database: sound: schema 7, quick check ok");
    harness.get_by_label("[1] Big Team: running, its console answers");
    assert!(!has(&harness, "Open warnings:"), "not shown yet: a line at a time");
    // The verdict, in the Superintendent's words; the face takes its face
    at(&mut harness, 9.2);
    harness.get_by_label("HURAGOK · WELCOME! ACCESS GRANTED! · All clear: 5 servers, the database and the bot. The window opens.");
    harness.get_by_label("Discord bot: online in Nightshift");
    harness.get_by_label("Open warnings: none");
    // It fades into the window: the servers there all along
    let over = until_over(&mut harness);
    assert!(over < 11.0, "{over}");
    assert!(!has(&harness, "WELCOME! ACCESS GRANTED!"));
    harness.get_by_label("SUPERINTENDENT · KEEP IT CLEAN! · 5 of 5 servers up, 0 players on");
    // Asked once each; the full boot counted as played
    let asked = wire.borrow().asked.clone();
    assert!(asked.contains(&Request::Boot { played: false }) && asked.contains(&Request::Boot { played: true }), "{asked:?}");
    assert_eq!(asked.iter().filter(|r| **r == Request::Clearance).count(), 1);
}

#[test]
fn quick_plays_the_check_alone_and_the_very_first_start_plays_the_full_boot_whatever_the_setting() {
    let (mut harness, wire) = opening(Connection::Up, Some(five()), vec![boot("quick", Some(1_700_000_000)), clearance()]);
    let began = clock(&harness);
    assert_eq!(harness.state().booting().map(|b| b.mode()), Some(Mode::Quick));
    at(&mut harness, 0.8);
    assert!(has(&harness, "PARDON OUR DUST!"), "the check at once, the board already lit");
    at(&mut harness, 2.1);
    assert!(has(&harness, "WELCOME! ACCESS GRANTED!"));
    let over = until_over(&mut harness);
    assert!(over - began < 3.6, "about 3 s: {}", over - began);
    assert!(!wire.borrow().asked.contains(&Request::Boot { played: true }), "nothing to tell: the full boot has played before");
    // Never played here: the full boot, whatever window.boot says, and it counts as played as it starts
    for mode in ["quick", "off"] {
        let (mut harness, wire) = opening(Connection::Up, Some(five()), vec![boot(mode, None), clearance()]);
        steps(&mut harness, 0.5);
        assert_eq!(harness.state().booting().map(|b| b.mode()), Some(Mode::Full), "{mode}");
        assert!(wire.borrow().asked.contains(&Request::Boot { played: true }), "{mode}");
    }
    // Off, once it has played: the window at once
    let (mut harness, _) = opening(Connection::Up, Some(five()), vec![boot("off", Some(1_700_000_000)), clearance()]);
    steps(&mut harness, 0.2);
    assert!(harness.state().booting().is_none());
    harness.get_by_label("SUPERINTENDENT · KEEP IT CLEAN! · 5 of 5 servers up, 0 players on");
}

#[test]
fn any_key_or_a_click_skips_it_and_the_windows_own_keys_skip_it_and_then_do_their_job() {
    let full = || opening(Connection::Up, Some(five()), vec![boot("full", Some(1)), clearance()]);
    // A key still down as the window opens doesn't skip it (its clock stepped finely to press one so soon)
    let (mut harness, _) = opening_stepped(0.02, Connection::Up, Some(five()), vec![boot("full", Some(1)), clearance()]);
    assert!(into(&harness).is_some_and(|t| t < 0.1), "{:?}", into(&harness));
    harness.key_press(Key::X);
    harness.step(); // the press and the release, a frame each
    assert!(into(&harness).is_some_and(|t| t < 0.15), "{:?}", into(&harness));
    assert!(harness.state().booting().is_some(), "too soon: a key held from opening the window");
    // A key a moment later skips it, and does nothing else
    let (mut harness, _) = full();
    at(&mut harness, 1.0);
    harness.key_press(Key::X);
    harness.run();
    assert!(harness.state().booting().is_none());
    assert!(!harness.state().ips_shown(), "X skipped the boot; it didn't show IPs too");
    // 2: skipped, and server 2 open
    let (mut harness, _) = full();
    at(&mut harness, 1.0);
    harness.key_press(Key::Num2);
    harness.run();
    assert!(harness.state().booting().is_none());
    harness.get_by_label("Console: Snipers");
    // G: the go-to list
    let (mut harness, _) = full();
    at(&mut harness, 3.0);
    harness.key_press(Key::G);
    harness.run();
    assert!(harness.state().booting().is_none());
    harness.get_by_label("Go to Big Team");
    // Ctrl+K (Cmd+K on a Mac): the palette, with the boot's own lines in it
    let (mut harness, wire) = full();
    at(&mut harness, 2.0);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    assert!(harness.state().booting().is_none());
    harness.get_by_label("Find anything Huragok can do").type_text("boot quick");
    harness.run();
    harness.get_by_label("The window's boot: quick");
    harness.key_press(Key::Enter);
    harness.run();
    assert!(wire.borrow().asked.contains(&Request::Setting { key: "window.boot".into(), value: Some("quick".into()) }));
    // ?: the field manual
    let (mut harness, _) = full();
    at(&mut harness, 8.0);
    harness.key_press(Key::Questionmark);
    harness.run();
    assert!(harness.state().booting().is_none());
    harness.get_by_label("The field manual");
    // A click anywhere
    let (mut harness, _) = full();
    at(&mut harness, 5.0);
    harness.get_by_label("Huragok's boot: any key or a click skips it").click();
    harness.run();
    assert!(harness.state().booting().is_none());
}

fn crash(id: i64) -> EventLine {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    EventLine {
        id,
        time,
        part: "SUPT".into(),
        level: "error".into(),
        server: Some(5),
        server_name: "Swat".into(),
        kind: "crash".into(),
        text: "its game stopped (exit code 3): crashed; trying again in 5 s".into(),
    }
}

#[test]
fn an_alert_while_it_plays_lets_it_finish_then_its_toast_and_banner_show_for_their_whole_time() {
    let (mut harness, wire) = opening(Connection::Up, Some(five()), vec![boot("full", Some(1)), clearance()]);
    at(&mut harness, 3.0);
    let came = clock(&harness);
    wire.borrow_mut().incoming.push(Incoming::Update(Update::Events { events: vec![crash(1)] }));
    harness.step();
    // The boot goes on; the alert is counted, its toast waits
    assert!(harness.state().booting().is_some());
    assert_eq!(harness.state().alerts().unseen_for(Page::Servers), 1);
    assert!(!has(&harness, "Swat · crashed ·"), "no toast over the boot");
    let over = until_over(&mut harness);
    harness.run();
    harness.get_by_label("Swat · crashed · its game stopped (exit code 3): crashed; trying again in 5 s");
    let banner = harness.state().alerts().banner.clone().expect("the crash banner");
    assert!(banner.born >= over - 1e-9, "the banner's 30 s from the boot's end");
    // Past the time the toast would have had from when the crash came, it's still there
    let life = gui::theme::current().time.toast_alert;
    let wait = came + life - clock(&harness) + 1.0;
    steps(&mut harness, wait);
    harness.get_by_label("Swat · crashed · its game stopped (exit code 3): crashed; trying again in 5 s");
}

#[test]
fn past_twelve_servers_one_line_counts_them_then_the_worst_five_and_how_many_more() {
    let mut rows: Vec<Row> = (1..=24).map(|i| row(i, &format!("Server {i:02}"), "running", "connected")).collect();
    rows[2] = row(3, "Lone Wolves", "backoff", "none");
    rows[6] = row(7, "Testing", "faulted", "none");
    rows[9] = row(10, "Grifball", "running", "not connected: nothing answers on its port");
    rows[12] = row(13, "Duos", "running", "not connected: nothing answers on its port");
    rows[15] = row(16, "Classic", "running", "not connected: nothing answers on its port");
    rows[18] = row(19, "Late Night", "backoff", "none");
    rows[21] = row(22, "Throwback", "idle", "none");
    let (mut harness, _) = opening(Connection::Up, Some(snapshot_of(rows)), vec![boot("quick", Some(1)), clearance()]);
    at(&mut harness, 2.4);
    harness.get_by_label("Servers 1-24: 17 fine, 1 stopped, 6 to look at");
    harness.get_by_label("[7] Testing: FAULTED: start it to retry");
    harness.get_by_label("[3] Lone Wolves: crashed: retry in 5s");
    harness.get_by_label("Late Night: crashed: retry in 5s");
    harness.get_by_label("Grifball: running, its console isn't answering: nothing answers on its port");
    harness.get_by_label("Duos: running, its console isn't answering: nothing answers on its port");
    harness.get_by_label("1 more: Classic: on the Servers page");
    harness.get_by_label("HURAGOK · DETOUR! PROCEED WITH CAUTION! · 6 servers to look at: the Servers page lists them, the worst first. The window opens now.");
}

#[test]
fn with_no_service_every_line_waits_then_the_verdict_is_red_and_the_window_opens_anyway_within_eleven_seconds() {
    let (mut harness, _) = opening(Connection::NotRunning, None, Vec::new());
    assert_eq!(harness.state().booting().map(|b| b.mode()), Some(Mode::Full), "nothing says otherwise: the full boot");
    at(&mut harness, 7.6);
    harness.get_by_label("Huragok service: starting it");
    harness.get_by_label("Database: waiting for the service");
    let over = until_over(&mut harness);
    assert!(over <= 11.0 + 0.2, "{over}");
    // The verdict came, in red, before the end
    let (mut harness, _) = opening(Connection::NotRunning, None, Vec::new());
    at(&mut harness, 9.8);
    harness.get_by_label("HURAGOK · PLEASE REMAIN CALM! · The service isn't answering. The window opens anyway and keeps trying; the Huragok page says why.");
    harness.get_by_label("Huragok service: not answering yet: the window keeps trying");
    harness.get_by_label("Servers: not known until the service answers");
    until_over(&mut harness);
    assert!(harness.query_by_label_contains("isn't running").is_some(), "the window says so, as it does without a boot");
}

/// The pictures of the real boot (run by hand: `HURAGOK_SHOTS=<folder> cargo test -p gui --test boot -- --ignored`;
/// needs a GPU adapter): the full boot frame by frame, the quick one, a check with trouble, past twelve servers, and
/// no service. Invented servers only.
#[test]
#[ignore]
fn screenshots_of_the_boot() {
    let Some(folder) = std::env::var_os("HURAGOK_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let shoot = |harness: &mut Harness<'static, Gui>, name: &str| {
        harness.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();
    };
    // The full boot, all clear
    let (mut harness, _) = opening(Connection::Up, Some(five()), vec![boot("full", Some(1)), clearance()]);
    for (t, name) in [
        (0.3, "full-01-power"),
        (0.8, "full-02-lamp-test"),
        (1.3, "full-03-asleep"),
        (2.0, "full-04-wakes-huragok-lights"),
        (3.2, "full-05-scene-huragok"),
        (4.7, "full-06-scene-superintendent"),
        (6.2, "full-07-scene-vergil"),
        (7.8, "full-08-the-check-rolls-in"),
        (9.2, "full-09-verdict-welcome"),
        (10.3, "full-10-fades-into-the-window"),
    ] {
        at(&mut harness, t);
        shoot(&mut harness, name);
    }
    until_over(&mut harness);
    harness.run();
    shoot(&mut harness, "full-11-the-window");
    // The quick boot
    let (mut harness, _) = opening(Connection::Up, Some(five()), vec![boot("quick", Some(1)), clearance()]);
    for (t, name) in [(0.8, "quick-01-the-check"), (2.2, "quick-02-verdict")] {
        at(&mut harness, t);
        shoot(&mut harness, name);
    }
    // Trouble: a crash, a console not answering, warnings open
    let mut rows = five().status.rows;
    rows[1].raised = vec![
        service::ipc::Warned { id: "a".into(), kind: "seen".into(), text: "a warning".into(), ..Default::default() },
        service::ipc::Warned { id: "b".into(), kind: "check".into(), text: "another".into(), ..Default::default() },
    ];
    rows[2].phase = "countdown".into();
    rows[2].status = "RESTART IN 4m 10s".into();
    rows[3] = row(4, "Firefight", "backoff", "none");
    rows[4].console = "not connected: nothing answers on its port".into();
    let (mut harness, _) = opening(Connection::Up, Some(snapshot_of(rows)), vec![boot("quick", Some(1)), clearance()]);
    at(&mut harness, 2.4);
    shoot(&mut harness, "check-trouble-verdict");
    // Past twelve servers
    let names = [
        "Big Team", "Snipers", "Forge", "Firefight", "Swat", "Rumble Pit", "Team Doubles", "Infection", "Grifball", "Race", "Living Dead",
        "Team Objective", "Action Sack", "Squad Battle", "Lone Wolves", "Team Snipers", "Customs", "Testing", "Night Shift", "Weekend Only",
        "Classic", "Throwback", "Late Night", "Duos",
    ];
    let mut many: Vec<Row> = names.iter().enumerate().map(|(i, name)| row(i as i64 + 1, name, "running", "connected")).collect();
    many[17] = row(18, "Testing", "faulted", "none");
    many[14] = row(15, "Lone Wolves", "backoff", "none");
    many[22] = row(23, "Late Night", "backoff", "none");
    many[5].console = "not connected: nothing answers on its port".into();
    many[8].console = "not connected: nothing answers on its port".into();
    many[13].console = "not connected: nothing answers on its port".into();
    many[23].console = "not connected: nothing answers on its port".into();
    many[20] = row(21, "Classic", "idle", "none");
    let (mut harness, _) = opening(Connection::Up, Some(snapshot_of(many)), vec![boot("quick", Some(1)), clearance()]);
    at(&mut harness, 2.6);
    shoot(&mut harness, "check-tally-past-twelve");
    // No service: every line waiting, then red
    let (mut harness, _) = opening(Connection::NotRunning, None, Vec::new());
    at(&mut harness, 8.6);
    shoot(&mut harness, "no-service-waiting");
    at(&mut harness, 9.8);
    shoot(&mut harness, "no-service-verdict");
}
