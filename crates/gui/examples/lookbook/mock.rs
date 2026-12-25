//! The window's pieces as each variant draws them: the mood line, the alert level, the page tabs, server rows, the log
//! panel, toasts, the crash banner, the palette, the go-to list, a player opened, About. Invented servers and players
//! only; nothing here reaches the service.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use lore::{Colour, Face, Page, Part};

use gui::art::{self, Paint, Style, mix};
use gui::theme::{Font, Theme};

// ---- invented servers and players ------------------------------------------------------------------------------------

/// A server as a variant shows it.
#[derive(Clone, Debug)]
pub struct Srv {
    /// The name it reports.
    pub name: String,
    pub phase: &'static str,
    pub status: &'static str,
    pub players: u32,
    pub max: u32,
    pub game: &'static str,
    /// Alerts on it nobody has looked at yet.
    pub flags: u32,
    /// Warnings open on it.
    pub look_at: u32,
    /// Events a minute, the last 16 minutes.
    pub busy: [u8; 16],
}

impl Srv {
    pub fn new(name: &str, phase: &'static str, status: &'static str, players: u32, max: u32, game: &'static str) -> Srv {
        let seed = art::Bits::of(name).draw();
        let mut busy = [0u8; 16];
        for (i, b) in busy.iter_mut().enumerate() {
            let wave = ((seed >> (i * 3)) & 7) as u8;
            *b = if players == 0 { wave / 4 } else { wave + (players as u8 / 3) };
        }
        Srv { name: name.into(), phase, status, players, max, game, flags: 0, look_at: 0, busy }
    }

    pub fn up(&self) -> bool {
        matches!(self.phase, "running" | "external" | "countdown")
    }

    /// Its face, as the lore gives one server's.
    pub fn face(&self) -> Face {
        lore::mood(&[self.lore_row()], true).face
    }

    pub fn lore_row(&self) -> lore::ServerRow {
        let phase = match self.phase {
            "running" => lore::Phase::Running,
            "countdown" => lore::Phase::Countdown,
            "booting" => lore::Phase::Booting,
            "backoff" => lore::Phase::Backoff,
            "faulted" => lore::Phase::Faulted,
            _ => lore::Phase::Idle,
        };
        lore::ServerRow { name: self.name.clone(), phase, status: self.status.into(), players: self.players, config_error: false }
    }
}

/// Five servers, one of each kind of thing going on.
pub fn fleet(crashed: bool) -> Vec<Srv> {
    let mut snipers = Srv::new("Snipers", "running", "RUNNING  up 6h 12m", 6, 16, "in the lobby: Snipers on Narrows next");
    snipers.flags = if crashed { 2 } else { 0 };
    let mut swat = if crashed {
        Srv::new("Swat", "backoff", "CRASHED - retry in 5 s", 0, 16, "")
    } else {
        Srv::new("Swat", "running", "RUNNING  up 2h 40m", 2, 16, "playing SWAT on The Pit")
    };
    swat.flags = if crashed { 1 } else { 0 };
    swat.look_at = if crashed { 1 } else { 0 };
    vec![
        Srv::new("Big Team", "running", "RUNNING  up 6h 12m", 14, 16, "playing Big Team Slayer on Sandtrap"),
        snipers,
        Srv::new("Forge", "countdown", "RESTART IN 4m (daily restart)", 3, 12, "playing Forge on Sandbox"),
        Srv::new("Firefight", "booting", "STARTING", 0, 8, ""),
        swat,
    ]
}

/// Twenty servers, for compact rows.
pub fn big_fleet() -> Vec<Srv> {
    let names = [
        "Big Team", "Snipers", "Forge", "Firefight", "Swat", "Rumble Pit", "Team Doubles", "Infection", "Grifball",
        "Race", "Living Dead", "Team Objective", "Action Sack", "Squad Battle", "Lone Wolves", "Team Snipers",
        "Customs", "Testing", "Night Shift", "Weekend Only",
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let players = [14, 6, 3, 0, 2, 7, 4, 9, 8, 0, 12, 5, 1, 10, 0, 3, 0, 0, 2, 0][i];
            let (phase, status, game) = match i {
                2 => ("countdown", "RESTART IN 4m", "playing Forge on Sandbox"),
                3 => ("booting", "STARTING", ""),
                9 => ("idle", "stopped", ""),
                14 => ("backoff", "CRASHED - retry in 5 s", ""),
                16 => ("idle", "stopped", ""),
                17 => ("faulted", "FAULTED", ""),
                _ => ("running", "RUNNING", ["playing Slayer on Guardian", "in the lobby", "playing CTF on Valhalla"][i % 3]),
            };
            let mut srv = Srv::new(name, phase, status, players, 16, game);
            srv.flags = match i {
                1 => 2,
                14 => 1,
                17 => 1,
                _ => 0,
            };
            srv
        })
        .collect()
}

/// The mood the lore gives for these servers.
pub fn mood_of(fleet: &[Srv]) -> lore::Mood {
    let rows: Vec<lore::ServerRow> = fleet.iter().map(Srv::lore_row).collect();
    lore::mood(&rows, true)
}

/// The log panel's lines: (time, tag, server, text, colour role).
pub const LOG: [(&str, &str, &str, &str, Colour); 9] = [
    ("21:04:11", "SUPT", "Big Team", "up and answering RCON after 3s", Colour::Green),
    ("21:04:12", "SUPT", "Big Team", "its processes run at High priority", Colour::Gray),
    ("21:05:40", "VRGL", "Snipers", "Echo 4c1d9e2a (#7) muted for 1 day: rude, strike 1", Colour::Cyan),
    ("21:06:02", "SUPT", "Forge", "daily restart in 5 minutes; players told", Colour::Magenta),
    ("21:06:30", "VRGL", "Big Team", "Bravo 9f03aa71 (#4) joined", Colour::Cyan),
    ("21:07:15", "HRGK", "", "the Discord bot posted 2 messages", Colour::Gray),
    ("21:07:58", "SUPT", "Firefight", "starting; allowing 5m 00s for it to answer", Colour::Cyan),
    ("21:08:03", "SUPT", "Swat", "its game stopped (exit code 3221225477): crashed; trying again in 5 s", Colour::Red),
    ("21:08:09", "VRGL", "Snipers", "Delta 77e0b5c1 (#2) asked for staff: \"admin pls, someone is team killing\"", Colour::Yellow),
];

// ---- small parts -----------------------------------------------------------------------------------------------------

/// How the Superintendent's face is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceLook {
    /// As text, as today: `[^_^]`.
    Text,
    /// Square pixels in the Superintendent's amber.
    Blocks,
    /// Lamps on a sign board, amber, glowing.
    Led,
    /// Square pixels in the mood's own colour, a soft glow.
    Mood,
    /// Picked 2026-12-02: lamps on a sign board in the mood's own colour.
    MoodLamps,
}

