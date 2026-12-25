//! The Huragok page's keeping (E8, X8): export (each part a checkbox, each secret its own with its warning), import
//! (a look first: what it would add, then the import, with the extra confirm when it gives faculty or the host, D24;
//! Discord's part into a Huragok with tickets of its own refused, the rest offered without it, or it confirmed twice,
//! D26),
//! clean up (what Huragok made and no longer needs, each with its size; only what's picked goes, asked first) and a
//! report to send (`huragok report`, run apart from the window as the self-test is).

use std::collections::BTreeSet;

use eframe::egui::{self, Color32, RichText, Ui};
use lore::Colour;
use service::cleanup::{Item, shown_size};
use service::ipc::{Reply, Request};
use service::transfer::{Imported, Part, Secret};

use crate::{Gui, SelfTest, look};

fn yellow() -> Color32 {
    look::colour(Colour::Yellow)
}

fn red() -> Color32 {
    look::colour(Colour::Red)
}

fn green() -> Color32 {
    look::colour(Colour::Green)
}

/// What was asked, for its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// An export.
    Export,
    /// A look at what an import would add.
    Look,
    /// The import itself.
    Import,
    /// What there is to clean up, or what was picked removed.
    Cleanup,
}

/// What the keeping sections hold.
pub(crate) struct Keeping {
    /// The parts picked: every one to begin with.
    pub parts: BTreeSet<Part>,
    /// The secrets picked: none to begin with.
    pub secrets: BTreeSet<Secret>,
    /// Where an export goes (empty: the data folder).
    pub folder: String,
    pub exported: Option<(bool, String)>,
    /// The export file to import.
    pub file: String,
    /// What it would add, once looked at.
    pub preview: Option<Imported>,
    /// The extra confirm showing (the import gives faculty or the host).
    pub asking: bool,
    /// Only these parts of the export (none: every one in it): Discord's left out when it's refused (D26).
    pub only: Vec<String>,
    /// Discord's part into a Huragok with tickets of its own (D26): 1 asked once, 2 asked again, 3 said yes twice.
    pub discord_step: u8,
    pub imported: Option<(bool, String)>,
    /// What there is to clean up, once looked for.
    pub items: Option<Vec<Item>>,
    /// What Clean up holds for now, each saying until when (offered later).
    pub held: Vec<String>,
    pub picked: BTreeSet<String>,
    /// "Remove these?" showing.
    pub removing: bool,
    pub cleaned: Option<(bool, String)>,
    /// The report (`huragok report`), run apart from the window.
    pub report: std::sync::Arc<std::sync::Mutex<SelfTest>>,
}

impl Default for Keeping {
    fn default() -> Keeping {
        Keeping {
            parts: Part::ALL.into_iter().collect(),
            secrets: BTreeSet::new(),
            folder: String::new(),
            exported: None,
            file: String::new(),
            preview: None,
            asking: false,
            only: Vec::new(),
            discord_step: 0,
            imported: None,
            items: None,
            held: Vec::new(),
            picked: BTreeSet::new(),
            removing: false,
            cleaned: None,
            report: std::sync::Arc::default(),
        }
    }
}

fn said(ui: &mut Ui, said: Option<&(bool, String)>) {
    if let Some((ok, text)) = said {
        for line in text.lines() {
            ui.label(RichText::new(line).color(if *ok { green() } else { red() }));
        }
    }
}

fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let label = ui.label(label);
    ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(width)).labelled_by(label.id)
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// An answer, where it belongs.
pub(crate) fn answered(gui: &mut Gui, asked: Asked, reply: Result<Reply, String>) {
    let keep = &mut gui.keep;
    match (asked, reply) {
        (_, Err(why)) => {
            let place = match asked {
                Asked::Export => &mut keep.exported,
                Asked::Look | Asked::Import => &mut keep.imported,
                Asked::Cleanup => &mut keep.cleaned,
            };
            *place = Some((false, why));
        }
        (Asked::Export, Ok(reply)) => keep.exported = Some((reply.ok, reply.message)),
        (Asked::Look, Ok(reply)) => {
            keep.asking = false;
            match reply.imported.filter(|_| reply.ok) {
                Some(preview) => {
                    keep.imported = None;
                    keep.preview = Some(preview);
                }
                None => {
                    keep.preview = None;
                    keep.imported = Some((false, reply.message));
                }
            }
        }
        (Asked::Import, Ok(reply)) => {
            keep.asking = false;
            keep.preview = None;
            keep.only.clear();
            keep.discord_step = 0;
            let lines = reply.imported.as_ref().map_or_else(|| reply.message.clone(), |i| i.lines().join("\n"));
            let ok = reply.ok && reply.imported.as_ref().is_some_and(|i| i.applied);
            keep.imported = Some((ok, if ok { format!("Imported.\n{lines}") } else { lines }));
        }
        (Asked::Cleanup, Ok(reply)) => {
            keep.removing = false;
            if !reply.removed.is_empty() || !reply.ok {
                keep.cleaned = Some((reply.ok, reply.message.clone()));
            }
            keep.picked.retain(|key| reply.cleanup.iter().any(|item| item.key == *key));
            keep.items = Some(reply.cleanup);
            keep.held = reply.held;
        }
    }
}

/// Export: each part a checkbox, each secret its own with its warning.
fn export(gui: &mut Gui, ui: &mut Ui) {
    ui.label(RichText::new("Export").strong());
    ui.label(RichText::new("A copy of what Huragok keeps, to bring into another Huragok once. Pick what goes in.").color(look::DIM));
    for part in Part::ALL {
        let mut on = gui.keep.parts.contains(&part);
        if ui.checkbox(&mut on, capital(part.said())).changed() {
            if on { gui.keep.parts.insert(part) } else { gui.keep.parts.remove(&part) };
        }
    }
    ui.label(RichText::new("Secrets: each goes in only when ticked.").color(look::DIM));
    for secret in Secret::ALL {
        let mut on = gui.keep.secrets.contains(&secret);
        if ui.checkbox(&mut on, capital(secret.said())).changed() {
            if on { gui.keep.secrets.insert(secret) } else { gui.keep.secrets.remove(&secret) };
        }
        if on {
            ui.label(RichText::new(format!("! {}.", capital(secret.warning()))).color(yellow()));
        }
    }
    ui.horizontal(|ui| {
        field(ui, "Save it in", &mut gui.keep.folder, "the data folder", 320.0);
        let any = !gui.keep.parts.is_empty() || !gui.keep.secrets.is_empty();
        let writing = gui.waiting(&crate::Asked::Keep(Asked::Export));
        if ui.add_enabled(any && !writing, egui::Button::new("Write the export")).clicked() {
            let request = Request::Export {
                parts: gui.keep.parts.iter().map(|p| p.word().to_owned()).collect(),
                secrets: gui.keep.secrets.iter().map(|s| s.word().to_owned()).collect(),
                to: gui.keep.folder.trim().to_owned(),
            };
            gui.keep.exported = None;
            gui.ask(request, crate::Asked::Keep(Asked::Export));
        }
        if writing {
            ui.label(RichText::new("writing…").color(look::DIM));
        }
    });
    said(ui, gui.keep.exported.as_ref());
}

