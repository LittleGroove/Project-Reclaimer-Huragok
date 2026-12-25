//! The look, all of it, in this one file (L1): every colour, font, size, spacing, corner, how the Superintendent's
//! face is drawn and which face each reaction gets, and how long everything lasts. A later change to how the window
//! looks is a change here: the pages ask the theme ([`current`]) and never name a colour or a size of their own.
//!
//! The window wears [`STREET_SIGNS`], picked 2026-12-02: New Mombasa's street signs at night. The mood line
//! is a sign board in dot lettering (Doto), the body text Atkinson Hyperlegible, monospace Cascadia Mono, on near-black
//! with the VISR's brighter colours, and the face is drawn as coloured lamps on a sign board, coloured by its mood.
//! [`TODAY`] (the window before L1) and [`CASE_FILE`] stay for the lookbook (`examples/lookbook`), so alternatives can
//! be shown again.
//!
//! The fonts ship inside the program ([`FONTS`]): each is under the SIL Open Font License 1.1, its licence beside it
//! in `assets/fonts/`. So does Huragok's own alert sound ([`ALERT_SOUND`], CC0, `assets/sounds/`).
//!
//! The boot (L2, picked 2026-12-03: A, Lights on) is here too ([`BootLook`]): where the sign board, the
//! face, the lettering, the scenes and the check's lines go, and how long each step takes.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};
use lore::{Colour, Face, Part};
use service::clearance::Timing as CheckTiming;

// ---- fonts -------------------------------------------------------------------------------------------------------

/// A font the looks can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    /// egui's own proportional face (Ubuntu Light).
    EguiBody,
    /// egui's own monospace face (Hack).
    EguiMono,
    /// Atkinson Hyperlegible (shipped).
    Atkinson,
    /// Cascadia Mono (shipped).
    Cascadia,
    /// Doto, a dot-matrix face (shipped).
    Doto,
    /// A font the lookbook loads from a file of its own (IBM Plex Mono for the case file): its family name.
    Loaded(&'static str),
}

/// A font shipped inside the program: its family name, its bytes, its name and licence (for E10's NOTICE), where
/// it's from.
pub struct Shipped {
    /// The family name egui knows it by.
    pub family: &'static str,
    /// The file.
    pub bytes: &'static [u8],
    /// Its name.
    pub name: &'static str,
    /// Its licence, and the file in `assets/fonts/` that holds it.
    pub licence: &'static str,
    /// Where it's from.
    pub from: &'static str,
}

/// The fonts the program carries.
pub const FONTS: [Shipped; 3] = [
    Shipped {
        family: "atkinson",
        bytes: include_bytes!("../assets/fonts/AtkinsonHyperlegible-Regular.ttf"),
        name: "Atkinson Hyperlegible",
        licence: "SIL Open Font License 1.1 (assets/fonts/AtkinsonHyperlegible-OFL.txt)",
        from: "https://github.com/google/fonts/tree/main/ofl/atkinsonhyperlegible",
    },
    Shipped {
        family: "cascadia",
        bytes: include_bytes!("../assets/fonts/CascadiaMono.ttf"),
        name: "Cascadia Mono",
        licence: "SIL Open Font License 1.1 (assets/fonts/CascadiaMono-LICENSE.txt)",
        from: "https://github.com/microsoft/cascadia-code",
    },
    Shipped {
        family: "doto",
        bytes: include_bytes!("../assets/fonts/Doto.ttf"),
        name: "Doto (a dot-matrix face, variable)",
        licence: "SIL Open Font License 1.1 (assets/fonts/Doto-OFL.txt)",
        from: "https://github.com/google/fonts/tree/main/ofl/doto",
    },
];

/// A sound shipped inside the program: its name, its file, its licence, how it was made.
pub struct Sound {
    /// Its name.
    pub name: &'static str,
    /// The file (WAV).
    pub bytes: &'static [u8],
    /// Its licence, and the file in `assets/sounds/` that says it.
    pub licence: &'static str,
    /// How it was made.
    pub made: &'static str,
}

/// Huragok's own alert sound, picked 2026-12-03: Two lamps, two bell notes going up a fifth, like two lamps
/// lighting one after the other. The `sound.alert` slot's default: the host's own file in that slot takes its place.
/// How the window plays it is `gui::sound` (picked 2026-12-03, B: the system's own player).
pub const ALERT_SOUND: Sound = Sound {
    name: "Two lamps",
    bytes: include_bytes!("../assets/sounds/two-lamps.wav"),
    licence: "CC0 1.0 (assets/sounds/two-lamps-CC0.txt)",
    made: "tools/alert-sounds/make.py, from arithmetic alone (no recording, sample or game audio)",
};

