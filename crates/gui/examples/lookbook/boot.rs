//! The boot (L2, the handoff's task 11: the package's D34 and P41, `design/README.md`'s D38): the prototypes
//! picked from (2026-12-03: A in the window, C's lines for `huragok console`), drawn by egui with invented servers,
//! kept as the record; and the real boot as the window draws it (`gui::boot`, [`real`]).
//!
//! Three directions share one plan. Full plays Huragok's three parts as scenes, then the check; quick plays the check
//! alone; off opens the window at once. The very first start plays the full boot. The window is already there
//! underneath, its servers already watched by the service, so the boot only shows what's being checked: it never
//! holds anything back, and any key or a click skips it.
//!
//! - **A, lights on:** a sign board warms up lamp by lamp and tests its lamps; the Superintendent's face wakes on it
//!   and HURAGOK lights letter by letter; the scenes play under the board, the check rolls in under it a line at a
//!   time, and the board gives the verdict.
//! - **B, the mark:** quieter. Huragok's mark lights lamp by lamp, its name beside it; the scenes pass below, a card
//!   each; the checks tick past beside the mark as a row of lamps, the latest in words, and only what needs looking
//!   at is listed.
//! - **C, the terminal:** a boot log in Cascadia Mono under Huragok's own banner (the lore's), a line a check with
//!   its part's tag and a status in brackets: what `huragok console` (D35) would print, drawn in the window.
//!
//! The check (P41) is the same in all three: the service and its local connection, the database, each server's
//! process and console, the Discord bot, open warnings; past 12 servers, one tally line and the worst five. The
//! verdict is one of the Superintendent's own notices (the lore's words, never new ones): WELCOME! ACCESS GRANTED!,
//! DETOUR! PROCEED WITH CAUTION! or PLEASE REMAIN CALM!, and PARDON OUR DUST! while it checks.
//!
//! Behaviour from ONI RCON's spec (`design/oni-rcon/01` §1-§5: the three modes, lines revealed one at a time, the
//! tally past 12 servers, a verdict that never blocks, skipping), never its code; none of its words, scenes or art.
//! The scenes' art is Huragok's own, drawn in code from grids (no Halo images), each marked as the placeholder the
//! host's own picture replaces. The timings here are the prototypes'; the picked direction's move into
//! `gui::theme` (the one file for the look) when it's built.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, vec2};
use gui::art::{self, Grid, Paint, Style, mix};
use gui::theme::Theme;
use lore::{Face, Page, Part};

use crate::Shot;
use crate::mock::{self, Level, Srv};
use crate::theme::ThemeId;

/// The window the boot covers, in points: every moment is drawn at this size, scaled to its frame.
const W: f32 = 1180.0;
const H: f32 = 780.0;
/// The version on the board.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// An invented computer's name.
const MACHINE: &str = "NIGHTSHIFT-PC";

// ---- the three directions and their pace ----------------------------------------------------------------------------

/// A direction for the boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// A: lights on, the sign board warming up.
    Lamps,
    /// B: the mark, quietly.
    Mark,
    /// C: the terminal.
    Terminal,
}

impl Direction {
    const ALL: [Direction; 3] = [Direction::Lamps, Direction::Mark, Direction::Terminal];

    fn letter(self) -> &'static str {
        match self {
            Direction::Lamps => "A",
            Direction::Mark => "B",
            Direction::Terminal => "C",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Direction::Lamps => "Lights on",
            Direction::Mark => "The mark",
            Direction::Terminal => "The terminal",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Direction::Lamps => {
                "A sign board warms up lamp by lamp and tests its lamps; the Superintendent's face wakes on it and HURAGOK \
                 lights letter by letter. In the full boot Huragok's three parts take the board in turn, their art under \
                 it. Then the check rolls in under the board, a line at a time, and the board gives the verdict in the \
                 Superintendent's words."
            }
            Direction::Mark => {
                "Quieter: Huragok's mark lights lamp by lamp, its name beside it. In the full boot the three parts pass \
                 below, a card each. The checks tick past beside the mark as a row of lamps, the latest one in words; \
                 only what needs looking at is listed, and the verdict takes the words' place."
            }
            Direction::Terminal => {
                "A boot log in Cascadia Mono under Huragok's banner: a line a check, with its part's tag and a status in \
                 brackets; the scenes are printed into the log as they come, the face sits at the top right in blocks. \
                 What `huragok console` (D35) would print, drawn in the window."
            }
        }
    }

    /// How long each step takes in this direction.
    fn pace(self, mode: Mode) -> Pace {
        let base = Pace { intro: 0.0, scene: 0.0, every: 0.15, beat: 0.15, wait: 3.0, hold: 0.9, fade: 0.3 };
        match (self, mode) {
            (Direction::Lamps, Mode::Full) => Pace { intro: 2.4, scene: 1.5, every: 0.18, beat: 0.18, hold: 1.2, fade: 0.4, ..base },
            (Direction::Lamps, Mode::Quick) => Pace { intro: 0.25, ..base },
            (Direction::Mark, Mode::Full) => Pace { intro: 1.4, scene: 1.1, hold: 1.0, fade: 0.35, ..base },
            (Direction::Mark, Mode::Quick) => Pace { intro: 0.2, hold: 0.8, ..base },
            (Direction::Terminal, Mode::Full) => Pace { intro: 0.6, scene: 1.0, every: 0.1, beat: 0.1, fade: 0.25, ..base },
            (Direction::Terminal, Mode::Quick) => Pace { intro: 0.1, every: 0.1, beat: 0.1, hold: 0.8, fade: 0.25, ..base },
        }
    }
}

/// Full (the scenes, then the check) or quick (the check alone). Off draws nothing: the window at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Full,
    Quick,
}

impl Mode {
    fn word(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Quick => "quick",
        }
    }
}

/// What the check finds, invented.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scenario {
    /// Everything answers.
    AllClear,
    /// A server crashed, one's console isn't answering, warnings open.
    Trouble,
    /// 24 servers: one tally line and the worst five.
    Tally,
    /// The service doesn't answer.
    NoService,
}

impl Scenario {
    fn word(self) -> &'static str {
        match self {
            Scenario::AllClear => "all clear, 5 servers",
            Scenario::Trouble => "trouble, 5 servers",
            Scenario::Tally => "24 servers",
            Scenario::NoService => "the service not answering",
        }
    }
}

/// How long each step takes, in seconds.
#[derive(Clone, Copy, Debug)]
struct Pace {
    /// The opening (the board warming up, the mark lighting, the banner typed).
    intro: f64,
    /// Each of the three scenes (the full boot only).
    scene: f64,
    /// A check's line after the one before.
    every: f64,
    /// Once every line is out and answered, this long before the verdict.
    beat: f64,
    /// The longest the verdict waits for a line still asking, after the last line is out.
    wait: f64,
    /// The verdict shows this long…
    hold: f64,
    /// …then the boot fades into the window over this.
    fade: f64,
}

// ---- the check ------------------------------------------------------------------------------------------------------

/// How a check came out, in the VISR's colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum St {
    /// As it should be.
    Fine,
    /// Starting: on its way, nothing wrong.
    Starting,
    /// A countdown or a planned restart: nothing wrong.
    Countdown,
    /// Stopped, not set up or not asked: nothing to say.
    Off,
    /// Something to look at.
    Look,
    /// Broken.
    Bad,
}

impl St {
    fn colour(self, theme: &Theme) -> Color32 {
        match self {
            St::Fine => theme.green,
            St::Starting => theme.cyan,
            St::Countdown => theme.magenta,
            St::Off => theme.grey,
            St::Look => theme.yellow,
            St::Bad => theme.red,
        }
    }

    fn trouble(self) -> bool {
        matches!(self, St::Look | St::Bad)
    }
}

/// One line of the check.
#[derive(Clone, Debug)]
struct Check {
    /// Whose it is (the terminal's tag).
    part: Part,
    /// What's checked: `Database`, `Big Team`.
    label: String,
    /// A server's number key.
    key: Option<usize>,
    /// While it's still asking: `checking`.
    asking: &'static str,
    /// When its answer comes, seconds after the window opened: it's asked then, not when its line shows.
    settles: f64,
    /// What it found.
    value: String,
    st: St,
    /// Past 12 servers, the servers this line counts: when each answers, how it is.
    tally: Vec<(f64, St)>,
    /// The service, its connection, the database: if one fails, nothing else can be known.
    core: bool,
}

impl Check {
    fn new(part: Part, label: &str, asking: &'static str, settles: f64, value: &str, st: St) -> Check {
        Check { part, label: label.into(), key: None, asking, settles, value: value.into(), st, tally: Vec::new(), core: false }
    }

    fn core(self) -> Check {
        Check { core: true, ..self }
    }

    /// A server's line: its number key (1-9 only), its console asked.
    fn server(number: usize, name: &str, settles: f64, value: &str, st: St) -> Check {
        Check { key: (number <= 9).then_some(number), ..Check::new(Part::Superintendent, name, "asking its console", settles, value, st) }
    }

    /// When its last answer comes.
    fn settled_by(&self) -> f64 {
        self.tally.iter().map(|(at, _)| *at).fold(self.settles, f64::max)
    }

    /// What it says at `t`: its words, and how it came out (`None` while it's still asking).
    fn at(&self, t: f64) -> (String, Option<St>) {
        if !self.tally.is_empty() {
            let answered: Vec<St> = self.tally.iter().filter(|(at, _)| *at <= t).map(|(_, st)| *st).collect();
            if answered.len() < self.tally.len() {
                return (format!("{} of {} answered", answered.len(), self.tally.len()), None);
            }
            let fine = answered.iter().filter(|st| matches!(st, St::Fine | St::Starting | St::Countdown)).count();
            let stopped = answered.iter().filter(|st| **st == St::Off).count();
            let trouble = answered.iter().filter(|st| st.trouble()).count();
            let st = if trouble > 0 { St::Look } else { St::Fine };
            return (format!("{fine} fine, {stopped} stopped, {trouble} to look at"), Some(st));
        }
        if t >= self.settles { (self.value.clone(), Some(self.st)) } else { (self.asking.to_string(), None) }
    }

    /// Its label with its number key: `[1] Big Team`.
    fn named(&self) -> String {
        match self.key {
            Some(key) => format!("[{key}] {}", self.label),
            None => self.label.clone(),
        }
    }
}

