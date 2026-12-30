//! Editing in the window (D10): every change goes to the service over the local connection, as the `huragok` commands
//! send it, and is written once in the database there. Anything that removes or lifts asks first; refusals come back
//! as sentences, under what asked; and everything shown came through the window's cleaning (`clean`), so text from
//! players or the host never reaches the screen raw.
//!
//! - Moderation: word rules (new, edit words and steps, retire, up and down), banned names (ban, lift). The event
//!   rules have their own editor (`rules_editor`), with these helpers; interval messages are timer rules there (decided
//!   4 December 2026: their own list is retired).
//! - Players: a player's rank, staff's notes and flags.
//! - Servers: a server's own settings Huragok keeps (starts with Huragok, its daily restart, its priority), never its
//!   files.
//! - Discord: each server's feed and its channel (none by default, D22), where each kind of channel is, where each
//!   message kind posts.
//! - Huragok: Huragok's own few settings, each with what it means.

use std::collections::HashMap;

use eframe::egui::{self, RichText, Ui};
use lore::Colour;
use service::feed::{NameRow, PlayerCard, RuleRow, SettingRow};
use service::ipc::{DiscordView, Request, Row};

use crate::{Asked, Gui, look};

/// The word rule being written: a new one, or one by its id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleForm {
    /// The rule's id (none: a new one).
    pub id: Option<i64>,
    /// Its name.
    pub name: String,
    /// Its words, one a line.
    pub words: String,
    /// Its steps: `mute 1d, shadowmute 1d, kick 1h, ban`, or `report`.
    pub steps: String,
    /// Names checked against it too.
    pub names: bool,
}

/// What an edit's own answer empties once it's done (the audit of 7 December 2026, G7: any answer under the word
/// rules' key closed the rule being written, any of a server's settings dropped its typed daily restart, and a note or a
/// banned name was emptied before the service said whether it kept it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// The word rule's form (its Save).
    RuleForm,
    /// A server's daily restart as typed (its Keep the time), by server id.
    Daily(i64),
    /// The banned name and its note (Ban the name).
    Name,
    /// The note being written on a player (Keep the note).
    Note,
    /// Why a flag is given (Flag them).
    FlagWhy,
}

impl Editing {
    /// What `typed` names, emptied: its edit was done.
    pub fn done_with(&mut self, typed: Typed) {
        match typed {
            Typed::RuleForm => self.rule = None,
            Typed::Daily(id) => {
                self.daily.remove(&id);
            }
            Typed::Name => {
                self.name.clear();
                self.note.clear();
            }
            Typed::Note => self.note_text.clear(),
            Typed::FlagWhy => self.flag_why.clear(),
        }
    }
}

/// Something that removes or lifts, waiting for the host's yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sure {
    /// Where it's asked (beside the row it's about).
    pub key: String,
    /// Where its answer goes: an editor's (the list's, so it stays when the row goes), a player's card's, or a lift's
    /// in In force.
    pub(crate) answer: Asked,
    /// The question, in plain words.
    pub question: String,
    /// What's sent on yes.
    pub request: Request,
}

/// What the editors hold between frames.
#[derive(Default)]
pub struct Editing {
    /// The word rule being written.
    pub rule: Option<RuleForm>,
    /// The banned name being added, and its note.
    pub name: String,
    /// Its note.
    pub note: String,
    /// Waiting for a yes.
    pub sure: Option<Sure>,
    /// Each editor's last answer, by its key.
    pub said: HashMap<String, (bool, String)>,
    /// What's kept on each player opened, by their player ID.
    pub cards: HashMap<String, PlayerCard>,
    /// The rank picked for the player open.
    pub rank: String,
    /// Whose rank it was picked for (another player opened starts from theirs).
    pub rank_for: String,
    /// The player whose card is being read.
    pub card_pending: Option<String>,
    /// A card the service refused (Huragok hasn't seen them yet, a 0.10 join whose name isn't read yet): whose, and when
    /// it's asked for again. Before, it was asked for again at once, every frame, for as long as it was open (the audit
    /// of 7 December 2026, G5).
    pub card_refused: Option<(String, f64)>,
    /// The note being written.
    pub note_text: String,
    /// The flag picked, and why.
    pub flag: String,
    /// Why.
    pub flag_why: String,
    /// A server's daily restart as it's typed, by server id.
    pub daily: HashMap<i64, String>,
    /// Huragok's own settings, as last read.
    pub settings: Vec<SettingRow>,
    /// When to read them again.
    pub next_settings: f64,
    /// A setting's value as it's typed, by key.
    pub typed: HashMap<String, String>,
    /// A channel ID typed where the bot can't list its channels, by where it's typed.
    pub channel_typed: HashMap<String, String>,
}

pub(crate) fn yellow() -> egui::Color32 {
    look::colour(Colour::Yellow)
}

pub(crate) fn red() -> egui::Color32 {
    look::colour(Colour::Red)
}

