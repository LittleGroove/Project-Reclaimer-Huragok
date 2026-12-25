//! The log: Huragok's events as they're written (the window's log panel), following new lines, or a server's console
//! (what the server writes). A filter: one part (HRGK, SUPT, VRGL) or every part, one server or every server, and words
//! a line must hold. Scrolling up stops following; End follows again. Warnings start with `!`, errors with `!!`.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use service::output::Tone;

use crate::form::{Field, Form, Then};
use crate::ui;
use crate::Console;

/// The page's keys.
pub const KEYS: super::Keys = &[
    ("c", "source", "the events, or a server's console: each in turn"),
    ("p", "part", "every part, or one: HRGK, SUPT, VRGL"),
    ("v", "server", "every server's events, or one server's"),
    ("/", "filter", "only lines holding these words (empty: every line)"),
    ("End", "follow", "follow new lines again (Up, Page Up and Home look back)"),
];

const PARTS: [&str; 3] = ["HRGK", "SUPT", "VRGL"];

/// What the log shows.
#[derive(Debug, Default)]
pub struct State {
    /// A server's console (its id), or the events (none).
    pub source: Option<i64>,
    /// One part's events (its tag), or every part's.
    pub part: Option<&'static str>,
    /// One server's events, or every server's.
    pub server: Option<i64>,
    /// Words a line must hold.
    pub filter: String,
    /// Lines looked back past the newest (0: following).
    pub back: usize,
}

/// The next in a cycle of none, then each of `ids`.
fn next(now: Option<i64>, ids: &[i64]) -> Option<i64> {
    match now.and_then(|id| ids.iter().position(|known| *known == id)) {
        None => ids.first().copied().filter(|_| now.is_none()),
        Some(at) => ids.get(at + 1).copied(),
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let page = super::page_lines(console);
    let ids: Vec<i64> = console.model.rows().iter().map(|row| row.id).collect();
    let log = &mut console.log;
    match key.code {
        KeyCode::Up => log.back = log.back.saturating_add(1),
        KeyCode::Down => log.back = log.back.saturating_sub(1),
        KeyCode::PageUp => log.back = log.back.saturating_add(page),
        KeyCode::PageDown => log.back = log.back.saturating_sub(page),
        KeyCode::Home => log.back = usize::MAX / 2,
        KeyCode::End => log.back = 0,
        KeyCode::Char('c') => {
            log.source = next(log.source, &ids);
            log.back = 0;
        }
        KeyCode::Char('p') => {
            log.part = match log.part {
                None => Some(PARTS[0]),
                Some(part) => PARTS.iter().position(|p| *p == part).and_then(|at| PARTS.get(at + 1)).copied(),
            };
            log.back = 0;
        }
        KeyCode::Char('v') => {
            log.server = next(log.server, &ids);
            log.back = 0;
        }
        KeyCode::Char('/') => {
            let field = Field::text("Words", "a line must hold them all, in any case (empty: every line)", &log.filter.clone());
            let form = Form::new("Filter the log", "", vec![field], "Filter", Then::Filter, "filter");
            console.open_form(form);
        }
        _ => return false,
    }
    true
}

/// A form sent: the filter.
pub(crate) fn sent(console: &mut Console, form: &Form) -> Option<(service::ipc::Request, String)> {
    console.log.filter = form.word("Words");
    console.log.back = 0;
    None
}

/// Whether `text` holds every word of `filter`, in any case.
fn holds(text: &str, filter: &str) -> bool {
    let text = text.to_lowercase();
    filter.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let [head, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let rows = console.model.rows().to_vec();
    let name_of = |id: i64| rows.iter().find(|row| row.id == id).map(|row| row.name.clone()).unwrap_or_else(|| format!("server {id}"));
    let filter = console.log.filter.clone();
    let mut lines: Vec<Line> = Vec::new();
    let title = match console.log.source {
        Some(id) => {
            if console.model.console_dropped > 0 {
                let said = format!(" {} lines came too fast to show (they're all kept in the database)", console.model.console_dropped);
                lines.push(Line::styled(said, ui::look()));
            }
            for line in console.model.console_lines.iter().filter(|line| filter.is_empty() || holds(&line.text, &filter)) {
                let style = match line.tone {
                    Tone::Plain => Style::new(),
                    Tone::Start => ui::bold(),
                    Tone::Good => ui::good(),
                    Tone::Bad => ui::bad(),
                    Tone::Warn => ui::look(),
                    Tone::Busy => ui::tint(lore::Colour::Magenta),
                };
                lines.push(Line::styled(format!(" {}", console.shown(&line.text)), style));
            }
            format!("Console: {}", console.shown(&name_of(id)))
        }
        None => {
            let part = console.log.part;
            let server = console.log.server;
            for event in console.model.events.iter() {
                if part.is_some_and(|part| event.part != part) || server.is_some_and(|server| event.server != Some(server)) {
                    continue;
                }
                if !filter.is_empty() && !holds(&format!("{} {}", event.server_name, event.text), &filter) {
                    continue;
                }
                let colour = lore::Part::from_tag(&event.part).map_or(Style::new(), |part| ui::tint(part.persona().colour));
                let (mark, style) = match event.level.as_str() {
                    "error" => ("!! ", ui::bad()),
                    "warning" => ("! ", ui::look()),
                    _ => ("", Style::new()),
                };
                let mut spans = vec![Span::styled(format!(" {} ", console.clock(event.time)), ui::dim()), Span::styled(format!("{} ", event.part), colour)];
                if !event.server_name.is_empty() {
                    spans.push(Span::styled(format!("[{}] ", console.shown(&event.server_name)), ui::dim()));
                }
                spans.push(Span::styled(format!("{mark}{}", console.shown(&event.text)), style));
                lines.push(Line::from(spans));
            }
            let part = part.unwrap_or("every part");
            let server = server.map_or("every server".to_owned(), |id| console.shown(&name_of(id)));
            format!("Events · {part} · {server}")
        }
    };
    let height = body.height as usize;
    let most_back = lines.len().saturating_sub(height);
    console.log.back = console.log.back.min(most_back);
    let back = console.log.back;
    let following = if back == 0 { "following".to_owned() } else { format!("{back} lines back · End follows") };
    let filtered = if filter.is_empty() { String::new() } else { format!(" · holding \"{}\"", crate::text::clean(&filter)) };
    let head_line = Line::from(vec![Span::styled(format!(" {title}"), ui::bold()), Span::styled(format!("{filtered} · {following} · c p v / change it"), ui::dim())]);
    frame.render_widget(Paragraph::new(head_line), head);
    if lines.is_empty() {
        let empty = if console.log.source.is_some() { " Nothing from its console yet." } else { " Nothing yet." };
        frame.render_widget(Paragraph::new(Line::styled(empty, ui::dim())), body);
        return;
    }
    let end = lines.len() - back;
    let start = end.saturating_sub(height);
    let shown: Vec<Line> = lines.into_iter().skip(start).take(end - start).collect();
    frame.render_widget(Paragraph::new(shown), body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_cycle_through_none_then_each_and_back() {
        assert_eq!(next(None, &[3, 5]), Some(3));
        assert_eq!(next(Some(3), &[3, 5]), Some(5));
        assert_eq!(next(Some(5), &[3, 5]), None);
        assert_eq!(next(Some(9), &[3, 5]), None, "a server gone: back to none");
        assert_eq!(next(None, &[]), None);
        assert!(holds("Bravo joined Alpha", "alpha BRAVO"));
        assert!(!holds("Bravo joined Alpha", "charlie"));
    }
}