/// The service, its connection and the database, answering.
fn core_checks() -> Vec<Check> {
    vec![
        Check::new(Part::Huragok, "Huragok service", "asking", 0.02, &format!("running {VERSION}, up 3 days"), St::Fine).core(),
        Check::new(Part::Huragok, "Local connection", "opening", 0.03, "open, answered in 3 ms", St::Fine).core(),
        Check::new(Part::Huragok, "Database", "checking", 0.8, "sound: schema 5, quick check ok", St::Fine).core(),
    ]
}

fn bot(settles: f64) -> Check {
    Check::new(Part::Huragok, "Discord bot", "connecting", settles, "online in Nightshift", St::Fine)
}

fn warnings(value: &str, st: St) -> Check {
    Check::new(Part::Superintendent, "Open warnings", "reading", 0.4, value, st)
}

/// Each scenario's lines, its servers (for the window underneath) and the verdict's plain words.
fn scenario(scenario: Scenario) -> (Vec<Check>, Vec<Srv>, &'static str) {
    let fine = "running, its console answers";
    match scenario {
        Scenario::AllClear => {
            let mut checks = core_checks();
            checks.extend([
                Check::server(1, "Big Team", 0.10, fine, St::Fine),
                Check::server(2, "Snipers", 0.12, fine, St::Fine),
                Check::server(3, "Forge", 0.14, "restart in 4 min (daily), console answers", St::Countdown),
                Check::server(4, "Firefight", 0.16, "starting: allowing it 5 min to answer", St::Starting),
                Check::server(5, "Swat", 0.9, fine, St::Fine),
                bot(1.1),
                warnings("none", St::Fine),
            ]);
            (checks, mock::fleet(false), "All clear: 5 servers, the database and the bot. The window opens.")
        }
        Scenario::Trouble => {
            let mut checks = core_checks();
            checks.extend([
                Check::server(1, "Big Team", 0.10, fine, St::Fine),
                Check::server(2, "Snipers", 0.12, fine, St::Fine),
                Check::server(3, "Forge", 0.14, "restart in 4 min (daily), console answers", St::Countdown),
                Check::server(4, "Firefight", 0.16, "crashed: trying again in 5 s", St::Bad),
                Check::server(5, "Swat", 2.2, "its console isn't answering: nothing on its port", St::Look),
                bot(1.1),
                warnings("2 on Snipers", St::Look),
            ]);
            let mut fleet = mock::fleet(false);
            fleet[1].look_at = 2;
            fleet[3] = Srv::new("Firefight", "backoff", "CRASHED - retry in 5 s", 0, 8, "");
            fleet[3].flags = 1;
            (checks, fleet, "3 things to look at, each on its server's row. The window opens now.")
        }
        Scenario::Tally => {
            let mut fleet = mock::big_fleet();
            for name in ["Classic", "Throwback", "Late Night", "Duos"] {
                fleet.push(Srv::new(name, "running", "RUNNING", 4, 16, "playing Slayer on Guardian"));
            }
            fleet[22] = Srv::new("Late Night", "backoff", "CRASHED - retry in 5 s", 0, 16, "");
            // How each answers: (its number, when, how, what its line says if it's listed)
            let quiet = "its console isn't answering";
            let mut states: Vec<(f64, St)> = Vec::new();
            for (i, srv) in fleet.iter().enumerate() {
                let st = match (i, srv.phase) {
                    (5 | 8 | 13 | 23, _) => St::Look,
                    (_, "backoff" | "faulted") => St::Bad,
                    (_, "idle") => St::Off,
                    (_, "booting") => St::Starting,
                    (_, "countdown") => St::Countdown,
                    _ => St::Fine,
                };
                states.push((0.05 + i as f64 * 0.045, st));
            }
            let at = |i: usize| states[i].0;
            let mut checks = core_checks();
            checks.push(Check { tally: states.clone(), ..Check::new(Part::Superintendent, "Servers 1-24", "asking", 0.0, "", St::Fine) });
            checks.extend([
                Check::server(18, "Testing", at(17), "FAULTED: start it once it's put right", St::Bad),
                Check::server(15, "Lone Wolves", at(14), "crashed: trying again in 5 s", St::Bad),
                Check::server(23, "Late Night", at(22), "crashed: trying again in 5 s", St::Bad),
                Check::server(6, "Rumble Pit", at(5), quiet, St::Look),
                Check::server(9, "Grifball", at(8), quiet, St::Look),
                Check::new(Part::Superintendent, "2 more", "asking", at(23), "Squad Battle, Duos: on the Servers page", St::Look),
                Check::new(Part::Huragok, "Discord bot", "asking", 0.05, "off: not set up", St::Off),
                warnings("none", St::Fine),
            ]);
            (checks, fleet, "7 servers to look at: the Servers page lists them, the worst first. The window opens now.")
        }
        Scenario::NoService => {
            let gone = 3.2;
            let checks = vec![
                Check::new(Part::Huragok, "Huragok service", "starting it", gone, "not answering yet: the window keeps trying", St::Bad).core(),
                Check::new(Part::Huragok, "Local connection", "opening", gone, "closed", St::Bad).core(),
                Check::new(Part::Huragok, "Database", "waiting for the service", gone, "not asked: the service keeps it", St::Off).core(),
                Check::new(Part::Superintendent, "Servers", "waiting for the service", gone, "not known until the service answers", St::Off),
                Check::new(Part::Huragok, "Discord bot", "waiting for the service", gone, "not known", St::Off),
                Check::new(Part::Superintendent, "Open warnings", "waiting for the service", gone, "not known", St::Off),
            ];
            (checks, mock::fleet(false), "The service isn't answering. The window opens anyway and keeps trying; the Huragok page says why.")
        }
    }
}

// ---- the plan: when everything happens ------------------------------------------------------------------------------

/// One boot, worked out: what's checked and when each step comes.
pub struct Plan {
    direction: Direction,
    mode: Mode,
    scenario: Scenario,
    pace: Pace,
    checks: Vec<Check>,
    fleet: Vec<Srv>,
    words: &'static str,
    /// The three scenes' starts and the end of the last (full only).
    scenes: Option<[f64; 4]>,
    /// The check begins.
    check: f64,
    /// The verdict comes.
    verdict: f64,
    /// The fade into the window begins.
    fade: f64,
    /// The window is all there.
    end: f64,
}

pub fn plan(direction: Direction, mode: Mode, which: Scenario) -> Plan {
    let pace = direction.pace(mode);
    let (checks, fleet, words) = scenario(which);
    let scenes = (mode == Mode::Full).then(|| {
        let s = pace.intro;
        [s, s + pace.scene, s + 2.0 * pace.scene, s + 3.0 * pace.scene]
    });
    let check = scenes.map_or(pace.intro, |s| s[3]);
    let out = check + checks.len() as f64 * pace.every;
    let answered = checks.iter().map(Check::settled_by).fold(0.0, f64::max);
    // Every line out and answered, and a beat; a line still asking holds the verdict back at most `wait`
    let verdict = (out + pace.beat).max((answered + 0.1).min(out + pace.wait));
    let fade = verdict + pace.hold;
    Plan { direction, mode, scenario: which, pace, checks, fleet, words, scenes, check, verdict, fade, end: fade + pace.fade }
}

impl Plan {
    /// When line `i` shows.
    fn shown(&self, i: usize) -> f64 {
        self.check + i as f64 * self.pace.every
    }

    /// The scene showing at `t`: its number, how far into it, how long it lasts.
    fn scene(&self, t: f64) -> Option<(usize, f64, f64)> {
        let starts = self.scenes?;
        (0..3).find(|i| t >= starts[*i] && t < starts[i + 1]).map(|i| (i, t - starts[i], starts[i + 1] - starts[i]))
    }

    /// How it ends: the level, the face, the notice's key. Red if the service, its connection or the database fails
    /// (nothing else can be known); yellow if anything is to look at or still asking; else green.
    fn outcome(&self) -> (Level, Face, &'static str) {
        let mut level = Level::Clear;
        for check in &self.checks {
            match check.at(self.verdict).1 {
                Some(St::Bad) if check.core => return (Level::Alert, Face::Off, "calm"),
                Some(st) if st.trouble() => level = Level::LookHere,
                None => level = Level::LookHere,
                _ => {}
            }
        }
        match level {
            Level::Clear => (Level::Clear, Face::Happy, "welcome"),
            _ => (Level::LookHere, Face::Confused, "detour"),
        }
    }

    /// What's being checked, in a sentence.
    fn checking(&self) -> String {
        let servers = match self.scenario {
            Scenario::Tally => "24 servers".to_string(),
            _ => "5 servers".to_string(),
        };
        format!("Checking the service, its connection, the database, {servers}, the bot and open warnings.")
    }
}

// ---- drawing: a frame's place and a pen ---------------------------------------------------------------------------

/// Where a moment is drawn: its top left, its scale (the window's 1180 by 780 points to the frame), its clip.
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

    /// A layer over `ui` that draws only inside (x, y, w, h).
    fn clipped(&self, ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) -> Ui {
        let clip = self.r(x, y, w, h).intersect(self.clip);
        let mut layer = ui.new_child(UiBuilder::new().max_rect(clip));
        layer.set_clip_rect(clip);
        layer
    }

    fn pen<'u>(&self, ui: &'u Ui) -> Pen<'u, 'a> {
        Pen { ui, at: *self }
    }
}

