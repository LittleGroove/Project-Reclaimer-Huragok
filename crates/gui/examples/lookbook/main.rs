//! The lookbook (L1, the cosmetics track's first step): the look's variants drawn by egui itself, to pick
//! from. Picked 2026-12-02, and the window wears the picks now; the lookbook stays so alternatives can be
//! tried and shown again. It draws with the window's own theme and art (`gui::theme`, `gui::art`, `gui::names`,
//! `gui::face`): a change there shows here too.
//!
//! The boot's prototypes (L2, `boot.rs`) are its `09-boot-*` pictures: three directions, each as filmstrips of its
//! full and quick boots and of the check's endings, to pick from before anything goes in the window.
//!
//! ```text
//! cargo run -p gui --example lookbook -- shots <folder> [--fonts <folder>]   every variant as a PNG, and INDEX.md
//! cargo run -p gui --example lookbook -- shots <folder> --only 09-boot       the boot's alone, and their INDEX.md
//! cargo run -p gui --example lookbook -- [--fonts <folder>]                  a window to browse them in
//! ```
//!
//! In the window the reactions' first frame plays their twelve seconds live (the pulse, the holds, the lockouts), and
//! each `09-boot-*-play` entry plays its direction's boots live, a click or a key skipping the one playing.
//!
//! PNGs are drawn as the tests draw the window (`egui_kittest` on wgpu), so they need a GPU adapter. The window's
//! fonts ship inside the program (`gui::theme::FONTS`); the case file's IBM Plex Mono is read from `--fonts` when
//! it's there. Every picture is drawn in code from text grids (`art`): no Halo images, nothing traced, and the places
//! the host's own art goes are marked as placeholders. Behaviour comes from the specs in `design/oni-rcon/` (01 and
//! 03), never ONI RCON's code; its words and art aren't used.

mod boot;
mod mock;
mod sheets;
mod theme;

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, Ui, UiBuilder, vec2};
use gui::page_title;
use lore::Page;

use gui::names;
use gui::theme::Theme;
use mock::{Banner, FaceLook, Glyph, Level, LevelAt, PaletteAt, Rows, Srv, Toasts, Top};
use theme::ThemeId;

/// One picture: its file, its size, its look, what it shows and what's chosen between.
struct Shot {
    file: &'static str,
    size: [f32; 2],
    theme: ThemeId,
    what: &'static str,
    choice: &'static str,
    draw: fn(&mut Ui, &Theme, f64),
    /// Screen pixels a point in its PNG (the boot's sheets draw small frames, so more pixels keep them readable).
    ppp: f32,
}

impl Shot {
    fn ppp(self, ppp: f32) -> Shot {
        Shot { ppp, ..self }
    }
}

const WINDOW: [f32; 2] = [1180.0, 780.0];

fn shot(file: &'static str, size: [f32; 2], theme: ThemeId, what: &'static str, choice: &'static str, draw: fn(&mut Ui, &Theme, f64)) -> Shot {
    Shot { file, size, theme, what, choice, draw, ppp: 1.0 }
}

