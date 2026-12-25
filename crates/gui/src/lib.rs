// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's window (D10, 04): a window onto the running service, never the service itself. Closing it leaves
//! Huragok running; only "Stop Huragok" stops it, and its servers keep running even then (A1). Opening it starts the
//! service if it isn't running. One window per data folder: opening a second brings the first forward.
//!
//! Every page has the same shape:
//!
//! ```text
//!   [^_^] SUPERINTENDENT · KEEP IT CLEAN! · 2 of 2 servers up, 14 players on      the mood line
//!   SUPT Servers   VRGL Players   VRGL Moderation   HRGK Discord   HRGK Huragok     the pages, by part
//!   ───────────────────────────────────────────────────────────────────────────
//!   one scrollable list: a row a server, a player, a ban; a click opens it in place
//!   ───────────────────────────────────────────────────────────────────────────
//!   the log panel: this page's part (or everything), by server; a server's console
//! ```
//!
//! What the window shows comes from the service over the local connection (`service::feed`): a snapshot of the
//! servers, who's on and what's in force; the events as they're written; the chosen server's console. Everything it
//! does goes through the same requests the `huragok` commands send. Text from players and servers is cleaned before
//! it reaches the screen ([`clean`]), and nothing secret is ever sent to it.

#![warn(missing_docs)]

pub mod alerts;
pub mod art;
pub mod boot;
pub mod clean;
pub mod editors;
pub mod face;
pub mod first;
pub mod link;
pub mod look;
pub mod model;
pub mod names;
pub mod overlays;
pub mod sound;
pub mod theme;
mod chrome;
mod keeping;
mod pages;

/// Said where the bot's token is given (the window's Discord page, `huragok discord token`): each Huragok its own bot
/// (D6), as two on one token would each answer every command and post everything twice (decided 2026-12-22: several
/// portable installs side by side).
pub const BOT_OF_ITS_OWN: &str = "Each Huragok needs a bot of its own: two Huragoks (two portable folders, say) given one bot's token would both answer every command and post everything twice. Make a new application in the Developer Portal for each.";
mod rows;
mod rules_editor;

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};

use eframe::egui::{self, Color32, Key, Modifiers, RichText, Ui};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lore::{Page, Part};
use service::DataFolder;
use service::feed::{Moderation, Seen};
use service::ipc::{self, Reply, Request};

use crate::alerts::{Alerts, Happening, Kind, Toast, Watch};
use crate::face::Reactions;
use crate::link::{Connection, Link, ServiceLink, Starter};
use crate::model::Model;
use crate::overlays::Overlay;
use crate::theme::{Happened, Theme};

/// The file in the data folder whose lock says a window is open for it.
pub const WINDOW_LOCK: &str = "window.lock";

/// A page's name, as `huragok gui --page` takes it.
pub fn page_named(name: &str) -> Option<Page> {
    Page::ALL.into_iter().find(|page| page_word(*page).eq_ignore_ascii_case(name.trim()))
}

/// A page's word: `servers`, `players`, `moderation`, `discord`, `huragok`.
pub const fn page_word(page: Page) -> &'static str {
    match page {
        Page::Servers => "servers",
        Page::Players => "players",
        Page::Moderation => "moderation",
        Page::Discord => "discord",
        Page::Huragok => "huragok",
    }
}

/// A page's title.
pub const fn page_title(page: Page) -> &'static str {
    match page {
        Page::Servers => "Servers",
        Page::Players => "Players",
        Page::Moderation => "Moderation",
        Page::Discord => "Discord",
        Page::Huragok => "Huragok",
    }
}

/// What the window says when the Huragok running is newer than it reads (decided 22 December 2026).
pub const OLDER: &str = "This window is older than Huragok: open it again.";

/// How long a player's card the service refused waits before it's asked for again (seconds).
const CARD_AGAIN: f64 = 5.0;

/// What a request was for, so its answer lands in the right place.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// A server's start, stop, restart or cancel: the server's id.
    Server(i64),
    /// Something done to a player: their player ID.
    Player(String),
    /// Players seen, for this search.
    Find(String),
    /// The moderation lists.
    Moderation,
    /// Something in force lifted: its key.
    Lift(String),
    /// The Discord bot's view.
    Discord,
    /// Something done to the bot (a claim code, its token, on or off).
    DiscordDone,
    /// Stop Huragok.
    Stop,
    /// An edit: the key its answer shows under.
    Edit(String),
    /// An edit whose own answer, when it's done, empties what was typed for it (only its own: another edit's answer
    /// under the same key never closes a form or empties a field, G7): the key, and what it empties.
    Typed(String, editors::Typed),
    /// What's kept on a player: their player ID.
    Card(String),
    /// Huragok's own settings.
    Settings,
    /// Every command with who may use it (D45).
    Commands,
    /// Export, import, clean up.
    Keep(keeping::Asked),
    /// Huragok's own update: looked for, or installed.
    Update,
    /// A `[Server]` line said on a server (its id) or every one (0): the tally.
    Say(i64),
    /// The host's own picture in a slot, as kept now: (the slot, its SHA-256).
    ArtGet(String, String),
    /// The host's own sound in a slot, as kept now: (the slot, its SHA-256).
    SoundGet(String, String),
    /// How the window's boot plays (L2).
    Boot,
    /// The start-up check's facts (L2).
    Clearance,
    /// `window.boot` set from the palette: to what.
    BootSet(service::clearance::Mode),
    /// The event rules (E9 stage 6): the list, or an editor's request (`true`: its answer is said).
    Rules(bool),
}

/// The self-test as the Huragok page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SelfTest {
    /// Not run from this window.
    #[default]
    NotRun,
    /// Running.
    Running,
    /// Done: whether nothing failed, and its last lines (the summary and where the report is).
    Done(bool, String),
}

/// A server action waiting for "yes" (it cuts the game short for players on).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Confirm {
    server: i64,
    request: Request,
    question: String,
}

