//! Sheets that aren't a window: every face in one style, and the face's live reactions over a few seconds.

use eframe::egui::{self, Align2, Color32, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use gui::face::Reactions;
use gui::theme::{Happened, reaction};
use lore::{FACES, Face};

use crate::mock::{self, FaceLook};
use gui::theme::Theme;

/// What each face means today, from the lore's mood ("the worst thing going on wins").
fn means(face: Face) -> &'static str {
    match face {
        Face::Happy => "servers up, players on",
        Face::Neutral => "a server is starting",
        Face::Bored => "servers up, nobody on",
        Face::Confused => "a countdown, a stop or a restart",
        Face::Sad => "a server crashed",
        Face::Angry => "a server is FAULTED, or has a mistake in its settings",
        Face::Sleeping => "every server is stopped",
        Face::Off => "Huragok isn't answering",
    }
}

fn name(face: Face) -> &'static str {
    match face {
        Face::Happy => "Happy",
        Face::Neutral => "Neutral",
        Face::Bored => "Bored",
        Face::Confused => "Confused",
        Face::Sad => "Sad",
        Face::Angry => "Angry",
        Face::Sleeping => "Sleeping",
        Face::Off => "Off",
    }
}

/// The eight faces in one style: big, then at the mood line's size and a row's, then blinking.
pub fn faces(ui: &mut Ui, theme: &Theme, look: FaceLook, title: &str, says: &str) {
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        mock::caption(ui, theme, title, says);
        ui.add_space(10.0);
        let big = 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for face in FACES {
                ui.vertical(|ui| {
                    ui.set_width(132.0);
                    mock::face(ui, theme, face, look, big, false, 0.0);
                    ui.label(RichText::new(face.glyph()).font(theme.mono(13.0)).color(theme.amber));
                    ui.label(RichText::new(name(face)).color(theme.text));
                    ui.label(RichText::new(means(face)).font(theme.body(11.0)).color(theme.dim));
                });
            }
        });
        ui.add_space(14.0);
        ui.label(RichText::new("The same faces at the sizes the window would use: the mood line (2 screen pixels a cell), then a server's row or a toast (1)").color(theme.dim));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for face in FACES {
                mock::face(ui, theme, face, look, if matches!(look, FaceLook::Led | FaceLook::MoodLamps) { 2.5 } else { 2.0 }, false, 0.0);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for face in FACES {
                mock::face(ui, theme, face, look, if matches!(look, FaceLook::Led | FaceLook::MoodLamps) { 1.5 } else { 1.0 }, false, 0.0);
            }
        });
        ui.add_space(14.0);
        ui.label(RichText::new("A blink (open eyes close for a fifth of a second every few seconds), and an alarm's red flush at its peak").color(theme.dim));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for face in [Face::Neutral, Face::Confused] {
                mock::face(ui, theme, face, look, 3.0, false, 0.0);
                mock::face(ui, theme, face, look, 3.0, true, 0.0);
                ui.add_space(16.0);
            }
            mock::face(ui, theme, Face::Confused, look, 3.0, false, 1.0);
            mock::face(ui, theme, Face::Angry, look, 3.0, false, 1.0);
        });
    });
}

// ---- reactions -----------------------------------------------------------------------------------------------------

/// Something that happened, and how the face takes it (the window's own table, `gui::theme::REACTIONS`).
pub struct Event {
    pub at: f64,
    pub face: Face,
    /// A notice's key in the lore (its words are the lore's, never new ones).
    pub notice: &'static str,
    pub what: &'static str,
    /// 1 low to 3 high.
    pub priority: u8,
    pub hold: f64,
    pub alarm: bool,
}

const HAPPENED: [(f64, Happened, &str); 5] = [
    (2.0, Happened::Join, "Bravo joined Big Team"),
    (2.6, Happened::Join, "Kilo joined Snipers"),
    (4.0, Happened::Mute, "Vergil muted Echo (rude, strike 1)"),
    (5.0, Happened::Call, "Delta asked for staff on Snipers"),
    (6.0, Happened::Ban, "Vergil banned Foxtrot (threats)"),
];