impl FaceLook {
    pub fn paint(self, theme: &Theme, mood: Color32, px: f32) -> Paint {
        match self {
            FaceLook::Text | FaceLook::Blocks => Paint::of(Style::Blocks, px, 0.0, theme.amber, theme.sky, theme.sunken),
            FaceLook::Led => Paint::of(Style::Lamps, px, 1.0, theme.amber, theme.sky, theme.sunken),
            FaceLook::Mood => Paint::of(Style::Blocks, px, 0.6, mood, theme.sky, theme.sunken),
            FaceLook::MoodLamps => Paint::of(Style::Lamps, px, 1.0, mood, theme.sky, theme.sunken),
        }
    }
}

/// The colour the lore's mood gives a face (for the mood-coloured style).
pub fn face_colour(theme: &Theme, face: Face) -> Color32 {
    Theme { face: gui::theme::FaceStyle { mood_colours: true, ..theme.face }, ..*theme }.face_colour(face)
}

/// One face, as a widget of its own size. `alarm` (0 to 1) flushes it red.
#[allow(clippy::too_many_arguments)]
pub fn face(ui: &mut Ui, theme: &Theme, face: Face, look: FaceLook, px: f32, blink: bool, alarm: f32) -> Rect {
    if look == FaceLook::Text {
        let text = RichText::new(face.glyph()).font(theme.mono(px * 11.0)).color(theme.amber);
        return ui.label(text).rect;
    }
    let grid = art::face(face, blink);
    let mut paint = look.paint(theme, face_colour(theme, face), px);
    if face == Face::Off {
        paint = paint.flushed(theme.grey, 0.7);
    }
    if alarm > 0.0 {
        paint = paint.flushed(theme.red, alarm * 0.7);
        paint.glow = paint.glow.max(alarm * 1.4);
    }
    let (rect, _) = ui.allocate_exact_size(paint.size(&grid, ui.ctx().pixels_per_point()), Sense::hover());
    art::draw(ui, &grid, rect.min, &paint);
    rect
}

/// Lamp lettering (Doto), whatever the look: the sign-board pieces are signs in every look.
pub fn lamps(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("doto".into()))
}

/// A small icon from a grid, in one colour.
pub fn icon(ui: &mut Ui, grid: &art::Grid, colour: Color32, px: f32) -> Rect {
    let paint = Paint::plain(px, colour);
    let (rect, _) = ui.allocate_exact_size(paint.size(grid, ui.ctx().pixels_per_point()), Sense::hover());
    art::draw(ui, grid, rect.min, &paint);
    rect
}

/// `⚑ 2`: an unseen count, drawn (the flag is pixels: no font is needed).
pub fn flags(ui: &mut Ui, theme: &Theme, count: u32) {
    if count == 0 {
        return;
    }
    ui.spacing_mut().item_spacing.x = 3.0;
    icon(ui, &art::flag(), theme.red, 1.6);
    ui.label(RichText::new(count.to_string()).font(theme.body(theme.size.body)).color(theme.red));
}

/// A key cap: `1`.
pub fn key(ui: &mut Ui, theme: &Theme, text: &str) {
    let font = theme.mono(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), theme.dim);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x.max(9.0) + 8.0, 17.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, theme.raised);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, theme.line), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, theme.dim);
}

/// A lamp: a server's state at a glance.
pub fn lamp(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 6.0, colour.gamma_multiply(0.18));
    ui.painter().circle_filled(rect.center(), 3.5, colour);
}

/// Players as a gauge: 8 segments, cyan (the players' colour), yellow when full.
pub fn gauge(ui: &mut Ui, theme: &Theme, players: u32, max: u32) {
    let lit = if max == 0 { 0 } else { ((players as f32 / max as f32) * 8.0).round() as u32 };
    let colour = if players >= max && max > 0 { theme.yellow } else { theme.cyan };
    let (rect, _) = ui.allocate_exact_size(vec2(8.0 * 6.0, 12.0), Sense::hover());
    for i in 0..8 {
        let r = Rect::from_min_size(pos2(rect.min.x + i as f32 * 6.0, rect.min.y + 2.0), vec2(4.0, 8.0));
        let fill = if i < lit { colour } else { theme.line };
        ui.painter().rect_filled(r, 0.0, fill);
    }
}

/// Events a minute as small bars.
pub fn trace(ui: &mut Ui, theme: &Theme, busy: &[u8]) {
    let top = busy.iter().copied().max().unwrap_or(1).max(1) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(busy.len() as f32 * 4.0, 14.0), Sense::hover());
    for (i, b) in busy.iter().enumerate() {
        let h = (*b as f32 / top * 12.0).max(1.0);
        let r = Rect::from_min_max(pos2(rect.min.x + i as f32 * 4.0, rect.max.y - h), pos2(rect.min.x + i as f32 * 4.0 + 3.0, rect.max.y));
        let colour = if *b == 0 { theme.line } else { theme.cyan.gamma_multiply(0.75) };
        ui.painter().rect_filled(r, 0.0, colour);
    }
}

/// A part's tag, `SUPT`, as a chip.
pub fn tag_chip(ui: &mut Ui, theme: &Theme, part: Part) {
    let colour = theme.part(part);
    let text = RichText::new(part.persona().tag).font(theme.mono(11.0)).color(colour);
    egui::Frame::new()
        .fill(colour.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(theme.radius))
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, |ui| ui.label(text));
}

/// A community tag as a chip, in cyan.
pub fn community_chip(ui: &mut Ui, theme: &Theme, tag: &str) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, theme.cyan.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(theme.radius))
        .inner_margin(egui::Margin::symmetric(4, 0))
        .show(ui, |ui| ui.label(RichText::new(tag).font(theme.body(11.0)).color(theme.cyan)));
}

/// A placeholder: where the host's art or words go, unmistakably.
pub fn placeholder(ui: &mut Ui, theme: &Theme, size: egui::Vec2, says: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, mix(theme.bg, theme.magenta, 0.06));
    // Hatching
    let mut x = rect.min.x - rect.height();
    while x < rect.max.x {
        let a = pos2(x.max(rect.min.x), rect.max.y - (x.max(rect.min.x) - x));
        let b_x = (x + rect.height()).min(rect.max.x);
        let b = pos2(b_x, rect.max.y - (b_x - x));
        painter.line_segment([a, b], Stroke::new(1.0, theme.magenta.gamma_multiply(0.18)));
        x += 10.0;
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(1.5, theme.magenta.gamma_multiply(0.8)), StrokeKind::Inside);
    let font = theme.body(11.5);
    let galley = painter.layout(says.to_string(), font, theme.magenta, rect.width() - 16.0);
    let at = rect.center() - galley.size() / 2.0;
    painter.rect_filled(Rect::from_min_size(at, galley.size()).expand(4.0), 2.0, theme.bg);
    painter.galley(at, galley, theme.magenta);
    rect
}