/// The family the sign lettering is drawn in.
pub const SIGN_FAMILY: &str = "sign";

impl Font {
    fn family(self) -> Option<&'static str> {
        match self {
            Font::EguiBody | Font::EguiMono => None,
            Font::Atkinson => Some("atkinson"),
            Font::Cascadia => Some("cascadia"),
            Font::Doto => Some("doto"),
            Font::Loaded(family) => Some(family),
        }
    }
}

// ---- the parts of a look -------------------------------------------------------------------------------------------

/// Which fonts a look uses for what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fonts {
    /// Everything that's read.
    pub body: Font,
    /// Logs, consoles, IDs, tags.
    pub mono: Font,
    /// What the Superintendent says on its signs (the mood line, toasts, the crash banner).
    pub sign: Font,
}

/// Sizes, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// Ordinary text.
    pub body: f32,
    /// Small print: hints, captions.
    pub small: f32,
    /// Logs and IDs.
    pub mono: f32,
    /// A page's title and tag.
    pub page_title: f32,
    /// The part's name beside a page's title.
    pub page_part: f32,
    /// A server's or a player's name in its row.
    pub row_name: f32,
    /// A notice that says something bigger (the Huragok page's state, a stopped service).
    pub big: f32,
    /// "SUPERINTENDENT" over the mood line.
    pub mood_name: f32,
    /// The Superintendent's notice on the mood line's board, in dot lettering.
    pub mood_notice: f32,
    /// What's going on, under it.
    pub mood_summary: f32,
    /// The words heading a toast, in dot lettering.
    pub toast_notice: f32,
    /// The crash banner's words, in dot lettering.
    pub banner_notice: f32,
    /// A key cap's letters.
    pub key: f32,
    /// What the field manual and About call a heading.
    pub section: f32,
    /// Huragok's name on About.
    pub about_name: f32,
}

/// Room between things, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// Around the page.
    pub page: i8,
    /// Between widgets in a line.
    pub item: f32,
    /// A compact server row's height.
    pub compact_row: f32,
    /// Servers past this many get compact rows (P38).
    pub compact_after: usize,
    /// A toast's width and height, and the gap between toasts.
    pub toast: [f32; 3],
    /// The command palette's and the go-to list's width.
    pub palette_width: f32,
    /// A row in the palette or the go-to list.
    pub palette_row: f32,
    /// The log panel's starting height.
    pub log_panel: f32,
    /// A player's glyph: screen pixels a cell, in the dossier and small.
    pub glyph_px: [f32; 2],
    /// A server row's players gauge, beside who's on: its width and height (players on of its most, cyan; yellow
    /// once it's full).
    pub gauge: [f32; 2],
}

/// How the face is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceLook {
    /// As text, as the window was: `[^_^]`.
    Text,
    /// Square pixels, one colour.
    Blocks,
    /// Round lamps on a sign board, the unlit ones faintly there.
    Lamps,
}

/// The face: its look, whether it wears its mood's colour, and its size in each place (screen pixels a cell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceStyle {
    /// Text, blocks or lamps.
    pub look: FaceLook,
    /// Each face in its mood's colour ([`Theme::face_colour`]); otherwise the Superintendent's amber.
    pub mood_colours: bool,
    /// How much lit lamps glow (0 none).
    pub glow: f32,
    /// The mood line.
    pub px_mood: f32,
    /// A server's row.
    pub px_row: f32,
    /// A toast.
    pub px_toast: f32,
    /// The crash banner.
    pub px_banner: f32,
    /// The field manual's faces.
    pub px_manual: f32,
}

/// How long things take and last, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// A reaction of the same priority this soon after the last is dropped (01 §10).
    pub lockout: f64,
    /// The red pulse of an alarmed face: one swing, peak to peak.
    pub alarm_period: f64,
    /// A blink: one in every this many seconds…
    pub blink_every: f64,
    /// …closed for this long.
    pub blink_for: f64,
    /// A toast's life, and an alert's toast's.
    pub toast: f64,
    /// An alert's toast.
    pub toast_alert: f64,
    /// Toasts shown at once at most (a new one drops the oldest).
    pub toasts_at_once: usize,
    /// The crash banner, unless dismissed.
    pub banner: f64,
    /// The alert level stays at ALERT this long after any alert, even seen (01 §13).
    pub alert_recent: f64,
    /// Lines older than this when they arrive are history: no reaction, no alert.
    pub history: i64,
    /// How often the window draws while something moves (a pulse, a blink, a toast's fuse).
    pub frame: f64,
}

