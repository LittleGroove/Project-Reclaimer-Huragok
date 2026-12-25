//! The Players page: who's on by server, a player's card, what can be done to them with time and reason apart, lifts
//! asked first.

mod common;

use common::{World, id, player, row, snapshot};
use console::Page;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use service::feed::{InForce, NoteRow, PlayerCard, Seen};
use service::ipc::{Reply, Request};

fn world() -> World {
    let mut world = World::new();
    let players = vec![player("Big Team", 4, &id('b'), "Bravo"), player("Big Team", 1, &id('a'), "Alpha"), player("Forge", 2, &id('c'), "Charlie")];
    let mut shot = snapshot(vec![row(1, "Big Team", 2), row(2, "Forge", 1)], players);
    shot.in_force = vec![InForce { kind: "mute".into(), id: 1, player_id: id('b'), name: "Bravo".into(), by: "Host".into(), reason: "spam".into(), until: None, lift: "unmute".into(), target: id('b'), ..InForce::default() }];
    world.up(shot);
    world.console.show_page(Page::Players);
    world.step(0.0);
    world
}

fn moderate(request: &Request) -> Option<(String, String, Option<String>, String, String, bool)> {
    match request {
        Request::Moderate { what, player, time, reason, kind, shadow, .. } => Some((what.clone(), player.clone(), time.clone(), reason.clone(), kind.clone(), *shadow)),
        _ => None,
    }
}

#[test]
fn whos_on_by_server_and_a_card_read_once_with_rank_strikes_and_whats_in_force() {
    let mut world = world();
    let screen = world.screen();
    let alpha = screen.find("Alpha").unwrap();
    let bravo = screen.find("Bravo").unwrap();
    let charlie = screen.find("Charlie").unwrap();
    assert!(alpha < bravo && bravo < charlie, "by server, then by number: {screen}");
    assert!(screen.contains("Who's on · 3 on 2 servers"), "{screen}");
    world.press(KeyCode::Down); // Bravo
    world.press(KeyCode::Enter);
    let cards = world.fake.find(|r| matches!(r, Request::Player { .. }));
    let strikes = world.fake.find(|r| matches!(r, Request::Strikes { clear: false, .. }));
    assert_eq!((cards.len(), strikes.len()), (1, 1));
    assert_eq!(cards[0].1, Request::Player { player: id('b') }, "by their whole player ID");
    let card = PlayerCard {
        player_id: id('b'),
        name: "Bravo".into(),
        rank: "member".into(),
        rank_by: "Host".into(),
        rank_time: 1_700_000_000,
        ip: "203.0.113.47".into(),
        notes: vec![NoteRow { id: 3, text: "warned twice".into(), by: "Alice".into(), time: 1_700_000_000, expires: None }],
        ..PlayerCard::default()
    };
    world.answer(cards[0].0, Reply { ok: true, player: Some(card), ..Reply::default() });
    world.answer(strikes[0].0, Reply::yes("Bravo has 2 strikes: slurs 2"));
    let screen = world.screen();
    for line in ["rank member (by Host, 2023-11-14 22:13)", "last IP ███.███.███.███ (x shows IPs)", "note #3", "warned twice", "Bravo has 2 strikes: slurs 2", "MUTE for good, by Host · spam"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    assert!(!screen.contains("203.0.113.47"), "hidden until shown");
    world.press(KeyCode::Char('x'));
    assert!(world.screen().contains("last IP 203.0.113.47"));
    for _ in 0..30 {
        world.step(0.1);
    }
    assert_eq!(world.fake.find(|r| matches!(r, Request::Player { .. })).len(), 1, "read once, not every frame");
}

#[test]
fn a_card_the_service_refuses_is_said_and_never_asked_for_again_and_again() {
    let mut world = world();
    world.press(KeyCode::Enter); // Alpha
    let (ticket, _) = world.last(|r| matches!(r, Request::Player { .. })).unwrap();
    world.answer(ticket, Reply::no("Huragok has never seen that player."));
    for _ in 0..30 {
        world.step(0.1);
    }
    assert_eq!(world.fake.find(|r| matches!(r, Request::Player { .. })).len(), 1, "the window's G5");
    assert!(world.screen().contains("Huragok has never seen that player."));
    // Opened again: read again
    world.press(KeyCode::Enter);
    world.press(KeyCode::Enter);
    assert_eq!(world.fake.find(|r| matches!(r, Request::Player { .. })).len(), 2);
}

#[test]
fn mute_kick_and_ban_send_their_time_and_reason_apart_never_joined() {
    let mut world = world();
    world.press(KeyCode::Down); // Bravo
    world.press(KeyCode::Char('m'));
    world.type_text("1 hour");
    world.press(KeyCode::Tab);
    world.type_text("7d of griefing");
    world.press(KeyCode::Tab);
    world.press(KeyCode::Right); // voice only
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| moderate(r).is_some()).unwrap();
    assert_eq!(moderate(&request), Some(("mute".into(), id('b'), Some("1 hour".into()), "7d of griefing".into(), "voice".into(), false)), "the window's A1");
    world.press(KeyCode::Char('h'));
    world.press(KeyCode::Tab);
    world.type_text("spam");
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| moderate(r).is_some()).unwrap();
    assert_eq!(moderate(&request), Some(("mute".into(), id('b'), None, "spam".into(), String::new(), true)), "a shadow mute");
    world.press(KeyCode::Char('k'));
    world.type_text("30m");
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| moderate(r).is_some()).unwrap();
    assert_eq!(moderate(&request), Some(("kick".into(), id('b'), Some("30m".into()), String::new(), String::new(), false)));
    world.press(KeyCode::Char('b'));
    world.press(KeyCode::Tab);
    world.type_text("perm in the reason");
    world.press(KeyCode::Enter);
    let (ticket, request) = world.last(|r| moderate(r).is_some()).unwrap();
    assert_eq!(moderate(&request), Some(("ban".into(), id('b'), None, "perm in the reason".into(), String::new(), false)), "a reason is never a time");
    world.press(KeyCode::Char('w'));
    world.type_text("calm down");
    world.press(KeyCode::Enter);
    assert_eq!(moderate(&world.last(|r| moderate(r).is_some()).unwrap().1).unwrap().0, "warn");
    // A refused ban keeps what was typed; a done one lets it go
    world.answer(ticket, Reply::no("Bravo is the host: the host can't be banned."));
    world.press(KeyCode::Char('b'));
    assert!(world.screen().contains("perm in the reason"), "kept for another go (G7): {}", world.screen());
    world.press(KeyCode::Esc);
    assert!(world.screen().contains("Bravo is the host"), "the refusal shows");
}

