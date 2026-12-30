//! The window, driven as a host drives it: its widgets found as a screen reader finds them (AccessKit, through
//! `egui_kittest`), clicked and typed into; its connection a stand-in that keeps what's asked and hands in what the
//! service would send. Which Python test each one carries over is in `PORTED.md`.

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use gui::Gui;
use gui::link::{Connection, Incoming, Link};
use lore::Page;
use service::feed::{ActRow, EventLine, EvidenceLine, FindingLine, FlagRow, InForce, Moderation, NameRow, NoteRow, PlayerCard, RuleRow, Seen, SettingRow, Snapshot, Update};
use service::ipc::{Action, DiscordChannel, DiscordView, Own, PlayerRow, Reply, Request, Row, Secret, Status, Warned, When};
use service::output::{ConsoleLine, Tone};
use vergil::event_rules::{EventRule, Step, Trigger, Where};
use vergil::{CounterShown, MarkShown, RuleAnswer, RuleEdit, RuleShown, RulesView, RunShown, ServerShown, Tried};

/// What the window's connection was asked, and what the test hands in.
#[derive(Default)]
struct Wire {
    asked: Vec<Request>,
    incoming: Vec<Incoming>,
    console: Option<i64>,
    started: u32,
    replies: Vec<(Request, Reply)>,
}

struct FakeLink(Rc<RefCell<Wire>>);

impl Link for FakeLink {
    fn ask(&mut self, request: Request) -> u64 {
        let mut wire = self.0.borrow_mut();
        wire.asked.push(request.clone());
        let ticket = wire.asked.len() as u64;
        // A reply ready for this kind of request comes back at once
        if let Some((_, reply)) = wire.replies.iter().find(|(r, _)| std::mem::discriminant(r) == std::mem::discriminant(&request)) {
            let reply = reply.clone();
            wire.incoming.push(Incoming::Reply { ticket, reply: Ok(Box::new(reply)) });
        }
        ticket
    }

    fn poll(&mut self) -> Vec<Incoming> {
        std::mem::take(&mut self.0.borrow_mut().incoming)
    }

    fn watch_console(&mut self, server: Option<i64>) {
        self.0.borrow_mut().console = server;
    }

    fn start_service(&mut self) {
        let mut wire = self.0.borrow_mut();
        wire.started += 1;
        wire.incoming.push(Incoming::State(Connection::Starting));
    }
}

const BRAVO: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn row(id: i64, name: &str, phase: &str, players: Option<u32>) -> Row {
    Row {
        id,
        name: name.into(),
        slug: name.to_lowercase(),
        folder: format!("C:/servers/{name}"),
        port: 46500 + id as u16,
        phase: phase.into(),
        status: if phase == "running" { "RUNNING  up 1h 2m".into() } else { "stopped".into() },
        players,
        console: "connected".into(),
        health: "healthy".into(),
        face: "[^_^]".into(),
        uptime: (phase == "running").then_some(3720),
        game: if phase == "running" { "playing Slayer on Guardian".into() } else { String::new() },
        ..Row::default()
    }
}

fn snapshot() -> Snapshot {
    let mut alpha = row(1, "Alpha", "running", Some(1));
    alpha.warnings = vec!["its console log couldn't be emptied".into()];
    alpha.raised = vec![
        Warned {
            id: "no-console".into(),
            kind: "check".into(),
            text: "No console: there's no [rcon] password in its dedicated.toml.".into(),
            fix: "Add password = \"...\" under [rcon] in its dedicated.toml.".into(),
            since: 0,
            dismissed: false,
            check: true,
        },
        Warned { id: "stats-relay-off".into(), kind: "info".into(), text: "Huragok's stats relay is off.".into(), since: 0, ..Warned::default() },
        Warned { id: "crash-loop".into(), kind: "seen".into(), text: "Its game crashed 4 times in a row.".into(), since: 0, dismissed: true, ..Warned::default() },
    ];
    Snapshot {
        status: Status {
            version: "0.8.0-test".into(),
            pid: 4242,
            data: "C:/huragok-data".into(),
            servers_folder: "C:/servers".into(),
            mood: "[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 1 of 2 servers up, 1 player on".into(),
            rows: vec![alpha, row(2, "Bravo", "idle", None)],
            problems: Vec::new(),
            update: Default::default(),
            protocol: service::feed::PROTOCOL,
        },
        art: Vec::new(),
        players: vec![PlayerRow {
            server: "Alpha".into(),
            number: 4,
            id: BRAVO.into(),
            name: "Bravo Player".into(),
            tag: "Bravo Player b2b2b2b2 (#4) [Alpha]".into(),
            rank: "player".into(),
            muted: false,
            team: "Red".into(),
            service_tag: String::new(),
        }],
        in_force: vec![InForce {
            kind: "ban".into(),
            id: 7,
            player_id: "c".repeat(64),
            name: "Charlie".into(),
            by: "Host".into(),
            reason: "cheating".into(),
            lift: "unban".into(),
            target: "c".repeat(64),
            ..InForce::default()
        }],
    }
}

fn event(id: i64, part: &str, server: Option<(i64, &str)>, text: &str) -> EventLine {
    EventLine {
        id,
        time: 1_796_040_000 + id,
        part: part.into(),
        level: "info".into(),
        server: server.map(|(id, _)| id),
        server_name: server.map(|(_, name)| name.to_string()).unwrap_or_default(),
        kind: "log".into(),
        text: text.into(),
    }
}

/// A window on `page`, the service up, with Alpha (running, a player on) and Bravo (stopped).
fn window(page: Page) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    window_answering(page, Vec::new())
}

/// [`window`], its connection answering requests like these with these replies.
fn window_answering(page: Page, replies: Vec<(Request, Reply)>) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    window_sized(page, replies, 960.0)
}

/// [`window_answering`], this tall.
fn window_sized(page: Page, replies: Vec<(Request, Reply)>, height: f32) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    window_of(page, replies, [1180.0, height])
}

/// [`window_answering`], this wide and tall.
fn window_of(page: Page, replies: Vec<(Request, Reply)>, size: [f32; 2]) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    let wire = Rc::new(RefCell::new(Wire { replies, ..Wire::default() }));
    wire.borrow_mut().incoming = vec![
        Incoming::State(Connection::Up),
        Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot()) }),
        Incoming::Update(Update::Events {
            events: vec![
                event(1, "SUPT", Some((1, "Alpha")), "started `dedicated` (process 5)"),
                event(2, "VRGL", Some((1, "Alpha")), "Bravo Player muted for 1 day"),
                event(3, "HRGK", None, "Huragok 0.8.0 started"),
            ],
        }),
    ];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), page, "C:/huragok-data");
    let mut harness = Harness::builder().with_size(size).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    (harness, wire)
}

/// What the window asked for, but Huragok's settings (read in the background on every page, for `window.sound`) and the
/// event rules' list (read with the Moderation page's lists).
fn asked(wire: &Rc<RefCell<Wire>>) -> Vec<Request> {
    let list = Request::EventRule { edit: RuleEdit::List };
    wire.borrow().asked.iter().filter(|r| **r != Request::Settings && **r != list).cloned().collect()
}

/// Clicks the widget labelled `label`, as a host does: the pointer goes there first, then the click.
fn click(harness: &mut Harness<'static, Gui>, label: &str) {
    harness.get_by_label(label).hover();
    harness.run();
    harness.get_by_label(label).click();
    harness.run();
}

/// Types into the field labelled `label`, as a host does: it's focused first.
fn type_into(harness: &mut Harness<'static, Gui>, label: &str, text: &str) {
    harness.get_by_label(label).focus();
    harness.run();
    harness.get_by_label(label).type_text(text);
    harness.run();
}

fn moderation_reply() -> (Request, Reply) {
    let moderation = Moderation { in_force: snapshot().in_force, ..Moderation::default() };
    (Request::Moderation, Reply { ok: true, moderation: Some(moderation), ..Reply::default() })
}

#[test]
fn every_page_shows_its_list_with_the_log_panel_below_and_the_mood_line_above() {
    let (mut harness, _wire) = window_answering(Page::Servers, vec![moderation_reply()]);
    harness.get_by_label("[^_^]");
    harness.get_by_label("SUPERINTENDENT · KEEP IT CLEAN! · 1 of 2 servers up, 1 player on");
    // Servers: a row each, what to look at counted; the panel shows the Superintendent's lines
    harness.get_by_label("[^_^] Alpha");
    harness.get_by_label("[^_^] Bravo");
    harness.get_by_label("RUNNING  up 1h 2m");
    harness.get_by_label("! 2 to look at"); // its console log, no console: not what's only worth knowing or dismissed
    assert!(harness.query_by_label_contains("started `dedicated` (process 5)").is_some());
    assert!(harness.query_by_label_contains("Bravo Player muted").is_none(), "Vergil's lines aren't the Superintendent's page's");

    click(&mut harness, "VRGL Players");
    harness.get_by_label("Bravo Player b2b2b2b2 (#4) [Alpha]");
    assert!(harness.query_by_label_contains("Bravo Player muted for 1 day").is_some(), "now Vergil's lines show");

    click(&mut harness, "VRGL Moderation");
    harness.get_by_label("In force (1)");
    harness.get_by_label("Charlie");

    click(&mut harness, "HRGK Discord");
    harness.get_by_label("Reading the bot…");

    click(&mut harness, "HRGK Huragok");
    harness.get_by_label("Huragok 0.8.0-test · running (process 4242)");
    harness.get_by_label("Data folder: C:/huragok-data");
    harness.get_by_label("Servers folder: C:/servers");
    harness.get_by_label("Stop Huragok");
    harness.get_by_label("Run the self-test"); // not clicked here: it runs this program (in a test, the tests)
    assert!(harness.query_by_label_contains("Huragok 0.8.0 started").is_some());
    assert_eq!(harness.state().page(), Page::Huragok);
}

#[test]
fn a_servers_buttons_send_the_requests_the_commands_send() {
    let (mut harness, wire) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    type_into(&mut harness, "Reason", "an update");
    click(&mut harness, "Restart after the game");
    click(&mut harness, "Restart when empty");
    click(&mut harness, "Stop");
    assert_eq!(
        asked(&wire),
        [
            Request::Server { action: Action::Restart, server: "alpha".into(), when: When::AfterGame, immediate: false, reason: "an update".into() },
            Request::Server { action: Action::Restart, server: "alpha".into(), when: When::WhenEmpty, immediate: false, reason: "an update".into() },
            Request::Server { action: Action::Stop, server: "alpha".into(), when: When::Now, immediate: false, reason: "an update".into() },
        ]
    );
    // Start is for a stopped server, Cancel for a countdown or a planned restart
    assert!(harness.get_by_label("Start").accesskit_node().is_disabled());
    assert!(harness.get_by_label("Cancel").accesskit_node().is_disabled());
}

#[test]
fn stopping_or_restarting_now_with_players_on_asks_first() {
    let (mut harness, wire) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    click(&mut harness, "Restart now");
    assert!(asked(&wire).is_empty(), "nothing sent before the yes");
    harness.get_by_label("1 player is on Alpha: restart it now, with no countdown?");
    click(&mut harness, "No");
    assert!(asked(&wire).is_empty());
    click(&mut harness, "Stop now");
    click(&mut harness, "Yes");
    assert_eq!(
        asked(&wire),
        [Request::Server { action: Action::Stop, server: "alpha".into(), when: When::Now, immediate: true, reason: String::new() }]
    );
}

#[test]
fn the_every_server_row_starts_all_and_restarts_all_that_are_up_with_the_same_confirms() {
    let answer = Reply {
        ok: true,
        answers: vec![service::ipc::Answer { server: "Alpha".into(), ok: true, message: "restarting after this game".into() }],
        ..Reply::default()
    };
    let server = |action, when, immediate| Request::Server { action, server: "all".into(), when, immediate, reason: "an update".into() };
    let (mut harness, wire) = window_answering(Page::Servers, vec![(server(Action::Start, When::Now, false), answer)]);
    harness.get_by_label("1 of 2 up, 1 player on");
    click(&mut harness, "Every server");
    type_into(&mut harness, "Reason for every server", "an update");
    click(&mut harness, "Start all");
    click(&mut harness, "Restart all");
    click(&mut harness, "Restart all after the game");
    click(&mut harness, "Restart all when empty");
    // Every server's answer, under the row
    harness.get_by_label("Alpha: restarting after this game");
    // Now, with no countdown, and a player on: asked first, as a server's own row asks
    click(&mut harness, "Restart all now");
    harness.get_by_label("1 player is on the 1 server up: restart every one now, with no countdown?");
    click(&mut harness, "No");
    assert_eq!(asked(&wire).len(), 4, "nothing sent before the yes");
    click(&mut harness, "Restart all now");
    click(&mut harness, "Yes");
    assert_eq!(
        asked(&wire),
        [
            server(Action::Start, When::Now, false),
            server(Action::Restart, When::Now, false),
            server(Action::Restart, When::AfterGame, false),
            server(Action::Restart, When::WhenEmpty, false),
            server(Action::Restart, When::Now, true),
        ]
    );
}

#[test]
fn a_servers_warnings_show_with_what_to_do_and_each_can_be_dismissed_or_shown_again() {
    let (mut harness, wire) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    harness.get_by_label("Check: No console: there's no [rcon] password in its dedicated.toml.");
    harness.get_by_label("Add password = \"...\" under [rcon] in its dedicated.toml.");
    harness.get_by_label("Info: Huragok's stats relay is off.");
    assert!(harness.query_by_label_contains("crashed 4 times").is_none(), "a dismissed one is hidden");
    harness.get_by_label("! its console log couldn't be emptied");
    harness.get_all_by_label("Dismiss").next().unwrap().click(); // no-console's, the first
    harness.run();
    click(&mut harness, "Show the 1 dismissed again");
    let sent: Vec<Request> = asked(&wire).into_iter().filter(|r| matches!(r, Request::Dismiss { .. } | Request::Undismiss { .. })).collect();
    assert_eq!(
        sent,
        [
            Request::Dismiss { server: "alpha".into(), warning: "no-console".into() },
            Request::Undismiss { server: "alpha".into() },
        ]
    );
}

#[test]
fn a_server_open_brings_its_console_into_the_panel() {
    let (mut harness, wire) = window(Page::Servers);
    assert_eq!(wire.borrow().console, None);
    click(&mut harness, "[^_^] Alpha");
    assert_eq!(wire.borrow().console, Some(1), "its console comes with the feed");
    wire.borrow_mut().incoming.push(Incoming::Update(Update::Console {
        server: 1,
        lines: vec![
            ConsoleLine { text: "──── 2026-12-01 12:00:00 UTC · started by the Superintendent · x ────".into(), tone: Tone::Start },
            ConsoleLine { text: "[Alpha] started (process 5)".into(), tone: Tone::Good },
        ],
        history: true,
        dropped: 0,
    }));
    harness.run();
    harness.get_by_label("[Alpha] started (process 5)");
    harness.get_by_label("Console: Alpha");
    click(&mut harness, "Events");
    assert_eq!(wire.borrow().console, None, "its events instead: the console stops coming");
    assert!(harness.query_by_label("[Alpha] started (process 5)").is_none());
}

#[test]
fn the_log_panel_shows_this_pages_part_or_every_part() {
    let (mut harness, _wire) = window(Page::Servers);
    assert!(harness.query_by_label_contains("Huragok 0.8.0 started").is_none());
    click(&mut harness, "Every part");
    assert!(harness.query_by_label_contains("Huragok 0.8.0 started").is_some());
    assert!(harness.query_by_label_contains("Bravo Player muted for 1 day").is_some());
}

#[test]
fn a_players_buttons_act_on_every_server_by_their_player_id_with_a_reason_and_a_time() {
    let (mut harness, wire) = window(Page::Players);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    type_into(&mut harness, "Reason", "spawn killing");
    type_into(&mut harness, "Time", "7d");
    for button in ["Warn", "Mute", "Unmute", "Kick", "Pardon", "Ban", "Unban", "Strikes", "Clear strikes"] {
        click(&mut harness, button);
        // A lift and clearing strikes ask first (decided 22 December 2026)
        if ["Unmute", "Pardon", "Unban", "Clear strikes"].contains(&button) {
            click(&mut harness, "Yes");
        }
    }
    let moderate = |what: &str, time: Option<&str>| Request::Moderate {
        what: what.into(),
        player: BRAVO.into(),
        time: time.map(str::to_string),
        reason: "spawn killing".into(),
        by: String::new(),
        kind: String::new(),
        shadow: false,
    };
    let sent: Vec<Request> = asked(&wire).into_iter().filter(|r| !matches!(r, Request::Find { .. } | Request::Player { .. })).collect();
    assert_eq!(
        sent,
        [
            moderate("warn", None),
            moderate("mute", Some("7d")),
            moderate("unmute", None),
            moderate("kick", Some("7d")),
            moderate("pardon", None),
            moderate("ban", Some("7d")),
            moderate("unban", None),
            Request::Strikes { player: BRAVO.into(), clear: false, rule: None, reason: String::new() },
            Request::Strikes { player: BRAVO.into(), clear: true, rule: None, reason: "spawn killing".into() },
        ]
    );
}

#[test]
fn a_players_mute_silences_their_voice_or_text_alone_and_can_be_a_shadow_mute() {
    // P15: what Mute silences, and a shadow mute (they aren't told)
    let (mut harness, wire) = window(Page::Players);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    click(&mut harness, "voice");
    click(&mut harness, "Shadow");
    click(&mut harness, "Mute");
    click(&mut harness, "Kick");
    let sent: Vec<Request> = asked(&wire).into_iter().filter(|r| matches!(r, Request::Moderate { .. })).collect();
    let moderate = |what: &str, kind: &str, shadow: bool| Request::Moderate {
        what: what.into(),
        player: BRAVO.into(),
        time: None,
        reason: String::new(),
        by: String::new(),
        kind: kind.into(),
        shadow,
    };
    assert_eq!(sent, [moderate("mute", "voice", true), moderate("kick", "", false)], "only a mute has a kind");
}

#[test]
fn who_is_on_is_searched_by_team_and_a_name_a_typo_away_is_said_so() {
    // P11: Vergil's search in the window, fields and near names
    let (mut harness, _wire) = window(Page::Players);
    type_into(&mut harness, "Find a player", "team:blue");
    harness.run();
    assert!(harness.query_by_label("Bravo Player b2b2b2b2 (#4) [Alpha]").is_none());
    harness.get_by_label("Nobody on now is called that.");
    let (mut harness, _wire) = window(Page::Players);
    type_into(&mut harness, "Find a player", "brovo team:red");
    harness.run();
    harness.get_by_label("Bravo Player b2b2b2b2 (#4) [Alpha]");
    harness.get_by_label("player, near the name typed");
}