/// Draws in the window's points, scaled to the frame.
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

    fn fill(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, colour: Color32) {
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

    /// Text at (x, y); returns its width in the window's points.
    fn text(&self, x: f32, y: f32, align: Align2, text: &str, font: FontId, colour: Color32) -> f32 {
        self.painter().text(self.at.p(x, y), align, text, font, colour).width() / self.s()
    }

    /// How wide `text` is, in the window's points.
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

    /// Words wrapped `width` points wide; returns their height.
    fn wrapped(&self, x: f32, y: f32, width: f32, text: &str, font: FontId, colour: Color32) -> f32 {
        let galley = self.painter().layout(text.to_string(), font, colour, width * self.s());
        let height = galley.size().y / self.s();
        self.painter().galley(self.at.p(x, y), galley, colour);
        height
    }

    /// Coloured runs on one line, from (x, y).
    fn runs(&self, x: f32, y: f32, runs: &[(String, Color32)], font: &FontId) {
        let mut job = LayoutJob::default();
        for (text, colour) in runs {
            job.append(text, 0.0, TextFormat::simple(font.clone(), *colour));
        }
        let galley = self.painter().layout_job(job);
        self.painter().galley(self.at.p(x, y), galley, Color32::WHITE);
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

    /// A picture from a grid, its `paint.px` in the window's points a cell.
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

    /// Where the host's own picture goes: a magenta edge and its label, unmistakably a placeholder over Huragok's
    /// own stand-in.
    fn placeholder(&self, x: f32, y: f32, w: f32, h: f32, slot: &str) {
        let theme = self.theme();
        self.edge((x, y, w, h), 0.0, 1.5, theme.magenta.gamma_multiply(0.85));
        let font = self.body(11.0);
        let fits = |label: &String| self.width(label, font.clone()) + 14.0 <= w;
        let label = [format!("PLACEHOLDER: the host's art here ({slot})"), format!("PLACEHOLDER ({slot})"), "PLACEHOLDER".to_string()]
            .into_iter()
            .find(fits)
            .unwrap_or_else(|| "ART".to_string());
        let width = self.width(&label, font.clone());
        self.fill(x + 1.5, y + 1.5, width + 12.0, 18.0, 0.0, theme.bg);
        self.text(x + 7.5, y + 3.5, Align2::LEFT_TOP, &label, font, theme.magenta);
    }

    /// A key cap; returns its width.
    fn key(&self, x: f32, y: f32, text: &str, alpha: f32) -> f32 {
        let theme = self.theme();
        let font = self.mono(12.0);
        let width = self.width(text, font.clone()) + 10.0;
        self.fill(x, y, width, 19.0, 3.0, theme.raised.gamma_multiply(alpha));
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

/// `grid` with only some of its lit lamps on: those whose turn (a fixed number per cell, earlier rows sooner) is
/// below `amount` (0 to 1).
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

fn subtitle() -> String {
    format!("{VERSION} · for Project Reclaimer's dedicated servers · on {MACHINE}")
}

// ---- the scenes: Huragok's three parts ----------------------------------------------------------------------------

/// The three parts, in the order the full boot shows them, and the slot the host's own picture would go in
/// (PROPOSED: three new slots in the art table, P43).
const SCENES: [(Part, &str); 3] = [(Part::Huragok, "boot.huragok"), (Part::Superintendent, "boot.superintendent"), (Part::Vergil, "boot.vergil")];

/// Invented player IDs for Vergil's scene.
const PLAYERS: [&str; 3] = [
    mock::BRAVO_ID,
    "1c5e08b2c2d84e5b9a7710fe3c6b2d18e4a95f0c7b1d3e62a8f4c0d97e15b3a6",
    "77e0b5c1a3f94d2e8b6c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f1a",
];

/// Huragok's stand-in: three rings of lamps joined by lines that light from the left, a break mended. Huragok's own,
/// abstract; the host's picture goes over it. Tones 1 the line, 2 a glint.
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

/// A scene's art inside (x, y, w, h), `progress` (0 to 1) into it, as lamps or blocks.
fn scene_art(pen: &Pen, part: Part, (x, y, w, h): (f32, f32, f32, f32), progress: f64, style: Style) {
    let theme = pen.theme();
    let glow = if style == Style::Lamps { 1.0 } else { 0.0 };
    match part {
        Part::Huragok => {
            let px = (w / 41.0).min(h / 13.0) * 0.8;
            let grid = mend(step(progress / 0.6, 24));
            pen.art(&grid, x + (w - 41.0 * px) / 2.0, y + (h - 13.0 * px) / 2.0, Paint::of(style, px, glow, theme.violet, theme.sky, theme.sunken));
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
                let paint = Paint { style, glow, ..gui::face::paint(theme, face, px, 0.0) };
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
                let mut paint = Paint { style, glow: glow * 0.8, unlit, ..art::glyph_paint(theme.sky, theme.sunken, px) };
                paint.tones[3] = theme.sky;
                pen.art(&grid, left + i as f32 * (side + gap), y + (h - side) / 2.0, paint);
            }
        }
    }
}

// ---- the window underneath ------------------------------------------------------------------------------------------

/// The window as the boot leaves it, drawn small and plain: its mood line, tabs, rows and log panel. It's there
/// all along under the boot, its servers already watched.
fn window(pen: &Pen, plan: &Plan) {
    let theme = pen.theme();
    let answering = plan.scenario != Scenario::NoService;
    pen.fill(0.0, 0.0, W, H, 0.0, theme.bg);
    // The mood line, a sign board
    let rows: Vec<lore::ServerRow> = plan.fleet.iter().map(Srv::lore_row).collect();
    let mood = lore::mood(&rows, answering);
    let radius = theme.radius as f32;
    pen.fill(8.0, 6.0, 1164.0, 80.0, radius, theme.sunken);
    pen.edge((8.0, 6.0, 1164.0, 80.0), radius, 1.0, theme.line);
    pen.art(&art::face(mood.face, false), 20.0, 18.0, gui::face::paint(theme, mood.face, 2.5, 0.0));
    pen.spaced(112.0, 12.0, "SUPERINTENDENT", pen.body(11.0), theme.amber, 1.5);
    if !mood.notice.is_empty() {
        pen.text(112.0, 26.0, Align2::LEFT_TOP, mood.notice, pen.sign(24.0), theme.amber);
    }
    pen.text(112.0, 58.0, Align2::LEFT_TOP, &mood.summary, pen.body(15.0), theme.text);
    // The tabs, and the alert level's lamp at their end
    let mut x = 12.0;
    for page in Page::ALL {
        let part = page.part();
        let tag = part.persona().tag;
        let title = gui::page_title(page);
        let width = pen.width(tag, pen.mono(13.5)) + 6.0 + pen.width(title, pen.body(13.5)) + 16.0;
        if page == Page::Servers {
            pen.fill(x, 94.0, width, 24.0, radius, theme.raised);
        }
        let tag_w = pen.text(x + 8.0, 106.0, Align2::LEFT_CENTER, tag, pen.mono(13.5), theme.part(part));
        pen.text(x + 14.0 + tag_w, 106.0, Align2::LEFT_CENTER, title, pen.body(13.5), theme.text);
        x += width + 8.0;
    }
    let (level, _, _) = plan.outcome();
    let colour = level.colour(theme);
    let word_w = pen.width(level.word(), pen.body(12.0));
    let pill = word_w + 30.0;
    let solid = level == Level::Alert;
    pen.fill(1168.0 - pill, 96.0, pill, 20.0, 10.0, if solid { colour } else { mix(theme.bg, colour, 0.12) });
    let ink = if solid { theme.sunken } else { colour };
    pen.dot(1168.0 - pill + 12.0, 106.0, 4.0, ink);
    pen.text(1168.0 - pill + 21.0, 106.0, Align2::LEFT_CENTER, level.word(), pen.body(12.0), ink);
    // The page
    let amber = theme.part(Part::Superintendent);
    let tag_w = pen.text(16.0, 132.0, Align2::LEFT_TOP, "SUPT", pen.mono(18.0), amber);
    let title_w = pen.text(24.0 + tag_w, 132.0, Align2::LEFT_TOP, "Servers", pen.body(18.0), theme.text);
    pen.text(32.0 + tag_w + title_w, 136.0, Align2::LEFT_TOP, "· Superintendent", pen.body(14.0), amber);
    if !answering {
        pen.wrapped(16.0, 176.0, 900.0, "Nothing to show until the service answers: the window keeps trying, and the Huragok page says why.", pen.body(15.0), theme.dim);
    } else if plan.fleet.len() > 12 {
        for (i, srv) in plan.fleet.iter().enumerate() {
            let y = 168.0 + i as f32 * 17.0;
            if i % 2 == 1 {
                pen.fill(8.0, y, 1164.0, 17.0, 0.0, theme.raised);
            }
            pen.dot(22.0, y + 8.5, 3.5, theme.phase(srv.phase));
            pen.text(36.0, y + 8.5, Align2::LEFT_CENTER, &srv.name, pen.body(12.5), theme.text);
            pen.text(220.0, y + 8.5, Align2::LEFT_CENTER, srv.status, pen.body(12.5), theme.phase(srv.phase));
            pen.text(470.0, y + 8.5, Align2::LEFT_CENTER, srv.game, pen.body(12.5), theme.dim);
        }
    } else {
        for (i, srv) in plan.fleet.iter().enumerate() {
            let y = 170.0 + i as f32 * 48.0;
            pen.art(&art::face(srv.face(), false), 14.0, y + 4.0, gui::face::paint(theme, srv.face(), 1.5, 0.0));
            let name_w = pen.text(72.0, y + 4.0, Align2::LEFT_TOP, &srv.name, pen.body(15.0), theme.text);
            pen.text(84.0 + name_w, y + 6.0, Align2::LEFT_TOP, srv.status, pen.body(13.5), theme.phase(srv.phase));
            let game = if srv.game.is_empty() { "not playing" } else { srv.game };
            pen.text(72.0, y + 25.0, Align2::LEFT_TOP, game, pen.body(13.5), theme.dim);
            if srv.look_at > 0 {
                pen.text(380.0, y + 25.0, Align2::LEFT_TOP, &format!("! {} to look at", srv.look_at), pen.body(13.5), theme.yellow);
            }
            let players = format!("{}/{}", srv.players, srv.max);
            pen.text(1164.0, y + 6.0, Align2::RIGHT_TOP, &players, pen.mono(13.5), if srv.players > 0 { theme.cyan } else { theme.dim });
            pen.fill(8.0, y + 46.0, 1164.0, 1.0, 0.0, theme.line);
        }
    }
    // The log panel
    pen.fill(0.0, 592.0, W, H - 592.0, 0.0, theme.panel);
    pen.fill(0.0, 592.0, W, 1.0, 0.0, theme.line);
    for (i, (time, tag, server, text, colour)) in mock::LOG.iter().take(7).enumerate() {
        let part = Part::from_tag(tag).unwrap_or(Part::Huragok);
        let colour = if *colour == lore::Colour::Gray { theme.text } else { theme.visr(*colour) };
        let server = if server.is_empty() { String::new() } else { format!("[{server}] ") };
        let runs = [(format!("{time} "), theme.dim), (format!("{tag} "), theme.part(part)), (server, theme.dim), (text.to_string(), colour)];
        pen.runs(14.0, 604.0 + i as f32 * 21.0, &runs, &pen.mono(12.5));
    }
}

// ---- A: lights on -------------------------------------------------------------------------------------------------

/// The board, and the face on it at 6 points a lamp.
const BOARD: (f32, f32, f32, f32) = (190.0, 56.0, 800.0, 240.0);
const FACE_AT: (f32, f32, f32) = (226.0, 110.0, 6.0);

fn lights_on(ui: &mut Ui, at: At, plan: &Plan, t: f64) {
    let theme = at.theme;
    let full = plan.mode == Mode::Full;
    let power = if full { ease(t / 0.5) } else { ease(t / plan.pace.intro) };
    {
        let pen = at.pen(ui);
        pen.fill(0.0, 0.0, W, H, 0.0, theme.bg);
        let (x, y, w, h) = BOARD;
        pen.fill(x, y, w, h, theme.radius as f32, mix(theme.bg, theme.sunken, power));
        pen.edge((x, y, w, h), theme.radius as f32, 1.0, mix(theme.bg, theme.line, power));
        // How skipping is offered, and a fuse for the time left
        pen.keys_line(W / 2.0, 716.0, &[(true, "any key"), (false, "skips  ·"), (true, "1-9"), (true, "G"), (true, "Ctrl+K"), (true, "?"), (false, "skip and do what they do in the window")]);
        let left = (1.0 - t / plan.end).clamp(0.0, 1.0) as f32;
        pen.fill(0.0, 776.0, W * left, 2.0, 0.0, theme.amber.gamma_multiply(0.45));
    }
    let board = at.layer(ui, power);
    {
        let pen = at.pen(&board);
        face_a(&pen, plan, t);
        board_words(&pen, plan, t);
    }
    if let Some((i, into, length)) = plan.scene(t) {
        let opacity = ease((into / 0.25).min((length - into) / 0.25));
        let layer = at.layer(ui, opacity);
        let pen = at.pen(&layer);
        let (part, slot) = SCENES[i];
        let (x, y, w, h) = (290.0, 322.0, 600.0, 330.0);
        pen.fill(x, y, w, h, theme.radius as f32, theme.sunken);
        scene_art(&pen, part, (x + 20.0, y + 40.0, w - 40.0, h - 60.0), into / length, Style::Lamps);
        pen.placeholder(x, y, w, h, slot);
    }
    if t >= plan.check {
        let pen = at.pen(ui);
        list_a(&pen, plan, t);
    }
}

/// The face on the board: lamps come on, are tested, then light as the face, which wakes.
fn face_a(pen: &Pen, plan: &Plan, t: f64) {
    let theme = pen.theme();
    let (x, y, px) = FACE_AT;
    let full = plan.mode == Mode::Full;
    let amber = Paint::of(Style::Lamps, px, 1.0, theme.amber, theme.sky, theme.sunken);
    if full && t < 0.5 {
        // The lamps come on, in reading order
        let on = ((t / 0.5) * 704.0) as usize;
        for i in 0..on.min(704) {
            let (cx, cy) = ((i % 32) as f32, (i / 32) as f32);
            pen.dot(x + (cx + 0.5) * px, y + (cy + 0.5) * px, px * 0.36, mix(theme.sunken, theme.amber, 0.22));
        }
        return;
    }
    if full && t < 1.0 {
        // The lamp test: every lamp lit, twice
        let on = (0.5..0.65).contains(&t) || (0.75..0.9).contains(&t);
        let mut grid = Grid::new(32, 22);
        if on {
            for cy in 0..22 {
                for cx in 0..32 {
                    grid.set(cx, cy, 1);
                }
            }
        }
        pen.art(&grid, x, y, amber);
        return;
    }
    let face = if t >= plan.verdict {
        plan.outcome().1
    } else if full && t < 1.6 {
        Face::Sleeping
    } else {
        Face::Neutral
    };
    let blink = t > 2.6 && t < plan.verdict && (t - 2.6) % 3.1 < 0.18;
    let mut grid = art::face(face, blink);
    if full && t < 1.6 {
        grid = reveal(&grid, step((t - 1.0) / 0.55, 16));
    }
    pen.art(&grid, x, y, gui::face::paint(theme, face, px, 0.0));
}

/// The board's words: HURAGOK, then what's showing (a scene's part, PARDON OUR DUST! while checking, the verdict).
fn board_words(pen: &Pen, plan: &Plan, t: f64) {
    let theme = pen.theme();
    let full = plan.mode == Mode::Full;
    let name = if full { ((t - 1.6) / 0.6).clamp(0.0, 1.0) as f32 } else { 1.0 };
    pen.lit(466.0, 66.0, "HURAGOK", 66.0, theme.violet, name);
    if name >= 1.0 {
        pen.text(470.0, 142.0, Align2::LEFT_TOP, &subtitle(), pen.body(14.0), theme.dim);
    }
    if let Some((i, _, _)) = plan.scene(t) {
        let part = SCENES[i].0;
        pen.text(468.0, 172.0, Align2::LEFT_TOP, &part.persona().name.to_uppercase(), pen.sign(26.0), theme.part(part));
        pen.wrapped(470.0, 210.0, 500.0, part.persona().does, pen.body(15.0), theme.text);
    } else if t >= plan.verdict {
        let (level, _, notice) = plan.outcome();
        pen.text(468.0, 172.0, Align2::LEFT_TOP, lore::notice_text(notice).unwrap_or_default(), pen.sign(26.0), level.colour(theme));
        pen.wrapped(470.0, 210.0, 500.0, plan.words, pen.body(15.0), theme.text);
    } else if t >= plan.check {
        pen.text(468.0, 172.0, Align2::LEFT_TOP, lore::notice_text("dust").unwrap_or_default(), pen.sign(26.0), theme.amber);
        pen.wrapped(470.0, 210.0, 500.0, &plan.checking(), pen.body(15.0), theme.dim);
    }
}

/// The check under the board, a line at a time: a lamp, what's checked, a leader, what it found.
fn list_a(pen: &Pen, plan: &Plan, t: f64) {
    let theme = pen.theme();
    for (i, check) in plan.checks.iter().enumerate() {
        let shown = plan.shown(i);
        if t < shown {
            break;
        }
        let alpha = ((t - shown) / 0.12).clamp(0.0, 1.0) as f32;
        let y = 320.0 + i as f32 * 27.0;
        let mid = y + 12.0;
        let (value, st) = check.at(t);
        let colour = st.map_or(theme.cyan, |st| st.colour(theme)).gamma_multiply(alpha);
        match st {
            Some(_) => pen.lamp(214.0, mid, 4.5, colour),
            None => pen.asking(214.0, mid, 9.0, theme.cyan, t),
        }
        let mut x = 230.0;
        if let Some(key) = check.key {
            x += pen.key(x, y + 2.5, &key.to_string(), alpha) + 8.0;
        }
        x += pen.spaced(x, y + 4.0, &check.label.to_uppercase(), pen.body(13.5), theme.text.gamma_multiply(alpha), 1.2);
        let value_w = pen.text(976.0, y + 3.5, Align2::RIGHT_TOP, &value, pen.mono(14.0), if st.is_some() { colour } else { theme.dim.gamma_multiply(alpha) });
        pen.leader(x + 12.0, 976.0 - value_w - 10.0, mid + 1.0, theme.line.gamma_multiply(alpha));
    }
}

// ---- B: the mark --------------------------------------------------------------------------------------------------

fn the_mark(ui: &mut Ui, at: At, plan: &Plan, t: f64) {
    let theme = at.theme;
    let full = plan.mode == Mode::Full;
    {
        let pen = at.pen(ui);
        pen.fill(0.0, 0.0, W, H, 0.0, theme.bg);
        let hint = "Click or press any key to skip  ·  1-9, G, Ctrl+K and ? skip and do what they do in the window";
        pen.text(W / 2.0, 742.0, Align2::CENTER_CENTER, hint, pen.body(13.0), theme.dim);
    }
    // The mark: the face [^_^] in green lamps on its board, lighting lamp by lamp
    let mark = at.layer(ui, if full { 1.0 } else { ease(t / plan.pace.intro) });
    {
        let pen = at.pen(&mark);
        pen.fill(232.0, 168.0, 224.0, 224.0, 30.0, theme.sunken);
        pen.edge((232.0, 168.0, 224.0, 224.0), 30.0, 1.0, theme.line);
        let mut grid = art::face(Face::Happy, false);
        if full && t < 1.0 {
            grid = reveal(&grid, step(t / 0.95, 16));
        }
        pen.art(&grid, 248.0, 214.0, gui::face::paint(theme, Face::Happy, 6.0, 0.0));
    }
    let named = at.layer(ui, if full { ease((t - 1.0) / 0.4) } else { ease(t / plan.pace.intro) });
    {
        let pen = at.pen(&named);
        pen.text(494.0, 164.0, Align2::LEFT_TOP, "HURAGOK", pen.sign(64.0), theme.violet);
        pen.text(497.0, 240.0, Align2::LEFT_TOP, &subtitle(), pen.body(15.0), theme.dim);
    }
    if let Some((i, into, length)) = plan.scene(t) {
        let opacity = ease((into / 0.2).min((length - into) / 0.2));
        let layer = at.layer(ui, opacity);
        let pen = at.pen(&layer);
        let (part, slot) = SCENES[i];
        let (x, y, w, h) = (232.0, 440.0, 360.0, 240.0);
        pen.fill(x, y, w, h, theme.radius as f32, theme.sunken);
        scene_art(&pen, part, (x + 16.0, y + 34.0, w - 32.0, h - 50.0), into / length, Style::Lamps);
        pen.placeholder(x, y, w, h, slot);
        let persona = part.persona();
        pen.text(624.0, 452.0, Align2::LEFT_TOP, &persona.name.to_uppercase(), pen.sign(40.0), theme.part(part));
        pen.text(626.0, 508.0, Align2::LEFT_TOP, persona.tag, pen.mono(14.0), theme.part(part));
        pen.wrapped(626.0, 534.0, 480.0, persona.does, pen.body(17.0), theme.text);
        pen.text(626.0, 664.0, Align2::LEFT_TOP, &format!("{} of 3", i + 1), pen.body(13.0), theme.dim);
    }
    if t >= plan.check {
        let pen = at.pen(ui);
        ticks_b(&pen, plan, t);
    }
}

/// The checks beside the mark: the latest in words (then the verdict), a lamp a check, what's to look at.
fn ticks_b(pen: &Pen, plan: &Plan, t: f64) {
    let theme = pen.theme();
    let latest = (((t - plan.check) / plan.pace.every).floor().max(0.0) as usize).min(plan.checks.len() - 1);
    let waiting = (0..=latest).find(|i| plan.checks[*i].at(t).1.is_none());
    let mut below = 372.0;
    if t < plan.verdict {
        let check = &plan.checks[waiting.unwrap_or(latest)];
        let (value, st) = check.at(t);
        let label_w = pen.text(497.0, 286.0, Align2::LEFT_TOP, &format!("{}: ", check.named()), pen.body(18.0), theme.text);
        match st {
            Some(st) => {
                pen.text(497.0 + label_w, 286.0, Align2::LEFT_TOP, &value, pen.body(18.0), st.colour(theme));
            }
            None => {
                let w = pen.text(497.0 + label_w, 286.0, Align2::LEFT_TOP, &format!("{value}…"), pen.body(18.0), theme.dim);
                pen.asking(497.0 + label_w + w + 14.0, 297.0, 10.0, theme.cyan, t);
            }
        }
    } else {
        let (level, _, notice) = plan.outcome();
        pen.text(497.0, 280.0, Align2::LEFT_TOP, lore::notice_text(notice).unwrap_or_default(), pen.sign(30.0), level.colour(theme));
        below = 364.0 + pen.wrapped(497.0, 364.0, 620.0, plan.words, pen.body(16.0), theme.text) + 12.0;
    }
    // A lamp a check; past 12 servers, a strip with a segment a server
    let mut x = 503.0;
    let y = 340.0;
    for (i, check) in plan.checks.iter().enumerate() {
        let shown = t >= plan.shown(i);
        if !check.tally.is_empty() {
            for (answers, st) in &check.tally {
                let colour = if shown && t >= *answers { st.colour(theme) } else { theme.line };
                pen.fill(x, y - 8.0, 5.0, 16.0, 1.0, colour);
                x += 7.0;
            }
            x += 12.0;
            continue;
        }
        match (shown, check.at(t).1) {
            (false, _) => pen.dot(x + 7.0, y, 5.5, theme.line),
            (true, None) => pen.asking(x + 7.0, y, 11.0, theme.cyan, t),
            (true, Some(st)) => pen.lamp(x + 7.0, y, 5.5, st.colour(theme)),
        }
        x += 22.0;
    }
    // Only what needs looking at, as it comes
    let mut y = below;
    for (i, check) in plan.checks.iter().enumerate() {
        let (value, st) = check.at(t);
        if t < plan.shown(i) || !st.is_some_and(St::trouble) {
            continue;
        }
        let colour = st.map_or(theme.cyan, |st| st.colour(theme));
        pen.lamp(503.0, y + 10.0, 4.0, colour);
        let w = pen.text(516.0, y, Align2::LEFT_TOP, &format!("{}: ", check.named()), pen.body(15.0), theme.text);
        pen.text(516.0 + w, y, Align2::LEFT_TOP, &value, pen.body(15.0), colour);
        y += 24.0;
    }
}

// ---- C: the terminal ----------------------------------------------------------------------------------------------

/// A line of the log.
enum Out {
    Text(Vec<(String, Color32)>),
    Scene(usize),
    Blank,
}

/// The log as it stands at `t`: each line with when it's printed.
fn log(theme: &Theme, plan: &Plan, t: f64) -> Vec<(f64, Out)> {
    let full = plan.mode == Mode::Full;
    let mut out = Vec::new();
    for (i, line) in lore::BANNER.iter().enumerate() {
        out.push((if full { i as f64 * 0.1 } else { 0.0 }, Out::Text(vec![(line.to_string(), theme.violet)])));
    }
    let info = if full { 0.45 } else { 0.02 };
    out.push((info, Out::Blank));
    let said = format!(" · for Project Reclaimer's dedicated servers · on {MACHINE} · boot: {}", plan.mode.word());
    out.push((info, Out::Text(vec![(format!("Huragok {VERSION}"), theme.text), (said, theme.dim)])));
    out.push((info, Out::Blank));
    if let Some(starts) = plan.scenes {
        for (i, start) in starts.iter().take(3).enumerate() {
            out.push((*start, Out::Scene(i)));
            out.push((*start, Out::Blank));
        }
    }
    out.push((plan.check, Out::Text(vec![("HRGK  ".into(), theme.violet), (plan.checking().to_lowercase(), theme.dim)])));
    for (i, check) in plan.checks.iter().enumerate() {
        let (value, st) = check.at(t);
        let spinner = ["[.   ]", "[ .  ]", "[  . ]", "[   .]"][((t * 8.0).floor() as i64).rem_euclid(4) as usize];
        let (status, colour) = match st {
            None => (spinner, theme.cyan),
            Some(st @ (St::Fine | St::Starting | St::Countdown)) => ("[ ok ]", st.colour(theme)),
            Some(St::Off) => ("[ -- ]", theme.grey),
            Some(St::Look) => ("[look]", theme.yellow),
            Some(St::Bad) => ("[FAIL]", theme.red),
        };
        let name = check.named().to_lowercase();
        let dots = ".".repeat(30usize.saturating_sub(name.chars().count() + 1).max(2));
        let runs = vec![
            (status.to_string(), colour),
            ("  ".into(), theme.text),
            (check.part.persona().tag.to_string(), theme.part(check.part)),
            ("  ".into(), theme.text),
            (format!("{name} "), theme.text),
            (format!("{dots} "), theme.line),
            (value, if st.is_some() { colour } else { theme.dim }),
        ];
        out.push((plan.shown(i), Out::Text(runs)));
    }
    let (level, face, notice) = plan.outcome();
    out.push((plan.verdict, Out::Blank));
    let verdict = vec![
        ("SUPT  ".into(), theme.amber),
        (format!("{}  ", face.glyph()), level.colour(theme)),
        (lore::notice_text(notice).unwrap_or_default().to_string(), level.colour(theme)),
    ];
    out.push((plan.verdict, Out::Text(verdict)));
    out.push((plan.verdict, Out::Text(vec![("      ".into(), theme.text), (plan.words.to_string(), theme.text)])));
    out
}

fn terminal(ui: &mut Ui, at: At, plan: &Plan, t: f64) {
    let theme = at.theme;
    {
        let pen = at.pen(ui);
        pen.fill(0.0, 0.0, W, H, 0.0, theme.sunken);
        let hint = "any key skips · 1-9, g, ctrl+k and ? skip and do what they do in the window";
        pen.text(44.0, 748.0, Align2::LEFT_CENTER, hint, pen.mono(13.0), theme.dim);
        pen.fill(44.0, 728.0, W - 88.0, 1.0, 0.0, theme.line);
    }
    // The log, scrolling up once it's longer than the screen
    let line = 22.0;
    let (top, bottom) = (28.0, 716.0);
    let entries = log(theme, plan, t);
    let height = |out: &Out| if matches!(out, Out::Scene(_)) { line * 5.0 } else { line };
    let printed: Vec<&(f64, Out)> = entries.iter().filter(|(when, _)| *when <= t).collect();
    let total: f32 = printed.iter().map(|(_, out)| height(out)).sum::<f32>() + line;
    let mut y = top - (total - (bottom - top)).max(0.0);
    let screen = at.clipped(ui, 0.0, top, W, bottom - top);
    let pen = at.pen(&screen);
    let font = pen.mono(15.0);
    for (_, out) in &printed {
        match out {
            Out::Text(runs) => pen.runs(44.0, y, runs, &font),
            Out::Blank => {}
            Out::Scene(i) => scene_c(&pen, plan, *i, y, t),
        }
        y += height(out);
    }
    // The cursor, blinking twice a second
    if (t * 2.0).floor() as i64 % 2 == 0 {
        let prompt_w = pen.text(44.0, y, Align2::LEFT_TOP, "> ", font.clone(), theme.dim);
        pen.fill(44.0 + prompt_w, y + 2.0, 9.0, 17.0, 0.0, theme.text);
    }
    drop(screen);
    // The face, in blocks as a terminal would draw it, at the top right
    let pen = at.pen(ui);
    let face = if t >= plan.verdict { plan.outcome().1 } else { Face::Neutral };
    pen.fill(1026.0, 22.0, 116.0, 82.0, 0.0, theme.sunken);
    let paint = Paint { style: Style::Blocks, glow: 0.0, ..gui::face::paint(theme, face, 3.0, 0.0) };
    pen.art(&art::face(face, false), 1036.0, 30.0, paint);
}

/// A scene printed into the log: its art in blocks, then its part.
fn scene_c(pen: &Pen, plan: &Plan, i: usize, y: f32, t: f64) {
    let theme = pen.theme();
    let (part, slot) = SCENES[i];
    let starts = plan.scenes.unwrap_or_default();
    let progress = ((t - starts[i]) / plan.pace.scene).clamp(0.0, 1.0);
    pen.fill(44.0, y + 2.0, 250.0, 104.0, 0.0, theme.bg);
    scene_art(pen, part, (52.0, y + 24.0, 234.0, 78.0), progress, Style::Blocks);
    pen.placeholder(44.0, y + 2.0, 250.0, 104.0, slot);
    let persona = part.persona();
    let font = pen.mono(15.0);
    pen.runs(316.0, y + 4.0, &[(format!("{}  ", persona.tag), theme.part(part)), (persona.name.to_uppercase(), theme.part(part))], &font);
    pen.runs(316.0, y + 26.0, &[(persona.does.to_string(), theme.text)], &font);
    pen.runs(316.0, y + 70.0, &[(format!("scene {} of 3 · the host's art goes in {slot}", i + 1), theme.magenta.gamma_multiply(0.85))], &font);
}

// ---- one moment -----------------------------------------------------------------------------------------------------

/// One moment of a boot, drawn into `rect` (the window's 1180 by 780 points scaled to fit its width). `skipped`:
/// when a key or a click skipped it, and from then on the window shows.
fn frame(ui: &mut Ui, theme: &Theme, rect: Rect, plan: &Plan, t: f64, skipped: Option<f64>) {
    let at = At { min: rect.min, s: rect.width() / W, clip: rect.intersect(ui.clip_rect()), theme };
    let mut base = at.layer(ui, 1.0);
    window(&at.pen(&base), plan);
    if skipped.is_some_and(|k| t >= k) || t >= plan.end {
        return;
    }
    let opacity = if t > plan.fade { 1.0 - ease((t - plan.fade) / plan.pace.fade) } else { 1.0 };
    let mut over = at.layer(&mut base, opacity);
    match plan.direction {
        Direction::Lamps => lights_on(&mut over, at, plan, t),
        Direction::Mark => the_mark(&mut over, at, plan, t),
        Direction::Terminal => terminal(&mut over, at, plan, t),
    }
}

// ---- sheets -------------------------------------------------------------------------------------------------------

/// One frame of a sheet: which boot, which moment, what it shows.
struct Still {
    mode: Mode,
    scenario: Scenario,
    t: f64,
    skipped: Option<f64>,
    says: String,
}

fn still(mode: Mode, scenario: Scenario, t: f64, says: &str) -> Still {
    Still { mode, scenario, t, skipped: None, says: says.into() }
}

/// What a sheet shows of a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The full boot, all clear, frame by frame.
    Full,
    /// The quick boot, all clear.
    Quick,
    /// The check: all clear, trouble, past 12 servers, the service not answering.
    Checks,
}

impl Sheet {
    fn cols(self) -> usize {
        match self {
            Sheet::Full => 3,
            Sheet::Quick | Sheet::Checks => 2,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Sheet::Full => "full",
            Sheet::Quick => "quick",
            Sheet::Checks => "checks",
        }
    }
}

/// The frames a sheet shows, worked out from the plans so the times are the plans' own.
fn stills(direction: Direction, sheet: Sheet) -> Vec<Still> {
    use Mode::{Full, Quick};
    use Scenario::{AllClear, NoService, Tally, Trouble};
    match sheet {
        Sheet::Full => {
            let p = plan(direction, Full, AllClear);
            let s = p.scenes.unwrap_or_default();
            let mid = |i: usize| s[i] + (s[i + 1] - s[i]) / 2.0;
            let mut frames = match direction {
                Direction::Lamps => vec![
                    still(Full, AllClear, 0.25, "power: the board comes up, its lamps on one by one"),
                    still(Full, AllClear, 0.8, "the lamp test: every lamp lit, twice"),
                    still(Full, AllClear, 1.3, "the face's lamps light, asleep [-.-]"),
                    still(Full, AllClear, 2.05, "it wakes [o_o]; HURAGOK lights letter by letter"),
                ],
                Direction::Mark => vec![
                    still(Full, AllClear, 0.3, "the mark's first lamps"),
                    still(Full, AllClear, 0.8, "the mark lighting, lamp by lamp"),
                    still(Full, AllClear, 1.25, "the mark lit; HURAGOK fades in beside it"),
                ],
                Direction::Terminal => vec![
                    still(Full, AllClear, 0.15, "the banner (the lore's) printed a line at a time"),
                    still(Full, AllClear, 0.35, "the banner"),
                    still(Full, AllClear, 0.5, "the version, the computer, the boot chosen"),
                ],
            };
            for (i, (part, _)) in SCENES.iter().enumerate() {
                let art = if *part == Part::Superintendent { "its eight faces" } else { "Huragok's own stand-in" };
                let says = format!("scene {} of 3: {} ({art}, the host's art over it)", i + 1, part.persona().name);
                frames.push(Still { says, ..still(Full, AllClear, mid(i), "") });
            }
            let every = p.pace.every;
            frames.push(still(Full, AllClear, p.check + 4.5 * every, &format!("the check rolls in, a line every {every:.2} s")));
            if direction != Direction::Lamps {
                frames.push(still(Full, AllClear, p.check + 8.5 * every, "the check, most lines in"));
            }
            frames.extend([
                still(Full, AllClear, p.verdict + 0.3, "the verdict: WELCOME! ACCESS GRANTED!"),
                still(Full, AllClear, p.fade + p.pace.fade / 2.0, &format!("it fades into the window ({:.2} s)", p.pace.fade)),
                still(Full, AllClear, p.end, "the window, its servers already watched"),
                Still { skipped: Some(2.0), ..still(Full, AllClear, 2.0, "skipped at 2 s by a key or a click: the window at once") },
            ]);
            frames
        }
        Sheet::Quick => {
            let p = plan(direction, Quick, AllClear);
            let every = p.pace.every;
            vec![
                still(Quick, AllClear, p.pace.intro * 0.6, "it comes up at once, already lit"),
                still(Quick, AllClear, p.check + 3.5 * every, &format!("the check, a line every {every:.2} s; the database's quick check still running")),
                still(Quick, AllClear, p.check + 8.2 * every, "most lines in, each answered as it shows: the service already knew"),
                still(Quick, AllClear, p.verdict + 0.2, "the verdict"),
                still(Quick, AllClear, p.fade + p.pace.fade / 2.0, &format!("it fades into the window ({:.2} s)", p.pace.fade)),
                still(Quick, AllClear, p.end, "the window"),
            ]
        }
        Sheet::Checks => {
            let all = plan(direction, Quick, AllClear);
            let trouble = plan(direction, Quick, Trouble);
            let trouble_full = plan(direction, Full, Trouble);
            let tally = plan(direction, Quick, Tally);
            let none = plan(direction, Quick, NoService);
            vec![
                still(Quick, AllClear, all.verdict + 0.3, "all clear"),
                still(Quick, Trouble, 1.6, "trouble: Swat's console still being asked"),
                still(Quick, Trouble, trouble.verdict + 0.3, "trouble: a crash, a console not answering, warnings open"),
                still(Full, Trouble, trouble_full.verdict + 0.3, "the same in the full boot: every answer in before the check begins"),
                still(Quick, Tally, tally.check + 3.6 * tally.pace.every, "past 12 servers: one line counts them as they answer"),
                still(Quick, Tally, tally.verdict + 0.3, "past 12 servers: the tally and the worst five, then how many more"),
                still(Quick, NoService, 2.4, "the service not answering: the window starts it, and waits at most 3 s past the last line"),
                still(Quick, NoService, none.verdict + 0.3, "the service still not answering: the window opens anyway"),
            ]
        }
    }
}

const GAP: f32 = 14.0;
const CAPTION: f32 = 36.0;
const HEAD: f32 = 86.0;

/// The size of a sheet `width` wide with `count` frames in `cols` columns.
fn sheet_size(width: f32, cols: usize, count: usize) -> [f32; 2] {
    let frame_w = (width - 16.0 - 32.0 - (cols as f32 - 1.0) * GAP) / cols as f32;
    let rows = count.div_ceil(cols) as f32;
    [width, 16.0 + 32.0 + HEAD + rows * (CAPTION + frame_w * H / W + GAP)]
}

const SHEET_WIDTH: [f32; 3] = [1520.0, 1460.0, 1460.0];

fn sheet_width(sheet: Sheet) -> f32 {
    match sheet {
        Sheet::Full => SHEET_WIDTH[0],
        Sheet::Quick => SHEET_WIDTH[1],
        Sheet::Checks => SHEET_WIDTH[2],
    }
}

/// A row of frames, each with its time and what it shows above it.
fn frames_row(ui: &mut Ui, theme: &Theme, direction: Direction, row: &[Still], frame_w: f32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for still in row {
            ui.vertical(|ui| {
                ui.set_width(frame_w);
                let plan = plan(direction, still.mode, still.scenario);
                let (caption_rect, _) = ui.allocate_exact_size(vec2(frame_w, CAPTION), Sense::hover());
                let head = format!("{:.2} s of {:.2}", still.t, plan.end);
                let painter = ui.painter();
                let head_w = painter.text(caption_rect.min, Align2::LEFT_TOP, &head, theme.mono(12.5), theme.amber).width();
                let which = format!("  {} · {}", plan.mode.word(), plan.scenario.word());
                painter.text(caption_rect.min + vec2(head_w, 0.0), Align2::LEFT_TOP, which, theme.body(12.0), theme.dim);
                let galley = painter.layout(still.says.clone(), theme.body(12.5), theme.text, frame_w);
                painter.galley(caption_rect.min + vec2(0.0, 16.0), galley, theme.text);
                let (rect, _) = ui.allocate_exact_size(vec2(frame_w, frame_w * H / W), Sense::hover());
                frame(ui, theme, rect, &plan, still.t, still.skipped);
                ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, theme.line), StrokeKind::Outside);
            });
        }
    });
    ui.add_space(GAP);
}

