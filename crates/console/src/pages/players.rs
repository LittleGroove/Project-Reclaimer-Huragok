//! Players: who's on, by server (or, after `/`, the players seen that a search finds, as the window's Find a player).
//! Enter opens a player's card under the list: their player ID, their last IP (hidden until shown), their rank, their
//! strikes, what's in force on them, staff's notes and flags. Warn, mute, shadow mute, kick and ban each ask their time
//! and their reason as two fields, sent as two values (the window's A1); unmute, pardon and unban ask first, and so does
//! clearing their strikes (G3). Everything here reaches every server.
//!
//! A card is asked for once as it's opened (and again after something's done to them, or the service is back): a
//! refused one isn't asked for again and again (the window's G5).

use std::collections::HashMap;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Wrap};
use service::feed::{PlayerCard, Seen};
use service::ipc::{Reply, Request};

use crate::form::{Field, Form, Then};
use crate::text::{address, lines};
use crate::ui::{self, Scroll};
use crate::{Asked, Console};

/// The page's keys.
pub const KEYS: super::Keys = &[
    ("/", "find", "find a player seen: a name, a player ID, #4, team:red, tag:LZ… (Esc: back to who's on)"),
    ("w", "warn", "a private warning, recorded"),
    ("m", "mute", "mute on every server: its time, its reason, what it silences"),
    ("h", "shadow mute", "a shadow mute: they aren't told, and what they say looks sent to them"),
    ("k", "kick", "kick from every server (a time keeps them off that long)"),
    ("b", "ban", "ban from every server (a time makes it a kick that long)"),
    ("u", "unmute", "lift their mute (asks first)"),
    ("p", "pardon", "let them back from a kick (asks first)"),
    ("n", "unban", "lift their ban (asks first)"),
    ("c", "clear strikes", "clear their strikes, and lift what Vergil gave (asks first)"),
];

/// How often a search is read again while it shows.
const FIND_EVERY: f64 = 15.0;

/// A player's card as the console has it.
#[derive(Clone, Debug, Default)]
pub struct Card {
    /// What's kept on them.
    pub card: Option<PlayerCard>,
    /// Why there's none.
    pub refused: Option<String>,
    /// Their strikes, as the service says them.
    pub strikes: Option<(bool, String)>,
}

/// What the Players page has open.
#[derive(Debug, Default)]
pub struct State {
    /// The player picked.
    pub scroll: Scroll,
    /// The player open under the list: their whole player ID.
    pub open: Option<String>,
    /// The search shown (none: who's on).
    pub search: Option<String>,
    /// The search the players seen are for.
    searched: Option<String>,
    /// Players seen, for it.
    pub seen: Vec<Seen>,
    next_find: f64,
    /// Cards asked for (and what came), by player ID.
    pub cards: HashMap<String, Card>,
}

impl State {
    /// The service is back: what was read on request is read again.
    pub(crate) fn back(&mut self) {
        self.cards.clear();
        self.searched = None;
        self.next_find = 0.0;
    }

    /// Something was done (its answer shows under `key`): a player's card is read again, and the search.
    pub(crate) fn changed(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("player:") {
            self.cards.remove(id);
        }
        self.next_find = 0.0;
    }
}

/// A player in the list: their whole player ID and name.
struct Listed {
    id: String,
    name: String,
}

/// The players listed now: who's on (by server, in the servers' order), or the search's.
fn listed(console: &Console) -> Vec<Listed> {
    if console.players.search.is_some() {
        return console.players.seen.iter().map(|seen| Listed { id: seen.player_id.clone(), name: seen.name.clone() }).collect();
    }
    on_now(console).into_iter().map(|player| Listed { id: player.id.clone(), name: player.name.clone() }).collect()
}

/// Who's on, by server in the servers' order, then by their number.
fn on_now(console: &Console) -> Vec<&service::ipc::PlayerRow> {
    let Some(snapshot) = console.model.snapshot.as_ref().filter(|_| console.model.up()) else { return Vec::new() };
    let place = |server: &str| snapshot.status.rows.iter().position(|row| row.name == server).unwrap_or(usize::MAX);
    let mut players: Vec<&service::ipc::PlayerRow> = snapshot.players.iter().collect();
    players.sort_by_key(|player| (place(&player.server), player.number));
    players
}

/// What's due while the page shows: the search read (as it changes, and every 15 s), the card open read once.
pub(crate) fn due(console: &mut Console, now: f64) {
    if let Some(search) = console.players.search.clone()
        && (console.players.searched.as_deref() != Some(search.as_str()) || now >= console.players.next_find)
    {
        console.players.next_find = now + FIND_EVERY;
        console.players.searched = Some(search.clone());
        console.ask(Request::Find { text: search.clone() }, Asked::Find(search));
    }
    if let Some(id) = console.players.open.clone()
        && !console.players.cards.contains_key(&id)
    {
        console.players.cards.insert(id.clone(), Card::default());
        console.ask(Request::Player { player: id.clone() }, Asked::Card(id.clone()));
        console.ask(Request::Strikes { player: id.clone(), clear: false, rule: None, reason: String::new() }, Asked::Strikes(id));
    }
}

