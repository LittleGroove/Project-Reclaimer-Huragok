//! Alerts: what deserves attention since the console opened, newest first (a crash, FAULTED, a server restarted again
//! and again, a call for staff, a finding to review); they're seen as this page shows. Enter opens the alert's server.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row};

use crate::Console;
use crate::ui::{self, Scroll};

/// The page's keys.
pub const KEYS: super::Keys = &[("Enter", "its server", "open the alert's server on the Servers page")];

/// What the Alerts page has.
#[derive(Debug, Default)]
pub struct State {
    /// The alert picked (the newest first).
    pub scroll: Scroll,
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let len = console.alerts.list.len();
    if console.alert_page.scroll.key(key.code, len, super::page_lines(console)) {
        return true;
    }
    if key.code == KeyCode::Enter {
        let picked = console.alerts.list.iter().rev().nth(console.alert_page.scroll.selected).and_then(|alert| alert.server);
        if let Some(id) = picked {
            super::servers::open(console, id);
            return true;
        }
    }
    false
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let [head, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let about = Line::from(vec![
        Span::styled(" Since the console opened", ui::bold()),
        Span::styled(": a crash, FAULTED, a server restarted again and again, a call for staff, a finding to review.", ui::dim()),
    ]);
    frame.render_widget(Paragraph::new(about), head);
    let rows: Vec<Row> = console
        .alerts
        .list
        .iter()
        .rev()
        .map(|alert| {
            let style = if alert.what.starts_with('a') { ui::look() } else { ui::bad() };
            Row::new(vec![
                Cell::from(console.clock(alert.time)),
                Cell::from(Span::styled(alert.what, style)),
                Cell::from(console.shown(&alert.server_name)),
                Cell::from(console.shown(&alert.text)),
            ])
        })
        .collect();
    let widths = [Constraint::Length(8), Constraint::Length(26), Constraint::Length(16), Constraint::Min(20)];
    ui::table(frame, list, &["When", "What", "Server", "Said"], rows, &widths, &mut console.alert_page.scroll, "Nothing yet.");
}
