//! What opens over the page (L1, as picked): the command palette dropped from under the tabs, the page left
//! readable beneath it (Ctrl+K, P32); the go-to list, busiest first (G, P33); the field manual (?, P34); and the
//! toasts, slim signs at the top right, each headed by its face and the lore's words (P35).
//!
//! Behaviour from ONI RCON's spec, `design/oni-rcon/03` ("Command palette", "Fleet navigation", "Field manual",
//! "Toasts"); the words are Huragok's own.

use eframe::egui::{self, Align2, Area, Color32, Id, Key, Modifiers, Order, Rect, RichText, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use lore::{FACES, Face, Page, Part};
use service::clearance::Mode;
use service::ipc::{Action, Request, Row, When};

use crate::theme::Theme;
use crate::{Gui, face, names, page_title, pages};

/// The palette's key as this system's keyboard says it: egui's command key (`Modifiers::COMMAND`) is Cmd on a Mac and
/// Ctrl elsewhere.
pub const PALETTE_KEY: &str = if cfg!(target_os = "macos") { "Cmd+K" } else { "Ctrl+K" };

/// What's typed into the palette or the go-to list, and which line is lit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finder {
    /// What's typed.
    pub query: String,
    /// The line Enter picks.
    pub lit: usize,
    focused: bool,
}

/// What's open over the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// The command palette.
    Palette(Finder),
    /// The go-to list.
    GoTo(Finder),
    /// The field manual.
    Manual,
}

impl Overlay {
    /// The palette, empty.
    pub fn palette() -> Overlay {
        Overlay::Palette(Finder::default())
    }

    /// The go-to list, empty.
    pub fn goto() -> Overlay {
        Overlay::GoTo(Finder::default())
    }
}

/// What a palette line does.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Page(Page),
    Open(i64),
    Server(i64, Action, When, bool),
    Every(Action, When, bool),
    SayEvery,
    About,
    Manual,
    GoTo,
    Ips,
    /// `window.boot` set (L2).
    Boot(service::clearance::Mode),
}

/// A palette line: its part, what it does, more, its key.
struct Entry {
    part: Part,
    title: String,
    more: String,
    key: String,
    act: Act,
}

fn entry(part: Part, title: impl Into<String>, more: impl Into<String>, key: &str, act: Act) -> Entry {
    Entry { part, title: title.into(), more: more.into(), key: key.into(), act }
}

/// Whether a server is up, or on its way up or down (it can be restarted or stopped).
fn is_up(row: &Row) -> bool {
    !matches!(row.phase.as_str(), "idle" | "faulted" | "backoff")
}

