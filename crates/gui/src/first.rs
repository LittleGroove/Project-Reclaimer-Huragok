//! The first launch (D20): opened for the first time (not installed, no data anywhere), the window asks how Huragok
//! should run before anything is made: **installed as a program** (where programs go, a Start menu entry, starting by
//! itself) or **portable, in a folder** (decided 2026-12-22: installed wherever it's put, usually where the servers are
//! to be, with all its data contained in that portable folder too: the program, its data and its servers all in the
//! folder picked, nothing else on the computer; each portable folder a Huragok of its own). Either way starting by
//! itself is offered: at boot recommended on macOS and Linux; at login on Windows, where at boot isn't offered at all
//! (decided 24 December 2026). The program carries the answer out (`huragok install`, `--portable --folder`); once
//! there's data the question never comes back.

use std::path::Path;

use eframe::egui::{self, RichText};

use crate::look;

/// How Huragok runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Installed as a program.
    Install,
    /// From a folder of its own, everything inside it.
    Portable,
}

/// What the program shows as each way's places.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// Where an install puts the program.
    pub program: String,
    /// An install's data folder.
    pub data: String,
    /// An install's servers folder by default.
    pub servers: String,
    /// The portable folder offered (the one the program is in), changed by the host as they like.
    pub portable_folder: String,
    /// A portable copy's servers folder when it isn't the folder's own `huragok-servers` (the Python Huragok's, to be
    /// taken over where it is); empty for the folder's own.
    pub portable_servers: String,
    /// At boot is offered (macOS and Linux), recommended and chosen to begin with; without it (Windows, decided
    /// 24 December 2026) at login is.
    pub boot: bool,
    /// What starting at boot can and can't do on this system, said up front (a Mac's Full Disk Access and FileVault);
    /// `None` where there's nothing to say.
    pub at_boot: Option<String>,
}

/// At boot, as it's offered (macOS and Linux).
pub const AT_BOOT: &str = "At boot: when the computer starts, with nobody signed in (recommended)";
/// At login beside at boot.
pub const AT_LOGIN: &str = "At login: needs someone signed in, and stops with its servers when they sign out";
/// At login where it's the recommended choice (Windows: no at boot).
pub const AT_LOGIN_RECOMMENDED: &str = "At login (recommended): Huragok and its servers run while someone is signed in, and stop when they sign \
     out. Windows' own automatic sign-in, if you turn it on, signs someone in after a restart";

/// The portable data and servers folders' names, in the portable folder.
const PORTABLE_DATA: &str = "huragok-data";
const PORTABLE_SERVERS: &str = "huragok-servers";

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Installed or portable.
    pub way: Way,
    /// The portable folder (empty for an install).
    pub folder: String,
    /// The servers folder.
    pub servers: String,
    /// Starting by itself: `boot` (where it's offered), `login` or `off`, installed or portable alike.
    pub start: String,
}

/// The question, as a page: testable apart from its window.
pub struct FirstLaunch {
    places: Places,
    way: Way,
    folder: String,
    servers: String,
    edited: bool,
    start: String,
    /// What was chosen: `Some(None)` for "not now".
    pub chosen: Option<Option<Choice>>,
}

impl FirstLaunch {
    /// The question, with installing chosen and the recommended start: at boot where it's offered (D18), at login
    /// otherwise.
    pub fn new(places: Places) -> FirstLaunch {
        let servers = places.servers.clone();
        let folder = places.portable_folder.clone();
        let start = if places.boot { "boot" } else { "login" };
        FirstLaunch { places, way: Way::Install, folder, servers, edited: false, start: start.into(), chosen: None }
    }

    /// The portable servers folder the folder means: its own `huragok-servers`, or the one the program named.
    fn portable_servers(&self) -> String {
        if !self.places.portable_servers.is_empty() && self.folder.trim() == self.places.portable_folder.trim() {
            return self.places.portable_servers.clone();
        }
        Path::new(self.folder.trim()).join(PORTABLE_SERVERS).display().to_string()
    }