/// Words that are a placeholder: in a dashed-looking frame, labelled.
pub fn placeholder_line(ui: &mut Ui, theme: &Theme, label: &str, text: &str) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, theme.magenta.gamma_multiply(0.55)))
        .fill(mix(theme.bg, theme.magenta, 0.05))
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("PLACEHOLDER {label}")).font(theme.mono(10.5)).color(theme.magenta));
                ui.label(RichText::new(text).font(theme.body(theme.size.body)).color(theme.text));
            });
        });
}

/// A section title set into a rule (the case-file look) or a plain strong line.
pub fn section(ui: &mut Ui, theme: &Theme, title: &str, colour: Color32) {
    if theme.caps {
        let font = theme.body(11.5);
        let text = RichText::new(title.to_uppercase()).font(font).color(colour).extra_letter_spacing(1.6);
        ui.horizontal(|ui| {
            let r = ui.label(text).rect;
            let y = r.center().y;
            let right = ui.max_rect().right();
            ui.painter().line_segment([pos2(r.right() + 8.0, y), pos2(right, y)], Stroke::new(1.0, colour.gamma_multiply(0.45)));
        });
    } else {
        ui.label(RichText::new(title).strong().color(colour));
    }
}

// ---- the top of the window: the mood line, the alert level, the tabs -------------------------------------------------

/// How bad it is: the window's one-word state (CONDITION's idea, in Huragok's VISR words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Clear,
    LookHere,
    Alert,
}

impl Level {
    pub fn colour(self, theme: &Theme) -> Color32 {
        match self {
            Level::Clear => theme.green,
            Level::LookHere => theme.yellow,
            Level::Alert => theme.red,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Level::Clear => "ALL CLEAR",
            Level::LookHere => "LOOK HERE",
            Level::Alert => "ALERT",
        }
    }
}

/// Where the alert level shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelAt {
    /// A strip of its own under the mood line.
    Bar,
    /// A lamp at the end of the page tabs, and ⚑ counts on the tabs.
    Tabs,
}

/// What the top of the window shows.
#[derive(Clone, Debug)]
pub struct Top {
    pub face: FaceLook,
    pub mood: lore::Mood,
    /// A reaction showing in place of the mood: (its face, its notice, what happened), and how red (0 to 1).
    pub reaction: Option<(Face, &'static str, String, f32)>,
    pub level: Option<(Level, LevelAt, String)>,
    /// Unseen alerts per page tab.
    pub badges: Vec<(Page, u32)>,
    pub page: Page,
    pub banner: Option<Banner>,
    pub blink: bool,
}

impl Top {
    pub fn new(face: FaceLook, fleet: &[Srv], page: Page) -> Top {
        Top { face, mood: mood_of(fleet), reaction: None, level: None, badges: Vec::new(), page, banner: None, blink: false }
    }
}

/// The crash banner's two looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banner {
    /// A solid red strip with a warning sign.
    Strip,
    /// A sign board: red lamp lettering, the Superintendent's words, then the plain ones.
    Board,
}

/// The mood line, the alert bar if it's a bar, the crash banner, the tabs.
pub fn top(ui: &mut Ui, theme: &Theme, top: &Top) {
    ui.add_space(4.0);
    mood_line(ui, theme, top);
    if let Some(banner) = top.banner {
        crash_banner(ui, theme, banner);
    }
    if let Some((level, LevelAt::Bar, says)) = &top.level {
        level_bar(ui, theme, *level, says);
    }
    ui.add_space(2.0);
    tabs(ui, theme, top);
    ui.add_space(4.0);
}

fn mood_line(ui: &mut Ui, theme: &Theme, top: &Top) {
    let (face_now, notice, summary, alarm, colour) = match &top.reaction {
        Some((face, notice, what, alarm)) => (*face, *notice, what.clone(), *alarm, if *alarm > 0.0 { theme.red } else { face_colour(theme, *face) }),
        None => (top.mood.face, top.mood.notice, top.mood.summary.clone(), 0.0, theme.visr(top.mood.colour)),
    };
    if top.face == FaceLook::Text {
        // Today's: the face as text, the line in the mood's colour
        ui.horizontal(|ui| {
            ui.label(RichText::new(face_now.glyph()).font(theme.mono(22.0)).color(theme.amber));
            let mut bits = vec!["SUPERINTENDENT".to_string()];
            if !notice.is_empty() {
                bits.push(notice.to_string());
            }
            bits.push(summary);
            ui.label(RichText::new(bits.join(" · ")).font(theme.body(16.0)).color(colour));
        });
        return;
    }
    let board = theme.fonts.sign == Font::Doto;
    let frame = if board {
        egui::Frame::new().fill(theme.sunken).stroke(Stroke::new(1.0, theme.line)).corner_radius(CornerRadius::same(theme.radius)).inner_margin(egui::Margin::symmetric(10, 6))
    } else {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(2, 0))
    };
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let px = if matches!(top.face, FaceLook::Led | FaceLook::MoodLamps) { 2.5 } else { 2.0 };
            face(ui, theme, face_now, top.face, px, top.blink, alarm);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let name = RichText::new("SUPERINTENDENT").font(theme.body(11.0)).color(theme.amber).extra_letter_spacing(1.5);
                ui.label(name);
                if !notice.is_empty() {
                    let size = if board { 24.0 } else { 19.0 };
                    let notice_colour = if board && alarm == 0.0 { theme.amber } else { colour };
                    ui.label(RichText::new(notice).font(theme.sign(size)).color(notice_colour));
                }
                ui.label(RichText::new(summary).font(theme.body(theme.size.body + 1.5)).color(if board { theme.text } else { colour }));
            });
        });
    });
}

/// The alert level as a strip of its own.
fn level_bar(ui: &mut Ui, theme: &Theme, level: Level, says: &str) {
    let colour = level.colour(theme);
    let solid = level == Level::Alert;
    let fill = if solid { colour } else { mix(theme.bg, colour, 0.10) };
    let ink = if solid { theme.sunken } else { colour };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, colour.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(theme.radius))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 5.0, ink);
                ui.label(RichText::new(level.word()).font(theme.body(13.0)).color(ink).extra_letter_spacing(1.2).strong());
                ui.label(RichText::new(says).font(theme.body(theme.size.body)).color(ink));
            });
        });
}