#[test]
fn players_seen_are_searched_by_name_id_or_number_and_the_answer_shows_under_the_player() {
    let seen = Seen { player_id: "d".repeat(64), name: "Delta".into(), names: vec!["Old Name".into()], last_seen: 1_796_000_000, visits: 3, rank: "player".into(), ..Seen::default() };
    let found = (Request::Find { text: String::new() }, Reply { ok: true, seen: vec![seen], ..Reply::default() });
    let (mut harness, wire) = window_answering(Page::Players, vec![found]);
    type_into(&mut harness, "Find a player", "del");
    // the search waits for typing to settle, then asks
    for _ in 0..40 {
        harness.step();
    }
    harness.run();
    assert!(asked(&wire).iter().any(|r| *r == Request::Find { text: "del".into() }), "{:?}", asked(&wire));
    click(&mut harness, "Delta dddddddd");
    wire.borrow_mut().replies.push((
        Request::Moderate { what: String::new(), player: String::new(), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false },
        Reply::no("Nobody called 'Delta' is on now: warned as they next join"),
    ));
    click(&mut harness, "Warn");
    harness.get_by_label("Nobody called 'Delta' is on now: warned as they next join");
}

#[test]
fn an_address_is_let_through_the_vpn_block_or_checked_hidden_and_an_allowance_revoked() {
    // P12, P13: the Moderation page's VPN box (the address typed hidden while IPs are, P30), and Revoke in force
    let vpn = InForce { kind: "vpn".into(), id: 3, target: "198.51.100.0/24".into(), ip: "198.51.100.0/24".into(), by: "Host".into(), lift: "vpnrevoke".into(), ..InForce::default() };
    let moderation = Moderation { in_force: vec![vpn], ..Moderation::default() };
    let (mut harness, wire) = window_answering(Page::Moderation, vec![(Request::Moderation, Reply { ok: true, moderation: Some(moderation), ..Reply::default() })]);
    harness.get_by_label("VPN OK");
    assert!(harness.query_by_label("198.51.100.0/24").is_none(), "hidden until IPs are shown");
    click(&mut harness, "Revoke");
    // Asked first, the address never in the question
    harness.get_by_label("Take this address's way through the VPN block back? On every server, a VPN keeps them out again.");
    assert!(!asked(&wire).iter().any(|r| matches!(r, Request::Vpn { .. })));
    click(&mut harness, "Yes");
    assert!(asked(&wire).contains(&Request::Vpn { allow: false, target: "198.51.100.0/24".into(), note: String::new(), by: String::new() }));
    click(&mut harness, "VPN block");
    type_into(&mut harness, "Address or range", "203.0.113.9");
    type_into(&mut harness, "Note", "a regular");
    click(&mut harness, "Allow through the VPN block");
    click(&mut harness, "Check this address");
    let sent = asked(&wire);
    assert!(sent.contains(&Request::Vpn { allow: true, target: "203.0.113.9".into(), note: "a regular".into(), by: String::new() }), "{sent:?}");
    assert!(sent.contains(&Request::CheckIp { ip: "203.0.113.9".into(), by: String::new() }), "{sent:?}");
}

#[test]
fn findings_are_listed_with_the_chat_around_them_marked_seen_and_an_act_rule_picked() {
    // D35, P16-P18: the Moderation page's findings, newest first; one marked seen, or all; a type acting through a rule
    let call = FindingLine {
        id: 12,
        time: 1_800_000_000,
        server: "Alpha".into(),
        kind: "call".into(),
        review: true,
        by: "Bravo".into(),
        title: "Bravo called for staff".into(),
        detail: "They said: \"admin pls\" (player chat, as typed). Read the chat around it before acting.".into(),
        evidence: vec![
            EvidenceLine { time: 1_800_000_000, at: "before".into(), name: "Alice".into(), channel: "all".into(), text: "gg".into() },
            EvidenceLine { time: 1_800_000_001, at: "trigger".into(), name: "Bravo".into(), channel: "all".into(), text: "admin pls".into() },
        ],
        capture: "collecting".into(),
        gaps: vec!["Huragok's console had signed in less than 2 minutes before: earlier chat is missing".into()],
        ..FindingLine::default()
    };
    let rate = FindingLine {
        id: 13,
        kind: "kill_rate".into(),
        review: true,
        title: "Unusual kill rate: Kilo".into(),
        unverified: "who killed whom".into(),
        acted: "Kilo got strike 1 of 1 on cheating: kicked for 1 hour".into(),
        ..FindingLine::default()
    };
    let acts = vec![ActRow { kind: "kill_rate".into(), said: "an unusual kill rate".into(), key: "findings.act.kill_rate".into(), rule: None }];
    let moderation = Moderation { findings: vec![rate, call], acts, ..lists() };
    let (mut harness, wire) = window_answering(Page::Moderation, vec![(Request::Moderation, Reply { ok: true, moderation: Some(moderation), ..Reply::default() })]);
    harness.get_by_label("Findings (2 to review)");
    harness.get_by_label("Bravo called for staff");
    harness.get_by_label("unverified");
    // Its chat around it, opened
    click(&mut harness, "Finding 12: what's behind it");
    harness.get_by_label("admin pls");
    harness.get_by_label("THIS");
    harness.get_by_label_contains("earlier chat is missing");
    click(&mut harness, "Finding 13: what's behind it");
    harness.get_by_label_contains("Acted on: Kilo got strike 1 of 1 on cheating");
    // Seen: one, then all
    harness.get_all_by_label("Seen").next().unwrap().click();
    harness.run();
    assert!(asked(&wire).contains(&Request::ClearFindings { what: "13".into(), by: String::new() }), "{:?}", asked(&wire));
    click(&mut harness, "Mark all seen");
    assert!(asked(&wire).contains(&Request::ClearFindings { what: "all".into(), by: String::new() }));
    // A type acting through a rule: the setting, by the rule's id
    click(&mut harness, "Act on findings");
    harness.get_all_by_label("an unusual kill rate:").last().unwrap().click();
    harness.run();
    click(&mut harness, "slurs (mute 1d, kick 1h)");
    assert!(asked(&wire).contains(&Request::Setting { key: "findings.act.kill_rate".into(), value: Some("1".into()) }), "{:?}", asked(&wire));
}

#[test]
fn whats_in_force_is_lifted_from_the_moderation_page_once_said_yes_to() {
    let (mut harness, wire) = window_answering(Page::Moderation, vec![moderation_reply()]);
    click(&mut harness, "Lift the ban");
    // Asked first, beside the row (decided 22 December 2026; the audit of 7 December 2026, G3): No sends nothing
    harness.get_by_label("Lift the ban on Charlie? It's lifted on every server.");
    click(&mut harness, "No");
    assert!(harness.query_by_label("Lift the ban on Charlie? It's lifted on every server.").is_none());
    assert!(!asked(&wire).iter().any(|r| matches!(r, Request::Moderate { .. })), "nothing before the yes");
    click(&mut harness, "Lift the ban");
    click(&mut harness, "Yes");
    assert!(asked(&wire).contains(&Request::Moderate {
        what: "unban".into(),
        player: "c".repeat(64),
        time: None,
        reason: String::new(),
        by: String::new(),
        kind: String::new(),
        shadow: false
    }));
}

fn discord_reply() -> (Request, Reply) {
    let view = DiscordView {
        mode: "bot".into(),
        phase: "online".into(),
        online: true,
        bot: "Huragok".into(),
        guild: "Test Discord".into(),
        guild_id: "1000".into(),
        has_token: true,
        logins_today: 2,
        channels: vec![
            DiscordChannel { key: "staff".into(), id: "4001".into(), name: "staff".into(), set: true, kinds: vec!["reports-player".into(), "calls-called".into()], readers: "private".into(), ..DiscordChannel::default() },
            DiscordChannel { key: "info".into(), id: "4002".into(), name: "general".into(), set: true, readers: "@everyone reads".into(), ..DiscordChannel::default() },
            DiscordChannel { key: "alerts".into(), id: "4001".into(), name: "staff".into(), set: false, blocked: Some("Missing Access".into()), ..DiscordChannel::default() },
        ],
        feeds: vec![("Alpha".into(), "4005".into(), "alpha-feed".into())],
        feeds_by_id: vec![(1, "4005".into(), "alpha-feed".into())],
        choices: vec![("4001".into(), "staff".into()), ("4002".into(), "general".into()), ("4005".into(), "alpha-feed".into()), ("4006".into(), "bravo-feed".into())],
        kinds: vec![("alerts-crashed".into(), "alerts".into()), ("calls-called".into(), "staff".into())],
        ..DiscordView::default()
    };
    (Request::Discord, Reply { ok: true, message: "online".into(), discord: Some(view), ..Reply::default() })
}

#[test]
fn the_discord_page_shows_where_the_bot_stands_and_whats_posted_where_and_never_shows_a_token() {
    let claim = (Request::DiscordClaim, Reply::yes("In your Discord, type: /huragok claim code:ABCD-EFGH\nIt works once, for 15 minutes."));
    let (mut harness, wire) = window_answering(Page::Discord, vec![discord_reply(), claim]);
    harness.run();
    harness.get_by_label("Online as Huragok in Test Discord");
    harness.get_by_label("Its Discord: Test Discord (1000)");
    harness.get_by_label("Token: kept");
    harness.get_by_label("reports-player, calls-called");
    // A drop-down says what's picked: alerts unset falls back on staff's channel
    let picked = |harness: &Harness<'static, Gui>, label: &str| harness.get_by_label(label).accesskit_node().value().map(|v| v.to_string());
    assert_eq!(picked(&harness, "alerts").as_deref(), Some("falls back to #staff"));
    harness.get_by_label("refused: Missing Access");
    harness.get_by_label("private");
    harness.get_by_label("@everyone reads");
    assert_eq!(picked(&harness, "Alpha's feed").as_deref(), Some("#alpha-feed"));
    click(&mut harness, "Make a claim code");
    harness.get_by_label("In your Discord, type: /huragok claim code:ABCD-EFGH");
    type_into(&mut harness, "The bot's token", "abc.def.ghi");
    assert!(harness.query_by_label_contains("abc.def.ghi").is_none(), "typed, never shown");
    click(&mut harness, "Keep the token");
    assert!(asked(&wire).contains(&Request::DiscordToken { token: Secret("abc.def.ghi".into()) }));
    assert!(asked(&wire).contains(&Request::DiscordClaim));
    click(&mut harness, "Switch the bot off");
    assert!(asked(&wire).contains(&Request::DiscordSwitch { on: false }));
}

#[test]
fn stop_huragok_says_the_servers_keep_running_before_it_asks() {
    let (mut harness, wire) = window(Page::Huragok);
    click(&mut harness, "Stop Huragok");
    harness.get_by_label_contains("Its servers keep running");
    assert!(!asked(&wire).contains(&Request::Stop), "nothing before the yes");
    click(&mut harness, "Yes, stop Huragok");
    assert_eq!(asked(&wire), [Request::Stop], "the stop (its settings read meanwhile, as on every page)");
}

#[test]
fn a_stopped_service_is_said_plainly_and_started_once_as_the_window_opens() {
    let wire = Rc::new(RefCell::new(Wire::default()));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::NotRunning)];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    assert_eq!(wire.borrow().started, 1, "opening the window starts the service");
    harness.get_by_label("Starting Huragok…");
    harness.get_by_label("[   ]");
    // It couldn't: said plainly, with the button to try again; never started again by itself
    wire.borrow_mut().incoming.push(Incoming::State(Connection::NotRunning));
    harness.run();
    harness.get_by_label("Huragok isn't running (data folder C:/huragok-data). Servers it started keep running, unwatched.");
    assert_eq!(wire.borrow().started, 1);
    click(&mut harness, "Start Huragok");
    assert_eq!(wire.borrow().started, 2);
    // A service that went away mid-watch: its rows aren't shown as if they were still known
    wire.borrow_mut().incoming.push(Incoming::State(Connection::Up));
    wire.borrow_mut().incoming.push(Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot()) }));
    harness.run();
    harness.get_by_label("[^_^] Alpha");
    wire.borrow_mut().incoming.push(Incoming::State(Connection::Lost("Huragok closed the connection".into())));
    harness.run();
    harness.get_by_label("Huragok isn't answering: Huragok closed the connection");
    assert!(harness.query_by_label("RUNNING  up 1h 2m").is_none());
}

#[test]
fn what_players_and_servers_wrote_reaches_the_screen_cleaned() {
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut hostile = snapshot();
    hostile.status.rows[0].name = "Evil\u{1b}]52;c;cm0gLXJmIC8=\u{7}Server".into();
    hostile.players[0].tag = "Bob\u{1b}[2J\u{9b}31m\r\u{0}Cy\u{202e}nimda b2b2b2b2 (#4) [Alpha]".into();
    wire.borrow_mut().incoming = vec![
        Incoming::State(Connection::Up),
        Incoming::Update(Update::Snapshot { snapshot: Box::new(hostile) }),
        Incoming::Update(Update::Events { events: vec![event(9, "SUPT", Some((1, "Evil")), "Bob\u{1b}]0;owned\u{7}: hi\u{1b}[31m\ntwo lines")] }),
    ];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    // Its row, and the alert level's words (what's open on it)
    assert!(harness.query_all_by_label_contains("Evil?]52;c;cm0gLXJmIC8=?Server").count() > 0);
    harness.get_by_label_contains("Bob?]0;owned?: hi?[31m two lines");
    click(&mut harness, "VRGL Players");
    harness.get_by_label("Bob?[2J?31m??Cy?nimda b2b2b2b2 (#4) [Alpha]");
    // Nothing anywhere on the screen carries a control character or a bidi control
    let unsafe_char = |c: char| (c.is_control() && c != '\n') || ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c);
    let shown = |node: &egui_kittest::kittest::AccessKitNode<'_>| [node.label(), node.value()].into_iter().flatten().any(|text| text.chars().any(unsafe_char));
    assert_eq!(harness.query_all_by(shown).count(), 0);
    let reads = |node: &egui_kittest::kittest::AccessKitNode<'_>| [node.label(), node.value()].into_iter().flatten().any(|text| text.contains("nimda"));
    assert!(harness.query_all_by(reads).count() > 0, "the check reads what's shown");
}

#[test]
fn a_server_named_as_the_window_opens_is_open_with_its_console_below() {
    let wire = Rc::new(RefCell::new(Wire::default()));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot()) })];
    let mut gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Huragok, "C:/huragok-data");
    gui.open_server("bravo");
    let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    assert_eq!(harness.state().page(), Page::Servers);
    harness.get_by_label("Console: Bravo");
    harness.get_by_label("Start");
    assert_eq!(wire.borrow().console, Some(2));
}

#[test]
fn word_rules_show_their_steps_and_their_words_only_when_asked() {
    let rules = vec![service::feed::RuleRow {
        id: 1,
        name: "slurs".into(),
        words: vec!["badword".into(), "-badwordy".into()],
        steps: vec!["strike 1: muted for 1 day".into(), "strike 2: kicked for 1 hour".into()],
        report_only: false,
        match_names: true,
        ..Default::default()
    }];
    let moderation = Moderation { rules, ..Moderation::default() };
    let reply = (Request::Moderation, Reply { ok: true, moderation: Some(moderation), ..Reply::default() });
    let (mut harness, _wire) = window_answering(Page::Moderation, vec![reply]);
    click(&mut harness, "Word rules (1)");
    harness.get_by_label("slurs");
    harness.get_by_label("2 words · names too");
    harness.get_by_label("strike 2: kicked for 1 hour");
    assert!(harness.query_by_label("badword, -badwordy").is_none(), "a list of slurs isn't on the screen unasked");
    click(&mut harness, "Words");
    harness.get_by_label("badword, -badwordy");
}

// ---- the editors (D10: every change through the local connection, as the commands send it) ------------------------

/// Edits sent: everything but the reads the pages make by themselves.
fn edits(wire: &Rc<RefCell<Wire>>) -> Vec<Request> {
    asked(wire)
        .into_iter()
        .filter(|r| !matches!(r, Request::Find { .. } | Request::Moderation | Request::Commands | Request::Discord | Request::Player { .. } | Request::Settings | Request::EventRule { edit: RuleEdit::List }))
        .collect()
}

/// Clicks the first widget labelled `label` (an editor's rows each have one).
fn click_first(harness: &mut Harness<'static, Gui>, label: &str) {
    harness.get_all_by_label(label).next().unwrap().hover();
    harness.run();
    harness.get_all_by_label(label).next().unwrap().click();
    harness.run();
}

fn lists() -> Moderation {
    Moderation {
        rules: vec![
            RuleRow {
                id: 1,
                name: "slurs".into(),
                words: vec!["badword".into(), "-badwordy".into()],
                steps: vec!["strike 1: muted for 1 day".into(), "strike 2: kicked for 1 hour".into()],
                match_names: true,
                steps_text: "mute 1d, kick 1h".into(),
                strikes: 3,
                ..RuleRow::default()
            },
            RuleRow { id: 2, name: "spam".into(), words: vec!["buy now".into()], report_only: true, steps_text: "report".into(), ..RuleRow::default() },
        ],
        names: vec![NameRow { id: 5, name: "Badname".into(), by: "Host".into(), note: "impersonation".into() }],
        ..Moderation::default()
    }
}

fn lists_reply() -> (Request, Reply) {
    (Request::Moderation, Reply { ok: true, moderation: Some(lists()), ..Reply::default() })
}

#[test]
fn word_rules_are_made_edited_moved_and_retired_only_with_a_yes() {
    let retired = (Request::RuleRetire { rule: String::new() }, Reply::yes("The slurs rule is retired: its 3 strikes stay on the record. It catches nothing from now on."));
    let saved = (
        Request::RuleSave { id: None, name: String::new(), words: Vec::new(), steps: String::new(), match_names: false },
        Reply::yes("The rule is saved."),
    );
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply(), retired, saved]);
    click(&mut harness, "Word rules (2)");
    // A new one: what its steps would do shows as they're typed, and a mistake is a sentence
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Threats");
    type_into(&mut harness, "Words, one a line", "kys\nkill yourself");
    type_into(&mut harness, "Steps", "mute");
    harness.get_by_label("In \"mute\": a mute needs a time (mute 1d), or for good (mute perm).");
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled(), "never sent while it doesn't read");
    type_into(&mut harness, "Steps", " 1d, kick 1h, ban");
    harness.get_by_label("1st: muted for 1 day");
    harness.get_by_label("3rd: banned for good");
    click(&mut harness, "Save the rule");
    harness.get_by_label("The rule is saved.");
    assert!(harness.query_by_label("A new word rule").is_none(), "saved: the form closes");
    // Edited: the form holds its name, words and steps
    click_first(&mut harness, "Edit");
    harness.get_by_label("Editing the slurs rule");
    type_into(&mut harness, "Steps", ", ban");
    click(&mut harness, "Save the rule");
    // Moved: the first can't go up
    assert!(harness.get_all_by_label("Up").next().unwrap().accesskit_node().is_disabled());
    click_first(&mut harness, "Down");
    // Retired only with a yes, saying its strikes stay
    click_first(&mut harness, "Retire");
    harness.get_by_label("Take the slurs rule off? It stops catching anything. Its 3 strikes stay on the record: it's retired, never deleted.");
    click(&mut harness, "No");
    assert!(!edits(&wire).iter().any(|r| matches!(r, Request::RuleRetire { .. })), "nothing before the yes");
    click_first(&mut harness, "Retire");
    click(&mut harness, "Yes");
    harness.get_by_label("The slurs rule is retired: its 3 strikes stay on the record. It catches nothing from now on.");
    assert_eq!(
        edits(&wire),
        [
            Request::RuleSave { id: None, name: "Threats".into(), words: vec!["kys".into(), "kill yourself".into()], steps: "mute 1d, kick 1h, ban".into(), match_names: true },
            Request::RuleSave { id: Some(1), name: "slurs".into(), words: vec!["badword".into(), "-badwordy".into()], steps: "mute 1d, kick 1h, ban".into(), match_names: true },
            Request::RuleMove { rule: "1".into(), up: false },
            Request::RuleRetire { rule: "1".into() },
        ]
    );
}