pub(crate) fn green() -> egui::Color32 {
    look::colour(Colour::Green)
}

/// Sends an edit; its answer shows under `key`.
fn send(gui: &mut Gui, key: &str, request: Request) {
    gui.edit.said.remove(key);
    gui.edit.sure = None;
    gui.ask(request, Asked::Edit(key.to_string()));
}

/// [`send`], what was typed for it emptied only once its own answer says it's done.
fn send_typed(gui: &mut Gui, key: &str, request: Request, typed: Typed) {
    gui.edit.said.remove(key);
    gui.edit.sure = None;
    gui.ask(request, Asked::Typed(key.to_string(), typed));
}

/// Asks before something that removes or lifts: the question beside `key`, the answer under `answer`.
pub(crate) fn ask_first(gui: &mut Gui, key: &str, answer: &str, question: String, request: Request) {
    ask_first_to(gui, key, Asked::Edit(answer.to_string()), question, request);
}

/// [`ask_first`], its answer going where `answer` says: a player's card's (`Asked::Player`), a lift's in In force
/// (`Asked::Lift`), or an editor's.
pub(crate) fn ask_first_to(gui: &mut Gui, key: &str, answer: Asked, question: String, request: Request) {
    forget_answer(gui, &answer);
    gui.edit.sure = Some(Sure { key: key.to_string(), answer, question, request });
}

/// The last answer where `answer` shows, gone (a new one is on its way).
fn forget_answer(gui: &mut Gui, answer: &Asked) {
    match answer {
        Asked::Edit(key) => {
            gui.edit.said.remove(key);
        }
        Asked::Player(id) => {
            gui.player_said.remove(id);
        }
        Asked::Lift(key) => {
            gui.lift_said.remove(key);
        }
        _ => {}
    }
}

/// The question waiting under `key`, with Yes and No: Yes sends it, its answer going where it was asked to.
pub(crate) fn sure(gui: &mut Gui, ui: &mut Ui, key: &str) {
    if let Some(sure) = gui.edit.sure.clone().filter(|sure| sure.key == key) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(sure.question.as_str()).color(yellow()));
            if ui.button("Yes").clicked() {
                gui.edit.sure = None;
                forget_answer(gui, &sure.answer);
                gui.ask(sure.request.clone(), sure.answer.clone());
            }
            if ui.button("No").clicked() {
                gui.edit.sure = None;
            }
        });
    }
}

/// The question waiting under `key`, with Yes and No; then the answer to what was sent.
pub(crate) fn sure_and_said(gui: &mut Gui, ui: &mut Ui, key: &str) {
    sure(gui, ui, key);
    if let Some((ok, text)) = gui.edit.said.get(key) {
        for line in text.lines() {
            ui.label(RichText::new(line).color(if *ok { green() } else { red() }));
        }
    }
}

/// A field with its label beside it (a screen reader, and the tests, find it by that label).
pub(crate) fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let label = ui.label(label);
    ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(width)).labelled_by(label.id)
}

/// A drop-down in a row, with its label before it, read by that label.
///
/// Built with `from_id_salt`: a drop-down given a label of its own (`ComboBox::new(salt, "")`, as this was until the
/// editors' audit of 29 December 2026) is wrapped by egui in a label holding both, and an empty one is a nameless label
/// a screen reader meets. That wrapper took the gap after the drop-down too; it's kept as plain room, so nothing after a
/// drop-down moves on any page: a rect of no width just past it, which the row steps past as past any widget.
pub(crate) fn combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: impl Into<egui::WidgetText>, selected: impl Into<egui::WidgetText>, width: f32, contents: impl FnOnce(&mut Ui)) {
    let label = ui.label(label);
    let shown = egui::ComboBox::from_id_salt(salt).width(width).selected_text(selected).show_ui(ui, contents);
    shown.response.labelled_by(label.id);
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO));
}

// ---- Moderation: word rules ------------------------------------------------------------------------------------------

/// What a rule's steps would do, read as the service reads them: the ladder in words, or why not.
fn preview(steps: &str) -> Result<Vec<String>, String> {
    match vergil::rules::steps_from_text(steps) {
        Ok(None) => Ok(vec!["It only reports: a ticket for the staff each time, nothing in game.".into()]),
        Ok(Some(steps)) => {
            let rule = vergil::WordRule::new(0, "preview").with_steps(steps);
            match rule.problems().into_iter().find(|p| !matches!(p, vergil::Problem::OnlyStars(_) | vergil::Problem::WordOfNothing(_) | vergil::Problem::OnlyExceptions)) {
                Some(problem) => Err(capital(&format!("{problem}."))),
                None => Ok(rule.ladder()),
            }
        }
        Err(why) => Err(capital(&format!("{why}."))),
    }
}