/// A sheet's heading: the direction, what it is, how long its boots take.
fn heading(ui: &mut Ui, theme: &Theme, direction: Direction, what: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} · {}", direction.letter(), direction.name().to_uppercase())).font(theme.sign(26.0)).color(theme.amber));
        ui.label(RichText::new(what).font(theme.body(15.0)).color(theme.text));
    });
    ui.label(RichText::new(direction.says()).font(theme.body(12.5)).color(theme.dim));
    ui.label(RichText::new(lengths(direction)).font(theme.body(12.5)).color(theme.cyan));
}

/// How long a direction's boots take, in words.
fn lengths(direction: Direction) -> String {
    let len = |mode, scenario| plan(direction, mode, scenario).end;
    format!(
        "Full {:.1} s · quick {:.1} s all clear, {:.1} s with trouble, {:.1} s past 12 servers, {:.1} s with no service · any key or a click skips at once",
        len(Mode::Full, Scenario::AllClear),
        len(Mode::Quick, Scenario::AllClear),
        len(Mode::Quick, Scenario::Trouble),
        len(Mode::Quick, Scenario::Tally),
        len(Mode::Quick, Scenario::NoService),
    )
}

fn sheet(ui: &mut Ui, theme: &Theme, direction: Direction, sheet: Sheet) {
    let frames = stills(direction, sheet);
    let cols = sheet.cols();
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let what = match sheet {
            Sheet::Full => "the full boot (the first start, or full every time), all clear",
            Sheet::Quick => "the quick boot (every start after the first), all clear",
            Sheet::Checks => "the check's endings, in the quick boot",
        };
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::hover());
        let mut head_ui = ui.new_child(UiBuilder::new().max_rect(head));
        heading(&mut head_ui, theme, direction, what);
        let frame_w = (ui.available_width() - (cols as f32 - 1.0) * GAP) / cols as f32;
        for row in frames.chunks(cols) {
            frames_row(ui, theme, direction, row, frame_w);
        }
    });
}

