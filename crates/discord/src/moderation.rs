//! What a ticket's buttons do (the Python version's `buttons.py`). Each press that acts runs the command someone would
//! type in game, through Vergil as the member who pressed it ([`vergil::Vergil::discord`]): the same rank, never on
//! someone of their rank or above, on the one ledger with their Discord ID beside their name; a probationary
//! moderator's press becomes a request. A custom_id says all there is to know (`huragok:t:<ticket>:<action>`), and the
//! rest is read from the database, so a button from before a restart still works, on a card in a log channel too.
//!
//! - **A press must come from the ticket's current card**: an old copy says where the card is now.
//! - **A refusal comes before the form opens**, and a button whose label has gone stale says so (Unmute on someone
//!   who isn't muted any more), and the card catches up.
//! - **Someone else just acted on this player**: said once; pressed again, it's meant.
//! - **A reason is passed in quotes**, so "never" or "2h" in it isn't read as a time.
//! - **A double press of Close or Confirm acts once** (the ticket's state, the request's, say so).
//! - What a press did goes on the card from the ledger, where it's sure to be by now.

use serde_json::{Value, json};
use vergil::Rank;

use crate::bot::{Asked, Bot, Cx};
use crate::clean::{clean, clean_for};
use crate::model::Interaction;
use crate::store::{self, State};
use crate::texts::say;

/// What a press did, as the ledger has it: case, kind, duration, reason, ok, dry run, the server's answer.
type PressedRow = (i64, String, Option<i64>, String, bool, bool, Option<String>);

/// Another moderator's act this recent, and what's pressed was probably meant before it.
const JUST_NOW: i64 = 60;

/// The command behind each button.
fn command_of(action: &str) -> &str {
    match action {
        "letback" => "pardon",
        "pardonstrike" => "pardonplayer",
        other => other,
    }
}

/// A text box in a form, in a Label (Discord's newer form).
pub(crate) fn text_box(id: &str, label: &str, placeholder: &str, required: bool, long: bool, value: &str) -> Value {
    let mut input = json!({"type": 4, "custom_id": id, "style": if long { 2 } else { 1 }, "required": required, "max_length": if long { 1000 } else { 100 }});
    if !placeholder.is_empty() {
        input["placeholder"] = json!(crate::clean::cut(placeholder, 100));
    }
    if !value.is_empty() {
        input["value"] = json!(value);
    }
    json!({"type": 18, "label": crate::clean::cut(label, 45), "component": input})
}

/// A pick of a few in a form, in a Label.
pub(crate) fn pick_box(id: &str, label: &str, options: &[(String, String)], required: bool) -> Value {
    let options: Vec<Value> = options.iter().take(25).map(|(value, label)| json!({"label": crate::clean::cut(label, 100), "value": crate::clean::cut(value, 100)})).collect();
    json!({"type": 18, "label": crate::clean::cut(label, 45), "component": {"type": 3, "custom_id": id, "options": options, "required": required, "min_values": if required { 1 } else { 0 }, "max_values": 1}})
}

/// What was typed for how long, as the commands take it: "7 days" and "7d" are "7d", "forever" and "perm" are
/// "perm", nothing is "". `None`: it can't be read.
pub(crate) fn how_long(text: &str) -> Option<String> {
    let typed = text.trim().to_lowercase();
    if typed.is_empty() {
        return Some(String::new());
    }
    if matches!(typed.as_str(), "perm" | "permanent" | "forever" | "for good") {
        return Some("perm".to_owned());
    }
    let digits: String = typed.chars().take_while(char::is_ascii_digit).collect();
    let unit = typed[digits.len()..].trim();
    let unit = match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => "s",
        "m" | "min" | "mins" | "minute" | "minutes" => "m",
        "h" | "hr" | "hrs" | "hour" | "hours" => "h",
        "d" | "day" | "days" => "d",
        "w" | "week" | "weeks" => "w",
        _ => return None,
    };
    let number: u64 = digits.parse().ok().filter(|n| *n > 0)?;
    Some(format!("{number}{unit}"))
}

impl Bot {
    /// Who may run a command: `command_ranks`, else its own; `None` when it's switched off.
    pub(crate) fn needed(&self, cx: &Cx<'_>, command: &str) -> Option<Rank> {
        let own = vergil::Book::new(cx.db).command_ranks().ok().and_then(|ranks| ranks.get(command).copied());
        match own {
            Some(vergil::rank::Needs::Off) => None,
            Some(vergil::rank::Needs::Rank(rank)) => Some(rank),
            None => vergil::command::find_spec(command).map(|s| s.rank).or(Some(Rank::Moderator)),
        }
    }

    fn refused_before(&self, cx: &Cx<'_>, rank: Rank, command: &str) -> Option<String> {
        match self.needed(cx, command) {
            None => Some(format!("!{command} is switched off here.")),
            Some(needed) if rank < needed && !(rank == Rank::Probationary && needed == Rank::Moderator) => Some(format!("That's for {} and up.", needed.plural())),
            _ => None,
        }
    }