pub(crate) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The rule form, open: its name, words and steps, with what the steps would do shown as they're typed.
fn rule_form(gui: &mut Gui, ui: &mut Ui) {
    let Some(mut form) = gui.edit.rule.clone() else { return };
    let title = if form.id.is_some() { format!("Editing the {} rule", form.name) } else { "A new word rule".to_string() };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(title).strong());
        ui.horizontal(|ui| {
            field(ui, "Rule name", &mut form.name, "one short word: slurs", 200.0);
            ui.checkbox(&mut form.names, "Names too: a player whose name holds a word is kicked as they join");
        });
        let label = ui.label("Words, one a line");
        ui.add(egui::TextEdit::multiline(&mut form.words).hint_text("word\nword* (and what starts with it)\n*word* (anywhere)\n-wordy (never this one)").desired_rows(4).desired_width(420.0))
            .labelled_by(label.id);
        field(ui, "Steps", &mut form.steps, "mute 1d, shadowmute 1d, kick 1h, ban   (or report)", 420.0);
        ui.label(
            RichText::new("Each strike's step in turn; the last holds for every strike after it. A step is mute 1d, mute perm, kick, kick 1h, kick 1h + mute 1d or ban; \"5: ban\" starts one at strike 5. Just \"report\": a ticket for the staff, nothing in game.")
                .small()
                .color(look::DIM),
        );
        let preview = preview(&form.steps);
        match &preview {
            Ok(lines) => {
                for line in lines {
                    ui.label(RichText::new(line).color(look::colour(Colour::Cyan)));
                }
            }
            Err(why) => {
                ui.label(RichText::new(why).color(red()));
            }
        }
        let words: Vec<String> = form.words.lines().map(str::trim).filter(|w| !w.is_empty()).map(str::to_string).collect();
        ui.horizontal(|ui| {
            let ready = preview.is_ok() && !form.name.trim().is_empty() && !words.is_empty();
            if ui.add_enabled(ready, egui::Button::new("Save the rule")).clicked() {
                let request = Request::RuleSave { id: form.id, name: form.name.trim().to_string(), words: words.clone(), steps: form.steps.trim().to_string(), match_names: form.names };
                send_typed(gui, "rule", request, Typed::RuleForm);
            }
            if ui.button("Close").clicked() {
                gui.edit.rule = None;
            }
        });
    });
    if gui.edit.rule.is_some() {
        gui.edit.rule = Some(form);
    }
}

/// The word rules: each with its steps (its words only when asked, D16), and editing.
pub(crate) fn rules(gui: &mut Gui, ui: &mut Ui, rules: &[RuleRow]) {
    if ui.button("New rule").clicked() {
        gui.edit.rule = Some(RuleForm { names: true, ..RuleForm::default() });
        gui.edit.said.remove("rule");
    }
    rule_form(gui, ui);
    sure_and_said(gui, ui, "rule");
    if rules.is_empty() {
        ui.label(RichText::new("No word rules.").color(look::DIM));
    }
    for (at, rule) in rules.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(rule.name.as_str()).strong());
            let mut notes = vec![format!("{} word{}", rule.words.len(), if rule.words.len() == 1 { "" } else { "s" })];
            if rule.report_only {
                notes.push("a ticket only, no strike".into());
            }
            if rule.match_names {
                notes.push("names too".into());
            }
            ui.label(RichText::new(notes.join(" · ")).color(look::DIM));
            let shown = gui.show_words == Some(rule.id);
            if ui.add(egui::Button::selectable(shown, "Words")).clicked() {
                gui.show_words = if shown { None } else { Some(rule.id) };
            }
            if ui.button("Edit").clicked() {
                gui.edit.rule = Some(RuleForm {
                    id: Some(rule.id),
                    name: rule.name.clone(),
                    words: rule.words.join("\n"),
                    steps: rule.steps_text.clone(),
                    names: rule.match_names,
                });
                gui.edit.said.remove("rule");
            }
            if ui.add_enabled(at > 0, egui::Button::new("Up").small()).on_hover_text("one place up the list").clicked() {
                send(gui, "rule", Request::RuleMove { rule: rule.id.to_string(), up: true });
            }
            if ui.add_enabled(at + 1 < rules.len(), egui::Button::new("Down").small()).on_hover_text("one place down the list").clicked() {
                send(gui, "rule", Request::RuleMove { rule: rule.id.to_string(), up: false });
            }
            if ui.button("Retire").clicked() {
                let kept = match rule.strikes {
                    0 => "It has no strikes, so it goes.".to_string(),
                    1 => "Its 1 strike stays on the record: it's retired, never deleted.".to_string(),
                    n => format!("Its {n} strikes stay on the record: it's retired, never deleted."),
                };
                let question = format!("Take the {} rule off? It stops catching anything. {kept}", rule.name);
                ask_first(gui, &format!("rule:{}", rule.id), "rule", question, Request::RuleRetire { rule: rule.id.to_string() });
            }
        });
        sure_and_said(gui, ui, &format!("rule:{}", rule.id));
        ui.indent(("rule", rule.id), |ui| {
            for step in &rule.steps {
                ui.label(RichText::new(step.as_str()).color(look::DIM));
            }
            if gui.show_words == Some(rule.id) {
                ui.label(RichText::new(rule.words.join(", ")).monospace());
            }
        });
    }
}