/// The three side by side: each full boot at four moments.
fn overview(ui: &mut Ui, theme: &Theme) {
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("THE BOOT: THREE DIRECTIONS").font(theme.sign(28.0)).color(theme.amber));
        ui.label(
            RichText::new(
                "Each full boot at four moments: its opening, a scene, the check, the verdict. All three share the check (P41) and its rules: full, quick or off; the first start plays the full boot; the window is already there underneath; any key or a click skips.",
            )
            .font(theme.body(13.0))
            .color(theme.dim),
        );
        ui.add_space(8.0);
        let frame_w = (ui.available_width() - 3.0 * GAP) / 4.0;
        for direction in Direction::ALL {
            heading(ui, theme, direction, "");
            let p = plan(direction, Mode::Full, Scenario::AllClear);
            let s = p.scenes.unwrap_or_default();
            let opening = match direction {
                Direction::Lamps => still(Mode::Full, Scenario::AllClear, 2.05, "the face wakes on the board"),
                Direction::Mark => still(Mode::Full, Scenario::AllClear, 1.25, "the mark lit, its name beside it"),
                Direction::Terminal => still(Mode::Full, Scenario::AllClear, 0.5, "the banner and the version"),
            };
            let row = [
                opening,
                still(Mode::Full, Scenario::AllClear, s[1] + (s[2] - s[1]) / 2.0, "scene 2 of 3: the Superintendent"),
                still(Mode::Full, Scenario::AllClear, p.check + 5.5 * p.pace.every, "the check"),
                still(Mode::Full, Scenario::AllClear, p.verdict + 0.3, "the verdict"),
            ];
            frames_row(ui, theme, direction, &row, frame_w);
            ui.add_space(6.0);
        }
    });
}