#[test]
fn lifts_and_clearing_strikes_ask_first() {
    let mut world = world();
    world.press(KeyCode::Down); // Bravo
    let lifts = |world: &World| world.fake.find(|r| matches!(r, Request::Moderate { .. } | Request::Strikes { clear: true, .. })).len();
    world.press(KeyCode::Char('u'));
    assert!(world.screen().contains("Lift Bravo's mute, on every server?"));
    world.press(KeyCode::Esc);
    assert_eq!(lifts(&world), 0, "no: nothing sent");
    for (key, what) in [('u', "unmute"), ('p', "pardon"), ('n', "unban")] {
        world.press(KeyCode::Char(key));
        world.press(KeyCode::Char('y'));
        let (_, request) = world.last(|r| moderate(r).is_some()).unwrap();
        assert_eq!(moderate(&request), Some((what.into(), id('b'), None, String::new(), String::new(), false)));
    }
    world.press(KeyCode::Char('c'));
    assert!(world.screen().contains("Clear Bravo's strikes?"), "{}", world.screen());
    world.press(KeyCode::Esc);
    assert!(world.fake.find(|r| matches!(r, Request::Strikes { clear: true, .. })).is_empty());
    world.press(KeyCode::Char('c'));
    world.type_text("appeal upheld");
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| matches!(r, Request::Strikes { clear: true, .. })).unwrap();
    assert_eq!(request, Request::Strikes { player: id('b'), clear: true, rule: None, reason: "appeal upheld".into() });
}

#[test]
fn find_lists_players_seen_and_esc_goes_back_to_whos_on() {
    let mut world = world();
    world.press(KeyCode::Char('/'));
    world.type_text("delta");
    world.press(KeyCode::Enter);
    let (ticket, request) = world.last(|r| matches!(r, Request::Find { .. })).unwrap();
    assert_eq!(request, Request::Find { text: "delta".into() });
    let seen = Seen { player_id: id('d'), name: "Delta".into(), names: vec!["OldDelta".into()], first_seen: 1, last_seen: 1_700_000_000, visits: 3, rank: "player".into(), on: String::new(), near: false };
    world.answer(ticket, Reply { ok: true, seen: vec![seen], ..Reply::default() });
    let screen = world.screen();
    assert!(screen.contains("Players seen matching \"delta\"") && screen.contains("Delta") && screen.contains("OldDelta"), "{screen}");
    world.press(KeyCode::Char('b'));
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| moderate(r).is_some()).unwrap();
    assert_eq!(moderate(&request).unwrap().1, id('d'), "someone away banned by their ID");
    world.press(KeyCode::Esc);
    assert!(world.screen().contains("Who's on"));
    world.press(KeyCode::Esc);
    assert!(world.console.quitting(), "with nothing open, Esc quits");
}

#[test]
fn a_name_with_escapes_never_reaches_the_terminal_and_ctrl_c_quits_from_a_form() {
    let mut world = World::new();
    let evil = player("Big Team", 1, &id('e'), "Evil\u{1b}]0;owned\u{7}\u{202e}nimda");
    world.up(snapshot(vec![row(1, "Big Team", 1)], vec![evil]));
    world.console.show_page(Page::Players);
    let screen = world.screen();
    assert!(!screen.contains('\u{1b}') && !screen.contains('\u{7}') && !screen.contains('\u{202e}'), "{screen:?}");
    assert!(screen.contains("Evil?]0;owned??nimda"), "{screen}");
    world.press(KeyCode::Char('m'));
    world.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(world.console.quitting());
}
