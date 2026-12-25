//! Servers: a row each (its number key, name, what it's doing, players, its game, what to look at), and the Every
//! server row first. Enter opens one under the list: its port, uptime, process, console, health, folder, its game and
//! rounds, its settings kept by Huragok, its warnings with what to do. Start, stop, restart (now, after the game, when
//! empty) and cancel, as the window's buttons send them; stopping or restarting now with players on asks first.
//!
//! A server is named to the service by its name, or by its place (`#2`) when its name or slug is a word the service
//! reads as every server (`all`, `*`): a server called All is never every server (the window's G9).

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Wrap};
use service::ipc::{Action, Request, When};

use crate::form::{Field, Form, Then};
use crate::text::{lines, many, span};
use crate::ui::{self, Scroll};
use crate::{Console, Page};

/// The Every server row's id.
pub const EVERY: i64 = 0;

/// The page's keys.
pub const KEYS: super::Keys = &[
    ("s", "start", "start the server picked (on Every server: start them all)"),
    ("o", "stop", "stop it, with a countdown for the players on"),
    ("O", "stop now", "stop it now, no countdown (asks first with players on)"),
    ("r", "restart", "restart it, with a countdown (Every server: all that are up)"),
    ("R", "restart now", "restart it now, no countdown (asks first with players on)"),
    ("g", "after game", "restart it once the game being played ends"),
    ("e", "when empty", "restart it once nobody is on"),
    ("c", "cancel", "call off its countdown or its planned restart"),
    ("y", "say", "say a [Server] line everyone on it reads (Every server: on every one)"),
];

/// What the Servers page has open.
#[derive(Debug, Default)]
pub struct State {
    /// The row picked: 0 is Every server, then each server.
    pub scroll: Scroll,
    /// The server open under the list ([`EVERY`] for the Every server row).
    pub open: Option<i64>,
    /// The reason players read, as last typed.
    pub reason: String,
}

/// Opens a server, from any page (its number key, an alert): the Servers page, its row picked and open.
pub(crate) fn open(console: &mut Console, id: i64) {
    console.page = Page::Servers;
    if let Some(index) = console.model.rows().iter().position(|row| row.id == id) {
        console.servers.scroll.selected = index + 1;
    }
    console.servers.open = Some(id);
}

/// Whether a phase is a server that's up, or on its way up or down.
fn is_up(phase: &str) -> bool {
    !matches!(phase, "idle" | "faulted" | "backoff")
}

/// How the service is told which server: its name, or its place when its name or slug means every server (G9).
pub fn named(rows: &[service::ipc::Row], id: i64) -> String {
    match rows.iter().position(|row| row.id == id) {
        Some(index) => {
            let row = &rows[index];
            if service::fleet::means_all(&row.name) || service::fleet::means_all(&row.slug) { format!("#{}", index + 1) } else { row.name.clone() }
        }
        None => format!("#{id}"),
    }
}