/// Players seen, for a search.
pub(crate) fn found(console: &mut Console, text: String, reply: Result<Reply, String>) {
    match reply {
        Ok(reply) if console.players.searched.as_deref() == Some(text.as_str()) => {
            if reply.ok {
                console.players.seen = reply.seen;
            } else {
                console.said = Some((false, reply.message));
            }
        }
        Err(why) => console.said = Some((false, why)),
        Ok(_) => {}
    }
}

/// What's kept on a player came (or why not): kept, never asked again until they're opened again (G5).
pub(crate) fn card(console: &mut Console, id: String, reply: Result<Reply, String>) {
    let entry = console.players.cards.entry(id).or_default();
    match reply {
        Ok(Reply { player: Some(card), .. }) => entry.card = Some(card),
        Ok(reply) => entry.refused = Some(reply.message),
        Err(why) => entry.refused = Some(why),
    }
}

/// A player's strikes came.
pub(crate) fn strikes(console: &mut Console, id: String, reply: Result<Reply, String>) {
    let said = crate::said(&reply);
    console.players.cards.entry(id).or_default().strikes = Some(said);
}

pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let players = listed(console);
    if console.players.scroll.key(key.code, players.len(), super::page_lines(console)) {
        return true;
    }
    match key.code {
        KeyCode::Char('/') => {
            let typed = console.players.search.clone().unwrap_or_default();
            let field = Field::text("Find", "a name (now or before), a player ID or its start, #4, #4 Alpha, team:red, tag:LZ, server:alpha", &typed);
            let form = Form::new("Find a player", "Players Huragok has seen, those on now among them.", vec![field], "Find", Then::Find, "find");
            console.open_form(form);
            return true;
        }
        KeyCode::Esc if console.players.open.is_some() => {
            console.players.open = None;
            return true;
        }
        KeyCode::Esc if console.players.search.is_some() => {
            console.players.search = None;
            console.players.seen.clear();
            return true;
        }
        _ => {}
    }
    let Some(player) = players.get(console.players.scroll.selected) else { return false };
    let (id, name) = (player.id.clone(), console.shown(&player.name));
    match key.code {
        KeyCode::Enter if console.players.open.as_deref() == Some(id.as_str()) => console.players.open = None,
        KeyCode::Enter => {
            // Read afresh as it's opened
            console.players.cards.remove(&id);
            console.players.open = Some(id);
        }
        KeyCode::Char('w') => {
            let form = Form::new(&format!("Warn {name}"), "A private warning, recorded (as they next join, for someone away).", vec![reason("")], "Warn", Then::Moderate(id.clone(), "warn".into()), &format!("warn:{id}"));
            console.open_form(form);
        }
        KeyCode::Char(c @ ('m' | 'h')) => {
            let shadow = c == 'h';
            let about = if shadow {
                "A shadow mute on every server: they aren't told; their chat looks sent and their microphone works, but nobody else hears them."
            } else {
                "A mute on every server (as they join, for someone away); a mute on one already muted adds its time."
            };
            let fields = vec![
                Field::text("Time", "30m, 7d, perm; empty: the server's own", ""),
                reason(""),
                Field::choice("Silences", "", &[("", "voice and text"), ("voice", "voice only"), ("text", "text only")], ""),
                Field::flag("Shadow", "they aren't told", shadow),
            ];
            let what = if shadow { "Shadow mute" } else { "Mute" };
            let draft = format!("{}:{id}", if shadow { "shadowmute" } else { "mute" });
            console.open_form(Form::new(&format!("{what} {name}"), about, fields, what, Then::Moderate(id.clone(), "mute".into()), &draft));
        }
        KeyCode::Char('k') => {
            let fields = vec![Field::text("Time", "a time keeps them off that long (30m, 7d); empty: the server's own kick", ""), reason("")];
            console.open_form(Form::new(&format!("Kick {name}"), "Off every server.", fields, "Kick", Then::Moderate(id.clone(), "kick".into()), &format!("kick:{id}")));
        }
        KeyCode::Char('b') => {
            let fields = vec![Field::text("Time", "empty or perm: for good; a time makes it a kick that long", ""), reason("")];
            console.open_form(Form::new(&format!("Ban {name}"), "From every server.", fields, "Ban", Then::Moderate(id.clone(), "ban".into()), &format!("ban:{id}")));
        }
        KeyCode::Char(c @ ('u' | 'p' | 'n')) => {
            let (what, question) = match c {
                'u' => ("unmute", format!("Lift {name}'s mute, on every server?")),
                'p' => ("pardon", format!("Let {name} back from their kick, on every server?")),
                _ => ("unban", format!("Lift {name}'s ban, on every server?")),
            };
            let request = Request::Moderate { what: what.into(), player: id.clone(), time: None, reason: String::new(), by: String::new(), kind: String::new(), shadow: false };
            console.confirm(question, request, &format!("player:{id}"));
        }
        KeyCode::Char('c') => {
            let about = format!("This clears {name}'s strikes on every list and lifts what Vergil gave them, on every server: their ladder starts again.");
            let form = Form::new(&format!("Clear {name}'s strikes?"), &about, vec![reason("")], "yes, clear them", Then::ClearStrikes(id.clone()), &format!("clear:{id}"));
            console.open_form(form);
        }
        _ => return false,
    }
    true
}