fn tabs(ui: &mut Ui, theme: &Theme, top: &Top) {
    ui.horizontal(|ui| {
        for page in Page::ALL {
            let part = page.part();
            let tag = RichText::new(part.persona().tag).font(theme.mono(theme.size.body)).color(theme.part(part));
            let title = crate::page_title(page);
            let title = if theme.caps { RichText::new(title.to_uppercase()).extra_letter_spacing(1.0) } else { RichText::new(title).strong() };
            ui.add(egui::Button::selectable(top.page == page, (tag, title)));
            if let Some((_, count)) = top.badges.iter().find(|(p, _)| *p == page)
                && *count > 0
            {
                // A red pill right after the tab, part of it
                ui.add_space(-6.0);
                let (pill, _) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::hover());
                ui.painter().rect_filled(pill, 8.0, theme.red);
                let paint = Paint::plain(1.0, theme.sunken);
                art::draw(ui, &art::flag(), pos2(pill.min.x + 6.0, pill.min.y + 4.0), &paint);
                ui.painter().text(pos2(pill.min.x + 15.0, pill.center().y), Align2::LEFT_CENTER, count.to_string(), theme.body(11.0), theme.sunken);
                ui.add_space(4.0);
            }
        }
        if let Some((level, LevelAt::Tabs, says)) = &top.level {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let colour = level.colour(theme);
                egui::Frame::new()
                    .fill(if *level == Level::Alert { colour } else { mix(theme.bg, colour, 0.12) })
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let ink = if *level == Level::Alert { theme.sunken } else { colour };
                            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, ink);
                            ui.label(RichText::new(level.word()).font(theme.body(12.0)).color(ink).extra_letter_spacing(1.0));
                        });
                    })
                    .response
                    .on_hover_text(says.as_str());
                ui.label(RichText::new(says.as_str()).font(theme.body(11.5)).color(theme.dim));
            });
        }
    });
}

/// The crash banner, under the mood line on every page.
pub fn crash_banner(ui: &mut Ui, theme: &Theme, banner: Banner) {
    let plain = "crashed 3 times in 10 minutes. Huragok stopped trying: it's FAULTED until you start it. Its last lines are on its page.";
    match banner {
        Banner::Strip => {
            egui::Frame::new().fill(theme.red).corner_radius(CornerRadius::same(theme.radius)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    icon(ui, &art::warning(), theme.sunken, 1.8);
                    ui.label(RichText::new("Swat").font(theme.body(theme.size.body + 1.0)).color(theme.sunken).strong());
                    ui.label(RichText::new(plain).font(theme.body(theme.size.body)).color(theme.sunken));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("click to dismiss").font(theme.body(11.0)).color(mix(theme.red, theme.sunken, 0.6)));
                    });
                });
            });
        }
        Banner::Board => {
            egui::Frame::new()
                .fill(theme.sunken)
                .stroke(Stroke::new(2.0, theme.red.gamma_multiply(0.7)))
                .corner_radius(CornerRadius::same(theme.radius))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let paint = Paint::of(Style::Lamps, 1.6, 1.2, theme.red, theme.sky, theme.sunken);
                        let grid = art::face(Face::Sad, false);
                        let (rect, _) = ui.allocate_exact_size(paint.size(&grid, ui.ctx().pixels_per_point()), Sense::hover());
                        art::draw(ui, &grid, rect.min, &paint);
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let words = lore::notice_text("emergency").unwrap_or_default();
                            ui.label(RichText::new(words).font(lamps(26.0)).color(theme.red));
                            ui.label(RichText::new(format!("Swat {plain}")).font(theme.body(theme.size.body)).color(theme.text));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            ui.label(RichText::new("Dismiss").font(theme.body(11.5)).color(theme.dim));
                        });
                    });
                });
        }
    }
}

// ---- pages ---------------------------------------------------------------------------------------------------------

/// A page's heading, as the look sets it.
pub fn heading(ui: &mut Ui, theme: &Theme, page: Page, says: &str) {
    let part = page.part();
    let colour = theme.part(part);
    if theme.caps {
        ui.horizontal(|ui| {
            let text = format!("{} // {}", part.persona().tag, crate::page_title(page).to_uppercase());
            let r = ui.label(RichText::new(text).font(theme.body(17.0)).color(colour).extra_letter_spacing(2.0)).rect;
            let y = r.center().y;
            ui.painter().line_segment([pos2(r.right() + 10.0, y), pos2(ui.max_rect().right(), y)], Stroke::new(1.0, colour.gamma_multiply(0.45)));
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(part.persona().tag).font(theme.mono(18.0)).color(colour));
            ui.label(RichText::new(crate::page_title(page)).font(theme.body(18.0)).strong());
            ui.label(RichText::new(format!("· {}", part.persona().name)).font(theme.body(14.0)).color(colour));
        });
    }
    ui.label(RichText::new(says).color(theme.dim));
    ui.add_space(6.0);
}

/// How server rows are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// Today's one line.
    Today,
    /// Two lines: the face, name, state, players and ⚑ above; what it plays, its tag and how busy below.
    Normal,
    /// One tight line a server, striped, for many servers.
    Compact,
}

/// The every-server row, as today.
pub fn every_row(ui: &mut Ui, theme: &Theme, fleet: &[Srv]) {
    let up = fleet.iter().filter(|s| s.up()).count();
    let players: u32 = fleet.iter().map(|s| s.players).sum();
    ui.horizontal(|ui| {
        let name = if theme.caps { RichText::new("EVERY SERVER").extra_letter_spacing(1.0) } else { RichText::new("Every server").strong().size(15.0) };
        ui.add(egui::Button::selectable(false, name));
        ui.label(RichText::new(format!("{up} of {} up, {players} players on", fleet.len())).color(theme.dim));
    });
}

