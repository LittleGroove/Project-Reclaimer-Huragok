//! Moderation, in five lists (Left and Right go between them): what's in force (each lifted, asked first), the
//! findings (each opened with the chat around it, marked seen), the word rules (Vergil's word rules on or off, each
//! rule's steps; its words only when it's opened), the banned names (a name banned, one lifted, asked first) and the
//! ledger. Making or changing a word rule is `huragok rules`.
//!
//! A banned name is lifted by the name as the service keeps it, never as it's drawn (the window's G8).

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Wrap};
use service::feed::Moderation;
use service::ipc::Request;

use crate::form::{Field, Form, Then};
use crate::text::address;
use crate::ui::{self, Scroll};
use crate::{Asked, Console};

/// The page's keys.
pub const KEYS: super::Keys = &[
    ("Left/Right", "list", "the next list: In force, Findings, Word rules, Banned names, Ledger"),
    ("l", "lift", "lift what's picked: in force, or a banned name (asks first)"),
    ("v", "seen", "mark the finding picked seen"),
    ("a", "all seen", "mark every finding seen (asks first)"),
    ("o", "rules on/off", "Vergil's word rules on or off, on every server (off asks first)"),
    ("b", "ban a name", "ban a name: whoever uses it is kicked as they join"),
];

/// The five lists.
pub const LISTS: [&str; 5] = ["In force", "Findings", "Word rules", "Banned names", "Ledger"];
/// Their names in a narrow terminal.
const SHORT: [&str; 5] = ["In force", "Findings", "Rules", "Names", "Ledger"];

/// How often the lists are read again while the page shows.
const EVERY: f64 = 5.0;

/// The setting that turns Vergil's word rules on and off.
pub const WORD_RULES_ON: &str = "automod.enabled";

/// What the Moderation page has open.
#[derive(Debug, Default)]
pub struct State {
    /// The list shown.
    pub list: usize,
    /// Each list's line picked.
    pub scrolls: [Scroll; 5],
    /// The lists as last read.
    pub lists: Option<Moderation>,
    /// When they're read again.
    pub next: f64,
    /// What's open under the list: a finding's number, or a word rule's id.
    pub open: Option<i64>,
}

/// What's due while the page shows: the lists, and Huragok's settings (whether the word rules are on).
pub(crate) fn due(console: &mut Console, now: f64) {
    if now >= console.moderation.next && !console.pending(&Asked::Moderation) {
        console.moderation.next = now + EVERY;
        console.ask(Request::Moderation, Asked::Moderation);
        if !console.pending(&Asked::Settings) {
            console.ask(Request::Settings, Asked::Settings);
        }
    }
}

/// Whether Vergil's word rules are on, as Huragok's settings say (none until they're read).
fn word_rules_on(console: &Console) -> Option<bool> {
    console.huragok.settings.iter().find(|setting| setting.key == WORD_RULES_ON).map(|setting| setting.value != "false")
}

