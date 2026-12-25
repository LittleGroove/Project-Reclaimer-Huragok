//! The window's boot (L2, picked 2026-12-03: A, Lights on). A sign board warms up lamp by lamp and tests
//! its lamps; the Superintendent's face wakes on it ([-.-], then [o_o]); HURAGOK lights letter by letter; in the full
//! boot Huragok's three parts take the board in turn, their art under it; the check rolls in under the board a line
//! at a time with PARDON OUR DUST! on the board; the board gives the verdict and the face takes the verdict's face.
//!
//! What's checked, each line's state, the verdict and when each comes are the clearance model's
//! (`service::clearance`), shared with `huragok console` (L3, which will print C's lines); this file only draws it,
//! at the theme's places, sizes and timings (`theme::BootLook`). The window is there underneath all along, its
//! servers already watched: the boot never holds anything back. Any key or a click skips it; 1-9, G, Ctrl+K (Cmd+K on
//! a Mac) and ? skip it and then do what they do. An alert while it plays waits for it to end (11 s at most), then
//! shows: nothing is lost.
//!
//! `window.boot` (full, quick or off; full by default) is the service's, read as the window opens
//! (`Request::Boot`); the very first start plays the full boot whatever it says, and counts as played as it starts.
//!
//! Behaviour from ONI RCON's spec, `design/oni-rcon/01` §1-§5, never its code; none of its words, scenes or art. The
//! scenes' art is Huragok's own, drawn in code from grids (no Halo images), each marked as the placeholder the host's
//! own picture replaces: the art store's `boot.huragok`, `boot.superintendent` and `boot.vergil` (P43).

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align2, Color32, Event, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, vec2};
use lore::{Face, Part};
use service::clearance::{self, BootView, Check, Facts, Known, Mode, Said, Service};
use service::ipc::{Reply, Request};

use crate::art::{self, Grid, Paint, Style, mix};
use crate::link::Connection;
use crate::overlays::PALETTE_KEY;
use crate::theme::{BootLook, Theme};
use crate::{Asked, Gui};

/// Huragok's three parts in the order the full boot shows them, each with the art store's slot the host's own picture
/// goes in.
pub const SCENES: [(Part, &str); 3] = [(Part::Huragok, "boot.huragok"), (Part::Superintendent, "boot.superintendent"), (Part::Vergil, "boot.vergil")];

/// Invented player IDs for Vergil's stand-in: three players' pinwheels (Huragok's own glyph, P39).
const PLAYERS: [&str; 3] = [
    "9f03aa71c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6",
    "1c5e08b2c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6",
    "77e0b5c1a3f94d2e8b6c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f1a",
];

/// This computer's name, for the board: as the system says it, else "this computer".
pub fn machine() -> String {
    let named = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    named.unwrap_or_else(|| "this computer".into())
}

// ---- one boot ------------------------------------------------------------------------------------------------------

/// One boot, playing: its check, when it began, and whether it was skipped.
#[derive(Clone, Debug)]
pub struct Boot {
    check: Check,
    /// The window's clock as it began.
    began: f64,
    /// This computer's name, on the board.
    machine: String,
    /// When a key or a click skipped it (seconds into it).
    skipped: Option<f64>,
}

impl Boot {
    /// A boot of `mode` (full or quick) beginning at `now` on the window's clock.
    pub fn new(mode: Mode, theme: &Theme, now: f64, machine: &str) -> Boot {
        let timing = if mode == Mode::Full { theme.boot.full } else { theme.boot.quick };
        Boot { check: Check::new(mode, timing), began: now, machine: machine.into(), skipped: None }
    }

    /// Full or quick.
    pub fn mode(&self) -> Mode {
        self.check.mode()
    }

    /// Seconds into it at `now`.
    pub fn t(&self, now: f64) -> f64 {
        now - self.began
    }

    /// Its check.
    pub fn check(&self) -> &Check {
        &self.check
    }

    /// What's known at `now`.
    pub fn observe(&mut self, now: f64, known: &Known) {
        let t = self.t(now);
        self.check.observe(t, known);
    }

    /// Skipped at `now`: the window at once.
    pub fn skip(&mut self, now: f64) {
        if self.skipped.is_none() {
            self.skipped = Some(self.t(now));
        }
    }

    /// Whether it's over at `now`: skipped, or faded into the window.
    pub fn over(&self, now: f64) -> bool {
        self.skipped.is_some() || self.t(now) >= self.check.ends()
    }

    /// The scene showing at `t`: its number, how far into it, how long it lasts.
    fn scene(&self, t: f64) -> Option<(usize, f64, f64)> {
        let starts = self.check.timing().scenes(self.mode())?;
        (0..3).find(|i| t >= starts[*i] && t < starts[i + 1]).map(|i| (i, t - starts[i], starts[i + 1] - starts[i]))
    }

