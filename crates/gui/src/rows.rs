//! A server's row on the Servers page (L1, as picked): two lines for a handful of servers, one line each past
//! the theme's twelve (P38); a name shortened by a shared community tag, the tag a chip (P37). The whole row is one
//! button, read by a screen reader as its face and name (`[^_^] Big Team`); a click opens it in place.
//!
//! Line one: its key (1-9), its face in lamps, its name, what it's doing, then its unseen alerts and who's on with a
//! gauge of its most players (its `dedicated.toml`'s, sent with the row). Line
//! two: its community tag, what it plays, what to look at, and players on over the last 16 minutes this window saw.

use eframe::egui::{self, Color32, Rect, Response, RichText, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use service::ipc::Row;

use crate::face;
use crate::names::Short;
use crate::overlays::key_cap;
use crate::theme::Theme;

/// A lamp: a server's state at a glance.
pub(crate) fn lamp(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 6.0, colour.gamma_multiply(0.18));
    ui.painter().circle_filled(rect.center(), 3.5, colour);
}

/// A community tag as a chip, in cyan (P37).
pub(crate) fn community_chip(ui: &mut Ui, theme: &Theme, tag: &str) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, theme.cyan.gamma_multiply(0.6)))
        .corner_radius(theme.corners())
        .inner_margin(egui::Margin::symmetric(4, 0))
        .show(ui, |ui| ui.label(RichText::new(tag).font(theme.body(theme.size.small)).color(theme.cyan)));
}

/// Unseen alerts on a server: a red flag and the number.
pub(crate) fn flags(ui: &mut Ui, theme: &Theme, count: u32) {
    if count == 0 {
        return;
    }
    ui.spacing_mut().item_spacing.x = 3.0;
    ui.label(RichText::new(count.to_string()).font(theme.body(theme.size.body)).color(theme.red));
    crate::art::icon(ui, &crate::art::flag(), theme.red, 1.6);
}

/// Players on over the last 16 minutes, a bar a minute (the most on in it), cyan; a minute not seen is left out.
fn trace(ui: &mut Ui, theme: &Theme, samples: &[(i64, u32)], minute: i64) -> Response {
    let top = samples.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1) as f32;
    let (rect, response) = ui.allocate_exact_size(vec2(16.0 * 4.0, 14.0), Sense::hover());
    for slot in 0..16 {
        let at = minute - 15 + slot;
        let x = rect.min.x + slot as f32 * 4.0;
        let colour = match samples.iter().find(|(m, _)| *m == at) {
            Some((_, on)) if *on > 0 => {
                let h = (*on as f32 / top * 12.0).max(1.0);
                ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.max.y - h), pos2(x + 3.0, rect.max.y)), 0.0, theme.cyan.gamma_multiply(0.75));
                continue;
            }
            Some(_) => theme.line,
            None => theme.line.gamma_multiply(0.4),
        };
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.max.y - 1.0), pos2(x + 3.0, rect.max.y)), 0.0, colour);
    }
    response
}

/// Players on of its most (its `dedicated.toml`'s `max_players`), a small bar beside who's on: cyan, yellow once
/// it's full; room kept and nothing drawn when its most isn't known, so compact rows line up.
fn gauge(ui: &mut Ui, theme: &Theme, row: &Row) {
    let [width, height] = theme.space.gauge;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let Some(most) = row.max_players.filter(|most| *most > 0) else { return };
    let on = row.players.unwrap_or(0);
    let share = (on as f32 / most as f32).clamp(0.0, 1.0);
    let colour = if on >= most { theme.yellow } else { theme.cyan };
    ui.painter().rect_filled(rect, height / 2.0, theme.line);
    if share > 0.0 {
        let filled = Rect::from_min_max(rect.min, pos2(rect.min.x + (width * share).max(height), rect.max.y));
        ui.painter().rect_filled(filled, height / 2.0, colour);
    }
    let players = if row.players.is_some() { format!("{on} of {most} players") } else { format!("up to {most} players") };
    response.widget_info(|| WidgetInfo::labeled(egui::Role::ProgressIndicator, true, players.clone()));
    response.on_hover_text(players);
}

/// Who's on, in words.
pub(crate) fn players_words(row: &Row) -> String {
    match row.players {
        Some(1) => "1 player".to_string(),
        Some(n) => format!("{n} players"),
        None => "—".to_string(),
    }
}

/// What's open to look at on a server: its own warnings and the catalogue's that are wrong and not dismissed.
pub(crate) fn to_look_at(row: &Row) -> usize {
    row.warnings.len() + row.raised.iter().filter(|w| !w.dismissed && w.wrong()).count()
}

/// What a row shows, besides the server itself.
pub(crate) struct Shows<'a> {
    /// Its shortened name and tag.
    pub short: &'a Short,
    /// Its number key, 1-9.
    pub key: Option<usize>,
    /// Open.
    pub open: bool,
    /// Its unseen alerts.
    pub unseen: u32,
    /// Players on, a minute at a time.
    pub busy: &'a [(i64, u32)],
    /// The minute now.
    pub minute: i64,
    /// A compact row's stripe.
    pub stripe: bool,
}

