//! The top of every page (L1, as picked): the mood line as a sign board (the face in coloured lamps, the
//! Superintendent's notice in dot lettering, what's going on under it), the crash banner across every page when a
//! server crashes, and the page tabs with their unseen counts and the alert level's lamp at their end.

use eframe::egui::{self, Align2, Color32, CornerRadius, Response, RichText, Sense, Ui, WidgetInfo, WidgetText, pos2, vec2};
use lore::{FACES, Page};

use crate::alerts::{Banner, Level};
use crate::art::{self, mix};
use crate::{Gui, face, page_title};

/// The mood line, the banner if one is up, the tabs.
pub(crate) fn top(gui: &mut Gui, ui: &mut Ui, now: f64) {
    ui.add_space(4.0);
    mood(gui, ui, now);
    if let Some(banner) = gui.alerts.banner.clone() {
        ui.add_space(4.0);
        crash_banner(gui, ui, &banner);
    }
    ui.add_space(4.0);
    tabs(gui, ui, now);
    ui.add_space(4.0);
}

/// The service's mood line read into its face, its notice and what's going on.
fn read_mood(line: &str) -> (lore::Face, &str, String) {
    let face = FACES.into_iter().find(|face| line.starts_with(face.glyph())).unwrap_or(lore::Face::Neutral);
    let rest = line.get(face.glyph().len()..).unwrap_or("").trim_start();
    let rest = rest.strip_prefix("SUPERINTENDENT").map(|r| r.trim_start_matches(" · ")).unwrap_or(rest);
    let (first, after) = rest.split_once(" · ").unwrap_or((rest, ""));
    match lore::NOTICES.iter().find(|notice| notice.text == first) {
        Some(notice) => (face, notice.text, after.to_string()),
        None => (face, "", rest.to_string()),
    }
}

/// Lines of text drawn as one, read by a screen reader as `label`.
fn lines(ui: &mut Ui, lines: Vec<RichText>, label: String) -> Response {
    let width = ui.available_width();
    let galleys: Vec<_> = lines
        .into_iter()
        .map(|line| WidgetText::from(line).into_galley(ui, Some(egui::TextWrapMode::Truncate), width, egui::FontSelection::Default))
        .collect();
    let height: f32 = galleys.iter().map(|g| g.size().y).sum::<f32>() + 2.0 * galleys.len().saturating_sub(1) as f32;
    let wide = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let (rect, response) = ui.allocate_exact_size(vec2(wide, height), Sense::hover());
    let mut y = rect.min.y;
    for galley in galleys {
        let h = galley.size().y;
        ui.painter().galley(pos2(rect.min.x, y), galley, Color32::WHITE);
        y += h + 2.0;
    }
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, label.clone()));
    response
}

/// The mood line: a sign board, its face the mood's (or a reaction's while it holds), in lamps of its colour.
fn mood(gui: &mut Gui, ui: &mut Ui, now: f64) {
    let theme = gui.theme;
    let line = match &gui.model.snapshot {
        Some(snapshot) if gui.model.up() => snapshot.status.mood.clone(),
        _ => lore::mood(&[], false).line(),
    };
    let (mood_face, mood_notice, summary) = read_mood(&line);
    let (face_now, notice, said, alarm) = match gui.face.holding(now) {
        Some(showing) => {
            let words = lore::notice_text(showing.reaction.notice).unwrap_or("");
            (showing.reaction.face, words, showing.what.clone(), gui.face.alarm(theme, now))
        }
        None => (mood_face, mood_notice, summary, 0.0),
    };
    let alarmed = gui.face.holding(now).is_some_and(|s| s.reaction.alarm);
    let edge = if alarmed { mix(theme.line, theme.red, alarm) } else { theme.line };
    theme.board(edge).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            face::show(ui, theme, face_now, theme.face.px_mood, face::blinking(theme, now), alarm);
            ui.add_space(10.0);
            let name = RichText::new("SUPERINTENDENT").font(theme.body(theme.size.mood_name)).color(theme.amber).extra_letter_spacing(1.5);
            let mut parts = vec![name];
            let mut label = vec!["SUPERINTENDENT".to_string()];
            if !notice.is_empty() {
                let colour = if alarmed { theme.red } else { theme.amber };
                parts.push(RichText::new(notice).font(theme.sign(theme.size.mood_notice)).color(colour));
                label.push(notice.to_string());
            }
            if !said.is_empty() {
                parts.push(RichText::new(said.as_str()).font(theme.body(theme.size.mood_summary)).color(theme.text));
                label.push(said);
            }
            lines(ui, parts, label.join(" · "));
        });
    });
}