#[test]
fn names_are_banned_and_lifted_with_a_yes_and_interval_messages_are_only_event_rules() {
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply()]);
    // Decided 4 December 2026: no list of their own, only where they're edited now
    assert!(harness.query_by_label_contains("Interval messages (").is_none());
    harness.get_by_label("Interval messages are event rules: each interval's messages are one timer rule, “Interval messages, every N minutes”, edited under Event rules.");
    click(&mut harness, "Banned names (1)");
    type_into(&mut harness, "Name to ban", "xXSlayerXx");
    type_into(&mut harness, "Note", "impersonating staff");
    click(&mut harness, "Ban the name");
    click(&mut harness, "Lift");
    harness.get_by_label("Lift the banned name Badname? Players may use it again.");
    click(&mut harness, "Yes");
    assert_eq!(edits(&wire), [Request::NameBan { name: "xXSlayerXx".into(), note: "impersonating staff".into() }, Request::NameLift { name: "Badname".into(), id: Some(5) }]);
}

// ---- the event rules' editor (E9 stage 6) -----------------------------------------------------------------------------

fn rules_view() -> RulesView {
    let welcome = EventRule { id: 1, ..EventRule::new("Welcome", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}".into() }]) };
    let full = EventRule { id: 2, on: false, ..EventRule::new("Full", Trigger::Full, vec![Step::Say { to: Where::Here, text: "{server} is full".into(), color: None }]) };
    RulesView {
        rules: vec![
            RuleShown { rule: welcome, read: vec!["WHEN a player joins, on every server".into(), "THEN tell the player: “Hi {player}”".into()] },
            RuleShown { rule: full, read: vec!["WHEN the server fills up, on every server".into()] },
        ],
        runs: vec![RunShown { time: 1_796_040_000, rule: 1, name: "Welcome".into(), server: "Alpha".into(), player: String::new(), how: "test".into(), result: "tell Example Player on Alpha: refused (no such player)".into() }],
        servers: vec![ServerShown { id: 1, name: "Alpha".into(), up: true, gate: None }, ServerShown { id: 2, name: "Bravo".into(), up: false, gate: None }],
        channels: vec![("123456789012345678".into(), "staff".into())],
        most: 128,
        ..RulesView::default()
    }
}

/// The service's answer to every event rules request: the rules as they are, a dry run, a rule saved.
fn rules_reply() -> (Request, Reply) {
    rules_reply_of(rules_view())
}

/// [`rules_reply`], with the rules as `view` has them.
fn rules_reply_of(view: RulesView) -> (Request, Reply) {
    let tried = Tried { trial: 9, rule: 1, name: "Welcome".into(), server: 1, server_name: "Alpha".into(), said: vec!["tell Example Player on Alpha: “Hi Example Player”".into()] };
    let answer = RuleAnswer { ok: true, message: "Done as asked.".into(), saved: Some(3), view: Some(view), tried: Some(tried) };
    (Request::EventRule { edit: RuleEdit::List }, Reply { ok: true, message: answer.message.clone(), event_rules: Some(answer), ..Reply::default() })
}

/// Twelve servers with long names, every other one's console up.
fn long_named_servers() -> Vec<ServerShown> {
    (1..=12).map(|n| ServerShown { id: n, name: format!("Big Team Battle on Valhalla, Standoff and Sandtrap (EU West) number {n}"), up: n % 2 == 1, gate: None }).collect()
}

/// A rule's name as long as one may be (80 characters).
const LONGEST_NAME: &str = "Kick vote wars, Kick vote wars, Kick vote wars, Kick vote wars, Kick vote wars, ";

/// What's wrong with the drop-downs drawn between `top` and `bottom`: one past the window's edge, or one whose label
/// isn't just before it on its line.
fn drop_downs_parted(harness: &Harness<'static, Gui>, width: f32, (top, bottom): (f32, f32)) -> Vec<String> {
    let mut wrong = Vec::new();
    for node in harness.query_all(By::new().predicate(|n| n.role() == Role::ComboBox)).filter(|n| n.rect().top() >= top && n.rect().bottom() <= bottom) {
        let rect = node.rect();
        if rect.right() > width + 0.5 {
            wrong.push(format!("the drop-down “{}” runs past the window's edge ({:.0})", said(&node), rect.right()));
        }
        for label in node.accesskit_node().labelled_by().map(|l| node.new_related(l)) {
            let at = label.rect();
            if !(rect.top()..=rect.bottom()).contains(&at.center().y) || at.right() > rect.left() + 0.5 || rect.left() - at.right() > 24.0 {
                wrong.push(format!("“{}” isn't just before its drop-down (it's at x {:.0}, y {:.0}; the drop-down at x {:.0}, y {:.0})", said(&label), at.left(), at.top(), rect.left(), rect.top()));
            }
        }
    }
    wrong
}

#[test]
fn a_rules_try_it_on_stays_with_its_drop_down_however_long_its_name_or_the_servers() {
    // The editors' audit (29 December 2026): each rule's row wraps, and with a rule's name as long as may be, or long
    // server names, it wrapped between "Try it on" and its drop-down, the jumble the host saw in the form
    assert_eq!(LONGEST_NAME.chars().count(), vergil::event_rules::words::NAME_MOST);
    let mut found = Vec::new();
    for width in [NARROW, WIDE] {
        let mut view = rules_view();
        view.servers = long_named_servers();
        for shown in &mut view.rules {
            shown.rule.name = LONGEST_NAME.into();
        }
        let (mut harness, _) = window_of(Page::Moderation, vec![lists_reply(), rules_reply_of(view)], [width, 2400.0]);
        click(&mut harness, "Event rules (2, 1 on)");
        let rows = (harness.get_by_label("New rule").rect().top() - 0.5, harness.get_by_label("Their last runs (1)").rect().top());
        assert_eq!(harness.get_all_by_label("Try it on").count(), 2);
        found.extend(drop_downs_parted(&harness, width, rows).into_iter().map(|wrong| format!("{width} wide: {wrong}")));
    }
    assert!(found.is_empty(), "{} problems:\n{}", found.len(), found.join("\n"));
}

#[test]
fn event_rules_are_read_back_turned_off_moved_tried_sent_once_and_removed_with_a_yes() {
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply(), rules_reply()]);
    click(&mut harness, "Event rules (2, 1 on)");
    harness.get_by_label("THEN tell the player: “Hi {player}”");
    harness.get_by_label("WHEN the server fills up, on every server");
    // On and off: the rule's own box
    click(&mut harness, "Welcome");
    // Moved: the first can't go up
    assert!(harness.get_all_by_label("Up").next().unwrap().accesskit_node().is_disabled());
    click_first(&mut harness, "Down");
    // Tried on a server whose console is up (Bravo's isn't, so it isn't offered), then sent once
    click_first(&mut harness, "Try it");
    harness.get_by_label("A dry run of “Welcome” on Alpha: nothing was sent. It would:");
    harness.get_by_label("• tell Example Player on Alpha: “Hi Example Player”");
    click(&mut harness, "Send it once on Alpha");
    // Removed only with a yes
    click_first(&mut harness, "Remove");
    harness.get_by_label("Remove “Welcome”? It's gone for good; what it did stays in its runs for 30 days. Turning it off keeps it.");
    click(&mut harness, "No");
    click_first(&mut harness, "Remove");
    click(&mut harness, "Yes");
    harness.get_by_label("Done as asked.");
    // Its last runs, a test run said as one
    click(&mut harness, "Their last runs (1)");
    harness.get_by_label("on Alpha · sent once from a dry run");
    assert_eq!(
        edits(&wire),
        [
            Request::EventRule { edit: RuleEdit::Switch { rule: 1, on: false } },
            Request::EventRule { edit: RuleEdit::Move { rule: 1, up: false } },
            Request::EventRule { edit: RuleEdit::Try { rule: 1, server: 1 } },
            Request::EventRule { edit: RuleEdit::Send { trial: 9 } },
            Request::EventRule { edit: RuleEdit::Remove { rule: 1 } },
        ]
    );
}

#[test]
fn an_event_rule_is_made_from_a_template_or_from_scratch_in_plain_forms_and_checked_before_its_sent() {
    // Tall: the whole form in sight, as a host scrolls to it
    let (mut harness, wire) = window_sized(Page::Moderation, vec![lists_reply(), rules_reply()], 2400.0);
    click(&mut harness, "Event rules (2, 1 on)");
    // From a template: opened in the form as a starting point, saved as it is
    click(&mut harness, "From a template");
    click(&mut harness, "A private hello for each player who joins");
    click(&mut harness, "Open it");
    harness.get_by_label("A new event rule");
    click(&mut harness, "Save the rule");
    assert!(harness.query_by_label("A new event rule").is_none(), "saved: the form closes");
    // From scratch: what's wrong is said as it's written, and nothing is sent until it checks
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Hello there");
    harness.get_by_label("THEN, step 1: a message can't be empty");
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled());
    type_into(&mut harness, "Message", "Hi {player}, {players} on");
    // (a drop-down shows its first few: what's further down is scrolled to)
    click(&mut harness, "Trigger");
    click(&mut harness, "a game starts");
    harness.get_by_label("THEN: tell_player needs a player, and a game_start trigger has none");
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled());
    click(&mut harness, "Trigger");
    click(&mut harness, "a player joins");
    click(&mut harness, "Add a condition");
    click(&mut harness, "Add a step");
    harness.get_by_label("THEN, step 2: a message can't be empty");
    let messages: Vec<_> = harness.get_all_by_label("Message").collect();
    messages[1].focus();
    harness.run();
    harness.get_all_by_label("Message").nth(1).unwrap().type_text("{player} joined");
    harness.run();
    harness.get_by_label("AND THEN say on this server: “{player} joined”");
    click(&mut harness, "Save the rule");
    let template = vergil::event_rules::templates::find("welcome").unwrap().rule(None);
    let mut made = EventRule::new("Hello there", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}, {players} on".into() }, Step::Say { to: Where::Here, text: "{player} joined".into(), color: None }]);
    made.only_if.push(vergil::event_rules::Condition::Players { server: None, at_least: 1, at_most: 128 });
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: template } }, Request::EventRule { edit: RuleEdit::Save { rule: made } }]);
}

#[test]
fn a_rule_reading_uneven_teams_opens_switched_off_with_its_gap_to_set() {
    // Decided 4 December 2026: it never acts by itself; set its gap, keep it, turn it on in the list
    let (mut harness, wire) = window_sized(Page::Moderation, vec![lists_reply(), rules_reply()], 2400.0);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "From a template");
    click(&mut harness, "Lopsided teams shuffled as a team game starts (starts off)");
    click(&mut harness, "Open it");
    harness.get_by_label("A rule that reads uneven teams starts off: check its gap, keep it, then turn it on in the list.");
    assert!(harness.get_by_label("On: it fires").accesskit_node().is_disabled(), "never on as it's made");
    harness.get_by_label("Biggest team ahead of the smallest by at least (players)");
    harness.get_by_label("AND this server's teams are uneven: the biggest has 2 players or more than the smallest with anyone on");
    click(&mut harness, "Save the rule");
    let template = vergil::event_rules::templates::find("shuffle-team-games").unwrap().rule(None);
    assert!(!template.on);
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: template } }]);
}

#[test]
fn a_template_that_starts_off_says_so_in_the_picker_and_opens_switched_off() {
    // Picked 22 December 2026: staff-on-duty starts off; its box can be ticked before it's kept
    let (mut harness, wire) = window_sized(Page::Moderation, vec![lists_reply(), rules_reply()], 2400.0);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "From a template");
    click(&mut harness, "Staff on duty, said as they join (starts off)");
    click(&mut harness, "Open it");
    let on = harness.get_by_label("On: it fires");
    assert!(!on.accesskit_node().is_disabled(), "it can be turned on before it's kept");
    click(&mut harness, "Save the rule");
    let template = vergil::event_rules::templates::find("staff-on-duty").unwrap().rule(None);
    assert!(!template.on);
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: template } }]);
}

// ---- the event rule form's layout (the host saw it jumbled, 26 December 2026) ------------------------------------------

/// A narrow window (about as narrow as it goes) and the tests' usual.
const NARROW: f32 = 700.0;
const WIDE: f32 = 1180.0;

/// Tall enough to have the whole form in sight, 8 conditions, 8 steps and 8 OTHERWISE steps at the narrowest, an
/// `any_of` among them (a widget out of sight takes no click).
const FORM_HEIGHT: f32 = 4000.0;

/// What the form shows, by role: what's read, pressed, ticked, picked, typed into or dragged.
const SHOWN: [Role; 7] = [Role::Label, Role::Button, Role::CheckBox, Role::ComboBox, Role::TextInput, Role::MultilineTextInput, Role::SpinButton];

/// A widget's words: a label's are its value (AccessKit's way), anything else's its label (its own, or what labels it).
fn said(node: &egui_kittest::Node<'_>) -> String {
    let node = node.accesskit_node();
    if node.role() == Role::Label { node.value() } else { node.label() }.unwrap_or_default()
}

/// A widget of the form as a screen reader has it: what it is, its words, where it's drawn, and where what labels it is.
struct Widget {
    role: Role,
    said: String,
    value: String,
    rect: egui::Rect,
    /// The labels it's read by: their words and where they're drawn.
    labels: Vec<(String, egui::Rect)>,
}

impl Widget {
    fn is(&self, role: Role, words: &str) -> bool {
        self.role == role && self.said == words
    }

    /// Itself, named in a sentence.
    fn named(&self) -> String {
        format!("{:?} “{}”", self.role, self.said)
    }

    /// Whether its middle is on the line `line` spans.
    fn on_line(&self, line: egui::Rect) -> bool {
        (line.top()..=line.bottom()).contains(&self.rect.center().y)
    }
}

/// The form open on a new rule, with as many conditions, steps and OTHERWISE steps as a rule may have.
fn full_form(width: f32) -> Harness<'static, Gui> {
    full_form_of(width, rules_view())
}

/// [`full_form`], with the servers, channels and rules `view` has.
fn full_form_of(width: f32, view: RulesView) -> Harness<'static, Gui> {
    full_form_sized([width, FORM_HEIGHT], view)
}

/// [`full_form_of`], the window this wide and tall.
fn full_form_sized(size: [f32; 2], view: RulesView) -> Harness<'static, Gui> {
    let (mut harness, _) = window_of(Page::Moderation, vec![lists_reply(), rules_reply_of(view)], size);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    for _ in 0..vergil::event_rules::CONDITIONS_MOST {
        click(&mut harness, "Add a condition");
    }
    // A new rule starts with a step
    for _ in 1..vergil::event_rules::STEPS_MOST {
        click(&mut harness, "Add a step");
    }
    for _ in 0..vergil::event_rules::STEPS_MOST {
        click(&mut harness, "Add an OTHERWISE step");
    }
    harness.get_by_label(&format!("Condition {}", vergil::event_rules::CONDITIONS_MOST));
    harness.get_by_label(&format!("Step {}", vergil::event_rules::STEPS_MOST));
    harness.get_by_label(&format!("Otherwise {}", vergil::event_rules::STEPS_MOST));
    assert!(harness.get_by_label("Add an OTHERWISE step").accesskit_node().is_disabled(), "8 at most");
    harness
}

/// The words of every item the drop-down labelled `combo` offers, in its order; then it's closed again.
fn offered(harness: &mut Harness<'static, Gui>, combo: &str) -> Vec<String> {
    click(harness, combo);
    let items: Vec<String> = harness.get_by_role(Role::ListBox).query_all_by_role(Role::Button).map(|item| said(&item)).collect();
    click(harness, combo);
    assert!(harness.query_by_role(Role::ListBox).is_none(), "{combo}'s drop-down closes again");
    items
}

/// Picks `kind` from the drop-down labelled `combo` with the pointer: opened, scrolled to (a drop-down shows its first
/// few), clicked.
fn pick(harness: &mut Harness<'static, Gui>, combo: &str, kind: &str) {
    harness.get_by_label(combo).click();
    harness.run();
    assert!(harness.query_by_role(Role::ListBox).is_some(), "{combo}'s drop-down opens (to pick {kind})");
    harness.get_by_role(Role::ListBox).get_by_label(kind).scroll_to_me();
    harness.run();
    harness.get_by_role(Role::ListBox).get_by_label(kind).click();
    harness.run();
    assert!(harness.query_by_role(Role::ListBox).is_none(), "{combo}'s drop-down closes as {kind} is picked");
    assert_eq!(harness.get_by_label(combo).accesskit_node().value().as_deref(), Some(kind), "{combo} shows what was picked");
}

/// The form's widgets, from its title to its Save button, top to bottom. (Until the editors' audit of 29 December 2026
/// the shared drop-down held each in an empty label, left out here; now [`jumbled`] counts one as a problem.)
fn form_widgets(harness: &Harness<'static, Gui>) -> Vec<Widget> {
    let top = harness.get_by_label("A new event rule").rect().top();
    let bottom = harness.get_by_label("Save the rule").rect().bottom();
    harness
        .query_all(By::new().predicate(|n| SHOWN.contains(&n.role())))
        .map(|n| Widget {
            role: n.accesskit_node().role(),
            said: said(&n),
            value: n.accesskit_node().value().unwrap_or_default(),
            rect: n.rect(),
            labels: n.accesskit_node().labelled_by().map(|l| n.new_related(l)).map(|l| (said(&l), l.rect())).collect(),
        })
        .filter(|w| w.rect.top() >= top - 0.5 && w.rect.bottom() <= bottom + 0.5)
        .collect()
}

