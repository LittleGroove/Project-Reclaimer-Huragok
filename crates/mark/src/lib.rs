// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's mark, the program's icon: the Superintendent's happy face `[^_^]` in green lamps on a dark street-sign
//! board, the face the window shows (picked 2 December 2026). Original art: nothing in it is Halo's.
//!
//! These are the files the programs carry, as bytes. `cargo xtask icon` draws them from the grids and drawing rules in
//! `crates/xtask/src/icon.rs`, the one place the mark's look is set, and they're committed, so a build draws nothing.
//! Windows' `.ico` is apart, beside `crates/huragok/build.rs`, which puts it in the exe.
//!
//! Drawn again by `cargo xtask icon`, never by hand. xtask is built with these files in it (the Mac's app takes its
//! `.icns` from here), so one deleted by mistake comes back from git, not from xtask.

#![warn(missing_docs)]

/// The Mac's app icon, `Huragok.app/Contents/Resources/Huragok.icns`: 16 to 1024 px, the Retina slots too.
pub const ICNS: &[u8] = include_bytes!("../icons/Huragok.icns");

/// The icons a Linux desktop shows, by their size in pixels. Each goes in the user's own icon theme, as
/// `~/.local/share/icons/hicolor/<size>x<size>/apps/<name>.png`.
pub const PNGS: [(u32, &[u8]); 5] = [
    (48, include_bytes!("../icons/huragok-48.png")),
    (64, include_bytes!("../icons/huragok-64.png")),
    (128, include_bytes!("../icons/huragok-128.png")),
    (256, include_bytes!("../icons/huragok-256.png")),
    (512, include_bytes!("../icons/huragok-512.png")),
];

/// The window's own icon (eframe's viewport icon): the 256 px PNG, Linux's own.
pub const WINDOW: &[u8] = PNGS[3].1;

/// The PNG of `size` pixels, if there's one.
pub fn png(size: u32) -> Option<&'static [u8]> {
    PNGS.iter().find(|(own, _)| *own == size).map(|(_, bytes)| *bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG's width and height, from its header.
    fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
        let header = bytes.get(..24)?;
        let number = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        (header.starts_with(b"\x89PNG\r\n\x1a\n") && &header[12..16] == b"IHDR").then(|| (number(16), number(20)))
    }

    #[test]
    fn every_png_is_the_size_it_says_and_the_windows_is_256_px() {
        for (size, bytes) in PNGS {
            assert_eq!(png_size(bytes), Some((size, size)), "{size} px");
        }
        assert_eq!(png_size(WINDOW), Some((256, 256)));
        assert_eq!(png(128), Some(PNGS[2].1));
        assert_eq!(png(100), None);
    }

    #[test]
    fn the_icns_is_one() {
        assert!(ICNS.starts_with(b"icns"));
        let length = u32::from_be_bytes([ICNS[4], ICNS[5], ICNS[6], ICNS[7]]);
        assert_eq!(length as usize, ICNS.len(), "its length is its header's");
    }
}