    /// The verdict, once it has come at `t`.
    fn verdict(&self, t: f64) -> Option<&clearance::Verdict> {
        self.check.verdict().filter(|verdict| t >= verdict.at)
    }

    /// What the board says at `t`, in words (for a screen reader, and the tests): HURAGOK, then a scene's part and what
    /// it does, or PARDON OUR DUST! and what's checked, or the verdict and what it means.
    pub fn board_words(&self, t: f64) -> String {
        let said = if let Some((i, _, _)) = self.scene(t) {
            let persona = SCENES[i].0.persona();
            format!("{} · {}", persona.name.to_uppercase(), persona.does)
        } else if let Some(verdict) = self.verdict(t) {
            format!("{} · {}", lore::notice_text(verdict.outcome.notice()).unwrap_or_default(), verdict.words)
        } else if t >= self.check.starts() {
            format!("{} · {}", lore::notice_text(clearance::CHECKING).unwrap_or_default(), self.check.checking())
        } else {
            String::new()
        };
        if said.is_empty() { "HURAGOK".into() } else { format!("HURAGOK · {said}") }
    }

    /// The face on the board at `t`.
    fn face(&self, look: &BootLook, t: f64) -> Face {
        if let Some(verdict) = self.verdict(t) {
            verdict.outcome.face()
        } else if self.mode() == Mode::Full && t < look.awake {
            Face::Sleeping
        } else {
            Face::Neutral
        }
    }
}

// ---- drawing: a moment's place and a pen ---------------------------------------------------------------------------

/// Where a moment is drawn: its top left, its scale (the boot's own size to the room it has), its clip.
#[derive(Clone, Copy)]
struct At<'a> {
    min: Pos2,
    s: f32,
    clip: Rect,
    theme: &'a Theme,
}

impl<'a> At<'a> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.min + vec2(x, y) * self.s
    }

    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), vec2(w, h) * self.s)
    }

    /// A layer over `ui` at `opacity`.
    fn layer(&self, ui: &mut Ui, opacity: f32) -> Ui {
        let mut layer = ui.new_child(UiBuilder::new().max_rect(self.clip));
        layer.set_clip_rect(self.clip);
        layer.multiply_opacity(opacity.clamp(0.0, 1.0));
        layer
    }

    fn pen<'u>(&self, ui: &'u Ui) -> Pen<'u, 'a> {
        Pen { ui, at: *self }
    }
}

/// Draws in the boot's own points, scaled to its room.
struct Pen<'u, 'a> {
    ui: &'u Ui,
    at: At<'a>,
}

impl Pen<'_, '_> {
    fn theme(&self) -> &Theme {
        self.at.theme
    }

    fn painter(&self) -> &egui::Painter {
        self.ui.painter()
    }

    fn s(&self) -> f32 {
        self.at.s
    }

    fn fill(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, colour: Color32) {
        self.painter().rect_filled(self.at.r(x, y, w, h), radius * self.s(), colour);
    }

    fn edge(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, width: f32, colour: Color32) {
        let stroke = Stroke::new((width * self.s()).max(0.75), colour);
        self.painter().rect_stroke(self.at.r(x, y, w, h), radius * self.s(), stroke, StrokeKind::Inside);
    }

    fn dot(&self, x: f32, y: f32, r: f32, colour: Color32) {
        self.painter().circle_filled(self.at.p(x, y), r * self.s(), colour);
    }

    fn body(&self, size: f32) -> FontId {
        self.theme().body(size * self.s())
    }

    fn mono(&self, size: f32) -> FontId {
        self.theme().mono(size * self.s())
    }

    fn sign(&self, size: f32) -> FontId {
        self.theme().sign(size * self.s())
    }

    /// Text at (x, y); returns its width in the boot's points.
    fn text(&self, x: f32, y: f32, align: Align2, text: &str, font: FontId, colour: Color32) -> f32 {
        self.painter().text(self.at.p(x, y), align, text, font, colour).width() / self.s()
    }

    /// How wide `text` is, in the boot's points.
    fn width(&self, text: &str, font: FontId) -> f32 {
        self.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x / self.s()
    }

    /// Spaced capitals; returns the width.
    fn spaced(&self, x: f32, y: f32, text: &str, font: FontId, colour: Color32, spacing: f32) -> f32 {
        let mut job = LayoutJob::default();
        job.append(text, 0.0, TextFormat { font_id: font, color: colour, extra_letter_spacing: spacing * self.s(), ..Default::default() });
        let galley = self.painter().layout_job(job);
        let width = galley.size().x / self.s();
        self.painter().galley(self.at.p(x, y), galley, colour);
        width
    }

    /// Words wrapped `width` points wide.
    fn wrapped(&self, x: f32, y: f32, width: f32, text: &str, font: FontId, colour: Color32) {
        let galley = self.painter().layout(text.to_string(), font, colour, width * self.s());
        self.painter().galley(self.at.p(x, y), galley, colour);
    }

