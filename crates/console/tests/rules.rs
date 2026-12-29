//! The Event rules page: the rules read back, turned on and off; writing one is `huragok event-rules`.

mod common;

use common::{World, row, snapshot};
use console::Page;
use ratatui::crossterm::event::KeyCode;
use service::ipc::{Reply, Request};
use vergil::event_rules::{EventRule, Step, Trigger, Where};
use vergil::{RuleAnswer, RuleEdit, RuleShown, RulesView};

fn rule(id: i64, name: &str, on: bool, read: &[&str]) -> RuleShown {
    let say = Step::Say { to: Where::default(), text: "Hi {player}".into(), color: None };
    let rule = EventRule { id, on, ..EventRule::new(name, Trigger::Join, vec![say]) };
    RuleShown { rule, read: read.iter().map(|line| (*line).to_owned()).collect() }
}

#[test]
fn the_rules_are_read_back_turned_on_and_off_and_written_with_the_command() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Big Team", 0)], Vec::new()));
    world.console.show_page(Page::Rules);
    world.step(0.0);
    let (ticket, request) = world.last(|r| matches!(r, Request::EventRule { .. })).expect("read as the page shows");
    assert_eq!(request, Request::EventRule { edit: RuleEdit::List });
    let view = RulesView {
        rules: vec![rule(3, "Welcome", true, &["WHEN a player joins", "THEN say: Hi {player}"]), rule(5, "Night notice", false, &["WHEN every 2 hours", "THEN say: It's late"])],
        most: 50,
        ..RulesView::default()
    };
    world.answer(ticket, Reply { ok: true, event_rules: Some(RuleAnswer { ok: true, view: Some(view.clone()), ..RuleAnswer::default() }), ..Reply::default() });
    let screen = world.screen();
    for line in ["2 rules, 1 on", "`huragok event-rules`", "#3", "Welcome", "WHEN a player joins", "Night notice", "off"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    assert!(!screen.contains("THEN say: Hi"), "a rule's lines whole only when opened");
    world.press(KeyCode::Enter);
    assert!(world.screen().contains("THEN say: Hi {player}"));
    world.press(KeyCode::Down);
    world.press(KeyCode::Char('o'));
    assert_eq!(world.last(|r| matches!(r, Request::EventRule { edit: RuleEdit::Switch { .. } })).unwrap().1, Request::EventRule { edit: RuleEdit::Switch { rule: 5, on: true } });
    world.press(KeyCode::Up);
    world.press(KeyCode::Char(' '));
    assert_eq!(world.last(|r| matches!(r, Request::EventRule { edit: RuleEdit::Switch { .. } })).unwrap().1, Request::EventRule { edit: RuleEdit::Switch { rule: 3, on: false } });
}
