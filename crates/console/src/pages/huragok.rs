//! Huragok: its version and process, its data and servers folders, Huragok's own problems, a new version if one is
//! out; and Huragok's own settings, each with what it means and when a change is in force, changed through the same
//! checked setting request the window and `huragok setting` send (the service refuses what it can't use, and says why).
//! Stopping Huragok, updating it, the self-test, export, import and clean up are the window's or the commands'.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Wrap};
use service::feed::SettingRow;
use service::ipc::Request;

use crate::form::{Field, Form, Then};
use crate::ui::{self, Scroll};
use crate::{Asked, Console};

/// The page's keys.
pub const KEYS: super::Keys = &[
    ("Enter", "change", "change the setting picked (a yes or no flips at once)"),
    ("d", "default", "put the setting picked back to its default (asks first)"),
];

/// How often the settings are read again while the page shows.
const EVERY: f64 = 10.0;

/// What the Huragok page has.
#[derive(Debug, Default)]
pub struct State {
    /// The setting picked.
    pub scroll: Scroll,
    /// Huragok's own settings, as last read.
    pub settings: Vec<SettingRow>,
    /// When they're read again.
    pub next: f64,
}

pub(crate) fn due(console: &mut Console, now: f64) {
    if now >= console.huragok.next && !console.pending(&Asked::Settings) {
        console.huragok.next = now + EVERY;
        console.ask(Request::Settings, Asked::Settings);
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let len = console.huragok.settings.len();
    if console.huragok.scroll.key(key.code, len, super::page_lines(console)) {
        return true;
    }
    let Some(setting) = console.huragok.settings.get(console.huragok.scroll.selected).cloned() else { return false };
    let key_of = format!("setting:{}", setting.key);
    match key.code {
        KeyCode::Enter if setting.kind == "flag" => {
            let value = if setting.value == "true" { "false" } else { "true" };
            console.act(Request::Setting { key: setting.key.clone(), value: Some(value.into()) }, &key_of);
        }
        KeyCode::Enter => {
            let field = if setting.kind == "choice" {
                let choices: Vec<(&str, &str)> = setting.choices.iter().map(|choice| (choice.as_str(), choice.as_str())).collect();
                Field::choice("Value", "Left and Right pick", &choices, &setting.value)
            } else {
                Field::text("Value", &format!("its default: {}", setting.default), &setting.value)
            };
            let about = format!("{}\n{}", setting.meaning, setting.when);
            let form = Form::new(&format!("{} ({})", setting.title, setting.key), &about, vec![field], "Set it", Then::Setting(setting.key.clone()), &key_of);
            console.open_form(form);
        }
        KeyCode::Char('d') => {
            let question = format!("Put {} back to its default ({})?", setting.title, if setting.default.is_empty() { "none" } else { &setting.default });
            console.confirm(question, Request::Setting { key: setting.key.clone(), value: None }, &key_of);
        }
        _ => return false,
    }
    true
}

/// A form sent: the setting as typed, for the service to check.
pub(crate) fn sent(_console: &mut Console, form: &Form) -> Option<(Request, String)> {
    let Then::Setting(key) = &form.then else { return None };
    Some((Request::Setting { key: key.clone(), value: Some(form.word("Value")) }, format!("setting:{key}")))
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let Some(snapshot) = console.model.snapshot.clone() else { return };
    let status = &snapshot.status;
    let mut top = vec![
        Line::from(vec![
            Span::styled(format!(" Huragok {}", console.shown(&status.version)), ui::bold()),
            Span::styled(format!(" · process {} · this console {}", status.pid, env!("CARGO_PKG_VERSION")), ui::dim()),
        ]),
        Line::styled(format!(" data folder {}", console.shown(&status.data)), ui::dim()),
        Line::styled(format!(" servers folder {}", console.shown(&status.servers_folder)), ui::dim()),
    ];
    let update = &status.update;
    if !update.text.is_empty() {
        top.push(Line::styled(format!(" {} · `huragok update` installs it (the servers keep running)", console.shown(&update.text)), ui::look()));
    }
    if !update.failed.is_empty() {
        top.push(Line::styled(format!(" ! {}", console.shown(&update.failed)), ui::bad()));
    }
    for problem in &status.problems {
        top.push(Line::styled(format!(" ! {}", console.shown(problem)), ui::look()));
    }
    top.push(Line::styled(" Stopping it, the self-test, export, import: the window, or `huragok help`.", ui::dim()));
    let [head, list, below] = Layout::vertical([Constraint::Length(top.len() as u16 + 1), Constraint::Min(3), Constraint::Length(5)]).areas(area);
    frame.render_widget(Paragraph::new(top), head);
    let rows: Vec<Row> = console
        .huragok
        .settings
        .iter()
        .map(|setting| {
            let value = match (setting.kind.as_str(), setting.value.as_str()) {
                ("flag", "true") => "yes".to_owned(),
                ("flag", "false") => "no".to_owned(),
                (_, "") => "-".to_owned(),
                (_, value) => console.shown(value),
            };
            let value = if setting.set { Span::styled(value, ui::bold()) } else { Span::raw(value) };
            Row::new(vec![Cell::from(console.shown(&setting.title)), Cell::from(value), Cell::from(Span::styled(console.shown(&setting.key), ui::dim()))])
        })
        .collect();
    let widths = [Constraint::Min(24), Constraint::Min(14), Constraint::Min(20)];
    ui::table(frame, list, &["Huragok's own settings", "Value (bold: set)", "Key"], rows, &widths, &mut console.huragok.scroll, "Reading Huragok's settings…");
    let mut lines: Vec<Line> = Vec::new();
    if let Some(setting) = console.huragok.settings.get(console.huragok.scroll.selected) {
        lines.push(Line::raw(format!(" {}", console.shown(&setting.meaning))));
        let default = if setting.default.is_empty() { "none".to_owned() } else { console.shown(&setting.default) };
        lines.push(Line::styled(format!(" {} · its default: {default}", console.shown(&setting.when)), ui::dim()));
        if let Some((ok, text)) = console.answers.get(&format!("setting:{}", setting.key)) {
            for line in crate::text::lines(text) {
                lines.push(Line::styled(format!(" {}", console.shown(&line)), ui::answer(*ok)));
            }
        }
    }
    let block = Block::default().borders(Borders::TOP).border_style(ui::dim());
    frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), below);
}
