//! The look in the window (L1, picked 2026-12-02), driven as a host drives it: the face's reactions
//! (priority, the lockout, the hold), the alert level from unseen counts, compact rows past twelve servers, names
//! shortened by a shared community tag, the palette's and the go-to list's keys, and players' IPs hidden until shown
//! for the window's life. Its connection is a stand-in that hands in what the service would send.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use eframe::egui::{Key, Modifiers};
use gui::Gui;
use gui::link::{Connection, Incoming, Link};
use lore::Page;
use service::feed::{EventLine, InForce, PlayerCard, Snapshot, Update};
use service::ipc::{PlayerRow, Reply, Request, Row, Status};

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

const BRAVO: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn row(id: i64, name: &str, phase: &str, players: Option<u32>) -> Row {
    let running = phase == "running";
    Row {
        id,
        name: name.into(),
        slug: name.to_lowercase().replace(' ', "-"),
        phase: phase.into(),
        status: if running { "RUNNING  up 1h 2m".into() } else { "stopped".into() },
        players,
        console: "connected".into(),
        face: if running { "[^_^]".into() } else { "[-.-]".into() },
        game: if running { "playing Slayer on Guardian".into() } else { String::new() },
        ..Row::default()
    }
}

fn snapshot_of(rows: Vec<Row>, players: Vec<PlayerRow>, in_force: Vec<InForce>) -> Snapshot {
    let up = rows.iter().filter(|r| r.phase == "running").count();
    Snapshot {
        status: Status {
            version: "0.8.0-test".into(),
            pid: 4242,
            data: "C:/huragok-data".into(),
            servers_folder: "C:/servers".into(),
            mood: format!("[^_^] SUPERINTENDENT · KEEP IT CLEAN! · {up} of {} servers up, 1 player on", rows.len()),
            rows,
            problems: Vec::new(),
            update: Default::default(),
            protocol: service::feed::PROTOCOL,
        },
        players,
        in_force,
        art: Vec::new(),
    }
}

fn bravo_on() -> PlayerRow {
    PlayerRow {
        server: "Alpha".into(),
        number: 4,
        id: BRAVO.into(),
        name: "Bravo Player".into(),
        tag: "Bravo Player b2b2b2b2 (#4) [Alpha]".into(),
        rank: "player".into(),
        muted: false,
        team: "Red".into(),
        service_tag: String::new(),
    }
}

fn two() -> Snapshot {
    snapshot_of(vec![row(1, "Alpha", "running", Some(1)), row(2, "Bravo", "idle", None)], vec![bravo_on()], Vec::new())
}

fn event(id: i64, part: &str, kind: &str, server: Option<(i64, &str)>, text: &str) -> EventLine {
    EventLine {
        id,
        time: now(),
        part: part.into(),
        level: "warning".into(),
        server: server.map(|(id, _)| id),
        server_name: server.map(|(_, name)| name.to_string()).unwrap_or_default(),
        kind: kind.into(),
        text: text.into(),
    }
}

/// A window on `page` over `snapshot`, its connection answering with `replies`; steps of a tenth of a second.
fn window(page: Page, snapshot: Snapshot, replies: Vec<(Request, Reply)>) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    window_sized(page, snapshot, replies, 960.0)
}

/// [`window`], this tall.
fn window_sized(page: Page, snapshot: Snapshot, replies: Vec<(Request, Reply)>, height: f32) -> (Harness<'static, Gui>, Rc<RefCell<Wire>>) {
    let wire = Rc::new(RefCell::new(Wire { replies, ..Wire::default() }));
    wire.borrow_mut().incoming = vec![
        Incoming::State(Connection::Up),
        Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot) }),
        Incoming::Update(Update::Events { events: vec![event(1, "SUPT", "start", Some((1, "Alpha")), "started")] }),
    ];
    let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), page, "C:/huragok-data");
    let mut harness = Harness::builder().with_size([1180.0, height]).with_step_dt(0.1).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
    harness.run();
    (harness, wire)
}

fn hand_in(wire: &Rc<RefCell<Wire>>, update: Update) {
    wire.borrow_mut().incoming.push(Incoming::Update(update));
}

fn click(harness: &mut Harness<'static, Gui>, label: &str) {
    harness.get_by_label(label).hover();
    harness.run();
    harness.get_by_label(label).click();
    harness.run();
}

fn steps(harness: &mut Harness<'static, Gui>, seconds: f64) {
    for _ in 0..(seconds * 10.0).round() as usize {
        harness.step();
    }
}

/// The mood line says exactly this (a screen reader reads it as one line).
fn mood(harness: &Harness<'static, Gui>, says: &str) {
    harness.get_by_label(says);
}

