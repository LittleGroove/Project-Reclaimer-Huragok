//! Discord: where the bot stands (on or off, signing in, online in its Discord), what Discord refused and what's
//! wrong with its settings, its channels and what posts in each, the servers' feeds, the invite link. Switched on and
//! off here (off asked first); its token, its claim code and where it posts are set in the window or with `huragok
//! discord`. The token itself is never sent to the console: only whether one is set.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use service::ipc::Request;

use crate::ui;
use crate::{Asked, Console};

/// The page's keys.
pub const KEYS: super::Keys = &[("o", "on/off", "switch the bot on or off (off asks first)")];

/// How often the bot's view is read again while the page shows.
const EVERY: f64 = 3.0;

/// What the Discord page has.
#[derive(Debug, Default)]
pub struct State {
    /// The bot as last read.
    pub view: Option<service::ipc::DiscordView>,
    /// When it's read again.
    pub next: f64,
    /// Lines scrolled past.
    pub offset: u16,
}

pub(crate) fn due(console: &mut Console, now: f64) {
    if now >= console.discord.next && !console.pending(&Asked::Discord) {
        console.discord.next = now + EVERY;
        console.ask(Request::Discord, Asked::Discord);
    }
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Up => console.discord.offset = console.discord.offset.saturating_sub(1),
        KeyCode::Down => console.discord.offset = console.discord.offset.saturating_add(1),
        KeyCode::PageUp => console.discord.offset = console.discord.offset.saturating_sub(10),
        KeyCode::PageDown => console.discord.offset = console.discord.offset.saturating_add(10),
        KeyCode::Home => console.discord.offset = 0,
        KeyCode::Char('o') => {
            let Some(view) = &console.discord.view else { return false };
            if view.mode == "bot" {
                console.confirm("Switch the Discord bot off? It stops answering and posting until it's on again.".into(), Request::DiscordSwitch { on: false }, "discord");
            } else {
                console.act(Request::DiscordSwitch { on: true }, "discord");
            }
        }
        _ => return false,
    }
    true
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let Some(view) = console.discord.view.clone() else {
        frame.render_widget(Paragraph::new(Line::styled(" Reading the bot…", ui::dim())), area);
        return;
    };
    let c: &Console = console;
    let mut lines: Vec<Line> = Vec::new();
    let (state, style) = match (view.mode.as_str(), view.online) {
        ("bot", true) => (format!("online in {}", if view.guild.is_empty() { "its Discord".to_owned() } else { c.shown(&view.guild) }), ui::good()),
        ("bot", false) => (c.shown(&view.phase), ui::look()),
        _ => ("off".to_owned(), ui::dim()),
    };
    lines.push(Line::from(vec![Span::styled(" The Discord bot: ", ui::bold()), Span::styled(state, style), Span::styled("  · o switches it on or off", ui::dim())]));
    let name = if view.bot.is_empty() { "-".to_owned() } else { c.shown(&view.bot) };
    lines.push(Line::styled(
        format!(
            " its name {name} · a token is {} · {} waiting to go · {} logins today",
            if view.has_token { "set" } else { "not set" },
            view.waiting,
            view.logins_today
        ),
        ui::dim(),
    ));
    if let Some(slow) = &view.slow {
        lines.push(Line::styled(format!(" Discord asked for a wait: {}", c.shown(slow)), ui::look()));
    }
    for blocked in &view.blocked {
        lines.push(Line::styled(format!(" ! refused: {}", c.shown(blocked)), ui::bad()));
    }
    for problem in &view.problems {
        lines.push(Line::styled(format!(" ! {}", c.shown(problem)), ui::look()));
    }
    if !view.invite.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::styled(" The link that invites it:", ui::bold()));
        lines.push(Line::raw(format!(" {}", c.shown(&view.invite))));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(" Channels", ui::bold()));
    if view.channels.is_empty() {
        lines.push(Line::styled(" none set", ui::dim()));
    }
    for channel in &view.channels {
        let name = if channel.name.is_empty() { c.shown(&channel.id) } else { format!("#{}", c.shown(&channel.name)) };
        let set = if channel.set { "" } else { " (falls back)" };
        let readers = if channel.readers.is_empty() { String::new() } else { format!(" · {}", c.shown(&channel.readers)) };
        let style = if channel.blocked.is_some() { ui::bad() } else { ratatui::style::Style::new() };
        lines.push(Line::styled(format!("  {:<12} {name}{set}{readers} · {} kinds", c.shown(&channel.key), channel.kinds.len()), style));
        if let Some(why) = &channel.blocked {
            lines.push(Line::styled(format!("    refused: {}", c.shown(why)), ui::bad()));
        }
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(" Each server's feed", ui::bold()));
    for row in c.model.rows() {
        let feed = view.feeds_by_id.iter().find(|(id, _, _)| *id == row.id);
        let said = match feed {
            Some((_, _, name)) if !name.is_empty() => format!("#{}", c.shown(name)),
            Some((_, id, _)) => c.shown(id),
            None => "off".to_owned(),
        };
        lines.push(Line::raw(format!("  {:<20} {said}", c.shown(&row.name))));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(" Its token, its claim code and where it posts: the window's Discord page, or `huragok discord`.", ui::dim()));
    if let Some((ok, text)) = c.answers.get("discord") {
        for line in crate::text::lines(text) {
            lines.push(Line::styled(format!(" {}", c.shown(&line)), ui::answer(*ok)));
        }
    }
    let most = (lines.len() as u16).saturating_sub(area.height);
    console.discord.offset = console.discord.offset.min(most);
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).scroll((console.discord.offset, 0)), area);
}