fn shots() -> Vec<Shot> {
    vec![
        shot("01-face-blocks.png", [1180.0, 450.0], ThemeId::Today,
            "The eight faces as pixel art read off their text (the brackets are the screen's sides; eyes and mouth are the characters): square pixels, the Superintendent's amber, no glow; at 4, 2 and 1 screen pixels a cell; a blink; the alarm's flush",
            "Face style A of three: crisp and plain, one colour whatever the mood",
            |ui, theme, _| sheets::faces(ui, theme, FaceLook::Blocks, "A · Blocks", "square pixels, amber, no glow")),
        shot("01-face-led.png", [1180.0, 470.0], ThemeId::Today,
            "The same faces as lamps on a street sign's board (New Mombasa's signs were how the Superintendent spoke): round lamps, the ones that are off still faintly there, amber with a glow",
            "Face style B of three: the most character; needs 2.5+ screen pixels a lamp to read, so it's bigger in a row",
            |ui, theme, _| sheets::faces(ui, theme, FaceLook::Led, "B · Lamps", "a sign board's lamps, amber, glowing")),
        shot("01-face-mood.png", [1180.0, 450.0], ThemeId::Today,
            "The same faces in their mood's own colour (green fine, cyan starting, yellow look here, red crashed or FAULTED, grey stopped), square pixels, a soft glow",
            "Face style C of three: the colour says the mood before the face is read; loses the Superintendent's amber",
            |ui, theme, _| sheets::faces(ui, theme, FaceLook::Mood, "C · Mood colour", "square pixels in the mood's colour, soft glow")),
        shot("01-face-reactions-blocks.png", [1180.0, 530.0], ThemeId::Today,
            "Live reactions over 12 seconds in style A: idle (the mood), holding a join, a lockout (a 2nd join dropped), a mute replacing it, an alarm (a call for staff) pulsing red at its peak and low, a lower reaction dropped under it, back to idle; the timeline below",
            "How reactions behave and show (priority, 1.2 s lockout, hold bar); the faces and words are the lore's",
            |ui, theme, time| sheets::reactions(ui, theme, FaceLook::Blocks, "Reactions · style A", (time > 0.0).then_some(time))),
        shot("01-face-reactions-led.png", [1180.0, 530.0], ThemeId::Today,
            "The same 12 seconds in style B (lamps)",
            "As above, in the lamp style, to compare the alarm's glow",
            |ui, theme, time| sheets::reactions(ui, theme, FaceLook::Led, "Reactions · style B", (time > 0.0).then_some(time))),
        shot("02-condition-bar.png", [1180.0, 800.0], ThemeId::Today,
            "The alert level (CONDITION's idea) green, yellow and red as a strip of its own under the mood line, with each server's unseen count (a flag and a number) on its row",
            "Placement A of two: impossible to miss, costs a line on every page",
            |ui, theme, _| levels(ui, theme, LevelAt::Bar)),
        shot("02-condition-tabs.png", [1180.0, 720.0], ThemeId::Today,
            "The same three levels as a lamp at the end of the page tabs, with red unseen counts on the tabs (Servers: crashes; Players: calls for staff) and on each server's row",
            "Placement B of two: no extra line; quieter when all is clear",
            |ui, theme, _| levels(ui, theme, LevelAt::Tabs)),
        shot("03-rows-normal.png", WINDOW, ThemeId::Today,
            "Server rows, two lines each: the server's pixel face, name, state, players as a number and a gauge, unseen count; then what it plays, open warnings, and how busy it's been (events a minute, 16 minutes)",
            "Rows A of three: the default for a handful of servers",
            |ui, theme, _| rows_page(ui, theme, Rows::Normal)),
        shot("03-rows-compact.png", WINDOW, ThemeId::Today,
            "Twenty servers in compact rows: one striped line each with its number key (1-9), a state lamp, name, state, players, what it plays, unseen count",
            "Rows B of three: switches on past 12 servers (P38), or always if picked",
            |ui, theme, _| rows_page(ui, theme, Rows::Compact)),
        shot("03-rows-tags.png", [1180.0, 1010.0], ThemeId::Today,
            "Names shortened by a shared community tag (P37): what each server reports, what its row shows, and the rows with the tag as a chip; two \"Big Team\"s keep their tags so they stay apart",
            "Rows C: shortening on (its rules are the spec's) or full names as today",
            |ui, theme, _| tags_page(ui, theme)),
        shot("04-toasts-cards.png", WINDOW, ThemeId::Today,
            "Toasts as cards stacked bottom right above the log panel (a coloured edge, a title, the words, a fuse for the time left), and the crash banner as a solid red strip under the mood line",
            "Toasts and banner, style A of two: familiar, plain",
            |ui, theme, time| toasts_page(ui, theme, time, Toasts::Cards, Banner::Strip)),
        shot("04-toasts-signs.png", WINDOW, ThemeId::Today,
            "Toasts as slim lines top right, each headed by its face and the Superintendent's words (KEEP IT CLEAN!, CRIME DOESN'T PAY!), and the crash banner as a sign board: METROPOLITAN EMERGENCY! in red lamp lettering, then the plain words",
            "Toasts and banner, style B of two: in character; the lore's words carry the tone, the plain words carry the facts",
            |ui, theme, time| toasts_page(ui, theme, time, Toasts::Signs, Banner::Board)),
        shot("05-palette-centre.png", WINDOW, ThemeId::Today,
            "The command palette (P32) in the middle of a dimmed window: \"rest\" typed, every matching action with its part's tag, what it does and a key where it has one",
            "Palette A of two: centred, the window dimmed",
            |ui, theme, _| palette_page(ui, theme, PaletteAt::Centre)),
        shot("05-palette-top.png", WINDOW, ThemeId::Today,
            "The same palette dropped from under the tabs, the page left undimmed",
            "Palette B of two: lighter; the page stays readable",
            |ui, theme, _| palette_page(ui, theme, PaletteAt::Top)),
        shot("05-goto.png", WINDOW, ThemeId::Today,
            "Keys 1-9 and the go-to list (P33): number keys on each row, and G's list of servers busiest first with their key, lamp, players, name, what it plays and unseen count",
            "Go-to: as shown, or keys 1-9 only",
            |ui, theme, _| goto_page(ui, theme)),
        shot("06-dossier-pinwheel.png", [1180.0, 900.0], ThemeId::Today,
            "A player opened on the Players page (in place, as every row opens) with a glyph drawn from the player ID (P39): a 4x4 corner turned four ways, in Vergil's sky; IPs hidden (P30) as blocks, the window-wide switch by the search (X); other players' glyphs below",
            "Glyph A of two: a pinwheel; one colour, so colour keeps its meaning",
            |ui, theme, _| dossier_page(ui, theme, Glyph::Pinwheel, false)),
        shot("06-dossier-patch.png", [1180.0, 900.0], ThemeId::Today,
            "The same player with glyph B: a shield-shaped patch, its pattern mirrored, its colour one of five picked by the ID",
            "Glyph B of two: more varied between players; the colour carries no meaning",
            |ui, theme, _| dossier_page(ui, theme, Glyph::Patch, false)),
        shot("06-dossier-shown.png", [1180.0, 900.0], ThemeId::Today,
            "IPs shown: the switch says so in yellow until the window closes (an example address from the documentation range)",
            "IP reveal: per window session (P30) as shown; per player is the alternative",
            |ui, theme, _| dossier_page(ui, theme, Glyph::Pinwheel, true)),
        shot("07-theme-today.png", WINDOW, ThemeId::Today,
            "The Servers page as it is today (egui's own fonts, New Mombasa at night), the baseline",
            "Theme A of three: today's",
            |ui, theme, _| theme_page(ui, theme, FaceLook::Text, Rows::Today)),
        shot("07-theme-casefile.png", WINDOW, ThemeId::CaseFile,
            "The same page as a case file: IBM Plex Mono everywhere, headings in spaced capitals set into thin rules in the part's colour, warm paper-white text, square corners, no bold; pixel faces in amber",
            "Theme B of three: \"dossier\" style, Huragok's own take (the parts' colours, not one accent)",
            |ui, theme, _| theme_page(ui, theme, FaceLook::Blocks, Rows::Normal)),
        shot("07-theme-signs.png", WINDOW, ThemeId::Signs,
            "The same page as New Mombasa's street signs at night: the mood line is a sign board (the face in lamps of its mood's colour, the notice in Doto's dot lettering), everything else in Atkinson Hyperlegible, logs in Cascadia Mono; near-black, brighter VISR colours",
            "Theme C of three, picked with face C as lamps (2026-12-02): the lore's own look; the most readable body text",
            |ui, theme, _| theme_page(ui, theme, FaceLook::MoodLamps, Rows::Normal)),
        shot("08-about-page.png", [1180.0, 1060.0], ThemeId::Today,
            "About, as a section of the Huragok page: Huragok's mark (placeholder for the host's art), the three parts, then every credit line as a clearly marked placeholder naming the decision its words wait on (D33, D34, D40)",
            "About A of two: on the Huragok page",
            |ui, theme, _| about_page(ui, theme)),
        shot("08-about-dialog.png", WINDOW, ThemeId::Today,
            "The same About as a box over the window, from the palette or the Huragok page, closed with Esc",
            "About B of two: a box over any page",
            |ui, theme, _| about_box(ui, theme)),
    ]
    .into_iter()
    .chain(boot::shots())
    .collect()
}