#[test]
fn the_face_takes_a_join_drops_a_second_too_soon_gives_way_to_a_call_and_goes_back_to_the_mood() {
    let (mut harness, wire) = window(Page::Moderation, two(), Vec::new());
    mood(&harness, "SUPERINTENDENT · KEEP IT CLEAN! · 1 of 2 servers up, 1 player on");
    // What was there as the window opened is history: Bravo's already on, no reaction
    assert!(harness.state().reacting(0.0).is_none());
    // Charlie joins: the face reacts, the lore's words for it none, what happened under it
    let mut joined = two();
    joined.players.push(PlayerRow { id: "c".repeat(64), name: "Charlie".into(), number: 5, ..bravo_on() });
    hand_in(&wire, Update::Snapshot { snapshot: Box::new(joined.clone()) });
    harness.run();
    mood(&harness, "SUPERINTENDENT · Charlie joined Alpha");
    // Delta joins half a second later: the same priority inside the 1.2 s lockout, dropped
    let mut again = joined.clone();
    again.players.push(PlayerRow { id: "d".repeat(64), name: "Delta".into(), number: 6, ..bravo_on() });
    hand_in(&wire, Update::Snapshot { snapshot: Box::new(again) });
    steps(&mut harness, 0.5);
    mood(&harness, "SUPERINTENDENT · Charlie joined Alpha");
    // A call for staff is higher: it interrupts at once, in the lore's words
    hand_in(&wire, Update::Events { events: vec![event(2, "VRGL", "call", Some((1, "Alpha")), "Echo e5e5e5e5 (#3) [Alpha] called for staff: tk")] });
    harness.run();
    mood(&harness, "SUPERINTENDENT · BE A HERO! REPORT VIOLATORS! · Echo e5e5e5e5 (#3) [Alpha] called for staff: tk");
    // Its 6 s hold over, the mood comes back
    steps(&mut harness, 6.5);
    mood(&harness, "SUPERINTENDENT · KEEP IT CLEAN! · 1 of 2 servers up, 1 player on");
}

#[test]
fn a_ban_put_in_force_makes_the_face_say_crime_doesnt_pay_and_raises_a_toast() {
    let (mut harness, wire) = window(Page::Servers, two(), Vec::new());
    let mut banned = two();
    banned.in_force.push(InForce { kind: "ban".into(), id: 9, name: "Foxtrot".into(), by: "Vergil".into(), reason: "threats".into(), ..InForce::default() });
    hand_in(&wire, Update::Snapshot { snapshot: Box::new(banned) });
    harness.run();
    mood(&harness, "SUPERINTENDENT · CRIME DOESN'T PAY! · Vergil banned Foxtrot (threats)");
    harness.get_by_label("CRIME DOESN'T PAY! · Vergil banned Foxtrot · Vergil banned Foxtrot (threats)");
    // A click closes the toast
    click(&mut harness, "CRIME DOESN'T PAY! · Vergil banned Foxtrot · Vergil banned Foxtrot (threats)");
    assert!(harness.query_by_label_contains("Vergil banned Foxtrot ·").is_none());
}