/// The boots a direction plays, one after another, in the browsing window.
const PROGRAM: [(Mode, Scenario); 4] = [(Mode::Full, Scenario::AllClear), (Mode::Quick, Scenario::Trouble), (Mode::Quick, Scenario::Tally), (Mode::Quick, Scenario::NoService)];
/// The window shows this long after a boot before the next starts.
const BETWEEN: f64 = 2.5;

/// Where the live player is.
#[derive(Clone, Copy, Debug)]
struct Player {
    step: usize,
    started: f64,
    skipped: Option<f64>,
}

/// One direction live, in its own time: its full boot, then quick boots with trouble, past 12 servers and with no
/// service, on a loop; a click on it or any key skips the one playing. As a picture, one moment of the full boot.
fn play(ui: &mut Ui, theme: &Theme, direction: Direction, time: f64) {
    let width = ui.available_width();
    let rect = Rect::from_min_size(ui.max_rect().min, vec2(width, width * H / W));
    ui.painter().rect_filled(ui.max_rect(), 0.0, theme.bg);
    let id = Id::unique(("boot-player", direction.letter()));
    let (plan, t, skipped) = if time <= 0.0 {
        let plan = plan(direction, Mode::Full, Scenario::AllClear);
        let t = plan.check + 5.5 * plan.pace.every;
        (plan, t, None)
    } else {
        let mut player = ui.data_mut(|data| data.get_temp::<Player>(id)).unwrap_or(Player { step: 0, started: time, skipped: None });
        if time < player.started {
            player = Player { step: 0, started: time, skipped: None };
        }
        let (mode, scenario) = PROGRAM[player.step % PROGRAM.len()];
        let current = plan(direction, mode, scenario);
        let response = ui.interact(rect, id.with("skip"), Sense::click());
        let key = ui.input(|input| input.events.iter().any(|event| matches!(event, egui::Event::Key { pressed: true, repeat: false, .. })));
        let t = time - player.started;
        if player.skipped.is_none() && t > 0.15 && t < current.end && (response.clicked() || key) {
            player.skipped = Some(t);
        }
        let done = player.skipped.unwrap_or(current.end);
        let shown = (current, t, player.skipped);
        if t > done + BETWEEN {
            player = Player { step: player.step + 1, started: time, skipped: None };
        }
        ui.data_mut(|data| data.insert_temp(id, player));
        shown
    };
    frame(ui, theme, rect, &plan, t, skipped);
    // What's playing, under it
    let painter = ui.painter();
    let below = rect.left_bottom() + vec2(14.0, 10.0);
    let state = match skipped {
        Some(at) => format!("skipped at {at:.1} s"),
        None if t >= plan.end => "the window".to_string(),
        None => format!("{t:.1} s of {:.1}", plan.end),
    };
    let what = format!(
        "{} · {}: {} boot, {} · {state}",
        direction.letter(),
        direction.name(),
        plan.mode.word(),
        plan.scenario.word()
    );
    painter.text(below, Align2::LEFT_TOP, what, theme.body(14.0), theme.amber);
    let how = if time <= 0.0 {
        "A picture of one moment: in the lookbook's window (cargo run -p gui --example lookbook) this plays live, a full boot then three quick ones, on a loop."
    } else {
        "Click the picture or press a key to skip the boot playing; the next starts 2.5 s after the window shows."
    };
    painter.text(below + vec2(0.0, 20.0), Align2::LEFT_TOP, how, theme.body(12.5), theme.dim);
}