// ---- Moderation: banned names ---------------------------------------------------------------------------------------

/// The banned names: each with who banned it and its note, lifted with a yes; a name added.
pub(crate) fn names(gui: &mut Gui, ui: &mut Ui, names: &[NameRow]) {
    ui.horizontal(|ui| {
        field(ui, "Name to ban", &mut gui.edit.name, "as players would write it", 220.0);
        field(ui, "Note", &mut gui.edit.note, "why (kept beside it)", 220.0);
        if ui.add_enabled(!gui.edit.name.trim().is_empty(), egui::Button::new("Ban the name")).clicked() {
            let request = Request::NameBan { name: gui.edit.name.trim().to_string(), note: gui.edit.note.trim().to_string() };
            send_typed(gui, "names", request, Typed::Name);
        }
    });
    ui.label(RichText::new("Whoever uses a banned name is kicked as they join, until they change it; whoever's on with it now is kicked now.").small().color(look::DIM));
    sure_and_said(gui, ui, "names");
    if names.is_empty() {
        ui.label(RichText::new("No banned names.").color(look::DIM));
    }
    for name in names {
        // Wrapped: a long note never pushes Lift out of the window (G10)
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name.name.as_str()).strong());
            let mut text = String::new();
            if !name.by.is_empty() {
                text.push_str(&format!("by {}", name.by));
            }
            if !name.note.is_empty() {
                text.push_str(&format!(" · {}", name.note));
            }
            ui.label(RichText::new(text).color(look::DIM));
            if ui.button("Lift").clicked() {
                let question = format!("Lift the banned name {}? Players may use it again.", name.name);
                // By its id: the name shown is cleaned, so it may not be the name as kept (G8)
                ask_first(gui, &format!("name:{}", name.id), "names", question, Request::NameLift { name: name.name.clone(), id: Some(name.id) });
            }
        });
        sure_and_said(gui, ui, &format!("name:{}", name.id));
    }
}

/// Who may use each command (D45): each its own, picked from the ranks, `off`, or back to its own. Here it's the
/// host's, who may set any (D47 is the rule for faculty elsewhere); each command's own is the rank the host gave it, and
/// one given none yet is faculty only.
pub(crate) fn commands(gui: &mut Gui, ui: &mut Ui, commands: &[service::ipc::CommandRow]) {
    const CHOICES: [&str; 8] = ["everyone", "member", "probationary", "moderator", "admin", "faculty", "host", "off"];
    ui.label(RichText::new("Each command has its own rank, none shared. A new command you haven't given a rank yet is faculty only.").small().color(look::DIM));
    sure_and_said(gui, ui, "commands");
    for row in commands {
        ui.horizontal(|ui| {
            let mut picked = row.rank.clone();
            let shown = picked.clone();
            // Discord's own (`/note`, `/server-stop`) as Discord shows them; the in-game ones with their `!`
            let named = if row.name.starts_with('/') { row.name.clone() } else { format!("!{}", row.name) };
            combo(ui, ("command rank", row.name.as_str()), RichText::new(named).monospace().strong(), shown, 110.0, |ui| {
                for choice in CHOICES {
                    ui.selectable_value(&mut picked, choice.to_string(), choice);
                }
            });
            if picked != row.rank {
                send(gui, "commands", Request::CommandRank { command: row.name.clone(), rank: picked });
            }
            if row.changed && ui.small_button(format!("Back to {}", row.default)).clicked() {
                send(gui, "commands", Request::CommandRank { command: row.name.clone(), rank: "default".into() });
            }
            let mut note = row.help.clone();
            if let Some(with) = &row.later {
                note = format!("built with {with}: {note}");
            } else if row.bot {
                note = format!("the Discord bot's: {note}");
            }
            ui.label(RichText::new(note).small().color(look::DIM));
        });
    }
}

// ---- Players ---------------------------------------------------------------------------------------------------------

/// The ranks, as the window offers them, lowest first. The host rank is given and taken only here and in the
/// terminal, on the host's own machine (D24).
const RANKS: [(&str, &str); 7] = [
    ("player", "No rank"),
    ("member", "Member"),
    ("probationary", "Probationary moderator"),
    ("moderator", "Moderator"),
    ("admin", "Admin"),
    ("faculty", "Faculty"),
    ("host", "Host"),
];

fn rank_title(word: &str) -> &'static str {
    RANKS.iter().find(|(w, _)| *w == word).map_or("No rank", |(_, title)| title)
}

fn rank_place(word: &str) -> usize {
    RANKS.iter().position(|(w, _)| *w == word).unwrap_or(0)
}

