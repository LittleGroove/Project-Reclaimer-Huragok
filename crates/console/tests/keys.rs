//! The keys: the help line, every key on the `?` page, moving between pages, quitting.

mod common;

use common::{World, row, snapshot};
use console::{GLOBAL_KEYS, Page};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[test]
fn the_help_line_lists_the_pages_keys_and_question_mark_every_key_of_every_page() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Alpha", 0)], Vec::new()));
    let screen = world.screen();
    for word in ["s start", "r restart", "c cancel", "Tab page", "? keys", "q quit"] {
        assert!(screen.contains(word), "{word}\n{screen}");
    }
    world.press(KeyCode::Char('?'));
    // Scrolled through, every key's line shows once
    let mut seen = String::new();
    for _ in 0..40 {
        seen.push_str(&world.screen());
        world.press(KeyCode::PageDown);
    }
    let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let seen = squash(&seen.replace('│', " "));
    for (key, _, does) in GLOBAL_KEYS {
        assert!(seen.contains(&squash(&format!("{key} {does}"))) || seen.contains(&squash(does).split(' ').take(6).collect::<Vec<_>>().join(" ")), "{key}: {does}");
    }
    for page in Page::ALL {
        for (key, _, does) in console::pages::keys(page) {
            let start: String = squash(does).split(' ').take(5).collect::<Vec<_>>().join(" ");
            assert!(seen.contains(&start), "{}: {key} {does}", page.title());
        }
    }
    world.press(KeyCode::Esc);
    assert!(!world.screen().contains("Every key"));
    assert!(!world.console.quitting(), "Esc closed it, and didn't quit");
}

#[test]
fn tab_and_the_function_keys_move_between_pages_and_q_esc_and_ctrl_c_quit() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Alpha", 0)], Vec::new()));
    let mut pages = Vec::new();
    for _ in 0..Page::ALL.len() {
        pages.push(world.console.page());
        world.press(KeyCode::Tab);
    }
    assert_eq!(pages, Page::ALL);
    assert_eq!(world.console.page(), Page::Servers, "round again");
    world.key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert_eq!(world.console.page(), Page::Alerts);
    world.press(KeyCode::F(3));
    assert_eq!(world.console.page(), Page::Moderation);
    world.press(KeyCode::Char('x'));
    assert!(world.console.ips_shown());
    world.press(KeyCode::Char('x'));
    assert!(!world.console.ips_shown());
    world.press(KeyCode::Char('q'));
    assert!(world.console.quitting());
    let mut world = World::new();
    world.press(KeyCode::Esc);
    assert!(world.console.quitting(), "Esc with nothing open");
    let mut world = World::new();
    world.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(world.console.quitting(), "Ctrl+C");
}

#[test]
fn an_80_by_24_terminal_shows_the_level_and_every_page_draws_with_no_service() {
    let mut world = World::sized(80, 24);
    world.up(snapshot(vec![row(1, "Alpha", 0)], Vec::new()));
    assert!(world.screen().contains("● ALL CLEAR"), "{}", world.screen());
    let mut world = World::sized(40, 10);
    for page in Page::ALL {
        world.console.show_page(page);
        let screen = world.screen();
        if !matches!(page, Page::Log | Page::Alerts) {
            assert!(screen.contains("Reaching Huragok"), "{}: {screen}", page.title());
        }
    }
}

#[test]
fn a_tiny_terminal_draws_every_page_open_and_every_form_without_falling_over() {
    for (width, height) in [(30, 8), (12, 4), (200, 3)] {
        let mut world = World::sized(width, height);
        let mut alpha = row(1, "Alpha with a very long name indeed", 3);
        alpha.warnings = vec!["a warning that goes on and on and on, far past any edge".into()];
        let players = vec![common::player("Alpha with a very long name indeed", 1, &common::id('a'), "Someone")];
        world.up(snapshot(vec![alpha, row(2, "Bravo", 0)], players));
        for page in Page::ALL {
            world.console.show_page(page);
            world.screen();
            for key in [KeyCode::Down, KeyCode::Enter, KeyCode::PageDown, KeyCode::End, KeyCode::Right] {
                world.press(key);
            }
            world.screen();
        }
        world.console.show_page(Page::Players);
        world.press(KeyCode::Home);
        world.press(KeyCode::Char('m'));
        world.type_text("a reason far too long for so small a terminal to hold on one line");
        world.screen();
        world.press(KeyCode::Esc);
        world.press(KeyCode::Char('u'));
        world.screen();
        world.press(KeyCode::Char('n'));
        world.press(KeyCode::Char('?'));
        world.press(KeyCode::PageDown);
        world.screen();
    }
}