/// Everything the palette can do, in the order it lists them.
fn entries(gui: &Gui) -> Vec<Entry> {
    let rows = gui.rows();
    let mut all = Vec::new();
    for page in Page::ALL {
        all.push(entry(page.part(), format!("Show the {} page", page_title(page)), page.part().persona().does, "", Act::Page(page)));
    }
    all.push(entry(Part::Superintendent, "Go to a server", "the list of servers, busiest first", "G", Act::GoTo));
    for (i, row) in rows.iter().enumerate() {
        let key = if i < 9 { (i + 1).to_string() } else { String::new() };
        let on = row.players.unwrap_or(0);
        let players = match on {
            0 => "nobody on".to_string(),
            1 => "1 player on".to_string(),
            n => format!("{n} players on"),
        };
        all.push(entry(Part::Superintendent, format!("Open {}", row.name), format!("its console below · {}", row.status), &key, Act::Open(row.id)));
        if is_up(row) {
            let s = |a, w, i| Act::Server(row.id, a, w, i);
            all.push(entry(Part::Superintendent, format!("Restart {}", row.name), format!("with a countdown for the players on ({players})"), "", s(Action::Restart, When::Now, false)));
            all.push(entry(Part::Superintendent, format!("Restart {} after the game", row.name), "once this game ends", "", s(Action::Restart, When::AfterGame, false)));
            all.push(entry(Part::Superintendent, format!("Restart {} when empty", row.name), "once nobody is on", "", s(Action::Restart, When::WhenEmpty, false)));
            all.push(entry(Part::Superintendent, format!("Restart {} now", row.name), format!("no countdown ({players}): asks first with players on"), "", s(Action::Restart, When::Now, true)));
            all.push(entry(Part::Superintendent, format!("Stop {}", row.name), "with a countdown for the players on", "", s(Action::Stop, When::Now, false)));
        } else {
            all.push(entry(Part::Superintendent, format!("Start {}", row.name), "", "", Act::Server(row.id, Action::Start, When::Now, false)));
        }
    }
    if !rows.is_empty() {
        all.push(entry(Part::Superintendent, "Start every server", "each one that isn't up", "", Act::Every(Action::Start, When::Now, false)));
        all.push(entry(Part::Superintendent, "Restart every server", "each one that's up, with a countdown", "", Act::Every(Action::Restart, When::Now, false)));
        all.push(entry(Part::Superintendent, "Restart every server after the game", "each one that's up, once its game ends", "", Act::Every(Action::Restart, When::AfterGame, false)));
        all.push(entry(Part::Superintendent, "Restart every server when empty", "each one that's up, once nobody is on", "", Act::Every(Action::Restart, When::WhenEmpty, false)));
        all.push(entry(Part::Vergil, "Say on every server", "a [Server] line everyone on reads, then how many took it", "", Act::SayEvery));
    }
    let ips = if gui.ips_shown { ("Hide players' IPs", "shown until this window closes") } else { ("Show players' IPs", "this window only, until it closes") };
    all.push(entry(Part::Vergil, ips.0, ips.1, "X", Act::Ips));
    all.push(entry(Part::Huragok, "The field manual", "what everything in the window means", "?", Act::Manual));
    // The boot as the window opens (L2): the other two of full, quick and off, saved at once
    let now = gui.boot_setting();
    for mode in [Mode::Full, Mode::Quick, Mode::Off].into_iter().filter(|mode| *mode != now) {
        let what = match mode {
            Mode::Full => "Huragok's three parts, then the check",
            Mode::Quick => "the check alone",
            Mode::Off => "the window at once",
        };
        let more = format!("{what}, as the window next opens · now {}", now.word());
        all.push(entry(Part::Huragok, format!("The window's boot: {}", mode.word()), more, "", Act::Boot(mode)));
    }
    all.push(entry(Part::Huragok, "About Huragok", "who made it, the licence, the credits", "", Act::About));
    all
}

/// The lines whose words hold every word typed, any case.
fn matching<'a>(all: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    all.iter()
        .filter(|e| {
            let text = format!("{} {}", e.title, e.more).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect()
}

/// Does what a palette line says.
fn run(gui: &mut Gui, act: Act) {
    gui.overlay = None;
    match act {
        Act::Page(page) => gui.page = page,
        Act::Open(id) => gui.open_server_id(id),
        Act::Server(id, action, when, immediate) => {
            if let Some(row) = gui.rows().into_iter().find(|r| r.id == id) {
                gui.open_server_id(id);
                pages::server_do(gui, &row, action, when, immediate);
            }
        }
        Act::Every(action, when, immediate) => {
            gui.page = Page::Servers;
            gui.every_open = true;
            let rows = gui.rows();
            pages::every_do(gui, &rows, action, when, immediate);
        }
        Act::SayEvery => {
            gui.page = Page::Servers;
            gui.every_open = true;
        }
        Act::About => {
            gui.page = Page::Huragok;
            gui.scroll_about = true;
        }
        Act::Manual => gui.overlay = Some(Overlay::Manual),
        Act::GoTo => gui.overlay = Some(Overlay::goto()),
        Act::Ips => gui.ips_shown = !gui.ips_shown,
        Act::Boot(mode) => gui.ask(Request::Setting { key: "window.boot".into(), value: Some(mode.word().into()) }, crate::Asked::BootSet(mode)),
    }
}

/// A key cap: `1`.
pub(crate) fn key_cap(ui: &mut Ui, theme: &Theme, text: &str) {
    let font = theme.mono(theme.size.key);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), theme.dim);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x.max(9.0) + 8.0, 17.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, theme.raised);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, theme.line), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, theme.dim);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, format!("key {text}")));
}

/// A part's tag as a chip: `SUPT`.
fn tag_chip(ui: &mut Ui, theme: &Theme, part: Part) {
    let colour = theme.part(part);
    egui::Frame::new()
        .fill(colour.gamma_multiply(0.14))
        .corner_radius(theme.corners())
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, |ui| ui.label(RichText::new(part.persona().tag).font(theme.mono(theme.size.small)).color(colour)));
}

