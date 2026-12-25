// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! `huragok console` (D39, L3): a full-screen terminal view onto the running service, for a machine without a desktop
//! or over SSH. It's a view, like the window: closing it leaves Huragok running, and everything it does goes through
//! the same requests the window and the `huragok` commands send over the data folder's own local connection
//! (`service::ipc`), so two portable Huragoks on one machine each have their own console. It never re-implements what
//! the service or Vergil decides; it only draws what they say.
//!
//! ```text
//!   [^_^] SUPERINTENDENT · KEEP IT CLEAN! · 2 of 2 servers up, 14 players on               the mood line
//!    Servers  Players  Moderation  Event rules  Discord  Huragok  Log  Alerts      ALL CLEAR  the pages, the level
//!   ─────────────────────────────────────────────────────────────────────────────
//!   the page: a list, what's picked opened under it
//!   ─────────────────────────────────────────────────────────────────────────────
//!   the last answer, green when done and red when refused
//!   the keys this page takes; ? lists them all
//! ```
//!
//! As it opens it prints the boot's check (C's lines, [`boot`]), then the pages. A plain terminal look: the
//! terminal's own colours, no art, no animation beyond the boot's line pace. Text from players and servers is cleaned
//! as it's drawn ([`text`]); IPs are hidden until shown (X), each time it opens. Nothing secret is ever sent to it.

#![warn(missing_docs)]

pub mod alerts;
pub mod boot;
pub mod form;
pub mod link;
pub mod model;
pub mod pages;
pub mod terminal;
pub mod text;
pub mod ui;

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use lore::Part;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use service::ipc::{Reply, Request};

use crate::alerts::{Alerts, Level};
use crate::form::{Confirm, Done, Form, Value};
use crate::link::{Connection, Link};
use crate::model::Model;

pub use terminal::{Options, run};

/// A page of the console: the window's five, the event rules on a page of their own, the log, and the alerts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// Every server: its phase, players, game and warnings; start, stop, restart, cancel.
    Servers,
    /// Who's on, by server; a player's card and what can be done to them.
    Players,
    /// What's in force, findings, word rules, banned names, the ledger.
    Moderation,
    /// The event rules, read back, on and off.
    Rules,
    /// The Discord bot.
    Discord,
    /// Huragok itself and its own settings.
    Huragok,
    /// The events as they come, or a server's console.
    Log,
    /// What deserves attention.
    Alerts,
}

impl Page {
    /// Every page, in the order the tabs show them (F1 to F8).
    pub const ALL: [Page; 8] = [Page::Servers, Page::Players, Page::Moderation, Page::Rules, Page::Discord, Page::Huragok, Page::Log, Page::Alerts];

    /// Its title.
    pub const fn title(self) -> &'static str {
        match self {
            Page::Servers => "Servers",
            Page::Players => "Players",
            Page::Moderation => "Moderation",
            Page::Rules => "Event rules",
            Page::Discord => "Discord",
            Page::Huragok => "Huragok",
            Page::Log => "Log",
            Page::Alerts => "Alerts",
        }
    }

    /// The part it belongs to (the log and the alerts are everyone's).
    pub const fn part(self) -> Option<Part> {
        match self {
            Page::Servers => Some(Part::Superintendent),
            Page::Players | Page::Moderation | Page::Rules => Some(Part::Vergil),
            Page::Discord | Page::Huragok => Some(Part::Huragok),
            Page::Log | Page::Alerts => None,
        }
    }

    /// Its title in a narrow terminal.
    pub const fn short(self) -> &'static str {
        match self {
            Page::Moderation => "Moder.",
            Page::Rules => "Rules",
            other => other.title(),
        }
    }

    fn index(self) -> usize {
        Page::ALL.iter().position(|page| *page == self).unwrap_or(0)
    }
}