    fn choose(&mut self, start: &str) {
        let folder = if self.way == Way::Portable { self.folder.trim().to_string() } else { String::new() };
        self.chosen = Some(Some(Choice { way: self.way, folder, servers: self.servers.trim().to_string(), start: start.into() }));
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Huragok: the first start");
        ui.label("This copy of Huragok isn't installed yet, and has no data. How should it run?");
        ui.add_space(8.0);
        let before = self.way;
        ui.radio_value(&mut self.way, Way::Install, RichText::new("Install Huragok as a program").strong());
        ui.label(RichText::new(format!(
            "     The program in {}, a Start menu entry, its data in {}. Recommended for the computer that runs the servers.",
            self.places.program, self.places.data
        )).color(look::DIM));
        ui.radio_value(&mut self.way, Way::Portable, RichText::new("Portable: everything in one folder").strong());
        ui.label(RichText::new(format!(
            "     The program, its data ({PORTABLE_DATA}) and its servers ({PORTABLE_SERVERS}) all in the folder below, nothing in AppData and no Start menu \
             entry. Each portable folder is a Huragok of its own, so several can run side by side. A folder holding the Python Huragok is offered for \
             taking over there."
        )).color(look::DIM));
        let mut folder_changed = false;
        if self.way == Way::Portable {
            ui.horizontal(|ui| {
                let label = ui.label("Portable folder");
                folder_changed = ui.add(egui::TextEdit::singleline(&mut self.folder).desired_width(420.0)).labelled_by(label.id).changed();
            });
        }
        if (self.way != before || folder_changed) && !self.edited {
            self.servers = match self.way {
                Way::Install => self.places.servers.clone(),
                Way::Portable => self.portable_servers(),
            };
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = ui.label("Servers folder");
            if ui.add(egui::TextEdit::singleline(&mut self.servers).desired_width(420.0)).labelled_by(label.id).changed() {
                self.edited = true;
            }
        });
        ui.label(RichText::new("Each server is a folder in it, with its dedicated.toml. A folder that already holds servers is used as it is.").color(look::DIM));
        // The same choice either way (decided 2 December 2026: a portable copy offered none, which wasn't consistent)
        ui.add_space(6.0);
        ui.label("Start Huragok by itself:");
        if self.places.boot {
            ui.radio_value(&mut self.start, "boot".to_string(), AT_BOOT);
            ui.radio_value(&mut self.start, "login".to_string(), AT_LOGIN);
        } else {
            // Windows (decided 24 December 2026): at login, with no at boot to offer
            ui.radio_value(&mut self.start, "login".to_string(), AT_LOGIN_RECOMMENDED);
        }
        ui.radio_value(&mut self.start, "off".to_string(), "Off: the window or a command starts it");
        if let Some(note) = self.places.at_boot.clone() {
            ui.label(RichText::new(note).color(look::DIM));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let go = match self.way {
                Way::Install => "Install",
                Way::Portable => "Make it portable",
            };
            let ready = !self.servers.trim().is_empty() && (self.way == Way::Install || !self.folder.trim().is_empty());
            if ui.add_enabled(ready, egui::Button::new(go)).clicked() {
                let start = self.start.clone();
                self.choose(&start);
            }
            if ui.button("Not now").clicked() {
                self.chosen = Some(None);
            }
        });
    }
}