/// The window: what it knows, and what's open on each page.
pub struct Gui {
    link: Box<dyn Link>,
    model: Model,
    page: Page,
    data: String,
    /// The data folder as named (`--data`, or the one this program's place gives), which the commands run apart (the
    /// self-test, a report) are given: the self-test looks for the entry named after it, as `huragok autostart --data`
    /// names it, never after where its pointer leads (K2, 23 December 2026). `data` unless set.
    named: String,
    zone: TimeZone,
    asked: HashMap<u64, Asked>,
    /// The service is started once, as the window opens, if it isn't running.
    auto_start: bool,
    accent_for: Option<Page>,
    // The log panel
    log_everything: bool,
    log_server: Option<i64>,
    log_events: bool,
    // Servers
    server_open: Option<i64>,
    /// The every-server row is open.
    every_open: bool,
    /// A server to open once the servers are known (`huragok gui --server`).
    open_named: Option<String>,
    reason: String,
    /// What was open on the Servers page as its Reason was typed (the every-server row, a server): another opened, the
    /// Reason starts empty (decided 22 December 2026).
    reason_for: (bool, Option<i64>),
    confirm: Option<Confirm>,
    server_said: HashMap<i64, (bool, String)>,
    // Players
    search: String,
    searched: Option<String>,
    search_changed: f64,
    seen: Vec<Seen>,
    next_find: f64,
    player_open: Option<String>,
    player_reason: String,
    player_time: String,
    /// What the dossier's Mute silences (P15): `""` both, `voice`, `text`; and whether it's a shadow mute.
    player_mute: String,
    player_shadow: bool,
    /// Whose card the Reason, Time, Mute silences and Shadow were set on: another player's opened, they start afresh
    /// (decided 22 December 2026: a Shadow ticked for one made the next one's Mute a shadow mute, a 7d left
    /// from a kick made the next one's Ban a 7-day kick).
    player_fields_for: Option<String>,
    player_said: HashMap<String, (bool, String)>,
    // Moderation
    moderation: Option<Moderation>,
    /// Every command with who may use it, read with the Moderation page's lists.
    commands: Vec<ipc::CommandRow>,
    /// The event rules as they are, read with the Moderation page's lists (E9 stage 6).
    event_rules: Option<vergil::RulesView>,
    /// The event rules' editor.
    rules: rules_editor::Editing,
    next_moderation: f64,
    lift_said: HashMap<String, (bool, String)>,
    /// The Moderation page's VPN box (P12, P13): an address or range, and a note.
    vpn_address: String,
    vpn_note: String,
    show_words: Option<i64>,
    // Discord
    discord: Option<ipc::DiscordView>,
    next_discord: f64,
    /// The token as it's typed (sent once, then cleared).
    discord_token: String,
    discord_said: Option<(bool, String)>,
    // Huragok
    confirm_stop: bool,
    stop_said: Option<(bool, String)>,
    /// What the last look for an update, or install, said.
    update_said: Option<(bool, String)>,
    /// The self-test (`huragok selftest`), run by the program apart from the window: what it said once it's done.
    selftest: std::sync::Arc<std::sync::Mutex<SelfTest>>,
    /// The editors' state.
    edit: editors::Editing,
    /// Export, import, clean up and the report.
    keep: keeping::Keeping,
    // The look (L1)
    /// The theme the window wears.
    theme: &'static Theme,
    /// The theme's fonts are set.
    themed: bool,
    /// The face's live reactions.
    face: Reactions,
    /// What's been read of what came in.
    watch: Watch,
    /// The alert level's counts, the toasts and the banner.
    alerts: Alerts,
    /// Players' IPs shown: for this window's life only, hidden again as it next opens (P30).
    ips_shown: bool,
    /// The palette, the go-to list or the field manual, if one is open.
    overlay: Option<Overlay>,
    /// A server row to bring into view (opened from a key, the go-to list or the palette).
    scroll_to: Option<i64>,
    /// About to be brought into view on the Huragok page.
    scroll_about: bool,
    /// The crates' licence texts, while they're open in About (decided 4 December 2026).
    licence_texts: Option<pages::LicenceTexts>,
    /// What's typed to say on a server (its id) or every server (0).
    say: HashMap<i64, String>,
    /// Players on each server a minute, the last 16 minutes this window saw: (the minute, the most on in it).
    busy: HashMap<i64, Vec<(i64, u32)>>,
    /// The window's clock this frame (seconds).
    now: f64,
    /// The host's own pictures in the window now, by slot: their SHA-256 (asked for, or drawn).
    art_have: HashMap<String, String>,
    /// Pictures that came, to be made textures: (slot, the picture).
    art_came: Vec<(String, image::RgbaImage)>,
    /// What's typed as each slot's file.
    art_paths: HashMap<String, String>,
    /// The boot as the window opens (L2).
    opening: boot::Opening,
    /// The alert sound's player (silent unless the program's window asks for the system's).
    sounds: sound::Sounds,
    /// The host's own alert sound, as kept now: (its SHA-256, the WAV), in place of Huragok's own.
    own_sound: Option<(String, Vec<u8>)>,
    /// Huragok's settings were asked for since the service came up (`window.sound` is known on every page).
    settings_asked: bool,
}

impl Gui {
    /// A window on `link`, opening on `page`, for the data folder `data` (said when the service isn't running).
    pub fn new(link: Box<dyn Link>, page: Page, data: &str) -> Gui {
        Gui {
            link,
            model: Model::default(),
            page,
            data: data.to_string(),
            named: data.to_string(),
            zone: TimeZone::try_system().unwrap_or(TimeZone::UTC),
            asked: HashMap::new(),
            auto_start: true,
            accent_for: None,
            log_everything: false,
            log_server: None,
            log_events: false,
            server_open: None,
            every_open: false,
            open_named: None,
            reason: String::new(),
            reason_for: (false, None),
            confirm: None,
            server_said: HashMap::new(),
            search: String::new(),
            searched: None,
            search_changed: 0.0,
            seen: Vec::new(),
            next_find: 0.0,
            player_open: None,
            player_reason: String::new(),
            player_time: String::new(),
            player_mute: String::new(),
            player_shadow: false,
            player_fields_for: None,
            player_said: HashMap::new(),
            moderation: None,
            commands: Vec::new(),
            event_rules: None,
            rules: rules_editor::Editing::default(),
            next_moderation: 0.0,
            lift_said: HashMap::new(),
            vpn_address: String::new(),
            vpn_note: String::new(),
            show_words: None,
            discord: None,
            next_discord: 0.0,
            discord_token: String::new(),
            discord_said: None,
            confirm_stop: false,
            stop_said: None,
            update_said: None,
            selftest: Default::default(),
            edit: editors::Editing::default(),
            keep: keeping::Keeping::default(),
            theme: theme::current(),
            themed: false,
            face: Reactions::default(),
            watch: Watch::default(),
            alerts: Alerts::default(),
            ips_shown: false,
            overlay: None,
            scroll_to: None,
            scroll_about: false,
            licence_texts: None,
            say: HashMap::new(),
            busy: HashMap::new(),
            now: 0.0,
            art_have: HashMap::new(),
            art_came: Vec::new(),
            art_paths: HashMap::new(),
            opening: boot::Opening::default(),
            sounds: sound::Sounds::silent(),
            own_sound: None,
            settings_asked: false,
        }
    }