/// Every widget of the form as it's drawn: its role, words, value and place, to the point.
fn drawn(harness: &Harness<'static, Gui>) -> Vec<(String, String, String, [i32; 4])> {
    form_widgets(harness)
        .into_iter()
        .map(|w| {
            let place = [w.rect.left(), w.rect.top(), w.rect.right(), w.rect.bottom()].map(|v| v.round() as i32);
            (format!("{:?}", w.role), w.said, w.value, place)
        })
        .collect()
}

/// How far apart the furthest of these are.
fn spread(xs: &[f32]) -> f32 {
    xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min)
}

/// What's wrong with the form's layout as it's drawn: widgets overlapping or past the window's edge, an empty label, a
/// label parted from its field, something on a block's first line that isn't its number, kind or buttons, its fields not
/// indented under it, a row's buttons out of line with the others'.
fn jumbled(harness: &Harness<'static, Gui>, width: f32) -> Vec<String> {
    let widgets = form_widgets(harness);
    let mut wrong = Vec::new();
    for (i, a) in widgets.iter().enumerate() {
        let ra = a.rect;
        if ra.right() > width + 0.5 {
            wrong.push(format!("{} runs past the window's edge ({:.0} > {width})", a.named(), ra.right()));
        }
        if a.role == Role::Label && a.said.is_empty() {
            wrong.push(format!("an empty label at x {:.0}, y {:.0}", ra.left(), ra.top()));
        }
        for b in &widgets[i + 1..] {
            let both = ra.intersect(b.rect);
            if both.width() > 0.5 && both.height() > 0.5 {
                wrong.push(format!("{} overlaps {}", a.named(), b.named()));
            }
        }
        for (words, rl) in &a.labels {
            if words.is_empty() {
                wrong.push(format!("{} is read by an empty label", a.named()));
            } else if !(ra.top()..=ra.bottom()).contains(&rl.center().y) {
                wrong.push(format!("“{words}” is on another line from its {}", a.named()));
            } else if rl.right() > ra.left() + 0.5 || ra.left() - rl.right() > 24.0 {
                wrong.push(format!("“{words}” isn't just before its {} (it ends at {:.0}, the field starts at {:.0})", a.named(), rl.right(), ra.left()));
            }
        }
    }
    // WHEN, then each condition, step and OTHERWISE step: a first line, its fields indented under it; and within a
    // `not` or an `any_of`, each of its blocks ("not", "or 1"…) the same
    let nested = |w: &Widget| w.said == "not" || w.said.strip_prefix("or ").is_some_and(|n| n.parse::<u32>().is_ok());
    let starts = |w: &Widget| {
        w.role == Role::ComboBox && (w.said == "Trigger" || w.said.starts_with("Condition ") || w.said.starts_with("Step ") || w.said.starts_with("Otherwise ") || nested(w))
    };
    let ends: Vec<f32> = widgets
        .iter()
        .filter(|w| {
            starts(w)
                || w.is(Role::Label, "ONLY IF (all of them)")
                || ["Add a condition", "Add a step", "Add an OTHERWISE step", "Add an alternative"].iter().any(|words| w.is(Role::Button, words))
        })
        .map(|w| w.rect.top())
        .collect();
    let mut first_at = Vec::new();
    let mut lined: std::collections::BTreeMap<String, Vec<f32>> = std::collections::BTreeMap::new();
    for head in widgets.iter().filter(|w| starts(w)) {
        let (rh, title) = (head.rect, head.said.as_str());
        let mut buttons: Vec<&Widget> = widgets.iter().filter(|w| w.role == Role::Button && w.on_line(rh) && w.rect.left() >= rh.right()).collect();
        buttons.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        let words: Vec<&str> = buttons.iter().map(|b| b.said.as_str()).collect();
        let want: &[&str] = if title.starts_with("Step ") || title.starts_with("Otherwise ") {
            &["Up", "Down", "Remove"]
        } else if title.starts_with("Condition ") || title.starts_with("or ") {
            &["Remove"]
        } else {
            &[]
        };
        if words != want {
            wrong.push(format!("{title}'s line has the buttons {words:?}, not {want:?}"));
        }
        if title != "Trigger" {
            if let Some(first) = buttons.first() {
                first_at.push(first.rect.left());
            }
            // A list's blocks line up with each other; blocks within others, with those as deep (their words start at
            // the same place)
            let section = if nested(head) {
                let words = head.labels.first().map_or(0.0, |(_, r)| r.left());
                format!("blocks within others (at {words:.0})")
            } else {
                format!("{}s", title.split(' ').next().unwrap_or_default())
            };
            lined.entry(format!("{section}' kind drop-downs")).or_default().push(rh.left());
            for button in &buttons {
                lined.entry(format!("{section}' {} buttons", button.said)).or_default().push(button.rect.left());
            }
        }
        let own = |w: &Widget| w.rect == rh || head.labels.iter().any(|(_, r)| *r == w.rect) || buttons.iter().any(|b| b.rect == w.rect) || w.is(Role::Label, "WHEN");
        let end = ends.iter().copied().filter(|top| *top > rh.bottom()).fold(f32::MAX, f32::min);
        let left = widgets.iter().filter(|w| w.on_line(rh)).map(|w| w.rect.left()).fold(f32::MAX, f32::min);
        for w in widgets.iter().filter(|w| !own(w)) {
            let middle = w.rect.center().y;
            if w.on_line(rh) {
                wrong.push(format!("{} is on {title}'s first line", w.named()));
            } else if middle > rh.bottom() && middle < end && w.rect.left() < left + 8.0 {
                wrong.push(format!("{} of {title} isn't indented under it", w.named()));
            }
        }
    }
    for (what, xs) in &lined {
        if spread(xs) > 0.5 {
            wrong.push(format!("the {what} aren't in line: {xs:?}"));
        }
    }
    if spread(&first_at) > 0.5 {
        wrong.push(format!("the rows' first buttons aren't in line: {first_at:?}"));
    }
    wrong
}

/// Problems found, each said once, with what had just been picked when it was first seen.
#[derive(Default)]
struct Found {
    seen: std::collections::HashSet<String>,
    said: Vec<String>,
}

impl Found {
    fn add(&mut self, after: &str, wrong: Vec<String>) {
        for problem in wrong {
            if self.seen.insert(problem.clone()) {
                self.said.push(format!("{after}: {problem}"));
            }
        }
    }
}

/// Every trigger, condition and step kind picked in turn on a form with 8 conditions and 8 steps, `width` wide, the
/// layout checked after each: nothing overlaps or runs past the window, each label sits just before its own field on
/// its line, each block's fields are indented under its first line, and its buttons line up with every other block's.
fn every_kind_laid_out(width: f32) {
    let mut harness = full_form(width);
    let mut found = Found::default();
    found.add("opened", jumbled(&harness, width));
    let triggers = offered(&mut harness, "Trigger");
    let conditions = offered(&mut harness, "Condition 1");
    let steps = offered(&mut harness, "Step 1");
    // Every kind the engine has: its lines' kinds (staff_off is staff_on's "nobody")
    let lines = (vergil::event_rules::lines::TRIGGERS.len(), vergil::event_rules::lines::CONDITIONS.len() - 1, vergil::event_rules::lines::STEPS.len());
    assert_eq!((triggers.len(), conditions.len(), steps.len()), lines, "every kind is offered: {triggers:?} {conditions:?} {steps:?}");
    assert_eq!(offered(&mut harness, "Otherwise 1"), steps, "OTHERWISE offers THEN's steps");
    // Each in the next row along, so the rows end up holding different kinds
    for (at, kind) in conditions.iter().enumerate() {
        let combo = format!("Condition {}", at % vergil::event_rules::CONDITIONS_MOST + 1);
        pick(&mut harness, &combo, kind);
        found.add(&format!("{combo} {kind}"), jumbled(&harness, width));
    }
    for (at, kind) in steps.iter().enumerate() {
        for list in ["Step", "Otherwise"] {
            let combo = format!("{list} {}", at % vergil::event_rules::STEPS_MOST + 1);
            pick(&mut harness, &combo, kind);
            found.add(&format!("{combo} {kind}"), jumbled(&harness, width));
        }
    }
    for kind in &triggers {
        pick(&mut harness, "Trigger", kind);
        found.add(&format!("Trigger {kind}"), jumbled(&harness, width));
    }
    assert!(found.said.is_empty(), "{width} points wide, {} problems:\n{}", found.said.len(), found.said.join("\n"));
}

#[test]
fn the_event_rule_form_keeps_each_label_with_its_field_and_the_rows_buttons_in_line_for_every_kind_in_a_narrow_window() {
    every_kind_laid_out(NARROW);
}

#[test]
fn the_event_rule_form_keeps_each_label_with_its_field_and_the_rows_buttons_in_line_for_every_kind_in_a_wide_window() {
    every_kind_laid_out(WIDE);
}

#[test]
fn a_kind_changed_and_changed_back_leaves_nothing_behind_from_the_kind_between() {
    for width in [NARROW, WIDE] {
        let mut harness = full_form(width);
        let blocks = [
            ("Trigger", "a player earns a medal", "at set times"),
            ("Condition 1", "staff are on (or aren't)", "the player's kills for each death"),
            ("Step 1", "tell the staff, privately", "post to Discord"),
        ];
        for (combo, kind, between) in blocks {
            pick(&mut harness, combo, kind);
            let before = drawn(&harness);
            pick(&mut harness, combo, between);
            assert_ne!(drawn(&harness), before, "{combo}: {between} shows its own fields");
            pick(&mut harness, combo, kind);
            assert_eq!(drawn(&harness), before, "{width} wide, {combo}: {kind}, then {between}, then {kind} again");
        }
    }
}

/// Every condition kind picked in turn within an `any_of` (its "or 1") and within a `not` (the one in its "or 2"), on the
/// full form `width` wide, the layout checked after each as [`every_kind_laid_out`] checks it: blocks within blocks keep
/// the same rules, their buttons in line with every other block's.
fn every_nested_kind_laid_out(width: f32) {
    let mut harness = full_form(width);
    let conditions = offered(&mut harness, "Condition 2");
    pick(&mut harness, "Condition 1", "any of several holds (or)");
    pick(&mut harness, "or 2", "not: a condition doesn't hold");
    let mut found = Found::default();
    found.add("an any_of with a not in it", jumbled(&harness, width));
    let alternatives = offered(&mut harness, "or 1");
    let negated = offered(&mut harness, "not");
    let but = |left_out: &[&str]| conditions.iter().filter(|kind| !left_out.contains(&kind.as_str())).cloned().collect::<Vec<_>>();
    assert_eq!(alternatives, but(&["any of several holds (or)"]), "an alternative is any condition but another any_of");
    assert_eq!(negated, but(&["any of several holds (or)", "not: a condition doesn't hold"]), "a not's is any but not and any_of");
    for kind in &negated {
        pick(&mut harness, "not", kind);
        found.add(&format!("not {kind}"), jumbled(&harness, width));
    }
    for kind in &alternatives {
        pick(&mut harness, "or 1", kind);
        found.add(&format!("or 1 {kind}"), jumbled(&harness, width));
    }
    assert!(found.said.is_empty(), "{width} points wide, {} problems:\n{}", found.said.len(), found.said.join("\n"));
}

#[test]
fn blocks_within_a_not_or_an_any_of_keep_the_layout_for_every_kind_in_a_narrow_window() {
    every_nested_kind_laid_out(NARROW);
}

#[test]
fn blocks_within_a_not_or_an_any_of_keep_the_layout_for_every_kind_in_a_wide_window() {
    every_nested_kind_laid_out(WIDE);
}

/// [`type_into`] the `n`th field labelled `label` (from the top), what's in it selected first, so the text takes its
/// place.
fn type_over(harness: &mut Harness<'static, Gui>, label: &str, n: usize, text: &str) {
    harness.get_all_by_label(label).nth(n).unwrap().focus();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_all_by_label(label).nth(n).unwrap().type_text(text);
    harness.run();
}

/// [`pick`] from the `n`th drop-down labelled `combo` (from the top).
fn pick_nth(harness: &mut Harness<'static, Gui>, combo: &str, n: usize, kind: &str) {
    harness.get_all_by_label(combo).nth(n).unwrap().click();
    harness.run();
    harness.get_by_role(Role::ListBox).get_by_label(kind).scroll_to_me();
    harness.run();
    harness.get_by_role(Role::ListBox).get_by_label(kind).click();
    harness.run();
    assert_eq!(harness.get_all_by_label(combo).nth(n).unwrap().accesskit_node().value().as_deref(), Some(kind), "{combo} {n} shows what was picked");
}

/// The servers and channels the rules' view names, as the lines read them.
fn view_names<T>(read: impl FnOnce(&vergil::event_rules::Names<'_>) -> T) -> T {
    let view = rules_view();
    let servers = view.server_names();
    read(&vergil::event_rules::Names { servers: &servers, channels: &view.channels })
}

#[test]
fn a_rule_with_an_any_of_a_not_a_counter_a_mark_and_otherwise_is_sent_as_its_lines_read() {
    // The plan's kick vote wars, with a counter: written in the window, sent as the same rule its lines make
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    let id = "ab".repeat(32);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Kick vote wars");
    pick(&mut harness, "Trigger", "a player calls a vote");
    type_into(&mut harness, "Vote", "kick");
    type_into(&mut harness, "Message", "You can't call a kick vote on {target} yet ({left} left).");
    click(&mut harness, "Add a step");
    pick(&mut harness, "Step 2", "cancel the vote");
    // ONLY IF: an any_of, a not in it; a counter
    click(&mut harness, "Add a condition");
    click(&mut harness, "Add a condition");
    pick(&mut harness, "Condition 2", "a counter is in a range");
    type_into(&mut harness, "Counter", "kick_votes");
    pick(&mut harness, "Back to 0", "each day");
    type_over(&mut harness, "In range", 0, "3-");
    pick(&mut harness, "Condition 1", "any of several holds (or)");
    pick(&mut harness, "or 2", "not: a condition doesn't hold");
    type_into(&mut harness, "IDs", &id);
    pick(&mut harness, "or 1", "someone has a mark");
    type_into(&mut harness, "Mark", "kick_voted_by");
    pick(&mut harness, "On", "the player about the vote's target");
    // An any_of holds two at least: neither alternative can go
    let removes = harness.get_all_by_label("Remove").filter(|r| r.accesskit_node().is_disabled()).count();
    assert_eq!(removes, 2, "the two alternatives' Remove, and nothing else's, are off");
    // OTHERWISE: a mark for an hour, and the counter counted
    click(&mut harness, "Add an OTHERWISE step");
    pick(&mut harness, "Otherwise 1", "mark someone");
    type_over(&mut harness, "Mark", 1, "kick_voted");
    pick_nth(&mut harness, "On", 1, "the player about the vote's target");
    click(&mut harness, "Add an OTHERWISE step");
    pick(&mut harness, "Otherwise 2", "change a counter");
    type_over(&mut harness, "Counter", 1, "kick_votes");
    pick_nth(&mut harness, "Back to 0", 1, "each day");
    type_over(&mut harness, "Change", 0, "+2");
    // Read back as it's written
    harness.get_by_label(&format!("ONLY IF any of these: the player has the mark kick_voted_by about the vote's target; or it isn't so that the player's ID is {id}"));
    harness.get_by_label("OTHERWISE mark the player kick_voted about the vote's target for 1 hour");
    harness.get_by_label("AND OTHERWISE add 2 to the counter kick_votes (the player's, back to 0 each day)");
    click(&mut harness, "Save the rule");
    let rule = view_names(|names| {
        use vergil::event_rules::lines;
        let (then, otherwise) = lines::then_and_otherwise(
            "tell_player: You can't call a kick vote on {target} yet ({left} left).\ncancel_vote\notherwise: mark kick_voted player+target 1h\notherwise: count kick_votes player daily +2",
            names,
        )
        .unwrap();
        let mut rule = EventRule::new("Kick vote wars", lines::trigger("vote kick").unwrap(), then);
        rule.only_if = lines::conditions(&format!("any_of\nor marked kick_voted_by player+target\nor not player_id {id}\ncounter kick_votes player daily 3-"), names).unwrap();
        rule.otherwise = otherwise;
        rule
    });
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule } }]);
}

#[test]
fn a_rule_on_the_vote_gate_says_the_gate_is_added_by_hand_and_a_live_settings_restart_switch_is_a_tick_box() {
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Quiet night");
    pick(&mut harness, "Trigger", "a vote call waits at the vote gate");
    pick(&mut harness, "Step 1", "turn the call down at the gate");
    type_into(&mut harness, "Reason", "Not tonight, {player}");
    // Neither server's file is known to have the gate on: the form says the host adds it, by hand
    harness.get_by_label("Huragok couldn't read whether the dedicated.toml of Alpha and Bravo has the vote gate on ([defaults.votes.gate] with enabled = true, timeout_ms = 5000 and default_allow = true, added by hand).");
    // A live setting: its rule's restart switch, on as it starts, a tick box
    assert!(harness.query_by_label("Put the live settings it changed back at the server's next restart").is_none(), "only for a rule that changes a live setting");
    click(&mut harness, "Add a step");
    pick(&mut harness, "Step 2", "weigh a ballot entry (live)");
    harness.get_by_label("At the server's next start or restart, the live settings it changed go back to what they were before it changed them.");
    click(&mut harness, "Put the live settings it changed back at the server's next restart");
    harness.get_by_label("The live settings it changes are kept through a restart on a server that saves its state (restore_state); one that doesn't reads its own file again.");
    harness.get_by_label("A rule that changes what plays, a live setting or a vote, or restarts the server starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list.");
    click(&mut harness, "Save the rule");
    let rule = view_names(|names| {
        use vergil::event_rules::lines;
        let then = lines::steps("deny_vote: Not tonight, {player}\nweight map Guardian 5", names).unwrap();
        let mut rule = EventRule::new("Quiet night", lines::trigger("vote_gate kick").unwrap(), then);
        rule.on = false;
        rule.reset_at_restart = false;
        rule
    });
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule } }]);
}

