//! Tickets: one incident, one card (decided 30 October 2026; the Python version's `tickets.py`). The card
//! with the buttons is the one to keep coming back to: what's done on it updates it, and it becomes the record. It
//! never spawns another.
//!
//! ```text
//!   open     nobody has touched it: in staff, reports, appeals or alerts, in its own colour
//!   active   someone acted on it, and nobody has said that's enough: where it opened, in the active colour
//!   stale    Vergil's or the Superintendent's, untouched too long: in huragok-logs, in the stale colour
//!   closed   someone acknowledged it (or its problem is over): in its log, in the closed colour
//!   filed    a person's own action, decided already: in logs from the start, in its own colour
//! ```
//!
//! A card moves by posting it anew and deleting the old one (nothing can move a message); the old one's kept in
//! `replacing` until the new one's up, so a lost move can't leave two cards with live buttons. A card in a log channel
//! keeps its buttons: acting on it sends it back, needing acknowledging again. Its buttons follow how the player stands
//! now (the ledger's word), so nothing locks. Numbers are never used twice (AUTOINCREMENT, even after starting over).
//! Discord may refuse an edit to a card over an hour old for a while (30046): what was done still stands, the card
//! catches up later, and a second card is never posted. A card that won't post is tried again, further apart each
//! time, up to every 6 hours.

use std::time::Duration;

use serde_json::{Value, json};

use crate::bot::{Bot, Cx, Then};
use crate::card::{Card, Owner, Reach, embed};
use crate::clean::{Shown, clean};
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::settings::Shape;
use crate::store::{self, Places, State, Ticket};
use crate::texts::say;

/// A card nobody has seen after this long is posted again.
pub const NEVER_POSTED: i64 = 600;
/// Cards moved in one sweep.
pub const SWEEP_MOVES: usize = 10;
/// A card that won't post is tried again this often at most, once it's been failing a while.
pub const REPOST_AT_MOST: u64 = 6 * 3600;
/// A press's act is the card's for this long.
pub const EXPECT: Duration = Duration::from_secs(30);
/// A strike's card opens this long after the strike at most.
pub const CARD_OPENS_AFTER: i64 = 10;
/// A staff strike this soon after a person's act on the same player goes on that act's card (one incident).
pub const SAME_INCIDENT: i64 = 1800;
/// Discord: 6,000 characters across a card.
const CARD_ROOM: usize = 5500;
/// Kinds that are a question, so they can't be just a post whatever channel they're sent to.
const QUESTIONS: [&str; 7] = ["reports-", "appeals-", "requests-", "contact-", "tickets-", "calls-", "vergil-name-asked"];
/// Buttons per row.
const PER_ROW: usize = 5;

/// A button's style: 1 blurple, 2 grey, 3 green, 4 red.
fn style(name: &str) -> u8 {
    match name {
        "unmute" | "letback" | "unban" | "acknowledge" | "close" | "confirm" | "pardonstrike" | "allowname" | "lift" => 3,
        "kick" | "ban" | "deny" | "banthename" => 4,
        "dismiss" | "whois" | "said" | "note" | "thread" | "server" => 2,
        _ => 1,
    }
}

/// How a player stands now, by Huragok's own lists: what a card's buttons say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// Muted, or muted as they're next on.
    pub muted: bool,
    /// Kept off by a kick (the server's plain one, or one with a time).
    pub kicked: bool,
    /// Banned for good.
    pub banned: bool,
    /// On a server now.
    pub on: bool,
}

/// What happens to a card when it's finished.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Closing {
    Move(String),
    Stay,
    Thread,
}

impl Bot {
    /// A `[channels]` name or a channel, as a channel's ID: "" when it isn't set or can't be found.
    pub(crate) fn channel_id(&self, reference: &str) -> String {
        let reference = self.settings.channel_ref(reference);
        if reference.is_empty() {
            return String::new();
        }
        match self.facts.find_channel(&reference) {
            Some(channel) => channel.id.clone(),
            None if reference.bytes().all(|b| b.is_ascii_digit()) => reference,
            None => String::new(),
        }
    }

    /// A channel anyone can read, with nothing saying that's wanted: private things never go there. Only what's known
    /// counts: before Discord's read, it isn't.
    pub(crate) fn reads_by_everyone(&self, reference: &str, allowed: bool) -> bool {
        if allowed || self.settings.on("feeds.public") {
            return false;
        }
        let reference = self.settings.channel_ref(reference);
        self.facts.find_channel(&reference).is_some_and(|c| self.facts.everyone_reads(c))
    }

    /// How a player stands now.
    pub(crate) fn standing(&self, cx: &Cx<'_>, player: &str) -> Standing {
        let book = vergil::Book::new(cx.db);
        let now = cx.clock.wall;
        let held = book.standing_on(&["ban", "kick"], player, now).unwrap_or_default();
        let banned = held.iter().any(|s| s.kind == "ban" && s.expires.is_none());
        let kicked = held.iter().any(|s| s.kind == "kick" || (s.kind == "ban" && s.expires.is_some()));
        let muted = book.player(player).ok().flatten().is_some_and(|p| !book.mutes_of(p.key, now).unwrap_or_default().is_empty());
        Standing { muted, kicked, banned, on: !self.on_now(player).is_empty() }
    }