/// One server's row. `label` and `tag` are its shortened name and community tag (P37); `key` is its number key.
#[allow(clippy::too_many_arguments)]
pub fn server_row(ui: &mut Ui, theme: &Theme, srv: &Srv, rows: Rows, face_look: FaceLook, label: &str, tag: Option<&str>, key_number: Option<usize>, stripe: bool) {
    match rows {
        Rows::Today => {
            ui.horizontal(|ui| {
                let face_text = RichText::new(srv.face().glyph()).font(theme.mono(theme.size.body)).color(theme.amber);
                let name = RichText::new(label).strong().size(15.0);
                ui.add(egui::Button::selectable(false, (face_text, name)));
                ui.label(RichText::new(srv.status).color(theme.phase(srv.phase)));
                let players = if srv.up() || srv.players > 0 { format!("{} players", srv.players) } else { "—".into() };
                ui.label(RichText::new(players).color(theme.cyan));
                if !srv.game.is_empty() {
                    ui.label(RichText::new(srv.game).color(theme.dim));
                }
                if srv.look_at > 0 {
                    ui.label(RichText::new(format!("! {} to look at", srv.look_at)).color(theme.yellow));
                }
            });
            ui.separator();
        }
        Rows::Normal => {
            ui.horizontal(|ui| {
                if let Some(n) = key_number {
                    key(ui, theme, &n.to_string());
                }
                let look = if face_look == FaceLook::Text { FaceLook::Blocks } else { face_look };
                let px = if matches!(look, FaceLook::Led | FaceLook::MoodLamps) { 1.5 } else { 1.0 };
                face(ui, theme, srv.face(), look, px, false, 0.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        let name = if theme.caps { RichText::new(label.to_uppercase()).extra_letter_spacing(0.8) } else { RichText::new(label).strong().size(15.0) };
                        ui.label(name);
                        ui.label(RichText::new(srv.status).color(theme.phase(srv.phase)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            flags(ui, theme, srv.flags);
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("{}/{}", srv.players, srv.max)).font(theme.mono(theme.size.body)).color(if srv.players > 0 { theme.cyan } else { theme.dim }));
                            gauge(ui, theme, srv.players, srv.max);
                        });
                    });
                    ui.horizontal(|ui| {
                        if let Some(tag) = tag {
                            community_chip(ui, theme, tag);
                        }
                        let what = if srv.game.is_empty() { "not playing".to_string() } else { srv.game.to_string() };
                        ui.label(RichText::new(what).color(theme.dim));
                        if srv.look_at > 0 {
                            ui.label(RichText::new(format!("! {} to look at", srv.look_at)).color(theme.yellow));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            trace(ui, theme, &srv.busy);
                            ui.label(RichText::new("last 16 min").font(theme.body(10.5)).color(theme.dim));
                        });
                    });
                });
            });
            ui.separator();
        }
        Rows::Compact => {
            let height = 20.0;
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            if stripe {
                ui.painter().rect_filled(rect, 0.0, theme.raised);
            }
            let mut row = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let ui = &mut row;
            match key_number {
                Some(n) => key(ui, theme, &n.to_string()),
                None => {
                    ui.add_space(17.0 + ui.spacing().item_spacing.x);
                }
            }
            lamp(ui, theme.phase(srv.phase));
            let name = RichText::new(label).font(theme.body(theme.size.body)).color(theme.text);
            fixed(ui, 140.0, egui::Label::new(name).truncate());
            if let Some(tag) = tag {
                community_chip(ui, theme, tag);
            }
            let short = srv.status.split("  ").next().unwrap_or(srv.status);
            fixed(ui, 150.0, egui::Label::new(RichText::new(short).font(theme.body(theme.size.body - 0.5)).color(theme.phase(srv.phase))).truncate());
            ui.label(RichText::new(format!("{:>2}/{}", srv.players, srv.max)).font(theme.mono(theme.size.body - 0.5)).color(if srv.players > 0 { theme.cyan } else { theme.dim }));
            ui.add_space(10.0);
            ui.label(RichText::new(srv.game).font(theme.body(theme.size.body - 0.5)).color(theme.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                flags(ui, theme, srv.flags);
            });
        }
    }
}

/// A widget in a fixed width, from the left, so columns line up.
fn fixed(ui: &mut Ui, width: f32, widget: impl egui::Widget) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.available_height()), Sense::hover());
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| ui.add(widget));
}

/// The log panel, as today's: its filters, then lines.
pub fn log_panel(ui: &mut Ui, theme: &Theme, part: Part) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(egui::Button::selectable(true, format!("{} only", part.persona().tag)));
        ui.add(egui::Button::selectable(false, "Every part"));
        ui.separator();
        ui.label(RichText::new("Every server").color(theme.dim));
    });
    ui.separator();
    let font = theme.mono(theme.size.body - 0.5);
    for (time, tag, server, text, colour) in LOG.into_iter().filter(|line| line.1 == part.persona().tag) {
        let mut job = egui::text::LayoutJob::default();
        let mut add = |text: &str, colour: Color32| job.append(text, 0.0, egui::TextFormat::simple(font.clone(), colour));
        add(&format!("{time} "), theme.dim);
        add(&format!("{tag} "), theme.part(Part::from_tag(tag).unwrap_or(Part::Huragok)));
        if !server.is_empty() {
            add(&format!("[{server}] "), theme.dim);
        }
        let colour = match colour {
            Colour::Gray => theme.text,
            other => theme.visr(other),
        };
        add(text, colour);
        ui.add(egui::Label::new(job).truncate());
    }
}

/// A whole window: the top, the log panel at the bottom, and `body` between.
pub fn window(ui: &mut Ui, theme: &Theme, top_says: &Top, body: impl FnOnce(&mut Ui)) {
    let fill = egui::Frame::new().fill(theme.panel).inner_margin(egui::Margin::symmetric(8, 2));
    egui::Panel::top("lookbook-top").frame(fill).show(ui, |ui| top(ui, theme, top_says));
    egui::Panel::bottom("lookbook-log").frame(fill).exact_size(214.0).show(ui, |ui| log_panel(ui, theme, top_says.page.part()));
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::symmetric(8, 8))).show(ui, body);
}

/// The Servers page's list.
pub fn servers_list(ui: &mut Ui, theme: &Theme, fleet: &[Srv], rows: Rows, face_look: FaceLook, keys: bool) {
    heading(ui, theme, Page::Servers, "Every server: start, stop and restart them; open one for its console in the panel below.");
    every_row(ui, theme, fleet);
    ui.separator();
    for (i, srv) in fleet.iter().enumerate() {
        let key_number = (keys && i < 9).then_some(i + 1);
        server_row(ui, theme, srv, rows, face_look, &srv.name, None, key_number, i % 2 == 1);
    }
}

// ---- overlays ------------------------------------------------------------------------------------------------------

/// Draws `body` in a box at `rect`, on top of what's already drawn.
pub fn overlay(ui: &mut Ui, rect: Rect, frame: egui::Frame, body: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    frame.show(&mut child, |ui| {
        ui.set_width(ui.available_width());
        body(ui)
    });
}

/// The two looks for toasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toasts {
    /// Cards stacked bottom right, above the log panel: a coloured edge, a title, the words, a fuse.
    Cards,
    /// Slim lines top right under the tabs, each headed by the face and the Superintendent's words.
    Signs,
}