    /// The alert sound played by `sounds` (the program's window: the system's own player; a test's: a stand-in).
    pub fn set_sounds(&mut self, sounds: sound::Sounds) {
        self.sounds = sounds;
    }

    /// Plays the boot as the window next draws (L2): the full one until the service says otherwise (`window.boot`, and
    /// the very first start's), `machine` the computer's name on its board. The program's window does; a test's only
    /// when it asks.
    pub fn play_boot(&mut self, machine: &str) {
        self.opening.want(machine);
    }

    /// The boot playing, if one is.
    pub fn booting(&self) -> Option<&boot::Boot> {
        self.opening.boot.as_ref()
    }

    /// The service's word on the boot (`window.boot`, and when the full boot first played here), once it came.
    pub fn boot_view(&self) -> Option<&service::clearance::BootView> {
        self.opening.view.as_ref()
    }

    /// `window.boot` as the window knows it: the Huragok page's settings, else the service's word as it opened, else
    /// its default (full).
    fn boot_setting(&self) -> service::clearance::Mode {
        let shown = self.edit.settings.iter().find(|s| s.key == "window.boot").map(|s| s.value.clone());
        let word = shown.or_else(|| self.opening.view.as_ref().map(|view| view.mode.clone())).unwrap_or_default();
        service::clearance::Mode::named(&word).unwrap_or_default()
    }

    /// The boot is over at `now` (it ended, was skipped, or is off): what came while it played shows from now.
    fn boot_over(&mut self, now: f64) {
        if self.opening.boot.take().is_some() {
            self.alerts.hold_until(now);
            self.face.hold_until(now);
        }
    }

    /// Whether players' IPs are shown (P30: hidden as the window opens; shown, they stay so until it closes).
    pub fn ips_shown(&self) -> bool {
        self.ips_shown
    }

    /// What the face shows now, if a reaction holds it: its words.
    pub fn reacting(&self, now: f64) -> Option<String> {
        self.face.holding(now).map(|s| s.what.clone())
    }

    /// The alerts: unseen counts, toasts, the banner.
    pub fn alerts(&self) -> &Alerts {
        &self.alerts
    }

    /// Opens a server on the Servers page, as a click on its row does: its console below, its alerts seen.
    pub fn open_server_id(&mut self, id: i64) {
        self.page = Page::Servers;
        self.server_open = Some(id);
        self.log_events = false;
        self.confirm = None;
        self.alerts.seen(id);
        self.scroll_to = Some(id);
    }

    /// The servers as the snapshot has them (none while the service doesn't answer).
    fn rows(&self) -> Vec<service::ipc::Row> {
        self.model.snapshot.as_ref().filter(|_| self.model.up()).map(|s| s.status.rows.clone()).unwrap_or_default()
    }