struct App {
    page: FirstLaunch,
    answer: std::sync::Arc<std::sync::Mutex<Option<Option<Choice>>>>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.page.ui(ui));
        if let Some(chosen) = self.page.chosen.take() {
            if let Ok(mut answer) = self.answer.lock() {
                *answer = Some(chosen);
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// When starting at boot couldn't be set up (macOS: its administrator prompt turned down): why, plainly, and at login
/// offered by a button. Testable apart from its window.
pub struct LoginInstead {
    said: String,
    recommend: String,
    /// The answer: `Some(true)` to start at login instead.
    pub chosen: Option<bool>,
}

impl LoginInstead {
    /// The page: what happened (`said`, the system's words in it) and the recommendation.
    pub fn new(said: &str, recommend: &str) -> LoginInstead {
        LoginInstead { said: crate::clean::clean(said).into_owned(), recommend: crate::clean::clean(recommend).into_owned(), chosen: None }
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Huragok: starting at boot");
        ui.add_space(6.0);
        ui.label(RichText::new(self.said.as_str()).color(look::colour(lore::Colour::Yellow)));
        ui.add_space(4.0);
        ui.label(self.recommend.as_str());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Start Huragok when I sign in").clicked() {
                self.chosen = Some(true);
            }
            if ui.button("Not now: leave it as it is").clicked() {
                self.chosen = Some(false);
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Either way, `huragok autostart login` or `huragok autostart boot` changes it later.").color(look::DIM));
    }
}

struct InsteadApp {
    page: LoginInstead,
    answer: std::sync::Arc<std::sync::Mutex<Option<bool>>>,
}

impl eframe::App for InsteadApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.page.ui(ui));
        if let Some(chosen) = self.page.chosen.take() {
            if let Ok(mut answer) = self.answer.lock() {
                *answer = Some(chosen);
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Asks in a window of its own whether to start at login instead: true for yes (the window closed is a no).
pub fn login_instead(said: &str, recommend: &str) -> Result<bool, String> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = answer.clone();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Huragok: starting at boot").with_icon(crate::window_icon()).with_inner_size([760.0, 300.0]),
        ..eframe::NativeOptions::default()
    };
    let page = LoginInstead::new(said, recommend);
    eframe::run_native("Huragok starting at boot", native, Box::new(move |_| Ok(Box::new(InsteadApp { page, answer: kept }))))
        .map_err(|error| format!("the window couldn't open: {error}"))?;
    let chosen = answer.lock().map(|mut answer| answer.take()).unwrap_or(None);
    Ok(chosen.unwrap_or(false))
}

/// A data folder another account made (a portable folder carried here), offered to be taken over for this account
/// behind Windows' administrator prompt (decided 24 December 2026): the full warning, then yes or no. Testable apart
/// from its window.
pub struct CarriedFolder {
    title: String,
    paragraphs: Vec<String>,
    /// Which paragraph is the caution (drawn in yellow).
    careful: usize,
    /// The answer: `Some(true)` to take it over.
    pub chosen: Option<bool>,
}

/// The yes button's words.
pub const TAKE_IT_OVER: &str = "Yes: take it over (Windows asks for an administrator next)";
/// The no button's words.
pub const LEAVE_IT: &str = "No: change nothing";

impl CarriedFolder {
    /// The page: its heading, the warning's paragraphs in order (what was found, what yes does, the caution, what no
    /// does), the caution at `careful`.
    pub fn new(title: &str, paragraphs: &[&str], careful: usize) -> CarriedFolder {
        let paragraphs = paragraphs.iter().map(|text| crate::clean::clean(text).into_owned()).collect();
        CarriedFolder { title: title.into(), paragraphs, careful, chosen: None }
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.title.as_str());
        egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
            for (at, text) in self.paragraphs.iter().enumerate() {
                ui.add_space(6.0);
                if at == self.careful {
                    ui.label(RichText::new(text.as_str()).color(look::colour(lore::Colour::Yellow)));
                } else {
                    ui.label(text.as_str());
                }
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button(TAKE_IT_OVER).clicked() {
                self.chosen = Some(true);
            }
            if ui.button(LEAVE_IT).clicked() {
                self.chosen = Some(false);
            }
        });
    }
}

struct CarriedApp {
    page: CarriedFolder,
    answer: std::sync::Arc<std::sync::Mutex<Option<bool>>>,
}