    /// Sign lettering that lights letter by letter: `lit` (0 to 1) of its letters lit, the rest faintly there.
    fn lit(&self, x: f32, y: f32, text: &str, size: f32, colour: Color32, lit: f32) {
        let font = self.sign(size);
        self.painter().text(self.at.p(x, y), Align2::LEFT_TOP, text, font.clone(), mix(self.theme().sunken, colour, 0.16));
        let count = text.chars().count();
        let on = ((lit.clamp(0.0, 1.0) * count as f32).floor() as usize).min(count);
        let lit_text: String = text.chars().take(on).collect();
        self.painter().text(self.at.p(x, y), Align2::LEFT_TOP, lit_text, font, colour);
    }

    /// A picture from a grid, its `paint.px` in the boot's points a cell.
    fn art(&self, grid: &Grid, x: f32, y: f32, paint: Paint) {
        let paint = Paint { px: paint.px * self.s(), ..paint };
        art::draw(self.ui, grid, self.at.p(x, y), &paint);
    }

    /// A state lamp: a soft halo round a bright core.
    fn lamp(&self, x: f32, y: f32, r: f32, colour: Color32) {
        self.dot(x, y, r * 1.9, colour.gamma_multiply(0.18));
        self.dot(x, y, r, colour);
    }

    /// Still asking: four small lamps round a centre, one lit, going round eight times a second.
    fn asking(&self, x: f32, y: f32, r: f32, colour: Color32, t: f64) {
        let lit = ((t * 8.0).floor() as i64).rem_euclid(4) as usize;
        for i in 0..4 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_2 - std::f32::consts::FRAC_PI_2;
            let c = if i == lit { colour } else { mix(self.theme().sunken, colour, 0.28) };
            self.dot(x + angle.cos() * r * 0.62, y + angle.sin() * r * 0.62, r * 0.34, c);
        }
    }

    /// A dotted leader from `from` to `to` at `y`.
    fn leader(&self, from: f32, to: f32, y: f32, colour: Color32) {
        let mut x = from;
        while x < to {
            self.dot(x, y, 0.9, colour);
            x += 7.0;
        }
    }

    /// Where the host's own picture goes: a magenta edge and its label, unmistakably a placeholder over Huragok's own
    /// stand-in.
    fn placeholder(&self, (x, y, w, h): (f32, f32, f32, f32), slot: &str) {
        let theme = self.theme();
        self.edge((x, y, w, h), 0.0, 1.5, theme.magenta.gamma_multiply(0.85));
        let font = self.body(11.0);
        let fits = |label: &String| self.width(label, font.clone()) + 14.0 <= w;
        let label = [format!("PLACEHOLDER: the host's art here ({slot})"), format!("PLACEHOLDER ({slot})"), "PLACEHOLDER".to_string()]
            .into_iter()
            .find(fits)
            .unwrap_or_else(|| "ART".to_string());
        let width = self.width(&label, font.clone());
        self.fill((x + 1.5, y + 1.5, width + 12.0, 18.0), 0.0, theme.bg);
        self.text(x + 7.5, y + 3.5, Align2::LEFT_TOP, &label, font, theme.magenta);
    }

    /// A key cap; returns its width.
    fn key(&self, x: f32, y: f32, text: &str, alpha: f32) -> f32 {
        let theme = self.theme();
        let font = self.mono(12.0);
        let width = self.width(text, font.clone()) + 10.0;
        self.fill((x, y, width, 19.0), 3.0, theme.raised.gamma_multiply(alpha));
        self.edge((x, y, width, 19.0), 3.0, 1.0, theme.line.gamma_multiply(alpha));
        self.text(x + width / 2.0, y + 9.5, Align2::CENTER_CENTER, text, font, theme.dim.gamma_multiply(alpha));
        width
    }

    /// A line of key caps and words, centred on `centre`.
    fn keys_line(&self, centre: f32, y: f32, pieces: &[(bool, &str)]) {
        let font = self.body(13.0);
        let widths: Vec<f32> = pieces.iter().map(|(key, text)| if *key { self.width(text, self.mono(12.0)) + 10.0 } else { self.width(text, font.clone()) }).collect();
        let total: f32 = widths.iter().sum::<f32>() + 6.0 * (pieces.len() as f32 - 1.0);
        let mut x = centre - total / 2.0;
        for ((key, text), width) in pieces.iter().zip(widths) {
            if *key {
                self.key(x, y, text, 1.0);
            } else {
                self.text(x, y + 9.5, Align2::LEFT_CENTER, text, font.clone(), self.theme().dim);
            }
            x += width + 6.0;
        }
    }
}