/// Up, Down and Enter for a list of `count` lines: the lit line moved, or Enter's pick.
fn steer(ui: &Ui, finder: &mut Finder, count: usize) -> Option<usize> {
    let (up, down, enter) = ui.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::ArrowUp),
            input.consume_key(Modifiers::NONE, Key::ArrowDown),
            input.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    if count == 0 {
        return None;
    }
    if up {
        finder.lit = finder.lit.checked_sub(1).unwrap_or(count - 1);
    }
    if down {
        finder.lit = (finder.lit + 1) % count;
    }
    finder.lit = finder.lit.min(count - 1);
    enter.then_some(finder.lit)
}

/// The search line of a finder, focused as it opens; a change lights the first line again.
fn search(ui: &mut Ui, theme: &Theme, finder: &mut Finder, label: &str, hint: &str) {
    let label = ui.label(RichText::new(label).font(theme.body(theme.size.small)).color(theme.dim));
    let response = ui
        .add(egui::TextEdit::singleline(&mut finder.query).hint_text(hint).desired_width(f32::INFINITY).font(theme.body(theme.size.body + 2.0)))
        .labelled_by(label.id);
    if !finder.focused {
        finder.focused = true;
        response.request_focus();
    }
    if response.changed() {
        finder.lit = 0;
    }
}

/// A clickable line in a list, lit when it's Enter's pick; read as `label`.
fn line(ui: &mut Ui, theme: &Theme, lit: bool, label: &str, contents: impl FnOnce(&mut Ui)) -> bool {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), theme.space.palette_row), Sense::click());
    if lit || response.hovered() {
        ui.painter().rect_filled(row, theme.corners(), theme.amber.gamma_multiply(if lit { 0.16 } else { 0.08 }));
    }
    if lit {
        ui.painter().rect_filled(Rect::from_min_size(row.min, vec2(2.0, row.height())), 0.0, theme.amber);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    contents(&mut child);
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, lit, label));
    response.clicked()
}

/// Key hints at a list's foot.
fn hints(ui: &mut Ui, theme: &Theme, keys: &[(&str, &str)]) {
    ui.horizontal(|ui| {
        for (key, says) in keys {
            key_cap(ui, theme, key);
            ui.label(RichText::new(*says).font(theme.body(theme.size.small)).color(theme.dim));
            ui.add_space(6.0);
        }
    });
}

/// A box over the page, its frame the theme's.
fn frame(theme: &Theme) -> egui::Frame {
    egui::Frame::new()
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.amber.gamma_multiply(0.6)))
        .corner_radius(theme.corners())
        .inner_margin(egui::Margin::same(10))
}

/// The page dimmed under a box; a click on it closes the box.
fn dim(ui: &Ui, id: &str) -> bool {
    let screen = ui.ctx().content_rect();
    let shade = Area::new(Id::unique(id)).order(Order::Middle).fixed_pos(screen.min).show(ui.ctx(), |ui| {
        let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(130));
        response.clicked()
    });
    shade.inner
}

/// Whatever is open over the page.
pub(crate) fn show(gui: &mut Gui, ui: &mut Ui, under_tabs: f32) {
    let Some(overlay) = gui.overlay.clone() else { return };
    match overlay {
        Overlay::Palette(mut finder) => {
            let picked = palette(gui, ui, &mut finder, under_tabs);
            if gui.overlay.as_ref().is_some_and(|o| matches!(o, Overlay::Palette(_))) {
                gui.overlay = Some(Overlay::Palette(finder));
            }
            if let Some(act) = picked {
                run(gui, act);
            }
        }
        Overlay::GoTo(mut finder) => {
            let picked = goto(gui, ui, &mut finder);
            if gui.overlay.as_ref().is_some_and(|o| matches!(o, Overlay::GoTo(_))) {
                gui.overlay = Some(Overlay::GoTo(finder));
            }
            if let Some(id) = picked {
                gui.overlay = None;
                gui.open_server_id(id);
            }
        }
        Overlay::Manual => manual(gui, ui),
    }
}