/// Import: a look first, then the import (the extra confirm when it gives faculty or the host).
fn import(gui: &mut Gui, ui: &mut Ui) {
    ui.label(RichText::new("Import").strong());
    ui.label(RichText::new("An export from another Huragok, added to this one's: nothing here is wiped, and you see what it adds first.").color(look::DIM));
    // A look or the import on its way: its buttons wait for the answer (a second click imported twice, or said the
    // second's refusal over "Imported.", G6)
    let busy = gui.waiting(&crate::Asked::Keep(Asked::Look)) || gui.waiting(&crate::Asked::Keep(Asked::Import));
    ui.horizontal(|ui| {
        if field(ui, "Export file", &mut gui.keep.file, "huragok-export-….db.zst", 360.0).changed() {
            gui.keep.preview = None;
            gui.keep.asking = false;
            gui.keep.only.clear();
            gui.keep.discord_step = 0;
        }
        if ui.add_enabled(!gui.keep.file.trim().is_empty() && !busy, egui::Button::new("Look first")).clicked() {
            gui.keep.imported = None;
            gui.keep.only.clear();
            gui.keep.discord_step = 0;
            let file = gui.keep.file.trim().to_owned();
            gui.ask(Request::Import { file, check: true, sure: false, parts: Vec::new(), discord_anyway: false }, crate::Asked::Keep(Asked::Look));
        }
    });
    if let Some(preview) = gui.keep.preview.clone() {
        ui.label(RichText::new(format!("What it would add (from Huragok {}):", preview.about.version)).strong());
        for line in preview.lines() {
            ui.label(line);
        }
        let file = gui.keep.file.trim().to_owned();
        let only = gui.keep.only.clone();
        let anyway = gui.keep.discord_step >= 3;
        let request = move |sure: bool| Request::Import { file: file.clone(), check: false, sure, parts: only.clone(), discord_anyway: anyway };
        if preview.discord_refused.is_some() && gui.keep.discord_step < 3 {
            // D26: the rest without Discord's part, or Discord's part anyway once said yes twice
            match gui.keep.discord_step {
                0 => {
                    ui.horizontal_wrapped(|ui| {
                        let others: Vec<String> = preview.about.parts.iter().filter(|p| **p != Part::Discord).map(|p| p.word().to_owned()).collect();
                        if ui.add_enabled(!others.is_empty() && !busy, egui::Button::new("Import the rest, without Discord's part")).clicked() {
                            gui.keep.only = others;
                            let file = gui.keep.file.trim().to_owned();
                            let parts = gui.keep.only.clone();
                            gui.ask(Request::Import { file, check: true, sure: false, parts, discord_anyway: false }, crate::Asked::Keep(Asked::Look));
                        }
                        if ui.button("Bring Discord's part in anyway…").clicked() {
                            gui.keep.discord_step = 1;
                        }
                    });
                }
                step => {
                    let question = if step == 1 {
                        "Discord's part goes only into a fresh Huragok: this one has Discord tickets of its own. Bring it in anyway?"
                    } else {
                        "Sure? Its tickets and the export's will sit side by side under one bot: the export's keep their numbers, so this \
                         Huragok's own on those numbers move up (numbers your staff quote change), and the bot's boards become the \
                         export's. Nothing undoes it by itself."
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(question).color(if step == 1 { yellow() } else { red() }));
                        let yes = if step == 1 { "Yes" } else { "Yes, bring Discord's part in" };
                        if ui.button(yes).clicked() {
                            gui.keep.discord_step += 1;
                        }
                        if ui.button("No").clicked() {
                            gui.keep.discord_step = 0;
                        }
                    });
                }
            }
        } else if gui.keep.asking {
            let mut question = format!("This import gives {}.", preview.gives.join("; "));
            for rank in [vergil::Rank::Faculty, vergil::Rank::Host] {
                if preview.gives.iter().any(|g| g.contains(&format!(" {} (was", rank.word()))) {
                    question.push_str(&format!(" {}.", capital(vergil::confirm_why(rank))));
                }
            }
            question.push_str(" Import it?");
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(question).color(yellow()));
                if ui.add_enabled(!busy, egui::Button::new("Yes, import it")).clicked() {
                    gui.ask(request(true), crate::Asked::Keep(Asked::Import));
                }
                if ui.button("No").clicked() {
                    gui.keep.asking = false;
                }
            });
        } else if ui.add_enabled(!busy, egui::Button::new("Import it")).clicked() {
            if preview.gives.is_empty() {
                gui.ask(request(false), crate::Asked::Keep(Asked::Import));
            } else {
                gui.keep.asking = true;
            }
        }
    }
    if gui.waiting(&crate::Asked::Keep(Asked::Import)) {
        ui.label(RichText::new("importing…").color(look::DIM));
    }
    said(ui, gui.keep.imported.as_ref());
}