/// Where the choice lives: a section on the Huragok page, and the palette's entry.
fn setting(ui: &mut Ui, theme: &Theme) {
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        mock::heading(ui, theme, Page::Huragok, "Huragok itself: where it keeps things, its own few settings, and stopping it.");
        ui.label(RichText::new("… the page's sections as today, then:").color(theme.dim));
        ui.add_space(6.0);
        mock::section(ui, theme, "The boot", theme.violet);
        ui.add_space(4.0);
        let a = |mode, scenario| plan(Direction::Lamps, mode, scenario).end;
        let _ = ui.radio(false, format!("Full: Huragok's three parts, then the check (about {:.0} s)", a(Mode::Full, Scenario::AllClear)));
        let _ = ui.radio(true, format!("Quick: the check alone (about {:.0} s with 5 servers)", a(Mode::Quick, Scenario::AllClear)));
        let _ = ui.radio(false, "Off: the window at once");
        ui.add_space(4.0);
        for line in [
            "The very first start plays the full boot once, whatever this says (unless it's off). It counts as played the moment it starts, skipped or not.",
            "Played the full boot: once, 3 December 2026 at 21:04.",
            "Any key or a click skips it; the window's own keys (1-9, G, Ctrl+K, ?) skip it and do what they do.",
            "Kept in the database with the window's other settings (window.boot, PROPOSED), like window.sound.",
        ] {
            ui.label(RichText::new(line).font(theme.body(12.5)).color(theme.dim));
        }
        ui.add_space(12.0);
        mock::section(ui, theme, "In the palette (Ctrl+K)", theme.violet);
        ui.add_space(4.0);
        egui::Frame::new().fill(theme.raised).corner_radius(theme.corners()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                mock::tag_chip(ui, theme, Part::Huragok);
                ui.label(RichText::new("Boot: full every time").strong());
                ui.label(RichText::new("now quick: the check alone · saved at once").color(theme.dim));
            });
        });
        ui.add_space(12.0);
        mock::section(ui, theme, "How long each direction's boot takes", theme.violet);
        ui.add_space(4.0);
        for direction in Direction::ALL {
            ui.label(RichText::new(format!("{} · {}: {}", direction.letter(), direction.name(), lengths(direction))).font(theme.body(12.5)).color(theme.text));
        }
    });
}

// ---- the real boot -------------------------------------------------------------------------------------------------

/// The real boot (`gui::boot`, built from A): what the window draws, at four moments of the full boot and the quick
/// one's verdict, with invented servers; its places, sizes and timings are `gui::theme`'s.
fn real(ui: &mut Ui, theme: &Theme) {
    use service::clearance::{Bot, Facts, Known, Mode, Service};
    use service::ipc::{Row, Status};
    let version = env!("CARGO_PKG_VERSION");
    let names = ["Big Team", "Snipers", "Forge", "Firefight", "Swat"];
    let row = |(i, name): (usize, &&str)| Row {
        id: i as i64 + 1,
        name: name.to_string(),
        phase: "running".into(),
        status: "RUNNING  up 6h 12m".into(),
        console: "connected".into(),
        ..Row::default()
    };
    let status = Status { version: version.into(), rows: names.iter().enumerate().map(row).collect(), ..Status::default() };
    let bot = Bot { on: true, phase: "online".into(), online: true, guild: "Nightshift".into(), token: true, ..Bot::default() };
    let facts = Ok(Facts { version: version.into(), up: 3 * 86400, schema: "7".into(), database: "ok".into(), checked_ms: 4, bot });
    let service = Service::Up;
    let known = Known { service: &service, answered_in: Some(3), status: Some(&status), facts: Some(&facts), version };
    egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("THE BOOT, AS BUILT (A · LIGHTS ON)").font(theme.sign(26.0)).color(theme.amber));
        ui.label(RichText::new("gui::boot in the window, its places, sizes and timings gui::theme's, its check service::clearance's (shared with huragok console, which prints C's lines).").color(theme.dim));
        ui.add_space(8.0);
        let width = (ui.available_width() - GAP) / 2.0;
        let mut full = gui::boot::Boot::new(Mode::Full, theme, 0.0, MACHINE);
        let mut quick = gui::boot::Boot::new(Mode::Quick, theme, 0.0, MACHINE);
        let moments: [(f64, &str, bool); 4] =
            [(2.05, "the full boot: it wakes, HURAGOK lighting", true), (4.65, "scene 2 of 3", true), (7.8, "the check rolls in", true), (2.2, "the quick boot's verdict", false)];
        for pair in moments.chunks(2) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (t, says, is_full) in pair {
                    let boot = if *is_full { &mut full } else { &mut quick };
                    boot.observe(0.1, &known);
                    boot.observe(*t, &known);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("{t:.2} s · {says}")).font(theme.mono(12.5)).color(theme.amber));
                        let (rect, _) = ui.allocate_exact_size(vec2(width, width * H / W), Sense::hover());
                        gui::boot::paint(ui, theme, rect, boot, *t);
                        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, theme.line), StrokeKind::Outside);
                    });
                }
            });
            ui.add_space(GAP);
        }
    });
}

// ---- the shots and their index -------------------------------------------------------------------------------------

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn sheet_shot(direction: Direction, sheet: Sheet, draw: fn(&mut Ui, &Theme, f64)) -> Shot {
    let file = leak(format!("09-boot-{}-{}.png", direction.letter(), sheet.word()));
    let count = stills(direction, sheet).len();
    let size = sheet_size(sheet_width(sheet), sheet.cols(), count);
    let what = match sheet {
        Sheet::Full => format!("Direction {} ({}): the full boot, all clear, frame by frame with its times", direction.letter(), direction.name()),
        Sheet::Quick => format!("Direction {} ({}): the quick boot, all clear, frame by frame", direction.letter(), direction.name()),
        Sheet::Checks => format!(
            "Direction {} ({}): the check's endings: all clear; trouble (a crash, a console not answering, warnings) while asking and at its verdict, and in the full boot; 24 servers as a tally while they answer and at its verdict; the service not answering",
            direction.letter(),
            direction.name()
        ),
    };
    let choice = format!("Direction {}: {}", direction.letter(), lengths(direction));
    let ppp = if sheet == Sheet::Full { 1.5 } else { 1.25 };
    crate::shot(file, size, ThemeId::Signs, leak(what), leak(choice), draw).ppp(ppp)
}

