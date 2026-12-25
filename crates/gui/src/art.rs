//! Pixel art from text grids (01 §6's idea, drawn Huragok's own way). Every picture here is rows of characters typed
//! in this file: `.` is empty, a digit is a tone (1 the line, 2 a glint, 3 the screen behind, 4 a tear). Nothing is
//! traced from anything else; the Superintendent's faces are read off its eight text faces (`lore::Face::glyph`),
//! character by character: the brackets are the screen's sides, the characters its eyes and mouth.
//!
//! A picture is rasterised once into an image at the screen's own pixels (blocks on whole pixels, lamps sampled 4 by
//! 4 a pixel so their edges are smooth) and kept as a texture, so a face costs one textured rectangle a frame however
//! many lamps it has. Behaviour from ONI RCON's spec, `design/oni-rcon/01` (§6, §9), and the lookbook.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, ColorImage, Id, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use lore::Face;

/// A picture: tones in rows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Grid {
    /// Cells across.
    pub w: usize,
    /// Cells down.
    pub h: usize,
    cells: Vec<u8>,
}

impl Grid {
    /// An empty grid.
    pub fn new(w: usize, h: usize) -> Grid {
        Grid { w, h, cells: vec![0; w * h] }
    }

    /// Rows of `.` and digits; blank lines and surrounding spaces are ignored (and a Windows checkout's carriage
    /// returns with them).
    pub fn parse(text: &str) -> Grid {
        let rows: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let w = rows.iter().map(|row| row.chars().count()).max().unwrap_or(0);
        let mut grid = Grid::new(w, rows.len());
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                grid.set(x, y, c.to_digit(10).map_or(0, |d| d as u8));
            }
        }
        grid
    }

    /// The tone at (x, y), 0 outside.
    pub fn get(&self, x: usize, y: usize) -> u8 {
        if x < self.w && y < self.h { self.cells[y * self.w + x] } else { 0 }
    }

    /// Sets the tone at (x, y); outside is ignored.
    pub fn set(&mut self, x: usize, y: usize, tone: u8) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x] = tone;
        }
    }

    /// Lays `other` on top at (x, y): its tones replace these, its empty cells leave these be.
    pub fn stamp(&mut self, other: &Grid, x: usize, y: usize) {
        for oy in 0..other.h {
            for ox in 0..other.w {
                let tone = other.get(ox, oy);
                if tone != 0 {
                    self.set(x + ox, y + oy, tone);
                }
            }
        }
    }

    /// Mirrored left to right.
    pub fn flipped(&self) -> Grid {
        let mut grid = Grid::new(self.w, self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                grid.set(self.w - 1 - x, y, self.get(x, y));
            }
        }
        grid
    }
}

/// How cells become pixels on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    /// Square blocks on whole screen pixels.
    Blocks,
    /// Round lamps on a dark board, like a street sign's: the lamps that are off still show, faintly.
    Lamps,
}

/// Everything about drawing one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Blocks or lamps.
    pub style: Style,
    /// Screen points per cell.
    pub px: f32,
    /// 0 for none; about 1 for a soft halo round every lit cell.
    pub glow: f32,
    /// Tones 1 to 4.
    pub tones: [Color32; 4],
    /// A lamp that's off (lamps only).
    pub unlit: Color32,
}

impl Paint {
    /// One colour in its shades on `ground`: the line, a glint, the screen behind, and a tear in `tear`.
    pub fn of(style: Style, px: f32, glow: f32, colour: Color32, tear: Color32, ground: Color32) -> Paint {
        Paint {
            style,
            px,
            glow,
            tones: [colour, mix(colour, Color32::WHITE, 0.65), mix(ground, colour, 0.16), tear],
            unlit: mix(ground, colour, 0.10),
        }
    }

    /// One colour for every tone (icons).
    pub fn plain(px: f32, colour: Color32) -> Paint {
        Paint { style: Style::Blocks, px, glow: 0.0, tones: [colour; 4], unlit: Color32::TRANSPARENT }
    }

