//! The Moderation page: what's in force (lifted, asked first), findings, word rules (on and off), banned names (lifted
//! by the name as kept), the ledger.

mod common;

use common::{World, id, row, snapshot};
use console::Page;
use ratatui::crossterm::event::KeyCode;
use service::feed::{EvidenceLine, FindingLine, InForce, LedgerRow, Moderation, NameRow, RuleRow, SettingRow};
use service::ipc::{Reply, Request};

fn lists() -> Moderation {
    Moderation {
        in_force: vec![
            InForce { kind: "ban".into(), id: 1, player_id: id('b'), name: "Bravo".into(), by: "Vergil".into(), reason: "slurs".into(), until: None, lift: "unban".into(), target: id('b'), ..InForce::default() },
            InForce { kind: "ban".into(), id: 2, ip: "198.51.100.7".into(), by: "Host".into(), lift: "unban".into(), target: "198.51.100.7".into(), ..InForce::default() },
            InForce { kind: "vpn".into(), id: 3, player_id: id('c'), name: "Charlie".into(), by: "Host".into(), lift: "vpnrevoke".into(), target: id('c'), ..InForce::default() },
        ],
        findings: vec![FindingLine {
            id: 7,
            time: 1_700_000_000,
            server: "Big Team".into(),
            kind: "kill_rate".into(),
            review: true,
            player_id: id('d'),
            name: "Delta".into(),
            title: "An unusual kill rate".into(),
            detail: "41 kills in 2 minutes".into(),
            evidence: vec![EvidenceLine { time: 1_700_000_000, at: "trigger".into(), name: "Echo".into(), channel: "all".into(), text: "delta is hacking".into() }],
            gaps: vec!["busy chat: only the last 20 are kept".into()],
            ..FindingLine::default()
        }],
        rules: vec![RuleRow { id: 1, name: "slurs".into(), words: vec!["badword".into(), "*worse*".into()], steps: vec!["mute 1d".into(), "ban".into()], steps_text: "mute 1d, ban".into(), match_names: true, strikes: 4, ..RuleRow::default() }],
        names: vec![NameRow { id: 4, name: "Adm\u{202e}nimda".into(), by: "Alice".into(), note: "impersonation".into() }],
        ledger: vec![LedgerRow { id: 9, time: 1_700_000_000, kind: "kick".into(), name: "Foxtrot".into(), server: "Big Team".into(), by: "Host".into(), reason: "afk".into(), duration: Some(1800), ok: true, ..LedgerRow::default() }],
        acts: Vec::new(),
    }
}

fn world() -> World {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Big Team", 0)], Vec::new()));
    world.console.show_page(Page::Moderation);
    world.step(0.0);
    let (ticket, _) = world.last(|r| *r == Request::Moderation).expect("the lists are read as the page shows");
    world.answer(ticket, Reply { ok: true, moderation: Some(lists()), ..Reply::default() });
    let (ticket, _) = world.last(|r| *r == Request::Settings).expect("and whether the word rules are on");
    let on = SettingRow { key: "automod.enabled".into(), title: "Vergil's word rules".into(), kind: "flag".into(), value: "true".into(), default: "true".into(), ..SettingRow::default() };
    world.answer(ticket, Reply { ok: true, settings: vec![on], ..Reply::default() });
    world
}

#[test]
fn whats_in_force_is_listed_with_addresses_hidden_and_each_lift_asks_first() {
    let mut world = world();
    let screen = world.screen();
    for line in ["BAN", "Bravo", "for good", "slurs", "███.███.███.███", "VPN OK", "through the VPN block"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    assert!(!screen.contains("198.51.100.7"), "hidden until shown");
    world.press(KeyCode::Char('l'));
    assert!(world.screen().contains("Lift the ban on Bravo, on every server?"));
    world.press(KeyCode::Char('n'));
    assert!(world.fake.find(|r| matches!(r, Request::Moderate { .. })).is_empty());
    world.press(KeyCode::Char('l'));
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| matches!(r, Request::Moderate { .. })).unwrap();
    assert_eq!(request, Request::Moderate { what: "unban".into(), player: id('b'), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false });
    world.press(KeyCode::Down);
    world.press(KeyCode::Char('l'));
    assert!(world.screen().contains("Lift the ban on ███.███.███.███"), "the question never names a hidden address");
    world.press(KeyCode::Char('y'));
    let (_, request) = world.last(|r| matches!(r, Request::Moderate { .. })).unwrap();
    assert!(matches!(request, Request::Moderate { ref player, .. } if player == "198.51.100.7"), "by the address kept");
    world.press(KeyCode::Down);
    world.press(KeyCode::Char('l'));
    world.press(KeyCode::Char('y'));
    let (_, request) = world.last(|r| matches!(r, Request::Vpn { .. })).unwrap();
    assert_eq!(request, Request::Vpn { allow: false, target: id('c'), note: String::new(), by: String::new() });
}