/// What's kept on the player open: their rank (set by the host, who may give any), staff's notes and their flags.
pub(crate) fn player(gui: &mut Gui, ui: &mut Ui, id: &str) {
    let key = format!("player:{id}");
    let Some(card) = gui.edit.cards.get(id).cloned() else {
        match gui.edit.said.get(&key) {
            Some((false, why)) => ui.label(RichText::new(why.as_str()).color(red())),
            _ => ui.label(RichText::new("Reading what's kept on them…").color(look::DIM)),
        };
        return;
    };
    let name = card.name.as_str();
    ui.add_space(4.0);
    ui.separator();
    ui.label(RichText::new("Their rank, notes and flags").strong());
    ui.horizontal(|ui| {
        let by = if card.rank_by.is_empty() { String::new() } else { format!(" (given by {})", card.rank_by) };
        ui.label(RichText::new(format!("Rank: {}{by}", rank_title(&card.rank))).strong());
        if gui.edit.rank_for != id {
            gui.edit.rank = card.rank.clone();
            gui.edit.rank_for = id.to_string();
        }
        let picked = rank_title(&gui.edit.rank);
        combo(ui, "new rank", "Change it to", picked, 180.0, |ui| {
            for (word, title) in RANKS {
                ui.selectable_value(&mut gui.edit.rank, word.to_string(), title);
            }
        });
        let new = gui.edit.rank.clone();
        if ui.add_enabled(new != card.rank, egui::Button::new("Set the rank")).clicked() {
            let request = Request::Rank { player: id.to_string(), rank: new.clone(), sure: false };
            let giving = vergil::Rank::parse(&new).unwrap_or_default();
            if giving.asks_first() {
                // Faculty and the host: the extra confirm (D24), whichever way the rank moves
                let why = vergil::confirm_why(giving);
                let mut why_said = why.to_string();
                if let Some(first) = why_said.get(..1) {
                    why_said.replace_range(..1, &first.to_uppercase());
                }
                let question = format!("Make {name} {}? {why_said}. It changes on every server.", giving.a());
                ask_first(gui, &key, &key, question, Request::Rank { player: id.to_string(), rank: new.clone(), sure: true });
            } else if rank_place(&new) < rank_place(&card.rank) {
                let was = rank_title(&card.rank).to_lowercase();
                let question = if new == "player" {
                    format!("Take {name}'s rank away ({was})? It changes on every server.")
                } else {
                    format!("Take {name}'s rank down from {was} to {}? It changes on every server.", rank_title(&new).to_lowercase())
                };
                ask_first(gui, &key, &key, question, request);
            } else {
                send(gui, &key, request);
            }
        }
    });
    // The keep list team balance never moves (decided 4 December 2026): the Huragok page's list too
    ui.horizontal(|ui| {
        let mut kept = card.balance_kept;
        let hover = "Team balance and balance once never move them, on any server. It's the keep list the Huragok page has too. Admins and above are never moved anyway.";
        if ui.checkbox(&mut kept, "Never moved by team balance").on_hover_text(hover).changed() {
            send(gui, &key, Request::BalanceKeep { player: id.to_string(), keep: kept });
        }
    });
    // Notes, the newest first
    for note in &card.notes {
        ui.horizontal_wrapped(|ui| {
            let when = gui.when(note.time);
            ui.label(RichText::new(format!("Note {} · {} · {when}", note.id, note.by)).color(look::DIM));
            ui.label(note.text.as_str());
            if ui.small_button("Remove").clicked() {
                ask_first(gui, &key, &key, format!("Take note {} away? It's gone for good.", note.id), Request::NoteRemove { id: note.id });
            }
        });
    }
    ui.horizontal(|ui| {
        field(ui, "Note", &mut gui.edit.note_text, "what staff should know about them", 360.0);
        if ui.add_enabled(!gui.edit.note_text.trim().is_empty(), egui::Button::new("Keep the note")).clicked() {
            let request = Request::Note { player: id.to_string(), text: gui.edit.note_text.trim().to_string() };
            send_typed(gui, &key, request, Typed::Note);
        }
    });
    // Flags
    for flag in &card.flags {
        // Wrapped: a long why never pushes Take off out of the window (G10)
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Flagged {}", flag.flag)).color(yellow()));
            let why = if flag.why.is_empty() { format!("by {}", flag.by) } else { format!("{} · by {}", flag.why, flag.by) };
            ui.label(RichText::new(why).color(look::DIM));
            if ui.small_button("Take off").clicked() {
                let question = format!("Take the {} flag off {name}?", flag.flag);
                ask_first(gui, &key, &key, question, Request::Flag { player: id.to_string(), flag: flag.flag.clone(), why: String::new(), clear: true });
            }
        });
    }
    if !card.flag_words.is_empty() {
        ui.horizontal(|ui| {
            let shown = if gui.edit.flag.is_empty() { "pick one".to_string() } else { gui.edit.flag.clone() };
            combo(ui, "flag", "Flag", shown, 140.0, |ui| {
                for word in &card.flag_words {
                    ui.selectable_value(&mut gui.edit.flag, word.clone(), word.as_str());
                }
            });
            field(ui, "Why", &mut gui.edit.flag_why, "optional", 220.0);
            if ui.add_enabled(!gui.edit.flag.is_empty(), egui::Button::new("Flag them")).clicked() {
                let request = Request::Flag { player: id.to_string(), flag: gui.edit.flag.clone(), why: gui.edit.flag_why.trim().to_string(), clear: false };
                send_typed(gui, &key, request, Typed::FlagWhy);
            }
        });
    }
    sure_and_said(gui, ui, &key);
}