/// What a request was for, so its answer lands in the right place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Something done: its answer shows under `key` and on the answer line; `draft`, the form it came from, whose
    /// typed values are let go once it's done.
    Act {
        /// Where its answer shows (`server:3`, `player:<id>`, `moderation`).
        key: String,
        /// The form it came from.
        draft: Option<String>,
    },
    /// Players seen, for this search.
    Find(String),
    /// What's kept on a player: their whole player ID.
    Card(String),
    /// A player's strikes: their whole player ID.
    Strikes(String),
    /// The moderation lists.
    Moderation,
    /// The event rules.
    Rules,
    /// The Discord bot's view.
    Discord,
    /// Huragok's own settings.
    Settings,
    /// Which boot plays.
    Boot,
    /// The start-up check's facts.
    Clearance,
}

/// What's open over the page, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    /// A form.
    Form(Form),
    /// A question asked first.
    Confirm(Confirm),
    /// Every key, scrolled this far.
    Keys(u16),
}

/// The console: what it knows, and what's open on each page.
pub struct Console {
    link: Box<dyn Link>,
    pub(crate) model: Model,
    pub(crate) page: Page,
    data: String,
    zone: TimeZone,
    asked: HashMap<u64, Asked>,
    /// The service is started once, as the console opens, if it isn't running.
    auto_start: bool,
    /// Players' IPs shown: for this console's life only, hidden again as it next opens (P30).
    pub(crate) ips: bool,
    quit: bool,
    /// The console's clock now (seconds).
    pub(crate) now: f64,
    pub(crate) over: Option<Over>,
    /// The last answer: whether it was done, and what it said.
    pub(crate) said: Option<(bool, String)>,
    /// Each thing's last answer, by where it shows (`server:3`, `player:<id>`).
    pub(crate) answers: HashMap<String, (bool, String)>,
    /// What was typed into each form, kept until what it asked is done (G7).
    drafts: HashMap<String, Vec<Value>>,
    /// Forms whose request is waiting for its answer: not sent twice (G6).
    pub(crate) in_flight: HashSet<String>,
    pub(crate) opening: boot::Opening,
    pub(crate) alerts: Alerts,
    pub(crate) servers: pages::servers::State,
    pub(crate) players: pages::players::State,
    pub(crate) moderation: pages::moderation::State,
    pub(crate) rules: pages::rules::State,
    pub(crate) discord: pages::discord::State,
    pub(crate) huragok: pages::huragok::State,
    pub(crate) log: pages::log::State,
    pub(crate) alert_page: pages::alerts::State,
    /// How many rows the page had as it was last drawn (Page Up and Page Down move that far).
    pub(crate) body_height: usize,
}

/// The keys every page takes: (the key, a word for the help line, what it does).
pub const GLOBAL_KEYS: [(&str, &str, &str); 9] = [
    ("Tab", "page", "the next page (Shift+Tab the one before; F1 to F8 a page by its place)"),
    ("Up/Down", "move", "move in the list (Page Up, Page Down, Home and End too)"),
    ("Enter", "open", "open what's picked under the list (Enter again closes it)"),
    ("1-9", "server", "open that server (its number on the Servers page) from any page"),
    ("x", "IPs", "show or hide players' IPs (hidden each time the console opens)"),
    ("?", "keys", "every key"),
    ("q", "quit", "quit the console; Huragok and its servers keep running"),
    ("Esc", "close", "close what's open (a form, a player, a server); with nothing open, quit"),
    ("Ctrl+C", "quit", "quit at once, from anywhere"),
];

impl Console {
    /// A console on `link`, for the data folder `data` (said when the service isn't running), on the Servers page.
    pub fn new(link: Box<dyn Link>, data: &str) -> Console {
        Console {
            link,
            model: Model::default(),
            page: Page::Servers,
            data: data.to_owned(),
            zone: TimeZone::try_system().unwrap_or(TimeZone::UTC),
            asked: HashMap::new(),
            auto_start: true,
            ips: false,
            quit: false,
            now: 0.0,
            over: None,
            said: None,
            answers: HashMap::new(),
            drafts: HashMap::new(),
            in_flight: HashSet::new(),
            opening: boot::Opening::default(),
            alerts: Alerts::default(),
            servers: Default::default(),
            players: Default::default(),
            moderation: Default::default(),
            rules: Default::default(),
            discord: Default::default(),
            huragok: Default::default(),
            log: Default::default(),
            alert_page: Default::default(),
            body_height: 20,
        }
    }

