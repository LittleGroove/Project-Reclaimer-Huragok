//! Discord's event rules editor (E9 stage 6; P20: "that is the point of the faculty rank"): the **Event rules** page of
//! `/huragok setup`, faculty alone, asked at every press as every panel is. The same requests the window and
//! `huragok event-rules` send ([`vergil::RuleEdit`]), carried out by Vergil as the member who pressed (it checks their
//! rank again), its answer drawn on the panel when it comes ([`Bot::rules_answered`]). Pages are read from the database
//! between requests, as the other panels are; only a change, a dry run and a send go to Vergil.
//!
//! - **The list**: every rule (25 a page), on or off; a pick opens one. Templates (two picks of 25 at most: every one of
//!   them, a test says so) and a rule from scratch (a form of lines, `vergil::event_rules::lines`).
//! - **A rule**: read back in words, its last runs; turn on or off, up, down, change its lines (a form), where it runs
//!   (a pick of servers), where its posts go (Discord's own channel pick: any channel the bot can post in, as
//!   decided), remove (asked first), and **try it** on a server: what each step would say or do, shown on the panel
//!   (private: the setup panel is), with **Send it once**.
//! - A template that posts waits for its channel to be picked before it can be added.

use serde_json::{Value, json};
use vergil::event_rules::{self as er, EventRule, Names, Step, lines, templates};
use vergil::{RuleAnswer, RuleBy, RuleEdit, RulesView, ServerShown, Tried};

use crate::bot::{Bot, Cx, Effect};
use crate::clean::{clean, cut};
use crate::model::Interaction;

/// The marks a page lists at most (Discord's 4000 characters).
const MARKS_LISTED: usize = 40;
/// An answer that goes back to the marks page (a rule's id is never negative).
const MARKS_PAGE: i64 = -1;

/// How many rules a page lists (Discord's most in one pick).
const RULES_A_PAGE: usize = 25;
/// The longest a form's box of lines may be (Discord's most for a box), the WHEN box's too: a chat trigger's 32 words
/// or a medal trigger's every medal is longer than a short box (the editors' audit, 29 December 2026: Discord refused
/// the form of such a rule).
const LINES_MOST: usize = 4000;
/// The most of an embed's description a page writes (Discord's is 4096).
const DESCRIPTION_MOST: usize = 4000;

/// Where an editor's answer from Vergil goes.
#[derive(Clone, Debug)]
pub struct RuleAsk {
    /// The pressed interaction's token: its panel is changed in place when the answer comes.
    token: String,
    /// Its ID: the change waits in its bucket, behind the press's own answer.
    interaction: String,
    /// The page shown after: a rule's (0: the one just saved), or the list.
    after: Option<i64>,
    /// Who asked, for the audit feed.
    who: crate::clean::Shown,
    /// It changes something (the audit feed says so).
    changes: bool,
}

fn button(label: &str, id: &str, style: u8) -> Value {
    json!({"type": 2, "style": style, "label": cut(label, 80), "custom_id": cut(id, 100)})
}

fn row(items: Vec<Value>) -> Value {
    json!({"type": 1, "components": items})
}

/// A box of a form, in a Label: `long` for lines.
fn text_box(id: &str, label: &str, placeholder: &str, required: bool, long: bool, most: usize, value: &str) -> Value {
    let mut input = json!({"type": 4, "custom_id": id, "style": if long { 2 } else { 1 }, "required": required, "max_length": most});
    if !placeholder.is_empty() {
        input["placeholder"] = json!(cut(placeholder, 100));
    }
    if !value.is_empty() {
        input["value"] = json!(value);
    }
    json!({"type": 18, "label": cut(label, 45), "component": input})
}

/// The five boxes a rule's form has, filled with its lines.
fn rule_boxes(name: &str, when: &str, only_if: &str, then: &str, limits: &str) -> Vec<Value> {
    vec![
        text_box("name", "Name", "Welcome", true, false, er::words::NAME_MOST, name),
        text_box("when", "WHEN (one line)", "join, every 30, full, medal Killjoy…", true, false, LINES_MOST, when),
        text_box("only_if", "ONLY IF (a line each, or none)", "players 1-16\nstaff_on moderator any", false, true, LINES_MOST, only_if),
        text_box("then", "THEN (a line each; otherwise: …)", "tell_player: Hi {player}\nsay: {player} joined\notherwise: …", true, true, LINES_MOST, then),
        text_box("limits", "Limits and clock", "cooldown 0, per_hour 120, zone local", false, false, 200, limits),
    ]
}