/// Clean up: what Huragok made and no longer needs, each with its size; only what's picked goes, asked first.
fn cleanup(gui: &mut Gui, ui: &mut Ui) {
    ui.label(RichText::new("Clean up").strong());
    ui.label(RichText::new("What Huragok made and no longer needs. Nothing is removed unless you pick it.").color(look::DIM));
    let cleaning = gui.waiting(&crate::Asked::Keep(Asked::Cleanup));
    if ui.add_enabled(!cleaning, egui::Button::new("Look for what to clean up")).clicked() {
        gui.keep.cleaned = None;
        gui.ask(Request::Cleanup { remove: Vec::new(), sure: false }, crate::Asked::Keep(Asked::Cleanup));
    }
    if let Some(items) = gui.keep.items.clone() {
        // What's held for now is said with until when, never a bare "nothing" (the switch's rehearsal, 2026-12-23)
        if items.is_empty() {
            let nothing = if gui.keep.held.is_empty() { "Nothing to clean up." } else { "Nothing to clean up yet." };
            ui.label(RichText::new(nothing).color(green()));
        }
        for held in gui.keep.held.clone() {
            ui.label(RichText::new(format!("Held for now: {held}.")).color(look::DIM));
        }
        for item in &items {
            let mut on = gui.keep.picked.contains(&item.key);
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut on, format!("{} · {}", capital(&item.what), shown_size(item.bytes))).changed() {
                    if on { gui.keep.picked.insert(item.key.clone()) } else { gui.keep.picked.remove(&item.key) };
                    gui.keep.removing = false;
                }
                ui.label(RichText::new(item.path.as_str()).small().color(look::DIM));
            });
        }
        let picked: Vec<&Item> = items.iter().filter(|item| gui.keep.picked.contains(&item.key)).collect();
        let total: u64 = picked.iter().map(|item| item.bytes).sum();
        if !gui.keep.removing {
            if ui.add_enabled(!picked.is_empty(), egui::Button::new("Remove what's picked")).clicked() {
                gui.keep.removing = true;
            }
        } else {
            let what = if picked.len() == 1 { "1 thing".to_owned() } else { format!("{} things", picked.len()) };
            let remove: Vec<String> = picked.iter().map(|item| item.key.clone()).collect();
            // An archive is only moved, never "gone for good" (the switch's rehearsal, 2026-12-23)
            let archived = picked.iter().filter(|item| item.archived).count();
            let mut question = if archived > 0 {
                format!("Clean up {what} ({})? {}.", shown_size(total), service::cleanup::what_goes(picked.len() - archived, archived))
            } else {
                format!("Remove {what} ({})? It's gone for good.", shown_size(total))
            };
            // What a picked item asks of its own (the webhook addresses before the takeover is proven, D16)
            for item in picked.iter().filter(|item| !item.confirm.is_empty()) {
                question.push(' ');
                question.push_str(&item.confirm);
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(question).color(yellow()));
                let yes = if archived > 0 { "Yes, clean them up" } else { "Yes, remove them" };
                if ui.add_enabled(!cleaning, egui::Button::new(yes)).clicked() {
                    gui.ask(Request::Cleanup { remove: remove.clone(), sure: true }, crate::Asked::Keep(Asked::Cleanup));
                }
                if ui.button("No").clicked() {
                    gui.keep.removing = false;
                }
            });
        }
    }
    said(ui, gui.keep.cleaned.as_ref());
}

/// A report to send: `huragok report`, run by this program apart from the window.
fn report(gui: &mut Gui, ui: &mut Ui) {
    let state = gui.keep.report.lock().map(|state| state.clone()).unwrap_or_default();
    ui.horizontal(|ui| {
        let running = state == SelfTest::Running;
        if ui.add_enabled(!running, egui::Button::new("Write a report to send")).on_hover_text("the versions, the status, the warnings, the newest self-test, what takeover --check says and the events: never a secret, never a player's address").clicked() {
            crate::pages::run_apart(&gui.keep.report, &gui.named, "report", 3);
        }
        if running {
            ui.label(RichText::new("writing…").color(look::DIM));
        }
    });
    if let SelfTest::Done(ok, text) = state {
        for line in text.lines() {
            ui.label(RichText::new(line).color(if ok { green() } else { red() }));
        }
    }
}

/// The keeping sections, on the Huragok page.
pub(crate) fn sections(gui: &mut Gui, ui: &mut Ui) {
    ui.add_space(14.0);
    report(gui, ui);
    if !gui.model.up() {
        return;
    }
    ui.add_space(14.0);
    export(gui, ui);
    ui.add_space(14.0);
    import(gui, ui);
    ui.add_space(14.0);
    cleanup(gui, ui);
}