fn play_shot(direction: Direction, draw: fn(&mut Ui, &Theme, f64)) -> Shot {
    let file = leak(format!("09-boot-{}-play.png", direction.letter()));
    let what = format!(
        "Direction {} ({}) at the window's own size: as a picture one moment of the full boot; in the lookbook's window it plays live (the full boot, then quick boots with trouble, 24 servers and no service, on a loop), and a click or a key skips it",
        direction.letter(),
        direction.name()
    );
    crate::shot(file, [W + 16.0, H + 16.0 + 54.0], ThemeId::Signs, leak(what), "How it feels in real time", draw)
}

pub fn shots() -> Vec<Shot> {
    let overview_size = [1580.0, 16.0 + 32.0 + 74.0 + 3.0 * (HEAD + 6.0 + CAPTION + ((1580.0 - 48.0 - 3.0 * GAP) / 4.0) * H / W + GAP + 6.0)];
    vec![
        crate::shot(
            "09-boot-overview.png",
            overview_size,
            ThemeId::Signs,
            "The three directions side by side, each full boot at four moments (its opening, a scene, the check, the verdict), with how long its full and quick boots take",
            "Direction A, B or C",
            |ui, theme, _| overview(ui, theme),
        )
        .ppp(1.5),
        sheet_shot(Direction::Lamps, Sheet::Full, |ui, theme, _| sheet(ui, theme, Direction::Lamps, Sheet::Full)),
        sheet_shot(Direction::Lamps, Sheet::Quick, |ui, theme, _| sheet(ui, theme, Direction::Lamps, Sheet::Quick)),
        sheet_shot(Direction::Lamps, Sheet::Checks, |ui, theme, _| sheet(ui, theme, Direction::Lamps, Sheet::Checks)),
        play_shot(Direction::Lamps, |ui, theme, time| play(ui, theme, Direction::Lamps, time)),
        sheet_shot(Direction::Mark, Sheet::Full, |ui, theme, _| sheet(ui, theme, Direction::Mark, Sheet::Full)),
        sheet_shot(Direction::Mark, Sheet::Quick, |ui, theme, _| sheet(ui, theme, Direction::Mark, Sheet::Quick)),
        sheet_shot(Direction::Mark, Sheet::Checks, |ui, theme, _| sheet(ui, theme, Direction::Mark, Sheet::Checks)),
        play_shot(Direction::Mark, |ui, theme, time| play(ui, theme, Direction::Mark, time)),
        sheet_shot(Direction::Terminal, Sheet::Full, |ui, theme, _| sheet(ui, theme, Direction::Terminal, Sheet::Full)),
        sheet_shot(Direction::Terminal, Sheet::Quick, |ui, theme, _| sheet(ui, theme, Direction::Terminal, Sheet::Quick)),
        sheet_shot(Direction::Terminal, Sheet::Checks, |ui, theme, _| sheet(ui, theme, Direction::Terminal, Sheet::Checks)),
        play_shot(Direction::Terminal, |ui, theme, time| play(ui, theme, Direction::Terminal, time)),
        crate::shot(
            "10-boot-real.png",
            [1180.0, 16.0 + 60.0 + 2.0 * (20.0 + ((1180.0 - 32.0 - GAP) / 2.0) * H / W + GAP) + 16.0],
            ThemeId::Signs,
            "The real boot as the window draws it (gui::boot, built from A): the full boot waking, a scene, the check, and the quick boot's verdict",
            "How the built boot looks beside the prototype",
            |ui, theme, _| real(ui, theme),
        ),
        crate::shot(
            "09-boot-setting.png",
            [1180.0, 476.0],
            ThemeId::Signs,
            "Where the choice lives: full, quick or off on the Huragok page (the first start plays the full boot once), the palette's entry, and each direction's lengths",
            "The setting as shown, or another place for it",
            |ui, theme, _| setting(ui, theme),
        ),
    ]
}

/// Whether a picture is one of the boot's.
pub fn is_boot(file: &str) -> bool {
    file.starts_with("09-boot")
}

/// The frames a picture shows, with their times, for INDEX.md.
pub fn frames_index(file: &str) -> Option<String> {
    let direction = Direction::ALL.into_iter().find(|d| file.starts_with(&format!("09-boot-{}-", d.letter())))?;
    let sheet = [Sheet::Full, Sheet::Quick, Sheet::Checks].into_iter().find(|s| file.ends_with(&format!("-{}.png", s.word())))?;
    let mut text = String::from("  Frames, left to right and down:\n");
    for still in stills(direction, sheet) {
        let plan = plan(direction, still.mode, still.scenario);
        text.push_str(&format!("  - {:.2} s of {:.2} ({}, {}): {}\n", still.t, plan.end, plan.mode.word(), plan.scenario.word(), still.says));
    }
    Some(text)
}

/// The heading of INDEX.md when only the boot's pictures were made.
pub fn index_head() -> String {
    "# Huragok's boot (L2): prototypes\n\n\
     Drawn by egui itself (`cargo run -p gui --example lookbook -- shots <folder> --only 09-boot`), from\n\
     `crates/gui/examples/lookbook/boot.rs` and the window's own theme and art (`crates/gui/src/theme.rs`, `art.rs`).\n\
     Nothing here is in the window or its start-up: a direction is picked first. Invented servers and players only. Every\n\
     picture is drawn in code from text grids (no Halo images); a magenta edge and a PLACEHOLDER label mark where the\n\
     host's own art goes, over Huragok's own stand-in. `cargo run -p gui --example lookbook` opens a window where the\n\
     `09-boot-*-play` entries play each direction live.\n\n"
        .to_string()
}

/// What's read before picking: the directions, their lengths, what they share, what's proposed, the art.
pub fn notes() -> String {
    let mut text = String::from("\n## The three directions\n\n");
    for direction in Direction::ALL {
        text.push_str(&format!("- **{} · {}.** {}\n  {}.\n", direction.letter(), direction.name(), direction.says(), lengths(direction)));
    }
    text.push_str(
        "\n\
## What all three share (D34, P41)\n\n\
- **Full, quick or off**, set on the Huragok page and flipped from the palette; the very first start plays the full\n  \
  boot once, and it counts as played the moment it starts (skipped or not).\n\
- **The check is real**, the same lines in each: the Huragok service and the local connection to it, the database\n  \
  (open, its quick check: `huragok selftest`'s cheap step), each server (its process's phase and whether its console\n  \
  answers, as the service already knows them), the Discord bot, and open warnings. A line shows every\n  \
  0.10-0.18 s; its answer was asked for when the window opened, so most are in by the time the line shows.\n\
- **Past 12 servers** one line counts them as they answer (\"17 of 24 answered\", then \"15 fine, 2 stopped, 7 to\n  \
  look at\"), the worst five follow by name (FAULTED, then crashed, then a console not answering), then how many\n  \
  more and where they are.\n\
- **It never holds the window back.** The window is there underneath with its servers already watched; the verdict\n  \
  waits at most 3 s past the last line for an answer still coming, then the boot fades into the window whatever\n  \
  it found. The service not answering ends in red, and the window opens anyway and keeps trying.\n\
- **The verdict is the Superintendent's own words** (the lore's notices, unchanged): WELCOME! ACCESS GRANTED! all\n  \
  clear, DETOUR! PROCEED WITH CAUTION! with something to look at, PLEASE REMAIN CALM! when the service doesn't\n  \
  answer; PARDON OUR DUST! while it checks (A). Its face: [^_^], [o_O], [   ]. Then the plain words.\n\
- **Skipping:** any key or a click, at once, straight to the window; the window's own keys (1-9, G, Ctrl+K, ?) skip\n  \
  it and then do what they do. Each direction shows the offer on screen.\n\
- **The scenes** (full only) are Huragok's three parts, from the lore: Huragok (violet), the Superintendent\n  \
  (amber), Vergil (sky), each with the lore's line for what it does here. Their art is Huragok's own stand-in\n  \
  until the host's: three rings of lamps joined as a break is mended, the eight faces, three players' pinwheels.\n\
\n\
## PROPOSED (nothing is built)\n\n\
1. **Direction A in the window, and C's lines for `huragok console`.** A is the window's picks at work (the sign\n   \
   board, coloured lamps, the face waking), so the boot looks like the window it opens onto; a terminal has no\n   \
   lamps, so the console (task 12, D35) prints the same check as C does, the same lines, verdicts and timings.\n   \
   *Alternatives:* B, if a calmer and shorter start is wanted (its full boot is the shortest of the two with\n   \
   lamps); C in the window too, for one look in both.\n\
2. **The verdict in the lore's notices** as above (WELCOME! ACCESS GRANTED! / DETOUR! PROCEED WITH CAUTION! /\n   \
   PLEASE REMAIN CALM!, PARDON OUR DUST! while checking). *Alternative:* plain words only (\"All clear\", \"3 to look\n   \
   at\").\n\
3. **The setting:** `window.boot` (full, quick or off; quick by default) in the database beside `window.sound`, with\n   \
   the \"has played\" mark there too (D13: one database). No separate \"less motion\" setting: quick and off already\n   \
   give it (the bloat test). *Alternative:* a motion setting that draws the quick boot without its fades.\n\
4. **An alert ends the boot.** A crash, a FAULTED server or a call for staff arriving while it plays ends it at\n   \
   once, so its toast and banner aren't behind the boot. *Alternative:* let it finish (it's never longer than about\n   \
   11 s).\n\
5. **Three art slots for the scenes**, `boot.huragok`, `boot.superintendent`, `boot.vergil`, in the art table\n   \
   (P43), each the host's own picture or a pack's entry, drawn in the scene's panel over the stand-in.\n   \
   *Alternative:* one slot for a single picture of all three.\n\
\n\
## Art the host would provide\n\n\
- **A:** three scene pictures (the panel is 600 by 330 points; about 1200 by 660 pixels for a sharp picture at\n  \
  twice the size), and nothing else: the board, the face and the lettering are drawn in code.\n\
- **B:** the same three, smaller (360 by 240 points; about 720 by 480 pixels); its mark is already the one picked\n  \
  (the `mark` slot can hold the host's own).\n\
- **C:** the same three, for the terminal (250 by 104 points; in `huragok console` they'd be drawn in half-block\n  \
  characters, so simple pictures with few colours read best); its banner is the lore's own.\n\
- All three run without any: Huragok's own stand-ins fill each slot, so the art is optional.\n",
    );
    text
}