// ---- Servers ---------------------------------------------------------------------------------------------------------

/// The priorities a server's own may be, `""` for Huragok's.
const PRIORITIES: [&str; 7] = ["off", "idle", "below_normal", "normal", "above_normal", "high", "realtime"];

/// A server's own settings Huragok keeps (never its files): starts with Huragok, its daily restart, its priority, its
/// restarts for updates, its team balance (D44, P19).
pub(crate) fn server(gui: &mut Gui, ui: &mut Ui, row: &Row) {
    let key = format!("server:{}", row.id);
    // As the service is told which server (a server called All by its place, G9)
    let named = crate::pages::named(gui, row);
    let own = &row.own;
    ui.add_space(4.0);
    ui.label(RichText::new("Its settings, kept by Huragok (never in its own files)").strong());
    ui.horizontal(|ui| {
        let mut on = own.autostart;
        if ui.checkbox(&mut on, "Starts with Huragok, and is kept up").changed() {
            send(gui, &key, Request::ServerSetting { server: named.clone(), key: "autostart".into(), value: Some(on.to_string()) });
        }
    });
    ui.horizontal(|ui| {
        let mut on = own.team_balance;
        let hover = "When the biggest team has 2 more players than the smallest for a minute, Vergil moves one player at a time from the biggest to the smallest: dead players first, then the newest; never a server's own admin, one of the rank balance.keep_rank or above (admins, unless changed) or anyone on the keep list, nobody twice in 5 minutes";
        if ui.checkbox(&mut on, "Team balance: Vergil evens its teams").on_hover_text(hover).changed() {
            send(gui, &key, Request::ServerSetting { server: named.clone(), key: "team_balance".into(), value: Some(on.to_string()) });
        }
    });
    if !own.balance_note.is_empty() {
        ui.label(RichText::new(own.balance_note.as_str()).color(look::DIM));
    }
    ui.horizontal(|ui| {
        let typed = gui.edit.daily.entry(row.id).or_insert_with(|| own.daily_restart.clone());
        let huragoks = if own.huragok_daily_restart.is_empty() { "none".to_string() } else { own.huragok_daily_restart.clone() };
        let label = ui.label("Its daily restart");
        ui.add(egui::TextEdit::singleline(typed).hint_text(format!("Huragok's ({huragoks})")).desired_width(110.0)).labelled_by(label.id);
        let value = typed.trim().to_string();
        let mut asked = None;
        if ui.button("Keep the time").on_hover_text("04:00 on this computer's clock; none for no daily restart").clicked() {
            asked = Some(Request::ServerSetting { server: named.clone(), key: "daily_restart".into(), value: (!value.is_empty()).then_some(value) });
        }
        if ui.add_enabled(!own.daily_restart.is_empty(), egui::Button::new(format!("Use Huragok's ({huragoks})"))).clicked() {
            asked = Some(Request::ServerSetting { server: named.clone(), key: "daily_restart".into(), value: None });
            gui.edit.daily.remove(&row.id);
        }
        if let Some(request) = asked {
            send_typed(gui, &key, request, Typed::Daily(row.id));
        }
    });
    ui.horizontal(|ui| {
        let shown = if own.priority.is_empty() { format!("Huragok's ({})", own.huragok_priority) } else { own.priority.clone() };
        let mut picked = own.priority.clone();
        combo(ui, ("priority", row.id), "Its priority", shown, 150.0, |ui| {
            ui.selectable_value(&mut picked, String::new(), format!("Huragok's ({})", own.huragok_priority));
            for word in PRIORITIES {
                ui.selectable_value(&mut picked, word.to_string(), word);
            }
        });
        if picked != own.priority {
            send(gui, &key, Request::ServerSetting { server: named.clone(), key: "priority".into(), value: (!picked.is_empty()).then_some(picked) });
        }
    });
    // Its restarts for updates (D25): after the game or when empty, over Huragok's
    let updates = [
        ("reclaimer_update", "Its restart for a Project Reclaimer update", &own.reclaimer_update, &own.huragok_reclaimer_update),
        ("mod_update", "Its restart for a mod update", &own.mod_update, &own.huragok_mod_update),
    ];
    for (setting, title, mine, huragoks) in updates {
        ui.horizontal(|ui| {
            let said = |word: &str| if word == "when_empty" { "when empty" } else { "after the game" };
            let shown = if mine.is_empty() { format!("Huragok's ({})", said(huragoks)) } else { said(mine).to_string() };
            let mut picked = mine.clone();
            combo(ui, (setting, row.id), title, shown, 190.0, |ui| {
                ui.selectable_value(&mut picked, String::new(), format!("Huragok's ({})", said(huragoks)));
                for word in ["after_game", "when_empty"] {
                    ui.selectable_value(&mut picked, word.to_string(), said(word));
                }
            });
            if picked != *mine {
                send(gui, &key, Request::ServerSetting { server: named.clone(), key: setting.into(), value: (!picked.is_empty()).then_some(picked) });
            }
        });
    }
    sure_and_said(gui, ui, &key);
}