#[test]
fn a_range_or_a_time_that_doesnt_read_says_why_and_the_rule_cant_be_saved_till_it_does() {
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Hot hands");
    type_into(&mut harness, "Message", "Easy, {player}");
    click(&mut harness, "Add a condition");
    pick(&mut harness, "Condition 1", "the player's kills this game");
    // A range: what's typed stays as typed, and says why it doesn't read
    type_into(&mut harness, "Kills", "x");
    assert_eq!(harness.get_by_label("Kills").accesskit_node().value().as_deref(), Some("10-x"));
    harness.get_by_label("ONLY IF, condition 1: kills is a number or a range (10-, -5, 3-8), not `10-x`");
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled(), "never sent while it doesn't read");
    harness.get_by_label("ONLY IF the player's kills this game are 10 or more");
    type_over(&mut harness, "Kills", 0, "25-");
    assert!(harness.query_by_label_contains("is a number or a range").is_none());
    harness.get_by_label("ONLY IF the player's kills this game are 25 or more");
    assert!(!harness.get_by_label("Save the rule").accesskit_node().is_disabled());
    // A time
    click(&mut harness, "Add a step");
    pick(&mut harness, "Step 2", "kick the player for a while");
    type_into(&mut harness, "Reason", "Cool off, {player}");
    type_into(&mut harness, "For", " soon");
    harness.get_by_label("THEN, step 2: a kick's time is a time such as 30s, 10m, 2h or 1d, not `10m soon`");
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled());
    type_over(&mut harness, "For", 0, "2h");
    harness.get_by_label("AND THEN kick the player and keep them out 2 hours (never staff): “Cool off, {player}”");
    // A rule that kicks starts off, and says why
    harness.get_by_label("A rule that kicks players starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list.");
    assert!(harness.get_by_label("On: it fires").accesskit_node().is_disabled(), "never on as it's made");
    click(&mut harness, "Save the rule");
    let mut made = EventRule::new("Hot hands", Trigger::Join, vec![Step::TellPlayer { text: "Easy, {player}".into() }, Step::KickFor { seconds: 7200, reason: "Cool off, {player}".into() }]);
    made.only_if.push(vergil::event_rules::Condition::Kills { span: vergil::event_rules::Span::at_least(25) });
    made.on = false;
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: made } }]);
}

/// The form's text fields whose hint (what it says while empty: often what empty means) is wider than the field, so
/// it's cut short; each said once.
fn hints_cut(harness: &Harness<'static, Gui>, cut: &mut std::collections::BTreeSet<String>) {
    let style = harness.ctx.global_style();
    let font = style.text_styles[&egui::TextStyle::Body].clone();
    for field in form_widgets(harness).into_iter().filter(|w| w.role == Role::TextInput) {
        let node = harness.query_all(By::new().predicate(|n| n.role() == Role::TextInput)).find(|n| n.rect() == field.rect).unwrap();
        let Some(hint) = node.accesskit_node().placeholder().map(str::to_owned) else { continue };
        let wide = harness.ctx.fonts_mut(|fonts| fonts.layout_no_wrap(hint.clone(), font.clone(), egui::Color32::WHITE).size().x);
        // Inside the field's frame: egui's margin, its buttons' padding on each side
        let room = field.rect.width() - 2.0 * style.spacing.button_padding.x;
        if wide > room + 0.5 {
            cut.insert(format!("“{}”: its hint “{hint}” takes {wide:.0} points, the field has {room:.0}", field.said));
        }
    }
}

/// Every text field of the form emptied, as a host empties one: a field shows its hint (and a screen reader has it)
/// only while it's empty.
fn empty_every_field(harness: &mut Harness<'static, Gui>) {
    loop {
        let Some(full) = form_widgets(harness).into_iter().find(|w| w.role == Role::TextInput && !w.value.is_empty()) else { return };
        harness.query_all(By::new().predicate(|n| n.role() == Role::TextInput)).find(|n| n.rect() == full.rect).unwrap().focus();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.run();
        harness.key_press(egui::Key::Backspace);
        harness.run();
        assert!(form_widgets(harness).iter().all(|w| !(w.rect == full.rect && w.value == full.value)), "“{}” is emptied", full.said);
    }
}

#[test]
fn no_fields_hint_is_cut_short_for_any_kind() {
    // The editors' audit (29 December 2026): five fields were narrower than their hints, cut where they say what an
    // empty one means ("kick (empty: …"). Each field emptied first: its hint shows only then
    let mut harness = full_form(WIDE);
    let mut cut = std::collections::BTreeSet::new();
    empty_every_field(&mut harness);
    hints_cut(&harness, &mut cut);
    for combo in ["Trigger", "Condition 1", "Step 1"] {
        for kind in offered(&mut harness, combo) {
            pick(&mut harness, combo, &kind);
            empty_every_field(&mut harness);
            hints_cut(&harness, &mut cut);
        }
    }
    assert!(cut.is_empty(), "{} hints cut short:\n{}", cut.len(), cut.into_iter().collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_new_rule_is_off_only_while_a_step_makes_it_start_off_and_on_again_once_its_gone() {
    // The editors' audit (29 December 2026): a kick picked for a moment left a new rule off, its box back but unticked
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "Hello");
    let on = |harness: &Harness<'static, Gui>| {
        let node = harness.get_by_label("On: it fires");
        (node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True), node.accesskit_node().is_disabled())
    };
    assert_eq!(on(&harness), (true, false), "a new rule starts on");
    pick(&mut harness, "Step 1", "kick the player (they may come back)");
    assert_eq!(on(&harness), (false, true), "off, and kept off, while it kicks");
    pick(&mut harness, "Step 1", "tell the player, privately");
    assert_eq!(on(&harness), (true, false), "on again once it doesn't");
    type_into(&mut harness, "Message", "Hi {player}");
    click(&mut harness, "Save the rule");
    let made = EventRule::new("Hello", Trigger::Join, vec![Step::TellPlayer { text: "Hi {player}".into() }]);
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: made } }]);
}

#[test]
fn a_rule_opened_in_the_form_keeps_a_number_past_what_the_form_drags_to() {
    // The editors' audit (29 December 2026): a counter trigger takes any number in its line (the terminal's, Discord's),
    // the form's field drags to a billion at most, and egui brought the number into that range just by showing it: a
    // rule opened and saved for its name alone was saved with another number
    use vergil::event_rules::{Counter, CounterOf, Reset, Someone};
    let counter = Counter { name: "kills_ever".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Never };
    let big = EventRule { id: 3, ..EventRule::new("Two billion", Trigger::Counter { counter, value: 2_000_000_000 }, vec![Step::Say { to: Where::Here, text: "{player}!".into(), color: None }]) };
    let mut view = rules_view();
    view.rules.push(RuleShown { rule: big.clone(), read: vec!["WHEN the player's counter kills_ever reaches 2000000000, on every server".into()] });
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply_of(view)], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (3, 2 on)");
    harness.get_all_by_label("Edit").nth(2).unwrap().click();
    harness.run();
    harness.get_by_label("Editing “Two billion”");
    click(&mut harness, "Save the rule");
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Save { rule: big } }]);
}

#[test]
fn the_rules_marks_and_counters_are_listed_and_a_mark_is_lifted_only_with_a_yes() {
    let mut view = rules_view();
    view.marks = vec![
        MarkShown { mark: "kick_voted".into(), player: BRAVO.into(), player_name: "Bravo Player".into(), about: "c".repeat(64), about_name: "Charlie".into(), server: 0, left: Some(720) },
        MarkShown { mark: "regulars".into(), player: "d".repeat(64), player_name: String::new(), about: String::new(), about_name: String::new(), server: 1, left: None },
    ];
    view.marks_kept = 5;
    view.counters = vec![
        CounterShown { counter: "kills_today".into(), player_name: "Bravo Player".into(), server: 0, value: 12 },
        CounterShown { counter: "games_tonight".into(), player_name: String::new(), server: 1, value: 3 },
        CounterShown { counter: "visits_ever".into(), player_name: String::new(), server: 0, value: 4_000 },
    ];
    view.counters_kept = 4;
    let answer = RuleAnswer { ok: true, message: "The mark kick_voted is lifted.".into(), view: Some(view), ..RuleAnswer::default() };
    let reply = (Request::EventRule { edit: RuleEdit::List }, Reply { ok: true, message: answer.message.clone(), event_rules: Some(answer), ..Reply::default() });
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply(), reply]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "Their marks and counters (5 marks, 4 counters)");
    // Each mark: whom it's on and about, by name (or the start of the ID), where, and how long it has left
    harness.get_by_label("on Bravo Player, about Charlie");
    harness.get_by_label("on every server · 12 minutes left");
    harness.get_by_label("on dddddddd");
    harness.get_by_label("made for Alpha · for good");
    harness.get_by_label("and 3 more");
    // Each counter: whose, and its value
    harness.get_by_label("kills_today");
    harness.get_by_label("4000");
    harness.get_by_label("for all");
    harness.get_by_label("and 1 more");
    // Lifted only with a yes, by its key
    click_first(&mut harness, "Lift");
    harness.get_by_label("Lift the mark kick_voted on Bravo Player, about Charlie? The rules read it as gone at once.");
    click(&mut harness, "No");
    assert!(edits(&wire).is_empty(), "nothing before the yes");
    click_first(&mut harness, "Lift");
    click(&mut harness, "Yes");
    harness.get_by_label("The mark kick_voted is lifted.");
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Unmark { mark: "kick_voted".into(), player: BRAVO.into(), about: "c".repeat(64), server: 0 } }]);
}

/// The event rule form as the host sees it, written as pictures to look at (`HURAGOK_SHOTS=<folder>`; by hand: it needs
/// a GPU adapter): 8 conditions (an any_of with a not in it among them), 8 steps and 8 OTHERWISE steps of different
/// kinds, narrow and wide.
#[test]
#[ignore]
fn screenshots_of_the_event_rule_form() {
    let Some(folder) = std::env::var_os("HURAGOK_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for width in [NARROW, WIDE] {
        let mut harness = full_form(width);
        let conditions = offered(&mut harness, "Condition 1");
        let steps = offered(&mut harness, "Step 1");
        pick(&mut harness, "Trigger", "a player earns a medal");
        for (at, kind) in conditions.iter().take(vergil::event_rules::CONDITIONS_MOST).enumerate() {
            pick(&mut harness, &format!("Condition {}", at + 1), kind);
        }
        for (at, kind) in steps.iter().take(vergil::event_rules::STEPS_MOST).enumerate() {
            pick(&mut harness, &format!("Step {}", at + 1), kind);
        }
        // The next round's: an any_of with a not in it, the new conditions and steps
        pick(&mut harness, "Condition 1", "any of several holds (or)");
        pick(&mut harness, "or 1", "someone has a mark");
        pick(&mut harness, "or 2", "not: a condition doesn't hold");
        for (at, kind) in conditions.iter().skip(vergil::event_rules::CONDITIONS_MOST + 3).take(vergil::event_rules::CONDITIONS_MOST - 1).enumerate() {
            pick(&mut harness, &format!("Condition {}", at + 2), kind);
        }
        for (at, kind) in steps.iter().skip(vergil::event_rules::STEPS_MOST + 1).take(vergil::event_rules::STEPS_MOST).enumerate() {
            pick(&mut harness, &format!("Otherwise {}", at + 1), kind);
        }
        harness.get_by_label("A new event rule").hover();
        harness.run();
        let (top, bottom) = (harness.get_by_label("A new event rule").rect().top(), harness.get_by_label("Save the rule").rect().bottom());
        let image = harness.render().unwrap();
        let (y, height) = ((top - 12.0).max(0.0) as u32, (bottom - top + 24.0) as u32);
        let form = image::imageops::crop_imm(&image, 0, y, image.width(), height.min(image.height() - y)).to_image();
        form.save(folder.join(format!("rules-form-{width}.png"))).unwrap();
        // The rules under it, named as long as a name may be, with long server names
        let mut view = rules_view();
        view.servers = long_named_servers();
        for shown in &mut view.rules {
            shown.rule.name = LONGEST_NAME.into();
        }
        let (mut harness, _) = window_of(Page::Moderation, vec![lists_reply(), rules_reply_of(view)], [width, 1000.0]);
        click(&mut harness, "Event rules (2, 1 on)");
        harness.get_by_label("New rule").hover();
        harness.run();
        let (top, bottom) = (harness.get_by_label("New rule").rect().top(), harness.get_by_label("Their last runs (1)").rect().bottom());
        let image = harness.render().unwrap();
        let (y, height) = ((top - 12.0).max(0.0) as u32, (bottom - top + 24.0) as u32);
        let list = image::imageops::crop_imm(&image, 0, y, image.width(), height.min(image.height() - y)).to_image();
        list.save(folder.join(format!("rules-list-{width}.png"))).unwrap();
    }
}

// ---- the editors' audit (29 December 2026): what the form holds at its limits, every kind, every note -----------------

/// A very wide window.
const VERY_WIDE: f32 = 1900.0;

#[test]
fn the_event_rule_form_keeps_its_layout_for_every_kind_in_a_very_wide_window() {
    every_kind_laid_out(VERY_WIDE);
    every_nested_kind_laid_out(VERY_WIDE);
}

#[test]
fn the_form_keeps_its_layout_with_twelve_long_named_servers_a_name_as_long_as_may_be_and_long_messages() {
    let last = long_named_servers().last().unwrap().name.clone();
    let long = "A long message, as long as a message may be, with {player} and {server} in it to fill it up. ".repeat(3);
    let long: String = long.chars().take(vergil::event_rules::words::MESSAGE_MOST).collect();
    let mut found = Found::default();
    for width in [NARROW, WIDE, VERY_WIDE] {
        let mut view = rules_view();
        view.servers = long_named_servers();
        // Taller: every message read back in full too
        let mut harness = full_form_sized([width, 2.0 * FORM_HEIGHT], view);
        type_into(&mut harness, "Rule name", LONGEST_NAME);
        // Every server listed, each its own tick box
        click(&mut harness, "On every server");
        assert_eq!(harness.query_all(By::new().predicate(|n| n.role() == Role::CheckBox)).filter(|n| said(n).starts_with("Big Team Battle")).count(), 12);
        // The servers' drop-downs, each with the last (a drop-down scrolls past its first few)
        pick(&mut harness, "Condition 1", "so many players are on");
        pick_nth(&mut harness, "On", 0, &last);
        pick(&mut harness, "Condition 2", "a server is up, down, full or empty");
        let n = harness.get_all_by_label("Server").count();
        pick_nth(&mut harness, "Server", n - 1, &last);
        pick(&mut harness, "Step 2", "tell the staff, privately");
        pick(&mut harness, "Otherwise 1", "say the next of several, in turn");
        let n = harness.get_all_by_label("On").count();
        pick_nth(&mut harness, "On", n - 1, &last);
        for n in 0..harness.get_all_by_label("Message").count() {
            type_over(&mut harness, "Message", n, &long);
        }
        found.add(&format!("{width} wide"), jumbled(&harness, width));
    }
    assert!(found.said.is_empty(), "{} problems:\n{}", found.said.len(), found.said.join("\n"));
}

/// Every kind the drop-down labelled `combo` offers picked, then another, then it again: the form drawn the same as
/// before the one between (`other` for every kind; `instead` for `other` itself).
fn changed_and_back(harness: &mut Harness<'static, Gui>, combo: &str, (other, instead): (&str, &str), wrong: &mut Vec<String>) {
    for kind in offered(harness, combo) {
        pick(harness, combo, &kind);
        let before = drawn(harness);
        let between = if kind == other { instead } else { other };
        pick(harness, combo, between);
        pick(harness, combo, &kind);
        if drawn(harness) != before {
            wrong.push(format!("{combo}: {kind}, then {between}, then {kind} again"));
        }
    }
}

