//! The Log page (events as they come, a server's console, a filter) and the Alerts page (what deserves attention since
//! the console opened).

mod common;

use common::{World, row, snapshot};
use console::Page;
use console::link::Incoming;
use ratatui::crossterm::event::KeyCode;
use service::feed::{EventLine, Update};
use service::output::{ConsoleLine, Tone};

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

fn event(id: i64, part: &str, level: &str, server: Option<(i64, &str)>, kind: &str, text: &str) -> EventLine {
    EventLine {
        id,
        time: now(),
        part: part.into(),
        level: level.into(),
        server: server.map(|(id, _)| id),
        server_name: server.map(|(_, name)| name.to_owned()).unwrap_or_default(),
        kind: kind.into(),
        text: text.into(),
    }
}

fn events(world: &mut World, events: Vec<EventLine>) {
    world.fake.send(Incoming::Update(Update::Events { events }));
    world.step(0.0);
}

#[test]
fn the_log_follows_new_lines_filters_them_and_shows_a_servers_console() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Alpha", 0), row(2, "Bravo", 0)], Vec::new()));
    world.console.show_page(Page::Log);
    events(
        &mut world,
        vec![
            event(1, "SUPT", "info", Some((1, "Alpha")), "start", "Alpha started"),
            event(2, "VRGL", "warning", Some((2, "Bravo")), "moderation", "Host muted Charlie from 203.0.113.5"),
            event(3, "HRGK", "error", None, "log", "the database is busy"),
        ],
    );
    let screen = world.screen();
    for line in ["Events · every part · every server", "following", "SUPT [Alpha] Alpha started", "VRGL [Bravo] ! Host muted Charlie from ███.███.███.███", "HRGK !! the database is busy"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    world.press(KeyCode::Char('p')); // HRGK
    world.press(KeyCode::Char('p')); // SUPT
    let screen = world.screen();
    assert!(screen.contains("Alpha started") && !screen.contains("Charlie") && screen.contains("Events · SUPT"), "{screen}");
    world.press(KeyCode::Char('p'));
    world.press(KeyCode::Char('p')); // every part again
    world.press(KeyCode::Char('v')); // Alpha
    world.press(KeyCode::Char('v')); // Bravo
    let screen = world.screen();
    assert!(screen.contains("Charlie") && !screen.contains("Alpha started"), "{screen}");
    world.press(KeyCode::Char('v'));
    world.press(KeyCode::Char('/'));
    world.type_text("DATABASE busy");
    world.press(KeyCode::Enter);
    let screen = world.screen();
    assert!(screen.contains("the database is busy") && !screen.contains("Alpha started") && screen.contains("holding \"DATABASE busy\""), "{screen}");
    world.press(KeyCode::Char('/'));
    world.key(ratatui::crossterm::event::KeyEvent::new(KeyCode::Char('u'), ratatui::crossterm::event::KeyModifiers::CONTROL));
    world.press(KeyCode::Enter);
    // Following, then looking back, then following again
    let many: Vec<EventLine> = (10..200).map(|id| event(id, "SUPT", "info", Some((1, "Alpha")), "log", &format!("line {id}"))).collect();
    events(&mut world, many);
    assert!(world.screen().contains("line 199"), "the newest at the bottom");
    world.press(KeyCode::PageUp);
    let screen = world.screen();
    assert!(!screen.contains("line 199") && screen.contains("lines back · End follows"), "{screen}");
    events(&mut world, vec![event(300, "SUPT", "info", Some((1, "Alpha")), "log", "line 300")]);
    world.press(KeyCode::End);
    assert!(world.screen().contains("line 300"));
    // A server's console: the feed asked for it, its lines in their tones
    world.press(KeyCode::Char('c'));
    assert_eq!(world.fake.console(), Some(1));
    let lines = vec![ConsoleLine { text: "[server] map loaded".into(), tone: Tone::Plain }, ConsoleLine { text: "[server] crashed".into(), tone: Tone::Bad }];
    world.fake.send(Incoming::Update(Update::Console { server: 1, lines, history: true, dropped: 0 }));
    let screen = world.screen();
    assert!(screen.contains("Console: Alpha") && screen.contains("[server] map loaded") && screen.contains("[server] crashed"), "{screen}");
    world.console.show_page(Page::Servers);
    world.step(0.0);
    assert_eq!(world.fake.console(), None, "the console comes only while the log shows it");
}

#[test]
fn an_alert_counts_on_its_tab_until_the_alerts_page_is_looked_at_and_history_never_counts() {
    let mut world = World::new();
    events(&mut world, vec![event(1, "SUPT", "error", Some((1, "Alpha")), "crash", "Alpha crashed before the console opened")]);
    world.up(snapshot(vec![row(1, "Alpha", 0)], Vec::new()));
    events(&mut world, vec![event(1, "SUPT", "error", Some((1, "Alpha")), "crash", "Alpha crashed before the console opened")]);
    assert!(!world.screen().contains("Alerts (1)"), "what was there as it opened is history");
    events(
        &mut world,
        vec![
            event(2, "SUPT", "error", Some((1, "Alpha")), "crash", "Alpha's game crashed: trying again in 5s"),
            event(3, "VRGL", "warning", Some((1, "Alpha")), "call", "Bravo called for staff: griefing"),
            event(4, "SUPT", "info", Some((1, "Alpha")), "start", "Alpha started"),
        ],
    );
    let screen = world.screen();
    assert!(screen.contains("Alerts (2)") && screen.contains("● ALERT"), "{screen}");
    world.console.show_page(Page::Alerts);
    let screen = world.screen();
    for line in ["crashed", "Alpha's game crashed: trying again in 5s", "a call for staff", "Bravo called for staff: griefing"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    assert!(!screen.contains("Alerts (2)"), "seen as the page shows");
    world.press(KeyCode::Down);
    world.press(KeyCode::Enter);
    assert_eq!(world.console.page(), Page::Servers, "Enter opens its server");
    assert!(world.screen().contains("port 46601"));
    world.step(16.0);
    assert!(world.screen().contains("● ALL CLEAR"), "{}", world.screen());
}
