//! The five pages (`lore::Page`), each one scrollable list; a row opens in place.

use eframe::egui::{self, Color32, RichText, Ui};
use lore::{Colour, Page, Part, credits};
use service::feed::{ActRow, FindingLine, InForce, RuleRow, Seen};
use service::ipc::{Action, PlayerRow, Request, Row, When};

use crate::rows::{self, Shows};
use crate::{Asked, Confirm, Gui, art, clean, look, names, span};

fn yellow() -> Color32 {
    look::colour(Colour::Yellow)
}

fn red() -> Color32 {
    look::colour(Colour::Red)
}

fn green() -> Color32 {
    look::colour(Colour::Green)
}

/// A page's heading: its part's tag and name, and what it holds.
fn heading(ui: &mut Ui, page: Page, says: &str) {
    let part = page.part();
    ui.horizontal(|ui| {
        ui.label(RichText::new(part.persona().tag).monospace().size(18.0).color(look::part_colour(part)));
        ui.label(RichText::new(crate::page_title(page)).size(18.0).strong());
        ui.label(RichText::new(format!("· {}", part.persona().name)).size(14.0).color(look::part_colour(part)));
    });
    ui.label(RichText::new(says).color(look::DIM));
    ui.add_space(6.0);
}

/// An answer to something asked, under it: green when done, red when refused.
fn said(ui: &mut Ui, said: Option<&(bool, String)>) {
    if let Some((ok, text)) = said {
        for line in text.lines() {
            ui.label(RichText::new(line).color(if *ok { green() } else { red() }));
        }
    }
}

/// A text field with its label beside it (a screen reader, and the tests, read it by that label).
fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let label = ui.label(label);
    ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(width)).labelled_by(label.id)
}

// ---- Servers ---------------------------------------------------------------------------------------------------------

/// Whether a phase is a server that's up, or on its way up or down.
fn is_up(phase: &str) -> bool {
    !matches!(phase, "idle" | "faulted" | "backoff")
}

pub(crate) fn servers(gui: &mut Gui, ui: &mut Ui) {
    heading(ui, Page::Servers, "Every server: start, stop and restart them; open one for its console in the panel below.");
    if gui.not_answering(ui) {
        return;
    }
    let Some(snapshot) = gui.model.snapshot.clone() else { return };
    for problem in &snapshot.status.problems {
        ui.label(RichText::new(format!("! {problem}")).color(red()));
    }
    if snapshot.status.rows.is_empty() {
        let text = format!(
            "No servers yet: each one is a folder in the servers folder ({}), made with `dedicated init`.",
            snapshot.status.servers_folder
        );
        ui.label(RichText::new(text).color(yellow()));
        return;
    }
    let rows = &snapshot.status.rows;
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    let shorts = names::shorten(&names);
    // Past the theme's twelve, a line a server (P38)
    let compact = rows.len() > gui.theme.space.compact_after;
    egui::ScrollArea::vertical().id_salt("servers").auto_shrink([false, false]).show(ui, |ui| {
        every_row(gui, ui, rows);
        ui.separator();
        for (i, row) in rows.iter().enumerate() {
            server_row(gui, ui, row, &shorts[i], i, compact);
            if !compact || gui.server_open == Some(row.id) {
                ui.separator();
            }
        }
    });
}

/// How the service is told which server: its slug, or its place (`#2`) when its name or slug is a word the service reads
/// as every server (`all`, `*`), as the console names it: a server called All is never every server (the audit of 7
/// December 2026, G9: its own row's Stop now stopped every server, with no countdown). Not in the list (it went):
/// `#0`, which names none.
pub(crate) fn named(gui: &Gui, row: &Row) -> String {
    if !service::fleet::means_all(&row.name) && !service::fleet::means_all(&row.slug) {
        return row.slug.clone();
    }
    match gui.rows().iter().position(|r| r.id == row.id) {
        Some(index) => format!("#{}", index + 1),
        None => "#0".to_string(),
    }
}

/// A server's start, stop, restart or cancel, as its buttons, the palette and the keys ask it: cutting a game short
/// with players on asks first (the question shows in its row), everything else goes at once.
pub(crate) fn server_do(gui: &mut Gui, row: &Row, action: Action, when: When, immediate: bool) {
    let players = row.players.unwrap_or(0);
    let reason = gui.reason.trim().to_string();
    let request = Request::Server { action, server: named(gui, row), when, immediate, reason };
    let needs_yes = immediate && players > 0 && matches!(action, Action::Stop | Action::Restart);
    if needs_yes {
        let what = if action == Action::Stop { "stop" } else { "restart" };
        let on = if players == 1 { "1 player is".to_string() } else { format!("{players} players are") };
        let question = format!("{on} on {}: {what} it now, with no countdown?", row.name);
        gui.confirm = Some(Confirm { server: row.id, request, question });
    } else {
        gui.confirm = None;
        gui.server_said.remove(&row.id);
        gui.ask(request, Asked::Server(row.id));
    }
}

/// Every server's start or restart (`huragok server start all`, `restart all`): restarting now with players on asks
/// first, as a server's own row does.
pub(crate) fn every_do(gui: &mut Gui, rows: &[Row], action: Action, when: When, immediate: bool) {
    let up = rows.iter().filter(|row| is_up(&row.phase)).count();
    let players: u32 = rows.iter().filter(|row| is_up(&row.phase)).filter_map(|row| row.players).sum();
    let reason = gui.reason.trim().to_string();
    let request = Request::Server { action, server: ALL.to_string(), when, immediate, reason };
    if immediate && players > 0 && action == Action::Restart {
        let on = if players == 1 { "1 player is".to_string() } else { format!("{players} players are") };
        let servers = if up == 1 { "the 1 server".to_string() } else { format!("the {up} servers") };
        let question = format!("{on} on {servers} up: restart every one now, with no countdown?");
        gui.confirm = Some(Confirm { server: EVERY, request, question });
    } else {
        gui.confirm = None;
        gui.server_said.remove(&EVERY);
        gui.ask(request, Asked::Server(EVERY));
    }
}

/// Say on a server (its id) or every server ([`EVERY`]): a `[Server]` line everyone on reads, through the same path
/// as `huragok say` (D27, P40), then one tally.
fn say_box(gui: &mut Gui, ui: &mut Ui, id: i64, server: &str, label: &str, send: &str) {
    ui.horizontal(|ui| {
        let text = gui.say.entry(id).or_default();
        let field = ui.label(label);
        ui.add(egui::TextEdit::singleline(text).hint_text("what everyone on reads, as a [Server] line").desired_width(360.0)).labelled_by(field.id);
        let words = text.trim().to_string();
        if ui.add_enabled(!words.is_empty(), egui::Button::new(send)).on_hover_text("then how many took it").clicked() {
            gui.say.remove(&id);
            gui.server_said.remove(&id);
            gui.ask(Request::Say { server: server.to_string(), text: words, by: String::new() }, Asked::Say(id));
        }
    });
}

/// What the every-server row's question and answer are kept under: no server's id is 0 (the database counts from 1).
pub(crate) const EVERY: i64 = 0;

/// What every server means to the service: each one, and for a restart each one that's up (`huragok server restart
/// all`).
const ALL: &str = "all";

