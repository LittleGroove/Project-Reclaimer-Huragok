//! The event rules' editor in the window (E9 stage 6; D10): on the Moderation page, every rule read back in words, on
//! and off, up and down, edited in plain forms (WHEN, ONLY IF, THEN, where it runs, its limits), made from scratch or
//! from a template, removed after a yes, and **tried** on a server: what each step would say or do, nothing sent, then
//! **Send it once** as a test run. Every change is the same request `huragok event-rules` and Discord's editor send
//! ([`vergil::RuleEdit`]), over the local connection, the host's. The look is the window's own (cosmetics are on hold).

use eframe::egui::{self, RichText, Ui};
use service::ipc::Request;
use vergil::event_rules::{self as er, Condition, Day, EventRule, Names, Place, ServerState, Step, Trigger, Where, templates};
use vergil::{Rank, RuleEdit, RulesView, Tried};

use crate::editors::{ask_first, combo, field, green, red};
use crate::{Asked, Gui, look};

/// The key the editor's answers show under.
pub(crate) const KEY: &str = "events";

/// The rule being written: a new one (`id` 0) or one by its id, as a whole rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleDraft {
    /// The rule as it stands in the form.
    pub rule: EventRule,
    /// The medals a medal trigger names, as typed (none: any).
    pub medals: String,
}

/// What the editor holds between frames.
#[derive(Clone, Debug, Default)]
pub struct Editing {
    /// The rule being written.
    pub draft: Option<RuleDraft>,
    /// The template picked to start from.
    pub template: String,
    /// The server each rule is to be tried on, by rule.
    pub try_on: std::collections::HashMap<i64, i64>,
    /// The last dry run, shown until it's sent or closed.
    pub tried: Option<Tried>,
}

/// The triggers as the form offers them: kind, and what it is in a few words.
const TRIGGERS: [(&str, &str); 20] = [
    ("join", "a player joins"),
    ("leave", "a player leaves"),
    ("medal", "a player earns a medal"),
    ("first_kill", "the first kill of a game"),
    ("kills_reached", "a player reaches so many kills"),
    ("betrayal", "a player kills a teammate"),
    ("vote", "a player calls a vote"),
    ("game_start", "a game starts"),
    ("game_end", "a game ends"),
    ("ballot", "the vote on what's next opens"),
    ("frame_rate_under", "the frame rate falls under"),
    ("frame_rate_back", "the frame rate is back to"),
    ("down", "the server is down a while"),
    ("back", "the server is back after an outage"),
    ("full", "the server fills up"),
    ("empty", "the last player leaves"),
    ("players_up_to", "the count reaches"),
    ("players_under", "the count falls under"),
    ("every", "every so many minutes"),
    ("at", "at set times"),
];

const CONDITIONS: [(&str, &str); 11] = [
    ("players", "so many players are on"),
    ("staff_on", "staff are on (or aren't)"),
    ("player_rank", "the player has a rank"),
    ("kd", "the player's kills for each death"),
    ("day", "it's one of these days"),
    ("time", "it's between two times"),
    ("frame_rate_under", "the frame rate is under"),
    ("map", "the map's name has"),
    ("mode", "the game type's name has"),
    ("server_is", "a server is up, down, full or empty"),
    ("teams_uneven", "the teams are uneven"),
];

const STEPS: [(&str, &str); 9] = [
    ("say", "say to everyone"),
    ("say_in_turn", "say the next of several, in turn"),
    ("tell_player", "tell the player, privately"),
    ("tell_staff", "tell the staff, privately"),
    ("post", "post to Discord"),
    ("wait", "wait"),
    ("shuffle", "shuffle the teams"),
    ("move_player", "move the player to a team"),
    ("cancel_vote", "cancel the vote"),
];

const RANKS: [Rank; 6] = [Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host];

fn label_of(table: &[(&'static str, &'static str)], kind: &str) -> &'static str {
    table.iter().find(|(k, _)| *k == kind).map_or("?", |(_, label)| label)
}

