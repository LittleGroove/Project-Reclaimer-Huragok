//! The Superintendent's face: drawn from its eight text faces as coloured lamps (as picked), its live
//! reactions to what happens (priority, the lockout, the hold), blinks, and the red pulse of an alarm. The mood line
//! shows the mood ("the worst thing going on wins", the lore's) until something happens; a reaction takes the face for
//! as long as it holds, then the mood comes back.
//!
//! Every decision here is a pure function of the clock passed in, so a given moment always looks the same and the
//! tests can step through it. Behaviour from ONI RCON's spec, `design/oni-rcon/01` §10 (the priority rule, the 1.2 s
//! lockout, the hold, dropped never queued); the faces and words are the lore's.

use eframe::egui::{self, Color32, Response, RichText, Sense, Ui, WidgetInfo};
use lore::Face;

use crate::art::{self, Paint, Style};
use crate::theme::{FaceLook, Happened, Reaction, Theme, reaction};

/// A reaction showing: how the face takes it, when it began, and what happened in plain words.
#[derive(Clone, Debug, PartialEq)]
pub struct Showing {
    /// How the face takes it.
    pub reaction: Reaction,
    /// When it began (the window's clock, seconds).
    pub at: f64,
    /// What happened: `Bravo joined Big Team`.
    pub what: String,
}

/// The face's reactions: at most one showing; a new one takes the face only by the priority rule.
#[derive(Clone, Debug, Default)]
pub struct Reactions {
    showing: Option<Showing>,
    /// How many were dropped (lower than what showed, or too soon after it): never queued.
    pub dropped: u64,
}

impl Reactions {
    /// Offers what happened at `now`: taken (true) when nothing holds the face, when it's higher than what holds it,
    /// or the same and at least the lockout later; otherwise dropped.
    pub fn offer(&mut self, theme: &Theme, what: Happened, words: impl Into<String>, now: f64) -> bool {
        let next = reaction(what);
        if let Some(current) = self.holding(now) {
            let lower = next.priority < current.reaction.priority;
            let too_soon = next.priority == current.reaction.priority && now - current.at < theme.time.lockout;
            if lower || too_soon {
                self.dropped += 1;
                return false;
            }
        }
        self.showing = Some(Showing { reaction: next, at: now, what: words.into() });
        true
    }

    /// What holds the face at `now`, if anything.
    pub fn holding(&self, now: f64) -> Option<&Showing> {
        self.showing.as_ref().filter(|s| now >= s.at && now < s.at + s.reaction.hold)
    }

    /// How red the face is at `now` (0 to 1): an alarm pulses from full, swinging once every
    /// [`crate::theme::Timing::alarm_period`].
    pub fn alarm(&self, theme: &Theme, now: f64) -> f32 {
        match self.holding(now) {
            Some(s) if s.reaction.alarm => alarm_at(theme, now - s.at),
            _ => 0.0,
        }
    }

    /// The boot ended at `now` (L2): a reaction that came while it played (the face was behind it) holds from now.
    pub fn hold_until(&mut self, now: f64) {
        if let Some(showing) = &mut self.showing {
            showing.at = showing.at.max(now);
        }
    }

    /// Everything let go (the service lost: what showed no longer stands).
    pub fn clear(&mut self) {
        self.showing = None;
    }
}

/// An alarm's red, `since` seconds after it began.
pub fn alarm_at(theme: &Theme, since: f64) -> f32 {
    (0.5 + 0.5 * (std::f64::consts::TAU * since / theme.time.alarm_period).cos()) as f32
}

/// Whether open eyes are shut at `now`: one blink in each window of [`crate::theme::Timing::blink_every`] seconds, at
/// a moment the window's number picks, never near its edges.
pub fn blinking(theme: &Theme, now: f64) -> bool {
    let start = blink_start(theme, (now / theme.time.blink_every).floor());
    now >= start && now < start + theme.time.blink_for
}

/// When the blink in window number `window` starts.
fn blink_start(theme: &Theme, window: f64) -> f64 {
    let every = theme.time.blink_every;
    let mut bits = art::Bits::of(&format!("blink {window}"));
    let room = (every - 0.8 - theme.time.blink_for).max(0.0);
    window * every + 0.4 + (bits.draw() % 1000) as f64 / 1000.0 * room
}

/// Seconds until the eyes next shut or open (so the window draws then, and not in between).
pub fn until_blink(theme: &Theme, now: f64) -> f64 {
    let window = (now / theme.time.blink_every).floor();
    let start = blink_start(theme, window);
    let next = if now < start {
        start
    } else if now < start + theme.time.blink_for {
        start + theme.time.blink_for
    } else {
        blink_start(theme, window + 1.0)
    };
    (next - now).max(0.0)
}

/// How a face is painted at `px` points a cell: its look, its mood's colour (or amber), flushed red by `alarm`.
pub fn paint(theme: &Theme, face: Face, px: f32, alarm: f32) -> Paint {
    // An eighth at a time: a pulse is a handful of pictures, each made once
    let alarm = (alarm * 8.0).round() / 8.0;
    let style = if theme.face.look == FaceLook::Lamps { Style::Lamps } else { Style::Blocks };
    let mut paint = Paint::of(style, px, theme.face.glow, theme.face_colour(face), theme.sky, theme.sunken);
    if face == Face::Off {
        paint = paint.flushed(theme.grey, 0.7);
    }
    if alarm > 0.0 {
        paint = paint.flushed(theme.red, alarm * 0.7);
        paint.glow = paint.glow.max(alarm * 1.4);
    }
    paint
}