/// The every-server row: start every server, or restart every one that's up (with a countdown, now, after the game,
/// when empty), as `huragok server start all` and `huragok server restart all` do. Restarting now with players on asks
/// first, as a server's own row does.
fn every_row(gui: &mut Gui, ui: &mut Ui, rows: &[Row]) {
    let open = gui.every_open;
    let up = rows.iter().filter(|row| is_up(&row.phase)).count();
    let players: u32 = rows.iter().filter(|row| is_up(&row.phase)).filter_map(|row| row.players).sum();
    ui.horizontal(|ui| {
        let name = RichText::new("Every server").strong().size(15.0);
        if ui.add(egui::Button::selectable(open, name)).clicked() {
            gui.every_open = !open;
            gui.confirm = None;
        }
        let on = match players {
            0 => String::new(),
            1 => ", 1 player on".to_string(),
            n => format!(", {n} players on"),
        };
        ui.label(RichText::new(format!("{up} of {} up{on}", rows.len())).color(look::DIM));
    });
    if !open {
        return;
    }
    ui.indent("every server", |ui| {
        ui.horizontal(|ui| {
            field(ui, "Reason for every server", &mut gui.reason, "what players read (optional)", 320.0);
        });
        let mut asked: Option<(Action, When, bool)> = None;
        ui.horizontal_wrapped(|ui| {
            let stopped = rows.len() - up;
            if ui.add_enabled(stopped > 0, egui::Button::new("Start all")).on_hover_text("every server that isn't up").clicked() {
                asked = Some((Action::Start, When::Now, false));
            }
            ui.separator();
            let any_up = up > 0;
            if ui.add_enabled(any_up, egui::Button::new("Restart all")).on_hover_text("every server that's up, with a countdown for the players on").clicked() {
                asked = Some((Action::Restart, When::Now, false));
            }
            if ui.add_enabled(any_up, egui::Button::new("Restart all now")).on_hover_text("every server that's up, no countdown").clicked() {
                asked = Some((Action::Restart, When::Now, true));
            }
            if ui.add_enabled(any_up, egui::Button::new("Restart all after the game")).clicked() {
                asked = Some((Action::Restart, When::AfterGame, false));
            }
            if ui.add_enabled(any_up, egui::Button::new("Restart all when empty")).clicked() {
                asked = Some((Action::Restart, When::WhenEmpty, false));
            }
        });
        if let Some((action, when, immediate)) = asked {
            every_do(gui, rows, action, when, immediate);
        }
        if let Some(confirm) = gui.confirm.clone().filter(|c| c.server == EVERY) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(confirm.question.as_str()).color(yellow()));
                if ui.button("Yes").clicked() {
                    gui.confirm = None;
                    gui.server_said.remove(&EVERY);
                    gui.ask(confirm.request.clone(), Asked::Server(EVERY));
                }
                if ui.button("No").clicked() {
                    gui.confirm = None;
                }
            });
        }
        said(ui, gui.server_said.get(&EVERY));
        ui.add_space(4.0);
        say_box(gui, ui, EVERY, ALL, "Say on every server", "Send to every server");
    });
}

fn server_row(gui: &mut Gui, ui: &mut Ui, row: &Row, short: &names::Short, index: usize, compact: bool) {
    let open = gui.server_open == Some(row.id);
    let busy = gui.busy.get(&row.id).cloned().unwrap_or_default();
    let shows = Shows {
        short,
        key: (index < 9).then_some(index + 1),
        open,
        unseen: gui.alerts.unseen_on(row.id),
        busy: &busy,
        minute: jiff::Timestamp::now().as_second().div_euclid(60),
        stripe: index % 2 == 1,
    };
    let response = rows::head(ui, gui.theme, row, &shows, compact);
    if response.clicked() {
        if open {
            gui.server_open = None;
        } else {
            gui.server_open = Some(row.id);
            gui.alerts.seen(row.id);
        }
        gui.confirm = None;
        gui.log_events = false;
    }
    if gui.scroll_to == Some(row.id) {
        gui.scroll_to = None;
        response.scroll_to_me(Some(egui::Align::TOP));
    }
    if !open {
        return;
    }
    ui.indent(("server", row.id), |ui| {
        if !row.detail.is_empty() {
            ui.label(RichText::new(row.detail.as_str()).color(look::DIM));
        }
        let up = row.uptime.map(|s| format!("up {}", span(s))).unwrap_or_else(|| "not up".into());
        let process = row.pid.map(|pid| format!("process {pid}")).unwrap_or_else(|| "no process".into());
        let facts = format!("port {} · {up} · {process} · console {} · {}", row.port, row.console, row.health);
        ui.label(RichText::new(facts).color(look::DIM));
        ui.label(RichText::new(format!("folder {}", row.folder)).color(look::DIM));
        // Its rounds record (P26), decided 4 December 2026: what it played lately, by map and mode
        if !row.rounds.is_empty() {
            ui.label(RichText::new(row.rounds.as_str()).color(look::DIM));
        }
        // The catalogue's warnings, each with what to do and a way to dismiss it; what else is wrong after them
        let mut dismiss = None;
        for warned in row.raised.iter().filter(|w| !w.dismissed) {
            ui.horizontal_wrapped(|ui| {
                let colour = if warned.wrong() { yellow() } else { look::DIM };
                ui.label(RichText::new(format!("{}: {}", warned.word(), warned.text)).color(colour));
                if ui.small_button("Dismiss").on_hover_text("hidden until what it's about changes, or until it clears").clicked() {
                    dismiss = Some(Request::Dismiss { server: named(gui, row), warning: warned.id.clone() });
                }
            });
            if !warned.fix.is_empty() {
                ui.indent(("fix", row.id, warned.id.as_str()), |ui| ui.label(RichText::new(warned.fix.as_str()).color(look::DIM)));
            }
        }
        let hidden = row.raised.iter().filter(|w| w.dismissed).count();
        if hidden > 0 && ui.small_button(format!("Show the {hidden} dismissed again")).clicked() {
            dismiss = Some(Request::Undismiss { server: named(gui, row) });
        }
        for warning in &row.warnings {
            ui.label(RichText::new(format!("! {warning}")).color(yellow()));
        }
        if let Some(request) = dismiss {
            gui.server_said.remove(&row.id);
            gui.ask(request, Asked::Server(row.id));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field(ui, "Reason", &mut gui.reason, "what players read (optional)", 320.0);
        });
        let up = is_up(&row.phase);
        let mut asked: Option<(Action, When, bool)> = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!up, egui::Button::new("Start")).clicked() {
                asked = Some((Action::Start, When::Now, false));
            }
            if ui.add_enabled(up, egui::Button::new("Stop")).on_hover_text("with a countdown for the players on").clicked() {
                asked = Some((Action::Stop, When::Now, false));
            }
            if ui.add_enabled(up, egui::Button::new("Stop now")).on_hover_text("no countdown").clicked() {
                asked = Some((Action::Stop, When::Now, true));
            }
            ui.separator();
            if ui.add_enabled(up, egui::Button::new("Restart")).on_hover_text("with a countdown for the players on").clicked() {
                asked = Some((Action::Restart, When::Now, false));
            }
            if ui.add_enabled(up, egui::Button::new("Restart now")).on_hover_text("no countdown").clicked() {
                asked = Some((Action::Restart, When::Now, true));
            }
            if ui.add_enabled(up, egui::Button::new("Restart after the game")).clicked() {
                asked = Some((Action::Restart, When::AfterGame, false));
            }
            if ui.add_enabled(up, egui::Button::new("Restart when empty")).clicked() {
                asked = Some((Action::Restart, When::WhenEmpty, false));
            }
            ui.separator();
            if ui.add_enabled(row.can_cancel, egui::Button::new("Cancel")).on_hover_text("call off the countdown or the planned restart").clicked() {
                asked = Some((Action::Cancel, When::Now, false));
            }
            ui.separator();
            // D32: the server's own shuffle, at random into even sizes (it wants teams and two players), on the ledger
            let shuffle = egui::Button::new("Shuffle teams");
            if ui.add_enabled(up && row.players.unwrap_or(0) >= 2, shuffle).on_hover_text("deal the players onto the teams again, at random, in even sizes").clicked() {
                gui.server_said.remove(&row.id);
                let server = named(gui, row);
                gui.ask(Request::Shuffle { server, by: String::new() }, Asked::Server(row.id));
            }
            // C2: team balance's rules run once, one player at a time until the teams are even (not the server's own)
            let balance = egui::Button::new("Balance teams once");
            let hover = "Vergil evens the teams once: at once on a gap of 2, one player at a time from the biggest team, dead players first";
            if ui.add_enabled(up && row.players.unwrap_or(0) >= 2, balance).on_hover_text(hover).clicked() {
                gui.server_said.remove(&row.id);
                let server = named(gui, row);
                gui.ask(Request::Balance { server, by: String::new() }, Asked::Server(row.id));
            }
        });
        if let Some((action, when, immediate)) = asked {
            server_do(gui, row, action, when, immediate);
        }
        if let Some(confirm) = gui.confirm.clone().filter(|c| c.server == row.id) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(confirm.question.as_str()).color(yellow()));
                if ui.button("Yes").clicked() {
                    gui.confirm = None;
                    gui.server_said.remove(&row.id);
                    gui.ask(confirm.request.clone(), Asked::Server(row.id));
                }
                if ui.button("No").clicked() {
                    gui.confirm = None;
                }
            });
        }
        said(ui, gui.server_said.get(&row.id));
        if up {
            let server = named(gui, row);
            say_box(gui, ui, row.id, &server, &format!("Say on {}", row.name), &format!("Send to {}", row.name));
        }
        crate::editors::server(gui, ui, row);
    });
}