/// Something that happened that the face reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Happened {
    /// A player joined a server.
    Join,
    /// Someone was muted.
    Mute,
    /// Someone was kicked.
    Kick,
    /// Someone was banned.
    Ban,
    /// A player called for staff.
    Call,
}

/// How the face takes it: its face, the lore's words (a notice's key, `""` for none), its priority (1 low to 3
/// high), how long it holds, and whether it pulses red.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    /// What happened.
    pub what: Happened,
    /// The face it shows.
    pub face: Face,
    /// A notice's key in the lore (its words are the lore's, never new ones).
    pub notice: &'static str,
    /// 1 low to 3 high: higher interrupts, equal replaces after the lockout, lower is dropped.
    pub priority: u8,
    /// How long it holds before the face goes back to the mood.
    pub hold: f64,
    /// It pulses red while it holds.
    pub alarm: bool,
}

/// The reactions picked from the lookbook (2026-12-02): a join `[^_^]`; a mute `[o_O]` KEEP IT CLEAN!; a
/// kick or a ban `[>_<]` CRIME DOESN'T PAY! (the callouts' own); a call for staff `[o_O]` BE A HERO! REPORT
/// VIOLATORS!, highest, pulsing red.
pub const REACTIONS: [Reaction; 5] = [
    Reaction { what: Happened::Join, face: Face::Happy, notice: "", priority: 1, hold: 4.0, alarm: false },
    Reaction { what: Happened::Mute, face: Face::Confused, notice: "clean", priority: 1, hold: 4.0, alarm: false },
    Reaction { what: Happened::Kick, face: Face::Angry, notice: "crime", priority: 2, hold: 4.5, alarm: false },
    Reaction { what: Happened::Ban, face: Face::Angry, notice: "crime", priority: 2, hold: 4.5, alarm: false },
    Reaction { what: Happened::Call, face: Face::Confused, notice: "hero", priority: 3, hold: 6.0, alarm: true },
];

/// How the face takes `what`.
pub fn reaction(what: Happened) -> Reaction {
    REACTIONS.into_iter().find(|r| r.what == what).unwrap_or(REACTIONS[0])
}

/// The boot (L2, as picked: A, Lights on): a sign board warms up lamp by lamp and tests its lamps; the face wakes
/// on it ([-.-] then [o_o]); HURAGOK lights letter by letter; in the full boot Huragok's three parts take the board in
/// turn, their art under it; the check rolls in under the board a line at a time; the board gives the verdict and the
/// face takes the verdict's face.
///
/// It's laid out at [`BootLook::size`] (the window's first size) and scaled to fit the window, so every place and size
/// here is in those points; every time is in seconds from the boot's start. The check's own pace (a line after the
/// one before, the verdict's hold, the fade) is the clearance model's [`CheckTiming`], shared with `huragok console`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BootLook {
    /// The size it's laid out at.
    pub size: [f32; 2],
    /// The sign board: left, top, width, height.
    pub board: [f32; 4],
    /// The face on it: left, top, points a lamp.
    pub face: [f32; 3],
    /// HURAGOK on the board: left, top, size.
    pub name: [f32; 3],
    /// The line under it (the version, what it's for, the computer): left, top, size.
    pub subtitle: [f32; 3],
    /// What the board says (a part's name, PARDON OUR DUST!, the verdict): left, top, size.
    pub notice: [f32; 3],
    /// The words under that: left, top, width, size.
    pub words: [f32; 4],
    /// A scene's panel under the board: left, top, width, height.
    pub scene: [f32; 4],
    /// Its art's room inside it: from each side, from the top, from the bottom.
    pub scene_inset: [f32; 3],
    /// The check's lines under the board: the lamps' centre, the labels' left, the values' right edge, the first line's
    /// top, the most room a line takes, and the bottom they keep above (fewer points a line when there are many).
    pub lines: [f32; 6],
    /// A line's label size and its value's.
    pub line_text: [f32; 2],
    /// The keys that skip it: the line's centre.
    pub keys: f32,
    /// The fuse along the bottom, the time left: its top and height.
    pub fuse: [f32; 2],
    /// The full boot's timings.
    pub full: CheckTiming,
    /// The quick boot's.
    pub quick: CheckTiming,
    /// The full boot: the board's lamps come on one by one over this.
    pub power: f64,
    /// Then the lamp test: every lamp lit over these two spans (from, to).
    pub lamp_test: [[f64; 2]; 2],
    /// Then the face's lamps light, asleep [-.-]: from, over.
    pub wake: [f64; 2],
    /// It's awake [o_o] from here.
    pub awake: f64,
    /// HURAGOK lights letter by letter: from, over.
    pub name_lights: [f64; 2],
    /// The face blinks: first at, then once each, shut for.
    pub blink: [f64; 3],
    /// A line fades in over this.
    pub line_in: f64,
    /// A scene fades in and out over this.
    pub scene_fade: f64,
    /// Huragok's scene's art lights over this share of it.
    pub mend_over: f64,
    /// A key or a click skips it only this long after it shows (a key still down from opening the window doesn't).
    pub listen_after: f64,
    /// The longest it waits for the service's word on which boot plays; past it, the full boot plays regardless.
    pub decide: f64,
}