    /// Text that may hold an address, as shown: masked while IPs are hidden.
    fn shown<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        if self.ips_shown { std::borrow::Cow::Borrowed(text) } else { clean::mask_ips(text) }
    }

    /// Sounds are on (`window.sound`, on unless the host turned it off).
    fn sounds_on(&self) -> bool {
        self.edit.settings.iter().find(|s| s.key == "window.sound").is_none_or(|s| s.value != "false")
    }

    /// The page shown.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Shows another page.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
    }

    /// What the window knows.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Opens the server named `name` (its name or slug) on the Servers page once the servers are known: its
    /// console in the panel.
    pub fn open_server(&mut self, name: &str) {
        self.page = Page::Servers;
        self.open_named = Some(name.trim().to_lowercase());
    }

    /// Whether the service is started by itself as the window opens, if it isn't running (on by default).
    pub fn set_auto_start(&mut self, on: bool) {
        self.auto_start = on;
    }

    fn ask(&mut self, request: Request, asked: Asked) {
        let ticket = self.link.ask(request);
        self.asked.insert(ticket, asked);
    }

    /// Whether a request of this kind is on its way, its answer not in yet: its button waits, so a second click never
    /// does it twice (the audit of 7 December 2026, G6).
    fn waiting(&self, asked: &Asked) -> bool {
        self.asked.values().any(|waiting| waiting == asked)
    }

    /// A time of day on this computer's clock, from seconds since 1970.
    fn clock(&self, seconds: i64) -> String {
        match Timestamp::from_second(seconds) {
            Ok(at) => {
                let local = self.zone.to_datetime(at);
                format!("{:02}:{:02}:{:02}", local.hour(), local.minute(), local.second())
            }
            Err(_) => "--:--:--".into(),
        }
    }

    /// A day and time on this computer's clock.
    fn when(&self, seconds: i64) -> String {
        match Timestamp::from_second(seconds) {
            Ok(at) => {
                let local = self.zone.to_datetime(at);
                format!("{:04}-{:02}-{:02} {:02}:{:02}", local.year(), local.month(), local.day(), local.hour(), local.minute())
            }
            Err(_) => "?".into(),
        }
    }

    // ---- what comes in -------------------------------------------------------------------------------------------

    /// What came in since the last frame, and what's due to be asked.
    fn pump(&mut self, ctx: &egui::Context, now: f64) {
        let was_up = self.model.up();
        let replies = self.model.take_all(self.link.poll());
        for (ticket, reply) in replies {
            if let Some(asked) = self.asked.remove(&ticket) {
                self.answered(asked, reply);
            }
        }
        if self.model.raise {
            self.model.raise = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.auto_start && self.model.connection == Connection::NotRunning {
            self.auto_start = false;
            self.link.start_service();
        }
        if matches!(self.model.connection, Connection::Up) {
            self.auto_start = false;
        }
        if self.model.up() && !was_up {
            // Back: what the pages read on request is read again
            self.next_find = 0.0;
            self.next_moderation = 0.0;
            self.next_discord = 0.0;
            self.edit.next_settings = 0.0;
            self.settings_asked = false;
            self.edit.cards.clear();
            self.edit.card_pending = None;
            self.edit.card_refused = None;
            self.searched = None;
        }
        if !self.model.up() {
            return;
        }
        self.art(ctx);
        if let (Some(name), Some(snapshot)) = (&self.open_named, &self.model.snapshot) {
            let row = snapshot.status.rows.iter().find(|row| row.name.to_lowercase() == *name || row.slug == *name);
            if let Some(row) = row {
                self.server_open = Some(row.id);
                self.log_events = false;
            }
            self.open_named = None;
        }
        match self.page {
            Page::Players => {
                let settled = now - self.search_changed >= 0.35;
                let changed = self.searched.as_deref() != Some(self.search.trim());
                if (changed && settled) || now >= self.next_find {
                    self.next_find = now + 15.0;
                    let text = self.search.trim().to_string();
                    self.searched = Some(text.clone());
                    self.ask(Request::Find { text: text.clone() }, Asked::Find(text));
                }
            }
            Page::Moderation if now >= self.next_moderation => {
                self.next_moderation = now + 5.0;
                self.ask(Request::Moderation, Asked::Moderation);
                self.ask(Request::Commands, Asked::Commands);
                self.ask(Request::EventRule { edit: vergil::RuleEdit::List }, Asked::Rules(false));
            }
            Page::Discord if now >= self.next_discord => {
                self.next_discord = now + 3.0;
                self.ask(Request::Discord, Asked::Discord);
            }
            _ => {}
        }
        // Huragok's settings: read again often on the Huragok page, and now and then on every other (window.sound)
        if now >= self.edit.next_settings || !self.settings_asked {
            self.settings_asked = true;
            self.edit.next_settings = now + if self.page == Page::Huragok { 10.0 } else { 60.0 };
            self.ask(Request::Settings, Asked::Settings);
        }
        // What's kept on the player open, read once as they're opened (and after each edit); one refused, again a few
        // seconds later
        if self.page == Page::Players
            && let Some(id) = self.player_open.clone()
            && !self.edit.cards.contains_key(&id)
            && self.edit.card_pending.as_deref() != Some(id.as_str())
            && self.edit.card_refused.as_ref().is_none_or(|(refused, again)| *refused != id || now >= *again)
        {
            self.edit.card_pending = Some(id.clone());
            self.ask(Request::Player { player: id.clone() }, Asked::Card(id));
        }
    }

    /// An answer, where it belongs.
    fn answered(&mut self, asked: Asked, reply: Result<Reply, String>) {
        let said = |reply: &Result<Reply, String>| match reply {
            Ok(reply) => {
                let text = if reply.answers.is_empty() {
                    reply.message.clone()
                } else {
                    reply.answers.iter().map(|a| format!("{}: {}", a.server, a.message)).collect::<Vec<_>>().join("\n")
                };
                (reply.ok, text)
            }
            Err(why) => (false, why.clone()),
        };
        match asked {
            Asked::Server(id) => {
                let (ok, text) = said(&reply);
                // A toast too: the answer may come while its row is out of sight (the palette, keys)
                let name = if id == pages::EVERY {
                    "Every server".to_string()
                } else {
                    self.rows().into_iter().find(|r| r.id == id).map(|r| r.name).unwrap_or_default()
                };
                let colour = if ok { lore::Colour::Cyan } else { lore::Colour::Red };
                let face = if ok { lore::Face::Neutral } else { lore::Face::Sad };
                let toast = Toast { face, notice: "", title: name, text: text.lines().next().unwrap_or("").to_string(), colour, born: self.now, life: self.theme.time.toast };
                self.alerts.toast(self.theme, toast);
                self.server_said.insert(id, (ok, text));
            }
            Asked::Player(id) => {
                self.player_said.insert(id, said(&reply));
                self.next_find = 0.0; // what changed shows
            }
            Asked::Find(text) => {
                if let Ok(reply) = reply
                    && self.searched.as_deref() == Some(text.as_str())
                {
                    self.seen = reply.seen;
                }
            }
            Asked::Moderation => {
                if let Ok(Reply { moderation: Some(moderation), .. }) = reply {
                    self.moderation = Some(moderation);
                }
            }
            Asked::Commands => {
                if let Ok(Reply { ok: true, commands, .. }) = reply {
                    self.commands = commands;
                }
            }
            Asked::Rules(edit) => {
                let (ok, text) = said(&reply);
                if let Ok(Reply { event_rules: Some(answer), .. }) = reply {
                    if let Some(view) = answer.view {
                        self.event_rules = Some(view);
                    }
                    if edit && answer.tried.is_some() {
                        self.rules.tried = answer.tried;
                    }
                    if edit && answer.ok && answer.saved.is_some() {
                        self.rules.draft = None; // saved: the form closes
                    }
                }
                if edit && !text.is_empty() {
                    self.edit.said.insert(rules_editor::KEY.to_owned(), (ok, text));
                }
                if edit {
                    self.next_moderation = 0.0;
                }
            }
            Asked::Lift(key) => {
                self.lift_said.insert(key, said(&reply));
                self.next_moderation = 0.0;
            }
            Asked::Discord => {
                if let Ok(Reply { discord: Some(view), .. }) = reply {
                    self.discord = Some(view);
                }
            }
            Asked::DiscordDone => {
                self.discord_said = Some(said(&reply));
                self.next_discord = 0.0;
            }
            Asked::Stop => self.stop_said = Some(said(&reply)),
            Asked::Say(id) => {
                let (ok, text) = said(&reply);
                let title = if id == pages::EVERY {
                    "Every server · said".to_string()
                } else {
                    let name = self.rows().into_iter().find(|r| r.id == id).map(|r| r.name).unwrap_or_default();
                    format!("{name} · said")
                };
                let now = self.now;
                let life = self.theme.time.toast;
                let colour = if ok { lore::Colour::Green } else { lore::Colour::Red };
                let face = if ok { lore::Face::Happy } else { lore::Face::Sad };
                self.alerts.toast(self.theme, Toast { face, notice: "", title, text: text.lines().last().unwrap_or("").to_string(), colour, born: now, life });
                self.server_said.insert(id, (ok, text));
            }
            Asked::Update => self.update_said = Some(said(&reply)),
            Asked::Typed(key, typed) => {
                if matches!(&reply, Ok(reply) if reply.ok) {
                    self.edit.done_with(typed);
                }
                self.answered(Asked::Edit(key), reply);
            }
            Asked::Edit(key) => {
                let (ok, text) = said(&reply);
                if ok && let Some(setting) = key.strip_prefix("setting:") {
                    self.edit.typed.remove(setting);
                }
                if let Some(player) = key.strip_prefix("player:") {
                    self.edit.cards.remove(player); // read again, as it is now
                }
                self.edit.said.insert(key, (ok, text));
                // What the edit changed shows
                self.next_moderation = 0.0;
                self.next_discord = 0.0;
                self.edit.next_settings = 0.0;
                self.next_find = 0.0;
            }
            Asked::Card(id) => {
                if self.edit.card_pending.as_deref() == Some(id.as_str()) {
                    self.edit.card_pending = None;
                }
                match reply {
                    Ok(Reply { player: Some(card), .. }) => {
                        self.edit.card_refused = None;
                        self.edit.cards.insert(id, card);
                    }
                    Ok(reply) => {
                        self.edit.card_refused = Some((id.clone(), self.now + CARD_AGAIN));
                        self.edit.said.insert(format!("player:{id}"), (false, reply.message));
                    }
                    Err(why) => {
                        self.edit.card_refused = Some((id.clone(), self.now + CARD_AGAIN));
                        self.edit.said.insert(format!("player:{id}"), (false, why));
                    }
                }
            }
            Asked::Settings => {
                if let Ok(reply) = reply
                    && reply.ok
                {
                    self.edit.settings = reply.settings;
                }
            }
            Asked::Keep(what) => keeping::answered(self, what, reply),
            Asked::Boot => boot::answered_view(self, reply),
            Asked::Clearance => boot::answered_facts(self, reply),
            Asked::BootSet(mode) => {
                let (ok, text) = said(&reply);
                if ok {
                    // Known at once wherever it shows (the palette, the Huragok page)
                    if let Some(setting) = self.edit.settings.iter_mut().find(|s| s.key == "window.boot") {
                        setting.value = mode.word().into();
                        setting.set = mode != service::clearance::Mode::Full;
                    }
                    if let Some(view) = &mut self.opening.view {
                        view.mode = mode.word().into();
                    }
                    self.edit.next_settings = 0.0;
                }
                let colour = if ok { lore::Colour::Violet } else { lore::Colour::Red };
                let toast = Toast { face: lore::Face::Neutral, notice: "", title: "The window's boot".into(), text, colour, born: self.now, life: self.theme.time.toast };
                self.alerts.toast(self.theme, toast);
            }
            Asked::SoundGet(slot, sha) => {
                use base64::Engine;
                // WAV alone plays alike everywhere (the store refuses any other); anything else, Huragok's own plays
                let wav = match reply {
                    Ok(Reply { art_file: Some(file), .. }) if file.sha256 == sha => base64::engine::general_purpose::STANDARD.decode(file.data).ok(),
                    _ => None,
                };
                match wav.filter(|wav| sound::is_wav(wav)) {
                    Some(wav) => self.own_sound = Some((sha, wav)),
                    None => {
                        self.own_sound = None;
                        self.edit.said.insert(format!("art:{slot}"), (false, "Couldn't play it: Huragok's own alert sound plays instead.".into()));
                    }
                }
            }
            Asked::ArtGet(slot, sha) => {
                use base64::Engine;
                let picture = match reply {
                    Ok(Reply { art_file: Some(file), .. }) if file.sha256 == sha => base64::engine::general_purpose::STANDARD
                        .decode(file.data)
                        .map_err(|error| error.to_string())
                        .and_then(|bytes| art::decode(&bytes)),
                    Ok(reply) => Err(reply.message),
                    Err(why) => Err(why),
                };
                match picture {
                    Ok(picture) => self.art_came.push((slot, picture)),
                    Err(why) => {
                        self.edit.said.insert(format!("art:{slot}"), (false, format!("Couldn't show it: {why}")));
                    }
                }
            }
        }
    }

    /// The host's own pictures (D40, P43): each slot the snapshot says has one is asked for once (again when it
    /// changes), made a texture as it comes, and taken off when it's gone.
    fn art(&mut self, ctx: &egui::Context) {
        let side = ctx.input(|input| input.max_texture_side);
        for (slot, picture) in std::mem::take(&mut self.art_came) {
            let texture = ctx.load_texture(format!("host-{slot}"), art::fit(picture, side), egui::TextureOptions::LINEAR);
            art::set_host_image(ctx, &slot, Some(texture));
        }
        // The host's own alert sound, asked for once (again when it changes)
        let sound = self.model.snapshot.as_ref().and_then(|s| s.art.iter().find(|a| a.slot == "sound.alert").map(|a| a.sha256.clone()));
        match sound {
            Some(sha) if self.art_have.get("sound.alert") != Some(&sha) => {
                self.art_have.insert("sound.alert".into(), sha.clone());
                self.ask(Request::ArtGet { slot: "sound.alert".into() }, Asked::SoundGet("sound.alert".into(), sha));
            }
            None if self.art_have.remove("sound.alert").is_some() => self.own_sound = None,
            _ => {}
        }
        let kept: Vec<(String, String)> = self
            .model
            .snapshot
            .as_ref()
            .map(|s| s.art.iter().filter(|a| a.kind == "image").map(|a| (a.slot.clone(), a.sha256.clone())).collect())
            .unwrap_or_default();
        for (slot, sha) in &kept {
            if self.art_have.get(slot) != Some(sha) {
                self.art_have.insert(slot.clone(), sha.clone());
                self.ask(Request::ArtGet { slot: slot.clone() }, Asked::ArtGet(slot.clone(), sha.clone()));
            }
        }
        let gone: Vec<String> = self.art_have.keys().filter(|slot| *slot != "sound.alert" && !kept.iter().any(|(s, _)| s == *slot)).cloned().collect();
        for slot in gone {
            self.art_have.remove(&slot);
            art::set_host_image(ctx, &slot, None);
        }
    }

    // ---- the window ----------------------------------------------------------------------------------------------

    /// The whole window, one frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ui.input(|input| input.time);
        self.now = now;
        if !self.themed {
            self.themed = true;
            ctx.set_fonts(self.theme.font_definitions(&[]));
        }
        self.pump(&ctx, now);
        self.typed_follows_whats_open();
        boot::frame(self, &ctx, now);
        self.notice(now);
        if self.accent_for != Some(self.page) {
            self.accent_for = Some(self.page);
            let (theme, accent) = (self.theme, self.theme.part(self.page.part()));
            ctx.all_styles_mut(|style| theme.style(style, accent));
        }
        self.keys(&ctx);
        let theme = self.theme;
        let fill = |colour| egui::Frame::new().fill(colour).inner_margin(egui::Margin::symmetric(theme.space.page, 2));
        let top = egui::Panel::top("mood").frame(fill(theme.panel)).show(ui, |ui| chrome::top(self, ui, now));
        let under_tabs = top.response.rect.bottom();
        egui::Panel::bottom("log")
            .frame(fill(theme.panel))
            .resizable(true)
            .default_size(theme.space.log_panel)
            .min_size(90.0)
            .show(ui, |ui| self.log_panel(ui));
        let page = egui::Frame::new().fill(theme.bg).inner_margin(egui::Margin::same(theme.space.page));
        egui::CentralPanel::default().frame(page).show(ui, |ui| match self.page {
            Page::Servers => pages::servers(self, ui),
            Page::Players => pages::players(self, ui),
            Page::Moderation => pages::moderation(self, ui),
            Page::Discord => pages::discord(self, ui),
            Page::Huragok => pages::huragok(self, ui),
        });
        if self.opening.boot.is_some() {
            // The boot over everything; what comes meanwhile waits for it to end
            boot::show(self, &ctx, now);
        } else {
            overlays::toasts(self, ui, under_tabs, now);
            overlays::show(self, ui, under_tabs);
        }
        // The console comes with the feed while a server is open on the Servers page and the panel shows it (as
        // this frame left them: a click in it counts at once)
        let console = if self.page == Page::Servers && !self.log_events { self.server_open } else { None };
        self.model.choose_console(console);
        self.link.watch_console(console);
        // Pulses, blinks and fuses move while something's on; otherwise blinks a few times a second, and uptimes and
        // "ago"s each second
        let moving = self.opening.boot.is_some() || self.face.holding(now).is_some() || self.alerts.moving(theme, now);
        let blinks = theme.face.look != theme::FaceLook::Text;
        let wait = if moving {
            theme.time.frame
        } else if blinks {
            face::until_blink(theme, now).clamp(theme.time.frame, 1.0)
        } else {
            1.0
        };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }

    /// What's typed for a player's card or on the Servers page stays theirs: another player's card opened, or another
    /// server (or the every-server row), and its fields start empty, so nothing set for one carries to the next (decided
    /// 22 December 2026; the audit of 7 December 2026's design question 1, G).
    fn typed_follows_whats_open(&mut self) {
        let open = (self.every_open, self.server_open);
        if self.reason_for != open {
            self.reason_for = open;
            self.reason.clear();
        }
        if self.player_open.is_some() && self.player_fields_for != self.player_open {
            self.player_fields_for = self.player_open.clone();
            self.player_reason.clear();
            self.player_time.clear();
            self.player_mute.clear();
            self.player_shadow = false;
        }
    }

    /// What changed in what came in: the face reacts, alerts are raised, toasts and the banner go up.
    fn notice(&mut self, now: f64) {
        let theme = self.theme;
        if !self.model.up() {
            self.face.clear();
        }
        let wall = Timestamp::now().as_second();
        for happening in self.watch.take(theme, &self.model, wall) {
            match happening {
                Happening::Join { name, server } => {
                    self.face.offer(theme, Happened::Join, format!("{name} joined {server}"), now);
                }
                Happening::Moderated { what, name, by, reason } => {
                    let verb = match what {
                        Happened::Mute => "muted",
                        Happened::Kick => "kicked",
                        _ => "banned",
                    };
                    let by = if by.is_empty() { "Vergil".to_string() } else { by };
                    let why = if reason.is_empty() { String::new() } else { format!(" ({reason})") };
                    let words = self.shown(&format!("{by} {verb} {name}{why}")).into_owned();
                    self.face.offer(theme, what, words.clone(), now);
                    let reaction = theme::reaction(what);
                    let colour = if what == Happened::Mute { lore::Colour::Cyan } else { lore::Colour::Red };
                    let title = self.shown(&format!("{by} {verb} {name}")).into_owned();
                    let toast = Toast { face: reaction.face, notice: reaction.notice, title, text: words, colour, born: now, life: theme.time.toast };
                    self.alerts.toast(theme, toast);
                }
                Happening::Call { server, name, text } => {
                    let text = self.shown(&text).into_owned();
                    self.face.offer(theme, Happened::Call, text.clone(), now);
                    self.alerts.raise(Kind::Call, server.map(|id| (id, name.as_str())), self.open_on_servers(), now);
                    let reaction = theme::reaction(Happened::Call);
                    let title = if name.is_empty() { "A call for staff".to_string() } else { format!("{name} · a call for staff") };
                    let toast = Toast { face: reaction.face, notice: reaction.notice, title, text, colour: lore::Colour::Yellow, born: now, life: theme.time.toast_alert };
                    self.alerts.toast(theme, toast);
                }
                Happening::Finding { server, name, text } => {
                    // A finding to review (D35): counted on the Moderation tab, a toast; no reaction of the face's own
                    let text = self.shown(&text).into_owned();
                    self.alerts.raise(Kind::Finding, server.map(|id| (id, name.as_str())), self.open_on_servers(), now);
                    let title = if name.is_empty() { "A finding to review".to_string() } else { format!("{name} · a finding to review") };
                    let toast = Toast { face: lore::Face::Confused, notice: "", title, text, colour: lore::Colour::Yellow, born: now, life: theme.time.toast_alert };
                    self.alerts.toast(theme, toast);
                }
                Happening::Crash { server, name, text } => self.crashed(server, name, text, false, now),
                Happening::Faulted { server, name, text } => self.crashed(server, name, text, true, now),
                Happening::RestartLoop { server, name, text } => {
                    // An alert and a toast; the banner stays the pick for a crash or FAULTED
                    let text = self.shown(&text).into_owned();
                    self.alerts.raise(Kind::RestartLoop, Some((server, name.as_str())), self.open_on_servers(), now);
                    let title = format!("{name} · keeps being restarted");
                    let toast = Toast { face: lore::Face::Confused, notice: "", title, text, colour: lore::Colour::Red, born: now, life: theme.time.toast_alert };
                    self.alerts.toast(theme, toast);
                }
            }
        }
        // The Players page counts the calls for staff on its tab: while it shows, they're seen (a call coming in then too)
        if self.page == Page::Players {
            self.alerts.seen_kind(Kind::Call);
        }
        // The Moderation page lists the findings: while it shows, those to review are seen
        if self.page == Page::Moderation {
            self.alerts.seen_kind(Kind::Finding);
        }
        if self.opening.boot.is_none() {
            self.alerts.tick(theme, now);
        }
        if self.alerts.sound_due > 0 && self.opening.boot.is_none() {
            // The alert sound: the host's own if kept, else Two lamps; once the boot has ended, if it came during it;
            // muted by window.sound; never stacked
            self.alerts.sound_due = 0;
            let on = self.sounds_on();
            let wav = self.own_sound.as_ref().map_or(theme::ALERT_SOUND.bytes, |(_, wav)| wav.as_slice());
            self.sounds.play(wav, on, now);
        }
        // Players on each server, a minute at a time, for the rows' trace
        if let Some(snapshot) = self.model.snapshot.as_ref().filter(|_| self.model.up()) {
            let minute = wall.div_euclid(60);
            for row in &snapshot.status.rows {
                let samples = self.busy.entry(row.id).or_default();
                let on = row.players.unwrap_or(0);
                match samples.last_mut() {
                    Some((at, most)) if *at == minute => *most = (*most).max(on),
                    _ => samples.push((minute, on)),
                }
                samples.retain(|(at, _)| minute - at < 16);
            }
        }
    }

    /// A server's game crashed, or it's FAULTED: an alert, a toast, and the banner unless it's the server open.
    fn crashed(&mut self, server: i64, name: String, text: String, faulted: bool, now: f64) {
        let theme = self.theme;
        let (kind, face) = if faulted { (Kind::Faulted, lore::Face::Angry) } else { (Kind::Crash, lore::Face::Sad) };
        let text = self.shown(&text).into_owned();
        let looking = self.open_on_servers();
        self.alerts.raise(kind, Some((server, name.as_str())), looking, now);
        let title = format!("{name} · {}", if faulted { "FAULTED" } else { "crashed" });
        let toast = Toast { face, notice: "", title, text: text.clone(), colour: lore::Colour::Red, born: now, life: theme.time.toast_alert };
        self.alerts.toast(theme, toast);
        if looking != Some(server) {
            self.alerts.banner = Some(alerts::Banner { server: Some(server), face, name, text, born: now });
        }
    }

    /// The server open on the Servers page, while that page shows (its alerts are seen as they come).
    fn open_on_servers(&self) -> Option<i64> {
        if self.page == Page::Servers { self.server_open } else { None }
    }

    /// The window's keys (P32-P34): Ctrl+K (Cmd+K on a Mac) the palette anywhere; while nothing is typed into, 1-9 a
    /// server, G the go-to list, X players' IPs, ? the field manual; Esc closes what's open.
    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::K)) {
            self.overlay = match self.overlay {
                Some(Overlay::Palette(_)) => None,
                _ => Some(Overlay::palette()),
            };
            return;
        }
        if self.overlay.is_some() {
            if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                self.overlay = None;
            }
            return; // the overlay takes the rest
        }
        if ctx.text_edit_focused() {
            return;
        }
        let pressed = |key: Key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        const NUMBERS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (n, key) in NUMBERS.into_iter().enumerate() {
            if pressed(key) {
                if let Some(row) = self.rows().get(n) {
                    self.open_server_id(row.id);
                }
                return;
            }
        }
        if pressed(Key::G) {
            self.overlay = Some(Overlay::goto());
        } else if pressed(Key::X) {
            self.ips_shown = !self.ips_shown;
        } else if pressed(Key::Questionmark) || ctx.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::Slash)) {
            self.overlay = Some(Overlay::Manual);
        }
    }

    /// The log panel: this page's part or everything, one server or all; on the Servers page, a server's console.
    fn log_panel(&mut self, ui: &mut Ui) {
        let part = self.page.part();
        let rows: Vec<(i64, String)> = self
            .model
            .snapshot
            .as_ref()
            .map(|s| s.status.rows.iter().map(|r| (r.id, r.name.clone())).collect())
            .unwrap_or_default();
        let console_open = self.page == Page::Servers && self.server_open.is_some();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if console_open {
                let name = rows.iter().find(|(id, _)| Some(*id) == self.server_open).map(|(_, n)| n.clone()).unwrap_or_default();
                if ui.add(egui::Button::selectable(!self.log_events, format!("Console: {name}"))).clicked() {
                    self.log_events = false;
                }
                if ui.add(egui::Button::selectable(self.log_events, "Events")).clicked() {
                    self.log_events = true;
                }
                ui.separator();
            }
            if !console_open || self.log_events {
                let mine = format!("{} only", part.persona().tag);
                if ui.add(egui::Button::selectable(!self.log_everything, mine)).clicked() {
                    self.log_everything = false;
                }
                if ui.add(egui::Button::selectable(self.log_everything, "Every part")).clicked() {
                    self.log_everything = true;
                }
                ui.separator();
                let shown = self.log_server.and_then(|id| rows.iter().find(|(r, _)| *r == id)).map_or("Every server".to_string(), |(_, n)| n.clone());
                egui::ComboBox::from_label("Server").selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.log_server, None, "Every server");
                    for (id, name) in &rows {
                        ui.selectable_value(&mut self.log_server, Some(*id), name.as_str());
                    }
                });
            }
        });
        ui.separator();
        if console_open && !self.log_events {
            self.console_lines(ui);
        } else {
            self.event_lines(ui, part);
        }
        // The panel keeps its size however little it shows (a panel is as big as what it held last)
        ui.take_available_space();
    }

    fn event_lines(&mut self, ui: &mut Ui, part: Part) {
        let tag = part.persona().tag;
        let lines: Vec<&service::feed::EventLine> = self
            .model
            .events
            .iter()
            .filter(|e| self.log_everything || e.part == tag)
            .filter(|e| self.log_server.is_none() || e.server == self.log_server)
            .collect();
        let height = ui.text_style_height(&egui::TextStyle::Monospace);
        if lines.is_empty() {
            ui.label(RichText::new("Nothing yet.").color(look::DIM));
            return;
        }
        egui::ScrollArea::vertical().id_salt("events").stick_to_bottom(true).auto_shrink([false, false]).show_rows(
            ui,
            height,
            lines.len(),
            |ui, range| {
                for event in &lines[range] {
                    let mut job = egui::text::LayoutJob::default();
                    let mono = egui::FontId::monospace(height * 0.92);
                    let add = |job: &mut egui::text::LayoutJob, text: &str, colour: Color32| {
                        job.append(text, 0.0, egui::TextFormat::simple(mono.clone(), colour));
                    };
                    add(&mut job, &format!("{} ", self.clock(event.time)), look::DIM);
                    add(&mut job, &format!("{} ", event.part), look::part_colour(look::part_of(&event.part)));
                    if !event.server_name.is_empty() {
                        add(&mut job, &format!("[{}] ", event.server_name), look::DIM);
                    }
                    let mark = match event.level.as_str() {
                        "error" => "!! ",
                        "warning" => "! ",
                        _ => "",
                    };
                    add(&mut job, &format!("{mark}{}", self.shown(&event.text)), look::event_colour(event));
                    ui.add(egui::Label::new(job).truncate());
                }
            },
        );
    }

    fn console_lines(&mut self, ui: &mut Ui) {
        let height = ui.text_style_height(&egui::TextStyle::Monospace);
        if self.model.console_dropped > 0 {
            let said = format!("{} lines came too fast to show (they're all kept in the database)", self.model.console_dropped);
            ui.label(RichText::new(said).color(look::colour(lore::Colour::Yellow)));
        }
        if self.model.console_lines.is_empty() {
            ui.label(RichText::new("Nothing from its console yet.").color(look::DIM));
            return;
        }
        let lines = &self.model.console_lines;
        egui::ScrollArea::vertical().id_salt("console").stick_to_bottom(true).auto_shrink([false, false]).show_rows(
            ui,
            height,
            lines.len(),
            |ui, range| {
                for line in lines.range(range) {
                    let text = RichText::new(self.shown(&line.text)).monospace().color(look::tone_colour(line.tone));
                    ui.add(egui::Label::new(text).truncate());
                }
            },
        );
    }

    /// Said plainly when the service doesn't answer, with what to do about it. True when it was said.
    fn not_answering(&mut self, ui: &mut Ui) -> bool {
        let (text, can_start) = match &self.model.connection {
            Connection::Up => return false,
            Connection::Connecting => ("Reaching Huragok…".to_string(), false),
            Connection::Starting => ("Starting Huragok…".to_string(), false),
            Connection::NotRunning => (
                format!("Huragok isn't running (data folder {}). Servers it started keep running, unwatched.", self.data),
                true,
            ),
            Connection::Lost(why) => (format!("Huragok isn't answering: {why}"), true),
            Connection::Older => (OLDER.to_string(), false),
        };
        ui.add_space(12.0);
        ui.label(RichText::new(text).size(16.0).color(look::colour(lore::Colour::Yellow)));
        if can_start {
            ui.add_space(6.0);
            if ui.button("Start Huragok").clicked() {
                self.link.start_service();
            }
        }
        true
    }
}