// ---- Players ---------------------------------------------------------------------------------------------------------

/// How near someone on now is to what the search names (`None`: not): `#n` (`#n Server`), else Vergil's search (P11):
/// a name, a player ID's start, `tag:`, `team:`, `server:`, `id:`, a name a typo or two away. 0 is as typed.
fn search_score(player: &PlayerRow, search: &str) -> Option<usize> {
    let search = search.trim().to_lowercase();
    if let Some(rest) = search.strip_prefix('#') {
        let (number, server) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let it = number.parse::<u32>().is_ok_and(|n| n == player.number)
            && (server.trim().is_empty() || player.server.to_lowercase() == server.trim());
        return it.then_some(0);
    }
    let searched = vergil::search::Searched {
        name: &player.name,
        names: &[],
        tag: &player.service_tag,
        team: &player.team,
        server: &player.server,
        id: &player.id,
    };
    vergil::search::score(&vergil::search::terms(&search), &searched)
}

pub(crate) fn players(gui: &mut Gui, ui: &mut Ui) {
    heading(ui, Page::Players, "Who's on and who's been seen. Open one to warn, mute, kick or ban them, on every server.");
    if gui.not_answering(ui) {
        return;
    }
    let Some(snapshot) = gui.model.snapshot.clone() else { return };
    ui.horizontal(|ui| {
        let before = gui.search.clone();
        field(ui, "Find a player", &mut gui.search, "a name, a player ID, #4 (#4 Alpha), team:red, tag:, server:", 340.0);
        if gui.search != before {
            gui.search_changed = ui.input(|input| input.time);
        }
        ui.add_space(20.0);
        ips_switch(gui, ui);
    });
    ui.add_space(4.0);
    // As typed first, then a typo or two away (each said so)
    let mut on: Vec<(usize, &PlayerRow)> = snapshot.players.iter().filter_map(|p| search_score(p, &gui.search).map(|s| (s, p))).collect();
    on.sort_by_key(|(score, _)| *score);
    let seen: Vec<Seen> = gui.seen.iter().filter(|s| s.on.is_empty()).cloned().collect();
    egui::ScrollArea::vertical().id_salt("players").auto_shrink([false, false]).show(ui, |ui| {
        ui.label(RichText::new(format!("On now ({})", on.len())).strong().color(look::part_colour(Part::Vergil)));
        if on.is_empty() {
            ui.label(RichText::new(if snapshot.players.is_empty() { "Nobody is on." } else { "Nobody on now is called that." }).color(look::DIM));
        }
        for (score, player) in on {
            let mut notes = vec![player.rank.clone()];
            if player.muted {
                notes.push("muted".into());
            }
            if score > 0 {
                notes.push("near the name typed".into());
            }
            player_row(gui, ui, &player.id, &player.tag, &notes.join(", "));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(format!("Seen ({})", seen.len())).strong().color(look::part_colour(Part::Vergil)));
        if seen.is_empty() {
            ui.label(RichText::new("Nobody else seen matches.").color(look::DIM));
        }
        for player in &seen {
            let mut notes = Vec::new();
            if player.rank != "player" {
                notes.push(player.rank.clone());
            }
            if player.last_seen > 0 {
                notes.push(format!("last seen {}", gui.when(player.last_seen)));
            }
            match player.visits {
                0 => {}
                1 => notes.push("1 visit".into()),
                visits => notes.push(format!("{visits} visits")),
            }
            if !player.names.is_empty() {
                notes.push(format!("also {}", player.names.join(", ")));
            }
            if player.near {
                notes.push("near the name typed".into());
            }
            let short = player.player_id.get(..8).unwrap_or(&player.player_id);
            let label = format!("{} {short}", player.name);
            player_row(gui, ui, &player.player_id, &label, &notes.join(" · "));
        }
    });
}

/// Players' IPs (P30): hidden as the window opens; shown, they stay so until it closes, and the switch says so in
/// yellow all that time.
fn ips_switch(gui: &mut Gui, ui: &mut Ui) {
    let theme = gui.theme;
    let shown = gui.ips_shown;
    let (word, colour) = if shown { ("IPs shown", theme.yellow) } else { ("IPs hidden", theme.green) };
    ui.label(RichText::new(word).color(colour));
    if ui.button(if shown { "Hide IPs" } else { "Show IPs" }).clicked() {
        gui.ips_shown = !shown;
    }
    crate::overlays::key_cap(ui, theme, "X");
    if shown {
        ui.label(RichText::new("until this window closes: mind your stream").font(theme.body(theme.size.small)).color(theme.yellow));
    }
}

/// A player's glyph (P39, as picked): a pinwheel drawn from their player ID in Vergil's sky.
fn glyph(gui: &Gui, ui: &mut Ui, id: &str, px: f32) {
    let theme = gui.theme;
    let grid = art::pinwheel(id);
    let paint = art::glyph_paint(theme.sky, theme.sunken, px);
    let ppp = ui.ctx().pixels_per_point();
    let size = paint.size(&grid, ppp) + egui::vec2(12.0, 12.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, theme.corners(), theme.sunken);
    art::draw(ui, &grid, rect.min + egui::vec2(6.0, 6.0), &paint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "their glyph, drawn from their player ID"));
}