/// The pick, A (2026-12-03), as the lookbook's prototype drew it.
pub const BOOT: BootLook = BootLook {
    size: [1180.0, 780.0],
    board: [190.0, 56.0, 800.0, 240.0],
    face: [226.0, 110.0, 6.0],
    name: [466.0, 66.0, 66.0],
    subtitle: [470.0, 142.0, 14.0],
    notice: [468.0, 172.0, 26.0],
    words: [470.0, 210.0, 500.0, 15.0],
    scene: [290.0, 322.0, 600.0, 330.0],
    scene_inset: [20.0, 40.0, 20.0],
    lines: [214.0, 230.0, 976.0, 320.0, 27.0, 700.0],
    line_text: [13.5, 14.0],
    keys: 716.0,
    fuse: [776.0, 2.0],
    full: CheckTiming { intro: 2.4, scene: 1.5, every: 0.18, beat: 0.18, hold: 1.2, fade: 0.4 },
    quick: CheckTiming { intro: 0.25, scene: 0.0, every: 0.15, beat: 0.15, hold: 0.9, fade: 0.3 },
    power: 0.5,
    lamp_test: [[0.5, 0.65], [0.75, 0.9]],
    wake: [1.0, 0.55],
    awake: 1.6,
    name_lights: [1.6, 0.6],
    blink: [2.6, 3.1, 0.18],
    line_in: 0.12,
    scene_fade: 0.25,
    mend_over: 0.6,
    listen_after: 0.15,
    decide: 0.4,
};

/// A look: its colours by role, its fonts, sizes, room, corners, the face, and its timings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Its name, for the lookbook.
    pub name: &'static str,
    /// The page behind everything.
    pub bg: Color32,
    /// The mood line's and the log panel's ground.
    pub panel: Color32,
    /// Cards, popups, striped rows.
    pub raised: Color32,
    /// Fields, sign boards.
    pub sunken: Color32,
    /// Rules and edges.
    pub line: Color32,
    /// Ordinary text.
    pub text: Color32,
    /// Text that matters less: times, details.
    pub dim: Color32,
    /// VISR: friendly, running, healthy, done.
    pub green: Color32,
    /// VISR: hostile, crashed, FAULTED, errors.
    pub red: Color32,
    /// VISR: look here.
    pub yellow: Color32,
    /// Starting; players; moderation.
    pub cyan: Color32,
    /// Restarts and countdowns.
    pub magenta: Color32,
    /// Huragok's own.
    pub violet: Color32,
    /// The Superintendent's own.
    pub amber: Color32,
    /// Vergil's own.
    pub sky: Color32,
    /// Nothing going on: stopped, asleep.
    pub grey: Color32,
    /// Its fonts.
    pub fonts: Fonts,
    /// Its sizes.
    pub size: Sizes,
    /// Its room.
    pub space: Spacing,
    /// Corners, in points.
    pub radius: u8,
    /// Headings in spaced capitals, set into a rule.
    pub caps: bool,
    /// The face.
    pub face: FaceStyle,
    /// How long things last.
    pub time: Timing,
    /// The boot.
    pub boot: BootLook,
}

