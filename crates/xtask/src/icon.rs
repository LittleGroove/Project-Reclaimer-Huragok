//! Huragok's mark, drawn: `cargo xtask icon`. **The mark's look is set here and nowhere else**: its colours, its three
//! grids and the rules that draw them. Change them here, run `cargo xtask icon`, look at `--sheet`, commit the files.
//!
//! The mark (picked 2 December 2026) is the Superintendent's happy face `[^_^]` in green lamps on a dark
//! street-sign board: the face the window shows, in the window's look ("coloured lamps": round lamps in the mood's
//! colour). Original art, nothing of Halo's. Each size is drawn as SVG exactly as the gallery picked from
//! drew it (its Python, ported), and rasterised by resvg: pure Rust, no fonts, nothing installed, on any system.
//!
//! Three ways of drawing it, by size, each from a grid of its own (`g` a lit lamp, `.` one that's off):
//!
//! | Size | Drawn as | Grid |
//! |---|---|---|
//! | 16, 24, 32 px | square pixels, crisp: no lamps, no glow (lamps would blur) | [`SMALL`], 7 x 7 |
//! | 48, 64 px | bold lamps in the face's brackets, no unlit lamps | [`MEDIUM`], 11 x 11 |
//! | 128 px and up | the whole lamp board, the unlit lamps faint | [`LARGE`], 13 x 13 |
//!
//! The files it writes ([`FILES`]), committed, so a build draws nothing:
//!
//! | File | Sizes | For |
//! |---|---|---|
//! | `crates/huragok/huragok.ico` | 16, 24, 32, 48, 64, 256 | the exe's icon (`crates/huragok/build.rs`) |
//! | `crates/mark/icons/Huragok.icns` | 16, 32, 64, 128, 256, 512, 1024 | the Mac's app (`mark::ICNS`) |
//! | `crates/mark/icons/huragok-<size>.png` | 48, 64, 128, 256, 512 | Linux's desktop icons (`mark::PNGS`); the 256 is the window's |
//!
//! **Bytes here, pixels elsewhere.** One system draws the same rules to the same bytes, and `cargo xtask icon` writes
//! a file whose bytes differ. Another system's renderer may round a level apart, so `--check` and the tests compare
//! the pixels, within [`SAME_WITHIN`] levels: the committed files pass on every system, a change to the mark doesn't.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use icns::IconType;
use resvg::tiny_skia::{self, Pixmap, PixmapPaint, Transform};

// ---- the mark: change it here -----------------------------------------------------------------------------------

/// A lit lamp: the VISR green, "friendly" (the window's own).
pub const LAMP: &str = "#5de86e";
/// The board, and the foot of its gradient at the lamp sizes.
pub const BOARD: &str = "#08090b";
/// The top of the board's gradient at the lamp sizes.
pub const BOARD_TOP: &str = "#101318";
/// The board's edge at the lamp sizes.
pub const EDGE: &str = "#2a2e34";
/// A lamp that's off, on the large board.
pub const UNLIT: &str = "#171a1f";

/// Each letter in a grid and its lamp's colour (`.` is a lamp that's off).
pub const COLOURS: [(char, &str); 1] = [('g', LAMP)];

/// 16, 24 and 32 px, as square pixels: the face alone, its eyes `^ ^` and mouth `_`.
pub const SMALL: [&str; 7] = [
    ".......",
    ".......",
    ".g...g.",
    "g.g.g.g",
    ".......",
    "..ggg..",
    ".......",
];

/// 48 and 64 px, as bold lamps: the face in its brackets `[ ]`, the sign's edges.
pub const MEDIUM: [&str; 11] = [
    "...........",
    "gg.......gg",
    "g.........g",
    "g..g...g..g",
    "g.g.g.g.g.g",
    "g.........g",
    "g...ggg...g",
    "g.........g",
    "gg.......gg",
    "...........",
    "...........",
];

/// 128 px and up: the whole lamp board, every lamp that's off drawn faint.
pub const LARGE: [&str; 13] = [
    ".............",
    ".............",
    "gg.........gg",
    "g...........g",
    "g..g.....g..g",
    "g.g.g...g.g.g",
    "g...........g",
    "g...........g",
    "g....ggg....g",
    "g...........g",
    "gg.........gg",
    ".............",
    ".............",
];