/// One face as a widget of its own size, read by a screen reader (and the tests) as its text face, `[^_^]`.
pub fn show(ui: &mut Ui, theme: &Theme, face: Face, px: f32, blink: bool, alarm: f32) -> Response {
    let response = picture(ui, theme, face, px, blink, alarm);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, face.glyph()));
    response
}

/// One face as a widget with nothing for a screen reader of its own (what it's part of reads it out): the host's
/// own picture for it if one is kept (D40, P43), else the lamps (or the theme's look).
pub fn picture(ui: &mut Ui, theme: &Theme, face: Face, px: f32, blink: bool, alarm: f32) -> Response {
    if theme.face.look == FaceLook::Text {
        let text = RichText::new(face.glyph()).font(theme.mono(px * 9.0)).color(theme.face_colour(face));
        return ui.label(text);
    }
    let grid = art::face(face, blink);
    let paint = paint(theme, face, px, alarm);
    match art::host_image(ui.ctx(), art::face_slot(face)) {
        Some(own) => {
            let ppp = ui.ctx().pixels_per_point();
            let (rect, response) = ui.allocate_exact_size(paint.size(&grid, ppp), Sense::hover());
            art::draw_picture(ui, &own, rect, art::mix(Color32::WHITE, theme.red, alarm * 0.7));
            response
        }
        None => art::widget(ui, &grid, &paint, Sense::hover()),
    }
}

/// A face painted at `at` (no widget), for signs drawn by hand (toasts), in `colour` if given.
pub fn paint_at(ui: &Ui, theme: &Theme, face: Face, at: egui::Pos2, px: f32, colour: Option<Color32>) -> egui::Rect {
    let mut paint = paint(theme, face, px, 0.0);
    if let Some(colour) = colour {
        let style = paint.style;
        paint = Paint::of(style, px, theme.face.glow, colour, theme.sky, theme.sunken);
    }
    let grid = art::face(face, false);
    if let Some(own) = art::host_image(ui.ctx(), art::face_slot(face)) {
        let rect = egui::Rect::from_min_size(at, paint.size(&grid, ui.ctx().pixels_per_point()));
        art::draw_picture(ui, &own, rect, Color32::WHITE);
        return rect;
    }
    art::draw(ui, &grid, at, &paint)
}

/// The lore's face for its glyph (`[^_^]`), as the service writes it.
pub fn from_glyph(glyph: &str) -> Option<Face> {
    lore::FACES.into_iter().find(|face| face.glyph() == glyph.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::current;

    #[test]
    fn higher_interrupts_equal_waits_out_the_lockout_and_lower_is_dropped_never_queued() {
        let theme = current();
        let mut face = Reactions::default();
        assert!(face.offer(theme, Happened::Join, "Bravo joined Big Team", 2.0));
        // A second join 0.6 s later: same priority, inside the 1.2 s lockout
        assert!(!face.offer(theme, Happened::Join, "Kilo joined Snipers", 2.6));
        assert_eq!(face.holding(2.7).unwrap().what, "Bravo joined Big Team");
        // A mute 2 s later: same priority, past the lockout, replaces it
        assert!(face.offer(theme, Happened::Mute, "Vergil muted Echo", 4.0));
        // A call for staff: highest, interrupts at once, and pulses red from full
        assert!(face.offer(theme, Happened::Call, "Delta asked for staff", 5.0));
        assert!((face.alarm(theme, 5.0) - 1.0).abs() < 1e-6);
        assert!(face.alarm(theme, 5.4) < 0.01, "the pulse at its low");
        // A ban under the alarm is lower: dropped
        assert!(!face.offer(theme, Happened::Ban, "Vergil banned Foxtrot", 6.0));
        assert_eq!(face.dropped, 2);
        // The alarm's 6 s run out: back to the mood, and nothing dropped comes back
        assert!(face.holding(10.9).is_some());
        assert!(face.holding(11.0).is_none());
        assert_eq!(face.alarm(theme, 11.5), 0.0);
        // Once nothing holds, anything takes it
        assert!(face.offer(theme, Happened::Join, "Lima joined Swat", 11.5));
    }

    #[test]
    fn a_blink_is_a_fifth_of_a_second_once_every_few_and_always_the_same_at_the_same_moment() {
        let theme = current();
        let shut: Vec<bool> = (0..5500).map(|ms| blinking(theme, 100.0 * 5.5 + ms as f64 / 1000.0)).collect();
        let closed = shut.iter().filter(|s| **s).count();
        assert!((190..=210).contains(&closed), "{closed} ms shut");
        assert_eq!(blinking(theme, 1234.5), blinking(theme, 1234.5));
        // The window is woken as the eyes shut and as they open, never more often
        let mut now = 550.0;
        let mut changes = 0;
        while now < 561.0 {
            let was = blinking(theme, now);
            now += until_blink(theme, now) + 1e-6;
            if now < 561.0 && blinking(theme, now) != was {
                changes += 1;
            }
        }
        assert_eq!(changes, 4, "two blinks in 11 s, each shutting and opening");
    }

    #[test]
    fn faces_are_known_by_their_glyph() {
        assert_eq!(from_glyph("[^_^]"), Some(Face::Happy));
        assert_eq!(from_glyph("[   ]"), Some(Face::Off));
        assert_eq!(from_glyph("[x_x]"), None);
    }
}
