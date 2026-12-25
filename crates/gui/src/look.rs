//! The window's colours by meaning, from the theme ([`crate::theme::current`]): the parts wear their own colours
//! (Huragok violet, the Superintendent amber, Vergil sky), and what a line is about wears the VISR's (01): green
//! friendly, red hostile, yellow look here, cyan players and moderation, magenta restarts and countdowns. Nothing here
//! names a colour of its own: a change to the look is a change to `theme.rs`.

use eframe::egui::{Color32, Visuals};
use lore::{Colour, Part};
use service::feed::EventLine;
use service::output::Tone;

use crate::theme::CURRENT;

/// A lore colour on the screen.
pub const fn colour(colour: Colour) -> Color32 {
    CURRENT.visr(colour)
}

/// Ordinary text.
pub const TEXT: Color32 = CURRENT.text;
/// Text that matters less: times, details.
pub const DIM: Color32 = CURRENT.dim;

/// A part's own colour.
pub const fn part_colour(part: Part) -> Color32 {
    colour(part.persona().colour)
}

/// The part a tag names (`SUPT`); Huragok's for one it doesn't know.
pub fn part_of(tag: &str) -> Part {
    Part::from_tag(tag).unwrap_or(Part::Huragok)
}

/// An event's colour: its level when it's a warning or worse; otherwise what kind of line it is, as Huragok wrote
/// it. Never the words in it: a player called `FAILED` or `Crashed` can't colour a line (the Python version took
/// the players' names out before reading the words, `test_lines_are_coloured_by_huragoks_words_not_a_players_name`;
/// here the words are never read).
pub fn event_colour(event: &EventLine) -> Color32 {
    match event.level.as_str() {
        "error" => return colour(Colour::Red),
        "warning" => return colour(Colour::Yellow),
        _ => {}
    }
    let kind = event.kind.as_str();
    match kind {
        "start" | "service.start" => colour(Colour::Green),
        "crash" | "faulted" | "faulted.report" => colour(Colour::Red),
        "restart" | "stop" | "service.stop" | "countdown" => colour(Colour::Magenta),
        _ if event.part == "VRGL" => colour(Colour::Cyan),
        "request" => colour(Colour::Magenta),
        _ => TEXT,
    }
}

/// A console line's colour, by what the log reader made of it.
pub const fn tone_colour(tone: Tone) -> Color32 {
    match tone {
        Tone::Plain => TEXT,
        Tone::Start => Color32::WHITE,
        Tone::Good => colour(Colour::Green),
        Tone::Bad => colour(Colour::Red),
        Tone::Warn => colour(Colour::Yellow),
        Tone::Busy => colour(Colour::Magenta),
    }
}

/// A server's phase word's colour (`running`, `backoff`…).
pub fn phase_colour(phase: &str) -> Color32 {
    CURRENT.phase(phase)
}

/// The window's visuals in the theme, the page's part as the accent.
pub fn visuals(accent: Color32) -> Visuals {
    CURRENT.visuals(accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(part: &str, level: &str, kind: &str, text: &str) -> EventLine {
        EventLine { part: part.into(), level: level.into(), kind: kind.into(), text: text.into(), ..EventLine::default() }
    }

    #[test]
    fn lines_are_coloured_by_huragoks_own_kind_never_by_their_words() {
        assert_eq!(event_colour(&event("SUPT", "info", "start", "started")), colour(Colour::Green));
        assert_eq!(event_colour(&event("SUPT", "info", "crash", "exited after 1h")), colour(Colour::Red));
        assert_eq!(event_colour(&event("SUPT", "info", "restart", "daily restart")), colour(Colour::Magenta));
        assert_eq!(event_colour(&event("SUPT", "warning", "log", "all fine")), colour(Colour::Yellow), "its level first");
        assert_eq!(event_colour(&event("HRGK", "error", "log", "x")), colour(Colour::Red));
        assert_eq!(event_colour(&event("VRGL", "info", "mute", "Crashed 11111111 muted")), colour(Colour::Cyan));
        // A player called FAILED or Crashed: their name is never read (the Python version read the words, and took
        // out only the names of players on now)
        assert_eq!(event_colour(&event("VRGL", "info", "moderation", "FAILED 1a2b3c4d left")), colour(Colour::Cyan));
        assert_eq!(event_colour(&event("SUPT", "info", "log", "[Alpha] FAILED crashed restart")), TEXT);
    }

    #[test]
    fn console_lines_wear_what_the_log_reader_made_of_them() {
        assert_eq!(tone_colour(Tone::Bad), colour(Colour::Red));
        assert_eq!(tone_colour(Tone::Good), colour(Colour::Green));
        assert_eq!(tone_colour(Tone::Plain), TEXT);
        assert_eq!(phase_colour("faulted"), colour(Colour::Red));
        assert_eq!(phase_colour("idle"), colour(Colour::Gray));
        assert_eq!(part_colour(part_of("VRGL")), colour(Colour::Sky));
        assert_eq!(part_of("????"), Part::Huragok);
    }
}