    /// A press on a ticket's card.
    pub(crate) fn ticket_button(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, action: &str) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else {
            self.answer(cx, i, "That ticket's gone.", None);
            return;
        };
        let places = ticket.places.clone().unwrap_or_default();
        if let Some(message) = &i.message
            && !places.message.is_empty()
            && message.id != places.message
        {
            let text = format!("That's an old copy of {}: [the card is here]({}).", say(&self.settings, "ticket.number", &[("number", &number.to_string())]), self.link(&places));
            self.answer(cx, i, &text, None);
            return;
        }
        let rank = self.rank_of(cx, i);
        if rank < Rank::Probationary {
            self.answer(cx, i, "These buttons are for staff.", None);
            return;
        }
        let player = ticket.player.clone();
        let who = self.who(cx, i);
        match action {
            "acknowledge" | "close" => {
                if let Some(why) = self.cant_close(cx, rank, "Closing tickets") {
                    self.answer(cx, i, &why, None);
                    return;
                }
                if ticket.problem.starts_with("appeal:") && self.appeal_undecided(cx, number) {
                    self.appeal_closed(cx, number);
                }
                self.finding_seen(cx, i, &ticket);
                self.close(cx, number, who.as_str(), "");
                self.acknowledge_press(cx, i);
            }
            "dismiss" => {
                if let Some(why) = self.cant_close(cx, rank, "Dismissing") {
                    self.answer(cx, i, &why, None);
                    return;
                }
                self.dismissed(cx, number);
                self.finding_seen(cx, i, &ticket);
                self.close(cx, number, who.as_str(), "ticket.dismissed");
                self.acknowledge_press(cx, i);
            }
            "thread" => self.discuss(cx, i, number),
            "server" => self.power_from_alert(cx, i, ticket.server),
            "whois" | "said" => {
                if let Some(why) = self.refused_before(cx, rank, action) {
                    self.answer(cx, i, &why, None);
                    return;
                }
                let member = self.as_member(cx, i, None);
                let cut = rank < Rank::Admin;
                self.ask_vergil(member, action, &player, Asked::Answer { interaction: Box::new(i.clone()), private: true, cut });
            }
            "note" => {
                if let Some(why) = crate::ranks::own_refused(cx.db, rank, "/note") {
                    self.answer(cx, i, &why, None);
                    return;
                }
                if !self.settings.on("notes.enabled") {
                    self.answer(cx, i, "Notes aren't switched on here.", None);
                    return;
                }
                let title = self.titled(cx, "Note", &player, &ticket.player_name);
                self.form(cx, i, &format!("huragok:f:{number}:note"), &title, vec![text_box("note", "The note", "What staff should know", true, true, "")]);
            }
            "unmute" | "letback" | "unban" => {
                let now = self.standing(cx, &player);
                let (still, word) = match action {
                    "unmute" => (now.muted, "They aren't muted any more."),
                    "letback" => (now.kicked, "Nothing's keeping them out any more."),
                    _ => (now.banned, "They aren't banned any more."),
                };
                if !still {
                    self.show(cx, number);
                    self.answer(cx, i, word, None);
                    return;
                }
                // A lift is what most undoes someone else's act of a moment ago: asked once, as the others are
                if let Some(first) = self.got_there_first(cx, i, number, &player) {
                    self.answer(cx, i, &first, None);
                    return;
                }
                self.act(cx, i, number, action, "", "");
            }
            "mute" | "kick" | "ban" | "warn" => {
                if let Some(why) = self.refused_before(cx, rank, action) {
                    self.answer(cx, i, &why, None);
                    return;
                }
                if action == "ban" && self.standing(cx, &player).banned {
                    self.show(cx, number);
                    self.answer(cx, i, "They're banned already.", None);
                    return;
                }
                if let Some(first) = self.got_there_first(cx, i, number, &player) {
                    self.answer(cx, i, &first, None);
                    return;
                }
                let title = self.titled(cx, &say(&self.settings, &format!("button.{action}"), &[]), &player, &ticket.player_name);
                let label = self.label(cx, &player, &ticket.player_name);
                let mut boxes = Vec::new();
                match action {
                    "mute" => {
                        boxes.push(text_box("time", "How long", "2h, 7d, or perm", true, false, ""));
                        // What it silences and whether they're told (decided 3 December 2026): picks in a form, as
                        // /mute's; a shadow one is !shadowmute, at its rank
                        let kinds = [("all", "Voice and text"), ("voice", "Voice only: they can still type"), ("text", "Text only: they can still talk")];
                        boxes.push(pick_box("kind", "What it silences", &kinds.map(|(v, l)| (v.to_owned(), l.to_owned())), false));
                        let told = [("told", "Told: they know they're muted"), ("shadow", "Shadow: they aren't told")];
                        boxes.push(pick_box("shadow", "Told or not", &told.map(|(v, l)| (v.to_owned(), l.to_owned())), false));
                    }
                    // A kick with no time is the server's own, for someone on it: once they've left, it takes a time
                    "kick" if self.standing(cx, &player).on => boxes.push(text_box("time", "How long", "Empty: 10m or more. Or 30m, 12h", false, false, "")),
                    "kick" => boxes.push(text_box("time", "How long", "They've left: 30m, 12h, 7d", true, false, "")),
                    _ => {}
                }
                boxes.push(text_box("why", "Why", &label, action == "ban" || action == "warn", true, ""));
                self.form(cx, i, &format!("huragok:f:{number}:{action}"), &title, boxes);
            }
            "strike" => {
                if let Some(why) = self.refused_before(cx, rank, "strike") {
                    self.answer(cx, i, &why, None);
                    return;
                }
                // The lists a strike does something on: never one taken off, or one that only reports
                let rules: Vec<(String, String)> = vergil::Book::new(cx.db)
                    .rules()
                    .map(|(live, _)| live)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| !r.report_only)
                    .take(25)
                    .map(|r| (r.name.clone(), r.name))
                    .collect();
                if rules.is_empty() {
                    self.answer(cx, i, "There are no word lists to strike on.", None);
                    return;
                }
                let title = self.titled(cx, "Strike", &player, &ticket.player_name);
                self.form(cx, i, &format!("huragok:f:{number}:strike"), &title, vec![pick_box("rule", "Which list", &rules, true), text_box("why", "What they did", "Said in voice, say", false, true, "")]);
            }
            "pardonstrike" => {
                if let Some(why) = self.refused_before(cx, rank, "pardonplayer") {
                    self.answer(cx, i, &why, None);
                    return;
                }
                let rules = self.struck_on_card(cx, &ticket);
                let names: Vec<String> = rules.iter().filter_map(|r| cx.db.query_row("SELECT name FROM word_rules WHERE id = ?1", [r], |row| row.get::<_, String>(0)).ok()).collect();
                // A list's name is one word, as Vergil reads it (in quotes it was no list at all)
                let which = if names.len() == 1 { names[0].clone() } else { "all".to_owned() };
                self.act(cx, i, number, "pardonstrike", &which, "");
            }
            "deny" if ticket.problem.starts_with("appeal:") => {
                if let Some(why) = self.appeal_refused(cx, i, number) {
                    self.answer(cx, i, &why, None);
                    return;
                }
                if self.appeal_undecided(cx, number) {
                    self.appeal_deny_form(cx, i, number);
                } else {
                    self.answer(cx, i, "That appeal has been decided already.", None);
                }
            }
            "confirm" | "deny" => self.request_press(cx, i, number, &ticket, action),
            "lift" | "shorten" => self.appeal_press(cx, i, number, &ticket, action),
            "appealagain" => {
                if let Some(why) = self.appeal_refused(cx, i, number) {
                    self.answer(cx, i, &why, None);
                    return;
                }
                self.let_again(cx, number, who.as_str());
                self.acknowledge_press(cx, i);
            }
            "banthename" | "allowname" => self.name_press(cx, i, number, &ticket, action),
            "about" => {
                let picked = i.values().first().map(|v| self.meant(v)).unwrap_or_default();
                if picked.is_empty() {
                    self.acknowledge_press(cx, i);
                    return;
                }
                let name = self.name_of(cx, &picked, "");
                let key = store::player_key(cx.db, &picked, &name, cx.clock.wall);
                let _ = store::set_player(cx.db, number, key, &name);
                let line = say(&self.settings, "ticket.about_set", &[("who", who.as_str()), ("player", self.tag(cx, &picked, &name, true).as_str())]);
                self.add_line(cx, number, &line, true);
                self.acknowledge_press(cx, i);
                self.show(cx, number);
            }
            _ => self.answer(cx, i, "That button does nothing now.", None),
        }
    }

    /// A finding's ticket closed here by someone (Acknowledge, Close, Dismiss): the finding is marked seen, by them, as
    /// the window's Seen and `/clearfindings` mark it (decided 3 December 2026: one press clears it everywhere). A
    /// ticket finishing itself (gone stale) marks nothing: nobody saw it.
    fn finding_seen(&mut self, cx: &Cx<'_>, i: &Interaction, ticket: &store::Ticket) {
        if !ticket.problem.starts_with("finding:") {
            return;
        }
        let by = self.as_member(cx, i, None).name;
        let seen = vergil::Book::new(cx.db).see_findings(vergil::book::Seeing::Ticket(ticket.id), &by, cx.clock.wall).unwrap_or_default();
        for id in seen {
            self.log(crate::bot::Level::Info, format!("finding {id} marked seen: its ticket {} was closed in Discord by {by}", ticket.id));
        }
    }

    /// The press acknowledged (Discord's "deferred update"): the card itself catches up through the outbox.
    pub(crate) fn acknowledge_press(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let call = crate::rest::Call::new(crate::rest::Method::Post, format!("interactions/{}/{}/callback", i.id, i.token), Some(json!({"type": 6}))).without_token();
        self.put(cx, crate::outbox::Queued::new(call, crate::outbox::Priority::Answer, format!("interaction:{}", i.id), "a press acknowledged", crate::bot::Then::Answered { token: i.token.clone(), lasts: None }));
    }

    /// A form's title naming a player, in Discord's 45 characters: a long name is cut before the ID is, as the ID is
    /// what tells two apart.
    fn titled(&self, cx: &Cx<'_>, words: &str, player: &str, given: &str) -> String {
        let name = vergil::tag::shown_name(&self.name_of(cx, player, given));
        let tail = if vergil::tag::is_player_id(player) { format!(" {}", vergil::tag::short_id(player)) } else { String::new() };
        let room = 45usize.saturating_sub(words.chars().count() + 2 + tail.chars().count()).max(1);
        let name = if name.chars().count() > room { format!("{}…", name.chars().take(room - 1).collect::<String>().trim_end()) } else { name };
        crate::clean::cut(&format!("{words}: {name}{tail}"), 45)
    }

    /// Someone else just acted on this player, so this press may be about what's no longer so: said once. Vergil's own
    /// acts and an event rule's are nobody else's (a rule's act holds no staff press up).
    fn got_there_first(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, player: &str) -> Option<String> {
        let member = i.who().id();
        let key = (number, member.clone());
        if let Some(at) = self.warned.remove(&key)
            && cx.clock.mono.duration_since(at).as_secs() < JUST_NOW as u64
        {
            return None; // pressed again: meant
        }
        let row: Option<(String, Option<i64>, String, Option<String>)> = cx
            .db
            .query_row(
                "SELECT a.kind, a.duration, a.by_name, a.by_member FROM actions a JOIN players p ON p.id = a.player
                 WHERE p.player_id = ?1 AND a.time > ?2 AND a.ok = 1 AND a.dry_run = 0 AND a.source NOT IN ('vergil', 'rule') AND COALESCE(a.by_member, '') != ?3
                 AND a.kind IN ('mute', 'unmute', 'kick', 'pardon', 'ban', 'unban', 'warn') ORDER BY a.id DESC LIMIT 1",
                db::rusqlite::params![player, cx.clock.wall - JUST_NOW, member],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .ok();
        let (kind, duration, by, by_member) = row?;
        self.warned.insert(key, cx.clock.mono);
        let done = match (kind.as_str(), duration) {
            ("ban", Some(_)) | ("kick", _) => "kicked",
            ("ban", None) => "banned",
            ("mute", _) => "muted",
            ("unmute", _) => "unmuted",
            ("pardon", _) => "let back",
            ("unban", _) => "unbanned",
            _ => "warned",
        };
        let _ = number;
        Some(format!("{} {done} {} a moment ago. Nothing was done: press again if you mean it.", self.actor(cx, &by, by_member.as_deref()), self.tag(cx, player, "", false)))
    }

    /// A form sent from a ticket.
    pub(crate) fn ticket_form(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, action: &str) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else {
            self.answer(cx, i, "That ticket's gone.", None);
            return;
        };
        let why = i.field("why");
        match action {
            "note" => {
                // Checked again as it's sent, as the press was: a form made up by hand, or a rank taken since the
                // form opened, writes nothing (audit 2026-12-07, C9)
                let rank = self.rank_of(cx, i);
                let refused = if rank < Rank::Probationary { Some("These buttons are for staff.".to_owned()) } else { crate::ranks::own_refused(cx.db, rank, "/note") };
                if let Some(why) = refused {
                    self.answer(cx, i, &why, None);
                    return;
                }
                if !self.settings.on("notes.enabled") {
                    self.answer(cx, i, "Notes aren't switched on here.", None);
                    return;
                }
                let note = i.field("note");
                if note.trim().is_empty() {
                    self.answer(cx, i, "Nothing was written.", None);
                    return;
                }
                let who = self.who(cx, i);
                self.add_note(cx, i, &ticket.player, &note, None);
                let line = say(&self.settings, "ticket.noted", &[("who", who.as_str())]);
                self.add_line(cx, number, &line, true);
                self.show(cx, number);
                self.acknowledge_form(cx, i);
            }
            "mute" | "kick" | "ban" | "warn" => {
                let Some(length) = how_long(&i.field("time")) else {
                    self.answer(cx, i, "That length can't be read: 30m, 2h, 7d, or perm.", None);
                    return;
                };
                if action == "kick" && length.is_empty() && !ticket.player.is_empty() && !self.standing(cx, &ticket.player).on {
                    let text = format!("{} isn't on a server: a kick needs a time, like 30m or 12h.", self.tag(cx, &ticket.player, &ticket.player_name, false));
                    self.answer(cx, i, &text, None);
                    return;
                }
                // A mute's picks: nothing picked is a told mute of both, as `!mute` is
                let how = vergil::MuteHow { kind: vergil::MuteKind::parse(&i.field("kind")).unwrap_or_default(), shadow: i.field("shadow") == "shadow" };
                self.act_as(cx, i, number, action, &length, &why, how);
            }
            "strike" => {
                let rule = i.field("rule");
                if rule.is_empty() {
                    self.answer(cx, i, "Pick a list.", None);
                    return;
                }
                // A list's name is one word, as Vergil reads it (in quotes it was no list at all)
                let words = rule.split_whitespace().next().unwrap_or_default().to_owned();
                self.act(cx, i, number, "strike", &words, &why);
            }
            "deny" => self.request_denied(cx, i, number, &ticket, &why),
            "appealdeny" => self.appeal_denied(cx, i, number, &why, &i.field("again")),
            "shorten" => {
                let Some(length) = how_long(&i.field("time")).filter(|l| !l.is_empty() && l != "perm") else {
                    self.answer(cx, i, "How long, from now: 30m, 2h, 7d.", None);
                    return;
                };
                self.appeal_shortened(cx, i, number, &ticket, &length, &why);
            }
            _ => self.answer(cx, i, "That form is from before: it does nothing now.", None),
        }
    }

    /// A form sent and dealt with: nothing to say, the card says it.
    pub(crate) fn acknowledge_form(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if i.message.is_some() { self.acknowledge_press(cx, i) } else { self.done_answer(cx, i, "Done.") }
    }

    /// A press that acts, run as the presser: its ledger lines on the card once Vergil's answered.
    pub(crate) fn act(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, action: &str, length: &str, why: &str) {
        self.act_as(cx, i, number, action, length, why, vergil::MuteHow::default());
    }

    /// The same, a mute's picks given (what it silences; a shadow one runs as `!shadowmute`, at its rank).
    #[allow(clippy::too_many_arguments)] // a press and what its form picked
    pub(crate) fn act_as(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, action: &str, length: &str, why: &str, how: vergil::MuteHow) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let player = ticket.player.clone();
        if player.is_empty() {
            self.answer(cx, i, "This card isn't about anyone: pick who it's about first.", None);
            return;
        }
        let command = if action == "mute" && how.shadow { "shadowmute" } else { command_of(action) };
        let mut words = vec![player.clone()];
        if action == "ban" {
            words.push("perm".to_owned());
        } else if !length.is_empty() {
            words.push(length.to_owned());
        }
        if !why.trim().is_empty() {
            words.push(format!("\"{}\"", why.trim().replace('"', "'"))); // one word, in quotes: a reason starting "never" or "2h" is only a reason
        }
        let member = self.as_member(cx, i, None);
        let after = store::top_id(cx.db, "actions", "id");
        if member.rank != Rank::Probationary {
            self.expect(cx, &player, &member.member, number);
        }
        let by = self.who(cx, i).0;
        let cut = self.rank_of(cx, i) < Rank::Admin;
        self.ask_vergil_as(member, command, &words.join(" "), how.kind, Asked::Button { interaction: Box::new(i.clone()), ticket: number, action: action.to_owned(), after, cut, by });
    }

    /// Vergil's answer to a press: what it did, on the card, from the ledger; the presser told only when it didn't.
    #[allow(clippy::too_many_arguments)] // what a press was
    pub(crate) fn button_answered(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, action: &str, after: i64, cut: bool, by: &str, reply: vergil::LocalReply) {
        let member = i.who().id();
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let rank = self.rank_of(cx, i);
        if crate::ranks::in_game(&self.settings, rank) == Rank::Probationary && reply.ok {
            // A request: on this card, and the request's own card says how it went
            if let Some(request) = cx.db.query_row("SELECT MAX(id) FROM requests", [], |r| r.get::<_, Option<i64>>(0)).ok().flatten() {
                let value = json!({"ticket": number, "member": member}).to_string();
                let _ = store::set_post(cx.db, &format!("request-from:{request}"), None, Some(&value), cx.clock.wall);
            }
            let line = say(&self.settings, "ticket.asked", &[("who", by), ("what", &say(&self.settings, &format!("button.{action}"), &[]).to_lowercase())]);
            self.add_line(cx, number, &line, true);
            self.show(cx, number);
            self.done_answer(cx, i, &clean_for(&crate::clean::cut_ids(&reply.message), false));
            return;
        }
        let lines = self.ledger_lines(cx, &ticket.player, &member, after);
        let took = lines.iter().any(|(_, _, ok)| *ok);
        if lines.is_empty() {
            let _ = self.take_expected(cx, &ticket.player, &member);
        }
        for (_, line, _) in &lines {
            self.add_line(cx, number, line, took);
        }
        if action == "strike" && reply.ok {
            // A strike's own act is the strike's card: it joins this one as the strikes are followed
            self.expect(cx, &ticket.player, &member, number);
        }
        if action == "pardonstrike" && reply.ok {
            let line = say(&self.settings, "ticket.strike_pardoned", &[("who", by), ("count", "their strikes"), ("why", "")]);
            self.add_line(cx, number, &line, true);
        }
        let worked = took || (reply.ok && matches!(action, "strike" | "pardonstrike" | "warn"));
        if worked && action == "lift" {
            self.appeal_lifted(cx, number, by);
            self.acknowledge_form(cx, i);
            return;
        }
        if worked && let Some(length) = action.strip_prefix("shorten:") {
            self.decide(cx, number, "shortened", by, "", length, None);
            self.acknowledge_form(cx, i);
            return;
        }
        if worked {
            if matches!(action, "mute" | "kick" | "ban" | "warn" | "strike") {
                self.upheld(cx, number);
            }
            let moved = self.touched(cx, number);
            if !moved {
                self.show(cx, number);
            }
            self.acknowledge_form(cx, i);
            return;
        }
        self.show(cx, number);
        let text = if reply.message.trim().is_empty() { "That didn't go through.".to_owned() } else { reply.message.clone() };
        let text = if cut { crate::clean::cut_ids(&text) } else { text };
        self.done_answer(cx, i, &clean_for(&text, false));
    }

    /// What a press did, as the card tells it, from the ledger: (case, line, whether it took).
    fn ledger_lines(&self, cx: &Cx<'_>, player: &str, member: &str, after: i64) -> Vec<(i64, String, bool)> {
        let rows: Vec<PressedRow> = cx
            .db
            .prepare(
                "SELECT a.id, a.kind, a.duration, a.reason, a.ok, a.dry_run, a.reply FROM actions a JOIN players p ON p.id = a.player
                 WHERE p.player_id = ?1 AND a.by_member = ?2 AND a.id > ?3 ORDER BY a.id",
            )
            .and_then(|mut s| s.query_map(db::rusqlite::params![player, member, after], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? != 0, r.get::<_, i64>(5)? != 0, r.get(6)?)))?.collect())
            .unwrap_or_default();
        rows.into_iter()
            .map(|(id, kind, duration, reason, ok, dry, _)| {
                let shown = if kind == "ban" && duration.is_some() { "kicked" } else { crate::serverfeed::verb(&kind) };
                let lasting = duration.map(|d| format!(" for {}", vergil::time::describe_time(d as u64))).unwrap_or_default();
                let reason = vergil::action::plain_kick_reason(&reason);
                let mut line = format!("{shown}{lasting}{}", if reason.is_empty() { String::new() } else { format!(" ({})", clean(&reason)) });
                if self.settings.get("tickets.case_numbers").as_bool().unwrap_or(true) {
                    line.push_str(&format!(" · case {id}"));
                }
                if !ok {
                    line = format!("Didn't work: {line}");
                }
                (id, line, ok && !dry)
            })
            .collect()
    }

    /// Discuss: a thread under the card, for whoever presses it.
    fn discuss(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let places = ticket.places.clone().unwrap_or_default();
        if !places.thread.is_empty() {
            if ticket.problem.starts_with("contact:") {
                // A Contact thread is private: whoever presses Discuss is brought into it
                let member = i.who().id();
                let call = crate::rest::Call::new(crate::rest::Method::Put, format!("channels/{}/thread-members/{member}", places.thread), None);
                self.put(cx, crate::outbox::Queued::new(call, crate::outbox::Priority::Answer, format!("channel:{}", places.thread), "bringing staff into a Contact thread", crate::bot::Then::ThreadMember));
            }
            self.answer(cx, i, &format!("It's here: <#{}>", places.thread), None);
            return;
        }
        if places.message.is_empty() {
            self.answer(cx, i, "The card's still on its way: try again in a moment.", None);
            return;
        }
        // Where the thread would start: where tickets are worked on, for a card that's been filed
        let back = if ticket.state.live() { places.channel.clone() } else { self.channel_id(&places.open_in) };
        let lacks = self.facts.find_channel(&back).map(|c| self.facts.lacks(crate::facts::bits::CREATE_THREADS, Some(c))).unwrap_or_default();
        if !lacks.is_empty() {
            self.answer(cx, i, &format!("A thread can't be started there: the bot needs {} in <#{back}>.", lacks.join(" and ")), None);
            return;
        }
        let who = self.who(cx, i);
        let line = say(&self.settings, "ticket.discussing", &[("who", who.as_str())]);
        self.add_line(cx, number, &line, false);
        if !ticket.state.live() && self.brought_back(cx, number, true) {
            // Brought back from its log: the thread starts under the new card as it's posted
            self.done_answer(cx, i, "The card's coming back to be worked on, with a thread under it.");
            return;
        }
        self.start_thread(cx, number, &places.message);
        self.done_answer(cx, i, "A thread is on its way under the card.");
    }

    /// A probationary moderator's request: Confirm runs it now, as the confirmer's; Deny asks why.
    fn request_press(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, ticket: &store::Ticket, action: &str) {
        let rank = self.rank_of(cx, i);
        if rank < Rank::Moderator {
            self.answer(cx, i, "Requests are confirmed by moderators and up.", None);
            return;
        }
        let id: i64 = ticket.problem.trim_start_matches("request:").parse().unwrap_or(0);
        let slot: Option<i64> = cx.db.query_row("SELECT slot FROM requests WHERE id = ?1 AND status = 'waiting'", [id], |r| r.get(0)).ok().flatten();
        let Some(slot) = slot else {
            self.show(cx, number);
            self.answer(cx, i, "That request has been decided already.", None);
            return;
        };
        if action == "deny" {
            self.form(cx, i, &format!("huragok:f:{number}:deny"), &format!("Deny request {slot}"), vec![text_box("why", "Why", "They're told", false, true, "")]);
            return;
        }
        let member = self.as_member(cx, i, None);
        let cut = rank < Rank::Admin;
        self.ask_vergil(member, "confirm", &slot.to_string(), Asked::Request { interaction: Box::new(i.clone()), ticket: number, cut });
    }

    fn request_denied(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, ticket: &store::Ticket, why: &str) {
        let id: i64 = ticket.problem.trim_start_matches("request:").parse().unwrap_or(0);
        let slot: Option<i64> = cx.db.query_row("SELECT slot FROM requests WHERE id = ?1 AND status = 'waiting'", [id], |r| r.get(0)).ok().flatten();
        let Some(slot) = slot else {
            self.answer(cx, i, "That request has been decided already.", None);
            return;
        };
        let member = self.as_member(cx, i, None);
        let cut = self.rank_of(cx, i) < Rank::Admin;
        self.ask_vergil(member, "deny", format!("{slot} {why}").trim(), Asked::Request { interaction: Box::new(i.clone()), ticket: number, cut });
    }

    /// A name Vergil asked about: banned (`!banname`), or allowed.
    fn name_press(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, ticket: &store::Ticket, action: &str) {
        let rank = self.rank_of(cx, i);
        if let Some(why) = self.refused_before(cx, rank, "banname") {
            self.answer(cx, i, &why, None);
            return;
        }
        if !ticket.state.live() {
            self.answer(cx, i, "That's been decided already.", None);
            return;
        }
        // The name asked about: Vergil's card says it; else the player's, as known. Never an empty one (allowing ""
        // would allow nothing, and say it had)
        let name = [ticket.card.get("name"), ticket.card.get("subject_name")]
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .chain([ticket.player_name.clone()])
            .chain(vergil::Book::new(cx.db).player(&ticket.player).ok().flatten().map(|p| p.name))
            .find(|n| !n.trim().is_empty());
        let Some(name) = name else {
            self.answer(cx, i, "Which name that was isn't known any more: decide it in game with !banname, or leave it.", None);
            return;
        };
        let who = self.who(cx, i);
        if action == "banthename" {
            let member = self.as_member(cx, i, None);
            let cut = rank < Rank::Admin;
            self.ask_vergil(member, "banname", &format!("\"{name}\""), Asked::Answer { interaction: Box::new(i.clone()), private: true, cut });
            // Its card closes as the banned name is followed
            return;
        }
        // Allowing is done here, not through Vergil, so it never becomes a request: a probationary moderator, let
        // through above as a ban of theirs would be one, needs !banname's own rank (audit 2026-12-07, C17)
        if let Some(needed) = self.needed(cx, "banname").filter(|needed| rank < *needed) {
            self.answer(cx, i, &format!("That's for {} and up.", needed.plural()), None);
            return;
        }
        let folded = vergil::text::plain_name(&name);
        let _ = vergil::Book::new(cx.db).allow_name(&folded, &name, None, who.as_str(), cx.clock.wall);
        self.out.push(crate::bot::Effect::ReloadVergil);
        let line = say(&self.settings, "ticket.name_allowed", &[("who", who.as_str())]);
        self.add_line(cx, number, &line, true);
        self.finish(cx, number, State::Closed);
        self.acknowledge_press(cx, i);
    }

    // ---- notes and flags -------------------------------------------------------------------------------------

    /// A note on a player, written by the member; `days` until it's dropped (0: never), or the usual
    /// (`notes.expire_days`). Its number.
    pub(crate) fn add_note(&mut self, cx: &Cx<'_>, i: &Interaction, player: &str, text: &str, days: Option<f64>) -> Option<i64> {
        let who = i.who();
        let key = store::player_key(cx.db, player, "", cx.clock.wall)?;
        let days = days.unwrap_or_else(|| self.settings.number("notes.expire_days"));
        let expires = (days > 0.0).then(|| cx.clock.wall + (days * 86_400.0) as i64);
        cx.db
            .execute(
                "INSERT INTO notes (player, text, by_name, by_id, time, expires) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                db::rusqlite::params![key, crate::clean::cut(text.trim(), 1000), who.shown(), format!("discord:{}", who.id()), cx.clock.wall, expires],
            )
            .ok()?;
        let number = cx.db.last_insert_rowid();
        let shown = self.who(cx, i);
        let line = say(&self.settings, "audit.note.add", &[("who", shown.as_str()), ("player", self.tag(cx, player, "", false).as_str())]);
        self.audit(cx, "audit-notes", &line);
        self.of_player(cx, player, None);
        Some(number)
    }

    /// Why nobody was picked from what was typed: nobody has gone by it, or several have, each by their tag to tell
    /// them apart (never a guess between them).
    fn nobody_picked(&self, cx: &Cx<'_>, typed: &str) -> String {
        let folded = vergil::text::plain_name(typed.trim());
        let found: Vec<(String, String)> = cx
            .db
            .prepare("SELECT DISTINCT p.player_id, p.name FROM player_names n JOIN players p ON p.id = n.player WHERE n.folded = ?1 ORDER BY p.last_seen DESC LIMIT 50")
            .and_then(|mut s| s.query_map([folded], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        let text = clean_for(typed.trim(), false);
        if found.len() < 2 {
            return format!("Nobody here has gone by {text}. Pick from the list as you type.");
        }
        let shown: Vec<String> = found.iter().take(8).map(|(id, name)| self.tag(cx, id, name, false).0).collect();
        format!("{} players have gone by {text}: {}. Pick the one you mean from the list as you type, or give the start of their ID.", found.len(), shown.join(", "))
    }

    /// `/note add|list|remove` and `/flag list|set|clear`: staff's own words on a player. Writing and reading are for
    /// any staff; setting or taking off a flag, or taking a note away, takes a moderator.
    pub(crate) fn note_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let rank = self.rank_of(cx, i);
        let key = if i.name() == "flag" { "/flag" } else { "/note" };
        if let Some(why) = crate::ranks::own_refused(cx.db, rank, key) {
            self.answer(cx, i, &why, None);
            return;
        }
        // Taking away (a note removed, a flag set or cleared) takes a moderator at least, whatever the command's rank
        let sub = i.subcommand();
        let taking = crate::ranks::own_needs(cx.db, key).unwrap_or(Rank::Moderator).max(Rank::Moderator);
        if rank < taking && matches!(sub.as_str(), "remove" | "set" | "clear") {
            self.answer(cx, i, &format!("That takes {}.", taking.a()), None);
            return;
        }
        if i.name() == "note" && sub == "remove" {
            let number: i64 = i.option("number").trim().parse().unwrap_or(0);
            let gone: Option<(String, String)> =
                cx.db.query_row("SELECT p.player_id, p.name FROM notes n JOIN players p ON p.id = n.player WHERE n.id = ?1", [number], |r| Ok((r.get(0)?, r.get(1)?))).ok();
            let Some((player, name)) = gone else {
                self.answer(cx, i, &format!("There's no note {number}."), None);
                return;
            };
            let _ = cx.db.execute("DELETE FROM notes WHERE id = ?1", [number]);
            let shown = self.who(cx, i);
            let line = say(&self.settings, "audit.note.remove", &[("who", shown.as_str()), ("player", self.tag(cx, &player, &name, false).as_str())]);
            self.audit(cx, "audit-notes", &line);
            self.of_player(cx, &player, None);
            self.done_answer(cx, i, &format!("Note {number} is gone, from {}.", self.tag(cx, &player, &name, false)));
            return;
        }
        let typed = self.meant(&i.option("player"));
        let Some((player, _)) = self.find_one(cx, &typed) else {
            let why = self.nobody_picked(cx, &typed);
            self.answer(cx, i, &why, None);
            return;
        };
        let tag = self.tag(cx, &player, "", true);
        let key = vergil::Book::new(cx.db).player(&player).ok().flatten().map(|p| p.key);
        match (i.name().as_str(), sub.as_str()) {
            ("note" | "flag", "list") => {
                let flags: Vec<String> = cx
                    .db
                    .prepare("SELECT flag, why, by_name FROM flags WHERE player = ?1 ORDER BY time")
                    .and_then(|mut s| s.query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?)))?.collect::<Result<Vec<_>, _>>())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(flag, why, by)| {
                        let why = why.filter(|w| !w.is_empty()).map(|w| format!(": {}", clean(&w))).unwrap_or_default();
                        if i.name() == "flag" { format!("**{}**{why}", clean(&flag)) } else { format!("Flagged **{}** by {}{why}", clean(&flag), clean(&by)) }
                    })
                    .collect();
                if i.name() == "flag" {
                    let text = if flags.is_empty() { format!("{tag}: no flags.") } else { format!("{tag}: {}", flags.join("\n")) };
                    self.answer(cx, i, &crate::clean::cut(&text, 1900), None);
                    return;
                }
                // Newest first, and only those still kept: a note with a time runs out
                let notes: Vec<String> = cx
                    .db
                    .prepare("SELECT id, by_name, time, text FROM notes WHERE player = ?1 AND (expires IS NULL OR expires > ?2) ORDER BY time DESC, id DESC")
                    .and_then(|mut s| {
                        s.query_map(db::rusqlite::params![key, cx.clock.wall], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))?.collect::<Result<Vec<_>, _>>()
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(number, by, time, text)| format!("Note {number}, {}, <t:{time}:d>: {}", clean(&by), clean(&text)))
                    .collect();
                let lines: Vec<String> = flags.into_iter().chain(notes).collect();
                let text = if lines.is_empty() { format!("{tag}: nothing written about them.") } else { format!("{tag}\n{}", lines.join("\n")) };
                self.answer(cx, i, &crate::clean::cut(&text, 1900), None);
            }
            ("note", _) => {
                let days = i.option("days").trim().parse::<f64>().ok().filter(|d| *d >= 0.0);
                let Some(number) = self.add_note(cx, i, &player, &i.option("text"), days) else {
                    self.answer(cx, i, "That note couldn't be kept.", None);
                    return;
                };
                let kept = days.unwrap_or_else(|| self.settings.number("notes.expire_days"));
                let lasting = if kept > 0.0 { format!(", for {}", vergil::time::describe_time((kept * 86_400.0) as u64)) } else { String::new() };
                self.done_answer(cx, i, &format!("Noted on {tag}: note {number}{lasting}."));
            }
            (_, sub) => {
                let flag = i.option("flag").trim().to_lowercase();
                let clear = sub == "clear";
                let listed: Vec<String> = self.settings.table("notes.flags").keys().map(|k| k.to_lowercase()).collect();
                if !clear && !listed.contains(&flag) {
                    self.answer(cx, i, &format!("There's no flag called {}: it's one of {}.", clean_for(&flag, false), listed.join(", ")), None);
                    return;
                }
                let who = i.who();
                let Some(key) = store::player_key(cx.db, &player, "", cx.clock.wall) else { return };
                if clear {
                    let taken = cx.db.execute("DELETE FROM flags WHERE player = ?1 AND flag = ?2", db::rusqlite::params![key, flag]).unwrap_or(0);
                    if taken == 0 {
                        self.answer(cx, i, &format!("{tag} isn't flagged {}.", clean_for(&flag, false)), None);
                        return;
                    }
                } else {
                    let _ = cx.db.execute(
                        "INSERT INTO flags (player, flag, why, by_name, by_id, time) VALUES (?1, ?2, NULLIF(?3, ''), ?4, ?5, ?6)
                         ON CONFLICT (player, flag) DO UPDATE SET why = excluded.why, by_name = excluded.by_name, by_id = excluded.by_id, time = excluded.time",
                        db::rusqlite::params![key, flag, i.option("why"), who.shown(), format!("discord:{}", who.id()), cx.clock.wall],
                    );
                }
                let shown = self.who(cx, i);
                let line = say(&self.settings, if clear { "audit.flag.clear" } else { "audit.flag.set" }, &[("who", shown.as_str()), ("player", self.tag(cx, &player, "", false).as_str()), ("flag", &format!("**{}**", clean(&flag)))]);
                self.audit(cx, "audit-notes", &line);
                self.of_player(cx, &player, None);
                self.done_answer(cx, i, &format!("{} {tag}.", if clear { "Unflagged" } else { "Flagged" }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_read_however_its_written() {
        assert_eq!(how_long("7 days").as_deref(), Some("7d"));
        assert_eq!(how_long(" 30m ").as_deref(), Some("30m"));
        assert_eq!(how_long("forever").as_deref(), Some("perm"));
        assert_eq!(how_long("").as_deref(), Some(""));
        assert_eq!(how_long("soon"), None);
        assert_eq!(how_long("0h"), None, "a time of 0 is never one");
    }
}