fn player_row(gui: &mut Gui, ui: &mut Ui, id: &str, label: &str, notes: &str) {
    let open = gui.player_open.as_deref() == Some(id);
    ui.horizontal(|ui| {
        if ui.add(egui::Button::selectable(open, RichText::new(label).strong())).clicked() {
            gui.player_open = if open { None } else { Some(id.to_string()) };
        }
        ui.label(RichText::new(notes).color(look::DIM));
    });
    if !open {
        return;
    }
    ui.indent(("player", id), |ui| {
        // The dossier's head: their glyph, their player ID whole, their IP as the switch says
        ui.horizontal(|ui| {
            glyph(gui, ui, id, gui.theme.space.glyph_px[0]);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("player ID {id}")).monospace().color(look::DIM));
                let ip = gui.edit.cards.get(id).map(|card| card.ip.clone()).unwrap_or_default();
                let shown = clean::mask_address(&ip, gui.ips_shown);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("IP").color(look::DIM));
                    let colour = if gui.ips_shown || ip.is_empty() { look::TEXT } else { look::DIM };
                    ui.label(RichText::new(shown).monospace().color(colour));
                    if !gui.ips_shown && !ip.is_empty() {
                        ui.label(RichText::new("hidden (X shows IPs)").small().color(look::DIM));
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            field(ui, "Reason", &mut gui.player_reason, "what they read, and the record keeps", 300.0);
            field(ui, "Time", &mut gui.player_time, "30m, 7d, perm", 90.0);
        });
        // P15: what Mute silences, and a shadow mute (they aren't told; what they say looks sent to them)
        ui.horizontal(|ui| {
            ui.label(RichText::new("Mute silences").color(look::DIM));
            for (kind, title) in [("", "voice and text"), ("voice", "voice"), ("text", "text")] {
                if ui.selectable_label(gui.player_mute == kind, title).clicked() {
                    gui.player_mute = kind.to_string();
                }
            }
            ui.checkbox(&mut gui.player_shadow, "Shadow").on_hover_text("They aren't told: their chat looks sent and their microphone works, but nobody else hears them (staff with the server's Mod role or above read them, tagged)");
        });
        let mut asked: Option<Request> = None;
        // A lift, or clearing their strikes: asked first, beside the buttons (decided 22 December 2026; the
        // audit of 7 December 2026, G3): the question, and what's sent on yes
        let mut lift: Option<(String, Request)> = None;
        let who = gui.edit.cards.get(id).map(|card| card.name.clone()).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| label.to_string());
        let reason = gui.player_reason.trim().to_string();
        let time = Some(gui.player_time.trim().to_string()).filter(|t| !t.is_empty());
        let (mute_kind, shadow) = (gui.player_mute.clone(), gui.player_shadow);
        let act = |what: &str, timed: bool| Request::Moderate {
            what: what.to_string(),
            player: id.to_string(),
            time: if timed { time.clone() } else { None },
            reason: reason.clone(),
            by: String::new(),
            kind: if what == "mute" { mute_kind.clone() } else { String::new() },
            shadow: what == "mute" && shadow,
        };
        ui.horizontal_wrapped(|ui| {
            for (what, title, timed) in [
                ("warn", "Warn", false),
                ("mute", "Mute", true),
                ("unmute", "Unmute", false),
                ("kick", "Kick", true),
                ("pardon", "Pardon", false),
                ("ban", "Ban", true),
                ("unban", "Unban", false),
            ] {
                if ui.button(title).clicked() {
                    match what {
                        "unmute" => lift = Some((format!("Unmute {who}? Their mute is lifted on every server."), act(what, timed))),
                        "pardon" => lift = Some((format!("Pardon {who}? Their kick is lifted on every server, so they may join again."), act(what, timed))),
                        "unban" => lift = Some((format!("Unban {who}? Their ban is lifted on every server."), act(what, timed))),
                        _ => asked = Some(act(what, timed)),
                    }
                }
            }
            ui.separator();
            if ui.button("Strikes").clicked() {
                asked = Some(Request::Strikes { player: id.to_string(), clear: false, rule: None, reason: String::new() });
            }
            if ui.button("Clear strikes").clicked() {
                let question = format!(
                    "Clear {who}'s strikes on every word rule? Their ladder starts again from its first step, and the mutes and kicks Vergil gave for them are lifted on every server. Nothing puts them back."
                );
                lift = Some((question, Request::Strikes { player: id.to_string(), clear: true, rule: None, reason: reason.clone() }));
            }
            // P12: let through the VPN block on every server (the reason is its note), or the allowance taken back
            ui.separator();
            if ui.button("Allow through VPN").clicked() {
                asked = Some(Request::Vpn { allow: true, target: id.to_string(), note: reason.clone(), by: String::new() });
            }
            if ui.button("Revoke VPN").clicked() {
                let question = format!("Take {who}'s way through the VPN block back? On every server, a VPN keeps them out again.");
                lift = Some((question, Request::Vpn { allow: false, target: id.to_string(), note: String::new(), by: String::new() }));
            }
        });
        if let Some((question, request)) = lift {
            crate::editors::ask_first_to(gui, &format!("card:{id}"), Asked::Player(id.to_string()), question, request);
        }
        crate::editors::sure(gui, ui, &format!("card:{id}"));
        // D32: moved to a team wherever they're on (the game says in chat whether it went), on the ledger
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Move to").color(look::DIM));
            for team in vergil::command::TEAMS {
                let title: String = team.chars().take(1).flat_map(char::to_uppercase).chain(team.chars().skip(1)).collect();
                if ui.small_button(title).on_hover_text(format!("the console's team {team}, on the server they're on")).clicked() {
                    asked = Some(Request::Team { player: id.to_string(), team: team.to_string(), by: String::new() });
                }
            }
        });
        ui.label(RichText::new("A ban with a time is a kick that long; a mute or kick with none is the server's own.").small().color(look::DIM));
        if let Some(request) = asked {
            gui.player_said.remove(id);
            gui.edit.sure = None;
            gui.ask(request, Asked::Player(id.to_string()));
        }
        said(ui, gui.player_said.get(id));
        crate::editors::player(gui, ui, id);
    });
}

// ---- Moderation ------------------------------------------------------------------------------------------------------

fn lift_key(entry: &InForce) -> String {
    format!("{}:{}", entry.kind, entry.id)
}

/// The findings (D35): what Vergil noticed for staff to look at, newest first, each with the chat around it and Seen;
/// then whether each type that may act does, through which word rule (P16).
fn findings(gui: &mut Gui, ui: &mut Ui, findings: &[FindingLine], acts: &[ActRow], rules: &[RuleRow]) {
    let unseen = findings.iter().filter(|f| f.review && f.seen.is_none()).count();
    ui.label(
        RichText::new(
            "What Vergil noticed for staff to look at: calls for staff and accusations in chat, kick votes, kill bursts and rates, the server's anti-cheat. Each is posted to Discord's staff channel with the chat around it, once the findings feed is on there.",
        )
        .small()
        .color(look::DIM),
    );
    ui.horizontal(|ui| {
        if unseen > 0 && ui.button("Mark all seen").on_hover_text("Every finding marked seen, by you (!clearfindings all)").clicked() {
            gui.lift_said.remove("findings");
            gui.ask(Request::ClearFindings { what: "all".into(), by: String::new() }, Asked::Lift("findings".into()));
        }
    });
    said(ui, gui.lift_said.get("findings"));
    if findings.is_empty() {
        ui.label(RichText::new("Nothing noticed yet.").color(look::DIM));
    }
    for f in findings {
        let key = format!("finding:{}", f.id);
        // Wrapped: a long title never pushes Seen out of the window (the audit of 7 December 2026, G10)
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(gui.when(f.time)).monospace().color(look::DIM));
            let (word, colour) = match (f.review, f.seen.is_some()) {
                (_, true) => ("SEEN", look::DIM),
                (true, false) => ("REVIEW", yellow()),
                (false, false) => ("HIGHLIGHT", look::colour(Colour::Cyan)),
            };
            ui.label(RichText::new(word).monospace().color(colour));
            if !f.server.is_empty() {
                ui.label(RichText::new(f.server.clone()).color(look::DIM));
            }
            ui.label(RichText::new(gui.shown(&f.title)).strong());
            if !f.unverified.is_empty() {
                ui.label(RichText::new("unverified").small().color(yellow())).on_hover_text(format!("Read from what the server's version couldn't be checked on: {}", f.unverified));
            }
            if f.seen.is_none() && ui.button("Seen").on_hover_text(format!("Finding {} marked seen, by you (!clearfindings {})", f.id, f.id)).clicked() {
                gui.lift_said.remove(&key);
                gui.ask(Request::ClearFindings { what: f.id.to_string(), by: String::new() }, Asked::Lift(key.clone()));
            }
        });
        said(ui, gui.lift_said.get(&key));
        egui::CollapsingHeader::new(RichText::new(format!("Finding {}: what's behind it", f.id)).small()).id_salt(&key).show(ui, |ui| {
            ui.label(gui.shown(&f.detail).into_owned());
            if !f.acted.is_empty() {
                ui.label(RichText::new(format!("Acted on: {}", gui.shown(&f.acted))).color(yellow()));
            }
            if let Some(ticket) = f.ticket {
                ui.label(RichText::new(format!("Posted on Discord as ticket {ticket}: kept for good.")).color(look::DIM));
            }
            if let Some(seen) = f.seen {
                ui.label(RichText::new(format!("Seen by {} at {}.", f.seen_by, gui.when(seen))).color(look::DIM));
            }
            if f.review {
                let status = match f.capture.as_str() {
                    "collecting" => "The chat around it (the 2 minutes after it are still coming in):",
                    _ => "The chat around it (up to 20 lines either side, within 2 minutes):",
                };
                ui.label(RichText::new(status).strong());
                for gap in &f.gaps {
                    ui.label(RichText::new(gap).small().color(yellow()));
                }
                if f.evidence.is_empty() {
                    ui.label(RichText::new("No player said anything around it.").color(look::DIM));
                }
                for line in &f.evidence {
                    ui.horizontal(|ui| {
                        let place = match line.at.as_str() {
                            "trigger" => RichText::new("THIS").monospace().color(yellow()),
                            "after" => RichText::new("AFTER").monospace().color(look::DIM),
                            _ => RichText::new("BEFORE").monospace().color(look::DIM),
                        };
                        ui.label(RichText::new(gui.when(line.time)).monospace().color(look::DIM));
                        ui.label(place);
                        ui.label(RichText::new(format!("{} ({})", line.name, line.channel)).strong());
                        ui.label(gui.shown(&line.text).into_owned());
                    });
                }
            }
        });
    }
    egui::CollapsingHeader::new(RichText::new("Act on findings").strong()).id_salt("act on findings").show(ui, |ui| {
        ui.label(
            RichText::new("Off (report only) by default. On, a finding gives a strike on the word rule picked, as Vergil's own: its steps, the ledger, the strike's card. Only findings about a player's own play act; calls for staff and accusations never do. A rule with no words is a ladder only strikes climb.")
                .small()
                .color(look::DIM),
        );
        for act in acts {
            let key = format!("act:{}", act.kind);
            let current = act.rule.and_then(|id| rules.iter().find(|r| r.id == id)).map_or_else(
                || act.rule.map_or_else(|| "Report only".to_string(), |id| format!("rule {id} (not in force)")),
                |r| format!("{} ({})", r.name, r.steps_text),
            );
            ui.horizontal(|ui| {
                // Read by its label (a screen reader, and the tests)
                let label = ui.label(RichText::new(format!("{}:", act.said)).strong());
                let mut picked: Option<Option<i64>> = None;
                let shown = egui::ComboBox::new(&key, "").selected_text(current).show_ui(ui, |ui| {
                    if ui.selectable_label(act.rule.is_none(), "Report only").clicked() {
                        picked = Some(None);
                    }
                    for rule in rules {
                        if ui.selectable_label(act.rule == Some(rule.id), format!("{} ({})", rule.name, rule.steps_text)).clicked() {
                            picked = Some(Some(rule.id));
                        }
                    }
                });
                shown.response.labelled_by(label.id);
                if let Some(rule) = picked.filter(|rule| *rule != act.rule) {
                    gui.lift_said.remove(&key);
                    gui.ask(Request::Setting { key: act.key.clone(), value: rule.map(|id| id.to_string()) }, Asked::Lift(key.clone()));
                }
            });
            said(ui, gui.lift_said.get(&key));
        }
    });
}