// ---- the pictures --------------------------------------------------------------------------------------------------

/// The three alert levels, each the top of a window over three servers.
fn levels(ui: &mut Ui, theme: &Theme, at: LevelAt) {
    let all = mock::fleet(true);
    let pick = |names: &[&str]| -> Vec<Srv> { all.iter().filter(|s| names.contains(&s.name.as_str())).cloned().collect() };
    let mut calm = mock::fleet(false);
    calm.retain(|s| ["Big Team", "Snipers", "Swat"].contains(&s.name.as_str()));
    let mut starting = pick(&["Big Team", "Snipers", "Firefight"]);
    starting[1].look_at = 1;
    starting[1].flags = 0;
    let alarmed = pick(&["Big Team", "Snipers", "Swat"]);
    let states = [
        (Level::Clear, calm, "3 of 3 servers up · nothing unseen", vec![]),
        (Level::LookHere, starting, "Firefight is starting · 1 warning open on Snipers", vec![]),
        (Level::Alert, alarmed, "3 unseen: 2 calls for staff on Snipers, Swat crashed · each clears as you open its server", vec![(Page::Servers, 1), (Page::Players, 2)]),
    ];
    egui::Frame::new().fill(theme.sunken).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (level, fleet, says, badges) in states {
            egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
                top.level = Some((level, at, says.to_string()));
                if at == LevelAt::Tabs {
                    top.badges = badges;
                }
                mock::top(ui, theme, &top);
                ui.separator();
                for srv in fleet.iter().skip(1) {
                    mock::server_row(ui, theme, srv, Rows::Normal, FaceLook::Blocks, &srv.name, None, None, false);
                }
            });
            ui.add_space(8.0);
        }
    });
}