/// The crash banner (P35, as picked: a sign board), across every page: the server's face in red lamps, the
/// lore's METROPOLITAN EMERGENCY!, then the plain words; Open takes you to the server, Dismiss takes it down.
fn crash_banner(gui: &mut Gui, ui: &mut Ui, banner: &Banner) {
    let theme = gui.theme;
    let frame = egui::Frame::new()
        .fill(theme.sunken)
        .stroke(egui::Stroke::new(2.0, theme.red.gamma_multiply(0.7)))
        .corner_radius(theme.corners())
        .inner_margin(egui::Margin::symmetric(10, 6));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let grid = art::face(banner.face, false);
            let paint = art::Paint::of(art::Style::Lamps, theme.face.px_banner, 1.2, theme.red, theme.sky, theme.sunken);
            match art::host_image(ui.ctx(), art::face_slot(banner.face)) {
                Some(own) => {
                    let (rect, _) = ui.allocate_exact_size(paint.size(&grid, ui.ctx().pixels_per_point()), Sense::hover());
                    art::draw_picture(ui, &own, rect, Color32::WHITE);
                }
                None => {
                    art::widget(ui, &grid, &paint, Sense::hover());
                }
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let words = lore::notice_text("emergency").unwrap_or_default();
                ui.label(RichText::new(words).font(theme.sign(theme.size.banner_notice)).color(theme.red));
                ui.label(RichText::new(format!("{}: {}", banner.name, banner.text)).font(theme.body(theme.size.body)).color(theme.text));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.button("Dismiss").clicked() {
                    gui.alerts.banner = None;
                }
                if let Some(id) = banner.server
                    && ui.button(format!("Open {}", banner.name)).clicked()
                {
                    gui.open_server_id(id);
                }
            });
        });
    });
}

/// A red pill: unseen alerts (a flag and a number).
pub(crate) fn unseen_pill(ui: &mut Ui, gui: &Gui, count: u32) {
    let theme = gui.theme;
    let font = theme.body(theme.size.small);
    let text = count.to_string();
    let galley = ui.painter().layout_no_wrap(text.clone(), font.clone(), theme.sunken);
    let (pill, response) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 16.0), Sense::hover());
    ui.painter().rect_filled(pill, 8.0, theme.red);
    art::draw(ui, &art::flag(), pos2(pill.min.x + 6.0, pill.min.y + 4.0), &art::Paint::plain(1.0, theme.sunken));
    ui.painter().text(pos2(pill.min.x + 15.0, pill.center().y), Align2::LEFT_CENTER, text, font, theme.sunken);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, format!("{count} unseen")));
}

/// The page tabs, each in its part's colours, its unseen alerts beside it, and the alert level's lamp at their end.
fn tabs(gui: &mut Gui, ui: &mut Ui, now: f64) {
    let theme = gui.theme;
    let rows = gui.rows();
    let (level, says) = gui.alerts.level(theme, now, &rows, gui.model.up());
    ui.horizontal(|ui| {
        for page in Page::ALL {
            let part = page.part();
            let tag = RichText::new(part.persona().tag).monospace().color(theme.part(part));
            let title = RichText::new(page_title(page)).strong();
            if ui.add(egui::Button::selectable(gui.page == page, (tag, title))).clicked() {
                gui.page = page;
            }
            let count = gui.alerts.unseen_for(page);
            if count > 0 {
                ui.add_space(-4.0);
                unseen_pill(ui, gui, count);
                ui.add_space(4.0);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let colour = level.colour(theme);
            let solid = level == Level::Alert;
            let ink = if solid { theme.sunken } else { colour };
            egui::Frame::new()
                .fill(if solid { colour } else { mix(theme.bg, colour, 0.12) })
                .corner_radius(CornerRadius::same(9))
                .inner_margin(egui::Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 6.0, ink.gamma_multiply(0.25));
                        ui.painter().circle_filled(rect.center(), 4.0, ink);
                        ui.label(RichText::new(level.word()).font(theme.body(theme.size.small + 1.0)).color(ink).extra_letter_spacing(1.0));
                    });
                })
                .response
                .on_hover_text(says.as_str());
            ui.add(egui::Label::new(RichText::new(says.as_str()).font(theme.body(theme.size.small)).color(theme.dim)).truncate());
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_services_mood_line_is_read_into_its_face_notice_and_summary() {
        let (face, notice, summary) = read_mood("[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 1 of 2 servers up, 1 player on");
        assert_eq!((face, notice, summary.as_str()), (lore::Face::Happy, "KEEP IT CLEAN!", "1 of 2 servers up, 1 player on"));
        let (face, notice, summary) = read_mood("[-.-] SUPERINTENDENT · every server is stopped (2)");
        assert_eq!((face, notice, summary.as_str()), (lore::Face::Sleeping, "", "every server is stopped (2)"));
        let (face, _, summary) = read_mood("[   ] SUPERINTENDENT · Huragok isn't answering");
        assert_eq!((face, summary.as_str()), (lore::Face::Off, "Huragok isn't answering"));
    }
}