    /// Every tone pulled toward `to` by `amount` (0 to 1): the face flushing red.
    pub fn flushed(mut self, to: Color32, amount: f32) -> Paint {
        for tone in &mut self.tones {
            *tone = mix(*tone, to, amount);
        }
        self.unlit = mix(self.unlit, to, amount * 0.3);
        self
    }

    /// The size a grid takes on the screen, in points (blocks: whole screen pixels at `ppp` pixels a point).
    pub fn size(&self, grid: &Grid, ppp: f32) -> Vec2 {
        let px = self.cell(ppp) / ppp;
        vec2(grid.w as f32 * px, grid.h as f32 * px)
    }

    /// A cell's side in screen pixels.
    fn cell(&self, ppp: f32) -> f32 {
        let px = self.px * ppp;
        if self.style == Style::Blocks { px.round().max(1.0) } else { px }
    }

    fn key(&self, state: &mut impl Hasher) {
        self.style.hash(state);
        self.px.to_bits().hash(state);
        self.glow.to_bits().hash(state);
        for tone in self.tones {
            tone.hash(state);
        }
        self.unlit.hash(state);
    }
}

/// `a` moved toward `b` by `t` (0 to 1), alpha included.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()), lerp(a.a(), b.a()))
}

// ---- rasterising ---------------------------------------------------------------------------------------------------

/// How far the glow reaches past a lit cell's centre, in cells.
const GLOW_REACH: f32 = 1.9;
/// A lit lamp's radius, and an unlit one's, in cells.
const LIT: f32 = 0.42;
const UNLIT: f32 = 0.36;

/// Room left round a picture for its glow, in cells.
fn margin(paint: &Paint) -> usize {
    if paint.glow > 0.0 { 2 } else { 0 }
}

/// `src` (premultiplied, `alpha` its coverage) laid over `dst`.
fn over(dst: &mut [f32; 4], src: Color32, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let a = (src.a() as f32 / 255.0) * alpha;
    let keep = 1.0 - a;
    dst[0] = src.r() as f32 / 255.0 * alpha + dst[0] * keep;
    dst[1] = src.g() as f32 / 255.0 * alpha + dst[1] * keep;
    dst[2] = src.b() as f32 / 255.0 * alpha + dst[2] * keep;
    dst[3] = a + dst[3] * keep;
}

/// The picture at the screen's own pixels (`ppp` pixels a point), with [`margin`] cells round it for the glow.
pub fn raster(grid: &Grid, paint: &Paint, ppp: f32) -> ColorImage {
    let cell = paint.cell(ppp);
    let m = margin(paint);
    let width = ((grid.w + 2 * m) as f32 * cell).round().max(1.0) as usize;
    let height = ((grid.h + 2 * m) as f32 * cell).round().max(1.0) as usize;
    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    let tone_at = |x: i64, y: i64| -> u8 {
        if x < 0 || y < 0 { 0 } else { grid.get(x as usize, y as usize) }
    };
    let lit = |tone: u8| tone != 0 && tone != 3;
    for py in 0..height {
        for px in 0..width {
            let mut acc = [0.0f32; 4];
            match paint.style {
                Style::Blocks => {
                    // Whole pixels: the cell this pixel's centre is in
                    let cx = ((px as f32 + 0.5) / cell).floor() as i64 - m as i64;
                    let cy = ((py as f32 + 0.5) / cell).floor() as i64 - m as i64;
                    glow_at(&mut acc, grid, paint, cell, m, px as f32 + 0.5, py as f32 + 0.5);
                    let tone = tone_at(cx, cy);
                    if tone != 0 {
                        over(&mut acc, paint.tones[tone as usize - 1], 1.0);
                    }
                }
                Style::Lamps => {
                    // 4 by 4 samples a pixel: how much of it each lamp covers
                    let mut unlit = 0.0;
                    let mut lit_cover = [0.0f32; 4];
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                            let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                            let cx = (x / cell).floor();
                            let cy = (y / cell).floor();
                            let (dx, dy) = (x - (cx + 0.5) * cell, y - (cy + 0.5) * cell);
                            let distance = (dx * dx + dy * dy).sqrt() / cell;
                            let tone = tone_at(cx as i64 - m as i64, cy as i64 - m as i64);
                            let inside_grid = (cx as i64 - m as i64) >= 0
                                && (cy as i64 - m as i64) >= 0
                                && ((cx as i64 - m as i64) as usize) < grid.w
                                && ((cy as i64 - m as i64) as usize) < grid.h;
                            if lit(tone) {
                                if distance <= LIT {
                                    lit_cover[tone as usize - 1] += 1.0 / 16.0;
                                }
                            } else if inside_grid && distance <= UNLIT {
                                unlit += 1.0 / 16.0;
                            }
                        }
                    }
                    over(&mut acc, paint.unlit, unlit);
                    glow_at(&mut acc, grid, paint, cell, m, px as f32 + 0.5, py as f32 + 0.5);
                    for (tone, cover) in lit_cover.iter().enumerate() {
                        over(&mut acc, paint.tones[tone], *cover);
                    }
                }
            }
            let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[py * width + px] = Color32::from_rgba_premultiplied(to_byte(acc[0]), to_byte(acc[1]), to_byte(acc[2]), to_byte(acc[3]));
        }
    }
    ColorImage::new([width, height], pixels)
}