/// How a size is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// [`SMALL`] as square pixels, each cell a whole number of pixels.
    Pixels,
    /// `grid` as round glowing lamps: a lit lamp's radius is `lit` of a cell; the unlit ones drawn faint, or not.
    Lamps {
        /// The grid.
        grid: &'static [&'static str],
        /// A lit lamp's radius, in cells.
        lit: f64,
        /// Whether the lamps that are off are drawn.
        unlit: bool,
    },
}

/// The way `size` px is drawn: square pixels below 48, bold lamps below 128, the whole board from 128.
pub fn look(size: u32) -> Look {
    match size {
        ..48 => Look::Pixels,
        48..128 => Look::Lamps { grid: &MEDIUM, lit: 0.48, unlit: false },
        _ => Look::Lamps { grid: &LARGE, lit: 0.38, unlit: true },
    }
}

/// The mark at `size` px, as SVG.
pub fn svg(size: u32) -> String {
    let mut out = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}""#);
    match look(size) {
        Look::Pixels => {
            // Crisp: the cells whole pixels (a pixel's border left round the grid), the grid centred by whole pixels;
            // only the board's rounded corners are smoothed
            out.push_str(r#" shape-rendering="crispEdges">"#);
            let n = SMALL.len() as u32;
            let cell = (size.saturating_sub(2) / n).max(1);
            let off = size.saturating_sub(cell * n) / 2;
            let corner = match size {
                16 => 3,
                24 => 4,
                32 => 5,
                _ => size / 6,
            };
            out.push_str(&format!(
                r#"<rect x="0" y="0" width="{size}" height="{size}" rx="{corner}" fill="{BOARD}" shape-rendering="geometricPrecision"/>"#
            ));
            for (x, y, cell_is) in cells(&SMALL) {
                if let Some(colour) = cell_is {
                    out.push_str(&format!(
                        r#"<rect x="{}" y="{}" width="{cell}" height="{cell}" fill="{colour}"/>"#,
                        off + x as u32 * cell,
                        off + y as u32 * cell
                    ));
                }
            }
        }
        Look::Lamps { grid, lit, unlit } => {
            out.push('>');
            let side = f64::from(size);
            let n = grid.len() as f64;
            // The grid inside a margin of 9% of the side, each cell a whole number of pixels, centred
            let margin = side * 0.09;
            let cell = ((side - 2.0 * margin) / n).floor();
            let off = (side - cell * n) / 2.0;
            // The glow: each lit lamp's light blurred (by 0.55 of a cell), under the lamps. The board: corners a fifth
            // of the side round, lighter at the top, its edge a pixel wide per 128 px (1 at least), drawn inside the
            // image: the rect is inset by half the edge's width, so no size loses half its edge to the image's own
            let edge = (side / 128.0).max(1.0);
            let inset = edge / 2.0;
            out.push_str(&format!(
                r#"<defs><filter id="glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="{:.2}"/></filter><linearGradient id="board" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{BOARD_TOP}"/><stop offset="1" stop-color="{BOARD}"/></linearGradient></defs>"#,
                cell * 0.55
            ));
            out.push_str(&format!(
                r#"<rect x="{inset}" y="{inset}" width="{}" height="{}" rx="{:.1}" fill="url(#board)" stroke="{EDGE}" stroke-width="{edge:.2}"/>"#,
                side - edge,
                side - edge,
                side * 0.2,
            ));
            let (mut off_lamps, mut glow, mut lamps) = (String::new(), String::new(), String::new());
            for (x, y, cell_is) in cells(grid) {
                let (cx, cy) = (off + (x as f64 + 0.5) * cell, off + (y as f64 + 0.5) * cell);
                match cell_is {
                    // A lamp that's off: faint, a little smaller than a lit one
                    None if unlit => off_lamps.push_str(&format!(r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}"/>"#, cell * 0.36)),
                    None => {}
                    Some(colour) => {
                        // Its light (blurred, at 55%), the lamp, and a highlight up and to its left
                        glow.push_str(&format!(r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="{colour}"/>"#, cell * 0.6));
                        lamps.push_str(&format!(r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="{colour}"/>"#, cell * lit));
                        lamps.push_str(&format!(
                            r##"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="#fff" opacity=".35"/>"##,
                            cx - cell * 0.1,
                            cy - cell * 0.1,
                            cell * 0.14
                        ));
                    }
                }
            }
            out.push_str(&format!(r#"<g fill="{UNLIT}">{off_lamps}</g><g filter="url(#glow)" opacity=".55">{glow}</g>{lamps}"#));
        }
    }
    out.push_str("</svg>");
    out
}

// ---- drawing ----------------------------------------------------------------------------------------------------

/// Each cell of `grid`: its column, its row, and its lamp's colour when it's lit.
fn cells(grid: &'static [&'static str]) -> impl Iterator<Item = (usize, usize, Option<&'static str>)> {
    grid.iter().enumerate().flat_map(|(y, row)| row.chars().enumerate().map(move |(x, c)| (x, y, colour(c))))
}

/// A grid letter's colour: none for `.`, a lamp that's off.
pub fn colour(letter: char) -> Option<&'static str> {
    COLOURS.iter().find(|(own, _)| *own == letter).map(|(_, colour)| *colour)
}

/// The mark drawn at `size` px.
pub fn draw(size: u32) -> Result<Pixmap, String> {
    let tree = resvg::usvg::Tree::from_str(&svg(size), &resvg::usvg::Options::default())
        .map_err(|error| format!("the mark's SVG at {size} px doesn't read: {error}"))?;
    let mut pixmap = Pixmap::new(size, size).ok_or_else(|| format!("no image of {size} px"))?;
    resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
    Ok(pixmap)
}

/// A picture's pixels as RGBA, not premultiplied (as PNG, ICO and ICNS keep them).
fn straight(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let colour = pixel.demultiply();
            [colour.red(), colour.green(), colour.blue(), colour.alpha()]
        })
        .collect()
}

/// RGBA pixels as a PNG.
fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let failed = |error: png::EncodingError| format!("couldn't make a PNG: {error}");
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(rgba).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

/// Each size drawn once, as RGBA.
#[derive(Default)]
pub struct Drawn(BTreeMap<u32, Vec<u8>>);

impl Drawn {
    /// `size` px, as RGBA.
    pub fn rgba(&mut self, size: u32) -> Result<Vec<u8>, String> {
        if let Some(pixels) = self.0.get(&size) {
            return Ok(pixels.clone());
        }
        let pixels = straight(&draw(size)?);
        self.0.insert(size, pixels.clone());
        Ok(pixels)
    }
}

// ---- the files --------------------------------------------------------------------------------------------------

/// What a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Windows' icon: each size a 32-bit BMP, but a PNG at 256 px (as Windows' own icons are).
    Ico(&'static [u32]),
    /// The Mac's icon: [`ICNS_SLOTS`].
    Icns,
    /// One PNG.
    Png(u32),
}

/// A file `cargo xtask icon` writes.
#[derive(Clone, Copy, Debug)]
pub struct File {
    /// Where, from the workspace's root.
    pub path: &'static str,
    /// What it holds.
    pub kind: Kind,
}

/// The exe's icon's sizes: Explorer's and the taskbar's at every scale up to 256 px.
pub const ICO_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

/// The Mac's icon's slots and their size in pixels, as Apple's `iconutil` fills them: 16 and 32 px as ARGB (`ic04`,
/// `ic05`), the rest PNG; a Retina slot (`@2x`) is twice its points.
pub const ICNS_SLOTS: [(IconType, u32); 10] = [
    (IconType::RGBA32_16x16_ARGB, 16),
    (IconType::RGBA32_16x16_2x, 32),
    (IconType::RGBA32_16x16_2x_ARGB, 32),
    (IconType::RGBA32_32x32_2x, 64),
    (IconType::RGBA32_128x128, 128),
    (IconType::RGBA32_128x128_2x, 256),
    (IconType::RGBA32_256x256, 256),
    (IconType::RGBA32_256x256_2x, 512),
    (IconType::RGBA32_512x512, 512),
    (IconType::RGBA32_512x512_2x, 1024),
];

/// Every file `cargo xtask icon` writes: the exe's, the Mac's app's, Linux's (the 256 the window's too). `mark`'s
/// `include_bytes!` and `crates/huragok/build.rs` name the same files.
pub const FILES: [File; 7] = [
    File { path: "crates/huragok/huragok.ico", kind: Kind::Ico(&ICO_SIZES) },
    File { path: "crates/mark/icons/Huragok.icns", kind: Kind::Icns },
    File { path: "crates/mark/icons/huragok-48.png", kind: Kind::Png(48) },
    File { path: "crates/mark/icons/huragok-64.png", kind: Kind::Png(64) },
    File { path: "crates/mark/icons/huragok-128.png", kind: Kind::Png(128) },
    File { path: "crates/mark/icons/huragok-256.png", kind: Kind::Png(256) },
    File { path: "crates/mark/icons/huragok-512.png", kind: Kind::Png(512) },
];

/// A file of `kind`, drawn.
pub fn make(kind: Kind, drawn: &mut Drawn) -> Result<Vec<u8>, String> {
    match kind {
        Kind::Png(size) => png(size, size, &drawn.rgba(size)?),
        Kind::Ico(sizes) => {
            let mut icon = ico::IconDir::new(ico::ResourceType::Icon);
            for &size in sizes {
                let image = ico::IconImage::from_rgba_data(size, size, drawn.rgba(size)?);
                let entry = if size >= 256 { ico::IconDirEntry::encode_as_png(&image) } else { ico::IconDirEntry::encode_as_bmp(&image) };
                icon.add_entry(entry.map_err(|error| format!("couldn't put {size} px in the .ico: {error}"))?);
            }
            let mut out = Vec::new();
            icon.write(&mut out).map_err(|error| format!("couldn't write the .ico: {error}"))?;
            Ok(out)
        }
        Kind::Icns => {
            let mut family = icns::IconFamily::new();
            for (slot, size) in ICNS_SLOTS {
                let failed = |error: std::io::Error| format!("couldn't put {size} px in the .icns as {}: {error}", slot.ostype());
                let image = icns::Image::from_data(icns::PixelFormat::RGBA, size, size, drawn.rgba(size)?).map_err(failed)?;
                family.add_icon_with_type(&image, slot).map_err(failed)?;
            }
            let mut out = Vec::new();
            family.write(&mut out).map_err(|error| format!("couldn't write the .icns: {error}"))?;
            Ok(out)
        }
    }
}

/// One picture in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its place: its size and form in an .ico (`256 PNG`, `16 BMP`), its slot in an .icns (`ic10`), `PNG` alone.
    pub slot: String,
    /// Its width and height.
    pub size: (u32, u32),
    /// Its pixels, RGBA, not premultiplied.
    pub rgba: Vec<u8>,
}

/// The pictures in a file of `kind`, read back with the same crates that wrote it.
pub fn pictures(kind: Kind, bytes: &[u8]) -> Result<Vec<Picture>, String> {
    let unread = |error: std::io::Error| format!("it doesn't read: {error}");
    match kind {
        Kind::Png(_) => {
            let image = ico::IconImage::read_png(Cursor::new(bytes)).map_err(unread)?;
            Ok(vec![Picture { slot: "PNG".into(), size: (image.width(), image.height()), rgba: image.into_rgba_data() }])
        }
        Kind::Ico(_) => {
            let icon = ico::IconDir::read(Cursor::new(bytes)).map_err(unread)?;
            icon.entries()
                .iter()
                .map(|entry| {
                    let image = entry.decode().map_err(unread)?;
                    let form = if entry.is_png() { "PNG" } else { "BMP" };
                    Ok(Picture { slot: format!("{} {form}", entry.width()), size: (image.width(), image.height()), rgba: image.into_rgba_data() })
                })
                .collect()
        }
        Kind::Icns => {
            let family = icns::IconFamily::read(Cursor::new(bytes)).map_err(unread)?;
            family
                .available_icons()
                .into_iter()
                .map(|slot| {
                    let image = family.get_icon_with_type(slot).map_err(unread)?.convert_to(icns::PixelFormat::RGBA);
                    Ok(Picture { slot: slot.ostype().to_string(), size: (image.width(), image.height()), rgba: image.into_data().into_vec() })
                })
                .collect()
        }
    }
}

/// How far another system's drawing may be from this one's, in levels of a channel (of 255), premultiplied: rounding
/// apart, never a change anyone could see.
pub const SAME_WITHIN: u8 = 2;

/// A committed file against what the rules draw here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The same bytes.
    Same,
    /// The same pictures, a few levels apart at most (this many): another system's rounding.
    Close(u8),
    /// Not what the rules draw: why.
    Differs(String),
    /// Not there.
    Missing,
}

/// `committed` (none: not there) against `drawn`, both files of `kind`.
pub fn compare(kind: Kind, drawn: &[u8], committed: Option<&[u8]>) -> State {
    let Some(committed) = committed.filter(|bytes| !bytes.is_empty()) else { return State::Missing };
    if committed == drawn {
        return State::Same;
    }
    let (theirs, ours) = match (pictures(kind, committed), pictures(kind, drawn)) {
        (Ok(theirs), Ok(ours)) => (theirs, ours),
        (Err(why), _) => return State::Differs(why),
        (_, Err(why)) => return State::Differs(format!("what's drawn here {why}")),
    };
    let listed = |pictures: &[Picture]| pictures.iter().map(|p| format!("{} {}x{}", p.slot, p.size.0, p.size.1)).collect::<Vec<_>>().join(", ");
    if listed(&theirs) != listed(&ours) {
        return State::Differs(format!("it holds {}, and the rules draw {}", listed(&theirs), listed(&ours)));
    }
    let mut most = 0;
    for (their, our) in theirs.iter().zip(&ours) {
        let apart = premultiplied(&their.rgba).iter().zip(premultiplied(&our.rgba)).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
        if apart > SAME_WITHIN {
            return State::Differs(format!("its {} picture is up to {apart} levels from what the rules draw", their.slot));
        }
        most = most.max(apart);
    }
    State::Close(most)
}

/// RGBA premultiplied by its alpha, so a pixel nobody sees can't differ.
fn premultiplied(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let by = |channel: u8| ((u16::from(channel) * u16::from(pixel[3]) + 127) / 255) as u8;
            [by(pixel[0]), by(pixel[1]), by(pixel[2]), pixel[3]]
        })
        .collect()
}