const SIZES: Sizes = Sizes {
    body: 13.5,
    small: 11.0,
    mono: 13.0,
    page_title: 18.0,
    page_part: 14.0,
    row_name: 15.0,
    big: 16.0,
    mood_name: 11.0,
    mood_notice: 24.0,
    mood_summary: 15.0,
    toast_notice: 16.0,
    banner_notice: 26.0,
    key: 11.0,
    section: 15.0,
    about_name: 30.0,
};

const SPACING: Spacing = Spacing {
    page: 8,
    item: 8.0,
    compact_row: 22.0,
    compact_after: 12,
    toast: [600.0, 46.0, 8.0],
    palette_width: 640.0,
    palette_row: 30.0,
    log_panel: 230.0,
    glyph_px: [9.0, 4.0],
    gauge: [26.0, 5.0],
};

const TIMING: Timing = Timing {
    lockout: 1.2,
    alarm_period: 0.8,
    blink_every: 5.5,
    blink_for: 0.2,
    toast: 6.0,
    toast_alert: 12.0,
    toasts_at_once: 6,
    banner: 30.0,
    alert_recent: 15.0,
    history: 120,
    frame: 1.0 / 30.0,
};

/// Picked 2026-12-02: New Mombasa's street signs at night.
pub const STREET_SIGNS: Theme = Theme {
    name: "street signs",
    bg: Color32::from_rgb(0x08, 0x09, 0x0b),
    panel: Color32::from_rgb(0x08, 0x09, 0x0b),
    raised: Color32::from_rgb(0x10, 0x12, 0x15),
    sunken: Color32::from_rgb(0x03, 0x03, 0x04),
    line: Color32::from_rgb(0x22, 0x25, 0x2a),
    text: Color32::from_rgb(0xe8, 0xeb, 0xef),
    dim: Color32::from_rgb(0x84, 0x8c, 0x96),
    green: Color32::from_rgb(0x5d, 0xe8, 0x6e),
    red: Color32::from_rgb(0xff, 0x4d, 0x4d),
    yellow: Color32::from_rgb(0xff, 0xd8, 0x3d),
    cyan: Color32::from_rgb(0x3d, 0xe0, 0xe8),
    magenta: Color32::from_rgb(0xf0, 0x6c, 0xf0),
    violet: Color32::from_rgb(0xb0, 0x84, 0xff),
    amber: Color32::from_rgb(0xff, 0xae, 0x1a),
    sky: Color32::from_rgb(0x5c, 0xbe, 0xff),
    grey: Color32::from_rgb(0x80, 0x86, 0x8e),
    fonts: Fonts { body: Font::Atkinson, mono: Font::Cascadia, sign: Font::Doto },
    size: SIZES,
    space: SPACING,
    radius: 4,
    caps: false,
    face: FaceStyle {
        look: FaceLook::Lamps,
        mood_colours: true,
        glow: 1.0,
        px_mood: 2.5,
        px_row: 1.5,
        px_toast: 1.25,
        px_banner: 1.75,
        px_manual: 2.0,
    },
    time: TIMING,
    boot: BOOT,
};

/// The window as it was before L1 (egui's own fonts, the first colours), for the lookbook.
pub const TODAY: Theme = Theme {
    name: "today",
    bg: Color32::from_rgb(0x0e, 0x12, 0x18),
    panel: Color32::from_rgb(0x0e, 0x12, 0x18),
    raised: Color32::from_rgb(0x13, 0x18, 0x20),
    sunken: Color32::from_rgb(0x09, 0x0c, 0x10),
    line: Color32::from_rgb(0x2a, 0x30, 0x38),
    text: Color32::from_rgb(0xd6, 0xdc, 0xe4),
    dim: Color32::from_rgb(0x7d, 0x87, 0x93),
    green: Color32::from_rgb(0x6c, 0xd6, 0x6c),
    red: Color32::from_rgb(0xff, 0x6b, 0x6b),
    yellow: Color32::from_rgb(0xf2, 0xd0, 0x5a),
    cyan: Color32::from_rgb(0x5c, 0xd8, 0xd8),
    magenta: Color32::from_rgb(0xe0, 0x7c, 0xe8),
    violet: Color32::from_rgb(0xb4, 0x8c, 0xff),
    amber: Color32::from_rgb(0xff, 0xb3, 0x2e),
    sky: Color32::from_rgb(0x6c, 0xc4, 0xff),
    grey: Color32::from_rgb(0x8c, 0x95, 0xa1),
    fonts: Fonts { body: Font::EguiBody, mono: Font::EguiMono, sign: Font::EguiBody },
    size: Sizes { body: 12.5, mono: 12.0, mood_notice: 19.0, ..SIZES },
    space: SPACING,
    radius: 3,
    caps: false,
    face: FaceStyle { look: FaceLook::Text, mood_colours: false, glow: 0.0, ..STREET_SIGNS.face },
    time: TIMING,
    boot: BOOT,
};