// ---- Discord ---------------------------------------------------------------------------------------------------------

/// A channel picked from the bot's Discord (`None`: nothing picked this frame). Offline, where it can't list them, a
/// channel's ID is typed instead.
fn channel_picker(gui: &mut Gui, ui: &mut Ui, salt: &str, label: impl Into<egui::WidgetText>, current: &str, none: &str, choices: &[(String, String)]) -> Option<String> {
    let mut picked = None;
    if choices.is_empty() {
        let typed = gui.edit.channel_typed.entry(salt.to_string()).or_default();
        let field_label = ui.label(label);
        ui.add(egui::TextEdit::singleline(typed).hint_text("its channel ID").desired_width(170.0)).labelled_by(field_label.id);
        let ready = !typed.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new("Use it")).clicked() {
            picked = Some(typed.trim().to_string());
        }
        return picked;
    }
    let shown = match choices.iter().find(|(id, _)| id == current) {
        Some((_, name)) => format!("#{name}"),
        None if current.is_empty() => none.to_string(),
        None => format!("{current} (not found)"),
    };
    combo(ui, salt, label, shown, 190.0, |ui| {
        for (id, name) in choices {
            if ui.selectable_label(id == current, format!("#{name}")).clicked() {
                picked = Some(id.clone());
            }
        }
    });
    picked.filter(|id| id != current)
}

/// Each server's feed (none by default, D22), the bot's channels, and where each message kind posts.
pub(crate) fn discord(gui: &mut Gui, ui: &mut Ui, view: &DiscordView) {
    // Each named as the service is told (a server called All by its place, G9)
    let servers: Vec<(i64, String, String)> = gui.rows().iter().map(|r| (r.id, r.name.clone(), crate::pages::named(gui, r))).collect();
    if view.choices.is_empty() {
        ui.label(RichText::new("The bot isn't online, so its channels can't be listed: give a channel's ID (right-click it in Discord, Copy Channel ID).").color(look::DIM));
    }
    egui::CollapsingHeader::new(RichText::new(format!("Server feeds ({} of {} on)", view.feeds_by_id.len(), servers.len())).strong())
        .id_salt("feeds")
        .default_open(true)
        .show(ui, |ui| {
            ui.label(RichText::new("A read-only channel that shows one server as if you were in it: chat, games, votes, joins. None is on until you pick its channel.").color(look::DIM));
            if servers.is_empty() {
                ui.label(RichText::new("No servers yet.").color(look::DIM));
            }
            for (id, name, slug) in &servers {
                let feed = view.feeds_by_id.iter().find(|(server, _, _)| server == id);
                ui.horizontal(|ui| {
                    let current = feed.map(|(_, channel, _)| channel.clone()).unwrap_or_default();
                    let label = RichText::new(format!("{name}'s feed")).strong();
                    if let Some(channel) = channel_picker(gui, ui, &format!("feed:{id}"), label, &current, "off: pick its channel", &view.choices) {
                        send(gui, "feeds", Request::DiscordFeed { server: slug.clone(), channel });
                    }
                    if feed.is_some() {
                        ui.label(RichText::new("on").color(green()));
                        if ui.button("Turn off").clicked() {
                            let question = format!("Turn {name}'s feed off? Nothing of it is posted in Discord until you pick its channel again.");
                            ask_first(gui, &format!("feed:{id}"), "feeds", question, Request::DiscordFeed { server: slug.clone(), channel: String::new() });
                        }
                    }
                });
                sure_and_said(gui, ui, &format!("feed:{id}"));
            }
            sure_and_said(gui, ui, "feeds");
        });
    egui::CollapsingHeader::new(RichText::new("Channels").strong()).id_salt("channels").default_open(true).show(ui, |ui| {
        for channel in &view.channels {
            ui.horizontal(|ui| {
                let current = if channel.set { channel.id.clone() } else { String::new() };
                let none = if channel.name.is_empty() { "not set".to_string() } else { format!("falls back to #{}", channel.name) };
                let label = RichText::new(channel.key.as_str()).monospace().color(look::colour(Colour::Cyan));
                if let Some(picked) = channel_picker(gui, ui, &format!("channel:{}", channel.key), label, &current, &none, &view.choices) {
                    send(gui, "channels", Request::DiscordChannel { key: channel.key.clone(), channel: picked });
                }
                if !channel.readers.is_empty() {
                    ui.label(RichText::new(channel.readers.as_str()).color(look::DIM));
                }
                if let Some(why) = &channel.blocked {
                    ui.label(RichText::new(format!("refused: {why}")).color(red()));
                }
                if channel.set && ui.small_button("Unset").on_hover_text("what goes there falls back as it does when unset").clicked() {
                    let question = format!("Unset the {} channel? What goes there falls back as it does when it isn't set.", channel.key);
                    ask_first(gui, &format!("channel:{}", channel.key), "channels", question, Request::DiscordChannel { key: channel.key.clone(), channel: String::new() });
                }
            });
            sure_and_said(gui, ui, &format!("channel:{}", channel.key));
            if !channel.kinds.is_empty() {
                ui.indent(("kinds", channel.key.as_str()), |ui| {
                    ui.label(RichText::new(channel.kinds.join(", ")).small().color(look::DIM));
                });
            }
        }
        sure_and_said(gui, ui, "channels");
    });
    let keys: Vec<String> = view.channels.iter().map(|c| c.key.clone()).collect();
    egui::CollapsingHeader::new(RichText::new(format!("Where each message posts ({})", view.kinds.len())).strong()).id_salt("kinds").show(ui, |ui| {
        sure_and_said(gui, ui, "kinds");
        egui::Grid::new("kinds grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (kind, channel) in &view.kinds {
                let shown = if keys.contains(channel) {
                    format!("the {channel} channel")
                } else {
                    view.choices.iter().find(|(id, _)| id == channel).map_or_else(|| channel.clone(), |(_, name)| format!("#{name}"))
                };
                let mut picked = channel.clone();
                combo(ui, ("kind", kind.as_str()), RichText::new(kind.as_str()).monospace(), shown, 190.0, |ui| {
                    for key in &keys {
                        ui.selectable_value(&mut picked, key.clone(), format!("the {key} channel"));
                    }
                });
                ui.end_row();
                if picked != *channel {
                    send(gui, "kinds", Request::DiscordKind { kind: kind.clone(), channel: picked });
                }
            }
        });
    });
}