/// The glow of the lit cells near (x, y), laid over `acc`.
fn glow_at(acc: &mut [f32; 4], grid: &Grid, paint: &Paint, cell: f32, m: usize, x: f32, y: f32) {
    if paint.glow <= 0.0 {
        return;
    }
    let cx = (x / cell).floor() as i64 - m as i64;
    let cy = (y / cell).floor() as i64 - m as i64;
    for ny in cy - 2..=cy + 2 {
        for nx in cx - 2..=cx + 2 {
            if nx < 0 || ny < 0 {
                continue;
            }
            let tone = grid.get(nx as usize, ny as usize);
            if tone == 0 || tone == 3 {
                continue;
            }
            let centre = ((nx + m as i64) as f32 + 0.5, (ny + m as i64) as f32 + 0.5);
            let (dx, dy) = (x - centre.0 * cell, y - centre.1 * cell);
            if (dx * dx + dy * dy).sqrt() <= GLOW_REACH * cell {
                over(acc, paint.tones[tone as usize - 1], 0.07 * paint.glow);
            }
        }
    }
}

// ---- drawing -------------------------------------------------------------------------------------------------------

/// The textures made so far, by what they show (a picture is rasterised once).
#[derive(Clone, Default)]
struct Textures(Arc<Mutex<HashMap<u64, TextureHandle>>>);

/// At most this many pictures kept; past it the store starts afresh.
const KEPT: usize = 512;

fn texture(ctx: &egui::Context, grid: &Grid, paint: &Paint) -> TextureHandle {
    let ppp = ctx.pixels_per_point();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    grid.hash(&mut hasher);
    paint.key(&mut hasher);
    ppp.to_bits().hash(&mut hasher);
    let key = hasher.finish();
    let store = ctx.data_mut(|data| data.get_temp_mut_or_default::<Textures>(Id::unique("huragok-art")).clone());
    let mut kept = store.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(handle) = kept.get(&key) {
        return handle.clone();
    }
    if kept.len() >= KEPT {
        kept.clear();
    }
    let handle = ctx.load_texture(format!("art-{key:x}"), raster(grid, paint, ppp), TextureOptions::NEAREST);
    kept.insert(key, handle.clone());
    handle
}

