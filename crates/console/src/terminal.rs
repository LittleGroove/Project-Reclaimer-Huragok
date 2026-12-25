//! The terminal around the console: raw mode and the alternate screen as it opens, both put back as it closes, on an
//! error, and on a panic too, so the terminal is never left broken. Keys are read with a short wait, so the screen
//! never waits on a key, and the console never waits on the service (its requests are on threads of their own).

use std::io::{IsTerminal, Stdout, Write, stdout};
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};

use service::DataFolder;

use crate::Console;
use crate::link::{ServiceLink, Starter};

/// How the console is opened.
pub struct Options {
    /// The data folder: the Huragok it's a console onto.
    pub data: DataFolder,
    /// Starts the service in the background (the program's own `ensure_running`).
    pub starter: Starter,
}

/// The terminal as the console found it, put back when this is dropped.
struct Screen;

/// Puts the terminal back: the main screen, the cursor shown, raw mode off. Each step whatever the one before did.
fn restore() {
    let mut out = stdout();
    // One at a time: a terminal without bracketed paste refuses that one, never the rest
    let _ = execute!(out, LeaveAlternateScreen, ratatui::crossterm::cursor::Show);
    let _ = execute!(out, DisableBracketedPaste);
    let _ = disable_raw_mode();
    let _ = out.flush();
}

impl Screen {
    fn enter() -> std::io::Result<Screen> {
        // A panic on this thread puts the terminal back before it's said (another thread's leaves the screen as it is:
        // the console goes on without it)
        let ours = std::thread::current().id();
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == ours {
                restore();
            }
            before(info);
        }));
        enable_raw_mode()?;
        let screen = Screen;
        // Cleared here, never with the terminal's own clear: that asks the terminal where its cursor is, and one that
        // doesn't answer within 2 s (a slow SSH link, a bare pseudo-terminal) would keep the console from opening
        execute!(stdout(), EnterAlternateScreen, Clear(ClearType::All))?;
        // A paste comes whole into a form where the terminal can say it's one (Windows' legacy console can't: typing
        // still works)
        let _ = execute!(stdout(), EnableBracketedPaste);
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

/// Opens the console in this terminal and returns once it's quit (q, Esc, Ctrl+C). Huragok keeps running.
pub fn run(options: Options) -> Result<(), String> {
    if !stdout().is_terminal() || !std::io::stdin().is_terminal() {
        return Err("`huragok console` needs a terminal to draw in: run it in one (over SSH too), not with its output piped".into());
    }
    let link = ServiceLink::new(options.data.clone(), options.starter);
    let mut console = Console::new(Box::new(link), &options.data.root().display().to_string());
    console.play_boot();
    let screen = Screen::enter().map_err(|error| format!("the terminal couldn't be set up for the console: {error}"))?;
    let result = run_in(&mut console);
    drop(screen);
    result
}

/// The console's loop: what came in, the screen drawn, a key read (or a short wait).
fn run_in(console: &mut Console) -> Result<(), String> {
    let mut terminal: Terminal<CrosstermBackend<Stdout>> =
        Terminal::new(CrosstermBackend::new(stdout())).map_err(|error| format!("the terminal couldn't be drawn in: {error}"))?;
    let started = Instant::now();
    loop {
        let now = started.elapsed().as_secs_f64();
        console.pump(now);
        terminal.draw(|frame| console.draw(frame, now)).map_err(|error| format!("the terminal couldn't be drawn in: {error}"))?;
        if console.quitting() {
            return Ok(());
        }
        let wait = Duration::from_secs_f64(console.wait());
        if event::poll(wait).map_err(|error| error.to_string())? {
            match event::read().map_err(|error| error.to_string())? {
                // Windows reports a key's release too: a press (or its repeat) is what's acted on
                Event::Key(key) if key.kind != KeyEventKind::Release => console.key(key, started.elapsed().as_secs_f64()),
                Event::Paste(text) => console.paste(&text),
                _ => {}
            }
        }
    }
}
