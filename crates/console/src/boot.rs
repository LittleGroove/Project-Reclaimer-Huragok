//! The console's boot: C's lines (picked 2026-12-03). The same check the window's boot runs
//! (`service::clearance`: what's checked, each line's state, the verdict and when each comes, at C's own pace,
//! `CONSOLE_FULL` and `CONSOLE_QUICK`), printed as lines with their bracket word (`[ ok ]`, `[ -- ]`, `[look]`,
//! `[FAIL]`), then the verdict in the Superintendent's words. This file only draws it; it decides nothing about it.
//!
//! The full boot prints Huragok's three parts first, a line each at the scenes' pace (no art: the host's pictures are
//! the window's); the quick one the check alone. Which plays is `window.boot` (`Request::Boot`; full until the service
//! says otherwise). It never holds anything back: the pages are there underneath, their servers already watched, and
//! any key skips it.

use lore::Part;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use service::clearance::{self, BootView, Check, Facts, Known, Mode, Said, Service, State};
use service::ipc::{Reply, Request};

use crate::link::Connection;
use crate::text::for_console;
use crate::{Asked, Console, ui};

/// Huragok's three parts in the order the full boot prints them (the window's scenes' order).
pub const PARTS: [Part; 3] = [Part::Huragok, Part::Superintendent, Part::Vergil];

/// How long the service's word on which boot plays is waited for before the full one plays on (the window's).
pub const DECIDE: f64 = 0.5;

/// One boot, playing: its check, and when it began on the console's clock.
#[derive(Clone, Debug)]
pub struct Boot {
    check: Check,
    began: f64,
}

impl Boot {
    /// A boot of `mode` (full or quick) beginning at `now`, at C's pace.
    pub fn new(mode: Mode, now: f64) -> Boot {
        let timing = if mode == Mode::Full { clearance::CONSOLE_FULL } else { clearance::CONSOLE_QUICK };
        Boot { check: Check::new(mode, timing), began: now }
    }

    /// Seconds into it at `now`.
    pub fn t(&self, now: f64) -> f64 {
        now - self.began
    }

    /// Its check.
    pub fn check(&self) -> &Check {
        &self.check
    }

    /// Whether it has ended at `now`.
    pub fn over(&self, now: f64) -> bool {
        self.t(now) >= self.check.ends()
    }
}

/// The boot as the console opens, and what's asked of the service for it.
#[derive(Debug, Default)]
pub struct Opening {
    /// A boot plays as the console next draws (the program's console; a test's when it asks).
    wanted: bool,
    /// The boot playing.
    pub boot: Option<Boot>,
    /// The service's word on the boot, once it came.
    pub view: Option<BootView>,
    /// `Request::Boot` asked, its answer awaited: when.
    asked: Option<f64>,
    /// Which boot plays is settled: the service's word came, or the wait for it ran out.
    decided: bool,
    /// How long the first answer took, ms.
    answered_in: Option<u64>,
    /// The start-up check's facts, or why there are none.
    facts: Option<Result<Facts, String>>,
    /// `Request::Clearance` asked.
    facts_asked: bool,
}

impl Opening {
    /// A boot plays as the console next draws.
    pub fn want(&mut self) {
        self.wanted = true;
    }
}

/// How the console stands with the service, as the check reads it.
fn service_of(connection: &Connection) -> Service {
    match connection {
        Connection::Up => Service::Up,
        Connection::Connecting => Service::Reaching,
        Connection::NotRunning | Connection::Starting => Service::Starting,
        Connection::Lost(why) => Service::Lost(why.clone()),
    }
}

/// The boot's part of a moment: started as the console opens, asked what it needs, told what's known; over once it
/// ends.
pub(crate) fn frame(console: &mut Console, now: f64) {
    if std::mem::take(&mut console.opening.wanted) {
        // The full boot until the service says otherwise (the everyday boot is the full one)
        console.opening.boot = Some(Boot::new(Mode::Full, now));
        console.opening.asked = Some(now);
        console.ask(Request::Boot { played: false }, Asked::Boot);
    }
    let Some(boot) = &console.opening.boot else { return };
    let t = boot.t(now);
    if !console.opening.decided && t > DECIDE {
        console.opening.decided = true;
    }
    if console.model.up() {
        if console.opening.asked.is_none() && console.opening.answered_in.is_none() {
            // Asked again now the service answers (it wasn't running as the console opened)
            console.opening.asked = Some(now);
            console.ask(Request::Boot { played: false }, Asked::Boot);
        }
        if !console.opening.facts_asked {
            console.opening.facts_asked = true;
            console.ask(Request::Clearance, Asked::Clearance);
        }
    }
    let service = service_of(&console.model.connection);
    let status = console.model.snapshot.as_ref().map(|snapshot| &snapshot.status);
    let facts = console.opening.facts.clone();
    let known = Known { service: &service, answered_in: console.opening.answered_in, status, facts: facts.as_ref(), version: env!("CARGO_PKG_VERSION") };
    if let Some(boot) = &mut console.opening.boot {
        let t = boot.t(now);
        boot.check.observe(t, &known);
        if boot.over(now) {
            console.opening.boot = None;
        }
    }
}

