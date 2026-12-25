//! The looks the lookbook shows: the window's own themes (`gui::theme`, one file for the whole look), by name. The
//! window wears the pick, street signs; today's and the case file stay so alternatives can be shown again.
//! The shipped fonts are inside the program; IBM Plex Mono (the case file's) isn't, and is read from `--fonts` when
//! it's there (SIL Open Font License 1.1, <https://github.com/google/fonts/tree/main/ofl/ibmplexmono>).

use std::path::Path;

use eframe::egui::FontDefinitions;
use gui::theme::{CASE_FILE, STREET_SIGNS, TODAY, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeId {
    /// The window before L1.
    Today,
    /// A case file: one monospace face, rules with their titles set into them, colour for meaning, no bold.
    CaseFile,
    /// The pick: New Mombasa's street signs at night.
    Signs,
}

impl ThemeId {
    pub fn theme(self) -> &'static Theme {
        match self {
            ThemeId::Today => &TODAY,
            ThemeId::CaseFile => &CASE_FILE,
            ThemeId::Signs => &STREET_SIGNS,
        }
    }
}

/// IBM Plex Mono's file, if `--fonts` has it.
pub const PLEX: &str = "IBMPlexMono-Regular.ttf";

/// The fonts a look needs: the shipped ones, and Plex from `folder` if it's there.
pub fn fonts(theme: &Theme, folder: Option<&Path>) -> FontDefinitions {
    let plex = folder.and_then(|folder| std::fs::read(folder.join(PLEX)).ok());
    let loaded: Vec<(&'static str, Vec<u8>)> = plex.into_iter().map(|bytes| ("plex", bytes)).collect();
    theme.font_definitions(&loaded)
}