fn rows_page(ui: &mut Ui, theme: &Theme, rows: Rows) {
    let fleet = if rows == Rows::Compact { mock::big_fleet() } else { mock::fleet(true) };
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, rows, FaceLook::Blocks, rows == Rows::Compact));
}

fn tags_page(ui: &mut Ui, theme: &Theme) {
    let reported = ["NIGHTSHIFT · Big Team", "NIGHTSHIFT · Snipers", "NIGHTSHIFT · Forge", "BRAVO6 · Big Team", "BRAVO6 · Swat", "Lone Wolves Test"];
    let shorts = names::shorten(&reported);
    let template = mock::fleet(false);
    let fleet: Vec<Srv> = reported
        .iter()
        .enumerate()
        .map(|(i, name)| Srv { name: name.to_string(), ..template[i % template.len()].clone() })
        .collect();
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| {
        mock::heading(ui, theme, Page::Servers, "Every server: start, stop and restart them; open one for its console in the panel below.");
        egui::Frame::new().fill(theme.raised).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("names").num_columns(3).spacing(vec2(18.0, 2.0)).show(ui, |ui| {
                for title in ["What the server reports", "Its row shows", "Its tag"] {
                    ui.label(RichText::new(title).color(theme.dim));
                }
                ui.end_row();
                for (name, short) in reported.iter().zip(&shorts) {
                    ui.label(*name);
                    ui.label(RichText::new(&short.label).strong());
                    ui.label(RichText::new(short.tag.clone().unwrap_or_else(|| "—".into())).color(theme.cyan));
                    ui.end_row();
                }
            });
        });
        ui.add_space(6.0);
        mock::every_row(ui, theme, &fleet);
        ui.separator();
        for (srv, short) in fleet.iter().zip(&shorts) {
            mock::server_row(ui, theme, srv, Rows::Normal, FaceLook::Blocks, &short.label, short.tag.as_deref(), None, false);
        }
    });
}