/// Every file against what the rules draw here, under the workspace `root`: each one, what's drawn, and its state.
pub fn states(root: &Path) -> Result<Vec<(File, Vec<u8>, State)>, String> {
    let mut drawn = Drawn::default();
    FILES
        .iter()
        .map(|file| {
            let made = make(file.kind, &mut drawn)?;
            let committed = std::fs::read(root.join(file.path)).ok();
            let state = compare(file.kind, &made, committed.as_deref());
            Ok((*file, made, state))
        })
        .collect()
}

/// `--check`: every file is what the rules draw (within [`SAME_WITHIN`]); what's said of each, or what's wrong.
pub fn check(root: &Path) -> Result<Vec<String>, String> {
    let (mut said, mut wrong) = (Vec::new(), Vec::new());
    for (file, _, state) in states(root)? {
        match state {
            State::Same => said.push(format!("{} is as drawn", file.path)),
            State::Close(apart) => said.push(format!("{} is as drawn, within {apart} levels here (this system's rounding)", file.path)),
            State::Differs(why) => wrong.push(format!("{}: {why}", file.path)),
            State::Missing => wrong.push(format!("{} isn't there", file.path)),
        }
    }
    if wrong.is_empty() {
        Ok(said)
    } else {
        Err(format!("the icon's files aren't what crates/xtask/src/icon.rs draws (run `cargo xtask icon`, then commit them):\n  {}", wrong.join("\n  ")))
    }
}