/// A trigger of a kind, with fields to start from.
fn trigger_of(kind: &str) -> Trigger {
    match kind {
        "leave" => Trigger::Leave,
        "medal" => Trigger::Medal { medals: Vec::new() },
        "first_kill" => Trigger::FirstKill,
        "kills_reached" => Trigger::KillsReached { kills: 25 },
        "betrayal" => Trigger::Betrayal,
        "vote" => Trigger::Vote { subject: None },
        "game_start" => Trigger::GameStart,
        "game_end" => Trigger::GameEnd,
        "ballot" => Trigger::Ballot,
        "frame_rate_under" => Trigger::FrameRateUnder { fps: 30 },
        "frame_rate_back" => Trigger::FrameRateBack { fps: 55 },
        "down" => Trigger::Down { seconds: 120 },
        "back" => Trigger::Back,
        "full" => Trigger::Full,
        "empty" => Trigger::Empty,
        "players_up_to" => Trigger::PlayersUpTo { players: 8 },
        "players_under" => Trigger::PlayersUnder { players: 3 },
        "every" => Trigger::Every { minutes: 30 },
        "at" => Trigger::At { clock: "0 20 * * 5".into() },
        _ => Trigger::Join,
    }
}

fn condition_of(kind: &str, first_server: i64) -> Condition {
    match kind {
        "staff_on" => Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: true },
        "player_rank" => Condition::PlayerRank { rank: Rank::Member, or_above: true },
        "kd" => Condition::Kd { kd: 2.0, kills: 10 },
        "day" => Condition::Day { days: vec![Day::Saturday, Day::Sunday] },
        "time" => Condition::Time { from: "18:00".into(), to: "23:59".into() },
        "frame_rate_under" => Condition::FrameRateUnder { fps: 40 },
        "map" => Condition::Map { words: String::new() },
        "mode" => Condition::Mode { words: String::new() },
        "server_is" => Condition::ServerIs { server: first_server, state: ServerState::Up },
        "teams_uneven" => Condition::TeamsUneven { gap: 2 },
        _ => Condition::Players { server: None, at_least: 1, at_most: 128 },
    }
}

fn step_of(kind: &str, first_channel: &str) -> Step {
    match kind {
        "say_in_turn" => Step::SayInTurn { to: Where::Here, texts: vec![String::new()] },
        "tell_player" => Step::TellPlayer { text: String::new() },
        "tell_staff" => Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: String::new() },
        "post" => Step::Post { channel: first_channel.to_owned(), text: String::new() },
        "wait" => Step::Wait { seconds: 10 },
        "shuffle" => Step::Shuffle,
        "move_player" => Step::MovePlayer { team: "blue".into() },
        "cancel_vote" => Step::CancelVote,
        _ => Step::Say { to: Where::Here, text: String::new() },
    }
}

/// A number with its label before it, read by that label.
fn number(ui: &mut Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>) {
    let label = ui.label(label);
    ui.add(egui::DragValue::new(value).range(range)).labelled_by(label.id);
}

fn rank_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, rank: &mut Rank) {
    let shown = rank.said().to_owned();
    combo(ui, salt, label, shown, 150.0, |ui| {
        for r in RANKS {
            ui.selectable_value(rank, r, r.said());
        }
    });
}

fn place_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, place: &mut Place) {
    let said = |p: Place| match p {
        Place::Any => "any server",
        Place::Here => "this server",
        Place::Others => "the other servers",
    };
    combo(ui, salt, label, said(*place), 140.0, |ui| {
        for p in [Place::Any, Place::Here, Place::Others] {
            ui.selectable_value(place, p, said(p));
        }
    });
}

fn where_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, to: &mut Where, servers: &[(i64, String)]) {
    let names = Names { servers, channels: &[] };
    let shown = er::read::where_said(*to, &names);
    combo(ui, salt, "On", shown, 140.0, |ui| {
        ui.selectable_value(to, Where::Here, "this server");
        ui.selectable_value(to, Where::Every, "every server");
        ui.selectable_value(to, Where::Others, "the other servers");
        for (id, name) in servers {
            ui.selectable_value(to, Where::Server(*id), name.as_str());
        }
    });
}

fn server_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, server: &mut i64, servers: &[(i64, String)]) {
    let shown = servers.iter().find(|(id, _)| id == server).map_or_else(|| format!("server {server}"), |(_, n)| n.clone());
    combo(ui, salt, label, shown, 140.0, |ui| {
        for (id, name) in servers {
            ui.selectable_value(server, *id, name.as_str());
        }
    });
}

