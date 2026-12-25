//! The alert sound in the window (picked 2026-12-03: Two lamps, played by the system's own player). Driven
//! as the window runs, through a stand-in for the player (nothing plays in a test): it plays as an alert is raised,
//! once (never stacked), not for a finding to review, never with `window.sound` off, never with no player, and after
//! the boot when the alert came during it; the host's own WAV in Two lamps' place.

use std::cell::RefCell;
use std::rc::Rc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gui::Gui;
use gui::link::{Connection, Incoming, Link};
use gui::sound::{Out, Player, Sounds};
use lore::Page;
use service::clearance::BootView;
use service::feed::{EventLine, SettingRow, Snapshot, Update};
use service::ipc::{Reply, Request, Row, Status};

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

/// The player's stand-in: what it was asked to play (the WAV's length), never a sound.
#[derive(Clone, Default)]
struct Speaker(Rc<RefCell<Vec<usize>>>);

impl Out for Speaker {
    fn start(&mut self, _player: Player, wav: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().push(wav.len());
        Ok(())
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn snapshot() -> Snapshot {
    let row = |id: i64, name: &str| Row { id, name: name.into(), phase: "running".into(), status: "RUNNING  up 1h".into(), console: "connected".into(), face: "[^_^]".into(), ..Row::default() };
    let status = Status { version: env!("CARGO_PKG_VERSION").into(), mood: "[^_^] SUPERINTENDENT · 2 of 2 servers up".into(), rows: vec![row(1, "Alpha"), row(2, "Bravo")], ..Status::default() };
    Snapshot { status, players: Vec::new(), in_force: Vec::new(), art: Vec::new() }
}

fn event(id: i64, part: &str, kind: &str, text: &str) -> EventLine {
    EventLine { id, time: now(), part: part.into(), level: "warning".into(), server: Some(1), server_name: "Alpha".into(), kind: kind.into(), text: text.into() }
}

fn sound_setting(on: bool) -> (Request, Reply) {
    let row = SettingRow { key: "window.sound".into(), kind: "flag".into(), value: on.to_string(), default: "true".into(), ..SettingRow::default() };
    (Request::Settings, Reply { ok: true, settings: vec![row], ..Reply::default() })
}

/// The window, its sound played by `player` into a stand-in; a boot too when `boot`.
fn window(player: Player, replies: Vec<(Request, Reply)>, boot: bool) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>, Speaker) {
    let wire = Rc::new(RefCell::new(Wire { replies, ..Wire::default() }));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot()) })];
    let speaker = Speaker::default();
    let mut gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Moderation, "C:/huragok-data");
    gui.set_sounds(Sounds::new(player, Box::new(speaker.clone())));
    if boot {
        gui.play_boot("NIGHTSHIFT-PC");
    }
    let mut harness = Harness::builder().with_size([1180.0, 780.0]).with_step_dt(0.1).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    (harness, wire, speaker)
}

fn hand_in(harness: &mut Harness<'static, Gui>, wire: &Rc<RefCell<Wire>>, event: EventLine) {
    wire.borrow_mut().incoming.push(Incoming::Update(Update::Events { events: vec![event] }));
    harness.run();
}

fn steps(harness: &mut Harness<'static, Gui>, seconds: f64) {
    for _ in 0..(seconds * 10.0).round() as usize {
        harness.step();
    }
}

#[test]
fn an_alert_plays_two_lamps_once_never_stacked_and_a_finding_to_review_is_quiet() {
    let (mut harness, wire, speaker) = window(Player::Program("pw-play", &[]), vec![sound_setting(true)], false);
    assert!(speaker.0.borrow().is_empty(), "what was there as the window opened is history");
    hand_in(&mut harness, &wire, event(2, "SUPT", "crash", "its game stopped: crashed; trying again in 5 s"));
    assert_eq!(*speaker.0.borrow(), [gui::theme::ALERT_SOUND.bytes.len()], "Two lamps");
    // A call for staff half a second later: Two lamps is still playing, so no second one on top
    steps(&mut harness, 0.5);
    hand_in(&mut harness, &wire, event(3, "VRGL", "call", "Echo e5e5e5e5 (#3) [Alpha] called for staff"));
    assert_eq!(speaker.0.borrow().len(), 1);
    // A finding to review is quiet; another alert once it has played sounds again
    steps(&mut harness, 1.5);
    hand_in(&mut harness, &wire, event(4, "VRGL", "finding", "3 kick votes against one player in 5 minutes"));
    assert_eq!(speaker.0.borrow().len(), 1);
    hand_in(&mut harness, &wire, event(5, "SUPT", "server.restart_loop", "restarted 6 times in the last hour"));
    assert_eq!(speaker.0.borrow().len(), 2);
}

#[test]
fn window_sound_off_mutes_it_and_with_no_player_the_window_stays_quiet() {
    let (mut harness, wire, speaker) = window(Player::Windows, vec![sound_setting(false)], false);
    hand_in(&mut harness, &wire, event(2, "SUPT", "faulted", "it stopped trying: FAULTED"));
    assert!(speaker.0.borrow().is_empty(), "muted");
    assert_eq!(harness.state().alerts().unseen_for(Page::Servers), 1, "the alert itself stands");
    let (mut harness, wire, speaker) = window(Player::None, vec![sound_setting(true)], false);
    hand_in(&mut harness, &wire, event(2, "SUPT", "crash", "its game stopped"));
    assert!(speaker.0.borrow().is_empty(), "nothing to play it with: silent, and no error");
    harness.get_by_label_contains("Alpha · crashed");
}

#[test]
fn an_alert_during_the_boot_sounds_once_the_boot_ends_and_the_hosts_own_wav_plays_in_two_lamps_place() {
    let boot = (Request::Boot { played: false }, Reply { ok: true, boot: Some(BootView { mode: "quick".into(), played: Some(1) }), ..Reply::default() });
    let (mut harness, wire, speaker) = window(Player::Program("afplay", &[]), vec![sound_setting(true), boot], true);
    assert!(harness.state().booting().is_some());
    hand_in(&mut harness, &wire, event(2, "SUPT", "crash", "its game stopped"));
    assert!(speaker.0.borrow().is_empty(), "not over the boot");
    for _ in 0..80 {
        if harness.state().booting().is_none() {
            break;
        }
        harness.step();
    }
    assert!(harness.state().booting().is_none());
    harness.step();
    assert_eq!(speaker.0.borrow().len(), 1, "once it has ended");
    // The host's own WAV, kept in sound.alert, plays in Two lamps' place
    use base64::Engine;
    let own = [&b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x00\x7d\0\0\x00\xfa\0\0\x02\0\x10\0data\0\0\0\0"[..], &[0u8; 16]].concat();
    let file = service::art::ArtFile { slot: "sound.alert".into(), media: "audio/wav".into(), sha256: "abc".into(), data: base64::engine::general_purpose::STANDARD.encode(&own) };
    wire.borrow_mut().replies.push((Request::ArtGet { slot: String::new() }, Reply { ok: true, art_file: Some(file), ..Reply::default() }));
    let mut kept = snapshot();
    kept.art = vec![service::art::ArtRow { slot: "sound.alert".into(), kind: "sound".into(), media: "audio/wav".into(), sha256: "abc".into(), ..Default::default() }];
    wire.borrow_mut().incoming.push(Incoming::Update(Update::Snapshot { snapshot: Box::new(kept) }));
    harness.run();
    steps(&mut harness, 2.5);
    hand_in(&mut harness, &wire, event(3, "SUPT", "crash", "again"));
    assert_eq!(speaker.0.borrow().last(), Some(&own.len()), "the host's own");
}