/// A step as a form's line writes it: a post to the rule's own channel (`kept`, picked on its page) with none, `post:
/// …`; one to another channel (a rule made in the window or the terminal may post in two) with its channel, so saving
/// the form keeps it there (the editors' audit, 29 December 2026: it moved to the rule's own).
fn step_for_form(step: &Step, names: &Names<'_>, kept: &str) -> String {
    match step {
        Step::Post { channel, text } if channel == kept => format!("post: {text}"),
        other => lines::step_line(other, names),
    }
}

/// The channel a rule's posts go to, THEN's or OTHERWISE's: its first post's (empty: not picked yet), or none for a
/// rule that doesn't post.
fn posts_to(rule: &EventRule) -> Option<String> {
    rule.then.iter().chain(&rule.otherwise).find_map(|s| if let Step::Post { channel, .. } = s { Some(channel.clone()) } else { None })
}

/// A page's lines within Discord's description: those that fit, the one that doesn't cut short, then `rest` saying
/// where the rest is read (never a page cut off with no word of it: the editors' audit, 29 December 2026).
fn fitted(lines: &[String], rest: &str) -> String {
    let whole = lines.join("\n");
    if whole.chars().count() <= DESCRIPTION_MOST {
        return whole;
    }
    let room = DESCRIPTION_MOST - rest.chars().count() - 1;
    let mut out = String::new();
    for line in lines {
        let used = out.chars().count() + usize::from(!out.is_empty());
        let left = room.saturating_sub(used);
        if line.chars().count() > left {
            if left > 1 {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&cut(line, left));
            }
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    format!("{out}\n{rest}")
}

impl Bot {
    /// Every server as the editor names and tries them: (id, name, its console connected).
    fn rule_servers(&self) -> Vec<ServerShown> {
        self.servers.values().map(|s| ServerShown { id: s.id, name: s.name.clone(), up: s.connected, gate: s.gate }).collect()
    }

    /// The rules as they are now, read from the database (a page between requests).
    fn rules_now(&self, cx: &Cx<'_>) -> RulesView {
        let channels = self.postable_channels();
        vergil::rules_view(&vergil::Book::new(cx.db), self.rule_servers(), &channels).unwrap_or_default()
    }

    /// The list: the rules (25 a page), the templates, a rule from scratch. `said`: how the last change went, on top
    /// (cleaned already where it holds anyone's words).
    pub(crate) fn rules_page(&self, view: &RulesView, page: usize, said: &str) -> Value {
        let colour = 0x5865F2;
        let on = view.rules.iter().filter(|r| r.rule.on).count();
        let mut lines = Vec::new();
        if !said.is_empty() {
            lines.push(said.to_owned());
        }
        lines.push(format!(
            "WHEN something happens on a server, ONLY IF every condition holds, THEN its steps, in order. **{} rule{}** of {} at most, {on} on.",
            view.rules.len(),
            if view.rules.len() == 1 { "" } else { "s" },
            view.most
        ));
        lines.push("Pick one to change it, try it or remove it; or start one from a template, or from scratch.".to_owned());
        for left in &view.left_out {
            lines.push(format!("⚠ Left out, the others in force: **{}** (rule {}): {}", clean(&left.name), left.id, clean(&left.why)));
        }
        if view.channels.is_empty() {
            lines.push("The bot can't list a channel it can post in yet, so a rule's posts can't be pointed anywhere.".to_owned());
        }
        let pages = view.rules.len().div_ceil(RULES_A_PAGE).max(1);
        let page = page.min(pages - 1);
        let mut rows = Vec::new();
        let shown: Vec<Value> = view
            .rules
            .iter()
            .enumerate()
            .skip(page * RULES_A_PAGE)
            .take(RULES_A_PAGE)
            .map(|(n, r)| {
                let state = if r.rule.on { "on" } else { "off" };
                let first = r.read.first().map_or("", String::as_str).trim_start_matches("WHEN ");
                json!({"label": cut(&format!("{}. {} ({state})", n + 1, r.rule.name), 100), "value": r.rule.id.to_string(), "description": cut(first, 100)})
            })
            .collect();
        if !shown.is_empty() {
            rows.push(row(vec![json!({"type": 3, "custom_id": format!("huragok:s:rules:pick:{page}"), "placeholder": "Pick a rule", "options": shown})]));
        }
        for (at, chunk) in templates::TEMPLATES.chunks(25).take(2).enumerate() {
            // Each says whether it starts on (picked 22 December 2026)
            let options: Vec<Value> = chunk.iter().map(|t| json!({"label": cut(&templates::label(t), 100), "value": t.key, "description": cut(t.about, 100)})).collect();
            let placeholder = if at == 0 { "Start one from a template" } else { "…or one of these templates" };
            rows.push(row(vec![json!({"type": 3, "custom_id": format!("huragok:s:rules:template:{at}"), "placeholder": placeholder, "options": options})]));
        }
        let mut last = vec![button("Back", "huragok:s:home", 2), button("A rule from scratch", "huragok:s:rules:new", 1), button("Marks and counters", "huragok:s:marks", 2)];
        if page > 0 {
            last.push(button("Before", &format!("huragok:s:rules:page:{}", page - 1), 2));
        }
        if page + 1 < pages {
            last.push(button("More", &format!("huragok:s:rules:page:{}", page + 1), 2));
        }
        rows.push(row(last));
        let rest = "…cut here, as Discord shows 4000 characters at most: `huragok event-rules` lists them all.";
        json!({"embeds": [{"title": "Event rules", "description": fitted(&lines, rest), "color": colour}], "components": rows})
    }

    /// One rule's page: read back, its last runs, what can be done with it. `tried`: a dry run to show, with Send it once.
    pub(crate) fn rule_page(&self, view: &RulesView, id: i64, said: &str, tried: Option<&Tried>) -> Value {
        let colour = 0x5865F2;
        let Some(shown) = view.rules.iter().find(|r| r.rule.id == id) else {
            return self.rules_page(view, 0, &if said.is_empty() { format!("There's no event rule {id} any more.") } else { said.to_owned() });
        };
        let rule = &shown.rule;
        let mut lines = Vec::new();
        if !said.is_empty() {
            lines.push(said.to_owned());
        }
        if let Some(tried) = tried {
            lines.push(format!("**A dry run on {}**: nothing was sent. It would:", clean(&tried.server_name)));
            lines.extend(tried.said.iter().map(|l| format!("• {}", clean(l))));
            // A dry run says OTHERWISE's steps too; Send it once sends THEN's alone
            lines.push(if rule.otherwise.is_empty() {
                "**Send it once** does exactly that, as a test run that never counts toward its limits.".to_owned()
            } else {
                "**Send it once** sends its THEN steps exactly so (never its OTHERWISE ones), as a test run that never counts toward its limits.".to_owned()
            });
            lines.push(String::new());
        }
        lines.push(format!("**{}** · rule {}", if rule.on { "On" } else { "Off" }, rule.id));
        lines.extend(shown.read.iter().map(|l| clean(l)));
        // A rule on the vote gate, where a server's file hasn't the gate on (the host adds it by hand)
        if let Some(note) = vergil::gate_note(rule, &view.servers) {
            lines.push(format!("⚠ {}", clean(&note)));
        }
        let runs: Vec<String> = view.runs.iter().filter(|r| r.rule == id).take(3).map(|r| format!("• <t:{}:R> on {} ({}): {}", r.time, clean(&r.server), r.how, clean(&r.result))).collect();
        if !runs.is_empty() {
            lines.push("**Its last runs**".to_owned());
            lines.extend(runs);
        }
        let up: Vec<&ServerShown> = view.servers.iter().filter(|s| s.up).collect();
        if up.is_empty() {
            lines.push("Trying it needs a server whose console is connected.".to_owned());
        }
        let mut rows = vec![row(vec![
            button(if rule.on { "Turn off" } else { "Turn on" }, &format!("huragok:s:rule={id}:switch"), if rule.on { 2 } else { 3 }),
            button("Up", &format!("huragok:s:rule={id}:up"), 2),
            button("Down", &format!("huragok:s:rule={id}:down"), 2),
            button("Change its lines", &format!("huragok:s:rule={id}:edit"), 1),
            button("Remove", &format!("huragok:s:rule={id}:remove"), 4),
        ])];
        if !up.is_empty() {
            let options: Vec<Value> = up.iter().take(25).map(|s| json!({"label": cut(&s.name, 100), "value": s.id.to_string()})).collect();
            rows.push(row(vec![json!({"type": 3, "custom_id": format!("huragok:s:rule={id}:try"), "placeholder": "Try it on a server: what it would do, nothing sent", "options": options})]));
        }
        let mut where_options = vec![json!({"label": "Every server", "value": "every", "default": rule.servers == er::Scope::Every})];
        where_options.extend(view.servers.iter().take(24).map(|s| {
            let picked = matches!(&rule.servers, er::Scope::Some(list) if list.contains(&s.id));
            json!({"label": cut(&s.name, 100), "value": s.id.to_string(), "default": picked})
        }));
        let most = where_options.len();
        rows.push(row(vec![json!({"type": 3, "custom_id": format!("huragok:s:rule={id}:servers"), "placeholder": "Where it runs", "options": where_options, "min_values": 1, "max_values": most})]));
        if let Some(channel) = posts_to(rule) {
            let mut select = json!({"type": 8, "custom_id": format!("huragok:s:rule={id}:channel"), "placeholder": "Where its posts go: pick a channel", "channel_types": [0, 5], "min_values": 1, "max_values": 1});
            if !channel.is_empty() {
                select["default_values"] = json!([{"id": channel, "type": "channel"}]);
            }
            rows.push(row(vec![select]));
        }
        let mut last = vec![button("Event rules", "huragok:s:rules", 2)];
        if let Some(tried) = tried {
            last.push(button(&format!("Send it once on {}", tried.server_name), &format!("huragok:s:rule={id}:send:{}", tried.trial), 4));
        }
        rows.push(row(last));
        let rest = format!("…cut here, as Discord shows 4000 characters at most: the whole rule is in Huragok's window, or `huragok event-rules show {id}`.");
        json!({"embeds": [{"title": cut(&format!("Event rule: {}", rule.name), 240), "description": fitted(&lines, &rest), "color": colour}], "components": rows})
    }

    /// A template's page: what it does, read back; its channel picked when it posts; added as it is, or changed first.
    fn template_page(&self, key: &str, channel: Option<&str>, said: &str) -> Value {
        let colour = 0x5865F2;
        let back = row(vec![button("Event rules", "huragok:s:rules", 2)]);
        let Some(template) = templates::find(key) else {
            return json!({"embeds": [{"title": "Event rules", "description": "That template isn't one any more.", "color": colour}], "components": [back]});
        };
        let channels = self.postable_channels();
        let servers: Vec<(i64, String)> = self.servers.values().map(|s| (s.id, s.name.clone())).collect();
        let names = Names { servers: &servers, channels: &channels };
        let rule = template.rule(channel);
        let mut lines = Vec::new();
        if !said.is_empty() {
            lines.push(said.to_owned());
        }
        lines.push(template.about.to_owned());
        lines.push(templates::starts(template).to_owned());
        lines.extend(er::read::read_back(&rule, &names));
        let ready = !template.posts() || channel.is_some();
        if !ready {
            lines.push("**Pick where its posts go**, then add it.".to_owned());
        }
        let tail = channel.map(|c| format!(":{c}")).unwrap_or_default();
        let mut rows = Vec::new();
        if template.posts() {
            let mut select = json!({"type": 8, "custom_id": format!("huragok:s:rt={key}:channel"), "placeholder": "Where its posts go: pick a channel", "channel_types": [0, 5], "min_values": 1, "max_values": 1});
            if let Some(channel) = channel {
                select["default_values"] = json!([{"id": channel, "type": "channel"}]);
            }
            rows.push(row(vec![select]));
        }
        let mut buttons = Vec::new();
        if ready {
            // One that starts off (picked 22 December 2026; one reading uneven teams always) is added off, to be turned on
            if !template.starts_off() {
                buttons.push(button("Add it", &format!("huragok:s:rt={key}:add{tail}"), 3));
            }
            buttons.push(button("Add it, switched off", &format!("huragok:s:rt={key}:addoff{tail}"), 2));
            buttons.push(button("Change its lines first", &format!("huragok:s:rt={key}:edit{tail}"), 1));
        }
        buttons.push(button("Event rules", "huragok:s:rules", 2));
        rows.push(row(buttons));
        let rest = format!("…cut here, as Discord shows 4000 characters at most: `huragok event-rules add --template {key}` adds it whole.");
        json!({"embeds": [{"title": cut(&format!("Template: {}", template.name), 240), "description": fitted(&lines, &rest), "color": colour}], "components": rows})
    }

    /// Whether the bot can post in a channel picked: `None` when it can, else why not.
    fn cant_post(&self, channel: &str) -> Option<String> {
        if self.postable_channels().iter().any(|(id, _)| id == channel) {
            return None;
        }
        Some(format!("The bot can't post in <#{channel}>: give its role View Channel and Send Messages there, or pick another."))
    }

    /// The rules' marks (whom each is on and about, where, how long it has left) and counters, read from the view, with a
    /// mark picked to lift (asked first). `lift`: the mark picked, by its place in the list. As many as fit Discord's
    /// description are listed, then how many more (the editors' audit, 29 December 2026: past about 28 long-named marks
    /// the page was cut, the count of the rest with it).
    pub(crate) fn marks_page(&self, view: &RulesView, said: &str, lift: Option<usize>) -> Value {
        let mut lines = Vec::new();
        if !said.is_empty() {
            lines.push(said.to_owned());
        }
        let place = |server: i64| if server == 0 { "every server".to_owned() } else { view.servers.iter().find(|s| s.id == server).map_or_else(|| format!("server {server}"), |s| clean(&s.name)) };
        let left = |left: Option<i64>| left.map_or_else(|| "for good".to_owned(), |s| format!("{} left", vergil::describe_time(u64::try_from(s).unwrap_or(0).max(1))));
        let about = |m: &vergil::MarkShown| if m.about.is_empty() { String::new() } else { format!(" about **{}**", clean(&m.about_name)) };
        let marks: Vec<String> =
            view.marks.iter().enumerate().take(MARKS_LISTED).map(|(n, m)| format!("{}. `{}` on **{}**{}, {}, {}", n + 1, m.mark, clean(&m.player_name), about(m), place(m.server), left(m.left))).collect();
        let counters: Vec<String> = view
            .counters
            .iter()
            .take(MARKS_LISTED)
            .map(|c| {
                let whose = match (c.player_name.as_str(), c.server) {
                    ("", 0) => "all".to_owned(),
                    ("", server) => place(server),
                    (player, _) => clean(player),
                };
                format!("`{}` ({whose}): {}", c.counter, c.value)
            })
            .collect();
        let asked = lift.and_then(|n| view.marks.get(n)).map(|m| format!("Lift `{}` on **{}**{}?", m.mark, clean(&m.player_name), about(m)));
        // The room left for the two lists: what else the page says, and a line each for how many more
        let size = |text: &str| text.chars().count() + 1;
        let fixed: usize = lines.iter().map(|l| size(l)).sum::<usize>() + asked.as_deref().map_or(0, size) + 2 * 120 + 2 * 40;
        let room = DESCRIPTION_MOST.saturating_sub(fixed);
        let fit = |items: &[String], room: usize| -> usize {
            let mut used = 0;
            items.iter().take_while(|item| {
                used += size(item);
                used <= room
            }).count()
        };
        let counters_room = counters.iter().map(|c| size(c)).sum::<usize>().min(room / 2);
        let counters_shown = fit(&counters, counters_room);
        let marks_shown = fit(&marks, room - counters[..counters_shown].iter().map(|c| size(c)).sum::<usize>());
        if view.marks.is_empty() {
            lines.push("No marks: the rules' mark steps put them on, and each holds for its time or for good.".to_owned());
        } else {
            lines.push(format!("**Marks** ({}):", view.marks_kept));
            lines.extend(marks[..marks_shown].iter().cloned());
            let more = view.marks_kept.saturating_sub(marks_shown);
            if more > 0 {
                lines.push(format!("…and {more} more (`huragok event-rules marks` lists them all)."));
            }
        }
        if !view.counters.is_empty() {
            lines.push(format!("**Counters** ({}):", view.counters_kept));
            lines.extend(counters[..counters_shown].iter().cloned());
            let more = view.counters_kept.saturating_sub(counters_shown);
            if more > 0 {
                lines.push(format!("…and {more} more (`huragok event-rules marks` lists them all)."));
            }
        }
        if let Some(asked) = asked {
            lines.push(asked);
        }
        let mut rows = Vec::new();
        match lift.and_then(|n| view.marks.get(n).map(|m| (n, m))) {
            Some((n, _)) => {
                rows.push(row(vec![button("Lift it", &format!("huragok:s:marks:lift:{n}"), 4), button("Keep it", "huragok:s:marks", 2)]));
            }
            None if !view.marks.is_empty() => {
                let options: Vec<Value> = view
                    .marks
                    .iter()
                    .enumerate()
                    .take(25)
                    .map(|(n, m)| json!({"label": cut(&format!("{}. {} on {}", n + 1, m.mark, m.player_name), 100), "value": n.to_string(), "description": cut(&left(m.left), 100)}))
                    .collect();
                rows.push(row(vec![json!({"type": 3, "custom_id": "huragok:s:marks:pick", "placeholder": "Lift a mark", "options": options})]));
            }
            None => {}
        }
        rows.push(row(vec![button("Back", "huragok:s:rules", 2)]));
        json!({"embeds": [{"title": "The rules' marks and counters", "description": cut(&lines.join("\n"), DESCRIPTION_MOST), "color": 0x5865F2}], "components": rows})
    }

    /// A request on its way to Vergil, as the member who pressed: the panel says so until the answer comes.
    fn rules_ask(&mut self, cx: &Cx<'_>, i: &Interaction, edit: RuleEdit, after: Option<i64>, interim: Value) {
        self.next_ask += 1;
        let ask = self.next_ask;
        let who = self.who(cx, i);
        let by = RuleBy { name: who.0.clone(), rank: self.rank_of(cx, i), member: Some(i.who().id()) };
        self.ruling.insert(ask, RuleAsk { token: i.token.clone(), interaction: i.id.clone(), after, who, changes: edit.changes() });
        self.update(cx, i, interim);
        self.out.push(Effect::Rules { ask, by, edit });
    }

    /// The panel as it stands, with a line saying it's being done.
    fn interim(&self, view: &RulesView, rule: Option<i64>, doing: &str) -> Value {
        match rule {
            Some(id) => self.rule_page(view, id, doing, None),
            None => self.rules_page(view, 0, doing),
        }
    }

    /// A press on the Event rules pages (`parts` after `huragok:s:`): faculty alone, as every panel.
    pub(crate) fn rules_press(&mut self, cx: &Cx<'_>, i: &Interaction, parts: &[&str]) {
        let view = self.rules_now(cx);
        match parts {
            ["rules"] => {
                let body = self.rules_page(&view, 0, "");
                self.update(cx, i, body);
            }
            ["rules", "page", page] => {
                let body = self.rules_page(&view, page.parse().unwrap_or(0), "");
                self.update(cx, i, body);
            }
            ["rules", "pick", _] => {
                let id: i64 = i.values().first().and_then(|v| v.parse().ok()).unwrap_or(0);
                let body = self.rule_page(&view, id, "", None);
                self.update(cx, i, body);
            }
            ["rules", "template", _] => {
                let key = i.values().first().cloned().unwrap_or_default();
                let body = self.template_page(&key, None, "");
                self.update(cx, i, body);
            }
            ["marks"] => {
                let body = self.marks_page(&view, "", None);
                self.update(cx, i, body);
            }
            ["marks", "pick"] => {
                let picked = i.values().first().and_then(|v| v.parse().ok());
                let body = self.marks_page(&view, "", picked);
                self.update(cx, i, body);
            }
            ["marks", "lift", n] => match n.parse::<usize>().ok().and_then(|n| view.marks.get(n)) {
                Some(m) => {
                    let edit = RuleEdit::Unmark { mark: m.mark.clone(), player: m.player.clone(), about: m.about.clone(), server: m.server };
                    let interim = self.marks_page(&view, "Lifting it…", None);
                    self.rules_ask(cx, i, edit, Some(MARKS_PAGE), interim);
                }
                None => {
                    let body = self.marks_page(&view, "That mark has gone already.", None);
                    self.update(cx, i, body);
                }
            },
            ["rules", "new"] => {
                let boxes = rule_boxes("", "", "", "", "");
                self.form(cx, i, "huragok:s:rules:form", "A new event rule", boxes);
            }
            [template, rest @ ..] if template.starts_with("rt=") => self.template_press(cx, i, &view, &template[3..], rest),
            [rule, rest @ ..] if rule.starts_with("rule=") => {
                let id: i64 = rule[5..].parse().unwrap_or(0);
                self.rule_press(cx, i, &view, id, rest);
            }
            _ => {
                let body = self.rules_page(&view, 0, "");
                self.update(cx, i, body);
            }
        }
    }

    fn template_press(&mut self, cx: &Cx<'_>, i: &Interaction, view: &RulesView, key: &str, rest: &[&str]) {
        let Some(template) = templates::find(key) else {
            let body = self.rules_page(view, 0, "That template isn't one any more.");
            self.update(cx, i, body);
            return;
        };
        match rest {
            ["channel"] => {
                let picked = i.values().first().cloned().unwrap_or_default();
                let body = match self.cant_post(&picked) {
                    Some(why) => self.template_page(key, None, &why),
                    None => self.template_page(key, Some(&picked), ""),
                };
                self.update(cx, i, body);
            }
            [how @ ("add" | "addoff"), channel @ ..] => {
                let channel = channel.first().copied();
                if template.posts() && channel.is_none() {
                    let body = self.template_page(key, None, "Pick where its posts go first.");
                    self.update(cx, i, body);
                    return;
                }
                let mut rule = template.rule(channel);
                rule.on = *how == "add" && !template.starts_off();
                let interim = self.template_page(key, channel, "Adding it…");
                self.rules_ask(cx, i, RuleEdit::Save { rule }, Some(0), interim);
            }
            ["edit", channel @ ..] => {
                let channel = channel.first().copied();
                let rule = template.rule(channel);
                let tail = channel.map(|c| format!(":{c}")).unwrap_or_default();
                let boxes = self.boxes_of(&rule);
                self.form(cx, i, &format!("huragok:s:rt={key}:form{tail}"), "A rule from a template", boxes);
            }
            _ => {
                let body = self.template_page(key, None, "");
                self.update(cx, i, body);
            }
        }
    }

    /// A rule's form, filled with its lines (a post's channel is picked on its page, not typed).
    fn boxes_of(&self, rule: &EventRule) -> Vec<Value> {
        let channels = self.postable_channels();
        let servers: Vec<(i64, String)> = self.servers.values().map(|s| (s.id, s.name.clone())).collect();
        let names = Names { servers: &servers, channels: &channels };
        let only_if: Vec<String> = rule.only_if.iter().map(|c| lines::condition_line(c, &names)).collect();
        let kept = posts_to(rule).unwrap_or_default();
        let then: Vec<String> = rule
            .then
            .iter()
            .map(|s| step_for_form(s, &names, &kept))
            .chain(rule.otherwise.iter().map(|s| format!("{} {}", lines::OTHERWISE, step_for_form(s, &names, &kept))))
            .collect();
        rule_boxes(&rule.name, &lines::trigger_line(&rule.when), &only_if.join("\n"), &then.join("\n"), &lines::limits_line(rule))
    }

    fn rule_press(&mut self, cx: &Cx<'_>, i: &Interaction, view: &RulesView, id: i64, rest: &[&str]) {
        let Some(rule) = view.rules.iter().find(|r| r.rule.id == id).map(|r| r.rule.clone()) else {
            let body = self.rules_page(view, 0, &format!("There's no event rule {id} any more."));
            self.update(cx, i, body);
            return;
        };
        match rest {
            ["switch"] => {
                let interim = self.interim(view, Some(id), if rule.on { "Turning it off…" } else { "Turning it on…" });
                self.rules_ask(cx, i, RuleEdit::Switch { rule: id, on: !rule.on }, Some(id), interim);
            }
            [way @ ("up" | "down")] => {
                let interim = self.interim(view, Some(id), "Moving it…");
                self.rules_ask(cx, i, RuleEdit::Move { rule: id, up: *way == "up" }, Some(id), interim);
            }
            ["edit"] => {
                let boxes = self.boxes_of(&rule);
                // Each box against its own most (Discord refuses a form whose box starts longer)
                let long = boxes.iter().any(|b| {
                    let most = b["component"]["max_length"].as_u64().unwrap_or(LINES_MOST as u64);
                    b["component"]["value"].as_str().is_some_and(|v| v.chars().count() as u64 > most)
                });
                if long {
                    let body = self.rule_page(view, id, "It's too long to change here: change it in Huragok's window, or with huragok event-rules.", None);
                    self.update(cx, i, body);
                    return;
                }
                self.form(cx, i, &format!("huragok:s:rule={id}:form"), "Change the rule", boxes);
            }
            ["remove"] => {
                let text = format!("Remove “{}”? It's gone for good; what it did stays in its runs for 30 days. Turning it off keeps it.", clean(&rule.name));
                let buttons = row(vec![button("Yes, remove it", &format!("huragok:s:rule={id}:removesure"), 4), button("No", &format!("huragok:s:rule={id}"), 2)]);
                self.update(cx, i, json!({"embeds": [{"title": "Event rules", "description": text, "color": 0xE67E22}], "components": [buttons]}));
            }
            ["removesure"] => {
                let interim = self.interim(view, None, "Removing it…");
                self.rules_ask(cx, i, RuleEdit::Remove { rule: id }, None, interim);
            }
            ["try"] => {
                let server: i64 = i.values().first().and_then(|v| v.parse().ok()).unwrap_or(0);
                let interim = self.interim(view, Some(id), "Trying it…");
                self.rules_ask(cx, i, RuleEdit::Try { rule: id, server }, Some(id), interim);
            }
            ["send", trial] => {
                let trial: u64 = trial.parse().unwrap_or(0);
                let interim = self.interim(view, Some(id), "Sending it once…");
                self.rules_ask(cx, i, RuleEdit::Send { trial }, Some(id), interim);
            }
            ["servers"] => {
                let picked = i.values();
                let mut changed = rule.clone();
                changed.servers = if picked.iter().any(|v| v == "every") || picked.is_empty() {
                    er::Scope::Every
                } else {
                    er::Scope::Some(picked.iter().filter_map(|v| v.parse().ok()).collect())
                };
                let interim = self.interim(view, Some(id), "Saving where it runs…");
                self.rules_ask(cx, i, RuleEdit::Save { rule: changed }, Some(id), interim);
            }
            ["channel"] => {
                let picked = i.values().first().cloned().unwrap_or_default();
                if let Some(why) = self.cant_post(&picked) {
                    let body = self.rule_page(view, id, &why, None);
                    self.update(cx, i, body);
                    return;
                }
                // THEN's posts and OTHERWISE's
                let changed = templates::with_channel(rule.clone(), Some(&picked));
                let interim = self.interim(view, Some(id), "Saving where its posts go…");
                self.rules_ask(cx, i, RuleEdit::Save { rule: changed }, Some(id), interim);
            }
            _ => {
                let body = self.rule_page(view, id, "", None);
                self.update(cx, i, body);
            }
        }
    }

    /// A rule's form sent (from scratch, from a template, or changing one): its lines read, then saved through Vergil.
    /// Lines that don't read are said on the panel, nothing sent.
    pub(crate) fn rules_form(&mut self, cx: &Cx<'_>, i: &Interaction, parts: &[&str]) {
        let view = self.rules_now(cx);
        let (base, after, back): (EventRule, Option<i64>, Option<i64>) = match parts {
            ["rules", "form"] => (EventRule::new("", er::Trigger::Join, Vec::new()), Some(0), None),
            [template, "form", channel @ ..] if template.starts_with("rt=") => {
                let Some(found) = templates::find(&template[3..]) else {
                    let body = self.rules_page(&view, 0, "That template isn't one any more.");
                    self.update(cx, i, body);
                    return;
                };
                (found.rule(channel.first().copied()), Some(0), None)
            }
            [rule, "form"] if rule.starts_with("rule=") => {
                let id: i64 = rule[5..].parse().unwrap_or(0);
                match view.rules.iter().find(|r| r.rule.id == id) {
                    Some(shown) => (shown.rule.clone(), Some(id), Some(id)),
                    None => {
                        let body = self.rules_page(&view, 0, &format!("There's no event rule {id} any more."));
                        self.update(cx, i, body);
                        return;
                    }
                }
            }
            _ => return,
        };
        let names_servers = view.server_names();
        let names = Names { servers: &names_servers, channels: &view.channels };
        let read = || -> Result<EventRule, String> {
            let mut rule = base.clone();
            rule.name = i.field("name").trim().to_owned();
            let when = lines::trigger(&i.field("when")).map_err(|why| format!("WHEN: {why}"))?;
            if when.kind() != rule.when.kind() && !i.field("limits").contains("cooldown") {
                // A trigger of another kind takes its own limits, unless they're given
                (rule.cooldown, rule.per_hour) = when.default_limits();
            }
            rule.when = when;
            rule.only_if = lines::conditions(&i.field("only_if"), &names)?;
            let (mut then, mut otherwise) = lines::then_and_otherwise(&i.field("then"), &names)?;
            // A post written without its channel keeps the one this rule's posts go to
            let kept = posts_to(&base).unwrap_or_default();
            for step in then.iter_mut().chain(otherwise.iter_mut()) {
                if let Step::Post { channel, .. } = step
                    && channel.is_empty()
                {
                    channel.clone_from(&kept);
                }
            }
            for (part, steps) in [("THEN", &then), ("OTHERWISE", &otherwise)] {
                if steps.iter().any(|s| matches!(s, Step::Post { channel, .. } if channel.is_empty())) {
                    return Err(format!("{part}: a post needs its channel: write it as post #channel: …, a channel the bot can post in"));
                }
            }
            rule.then = then;
            rule.otherwise = otherwise;
            lines::limits(&i.field("limits"), &mut rule)?;
            rule.checked()
        };
        match read() {
            Ok(rule) => {
                let interim = match back {
                    Some(id) => self.rule_page(&view, id, "Saving it…", None),
                    None => self.rules_page(&view, 0, "Saving it…"),
                };
                self.rules_ask(cx, i, RuleEdit::Save { rule }, after, interim);
            }
            Err(why) => {
                let said = format!("✗ Not saved: {}", clean(&why));
                let body = match back {
                    Some(id) => self.rule_page(&view, id, &said, None),
                    None => self.rules_page(&view, 0, &said),
                };
                self.update(cx, i, body);
            }
        }
    }

    /// Vergil's answer to an editor's request (handed back by the service): the panel it came from, changed in place,
    /// and what changed on the audit feed.
    pub fn rules_answered(&mut self, cx: &Cx<'_>, ask: u64, answer: RuleAnswer) {
        let Some(asked) = self.ruling.remove(&ask) else { return };
        let said = match (answer.ok, answer.message.is_empty()) {
            (_, true) => String::new(),
            (true, false) => format!("✓ {}", clean(&answer.message)),
            (false, false) => format!("✗ {}", clean(&answer.message)),
        };
        let view = answer.view.clone().unwrap_or_else(|| self.rules_now(cx));
        let body = match asked.after {
            Some(MARKS_PAGE) => self.marks_page(&view, &said, None),
            Some(0) => match answer.saved {
                Some(id) => self.rule_page(&view, id, &said, None),
                None => self.rules_page(&view, 0, &said),
            },
            Some(id) => self.rule_page(&view, id, &said, answer.tried.as_ref()),
            None => self.rules_page(&view, 0, &said),
        };
        let app = self.facts.application.clone();
        if !app.is_empty() {
            let call = crate::rest::Call::new(crate::rest::Method::Patch, format!("webhooks/{app}/{}/messages/@original", asked.token), Some(body)).without_token();
            // After the press's own answer, in its bucket: Discord refuses an edit of an answer that isn't there yet
            // (audit 2026-12-07, C5)
            self.put(cx, crate::outbox::Queued::new(call, crate::outbox::Priority::Answer, format!("interaction:{}", asked.interaction), "an event rules editor's answer", crate::bot::Then::Nothing));
        }
        if answer.ok && asked.changes {
            let line = crate::texts::say(&self.settings, "audit.setup", &[("who", asked.who.as_str()), ("what", &format!("event rules: {}", clean(&answer.message)))]);
            self.audit(cx, "audit-setup", &line);
        }
        self.poll(cx.clock.mono);
    }
}