/// A message box, wide, with the placeholders it may use said on hover.
fn message(ui: &mut Ui, label: &str, text: &mut String) {
    field(ui, label, text, "what it says ({player}, {server}, {players}…)", 420.0)
        .on_hover_text("Placeholders: {server} {players} {slots} {map} {mode} {staff} {time} {fps}, and by trigger {player} {target} {victim} {medal} {kills} {down}, and {rule}");
}

/// WHEN's fields.
fn trigger_fields(ui: &mut Ui, draft: &mut RuleDraft) {
    match &mut draft.rule.when {
        Trigger::Medal { .. } => {
            field(ui, "Medals", &mut draft.medals, "Double Kill, Killjoy (empty: any)", 300.0)
                .on_hover_text(format!("The game's names: {}", er::medals().join(", ")));
        }
        Trigger::KillsReached { kills } => number(ui, "Kills", kills, 1..=500),
        Trigger::FrameRateUnder { fps } => number(ui, "Under (fps)", fps, 5..=59),
        Trigger::FrameRateBack { fps } => number(ui, "Back to (fps)", fps, 5..=60),
        Trigger::Vote { subject } => {
            let mut typed = subject.clone().unwrap_or_default();
            field(ui, "Vote", &mut typed, "kick (empty: any vote)", 120.0);
            *subject = (!typed.trim().is_empty()).then_some(typed);
        }
        Trigger::Down { seconds } => number(ui, "Down for (s)", seconds, 15..=3600),
        Trigger::PlayersUpTo { players } | Trigger::PlayersUnder { players } => number(ui, "Players", players, 1..=128),
        Trigger::Every { minutes } => number(ui, "Minutes", minutes, 1..=10_080),
        Trigger::At { clock } => {
            field(ui, "Times", clock, "minute hour day month weekday: 0 20 * * 5", 220.0);
        }
        _ => {}
    }
}

/// One condition's fields.
fn condition_fields(ui: &mut Ui, at: usize, condition: &mut Condition, servers: &[(i64, String)]) {
    match condition {
        Condition::Players { server, at_least, at_most } => {
            number(ui, "At least", at_least, 0..=128);
            number(ui, "At most", at_most, 0..=128);
            let mut picked = server.unwrap_or(0);
            let shown = if picked == 0 { "this server".to_owned() } else { servers.iter().find(|(id, _)| *id == picked).map_or_else(|| format!("server {picked}"), |(_, n)| n.clone()) };
            combo(ui, ("players on", at), "On", shown, 130.0, |ui| {
                ui.selectable_value(&mut picked, 0, "this server");
                for (id, name) in servers {
                    ui.selectable_value(&mut picked, *id, name.as_str());
                }
            });
            *server = (picked != 0).then_some(picked);
        }
        Condition::StaffOn { rank, place, on } => {
            let shown = if *on { "someone" } else { "nobody" };
            combo(ui, ("staff on", at), "Is", shown, 100.0, |ui| {
                ui.selectable_value(on, true, "someone");
                ui.selectable_value(on, false, "nobody");
            });
            rank_combo(ui, ("staff rank", at), "of rank", rank);
            ui.label("or above, on");
            place_combo(ui, ("staff place", at), "", place);
        }
        Condition::PlayerRank { rank, or_above } => {
            rank_combo(ui, ("player rank", at), "Rank", rank);
            ui.checkbox(or_above, "or above");
        }
        Condition::Kd { kd, kills } => {
            let label = ui.label("Kills for each death");
            ui.add(egui::DragValue::new(kd).range(0.0..=100.0).speed(0.1).max_decimals(2)).labelled_by(label.id);
            number(ui, "With at least (kills)", kills, 0..=500);
        }
        Condition::Day { days } => {
            for day in [Day::Monday, Day::Tuesday, Day::Wednesday, Day::Thursday, Day::Friday, Day::Saturday, Day::Sunday] {
                let mut on = days.contains(&day);
                let word = format!("{day:?}");
                if ui.checkbox(&mut on, &word[..3]).changed() {
                    if on {
                        days.push(day);
                        days.sort();
                    } else {
                        days.retain(|d| *d != day);
                    }
                }
            }
        }
        Condition::Time { from, to } => {
            field(ui, "From", from, "18:00", 60.0);
            field(ui, "To", to, "23:59", 60.0);
        }
        Condition::FrameRateUnder { fps } => number(ui, "Under (fps)", fps, 5..=60),
        Condition::Map { words } | Condition::Mode { words } => {
            field(ui, "Words", words, "guardian", 160.0);
        }
        Condition::ServerIs { server, state } => {
            server_combo(ui, ("server is", at), "Server", server, servers);
            let said = |s: ServerState| match s {
                ServerState::Up => "up",
                ServerState::Down => "down",
                ServerState::Full => "full",
                ServerState::Empty => "empty",
            };
            combo(ui, ("server state", at), "is", said(*state), 80.0, |ui| {
                for s in [ServerState::Up, ServerState::Down, ServerState::Full, ServerState::Empty] {
                    ui.selectable_value(state, s, said(s));
                }
            });
        }
        Condition::TeamsUneven { gap } => {
            number(ui, "Biggest team ahead of the smallest by at least (players)", gap, er::GAP_LEAST..=er::GAP_MOST);
        }
    }
}

