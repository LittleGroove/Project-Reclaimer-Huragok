//! Forms and questions, drawn over the page: a few labelled fields (text typed, a choice, yes or no), each kept apart
//! (a time and a reason are two fields, sent as two values: the window's A1), and what's typed kept if the form is
//! closed or refused (the window's G7) until what it asked is done. A question that removes or lifts asks first (G3):
//! y or Enter for yes, n or Esc for no.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use service::ipc::Request;

use crate::text::clean;
use crate::ui;

/// Whether a character key with these modifiers is typed text: plain or with Shift, or with AltGr (which Windows
/// reports as Ctrl and Alt together: `@`, `{`, `€` on many European keyboards); never Ctrl or Alt alone.
fn typed(modifiers: KeyModifiers) -> bool {
    let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
    modifiers.contains(both) || !modifiers.intersects(both)
}

/// A line of text being typed, and where the cursor is in it (in characters).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// What's typed.
    pub text: String,
    cursor: usize,
}

impl Input {
    /// Text already there, the cursor at its end.
    pub fn new(text: &str) -> Input {
        Input { text: text.to_owned(), cursor: text.chars().count() }
    }

    fn at(&self, chars: usize) -> usize {
        self.text.char_indices().nth(chars).map_or(self.text.len(), |(at, _)| at)
    }

    /// Typed or pasted text, at the cursor (one line: a newline or a control character is a space).
    pub fn insert(&mut self, text: &str) {
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let at = self.at(self.cursor);
        self.text.insert_str(at, &text);
        self.cursor += text.chars().count();
    }

    /// An editing key: whether it was one.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        let len = self.text.chars().count();
        match key.code {
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c) if typed(key.modifiers) => self.insert(&c.to_string()),
            KeyCode::Backspace if self.cursor > 0 => {
                let (from, to) = (self.at(self.cursor - 1), self.at(self.cursor));
                self.text.replace_range(from..to, "");
                self.cursor -= 1;
            }
            KeyCode::Delete if self.cursor < len => {
                let (from, to) = (self.at(self.cursor), self.at(self.cursor + 1));
                self.text.replace_range(from..to, "");
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            KeyCode::Backspace | KeyCode::Delete => {}
            _ => return false,
        }
        true
    }

    /// The text with the cursor shown (a block where the next character goes).
    fn drawn(&self, focused: bool) -> Vec<Span<'static>> {
        let shown = clean(&self.text).into_owned();
        if !focused {
            return vec![Span::raw(shown)];
        }
        let at = shown.char_indices().nth(self.cursor).map_or(shown.len(), |(at, _)| at);
        let (before, after) = shown.split_at(at);
        let mut rest = after.chars();
        let under = rest.next().map_or(" ".to_owned(), |c| c.to_string());
        vec![Span::raw(before.to_owned()), Span::styled(under, ui::picked()), Span::raw(rest.collect::<String>())]
    }
}

/// What a field holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Text typed.
    Text(Input),
    /// One of a few choices: (what's sent, what it reads as), and which.
    Choice(Vec<(String, String)>, usize),
    /// Yes or no.
    Flag(bool),
}

impl Value {
    /// What's sent: the text typed (trimmed), the choice's word, `true` or `false`.
    pub fn word(&self) -> String {
        match self {
            Value::Text(input) => input.text.trim().to_owned(),
            Value::Choice(choices, index) => choices.get(*index).map(|(word, _)| word.clone()).unwrap_or_default(),
            Value::Flag(on) => on.to_string(),
        }
    }
}

/// One field: its label, a hint of what it takes, and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its label.
    pub label: String,
    /// What it takes, said beside it.
    pub hint: String,
    /// What it holds.
    pub value: Value,
}

impl Field {
    /// Text typed.
    pub fn text(label: &str, hint: &str, text: &str) -> Field {
        Field { label: label.into(), hint: hint.into(), value: Value::Text(Input::new(text)) }
    }

    /// One of a few choices: (what's sent, what it reads as).
    pub fn choice(label: &str, hint: &str, choices: &[(&str, &str)], picked: &str) -> Field {
        let choices: Vec<(String, String)> = choices.iter().map(|(word, said)| ((*word).to_owned(), (*said).to_owned())).collect();
        let index = choices.iter().position(|(word, _)| word == picked).unwrap_or(0);
        Field { label: label.into(), hint: hint.into(), value: Value::Choice(choices, index) }
    }

    /// Yes or no.
    pub fn flag(label: &str, hint: &str, on: bool) -> Field {
        Field { label: label.into(), hint: hint.into(), value: Value::Flag(on) }
    }
}