pub(crate) fn moderation(gui: &mut Gui, ui: &mut Ui) {
    heading(ui, Page::Moderation, "Vergil's findings, what's in force on every server, the ledger, and Vergil's word rules, banned names and event rules (interval messages among them), each edited here.");
    if gui.not_answering(ui) {
        return;
    }
    let Some(moderation) = gui.moderation.clone() else {
        ui.label(RichText::new("Reading the lists…").color(look::DIM));
        return;
    };
    egui::ScrollArea::vertical().id_salt("moderation").auto_shrink([false, false]).show(ui, |ui| {
        let unseen = moderation.findings.iter().filter(|f| f.review && f.seen.is_none()).count();
        // Open as the page opens while something waits for review
        egui::CollapsingHeader::new(RichText::new(format!("Findings ({unseen} to review)")).strong()).id_salt("findings").default_open(unseen > 0).show(ui, |ui| {
            findings(gui, ui, &moderation.findings, &moderation.acts, &moderation.rules);
        });
        egui::CollapsingHeader::new(RichText::new(format!("In force ({})", moderation.in_force.len())).strong()).id_salt("in force").default_open(true).show(ui, |ui| {
            if moderation.in_force.is_empty() {
                ui.label(RichText::new("Nothing is in force: no bans, kicks or mutes.").color(look::DIM));
            }
            for entry in &moderation.in_force {
                let key = lift_key(entry);
                // Wrapped: a long reason never pushes the row's button out of the window, where it can't be reached
                // (the audit of 7 December 2026, G10: a 220-character reason put Lift the ban at x 1557 of 1180)
                ui.horizontal_wrapped(|ui| {
                    let kind = match (entry.kind.as_str(), entry.waiting) {
                        ("mute", true) => "MUTE (when back)".to_string(),
                        ("vpn", _) => "VPN OK".to_string(),
                        (kind, _) => kind.to_uppercase(),
                    };
                    let colour = if entry.kind == "ban" { red() } else { look::colour(Colour::Cyan) };
                    ui.label(RichText::new(kind).monospace().color(colour));
                    // An address (a ban's, a VPN allowance's) hidden as blocks in the monospace face, as the dossier's is
                    if entry.name.is_empty() {
                        ui.label(RichText::new(clean::mask_address(&entry.ip, gui.ips_shown)).monospace().strong());
                    } else {
                        ui.label(RichText::new(entry.name.clone()).strong());
                    }
                    let until = match (entry.kind.as_str(), entry.until) {
                        ("vpn", _) => "through the VPN block".to_string(),
                        (_, None) => "for good".to_string(),
                        (_, Some(until)) => format!("until {}", gui.when(until)),
                    };
                    let mut text = format!("by {} · {until}", entry.by);
                    if !entry.reason.is_empty() {
                        text.push_str(&format!(" · {}", entry.reason));
                    }
                    ui.label(RichText::new(gui.shown(&text)).color(look::DIM));
                    let title = match entry.lift.as_str() {
                        "unban" => "Lift the ban",
                        "pardon" => "Pardon",
                        "vpnrevoke" => "Revoke",
                        _ => "Unmute",
                    };
                    if ui.button(title).clicked() {
                        let request = if entry.lift == "vpnrevoke" {
                            Request::Vpn { allow: false, target: entry.target.clone(), note: String::new(), by: String::new() }
                        } else {
                            Request::Moderate { what: entry.lift.clone(), player: entry.target.clone(), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false }
                        };
                        // Asked first, beside the row (decided 22 December 2026; the audit of 7 December
                        // 2026, G3); an address is never written in the question
                        let who = if entry.name.is_empty() { "this address".to_string() } else { entry.name.clone() };
                        let question = match entry.lift.as_str() {
                            "unban" => format!("Lift the ban on {who}? It's lifted on every server."),
                            "pardon" => format!("Pardon {who}? Their kick is lifted on every server, so they may join again."),
                            "vpnrevoke" => format!("Take {who}'s way through the VPN block back? On every server, a VPN keeps them out again."),
                            _ => format!("Unmute {who}? Their mute is lifted on every server."),
                        };
                        crate::editors::ask_first_to(gui, &format!("lift:{key}"), Asked::Lift(key.clone()), question, request);
                    }
                });
                crate::editors::sure(gui, ui, &format!("lift:{key}"));
                said(ui, gui.lift_said.get(&key));
            }
        });
        // P12, P13: an address or range let through the VPN block on every server, or checked: why it can or can't join.
        // Typed hidden while IPs are (P30), and the answers never name it
        egui::CollapsingHeader::new(RichText::new("VPN block").strong()).id_salt("vpn").show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = ui.label("Address or range");
                ui.add(egui::TextEdit::singleline(&mut gui.vpn_address).hint_text("203.0.113.5 or 198.51.100.0/24").password(!gui.ips_shown).desired_width(220.0))
                    .labelled_by(label.id);
                field(ui, "Note", &mut gui.vpn_note, "why, kept beside it", 220.0);
            });
            ui.horizontal(|ui| {
                let address = gui.vpn_address.trim().to_string();
                if ui.button("Allow through the VPN block").on_hover_text("On every server: players at this address join through a VPN anyway").clicked() && !address.is_empty() {
                    gui.lift_said.remove("vpn");
                    gui.ask(Request::Vpn { allow: true, target: address.clone(), note: gui.vpn_note.trim().to_string(), by: String::new() }, Asked::Lift("vpn".into()));
                }
                if ui.button("Check this address").on_hover_text("Why it can or can't join: which VPN list it's on, on each server").clicked() && !address.is_empty() {
                    gui.lift_said.remove("vpn");
                    gui.ask(Request::CheckIp { ip: address, by: String::new() }, Asked::Lift("vpn".into()));
                }
            });
            said(ui, gui.lift_said.get("vpn"));
            ui.label(RichText::new("A player is let through from their page (Players). What's allowed is under In force, each with Revoke.").small().color(look::DIM));
        });
        egui::CollapsingHeader::new(RichText::new(format!("The ledger ({} newest)", moderation.ledger.len())).strong()).id_salt("ledger").default_open(true).show(ui, |ui| {
            if moderation.ledger.is_empty() {
                ui.label(RichText::new("Nothing on the record yet.").color(look::DIM));
            }
            for row in &moderation.ledger {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(gui.when(row.time)).monospace().color(look::DIM));
                    ui.label(RichText::new(row.kind.to_uppercase()).monospace().color(look::colour(Colour::Cyan)));
                    ui.label(RichText::new(gui.shown(&row.name)).strong());
                    let mut text = format!("by {}", row.by);
                    if !row.server.is_empty() {
                        text.push_str(&format!(" on {}", row.server));
                    }
                    if let Some(seconds) = row.duration {
                        text.push_str(&format!(" · {}", span(seconds.max(0).unsigned_abs())));
                    }
                    if !row.reason.is_empty() {
                        text.push_str(&format!(" · {}", row.reason));
                    }
                    if row.dry_run {
                        text.push_str(" · dry run: only recorded");
                    }
                    ui.label(RichText::new(gui.shown(&text)).color(look::DIM));
                    if !row.ok {
                        ui.label(RichText::new("failed").color(red()));
                    }
                });
            }
        });
        egui::CollapsingHeader::new(RichText::new(format!("Word rules ({})", moderation.rules.len())).strong()).id_salt("rules").show(ui, |ui| {
            crate::editors::rules(gui, ui, &moderation.rules);
        });
        egui::CollapsingHeader::new(RichText::new(format!("Banned names ({})", moderation.names.len())).strong()).id_salt("names").show(ui, |ui| {
            crate::editors::names(gui, ui, &moderation.names);
        });
        // The event rules (E9 stage 6): read with the lists, edited here as `huragok event-rules` and Discord edit them
        if let Some(view) = gui.event_rules.clone() {
            let on = view.rules.iter().filter(|r| r.rule.on).count();
            egui::CollapsingHeader::new(RichText::new(format!("Event rules ({}, {on} on)", view.rules.len())).strong()).id_salt("event rules").show(ui, |ui| {
                crate::rules_editor::event_rules(gui, ui, &view);
            });
        }
        // Interval messages are timer rules (decided 4 December 2026): where to find them, said once
        ui.label(
            RichText::new("Interval messages are event rules: each interval's messages are one timer rule, “Interval messages, every N minutes”, edited under Event rules.")
                .small()
                .color(look::DIM),
        );
        let commands = gui.commands.clone();
        let changed = commands.iter().filter(|c| c.changed).count();
        egui::CollapsingHeader::new(RichText::new(format!("Who may use each command ({} commands, {changed} changed)", commands.len())).strong()).id_salt("commands").show(ui, |ui| {
            crate::editors::commands(gui, ui, &commands);
        });
    });
}