/// The command palette (P32, as picked: dropped from under the tabs, the page readable beneath).
fn palette(gui: &mut Gui, ui: &mut Ui, finder: &mut Finder, under_tabs: f32) -> Option<Act> {
    let theme = gui.theme;
    let all = entries(gui);
    let found = matching(&all, &finder.query);
    let shown = found.len().min(12);
    let width = theme.space.palette_width;
    let screen = ui.ctx().content_rect();
    let at = pos2(screen.center().x - width / 2.0, under_tabs + 4.0);
    let mut picked = None;
    Area::new(Id::unique("palette")).order(Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        frame(theme).show(ui, |ui| {
            ui.set_width(width);
            if let Some(n) = steer(ui, finder, shown) {
                picked = Some(found[n].act.clone());
            }
            search(ui, theme, finder, "Find anything Huragok can do", "restart, a server's name, IPs, about…");
            ui.add_space(6.0);
            if found.is_empty() {
                ui.label(RichText::new("Nothing Huragok can do is called that.").color(theme.dim));
            }
            for (i, e) in found.iter().take(shown).enumerate() {
                let clicked = line(ui, theme, i == finder.lit, &e.title, |ui| {
                    tag_chip(ui, theme, e.part);
                    crate::rows::painted(ui, RichText::new(e.title.as_str()).font(theme.body(theme.size.body + 0.5)).color(theme.text), None);
                    ui.add(egui::Label::new(RichText::new(e.more.as_str()).font(theme.body(theme.size.small)).color(theme.dim)).truncate());
                    if !e.key.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| key_cap(ui, theme, &e.key));
                    }
                });
                if clicked {
                    picked = Some(e.act.clone());
                }
            }
            if found.len() > shown {
                ui.label(RichText::new(format!("and {} more: type more to narrow it", found.len() - shown)).font(theme.body(theme.size.small)).color(theme.dim));
            }
            ui.add_space(4.0);
            hints(ui, theme, &[("Enter", "do it"), ("Up/Down", "move"), ("Esc", "close"), (PALETTE_KEY, "opens this anywhere")]);
        });
    });
    picked
}

/// The servers busiest first: up before not, then the most players, then their order (P33).
pub(crate) fn busiest_first(rows: &[Row]) -> Vec<(usize, &Row)> {
    let mut order: Vec<(usize, &Row)> = rows.iter().enumerate().collect();
    order.sort_by_key(|(i, row)| (!matches!(row.phase.as_str(), "running" | "external" | "countdown"), std::cmp::Reverse(row.players.unwrap_or(0)), *i));
    order
}

/// The go-to list (G, P33): every server busiest first; typed letters narrow it (a number matches its key too).
fn goto(gui: &mut Gui, ui: &mut Ui, finder: &mut Finder) -> Option<i64> {
    let theme = gui.theme;
    if dim(ui, "goto-shade") {
        gui.overlay = None;
        return None;
    }
    let rows = gui.rows();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    let shorts = names::shorten(&names);
    let query = finder.query.trim().to_lowercase();
    let order: Vec<(usize, &Row)> = busiest_first(&rows)
        .into_iter()
        .filter(|(i, row)| {
            query.is_empty()
                || (i + 1).to_string() == query
                || format!("{} {} {}", row.name, row.game, row.status).to_lowercase().contains(&query)
        })
        .collect();
    let width = theme.space.palette_width - 80.0;
    let screen = ui.ctx().content_rect();
    let at = pos2(screen.center().x - width / 2.0, screen.min.y + 120.0);
    let mut picked = None;
    Area::new(Id::unique("goto")).order(Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        frame(theme).show(ui, |ui| {
            ui.set_width(width);
            if let Some(n) = steer(ui, finder, order.len()) {
                picked = Some(order[n].1.id);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Go to a server").font(theme.body(theme.size.body + 2.0)).color(theme.amber));
                ui.label(RichText::new("busiest first · type to narrow it").font(theme.body(theme.size.small)).color(theme.dim));
            });
            search(ui, theme, finder, "Narrow the list", "a name, what it plays, or its number");
            ui.add_space(4.0);
            if order.is_empty() {
                ui.label(RichText::new("No server is called that.").color(theme.dim));
            }
            egui::ScrollArea::vertical().max_height(screen.height() * 0.55).show(ui, |ui| {
                for (n, (i, row)) in order.iter().enumerate() {
                    let short = &shorts[*i];
                    let clicked = line(ui, theme, n == finder.lit, &format!("Go to {}", row.name), |ui| {
                        if *i < 9 {
                            key_cap(ui, theme, &(i + 1).to_string());
                        } else {
                            ui.add_space(17.0 + ui.spacing().item_spacing.x);
                        }
                        crate::rows::lamp(ui, theme.phase(&row.phase));
                        let on = row.players.map_or("—".to_string(), |n| format!("{n:>2}"));
                        ui.label(RichText::new(on).font(theme.mono(theme.size.mono)).color(if row.players.unwrap_or(0) > 0 { theme.cyan } else { theme.dim }));
                        ui.label(RichText::new(short.label.as_str()).font(theme.body(theme.size.body + 0.5)).color(theme.text));
                        if let Some(tag) = &short.tag {
                            crate::rows::community_chip(ui, theme, tag);
                        }
                        let what = if row.game.is_empty() { row.status.as_str() } else { row.game.as_str() };
                        ui.add(egui::Label::new(RichText::new(what).font(theme.body(theme.size.small)).color(theme.dim)).truncate());
                        let unseen = gui.alerts.unseen_on(row.id);
                        if unseen > 0 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| crate::rows::flags(ui, theme, unseen));
                        }
                    });
                    if clicked {
                        picked = Some(row.id);
                    }
                }
            });
            ui.add_space(4.0);
            hints(ui, theme, &[("1-9", "straight to a server, from any page"), ("G", "this list"), ("Esc", "close")]);
        });
    });
    picked
}