#[test]
fn a_finding_opens_with_the_chat_around_it_and_is_marked_seen() {
    let mut world = world();
    world.press(KeyCode::Right);
    let screen = world.screen();
    assert!(screen.contains("Findings (1 new)") && screen.contains("#7") && screen.contains("An unusual kill rate") && screen.contains("to review"), "{screen}");
    world.press(KeyCode::Enter);
    let screen = world.screen();
    for line in ["41 kills in 2 minutes", "22:13:20 [all] Echo: delta is hacking", "(busy chat: only the last 20 are kept)"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    world.press(KeyCode::Char('v'));
    assert_eq!(world.last(|r| matches!(r, Request::ClearFindings { .. })).unwrap().1, Request::ClearFindings { what: "7".into(), by: String::new() });
    world.press(KeyCode::Char('a'));
    assert!(world.screen().contains("Mark every finding seen?"));
    world.press(KeyCode::Char('y'));
    assert_eq!(world.last(|r| matches!(r, Request::ClearFindings { .. })).unwrap().1, Request::ClearFindings { what: "all".into(), by: String::new() });
}

#[test]
fn word_rules_are_listed_their_words_only_when_opened_and_turned_off_only_after_asking() {
    let mut world = world();
    world.press(KeyCode::Right);
    world.press(KeyCode::Right);
    let screen = world.screen();
    assert!(screen.contains("slurs") && screen.contains("mute 1d, ban") && screen.contains("Word rules (1, on)"), "{screen}");
    assert!(!screen.contains("badword"), "its words only when asked: {screen}");
    world.press(KeyCode::Enter);
    assert!(world.screen().contains("badword, *worse*"));
    world.press(KeyCode::Char('o'));
    assert!(world.screen().contains("Turn Vergil's word rules off on every server?"));
    world.press(KeyCode::Char('y'));
    assert_eq!(world.last(|r| matches!(r, Request::Setting { .. })).unwrap().1, Request::Setting { key: "automod.enabled".into(), value: Some("false".into()) });
}

#[test]
fn a_name_is_banned_with_its_note_and_lifted_by_the_name_as_kept_never_as_drawn() {
    let mut world = world();
    for _ in 0..3 {
        world.press(KeyCode::Right);
    }
    let screen = world.screen();
    assert!(screen.contains("Adm?nimda") && !screen.contains('\u{202e}'), "drawn cleaned: {screen}");
    world.press(KeyCode::Char('l'));
    assert!(world.screen().contains("Lift the banned name Adm?nimda?"));
    world.press(KeyCode::Char('y'));
    assert_eq!(world.last(|r| matches!(r, Request::NameLift { .. })).unwrap().1, Request::NameLift { name: "Adm\u{202e}nimda".into(), id: Some(4) }, "the window's G8");
    world.press(KeyCode::Char('b'));
    world.type_text("Admin");
    world.press(KeyCode::Tab);
    world.type_text("impersonation");
    world.press(KeyCode::Enter);
    assert_eq!(world.last(|r| matches!(r, Request::NameBan { .. })).unwrap().1, Request::NameBan { name: "Admin".into(), note: "impersonation".into() });
}

#[test]
fn the_ledger_lists_whats_been_done_and_the_lists_are_read_again_as_they_change() {
    let mut world = world();
    world.press(KeyCode::Left);
    let screen = world.screen();
    for line in ["2023-11-14 22:13", "kick 30m 0s", "Foxtrot", "afk"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    let before = world.fake.find(|r| *r == Request::Moderation).len();
    world.step(5.1);
    assert_eq!(world.fake.find(|r| *r == Request::Moderation).len(), before + 1, "every 5 s while it shows");
    world.console.show_page(Page::Servers);
    world.step(10.0);
    assert_eq!(world.fake.find(|r| *r == Request::Moderation).len(), before + 1, "never while it doesn't");
}