// ---- Discord ---------------------------------------------------------------------------------------------------------

pub(crate) fn discord(gui: &mut Gui, ui: &mut Ui) {
    heading(ui, Page::Discord, "The bot: where it stands, its Discord, each server's feed, and what's posted where (set here, or in Discord with /huragok setup).");
    if gui.not_answering(ui) {
        return;
    }
    let Some(view) = gui.discord.clone() else {
        ui.label(RichText::new("Reading the bot…").color(look::DIM));
        return;
    };
    egui::ScrollArea::vertical().id_salt("discord").auto_shrink([false, false]).show(ui, |ui| {
        let (state, colour) = if view.mode != "bot" {
            ("The bot is off.".to_string(), look::DIM)
        } else if view.online {
            (format!("Online as {} in {}", view.bot, view.guild), green())
        } else {
            (format!("Not online: {}", view.phase), yellow())
        };
        ui.label(RichText::new(state).size(16.0).color(colour));
        if let Some(slow) = &view.slow {
            ui.label(RichText::new(format!("Discord asked it to wait: {slow}")).color(yellow()));
        }
        for problem in &view.problems {
            ui.label(RichText::new(format!("! {problem}")).color(red()));
        }
        for refused in &view.blocked {
            ui.label(RichText::new(format!("Discord refused: {refused}")).color(red()));
        }
        ui.add_space(6.0);
        let guild = if view.guild_id.is_empty() {
            "none picked yet: make a claim code below and type /huragok claim in the Discord it's for".to_string()
        } else if view.guild.is_empty() {
            view.guild_id.clone()
        } else {
            format!("{} ({})", view.guild, view.guild_id)
        };
        ui.label(format!("Its Discord: {guild}"));
        ui.label(format!("Token: {}", if view.has_token { "kept" } else { "not set" }));
        if !view.invite.is_empty() {
            // D27: as soon as the token is set, the invite asking for exactly what the features turned on need
            ui.horizontal_wrapped(|ui| {
                ui.label("Invite it to your Discord, asking for exactly what's on:");
                if ui.button("Copy the invite link").on_hover_text(view.invite.as_str()).clicked() {
                    ui.ctx().copy_text(view.invite.clone());
                    gui.discord_said = Some((true, "The invite link is copied: open it in a browser and pick your Discord.".into()));
                }
            });
        }
        ui.label(RichText::new(format!("Logins today: {} · waiting to go: {}", view.logins_today, view.waiting)).color(look::DIM));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if view.mode == "bot" {
                if ui.button("Switch the bot off").clicked() {
                    gui.ask(Request::DiscordSwitch { on: false }, Asked::DiscordDone);
                }
            } else if ui.button("Switch the bot on").clicked() {
                gui.ask(Request::DiscordSwitch { on: true }, Asked::DiscordDone);
            }
            if ui.button("Make a claim code").clicked() {
                gui.ask(Request::DiscordClaim, Asked::DiscordDone);
            }
        });
        ui.horizontal(|ui| {
            let label = ui.label("The bot's token");
            ui.add(egui::TextEdit::singleline(&mut gui.discord_token).password(true).desired_width(260.0).hint_text("from the Developer Portal"))
                .labelled_by(label.id);
            if ui.add_enabled(!gui.discord_token.trim().is_empty(), egui::Button::new("Keep the token")).clicked() {
                let token = std::mem::take(&mut gui.discord_token);
                gui.ask(Request::DiscordToken { token: service::ipc::Secret(token) }, Asked::DiscordDone);
            }
        });
        // Several Huragoks side by side (portable folders): one bot each, never one token shared (D6)
        ui.label(RichText::new(crate::BOT_OF_ITS_OWN).color(look::DIM));
        said(ui, gui.discord_said.as_ref());
        ui.add_space(8.0);
        crate::editors::discord(gui, ui, &view);
    });
}

// ---- Huragok ---------------------------------------------------------------------------------------------------------

/// The self-test (D19): `huragok selftest` run by this program apart from the window, its summary and where its report
/// is shown here once it's done.
fn selftest(gui: &mut Gui, ui: &mut Ui) {
    let state = gui.selftest.lock().map(|state| state.clone()).unwrap_or_default();
    ui.horizontal(|ui| {
        let running = state == crate::SelfTest::Running;
        if ui.add_enabled(!running, egui::Button::new("Run the self-test")).on_hover_text("checks this install end to end, and writes a report you can send").clicked() {
            run_apart(&gui.selftest, &gui.named, "selftest", 2);
        }
        if running {
            ui.label(RichText::new("checking… (a hidden server may be started and stopped)").color(look::DIM));
        }
    });
    if let crate::SelfTest::Done(ok, text) = state {
        for line in text.lines() {
            ui.label(RichText::new(line).color(if ok { green() } else { red() }));
        }
    }
}

/// `huragok <command> --data <data>` run by this program apart from the window (the self-test, a report), `data` the
/// folder as named (`Gui::named`): its last `tail` lines shown once it's done.
pub(crate) fn run_apart(shared: &std::sync::Arc<std::sync::Mutex<crate::SelfTest>>, data: &str, what: &'static str, tail: usize) {
    let shared = shared.clone();
    if let Ok(mut state) = shared.lock() {
        *state = crate::SelfTest::Running;
    }
    let data = data.to_owned();
    std::thread::spawn(move || {
        let mut command = match std::env::current_exe() {
            Ok(program) => std::process::Command::new(program),
            Err(error) => {
                if let Ok(mut state) = shared.lock() {
                    *state = crate::SelfTest::Done(false, format!("couldn't find the program: {error}"));
                }
                return;
            }
        };
        command.arg(what).arg("--data").arg(&data).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Windows' CREATE_NO_WINDOW (winbase.h): no console opens for it
            command.creation_flags(0x0800_0000);
        }
        let done = match command.output() {
            Ok(output) => ran(what, output.status.success(), output.status.code(), &output.stdout, &output.stderr, tail),
            Err(error) => crate::SelfTest::Done(false, format!("`huragok {what}` couldn't run: {error}")),
        };
        if let Ok(mut state) = shared.lock() {
            *state = done;
        }
    });
}

