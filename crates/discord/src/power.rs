//! The server power panel (second half; D4 keeps it among the extras): `/server [name]` shows staff a private card of
//! a server with the buttons for what can be done to it now (start, stop, restart, call off a countdown). Each asks
//! first, then the service does it as that member's (the Superintendent's own request, as `huragok server` sends
//! it), and the card says how it went. The Python version's `serverpanel.py`.
//!
//! - **Anyone with a rank can see it** (why it's down, to tell players or who to wake); **each button has its own
//!   rank**, a row of the commands' ranks (`/server-start`, `/server-stop`, `/server-restart`, `/server-calloff`,
//!   admin unless the host says; `/server-updates`, every staff member: decided 3 December 2026, in place of one
//!   `commands.power_rank`): below one the card hasn't that button, and a press from anyone else is refused before
//!   anything is asked.
//! - **An alert has a way to it**: a server's alert card has a Server button, opening this card for whoever pressed.
//! - **What players read**: a stop or restart from here warns the players with a countdown, as the command's does;
//!   "Yes, and say why" asks for the reason they read.
//! - **A press after things moved on** (the server stopped meanwhile) says it doesn't apply now and shows the card as
//!   it is, nothing asked; one the service turns down is said on the card, and never on the record.
//! - **Several servers and none named**: a list to pick from.
//! - **Check for updates** (staff, as `commands.power_buttons` has `updates`): it only looks, so it doesn't ask first.
//!   Huragok asks GitHub for a newer Huragok as `huragok update --check` does, and says Project Reclaimer's newest
//!   release as its last look found it (every 15 minutes) with the servers behind it; the card says what came back,
//!   however long GitHub takes (Discord gives a press 3 s: the card says it's looking first).

use serde_json::{Value, json};
use vergil::Rank;

use crate::bot::{Bot, Cx, Effect, ServerNow};
use crate::clean::clean;
use crate::model::Interaction;

/// What a press can ask, how the card names it, and its row of the commands' ranks.
const ACTIONS: [(&str, &str, &str); 4] =
    [("start", "Start", "/server-start"), ("stop", "Stop", "/server-stop"), ("restart", "Restart", "/server-restart"), ("cancel", "Call off", "/server-calloff")];

/// What each button needs, for one member: the rank they have, or every button (a card redrawn with no one pressing,
/// whose presses are checked again anyway).
#[derive(Clone, Copy, Debug)]
enum May {
    /// This rank's buttons.
    Rank(Rank),
    /// Every button.
    All,
}
/// The reason given when nobody says why.
const NO_REASON: &str = "from Discord";

/// Whether an action makes sense for how the server is now.
fn can(server: &ServerNow, action: &str) -> bool {
    match action {
        "start" => !server.up && !server.state.contains("start"),
        "stop" | "restart" => server.up,
        "cancel" => server.state.contains("restart coming"),
        _ => false,
    }
}

impl Bot {
    /// Whether this button is theirs to press.
    fn may_press(cx: &Cx<'_>, may: May, key: &str) -> bool {
        match may {
            May::All => true,
            May::Rank(rank) => crate::ranks::own_refused(cx.db, rank, key).is_none(),
        }
    }