#[test]
fn a_crash_raises_the_alert_level_counts_it_unseen_and_puts_up_the_banner_until_its_server_is_opened() {
    let (mut harness, wire) = window(Page::Players, two(), Vec::new());
    harness.get_by_label("ALL CLEAR");
    hand_in(&wire, Update::Events { events: vec![event(2, "SUPT", "crash", Some((2, "Bravo")), "its game stopped (exit code 3221225477): crashed; trying again in 5 s")] });
    harness.run();
    harness.get_by_label("ALERT");
    harness.get_by_label("1 unseen"); // on the Servers tab
    harness.get_by_label("METROPOLITAN EMERGENCY!");
    assert_eq!(harness.state().alerts().unseen_on(2), 1);
    // History isn't news: an old line coming in now raises nothing
    let mut old = event(3, "SUPT", "crash", Some((1, "Alpha")), "crashed long ago");
    old.time -= 3600;
    hand_in(&wire, Update::Events { events: vec![old] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen(), 1);
    // Opening Bravo sees it: the count and the banner go; the level stays ALERT a while after any alert
    click(&mut harness, "Open Bravo");
    assert_eq!(harness.state().page(), Page::Servers);
    assert_eq!(harness.state().alerts().unseen(), 0);
    assert!(harness.query_by_label("METROPOLITAN EMERGENCY!").is_none());
    harness.get_by_label("ALERT");
    steps(&mut harness, 16.0);
    harness.get_by_label("ALL CLEAR");
}

#[test]
fn a_call_for_staff_is_counted_on_the_players_tab_and_on_its_servers_row() {
    let (mut harness, wire) = window(Page::Moderation, two(), Vec::new());
    hand_in(&wire, Update::Events { events: vec![event(2, "VRGL", "call", Some((1, "Alpha")), "Echo called for staff")] });
    hand_in(&wire, Update::Events { events: vec![event(3, "VRGL", "call", Some((1, "Alpha")), "Golf called for staff")] });
    harness.run();
    harness.get_by_label("2 unseen"); // the Players tab
    assert_eq!(harness.state().alerts().unseen_for(Page::Players), 2);
    assert_eq!(harness.state().alerts().unseen_for(Page::Servers), 0);
    harness.get_by_label_contains("2 unseen (Alpha: 2 calls for staff)");
    assert_eq!(harness.state().alerts().unseen_on(1), 2, "on Alpha's row too");
    // A line kinded `call` that isn't Vergil's is no call: a player's name can't make one
    hand_in(&wire, Update::Events { events: vec![event(4, "SUPT", "call", Some((1, "Alpha")), "call")] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen(), 2);
    // A call with no server is counted on the Players tab all the same
    hand_in(&wire, Update::Events { events: vec![event(5, "VRGL", "call", None, "Hotel called for staff")] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen_for(Page::Players), 3);
    harness.get_by_label("3 unseen");
}

#[test]
fn opening_the_players_page_sees_every_call_for_staff_and_one_while_it_shows_is_seen_at_once() {
    let (mut harness, wire) = window(Page::Servers, two(), Vec::new());
    hand_in(&wire, Update::Events { events: vec![event(2, "VRGL", "call", Some((1, "Alpha")), "Echo called for staff")] });
    hand_in(&wire, Update::Events { events: vec![event(3, "VRGL", "call", None, "Golf called for staff")] });
    hand_in(&wire, Update::Events { events: vec![event(4, "SUPT", "crash", Some((2, "Bravo")), "crashed; trying again in 5 s")] });
    harness.run();
    assert_eq!((harness.state().alerts().unseen_for(Page::Players), harness.state().alerts().unseen_for(Page::Servers)), (2, 1));
    // The Players page looked at: both calls seen, Alpha's row's count with them; Bravo's crash waits for Bravo
    click(&mut harness, "VRGL Players");
    assert_eq!(harness.state().page(), Page::Players);
    harness.run();
    assert_eq!(harness.state().alerts().unseen_for(Page::Players), 0);
    assert_eq!((harness.state().alerts().unseen_on(1), harness.state().alerts().unseen_on(2)), (0, 1));
    // A call while the Players page shows is seen as it comes; the level still says ALERT for a while
    hand_in(&wire, Update::Events { events: vec![event(5, "VRGL", "call", Some((1, "Alpha")), "India called for staff")] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen_for(Page::Players), 0);
    harness.get_by_label("ALERT");
}

#[test]
fn a_finding_to_review_is_counted_on_the_moderation_tab_with_a_toast_and_seen_as_that_page_is() {
    // D35: a call or an accusation is a call (the Players tab); any other finding to review is Vergil's `finding`
    let (mut harness, wire) = window(Page::Servers, two(), Vec::new());
    hand_in(&wire, Update::Events { events: vec![event(2, "VRGL", "finding", Some((1, "Alpha")), "Unusual kill rate: Kilo (unverified) (finding 7)")] });
    hand_in(&wire, Update::Events { events: vec![event(3, "VRGL", "highlight", Some((1, "Alpha")), "Kilo: 5 kills in 10 seconds (finding 6)")] });
    harness.run();
    harness.get_by_label("ALERT");
    assert_eq!((harness.state().alerts().unseen_for(Page::Moderation), harness.state().alerts().unseen_on(1)), (1, 1), "a highlight raises nothing");
    harness.get_by_label_contains("Alpha · a finding to review");
    // A `finding` line that isn't Vergil's is none
    hand_in(&wire, Update::Events { events: vec![event(4, "SUPT", "finding", Some((1, "Alpha")), "finding")] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen(), 1);
    // The Moderation page looked at: seen
    click(&mut harness, "VRGL Moderation");
    harness.run();
    assert_eq!(harness.state().alerts().unseen_for(Page::Moderation), 0);
}

#[test]
fn a_restart_loop_raises_an_alert_on_the_servers_tab_and_its_row_with_a_toast_until_its_server_is_opened() {
    let (mut harness, wire) = window(Page::Players, two(), Vec::new());
    harness.get_by_label("ALL CLEAR");
    let text = "restarted 6 times in the last hour: something may be restarting it again and again. It keeps being restarted";
    hand_in(&wire, Update::Events { events: vec![event(2, "SUPT", "server.restart_loop", Some((1, "Alpha")), text)] });
    harness.run();
    harness.get_by_label("ALERT");
    assert_eq!((harness.state().alerts().unseen_for(Page::Servers), harness.state().alerts().unseen_on(1)), (1, 1));
    harness.get_by_label(&format!("Alpha · keeps being restarted · {text}"));
    // No banner: that's a crash's or FAULTED's
    assert!(harness.query_by_label("METROPOLITAN EMERGENCY!").is_none());
    // Seen by the Players page? No: it's Alpha's. Opening Alpha (its key) sees it
    harness.key_press(Key::Num1);
    harness.run();
    assert_eq!(harness.state().page(), Page::Servers);
    assert_eq!(harness.state().alerts().unseen(), 0);
    // When the restarts calm down, nothing is raised
    hand_in(&wire, Update::Events { events: vec![event(3, "SUPT", "server.restart_loop_over", Some((1, "Alpha")), "the restarts have calmed down: 2 in the last hour")] });
    harness.run();
    assert_eq!(harness.state().alerts().unseen(), 0);
}

#[test]
fn past_twelve_servers_the_rows_are_one_line_each() {
    let few: Vec<Row> = (1..=12).map(|i| row(i, &format!("Server {i:02}"), "running", Some(i as u32))).collect();
    let (harness, _) = window_sized(Page::Servers, snapshot_of(few.clone(), Vec::new(), Vec::new()), Vec::new(), 1400.0);
    assert_eq!(harness.query_all_by_label("RUNNING  up 1h 2m").count(), 12, "twelve: two lines each, the whole status");
    let mut many = few;
    many.push(row(13, "Server 13", "running", Some(0)));
    let (harness, _) = window_sized(Page::Servers, snapshot_of(many, Vec::new(), Vec::new()), Vec::new(), 1400.0);
    assert_eq!(harness.query_all_by_label("RUNNING  up 1h 2m").count(), 0, "thirteen: a line each");
    assert_eq!(harness.query_all_by_label("RUNNING").count(), 13);
    // Keys 1-9 on the first nine
    harness.get_by_label("key 9");
    assert!(harness.query_by_label("key 10").is_none());
}

#[test]
fn each_row_has_a_gauge_of_its_players_against_the_most_its_file_says() {
    // Decided 2026-12-03: the most players from each server's dedicated.toml, sent with its row
    let rows = vec![
        Row { max_players: Some(16), ..row(1, "Big Team", "running", Some(12)) },
        Row { max_players: Some(8), ..row(2, "Snipers", "running", Some(8)) },
        Row { max_players: Some(16), ..row(3, "Forge", "idle", None) },
        row(4, "Unknown", "running", Some(3)),
    ];
    let (harness, _) = window(Page::Servers, snapshot_of(rows.clone(), Vec::new(), Vec::new()), Vec::new());
    harness.get_by_label("12 of 16 players");
    harness.get_by_label("8 of 8 players");
    harness.get_by_label("up to 16 players");
    assert_eq!(harness.query_all_by_role(eframe::egui::accesskit::Role::ProgressIndicator).count(), 3, "no gauge without its most: {rows:?}");
    // Compact rows too
    let mut many: Vec<Row> = (5..=17).map(|i| row(i, &format!("Server {i:02}"), "running", Some(1))).collect();
    many.push(Row { max_players: Some(16), ..row(18, "Big Team", "running", Some(12)) });
    let (harness, _) = window_sized(Page::Servers, snapshot_of(many, Vec::new(), Vec::new()), Vec::new(), 1400.0);
    harness.get_by_label("12 of 16 players");
}

#[test]
fn names_that_share_a_community_tag_show_what_tells_them_apart_with_the_tag_as_a_chip() {
    let rows = vec![row(1, "LZ · Big Team", "running", Some(4)), row(2, "LZ · Forge", "running", Some(0)), row(3, "LZ · Snipers", "idle", None)];
    let (harness, _) = window(Page::Servers, snapshot_of(rows, Vec::new(), Vec::new()), Vec::new());
    assert_eq!(harness.query_all_by_label("LZ").count(), 3, "the tag as a chip on each row");
    // The row still reads whole to a screen reader
    harness.get_by_label("[^_^] LZ · Big Team");
}

#[test]
fn keys_1_to_9_and_the_go_to_list_open_a_server_and_ctrl_k_opens_the_palette() {
    let (mut harness, _) = window(Page::Moderation, two(), Vec::new());
    harness.key_press(Key::Num2);
    harness.run();
    assert_eq!(harness.state().page(), Page::Servers);
    harness.get_by_label("Console: Bravo");
    // G: busiest first, Enter takes the first
    harness.key_press(Key::G);
    harness.run();
    harness.get_by_label("Go to Alpha");
    harness.key_press(Key::Enter);
    harness.run();
    harness.get_by_label("Console: Alpha");
    assert!(harness.query_by_label("Go to Alpha").is_none(), "picked: the list closes");
    // Ctrl+K (Cmd+K on a Mac, and its hint says so): type, Enter does the first line
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label(if cfg!(target_os = "macos") { "key Cmd+K" } else { "key Ctrl+K" });
    harness.get_by_label("Find anything Huragok can do").type_text("about");
    harness.run();
    harness.get_by_label("About Huragok");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().page(), Page::Huragok);
    // The credits in lore's words (E10), plain: approved 4 December 2026
    for words in ["Huragok by the Huragok contributors.", "Many of Huragok's ideas come from ONI RCON by Arche Labs (viik)", "Halo 3: ODST © Microsoft Corporation.", "rcburke92"] {
        assert_eq!(harness.query_all_by_label_contains(words).count(), 1, "{words}");
    }
    assert_eq!(harness.query_all_by_label("DRAFT").count(), 0, "no credit line is marked a draft");
    assert!(harness.query_all_by_label_contains("PLACEHOLDER (D3").next().is_none(), "no credit waits as a placeholder now");
    // The fonts' line names each font the window carries
    for font in &gui::theme::FONTS {
        let name = font.name.split(" (").next().unwrap_or(font.name);
        assert!(lore::credits::FONTS.contains(name), "{name}");
    }
    // Esc closes the palette without doing anything
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Find anything Huragok can do").is_none());
    assert_eq!(harness.state().page(), Page::Huragok);
}

#[test]
fn about_opens_the_licence_texts_the_program_carries_and_hides_them_again() {
    // Decided 4 December 2026: a button in About opens the crates' licence texts, the same text
    // `huragok licences` prints, in the window's current look (a tall window: About whole in view)
    let (mut harness, _) = window_sized(Page::Moderation, two(), Vec::new(), 2400.0);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label("Find anything Huragok can do").type_text("about");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let carried = lore::licences::carried().unwrap().all();
    let lines: Vec<&str> = carried.lines().collect();
    assert!(harness.query_all_by_label(lines[0]).next().is_none(), "closed until asked");
    click(&mut harness, "Show the licence texts");
    harness.get_by_label("Hide the licence texts");
    // Its first lines, as huragok licences prints them: what they are, then the first text's heading
    harness.get_by_label(lines[0]);
    let heading = lines.iter().find(|line| line.starts_with("Text 1 of ")).unwrap();
    harness.get_by_label(heading);
    assert!(lines.len() > 1000 && harness.query_all_by_label(lines[lines.len() - 1]).next().is_none(), "only the lines in view are laid out");
    click(&mut harness, "Hide the licence texts");
    assert!(harness.query_all_by_label(lines[0]).next().is_none(), "hidden again");
    harness.get_by_label("Show the licence texts");
}

#[test]
fn the_palette_asks_first_before_cutting_a_game_short_as_the_rows_button_does() {
    let (mut harness, wire) = window(Page::Moderation, two(), vec![(Request::Moderation, Reply::no("not now"))]);
    wire.borrow_mut().asked.clear();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label("Find anything Huragok can do").type_text("restart alpha now");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let servers = |wire: &Rc<RefCell<Wire>>| wire.borrow().asked.iter().filter(|r| matches!(r, Request::Server { .. })).cloned().collect::<Vec<_>>();
    assert!(servers(&wire).is_empty(), "nothing sent before the yes");
    assert_eq!(harness.state().page(), Page::Servers, "its row opens, where the question is");
    harness.get_by_label("1 player is on Alpha: restart it now, with no countdown?");
    click(&mut harness, "Yes");
    assert_eq!(
        servers(&wire),
        [Request::Server { action: service::ipc::Action::Restart, server: "alpha".into(), when: service::ipc::When::Now, immediate: true, reason: String::new() }]
    );
}

#[test]
fn ips_are_hidden_as_the_window_opens_and_once_shown_stay_shown_until_it_closes() {
    let card = PlayerCard { player_id: BRAVO.into(), name: "Bravo Player".into(), rank: "player".into(), ip: "203.0.113.47".into(), ..PlayerCard::default() };
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card), ..Reply::default() });
    let (mut harness, _) = window(Page::Players, two(), vec![read.clone()]);
    harness.get_by_label("IPs hidden");
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    harness.get_by_label(gui::clean::MASK);
    assert!(harness.query_by_label("203.0.113.47").is_none());
    harness.get_by_label("their glyph, drawn from their player ID");
    click(&mut harness, "Show IPs");
    harness.get_by_label("203.0.113.47");
    harness.get_by_label("until this window closes: mind your stream");
    // Other pages and back: still shown (the whole window session)
    click(&mut harness, "SUPT Servers");
    click(&mut harness, "VRGL Players");
    harness.get_by_label("203.0.113.47");
    assert!(harness.state().ips_shown());
    // X hides them again (nothing being typed into)
    harness.key_press(Key::X);
    harness.run();
    assert!(!harness.state().ips_shown());
    harness.get_by_label(gui::clean::MASK);
    // A window opened again starts hidden
    let (harness, _) = window(Page::Players, two(), vec![read]);
    assert!(!harness.state().ips_shown());
    harness.get_by_label("IPs hidden");
}

#[test]
fn addresses_in_the_log_panel_are_masked_until_ips_are_shown() {
    let (mut harness, wire) = window(Page::Servers, two(), Vec::new());
    hand_in(&wire, Update::Events { events: vec![event(5, "SUPT", "log", Some((1, "Alpha")), "Bravo connected from 203.0.113.47")] });
    harness.run();
    assert!(harness.query_by_label_contains("203.0.113.47").is_none());
    harness.get_by_label_contains(&format!("Bravo connected from {}", gui::clean::MASK));
    harness.key_press(Key::X);
    harness.run();
    harness.get_by_label_contains("Bravo connected from 203.0.113.47");
}

#[test]
fn saying_on_every_server_goes_the_way_huragok_say_does_and_its_tally_shows_with_a_toast() {
    let tally = (Request::Say { server: String::new(), text: String::new(), by: String::new() }, Reply::yes("Sent to 1 of 2: Bravo isn't up."));
    let (mut harness, wire) = window(Page::Servers, two(), vec![tally]);
    click(&mut harness, "Every server");
    harness.get_by_label("Say on every server").focus();
    harness.run();
    harness.get_by_label("Say on every server").type_text("Back in five");
    harness.run();
    click(&mut harness, "Send to every server");
    let said: Vec<Request> = wire.borrow().asked.iter().filter(|r| **r != Request::Settings).cloned().collect();
    assert_eq!(said, [Request::Say { server: "all".into(), text: "Back in five".into(), by: String::new() }]);
    harness.get_by_label("Sent to 1 of 2: Bravo isn't up.");
    harness.get_by_label("Every server · said · Sent to 1 of 2: Bravo isn't up.");
    // One server's own, from its row while it's up
    click(&mut harness, "[^_^] Alpha");
    harness.get_by_label("Say on Alpha").focus();
    harness.run();
    harness.get_by_label("Say on Alpha").type_text("hi");
    harness.run();
    click(&mut harness, "Send to Alpha");
    assert_eq!(wire.borrow().asked.last(), Some(&Request::Say { server: "alpha".into(), text: "hi".into(), by: String::new() }));
}

#[test]
fn the_hosts_own_picture_takes_a_faces_place_and_its_file_is_loaded_by_the_service() {
    // A 2 by 2 PNG, as the host's own [^_^] and mark
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 40, 40, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
    let kept = |slot: &str| service::art::ArtRow { slot: slot.into(), kind: "image".into(), name: "mine.png".into(), media: "image/png".into(), size: 70, sha256: "ab".repeat(32), source: "own".into(), added: 0 };
    let file = service::art::ArtFile { slot: "mark".into(), media: "image/png".into(), sha256: "ab".repeat(32), data };
    let get = (Request::ArtGet { slot: String::new() }, Reply { ok: true, art_file: Some(file), ..Reply::default() });
    let load = (Request::ArtLoad { slot: String::new(), file: String::new() }, Reply::yes("mine.png (1 KB) is kept in sound.alert, in place of Huragok's own."));
    let mut snapshot = two();
    snapshot.art = vec![kept("face.happy"), kept("mark")];
    let (mut harness, wire) = window_sized(Page::Huragok, snapshot, vec![get, load], 3000.0);
    harness.run();
    let asked: Vec<Request> = wire.borrow().asked.iter().filter(|r| matches!(r, Request::ArtGet { .. })).cloned().collect();
    assert_eq!(asked, [Request::ArtGet { slot: "face.happy".into() }, Request::ArtGet { slot: "mark".into() }], "each asked for once");
    let mut slots = gui::art::host_slots(&harness.ctx);
    slots.sort();
    assert_eq!(slots, ["face.happy", "mark"]);
    harness.get_by_label("Huragok's mark");
    harness.get_by_label("[^_^]"); // the mood line's face, the host's picture now, still read as its face
    // A file loaded for a slot goes to the service by its path
    click(&mut harness, "Art and sounds (2 of 13 your own)");
    harness.get_by_label("File for sound.alert").focus();
    harness.run();
    harness.get_by_label("File for sound.alert").type_text("C:/sounds/chime.wav");
    harness.run();
    click(&mut harness, "Load into sound.alert");
    assert!(wire.borrow().asked.contains(&Request::ArtLoad { slot: "sound.alert".into(), file: "C:/sounds/chime.wav".into() }));
    harness.get_by_label("mine.png (1 KB) is kept in sound.alert, in place of Huragok's own.");
    // Gone from the snapshot: Huragok's own again
    hand_in(&wire, Update::Snapshot { snapshot: Box::new(two()) });
    harness.run();
    assert!(gui::art::host_slots(&harness.ctx).is_empty());
    harness.get_by_label("Huragok's mark"); // the one picked, drawn in code
}

/// The look as the host sees it, written as pictures (`HURAGOK_SHOTS=<folder>`; by hand: it needs a GPU adapter).
#[test]
#[ignore]
fn screenshots_of_the_look() {
    let Some(folder) = std::env::var_os("HURAGOK_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let shoot = |harness: &mut Harness<'static, Gui>, name: &str| {
        harness.run();
        let image = harness.render().unwrap();
        image.save(folder.join(format!("{name}.png"))).unwrap();
    };
    let fleet = || {
        let mut rows = vec![
            row(1, "LZ · Big Team", "running", Some(14)),
            row(2, "LZ · Snipers", "running", Some(6)),
            row(3, "LZ · Forge", "countdown", Some(3)),
            row(4, "LZ · Firefight", "booting", Some(0)),
            row(5, "LZ · Swat", "backoff", Some(0)),
        ];
        rows[2].status = "RESTART IN 4m (daily restart)".into();
        rows[2].face = "[o_O]".into();
        rows[2].game = "playing Forge on Sandbox".into();
        rows[3].status = "STARTING".into();
        rows[3].face = "[o_o]".into();
        rows[4].status = "CRASHED - retry in 5 s".into();
        rows[4].face = "[;_;]".into();
        rows[1].warnings = vec!["its console log couldn't be emptied".into()];
        let mut snapshot = snapshot_of(rows, vec![bravo_on()], Vec::new());
        snapshot.status.mood = "[;_;] SUPERINTENDENT · PARDON OUR DUST! · Swat crashed; trying again".into();
        snapshot
    };
    let sized = |page: Page, snapshot: Snapshot, height: f32, replies: Vec<(Request, Reply)>| {
        let wire = Rc::new(RefCell::new(Wire { replies, ..Wire::default() }));
        wire.borrow_mut().incoming = vec![Incoming::State(Connection::Up), Incoming::Update(Update::Snapshot { snapshot: Box::new(snapshot) })];
        let gui = Gui::new(Box::new(FakeLink(Rc::clone(&wire))), page, "C:/huragok-data");
        let mut harness = Harness::builder().with_size([1180.0, height]).with_step_dt(0.1).build_ui_state(|ui, gui: &mut Gui| gui.ui(ui), gui);
        harness.run();
        (harness, wire)
    };
    // Servers, normal rows; a crash on Swat and two calls for staff on Snipers
    let (mut harness, wire) = sized(Page::Servers, fleet(), 820.0, Vec::new());
    hand_in(&wire, Update::Events { events: vec![event(2, "VRGL", "call", Some((2, "LZ · Snipers")), "Delta 77e0b5c1 (#2) [Snipers] called for staff: admin pls, someone is team killing")] });
    harness.run();
    hand_in(&wire, Update::Events { events: vec![event(3, "SUPT", "crash", Some((5, "LZ · Swat")), "its game stopped (exit code 3221225477): crashed; trying again in 5 s")] });
    harness.run();
    shoot(&mut harness, "servers-normal-banner-toasts");
    // The small faces cut out and enlarged three times (nearest), to judge how lamps read at a row's and a toast's size
    let whole = harness.render().unwrap();
    for (name, (x, y, w, h)) in [("zoom-row-faces", (10, 300, 330, 280)), ("zoom-toasts", (560, 210, 610, 110)), ("zoom-mood-face", (14, 12, 110, 84))] {
        let cut = image::imageops::crop_imm(&whole, x, y, w, h).to_image();
        let big = image::imageops::resize(&cut, w * 3, h * 3, image::imageops::FilterType::Nearest);
        big.save(folder.join(format!("{name}.png"))).unwrap();
    }
    // The face at its alarm's peak (as it comes, and each 0.8 s after) and its low (0.4 s after a peak)
    steps(&mut harness, 7.0);
    hand_in(&wire, Update::Events { events: vec![event(4, "VRGL", "call", Some((2, "LZ · Snipers")), "Kilo 4c1d9e2a (#7) [Snipers] called for staff")] });
    harness.step();
    steps(&mut harness, 0.8);
    harness.render().unwrap().save(folder.join("face-alarm-peak.png")).unwrap();
    steps(&mut harness, 0.4);
    harness.render().unwrap().save(folder.join("face-alarm-low.png")).unwrap();
    // Compact rows past twelve
    let names = [
        "Big Team", "Snipers", "Forge", "Firefight", "Swat", "Rumble Pit", "Team Doubles", "Infection", "Grifball", "Race",
        "Living Dead", "Team Objective", "Action Sack", "Squad Battle", "Lone Wolves", "Team Snipers", "Customs", "Testing",
        "Night Shift", "Weekend Only",
    ];
    let mut many: Vec<Row> = (1..=20).map(|i| row(i, &format!("LZ · {}", names[i as usize - 1]), if i % 7 == 0 { "idle" } else { "running" }, Some((i * 3 % 16) as u32))).collect();
    for idle in many.iter_mut().filter(|r| r.phase == "idle") {
        idle.players = None;
    }
    many[4].phase = "backoff".into();
    many[4].status = "CRASHED - retry in 5 s".into();
    let (mut harness, _) = sized(Page::Servers, snapshot_of(many, Vec::new(), Vec::new()), 820.0, Vec::new());
    shoot(&mut harness, "servers-compact");
    // The palette, dropped from the tabs
    let (mut harness, _) = sized(Page::Servers, fleet(), 820.0, Vec::new());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label("Find anything Huragok can do").type_text("rest");
    shoot(&mut harness, "palette");
    // The go-to list
    let (mut harness, _) = sized(Page::Servers, fleet(), 820.0, Vec::new());
    harness.key_press(Key::G);
    shoot(&mut harness, "goto");
    // The dossier, IPs hidden and shown
    let card = PlayerCard { player_id: BRAVO.into(), name: "Bravo Player".into(), rank: "player".into(), ip: "203.0.113.47".into(), ..PlayerCard::default() };
    let read = (Request::Player { player: String::new() }, Reply { ok: true, player: Some(card), ..Reply::default() });
    let (mut harness, _) = sized(Page::Players, fleet(), 820.0, vec![read]);
    click(&mut harness, "Bravo Player b2b2b2b2 (#4) [Alpha]");
    shoot(&mut harness, "dossier-ips-hidden");
    click(&mut harness, "Show IPs");
    shoot(&mut harness, "dossier-ips-shown");
    // About, on the Huragok page
    let (mut harness, _) = sized(Page::Huragok, fleet(), 1000.0, Vec::new());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label("Find anything Huragok can do").type_text("about");
    harness.run();
    harness.key_press(Key::Enter);
    steps(&mut harness, 0.3);
    shoot(&mut harness, "about");
    // About with the crates' licence texts open (decided 4 December 2026)
    let (mut harness, _) = sized(Page::Huragok, fleet(), 1500.0, Vec::new());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
    harness.run();
    harness.get_by_label("Find anything Huragok can do").type_text("about");
    harness.run();
    harness.key_press(Key::Enter);
    steps(&mut harness, 0.3);
    click(&mut harness, "Show the licence texts");
    shoot(&mut harness, "about-licence-texts");
    // The window's icon: the mark at 64 pixels, enlarged four times
    let theme = gui::theme::current();
    let mark = gui::art::mark(64, theme.sunken, theme.line, theme.green);
    let rgba: Vec<u8> = mark.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let icon = image::RgbaImage::from_raw(64, 64, rgba).unwrap();
    image::imageops::resize(&icon, 256, 256, image::imageops::FilterType::Nearest).save(folder.join("window-icon-x4.png")).unwrap();
    // The field manual: every face in its mood's colour
    let (mut harness, _) = sized(Page::Servers, fleet(), 1000.0, Vec::new());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Slash);
    shoot(&mut harness, "field-manual-faces");
}

#[test]
fn every_window_wears_the_mark_the_program_wears() {
    // The window's icon is the program's own picture (mark::WINDOW, drawn by cargo xtask icon), not one drawn apart
    let icon = gui::window_icon();
    assert_eq!((icon.width, icon.height), (256, 256), "the 256 px mark");
    assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    let at = |x: usize, y: usize| &icon.rgba[(y * 256 + x) * 4..(y * 256 + x) * 4 + 4];
    assert_eq!(at(0, 0)[3], 0, "the board's corners are round, so the picture's corner is clear");
    assert_eq!(at(128, 128)[3], 255, "the board itself is solid");
    let lit = icon.rgba.chunks(4).filter(|p| p[3] == 255 && p[1] > 200 && p[0] < 140 && p[2] < 160).count();
    assert!(lit > 1000, "the face's green lamps are there: {lit} green pixels");
}