fn toasts_page(ui: &mut Ui, theme: &Theme, _time: f64, toasts: Toasts, banner: Banner) {
    let fleet = mock::fleet(true);
    let mut top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    top.banner = Some(banner);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, Rows::Normal, FaceLook::Blocks, false));
    let screen = ui.max_rect();
    mock::toasts(ui, theme, toasts, screen);
}

fn palette_page(ui: &mut Ui, theme: &Theme, at: PaletteAt) {
    let fleet = mock::fleet(false);
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, Rows::Normal, FaceLook::Blocks, false));
    let screen = ui.max_rect();
    mock::palette(ui, theme, at, screen);
}

fn goto_page(ui: &mut Ui, theme: &Theme) {
    let fleet = mock::fleet(true);
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, Rows::Normal, FaceLook::Blocks, true));
    let screen = ui.max_rect();
    mock::goto(ui, theme, &fleet, screen);
}

fn dossier_page(ui: &mut Ui, theme: &Theme, glyph: Glyph, shown: bool) {
    let fleet = mock::fleet(false);
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Players);
    mock::window(ui, theme, &top, |ui| mock::players_page(ui, theme, glyph, shown));
}

fn theme_page(ui: &mut Ui, theme: &Theme, face: FaceLook, rows: Rows) {
    let fleet = mock::fleet(false);
    let top = Top::new(face, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, rows, face, false));
}

fn about_page(ui: &mut Ui, theme: &Theme) {
    let fleet = mock::fleet(false);
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Huragok);
    mock::window(ui, theme, &top, |ui| {
        mock::heading(ui, theme, Page::Huragok, "Huragok itself: where it keeps things, its own few settings, and stopping it.");
        ui.label(RichText::new("… the page's sections as today, then:").color(theme.dim));
        ui.add_space(6.0);
        mock::section(ui, theme, "About Huragok", theme.violet);
        ui.add_space(4.0);
        mock::about(ui, theme);
    });
}

fn about_box(ui: &mut Ui, theme: &Theme) {
    let fleet = mock::fleet(false);
    let top = Top::new(FaceLook::Blocks, &fleet, Page::Servers);
    mock::window(ui, theme, &top, |ui| mock::servers_list(ui, theme, &fleet, Rows::Normal, FaceLook::Blocks, false));
    let screen = ui.max_rect();
    mock::about_dialog(ui, theme, screen);
}

// ---- running it ----------------------------------------------------------------------------------------------------

/// Draws `shot` into `ui` in its look.
fn draw(ui: &mut Ui, shot: &Shot, time: f64) {
    let theme = shot.theme.theme();
    theme.style(ui.style_mut(), theme.amber);
    (shot.draw)(ui, theme, time);
}