/// What each face means, from the lore's mood ("the worst thing going on wins"), in the guide's words (its face table).
/// The angry face is a FAULTED server or one with a mistake in its settings (its program missing, say), as
/// `huragok status` says it: it read only "a server is FAULTED" over two servers running on (the switch's rehearsal,
/// 2026-12-23).
fn means(face: Face) -> &'static str {
    match face {
        Face::Happy => "servers up, players on",
        Face::Neutral => "a server is starting",
        Face::Bored => "servers up, nobody on",
        Face::Confused => "a countdown, a stop or a restart",
        Face::Sad => "a server crashed",
        Face::Angry => "a server is FAULTED, or has a mistake in its settings",
        Face::Sleeping => "every server is stopped",
        Face::Off => "Huragok isn't answering",
    }
}

/// The field manual (?, P34): what everything in the window means, in plain words.
fn manual(gui: &mut Gui, ui: &mut Ui) {
    let theme = gui.theme;
    if dim(ui, "manual-shade") {
        gui.overlay = None;
        return;
    }
    let screen = ui.ctx().content_rect();
    let size = vec2((screen.width() - 120.0).min(920.0), screen.height() - 120.0);
    let at = pos2(screen.center().x - size.x / 2.0, screen.min.y + 60.0);
    let mut close = false;
    Area::new(Id::unique("manual")).order(Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        frame(theme).show(ui, |ui| {
            ui.set_width(size.x);
            ui.set_max_width(size.x);
            ui.set_max_height(size.y);
            ui.horizontal(|ui| {
                ui.label(RichText::new("The field manual").font(theme.body(theme.size.section + 2.0)).color(theme.violet));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Close").clicked();
                    key_cap(ui, theme, "Esc");
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().max_width(size.x).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_max_width(size.x - 16.0);
                let section = |ui: &mut Ui, title: &str| {
                    ui.add_space(8.0);
                    ui.label(RichText::new(title).font(theme.body(theme.size.section)).color(theme.amber));
                };
                let row = |ui: &mut Ui, term: &str, says: &str| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(term).color(theme.cyan));
                        ui.label(says);
                    });
                };
                section(ui, "Getting around");
                row(ui, PALETTE_KEY, "the command palette: type a few letters of anything Huragok can do (a server's name, restart, IPs, about), Enter to do it. What cuts a game short asks first, as its button does.");
                row(ui, "1 to 9", "straight to that server: its row opens on the Servers page with its console below, and its alerts are seen.");
                row(ui, "G", "go to a server: every server, busiest first; type to narrow it.");
                row(ui, "X", "players' IPs shown or hidden. They're hidden each time the window opens; shown, they stay so until it closes.");
                row(ui, "?", "this manual. Esc closes whatever is open.");
                section(ui, "The Superintendent's face");
                ui.label("Its face says how the servers are: the worst thing going on wins. Each face wears its mood's colour.");
                ui.horizontal_wrapped(|ui| {
                    // Eight across in the box's width
                    let column = ((size.x - 16.0) / 8.0 - ui.spacing().item_spacing.x).max(60.0);
                    for face_shown in FACES {
                        ui.vertical(|ui| {
                            ui.set_width(column);
                            face::show(ui, theme, face_shown, theme.face.px_manual, false, 0.0);
                            ui.label(RichText::new(means(face_shown)).font(theme.body(theme.size.small)).color(theme.dim));
                        });
                    }
                });
                ui.label("When something happens it reacts for a few seconds, then goes back to the mood:");
                for reaction in crate::theme::REACTIONS {
                    let words = lore::notice_text(reaction.notice).unwrap_or("");
                    let what = match reaction.what {
                        crate::theme::Happened::Join => "a player joins",
                        crate::theme::Happened::Mute => "someone is muted",
                        crate::theme::Happened::Kick => "someone is kicked",
                        crate::theme::Happened::Ban => "someone is banned",
                        crate::theme::Happened::Call => "a player calls for staff (it pulses red)",
                    };
                    row(ui, &format!("{} {words}", reaction.face.glyph()), &format!("{what}; it holds {:.1} s", reaction.hold));
                }
                ui.label(format!(
                    "A bigger reaction interrupts a smaller one; one as big within {:.1} s of the last is dropped, never queued.",
                    theme.time.lockout
                ));
                section(ui, "The alert level, at the end of the tabs");
                row(ui, "ALL CLEAR", "nothing needs you.");
                row(ui, "LOOK HERE", "a server is starting, restarting, crashed or FAULTED, or a warning is open on one.");
                row(ui, "ALERT", &format!("something nobody has looked at yet (a crash, a FAULTED server, a server restarted again and again, a call for staff), or an alert in the last {} seconds.", theme.time.alert_recent));
                row(ui, "red counts", "on a tab and on a server's row: alerts not looked at yet. Each clears as you open its server; a call for staff also as you open the Players page.");
                section(ui, "Servers");
                ui.label(format!(
                    "Each row: its face, its name, what it's doing and who's on; under it what it plays, what to look at, and players over the last 16 minutes this window saw. Past {} servers, a line each. Servers whose names start the same way show what tells them apart, the shared start as a tag.",
                    theme.space.compact_after
                ));
                section(ui, "Toasts and the banner");
                ui.label(format!(
                    "Toasts come at the top right for a few seconds ({} s, an alert's {} s); click one to close it. When a server crashes, a banner crosses every page until it's dismissed, its server is opened, or {} s pass.",
                    theme.time.toast, theme.time.toast_alert, theme.time.banner
                ));
                section(ui, "Players");
                ui.label("A player opened shows a glyph drawn from their player ID: the same player always has the same glyph, wherever they're seen. Their IP is hidden until IPs are shown (X).");
                section(ui, "The boot");
                ui.label(format!(
                    "As the window opens a sign board lights up, the Superintendent's face wakes on it, and the check rolls in under it: the service and its connection, the database, each server, the Discord bot, open warnings. Then the verdict in the Superintendent's words: WELCOME! ACCESS GRANTED!, DETOUR! PROCEED WITH CAUTION! or PLEASE REMAIN CALM!. The full boot shows Huragok's three parts first. It never runs past {:.0} s and never holds anything back: the window is there underneath. Any key or a click skips it; 1 to 9, G, {PALETTE_KEY} and ? skip it and do what they do. An alert while it plays shows once it ends. The window's boot (full, quick or off) is on the Huragok page and in the palette; the very first start plays the full one.",
                    service::clearance::LONGEST
                ));
                section(ui, "Sounds");
                ui.label("An alert (a crash, a FAULTED server, a server restarted again and again, a call for staff) plays the alert sound: Huragok's own, Two lamps (two bell notes going up), or yours (a WAV, in Art and sounds on the Huragok page). This computer's own player plays it, one at a time, never stacked; with none there, the window stays quiet. An alert during the boot sounds once the boot ends. Sounds in the window, on the Huragok page, turns it off.");
            });
        });
    });
    if close {
        gui.overlay = None;
    }
}