#[test]
fn every_trigger_and_step_kind_changed_and_changed_back_leaves_nothing_behind() {
    let mut harness = full_form(WIDE);
    let mut wrong = Vec::new();
    // The ones between have many fields of their own
    changed_and_back(&mut harness, "Trigger", ("a counter reaches a number", "a vote ends"), &mut wrong);
    changed_and_back(&mut harness, "Step 1", ("mute the player", "weigh a ballot entry (live)"), &mut wrong);
    changed_and_back(&mut harness, "Otherwise 8", ("change a counter", "mark someone"), &mut wrong);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_condition_kind_changed_and_changed_back_within_a_not_and_an_any_of_leaves_nothing_behind() {
    let mut harness = full_form(WIDE);
    let mut wrong = Vec::new();
    changed_and_back(&mut harness, "Condition 8", ("a counter is in a range", "a team has so many players"), &mut wrong);
    pick(&mut harness, "Condition 8", "so many players are on");
    pick(&mut harness, "Condition 1", "any of several holds (or)");
    pick(&mut harness, "or 2", "not: a condition doesn't hold");
    changed_and_back(&mut harness, "not", ("a counter is in a range", "a team has so many players"), &mut wrong);
    changed_and_back(&mut harness, "or 1", ("a counter is in a range", "a team has so many players"), &mut wrong);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The steps whose rule says its restart switch (each changes a live setting: `design/event-rules-next.md`, tier C).
const LIVE_STEPS: [&str; 5] = ["rename the server (live)", "set the ping limit (live)", "set how many teams (live)", "open or close joins (live)", "weigh a ballot entry (live)"];

/// The steps that make a new rule start off (safety 3): a kick, a mute, and every tier C step.
const STARTS_OFF_STEPS: [&str; 25] = [
    "kick the player (they may come back)",
    "kick the player for a while",
    "mute the player",
    "let the call through the gate",
    "turn the call down at the gate",
    "call a vote",
    "pass the vote",
    "set the next game",
    "queue a game",
    "clear the queue",
    "play a game now",
    "play the rotation's next now",
    "play this game again",
    "end the round",
    "end the game",
    "switch a Forge setting",
    "rename the server (live)",
    "set the ping limit (live)",
    "set how many teams (live)",
    "open or close joins (live)",
    "weigh a ballot entry (live)",
    "save the server's state",
    "save the Forge map",
    "restart once nobody is on",
    "restart after this game",
];

/// What the form says of a rule now: its restart switch, that it starts off, that the vote gate is added by hand.
fn notes(harness: &Harness<'static, Gui>) -> (bool, bool, bool) {
    let switch = harness.query_by_label("Put the live settings it changed back at the server's next restart").is_some();
    let starts_off = harness.query_all(By::new().predicate(|n| n.role() == Role::Label)).any(|n| said(&n).contains(" starts off"));
    let gate = harness.query_all(By::new().predicate(|n| n.role() == Role::Label)).any(|n| said(&n).contains("by hand"));
    (switch, starts_off, gate)
}

#[test]
fn the_restart_switch_the_starts_off_note_and_the_vote_gate_note_show_for_their_rules_alone() {
    let (mut harness, _) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    let mut wrong = Vec::new();
    // Each step in THEN, then in OTHERWISE with THEN's a plain one
    click(&mut harness, "Add an OTHERWISE step");
    for combo in ["Step 1", "Otherwise 1"] {
        for kind in offered(&mut harness, combo) {
            pick(&mut harness, combo, &kind);
            let (switch, starts_off, gate) = notes(&harness);
            let want = (LIVE_STEPS.contains(&kind.as_str()), STARTS_OFF_STEPS.contains(&kind.as_str()), false);
            if (switch, starts_off, gate) != want {
                wrong.push(format!("{combo} {kind}: restart switch {switch}, starts off {starts_off}, gate {gate}; not {want:?}"));
            }
        }
        pick(&mut harness, combo, "tell the player, privately");
    }
    // Each trigger: the gate's note for a rule on the vote gate alone
    for kind in offered(&mut harness, "Trigger") {
        pick(&mut harness, "Trigger", &kind);
        let gate = notes(&harness).2;
        if gate != (kind == "a vote call waits at the vote gate") {
            wrong.push(format!("Trigger {kind}: gate note {gate}"));
        }
    }
    // A rule kept before keeps its on or off: no note that it starts off, whatever it does now
    click(&mut harness, "Close");
    click_first(&mut harness, "Edit");
    pick(&mut harness, "Step 1", "kick the player (they may come back)");
    if notes(&harness).1 || harness.get_by_label("On: it fires").accesskit_node().is_disabled() {
        wrong.push("an edited rule that kicks now says it starts off".to_owned());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_rules_marks_list_says_when_theres_none_and_lifts_the_last_of_many_asking_first() {
    let (mut harness, _) = window_answering(Page::Moderation, vec![lists_reply(), rules_reply()]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "Their marks and counters (0 marks, 0 counters)");
    harness.get_by_label("None now.");
    harness.get_by_label("None yet.");
    assert!(harness.query_by_label_contains(" more").is_none());
    // As many as the view carries (STORE_SHOWN), and more kept
    let mut view = rules_view();
    view.marks = (0..vergil::STORE_SHOWN as i64)
        .map(|n| MarkShown { mark: format!("mark_{n}"), player: format!("{n:064x}"), player_name: format!("Player {n}"), about: String::new(), about_name: String::new(), server: 0, left: Some(60 * (n + 1)) })
        .collect();
    view.marks_kept = vergil::STORE_SHOWN + 50;
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply(), rules_reply_of(view)]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "Their marks and counters (250 marks, 0 counters)");
    harness.get_by_label("and 50 more");
    let last = vergil::STORE_SHOWN - 1;
    // Far down the page: scrolled to, as a host scrolls
    harness.get_all_by_label("Lift").nth(last).unwrap().scroll_to_me();
    harness.run();
    harness.get_all_by_label("Lift").nth(last).unwrap().click();
    harness.run();
    harness.get_by_label("Lift the mark mark_199 on Player 199? The rules read it as gone at once.");
    assert!(edits(&wire).is_empty(), "nothing before the yes");
    harness.get_by_label("Yes").scroll_to_me();
    harness.run();
    click(&mut harness, "Yes");
    assert_eq!(edits(&wire), [Request::EventRule { edit: RuleEdit::Unmark { mark: "mark_199".into(), player: format!("{:064x}", 199), about: String::new(), server: 0 } }]);
}

#[test]
fn the_last_kind_is_picked_with_the_mouse_wheel_and_a_block_far_down_is_reached_in_a_window_of_the_usual_height() {
    // A drop-down shows its first few and scrolls the rest; the form is longer than the window
    let (mut harness, _) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, 960.0]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    for button in ["Add a condition", "Add a step", "Add an OTHERWISE step"] {
        for _ in 0..vergil::event_rules::STEPS_MOST {
            if harness.get_by_label(button).accesskit_node().is_disabled() {
                break;
            }
            harness.get_by_label(button).scroll_to_me();
            harness.run();
            click(&mut harness, button);
        }
    }
    harness.get_by_label("Otherwise 8").scroll_to_me();
    harness.run();
    let last = offered(&mut harness, "Otherwise 8").last().unwrap().clone();
    harness.get_by_label("Otherwise 8").click();
    harness.run();
    let first = harness.get_by_role(Role::ListBox).query_all_by_role(Role::Button).next().unwrap().rect();
    harness.hover_at(first.center());
    harness.run();
    for _ in 0..60 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -3.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
    // The pointer, where the last now is: a click on something scrolled out of sight would miss it
    let at = harness.get_by_role(Role::ListBox).get_by_label(&last).rect().center();
    harness.hover_at(at);
    harness.run();
    harness.drag_at(at);
    harness.run();
    harness.drop_at(at);
    harness.run();
    assert_eq!(harness.get_by_label("Otherwise 8").accesskit_node().value().as_deref(), Some(last.as_str()));
}

#[test]
fn nothing_typed_into_a_field_read_as_a_range_a_time_a_colour_or_a_list_ends_the_window() {
    // A host types anything: what doesn't read is said, and the rule waits
    let typed = ["-", "10-5", "99999999999999999999", "é", "= x", "#ggg", "100000d", " "];
    let mut harness = full_form(WIDE);
    let fields = [
        ("Condition 1", "the player's visits", "Visits"),
        ("Condition 1", "a counter is in a range", "In range"),
        ("Condition 1", "the player is one of these IDs", "IDs"),
        ("Condition 1", "the player's device is", "Devices"),
        ("Step 1", "say to everyone", "Colour"),
        ("Step 1", "kick the player for a while", "For"),
        ("Step 1", "mute the player", "For"),
        ("Step 1", "change a counter", "Change"),
        ("Step 1", "switch a Forge setting", "Value"),
        ("Trigger", "a player says certain words", "Words"),
    ];
    for (combo, kind, label) in fields {
        pick(&mut harness, combo, kind);
        for text in typed {
            type_over(&mut harness, label, 0, text);
        }
    }
    assert!(harness.get_by_label("Save the rule").accesskit_node().is_disabled());
}

/// Each step kind's empty fields filled in as a host would (a message, a reason, a counter's and a mark's name, a
/// server's name, answers).
fn fill_in(harness: &mut Harness<'static, Gui>) {
    for (label, text) in [("Message", "Hi {player}"), ("Reason", "Cool off"), ("Note", "Watch them"), ("Question", "Next one?"), ("Counter", "kills_today"), ("Mark", "regulars"), ("Name", "night"), ("Title", "Tonight on {server}")] {
        for n in 0..harness.query_all_by_label(label).count() {
            if harness.get_all_by_label(label).nth(n).unwrap().accesskit_node().value().unwrap_or_default().is_empty() {
                type_over(harness, label, n, text);
            }
        }
    }
    // A panel's lines and its buttons (labels only), for a panel to show and a change to make
    for (label, text) in [("Messages, one a line", "One\nTwo"), ("Answers, one a line (2-6, no |)", "Slayer\nOddball"), ("Lines, one a line (up to 4)", "Next: {next}"), ("Buttons, one a line (up to 6, labels only)", "Yes\nNo")] {
        if harness.query_by_label(label).is_some() {
            type_into(harness, label, text);
        }
    }
}

#[test]
fn a_rule_with_each_step_kind_is_sent_as_the_form_reads_it_back_and_as_its_lines_read() {
    // THEN's every kind, written in the form and kept: the rule sent is the one the form read back, and its lines (the
    // terminal's, Discord's) read back as that same rule
    let (mut harness, wire) = window_of(Page::Moderation, vec![lists_reply(), rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    let steps = offered(&mut harness, "Step 1");
    click(&mut harness, "Close");
    let mut wrong = Vec::new();
    for kind in &steps {
        click(&mut harness, "New rule");
        type_into(&mut harness, "Rule name", "Each kind");
        // A trigger with what the step needs: a vote to cancel, a call at the gate to answer
        let trigger = match kind.as_str() {
            "cancel the vote" => "a player calls a vote",
            "let the call through the gate" | "turn the call down at the gate" => "a vote call waits at the vote gate",
            _ => "a player joins",
        };
        pick(&mut harness, "Trigger", trigger);
        // A condition about the player, as a rule that kicks, mutes or moves them needs
        click(&mut harness, "Add a condition");
        pick(&mut harness, "Condition 1", "the player's name is");
        type_into(&mut harness, "Name", "John Halo");
        pick(&mut harness, "Step 1", kind);
        fill_in(&mut harness);
        let read: Vec<String> = form_widgets(&harness)
            .into_iter()
            .filter(|w| w.role == Role::Label && ["WHEN ", "ONLY IF ", "THEN "].iter().any(|start| w.said.starts_with(start)) && !["ONLY IF (all of them)", "THEN (in order)"].contains(&w.said.as_str()))
            .map(|w| w.said)
            .collect();
        assert_eq!(read.len(), 3, "{kind}: {read:?}");
        if harness.get_by_label("Save the rule").accesskit_node().is_disabled() {
            let why: Vec<String> = harness.query_all(By::new().predicate(|n| n.role() == Role::Label)).map(|n| said(&n)).filter(|s| s.contains(": ")).collect();
            wrong.push(format!("{kind}: can't be saved: {why:?}"));
            click(&mut harness, "Close");
            continue;
        }
        click(&mut harness, "Save the rule");
        let Some(Request::EventRule { edit: RuleEdit::Save { rule } }) = edits(&wire).pop() else { panic!("{kind}: nothing sent") };
        let said_back = view_names(|names| vergil::event_rules::read::read_back(&rule, names));
        if !read.iter().all(|line| said_back.contains(line)) {
            wrong.push(format!("{kind}: the form read {read:?}, the rule sent reads {said_back:?}"));
        }
        let step = rule.then[0].clone().checked().unwrap();
        let line = view_names(|names| vergil::event_rules::lines::step_line(&step, names));
        let back = view_names(|names| vergil::event_rules::lines::step(&line, names));
        if back.as_ref() != Ok(&step) {
            wrong.push(format!("{kind}: `{line}` reads back as {back:?}, not {step:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} problems:\n{}", wrong.len(), wrong.join("\n"));
}

fn card() -> PlayerCard {
    PlayerCard {
        player_id: BRAVO.into(),
        name: "Bravo Player".into(),
        rank: "moderator".into(),
        rank_by: "Host".into(),
        rank_time: 1_796_000_000,
        notes: vec![NoteRow { id: 3, text: "watch for voice abuse \u{202e}nimda".into(), by: "Alice".into(), time: 1_796_000_000, expires: None }],
        flags: vec![FlagRow { flag: "watch".into(), why: "smurf".into(), by: "Alice".into(), time: 1_796_000_000 }],
        flag_words: vec!["watch".into(), "trusted".into()],
        ip: "203.0.113.47".into(),
        balance_kept: false,
    }
}

#[test]
fn a_players_rank_notes_and_flags_are_edited_from_the_players_page_and_taking_away_asks_first() {
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card()), ..Reply::default() });
    let (mut harness, wire) = window_answering(Page::Players, vec![read]);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    harness.get_by_label("Rank: Moderator (given by Host)");
    // What staff wrote reaches the screen cleaned
    harness.get_by_label("watch for voice abuse ?nimda");
    // Down a rank: asked first
    click(&mut harness, "Change it to");
    click(&mut harness, "Member");
    click(&mut harness, "Set the rank");
    harness.get_by_label("Take Bravo Player's rank down from moderator to member? It changes on every server.");
    click(&mut harness, "Yes");
    type_into(&mut harness, "Note", "plays fair now");
    click(&mut harness, "Keep the note");
    click(&mut harness, "Remove");
    harness.get_by_label("Take note 3 away? It's gone for good.");
    click(&mut harness, "Yes");
    click(&mut harness, "Flag");
    click(&mut harness, "trusted");
    type_into(&mut harness, "Why", "known for years");
    click(&mut harness, "Flag them");
    click(&mut harness, "Take off");
    harness.get_by_label("Take the watch flag off Bravo Player?");
    click(&mut harness, "Yes");
    // The keep list from their card (decided 4 December 2026)
    click(&mut harness, "Never moved by team balance");
    assert_eq!(
        edits(&wire),
        [
            Request::Rank { player: BRAVO.into(), rank: "member".into(), sure: false },
            Request::Note { player: BRAVO.into(), text: "plays fair now".into() },
            Request::NoteRemove { id: 3 },
            Request::Flag { player: BRAVO.into(), flag: "trusted".into(), why: "known for years".into(), clear: false },
            Request::Flag { player: BRAVO.into(), flag: "watch".into(), why: String::new(), clear: true },
            Request::BalanceKeep { player: BRAVO.into(), keep: true },
        ]
    );
    assert!(asked(&wire).contains(&Request::Player { player: BRAVO.into() }), "what's kept on them is read as they're opened");
}

#[test]
fn giving_faculty_or_the_host_asks_an_extra_confirm_and_only_a_yes_sends_it() {
    // D24: the host rank is given here (the host's own machine); faculty, the most powerful anyone else can give, and
    // the host each ask first, saying why
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card()), ..Reply::default() });
    let (mut harness, wire) = window_answering(Page::Players, vec![read]);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    click(&mut harness, "Change it to");
    click(&mut harness, "Faculty");
    click(&mut harness, "Set the rank");
    harness.get_by_label(&format!("Make Bravo Player faculty? F{}. It changes on every server.", &vergil::confirm_why(vergil::Rank::Faculty)[1..]));
    click(&mut harness, "No");
    assert!(edits(&wire).is_empty(), "a no sends nothing");
    click(&mut harness, "Change it to");
    click(&mut harness, "Host");
    click(&mut harness, "Set the rank");
    harness.get_by_label(&format!("Make Bravo Player the host? T{}. It changes on every server.", &vergil::confirm_why(vergil::Rank::Host)[1..]));
    click(&mut harness, "Yes");
    assert_eq!(edits(&wire), [Request::Rank { player: BRAVO.into(), rank: "host".into(), sure: true }]);
}

#[test]
fn a_servers_own_settings_are_changed_from_its_row_and_never_its_files() {
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut shown = snapshot();
    shown.status.rows[0].own = Own { autostart: true, daily_restart: String::new(), priority: String::new(), huragok_daily_restart: "04:00".into(), huragok_priority: "high".into(), ..Own::default() };
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shown) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 900.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    click(&mut harness, "[^_^] Alpha");
    harness.get_by_label("Its settings, kept by Huragok (never in its own files)");
    click(&mut harness, "Starts with Huragok, and is kept up");
    type_into(&mut harness, "Its daily restart", "05:30");
    click(&mut harness, "Keep the time");
    click(&mut harness, "Its priority");
    click(&mut harness, "normal");
    let set = |key: &str, value: &str| Request::ServerSetting { server: "alpha".into(), key: key.into(), value: Some(value.into()) };
    assert_eq!(edits(&wire), [set("autostart", "false"), set("daily_restart", "05:30"), set("priority", "normal")]);
}

#[test]
fn the_discord_page_turns_each_servers_feed_on_in_a_channel_and_picks_where_things_post() {
    let (mut harness, wire) = window_answering(Page::Discord, vec![discord_reply()]);
    harness.run();
    harness.get_by_label("Server feeds (1 of 2 on)");
    click(&mut harness, "Bravo's feed");
    click(&mut harness, "#bravo-feed");
    click(&mut harness, "Turn off");
    harness.get_by_label("Turn Alpha's feed off? Nothing of it is posted in Discord until you pick its channel again.");
    click(&mut harness, "Yes");
    click(&mut harness, "info");
    click(&mut harness, "#bravo-feed");
    click(&mut harness, "Where each message posts (2)");
    click(&mut harness, "alerts-crashed");
    click(&mut harness, "the staff channel");
    assert_eq!(
        edits(&wire),
        [
            Request::DiscordFeed { server: "bravo".into(), channel: "4006".into() },
            Request::DiscordFeed { server: "alpha".into(), channel: String::new() },
            Request::DiscordChannel { key: "info".into(), channel: "4006".into() },
            Request::DiscordKind { kind: "alerts-crashed".into(), channel: "staff".into() },
        ]
    );
}

#[test]
fn with_the_bot_offline_a_channel_is_given_by_its_id() {
    let (request, mut reply) = discord_reply();
    if let Some(view) = reply.discord.as_mut() {
        view.choices.clear();
        view.online = false;
    }
    let (mut harness, wire) = window_answering(Page::Discord, vec![(request, reply)]);
    harness.run();
    harness.get_by_label_contains("The bot isn't online, so its channels can't be listed");
    type_into(&mut harness, "Bravo's feed", "4006");
    harness.get_all_by_label("Use it").nth(1).unwrap().click(); // Bravo's (Alpha's is first)
    harness.run();
    assert_eq!(edits(&wire), [Request::DiscordFeed { server: "bravo".into(), channel: "4006".into() }]);
}

fn settings_reply() -> (Request, Reply) {
    let row = |key: &str, title: &str, kind: &str, value: &str, set: bool| SettingRow {
        key: key.into(),
        title: title.into(),
        meaning: format!("What {title} means."),
        kind: kind.into(),
        choices: if kind == "choice" { vec!["act".into(), "watch".into()] } else { Vec::new() },
        value: value.into(),
        default: if kind == "time" { String::new() } else { value.into() },
        set,
        when: "at once".into(),
    };
    let settings = vec![
        row("stats.relay", "The stats relay", "flag", "true", false),
        row("restarts.daily_restart", "Daily restart", "time", "", false),
        row("watchdog.mode", "The watchdog", "choice", "act", true),
    ];
    (Request::Settings, Reply { ok: true, settings, ..Reply::default() })
}

#[test]
fn huragoks_own_settings_say_what_each_means_and_change_in_place() {
    let (mut harness, wire) = window_answering(Page::Huragok, vec![settings_reply()]);
    harness.run();
    harness.get_by_label("Huragok's settings");
    harness.get_by_label("What The stats relay means.");
    click(&mut harness, "The stats relay");
    type_into(&mut harness, "Daily restart", "04:00");
    click(&mut harness, "Keep");
    click(&mut harness, "Back to default");
    let set = |key: &str, value: Option<&str>| Request::Setting { key: key.into(), value: value.map(str::to_string) };
    assert_eq!(edits(&wire), [set("stats.relay", Some("false")), set("restarts.daily_restart", Some("04:00")), set("watchdog.mode", None)]);
}