/// Every shot as a PNG in `out`, and INDEX.md beside them.
fn shoot(out: &Path, folder: Option<&Path>, only: Option<&str>) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let all = shots();
    let picked: Vec<&Shot> = all.iter().filter(|s| only.is_none_or(|o| s.file.contains(o))).collect();
    for shot in &picked {
        let fonts = theme::fonts(shot.theme.theme(), folder);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(shot.size)
            .with_pixels_per_point(shot.ppp)
            .with_context_setup(move |ctx| ctx.set_fonts(fonts))
            .build_ui(|ui| draw(ui, shot, 0.0));
        harness.run();
        let image = harness.render()?;
        image.save(out.join(shot.file)).map_err(|e| format!("{}: {e}", shot.file))?;
        println!("{}", shot.file);
    }
    std::fs::write(out.join("INDEX.md"), index(&picked)).map_err(|e| format!("INDEX.md: {e}"))?;
    Ok(())
}

/// INDEX.md for the pictures made: the lookbook's, or the boot's alone.
fn index(all: &[&Shot]) -> String {
    let boot_only = !all.is_empty() && all.iter().all(|shot| boot::is_boot(shot.file));
    if boot_only {
        let mut text = boot::index_head();
        text.push_str("One entry a picture: what it shows (and its frames, with their times). **Choice:** what it's for picking.

");
        for shot in all {
            text.push_str(&format!("- `{}`: {}. **Choice:** {}.
", shot.file, shot.what, shot.choice));
            text.push_str(&boot::frames_index(shot.file).unwrap_or_default());
        }
        text.push_str(&boot::notes());
        return text;
    }
    let mut text = String::from(
        "# Huragok's lookbook (L1)\n\n\
         Drawn by egui itself (`cargo run -p gui --example lookbook -- shots <folder>`), from the code in\n\
         `crates/gui/examples/lookbook/` and the window's own theme and art (`crates/gui/src/theme.rs`, `art.rs`). The\n\
         picks of 2026-12-02: face C as lamps, B, B, rows as shown, B, A, the pinwheel, C, A. Invented servers\n\
         and players only. All art is drawn in code from text grids; magenta hatched boxes and \"PLACEHOLDER\" lines\n\
         mark where the host's art and the decided words go.\n\n",
    );
    text.push_str("One line a picture: what it shows. **Choice:** what it's for picking.\n\n");
    for shot in all {
        text.push_str(&format!("- `{}`: {}. **Choice:** {}.\n", shot.file, shot.what, shot.choice));
    }
    text.push_str(
        "\n## Notes for picking\n\n\
         - The face style (01), the alert level (02) and the theme (07) are separate picks. 02-06 and 08 are drawn in\n  \
           today's theme with face style A, so only the item itself changes.\n\
         - The faces are the eight text faces read off as pixels (32 by 22 cells): the brackets are the screen's sides,\n  \
           the eye and mouth characters are the eyes and mouth. Nothing new is invented for them; a blink only closes\n  \
           `o` and `O` eyes, and an alarm only flushes the face red.\n\
         - Which face and words each event gets (01-face-reactions) is PROPOSED: a join `[^_^]`; a mute `[o_O]` KEEP IT\n  \
           CLEAN! and a ban `[>_<]` CRIME DOESN'T PAY! (the callouts' own); a call for staff `[o_O]` BE A HERO! REPORT\n  \
           VIOLATORS!, highest, pulsing red. The words are the lore's notices, never new ones.\n\
         - The alert level uses Huragok's own words and the VISR's yellow (ALL CLEAR, LOOK HERE, ALERT), not ONI RCON's\n  \
           \"CONDITION GREEN / AMBER / RED\" (their UI words; and amber is the Superintendent's own colour here).\n\
         - The palette opens with Ctrl+K here (PROPOSED; ONI RCON used Ctrl+P), the go-to list with G, servers with 1-9.\n\
         - The player glyphs are Huragok's own: FNV-1a then SplitMix64 over the ID, a pinwheel (turned four ways) or a\n  \
           mirrored patch, not ONI RCON's 12x12 SHA-512 mirror.\n\
         - `cargo run -p gui --example lookbook -- --fonts <this folder>/fonts` opens a window to browse them all; there\n  \
           the reactions' first frame plays the twelve seconds live.\n",
    );
    text.push_str("\n## Fonts (all free to ship)\n\n");
    text.push_str("- egui's own (today's look): Ubuntu Light (Ubuntu Font Licence 1.0) and Hack (MIT, Bitstream Vera licence).\n");
    for font in &gui::theme::FONTS {
        text.push_str(&format!("- {}: {}; from {}. Inside the program.\n", font.name, font.licence, font.from));
    }
    text.push_str("- IBM Plex Mono (the case file): SIL Open Font License 1.1; from https://github.com/google/fonts/tree/main/ofl/ibmplexmono. Read from `--fonts` when it's there.\n");
    text
}

/// The window to browse them in: a list on the left, the picture moving (blinks, pulses) on the right.
struct Browse {
    picked: usize,
    shots: Vec<Shot>,
    /// Where IBM Plex Mono may be.
    folder: Option<PathBuf>,
    /// The look whose fonts are set.
    fonts_for: Option<ThemeId>,
}

impl eframe::App for Browse {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let time = ui.input(|input| input.time);
        self.show(ui, time);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

impl Browse {
    fn show(&mut self, ui: &mut Ui, time: f64) {
        let wanted = self.shots[self.picked].theme;
        if self.fonts_for != Some(wanted) {
            self.fonts_for = Some(wanted);
            ui.ctx().set_fonts(theme::fonts(wanted.theme(), self.folder.as_deref()));
        }
        egui::Panel::left("shots").default_size(260.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, shot) in self.shots.iter().enumerate() {
                    if ui.selectable_label(self.picked == i, shot.file).clicked() {
                        self.picked = i;
                    }
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let shot = &self.shots[self.picked];
            ui.label(RichText::new(shot.choice).strong());
            ui.label(shot.what);
            egui::ScrollArea::both().show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(shot.size[0], shot.size[1]), egui::Sense::hover());
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                child.set_clip_rect(rect.intersect(ui.clip_rect()));
                draw(&mut child, shot, time);
            });
        });
    }
}