/// How long, in a few words: `3d 4h`, `1h 2m`, `45s`.
pub fn span(seconds: u64) -> String {
    let (d, h, m, s) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

// ---- running it ----------------------------------------------------------------------------------------------------

/// How the window is opened.
pub struct Options {
    /// The data folder: the service it's a window onto.
    pub data: DataFolder,
    /// The data folder as named (`--data`, or the one this program's place gives), before its pointer is followed: what
    /// the self-test and a report are run with.
    pub named: std::path::PathBuf,
    /// The page it opens on.
    pub page: Page,
    /// A server to open on the Servers page: its name or slug.
    pub server: Option<String>,
    /// Starts the service in the background (the program's own `ensure_running`).
    pub starter: Starter,
}

/// How opening the window ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// It was shown, then closed (Huragok keeps running).
    Closed,
    /// A window was open for this data folder already: it was asked to come forward.
    AlreadyOpen,
}

/// The window's own lock in the data folder: one window per data folder.
fn take_lock(data: &DataFolder) -> Result<Option<File>, String> {
    std::fs::create_dir_all(data.root()).map_err(|error| format!("couldn't make the data folder: {error}"))?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(data.root().join(WINDOW_LOCK))
        .map_err(|error| format!("couldn't open the window's lock: {error}"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(format!("couldn't take the window's lock: {error}")),
    }
}

/// The eframe side: the window around [`Gui`].
struct App {
    gui: Gui,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.gui.ui(ui);
    }
}