/// One step's fields.
fn step_fields(ui: &mut Ui, at: usize, step: &mut Step, servers: &[(i64, String)], channels: &[(String, String)]) {
    match step {
        Step::Say { to, text } => {
            where_combo(ui, ("say where", at), to, servers);
            message(ui, "Message", text);
        }
        Step::SayInTurn { to, texts } => {
            where_combo(ui, ("turn where", at), to, servers);
            let mut joined = texts.join("\n");
            let label = ui.label("Messages, one a line");
            if ui.add(egui::TextEdit::multiline(&mut joined).desired_rows(3).desired_width(420.0)).labelled_by(label.id).changed() {
                *texts = joined.split('\n').map(str::to_owned).collect();
            }
        }
        Step::TellPlayer { text } => message(ui, "Message", text),
        Step::TellStaff { rank, place, text } => {
            rank_combo(ui, ("tell rank", at), "Each", rank);
            ui.label("or above, on");
            place_combo(ui, ("tell place", at), "", place);
            message(ui, "Message", text);
        }
        Step::Post { channel, text } => {
            if channels.is_empty() {
                ui.label(RichText::new("The bot can't list a channel it can post in: switch it on, and let it come online.").color(red()));
            } else {
                let shown = channels.iter().find(|(id, _)| id == channel).map_or_else(|| if channel.is_empty() { "pick one".to_owned() } else { format!("{channel} (the bot can't post there)") }, |(_, n)| format!("#{n}"));
                combo(ui, ("post channel", at), "In", shown, 170.0, |ui| {
                    for (id, name) in channels {
                        ui.selectable_value(channel, id.clone(), format!("#{name}"));
                    }
                });
            }
            message(ui, "Message", text);
        }
        Step::Wait { seconds } => number(ui, "Seconds", seconds, 1..=300),
        Step::MovePlayer { team } => {
            let shown = er::plan::titled(team);
            combo(ui, ("team", at), "To", shown, 100.0, |ui| {
                for t in er::TEAMS {
                    ui.selectable_value(team, t.to_owned(), er::plan::titled(t));
                }
            });
        }
        Step::Shuffle | Step::CancelVote => {}
    }
}

/// The draft as it would be saved: a medal trigger's medals read from what's typed, blank turns left out.
fn as_saved(draft: &RuleDraft) -> EventRule {
    let mut rule = draft.rule.clone();
    if let Trigger::Medal { medals } = &mut rule.when {
        *medals = draft.medals.split(',').map(str::trim).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("any")).map(str::to_owned).collect();
    }
    for step in &mut rule.then {
        if let Step::SayInTurn { texts, .. } = step {
            texts.retain(|t| !t.trim().is_empty());
        }
    }
    rule
}

fn draft_of(rule: EventRule) -> RuleDraft {
    let medals = if let Trigger::Medal { medals } = &rule.when { medals.join(", ") } else { String::new() };
    RuleDraft { rule, medals }
}