/// Smoothly from 0 to 1 as `x` goes from 0 to 1.
fn ease(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// `x` (0 to 1) in `steps` steps: a picture that changes is a handful of pictures, each made once.
fn step(x: f64, steps: u32) -> f32 {
    (x.clamp(0.0, 1.0) * steps as f64).floor() as f32 / steps as f32
}

/// A fixed number in 0 to 1 for each cell, so lamps light in the same order every time.
fn noise(x: usize, y: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65536.0
}

/// `grid` with only some of its lit lamps on: those whose turn (a fixed number per cell, earlier rows sooner) is below
/// `amount` (0 to 1).
fn reveal(grid: &Grid, amount: f32) -> Grid {
    let mut out = grid.clone();
    for y in 0..grid.h {
        for x in 0..grid.w {
            let tone = grid.get(x, y);
            let turn = 0.55 * noise(x, y) + 0.45 * (y as f32 / grid.h as f32);
            if tone != 0 && tone != 3 && turn >= amount {
                out.set(x, y, 0);
            }
        }
    }
    out
}

// ---- the scenes: Huragok's three parts, Huragok's own stand-ins ------------------------------------------------------

/// Huragok's stand-in: three rings of lamps joined by lines that light from the left, a break mended. Abstract,
/// Huragok's own; the host's picture goes in its place. Tones 1 the line, 2 a glint.
fn mend(lit: f32) -> Grid {
    let mut grid = Grid::new(41, 13);
    let reach = (lit.clamp(0.0, 1.0) * 41.0).floor() as i32;
    for cx in [4i32, 20, 36] {
        if cx != 4 && reach < cx - 3 {
            continue;
        }
        for y in 0..13i32 {
            for x in (cx - 3)..=(cx + 3) {
                let d = (x - cx).pow(2) + (y - 6).pow(2);
                if (5..=10).contains(&d) {
                    grid.set(x as usize, y as usize, 1);
                } else if d == 0 {
                    grid.set(x as usize, y as usize, 2);
                }
            }
        }
    }
    for x in 0..41i32 {
        if ((8..=16).contains(&x) || (24..=32).contains(&x)) && x <= reach {
            grid.set(x as usize, 6, 1);
        }
    }
    grid
}

/// A glyph's bright cells (tone 3) as tone 4: lamps take tone 3 for the screen behind, unlit.
fn bright_as_lit(grid: &Grid) -> Grid {
    let mut out = grid.clone();
    for y in 0..grid.h {
        for x in 0..grid.w {
            if grid.get(x, y) == 3 {
                out.set(x, y, 4);
            }
        }
    }
    out
}

/// A scene's stand-in inside (x, y, w, h), `progress` (0 to 1) into it, as lamps.
fn scene_art(pen: &Pen, part: Part, (x, y, w, h): (f32, f32, f32, f32), progress: f64, look: &BootLook) {
    let theme = pen.theme();
    match part {
        Part::Huragok => {
            let px = (w / 41.0).min(h / 13.0) * 0.8;
            let grid = mend(step(progress / look.mend_over, 24));
            pen.art(&grid, x + (w - 41.0 * px) / 2.0, y + (h - 13.0 * px) / 2.0, Paint::of(Style::Lamps, px, 1.0, theme.violet, theme.sky, theme.sunken));
        }
        Part::Superintendent => {
            // Its eight faces, two rows of four, each lit in its turn in its mood's colour
            let gap = w * 0.04;
            let px = ((w - 3.0 * gap) / 4.0 / 32.0).min((h - gap) / 2.0 / 22.0) * 0.9;
            let (fw, fh) = (32.0 * px, 22.0 * px);
            let left = x + (w - 4.0 * fw - 3.0 * gap) / 2.0;
            let top = y + (h - 2.0 * fh - gap) / 2.0;
            for (i, face) in lore::FACES.into_iter().enumerate() {
                let lit = progress * 2.0 >= (i as f64 + 1.0) / 8.0;
                let grid = if lit { art::face(face, false) } else { Grid::new(32, 22) };
                let paint = Paint { style: Style::Lamps, glow: 1.0, ..crate::face::paint(theme, face, px, 0.0) };
                pen.art(&grid, left + (i % 4) as f32 * (fw + gap), top + (i / 4) as f32 * (fh + gap), paint);
            }
        }
        Part::Vergil => {
            // Three players' glyphs in Vergil's sky (P39's pinwheels), lit one after another
            let gap = w * 0.08;
            let px = ((w - 2.0 * gap) / 3.0 / 8.0).min(h / 8.0) * 0.8;
            let side = 8.0 * px;
            let left = x + (w - 3.0 * side - 2.0 * gap) / 2.0;
            for (i, id) in PLAYERS.iter().enumerate() {
                let lit = progress * 2.2 >= (i as f64 + 1.0) / 3.0;
                let grid = if lit { bright_as_lit(&art::pinwheel(id)) } else { Grid::new(8, 8) };
                let unlit = mix(theme.sunken, theme.sky, 0.12);
                let mut paint = Paint { style: Style::Lamps, glow: 0.8, unlit, ..art::glyph_paint(theme.sky, theme.sunken, px) };
                paint.tones[3] = theme.sky;
                pen.art(&grid, left + i as f32 * (side + gap), y + (h - side) / 2.0, paint);
            }
        }
    }
}

// ---- A: lights on --------------------------------------------------------------------------------------------------

/// One moment of `boot`, `t` seconds into it, drawn into `rect` (the boot's own size scaled to fit, centred; its
/// ground fills the rest). Nothing once it's over. The lookbook draws it this way too.
pub fn paint(ui: &mut Ui, theme: &Theme, rect: Rect, boot: &Boot, t: f64) {
    if boot.skipped.is_some_and(|at| t >= at) || t >= boot.check.ends() {
        return;
    }
    let look = &theme.boot;
    let [w, h] = look.size;
    let s = (rect.width() / w).min(rect.height() / h);
    let min = rect.center() - vec2(w, h) * s / 2.0;
    let fades = boot.check.fades();
    let opacity = if t > fades { 1.0 - ease((t - fades) / boot.check.timing().fade) } else { 1.0 };
    let at = At { min, s, clip: rect.intersect(ui.clip_rect()), theme };
    let mut over = at.layer(ui, opacity);
    over.painter().rect_filled(rect, 0.0, theme.bg);
    lights_on(&mut over, at, boot, t);
    // What it says, for a screen reader and the tests: the board, then each line shown
    let id = Id::unique(("huragok-boot", (rect.min.x * 4.0) as i64, (rect.min.y * 4.0) as i64));
    let (bx, by, bw, bh) = tuple(look.board);
    let board = over.interact(at.r(bx, by, bw, bh), id.with("board"), Sense::hover());
    let words = boot.board_words(t);
    board.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, words.clone()));
    for (i, line) in boot.check.lines().iter().enumerate() {
        if t < boot.check.shown(i) {
            break;
        }
        let (top, step) = line_place(look, boot.check.lines().len(), i);
        let row = over.interact(at.r(look.lines[0] - 10.0, top, look.lines[2] - look.lines[0] + 10.0, step), id.with(("line", i)), Sense::hover());
        let said = format!("{}: {}", line.named(), line.said.text());
        row.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, said.clone()));
    }
}

