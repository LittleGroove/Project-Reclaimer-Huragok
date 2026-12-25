//! The console's look: the terminal's own palette (the named colours and the default text colour, never a colour of
//! its own), so it reads on a dark terminal and a light one alike; dim for what's secondary, reversed for what's picked.
//! No art, no animation. And the pieces every page draws with: a table that keeps what's picked in view.

use lore::{Colour, Part};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Row, Table};

/// A colour by what it means, in the terminal's own palette.
pub fn colour(colour: Colour) -> Color {
    match colour {
        Colour::Green => Color::Green,
        Colour::Red => Color::Red,
        Colour::Yellow | Colour::Amber => Color::Yellow,
        Colour::Cyan | Colour::Sky => Color::Cyan,
        Colour::Magenta | Colour::Violet => Color::Magenta,
        Colour::Gray => Color::Reset,
    }
}

/// Text in a colour's meaning (grey is dim text, never a grey of its own).
pub fn tint(colour: Colour) -> Style {
    match colour {
        Colour::Gray => dim(),
        other => Style::new().fg(self::colour(other)),
    }
}

/// What's secondary.
pub fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

/// A heading.
pub fn bold() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

/// Done: green.
pub fn good() -> Style {
    Style::new().fg(Color::Green)
}

/// Refused or failed: red.
pub fn bad() -> Style {
    Style::new().fg(Color::Red)
}

/// Look here: yellow.
pub fn look() -> Style {
    Style::new().fg(Color::Yellow)
}

/// What's picked.
pub fn picked() -> Style {
    Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

/// A part's tag in its colour.
pub fn part_tag(part: Part) -> Span<'static> {
    Span::styled(part.persona().tag, tint(part.persona().colour))
}

/// An answer: green when done, red when refused.
pub fn answer(ok: bool) -> Style {
    if ok { good() } else { bad() }
}

/// A server's phase in its colour: running green, starting cyan, a countdown or a restart magenta, crashed or FAULTED
/// red, stopped dim.
pub fn phase_style(phase: &str, config_error: bool) -> Style {
    match phase {
        "running" | "external" => good(),
        "launch" | "preparing" | "booting" => tint(Colour::Cyan),
        "countdown" | "stopping" | "restarting" => tint(Colour::Magenta),
        "backoff" | "faulted" => bad(),
        _ if config_error => bad(),
        _ => dim(),
    }
}

/// Which line of a list is picked, and which shows first: what's picked is always in view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scroll {
    /// The line picked.
    pub selected: usize,
    /// The first line shown.
    pub offset: usize,
}

impl Scroll {
    /// Kept inside a list `len` long.
    pub fn clamp(&mut self, len: usize) {
        self.selected = self.selected.min(len.saturating_sub(1));
    }

    /// Up, Down, Page Up, Page Down, Home and End move what's picked (`page`: the lines a page holds). Whether it was
    /// one of those.
    pub fn key(&mut self, code: KeyCode, len: usize, page: usize) -> bool {
        let page = page.max(1);
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(len.saturating_sub(1)),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(page),
            KeyCode::PageDown => self.selected = (self.selected + page).min(len.saturating_sub(1)),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = len.saturating_sub(1),
            _ => return false,
        }
        true
    }

    /// The lines that show in `height` rows, the one picked among them.
    pub fn window(&mut self, height: usize, len: usize) -> std::ops::Range<usize> {
        self.clamp(len);
        let height = height.max(1);
        if self.selected < self.offset {
            self.offset = self.selected;
        }
        if self.selected >= self.offset + height {
            self.offset = self.selected + 1 - height;
        }
        self.offset = self.offset.min(len.saturating_sub(height));
        self.offset..(self.offset + height).min(len)
    }
}

/// A table in `area`: its header, its rows (one picked, marked `>` and reversed), kept in view; `empty` under the
/// header when there are none.
pub fn table(frame: &mut Frame, area: Rect, header: &[&str], rows: Vec<Row<'static>>, widths: &[Constraint], scroll: &mut Scroll, empty: &str) {
    let head = Row::new(header.iter().map(|title| (*title).to_owned()).collect::<Vec<_>>()).style(bold().add_modifier(Modifier::UNDERLINED));
    if rows.is_empty() {
        frame.render_widget(Table::new(Vec::<Row>::new(), widths.to_vec()).header(head), area);
        if area.height > 1 {
            let below = Rect { y: area.y + 1, height: area.height - 1, ..area };
            frame.render_widget(Paragraph::new(Line::styled(format!("  {empty}"), dim())), below);
        }
        return;
    }
    let shown = scroll.window(area.height.saturating_sub(1) as usize, rows.len());
    let selected = scroll.selected;
    let out: Vec<Row> = rows
        .into_iter()
        .enumerate()
        .skip(shown.start)
        .take(shown.len())
        .map(|(i, row)| if i == selected { row.style(picked()) } else { row })
        .collect();
    let mut state = ratatui::widgets::TableState::default().with_selected(Some(selected - shown.start));
    let table = Table::new(out, widths.to_vec()).header(head).highlight_symbol("> ").column_spacing(1);
    frame.render_stateful_widget(table, area, &mut state);
}

/// A column as wide as its header and its widest cell, at most `most`.
pub fn fit<'a>(header: &'a str, cells: impl IntoIterator<Item = &'a str>, most: u16) -> Constraint {
    let widest = cells.into_iter().chain([header]).map(|cell| Span::raw(cell).width()).max().unwrap_or(0);
    Constraint::Length((widest as u16).min(most))
}

/// A rectangle `width` by `height` in the middle of `area` (at most all of it).
pub fn centred(area: Rect, width: u16, height: u16) -> Rect {
    let (width, height) = (width.min(area.width), height.min(area.height));
    Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_picked_stays_in_view() {
        let mut scroll = Scroll::default();
        assert_eq!(scroll.window(5, 20), 0..5);
        scroll.selected = 7;
        assert_eq!(scroll.window(5, 20), 3..8);
        scroll.selected = 1;
        assert_eq!(scroll.window(5, 20), 1..6);
        assert!(scroll.key(KeyCode::End, 20, 5));
        assert_eq!(scroll.window(5, 20), 15..20);
        scroll.clamp(3);
        assert_eq!((scroll.selected, scroll.window(5, 3)), (2, 0..3), "a list that shrank");
        assert!(!scroll.key(KeyCode::Char('a'), 3, 5));
    }
}
