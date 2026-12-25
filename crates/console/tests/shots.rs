//! Every page as the console draws it, printed to look at by eye (80 by 24, the smallest usual terminal, and 120 by
//! 40): `cargo test -p console --test shots -- --ignored --nocapture`.

mod common;

use common::{World, id, player, row, snapshot};
use console::Page;
use ratatui::crossterm::event::KeyCode;
use service::feed::{FindingLine, InForce, LedgerRow, Moderation, NameRow, RuleRow, SettingRow};
use service::ipc::{Reply, Request, Warned};

/// A world with a bit of everything, on `page`.
pub fn busy(width: u16, height: u16) -> World {
    let mut world = World::sized(width, height);
    let mut forge = row(2, "Forge", 0);
    forge.raised = vec![Warned { id: "no-console".into(), kind: "seen".into(), text: "Its console isn't set up".into(), fix: "Give it an [rcon] password".into(), ..Warned::default() }];
    let mut crashed = row(3, "Firefight", 0);
    crashed.phase = "backoff".into();
    crashed.status = "CRASHED - retry in 5s".into();
    let players = vec![player("Big Team", 1, &id('a'), "Alpha"), player("Big Team", 2, &id('b'), "Bravo"), player("Big Team", 4, &id('c'), "Charlie")];
    let mut shot = snapshot(vec![row(1, "Big Team", 3), forge, crashed], players);
    shot.in_force = vec![InForce { kind: "mute".into(), id: 1, player_id: id('b'), name: "Bravo".into(), by: "Host".into(), reason: "spam".into(), since: 0, until: Some(1_800_000_000), lift: "unmute".into(), target: id('b'), ..InForce::default() }];
    world.up(shot);
    world
}

fn print(world: &mut World, what: &str) {
    println!("==== {what} ====\n{}\n", world.screen());
}

#[test]
#[ignore]
fn shots() {
    for (width, height) in [(80, 24), (120, 40)] {
        let mut world = busy(width, height);
        print(&mut world, "Servers");
        world.press(KeyCode::Down);
        world.press(KeyCode::Down);
        world.press(KeyCode::Enter);
        print(&mut world, "Servers, Forge open");
        world.press(KeyCode::Char('r'));
        print(&mut world, "Servers, Restart Forge's form");
        world.press(KeyCode::Esc);
        world.console.show_page(Page::Players);
        world.press(KeyCode::Down);
        world.press(KeyCode::Enter);
        print(&mut world, "Players, Bravo open (reading)");
        world.press(KeyCode::Char('m'));
        print(&mut world, "Players, Mute Bravo's form");
        world.press(KeyCode::Esc);
        world.console.show_page(Page::Moderation);
        world.step(0.0);
        if let Some((ticket, _)) = world.last(|r| *r == Request::Moderation) {
            let lists = Moderation {
                in_force: Vec::new(),
                findings: vec![FindingLine { id: 7, time: 1_700_000_000, server: "Big Team".into(), kind: "kill_rate".into(), review: true, name: "Charlie".into(), title: "An unusual kill rate".into(), ..FindingLine::default() }],
                rules: vec![RuleRow { id: 1, name: "slurs".into(), words: vec!["badword".into()], steps_text: "mute 1d, shadowmute 1d, kick 1h, ban".into(), match_names: true, strikes: 4, ..RuleRow::default() }],
                names: vec![NameRow { id: 1, name: "Admin".into(), by: "Host".into(), note: "impersonation".into() }],
                ledger: vec![LedgerRow { id: 1, time: 1_700_000_000, kind: "mute".into(), name: "Bravo".into(), server: "Big Team".into(), by: "Host".into(), reason: "spam".into(), duration: Some(3600), ok: true, ..LedgerRow::default() }],
                acts: Vec::new(),
            };
            world.answer(ticket, Reply { ok: true, moderation: Some(lists), ..Reply::default() });
        }
        print(&mut world, "Moderation");
        world.console.show_page(Page::Huragok);
        world.step(0.0);
        if let Some((ticket, _)) = world.last(|r| *r == Request::Settings) {
            let settings = vec![
                SettingRow { key: "name".into(), title: "The Superintendent's name".into(), meaning: "What it's called in game.".into(), kind: "text".into(), value: "Superintendent".into(), default: "Superintendent".into(), when: "at once".into(), ..SettingRow::default() },
                SettingRow { key: "automod.enabled".into(), title: "Vergil's word rules".into(), meaning: "Chat is checked against the word rules.".into(), kind: "flag".into(), value: "true".into(), default: "true".into(), when: "at once".into(), ..SettingRow::default() },
            ];
            world.answer(ticket, Reply { ok: true, settings, ..Reply::default() });
        }
        print(&mut world, "Huragok");
        world.console.show_page(Page::Log);
        print(&mut world, "Log");
        world.press(KeyCode::Char('?'));
        print(&mut world, "Every key");
    }
}