impl eframe::App for CarriedApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.page.ui(ui));
        if let Some(chosen) = self.page.chosen.take() {
            if let Ok(mut answer) = self.answer.lock() {
                *answer = Some(chosen);
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Asks in a window of its own whether to take a data folder another account made over ([`CarriedFolder`]): true for
/// yes (the window closed is a no).
pub fn take_folder_over(title: &str, paragraphs: &[&str], careful: usize) -> Result<bool, String> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = answer.clone();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_icon(crate::window_icon()).with_inner_size([820.0, 460.0]),
        ..eframe::NativeOptions::default()
    };
    let page = CarriedFolder::new(title, paragraphs, careful);
    eframe::run_native("Huragok carried folder", native, Box::new(move |_| Ok(Box::new(CarriedApp { page, answer: kept }))))
        .map_err(|error| format!("the window couldn't open: {error}"))?;
    let chosen = answer.lock().map(|mut answer| answer.take()).unwrap_or(None);
    Ok(chosen.unwrap_or(false))
}

/// Asks in a window of its own: the choice, or `None` for "not now" (or the window closed).
pub fn ask(places: Places) -> Result<Option<Choice>, String> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = answer.clone();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Huragok: the first start").with_icon(crate::window_icon()).with_inner_size([760.0, 460.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native("Huragok first start", native, Box::new(move |_| Ok(Box::new(App { page: FirstLaunch::new(places), answer: kept }))))
        .map_err(|error| format!("the window couldn't open: {error}"))?;
    let chosen = answer.lock().map(|mut answer| answer.take()).unwrap_or(None);
    Ok(chosen.flatten())
}

/// What the first start found of the Python Huragok, and what taking over from it would do (D25), as the takeover's
/// look at it says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// What was found, in one line: its version, folder, servers, whether it runs.
    pub found: String,
    /// What taking over would do, in order.
    pub steps: Vec<String>,
    /// Worth knowing.
    pub notes: Vec<String>,
    /// Why it can't be taken over now.
    pub refused: Option<String>,
    /// A takeover from it stopped half way: finish it, or undo it.
    pub resume: bool,
    /// How to go back, once it's done.
    pub going_back: Vec<String>,
    /// This Huragok has a database of its own: the question it answers, merge or set aside (D49). Never decided for
    /// the host: the offer's take-over buttons are those two.
    pub asks: Option<String>,
    /// Merging, and this Huragok has Discord tickets of its own: the Python bot's Discord records stay out unless the
    /// host says yes to this twice (D26's pattern; decided 2026-12-03).
    pub discord_asks: Option<String>,
}

/// The host's answer to the offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Take over (or finish the takeover that stopped).
    TakeOver,
    /// Take over, the Python Huragok's export merged into this Huragok's database of its own (D49); with `discord`,
    /// the Python bot's Discord records come too (said yes to twice).
    Merge {
        /// The Python bot's Discord records come too.
        discord: bool,
    },
    /// Take over, this Huragok's database of its own set aside (kept, renamed) and the export made the database (D49).
    SetAside,
    /// Undo the takeover that stopped half way: the servers back to the Python Huragok.
    Undo,
    /// Not now: the Python Huragok goes on as it is.
    NotNow,
}

/// The offer, as a page: testable apart from its window. Nothing is done without the host's yes.
pub struct TakeoverOffer {
    found: Found,
    /// The answer, once given.
    pub chosen: Option<Answer>,
    /// The two questions for the Python bot's Discord records (D26's pattern): 0 not asked, 1 and 2 asked, 3 said yes
    /// to twice.
    discord_step: u8,
}

impl TakeoverOffer {
    /// The offer for what was found.
    pub fn new(found: Found) -> TakeoverOffer {
        TakeoverOffer { found: clean_found(found), chosen: None, discord_step: 0 }
    }