    /// What's on their record before this case (or before `until`): "2 strikes, 1 kick". A strike counts once, as a
    /// strike: what it did isn't counted again; a ticket's own action isn't on the record it shows (the scope audit of
    /// 20 November 2026, A6). An event rule's kick or mute is counted apart, as a rule's ("1 rule kick"), never as
    /// staff's.
    pub(crate) fn record_of(&self, cx: &Cx<'_>, player: &str, case: i64, until: Option<i64>) -> String {
        let Some(key) = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key) else { return String::new() };
        let before = if case > 0 { case } else { i64::MAX };
        let cutoff = until.unwrap_or(i64::MAX);
        let mut counts: Vec<(String, i64)> = Vec::new();
        let rows: Vec<(String, Option<i64>, String)> = cx
            .db
            .prepare(
                "SELECT kind, duration, source FROM actions WHERE player = ?1 AND dry_run = 0 AND ok = 1 AND id < ?2 AND time < ?3
                 AND kind IN ('mute', 'ban', 'kick', 'warn') AND source != 'vergil'",
            )
            .and_then(|mut s| s.query_map(db::rusqlite::params![key, before, cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default();
        for (kind, duration, source) in rows {
            let shown = if kind == "ban" && duration.is_some() { "kick".to_owned() } else { kind };
            let shown = if source == vergil::action::RULE_SOURCE { format!("rule {shown}") } else { shown };
            match counts.iter_mut().find(|(k, _)| *k == shown) {
                Some((_, n)) => *n += 1,
                None => counts.push((shown, 1)),
            }
        }
        let struck: i64 = cx
            .db
            .query_row("SELECT COUNT(*) FROM strikes WHERE player = ?1 AND dry_run = 0 AND pardoned IS NULL AND time < ?2", db::rusqlite::params![key, cutoff], |r| r.get(0))
            .unwrap_or(0);
        if struck > 0 {
            counts.push(("strike".to_owned(), struck));
        }
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        counts.iter().map(|(kind, n)| format!("{n} {kind}{}", if *n == 1 { "" } else { "s" })).collect::<Vec<_>>().join(", ")
    }

    // ---- opening -----------------------------------------------------------------------------------------------

    /// A new incident gets a new card; an ongoing one is added to. Its number, or `None` if it has nowhere to go.
    pub(crate) fn open(&mut self, cx: &Cx<'_>, card: Card, channel_name: &str, public: bool) -> Option<i64> {
        if let Ok(Some(ongoing)) = store::ongoing(cx.db, &card.problem) {
            self.add_line(cx, ongoing, &card.line, false);
            if card.kind == "alerts-faulted" {
                self.got_worse(cx, ongoing, &card);
            }
            if !card.rule.is_empty()
                && let Ok(Some(t)) = store::ticket(cx.db, ongoing)
                && t.card.get("rule").and_then(Value::as_str) != Some(card.rule.as_str())
            {
                // Strikes on more than one rule: its Clear strikes clears the lot
                let mut kept = t.card.clone();
                kept["rule"] = json!("");
                let _ = store::set_card(cx.db, ongoing, &kept);
            }
            self.show(cx, ongoing);
            return Some(ongoing);
        }
        if self.reads_by_everyone(channel_name, public) {
            self.say_once(&format!("public:{channel_name}"), crate::bot::Level::Warning, format!(
                "Discord: {} can be read by everyone, so staff cards aren't posted there: make it private, or say it's meant (feeds.public)",
                channel_name
            ));
            return None;
        }
        let line = self.settings.kind(&card.kind);
        let shape = line.shape.unwrap_or_else(|| crate::settings::shape_of(channel_name));
        let channel = self.channel_id(channel_name);
        if channel.is_empty() {
            return None;
        }
        let question = QUESTIONS.iter().any(|q| card.kind.starts_with(q));
        let (state, open_in) = if shape == Shape::Ticket || question { (State::Open, channel_name.to_owned()) } else { (State::Filed, "staff".to_owned()) };
        let log_in = if shape == Shape::Log { channel_name.to_owned() } else if card.owner == Owner::People { "logs".to_owned() } else { "huragok-logs".to_owned() };
        let places = Places { open_in, log_in, place: channel_name.to_owned(), channel: channel.clone(), ..Places::default() };
        let player = store::player_key(cx.db, &card.subject, &card.subject_name, cx.clock.wall);
        let server = card.server.as_ref().map(|(id, _)| *id);
        let part = card.part.persona().tag;
        let number = match store::open_ticket(cx.db, cx.clock.wall, &card.kind, card.owner.word(), state, player, &card.subject_name, server, &card.problem, &card.kept(), part, &places) {
            Ok(number) => number,
            Err(error) => {
                self.say_once("tickets-db", crate::bot::Level::Error, format!("Discord: couldn't keep a ticket in the database ({error})"));
                return None;
            }
        };
        if self.blocked.contains_key(&format!("channel:{channel}")) {
            return Some(number); // kept, for the sweep to post once it can
        }
        let wants_thread = state == State::Open && self.closing(cx, number) == Closing::Thread && !card.problem.starts_with("contact:");
        let pings = line.ping.clone();
        self.post_card(cx, number, if card.urgent { Priority::Alert } else { Priority::Moderation }, wants_thread, &pings, line.silent);
        Some(number)
    }

    /// Worse than its card says (a server FAULTED): the top of the card says what it is now, and its own ping goes.
    fn got_worse(&mut self, cx: &Cx<'_>, number: i64, card: &Card) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let mut kept = ticket.card.clone();
        kept["line"] = json!(card.line);
        kept["heading"] = json!(card.heading);
        let _ = store::set_card(cx.db, number, &kept);
        let _ = cx.db.execute("UPDATE tickets SET kind = ?2 WHERE id = ?1", db::rusqlite::params![number, card.kind]);
        let line = self.settings.kind(&card.kind);
        let Some(places) = ticket.places.filter(|p| !p.message.is_empty()) else { return };
        let mention = self.mentions(&line.ping);
        if mention.is_empty() {
            return;
        }
        let link = self.link(&places);
        let text = format!("{mention}{} {}: {link}", card.line, say(&self.settings, "ticket.number", &[("number", &number.to_string())]));
        let body = json!({"content": clean_cut(&text, 1900), "allowed_mentions": self.allowed(&line.ping)});
        let call = Call::new(Method::Post, format!("channels/{}/messages", places.channel), Some(body));
        self.put(cx, Queued::new(call, Priority::Alert, format!("channel:{}", places.channel), "a server that's got worse", Then::Nothing).tagged(format!("channel:{}", places.channel)));
    }

    /// `<@&role>` for each role a line pings (found by name or ID; one that isn't there is left out, and everyone is
    /// never pinged).
    pub(crate) fn mentions(&self, pings: &[String]) -> String {
        pings.iter().filter_map(|p| self.pinged_role(p).map(|r| format!("<@&{}> ", r.id))).collect()
    }

    /// Who a post may ping: only the roles it names, never @everyone or a name someone typed.
    pub(crate) fn allowed(&self, pings: &[String]) -> Value {
        let roles: Vec<String> = pings.iter().filter_map(|p| self.pinged_role(p).map(|r| r.id.clone())).collect();
        json!({"parse": [], "roles": roles})
    }

    /// Whether a ping is everyone's (`@everyone`, `@here`, or the @everyone role picked by its ID, the Discord's own):
    /// never pinged, as the bot pings roles alone; `/huragok check` and the setup panel say so (decided 22
    /// December 2026).
    pub(crate) fn pings_everyone(&self, ping: &str) -> bool {
        let ping = ping.trim();
        ping.eq_ignore_ascii_case("@everyone") || ping.eq_ignore_ascii_case("@here") || (!ping.is_empty() && ping == self.settings.guild())
    }

    /// The role a ping names, if it's there and isn't everyone.
    pub(crate) fn pinged_role(&self, ping: &str) -> Option<&crate::model::Role> {
        if self.pings_everyone(ping) { None } else { self.facts.find_role(ping) }
    }

    /// What's said wherever a message's pings are shown, when one of them is everyone: it pings nobody.
    pub(crate) const NEVER_EVERYONE: &'static str =
        "@everyone and @here are never pinged: the bot pings roles alone, so they ping nobody. Pick a role instead";

    /// A card's link.
    pub(crate) fn link(&self, places: &Places) -> String {
        format!("https://discord.com/channels/{}/{}/{}", self.settings.guild(), places.channel, places.message)
    }

    fn post_card(&mut self, cx: &Cx<'_>, number: i64, priority: Priority, thread: bool, pings: &[String], silent: bool) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(places) = ticket.places.clone() else { return };
        let mention = self.mentions(pings);
        let mut body = json!({
            "embeds": [self.ticket_embed(cx, &ticket)],
            "components": self.components(cx, &ticket),
            "allowed_mentions": self.allowed(pings),
        });
        if !mention.is_empty() {
            body["content"] = json!(mention.trim_end());
        }
        if silent && mention.is_empty() {
            body["flags"] = json!(crate::model::SILENT);
        }
        let channel = places.channel.clone();
        let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
        let job = Queued::new(call, priority, format!("channel:{channel}"), format!("ticket {number}"), Then::Posted { ticket: number, channel: channel.clone(), thread })
            .keyed(format!("post:{number}:{channel}"))
            .tagged(format!("channel:{channel}"));
        self.put(cx, job);
    }

    /// A card's post went: its message kept; a copy that moved meanwhile taken down (one card, not two with live
    /// buttons); the card it replaced taken down.
    pub(crate) fn ticket_posted(&mut self, cx: &Cx<'_>, number: i64, channel: &str, data: &Value, thread: bool) {
        let new = data.get("id").map(crate::model::id_of).unwrap_or_default();
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(mut places) = ticket.places.clone() else { return };
        if !new.is_empty() && (places.channel != channel || (!places.message.is_empty() && places.message != new)) {
            self.delete(cx, channel, &new, "a ticket's copy");
            return;
        }
        if new.is_empty() {
            return;
        }
        let replaced = std::mem::take(&mut places.replacing);
        places.message = new.clone();
        let _ = store::set_places(cx.db, number, &places);
        self.reposts.remove(&number);
        if let Some((old_channel, old_message)) = replaced.split_once(':')
            && !old_message.is_empty()
        {
            self.delete(cx, old_channel, old_message, "a ticket's old card");
        }
        if self.dirty.remove(&number) {
            self.show(cx, number);
        }
        if thread {
            self.start_thread(cx, number, &new);
        }
    }

    pub(crate) fn delete(&mut self, cx: &Cx<'_>, channel: &str, message: &str, what: &str) {
        let call = Call::new(Method::Delete, format!("channels/{channel}/messages/{message}"), None);
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), what, Then::Deleted { channel: channel.to_owned(), message: message.to_owned() }));
    }

    /// A thread under a card: its name is its number and who it's about.
    pub(crate) fn start_thread(&mut self, cx: &Cx<'_>, number: i64, message: &str) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(places) = ticket.places.clone() else { return };
        let who = if ticket.player.is_empty() { ticket.kind.clone() } else { self.label(cx, &ticket.player, &ticket.player_name) };
        let name = crate::clean::cut(&format!("{}: {who}", say(&self.settings, "ticket.number", &[("number", &number.to_string())])), 100);
        let call = Call::new(Method::Post, format!("channels/{}/messages/{message}/threads", places.channel), Some(json!({"name": name, "auto_archive_duration": 10080})));
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{}", places.channel), format!("ticket {number}'s thread"), Then::Thread { ticket: number, message: message.to_owned() }));
    }

    pub(crate) fn thread_made(&mut self, cx: &Cx<'_>, number: i64, message: &str) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(mut places) = ticket.places else { return };
        places.thread = message.to_owned();
        let _ = store::set_places(cx.db, number, &places);
        self.show(cx, number);
    }

    fn close_thread(&mut self, cx: &Cx<'_>, ticket: &Ticket, closed: bool) {
        let Some(places) = &ticket.places else { return };
        if places.thread.is_empty() {
            return;
        }
        let call = Call::new(Method::Patch, format!("channels/{}", places.thread), Some(json!({"archived": closed, "locked": closed}))).because("Huragok's ticket");
        let then = Then::TicketThread { thread: places.thread.clone() };
        self.put(cx, Queued::new(call, Priority::Status, format!("channel:{}", places.channel), "a ticket's thread", then));
    }

    /// A thread deleted (`THREAD_DELETE`, or a 404 for it): a ticket's discussion that was it has none now, so its card
    /// stops pointing at it and Discuss starts another (audit 2026-12-07, C12). A Contact thread is the conversation
    /// itself: its ticket is closed, as the sweep closes one it finds gone ([`Bot::contact_thread_gone`]).
    pub(crate) fn thread_gone(&mut self, cx: &Cx<'_>, thread: &str) {
        if thread.is_empty() {
            return;
        }
        let tickets = store::tickets_where(cx.db, "json_extract(t.places, '$.thread') = ?1 AND COALESCE(t.problem, '') NOT LIKE 'contact:%'", &[&thread]).unwrap_or_default();
        for ticket in tickets {
            let Some(mut places) = ticket.places else { continue };
            places.thread.clear();
            let _ = store::set_places(cx.db, ticket.id, &places);
            self.show(cx, ticket.id);
        }
        let contacts = store::tickets_where(cx.db, "json_extract(t.places, '$.thread') = ?1 AND t.state IN ('open', 'active') AND t.problem LIKE 'contact:%'", &[&thread]).unwrap_or_default();
        for ticket in contacts {
            self.contact_thread_gone(cx, ticket.id);
        }
    }

    /// A Contact ticket whose thread was deleted (seen go, or a 404 for it), closed: there's nothing to wait for, and
    /// left open it told its member "You have one open already" with a link to nothing, and kept them from opening
    /// another until the sweep found it gone, up to 7 days later (the Discord fixer's N4, December 2026).
    pub(crate) fn contact_thread_gone(&mut self, cx: &Cx<'_>, ticket: i64) {
        // Forgotten first, so closing it doesn't ask Discord to lock a thread that isn't there
        if let Ok(Some(open)) = store::ticket(cx.db, ticket)
            && let Some(mut places) = open.places
        {
            places.thread.clear();
            let _ = store::set_places(cx.db, ticket, &places);
        }
        let line = crate::texts::say(&self.settings, "contact.closed", &[("who", "Huragok, as its thread was deleted,")]);
        self.add_line(cx, ticket, &line, true);
        self.finish(cx, ticket, store::State::Closed);
    }

    // ---- what's happened --------------------------------------------------------------------------------------

    /// One line of what's happened; `touch`: someone did it, so it's fresh.
    pub(crate) fn add_line(&mut self, cx: &Cx<'_>, number: i64, text: &str, touch: bool) {
        let _ = store::add_line(cx.db, number, cx.clock.wall, text);
        if touch {
            let _ = store::touch(cx.db, number, cx.clock.wall);
        }
    }

    /// What this person does to this player in the next moment is this ticket's: it makes no card of its own. One
    /// press, one act.
    pub(crate) fn expect(&mut self, cx: &Cx<'_>, player: &str, member: &str, number: i64) {
        let key = (player.to_lowercase(), member.to_owned());
        let waiting = self.expecting.get(&key).filter(|(_, until, _)| cx.clock.mono <= *until).map_or(0, |(_, _, n)| *n);
        self.expecting.insert(key, (number, cx.clock.mono + EXPECT, waiting + 1));
    }

    /// The ticket a moderation action belongs to, if it's what was pressed.
    pub(crate) fn take_expected(&mut self, cx: &Cx<'_>, player: &str, member: &str) -> Option<i64> {
        let key = (player.to_lowercase(), member.to_owned());
        let (number, until, waiting) = self.expecting.get(&key).copied()?;
        if waiting > 1 {
            self.expecting.insert(key, (number, until, waiting - 1));
        } else {
            self.expecting.remove(&key);
        }
        (cx.clock.mono <= until).then_some(number)
    }

    /// Someone acted on it: it needs acknowledging, again if it had been; back where tickets are worked on. True if it
    /// moved.
    pub(crate) fn touched(&mut self, cx: &Cx<'_>, number: i64) -> bool {
        self.brought_back(cx, number, false)
    }

    /// Touched, and if it moves back, `thread`: its new card gets a thread as it's posted (Discuss on a filed card
    /// starts where tickets are worked on, never on the copy in a log). True if it moved.
    pub(crate) fn brought_back(&mut self, cx: &Cx<'_>, number: i64, thread: bool) -> bool {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return false };
        let _ = store::touch(cx.db, number, cx.clock.wall);
        if ticket.state.live() {
            let _ = store::set_state(cx.db, number, State::Active);
            return false;
        }
        self.close_thread(cx, &ticket, false);
        let places = ticket.places.clone().unwrap_or_default();
        let back = if ticket.state == State::Filed || matches!(self.closing(cx, number), Closing::Move(_)) { places.open_in.clone() } else { places.place.clone() };
        self.move_to(cx, number, &back, State::Active, thread)
    }

    /// Someone says enough's been done. True if it moved.
    pub(crate) fn close(&mut self, cx: &Cx<'_>, number: i64, who: &str, key: &str) -> bool {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return false };
        if !ticket.state.live() {
            return false; // pressed twice, or from an old copy
        }
        let key = if !key.is_empty() { key } else if ticket.owner == "huragok" { "ticket.acknowledged" } else { "ticket.closed" };
        let line = say(&self.settings, key, &[("who", who)]);
        self.add_line(cx, number, &line, true);
        if ticket.problem.starts_with("contact:") {
            self.contact_closing(cx, &ticket, who);
        }
        self.finish(cx, number, State::Closed)
    }

    /// Closed or gone stale: to its log channel, or where it is, as the settings say. True if it moved.
    pub(crate) fn finish(&mut self, cx: &Cx<'_>, number: i64, state: State) -> bool {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return false };
        if ticket.kind.starts_with("alerts-") {
            let _ = store::set_problem(cx.db, number, ""); // the incident's over: whatever comes next is a new one
        }
        match self.closing(cx, number) {
            Closing::Move(place) => {
                self.close_thread(cx, &ticket, true);
                self.move_to(cx, number, &place, state, false)
            }
            how => {
                let _ = store::set_state(cx.db, number, state);
                if how == Closing::Thread {
                    self.close_thread(cx, &ticket, true);
                }
                self.show(cx, number);
                false
            }
        }
    }

    /// The channel a card will end up in once it's finished (where what belongs with it is kept, so it isn't left
    /// behind when the card goes): its log when finished cards move, else where it is.
    pub(crate) fn keeps_in(&self, cx: &Cx<'_>, number: i64) -> String {
        let here = store::ticket(cx.db, number).ok().flatten().and_then(|t| t.places).map(|p| p.channel).unwrap_or_default();
        match self.closing(cx, number) {
            Closing::Move(place) => Some(self.channel_id(&place)).filter(|c| !c.is_empty()).unwrap_or(here),
            Closing::Stay | Closing::Thread => here,
        }
    }

    /// What happens to this card when it's finished: its own line's `closes_to` over `[tickets] when_closed`.
    fn closing(&self, cx: &Cx<'_>, number: i64) -> Closing {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return Closing::Stay };
        let own = self.settings.kind(&ticket.kind).closes_to.unwrap_or_default();
        match own.trim() {
            "stay" => return Closing::Stay,
            "thread" => return Closing::Thread,
            "" => {}
            place => return Closing::Move(place.to_owned()),
        }
        match self.settings.text("tickets.when_closed").as_str() {
            "stay" => Closing::Stay,
            "thread" => Closing::Thread,
            _ => Closing::Move(ticket.places.map(|p| p.log_in).unwrap_or_else(|| "logs".to_owned())),
        }
    }

    /// To another channel, in another state: a new card, and the old one deleted once that's up. In place if there's
    /// nowhere to go, or it's the same channel. True if it moved.
    fn move_to(&mut self, cx: &Cx<'_>, number: i64, place: &str, state: State, thread: bool) -> bool {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return false };
        let mut places = ticket.places.clone().unwrap_or_default();
        let mut channel = self.channel_id(place);
        if place == places.log_in && self.reads_by_everyone(place, false) {
            channel = String::new(); // its usual log, and anyone can read that: it stays where it is
        }
        if channel.is_empty() || channel == places.channel {
            if !channel.is_empty() {
                places.place = place.to_owned();
            }
            let _ = store::set_places(cx.db, number, &places);
            let _ = store::set_state(cx.db, number, state);
            self.show(cx, number);
            return false;
        }
        let old = if places.message.is_empty() { places.replacing.clone() } else { format!("{}:{}", places.channel, places.message) };
        places.place = place.to_owned();
        places.channel = channel;
        places.message = String::new();
        places.replacing = old;
        let _ = store::set_places(cx.db, number, &places);
        let _ = store::set_state(cx.db, number, state);
        self.post_card(cx, number, Priority::Moderation, thread, &[], true);
        true
    }

    /// The card as it stands now, edited in place (one edit of a card waits at a time: the newest).
    pub(crate) fn show(&mut self, cx: &Cx<'_>, number: i64) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(places) = ticket.places.clone() else { return };
        if places.message.is_empty() {
            self.dirty.insert(number); // still on its way
            return;
        }
        let body = json!({"embeds": [self.ticket_embed(cx, &ticket)], "components": self.components(cx, &ticket), "allowed_mentions": {"parse": []}});
        let call = Call::new(Method::Patch, format!("channels/{}/messages/{}", places.channel, places.message), Some(body));
        let job = Queued::new(call, Priority::Moderation, format!("channel:{}", places.channel), format!("ticket {number}"), Then::Edited { ticket: number })
            .keyed(format!("ticket:{number}"))
            .tagged(format!("channel:{}", places.channel));
        self.put(cx, job);
    }

    /// Posted again where it's meant to be (its channel may have been deleted and made again).
    pub(crate) fn post_again(&mut self, cx: &Cx<'_>, number: i64) {
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(mut places) = ticket.places else { return };
        let channel = self.channel_id(&places.place);
        if !places.message.is_empty() {
            places.replacing = format!("{}:{}", places.channel, places.message);
        }
        if !channel.is_empty() {
            places.channel = channel;
        }
        places.message = String::new();
        let _ = store::set_places(cx.db, number, &places);
        self.post_card(cx, number, Priority::Moderation, false, &[], true);
    }

    /// A card that wouldn't post: tried again later, further apart each time.
    pub(crate) fn repost_later(&mut self, cx: &Cx<'_>, number: i64) {
        let (tries, _) = self.reposts.get(&number).copied().unwrap_or((0, cx.clock.mono));
        let wait = (NEVER_POSTED as u64).saturating_mul(1 << tries.min(10)).min(REPOST_AT_MOST);
        self.reposts.insert(number, (tries + 1, cx.clock.mono + Duration::from_secs(wait)));
    }

    /// Once a minute: cards Discord wouldn't edit tried again, cards nobody has seen posted again, and Vergil's and
    /// the Superintendent's that nobody's touched filed as stale.
    pub(crate) fn sweep(&mut self, cx: &Cx<'_>) {
        for number in std::mem::take(&mut self.dirty) {
            self.show(cx, number);
        }
        let unposted = store::tickets_where(cx.db, "t.places IS NOT NULL AND json_extract(t.places, '$.message') = '' AND t.touched <= ?1", &[&(cx.clock.wall - NEVER_POSTED)]).unwrap_or_default();
        let mut posted = 0;
        for ticket in unposted {
            if self.reposts.get(&ticket.id).is_some_and(|(_, due)| cx.clock.mono < *due) {
                continue;
            }
            let channel = ticket.places.as_ref().map(|p| self.channel_id(&p.place)).unwrap_or_default();
            if channel.is_empty() || self.blocked.contains_key(&format!("channel:{channel}")) || self.outbox.has_key(&format!("post:{}:{channel}", ticket.id)) {
                continue;
            }
            self.repost_later(cx, ticket.id);
            self.post_again(cx, ticket.id);
            posted += 1;
            if posted >= SWEEP_MOVES {
                break;
            }
        }
        let days = self.settings.number("tickets.stale_after_days");
        if days <= 0.0 {
            return; // never means never, whatever a line says
        }
        let mut moved = 0;
        for ticket in store::tickets_where(cx.db, "t.state IN ('open', 'active') AND t.places IS NOT NULL", &[]).unwrap_or_default() {
            let own = self.settings.kind(&ticket.kind).stale_after;
            let mut seconds = own.unwrap_or(if ticket.owner == "huragok" { (days * 86_400.0) as i64 } else { 0 });
            if ticket.kind.starts_with("reports-") && ticket.state == State::Active && self.acted_on_report(cx, ticket.id) {
                let after = (self.settings.number("reports.acted_after_hours") * 3600.0) as i64;
                if after > 0 {
                    seconds = after;
                }
            }
            if seconds <= 0 || cx.clock.wall - ticket.touched < seconds || self.still_down(&ticket) {
                continue;
            }
            let line = say(&self.settings, "ticket.stale", &[("how_long", &vergil::time::describe_time(seconds as u64))]);
            self.add_line(cx, ticket.id, &line, false);
            self.finish(cx, ticket.id, State::Stale);
            moved += 1;
            if moved >= SWEEP_MOVES {
                break;
            }
        }
    }

    /// It's about a server that's still down: there's nothing to file yet.
    fn still_down(&self, ticket: &Ticket) -> bool {
        let down_kinds = ["alerts-crashed", "alerts-faulted", "alerts-hung", "alerts-start-failed"];
        down_kinds.contains(&ticket.kind.as_str()) && ticket.server.and_then(|s| self.servers.get(&s)).is_some_and(|s| !s.up && !s.stopped_on_purpose)
    }

    pub(crate) fn acted_on_report(&self, cx: &Cx<'_>, number: i64) -> bool {
        cx.db.query_row("SELECT 1 FROM reports WHERE ticket = ?1 AND upheld = 1 LIMIT 1", [number], |_| Ok(())).is_ok()
    }

    // ---- the card -----------------------------------------------------------------------------------------------

    /// A ticket's embed: its own line and what's happened, who they are now, their record, staff's notes.
    pub(crate) fn ticket_embed(&self, cx: &Cx<'_>, ticket: &Ticket) -> Value {
        let kept = &ticket.card;
        let text = |key: &str| kept.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let mut fields: Vec<(String, String)> = kept
            .get("fields")
            .and_then(Value::as_array)
            .map(|f| f.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_owned(), p.get(1)?.as_str()?.to_owned()))).collect())
            .unwrap_or_default();
        if !ticket.player.is_empty() {
            if ticket.state.live() {
                let now = self.now_words(cx, &ticket.player);
                if !now.is_empty() {
                    fields.push((say(&self.settings, "ticket.now", &[]), now));
                }
            }
            if self.settings.get("tickets.record").as_bool().unwrap_or(true) {
                let case = kept.get("case").and_then(Value::as_i64).unwrap_or(0);
                let until = (case == 0).then_some(ticket.opened - CARD_OPENS_AFTER - 1);
                let record = self.record_of(cx, &ticket.player, case, until);
                let record = if record.is_empty() { say(&self.settings, "record.none", &[]) } else { record };
                fields.push((say(&self.settings, "moderation.record", &[]), record));
            }
            if self.settings.on("notes.enabled") {
                let noted = self.noted(cx, &ticket.player, self.settings.number("notes.note_lines") as usize);
                if !noted.is_empty() {
                    fields.push((say(&self.settings, "moderation.notes", &[]), noted));
                }
            }
        }
        let number = say(&self.settings, "ticket.number", &[("number", &ticket.id.to_string())]);
        let footer = [number, text("footer")].iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
        let taken: usize = fields.iter().map(|(n, v)| n.len() + v.len().min(crate::card::MOST_FIELD)).sum::<usize>() + footer.len() + text("heading").len() + text("line").len();
        let story = self.story(cx, ticket, &text("line"), CARD_ROOM.saturating_sub(taken));
        let part = ticket.part.as_deref().and_then(lore::Part::from_tag).unwrap_or(lore::Part::Vergil);
        let mut card = Card::new(&ticket.kind, story, text("heading"), part);
        card.fields = fields;
        card.footer = footer;
        card.reach = Reach::parse(&text("reach"));
        if let Some(server) = ticket.server {
            card.server = Some((server, self.server_name(cx, server)));
        }
        if let Some(face) = lore::FACES.iter().find(|f| f.glyph() == text("face")) {
            card.face = *face;
        }
        embed(&self.settings, &card, self.ticket_colour(ticket))
    }

    fn ticket_colour(&self, ticket: &Ticket) -> u32 {
        let named = self.settings.get(&format!("tickets.colours.{}", ticket.state.word())).as_str().map(str::to_owned);
        let own = ticket.card.get("colour").and_then(Value::as_str).map(str::to_owned);
        let line = self.settings.kind(&ticket.kind).colour;
        let name = match ticket.state {
            State::Open | State::Filed => own.or(line),
            _ => named.or(own).or(line),
        };
        self.settings.colour(&name.unwrap_or_default())
    }

    /// Who they are now and how they stand: their tag where they're on, with their #number there, which staff on that
    /// server can type.
    fn now_words(&self, cx: &Cx<'_>, player: &str) -> String {
        let standing = self.standing(cx, player);
        let name = self.name_of(cx, player, "");
        let mut parts: Vec<String> = self
            .on_now(player)
            .into_iter()
            .map(|(server, number, _)| crate::clean::tagged(&name, player, &self.server_name(cx, server), &format!("#{number}"), false).0)
            .collect();
        for (word, on) in [("muted", standing.muted), ("kicked", standing.kicked), ("banned", standing.banned)] {
            if on {
                parts.push(word.to_owned());
            }
        }
        parts.join(" · ")
    }

    /// What staff have written about them, for a card.
    pub(crate) fn noted(&self, cx: &Cx<'_>, player: &str, lines: usize) -> String {
        let Some(key) = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key) else { return String::new() };
        let mut found: Vec<String> = cx
            .db
            .prepare("SELECT flag, why FROM flags WHERE player = ?1 ORDER BY time")
            .and_then(|mut s| s.query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?.collect::<Result<Vec<_>, _>>())
            .unwrap_or_default()
            .into_iter()
            .map(|(flag, why)| format!("Flagged **{}**{}", clean(&flag), why.filter(|w| !w.is_empty()).map(|w| format!(": {}", clean(&w))).unwrap_or_default()))
            .collect();
        let notes: Vec<String> = cx
            .db
            .prepare("SELECT text, by_name FROM notes WHERE player = ?1 AND (expires IS NULL OR expires > ?2) ORDER BY time DESC LIMIT ?3")
            .and_then(|mut s| s.query_map(db::rusqlite::params![key, cx.clock.wall, lines as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>())
            .unwrap_or_default()
            .into_iter()
            .map(|(text, by)| format!("{} ({})", clean(&text), clean(&by)))
            .collect();
        found.extend(notes);
        crate::clean::cut(&found.join("\n"), crate::card::MOST_FIELD)
    }

    /// Its own line, then what's happened, the latest kept if it doesn't all fit (`!whois` has everything).
    fn story(&self, cx: &Cx<'_>, ticket: &Ticket, line: &str, room: usize) -> String {
        let mut head = line.to_owned();
        if let Some(places) = &ticket.places
            && !places.thread.is_empty()
        {
            head.push('\n');
            head.push_str(&say(&self.settings, "ticket.discussion", &[("thread", &format!("<#{}>", places.thread))]));
        }
        let rows = store::lines_of(cx.db, ticket.id).unwrap_or_default();
        if rows.is_empty() {
            return head;
        }
        let mut room = room.min(crate::card::MOST_DESCRIPTION).saturating_sub(head.len() + 40);
        let mut shown: Vec<String> = Vec::new();
        for (time, text) in rows.iter().rev() {
            let entry = format!("<t:{time}:R> {text}");
            if entry.len() + 1 > room {
                break;
            }
            room -= entry.len() + 1;
            shown.insert(0, entry);
        }
        let earlier = rows.len() - shown.len();
        let mut out = vec![head, String::new(), format!("**{}**", say(&self.settings, "ticket.history", &[]))];
        if earlier > 0 {
            out.push(say(&self.settings, "ticket.earlier", &[("count", &earlier.to_string())]));
        }
        out.extend(shown);
        out.join("\n")
    }

    /// A ticket's buttons, following how the player stands now, so nothing locks: Mute or Unmute, Kick or Let back,
    /// Ban or Unban. `huragok:t:<number>:<action>`: stateless, so a button from before a restart still works.
    pub(crate) fn components(&self, cx: &Cx<'_>, ticket: &Ticket) -> Vec<Value> {
        let number = ticket.id;
        let live = ticket.state.live();
        let button = |name: &str, disabled: bool| {
            let mut b = json!({"type": 2, "style": style(name), "label": crate::clean::cut(&say(&self.settings, &format!("button.{name}"), &[]), 80), "custom_id": format!("huragok:t:{number}:{name}")});
            if disabled {
                b["disabled"] = json!(true);
            }
            b
        };
        if ticket.kind == "vergil-name-asked" {
            return if live { vec![json!({"type": 1, "components": [button("banthename", false), button("allowname", false)]})] } else { Vec::new() };
        }
        let asking = ticket.problem.starts_with("request:") && live && self.request_waiting(cx, ticket);
        let appealing = ticket.problem.starts_with("appeal:") && live && self.appeal_undecided(cx, number);
        let contact = ticket.problem.starts_with("contact:");
        let mut names: Vec<(String, bool)> = Vec::new();
        if asking {
            names.push(("confirm".into(), false));
            names.push(("deny".into(), false));
        }
        if appealing {
            for wanted in self.settings.list("appeals.buttons") {
                if matches!(wanted.as_str(), "lift" | "shorten" | "deny") {
                    names.push((wanted, false));
                }
            }
        }
        if !ticket.player.is_empty() {
            let now = self.standing(cx, &ticket.player);
            let own = if ticket.kind.starts_with("reports-") { self.settings.list("reports.buttons") } else { Vec::new() };
            let wanted = if own.is_empty() { self.settings.list("tickets.buttons") } else { own };
            let mut after = Vec::new();
            for want in wanted {
                if (asking || appealing) && matches!(want.as_str(), "mute" | "kick" | "ban" | "strike" | "warn") {
                    continue; // a question, with answers of its own
                }
                match want.as_str() {
                    "mute" => names.push((if now.muted { "unmute" } else { "mute" }.into(), !now.on && now.banned && !now.muted)),
                    "kick" if now.on => {
                        names.push(("kick".into(), false));
                        if now.kicked {
                            after.push(("letback".to_owned(), false));
                        }
                    }
                    "kick" => names.push((if now.kicked && !now.banned { "letback" } else { "kick" }.into(), now.banned)),
                    "ban" => names.push((if now.banned { "unban" } else { "ban" }.into(), false)),
                    "warn" if now.on => names.push(("warn".into(), false)),
                    "warn" => {}
                    "note" if !self.settings.on("notes.enabled") => {}
                    other => names.push((other.to_owned(), false)),
                }
            }
            names.extend(after);
            if !asking && !appealing && (ticket.kind == "vergil-strike" || (ticket.kind == "vergil-heard" && !self.struck_on_card(cx, ticket).is_empty())) {
                names.push(("pardonstrike".into(), false)); // a strike Vergil got wrong: unmuting alone leaves it counting
            }
        }
        if ticket.kind.starts_with("alerts-") && ticket.server.is_some() {
            names.push(("server".into(), false)); // the power buttons, for whoever may use them, seen by them alone
        }
        if !live && ticket.problem.starts_with("appeal:") && self.still_kept_out(cx, number) {
            names.push(("appealagain".into(), false));
        }
        if self.settings.get("tickets.threads").as_bool().unwrap_or(true) || contact {
            names.push(("thread".into(), false));
        }
        if live && ticket.kind.starts_with("reports-") && !self.acted_on_report(cx, number) {
            names.push(("dismiss".into(), false));
        } else if live && !asking {
            names.push((if ticket.owner == "huragok" { "acknowledge" } else { "close" }.into(), false));
        }
        let mut seen = std::collections::HashSet::new();
        let buttons: Vec<Value> = names.into_iter().filter(|(n, _)| seen.insert(n.clone())).map(|(n, disabled)| button(&n, disabled)).collect();
        let mut rows: Vec<Value> = buttons.chunks(PER_ROW).take(5).map(|row| json!({"type": 1, "components": row})).collect();
        if ticket.kind == "calls-called" && live {
            // Who it's about, as the first pick can be wrong: each by their tag, with their #number there
            if let Some(server) = ticket.server.and_then(|s| self.servers.get(&s)) {
                let options: Vec<Value> = server
                    .players
                    .iter()
                    .take(25)
                    .map(|p| {
                        json!({"label": crate::clean::cut(&crate::clean::label(&p.name, &p.id, &server.name, &format!("#{}", p.number)), 100),
                               "value": crate::clean::cut(&p.id, 100), "default": p.id == ticket.player})
                    })
                    .collect();
                if !options.is_empty() {
                    rows.insert(0, json!({"type": 1, "components": [{"type": 3, "custom_id": format!("huragok:t:{number}:about"), "placeholder": say(&self.settings, "ticket.about", &[]), "options": options}]}));
                    rows.truncate(5);
                }
            }
        }
        rows
    }

    /// The word rules of the strikes that joined this card, still standing: a card that only heard a word has nothing
    /// to take off until a strike joins it (audit 6 November: Clear strikes on a heard word cleared yesterday's strike).
    pub(crate) fn struck_on_card(&self, cx: &Cx<'_>, ticket: &Ticket) -> Vec<i64> {
        let Some(key) = ticket.player_key else { return Vec::new() };
        cx.db
            .prepare("SELECT DISTINCT rule FROM strikes WHERE player = ?1 AND pardoned IS NULL AND dry_run = 0 AND time >= ?2 ORDER BY rule")
            .and_then(|mut s| s.query_map(db::rusqlite::params![key, ticket.opened - CARD_OPENS_AFTER], |r| r.get(0))?.collect())
            .unwrap_or_default()
    }

    fn request_waiting(&self, cx: &Cx<'_>, ticket: &Ticket) -> bool {
        let id: i64 = ticket.problem.trim_start_matches("request:").parse().unwrap_or(0);
        cx.db.query_row("SELECT status FROM requests WHERE id = ?1", [id], |r| r.get::<_, String>(0)).is_ok_and(|s| s == "waiting")
    }

    /// Who can Acknowledge, Close or Dismiss: `/ticket-close`'s row of the commands' ranks (it was `[tickets]
    /// close_rank`; schema 8 carried an install's own over).
    pub(crate) fn can_close(&self, cx: &Cx<'_>, rank: vergil::Rank) -> bool {
        crate::ranks::own_needs(cx.db, "/ticket-close").is_some_and(|needed| rank >= needed)
    }

    /// Why someone of this rank can't close a ticket, starting with what they pressed ("Closing tickets"), if not.
    pub(crate) fn cant_close(&self, cx: &Cx<'_>, rank: vergil::Rank, what: &str) -> Option<String> {
        match crate::ranks::own_needs(cx.db, "/ticket-close") {
            _ if self.can_close(cx, rank) => None,
            Some(needed) => Some(format!("{what} is for {} and up.", needed.plural())),
            None => Some(format!("{what} is switched off here (/ticket-close).")),
        }
    }

    /// Opened by hand (`/ticket`): the buttons for anyone, any time.
    pub(crate) fn open_by_hand(&mut self, cx: &Cx<'_>, who: &Shown, player: &str, name: &str) -> Option<i64> {
        let server = self.on_now(player).first().map(|(s, _, _)| *s);
        let server_name = server.map(|s| self.server_name(cx, s)).unwrap_or_default();
        let line = say(&self.settings, "ticket.opened", &[("who", who.as_str()), ("player", crate::clean::tagged(name, player, &server_name, "", true).as_str())]);
        let heading = crate::texts::heading(&self.settings, "citizens", "A ticket");
        let mut card = Card::new("tickets-opened", line, heading, lore::Part::Vergil).about(player, name);
        if let Some(server) = server {
            card = card.on(server, &server_name);
        }
        card.owner = Owner::People;
        let kind = self.settings.kind("tickets-opened");
        if !kind.post {
            return None;
        }
        let channel = if kind.channel.is_empty() { "staff".to_owned() } else { kind.channel };
        self.open(cx, card, &channel, false)
    }
}

fn clean_cut(text: &str, most: usize) -> String {
    crate::clean::cut(text, most)
}