/// Every Huragok window's icon: Huragok's mark (the face in green lamps on a dark sign board, as picked) exactly
/// as `cargo xtask icon` draws it for the program's own icon (`mark::WINDOW`, 256 px), so the window, the taskbar and
/// the program show one picture from one source. Empty (eframe's own) only if that picture couldn't be read.
pub fn window_icon() -> egui::IconData {
    match image::load_from_memory_with_format(mark::WINDOW, image::ImageFormat::Png) {
        Ok(picture) => {
            let rgba = picture.to_rgba8();
            egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// Opens the window and returns once it's closed. The service keeps running.
pub fn run(options: Options) -> Result<Opened, String> {
    let Some(lock) = take_lock(&options.data)? else {
        // Another window is open: brought forward through the service (if it runs, it carries the word)
        let _ = ipc::ask(&options.data, &Request::Raise, std::time::Duration::from_secs(5));
        return Ok(Opened::AlreadyOpen);
    };
    let data_text = options.data.root().display().to_string();
    let named_text = options.named.display().to_string();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Huragok")
            .with_icon(window_icon())
            .with_app_id("huragok")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([760.0, 480.0]),
        ..eframe::NativeOptions::default()
    };
    let (data, page, starter, server) = (options.data, options.page, options.starter, options.server);
    let result = eframe::run_native(
        "Huragok",
        native,
        Box::new(move |cc| {
            let context = cc.egui_ctx.clone();
            let wake: link::Wake = std::sync::Arc::new(move || context.request_repaint());
            // The alert sound's file, where a player program needs one, in this Huragok's own data folder (G18)
            let folder = data.root().to_path_buf();
            let link = ServiceLink::new(data, starter, wake);
            let mut gui = Gui::new(Box::new(link), page, &data_text);
            gui.named = named_text;
            gui.play_boot(&boot::machine());
            gui.set_sounds(sound::Sounds::system_in(&folder));
            if let Some(server) = &server {
                gui.open_server(server);
            }
            Ok(Box::new(App { gui }))
        }),
    );
    drop(lock);
    result.map(|()| Opened::Closed).map_err(|error| format!("the window couldn't open: {error}"))
}