/// Draws `grid` with its top left at `at`, on whole screen pixels; returns where the picture (not its glow) went.
pub fn draw(ui: &Ui, grid: &Grid, at: Pos2, paint: &Paint) -> Rect {
    let ppp = ui.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let at = pos2(snap(at.x), snap(at.y));
    let rect = Rect::from_min_size(at, paint.size(grid, ppp));
    let handle = texture(ui.ctx(), grid, paint);
    let m = margin(paint) as f32 * paint.cell(ppp) / ppp;
    let [w, h] = handle.resolution();
    let whole = Rect::from_min_size(at - vec2(m, m), vec2(w as f32 / ppp, h as f32 / ppp));
    ui.painter().image(handle.id(), whole, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    rect
}

/// A picture as a widget of its own size; returns its response.
pub fn widget(ui: &mut Ui, grid: &Grid, paint: &Paint, sense: Sense) -> egui::Response {
    let ppp = ui.ctx().pixels_per_point();
    let (rect, response) = ui.allocate_exact_size(paint.size(grid, ppp), sense);
    if ui.is_rect_visible(rect) {
        draw(ui, grid, rect.min, paint);
    }
    response
}

/// A small icon from a grid, in one colour.
pub fn icon(ui: &mut Ui, grid: &Grid, colour: Color32, px: f32) -> egui::Response {
    widget(ui, grid, &Paint::plain(px, colour), Sense::hover())
}

// ---- the host's own pictures ---------------------------------------------------------------------------------------

/// The host's own pictures in place of Huragok's art (D40, P43), as textures by slot (`mark`, `face.happy`): the window
/// puts them here as they come from the service, and whatever draws a slot looks here first.
#[derive(Clone, Default)]
struct HostImages(Arc<Mutex<HashMap<String, TextureHandle>>>);

fn host_images(ctx: &egui::Context) -> HostImages {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<HostImages>(Id::unique("huragok-host-art")).clone())
}

/// The host's own picture for `slot`, if one is kept.
pub fn host_image(ctx: &egui::Context, slot: &str) -> Option<TextureHandle> {
    host_images(ctx).0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(slot).cloned()
}

/// The host's own picture for `slot` put in place (or taken off: Huragok's own again).
pub fn set_host_image(ctx: &egui::Context, slot: &str, image: Option<TextureHandle>) {
    let images = host_images(ctx);
    let mut kept = images.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match image {
        Some(image) => kept.insert(slot.to_string(), image),
        None => kept.remove(slot),
    };
}

/// The slots the host has pictures in now.
pub fn host_slots(ctx: &egui::Context) -> Vec<String> {
    host_images(ctx).0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).keys().cloned().collect()
}

/// A PNG or JPEG read (the service took it only as one of those), any size: [`fit`] makes it one the window can draw.
pub fn decode(bytes: &[u8]) -> Result<image::RgbaImage, String> {
    let picture = image::load_from_memory(bytes).map_err(|error| format!("couldn't read the picture ({error})"))?;
    Ok(picture.to_rgba8())
}