fn reason(text: &str) -> Field {
    Field::text("Reason", "what they read, and the record keeps", text)
}

/// A form sent: the act on the player, their strikes cleared, or the search.
pub(crate) fn sent(console: &mut Console, form: &Form) -> Option<(Request, String)> {
    match &form.then {
        Then::Moderate(id, what) => {
            let time = Some(form.word("Time")).filter(|time| !time.is_empty() && what != "warn");
            let mute = what == "mute";
            let request = Request::Moderate {
                what: what.clone(),
                player: id.clone(),
                time,
                reason: form.word("Reason"),
                by: String::new(),
                kind: if mute { form.word("Silences") } else { String::new() },
                shadow: mute && form.word("Shadow") == "true",
            };
            Some((request, format!("player:{id}")))
        }
        Then::ClearStrikes(id) => {
            let request = Request::Strikes { player: id.clone(), clear: true, rule: None, reason: form.word("Reason") };
            Some((request, format!("player:{id}")))
        }
        Then::Find => {
            let text = form.word("Find");
            console.players.search = if text.is_empty() { None } else { Some(text) };
            console.players.scroll = Scroll::default();
            console.players.open = None;
            console.players.seen.clear();
            None
        }
        _ => None,
    }
}

pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    let open = console.players.open.clone();
    let count = listed(console).len();
    let list_height = (count as u16 + 2).min(if open.is_some() { (area.height / 2).max(4) } else { area.height });
    let [title, list, below] = Layout::vertical([Constraint::Length(1), Constraint::Length(list_height), Constraint::Min(0)]).areas(area);
    match &console.players.search {
        Some(search) => {
            let title_line = Line::from(vec![
                Span::styled(format!(" Players seen matching \"{}\"", console.shown(search)), ui::bold()),
                Span::styled(format!(" · {} found · Esc: back to who's on", count), ui::dim()),
            ]);
            frame.render_widget(Paragraph::new(title_line), title);
            let rows: Vec<Row> = console
                .players
                .seen
                .iter()
                .map(|seen| {
                    let near = if seen.near { " (near the name typed)" } else { "" };
                    Row::new(vec![
                        Cell::from(format!("{}{near}", console.shown(&seen.name))),
                        Cell::from(if seen.on.is_empty() { "-".to_owned() } else { console.shown(&seen.on) }),
                        Cell::from(console.when(seen.last_seen)),
                        Cell::from(seen.visits.to_string()),
                        Cell::from(console.shown(&seen.rank)),
                        Cell::from(console.shown(&seen.names.join(", "))),
                    ])
                })
                .collect();
            let widths = [Constraint::Min(14), Constraint::Min(14), Constraint::Length(16), Constraint::Length(6), Constraint::Length(12), Constraint::Min(10)];
            ui::table(frame, list, &["Name", "On now", "Last seen", "Visits", "Rank", "Other names"], rows, &widths, &mut console.players.scroll, "Nobody Huragok has seen matches that.");
        }
        None => {
            let players = on_now(console);
            let servers = console.model.rows().iter().filter(|row| row.players.unwrap_or(0) > 0).count();
            let title_line = Line::from(vec![
                Span::styled(" Who's on", ui::bold()),
                Span::styled(format!(" · {} on {} · / finds anyone seen", players.len(), crate::text::many(servers, "server", "servers")), ui::dim()),
            ]);
            frame.render_widget(Paragraph::new(title_line), title);
            let rows: Vec<Row> = players
                .iter()
                .map(|player| {
                    Row::new(vec![
                        Cell::from(console.shown(&player.server)),
                        Cell::from(format!("#{}", player.number)),
                        Cell::from(console.shown(&player.name)),
                        Cell::from(console.shown(&player.rank)),
                        Cell::from(console.shown(&player.team)),
                        Cell::from(if player.muted { Span::styled("muted", ui::look()) } else { Span::raw("") }),
                    ])
                })
                .collect();
            let servers: Vec<String> = players.iter().map(|player| console.shown(&player.server)).collect();
            let names: Vec<String> = players.iter().map(|player| console.shown(&player.name)).collect();
            let widths = [
                ui::fit("Server", servers.iter().map(String::as_str), 24),
                Constraint::Length(4),
                ui::fit("Name", names.iter().map(String::as_str), 28),
                Constraint::Length(12),
                Constraint::Length(8),
                Constraint::Length(6),
            ];
            ui::table(frame, list, &["Server", "#", "Name", "Rank", "Team", ""], rows, &widths, &mut console.players.scroll, "Nobody is on.");
        }
    }
    if let Some(id) = open {
        let lines = card_lines(console, &id);
        let block = Block::default().borders(Borders::TOP).border_style(ui::dim());
        frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), below);
    }
}