    /// Merging, the Python bot's Discord records stay out unless the host says yes twice (D26's pattern, as the
    /// import asks it; decided 2026-12-03).
    fn discord(&mut self, ui: &mut egui::Ui) {
        let Some(question) = self.found.discord_asks.clone() else { return };
        let yellow = look::colour(lore::Colour::Yellow);
        ui.add_space(4.0);
        match self.discord_step {
            0 => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Merging, the Python bot's Discord records stay out: this Huragok has Discord tickets of its own.");
                    if ui.button("Bring them in too…").clicked() {
                        self.discord_step = 1;
                    }
                });
            }
            1 | 2 => {
                let (said, yes, colour) = if self.discord_step == 1 {
                    (question, "Yes", yellow)
                } else {
                    (
                        "Sure? Two bots' tickets under one bot can't be told apart again, and nothing undoes it by itself.".to_string(),
                        "Yes, bring them in",
                        look::colour(lore::Colour::Red),
                    )
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(said).color(colour));
                    if ui.button(yes).clicked() {
                        self.discord_step += 1;
                    }
                    if ui.button("No").clicked() {
                        self.discord_step = 0;
                    }
                });
            }
            _ => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Merging, the Python bot's Discord records come too.").color(yellow));
                    if ui.button("Leave them out").clicked() {
                        self.discord_step = 0;
                    }
                });
            }
        }
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let found = &self.found;
        ui.heading(if found.resume { "Huragok: a takeover stopped half way" } else { "Huragok: the Python Huragok is here" });
        ui.add_space(6.0);
        ui.label(RichText::new(found.found.as_str()).strong());
        ui.add_space(6.0);
        if found.resume {
            ui.label("Taking over from it stopped before it was done. Until it's finished or undone, neither Huragok looks after the servers by itself (they keep running).");
        } else if found.refused.is_none() {
            ui.label("This Huragok can take over from it: its records become this one's and its servers are looked after from here, without stopping them. Taking over would:");
        }
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            for (number, step) in found.steps.iter().enumerate() {
                ui.label(format!("{}. {step}", number + 1));
            }
            for note in &found.notes {
                ui.label(RichText::new(note.as_str()).color(look::DIM));
            }
        });
        if let Some(why) = &found.refused {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("It can't be taken over now: {why}")).color(look::colour(lore::Colour::Yellow)));
        }
        let asks = found.asks.is_some() && found.refused.is_none();
        if let Some(question) = found.asks.as_ref().filter(|_| asks) {
            ui.add_space(6.0);
            ui.label(RichText::new(question.as_str()).color(look::colour(lore::Colour::Yellow)));
        }
        let resume = found.resume;
        if asks {
            self.discord(ui);
        }
        let found = &self.found;
        let discord = self.discord_step >= 3;
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if asks {
                // Its own database: the host's choice, never made for them (D49)
                let verb = if resume { "Finish" } else { "Take over" };
                if ui.button(format!("{verb}, merging the export into this Huragok's database")).clicked() {
                    self.chosen = Some(Answer::Merge { discord });
                }
                if ui.button(format!("{verb}, setting this Huragok's database aside")).clicked() {
                    self.chosen = Some(Answer::SetAside);
                }
                if found.resume && ui.button("Undo it: give the servers back to the Python Huragok").clicked() {
                    self.chosen = Some(Answer::Undo);
                }
            } else if found.resume {
                if ui.button("Finish taking over").clicked() {
                    self.chosen = Some(Answer::TakeOver);
                }
                if ui.button("Undo it: give the servers back to the Python Huragok").clicked() {
                    self.chosen = Some(Answer::Undo);
                }
            } else if found.refused.is_none() && ui.button("Take over").clicked() {
                self.chosen = Some(Answer::TakeOver);
            }
            if ui.button("Not now").clicked() {
                self.chosen = Some(Answer::NotNow);
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Either way, `huragok takeover --check` shows this again, `huragok takeover` takes over, `huragok takeover --undo` goes back.").color(look::DIM));
    }
}

fn clean_found(found: Found) -> Found {
    let clean = |text: &str| crate::clean::clean(text).into_owned();
    Found {
        found: clean(&found.found),
        steps: found.steps.iter().map(|s| clean(s)).collect(),
        notes: found.notes.iter().map(|s| clean(s)).collect(),
        refused: found.refused.as_deref().map(clean),
        resume: found.resume,
        going_back: found.going_back.iter().map(|s| clean(s)).collect(),
        asks: found.asks.as_deref().map(clean),
        discord_asks: found.discord_asks.as_deref().map(clean),
    }
}

struct OfferApp {
    page: TakeoverOffer,
    answer: std::sync::Arc<std::sync::Mutex<Option<Answer>>>,
}

