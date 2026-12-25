//! The Servers page: each server's phase, players, game and warnings; one server's details; start, stop, restart and
//! cancel as the window sends them, asked first when they cut players off.

mod common;

use common::{World, row, snapshot};
use ratatui::crossterm::event::KeyCode;
use service::ipc::{Action, Answer, Reply, Request, Warned, When};

fn server(request: &Request) -> Option<(Action, String, When, bool, String)> {
    match request {
        Request::Server { action, server, when, immediate, reason } => Some((*action, server.clone(), *when, *immediate, reason.clone())),
        _ => None,
    }
}

#[test]
fn each_server_shows_its_phase_players_game_and_what_to_look_at_and_opens_with_its_details() {
    let mut world = World::new();
    let mut forge = row(2, "Forge", 0);
    forge.raised = vec![Warned { id: "no-console".into(), kind: "seen".into(), text: "Its console isn't set up".into(), fix: "Give it an [rcon] password".into(), ..Warned::default() }];
    let mut firefight = row(3, "Firefight", 0);
    firefight.phase = "backoff".into();
    firefight.status = "CRASHED - retry in 5s".into();
    firefight.players = None;
    world.up(snapshot(vec![row(1, "Big Team", 3), forge, firefight], Vec::new()));
    let screen = world.screen();
    for line in ["[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 3 of 3 servers up", "Every server", "[1] Big Team", "RUNNING  up 1h 0m", "3/16", "playing Slayer on Guardian", "! 1 to look at", "CRASHED - retry in 5s"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    assert!(screen.contains("● LOOK HERE"), "a crashed server and a warning: {screen}");
    // Forge opened: its details, its warning with what to do
    world.press(KeyCode::Down);
    world.press(KeyCode::Down);
    world.press(KeyCode::Enter);
    let screen = world.screen();
    for line in ["port 46602 · up 1h 0m · process 4002 · console connected · health healthy", "folder <servers folder>/forge", "! Seen: Its console isn't set up · Give it an [rcon] password"] {
        assert!(screen.contains(line), "{line}\n{screen}");
    }
    world.press(KeyCode::Esc);
    assert!(!world.screen().contains("port 46602"), "Esc closes it");
    assert!(!world.console.quitting(), "and doesn't quit while something was open");
}

#[test]
fn start_restart_and_cancel_go_as_the_window_sends_them_and_cutting_players_off_asks_first() {
    let mut world = World::new();
    let mut alpha = row(1, "Alpha", 9);
    alpha.can_cancel = true;
    world.up(snapshot(vec![alpha, row(2, "Bravo", 0)], Vec::new()));
    world.press(KeyCode::Down); // Alpha
    world.press(KeyCode::Char('s'));
    let (ticket, request) = world.last(|r| server(r).is_some()).unwrap();
    assert_eq!(server(&request), Some((Action::Start, "Alpha".into(), When::Now, false, String::new())));
    let answer = Reply { ok: true, message: String::new(), answers: vec![Answer { server: "Alpha".into(), ok: true, message: "already running".into() }], ..Reply::default() };
    world.answer(ticket, answer);
    assert!(world.screen().contains("Alpha: already running"), "its answer, on the answer line");
    // A restart with a countdown: the reason players read asked, then sent apart
    world.press(KeyCode::Char('r'));
    assert!(world.screen().contains("Restart: Alpha"));
    world.type_text("an update");
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| server(r).is_some()).unwrap();
    assert_eq!(server(&request), Some((Action::Restart, "Alpha".into(), When::Now, false, "an update".into())));
    // Now, with 9 on: asked first; no sends nothing, yes sends it
    let before = world.fake.asked().len();
    world.press(KeyCode::Char('R'));
    assert!(world.screen().contains("Reason: [an update"), "the reason as last typed");
    world.press(KeyCode::Enter);
    assert!(world.screen().contains("9 players are on Alpha: restart it now, with no countdown?"), "{}", world.screen());
    world.press(KeyCode::Char('n'));
    assert_eq!(world.fake.asked().len(), before, "no: nothing sent");
    world.press(KeyCode::Char('R'));
    world.press(KeyCode::Enter);
    world.press(KeyCode::Char('y'));
    let (_, request) = world.last(|r| server(r).is_some()).unwrap();
    assert_eq!(server(&request), Some((Action::Restart, "Alpha".into(), When::Now, true, "an update".into())));
    // After the game, when empty, cancel, stop with a countdown
    world.press(KeyCode::Char('g'));
    world.press(KeyCode::Enter);
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1).unwrap().2, When::AfterGame);
    world.press(KeyCode::Char('e'));
    world.press(KeyCode::Enter);
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1).unwrap().2, When::WhenEmpty);
    world.press(KeyCode::Char('c'));
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1).unwrap().0, Action::Cancel);
    world.press(KeyCode::Char('o'));
    world.press(KeyCode::Enter);
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1), Some((Action::Stop, "Alpha".into(), When::Now, false, "an update".into())));
    // Stopping Bravo now: nobody on, so nothing to ask
    world.press(KeyCode::Down);
    world.press(KeyCode::Char('O'));
    world.press(KeyCode::Enter);
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1).unwrap().1, "Bravo");
    // Every server: start all, and restarting all now with players on asks first
    world.press(KeyCode::Home);
    world.press(KeyCode::Char('s'));
    assert_eq!(server(&world.last(|r| server(r).is_some()).unwrap().1).unwrap().1, "all");
    world.press(KeyCode::Char('R'));
    world.press(KeyCode::Enter);
    assert!(world.screen().contains("9 players are on the 2 servers up: restart every one now"), "{}", world.screen());
}

#[test]
fn a_server_called_all_is_named_by_its_place_never_as_every_server() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Alpha", 9), row(2, "All", 0)], Vec::new()));
    world.press(KeyCode::Char('2'));
    world.press(KeyCode::Char('O'));
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| server(r).is_some()).unwrap();
    assert_eq!(server(&request), Some((Action::Stop, "#2".into(), When::Now, true, String::new())), "the window's G9");
}

#[test]
fn a_line_is_said_on_a_server_or_every_one_and_nothing_empty_is_sent() {
    let mut world = World::new();
    world.up(snapshot(vec![row(1, "Alpha", 2)], Vec::new()));
    world.press(KeyCode::Down);
    world.press(KeyCode::Char('y'));
    world.press(KeyCode::Enter);
    assert!(world.fake.find(|r| matches!(r, Request::Say { .. })).is_empty(), "nothing typed: nothing said");
    world.press(KeyCode::Char('y'));
    world.type_text("Back in five");
    world.press(KeyCode::Enter);
    let (_, request) = world.last(|r| matches!(r, Request::Say { .. })).unwrap();
    assert_eq!(request, Request::Say { server: "Alpha".into(), text: "Back in five".into(), by: String::new() });
}