fn length(console: &Console, list: usize) -> usize {
    let Some(lists) = &console.moderation.lists else { return 0 };
    match list {
        0 => lists.in_force.len(),
        1 => lists.findings.len(),
        2 => lists.rules.len(),
        3 => lists.names.len(),
        _ => lists.ledger.len(),
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let list = console.moderation.list;
    match key.code {
        KeyCode::Left | KeyCode::Right => {
            let step = if key.code == KeyCode::Right { 1 } else { LISTS.len() - 1 };
            console.moderation.list = (list + step) % LISTS.len();
            console.moderation.open = None;
            return true;
        }
        KeyCode::Esc if console.moderation.open.is_some() => {
            console.moderation.open = None;
            return true;
        }
        KeyCode::Char('o') => {
            word_rules_switch(console);
            return true;
        }
        KeyCode::Char('b') => {
            let fields = vec![Field::text("Name", "the name as it's written", ""), Field::text("Note", "kept beside it", "")];
            let form = Form::new("Ban a name", "Whoever uses it is kicked as they join, and whoever's on with it now.", fields, "Ban the name", Then::BanName, "banname");
            console.open_form(form);
            return true;
        }
        KeyCode::Char('a') if list == 1 => {
            let request = Request::ClearFindings { what: "all".into(), by: String::new() };
            console.confirm("Mark every finding seen?".into(), request, "moderation");
            return true;
        }
        _ => {}
    }
    let len = length(console, list);
    if console.moderation.scrolls[list].key(key.code, len, super::page_lines(console)) {
        return true;
    }
    let Some(lists) = console.moderation.lists.clone() else { return false };
    let picked = console.moderation.scrolls[list].selected;
    match (list, key.code) {
        (0, KeyCode::Char('l')) => {
            let Some(entry) = lists.in_force.get(picked) else { return false };
            let who = if entry.name.is_empty() { address(&entry.ip, console.ips) } else { console.shown(&entry.name) };
            let (request, question) = if entry.lift == "vpnrevoke" {
                (Request::Vpn { allow: false, target: entry.target.clone(), note: String::new(), by: String::new() }, format!("Take back {who}'s VPN allowance, on every server?"))
            } else {
                let what = match entry.lift.as_str() {
                    "unban" => format!("Lift the ban on {who}"),
                    "pardon" => format!("Let {who} back from their kick"),
                    _ => format!("Lift {who}'s mute"),
                };
                let request = Request::Moderate { what: entry.lift.clone(), player: entry.target.clone(), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false };
                (request, format!("{what}, on every server?"))
            };
            console.confirm(question, request, "moderation");
        }
        (1, KeyCode::Enter) | (2, KeyCode::Enter) => {
            let id = if list == 1 { lists.findings.get(picked).map(|f| f.id) } else { lists.rules.get(picked).map(|r| r.id) };
            console.moderation.open = if console.moderation.open == id { None } else { id };
        }
        (1, KeyCode::Char('v')) => {
            let Some(finding) = lists.findings.get(picked) else { return false };
            console.act(Request::ClearFindings { what: finding.id.to_string(), by: String::new() }, "moderation");
        }
        (3, KeyCode::Char('l')) => {
            let Some(name) = lists.names.get(picked) else { return false };
            let question = format!("Lift the banned name {}?", console.shown(&name.name));
            console.confirm(question, Request::NameLift { name: name.name.clone(), id: Some(name.id) }, "moderation");
        }
        _ => return false,
    }
    true
}

/// Vergil's word rules on, or off (asked first: nobody is muted, kicked or banned by them until they're on again).
fn word_rules_switch(console: &mut Console) {
    match word_rules_on(console) {
        None => console.said = Some((false, "Huragok's settings aren't read yet: try again in a moment.".into())),
        Some(true) => {
            let request = Request::Setting { key: WORD_RULES_ON.into(), value: Some("false".into()) };
            let question = "Turn Vergil's word rules off on every server? Nobody is muted, kicked or banned by them until they're on again.";
            console.confirm(question.into(), request, "moderation");
        }
        Some(false) => console.act(Request::Setting { key: WORD_RULES_ON.into(), value: Some("true".into()) }, "moderation"),
    }
}

/// A form sent: a name banned.
pub(crate) fn sent(_console: &mut Console, form: &Form) -> Option<(Request, String)> {
    let name = form.word("Name");
    if name.is_empty() {
        return None;
    }
    Some((Request::NameBan { name, note: form.word("Note") }, "moderation".into()))
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let lists = console.moderation.lists.clone().unwrap_or_default();
    let list = console.moderation.list;
    let review = lists.findings.iter().filter(|f| f.review && f.seen.is_none()).count();
    let on = word_rules_on(console);
    let counts = [
        lists.in_force.len().to_string(),
        if review > 0 { format!("{review} new") } else { lists.findings.len().to_string() },
        format!("{}, {}", lists.rules.len(), match on {
            Some(true) => "on",
            Some(false) => "OFF",
            None => "…",
        }),
        lists.names.len().to_string(),
        lists.ledger.len().to_string(),
    ];
    // In a narrow terminal, the shorter names
    let wide: usize = LISTS.iter().zip(&counts).map(|(name, count)| name.chars().count() + count.chars().count() + 6).sum();
    let names = if wide + 1 > area.width as usize { SHORT } else { LISTS };
    let mut spans: Vec<Span> = vec![Span::raw(" ")];
    for (i, name) in names.iter().enumerate() {
        let style = if i == list { ui::picked() } else { ratatui::style::Style::new() };
        spans.push(Span::styled(format!(" {name} ({}) ", counts[i]), style));
        spans.push(Span::styled("│", ui::dim()));
    }
    spans.pop();
    if console.moderation.lists.is_none() {
        spans.push(Span::styled("  reading…", ui::dim()));
    }
    let open = console.moderation.open;
    let [tabs, about, rest] = Layout::vertical([Constraint::Length(1), Constraint::Length(2), Constraint::Min(0)]).areas(area);
    frame.render_widget(Paragraph::new(Line::from(spans)), tabs);
    let about_line = match list {
        0 => "Bans, timed kicks, mutes and VPN allowances now, on every server. l lifts the one picked (asked first).",
        1 => "What Vergil noticed for staff to look at, newest first. Enter opens one with the chat around it; v marks it seen.",
        2 => "o turns Vergil's word rules on or off. Enter shows a rule's words. To make or change one: `huragok rules`.",
        3 => "Whoever uses one is kicked as they join. b bans a name; l lifts the one picked (asked first).",
        _ => "The newest 300 things done, by whom and why.",
    };
    frame.render_widget(Paragraph::new(Line::styled(format!(" {about_line}"), ui::dim())).wrap(Wrap { trim: false }), about);
    let len = length(console, list);
    let list_height = (len as u16 + 2).min(if open.is_some() { (rest.height / 2).max(4) } else { rest.height });
    let [table_area, below] = Layout::vertical([Constraint::Length(list_height), Constraint::Min(0)]).areas(rest);
    let mut scroll_copy = console.moderation.scrolls[list];
    let c: &Console = console;
    match list {
        0 => {
            let rows: Vec<Row> = lists
                .in_force
                .iter()
                .map(|entry| {
                    let kind = match (entry.kind.as_str(), entry.waiting) {
                        ("mute", true) => "MUTE (when back)".to_owned(),
                        ("vpn", _) => "VPN OK".to_owned(),
                        (kind, _) => kind.to_uppercase(),
                    };
                    let who = if entry.name.is_empty() { address(&entry.ip, c.ips) } else { c.shown(&entry.name) };
                    let until = match (entry.kind.as_str(), entry.until) {
                        ("vpn", _) => "through the VPN block".to_owned(),
                        (_, None) => "for good".to_owned(),
                        (_, Some(until)) => format!("until {}", c.when(until)),
                    };
                    let style = if entry.kind == "ban" { ui::bad() } else { ui::tint(lore::Colour::Cyan) };
                    Row::new(vec![Cell::from(Span::styled(kind, style)), Cell::from(who), Cell::from(c.shown(&entry.by)), Cell::from(until), Cell::from(c.shown(&entry.reason))])
                })
                .collect();
            let widths = [Constraint::Length(16), Constraint::Min(14), Constraint::Length(12), Constraint::Length(22), Constraint::Min(10)];
            ui::table(frame, table_area, &["What", "Who", "By", "Until", "Why"], rows, &widths, &mut scroll_copy, "Nothing is in force: no bans, kicks or mutes.");
        }
        1 => {
            let rows: Vec<Row> = lists
                .findings
                .iter()
                .map(|f| {
                    let seen = match f.seen {
                        Some(_) => Span::styled("seen", ui::dim()),
                        None if f.review => Span::styled("to review", ui::look()),
                        None => Span::raw(""),
                    };
                    Row::new(vec![Cell::from(format!("#{}", f.id)), Cell::from(c.when(f.time)), Cell::from(c.shown(&f.server)), Cell::from(c.shown(&f.title)), Cell::from(c.shown(&f.name)), Cell::from(seen)])
                })
                .collect();
            let widths = [Constraint::Length(6), Constraint::Length(16), Constraint::Length(14), Constraint::Min(16), Constraint::Min(10), Constraint::Length(9)];
            ui::table(frame, table_area, &["#", "When", "Server", "What", "About", ""], rows, &widths, &mut scroll_copy, "No findings.");
        }
        2 => {
            let rows: Vec<Row> = lists
                .rules
                .iter()
                .map(|rule| {
                    let steps = if rule.steps_text.is_empty() { rule.steps.join(", ") } else { rule.steps_text.clone() };
                    Row::new(vec![
                        Cell::from(c.shown(&rule.name)),
                        Cell::from(c.shown(&steps)),
                        Cell::from(rule.words.len().to_string()),
                        Cell::from(if rule.match_names { "yes" } else { "no" }),
                        Cell::from(rule.strikes.to_string()),
                    ])
                })
                .collect();
            let widths = [Constraint::Length(14), Constraint::Min(20), Constraint::Length(6), Constraint::Length(6), Constraint::Length(8)];
            ui::table(frame, table_area, &["Rule", "Each strike", "Words", "Names", "Strikes"], rows, &widths, &mut scroll_copy, "No word rules.");
        }
        3 => {
            let rows: Vec<Row> = lists.names.iter().map(|name| Row::new(vec![Cell::from(c.shown(&name.name)), Cell::from(c.shown(&name.by)), Cell::from(c.shown(&name.note))])).collect();
            let widths = [Constraint::Min(16), Constraint::Length(14), Constraint::Min(16)];
            ui::table(frame, table_area, &["Name", "By", "Note"], rows, &widths, &mut scroll_copy, "No banned names.");
        }
        _ => {
            let rows: Vec<Row> = lists
                .ledger
                .iter()
                .map(|row| {
                    let mut what = row.kind.clone();
                    if let Some(duration) = row.duration {
                        what.push_str(&format!(" {}", crate::text::span(duration.max(0) as u64)));
                    }
                    if row.dry_run {
                        what.push_str(" (dry run)");
                    }
                    let style = if row.ok { ratatui::style::Style::new() } else { ui::bad() };
                    Row::new(vec![
                        Cell::from(c.when(row.time)),
                        Cell::from(Span::styled(c.shown(&what), style)),
                        Cell::from(c.shown(&row.name)),
                        Cell::from(c.shown(&row.server)),
                        Cell::from(c.shown(&row.by)),
                        Cell::from(c.shown(&row.reason)),
                    ])
                })
                .collect();
            let widths = [Constraint::Length(16), Constraint::Length(14), Constraint::Min(12), Constraint::Length(12), Constraint::Length(12), Constraint::Min(10)];
            ui::table(frame, table_area, &["When", "What", "Who", "Server", "By", "Why"], rows, &widths, &mut scroll_copy, "Nothing done yet.");
        }
    }
    let details = match (list, open) {
        (1, Some(id)) => lists.findings.iter().find(|f| f.id == id).map(|f| finding_lines(console, f)),
        (2, Some(id)) => lists.rules.iter().find(|r| r.id == id).map(|rule| {
            vec![
                Line::styled(format!(" {}'s words", console.shown(&rule.name)), ui::bold()),
                Line::raw(format!(" {}", console.shown(&rule.words.join(", ")))),
                Line::styled(format!(" each strike: {}", console.shown(&rule.steps.join("; "))), ui::dim()),
            ]
        }),
        _ => None,
    };
    console.moderation.scrolls[list] = scroll_copy;
    let mut lines = details.unwrap_or_default();
    if let Some((ok, text)) = console.answers.get("moderation") {
        for line in crate::text::lines(text) {
            lines.push(Line::styled(format!(" {}", console.shown(&line)), ui::answer(*ok)));
        }
    }
    if !lines.is_empty() {
        let block = Block::default().borders(Borders::TOP).border_style(ui::dim());
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), below);
    }
}