/// The form, open: WHEN, ONLY IF, THEN, where it runs and its limits, read back as it's written, checked before it's
/// sent.
fn form(gui: &mut Gui, ui: &mut Ui, view: &RulesView) {
    let Some(mut draft) = gui.rules.draft.clone() else { return };
    let servers = view.server_names();
    let channels = view.channels.clone();
    let first_server = servers.first().map_or(0, |(id, _)| *id);
    let first_channel = channels.first().map(|(id, _)| id.clone()).unwrap_or_default();
    let title = if draft.rule.id == 0 { "A new event rule".to_owned() } else { format!("Editing “{}”", draft.rule.name) };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(title).strong());
        ui.horizontal(|ui| {
            field(ui, "Rule name", &mut draft.rule.name, "Welcome", 300.0);
            if draft.rule.id == 0 && draft.rule.reads_teams() {
                // Decided 4 December 2026: a rule reading uneven teams never acts by itself; it's turned on once kept
                draft.rule.on = false;
                ui.add_enabled(false, egui::Checkbox::new(&mut draft.rule.on, "On: it fires"));
                ui.label(RichText::new("A rule that reads uneven teams starts off: check its gap, keep it, then turn it on in the list.").small().color(look::DIM));
            } else {
                ui.checkbox(&mut draft.rule.on, "On: it fires");
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut every = draft.rule.servers == er::Scope::Every;
            if ui.checkbox(&mut every, "On every server").changed() {
                draft.rule.servers = if every { er::Scope::Every } else { er::Scope::Some(servers.iter().map(|(id, _)| *id).collect()) };
            }
            if let er::Scope::Some(list) = &mut draft.rule.servers {
                for (id, name) in &servers {
                    let mut on = list.contains(id);
                    if ui.checkbox(&mut on, name.as_str()).changed() {
                        if on { list.push(*id) } else { list.retain(|s| s != id) }
                    }
                }
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("WHEN").strong());
            let kind = draft.rule.when.kind();
            let mut picked = kind.to_owned();
            combo(ui, "when kind", "Trigger", label_of(&TRIGGERS, kind), 260.0, |ui| {
                for (k, label) in TRIGGERS {
                    ui.selectable_value(&mut picked, k.to_owned(), label);
                }
            });
            if picked != kind {
                draft.rule.when = trigger_of(&picked);
                (draft.rule.cooldown, draft.rule.per_hour) = draft.rule.when.default_limits();
                draft.medals.clear();
            }
            trigger_fields(ui, &mut draft);
        });
        ui.label(RichText::new("ONLY IF (all of them)").strong());
        let mut gone = None;
        for (at, condition) in draft.rule.only_if.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let kind = condition.kind();
                let mut picked = kind.to_owned();
                combo(ui, ("if kind", at), format!("Condition {}", at + 1), label_of(&CONDITIONS, kind), 230.0, |ui| {
                    for (k, label) in CONDITIONS {
                        ui.selectable_value(&mut picked, k.to_owned(), label);
                    }
                });
                if picked != kind {
                    *condition = condition_of(&picked, first_server);
                }
                condition_fields(ui, at, condition, &servers);
                if ui.small_button("Remove").on_hover_text("this condition").clicked() {
                    gone = Some(at);
                }
            });
        }
        if let Some(at) = gone {
            draft.rule.only_if.remove(at);
        }
        if ui.add_enabled(draft.rule.only_if.len() < er::CONDITIONS_MOST, egui::Button::new("Add a condition")).clicked() {
            draft.rule.only_if.push(condition_of("players", first_server));
        }
        ui.label(RichText::new("THEN (in order)").strong());
        let (mut gone, mut swap) = (None, None);
        let count = draft.rule.then.len();
        for (at, step) in draft.rule.then.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let kind = step.kind();
                let mut picked = kind.to_owned();
                combo(ui, ("then kind", at), format!("Step {}", at + 1), label_of(&STEPS, kind), 230.0, |ui| {
                    for (k, label) in STEPS {
                        ui.selectable_value(&mut picked, k.to_owned(), label);
                    }
                });
                if picked != kind {
                    *step = step_of(&picked, &first_channel);
                }
                step_fields(ui, at, step, &servers, &channels);
                if ui.add_enabled(at > 0, egui::Button::new("Up").small()).on_hover_text("this step one place earlier").clicked() {
                    swap = Some((at - 1, at));
                }
                if ui.add_enabled(at + 1 < count, egui::Button::new("Down").small()).on_hover_text("this step one place later").clicked() {
                    swap = Some((at, at + 1));
                }
                if ui.small_button("Remove").on_hover_text("this step").clicked() {
                    gone = Some(at);
                }
            });
        }
        if let Some((a, b)) = swap {
            draft.rule.then.swap(a, b);
        }
        if let Some(at) = gone {
            draft.rule.then.remove(at);
        }
        if ui.add_enabled(draft.rule.then.len() < er::STEPS_MOST, egui::Button::new("Add a step")).clicked() {
            draft.rule.then.push(step_of("say", &first_channel));
        }
        ui.horizontal_wrapped(|ui| {
            number(ui, "Not again for (s)", &mut draft.rule.cooldown, 0..=er::COOLDOWN_MOST);
            number(ui, "At most, an hour", &mut draft.rule.per_hour, 1..=er::PER_HOUR_MOST);
            let mut zone = draft.rule.zone.clone().unwrap_or_default();
            field(ui, "Time zone", &mut zone, "this machine's (or Europe/London)", 200.0);
            draft.rule.zone = (!zone.trim().is_empty()).then_some(zone);
        });
        let saved = as_saved(&draft);
        let names = Names { servers: &servers, channels: &channels };
        for line in er::read::read_back(&saved, &names) {
            ui.label(RichText::new(line).color(look::colour(lore::Colour::Cyan)));
        }
        let check = saved.clone().checked();
        if let Err(why) = &check {
            ui.label(RichText::new(crate::editors::capital(why)).color(red()));
        }
        ui.horizontal(|ui| {
            // An answer on its way: a second click would make a second rule (G6)
            if ui.add_enabled(check.is_ok() && !gui.waiting(&Asked::Rules(true)), egui::Button::new("Save the rule")).clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Save { rule: saved.clone() } });
            }
            if ui.button("Close").clicked() {
                gui.rules.draft = None;
            }
        });
    });
    if gui.rules.draft.is_some() {
        gui.rules.draft = Some(draft);
    }
}