// ---- Huragok ---------------------------------------------------------------------------------------------------------

/// Huragok's own few settings, each with what it means in plain words, changed in place.
pub(crate) fn settings(gui: &mut Gui, ui: &mut Ui) {
    ui.label(RichText::new("Huragok's settings").strong().size(15.0));
    if gui.edit.settings.is_empty() {
        ui.label(RichText::new("Reading them…").color(look::DIM));
        return;
    }
    for setting in gui.edit.settings.clone() {
        let key = format!("setting:{}", setting.key);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The setting's title is its editor's label (a screen reader, and the tests, find it by it)
            ui.horizontal(|ui| {
                let mut asked: Option<Option<String>> = None;
                match setting.kind.as_str() {
                    "flag" => {
                        let mut on = setting.value == "true";
                        if ui.checkbox(&mut on, RichText::new(setting.title.as_str()).strong()).changed() {
                            asked = Some(Some(on.to_string()));
                        }
                    }
                    "choice" => {
                        let mut picked = setting.value.clone();
                        let choices = setting.choices.clone();
                        combo(ui, ("setting", setting.key.as_str()), RichText::new(setting.title.as_str()).strong(), picked.clone(), 140.0, |ui| {
                            for word in &choices {
                                ui.selectable_value(&mut picked, word.clone(), word.as_str());
                            }
                        });
                        if picked != setting.value {
                            asked = Some(Some(picked));
                        }
                    }
                    _ => {
                        let typed = gui.edit.typed.entry(setting.key.clone()).or_insert_with(|| setting.value.clone());
                        let hint = if setting.kind == "time" { "04:00, or empty for none" } else { "" };
                        let label = ui.label(RichText::new(setting.title.as_str()).strong());
                        ui.add(egui::TextEdit::singleline(typed).hint_text(hint).desired_width(200.0)).labelled_by(label.id);
                        let value = typed.trim().to_string();
                        if ui.add_enabled(value != setting.value, egui::Button::new("Keep")).clicked() {
                            asked = Some((!value.is_empty()).then_some(value));
                        }
                    }
                }
                if setting.set && ui.small_button("Back to default").on_hover_text(format!("back to {}", if setting.default.is_empty() { "none" } else { &setting.default })).clicked() {
                    gui.edit.typed.remove(&setting.key);
                    asked = Some(None);
                }
                ui.label(RichText::new(format!("takes effect {}", setting.when)).small().color(look::DIM));
                if setting.set {
                    ui.label(RichText::new("changed").small().color(look::colour(Colour::Cyan)));
                }
                if let Some(value) = asked {
                    send(gui, &key, Request::Setting { key: setting.key.clone(), value });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(setting.meaning.as_str()).color(look::DIM));
                ui.label(RichText::new(setting.key.as_str()).monospace().small().color(look::DIM));
            });
            sure_and_said(gui, ui, &key);
        });
    }
}
