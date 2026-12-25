//! The Discord page (the bot's state, switched on and off) and the Huragok page (Huragok's own settings, changed through
//! the same checked setting request the window and `huragok setting` send).

mod common;

use common::{World, row, snapshot};
use console::Page;
use ratatui::crossterm::event::KeyCode;
use service::feed::SettingRow;
use service::ipc::{DiscordChannel, DiscordView, Reply, Request};

#[test]
fn the_discord_page_says_where_the_bot_stands_never_its_token_and_switches_it() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Big Team", 0), row(2, "Forge", 0)], Vec::new()));
    world.console.show_page(Page::Discord);
    world.step(0.0);
    let (ticket, _) = world.last(|r| *r == Request::Discord).expect("read as the page shows");
    let view = DiscordView {
        mode: "bot".into(),
        phase: "online".into(),
        online: true,
        bot: "Huragok".into(),
        guild: "Nightshift".into(),
        has_token: true,
        problems: vec!["No staff role is set".into()],
        channels: vec![DiscordChannel { key: "staff".into(), id: "123".into(), name: "staff-room".into(), set: true, kinds: vec!["alerts-crashed".into()], readers: "private".into(), ..DiscordChannel::default() }],
        feeds_by_id: vec![(1, "456".into(), "big-team-feed".into())],
        ..DiscordView::default()
    };
    world.answer(ticket, Reply { ok: true, discord: Some(view), ..Reply::default() });
    let screen = world.screen();
    for line in ["online in Nightshift", "a token is set", "! No staff role is set", "staff", "#staff-room", "private", "#big-team-feed", "Forge"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    let before = world.fake.find(|r| *r == Request::Discord).len();
    world.step(3.1);
    assert_eq!(world.fake.find(|r| *r == Request::Discord).len(), before + 1, "read again every 3 s while it shows");
    world.press(KeyCode::Char('o'));
    assert!(world.screen().contains("Switch the Discord bot off?"));
    world.press(KeyCode::Char('y'));
    assert_eq!(world.last(|r| matches!(r, Request::DiscordSwitch { .. })).unwrap().1, Request::DiscordSwitch { on: false });
}

fn settings() -> Vec<SettingRow> {
    vec![
        SettingRow { key: "name".into(), title: "The Superintendent's name".into(), meaning: "What it's called in game.".into(), kind: "text".into(), value: "Superintendent".into(), default: "Superintendent".into(), when: "at once".into(), ..SettingRow::default() },
        SettingRow { key: "window.sound".into(), title: "Sounds in the window".into(), meaning: "The alert sound plays.".into(), kind: "flag".into(), value: "true".into(), default: "true".into(), when: "at once".into(), ..SettingRow::default() },
        SettingRow {
            key: "window.boot".into(),
            title: "The window's boot".into(),
            meaning: "How the boot plays.".into(),
            kind: "choice".into(),
            choices: vec!["full".into(), "quick".into(), "off".into()],
            value: "full".into(),
            default: "full".into(),
            when: "as the window next opens".into(),
            ..SettingRow::default()
        },
    ]
}

#[test]
fn the_huragok_page_shows_huragoks_own_settings_and_changes_them_through_the_checked_request() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Big Team", 0)], Vec::new()));
    world.console.show_page(Page::Huragok);
    world.step(0.0);
    let (ticket, _) = world.last(|r| *r == Request::Settings).expect("read as the page shows");
    world.answer(ticket, Reply { ok: true, settings: settings(), ..Reply::default() });
    let screen = world.screen();
    let version = format!("Huragok {}", env!("CARGO_PKG_VERSION"));
    for line in [version.as_str(), "data folder <data folder>", "servers folder <servers folder>", "The Superintendent's name", "Superintendent", "What it's called in game."] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    // Text: typed in a form, sent as typed for the service to check; its refusal said
    world.press(KeyCode::Enter);
    world.key(ratatui::crossterm::event::KeyEvent::new(KeyCode::Char('u'), ratatui::crossterm::event::KeyModifiers::CONTROL));
    world.type_text("Overseer");
    world.press(KeyCode::Enter);
    let (ticket, request) = world.last(|r| matches!(r, Request::Setting { .. })).unwrap();
    assert_eq!(request, Request::Setting { key: "name".into(), value: Some("Overseer".into()) });
    world.answer(ticket, Reply::no("name: too long"));
    assert!(world.screen().contains("name: too long"));
    // A flag flips at once
    world.press(KeyCode::Down);
    world.press(KeyCode::Enter);
    assert_eq!(world.last(|r| matches!(r, Request::Setting { .. })).unwrap().1, Request::Setting { key: "window.sound".into(), value: Some("false".into()) });
    // A choice is picked from its words
    world.press(KeyCode::Down);
    world.press(KeyCode::Enter);
    world.press(KeyCode::Right);
    world.press(KeyCode::Enter);
    assert_eq!(world.last(|r| matches!(r, Request::Setting { .. })).unwrap().1, Request::Setting { key: "window.boot".into(), value: Some("quick".into()) });
    // Back to its default, asked first
    world.press(KeyCode::Char('d'));
    assert!(world.screen().contains("Put The window's boot back to its default (full)?"));
    world.press(KeyCode::Char('y'));
    assert_eq!(world.last(|r| matches!(r, Request::Setting { .. })).unwrap().1, Request::Setting { key: "window.boot".into(), value: None });
}
