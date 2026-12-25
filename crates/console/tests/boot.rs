//! The console's boot: C's lines, from the clearance model the window's boot draws, at C's pace.

mod common;

use common::{World, row, snapshot};
use console::Page;
use console::link::{Connection, Incoming};
use ratatui::crossterm::event::KeyCode;
use service::clearance::{BootView, Facts};
use service::ipc::{Reply, Request};

fn facts() -> Facts {
    Facts { version: env!("CARGO_PKG_VERSION").into(), up: 3 * 3600, schema: "12".into(), database: "ok".into(), checked_ms: 4, ..Facts::default() }
}

/// The boot asked which plays, and answered with `mode`; the service up with two servers; the check's facts given.
fn booted(mode: &str) -> World {
    let mut world = World::new();
    world.console.play_boot();
    world.step(0.0);
    let (boot, _) = world.last(|r| matches!(r, Request::Boot { played: false })).expect("which boot plays is asked");
    world.up(snapshot(vec![row(1, "Big Team", 3), row(2, "Forge", 0)], Vec::new()));
    world.step(0.05);
    world.answer(boot, Reply { ok: true, boot: Some(BootView { mode: mode.into(), played: Some(1) }), ..Reply::default() });
    let (clearance, _) = world.last(|r| *r == Request::Clearance).expect("the check's facts are asked once the service answers");
    world.answer(clearance, Reply { ok: true, clearance: Some(facts()), ..Reply::default() });
    world
}

#[test]
fn the_full_boot_prints_the_parts_then_the_checks_lines_at_cs_pace_then_the_verdict_then_the_pages() {
    let mut world = booted("full");
    assert!(world.console.booting());
    let at = |world: &mut World, t: f64| {
        let step = t - world.now;
        world.step(step);
        world.screen()
    };
    let screen = at(&mut world, 0.3);
    assert!(screen.contains(&format!("Huragok {}  ·  Feet first into hell.", env!("CARGO_PKG_VERSION"))), "{screen}");
    assert!(screen.contains("|_||_|"), "the banner: {screen}");
    assert!(!screen.contains("HRGK"), "no part before its scene: {screen}");
    let screen = at(&mut world, 0.7);
    assert!(screen.contains("HRGK  Huragok") && !screen.contains("SUPT"), "{screen}");
    let screen = at(&mut world, 2.7);
    assert!(screen.contains("SUPT  Superintendent") && screen.contains("VRGL  Vergil") && !screen.contains("PARDON OUR DUST!"), "{screen}");
    // The check from 3.6 s, a line each tenth of a second
    let screen = at(&mut world, 3.65);
    assert!(screen.contains("PARDON OUR DUST! Checking the service, its connection, the database, 2 servers, the bot and open warnings."), "{screen}");
    assert!(screen.contains("[ ok ] Huragok service"), "{screen}");
    assert!(!screen.contains("Database"), "a line shows at its moment: {screen}");
    let screen = at(&mut world, 4.25);
    let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let flat = squash(&screen);
    for line in [
        format!("[ ok ] Huragok service    running {}, up 3h 0m", env!("CARGO_PKG_VERSION")),
        "[ ok ] Local connection   open, answered in 50 ms".into(),
        "[ ok ] Database           sound: schema 12, quick check ok".into(),
        "[ ok ] [1] Big Team       running, its console answers".into(),
        "[ ok ] [2] Forge          running, its console answers".into(),
        "[ -- ] Discord bot        off: not set up".into(),
        "[ ok ] Open warnings      none".into(),
    ] {
        assert!(flat.contains(&squash(&line)), "{line}\n{screen}");
    }
    assert!(!screen.contains("WELCOME!"), "the verdict waits a beat after the last line: {screen}");
    let screen = at(&mut world, 4.5);
    assert!(screen.contains("[^_^] WELCOME! ACCESS GRANTED! All clear: 2 servers and the database. The console opens."), "{screen}");
    assert!(!screen.to_lowercase().contains("window"), "the console's words, never the window's: {screen}");
    let screen = at(&mut world, 5.6);
    assert!(!world.console.booting(), "over once the verdict has held");
    assert!(screen.contains(" Servers ") && screen.contains("Big Team"), "then the pages: {screen}");
    // Never told it played: that's the window's full boot to remember
    assert!(world.fake.find(|r| matches!(r, Request::Boot { played: true })).is_empty());
}

#[test]
fn window_boot_quick_prints_the_check_alone_and_off_none_at_all() {
    let mut world = booted("quick");
    world.step(0.2);
    let screen = world.screen();
    assert!(screen.contains("PARDON OUR DUST!") && !screen.contains("HRGK  Huragok"), "{screen}");
    world.step(3.0);
    assert!(!world.console.booting());
    let mut world = booted("off");
    assert!(!world.console.booting(), "off: the pages at once");
    assert!(world.screen().contains("Big Team"));
}

#[test]
fn with_no_service_the_boot_still_ends_in_red_within_eleven_seconds_and_the_console_keeps_trying() {
    let mut world = World::new();
    world.console.set_auto_start(true);
    world.console.play_boot();
    world.fake.send(Incoming::State(Connection::NotRunning));
    world.step(0.0);
    assert_eq!(world.fake.starts(), 1, "started once as it opens, as the window does");
    let mut verdict_at = None;
    while world.console.booting() && world.now < 12.0 {
        world.step(0.1);
        if verdict_at.is_none() && world.screen().contains("PLEASE REMAIN CALM!") {
            verdict_at = Some(world.now);
        }
    }
    assert!(!world.console.booting() && world.now <= 11.2, "never past 11 s: {}", world.now);
    assert!(verdict_at.is_some(), "the verdict is said");
    world.fake.send(Incoming::State(Connection::NotRunning));
    let screen = world.screen();
    assert!(screen.contains("Huragok isn't running (data folder <data folder>)") && screen.contains("The console keeps trying."), "{screen}");
    world.press(KeyCode::Char('s'));
    assert_eq!(world.fake.starts(), 2, "s starts it");
    assert!(world.screen().contains("Starting Huragok"), "{}", world.screen());
}

#[test]
fn any_key_skips_the_boot_and_a_servers_number_skips_it_and_opens_the_server() {
    let mut world = booted("full");
    world.step(1.0);
    world.press(KeyCode::Char('z'));
    assert!(!world.console.booting());
    assert_eq!(world.console.page(), Page::Servers);
    let mut world = booted("full");
    world.console.show_page(Page::Log);
    world.press(KeyCode::Char('2'));
    assert!(!world.console.booting());
    assert_eq!(world.console.page(), Page::Servers);
    let screen = world.screen();
    assert!(screen.contains("port 46602"), "Forge is open: {screen}");
    let mut world = booted("full");
    world.press(KeyCode::Char('q'));
    assert!(world.console.quitting(), "q quits, even mid-boot");
}