/// A case file: one monospace face (IBM Plex Mono, loaded by the lookbook), headings in spaced capitals set into
/// thin rules, square corners, for the lookbook.
pub const CASE_FILE: Theme = Theme {
    name: "case file",
    bg: Color32::from_rgb(0x12, 0x13, 0x15),
    panel: Color32::from_rgb(0x12, 0x13, 0x15),
    raised: Color32::from_rgb(0x1a, 0x1b, 0x1e),
    sunken: Color32::from_rgb(0x0b, 0x0c, 0x0d),
    line: Color32::from_rgb(0x34, 0x33, 0x30),
    text: Color32::from_rgb(0xe4, 0xde, 0xcf),
    dim: Color32::from_rgb(0x8e, 0x88, 0x7a),
    green: Color32::from_rgb(0x8f, 0xc9, 0x7a),
    red: Color32::from_rgb(0xe8, 0x6a, 0x5c),
    yellow: Color32::from_rgb(0xe8, 0xc5, 0x5c),
    cyan: Color32::from_rgb(0x7f, 0xc4, 0xc0),
    magenta: Color32::from_rgb(0xc9, 0x8a, 0xc9),
    violet: Color32::from_rgb(0xa8, 0x94, 0xe8),
    amber: Color32::from_rgb(0xf0, 0xa8, 0x3a),
    sky: Color32::from_rgb(0x82, 0xb4, 0xe0),
    grey: Color32::from_rgb(0x7a, 0x77, 0x70),
    fonts: Fonts { body: Font::Loaded("plex"), mono: Font::Loaded("plex"), sign: Font::Loaded("plex") },
    size: Sizes { body: 12.5, mono: 12.0, mood_notice: 19.0, ..SIZES },
    space: SPACING,
    radius: 0,
    caps: true,
    face: FaceStyle { look: FaceLook::Blocks, mood_colours: false, glow: 0.0, px_mood: 2.0, px_row: 1.0, ..STREET_SIGNS.face },
    time: TIMING,
    boot: BOOT,
};

/// The window's look.
pub const CURRENT: &Theme = &STREET_SIGNS;

/// The window's look.
pub fn current() -> &'static Theme {
    CURRENT
}

impl Theme {
    /// A lore colour in this look.
    pub const fn visr(&self, colour: Colour) -> Color32 {
        match colour {
            Colour::Green => self.green,
            Colour::Red => self.red,
            Colour::Yellow => self.yellow,
            Colour::Cyan => self.cyan,
            Colour::Magenta => self.magenta,
            Colour::Violet => self.violet,
            Colour::Amber => self.amber,
            Colour::Sky => self.sky,
            Colour::Gray => self.grey,
        }
    }

    /// A part's own colour.
    pub const fn part(&self, part: Part) -> Color32 {
        self.visr(part.persona().colour)
    }

    /// A server phase's word's colour.
    pub fn phase(&self, phase: &str) -> Color32 {
        match phase {
            "running" | "external" => self.green,
            "faulted" | "backoff" => self.red,
            "countdown" | "stopping" | "restarting" => self.magenta,
            "launch" | "preparing" | "booting" => self.cyan,
            _ => self.grey,
        }
    }

    /// The colour a face wears when faces wear their mood's ([`FaceStyle::mood_colours`]): green fine, cyan
    /// starting, yellow look here, red crashed or FAULTED, grey stopped or not answering.
    pub const fn face_colour(&self, face: Face) -> Color32 {
        if !self.face.mood_colours {
            return self.amber;
        }
        match face {
            Face::Happy | Face::Bored => self.green,
            Face::Neutral => self.cyan,
            Face::Confused => self.yellow,
            Face::Sad | Face::Angry => self.red,
            Face::Sleeping | Face::Off => self.grey,
        }
    }