/// The editors as the host sees them, written as pictures to look at (`HURAGOK_SHOTS=<folder>`; by hand: it needs a
/// GPU adapter, which a test runner may not have).
#[test]
#[ignore]
fn screenshots_of_the_editors() {
    let Some(folder) = std::env::var_os("HURAGOK_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let shoot = |harness: &mut Harness<'static, Gui>, name: &str| {
        harness.run();
        let image = harness.render().unwrap();
        image.save(folder.join(format!("{name}.png"))).unwrap();
    };
    // Moderation: a rule being written, its ladder shown as it's typed
    let (mut harness, _) = window_sized(Page::Moderation, vec![lists_reply()], 1000.0);
    click(&mut harness, "Word rules (2)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "threats");
    type_into(&mut harness, "Words, one a line", "kys\nkill yourself");
    type_into(&mut harness, "Steps", "mute 1d, mute 7d, kick 1h, ban");
    shoot(&mut harness, "moderation-rule");
    let (mut harness, _) = window_sized(Page::Moderation, vec![lists_reply()], 1000.0);
    click(&mut harness, "Word rules (2)");
    click_first(&mut harness, "Retire");
    shoot(&mut harness, "moderation-retire");
    let (mut harness, _) = window_sized(Page::Moderation, vec![lists_reply()], 1000.0);
    click(&mut harness, "Banned names (1)");
    shoot(&mut harness, "moderation-names");
    // Players: rank, notes, flags
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card()), ..Reply::default() });
    let (mut harness, _) = window_sized(Page::Players, vec![read], 1000.0);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    shoot(&mut harness, "players-rank-notes-flags");
    // Servers: a server's own settings
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut shown = snapshot();
    shown.status.rows[0].own = Own { autostart: true, daily_restart: "05:30".into(), priority: String::new(), huragok_daily_restart: "04:00".into(), huragok_priority: "high".into(), ..Own::default() };
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shown) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 900.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    click(&mut harness, "[^_^] Alpha");
    shoot(&mut harness, "servers-own-settings");
    // Discord: feeds, channels, kinds
    let (mut harness, _) = window_sized(Page::Discord, vec![discord_reply()], 1000.0);
    harness.run();
    click(&mut harness, "Where each message posts (2)");
    shoot(&mut harness, "discord-feeds-channels");
    // Huragok: its own settings
    let (mut harness, _) = window_sized(Page::Huragok, vec![settings_reply()], 1000.0);
    shoot(&mut harness, "huragok-settings");
}

/// Two folders of the screenshots above compared, picture by picture: how many pixels differ, and where. By hand, after
/// a change that should move nothing (or only what it means to): `HURAGOK_SHOTS=<before>` on the old code,
/// `HURAGOK_SHOTS=<after>` on the new, then `HURAGOK_SHOTS_BEFORE=<before> HURAGOK_SHOTS_AFTER=<after> cargo test -p gui
/// --test window screenshots_compared -- --ignored --nocapture`.
#[test]
#[ignore]
fn screenshots_compared() {
    let (Some(before), Some(after)) = (std::env::var_os("HURAGOK_SHOTS_BEFORE"), std::env::var_os("HURAGOK_SHOTS_AFTER")) else { return };
    let (before, after) = (std::path::PathBuf::from(before), std::path::PathBuf::from(after));
    let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(&before).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
    names.sort();
    for path in names {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Ok(other) = image::open(after.join(&name)) else {
            println!("{name}: not in the second folder");
            continue;
        };
        let (one, two) = (image::open(&path).unwrap().to_rgba8(), other.to_rgba8());
        if one.dimensions() != two.dimensions() {
            println!("{name}: {:?} then {:?} pixels", one.dimensions(), two.dimensions());
            continue;
        }
        let differ: Vec<(u32, u32)> = one.enumerate_pixels().filter(|(x, y, p)| *p != two.get_pixel(*x, *y)).map(|(x, y, _)| (x, y)).collect();
        match (differ.iter().map(|d| d.0).min(), differ.iter().map(|d| d.0).max(), differ.iter().map(|d| d.1).min(), differ.iter().map(|d| d.1).max()) {
            (Some(left), Some(right), Some(top), Some(bottom)) => println!("{name}: {} pixels differ, in x {left}-{right}, y {top}-{bottom}", differ.len()),
            _ => println!("{name}: the same"),
        }
    }
}

/// The labels a screen reader meets with no words, where they're drawn, and how many drop-downs were shown with them.
fn empty_labels(harness: &Harness<'static, Gui>, page: &str, found: &mut Vec<String>) -> usize {
    for node in harness.query_all(By::new().predicate(|n| n.role() == Role::Label)).filter(|n| said(n).trim().is_empty()) {
        found.push(format!("{page}: an empty label at x {:.0}, y {:.0}", node.rect().left(), node.rect().top()));
    }
    harness.query_all(By::new().predicate(|n| n.role() == Role::ComboBox)).count()
}

#[test]
fn no_drop_down_on_any_page_sits_in_an_empty_label_a_screen_reader_meets() {
    // The editors' audit (29 December 2026, PROPOSED by the form fix's author): the shared drop-down was made with an
    // empty label of its own, which egui wraps around it, a nameless label for a screen reader. Every page's
    // drop-downs, each kind of place they're in: a row, a wrapping row, a label kept with its field, a grid
    let mut found = Vec::new();
    let mut combos = 0;
    // Servers: a server's own settings (and the log panel's server, egui's own labelled drop-down)
    let (mut harness, _) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    combos += empty_labels(&harness, "Servers", &mut found);
    // Players: a card's rank and flag
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card()), ..Reply::default() });
    let (mut harness, _) = window_sized(Page::Players, vec![read], 1600.0);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    combos += empty_labels(&harness, "Players", &mut found);
    // Moderation: a finding type's rule, each command's rank, the event rules' templates, Try it on, and the form
    let acts = vec![ActRow { kind: "kill_rate".into(), said: "an unusual kill rate".into(), key: "findings.act.kill_rate".into(), rule: None }];
    let moderation = (Request::Moderation, Reply { ok: true, moderation: Some(Moderation { acts, ..lists() }), ..Reply::default() });
    let commands = vec![service::ipc::CommandRow { name: "shuffle".into(), help: "Deal the players onto its teams again".into(), default: "faculty".into(), rank: "admin".into(), ..Default::default() }];
    let commands = (Request::Commands, Reply { ok: true, commands, ..Reply::default() });
    let (mut harness, _) = window_of(Page::Moderation, vec![moderation, commands, rules_reply()], [WIDE, FORM_HEIGHT]);
    click(&mut harness, "Findings (0 to review)");
    click(&mut harness, "Act on findings");
    click(&mut harness, "Who may use each command (1 commands, 0 changed)");
    click(&mut harness, "Event rules (2, 1 on)");
    click(&mut harness, "New rule");
    click(&mut harness, "Add a condition");
    click(&mut harness, "Add a step");
    pick(&mut harness, "Step 2", "tell the staff, privately");
    combos += empty_labels(&harness, "Moderation", &mut found);
    // Discord: a server's feed, the bot's channels, where each message posts (a grid)
    let (mut harness, _) = window_sized(Page::Discord, vec![discord_reply()], 1600.0);
    click(&mut harness, "Where each message posts (2)");
    combos += empty_labels(&harness, "Discord", &mut found);
    // Huragok: a setting picked from its choices
    let (harness, _) = window_sized(Page::Huragok, vec![settings_reply()], 1600.0);
    combos += empty_labels(&harness, "Huragok", &mut found);
    assert!(combos >= 15, "the pages showed their drop-downs ({combos})");
    assert!(found.is_empty(), "{} empty labels:\n{}", found.len(), found.join("\n"));
}

#[test]
fn the_huragok_page_exports_the_parts_picked_and_each_secret_only_ticked_with_its_warning() {
    use service::transfer::{Part, Secret};
    let exported = Reply { ok: true, message: "Exported to D:/backups/huragok-export.db.zst (1.2 MB).".into(), ..Reply::default() };
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(Request::Export { parts: Vec::new(), secrets: Vec::new(), to: String::new() }, exported)], 3000.0);
    harness.run();
    // Every part ticked to begin with, no secret: one part taken off, the token ticked, its warning shown
    let stats = format!("S{}", &Part::Stats.said()[1..]);
    click(&mut harness, &stats);
    let token = format!("T{}", &Secret::Token.said()[1..]);
    assert!(harness.query_by_label(&format!("! W{}.", &Secret::Token.warning()[1..])).is_none(), "no warning before it's ticked");
    click(&mut harness, &token);
    harness.get_by_label(&format!("! W{}.", &Secret::Token.warning()[1..]));
    type_into(&mut harness, "Save it in", "D:/backups");
    click(&mut harness, "Write the export");
    harness.get_by_label("Exported to D:/backups/huragok-export.db.zst (1.2 MB).");
    let words = |parts: &[Part]| parts.iter().map(|p| p.word().to_owned()).collect::<Vec<_>>();
    assert_eq!(
        edits(&wire),
        [Request::Export {
            parts: words(&[Part::Players, Part::Moderation, Part::Ranks, Part::Discord, Part::Settings]),
            secrets: vec!["token".into()],
            to: "D:/backups".into()
        }]
    );
}

#[test]
fn an_import_is_looked_at_first_and_one_that_gives_faculty_asks_the_extra_confirm() {
    let preview = service::transfer::Imported {
        about: service::transfer::About { version: "0.8.0".into(), ..Default::default() },
        counts: vec![service::transfer::Count { table: "cases on the ledger".into(), added: 3, ..Default::default() }],
        gives: vec!["Alice aaaaaaaa faculty (was no rank)".into()],
        ..Default::default()
    };
    let looked = Reply { ok: true, imported: Some(preview), ..Reply::default() };
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(Request::Import { file: String::new(), check: true, sure: false, parts: Vec::new(), discord_anyway: false }, looked)], 3000.0);
    harness.run();
    type_into(&mut harness, "Export file", "D:/huragok-export.db.zst");
    click(&mut harness, "Look first");
    harness.get_by_label("cases on the ledger: 3 added");
    harness.get_by_label("Gives Alice aaaaaaaa faculty (was no rank)");
    click(&mut harness, "Import it");
    let why = vergil::confirm_why(vergil::Rank::Faculty);
    harness.get_by_label(&format!("This import gives Alice aaaaaaaa faculty (was no rank). F{}. Import it?", &why[1..]));
    click(&mut harness, "Yes, import it");
    let file = "D:/huragok-export.db.zst".to_owned();
    let import = |check: bool, sure: bool| Request::Import { file: file.clone(), check, sure, parts: Vec::new(), discord_anyway: false };
    assert_eq!(edits(&wire), [import(true, false), import(false, true)]);
}

#[test]
fn discords_part_into_a_huragok_with_tickets_is_left_out_or_brought_in_only_once_confirmed_twice() {
    // D26: Discord's records come only into a fresh Huragok
    let preview = service::transfer::Imported {
        about: service::transfer::About { version: "0.8.0".into(), parts: vec![service::transfer::Part::Players, service::transfer::Part::Discord], ..Default::default() },
        discord_refused: Some("Discord's part (its setup and records) comes only into a fresh Huragok, and this one has 3 Discord tickets of its own".into()),
        notes: vec!["It would be refused: Discord's part comes only into a fresh Huragok.".into()],
        ..Default::default()
    };
    let looked = Reply { ok: true, imported: Some(preview), ..Reply::default() };
    let file = "D:/huragok-export.db.zst".to_owned();
    let request = |check: bool, parts: &[&str], anyway: bool| Request::Import { file: file.clone(), check, sure: false, parts: parts.iter().map(|p| p.to_string()).collect(), discord_anyway: anyway };
    // The rest, without it: looked at again with only the other parts
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(request(true, &[], false), looked.clone())], 3000.0);
    type_into(&mut harness, "Export file", &file);
    click(&mut harness, "Look first");
    assert!(harness.query_by_label("Import it").is_none(), "nothing to import until it's left out or confirmed twice");
    click(&mut harness, "Import the rest, without Discord's part");
    assert_eq!(edits(&wire), [request(true, &[], false), request(true, &["players"], false)]);
    // Anyway: asked once, then again in plain words, and only then the import
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(request(true, &[], false), looked)], 3000.0);
    type_into(&mut harness, "Export file", &file);
    click(&mut harness, "Look first");
    click(&mut harness, "Bring Discord's part in anyway…");
    click(&mut harness, "Yes");
    assert!(harness.query_by_label("Import it").is_none(), "one yes isn't enough");
    click(&mut harness, "Yes, bring Discord's part in");
    click(&mut harness, "Import it");
    assert_eq!(edits(&wire), [request(true, &[], false), request(false, &[], true)]);
}

#[test]
fn clean_up_lists_what_huragok_made_with_its_size_and_removes_only_whats_picked_asked_first() {
    let items = vec![
        service::cleanup::Item { key: "old-program".into(), what: "the previous version of Huragok, kept to go back to".into(), path: "C:/Huragok/huragok.exe.old".into(), bytes: 25_000_000, ..Default::default() },
        service::cleanup::Item { key: "console:3".into(), what: "Alpha's console log from its last run (its output is in the database)".into(), path: "C:/data/consoles/server-3.log".into(), bytes: 4_000, ..Default::default() },
    ];
    let looked = Reply { ok: true, message: "2 to clean up (25.0 MB).".into(), cleanup: items, ..Reply::default() };
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(Request::Cleanup { remove: Vec::new(), sure: false }, looked)], 3000.0);
    harness.run();
    click(&mut harness, "Look for what to clean up");
    harness.get_by_label("C:/Huragok/huragok.exe.old");
    click(&mut harness, "Alpha's console log from its last run (its output is in the database) · 4.0 KB");
    click(&mut harness, "Remove what's picked");
    harness.get_by_label("Remove 1 thing (4.0 KB)? It's gone for good.");
    click(&mut harness, "Yes, remove them");
    assert_eq!(edits(&wire), [Request::Cleanup { remove: Vec::new(), sure: false }, Request::Cleanup { remove: vec!["console:3".into()], sure: true }]);
}

/// Clean up says what it holds and until when, never a bare "Nothing to clean up" while the Python Huragok's records
/// wait for its servers; and an archive's question says it's only moved, never "gone for good" (the switch's rehearsal,
/// 2026-12-23).
#[test]
fn clean_up_says_what_it_holds_and_an_archive_is_only_moved() {
    let held = "the rest of the Python Huragok's files in its folder (records, logs), kept while the servers it started still run and write their console there (Alpha): offered for its archive (D:/Huragok/python-archive-2027-01-15) once each has started again";
    let looked = Reply { ok: true, message: "Nothing to clean up yet.".into(), held: vec![held.into()], ..Reply::default() };
    let (mut harness, _) = window_sized(Page::Huragok, vec![(Request::Cleanup { remove: Vec::new(), sure: false }, looked)], 3000.0);
    harness.run();
    click(&mut harness, "Look for what to clean up");
    harness.get_by_label("Nothing to clean up yet.");
    harness.get_by_label(&format!("Held for now: {held}."));
    assert!(harness.query_by_label("Nothing to clean up.").is_none());
    // Offered, the archive asks in its own words
    let rest = service::cleanup::Item {
        key: service::cleanup::ARCHIVE_REST.into(),
        what: "the rest of the Python Huragok's files in its folder (records, logs)".into(),
        path: "D:/Huragok".into(),
        bytes: 2_000,
        archived: true,
        ..Default::default()
    };
    let looked = Reply { ok: true, message: "1 to clean up (2.0 KB).".into(), cleanup: vec![rest], ..Reply::default() };
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(Request::Cleanup { remove: Vec::new(), sure: false }, looked)], 3000.0);
    harness.run();
    click(&mut harness, "Look for what to clean up");
    click(&mut harness, "The rest of the Python Huragok's files in its folder (records, logs) · 2.0 KB");
    click(&mut harness, "Remove what's picked");
    harness.get_by_label("Clean up 1 thing (2.0 KB)? Nothing is deleted: it's only moved into an archive folder.");
    click(&mut harness, "Yes, clean them up");
    assert_eq!(edits(&wire).last(), Some(&Request::Cleanup { remove: vec![service::cleanup::ARCHIVE_REST.into()], sure: true }));
}

#[test]
fn the_huragok_page_says_a_new_version_is_out_and_install_asks_the_service() {
    // D25: said, with what changed; one click installs it, the servers keeping running
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut shown = snapshot();
    shown.status.update = service::ipc::UpdateView {
        current: "0.8.0".into(),
        text: "Huragok 0.8.1 is out".into(),
        version: "0.8.1".into(),
        page: "https://github.com/x/y/releases/tag/v0.8.1".into(),
        can_install: true,
        looking: true,
        ..Default::default()
    };
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shown) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Huragok, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 3000.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    harness.get_by_label("Huragok 0.8.1 is out");
    harness.get_by_label("What's new");
    click(&mut harness, "Install Huragok 0.8.1");
    click(&mut harness, "Look now");
    assert_eq!(edits(&wire), [Request::Update { install: true }, Request::Update { install: false }]);
}

#[test]
fn a_servers_restarts_for_updates_are_its_own_or_huragoks() {
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut shown = snapshot();
    shown.status.rows[0].own = Own { autostart: true, huragok_reclaimer_update: "after_game".into(), huragok_mod_update: "after_game".into(), ..Own::default() };
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shown) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 1200.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    click(&mut harness, "[^_^] Alpha");
    click(&mut harness, "Its restart for a mod update");
    click(&mut harness, "when empty");
    let set = Request::ServerSetting { server: "alpha".into(), key: "mod_update".into(), value: Some("when_empty".into()) };
    assert_eq!(edits(&wire), [set]);
}

#[test]
fn a_servers_team_balance_is_switched_on_its_own_balance_said_and_balance_once_wants_two_players() {
    // E7 (D44, P19, C2): off until turned on; a server whose own round_balance evens its teams says so beside the switch
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut shown = snapshot();
    let note = "Its dedicated.toml's round_balance evens its teams during a round: Huragok's balance stays out of this server.";
    shown.status.rows[0].own = Own { autostart: true, balance_note: note.into(), ..Own::default() };
    shown.status.rows[0].players = Some(4);
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shown) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 1400.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    click(&mut harness, "[^_^] Alpha");
    harness.get_by_label(note);
    click(&mut harness, "Team balance: Vergil evens its teams");
    let set = Request::ServerSetting { server: "alpha".into(), key: "team_balance".into(), value: Some("true".into()) };
    assert_eq!(edits(&wire), [set]);
    click(&mut harness, "Balance teams once");
    assert!(asked(&wire).contains(&Request::Balance { server: "alpha".into(), by: String::new() }), "{:?}", asked(&wire));
    // With one player on (the default snapshot), there's nothing to balance
    let (mut harness, _) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    assert!(harness.get_by_label("Balance teams once").accesskit_node().is_disabled());
}

#[test]
fn who_may_use_each_command_team_moves_and_shuffles_go_through_the_local_connection() {
    // D45: each command its own rank, the host's to change here; D32: team moves and the shuffle from the window
    let commands = vec![
        service::ipc::CommandRow { name: "shuffle".into(), help: "Deal the players onto its teams again".into(), default: "faculty".into(), rank: "admin".into(), changed: true, ..Default::default() },
        service::ipc::CommandRow { name: "balance".into(), help: "Even the teams once".into(), default: "faculty".into(), rank: "faculty".into(), later: Some("team balance (E7)".into()), ..Default::default() },
    ];
    let listed = (Request::Commands, Reply { ok: true, commands, ..Reply::default() });
    let set = (Request::CommandRank { command: String::new(), rank: String::new() }, Reply::yes("!shuffle is for faculty and up now (was for admins and up)."));
    let (mut harness, wire) = window_answering(Page::Moderation, vec![lists_reply(), listed, set]);
    click(&mut harness, "Who may use each command (2 commands, 1 changed)");
    harness.get_by_label("!shuffle");
    harness.get_by_label("built with team balance (E7): Even the teams once");
    click(&mut harness, "Back to faculty");
    harness.get_by_label("!shuffle is for faculty and up now (was for admins and up).");
    assert_eq!(edits(&wire), [Request::CommandRank { command: "shuffle".into(), rank: "default".into() }]);
    // A server's shuffle wants two players on (Alpha has one); a player's team, wherever they're on
    let (mut harness, _) = window(Page::Servers);
    click(&mut harness, "[^_^] Alpha");
    assert!(harness.get_by_label("Shuffle teams").accesskit_node().is_disabled(), "the server refuses one with fewer than two");
    let (mut harness, wire) = window(Page::Players);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    click(&mut harness, "Blue");
    assert!(asked(&wire).contains(&Request::Team { player: BRAVO.into(), team: "blue".into(), by: String::new() }), "{:?}", asked(&wire));
}