/// The twelve seconds' events, each as the window's theme takes it.
pub fn events() -> &'static [Event] {
    static EVENTS: std::sync::OnceLock<Vec<Event>> = std::sync::OnceLock::new();
    EVENTS.get_or_init(|| {
        HAPPENED
            .iter()
            .map(|(at, what, words)| {
                let r = reaction(*what);
                Event { at: *at, face: r.face, notice: r.notice, what: words, priority: r.priority, hold: r.hold, alarm: r.alarm }
            })
            .collect()
    })
}

/// What shows at `t`, and what was dropped by then (with why), as the window's own reactions decide it.
pub fn at_time(t: f64) -> (Option<&'static Event>, Vec<(&'static Event, &'static str)>) {
    let theme = gui::theme::current();
    let mut face = Reactions::default();
    let mut showing: Option<&'static Event> = None;
    let mut dropped = Vec::new();
    for (event, (_, what, words)) in events().iter().zip(HAPPENED).filter(|(e, _)| e.at <= t) {
        if face.offer(theme, what, words, event.at) {
            showing = Some(event);
        } else {
            let lower = showing.is_some_and(|s| event.priority < s.priority);
            dropped.push((event, if lower { "lower than what's showing" } else { "too soon after the last" }));
        }
    }
    let showing = showing.filter(|_| face.holding(t).is_some());
    (showing, dropped)
}

/// How red an alarm is at `t` (0 to 1).
pub fn alarm_at(event: &Event, t: f64) -> f32 {
    if !event.alarm {
        return 0.0;
    }
    gui::face::alarm_at(gui::theme::current(), t - event.at)
}

const FRAMES: [(f64, &str, &str); 8] = [
    (1.0, "IDLE", "the mood: the worst thing going on"),
    (2.3, "HOLDING", "a player joined: held 4 s"),
    (2.7, "LOCKOUT", "a 2nd join 0.6 s later is dropped (same priority, under 1.2 s)"),
    (4.3, "HOLDING", "a mute replaces it (same priority, 2 s later)"),
    (5.05, "ALARMED", "a call for staff: highest, interrupts; it pulses red"),
    (5.4, "ALARMED", "the pulse at its low"),
    (6.2, "LOCKOUT", "a ban (priority 2) is dropped under the alarm"),
    (11.5, "IDLE", "the alarm's 6 s are over: back to the mood"),
];

/// The face over twelve seconds of a busy evening.
/// `live`: the time now, in the browsing window, where the first frame plays the twelve seconds on a loop.
pub fn reactions(ui: &mut Ui, theme: &Theme, look: FaceLook, title: &str, live: Option<f64>) {
    let rest = Face::Happy;
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        mock::caption(ui, theme, title, "each reaction: its face, the lore's words for it, what happened; a bar for the time it holds");
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut frames = FRAMES;
            if let Some(now) = live {
                frames[0] = (now % 12.0, "NOW", "live: the twelve seconds on a loop");
            }
            for (t, state, note) in frames {
                let (showing, dropped) = at_time(t);
                let just_dropped = dropped.iter().rev().find(|(e, _)| t - e.at < 0.5);
                egui::Frame::new().fill(theme.raised).corner_radius(4).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    ui.set_width(124.0);
                    ui.set_min_height(300.0);
                    ui.vertical(|ui| {
                        let colour = match state {
                            "ALARMED" => theme.red,
                            "LOCKOUT" => theme.yellow,
                            "HOLDING" | "NOW" => theme.cyan,
                            _ => theme.green,
                        };
                        ui.label(RichText::new(state).font(theme.body(13.0)).color(colour).extra_letter_spacing(1.0));
                        ui.label(RichText::new(format!("t = {t:.2} s")).font(theme.mono(11.0)).color(theme.dim));
                        let (face_now, alarm) = match showing {
                            Some(e) => (e.face, alarm_at(e, t)),
                            None => (rest, 0.0),
                        };
                        mock::face(ui, theme, face_now, look, if matches!(look, FaceLook::Led | FaceLook::MoodLamps) { 3.5 } else { 3.0 }, false, alarm);
                        match showing {
                            Some(e) => {
                                let words = lore::notice_text(e.notice).unwrap_or("");
                                if !words.is_empty() {
                                    ui.label(RichText::new(words).font(theme.body(11.5)).color(if e.alarm { theme.red } else { theme.amber }));
                                }
                                ui.label(RichText::new(e.what).font(theme.body(11.5)).color(theme.text));
                                // The time it holds, as a bar
                                let left = ((e.at + e.hold - t) / e.hold).clamp(0.0, 1.0) as f32;
                                let (bar, _) = ui.allocate_exact_size(vec2(112.0, 4.0), Sense::hover());
                                ui.painter().rect_filled(bar, 1.0, theme.line);
                                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * left, bar.height())), 1.0, if e.alarm { theme.red } else { theme.cyan });
                                ui.label(RichText::new(format!("priority {} · holds {:.1} s", e.priority, e.hold)).font(theme.body(10.5)).color(theme.dim));
                            }
                            None => {
                                ui.label(RichText::new("KEEP IT CLEAN!").font(theme.body(11.5)).color(theme.green));
                                ui.label(RichText::new("4 of 4 servers up, 23 players on").font(theme.body(11.5)).color(theme.text));
                            }
                        }
                        if let Some((e, why)) = just_dropped {
                            ui.add_space(4.0);
                            let text = RichText::new(e.what).font(theme.body(11.0)).color(theme.dim).strikethrough();
                            ui.label(text);
                            ui.label(RichText::new(format!("dropped: {why}")).font(theme.body(10.5)).color(theme.yellow));
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new(note).font(theme.body(10.5)).color(theme.dim));
                    });
                });
            }
        });
        ui.add_space(12.0);
        timeline(ui, theme);
    });
}