/// Sends an editor's request: its answer shows under [`KEY`].
fn send(gui: &mut Gui, request: Request) {
    gui.edit.said.remove(KEY);
    gui.edit.sure = None;
    gui.ask(request, Asked::Rules(true));
}

/// The dry run shown: what each step would say or do, then Send it once.
fn tried(gui: &mut Gui, ui: &mut Ui) {
    let Some(tried) = gui.rules.tried.clone() else { return };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(format!("A dry run of “{}” on {}: nothing was sent. It would:", tried.name, tried.server_name)).strong());
        for line in &tried.said {
            ui.label(format!("• {line}"));
        }
        ui.horizontal(|ui| {
            let send_it = ui.button(format!("Send it once on {}", tried.server_name)).on_hover_text("for real, exactly that, as a test run that never counts toward its limits");
            if send_it.clicked() {
                gui.rules.tried = None;
                send(gui, Request::EventRule { edit: RuleEdit::Send { trial: tried.trial } });
            }
            if ui.button("Close the dry run").clicked() {
                gui.rules.tried = None;
            }
        });
    });
}

/// The Moderation page's Event rules: the list, the form, the templates, the dry run and the last runs.
pub(crate) fn event_rules(gui: &mut Gui, ui: &mut Ui, view: &RulesView) {
    ui.label(
        RichText::new("WHEN something happens on a server, ONLY IF every condition holds, THEN its steps, in order: say, tell, post to Discord, shuffle… Never a kick, a ban or a mute.")
            .small()
            .color(look::DIM),
    );
    ui.horizontal(|ui| {
        if ui.add_enabled(view.rules.len() < view.most, egui::Button::new("New rule")).clicked() {
            gui.rules.draft = Some(draft_of(EventRule::new("", Trigger::Join, vec![Step::TellPlayer { text: String::new() }])));
            gui.edit.said.remove(KEY);
        }
        let picked = templates::find(&gui.rules.template).map_or("pick one", |t| t.name);
        let mut key = gui.rules.template.clone();
        combo(ui, "template", "From a template", picked, 320.0, |ui| {
            for t in &templates::TEMPLATES {
                ui.selectable_value(&mut key, t.key.to_owned(), templates::label(t)).on_hover_text(format!("{} {}", t.about, templates::starts(t)));
            }
        });
        gui.rules.template = key;
        if let Some(template) = templates::find(&gui.rules.template)
            && ui.add_enabled(view.rules.len() < view.most, egui::Button::new("Open it")).on_hover_text(template.about).clicked()
        {
            // Its posts go to the first channel the bot can post in, to change in the form
            let channel = view.channels.first().map(|(id, _)| id.as_str());
            gui.rules.draft = Some(draft_of(template.rule(channel)));
            gui.edit.said.remove(KEY);
        }
    });
    form(gui, ui, view);
    tried(gui, ui);
    crate::editors::sure_and_said(gui, ui, KEY);
    if view.rules.is_empty() {
        ui.label(RichText::new("No event rules yet: start one from a template, or a new one.").color(look::DIM));
    }
    let up: Vec<(i64, String)> = view.servers.iter().filter(|s| s.up).map(|s| (s.id, s.name.clone())).collect();
    for (at, shown) in view.rules.iter().enumerate() {
        let rule = &shown.rule;
        ui.horizontal_wrapped(|ui| {
            let mut on = rule.on;
            if ui.checkbox(&mut on, RichText::new(rule.name.as_str()).strong()).on_hover_text("on: it fires; off: it's kept and never fires").changed() {
                send(gui, Request::EventRule { edit: RuleEdit::Switch { rule: rule.id, on } });
            }
            ui.label(RichText::new(format!("rule {}", rule.id)).small().color(look::DIM));
            if ui.button("Edit").clicked() {
                gui.rules.draft = Some(draft_of(rule.clone()));
                gui.edit.said.remove(KEY);
            }
            if ui.add_enabled(at > 0, egui::Button::new("Up").small()).on_hover_text("one place up the list").clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Move { rule: rule.id, up: true } });
            }
            if ui.add_enabled(at + 1 < view.rules.len(), egui::Button::new("Down").small()).on_hover_text("one place down the list").clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Move { rule: rule.id, up: false } });
            }
            if !up.is_empty() {
                let mut server = gui.rules.try_on.get(&rule.id).copied().filter(|s| up.iter().any(|(id, _)| id == s)).unwrap_or(up[0].0);
                let shown = up.iter().find(|(id, _)| *id == server).map(|(_, n)| n.clone()).unwrap_or_default();
                combo(ui, ("try on", rule.id), "Try it on", shown, 120.0, |ui| {
                    for (id, name) in &up {
                        ui.selectable_value(&mut server, *id, name.as_str());
                    }
                });
                gui.rules.try_on.insert(rule.id, server);
                if ui.button("Try it").on_hover_text("what each step would say or do there now: nothing is sent").clicked() {
                    send(gui, Request::EventRule { edit: RuleEdit::Try { rule: rule.id, server } });
                }
            }
            if ui.button("Remove").clicked() {
                let question = format!("Remove “{}”? It's gone for good; what it did stays in its runs for 30 days. Turning it off keeps it.", rule.name);
                ask_first(gui, &format!("event:{}", rule.id), KEY, question, Request::EventRule { edit: RuleEdit::Remove { rule: rule.id } });
            }
        });
        crate::editors::sure_and_said(gui, ui, &format!("event:{}", rule.id));
        ui.indent(("event rule", rule.id), |ui| {
            for line in &shown.read {
                ui.label(RichText::new(line.as_str()).color(look::DIM));
            }
        });
    }
    if up.is_empty() && !view.rules.is_empty() {
        ui.label(RichText::new("Trying a rule needs a server whose console is connected.").small().color(look::DIM));
    }
    for left in &view.left_out {
        ui.label(RichText::new(format!("Left out, the others in force: {} (rule {}): {}", left.name, left.id, left.why)).color(red()));
    }
    egui::CollapsingHeader::new(RichText::new(format!("Their last runs ({})", view.runs.len())).strong()).id_salt("event runs").show(ui, |ui| {
        if view.runs.is_empty() {
            ui.label(RichText::new("None yet.").color(look::DIM));
        }
        for run in &view.runs {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(gui.when(run.time)).monospace().color(look::DIM));
                ui.label(RichText::new(run.name.as_str()).strong());
                let how = match run.how.as_str() {
                    "dry" => " · Vergil's dry run there: only recorded",
                    "test" => " · sent once from a dry run",
                    _ => "",
                };
                ui.label(RichText::new(format!("on {}{how}", run.server)).color(look::DIM));
                let colour = if run.result.contains("refused") || run.result.contains("skipped") || run.result.contains("not ") { red() } else { green() };
                ui.label(RichText::new(run.result.as_str()).color(colour));
            });
        }
    });
}