impl eframe::App for OfferApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.page.ui(ui));
        if let Some(chosen) = self.page.chosen.take() {
            if let Ok(mut answer) = self.answer.lock() {
                *answer = Some(chosen);
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Offers to take over from the Python Huragok, in a window of its own: the answer (the window closed is "not now").
pub fn offer_takeover(found: Found) -> Result<Answer, String> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = answer.clone();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Huragok: taking over from the Python Huragok").with_icon(crate::window_icon()).with_inner_size([860.0, 520.0]),
        ..eframe::NativeOptions::default()
    };
    let page = TakeoverOffer::new(found);
    eframe::run_native("Huragok takeover", native, Box::new(move |_| Ok(Box::new(OfferApp { page, answer: kept }))))
        .map_err(|error| format!("the window couldn't open: {error}"))?;
    let chosen = answer.lock().map(|mut answer| answer.take()).unwrap_or(None);
    Ok(chosen.unwrap_or(Answer::NotNow))
}

/// A line of a long piece of work (the takeover), as it comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A line said.
    Said(String),
    /// It ended: how (`Ok` with its last words, `Err` with why).
    Done(Result<String, String>),
}

/// A long piece of work's lines as they come, then how it ended, and a button to close: testable apart from its
/// window.
pub struct Progress {
    title: String,
    lines: Vec<String>,
    ended: Option<Result<String, String>>,
    after: Vec<String>,
    /// The host closed it, once it ended.
    pub closed: bool,
}

impl Progress {
    /// The page, with `after`: what to say once it worked (how to go back).
    pub fn new(title: &str, after: Vec<String>) -> Progress {
        Progress { title: title.into(), lines: Vec::new(), ended: None, after, closed: false }
    }

    /// Takes a step in.
    pub fn take(&mut self, step: Step) {
        match step {
            Step::Said(line) => self.lines.push(crate::clean::clean(&line).into_owned()),
            Step::Done(result) => self.ended = Some(result.map(|s| crate::clean::clean(&s).into_owned()).map_err(|s| crate::clean::clean(&s).into_owned())),
        }
    }

    /// Draws it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.title.as_str());
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(300.0).stick_to_bottom(true).show(ui, |ui| {
            for line in &self.lines {
                ui.label(line.as_str());
            }
        });
        ui.add_space(8.0);
        match &self.ended {
            None => {
                ui.label(RichText::new("Working: the servers keep running throughout. Don't close this until it's done.").color(look::DIM));
            }
            Some(Ok(said)) => {
                ui.label(RichText::new(said.as_str()).color(look::colour(lore::Colour::Green)));
                for line in &self.after {
                    ui.label(RichText::new(line.as_str()).color(look::DIM));
                }
                if ui.button("Close").clicked() {
                    self.closed = true;
                }
            }
            Some(Err(why)) => {
                ui.label(RichText::new(why.as_str()).color(look::colour(lore::Colour::Red)));
                if ui.button("Close").clicked() {
                    self.closed = true;
                }
            }
        }
    }
}

struct ProgressApp {
    page: Progress,
    steps: std::sync::mpsc::Receiver<Step>,
}

impl eframe::App for ProgressApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(step) = self.steps.try_recv() {
            self.page.take(step);
        }
        egui::CentralPanel::default().show(ui, |ui| self.page.ui(ui));
        if self.page.closed {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    }
}

/// Shows a long piece of work's lines in a window of its own until it ends and the host closes it. The work goes on
/// whether or not the window is open: closing it early only stops the showing.
pub fn progress(title: &str, after: Vec<String>, steps: std::sync::mpsc::Receiver<Step>) -> Result<(), String> {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_icon(crate::window_icon()).with_inner_size([860.0, 480.0]),
        ..eframe::NativeOptions::default()
    };
    let page = Progress::new(title, after);
    eframe::run_native("Huragok progress", native, Box::new(move |_| Ok(Box::new(ProgressApp { page, steps }))))
        .map_err(|error| format!("the window couldn't open: {error}"))
}