/// The browsing window as a picture (`browse-png <file> <shot number>`): to check it draws, without opening it.
fn browse_png(file: &Path, picked: usize, folder: Option<PathBuf>) -> Result<(), String> {
    let mut browse = Browse { picked, shots: shots(), folder, fonts_for: None };
    let mut harness = egui_kittest::Harness::builder().with_size([1500.0, 920.0]).build_ui(|ui| browse.show(ui, 5.05));
    harness.run();
    harness.run();
    harness.render()?.save(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn browse(folder: Option<PathBuf>) -> Result<(), String> {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Huragok lookbook").with_inner_size([1500.0, 920.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "huragok-lookbook",
        native,
        Box::new(move |_cc| Ok(Box::new(Browse { picked: 0, shots: shots(), folder, fonts_for: None }))),
    )
    .map_err(|e| format!("the window couldn't open: {e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fonts_arg = args.iter().position(|a| a == "--fonts").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let only = args.iter().position(|a| a == "--only").and_then(|i| args.get(i + 1)).cloned();
    let result = match args.first().map(String::as_str) {
        Some("browse-png") => match (args.get(1), args.get(2).and_then(|n| n.parse().ok())) {
            (Some(file), Some(picked)) => browse_png(Path::new(file), picked, fonts_arg),
            _ => Err("usage: lookbook browse-png <file.png> <shot number> [--fonts <folder>]".into()),
        },
        Some("shots") => match args.get(1) {
            Some(out) => {
                let out = PathBuf::from(out);
                let folder = fonts_arg.unwrap_or_else(|| out.join("fonts"));
                shoot(&out, Some(&folder), only.as_deref())
            }
            None => Err("usage: lookbook shots <folder> [--fonts <folder>] [--only <part of a file name>]".into()),
        },
        _ => browse(fonts_arg),
    };
    if let Err(why) = result {
        eprintln!("lookbook: {why}");
        std::process::exit(1);
    }
}