/// The server picked: its id ([`EVERY`] for the Every server row), if the list has one.
fn picked(console: &Console) -> Option<i64> {
    let rows = console.model.rows();
    match console.servers.scroll.selected {
        0 => Some(EVERY),
        n => rows.get(n - 1).map(|row| row.id),
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let len = console.model.rows().len() + 1;
    if console.servers.scroll.key(key.code, len, super::page_lines(console)) {
        return true;
    }
    let Some(id) = picked(console) else { return false };
    match key.code {
        KeyCode::Enter => console.servers.open = if console.servers.open == Some(id) { None } else { Some(id) },
        KeyCode::Esc if console.servers.open.is_some() => console.servers.open = None,
        KeyCode::Char('s') => start(console, id),
        KeyCode::Char('o') => ask_reason(console, id, Action::Stop, When::Now, false),
        KeyCode::Char('O') => ask_reason(console, id, Action::Stop, When::Now, true),
        KeyCode::Char('r') => ask_reason(console, id, Action::Restart, When::Now, false),
        KeyCode::Char('R') => ask_reason(console, id, Action::Restart, When::Now, true),
        KeyCode::Char('g') => ask_reason(console, id, Action::Restart, When::AfterGame, false),
        KeyCode::Char('e') => ask_reason(console, id, Action::Restart, When::WhenEmpty, false),
        KeyCode::Char('c') => cancel(console, id),
        KeyCode::Char('y') => say(console, id),
        _ => return false,
    }
    true
}

fn name_of(console: &Console, id: i64) -> String {
    if id == EVERY {
        return "Every server".into();
    }
    console.model.rows().iter().find(|row| row.id == id).map(|row| console.shown(&row.name)).unwrap_or_default()
}

fn start(console: &mut Console, id: i64) {
    let server = if id == EVERY { "all".to_owned() } else { named(console.model.rows(), id) };
    let request = Request::Server { action: Action::Start, server, when: When::Now, immediate: false, reason: String::new() };
    console.act(request, &format!("server:{id}"));
}

fn cancel(console: &mut Console, id: i64) {
    if id == EVERY {
        console.said = Some((false, "Cancel is for one server: pick it.".into()));
        return;
    }
    let request = Request::Server { action: Action::Cancel, server: named(console.model.rows(), id), when: When::Now, immediate: false, reason: String::new() };
    console.act(request, &format!("server:{id}"));
}

/// A stop or a restart: the reason players read asked first (it may stay empty), then sent; now with players on, asked
/// about first.
fn ask_reason(console: &mut Console, id: i64, action: Action, when: When, immediate: bool) {
    if id == EVERY && action == Action::Stop {
        console.said = Some((false, "Stopping is for one server at a time, as in the window: pick it.".into()));
        return;
    }
    let name = name_of(console, id);
    let what = match (action, when, immediate) {
        (Action::Stop, _, false) => "Stop",
        (Action::Stop, _, true) => "Stop now",
        (_, When::AfterGame, _) => "Restart after the game",
        (_, When::WhenEmpty, _) => "Restart when empty",
        (_, _, false) => "Restart",
        (_, _, true) => "Restart now",
    };
    let about = match (action, when, immediate) {
        (_, _, true) => "No countdown: the players on are cut off.",
        (_, When::AfterGame, _) => "Once the game being played ends.",
        (_, When::WhenEmpty, _) => "Once nobody is on.",
        _ => "With a countdown for the players on.",
    };
    let server = if id == EVERY { "all".to_owned() } else { named(console.model.rows(), id) };
    let request = Request::Server { action, server, when, immediate, reason: String::new() };
    let reason = console.servers.reason.clone();
    let field = Field::text("Reason", "what players read (it may stay empty)", &reason);
    let title = format!("{what}: {name}");
    let form = Form::new(&title, about, vec![field], what, Then::Server(id, request), &format!("server:{id}:{what}"));
    console.open_form(form);
}

fn say(console: &mut Console, id: i64) {
    let name = name_of(console, id);
    let server = if id == EVERY { "all".to_owned() } else { named(console.model.rows(), id) };
    let about = if id == EVERY { "A [Server] line everyone on every server reads, 4 servers at a time; then how many took it." } else { "A [Server] line everyone on it reads; then whether it took it." };
    let form = Form::new(&format!("Say on {name}"), about, vec![Field::text("Text", "what everyone on reads", "")], "Send it", Then::Say(id, server), &format!("say:{id}"));
    console.open_form(form);
}

/// A form sent: the stop or restart with its reason (asked about first when it cuts players off), or the line said.
pub(crate) fn sent(console: &mut Console, form: &crate::form::Form) -> Option<(Request, String)> {
    match &form.then {
        Then::Server(id, request) => {
            let reason = form.word("Reason");
            console.servers.reason = reason.clone();
            let Request::Server { action, server, when, immediate, .. } = request.clone() else { return None };
            let request = Request::Server { action, server, when, immediate, reason };
            let rows = console.model.rows();
            let up: Vec<&service::ipc::Row> = rows.iter().filter(|row| (*id == EVERY || row.id == *id) && is_up(&row.phase)).collect();
            let players: u32 = up.iter().filter_map(|row| row.players).sum();
            if immediate && players > 0 {
                let on = if players == 1 { "1 player is".to_owned() } else { format!("{players} players are") };
                let what = if action == Action::Stop { "stop" } else { "restart" };
                let question = if *id == EVERY {
                    format!("{on} on the {} up: restart every one now, with no countdown?", many(up.len(), "server", "servers"))
                } else {
                    format!("{on} on {}: {what} it now, with no countdown?", name_of(console, *id))
                };
                console.confirm(question, request, &format!("server:{id}"));
                return None;
            }
            Some((request, format!("server:{id}")))
        }
        Then::Say(id, server) => {
            let text = form.word("Text");
            if text.is_empty() {
                console.said = Some((false, "Nothing to say: type what everyone on reads.".into()));
                return None;
            }
            Some((Request::Say { server: server.clone(), text, by: String::new() }, format!("server:{id}")))
        }
        _ => None,
    }
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let Some(snapshot) = console.model.snapshot.clone() else { return };
    let rows = &snapshot.status.rows;
    let mut top: Vec<Line> = Vec::new();
    for problem in &snapshot.status.problems {
        top.push(Line::styled(format!(" ! {}", console.shown(problem)), ui::bad()));
    }
    if rows.is_empty() {
        top.push(Line::styled(
            format!(" No servers yet: each one is a folder in the servers folder ({}), made with `dedicated init`.", console.shown(&snapshot.status.servers_folder)),
            ui::look(),
        ));
    }
    let open = console.servers.open.filter(|id| *id == EVERY || rows.iter().any(|row| row.id == *id));
    let table_height = (rows.len() as u16 + 2).min(if open.is_some() { (area.height / 2).max(4) } else { area.height });
    let [notes, list, details] = Layout::vertical([Constraint::Length(top.len() as u16), Constraint::Length(table_height), Constraint::Min(0)]).areas(area);
    frame.render_widget(Paragraph::new(top), notes);
    let up = rows.iter().filter(|row| matches!(row.phase.as_str(), "running" | "external")).count();
    let on: u32 = rows.iter().filter_map(|row| row.players).sum();
    let mut table: Vec<Row> = vec![Row::new(vec![
        Cell::from(""),
        Cell::from(Span::styled("Every server", ui::bold())),
        Cell::from(format!("{up} of {} up", rows.len())),
        Cell::from(on.to_string()),
        Cell::from(""),
        Cell::from(""),
    ])];
    for (i, row) in rows.iter().enumerate() {
        let number = if i < 9 { format!("[{}]", i + 1) } else { String::new() };
        let players = match (row.players, row.max_players) {
            (Some(n), Some(most)) => format!("{n}/{most}"),
            (Some(n), None) => n.to_string(),
            (None, _) => "-".into(),
        };
        let look = service::clearance::to_look_at(row);
        let look = if look == 0 { String::new() } else { format!("! {look} to look at") };
        table.push(Row::new(vec![
            Cell::from(number),
            Cell::from(console.shown(&row.name)),
            Cell::from(Span::styled(console.shown(&row.status), ui::phase_style(&row.phase, row.config_error))),
            Cell::from(players),
            Cell::from(console.shown(&row.game)),
            Cell::from(Span::styled(look, ui::look())),
        ]));
    }
    // Each column as wide as what's in it; what it plays takes the rest
    let names: Vec<String> = rows.iter().map(|row| console.shown(&row.name)).chain(["Every server".to_owned()]).collect();
    let statuses: Vec<String> = rows.iter().map(|row| console.shown(&row.status)).collect();
    let looks: Vec<usize> = rows.iter().map(service::clearance::to_look_at).filter(|n| *n > 0).collect();
    let look_width = looks.iter().map(|n| format!("! {n} to look at").chars().count()).max().unwrap_or(0) as u16;
    let widths = [
        Constraint::Length(3),
        ui::fit("Server", names.iter().map(String::as_str), 28),
        ui::fit("Doing", statuses.iter().map(String::as_str).chain(["9 of 9 up"]), 30),
        Constraint::Length(7),
        Constraint::Fill(1),
        Constraint::Length(look_width),
    ];
    let header = ["", "Server", "Doing", "Players", "Playing", ""];
    ui::table(frame, list, &header, table, &widths, &mut console.servers.scroll, "");
    if let Some(id) = open {
        let lines = if id == EVERY { every_details(console) } else { details_of(console, id) };
        let block = ratatui::widgets::Block::default().borders(ratatui::widgets::Borders::TOP).border_style(ui::dim());
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), details);
    }
}