    /// Prints the boot's check as the console next draws (the program's console; a test's when it asks).
    pub fn play_boot(&mut self) {
        self.opening.want();
    }

    /// Whether the boot is playing.
    pub fn booting(&self) -> bool {
        self.opening.boot.is_some()
    }

    /// The boot playing, if one is.
    pub fn boot(&self) -> Option<&boot::Boot> {
        self.opening.boot.as_ref()
    }

    /// Times shown in `zone` (the tests' UTC; the program's own: this computer's).
    pub fn set_zone(&mut self, zone: TimeZone) {
        self.zone = zone;
    }

    /// Whether the service is started by itself as the console opens, if it isn't running (on by default).
    pub fn set_auto_start(&mut self, on: bool) {
        self.auto_start = on;
    }

    /// The page shown.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Shows another page.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
    }

    /// What the console knows.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Whether players' IPs are shown.
    pub fn ips_shown(&self) -> bool {
        self.ips
    }

    /// Whether it's been asked to quit.
    pub fn quitting(&self) -> bool {
        self.quit
    }

    /// The last answer: whether it was done, and what it said.
    pub fn last_answer(&self) -> Option<&(bool, String)> {
        self.said.as_ref()
    }

    /// How long to wait for a key before looking again: the boot's lines come at their pace; otherwise a few times a
    /// second, for uptimes and what comes in.
    pub fn wait(&self) -> f64 {
        if self.booting() { 0.05 } else { 0.25 }
    }

    /// Starts the service (it isn't running, or isn't answering): it comes up in the background, and the feed finds it.
    pub(crate) fn start_service(&mut self) {
        self.said = Some((true, "Starting Huragok…".into()));
        self.link.start_service();
    }

    /// Whether a request of this kind is still waiting for its answer (a list read on a beat isn't asked again until
    /// it's in: a slow service never piles requests up).
    pub(crate) fn pending(&self, asked: &Asked) -> bool {
        self.asked.values().any(|waiting| waiting == asked)
    }

    pub(crate) fn ask(&mut self, request: Request, asked: Asked) {
        let ticket = self.link.ask(request);
        self.asked.insert(ticket, asked);
    }

    /// Something done, its answer shown under `key`.
    pub(crate) fn act(&mut self, request: Request, key: &str) {
        self.answers.remove(key);
        self.ask(request, Asked::Act { key: key.to_owned(), draft: None });
    }

    /// Text from a player or a server as drawn: cleaned, its addresses masked unless IPs are shown.
    pub(crate) fn shown(&self, text: &str) -> String {
        text::shown(text, self.ips)
    }

    /// A time of day on this computer's clock, from seconds since 1970.
    pub(crate) fn clock(&self, seconds: i64) -> String {
        match Timestamp::from_second(seconds) {
            Ok(at) => {
                let local = self.zone.to_datetime(at);
                format!("{:02}:{:02}:{:02}", local.hour(), local.minute(), local.second())
            }
            Err(_) => "--:--:--".into(),
        }
    }

    /// A day and time on this computer's clock.
    pub(crate) fn when(&self, seconds: i64) -> String {
        match Timestamp::from_second(seconds) {
            Ok(at) => {
                let local = self.zone.to_datetime(at);
                format!("{:04}-{:02}-{:02} {:02}:{:02}", local.year(), local.month(), local.day(), local.hour(), local.minute())
            }
            Err(_) => "?".into(),
        }
    }

    // ---- what comes in -------------------------------------------------------------------------------------------

    /// What came in since the last look, and what's due to be asked, at `now` on the console's clock.
    pub fn pump(&mut self, now: f64) {
        self.now = now;
        let was_up = self.model.up();
        let replies = self.model.take_all(self.link.poll());
        for (ticket, reply) in replies {
            if let Some(asked) = self.asked.remove(&ticket) {
                self.answered(asked, reply);
            }
        }
        if self.auto_start && self.model.connection == Connection::NotRunning {
            self.auto_start = false;
            self.link.start_service();
        }
        if self.model.up() {
            self.auto_start = false;
        }
        if self.model.up() && !was_up {
            // Back: what the pages read on request is read again
            self.players.back();
            self.moderation.next = 0.0;
            self.rules.next = 0.0;
            self.discord.next = 0.0;
            self.huragok.next = 0.0;
        }
        boot::frame(self, now);
        let wall = Timestamp::now().as_second();
        self.alerts.take(&self.model, wall, now);
        if self.page == Page::Alerts && !self.booting() {
            self.alerts.see_all();
        }
        if self.model.up() {
            match self.page {
                Page::Players => pages::players::due(self, now),
                Page::Moderation => pages::moderation::due(self, now),
                Page::Rules => pages::rules::due(self, now),
                Page::Discord => pages::discord::due(self, now),
                Page::Huragok => pages::huragok::due(self, now),
                _ => {}
            }
        }
        // A server's console comes with the feed while the log shows it
        let console = if self.page == Page::Log { self.log.source } else { None };
        self.model.choose_console(console);
        self.link.watch_console(console);
    }

    /// An answer, where it belongs.
    fn answered(&mut self, asked: Asked, reply: Result<Reply, String>) {
        match asked {
            Asked::Act { key, draft } => {
                let (ok, text) = said(&reply);
                if let Some(draft) = draft {
                    self.in_flight.remove(&draft);
                    if ok {
                        self.drafts.remove(&draft);
                    }
                }
                self.answers.insert(key.clone(), (ok, text.clone()));
                self.said = Some((ok, text));
                // What it changed shows
                self.players.changed(&key);
                self.moderation.next = 0.0;
                self.rules.next = 0.0;
                self.discord.next = 0.0;
                self.huragok.next = 0.0;
                if let Ok(reply) = &reply
                    && let Some(answer) = &reply.event_rules
                    && let Some(view) = &answer.view
                {
                    self.rules.view = Some(view.clone());
                }
            }
            Asked::Find(text) => pages::players::found(self, text, reply),
            Asked::Card(id) => pages::players::card(self, id, reply),
            Asked::Strikes(id) => pages::players::strikes(self, id, reply),
            Asked::Moderation => {
                if let Ok(Reply { moderation: Some(moderation), .. }) = reply {
                    self.moderation.lists = Some(moderation);
                }
            }
            Asked::Rules => {
                if let Ok(Reply { event_rules: Some(answer), .. }) = reply
                    && let Some(view) = answer.view
                {
                    self.rules.view = Some(view);
                }
            }
            Asked::Discord => {
                if let Ok(Reply { discord: Some(view), .. }) = reply {
                    self.discord.view = Some(view);
                }
            }
            Asked::Settings => {
                if let Ok(reply) = reply
                    && reply.ok
                {
                    self.huragok.settings = reply.settings;
                }
            }
            Asked::Boot => boot::answered_view(self, reply),
            Asked::Clearance => boot::answered_facts(self, reply),
        }
    }

    // ---- keys ----------------------------------------------------------------------------------------------------

    /// Text pasted into the terminal: into the form open, if one is.
    pub fn paste(&mut self, text: &str) {
        if let Some(Over::Form(form)) = &mut self.over {
            form.paste(text);
        }
    }

    /// A key pressed, at `now` on the console's clock.
    pub fn key(&mut self, key: KeyEvent, now: f64) {
        self.now = now;
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.booting() {
            // Any key skips the boot; q quits; 1-9 and ? skip it and then do what they do
            self.opening.boot = None;
            match key.code {
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Char('?' | '1'..='9') => {}
                _ => return,
            }
        }
        match self.over.take() {
            Some(Over::Form(mut form)) => {
                match form.key(key) {
                    Done::Open => self.over = Some(Over::Form(form)),
                    Done::Closed => {
                        self.drafts.insert(form.draft.clone(), form.values());
                    }
                    Done::Sent => self.send(form),
                }
                return;
            }
            Some(Over::Confirm(confirm)) => {
                match key.code {
                    KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.act(confirm.request, &confirm.key),
                    KeyCode::Char('n' | 'N') | KeyCode::Esc => {}
                    _ => self.over = Some(Over::Confirm(confirm)),
                }
                return;
            }
            Some(Over::Keys(offset)) => {
                let offset = match key.code {
                    KeyCode::Esc | KeyCode::Char('?' | 'q') => return,
                    KeyCode::Up => offset.saturating_sub(1),
                    KeyCode::Down => offset.saturating_add(1),
                    KeyCode::PageUp => offset.saturating_sub(10),
                    KeyCode::PageDown => offset.saturating_add(10),
                    KeyCode::Home => 0,
                    _ => offset,
                };
                self.over = Some(Over::Keys(offset));
                return;
            }
            None => {}
        }
        if pages::key(self, key) {
            return;
        }
        match key.code {
            KeyCode::Tab => self.page = Page::ALL[(self.page.index() + 1) % Page::ALL.len()],
            KeyCode::BackTab => self.page = Page::ALL[(self.page.index() + Page::ALL.len() - 1) % Page::ALL.len()],
            KeyCode::F(n) if (1..=8).contains(&n) => self.page = Page::ALL[n as usize - 1],
            KeyCode::Char(c @ '1'..='9') => {
                let n = c as usize - '1' as usize;
                if let Some(id) = self.model.rows().get(n).map(|row| row.id) {
                    pages::servers::open(self, id);
                }
            }
            KeyCode::Char('x') => self.ips = !self.ips,
            KeyCode::Char('?') => self.over = Some(Over::Keys(0)),
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            _ => {}
        }
    }

    /// A form opened, what was typed into it before put back.
    pub(crate) fn open_form(&mut self, mut form: Form) {
        if let Some(values) = self.drafts.get(&form.draft) {
            form.restore(values);
        }
        self.over = Some(Over::Form(form));
    }

    /// A question asked first: on a yes, `request` goes, its answer under `key`.
    pub(crate) fn confirm(&mut self, question: String, request: Request, key: &str) {
        self.over = Some(Over::Confirm(Confirm { question, request, key: key.to_owned() }));
    }

    /// A form sent: what it does, its typed values kept until it's done.
    fn send(&mut self, form: Form) {
        if self.in_flight.contains(&form.draft) {
            self.said = Some((false, "Still waiting for Huragok's answer to the last one: it goes once that's in.".into()));
            self.over = Some(Over::Form(form));
            return;
        }
        let draft = form.draft.clone();
        self.drafts.insert(draft.clone(), form.values());
        let Some((request, key)) = pages::sent(self, &form) else { return };
        self.in_flight.insert(draft.clone());
        self.answers.remove(&key);
        self.ask(request, Asked::Act { key, draft: Some(draft) });
    }

    // ---- drawing -------------------------------------------------------------------------------------------------

    /// The whole screen at `now`.
    pub fn draw(&mut self, frame: &mut Frame, now: f64) {
        let area = frame.area();
        if self.booting() {
            boot::draw(self, frame, area, now);
            return;
        }
        let help = self.help_lines(area.width);
        let [top, tabs, rule, body, below, said, keys] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(help.len() as u16),
        ])
        .areas(area);
        self.body_height = body.height as usize;
        self.draw_top(frame, top);
        self.draw_tabs(frame, tabs);
        let line = "─".repeat(area.width as usize);
        frame.render_widget(Paragraph::new(Line::styled(line.clone(), ui::dim())), rule);
        frame.render_widget(Paragraph::new(Line::styled(line, ui::dim())), below);
        if !self.not_answering(frame, body) {
            pages::draw(self, frame, body);
        }
        if let Some((ok, text)) = &self.said {
            let text = text::lines(text).join(" · ");
            frame.render_widget(Paragraph::new(Line::styled(format!(" {text}"), ui::answer(*ok))), said);
        }
        frame.render_widget(Paragraph::new(help), keys);
        match &self.over {
            Some(Over::Form(form)) => form.draw(frame, area),
            Some(Over::Confirm(confirm)) => confirm.draw(frame, area),
            Some(Over::Keys(offset)) => {
                let offset = *offset;
                let most = self.draw_keys(frame, area, offset);
                if offset > most {
                    self.over = Some(Over::Keys(most));
                }
            }
            None => {}
        }
    }

    /// The mood line: the Superintendent's face and words, as the service says them; or how it stands with it.
    fn draw_top(&self, frame: &mut Frame, area: Rect) {
        let line = match (&self.model.connection, &self.model.snapshot) {
            (Connection::Up, Some(snapshot)) => {
                let mood = self.shown(&snapshot.status.mood);
                Line::from(vec![Span::styled(format!(" {mood}"), ui::bold())])
            }
            (Connection::Up, None) | (Connection::Connecting, _) => Line::styled(" [o_o] Reaching Huragok…", ui::dim()),
            (Connection::Starting, _) => Line::styled(" [o_o] Starting Huragok…", ui::tint(lore::Colour::Cyan)),
            (Connection::NotRunning, _) => Line::styled(" [   ] Huragok isn't running", ui::look()),
            (Connection::Lost(_), _) => Line::styled(" [   ] Huragok isn't answering", ui::look()),
        };
        frame.render_widget(Paragraph::new(line), area);
    }

    /// The pages, the one shown picked, the Alerts tab with its unseen count; the level at the end, and what it's
    /// about where there's room. Shorter titles in a narrow terminal, so the level always shows.
    fn draw_tabs(&self, frame: &mut Frame, area: Rect) {
        let (level, about) = self.alerts.level(self.now, self.model.rows(), self.model.up());
        let unseen = self.alerts.unseen();
        let titled = |short: bool| -> Vec<String> {
            Page::ALL
                .iter()
                .map(|page| {
                    let title = if short { page.short() } else { page.title() };
                    match page {
                        Page::Alerts if unseen > 0 => format!(" {title} ({unseen}) "),
                        _ => format!(" {title} "),
                    }
                })
                .collect()
        };
        let room = area.width as usize;
        let wide = |titles: &[String]| 1 + titles.iter().map(|t| t.chars().count()).sum::<usize>() + 4 + level.word().chars().count();
        let mut titles = titled(false);
        if wide(&titles) > room {
            titles = titled(true);
        }
        let mut spans: Vec<Span> = vec![Span::raw(" ")];
        for (page, title) in Page::ALL.into_iter().zip(titles) {
            let style = if page == self.page {
                ui::picked()
            } else if page == Page::Alerts && self.alerts.unseen() > 0 {
                ui::bad().add_modifier(ratatui::style::Modifier::BOLD)
            } else {
                ratatui::style::Style::new()
            };
            spans.push(Span::styled(title, style));
        }
        let style = match level {
            Level::Alert => ui::bad(),
            Level::LookHere => ui::look(),
            Level::Clear => ui::good(),
        };
        spans.push(Span::raw("  "));
        spans.push(Span::styled(format!("● {}", level.word()), style.add_modifier(ratatui::style::Modifier::BOLD)));
        if !about.is_empty() {
            spans.push(Span::styled(format!(" {}", self.shown(&about)), ui::dim()));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    /// Said plainly when the service doesn't answer, with what to do about it; the console keeps trying. True when it
    /// was said (the log and the alerts still show what they had).
    fn not_answering(&self, frame: &mut Frame, area: Rect) -> bool {
        if matches!(self.page, Page::Log | Page::Alerts) {
            return false;
        }
        let (text, can_start) = match &self.model.connection {
            Connection::Up if self.model.snapshot.is_some() => return false,
            Connection::Up | Connection::Connecting => ("Reaching Huragok…".to_owned(), false),
            Connection::Starting => ("Starting Huragok…".to_owned(), false),
            Connection::NotRunning => {
                (format!("Huragok isn't running (data folder {}). Servers it started keep running, unwatched.", text::clean(&self.data)), true)
            }
            Connection::Lost(why) => (format!("Huragok isn't answering: {}", text::clean(why)), true),
        };
        let mut lines = vec![Line::raw(""), Line::styled(format!(" {text}"), ui::look())];
        if can_start {
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![Span::raw(" The console keeps trying. "), Span::styled("s", ui::bold()), Span::raw(": start Huragok.")]));
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
        true
    }

    /// The help line: this page's keys, a word each, then every page's; as many lines as it takes at this width.
    fn help_lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut entries: Vec<(&str, &str)> = pages::keys(self.page).iter().map(|(key, word, _)| (*key, *word)).collect();
        entries.extend([("Tab", "page"), ("1-9", "server"), ("x", "IPs"), ("?", "keys"), ("q", "quit")]);
        let mut lines: Vec<Line> = Vec::new();
        let mut spans: Vec<Span> = vec![Span::raw(" ")];
        let mut used = 1;
        for (key, word) in entries {
            let size = key.chars().count() + word.chars().count() + 3;
            if used + size > width as usize && used > 1 {
                lines.push(Line::from(std::mem::take(&mut spans)));
                spans.push(Span::raw(" "));
                used = 1;
            }
            spans.push(Span::styled(key.to_owned(), ui::bold()));
            spans.push(Span::styled(format!(" {word}  "), ui::dim()));
            used += size;
        }
        lines.push(Line::from(spans));
        lines.truncate(3);
        lines
    }

    /// Every key, every page's: the `?` page, scrolled `offset` lines; how far it can scroll.
    fn draw_keys(&self, frame: &mut Frame, area: Rect, offset: u16) -> u16 {
        let mut lines: Vec<Line> = vec![Line::styled("Everywhere", ui::bold())];
        let row = |key: &str, does: &str| Line::from(vec![Span::styled(format!("  {key:<10} "), ui::bold()), Span::raw(does.to_owned())]);
        for (key, _, does) in GLOBAL_KEYS {
            lines.push(row(key, does));
        }
        for page in Page::ALL {
            let keys = pages::keys(page);
            if keys.is_empty() {
                continue;
            }
            lines.push(Line::raw(""));
            lines.push(Line::styled(page.title().to_owned(), ui::bold()));
            for (key, _, does) in keys {
                lines.push(row(key, does));
            }
        }
        let rect = Rect { x: area.x + 1, y: area.y, width: area.width.saturating_sub(2), height: area.height };
        let inner = rect.width.saturating_sub(4).max(1) as usize;
        let total: usize = lines.iter().map(|line| line.width().max(1).div_ceil(inner)).sum();
        let most = (total as u16).saturating_sub(rect.height.saturating_sub(2));
        let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
        let offset = offset.min(most);
        frame.render_widget(Clear, rect);
        let title = Span::styled(" Every key · Up and Down scroll · Esc closes ", ui::bold());
        let block = Block::default().borders(Borders::ALL).title(title).padding(ratatui::widgets::Padding::horizontal(1));
        frame.render_widget(paragraph.block(block).scroll((offset, 0)), rect);
        most
    }
}

/// What an answer says: done or not, and its words (each server's answer a line of its own).
pub(crate) fn said(reply: &Result<Reply, String>) -> (bool, String) {
    match reply {
        Ok(reply) => {
            let text = if reply.answers.is_empty() {
                reply.message.clone()
            } else {
                reply.answers.iter().map(|a| format!("{}: {}", a.server, a.message)).collect::<Vec<_>>().join("\n")
            };
            (reply.ok, text)
        }
        Err(why) => (false, why.clone()),
    }
}