/// The service's word on the boot: the first time, it settles which boot plays (if it came soon enough).
pub(crate) fn answered_view(console: &mut Console, reply: Result<Reply, String>) {
    let now = console.now;
    let asked_at = console.opening.asked.take().unwrap_or(now);
    let Ok(Reply { boot: Some(view), .. }) = reply else { return };
    if console.opening.answered_in.is_none() {
        console.opening.answered_in = Some(((now - asked_at).max(0.0) * 1000.0).round() as u64);
    }
    let mode = Mode::named(&view.mode).unwrap_or_default();
    console.opening.view = Some(view);
    if std::mem::replace(&mut console.opening.decided, true) {
        return;
    }
    match mode {
        Mode::Full => {}
        Mode::Quick => console.opening.boot = Some(Boot::new(Mode::Quick, now)),
        Mode::Off => console.opening.boot = None,
    }
}

/// The start-up check's facts, or why there are none.
pub(crate) fn answered_facts(console: &mut Console, reply: Result<Reply, String>) {
    console.opening.facts = Some(match reply {
        Ok(Reply { clearance: Some(facts), .. }) => Ok(facts),
        Ok(reply) => Err(reply.message),
        Err(why) => Err(why),
    });
}

/// A line's bracket word, as wide as every other: `[ ok ]`, `[ -- ]`, `[look]`, `[FAIL]`, `[ .. ]` while it asks.
pub fn bracket(state: Option<State>) -> String {
    let word = state.map_or("..", State::word);
    format!("[{word:^4}]")
}

/// The boot at `now`, the whole screen: the banner, the parts (the full boot), the check's lines as each shows, the
/// verdict once it's come.
pub(crate) fn draw(console: &Console, frame: &mut Frame, area: Rect, now: f64) {
    let Some(boot) = &console.opening.boot else { return };
    let t = boot.t(now);
    let check = boot.check();
    let mut lines: Vec<Line> = vec![Line::raw("")];
    for row in lore::BANNER {
        lines.push(Line::styled(format!("  {row}"), ui::bold()));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(format!("  Huragok {}  ·  {}", env!("CARGO_PKG_VERSION"), lore::MOTTO), ui::dim()));
    lines.push(Line::raw(""));
    if let Some(starts) = check.timing().scenes(check.mode()) {
        for (i, part) in PARTS.iter().enumerate() {
            if t >= starts[i] {
                let persona = part.persona();
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    ui::part_tag(*part),
                    Span::styled(format!("  {:<15}", persona.name), ui::bold()),
                    Span::raw(persona.does.to_owned()),
                ]));
            }
        }
        if t >= starts[0] {
            lines.push(Line::raw(""));
        }
    }
    if t >= check.starts() {
        let notice = lore::notice_text(clearance::CHECKING).unwrap_or_default();
        lines.push(Line::from(vec![Span::styled(format!("  {notice} "), ui::look()), Span::raw(check.checking())]));
        lines.push(Line::raw(""));
        let shown: Vec<&clearance::Line> = check.lines().iter().enumerate().filter(|(i, _)| t >= check.shown(*i)).map(|(_, line)| line).collect();
        let width = shown.iter().map(|line| line.named().chars().count()).max().unwrap_or(0);
        for line in shown {
            let state = line.said.state();
            let style = state.map_or(ui::dim(), |state| ui::tint(state.colour()));
            let label = crate::text::clean(&line.named()).into_owned();
            let said = match &line.said {
                Said::Asking(text) | Said::Is(_, text) if line.core || line.id == "bot" || line.id == "warnings" => for_console(text),
                Said::Asking(text) | Said::Is(_, text) => crate::text::shown(text, console.ips),
            };
            let said_style = if state.is_none() { ui::dim() } else { ratatui::style::Style::new() };
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(bracket(state), style),
                Span::raw(format!(" {label:<width$}  ")),
                Span::styled(said, said_style),
            ]));
        }
    }
    if let Some(verdict) = check.verdict().filter(|verdict| t >= verdict.at) {
        let notice = lore::notice_text(verdict.outcome.notice()).unwrap_or_default();
        let style = ui::tint(verdict.outcome.colour());
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::styled(format!("  {} {notice} ", verdict.outcome.face().glyph()), style.add_modifier(ratatui::style::Modifier::BOLD)),
            Span::raw(for_console(&verdict.words)),
        ]));
    }
    // Printed as a terminal prints: past the screen's height, the oldest lines go off the top
    let room = area.height.saturating_sub(1) as usize;
    let skip = lines.len().saturating_sub(room);
    let lines: Vec<Line> = lines.into_iter().skip(skip).collect();
    frame.render_widget(Paragraph::new(lines), Rect { height: area.height.saturating_sub(1), ..area });
    let bottom = Rect { y: area.y + area.height.saturating_sub(1), height: 1.min(area.height), ..area };
    frame.render_widget(Paragraph::new(Line::styled("  Any key skips it · q quits", ui::dim())), bottom);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bracket_word_is_as_wide_as_the_others() {
        let words: Vec<String> = [None, Some(State::Fine), Some(State::Off), Some(State::Look), Some(State::Bad)].into_iter().map(bracket).collect();
        assert_eq!(words, ["[ .. ]", "[ ok ]", "[ -- ]", "[look]", "[FAIL]"]);
    }
}