fn tuple([x, y, w, h]: [f32; 4]) -> (f32, f32, f32, f32) {
    (x, y, w, h)
}

/// Where line `i` of `count` goes: its top, and the room each takes (less than the most when many must fit).
fn line_place(look: &BootLook, count: usize, i: usize) -> (f32, f32) {
    let [_, _, _, top, most, bottom] = look.lines;
    let step = most.min((bottom - top) / count.max(1) as f32);
    (top + i as f32 * step, step)
}

fn lights_on(ui: &mut Ui, at: At, boot: &Boot, t: f64) {
    let theme = at.theme;
    let look = &theme.boot;
    let full = boot.mode() == Mode::Full;
    let power = if full { ease(t / look.power) } else { ease(t / boot.check.timing().intro) };
    {
        let pen = at.pen(ui);
        let board = tuple(look.board);
        pen.fill(board, theme.radius as f32, mix(theme.bg, theme.sunken, power));
        pen.edge(board, theme.radius as f32, 1.0, mix(theme.bg, theme.line, power));
        // How skipping is offered, and a fuse for the time left
        let keys = [(true, "any key"), (false, "or a click skips  ·"), (true, "1-9"), (true, "G"), (true, PALETTE_KEY), (true, "?"), (false, "skip and do what they do in the window")];
        pen.keys_line(look.size[0] / 2.0, look.keys, &keys);
        let left = (1.0 - t / boot.check.ends()).clamp(0.0, 1.0) as f32;
        pen.fill((0.0, look.fuse[0], look.size[0] * left, look.fuse[1]), 0.0, theme.amber.gamma_multiply(0.45));
    }
    let board = at.layer(ui, power);
    {
        let pen = at.pen(&board);
        board_face(&pen, boot, t);
        board_words(&pen, boot, t);
    }
    if let Some((i, into, length)) = boot.scene(t) {
        let opacity = ease((into / look.scene_fade).min((length - into) / look.scene_fade));
        let layer = at.layer(ui, opacity);
        let pen = at.pen(&layer);
        let (part, slot) = SCENES[i];
        let panel = tuple(look.scene);
        let (x, y, w, h) = panel;
        pen.fill(panel, theme.radius as f32, theme.sunken);
        let [side, top, bottom] = look.scene_inset;
        match art::host_image(layer.ctx(), slot) {
            Some(own) => art::draw_picture(&layer, &own, at.r(x + side, y + side, w - 2.0 * side, h - 2.0 * side), Color32::WHITE),
            None => {
                scene_art(&pen, part, (x + side, y + top, w - 2.0 * side, h - top - bottom), into / length, look);
                pen.placeholder(panel, slot);
            }
        }
    }
    if t >= boot.check.starts() {
        let pen = at.pen(ui);
        lines(&pen, boot, t);
    }
}