/// The Every server row, open.
fn every_details(console: &Console) -> Vec<Line<'static>> {
    let mut out = vec![
        Line::styled(" Every server", ui::bold()),
        Line::styled(" s start all · r restart all · R restart all now · g after the game · e when empty · y say on every server", ui::dim()),
    ];
    answer(console, &mut out, EVERY);
    out
}

/// What a server's answer said, under it.
fn answer(console: &Console, out: &mut Vec<Line<'static>>, id: i64) {
    if let Some((ok, text)) = console.answers.get(&format!("server:{id}")) {
        for line in lines(text) {
            out.push(Line::styled(format!(" {}", console.shown(&line)), ui::answer(*ok)));
        }
    }
}

/// One server, open.
fn details_of(console: &Console, id: i64) -> Vec<Line<'static>> {
    let Some(row) = console.model.rows().iter().find(|row| row.id == id).cloned() else { return Vec::new() };
    let mut out = vec![Line::from(vec![
        Span::styled(format!(" {} ", row.face), ui::phase_style(&row.phase, row.config_error)),
        Span::styled(console.shown(&row.name), ui::bold()),
        Span::raw("  "),
        Span::styled(console.shown(&row.status), ui::phase_style(&row.phase, row.config_error)),
    ])];
    if !row.detail.is_empty() {
        out.push(Line::raw(format!(" {}", console.shown(&row.detail))));
    }
    let up = row.uptime.map_or("-".into(), span);
    let pid = row.pid.map_or("-".into(), |pid| pid.to_string());
    out.push(Line::styled(
        format!(" port {} · up {up} · process {pid} · console {} · health {}", row.port, console.shown(&row.console), console.shown(&row.health)),
        ui::dim(),
    ));
    out.push(Line::styled(format!(" folder {}", console.shown(&row.folder)), ui::dim()));
    if !row.game.is_empty() {
        out.push(Line::raw(format!(" {}", console.shown(&row.game))));
    }
    if !row.rounds.is_empty() {
        out.push(Line::styled(format!(" {}", console.shown(&row.rounds)), ui::dim()));
    }
    let own = &row.own;
    let daily = if own.daily_restart.is_empty() { format!("Huragok's ({})", if own.huragok_daily_restart.is_empty() { "none" } else { &own.huragok_daily_restart }) } else { own.daily_restart.clone() };
    let priority = match (own.priority.is_empty(), own.huragok_priority.is_empty()) {
        (false, _) => own.priority.clone(),
        (true, false) => format!("Huragok's ({})", own.huragok_priority),
        (true, true) => "Huragok's".to_owned(),
    };
    out.push(Line::styled(
        format!(
            " starts with Huragok: {} · daily restart: {} · priority: {} · team balance: {}",
            if own.autostart { "yes" } else { "no" },
            console.shown(&daily),
            console.shown(&priority),
            if own.team_balance { "on" } else { "off" }
        ),
        ui::dim(),
    ));
    for warning in &row.warnings {
        out.push(Line::styled(format!(" ! {}", console.shown(warning)), ui::look()));
    }
    for warned in row.raised.iter().filter(|w| !w.dismissed) {
        let style = if warned.wrong() { ui::look() } else { ui::dim() };
        let fix = if warned.fix.is_empty() { String::new() } else { format!(" · {}", console.shown(&warned.fix)) };
        out.push(Line::styled(format!(" ! {}: {}{fix}", warned.word(), console.shown(&warned.text)), style));
    }
    let dismissed = row.raised.iter().filter(|w| w.dismissed).count();
    if dismissed > 0 {
        out.push(Line::styled(format!(" ({} dismissed: `huragok check {}` shows them)", dismissed, console.shown(&row.slug)), ui::dim()));
    }
    let mut keys = vec!["s start", "o stop", "O stop now", "r restart", "R restart now", "g after the game", "e when empty"];
    if row.can_cancel {
        keys.push("c cancel");
    }
    keys.push("y say");
    out.push(Line::styled(format!(" {}", keys.join(" · ")), ui::dim()));
    answer(console, &mut out, id);
    out
}