/// (face, notice, title, text, colour role, seconds left of how many)
const TOASTS: [(Face, &str, &str, &str, Colour, f32, f32); 3] = [
    (Face::Happy, "", "Forge · restart after the game", "Set: Forge restarts once this game ends (3 players on).", Colour::Cyan, 4.0, 6.0),
    (Face::Confused, "hero", "Snipers · a call for staff", "Delta: \"admin pls, someone is team killing\"", Colour::Yellow, 10.0, 12.0),
    (Face::Angry, "crime", "Snipers · Vergil banned Foxtrot", "threats, strike 1: banned for good. Lifted with unban.", Colour::Red, 11.5, 12.0),
];

pub fn toasts(ui: &mut Ui, theme: &Theme, style: Toasts, screen: Rect) {
    match style {
        Toasts::Cards => {
            let width = 380.0;
            let mut bottom = screen.max.y - 214.0 - 12.0;
            for (_, _, title, text, role, left, of) in TOASTS.iter().rev() {
                let colour = theme.visr(*role);
                let height = 64.0;
                let rect = Rect::from_min_max(pos2(screen.max.x - width - 14.0, bottom - height), pos2(screen.max.x - 14.0, bottom));
                ui.painter().rect_filled(rect.translate(vec2(0.0, 3.0)), 4.0, Color32::from_black_alpha(90));
                ui.painter().rect_filled(rect, CornerRadius::same(theme.radius), theme.raised);
                ui.painter().rect_stroke(rect, CornerRadius::same(theme.radius), Stroke::new(1.0, theme.line), StrokeKind::Inside);
                ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, colour);
                ui.painter().text(rect.min + vec2(12.0, 8.0), Align2::LEFT_TOP, *title, theme.body(theme.size.body + 0.5), colour);
                let galley = ui.painter().layout(text.to_string(), theme.body(theme.size.body - 0.5), theme.text, width - 24.0);
                ui.painter().galley(rect.min + vec2(12.0, 27.0), galley, theme.text);
                let fuse = Rect::from_min_size(pos2(rect.min.x + 3.0, rect.max.y - 2.0), vec2((width - 3.0) * left / of, 2.0));
                ui.painter().rect_filled(fuse, 0.0, colour.gamma_multiply(0.6));
                bottom -= height + 8.0;
            }
        }
        Toasts::Signs => {
            let width = 600.0;
            let mut y = screen.min.y + 168.0;
            for (face_shown, notice, title, text, role, left, of) in TOASTS {
                let colour = theme.visr(role);
                let rect = Rect::from_min_size(pos2(screen.max.x - width - 14.0, y), vec2(width, 46.0));
                ui.painter().rect_filled(rect.translate(vec2(0.0, 3.0)), 4.0, Color32::from_black_alpha(90));
                ui.painter().rect_filled(rect, CornerRadius::same(theme.radius), theme.sunken);
                ui.painter().rect_stroke(rect, CornerRadius::same(theme.radius), Stroke::new(1.0, colour.gamma_multiply(0.55)), StrokeKind::Inside);
                let paint = Paint::of(Style::Blocks, 1.0, 0.0, colour, theme.sky, theme.sunken);
                art::draw(ui, &art::face(face_shown, false), rect.min + vec2(7.0, 12.0), &paint);
                // The Superintendent's words (if the lore has some for it) and the title, then the plain words
                let mut x = rect.min.x + 48.0;
                let line_one = rect.min.y + 14.0;
                let words = lore::notice_text(notice).unwrap_or_default();
                if !words.is_empty() {
                    let r = ui.painter().text(pos2(x, line_one), Align2::LEFT_CENTER, words, lamps(16.0), colour);
                    x = r.right() + 10.0;
                }
                ui.painter().text(pos2(x, line_one), Align2::LEFT_CENTER, title, theme.body(theme.size.body), colour);
                let galley = ui.painter().layout_no_wrap(text.to_string(), theme.body(theme.size.body - 0.5), theme.text);
                let clip = Rect::from_min_max(rect.min, pos2(rect.max.x - 8.0, rect.max.y));
                ui.painter().with_clip_rect(clip).galley(pos2(rect.min.x + 48.0, rect.min.y + 24.0), galley, theme.text);
                let fuse = Rect::from_min_size(pos2(rect.min.x, rect.max.y - 2.0), vec2(width * left / of, 2.0));
                ui.painter().rect_filled(fuse, 0.0, colour.gamma_multiply(0.6));
                y += 54.0;
            }
        }
    }
}

/// The two places the palette opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteAt {
    /// In the middle, the window dimmed behind.
    Centre,
    /// Dropped from under the tabs, the page left as it is.
    Top,
}

/// (part, what it does, more, its key)
const ACTIONS: [(Part, &str, &str, &str); 7] = [
    (Part::Superintendent, "Restart Forge", "with a countdown for the 3 players on", ""),
    (Part::Superintendent, "Restart Forge after the game", "once this game ends", ""),
    (Part::Superintendent, "Restart every server", "each one that's up, with a countdown", ""),
    (Part::Superintendent, "Restart Big Team now", "no countdown: 14 players on, asks first", ""),
    (Part::Vergil, "Restore a player's votes", "!novote lifted (votes back)", ""),
    (Part::Huragok, "Restore the default for a setting", "the Huragok page's settings", ""),
    (Part::Huragok, "Show players' IPs", "this window only, until it closes", "X"),
];

pub fn palette(ui: &mut Ui, theme: &Theme, at: PaletteAt, screen: Rect) {
    let width = 640.0;
    let rect = match at {
        PaletteAt::Centre => {
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            Rect::from_min_size(pos2(screen.center().x - width / 2.0, screen.min.y + 140.0), vec2(width, 330.0))
        }
        PaletteAt::Top => Rect::from_min_size(pos2(screen.center().x - width / 2.0, screen.min.y + 96.0), vec2(width, 330.0)),
    };
    ui.painter().rect_filled(rect.translate(vec2(0.0, 6.0)), 6.0, Color32::from_black_alpha(120));
    let frame = egui::Frame::new()
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.amber.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(theme.radius.max(2)))
        .inner_margin(egui::Margin::same(10));
    overlay(ui, rect, frame, |ui| {
        // The search line, as typed so far
        let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        ui.painter().rect_filled(field, CornerRadius::same(theme.radius), theme.sunken);
        ui.painter().rect_stroke(field, CornerRadius::same(theme.radius), Stroke::new(1.0, theme.amber.gamma_multiply(0.7)), StrokeKind::Inside);
        let r = ui.painter().text(field.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "rest", theme.body(theme.size.body + 2.0), theme.text);
        ui.painter().line_segment([pos2(r.right() + 2.0, field.top() + 7.0), pos2(r.right() + 2.0, field.bottom() - 7.0)], Stroke::new(1.5, theme.amber));
        ui.painter().text(field.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, "type to find anything Huragok can do", theme.body(11.0), theme.dim);
        ui.add_space(6.0);
        for (i, (part, title, more, keys)) in ACTIONS.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            if i == 0 {
                ui.painter().rect_filled(row, CornerRadius::same(theme.radius), theme.amber.gamma_multiply(0.16));
                ui.painter().rect_filled(Rect::from_min_size(row.min, vec2(2.0, row.height())), 0.0, theme.amber);
            }
            let mut child = ui.new_child(UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            tag_chip(&mut child, theme, *part);
            child.label(RichText::new(*title).font(theme.body(theme.size.body + 0.5)).color(theme.text));
            child.label(RichText::new(*more).font(theme.body(theme.size.body - 1.0)).color(theme.dim));
            if !keys.is_empty() {
                child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| key(ui, theme, keys));
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (k, says) in [("Enter", "do it"), ("Up/Down", "move"), ("Esc", "close"), ("Ctrl+K", "opens this anywhere")] {
                key(ui, theme, k);
                ui.label(RichText::new(says).font(theme.body(11.0)).color(theme.dim));
                ui.add_space(6.0);
            }
        });
    });
}