/// The face on the board: lamps come on, are tested, then light as the face, which wakes; at the verdict it takes the
/// verdict's face. The host's own picture of a face stands in for its lamps once it's awake.
fn board_face(pen: &Pen, boot: &Boot, t: f64) {
    let theme = pen.theme();
    let look = &theme.boot;
    let [x, y, px] = look.face;
    let full = boot.mode() == Mode::Full;
    let (cols, rows) = (art::FACE_W, art::FACE_H);
    if full && t < look.power {
        // The lamps come on, in reading order
        let on = ((t / look.power) * (cols * rows) as f64) as usize;
        for i in 0..on.min(cols * rows) {
            let (cx, cy) = ((i % cols) as f32, (i / cols) as f32);
            pen.dot(x + (cx + 0.5) * px, y + (cy + 0.5) * px, px * 0.36, mix(theme.sunken, theme.amber, 0.22));
        }
        return;
    }
    if full && t < look.wake[0] {
        // The lamp test: every lamp lit, twice
        let on = look.lamp_test.iter().any(|[from, to]| t >= *from && t < *to);
        let mut grid = Grid::new(cols, rows);
        if on {
            for cy in 0..rows {
                for cx in 0..cols {
                    grid.set(cx, cy, 1);
                }
            }
        }
        pen.art(&grid, x, y, Paint::of(Style::Lamps, px, 1.0, theme.amber, theme.sky, theme.sunken));
        return;
    }
    let face = boot.face(look, t);
    let awake = !full || t >= look.awake;
    if awake && let Some(own) = art::host_image(pen.ui.ctx(), art::face_slot(face)) {
        art::draw_picture(pen.ui, &own, pen.at.r(x, y, cols as f32 * px, rows as f32 * px), Color32::WHITE);
        return;
    }
    let [first, every, shut] = look.blink;
    let blink = t > first && boot.verdict(t).is_none() && (t - first) % every < shut;
    let mut grid = art::face(face, blink);
    if !awake {
        grid = reveal(&grid, step((t - look.wake[0]) / look.wake[1], 16));
    }
    pen.art(&grid, x, y, crate::face::paint(theme, face, px, 0.0));
}

/// The board's words: HURAGOK, then what's showing (a scene's part, PARDON OUR DUST! while checking, the verdict).
fn board_words(pen: &Pen, boot: &Boot, t: f64) {
    let theme = pen.theme();
    let look = &theme.boot;
    let full = boot.mode() == Mode::Full;
    let [from, over] = look.name_lights;
    let name = if full { ((t - from) / over).clamp(0.0, 1.0) as f32 } else { 1.0 };
    let [nx, ny, size] = look.name;
    pen.lit(nx, ny, "HURAGOK", size, theme.violet, name);
    if name >= 1.0 {
        let [sx, sy, size] = look.subtitle;
        let subtitle = format!("{} · for Project Reclaimer's dedicated servers · on {}", env!("CARGO_PKG_VERSION"), boot.machine);
        pen.text(sx, sy, Align2::LEFT_TOP, &subtitle, pen.body(size), theme.dim);
    }
    let [x, y, size] = look.notice;
    let [wx, wy, width, words] = look.words;
    if let Some((i, _, _)) = boot.scene(t) {
        let part = SCENES[i].0;
        pen.text(x, y, Align2::LEFT_TOP, &part.persona().name.to_uppercase(), pen.sign(size), theme.part(part));
        pen.wrapped(wx, wy, width, part.persona().does, pen.body(words), theme.text);
    } else if let Some(verdict) = boot.verdict(t) {
        let colour = theme.visr(verdict.outcome.colour());
        pen.text(x, y, Align2::LEFT_TOP, lore::notice_text(verdict.outcome.notice()).unwrap_or_default(), pen.sign(size), colour);
        pen.wrapped(wx, wy, width, &verdict.words, pen.body(words), theme.text);
    } else if t >= boot.check.starts() {
        pen.text(x, y, Align2::LEFT_TOP, lore::notice_text(clearance::CHECKING).unwrap_or_default(), pen.sign(size), theme.amber);
        pen.wrapped(wx, wy, width, &boot.check.checking(), pen.body(words), theme.dim);
    }
}

