//! Who made Huragok, whose ideas it took, its licence, and what it carries that isn't its own: one wording for the
//! window's About section, the Discord bot's `/source` and NOTICE at the source's root (a test holds NOTICE to these
//! lines). E10: the decisions are `design/oni-rcon/12-decisions.md`'s D29, D30, P45 and P46 (README's D33, D34); the
//! credit's words are `design/oni-rcon/10-credits-licence-assets.md` §1's.
//!
//! **These words and NOTICE's were approved 4 December 2026** (E10's checkpoint): the window shows them
//! plainly. The licence switched to the AGPL at the first publication (decided 24 December 2026, P44), as
//! docs/releasing.md's checklist has it: the licence itself, [`SOURCE`] as `source.url`'s default, the exe's Company and
//! Copyright.

/// Huragok's licence, as an SPDX id: the workspace's own `license` field, so everything that says it follows it by
/// itself (AGPL-3.0-or-later since the first publication, P44).
pub const LICENCE: &str = env!("CARGO_PKG_LICENSE");

/// The address of Huragok's original source (NOTICE, section 1), which a modified version keeps (NOTICE, 7(b)): the
/// published repository's branch `rust`. `source.url`'s default, so every Huragok offers its source from its first
/// start (the AGPL's section 13) with nothing for its host to type; a modified Huragok, whose source is elsewhere,
/// sets its own.
pub const SOURCE: &str = "https://github.com/LittleGroove/Project-Reclaimer-Huragok/tree/rust";

/// Who made it (D29's own words, which a modified version keeps: NOTICE, 7(b)).
pub const BY: &str = "Huragok by the Huragok contributors.";

/// Its copyright notice.
pub const COPYRIGHT: &str = "Copyright (C) 2026 the Huragok contributors.";

/// Where the GNU licences' texts are.
pub const GNU_LICENCES: &str = "https://www.gnu.org/licenses/";

/// The credit to ONI RCON (D30, P46), in `10` §1's words. A modified version keeps it (NOTICE, 7(b)).
pub const ONI_RCON: &str = "Many of Huragok's ideas come from ONI RCON by Arche Labs (viik), https://github.com/viik2k/oni-rcon, \
                            including features first built by ibigs, LLC (RifleJock), https://github.com/ibigsnet/oni-rcon. \
                            Huragok was written from scratch; it contains none of their code.";

/// rcburke92, for the one fact (P46).
pub const FLOOD_MAP: &str = "Thanks to rcburke92's project-reclaimer-server-manager for the fact that a server needs \
                             050_floodvoi.map to play Flood Infection.";

/// The fan project's disclaimer (P46).
pub const FAN_PROJECT: &str = "Huragok is an unofficial, fan-made program: not made, endorsed or supported by Microsoft, \
                               Halo Studios, or Project Reclaimer's developers. Halo is a trademark of the Microsoft \
                               group of companies.";

/// Microsoft's notice for the game's words Huragok quotes ([`crate::NOTICES`]), as Microsoft's Game Content Usage
/// Rules ask for it (P46), with [`MICROSOFT_RULES`] wherever it's shown.
pub const MICROSOFT: &str = "Halo 3: ODST © Microsoft Corporation. Huragok was created under Microsoft's \"Game Content \
                             Usage Rules\" using assets from Halo 3: ODST, and it is not endorsed by or affiliated with \
                             Microsoft.";

/// Microsoft's Game Content Usage Rules.
pub const MICROSOFT_RULES: &str = "https://www.xbox.com/en-US/developers/rules";

/// The alert sound's line (D40): Huragok's own, CC0.
pub const SOUND: &str = "The alert sound, Two lamps, is Huragok's own, made from arithmetic alone by \
                         tools/alert-sounds/make.py, and offered as CC0 1.0.";

/// The fonts' line: the three the window carries, and egui's own.
pub const FONTS: &str = "Fonts: Atkinson Hyperlegible (Braille Institute of America), Cascadia Mono (Microsoft) and \
                         Doto (The Doto Project Authors), each under the SIL Open Font License 1.1; and egui's own, \
                         named in NOTICE.";

/// The crates' line: NOTICE lists them, and the program carries their licence texts ([`crate::licences`]).
pub const CRATES: &str = "And the Rust crates Huragok is built from, each under its own licence (MIT, Apache 2.0, BSD \
                          and the like): NOTICE lists them. Their licence texts and copyright notices are inside \
                          Huragok: huragok licences, typed in a terminal, prints them.";

/// A licence's name in words, from its SPDX id; the id itself for one Huragok has never had.
pub fn licence_name(id: &str) -> &str {
    match id {
        "AGPL-3.0-or-later" => "the GNU Affero General Public License, version 3 or any later version",
        "GPL-3.0-or-later" => "the GNU General Public License, version 3 or any later version",
        other => other,
    }
}

/// The licence's line, as the AGPL's "Appropriate Legal Notices" ask: the copyright, that it may be shared and
/// changed under the licence, with no warranty, and where the licence's text is.
pub fn licence_line() -> String {
    format!(
        "{COPYRIGHT} Huragok is free software: you may share and change it under {} ({LICENCE}), with the additional \
         terms in NOTICE. It comes with no warranty. The licence's text is in LICENSE, beside Huragok's source, and at \
         {GNU_LICENCES}.",
        licence_name(LICENCE)
    )
}