/// The twelve seconds as a line: what came in, what was taken (a solid dot and its hold) or dropped (a ring).
fn timeline(ui: &mut Ui, theme: &Theme) {
    let width = ui.available_width() - 20.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 120.0), Sense::hover());
    let painter = ui.painter();
    let x_of = |t: f64| rect.min.x + 10.0 + (t / 12.0) as f32 * (rect.width() - 20.0);
    let axis = rect.min.y + 92.0;
    painter.line_segment([pos2(x_of(0.0), axis), pos2(x_of(12.0), axis)], Stroke::new(1.0, theme.dim));
    for s in 0..=12 {
        let x = x_of(s as f64);
        painter.line_segment([pos2(x, axis), pos2(x, axis + 4.0)], Stroke::new(1.0, theme.dim));
        painter.text(pos2(x, axis + 6.0), Align2::CENTER_TOP, format!("{s}s"), theme.mono(10.0), theme.dim);
    }
    let (_, dropped) = at_time(12.0);
    let all = events();
    for (i, event) in all.iter().enumerate() {
        let x = x_of(event.at);
        let lane = axis - 18.0 - (i % 3) as f32 * 24.0;
        let was_dropped = dropped.iter().any(|(e, _)| std::ptr::eq(*e, event));
        let colour = if event.alarm { theme.red } else if event.priority == 2 { theme.amber } else { theme.cyan };
        if was_dropped {
            painter.circle_stroke(pos2(x, lane), 5.0, Stroke::new(1.5, theme.dim));
            painter.text(pos2(x + 9.0, lane), Align2::LEFT_CENTER, format!("{} (dropped)", event.what), theme.body(11.0), theme.dim);
        } else {
            // How long it held: until its hold ran out or something took over
            let next = all[i + 1..].iter().find(|e| !dropped.iter().any(|(d, _)| std::ptr::eq(*d, *e))).map(|e| e.at);
            let end = next.map_or(event.at + event.hold, |n| n.min(event.at + event.hold));
            painter.rect_filled(Rect::from_min_max(pos2(x, lane - 2.0), pos2(x_of(end), lane + 2.0)), 1.0, colour.gamma_multiply(0.45));
            painter.circle_filled(pos2(x, lane), 5.0, colour);
            painter.text(pos2(x + 9.0, lane - 9.0), Align2::LEFT_CENTER, format!("p{} {}", event.priority, event.what), theme.body(11.0), theme.text);
        }
        painter.line_segment([pos2(x, lane + 5.0), pos2(x, axis)], Stroke::new(1.0, Color32::from_white_alpha(20)));
    }
    painter.text(rect.min, Align2::LEFT_TOP, "Higher priority interrupts; equal priority replaces after 1.2 s; lower waits for nothing (dropped, never queued)", theme.body(11.5), theme.dim);
}