/// The toasts (P35, as picked: slim signs at the top right under the tabs), newest at the bottom; a click
/// closes one.
pub(crate) fn toasts(gui: &mut Gui, ui: &mut Ui, under_tabs: f32, now: f64) {
    let theme = gui.theme;
    if gui.alerts.toasts.is_empty() {
        return;
    }
    let [width, height, gap] = theme.space.toast;
    let screen = ui.ctx().content_rect();
    let width = width.min(screen.width() - 28.0);
    let at = pos2(screen.max.x - width - 14.0, under_tabs + 6.0);
    let mut closed = None;
    let toasts = gui.alerts.toasts.clone();
    Area::new(Id::unique("toasts")).order(Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        ui.spacing_mut().item_spacing.y = gap;
        for (i, toast) in toasts.iter().enumerate() {
            let colour = theme.visr(toast.colour);
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            let painter = ui.painter();
            painter.rect_filled(rect.translate(vec2(0.0, 3.0)), theme.corners(), Color32::from_black_alpha(90));
            painter.rect_filled(rect, theme.corners(), theme.sunken);
            painter.rect_stroke(rect, theme.corners(), Stroke::new(1.0, colour.gamma_multiply(0.55)), StrokeKind::Inside);
            let face_at = rect.min + vec2(8.0, (height - crate::art::FACE_H as f32 * theme.face.px_toast) / 2.0 - 1.0);
            let drawn = face::paint_at(ui, theme, toast.face, face_at, theme.face.px_toast, Some(colour));
            let mut x = drawn.right() + 10.0;
            let first = rect.min.y + 14.0;
            let words = lore::notice_text(toast.notice).unwrap_or_default();
            if !words.is_empty() {
                let r = painter.text(pos2(x, first), Align2::LEFT_CENTER, words, theme.sign(theme.size.toast_notice), colour);
                x = r.right() + 10.0;
            }
            painter.text(pos2(x, first), Align2::LEFT_CENTER, toast.title.as_str(), theme.body(theme.size.body), colour);
            let galley = painter.layout_no_wrap(toast.text.clone(), theme.body(theme.size.body - 0.5), theme.text);
            let clip = Rect::from_min_max(rect.min, pos2(rect.max.x - 8.0, rect.max.y));
            painter.with_clip_rect(clip).galley(pos2(drawn.right() + 10.0, rect.min.y + 24.0), galley, theme.text);
            let left = ((toast.born + toast.life - now) / toast.life).clamp(0.0, 1.0) as f32;
            painter.rect_filled(Rect::from_min_size(pos2(rect.min.x, rect.max.y - 2.0), vec2(width * left, 2.0)), 0.0, colour.gamma_multiply(0.6));
            let label = [words, toast.title.as_str(), toast.text.as_str()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
            if response.clicked() {
                closed = Some(i);
            }
        }
    });
    if let Some(i) = closed {
        gui.alerts.toasts.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_typed_must_be_in_a_line_and_any_case_will_do() {
        let all = vec![
            entry(Part::Superintendent, "Restart Forge", "with a countdown", "", Act::Manual),
            entry(Part::Superintendent, "Restart Forge after the game", "once this game ends", "", Act::Manual),
            entry(Part::Huragok, "About Huragok", "who made it", "", Act::About),
        ];
        assert_eq!(matching(&all, "rest").len(), 2);
        assert_eq!(matching(&all, "FORGE game").len(), 1);
        assert_eq!(matching(&all, "").len(), 3);
        assert!(matching(&all, "nothing").is_empty());
    }

    /// The field manual's faces say what the guide's face table says, word for word: the angry face once said only "a
    /// server is FAULTED", where the guide (and `huragok status`) also name a mistake in a server's settings.
    #[test]
    fn each_face_means_what_the_guides_face_table_says() {
        let Ok(guide) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide.md")) else { return };
        for face in lore::FACES {
            let row = guide
                .lines()
                .find(|line| line.starts_with(&format!("| `{}` |", face.glyph())))
                .unwrap_or_else(|| panic!("the guide's face table has {}", face.glyph()));
            let said = row.trim_end().trim_end_matches('|').rsplit('|').next().unwrap_or_default().trim();
            assert_eq!(means(face), said, "{}", face.glyph());
        }
    }

    #[test]
    fn the_go_to_list_puts_servers_up_first_then_the_busiest() {
        let row = |id: i64, phase: &str, players: Option<u32>| Row { id, phase: phase.into(), players, ..Row::default() };
        let rows = [row(1, "idle", None), row(2, "running", Some(3)), row(3, "running", Some(14)), row(4, "backoff", Some(0)), row(5, "running", Some(3))];
        let order: Vec<i64> = busiest_first(&rows).into_iter().map(|(_, r)| r.id).collect();
        assert_eq!(order, [3, 2, 5, 1, 4]);
    }
}