#[test]
fn a_picture_bigger_than_a_texture_may_be_is_drawn_smaller_and_never_ends_the_window() {
    use base64::Engine;
    // 2100 pixels wide: past this harness's 2048 (egui's own); a real window's card takes 8192 at most, and a texture past
    // it is an error that ends the window, at every open (the audit of 7 December 2026, G1)
    let picture = image::RgbaImage::new(2100, 2);
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let sha = "ab".repeat(32);
    let mut shot = snapshot();
    shot.art = vec![service::art::ArtRow { slot: "face.happy".into(), kind: "image".into(), name: "wide.png".into(), media: "image/png".into(), size: png.len() as i64, sha256: sha.clone(), source: "own".into(), added: 0 }];
    let file = service::art::ArtFile { slot: "face.happy".into(), media: "image/png".into(), sha256: sha, data: base64::engine::general_purpose::STANDARD.encode(&png) };
    let wire = Rc::new(RefCell::new(Wire { replies: vec![(Request::ArtGet { slot: "face.happy".into() }, Reply { ok: true, art_file: Some(file), ..Reply::default() })], ..Wire::default() }));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shot) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
        for _ in 0..5 {
            harness.step();
        }
        let ctx = harness.ctx.clone();
        gui::art::host_image(&ctx, "face.happy").map(|texture| texture.resolution())
    }));
    let size = ran.expect("the window ended on the host's own picture (2100 px wide)");
    assert_eq!(size, Some([2048, 2]), "drawn as big as a texture may be here, its shape kept");
    assert_eq!(gui::art::fit(image::RgbaImage::new(300, 9000), 2048).resolution(), [68, 2048]);
    assert_eq!(gui::art::fit(image::RgbaImage::new(1200, 660), 2048).resolution(), [1200, 660], "one that fits is as it is");
}

#[test]
fn clearing_strikes_and_every_lift_on_a_players_card_ask_first_beside_it() {
    // Decided 22 December 2026 (the audit of 7 December 2026, G3): Clear strikes sits beside Strikes and
    // clears every list's strikes and lifts what Vergil gave, on every server; it went at one click
    let (mut harness, wire) = window(Page::Players);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    let lifts = |wire: &Rc<RefCell<Wire>>| {
        asked(wire).into_iter().filter(|r| matches!(r, Request::Strikes { clear: true, .. } | Request::Vpn { allow: false, .. }) || matches!(r, Request::Moderate { what, .. } if ["unmute", "pardon", "unban"].contains(&what.as_str()))).count()
    };
    click(&mut harness, "Clear strikes");
    harness.get_by_label_contains("strikes on every word rule? Their ladder starts again from its first step");
    assert_eq!(lifts(&wire), 0, "nothing before the yes");
    click(&mut harness, "No");
    for (button, question) in [
        ("Unmute", "Their mute is lifted on every server."),
        ("Pardon", "Their kick is lifted on every server, so they may join again."),
        ("Unban", "Their ban is lifted on every server."),
        ("Revoke VPN", "way through the VPN block back?"),
    ] {
        click(&mut harness, button);
        harness.get_by_label_contains(question);
        click(&mut harness, "No");
    }
    assert_eq!(lifts(&wire), 0, "No sends nothing");
    click(&mut harness, "Clear strikes");
    click(&mut harness, "Yes");
    assert_eq!(asked(&wire).into_iter().filter(|r| matches!(r, Request::Strikes { clear: true, .. })).count(), 1);
    // What doesn't lift goes at once, as before
    click(&mut harness, "Warn");
    assert!(asked(&wire).iter().any(|r| matches!(r, Request::Moderate { what, .. } if what == "warn")));
}

#[test]
fn a_card_the_service_refuses_is_asked_for_again_a_few_seconds_later_never_every_frame() {
    // The audit of 7 December 2026, G5: a refusal (someone whose join isn't written yet, a 0.10 join with no name read
    // yet) cleared the card's pending mark, the next frame asked again, its answer woke the window: 30 asks in 30 frames
    let refused = (Request::Player { player: String::new() }, Reply::no("Huragok has never seen that player."));
    let (mut harness, wire) = window_answering(Page::Players, vec![refused]);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    harness.get_by_label("Huragok has never seen that player.");
    let cards = |wire: &Rc<RefCell<Wire>>| wire.borrow().asked.iter().filter(|r| matches!(r, Request::Player { .. })).count();
    let before = cards(&wire);
    // 30 frames, a quarter of a second each here: 7.5 s, so asked once more (after 5 s), never at every frame
    for _ in 0..30 {
        harness.step();
    }
    assert_eq!(cards(&wire) - before, 1, "asked again once in 7.5 s");
}

#[test]
fn an_import_an_export_or_a_clean_up_clicked_twice_while_it_runs_is_sent_once() {
    // The audit of 7 December 2026, G6: nothing marked a request on its way, so a second click on Import it imported
    // again, and its refusal ("imported here already") replaced "Imported."; Write the export wrote two files
    let preview = service::transfer::Imported {
        about: service::transfer::About { id: "e1".into(), version: "0.8.0".into(), ..Default::default() },
        counts: vec![service::transfer::Count { table: "cases on the ledger".into(), added: 3, ..Default::default() }],
        ..Default::default()
    };
    let looked = Reply { ok: true, imported: Some(preview.clone()), ..Reply::default() };
    let (mut harness, wire) = window_sized(Page::Huragok, vec![(Request::Import { file: String::new(), check: true, sure: false, parts: Vec::new(), discord_anyway: false }, looked)], 3000.0);
    type_into(&mut harness, "Export file", "D:/huragok-export.db.zst");
    click(&mut harness, "Look first");
    // A big import: its answer takes a while
    wire.borrow_mut().replies.clear();
    click(&mut harness, "Import it");
    harness.get_by_label("importing…");
    assert!(harness.get_by_label("Import it").accesskit_node().is_disabled(), "it waits for the answer");
    assert!(harness.get_by_label("Look first").accesskit_node().is_disabled());
    click(&mut harness, "Import it");
    let imports: Vec<usize> = wire.borrow().asked.iter().enumerate().filter(|(_, r)| matches!(r, Request::Import { check: false, .. })).map(|(at, _)| at).collect();
    assert_eq!(imports.len(), 1, "sent once");
    // Its answer comes: "Imported.", and the buttons are back
    let applied = service::transfer::Imported { applied: true, ..preview };
    let ticket = imports[0] as u64 + 1;
    wire.borrow_mut().incoming.push(Incoming::Reply { ticket, reply: Ok(Box::new(Reply { ok: true, imported: Some(applied), ..Reply::default() })) });
    harness.run();
    harness.get_by_label("Imported.");
    assert!(harness.query_by_label("importing…").is_none());
    assert!(!harness.get_by_label("Look first").accesskit_node().is_disabled());
    // Write the export, twice while it's written: one file
    click(&mut harness, "Write the export");
    harness.get_by_label("writing…");
    click(&mut harness, "Write the export");
    assert_eq!(wire.borrow().asked.iter().filter(|r| matches!(r, Request::Export { .. })).count(), 1);
    // Clean up's look, twice: once
    click(&mut harness, "Look for what to clean up");
    click(&mut harness, "Look for what to clean up");
    assert_eq!(wire.borrow().asked.iter().filter(|r| matches!(r, Request::Cleanup { .. })).count(), 1);
}

#[test]
fn what_is_typed_stays_until_its_own_edit_is_done() {
    // The audit of 7 December 2026, G7: another word rule's Down closed the rule being written (its name and words
    // gone); a note was emptied before the service said whether it kept it
    let lists = Moderation {
        rules: vec![
            RuleRow { id: 1, name: "slurs".into(), words: vec!["badword".into()], steps_text: "mute 1d".into(), ..RuleRow::default() },
            RuleRow { id: 2, name: "spam".into(), words: vec!["buy now".into()], report_only: true, steps_text: "report".into(), ..RuleRow::default() },
        ],
        ..Moderation::default()
    };
    let replies = vec![
        (Request::Moderation, Reply { ok: true, moderation: Some(lists), ..Reply::default() }),
        (Request::RuleMove { rule: String::new(), up: false }, Reply::yes("The slurs rule is one place down.")),
        (Request::NameBan { name: String::new(), note: String::new() }, Reply::no("That name is banned already.")),
    ];
    let (mut harness, wire) = window_sized(Page::Moderation, replies, 1400.0);
    click(&mut harness, "Word rules (2)");
    click(&mut harness, "New rule");
    type_into(&mut harness, "Rule name", "threats");
    type_into(&mut harness, "Words, one a line", "kys\nkill yourself");
    harness.get_all_by_label("Down").next().unwrap().click();
    harness.run();
    assert!(edits(&wire).iter().any(|r| matches!(r, Request::RuleMove { .. })), "{:?}", edits(&wire));
    harness.get_by_label("A new word rule");
    let typed = |harness: &Harness<'static, Gui>, label: &str| harness.get_by_label(label).accesskit_node().value().map(|v| v.to_string()).unwrap_or_default();
    assert_eq!(typed(&harness, "Rule name"), "threats", "what was typed is still there");
    assert_eq!(typed(&harness, "Words, one a line"), "kys\nkill yourself");
    // Its own Save, done, closes it
    wire.borrow_mut().replies.push((Request::RuleSave { id: None, name: String::new(), words: Vec::new(), steps: String::new(), match_names: false }, Reply::yes("The threats rule is saved.")));
    type_into(&mut harness, "Steps", "report");
    click(&mut harness, "Save the rule");
    assert!(harness.query_by_label("A new word rule").is_none(), "saved: the form closes");
    // A banned name refused stays typed, to put right
    click(&mut harness, "Banned names (0)");
    type_into(&mut harness, "Name to ban", "xXSlayerXx");
    click(&mut harness, "Ban the name");
    harness.get_by_label("That name is banned already.");
    assert_eq!(typed(&harness, "Name to ban"), "xXSlayerXx", "the name typed is kept, to put right");
}

#[test]
fn a_long_reason_or_note_leaves_its_rows_button_inside_the_window() {
    // The audit of 7 December 2026, G10: a ban from Discord with a long reason drew Lift the ban at x 1557..1641 in a
    // 1180-wide window, where it couldn't be seen or clicked
    let reason = "griefing the objective, spawn killing, team killing, slurs in chat, and evading an earlier ban on another account; see the Discord ticket for the clips and the screenshots, and the notes on the player's card, before lifting this one";
    let ban = InForce { kind: "ban".into(), id: 7, player_id: "c".repeat(64), name: "Charlie".into(), by: "Host".into(), reason: reason.into(), lift: "unban".into(), target: "c".repeat(64), ..InForce::default() };
    let name = NameRow { id: 5, name: "Badname".into(), by: "Host".into(), note: reason.into() };
    let lists = Moderation { in_force: vec![ban], names: vec![name], ..Moderation::default() };
    let (mut harness, _wire) = window_sized(Page::Moderation, vec![(Request::Moderation, Reply { ok: true, moderation: Some(lists), ..Reply::default() })], 1400.0);
    let lift = harness.get_by_label("Lift the ban").rect();
    assert!(lift.max.x <= 1180.0, "Lift the ban at x {}..{}, past the window's right edge (1180)", lift.min.x, lift.max.x);
    click(&mut harness, "Banned names (1)");
    let lift = harness.get_by_label("Lift").rect();
    assert!(lift.max.x <= 1180.0, "Lift at x {}..{}", lift.min.x, lift.max.x);
}

#[test]
fn a_cards_reason_time_and_mute_and_a_servers_reason_start_afresh_as_another_opens() {
    // Decided 22 December 2026 (the audit of 7 December 2026's design question 1): Shadow ticked for one
    // player made the next one's Mute a shadow mute, and a 7d left from a kick made the next one's Ban a 7-day kick
    let seen = Seen { player_id: "d".repeat(64), name: "Delta".into(), last_seen: 1_796_000_000, visits: 3, rank: "player".into(), ..Seen::default() };
    let found = (Request::Find { text: String::new() }, Reply { ok: true, seen: vec![seen], ..Reply::default() });
    let (mut harness, wire) = window_answering(Page::Players, vec![found]);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    type_into(&mut harness, "Reason", "spawn killing");
    type_into(&mut harness, "Time", "7d");
    click(&mut harness, "voice");
    click(&mut harness, "Shadow");
    type_into(&mut harness, "Find a player", "del");
    for _ in 0..4 {
        harness.step();
    }
    harness.run();
    click(&mut harness, "Delta dddddddd");
    let typed = |harness: &Harness<'static, Gui>, label: &str| harness.get_by_label(label).accesskit_node().value().map(|v| v.to_string()).unwrap_or_default();
    assert_eq!(typed(&harness, "Reason"), "");
    assert_eq!(typed(&harness, "Time"), "");
    click(&mut harness, "Mute");
    let mute = asked(&wire).into_iter().rev().find(|r| matches!(r, Request::Moderate { .. })).unwrap();
    assert_eq!(mute, Request::Moderate { what: "mute".into(), player: "d".repeat(64), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false });

    // The Servers page's Reason: Alpha's, then Bravo opened (tall enough for both rows with Alpha's open)
    let (mut harness, _wire) = window_sized(Page::Servers, Vec::new(), 3000.0);
    click(&mut harness, "[^_^] Alpha");
    type_into(&mut harness, "Reason", "an update");
    click(&mut harness, "[^_^] Bravo");
    harness.run();
    assert!(!harness.get_by_label("Start").accesskit_node().is_disabled(), "Bravo's open (stopped: Start is there)");
    assert_eq!(typed(&harness, "Reason"), "", "Alpha's reason never carries to Bravo");
}

#[test]
fn a_server_called_all_is_named_by_its_place_so_its_row_acts_on_it_alone() {
    // The audit of 7 December 2026, G9: the row sent its slug, `all`, which the service reads as every server: Stop now
    // on an empty server called All stopped Alpha too, its 9 players cut off with no countdown
    let mut shot = snapshot();
    shot.status.rows = vec![row(1, "Alpha", "running", Some(9)), row(2, "All", "running", Some(0))];
    let wire = Rc::new(RefCell::new(Wire::default()));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(shot) })];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    click(&mut harness, "[^_^] All");
    click(&mut harness, "Stop now"); // nobody on All: no question
    type_into(&mut harness, "Say on All", "hello");
    click(&mut harness, "Send to All");
    let sent: Vec<String> = asked(&wire)
        .into_iter()
        .filter_map(|r| match r {
            Request::Server { action: Action::Stop, server, .. } | Request::Say { server, .. } => Some(server),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["#2", "#2"]);
    let entries = [("Alpha", "alpha", std::path::Path::new("C:/servers/Alpha")), ("All", "all", std::path::Path::new("C:/servers/All"))];
    assert_eq!(service::fleet::find(&entries, &sent[0]), vec![1], "All alone");
    assert_eq!(service::fleet::find(&entries, "alpha"), vec![0], "every other server by its slug, as before");
}

#[test]
fn a_huragok_put_back_on_its_copy_of_the_database_has_its_events_shown_and_its_crash_alerted() {
    // The audit of 7 December 2026, G11: an update that raised the schema didn't come up and was put back with the copy
    // kept before it, whose new events start again from below the window's newest: they were dropped (log panel silent,
    // a crash raising no alert) until their ids passed it
    use gui::alerts::{Happening, Watch};
    use gui::model::Model;
    let wall = jiff::Timestamp::now().as_second();
    let line = |id: i64, kind: &str| EventLine { id, time: wall - 5, part: "SUPT".into(), level: "info".into(), server: Some(1), server_name: "Alpha".into(), kind: kind.into(), text: format!("line {id}") };
    let shot = |pid: u32| {
        let mut shot = snapshot();
        shot.status.pid = pid;
        Update::Snapshot { snapshot: Box::new(shot) }
    };
    let theme = gui::theme::CURRENT;
    let mut model = Model::default();
    let mut watch = Watch::default();
    model.take_all(vec![Incoming::State(Connection::Up), Incoming::Update(shot(4242))]);
    model.take(Update::Events { events: (1..=500).map(|id| line(id, "log")).collect() });
    watch.take(theme, &model, wall);
    // The same Huragok: a line in a watch's first batch and again in the next tick's is taken once
    model.take(Update::Events { events: vec![line(499, "log"), line(500, "log"), line(501, "log")] });
    assert_eq!(model.events.iter().filter(|e| e.id >= 499).count(), 3);
    // Put back: another process, writing on from 302
    model.take_all(vec![Incoming::State(Connection::Lost("Huragok closed the connection".into()))]);
    watch.take(theme, &model, wall);
    model.take_all(vec![Incoming::State(Connection::Up), Incoming::Update(shot(4343))]);
    model.take(Update::Events { events: (302..=309).map(|id| line(id, "log")).collect() });
    assert_eq!(model.events.back().map(|e| e.text.as_str()), Some("line 309"), "its events reach the log panel");
    assert!(watch.take(theme, &model, wall).is_empty(), "back: what's there as it comes back is history, as ever");
    model.take(Update::Events { events: vec![line(310, gui::alerts::CRASH)] });
    let raised = watch.take(theme, &model, wall);
    assert!(matches!(raised.as_slice(), [Happening::Crash { server: 1, .. }]), "a crash after the put-back is alerted: {raised:?}");
}

#[test]
fn a_window_older_than_the_huragok_running_says_so_never_empty_pages() {
    // Decided 22 December 2026: after an update the window left open read nothing of the new Huragok's
    // snapshot and showed "Up" with empty pages; now the feed's reader says it's older (`Unanswered::Older`, tested in
    // the service's ipc) and the window says so, with no Start Huragok (it's running)
    let wire = Rc::new(RefCell::new(Wire::default()));
    wire.borrow_mut().incoming = vec![Incoming::State(Connection::Older)];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), Page::Servers, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, 960.0]).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    harness.get_by_label(gui::OLDER);
    assert!(harness.query_by_label("Start Huragok").is_none());
    assert_eq!(wire.borrow().started, 0, "never started: it's running");
}