/// The check under the board, a line at a time: a lamp, what's checked, a leader, what it found.
fn lines(pen: &Pen, boot: &Boot, t: f64) {
    let theme = pen.theme();
    let look = &theme.boot;
    let [lamp_x, label_x, right, ..] = look.lines;
    let [label_size, value_size] = look.line_text;
    let lines = boot.check.lines();
    for (i, line) in lines.iter().enumerate() {
        let shown = boot.check.shown(i);
        if t < shown {
            break;
        }
        let alpha = ((t - shown) / look.line_in).clamp(0.0, 1.0) as f32;
        let (y, step) = line_place(look, lines.len(), i);
        let scale = (step / look.lines[4]).clamp(0.6, 1.0);
        let mid = y + step * 0.45;
        let (colour, value) = match &line.said {
            Said::Is(state, text) => (theme.visr(state.colour()).gamma_multiply(alpha), text.as_str()),
            Said::Asking(text) => (theme.dim.gamma_multiply(alpha), text.as_str()),
        };
        match &line.said {
            Said::Is(..) => pen.lamp(lamp_x, mid, 4.5 * scale, colour),
            Said::Asking(_) => pen.asking(lamp_x, mid, 9.0 * scale, theme.cyan, t),
        }
        let mut x = label_x;
        let text_top = mid - 8.5 * scale;
        if let Some(key) = line.key {
            x += pen.key(x, mid - 9.5, &key.to_string(), alpha) + 8.0;
        }
        x += pen.spaced(x, text_top, &line.label.to_uppercase(), pen.body(label_size * scale), theme.text.gamma_multiply(alpha), 1.2);
        let value_w = pen.text(right, text_top, Align2::RIGHT_TOP, value, pen.mono(value_size * scale), colour);
        pen.leader(x + 12.0, right - value_w - 10.0, mid + 1.0, theme.line.gamma_multiply(alpha));
    }
}

// ---- in the window -------------------------------------------------------------------------------------------------

/// The window's boot as it opens: the boot playing, and what's asked of the service for it.
#[derive(Default)]
pub(crate) struct Opening {
    /// A boot plays as the window opens (the program's window; a test's when it asks).
    wanted: bool,
    /// The boot playing.
    pub(crate) boot: Option<Boot>,
    /// The service's word on the boot (`Request::Boot`), once it came.
    pub(crate) view: Option<BootView>,
    /// `Request::Boot` asked, its answer awaited: when.
    asked: Option<f64>,
    /// Which boot plays is settled: the service's word came, or the wait for it ran out (the full one plays).
    decided: bool,
    /// The service is told the full boot played, or there's nothing to tell.
    told: bool,
    /// How long the first answer took, ms.
    answered_in: Option<u64>,
    /// The start-up check's facts, or why there are none.
    facts: Option<Result<Facts, String>>,
    /// `Request::Clearance` asked.
    facts_asked: bool,
    /// This computer's name, for the board.
    machine: String,
}

impl Opening {
    /// A boot plays as the window next draws, on this computer (`machine` for the board).
    pub(crate) fn want(&mut self, machine: &str) {
        self.wanted = true;
        self.machine = machine.into();
    }
}

/// The boot's part of a frame, before the page is drawn: started as the window opens, told what's known, its keys and
/// clicks taken; over once it ends or is skipped.
pub(crate) fn frame(gui: &mut Gui, ctx: &egui::Context, now: f64) {
    let theme = gui.theme;
    if std::mem::take(&mut gui.opening.wanted) {
        // The full boot until the service says otherwise (it's the default, and the very first start's)
        gui.opening.boot = Some(Boot::new(Mode::Full, theme, now, &gui.opening.machine));
        gui.opening.asked = Some(now);
        gui.ask(Request::Boot { played: false }, Asked::Boot);
    }
    let Some(boot) = &gui.opening.boot else { return };
    let t = boot.t(now);
    let mode = boot.mode();
    if !gui.opening.decided && t > theme.boot.decide {
        gui.opening.decided = true;
    }
    if gui.model.up() {
        let opening = &mut gui.opening;
        let ask_view = opening.asked.is_none() && (!opening.decided || (mode == Mode::Full && !opening.told));
        if ask_view {
            // Asked again now the service answers; once the full boot plays, it's told so
            let played = opening.decided && mode == Mode::Full;
            opening.told |= played;
            opening.asked = Some(now);
            gui.ask(Request::Boot { played }, Asked::Boot);
        }
        if !gui.opening.facts_asked {
            gui.opening.facts_asked = true;
            gui.ask(Request::Clearance, Asked::Clearance);
        }
    }
    let service = match &gui.model.connection {
        Connection::Up => Service::Up,
        Connection::Connecting => Service::Reaching,
        Connection::NotRunning | Connection::Starting => Service::Starting,
        Connection::Lost(why) => Service::Lost(why.clone()),
        Connection::Older => Service::Lost(crate::OLDER.to_string()),
    };
    let status = gui.model.snapshot.as_ref().map(|snapshot| &snapshot.status);
    let facts = gui.opening.facts.clone();
    let known = Known { service: &service, answered_in: gui.opening.answered_in, status, facts: facts.as_ref(), version: env!("CARGO_PKG_VERSION") };
    if let Some(boot) = &mut gui.opening.boot {
        boot.observe(now, &known);
    }
    keys(gui, ctx, now);
    if gui.opening.boot.as_ref().is_some_and(|boot| boot.over(now)) {
        gui.boot_over(now);
    }
}