/// A row's head as one button; its response (clicked: opened or closed).
pub(crate) fn head(ui: &mut Ui, theme: &Theme, row: &Row, shows: &Shows<'_>, compact: bool) -> Response {
    let height = if compact { theme.space.compact_row } else { (crate::art::FACE_H as f32 * theme.face.px_row).max(36.0) + 10.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let fill = if shows.open {
        Some(theme.amber.gamma_multiply(0.14))
    } else if response.hovered() {
        Some(theme.raised)
    } else if compact && shows.stripe {
        Some(theme.raised.gamma_multiply(0.7))
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, theme.corners(), fill);
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.style_mut().interaction.selectable_labels = false;
    if compact {
        compact_line(&mut child, theme, row, shows);
    } else {
        two_lines(&mut child, theme, row, shows);
    }
    let label = format!("{} {}", row.face, row.name);
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, shows.open, label.clone()));
    response
}

/// Text drawn without a widget of its own: the row's button already reads it out (its face and name).
pub(crate) fn painted(ui: &mut Ui, text: RichText, width: Option<f32>) {
    let wrap = if width.is_some() { egui::TextWrapMode::Truncate } else { egui::TextWrapMode::Extend };
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(wrap), width.unwrap_or(f32::INFINITY), egui::FontSelection::Default);
    let size = vec2(width.unwrap_or(galley.size().x), galley.size().y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().galley(pos2(rect.min.x, rect.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
}

fn key_or_room(ui: &mut Ui, theme: &Theme, key: Option<usize>) {
    match key {
        Some(n) => key_cap(ui, theme, &n.to_string()),
        None => ui.add_space(17.0 + ui.spacing().item_spacing.x),
    }
}

fn two_lines(ui: &mut Ui, theme: &Theme, row: &Row, shows: &Shows<'_>) {
    key_or_room(ui, theme, shows.key);
    let face_now = face::from_glyph(&row.face).unwrap_or(lore::Face::Neutral);
    face::picture(ui, theme, face_now, theme.face.px_row, false, 0.0);
    ui.add_space(4.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            let name = if theme.caps { RichText::new(shows.short.label.to_uppercase()).extra_letter_spacing(0.8) } else { RichText::new(shows.short.label.as_str()).strong() };
            painted(ui, name.font(theme.body(theme.size.row_name)).color(theme.text), None);
            ui.label(RichText::new(row.status.as_str()).color(theme.phase(&row.phase)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                flags(ui, theme, shows.unseen);
                ui.add_space(6.0);
                gauge(ui, theme, row);
                ui.label(RichText::new(players_words(row)).color(theme.cyan));
            });
        });
        ui.horizontal(|ui| {
            if let Some(tag) = &shows.short.tag {
                community_chip(ui, theme, tag);
            }
            let what = if row.game.is_empty() { "not playing" } else { row.game.as_str() };
            ui.label(RichText::new(what).color(theme.dim));
            let open = to_look_at(row);
            if open > 0 {
                ui.label(RichText::new(format!("! {open} to look at")).color(theme.yellow));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                trace(ui, theme, shows.busy, shows.minute).on_hover_text("players on, a minute at a time, the last 16 minutes this window saw");
                ui.label(RichText::new("players, 16 min").font(theme.body(theme.size.small - 0.5)).color(theme.dim));
            });
        });
    });
}

/// A widget in a fixed width, from the left, so columns line up.
fn fixed(ui: &mut Ui, width: f32, widget: impl egui::Widget) {
    let height = ui.available_height();
    ui.allocate_ui_with_layout(vec2(width, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        ui.add(widget);
    });
}

fn compact_line(ui: &mut Ui, theme: &Theme, row: &Row, shows: &Shows<'_>) {
    key_or_room(ui, theme, shows.key);
    lamp(ui, theme.phase(&row.phase));
    let name = RichText::new(shows.short.label.as_str()).font(theme.body(theme.size.body)).color(theme.text);
    painted(ui, name, Some(160.0));
    if let Some(tag) = &shows.short.tag {
        community_chip(ui, theme, tag);
    }
    let status = row.status.split("  ").next().unwrap_or(&row.status);
    fixed(ui, 150.0, egui::Label::new(RichText::new(status).font(theme.body(theme.size.body - 0.5)).color(theme.phase(&row.phase))).truncate());
    let on = row.players.map_or("—".to_string(), |n| format!("{n:>2}"));
    let colour = if row.players.unwrap_or(0) > 0 { theme.cyan } else { theme.dim };
    fixed(ui, 34.0, egui::Label::new(RichText::new(on).font(theme.mono(theme.size.mono - 0.5)).color(colour)));
    gauge(ui, theme, row);
    let open = to_look_at(row);
    if open > 0 {
        ui.label(RichText::new(format!("! {open}")).color(theme.yellow));
    }
    let room = (ui.available_width() - 40.0).max(0.0);
    fixed(ui, room, egui::Label::new(RichText::new(row.game.as_str()).font(theme.body(theme.size.body - 0.5)).color(theme.dim)).truncate());
    flags(ui, theme, shows.unseen);
}