/// The go-to list (`G`): busiest first, typed letters filter it.
pub fn goto(ui: &mut Ui, theme: &Theme, fleet: &[Srv], screen: Rect) {
    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(130));
    let width = 560.0;
    let mut order: Vec<(usize, &Srv)> = fleet.iter().enumerate().collect();
    order.sort_by_key(|(i, s)| (!s.up(), std::cmp::Reverse(s.players), *i));
    let rect = Rect::from_min_size(pos2(screen.center().x - width / 2.0, screen.min.y + 140.0), vec2(width, 60.0 + 28.0 * order.len() as f32 + 34.0));
    let frame = egui::Frame::new().fill(theme.raised).stroke(Stroke::new(1.0, theme.amber.gamma_multiply(0.6))).corner_radius(CornerRadius::same(theme.radius.max(2))).inner_margin(egui::Margin::same(10));
    overlay(ui, rect, frame, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Go to a server").font(theme.body(theme.size.body + 2.0)).color(theme.amber));
            ui.label(RichText::new("busiest first · type to narrow it").font(theme.body(11.0)).color(theme.dim));
        });
        ui.add_space(4.0);
        for (n, (i, srv)) in order.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            if n == 0 {
                ui.painter().rect_filled(row, CornerRadius::same(theme.radius), theme.amber.gamma_multiply(0.16));
            }
            let mut child = ui.new_child(UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            key(&mut child, theme, &(i + 1).to_string());
            lamp(&mut child, theme.phase(srv.phase));
            child.label(RichText::new(format!("{:>2}/{}", srv.players, srv.max)).font(theme.mono(theme.size.body)).color(if srv.players > 0 { theme.cyan } else { theme.dim }));
            child.label(RichText::new(&srv.name).font(theme.body(theme.size.body + 0.5)).color(theme.text));
            let what = if srv.game.is_empty() { srv.status } else { srv.game };
            child.label(RichText::new(what).font(theme.body(theme.size.body - 1.0)).color(theme.dim));
            child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| flags(ui, theme, srv.flags));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (k, says) in [("1-9", "straight to a server, from any page"), ("G", "this list"), ("Esc", "close")] {
                key(ui, theme, k);
                ui.label(RichText::new(says).font(theme.body(11.0)).color(theme.dim));
                ui.add_space(6.0);
            }
        });
    });
}

// ---- the Players page, a player opened ------------------------------------------------------------------------------

/// The two glyphs a player's ID can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Pinwheel,
    Patch,
}

pub fn glyph(ui: &mut Ui, theme: &Theme, kind: Glyph, id: &str, px: f32) -> Rect {
    let (grid, colour) = match kind {
        Glyph::Pinwheel => (art::pinwheel(id), theme.sky),
        Glyph::Patch => {
            let accents = [theme.sky, theme.violet, theme.cyan, theme.amber, Color32::from_rgb(0xc8, 0xcd, 0xd4)];
            let pick = (art::Bits::of(id).draw() >> 60) as usize % accents.len();
            (art::patch(id), accents[pick])
        }
    };
    let paint = art::glyph_paint(colour, theme.sunken, px);
    let size = paint.size(&grid, ui.ctx().pixels_per_point()) + vec2(12.0, 12.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(theme.radius), theme.sunken);
    art::draw(ui, &grid, rect.min + vec2(6.0, 6.0), &paint);
    rect
}

pub const BRAVO_ID: &str = "9f03aa71c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6";