    /// `/server [name]`: the card of a server (or a list to pick from when there are several and none is named).
    pub(crate) fn power_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let rank = self.rank_of(cx, i);
        if rank < Rank::Probationary {
            self.answer(cx, i, "This is for staff.", None);
            return;
        }
        let powers = May::Rank(rank);
        let named = i.option("server");
        let found: Vec<ServerNow> = self.servers.values().filter(|s| named.trim().is_empty() || s.name.eq_ignore_ascii_case(named.trim())).cloned().collect();
        match found.as_slice() {
            [one] => {
                let body = self.power_card(cx, one, "", powers);
                self.answer_with(cx, i, body, None);
            }
            [] if self.servers.is_empty() => self.answer(cx, i, "There are no servers here yet.", None),
            [] => self.answer(cx, i, &format!("There's no server called {} here.", clean(&named)), None),
            several => {
                let body = self.power_pick(several);
                self.answer_with(cx, i, body, None);
            }
        }
    }

    /// Several servers: how each is, and a pick of the first 25 (`/server name:` reaches any of them).
    fn power_pick(&self, servers: &[ServerNow]) -> Value {
        let options: Vec<Value> = servers.iter().take(25).map(|s| json!({"label": crate::clean::cut(&s.name, 100), "value": s.id.to_string()})).collect();
        let placeholder = if servers.len() <= 25 { "Which server?" } else { "The first 25: /server name: reaches any of them" };
        json!({"embeds": [self.summary(servers)], "components": [{"type": 1, "components": [{"type": 3, "custom_id": "huragok:power:pick", "placeholder": placeholder, "options": options}]}]})
    }

    /// The card has Check for updates: `commands.power_buttons` lists `updates` (it does unless the host took it off).
    fn update_button(&self) -> bool {
        self.settings.list("commands.power_buttons").iter().any(|button| button == "updates")
    }

    /// A server's card: how it is, and the buttons for what can be done to it now (each for whoever its row lets
    /// press), Check for updates (it only looks) and Refresh.
    fn power_card(&self, cx: &Cx<'_>, server: &ServerNow, said: &str, powers: May) -> Value {
        let mut buttons: Vec<Value> = ACTIONS
            .iter()
            .filter(|(action, _, key)| Self::may_press(cx, powers, key) && can(server, action))
            .map(|(action, label, _)| json!({"type": 2, "style": if *action == "stop" { 4 } else { 2 }, "label": label, "custom_id": format!("huragok:power:{}:{action}", server.id)}))
            .collect();
        if self.update_button() && Self::may_press(cx, powers, "/server-updates") {
            buttons.push(json!({"type": 2, "style": 2, "label": "Check for updates", "custom_id": format!("huragok:power:{}:updates", server.id)}));
        }
        buttons.push(json!({"type": 2, "style": 2, "label": "Refresh", "custom_id": format!("huragok:power:{}:refresh", server.id)}));
        let players = format!("{} on{}", server.players.len(), if server.max > 0 { format!(" of {}", server.max) } else { String::new() });
        let mut description = format!("**{}** · {players}", clean(&server.state));
        if !server.map.is_empty() {
            description.push_str(&format!(" · {} on {}{}", clean(&server.mode), clean(&server.map), crate::status::unverified_game(server)));
        }
        if !server.unverified.is_empty() {
            description.push_str(&format!("\n{}", clean(&server.unverified))); // its readers that are unverified (D31)
        }
        if !said.is_empty() {
            description.push_str(&format!("\n{said}"));
        }
        let mut body = json!({"embeds": [{"title": crate::clean::cut(&clean(&server.name), 240), "description": description, "color": self.settings.colour(if server.up { "green" } else { "grey" })}]});
        body["components"] = json!([{"type": 1, "components": buttons}]);
        body
    }

    /// An alert's Server button: the card of the alert's server, for whoever pressed, seen by them alone.
    pub(crate) fn power_from_alert(&mut self, cx: &Cx<'_>, i: &Interaction, server: Option<i64>) {
        let Some(now) = server.and_then(|s| self.servers.get(&s)).cloned() else {
            self.answer(cx, i, "That server isn't here any more.", None);
            return;
        };
        let powers = May::Rank(self.rank_of(cx, i));
        let body = self.power_card(cx, &now, "", powers);
        self.answer_with(cx, i, body, None);
    }

    /// A press on a card: asked first (with who'll be warned), then done on "yes" (or a reason given).
    pub(crate) fn power_pressed(&mut self, cx: &Cx<'_>, i: &Interaction, parts: &[&str]) {
        let rank = self.rank_of(cx, i);
        if rank < Rank::Probationary {
            self.answer(cx, i, "This is for staff.", None);
            return;
        }
        let powers = May::Rank(rank);
        if parts == ["pick"] {
            let picked = i.values().first().and_then(|v| v.parse::<i64>().ok()).and_then(|s| self.servers.get(&s)).cloned();
            match picked {
                Some(now) => {
                    let body = self.power_card(cx, &now, "", powers);
                    self.update(cx, i, body);
                }
                None => self.update(cx, i, json!({"content": "That server isn't here any more.", "embeds": [], "components": []})),
            }
            return;
        }
        let (server, action, answer) = match parts {
            [server, action] => (server.parse::<i64>().unwrap_or(0), *action, ""),
            [server, action, answer] => (server.parse::<i64>().unwrap_or(0), *action, *answer),
            _ => return,
        };
        let Some(now) = self.servers.get(&server).cloned() else {
            self.update(cx, i, json!({"content": "That server isn't here any more.", "embeds": [], "components": []}));
            return;
        };
        if action == "refresh" || answer == "no" {
            let body = self.power_card(cx, &now, if answer == "no" { "Nothing done." } else { "" }, powers);
            self.update(cx, i, body);
            return;
        }
        if action == "updates" {
            // It only looks: nothing asked first, any staff member; the card says what came back when it does
            if !self.update_button() {
                self.answer(cx, i, "Checking for updates is switched off here.", None);
                return;
            }
            if let Some(why) = crate::ranks::own_refused(cx.db, rank, "/server-updates") {
                self.answer(cx, i, &why, None);
                return;
            }
            self.next_ask += 1;
            let ask = self.next_ask;
            self.powering.insert(ask, (i.token.clone(), i.id.clone(), server));
            let body = self.power_card(cx, &now, "Looking for updates…", powers);
            self.update(cx, i, body);
            self.out.push(Effect::CheckUpdates { ask });
            return;
        }
        let Some((_, label, key)) = ACTIONS.iter().find(|(a, _, _)| *a == action) else { return };
        if let Some(why) = crate::ranks::own_refused(cx.db, rank, key) {
            self.answer(cx, i, &format!("{label}: {why}"), None);
            return;
        }
        if !can(&now, action) {
            // Things moved on since the card was shown: nothing's asked, and the card says how it is now
            let body = self.power_card(cx, &now, &format!("{label} doesn't apply now: this is how it is."), powers);
            self.update(cx, i, body);
            return;
        }
        match answer {
            "" => {
                let warned = if now.up && matches!(action, "stop" | "restart") && !now.players.is_empty() {
                    format!(" The {} on are warned with a countdown first.", now.players.len())
                } else {
                    String::new()
                };
                let question = format!("{label} {}?{warned}", clean(&now.name));
                let mut body = self.power_card(cx, &now, &question, powers);
                let mut buttons = vec![json!({"type": 2, "style": 4, "label": format!("Yes, {}", label.to_lowercase()), "custom_id": format!("huragok:power:{server}:{action}:yes")})];
                if matches!(action, "stop" | "restart") {
                    // Whoever's on reads it: "from Discord" alone doesn't say why they're being moved along
                    buttons.push(json!({"type": 2, "style": 2, "label": "Yes, and say why", "custom_id": format!("huragok:power:{server}:{action}:why")}));
                }
                buttons.push(json!({"type": 2, "style": 2, "label": "No", "custom_id": format!("huragok:power:{server}:{action}:no")}));
                body["components"] = json!([{"type": 1, "components": buttons}]);
                self.update(cx, i, body);
            }
            "why" => {
                let boxes = vec![crate::moderation::text_box("why", "Why (everyone on will read this)", "", true, false, "")];
                self.form(cx, i, &format!("huragok:power:{server}:{action}:yes"), label, boxes);
            }
            "yes" => {
                // Done by the service as this member's; the card says how it went when it answers
                let typed = i.field("why");
                let reason = if typed.trim().is_empty() { NO_REASON.to_owned() } else { crate::clean::cut(typed.trim(), 200) };
                self.next_ask += 1;
                let ask = self.next_ask;
                self.powering.insert(ask, (i.token.clone(), i.id.clone(), server));
                let by = self.who(cx, i).0;
                let body = self.power_card(cx, &now, &format!("{label}: asked of the Superintendent…"), powers);
                self.update(cx, i, body);
                self.out.push(Effect::Power { ask, server, action: action.to_owned(), by, reason });
            }
            _ => {}
        }
    }

    /// What Check for updates found, on the card it was pressed on (nothing on the audit feed: it only looked).
    pub fn updates_checked(&mut self, cx: &Cx<'_>, ask: u64, ok: bool, message: &str) {
        let Some((token, interaction, server)) = self.powering.remove(&ask) else { return };
        let said = if ok { clean(message) } else { format!("✗ Couldn't look: {}", clean(message)) };
        let app = self.facts.application.clone();
        if let Some(now) = self.servers.get(&server).cloned()
            && !app.is_empty()
        {
            let powers = May::All; // the buttons come back as they were for whoever may; a press is checked again anyway
            let body = self.power_card(cx, &now, &crate::clean::cut(&said, 3500), powers);
            let call = crate::rest::Call::new(crate::rest::Method::Patch, format!("webhooks/{app}/{token}/messages/@original"), Some(body)).without_token();
            // After the press's own answer, in its bucket: Discord refuses an edit of an answer that isn't there yet
            self.put(cx, crate::outbox::Queued::new(call, crate::outbox::Priority::Answer, format!("interaction:{interaction}"), "a server card's update check", crate::bot::Then::Nothing));
        }
        self.poll(cx.clock.mono);
    }

    /// The service's answer to a press: on the card, and (when it was done) on the audit feed.
    pub fn power_answered(&mut self, cx: &Cx<'_>, ask: u64, ok: bool, message: &str) {
        let Some((token, interaction, server)) = self.powering.remove(&ask) else { return };
        let said = if ok { format!("✓ {}", clean(message)) } else { format!("✗ Couldn't: {}", clean(message)) };
        let app = self.facts.application.clone();
        if let Some(now) = self.servers.get(&server).cloned()
            && !app.is_empty()
        {
            let body = self.power_card(cx, &now, &said, May::All);
            let call = crate::rest::Call::new(crate::rest::Method::Patch, format!("webhooks/{app}/{token}/messages/@original"), Some(body)).without_token();
            // After the press's own answer, in its bucket: Discord refuses an edit of an answer that isn't there yet (the
            // service answers in the same turn as the press; audit 2026-12-07, C5)
            self.put(cx, crate::outbox::Queued::new(call, crate::outbox::Priority::Answer, format!("interaction:{interaction}"), "a server card's outcome", crate::bot::Then::Nothing));
        }
        if ok {
            let line = format!("{} · {}", self.server_name(cx, server), clean(message));
            self.audit(cx, "audit-power", &line);
        }
        self.poll(cx.clock.mono);
    }
}