/// What a form does once it's sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    /// A server's stop or restart (the reason players read): its id, the request with its reason left to fill.
    Server(i64, Request),
    /// A `[Server]` line said on a server (its id) or every one (0), named as the request names it.
    Say(i64, String),
    /// Something done to a player (their whole player ID): `warn`, `mute`, `kick`, `ban`.
    Moderate(String, String),
    /// A player's strikes cleared, and what Vergil gave lifted.
    ClearStrikes(String),
    /// A name banned.
    BanName,
    /// One of Huragok's own settings, by its key.
    Setting(String),
    /// Players seen, found by what's typed.
    Find,
    /// The log's lines filtered by what's typed.
    Filter,
}

/// A form over the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// Its title: what it does, and to whom.
    pub title: String,
    /// What it's about, in a line or two under the title.
    pub about: String,
    /// Its fields.
    pub fields: Vec<Field>,
    /// The field typed into.
    pub focus: usize,
    /// What Enter does, in a few words (`Mute Bravo`).
    pub submit: String,
    /// What it does once it's sent.
    pub then: Then,
    /// Where what's typed is kept while it's closed or refused, until it's done.
    pub draft: String,
}

/// What a key did to a form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// Still open.
    Open,
    /// Sent (Enter).
    Sent,
    /// Closed (Esc).
    Closed,
}

impl Form {
    /// A form with its fields, the first typed into.
    pub fn new(title: &str, about: &str, fields: Vec<Field>, submit: &str, then: Then, draft: &str) -> Form {
        Form { title: title.into(), about: about.into(), fields, focus: 0, submit: submit.into(), then, draft: draft.into() }
    }

    /// A field's value as sent, by its label.
    pub fn word(&self, label: &str) -> String {
        self.fields.iter().find(|field| field.label == label).map(|field| field.value.word()).unwrap_or_default()
    }

    /// What's held, to keep while it's closed.
    pub fn values(&self) -> Vec<Value> {
        self.fields.iter().map(|field| field.value.clone()).collect()
    }

    /// What was kept put back, if it's for the same fields.
    pub fn restore(&mut self, values: &[Value]) {
        if values.len() == self.fields.len() {
            for (field, value) in self.fields.iter_mut().zip(values) {
                if std::mem::discriminant(&field.value) == std::mem::discriminant(value) {
                    field.value = value.clone();
                }
            }
        }
    }

    /// Pasted text, into the field typed into.
    pub fn paste(&mut self, text: &str) {
        if let Some(Field { value: Value::Text(input), .. }) = self.fields.get_mut(self.focus) {
            input.insert(text);
        }
    }

    /// A key: Tab and Down to the next field, Shift+Tab and Up back; Left and Right (or Space) change a choice, Space a
    /// yes or no; Enter sends it, Esc closes it; anything else is typed.
    pub fn key(&mut self, key: KeyEvent) -> Done {
        let count = self.fields.len().max(1);
        match key.code {
            KeyCode::Enter => return Done::Sent,
            KeyCode::Esc => return Done::Closed,
            KeyCode::Tab | KeyCode::Down => self.focus = (self.focus + 1) % count,
            KeyCode::BackTab | KeyCode::Up => self.focus = (self.focus + count - 1) % count,
            _ => match self.fields.get_mut(self.focus).map(|field| &mut field.value) {
                Some(Value::Text(input)) => {
                    input.key(key);
                }
                Some(Value::Choice(choices, index)) => match key.code {
                    KeyCode::Right | KeyCode::Char(' ') => *index = (*index + 1) % choices.len().max(1),
                    KeyCode::Left => *index = (*index + choices.len().max(1) - 1) % choices.len().max(1),
                    _ => {}
                },
                Some(Value::Flag(on)) => {
                    if matches!(key.code, KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right | KeyCode::Char('y') | KeyCode::Char('n')) {
                        *on = match key.code {
                            KeyCode::Char('y') => true,
                            KeyCode::Char('n') => false,
                            _ => !*on,
                        };
                    }
                }
                None => {}
            },
        }
        Done::Open
    }

    /// Drawn in the middle of `area`.
    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let width = area.width.saturating_sub(4).clamp(20, 90);
        let label_width = self.fields.iter().map(|field| field.label.chars().count()).max().unwrap_or(0) + 2;
        let mut lines: Vec<Line> = Vec::new();
        for line in crate::text::lines(&self.about) {
            lines.push(Line::styled(line, ui::dim()));
        }
        if !self.about.is_empty() {
            lines.push(Line::raw(""));
        }
        for (i, field) in self.fields.iter().enumerate() {
            let focused = i == self.focus;
            let label = format!("{:<label_width$}", format!("{}:", field.label));
            let mut spans = vec![Span::styled(label, if focused { ui::bold() } else { ui::dim() })];
            match &field.value {
                Value::Text(input) => {
                    spans.push(Span::raw("["));
                    spans.extend(input.drawn(focused));
                    spans.push(Span::raw("]"));
                }
                Value::Choice(choices, index) => {
                    for (j, (_, said)) in choices.iter().enumerate() {
                        let style = if j == *index { if focused { ui::picked() } else { ui::bold() } } else { ui::dim() };
                        spans.push(Span::styled(format!(" {said} "), style));
                    }
                }
                Value::Flag(on) => {
                    let word = if *on { " yes " } else { " no " };
                    spans.push(Span::styled(word, if focused { ui::picked() } else { ui::bold() }));
                }
            }
            lines.push(Line::from(spans));
            if !field.hint.is_empty() {
                lines.push(Line::styled(format!("{:label_width$}{}", "", field.hint), ui::dim()));
            }
        }
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::styled("Enter", ui::bold()),
            Span::raw(format!(" {}   ", self.submit)),
            Span::styled("Tab", ui::bold()),
            Span::raw(" next field   "),
            Span::styled("Esc", ui::bold()),
            Span::raw(" close (what's typed is kept)"),
        ]));
        let height = (lines.len() as u16 + 2).min(area.height);
        let rect = ui::centred(area, width, height);
        frame.render_widget(Clear, rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(format!(" {} ", clean(&self.title)), ui::bold()))
            .padding(ratatui::widgets::Padding::horizontal(1));
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), rect);
    }
}

