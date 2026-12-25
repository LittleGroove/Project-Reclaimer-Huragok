//! Event rules (E9): each rule as Vergil reads it back (WHEN, ONLY IF, THEN, where it runs and its limits), turned on
//! and off here; Enter shows a rule's lines whole. Writing or changing a rule is `huragok event-rules` (templates, add,
//! edit, try), as the window's editor and Discord's do it; a plain editor in a terminal would be a second one to keep.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Wrap};
use service::ipc::Request;
use vergil::RuleEdit;

use crate::ui::{self, Scroll};
use crate::{Asked, Console};

/// The page's keys.
pub const KEYS: super::Keys = &[("o", "on/off", "turn the rule picked on or off (Space too)")];

/// How often the rules are read again while the page shows.
const EVERY: f64 = 5.0;

/// What the Event rules page has open.
#[derive(Debug, Default)]
pub struct State {
    /// The rule picked.
    pub scroll: Scroll,
    /// The rules as last read.
    pub view: Option<vergil::RulesView>,
    /// When they're read again.
    pub next: f64,
    /// The rule open under the list: its id.
    pub open: Option<i64>,
}

pub(crate) fn due(console: &mut Console, now: f64) {
    if now >= console.rules.next && !console.pending(&Asked::Rules) {
        console.rules.next = now + EVERY;
        console.ask(Request::EventRule { edit: RuleEdit::List }, Asked::Rules);
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let Some(view) = console.rules.view.clone() else { return false };
    if console.rules.scroll.key(key.code, view.rules.len(), super::page_lines(console)) {
        return true;
    }
    if key.code == KeyCode::Esc && console.rules.open.is_some() {
        console.rules.open = None;
        return true;
    }
    let Some(shown) = view.rules.get(console.rules.scroll.selected) else { return false };
    let rule = &shown.rule;
    match key.code {
        KeyCode::Enter => console.rules.open = if console.rules.open == Some(rule.id) { None } else { Some(rule.id) },
        KeyCode::Char('o' | ' ') => console.act(Request::EventRule { edit: RuleEdit::Switch { rule: rule.id, on: !rule.on } }, "rules"),
        _ => return false,
    }
    true
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let Some(view) = console.rules.view.clone() else {
        frame.render_widget(Paragraph::new(Line::styled(" Reading the event rules…", ui::dim())), area);
        return;
    };
    let on = view.rules.iter().filter(|shown| shown.rule.on).count();
    let mut top = vec![Line::from(vec![
        Span::styled(format!(" {} rules, {on} on", view.rules.len()), ui::bold()),
        Span::styled(format!(" (at most {}) · to write or change one: `huragok event-rules` (templates, add, edit, try)", view.most), ui::dim()),
    ])];
    for left in &view.left_out {
        top.push(Line::styled(format!(" ! #{} {} is left out: {}", left.id, console.shown(&left.name), console.shown(&left.why)), ui::look()));
    }
    let open = console.rules.open.filter(|id| view.rules.iter().any(|shown| shown.rule.id == *id));
    let list_height = (view.rules.len() as u16 + 2).min(if open.is_some() { (area.height / 2).max(4) } else { area.height });
    let [head, list, below] = Layout::vertical([Constraint::Length(top.len() as u16), Constraint::Length(list_height), Constraint::Min(0)]).areas(area);
    frame.render_widget(Paragraph::new(top), head);
    let rows: Vec<Row> = view
        .rules
        .iter()
        .map(|shown| {
            let state = if shown.rule.on { Span::styled("on", ui::good()) } else { Span::styled("off", ui::dim()) };
            let when = shown.read.first().cloned().unwrap_or_default();
            Row::new(vec![Cell::from(state), Cell::from(format!("#{}", shown.rule.id)), Cell::from(console.shown(&shown.rule.name)), Cell::from(console.shown(&when))])
        })
        .collect();
    let widths = [Constraint::Length(4), Constraint::Length(5), Constraint::Min(16), Constraint::Min(20)];
    ui::table(frame, list, &["", "#", "Rule", "When"], rows, &widths, &mut console.rules.scroll, "No event rules yet: `huragok event-rules templates` lists ready-made ones.");
    let mut lines: Vec<Line> = Vec::new();
    if let Some(shown) = open.and_then(|id| view.rules.iter().find(|shown| shown.rule.id == id)) {
        lines.push(Line::styled(format!(" #{} {}", shown.rule.id, console.shown(&shown.rule.name)), ui::bold()));
        for line in &shown.read {
            lines.push(Line::raw(format!(" {}", console.shown(line))));
        }
        let runs: Vec<&vergil::RunShown> = view.runs.iter().filter(|run| run.rule == shown.rule.id).take(3).collect();
        for run in runs {
            lines.push(Line::styled(format!(" {} {} on {}: {}", console.when(run.time), console.shown(&run.how), console.shown(&run.server), console.shown(&run.result)), ui::dim()));
        }
    }
    if let Some((ok, text)) = console.answers.get("rules") {
        for line in crate::text::lines(text) {
            lines.push(Line::styled(format!(" {}", console.shown(&line)), ui::answer(*ok)));
        }
    }
    if !lines.is_empty() {
        let block = Block::default().borders(Borders::TOP).border_style(ui::dim());
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), below);
    }
}