    /// Body text this big.
    pub fn body(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }

    /// Monospace this big.
    pub fn mono(&self, size: f32) -> FontId {
        FontId::monospace(size)
    }

    /// Sign lettering this big.
    pub fn sign(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(SIGN_FAMILY.into()))
    }

    /// Rounded corners as this look has them.
    pub fn corners(&self) -> CornerRadius {
        CornerRadius::same(self.radius)
    }

    /// A thin rule in this colour.
    pub fn rule(&self, colour: Color32) -> Stroke {
        Stroke::new(1.0, colour)
    }

    /// A sign board: dark, edged, rounded.
    pub fn board(&self, edge: Color32) -> egui::Frame {
        egui::Frame::new().fill(self.sunken).stroke(Stroke::new(1.0, edge)).corner_radius(self.corners()).inner_margin(Margin::symmetric(10, 6))
    }

    /// egui's fonts with this look's: its body face first for proportional text, its mono face for monospace, its
    /// sign face for [`SIGN_FAMILY`]; egui's own behind each (and the system's behind those, for scripts none of them
    /// have). `loaded` are fonts the lookbook read from files: (family, bytes).
    pub fn font_definitions(&self, loaded: &[(&'static str, Vec<u8>)]) -> FontDefinitions {
        let mut defs = FontDefinitions::default();
        for font in &FONTS {
            let mut data = FontData::from_static(font.bytes);
            if font.family == "doto" {
                // Doto's dots, round and of a middling weight, read best on a dark board
                data.tweak.coords = egui::epaint::text::VariationCoords::new([("ROND", 100.0), ("wght", 600.0)]);
            }
            defs.font_data.insert(font.family.to_string(), Arc::new(data));
        }
        for (family, bytes) in loaded {
            defs.font_data.insert((*family).to_string(), Arc::new(FontData::from_owned(bytes.clone())));
        }
        let body_list = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        let mono_list = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
        let known = |font: Font| font.family().filter(|f| defs.font_data.contains_key(*f)).map(str::to_string);
        let first = |font: Font, behind: &[String]| -> Vec<String> {
            let lead: Vec<String> = known(font).into_iter().collect();
            lead.iter().cloned().chain(behind.iter().filter(|name| !lead.contains(name)).cloned()).collect()
        };
        let body = first(self.fonts.body, &body_list);
        let mono = first(self.fonts.mono, &mono_list);
        let sign = first(self.fonts.sign, &body);
        // Each font by its own name too (the lookbook draws its sign pieces in Doto whatever the look)
        for family in FONTS.iter().map(|f| f.family).chain(loaded.iter().map(|(f, _)| *f)) {
            let own: Vec<String> = std::iter::once(family.to_string()).chain(body.iter().filter(|n| *n != family).cloned()).collect();
            defs.families.insert(FontFamily::Name(family.into()), own);
        }
        defs.families.insert(FontFamily::Proportional, body);
        defs.families.insert(FontFamily::Monospace, mono);
        defs.families.insert(FontFamily::Name(SIGN_FAMILY.into()), sign);
        defs
    }

    /// egui's visuals in this look, the page's part's colour as the accent (selection, a hovered edge).
    pub fn visuals(&self, accent: Color32) -> Visuals {
        let mut visuals = Visuals::dark();
        visuals.panel_fill = self.panel;
        visuals.window_fill = self.raised;
        visuals.extreme_bg_color = self.sunken;
        visuals.faint_bg_color = self.raised;
        visuals.override_text_color = Some(self.text);
        visuals.hyperlink_color = self.sky;
        visuals.selection.bg_fill = accent.gamma_multiply(0.35);
        visuals.selection.stroke = Stroke::new(1.0, accent);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
            widget.corner_radius = self.corners();
        }
        visuals.widgets.inactive.weak_bg_fill = self.raised;
        visuals.widgets.inactive.bg_fill = self.raised;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, accent.gamma_multiply(0.8));
        visuals
    }

    /// This look on an egui style: its visuals, text sizes and room.
    pub fn style(&self, style: &mut egui::Style, accent: Color32) {
        style.visuals = self.visuals(accent);
        let size = self.size;
        style.text_styles.insert(TextStyle::Body, self.body(size.body));
        style.text_styles.insert(TextStyle::Button, self.body(size.body));
        style.text_styles.insert(TextStyle::Small, self.body(size.small));
        style.text_styles.insert(TextStyle::Heading, self.body(size.page_title + 2.0));
        style.text_styles.insert(TextStyle::Monospace, self.mono(size.mono));
        style.spacing.item_spacing.x = self.space.item;
    }

    /// This look on the whole window: fonts, then the style with `accent`.
    pub fn apply(&self, ctx: &egui::Context, accent: Color32) {
        ctx.set_fonts(self.font_definitions(&[]));
        ctx.global_style_mut(|style| self.style(style, accent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_wears_the_pick_and_every_font_it_needs_ships_inside_it() {
        assert_eq!(current().name, "street signs");
        assert_eq!(current().face.look, FaceLook::Lamps);
        assert!(current().face.mood_colours);
        let defs = current().font_definitions(&[]);
        assert_eq!(defs.families[&FontFamily::Proportional][0], "atkinson");
        assert_eq!(defs.families[&FontFamily::Monospace][0], "cascadia");
        assert_eq!(defs.families[&FontFamily::Name(SIGN_FAMILY.into())][0], "doto");
        for font in &FONTS {
            assert!(font.bytes.len() > 10_000, "{} is in the program", font.name);
            assert!(font.licence.contains("Open Font License"), "{}", font.name);
        }
        // A look whose font isn't loaded falls back to egui's own
        let defs = CASE_FILE.font_definitions(&[]);
        assert_ne!(defs.families[&FontFamily::Proportional][0], "plex");
    }

    #[test]
    fn the_alert_sound_is_the_pick_a_wav_the_art_store_takes_and_the_boot_keeps_to_eleven_seconds() {
        let (kind, media) = service::art::sniff(ALERT_SOUND.bytes).expect("a sound the art store takes");
        assert_eq!((kind, media), (service::art::Kind::Sound, "audio/wav"));
        assert!(ALERT_SOUND.bytes.len() > 40_000 && ALERT_SOUND.bytes.len() < service::art::LARGEST);
        assert_eq!(ALERT_SOUND.name, "Two lamps");
        assert!(ALERT_SOUND.licence.starts_with("CC0"));
        // 32 kHz, 16-bit mono, as make.py writes it
        assert_eq!(u16::from_le_bytes([ALERT_SOUND.bytes[22], ALERT_SOUND.bytes[23]]), 1);
        assert_eq!(u32::from_le_bytes(ALERT_SOUND.bytes[24..28].try_into().unwrap()), 32_000);
        // The boot: the full one's scenes end where its check begins, and the quick one has no scenes
        let boot = current().boot;
        assert!((boot.full.check(service::clearance::Mode::Full) - 6.9).abs() < 1e-9);
        assert!(boot.quick.scenes(service::clearance::Mode::Quick).is_none());
        assert!(boot.awake >= boot.wake[0] + boot.wake[1] && boot.name_lights[0] >= boot.awake - 1e-9);
    }

    #[test]
    fn faces_wear_their_moods_colour_in_the_lamps_look() {
        let theme = current();
        assert_eq!(theme.face_colour(Face::Happy), theme.green);
        assert_eq!(theme.face_colour(Face::Neutral), theme.cyan);
        assert_eq!(theme.face_colour(Face::Confused), theme.yellow);
        assert_eq!(theme.face_colour(Face::Angry), theme.red);
        assert_eq!(theme.face_colour(Face::Off), theme.grey);
        assert_eq!(TODAY.face_colour(Face::Angry), TODAY.amber, "one colour where faces don't wear their mood's");
    }

    #[test]
    fn the_reactions_are_the_lookbooks_with_the_lores_own_words() {
        for reaction in REACTIONS {
            assert!(reaction.notice.is_empty() || lore::notice_text(reaction.notice).is_some(), "{reaction:?}");
        }
        assert_eq!(lore::notice_text(reaction(Happened::Mute).notice), Some("KEEP IT CLEAN!"));
        assert_eq!(lore::notice_text(reaction(Happened::Ban).notice), Some("CRIME DOESN'T PAY!"));
        assert_eq!(lore::notice_text(reaction(Happened::Call).notice), Some("BE A HERO! REPORT VIOLATORS!"));
        assert!(reaction(Happened::Call).alarm && reaction(Happened::Call).priority > reaction(Happened::Ban).priority);
        assert_eq!(reaction(Happened::Join).face, Face::Happy);
    }
}