/// A question asked before something that removes or lifts: what's asked once it's yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    /// The question.
    pub question: String,
    /// The request, sent on a yes.
    pub request: Request,
    /// Where its answer shows.
    pub key: String,
}

impl Confirm {
    /// Drawn in the middle of `area`.
    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let width = area.width.saturating_sub(4).clamp(20, 80);
        let lines = vec![
            Line::styled(clean(&self.question).into_owned(), ui::bold()),
            Line::raw(""),
            Line::from(vec![Span::styled("y", ui::bold()), Span::raw(" or "), Span::styled("Enter", ui::bold()), Span::raw(" yes    "), Span::styled("n", ui::bold()), Span::raw(" or "), Span::styled("Esc", ui::bold()), Span::raw(" no")]),
        ];
        let inner = width.saturating_sub(2).max(1) as usize;
        let rows = clean(&self.question).chars().count().div_ceil(inner) as u16 + 2;
        let rect = ui::centred(area, width, rows + 2);
        frame.render_widget(Clear, rect);
        let block = Block::default().borders(Borders::ALL).border_style(ui::look()).title(Span::styled(" Asked first ", ui::look()));
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn typing_edits_at_the_cursor_and_a_paste_is_one_line() {
        let mut input = Input::new("helo");
        input.key(press(KeyCode::Left));
        input.key(press(KeyCode::Char('l')));
        assert_eq!(input.text, "hello");
        input.key(press(KeyCode::Home));
        input.key(press(KeyCode::Delete));
        input.insert("J\ne");
        assert_eq!(input.text, "J eello");
        input.key(press(KeyCode::End));
        input.key(press(KeyCode::Backspace));
        assert_eq!(input.text, "J eell");
        input.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(input.text, "");
        input.key(KeyEvent::new(KeyCode::Char('@'), KeyModifiers::CONTROL | KeyModifiers::ALT));
        input.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        assert_eq!(input.text, "@", "AltGr types; Alt alone doesn't");
        let mut wide = Input::new("サーバ");
        wide.key(press(KeyCode::Backspace));
        assert_eq!(wide.text, "サー", "characters, never bytes");
    }

    #[test]
    fn a_forms_fields_are_kept_apart_and_what_was_typed_comes_back() {
        let fields = vec![
            Field::text("Time", "30m, 7d, perm", ""),
            Field::text("Reason", "", ""),
            Field::choice("Silences", "", &[("", "voice and text"), ("voice", "voice"), ("text", "text")], ""),
            Field::flag("Shadow", "", false),
        ];
        let mut form = Form::new("Mute Bravo", "", fields, "Mute", Then::Moderate("b".into(), "mute".into()), "mute:b");
        for c in "1 hour".chars() {
            form.key(press(KeyCode::Char(c)));
        }
        form.key(press(KeyCode::Tab));
        for c in "7d of griefing".chars() {
            form.key(press(KeyCode::Char(c)));
        }
        form.key(press(KeyCode::Tab));
        form.key(press(KeyCode::Right));
        form.key(press(KeyCode::Tab));
        form.key(press(KeyCode::Char(' ')));
        assert_eq!((form.word("Time"), form.word("Reason")), ("1 hour".into(), "7d of griefing".into()), "never joined");
        assert_eq!((form.word("Silences"), form.word("Shadow")), ("voice".into(), "true".into()));
        assert_eq!(form.key(press(KeyCode::Esc)), Done::Closed);
        let kept = form.values();
        let mut again = Form::new("Mute Bravo", "", form.fields.iter().map(|f| Field { value: Value::Text(Input::default()), ..f.clone() }).collect(), "Mute", form.then.clone(), "mute:b");
        again.fields[2] = form.fields[2].clone();
        again.fields[3] = form.fields[3].clone();
        again.restore(&kept);
        assert_eq!(again.word("Reason"), "7d of griefing");
        assert_eq!(again.key(press(KeyCode::Enter)), Done::Sent);
    }
}