/// What a command run apart said: the last `tail` lines it wrote, each cleaned on its own (what a server or player
/// wrote never reaches the screen raw); when it failed, what it said on its error output too, or that it failed with
/// its exit code (the audit of 7 December 2026, G13: a report that couldn't be written, a full disk, said nothing).
fn ran(what: &str, success: bool, code: Option<i32>, stdout: &[u8], stderr: &[u8], tail: usize) -> crate::SelfTest {
    let last = |bytes: &[u8]| -> Vec<String> {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
        lines[lines.len().saturating_sub(tail)..].iter().map(|line| crate::clean::cleaned(line.to_string())).collect()
    };
    let mut said = last(stdout);
    if !success {
        said.extend(last(stderr));
        if said.is_empty() {
            let code = code.map_or_else(|| "it was stopped".to_string(), |code| format!("exit code {code}"));
            said.push(format!("`huragok {what}` failed ({code}) and said nothing more"));
        }
    }
    crate::SelfTest::Done(success, said.join("\n"))
}

/// Huragok's own updates (D25): this version, a new one out and what changed, Install (the servers keep running; a
/// version that doesn't start within 2 minutes is put back), a look now, and the two settings that steer them.
fn updates(gui: &mut Gui, ui: &mut Ui, update: &service::ipc::UpdateView) {
    ui.label(RichText::new("Updates").strong());
    if !update.text.is_empty() {
        ui.label(RichText::new(&update.text).color(yellow()));
        if !update.page.is_empty() {
            ui.hyperlink_to("What's new", &update.page);
        }
    } else if update.looking {
        let when = update.looked_at.map(|at| format!(" (GitHub asked {})", gui.when(at))).unwrap_or_default();
        ui.label(format!("Huragok {} is the newest version{when}.", update.current));
    } else {
        ui.label(RichText::new("This Huragok doesn't look for updates.").color(look::DIM));
    }
    for (problem, words) in [(&update.error, "Couldn't ask GitHub: "), (&update.failed, "Not tried again by itself: "), (&update.held, "Nothing is installed while ")] {
        if !problem.is_empty() {
            ui.label(RichText::new(format!("{words}{problem}")).color(red()));
        }
    }
    ui.horizontal(|ui| {
        if update.looking && ui.add_enabled(!update.installing, egui::Button::new("Look now")).clicked() {
            gui.update_said = None;
            gui.ask(Request::Update { install: false }, Asked::Update);
        }
        if !update.version.is_empty() {
            let install = egui::Button::new(format!("Install Huragok {}", update.version));
            let hint = "The servers keep running while it updates; one that doesn't start within 2 minutes is put back.";
            if ui.add_enabled(update.can_install && !update.installing, install).on_hover_text(hint).clicked() {
                gui.update_said = None;
                gui.ask(Request::Update { install: true }, Asked::Update);
            }
        }
    });
    let auto = if update.auto { "installs new versions by itself at a quiet moment" } else { "says a new version is out and waits for Install" };
    let beta = if update.beta { "betas too" } else { "full releases only" };
    ui.label(RichText::new(format!("It {auto}; {beta} (Install Huragok's updates by itself, Huragok's betas: below).")).small().color(look::DIM));
    said(ui, gui.update_said.as_ref());
}

pub(crate) fn huragok(gui: &mut Gui, ui: &mut Ui) {
    heading(ui, Page::Huragok, "Huragok itself: where it keeps things, its own few settings, and stopping it.");
    egui::ScrollArea::vertical().id_salt("huragok").auto_shrink([false, false]).show(ui, |ui| {
        let status = gui.model.snapshot.as_ref().map(|s| s.status.clone());
        match (&status, gui.model.up()) {
            (Some(status), true) => {
                ui.label(RichText::new(format!("Huragok {} · running (process {})", status.version, status.pid)).size(16.0).color(green()));
                ui.label(format!("Data folder: {}", status.data));
                ui.label(format!("Servers folder: {}", status.servers_folder));
                for problem in &status.problems {
                    ui.label(RichText::new(format!("! {problem}")).color(red()));
                }
            }
            _ => {
                ui.label(RichText::new(format!("Huragok {}", env!("CARGO_PKG_VERSION"))).size(16.0));
                ui.label(format!("Data folder: {}", gui.data));
                gui.not_answering(ui);
            }
        }
        ui.add_space(10.0);
        if gui.model.up() {
            if !gui.confirm_stop {
                if ui.button("Stop Huragok").clicked() {
                    gui.confirm_stop = true;
                    gui.stop_said = None;
                }
            } else {
                ui.label(
                    RichText::new("Stop Huragok? Its servers keep running, but unwatched: nothing restarts them or moderates them until Huragok starts again.")
                        .color(yellow()),
                );
                ui.horizontal(|ui| {
                    if ui.button("Yes, stop Huragok").clicked() {
                        gui.confirm_stop = false;
                        gui.ask(Request::Stop, Asked::Stop);
                    }
                    if ui.button("No").clicked() {
                        gui.confirm_stop = false;
                    }
                });
            }
            ui.label(RichText::new("Closing this window leaves Huragok running.").small().color(look::DIM));
        }
        said(ui, gui.stop_said.as_ref());
        if let (Some(status), true) = (&status, gui.model.up()) {
            ui.add_space(10.0);
            updates(gui, ui, &status.update);
        }
        ui.add_space(10.0);
        selftest(gui, ui);
        if gui.model.up() {
            ui.add_space(14.0);
            crate::editors::settings(gui, ui);
        }
        crate::keeping::sections(gui, ui);
        if gui.model.up() {
            ui.add_space(14.0);
            art_and_sounds(gui, ui);
        }
        ui.add_space(14.0);
        about(gui, ui);
    });
}

/// The art and sounds (D40, P43): Huragok's own is drawn in code; the host's own file goes in its place, kept in the
/// database. A pack, the separate Halo pack among them, is a set of these.
fn art_and_sounds(gui: &mut Gui, ui: &mut Ui) {
    let kept = gui.model.snapshot.as_ref().map(|s| s.art.clone()).unwrap_or_default();
    let title = format!("Art and sounds ({} of {} your own)", kept.len(), service::art::SLOTS.len());
    egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt("art").show(ui, |ui| {
        ui.label(
            RichText::new(
                "Huragok's own art is drawn in code. Put your own picture (PNG or JPEG) or sound (WAV) in its place: type \
                 the file's path, then Load. It's kept in Huragok's database, not as a file.",
            )
            .color(look::DIM),
        );
        for slot in service::art::SLOTS {
            let row = kept.iter().find(|a| a.slot == slot.key);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(slot.key).monospace().color(look::part_colour(Part::Huragok)));
                ui.label(RichText::new(slot.what).color(look::DIM));
                let now = match row {
                    None => "Huragok's own".to_string(),
                    Some(a) if a.source == "own" => format!("yours: {}, {} KB", a.name, (a.size + 1023) / 1024),
                    Some(a) => format!("{}, from {}", a.name, a.source.trim_start_matches("pack:")),
                };
                ui.label(RichText::new(now).color(if row.is_some() { look::colour(Colour::Cyan) } else { look::TEXT }));
            });
            ui.indent(("art", slot.key), |ui| {
                ui.horizontal(|ui| {
                    let path = gui.art_paths.entry(slot.key.to_string()).or_default();
                    field(ui, &format!("File for {}", slot.key), path, "C:/pictures/mine.png", 320.0);
                    let file = path.trim().to_string();
                    if ui.add_enabled(!file.is_empty(), egui::Button::new(format!("Load into {}", slot.key))).clicked() {
                        gui.edit.said.remove(&format!("art:{}", slot.key));
                        gui.art_paths.remove(slot.key);
                        gui.ask(Request::ArtLoad { slot: slot.key.into(), file }, Asked::Edit(format!("art:{}", slot.key)));
                    }
                    if row.is_some() && ui.button(format!("Huragok's own {}", slot.key)).on_hover_text("takes yours off; nothing else changes").clicked() {
                        gui.ask(Request::ArtRemove { slot: slot.key.into() }, Asked::Edit(format!("art:{}", slot.key)));
                    }
                });
                if slot.kind == service::art::Kind::Sound {
                    let own = crate::theme::ALERT_SOUND;
                    let says = format!(
                        "Huragok's own is {} (two bell notes going up; {}). It plays as an alert comes, with this computer's own player (Windows' PlaySound; afplay on a Mac; pw-play, paplay or aplay on Linux), one at a time; Sounds in the window turns it off. WAV only, so it plays alike everywhere.",
                        own.name, own.licence
                    );
                    ui.label(RichText::new(says).small().color(look::DIM));
                }
                if slot.key.starts_with("boot.") {
                    ui.label(RichText::new("Until yours is here, the boot shows Huragok's own stand-in, marked as a placeholder. About 1200 by 660 pixels is sharp.").small().color(look::DIM));
                }
                said(ui, gui.edit.said.get(&format!("art:{}", slot.key)));
            });
        }
        ui.label(
            RichText::new("A pack (the separate Halo pack among them) is a set of these, from its download: waiting until there's one to offer.")
                .small()
                .color(look::DIM),
        );
    });
}