/// The service's word on the boot: the first time, it settles which boot plays (if it came soon enough).
pub(crate) fn answered_view(gui: &mut Gui, reply: Result<Reply, String>) {
    let now = gui.now;
    let asked_at = gui.opening.asked.take().unwrap_or(now);
    let Ok(Reply { boot: Some(view), .. }) = reply else { return };
    if gui.opening.answered_in.is_none() {
        gui.opening.answered_in = Some(((now - asked_at).max(0.0) * 1000.0).round() as u64);
    }
    let plays = view.plays();
    gui.opening.view = Some(view);
    if gui.opening.decided {
        return;
    }
    gui.opening.decided = true;
    match plays {
        Mode::Full => {}
        Mode::Quick => {
            gui.opening.told = true;
            gui.opening.boot = Some(Boot::new(Mode::Quick, gui.theme, now, &gui.opening.machine));
        }
        Mode::Off => {
            gui.opening.told = true;
            gui.boot_over(now);
        }
    }
}

/// The start-up check's facts, or why there are none.
pub(crate) fn answered_facts(gui: &mut Gui, reply: Result<Reply, String>) {
    gui.opening.facts = Some(match reply {
        Ok(Reply { clearance: Some(facts), .. }) => Ok(facts),
        Ok(reply) => Err(reply.message),
        Err(why) => Err(why),
    });
}

/// Whether a key skips the boot and then does its job in the window: 1-9, G, Ctrl+K (Cmd+K on a Mac) and ?.
fn passes(key: Key, modifiers: egui::Modifiers) -> bool {
    const NUMBERS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    NUMBERS.contains(&key) || key == Key::G || key == Key::Questionmark || (key == Key::K && modifiers.command) || (key == Key::Slash && modifiers.shift)
}

/// The keys and clicks while it shows: any key or a click skips it (once it has shown a moment); the window's own
/// keys go on to do their job, every other key and anything typed is taken by the boot.
fn keys(gui: &mut Gui, ctx: &egui::Context, now: f64) {
    let Some(boot) = &gui.opening.boot else { return };
    let listening = boot.t(now) >= gui.theme.boot.listen_after;
    let mut skip = false;
    ctx.input_mut(|input| {
        if listening && input.pointer.any_pressed() {
            skip = true;
        }
        input.events.retain(|event| match event {
            Event::Key { key, pressed: true, modifiers, .. } => {
                skip |= listening;
                listening && passes(*key, *modifiers)
            }
            Event::Text(_) | Event::Paste(_) => false,
            _ => true,
        });
    });
    if skip && let Some(boot) = &mut gui.opening.boot {
        boot.skip(now);
    }
}

/// The boot over the page, while it plays: above everything, a click anywhere on it skipping it.
pub(crate) fn show(gui: &Gui, ctx: &egui::Context, now: f64) {
    let Some(boot) = &gui.opening.boot else { return };
    let theme = gui.theme;
    let screen = ctx.content_rect();
    let area = egui::Area::new(Id::unique("huragok-boot-area")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Window, true, "Huragok's boot: any key or a click skips it"));
        paint(ui, theme, rect, boot, boot.t(now));
    });
    ctx.move_to_top(area.response.layer_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huragoks_stand_in_mends_from_the_left_and_the_lamps_light_in_the_same_order_every_time() {
        let none = mend(0.0);
        let all = mend(1.0);
        let lit = |grid: &Grid| (0..grid.h).flat_map(|y| (0..grid.w).map(move |x| (x, y))).filter(|(x, y)| grid.get(*x, *y) != 0).count();
        assert!(lit(&none) < lit(&all), "the first ring alone, then the rest as it mends");
        assert_eq!(all.get(12, 6), 1, "the break between the first two rings mended");
        assert_eq!(none.get(12, 6), 0);
        let face = art::face(Face::Neutral, false);
        assert_eq!(reveal(&face, 0.4), reveal(&face, 0.4));
        assert!(lit(&reveal(&face, 0.2)) < lit(&reveal(&face, 0.9)));
        assert!((ease(0.0), ease(1.0)) == (0.0, 1.0) && step(0.5, 4) == 0.5);
    }

    #[test]
    fn many_lines_take_less_room_each_and_still_fit_above_the_keys() {
        let look = crate::theme::current().boot;
        let (_, few) = line_place(&look, 10, 0);
        assert_eq!(few, look.lines[4]);
        let (last, many) = line_place(&look, 17, 16);
        assert!(many < few && last + many <= look.lines[5] + 1e-3, "{last} {many}");
        assert!(passes(Key::Num3, egui::Modifiers::NONE) && passes(Key::K, egui::Modifiers::COMMAND) && passes(Key::G, egui::Modifiers::NONE));
        assert!(!passes(Key::K, egui::Modifiers::NONE) && !passes(Key::X, egui::Modifiers::NONE) && !passes(Key::Escape, egui::Modifiers::NONE));
    }
}