/// A finding, open: what's behind it, who brought it, the chat around it and what's missing from it.
fn finding_lines(console: &Console, finding: &service::feed::FindingLine) -> Vec<Line<'static>> {
    let mut out = vec![Line::styled(format!(" #{} {}", finding.id, console.shown(&finding.title)), ui::bold())];
    if !finding.detail.is_empty() {
        out.push(Line::raw(format!(" {}", console.shown(&finding.detail))));
    }
    let by = if finding.by.is_empty() { String::new() } else { format!(" · brought by {}", console.shown(&finding.by)) };
    out.push(Line::styled(format!(" {} on {}{by}", console.when(finding.time), console.shown(&finding.server)), ui::dim()));
    if !finding.unverified.is_empty() {
        out.push(Line::styled(format!(" unverified: {}", console.shown(&finding.unverified)), ui::look()));
    }
    for line in &finding.evidence {
        let style = if line.at == "trigger" { ui::bold() } else { ui::dim() };
        out.push(Line::styled(format!("   {} [{}] {}: {}", console.clock(line.time), console.shown(&line.channel), console.shown(&line.name), console.shown(&line.text)), style));
    }
    for gap in &finding.gaps {
        out.push(Line::styled(format!(" ({})", console.shown(gap)), ui::dim()));
    }
    if !finding.acted.is_empty() {
        out.push(Line::raw(format!(" acted: {}", console.shown(&finding.acted))));
    }
    if let Some(seen) = finding.seen {
        out.push(Line::styled(format!(" seen {} by {}", console.when(seen), console.shown(&finding.seen_by)), ui::dim()));
    }
    out
}