/// The crates' licence texts, opened from About (decided 4 December 2026: required now, in the window's
/// current look; cosmetics may restyle it): the same text `huragok licences` prints, from what the program carries
/// (`lore::licences`). A plain scrolling box under the crates' line, not a window of its own: it wears the theme as
/// the rest of the page does, works alike on every system (a second window is each system's own), and lays out only
/// the lines in view, so the 767 KB of text costs nothing while it's open. Unpacked as it opens (the page scrolled to
/// show it whole), let go as it's hidden.
pub(crate) struct LicenceTexts {
    /// `lore::licences`' text as `huragok licences` prints it, line by line; or why it couldn't be read.
    lines: Result<Vec<String>, String>,
    /// Just opened: the page brings it into view (again the next frame, once the page knows how tall it has grown).
    to_show: bool,
}

/// [`LicenceTexts`] in About, under the button that opens and hides them.
fn licence_texts(gui: &mut Gui, ui: &mut Ui) {
    let theme = gui.theme;
    let open = gui.licence_texts.is_some();
    let label = if open { "Hide the licence texts" } else { "Show the licence texts" };
    let pressed = ui.button(label).on_hover_text("the crates' licence texts and copyright notices Huragok carries, as huragok licences prints them").clicked();
    if pressed {
        gui.licence_texts = (!open).then(|| LicenceTexts {
            lines: lore::licences::carried().map(|texts| texts.all().lines().map(str::to_owned).collect()),
            to_show: true,
        });
    }
    let Some(texts) = &mut gui.licence_texts else { return };
    let shown = match &texts.lines {
        Err(why) => ui.label(RichText::new(why).color(yellow())),
        Ok(lines) => {
            let height = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::Frame::new()
                .fill(theme.sunken)
                .stroke(egui::Stroke::new(1.0, theme.line))
                .corner_radius(theme.corners())
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    egui::ScrollArea::both().id_salt("licence-texts").min_scrolled_height(420.0).max_height(420.0).auto_shrink([false, true]).show_rows(ui, height, lines.len(), |ui, range| {
                        for line in &lines[range] {
                            ui.add(egui::Label::new(RichText::new(line).monospace().color(theme.text)).extend());
                        }
                    });
                })
                .response
        }
    };
    if texts.to_show {
        shown.scroll_to_me(Some(egui::Align::Max));
        texts.to_show = pressed;
    }
}

/// A credit line, in the words approved 4 December 2026.
fn credit_line(gui: &Gui, ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(gui.theme.text));
}

/// About Huragok (as picked: a section of the Huragok page, the palette opens it too): its mark (the host's own
/// picture if one is kept), its three parts, then who made it, the licence and the credits, in `lore::credits`' words
/// (E10; D33, D34, D40; approved 4 December 2026). The source's line reads `source.url` from Huragok's
/// settings, as the window has them.
fn about(gui: &mut Gui, ui: &mut Ui) {
    let theme = gui.theme;
    let heading = ui.label(RichText::new("About Huragok").font(theme.body(theme.size.section + 2.0)).color(theme.violet));
    if gui.scroll_about {
        gui.scroll_about = false;
        heading.scroll_to_me(Some(egui::Align::TOP));
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        match art::host_image(ui.ctx(), "mark") {
            Some(mark) => {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 150.0), egui::Sense::hover());
                art::draw_picture(ui, &mark, rect, Color32::WHITE);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Huragok's mark"));
            }
            None => {
                // The mark as picked: the face in green lamps on a dark sign board
                let theme = gui.theme;
                let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 150.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, theme.corners(), theme.sunken);
                ui.painter().rect_stroke(rect, theme.corners(), egui::Stroke::new(1.0, theme.line), egui::StrokeKind::Inside);
                let px = 126.0 / art::FACE_W as f32;
                let grid = art::face(lore::Face::Happy, false);
                let paint = art::Paint::of(art::Style::Lamps, px, 1.0, theme.green, theme.green, theme.sunken);
                let size = paint.size(&grid, ui.ctx().pixels_per_point());
                art::draw(ui, &grid, rect.center() - size / 2.0, &paint);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Huragok's mark"));
            }
        }
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Huragok").font(theme.body(theme.size.about_name)).color(theme.violet));
            ui.label(RichText::new(format!("{} · keeps Project Reclaimer servers up, and watches over their players", env!("CARGO_PKG_VERSION"))).color(theme.dim));
            ui.add_space(6.0);
            for part in Part::ALL {
                let persona = part.persona();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(persona.tag).monospace().color(look::part_colour(part)));
                    ui.label(RichText::new(persona.name).strong().color(look::part_colour(part)));
                    ui.label(RichText::new(persona.does).color(look::DIM));
                });
            }
        });
    });
    ui.add_space(10.0);
    let source = match gui.edit.settings.iter().find(|s| s.key == "source.url") {
        Some(setting) => credits::source_line(&setting.value),
        None => "Huragok's source: where the source.url setting says, once Huragok's settings are read; !source in game and /source on Discord give it to everyone.".to_owned(),
    };
    ui.label(RichText::new("Who made it, and the licence").strong().color(theme.violet));
    for text in [credits::BY.to_owned(), credits::licence_line(), source, credits::ONI_RCON.to_owned(), credits::FLOOD_MAP.to_owned()] {
        credit_line(gui, ui, &text);
        ui.add_space(3.0);
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Halo, and what ships").strong().color(theme.violet));
    let microsoft = format!("{} The rules: {}", credits::MICROSOFT, credits::MICROSOFT_RULES);
    for text in [credits::FAN_PROJECT, microsoft.as_str(), credits::SOUND, credits::FONTS, credits::CRATES] {
        credit_line(gui, ui, text);
        ui.add_space(3.0);
    }
    licence_texts(gui, ui);
    ui.add_space(8.0);
    ui.label(RichText::new(format!("{} {}", lore::SIGN_OFF, lore::MOTTO)).italics().color(look::DIM));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SelfTest;

    #[test]
    fn a_command_run_apart_that_fails_says_why_never_nothing() {
        // The audit of 7 December 2026, G13: `huragok report` says its failure on its error output, and the window
        // showed the last lines of its output only: nothing at all
        let full = ran("report", false, Some(1), b"", b"couldn't write the report: There is not enough space on the disk. (os error 112)\n", 3);
        assert_eq!(full, SelfTest::Done(false, "couldn't write the report: There is not enough space on the disk. (os error 112)".into()));
        assert_eq!(ran("report", false, Some(1), b"", b"", 3), SelfTest::Done(false, "`huragok report` failed (exit code 1) and said nothing more".into()));
        assert_eq!(ran("selftest", false, None, b"\n", b"", 3), SelfTest::Done(false, "`huragok selftest` failed (it was stopped) and said nothing more".into()));
        // Done: its last lines, its error output left out, each line cleaned
        let done = ran("report", true, Some(0), "one\ntwo\n\nthree\nfour\u{202e}\n".as_bytes(), b"a warning\n", 3);
        assert_eq!(done, SelfTest::Done(true, "two\nthree\nfour?".into()));
    }
}