/// The picture as an image egui can show, made smaller (its shape kept) when a side is longer than `side`, the longest
/// a texture may be here (`max_texture_side`). The store takes a picture of any size up to its bytes' limit, and a
/// texture past the graphics card's side is an error that ends the window, at every open, before the page that takes
/// the picture off can be reached (the audit of 7 December 2026, G1).
pub fn fit(picture: image::RgbaImage, side: usize) -> ColorImage {
    let side = u32::try_from(side.max(1)).unwrap_or(u32::MAX);
    let (w, h) = picture.dimensions();
    let picture = if w > side || h > side {
        let scale = f64::from(side) / f64::from(w.max(h));
        let (w, h) = (((f64::from(w) * scale).round() as u32).clamp(1, side), ((f64::from(h) * scale).round() as u32).clamp(1, side));
        image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let size = [picture.width() as usize, picture.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, picture.as_raw())
}

/// A picture drawn inside `rect`, as big as fits with its shape kept, centred, tinted (white: as it is).
pub fn draw_picture(ui: &Ui, picture: &TextureHandle, rect: Rect, tint: Color32) {
    let [w, h] = picture.resolution();
    let scale = (rect.width() / w.max(1) as f32).min(rect.height() / h.max(1) as f32);
    let size = vec2(w as f32 * scale, h as f32 * scale);
    let at = Rect::from_center_size(rect.center(), size);
    ui.painter().image(picture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

/// The slot a face's picture is kept in: `face.happy`.
pub const fn face_slot(face: Face) -> &'static str {
    match face {
        Face::Happy => "face.happy",
        Face::Neutral => "face.neutral",
        Face::Bored => "face.bored",
        Face::Confused => "face.confused",
        Face::Sad => "face.sad",
        Face::Angry => "face.angry",
        Face::Sleeping => "face.sleeping",
        Face::Off => "face.off",
    }
}

// ---- the Superintendent's faces ------------------------------------------------------------------------------------

/// A face is 32 cells by 22: the brackets of `[o_o]` as the screen's two sides, its eyes and mouth inside.
pub const FACE_W: usize = 32;
/// Its height.
pub const FACE_H: usize = 22;

const LEFT_BRACKET: &str = "
    111111
    111111
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    11....
    111111
    111111
";

/// An eye, 8 cells by 10, for each character an eye can be.
fn eye(c: char) -> Grid {
    let text = match c {
        'o' => {
            "
            ........
            ........
            ..1111..
            .111111.
            .112.11.
            .11..11.
            .111111.
            ..1111..
            ........
            ........
            "
        }
        'O' => {
            "
            ..1111..
            .111111.
            11....11
            11.2..11
            11....11
            11....11
            11....11
            .111111.
            ..1111..
            ........
            "
        }
        '^' => {
            "
            ........
            ........
            ...11...
            ..1111..
            .11..11.
            11....11
            1......1
            ........
            ........
            ........
            "
        }
        '-' => {
            "
            ........
            ........
            ........
            ........
            ........
            11111111
            11111111
            ........
            ........
            ........
            "
        }
        ';' => {
            "
            ........
            ........
            ..111...
            ..111...
            ..111...
            ........
            ..444...
            ..444...
            ...44...
            ..44....
            "
        }
        '>' => {
            "
            ........
            11......
            1111....
            ..1111..
            ....1111
            ..1111..
            1111....
            11......
            ........
            ........
            "
        }
        '<' => {
            "
            ........
            ......11
            ....1111
            ..1111..
            1111....
            ..1111..
            ....1111
            ......11
            ........
            ........
            "
        }
        _ => "",
    };
    if text.is_empty() { Grid::new(8, 10) } else { Grid::parse(text) }
}

/// A mouth, 6 cells by 3.
fn mouth(c: char) -> Grid {
    match c {
        '_' => Grid::parse("......\n111111\n111111"),
        '.' => Grid::parse("..11..\n..11..\n......"),
        _ => Grid::new(6, 3),
    }
}

/// The face as pixels, read off its text: `[`, an eye, the mouth, an eye, `]`. `blink` closes open eyes (`o`, `O`),
/// as a blink does for a fifth of a second.
pub fn face(face: Face, blink: bool) -> Grid {
    let chars: Vec<char> = face.glyph().chars().collect();
    let mut grid = Grid::new(FACE_W, FACE_H);
    // The screen between the brackets
    for y in 2..FACE_H - 2 {
        for x in 2..FACE_W - 2 {
            grid.set(x, y, 3);
        }
    }
    let left = Grid::parse(LEFT_BRACKET);
    grid.stamp(&left, 0, 0);
    grid.stamp(&left.flipped(), FACE_W - left.w, 0);
    let open = |c: char| if blink && matches!(c, 'o' | 'O') { '-' } else { c };
    grid.stamp(&eye(open(chars[1])), 6, 4);
    grid.stamp(&mouth(chars[2]), 13, 14);
    grid.stamp(&eye(open(chars[3])), 18, 4);
    grid
}

// ---- Huragok's mark ------------------------------------------------------------------------------------------------

/// Huragok's mark, as picked 2026-12-02: the face `[^_^]` in green lamps on a dark sign board, for the
/// window's icon and About. `side` screen pixels square; `board` the sign board's colour, `edge` its rim, `green` the
/// lamps'.
pub fn mark(side: usize, board: Color32, edge: Color32, green: Color32) -> ColorImage {
    let px = side as f32 * 0.84 / FACE_W as f32;
    let face = raster(&self::face(Face::Happy, false), &Paint::of(Style::Lamps, px, 1.0, green, green, board), 1.0);
    let radius = side as f32 * 0.14;
    let mut pixels = vec![Color32::TRANSPARENT; side * side];
    for y in 0..side {
        for x in 0..side {
            // The board: a rounded square, its rim a pixel wide
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let (cx, cy) = (fx.clamp(radius, side as f32 - radius), fy.clamp(radius, side as f32 - radius));
            let out = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - radius;
            if out > 0.5 {
                continue;
            }
            let mut acc = [0.0f32; 4];
            over(&mut acc, if out > -1.5 { edge } else { board }, (0.5 - out).clamp(0.0, 1.0));
            // The face, centred on it
            let ox = x as i64 - (side as i64 - face.width() as i64) / 2;
            let oy = y as i64 - (side as i64 - face.height() as i64) / 2;
            if ox >= 0 && oy >= 0 && (ox as usize) < face.width() && (oy as usize) < face.height() {
                let lamp = face.pixels()[oy as usize * face.width() + ox as usize];
                let a = lamp.a() as f32 / 255.0;
                if a > 0.0 {
                    let colour = Color32::from_rgba_premultiplied(
                        ((lamp.r() as f32 / a).min(255.0)) as u8,
                        ((lamp.g() as f32 / a).min(255.0)) as u8,
                        ((lamp.b() as f32 / a).min(255.0)) as u8,
                        255,
                    );
                    over(&mut acc, colour, a);
                }
            }
            let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[y * side + x] = Color32::from_rgba_premultiplied(to_byte(acc[0]), to_byte(acc[1]), to_byte(acc[2]), to_byte(acc[3]));
        }
    }
    ColorImage::new([side, side], pixels)
}

// ---- small icons ---------------------------------------------------------------------------------------------------

/// A pennant: something unseen on a server.
pub fn flag() -> Grid {
    Grid::parse(
        "
        11.....
        11111..
        1111111
        11111..
        11.....
        11.....
        11.....
        11.....
        ",
    )
}

/// A warning sign.
pub fn warning() -> Grid {
    Grid::parse(
        "
        ....1....
        ...111...
        ...1.1...
        ..11.11..
        ..11.11..
        .1111111.
        .111.111.
        111111111
        ",
    )
}

// ---- a player's glyph, from their player ID --------------------------------------------------------------------------

/// The ID's bytes as a 64-bit seed (FNV-1a), then a stream of bits from it (SplitMix64). Not for security: only so the
/// same ID always draws the same picture. Huragok's own (P39), not ONI RCON's.
pub struct Bits(u64);

impl Bits {
    /// The bits for this ID (trimmed, any case).
    pub fn of(id: &str) -> Bits {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in id.trim().to_lowercase().bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Bits(hash)
    }

    /// The next 64 bits drawn.
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// The pick (P39): a pinwheel, a 4 by 4 corner from the ID turned a quarter at a time into the other three
/// corners (8 by 8), with a bright core. Tones 2 mid, 3 bright.
pub fn pinwheel(id: &str) -> Grid {
    let mut bits = Bits::of(id);
    let mut word = bits.draw();
    let mut grid = Grid::new(8, 8);
    for y in 0..4 {
        for x in 0..4 {
            // 2 bits a cell: half empty, then mid or bright; the core always bright
            let pick = match word & 0b11 {
                2 => 2,
                3 => 3,
                _ => 0,
            };
            word >>= 2;
            let tone = if (x, y) == (3, 3) { 3 } else { pick };
            for (gx, gy) in [(x, y), (7 - y, x), (7 - x, 7 - y), (y, 7 - x)] {
                grid.set(gx, gy, tone);
            }
        }
    }
    grid
}

/// The lookbook's other glyph: a shield-shaped patch, its border bright, inside a pattern mirrored left to right (9
/// by 11). Tones 1 the ground, 2 the pattern, 3 the border.
pub fn patch(id: &str) -> Grid {
    let mask = Grid::parse(
        "
        111111111
        111111111
        111111111
        111111111
        111111111
        111111111
        111111111
        .1111111.
        .1111111.
        ..11111..
        ...111...
        ",
    );
    let mut bits = Bits::of(id);
    let mut word = bits.draw();
    let mut grid = Grid::new(mask.w, mask.h);
    let inside = |x: i64, y: i64| x >= 0 && y >= 0 && mask.get(x as usize, y as usize) != 0;
    for y in 0..mask.h {
        for x in 0..=(mask.w / 2) {
            if mask.get(x, y) == 0 {
                continue;
            }
            let (xi, yi) = (x as i64, y as i64);
            let edge = !inside(xi - 1, yi) || !inside(xi, yi - 1) || !inside(xi, yi + 1) || (yi == 0);
            let tone = if edge {
                3
            } else {
                let on = word & 1 == 1;
                word >>= 1;
                if word == 0 {
                    word = bits.draw();
                }
                if on { 2 } else { 1 }
            };
            grid.set(x, y, tone);
            grid.set(mask.w - 1 - x, y, tone);
        }
    }
    grid
}

/// Paint for a glyph: dark, mid and bright shades of one colour on `ground`.
pub fn glyph_paint(colour: Color32, ground: Color32, px: f32) -> Paint {
    Paint { style: Style::Blocks, px, glow: 0.0, tones: [mix(ground, colour, 0.35), mix(ground, colour, 0.65), colour, colour], unlit: ground }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_is_read_off_its_text_and_a_blink_closes_only_open_eyes() {
        for face in lore::FACES {
            let grid = super::face(face, false);
            assert_eq!((grid.w, grid.h), (FACE_W, FACE_H));
            assert_eq!(grid.get(0, 0), 1, "the bracket's corner");
            assert_eq!(grid.get(FACE_W - 1, FACE_H - 1), 1);
        }
        assert_ne!(face(Face::Neutral, false), face(Face::Neutral, true), "o_o blinks");
        assert_eq!(face(Face::Happy, false), face(Face::Happy, true), "^_^ has no open eyes to close");
        assert_eq!(face(Face::Off, false).get(9, 8), 3, "[   ] is an empty screen");
    }

    #[test]
    fn one_id_always_draws_one_glyph_and_another_id_another() {
        let a = pinwheel("9f03aa71c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6");
        assert_eq!(a, pinwheel(" 9F03AA71C2D84E5B9A7710FE3C6B2D18E4A95F0C7B1D3E62A8F4C0D97E15B3A6 "));
        assert_ne!(a, pinwheel("1c5e08b2c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6"));
        assert_eq!(a.get(3, 3), 3, "the core is always bright");
        // Turned four ways: a quarter turn of it is itself
        for y in 0..8 {
            for x in 0..8 {
                assert_eq!(a.get(x, y), a.get(7 - y, x));
            }
        }
    }

    #[test]
    fn the_mark_is_the_happy_face_in_green_lamps_on_a_rounded_board() {
        let (board, edge, green) = (Color32::from_rgb(3, 3, 4), Color32::from_rgb(34, 37, 42), Color32::from_rgb(93, 232, 110));
        let image = mark(64, board, edge, green);
        assert_eq!(image.resolution(), [64, 64]);
        assert_eq!(image.pixels()[0], Color32::TRANSPARENT, "rounded corners");
        assert_eq!(image.pixels()[32 * 64 + 32].a(), 255, "the board is solid");
        let lit = image.pixels().iter().filter(|p| p.g() > 150 && p.r() < 150).count();
        assert!(lit > 100, "green lamps: {lit}");
    }

    #[test]
    fn blocks_land_on_whole_pixels_and_lamps_glow_past_their_cells() {
        let grid = Grid::parse("1.\n.1");
        let paint = Paint::plain(3.0, Color32::RED);
        let image = raster(&grid, &paint, 1.0);
        assert_eq!(image.resolution(), [6, 6]);
        assert_eq!(image.pixels()[0], Color32::RED);
        assert_eq!(image.pixels()[3], Color32::TRANSPARENT);
        let lamps = Paint::of(Style::Lamps, 4.0, 1.0, Color32::GREEN, Color32::BLUE, Color32::BLACK);
        let image = raster(&grid, &lamps, 1.0);
        assert_eq!(image.resolution(), [(2 + 4) * 4, (2 + 4) * 4], "two cells' room each side for the glow");
        let centre = image.pixels()[(2 * 4 + 2) * image.width() + 2 * 4 + 2];
        assert!(centre.g() > 200, "a lit lamp's centre is its colour: {centre:?}");
        let between = image.pixels()[(2 * 4) * image.width() + 2 * 4];
        assert!(between.a() < 200, "between lamps the board shows through");
    }
}