/// What `/source` and the window say of where the source is: its address from `source.url` ([`SOURCE`] unless the host
/// set another), or plainly that it isn't published, should the setting be made empty.
pub fn source_line(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() {
        "Huragok's source isn't published yet: once it is, its address goes in the source.url setting, and !source in \
         game and /source on Discord give it to everyone."
            .to_owned()
    } else {
        format!("Huragok's source: {url}. Everyone can ask for it: !source in game, /source on Discord.")
    }
}

/// The credits the Discord bot's `/source` gives after the source and licence: who made it, ONI RCON's credit,
/// rcburke92's, the disclaimer and Microsoft's notice with its link.
pub fn for_discord() -> String {
    format!("{BY} {ONI_RCON}\n{FLOOD_MAP}\n{FAN_PROJECT}\n{MICROSOFT} The rules: {MICROSOFT_RULES}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NOTICE at the source's root, with every run of whitespace one space (its lines are wrapped).
    fn notice() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../NOTICE");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn notice_says_the_credits_in_these_words() {
        let notice = notice();
        for line in [BY, COPYRIGHT, ONI_RCON, FLOOD_MAP, FAN_PROJECT, MICROSOFT, MICROSOFT_RULES, GNU_LICENCES] {
            assert!(notice.contains(line), "NOTICE doesn't say: {line}");
        }
        assert!(notice.contains(&format!("Huragok's original source: {SOURCE}.")), "NOTICE's section 1 names the source");
        assert!(!notice.contains("Written for Huragok's first publication"), "the switch's paragraph went at the switch");
    }

    /// The switch at the first publication (decided 24 December 2026, P44): LICENSE is the AGPL's text, which the
    /// workspace's `license` field names.
    #[test]
    fn the_licence_is_the_agpl_whose_text_is_in_license() {
        assert_eq!(LICENCE, "AGPL-3.0-or-later");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../LICENSE");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut lines = text.lines().map(str::trim);
        assert_eq!(lines.next(), Some("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert_eq!(lines.next(), Some("Version 3, 19 November 2007"));
        assert!(licence_line().contains("the GNU Affero General Public License, version 3 or any later version (AGPL-3.0-or-later)"), "{}", licence_line());
    }

    /// Section 7 asks that the source files carry the additional terms or say where they are: each crate's own root
    /// file starts with the one line that does (approved 4 December 2026), a new crate's too.
    #[test]
    fn each_crates_root_file_points_to_the_additional_terms() {
        const POINTER: &str = "// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.";
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut roots = 0;
        for entry in std::fs::read_dir(&crates).unwrap() {
            let folder = entry.unwrap().path();
            for name in ["lib.rs", "main.rs"] {
                let file = folder.join("src").join(name);
                let Ok(text) = std::fs::read_to_string(&file) else { continue };
                assert_eq!(text.lines().next(), Some(POINTER), "{}'s first line", file.display());
                roots += 1;
            }
        }
        assert!(roots > 10, "the crates' root files found: {roots}");
    }

    #[test]
    fn the_credit_to_oni_rcon_is_10s_own_words_with_both_links() {
        assert!(ONI_RCON.starts_with("Many of Huragok's ideas come from ONI RCON by Arche Labs (viik), "));
        assert!(ONI_RCON.contains("https://github.com/viik2k/oni-rcon,") && ONI_RCON.contains("https://github.com/ibigsnet/oni-rcon."));
        assert!(ONI_RCON.ends_with("Huragok was written from scratch; it contains none of their code."));
        assert!(!ONI_RCON.contains("  "), "one space between words: {ONI_RCON}");
    }

    #[test]
    fn the_licence_line_follows_the_workspaces_licence() {
        let line = licence_line();
        assert!(line.starts_with(COPYRIGHT) && line.contains(&format!("({LICENCE})")), "{line}");
        assert!(line.contains("no warranty") && line.contains("LICENSE") && line.contains(GNU_LICENCES), "{line}");
        assert_eq!(licence_name("AGPL-3.0-or-later"), "the GNU Affero General Public License, version 3 or any later version");
        assert_eq!(licence_name("MIT"), "MIT");
    }

    #[test]
    fn the_crates_line_says_where_their_licence_texts_are() {
        assert!(CRATES.contains("NOTICE lists them") && CRATES.contains("huragok licences"), "{CRATES}");
    }

    #[test]
    fn the_source_is_said_plainly_when_it_isnt_published() {
        assert!(source_line("").contains("isn't published yet"));
        assert!(source_line("  ").contains("isn't published yet"));
        assert_eq!(source_line(SOURCE), format!("Huragok's source: {SOURCE}. Everyone can ask for it: !source in game, /source on Discord."));
        assert_eq!(source_line(" https://example.org/huragok "), "Huragok's source: https://example.org/huragok. Everyone can ask for it: !source in game, /source on Discord.");
    }

    #[test]
    fn discords_credits_carry_microsofts_notice_with_its_link_and_never_another_studio() {
        let said = for_discord();
        assert!(said.contains(MICROSOFT) && said.contains(MICROSOFT_RULES) && said.contains(ONI_RCON) && said.contains(BY));
        assert!(!said.contains("343"), "a standing rule: 343 Industries is never credited");
        for line in [BY, ONI_RCON, FLOOD_MAP, FAN_PROJECT, MICROSOFT, SOUND, FONTS, CRATES] {
            assert!(!line.contains("343") && !line.contains("  "), "{line}");
        }
    }
}