pub fn players_page(ui: &mut Ui, theme: &Theme, kind: Glyph, shown: bool) {
    heading(ui, theme, Page::Players, "Who's on and who's been seen. Open one to warn, mute, kick or ban them, on every server.");
    ui.horizontal(|ui| {
        ui.label(RichText::new("Find a player").color(theme.text));
        let (field, _) = ui.allocate_exact_size(vec2(340.0, 22.0), Sense::hover());
        ui.painter().rect_filled(field, CornerRadius::same(theme.radius), theme.sunken);
        ui.painter().text(field.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, "a name, a player ID, or #4 (#4 Big Team)", theme.body(theme.size.body - 0.5), theme.dim);
        ui.add_space(20.0);
        // The session's IP switch
        let (word, colour) = if shown { ("IPs shown", theme.yellow) } else { ("IPs hidden", theme.green) };
        ui.label(RichText::new(word).color(colour));
        ui.add(egui::Button::new(if shown { "Hide IPs" } else { "Show IPs" }));
        key(ui, theme, "X");
        if shown {
            ui.label(RichText::new("until this window closes: mind your stream").font(theme.body(11.5)).color(theme.yellow));
        }
    });
    ui.add_space(4.0);
    section(ui, theme, "On now (5)", theme.sky);
    let others = [
        ("Alpha 1c5e08b2 (#1) [Big Team]", "member"),
        ("Bravo 9f03aa71 (#4) [Big Team]", "player"),
    ];
    for (i, (label, rank)) in others.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add(egui::Button::selectable(i == 1, RichText::new(*label).strong()));
            ui.label(RichText::new(*rank).color(theme.dim));
        });
    }
    // Bravo, opened in place
    egui::Frame::new()
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.line))
        .corner_radius(CornerRadius::same(theme.radius))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    glyph(ui, theme, kind, BRAVO_ID, 9.0);
                    ui.label(RichText::new("drawn from the ID").font(theme.body(10.5)).color(theme.dim));
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Bravo").font(theme.body(20.0)).color(theme.sky));
                        ui.label(RichText::new("player · on Big Team as #4 · Red").color(theme.dim));
                    });
                    egui::Grid::new("facts").num_columns(2).spacing(vec2(14.0, 3.0)).show(ui, |ui| {
                        let fact = |ui: &mut Ui, name: &str| {
                            ui.label(RichText::new(name).font(theme.body(theme.size.body - 0.5)).color(theme.dim));
                        };
                        fact(ui, "Player ID");
                        ui.label(RichText::new(BRAVO_ID).font(theme.mono(theme.size.body - 0.5)).color(theme.text));
                        ui.end_row();
                        fact(ui, "IP");
                        ui.horizontal(|ui| {
                            if shown {
                                ui.label(RichText::new("203.0.113.47").font(theme.mono(theme.size.body)).color(theme.text));
                                ui.label(RichText::new("(an example address)").font(theme.body(10.5)).color(theme.dim));
                            } else {
                                // Blocks the width of an address, so nothing of it shows
                                let (mask, _) = ui.allocate_exact_size(vec2(118.0, 14.0), Sense::hover());
                                for i in 0..4 {
                                    let r = Rect::from_min_size(pos2(mask.min.x + i as f32 * 30.0, mask.min.y + 2.0), vec2(25.0, 11.0));
                                    ui.painter().rect_filled(r, 1.0, theme.dim.gamma_multiply(0.7));
                                }
                                ui.label(RichText::new("hidden").font(theme.body(11.0)).color(theme.dim));
                            }
                        });
                        ui.end_row();
                        fact(ui, "Seen");
                        ui.label("first 2026-10-14 · last now · 41 visits");
                        ui.end_row();
                        fact(ui, "Names");
                        ui.label("Bravo, xBravox, Bravo Player");
                        ui.end_row();
                        fact(ui, "Strikes");
                        ui.label(RichText::new("rude: 1 (muted 1 day, 2026-11-28)").color(theme.cyan));
                        ui.end_row();
                        fact(ui, "Notes");
                        ui.label("Plays most evenings; asked about a clan tag.");
                        ui.end_row();
                    });
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for title in ["Warn", "Mute", "Unmute", "Kick", "Pardon", "Ban", "Unban"] {
                    ui.add(egui::Button::new(title));
                }
                ui.separator();
                ui.add(egui::Button::new("Strikes"));
                ui.add(egui::Button::new("Clear strikes"));
            });
        });
    ui.add_space(4.0);
    for (label, rank) in [("Charlie 4c1d9e2a (#7) [Snipers]", "moderator"), ("Delta 77e0b5c1 (#2) [Snipers]", "player"), ("Echo 2be6f0d3 (#3) [Swat]", "prospect")] {
        ui.horizontal(|ui| {
            ui.add(egui::Button::selectable(false, RichText::new(label).strong()));
            ui.label(RichText::new(rank).color(theme.dim));
        });
    }
    ui.add_space(8.0);
    section(ui, theme, "Other players' glyphs, for comparison", theme.dim);
    ui.horizontal(|ui| {
        for id in ["1c5e08b2", "4c1d9e2a", "77e0b5c1", "2be6f0d3", "0a9c3d6e", "e1f2a3b4", "5d5d5d5d", "c0ffee42"] {
            ui.vertical(|ui| {
                glyph(ui, theme, kind, &format!("{id}{}", &BRAVO_ID[8..]), 4.0);
                ui.label(RichText::new(id).font(theme.mono(10.0)).color(theme.dim));
            });
        }
    });
}

// ---- About ---------------------------------------------------------------------------------------------------------

pub fn about(ui: &mut Ui, theme: &Theme) {
    ui.horizontal(|ui| {
        placeholder(ui, theme, vec2(150.0, 150.0), "Huragok's mark: the host's art goes here");
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Huragok").font(theme.body(30.0)).color(theme.violet));
            ui.label(RichText::new("0.8.0 · keeps Project Reclaimer servers up, and watches over their players").color(theme.dim));
            ui.add_space(6.0);
            for part in Part::ALL {
                let persona = part.persona();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(persona.tag).font(theme.mono(theme.size.body)).color(theme.part(part)));
                    ui.label(RichText::new(persona.name).color(theme.part(part)));
                    ui.label(RichText::new(persona.does).color(theme.dim));
                });
            }
        });
    });
    ui.add_space(10.0);
    section(ui, theme, "Who made it, and the licence", theme.violet);
    for (label, text) in [
        ("(D33)", "Huragok by the Huragok contributors."),
        ("(D33)", "Free software under the GNU AGPL 3.0 or later, with the extra terms in NOTICE. No warranty."),
        ("(D33, P45)", "The source: <link>. In game, !source says where it is."),
        ("(D34)", "Many ideas come from ONI RCON by Arche Labs (viik), with features first built by ibigs, LLC (RifleJock). Huragok is written from scratch."),
        ("(D34)", "rcburke92, for the Flood map fact."),
    ] {
        placeholder_line(ui, theme, label, text);
        ui.add_space(3.0);
    }
    ui.add_space(6.0);
    section(ui, theme, "Halo, and what ships", theme.violet);
    for (label, text) in [
        ("(D34)", "Microsoft's notice for the Halo lines, with its link."),
        ("(D34)", "A fan project: not made, endorsed or supported by Microsoft, Halo Studios, or Project Reclaimer's developers."),
        ("(D40)", "The alert sound: <name>, by <author>, CC0, <link>."),
        ("(L1)", "Fonts: the ones picked, each with its licence (all SIL Open Font License 1.1)."),
    ] {
        placeholder_line(ui, theme, label, text);
        ui.add_space(3.0);
    }
    ui.add_space(8.0);
    ui.label(RichText::new(format!("{} {}", lore::SIGN_OFF, lore::MOTTO)).italics().color(theme.dim));
}

/// The About page as a box over the window.
pub fn about_dialog(ui: &mut Ui, theme: &Theme, screen: Rect) {
    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(160));
    let rect = Rect::from_center_size(screen.center() + vec2(0.0, -10.0), vec2(860.0, 640.0));
    let frame = egui::Frame::new().fill(theme.raised).stroke(Stroke::new(1.5, theme.violet.gamma_multiply(0.7))).corner_radius(CornerRadius::same(theme.radius.max(3))).inner_margin(egui::Margin::same(16));
    overlay(ui, rect, frame, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("About Huragok").font(theme.body(16.0)).color(theme.violet));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Button::new("Close"));
                key(ui, theme, "Esc");
            });
        });
        ui.separator();
        about(ui, theme);
    });
}

/// A label for a variant, in the margin of a sheet.
pub fn caption(ui: &mut Ui, theme: &Theme, title: &str, says: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme.body(14.0)).color(theme.amber));
        ui.label(RichText::new(says).font(theme.body(12.0)).color(theme.dim));
    });
}