// ---- the contact sheet ------------------------------------------------------------------------------------------

/// The sizes on the contact sheet: every one a file holds.
pub const SHEET_SIZES: [u32; 9] = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
/// The sizes shown enlarged too, below the rest, each pixel a square of [`ENLARGED`] pixels.
pub const SHEET_ENLARGED: [u32; 5] = [16, 24, 32, 48, 64];
/// How much the small sizes are enlarged.
pub const ENLARGED: u32 = 8;

/// The contact sheet, a PNG: every size at 1:1, left to right, on a dark taskbar's grey and below on a light one's;
/// then the small sizes enlarged, pixel for pixel, on the dark grey.
pub fn sheet() -> Result<Vec<u8>, String> {
    const GAP: u32 = 32;
    const DARK: u8 = 0x1f;
    let largest = SHEET_SIZES.iter().copied().max().unwrap_or(0);
    let width = GAP + SHEET_SIZES.iter().map(|size| size + GAP).sum::<u32>();
    let band = largest + 2 * GAP;
    let enlarged = SHEET_ENLARGED.iter().copied().max().unwrap_or(0) * ENLARGED + 2 * GAP;
    let mut sheet = Pixmap::new(width, band * 2 + enlarged).ok_or("the sheet is too large")?;
    let mut fill = |top: u32, height: u32, grey: u8| -> Result<(), String> {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(grey, grey, grey, 255);
        let rect = tiny_skia::Rect::from_xywh(0.0, top as f32, width as f32, height as f32).ok_or("the sheet has no room")?;
        sheet.fill_rect(rect, &paint, Transform::identity(), None);
        Ok(())
    };
    fill(0, band, DARK)?;
    fill(band, band, 0xf3)?;
    fill(band * 2, enlarged, DARK)?;
    for top in [0, band] {
        let mut x = GAP;
        for size in SHEET_SIZES {
            let y = top + GAP + largest - size;
            sheet.draw_pixmap(x as i32, y as i32, draw(size)?.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            x += size + GAP;
        }
    }
    let mut x = GAP;
    let foot = band * 2 + enlarged - GAP;
    let nearest = PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..PixmapPaint::default() };
    for size in SHEET_ENLARGED {
        let side = size * ENLARGED;
        let at = Transform::from_row(ENLARGED as f32, 0.0, 0.0, ENLARGED as f32, x as f32, (foot - side) as f32);
        sheet.draw_pixmap(0, 0, draw(size)?.as_ref(), &nearest, at, None);
        x += side + GAP;
    }
    png(sheet.width(), sheet.height(), &straight(&sheet))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The workspace's root.
    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf()
    }

    fn rgb(hex: &str) -> [u8; 3] {
        let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
        [byte(1), byte(3), byte(5)]
    }

    #[test]
    fn the_grids_are_square_and_every_letter_has_a_colour() {
        for grid in [&SMALL[..], &MEDIUM[..], &LARGE[..]] {
            assert!(grid.iter().all(|row| row.chars().count() == grid.len()), "{grid:?}");
            assert!(grid.iter().flat_map(|row| row.chars()).all(|c| c == '.' || colour(c).is_some()), "{grid:?}");
        }
        // The face is the same face at every size: two eyes `^`, a mouth `_` of three
        assert_eq!(SMALL.iter().map(|row| row.matches('g').count()).sum::<usize>(), 9);
    }

    #[test]
    fn each_size_is_drawn_its_own_way() {
        for size in [16, 24, 32] {
            assert_eq!(look(size), Look::Pixels, "{size}");
        }
        for size in [48, 64] {
            assert_eq!(look(size), Look::Lamps { grid: &MEDIUM, lit: 0.48, unlit: false }, "{size}");
        }
        for size in [128, 256, 512, 1024] {
            assert_eq!(look(size), Look::Lamps { grid: &LARGE, lit: 0.38, unlit: true }, "{size}");
        }
    }

    #[test]
    fn the_svg_follows_the_gallerys_rules() {
        // 16 px: cells of 2 px, a pixel in; the board's corners 3 px
        let small = svg(16);
        assert!(small.contains(r#"shape-rendering="crispEdges""#) && small.contains(r#"rx="3""#), "{small}");
        assert!(small.contains(r##"<rect x="3" y="5" width="2" height="2" fill="#5de86e"/>"##), "the left eye's peak: {small}");
        assert!(!small.contains("circle") && !small.contains("filter"), "no lamps, no glow");
        assert!(svg(24).contains(r#"rx="4""#) && svg(32).contains(r#"rx="5""#));
        assert!(svg(32).contains(r#"<rect x="6" y="10" width="4" height="4""#), "32 px: cells of 4, two pixels in");
        // 64 px: bold lamps (0.48 of a 4 px cell), no unlit ones, the board's edge 1 px
        let medium = svg(64);
        assert!(medium.contains(r##"r="1.92" fill="#5de86e""##) && medium.contains(r##"<g fill="#171a1f"></g>"##), "{medium}");
        assert!(medium.contains(r#"stdDeviation="2.20""#) && medium.contains(r#"rx="12.8""#) && medium.contains(r#"stroke-width="1.00""#));
        // 128 px: 8 px cells from 12 px in; lamps 0.38 of a cell, the unlit 0.36, the highlight 0.14 up and left
        let large = svg(128);
        assert!(large.contains(r#"<circle cx="16.00" cy="16.00" r="2.88"/>"#), "an unlit lamp in the corner: {large}");
        assert!(large.contains(r##"<circle cx="16.00" cy="32.00" r="3.04" fill="#5de86e"/><circle cx="15.20" cy="31.20" r="1.12" fill="#fff" opacity=".35"/>"##));
        assert!(large.contains(r#"stdDeviation="4.40""#) && large.contains(r#"rx="25.6""#) && large.contains(r#"opacity=".55""#));
        assert!(svg(1024).contains(r#"stroke-width="8.00""#));
    }

    #[test]
    fn the_small_sizes_are_crisp_square_pixels() {
        for size in [16, 24, 32] {
            let pixels = straight(&draw(size).unwrap());
            let at = |x: u32, y: u32| {
                let i = ((y * size + x) * 4) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
            };
            let (board, lamp) = (rgb(BOARD), rgb(LAMP));
            // Away from the board's rounded corners, every pixel is the board or a lamp, nothing between
            for y in 5..size - 5 {
                for x in 0..size {
                    let pixel = at(x, y);
                    assert_eq!(pixel[3], 255, "{size} px at {x},{y}");
                    assert!(pixel[..3] == board || pixel[..3] == lamp, "{size} px at {x},{y}: {pixel:?}");
                }
            }
            // The mouth's middle is lit
            let cell = (size - 2) / 7;
            let off = (size - cell * 7) / 2;
            assert_eq!(at(off + 3 * cell, off + 5 * cell)[..3], lamp);
        }
    }

    #[test]
    fn the_lamps_glow_on_a_board_with_round_corners() {
        let pixels = straight(&draw(256).unwrap());
        let at = |x: usize, y: usize| pixels[(y * 256 + x) * 4..][..4].to_vec();
        assert_eq!(at(0, 0)[3], 0, "the corner is outside the board");
        assert_eq!(at(128, 128)[3], 255, "the board is solid");
        // The mouth's middle lamp (column 6, row 8 of 13; 16 px cells from 24 px in), lit
        let lamp = at(24 + 6 * 16 + 8 + 3, 24 + 8 * 16 + 8 + 3);
        let green = rgb(LAMP);
        assert!(lamp[..3].iter().zip(green).all(|(a, b)| a.abs_diff(b) < 8), "{lamp:?}");
        // Its glow reaches past the lamp: just outside its rim, greener than the board
        let rim = at(24 + 6 * 16 + 8, 24 + 8 * 16 + 8 + 8);
        assert!(rim[1] > 40 && rim[1] > rim[0] + 20, "{rim:?}");
    }

    #[test]
    fn every_file_holds_every_size_it_should() {
        let mut drawn = Drawn::default();
        for file in FILES {
            let pictures = pictures(file.kind, &make(file.kind, &mut drawn).unwrap()).unwrap();
            let slots: Vec<(String, (u32, u32))> = pictures.iter().map(|p| (p.slot.clone(), p.size)).collect();
            match file.kind {
                Kind::Png(size) => assert_eq!(slots, [("PNG".to_string(), (size, size))]),
                Kind::Ico(_) => {
                    let sized = |size: u32, form: &str| (format!("{size} {form}"), (size, size));
                    let expected = [sized(16, "BMP"), sized(24, "BMP"), sized(32, "BMP"), sized(48, "BMP"), sized(64, "BMP"), sized(256, "PNG")];
                    assert_eq!(slots, expected, "a 32-bit BMP up to 64 px, a PNG at 256");
                }
                Kind::Icns => {
                    let mut named: Vec<(&str, u32)> = slots.iter().map(|(slot, size)| (slot.as_str(), size.0)).collect();
                    named.sort();
                    let mut expected = [
                        ("ic04", 16),
                        ("ic05", 32),
                        ("ic07", 128),
                        ("ic08", 256),
                        ("ic09", 512),
                        ("ic10", 1024),
                        ("ic11", 32),
                        ("ic12", 64),
                        ("ic13", 256),
                        ("ic14", 512),
                    ];
                    expected.sort();
                    assert_eq!(named, expected);
                    let sizes: std::collections::BTreeSet<u32> = named.iter().map(|(_, size)| *size).collect();
                    assert_eq!(sizes.into_iter().collect::<Vec<_>>(), [16, 32, 64, 128, 256, 512, 1024]);
                }
            }
            // Each picture is its size as drawn, pixel for pixel
            for picture in pictures {
                assert_eq!(picture.rgba, drawn.rgba(picture.size.0).unwrap(), "{} in {}", picture.slot, file.path);
            }
        }
    }

    #[test]
    fn the_committed_files_are_what_the_rules_draw() {
        // On any system: within a level or two of what's drawn here (the system that drew them: the same bytes)
        let said = check(&root()).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(said.len(), FILES.len());
        // And they're the files the programs carry
        assert_eq!(std::fs::read(root().join(FILES[1].path)).unwrap(), mark::ICNS);
        for (size, bytes) in mark::PNGS {
            assert_eq!(std::fs::read(root().join(format!("crates/mark/icons/huragok-{size}.png"))).unwrap(), bytes);
            assert!(FILES.iter().any(|file| file.kind == Kind::Png(size)), "{size}");
        }
        assert!(root().join("crates/huragok/build.rs").is_file() && std::fs::read_to_string(root().join("crates/huragok/build.rs")).unwrap().contains("set_icon(\"huragok.ico\")"));
    }

    #[test]
    fn a_change_to_the_mark_is_seen() {
        let mut drawn = Drawn::default();
        let ours = make(Kind::Png(64), &mut drawn).unwrap();
        // Another picture of the same size: not the same
        let other = png(64, 64, &straight(&draw(64).map(|mut pixmap| {
            pixmap.fill(tiny_skia::Color::from_rgba8(0x5d, 0xe8, 0x6e, 255));
            pixmap
        }).unwrap())).unwrap();
        assert!(matches!(compare(Kind::Png(64), &ours, Some(&other)), State::Differs(why) if why.contains("levels")));
        assert!(matches!(compare(Kind::Png(64), &ours, Some(&make(Kind::Png(48), &mut drawn).unwrap())), State::Differs(why) if why.contains("48x48")));
        assert_eq!(compare(Kind::Png(64), &ours, None), State::Missing);
        assert_eq!(compare(Kind::Png(64), &ours, Some(&[])), State::Missing, "an empty file is none");
        assert!(matches!(compare(Kind::Png(64), &ours, Some(b"not a png")), State::Differs(why) if why.contains("doesn't read")));
        // A level apart is the same picture
        let mut pixels = drawn.rgba(64).unwrap();
        pixels.iter_mut().skip(1).step_by(4).for_each(|green| *green = green.saturating_add(1));
        assert_eq!(compare(Kind::Png(64), &ours, Some(&png(64, 64, &pixels).unwrap())), State::Close(1));
        assert_eq!(compare(Kind::Png(64), &ours, Some(&ours)), State::Same);
    }

    #[test]
    fn the_sheet_holds_every_size_on_dark_and_light() {
        let sheet = sheet().unwrap();
        let picture = &pictures(Kind::Png(0), &sheet).unwrap()[0];
        let width = 32 + SHEET_SIZES.iter().map(|size| size + 32).sum::<u32>();
        assert_eq!(picture.size, (width, 2 * (1024 + 64) + 64 * ENLARGED + 64));
        let at = |x: u32, y: u32| picture.rgba[((y * width + x) * 4) as usize..][..4].to_vec();
        assert_eq!(at(0, 0), [0x1f, 0x1f, 0x1f, 255]);
        assert_eq!(at(0, 1024 + 64), [0xf3, 0xf3, 0xf3, 255]);
        assert_eq!(at(0, 2 * (1024 + 64)), [0x1f, 0x1f, 0x1f, 255]);
        // 16 px enlarged 8 times, at the foot of the last band: its mouth's middle lit, a square of 8 x 8
        let foot = picture.size.1 - 32;
        let (left, top) = (32, foot - 16 * ENLARGED);
        let mouth = |dx: u32, dy: u32| at(left + (1 + 3 * 2) * ENLARGED + dx, top + (1 + 5 * 2) * ENLARGED + dy);
        let lamp = rgb(LAMP);
        assert!((0..ENLARGED).all(|d| mouth(d, d)[..3] == lamp), "{:?}", mouth(0, 0));
    }
}