/// A player's card, open.
fn card_lines(console: &Console, id: &str) -> Vec<Line<'static>> {
    let entry = console.players.cards.get(id).cloned().unwrap_or_default();
    let name = entry
        .card
        .as_ref()
        .map(|card| card.name.clone())
        .or_else(|| listed(console).into_iter().find(|player| player.id == id).map(|player| player.name))
        .unwrap_or_default();
    let mut out = vec![Line::from(vec![Span::styled(format!(" {}", console.shown(&name)), ui::bold()), Span::styled(format!("  {}", crate::text::clean(id)), ui::dim())])];
    match (&entry.card, &entry.refused) {
        (Some(card), _) => {
            let ip = address(&card.ip, console.ips);
            let hidden = if !console.ips && !card.ip.is_empty() { " (x shows IPs)" } else { "" };
            let rank = if card.rank_by.is_empty() { console.shown(&card.rank) } else { format!("{} (by {}, {})", console.shown(&card.rank), console.shown(&card.rank_by), console.when(card.rank_time)) };
            out.push(Line::raw(format!(" rank {rank} · last IP {ip}{hidden}")));
            if card.balance_kept {
                out.push(Line::styled(" never moved by team balance", ui::dim()));
            }
            for flag in &card.flags {
                let why = if flag.why.is_empty() { String::new() } else { format!(": {}", console.shown(&flag.why)) };
                out.push(Line::styled(format!(" flag {}{why} (by {})", console.shown(&flag.flag), console.shown(&flag.by)), ui::look()));
            }
            for note in card.notes.iter().take(5) {
                out.push(Line::styled(format!(" note #{} {} · {}: {}", note.id, console.when(note.time), console.shown(&note.by), console.shown(&note.text)), ui::dim()));
            }
            if card.notes.len() > 5 {
                out.push(Line::styled(format!(" and {} more notes (`huragok note`)", card.notes.len() - 5), ui::dim()));
            }
        }
        (None, Some(why)) => out.push(Line::styled(format!(" {}", console.shown(why)), ui::look())),
        (None, None) => out.push(Line::styled(" Reading what's kept on them…", ui::dim())),
    }
    match &entry.strikes {
        Some((ok, text)) => {
            for line in lines(text) {
                out.push(Line::styled(format!(" {}", console.shown(&line)), if *ok { ratatui::style::Style::new() } else { ui::look() }));
            }
        }
        None => out.push(Line::styled(" Reading their strikes…", ui::dim())),
    }
    let in_force: Vec<&service::feed::InForce> = console.model.snapshot.as_ref().map(|s| s.in_force.iter().filter(|f| f.player_id == id).collect()).unwrap_or_default();
    if in_force.is_empty() {
        out.push(Line::styled(" Nothing in force on them.", ui::dim()));
    }
    for entry in in_force {
        let until = match entry.until {
            None => "for good".to_owned(),
            Some(until) => format!("until {}", console.when(until)),
        };
        let why = if entry.reason.is_empty() { String::new() } else { format!(" · {}", console.shown(&entry.reason)) };
        let waiting = if entry.waiting { " (as they're back)" } else { "" };
        out.push(Line::styled(format!(" {}{waiting} {until}, by {}{why}", entry.kind.to_uppercase(), console.shown(&entry.by)), ui::bad()));
    }
    out.push(Line::styled(" w warn · m mute · h shadow mute · k kick · b ban · u unmute · p pardon · n unban · c clear strikes", ui::dim()));
    if let Some((ok, text)) = console.answers.get(&format!("player:{id}")) {
        for line in lines(text) {
            out.push(Line::styled(format!(" {}", console.shown(&line)), ui::answer(*ok)));
        }
    }
    out
}
